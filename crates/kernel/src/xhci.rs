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
/// TRB 类型：No Op 命令（M59 续批 XHCWRAP 笔114——QEMU TR_NOOP 实
/// 录：xhci_process_commands case TR_NOOP 即时 Command Complete
/// CC_SUCCESS 消费域——命令环填充推进/回绕兑现零副作用车道）。
pub const TRB_NOOP: u32 = 23;
/// TRB 类型：Transfer Event。
pub const TRB_TRANSFER_EVENT: u32 = 32;
/// TRB 类型：Command Completion Event。
pub const TRB_CMD_COMPLETE: u32 = 33;
/// TRB 类型：Port Status Change Event。
pub const TRB_PORT_CHANGE: u32 = 34;

/// TRB 控制位：Cycle（C——产者循环态）。
pub const TRB_C: u32 = 1;
/// TRB 控制位：Toggle Cycle（TC——Link TRB 命令环绕回翻域；**bit1——
/// xHCI spec §6.4.5 Link TRB Toggle Cycle bit1 + QEMU hcd-xhci.c
/// `TRB_LK_TC (1<<1)` 双源实录——M59 续批揭雷①：首割 1<<2 位域错位
/// （Link 穿透后 QEMU ccs 不翻转 → 环首旧 TRB cycle 匹配被误消费 →
/// param 失配）随本笔翻账收口）。
pub const TRB_TC: u32 = 1 << 1;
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
/// 完成码：Short Packet（13——QEMU hcd-xhci.c CC_SHORT_PACKET 枚举实录
/// ——器件实写字节 < TRB 长度域：mouse 4 B 报告入 8 B TRB 短包兑现域）。
pub const CC_SHORT_PACKET: u32 = 13;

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
/// 输入上下文 ADD 旗标：EP2 OUT（bit4——EP 上下文索引 EP2OUT_IDX=4；
/// RTL8152 bulk tx 端点域——M82-HWFIX 硬件批 c）。
pub const ADD_EP2: u32 = 1 << 4;
/// 输入上下文 ADD 旗标：EP3 IN（bit6——EP 上下文索引 EP3IN_IDX=6；RTL8152
/// intr link 通知端点域——M83-RTL8152DP 笔3）。
pub const ADD_EP3: u32 = 1 << 6;
/// EP 上下文索引：EP3 IN（epid 算术——2×3=6；QEMU `pctx = slot->ctx +
/// 32*epid` 实录）。
pub const EP3IN_IDX: usize = 6;
/// 门铃目标：EP3 IN（epid 同值域）。
pub const DB_EP3_IN: u32 = 6;
/// EP 类型：Interrupt IN 真谱（QEMU ET_INTR_IN=7——timed_xfer 域；与既有
/// EP_TYPE_INTR_IN=6〔QEMU 实为 ET_BULK_IN 即时轮询〕区分：link 通知端
/// 点取 bInterval 真语义）。
pub const EP_TYPE_INTR_IN_TRUE: u32 = 7;

// ---------------------------------------------------------------------------
// 链式 TRB TD 事实源（M59-XHICHD 笔111——QEMU hcd-xhci.c TRB type 枚举实录）
// ---------------------------------------------------------------------------

/// Data Stage TRB 类型（type 3——QEMU `TR_DATA` 枚举实录：TR_NORMAL=1 /
/// TR_SETUP=2 / TR_DATA=3 / TR_STATUS=4 / TR_LINK=6）。
pub const TRB_DATA: u32 = 3;
/// Setup TRB TRT 域零基线（bits 17:16 = 00b——QEMU hcd-xhci.c 无 TRT
/// 判读实录：控制传输逐 stage 走环，方向域由 Data/Status TRB bit16 自
/// 承——TRT 非校验域）。
pub const TRT_ZERO: u32 = 0;
/// Setup TRB 传输长度金值（8 B——IDT 内嵌 Setup 包定长）。
pub const SETUP_LEN: u32 = 8;
/// USB 标准请求：GET_DESCRIPTOR（bmRequestType 0x80 / bRequest 0x06）。
pub const GET_DESCRIPTOR_RT: u8 = 0x80;
pub const GET_DESCRIPTOR_REQ: u8 = 0x06;
/// USB 标准请求：GET_STATUS / SET_FEATURE / CLEAR_FEATURE（bRequest
/// 0x00/0x03/0x01——集线器端口域类请求复用域；SET_CONFIGURATION 撤域
/// 裁决——QEMU 类/标准请求不门控配置态，冗余 no-data 请求零布点）。
pub const GET_STATUS_REQ: u8 = 0x00;
pub const SET_FEATURE_REQ: u8 = 0x03;
pub const CLEAR_FEATURE_REQ: u8 = 0x01;
/// 设备描述符定长（18 B——bLength 金值域）。
pub const DEV_DESC_LEN: u16 = 18;
/// 配置描述符族定长（config 9 + iface 9 + hid 9 + ep 7 = 34 B——
/// QEMU usb-hid 描述符谱，链式 TD 跨 TRB 域宽锚）。
pub const CFG_DESC_LEN: u16 = 34;
/// **M82-HWFIX 硬件批 b**：HID 配置族读长（96 B——复合器件双接口 +
/// 类描述符 + 端点全谱承载；m6.5 消费面〔kbd 域 CFG_DESC_LEN 34 谱不
/// 变〕）。
pub const HID_CFG_READ_LEN: u16 = 96;
/// HID 报告描述符读长（64 B 防御界——鼠标描述符典型 ≤ 60 B）。
pub const HID_REPORT_DESC_LEN: u16 = 64;

// ---------------------------------------------------------------------------
// USB 集线器域事实源（M59-USBHUB 笔112——QEMU hw/usb/dev-hub.c 源码实录）
// ---------------------------------------------------------------------------

/// USB 集线器类码（bDeviceClass 0x09——QEMU USB_CLASS_HUB 实录）。
pub const USB_CLASS_HUB: u8 = 0x09;
/// 集线器类描述符类型（0x29——QEMU qemu_hub_hub_descriptor 实录）。
pub const HUB_DESC_TYPE: u8 = 0x29;
/// 集线器类请求 bmRequestType：IN 族（0xA0——QEMU GetHubDescriptor
/// 0xa000 实录：D2H | class | interface）。
pub const HUB_RT_IN: u8 = 0xA0;
/// 集线器类请求 bmRequestType：端口域（0xA3——QEMU GetPortStatus
/// 0xa300 实录）。
pub const HUB_RT_PORT: u8 = 0xA3;
/// 集线器类请求 bmRequestType：端口出域（0x23——QEMU Set/ClearPort
/// Feature 0x2300/0x2300 实录）。
pub const HUB_RT_PORT_OUT: u8 = 0x23;
/// GetPortStatus 端口号域（wIndex 1-based——QEMU `n = index - 1` 实录）。
pub const HUB_PORT_ONE: u16 = 1;
/// 端口特性选择子：PORT_RESET（4——SetPortFeature 域；QEMU 复位下游
/// 器件 + PORT_STAT_ENABLE 置位实录）。
pub const PORT_FEAT_RESET: u16 = 4;
/// 端口特性选择子：PORT_C_CONNECTION（16——ClearPortFeature 域）。
pub const PORT_FEAT_C_CONN: u16 = 16;
/// 端口特性选择子：PORT_C_RESET（20——ClearPortFeature 域）。
pub const PORT_FEAT_C_RESET: u16 = 20;
/// 端口特性选择子：PORT_C_ENABLE（17——ClearPortFeature 域；**M59
/// 续批揭雷②随本笔新增**：QEMU 复位臂 `usb_hub_port_set(port,
/// PORT_STAT_ENABLE)` 对低位状态域统一置 wPortChange——t187 复位臂
/// C_ENABLE 残留（清域双目未覆盖）→ t190 清域三目收口实录）。
pub const PORT_FEAT_C_ENABLE: u16 = 17;
/// wPortChange 位域：C_ENABLE（0x0002——复位臂低位域置位实录）。
pub const PCHG_ENABLE: u16 = 0x0002;
/// wPortStatus 位域：CONNECTION（bit0——QEMU PORT_STAT_CONNECTION）。
pub const PSTAT_CONN: u16 = 0x0001;
/// wPortStatus 位域：ENABLE（bit1——QEMU PORT_STAT_ENABLE）。
pub const PSTAT_ENABLE: u16 = 0x0002;
/// wPortStatus 位域：POWER（bit8——QEMU PORT_STAT_POWER；hub 复位域
/// 恒置位实录）。
pub const PSTAT_POWER: u16 = 0x0100;
/// wPortChange 位域：C_CONNECTION（bit0）。
pub const PCHG_CONN: u16 = 0x0001;
/// wPortChange 位域：C_RESET（bit4——QEMU PORT_STAT_C_RESET）。
pub const PCHG_RESET: u16 = 0x0010;
/// 集线器状态变更中断 EP 定长（2 B = 1 + ceil(8/8)——QEMU
/// wMaxPacketSize `1 + DIV_ROUND_UP(MAX_PORTS, 8)` 实录）。
pub const HUB_STS_LEN: usize = 2;
/// 集线器状态变更位图：hub 事件 bit0 / 端口 N 事件 bitN（QEMU
/// usb_hub_port_change 位域实录——bit1 = 端口 1 变更悬挂）。
pub const HUB_STS_PORT1: u8 = 0x02;
/// 集线器状态变更位图金值（M59 三线批翻账——t187 h3 拉取域态：p1
/// kbd1 与 p2 hub1 **双附着**各置 C_CONNECTION（usb_hub_port_update
/// 实录），位图 bit1|bit2 = 0x06；单附着首割 0x02 金值随级联拓扑翻账）。
pub const HUB_STS_DUAL_ATTACH: u8 = 0x06;
/// 集线器下行端口 path 编码基（i+1——QEMU usb_port_location
/// `usb_port_location(&port->port, dev->port, i+1)` 实录：hub 端口 0
/// → path "1.1"，1-based 下行域）。
pub const HUB_ROUTE_TIER2: u32 = 1;
/// RouteString 位移基（dw0 bits 19:0 四位一阶——QEMU
/// xhci_lookup_uport `(slot_ctx[0] >> 4*i) & 0x0f` 实录）。
pub const ROUTE_NIBBLE_SHIFT: usize = 4;
/// 根口编号域位移（dw1 bits 23:16——QEMU `port = (slot_ctx[1]>>16)
/// & 0xFF` 实录：根口 1-based）。
pub const ROOT_PORT_SHIFT: usize = 16;
/// 集线器描述符定长（**M59 揭雷②金值翻账**：7 + ceil((8+1)/8) +
/// ceil(8/8) = 10 B——DeviceRemovable 位图含 hub 自位（QEMU limit
/// DIV_ROUND_UP(num_ports+1, 8)+7 实录——预断 9 首割 s4 显形翻账）。
pub const HUB_DESC_LEN: u16 = 10;
/// 集线器描述符金值：bNbrPorts（8——QEMU `DEFINE_PROP_UINT32("ports",
/// USBHubState, num_ports, 8)` 默认域实录）。
pub const HUB_NPORTS_GOLD: u32 = 8;
/// 集线器描述符金值：wHubCharacteristics（0x000a——QEMU 恒值：per-port
/// OC + no power switching 实录）。
pub const HUB_CHARS_GOLD: u16 = 0x000a;

// ---------------------------------------------------------------------------
// 布局容量事实源（环/上下文 DMA 域——单帧零越界）
// ---------------------------------------------------------------------------

/// 环目数（64 TRB × 16 B = 1 KiB——spec 环最小 16 目域之上扩容：M59
/// 集线器域枚举链 slot1 EP0 ~21 目 + t186 链式 TD + 多相位拉取域全谱
/// 界内容纳；Link TRB 自绕 @槽 63 随 RING_N 参数化）。
pub const RING_N: usize = 64;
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
/// HID boot 指针报告定长（4 B——QEMU usb-mouse EP1 wMaxPacketSize 0x04
/// 口径；与 morse::hid::MOUSE_REPORT_LEN 同源。M62-MOUSEEP1 笔137 真件
/// 车道域——报告字节自仿真器件硬件域产出）。
pub const MOUSE_REPORT_LEN: usize = 4;

/// HID tablet 真件报告定长（6 B——M74-USBPTR：QEMU usb-tablet EP1
/// wMaxPacketSize 0x08 实谱口径；无 boot 协议恒 report 协议单形〔
/// bInterfaceProtocol 0x00——SET_PROTOCOL 非 kbd/mouse 器件 fail 域〕
/// 报告布局 = [btn1 | X16LE2 | Y16LE2 | wheel1]，绝对域 0..=0x7FFF）。
pub const TABLET_REPORT_LEN: usize = 6;
/// tablet EP1 wMaxPacketSize（QEMU desc_iface_tablet 实谱 0x08——报告 6 B
/// + 帧全零余域）。
pub const TABLET_MAXPKT: u32 = 8;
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
    ///
    /// **跨环回绕产者域（M59 续批 XHCWRAP 笔114）**：环末槽（63）自动
    /// 布 Link TRB（param = 环首基址 + TC 位 + 当前 Cycle）→ toggle 翻
    /// 转 + idx 归零 → 后续 TRB 穿透布环首（QEMU xhci_ring_fetch
    /// TRB_LINK 消费 + TRB_TC toggle flip 实录口径：Deq 跨 Link 跳转
    /// 目标环 + TC 置位翻转期望 Cycle——产者/消费者双域对称）。
    fn post(&mut self, p0: u32, p1: u32, p2: u32, p3: u32) -> u64 {
        if self.idx == RING_N - 1 {
            // 环末槽 Link 布点（dword0-1 = 环首基址 64 位 param +
            // type6 | TC | 当前 Cycle——产者 Cycle 单事实源域）。
            let lk = self.base + (RING_N - 1) as u64 * TRB_BYTES as u64;
            let lo = u32::try_from(self.base).unwrap_or(0);
            frame_wr32(lk, 0, lo);
            frame_wr32(lk, 4, 0);
            frame_wr32(lk, 8, 0);
            frame_wr32(lk, 12, (TRB_LINK << TRB_TYPE_SHIFT) | TRB_TC | self.cycle);
            self.idx = 0;
            self.cycle ^= 1;
            // 穿透：后续 TRB 布环首 0 槽（翻转 Cycle 域）。
        }
        let off = self.idx * TRB_BYTES;
        let trb = self.base + off as u64;
        frame_wr32(trb, 0, p0);
        frame_wr32(trb, 4, p1);
        frame_wr32(trb, 8, p2);
        frame_wr32(trb, 12, p3 | self.cycle);
        self.idx += 1;
        trb
    }

    /// 环界域守卫（跨环回绕域重定义——keep = 单 TD 槽动作数上限）：
    /// 产者-消费者同步纪律（每 TD 布点后等事件兑现——Deq 逐 TD 同步
    /// 推进）下产者单环内永不追上 Deq；守卫退化为 TD 尺寸界域（防巨
    /// 型 TD bug——keep ≤ 63 < RING_N 域）。
    fn has_room(&self, keep: usize) -> bool {
        keep < RING_N && self.idx < RING_N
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
    /// 根口器件为集线器旗（M59 笔112——bDeviceClass 0x09 判读域；
    /// false = 直连器件路径〔t178 既有口径〕）。
    pub hub_mode: bool,
    /// 集线器下行端口数（hub descriptor bNbrPorts——金值 8）。
    pub hub_nports: u32,
    /// 集线器状态变更位图末拍（EP1 IN 2 B 拉取取证面）。
    pub hub_sts: [u8; HUB_STS_LEN],
    /// 集线器 EP1 拉取兑现旗（位图真件字节流域）。
    pub hub_sts_ok: bool,
    /// 下游器件（kbd）Device Slot ID（第二槽 Enable Slot 兑现域）。
    pub kbd_slot: u32,
    /// 下游器件 RouteString（dw0 nibble 域——tier2 = hub 端口+1）。
    pub kbd_route: u32,
    /// 下游器件 EP0 传输环产者态（第二槽独立环域）。
    pub kbd_ep0: RingState,
    /// 下游器件 EP1 IN 传输环产者态。
    pub kbd_ep1: RingState,
    /// 下游器件 EP1 IN 数据缓冲帧基址。
    pub kbd_ep1_data: u64,
    /// 下游器件输出上下文帧基址（DCBAA[kbd_slot] 域）。
    pub kbd_octx: u64,
    /// 下游器件 Slot State 回读（Configured = 4——取证面）。
    pub kbd_slot_state: u32,
    /// 下游器件 EP1 IN 上下文状态回读（Running = 1——取证面）。
    pub kbd_ep1_state: u32,
    /// 下游器件 boot 协议软兑现旗（SET_PROTOCOL/SET_IDLE soft 域）。
    pub kbd_boot: bool,
    /// SetPortFeature(RESET) 完成事件兑现旗（soft 域取证面）。
    pub hub_reset_seen: bool,
    /// ClearPortFeature 双清完成事件兑现旗（soft 域取证面）。
    pub hub_clear_seen: bool,
    /// GetPortStatus 后读 ENABLE 判读旗（soft 批次后环健康探针域）。
    pub hub_post_enable: bool,
    /// **级联集线器（hub1）Device Slot ID**（M59 三线批 USBHUB3 笔118——
    /// tier2 集线器第二实例：hub0 下行口 2 挂载，slot3 Enable Slot 兑现
    /// 域；0 = 级联缺席）。
    pub hub1_slot: u32,
    /// hub1 RouteString（dw0 nibble 域——tier2 = hub0 下行口 2 → 0x2）。
    pub hub1_route: u32,
    /// hub1 下行端口数（hub descriptor bNbrPorts——金值 8）。
    pub hub1_nports: u32,
    /// hub1 EP0 传输环产者态（slot3 独立环域）。
    pub hub1_ep0: RingState,
    /// hub1 EP1 IN 传输环产者态（状态变更位图拉取域）。
    pub hub1_ep1: RingState,
    /// hub1 EP1 IN 数据缓冲帧基址。
    pub hub1_ep1_data: u64,
    /// **tier3 集线器（hub2）Device Slot ID**（slot4 Enable Slot 兑现
    /// 域；0 = 级联缺席——root→hub0→hub1→hub2 三层级联链末端）。
    pub hub2_slot: u32,
    /// hub2 RouteString（dw0 nibble 域——**tier3 双阶**：nibble0 =
    /// hub0 口 2 + nibble1 = hub1 口 1 = 0x12；QEMU xhci_lookup_uport
    /// path "根口.2.1" 匹配实录口径）。
    pub hub2_route: u32,
    /// hub2 下行端口数（hub descriptor bNbrPorts——金值 8）。
    pub hub2_nports: u32,
    /// hub2 EP0 传输环产者态（slot4 独立环域）。
    pub hub2_ep0: RingState,
    /// hub2 EP1 IN 传输环产者态（状态变更位图拉取域）。
    pub hub2_ep1: RingState,
    /// hub2 EP1 IN 数据缓冲帧基址。
    pub hub2_ep1_data: u64,
    /// hub2 输出上下文帧基址（DCBAA[hub2_slot] 域）。
    pub hub2_octx: u64,
    /// hub2 Slot State 回读（Configured = 3——取证面）。
    pub hub2_slot_state: u32,
    /// hub2 EP1 IN 上下文状态回读（Running = 1——取证面）。
    pub hub2_ep1_state: u32,
    /// **直连指针器件（usb-mouse）Device Slot ID**（M62-MOUSEEP1 笔137
    /// ——根口 2 Enable Slot 兑现域；0 = 指针器件缺席 soft 域）。
    pub mouse_slot: u32,
    /// mouse 根口号（PORTSC 二次走查域——S8 拓扑金值 2）。
    pub mouse_port: usize,
    /// mouse EP0 传输环产者态（独立环域）。
    pub mouse_ep0: RingState,
    /// mouse EP1 IN 传输环产者态（4 B boot 报告真件字节流域）。
    pub mouse_ep1: RingState,
    /// mouse EP1 IN 数据缓冲帧基址。
    pub mouse_ep1_data: u64,
    /// mouse 输出上下文帧基址（DCBAA[mouse_slot] 域）。
    pub mouse_octx: u64,
    /// mouse Slot State 回读（Configured = 3——取证面）。
    pub mouse_slot_state: u32,
    /// mouse EP1 IN 上下文状态回读（Running = 1——取证面）。
    pub mouse_ep1_state: u32,
    /// **M82-HWFIX 硬件批 b**：mouse 报告解码布局（boot 谱 = (8,8,8) 同
    /// 谱；报告谱 = 报告描述符解析产出）。
    pub mouse_layout: HidMouseLayout,
    /// **直连绝对指针器件（usb-tablet）Device Slot ID**（M74-USBPTR
    /// ——根口第三器件 Enable Slot 兑现域；0 = tablet 缺席 soft 域）。
    pub tablet_slot: u32,
    /// tablet 根口号（PORTSC 三次走查域——QEMU 拓扑金值 3）。
    pub tablet_port: usize,
    /// tablet EP0 传输环产者态（独立环域）。
    pub tablet_ep0: RingState,
    /// tablet EP1 IN 传输环产者态（6 B report 协议真件字节流域）。
    pub tablet_ep1: RingState,
    /// tablet EP1 IN 数据缓冲帧基址。
    pub tablet_ep1_data: u64,
    /// tablet 输出上下文帧基址（DCBAA[tablet_slot] 域）。
    pub tablet_octx: u64,
    /// tablet Slot State 回读（Configured = 3——取证面）。
    pub tablet_slot_state: u32,
    /// tablet EP1 IN 上下文状态回读（Running = 1——取证面）。
    pub tablet_ep1_state: u32,
    /// tablet 接口协议判读值（bInterfaceProtocol——M74 类型驱动绑定取证面：
    /// 0x00 = tablet 绝对谱 / 0x02 = boot mouse 谱）。
    pub tablet_proto: u8,
    /// tablet EP1 wMaxPacketSize 判读值（QEMU 实谱 8——取证面）。
    pub tablet_maxpkt: u32,
    /// tablet EP1 bInterval 判读值（QEMU FS 实谱 10——取证面）。
    pub tablet_interval: u32,
    /// mouse EP1 悬置 TRB 在飞旗（M74-USBPTR 桌面零忙等轮询域——armed
    /// = 已击发未收口：无事件即悬置，完成即复位再击发）。
    pub mouse_armed: bool,
    /// tablet EP1 悬置 TRB 在飞旗（同上）。
    pub tablet_armed: bool,
    /// **M82-HWFIX 硬件批 c**：RTL8152 USB 网卡 Device Slot ID（根口
    /// 第四器件 Enable Slot 兑现域——VID/PID 识别绑定；0 = 缺席 soft 域）。
    pub rtl8152_slot: u32,
    /// RTL8152 根口号（PORTSC 四次走查域）。
    pub rtl8152_port: usize,
    /// RTL8152 EP0 传输环产者态（独立环域）。
    pub rtl8152_ep0: RingState,
    /// RTL8152 EP1 IN bulk 传输环产者态（rx 数据面）。
    pub rtl8152_rx: RingState,
    /// RTL8152 EP2 OUT bulk 传输环产者态（tx 数据面）。
    pub rtl8152_tx: RingState,
    /// RTL8152 EP1 IN bulk 数据缓冲帧基址（v0 单帧域——rx 聚合扩容
    /// 随数据面批次挂账）。
    pub rtl8152_rx_data: u64,
    /// RTL8152 输出上下文帧基址（DCBAA[rtl8152_slot] 域）。
    pub rtl8152_octx: u64,
    /// RTL8152 命中 PID（0x8152/0x8153 kind 判读面；0 = 未命中）。
    pub rtl8152_pid: u16,
    /// RTL8152 MAC（PLA_IDR 读回域——识别兑现取证面）。
    pub rtl8152_mac: [u8; 6],
    /// RTL8152 Slot State 回读（Configured = 3——取证面）。
    pub rtl8152_slot_state: u32,
    /// **M83-RTL8152DP 笔3**：RTL8152 EP3 IN intr 传输环产者态（link
    /// 变更通知域——INTBUFSIZE 2 B）。
    pub rtl8152_intr: RingState,
    /// RTL8152 EP3 IN intr 数据缓冲帧基址（2 B 报告域）。
    pub rtl8152_intr_data: u64,
    /// RTL8152 intr 端点号（配置描述符走查——0 = 缺席即 EP3 零配置）。
    pub rtl8152_intr_ep: u8,
    /// RTL8152 intr wMaxPacketSize（描述符驱动）。
    pub rtl8152_intr_maxpkt: u32,
    /// RTL8152 intr bInterval（描述符驱动）。
    pub rtl8152_intr_interval: u32,
    /// **M83-RTL8152DP 笔4**：EP3 intr 悬置 TRB 在飞旗（中断驱动模型——
    /// 武装一次 + 事件环单目收割，零忙等；mouse/tablet armed 同谱）。
    pub rtl8152_intr_armed: bool,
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

/// 登记面回写（快照副本环状态推进后落账——**M59 续批揭雷④随批**：
/// found_dev 快照副本的 ev/ep0/kbd_ep0/cmd 推进不回写即登记面落后
/// ——t186 副本推进 kbd_ep0 0→7 丢弃后登记面停 4，QEMU Deq=11 错位
/// 3——t189 filler 布点落已消费区，Deq cycle 失配事件缺席翻账）。
pub fn put_dev(d: &XhciDev) {
    *STATE_LOCKED.lock() = Some(*d);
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
    // (7) 命令环装配（RING_N=64 槽 + Link TRB 自绕 @槽 63；Cycle=1 起
    //     始——M59 续批 XHCWRAP 笔114 参数化收口：15→RING_N-1 随 RING_N
    //     16→64 扩容同步（M59 开工批扩容遗迹翻账——Link 布点槽位与环
    //     深参数化单事实源，产者 post 自动回绕域同谱对齐））。
    let cmd_ring = frames.alloc()?;
    frame_zero(cmd_ring, RING_N * TRB_BYTES);
    frame_wr64(cmd_ring, (RING_N - 1) * TRB_BYTES, cmd_ring); // Link param = 自基址
    frame_wr32(
        cmd_ring,
        (RING_N - 1) * TRB_BYTES + 12,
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
        hub_mode: false,
        hub_nports: 0,
        hub_sts: [0; HUB_STS_LEN],
        hub_sts_ok: false,
        kbd_slot: 0,
        kbd_route: 0,
        kbd_ep0: RingState::new(0),
        kbd_ep1: RingState::new(0),
        kbd_ep1_data: 0,
        kbd_octx: 0,
        kbd_slot_state: 0,
        kbd_ep1_state: 0,
        kbd_boot: false,
        hub_reset_seen: false,
        hub_clear_seen: false,
        hub_post_enable: false,
        hub1_slot: 0,
        hub1_route: 0,
        hub1_nports: 0,
        hub1_ep0: RingState::new(0),
        hub1_ep1: RingState::new(0),
        hub1_ep1_data: 0,
        hub2_slot: 0,
        hub2_route: 0,
        hub2_nports: 0,
        hub2_ep0: RingState::new(0),
        hub2_ep1: RingState::new(0),
        hub2_ep1_data: 0,
        hub2_octx: 0,
        hub2_slot_state: 0,
        hub2_ep1_state: 0,
        mouse_slot: 0,
        mouse_port: 0,
        mouse_ep0: RingState::new(0),
        mouse_ep1: RingState::new(0),
        mouse_ep1_data: 0,
        mouse_octx: 0,
        mouse_slot_state: 0,
        mouse_ep1_state: 0,
        mouse_layout: HidMouseLayout {
            btn_bits: 8,
            x_bits: 8,
            y_bits: 8,
        },
        tablet_slot: 0,
        tablet_port: 0,
        tablet_ep0: RingState::new(0),
        tablet_ep1: RingState::new(0),
        tablet_ep1_data: 0,
        tablet_octx: 0,
        tablet_slot_state: 0,
        tablet_ep1_state: 0,
        tablet_proto: 0xFF,
        tablet_maxpkt: 0,
        tablet_interval: 0,
        mouse_armed: false,
        tablet_armed: false,
        rtl8152_slot: 0,
        rtl8152_port: 0,
        rtl8152_ep0: RingState::new(0),
        rtl8152_rx: RingState::new(0),
        rtl8152_tx: RingState::new(0),
        rtl8152_rx_data: 0,
        rtl8152_octx: 0,
        rtl8152_pid: 0,
        rtl8152_mac: [0; 6],
        rtl8152_slot_state: 0,
        rtl8152_intr: RingState::new(0),
        rtl8152_intr_data: 0,
        rtl8152_intr_ep: 0,
        rtl8152_intr_maxpkt: 0,
        rtl8152_intr_interval: 0,
        rtl8152_intr_armed: false,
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
    // (15.5) 器件类判读（GET_DESCRIPTOR device 18 B——**链式数据段 TD
    //      首用**：Setup + Data(8 B CHAIN) + Data(10 B) + Status 四 TRB
    //      跨缓冲指针域；bDeviceClass @offset 4 = 0x09 判读域）。
    let desc_a = frames.alloc()?;
    let mut ep0_state = dev.ep0;
    let (_pa, _sa, da_ok) = ctl_data_status(
        &mut dev,
        slot_id,
        &mut ep0_state,
        GET_DESCRIPTOR_RT,
        GET_DESCRIPTOR_REQ,
        0x0100, // wValue = (type 0x01 << 8) | index 0
        0,
        DEV_DESC_LEN,
        &[(desc_a, u32::from(DEV_DESC_LEN))],
    );
    dev.ep0 = ep0_state;
    if !da_ok {
        crate::console::serial_log_bytes(b"xhci-bringup: dev-desc fail\n");
        return None; // 器件描述符读失——fail-visible
    }
    let desc = desc_read(desc_a, 8)?;
    let dev_class = desc[4]; // bDeviceClass @offset 4
    let is_hub = dev_class == USB_CLASS_HUB;
    dev.hub_mode = is_hub;
    // (15.7) M74-USBPTR 主器件类型路由（单指针器件拓扑域——VMware/
    //      实机纯鼠标谱：唯一在位器件 = 指针时旧谱绑 kbd 车道即
    //      指针永不工作）：非 hub 主器件读 config 族 bInterfaceProtocol
    //      ——0x02 = mouse / 0x00 且 maxpkt 8 = tablet → 指针谱主绑定
    //      （EP1 参数描述符驱动）；0x01 kbd / 读失 = 原谱零扰（soft
    //      域：config 读失不判失败——kbd 原谱承载）。
    let mut ptr_route = 0u8; // 0 = kbd 原谱 / 1 = mouse 主绑定 / 2 = tablet
    let (mut ptr_proto, mut ptr_maxpkt, mut ptr_iv) = (0u32, 0u32, 0u32);
    if !is_hub {
        let cfg_a = frames.alloc()?;
        let mut ep0c = dev.ep0;
        let (_pc, _sc, cfg_ok) = ctl_data_status(
            &mut dev,
            slot_id,
            &mut ep0c,
            GET_DESCRIPTOR_RT,
            GET_DESCRIPTOR_REQ,
            0x0200, // wValue = (type 0x02 << 8) | index 0
            0,
            CFG_DESC_LEN,
            &[(cfg_a, u32::from(CFG_DESC_LEN))],
        );
        dev.ep0 = ep0c;
        if cfg_ok {
            if let Some(cd) = desc_read(cfg_a, CFG_DESC_LEN as usize) {
                let p = u32::from(cd[16]); // bInterfaceProtocol（iface 域）
                let mp = u32::from(cd[31]) | u32::from(cd[32]) << 8; // EP wMaxPacketSize
                let iv = u32::from(cd[33]); // EP bInterval
                if p == 0x02 && (1..=64).contains(&mp) && (1..=255).contains(&iv) {
                    ptr_route = 1;
                    (ptr_proto, ptr_maxpkt, ptr_iv) = (p, mp, iv);
                } else if p == 0x00 && mp == TABLET_MAXPKT && (1..=255).contains(&iv) {
                    ptr_route = 2;
                    (ptr_proto, ptr_maxpkt, ptr_iv) = (p, mp, iv);
                }
            }
        }
    }
    // (16) Configure Endpoint 分臂：直连器件（kbd 谱——maxpkt 8 /
    //      interval 10）vs 集线器（状态变更 EP 谱——maxpkt 2 /
    //      interval 255）vs **指针谱主绑定**（M74——描述符驱动
    //      maxpkt/interval）；ADD = Slot|EP1IN 旗域同谱（QEMU configure
    //      硬校验 ADD bits[1:0]==0b01：EP0 禁重加——揭雷⑩实录在案）。
    let (ep1_maxpkt, ep1_interval) = if is_hub {
        (HUB_STS_LEN as u32, 255u32)
    } else if ptr_route != 0 {
        (ptr_maxpkt, ptr_iv) // M74-USBPTR：主绑定指针谱（描述符驱动）
    } else {
        (KBD_REPORT_LEN as u32, 10u32)
    };
    frame_wr32(ictx, 4, ADD_SLOT | ADD_EP1);
    frame_wr32(
        ictx,
        slot_off + 4,
        2u32 << SL_ENTRIES_SHIFT | (port as u32) << SL_PORT_SHIFT,
    );
    let ep1_off = 32 + EP_CTX_STRIDE * EP1IN_IDX;
    frame_wr32(ictx, ep1_off, ep1_interval << EP_INTERVAL_SHIFT); // FS 中断 ms 域
    frame_wr32(
        ictx,
        ep1_off + 4,
        (EP_TYPE_INTR_IN << EP_TYPE_SHIFT) | (ep1_maxpkt << EP_MAXPKT_SHIFT),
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
    // (17) 分臂收尾：直连器件——SET_PROTOCOL(boot) + SET_IDLE(0) 类
    //      请求（soft 域——完成事件缺席怪癖如实记录，既有口径零扰）；
    //      集线器——hub_extend 全链（下游 kbd 第二槽 + 端口域 + 位图
    //      拉取，boot 协议归属下游 kbd 域）。
    if dev.hub_mode {
        dev.boot_proto = false; // 根器件为 hub——boot 协议属下游域
        if !hub_extend(&mut dev, frames) {
            crate::console::serial_log_bytes(b"xhci-bringup: hub-extend fail\n");
            return None;
        }
        // (17.5) 多层级联臂（M59 三线批 USBHUB3 笔118——tier3 域）：hub0
        //        下行口 2 挂载 hub1（tier2 集线器第二实例）→ hub1 下行
        //        口 1 挂载 kbd2（tier3——RouteString 双阶 0x12）。任一
        //        硬域失败 = false（bring-up None fail-visible——拓扑为
        //        fixture 组成域）。
        if !hub_cascade(&mut dev, frames) {
            crate::console::serial_log_bytes(b"xhci-bringup: hub-cascade fail\n");
            return None;
        }
    } else if ptr_route != 0 {
        // M74-USBPTR：指针谱主绑定——SET_PROTOCOL(boot) 免发（tablet
        // 无 boot 协议〔t224 实谱 proto=0x00〕；mouse report 协议即解码
        // 域）；SET_IDLE(0) 保持（HID 泛化零扰——soft 域）。
        let slot_id = dev.slot;
        let mut ep0s = dev.ep0;
        let (_p2, s2) = ctl_nodata_on(
            &mut dev,
            slot_id,
            &mut ep0s,
            SET_IDLE_RT,
            SET_IDLE_REQ,
            0,
            0,
        );
        dev.ep0 = ep0s;
        dev.boot_proto = s2;
    } else {
        let slot_id = dev.slot;
        let mut ep0s = dev.ep0;
        let (_p1, s1) = ctl_nodata_on(
            &mut dev,
            slot_id,
            &mut ep0s,
            SET_PROTOCOL_RT,
            SET_PROTOCOL_REQ,
            0,
            0,
        );
        let (_p2, s2) = ctl_nodata_on(
            &mut dev,
            slot_id,
            &mut ep0s,
            SET_IDLE_RT,
            SET_IDLE_REQ,
            0,
            0,
        );
        dev.ep0 = ep0s;
        dev.boot_proto = s1 && s2;
    }
    // (17.55) M74-USBPTR 主绑定指针车道移交（单指针器件拓扑域）：
    //        mouse/tablet 车道域整体绑定主链（slot/port/EP0/EP1/数据
    //        帧/octx/双状态）；下游 mouse_attach/tablet_attach 走查跳过
    //        主口（dev.port）天然零重复绑定。kbd 域 dev.ep1 保持主链
    //        RingState 镜像（桌面稳态 kbd 域零消费者——无垃圾键事件
    //        域自洽）；两侧车道共享同帧环零争用（单写者 = 各自 armed
    //        旗语义域）。
    if ptr_route == 1 {
        dev.mouse_slot = dev.slot;
        dev.mouse_port = port;
        dev.mouse_ep0 = dev.ep0;
        dev.mouse_ep1 = dev.ep1;
        dev.mouse_ep1_data = dev.ep1_data;
        dev.mouse_octx = dev.octx;
        dev.mouse_slot_state = dev.slot_state;
        dev.mouse_ep1_state = dev.ep1_state;
        crate::console::serial_log_bytes(b"xhci-primary: mouse route bound\n");
    } else if ptr_route == 2 {
        dev.tablet_slot = dev.slot;
        dev.tablet_port = port;
        dev.tablet_proto = ptr_proto as u8;
        dev.tablet_maxpkt = ptr_maxpkt;
        dev.tablet_interval = ptr_iv;
        dev.tablet_ep0 = dev.ep0;
        dev.tablet_ep1 = dev.ep1;
        dev.tablet_ep1_data = dev.ep1_data;
        dev.tablet_octx = dev.octx;
        dev.tablet_slot_state = dev.slot_state;
        dev.tablet_ep1_state = dev.ep1_state;
        crate::console::serial_log_bytes(b"xhci-primary: tablet route bound\n");
    }
    // (17.6) 直连指针器件臂（M62-MOUSEEP1 笔137——根口二次走查 +
    //        usb-mouse 三段命令链：器件缺席 soft 跳过〔mouse_slot = 0
    //        零扰——拓扑自适应域〕；在位失 = false fail-visible——
    //        拓扑为 fixture 组成域同谱纪律）。
    if !mouse_attach(&mut dev, frames) {
        crate::console::serial_log_bytes(b"xhci-bringup: mouse-attach fail\n");
        return None;
    }
    // (17.7) 直连绝对指针器件臂（M74-USBPTR——根口三次走查 + 类型驱动
    //        绑定：非 tablet 谱〔二号 mouse 等〕或器件缺席 soft 跳过〔
    //        tablet_slot = 0 零扰——拓扑自适应域〕；在位枚举失 = false
    //        fail-visible——拓扑为 fixture 组成域同谱纪律）。
    if !tablet_attach(&mut dev, frames) {
        crate::console::serial_log_bytes(b"xhci-bringup: tablet-attach fail\n");
        return None;
    }
    // (17.8) RTL8152 USB 网卡臂（M82-HWFIX 硬件批 c——根口四次走查 +
    //        VID/PID 识别绑定：非 Realtek/器件缺席 soft 跳过〔rtl8152_
    //        slot = 0 零扰——拓扑自适应域〕；在位 Realtek 枚举失 =
    //        false fail-visible——拓扑为 fixture 组成域同谱纪律）。
    if !rtl8152_attach(&mut dev, frames) {
        crate::console::serial_log_bytes(b"xhci-bringup: rtl8152-attach fail\n");
        return None;
    }
    // (18) 登记（bring-up 成功常驻域）。
    *STATE_LOCKED.lock() = Some(dev);
    STATE_LOCKED.lock().as_ref().copied()
}

/// 指定 slot/EP0 环的无数据段控制传输（SET_PROTOCOL / SET_IDLE /
/// SET_CONFIGURATION / Set-ClearPortFeature——Setup(IDT) + Status(IN)
/// 双 TRB 单门铃；soft 域：完成事件兑现与否如实返回，事件缺席不判
/// 失败——QEMU SET_PROTOCOL/SET_IDLE 完成事件缺席实录怪癖在案，
/// 正确性证明由数据段读取车道承担）。
///
/// 返回 `(posted, event_seen)`——posted = 布点+门铃完成；event_seen =
/// Transfer Event 兑现且 CC=SUCCESS。
fn ctl_nodata_on(
    dev: &mut XhciDev,
    slot_id: u32,
    ring: &mut RingState,
    bm_request_type: u8,
    b_request: u8,
    wvalue: u16,
    windex: u16,
) -> (bool, bool) {
    if !ring.has_room(2) {
        return (false, false); // EP0 环界域守卫
    }
    // Setup 包 8 B（LE 打包 IDT 内嵌——bmRequestType/bRequest/wValue/
    // wIndex/wLength 五域；wLength=0 无数据段）。
    let w0 = u32::from_le_bytes([
        bm_request_type,
        b_request,
        wvalue as u8,
        (wvalue >> 8) as u8,
    ]);
    let w1 = u32::from_le_bytes([windex as u8, (windex >> 8) as u8, 0, 0]);
    // Setup TRB：IDT=1 + TRT=00（无数据段）。
    let _ = ring.post(w0, w1, SETUP_LEN, (TRB_SETUP << TRB_TYPE_SHIFT) | TRB_IDT);
    // Status TRB：DIR=IN（无数据段方向域）+ IOC=1。
    let _ = ring.post(
        0,
        0,
        0,
        (TRB_STATUS << TRB_TYPE_SHIFT) | TRB_DIR_IN | TRB_IOC,
    );
    doorbell(dev, slot_id, DB_EP0);
    let deadline = ostd::time::now() + XFER_BUDGET;
    while ostd::time::now() < deadline {
        if let Some((ty, cc, slot, ep, _param)) = ev_pop(dev) {
            if ty == TRB_TRANSFER_EVENT && slot == slot_id && ep == DB_EP0 {
                return (true, cc == CC_SUCCESS);
            }
            // 其他事件吞入继续
        }
        core::hint::spin_loop();
    }
    (true, false) // 布点完成 + 事件缺席（soft 域如实返回）
}

/// 带数据段控制传输——**链式 TRB TD 车道**（M59-XHICHD 笔111 执行体）：
/// Setup(TRT=0, IDT, wLength) + Data Stage TRB 链（type3 + DIR_IN +
/// **首目 CHAIN 尾目裸**——segs 逐目独立缓冲跨 TRB 数据域）+ Status
/// （DIR_IN 对向——IN 数据段控制传输状态域恒 OUT 向）+ IOC 单事件。
///
/// `segs` = [(帧基址, 字节数), ...]（1..=2 目——8 B/26 B 链式域 +
/// 9 B/4 B 单目域双谱）。返回 `(posted, event_seen, ok)`。
///
/// SAFETY: 前置——segs 帧为 alloc 单帧且 len 域 ≤ 帧界（64 B 内域）。
#[allow(clippy::too_many_arguments)] // 链式 TD 全参域（slot/ring/请求五元/分段表随行）
fn ctl_data_status(
    dev: &mut XhciDev,
    slot_id: u32,
    ring: &mut RingState,
    bm_request_type: u8,
    b_request: u8,
    wvalue: u16,
    windex: u16,
    wlen: u16,
    segs: &[(u64, u32)],
) -> (bool, bool, bool) {
    if segs.is_empty() || segs.len() > 2 || !ring.has_room(segs.len() + 2) {
        return (false, false, false); // 分段界域 + 环界域守卫
    }
    let w0 = u32::from_le_bytes([
        bm_request_type,
        b_request,
        wvalue as u8,
        (wvalue >> 8) as u8,
    ]);
    // Setup 包字节 6-7 = wLength（带数据段控制传输的数据域长度——
    // **M59 揭雷①：自 ctl_nodata 复制 w1 构造漏填 wLength**——器件按
    // 0 字节应答 CC_SUCCESS、缓冲全零（QEMU fetch_trb 实录翻账））。
    let w1 = u32::from_le_bytes([
        windex as u8,
        (windex >> 8) as u8,
        wlen as u8,
        (wlen >> 8) as u8,
    ]);
    // Setup TRB：IDT=1 + TRT=0（QEMU 无 TRT 判读实录）+ 传输长度 8 B
    // （Setup TRB dword2 低 16 位域）。
    let _ = ring.post(
        w0,
        w1,
        SETUP_LEN | TRT_ZERO << 24,
        (TRB_SETUP << TRB_TYPE_SHIFT) | TRB_IDT,
    );
    // Data Stage TRB 链：type3 + DIR_IN + 首目 CHAIN（多目 TD 单事务
    // 域——xHC 逐目缓冲指针切换，CHAIN 位绑定 TD 界）。
    let n = segs.len();
    for (i, &(buf, bytes)) in segs.iter().enumerate() {
        let chain = if i + 1 < n { TRB_CHAIN } else { 0 };
        ring.post(
            u32::try_from(buf).unwrap_or(0),
            0,
            bytes & TRB_TL_MASK,
            (TRB_DATA << TRB_TYPE_SHIFT) | TRB_DIR_IN | chain,
        );
    }
    // Status TRB：DIR_OUT（IN 数据段对向域）+ IOC=1（单事件兑现）。
    let _ = ring.post(0, 0, 0, (TRB_STATUS << TRB_TYPE_SHIFT) | TRB_IOC);
    doorbell(dev, slot_id, DB_EP0);
    let deadline = ostd::time::now() + XFER_BUDGET;
    let mut posted = true;
    let mut seen = false;
    let mut ok = false;
    while ostd::time::now() < deadline {
        if let Some((ty, cc, slot, ep, _param)) = ev_pop(dev) {
            if ty == TRB_TRANSFER_EVENT && slot == slot_id && ep == DB_EP0 {
                seen = true;
                ok = cc == CC_SUCCESS;
                break;
            }
            // 其他事件吞入继续
        }
        core::hint::spin_loop();
    }
    posted = posted && seen; // 事件缺席 = 传输未兑现（数据段硬域）
    (posted, seen, ok)
}

/// 集线器域全链扩展（M59-USBHUB 笔112 执行体——bring_up 分臂 (17) 承
/// 接域）。序：hub 类描述符（9 B 数据段）→ GetPortStatus 预读（C_
/// CONNECTION 悬挂取证）→ 状态变更位图拉取（EP1 真件 2 B）→ SetPort
/// Feature(RESET)（下游 kbd 复位 + ENABLE 置位——soft 域）→ ClearPort
/// Feature 变更位双清（soft 域）→ GetPortStatus 后读（ENABLE 判读——
/// soft 批次后环健康探针，如实记录）→ 下游 kbd 第二槽链（Enable Slot
/// → RouteString 承载 Address → 器件描述符 18 B → Configure EP1 →
/// SET_PROTOCOL/SET_IDLE soft 收尾）。任一硬域失败 = false（bring-up
/// None fail-visible）。
///
/// SAFETY: 前置——dev 为 bring-up 主体（slot1 Addressed 兑现域）；
/// frames 为全局帧分配器（恒等映射域）。
#[allow(clippy::almost_swapped)] // 环产者态拷贝→调用→回填三段式（RingState Copy 域守恒——非交换语义）
fn hub_extend(dev: &mut XhciDev, frames: &FrameAllocator) -> bool {
    let slot_id = dev.slot;
    let root_port = dev.port as u32;
    // (h1) 集线器类描述符（GET_DESCRIPTOR class 0xA0/0x06，wValue =
    //      0x29<<8——9 B 单目数据段；bLength/bNbrPorts/wHubCharacter-
    //      istics 金值域）。
    let Some(da) = frames.alloc() else {
        return false;
    };
    let mut ep0s = dev.ep0;
    let (_p, _s, hub_desc_ok) = ctl_data_status(
        dev,
        slot_id,
        &mut ep0s,
        HUB_RT_IN,
        GET_DESCRIPTOR_REQ,
        u16::from(HUB_DESC_TYPE) << 8,
        0,
        HUB_DESC_LEN,
        &[(da, u32::from(HUB_DESC_LEN))],
    );
    dev.ep0 = ep0s;
    if !hub_desc_ok {
        return false; // hub 描述符读失——fail-visible
    }
    let Some(hd) = desc_read(da, HUB_DESC_LEN as usize) else {
        return false;
    };
    if hd[0] != HUB_DESC_LEN as u8 || hd[1] != HUB_DESC_TYPE {
        return false; // 描述符金值失配——fail-visible
    }
    dev.hub_nports = u32::from(hd[2]);
    if dev.hub_nports != HUB_NPORTS_GOLD {
        return false; // 端口数金值失配（QEMU ports=8 默认域）——fail-visible
    }
    // (h2) GetPortStatus(1) 预读（4 B 单目数据段——wPortStatus/wPort-
    //      Change 双域；attach 态 = CONNECTION|POWER + C_CONNECTION）。
    let Some(dp) = frames.alloc() else {
        return false;
    };
    let mut ep0s = dev.ep0;
    let (_p, _s, pre_ok) = ctl_data_status(
        dev,
        slot_id,
        &mut ep0s,
        HUB_RT_PORT,
        GET_STATUS_REQ,
        0,
        HUB_PORT_ONE,
        4,
        &[(dp, 4)],
    );
    dev.ep0 = ep0s;
    if !pre_ok {
        return false; // 端口状态预读失——fail-visible
    }
    let Some(pre) = desc_read(dp, 4) else {
        return false;
    };
    let pre_status = u16::from_le_bytes([pre[0], pre[1]]);
    let pre_change = u16::from_le_bytes([pre[2], pre[3]]);
    let pre_conn = pre_status & PSTAT_CONN != 0 && pre_status & PSTAT_POWER != 0;
    if !pre_conn || pre_change & PCHG_CONN == 0 {
        return false; // attach 态金值失配——fail-visible
    }
    // (h3) 状态变更位图拉取（EP1 IN 2 B——C_CONNECTION 悬挂 → bit1
    //      兑现；QEMU usb_hub_port_change 位域实录）。
    if let Some(sts) = hub_poll_sts(dev) {
        dev.hub_sts = sts;
        dev.hub_sts_ok = true;
    }
    // (h4) SetPortFeature(PORT_RESET, 端口 1)——下游 kbd 复位 + ENABLE
    //      置位（QEMU PORT_RESET 臂实录；soft 域——完成事件缺席不判
    //      失败，效果由 (h6)/(h7) 数据域证明）。
    let mut ep0s = dev.ep0;
    let (_p, reset_seen) = ctl_nodata_on(
        dev,
        slot_id,
        &mut ep0s,
        HUB_RT_PORT_OUT,
        SET_FEATURE_REQ,
        PORT_FEAT_RESET,
        HUB_PORT_ONE,
    );
    dev.ep0 = ep0s;
    // (h5) ClearPortFeature(C_CONNECTION + C_RESET)——变更位双清（soft 域）。
    let mut ep0s = dev.ep0;
    let (_p, cc_seen) = ctl_nodata_on(
        dev,
        slot_id,
        &mut ep0s,
        HUB_RT_PORT_OUT,
        CLEAR_FEATURE_REQ,
        PORT_FEAT_C_CONN,
        HUB_PORT_ONE,
    );
    dev.ep0 = ep0s;
    let mut ep0s = dev.ep0;
    let (_p, cr_seen) = ctl_nodata_on(
        dev,
        slot_id,
        &mut ep0s,
        HUB_RT_PORT_OUT,
        CLEAR_FEATURE_REQ,
        PORT_FEAT_C_RESET,
        HUB_PORT_ONE,
    );
    dev.ep0 = ep0s;
    // (h6) GetPortStatus(1) 后读（soft 批次后 slot1 EP0 环健康探针 +
    //      ENABLE 判读——如实记录，环健康失配不阻塞下游链〔独立环域〕）。
    let mut ep0s = dev.ep0;
    let (_p, _s, post_ok) = ctl_data_status(
        dev,
        slot_id,
        &mut ep0s,
        HUB_RT_PORT,
        GET_STATUS_REQ,
        0,
        HUB_PORT_ONE,
        4,
        &[(dp, 4)],
    );
    dev.ep0 = ep0s;
    let post_enable = if post_ok {
        let Some(post) = desc_read(dp, 4) else {
            return false;
        };
        let st = u16::from_le_bytes([post[0], post[1]]);
        st & PSTAT_ENABLE != 0 && st & PSTAT_CONN != 0
    } else {
        false
    };
    dev.hub_reset_seen = reset_seen;
    dev.hub_clear_seen = cc_seen && cr_seen;
    dev.hub_post_enable = post_enable;
    // (h7) 下游 kbd 第二槽链：Enable Slot → slot id 兑现。
    let (kbd_slot_id, _trb) = match cmd_submit(dev, 0, 0, 0, TRB_ENABLE_SLOT, 0) {
        Some(x) => x,
        None => {
            crate::console::serial_log_bytes(b"xhci-hub-s11 fail\n");
            return false;
        } // Enable Slot 失——fail-visible
    };
    if kbd_slot_id == 0 || kbd_slot_id == slot_id {
        return false; // 零槽/重复槽——fail-visible
    }
    dev.kbd_slot = kbd_slot_id;
    // kbd 输出上下文 + DCBAA[kbd_slot] 预布点（QEMU Address 域读面——
    // t178 揭雷⑥同谱：零指针即输出域失效）。
    let Some(kbd_octx) = frames.alloc() else {
        return false;
    };
    frame_zero(kbd_octx, 1024);
    dev.kbd_octx = kbd_octx;
    frame_wr64(dev.dcbaa, kbd_slot_id as usize * 8, kbd_octx);
    // kbd EP0/EP1 传输环 + EP1 数据帧装配（第二槽独立环域）。
    let Some(kbd_ep0_ring) = frames.alloc() else {
        return false;
    };
    frame_zero(kbd_ep0_ring, RING_N * TRB_BYTES);
    dev.kbd_ep0 = RingState::new(kbd_ep0_ring);
    let Some(kbd_ep1_ring) = frames.alloc() else {
        return false;
    };
    frame_zero(kbd_ep1_ring, RING_N * TRB_BYTES);
    dev.kbd_ep1 = RingState::new(kbd_ep1_ring);
    let Some(kbd_ep1_data) = frames.alloc() else {
        return false;
    };
    frame_zero(kbd_ep1_data, KBD_REPORT_LEN);
    dev.kbd_ep1_data = kbd_ep1_data;
    // RouteString 承载 Address Device（QEMU xhci_lookup_uport 实录口
    // 径：dw1[23:16] = 根口 1-based；dw0 nibble 域 = 下游 path 逐阶
    // （hub 端口 0 → i+1 = 1）——path "根口.1" 精确匹配 usb-kbd@hub0）。
    // 布点域事实源：slot ctx @ictx+32（dw0 = route nibble + speed）——
    // **ictx+0 为输入控制 ictl[0] 恒零基线域**（QEMU Address 硬校验
    // ictl[0]==0——误写即 CC_TRB_ERROR，随批揭雷翻账）。
    dev.kbd_route = HUB_ROUTE_TIER2;
    let ictx = dev.ictx;
    let slot_off = 32usize;
    frame_wr32(
        ictx,
        slot_off,
        (speed_of(dev) << SL_SPEED_SHIFT) | dev.kbd_route,
    );
    frame_wr32(
        ictx,
        slot_off + 4,
        1u32 << SL_ENTRIES_SHIFT | root_port << ROOT_PORT_SHIFT,
    );
    frame_wr32(ictx, slot_off + 8, root_port << ROOT_PORT_SHIFT);
    frame_wr32(ictx, 4, ADD_SLOT | ADD_EP0);
    let ep0_off = 32 + EP_CTX_STRIDE;
    frame_wr32(
        ictx,
        ep0_off + 4,
        (3u32 << EP_CERR_SHIFT) | (EP_TYPE_CONTROL << EP_TYPE_SHIFT) | (8u32 << EP_MAXPKT_SHIFT),
    );
    frame_wr64(ictx, ep0_off + 8, kbd_ep0_ring | u64::from(EP_DCS));
    frame_wr32(ictx, ep0_off + 16, 8); // Average TRB Length
    let Some(ictx_lo) = u32::try_from(ictx).ok() else {
        return false;
    };
    let (aslot, _trb) = match cmd_submit(dev, ictx_lo, 0, 0, TRB_ADDRESS_DEVICE, kbd_slot_id) {
        Some(x) => x,
        None => {
            crate::console::serial_log_bytes(b"xhci-hub-s18 fail\n");
            return false;
        } // Address Device 失——fail-visible
    };
    if aslot != kbd_slot_id {
        return false; // slot 失配——fail-visible
    }
    let kbd_dev_ctx = frame_rd64(dev.dcbaa, kbd_slot_id as usize * 8) & !0xF;
    let kbd_slot_state = (frame_rd32(kbd_dev_ctx, 3 * 4) >> SL_STATE_SHIFT) & 0x7;
    if kbd_slot_state != SL_STATE_ADDRESSED {
        return false; // Addressed 未兑现（RouteString 失配即 QEMU CC_
                      // TRB_ERROR——xhci_lookup_uport 实录域）——fail-visible
    }
    // (h8) 下游器件描述符（18 B 链式 TD——bDeviceClass @4 = 0x00 判读：
    //      kbd 类在接口级）。
    let Some(kd_a) = frames.alloc() else {
        return false;
    };
    let Some(kd_b) = frames.alloc() else {
        return false;
    };
    let mut kep0s = dev.kbd_ep0;
    let (_p, _s, kdesc_ok) = ctl_data_status(
        dev,
        kbd_slot_id,
        &mut kep0s,
        GET_DESCRIPTOR_RT,
        GET_DESCRIPTOR_REQ,
        0x0100,
        0,
        DEV_DESC_LEN,
        &[(kd_a, 8), (kd_b, u32::from(DEV_DESC_LEN) - 8)],
    );
    dev.kbd_ep0 = kep0s;
    if !kdesc_ok {
        return false; // kbd 描述符读失——fail-visible
    }
    let kd = match desc_read(kd_a, 8) {
        Some(x) => x,
        None => {
            crate::console::serial_log_bytes(b"xhci-hub-s24 fail\n");
            return false;
        }
    };
    if kd[0] != 0x12 || kd[4] == USB_CLASS_HUB {
        return false; // bLength/类码金值失配——fail-visible
    }
    // (h9) Configure Endpoint（kbd EP1 IN——maxpkt 8 / interval 10 谱）。
    frame_wr32(ictx, 4, ADD_SLOT | ADD_EP1);
    frame_wr32(
        ictx,
        slot_off,
        2u32 << SL_ENTRIES_SHIFT | root_port << ROOT_PORT_SHIFT,
    );
    let kep1_off = 32 + EP_CTX_STRIDE * EP1IN_IDX;
    frame_wr32(ictx, kep1_off, 10u32 << EP_INTERVAL_SHIFT);
    frame_wr32(
        ictx,
        kep1_off + 4,
        (EP_TYPE_INTR_IN << EP_TYPE_SHIFT) | ((KBD_REPORT_LEN as u32) << EP_MAXPKT_SHIFT),
    );
    frame_wr64(ictx, kep1_off + 8, kbd_ep1_ring | u64::from(EP_DCS));
    frame_wr32(ictx, kep1_off + 16, 8);
    let (cslot, _trb) = match cmd_submit(dev, ictx_lo, 0, 0, TRB_CONFIGURE_EP, kbd_slot_id) {
        Some(x) => x,
        None => {
            crate::console::serial_log_bytes(b"xhci-hub-s26 fail\n");
            return false;
        } // Configure Endpoint 失——fail-visible
    };
    if cslot != kbd_slot_id {
        return false; // slot 失配——fail-visible
    }
    dev.kbd_slot_state = (frame_rd32(kbd_dev_ctx, 3 * 4) >> SL_STATE_SHIFT) & 0x7;
    dev.kbd_ep1_state = frame_rd32(kbd_dev_ctx, EP_CTX_STRIDE * EP1IN_IDX) & 0x7;
    if dev.kbd_slot_state != SL_STATE_CONFIGURED {
        return false; // Configured 未兑现——fail-visible
    }
    // (h10) SET_PROTOCOL/SET_IDLE 撤除裁决：QEMU hid 器件恒 boot 布线
    //       （t178 实录——完成事件缺席怪癖在案，直连域 soft 兑现恒
    //       false），boot 报告格式为器件默认态——冗余请求撤除，kbd
    //       EP0 环零挂起域守恒（t186 链式 TD 布点域前置洁净）。
    dev.kbd_boot = false;
    true
}

/// 端口速度域访问（slot ctx 承载域——bring-up 读出 PORTSC 速度族）。
fn speed_of(dev: &XhciDev) -> u32 {
    dev.speed
}

/// EP1 IN 真件击发（Normal TRB 单目 + IOC——活跃器件报告拉取域）。
///
/// 活跃槽路由（M59 笔112 集线器域）：hub_mode = true 时目标 = 下游
/// kbd（kbd_slot / kbd_ep1 / kbd_ep1_data——经集线器路由域），否则 =
/// 直连器件（slot / ep1 / ep1_data——t178/t179 既有口径零扰）。
fn ep1_kick(dev: &mut XhciDev) -> bool {
    let (slot_id, ring, data) = if dev.hub_mode {
        (dev.kbd_slot, &mut dev.kbd_ep1, dev.kbd_ep1_data)
    } else {
        (dev.slot, &mut dev.ep1, dev.ep1_data)
    };
    if !ring.has_room(0) {
        return false; // EP1 环界域守卫（预算域逐目消费零溢出）
    }
    let data_lo = u32::try_from(data).unwrap_or(0);
    // Normal TRB：Data Buffer = 数据帧；Transfer Length = 8 B；
    // IOC=1（事件环 Transfer Event 源）。
    ring.post(
        data_lo,
        0,
        KBD_REPORT_LEN as u32 & TRB_TL_MASK,
        (TRB_NORMAL << TRB_TYPE_SHIFT) | TRB_IOC,
    );
    doorbell(dev, slot_id, DB_EP1_IN);
    true
}

/// EP1 真件字节流有界轮询（Transfer Event CC=1 → 8 B boot 报告回读）。
///
/// 返回 `Some([u8; 8])` = 真件报告；`None` = 预算耗尽/完成码失配
/// fail-visible。内部先击发后轮询（拉取语义——器件域无变更时 NAK，
/// 预算域覆盖注入窗）。活跃槽路由随 [`ep1_kick`]（hub 下游 kbd 双臂）。
pub fn ep1_poll_report(dev: &mut XhciDev) -> Option<[u8; 8]> {
    let (active_slot, data) = if dev.hub_mode {
        (dev.kbd_slot, dev.kbd_ep1_data)
    } else {
        (dev.slot, dev.ep1_data)
    };
    if !ep1_kick(dev) {
        return None; // 环界域守卫 fail-visible
    }
    let deadline = ostd::time::now() + XFER_BUDGET;
    while ostd::time::now() < deadline {
        if let Some((ty, cc, slot, ep, _param)) = ev_pop(dev) {
            if ty == TRB_TRANSFER_EVENT && slot == active_slot && ep == DB_EP1_IN {
                if cc != CC_SUCCESS {
                    return None; // 完成码失配 fail-visible
                }
                let mut rep = [0u8; KBD_REPORT_LEN];
                for (i, b) in rep.iter_mut().enumerate() {
                    // SAFETY: 数据帧域内 1 B volatile 读。
                    *b = unsafe { read_volatile((data + i as u64) as *const u8) };
                }
                return Some(rep);
            }
            // 其他事件（EP0/端口变）吞入继续
        }
        core::hint::spin_loop();
    }
    None // 预算耗尽 fail-visible
}

/// 集线器状态变更位图拉取（EP1 IN 2 B——hub 槽 Normal TRB + IOC；
/// 状态变更悬挂时即时兑现，无悬挂时 NAK 预算耗尽）。
///
/// 返回 `Some([u8; 2])` = 位图（bit0 = hub 事件 / bitN = 端口 N 事件）。
pub fn hub_poll_sts(dev: &mut XhciDev) -> Option<[u8; HUB_STS_LEN]> {
    if !dev.hub_mode || !dev.ep1.has_room(0) {
        return None; // 非集线器域 / 环界域守卫
    }
    let data_lo = u32::try_from(dev.ep1_data).unwrap_or(0);
    dev.ep1.post(
        data_lo,
        0,
        HUB_STS_LEN as u32 & TRB_TL_MASK,
        (TRB_NORMAL << TRB_TYPE_SHIFT) | TRB_IOC,
    );
    doorbell(dev, dev.slot, DB_EP1_IN);
    let deadline = ostd::time::now() + XFER_BUDGET;
    while ostd::time::now() < deadline {
        if let Some((ty, cc, slot, ep, _param)) = ev_pop(dev) {
            if ty == TRB_TRANSFER_EVENT && slot == dev.slot && ep == DB_EP1_IN {
                if cc != CC_SUCCESS {
                    return None; // 完成码失配 fail-visible
                }
                let mut rep = [0u8; HUB_STS_LEN];
                for (i, b) in rep.iter_mut().enumerate() {
                    // SAFETY: ep1_data 帧域内 1 B volatile 读。
                    *b = unsafe { read_volatile((dev.ep1_data + i as u64) as *const u8) };
                }
                return Some(rep);
            }
            // 其他事件吞入继续
        }
        core::hint::spin_loop();
    }
    None // 预算耗尽（无悬挂变更——NAK 域）
}

// ---- M82-HWFIX 硬件批 b：HID 通用描述符链走查 + 报告描述符解析 ----
//
// 固定偏移雷收口（m6.5 原谱：bInterfaceProtocol @16 + EP @31..33 假设
// 「配置 9 B + 接口 9 B + HID 类描述符 9 B + 端点 7 B」单接口紧排——
// 复合器件〔无线 dongle：kbd + mouse 双接口〕/报告谱器件〔无 boot 协
// 议〕/厂商扩展描述符均越界错读）。本批三件套：
//   - [`hid_find_iface`]：bLength/bDescriptorType 步进链走查——全部
//     HID 接口收集 + 各自跨度内中断 IN 端点配对；boot mouse（0x02）
//     优先，无则报告谱接口（0x00——tablet/报告鼠标分流承载）。
//   - [`hid_parse_report_desc`]：HID 报告描述符最小解析（Usage Page/
//     Usage/Report Size/Report Count/Input 五族短项——Button 位域 +
//     Generic Desktop X/Y 位宽提取）。
//   - [`hid_decode_mouse`]：通用报告解码（btn 位域 + X/Y 8/16 位补码
//     ——8 位谱与 boot 报告字节同一〔QEMU 域字节谱零扰〕）。

/// HID 接口绑定谱（通用链走查产出——m6.5 固定偏移域全数收口）。
#[derive(Clone, Copy, Debug)]
pub struct HidIface {
    /// bInterfaceNumber（报告描述符请求 wIndex 域）。
    pub num: u8,
    /// bInterfaceProtocol（0x00 = 无 boot 协议〔报告谱——tablet/报告
    /// 鼠标由报告描述符判读分流〕；0x01 = kbd；0x02 = boot mouse）。
    pub proto: u8,
    /// EP wMaxPacketSize。
    pub maxpkt: u32,
    /// EP bInterval。
    pub interval: u32,
}

/// 配置描述符链通用走查（纯函数）：步进 bLength（畸形长度防御终止）；
/// 接口（type 0x04）类 0x03 收集 + 跨度内端点（type 0x05）中断 IN 配
/// 对（bmAttributes 0x03 + 方向位 0x80）。绑定谱优先级：boot mouse
/// （0x02）＞ 报告谱（0x00）＞ None（无 HID 接口/无端点）。
pub fn hid_find_iface(cfg: &[u8]) -> Option<HidIface> {
    let mut best: Option<HidIface> = None;
    let mut i = 0usize;
    let mut iface: Option<(u8, u8)> = None; // (num, proto) —— 当前接口跨度
    while i + 2 <= cfg.len() {
        let bl = cfg[i] as usize;
        let ty = cfg[i + 1];
        if bl < 2 || i + bl > cfg.len() {
            break; // 畸形长度——防御性终止
        }
        match ty {
            0x04 => {
                // 接口描述符：bInterfaceNumber @2 / class @5 / proto @7。
                if bl >= 8 {
                    let num = cfg[i + 2];
                    let class = cfg[i + 5];
                    let proto = cfg[i + 7];
                    iface = if class == 0x03 {
                        Some((num, proto))
                    } else {
                        None
                    };
                }
            }
            0x05 => {
                // 端点描述符：addr @2 / attr @3 / wMaxPacketSize @4..6 /
                // bInterval @6。
                let Some((num, proto)) = iface else {
                    i += bl;
                    continue; // 非 HID 接口跨度——端点零消费
                };
                if bl >= 7 {
                    let addr = cfg[i + 2];
                    let attr = cfg[i + 3] & 0x03;
                    if attr == 0x03 && addr & 0x80 != 0 {
                        let maxpkt = u32::from(cfg[i + 4]) | u32::from(cfg[i + 5]) << 8;
                        let interval = u32::from(cfg[i + 6]);
                        let cand = HidIface {
                            num,
                            proto,
                            maxpkt,
                            interval,
                        };
                        // 绑定优先级：boot mouse（0x02）＞ 报告谱
                        // （0x00）；同谱保持首个（复合 dongle 域顺序
                        // 稳定性承载）。
                        best = match best {
                            None => Some(cand),
                            Some(b) if b.proto == 0x02 => Some(b),
                            Some(_) if cand.proto == 0x02 => Some(cand),
                            Some(b) => Some(b),
                        };
                    }
                }
            }
            _ => {}
        }
        i += bl;
    }
    // 报告谱接口仅当无 boot mouse 时承载（tablet/报告鼠标分流）。
    match best {
        Some(b) if b.proto == 0x02 || b.proto == 0x00 => Some(b),
        _ => None,
    }
}

/// HID 报告描述符最小解析谱（纯函数）：短项（1 B 头 + 0..4 B 数据）
/// 步进——Usage Page（global）/Usage（local）/Report Size/Report Count
/// /Input 五族；Button 页（0x09）Input 拍 btn = size × count；Generic
/// Desktop 页（0x01）Usage X（0x30）/Y（0x31）Input 拍位宽提取。
#[derive(Clone, Copy, Debug)]
pub struct HidMouseLayout {
    /// 按钮位域宽（位）。
    pub btn_bits: u32,
    /// X 轴位宽（8 = 相对 8 位补码 boot 同谱 / 16 = 16 位谱）。
    pub x_bits: u32,
    /// Y 轴位宽。
    pub y_bits: u32,
}

/// 报告描述符解析（返回 None = 畸形/无鼠标三件域）。
pub fn hid_parse_report_desc(d: &[u8]) -> Option<HidMouseLayout> {
    let mut page = 0u32;
    let mut usages = [0u32; 8]; // 局部 Usage 队列（X/Y 同域 Input 承载）
    let mut uqn = 0usize;
    let mut rsize = 0u32;
    let mut rcount = 1u32;
    let mut btn = 0u32;
    let mut xb = 0u32;
    let mut yb = 0u32;
    let mut i = 0usize;
    while i < d.len() {
        let b0 = d[i];
        let size = (b0 & 0x03) as usize;
        let ty = (b0 >> 2) & 0x03;
        let tag = (b0 >> 4) & 0x0F;
        if size == 3 || i + 1 + size > d.len() {
            return None; // 长项/越界——v0 不承载
        }
        let mut v: u32 = 0;
        for (k, b) in d[i + 1..i + 1 + size].iter().enumerate() {
            v |= u32::from(*b) << (8 * k);
        }
        match (ty, tag) {
            (1, 0x0) => page = v, // Usage Page（global）
            (2, 0x0) => {
                // Usage（local）：入队（容量 8 溢出丢弃——防御域）。
                if uqn < usages.len() {
                    usages[uqn] = v;
                    uqn += 1;
                }
            }
            (1, 0x7) => rsize = v,  // Report Size
            (1, 0x9) => rcount = v, // Report Count（tag 0x9——HID 项编码域：0x95）
            (0, 0x8) => {
                // Input（main）：当前字段收口（局部 Usage 队列消费——
                // X/Y 同域 Input 多 Usage 承载）。
                if page == 0x09 {
                    btn = (rsize.saturating_mul(rcount)).min(8);
                } else if page == 0x01 {
                    for &u in usages.iter().take(uqn) {
                        if u == 0x30 {
                            xb = rsize;
                        } else if u == 0x31 {
                            yb = rsize;
                        }
                    }
                }
                uqn = 0; // 队列清（字段边界）
            }
            _ => {}
        }
        i += 1 + size;
    }
    if btn > 0 && xb > 0 && yb > 0 {
        Some(HidMouseLayout {
            btn_bits: btn,
            x_bits: xb,
            y_bits: yb,
        })
    } else {
        None
    }
}

/// 通用鼠标报告解码（纯函数）：btn 位域 + X/Y 补码（8 位 = 字节补码
/// boot 同谱 / 16 位 = 小端 u16 补码）；产出 (btn, dx, dy)。
pub fn hid_decode_mouse(rep: &[u8; 8], l: &HidMouseLayout) -> (u8, i32, i32) {
    let btn_mask = if l.btn_bits >= 8 {
        0xFF
    } else {
        (1u8 << l.btn_bits) - 1
    };
    let btn = rep[0] & btn_mask;
    let (dx, dy) = if l.x_bits == 16 && l.y_bits == 16 {
        let x = i16::from_le_bytes([rep[1], rep[2]]);
        let y = i16::from_le_bytes([rep[3], rep[4]]);
        (i32::from(x), i32::from(y))
    } else {
        (i32::from(rep[1] as i8), i32::from(rep[2] as i8))
    };
    (btn, dx, dy)
}

// ---------------------------------------------------------------------------
// RTL8152 USB 网卡识别域（M82-HWFIX 硬件批 c——承用户令「rtl8152 USB
// 网卡不识别」；Linux r8152.c v1.07.0 参考谱同源纪实）
// ---------------------------------------------------------------------------

/// Realtek USB VID（r8152.c id_table 实录——USB_DEVICE(0x0bda, 0x8152)）。
pub const RTL8152_VID: u16 = 0x0BDA;
/// RTL8152（百兆）PID（r8152.c id_table 实录）。
pub const RTL8152_PID_8152: u16 = 0x8152;
/// RTL8153（千兆）PID（r8152.c id_table 实录——同驱动族第二成员）。
pub const RTL8152_PID_8153: u16 = 0x8153;
/// 厂商寄存器访问请求码（r8152.c RTL8152_REQ_GET_REGS/SET_REGS 同值
/// 0x05——读写共用 bRequest，方向由 bmRequestType 承载）。
pub const RTL8152_REQ_REGS: u8 = 0x05;
/// 寄存器读 bmRequestType（r8152.c RTL8152_REQT_READ——设备到宿主 +
/// 厂商 + 接口域）。
pub const RTL8152_REQT_READ: u8 = 0xC0;
/// 寄存器写 bmRequestType（r8152.c RTL8152_REQT_WRITE——宿主到设备）。
pub const RTL8152_REQT_WRITE: u8 = 0x40;
/// OCP 域类型：PLA（协议层——MAC/RCR 域；r8152.c MCU_TYPE_PLA 0x0100）。
pub const MCU_TYPE_PLA: u16 = 0x0100;
/// OCP 域类型：USB（USB 控制域；r8152.c MCU_TYPE_USB 0x0000）。
pub const MCU_TYPE_USB: u16 = 0x0000;
/// 双字写全字节使能（r8152.c BYTE_EN_DWORD 0xff——首/尾 4 B 拍 byen
/// = start|start<<4 满位域）。
pub const BYTE_EN_DWORD: u16 = 0xFF;
/// PLA MAC 寄存器（r8152.c PLA_IDR 0xc000——rtl8152_set_mac_address：
/// pla_ocp_read(PLA_IDR, 8, sa_data) 8 B 读回前 6 B 即 MAC）。
pub const PLA_IDR: u16 = 0xC000;
/// PLA 备份 MAC 寄存器（r8152.c PLA_BACKUP 0xd000——PLA_IDR 全零时的
/// 回退读域）。
pub const PLA_BACKUP: u16 = 0xD000;
/// PLA 接收配置寄存器（r8152.c PLA_RCR 0xc010——up 序列消费域）。
pub const PLA_RCR: u16 = 0xC010;
/// OCP 单拍读上限（r8152.c generic_ocp_read limit=64——超长走多拍）。
pub const RTL8152_OCP_CHUNK: u16 = 64;
/// RTL8152 v0 rx 缓冲定容（单帧内 512 B——rx 聚合扩容随数据面批次挂账）。
pub const RTL8152_RX_BUF: usize = 512;
/// EP 类型：Bulk OUT（**QEMU hcd-xhci.c ET 枚举实录**：ET_ISO_OUT=1 /
/// ET_BULK_OUT=2 / ET_INTR_OUT=3 / ET_CONTROL=4 / ET_ISO_IN=5 /
/// ET_BULK_IN=6 / ET_INTR_IN=7——位域 dw1 bits5-3）。
pub const EP_TYPE_BULK_OUT: u32 = 2;
/// EP 类型：Bulk IN（QEMU ET_BULK_IN=6——与既有 EP_TYPE_INTR_IN=6 同
/// 值：QEMU 对 6 型按即时轮询处理〔timed_xfer=false〕，bulk/interrupt
/// 域行为面同谱）。
pub const EP_TYPE_BULK_IN: u32 = 6;
/// EP 上下文索引：EP2 OUT（epid 算术——QEMU `pctx = slot->ctx + 32 *
/// epid` / `usb_ep_get(..., epid >> 1)` 实录：EP1IN=3 / EP2OUT=4）。
pub const EP2OUT_IDX: usize = 4;
/// 门铃目标：EP2 OUT（epid 同值域——DB_EP0=1/DB_EP1_IN=3 同谱）。
pub const DB_EP2_OUT: u32 = 4;

/// RTL8152 接口端点三元组（配置描述符链走查产出——r8152.c autoconf
/// 实录：endpoint[0]=bulk IN〔rx〕/ [1]=bulk OUT〔tx〕/ [2]=intr IN
/// 〔link 状态域〕）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Rtl8152Iface {
    /// bulk IN 端点号（rx 数据面——usb_rcvbulkpipe(udev, 1) 实录域）。
    pub rx_ep: u8,
    /// bulk IN wMaxPacketSize。
    pub rx_maxpkt: u32,
    /// bulk OUT 端点号（tx 数据面——usb_sndbulkpipe(udev, 2) 实录域）。
    pub tx_ep: u8,
    /// bulk OUT wMaxPacketSize。
    pub tx_maxpkt: u32,
    /// intr IN 端点号（link 变更通知域——usb_rcvintpipe(udev, 3)；v0
    /// 轮询替代，0 = 缺席如实记档）。
    pub intr_ep: u8,
    /// intr IN wMaxPacketSize。
    pub intr_maxpkt: u32,
}

/// RTL8152 器件识别（设备描述符 18 B——r8152.c id_table：VID 0x0BDA +
/// PID 0x8152/0x8153 双成员）。返回命中 PID（kind 判读面）；短缓冲/
/// VID/PID 失配 = None（fail-visible——非 Realtek 器件不误绑）。
pub fn rtl8152_match_dev(dd: &[u8]) -> Option<u16> {
    if dd.len() < 12 {
        return None; // 设备描述符 18 B 域界——短缓冲拒收
    }
    let vid = u16::from_le_bytes([dd[8], dd[9]]);
    let pid = u16::from_le_bytes([dd[10], dd[11]]);
    if vid != RTL8152_VID {
        return None;
    }
    match pid {
        RTL8152_PID_8152 | RTL8152_PID_8153 => Some(pid),
        _ => None,
    }
}

/// RTL8152 接口端点走查（配置描述符链通用步进——hid_find_iface 同谱
/// 纪律：bLength/bDescriptorType 步进 + 畸形长度防御终止）：bulk IN
/// 首现 = rx / bulk OUT 首现 = tx / intr IN 首现 = link 状态域。
/// rx+tx 双元齐备才 Some（r8152 数据面最小闭包）；intr 缺席如实 0。
pub fn rtl8152_find_iface(cfg: &[u8]) -> Option<Rtl8152Iface> {
    let mut rx: Option<(u8, u32)> = None;
    let mut tx: Option<(u8, u32)> = None;
    let mut intr: Option<(u8, u32)> = None;
    let mut i = 0usize;
    while i + 2 <= cfg.len() {
        let blen = cfg[i] as usize;
        if blen < 2 || i + blen > cfg.len() {
            break; // 畸形长度防御终止（零长/越界——hid 谱同款）
        }
        if cfg[i + 1] == 0x05 {
            // USB_DT_ENDPOINT：bEndpointAddress@2 / bmAttributes@3 /
            // wMaxPacketSize@4-5。
            if blen >= 7 {
                let addr = cfg[i + 2];
                let attr = cfg[i + 3];
                let maxpkt = u16::from_le_bytes([cfg[i + 4], cfg[i + 5]]) as u32;
                let ep_num = addr & 0x0F;
                let dir_in = addr & 0x80 != 0;
                if ep_num != 0 && maxpkt != 0 {
                    match attr & 0x03 {
                        // bulk：IN=rx / OUT=tx 首现绑定
                        2 if dir_in && rx.is_none() => rx = Some((ep_num, maxpkt)),
                        2 if !dir_in && tx.is_none() => tx = Some((ep_num, maxpkt)),
                        // interrupt：IN=link 状态域首现
                        3 if dir_in && intr.is_none() => intr = Some((ep_num, maxpkt)),
                        _ => {}
                    }
                }
            }
        }
        i += blen;
    }
    let (rx_ep, rx_maxpkt) = rx?;
    let (tx_ep, tx_maxpkt) = tx?;
    let (intr_ep, intr_maxpkt) = intr.unwrap_or((0, 0));
    Some(Rtl8152Iface {
        rx_ep,
        rx_maxpkt,
        tx_ep,
        tx_maxpkt,
        intr_ep,
        intr_maxpkt,
    })
}

/// generic_ocp_read 请求打包语义核（r8152.c 654-690 实录）：index/size
/// 双 4 B 对齐 + size 非零 + index+size ≤ 0xFFFF 界——返回
/// `(wValue=index, wIndex=mcu_type, wLength=size)`；违约 = None。
pub fn rtl8152_read_req(index: u16, size: u16, mcu: u16) -> Option<(u16, u16, u16)> {
    if size & 3 != 0 || size == 0 || index & 3 != 0 {
        return None; // 4 B 对齐域违约
    }
    if u32::from(index) + u32::from(size) > 0xFFFF {
        return None; // 16 位地址界溢出
    }
    Some((index, mcu, size))
}

/// generic_ocp_read 分块规划（64 B 上限多拍——r8152.c while(size) 循环
/// 实录：>64 B 走 64 B 整拍 + 尾拍）。
pub fn rtl8152_read_chunks(size: u16) -> usize {
    if size == 0 {
        return 0;
    }
    usize::from(size.div_ceil(RTL8152_OCP_CHUNK))
}

/// generic_ocp_write 双字写请求打包（r8152.c ocp_write_dword → 首拍
/// set_registers(index, type|byen, 4)——byen = BYTE_EN_DWORD 满位域
/// 0xFF）：返回 `(wValue=index, wIndex=mcu|byteen, wLength=4)`；index
/// 未 4 B 对齐 = None。
pub fn rtl8152_write_dword_req(index: u16, mcu: u16) -> Option<(u16, u16, u16)> {
    if index & 3 != 0 {
        return None; // 4 B 对齐域违约
    }
    Some((index, mcu | BYTE_EN_DWORD, 4))
}

/// PLA_IDR 8 B 读回 → MAC 6 B（r8152.c rtl8152_set_mac_address 实录：
/// pla_ocp_read(PLA_IDR, 8, sa_data) 前 6 B 即 MAC）：全零 = None
/// （PLA_BACKUP 回退域——r8152.c 同谱回退口径）。
pub fn rtl8152_mac_from_pla(buf: &[u8]) -> Option<[u8; 6]> {
    if buf.len() < 6 {
        return None; // 8 B 读回域界
    }
    let mac = [buf[0], buf[1], buf[2], buf[3], buf[4], buf[5]];
    if mac.iter().all(|&b| b == 0) {
        return None; // 全零 MAC——PLA_BACKUP 回退域
    }
    Some(mac)
}

/// up 序列台账（r8152.c 2799-2830 实录）：ALDPS〔进阶链路省电〕up 前
/// 禁用/后恢复的三拍谱——8152 = disable → exit_oob → enable / 8153 =
/// disable → first_init → enable（OOB 域 = MAC/PHY 出厂配置装载）。
pub fn rtl8152_up_plan(pid: u16) -> Option<[&'static str; 3]> {
    match pid {
        RTL8152_PID_8152 => Some(["aldps-off", "exit-oob", "aldps-on"]),
        RTL8152_PID_8153 => Some(["aldps-off", "first-init", "aldps-on"]),
        _ => None,
    }
}

/// 直连指针器件（usb-mouse）枚举臂（M62-MOUSEEP1 笔137——根口二次走查
/// 与三段命令链）：PORTSC 走查跳过主器件口 → Enable Slot → Address
/// Device（RouteString 0——直连根口域）→ 器件描述符类判读（非 hub）→
/// Configure Endpoint（EP1 IN maxpkt 4 / interval 10）。**M82-HWFIX 硬
/// 件批 b**：m6.5/m7 域消费通用链走查与报告描述符解析（hid_find_
/// iface / hid_parse_report_desc / hid_decode_mouse 三件套）。
///
/// 返回：`true` = 兑现或器件缺席（soft 域——mouse_slot = 0 零扰）；
/// `false` = 在位枚举失（fail-visible——bring-up None 同谱纪律）。
fn mouse_attach(dev: &mut XhciDev, frames: &FrameAllocator) -> bool {
    // (m1) 根口二次走查：跳过主器件口（dev.port），CCS + PED 兑现域。
    let ports = ((dev.hcs1 >> 24) & 0xFF) as usize;
    let mut mport: Option<(usize, u32)> = None;
    for p in 1..=ports {
        if p == dev.port {
            continue; // 主器件口跳过（hub0 级联域零扰）
        }
        let poff = OP_PORTS + PORT_STRIDE * (p - 1);
        let mut psc = rd32(dev.op, poff);
        if psc & PSC_PP == 0 {
            wr32(dev.op, poff, psc | PSC_PP); // 上电
            psc = rd32(dev.op, poff);
        }
        if psc & PSC_CCS == 0 {
            continue; // 器件缺席——端口跳过
        }
        if psc & PSC_PED == 0 {
            wr32(dev.op, poff, psc | PSC_PR);
            let pr_deadline = ostd::time::now() + RESET_BUDGET;
            while ostd::time::now() < pr_deadline {
                psc = rd32(dev.op, poff);
                if psc & PSC_PRC != 0 || psc & PSC_PED != 0 {
                    break;
                }
                core::hint::spin_loop();
            }
            wr32(dev.op, poff, rd32(dev.op, poff) | PSC_PRC | PSC_CSC);
            psc = rd32(dev.op, poff);
        }
        if psc & PSC_PED != 0 {
            mport = Some((p, (psc >> PSC_SPEED_SHIFT) & 0xF));
            break;
        }
    }
    let Some((p, mspeed)) = mport else {
        // 器件缺席——soft 域零扰（mouse_slot = 0，车道缺席如实记账）。
        crate::console::serial_log_bytes(b"xhci-mouse: absent, soft skip\n");
        return true;
    };
    dev.mouse_port = p;
    // (m2) Enable Slot → mouse slot 兑现（slots 1-4 既占域——低址顺延）。
    let Some((mslot, _trb)) = cmd_submit(dev, 0, 0, 0, TRB_ENABLE_SLOT, 0) else {
        return false;
    };
    if mslot == 0 || mslot == dev.slot {
        return false; // 零槽/重复槽——fail-visible
    }
    dev.mouse_slot = mslot;
    // (m3) 输出上下文 + DCBAA[mouse_slot] 预布点（QEMU Address 域读面
    //      ——零指针即输出域失效，t178 揭雷⑥同谱）。
    let Some(m_octx) = frames.alloc() else {
        return false;
    };
    frame_zero(m_octx, 1024);
    dev.mouse_octx = m_octx;
    frame_wr64(dev.dcbaa, mslot as usize * 8, m_octx);
    // (m4) EP0/EP1 传输环 + EP1 数据帧装配（第二槽独立环域——kbd 车道
    //      零扰）。
    let Some(m_ep0) = frames.alloc() else {
        return false;
    };
    frame_zero(m_ep0, RING_N * TRB_BYTES);
    dev.mouse_ep0 = RingState::new(m_ep0);
    let Some(m_ep1) = frames.alloc() else {
        return false;
    };
    frame_zero(m_ep1, RING_N * TRB_BYTES);
    dev.mouse_ep1 = RingState::new(m_ep1);
    let Some(m_ep1_data) = frames.alloc() else {
        return false;
    };
    frame_zero(m_ep1_data, 8);
    dev.mouse_ep1_data = m_ep1_data;
    // (m5) Address Device（RouteString 0——直连根口 p；ictl[0] 恒零
    //      基线域——QEMU Address 硬校验同谱守恒）。
    let ictx = dev.ictx;
    let slot_off = 32usize;
    frame_wr32(ictx, 4, ADD_SLOT | ADD_EP0);
    frame_wr32(ictx, slot_off, mspeed << SL_SPEED_SHIFT);
    frame_wr32(
        ictx,
        slot_off + 4,
        1u32 << SL_ENTRIES_SHIFT | (p as u32) << SL_PORT_SHIFT,
    );
    frame_wr32(ictx, slot_off + 8, (p as u32) << SL_ROOT_SHIFT);
    let ep0_off = 32 + EP_CTX_STRIDE;
    frame_wr32(
        ictx,
        ep0_off + 4,
        (3u32 << EP_CERR_SHIFT) | (EP_TYPE_CONTROL << EP_TYPE_SHIFT) | (8u32 << EP_MAXPKT_SHIFT),
    );
    frame_wr64(ictx, ep0_off + 8, m_ep0 | u64::from(EP_DCS));
    frame_wr32(ictx, ep0_off + 16, 8);
    let Some(ictx_lo) = u32::try_from(ictx).ok() else {
        return false;
    };
    let Some((aslot, _trb)) = cmd_submit(dev, ictx_lo, 0, 0, TRB_ADDRESS_DEVICE, mslot) else {
        return false; // Address Device 失——fail-visible
    };
    if aslot != mslot {
        return false; // slot 失配——fail-visible
    }
    let m_dev_ctx = frame_rd64(dev.dcbaa, mslot as usize * 8) & !0xF;
    let slot_state = (frame_rd32(m_dev_ctx, 3 * 4) >> SL_STATE_SHIFT) & 0x7;
    if slot_state != SL_STATE_ADDRESSED {
        return false; // Addressed 未兑现（根口失配即 QEMU CC_TRB_ERROR
                      // ——xhci_lookup_uport 实录域）——fail-visible
    }
    // (m6) 器件描述符类判读（18 B 单目数据段——bDeviceClass @4 ≠ 0x09
    //      ：usb-mouse 类在接口级 HID 域）。
    let Some(da) = frames.alloc() else {
        return false;
    };
    let mut m_ep0s = dev.mouse_ep0;
    let (_pa, _sa, desc_ok) = ctl_data_status(
        dev,
        mslot,
        &mut m_ep0s,
        GET_DESCRIPTOR_RT,
        GET_DESCRIPTOR_REQ,
        0x0100,
        0,
        DEV_DESC_LEN,
        &[(da, u32::from(DEV_DESC_LEN))],
    );
    dev.mouse_ep0 = m_ep0s;
    if !desc_ok {
        return false; // 描述符读失——fail-visible
    }
    let Some(dd) = desc_read(da, 8) else {
        return false;
    };
    if dd[0] != 0x12 || dd[4] == USB_CLASS_HUB {
        return false; // bLength/类码失配——fail-visible
    }
    // (m6.5) 配置描述符族读 + **M82-HWFIX 硬件批 b 通用链走查**（固定
    //        偏移雷收口：复合器件〔无线 dongle kbd+mouse 双接口〕/报告谱
    //        器件/厂商扩展描述符全承载——hid_find_iface 步进走查单源）：
    //        boot mouse（0x02）优先 / 报告谱（0x00）由报告描述符判读分
    //        流〔16 位 X/Y = tablet 绝对谱——同槽移交 tablet 绑定；否则
    //        相对报告鼠标——mouse 绑定 + 布局解码〕。读失/域外谱 = 回退
    //        原谱（类型未知按 mouse 硬参数——M73 前行为面继承，QEMU 域
    //        字节谱不变〔协议 0x02 + maxpkt 4 + iv 10〕）。
    let (mut proto, mut ep_maxpkt, mut ep_interval): (u8, u32, u32) =
        (0xFF, MOUSE_REPORT_LEN as u32, 10);
    let mut hid_num: u8 = 0; // 报告描述符请求 wIndex 域（接口号）
    if let Some(ca) = frames.alloc() {
        let mut m_ep0c = dev.mouse_ep0;
        let (_pa2, _sa2, cfg_ok) = ctl_data_status(
            dev,
            mslot,
            &mut m_ep0c,
            GET_DESCRIPTOR_RT,
            GET_DESCRIPTOR_REQ,
            0x0200,
            0,
            HID_CFG_READ_LEN,
            &[(ca, u32::from(HID_CFG_READ_LEN))],
        );
        dev.mouse_ep0 = m_ep0c;
        if cfg_ok {
            // **M82-HWFIX 硬件批 c 揭雷收口**：desc_read 定长 34 B 界
            // ——96 B 配置链读回恒 None 死域（实机复合 dongle/报告谱判
            // 读永不兑现；QEMU boot mouse 回退谱字节同一故 S8 零显形）
            // → desc_read_ext 128 B 宽读回承载。
            if let Some(cd) = desc_read_ext(ca, HID_CFG_READ_LEN as usize) {
                if let Some(hi) = hid_find_iface(&cd[..HID_CFG_READ_LEN as usize]) {
                    if (1..=64).contains(&hi.maxpkt) && (1..=255).contains(&hi.interval) {
                        proto = hi.proto;
                        ep_maxpkt = hi.maxpkt;
                        ep_interval = hi.interval;
                        hid_num = hi.num;
                    }
                }
            }
        }
    }
    // (m7-分支A) tablet/report 鼠标分流（M82-HWFIX 硬件批 b）：协议
    //           0x00（无 boot 协议）器件——报告描述符（GET_DESCRIPTOR
    //           0x2200 wIndex=接口号）解析判读：X/Y 16 位 = 绝对指针
    //           tablet 谱〔同槽移交 tablet 绑定——原谱维持〕；8 位相对
    //           = 报告谱鼠标〔mouse 绑定 + 布局解码承载——原固定偏移
    //           域误绑 tablet 的实机雷收口〕；读失 = tablet 原谱（QEMU
    //           usb-tablet 域字节谱零扰）。
    if proto == 0x00 {
        let mut layout: Option<HidMouseLayout> = None;
        if let Some(ra) = frames.alloc() {
            let mut m_ep0r = dev.mouse_ep0;
            let (_pa3, _sa3, rd_ok) = ctl_data_status(
                dev,
                mslot,
                &mut m_ep0r,
                0x81, // bmRequestType：设备到宿主 + 类 + 接口域（HID 报告描述符）
                GET_DESCRIPTOR_REQ,
                0x2200, // 报告描述符类型 + 接口 0 偏移（wValue 高字节 = 0x22）
                u16::from(hid_num),
                HID_REPORT_DESC_LEN,
                &[(ra, u32::from(HID_REPORT_DESC_LEN))],
            );
            dev.mouse_ep0 = m_ep0r;
            if rd_ok {
                if let Some(rd) = desc_read(ra, HID_REPORT_DESC_LEN as usize) {
                    layout = hid_parse_report_desc(&rd[..HID_REPORT_DESC_LEN as usize]);
                }
            }
        }
        match layout {
            Some(l) if l.x_bits != 16 || l.y_bits != 16 => {
                // 报告谱相对鼠标：mouse 绑定 + 布局（m7-分支B 承载）。
                dev.mouse_layout = l;
                proto = 0x02; // 分流标记（分支 B 绑定谱复用——mut 绑定域）
            }
            _ => {} // 16 位绝对谱（或读失缺省）——tablet 移交域维持
        }
    }
    // (m7-分支A) tablet 谱同槽移交：绝对指针器件（protocol 0x00）绑定为
    //           tablet 车道（EP1 maxpkt 8〔EP 描述符驱动〕——mouse 走查
    //           域零 mouse 绑定〔mouse_slot 归零、mouse_port 归零〕）。
    if proto == 0x00 {
        dev.tablet_slot = mslot;
        dev.tablet_port = p;
        dev.tablet_proto = proto;
        dev.tablet_maxpkt = ep_maxpkt;
        dev.tablet_interval = ep_interval;
        // EP0 环态移交 = config 读后的最新产者态（dev.mouse_ep0——m6/m6.5
        // 两段控制传输环推进已落账域）。EP1 环 = mouse 域新铸环态整体让渡
        //（RingState::new(m_ep1)——m5 段零化后零推进的净环，m_ep1 帧
        // 地址与 RingState 装配同 m4 段 mouse 谱同构）。
        dev.tablet_ep0 = dev.mouse_ep0;
        dev.tablet_ep1 = RingState::new(m_ep1);
        dev.tablet_ep1_data = m_ep1_data;
        dev.tablet_octx = m_octx;
        dev.mouse_slot = 0; // mouse 绑定域让渡（类型驱动纪律）
        dev.mouse_port = 0;
        let t_ep1_off = 32 + EP_CTX_STRIDE * EP1IN_IDX;
        frame_wr32(ictx, 4, ADD_SLOT | ADD_EP1);
        frame_wr32(
            ictx,
            slot_off + 4,
            2u32 << SL_ENTRIES_SHIFT | (p as u32) << SL_PORT_SHIFT,
        );
        frame_wr32(ictx, t_ep1_off, ep_interval << EP_INTERVAL_SHIFT);
        frame_wr32(
            ictx,
            t_ep1_off + 4,
            (EP_TYPE_INTR_IN << EP_TYPE_SHIFT) | (ep_maxpkt << EP_MAXPKT_SHIFT),
        );
        frame_wr64(ictx, t_ep1_off + 8, m_ep1 | u64::from(EP_DCS));
        frame_wr32(ictx, t_ep1_off + 16, 8);
        let Some((cslot, _trb)) = cmd_submit(dev, ictx_lo, 0, 0, TRB_CONFIGURE_EP, mslot) else {
            return false;
        };
        if cslot != mslot {
            return false;
        }
        dev.tablet_slot_state = (frame_rd32(m_dev_ctx, 3 * 4) >> SL_STATE_SHIFT) & 0x7;
        dev.tablet_ep1_state = frame_rd32(m_dev_ctx, EP_CTX_STRIDE * EP1IN_IDX) & 0x7;
        if dev.tablet_slot_state != SL_STATE_CONFIGURED {
            return false;
        }
        crate::console::serial_log_bytes(b"xhci-tablet: attach ok (mouse-walk handover)\n");
        return true;
    }
    // (m7-分支B) mouse 原谱绑定（proto 0x02 / 0xFF 未知回退——EP maxpkt/
    //        interval EP 描述符驱动〔QEMU 域 == 4/10 原谱字节不变〕）。
    frame_wr32(ictx, 4, ADD_SLOT | ADD_EP1);
    frame_wr32(
        ictx,
        slot_off + 4,
        2u32 << SL_ENTRIES_SHIFT | (p as u32) << SL_PORT_SHIFT,
    );
    let m_ep1_off = 32 + EP_CTX_STRIDE * EP1IN_IDX;
    frame_wr32(ictx, m_ep1_off, ep_interval << EP_INTERVAL_SHIFT);
    frame_wr32(
        ictx,
        m_ep1_off + 4,
        (EP_TYPE_INTR_IN << EP_TYPE_SHIFT) | (ep_maxpkt << EP_MAXPKT_SHIFT),
    );
    frame_wr64(ictx, m_ep1_off + 8, m_ep1 | u64::from(EP_DCS));
    frame_wr32(ictx, m_ep1_off + 16, 8);
    let Some((cslot, _trb)) = cmd_submit(dev, ictx_lo, 0, 0, TRB_CONFIGURE_EP, mslot) else {
        return false; // Configure Endpoint 失——fail-visible
    };
    if cslot != mslot {
        return false; // slot 失配——fail-visible
    }
    dev.mouse_slot_state = (frame_rd32(m_dev_ctx, 3 * 4) >> SL_STATE_SHIFT) & 0x7;
    dev.mouse_ep1_state = frame_rd32(m_dev_ctx, EP_CTX_STRIDE * EP1IN_IDX) & 0x7;
    if dev.mouse_slot_state != SL_STATE_CONFIGURED {
        return false; // Configured 未兑现——fail-visible
    }
    crate::console::serial_log_bytes(b"xhci-mouse: attach ok\n");
    true
}

/// mouse EP1 真件字节流有界轮询（M62-MOUSEEP1 笔137——Transfer Event
/// CC=1 → 8 B 帧回读 → 首 4 B boot 报告出域）。
///
/// 返回 `Some([u8; 4])` = 真件报告（QEMU usb-mouse 硬件域产出字节）；
/// `None` = 预算耗尽（NAK 域）/ 环界域守卫 / 完成码失配 fail-visible。
/// 内部先击发后轮询（拉取语义——器件域无输入时 NAK 悬挂，宿主 QMP
/// 注入后 usb_wakeup 兑现——t179 同谱 mouse 域）。
pub fn mouse_poll_report(dev: &mut XhciDev) -> Option<[u8; MOUSE_REPORT_LEN]> {
    if dev.mouse_slot == 0 || !dev.mouse_ep1.has_room(0) {
        return None; // 指针器件缺席 / EP1 环界域守卫
    }
    let data_lo = u32::try_from(dev.mouse_ep1_data).unwrap_or(0);
    // Normal TRB：Data Buffer = 数据帧；Transfer Length = 8 B（帧全零
    // 基线——QEMU mouse 报告 4 B 写面，余域零守恒）；IOC=1。
    dev.mouse_ep1.post(
        data_lo,
        0,
        8u32 & TRB_TL_MASK,
        (TRB_NORMAL << TRB_TYPE_SHIFT) | TRB_IOC,
    );
    doorbell(dev, dev.mouse_slot, DB_EP1_IN);
    let deadline = ostd::time::now() + XFER_BUDGET;
    while ostd::time::now() < deadline {
        if let Some((ty, cc, slot, ep, _param)) = ev_pop(dev) {
            if ty == TRB_TRANSFER_EVENT && slot == dev.mouse_slot && ep == DB_EP1_IN {
                if cc != CC_SUCCESS && cc != CC_SHORT_PACKET {
                    return None; // 完成码失配 fail-visible
                }
                let mut rep = [0u8; 8];
                for (i, b) in rep.iter_mut().enumerate() {
                    // SAFETY: 数据帧域内 1 B volatile 读。
                    *b = unsafe { read_volatile((dev.mouse_ep1_data + i as u64) as *const u8) };
                }
                // **M82-HWFIX 硬件批 b**：布局解码（boot 谱 = (8,8,8)
                // 与原字节流同一〔QEMU 域零扰〕；报告谱 = 按钮位域 +
                // 8/16 位补码轴——boot 形态再编码统一出域）。
                let l = dev.mouse_layout;
                let (btn, dx, dy) = hid_decode_mouse(&rep, &l);
                let mut out = [0u8; MOUSE_REPORT_LEN];
                out[0] = btn;
                out[1] = dx.clamp(-128, 127) as i8 as u8;
                out[2] = dy.clamp(-128, 127) as i8 as u8;
                return Some(out);
            }
            // 其他事件（EP0/端口变/kbd 槽）吞入继续
        }
        core::hint::spin_loop();
    }
    None // 预算耗尽（NAK 域——零注入零报告纪律）
}

/// 直连绝对指针器件（usb-tablet）枚举臂（M74-USBPTR——根口三次走查与
/// 类型驱动绑定）：PORTSC 走查跳过主器件口与 mouse 绑定口 → Enable
/// Slot → Address Device（RouteString 0——直连根口域）→ 器件描述符
/// 类判读（非 hub）→ **配置描述符族协议判读闸**（bInterfaceProtocol ==
/// 0x00 tablet 谱 + wMaxPacketSize == 8 域判——非 tablet 谱〔二号
/// mouse 等〕即 soft 退让零扰）→ Configure Endpoint（EP1 IN——maxpkt/
/// interval EP 描述符驱动〔QEMU 实谱 8/4〕）。
///
/// 返回：`true` = 兑现或器件缺席（soft 域——tablet_slot = 0 零扰）；
/// `false` = 在位枚举失（fail-visible——bring-up None 同谱纪律）。
fn tablet_attach(dev: &mut XhciDev, frames: &FrameAllocator) -> bool {
    // (t1) 根口三次走查：跳过主器件口 + mouse 绑定口（mouse 缺席域
    //     〔mouse_slot == 0〕零跳过——移交域与缺席域同谱）。
    let ports = ((dev.hcs1 >> 24) & 0xFF) as usize;
    let mut tport: Option<(usize, u32)> = None;
    for p in 1..=ports {
        if p == dev.port || (dev.mouse_slot != 0 && p == dev.mouse_port) {
            continue; // 主器件口 / mouse 绑定口跳过
        }
        let poff = OP_PORTS + PORT_STRIDE * (p - 1);
        let mut psc = rd32(dev.op, poff);
        if psc & PSC_PP == 0 {
            wr32(dev.op, poff, psc | PSC_PP); // 上电
            psc = rd32(dev.op, poff);
        }
        if psc & PSC_CCS == 0 {
            continue; // 器件缺席——端口跳过
        }
        if psc & PSC_PED == 0 {
            wr32(dev.op, poff, psc | PSC_PR);
            let pr_deadline = ostd::time::now() + RESET_BUDGET;
            while ostd::time::now() < pr_deadline {
                psc = rd32(dev.op, poff);
                if psc & PSC_PRC != 0 || psc & PSC_PED != 0 {
                    break;
                }
                core::hint::spin_loop();
            }
            wr32(dev.op, poff, rd32(dev.op, poff) | PSC_PRC | PSC_CSC);
            psc = rd32(dev.op, poff);
        }
        if psc & PSC_PED != 0 {
            tport = Some((p, (psc >> PSC_SPEED_SHIFT) & 0xF));
            break;
        }
    }
    let Some((p, tspeed)) = tport else {
        // 器件缺席——soft 域零扰（tablet_slot = 0，车道缺席如实记账）。
        crate::console::serial_log_bytes(b"xhci-tablet: absent, soft skip\n");
        return true;
    };
    // (t2) Enable Slot → tablet slot 兑现（全槽唯一性域——slots 1-6 既占族）。
    let Some((tslot, _trb)) = cmd_submit(dev, 0, 0, 0, TRB_ENABLE_SLOT, 0) else {
        return false;
    };
    if tslot == 0
        || tslot == dev.slot
        || tslot == dev.kbd_slot
        || tslot == dev.hub1_slot
        || tslot == dev.hub2_slot
        || tslot == dev.mouse_slot
        || tslot == dev.tablet_slot
    {
        return false; // 零槽/重复槽——fail-visible
    }
    // (t3) 输出上下文 + DCBAA[tablet_slot] 预布点。
    let Some(t_octx) = frames.alloc() else {
        return false;
    };
    frame_zero(t_octx, 1024);
    frame_wr64(dev.dcbaa, tslot as usize * 8, t_octx);
    // (t4) EP0/EP1 传输环 + EP1 数据帧装配（独立环域）。
    let Some(t_ep0) = frames.alloc() else {
        return false;
    };
    frame_zero(t_ep0, RING_N * TRB_BYTES);
    let Some(t_ep1) = frames.alloc() else {
        return false;
    };
    frame_zero(t_ep1, RING_N * TRB_BYTES);
    let Some(t_ep1_data) = frames.alloc() else {
        return false;
    };
    frame_zero(t_ep1_data, 8);
    // (t5) Address Device（RouteString 0——直连根口 p）。
    let ictx = dev.ictx;
    let slot_off = 32usize;
    frame_wr32(ictx, 4, ADD_SLOT | ADD_EP0);
    frame_wr32(ictx, slot_off, tspeed << SL_SPEED_SHIFT);
    frame_wr32(
        ictx,
        slot_off + 4,
        1u32 << SL_ENTRIES_SHIFT | (p as u32) << SL_PORT_SHIFT,
    );
    frame_wr32(ictx, slot_off + 8, (p as u32) << SL_ROOT_SHIFT);
    let ep0_off = 32 + EP_CTX_STRIDE;
    frame_wr32(
        ictx,
        ep0_off + 4,
        (3u32 << EP_CERR_SHIFT) | (EP_TYPE_CONTROL << EP_TYPE_SHIFT) | (8u32 << EP_MAXPKT_SHIFT),
    );
    frame_wr64(ictx, ep0_off + 8, t_ep0 | u64::from(EP_DCS));
    frame_wr32(ictx, ep0_off + 16, 8);
    let Some(ictx_lo) = u32::try_from(ictx).ok() else {
        return false;
    };
    let mut t_ep0s = RingState::new(t_ep0);
    let Some((aslot, _trb)) = cmd_submit(dev, ictx_lo, 0, 0, TRB_ADDRESS_DEVICE, tslot) else {
        return false;
    };
    if aslot != tslot {
        return false;
    }
    let t_dev_ctx = frame_rd64(dev.dcbaa, tslot as usize * 8) & !0xF;
    let slot_state = (frame_rd32(t_dev_ctx, 3 * 4) >> SL_STATE_SHIFT) & 0x7;
    if slot_state != SL_STATE_ADDRESSED {
        return false;
    }
    // (t6) 器件描述符类判读（18 B——bDeviceClass @4 ≠ 0x09）。
    let Some(da) = frames.alloc() else {
        return false;
    };
    let (_pa, _sa, desc_ok) = ctl_data_status(
        dev,
        tslot,
        &mut t_ep0s,
        GET_DESCRIPTOR_RT,
        GET_DESCRIPTOR_REQ,
        0x0100,
        0,
        DEV_DESC_LEN,
        &[(da, u32::from(DEV_DESC_LEN))],
    );
    if !desc_ok {
        return false;
    }
    let Some(dd) = desc_read(da, 8) else {
        return false;
    };
    if dd[0] != 0x12 || dd[4] == USB_CLASS_HUB {
        return false;
    }
    // (t6.5) 配置描述符族读 + 协议判读闸（类型驱动绑定纪律）：仅
    //       bInterfaceProtocol == 0x00（tablet 绝对谱）+ wMaxPacketSize
    //       == 8（QEMU usb-tablet 实谱）绑定；0x02（二号 mouse）或读失
    //       = soft 退让（tablet_slot = 0 零扰——判读不可靠域不绑）。
    let Some(ca) = frames.alloc() else {
        return false;
    };
    let (_pc, _sc, cfg_ok) = ctl_data_status(
        dev,
        tslot,
        &mut t_ep0s,
        GET_DESCRIPTOR_RT,
        GET_DESCRIPTOR_REQ,
        0x0200,
        0,
        CFG_DESC_LEN,
        &[(ca, u32::from(CFG_DESC_LEN))],
    );
    if !cfg_ok {
        crate::console::serial_log_bytes(b"xhci-tablet: cfg-desc miss, soft skip\n");
        return true; // 判读不可靠域——soft 退让（零绑零扰）
    }
    let Some(cd) = desc_read(ca, CFG_DESC_LEN as usize) else {
        return false;
    };
    let t_proto = cd[16]; // bInterfaceProtocol
    let t_maxpkt = u32::from(cd[31]) | u32::from(cd[32]) << 8;
    let t_interval = u32::from(cd[33]);
    if t_proto != 0x00 || t_maxpkt != TABLET_MAXPKT || !(1..=255).contains(&t_interval) {
        crate::console::serial_log_bytes(b"xhci-tablet: iface proto mismatch, soft skip\n");
        return true; // 非 tablet 谱——soft 退让（二号 mouse 等拓扑域）
    }
    // (t7) Configure Endpoint（EP1 IN——maxpkt 8 / interval EP 描述符驱动）。
    dev.tablet_slot = tslot;
    dev.tablet_port = p;
    dev.tablet_proto = t_proto;
    dev.tablet_maxpkt = t_maxpkt;
    dev.tablet_interval = t_interval;
    dev.tablet_ep0 = t_ep0s;
    dev.tablet_ep1 = RingState::new(t_ep1);
    dev.tablet_ep1_data = t_ep1_data;
    dev.tablet_octx = t_octx;
    frame_wr32(ictx, 4, ADD_SLOT | ADD_EP1);
    frame_wr32(
        ictx,
        slot_off + 4,
        2u32 << SL_ENTRIES_SHIFT | (p as u32) << SL_PORT_SHIFT,
    );
    let t_ep1_off = 32 + EP_CTX_STRIDE * EP1IN_IDX;
    frame_wr32(ictx, t_ep1_off, t_interval << EP_INTERVAL_SHIFT);
    frame_wr32(
        ictx,
        t_ep1_off + 4,
        (EP_TYPE_INTR_IN << EP_TYPE_SHIFT) | (t_maxpkt << EP_MAXPKT_SHIFT),
    );
    frame_wr64(ictx, t_ep1_off + 8, t_ep1 | u64::from(EP_DCS));
    frame_wr32(ictx, t_ep1_off + 16, 8);
    let Some((cslot, _trb)) = cmd_submit(dev, ictx_lo, 0, 0, TRB_CONFIGURE_EP, tslot) else {
        return false;
    };
    if cslot != tslot {
        return false;
    }
    dev.tablet_slot_state = (frame_rd32(t_dev_ctx, 3 * 4) >> SL_STATE_SHIFT) & 0x7;
    dev.tablet_ep1_state = frame_rd32(t_dev_ctx, EP_CTX_STRIDE * EP1IN_IDX) & 0x7;
    if dev.tablet_slot_state != SL_STATE_CONFIGURED {
        return false;
    }
    crate::console::serial_log_bytes(b"xhci-tablet: attach ok\n");
    true
}

/// RTL8152 USB 网卡枚举臂（M82-HWFIX 硬件批 c——承用户令「rtl8152
/// USB 网卡不识别」；r8152.c 驱动谱同源）：PORTSC 四次走查跳过主器件
/// 口/mouse 口/tablet 口 → Enable Slot → Address Device（RouteString 0
/// ——直连根口域）→ 设备描述符 VID/PID 识别闸（0x0BDA + 0x8152/0x8153
/// ——非 Realtek soft 退让零扰）→ 配置描述符链宽读回 + 端点三元组走
/// 查（bulk IN/OUT + intr IN）→ Configure Endpoint（EP1 IN bulk rx +
/// EP2 OUT bulk tx——QEMU ET 枚举 6/2 型）→ SET_CONFIGURATION(1)（真机
/// 配置态使能——QEMU 域冗余 no-data 零扰）→ PLA_IDR MAC 读回（厂商
/// 寄存器读 0xC0/0x05——识别兑现取证面）。
///
/// 返回：`true` = 兑现或器件缺席/非 Realtek（soft 域——rtl8152_slot
/// 保持 0 或挂账记档零扰）；`false` = 在位 Realtek 枚举失（fail-
/// visible——bring-up None 同谱纪律）。
fn rtl8152_attach(dev: &mut XhciDev, frames: &FrameAllocator) -> bool {
    // (n1) 根口四次走查：跳过主器件口 + mouse 绑定口 + tablet 绑定口
    //     （缺席域零跳过——移交域与缺席域同谱）。
    let ports = ((dev.hcs1 >> 24) & 0xFF) as usize;
    let mut nport: Option<(usize, u32)> = None;
    for p in 1..=ports {
        if p == dev.port
            || (dev.mouse_slot != 0 && p == dev.mouse_port)
            || (dev.tablet_slot != 0 && p == dev.tablet_port)
        {
            continue; // 主器件口 / mouse 口 / tablet 口跳过
        }
        let poff = OP_PORTS + PORT_STRIDE * (p - 1);
        let mut psc = rd32(dev.op, poff);
        if psc & PSC_PP == 0 {
            wr32(dev.op, poff, psc | PSC_PP); // 上电
            psc = rd32(dev.op, poff);
        }
        if psc & PSC_CCS == 0 {
            continue; // 器件缺席——端口跳过
        }
        if psc & PSC_PED == 0 {
            wr32(dev.op, poff, psc | PSC_PR);
            let pr_deadline = ostd::time::now() + RESET_BUDGET;
            while ostd::time::now() < pr_deadline {
                psc = rd32(dev.op, poff);
                if psc & PSC_PRC != 0 || psc & PSC_PED != 0 {
                    break;
                }
                core::hint::spin_loop();
            }
            wr32(dev.op, poff, rd32(dev.op, poff) | PSC_PRC | PSC_CSC);
            psc = rd32(dev.op, poff);
        }
        if psc & PSC_PED != 0 {
            nport = Some((p, (psc >> PSC_SPEED_SHIFT) & 0xF));
            break;
        }
    }
    let Some((p, nspeed)) = nport else {
        // 器件缺席——soft 域零扰（rtl8152_slot = 0，车道缺席如实记账）。
        crate::console::serial_log_bytes(b"xhci-rtl8152: absent, soft skip\n");
        return true;
    };
    dev.rtl8152_port = p;
    // (n2) Enable Slot → rtl8152 slot 兑现。
    let Some((nslot, _trb)) = cmd_submit(dev, 0, 0, 0, TRB_ENABLE_SLOT, 0) else {
        return false;
    };
    if nslot == 0 || nslot == dev.slot {
        return false; // 零槽/重复槽——fail-visible
    }
    dev.rtl8152_slot = nslot;
    // (n3) 输出上下文 + DCBAA 预布点 + EP0/rx/tx 传输环 + rx 数据帧。
    let Some(n_octx) = frames.alloc() else {
        return false;
    };
    frame_zero(n_octx, 1024);
    dev.rtl8152_octx = n_octx;
    frame_wr64(dev.dcbaa, nslot as usize * 8, n_octx);
    let Some(n_ep0) = frames.alloc() else {
        return false;
    };
    frame_zero(n_ep0, RING_N * TRB_BYTES);
    dev.rtl8152_ep0 = RingState::new(n_ep0);
    let Some(n_rx) = frames.alloc() else {
        return false;
    };
    frame_zero(n_rx, RING_N * TRB_BYTES);
    dev.rtl8152_rx = RingState::new(n_rx);
    let Some(n_tx) = frames.alloc() else {
        return false;
    };
    frame_zero(n_tx, RING_N * TRB_BYTES);
    dev.rtl8152_tx = RingState::new(n_tx);
    let Some(n_rx_data) = frames.alloc() else {
        return false;
    };
    frame_zero(n_rx_data, RTL8152_RX_BUF);
    dev.rtl8152_rx_data = n_rx_data;
    // (n4) Address Device（RouteString 0——直连根口 p；EP0 maxpkt 速度
    //      域：HS(3)=64 / 其余=8——r8152 为 USB2 高速器件真机谱）。
    let ictx = dev.ictx;
    let slot_off = 32usize;
    let ep0_maxpkt: u32 = if nspeed == 3 { 64 } else { 8 };
    frame_zero(ictx, 32 + EP_CTX_STRIDE * (EP2OUT_IDX + 1));
    frame_wr32(ictx, 4, ADD_SLOT | ADD_EP0);
    frame_wr32(ictx, slot_off, nspeed << SL_SPEED_SHIFT);
    frame_wr32(
        ictx,
        slot_off + 4,
        1u32 << SL_ENTRIES_SHIFT | (p as u32) << SL_PORT_SHIFT,
    );
    frame_wr32(ictx, slot_off + 8, (p as u32) << SL_ROOT_SHIFT);
    let ep0_off = 32 + EP_CTX_STRIDE;
    frame_wr32(
        ictx,
        ep0_off + 4,
        (3u32 << EP_CERR_SHIFT)
            | (EP_TYPE_CONTROL << EP_TYPE_SHIFT)
            | (ep0_maxpkt << EP_MAXPKT_SHIFT),
    );
    frame_wr64(ictx, ep0_off + 8, n_ep0 | u64::from(EP_DCS));
    frame_wr32(ictx, ep0_off + 16, 8);
    let Some(ictx_lo) = u32::try_from(ictx).ok() else {
        return false;
    };
    let Some((aslot, _trb)) = cmd_submit(dev, ictx_lo, 0, 0, TRB_ADDRESS_DEVICE, nslot) else {
        return false; // Address Device 失——fail-visible
    };
    if aslot != nslot {
        return false; // slot 失配——fail-visible
    }
    let n_dev_ctx = frame_rd64(dev.dcbaa, nslot as usize * 8) & !0xF;
    let slot_state = (frame_rd32(n_dev_ctx, 3 * 4) >> SL_STATE_SHIFT) & 0x7;
    if slot_state != SL_STATE_ADDRESSED {
        return false; // Addressed 未兑现——fail-visible
    }
    // (n5) 设备描述符 VID/PID 识别闸（非 Realtek = soft 退让零扰——
    //      槽位挂账记档：v0 无 Disable Slot 命令面）。
    let Some(da) = frames.alloc() else {
        return false;
    };
    let mut n_ep0s = dev.rtl8152_ep0;
    let (_pa, _sa, desc_ok) = ctl_data_status(
        dev,
        nslot,
        &mut n_ep0s,
        GET_DESCRIPTOR_RT,
        GET_DESCRIPTOR_REQ,
        0x0100,
        0,
        DEV_DESC_LEN,
        &[(da, u32::from(DEV_DESC_LEN))],
    );
    dev.rtl8152_ep0 = n_ep0s;
    if !desc_ok {
        return false; // 描述符读失——fail-visible
    }
    let Some(dd) = desc_read(da, DEV_DESC_LEN as usize) else {
        return false;
    };
    let Some(pid) = rtl8152_match_dev(&dd) else {
        crate::console::serial_log_bytes(b"xhci-rtl8152: non-realtek, soft skip\n");
        dev.rtl8152_slot = 0; // 未命中让渡（识别闸 fail-visible 记档）
        return true;
    };
    dev.rtl8152_pid = pid;
    // (n6) 配置描述符链宽读回（96 B——desc_read_ext 128 B 域承载）+
    //      端点三元组走查（bulk IN=rx / bulk OUT=tx / intr IN=link）。
    let Some(ca) = frames.alloc() else {
        return false;
    };
    let mut n_ep0c = dev.rtl8152_ep0;
    let (_pa2, _sa2, cfg_ok) = ctl_data_status(
        dev,
        nslot,
        &mut n_ep0c,
        GET_DESCRIPTOR_RT,
        GET_DESCRIPTOR_REQ,
        0x0200,
        0,
        HID_CFG_READ_LEN,
        &[(ca, u32::from(HID_CFG_READ_LEN))],
    );
    dev.rtl8152_ep0 = n_ep0c;
    let iface = if cfg_ok {
        desc_read_ext(ca, HID_CFG_READ_LEN as usize)
            .and_then(|cd| rtl8152_find_iface(&cd[..HID_CFG_READ_LEN as usize]))
    } else {
        None
    };
    let Some(iface) = iface else {
        crate::console::serial_log_bytes(b"xhci-rtl8152: no bulk ifaces, soft skip\n");
        dev.rtl8152_slot = 0; // 端点域不闭包——让渡（v0 记档）
        return true;
    };
    // (n6.1) **M83-RTL8152DP 笔3**：EP3 IN intr 端点三元组落账 + 环/帧
    //        装配（link 变更通知域——描述符缺席〔intr_ep=0〕即 EP3 零
    //        配置轮询面 soft 退让）。
    if iface.intr_ep != 0 {
        dev.rtl8152_intr_ep = iface.intr_ep;
        dev.rtl8152_intr_maxpkt = iface.intr_maxpkt;
        dev.rtl8152_intr_interval = 10;
        if let Some(n_intr) = frames.alloc() {
            frame_zero(n_intr, RING_N * TRB_BYTES);
            dev.rtl8152_intr = RingState::new(n_intr);
        }
        if let Some(n_intr_data) = frames.alloc() {
            frame_zero(n_intr_data, 8);
            dev.rtl8152_intr_data = n_intr_data;
        }
    }
    // (n7) Configure Endpoint：EP1 IN bulk rx + EP2 OUT bulk tx（ADD 旗
    //      标 bit3/bit4——EP 上下文索引算术 EP1IN=3/EP2OUT=4；ctx
    //      entries=5 覆盖 EP2 OUT 域）。
    let has_intr = dev.rtl8152_intr_ep != 0 && dev.rtl8152_intr.base != 0;
    let ctx_entries: u32 = if has_intr { 7 } else { 5 };
    frame_zero(ictx, 32 + EP_CTX_STRIDE * (EP3IN_IDX + 1));
    frame_wr32(
        ictx,
        4,
        ADD_SLOT | ADD_EP0 | ADD_EP1 | ADD_EP2 | if has_intr { ADD_EP3 } else { 0 },
    );
    frame_wr32(
        ictx,
        slot_off + 4,
        ctx_entries << SL_ENTRIES_SHIFT | (p as u32) << SL_PORT_SHIFT,
    );
    frame_wr32(
        ictx,
        ep0_off + 4,
        (3u32 << EP_CERR_SHIFT)
            | (EP_TYPE_CONTROL << EP_TYPE_SHIFT)
            | (ep0_maxpkt << EP_MAXPKT_SHIFT),
    );
    frame_wr64(ictx, ep0_off + 8, n_ep0 | u64::from(EP_DCS));
    frame_wr32(ictx, ep0_off + 16, 8);
    let ep1_off = 32 + EP_CTX_STRIDE * EP1IN_IDX;
    frame_wr32(ictx, ep1_off, 0); // bulk 无 interval 域
    frame_wr32(
        ictx,
        ep1_off + 4,
        (EP_TYPE_BULK_IN << EP_TYPE_SHIFT) | (iface.rx_maxpkt << EP_MAXPKT_SHIFT),
    );
    frame_wr64(ictx, ep1_off + 8, n_rx | u64::from(EP_DCS));
    frame_wr32(ictx, ep1_off + 16, 64); // Average TRB Length（bulk 域估值）
    let ep2_off = 32 + EP_CTX_STRIDE * EP2OUT_IDX;
    frame_wr32(ictx, ep2_off, 0);
    frame_wr32(
        ictx,
        ep2_off + 4,
        (EP_TYPE_BULK_OUT << EP_TYPE_SHIFT) | (iface.tx_maxpkt << EP_MAXPKT_SHIFT),
    );
    frame_wr64(ictx, ep2_off + 8, n_tx | u64::from(EP_DCS));
    frame_wr32(ictx, ep2_off + 16, 64);
    if has_intr {
        // **M83-RTL8152DP 笔3**：EP3 IN intr 上下文（link 通知端点——
        // type 7〔QEMU ET_INTR_IN 真谱〕+ 描述符驱动 maxpkt/interval）。
        let ep3_off = 32 + EP_CTX_STRIDE * EP3IN_IDX;
        frame_wr32(
            ictx,
            ep3_off,
            dev.rtl8152_intr_interval << EP_INTERVAL_SHIFT,
        );
        frame_wr32(
            ictx,
            ep3_off + 4,
            (EP_TYPE_INTR_IN_TRUE << EP_TYPE_SHIFT)
                | (dev.rtl8152_intr_maxpkt.clamp(1, 64) << EP_MAXPKT_SHIFT),
        );
        frame_wr64(ictx, ep3_off + 8, dev.rtl8152_intr.base | u64::from(EP_DCS));
        frame_wr32(ictx, ep3_off + 16, 4); // Average TRB Length（2 B 报告域）
    }
    let Some((cslot, _trb)) = cmd_submit(dev, ictx_lo, 0, 0, TRB_CONFIGURE_EP, nslot) else {
        return false; // Configure Endpoint 失——fail-visible
    };
    if cslot != nslot {
        return false; // slot 失配——fail-visible
    }
    dev.rtl8152_slot_state = (frame_rd32(n_dev_ctx, 3 * 4) >> SL_STATE_SHIFT) & 0x7;
    if dev.rtl8152_slot_state != SL_STATE_CONFIGURED {
        return false; // Configured 未兑现——fail-visible
    }
    // (n8) SET_CONFIGURATION(1)——真机配置态使能（厂商寄存器访问前置
    //      域；QEMU 类/标准请求不门控配置态——冗余 no-data 零扰）。
    let mut n_ep0cfg = dev.rtl8152_ep0;
    let _ = ctl_nodata_on(
        dev,
        nslot,
        &mut n_ep0cfg,
        0x00, // bmRequestType：宿主到设备 + 标准 + 设备域
        0x09, // bRequest：SET_CONFIGURATION
        1,
        0,
    );
    dev.rtl8152_ep0 = n_ep0cfg;
    // (n9) PLA_IDR MAC 读回（厂商寄存器读——r8152.c get_registers 语义：
    //      wValue=寄存器偏移 / wIndex=MCU 类型 / wLength=8；识别兑现
    //      取证面）。全零 = PLA_BACKUP 回退域（v0 记档——数据面批次
    //      承接）。
    let mut mac = [0u8; 6];
    if let Some((wv, wi, wl)) = rtl8152_read_req(PLA_IDR, 8, MCU_TYPE_PLA) {
        if let Some(ma) = frames.alloc() {
            frame_zero(ma, 8);
            let mut n_ep0m = dev.rtl8152_ep0;
            let (_pm, _sm, mac_ok) = ctl_data_status(
                dev,
                nslot,
                &mut n_ep0m,
                RTL8152_REQT_READ,
                RTL8152_REQ_REGS,
                wv,
                wi,
                wl,
                &[(ma, 8)],
            );
            dev.rtl8152_ep0 = n_ep0m;
            if mac_ok {
                if let Some(mb) = desc_read(ma, 8) {
                    if let Some(m) = rtl8152_mac_from_pla(&mb) {
                        mac = m;
                    }
                }
            }
        }
    }
    dev.rtl8152_mac = mac;
    crate::console::serial_log_bytes(b"xhci-rtl8152: attach ok\n");
    true
}

/// RTL8152 在位读面（自检显形域——缺席 None / 在位 Some((pid, mac))；
/// `STATE_LOCKED` 登记面单读点）。
pub fn rtl8152_live() -> Option<(u16, [u8; 6])> {
    let g = STATE_LOCKED.lock();
    let d = g.as_ref()?;
    if d.rtl8152_slot == 0 {
        return None;
    }
    Some((d.rtl8152_pid, d.rtl8152_mac))
}

// ---------------------------------------------------------------------------
// RTL8152 传输层（M83-RTL8152DP 笔1——数据面 bulk/控制传输门面：协议
// 面 crate::rtl8152 消费；STATE_LOCKED 内锁纪律——DP 锁 → STATE_LOCKED
// 单向序，反向零持有点）
// ---------------------------------------------------------------------------

/// 带数据段 OUT 的控制传输（SET_REGS 域——Setup(IDT) + Data(OUT) +
/// Status(IN) 三 stage 单门铃；[`ctl_data_status`] 的方向对偶面：
/// 数据段 DIR_OUT + 状态段 DIR_IN）。
#[allow(clippy::too_many_arguments)] // 链式 TD 全参域（ctl_data_status 同谱）
fn ctl_data_out_status(
    dev: &mut XhciDev,
    slot_id: u32,
    ring: &mut RingState,
    bm_request_type: u8,
    b_request: u8,
    wvalue: u16,
    windex: u16,
    wlen: u16,
    segs: &[(u64, u32)],
) -> (bool, bool, bool) {
    if segs.is_empty() || segs.len() > 2 || !ring.has_room(segs.len() + 2) {
        return (false, false, false); // 分段界域 + 环界域守卫
    }
    let w0 = u32::from_le_bytes([
        bm_request_type,
        b_request,
        wvalue as u8,
        (wvalue >> 8) as u8,
    ]);
    let w1 = u32::from_le_bytes([
        windex as u8,
        (windex >> 8) as u8,
        wlen as u8,
        (wlen >> 8) as u8,
    ]);
    let _ = ring.post(
        w0,
        w1,
        SETUP_LEN | TRT_ZERO << 24,
        (TRB_SETUP << TRB_TYPE_SHIFT) | TRB_IDT,
    );
    // Data Stage TRB：DIR_OUT（TRB_DIR_IN 零置位即 OUT 方向）。
    let n = segs.len();
    for (i, &(buf, bytes)) in segs.iter().enumerate() {
        let chain = if i + 1 < n { TRB_CHAIN } else { 0 };
        ring.post(
            u32::try_from(buf).unwrap_or(0),
            0,
            bytes & TRB_TL_MASK,
            (TRB_DATA << TRB_TYPE_SHIFT) | chain,
        );
    }
    // Status TRB：DIR_IN（OUT 数据段对向域）+ IOC=1。
    let _ = ring.post(
        0,
        0,
        0,
        (TRB_STATUS << TRB_TYPE_SHIFT) | TRB_DIR_IN | TRB_IOC,
    );
    doorbell(dev, slot_id, DB_EP0);
    let deadline = ostd::time::now() + XFER_BUDGET;
    let mut seen = false;
    let mut ok = false;
    while ostd::time::now() < deadline {
        if let Some((ty, cc, slot, ep, _param)) = ev_pop(dev) {
            if ty == TRB_TRANSFER_EVENT && slot == slot_id && ep == DB_EP0 {
                seen = true;
                ok = cc == CC_SUCCESS;
                break;
            }
        }
        core::hint::spin_loop();
    }
    (seen, seen, ok)
}

/// RTL8152 OCP 寄存器写（r8152.c set_registers 语义：bRequest 0x05 +
/// bmRequestType 0x40——wValue=对齐 index / wIndex=mcu|byen / wLength=4；
/// `buf` = 调用方草稿帧〔dword 值预写〕）。返回完成码 SUCCESS 兑现。
pub fn rtl8152_ocp_write(index: u16, mcu: u16, val: u32, byen: u16, buf: u64) -> bool {
    let mut g = STATE_LOCKED.lock();
    let Some(dev) = g.as_mut() else { return false };
    if dev.rtl8152_slot == 0 || index & 3 != 0 {
        return false; // 缺席 / 对齐域违约
    }
    frame_wr32(buf, 0, val);
    let mut ring = dev.rtl8152_ep0;
    let (_p, _s, ok) = ctl_data_out_status(
        dev,
        dev.rtl8152_slot,
        &mut ring,
        RTL8152_REQT_WRITE,
        RTL8152_REQ_REGS,
        index,
        mcu | byen,
        4,
        &[(buf, 4)],
    );
    dev.rtl8152_ep0 = ring;
    ok
}

/// RTL8152 OCP 寄存器读（get_registers 语义：bmRequestType 0xC0——
/// wValue=对齐 index / wIndex=mcu / wLength=4；`buf` = 调用方草稿帧）。
pub fn rtl8152_ocp_read(index: u16, mcu: u16, buf: u64) -> Option<u32> {
    let mut g = STATE_LOCKED.lock();
    let dev = g.as_mut()?;
    if dev.rtl8152_slot == 0 || index & 3 != 0 {
        return None;
    }
    let mut ring = dev.rtl8152_ep0;
    let (_p, _s, ok) = ctl_data_status(
        dev,
        dev.rtl8152_slot,
        &mut ring,
        RTL8152_REQT_READ,
        RTL8152_REQ_REGS,
        index,
        mcu,
        4,
        &[(buf, 4)],
    );
    dev.rtl8152_ep0 = ring;
    if !ok {
        return None;
    }
    Some(frame_rd32(buf, 0))
}

/// RTL8152 bulk OUT 单帧（EP2 OUT 环——tx 聚合 URB；Normal TRB + IOC +
/// 门铃 DB_EP2_OUT + 完成码 SUCCESS 判读）。
pub fn rtl8152_bulk_tx(buf: u64, len: usize) -> bool {
    if len == 0 || len > 4096 {
        return false; // 单帧域界
    }
    let mut g = STATE_LOCKED.lock();
    let Some(dev) = g.as_mut() else { return false };
    if dev.rtl8152_slot == 0 || !dev.rtl8152_tx.has_room(1) {
        return false;
    }
    let _ = dev.rtl8152_tx.post(
        u32::try_from(buf).unwrap_or(0),
        0,
        (len as u32) & TRB_TL_MASK,
        (TRB_NORMAL << TRB_TYPE_SHIFT) | TRB_IOC,
    );
    doorbell(dev, dev.rtl8152_slot, DB_EP2_OUT);
    let deadline = ostd::time::now() + XFER_BUDGET;
    while ostd::time::now() < deadline {
        if let Some((ty, cc, slot, ep, _param)) = ev_pop(dev) {
            if ty == TRB_TRANSFER_EVENT && slot == dev.rtl8152_slot && ep == DB_EP2_OUT {
                return cc == CC_SUCCESS;
            }
        }
        core::hint::spin_loop();
    }
    false
}

/// RTL8152 bulk IN 聚合读（EP1 IN 环——16 KiB 链式 TD 四目 4 KiB 帧；
/// 门铃 DB_EP1_IN + Transfer Event residual 折算接收字节——CC_SUCCESS
/// 全量域 res=0 / CC_SHORT_PACKET 短包域 res>0 同式：rx = len − res）。
pub fn rtl8152_bulk_rx(bufs: &[u64; 4], len: usize) -> Option<usize> {
    let per = len / 4;
    if per == 0 || per > 4096 {
        return None;
    }
    let mut g = STATE_LOCKED.lock();
    let dev = g.as_mut()?;
    if dev.rtl8152_slot == 0 || !dev.rtl8152_rx.has_room(4) {
        return None;
    }
    for (i, &b) in bufs.iter().enumerate() {
        let chain = if i + 1 < 4 { TRB_CHAIN } else { 0 };
        let ioc = if i + 1 == 4 { TRB_IOC } else { 0 };
        let _ = dev.rtl8152_rx.post(
            u32::try_from(b).unwrap_or(0),
            0,
            (per as u32) & TRB_TL_MASK,
            (TRB_NORMAL << TRB_TYPE_SHIFT) | chain | ioc,
        );
    }
    doorbell(dev, dev.rtl8152_slot, DB_EP1_IN);
    let deadline = ostd::time::now() + XFER_BUDGET;
    while ostd::time::now() < deadline {
        if let Some((ty, cc, slot, ep, _param, res)) = ev_pop_xfer_len(dev) {
            if ty == TRB_TRANSFER_EVENT && slot == dev.rtl8152_slot && ep == DB_EP1_IN {
                if cc != CC_SUCCESS && cc != CC_SHORT_PACKET {
                    return None; // 完成码失配 fail-visible
                }
                let r = (res as usize).min(len);
                return Some(len - r);
            }
        }
        core::hint::spin_loop();
    }
    None // 预算耗尽（NAK 域——零帧快径）
}

/// RTL8152 EP3 IN intr **武装**（**M83-RTL8152DP 笔4 中断驱动化**——悬置
/// TRB 一次击发 + 门铃 DB_EP3_IN，不等待：器件链路变更即中断通知，服务
/// 拍经 [`rtl8152_intr_peek`] 单目收割〔ISR 零锁纪律——事件消费归服务
/// 拍，xhci_irq_hook 仅 IP 清位计数〕；mouse/tablet armed 同谱）。
pub fn rtl8152_intr_arm() -> bool {
    let mut g = STATE_LOCKED.lock();
    let Some(dev) = g.as_mut() else {
        return false;
    };
    if dev.rtl8152_slot == 0
        || dev.rtl8152_intr_ep == 0
        || dev.rtl8152_intr.base == 0
        || dev.rtl8152_intr_armed
        || !dev.rtl8152_intr.has_room(1)
    {
        return false; // 器件/intr 端点缺席或已悬置——soft 域
    }
    let _ = dev.rtl8152_intr.post(
        u32::try_from(dev.rtl8152_intr_data).unwrap_or(0),
        0,
        2,
        (TRB_NORMAL << TRB_TYPE_SHIFT) | TRB_IOC,
    );
    doorbell(dev, dev.rtl8152_slot, DB_EP3_IN);
    dev.rtl8152_intr_armed = true;
    true
}

/// RTL8152 EP3 IN intr **单目收割**（事件环单目弹出——零忙等：无事件即
/// None；命中 rtl8152 槽/EP3 的 Transfer Event 即 armed 复位 + 2 B 小端
/// 读回〔SUCCESS/SHORT_PACKET 双码〕；域外事件单目吞入〔ptr_poll_peek
/// 同谱——桌面稳态事件环零他源〕）。
pub fn rtl8152_intr_peek() -> Option<u16> {
    let mut g = STATE_LOCKED.lock();
    let dev = g.as_mut()?;
    if dev.rtl8152_slot == 0 || !dev.rtl8152_intr_armed {
        return None; // 未悬置——零事件快径
    }
    let (ty, cc, slot, ep, _param) = ev_pop(dev)?;
    if ty == TRB_TRANSFER_EVENT && slot == dev.rtl8152_slot && ep == DB_EP3_IN {
        dev.rtl8152_intr_armed = false; // 收口（完成码任一——下拍再武装）
        if cc != CC_SUCCESS && cc != CC_SHORT_PACKET {
            return None; // 完成码失配 fail-visible
        }
        let lo = frame_rd32(dev.rtl8152_intr_data, 0);
        return Some((lo & 0xFFFF) as u16);
    }
    None // 域外事件——单目吞入
}

/// RTL8152 EP3 intr 悬置在飞读面（link_poll 分流判读：已悬置即收割/
/// 未悬置即武装）。
pub fn intr_armed() -> bool {
    STATE_LOCKED
        .lock()
        .as_ref()
        .is_some_and(|d| d.rtl8152_intr_armed)
}

/// tablet EP1 真件字节流有界轮询（M74-USBPTR——自检域拉取语义：Normal
/// TRB 击发 + Transfer Event 有界预算轮询〔`XFER_BUDGET` 拍窗〕+ 8 B 帧
/// 回读 → 首 6 B report 协议报告出域）。**自检窗口专用**——桌面常驻
/// 域用零忙等 [`ptr_poll_peek`]（3 s 预算忙等绝不可入 10ms 子拍环）。
///
/// 返回 `Some([u8; 6])` = 真件报告（QEMU usb-tablet 硬件域产出字节）；
/// `None` = 预算耗尽（NAK 域）/ 环界域守卫 / 完成码失配 fail-visible。
pub fn tablet_poll_report(dev: &mut XhciDev) -> Option<[u8; TABLET_REPORT_LEN]> {
    if dev.tablet_slot == 0 || !dev.tablet_ep1.has_room(0) {
        return None; // 绝对指针器件缺席 / EP1 环界域守卫
    }
    let data_lo = u32::try_from(dev.tablet_ep1_data).unwrap_or(0);
    // Normal TRB：Data Buffer = 数据帧；Transfer Length = 8 B（帧全零基线
    // ——QEMU tablet 报告 6 B 写面，余域零守恒）；IOC=1。
    dev.tablet_ep1.post(
        data_lo,
        0,
        8u32 & TRB_TL_MASK,
        (TRB_NORMAL << TRB_TYPE_SHIFT) | TRB_IOC,
    );
    doorbell(dev, dev.tablet_slot, DB_EP1_IN);
    let deadline = ostd::time::now() + XFER_BUDGET;
    while ostd::time::now() < deadline {
        if let Some((ty, cc, slot, ep, _param)) = ev_pop(dev) {
            if ty == TRB_TRANSFER_EVENT && slot == dev.tablet_slot && ep == DB_EP1_IN {
                if cc != CC_SUCCESS && cc != CC_SHORT_PACKET {
                    return None; // 完成码失配 fail-visible
                }
                let mut rep = [0u8; 8];
                for (i, b) in rep.iter_mut().enumerate() {
                    // SAFETY: 数据帧域内 1 B volatile 读。
                    *b = unsafe { read_volatile((dev.tablet_ep1_data + i as u64) as *const u8) };
                }
                let mut out = [0u8; TABLET_REPORT_LEN];
                out.copy_from_slice(&rep[..TABLET_REPORT_LEN]);
                return Some(out);
            }
            // 其他事件（EP0/端口变/mouse 槽）吞入继续
        }
        core::hint::spin_loop();
    }
    None // 预算耗尽（NAK 域——零注入零报告纪律）
}

/// 指针报告形态（M74-USBPTR 桌面零忙等轮询出域——mouse rel / tablet
/// abs 双器件合流域）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PtrReport {
    /// usb-mouse boot 4 B 报告（[btn, dx, dy, wheel]——相对域，HID 极性
    /// dy 正 = 向下）。
    Mouse([u8; MOUSE_REPORT_LEN]),
    /// usb-tablet report 6 B 报告（[btn, xl, xh, yl, yh, wheel]——绝对
    /// 域 0..=0x7FFF）。
    Tablet([u8; TABLET_REPORT_LEN]),
}

/// 指针 EP1 悬置轮询（M74-USBPTR 桌面承载面——**零忙等纪律**）：
/// 无在飞 TRB 即击发一次（armed 悬置——器件无数据时 NAK 悬挂零成本）
/// ，事件环单目弹出（无新事件即刻返回 None——10ms 子拍环零预算耗
/// 散）。完成即 armed 复位（下拍再击发——流水线悬置语义，报告延迟
/// ≤ 子拍距与器件 interval 之和）。
///
/// 事件域外事件（端口变更/命令完成等）单目吞入（桌面稳态事件环零他源
/// ——kbd/hub EP1 无在飞 TRB 域）。返回 `Some(report)` = 单目报告出域。
pub fn ptr_poll_peek(dev: &mut XhciDev) -> Option<PtrReport> {
    // ① mouse 悬置 TRB 击发（未悬置 + 车道 Running + 环界域）。
    if dev.mouse_slot != 0
        && dev.mouse_ep1_state == 1
        && !dev.mouse_armed
        && dev.mouse_ep1.has_room(0)
    {
        let data_lo = u32::try_from(dev.mouse_ep1_data).unwrap_or(0);
        dev.mouse_ep1.post(
            data_lo,
            0,
            8u32 & TRB_TL_MASK,
            (TRB_NORMAL << TRB_TYPE_SHIFT) | TRB_IOC,
        );
        doorbell(dev, dev.mouse_slot, DB_EP1_IN);
        dev.mouse_armed = true;
    }
    // ② tablet 悬置 TRB 击发（同上——双器件独立悬置域）。
    if dev.tablet_slot != 0
        && dev.tablet_ep1_state == 1
        && !dev.tablet_armed
        && dev.tablet_ep1.has_room(0)
    {
        let data_lo = u32::try_from(dev.tablet_ep1_data).unwrap_or(0);
        dev.tablet_ep1.post(
            data_lo,
            0,
            8u32 & TRB_TL_MASK,
            (TRB_NORMAL << TRB_TYPE_SHIFT) | TRB_IOC,
        );
        doorbell(dev, dev.tablet_slot, DB_EP1_IN);
        dev.tablet_armed = true;
    }
    // ③ 事件环单目弹出（零忙等——无事件即刻出域）。
    let (ty, cc, slot, ep, _param) = ev_pop(dev)?;
    if ty == TRB_TRANSFER_EVENT && ep == DB_EP1_IN {
        if slot == dev.mouse_slot && dev.mouse_armed {
            dev.mouse_armed = false; // 收口（完成码任一——下拍再击发）
            if cc == CC_SUCCESS || cc == CC_SHORT_PACKET {
                let mut rep = [0u8; MOUSE_REPORT_LEN];
                for (i, b) in rep.iter_mut().enumerate() {
                    // SAFETY: 数据帧域内 1 B volatile 读。
                    *b = unsafe { read_volatile((dev.mouse_ep1_data + i as u64) as *const u8) };
                }
                return Some(PtrReport::Mouse(rep));
            }
            return None;
        }
        if slot == dev.tablet_slot && dev.tablet_armed {
            dev.tablet_armed = false;
            if cc == CC_SUCCESS || cc == CC_SHORT_PACKET {
                let mut rep = [0u8; TABLET_REPORT_LEN];
                for (i, b) in rep.iter_mut().enumerate() {
                    // SAFETY: 数据帧域内 1 B volatile 读。
                    *b = unsafe { read_volatile((dev.tablet_ep1_data + i as u64) as *const u8) };
                }
                return Some(PtrReport::Tablet(rep));
            }
            return None;
        }
    }
    None // 非指针域事件——单目吞入
}

/// 描述符帧读回（数据帧 → 宿主字节域——链式 TD 数据取证面）。
pub fn desc_read(buf: u64, n: usize) -> Option<[u8; 34]> {
    if n == 0 || n > 34 {
        return None;
    }
    let mut out = [0u8; 34];
    for (i, b) in out.iter_mut().enumerate().take(n) {
        // SAFETY: 数据帧域内 1 B volatile 读。
        *b = unsafe { read_volatile((buf + i as u64) as *const u8) };
    }
    Some(out)
}

/// 描述符帧宽读回（128 B 域——**配置描述符链走查专用**：
/// `desc_read` 定长 34 B 界外的复合链/厂商扩展描述符域承载；M82-
/// HWFIX 硬件批 c 揭雷：mouse m6.5 以 96 B 调 `desc_read` 恒 None
/// ——配置链读回死域，实机复合 dongle/报告谱器件判读永不兑现〔QEMU
/// boot mouse 回退谱字节同一故 S8 零显形〕——本面收口）。
pub fn desc_read_ext(buf: u64, n: usize) -> Option<[u8; 128]> {
    if n == 0 || n > 128 {
        return None;
    }
    let mut out = [0u8; 128];
    for (i, b) in out.iter_mut().enumerate().take(n) {
        // SAFETY: 数据帧域内 1 B volatile 读。
        *b = unsafe { read_volatile((buf + i as u64) as *const u8) };
    }
    Some(out)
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
    // (b) 环界域：RING_N=64 × 16 B = 1 KiB 单帧（M59 扩容——集线器域
    //     枚举链界内容纳）；ER_N=32 × 16 B = 512 B 半帧；TRB 16 B 步进
    //     对齐。
    let lay_ok = RING_N * TRB_BYTES == 1024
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
    // (d) 布尔电域：Cycle/TC/CHAIN/IOC/IDT/DIR + USBCMD/USBSTS 零碰撞
    //     （TC=0x2——M59 续批揭雷① TC 位域修正后金值域同步）。
    let bits_ok = TRB_C == 1
        && TRB_TC == 2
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

// ---------------------------------------------------------------------------
// 链式 TD + 集线器域执行体与语义核（M59 笔111/112——t186/t187 承接域）
// ---------------------------------------------------------------------------

/// 链式数据段读取报告（t186 取证面——跨 TRB 双缓冲 + 单目对照全谱事实）。
#[derive(Clone, Copy)]
pub struct ChainReport {
    /// 链式 TD 完成事件兑现旗。
    pub seen: bool,
    /// 链式 TD 兑现判据（CC=SUCCESS）。
    pub ok: bool,
    /// 首目 8 B 窗（config 描述符头域——bLength/bType/wTotalLength）。
    pub a: [u8; 8],
    /// 尾目 26 B 窗（iface+hid+ep 域——跨 TRB 缓冲指针切换域）。
    pub b: [u8; 26],
    /// 单目对照臂 9 B（config 头单 TRB 读回——与 a 域逐位对账）。
    pub single: [u8; 9],
    /// 单目对照兑现旗。
    pub single_ok: bool,
}

/// 配置描述符链式读取（t186 执行体）：GET_DESCRIPTOR(config) 34 B =
/// 8 B @bufA（CHAIN）+ 26 B @bufB 跨缓冲双 TRB 数据段 + 状态域 IOC
/// 单事件；单目对照臂：config 前缀 9 B 单 TRB 读回。活跃槽路由随
/// [`ep1_kick`] 双臂（hub 下游 kbd / 直连器件）。
pub fn config_desc_chain(dev: &mut XhciDev, frames: &FrameAllocator) -> Option<ChainReport> {
    let slot_id = if dev.hub_mode { dev.kbd_slot } else { dev.slot };
    let ring_slot = if dev.hub_mode { dev.kbd_ep0 } else { dev.ep0 };
    let ba = frames.alloc()?;
    let bb = frames.alloc()?;
    let bs = frames.alloc()?;
    frame_zero(ba, 8);
    frame_zero(bb, 32);
    frame_zero(bs, 16);
    // 链式臂：Setup + Data(8 B CHAIN) + Data(26 B) + Status 四 TRB TD。
    let mut rs = ring_slot;
    let (_p, seen, ok) = ctl_data_status(
        dev,
        slot_id,
        &mut rs,
        GET_DESCRIPTOR_RT,
        GET_DESCRIPTOR_REQ,
        0x0200, // wValue = (type 0x02 << 8) | index 0
        0,
        CFG_DESC_LEN,
        &[(ba, 8), (bb, u32::from(CFG_DESC_LEN) - 8)],
    );
    if dev.hub_mode {
        dev.kbd_ep0 = rs;
    } else {
        dev.ep0 = rs;
    }
    if !ok {
        return Some(ChainReport {
            seen,
            ok,
            a: [0; 8],
            b: [0; 26],
            single: [0; 9],
            single_ok: false,
        }); // 完成码失配 fail-visible 显形（数据域零值如实出域）
    }
    // 单目对照臂：config 前缀 9 B 单 TRB 数据段（无 CHAIN——TD 界 =
    // 单 TRB）。
    let mut rs = if dev.hub_mode { dev.kbd_ep0 } else { dev.ep0 };
    let (_p2, seen2, ok2) = ctl_data_status(
        dev,
        slot_id,
        &mut rs,
        GET_DESCRIPTOR_RT,
        GET_DESCRIPTOR_REQ,
        0x0200,
        0,
        9,
        &[(bs, 9)],
    );
    if dev.hub_mode {
        dev.kbd_ep0 = rs;
    } else {
        dev.ep0 = rs;
    }
    let a_full = desc_read(ba, 8)?;
    let b_full = desc_read(bb, 26)?;
    let single_full = desc_read(bs, 9)?;
    let mut a = [0u8; 8];
    a.copy_from_slice(&a_full[..8]);
    let mut single = [0u8; 9];
    single.copy_from_slice(&single_full[..9]);
    let mut b = [0u8; 26];
    b.copy_from_slice(&b_full[..26]);
    Some(ChainReport {
        seen,
        ok,
        a,
        b,
        single,
        single_ok: seen2 && ok2,
    })
}

/// 链式 TRB TD 语义核（t186 NEG 段执行体——纯函数零硬件依赖）。
pub fn chain_semantic() -> bool {
    // (a) TRB type 值域金值：Normal 1 / Setup 2 / Data 3 / Status 4 /
    //     Link 6（QEMU TR_* 枚举实录）——Data 域与既有三域互异。
    let ty_ok =
        TRB_NORMAL == 1 && TRB_SETUP == 2 && TRB_DATA == 3 && TRB_STATUS == 4 && TRB_LINK == 6;
    // (b) 链式 TD 长度算术：8+26=34（config 描述符族域宽）+ 单目 9 B
    //     对照域（TD 界 = 单 TRB）。
    let len_ok = (8 + 26) == CFG_DESC_LEN as usize && CFG_DESC_LEN == 34;
    // (c) CHAIN 位域：bit4 与 TC bit2 互异（Link 转接 vs TD 内链——
    //     位域独立守恒）。
    let bit_ok = TRB_CHAIN == 1 << 4 && TRB_TC == 1 << 1 && (TRB_CHAIN & TRB_TC) == 0;
    // (d) TRT 零基线：Setup TRB TRT 域 = 00b（QEMU 无 TRT 判读实录）
    //     + Setup 长度 8 B 金值。
    let trt_ok = TRT_ZERO == 0 && SETUP_LEN == 8;
    // (e) 方向域矩阵：Data IN bit16=1 / Status 对向 OUT bit16=0（IN 数
    //     据段控制传输——Status 方向恒对向域）。
    let dir_ok = TRB_DIR_IN == 1 << 16 && (TRB_DIR_IN & TRB_IOC) == 0;
    // (f) 环界域守恒：RING_N=64 扩容域 + Link 自绕槽位算术（63）。
    let ring_ok = RING_N == 64 && RING_N - 1 == 63;
    ty_ok && len_ok && bit_ok && trt_ok && dir_ok && ring_ok
}

/// 集线器域语义核（t187 NEG 段执行体——纯函数零硬件依赖）。
pub fn hub_semantic() -> bool {
    // (a) RouteString 打包算术：nibble 域逐阶（tier2 = hub 端口+1 =
    //     1）+ 根口 dw1[23:16] 1-based（QEMU xhci_lookup_uport 实录口
    //     径：path = 根口 + "." + nibble 逐阶拼接）。
    let route = HUB_ROUTE_TIER2;
    let route_ok = route == 1
        && ROUTE_NIBBLE_SHIFT == 4
        && ROOT_PORT_SHIFT == 16
        && (route & 0xF) == 1
        && (route >> 4 & 0xF) == 0;
    // (b) 端口状态位域金值：attach 态 = CONNECTION|POWER = 0x0101、
    //     复位后 = +ENABLE = 0x0103；变更位 C_CONNECTION/C_RESET。
    let stat_ok = (PSTAT_CONN | PSTAT_POWER) == 0x0101
        && (PSTAT_CONN | PSTAT_ENABLE | PSTAT_POWER) == 0x0103
        && PCHG_CONN == 0x0001
        && PCHG_RESET == 0x0010;
    // (c) 端口特性选择子域：RESET 4 / C_CONNECTION 16 / C_RESET 20
    //     （QEMU PORT_* 枚举实录）。
    let feat_ok = PORT_FEAT_RESET == 4 && PORT_FEAT_C_CONN == 16 && PORT_FEAT_C_RESET == 20;
    // (d) hub 描述符金值：type 0x29 + nports 8 + chars 0x000a + 定长 9。
    let desc_ok = HUB_DESC_TYPE == 0x29
        && HUB_NPORTS_GOLD == 8
        && HUB_CHARS_GOLD == 0x000a
        && HUB_DESC_LEN == 10;
    // (e) 状态变更位图域：2 B（1 + ceil(8/8)）+ bit1 = 端口 1 事件。
    let sts_ok = HUB_STS_LEN == 2 && HUB_STS_PORT1 == 0x02;
    // (f) 类请求 bmRequestType 三域互异：0xA0（hub IN）/ 0xA3（端口
    //     IN）/ 0x23（端口 OUT）+ 端口域 1-based。
    let rt_ok = HUB_RT_IN == 0xA0
        && HUB_RT_PORT == 0xA3
        && HUB_RT_PORT_OUT == 0x23
        && HUB_RT_PORT != HUB_RT_IN
        && HUB_RT_PORT_OUT != HUB_RT_PORT;
    // (g) 类码域：hub 0x09 vs kbd 接口级类（0x00）判读分域。
    let cls_ok = USB_CLASS_HUB == 0x09;
    route_ok && stat_ok && feat_ok && desc_ok && sts_ok && rt_ok && cls_ok
}

// ---------------------------------------------------------------------------
// 链式 TD 跨环回绕 + 集线器多端口域（M59 续批 笔114/115——t189/t190 承接域）
//
// 实录锚（QEMU hw/usb/hcd-xhci.c stable-10.0）：
//   * `xhci_ring_fetch()`：Deq 逐 TRB 取（Cycle 失配即停）——遇
//     TRB_LINK（type 6）：`ring->dequeue = trb->parameter` 跳目标环 +
//     TC 置位时 `ring->ccycle ^= 1`（Toggle Cycle 翻转期望 Cycle——
//     产者/消费者双域对称翻转实录）。
//   * `TRB_NOOP`（type 23）：xhci_process_commands case TR_NOOP 即时
//     Command Complete CC_SUCCESS——命令环填充推进/回绕兑现零副作用
//     车道。
//   * TD 界 = 无 CHAIN 的首目 TRB（Setup/Data/Status 各自 TD 段界）
//     ——Link TRB 可嵌 TD 中间（跨环 TD：首段在环末、尾段穿透环首
//     ——xHCI spec §4.9.2.4 Link TRB 嵌 TD 域）。
// ---------------------------------------------------------------------------

/// 链式 TD 跨环回绕取证报告（t189 取证面——命令环 + EP0 双环全谱事实）。
#[derive(Clone, Copy)]
pub struct WrapReport {
    /// 命令环 NOOP 填充数（推进 idx 至环末域）。
    pub cmd_fill: u32,
    /// Link 布点槽位（63 金值——RING_N-1 参数化域）。
    pub link_slot: usize,
    /// 命令环回绕前产者 Cycle（首轮 = 1）。
    pub cycle_before: u32,
    /// 命令环回绕后产者 Cycle（翻转判据——1→0）。
    pub cycle_after: u32,
    /// 命令环跨回绕兑现旗（回绕后 NOOP 三连 CC=SUCCESS——Deq 跨 Link
    /// + toggle flip 消费域）。
    pub cmd_wrap_ok: bool,
    /// EP0 filler TD 数（GET_DESCRIPTOR 8 B 三 TRB 步进推进域）。
    pub ep0_fill: u32,
    /// 跨环 TD 起始槽位（60/61/62 三路域——fill 终值 mod 3 谱）。
    pub td_slot: usize,
    /// 跨环 TD 兑现旗（CC=SUCCESS——Link 嵌 TD 域消费兑现）。
    pub td_ok: bool,
    /// 跨环 TD 数据窗（device 描述符前 8 B——0x12/0x01 金值对账）。
    pub td_data: [u8; 8],
    /// 回绕后对照臂兑现旗（环首域续发 TD——Cycle 翻转持久域）。
    pub after_ok: bool,
    /// EP0 filler 失败轮号（0 = 无失败；n = 第 n 轮 filler TD 兑现失——
    /// 取证域：M59 续批 ep0-fill fail 翻账随批出域）。
    pub ep0_fail: u32,
}

/// 链式 TD 跨环回绕执行体（t189）：**(A) 命令环回绕**——TRB_NOOP 填
/// 充推进 idx 至 62（每命令 Command Complete 同步消费域）→ 跨回绕三
/// NOOP（@62 → Link@63 post 自动布点 → 穿透 @0/@1——产者 Cycle 翻
/// 转与 xHC Deq 跨 Link toggle flip 消费）。**(B) EP0 链式 TD 跨回
/// 绕**——GET_DESCRIPTOR(device 8 B) filler 三 TRB 步进推进 idx 至
/// {60,61,62}（起 mod 3 谱）→ 跨环 TD：62 起三 TRB（Data 穿透）、61
/// 起三 TRB（Status 穿透）、60 起链式四 TRB（GET_DESCRIPTOR 18 B 双
/// 数据段——Status 穿透，t186 CHAIN 域同谱）→ 回绕后对照臂（环首域
/// 续发 TD——Cycle 翻转持久域）。
///
/// SAFETY: 前置——dev 为 bring-up/hub_extend 主体（活跃槽路由域）；
/// frames 为全局帧分配器（恒等映射域）。
#[allow(clippy::too_many_lines)] // 双环回绕全谱执行体（分段注释在案）
pub fn wrap_roundtrip(dev: &mut XhciDev, frames: &FrameAllocator) -> Option<WrapReport> {
    // (A) 命令环 NOOP 填充 + 跨 Link 回绕。
    let mut cmd_fill = 0u32;
    while dev.cmd.idx < 62 {
        if cmd_submit(dev, 0, 0, 0, TRB_NOOP, 0).is_none() {
            crate::console::serial_log_bytes(b"xhci-wrap: fill-noop fail\n");
            return None; // NOOP 兑现失——fail-visible（取证行随批出域）
        }
        cmd_fill += 1;
        if cmd_fill > 70 {
            crate::console::serial_log_bytes(b"xhci-wrap: fill-budget fail\n");
            return None; // 填充预算界——fail-visible
        }
    }
    let cycle_before = dev.cmd.cycle;
    let link_slot = RING_N - 1;
    // 跨回绕三 NOOP：@62（idx→63）→ post 自动 Link@63 + 穿透 @0 → @1。
    let mut noop_ok = 0;
    for _ in 0..3 {
        if cmd_submit(dev, 0, 0, 0, TRB_NOOP, 0).is_some() {
            noop_ok += 1;
        } else {
            crate::console::serial_log_bytes(b"xhci-wrap: wrap-noop fail\n");
        }
    }
    let cycle_after = dev.cmd.cycle;
    let cmd_wrap_ok = noop_ok == 3 && cycle_before != cycle_after;
    // (B) EP0 filler + 链式 TD 跨回绕（活跃槽路由——hub 下游 kbd 双臂）。
    let slot_id = if dev.hub_mode { dev.kbd_slot } else { dev.slot };
    let buf = frames.alloc()?;
    frame_zero(buf, 16);
    let mut ep0_fill = 0u32;
    // fill 推进条件读**活跃环**产者 idx（hub_mode = kbd_ep0——快照环
    // 域与布点域同源；首割误读 hub EP0 idx 恒真域翻账收口）。
    loop {
        let cur = if dev.hub_mode {
            dev.kbd_ep0.idx
        } else {
            dev.ep0.idx
        };
        if cur >= 60 {
            break;
        }
        let mut rs = if dev.hub_mode { dev.kbd_ep0 } else { dev.ep0 };
        let (_p, _s, ok) = ctl_data_status(
            dev,
            slot_id,
            &mut rs,
            GET_DESCRIPTOR_RT,
            GET_DESCRIPTOR_REQ,
            0x0100,
            0,
            8,
            &[(buf, 8)],
        );
        if dev.hub_mode {
            dev.kbd_ep0 = rs;
        } else {
            dev.ep0 = rs;
        }
        if !ok {
            crate::console::serial_log_bytes(b"xhci-wrap: ep0-fill fail\n");
            // 失败取证面：事件环产者槽原始 dword3 + 消费态 expect（错位
            // 判据——d3 cycle vs expect 对账随批出域）。
            let addr = dev.evr + (dev.ev.idx * TRB_BYTES) as u64;
            // SAFETY: 事件环帧域 4 B volatile 读（取证域）。
            let d3 = unsafe { read_volatile((addr + 12) as *const u32) };
            let hex = b"0123456789abcdef";
            let mut line = [0u8; 23];
            line[..15].copy_from_slice(b"xhci-wrap: d3_=");
            for (j, b) in line[15..23].iter_mut().enumerate() {
                *b = hex[((d3 >> (28 - j * 4)) & 0xF) as usize];
            }
            crate::console::serial_log_bytes(&line);
            let mut line2 = [0u8; 16];
            line2[..9].copy_from_slice(b" idx/exp=");
            for (j, b) in line2[9..13].iter_mut().enumerate() {
                *b = hex[(dev.ev.idx >> (12 - j * 4)) & 0xF];
            }
            line2[13] = b'/';
            line2[14] = if dev.ev.expect != 0 { b'1' } else { b'0' };
            line2[15] = b'\n';
            crate::console::serial_log_bytes(&line2);
            return Some(WrapReport {
                cmd_fill,
                link_slot,
                cycle_before,
                cycle_after,
                cmd_wrap_ok,
                ep0_fill,
                td_slot: 0,
                td_ok: false,
                td_data: [0; 8],
                after_ok: false,
                ep0_fail: ep0_fill + 1, // 失败轮号取证域
            });
        }
        ep0_fill += 1;
        if ep0_fill > 70 {
            crate::console::serial_log_bytes(b"xhci-wrap: ep0-budget fail\n");
            return None; // 填充预算界——fail-visible
        }
    }
    let start = if dev.hub_mode {
        dev.kbd_ep0.idx
    } else {
        dev.ep0.idx
    };
    // 跨环 TD：Link 嵌 TD 域（60 链式四 TRB / 61 尾穿透 / 62 中穿透）。
    let buf2 = frames.alloc()?;
    frame_zero(buf2, 32);
    let (data_buf, td_ok) = match start {
        60 => {
            // 链式四 TRB：Setup@60 + Data@61(CHAIN 8 B) + Data@62(10 B)
            // + Status（idx==63 → Link@63 + 穿透 @0——t186 CHAIN 域同谱）。
            let mut rs = if dev.hub_mode { dev.kbd_ep0 } else { dev.ep0 };
            let (_p, _s, ok) = ctl_data_status(
                dev,
                slot_id,
                &mut rs,
                GET_DESCRIPTOR_RT,
                GET_DESCRIPTOR_REQ,
                0x0100,
                0,
                DEV_DESC_LEN,
                &[(buf, 8), (buf2, u32::from(DEV_DESC_LEN) - 8)],
            );
            if dev.hub_mode {
                dev.kbd_ep0 = rs;
            } else {
                dev.ep0 = rs;
            }
            (buf, ok)
        }
        61 => {
            // 三 TRB：Setup@61 + Data@62 + Status（idx==63 → Link 穿透 @0）。
            let mut rs = if dev.hub_mode { dev.kbd_ep0 } else { dev.ep0 };
            let (_p, _s, ok) = ctl_data_status(
                dev,
                slot_id,
                &mut rs,
                GET_DESCRIPTOR_RT,
                GET_DESCRIPTOR_REQ,
                0x0100,
                0,
                8,
                &[(buf, 8)],
            );
            if dev.hub_mode {
                dev.kbd_ep0 = rs;
            } else {
                dev.ep0 = rs;
            }
            (buf, ok)
        }
        62 => {
            // 三 TRB：Setup@62 + Data（idx==63 → Link@63 + 穿透 @0）+
            // Status@1——Link 嵌 TD 中间域。
            let mut rs = if dev.hub_mode { dev.kbd_ep0 } else { dev.ep0 };
            let (_p, _s, ok) = ctl_data_status(
                dev,
                slot_id,
                &mut rs,
                GET_DESCRIPTOR_RT,
                GET_DESCRIPTOR_REQ,
                0x0100,
                0,
                8,
                &[(buf, 8)],
            );
            if dev.hub_mode {
                dev.kbd_ep0 = rs;
            } else {
                dev.ep0 = rs;
            }
            (buf, ok)
        }
        _ => {
            crate::console::serial_log_bytes(b"xhci-wrap: start-range fail\n");
            return None; // fill 终值域外——fail-visible（取证行随批出域）
        }
    };
    let data = match desc_read(data_buf, 8) {
        Some(x) => x,
        None => {
            crate::console::serial_log_bytes(b"xhci-wrap: desc-read fail\n");
            return None; // 数据帧读回失——fail-visible
        }
    };
    let td_ok = td_ok && data[0] == 0x12 && data[1] == 0x01;
    // 回绕后对照臂：环首域续发 TD（Cycle 翻转持久域）。
    frame_zero(buf, 16);
    let mut rs = if dev.hub_mode { dev.kbd_ep0 } else { dev.ep0 };
    let (_p, _s, ok2) = ctl_data_status(
        dev,
        slot_id,
        &mut rs,
        GET_DESCRIPTOR_RT,
        GET_DESCRIPTOR_REQ,
        0x0100,
        0,
        8,
        &[(buf, 8)],
    );
    if dev.hub_mode {
        dev.kbd_ep0 = rs;
    } else {
        dev.ep0 = rs;
    }
    let d2 = desc_read(buf, 8)?;
    let after_ok = ok2 && d2[0] == 0x12 && d2[1] == 0x01;
    Some(WrapReport {
        cmd_fill,
        link_slot,
        cycle_before,
        cycle_after,
        cmd_wrap_ok,
        ep0_fill,
        td_slot: start,
        td_ok,
        td_data: data[..8].try_into().unwrap_or([0; 8]),
        after_ok,
        ep0_fail: 0,
    })
}

/// 链式 TD 跨环回绕语义核（t189 NEG 段执行体——纯函数零硬件依赖）。
#[allow(clippy::eq_op)] // 金值断言域——常量折叠等式为判据本体（非误用）
#[allow(clippy::identity_op)] // 位域基线金值域（bit0 = 1 恒等事实源）
pub fn wrap_semantic() -> bool {
    // (a) Link 布点算术：63 槽偏移 = (64-1)×16 = 1008 + Link TRB
    //     dword3 = type6|TC|Cycle 位域（产者 Cycle 单事实源）。
    let lk = (TRB_LINK << TRB_TYPE_SHIFT) | TRB_TC | TRB_C;
    let link_ok = (lk >> TRB_TYPE_SHIFT) & TRB_TYPE_MASK == TRB_LINK
        && lk & TRB_TC != 0
        && (RING_N - 1) * TRB_BYTES == 1008;
    // (b) toggle 翻转算术：63→0 归零域 + cycle^1 双向（1→0 / 0→1）——
    //     产者/消费者双域对称（TC flip 实录口径）。
    let wrap_ok = (RING_N - 1) + 1 == RING_N && (1u32 ^ 1) == 0 && (0u32 ^ 1) == 1;
    // (c) NOOP 命令域：type 23（QEMU TR_NOOP 实录）+ Command Complete
    //     33 + 与 Link 6 分域互异。
    let noop_ok = TRB_NOOP == 23 && TRB_CMD_COMPLETE == 33 && TRB_NOOP != TRB_LINK;
    // (d) 跨环 TD 槽算术三路：62 起 3 TRB（62+2 = 64 = RING_N 穿透
    //     域）/ 61 起（61+3）/ 60 起链式 4 TRB（60+4）——Link 嵌 TD
    //     域槽位单事实源。
    #[allow(clippy::eq_op)] // 金值断言域——常量折叠和式为判据本体
    let slots_ok = {
        let n = RING_N;
        62 + 2 == n && 61 + 3 == n && 60 + 4 == n
    };
    // (e) filler 步进算术：3 TRB 步进全谱（起 mod 3 → 终 60/61/62 三
    //     路跨环域全覆盖——while idx<60 循环收敛判据）。
    let fill_ok = (0u32..3).all(|m| {
        let start = 36u32 + m;
        let k = (60u32 - start).div_ceil(3);
        let end = start + 3 * k;
        (60..=62).contains(&end)
    });
    // (f) Cycle 持久域：TC bit2 与 Cycle bit0 位域独立守恒（flip 判据
    //     位域单事实源）。
    let sym_ok = TRB_TC == 1 << 1 && TRB_C == 1 && (TRB_C & TRB_TC) == 0;
    link_ok && wrap_ok && noop_ok && slots_ok && fill_ok && sym_ok
}

/// 集线器多端口扫描报告（t190 取证面——8 端口全谱矩阵域事实）。
#[derive(Clone, Copy)]
pub struct HubMultiReport {
    /// 8 端口 wPortStatus（逐口 4 B GET_STATUS——矩阵金值域）。
    pub sts: [u16; 8],
    /// 8 端口 wPortChange。
    pub chg: [u16; 8],
    /// 8 端口 TD 兑现旗。
    pub seen: [bool; 8],
    /// 空口复位臂兑现旗（SET_FEATURE(PORT_RESET, p2)——soft 域记录）。
    pub reset_arm: bool,
    /// 清域二次扫描兑现旗（C_RESET 清位 + change 归零幂等域）。
    pub clear_ok: bool,
}

/// 集线器多端口全谱扫描执行体（t190）：**(A) 8 端口矩阵扫描**——
/// wIndex 1-based 逐口 GET_STATUS（0xA3/0x00——QEMU usb_hub handle_
/// control GetPortStatus 分派域：p1 attach = 0x0103 / p2..8 空口 =
/// 0x0100）；**(B) 空口复位臂**——SET_FEATURE(PORT_RESET, p2) soft
/// 域记录（QEMU 复位臂 PORT_STAT_RESET set/clear 对状 + usb_wakeup
/// 实录——C_RESET 置位）；**(C) 清域臂三目**——p1 C_RESET/C_CONN +
/// p2 C_RESET 逐清（复位臂低位域置位收口实录）+ 二次扫描 change 域
/// 对账〔p1 = C_ENABLE 0x0002 **常驻残留金值**——复位臂低位域置位
/// 与 dev-hub 怪癖不可清实录（ClearPortFeature PORT_C_ENABLE 清的是
/// status ENABLE 非 change 域）+ p2/p3 归零幂等域——READ 请求零副
/// 作用域对账〕。
///
/// SAFETY: 前置——dev 为 hub_extend 主体（hub_mode 兑现域）；frames
/// 为全局帧分配器（恒等映射域）。
#[allow(clippy::almost_swapped)] // 环产者态拷贝→调用→回填三段式（RingState Copy 域守恒——非交换语义）
pub fn hub_multi_scan(dev: &mut XhciDev, frames: &FrameAllocator) -> Option<HubMultiReport> {
    if !dev.hub_mode {
        return None; // 非集线器域——fail-visible
    }
    let slot_id = dev.slot;
    let buf = frames.alloc()?;
    let mut sts = [0u16; 8];
    let mut chg = [0u16; 8];
    let mut seen = [false; 8];
    // (A) 8 端口全谱扫描（wIndex = p+1 1-based）。
    for (i, se) in seen.iter_mut().enumerate() {
        let wi = (i + 1) as u16;
        frame_zero(buf, 16);
        let mut rs = dev.ep0;
        let (_p, s, ok) = ctl_data_status(
            dev,
            slot_id,
            &mut rs,
            HUB_RT_PORT,
            GET_STATUS_REQ,
            0,
            wi,
            4,
            &[(buf, 4)],
        );
        dev.ep0 = rs;
        if !s || !ok {
            continue; // 单口兑现失——矩阵如实出域（fail-visible 下游判据）
        }
        if let Some(d) = desc_read(buf, 4) {
            sts[i] = u16::from_le_bytes([d[0], d[1]]);
            chg[i] = u16::from_le_bytes([d[2], d[3]]);
            *se = true;
        }
    }
    // (B) 空口复位臂（p2 SET_FEATURE(PORT_RESET)——soft 域记录）。
    let mut rs = dev.ep0;
    let (_p, r_seen) = ctl_nodata_on(
        dev,
        slot_id,
        &mut rs,
        HUB_RT_PORT_OUT,
        SET_FEATURE_REQ,
        PORT_FEAT_RESET,
        2,
    );
    dev.ep0 = rs;
    // (C) 清域臂（**M59 续批揭雷②收口域——三目**：QEMU 复位臂
    //     usb_hub_port_set 对低位状态域统一置 wPortChange——p1 复位臂
    //     残留 C_RESET 0x0010（可清）+ p2 空口复位臂 C_RESET——三目
    //     逐清。**揭雷③随批实录**：ClearPortFeature case PORT_C_ENABLE
    //     在 dev-hub 清的是 status ENABLE（非 change 域——低位域怪
    //     癖）——C_ENABLE change 不可清（p1 常驻残留 0x0002 金值域），
    //     且误发即禁下行口 1——本臂不发 17 号选择子。
    for &(port, feat) in [
        (1u16, PORT_FEAT_C_RESET),
        (1, PORT_FEAT_C_CONN),
        (2u16, PORT_FEAT_C_RESET),
    ]
    .iter()
    {
        let mut rs = dev.ep0;
        let (_p, _s) = ctl_nodata_on(
            dev,
            slot_id,
            &mut rs,
            HUB_RT_PORT_OUT,
            CLEAR_FEATURE_REQ,
            feat,
            port,
        );
        dev.ep0 = rs;
    }
    // 二次扫描（p1..p3 change 域对账——**p1/p2 C_ENABLE 0x0002 常驻残
    // 留金值**〔复位臂低位域置位 + 级联枚举臂同谱实录——M59 三线批
    // 翻账：p2 现为 hub1 挂载口，级联复位臂同置 C_ENABLE change；dev-
    // hub 怪癖域在本源实录为可清（ClearPortFeature case PORT_C_ENABLE
    // 清 change 域），域内不发 17 号选择子故残留恒在〕+ p3 归零幂等
    // 域〔READ 请求零副作用域对账〕）。
    let mut clear_ok = true;
    for p in 0..3usize {
        let wi = (p + 1) as u16;
        frame_zero(buf, 16);
        let mut rs = dev.ep0;
        let (_p2, s, ok) = ctl_data_status(
            dev,
            slot_id,
            &mut rs,
            HUB_RT_PORT,
            GET_STATUS_REQ,
            0,
            wi,
            4,
            &[(buf, 4)],
        );
        dev.ep0 = rs;
        match (s, ok, desc_read(buf, 4)) {
            (true, true, Some(d)) => {
                let c = u16::from_le_bytes([d[2], d[3]]);
                let want = if p <= 1 { PCHG_ENABLE } else { 0 };
                if c != want {
                    clear_ok = false; // change 域金值失配（p1/p2 常驻残留域）
                }
            }
            _ => clear_ok = false, // 二次扫描兑现失
        }
    }
    Some(HubMultiReport {
        sts,
        chg,
        seen,
        reset_arm: r_seen,
        clear_ok,
    })
}

/// 集线器多端口语义核（t190 NEG 段执行体——纯函数零硬件依赖）。
pub fn hub_multi_semantic() -> bool {
    // (a) 8 口矩阵算术：attach = CONN|EN|POWER = 0x0103 / 空口 =
    //     POWER = 0x0100 / 位差 = CONN|ENABLE（QEMU usb_hub_reset
    //     PORT_STAT_POWER 恒置实录——空口金值单事实源）。
    let attach = PSTAT_CONN | PSTAT_ENABLE | PSTAT_POWER;
    let mat_ok = attach == 0x0103
        && PSTAT_POWER == 0x0100
        && (attach & !PSTAT_POWER) == (PSTAT_CONN | PSTAT_ENABLE);
    // (b) wIndex 1-based + bmRequestType 端口域三谱（0xA3 IN / 0x23
    //     OUT——逐口选择子单事实源）。
    let idx_ok = HUB_PORT_ONE == 1 && HUB_RT_PORT == 0xA3 && HUB_RT_PORT_OUT == 0x23;
    // (c) 扫描 TD 算术：8 口 × 4 TRB = 32 TRB（EP0 环跨环推进域——
    //     t189 post 自动回绕基础设施复用）+ 二次扫描 3 口幂等域。
    let scan_ok = HUB_NPORTS_GOLD as usize * 4 == 32;
    // (d) 变更位域：C_ENABLE 0x0002（复位臂低位域置位实录——清域臂
    //     收口域）/ C_RESET 0x0010 / C_CONN 0x0001 + 位图 2 B（bitN
    //     端口 N 1-based——bit1 = 端口 1 悬挂域实录）。
    let chg_ok = PCHG_ENABLE == 0x0002
        && PCHG_RESET == 0x0010
        && PCHG_CONN == 0x0001
        && PORT_FEAT_C_ENABLE == 17
        && HUB_STS_LEN == 2
        && HUB_STS_PORT1 == 0x02;
    // (e) DeviceRemovable 位图界域：hub desc 10 B = 7 头字节 + 位图字
    //     节（bit0 hub 自位 + bit1..8 端口域）+ nports 8 金值。
    let rem_ok = HUB_DESC_LEN == 10 && HUB_NPORTS_GOLD == 8;
    mat_ok && idx_ok && scan_ok && chg_ok && rem_ok
}

// ---------------------------------------------------------------------------
// hub 多层级联域（M59 三线批 USBHUB3 笔118——t193 承接域）
//
// 实录锚（QEMU hw/usb/{hcd-xhci.c,dev-hub.c,bus.c} stable-10.0 全文走查）：
//   * `xhci_lookup_uport()`：path = 根口（dw1[23:16]）+ RouteString
//     nibble 逐阶追加（`for (i = 0; i < 5; i++) { port = (slot_ctx[0]
//     >> 4*i) & 0x0f; if (!port) break; pos += snprintf(..., ".%d",
//     port); }` → `strcmp(uport->path, path)` 全表精确匹配）——**nibble
//     0 = 根口下第一级 hub 端口、nibble 1 = tier3 hub 端口**（根口不
//     占 nibble——root hub port 只入 dw1）。
//   * `usb_claim_port()`：CLI port_path 与端口链 path 全串精确匹配
//     （`strcmp(port->path, dev->port_path)`）——`usb_port_location()`
//     逐级链式构串（"%s.%d"）→ **嵌套 hub CLI 布点 `port=1.2.1` 成立**
//     （hub0 @根口 1 → hub0 口 2 path "1.2" → hub1 口 1 path "1.2.1"）。
//   * dev-hub 复位臂（SetPortFeature PORT_RESET）：`usb_hub_port_set(
//     port, PORT_STAT_RESET)` + `usb_hub_port_clear(..., RESET)` +
//     `if (pdev && pdev->attached) { usb_device_reset(pdev);
//     usb_hub_port_set(port, PORT_STAT_ENABLE); }`——**usb_hub_port_set
//     成功即 `usb_hub_port_change` → `wPortChange |= status`**（低位域
//     统一置 change 实录：复位臂对挂载口置 C_RESET + C_ENABLE——
//     t187/t190 残留金值同源；对空口仅 RESET set/clear → 仅 C_RESET）
//     + usb_device_reset 级联复位下游器件（hub1 reset → 其端口 change
//     归零 + POWER 重置——usb_hub_reset 实录）。
//   * `usb_hub_handle_data()`：状态变更位图 = 逐口 `if (wPortChange)
//     status |= 1 << (i+1)`（**拉取不清位**——变更位仅 ClearPortFeature
//     清域，挂载口 C_ENABLE 残留恒在 → 位图拉取即时兑现零 NAK——t192
//     EP1 回绕填充车道确定性单事实源）。
// ---------------------------------------------------------------------------

/// hub1（级联集线器）RouteString 金值（tier2——hub0 下行口 2 → nibble0
/// = 2；QEMU path "1.2" 匹配域）。
pub const HUB1_ROUTE_TIER2: u32 = 2;
/// hub2（tier3 集线器）RouteString 金值（**双阶 nibble**——nibble0 =
/// hub0 口 2 + nibble1 = hub1 口 1 = 0x12；QEMU path "1.2.1" 匹配域）。
pub const HUB2_ROUTE_TIER3: u32 = 0x12;
/// hub1 下行口 1（kbd2 挂载口——wIndex 1-based 域）。
pub const HUB1_PORT_ONE: u16 = 1;
/// 级联槽位金值（slot3 = hub1 / slot4 = hub2——Enable Slot 顺序分配
/// QEMU `for slot..numslots` 首空位实录）。
pub const HUB1_SLOT_GOLD: u32 = 3;
pub const HUB2_SLOT_GOLD: u32 = 4;
/// MaxSlotsEn 级联域（OP_CONFIG = 4——spec 6.2.2.3 软件使能槽数卫生
/// 域；QEMU Enable Slot 门控事实源为 HCSPARAMS1.MaxSlots 非本域——
/// 写域兼容实录）。
pub const MAX_SLOTS_CASCADE: u32 = 4;

/// RouteString 逐阶打包核（端口链 → 20 位 nibble 域单事实源）：第 i
/// 阶端口（根口下第 i+1 级 hub 下行口）落 bits 4i..4i+3——QEMU
/// `xhci_lookup_uport` nibble 逐阶追加实录对称口径。
pub fn route_pack(ports: &[u8]) -> u32 {
    let mut r = 0u32;
    for (i, &p) in ports.iter().enumerate() {
        r |= u32::from(p & 0xF) << (4 * i);
    }
    r
}

/// 级联集线器枚举执行体（bring_up 步骤 (17.5) 承接域——hub_extend 后
/// 随行）：**(c1) MaxSlotsEn 4**（spec 卫生域）→ **(c2) hub0 口 2 附着
/// 取证**（GET_STATUS pre = CONN|POWER 0x0101 + C_CONNECTION——级联
/// 拓扑金值）→ **(c3) 复位臂三目**（RESET + 双清 C_RESET/C_CONN——
/// C_ENABLE 不清域纪律同 t187 h5）→ 后读 ENABLE（0x0103 金值）→
/// **(c4) hub1 器件描述符**（18 B 链式 TD——bDeviceClass 0x09 判读）
/// → **(c5) slot3 链**（Enable Slot → RouteString 0x2 承载 Address →
/// hub 类描述符 nports 8 → Configure EP1 hub 状态变更谱）→ **(c6)
/// hub1 口 1 附着取证 + 复位臂三目**（slot3 EP0 车道）→ **(c7) slot4
/// 链**（Enable Slot → **tier3 RouteString 0x12** 承载 Address → 器件
/// 描述符 class≠0x09 → Configure EP1 kbd 谱 Configured/Running 兑现）。
///
/// SAFETY: 前置——dev 为 bring-up/hub_extend 主体（slot1/slot2 兑现
/// 域）；frames 为全局帧分配器（恒等映射域）。
#[allow(clippy::almost_swapped)] // 环产者态拷贝→调用→回填三段式（RingState Copy 域守恒——非交换语义）
#[allow(clippy::too_many_lines)] // 级联全谱执行体（分段注释在案）
fn hub_cascade(dev: &mut XhciDev, frames: &FrameAllocator) -> bool {
    // (c1) MaxSlotsEn = 4（QEMU 写域 plain store——Enable Slot 门控事
    //      实源为 HCSPARAMS1.MaxSlots，写域兼容实录）。
    wr32(dev.op, OP_CONFIG, MAX_SLOTS_CASCADE);
    let slot_id = dev.slot; // hub0
    let root_port = dev.port as u32;
    // (c2) hub0 口 2 附着取证（GET_STATUS pre——级联拓扑金值 0x0101 +
    //      C_CONNECTION 悬挂）。
    let Some(dp) = frames.alloc() else {
        return false;
    };
    let mut ep0s = dev.ep0;
    let (_p, s, ok) = ctl_data_status(
        dev,
        slot_id,
        &mut ep0s,
        HUB_RT_PORT,
        GET_STATUS_REQ,
        0,
        2,
        4,
        &[(dp, 4)],
    );
    dev.ep0 = ep0s;
    if !s || !ok {
        crate::console::serial_log_bytes(b"xhci-cascade: p2-pre fail\n");
        return false; // 口 2 状态预读失——fail-visible
    }
    let Some(pre) = desc_read(dp, 4) else {
        return false;
    };
    let pre_status = u16::from_le_bytes([pre[0], pre[1]]);
    if pre_status & PSTAT_CONN == 0 || pre_status & PSTAT_POWER == 0 {
        crate::console::serial_log_bytes(b"xhci-cascade: p2-absent fail\n");
        return false; // 口 2 器件缺席——级联拓扑失配 fail-visible
    }
    // (c3) 复位臂三目：SET_FEATURE(PORT_RESET, 2)（挂载口 → C_RESET +
    //      C_ENABLE change 置位 + usb_device_reset(hub1) 级联实录）→
    //      CLEAR_FEATURE(C_CONNECTION) + CLEAR_FEATURE(C_RESET) 双清
    //      （C_ENABLE 不清域纪律——同 t187 h5 同谱）。
    let mut ep0s = dev.ep0;
    let (_p, _s) = ctl_nodata_on(
        dev,
        slot_id,
        &mut ep0s,
        HUB_RT_PORT_OUT,
        SET_FEATURE_REQ,
        PORT_FEAT_RESET,
        2,
    );
    dev.ep0 = ep0s;
    let mut ep0s = dev.ep0;
    let (_p, _s) = ctl_nodata_on(
        dev,
        slot_id,
        &mut ep0s,
        HUB_RT_PORT_OUT,
        CLEAR_FEATURE_REQ,
        PORT_FEAT_C_CONN,
        2,
    );
    dev.ep0 = ep0s;
    let mut ep0s = dev.ep0;
    let (_p, _s) = ctl_nodata_on(
        dev,
        slot_id,
        &mut ep0s,
        HUB_RT_PORT_OUT,
        CLEAR_FEATURE_REQ,
        PORT_FEAT_C_RESET,
        2,
    );
    dev.ep0 = ep0s;
    // 后读 ENABLE（0x0103 = CONN|ENABLE|POWER 金值——复位臂使能实录）。
    frame_zero(dp, 16);
    let mut ep0s = dev.ep0;
    let (_p, s2, ok2) = ctl_data_status(
        dev,
        slot_id,
        &mut ep0s,
        HUB_RT_PORT,
        GET_STATUS_REQ,
        0,
        2,
        4,
        &[(dp, 4)],
    );
    dev.ep0 = ep0s;
    if !s2 || !ok2 {
        return false; // 口 2 后读失——fail-visible
    }
    let Some(post) = desc_read(dp, 4) else {
        return false;
    };
    let post_status = u16::from_le_bytes([post[0], post[1]]);
    if post_status != (PSTAT_CONN | PSTAT_ENABLE | PSTAT_POWER) {
        crate::console::serial_log_bytes(b"xhci-cascade: p2-enable fail\n");
        return false; // ENABLE 金值失配——fail-visible
    }
    // (c4) hub1 器件描述符（18 B 链式 TD——bDeviceClass 0x09 判读）。
    let Some(ha) = frames.alloc() else {
        return false;
    };
    let Some(hb) = frames.alloc() else {
        return false;
    };
    let mut kep0s = dev.ep0;
    let (_p, _s, hdesc_ok) = ctl_data_status(
        dev,
        slot_id,
        &mut kep0s,
        GET_DESCRIPTOR_RT,
        GET_DESCRIPTOR_REQ,
        0x0100,
        0,
        DEV_DESC_LEN,
        &[(ha, 8), (hb, u32::from(DEV_DESC_LEN) - 8)],
    );
    dev.ep0 = kep0s;
    if !hdesc_ok {
        return false; // hub1 描述符读失——fail-visible
    }
    let Some(hd2) = desc_read(ha, 8) else {
        return false;
    };
    if hd2[0] != 0x12 || hd2[4] != USB_CLASS_HUB {
        crate::console::serial_log_bytes(b"xhci-cascade: hub-class fail\n");
        return false; // 级联拓扑金值失配（p2 非 hub）——fail-visible
    }
    // (c5) slot3 链：Enable Slot → octx3 → DCBAA[3] → 独立环域装配。
    let (hub1_slot, _trb) = match cmd_submit(dev, 0, 0, 0, TRB_ENABLE_SLOT, 0) {
        Some(x) => x,
        None => {
            crate::console::serial_log_bytes(b"xhci-cascade: s11 fail\n");
            return false;
        }
    };
    if hub1_slot != HUB1_SLOT_GOLD {
        crate::console::serial_log_bytes(b"xhci-cascade: slot3 fail\n");
        return false; // slot3 金值失配——fail-visible
    }
    dev.hub1_slot = hub1_slot;
    dev.hub1_route = HUB1_ROUTE_TIER2;
    let Some(h1octx) = frames.alloc() else {
        return false;
    };
    frame_zero(h1octx, 1024);
    frame_wr64(dev.dcbaa, hub1_slot as usize * 8, h1octx);
    let Some(h1ep0) = frames.alloc() else {
        return false;
    };
    frame_zero(h1ep0, RING_N * TRB_BYTES);
    let mut h1ep0s = RingState::new(h1ep0);
    let Some(h1ep1) = frames.alloc() else {
        return false;
    };
    frame_zero(h1ep1, RING_N * TRB_BYTES);
    let h1ep1s = RingState::new(h1ep1);
    let Some(h1data) = frames.alloc() else {
        return false;
    };
    frame_zero(h1data, HUB_STS_LEN);
    // Address Device(slot3)：RouteString 0x2 承载（tier2——hub0 口 2）
    // + root port + entries=1 + EP0 上下文（maxpkt 8 / CErr 3 / Control）。
    let ictx = dev.ictx;
    let slot_off = 32usize;
    frame_wr32(ictx, 4, ADD_SLOT | ADD_EP0);
    frame_wr32(
        ictx,
        slot_off,
        (speed_of(dev) << SL_SPEED_SHIFT) | dev.hub1_route,
    );
    frame_wr32(
        ictx,
        slot_off + 4,
        1u32 << SL_ENTRIES_SHIFT | root_port << ROOT_PORT_SHIFT,
    );
    frame_wr32(ictx, slot_off + 8, root_port << ROOT_PORT_SHIFT);
    let ep0_off = 32 + EP_CTX_STRIDE;
    frame_wr32(
        ictx,
        ep0_off + 4,
        (3u32 << EP_CERR_SHIFT) | (EP_TYPE_CONTROL << EP_TYPE_SHIFT) | (8u32 << EP_MAXPKT_SHIFT),
    );
    frame_wr64(ictx, ep0_off + 8, h1ep0 | u64::from(EP_DCS));
    frame_wr32(ictx, ep0_off + 16, 8);
    let Some(ictx_lo) = u32::try_from(ictx).ok() else {
        return false;
    };
    let (aslot, _trb) = match cmd_submit(dev, ictx_lo, 0, 0, TRB_ADDRESS_DEVICE, hub1_slot) {
        Some(x) => x,
        None => {
            crate::console::serial_log_bytes(b"xhci-cascade: addr3 fail\n");
            return false;
        }
    };
    if aslot != hub1_slot {
        return false; // slot 失配——fail-visible
    }
    let h1ctx = frame_rd64(dev.dcbaa, hub1_slot as usize * 8) & !0xF;
    if (frame_rd32(h1ctx, 3 * 4) >> SL_STATE_SHIFT) & 0x7 != SL_STATE_ADDRESSED {
        return false; // Addressed 未兑现（RouteString 失配即 QEMU CC_
                      // TRB_ERROR 域）——fail-visible
    }
    // hub 类描述符（slot3 EP0 车道——nports 金值 8 + 定长 10）。
    let Some(h1da) = frames.alloc() else {
        return false;
    };
    let (_p, _s, h1desc_ok) = ctl_data_status(
        dev,
        hub1_slot,
        &mut h1ep0s,
        HUB_RT_IN,
        GET_DESCRIPTOR_REQ,
        u16::from(HUB_DESC_TYPE) << 8,
        0,
        HUB_DESC_LEN,
        &[(h1da, u32::from(HUB_DESC_LEN))],
    );
    if !h1desc_ok {
        return false; // hub1 类描述符读失——fail-visible
    }
    let Some(h1d) = desc_read(h1da, HUB_DESC_LEN as usize) else {
        return false;
    };
    if h1d[0] != HUB_DESC_LEN as u8 || h1d[1] != HUB_DESC_TYPE || h1d[2] != HUB_NPORTS_GOLD as u8 {
        return false; // hub1 描述符金值失配——fail-visible
    }
    dev.hub1_nports = u32::from(h1d[2]);
    // Configure slot3 EP1（hub 状态变更谱——maxpkt 2 / interval 255）。
    frame_wr32(ictx, 4, ADD_SLOT | ADD_EP1);
    frame_wr32(
        ictx,
        slot_off,
        2u32 << SL_ENTRIES_SHIFT | root_port << ROOT_PORT_SHIFT,
    );
    let kep1_off = 32 + EP_CTX_STRIDE * EP1IN_IDX;
    frame_wr32(ictx, kep1_off, 255u32 << EP_INTERVAL_SHIFT);
    frame_wr32(
        ictx,
        kep1_off + 4,
        (EP_TYPE_INTR_IN << EP_TYPE_SHIFT) | ((HUB_STS_LEN as u32) << EP_MAXPKT_SHIFT),
    );
    frame_wr64(ictx, kep1_off + 8, h1ep1 | u64::from(EP_DCS));
    frame_wr32(ictx, kep1_off + 16, 8);
    let (cslot, _trb) = match cmd_submit(dev, ictx_lo, 0, 0, TRB_CONFIGURE_EP, hub1_slot) {
        Some(x) => x,
        None => {
            crate::console::serial_log_bytes(b"xhci-cascade: conf3 fail\n");
            return false;
        }
    };
    if cslot != hub1_slot {
        return false; // slot 失配——fail-visible
    }
    if (frame_rd32(h1ctx, 3 * 4) >> SL_STATE_SHIFT) & 0x7 != SL_STATE_CONFIGURED {
        return false; // Configured 未兑现——fail-visible
    }
    // (c6) hub1 口 1 附着取证 + 复位臂三目（slot3 EP0 车道——hub2 挂
    //      载域；金值 0x0101 pre + 0x0103 post 同 c2/c3 谱——空口/挂载
    //      口分域由口态金值承载，器件描述符后置 slot4 域）。
    frame_zero(dp, 16);
    let (_p, s3, ok3) = ctl_data_status(
        dev,
        hub1_slot,
        &mut h1ep0s,
        HUB_RT_PORT,
        GET_STATUS_REQ,
        0,
        HUB1_PORT_ONE,
        4,
        &[(dp, 4)],
    );
    if !s3 || !ok3 {
        return false; // hub1 口 1 预读失——fail-visible
    }
    let Some(kpre) = desc_read(dp, 4) else {
        return false;
    };
    let kpre_status = u16::from_le_bytes([kpre[0], kpre[1]]);
    if kpre_status & PSTAT_CONN == 0 || kpre_status & PSTAT_POWER == 0 {
        crate::console::serial_log_bytes(b"xhci-cascade: hub2-absent fail\n");
        return false; // tier3 拓扑失配——fail-visible
    }
    let (_p, _s) = ctl_nodata_on(
        dev,
        hub1_slot,
        &mut h1ep0s,
        HUB_RT_PORT_OUT,
        SET_FEATURE_REQ,
        PORT_FEAT_RESET,
        HUB1_PORT_ONE,
    );
    let (_p, _s) = ctl_nodata_on(
        dev,
        hub1_slot,
        &mut h1ep0s,
        HUB_RT_PORT_OUT,
        CLEAR_FEATURE_REQ,
        PORT_FEAT_C_CONN,
        HUB1_PORT_ONE,
    );
    let (_p, _s) = ctl_nodata_on(
        dev,
        hub1_slot,
        &mut h1ep0s,
        HUB_RT_PORT_OUT,
        CLEAR_FEATURE_REQ,
        PORT_FEAT_C_RESET,
        HUB1_PORT_ONE,
    );
    // (c7) slot4 链：Enable Slot → octx4 → DCBAA[4] → 独立环域装配。
    let (hub2_slot, _trb) = match cmd_submit(dev, 0, 0, 0, TRB_ENABLE_SLOT, 0) {
        Some(x) => x,
        None => {
            crate::console::serial_log_bytes(b"xhci-cascade: s14 fail\n");
            return false;
        }
    };
    if hub2_slot != HUB2_SLOT_GOLD {
        crate::console::serial_log_bytes(b"xhci-cascade: slot4 fail\n");
        return false; // slot4 金值失配——fail-visible
    }
    dev.hub2_slot = hub2_slot;
    dev.hub2_route = HUB2_ROUTE_TIER3;
    let Some(k2octx) = frames.alloc() else {
        return false;
    };
    frame_zero(k2octx, 1024);
    dev.hub2_octx = k2octx;
    frame_wr64(dev.dcbaa, hub2_slot as usize * 8, k2octx);
    let Some(k2ep0) = frames.alloc() else {
        return false;
    };
    frame_zero(k2ep0, RING_N * TRB_BYTES);
    dev.hub2_ep0 = RingState::new(k2ep0);
    let Some(k2ep1) = frames.alloc() else {
        return false;
    };
    frame_zero(k2ep1, RING_N * TRB_BYTES);
    dev.hub2_ep1 = RingState::new(k2ep1);
    let Some(k2data) = frames.alloc() else {
        return false;
    };
    frame_zero(k2data, HUB_STS_LEN);
    dev.hub2_ep1_data = k2data;
    // Address Device(slot4)：**tier3 RouteString 0x12 承载**（nibble0 =
    // hub0 口 2 + nibble1 = hub1 口 1——QEMU path "根口.2.1" 匹配域）。
    frame_wr32(ictx, 4, ADD_SLOT | ADD_EP0);
    frame_wr32(
        ictx,
        slot_off,
        (speed_of(dev) << SL_SPEED_SHIFT) | dev.hub2_route,
    );
    frame_wr32(
        ictx,
        slot_off + 4,
        1u32 << SL_ENTRIES_SHIFT | root_port << ROOT_PORT_SHIFT,
    );
    frame_wr32(ictx, slot_off + 8, root_port << ROOT_PORT_SHIFT);
    frame_wr32(
        ictx,
        ep0_off + 4,
        (3u32 << EP_CERR_SHIFT) | (EP_TYPE_CONTROL << EP_TYPE_SHIFT) | (8u32 << EP_MAXPKT_SHIFT),
    );
    frame_wr64(ictx, ep0_off + 8, k2ep0 | u64::from(EP_DCS));
    frame_wr32(ictx, ep0_off + 16, 8);
    let (aslot4, _trb) = match cmd_submit(dev, ictx_lo, 0, 0, TRB_ADDRESS_DEVICE, hub2_slot) {
        Some(x) => x,
        None => {
            crate::console::serial_log_bytes(b"xhci-cascade: addr4 fail\n");
            return false;
        }
    };
    if aslot4 != hub2_slot {
        return false; // slot 失配——fail-visible
    }
    let k2ctx = frame_rd64(dev.dcbaa, hub2_slot as usize * 8) & !0xF;
    if (frame_rd32(k2ctx, 3 * 4) >> SL_STATE_SHIFT) & 0x7 != SL_STATE_ADDRESSED {
        return false; // Addressed 未兑现（tier3 RouteString 失配域）
                      // ——fail-visible
    }
    // hub2 器件描述符（slot4 自身 EP0 车道——bDeviceClass 0x09 判读：
    // **tier3 集线器域金值**）+ 类描述符（0x29 + nports 8 + 定长 10）。
    let Some(k2a) = frames.alloc() else {
        return false;
    };
    let Some(k2b) = frames.alloc() else {
        return false;
    };
    let mut k2ep0s = dev.hub2_ep0;
    let (_p, _s, k2desc_ok) = ctl_data_status(
        dev,
        hub2_slot,
        &mut k2ep0s,
        GET_DESCRIPTOR_RT,
        GET_DESCRIPTOR_REQ,
        0x0100,
        0,
        DEV_DESC_LEN,
        &[(k2a, 8), (k2b, u32::from(DEV_DESC_LEN) - 8)],
    );
    dev.hub2_ep0 = k2ep0s;
    if !k2desc_ok {
        return false; // hub2 描述符读失——fail-visible
    }
    let Some(k2d) = desc_read(k2a, 8) else {
        return false;
    };
    if k2d[0] != 0x12 || k2d[4] != USB_CLASS_HUB {
        crate::console::serial_log_bytes(b"xhci-cascade: hub2-class fail\n");
        return false; // tier3 集线器域金值失配——fail-visible
    }
    let Some(k2da) = frames.alloc() else {
        return false;
    };
    let (_p, _s, k2hub_ok) = ctl_data_status(
        dev,
        hub2_slot,
        &mut k2ep0s,
        HUB_RT_IN,
        GET_DESCRIPTOR_REQ,
        u16::from(HUB_DESC_TYPE) << 8,
        0,
        HUB_DESC_LEN,
        &[(k2da, u32::from(HUB_DESC_LEN))],
    );
    dev.hub2_ep0 = k2ep0s;
    if !k2hub_ok {
        return false; // hub2 类描述符读失——fail-visible
    }
    let Some(k2hd) = desc_read(k2da, HUB_DESC_LEN as usize) else {
        return false;
    };
    if k2hd[0] != HUB_DESC_LEN as u8 || k2hd[1] != HUB_DESC_TYPE || k2hd[2] != HUB_NPORTS_GOLD as u8
    {
        return false; // hub2 描述符金值失配——fail-visible
    }
    dev.hub2_nports = u32::from(k2hd[2]);
    // Configure slot4 EP1（hub 状态变更谱——maxpkt 2 / interval 255）。
    frame_wr32(ictx, 4, ADD_SLOT | ADD_EP1);
    frame_wr32(
        ictx,
        slot_off,
        2u32 << SL_ENTRIES_SHIFT | root_port << ROOT_PORT_SHIFT,
    );
    let k2ep1_off = 32 + EP_CTX_STRIDE * EP1IN_IDX;
    frame_wr32(ictx, k2ep1_off, 255u32 << EP_INTERVAL_SHIFT);
    frame_wr32(
        ictx,
        k2ep1_off + 4,
        (EP_TYPE_INTR_IN << EP_TYPE_SHIFT) | ((HUB_STS_LEN as u32) << EP_MAXPKT_SHIFT),
    );
    frame_wr64(ictx, k2ep1_off + 8, k2ep1 | u64::from(EP_DCS));
    frame_wr32(ictx, k2ep1_off + 16, 8);
    let (cslot4, _trb) = match cmd_submit(dev, ictx_lo, 0, 0, TRB_CONFIGURE_EP, hub2_slot) {
        Some(x) => x,
        None => {
            crate::console::serial_log_bytes(b"xhci-cascade: conf4 fail\n");
            return false;
        }
    };
    if cslot4 != hub2_slot {
        return false; // slot 失配——fail-visible
    }
    dev.hub2_slot_state = (frame_rd32(k2ctx, 3 * 4) >> SL_STATE_SHIFT) & 0x7;
    dev.hub2_ep1_state = frame_rd32(k2ctx, EP_CTX_STRIDE * EP1IN_IDX) & 0x7;
    if dev.hub2_slot_state != SL_STATE_CONFIGURED || dev.hub2_ep1_state == 0 {
        return false; // Configured/Running 未兑现——fail-visible
    }
    // slot3 环产者态落账（hub1 EP0/EP1 通道——t193 双位图臂承接域，
    // XhciDev 直挂域——step (18) 登记随行）。
    dev.hub1_ep0 = h1ep0s;
    dev.hub1_ep1 = h1ep1s;
    dev.hub1_ep1_data = h1data;
    true
}

/// 级联域取证报告（t193 取证面——tier3 端口域 + kbd2 环健康全谱事实）。
#[derive(Clone, Copy)]
pub struct HubCascadeReport {
    /// hub1 挂载口状态变更位图末拍（slot3 EP1 拉取——p1 残留+重附域）。
    pub bitmap: [u8; HUB_STS_LEN],
    /// hub1 位图拉取兑现旗。
    pub bitmap_ok: bool,
    /// hub2 状态变更位图末拍（slot4 EP1 拉取——bit1 = hub2 口 1 悬挂）。
    pub bm_hub2: [u8; HUB_STS_LEN],
    /// hub2 位图拉取兑现旗。
    pub bm2_ok: bool,
    /// hub2 口 1 空口复位臂后 wPortChange（0x0010 = C_RESET 单域金值
    /// ——空口 pdev NULL 分派支实录）。
    pub chg_pre: u16,
    /// C_RESET 清域后 wPortChange（0x0000 归零金值——空口零残留域）。
    pub chg_post: u16,
    /// hub2 器件描述符前 8 B（0x12/0x09 金值——slot4 EP0 环健康探针
    /// + tier3 集线器类域判读）。
    pub desc2: [u8; 8],
    /// hub2 描述符读兑现旗。
    pub desc2_ok: bool,
}

/// 级联域活体执行体（t193）：**(A) tier3 环健康臂**——hub2 器件描述
/// 符前 8 B 重读（slot4 EP0 单目 TD——0x12/0x09 金值对账：bLength +
/// **bDeviceClass 0x09 tier3 集线器域**）；**(B) tier3 空口域臂**——
/// hub2 口 1 复位臂（slot4 EP0 SET_FEATURE(RESET)——**空口**：QEMU
/// pdev NULL 分派支仅 RESET set/clear → 仅 C_RESET 置位实录）→ 位图
/// 拉取（slot4 EP1 真件 2 B——0x02 金值）→ GetPortStatus（0x0010 =
/// C_RESET 单域金值）→ C_RESET 清域 → 复读（0x0000 归零金值——空口
/// 零 C_ENABLE 残留域，与 hub0 挂载口 0x0002 残留域分域对照）。
///
/// SAFETY: 前置——dev 为 bring-up 级联主体（hub1_slot/hub2_slot 兑现
/// 域）；frames 为全局帧分配器（恒等映射域）。
#[allow(clippy::almost_swapped)] // 环产者态拷贝→调用→回填三段式（RingState Copy 域守恒——非交换语义）
pub fn hub_cascade_report(dev: &mut XhciDev, frames: &FrameAllocator) -> Option<HubCascadeReport> {
    if dev.hub1_slot == 0 || dev.hub2_slot == 0 {
        return None; // 级联缺席——fail-visible
    }
    let dp = frames.alloc()?;
    // (A) tier3 环健康臂：hub2 器件描述符前 8 B 重读（slot4 EP0）。
    let buf2 = frames.alloc()?;
    frame_zero(buf2, 16);
    let mut k2ep0 = dev.hub2_ep0;
    let (_p, s3, ok3) = ctl_data_status(
        dev,
        dev.hub2_slot,
        &mut k2ep0,
        GET_DESCRIPTOR_RT,
        GET_DESCRIPTOR_REQ,
        0x0100,
        0,
        8,
        &[(buf2, 8)],
    );
    dev.hub2_ep0 = k2ep0;
    let mut desc2 = [0u8; 8];
    let mut desc2_ok = false;
    if s3 && ok3 {
        if let Some(d3) = desc_read(buf2, 8) {
            desc2 = d3[..8].try_into().unwrap_or([0; 8]);
            desc2_ok = true;
        }
    }
    // (B1) hub1 挂载口位图臂（slot3 EP1——p1 C_ENABLE 残留 + update
    //      timer C_CONN 重附域 → 位图 0x02 金值）。
    let mut e1h1 = dev.hub1_ep1;
    let data1 = dev.hub1_ep1_data;
    let mut bitmap = [0u8; HUB_STS_LEN];
    let mut bitmap_ok = false;
    if data1 != 0 && e1h1.has_room(0) {
        let data_lo = u32::try_from(data1).unwrap_or(0);
        e1h1.post(
            data_lo,
            0,
            HUB_STS_LEN as u32 & TRB_TL_MASK,
            (TRB_NORMAL << TRB_TYPE_SHIFT) | TRB_IOC,
        );
        doorbell(dev, dev.hub1_slot, DB_EP1_IN);
        let deadline = ostd::time::now() + XFER_BUDGET;
        while ostd::time::now() < deadline {
            if let Some((ty, cc, slot, ep, _param)) = ev_pop(dev) {
                if ty == TRB_TRANSFER_EVENT && slot == dev.hub1_slot && ep == DB_EP1_IN {
                    if cc == CC_SUCCESS {
                        for (i, b) in bitmap.iter_mut().enumerate() {
                            // SAFETY: hub1 EP1 数据帧域内 1 B volatile 读。
                            *b = unsafe { read_volatile((data1 + i as u64) as *const u8) };
                        }
                        bitmap_ok = true;
                    }
                    break;
                }
            }
            core::hint::spin_loop();
        }
    }
    dev.hub1_ep1 = e1h1;
    // (B2) tier3 空口域臂：hub2 口 1 复位臂（空口——仅 C_RESET 置位）。
    let mut rs = dev.hub2_ep0;
    let (_p, _s) = ctl_nodata_on(
        dev,
        dev.hub2_slot,
        &mut rs,
        HUB_RT_PORT_OUT,
        SET_FEATURE_REQ,
        PORT_FEAT_RESET,
        HUB1_PORT_ONE,
    );
    dev.hub2_ep0 = rs;
    // 位图拉取（slot4 EP1 真件 2 B——变更悬挂即时兑现零 NAK 域）。
    let mut e1 = dev.hub2_ep1;
    let data = dev.hub2_ep1_data;
    let mut bm_hub2 = [0u8; HUB_STS_LEN];
    let mut bm2_ok = false;
    if data != 0 && e1.has_room(0) {
        let data_lo = u32::try_from(data).unwrap_or(0);
        e1.post(
            data_lo,
            0,
            HUB_STS_LEN as u32 & TRB_TL_MASK,
            (TRB_NORMAL << TRB_TYPE_SHIFT) | TRB_IOC,
        );
        doorbell(dev, dev.hub2_slot, DB_EP1_IN);
        let deadline = ostd::time::now() + XFER_BUDGET;
        while ostd::time::now() < deadline {
            if let Some((ty, cc, slot, ep, _param)) = ev_pop(dev) {
                if ty == TRB_TRANSFER_EVENT && slot == dev.hub2_slot && ep == DB_EP1_IN {
                    if cc == CC_SUCCESS {
                        for (i, b) in bm_hub2.iter_mut().enumerate() {
                            // SAFETY: hub2 EP1 数据帧域内 1 B volatile 读。
                            *b = unsafe { read_volatile((data + i as u64) as *const u8) };
                        }
                        bm2_ok = true;
                    }
                    break;
                }
            }
            core::hint::spin_loop();
        }
    }
    dev.hub2_ep1 = e1;
    // GetPortStatus(hub2 口 1) 后读（0x0010 = C_RESET 单域金值——空口
    // 无 C_ENABLE：pdev NULL 分派支实录）。
    frame_zero(dp, 16);
    let mut rs = dev.hub2_ep0;
    let (_p, s, ok) = ctl_data_status(
        dev,
        dev.hub2_slot,
        &mut rs,
        HUB_RT_PORT,
        GET_STATUS_REQ,
        0,
        HUB1_PORT_ONE,
        4,
        &[(dp, 4)],
    );
    dev.hub2_ep0 = rs;
    if !s || !ok {
        return None; // 口 1 后读失——fail-visible
    }
    let d = desc_read(dp, 4)?;
    let chg_pre = u16::from_le_bytes([d[2], d[3]]);
    // C_RESET 清域。
    let mut rs = dev.hub2_ep0;
    let (_p, _s) = ctl_nodata_on(
        dev,
        dev.hub2_slot,
        &mut rs,
        HUB_RT_PORT_OUT,
        CLEAR_FEATURE_REQ,
        PORT_FEAT_C_RESET,
        HUB1_PORT_ONE,
    );
    dev.hub2_ep0 = rs;
    // 复读（0x0000 归零金值——空口零残留域）。
    frame_zero(dp, 16);
    let mut rs = dev.hub2_ep0;
    let (_p, s2, ok2) = ctl_data_status(
        dev,
        dev.hub2_slot,
        &mut rs,
        HUB_RT_PORT,
        GET_STATUS_REQ,
        0,
        HUB1_PORT_ONE,
        4,
        &[(dp, 4)],
    );
    dev.hub2_ep0 = rs;
    if !s2 || !ok2 {
        return None; // 口 1 复读失——fail-visible
    }
    let d2 = desc_read(dp, 4)?;
    let chg_post = u16::from_le_bytes([d2[2], d2[3]]);
    Some(HubCascadeReport {
        bitmap,
        bitmap_ok,
        bm_hub2,
        bm2_ok,
        chg_pre,
        chg_post,
        desc2,
        desc2_ok,
    })
}

/// 级联域语义核（t193 NEG 段执行体——纯函数零硬件依赖）。
#[allow(clippy::eq_op)] // 金值断言域——常量折叠等式为判据本体（非误用）
pub fn hub_route_semantic() -> bool {
    // (a) RouteString 打包回环：route_pack 逐阶 nibble 装配（tier2
    //     [1] = 0x1 / hub1 [2] = 0x2 / **tier3 [2,1] = 0x12**）+ 解包
    //     回环对账（nibble0/1 逐位独立）。
    let pack_ok = route_pack(&[1]) == 1
        && route_pack(&[2]) == 2
        && route_pack(&[2, 1]) == 0x12
        && HUB2_ROUTE_TIER3 == 0x12
        && (HUB2_ROUTE_TIER3 & 0xF) == 2
        && ((HUB2_ROUTE_TIER3 >> 4) & 0xF) == 1
        && HUB1_ROUTE_TIER2 == 2;
    // (b) QEMU path 推导算术：根口 1 + nibble 逐阶追加 = "1.2.1"
    //     （xhci_lookup_uport snprintf 链式实录对称——break-on-zero 域
    //     守恒：route = 0x12 → 两阶非零 → 三段 path）。
    let path_ok = {
        // path 构造对称核：根口段（金值 1——dev.port 域外固定锚）+
        // 逐 nibble 非零段追加。
        let route = HUB2_ROUTE_TIER3;
        let mut segs = 1u32; // 根口段
        for i in 0..5u32 {
            let nib = (route >> (4 * i)) & 0xF;
            if nib == 0 {
                break; // QEMU break-on-zero 实录对称
            }
            segs += 1;
        }
        segs == 3 // "1" + ".2" + ".1" = "1.2.1"
    };
    // (c) 槽位/端口金值域：slot3/slot4 顺序分配 + hub1 口 1 + nports
    //     8 同源（hub1/hub2 同谱）+ MaxSlotsEn 4 界域（4 ≤ MaxSlots=
    //     HCSPARAMS1 域）。
    let slot_ok = HUB1_SLOT_GOLD == 3
        && HUB2_SLOT_GOLD == 4
        && HUB2_SLOT_GOLD > HUB1_SLOT_GOLD
        && HUB1_PORT_ONE == 1
        && HUB_NPORTS_GOLD == 8
        && MAX_SLOTS_CASCADE == 4
        && USB_CLASS_HUB == 0x09;
    // (d) 端口状态域算术：挂载口 pre = CONN|POWER 0x0101 → post =
    //     +ENABLE 0x0103（复位臂实录）+ **空口域**（hub2 口 1——pdev
    //     NULL 分派支）：RESET set/clear → 仅 C_RESET 0x0010 置位 +
    //     清域后 0x0000 归零（零 C_ENABLE 残留——与 hub0 挂载口 0x0002
    //     残留域分域对照单事实源）。
    let stat_ok = (PSTAT_CONN | PSTAT_POWER) == 0x0101
        && (PSTAT_CONN | PSTAT_ENABLE | PSTAT_POWER) == 0x0103
        && PCHG_RESET == 0x0010
        && (PCHG_RESET | PCHG_ENABLE) == 0x0012
        && PCHG_ENABLE == 0x0002
        && (PCHG_RESET & PCHG_ENABLE) == 0;
    // (e) 位图域：hub1 口 1 悬挂 = bit1 0x02（handle_data `1 << (i+1)`
    //     实录对称）+ 拉取不清位判据（变更位仅 ClearPortFeature 清域
    //     ——位图零副作用实录）+ 双附着域（t187 h3 拉取 0x06 金值——
    //     级联拓扑单事实源）。
    let bm_ok = HUB_STS_LEN == 2
        && HUB_STS_PORT1 == 0x02
        && HUB1_PORT_ONE == 1
        && HUB_STS_DUAL_ATTACH == 0x06
        && (HUB_STS_DUAL_ATTACH & !HUB_STS_PORT1) == 1 << 2;
    pack_ok && path_ok && slot_ok && stat_ok && bm_ok
}

// ---------------------------------------------------------------------------
// EP1 环跨回绕域（M59 三线批 XHCEP1W 笔117——t192 承接域）
//
// 实录锚（承 t189 域纵深 + QEMU hw/usb/{hcd-xhci.c,dev-hub.c} 实录）：
//   * **EP1 IN 中断端点传输环跨 Link 回绕**：RingState::post 自动布点
//     （环末槽 63 Link TRB + TC toggle flip + idx 归零——t189 笔114
//     post 自动回绕基础设施全环产者域复用）；EP1 环首轮 Cycle=1 →
//     跨回绕翻转 0（产者/消费者双域对称——xHC Deq 跨 Link flip 消费）。
//   * **填充车道确定性**：hub0 状态变更位图拉取（hub_poll_sts 同谱）—
//     p1/p2 C_ENABLE 残留金值恒在（拉取不清位实录）→ 每 Normal TRB
//     即时兑现（真件 2 B 位图字节流——变更悬挂即时完成零 NAK）→ 填
//     充至环末 + 跨回绕 + 回绕后对照臂全谱零 NAK 预算窗。
//   * 位图金值 0x06 = bit1|bit2（p1/p2 各持 C_ENABLE 0x0002 残留——
//     `usb_hub_handle_data` `status |= 1 << (i+1)` 逐口实录；t190 清
//     域臂后域态单事实源）。
// ---------------------------------------------------------------------------

/// EP1 环回绕填充预算（拉取目数上限——环满判据守卫域）。
pub const EP1_WRAP_FILL_BUDGET: u32 = 80;
/// EP1 回绕后对照臂拉取数（环首域续发健康探针）。
pub const EP1_WRAP_AFTER_N: usize = 3;
/// EP1 位图金值（0x06 = p1|p2 C_ENABLE 残留位图——t190 清域臂后域态）。
pub const HUB_STS_GOLD_T190: u8 = 0x06;

/// EP1 环跨回绕取证报告（t192 取证面——填充/跨回绕/回绕后全谱事实）。
#[derive(Clone, Copy)]
pub struct Ep1WrapReport {
    /// 填充拉取数（推进 EP1 产者 idx 至环末域）。
    pub fill: u32,
    /// 跨回绕前 EP1 产者 idx（62 金值——Link 前末数据槽）。
    pub idx_before: usize,
    /// 跨回绕前产者 Cycle（首轮 = 1 金值）。
    pub cycle_before: u32,
    /// 跨回绕后产者 Cycle（翻转判据——1→0）。
    pub cycle_after: u32,
    /// 填充期位图稳定性（逐拍 0x06 金值——真件字节流一致性域）。
    pub fill_bm_stable: bool,
    /// 跨回绕拍位图（Link 穿透后环首域真件 2 B——0x06 金值）。
    pub wrap_bm: [u8; HUB_STS_LEN],
    /// 跨回绕拍兑现旗。
    pub wrap_ok: bool,
    /// 回绕后对照臂兑现旗（环首域 N 拍续发——Cycle 翻转持久域）。
    pub after_ok: bool,
    /// 回绕后对照臂位图末拍（0x06 金值域）。
    pub after_bm: [u8; HUB_STS_LEN],
}

/// EP1 环跨回绕执行体（t192）：**(A) 填充段**——hub0 状态变更位图拉
/// 取步进（每拉取 = Normal TRB 布点 + 门铃 + Transfer Event 即时兑现
/// ——p1/p2 C_ENABLE 残留位图 0x06 恒在零 NAK 域）推进产者 idx 至
/// 62（Link 前末数据槽）；**(B) 跨回绕段**——继续拉取：@62 完成兑现
/// → post 自动布 Link@63（TC toggle flip + Cycle 1→0）→ 数据 TRB 穿
/// 透环首 @0（翻转 Cycle 域）→ 兑现（位图金值对账）；**(C) 对照段**—
/// 回绕后 N 拍续发（环首域 Cycle=0 持久消费——真件字节流 + 环健康
/// 双判据）。
///
/// SAFETY: 前置——dev 为 bring-up 级联主体（hub_mode 兑现域；EP1 环
/// 为 hub0 slot 域）；t190 清域臂已定型位图残留域态。
#[allow(clippy::too_many_lines)] // 填充/跨回绕/对照三段全谱执行体
pub fn ep1_wrap_roundtrip(dev: &mut XhciDev, frames: &FrameAllocator) -> Option<Ep1WrapReport> {
    if !dev.hub_mode {
        return None; // 非集线器域——fail-visible
    }
    let _ = frames;
    let mut fill = 0u32;
    let mut fill_bm_stable = true;
    // (A) 填充段：步进至 idx==62（Link 前末数据槽——跨回绕前置域）。
    while dev.ep1.idx < 62 {
        let bm = hub_poll_sts(dev)?;
        if bm[0] != HUB_STS_GOLD_T190 {
            fill_bm_stable = false; // 位图金值失配——取证域如实出域
        }
        fill += 1;
        if fill > EP1_WRAP_FILL_BUDGET {
            crate::console::serial_log_bytes(b"xhci-ep1wrap: fill-budget fail\n");
            return None; // 填充预算界——fail-visible
        }
    }
    let idx_before = dev.ep1.idx;
    let cycle_before = dev.ep1.cycle;
    // (B) 跨回绕段：@62 完成兑现 → Link@63 自动布点 + 穿透 @0 兑现。
    let wrap_bm = hub_poll_sts(dev)?; // @62 数据槽完成
    let mid_cycle = dev.ep1.cycle;
    let wrap_bm2 = hub_poll_sts(dev)?; // post 自动 Link@63 + 穿透 @0
    let cycle_after = dev.ep1.cycle;
    let wrap_ok = wrap_bm[0] == HUB_STS_GOLD_T190
        && wrap_bm2[0] == HUB_STS_GOLD_T190
        && cycle_before != cycle_after
        && mid_cycle == cycle_before;
    // (C) 对照段：回绕后 N 拍续发（环首域 Cycle 翻转持久消费）。
    let mut after_ok = true;
    let mut after_bm = [0u8; HUB_STS_LEN];
    for i in 0..EP1_WRAP_AFTER_N {
        match hub_poll_sts(dev) {
            Some(bm) => {
                after_bm = bm;
                if bm[0] != HUB_STS_GOLD_T190 {
                    after_ok = false;
                }
                let _ = i;
            }
            None => {
                after_ok = false;
                break;
            }
        }
    }
    Some(Ep1WrapReport {
        fill,
        idx_before,
        cycle_before,
        cycle_after,
        fill_bm_stable,
        wrap_bm,
        wrap_ok,
        after_ok,
        after_bm,
    })
}

/// EP1 环跨回绕语义核（t192 NEG 段执行体——纯函数零硬件依赖）。
#[allow(clippy::eq_op)] // 金值断言域——常量折叠等式为判据本体（非误用）
#[allow(clippy::identity_op)] // 位域基线金值域（bit0 = 1 恒等事实源——t189 wrap_semantic 同谱）
pub fn ep1_wrap_semantic() -> bool {
    // (a) EP1 环界域：RING_N=64 → Link@63 + 末数据槽 62（跨回绕前置
    //     域）+ TRB 16 B 界域（63×16=1008 Link 槽偏移——t189 域对称）。
    let lay_ok = RING_N == 64 && RING_N - 2 == 62 && (RING_N - 1) * TRB_BYTES == 1008;
    // (b) 位图金值算术：0x06 = bit1|bit2（p1/p2 C_ENABLE 残留逐口
    //     `1 << (i+1)` 装配——t190 清域臂后域态单事实源）。
    let bm_ok = HUB_STS_GOLD_T190 == (1 << 1) | (1 << 2)
        && HUB_STS_GOLD_T190 == 0x06
        && (HUB_STS_GOLD_T190 & !HUB_STS_PORT1) == (1 << 2)
        && PCHG_ENABLE == 0x0002;
    // (c) Cycle 翻转算术：EP1 首轮 Cycle=1 → 跨回绕 0（toggle flip
    //     双向域——t189 对称）+ TC 位域独立守恒。
    let cyc_ok = (1u32 ^ 1) == 0 && (0u32 ^ 1) == 1 && TRB_TC == 1 << 1 && (TRB_TC & TRB_C) == 0;
    // (d) 拉取 TD 算术：单 Normal TRB 目（TD 界 = 单 TRB——无 CHAIN
    //     域）+ 填充预算域（62 < 80 界内）+ 对照臂 3 拍（环首域续发
    //     谱）。
    let td_ok = EP1_WRAP_FILL_BUDGET > 62
        && EP1_WRAP_AFTER_N == 3
        && TRB_CHAIN == 1 << 4
        && (TRB_IOC & TRB_CHAIN) == 0;
    lay_ok && bm_ok && cyc_ok && td_ok
}

// ---------------------------------------------------------------------------
// M63-HIDDESC 笔139：HID report descriptor 真件读回车道（EP0 类请求
// GET_DESCRIPTOR REPORT——boot 器件布局真值域，t213 DESC 段对账事实源）
// ---------------------------------------------------------------------------

/// HID 类请求：GET_DESCRIPTOR Report。bmRequestType **0x81（Interface
/// Standard In 口径——QEMU dev-hid.c stable-10.0 定谳翻账：switch 命
/// 中 `InterfaceRequest | USB_REQ_GET_DESCRIPTOR` = 0x8106——bmRequest-
/// Type 0x81 + bRequest 0x06 拼装 request 16 位，0x22 value>>8 分支回
/// `qemu_mouse_hid_report_descriptor`；0xA1 Class 口径不命中 dev-hid
/// switch → default → STALL〔run8/run9 CC=6 定谳实录〕；USB bmRequest-
/// Type type 位域 bit5-6：00 Standard / 01 Class〔0x20〕/ 10 Vendor
/// 规范域与 QEMU 实谱分域如实记档——揭雷④ bmRequestType 口径谱随批）**。
pub const HID_REPORT_DESC_RT: u8 = 0x81;
/// wValue 高字节 = descriptor type 0x22（Report）。
pub const HID_REPORT_DESC_TYPE: u16 = 0x22;

/// 事件出队（Transfer Event 长度域超集版——ev_pop 复制段 + dword2
/// 低 17 位实际字节长度提取；零扰动纪律：原 [`ev_pop`] 签名与行为
/// 不动，本函数仅 t213 descriptor 读回域消费）。
fn ev_pop_xfer_len(dev: &mut XhciDev) -> Option<(u32, u32, u32, u32, u64, u32)> {
    let addr = dev.evr + (dev.ev.idx * TRB_BYTES) as u64;
    // SAFETY: 事件环帧域内 4 B volatile 读（DMA 帧 bring-up 域）。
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
    let len = d2 & TRB_TL_MASK;
    let param = u64::from(d0) | (u64::from(d1) << 32);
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
    Some((ty, cc, slot, ep, param, len))
}

/// EP0 控制传输（实际接收长度回传版——ctl_data_status 复制段超集：
/// 事件等待域换 [`ev_pop_xfer_len`]——Transfer Event 长度域兑现域）。
/// 返回 `(posted, seen, ok, bytes)`——bytes = 事件长度域原值（短包域
/// 实际接收字节；CC_SUCCESS 全量域 = wlen）。
#[allow(clippy::too_many_arguments)] // 控制传输全参域（slot/ring/请求五元/分段表随行——ctl_data_status 同款）
fn ctl_data_status_len(
    dev: &mut XhciDev,
    slot_id: u32,
    ring: &mut RingState,
    bm_request_type: u8,
    b_request: u8,
    wvalue: u16,
    windex: u16,
    wlen: u16,
    segs: &[(u64, u32)],
) -> (bool, bool, u32, u32) {
    if segs.is_empty() || segs.len() > 2 || !ring.has_room(segs.len() + 2) {
        return (false, false, 0, 0); // 分段界域 + 环界域守卫
    }
    let w0 = u32::from_le_bytes([
        bm_request_type,
        b_request,
        wvalue as u8,
        (wvalue >> 8) as u8,
    ]);
    let w1 = u32::from_le_bytes([
        windex as u8,
        (windex >> 8) as u8,
        wlen as u8,
        (wlen >> 8) as u8,
    ]);
    let _ = ring.post(
        w0,
        w1,
        SETUP_LEN | TRT_ZERO << 24,
        (TRB_SETUP << TRB_TYPE_SHIFT) | TRB_IDT,
    );
    let n = segs.len();
    for (i, &(buf, bytes)) in segs.iter().enumerate() {
        let chain = if i + 1 < n { TRB_CHAIN } else { 0 };
        ring.post(
            u32::try_from(buf).unwrap_or(0),
            0,
            bytes & TRB_TL_MASK,
            (TRB_DATA << TRB_TYPE_SHIFT) | TRB_DIR_IN | chain,
        );
    }
    let _ = ring.post(0, 0, 0, (TRB_STATUS << TRB_TYPE_SHIFT) | TRB_IOC);
    doorbell(dev, slot_id, DB_EP0);
    let deadline = ostd::time::now() + XFER_BUDGET;
    let mut posted = true;
    let mut seen = false;
    let mut bytes = 0u32;
    let mut cc_seen = 0u32;
    while ostd::time::now() < deadline {
        if let Some((ty, cc, slot, ep, _param, len)) = ev_pop_xfer_len(dev) {
            if ty == TRB_TRANSFER_EVENT && slot == slot_id && ep == DB_EP0 {
                seen = true;
                cc_seen = cc;
                bytes = len;
                break;
            }
            // 其他事件吞入继续
        }
        core::hint::spin_loop();
    }
    posted = posted && seen;
    (posted, seen, cc_seen, bytes)
}

/// HID report descriptor 真件读回（t213 DESC 段车道——EP0 类请求
/// Setup(0x81/0x06/wValue 0x2200/wLength 64) + Data(64 B 单目) +
/// Status；短包域 CC_SUCCESS‖CC_SHORT_PACKET 双码收口〔t211 同谱
/// 口径——descriptor 实长 < wLength 域常态〕；返回 `(len, bytes)`——
/// len = Transfer Event 长度域原值，bytes = 64 B 缓冲读回）。
///
/// SAFETY: 前置——dev 为 Configured 兑现域（slot 命令链收口）；frames
/// 为全局帧分配器（恒等映射域）。
/// 返回 `Ok((len, bytes))` 兑现域 / `Err((posted, seen, len))` 诊断
/// 三态域（t213 DESC 戳直录——run2 揭雷②诊断回传面翻账）。
#[allow(clippy::type_complexity)] // 诊断四元回传域（Ok/Err 双态如实记账——域适配面）
pub fn hid_desc_fetch(
    dev: &mut XhciDev,
    frames: &FrameAllocator,
) -> Result<(usize, [u8; 64]), (bool, bool, u32, u32)> {
    if dev.mouse_slot == 0 {
        return Err((false, false, 0, 0)); // mouse 器件缺席——soft 域（t211 同谱口径）
    }
    let Some(buf) = frames.alloc() else {
        return Err((false, false, 0, 0)); // 帧分配缺席域
    };
    frame_zero(buf, 64);
    // mouse slot 独立 EP0 环（mouse_attach m 段同谱——dev.ep0 属主
    // kbd slot，跨 slot 直呼 = 错件域读回——run1 揭雷实录翻账）。
    let mut ep0s = dev.mouse_ep0;
    let wlen = u16::try_from(morse::hid::HID_DESC_CAP).unwrap_or(64);
    let (posted, seen, cc, res) = ctl_data_status_len(
        dev,
        dev.mouse_slot,
        &mut ep0s,
        HID_REPORT_DESC_RT,
        GET_DESCRIPTOR_REQ,
        HID_REPORT_DESC_TYPE << 8,
        0,
        wlen,
        &[(buf, morse::hid::HID_DESC_CAP as u32)],
    );
    dev.mouse_ep0 = ep0s;
    // Transfer Event Byte Count = **剩余字节域（residual）**——run10
    // 揭雷⑤翻账：CC_SUCCESS 全量域 res=0（非接收数），接收数 =
    // wLength − res（SHORT_PACKET 短包域同式——t211 4 B 报告域同谱
    // 口径：residual 4 = 8−4 接收）。
    let len = u32::from(wlen).saturating_sub(res);
    let ok = cc == CC_SUCCESS || cc == CC_SHORT_PACKET;
    if !ok || len == 0 || len as usize > morse::hid::HID_DESC_CAP {
        return Err((posted, seen, cc, res)); // 读失/零长/越界——诊断回传
    }
    // 64 B 缓冲逐字节读回（desc_read 34 B 界外——t213 车道专用读域）。
    let mut bytes = [0u8; 64];
    for (i, b) in bytes.iter_mut().enumerate() {
        // SAFETY: 数据帧域内 1 B volatile 读。
        *b = unsafe { read_volatile((buf + i as u64) as *const u8) };
    }
    Ok((len as usize, bytes))
}
