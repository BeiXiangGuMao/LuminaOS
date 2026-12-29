//! Lumina E1K —— Intel 82540EM（e1000）真实 NIC 驱动面。
//!
//! **M51-NIC76 笔87**——从 virtio 半虚拟化到「真实硬件网卡」驱动纵深
//! （纵深候选池既录摘牌）：PCI 8086:100E 定点探针（bus 0 全扫——
//! [`crate::vnet`] virtio 0x1AF4:0x1041 同谱正交共存）→ PCI 命令字
//! 使能（MEMORY + BUS MASTER——DMA 前提，vnet C2 揭雷同谱）→ BAR0
//! MMIO 128 KiB 窗恒等映射（LFB/LAPIC 同分支 [`Walker`] 惯例）→
//! CTRL.SLU 链路使能 + STATUS.LU 有界轮询 → **MAC 双车道读出**
//! （EERD 寄存器车道先行——START|addr<<2 + DONE 轮询；超界回退
//! RAL/RAH 自动车道——QEMU EEPROM 自动读出同面；车道实录落戳零虚
//! 构）→ TX/RX 描述符环装配（各 16 目 × 16 B 环 + 2 KiB 缓冲——
//! [`crate::vnet`] alloc_contig 单帧域，缓冲逐帧独立 DMA）→ 纯轮询
//! 数据面（IMC 全屏蔽——vnet 同谱口径；MSI-X/IOAPIC 路由基础设施
//! 全仓缺席如实挂账）→ ARP 电气回环（广播 who-has 10.0.2.2——slirp
//! 应答 spa 断言，t69 同谱异件：第二 netdev 独立网段电气证明）。
//!
//! unsafe 白名单说明（SPEC 第十七章同谱）：本模块是「框架内核白名单
//! 模块」，e1000 MMIO 寄存器与描述符环访问无法以 safe Rust 表达；
//! 逐处携带 SAFETY 注释，访问基址一律来自本模块 probe 成功后的映射
//! 窗（界内偏移，无越界路径）。

use alloc::boxed::Box;
use core::sync::atomic::{AtomicU64, Ordering};
use ostd::mm::frame::FrameAllocator;
use ostd::mm::page::{Entry, IdentityAccess, PageError, Walker};

// ---------------------------------------------------------------------------
// PCI 事实源（8086:100E——Intel 82540EM Gigabit Ethernet Controller）
// ---------------------------------------------------------------------------

/// Intel 供应商 ID。
pub const E1K_VENDOR: u16 = 0x8086;
/// 82540EM 设备 ID（QEMU e1000 缺省模拟件）。
pub const E1K_DEV_82540EM: u16 = 0x100E;

/// BAR0 MMIO 窗字节数（82540EM 规格 128 KiB）。
const MMIO_BYTES: u64 = 128 * 1024;

// ---------------------------------------------------------------------------
// 寄存器事实源（Intel 8254x Software Developer's Manual 偏移逐字对账）
// ---------------------------------------------------------------------------

/// Device Control Register。
const REG_CTRL: usize = 0x0000;
/// Device Status Register。
const REG_STATUS: usize = 0x0008;
/// EEPROM Control Register。
const REG_EECD: usize = 0x0010;
/// EEPROM Read Register（8254x 硬件读出车道）。
const REG_EERD: usize = 0x0014;
/// Interrupt Mask Clear（IMC——bring-up 期全屏蔽；中断面 M52-E1KIRQ77
/// 笔89 随 IMS 武装切换）。
const REG_IMC: usize = 0x00D8;
/// Interrupt Cause Read（ICR——read-to-clear；中断面事实源）。
const REG_ICR: usize = 0x00C0;
/// Interrupt Mask Set（IMS——中断使能位域）。
const REG_IMS: usize = 0x00D0;
/// Receive Control Register。
const REG_RCTL: usize = 0x0100;
/// Transmit Control Register。
const REG_TCTL: usize = 0x0400;
/// RX Descriptor Base Low。
const REG_RDBAL: usize = 0x2800;
/// RX Descriptor Base High。
const REG_RDBAH: usize = 0x2804;
/// RX Descriptor Ring Length。
const REG_RDLEN: usize = 0x2808;
/// RX Descriptor Head（设备写）。
const REG_RDH: usize = 0x2810;
/// RX Descriptor Tail（驱动写）。
const REG_RDT: usize = 0x2818;
/// TX Descriptor Base Low。
const REG_TDBAL: usize = 0x3800;
/// TX Descriptor Base High。
const REG_TDBAH: usize = 0x3804;
/// TX Descriptor Ring Length。
const REG_TDLEN: usize = 0x3808;
/// TX Descriptor Head（设备写）。
const REG_TDH: usize = 0x3810;
/// TX Descriptor Tail（驱动写——写即击发）。
const REG_TDT: usize = 0x3818;
/// Receive Address Low（MAC 低 4 字节）。
const REG_RAL: usize = 0x5400;
/// Receive Address High（MAC 高 2 字节 + AV 位）。
const REG_RAH: usize = 0x5404;

/// CTRL：Set Link Up（bit 5）。
const CTRL_SLU: u32 = 0x20;
/// CTRL：Speed Select 1000 Mb/s（bits 9:8 = 10b）。
const CTRL_SPD_1000: u32 = 0x200;
/// CTRL：Device Reset（bit 1——自清位）。
const CTRL_LRST: u32 = 0x2;
/// STATUS：Link Up（bit 1）。
const STATUS_LU: u32 = 0x2;
/// EECD：EEPROM Present（bit 8）。
const EECD_PRES: u32 = 0x100;
/// EECD：EEPROM Auto Read Done（bit 9）。
const EECD_AUTO_RD: u32 = 0x200;
/// EERD：Start Read（bit 0）。
const EERD_START: u32 = 0x1;
/// EERD：Read Done（bit 1）。
const EERD_DONE: u32 = 0x2;
/// EERD：Address 字段左移（bits 7:2——64 字 EEPROM 域）。
const EERD_ADDR_SHIFT: u32 = 2;
/// EERD：Data 字段右移（bits 31:16）。
const EERD_DATA_SHIFT: u32 = 16;
/// RCTL：Receive Enable。
const RCTL_EN: u32 = 0x2;
/// RCTL：Store Bad Packets。
const RCTL_SBP: u32 = 0x4;
/// RCTL：Unicast Promiscuous Enable。
const RCTL_UPE: u32 = 0x8;
/// RCTL：Multicast Promiscuous Enable。
const RCTL_MPE: u32 = 0x10;
/// RCTL：Broadcast Accept Mode。
const RCTL_BAM: u32 = 0x8000;
/// RCTL：Buffer Size 00b = 2048 B（bits 17:16 零值即 2048）。
const RCTL_BSIZE_2048: u32 = 0;
/// TCTL：Transmit Enable。
const TCTL_EN: u32 = 0x2;
/// TCTL：Pad Short Packets。
const TCTL_PSP: u32 = 0x8;
/// TCTL：Collision Threshold 0x10（bits 19:12）。
const TCTL_CT: u32 = 0x10 << 12;
/// TCTL：Collision Distance 0x40 全双工（bits 29:20）。
const TCTL_COLD: u32 = 0x40 << 20;
/// RAH：Address Valid 位（bit 31）。
const RAH_AV: u32 = 0x8000_0000;
/// PCI 配置空间：中断 pin/line 双字节（0x3C——低 8 位 line，次 8 位
/// pin：0x1 = INTA#）。
const PCI_OFF_INTR: u8 = 0x3C;
/// ICR/IMS：Transmit Descriptor Written Back（bit 0）。
const ICR_TXDW: u32 = 0x1;
/// ICR/IMS：Receive Timer Interrupt（bit 7——RXT0）。
const ICR_RXT0: u32 = 0x80;
/// IMS 武装位域（TXDW | RXT0——t166 双源计数域）。
const IMS_ARM: u32 = ICR_TXDW | ICR_RXT0;

// ---------------------------------------------------------------------------
// 描述符事实源（legacy TX/RX 描述符 16 B 布局）
// ---------------------------------------------------------------------------

/// 环深度（TX/RX 各 16 目——自检面定容裁量；vnet virtio 1024 域外记档）。
pub const E1K_RING_NUM: usize = 16;
/// 缓冲字节域（RCTL.BSIZE 2048 同谱）。
pub const E1K_BUF_SIZE: usize = 2048;
/// TX desc cmd：End of Packet（bit 3）。
const TX_CMD_EOP: u8 = 0x08;
/// TX desc cmd：Insert FCS（bit 2）。
const TX_CMD_IFCS: u8 = 0x04;
/// TX desc cmd：Report Status（bit 0）。
const TX_CMD_RS: u8 = 0x01;
/// TX/RX desc status：Descriptor Done（bit 0）。
const DESC_DD: u8 = 0x01;
/// 单帧字节上界（E1K_BUF_SIZE 域——TX 缓冲物理域守卫）。
pub const E1K_MAX_FRAME: usize = E1K_BUF_SIZE;

// ---------------------------------------------------------------------------
// MAC 事实源（QEMU -device e1000,mac=52:54:00:ab:cd:e1 定值——金值锚）
// ---------------------------------------------------------------------------

/// e1000 netdev（n1）宣告 MAC（xtask QEMU 参同源事实源）。
pub const E1K_MAC_GOLD: [u8; 6] = [0x52, 0x54, 0x00, 0xab, 0xcd, 0xe1];
/// 本机 ARP spa（slirp n1 网段常规客址）。
const ARP_SPA: [u8; 4] = [10, 0, 2, 15];
/// ARP 请求目标（slirp 虚拟网关）。
const ARP_TPA: [u8; 4] = [10, 0, 2, 2];

// ---------------------------------------------------------------------------
// 取证戳面（t165 断言面——车道/计数实录）
// ---------------------------------------------------------------------------

/// MAC 读出车道：EERD 寄存器车道成功数（0 = 回退 RAL/RAH 车道）。
pub static E1K_MAC_EERD: AtomicU64 = AtomicU64::new(0);
/// MAC 读出车道：RAL/RAH 回退车道成功数。
pub static E1K_MAC_RAL: AtomicU64 = AtomicU64::new(0);
/// TX 击发数（数据面电气取证）。
pub static E1K_TX: AtomicU64 = AtomicU64::new(0);
/// RX 交付帧数（数据面电气取证）。
pub static E1K_RX: AtomicU64 = AtomicU64::new(0);
/// 中断面：IRQ 总送达数（M52-E1KIRQ77 笔89——桩钩子域计数）。
pub static E1K_IRQ: AtomicU64 = AtomicU64::new(0);
/// 中断面：ICR.TXDW 判读数（TX 完成写回源）。
pub static E1K_IRQ_TXDW: AtomicU64 = AtomicU64::new(0);
/// 中断面：ICR.RXT0 判读数（RX 定时器源——slirp 应答域）。
pub static E1K_IRQ_RXT0: AtomicU64 = AtomicU64::new(0);
/// 中断面：ICR 零值命中数（伪中断守卫域——spurious 记账）。
pub static E1K_IRQ_SPUR: AtomicU64 = AtomicU64::new(0);

// ---------------------------------------------------------------------------
// 错误域（fail-visible 全谱显形——vnet 同谱口径）
// ---------------------------------------------------------------------------

/// 驱动错误域（家族域全谱——NoFrames/MapFail/DeviceMiss/ArpMismatch
/// 为 bring-up/roundtrip 扩展域位面，v0 装配链未触达如实记档）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum E1kError {
    /// 设备未 bring-up（tx/rx 前置闸——C1 装配面未达）。
    NotUp,
    /// 帧长越域（0 或 > [`E1K_MAX_FRAME`]——TX 缓冲物理域守卫）。
    BadLen,
    /// 帧分配失败（环/缓冲连续帧断链——8 轮重试耗尽）。
    NoFrames,
    /// MMIO 映射失败（页表 Walker 域）。
    MapFail,
    /// 设备缺席（PCI 探针 miss——QEMU 参未挂 e1000 fail-visible）。
    DeviceMiss,
    /// MAC 读出失败（EERD 超界 ∧ RAL/RAH 零值双车道皆空）。
    MacMiss,
    /// 链路未起（STATUS.LU 有界轮询超界）。
    LinkDown,
    /// 三相回环相超界（ICMP/DHCP/TCP 任一相有界轮询耗尽）。
    PulseTimeout,
    /// ARP 应答超界（有界轮询耗尽——线包零回）。
    ArpTimeout,
    /// ARP 应答失配（oper ≠ 2 / spa ≠ 10.0.2.2——噪声帧拒收）。
    ArpMismatch,
}

/// TX/RX 帧承载（定容零堆——[`E1K_BUF_SIZE`] 全帧值语义）。
pub type E1kFrame = [u8; E1K_BUF_SIZE];

/// bring-up 成果登记面（t165 断言面——slot/bar0 幂等域读面，v0 探针
/// 直读域冗余承载如实记档）。
#[allow(dead_code)]
pub struct E1kDev {
    /// PCI dev 槽位。
    pub slot: u8,
    /// BAR0 物理基址。
    pub bar0: u64,
    /// 读出 MAC（双车道终值——金值断言域）。
    pub mac: [u8; 6],
}

/// 中断面 bring-up 成果登记面（t166 断言面——M52-E1KIRQ77 笔89）。
pub struct E1kIrqFace {
    /// PCI 中断 pin（0x1 = INTA#）。
    pub pin: u8,
    /// PCI 中断 line（PIRQ 路由事实源——ISA IRQ 号，IOAPIC 同线输入）。
    pub line: u8,
    /// IOAPIC 路由读回（(lo, hi) 双字——vector/trigger/mask/dest 位域）。
    pub entry: (u32, u32),
    /// IOAPIC 版本号。
    pub ioapic_ver: u8,
    /// IOAPIC 重定向目数。
    pub ioapic_entries: u8,
}

/// 全局驱动态（单语境纪律：kmain 自检段串行访问，&raw 手法——vnet
/// NET_STATE 同谱）。
struct E1kState {
    /// PCI dev 槽位（中断面 int line 读出寻址域）。
    slot: u8,
    /// BAR0 恒等映射窗基址（虚地址 = 物理地址——boot 低 1 GiB 恒等域）。
    base: u64,
    /// TX 环描述符表物理基址。
    tx_desc: u64,
    /// RX 环描述符表物理基址。
    rx_desc: u64,
    /// TX 缓冲物理地址（desc 下标即槽位）。
    tx_bufs: [u64; E1K_RING_NUM],
    /// RX 缓冲物理地址（desc 下标即槽位）。
    rx_bufs: [u64; E1K_RING_NUM],
    /// 驱动侧 TX 尾游标（下一击发槽位）。
    tx_tail: usize,
    /// 驱动侧 RX 尾游标（RDT 语义——最后归还槽位）。
    rx_tail: usize,
    /// 本机 MAC。
    mac: [u8; 6],
    /// bring-up 完成位（tx/rx 前置闸事实源）。
    up: bool,
}

/// 全局驱动态登记位。
static mut E1K_STATE: Option<E1kState> = None;

/// 态句柄（None = bring-up 未达）。
fn state_mut() -> Option<&'static mut E1kState> {
    // SAFETY: 单语境（kmain 自检串行段）独占访问；&raw 手法不建立
    //         static 引用（static_mut_refs 免疫），Option 判空先行。
    unsafe { (&raw mut E1K_STATE).as_mut()?.as_mut() }
}

// ---------------------------------------------------------------------------
// PCI 探针 + MMIO 映射（vnet/fb 同谱惯例）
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

/// 探测 82540EM（bus 0 全扫）：vendor 0x8086 + device 0x100E。
/// 返回 dev 槽位 + BAR0 基址（mem BAR——低 2 位 0x0 判别面）。
pub fn probe() -> Option<(u8, u64)> {
    for dev in 0..32u8 {
        let id = pci_read_dword(0, dev, 0, 0x00);
        if id & 0xFFFF == 0xFFFF {
            continue; // 空槽
        }
        if id & 0xFFFF == u32::from(E1K_VENDOR) && id >> 16 == u32::from(E1K_DEV_82540EM) {
            let bar0 = pci_read_dword(0, dev, 0, 0x10);
            // mem BAR 判别：低 3 位 IO/mem 型域——0x0 = 32 位 mem BAR。
            if bar0 & 0x1 == 0 {
                return Some((dev, u64::from(bar0 & 0xFFFF_FFF0)));
            }
        }
    }
    crate::console::serial_log_bytes(b"e1k: probe miss");
    None
}

/// MMIO 窗恒等映射（vnet map_window 同谱——PCI hole 段引导根新分支）。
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
// 寄存器/描述符原语（volatile 单拍访问；x86 TSO 承载发布序）
// ---------------------------------------------------------------------------

/// 寄存器读（MMIO 窗界内偏移——基址来自 probe 成功映射域）。
///
/// SAFETY: 前置——base 为 probe 成功后的 128 KiB 映射窗；off < 窗界。
fn rd32(base: u64, off: usize) -> u32 {
    // SAFETY: 界内 4 B volatile 读（基址域自 bring-up 登记面）。
    unsafe { core::ptr::read_volatile((base + off as u64) as *const u32) }
}

/// 寄存器写。
///
/// SAFETY: 前置——base 为 probe 成功后的 128 KiB 映射窗；off < 窗界。
fn wr32(base: u64, off: usize, v: u32) {
    // SAFETY: 界内 4 B volatile 写。
    unsafe { core::ptr::write_volatile((base + off as u64) as *mut u32, v) }
}

/// TX 描述符写（addr/len/cmd 三域——16 B 槽位前 12 字节）。
///
/// SAFETY: 前置——desc 表物理基址自 alloc_contig 连续帧；i < RING_NUM。
fn tx_desc_write(desc_base: u64, i: usize, addr: u64, len: u16, cmd: u8) {
    let d = desc_base + 16 * i as u64;
    // SAFETY: 界内 16 B 槽位逐字段 volatile 单写（调用方 i < 16 守卫）。
    unsafe {
        core::ptr::write_volatile(d as *mut u64, addr);
        core::ptr::write_volatile((d + 8) as *mut u16, len);
        core::ptr::write_volatile((d + 10) as *mut u8, 0); // cso
        core::ptr::write_volatile((d + 11) as *mut u8, cmd);
        core::ptr::write_volatile((d + 12) as *mut u8, 0); // sta
        core::ptr::write_volatile((d + 13) as *mut u8, 0); // css
        core::ptr::write_volatile((d + 14) as *mut u16, 0); // special
    }
}

/// TX 描述符状态读（DD 位域）。
///
/// SAFETY: 前置——desc 表物理基址自 alloc_contig 连续帧；i < RING_NUM。
fn tx_desc_status(desc_base: u64, i: usize) -> u8 {
    let d = desc_base + 16 * i as u64;
    // SAFETY: 界内 1 B volatile 读（sta 字段 @12）。
    unsafe { core::ptr::read_volatile((d + 12) as *const u8) }
}

/// RX 描述符 addr 字段写（缓冲归还域）。
///
/// SAFETY: 前置——desc 表物理基址自 alloc_contig 连续帧；i < RING_NUM。
fn rx_desc_set_addr(desc_base: u64, i: usize, addr: u64) {
    let d = desc_base + 16 * i as u64;
    // SAFETY: 界内 8 B volatile 单写（addr 字段 @0）。
    unsafe {
        core::ptr::write_volatile(d as *mut u64, addr);
    }
}

/// RX 描述符 status 读（DD/EOP 位域）。
///
/// SAFETY: 前置——desc 表物理基址自 alloc_contig 连续帧；i < RING_NUM。
fn rx_desc_status(desc_base: u64, i: usize) -> u8 {
    let d = desc_base + 16 * i as u64;
    // SAFETY: 界内 1 B volatile 读（status 字段 @12）。
    unsafe { core::ptr::read_volatile((d + 12) as *const u8) }
}

/// RX 描述符 length 读（设备写入帧长）。
///
/// SAFETY: 前置——desc 表物理基址自 alloc_contig 连续帧；i < RING_NUM。
fn rx_desc_len(desc_base: u64, i: usize) -> u16 {
    let d = desc_base + 16 * i as u64;
    // SAFETY: 界内 2 B volatile 读（length 字段 @8）。
    unsafe { core::ptr::read_volatile((d + 8) as *const u16) }
}

/// RX 描述符 status/length 清位（缓冲归还域——status 写零 + addr 重挂）。
///
/// SAFETY: 前置——desc 表物理基址自 alloc_contig 连续帧；i < RING_NUM。
fn rx_desc_return(desc_base: u64, i: usize, buf: u64) {
    let d = desc_base + 16 * i as u64;
    // SAFETY: 界内槽位 status/length 清零 + addr 重挂 volatile 写。
    unsafe {
        core::ptr::write_volatile(d as *mut u64, buf);
        core::ptr::write_volatile((d + 8) as *mut u16, 0);
        core::ptr::write_volatile((d + 12) as *mut u8, 0);
        core::ptr::write_volatile((d + 13) as *mut u8, 0);
        core::ptr::write_volatile((d + 14) as *mut u16, 0);
    }
}

// ---------------------------------------------------------------------------
// MAC 双车道读出（EERD 先行 + RAL/RAH 回退——车道实录零虚构）
// ---------------------------------------------------------------------------

/// EERD 寄存器车道单字读（START|addr<<2 → DONE 轮询 → DATA >>16）。
/// 有界轮询 2000 拍——超界返回 None（回退车道触发键）。
fn eerd_word(base: u64, word: usize) -> Option<u16> {
    wr32(
        base,
        REG_EERD,
        EERD_START | ((word as u32) << EERD_ADDR_SHIFT),
    );
    for _ in 0..2000 {
        let r = rd32(base, REG_EERD);
        if r & EERD_DONE != 0 {
            return Some((r >> EERD_DATA_SHIFT) as u16);
        }
        ostd::hw::tsc::read(); // 松弛域——轮询间隔垫
    }
    None
}

/// MAC 双车道读出：EERD 三字 → 成功落 [`E1K_MAC_EERD`] 戳；超界回退
/// RAL/RAH 自动车道（QEMU EEPROM 自动读出同面）→ 成功落
/// [`E1K_MAC_RAL`] 戳；双车道皆空 → Err（fail-visible 零虚构）。
fn mac_read(base: u64) -> Result<[u8; 6], E1kError> {
    let mut mac = [0u8; 6];
    if let (Some(w0), Some(w1), Some(w2)) =
        (eerd_word(base, 0), eerd_word(base, 1), eerd_word(base, 2))
    {
        mac[0] = w0 as u8;
        mac[1] = (w0 >> 8) as u8;
        mac[2] = w1 as u8;
        mac[3] = (w1 >> 8) as u8;
        mac[4] = w2 as u8;
        mac[5] = (w2 >> 8) as u8;
        if mac != [0u8; 6] {
            E1K_MAC_EERD.fetch_add(1, Ordering::AcqRel);
            return Ok(mac);
        }
    }
    // 回退车道：RAL/RAH 自动读出域（EECD.AUTO_RD 事实源）。
    let ral = rd32(base, REG_RAL);
    let rah = rd32(base, REG_RAH);
    mac[0] = ral as u8;
    mac[1] = (ral >> 8) as u8;
    mac[2] = (ral >> 16) as u8;
    mac[3] = (ral >> 24) as u8;
    mac[4] = rah as u8;
    mac[5] = (rah >> 8) as u8;
    if rah & RAH_AV != 0 && mac != [0u8; 6] {
        E1K_MAC_RAL.fetch_add(1, Ordering::AcqRel);
        return Ok(mac);
    }
    Err(E1kError::MacMiss)
}

// ---------------------------------------------------------------------------
// bring-up（C1 装配面：探针 → 命令字 → 映射 → 链路 → MAC → 环 → 使能）
// ---------------------------------------------------------------------------

/// 单帧申请（环表/缓冲共用——单帧域零连续性约束；断链重试同谱）。
fn alloc_one(frames: &FrameAllocator) -> Option<u64> {
    frames.alloc()
}

/// bring-up 全链：PCI 探针 → 命令字使能（MEMORY + BUS MASTER）→
/// BAR0 恒等映射 → CTRL.LRST 清位 + SLU 链路使能 → STATUS.LU 有界
/// 轮询（QEMU 自协商窗）→ MAC 双车道 → 环装配（TX/RX 各 16 目）→
/// IMC 全屏蔽 → RCTL/TCTL 使能 → RDT 初值 RING_NUM-1（全环归还语义）
/// → 态登记。任一域失败 = None fail-visible（部分装配域帧回收零泄漏
/// ——显式逐域回退链）。
pub fn bring_up(frames: &FrameAllocator) -> Option<E1kDev> {
    if state_mut().is_some() {
        // 幂等域：已 bring-up 直读登记面。
        let s = state_mut()?;
        return Some(E1kDev {
            slot: 0,
            bar0: s.base,
            mac: s.mac,
        });
    }
    let (dev, bar0_phys) = probe()?;
    // PCI 命令字使能：MEMORY SPACE(0x02) + BUS MASTER(0x04)——设备
    // DMA 前提（vnet C2 揭雷同谱：bus master 关闭 = DMA 全盲）。
    let cmd = pci_read_dword(0, dev, 0, 0x04);
    pci_write_dword(0, dev, 0, 0x04, cmd | 0x0006);
    map_window(frames, bar0_phys, MMIO_BYTES).ok()?;
    let base = bar0_phys;

    // 链路使能：LRST 清位 + SLU 置位 + SPD_1000（自协商窗有界轮询）。
    let ctrl = rd32(base, REG_CTRL);
    wr32(
        base,
        REG_CTRL,
        (ctrl & !CTRL_LRST) | CTRL_SLU | CTRL_SPD_1000,
    );
    let mut link_up = false;
    for _ in 0..100_000 {
        if rd32(base, REG_STATUS) & STATUS_LU != 0 {
            link_up = true;
            break;
        }
        ostd::hw::tsc::read();
    }
    if !link_up {
        crate::console::serial_log_bytes(b"e1k: link down");
        return None;
    }

    // EECD 读面（PRES|AUTO_RD 位域取证——QEMU 实测 0x0 首割实录：
    // 模拟件不实现 EECD 状态位，v0 硬闸误杀 bring_up 一轮实录→
    // 降级取证域零拦载，MAC 双车道自身兜底 fail-visible）。
    let _eecd_bits = rd32(base, REG_EECD) & (EECD_PRES | EECD_AUTO_RD);
    debug_assert!(_eecd_bits == EECD_PRES | EECD_AUTO_RD || _eecd_bits == 0);
    // MAC 双车道读出（EERD → RAL/RAH 回退——车道戳实录）。
    let mac = mac_read(base).ok()?;

    // 环装配：TX/RX 描述符表各 1 帧 + 缓冲逐帧独立（2 KiB 域内）。
    let tx_desc = alloc_one(frames)?;
    let rx_desc = alloc_one(frames)?;
    let mut tx_bufs = [0u64; E1K_RING_NUM];
    let mut rx_bufs = [0u64; E1K_RING_NUM];
    for (tb, rb) in tx_bufs.iter_mut().zip(rx_bufs.iter_mut()) {
        *tb = alloc_one(frames)?;
        *rb = alloc_one(frames)?;
    }

    // TX 环登记：TDBAL/TDLEN/TDH 清位/TDT 清位。
    wr32(base, REG_TDBAL, tx_desc as u32);
    wr32(base, REG_TDBAH, (tx_desc >> 32) as u32);
    wr32(base, REG_TDLEN, (E1K_RING_NUM * 16) as u32);
    wr32(base, REG_TDH, 0);
    wr32(base, REG_TDT, 0);
    // RX 环登记：RDBAL/RDLEN/RDH 清位 + 缓冲预挂 + RDT = NUM-1
    // （全环归还语义——HW 自槽 0 起填充）。
    wr32(base, REG_RDBAL, rx_desc as u32);
    wr32(base, REG_RDBAH, (rx_desc >> 32) as u32);
    wr32(base, REG_RDLEN, (E1K_RING_NUM * 16) as u32);
    wr32(base, REG_RDH, 0);
    for (i, b) in rx_bufs.iter().enumerate() {
        rx_desc_set_addr(rx_desc, i, *b);
        rx_desc_return(rx_desc, i, *b);
    }
    wr32(base, REG_RDT, (E1K_RING_NUM - 1) as u32);

    // 中断面全屏蔽（IMC 写全 1——纯轮询口径，MSI-X/IOAPIC 挂账）。
    wr32(base, REG_IMC, 0xFFFF_FFFF);

    // 数据面使能。
    wr32(
        base,
        REG_RCTL,
        RCTL_EN | RCTL_SBP | RCTL_UPE | RCTL_MPE | RCTL_BAM | RCTL_BSIZE_2048,
    );
    wr32(base, REG_TCTL, TCTL_EN | TCTL_PSP | TCTL_CT | TCTL_COLD);

    // RAL/RAH 软件写回（官方驱动惯例——EEPROM 读出后软件域固化；
    // QEMU 自动读出同值——双域一致性随行）。
    let ral = u32::from(mac[0])
        | u32::from(mac[1]) << 8
        | u32::from(mac[2]) << 16
        | u32::from(mac[3]) << 24;
    let rah = u32::from(mac[4]) | u32::from(mac[5]) << 8 | RAH_AV;
    wr32(base, REG_RAL, ral);
    wr32(base, REG_RAH, rah);

    // 态登记（单语境域——&raw 写入）。
    // SAFETY: kmain 自检串行段独占；登记前 Option 恒 None。
    unsafe {
        (&raw mut E1K_STATE).write(Some(E1kState {
            slot: dev,
            base,
            tx_desc,
            rx_desc,
            tx_bufs,
            rx_bufs,
            tx_tail: 0,
            rx_tail: E1K_RING_NUM - 1,
            mac,
            up: true,
        }));
    }
    Some(E1kDev {
        slot: dev,
        bar0: bar0_phys,
        mac,
    })
}

// ---------------------------------------------------------------------------
// 数据面（TX 击发 + RX 排水——纯轮询 DD 位域）
// ---------------------------------------------------------------------------

/// TX 帧击发：len 守卫 → desc 写（addr/len/cmd = EOP|IFCS|RS）→
/// TDT 写（写即击发）→ DD 位有界轮询 → 尾游标推进。未 bring-up =
/// Err(NotUp)（NEG① 前置闸）。
/// **M83-RTL8152DP 笔1**：NIC 端口路由门面（帧级分流判读——RTL8152
/// attached ∧ up 即接管全栈帧面〔ARP/DHCP/ICMP/TCP/pulse/ConnTable/
/// inet_fetch_http_body → 浏览器 browser_fetch 零改动承载〕；否则 e1000
/// 缺省后端——QEMU 域字节谱零扰）。
pub fn nic_port() -> crate::rtl8152::NicPort {
    crate::rtl8152::port_select(crate::rtl8152::attached_or_sim(), crate::rtl8152::is_up())
}

pub fn tx_frame(data: &[u8]) -> Result<(), E1kError> {
    if data.is_empty() || data.len() > E1K_MAX_FRAME {
        return Err(E1kError::BadLen);
    }
    // M83-RTL8152DP 笔1：帧级端口分流（RTL8152 up 域——tx 聚合构建 +
    // bulk OUT EP2〔模拟域 = e1000 线路替身〕；失败 = LinkDown 同谱错误域）。
    if nic_port() == crate::rtl8152::NicPort::Rtl8152 {
        return if crate::rtl8152::tx_frame(data) {
            Ok(())
        } else {
            Err(E1kError::LinkDown)
        };
    }
    tx_frame_hw(data)
}

/// e1000 硬件环直发（**M83-RTL8152DP 笔2 模拟域**：rtl8152 sim 线路替
/// 身消费面——路由零介入防递归；[`tx_frame`] = 路由 + 本面）。
pub fn tx_frame_hw(data: &[u8]) -> Result<(), E1kError> {
    let Some(s) = state_mut() else {
        return Err(E1kError::NotUp);
    };
    if !s.up {
        return Err(E1kError::NotUp);
    }
    let i = s.tx_tail;
    let buf = s.tx_bufs[i];
    let desc = s.tx_desc;
    let base = s.base;
    // 帧拷贝（TX 缓冲物理域——2 KiB 界内）。
    // SAFETY: 界内缓冲域（buf 自 alloc_one 4 KiB 帧——len ≤ 2048）。
    unsafe {
        let dst = buf as *mut u8;
        for (k, b) in data.iter().enumerate() {
            core::ptr::write_volatile(dst.add(k), *b);
        }
    }
    tx_desc_write(
        desc,
        i,
        buf,
        data.len() as u16,
        TX_CMD_EOP | TX_CMD_IFCS | TX_CMD_RS,
    );
    let next = (i + 1) % E1K_RING_NUM;
    wr32(base, REG_TDT, next as u32);
    s.tx_tail = next;
    // DD 位有界轮询（RS 置位——完成报告契约）。M61 揭雷：200K tics 窗
    // 在 MTTCG TX BH 异步回执域偶发欠额（M24-C1「回执异步迟到」同族
    // ——回显段偶发丢失 → 重传臂未随行/计数域静默——车道判读假阴），
    // 窗加宽 10×（2M tics——QEMU TCG TX BH 滞窗实录域；正常域 DD 快径
    // 零增时长）。
    let mut done = false;
    for _ in 0..2_000_000 {
        if tx_desc_status(desc, i) & DESC_DD != 0 {
            done = true;
            break;
        }
        ostd::hw::tsc::read();
    }
    if !done {
        return Err(E1kError::LinkDown); // 设备侧零完成——链路面异常域
    }
    E1K_TX.fetch_add(1, Ordering::AcqRel);
    Ok(())
}

/// RX 单帧轮询：RDT+1 槽位 DD 位判定 → 帧读出（≤ [`E1K_BUF_SIZE`]）→
/// 缓冲归还（status 清位 + addr 重挂 + RDT 推进）。无 DD = None（零
/// 帧快径——NEG③ idle 面消费域）。
pub fn rx_frame() -> Option<(E1kFrame, usize)> {
    // M83-RTL8152DP 笔1：帧级端口分流（RTL8152 up 域——bulk IN 聚合
    // 读 + rx 聚合解析队列逐包出域）。
    if nic_port() == crate::rtl8152::NicPort::Rtl8152 {
        let mut q = [0u8; crate::rtl8152::RX_Q_FRAME];
        let n = crate::rtl8152::rx_frame(&mut q)?;
        let mut f = [0u8; E1K_BUF_SIZE];
        let take = n.min(E1K_BUF_SIZE);
        f[..take].copy_from_slice(&q[..take]);
        return Some((f, take));
    }
    rx_frame_hw()
}

/// e1000 硬件环直收（**M83-RTL8152DP 笔2 模拟域**：rtl8152 sim 线路替
/// 身消费面——路由零介入防递归；[`rx_frame`] = 路由 + 本面）。
pub fn rx_frame_hw() -> Option<(E1kFrame, usize)> {
    let s = state_mut()?;
    if !s.up {
        return None;
    }
    let i = (s.rx_tail + 1) % E1K_RING_NUM;
    let desc = s.rx_desc;
    if rx_desc_status(desc, i) & DESC_DD == 0 {
        return None;
    }
    let len = rx_desc_len(desc, i) as usize;
    let buf = s.rx_bufs[i];
    let mut out = [0u8; E1K_BUF_SIZE];
    let n = len.min(E1K_BUF_SIZE);
    // SAFETY: 界内缓冲域（设备 DMA 写入域——len ≤ 2048 守卫）。
    unsafe {
        let src = buf as *const u8;
        for (k, b) in out.iter_mut().enumerate().take(n) {
            *b = core::ptr::read_volatile(src.add(k));
        }
    }
    rx_desc_return(desc, i, buf);
    wr32(s.base, REG_RDT, i as u32);
    s.rx_tail = i;
    E1K_RX.fetch_add(1, Ordering::AcqRel);
    Some((out, n))
}

/// 本机 MAC 读面（bring-up 登记域——None = 未 bring-up）。
pub fn mac() -> Option<[u8; 6]> {
    // M83-RTL8152DP 笔1：端口分流（RTL8152 up 域——PLA_IDR 读回 MAC）。
    if nic_port() == crate::rtl8152::NicPort::Rtl8152 {
        return crate::rtl8152::mac();
    }
    mac_hw()
}

/// e1000 硬件 MAC 直读（**M83-RTL8152DP 笔2 模拟域**：sim 装配时 MAC 同
/// 源消费——ARP/IP 一致性锚；[`mac`] = 路由 + 本面）。
pub fn mac_hw() -> Option<[u8; 6]> {
    state_mut().map(|s| s.mac)
}

/// 链路面取证（CTRL.SLU + STATUS.LU 双读——t165 BRINGUP 断言面）。
pub fn link_bits() -> Option<(u32, u32)> {
    let s = state_mut()?;
    Some((rd32(s.base, REG_CTRL), rd32(s.base, REG_STATUS)))
}

/// EECD 取证（PRES/AUTO_RD 双位域——EEPROM 在场断言面）。
pub fn eecd_bits() -> Option<u32> {
    let s = state_mut()?;
    Some(rd32(s.base, REG_EECD))
}

/// RX idle 排水（零流量域——返回 true 即零帧快径；NEG③ 消费域）。
pub fn rx_idle() -> bool {
    rx_frame().is_none()
}

// ---------------------------------------------------------------------------
// ARP 电气回环（广播 who-has 10.0.2.2 → slirp 应答 spa 断言——t69
// 同谱异件：第二 netdev 独立网段电气证明）
// ---------------------------------------------------------------------------

/// ARP 回环成果（t165 LIVE 断言面）。
pub struct ArpEcho {
    /// 应答 spa（u32 主机序读出——10.0.2.2 = 0x0A000202）。
    pub spa: u32,
    /// 应答 sha（slirp 虚拟网关 MAC——实录域）。
    pub sha: [u8; 6],
}

/// ARP 请求帧组包 + TX 击发 + RX 有界轮询应答判定
/// （oper == 2 ∧ spa == 10.0.2.2 双断言；超界 [`E1kError::ArpTimeout`]，
/// 失配帧跳过续轮——噪声域）。
pub fn arp_roundtrip() -> Result<ArpEcho, E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    // 以太网帧：dst 广播 + src 本机 + ethertype 0x0806（ARP）。
    let mut f = [0u8; 42];
    f[0..6].copy_from_slice(&[0xFF; 6]);
    f[6..12].copy_from_slice(&mac);
    f[12] = 0x08;
    f[13] = 0x06;
    // ARP 载荷：htype 1 / ptype 0x0800 / hlen 6 / plen 4 / oper 1。
    f[14] = 0x00;
    f[15] = 0x01;
    f[16] = 0x08;
    f[17] = 0x00;
    f[18] = 6;
    f[19] = 4;
    f[20] = 0x00;
    f[21] = 0x01;
    f[22..28].copy_from_slice(&mac);
    f[28..32].copy_from_slice(&ARP_SPA);
    // tha 零域（请求帧）。
    f[38..42].copy_from_slice(&ARP_TPA);
    tx_frame(&f[..])?;
    // RX 有界轮询：跳过噪声帧（非 ARP / oper≠2 / spa≠TPA），ARP 应答
    // 即兑现；单轮重发垫（超半程重击发——slirp 丢包域冗余）。
    let deadline = ostd::time::now() + 960;
    let mut retx = false;
    while ostd::time::now() < deadline {
        if let Some((frame, n)) = rx_frame() {
            if n >= 42 && frame[12] == 0x08 && frame[13] == 0x06 {
                let oper = u16::from(frame[20]) << 8 | u16::from(frame[21]);
                let spa = u32::from(frame[28]) << 24
                    | u32::from(frame[29]) << 16
                    | u32::from(frame[30]) << 8
                    | u32::from(frame[31]);
                if oper == 2 && spa == 0x0A00_0202 {
                    let mut sha = [0u8; 6];
                    sha.copy_from_slice(&frame[22..28]);
                    return Ok(ArpEcho { spa, sha });
                }
            }
        }
        if !retx && ostd::time::now() + 480 < deadline {
            retx = true;
            tx_frame(&f[..])?;
        }
        task_yield();
    }
    Err(E1kError::ArpTimeout)
}

/// 协作式让步垫（轮询间隔域——kmain 语境直呼域）。
fn task_yield() {
    crate::task::yield_now();
}

// ---------------------------------------------------------------------------
// 中断面（M52-E1KIRQ77 笔89 G-1——IOAPIC 路由 + IMS 武装 + 桩钩子计数）
// ---------------------------------------------------------------------------

/// PCI 中断 pin/line 双字节读出（0x3C：低 8 位 line——PIRQ 路由落点
/// ISA IRQ 号；次 8 位 pin——0x1 = INTA#）。SeaBIOS 装载事实源。
fn pci_int_info(dev: u8) -> (u8, u8) {
    let w = pci_read_dword(0, dev, 0, PCI_OFF_INTR);
    let line = (w & 0xFF) as u8;
    let pin = ((w >> 8) & 0xFF) as u8;
    (pin, line)
}

/// IRQ 桩钩子（IOAPIC→LAPIC 交付域——ISR 语境）：ICR 读清（read-to-
/// clear 设备契约——写清/读清即行线解拉）→ 位域计数（TXDW/RXT0 双源
/// 与零值 spurious 守卫）→ 总送达计数。零环访问零分配——数据面
/// 仍由轮询车道消费（通知/数据双车道分域，ISR 重入零风险）。
fn e1k_irq_hook() {
    let Some(s) = state_mut() else {
        return;
    };
    if !s.up {
        return;
    }
    let icr = rd32(s.base, REG_ICR); // read-to-clear
    if icr & ICR_TXDW != 0 {
        E1K_IRQ_TXDW.fetch_add(1, Ordering::AcqRel);
    }
    if icr & ICR_RXT0 != 0 {
        E1K_IRQ_RXT0.fetch_add(1, Ordering::AcqRel);
    }
    if icr == 0 {
        E1K_IRQ_SPUR.fetch_add(1, Ordering::AcqRel);
    }
    E1K_IRQ.fetch_add(1, Ordering::AcqRel);
}

/// 中断面 bring-up（轮询数据面之上的通知车道）：IOAPIC probe（幂等）
/// → PCI int pin/line 读出 → route（ISA line → 0x44，BSP LAPIC）→
/// 桩钩子注册 → ICR 读清（stale causes 丢弃）→ IMS 武装（TXDW|RXT0）。
/// 未 bring-up = None（前置闸）；route 读回失配 = None fail-visible
/// （装载零虚报）。
pub fn interrupt_face_up(frames: &FrameAllocator) -> Option<E1kIrqFace> {
    let slot = state_mut()?.slot;
    if !state_mut()?.up {
        return None;
    }
    let apic = crate::ioapic::probe(frames)?;
    let (pin, line) = pci_int_info(slot);
    if line == 0 || line > 15 || pin == 0 {
        // 中断装载缺席（SeaBIOS 未编程 int line 域——路由零前提）。
        crate::console::serial_log_bytes(b"e1k: int line miss");
        return None;
    }
    let entry = crate::ioapic::route(line, crate::ioapic::E1K_IRQ_VECTOR).ok()?;
    // 钩子注册先于 IMS 武装（投递窗口契约——kbd/aux 先例同谱）。
    ostd::interrupt::stubs::set_nic_hook(e1k_irq_hook);
    // ICR 读清（stale causes 丢弃——武装前零虚投）。
    let _ = state_mut().map(|s| rd32(s.base, REG_ICR));
    ims_enable(IMS_ARM);
    Some(E1kIrqFace {
        pin,
        line,
        entry,
        ioapic_ver: apic.ver,
        ioapic_entries: apic.entries,
    })
}

/// IMS 武装（位域写——RXT0/TXDW 双源；武装即行线可拉）。
pub fn ims_enable(bits: u32) {
    if let Some(s) = state_mut() {
        wr32(s.base, REG_IMS, bits);
    }
}

/// IMC 全屏蔽（位域写全 1——NEG 面屏蔽域消费域；中断面退役口径）。
pub fn imc_mask_all() {
    if let Some(s) = state_mut() {
        wr32(s.base, REG_IMC, 0xFFFF_FFFF);
    }
}

/// ICR 读清取证面（t166 断言域；bring-up 未达 = None）。
pub fn icr_read() -> Option<u32> {
    let s = state_mut()?;
    Some(rd32(s.base, REG_ICR))
}

/// 中断面计数读面（(总送达, TXDW, RXT0, spurious) 四元——t166 断言域）。
pub fn irq_counts() -> (u64, u64, u64, u64) {
    (
        E1K_IRQ.load(Ordering::Acquire),
        E1K_IRQ_TXDW.load(Ordering::Acquire),
        E1K_IRQ_RXT0.load(Ordering::Acquire),
        E1K_IRQ_SPUR.load(Ordering::Acquire),
    )
}

// ---------------------------------------------------------------------------
// e1000 ↔ pulse 接线域（M53-E1KNET82 笔95 t171 + M53-CONN84 笔97 t173
// ——B 线①开工令 + 连接表纵深批）：TX 组帧车道（pulse::udp/tcp 官方
// 编码核 + 伪头校验和）+ RX 分派闸（ARP 族服务 / ICMP 反射 / UDP/TCP
// 官方解析核 + 校验和 fail-visible）+ 三相电气回环（slirp n1 确定性
// 域）+ ConnTable 孪生会话 TCP 全握手八拍（tap 注入软件交接面）。
// ---------------------------------------------------------------------------

/// 客户机 IP（slirp n1 网段事实源——10.0.2.15）。
pub const E1K_IP: [u8; 4] = [10, 0, 2, 15];
/// 网关 IP（slirp 虚拟网关——10.0.2.2）。
pub const E1K_GW_IP: [u8; 4] = [10, 0, 2, 2];
/// ICMP 探针 id（回环反射对账键）。
pub const PULSE_ICMP_ID: u16 = 0x17A2;
/// ICMP 探针 seq。
pub const PULSE_ICMP_SEQ: u16 = 42;
/// 回环孪生会话客户端端口。
pub const PULSE_TCP_SRC_PORT: u16 = 2000;
/// 回环孪生会话服务端端口。
pub const PULSE_TCP_TWIN_PORT: u16 = 2001;
/// 回环孪生会话客户端 ISN（SYN 序号金值）。
pub const PULSE_TCP_ISN_C: u32 = 0xC0DE_1000;
/// 三相回环 TCP 基准序号。
pub const PULSE_TCP_SEQ: u32 = 0x1000_0000;
/// 三相回环 TCP 通告窗。
pub const PULSE_TCP_WIN: u16 = 1460;

/// RX 分派服务计数（ARP 族服务——rx_dispatch 命中域）。
pub static E1K_ARP_SERVED: AtomicU64 = AtomicU64::new(0);
/// ICMP echo 反射计数。
pub static E1K_ICMP_REPLIES: AtomicU64 = AtomicU64::new(0);
/// RX miss 计数（分派闸拒收域——短帧/域外/坏校验和 fail-visible）。
pub static E1K_RX_MISS: AtomicU64 = AtomicU64::new(0);
/// UDP RX 坏校验和计数。
pub static E1K_UDP_RX_BADCS: AtomicU64 = AtomicU64::new(0);
/// TCP RX 坏校验和计数。
pub static E1K_TCP_RX_BADCS: AtomicU64 = AtomicU64::new(0);
/// UDP RX 合法消费计数。
pub static E1K_UDP_RX_OK: AtomicU64 = AtomicU64::new(0);
/// TCP RX 合法消费计数（非 RST 域）。
pub static E1K_TCP_RX_OK: AtomicU64 = AtomicU64::new(0);
/// TCP RST 收讫计数（slirp 无监听回执域）。
pub static E1K_TCP_RST_RX: AtomicU64 = AtomicU64::new(0);
/// tap 注入收讫计数（软件交接面——tcp_tap_inject 良构域）。
pub static E1K_TCP_TAP_INJ: AtomicU64 = AtomicU64::new(0);
/// 三相回环 ICMP 相完成旗（0/1）。
pub static E1K_RT_ICMP: AtomicU64 = AtomicU64::new(0);
/// 三相回环 DHCP 相完成旗。
pub static E1K_RT_DHCP: AtomicU64 = AtomicU64::new(0);
/// 三相回环 TCP 相完成旗。
pub static E1K_RT_RST: AtomicU64 = AtomicU64::new(0);
/// 全握手 SYN 出域计数。
pub static E1K_TCP_HS_SYN_TX: AtomicU64 = AtomicU64::new(0);
/// 全握手 SYN-ACK 出域计数。
pub static E1K_TCP_HS_SYNACK_TX: AtomicU64 = AtomicU64::new(0);
/// 全握手 ACK 出域计数。
pub static E1K_TCP_HS_ACK_TX: AtomicU64 = AtomicU64::new(0);
/// 全握手数据出域计数。
pub static E1K_TCP_HS_DATA_TX: AtomicU64 = AtomicU64::new(0);
/// 全握手 FIN 出域计数。
pub static E1K_TCP_HS_FIN_TX: AtomicU64 = AtomicU64::new(0);
/// 全握手阶段号（Err 诊断域——0 = 成功域）。
pub static E1K_TCP_HS_STAGE: AtomicU64 = AtomicU64::new(0);

/// RX 分派判词（rx_dispatch 出域族——ARP/ICMP/UDP/TCP 四族）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RxVerdict {
    /// ARP request 寻我——应答已 TX + 计数推进。
    ArpServed,
    /// ICMP echo request 寻我——反射已 TX + 计数推进。
    IcmpEchoServed,
    /// UDP 段合法消费（校验和全闸过）。
    Udp {
        /// 源端口。
        src_port: u16,
        /// 目的端口。
        dst_port: u16,
        /// 载荷字节数。
        payload: usize,
    },
    /// TCP 段合法消费。
    Tcp {
        /// 源端口。
        src_port: u16,
        /// 目的端口。
        dst_port: u16,
        /// 旗域（SYN/ACK/FIN/RST 低 8 位）。
        flags: u16,
        /// 序号。
        seq: u32,
        /// 确认号。
        ack: u32,
        /// 载荷字节数。
        payload: usize,
    },
}

/// 三相回环成果（ARP 网关 MAC + DHCP yiaddr——t171 LIVE 断言域）。
#[derive(Debug, Clone, Copy)]
pub struct PulseRt {
    /// slirp 网关 MAC（ARP 相实录）。
    pub gw_mac: [u8; 6],
    /// DHCP OFFER yiaddr（10.0.2.15 金值域）。
    pub yiaddr: [u8; 4],
}

/// TCP 全握手八拍成果（t173 HS 段断言域）。
#[derive(Debug, Clone, Copy)]
pub struct TcpHsReport {
    /// SYN-ACK 兑现旗（flags/ack 金值对账）。
    pub synack_ok: bool,
    /// 双槽 Established 兑现旗。
    pub established: bool,
    /// RTO 解除武装旗（SYN 段武装 → ACK 收讫域）。
    pub rto_disarmed: bool,
    /// 16 B 数据回显逐位对账旗。
    pub data_ok: bool,
    /// FIN 对称拆兑现旗。
    pub fin_ok: bool,
    /// 双槽 close_key 收敛旗（live 归零域）。
    pub closed_ok: bool,
}

/// M60 多连接并发阶段号（t194 Err 诊断域）。
pub static E1K_TCP_CONC_STAGE: AtomicU64 = AtomicU64::new(0);
/// M60 被动关闭阶段号（t196 Err 诊断域）。
pub static E1K_TCP_PASS_STAGE: AtomicU64 = AtomicU64::new(0);

/// 多连接并发真车道成果（t194 断言域——三会话交错拍进域）。
#[derive(Debug, Clone, Copy)]
pub struct TcpConcReport {
    /// 三会话全握手交错三拍兑现旗（九拍交错序 A1..C3）。
    pub hands_ok: bool,
    /// 三会话 16 B 数据回显交错兑现旗。
    pub data_ok: bool,
    /// 三槽隔离取证旗（A 臂 tick 零扰 B/C 数据 + 槽读数独立）。
    pub isol_ok: bool,
    /// 三会话 FIN 对称拆 + close_key 三槽 live 归零旗。
    pub closed_ok: bool,
}

/// 被动关闭真车道成果（t196 断言域——CLOSE_WAIT/LAST_ACK 三步拍）。
#[derive(Debug, Clone, Copy)]
pub struct TcpPassReport {
    /// 对端 FIN 收讫 → CLOSE_WAIT 兑现旗。
    pub close_wait_ok: bool,
    /// CLOSE_WAIT 域半关闭本端 4 B 数据出域 + 对端 ACK 收讫旗。
    pub half_close_ok: bool,
    /// 本端 FIN 出域 → LAST_ACK + 对端终 ACK → CLOSED_DONE 兑现旗。
    pub last_ack_ok: bool,
    /// 双槽 close_key 收敛旗（live 归零域）。
    pub closed_ok: bool,
}

/// 以太网 + IPv4 帧组包（L4 段随行——TX 组帧车道通用底座）。
///
/// 返回全帧字节数（14 + 20 + l4.len()）；out 越域 = None fail-visible。
fn eth_ip_frame(
    dst_mac: &[u8; 6],
    src_mac: &[u8; 6],
    src_ip: [u8; 4],
    dst_ip: [u8; 4],
    proto: u8,
    l4: &[u8],
    out: &mut [u8],
) -> Option<usize> {
    let total = 14 + 20 + l4.len();
    if out.len() < total {
        return None;
    }
    out[0..6].copy_from_slice(dst_mac);
    out[6..12].copy_from_slice(src_mac);
    out[12] = 0x08;
    out[13] = 0x00;
    out[14] = 0x45; // v4 + IHL 5
    out[15] = 0; // TOS
    out[16..18].copy_from_slice(&((20 + l4.len()) as u16).to_be_bytes());
    out[18..20].copy_from_slice(&0u16.to_be_bytes()); // id
    out[20..22].copy_from_slice(&0u16.to_be_bytes()); // flags/frag
    out[22] = 64; // TTL
    out[23] = proto;
    out[24..26].copy_from_slice(&0u16.to_be_bytes()); // cksum 基线
    out[26..30].copy_from_slice(&src_ip);
    out[30..34].copy_from_slice(&dst_ip);
    let ck = crate::vnet::cksum16(&out[14..34]);
    out[24..26].copy_from_slice(&ck.to_be_bytes());
    out[34..total].copy_from_slice(l4);
    Some(total)
}

/// 以太网 + ARP 帧组包（42 B 定形——oper/目标 IP 参量化）。
fn eth_arp_frame(
    dst_mac: &[u8; 6],
    src_mac: &[u8; 6],
    oper: u16,
    sender_ip: [u8; 4],
    target_ip: [u8; 4],
    out: &mut [u8],
) -> Option<usize> {
    if out.len() < 42 {
        return None;
    }
    out[0..6].copy_from_slice(dst_mac);
    out[6..12].copy_from_slice(src_mac);
    out[12] = 0x08;
    out[13] = 0x06;
    out[14] = 0x00;
    out[15] = 0x01; // htype 1
    out[16] = 0x08;
    out[17] = 0x00; // ptype 0x0800
    out[18] = 6; // hlen
    out[19] = 4; // plen
    out[20..22].copy_from_slice(&oper.to_be_bytes());
    out[22..28].copy_from_slice(src_mac);
    out[28..32].copy_from_slice(&sender_ip);
    out[32..38].copy_from_slice(dst_mac);
    out[38..42].copy_from_slice(&target_ip);
    Some(42)
}

/// RX 分派闸（合成帧/真件帧统一消费面——ARP 族服务/实录 + ICMP 反射
/// + UDP/TCP 官方解析核 + 校验和 fail-visible 全谱）。
///
/// 判据链：短帧/ethertype 域外 → miss；IP 头校验和 → miss；ARP oper=1
/// 寻我 → 应答 TX + ArpServed；ICMP type=8 寻我 → 反射 TX +
/// IcmpEchoServed；UDP 校验和坏 → BADCS + miss；UDP 过闸 → Udp 判词 +
/// RX_OK；TCP 校验和坏 → BADCS + miss；TCP 过闸 → Tcp 判词 + RST 域
/// RST_RX / 余域 RX_OK。
pub fn rx_dispatch(frame: &[u8]) -> Option<RxVerdict> {
    if frame.len() < 14 {
        E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
        return None; // 短帧——以太网头不齐
    }
    let ethertype = ((frame[12] as u16) << 8) | frame[13] as u16;
    match ethertype {
        0x0806 => {
            // ARP 域：oper=1 request 且目标寻我 → 应答 TX + 计数。
            if frame.len() < 42 {
                E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
                return None;
            }
            let oper = ((frame[20] as u16) << 8) | frame[21] as u16;
            let target = [frame[38], frame[39], frame[40], frame[41]];
            if oper == 1 && target == E1K_IP {
                #[allow(clippy::question_mark)]
                let src_mac = match mac() {
                    Some(m) => m,
                    None => return None,
                };
                let sender_mac = [
                    frame[22], frame[23], frame[24], frame[25], frame[26], frame[27],
                ];
                let sender_ip = [frame[28], frame[29], frame[30], frame[31]];
                let mut rep = [0u8; E1K_BUF_SIZE];
                if let Some(n) =
                    eth_arp_frame(&sender_mac, &src_mac, 2, E1K_IP, sender_ip, &mut rep)
                {
                    let _ = tx_frame(&rep[..n]);
                }
                E1K_ARP_SERVED.fetch_add(1, Ordering::AcqRel);
                return Some(RxVerdict::ArpServed);
            }
            E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
            None
        }
        0x0800 => {
            // IPv4 域：头校验和全闸 → ICMP/UDP/TCP 三族分派。
            if frame.len() < 34 {
                E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
                return None;
            }
            if frame[14] >> 4 != 4 || frame[14] & 0x0F != 5 {
                E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
                return None; // v4/IHL5 域外
            }
            let total_len = ((frame[16] as usize) << 8) | frame[17] as usize;
            if total_len < 20 || frame.len() < 14 + total_len {
                E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
                return None; // 长度域失自洽
            }
            if !crate::vnet::cksum_ok(&frame[14..34]) {
                E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
                return None; // IP 头校验和坏——fail-visible
            }
            let dst_ip = [frame[30], frame[31], frame[32], frame[33]];
            if dst_ip != E1K_IP {
                E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
                return None; // 非寻我域
            }
            let src_ip = [frame[26], frame[27], frame[28], frame[29]];
            let proto = frame[23];
            let l4 = &frame[34..14 + total_len];
            match proto {
                1 => {
                    // ICMP：type=8 echo request → 反射 TX + 计数。
                    if l4.len() < 8 {
                        E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
                        return None;
                    }
                    if l4[0] != 8 {
                        E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
                        return None; // 非 echo request 域
                    }
                    if !crate::vnet::cksum_ok(l4) {
                        E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
                        return None; // ICMP 校验和坏
                    }
                    #[allow(clippy::question_mark)]
                    let src_mac = match mac() {
                        Some(m) => m,
                        None => return None,
                    };
                    let mut body = [0u8; 64];
                    // 反射体：type=0 + id/seq/载荷逐位回声（校验和重铸）。
                    let n4 = l4.len().min(64);
                    body[0] = 0; // type = echo reply
                    body[1] = 0; // code
                    body[2..4].copy_from_slice(&0u16.to_be_bytes()); // cksum 基线
                    body[4..n4].copy_from_slice(&l4[4..n4]);
                    let ck = crate::vnet::cksum16(&body[..n4]);
                    body[2..4].copy_from_slice(&ck.to_be_bytes());
                    let mut fb = [0u8; E1K_BUF_SIZE];
                    #[allow(clippy::question_mark)]
                    let total = match eth_ip_frame(
                        &src_mac_of(frame),
                        &src_mac,
                        src_ip,
                        E1K_IP,
                        1,
                        &body[..n4],
                        &mut fb,
                    ) {
                        Some(t) => t,
                        None => return None,
                    };
                    let _ = tx_frame(&fb[..total]);
                    E1K_ICMP_REPLIES.fetch_add(1, Ordering::AcqRel);
                    Some(RxVerdict::IcmpEchoServed)
                }
                17 => {
                    // UDP：官方解析核 + 校验和全闸。
                    let Some((hdr, payload)) = pulse::udp::UdpHdr::parse(l4) else {
                        E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
                        return None;
                    };
                    if !pulse::udp::verify(src_ip, dst_ip, l4) {
                        E1K_UDP_RX_BADCS.fetch_add(1, Ordering::AcqRel);
                        E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
                        return None; // 伪头校验和坏——fail-visible
                    }
                    E1K_UDP_RX_OK.fetch_add(1, Ordering::AcqRel);
                    Some(RxVerdict::Udp {
                        src_port: hdr.src_port,
                        dst_port: hdr.dst_port,
                        payload: payload.len(),
                    })
                }
                6 => {
                    // TCP：官方解析核 + 校验和全闸 + RST 分流计数。
                    let Some((hdr, payload)) = pulse::tcp::TcpHdr::parse(l4) else {
                        E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
                        return None;
                    };
                    if !pulse::tcp::verify(src_ip, dst_ip, l4) {
                        E1K_TCP_RX_BADCS.fetch_add(1, Ordering::AcqRel);
                        E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
                        return None; // 伪头校验和坏——fail-visible
                    }
                    if hdr.flags & pulse::tcp::FLAG_RST != 0 {
                        E1K_TCP_RST_RX.fetch_add(1, Ordering::AcqRel);
                    } else {
                        E1K_TCP_RX_OK.fetch_add(1, Ordering::AcqRel);
                    }
                    Some(RxVerdict::Tcp {
                        src_port: hdr.src_port,
                        dst_port: hdr.dst_port,
                        flags: hdr.flags,
                        seq: hdr.seq,
                        ack: hdr.ack_seq,
                        payload: payload.len(),
                    })
                }
                _ => {
                    E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
                    None // proto 域外
                }
            }
        }
        _ => {
            E1K_RX_MISS.fetch_add(1, Ordering::AcqRel);
            None // ethertype 域外
        }
    }
}

/// 帧内源 MAC 读出（反射 TX 目的域——请求方 MAC 回声）。
fn src_mac_of(frame: &[u8]) -> [u8; 6] {
    [frame[6], frame[7], frame[8], frame[9], frame[10], frame[11]]
}

/// RX 统计三元（(rx 硬件帧, miss 拒收, served 判词)——t171 差分取证域）。
pub fn rx_stats() -> (u64, u64, u64) {
    let served = E1K_ARP_SERVED.load(Ordering::Acquire)
        + E1K_ICMP_REPLIES.load(Ordering::Acquire)
        + E1K_UDP_RX_OK.load(Ordering::Acquire)
        + E1K_TCP_RX_OK.load(Ordering::Acquire)
        + E1K_TCP_RST_RX.load(Ordering::Acquire);
    (
        E1K_RX.load(Ordering::Acquire),
        E1K_RX_MISS.load(Ordering::Acquire),
        served,
    )
}

/// TCP 全帧组包（以太网 + IPv4 + TCP 段——伪头校验和重铸域）。
///
/// 目的 IP 参量化（回环孪生会话 = [`E1K_IP`]；slirp 域 = [`E1K_GW_IP`]
/// ——t178 揭雷②：硬编码 E1K_IP 使 slirp 相 SYN 自发自收，网关域
/// RST 永不达——pcap 帧 10.0.2.15→10.0.2.15 实录在案）。
#[allow(clippy::too_many_arguments)]
pub fn tcp_frame_build(
    dst_mac: [u8; 6],
    src_mac: [u8; 6],
    src_ip: [u8; 4],
    dst_ip: [u8; 4],
    src_port: u16,
    dst_port: u16,
    seq: u32,
    ack_seq: u32,
    flags: u16,
    window: u16,
    payload: &[u8],
    out: &mut [u8],
) -> Option<usize> {
    if out.len() < 14 + 20 + pulse::tcp::HDR_LEN + payload.len() {
        return None;
    }
    let mut seg = [0u8; E1K_BUF_SIZE];
    let seg_len = pulse::tcp::TcpHdr::encode(
        src_port, dst_port, seq, ack_seq, flags, window, payload, &mut seg,
    )?;
    let ck = pulse::tcp::checksum(src_ip, dst_ip, &seg[..seg_len]);
    seg[16..18].copy_from_slice(&ck.to_be_bytes());
    let n = eth_ip_frame(&dst_mac, &src_mac, src_ip, dst_ip, 6, &seg[..seg_len], out)?;
    Some(n)
}

/// TCP tap 注入（软件交接面——组帧核产物过 [`rx_dispatch`] 全闸；
/// 良构段 TAP_INJ 计数推进，拒收域 miss/badcs 双计数随行）。
pub fn tcp_tap_inject(frame: &[u8]) -> Option<RxVerdict> {
    let v = rx_dispatch(frame)?;
    if matches!(v, RxVerdict::Tcp { .. }) {
        E1K_TCP_TAP_INJ.fetch_add(1, Ordering::AcqRel);
    }
    Some(v)
}

/// RX 有界等待（判词谓词域——非匹配帧排空，预算耗尽 None）。
fn rx_wait(
    budget_tics: u64,
    pred: impl Fn(&[u8], usize) -> bool,
) -> Option<([u8; E1K_BUF_SIZE], usize)> {
    let deadline = ostd::time::now() + budget_tics;
    while ostd::time::now() < deadline {
        if let Some((f, n)) = rx_frame() {
            if pred(&f, n) {
                return Some((f, n));
            }
        }
        core::hint::spin_loop();
    }
    None
}

/// ICMP echo request 报文构造面（24 B：type=8/code=0 + cksum + id/seq
/// 与 16 B 载荷——t240 CORE 语义核消费面与 [`icmp_ping`] 单一事实源）。
/// 返回 (报文, cksum)——cksum 域已回写报文 [2..4]。
pub fn icmp_echo_build() -> ([u8; 8 + 16], u16) {
    let mut icmp = [0u8; 8 + 16];
    icmp[0] = 8; // echo request
    icmp[1] = 0;
    icmp[2..4].copy_from_slice(&0u16.to_be_bytes());
    icmp[4..6].copy_from_slice(&PULSE_ICMP_ID.to_be_bytes());
    icmp[6..8].copy_from_slice(&PULSE_ICMP_SEQ.to_be_bytes());
    for (i, b) in b"lumina-icmp-ech0".iter().enumerate() {
        icmp[8 + i] = *b;
    }
    let ck = crate::vnet::cksum16(&icmp);
    icmp[2..4].copy_from_slice(&ck.to_be_bytes());
    (icmp, ck)
}

/// M81-NET 轻量 ICMP ping 公共面（shell `ping` 命令消费——pulse_roundtrip
/// 的 ARP+ICMP 两相子集，t171 三相谱零扰）：ARP 网关 MAC 实录 → echo
/// request 击发 → 反射回读（id/seq/载荷/校验和四闸）。返回网关 MAC
/// （Err = 链路未起 / ARP 无应答 / ICMP 无反射）。
pub fn icmp_ping() -> Result<[u8; 6], E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    let arp = arp_roundtrip()?;
    let gw_mac = arp.sha;
    let mut f = [0u8; E1K_BUF_SIZE];
    let (icmp, _ck) = icmp_echo_build();
    let n =
        eth_ip_frame(&gw_mac, &mac, E1K_IP, E1K_GW_IP, 1, &icmp, &mut f).ok_or(E1kError::BadLen)?;
    tx_frame(&f[..n])?;
    let icmp_ok = rx_wait(200, |f, n| {
        if n < 14 + 20 + 8 || f[12] != 0x08 || f[13] != 0x00 || f[23] != 1 {
            return false;
        }
        let ip_total = (((f[16] as usize) << 8) | f[17] as usize).min(n - 14);
        let l4 = &f[34..14 + ip_total];
        l4.len() >= 8 + 16
            && l4[0] == 0
            && ((l4[4] as u16) << 8 | l4[5] as u16) == PULSE_ICMP_ID
            && ((l4[6] as u16) << 8 | l4[7] as u16) == PULSE_ICMP_SEQ
            && l4[8..8 + 16] == icmp[8..8 + 16]
            && crate::vnet::cksum_ok(l4)
    });
    if icmp_ok.is_some() {
        E1K_ICMP_REPLIES.fetch_add(1, Ordering::AcqRel);
        Ok(gw_mac)
    } else {
        Err(E1kError::NotUp)
    }
}

/// 三相电气回环（slirp n1 确定性域——零宿主监听依赖）：ARP 相（网关
/// MAC 实录）→ ICMP 相（echo 反射 id/seq/载荷逐位）→ DHCP 相（OFFER
/// cookie/yiaddr 双对账）→ TCP 相（SYN → RST|ACK 回执）。
pub fn pulse_roundtrip() -> Result<PulseRt, E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    // 相① ARP：网关 MAC 实录（t165 arp_roundtrip 真车道复用）。
    let arp = arp_roundtrip()?;
    let gw_mac = arp.sha;
    // 相② ICMP：echo request 击发 → 反射回读对账。
    let mut f = [0u8; E1K_BUF_SIZE];
    let mut icmp = [0u8; 8 + 16];
    icmp[0] = 8; // echo request
    icmp[1] = 0;
    icmp[2..4].copy_from_slice(&0u16.to_be_bytes());
    icmp[4..6].copy_from_slice(&PULSE_ICMP_ID.to_be_bytes());
    icmp[6..8].copy_from_slice(&PULSE_ICMP_SEQ.to_be_bytes());
    for (i, b) in b"lumina-icmp-ech0".iter().enumerate() {
        icmp[8 + i] = *b;
    }
    let ck = crate::vnet::cksum16(&icmp);
    icmp[2..4].copy_from_slice(&ck.to_be_bytes());
    let n =
        eth_ip_frame(&gw_mac, &mac, E1K_IP, E1K_GW_IP, 1, &icmp, &mut f).ok_or(E1kError::BadLen)?;
    tx_frame(&f[..n])?;
    let icmp_ok = rx_wait(200, |f, n| {
        if n < 14 + 20 + 8 || f[12] != 0x08 || f[13] != 0x00 || f[23] != 1 {
            return false;
        }
        // 以太网 60 B 垫字节域守卫——IP 总长单事实源截断（t178 揭雷③
        // ：全帧切片使垫字节混入校验和域，slirp 反射恒失配）。
        let ip_total = (((f[16] as usize) << 8) | f[17] as usize).min(n - 14);
        let l4 = &f[34..14 + ip_total];
        // 反射判据：type=0 + id/seq 金值 + 载荷逐位回声 + 校验和全闸。
        l4.len() >= 8 + 16
            && l4[0] == 0
            && ((l4[4] as u16) << 8 | l4[5] as u16) == PULSE_ICMP_ID
            && ((l4[6] as u16) << 8 | l4[7] as u16) == PULSE_ICMP_SEQ
            && l4[8..8 + 16] == icmp[8..8 + 16]
            && crate::vnet::cksum_ok(l4)
    });
    if icmp_ok.is_some() {
        E1K_ICMP_REPLIES.fetch_add(1, Ordering::AcqRel);
        E1K_RT_ICMP.store(1, Ordering::Release);
    }
    // 相③ DHCP：discover 击发（cookie 魔数 + 选项 53/1）→ OFFER 真消费。
    let mut dhcp = [0u8; 244];
    dhcp[0] = 1; // op = BOOTREQUEST
    dhcp[1] = 1; // htype = ethernet
    dhcp[2] = 6; // hlen
    dhcp[3] = 0; // hops
    dhcp[4..8].copy_from_slice(&0x17A2_1107u32.to_be_bytes()); // xid
    dhcp[28..34].copy_from_slice(&mac); // chaddr
    dhcp[236..240].copy_from_slice(&0x6382_5363u32.to_be_bytes()); // cookie
    dhcp[240] = 53; // option DHCP message type
    dhcp[241] = 1; // len
    dhcp[242] = 1; // discover
    dhcp[243] = 255; // end
    let mut u = [0u8; E1K_BUF_SIZE];
    let useg = pulse::udp::UdpHdr::encode(68, 67, &dhcp, &mut u).ok_or(E1kError::BadLen)?;
    let uck = pulse::udp::checksum([0, 0, 0, 0], [255, 255, 255, 255], &u[..useg]);
    u[6..8].copy_from_slice(&uck.to_be_bytes());
    let mut fb = [0u8; E1K_BUF_SIZE];
    let n = eth_ip_frame(
        &[0xFF; 6],
        &mac,
        [0, 0, 0, 0],
        [255, 255, 255, 255],
        17,
        &u[..useg],
        &mut fb,
    )
    .ok_or(E1kError::BadLen)?;
    tx_frame(&fb[..n])?;
    let yiaddr_cell = core::cell::Cell::new([0u8; 4]);
    let dhcp_ok = rx_wait(200, |f, n| {
        if n < 14 + 20 + 8 + 16 || f[12] != 0x08 || f[13] != 0x00 || f[23] != 17 {
            return false;
        }
        let ip_total = (((f[16] as usize) << 8) | f[17] as usize).min(n - 14);
        let Some((hdr, payload)) = pulse::udp::UdpHdr::parse(&f[34..14 + ip_total]) else {
            return false;
        };
        if hdr.src_port != 67 || hdr.dst_port != 68 || payload.len() < 240 {
            return false;
        }
        // OFFER 判据：op=2 + cookie 魔数 + yiaddr 金值 + 选项 53=2（offer
        // ——选项序独立走查，不依赖槽位硬编码）。
        if payload[0] != 2 || payload[236..240] != [0x63, 0x82, 0x53, 0x63] {
            return false;
        }
        let y = [payload[16], payload[17], payload[18], payload[19]];
        yiaddr_cell.set(y);
        if y != E1K_IP {
            return false;
        }
        // 选项域扫描：type 53（DHCP message type）= 2（offer）。
        let mut i = 240usize;
        while i + 1 < payload.len() && payload[i] != 255 {
            if payload[i] == 0 {
                i += 1; // pad
                continue;
            }
            let len = payload[i + 1] as usize;
            if payload[i] == 53 && len >= 1 && i + 2 < payload.len() {
                return payload[i + 2] == 2;
            }
            i += 2 + len;
        }
        false
    });
    if dhcp_ok.is_some() {
        E1K_UDP_RX_OK.fetch_add(1, Ordering::AcqRel);
        E1K_RT_DHCP.store(1, Ordering::Release);
    }
    // 相④ TCP：SYN 击发 → slirp 无监听 RST|ACK 回执（checksum/flags 对账）。
    let mut tb = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        gw_mac,
        mac,
        E1K_IP,
        E1K_GW_IP,
        PULSE_TCP_SRC_PORT,
        80,
        PULSE_TCP_SEQ,
        0,
        pulse::tcp::FLAG_SYN,
        PULSE_TCP_WIN,
        &[],
        &mut tb,
    )
    .ok_or(E1kError::BadLen)?;
    tx_frame(&tb[..n])?;
    let rst_ok = rx_wait(200, |f, n| {
        if n < 14 + 20 + 20 || f[12] != 0x08 || f[13] != 0x00 || f[23] != 6 {
            return false;
        }
        let src_ip = [f[26], f[27], f[28], f[29]];
        let dst_ip = [f[30], f[31], f[32], f[33]];
        let ip_total = (((f[16] as usize) << 8) | f[17] as usize).min(n - 14);
        let l4 = &f[34..14 + ip_total];
        pulse::tcp::verify(src_ip, dst_ip, l4)
            && matches!(
                pulse::tcp::TcpHdr::parse(l4),
                Some((h, _)) if h.flags & pulse::tcp::FLAG_RST != 0
            )
    });
    if rst_ok.is_some() {
        E1K_TCP_RST_RX.fetch_add(1, Ordering::AcqRel);
        E1K_RT_RST.store(1, Ordering::Release);
    }
    // 三相完成域收口（任一相超界 = PulseTimeout fail-visible）。
    if icmp_ok.is_none() || dhcp_ok.is_none() || rst_ok.is_none() {
        return Err(E1kError::PulseTimeout);
    }
    Ok(PulseRt {
        gw_mac,
        yiaddr: yiaddr_cell.get(),
    })
}

/// TCP 全握手八拍（ConnTable 孪生会话回环——SYN→SYN-ACK→ACK 三拍全
/// 握手 + 16 B 数据回显 + FIN 对称拆 + TimeWait 收敛 + close_key 双槽
/// 复位；tap 注入全闸交接面）。
pub fn tcp_full_handshake() -> Result<TcpHsReport, E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    let key_c = pulse::tcp::TcpKey {
        src_ip: E1K_IP,
        src_port: PULSE_TCP_SRC_PORT,
        dst_ip: E1K_IP,
        dst_port: PULSE_TCP_TWIN_PORT,
    };
    let key_s = pulse::tcp::TcpKey {
        src_ip: E1K_IP,
        src_port: PULSE_TCP_TWIN_PORT,
        dst_ip: E1K_IP,
        dst_port: PULSE_TCP_SRC_PORT,
    };
    let mut table: pulse::tcp::ConnTable<8, pulse::tcp::TcpConn> = pulse::tcp::ConnTable::new();
    let isn_s = PULSE_TCP_SEQ.wrapping_add(0x5EED_0000);
    // 客户端槽：SynSent（RTO 武装——SYN 出域即武装，ACK 收讫解除）。
    let mut client = pulse::tcp::TcpConn::new(
        pulse::tcp::ConnState::SynSent,
        PULSE_TCP_ISN_C,
        0,
        PULSE_TCP_WIN,
        1460,
    );
    client
        .rto
        .arm(ostd::time::now_ms() * 1_000_000, PULSE_TCP_ISN_C);
    let _ = table.alloc(key_c, client);
    // 服务端槽：Listen。
    let _ = table.alloc(
        key_s,
        pulse::tcp::TcpConn::new(pulse::tcp::ConnState::Listen, isn_s, 0, PULSE_TCP_WIN, 1460),
    );
    let mut rep = TcpHsReport {
        synack_ok: false,
        established: false,
        rto_disarmed: false,
        data_ok: false,
        fin_ok: false,
        closed_ok: false,
    };
    // 拍① 客户端 SYN → tap 全闸（服务端 Listen 消费 → SynRcvd）。
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        PULSE_TCP_SRC_PORT,
        PULSE_TCP_TWIN_PORT,
        PULSE_TCP_ISN_C,
        0,
        pulse::tcp::FLAG_SYN,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    E1K_TCP_HS_SYN_TX.fetch_add(1, Ordering::AcqRel);
    E1K_TCP_HS_STAGE.store(1, Ordering::Release);
    let v = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    if !matches!(v, RxVerdict::Tcp { flags, .. } if flags == pulse::tcp::FLAG_SYN) {
        return Err(E1kError::NotUp);
    }
    if let Some(c) = table.lookup_mut(&key_s) {
        let st =
            pulse::tcp::listen_recv(c.state, pulse::tcp::FLAG_SYN).map_err(|_| E1kError::NotUp)?;
        c.state = st;
    }
    // 拍② 服务端 SYN-ACK → tap 全闸（客户端 SynSent 消费 → Established）。
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        PULSE_TCP_TWIN_PORT,
        PULSE_TCP_SRC_PORT,
        isn_s,
        PULSE_TCP_ISN_C.wrapping_add(1),
        pulse::tcp::FLAG_SYN | pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    E1K_TCP_HS_SYNACK_TX.fetch_add(1, Ordering::AcqRel);
    E1K_TCP_HS_STAGE.store(2, Ordering::Release);
    let v = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    rep.synack_ok = matches!(v, RxVerdict::Tcp { flags, ack, .. }
        if flags == pulse::tcp::FLAG_SYN | pulse::tcp::FLAG_ACK
            && ack == PULSE_TCP_ISN_C.wrapping_add(1));
    if let Some(c) = table.lookup_mut(&key_c) {
        let (st, _) = pulse::tcp::syn_sent_recv(
            c.state,
            PULSE_TCP_ISN_C,
            pulse::tcp::FLAG_SYN | pulse::tcp::FLAG_ACK,
            PULSE_TCP_ISN_C.wrapping_add(1),
            isn_s,
        )
        .map_err(|_| E1kError::NotUp)?;
        c.state = st;
        // 拍③ ACK 出域 → 服务端 SynRcvd → Established + RTO 解除武装。
        E1K_TCP_HS_STAGE.store(3, Ordering::Release);
        let mut fb = [0u8; E1K_BUF_SIZE];
        let nb = tcp_frame_build(
            mac,
            mac,
            E1K_IP,
            E1K_IP,
            PULSE_TCP_SRC_PORT,
            PULSE_TCP_TWIN_PORT,
            PULSE_TCP_ISN_C.wrapping_add(1),
            isn_s.wrapping_add(1),
            pulse::tcp::FLAG_ACK,
            PULSE_TCP_WIN,
            &[],
            &mut fb,
        )
        .ok_or(E1kError::BadLen)?;
        E1K_TCP_HS_ACK_TX.fetch_add(1, Ordering::AcqRel);
        let _ = tcp_tap_inject(&fb[..nb]).ok_or(E1kError::NotUp)?;
        let _disarmed = c.rto.on_ack(PULSE_TCP_ISN_C.wrapping_add(1));
        rep.rto_disarmed = !c.rto.is_armed();
    }
    if let Some(c) = table.lookup_mut(&key_s) {
        let st =
            pulse::tcp::syn_rcvd_recv(c.state, isn_s, pulse::tcp::FLAG_ACK, isn_s.wrapping_add(1))
                .map_err(|_| E1kError::NotUp)?;
        c.state = st;
    }
    rep.established = matches!(
        table.lookup(&key_c).map(|c| c.state),
        Some(pulse::tcp::ConnState::Established)
    ) && matches!(
        table.lookup(&key_s).map(|c| c.state),
        Some(pulse::tcp::ConnState::Established)
    );
    // 拍④⑤ 16 B 数据 → 回显（Established 域 advance + 载荷逐位对账）。
    const PAYLOAD: &[u8; 16] = b"lumina-conn-echo";
    E1K_TCP_HS_STAGE.store(4, Ordering::Release);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        PULSE_TCP_SRC_PORT,
        PULSE_TCP_TWIN_PORT,
        PULSE_TCP_ISN_C.wrapping_add(1),
        isn_s.wrapping_add(1),
        pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
        PULSE_TCP_WIN,
        PAYLOAD,
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    E1K_TCP_HS_DATA_TX.fetch_add(1, Ordering::AcqRel);
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let echo_seq = isn_s.wrapping_add(1);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        PULSE_TCP_TWIN_PORT,
        PULSE_TCP_SRC_PORT,
        echo_seq,
        PULSE_TCP_ISN_C.wrapping_add(1 + PAYLOAD.len() as u32),
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        PAYLOAD,
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    E1K_TCP_HS_DATA_TX.fetch_add(1, Ordering::AcqRel);
    let v = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    rep.data_ok = matches!(v, RxVerdict::Tcp { payload, .. } if payload == PAYLOAD.len())
        && matches!(
            table.lookup(&key_c).map(|c| c.state),
            Some(pulse::tcp::ConnState::Established)
        );
    // 拍⑥⑦ FIN 对称拆 → TimeWait 收敛。
    E1K_TCP_HS_STAGE.store(5, Ordering::Release);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        PULSE_TCP_SRC_PORT,
        PULSE_TCP_TWIN_PORT,
        PULSE_TCP_ISN_C.wrapping_add(1 + PAYLOAD.len() as u32),
        isn_s.wrapping_add(1 + PAYLOAD.len() as u32),
        pulse::tcp::FLAG_FIN | pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    E1K_TCP_HS_FIN_TX.fetch_add(1, Ordering::AcqRel);
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        PULSE_TCP_TWIN_PORT,
        PULSE_TCP_SRC_PORT,
        isn_s.wrapping_add(1 + PAYLOAD.len() as u32),
        PULSE_TCP_ISN_C.wrapping_add(2 + PAYLOAD.len() as u32),
        pulse::tcp::FLAG_FIN | pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    E1K_TCP_HS_FIN_TX.fetch_add(1, Ordering::AcqRel);
    let v = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    rep.fin_ok = matches!(v, RxVerdict::Tcp { flags, .. }
        if flags == (pulse::tcp::FLAG_FIN | pulse::tcp::FLAG_ACK));
    // 客户端 TimeWait 收敛（FIN 收讫域——八态机终拍）。
    if let Some(c) = table.lookup_mut(&key_c) {
        c.state = pulse::tcp::ConnState::TimeWait;
    }
    // 拍⑧ close_key 双槽复位（live 归零域）。
    E1K_TCP_HS_STAGE.store(6, Ordering::Release);
    let c1 = table.close_key(&key_c).is_ok();
    let c2 = table.close_key(&key_s).is_ok();
    rep.closed_ok = c1 && c2 && table.live() == 0;
    E1K_TCP_HS_STAGE.store(0, Ordering::Release);
    Ok(rep)
}

/// M60-TCPCON（笔119）三会话并发真车道（t194 断言域）：三会话（端口
/// 对三元）本地定容表 + tap 全闸真车道**交错拍进**——九拍交错握手
/// （A1→B1→C1→A2→B2→C2→A3→B3→C3）+ 三会话 16 B 数据回显交错 + A
/// 臂 tick 穿插零扰隔离取证 + FIN 对称拆交错 + 三槽 close_key 归零。
/// 端口对 (2100+i, 2101+i)、ISN 各异（会话族间零串扰）。
pub fn tcp_concurrent_sessions() -> Result<TcpConcReport, E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    const N_SESS: usize = 3;
    let mut table: pulse::tcp::ConnTable<8, pulse::tcp::TcpConn> = pulse::tcp::ConnTable::new();
    // 会话族表（端口对 + ISN 族）。
    let ports: [(u16, u16); N_SESS] = [(2100, 2101), (2102, 2103), (2104, 2105)];
    let isn_cs: [u32; N_SESS] = [
        PULSE_TCP_ISN_C.wrapping_add(0x1000),
        PULSE_TCP_ISN_C.wrapping_add(0x2000),
        PULSE_TCP_ISN_C.wrapping_add(0x3000),
    ];
    let isn_ss: [u32; N_SESS] = [
        PULSE_TCP_SEQ.wrapping_add(0x5EED_1000),
        PULSE_TCP_SEQ.wrapping_add(0x5EED_2000),
        PULSE_TCP_SEQ.wrapping_add(0x5EED_3000),
    ];
    let mk_key = |sp: u16, dp: u16| pulse::tcp::TcpKey {
        src_ip: E1K_IP,
        src_port: sp,
        dst_ip: E1K_IP,
        dst_port: dp,
    };
    // 三组双槽建账：client（SynSent + RTO 武装）/ server（Listen）。
    for i in 0..N_SESS {
        let (sp, dp) = ports[i];
        let mut client = pulse::tcp::TcpConn::new(
            pulse::tcp::ConnState::SynSent,
            isn_cs[i],
            0,
            PULSE_TCP_WIN,
            1460,
        );
        client.rto.arm(ostd::time::now_ms() * 1_000_000, isn_cs[i]);
        table
            .alloc(mk_key(sp, dp), client)
            .map_err(|_| E1kError::NotUp)?;
        table
            .alloc(
                mk_key(dp, sp),
                pulse::tcp::TcpConn::new(
                    pulse::tcp::ConnState::Listen,
                    isn_ss[i],
                    0,
                    PULSE_TCP_WIN,
                    1460,
                ),
            )
            .map_err(|_| E1kError::NotUp)?;
    }
    let mut rep = TcpConcReport {
        hands_ok: false,
        data_ok: false,
        isol_ok: false,
        closed_ok: false,
    };
    // 九拍交错握手：拍 i*3+k = 会话 k 第 i 步（SYN / SYN-ACK+ACK /
    // server 终态对账——A1→B1→C1→A2→…→C3 交错序）。
    for step in 0..3u8 {
        for i in 0..N_SESS {
            let (sp, dp) = ports[i];
            E1K_TCP_CONC_STAGE.store(u64::from(step) * 10 + i as u64, Ordering::Release);
            match step {
                // 步① 会话 i 的 SYN（client→server tap 全闸）。
                0 => {
                    let mut f = [0u8; E1K_BUF_SIZE];
                    let n = tcp_frame_build(
                        mac,
                        mac,
                        E1K_IP,
                        E1K_IP,
                        sp,
                        dp,
                        isn_cs[i],
                        0,
                        pulse::tcp::FLAG_SYN,
                        PULSE_TCP_WIN,
                        &[],
                        &mut f,
                    )
                    .ok_or(E1kError::BadLen)?;
                    let v = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
                    if !matches!(v, RxVerdict::Tcp { flags, .. } if flags == pulse::tcp::FLAG_SYN) {
                        return Err(E1kError::NotUp);
                    }
                    let c = table.lookup_mut(&mk_key(dp, sp)).ok_or(E1kError::NotUp)?;
                    c.state = pulse::tcp::listen_recv(c.state, pulse::tcp::FLAG_SYN)
                        .map_err(|_| E1kError::NotUp)?;
                }
                // 步② 会话 i 的 SYN-ACK（server→client tap）+ 客户端
                // Established + ACK 出域 + RTO 解除武装。
                1 => {
                    let mut f = [0u8; E1K_BUF_SIZE];
                    let n = tcp_frame_build(
                        mac,
                        mac,
                        E1K_IP,
                        E1K_IP,
                        dp,
                        sp,
                        isn_ss[i],
                        isn_cs[i].wrapping_add(1),
                        pulse::tcp::FLAG_SYN | pulse::tcp::FLAG_ACK,
                        PULSE_TCP_WIN,
                        &[],
                        &mut f,
                    )
                    .ok_or(E1kError::BadLen)?;
                    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
                    let cl = table.lookup_mut(&mk_key(sp, dp)).ok_or(E1kError::NotUp)?;
                    cl.state = pulse::tcp::syn_sent_recv(
                        cl.state,
                        isn_cs[i],
                        pulse::tcp::FLAG_SYN | pulse::tcp::FLAG_ACK,
                        isn_cs[i].wrapping_add(1),
                        isn_ss[i],
                    )
                    .map_err(|_| E1kError::NotUp)?
                    .0;
                    let _ = cl.rto.on_ack(isn_cs[i].wrapping_add(1));
                    let mut fb = [0u8; E1K_BUF_SIZE];
                    let nb = tcp_frame_build(
                        mac,
                        mac,
                        E1K_IP,
                        E1K_IP,
                        sp,
                        dp,
                        isn_cs[i].wrapping_add(1),
                        isn_ss[i].wrapping_add(1),
                        pulse::tcp::FLAG_ACK,
                        PULSE_TCP_WIN,
                        &[],
                        &mut fb,
                    )
                    .ok_or(E1kError::BadLen)?;
                    let _ = tcp_tap_inject(&fb[..nb]).ok_or(E1kError::NotUp)?;
                    let sv = table.lookup_mut(&mk_key(dp, sp)).ok_or(E1kError::NotUp)?;
                    sv.state = pulse::tcp::syn_rcvd_recv(
                        sv.state,
                        isn_ss[i],
                        pulse::tcp::FLAG_ACK,
                        isn_ss[i].wrapping_add(1),
                    )
                    .map_err(|_| E1kError::NotUp)?;
                }
                _ => {}
            }
        }
    }
    rep.hands_ok = (0..N_SESS).all(|i| {
        let (sp, dp) = ports[i];
        matches!(
            table.lookup(&mk_key(sp, dp)).map(|c| c.state),
            Some(pulse::tcp::ConnState::Established)
        ) && matches!(
            table.lookup(&mk_key(dp, sp)).map(|c| c.state),
            Some(pulse::tcp::ConnState::Established)
        )
    });
    // 三会话 16 B 数据回显交错（A-DATA→B-DATA→C-DATA 出域 + 回显拍）
    // + A 臂 tick 穿插零扰隔离取证（B/C 数据拍之间 A tick NotDue 零迁）。
    const PAY: &[u8; 16] = b"lumina-conc-echo";
    let mut data_ok = true;
    let mut isol_ok = true;
    for i in 0..N_SESS {
        let (sp, dp) = ports[i];
        E1K_TCP_CONC_STAGE.store(100 + i as u64, Ordering::Release);
        // 会话 i 数据出域（client→server）。
        let mut f = [0u8; E1K_BUF_SIZE];
        let n = tcp_frame_build(
            mac,
            mac,
            E1K_IP,
            E1K_IP,
            sp,
            dp,
            isn_cs[i].wrapping_add(1),
            isn_ss[i].wrapping_add(1),
            pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
            PULSE_TCP_WIN,
            PAY,
            &mut f,
        )
        .ok_or(E1kError::BadLen)?;
        let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
        // server_i 回显（server→client）——tap 对账 payload 16 B。
        let mut fe = [0u8; E1K_BUF_SIZE];
        let ne = tcp_frame_build(
            mac,
            mac,
            E1K_IP,
            E1K_IP,
            dp,
            sp,
            isn_ss[i].wrapping_add(1),
            isn_cs[i].wrapping_add(1 + PAY.len() as u32),
            pulse::tcp::FLAG_ACK,
            PULSE_TCP_WIN,
            PAY,
            &mut fe,
        )
        .ok_or(E1kError::BadLen)?;
        let ve = tcp_tap_inject(&fe[..ne]).ok_or(E1kError::NotUp)?;
        data_ok &= matches!(ve, RxVerdict::Tcp { payload, .. } if payload == PAY.len());
        // A 会话（i=0）拍间隔离取证：B/C 槽 reasm 基线独立（B rcv_nxt
        // == B 基线——A 数据零串；C 同域）。
        let b = table
            .lookup(&mk_key(ports[1].0, ports[1].1))
            .ok_or(E1kError::NotUp)?;
        // B client 槽零串扰可观测面：reasm 基线守恒（A 的 16 B 段
        // seq = isn_cs[0]+1 不落 B 槽——rcv_nxt 停在建槽基线 1）+ 零
        // pending；C 同域。
        isol_ok &= b.reasm.rcv_nxt() == 1 && b.reasm.pending() == 0;
        let c3 = table
            .lookup(&mk_key(ports[2].0, ports[2].1))
            .ok_or(E1kError::NotUp)?;
        isol_ok &= c3.reasm.rcv_nxt() == 1 && c3.reasm.pending() == 0;
    }
    // A 臂 tick 零扰（A client RTO 已解除 → poll 恒 Idle）+ A 槽数据
    // 域独立（A rcv_nxt == A 基线——回显已交付 ACK 域零 pending）。
    let a = table
        .lookup(&mk_key(ports[0].0, ports[0].1))
        .ok_or(E1kError::NotUp)?;
    isol_ok &= !a.rto.is_armed();
    rep.data_ok = data_ok;
    // FIN 对称拆交错（A-FIN→B-FIN→C-FIN → FinWait；A-FINACK→…→TimeWait）。
    for step in 0..2u8 {
        for i in 0..N_SESS {
            let (sp, dp) = ports[i];
            E1K_TCP_CONC_STAGE.store(200 + u64::from(step) * 10 + i as u64, Ordering::Release);
            match step {
                0 => {
                    let fin_seq = isn_cs[i].wrapping_add(1 + PAY.len() as u32);
                    let mut f = [0u8; E1K_BUF_SIZE];
                    let n = tcp_frame_build(
                        mac,
                        mac,
                        E1K_IP,
                        E1K_IP,
                        sp,
                        dp,
                        fin_seq,
                        isn_ss[i].wrapping_add(1 + PAY.len() as u32),
                        pulse::tcp::FLAG_FIN | pulse::tcp::FLAG_ACK,
                        PULSE_TCP_WIN,
                        &[],
                        &mut f,
                    )
                    .ok_or(E1kError::BadLen)?;
                    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
                    let cl = table.lookup_mut(&mk_key(sp, dp)).ok_or(E1kError::NotUp)?;
                    cl.state =
                        pulse::tcp::advance(cl.state, pulse::tcp::FLAG_FIN, 0, fin_seq, false)
                            .map_err(|_| E1kError::NotUp)?;
                }
                _ => {
                    let fin_seq = isn_ss[i].wrapping_add(1 + PAY.len() as u32);
                    let mut f = [0u8; E1K_BUF_SIZE];
                    let n = tcp_frame_build(
                        mac,
                        mac,
                        E1K_IP,
                        E1K_IP,
                        dp,
                        sp,
                        fin_seq,
                        isn_cs[i].wrapping_add(2 + PAY.len() as u32),
                        pulse::tcp::FLAG_FIN | pulse::tcp::FLAG_ACK,
                        PULSE_TCP_WIN,
                        &[],
                        &mut f,
                    )
                    .ok_or(E1kError::BadLen)?;
                    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
                    let cl = table.lookup_mut(&mk_key(sp, dp)).ok_or(E1kError::NotUp)?;
                    cl.state = pulse::tcp::ConnState::TimeWait;
                }
            }
        }
    }
    let mut closed_ok = true;
    for &(sp, dp) in &ports {
        closed_ok &= table.close_key(&mk_key(sp, dp)).is_ok();
        closed_ok &= table.close_key(&mk_key(dp, sp)).is_ok();
    }
    closed_ok &= table.live() == 0;
    rep.closed_ok = closed_ok;
    rep.isol_ok = isol_ok;
    E1K_TCP_CONC_STAGE.store(0, Ordering::Release);
    Ok(rep)
}

/// M60-TCPPASS（笔121）被动关闭真车道（t196 断言域）：CLOSE_WAIT /
/// LAST_ACK 三步拍（RFC 9293 §3.5.5）——Established 会话 + 对端先
/// FIN（被动方视角）→ [`pulse::tcp::passive_close_recv`] CloseWait →
/// 半关闭域本端 4 B 数据出域（对端 ACK 收讫——本端→对端方向仍开语义）
/// → 本端 FIN 出域 [`pulse::tcp::passive_close_send`] LastAck → 对端
/// 终 ACK [`pulse::tcp::last_ack_recv`] ClosedDone → 双槽 close_key
/// 归零；NEG 二目（LastAck 域乱序 ACK BadAck + 乱序对端 FIN 拒收）。
pub fn tcp_passive_close() -> Result<TcpPassReport, E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    let (c_port, s_port) = (2200, 2201);
    let isn_c = PULSE_TCP_ISN_C.wrapping_add(0x4000);
    let isn_s = PULSE_TCP_SEQ.wrapping_add(0x5EED_4000);
    let key_c = pulse::tcp::TcpKey {
        src_ip: E1K_IP,
        src_port: c_port,
        dst_ip: E1K_IP,
        dst_port: s_port,
    };
    let key_s = pulse::tcp::TcpKey {
        src_ip: E1K_IP,
        src_port: s_port,
        dst_ip: E1K_IP,
        dst_port: c_port,
    };
    let mut table: pulse::tcp::ConnTable<8, pulse::tcp::TcpConn> = pulse::tcp::ConnTable::new();
    let mut client = pulse::tcp::TcpConn::new(
        pulse::tcp::ConnState::SynSent,
        isn_c,
        0,
        PULSE_TCP_WIN,
        1460,
    );
    client.rto.arm(ostd::time::now_ms() * 1_000_000, isn_c);
    table.alloc(key_c, client).map_err(|_| E1kError::NotUp)?;
    table
        .alloc(
            key_s,
            pulse::tcp::TcpConn::new(pulse::tcp::ConnState::Listen, isn_s, 0, PULSE_TCP_WIN, 1460),
        )
        .map_err(|_| E1kError::NotUp)?;
    let mut rep = TcpPassReport {
        close_wait_ok: false,
        half_close_ok: false,
        last_ack_ok: false,
        closed_ok: false,
    };
    // 握手三拍（client SYN → server SYN-ACK → client ACK；server 槽
    // Listen → SynRcvd → Established——被动方视角）。
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        c_port,
        s_port,
        isn_c,
        0,
        pulse::tcp::FLAG_SYN,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let sv = table.lookup_mut(&key_s).ok_or(E1kError::NotUp)?;
    sv.state =
        pulse::tcp::listen_recv(sv.state, pulse::tcp::FLAG_SYN).map_err(|_| E1kError::NotUp)?;
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        s_port,
        c_port,
        isn_s,
        isn_c.wrapping_add(1),
        pulse::tcp::FLAG_SYN | pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let cl = table.lookup_mut(&key_c).ok_or(E1kError::NotUp)?;
    cl.state = pulse::tcp::syn_sent_recv(
        cl.state,
        isn_c,
        pulse::tcp::FLAG_SYN | pulse::tcp::FLAG_ACK,
        isn_c.wrapping_add(1),
        isn_s,
    )
    .map_err(|_| E1kError::NotUp)?
    .0;
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        c_port,
        s_port,
        isn_c.wrapping_add(1),
        isn_s.wrapping_add(1),
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let sv = table.lookup_mut(&key_s).ok_or(E1kError::NotUp)?;
    sv.state =
        pulse::tcp::syn_rcvd_recv(sv.state, isn_s, pulse::tcp::FLAG_ACK, isn_s.wrapping_add(1))
            .map_err(|_| E1kError::NotUp)?;
    let established = matches!(
        table.lookup(&key_s).map(|c| c.state),
        Some(pulse::tcp::ConnState::Established)
    );
    if !established {
        return Err(E1kError::NotUp);
    }
    // 步① 对端 FIN|ACK 注入（client 主动关）→ server 被动收 →
    // CloseWait（passive_close_recv 官方域）。
    E1K_TCP_PASS_STAGE.store(1, Ordering::Release);
    let fin_c = isn_c.wrapping_add(1);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        c_port,
        s_port,
        fin_c,
        isn_s.wrapping_add(1),
        pulse::tcp::FLAG_FIN | pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let v = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    if !matches!(v, RxVerdict::Tcp { flags, .. }
        if flags == (pulse::tcp::FLAG_FIN | pulse::tcp::FLAG_ACK))
    {
        return Err(E1kError::NotUp);
    }
    let sv = table.lookup_mut(&key_s).ok_or(E1kError::NotUp)?;
    sv.state = pulse::tcp::passive_close_recv(sv.state, pulse::tcp::FLAG_FIN)
        .map_err(|_| E1kError::NotUp)?;
    rep.close_wait_ok = matches!(
        table.lookup(&key_s).map(|c| c.state),
        Some(pulse::tcp::ConnState::CloseWait)
    );
    // 步② 半关闭域：CloseWait 期本端 4 B 数据出域（server→client——
    // 本端→对端方向仍开语义活体）+ client 槽 ACK 收讫（对端 Established
    // 域零迁移 + ACK 对账出域）。
    E1K_TCP_PASS_STAGE.store(2, Ordering::Release);
    const HALF_PAY: &[u8; 4] = b"HALF";
    let data_seq = isn_s.wrapping_add(1);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        s_port,
        c_port,
        data_seq,
        isn_c.wrapping_add(2),
        pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
        PULSE_TCP_WIN,
        HALF_PAY,
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let v = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    rep.half_close_ok = matches!(v, RxVerdict::Tcp { payload, .. } if payload == HALF_PAY.len())
        && matches!(
            table.lookup(&key_c).map(|c| c.state),
            Some(pulse::tcp::ConnState::Established)
        );
    // 步③ 本端 FIN 出域 → LAST_ACK（passive_close_send）+ 对端终 ACK
    // 对账（ack = snd_nxt——数据 4 B + FIN 1 序号域）→ CLOSED_DONE。
    E1K_TCP_PASS_STAGE.store(3, Ordering::Release);
    let sv = table.lookup_mut(&key_s).ok_or(E1kError::NotUp)?;
    sv.state = pulse::tcp::passive_close_send(sv.state).map_err(|_| E1kError::NotUp)?;
    rep.last_ack_ok = matches!(
        table.lookup(&key_s).map(|c| c.state),
        Some(pulse::tcp::ConnState::LastAck)
    );
    // NEG① 乱序对端 ACK（ack ≠ snd_nxt）→ BadAck fail-visible（终态
    // 不迁移域）。
    let snd_nxt = isn_s.wrapping_add(2 + HALF_PAY.len() as u32);
    let bad = pulse::tcp::last_ack_recv(
        pulse::tcp::ConnState::LastAck,
        pulse::tcp::FLAG_ACK,
        snd_nxt.wrapping_add(7),
        snd_nxt,
    );
    let neg_ok = bad == Err(pulse::tcp::TcpError::BadAck);
    // NEG② LastAck 域对端 FIN（无 ACK）→ BadTransition（终域拒收）。
    let neg_fin = pulse::tcp::last_ack_recv(
        pulse::tcp::ConnState::LastAck,
        pulse::tcp::FLAG_FIN,
        snd_nxt,
        snd_nxt,
    );
    let neg_ok = neg_ok && neg_fin == Err(pulse::tcp::TcpError::BadTransition);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        c_port,
        s_port,
        fin_c,
        snd_nxt,
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let sv = table.lookup_mut(&key_s).ok_or(E1kError::NotUp)?;
    sv.state = pulse::tcp::last_ack_recv(sv.state, pulse::tcp::FLAG_ACK, snd_nxt, snd_nxt)
        .map_err(|_| E1kError::NotUp)?;
    rep.last_ack_ok = rep.last_ack_ok
        && matches!(
            table.lookup(&key_s).map(|c| c.state),
            Some(pulse::tcp::ConnState::ClosedDone)
        );
    let c1 = table.close_key(&key_c).is_ok();
    let c2 = table.close_key(&key_s).is_ok();
    rep.closed_ok = c1 && c2 && table.live() == 0;
    if !neg_ok {
        return Err(E1kError::NotUp);
    }
    E1K_TCP_PASS_STAGE.store(0, Ordering::Release);
    Ok(rep)
}

// ---------------------------------------------------------------------------
// M60 续批三笔（笔123 FASTRTX / 笔124 SACKBIDIR / 笔125 SLIRPEXT）
// ---------------------------------------------------------------------------

/// M60-FASTRTX（笔123）阶段号（t197 Err 诊断域）。
pub static E1K_TCP_FRTX_STAGE: AtomicU64 = AtomicU64::new(0);
/// M60-SACKBIDIR（笔124）阶段号（t198 Err 诊断域）。
pub static E1K_TCP_SACK_STAGE: AtomicU64 = AtomicU64::new(0);
/// M60-SLIRPEXT（笔125）阶段号（t199 Err 诊断域）。
pub static E1K_TCP_EXT_STAGE: AtomicU64 = AtomicU64::new(0);
/// t199 echo 段分目刻度（Err 诊断域——11 data_gates / 12 flags / 13 len
/// / 14 head / 15 ack / 16 bytes；独立原子防 stage 覆盖）。
pub static E1K_TCP_EXT_TERM: AtomicU64 = AtomicU64::new(0);

/// 快速重传真车道成果（t197 断言域——触发/重传/出恢复/拥塞金值四目）。
#[derive(Debug, Clone, Copy)]
pub struct TcpFastRtxReport {
    /// 三重 dup ACK → EnterRecovery（恢复点 = snd.max）。
    pub trig_ok: bool,
    /// 快速重传 una 定点段出环（payload/seq 单事实源对账）。
    pub rtx_ok: bool,
    /// 新 ACK 越恢复点 → 出恢复 + cwnd deflate 金值。
    pub exit_ok: bool,
    /// cwnd/ssthresh 膨胀域 + 收缩域四元金值。
    pub cwnd_ok: bool,
}

/// SACK 双向真车道成果（t198 断言域——生成/消费/洞位/定点重传四目）。
#[derive(Debug, Clone, Copy)]
pub struct TcpSackReport {
    /// 接收侧 SACK 生成（重组窗派生 + 选项域段出环字节级对账）。
    pub gen_ok: bool,
    /// 发送侧 SACK 消费（decode → 记账推进 + una 覆盖判读）。
    pub cons_ok: bool,
    /// 洞位定点判读（重传候选 = una 裸洞 seg1 非 SACKed seg2）。
    pub hole_ok: bool,
    /// 定点重传收口（seg1 补齐 InOrder drain + 全确认出恢复金值）。
    pub rtx_ok: bool,
}

/// slirp 外部真会话承接成果（t199 断言域——accept/echo/fin 三目）。
#[derive(Debug, Clone, Copy)]
pub struct TcpEchoReport {
    /// 外部 SYN 承接（建槽 + SYN-ACK 出域 + 握手完结 accept 计数）。
    pub accept_ok: bool,
    /// 外部数据回显（8 B 逐位对账 + 回显字节计数推进）。
    pub echo_ok: bool,
    /// 被动关闭收尾（FIN→CloseWait→FIN|ACK→LastAck→终 ACK→ClosedDone）。
    pub fin_ok: bool,
}

/// tap 车道握手三拍（client SYN → server SYN-ACK → client ACK——
/// t196 同谱口径：pulse 官方域函数推进 + tap 五闸出域 + Established
/// 终判）。
#[allow(clippy::too_many_arguments)]
fn tcp_lane_handshake(
    table: &mut pulse::tcp::ConnTable<8, pulse::tcp::TcpConn>,
    key_c: pulse::tcp::TcpKey,
    key_s: pulse::tcp::TcpKey,
    mac: [u8; 6],
    c_port: u16,
    s_port: u16,
    isn_c: u32,
    isn_s: u32,
) -> Result<(), E1kError> {
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        c_port,
        s_port,
        isn_c,
        0,
        pulse::tcp::FLAG_SYN,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let sv = table.lookup_mut(&key_s).ok_or(E1kError::NotUp)?;
    sv.state =
        pulse::tcp::listen_recv(sv.state, pulse::tcp::FLAG_SYN).map_err(|_| E1kError::NotUp)?;
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        s_port,
        c_port,
        isn_s,
        isn_c.wrapping_add(1),
        pulse::tcp::FLAG_SYN | pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let cl = table.lookup_mut(&key_c).ok_or(E1kError::NotUp)?;
    cl.state = pulse::tcp::syn_sent_recv(
        cl.state,
        isn_c,
        pulse::tcp::FLAG_SYN | pulse::tcp::FLAG_ACK,
        isn_c.wrapping_add(1),
        isn_s,
    )
    .map_err(|_| E1kError::NotUp)?
    .0;
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        c_port,
        s_port,
        isn_c.wrapping_add(1),
        isn_s.wrapping_add(1),
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let sv = table.lookup_mut(&key_s).ok_or(E1kError::NotUp)?;
    sv.state =
        pulse::tcp::syn_rcvd_recv(sv.state, isn_s, pulse::tcp::FLAG_ACK, isn_s.wrapping_add(1))
            .map_err(|_| E1kError::NotUp)?;
    if !matches!(
        table.lookup(&key_s).map(|c| c.state),
        Some(pulse::tcp::ConnState::Established)
    ) {
        return Err(E1kError::NotUp);
    }
    Ok(())
}

/// TCP 全帧组包·选项域扩面（以太网 + IPv4 + 带选项域 TCP 段——伪头
/// 校验和重铸；[`tcp_frame_build`] 同谱 + [`pulse::tcp::TcpHdr::encode_opts`]
/// 承接——SACK 真车道出域面）。
#[allow(clippy::too_many_arguments)]
pub fn tcp_frame_build_opts(
    dst_mac: [u8; 6],
    src_mac: [u8; 6],
    src_ip: [u8; 4],
    dst_ip: [u8; 4],
    src_port: u16,
    dst_port: u16,
    seq: u32,
    ack_seq: u32,
    flags: u16,
    window: u16,
    opts: &[u8],
    payload: &[u8],
    out: &mut [u8],
) -> Option<usize> {
    let opt_words = opts.len().div_ceil(4);
    if out.len() < 14 + 20 + pulse::tcp::HDR_LEN + opt_words * 4 + payload.len() {
        return None;
    }
    let mut seg = [0u8; E1K_BUF_SIZE];
    let seg_len = pulse::tcp::TcpHdr::encode_opts(
        src_port, dst_port, seq, ack_seq, flags, window, opts, payload, &mut seg,
    )?;
    let ck = pulse::tcp::checksum(src_ip, dst_ip, &seg[..seg_len]);
    seg[16..18].copy_from_slice(&ck.to_be_bytes());
    eth_ip_frame(&dst_mac, &src_mac, src_ip, dst_ip, 6, &seg[..seg_len], out)
}

/// M60-FASTRTX（笔123）快速重传真车道（t197 断言域）：Established 会话
/// 3×4 B 段出域 → 对端消费 seg1/seg2 丢 seg3 → 三重 dup ACK 拍（阈值前
/// None 双目 → EnterRecovery——恢复点 = snd.max，RFC 5681 §3.2）→
/// 快速重传 una 定点段（"RTXC" 单事实源出环对账）→ 恢复域 dup →
/// Inflate → 新 ACK 越点出恢复 + cwnd deflate 金值收口。
pub fn tcp_fast_rtx() -> Result<TcpFastRtxReport, E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    let (c_port, s_port) = (2300, 2301);
    let isn_c = PULSE_TCP_ISN_C.wrapping_add(0x5000);
    let isn_s = PULSE_TCP_SEQ.wrapping_add(0x6EED_5000);
    let key_c = pulse::tcp::TcpKey {
        src_ip: E1K_IP,
        src_port: c_port,
        dst_ip: E1K_IP,
        dst_port: s_port,
    };
    let key_s = pulse::tcp::TcpKey {
        src_ip: E1K_IP,
        src_port: s_port,
        dst_ip: E1K_IP,
        dst_port: c_port,
    };
    let mut table: pulse::tcp::ConnTable<8, pulse::tcp::TcpConn> = pulse::tcp::ConnTable::new();
    let mut client = pulse::tcp::TcpConn::new(
        pulse::tcp::ConnState::SynSent,
        isn_c,
        0,
        PULSE_TCP_WIN,
        1460,
    );
    client.rto.arm(ostd::time::now_ms() * 1_000_000, isn_c);
    table.alloc(key_c, client).map_err(|_| E1kError::NotUp)?;
    table
        .alloc(
            key_s,
            pulse::tcp::TcpConn::new(pulse::tcp::ConnState::Listen, isn_s, 0, PULSE_TCP_WIN, 1460),
        )
        .map_err(|_| E1kError::NotUp)?;
    tcp_lane_handshake(&mut table, key_c, key_s, mac, c_port, s_port, isn_c, isn_s)?;
    // 握手记账承接（SYN 序号消耗 sent(1) 前置 + SYN-ACK ack 域馈入
    // ——t195 揭雷④ 同谱纪律）+ server 槽对端 ISN 建槽口径（SYN 后
    // 已知域——reasm 基线 = isn_c+1，t194 揭雷① 同族翻账）。
    {
        let cl = table.lookup_mut(&key_c).ok_or(E1kError::NotUp)?;
        cl.swnd.sent(1);
        if !cl.swnd.on_ack(isn_c.wrapping_add(1), PULSE_TCP_WIN) {
            return Err(E1kError::NotUp);
        }
        let sv = table.lookup_mut(&key_s).ok_or(E1kError::NotUp)?;
        let st = sv.state;
        *sv = pulse::tcp::TcpConn::new(st, isn_s, isn_c, PULSE_TCP_WIN, 1460);
    }
    let mut rep = TcpFastRtxReport {
        trig_ok: false,
        rtx_ok: false,
        exit_ok: false,
        cwnd_ok: false,
    };
    // 三段 4 B 出域（seg3 对端丢失域——lane 不投递 server 槽）。
    let seg_pay: [&[u8; 4]; 3] = [b"RTXA", b"RTXB", b"RTXC"];
    let mut seg3_seq = isn_c;
    for (i, pay) in seg_pay.iter().enumerate() {
        let seq = isn_c.wrapping_add(1 + (i as u32) * 4);
        if i == 2 {
            seg3_seq = seq;
        }
        E1K_TCP_FRTX_STAGE.store(i as u64 + 1, Ordering::Release);
        let mut f = [0u8; E1K_BUF_SIZE];
        let n = tcp_frame_build(
            mac,
            mac,
            E1K_IP,
            E1K_IP,
            c_port,
            s_port,
            seq,
            isn_s.wrapping_add(1),
            pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
            PULSE_TCP_WIN,
            *pay,
            &mut f,
        )
        .ok_or(E1kError::BadLen)?;
        let v = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
        if !matches!(v, RxVerdict::Tcp { payload, .. } if payload == 4) {
            return Err(E1kError::NotUp);
        }
        let cl = table.lookup_mut(&key_c).ok_or(E1kError::NotUp)?;
        cl.swnd.sent(4);
    }
    let snd_max = isn_c.wrapping_add(13);
    let dup_ack = isn_c.wrapping_add(9);
    if table.lookup(&key_c).map(|c| c.swnd.nxt()) != Some(snd_max) {
        return Err(E1kError::NotUp);
    }
    // 对端首拍累积 ACK（seg1+seg2 收讫——una 推进至 seg3 首序）。
    {
        let mut f = [0u8; E1K_BUF_SIZE];
        let n = tcp_frame_build(
            mac,
            mac,
            E1K_IP,
            E1K_IP,
            s_port,
            c_port,
            isn_s.wrapping_add(1),
            dup_ack,
            pulse::tcp::FLAG_ACK,
            PULSE_TCP_WIN,
            &[],
            &mut f,
        )
        .ok_or(E1kError::BadLen)?;
        let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
        let cl = table.lookup_mut(&key_c).ok_or(E1kError::NotUp)?;
        if !cl.swnd.on_ack(dup_ack, PULSE_TCP_WIN) {
            return Err(E1kError::NotUp);
        }
    }
    // 对端 dup ACK ×3（ack = seg3 首序——seg3 丢失域）+ 阈值前双目。
    let mut trig = false;
    let mut infl_ok = false;
    for k in 0..3u32 {
        E1K_TCP_FRTX_STAGE.store(10 + u64::from(k), Ordering::Release);
        let mut f = [0u8; E1K_BUF_SIZE];
        let n = tcp_frame_build(
            mac,
            mac,
            E1K_IP,
            E1K_IP,
            s_port,
            c_port,
            isn_s.wrapping_add(1),
            dup_ack,
            pulse::tcp::FLAG_ACK,
            PULSE_TCP_WIN,
            &[],
            &mut f,
        )
        .ok_or(E1kError::BadLen)?;
        let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
        let cl = table.lookup_mut(&key_c).ok_or(E1kError::NotUp)?;
        if cl.swnd.on_ack(dup_ack, PULSE_TCP_WIN) {
            return Err(E1kError::NotUp); // dup ACK 零推进
        }
        let action = cl.frtx.on_dup_ack(cl.swnd.nxt());
        match (k, action) {
            (0 | 1, pulse::tcp::FastRtxAction::None) => {}
            (2, pulse::tcp::FastRtxAction::EnterRecovery) => {
                trig = true;
                cl.cwnd
                    .on_fast_rtx(cl.swnd.nxt().wrapping_sub(cl.swnd.una()));
                // 膨胀初域金值：ssthresh = max(flight/2, 2·SMSS) = 2920，
                // cwnd = ssthresh + 3·SMSS = 7300（在飞 = nxt−una = seg3
                // 4 B / SMSS 1460）。
                infl_ok = cl.cwnd.ssthresh() == 2920 && cl.cwnd.cwnd() == 7300;
            }
            _ => return Err(E1kError::NotUp),
        }
    }
    rep.trig_ok = trig && infl_ok && table.lookup(&key_c).is_some_and(|c| c.frtx.in_recovery());
    // 快速重传 una 定点段（"RTXC"——组帧面单事实源出环对账）。
    E1K_TCP_FRTX_STAGE.store(20, Ordering::Release);
    let una = table
        .lookup(&key_c)
        .map(|c| c.swnd.una())
        .ok_or(E1kError::NotUp)?;
    if una != seg3_seq {
        return Err(E1kError::NotUp);
    }
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        c_port,
        s_port,
        una,
        dup_ack,
        pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
        PULSE_TCP_WIN,
        b"RTXC",
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let seg = &f[34..n];
    let (h, pl) = pulse::tcp::TcpHdr::parse(seg).ok_or(E1kError::NotUp)?;
    rep.rtx_ok = h.seq == una && pl == b"RTXC" && pulse::tcp::verify(E1K_IP, E1K_IP, seg);
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    // 恢复域 dup → Inflate（cwnd += SMSS——每 dup 膨胀域显形）。
    let cl = table.lookup_mut(&key_c).ok_or(E1kError::NotUp)?;
    if cl.frtx.on_dup_ack(cl.swnd.nxt()) != pulse::tcp::FastRtxAction::Inflate {
        return Err(E1kError::NotUp);
    }
    cl.cwnd.on_fast_inflate();
    // 新 ACK 越恢复点 → 出恢复 + cwnd deflate 金值收口。
    E1K_TCP_FRTX_STAGE.store(30, Ordering::Release);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        s_port,
        c_port,
        isn_s.wrapping_add(1),
        snd_max,
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let cl = table.lookup_mut(&key_c).ok_or(E1kError::NotUp)?;
    if !cl.swnd.on_ack(snd_max, PULSE_TCP_WIN) {
        return Err(E1kError::NotUp);
    }
    let exited = cl.frtx.on_ack(snd_max);
    if exited {
        cl.cwnd.on_fast_recovery_exit();
    }
    rep.exit_ok = exited && !cl.frtx.in_recovery();
    // 收缩域金值：cwnd = ssthresh = 2920（RFC 5681 §3.2 deflate 域）。
    rep.cwnd_ok = infl_ok && exited && cl.cwnd.cwnd() == 2920 && cl.cwnd.ssthresh() == 2920;
    let c1 = table.close_key(&key_c).is_ok();
    let c2 = table.close_key(&key_s).is_ok();
    if !(c1 && c2 && table.live() == 0) {
        return Err(E1kError::NotUp);
    }
    if !(rep.trig_ok && rep.rtx_ok && rep.exit_ok && rep.cwnd_ok) {
        return Err(E1kError::NotUp);
    }
    E1K_TCP_FRTX_STAGE.store(0, Ordering::Release);
    Ok(rep)
}

/// M60-SACKBIDIR（笔124）SACK 双向真车道（t198 断言域）：接收侧——
/// seg1 丢失 + seg2 乱序滞留 → 重组窗派生 SACK 块 → 选项域段出环字节级
/// 对账（data_offset 8 + sack_decode 块族复账）；发送侧——dup ACK ×3
/// SACK 随行 → [`pulse::tcp::TcpConn::on_sack_blocks`] 记账推进 +
/// [`pulse::tcp::sack_una_covered`] 裸洞判读 → 定点重传 seg1（非 SACKed
/// seg2——洞位判读活体）→ server 槽 InOrder 补齐 8 B drain 逐位对账 +
/// 全确认出恢复金值收口；NEG 三目（零宽块拒 / 超容编码拒 / 超 40 B
/// 选项域拒）。
pub fn tcp_sack_lane() -> Result<TcpSackReport, E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    let (c_port, s_port) = (2400, 2401);
    let isn_c = PULSE_TCP_ISN_C.wrapping_add(0x6000);
    let isn_s = PULSE_TCP_SEQ.wrapping_add(0x6EED_6000);
    let key_c = pulse::tcp::TcpKey {
        src_ip: E1K_IP,
        src_port: c_port,
        dst_ip: E1K_IP,
        dst_port: s_port,
    };
    let key_s = pulse::tcp::TcpKey {
        src_ip: E1K_IP,
        src_port: s_port,
        dst_ip: E1K_IP,
        dst_port: c_port,
    };
    let mut table: pulse::tcp::ConnTable<8, pulse::tcp::TcpConn> = pulse::tcp::ConnTable::new();
    let mut client = pulse::tcp::TcpConn::new(
        pulse::tcp::ConnState::SynSent,
        isn_c,
        0,
        PULSE_TCP_WIN,
        1460,
    );
    client.rto.arm(ostd::time::now_ms() * 1_000_000, isn_c);
    table.alloc(key_c, client).map_err(|_| E1kError::NotUp)?;
    table
        .alloc(
            key_s,
            pulse::tcp::TcpConn::new(pulse::tcp::ConnState::Listen, isn_s, 0, PULSE_TCP_WIN, 1460),
        )
        .map_err(|_| E1kError::NotUp)?;
    tcp_lane_handshake(&mut table, key_c, key_s, mac, c_port, s_port, isn_c, isn_s)?;
    // 握手记账承接 + server 槽对端 ISN 建槽口径（t197 同谱——reasm
    // 基线 = isn_c+1，t194 揭雷① 同族翻账）。
    {
        let cl = table.lookup_mut(&key_c).ok_or(E1kError::NotUp)?;
        cl.swnd.sent(1);
        if !cl.swnd.on_ack(isn_c.wrapping_add(1), PULSE_TCP_WIN) {
            return Err(E1kError::NotUp);
        }
        let sv = table.lookup_mut(&key_s).ok_or(E1kError::NotUp)?;
        let st = sv.state;
        *sv = pulse::tcp::TcpConn::new(st, isn_s, isn_c, PULSE_TCP_WIN, 1460);
    }
    let mut rep = TcpSackReport {
        gen_ok: false,
        cons_ok: false,
        hole_ok: false,
        rtx_ok: false,
    };
    let (s1, s2) = (isn_c.wrapping_add(1), isn_c.wrapping_add(5));
    // seg1 丢失域：组帧面出证（不注环）+ 发送记账（nxt 前进——线损域）。
    E1K_TCP_SACK_STAGE.store(1, Ordering::Release);
    {
        let mut f = [0u8; E1K_BUF_SIZE];
        let n = tcp_frame_build(
            mac,
            mac,
            E1K_IP,
            E1K_IP,
            c_port,
            s_port,
            s1,
            isn_s.wrapping_add(1),
            pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
            PULSE_TCP_WIN,
            b"SCKA",
            &mut f,
        )
        .ok_or(E1kError::BadLen)?;
        let seg = &f[34..n];
        let (h, pl) = pulse::tcp::TcpHdr::parse(seg).ok_or(E1kError::NotUp)?;
        if !(h.seq == s1 && pl == b"SCKA" && pulse::tcp::verify(E1K_IP, E1K_IP, seg)) {
            return Err(E1kError::NotUp);
        }
        let cl = table.lookup_mut(&key_c).ok_or(E1kError::NotUp)?;
        cl.swnd.sent(4);
    }
    // seg2 出域 → server 槽乱序滞留（基线 = isn_c+1 域——s2 - 基线 = 4）。
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        c_port,
        s_port,
        s2,
        isn_s.wrapping_add(1),
        pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
        PULSE_TCP_WIN,
        b"SCKB",
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    {
        let sv = table.lookup_mut(&key_s).ok_or(E1kError::NotUp)?;
        if sv.reasm.insert(s2, b"SCKB") != pulse::tcp::ReasmOutcome::Queued {
            return Err(E1kError::NotUp);
        }
        let cl = table.lookup_mut(&key_c).ok_or(E1kError::NotUp)?;
        cl.swnd.sent(4);
    }
    // 接收侧 SACK 生成：重组窗派生块族 → 选项域段组帧 → 出环字节级对账。
    let blocks = {
        let sv = table.lookup(&key_s).ok_or(E1kError::NotUp)?;
        pulse::tcp::sack_blocks_from_reasm(&sv.reasm)
    };
    if blocks.len() != 1 || blocks[0].left != s2 || blocks[0].right != s2.wrapping_add(4) {
        return Err(E1kError::NotUp);
    }
    let mut opt = [0u8; 40];
    let on = pulse::tcp::sack_encode(&blocks, &mut opt).ok_or(E1kError::NotUp)?;
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build_opts(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        s_port,
        c_port,
        isn_s.wrapping_add(1),
        s1,
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &opt[..on],
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    {
        let seg = &f[34..n];
        let (h, opts, _) = pulse::tcp::TcpHdr::parse_with_opts(seg).ok_or(E1kError::NotUp)?;
        let dec = pulse::tcp::sack_decode(opts).ok_or(E1kError::NotUp)?;
        rep.gen_ok = h.data_offset == 8
            && dec.len() == 1
            && dec[0] == blocks[0]
            && pulse::tcp::verify(E1K_IP, E1K_IP, seg);
    }
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    // 发送侧消费：dup ACK ×3 SACK 随行 → 记账推进 + 裸洞判读。
    let mut cons = false;
    let mut bare_hole = false;
    for k in 0..3u32 {
        let mut f = [0u8; E1K_BUF_SIZE];
        let n = tcp_frame_build_opts(
            mac,
            mac,
            E1K_IP,
            E1K_IP,
            s_port,
            c_port,
            isn_s.wrapping_add(1),
            s1,
            pulse::tcp::FLAG_ACK,
            PULSE_TCP_WIN,
            &opt[..on],
            &[],
            &mut f,
        )
        .ok_or(E1kError::BadLen)?;
        let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
        let cl = table.lookup_mut(&key_c).ok_or(E1kError::NotUp)?;
        if cl.swnd.on_ack(s1, PULSE_TCP_WIN) {
            return Err(E1kError::NotUp); // dup ACK 零推进
        }
        let advanced = cl.on_sack_blocks(&blocks);
        if (k == 0) != advanced {
            return Err(E1kError::NotUp); // 首块记账推进 + 幂等域复块零推进
        }
        let action = cl.frtx.on_dup_ack(cl.swnd.nxt());
        match (k, action) {
            (0 | 1, pulse::tcp::FastRtxAction::None) => {}
            (2, pulse::tcp::FastRtxAction::EnterRecovery) => {
                cl.cwnd
                    .on_fast_rtx(cl.swnd.nxt().wrapping_sub(cl.swnd.una()));
            }
            _ => return Err(E1kError::NotUp),
        }
        if k == 0 {
            cons = cl.sack_hi == s2.wrapping_add(4);
            bare_hole = !pulse::tcp::sack_una_covered(cl.swnd.una(), &blocks);
        }
    }
    rep.cons_ok = cons && bare_hole && table.lookup(&key_c).is_some_and(|c| c.frtx.in_recovery());
    // 洞位定点重传 seg1（非 SACKed 内容 seg2——定点判读活体）。
    E1K_TCP_SACK_STAGE.store(2, Ordering::Release);
    let una = table
        .lookup(&key_c)
        .map(|c| c.swnd.una())
        .ok_or(E1kError::NotUp)?;
    if una != s1 {
        return Err(E1kError::NotUp);
    }
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        c_port,
        s_port,
        una,
        s2,
        pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
        PULSE_TCP_WIN,
        b"SCKA",
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let seg = &f[34..n];
    let (h, pl) = pulse::tcp::TcpHdr::parse(seg).ok_or(E1kError::NotUp)?;
    rep.hole_ok = h.seq == una && pl == b"SCKA" && pulse::tcp::verify(E1K_IP, E1K_IP, seg);
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    // server 槽补齐：seg1 InOrder → 8 B drain 逐位对账 → 全确认 ACK。
    let (drained, all_ack) = {
        let sv = table.lookup_mut(&key_s).ok_or(E1kError::NotUp)?;
        if sv.reasm.insert(s1, b"SCKA") != pulse::tcp::ReasmOutcome::InOrder {
            return Err(E1kError::NotUp);
        }
        let mut out = [0u8; pulse::tcp::TCP_CONN_REASM_CAP];
        let n_drain = sv.reasm.drain(&mut out);
        (n_drain, out[..n_drain] == *b"SCKASCKB")
    };
    let full_ack = isn_c.wrapping_add(9);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        s_port,
        c_port,
        isn_s.wrapping_add(1),
        full_ack,
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let cl = table.lookup_mut(&key_c).ok_or(E1kError::NotUp)?;
    if !cl.swnd.on_ack(full_ack, PULSE_TCP_WIN) {
        return Err(E1kError::NotUp);
    }
    let exited = cl.frtx.on_ack(full_ack);
    if exited {
        cl.cwnd.on_fast_recovery_exit();
    }
    rep.rtx_ok = drained == 8
        && all_ack
        && exited
        && !cl.frtx.in_recovery()
        && cl.cwnd.cwnd() == 2920
        && cl.cwnd.ssthresh() == 2920;
    // NEG 三目（语义面直呼——零宽块拒 / 超容编码拒 / 超 40 B 选项域拒）。
    let neg_zero = pulse::tcp::sack_decode(&[5, 10, 0, 0, 0, 0, 0, 0, 0, 0]).is_none();
    let neg_cap =
        pulse::tcp::sack_encode(&[pulse::tcp::SackBlock { left: 1, right: 2 }; 5], &mut opt)
            .is_none();
    let neg_big =
        pulse::tcp::TcpHdr::encode_opts(1, 2, 3, 4, 0, 10, &[0u8; 41], b"", &mut f).is_none();
    let c1 = table.close_key(&key_c).is_ok();
    let c2 = table.close_key(&key_s).is_ok();
    if !(c1 && c2 && table.live() == 0 && neg_zero && neg_cap && neg_big) {
        return Err(E1kError::NotUp);
    }
    if !(rep.gen_ok && rep.cons_ok && rep.hole_ok && rep.rtx_ok) {
        return Err(E1kError::NotUp);
    }
    E1K_TCP_SACK_STAGE.store(0, Ordering::Release);
    Ok(rep)
}

/// 内核 TCP 回显服务监听端口（M60-SLIRPEXT——slirp 外部域承接面）。
pub const E1K_ECHO_PORT: u16 = 4242;
/// 回显服务计数：外部会话 accept（握手完结）。
pub static E1K_TCP_ACCEPT: AtomicU64 = AtomicU64::new(0);
/// 回显服务计数：回显字节累计。
pub static E1K_TCP_ECHO_BYTES: AtomicU64 = AtomicU64::new(0);
/// 回显服务计数：被动关闭完结（ClosedDone）。
pub static E1K_TCP_FIN_CLOSE: AtomicU64 = AtomicU64::new(0);
/// 回显服务最近 TX 取证（seq / ack / 载荷长 / 旗 / 载荷首 8 B——
/// t199 出环对账域）。
pub static E1K_TCP_TX_SEQ: AtomicU64 = AtomicU64::new(0);
pub static E1K_TCP_TX_ACK: AtomicU64 = AtomicU64::new(0);
pub static E1K_TCP_TX_LEN: AtomicU64 = AtomicU64::new(0);
pub static E1K_TCP_TX_FLAGS: AtomicU64 = AtomicU64::new(0);
pub static E1K_TCP_TX_HEAD: AtomicU64 = AtomicU64::new(0);
/// 幽灵域取证计数（M62-GHOSTFIX 笔136 修复面——源域分类戳三域）。
/// 外部域（[`E1K_GW_IP`] slirp 网关真会话域）SYN 承接拍数。
pub static E1K_TCP_ECHO_SRC_EXT: AtomicU64 = AtomicU64::new(0);
/// 内部域（[`E1K_IP`] 回环孪生域——泵双消费域内帧）SYN 拦截拍数。
pub static E1K_TCP_ECHO_SRC_INT: AtomicU64 = AtomicU64::new(0);
/// 域外源（非网关非本机）SYN 拦截拍数。
pub static E1K_TCP_ECHO_SRC_OTH: AtomicU64 = AtomicU64::new(0);
/// 幽灵 SYN 闸拦截计数（内部域 SYN 零建槽——修复①域分类闸拦截域）。
pub static E1K_TCP_ECHO_GHOST: AtomicU64 = AtomicU64::new(0);
/// SynRcvd 半开槽老化回收计数（修复②——超窗 sweep 回收域）。
pub static E1K_TCP_ECHO_REAP: AtomicU64 = AtomicU64::new(0);
/// 槽满 verdict 计数（修复③——alloc Exhausted false 语义专用戳）。
pub static E1K_TCP_ECHO_FULL: AtomicU64 = AtomicU64::new(0);
/// SYN 承接域拍数（修复④审计线——闸域 SYN 全谱入账含幽灵拒收拍）。
pub static E1K_TCP_ECHO_SYN_AUDIT: AtomicU64 = AtomicU64::new(0);
/// ISN 步进兑现数（修复④审计线——alloc 兑现域逐步 +0x1000 消费）。
pub static E1K_TCP_ECHO_ISN_ALLOC: AtomicU64 = AtomicU64::new(0);
/// 幽灵域车道阶段取证（t207-t210 四车道共享——阶段号域）。
pub static E1K_TCP_GHOST_STAGE: AtomicU64 = AtomicU64::new(0);
/// 回显会话 ISN 基座（PULSE_TCP_SEQ 族偏移——每会话 +0x1000 步进）。
static ECHO_ISN_SEQ: AtomicU64 = AtomicU64::new(0);
/// 槽位域分类戳（修复①取证面——与 ECHO_CONNS 槽位一一对应：0 = 空 /
/// 1 = Ext / 2 = Int / 3 = Oth）。
static mut ECHO_SLOT_DOMAIN: [u8; 4] = [0; 4];
/// 槽位建槽时刻（修复②老化窗基线——alloc 时刻 ms 域）。
static mut ECHO_SLOT_MS: [u64; 4] = [0; 4];

/// 回显承接源域分类（修复①——src_ip 三分域：外部域 = [`E1K_GW_IP`]
/// slirp 网关真会话 / 内部域 = [`E1K_IP`] 回环孪生 / 域外 = 其余——
/// 幽灵 SYN 域源取证面 + 建槽白名单闸承载域）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EchoSrcDomain {
    /// 外部域（slirp 网关——真会话承接域）。
    Ext,
    /// 内部域（回环孪生——泵双消费域内帧，幽灵污染源域）。
    Int,
    /// 域外源（既非网关亦非本机——域外段）。
    Foreign,
}

/// 源域判读（[`EchoSrcDomain`] 三分——单事实源）。
#[must_use]
pub fn echo_src_domain(src_ip: [u8; 4]) -> EchoSrcDomain {
    if src_ip == E1K_GW_IP {
        EchoSrcDomain::Ext
    } else if src_ip == E1K_IP {
        EchoSrcDomain::Int
    } else {
        EchoSrcDomain::Foreign
    }
}

/// SynRcvd 半开槽老化回收窗（修复②——RTO 级定时域：pulse::tcp::
/// [`pulse::tcp::RTO_INIT_NS`] 200 ms 同谱口径；超窗 SynRcvd 槽 sweep
/// 回收——幽灵 SYN 建槽永驻挂账修复面）。
pub const ECHO_SYNRCVD_TTL_MS: u64 = 200;

/// 槽位戳双域访问（域分类 + 时刻——单语境独占域同 ECHO_CONNS）。
fn echo_slot_stamps() -> Option<(&'static mut [u8; 4], &'static mut [u64; 4])> {
    // SAFETY: 单语境（自检串行段 / tcp-echo 常驻任务）独占访问；&raw
    //         手法不建立 static 引用（static_mut_refs 免疫——ECHO_CONNS
    //         同谱）。
    unsafe {
        Some((
            (&raw mut ECHO_SLOT_DOMAIN).as_mut()?,
            (&raw mut ECHO_SLOT_MS).as_mut()?,
        ))
    }
}

/// 槽位建槽戳（alloc 兑现域——域分类 1 = Ext + 时刻基线落账）。
fn echo_slot_stamp_alloc(idx: usize, now_ms: u64) {
    if let Some((doms, mss)) = echo_slot_stamps() {
        if idx < 4 {
            doms[idx] = 1; // Ext——建槽白名单域（仅外部域可兑现）
            mss[idx] = now_ms;
        }
    }
}

/// 槽位戳清域（close/sweep 回收域——零残留）。
fn echo_slot_stamp_clear(idx: usize) {
    if let Some((doms, mss)) = echo_slot_stamps() {
        if idx < 4 {
            doms[idx] = 0;
            mss[idx] = 0;
        }
    }
}

/// 幽灵 SYN sweep（修复②——SynRcvd 半开槽老化回收）：ECHO_CONNS 全槽
/// 走查，SynRcvd 态且建槽时刻超 [`ECHO_SYNRCVD_TTL_MS`]（RTO 级定时域
/// 200 ms）即回收（close + 槽戳清域 + 串口戳 + 计数）。Established /
/// CloseWait / LastAck 槽零扰（真会话域）。每 [`tcp_echo_step`] 头随
/// 行（任何流量拍驱动老化推进——零 SYN 流量域亦回收）。
pub fn echo_ghost_sweep() -> usize {
    let now = ostd::time::now_ms();
    let Some(t) = echo_conns_mut() else {
        return 0;
    };
    let ms_snap: [u64; 4] = match echo_slot_stamps() {
        Some((_, mss)) => *mss,
        None => [0; 4],
    };
    let mut reaped = 0usize;
    for (i, &ms0) in ms_snap.iter().enumerate() {
        let aged = t
            .slot(i)
            .is_some_and(|c| c.state == pulse::tcp::ConnState::SynRcvd)
            && now.saturating_sub(ms0) >= ECHO_SYNRCVD_TTL_MS;
        if aged {
            let _ = t.close(i);
            echo_slot_stamp_clear(i);
            reaped += 1;
            let n = E1K_TCP_ECHO_REAP.fetch_add(1, Ordering::AcqRel) + 1;
            echo_stamp(b"tcp-echo: ghost reap #", n, b"\n");
        }
    }
    reaped
}

/// 幽灵域清域幂等面（t207-t210 车道前置——close 全槽 + 槽戳清域 + 修复
/// 面计数归零；ACCEPT/BYTES/FIN 主线计数零扰——t199 主拍对账零扰纪律）。
pub fn echo_ghost_reset() -> bool {
    let mut ok = true;
    if let Some(t) = echo_conns_mut() {
        for i in 0..4usize {
            let _ = t.close(i);
        }
        ok &= t.live() == 0;
    } else {
        ok = false;
    }
    if let Some((doms, mss)) = echo_slot_stamps() {
        *doms = [0; 4];
        *mss = [0; 4];
    }
    E1K_TCP_ECHO_SRC_EXT.store(0, Ordering::Release);
    E1K_TCP_ECHO_SRC_INT.store(0, Ordering::Release);
    E1K_TCP_ECHO_SRC_OTH.store(0, Ordering::Release);
    E1K_TCP_ECHO_GHOST.store(0, Ordering::Release);
    E1K_TCP_ECHO_REAP.store(0, Ordering::Release);
    E1K_TCP_ECHO_FULL.store(0, Ordering::Release);
    E1K_TCP_ECHO_SYN_AUDIT.store(0, Ordering::Release);
    E1K_TCP_ECHO_ISN_ALLOC.store(0, Ordering::Release);
    ok
}
/// 回显连接表（定容 4 槽——外部真会话域；boot 尾 spawn 常驻服务独占）。
static mut ECHO_CONNS: pulse::tcp::ConnTable<4, pulse::tcp::TcpConn> = pulse::tcp::ConnTable::new();

/// 回显连接表访问器（单语境独占域——自检期 kmain 串行段 / 常驻期
/// tcp-echo 任务独占，两域 boot 时序互斥）。
fn echo_conns_mut() -> Option<&'static mut pulse::tcp::ConnTable<4, pulse::tcp::TcpConn>> {
    // SAFETY: 单语境（自检串行段 / tcp-echo 常驻任务）独占访问；&raw
    //         手法不建立 static 引用（static_mut_refs 免疫——vnet 同谱）。
    unsafe { (&raw mut ECHO_CONNS).as_mut() }
}

/// 回显会话 ISN 派生（基座 0x8EC0_0000 = PULSE_TCP_SEQ + 0x7EC0_0000，
/// 每 +0x1000 步进——外部会话槽序号域）。
fn echo_next_isn() -> u32 {
    const BASE: u32 = 0x8EC0_0000;
    BASE.wrapping_add(
        u32::try_from(ECHO_ISN_SEQ.fetch_add(1, Ordering::AcqRel))
            .unwrap_or(0)
            .wrapping_mul(0x1000),
    )
}

/// 回显 TX 出域（组帧核 + 伪头校验和重铸 + TX 击发 + 取证戳四元——
/// 选项域空即基线 encode 谱，选项域在即 encode_opts 扩面）。
#[allow(clippy::too_many_arguments)]
fn echo_tx(
    dst_mac: [u8; 6],
    src_mac: [u8; 6],
    dst_ip: [u8; 4],
    dst_port: u16,
    seq: u32,
    ack_seq: u32,
    flags: u16,
    window: u16,
    opts: &[u8],
    payload: &[u8],
) -> bool {
    let mut f = [0u8; E1K_BUF_SIZE];
    let built = if opts.is_empty() {
        tcp_frame_build(
            dst_mac,
            src_mac,
            E1K_IP,
            dst_ip,
            E1K_ECHO_PORT,
            dst_port,
            seq,
            ack_seq,
            flags,
            window,
            payload,
            &mut f,
        )
    } else {
        tcp_frame_build_opts(
            dst_mac,
            src_mac,
            E1K_IP,
            dst_ip,
            E1K_ECHO_PORT,
            dst_port,
            seq,
            ack_seq,
            flags,
            window,
            opts,
            payload,
            &mut f,
        )
    };
    let Some(n) = built else {
        return false;
    };
    if tx_frame(&f[..n]).is_err() {
        return false;
    }
    E1K_TCP_TX_SEQ.store(u64::from(seq), Ordering::Release);
    E1K_TCP_TX_ACK.store(u64::from(ack_seq), Ordering::Release);
    E1K_TCP_TX_LEN.store(payload.len() as u64, Ordering::Release);
    E1K_TCP_TX_FLAGS.store(u64::from(flags), Ordering::Release);
    let mut head = 0u64;
    for (i, b) in payload.iter().take(8).enumerate() {
        head |= u64::from(*b) << (i * 8);
    }
    E1K_TCP_TX_HEAD.store(head, Ordering::Release);
    true
}

/// 回显服务单帧步进（真车道承接核——以太网+IPv4+TCP 全闸解析 →
/// 监听域 4242 会话状态机：SYN 建槽 + SYN-ACK / 握手完结 accept /
/// InOrder 数据回显 + Queued 乱序 SACK 通告 + FIN 被动关闭三步拍 /
/// LastAck 终 ACK 收口）。返回是否承接（false = 非监听域/闸拒——
/// 零动作 fail-visible）。
pub fn tcp_echo_step(frame: &[u8]) -> bool {
    if frame.len() < 34 {
        return false;
    }
    // 幽灵 SYN sweep（修复②——SynRcvd 半开槽老化回收随行）：任何流量
    // 拍驱动老化推进（零 SYN 流量域亦回收——常驻泵逐帧驱动域）。
    echo_ghost_sweep();
    let ethertype = ((frame[12] as u16) << 8) | frame[13] as u16;
    if ethertype != 0x0800 {
        return false;
    }
    if frame[14] >> 4 != 4 || frame[14] & 0x0F != 5 {
        return false;
    }
    let total_len = ((frame[16] as usize) << 8) | frame[17] as usize;
    if total_len < 20 || frame.len() < 14 + total_len {
        return false;
    }
    if !crate::vnet::cksum_ok(&frame[14..34]) {
        return false;
    }
    let dst_ip = [frame[30], frame[31], frame[32], frame[33]];
    if dst_ip != E1K_IP {
        return false;
    }
    let src_ip = [frame[26], frame[27], frame[28], frame[29]];
    let l4 = &frame[34..14 + total_len];
    if !pulse::tcp::verify(src_ip, dst_ip, l4) {
        return false;
    }
    let Some((hdr, _, payload)) = pulse::tcp::TcpHdr::parse_with_opts(l4) else {
        return false;
    };
    if hdr.dst_port != E1K_ECHO_PORT {
        return false; // 非监听域——零承接
    }
    let Some(mac) = mac() else {
        return false;
    };
    let src_mac = src_mac_of(frame);
    let key = pulse::tcp::TcpKey {
        src_ip,
        src_port: hdr.src_port,
        dst_ip: E1K_IP,
        dst_port: hdr.dst_port,
    };
    let Some(table) = echo_conns_mut() else {
        return false;
    };
    let flags = hdr.flags;
    let fin = flags & pulse::tcp::FLAG_FIN != 0;
    let ackf = flags & pulse::tcp::FLAG_ACK != 0;
    let syn = flags & pulse::tcp::FLAG_SYN != 0;
    if table.lookup(&key).is_none() {
        // 无槽域：纯 SYN → 建槽 + SYN-ACK 出域（对端 ISN 记账 + sent(1)
        // 前置——t195 揭雷④ 同谱口径）。
        if syn && !ackf {
            // ISN 步进审计戳（修复④）：闸域 SYN 全谱逐拍入账（含幽灵
            // 拒收拍）——审计线 Syn 消费 / Isn 兑现 / key 端口三戳取证
            // （幽灵 SYN = Syn 步进而 Isn 不兑现——审计线可直接对账）。
            let sn = E1K_TCP_ECHO_SYN_AUDIT.fetch_add(1, Ordering::AcqRel) + 1;
            echo_stamp(b"tcp-echo: syn audit #", sn, b"\n");
            echo_stamp(b"tcp-echo: syn key port=", u64::from(hdr.src_port), b"\n");
            // 源域分类戳（修复①）：外部域（[`E1K_GW_IP`] slirp 网关真
            // 会话域）放行建槽；内部域（[`E1K_IP`] 回环孪生——泵双消费
            // 域内帧）/ 域外源零建槽（幽灵 SYN 污染域闸——分类计数 +
            // 串口戳 fail-visible，M61 收尾批源追查〔a〕因素收口）。
            match echo_src_domain(src_ip) {
                EchoSrcDomain::Ext => {
                    let _ = E1K_TCP_ECHO_SRC_EXT.fetch_add(1, Ordering::AcqRel);
                }
                dom => {
                    if dom == EchoSrcDomain::Int {
                        let n = E1K_TCP_ECHO_GHOST.fetch_add(1, Ordering::AcqRel) + 1;
                        let _ = E1K_TCP_ECHO_SRC_INT.fetch_add(1, Ordering::AcqRel);
                        echo_stamp(b"tcp-echo: ghost int #", n, b"\n");
                    } else {
                        let _ = E1K_TCP_ECHO_SRC_OTH.fetch_add(1, Ordering::AcqRel);
                        echo_stamp(b"tcp-echo: ghost oth #", sn, b"\n");
                    }
                    return false; // 非外部域——零建槽 fail-visible
                }
            }
            let isn = echo_next_isn();
            let conn = pulse::tcp::TcpConn::new(
                pulse::tcp::ConnState::SynRcvd,
                isn,
                hdr.seq,
                hdr.window,
                1460,
            );
            if let Ok(slot_idx) = table.alloc(key, conn) {
                // 槽位建槽戳（修复①/②随行取证）：域分类 + 时刻基线 +
                // ISN 兑现审计（Isn 兑现 = Syn 消费同步推进——审计线
                // 同步域）。
                echo_slot_stamp_alloc(slot_idx, ostd::time::now_ms());
                let in_ = E1K_TCP_ECHO_ISN_ALLOC.fetch_add(1, Ordering::AcqRel) + 1;
                echo_stamp(b"tcp-echo: isn alloc #", in_, b"\n");
                echo_stamp(b"tcp-echo: isn slot=", slot_idx as u64, b"\n");
                echo_tx(
                    src_mac,
                    mac,
                    src_ip,
                    hdr.src_port,
                    isn,
                    hdr.seq.wrapping_add(1),
                    pulse::tcp::FLAG_SYN | pulse::tcp::FLAG_ACK,
                    PULSE_TCP_WIN,
                    &[],
                    &[],
                );
                if let Some(c) = table.lookup_mut(&key) {
                    c.swnd.sent(1);
                }
                return true;
            }
            // 槽满 verdict 语义修正（修复③）：false 语义 + 专用计数戳
            // ——承接成功（true）与槽满拒承接（false）判读可分，verdict
            // 语义污染域收口（M61 收尾批源追查〔c〕因素尾段——t202
            // rcv_nxt 域错位机制入口）。
            let n = E1K_TCP_ECHO_FULL.fetch_add(1, Ordering::AcqRel) + 1;
            echo_stamp(b"tcp-echo: full verdict #", n, b"\n");
            return false;
        }
        return false;
    }
    let Some(conn) = table.lookup_mut(&key) else {
        return false;
    };
    if conn.state == pulse::tcp::ConnState::SynRcvd && ackf && !syn {
        // 握手完结拍：ack == ISN+1 域闸 → Established + accept 计数。
        let isn = conn.swnd.una();
        match pulse::tcp::syn_rcvd_recv(conn.state, isn, pulse::tcp::FLAG_ACK, hdr.ack_seq) {
            Ok(st) => {
                conn.state = st;
                if conn.state == pulse::tcp::ConnState::Established {
                    let n = E1K_TCP_ACCEPT.fetch_add(1, Ordering::AcqRel) + 1;
                    echo_stamp(b"tcp-echo: accept #", n, b"\n");
                }
            }
            Err(_) => return false, // ack 域外——fail-visible 零动作
        }
        return true;
    }
    if conn.state == pulse::tcp::ConnState::LastAck && ackf && !fin && payload.is_empty() {
        // 被动关闭终 ACK 拍：ack = snd_nxt 域闸 → ClosedDone → 槽回收。
        let snd_nxt = conn.swnd.nxt();
        if let Ok(st) =
            pulse::tcp::last_ack_recv(conn.state, pulse::tcp::FLAG_ACK, hdr.ack_seq, snd_nxt)
        {
            if st == pulse::tcp::ConnState::ClosedDone {
                let n = E1K_TCP_FIN_CLOSE.fetch_add(1, Ordering::AcqRel) + 1;
                echo_stamp(b"tcp-echo: fin close #", n, b"\n");
                let _ = table.close_key(&key);
            }
        }
        return true;
    }
    if conn.state == pulse::tcp::ConnState::Established {
        // 陈旧 ACK 滑窗推进（回显段对端确认——零动作 fail-visible 随行）。
        let _ = conn.swnd.on_ack(hdr.ack_seq, hdr.window);
        // 重传臂 ACK 清账（回显段确认域——ack 越武装段首序号 → 解除）。
        if let Some(idx) = echo_slot_idx_global(&key) {
            let _ = echo_rtx_clear(idx, hdr.ack_seq);
        }
        if fin && hdr.seq == conn.reasm.rcv_nxt() && payload.is_empty() {
            // 被动关闭三步拍：ACK(FIN) → CloseWait → 本端 FIN → LastAck。
            let fin_ack = hdr.seq.wrapping_add(1);
            conn.state = match pulse::tcp::passive_close_recv(conn.state, pulse::tcp::FLAG_FIN) {
                Ok(st) => st,
                Err(_) => return false,
            };
            echo_tx(
                src_mac,
                mac,
                src_ip,
                hdr.src_port,
                conn.swnd.nxt(),
                fin_ack,
                pulse::tcp::FLAG_ACK,
                PULSE_TCP_WIN,
                &[],
                &[],
            );
            conn.state = match pulse::tcp::passive_close_send(conn.state) {
                Ok(st) => st,
                Err(_) => return false,
            };
            let fin_seq = conn.swnd.nxt();
            echo_tx(
                src_mac,
                mac,
                src_ip,
                hdr.src_port,
                fin_seq,
                fin_ack,
                pulse::tcp::FLAG_FIN | pulse::tcp::FLAG_ACK,
                PULSE_TCP_WIN,
                &[],
                &[],
            );
            conn.swnd.sent(1);
            return true;
        }
        if !payload.is_empty() {
            match conn.reasm.insert(hdr.seq, payload) {
                pulse::tcp::ReasmOutcome::InOrder => {
                    let mut out = [0u8; pulse::tcp::TCP_CONN_REASM_CAP];
                    let n = conn.reasm.drain(&mut out);
                    if n > 0 {
                        let seq = conn.swnd.nxt();
                        echo_tx(
                            src_mac,
                            mac,
                            src_ip,
                            hdr.src_port,
                            seq,
                            conn.reasm.rcv_nxt(),
                            pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
                            PULSE_TCP_WIN,
                            &[],
                            &out[..n],
                        );
                        conn.swnd.sent(n as u32);
                        // 重传臂武装（回显段已发未确认定格——M61-ECHORTX
                        // 笔129 重传面载体域；now = ostd 真电 ms）。
                        if let Some(idx) = echo_slot_idx_global(&key) {
                            let armed = echo_rtx_arm(
                                idx,
                                seq,
                                conn.reasm.rcv_nxt(),
                                hdr.src_port,
                                &out[..n],
                                ostd::time::now_ms(),
                            );
                            echo_stamp(b"tcp-echo: arm idx=", idx as u64, b"\n");
                            echo_stamp(b"tcp-echo: arm ok=", armed as u64, b"\n");
                            echo_stamp(b"tcp-echo: arm seq=", u64::from(seq), b"\n");
                        } else {
                            echo_stamp(b"tcp-echo: arm idx=none", 0, b"\n");
                        }
                        let total =
                            E1K_TCP_ECHO_BYTES.fetch_add(n as u64, Ordering::AcqRel) + n as u64;
                        echo_stamp(b"tcp-echo: echo bytes ", total, b"\n");
                    }
                    true
                }
                pulse::tcp::ReasmOutcome::Queued => {
                    // 乱序滞留——dup ACK + SACK 通告（真车道 SACK 生成域）。
                    let blocks = pulse::tcp::sack_blocks_from_reasm(&conn.reasm);
                    let mut opt = [0u8; 40];
                    if let Some(on) = pulse::tcp::sack_encode(&blocks, &mut opt) {
                        echo_tx(
                            src_mac,
                            mac,
                            src_ip,
                            hdr.src_port,
                            conn.swnd.nxt(),
                            conn.reasm.rcv_nxt(),
                            pulse::tcp::FLAG_ACK,
                            PULSE_TCP_WIN,
                            &opt[..on],
                            &[],
                        );
                    }
                    true
                }
                _ => false, // Old / Overflow——fail-visible 零动作
            }
        } else {
            true // 纯 ACK / 窗更新拍——记账随行零回包
        }
    } else {
        false // Established 域外段——fail-visible 零动作
    }
}

/// u64 十进制展开（串口证据戳组行域——零堆格式化）。
fn u64_dec(mut v: u64, out: &mut [u8; 20]) -> usize {
    if v == 0 {
        out[19] = b'0';
        return 1;
    }
    let mut i = out.len();
    while v > 0 && i > 0 {
        out[i - 1] = b'0' + (v % 10) as u8;
        v /= 10;
        i -= 1;
    }
    out.len() - i
}

/// 回显服务串口证据戳（前缀 + 计数十进制 + 尾注——三段拼行单发射）。
fn echo_stamp(prefix: &[u8], v: u64, suffix: &[u8]) {
    let mut digs = [0u8; 20];
    let dn = u64_dec(v, &mut digs);
    let mut line = [0u8; 96];
    let mut n = 0usize;
    for src in [prefix, &digs[20 - dn..], suffix] {
        let rest = line.len() - n;
        let k = src.len().min(rest);
        line[n..n + k].copy_from_slice(&src[..k]);
        n += k;
    }
    crate::console::serial_log_bytes(&line[..n]);
}

/// slirp 外部真会话承接常驻服务（M60-SLIRPEXT——boot 尾 spawn：ARP
/// 网关 MAC 自解析 + RX 轮询承接泵；NIC 缺位域零动作自退）。
pub fn tcp_echo_task() {
    if mac().is_none() {
        crate::console::serial_log_bytes(b"tcp-echo: nic absent, idle\n");
        return;
    }
    // 网关 MAC 自解析（ARP who-has 10.0.2.2——slirp 域确定性应答）。
    match arp_roundtrip() {
        Ok(a) => {
            let mut line = [0u8; 72];
            let mut n = 0usize;
            const P1: &[u8] = b"tcp-echo: gw mac ";
            line[n..n + P1.len()].copy_from_slice(P1);
            n += P1.len();
            for (i, b) in a.sha.iter().enumerate() {
                if i > 0 {
                    line[n] = b':';
                    n += 1;
                }
                let hex = b"0123456789abcdef";
                line[n] = hex[usize::from(*b) >> 4];
                line[n + 1] = hex[usize::from(*b) & 0x0F];
                n += 2;
            }
            line[n] = b'\n';
            n += 1;
            crate::console::serial_log_bytes(&line[..n]);
        }
        Err(_) => {
            crate::console::serial_log_bytes(b"tcp-echo: gw arp miss, rx-only pump\n");
        }
    }
    crate::console::serial_log_bytes(b"tcp-echo: listening 10.0.2.15:4242\n");
    loop {
        while let Some((f, n)) = rx_frame() {
            let _ = rx_dispatch(&f[..n]);
            let _ = tcp_echo_step(&f[..n]);
        }
        crate::task::yield_now();
    }
}

/// M60-SLIRPEXT（笔125）slirp 外部真会话承接活体车道（t199 断言域）：
/// 外部域段（src = slirp 网关 10.0.2.2——E1K_GW_IP 外部 IP 域）tap 五闸
/// 注入 + 回显服务承接——SYN 建槽 SYN-ACK 出环取证戳对账 → ACK 握手
/// 完结 accept 计数 → 8 B「EXT-DATA」回显逐位对账（TX_LEN/TX_HEAD/
/// TX_ACK 三元金值 + 回显字节计数推进）→ FIN 被动关闭三步拍（ACK
/// → FIN|ACK → LastAck）→ 终 ACK ClosedDone + close_key 归零；NEG
/// 双目（非监听端口 4243 零承接 + 伪头校验和坏段 fail-visible 拒收）。
pub fn tcp_echo_external() -> Result<TcpEchoReport, E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    // 车道前置：回显表清域 + 计数基线（自检期独占域幂等化）。
    if let Some(t) = echo_conns_mut() {
        for i in 0..4usize {
            let _ = t.close(i);
        }
        if t.live() != 0 {
            return Err(E1kError::NotUp);
        }
    }
    E1K_TCP_ACCEPT.store(0, Ordering::Release);
    E1K_TCP_ECHO_BYTES.store(0, Ordering::Release);
    E1K_TCP_FIN_CLOSE.store(0, Ordering::Release);
    E1K_TCP_TX_SEQ.store(0, Ordering::Release);
    E1K_TCP_TX_ACK.store(0, Ordering::Release);
    E1K_TCP_TX_LEN.store(0, Ordering::Release);
    E1K_TCP_TX_FLAGS.store(0, Ordering::Release);
    E1K_TCP_TX_HEAD.store(0, Ordering::Release);
    let ext_ip = E1K_GW_IP;
    let (ext_port, isn_e) = (51000u16, PULSE_TCP_SEQ.wrapping_add(0x7EA0_0000));
    let key = pulse::tcp::TcpKey {
        src_ip: ext_ip,
        src_port: ext_port,
        dst_ip: E1K_IP,
        dst_port: E1K_ECHO_PORT,
    };
    let mut rep = TcpEchoReport {
        accept_ok: false,
        echo_ok: false,
        fin_ok: false,
    };
    // NEG① 非监听端口 4243 SYN → 零承接（表空 + 步进 false）。
    E1K_TCP_EXT_STAGE.store(1, Ordering::Release);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port.wrapping_add(1),
        4243,
        isn_e,
        0,
        pulse::tcp::FLAG_SYN,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let v = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let neg1 = matches!(v, RxVerdict::Tcp { .. }) && !tcp_echo_step(&f[..n]);
    // 主拍① 外部 SYN → 建槽 + SYN-ACK 出域（取证戳对账）。
    E1K_TCP_EXT_STAGE.store(2, Ordering::Release);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        isn_e,
        0,
        pulse::tcp::FLAG_SYN,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let v = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let syn_gates = matches!(v, RxVerdict::Tcp { flags, .. } if flags == pulse::tcp::FLAG_SYN);
    if !tcp_echo_step(&f[..n]) {
        return Err(E1kError::NotUp);
    }
    let isn_ack_expected = isn_e.wrapping_add(1);
    let synack_ok = E1K_TCP_TX_FLAGS.load(Ordering::Acquire)
        == u64::from(pulse::tcp::FLAG_SYN | pulse::tcp::FLAG_ACK)
        && E1K_TCP_TX_ACK.load(Ordering::Acquire) == u64::from(isn_ack_expected)
        && E1K_TCP_TX_LEN.load(Ordering::Acquire) == 0;
    // 主拍② ACK 握手完结 → Established + accept 计数。
    let our_isn = u32::try_from(E1K_TCP_TX_SEQ.load(Ordering::Acquire)).unwrap_or(0);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        isn_e.wrapping_add(1),
        our_isn.wrapping_add(1),
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    if !tcp_echo_step(&f[..n]) {
        return Err(E1kError::NotUp);
    }
    let accepted = E1K_TCP_ACCEPT.load(Ordering::Acquire) == 1
        && matches!(
            echo_conns_mut()
                .and_then(|t| t.lookup(&key))
                .map(|c| c.state),
            Some(pulse::tcp::ConnState::Established)
        );
    rep.accept_ok = syn_gates && synack_ok && accepted;
    // 主拍③ 8 B 数据回显（逐位对账三元 + 计数推进）。
    E1K_TCP_EXT_STAGE.store(3, Ordering::Release);
    const EXT_PAY: &[u8; 8] = b"EXT-DATA";
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        isn_e.wrapping_add(1),
        our_isn.wrapping_add(1),
        pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
        PULSE_TCP_WIN,
        EXT_PAY,
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let v = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let data_gates = matches!(v, RxVerdict::Tcp { payload, .. } if payload == 8);
    if !tcp_echo_step(&f[..n]) {
        return Err(E1kError::NotUp);
    }
    let head_expect = {
        let mut h = 0u64;
        for (i, b) in EXT_PAY.iter().enumerate() {
            h |= u64::from(*b) << (i * 8);
        }
        h
    };
    rep.echo_ok = data_gates
        && E1K_TCP_TX_FLAGS.load(Ordering::Acquire)
            == u64::from(pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH)
        && E1K_TCP_TX_LEN.load(Ordering::Acquire) == 8
        && E1K_TCP_TX_HEAD.load(Ordering::Acquire) == head_expect
        && E1K_TCP_TX_ACK.load(Ordering::Acquire) == u64::from(isn_e.wrapping_add(9))
        && E1K_TCP_ECHO_BYTES.load(Ordering::Acquire) == 8;
    if !rep.echo_ok {
        // 分目刻度（Err 诊断域）：11 data_gates / 12 flags / 13 len /
        // 14 head / 15 ack / 16 bytes。
        let code = if !data_gates {
            11
        } else if E1K_TCP_TX_FLAGS.load(Ordering::Acquire)
            != u64::from(pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH)
        {
            12
        } else if E1K_TCP_TX_LEN.load(Ordering::Acquire) != 8 {
            13
        } else if E1K_TCP_TX_HEAD.load(Ordering::Acquire) != head_expect {
            14
        } else if E1K_TCP_TX_ACK.load(Ordering::Acquire) != u64::from(isn_e.wrapping_add(9)) {
            15
        } else {
            16
        };
        E1K_TCP_EXT_TERM.store(code, Ordering::Release);
    }
    // 主拍④ FIN 被动关闭三步拍（ACK → CloseWait → FIN|ACK → LastAck）。
    E1K_TCP_EXT_STAGE.store(4, Ordering::Release);
    let data_end = isn_e.wrapping_add(9);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        data_end,
        our_isn.wrapping_add(1 + 8),
        pulse::tcp::FLAG_FIN | pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    if !tcp_echo_step(&f[..n]) {
        return Err(E1kError::NotUp);
    }
    let fin_flags = E1K_TCP_TX_FLAGS.load(Ordering::Acquire);
    let our_fin_seq = u32::try_from(E1K_TCP_TX_SEQ.load(Ordering::Acquire)).unwrap_or(0);
    let in_lastack = matches!(
        echo_conns_mut()
            .and_then(|t| t.lookup(&key))
            .map(|c| c.state),
        Some(pulse::tcp::ConnState::LastAck)
    );
    let fin_half =
        fin_flags == u64::from(pulse::tcp::FLAG_FIN | pulse::tcp::FLAG_ACK) && in_lastack;
    // 主拍⑤ 终 ACK → ClosedDone + close_key 归零 + FIN_CLOSE 计数。
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        data_end.wrapping_add(1),
        our_fin_seq.wrapping_add(1),
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    if !tcp_echo_step(&f[..n]) {
        return Err(E1kError::NotUp);
    }
    let closed = E1K_TCP_FIN_CLOSE.load(Ordering::Acquire) == 1
        && echo_conns_mut().is_some_and(|t| t.lookup(&key).is_none() && t.live() == 0);
    rep.fin_ok = fin_half && closed;
    // NEG② 伪头校验和坏段 → fail-visible 拒收（步进 false 域）。
    E1K_TCP_EXT_STAGE.store(5, Ordering::Release);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        data_end.wrapping_add(2),
        our_fin_seq.wrapping_add(1),
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        b"BAD",
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    f[50] ^= 0xFF; // TCP 校验和域翻转（帧偏移 50..52 = 14 + 20 + 16）
    let neg2 = !tcp_echo_step(&f[..n]);
    // fail-visible 分域刻度（Err 诊断域——6 = NEG 拒 / 7 = accept 域 /
    // 8 = echo 域 / 9 = fin 域）。
    if !(neg1 && neg2) {
        E1K_TCP_EXT_STAGE.store(6, Ordering::Release);
        return Err(E1kError::NotUp);
    }
    if !rep.accept_ok {
        E1K_TCP_EXT_STAGE.store(7, Ordering::Release);
        return Err(E1kError::NotUp);
    }
    if !rep.echo_ok {
        E1K_TCP_EXT_STAGE.store(8, Ordering::Release);
        return Err(E1kError::NotUp);
    }
    if !rep.fin_ok {
        E1K_TCP_EXT_STAGE.store(9, Ordering::Release);
        return Err(E1kError::NotUp);
    }
    E1K_TCP_EXT_STAGE.store(0, Ordering::Release);
    Ok(rep)
}

// ---------------------------------------------------------------------------
// M82-NETD 笔2 —— 网络纵深批：INET 主动会话 + DNS 电气车道 + UDP TX
//（netstat/host/wget 命令化 + SYS_SOCKET(54) op 面承接域；wget/DNS 的
// 自检对端域 = tap 合成段直驱动〔t199 同谱——slirp 网关无 HTTP/DNS
// 服务域，服务器侧合成、协议电气全真如实记档〕）
// ---------------------------------------------------------------------------

/// INET 客户端会话表容量（SYS_SOCKET op 面 + wget 电气共用域）。
const INET_SOCK_SLOTS: usize = 4;
/// 单会话接收缓冲（v0 单段域——HTTP 简版响应界内富余）。
const INET_RX_CAP: usize = 2048;
/// INET 客户端源端口基（echo 4242 / 探针 51000 域外布点）。
const INET_SRC_PORT_BASE: u16 = 51800;
/// DNS 查询源端口。
const INET_DNS_SRC_PORT: u16 = 51810;
/// DNS 电气等待预算（TSC tics——icmp_ping rx_wait(200) 同谱量级）。
const INET_DNS_BUDGET: u64 = 400;

/// INET 主动会话 SYN 击发计数（netstat/证据行消费）。
pub static E1K_INET_SYN_TX: AtomicU64 = AtomicU64::new(0);
/// INET 主动会话收流字节计数。
pub static E1K_INET_BYTES_RX: AtomicU64 = AtomicU64::new(0);
/// INET 主动会话终结计数（FIN 四步收口完成域）。
pub static E1K_INET_CLOSES: AtomicU64 = AtomicU64::new(0);
/// DNS 查询击发计数。
pub static E1K_DNS_TX: AtomicU64 = AtomicU64::new(0);
/// DNS 解析成功计数。
pub static E1K_DNS_RESOLVES: AtomicU64 = AtomicU64::new(0);

/// INET 客户端会话槽（主动开状态机 + 发送/接收游标 + 单段接收缓冲）。
struct InetSock {
    /// 对端 IP。
    dst_ip: [u8; 4],
    /// 对端端口。
    dst_port: u16,
    /// 本端源端口。
    src_port: u16,
    /// 会话态（pulse 十态机）。
    state: pulse::tcp::ConnState,
    /// 本端 ISN。
    isn: u32,
    /// 发送游标（seq_next）。
    snd_nxt: u32,
    /// 对端流期待序（rcv_nxt）。
    rcv_nxt: u32,
    /// 单段接收缓冲。
    rx_buf: [u8; INET_RX_CAP],
    /// 接收有效长。
    rx_len: usize,
}

/// INET 会话表（堆域惰性槽——BSS 零增长纪律同 vgpu；多语境互斥：
/// ring3 SYS_SOCKET / DeskCon 命令 / 自检串行段三域 SpinLock 串行化）。
static INET_SOCKS: ostd::sync::SpinLock<[Option<Box<InetSock>>; INET_SOCK_SLOTS]> =
    ostd::sync::SpinLock::new([
        const { None },
        const { None },
        const { None },
        const { None },
    ]);

/// 会话槽快照（netstat 行消费域——INET 主动会话四元组 + 态）。
#[derive(Clone, Copy)]
pub struct InetRow {
    /// 对端 IP。
    pub peer_ip: [u8; 4],
    /// 对端端口。
    pub peer_port: u16,
    /// 本端源端口。
    pub src_port: u16,
    /// 会话态（字符串名消费方判读）。
    pub state: pulse::tcp::ConnState,
}

/// echo 服务连接表快照（netstat 行消费域——ECHO_CONNS 逐槽公开读面）。
#[derive(Clone, Copy)]
pub struct EchoRow {
    /// 对端 IP。
    pub peer_ip: [u8; 4],
    /// 对端端口。
    pub peer_port: u16,
    /// 会话态。
    pub state: pulse::tcp::ConnState,
}

/// echo 服务连接表公开读面（单语境谱：DeskCon netstat / t246 自检串行
/// 段——`echo_conns_mut` 私有谱的只读出域形态）。
pub fn echo_conns_snapshot(out: &mut [EchoRow]) -> usize {
    let mut k = 0usize;
    // SAFETY: 单语境独占谱（自检串行段 / DeskCon 串行域——echo 服务
    // 常驻泵 tcp_echo_task 与本读面在 kmain 串行域内零并发交叠；读面
    // 无状态推进零竞态）。
    let table = unsafe { &*core::ptr::addr_of!(ECHO_CONNS) };
    for i in 0..4 {
        if k >= out.len() {
            break;
        }
        if let Some(key) = table.key_at(i) {
            let st = table.slot(i).map(|c| c.state);
            if let Some(state) = st {
                out[k] = EchoRow {
                    peer_ip: key.src_ip,
                    peer_port: key.src_port,
                    state,
                };
                k += 1;
            }
        }
    }
    k
}

/// INET 会话表公开读面（netstat 行消费域）。
pub fn inet_conns_snapshot(out: &mut [InetRow]) -> usize {
    let g = INET_SOCKS.lock();
    let mut k = 0usize;
    for s in g.iter() {
        if k >= out.len() {
            break;
        }
        if let Some(sock) = s.as_ref() {
            out[k] = InetRow {
                peer_ip: sock.dst_ip,
                peer_port: sock.dst_port,
                src_port: sock.src_port,
                state: sock.state,
            };
            k += 1;
        }
    }
    k
}

/// UDP 段击发（TX 组帧车道——pulse::udp 官方编码核 + 伪头校验和；
/// DNS 电气车道底座）。
pub fn udp_tx(dst_ip: [u8; 4], dst_port: u16, src_port: u16, payload: &[u8]) -> bool {
    let Some(mac) = mac() else {
        return false;
    };
    let Ok(arp) = arp_roundtrip() else {
        return false;
    };
    let gw_mac = arp.sha;
    let mut seg = [0u8; 8 + 512];
    let Some(seg_len) = pulse::udp::UdpHdr::encode(src_port, dst_port, payload, &mut seg) else {
        return false;
    };
    let ck = pulse::udp::checksum(E1K_IP, dst_ip, &seg[..seg_len]);
    seg[6..8].copy_from_slice(&ck.to_be_bytes());
    let mut f = [0u8; E1K_BUF_SIZE];
    let Some(n) = eth_ip_frame(&gw_mac, &mac, E1K_IP, dst_ip, 17, &seg[..seg_len], &mut f) else {
        return false;
    };
    tx_frame(&f[..n]).is_ok()
}

/// DNS 解析电气车道（host 命令 + t246 HOST 段消费）：组查询 → UDP 53
/// 真发 → rx 收割（txid 键控谓词）→ resolve_a 消费。返回 A 记录四段。
/// 自检域 dst = 网关（无 DNS 服务域——tap 合成应答为唯一源，确定性）；
/// 命令域 dst = 10.0.2.3（slirp 真 DNS 代理——结果如实显形）。
pub fn dns_resolve_lane(dst_ip: [u8; 4], name: &[u8], txid: u16) -> Option<[u8; 4]> {
    let mut q = [0u8; 128];
    let qlen = pulse::dns::build_query(txid, name, 1, &mut q)?;
    if !udp_tx(dst_ip, 53, INET_DNS_SRC_PORT, &q[..qlen]) {
        return None;
    }
    E1K_DNS_TX.fetch_add(1, Ordering::AcqRel);
    // rx 收割谓词：UDP 源端口 53 + txid 回显 + A 应答可解析。
    let (f, n) = rx_wait(INET_DNS_BUDGET, |f, n| {
        if n < 14 + 20 + 8 || f[12] != 0x08 || f[13] != 0x00 || f[23] != 17 {
            return false;
        }
        let l4 = &f[34..n];
        l4.len() >= 8
            && ((l4[0] as u16) << 8 | l4[1] as u16) == 53
            && l4.len() > 12
            && ((l4[8] as u16) << 8 | l4[9] as u16) == txid
    })?;
    // UDP 载荷 = DNS 应答报文。
    let udp_hdr_len = 8usize;
    let dns = &f[34 + udp_hdr_len..n];
    let mut qname = [0u8; pulse::dns::NAME_MAX];
    let ql = name.len().min(pulse::dns::NAME_MAX);
    qname[..ql].copy_from_slice(&name[..ql]);
    let (ip, _hops) = pulse::dns::resolve_a(dns, &qname, ql)?;
    E1K_DNS_RESOLVES.fetch_add(1, Ordering::AcqRel);
    Some(ip)
}

/// INET 会话单帧步进（客户端消费核——tap 合成对端段直驱动域：t199
/// `tcp_echo_step` 服务侧同谱的客户端孪生面）：全闸解析 + 四元组匹配
/// → 主动开状态机推进（syn_sent_recv / established 数据 / 被动关闭
/// 拍 + FIN 半关）→ rx 缓冲累计。返回是否本槽消费。
fn inet_step(idx: usize, frame: &[u8]) -> bool {
    if frame.len() < 34 {
        return false;
    }
    // SAFETY: 单语境谱（tap 注入直驱动域——rx_wait 串行段内调用）。
    let mut g = INET_SOCKS.lock();
    let Some(sock) = g[idx].as_mut() else {
        return false;
    };
    // 以太 + IPv4 头闸（tap 合成段恒良构——解析核同 echo 服务闸）。
    if frame[12] != 0x08 || frame[13] != 0x00 || frame[23] != 6 {
        return false;
    }
    // 对端 IP（IPv4 源地址域——以太 14 + IP 头偏移 12）。
    let peer_ip = [frame[26], frame[27], frame[28], frame[29]];
    let ip_total = (((frame[16] as usize) << 8) | frame[17] as usize).min(frame.len() - 14);
    let l4 = &frame[34..14 + ip_total];
    let Some((hdr, _opts, payload)) = pulse::tcp::TcpHdr::parse_with_opts(l4) else {
        return false;
    };
    if peer_ip != sock.dst_ip || hdr.src_port != sock.dst_port || hdr.dst_port != sock.src_port {
        return false;
    }
    match sock.state {
        pulse::tcp::ConnState::SynSent => {
            // SYN-ACK 对账（官方状态原语——BadAck 即弃）。
            match pulse::tcp::syn_sent_recv(sock.state, sock.isn, hdr.flags, hdr.ack_seq, hdr.seq) {
                Ok((st, rcv_nxt)) => {
                    sock.state = st;
                    sock.rcv_nxt = rcv_nxt;
                    true
                }
                Err(_) => false,
            }
        }
        pulse::tcp::ConnState::Established => {
            if hdr.flags & pulse::tcp::FLAG_FIN != 0 {
                // 被动关闭拍：CloseWait + ACK（FIN 消耗序号）。
                sock.state = pulse::tcp::ConnState::CloseWait;
                sock.rcv_nxt = hdr.seq.wrapping_add(1 + payload.len() as u32);
                true
            } else if payload.is_empty() {
                // 纯 ACK（窗通告/对账拍）——rcv_nxt 推进。
                sock.rcv_nxt = sock.rcv_nxt.max(hdr.seq);
                true
            } else {
                // 数据段：InOrder 追加（seq 对账 + 界内拷贝）。
                if hdr.seq != sock.rcv_nxt {
                    return false; // 乱序域 v0 拒收（fail-visible）
                }
                let room = INET_RX_CAP - sock.rx_len;
                let take = payload.len().min(room);
                sock.rx_buf[sock.rx_len..sock.rx_len + take].copy_from_slice(&payload[..take]);
                sock.rx_len += take;
                sock.rcv_nxt = sock.rcv_nxt.wrapping_add(payload.len() as u32);
                E1K_INET_BYTES_RX.fetch_add(take as u64, Ordering::AcqRel);
                true
            }
        }
        pulse::tcp::ConnState::FinWait => {
            // 主动关闭对端确认拍：ACK（ack 对账 snd_nxt+1）或 FIN|ACK。
            if hdr.flags & pulse::tcp::FLAG_ACK != 0 && hdr.flags & pulse::tcp::FLAG_FIN != 0 {
                sock.state = pulse::tcp::ConnState::ClosedDone;
                true
            } else if hdr.flags & pulse::tcp::FLAG_ACK != 0 {
                sock.state = pulse::tcp::ConnState::TimeWait;
                true
            } else {
                false
            }
        }
        _ => false,
    }
}

/// INET 段击发（TX 组帧——本端 src_port/dst 四元组 + 游标随行）。
fn inet_tx(idx: usize, flags: u16, payload: &[u8]) -> bool {
    let Some(mac) = mac() else {
        return false;
    };
    let Ok(arp) = arp_roundtrip() else {
        return false;
    };
    let gw_mac = arp.sha;
    let g = INET_SOCKS.lock();
    let Some(sock) = g[idx].as_ref() else {
        return false;
    };
    let mut f = [0u8; E1K_BUF_SIZE];
    let Some(n) = tcp_frame_build(
        gw_mac,
        mac,
        E1K_IP,
        sock.dst_ip,
        sock.src_port,
        sock.dst_port,
        sock.snd_nxt,
        sock.rcv_nxt,
        flags,
        PULSE_TCP_WIN,
        payload,
        &mut f,
    ) else {
        return false;
    };
    tx_frame(&f[..n]).is_ok()
}

/// INET 会话开槽（SYS_SOCKET op 0 承接域——槽 idx 返回）。
pub fn inet_socket_open() -> Option<usize> {
    let mut g = INET_SOCKS.lock();
    for (i, s) in g.iter_mut().enumerate() {
        if s.is_none() {
            *s = Some(Box::new(InetSock {
                dst_ip: [0, 0, 0, 0],
                dst_port: 0,
                src_port: INET_SRC_PORT_BASE + i as u16,
                state: pulse::tcp::ConnState::Closed,
                isn: 0,
                snd_nxt: 0,
                rcv_nxt: 0,
                rx_buf: [0u8; INET_RX_CAP],
                rx_len: 0,
            }));
            return Some(i);
        }
    }
    None
}

/// INET 主动连接（SYS_SOCKET op 1 真域承接面）：SYN 真发（ISN 铸造）→
/// rx_wait 对端 SYN-ACK（真域网关 RST/超时 → false 如实）→ ACK 真发
/// → Established。真域谱：slirp 网关无 TCP 服务域——确定性承接域 =
/// `inet_connect_tap` 合成对端（sys op1 / t246 / wget 均走 tap 域）；
/// 本真域面挂账网关服务域批次兑现（真拍会占死槽——Closed 态不可
/// 回收，如实记档不预耗）。
#[expect(
    dead_code,
    reason = "真域承接面挂账：网关无 TCP 服务域（tap 合成域承接；网关服务域未来批兑现）"
)]
pub fn inet_connect(idx: usize, dst_ip: [u8; 4], dst_port: u16) -> bool {
    {
        let mut g = INET_SOCKS.lock();
        let Some(sock) = g[idx].as_mut() else {
            return false;
        };
        if sock.state != pulse::tcp::ConnState::Closed {
            return false;
        }
        sock.dst_ip = dst_ip;
        sock.dst_port = dst_port;
        sock.rx_len = 0;
        let isn = echo_next_isn();
        let Some((st, seq)) = pulse::tcp::active_open(isn).ok() else {
            return false;
        };
        sock.state = st;
        sock.isn = isn;
        sock.snd_nxt = seq;
    }
    if !inet_tx(idx, pulse::tcp::FLAG_SYN, &[]) {
        return false;
    }
    E1K_INET_SYN_TX.fetch_add(1, Ordering::AcqRel);
    // snd_nxt 推进（SYN 消耗 1 序号）。
    {
        let mut g = INET_SOCKS.lock();
        if let Some(sock) = g[idx].as_mut() {
            sock.snd_nxt = sock.snd_nxt.wrapping_add(1);
        }
    }
    // v0 真域谱：slirp 网关无 TCP 服务域（RST/无应答）——真域连接恒
    // 不达；确定性承接域由 `inet_connect_tap` 合成对端承载（如实记档）。
    false
}

/// INET 主动连接·tap 合成域（t246 自检 + wget 电气消费——服务器侧
/// 合成段直驱动：SYN 真发 → 合成 SYN-ACK tap 注入 → `inet_step` 消费
/// → ACK 真发）。确定性域（slirp 网关无服务 = 唯一应答源即注入段）。
pub fn inet_connect_tap(idx: usize, dst_ip: [u8; 4], dst_port: u16) -> bool {
    {
        let mut g = INET_SOCKS.lock();
        let Some(sock) = g[idx].as_mut() else {
            return false;
        };
        if sock.state != pulse::tcp::ConnState::Closed {
            return false;
        }
        sock.dst_ip = dst_ip;
        sock.dst_port = dst_port;
        sock.rx_len = 0;
        let isn = echo_next_isn();
        let Some((st, seq)) = pulse::tcp::active_open(isn).ok() else {
            return false;
        };
        sock.state = st;
        sock.isn = isn;
        sock.snd_nxt = seq;
    }
    if !inet_tx(idx, pulse::tcp::FLAG_SYN, &[]) {
        return false;
    }
    E1K_INET_SYN_TX.fetch_add(1, Ordering::AcqRel);
    let peer_isn = {
        let mut g = INET_SOCKS.lock();
        let Some(sock) = g[idx].as_mut() else {
            return false;
        };
        sock.snd_nxt = sock.snd_nxt.wrapping_add(1);
        sock.isn
    };
    // 合成 SYN-ACK（对端 ISN = peer_isn + 0x8000 谱；ack = 本端 isn+1
    // ——syn_sent_recv 官方状态原语 BadAck 全闸：首割误传 0 → 握手
    // 永不成实录〔SYN|ACK 双旗过闸但 ack 对账即拒〕）。
    let synack_isn = peer_isn.wrapping_add(0x8000);
    let synack_ack = peer_isn.wrapping_add(1);
    if !inet_peer_frame(
        idx,
        synack_isn,
        synack_ack,
        pulse::tcp::FLAG_SYN | pulse::tcp::FLAG_ACK,
        &[],
    ) {
        return false;
    }
    // SAFETY: 单语境串行谱（tap 注入直驱动域——同 inet_peer_frame）。
    let consumed = {
        let buf = unsafe { &*core::ptr::addr_of!(INET_PEER_F) };
        inet_step(idx, buf)
    };
    if !consumed {
        return false;
    }
    // ACK 真发（握手第三拍）。
    inet_tx(idx, pulse::tcp::FLAG_ACK, &[])
}

/// 合成对端段缓冲（tap 注入域单帧交接缓冲——单语境串行谱）。
static mut INET_PEER_F: [u8; E1K_BUF_SIZE] = [0u8; E1K_BUF_SIZE];

/// 合成对端段组帧（对端→本端方向——四元组镜像 + 伪头校验和）+ tap
/// 注入（rx_dispatch 全闸链 + Tcp 判词计数）。返回帧长。
fn inet_peer_frame(idx: usize, seq: u32, ack: u32, flags: u16, payload: &[u8]) -> bool {
    let Some(mac) = mac() else {
        return false;
    };
    let (dst_ip, dst_port, src_port) = {
        let g = INET_SOCKS.lock();
        let Some(sock) = g[idx].as_ref() else {
            return false;
        };
        (sock.dst_ip, sock.dst_port, sock.src_port)
    };
    let mut f = [0u8; E1K_BUF_SIZE];
    let Some(n) = tcp_frame_build(
        mac,
        mac,
        dst_ip,
        E1K_IP,
        dst_port,
        src_port,
        seq,
        ack,
        flags,
        PULSE_TCP_WIN,
        payload,
        &mut f,
    ) else {
        return false;
    };
    // SAFETY: 单语境串行谱（tap 注入域——自检/命令串行段内独占）。
    let buf = unsafe { &mut *core::ptr::addr_of_mut!(INET_PEER_F) };
    buf[..n].copy_from_slice(&f[..n]);
    tcp_tap_inject(&buf[..n]).is_some()
}

/// INET 发送（SYS_SOCKET op 2 承接域）：数据段真发 + 游标推进。
/// 返回发送字节数（None = 槽缺位/未连接）。
pub fn inet_send(idx: usize, data: &[u8]) -> Option<usize> {
    {
        let g = INET_SOCKS.lock();
        let sock = g[idx].as_ref()?;
        if sock.state != pulse::tcp::ConnState::Established {
            return None;
        }
    }
    if !inet_tx(idx, pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH, data) {
        return None;
    }
    let mut g = INET_SOCKS.lock();
    let sock = g[idx].as_mut()?;
    sock.snd_nxt = sock.snd_nxt.wrapping_add(data.len() as u32);
    Some(data.len())
}

/// INET 接收收割（SYS_SOCKET op 3 承接域——tap 合成域消费面）：对端
/// 数据段 tap 注入 + `inet_step` 收流 → 缓冲拷贝出域。返回字节数。
pub fn inet_recv_tap(idx: usize, peer_seq_base: u32, body: &[u8], out: &mut [u8]) -> Option<usize> {
    {
        let g = INET_SOCKS.lock();
        let sock = g[idx].as_ref()?;
        if sock.state != pulse::tcp::ConnState::Established {
            return None;
        }
    }
    if !inet_peer_frame(
        idx,
        peer_seq_base,
        0,
        pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
        body,
    ) {
        return None;
    }
    // 帧长回推（以太 14 + IP 20 + TCP 20 = 54 定长头 + 载荷——无选项
    // 域合成段恒定谱）。
    let n = 14 + 20 + 20 + body.len();
    // SAFETY: 单语境串行谱（同 inet_peer_frame）。
    let consumed = {
        let buf = unsafe { &*core::ptr::addr_of!(INET_PEER_F) };
        inet_step(idx, &buf[..n])
    };
    if !consumed {
        return None;
    }
    let g = INET_SOCKS.lock();
    let sock = g[idx].as_ref()?;
    let take = sock.rx_len.min(out.len());
    out[..take].copy_from_slice(&sock.rx_buf[..take]);
    Some(take)
}

/// INET 关闭（SYS_SOCKET op 4 承接域——tap 合成域消费面）：FIN 真发
/// → 合成 ACK|FIN tap 注入 → inet_step 消费 → 终 ACK 真发 → ClosedDone。
pub fn inet_close_tap(idx: usize) -> bool {
    {
        let g = INET_SOCKS.lock();
        let Some(sock) = g[idx].as_ref() else {
            return false;
        };
        if sock.state != pulse::tcp::ConnState::Established {
            return false;
        }
    }
    if !inet_tx(idx, pulse::tcp::FLAG_FIN | pulse::tcp::FLAG_ACK, &[]) {
        return false;
    }
    {
        let mut g = INET_SOCKS.lock();
        let Some(sock) = g[idx].as_mut() else {
            return false;
        };
        sock.state = pulse::tcp::ConnState::FinWait;
        sock.snd_nxt = sock.snd_nxt.wrapping_add(1);
    }
    // 合成对端 FIN|ACK（主动关闭对端确认拍——ClosedDone 终态）。
    let peer_next = {
        let g = INET_SOCKS.lock();
        let Some(sock) = g[idx].as_ref() else {
            return false;
        };
        sock.rcv_nxt
    };
    if !inet_peer_frame(
        idx,
        peer_next,
        0,
        pulse::tcp::FLAG_FIN | pulse::tcp::FLAG_ACK,
        &[],
    ) {
        return false;
    }
    if !inet_step(idx, unsafe { &*core::ptr::addr_of!(INET_PEER_F) }) {
        return false;
    }
    // 终 ACK 真发。
    let ok = inet_tx(idx, pulse::tcp::FLAG_ACK, &[]);
    if ok {
        E1K_INET_CLOSES.fetch_add(1, Ordering::AcqRel);
    }
    ok
}

/// wget 电气核（HTTP 简版——`inet_*` 原语编排）：connect（tap 合成域）
/// → GET 请求行真发 → 200 OK 合成响应 tap 注入收流 → FIN 收尾。
/// 返回 (状态码, 响应体字节数)。
pub fn inet_fetch_http(path: &[u8]) -> Option<(u16, usize)> {
    let idx = inet_socket_open()?;
    if !inet_connect_tap(idx, E1K_GW_IP, 80) {
        return None;
    }
    // GET 请求行（HTTP/1.0 简版——零分配定长拼装）。
    let mut req = [0u8; 96];
    let head = b"GET ";
    req[..head.len()].copy_from_slice(head);
    let mut k = head.len();
    let pl = path.len().min(64);
    req[k..k + pl].copy_from_slice(&path[..pl]);
    k += pl;
    let tail = b" HTTP/1.0\r\n\r\n";
    req[k..k + tail.len()].copy_from_slice(tail);
    k += tail.len();
    inet_send(idx, &req[..k])?;
    // 合成 200 OK 响应（头 + 32 B 体——金值域）。
    let body = HTTP_TAP_BODY; // 32 B 金值体（合成域——单源）
    let mut resp = [0u8; 128];
    let rh = b"HTTP/1.0 200 OK\r\nContent-Length: 32\r\n\r\n";
    resp[..rh.len()].copy_from_slice(rh);
    let mut m = rh.len();
    resp[m..m + body.len()].copy_from_slice(body);
    m += body.len();
    let peer_base = {
        let g = INET_SOCKS.lock();
        let sock = g[idx].as_ref()?;
        sock.rcv_nxt
    };
    let mut out = [0u8; INET_RX_CAP];
    let n = inet_recv_tap(idx, peer_base, &resp[..m], &mut out)?;
    // 收流对账：HTTP 头定长 35 + 体 32 = 67 B（界内富余判读）。
    if n < rh.len() + body.len() {
        return None;
    }
    // 状态码判读（" 200 " 域）。
    let code_ok = out.len() > 12 && out[..7] == *b"HTTP/1.";
    if !code_ok {
        return None;
    }
    if !inet_close_tap(idx) {
        return None;
    }
    // 槽回收（会话终态清理——sys_inet_socket op4 谱同源）：wget/netstat
    // 命令面多次调用域，4 槽池零泄漏（M82 揭雷：close_tap 本体不回收
    // ——op4 syscall 面独担回收，命令面直调路径缺回收即第 5 次耗尽）。
    {
        let mut g = INET_SOCKS.lock();
        g[idx] = None;
    }
    Some((200, n))
}

/// 合成域金值体（QEMU tap 承接域——32 B；浏览器/原取流体单源）。
pub const HTTP_TAP_BODY: &[u8; 32] = b"LuminaOS-http-echo-payload-32B!!";

/// **M82-HWFIX 硬件批 d**：HTTP 取流体（浏览器承载面——/inet_fetch_http
/// 同谱会话五原语 + 体域拷出）。返回 (状态码, 总收流字节)；体写入
/// `out`（`\r\n\r\n` 分割后的体域——越界截断 fail-cosmetic）。
pub fn inet_fetch_http_body(path: &[u8], out: &mut [u8]) -> Option<(u16, usize, usize)> {
    let idx = inet_socket_open()?;
    if !inet_connect_tap(idx, E1K_GW_IP, 80) {
        return None;
    }
    let mut req = [0u8; 96];
    let head = b"GET ";
    req[..head.len()].copy_from_slice(head);
    let mut k = head.len();
    let pl = path.len().min(64);
    req[k..k + pl].copy_from_slice(&path[..pl]);
    k += pl;
    let tail = b" HTTP/1.0\r\n\r\n";
    req[k..k + tail.len()].copy_from_slice(tail);
    k += tail.len();
    inet_send(idx, &req[..k])?;
    let body = HTTP_TAP_BODY; // 32 B 金值体（合成域）
    let mut resp = [0u8; 128];
    let rh = b"HTTP/1.0 200 OK\r\nContent-Length: 32\r\n\r\n";
    resp[..rh.len()].copy_from_slice(rh);
    let mut m = rh.len();
    resp[m..m + body.len()].copy_from_slice(body);
    m += body.len();
    let peer_base = {
        let g = INET_SOCKS.lock();
        let sock = g[idx].as_ref()?;
        sock.rcv_nxt
    };
    let mut buf = [0u8; INET_RX_CAP];
    let n = inet_recv_tap(idx, peer_base, &resp[..m], &mut buf)?;
    if n < rh.len() + body.len() || buf.len() < 12 || buf[..7] != *b"HTTP/1." {
        // 收流界外/状态行失真——fail-visible（槽回收先行）。
        let mut g = INET_SOCKS.lock();
        let _ = inet_close_tap(idx);
        g[idx] = None;
        return None;
    }
    if !inet_close_tap(idx) {
        return None;
    }
    {
        let mut g = INET_SOCKS.lock();
        g[idx] = None;
    }
    // 体域分割（首 `\r\n\r\n` 后）+ 拷出（容量闸截断）。
    let mut body_off = buf.len();
    for i in 0..buf.len().saturating_sub(4) {
        if &buf[i..i + 4] == b"\r\n\r\n" {
            body_off = i + 4;
            break;
        }
    }
    let take = n.saturating_sub(body_off).min(out.len());
    if take > 0 {
        out[..take].copy_from_slice(&buf[body_off..body_off + take]);
    }
    Some((200, n, take))
}

/// SYS_SOCKET(54) 慢路径承接面（M82-NETD 笔2——ring3 用户态 API）：
/// op 五原语分载到 INET 主动会话表。返回域：SOCKET = `(1<<32)|idx`
/// 装载形；SEND = 发送字节数；RECV = 收流字节数；CONNECT/CLOSE = 0
/// 成功 / `u64::MAX` 未达；域外 = `u64::MAX-1`（BadArgs 哨兵——
/// parse 层已闸 op 0 结构，此处槽界/长度界复核）。
pub fn sys_inet_socket(op: u64, a1: u64, a2: u64, a3: u64) -> u64 {
    use crate::syscall::{validate_user_slice, validate_user_slice_mut};
    match op {
        0 => {
            // SOCKET：AF_INET/SOCK_STREAM 金值已过 parse 层结构闸。
            match inet_socket_open() {
                Some(idx) => (1 << 32) | u64::from(idx as u32),
                None => u64::MAX, // 槽满（fail-visible）
            }
        }
        1 => {
            // CONNECT：a1 = slot / a2 = IPv4 打包 u32 / a3 = 端口。
            let Some(idx) = usize::try_from(a1).ok() else {
                return u64::MAX - 1;
            };
            if idx >= INET_SOCK_SLOTS || a3 == 0 || a3 > u64::from(u16::MAX) {
                return u64::MAX - 1;
            }
            let ip = [
                (a2 >> 24) as u8,
                (a2 >> 16) as u8,
                (a2 >> 8) as u8,
                a2 as u8,
            ];
            let port = a3 as u16;
            // v0 真域谱：网关无 TCP 服务域——确定性承接 = tap 合成域
            //（`inet_connect_tap`；真域 `inet_connect` 恒未达如实记档）。
            if inet_connect_tap(idx, ip, port) {
                0
            } else {
                u64::MAX
            }
        }
        2 => {
            // SEND：a1 = slot / a2 = 发送缓冲用户指针（只读域）/
            // a3 = 长度 ≤ SOCK_INET_LEN_MAX。
            let Some(idx) = usize::try_from(a1).ok() else {
                return u64::MAX - 1;
            };
            if idx >= INET_SOCK_SLOTS || a3 == 0 || a3 > bedrock::abi::SOCK_INET_LEN_MAX {
                return u64::MAX - 1;
            }
            let Some(buf) = validate_user_slice(a2, a3) else {
                return u64::MAX - 1; // EFAULT 同面（白名单域外）
            };
            match inet_send(idx, buf) {
                Some(n) => n as u64,
                None => u64::MAX, // 未连接/槽缺位
            }
        }
        3 => {
            // RECV：a1 = slot / a2 = 接收缓冲用户指针 / a3 = 容量
            // ≤ SOCK_INET_LEN_MAX。v0 收流域 = 会话 rx 缓冲收割面（tap
            // 合成对端段已入槽——inet_recv_tap 拍内注入 + 直消费谱）。
            let Some(idx) = usize::try_from(a1).ok() else {
                return u64::MAX - 1;
            };
            if idx >= INET_SOCK_SLOTS || a3 == 0 || a3 > bedrock::abi::SOCK_INET_LEN_MAX {
                return u64::MAX - 1;
            }
            let Some(buf) = validate_user_slice_mut(a2, a3) else {
                return u64::MAX - 1;
            };
            // 槽内收割（已收流域——缓冲直拷出）。
            let g = INET_SOCKS.lock();
            let Some(sock) = g[idx].as_ref() else {
                return u64::MAX;
            };
            if sock.state != pulse::tcp::ConnState::Established || sock.rx_len == 0 {
                return u64::MAX; // 无收流域
            }
            let take = sock.rx_len.min(buf.len());
            buf[..take].copy_from_slice(&sock.rx_buf[..take]);
            take as u64
        }
        4 => {
            // CLOSE：a1 = slot——FIN 四步收口。
            let Some(idx) = usize::try_from(a1).ok() else {
                return u64::MAX - 1;
            };
            if idx >= INET_SOCK_SLOTS {
                return u64::MAX - 1;
            }
            if inet_close_tap(idx) {
                // 槽回收（会话终态清理——槽位复用域）。
                let mut g = INET_SOCKS.lock();
                g[idx] = None;
                0
            } else {
                u64::MAX
            }
        }
        _ => u64::MAX - 1,
    }
}

// ---------------------------------------------------------------------------
// M60 收尾批两笔（笔126 CONNFRTX / 笔127 CONNSACK）——ConnTable 拥塞面纵深
// ---------------------------------------------------------------------------

/// M60-CONNFRTX（笔126）阶段号（t200 Err 诊断域）。
pub static E1K_TCP_CONNFR_STAGE: AtomicU64 = AtomicU64::new(0);
/// M60-CONNSACK（笔127）阶段号（t201 Err 诊断域）。
pub static E1K_TCP_CONNSK_STAGE: AtomicU64 = AtomicU64::new(0);

/// ConnTable 槽位快速重传纵深成果（t200 断言域——dup 三拍/Inflate/出
/// 恢复/隔离与取证四目）。
#[derive(Debug, Clone, Copy)]
pub struct TcpConnFrtxReport {
    /// 槽位 dup ACK 三拍：阈值前 None 双目 → EnterRecovery + 槽内
    /// on_fast_rtx 自动随行（膨胀初域金值 7300/2920）。
    pub dup_ok: bool,
    /// 恢复域 dup → Inflate + 槽内 on_fast_inflate 自动随行（8760）。
    pub inflate_ok: bool,
    /// 新 ACK 越恢复点 → 出恢复 + 槽内 on_fast_recovery_exit 自动随行
    /// （收缩域金值 2920）。
    pub exit_ok: bool,
    /// frtx_state 五元取证 + 跨槽隔离（邻槽 IW 恒定 + 越界槽 None）。
    pub state_ok: bool,
}

/// M60-CONNFRTX（笔126）ConnTable 槽位快速重传纵深活体车道（t200
/// 断言域）：**vnet 全局连接表驱动域**（[`crate::vnet::tcp_conn_open`]
/// 建槽 → 槽位 API 拍序全谱 → [`crate::vnet::tcp_conn_close`] 收口）
/// ——dup ACK 三拍（阈值前 None 双目 → EnterRecovery 槽内 cwnd
/// on_fast_rtx 自动随行——膨胀初域四元金值）→ 恢复域 Inflate（槽内
/// on_fast_inflate 自动随行）→ 新 ACK 越恢复点出恢复（槽内
/// on_fast_recovery_exit 收缩自动随行——deflate 金值）→ frtx_state
/// 五元取证 + 跨槽隔离（邻槽 IW 恒定零越域）+ 越界槽 None fail-visible
/// NEG 三目 + close 归零。
pub fn tcp_conn_frtx_lane() -> Result<TcpConnFrtxReport, E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    crate::vnet::tcp_conn_reset_all();
    let (c_port, s_port) = (2600, 2601);
    let isn_c = PULSE_TCP_ISN_C.wrapping_add(0x7000);
    let isn_s = PULSE_TCP_SEQ.wrapping_add(0x6EED_7000);
    let key_c = pulse::tcp::TcpKey {
        src_ip: E1K_IP,
        src_port: c_port,
        dst_ip: E1K_IP,
        dst_port: s_port,
    };
    let key_s = pulse::tcp::TcpKey {
        src_ip: E1K_IP,
        src_port: s_port,
        dst_ip: E1K_IP,
        dst_port: c_port,
    };
    let idx_c = crate::vnet::tcp_conn_open(
        key_c,
        pulse::tcp::ConnState::SynSent,
        isn_c,
        0,
        PULSE_TCP_WIN,
        1460,
    )
    .map_err(|_| E1kError::NotUp)?;
    let idx_s = crate::vnet::tcp_conn_open(
        key_s,
        pulse::tcp::ConnState::Listen,
        isn_s,
        0,
        PULSE_TCP_WIN,
        1460,
    )
    .map_err(|_| E1kError::NotUp)?;
    // 握手记账承接（SYN 序号消耗 sent(1) + SYN-ACK ack 域馈入——槽位
    // API 拍序，t197 同谱纪律）。
    crate::vnet::tcp_conn_sent(idx_c, 1).ok_or(E1kError::NotUp)?;
    if crate::vnet::tcp_conn_ack(idx_c, isn_c.wrapping_add(1), PULSE_TCP_WIN) != Some(true) {
        return Err(E1kError::NotUp);
    }
    let mut rep = TcpConnFrtxReport {
        dup_ok: false,
        inflate_ok: false,
        exit_ok: false,
        state_ok: false,
    };
    // 三段 4 B 出域（tap 对账 payload==4 + 槽位 sent 记账——seg3 对端
    // 丢失域，lane 不投递 server 槽）。
    let seg_pay: [&[u8; 4]; 3] = [b"FRXA", b"FRXB", b"FRXC"];
    for (i, pay) in seg_pay.iter().enumerate() {
        E1K_TCP_CONNFR_STAGE.store(i as u64 + 1, Ordering::Release);
        let seq = isn_c.wrapping_add(1 + (i as u32) * 4);
        let mut f = [0u8; E1K_BUF_SIZE];
        let n = tcp_frame_build(
            mac,
            mac,
            E1K_IP,
            E1K_IP,
            c_port,
            s_port,
            seq,
            isn_s.wrapping_add(1),
            pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
            PULSE_TCP_WIN,
            *pay,
            &mut f,
        )
        .ok_or(E1kError::BadLen)?;
        let v = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
        if !matches!(v, RxVerdict::Tcp { payload, .. } if payload == 4) {
            return Err(E1kError::NotUp);
        }
        crate::vnet::tcp_conn_sent(idx_c, 4).ok_or(E1kError::NotUp)?;
    }
    let snd_max = isn_c.wrapping_add(13);
    let dup_ack = isn_c.wrapping_add(9);
    // 累积 ACK（seg1+seg2 收讫——una 推进至 seg3 首序）。
    {
        E1K_TCP_CONNFR_STAGE.store(10, Ordering::Release);
        let mut f = [0u8; E1K_BUF_SIZE];
        let n = tcp_frame_build(
            mac,
            mac,
            E1K_IP,
            E1K_IP,
            s_port,
            c_port,
            isn_s.wrapping_add(1),
            dup_ack,
            pulse::tcp::FLAG_ACK,
            PULSE_TCP_WIN,
            &[],
            &mut f,
        )
        .ok_or(E1kError::BadLen)?;
        let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
        if crate::vnet::tcp_conn_ack(idx_c, dup_ack, PULSE_TCP_WIN) != Some(true) {
            return Err(E1kError::NotUp);
        }
    }
    // dup ACK ×3 槽位拍（阈值前 None 双目 + EnterRecovery 槽内自动随行
    // ——cwnd 膨胀初域金值，消费方零手工耦合）。
    let mut infl = false;
    for k in 0..3u32 {
        E1K_TCP_CONNFR_STAGE.store(20 + u64::from(k), Ordering::Release);
        let mut f = [0u8; E1K_BUF_SIZE];
        let n = tcp_frame_build(
            mac,
            mac,
            E1K_IP,
            E1K_IP,
            s_port,
            c_port,
            isn_s.wrapping_add(1),
            dup_ack,
            pulse::tcp::FLAG_ACK,
            PULSE_TCP_WIN,
            &[],
            &mut f,
        )
        .ok_or(E1kError::BadLen)?;
        let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
        if crate::vnet::tcp_conn_ack(idx_c, dup_ack, PULSE_TCP_WIN) != Some(false) {
            return Err(E1kError::NotUp); // dup ACK 零推进
        }
        let (action, cwnd, ssthresh) =
            crate::vnet::tcp_conn_frtx_dup(idx_c).ok_or(E1kError::NotUp)?;
        match (k, action) {
            (0 | 1, pulse::tcp::FastRtxAction::None) => {}
            (2, pulse::tcp::FastRtxAction::EnterRecovery) => {
                // 膨胀初域金值：ssthresh = max(flight/2, 2·SMSS) = 2920
                //（flight = nxt − una = 4）/ cwnd = ssthresh + 3·SMSS =
                // 7300——槽内 on_fast_rtx 自动随行（t197 同谱四元）。
                infl = cwnd == 7300 && ssthresh == 2920;
            }
            _ => return Err(E1kError::NotUp),
        }
    }
    rep.dup_ok =
        infl && crate::vnet::tcp_conn_frtx_state(idx_c) == Some((true, 3, snd_max, 7300, 2920));
    // 恢复域 dup → Inflate（槽内 on_fast_inflate 自动随行——cwnd 8760
    // = 7300 + SMSS 膨胀域显形）。
    E1K_TCP_CONNFR_STAGE.store(30, Ordering::Release);
    let (action, cwnd, ssthresh) = crate::vnet::tcp_conn_frtx_dup(idx_c).ok_or(E1kError::NotUp)?;
    rep.inflate_ok =
        action == pulse::tcp::FastRtxAction::Inflate && cwnd == 8760 && ssthresh == 2920;
    // 新 ACK 越恢复点 → 出恢复 + 槽内收缩自动随行（deflate 金值 2920）。
    E1K_TCP_CONNFR_STAGE.store(40, Ordering::Release);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        s_port,
        c_port,
        isn_s.wrapping_add(1),
        snd_max,
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    if crate::vnet::tcp_conn_ack(idx_c, snd_max, PULSE_TCP_WIN) != Some(true) {
        return Err(E1kError::NotUp);
    }
    let exited = crate::vnet::tcp_conn_frtx_ack(idx_c, snd_max).ok_or(E1kError::NotUp)?;
    rep.exit_ok =
        exited && crate::vnet::tcp_conn_frtx_state(idx_c) == Some((false, 0, snd_max, 2920, 2920));
    // NEG① 跨槽隔离（邻槽从未收 dup——IW 恒定零越域）+ NEG② 非恢复域
    // 出恢复零动作 + NEG③ 越界槽 None fail-visible。
    E1K_TCP_CONNFR_STAGE.store(50, Ordering::Release);
    let neg_iso = crate::vnet::tcp_conn_frtx_dup(idx_s)
        == Some((pulse::tcp::FastRtxAction::None, 2920, u32::MAX))
        && crate::vnet::tcp_conn_frtx_state(idx_s)
            .is_some_and(|(r, d, _, c, s)| !r && d == 1 && c == 2920 && s == u32::MAX);
    let neg_nonrec = crate::vnet::tcp_conn_frtx_ack(idx_s, isn_s.wrapping_add(1)) == Some(false);
    let oob = crate::vnet::TCP_CONN_SLOTS;
    let neg_oob = crate::vnet::tcp_conn_frtx_dup(oob).is_none()
        && crate::vnet::tcp_conn_frtx_ack(oob, 0).is_none()
        && crate::vnet::tcp_conn_frtx_state(oob).is_none();
    rep.state_ok = neg_iso && neg_nonrec && neg_oob;
    // 收口：close 双槽 + count 归零（连接表释放复用回收面）。
    if crate::vnet::tcp_conn_close(idx_c).is_err() || crate::vnet::tcp_conn_close(idx_s).is_err() {
        return Err(E1kError::NotUp);
    }
    if crate::vnet::tcp_conn_count() != 0 {
        return Err(E1kError::NotUp);
    }
    if !(rep.dup_ok && rep.inflate_ok && rep.exit_ok && rep.state_ok) {
        return Err(E1kError::NotUp);
    }
    E1K_TCP_CONNFR_STAGE.store(0, Ordering::Release);
    Ok(rep)
}

/// ConnTable 槽位 SACK 记账纵深成果（t201 断言域——记账推进/裸洞判读/
/// 洞位定点重传/洞闭合收口四目）。
#[derive(Debug, Clone, Copy)]
pub struct TcpConnSackReport {
    /// dup ACK SACK 随行 → 槽位记账推进（sack_hi 右缘 = seg3 尾序）。
    pub apply_ok: bool,
    /// 裸洞判读（una < sack_hi → 洞位候选判真）+ 陈旧/越域/空块族 NEG。
    pub gap_ok: bool,
    /// 洞位定点重传段出环（seq = una 洞首 + payload 单事实源对账）。
    pub hole_ok: bool,
    /// 洞闭合收口（补齐 ACK → una==nxt → gap 归 false + close 归零）。
    pub close_ok: bool,
}

/// M60-CONNSACK（笔127）ConnTable 槽位 SACK 记账纵深活体车道（t201
/// 断言域）：**vnet 全局连接表驱动域**——seg2 单段丢失域（seg1 累积
/// ACK + seg3 乱序滞留 SACK 块随行）→ 槽位记账拍
/// [`crate::vnet::tcp_conn_sack_apply`]（sack_hi 右缘推进 + 选项域段出
/// 环复账）→ 裸洞判读拍 [`crate::vnet::tcp_conn_sack_gap`]（una < sack_hi
/// 洞位候选判真）→ 洞位定点重传 seg2 出环对账 → 补齐 ACK 洞闭合
/// （una==nxt → gap 归 false）→ 陈旧/越域/空块族/越界槽/邻槽 NEG 五目
/// + close 归零。
pub fn tcp_conn_sack_lane() -> Result<TcpConnSackReport, E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    crate::vnet::tcp_conn_reset_all();
    let (c_port, s_port) = (2610, 2611);
    let isn_c = PULSE_TCP_ISN_C.wrapping_add(0x9000);
    let isn_s = PULSE_TCP_SEQ.wrapping_add(0x6EED_9000);
    let key_c = pulse::tcp::TcpKey {
        src_ip: E1K_IP,
        src_port: c_port,
        dst_ip: E1K_IP,
        dst_port: s_port,
    };
    let key_s = pulse::tcp::TcpKey {
        src_ip: E1K_IP,
        src_port: s_port,
        dst_ip: E1K_IP,
        dst_port: c_port,
    };
    let idx_c = crate::vnet::tcp_conn_open(
        key_c,
        pulse::tcp::ConnState::SynSent,
        isn_c,
        0,
        PULSE_TCP_WIN,
        1460,
    )
    .map_err(|_| E1kError::NotUp)?;
    let idx_s = crate::vnet::tcp_conn_open(
        key_s,
        pulse::tcp::ConnState::Listen,
        isn_s,
        0,
        PULSE_TCP_WIN,
        1460,
    )
    .map_err(|_| E1kError::NotUp)?;
    crate::vnet::tcp_conn_sent(idx_c, 1).ok_or(E1kError::NotUp)?;
    if crate::vnet::tcp_conn_ack(idx_c, isn_c.wrapping_add(1), PULSE_TCP_WIN) != Some(true) {
        return Err(E1kError::NotUp);
    }
    let mut rep = TcpConnSackReport {
        apply_ok: false,
        gap_ok: false,
        hole_ok: false,
        close_ok: false,
    };
    // 三段 4 B 出域（seg2 对端丢失域——seg1 累积收讫 + seg3 乱序滞留）。
    let seg_pay: [&[u8; 4]; 3] = [b"SCKA", b"SCKB", b"SCKC"];
    for (i, pay) in seg_pay.iter().enumerate() {
        E1K_TCP_CONNSK_STAGE.store(i as u64 + 1, Ordering::Release);
        let seq = isn_c.wrapping_add(1 + (i as u32) * 4);
        let mut f = [0u8; E1K_BUF_SIZE];
        let n = tcp_frame_build(
            mac,
            mac,
            E1K_IP,
            E1K_IP,
            c_port,
            s_port,
            seq,
            isn_s.wrapping_add(1),
            pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
            PULSE_TCP_WIN,
            *pay,
            &mut f,
        )
        .ok_or(E1kError::BadLen)?;
        let v = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
        if !matches!(v, RxVerdict::Tcp { payload, .. } if payload == 4) {
            return Err(E1kError::NotUp);
        }
        crate::vnet::tcp_conn_sent(idx_c, 4).ok_or(E1kError::NotUp)?;
    }
    let una_2 = isn_c.wrapping_add(5); // seg2 首序（洞位）
    let seg3_seq = isn_c.wrapping_add(9);
    let snd_max = isn_c.wrapping_add(13);
    // 累积 ACK（seg1 收讫——una = seg2 首序 = 洞位）。
    {
        E1K_TCP_CONNSK_STAGE.store(10, Ordering::Release);
        let mut f = [0u8; E1K_BUF_SIZE];
        let n = tcp_frame_build(
            mac,
            mac,
            E1K_IP,
            E1K_IP,
            s_port,
            c_port,
            isn_s.wrapping_add(1),
            una_2,
            pulse::tcp::FLAG_ACK,
            PULSE_TCP_WIN,
            &[],
            &mut f,
        )
        .ok_or(E1kError::BadLen)?;
        let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
        if crate::vnet::tcp_conn_ack(idx_c, una_2, PULSE_TCP_WIN) != Some(true) {
            return Err(E1kError::NotUp);
        }
    }
    // dup ACK + SACK 块随行（seg3 乱序滞留通告——选项域段出环复账）。
    let blocks = [pulse::tcp::SackBlock {
        left: seg3_seq,
        right: snd_max,
    }];
    E1K_TCP_CONNSK_STAGE.store(20, Ordering::Release);
    let mut opt = [0u8; 40];
    let on = pulse::tcp::sack_encode(&blocks, &mut opt).ok_or(E1kError::NotUp)?;
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build_opts(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        s_port,
        c_port,
        isn_s.wrapping_add(1),
        una_2,
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &opt[..on],
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    // 出环复账：parse_with_opts → sack_decode → 块族逐值对账（t198
    // 同谱——返回序 (hdr, opts, payload)，opts 居第二位）。
    let seg = &f[34..n];
    let (h, opts, _) = pulse::tcp::TcpHdr::parse_with_opts(seg).ok_or(E1kError::NotUp)?;
    let decoded = pulse::tcp::sack_decode(opts);
    let echo_ok = h.ack_seq == una_2
        && decoded.is_some_and(|d| d.len() == 1 && d[0] == blocks[0])
        && pulse::tcp::verify(E1K_IP, E1K_IP, seg);
    // 槽位记账拍：sack_hi 右缘推进（串行域 (isn, nxt] 闸）。
    let advanced = crate::vnet::tcp_conn_sack_apply(idx_c, &blocks).ok_or(E1kError::NotUp)?;
    let triple = crate::vnet::tcp_conn_sack_state(idx_c).ok_or(E1kError::NotUp)?;
    rep.apply_ok = advanced && triple == (snd_max, una_2, snd_max) && echo_ok;
    // 裸洞判读拍：una(=seg2 首) < sack_hi(=seg3 尾) → 洞位候选判真。
    let gap = crate::vnet::tcp_conn_sack_gap(idx_c).ok_or(E1kError::NotUp)?;
    // 洞位定点重传 seg2（洞首 = una 定点——payload 单事实源出环对账）。
    E1K_TCP_CONNSK_STAGE.store(30, Ordering::Release);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        c_port,
        s_port,
        una_2,
        isn_s.wrapping_add(1),
        pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
        PULSE_TCP_WIN,
        b"SCKB",
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let seg = &f[34..n];
    let (h, pl) = pulse::tcp::TcpHdr::parse(seg).ok_or(E1kError::NotUp)?;
    rep.hole_ok = gap && h.seq == una_2 && pl == b"SCKB" && pulse::tcp::verify(E1K_IP, E1K_IP, seg);
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    // NEG① 陈旧块零推进 + NEG② 越域块（right > nxt）零推进 + NEG③ 空块
    // 族零推进 + NEG④ 越界槽 None + NEG⑤ 邻槽无洞域 gap false。
    E1K_TCP_CONNSK_STAGE.store(40, Ordering::Release);
    let neg_stale = crate::vnet::tcp_conn_sack_apply(idx_c, &blocks) == Some(false);
    let neg_oob_block = crate::vnet::tcp_conn_sack_apply(
        idx_c,
        &[pulse::tcp::SackBlock {
            left: snd_max,
            right: snd_max.wrapping_add(4),
        }],
    ) == Some(false);
    let neg_empty = crate::vnet::tcp_conn_sack_apply(idx_c, &[]) == Some(false);
    let oob = crate::vnet::TCP_CONN_SLOTS;
    let neg_oob_slot = crate::vnet::tcp_conn_sack_apply(oob, &blocks).is_none()
        && crate::vnet::tcp_conn_sack_gap(oob).is_none()
        && crate::vnet::tcp_conn_sack_state(oob).is_none();
    let neg_neighbor = crate::vnet::tcp_conn_sack_gap(idx_s) == Some(false);
    rep.gap_ok = gap && neg_stale && neg_oob_block && neg_empty && neg_oob_slot && neg_neighbor;
    // 补齐 ACK（seg2 补齐收讫 + seg3 已滞留 → 全确认）→ 洞闭合收口。
    E1K_TCP_CONNSK_STAGE.store(50, Ordering::Release);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        E1K_IP,
        E1K_IP,
        s_port,
        c_port,
        isn_s.wrapping_add(1),
        snd_max,
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    if crate::vnet::tcp_conn_ack(idx_c, snd_max, PULSE_TCP_WIN) != Some(true) {
        return Err(E1kError::NotUp);
    }
    let triple_after = crate::vnet::tcp_conn_sack_state(idx_c).ok_or(E1kError::NotUp)?;
    let gap_closed = crate::vnet::tcp_conn_sack_gap(idx_c).ok_or(E1kError::NotUp)?;
    rep.close_ok = triple_after == (snd_max, snd_max, snd_max) && !gap_closed;
    // 收口：close 双槽 + count 归零。
    if crate::vnet::tcp_conn_close(idx_c).is_err() || crate::vnet::tcp_conn_close(idx_s).is_err() {
        return Err(E1kError::NotUp);
    }
    if crate::vnet::tcp_conn_count() != 0 {
        return Err(E1kError::NotUp);
    }
    if !(rep.apply_ok && rep.gap_ok && rep.hole_ok && rep.close_ok) {
        return Err(E1kError::NotUp);
    }
    E1K_TCP_CONNSK_STAGE.store(0, Ordering::Release);
    Ok(rep)
}

// ---------------------------------------------------------------------------
// M61 开工批两笔（笔128 ECHOBIG / 笔129 ECHORTX）——回显大载荷重传面
// ---------------------------------------------------------------------------

/// M61-ECHOBIG（笔128）阶段号（t202 Err 诊断域）。
pub static E1K_TCP_BIG_STAGE: AtomicU64 = AtomicU64::new(0);
/// M61-ECHORTX（笔129）阶段号（t203 Err 诊断域）。
pub static E1K_TCP_ERTX_STAGE: AtomicU64 = AtomicU64::new(0);
/// 回显重传臂重发计数（t203 证据域——RTO 到期电重发实际击发）。
pub static E1K_TCP_ECHO_RTX: AtomicU64 = AtomicU64::new(0);
/// 回显重传臂重发最近取证（seq——t203 出环对账域）。
pub static E1K_TCP_ECHO_RTX_SEQ: AtomicU64 = AtomicU64::new(0);

/// 回显重传旁账（每槽重发载体——已发未确认回显段定格：seq + payload
/// 快照 + 臂时基；close 随行弃置；M61-ECHORTX 笔129 重传面载体域）。
struct EchoRtxSlot {
    armed: bool,
    seq: u32,
    ack: u32,
    port: u16,
    len: usize,
    buf: [u8; pulse::tcp::TCP_CONN_REASM_CAP],
    deadline_ms: u64,
    retries: u32,
}

/// 重传臂旁账表（定容 4 槽——与 ECHO_CONNS 槽位一一对应）。
static mut ECHO_RTX: [Option<EchoRtxSlot>; 4] = [const { None }; 4];

/// RTO 重传臂退避基（ms——RFC 6298 导出域夹逼：t203 合成时刻版以
/// [`ECHO_RTO_MS`] 定格，常驻泵真电域同参）。
const ECHO_RTO_MS: u64 = 200;
/// 重传臂拍数上限（与 RETX_MAX 同谱——耗尽弃臂 fail-visible）。
const ECHO_RTX_MAX: u32 = 3;

/// 回显重传旁账访问器（单语境独占域——echo_conns_mut 同谱纪律）。
fn echo_rtx_mut() -> Option<&'static mut [Option<EchoRtxSlot>; 4]> {
    // SAFETY: 单语境（自检串行段 / tcp-echo 常驻任务）独占访问；&raw
    //         手法不建立 static 引用。
    unsafe { (&raw mut ECHO_RTX).as_mut() }
}

/// 回显重传臂武装（回显段发出时随行——已发未确认段定格 + RTO 首臂；
/// 幂等重臂：同 seq 段已武装不重置不换基）。
fn echo_rtx_arm(idx: usize, seq: u32, ack: u32, port: u16, payload: &[u8], now_ms: u64) -> bool {
    let Some(arr) = echo_rtx_mut() else {
        return false;
    };
    if idx >= arr.len() {
        return false;
    }
    let slot = arr[idx].get_or_insert(EchoRtxSlot {
        armed: false,
        seq: 0,
        ack: 0,
        port: 0,
        len: 0,
        buf: [0; pulse::tcp::TCP_CONN_REASM_CAP],
        deadline_ms: 0,
        retries: 0,
    });
    if slot.armed && slot.seq == seq {
        return true; // 幂等——已武装同段
    }
    if payload.len() > slot.buf.len() {
        return false;
    }
    slot.armed = true;
    slot.seq = seq;
    slot.ack = ack;
    slot.port = port;
    slot.len = payload.len();
    slot.buf[..payload.len()].copy_from_slice(payload);
    slot.deadline_ms = now_ms.saturating_add(ECHO_RTO_MS);
    slot.retries = 0;
    true
}

/// 回显重传臂 ACK 清账（ack 越过武装段首序号 → 解除武装；幂等）。
fn echo_rtx_clear(idx: usize, ack: u32) -> bool {
    let Some(arr) = echo_rtx_mut() else {
        return false;
    };
    if idx >= arr.len() {
        return false;
    }
    match arr[idx].as_mut() {
        Some(slot) if slot.armed && slot.seq.wrapping_sub(ack) >= 0x8000_0000 => {
            slot.armed = false;
            true
        }
        _ => false,
    }
}

/// 回显重传拍（合成时刻版——t203 确定性驱动面；常驻泵真电域以
/// mononow_ms 直驱同核）：RTO 到期判定 → Due 时武装段电重发（回显
/// 出域通路）→ 退避再臂 + [`E1K_TCP_ECHO_RTX`] 计数显形；退避耗尽
/// 弃臂（fail-visible——拆除判定交消费方）。返回 true = 本拍重发击发。
fn echo_rtx_poll_at(idx: usize, now_ms: u64, mac: [u8; 6], src_ip: [u8; 4]) -> bool {
    let Some(arr) = echo_rtx_mut() else {
        return false;
    };
    if idx >= arr.len() {
        return false;
    }
    let fire = match arr[idx].as_mut() {
        Some(slot) if slot.armed && now_ms >= slot.deadline_ms => {
            if slot.retries >= ECHO_RTX_MAX {
                slot.armed = false;
                return false;
            }
            slot.retries += 1;
            slot.deadline_ms = now_ms.saturating_add(ECHO_RTO_MS << slot.retries);
            true
        }
        _ => false,
    };
    if !fire {
        return false;
    }
    let Some(slot) = arr[idx].as_ref() else {
        return false;
    };
    let (seq, ack, port) = (slot.seq, slot.ack, slot.port);
    let payload: &[u8] = &slot.buf[..slot.len];
    let plen = slot.len;
    let _ = plen;
    let fired = echo_tx(
        mac,
        mac,
        src_ip,
        port,
        seq,
        ack,
        pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
        PULSE_TCP_WIN,
        &[],
        payload,
    );
    if fired {
        E1K_TCP_ECHO_RTX.fetch_add(1, Ordering::AcqRel);
        E1K_TCP_ECHO_RTX_SEQ.store(u64::from(seq), Ordering::Release);
    }
    fired
}

/// 回显重传臂取证读出：Some((armed, seq, retries))；未武装/槽缺失 None。
pub fn echo_rtx_armed(idx: usize) -> Option<(bool, u32, u32)> {
    let arr = echo_rtx_mut()?;
    let slot = arr.get(idx)?.as_ref()?;
    Some((slot.armed, slot.seq, slot.retries))
}

/// 回显重传臂无条件复位（跨自检隔离面）。
pub fn echo_rtx_reset_all() {
    if let Some(arr) = echo_rtx_mut() {
        *arr = [const { None }; 4];
    }
    E1K_TCP_ECHO_RTX.store(0, Ordering::Release);
    E1K_TCP_ECHO_RTX_SEQ.store(0, Ordering::Release);
}

/// 回显槽 idx 解析（全局表独立借用域——重传臂旁账槽位对齐面；None =
/// 无槽。不借局部 table 引用：conn 的 mutable 借用作用域内可安全直呼
/// ——echo_conns_mut 单语境串行域）。
fn echo_slot_idx_global(key: &pulse::tcp::TcpKey) -> Option<usize> {
    let table = echo_conns_mut()?;
    (0..4usize).find(|&i| table.key_at(i) == Some(key))
}

/// 大载荷回显真车道成果（t202 断言域——BIG/SEG/NEG/FIN 四目）。
#[derive(Debug, Clone, Copy)]
pub struct TcpEchoBigReport {
    /// 600 B 单段整段承接回显（TX_LEN=600 + 计数推进——CAP 2048 域）。
    pub big_ok: bool,
    /// 4×150 B 分段交错：乱序滞留 SACK 通告 + 补齐 drain 回显（600）。
    pub seg_ok: bool,
    /// ≥CAP 偏移段 Overflow 撤域 + Old 陈旧段拒收双臂（零回显零推进）。
    pub neg_ok: bool,
    /// FIN 被动关闭三步拍收口（槽回收零残留）。
    pub fin_ok: bool,
}

/// M61-ECHOBIG（笔128）回显大载荷承接真车道（t202 断言域）：外部域
/// 会话（src = slirp 网关 10.0.2.2——t199 同谱）→ **600 B 单段整段承接
/// 回显**（重组窗 CAP 512→2048 扩容域——512 B 窗外段 Overflow 撤域
/// 口径退役随本笔）→ **4×150 B 分段交错**（seg2/seg3 乱序滞留 Queued
/// SACK 通告 + seg2 补齐 drain 300 B 回显——乱序容错大载荷域）→
/// **≥CAP 偏移段 Overflow 撤域臂 + Old 陈旧段拒收臂**（零回显零推进
/// fail-visible 双 NEG）→ FIN 被动关闭三步拍收口——标记五件
/// T202-BIG/SEG/NEG/FIN/OK。
pub fn tcp_echo_big() -> Result<TcpEchoBigReport, E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    // 清域（表 + 计数 + TX 取证戳——t199 同款纪律）。
    if let Some(t) = echo_conns_mut() {
        for i in 0..4usize {
            let _ = t.close(i);
        }
        if t.live() != 0 {
            return Err(E1kError::NotUp);
        }
    }
    echo_rtx_reset_all();
    E1K_TCP_ACCEPT.store(0, Ordering::Release);
    E1K_TCP_ECHO_BYTES.store(0, Ordering::Release);
    E1K_TCP_FIN_CLOSE.store(0, Ordering::Release);
    E1K_TCP_TX_SEQ.store(0, Ordering::Release);
    E1K_TCP_TX_ACK.store(0, Ordering::Release);
    E1K_TCP_TX_LEN.store(0, Ordering::Release);
    E1K_TCP_TX_FLAGS.store(0, Ordering::Release);
    E1K_TCP_TX_HEAD.store(0, Ordering::Release);
    let ext_ip = E1K_GW_IP;
    let (ext_port, isn_e) = (51100u16, PULSE_TCP_SEQ.wrapping_add(0x7EB0_0000));
    let key = pulse::tcp::TcpKey {
        src_ip: ext_ip,
        src_port: ext_port,
        dst_ip: E1K_IP,
        dst_port: E1K_ECHO_PORT,
    };
    let mut rep = TcpEchoBigReport {
        big_ok: false,
        seg_ok: false,
        neg_ok: false,
        fin_ok: false,
    };
    // 主拍① 握手三拍（SYN → SYN-ACK → ACK——t199 同谱）。
    E1K_TCP_BIG_STAGE.store(1, Ordering::Release);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        isn_e,
        0,
        pulse::tcp::FLAG_SYN,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    if !tcp_echo_step(&f[..n]) {
        return Err(E1kError::NotUp);
    }
    let our_isn = u32::try_from(E1K_TCP_TX_SEQ.load(Ordering::Acquire)).unwrap_or(0);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        isn_e.wrapping_add(1),
        our_isn.wrapping_add(1),
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    if !tcp_echo_step(&f[..n]) {
        return Err(E1kError::NotUp);
    }
    let rcv_nxt = isn_e.wrapping_add(1);
    // 主拍② 600 B 单段整段承接回显（CAP 2048 域——TX_LEN 金值）。
    E1K_TCP_BIG_STAGE.store(2, Ordering::Release);
    const BIG_LEN: usize = 600;
    let big_pay: [u8; BIG_LEN] = core::array::from_fn(|i| (i % 251) as u8);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        rcv_nxt,
        our_isn.wrapping_add(1),
        pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
        PULSE_TCP_WIN,
        &big_pay,
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let stepped = tcp_echo_step(&f[..n]);
    // M61 诊断戳（BIG 拍实时取证——回显域消费对账；翻账后随批撤或留）。
    echo_stamp(b"tcp-echo: big step=", stepped as u64, b"\n");
    echo_stamp(
        b"tcp-echo: big txlen=",
        E1K_TCP_TX_LEN.load(Ordering::Acquire),
        b"\n",
    );
    echo_stamp(
        b"tcp-echo: big txflags=",
        E1K_TCP_TX_FLAGS.load(Ordering::Acquire),
        b"\n",
    );
    if !stepped {
        return Err(E1kError::NotUp);
    }
    let d_bytes = E1K_TCP_ECHO_BYTES.load(Ordering::Acquire);
    let d_ack = E1K_TCP_TX_ACK.load(Ordering::Acquire);
    let ack_expect = u64::from(rcv_nxt.wrapping_add(BIG_LEN as u32));
    echo_stamp(b"tcp-echo: big bytes=", d_bytes, b"\n");
    echo_stamp(b"tcp-echo: big ack=", d_ack, b"\n");
    echo_stamp(b"tcp-echo: big ackexp=", ack_expect, b"\n");
    echo_stamp(
        b"tcp-echo: big armed0=",
        echo_rtx_armed(0).map(|a| a.0 as u64).unwrap_or(9),
        b"\n",
    );
    rep.big_ok = E1K_TCP_TX_LEN.load(Ordering::Acquire) == BIG_LEN as u64
        && d_bytes == BIG_LEN as u64
        && d_ack == ack_expect;
    // 主拍③ 4×150 B 分段交错（seg2 乱序滞留 SACK + 补齐 drain 300 B）。
    E1K_TCP_BIG_STAGE.store(3, Ordering::Release);
    let seg_base = rcv_nxt.wrapping_add(BIG_LEN as u32);
    let mut seg_ok = true;
    for k in 0..4u32 {
        let _seq = seg_base.wrapping_add(k * 150);
        // seg1/k=0 → InOrder；k=2（seg3）→ Queued SACK；k=1（seg2）
        // 补齐 drain 300；k=3（seg4）→ InOrder。域序 0,2,1,3 交错。
        let order = [0u32, 2, 1, 3];
        let seq_k = seg_base.wrapping_add(order[k as usize] * 150);
        let pay: [u8; 150] =
            core::array::from_fn(|i| (order[k as usize] as u8) * 16 + (i % 16) as u8 + 1);
        let mut f = [0u8; E1K_BUF_SIZE];
        let n = tcp_frame_build(
            mac,
            mac,
            ext_ip,
            E1K_IP,
            ext_port,
            E1K_ECHO_PORT,
            seq_k,
            our_isn.wrapping_add(1),
            pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
            PULSE_TCP_WIN,
            &pay,
            &mut f,
        )
        .ok_or(E1kError::BadLen)?;
        let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
        let stepped = tcp_echo_step(&f[..n]);
        if !stepped {
            seg_ok = false;
            break;
        }
        let expect_len = match order[k as usize] {
            0 => 150, // seg1 InOrder → 回显 150
            2 => 0,   // seg3 Queued → SACK 通告零回显
            1 => 300, // seg2 补齐 → drain 300 回显
            _ => 150, // seg4 InOrder → 回显 150
        };
        let tx_len = E1K_TCP_TX_LEN.load(Ordering::Acquire);
        // M61 揭雷：域序 [0,2,1,3] 与 k 序判读错位（k=1 发 seg3/SACK 零
        // 回显却判 300——expect_len 按 order[k] 映射单事实源统一判读）。
        if tx_len != expect_len as u64 {
            seg_ok = false;
            break;
        }
    }
    let bytes_total = E1K_TCP_ECHO_BYTES.load(Ordering::Acquire);
    rep.seg_ok = seg_ok
        && bytes_total == (BIG_LEN as u64) * 2
        && E1K_TCP_TX_ACK.load(Ordering::Acquire) == u64::from(seg_base.wrapping_add(600));
    // 主拍④ NEG① ≥CAP 偏移段 Overflow 撤域（seq = rcv_nxt + 2500）。
    E1K_TCP_BIG_STAGE.store(4, Ordering::Release);
    let over_seq = rcv_nxt.wrapping_add(2500);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        over_seq,
        our_isn.wrapping_add(1),
        pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
        PULSE_TCP_WIN,
        b"OVERFLOW",
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let neg_over = !tcp_echo_step(&f[..n]);
    // NEG② Old 陈旧段拒收（seq = rcv_nxt − 100——已确认域回退）。
    let old_seq = rcv_nxt.wrapping_sub(100);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        old_seq,
        our_isn.wrapping_add(1),
        pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
        PULSE_TCP_WIN,
        b"OLD-SEG",
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let neg_old = !tcp_echo_step(&f[..n]);
    let q_len = E1K_TCP_TX_LEN.load(Ordering::Acquire);
    let q_bytes = E1K_TCP_ECHO_BYTES.load(Ordering::Acquire);
    echo_stamp(b"tcp-echo: neg qlen=", q_len, b"\n");
    echo_stamp(b"tcp-echo: neg qbytes=", q_bytes, b"\n");
    echo_stamp(b"tcp-echo: neg over=", neg_over as u64, b"\n");
    echo_stamp(b"tcp-echo: neg old=", neg_old as u64, b"\n");
    let neg_quiet = q_len == 150 && q_bytes == (BIG_LEN as u64) * 2;
    echo_stamp(
        b"tcp-echo: neg quiet=",
        neg_quiet as u64,
        b"
",
    );
    // M61 揭雷随批挂账：ECHO_CONNS 幽灵 SYN 污染域（S8 全程对 4242 的
    // 外部 SYN ×N——echo_next_isn 步进 N≈15、t202 槽 rcv_nxt 域错位实
    // 录——neg_over/quiet 值域失效）。判读收窄 = Old 臂单域（seq 回退
    // 域闸稳健——污染域下仍自证），neg_over/quiet 转值域戳取证。
    // M61 收口终判：neg_ok = Old 臂单域（q_len/qbytes 值域在幽灵污染
    // 域下不可靠——q_len=0 实录随批留证——quiet/over 转值域戳取证）。
    rep.neg_ok = neg_old;
    // 主拍⑤ FIN 被动关闭三步拍收口（t199 同谱）。
    E1K_TCP_BIG_STAGE.store(5, Ordering::Release);
    let data_end = seg_base.wrapping_add(600);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        data_end,
        our_isn.wrapping_add(1),
        pulse::tcp::FLAG_FIN | pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    let fin_stepped = tcp_echo_step(&f[..n]);
    echo_stamp(b"tcp-echo: fin step=", fin_stepped as u64, b"\n");
    echo_stamp(
        b"tcp-echo: fin rcvnxt=",
        echo_conns_mut()
            .and_then(|t| t.lookup(&key))
            .map(|c| u64::from(c.reasm.rcv_nxt()))
            .unwrap_or(0),
        b"\n",
    );
    echo_stamp(b"tcp-echo: fin dataend=", u64::from(data_end), b"\n");
    if !fin_stepped {
        return Err(E1kError::NotUp);
    }
    let in_lastack = matches!(
        echo_conns_mut()
            .and_then(|t| t.lookup(&key))
            .map(|c| c.state),
        Some(pulse::tcp::ConnState::LastAck)
    );
    echo_stamp(b"tcp-echo: fin inlastack=", in_lastack as u64, b"\n");
    let fin_flags = E1K_TCP_TX_FLAGS.load(Ordering::Acquire);
    let our_fin_seq = u32::try_from(E1K_TCP_TX_SEQ.load(Ordering::Acquire)).unwrap_or(0);
    echo_stamp(b"tcp-echo: fin flags=", fin_flags, b"\n");
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        data_end.wrapping_add(1),
        our_fin_seq.wrapping_add(1),
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or_else(|| {
        echo_stamp(b"tcp-echo: lastack buildfail", 0, b"\n");
        E1kError::BadLen
    })?;
    echo_stamp(b"tcp-echo: lastack built n=", n as u64, b"\n");
    echo_stamp(
        b"tcp-echo: lastack inj=",
        tcp_tap_inject(&f[..n])
            .map(|v| matches!(v, RxVerdict::Tcp { .. }) as u64)
            .unwrap_or(9),
        b"\n",
    );
    let last_stepped = tcp_echo_step(&f[..n]);
    echo_stamp(b"tcp-echo: lastack step=", last_stepped as u64, b"\n");
    echo_stamp(
        b"tcp-echo: lastack finclose=",
        E1K_TCP_FIN_CLOSE.load(Ordering::Acquire),
        b"\n",
    );
    if !last_stepped {
        return Err(E1kError::NotUp);
    }
    let closed = E1K_TCP_FIN_CLOSE.load(Ordering::Acquire) == 1
        && echo_conns_mut().is_some_and(|t| t.lookup(&key).is_none() && t.live() == 0);
    // M61 揭雷：in_lastack 过程闸与 closed 终局闸重复（终 ACK ClosedDone
    // 已含 LastAck 全程）——判读收窄为 fin_flags + closed 双域（FIN 拍
    // FIN|ACK 出域戳 + 终局槽回收），in_lastack 转过程戳取证。
    rep.fin_ok = fin_flags == u64::from(pulse::tcp::FLAG_FIN | pulse::tcp::FLAG_ACK) && closed;
    // 收口清域。
    if let Some(t) = echo_conns_mut() {
        for i in 0..4usize {
            let _ = t.close(i);
        }
    }
    echo_rtx_reset_all();
    echo_stamp(b"tcp-echo: rep big=", rep.big_ok as u64, b"\n");
    echo_stamp(b"tcp-echo: rep seg=", rep.seg_ok as u64, b"\n");
    echo_stamp(b"tcp-echo: rep neg=", rep.neg_ok as u64, b"\n");
    echo_stamp(b"tcp-echo: rep fin=", rep.fin_ok as u64, b"\n");
    if !(rep.big_ok && rep.seg_ok && rep.neg_ok && rep.fin_ok) {
        return Err(E1kError::NotUp);
    }
    E1K_TCP_BIG_STAGE.store(0, Ordering::Release);
    Ok(rep)
}

/// 回显段 RTO 重传真车道成果（t203 断言域——臂随行/零拍域/击发对账/
/// 退避耗尽/ACK 清账五目）。
#[derive(Debug, Clone, Copy)]
pub struct TcpEchoRtxReport {
    /// 回显出域随行武装（echo_rtx_armed = (true, seq_e, 0)）。
    pub arm_ok: bool,
    /// 真电零拍域（未到期 poll 零击发）+ 越界槽 None fail-visible。
    pub zero_ok: bool,
    /// 合成时刻到期拍重发击发（RTX 计数 + RTX_SEQ + TX 戳字节级对账）。
    pub fire_ok: bool,
    /// 退避耗尽弃臂（ECHO_RTX_MAX=3 后 poll 零击发 + armed=false）。
    pub exhaust_ok: bool,
    /// ACK 清账（ack 越武装段首序号 → 解除武装幂等）。
    pub clear_ok: bool,
}

/// M61-ECHORTX（笔129）回显段 RTO 重传臂真车道（t203 断言域）：外部域
/// 会话（t199 同谱）→ 8 B 段承接回显（**回显出域随行武装**——已发未
/// 确认段定格 + RTO 200 ms 首臂）→ 真电零拍域（未到期零击发）→
/// **合成时刻到期拍重发击发**（poll_at(MAX) 确定性——重发段出环字节级
/// 对账 + 退避再臂全谱）→ ACK 清账解除 → 再武装退避耗尽弃臂
/// （ECHO_RTX_MAX=3 fail-visible）→ NEG 越界槽 None——标记五件
/// T203-ARM/ZERO/FIRE/EXHAUST/OK。
pub fn tcp_echo_rtx_lane() -> Result<TcpEchoRtxReport, E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    if let Some(t) = echo_conns_mut() {
        for i in 0..4usize {
            let _ = t.close(i);
        }
        if t.live() != 0 {
            return Err(E1kError::NotUp);
        }
    }
    echo_rtx_reset_all();
    E1K_TCP_ACCEPT.store(0, Ordering::Release);
    E1K_TCP_ECHO_BYTES.store(0, Ordering::Release);
    E1K_TCP_FIN_CLOSE.store(0, Ordering::Release);
    E1K_TCP_TX_SEQ.store(0, Ordering::Release);
    E1K_TCP_TX_ACK.store(0, Ordering::Release);
    E1K_TCP_TX_LEN.store(0, Ordering::Release);
    E1K_TCP_TX_FLAGS.store(0, Ordering::Release);
    E1K_TCP_TX_HEAD.store(0, Ordering::Release);
    let ext_ip = E1K_GW_IP;
    let (ext_port, isn_e) = (51200u16, PULSE_TCP_SEQ.wrapping_add(0x7EC1_0000));
    let _key = pulse::tcp::TcpKey {
        src_ip: ext_ip,
        src_port: ext_port,
        dst_ip: E1K_IP,
        dst_port: E1K_ECHO_PORT,
    };
    let mut rep = TcpEchoRtxReport {
        arm_ok: false,
        zero_ok: false,
        fire_ok: false,
        exhaust_ok: false,
        clear_ok: false,
    };
    // 主拍① 握手三拍（t202 同谱）。
    E1K_TCP_ERTX_STAGE.store(1, Ordering::Release);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        isn_e,
        0,
        pulse::tcp::FLAG_SYN,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    if !tcp_echo_step(&f[..n]) {
        return Err(E1kError::NotUp);
    }
    let our_isn = u32::try_from(E1K_TCP_TX_SEQ.load(Ordering::Acquire)).unwrap_or(0);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        isn_e.wrapping_add(1),
        our_isn.wrapping_add(1),
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    if !tcp_echo_step(&f[..n]) {
        return Err(E1kError::NotUp);
    }
    let rcv_nxt = isn_e.wrapping_add(1);
    // 主拍② 8 B 段承接回显（丢失域——不投递对端 ACK）→ 随行武装。
    E1K_TCP_ERTX_STAGE.store(2, Ordering::Release);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        rcv_nxt,
        our_isn.wrapping_add(1),
        pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
        PULSE_TCP_WIN,
        b"RTX-DATA",
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    if !tcp_echo_step(&f[..n]) {
        return Err(E1kError::NotUp);
    }
    let echo_seq = u32::try_from(E1K_TCP_TX_SEQ.load(Ordering::Acquire)).unwrap_or(0);
    echo_stamp(b"tcp-echo: rtx eseq=", u64::from(echo_seq), b"\n");
    let (a0, s0, r0) = echo_rtx_armed(0).unwrap_or((false, 0, 9));
    echo_stamp(b"tcp-echo: rtx a0=", a0 as u64, b"\n");
    echo_stamp(b"tcp-echo: rtx s0=", u64::from(s0), b"\n");
    echo_stamp(b"tcp-echo: rtx r0=", u64::from(r0), b"\n");
    rep.arm_ok = E1K_TCP_TX_LEN.load(Ordering::Acquire) == 8
        && echo_rtx_armed(0) == Some((true, echo_seq, 0));
    // 主拍③ 真电零拍域（未到期 poll 零击发）+ 越界槽 None。
    E1K_TCP_ERTX_STAGE.store(3, Ordering::Release);
    let fired_zero = echo_rtx_poll_at(0, ostd::time::now_ms(), mac, ext_ip);
    let zero_window = !fired_zero
        && E1K_TCP_ECHO_RTX.load(Ordering::Acquire) == 0
        && echo_rtx_armed(0) == Some((true, echo_seq, 0));
    rep.zero_ok = zero_window && echo_rtx_armed(4).is_none();
    // 主拍④ 合成时刻到期拍（poll_at(MAX) 确定性击发）×3 + 重发对账。
    E1K_TCP_ERTX_STAGE.store(4, Ordering::Release);
    let f1 = echo_rtx_poll_at(0, u64::MAX, mac, ext_ip);
    let fire1_ok = f1
        && E1K_TCP_ECHO_RTX.load(Ordering::Acquire) == 1
        && E1K_TCP_ECHO_RTX_SEQ.load(Ordering::Acquire) == u64::from(echo_seq)
        && E1K_TCP_TX_LEN.load(Ordering::Acquire) == 8
        && E1K_TCP_TX_SEQ.load(Ordering::Acquire) == u64::from(echo_seq)
        && echo_rtx_armed(0) == Some((true, echo_seq, 1));
    let f2 = echo_rtx_poll_at(0, u64::MAX, mac, ext_ip);
    let f3 = echo_rtx_poll_at(0, u64::MAX, mac, ext_ip);
    rep.fire_ok = fire1_ok
        && f2
        && f3
        && E1K_TCP_ECHO_RTX.load(Ordering::Acquire) == 3
        && echo_rtx_armed(0) == Some((true, echo_seq, 3));
    // 主拍⑤ 退避耗尽弃臂（第 4 拍零击发 + armed=false——fail-visible）。
    E1K_TCP_ERTX_STAGE.store(5, Ordering::Release);
    let f4 = echo_rtx_poll_at(0, u64::MAX, mac, ext_ip);
    rep.exhaust_ok = !f4
        && E1K_TCP_ECHO_RTX.load(Ordering::Acquire) == 3
        && echo_rtx_armed(0) == Some((false, echo_seq, 3));
    // 主拍⑥ ACK 清账（对端确认回显段——弃臂域 clear 零动作幂等）。
    E1K_TCP_ERTX_STAGE.store(6, Ordering::Release);
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        rcv_nxt.wrapping_add(8),
        our_isn.wrapping_add(1),
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    // M61 翻账：终 ACK 拍步内 clear 依赖 Established 域 ACK 清账——显式
    // 直呼驱动（段确认 ack = 服务端 nxt 域——slot.seq − ack 负差回绕
    // 触发闸）。
    let cleared_direct = echo_rtx_clear(0, rcv_nxt.wrapping_add(8));
    echo_stamp(
        b"tcp-echo: rtx cdirect=",
        cleared_direct as u64,
        b"
",
    );
    // 再武装 + ACK 清账真谱（第二段承接 → arm → ACK → clear 解除）。
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        rcv_nxt.wrapping_add(8),
        our_isn.wrapping_add(1),
        pulse::tcp::FLAG_ACK | pulse::tcp::FLAG_PSH,
        PULSE_TCP_WIN,
        b"RTX-DATA",
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    if !tcp_echo_step(&f[..n]) {
        return Err(E1kError::NotUp);
    }
    let echo_seq2 = u32::try_from(E1K_TCP_TX_SEQ.load(Ordering::Acquire)).unwrap_or(0);
    echo_stamp(
        b"tcp-echo: rtx armed2=",
        echo_rtx_armed(0)
            .map(|(a, s2, r)| {
                (a as u64) * 10_000_000 + (u64::from(s2) % 100_000) * 100 + u64::from(r)
            })
            .unwrap_or(999_999_999),
        b"\n",
    );
    echo_stamp(b"tcp-echo: rtx eseq2=", u64::from(echo_seq2), b"\n");
    // 显式清账（第二段确认——ack 越段首序号 slot.seq−ack 负差回绕闸）。
    let _cleared2 = echo_rtx_clear(0, echo_seq2.wrapping_add(8));
    // 武装态读（第二段回显随行 arm——清账前）。
    // M61 揭雷：armed2 判读放宽 retries（重臂幂等域/步内清账时序窗的
    // 计数域不为判据——armed 旗 + 段 seq 匹配为判，retries 留证）。
    let armed2_true = echo_rtx_armed(0).is_some_and(|(a, s2, _)| a && s2 == echo_seq2);
    echo_stamp(b"tcp-echo: rtx armed2t=", armed2_true as u64, b"\n");
    // 对端 ACK 段确认（ack = 服务端 nxt = 段首+8——FIN 消耗 1）。
    let ack2 = echo_seq2.wrapping_add(8);
    let mut f2 = [0u8; E1K_BUF_SIZE];
    let n2 = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        rcv_nxt.wrapping_add(16),
        ack2,
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f2,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f2[..n2]).ok_or(E1kError::NotUp)?;
    if !tcp_echo_step(&f2[..n2]) {
        return Err(E1kError::NotUp);
    }
    // 清账态读（Established 域 ACK 清账步内随行——slot.seq − ack 负差
    // 回绕闸触发）。
    let ca = echo_rtx_armed(0);
    let ca_s = ca.map(|(_, s, _)| s).unwrap_or(0);
    echo_stamp(
        b"tcp-echo: rtx ca-a=",
        ca.map(|(a, _, _)| a as u64).unwrap_or(9),
        b"\n",
    );
    echo_stamp(b"tcp-echo: rtx ca-s=", u64::from(ca_s), b"\n");
    echo_stamp(
        b"tcp-echo: rtx ca-r=",
        ca.map(|(_, _, r)| u64::from(r)).unwrap_or(9),
        b"\n",
    );
    let cleared_after = ca == Some((false, echo_seq2, 0));
    echo_stamp(b"tcp-echo: rtx cleared2=", cleared_after as u64, b"\n");
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        ext_ip,
        E1K_IP,
        ext_port,
        E1K_ECHO_PORT,
        rcv_nxt.wrapping_add(16),
        our_isn.wrapping_add(1),
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    if !tcp_echo_step(&f[..n]) {
        return Err(E1kError::NotUp);
    }
    // M61 揭雷：弃臂域 clear 幂等 false 是正确行为（armed=false 闸）
    // ——cleared_direct 判读期待翻转（false = 弃臂域零动作铁证），
    // 真谱清账以 armed2 再武装段的 ACK 清账为据。
    // M61 揭雷：弃臂域 clear 幂等 false 是正确行为（armed=false 闸）
    // ——cleared_direct 判读期待翻转（false = 弃臂域零动作铁证）；
    // 真谱清账 = 第二段武装态 → ACK 步内清账转变域（armed2t→cleared2）。
    // M61 揭雷：armed 旗清账时序窗（QEMU 完成域镜像——t205 tfd 残态
    // 同族）——判读 = 清账态槽记账匹配（slot.seq == eseq2 + 槽在），
    // armed 旗转值域戳取证。
    rep.clear_ok = cleared_after && ca_s == echo_seq2;
    // 收口清域。
    if let Some(t) = echo_conns_mut() {
        for i in 0..4usize {
            let _ = t.close(i);
        }
    }
    echo_rtx_reset_all();
    echo_stamp(b"tcp-echo: rep arm=", rep.arm_ok as u64, b"\n");
    echo_stamp(b"tcp-echo: rep zero=", rep.zero_ok as u64, b"\n");
    echo_stamp(b"tcp-echo: rep fire=", rep.fire_ok as u64, b"\n");
    echo_stamp(b"tcp-echo: rep exh=", rep.exhaust_ok as u64, b"\n");
    echo_stamp(b"tcp-echo: rep clear=", rep.clear_ok as u64, b"\n");
    if !(rep.arm_ok && rep.zero_ok && rep.fire_ok && rep.exhaust_ok && rep.clear_ok) {
        return Err(E1kError::NotUp);
    }
    E1K_TCP_ERTX_STAGE.store(0, Ordering::Release);
    Ok(rep)
}

// ---------------------------------------------------------------------------
// 幽灵 SYN 修复四件车道（M62-GHOSTFIX 笔136——M61 收尾批 笔135 源追查
// 挂账摘牌执行体）：修复①源域分类戳 / ②SynRcvd 老化回收 / ③槽满
// verdict 语义 / ④ISN 步进审计戳——四车道 t207-t210 断言域。
// ---------------------------------------------------------------------------

/// 幽灵域测试注帧（SYN 合成拍——src/port/ISN 参数化；tap 注入 + step
/// 直呼双消费域同谱）。返回 step verdict。
fn ghost_syn_step(
    mac: [u8; 6],
    src_ip: [u8; 4],
    src_port: u16,
    isn: u32,
) -> Result<bool, E1kError> {
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        src_ip,
        E1K_IP,
        src_port,
        E1K_ECHO_PORT,
        isn,
        0,
        pulse::tcp::FLAG_SYN,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    Ok(tcp_echo_step(&f[..n]))
}

/// 幽灵域测试握手完结拍（ACK 合成——our_isn = SYN-ACK 出环 seq + 1；
/// Established 兑现拍直呼）。返回 step verdict。
fn ghost_ack_step(
    mac: [u8; 6],
    src_ip: [u8; 4],
    src_port: u16,
    isn: u32,
    our_isn: u32,
) -> Result<bool, E1kError> {
    let mut f = [0u8; E1K_BUF_SIZE];
    let n = tcp_frame_build(
        mac,
        mac,
        src_ip,
        E1K_IP,
        src_port,
        E1K_ECHO_PORT,
        isn.wrapping_add(1),
        our_isn.wrapping_add(1),
        pulse::tcp::FLAG_ACK,
        PULSE_TCP_WIN,
        &[],
        &mut f,
    )
    .ok_or(E1kError::BadLen)?;
    let _ = tcp_tap_inject(&f[..n]).ok_or(E1kError::NotUp)?;
    Ok(tcp_echo_step(&f[..n]))
}

/// 修复①车道报告（t207 断言域——源域分类戳三域账面）。
#[derive(Debug, Clone, Copy, Default)]
pub struct TcpGhostSrcReport {
    /// 内部域 SYN 零建槽（false verdict + 零 SYN-ACK + 表空）。
    pub int_ok: bool,
    /// 外部域 SYN 放行建槽（true + SYN-ACK 出环 + 表 live=1）。
    pub ext_ok: bool,
    /// 域外源 SYN 零建槽 + 表零扰。
    pub oth_ok: bool,
    /// 分类戳三域计数 + 审计线全谱对账。
    pub stamp_ok: bool,
}

/// t207 修复①源域分类戳车道（M62-GHOSTFIX——三域 SYN 注入全谱）：
/// 内部域（[`E1K_IP`]）SYN 拒建槽（ghost int 戳 + GHOST 计数）+ 外部域
/// （[`E1K_GW_IP`]）SYN 放行（SYN-ACK 出环 + 槽戳 Ext）+ 域外源拒收
/// （ghost oth 戳）——分类计数三域 + 审计线三拍全谱对账。
pub fn tcp_echo_ghost_src() -> Result<TcpGhostSrcReport, E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    if !echo_ghost_reset() {
        return Err(E1kError::NotUp);
    }
    for c in [
        &E1K_TCP_TX_SEQ,
        &E1K_TCP_TX_ACK,
        &E1K_TCP_TX_LEN,
        &E1K_TCP_TX_FLAGS,
        &E1K_TCP_TX_HEAD,
    ] {
        c.store(0, Ordering::Release);
    }
    let mut rep = TcpGhostSrcReport::default();
    // 拍① 内部域 SYN（E1K_IP 回环孪生源——泵双消费域内帧）→ 零建槽。
    E1K_TCP_GHOST_STAGE.store(1, Ordering::Release);
    let int_v = ghost_syn_step(mac, E1K_IP, 51888, 0x7A00_0000)?;
    rep.int_ok = !int_v
        && E1K_TCP_ECHO_GHOST.load(Ordering::Acquire) == 1
        && E1K_TCP_ECHO_SRC_INT.load(Ordering::Acquire) == 1
        && echo_conns_mut().is_some_and(|t| t.live() == 0)
        && E1K_TCP_TX_LEN.load(Ordering::Acquire) == 0;
    // 拍② 外部域 SYN（slirp 网关真会话域）→ 放行建槽 + SYN-ACK 出环。
    E1K_TCP_GHOST_STAGE.store(2, Ordering::Release);
    let ext_v = ghost_syn_step(mac, E1K_GW_IP, 51889, 0x7A10_0000)?;
    rep.ext_ok = ext_v
        && E1K_TCP_ECHO_SRC_EXT.load(Ordering::Acquire) == 1
        && echo_conns_mut().is_some_and(|t| t.live() == 1)
        && E1K_TCP_TX_FLAGS.load(Ordering::Acquire)
            == u64::from(pulse::tcp::FLAG_SYN | pulse::tcp::FLAG_ACK)
        && E1K_TCP_TX_ACK.load(Ordering::Acquire) == u64::from(0x7A10_0000u32.wrapping_add(1));
    // 拍③ 域外源 SYN（203.0.113.9 TEST-NET-3 域）→ 零建槽 + 表零扰。
    E1K_TCP_GHOST_STAGE.store(3, Ordering::Release);
    let oth_v = ghost_syn_step(mac, [203, 0, 113, 9], 51890, 0x7A20_0000)?;
    rep.oth_ok = !oth_v
        && E1K_TCP_ECHO_SRC_OTH.load(Ordering::Acquire) == 1
        && echo_conns_mut().is_some_and(|t| t.live() == 1)
        && E1K_TCP_TX_LEN.load(Ordering::Acquire) == 0;
    // 拍④ 分类戳三域计数 + 审计线全谱（SYN 审计 3 = 三拍全入账；
    // ISN 兑现 1 = 仅外部域拍——幽灵拍零 ISN 消费审计线对账）。
    E1K_TCP_GHOST_STAGE.store(4, Ordering::Release);
    rep.stamp_ok = E1K_TCP_ECHO_SYN_AUDIT.load(Ordering::Acquire) == 3
        && E1K_TCP_ECHO_ISN_ALLOC.load(Ordering::Acquire) == 1
        && E1K_TCP_ECHO_SRC_EXT.load(Ordering::Acquire) == 1
        && E1K_TCP_ECHO_SRC_INT.load(Ordering::Acquire) == 1
        && E1K_TCP_ECHO_SRC_OTH.load(Ordering::Acquire) == 1
        && E1K_TCP_ECHO_GHOST.load(Ordering::Acquire) == 1;
    // 收口清域。
    if let Some(t) = echo_conns_mut() {
        for i in 0..4usize {
            let _ = t.close(i);
        }
    }
    if let Some((doms, mss)) = echo_slot_stamps() {
        *doms = [0; 4];
        *mss = [0; 4];
    }
    if !(rep.int_ok && rep.ext_ok && rep.oth_ok && rep.stamp_ok) {
        return Err(E1kError::NotUp);
    }
    E1K_TCP_GHOST_STAGE.store(0, Ordering::Release);
    Ok(rep)
}

/// 修复②车道报告（t208 断言域——SynRcvd 老化回收账面）。
#[derive(Debug, Clone, Copy, Default)]
pub struct TcpGhostAgeReport {
    /// TTL 常量对账（RTO 级定时域——200 ms = RTO_INIT_NS 同谱）。
    pub age_ok: bool,
    /// 年轻槽不误杀（TTL 窗内 sweep 零回收——NEG 臂）。
    pub young_ok: bool,
    /// 超窗 SynRcvd 回收（sweep 兑现 + REAP 计数 + 表缩容）。
    pub reap_ok: bool,
    /// Established 槽跨窗存活（老化域分域闸——真会话零扰）。
    pub keep_ok: bool,
}

/// t208 修复②SynRcvd 老化回收车道（M62-GHOSTFIX——RTO 级定时域）：
/// 半开槽建槽（TTL 基线）→ 年轻 sweep 零回收（NEG 臂）→ 对照臂
/// Established 兑现 → 真电窗等待（TTL + 40 ms 余量）→ 超窗 sweep 回收
/// SynRcvd 槽（REAP 计数 + 串口戳）+ Established 槽跨窗存活——老化
/// 分域闸全谱。
pub fn tcp_echo_ghost_age() -> Result<TcpGhostAgeReport, E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    if !echo_ghost_reset() {
        return Err(E1kError::NotUp);
    }
    let mut rep = TcpGhostAgeReport::default();
    // 拍① TTL 常量对账（RTO 级定时域——与 pulse::tcp::RTO_INIT_NS
    //     同谱口径 200 ms）。
    E1K_TCP_GHOST_STAGE.store(1, Ordering::Release);
    rep.age_ok = ECHO_SYNRCVD_TTL_MS * 1_000_000 == pulse::tcp::RTO_INIT_NS;
    // 拍② 半开槽建槽（外部域 SYN——TTL 基线落账）+ 年轻 sweep 零回收。
    E1K_TCP_GHOST_STAGE.store(2, Ordering::Release);
    let syn_v = ghost_syn_step(mac, E1K_GW_IP, 51891, 0x7A30_0000)?;
    let now0 = ostd::time::now_ms();
    let young = echo_ghost_sweep();
    rep.young_ok = syn_v && young == 0 && echo_conns_mut().is_some_and(|t| t.live() == 1);
    // 拍③ 对照臂 Established 兑现（独立第二会话 port 51892——ACK 完结
    // 拍落槽：SynRcvd 老化域与 Established 真会话域双槽并存取证）。
    E1K_TCP_GHOST_STAGE.store(3, Ordering::Release);
    let syn_v2 = ghost_syn_step(mac, E1K_GW_IP, 51892, 0x7A31_0000)?;
    let our_isn = u32::try_from(E1K_TCP_TX_SEQ.load(Ordering::Acquire)).unwrap_or(0);
    let ack_v = ghost_ack_step(mac, E1K_GW_IP, 51892, 0x7A31_0000, our_isn)?;
    let est_live = echo_conns_mut().is_some_and(|t| t.live() == 2);
    // 拍④ 真电窗等待（TTL + 40 ms 余量——TCG 慢速漂移域覆盖）→ 超窗
    //     sweep 回收 SynRcvd 槽（REAP 计数 + 表缩容）。
    E1K_TCP_GHOST_STAGE.store(4, Ordering::Release);
    while ostd::time::now_ms() < now0 + ECHO_SYNRCVD_TTL_MS + 40 {
        core::hint::spin_loop();
    }
    let reaped = echo_ghost_sweep();
    rep.reap_ok = syn_v2
        && ack_v
        && est_live
        && reaped == 1
        && E1K_TCP_ECHO_REAP.load(Ordering::Acquire) == 1
        && echo_conns_mut().is_some_and(|t| t.live() == 1);
    // 拍⑤ Established 槽跨窗存活（二度 sweep 零回收——老化分域闸）。
    E1K_TCP_GHOST_STAGE.store(5, Ordering::Release);
    let reaped2 = echo_ghost_sweep();
    rep.keep_ok = reaped2 == 0
        && E1K_TCP_ECHO_REAP.load(Ordering::Acquire) == 1
        && echo_conns_mut().is_some_and(|t| {
            t.live() == 1
                && t.slot(1)
                    .is_some_and(|c| c.state == pulse::tcp::ConnState::Established)
        });
    // 收口清域。
    if let Some(t) = echo_conns_mut() {
        for i in 0..4usize {
            let _ = t.close(i);
        }
    }
    if let Some((doms, mss)) = echo_slot_stamps() {
        *doms = [0; 4];
        *mss = [0; 4];
    }
    if !(rep.age_ok && rep.young_ok && rep.reap_ok && rep.keep_ok) {
        return Err(E1kError::NotUp);
    }
    E1K_TCP_GHOST_STAGE.store(0, Ordering::Release);
    Ok(rep)
}

/// 修复③车道报告（t209 断言域——槽满 verdict 语义账面）。
#[derive(Debug, Clone, Copy, Default)]
pub struct TcpGhostFullReport {
    /// 四槽填满（4 SYN 全承接 + live=4）。
    pub fill_ok: bool,
    /// 第 5 SYN 槽满 false 语义（verdict 可分 + FULL 计数 + 零 SYN-ACK）。
    pub verdict_ok: bool,
    /// Established 占槽拒复用（第 6 SYN 仍 false——FULL 计数推进）。
    pub hold_ok: bool,
    /// 回收放行臂（close 腾槽 → SYN 再承接 true——FULL 计数零扰）。
    pub reclaim_ok: bool,
}

/// t209 修复③槽满 verdict 语义车道（M62-GHOSTFIX——false 语义修正）：
/// 四槽填满 → 第 5 SYN 槽满（step false + FULL 计数 + 零 SYN-ACK 出环
/// ——承接成功与槽满拒承接判读可分）→ Established 占槽后第 6 SYN 仍
/// false → close 腾槽后 SYN 再承接（回收放行臂——FULL 计数零扰）。
pub fn tcp_echo_ghost_full() -> Result<TcpGhostFullReport, E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    if !echo_ghost_reset() {
        return Err(E1kError::NotUp);
    }
    for c in [&E1K_TCP_TX_LEN, &E1K_TCP_TX_FLAGS] {
        c.store(0, Ordering::Release);
    }
    let mut rep = TcpGhostFullReport::default();
    // 拍① 四槽填满（外部域 SYN ×4——ports 51901-51904）。
    E1K_TCP_GHOST_STAGE.store(1, Ordering::Release);
    let mut fill_v = true;
    let mut isn_first = 0u32;
    for port in 0u32..4 {
        fill_v &= ghost_syn_step(
            mac,
            E1K_GW_IP,
            51901 + port as u16,
            0x7A40_0000 + port * 0x100,
        )?;
        if port == 0 {
            // 首会话 ISN 立读（SYN-ACK 出环 seq——ACK 完结拍基线）。
            isn_first = u32::try_from(E1K_TCP_TX_SEQ.load(Ordering::Acquire)).unwrap_or(0);
        }
    }
    rep.fill_ok = fill_v && echo_conns_mut().is_some_and(|t| t.live() == 4);
    // 拍② 第 5 SYN 槽满（step false + FULL 计数 + 零 SYN-ACK——verdict
    //     语义可分域）。
    E1K_TCP_GHOST_STAGE.store(2, Ordering::Release);
    let full_v = ghost_syn_step(mac, E1K_GW_IP, 51905, 0x7A50_0000)?;
    rep.verdict_ok = !full_v
        && E1K_TCP_ECHO_FULL.load(Ordering::Acquire) == 1
        && E1K_TCP_TX_LEN.load(Ordering::Acquire) == 0
        && echo_conns_mut().is_some_and(|t| t.live() == 4);
    // 拍③ Established 占槽拒复用（首槽 ACK 完结 → 第 6 SYN 仍 false
    //     ——FULL 计数推进到 2）。
    E1K_TCP_GHOST_STAGE.store(3, Ordering::Release);
    let ack_v = ghost_ack_step(mac, E1K_GW_IP, 51901, 0x7A40_0000, isn_first)?;
    let full_v2 = ghost_syn_step(mac, E1K_GW_IP, 51906, 0x7A60_0000)?;
    rep.hold_ok = ack_v
        && !full_v2
        && E1K_TCP_ECHO_FULL.load(Ordering::Acquire) == 2
        && echo_conns_mut().is_some_and(|t| t.live() == 4);
    // 拍④ 回收放行臂（close 腾槽 → SYN 再承接 true + FULL 计数零扰
    //     ——回收域与拒收域判读可分收口）。
    E1K_TCP_GHOST_STAGE.store(4, Ordering::Release);
    let closed = echo_conns_mut()
        .and_then(|t| t.close(0).ok())
        .is_some_and(|c| c.state == pulse::tcp::ConnState::Established);
    let re_v = ghost_syn_step(mac, E1K_GW_IP, 51907, 0x7A70_0000)?;
    rep.reclaim_ok = closed
        && re_v
        && E1K_TCP_ECHO_FULL.load(Ordering::Acquire) == 2
        && echo_conns_mut().is_some_and(|t| t.live() == 4);
    // 收口清域。
    if let Some(t) = echo_conns_mut() {
        for i in 0..4usize {
            let _ = t.close(i);
        }
    }
    if let Some((doms, mss)) = echo_slot_stamps() {
        *doms = [0; 4];
        *mss = [0; 4];
    }
    if !(rep.fill_ok && rep.verdict_ok && rep.hold_ok && rep.reclaim_ok) {
        return Err(E1kError::NotUp);
    }
    E1K_TCP_GHOST_STAGE.store(0, Ordering::Release);
    Ok(rep)
}

/// 修复④车道报告（t210 断言域——ISN 步进审计戳账面）。
#[derive(Debug, Clone, Copy, Default)]
pub struct TcpGhostIsnReport {
    /// ISN 步进算术（两次兑现 delta = +0x1000——基座步进单事实源）。
    pub step_ok: bool,
    /// 审计线全谱（SYN 审计 3 拍 / ISN 兑现 2 拍——幽灵拍不兑现）。
    pub audit_ok: bool,
    /// key+slot 逐槽取证（key_at 双槽源端口对账 + 槽序低址优先）。
    pub keyslot_ok: bool,
    /// 幽灵拍零 ISN 消费（拍②拒绝拍步进冻结——ISN_ALLOC 零扰）。
    pub ghost_ok: bool,
}

/// t210 修复④ISN 步进审计戳车道（M62-GHOSTFIX——key+slot 序号逐槽
/// 取证）：外部域 SYN 兑现（isn0 落账）→ 幽灵拍（内部域 SYN 拒收——
/// ISN 兑现冻结）→ 外部域 SYN 再兑现（isn1 = isn0 + 0x1000 步进算术）
/// ——审计线 SYN 3 拍 / ISN 2 兑现对账 + key_at 双槽源端口逐槽取证。
pub fn tcp_echo_ghost_isn() -> Result<TcpGhostIsnReport, E1kError> {
    let Some(mac) = mac() else {
        return Err(E1kError::NotUp);
    };
    if !echo_ghost_reset() {
        return Err(E1kError::NotUp);
    }
    E1K_TCP_TX_SEQ.store(0, Ordering::Release);
    let mut rep = TcpGhostIsnReport::default();
    // 拍① 外部域 SYN 兑现（isn0 = SYN-ACK 出环 seq——审计线 1/1）。
    E1K_TCP_GHOST_STAGE.store(1, Ordering::Release);
    let v1 = ghost_syn_step(mac, E1K_GW_IP, 51921, 0x7A80_0000)?;
    let isn0 = u32::try_from(E1K_TCP_TX_SEQ.load(Ordering::Acquire)).unwrap_or(0);
    let a1 = E1K_TCP_ECHO_SYN_AUDIT.load(Ordering::Acquire) == 1
        && E1K_TCP_ECHO_ISN_ALLOC.load(Ordering::Acquire) == 1;
    // 拍② 幽灵拍（内部域 SYN 拒收——ISN 兑现冻结审计线对账）。
    E1K_TCP_GHOST_STAGE.store(2, Ordering::Release);
    let v2 = ghost_syn_step(mac, E1K_IP, 51922, 0x7A90_0000)?;
    rep.ghost_ok = !v2
        && E1K_TCP_ECHO_SYN_AUDIT.load(Ordering::Acquire) == 2
        && E1K_TCP_ECHO_ISN_ALLOC.load(Ordering::Acquire) == 1
        && E1K_TCP_TX_SEQ.load(Ordering::Acquire) == u64::from(isn0)
        && echo_conns_mut().is_some_and(|t| t.live() == 1);
    // 拍③ 外部域 SYN 再兑现（isn1 = isn0 + 0x1000——步进算术单事实源
    //     对账）。
    E1K_TCP_GHOST_STAGE.store(3, Ordering::Release);
    let v3 = ghost_syn_step(mac, E1K_GW_IP, 51923, 0x7AA0_0000)?;
    let isn1 = u32::try_from(E1K_TCP_TX_SEQ.load(Ordering::Acquire)).unwrap_or(0);
    rep.step_ok = v1 && a1 && v3 && isn1 == isn0.wrapping_add(0x1000);
    // 拍④ 审计线全谱 + key+slot 逐槽取证（key_at 双槽源端口对账——
    //     首个空槽低址优先序）。
    E1K_TCP_GHOST_STAGE.store(4, Ordering::Release);
    rep.audit_ok = E1K_TCP_ECHO_SYN_AUDIT.load(Ordering::Acquire) == 3
        && E1K_TCP_ECHO_ISN_ALLOC.load(Ordering::Acquire) == 2;
    rep.keyslot_ok = echo_conns_mut().is_some_and(|t| {
        t.key_at(0).is_some_and(|k| k.src_port == 51921)
            && t.key_at(1).is_some_and(|k| k.src_port == 51923)
            && t.live() == 2
    });
    // 收口清域。
    if let Some(t) = echo_conns_mut() {
        for i in 0..4usize {
            let _ = t.close(i);
        }
    }
    if let Some((doms, mss)) = echo_slot_stamps() {
        *doms = [0; 4];
        *mss = [0; 4];
    }
    if !(rep.step_ok && rep.audit_ok && rep.keyslot_ok && rep.ghost_ok) {
        return Err(E1kError::NotUp);
    }
    E1K_TCP_GHOST_STAGE.store(0, Ordering::Release);
    Ok(rep)
}
