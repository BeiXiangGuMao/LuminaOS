//! USB3 xHCI 1.0 主控驱动（M55-XHCIRE t178/t179——**USB 栈重建批挂账兑现**）。
//!
//! 意象与范式：[`crate::e1k`]/[`crate::ahci`] 同谱（PCI 探针 + BAR 恒等
//! 映射 + DMA 域），电气面扩到 USB 主控域：PCI class `0x0C0330`
//! （serial bus 0Ch 子类 USB 03h prog-if xHCI 30h）bus 0 全扫 → BAR0
//! MMIO 16 KiB 恒等映射 → `HCRST` 全局复位（**SeaBIOS 固件遗态清雷域**
//! ——t176 AHCI 批「ST|CR 双运行 + IDENTIFY 半程残态」揭雷同谱：固件
//! 开机自启已枚举 USB 件并布 slot/ring 遗态，不复位则 DCBAA/事件环全
//! 错位）→ CAP/HCSPARAMS/HCCPARAMS 读出 → DCBAA（器件上下文基址数组
//! 64 目）+ 命令环（Link TRB 自绕）+ 事件环（ERST 单段）装配 →
//! `USBCMD.R/S` 车道启动 → 根集线器端口走查（PORTSC CCS/PED/PR 复位）
//! → **Enable Slot → Address Device → Configure Endpoint** 三段命令链
//! （slot 上下文 + EP0/EP1 输入上下文 DMA 装配）→ SET_PROTOCOL(boot)
//! ＋ SET_IDLE(0) 类请求（boot 协议格式单事实源）→ **EP1 中断端点真件
//! 字节流车道**（Normal TRB + IOC → Transfer Event 有界轮询 → 8 B
//! boot 报告 → `morse::hid` 统一消费面合流）。
//!
//! 零模型快径（QEMU 无 xHCI 模型）：`probe` miss → `absent_visible`
//! fail-visible 显形 + bring-up `None`（零 PCI 配置写零 MMIO 访问——
//! 零写守恒）。真车道域（`-device nec-usb-xhci` + `usb-kbd` 挂根口 1）：
//! bring-up 全链 + 真件击发（宿主侧 QMP `input-send-event` 注入 →
//! usb-kbd 真件报告字节流出 EP1——报告字节自仿真器件硬件域产出，非
//! 内核合成）全谱电气质证。
//!
//! 语义核：TRB 打包矩阵（Normal/Setup/Status/Link 四型 dword 域）+
//! 输入上下文金值（ADD 旗标 / slot 上下文 speed·port·CtxEntries / EP
//! 上下文 type·MaxPacket·Interval·DCS）+ 门铃目标算术（EP1 IN = id 3）
//! ＋ 事件环解码（type/CC/slot/ep 位域）+ 环界域（16 TRB / 64B 对齐）——
//! 纯函数零硬件依赖，宿主面由内核 t178 语义核回归锚承载。
//!
//! SAFETY 纪律：MMIO 全 volatile 单拍访问；DMA 帧自 [`FrameAllocator`]
//! 单帧域 + 显式清零（DMA 域零垃圾指针——xHC 侧 DMA 指针全确定性）；
//! 64 位寄存器域高低双字分离写（高位先行）；有界轮询全谱（复位/命令/
//! 传输三域独立预算，fail-visible）。
use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicU64, Ordering};

use ostd::mm::frame::FrameAllocator;
use ostd::mm::page::{Entry, IdentityAccess, PageError, Walker};

// ---------------------------------------------------------------------------
// PCI 事实源（class 0x0C03 / prog-if 0x30——xHCI 1.0；BAR0 @0x10）
// ---------------------------------------------------------------------------

/// PCI 类码字段：serial bus (0Ch) 子类 USB (03h) prog-if xHCI (30h)。
pub const XHCI_CLASS: u32 = 0x000C_0330;
/// PCI BAR0 寄存器偏移（xHC 寄存器窗基址）。
const PCI_OFF_BAR0: u8 = 0x10;
/// PCI 命令字寄存器偏移。
const PCI_OFF_CMD: u8 = 0x04;
/// PCI 命令字：MEMORY SPACE + BUS MASTER（DMA 前提——e1k/ahci 同谱）。
const PCI_CMD_MEM_BM: u32 = 0x0006;

// ---------------------------------------------------------------------------
// xHCI 1.0 寄存器布局（偏移事实源）
// ---------------------------------------------------------------------------

/// CAP：CAPLENGTH（byte @0x00——operational 基址，字节单位）。
pub const HCC_CAPLENGTH: usize = 0x00;
/// CAP：HCSPARAMS1 @0x04（MaxPorts bits24-31 / MaxIntrs bits16-23 /
/// MaxSlots bits7-0）。
pub const HCC_HCS1: usize = 0x04;
/// CAP：HCSPARAMS2 @0x08。
pub const HCC_HCS2: usize = 0x08;
/// CAP：HCCPARAMS1 @0x0C（RTSOffset bits3-0——runtime 基址，16 B 单位）。
pub const HCC_HCC1: usize = 0x0C;
/// CAP：HCCPARAMS2 @0x10（xHCI 1.1 DbOff 域——QEMU 1.0 模型读 0）。
pub const HCC_HCC2: usize = 0x10;
/// CAP：VERSION @0x14（BCD——1.0 = 0x0100）。
pub const HCC_VERSION: usize = 0x14;

/// OP：USBCMD @op+0x00（R/S bit0 / HCRST bit1 / INTE bit2）。
pub const OP_USBCMD: usize = 0x00;
/// OP：USBSTS @op+0x04（HCH bit0 / CNR bit11）。
pub const OP_USBSTS: usize = 0x04;
/// OP：CRCR @op+0x18（命令环基址 + Cycle bit0）。
pub const OP_CRCR: usize = 0x18;
/// OP：DCBAAP @op+0x30（器件上下文基址数组，64 目 × 8 B）。
pub const OP_DCBAAP: usize = 0x30;
/// OP：CONFIG @op+0x38（MaxSlotsEn byte0）。
pub const OP_CONFIG: usize = 0x38;
/// OP：PORTSC 数组基址 @op+0x400（spec 5.4.8）。
pub const OP_PORTS: usize = 0x400;
/// OP：端口寄存器组步长（0x10 B/口——PORTSC+PMSC+LI+保留四字组；
/// QEMU usb_xhci_port_read port N off 0x0..0xc 实录锚——t178 揭雷①
/// 4 B 步长 = 口 2+ 全读成口 1 保留域，usb-kbd 口 5 永不达）。
pub const PORT_STRIDE: usize = 0x10;
/// 门铃数组基址（cap 基 + 0x2000——QEMU nec-usb-xhci 布局实录锚，
/// SCAN 段随行车戳；spec 1.1 DbOff 域 QEMU 1.0 模型恒 0 不达）。
pub const DB_OFF: usize = 0x2000;
/// 运行时寄存器基址（cap 基 + 0x1000——QEMU 布局实录锚：MFINDEX
/// 活跳 + IMAN/ERSTBA xp 直读实证；HCCPARAMS1 读 0 不可推导）。
pub const RT_OFF: usize = 0x1000;

/// USBCMD.R/S（Run/Stop——车道总开关）。
pub const CMD_RS: u32 = 1;
/// USBCMD.HCRST（controller reset）。
pub const CMD_HCRST: u32 = 1 << 1;
/// USBCMD.INTE（interrupter enable——本批纯轮询恒 0）。
pub const CMD_INTE: u32 = 1 << 2;
/// USBSTS.HCH（halted）。
pub const STS_HCH: u32 = 1;
/// USBSTS.CNR（controller not ready——复位收敛判据）。
pub const STS_CNR: u32 = 1 << 11;

/// PORTSC.CCS（current connect status）。
pub const PSC_CCS: u32 = 1;
/// PORTSC.PED（port enabled）。
pub const PSC_PED: u32 = 1 << 1;
/// PORTSC.PR（port reset——写 1 击发）。
pub const PSC_PR: u32 = 1 << 4;
/// PORTSC.PP（port power）。
pub const PSC_PP: u32 = 1 << 9;
/// PORTSC.PRC（port reset change——写 1 清）。
pub const PSC_PRC: u32 = 1 << 19;
/// PORTSC.CSC（connect status change——写 1 清）。
pub const PSC_CSC: u32 = 1 << 17;
/// PORTSC.Port Speed 位域（bits13-10）。
pub const PSC_SPEED_SHIFT: usize = 10;
/// Port Speed：Full-Speed（usb-kbd 根口速度族）。
pub const SPEED_FS: u32 = 1;

/// 运行时寄存器：interrupter 0 域（spec 5.5.2.3——IMAN @rt+0x20，步长
/// 32 B；IMOD @+0x24 / ERSTSZ @+0x28 / ERSTBA @+0x30 / ERDP @+0x38）。
const RT_IMAN: usize = 0x20;
const RT_IMOD: usize = 0x24;
const RT_ERSTSZ: usize = 0x28;
const RT_ERSTBA: usize = 0x30;
const RT_ERDP: usize = 0x38;

// ---------------------------------------------------------------------------
// TRB 事实源（类型 / 控制位域 / 事件解码 / 完成码）
// ---------------------------------------------------------------------------

/// TRB 类型：Normal（传输域）。
pub const TRB_NORMAL: u32 = 1;
/// TRB 类型：Setup（控制传输首段）。
pub const TRB_SETUP: u32 = 2;
/// TRB 类型：Status（控制传输末段）。
pub const TRB_STATUS: u32 = 4;
/// TRB 类型：Link（环自绕）。
pub const TRB_LINK: u32 = 6;
/// TRB 类型：Enable Slot。
pub const TRB_ENABLE_SLOT: u32 = 9;
/// TRB 类型：Address Device。
pub const TRB_ADDRESS_DEVICE: u32 = 11;
/// TRB 类型：Configure Endpoint。
pub const TRB_CONFIGURE_EP: u32 = 12;
/// TRB 类型：Transfer Event。
pub const TRB_TRANSFER_EVENT: u32 = 32;
/// TRB 类型：Command Completion Event。
pub const TRB_CMD_COMPLETE: u32 = 33;
/// TRB 类型：Port Status Change Event。
pub const TRB_PORT_CHANGE: u32 = 34;

/// TRB 控制位：Cycle（C——产者循环态）。
pub const TRB_C: u32 = 1;
/// TRB 控制位：Toggle Cycle（TC——Link TRB 命令环绕回翻域）。
pub const TRB_TC: u32 = 1 << 2;
/// TRB 控制位：Chain（CH）。
pub const TRB_CHAIN: u32 = 1 << 4;
/// TRB 控制位：Interrupt On Completion（IOC——轮询域事件源）。
pub const TRB_IOC: u32 = 1 << 5;
/// TRB 控制位：Immediate Data（IDT——Setup TRB 8 B 内嵌）。
pub const TRB_IDT: u32 = 1 << 6;
/// TRB 控制位：Direction（DIR——Status TRB bit16：1 = IN）。
pub const TRB_DIR_IN: u32 = 1 << 16;
/// TRB 类型位域（dword3 bits15-10）。
pub const TRB_TYPE_SHIFT: usize = 10;
/// TRB 类型位域掩码。
pub const TRB_TYPE_MASK: u32 = 0x3F;
/// TRB Transfer Length 位域（dword2 bits16-0——17 位）。
pub const TRB_TL_MASK: u32 = 0x1_FFFF;

/// 事件 TRB 解码：Completion Code（dword2 bits31-24）。
pub const EV_CC_SHIFT: usize = 24;
/// 事件 TRB 解码：Endpoint ID（dword3 bits23-16）。
pub const EV_EP_SHIFT: usize = 16;
/// 事件 TRB 解码：Slot ID（dword3 bits31-24）。
pub const EV_SLOT_SHIFT: usize = 24;
/// 完成码：Success。
pub const CC_SUCCESS: u32 = 1;

/// EP 类型：Control（EP0）。
pub const EP_TYPE_CONTROL: u32 = 4;
/// EP 类型：Interrupt IN（EP1 收包域）。
pub const EP_TYPE_INTR_IN: u32 = 6;
/// EP 上下文：EP Type 位域（dw1 bits5-3——**QEMU hcd-xhci.c 源码实录**：
/// `epctx->type = (ctx[1] >> 3) & 0x7`；spec 记忆位域在 QEMU 模型恒读 0
/// → "unimplemented endpoint type (0x0)" 拒发——t178 揭雷⑬）。
pub const EP_TYPE_SHIFT: usize = 3;
/// EP 上下文：Max Packet Size 位域（dw1 bits31-16）。
pub const EP_MAXPKT_SHIFT: usize = 16;
/// EP 上下文：Max Burst 位域（dw1 bits15-8——QEMU 实录
/// `max_psize *= 1+((ctx[1]>>8)&0xff)`；CErr 域 QEMU 不解析——
/// 零布点防 burst 污染 maxpacket，t178 揭雷⑬随行）。
pub const EP_CERR_SHIFT: usize = 8;
/// EP 上下文：Interval 位域（dw0 bits23-16）。
pub const EP_INTERVAL_SHIFT: usize = 16;
/// EP 上下文：TR Deq Pointer DCS 位（dw2 bit0）。
pub const EP_DCS: u32 = 1;

/// Slot 上下文：Speed 位域（dw0 bits23-20）。
pub const SL_SPEED_SHIFT: usize = 20;
/// Slot 上下文：Ctx Entries 位域（dw1 bits3-0）。
pub const SL_ENTRIES_SHIFT: usize = 0;
/// Slot 上下文：Port Number 位域（dw1 bits23-16——spec 6.2.2.1 正位；
/// t178 揭雷⑦：误落 bits31-24 即 QEMU xhci_lookup_uport 读 0 →
/// "port not found" CC_TRB_ERROR——QEMU 源码实录在案）。
pub const SL_PORT_SHIFT: usize = 16;
/// Slot 上下文：Root Hub Port Number 位域（dw2 bits23-16）。
pub const SL_ROOT_SHIFT: usize = 16;
/// Slot 上下文：Slot State 位域（dw3 bits31-27）。
pub const SL_STATE_SHIFT: usize = 27;
/// Slot 状态：Addressed（Address Device 兑现判据——**QEMU hcd-xhci.c
/// 实录口径**：SLOT_ADDRESSED=2/SLOT_CONFIGURED=3，其模型从不落
/// enabled 态故整体前移一位；spec 3/4 在 QEMU 域恒失配——t178 揭雷⑧）。
pub const SL_STATE_ADDRESSED: u32 = 2;
/// Slot 状态：Configured（Configure Endpoint 兑现判据——QEMU 实录）。
pub const SL_STATE_CONFIGURED: u32 = 3;

/// 输入上下文 ADD 旗标：Slot（bit0）。
pub const ADD_SLOT: u32 = 1;
/// 输入上下文 ADD 旗标：EP0（bit1）。
pub const ADD_EP0: u32 = 1 << 1;
/// 输入上下文 ADD 旗标：EP1 IN（bit3——EP 上下文索引算术 = EP1IN_IDX
/// 3：slot bit0 / EP0 bit1 / EP1 OUT bit2 / EP1 IN bit3——t178 揭雷⑨：
/// 误落 bit2 即 EP1 OUT 域空配置 CC_TRB_ERROR——QEMU 源码实录在案）。
pub const ADD_EP1: u32 = 1 << 3;

// ---------------------------------------------------------------------------
// 布局容量事实源（环/上下文 DMA 域——单帧零越界）
// ---------------------------------------------------------------------------

/// 环目数（16 TRB × 16 B = 256 B；spec 环最小 16 目域）。
pub const RING_N: usize = 16;
/// TRB 字节数。
pub const TRB_BYTES: usize = 16;
/// 事件环目数（32 目 × 16 B = 512 B；单帧半幅）。
pub const ER_N: usize = 32;
/// ERST 表目字节数（8 B 基址 + 2 B 目数 + 6 B 保留）。
pub const ERST_ENTRY_BYTES: usize = 16;
/// 器件上下文基址数组目数（64 目 × 8 B = 512 B）。
pub const DCBAA_N: usize = 64;
/// EP 上下文步长（32 B）。
pub const EP_CTX_STRIDE: usize = 32;
/// 上下文内 EP 上下文索引：EP1 IN = 3（slot 0 / EP0 1 / EP1 OUT 2 /
/// EP1 IN 3——ctx 数组基 + 32 B × idx；input ctx 数组基 @32 B，
/// device ctx 数组基 @0 B）。
pub const EP1IN_IDX: usize = 3;
/// EP 门铃目标：EP0 = 1（控制域）。
pub const DB_EP0: u32 = 1;
/// EP 门铃目标：EP1 IN = 3（id = 2×1+1——spec 6.5 端点号算术）。
pub const DB_EP1_IN: u32 = 3;
/// HID boot 键盘报告定长（8 B——与 morse::hid::KBD_REPORT_LEN 同源）。
pub const KBD_REPORT_LEN: usize = 8;
/// USB 类请求：SET_PROTOCOL（bmRequestType 0x21 / bRequest 0x0B）。
pub const SET_PROTOCOL_RT: u8 = 0x21;
pub const SET_PROTOCOL_REQ: u8 = 0x0B;
/// USB 类请求：SET_IDLE（bmRequestType 0x21 / bRequest 0x0A）。
pub const SET_IDLE_RT: u8 = 0x21;
pub const SET_IDLE_REQ: u8 = 0x0A;
/// 有界轮询预算（节拍基 100 Hz——复位 3 s / 命令 3 s / 传输 3 s 墙钟界）。
const RESET_BUDGET: u64 = 300;
const CMD_BUDGET: u64 = 300;
const XFER_BUDGET: u64 = 300;

// ---------------------------------------------------------------------------
// 中断面事实源（M58-XHCIIRQ 笔109——QEMU hcd-xhci.c 宏/语义实录）
// ---------------------------------------------------------------------------

/// PCI 中断 pin/line 寄存器偏移（0x3C：低 8 位 line / 次 8 位 pin）。
const PCI_OFF_INTR: u8 = 0x3C;
/// IMAN.IP（中断悬挂——写 1 清位；QEMU case 0x00 实录）。
pub const IMAN_IP: u32 = 1;
/// IMAN.IE（中断使能——三条件之二）。
pub const IMAN_IE: u32 = 1 << 1;
/// ERDP.EHB（Event Handler Busy——消费侧回写清位域；QEMU case 0x18：
/// 客写 EHB=1 清器件侧 EHB + 消费指针≠产者指针时自动再断言）。
pub const ERDP_EHB: u32 = 1 << 3;
/// USBSTS.EINT（事件中断状态位——bit3；QEMU 宏实录）。
pub const STS_EINT: u32 = 1 << 3;

// ---------------------------------------------------------------------------
// MMIO 访问原语（volatile 单拍；界内偏移——基址自 bring-up 登记面）
// ---------------------------------------------------------------------------

/// xHC 窗 4 B 读。
///
/// SAFETY: 前置——base 为 bring-up 成功映射的 16 KiB xHC 寄存器窗；
/// off + 4 ≤ 16384。
fn rd32(base: u64, off: usize) -> u32 {
    // SAFETY: 界内 4 B volatile 读（调用方域守卫）。
    unsafe { read_volatile((base + off as u64) as *const u32) }
}

/// xHC 窗 4 B 写。
///
/// SAFETY: 前置——同 [`rd32`]。
fn wr32(base: u64, off: usize, v: u32) {
    // SAFETY: 界内 4 B volatile 写。
    unsafe { write_volatile((base + off as u64) as *mut u32, v) }
}

/// xHC 窗 64 B 寄存器域双字分离写（**低位先行**——QEMU CRCR/ERSTBA
/// 高位写 handler 承载环初始化（`xhci_ring_init(crcr_low & ~0x3f, val)`
/// 源码实录——高位先行即环以 low=0 布点到地址 0，t178 揭雷④）；
/// DMA 指针全确定性）。
///
/// SAFETY: 前置——同 [`rd32`]。
fn wr64_split(base: u64, off: usize, v: u64) {
    wr32(base, off, v as u32); // 低位先行
    wr32(base, off + 4, (v >> 32) as u32);
}

/// DMA 帧内 4 B 写。
///
/// SAFETY: 前置——frame_phys 为 alloc 单帧（恒等映射域）；off + 4 ≤ 4096。
fn frame_wr32(frame_phys: u64, off: usize, v: u32) {
    // SAFETY: DMA 帧已恒等映射；界内 4 B volatile 写。
    unsafe { write_volatile((frame_phys + off as u64) as *mut u32, v) }
}

/// DMA 帧内 8 B 写（环基址/指针域装配）。
///
/// SAFETY: 前置——同 [`frame_wr32`]。
fn frame_wr64(frame_phys: u64, off: usize, v: u64) {
    // SAFETY: DMA 帧已恒等映射；界内 8 B volatile 写。
    unsafe { write_volatile((frame_phys + off as u64) as *mut u64, v) }
}

/// DMA 帧内 8 B 读（DCBAA 器件上下文指针消费域）。
///
/// SAFETY: 前置——同 [`frame_wr32`]。
fn frame_rd64(frame_phys: u64, off: usize) -> u64 {
    // SAFETY: 界内 8 B volatile 读。
    unsafe { read_volatile((frame_phys + off as u64) as *const u64) }
}

/// DMA 帧内 4 B 读（器件上下文状态复核域）。
///
/// SAFETY: 前置——同 [`frame_wr32`]。
fn frame_rd32(frame_phys: u64, off: usize) -> u32 {
    // SAFETY: 界内 4 B volatile 读。
    unsafe { read_volatile((frame_phys + off as u64) as *const u32) }
}

/// DMA 帧域显式清零（DMA 域零垃圾指针纪律——逐 8 B volatile 写）。
///
/// SAFETY: 前置——frame_phys 为 alloc 单帧；bytes ≤ 4096 且 8 对齐。
fn frame_zero(frame_phys: u64, bytes: usize) {
    let n = bytes / 8;
    for i in 0..n {
        frame_wr64(frame_phys, i * 8, 0);
    }
}

// ---------------------------------------------------------------------------
// PCI 探针 + MMIO 恒等映射（e1k/ahci 同谱惯例）
// ---------------------------------------------------------------------------

/// PCI type-1 配置空间双字读（CF8 地址窗 + CFC 数据窗）。
fn pci_read_dword(bus: u8, dev: u8, func: u8, offset: u8) -> u32 {
    let addr = 0x8000_0000u32
        | (u32::from(bus)) << 16
        | (u32::from(dev)) << 11
        | (u32::from(func)) << 8
        | u32::from(offset & 0xFC);
    ostd::hw::ports::write_u32(0xCF8, addr);
    ostd::hw::ports::read_u32(0xCFC)
}

/// PCI type-1 配置空间双字写。
fn pci_write_dword(bus: u8, dev: u8, func: u8, offset: u8, val: u32) {
    let addr = 0x8000_0000u32
        | (u32::from(bus)) << 16
        | (u32::from(dev)) << 11
        | (u32::from(func)) << 8
        | u32::from(offset & 0xFC);
    ostd::hw::ports::write_u32(0xCF8, addr);
    ostd::hw::ports::write_u32(0xCFC, val);
}

/// MMIO 窗恒等映射（ahci map_window 同谱——PCI hole 段引导根新分支）。
fn map_window(frames: &FrameAllocator, phys: u64, bytes: u64) -> Result<(), PageError> {
    let boot_cr3 = ostd::hw::control::read_cr3() & !0xFFF;
    let pages = bytes.div_ceil(4096);
    let mut walker = Walker {
        mem: &mut IdentityAccess,
        alloc_table: || frames.alloc(),
    };
    for i in 0..pages {
        let p = phys + i * 4096;
        walker.map(boot_cr3, p, p, Entry::WRITABLE)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// 环状态（产者/消费者双侧——TRB 布点与 Cycle 态算术）
// ---------------------------------------------------------------------------

/// 环状态：产者侧（命令环 / 传输环——TRB 布点 + Cycle 推进）。
#[derive(Clone, Copy)]
pub struct RingState {
    /// 环基址（物理 = 线性，恒等映射域）。
    pub base: u64,
    /// 下一布点槽位。
    pub idx: usize,
    /// 当前产者 Cycle 态（初始 1）。
    pub cycle: u32,
}

impl RingState {
    /// 新建环状态（基址 + 空产者态）。
    pub fn new(base: u64) -> Self {
        Self {
            base,
            idx: 0,
            cycle: 1,
        }
    }

    /// 产者布点：四 dword TRB 写入 + 槽位推进（Cycle 域统一置入 dword3）。
    fn post(&mut self, p0: u32, p1: u32, p2: u32, p3: u32) -> u64 {
        let off = self.idx * TRB_BYTES;
        let trb = self.base + off as u64;
        frame_wr32(trb, 0, p0);
        frame_wr32(trb, 4, p1);
        frame_wr32(trb, 8, p2);
        frame_wr32(trb, 12, p3 | self.cycle);
        self.idx += 1;
        trb
    }

    /// 环界域守卫（产者不触 Link 槽——spec 环最小 16 目域）。
    fn has_room(&self, keep: usize) -> bool {
        self.idx + keep < RING_N - 1
    }
}

/// 事件环状态：消费者侧（出队槽位 + 期望 Cycle 态——基址域由
/// [`XhciDev::evr`] 单事实源承载）。
#[derive(Clone, Copy)]
pub struct EventState {
    /// 出队槽位。
    pub idx: usize,
    /// 期望 Cycle 态（初始 1——xHC 侧产者对齐）。
    pub expect: u32,
}

impl EventState {
    /// 新建事件环消费者态。
    pub fn new() -> Self {
        Self { idx: 0, expect: 1 }
    }
}

// ---------------------------------------------------------------------------
// 登记面 + 探针 + bring-up
// ---------------------------------------------------------------------------

/// xHC 登记面（bring-up 成功后常驻；取证访问器事实源）。
#[derive(Clone, Copy)]
pub struct XhciDev {
    /// PCI dev 槽位。
    pub slot_pci: u8,
    /// xHC 分配的 Device Slot ID（Enable Slot 兑现域）。
    pub slot: u32,
    /// 根集线器端口号（1-based PORTSC 走查域）。
    pub port: usize,
    /// 端口速度族（PORTSC bits13-10——FS = 1）。
    pub speed: u32,
    /// BAR0 物理基址（恒等映射后即线性基址）。
    pub bar0: u64,
    /// CAPLENGTH（operational 基址字节域）。
    pub caplength: u32,
    /// HCSPARAMS1 读出值（MaxPorts/MaxIntrs/MaxSlots 全谱实录）。
    pub hcs1: u32,
    /// HCCPARAMS1 读出值（RTSOffset 实录）。
    pub hcc1: u32,
    /// VERSION 读出值（BCD 实录）。
    pub version: u32,
    /// op 基址（cap + CAPLENGTH）。
    pub op: u64,
    /// runtime 基址（cap + RTSOffset×16）。
    pub rt: u64,
    /// 门铃基址（cap + DB_OFF）。
    pub db: u64,
    /// DCBAA 帧基址。
    pub dcbaa: u64,
    /// 事件环基址。
    pub evr: u64,
    /// 器件上下文帧基址（DCBAA[slot] 兑现域）。
    pub dev_ctx: u64,
    /// 输入上下文帧基址（Address/Configure 布点域）。
    pub ictx: u64,
    /// EP1 IN 数据缓冲帧基址（真件报告字节流域）。
    pub ep1_data: u64,
    /// 输出器件上下文帧基址（DCBAA[slot] 预布点——QEMU Address 域
    /// 从 dcbaap+8*slot 读指针，零值即输出域失效——t178 揭雷⑥）。
    pub octx: u64,
    /// 命令环产者态。
    pub cmd: RingState,
    /// EP0 传输环产者态。
    pub ep0: RingState,
    /// EP1 IN 传输环产者态。
    pub ep1: RingState,
    /// 事件环消费者态。
    pub ev: EventState,
    /// Configure 兑现后 EP1 IN 上下文状态回读（Running = 1——取证面）。
    pub ep1_state: u32,
    /// Configure 兑现后 Slot State 回读（Configured = 4——取证面）。
    pub slot_state: u32,
    /// SET_PROTOCOL(boot) + SET_IDLE(0) 兑现旗。
    pub boot_proto: bool,
}

static STATE_LOCKED: ostd::sync::SpinLock<Option<XhciDev>> = ostd::sync::SpinLock::new(None);
/// 探针已执行旗（absent 显形判据——probe miss + bring-up None 域）。
static PROBE_RAN: ostd::sync::SpinLock<bool> = ostd::sync::SpinLock::new(false);

/// PCI class 0x0C0330 bus 0 全扫命中计数（探针面——零写纪律：只读
/// 配置空间，不使能不映射）。
pub fn probe() -> usize {
    let mut hits = 0usize;
    for dev in 0..32u8 {
        let id = pci_read_dword(0, dev, 0, 0x00);
        if id & 0xFFFF == 0xFFFF {
            continue; // 空槽
        }
        let class = pci_read_dword(0, dev, 0, 0x08);
        if class >> 8 == XHCI_CLASS {
            hits += 1;
        }
    }
    *PROBE_RAN.lock() = true;
    hits
}

/// 器件缺席显形（探针已跑且零命中——QEMU 零模型快径判据）。
pub fn absent_visible() -> bool {
    *PROBE_RAN.lock() && STATE_LOCKED.lock().is_none()
}

/// 登记面访问器（bring-up 成功后 Some——真件车道取证面）。
pub fn found_dev() -> Option<XhciDev> {
    STATE_LOCKED.lock().as_ref().copied()
}

/// 门铃写（slot × EP 目标——**QEMU 实录口径：EP 目标在低 8 位**
/// （hcd-xhci.c doorbell_write：`epid = val & 0xff` 源码实录；
/// SeaBIOS 门铃 val=3 击发 EP3 轮询佐证）——spec bits31-16 Target
/// 域在 QEMU 模型不承载，t178 揭雷⑪）。
fn doorbell(dev: &XhciDev, slot: u32, ep: u32) {
    wr32(dev.db, (slot as usize) * 4, ep & 0xFF);
}

/// 事件环弹出一目（期望 Cycle 对齐判读——新事件缺位 = None）。
///
/// 返回 `(type, cc, slot, ep, param)`；出队推进 + ERDP 回写随行。
fn ev_pop(dev: &mut XhciDev) -> Option<(u32, u32, u32, u32, u64)> {
    let addr = dev.evr + (dev.ev.idx * TRB_BYTES) as u64;
    // SAFETY: 事件环帧域内 4 B volatile 读（DMA 帧 bring-up 域）。
    // dword 布点：@0/4 = 完成参数 64 位；@8 = 状态（CC bits31-24）；
    // @12 = 控制（Cycle bit0 / type bits15-10 / ep bits23-16 /
    // slot bits31-24）。
    let d0 = unsafe { read_volatile(addr as *const u32) };
    let d1 = unsafe { read_volatile((addr + 4) as *const u32) };
    let d2 = unsafe { read_volatile((addr + 8) as *const u32) };
    let d3 = unsafe { read_volatile((addr + 12) as *const u32) };
    if d3 & TRB_C != dev.ev.expect {
        return None; // 产者无新事件（Cycle 失配）
    }
    let ty = (d3 >> TRB_TYPE_SHIFT) & TRB_TYPE_MASK;
    let cc = (d2 >> EV_CC_SHIFT) & 0xFF;
    let ep = (d3 >> EV_EP_SHIFT) & 0xFF;
    let slot = (d3 >> EV_SLOT_SHIFT) & 0xFF;
    let param = u64::from(d0) | (u64::from(d1) << 32);
    // 出队推进 + ERDP 回写（消费域公告——64 位双字分离写 + **EHB 位
    // 置位**：QEMU case 0x18 实录——客写 EHB=1 清器件侧 EHB，后续事
    // 件 raise 不再早退（丢通知窗竞态翻账）；IE=0 轮询域零扰）。
    dev.ev.idx += 1;
    if dev.ev.idx >= ER_N {
        dev.ev.idx = 0;
        dev.ev.expect ^= 1;
    }
    wr64_split(
        dev.rt,
        RT_ERDP,
        (dev.evr + (dev.ev.idx * TRB_BYTES) as u64) | u64::from(ERDP_EHB),
    );
    Some((ty, cc, slot, ep, param))
}

/// 命令击发 + 有界轮询兑现（Command Completion Event → CC=1 → slot id）。
///
/// 返回 `(slot_id, 触发 TRB 物理地址)`——slot id 自事件 dword3[31:24]，
/// param 与布点 TRB 地址对账（命令兑现单事实源）。`slot_id` 参 = 命令
/// TRB dword3[31:24] 目标槽位（Address/Configure/Evaluate 族必带——
/// t178 揭雷⑤：缺省 0 即 QEMU xhci_get_slot CC_TRB_ERROR fail-visible
/// 源码实录）；Enable Slot 族恒 0。
fn cmd_submit(
    dev: &mut XhciDev,
    p0: u32,
    p1: u32,
    p2: u32,
    ty: u32,
    slot_id: u32,
) -> Option<(u32, u64)> {
    if !dev.cmd.has_room(0) {
        return None; // 环界域守卫（本批命令数 ≤ 5，恒不达）
    }
    let trb = dev
        .cmd
        .post(p0, p1, p2, slot_id << 24 | ty << TRB_TYPE_SHIFT);
    doorbell(dev, 0, 0); // DB[0] target 0 = 命令环
    let deadline = ostd::time::now() + CMD_BUDGET;
    while ostd::time::now() < deadline {
        if let Some((ety, cc, slot, _ep, param)) = ev_pop(dev) {
            if ety == TRB_CMD_COMPLETE {
                if cc == CC_SUCCESS && param == trb {
                    return Some((slot, trb)); // slot id 自事件 dword3[31:24]
                }
                return None; // 完成但失败/失配——fail-visible 显形
            }
            // 其他事件（端口变等）吞入继续
        }
        core::hint::spin_loop();
    }
    None // 预算耗尽 fail-visible
}

/// bring-up 全链（ahci 同谱分域）：PCI 探针 → 命令字使能 → BAR0 恒等
/// 映射 → HCRST → CAP 读出 → DCBAA/命令环/事件环装配 → R/S 启动 →
/// 端口走查 → Enable Slot → Address Device → Configure Endpoint →
/// SET_PROTOCOL(boot) + SET_IDLE(0) → 登记。任一域失败 = None
/// fail-visible（DMA 域显式清零零泄漏）。
pub fn bring_up(frames: &FrameAllocator) -> Option<XhciDev> {
    if STATE_LOCKED.lock().is_some() {
        return STATE_LOCKED.lock().as_ref().copied();
    }
    // (1) 探针：class 0x0C0330 命中域（首个命中槽位）。
    let mut slot_pci: Option<u8> = None;
    for dev in 0..32u8 {
        let id = pci_read_dword(0, dev, 0, 0x00);
        if id & 0xFFFF == 0xFFFF {
            continue;
        }
        if pci_read_dword(0, dev, 0, 0x08) >> 8 == XHCI_CLASS {
            slot_pci = Some(dev);
            break;
        }
    }
    let dev_i = slot_pci?;
    // (2) PCI 命令字：MEM + BUS MASTER（DMA 前提）。
    let cmd = pci_read_dword(0, dev_i, 0, PCI_OFF_CMD);
    pci_write_dword(0, dev_i, 0, PCI_OFF_CMD, cmd | PCI_CMD_MEM_BM);
    // (3) BAR0 读出 + 恒等映射（16 KiB xHC 寄存器窗——cap/op/runtime/
    //     doorbell 全谱域）。
    let bar0 = pci_read_dword(0, dev_i, 0, PCI_OFF_BAR0);
    if bar0 & 0x1 != 0 {
        crate::console::serial_log_bytes(b"xhci-bringup: bar0 io-type fail\n");
        return None; // IO BAR——xHC BAR0 恒为 mem 型，域外 fail-visible
    }
    let bar0_phys = u64::from(bar0 & 0xFFFF_FFF0);
    map_window(frames, bar0_phys, 16 * 1024).ok()?;
    let cap = bar0_phys;
    let caplength = rd32(cap, HCC_CAPLENGTH) & 0xFF;
    let op = cap + u64::from(caplength);
    // (4) HCRST 全局复位（**SeaBIOS 固件遗态清雷域**——先复位后装配，
    //     t176「停车道→COMRESET→全新启动」同谱纪律）。
    wr32(op, OP_USBCMD, rd32(op, OP_USBCMD) | CMD_HCRST);
    let rst_deadline = ostd::time::now() + RESET_BUDGET;
    while ostd::time::now() < rst_deadline && rd32(op, OP_USBSTS) & STS_CNR != 0 {
        core::hint::spin_loop();
    }
    if rd32(op, OP_USBSTS) & STS_CNR != 0 {
        crate::console::serial_log_bytes(b"xhci-bringup: cnr-stuck fail\n");
        return None; // 复位未收敛——fail-visible
    }
    // (5) CAP 读出（HCSPARAMS1 / HCCPARAMS1 / VERSION 全谱实录）。
    let hcs1 = rd32(cap, HCC_HCS1);
    let hcc1 = rd32(cap, HCC_HCC1);
    let version = rd32(cap, HCC_VERSION);
    let ports = ((hcs1 >> 24) & 0xFF) as usize;
    let slots_max = (hcs1 & 0xFF) as usize;
    if ports == 0 || slots_max == 0 {
        crate::console::serial_log_bytes(b"xhci-bringup: zero-caps fail\n");
        return None; // 零端口/零 slot 位图——xHC 域异常 fail-visible
    }
    // runtime 基址 = cap + 0x1000（**QEMU nec-usb-xhci 布局实录锚**——
    // HCCPARAMS1 读 0（RTSOffset 不可推导），MFINDEX 活跳 + ERSTBA
    // 残迹 xp 直读实证在案；spec RTSOffset 域 QEMU 模型不承载）。
    let rt = cap + RT_OFF as u64;
    let db = cap + DB_OFF as u64;
    // (6) DCBAA 装配（64 目 × 8 B——单帧半幅显式清零）。
    let dcbaa = frames.alloc()?;
    frame_zero(dcbaa, DCBAA_N * 8);
    // (7) 命令环装配（16 TRB + Link TRB 自绕 @槽 15；Cycle=1 起始）。
    let cmd_ring = frames.alloc()?;
    frame_zero(cmd_ring, RING_N * TRB_BYTES);
    frame_wr64(cmd_ring, 15 * TRB_BYTES, cmd_ring); // Link param = 自基址
    frame_wr32(
        cmd_ring,
        15 * TRB_BYTES + 12,
        (TRB_LINK << TRB_TYPE_SHIFT) | TRB_TC | TRB_C,
    );
    // (8) 事件环 + ERST 装配（单段 32 目；ERST 表单帧）。
    let evr = frames.alloc()?;
    frame_zero(evr, ER_N * TRB_BYTES);
    let erst = frames.alloc()?;
    frame_zero(erst, ERST_ENTRY_BYTES);
    frame_wr64(erst, 0, evr);
    frame_wr32(erst, 8, ER_N as u32);
    // 运行时域：IMAN.IE=0（纯轮询）/ IMOD=0 / ERSTSZ=1 / ERSTBA / ERDP。
    wr32(rt, RT_IMAN, 0);
    wr32(rt, RT_IMOD, 0);
    wr32(rt, RT_ERSTSZ, 1);
    wr64_split(rt, RT_ERSTBA, erst);
    wr64_split(rt, RT_ERDP, evr);
    // (9) DCBAAP / CRCR / CONFIG 布点（MaxSlotsEn = 1——单器件域）。
    wr64_split(op, OP_DCBAAP, dcbaa);
    wr64_split(op, OP_CRCR, cmd_ring | 1); // Cycle=1
    wr32(op, OP_CONFIG, 1);
    // (10) R/S 启动（HCH 0 复核）。
    wr32(op, OP_USBCMD, rd32(op, OP_USBCMD) | CMD_RS);
    let run_deadline = ostd::time::now() + RESET_BUDGET;
    while ostd::time::now() < run_deadline && rd32(op, OP_USBSTS) & STS_HCH != 0 {
        core::hint::spin_loop();
    }
    if rd32(op, OP_USBSTS) & STS_HCH != 0 {
        crate::console::serial_log_bytes(b"xhci-bringup: hch-stuck fail\n");
        return None; // 车道未运行——fail-visible
    }
    // (11) 端口走查（1-based PORTSC——CCS 在位 + PR 复位 + PED 兑现）。
    let mut port: Option<usize> = None;
    let mut speed = 0u32;
    for p in 1..=ports {
        let poff = OP_PORTS + PORT_STRIDE * (p - 1);
        let mut psc = rd32(op, poff);
        if psc & PSC_PP == 0 {
            wr32(op, poff, psc | PSC_PP); // 上电
            psc = rd32(op, poff);
        }
        if psc & PSC_CCS == 0 {
            continue; // 器件缺席——端口跳过
        }
        // 端口复位（PED 未置位时击发——SeaBIOS 遗态复位后 PED 可能已
        // 在位，直读速度）。
        if psc & PSC_PED == 0 {
            wr32(op, poff, psc | PSC_PR);
            let pr_deadline = ostd::time::now() + RESET_BUDGET;
            while ostd::time::now() < pr_deadline {
                psc = rd32(op, poff);
                if psc & PSC_PRC != 0 || psc & PSC_PED != 0 {
                    break;
                }
                core::hint::spin_loop();
            }
            wr32(op, poff, rd32(op, poff) | PSC_PRC | PSC_CSC); // 变更位清
            psc = rd32(op, poff);
        }
        if psc & PSC_PED != 0 {
            port = Some(p);
            speed = (psc >> PSC_SPEED_SHIFT) & 0xF;
            break;
        }
    }
    let port = match port {
        Some(p) => p,
        None => {
            crate::console::serial_log_bytes(b"xhci-bringup: no-port fail\n");
            return None;
        }
    };
    // (12) 器件骨架装配（环状态/事件消费态全谱一次成型）。
    let mut dev = XhciDev {
        slot_pci: dev_i,
        slot: 0,
        port,
        speed,
        bar0: bar0_phys,
        caplength,
        hcs1,
        hcc1,
        version,
        op,
        rt,
        db,
        dcbaa,
        evr,
        dev_ctx: 0,
        ictx: 0,
        ep1_data: 0,
        octx: 0,
        cmd: RingState::new(cmd_ring),
        ep0: RingState::new(0),
        ep1: RingState::new(0),
        ev: EventState::new(),
        ep1_state: 0,
        slot_state: 0,
        boot_proto: false,
    };
    // (13) EP0/EP1 传输环 + EP1 数据帧 + 输入上下文装配。
    let ep0_ring = frames.alloc()?;
    frame_zero(ep0_ring, RING_N * TRB_BYTES);
    dev.ep0 = RingState::new(ep0_ring);
    let ep1_ring = frames.alloc()?;
    frame_zero(ep1_ring, RING_N * TRB_BYTES);
    dev.ep1 = RingState::new(ep1_ring);
    let ep1_data = frames.alloc()?;
    frame_zero(ep1_data, KBD_REPORT_LEN);
    dev.ep1_data = ep1_data;
    let ictx = frames.alloc()?;
    frame_zero(ictx, 32 + EP_CTX_STRIDE * (EP1IN_IDX + 1));
    dev.ictx = ictx;
    // (14) Enable Slot → slot id 兑现（dword3[31:24]）。
    let (slot_id, _trb) = match cmd_submit(&mut dev, 0, 0, 0, TRB_ENABLE_SLOT, 0) {
        Some(x) => {
            crate::console::serial_log_bytes(b"xhci-bringup: enable-slot ok\n");
            x
        }
        None => {
            crate::console::serial_log_bytes(b"xhci-bringup: enable-slot fail\n");
            return None;
        }
    };
    if slot_id == 0 {
        return None; // 零 slot——fail-visible
    }
    dev.slot = slot_id;
    // DCBAA[slot] 输出上下文指针预布点（QEMU Address 域读面事实源——
    // 揭雷⑥：零指针 = 输出域失效，状态复核读零域）。
    let octx = frames.alloc()?;
    frame_zero(octx, 1024);
    dev.octx = octx;
    frame_wr64(dcbaa, slot_id as usize * 8, octx);
    // (15) Address Device（输入上下文：ADD = Slot|EP0；slot 上下文
    //      speed/port/CtxEntries=1；EP0 上下文 type=Control MaxPacket=8
    //      DCS=1 CErr=3 avg=8）。
    frame_wr32(ictx, 4, ADD_SLOT | ADD_EP0); // ADD 旗标 @输入控制 dw1
    let slot_off = 32usize;
    frame_wr32(ictx, slot_off, speed << SL_SPEED_SHIFT);
    frame_wr32(
        ictx,
        slot_off + 4,
        1u32 << SL_ENTRIES_SHIFT | (port as u32) << SL_PORT_SHIFT,
    );
    frame_wr32(ictx, slot_off + 8, (port as u32) << SL_ROOT_SHIFT);
    let ep0_off = 32 + EP_CTX_STRIDE;
    frame_wr32(
        ictx,
        ep0_off + 4,
        (3u32 << EP_CERR_SHIFT) | (EP_TYPE_CONTROL << EP_TYPE_SHIFT) | (8u32 << EP_MAXPKT_SHIFT),
    );
    frame_wr64(ictx, ep0_off + 8, ep0_ring | u64::from(EP_DCS));
    frame_wr32(ictx, ep0_off + 16, 8); // Average TRB Length
    let (aslot, _trb) = cmd_submit(
        &mut dev,
        u32::try_from(ictx).ok()?,
        0,
        0,
        TRB_ADDRESS_DEVICE,
        slot_id,
    )?;
    if aslot != slot_id {
        return None; // slot 失配——fail-visible
    }
    // 器件上下文 slot state 复核（octx 预布点域——QEMU Address 兑现
    // 后写 SLOT_ADDRESSED 进 dw3[31:27]）。
    let dev_ctx = frame_rd64(dcbaa, slot_id as usize * 8) & !0xF;
    let slot_state = (frame_rd32(dev_ctx, 3 * 4) >> SL_STATE_SHIFT) & 0x7;
    if slot_state != SL_STATE_ADDRESSED {
        return None; // Addressed 未兑现——fail-visible
    }
    // (16) Configure Endpoint（ADD = Slot|EP1IN——**QEMU configure 硬
    //      校验 ADD bits[1:0]==0b01：EP0 禁重加**（其 Address 域已配
    //      置，重加即 CC_TRB_ERROR——揭雷⑩源码实录）；CtxEntries=2；
    //      EP1 IN 上下文 type=Interrupt IN MaxPacket=8 Interval=10
    //      DCS=1 avg=8）。
    frame_wr32(ictx, 4, ADD_SLOT | ADD_EP1);
    frame_wr32(
        ictx,
        slot_off + 4,
        2u32 << SL_ENTRIES_SHIFT | (port as u32) << SL_PORT_SHIFT,
    );
    let ep1_off = 32 + EP_CTX_STRIDE * EP1IN_IDX;
    frame_wr32(ictx, ep1_off, 10u32 << EP_INTERVAL_SHIFT); // FS 中断 ms 域
    frame_wr32(
        ictx,
        ep1_off + 4,
        (EP_TYPE_INTR_IN << EP_TYPE_SHIFT) | ((KBD_REPORT_LEN as u32) << EP_MAXPKT_SHIFT),
    );
    frame_wr64(ictx, ep1_off + 8, ep1_ring | u64::from(EP_DCS));
    frame_wr32(ictx, ep1_off + 16, 8);
    let (cslot, _trb) = cmd_submit(
        &mut dev,
        u32::try_from(ictx).ok()?,
        0,
        0,
        TRB_CONFIGURE_EP,
        slot_id,
    )?;
    if cslot != slot_id {
        return None; // slot 失配——fail-visible
    }
    dev.dev_ctx = dev_ctx;
    dev.slot_state = (frame_rd32(dev_ctx, 3 * 4) >> SL_STATE_SHIFT) & 0x7;
    dev.ep1_state = frame_rd32(dev_ctx, EP_CTX_STRIDE * EP1IN_IDX) & 0x7;
    if dev.slot_state != SL_STATE_CONFIGURED {
        return None; // Configured 未兑现——fail-visible
    }
    // (17) SET_PROTOCOL(boot) + SET_IDLE(0) 类请求（boot 报告格式单
    //      事实源——无数据段控制传输双联）。
    dev.boot_proto = ctl_nodata(&mut dev, SET_PROTOCOL_RT, SET_PROTOCOL_REQ, 0, 0)
        && ctl_nodata(&mut dev, SET_IDLE_RT, SET_IDLE_REQ, 0, 0);
    // (18) 登记（bring-up 成功常驻域）。
    *STATE_LOCKED.lock() = Some(dev);
    STATE_LOCKED.lock().as_ref().copied()
}

/// EP0 无数据段控制传输（SET_PROTOCOL / SET_IDLE——Setup(IDT) +
/// Status(IN) 双 TRB 单门铃）。
fn ctl_nodata(
    dev: &mut XhciDev,
    bm_request_type: u8,
    b_request: u8,
    wvalue: u16,
    windex: u16,
) -> bool {
    if !dev.ep0.has_room(2) {
        return false; // EP0 环界域守卫
    }
    // Setup 包 8 B（LE 打包 IDT 内嵌——bmRequestType/bRequest/wValue/
    // wIndex/wLength 五域）。
    let w0 = u32::from_le_bytes([
        bm_request_type,
        b_request,
        wvalue as u8,
        (wvalue >> 8) as u8,
    ]);
    let w1 = u32::from_le_bytes([windex as u8, (windex >> 8) as u8, 0, 0]);
    // Setup TRB：IDT=1 + TRT=00（无数据段）。
    let _ = dev
        .ep0
        .post(w0, w1, 0, (TRB_SETUP << TRB_TYPE_SHIFT) | TRB_IDT);
    // Status TRB：DIR=IN（无数据段方向域）+ IOC=1。
    let _ = dev.ep0.post(
        0,
        0,
        0,
        (TRB_STATUS << TRB_TYPE_SHIFT) | TRB_DIR_IN | TRB_IOC,
    );
    doorbell(dev, dev.slot, DB_EP0);
    let deadline = ostd::time::now() + XFER_BUDGET;
    while ostd::time::now() < deadline {
        if let Some((ty, cc, slot, ep, _param)) = ev_pop(dev) {
            if ty == TRB_TRANSFER_EVENT && slot == dev.slot && ep == DB_EP0 {
                return cc == CC_SUCCESS;
            }
            // 其他事件吞入继续
        }
        core::hint::spin_loop();
    }
    false // 预算耗尽 fail-visible
}

/// EP1 IN 真件击发（Normal TRB 单目 8 B + IOC——usb-kbd 报告拉取域）。
fn ep1_kick(dev: &mut XhciDev) -> bool {
    if !dev.ep1.has_room(0) {
        return false; // EP1 环界域守卫（预算域逐目消费零溢出）
    }
    let data_lo = u32::try_from(dev.ep1_data).unwrap_or(0);
    // Normal TRB：Data Buffer = ep1_data 帧；Transfer Length = 8 B；
    // IOC=1（事件环 Transfer Event 源）。
    dev.ep1.post(
        data_lo,
        0,
        KBD_REPORT_LEN as u32 & TRB_TL_MASK,
        (TRB_NORMAL << TRB_TYPE_SHIFT) | TRB_IOC,
    );
    doorbell(dev, dev.slot, DB_EP1_IN);
    true
}

/// EP1 真件字节流有界轮询（Transfer Event CC=1 → 8 B boot 报告回读）。
///
/// 返回 `Some([u8; 8])` = 真件报告；`None` = 预算耗尽/完成码失配
/// fail-visible。内部先击发后轮询（拉取语义——器件域无变更时 NAK，
/// 预算域覆盖注入窗）。
pub fn ep1_poll_report(dev: &mut XhciDev) -> Option<[u8; 8]> {
    if !ep1_kick(dev) {
        return None; // 环界域守卫 fail-visible
    }
    let deadline = ostd::time::now() + XFER_BUDGET;
    while ostd::time::now() < deadline {
        if let Some((ty, cc, slot, ep, _param)) = ev_pop(dev) {
            if ty == TRB_TRANSFER_EVENT && slot == dev.slot && ep == DB_EP1_IN {
                if cc != CC_SUCCESS {
                    return None; // 完成码失配 fail-visible
                }
                let mut rep = [0u8; KBD_REPORT_LEN];
                for (i, b) in rep.iter_mut().enumerate() {
                    // SAFETY: ep1_data 帧域内 1 B volatile 读。
                    *b = unsafe { read_volatile((dev.ep1_data + i as u64) as *const u8) };
                }
                return Some(rep);
            }
            // 其他事件（EP0/端口变）吞入继续
        }
        core::hint::spin_loop();
    }
    None // 预算耗尽 fail-visible
}

// ---------------------------------------------------------------------------
// 语义核（TRB 打包矩阵 + 输入上下文金值 + 门铃算术 + 事件解码——纯函数回归锚）
// ---------------------------------------------------------------------------

/// 门铃目标算术语义核（EP0=1 / EP1 IN=3——spec 6.5 端点号算术：EP id =
/// 2×n-1 OUT / 2×n IN，EP0 恒 1）。
pub fn doorbell_semantic() -> bool {
    DB_EP0 == 1 && DB_EP1_IN == 3 && DB_EP1_IN == 2 + 1
}

/// TRB 打包语义核（Normal TL 域 / Setup IDT+TRT / Status DIR+IOC /
/// Link TC——四型 dword 域全谱回环）。
pub fn trb_semantic() -> bool {
    // (a) Normal：TL 17 位域回环（8 B 报告域）。
    let tl = KBD_REPORT_LEN as u32 & TRB_TL_MASK;
    let tl_ok = tl == 8 && TRB_TL_MASK == 0x1_FFFF;
    // (b) Setup：IDT + TRT=00（无数据段）——SET_PROTOCOL 打包金值
    //     （bmRequestType@byte0 + bRequest@byte1 LE——0x0000_0B21）。
    let sp_w0 = u32::from_le_bytes([SET_PROTOCOL_RT, SET_PROTOCOL_REQ, 0, 0]);
    let sp_ok = sp_w0 == 0x0000_0B21 && SET_PROTOCOL_RT == 0x21 && SET_PROTOCOL_REQ == 0x0B;
    // (c) Status：DIR=IN + IOC。
    let st = (TRB_STATUS << TRB_TYPE_SHIFT) | TRB_DIR_IN | TRB_IOC;
    let st_ok = (st >> TRB_TYPE_SHIFT) & TRB_TYPE_MASK == TRB_STATUS
        && st & TRB_DIR_IN != 0
        && st & TRB_IOC != 0;
    // (d) Link：TC + C + 类型域回环。
    let lk = (TRB_LINK << TRB_TYPE_SHIFT) | TRB_TC | TRB_C;
    let lk_ok = (lk >> TRB_TYPE_SHIFT) & TRB_TYPE_MASK == TRB_LINK && lk & TRB_C != 0;
    // (e) 类型域边界：32/33/34 事件族不与命令族重叠。
    let ty_ok = TRB_TRANSFER_EVENT == 32
        && TRB_CMD_COMPLETE == 33
        && TRB_PORT_CHANGE == 34
        && (TRB_TRANSFER_EVENT & TRB_TYPE_MASK) == TRB_TRANSFER_EVENT;
    tl_ok && sp_ok && st_ok && lk_ok && ty_ok
}

/// 输入上下文金值语义核（ADD 旗标三态 / slot 上下文 speed·port·entries /
/// EP 上下文 type·MaxPacket·Interval·DCS——Address 与 Configure 双相装配
/// 回环）。
pub fn ctx_semantic() -> bool {
    // (a) ADD 旗标域：Address = Slot|EP0（0b0011）；Configure =
    // Slot|EP1IN（0b1001——EP0 禁重加，揭雷⑩；EP1IN = bit3，揭雷⑨）。
    let addr_add = ADD_SLOT | ADD_EP0;
    let conf_add = ADD_SLOT | ADD_EP1;
    let add_ok = addr_add == 0b0011 && conf_add == 0b1001 && conf_add & !addr_add == ADD_EP1;
    // (b) slot 上下文：speed=FS(1) / port / CtxEntries 双相（1→2）。
    let s0 = 1u32 << SL_SPEED_SHIFT;
    let s1_addr = 1u32 << SL_ENTRIES_SHIFT | 1u32 << SL_PORT_SHIFT;
    let s1_conf = 2u32 << SL_ENTRIES_SHIFT | 1u32 << SL_PORT_SHIFT;
    let sl_ok = (s0 >> SL_SPEED_SHIFT) == SPEED_FS
        && (s1_addr & 0xF) == 1
        && (s1_conf & 0xF) == 2
        && (s1_addr >> SL_PORT_SHIFT) == 1;
    // (c) EP0 上下文：type=Control(4) / MaxPacket=8 / CErr=3。
    let e0 =
        (3u32 << EP_CERR_SHIFT) | (EP_TYPE_CONTROL << EP_TYPE_SHIFT) | (8u32 << EP_MAXPKT_SHIFT);
    let e0_ok = ((e0 >> EP_TYPE_SHIFT) & 0x7) == EP_TYPE_CONTROL
        && (e0 >> EP_MAXPKT_SHIFT) == 8
        && ((e0 >> EP_CERR_SHIFT) & 0x3) == 3;
    // (d) EP1 IN 上下文：type=Interrupt IN(6) / MaxPacket=8 / Interval=10。
    let e1 = (EP_TYPE_INTR_IN << EP_TYPE_SHIFT) | ((KBD_REPORT_LEN as u32) << EP_MAXPKT_SHIFT);
    let e1_i = 10u32 << EP_INTERVAL_SHIFT;
    let e1_ok = ((e1 >> EP_TYPE_SHIFT) & 0x7) == EP_TYPE_INTR_IN
        && (e1 >> EP_MAXPKT_SHIFT) == 8
        && ((e1 >> EP_CERR_SHIFT) & 0xFF) == 0
        && (e1_i >> EP_INTERVAL_SHIFT) == 10;
    // (e) DCS 位 + 状态码域：Addressed=2 / Configured=3（QEMU 实录
    // 口径——揭雷⑧）回环。
    let dcs_ok = EP_DCS == 1
        && SL_STATE_ADDRESSED == 2
        && SL_STATE_CONFIGURED == 3
        && SL_STATE_CONFIGURED > SL_STATE_ADDRESSED;
    add_ok && sl_ok && e0_ok && e1_ok && dcs_ok
}

/// 事件环解码语义核（type/CC/slot/ep 位域回环 + 环界域 + OP 偏移对账 +
/// 布尔电域零碰撞）。
pub fn event_semantic() -> bool {
    // (a) 事件 dword 打包回环：cc@dw2[31-24] / type@dw3[15-10] /
    //     ep@dw3[23-16] / slot@dw3[31-24]。
    let d2 = (CC_SUCCESS << EV_CC_SHIFT) | 0x1234; // 状态域混入残留位
    let d3 = (TRB_TRANSFER_EVENT << TRB_TYPE_SHIFT)
        | (DB_EP1_IN << EV_EP_SHIFT)
        | (5u32 << EV_SLOT_SHIFT)
        | TRB_C;
    let dec_ok = ((d2 >> EV_CC_SHIFT) & 0xFF) == CC_SUCCESS
        && ((d3 >> TRB_TYPE_SHIFT) & TRB_TYPE_MASK) == TRB_TRANSFER_EVENT
        && ((d3 >> EV_EP_SHIFT) & 0xFF) == 3
        && ((d3 >> EV_SLOT_SHIFT) & 0xFF) == 5
        && d3 & TRB_C == 1;
    // (b) 环界域：RING_N=16 × 16 B = 256 B 单帧；ER_N=32 × 16 B = 512 B
    //     半帧；TRB 16 B 步进对齐。
    let lay_ok = RING_N * TRB_BYTES == 256
        && ER_N * TRB_BYTES == 512
        && TRB_BYTES == 16
        && ERST_ENTRY_BYTES == 16
        && DCBAA_N * 8 == 512
        && EP_CTX_STRIDE == 32
        && EP1IN_IDX == 3;
    // (c) OP/CAP 偏移域事实源对账 + USBCMD/USBSTS 布尔电域。
    let op_ok = OP_USBCMD == 0x00
        && OP_USBSTS == 0x04
        && OP_CRCR == 0x18
        && OP_DCBAAP == 0x30
        && OP_CONFIG == 0x38
        && OP_PORTS == 0x400
        && PORT_STRIDE == 0x10
        && HCC_CAPLENGTH == 0x00
        && HCC_HCS1 == 0x04
        && HCC_HCS2 == 0x08
        && HCC_HCC1 == 0x0C
        && HCC_HCC2 == 0x10
        && HCC_VERSION == 0x14;
    // (d) 布尔电域：Cycle/TC/CHAIN/IOC/IDT/DIR + USBCMD/USBSTS 零碰撞。
    let bits_ok = TRB_C == 1
        && TRB_TC == 4
        && TRB_CHAIN == 0x10
        && TRB_IOC == 0x20
        && TRB_IDT == 0x40
        && TRB_DIR_IN == 0x1_0000
        && (TRB_IOC & TRB_IDT) == 0
        && (TRB_C & TRB_TC) == 0
        && CMD_RS == 1
        && CMD_HCRST == 2
        && CMD_INTE == 4
        && STS_HCH == 1
        && STS_CNR == 0x800
        && (CMD_RS & CMD_HCRST) == 0;
    dec_ok && lay_ok && op_ok && bits_ok && doorbell_semantic()
}

// ---------------------------------------------------------------------------
// 中断面（M58-XHCIIRQ 笔109——PCI INTx LevelLow 路由 + IMAN/IMOD 武装
// + 桩钩子计数：e1k 中断面同谱，通知/数据双车道分域）
// ---------------------------------------------------------------------------

/// xHCI 中断面 runtime 基址缓存（ISR 语境零锁域——STATE_LOCKED 死锁
/// 域封禁：钩子注册先于武装置位，武装后恒非零）。
static XHCI_RT_BASE: AtomicU64 = AtomicU64::new(0);
/// IRQ 总送达计数（ISR 语境——IMAN.IP 判读域）。
pub static XHCI_IRQ: AtomicU64 = AtomicU64::new(0);
/// spurious 计数（IP=0 送达——零悬挂守卫域）。
pub static XHCI_IRQ_SPUR: AtomicU64 = AtomicU64::new(0);

/// IRQ 桩钩子（IOAPIC→LAPIC 交付域——ISR 语境）：IMAN 读判 → IP 写 1
/// 清位（QEMU case 0x00 实录——写清即 INTx 电域解拉：xhci_intr_update
/// level = IP∧IE∧INTE 重算域）→ 计数。零环访问零分配（通知/数据双车
/// 道分域——环消费仍由主流程轮询车道承载，ISR 重入零风险）。
fn xhci_irq_hook() {
    let rt = XHCI_RT_BASE.load(Ordering::Acquire);
    if rt == 0 {
        return;
    }
    let iman = rd32(rt, RT_IMAN);
    if iman & IMAN_IP != 0 {
        // IP 写 1 清位 + IE 守恒（单写双效——QEMU case 0x00 域）。
        wr32(rt, RT_IMAN, IMAN_IP | (iman & IMAN_IE));
        XHCI_IRQ.fetch_add(1, Ordering::AcqRel);
    } else {
        XHCI_IRQ_SPUR.fetch_add(1, Ordering::AcqRel);
    }
}

/// xHCI 中断面 bring-up 成果登记面（t184 断言面——M58-XHCIIRQ 笔109）。
#[derive(Clone, Copy)]
pub struct XhciIrqFace {
    /// PCI 中断 pin（0x1 = INTA#）。
    pub pin: u8,
    /// PCI 中断 line（PIRQ 路由落点 ISA IRQ 号——SeaBIOS 装载事实源）。
    pub line: u8,
    /// IOAPIC 路由读回（(lo, hi) 双字——LevelLow 口径 vector/trigger/
    /// polarity/dest 位域）。
    pub entry: (u32, u32),
    /// IMOD 读出（0 = 零调制即断言域）。
    pub imod: u32,
    /// USBCMD 读出（INTE bit2 武装判据——三条件之根）。
    pub usbcmd: u32,
    /// USBSTS 读出（EINT bit3 事件状态域）。
    pub usbsts: u32,
    /// IMAN 读出（IE bit1 武装 + IP 清位判据）。
    pub iman: u32,
}

/// 中断面 bring-up（轮询数据面之上的通知车道）：IOAPIC probe（幂等）
/// → PCI int pin/line 读出 → LevelLow 路由（t170 预置域兑现——PCI
/// INTx 电域口径；IP 清位驱动解拉，布尔电平模型风暴域免疫实录随批）
/// → 钩子注册 → USBCMD.INTE 武装（三条件之根）→ IMAN stale IP 清位 +
/// IE 武装（单写双效）→ IMOD=0。未 bring-up = None；route 读回失配 =
/// None fail-visible。
pub fn interrupt_face_up(frames: &FrameAllocator) -> Option<XhciIrqFace> {
    let dev = STATE_LOCKED.lock().as_ref().copied()?;
    // IOAPIC probe（幂等——e1k 中断面同谱；版本/目数取证面由 t166 承载）。
    let _apic = crate::ioapic::probe(frames)?;
    // PCI int pin/line 双字节读出（SeaBIOS 装载事实源）。
    let w = pci_read_dword(0, dev.slot_pci, 0, PCI_OFF_INTR);
    let line = (w & 0xFF) as u8;
    let pin = ((w >> 8) & 0xFF) as u8;
    if line == 0 || line > 15 || pin == 0 || pin > 4 {
        crate::console::serial_log_bytes(b"xhci: int line miss\n");
        return None;
    }
    // LevelLow 路由 + 读回对账（PCI INTx 电域口径——t170 RouteProfile
    // 预置域兑现；e1000 EdgeHigh 金值域零扰）。
    let entry = crate::ioapic::route_profile(
        line,
        crate::ioapic::XHCI_IRQ_VECTOR,
        crate::ioapic::RouteProfile::LevelLow,
    )
    .ok()?;
    // 钩子注册先于武装（投递窗口契约——kbd/aux/e1k 同谱）+ rt 基址
    // ISR 语境零锁缓存。
    XHCI_RT_BASE.store(dev.rt, Ordering::Release);
    ostd::interrupt::stubs::set_xhci_hook(xhci_irq_hook);
    // 武装序：USBCMD.INTE（三条件之根——QEMU xhci_intr_raise/update
    // 源码实录：IP∧IE∧INTE → level）。
    wr32(dev.op, OP_USBCMD, rd32(dev.op, OP_USBCMD) | CMD_INTE);
    // IMAN：stale IP 写 1 清位 + IE 武装（单写双效——QEMU case 0x00）。
    wr32(dev.rt, RT_IMAN, IMAN_IP | IMAN_IE);
    // IMOD=0（零调制——事件即断言域）。
    wr32(dev.rt, RT_IMOD, 0);
    Some(XhciIrqFace {
        pin,
        line,
        entry,
        imod: rd32(dev.rt, RT_IMOD),
        usbcmd: rd32(dev.op, OP_USBCMD),
        usbsts: rd32(dev.op, OP_USBSTS),
        iman: rd32(dev.rt, RT_IMAN),
    })
}

/// 中断面计数读面（(总送达, spurious) 二元——t184 断言域）。
pub fn irq_counts() -> (u64, u64) {
    (
        XHCI_IRQ.load(Ordering::Acquire),
        XHCI_IRQ_SPUR.load(Ordering::Acquire),
    )
}

/// IMAN 取证读面（武装后/事件后 IP/IE 位域——t184 断言域）。
pub fn iman_read() -> Option<u32> {
    let dev = STATE_LOCKED.lock().as_ref().copied()?;
    Some(rd32(dev.rt, RT_IMAN))
}

/// 中断面语义核（t184 NEG 段执行体——纯函数零硬件依赖）。
pub fn irq_semantic() -> bool {
    // (a) 位域金值：IMAN_IP/IE、ERDP_EHB、USBCMD_INTE、USBSTS_EINT
    //     （QEMU hcd-xhci.c 宏实录对账——IMAN_IP=1<<0/IMAN_IE=1<<1/
    //     ERDP_EHB=1<<3/USBCMD_INTE=1<<2/USBSTS_EINT=1<<3）。
    let bits_ok = IMAN_IP == 1
        && IMAN_IE == 2
        && ERDP_EHB == 8
        && CMD_INTE == 4
        && STS_EINT == 8
        && (IMAN_IP & IMAN_IE) == 0
        && (ERDP_EHB & IMAN_IE) == 0;
    // (b) 三条件断言组合（QEMU xhci_intr_update：IP∧IE∧INTE → level=1；
    //     任一缺位 → level=0 电域解拉）。
    let tri_ok = (IMAN_IP != 0 && IMAN_IE != 0 && CMD_INTE != 0) && (IMAN_IE & CMD_INTE) == 0;
    // (c) EHB 守卫域：pending 时 raise 早退（丢通知窗竞态实录——消费
    //     侧 ERDP|EHB 回写清域纪律；EHB 与 IP 域分属 ERDP/IMAN 寄存器）。
    let ehb_ok = (ERDP_EHB >> 3) == 1 && (ERDP_EHB & IMAN_IP) == 0;
    // (d) 向量域：0x45 与 e1000 0x44 分域零碰撞（IOAPIC 输入线独立）。
    let vec_ok = crate::ioapic::XHCI_IRQ_VECTOR == 0x45
        && crate::ioapic::E1K_IRQ_VECTOR == 0x44
        && crate::ioapic::XHCI_IRQ_VECTOR != crate::ioapic::E1K_IRQ_VECTOR;
    bits_ok && tri_ok && ehb_ok && vec_ok
}
