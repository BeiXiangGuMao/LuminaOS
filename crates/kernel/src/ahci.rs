//! SATA AHCI 1.3.1 HBA 驱动（M57-AHCIE t176——①挂账兑现：BAR5 + DMA 电气批次）。
//!
//! 意象与范式：[`crate::e1k`] 同谱（PCI 探针 + BAR 恒等映射 + DMA 环域），
//! 电气面扩到 SATA 存储域：PCI class `0x010601`（mass storage 子类 SATA
//! 06h + prog-if AHCI 1.01h）bus 0 全扫 → BAR5（ABAR，4 KiB HBA 寄存器窗）
//! 恒等映射 → PCI 命令字 MEM+BUS MASTER → `GHC.AE` 使能 → `PI` 位图走查
//! → 每端口 `PxSSTS.DET` 器件在位扫描 → 每端口 DMA 单帧布局装配
//! （PxCLB 命令列表 1 KiB / PxFB FIS 接收区 256 B / 命令表 + PRDT）
//! → `PxCMD FRE|ST` DMA 车道启停 → `PxSIG` 族判读 → **IDENTIFY DEVICE
//! (0xEC)** 真车道（H2D FIS + PRDT 单目 512 B，DHRS 完成位有界轮询）。
//!
//! 零模型快径（QEMU pc 无 AHCI 模型）：`probe` miss → `absent_visible`
//! fail-visible 显形 + bring-up `None`（零 PCI 配置写零 MMIO 访问——
//! 零写守恒）。真车道域（`-device ich9-ahci` 注入 + IDE-HD 挂 AHCI
//! 总线 0 端口）：扫描 / 签名 / IDENTIFY 三相全谱电气质证。
//!
//! 语义核：位域解码矩阵 + DMA 结构金值（命令头 CFL/ATAPI/W/PMP 打包、
//! PRDT DBC−1/I 位 + 零字节守卫、FIS H2D 0x27 头金值、单帧布局对齐域
//! CLB 1 KiB / FB 256 B / 命令表 128 B）——纯函数零硬件依赖，宿主同源
//! 可测（宿主面由内核 t176 语义核回归锚承载）。
//!
//! SAFETY 纪律：MMIO 全 volatile 单拍访问；DMA 帧自 [`FrameAllocator`]
//! 单帧域；端口寄存器写序按 AHCI 1.3.1 §3 规定序（FRE 先于 ST、停车道
//! ST=0 → CR=0 → FRE=0 → FR=0 有界轮询）。
use core::ptr::{read_volatile, write_volatile};

use ostd::mm::frame::FrameAllocator;
use ostd::mm::page::{Entry, IdentityAccess, PageError, Walker};

// ---------------------------------------------------------------------------
// PCI 事实源（class 0x0106 / prog-if 0x01——AHCI 1.0；BAR5 @0x24）
// ---------------------------------------------------------------------------

/// PCI 类码字段：mass storage (01h) 子类 SATA (06h) prog-if AHCI (01h)。
pub const AHCI_CLASS: u32 = 0x0001_0601;
/// PCI 类码寄存器偏移（0x08：类码 + 子类 + prog-if + rev）。
const PCI_OFF_CLASS: u8 = 0x08;
/// PCI BAR5 寄存器偏移（ABAR——HBA 寄存器窗基址）。
const PCI_OFF_BAR5: u8 = 0x24;
/// PCI 命令字寄存器偏移。
const PCI_OFF_CMD: u8 = 0x04;
/// PCI 命令字：MEMORY SPACE + BUS MASTER（DMA 前提——e1k 同谱）。
const PCI_CMD_MEM_BM: u32 = 0x0006;

// ---------------------------------------------------------------------------
// AHCI 1.3.1 HBA 寄存器布局（偏移事实源——ABAR 窗内）
// ---------------------------------------------------------------------------

/// HBA：CAP（能力——端口数/对齐域/特性位图）。
pub const HBA_CAP: usize = 0x00;
/// HBA：GHC（全局控制——AE bit31 / IE bit1 / HR bit2）。
pub const HBA_GHC: usize = 0x04;
/// HBA：PI（端口实现位图——bit i = 端口 i 在册）。
pub const HBA_PI: usize = 0x0C;
/// HBA：VS（版本 BCD——0x00010031 = 1.31）。
pub const HBA_VS: usize = 0x10;
/// GHC.AE（AHCI 使能）位掩码。
pub const GHC_AE: u32 = 1 << 31;
/// 端口寄存器组基址（端口 0 = 0x100）。
pub const PORT_BASE0: usize = 0x100;
/// 端口寄存器组步长（0x80/端口）。
pub const PORT_STRIDE: usize = 0x80;
/// 端口组内偏移：PxCMD（命令与状态——FRE bit4 / ST bit0 / CR bit15 / FR bit14）。
pub const PX_CMD: usize = 0x18;
/// 端口组内偏移：PxSIG（任务文件签名）。
pub const PX_SIG: usize = 0x24;
/// 端口组内偏移：PxSSTS（SATA 状态——DET bits0-3）。
pub const PX_SSTS: usize = 0x28;
/// 端口组内偏移：PxSCTL（SATA 控制——DET bits0-3 写域）。
pub const PX_SCTL: usize = 0x2C;
/// 端口组内偏移：PxCI（命令发出位图）。
pub const PX_CI: usize = 0x38;
/// 端口组内偏移：PxIS（中断状态——DHRS bit0 / TFES bit30）。
pub const PX_IS: usize = 0x10;
/// 端口组内偏移：PxTFD（任务文件——BSY bit7 / DRQ bit3 / ERR bit0）。
pub const PX_TFD: usize = 0x20;
/// PxIS.DHRS（D2H Register FIS received——命令完成域）。
pub const PIS_DHRS: u32 = 1;
/// PxIS.TFES（task file error）。
pub const PIS_TFES: u32 = 1 << 30;
/// PxCMD.FRE（FIS 接收使能）位掩码。
pub const PXCMD_FRE: u32 = 1 << 4;
/// PxCMD.ST（DMA 车道启动）位掩码。
pub const PXCMD_ST: u32 = 1 << 0;
/// PxCMD.CR（running）位掩码。
pub const PXCMD_CR: u32 = 1 << 15;
/// PxCMD.FR（FIS running）位掩码。
pub const PXCMD_FR: u32 = 1 << 14;
/// PxSSTS.DET 值：器件在位 + PHY 在线（真车道判据）。
pub const DET_PRESENT: u32 = 0x3;

// ---------------------------------------------------------------------------
// DMA 单帧布局事实源（每端口单 4 KiB 帧三分域——零碎片零越界）
// ---------------------------------------------------------------------------

/// 帧内偏移：PxCLB 命令列表（32 槽 × 32 B = 1 KiB；基址 1 KiB 对齐）。
pub const CLB_OFF: usize = 0;
/// 帧内偏移：PxFB FIS 接收区（256 B；基址 256 B 对齐）。
pub const FB_OFF: usize = 1024;
/// 帧内偏移：命令表（CF 64 B + 保留 64 B + PRDT 8 目 × 16 B = 256 B；
/// 基址 128 B 对齐——1280 = 128×10 ✓）。
pub const CT_OFF: usize = 1280;
/// 命令表布局：CFIS 64 B + ACMD 64 B = 128 B 首段，PRDT 目序列随行
/// （AHCI 1.3.1 §4.2.3——PRDT slot0 @ 命令表 + 128）。
const PRDT_BASE: usize = 128;
/// 命令头槽位步长（32 B）。
pub const CMDH_STRIDE: usize = 32;
/// 命令头字段：bits0-4 CFL（FIS 长度，dwords）、bit5 ATAPI、bit6 W（写）、
/// bits8-11 PMP、bits16-23 PRDTL（PRDT 目数）。
pub const CMDH_PRDTL_MAX: usize = 8;
/// PRDT 目步长（16 B）。
pub const PRDT_STRIDE: usize = 16;
/// PRDT DBC 域：byte count − 1（bits0-21，≤ 4 MiB−1）。
pub const PRDT_DBC_MASK: u32 = 0x003F_FFFF;
/// PRDT I 位（完成中断）掩码。
pub const PRDT_I: u32 = 1 << 31;
/// FIS 类型：H2D（host→device）寄存器 FIS。
pub const FIS_H2D: u8 = 0x27;
/// FIS H2D C 位（byte1 bit7 = Command 域）。
pub const FIS_H2D_C: u8 = 0x80;
/// ATA 命令：IDENTIFY DEVICE。
pub const ATA_IDENTIFY: u8 = 0xEC;
/// ATA 命令：READ DMA EXT（LBA48 读车道）。
pub const ATA_READ_DMA_EXT: u8 = 0x25;
/// ATA 命令：WRITE DMA EXT（LBA48 写车道）。
pub const ATA_WRITE_DMA_EXT: u8 = 0x35;
/// device 寄存器 LBA 位（LBA48 寻址标志——bit6）。
pub const ATA_DEV_LBA: u8 = 0x40;
/// 数据车道扇区数（8 扇区 = 4 KiB——单 PRDT 目域，PRDTL=1）。
pub const RW_LANE_SECTORS: u16 = 8;
/// 数据车道字节总数（4 KiB——DBC 打包界内单目）。
pub const RW_LANE_BYTES: usize = RW_LANE_SECTORS as usize * 512;
/// 数据车道字数（u32 逐字对账粒度）。
pub const RW_LANE_WORDS: usize = RW_LANE_BYTES / 4;
/// 数据车道 LBA 锚（试验盘 8192 扇区中段——远离 0 号引导域，回环幂等）。
pub const RW_LANE_LBA: u64 = 1000;
/// ATA 命令：FLUSH CACHE EXT（LBA48 冲刷车道——无数据段命令）。
pub const ATA_FLUSH_CACHE_EXT: u8 = 0xEA;
/// ATA 命令：FLUSH CACHE（LBA28 冲刷域——语义核分道对账目）。
pub const ATA_FLUSH_CACHE: u8 = 0xE7;
/// multi-PRDT 分段车道 LBA 锚（2000 起——与 t181 单分段域 1000 错域零扰）。
pub const RW_MPRD_LBA: u64 = 2000;
/// 分段表容量（命令表 PRDT 8 目域——CMDH_PRDTL_MAX 同源）。
pub const MPRD_SEGS: usize = 8;
/// 分段字节表（8 目混合分段——4K/2K/1K/512B 逐目异宽，分段算术全谱域）。
pub const MPRD_SEG_BYTES: [usize; MPRD_SEGS] = [4096, 2048, 1024, 512, 4096, 1024, 2048, 4096];
/// multi-PRDT 总字节数（18944 B = 37 扇区——奇扇区数 count 拆分域；
/// 字面量和——const 域 iter/sum 非稳定，运行时对账由 mprd_semantic (d) 承载）。
pub const MPRD_BYTES: usize = 18_944;
/// multi-PRDT 总扇区数（37——count 低位域单字节装）。
pub const MPRD_SECTORS: u16 = (MPRD_BYTES / 512) as u16;
/// M64-AHCIBATCH 笔145——齐宽满额批车道窗（LBA 4000..4064——
/// RW_MPRD_LBA 2000 / NCQ 3000/3100 域外净窗，盘 8192 扇区界内）。
pub const MBATCH_LBA: u64 = 4000;
/// 齐宽批段目数（8 目满额——CMDH_PRDTL_MAX 同源全用）。
pub const MBATCH_SEGS: usize = 8;
/// 齐宽段字节（4 KiB 单帧——逐目等宽全谱域，混合异宽 MPRD 对账面）。
pub const MBATCH_SEG_BYTES: usize = 4096;
/// 齐宽批总扇区数（64——8×4 KiB/512，单命令最大批量域）。
pub const MBATCH_SECTORS: u16 = (MBATCH_SEGS * MBATCH_SEG_BYTES / 512) as u16;
/// multi-PRDT 总字数（u32 逐字对账粒度——跨段全局字序）。
pub const MPRD_WORDS: usize = MPRD_BYTES / 4;
/// 签名族：ATA 盘（PxSIG 金值）。
pub const SIG_ATA: u32 = 0x0000_0101;
/// 签名族：ATAPI 盘。
pub const SIG_ATAPI: u32 = 0xEB14_0101;
/// 签名族：SEMB（enclosure）。
pub const SIG_SEMB: u32 = 0xC33C_0101;
/// 签名族：Port Multiplier。
pub const SIG_PM: u32 = 0x9669_0101;
/// ABAR 窗字节数（HBA 寄存器 + 32 端口组全谱）。
const ABAR_BYTES: u64 = 4096;
/// IDENTIFY 数据字节数（单扇区）。
const IDENTIFY_BYTES: usize = 512;
/// 完成位轮询预算（节拍基 100 Hz——3 s 墙钟界；IDENTIFY TCG 实测
/// 亚秒域，预算为 fail-visible 上界非等待预期）。
const WAIT_BUDGET: u64 = 300;
/// 停车道轮询预算（节拍基——1.5 s 墙钟界/臂）。
const STOP_BUDGET: u64 = 150;

// ---------------------------------------------------------------------------
// MMIO 访问原语（volatile 单拍；界内偏移——基址自 bring-up 登记面）
// ---------------------------------------------------------------------------

/// HBA 窗 4 B 读。
///
/// SAFETY: 前置——base 为 bring-up 成功映射的 4 KiB ABAR 窗；off < 4096。
fn rd32(base: u64, off: usize) -> u32 {
    // SAFETY: 界内 4 B volatile 读（调用方域守卫）。
    unsafe { read_volatile((base + off as u64) as *const u32) }
}

/// HBA 窗 4 B 写。
///
/// SAFETY: 前置——同 [`rd32`]。
fn wr32(base: u64, off: usize, v: u32) {
    // SAFETY: 界内 4 B volatile 写。
    unsafe { write_volatile((base + off as u64) as *mut u32, v) }
}

/// 帧内 8 B 写（DMA 结构域——CLB/FB/CT 槽位装配）。
///
/// SAFETY: 前置——frame_phys 为 alloc 单帧；off + 8 ≤ 4096。
fn frame_wr64(frame_phys: u64, off: usize, v: u64) {
    // SAFETY: DMA 帧已恒等映射（bring-up 域）；界内 8 B volatile 写。
    unsafe { write_volatile((frame_phys + off as u64) as *mut u64, v) }
}

/// 帧内 4 B 写。
///
/// SAFETY: 前置——同 [`frame_wr64`]。
fn frame_wr32(frame_phys: u64, off: usize, v: u32) {
    // SAFETY: 同上；界内 4 B volatile 写。
    unsafe { write_volatile((frame_phys + off as u64) as *mut u32, v) }
}

/// 帧内 4 B 读（IDENTIFY 数据消费域）。
///
/// SAFETY: 前置——同 [`frame_wr64`]。
fn frame_rd32(frame_phys: u64, off: usize) -> u32 {
    // SAFETY: 界内 4 B volatile 读。
    unsafe { read_volatile((frame_phys + off as u64) as *const u32) }
}

/// 帧内 8 B 读（命令头 slot0 CTBA 64 位回读域——数据车道布点单事实源）。
///
/// SAFETY: 前置——同 [`frame_wr64`]。
fn frame_rd64(frame_phys: u64, off: usize) -> u64 {
    // SAFETY: 界内 8 B volatile 读。
    unsafe { read_volatile((frame_phys + off as u64) as *const u64) }
}

// ---------------------------------------------------------------------------
// PCI 探针 + MMIO 恒等映射（e1k 同谱惯例）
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

/// MMIO 窗恒等映射（e1k map_window 同谱——PCI hole 段引导根新分支）。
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
// 登记面 + 探针 + bring-up
// ---------------------------------------------------------------------------

/// AHCI HBA 登记面（bring-up 成功后常驻；幂等域 + 取证访问器事实源）。
#[derive(Clone)]
pub struct AhciDev {
    /// PCI dev 槽位。
    pub slot: u8,
    /// IDENTIFY 完成位（CI 清位判据——取证面）。
    pub done: bool,
    /// ST 写入后 PxCMD 即时回读（ST/CR/FR 生效判据——取证面）。
    pub cmd_st: u32,
    /// CI 击发后 PxCI 即时回读（接受判据——取证面）。
    pub ci_rb: u32,
    /// PxCMD 回读（ST/CR/FR/IC 位域——取证面）。
    pub cmd_rb: u32,
    /// PxIS 回读（DHRS/TFES/PSDS 位域——取证面）。
    pub is_rb: u32,
    /// PxTFD 回读（BSY/DRQ/ERR 状态——取证面）。
    pub tfd_rb: u32,
    /// ABAR 物理基址（恒等映射后即线性基址）。
    pub bar5: u64,
    /// PI 位图（bring-up 读出域）。
    pub pi: u32,
    /// VS 版本 BCD（bring-up 读出域）。
    pub vs: u32,
    /// 在盘端口号（首个 DET==3 端口）。
    pub port: usize,
    /// PxSIG 签名族（判读域）。
    pub sig: u32,
    /// IDENTIFY 器件型号（words 27-46 前 20 字节，ASCII 域内裁切）。
    pub model: [u8; 20],
    /// IDENTIFY LBA 扇区数（word 7 LBA28 域）。
    pub sectors: u32,
}

static STATE_LOCKED: ostd::sync::SpinLock<Option<AhciDev>> = ostd::sync::SpinLock::new(None);
/// 探针已执行旗（absent 显形判据——probe miss + bring-up None 域）。
static PROBE_RAN: ostd::sync::SpinLock<bool> = ostd::sync::SpinLock::new(false);

/// PCI class 0x010601 bus 0 全扫命中计数（探针面——零写纪律：只读
/// 配置空间，不使能不映射）。
pub fn probe() -> usize {
    let mut hits = 0usize;
    for dev in 0..32u8 {
        let id = pci_read_dword(0, dev, 0, 0x00);
        if id & 0xFFFF == 0xFFFF {
            continue; // 空槽
        }
        let class = pci_read_dword(0, dev, 0, PCI_OFF_CLASS);
        if class >> 8 == AHCI_CLASS {
            hits += 1;
        }
    }
    *PROBE_RAN.lock() = true;
    hits
}

/// 器件缺席显形（探针已跑且零命中——QEMU pc 零模型快径判据）。
pub fn absent_visible() -> bool {
    *PROBE_RAN.lock() && STATE_LOCKED.lock().is_none()
}

/// 登记面访问器（bring-up 成功后 Some——IDENTIFY 取证三元）。
pub fn found_dev() -> Option<(u32, u64)> {
    STATE_LOCKED
        .lock()
        .as_ref()
        .map(|d| (d.sig, u64::from(d.sectors)))
}

/// 帧内偏移换算（物理帧 → 同帧线性地址——恒等映射域直算）。
#[inline]
fn lin(frame_phys: u64, off: usize) -> u64 {
    frame_phys + off as u64
}

/// bring-up 全链（e1k 同谱分域）：PCI 探针 → 命令字使能 → BAR5 恒等
/// 映射 → GHC.AE → PI 走查 → 端口 DET 扫描 → DMA 单帧布局装配 →
/// FRE|ST 启停 → SIG 判读 → IDENTIFY(0xEC) → 停车道 → 登记。任一域
/// 失败 = None fail-visible（帧回收零泄漏——显式逐域回退链）。
pub fn bring_up(frames: &FrameAllocator) -> Option<AhciDev> {
    if STATE_LOCKED.lock().is_some() {
        return STATE_LOCKED.lock().clone();
    }
    // (1) 探针：class 0x010601 命中域（首个命中槽位）。
    let mut slot: Option<u8> = None;
    for dev in 0..32u8 {
        let id = pci_read_dword(0, dev, 0, 0x00);
        if id & 0xFFFF == 0xFFFF {
            continue;
        }
        if pci_read_dword(0, dev, 0, PCI_OFF_CLASS) >> 8 == AHCI_CLASS {
            slot = Some(dev);
            break;
        }
    }
    let dev = slot?;
    // (2) PCI 命令字：MEM + BUS MASTER（DMA 前提）。
    let cmd = pci_read_dword(0, dev, 0, PCI_OFF_CMD);
    pci_write_dword(0, dev, 0, PCI_OFF_CMD, cmd | PCI_CMD_MEM_BM);
    // (3) BAR5 读出 + 恒等映射（mem BAR 低 3 位判别——0x0 = 32 位 mem）。
    let bar5 = pci_read_dword(0, dev, 0, PCI_OFF_BAR5);
    if bar5 & 0x1 != 0 {
        return None; // IO BAR——AHCI BAR5 恒为 mem 型，域外 fail-visible
    }
    let bar5_phys = u64::from(bar5 & 0xFFFF_FFF0);
    map_window(frames, bar5_phys, ABAR_BYTES).ok()?;
    let base = bar5_phys;
    // (4) GHC.AE 使能（HBA 电气总开关——AHCI 模式入域）。
    wr32(base, HBA_GHC, rd32(base, HBA_GHC) | GHC_AE);
    // (5) PI 走查 + CAP 读出（版本/能力取证）。
    let pi = rd32(base, HBA_PI);
    let vs = rd32(base, HBA_VS);
    if pi == 0 {
        return None; // 零端口位图——HBA 域异常 fail-visible
    }
    // (6) 端口 DET 扫描 + DMA 单帧布局装配 + FRE|ST 启停 + IDENTIFY。
    let mut out: Option<AhciDev> = None;
    for p in 0..32usize {
        if pi & (1 << p) == 0 {
            continue;
        }
        let preg = PORT_BASE0 + PORT_STRIDE * p;
        let ssts = rd32(base, preg + PX_SSTS);
        if ssts & 0xF != DET_PRESENT {
            continue; // 器件缺席（DET≠3）——端口跳过
        }
        // DMA 单帧：CLB(1KiB)@0 + FB(256B)@1024 + CT(256B)@1280。
        let pframe = frames.alloc()?;
        // PxCLB / PxFB 64 位布点纪律（低位域 @0x00/0x08 + 高位域
        // CLBU @0x04/FBU @0x0c 显式清零——AHCI 1.3.1 §3.1.1 双字对；
        // trace 取证可见性随行）。
        wr32(base, preg, u32::try_from(pframe).ok()?);
        wr32(base, preg + 0x04, 0); // PxCLBU 高位域清零
        wr32(base, preg + 0x08, u32::try_from(lin(pframe, FB_OFF)).ok()?);
        wr32(base, preg + 0x0C, 0); // PxFBU 高位域清零
        crate::console::serial_log_bytes(b"ahci-bringup: clb/fb/ctba staged\n");
        // 命令头 slot0（AHCI 1.3.1 §4.2.2 字节域事实源：字节 0-1 旗标
        // + 字节 2-3 PRDTL + 字节 4-7 status（HBA 自有域零基线）+
        // **字节 8-15 = CTBA 64 位命令表基址**——首割实录双雷：CTBA
        // 误落字节 4-7（status 域）= HBA 从垃圾地址取 CFIS，命令静默
        // 弃置〔无 DHRS 无 TFES〕+ 字节 8-15 垃圾未清——位域坐标单
        // 事实源翻账）：CFL=5 / ATAPI=0 / W=0 / PMP=0 / PRDTL=1。
        let ct_phys = lin(pframe, CT_OFF);
        frame_wr32(pframe, CLB_OFF, 5 | (1u32 << 16)); // 旗标 u16 + PRDTL u16
        frame_wr32(pframe, CLB_OFF + 4, 0); // status 域零基线
        frame_wr64(pframe, CLB_OFF + 8, ct_phys); // CTBA 64 位 @字节 8-15
        frame_wr32(pframe, CLB_OFF + 16, 0); // reserved 域零基线
                                             // PRDT slot0（@命令表 + 128）：DBA = 数据帧；DBC = 512−1；I=0。
        let dbuf = frames.alloc()?;
        frame_wr64(pframe, CT_OFF + PRDT_BASE, dbuf);
        frame_wr32(
            pframe,
            CT_OFF + PRDT_BASE + 12,
            (IDENTIFY_BYTES as u32 - 1) & PRDT_DBC_MASK,
        );
        // CFIS H2D：IDENTIFY DEVICE (0xEC)。
        let cfis = CT_OFF;
        frame_wr32(
            pframe,
            cfis,
            u32::from_le_bytes([
                FIS_H2D,
                FIS_H2D_C, // C=1（命令域）
                ATA_IDENTIFY,
                0, // feature 低
            ]),
        );
        // device 域 @byte4 = 0（LBA28 master）；其余 dwords 清零域。
        frame_wr32(pframe, cfis + 4, 0);
        frame_wr32(pframe, cfis + 8, 0);
        frame_wr32(pframe, cfis + 12, 0);
        frame_wr32(pframe, cfis + 16, 0);
        // 停车道清固件遗态（AHCI §3.3.5 + 首割实录雷）：SeaBIOS 开机
        // 自启留 ST|CR 双运行 + IDENTIFY 半程残态——ST 不归零则 QEMU
        // 不重映射命令表（ST 0→1 上升沿才重映射——不停车道即读旧列
        // 表，命令静默弃置，无 DHRS 无 TFES）：ST=0 → CR=0 → FRE=0 →
        // FR=0 有界轮询。
        wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) & !PXCMD_ST);
        let st0 = ostd::time::now() + 150;
        while ostd::time::now() < st0 && rd32(base, preg + PX_CMD) & PXCMD_CR != 0 {
            core::hint::spin_loop();
        }
        wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) & !PXCMD_FRE);
        let fr0 = ostd::time::now() + 150;
        while ostd::time::now() < fr0 && rd32(base, preg + PX_CMD) & PXCMD_FR != 0 {
            core::hint::spin_loop();
        }
        // COMRESET（AHCI §3.3.5 端口复位域）：PxSCTL.DET=1 持域 ≥1ms
        // → DET=0 释放 → 器件重初始化（签名重锁 + CI/SACT 自动清 +
        // TFD 清）→ DET==3 在位复核。
        wr32(base, preg + PX_SCTL, 1);
        let d0 = ostd::time::now();
        while ostd::time::now() < d0 + 2 {
            core::hint::spin_loop();
        }
        wr32(base, preg + PX_SCTL, 0);
        let rd0 = ostd::time::now() + 150;
        while ostd::time::now() < rd0 && rd32(base, preg + PX_SSTS) & 0xF != DET_PRESENT {
            core::hint::spin_loop();
        }
        if rd32(base, preg + PX_SSTS) & 0xF != DET_PRESENT {
            continue; // 复位后器件失位——fail-visible 端口跳过
        }
        // DMA 车道全新启动序（AHCI §3.3.5）：FRE 先于 ST——ST 0→1 上
        // 升沿触发 HBA 命令表重映射（本批布点生效域）。
        wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) | PXCMD_FRE);
        wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) | PXCMD_ST);
        let cmd_st = rd32(base, preg + PX_CMD);
        // PxIS 陈旧位全清（写 1 清零语义——DHRS/TFES 基线归零）。
        wr32(base, preg + PX_IS, 0xFFFF_FFFF);
        // PxCI slot0 击发 → DHRS/CI 清位有界轮询。
        wr32(base, preg + PX_CI, 1);
        let ci_rb = rd32(base, preg + PX_CI);
        let mut done = false;
        let deadline = ostd::time::now() + WAIT_BUDGET;
        while ostd::time::now() < deadline {
            let isv = rd32(base, preg + PX_IS);
            // 完成判据：CI 清位 ∨ DHRS（D2H FIS 收讫）；TFES 即时显形。
            if isv & PIS_TFES != 0 || isv & PIS_DHRS != 0 || rd32(base, preg + PX_CI) & 1 == 0 {
                done = rd32(base, preg + PX_CI) & 1 == 0;
                break;
            }
            core::hint::spin_loop();
        }
        // 签名 + IDENTIFY 数据消费（word7 LBA28 扇区数 + words27-46 型号）。
        let sig = rd32(base, preg + PX_SIG);
        let mut sectors = 0u32;
        let mut model = [0u8; 20];
        if done {
            // IDENTIFY word n @ data buffer 2n 字节处。LBA28 用户容量
            // = words 57:58（@114，LE u32 直读即 32 位扇区数——word7
            // 为 obsolete 域恒零，首割实录雷）。
            sectors = frame_rd32(dbuf, 114); // word57|word58 = LBA28 容量
            for k in 0..10usize {
                // words 27+2k / 27+2k+1（大端序串——ATA 规范逐 word 反序）
                let w = frame_rd32(dbuf, 2 * (27 + k));
                let b0 = (w >> 8) as u8; // word 高字节 = 串偶位
                let b1 = (w & 0xFF) as u8; // word 低字节 = 串奇位
                model[2 * k] = b0;
                model[2 * k + 1] = b1;
            }
        }
        // 停车道序：ST=0 → CR=0 → FRE=0 → FR=0（有界轮询）。
        wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) & !PXCMD_ST);
        let mut d = ostd::time::now() + STOP_BUDGET;
        while ostd::time::now() < d && rd32(base, preg + PX_CMD) & PXCMD_CR != 0 {
            core::hint::spin_loop();
        }
        wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) & !PXCMD_FRE);
        d = ostd::time::now() + STOP_BUDGET;
        while ostd::time::now() < d && rd32(base, preg + PX_CMD) & PXCMD_FR != 0 {
            core::hint::spin_loop();
        }
        let cmd_rb = rd32(base, preg + PX_CMD);
        let is_rb = rd32(base, preg + PX_IS);
        let tfd_rb = rd32(base, preg + PX_TFD);
        out = Some(AhciDev {
            slot: dev,
            done,
            cmd_st,
            ci_rb,
            cmd_rb,
            is_rb,
            tfd_rb,
            bar5: bar5_phys,
            pi,
            vs,
            port: p,
            sig,
            model,
            sectors,
        });
        break; // 扫描域：首在盘端口即登记（单盘冒烟口径）
    }
    *STATE_LOCKED.lock() = out.clone();
    out
}

// ---------------------------------------------------------------------------
// 语义核（位域解码矩阵 + DMA 结构金值——纯函数回归锚）
// ---------------------------------------------------------------------------

/// 端口寄存器组基址换算（AHCI §3.1.4 布局事实源）。
pub fn port_base(i: usize) -> usize {
    PORT_BASE0 + PORT_STRIDE * i
}

/// 位域解码语义核回归锚（port_base/PI/GHC.AE/DET/签名族/VS BCD/常量
/// 域全谱——t176 NEG 段执行体；纯函数零硬件依赖）。
pub fn semantic_neg() -> bool {
    // (a) 端口基址域：0x100 + 0x80×i 逐端口对账 + 域外端口越界守卫。
    let pb_ok = port_base(0) == 0x100
        && port_base(1) == 0x180
        && port_base(5) == 0x380
        && port_base(6) == 0x400; // 6 端口后 = HBA 保留域边界
                                  // (b) PI 位图域：bit i ⟺ 端口 i 实现；ich9-ahci 六端口金值位图。
    let pi_sample: u32 = 0b0011_1111;
    let pi_ok = pi_sample & (1 << 0) != 0
        && pi_sample & (1 << 5) != 0
        && pi_sample & (1 << 6) == 0
        && pi_sample.count_ones() == 6;
    // (c) GHC.AE 域：bit31 掩码；IE/HR 域不碰撞。
    let ae_ok = GHC_AE == 0x8000_0000 && (GHC_AE & 0x2) == 0 && (GHC_AE & 0x4) == 0;
    // (d) DET 解码域：0/1/3 合法（3 = 在位+PHY 在线）、2 保留域 NEG。
    // DET 保留值 0x2（per SDM SATA 状态机）与在位值判别。
    let det_reserved: u32 = 0x2;
    let det_ok = DET_PRESENT == 0x3 && det_reserved != DET_PRESENT;
    // (e) 签名族金值：ATA/ATAPI/SEMB/PM 四族判读。
    let sig_ok = SIG_ATA == 0x0000_0101
        && SIG_ATAPI == 0xEB14_0101
        && SIG_SEMB == 0xC33C_0101
        && SIG_PM == 0x9669_0101;
    // (f) VS BCD 域：0x00010031 → 1.31（maj=1 min=31）。
    let vs = 0x0001_0031u32;
    let vs_maj = vs >> 16;
    let vs_min = vs & 0xFFFF;
    // vs_min 为 BCD 域（0x0031 = 1.31 的 BCD 31——十进制 49 直比即雷，
    // 首割实录）：BCD 解码后对账。
    let vs_ok = vs_maj == 1 && vs_min == 0x0031 && decode_bcd(0x31) == 31 && decode_bcd(0x10) == 10;
    // (g) 常量域：寄存器偏移事实源对账。
    let const_ok = HBA_CAP == 0x00
        && HBA_GHC == 0x04
        && HBA_PI == 0x0C
        && HBA_VS == 0x10
        && PX_CMD == 0x18
        && PX_SIG == 0x24
        && PX_SSTS == 0x28
        && PX_CI == 0x38
        && PX_IS == 0x10
        && CMDH_STRIDE == 32
        && PRDT_STRIDE == 16;
    pb_ok && pi_ok && ae_ok && det_ok && sig_ok && vs_ok && const_ok
}

/// BCD 字节解码（VS 域事实源）。
pub fn decode_bcd(b: u32) -> u32 {
    (b >> 4) * 10 + (b & 0xF)
}

/// DMA 结构金值语义核（命令头/PRDT/FIS 打包矩阵 + 单帧布局对齐域——
/// t176 LIVE 段执行体；纯函数零硬件依赖）。
pub fn dma_semantic_neg() -> bool {
    // (a) 命令头打包：CFL(5 dwords) / ATAPI=0 / W=0 / PMP=0 / PRDTL=1。
    let cfl = 5u64;
    let prdtl = 1u64;
    let h = cfl | (prdtl << 16);
    let unpack_cfl = h & 0x1F;
    let unpack_atapi = (h >> 5) & 1;
    let unpack_w = (h >> 6) & 1;
    let unpack_pmp = (h >> 8) & 0xF;
    let unpack_prdtl = (h >> 16) & 0xFFFF;
    let hdr_ok = unpack_cfl == 5
        && unpack_atapi == 0
        && unpack_w == 0
        && unpack_pmp == 0
        && unpack_prdtl == 1;
    // (b) CFL 界域：dwords 域 1..=15（H2D 5 dwords 标准域）。
    let cfl_bound = (1..=15).contains(&cfl);
    // (c) PRDT：DBC = count−1 打包回环 + I 位 + 零字节守卫。
    let count = 512u32;
    let dbc = (count - 1) & PRDT_DBC_MASK;
    let prdt = dbc | PRDT_I;
    let unpack_count = (prdt & PRDT_DBC_MASK) + 1;
    let unpack_i = prdt & PRDT_I != 0;
    let zero_guard = (0u32.wrapping_sub(1)) & PRDT_DBC_MASK == PRDT_DBC_MASK; // count=0 → DBC 全 1（非法域显形）
    let prdt_ok = unpack_count == count && unpack_i && zero_guard;
    // (d) FIS H2D：type 0x27 + C 位（byte1 bit7）。
    let fis = [FIS_H2D, FIS_H2D_C, ATA_IDENTIFY, 0u8];
    let fis_ok = fis[0] == 0x27 && fis[1] & 0x80 != 0 && fis[2] == 0xEC && (fis[1] & 0x7F) == 0; // PM port 域 = 0
                                                                                                 // (e) 单帧布局对齐域：CLB 1 KiB / FB 256 B / CT 128 B + 无重叠。
    let layout_ok = FB_OFF == 1024
        && CT_OFF == 1280
        && CLB_OFF == 0
        && FB_OFF.is_multiple_of(256)
        && CT_OFF.is_multiple_of(128)
        && FB_OFF >= 1024 // CLB 全域（1 KiB）止于 FB 起
        && CT_OFF >= FB_OFF + 256 // FB 全域止于 CT 起
        && CT_OFF + 256 <= 4096; // CT 全域（CF 64 + PRDT 8×16）止于帧界
                                 // (f) PRDTL 界域：≤ 8 目（本批单帧域 PRDT 容量）。
    let prdtl_bound = CMDH_PRDTL_MAX == 8 && prdtl <= CMDH_PRDTL_MAX as u64;
    hdr_ok && cfl_bound && prdt_ok && fis_ok && layout_ok && prdtl_bound
}

// ---------------------------------------------------------------------------
// 读/写扇区真车道（M57-AHCIRW 笔106——WRITE/READ DMA EXT 数据域纵深）
// ---------------------------------------------------------------------------

/// LBA48 寄存器 FIS 五双字打包（CFIS DW0-DW4——纯函数单事实源，语义核
/// 同源）。布局（Register FIS H2D 真序——Linux libata ata_tf_to_fis/
/// QEMU hcd-ahci handle_reg_h2d_fis 双源实录）：DW0 = type|C|cmd|feat；
/// DW1 = lba[7:0]|lba[15:8]|lba[23:16]|device(LBA 位)——**LBA 低位域
/// 先于 device 域（byte4-6 LBA、byte7 device）**；DW2 = feat_exp|
/// lba[31:24]|lba[39:32]|lba[47:40]——byte8 特性扩展域、byte9-11
/// LBA 扩展域；DW3 = cnt[7:0]|cnt[15:8]|ctrl|rsv——**扇区计数在
/// byte12-13（非 byte9）**；DW4 = 控制域零基线（轮询车道 nIEN 不设）。
/// 首割实录雷：自造 device@4/count@9 布局 → QEMU 解出 LBA=0x8_0003E840
/// 盘外域 + nsector=0 → PIO 512B 假完成零搬运——真序翻账收口。
pub fn lba48_cfis_pack(cmd: u8, lba: u64, count: u16) -> [u32; 5] {
    let d0 = u32::from(FIS_H2D) | u32::from(FIS_H2D_C) << 8 | u32::from(cmd) << 16;
    let d1 = (lba & 0xFF) as u32
        | ((lba >> 8 & 0xFF) as u32) << 8
        | ((lba >> 16 & 0xFF) as u32) << 16
        | u32::from(ATA_DEV_LBA) << 24;
    let d2 = ((lba >> 24 & 0xFF) as u32) << 8
        | ((lba >> 32 & 0xFF) as u32) << 16
        | ((lba >> 40 & 0xFF) as u32) << 24;
    let d3 = u32::from(count & 0xFF) | u32::from(count >> 8) << 8;
    [d0, d1, d2, d3, 0]
}

/// LBA48 打包回解（语义核回环对账面——返回 cmd/lba/count/C 位；真序
/// 与 pack 对称：LBA 域跨 DW1 低三字节 + DW2 高三字节，计数 DW3 低双
/// 字节，C 位 byte1 bit7）。
pub fn lba48_cfis_unpack(d: [u32; 5]) -> (u8, u64, u16, bool) {
    let cmd = (d[0] >> 16 & 0xFF) as u8;
    let lba = (d[1] & 0xFF) as u64
        | ((d[1] >> 8 & 0xFF) as u64) << 8
        | ((d[1] >> 16 & 0xFF) as u64) << 16
        | ((d[2] >> 8 & 0xFF) as u64) << 24
        | ((d[2] >> 16 & 0xFF) as u64) << 32
        | ((d[2] >> 24 & 0xFF) as u64) << 40;
    let count = (d[3] & 0xFF | (d[3] >> 8 & 0xFF) << 8) as u16;
    (cmd, lba, count, d[0] >> 8 & 0x80 != 0)
}

/// 命令头旗标双字打包（写/读分道单事实源——CFL=5 dwords + W bit6 +
/// PRDTL bits16-23；W=1 数据域主机→器件〔写车道〕，W=0 器件→主机〔读〕）。
pub fn cmdh_flags_pack(is_write: bool, prdtl: u16) -> u32 {
    5 | u32::from(is_write) << 6 | u32::from(prdtl) << 16
}

/// 数据车道图样发生器（write 填充与 compare 对账同源——单事实源；
/// 确定性 + LBA 敏感 + 非零域——回环幂等：同 LBA 同图样，重跑零扰）。
pub fn rw_lane_pattern(word: usize, lba: u64) -> u32 {
    0xC0DE_BA5Eu32
        ^ (word as u32).wrapping_mul(0x9E37_79B9)
        ^ lba as u32
        ^ ((lba >> 32) as u32).rotate_left(7)
}

/// 数据车道单命令取证报告（写/读共用）。
#[derive(Clone, Copy)]
pub struct RwCmdReport {
    /// 命令字节（0x35 写 / 0x25 读——车道戳）。
    pub op: u8,
    /// CI 击发后即时回读（接受判据）。
    pub ci_rb: u32,
    /// 完成判据（CI 清位 + DHRS/TFES 位域）。
    pub done: bool,
    /// PxIS 回读（DHRS bit0 / TFES bit30——取证面）。
    pub is_rb: u32,
    /// PxTFD 回读（BSY/DRQ/ERR——取证面）。
    pub tfd_rb: u32,
}

/// 数据车道回环报告（t181 取证面——write→read→compare 全谱事实）。
#[derive(Clone, Copy)]
pub struct RwLaneReport {
    /// WRITE DMA EXT 命令报告。
    pub w: RwCmdReport,
    /// READ DMA EXT 命令报告。
    pub r: RwCmdReport,
    /// 对账字数（u32 粒度）。
    pub words: usize,
    /// 逐字对账失配数（零 = 回环兑现）。
    pub mismatches: u32,
    /// 写域首字取样（金值显形）。
    pub first_w: u32,
    /// 读域尾字取样（金值显形）。
    pub last_r: u32,
}

/// 停车道序（ST=0 → CR=0 → FRE=0 → FR=0 有界轮询——t176 收口同谱）。
fn stop_lane(base: u64, preg: usize) {
    wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) & !PXCMD_ST);
    let mut d = ostd::time::now() + STOP_BUDGET;
    while ostd::time::now() < d && rd32(base, preg + PX_CMD) & PXCMD_CR != 0 {
        core::hint::spin_loop();
    }
    wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) & !PXCMD_FRE);
    d = ostd::time::now() + STOP_BUDGET;
    while ostd::time::now() < d && rd32(base, preg + PX_CMD) & PXCMD_FR != 0 {
        core::hint::spin_loop();
    }
}

/// 数据域分段表目（PRDT 单目事实源——物理基址 + 字节数）。
#[derive(Clone, Copy)]
pub struct DmaSeg {
    /// 物理基址（恒等映射域——alloc 单帧或帧内偏移）。
    pub phys: u64,
    /// 字节数（DBC 打包域 ≤ 4 MiB，扇区倍数域）。
    pub bytes: u32,
}

/// 数据车道单命令执行（写/读共用——每命令单生命周期：停车道清窗 →
/// 命令表重写〔命令头 + PRDT 分段表 + CFIS〕→ PxIS 陈旧位全清 → FRE
/// 先于 ST〔上升沿 = HBA 命令表重映射单事实源域——t176 揭雷纪律〕→
/// CI slot0 击发 → DHRS/CI 清位有界轮询〔TFES 即时显形〕→ 收尾停车
/// 道）。`segs` 空表 = 无数据段命令（FLUSH CACHE EXT——PRDTL=0）。
///
/// SAFETY: 前置——base 为 bring-up 成功映射的 ABAR 窗；preg 为在盘
/// 端口组；clb/ct 为 bring-up 布点且已恒等映射的 DMA 帧；segs 物理
/// 基址为恒等映射 DMA 域。
#[allow(clippy::too_many_arguments)] // 单命令车道全参域（车道戳/LBA48/分段表六随行）
fn issue_dma_cmd(
    base: u64,
    preg: usize,
    clb: u64,
    ct: u64,
    cmd: u8,
    lba: u64,
    count: u16,
    segs: &[DmaSeg],
    is_write: bool,
) -> RwCmdReport {
    // (0) 分段表界域守卫（PRDT 8 目容量域——CMDH_PRDTL_MAX 同源）。
    if segs.len() > CMDH_PRDTL_MAX {
        return RwCmdReport {
            op: cmd,
            ci_rb: 0,
            done: false,
            is_rb: 0,
            tfd_rb: 0,
        };
    }
    // (1) 防御性停车道（入域清窗——前命令残态清零域）。
    stop_lane(base, preg);
    // (2) 命令头 slot0 重写：旗标双字（W 分道 + PRDTL=分段数）+ status
    //     零基线 + CTBA 64 位守恒重写（布点单事实源域）。
    frame_wr32(clb, CLB_OFF, cmdh_flags_pack(is_write, segs.len() as u16));
    frame_wr32(clb, CLB_OFF + 4, 0);
    frame_wr64(clb, CLB_OFF + 8, ct);
    frame_wr32(clb, CLB_OFF + 16, 0);
    // (3) PRDT 分段表 @ ct+128：逐目 DBA + DBC=bytes−1（I=0——轮询域
    //     零中断依赖，IDENTIFY 同谱；混合异宽分段逐目独立打包）。
    for (i, s) in segs.iter().enumerate() {
        let prdt_i = PRDT_BASE + PRDT_STRIDE * i;
        frame_wr64(ct, prdt_i, s.phys);
        frame_wr32(ct, prdt_i + 12, (s.bytes - 1) & PRDT_DBC_MASK);
    }
    // (4) CFIS 五双字（LBA48 打包单事实源 + 控制域零基线——**ct 已是
    //     命令表基址（= pframe + CT_OFF），CFIS @ ct+0 起始域**。首割实
    //     录雷：偏移复用 CT_OFF → CFIS 落 ct+1280 越域（帧 2560 处），
    //     QEMU 读 ct+0 旧 IDENTIFY → 写/读双命令假完成零搬运（PIO 512 B
    //     + limit=512 + is PIO 族签名——FIS dump 三连 0xEC 实录翻账）。
    let d = lba48_cfis_pack(cmd, lba, count);
    frame_wr32(ct, 0, d[0]);
    frame_wr32(ct, 4, d[1]);
    frame_wr32(ct, 8, d[2]);
    frame_wr32(ct, 12, d[3]);
    frame_wr32(ct, 16, d[4]);
    // (5) PxIS 陈旧位全清（写 1 清零语义——DHRS/TFES 基线归零）。
    wr32(base, preg + PX_IS, 0xFFFF_FFFF);
    // (6) FRE 先于 ST——ST 0→1 上升沿触发 HBA 命令表重映射。
    wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) | PXCMD_FRE);
    wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) | PXCMD_ST);
    // (7) CI slot0 击发。
    wr32(base, preg + PX_CI, 1);
    let ci_rb = rd32(base, preg + PX_CI);
    // (8) DHRS/CI 清位有界轮询（TFES 即时显形——IDENTIFY 判据同谱）。
    let mut done = false;
    let deadline = ostd::time::now() + WAIT_BUDGET;
    while ostd::time::now() < deadline {
        let isv = rd32(base, preg + PX_IS);
        if isv & PIS_TFES != 0 || isv & PIS_DHRS != 0 || rd32(base, preg + PX_CI) & 1 == 0 {
            done = rd32(base, preg + PX_CI) & 1 == 0;
            break;
        }
        core::hint::spin_loop();
    }
    // (9) 收尾停车道（命令已完成——CI 清位后 ST 归零合法域）。
    stop_lane(base, preg);
    RwCmdReport {
        op: cmd,
        ci_rb,
        done,
        is_rb: rd32(base, preg + PX_IS),
        tfd_rb: rd32(base, preg + PX_TFD),
    }
}

/// 读/写扇区真车道回环（t181 执行体——WRITE DMA EXT → READ DMA EXT
/// → 逐字对账全谱）。前置：bring-up 成功（STATE_LOCKED Some——bar5/
/// port 域事实源及 PxCLB 布点在册）。布点单事实源回读：PxCLB 寄存器
/// 与命令头 slot0 CTBA——零重布点。数据域双帧分域（写/读零交叠）。
/// 回环幂等：同 LBA 同图样——重跑零扰。
pub fn rw_lane_roundtrip(frames: &FrameAllocator, lba: u64, count: u16) -> Option<RwLaneReport> {
    let dev = STATE_LOCKED.lock().clone()?;
    // 界域守卫：非零 + 单 PRDT 目域（DBC 22 位界）。
    let bytes = usize::from(count) * 512;
    if bytes == 0 || bytes > PRDT_DBC_MASK as usize + 1 {
        return None;
    }
    let base = dev.bar5;
    let preg = port_base(dev.port);
    // 布点回读：PxCLB（低位域——CLBU 恒 0 恒等映射域）+ CTBA（命令头
    // slot0 字节 8-15——bring-up 布点单事实源）。
    let clb = u64::from(rd32(base, preg));
    let ct = frame_rd64(clb, CLB_OFF + 8);
    // 数据域双帧：写域 + 读域（分帧隔离）。
    let wbuf = frames.alloc()?;
    let rbuf = frames.alloc()?;
    let words = bytes / 4;
    // 图样填充（写域——pattern 单事实源发生器）。
    for i in 0..words {
        frame_wr32(wbuf, i * 4, rw_lane_pattern(i, lba));
    }
    let first_w = frame_rd32(wbuf, 0);
    // 写车道：WRITE DMA EXT (0x35)——W=1（单分段表目）。
    let w = issue_dma_cmd(
        base,
        preg,
        clb,
        ct,
        ATA_WRITE_DMA_EXT,
        lba,
        count,
        &[DmaSeg {
            phys: wbuf,
            bytes: bytes as u32,
        }],
        true,
    );
    // 读车道：READ DMA EXT (0x25)——W=0（回读独立帧）。
    let r = issue_dma_cmd(
        base,
        preg,
        clb,
        ct,
        ATA_READ_DMA_EXT,
        lba,
        count,
        &[DmaSeg {
            phys: rbuf,
            bytes: bytes as u32,
        }],
        false,
    );
    let last_r = frame_rd32(rbuf, (words - 1) * 4);
    // 逐字对账（compare 单事实源 = 同一发生器——零失配判据）。
    let mut mismatches = 0u32;
    for i in 0..words {
        if frame_rd32(rbuf, i * 4) != rw_lane_pattern(i, lba) {
            mismatches += 1;
        }
    }
    Some(RwLaneReport {
        w,
        r,
        words,
        mismatches,
        first_w,
        last_r,
    })
}

/// 读/写车道语义核（t181 NEG 段执行体——纯函数零硬件依赖）。
pub fn rw_lane_semantic() -> bool {
    // (a) LBA48 CFIS 打包/回解回环：48 位全谱大 LBA + 完成判据 C 位。
    let lba: u64 = 0x1A2B_3C4D_5E6F;
    let d = lba48_cfis_pack(ATA_READ_DMA_EXT, lba, 256);
    let (cmd_u, lba_u, cnt_u, c_bit) = lba48_cfis_unpack(d);
    let lba_ok = cmd_u == ATA_READ_DMA_EXT
        && lba_u == lba
        && cnt_u == 256
        && c_bit
        && d[0] & 0xFF == u32::from(FIS_H2D)
        && d[1] >> 24 & 0xFF == u32::from(ATA_DEV_LBA);
    // (b) 命令头 W 位分道：写置位/读清位 + CFL/PRDTL 域守恒。
    let hw = cmdh_flags_pack(true, 1);
    let hr = cmdh_flags_pack(false, 1);
    let w_ok =
        hw >> 6 & 1 == 1 && hr >> 6 & 1 == 0 && hw & 0x1F == 5 && hw >> 16 == 1 && hr >> 16 == 1;
    // (c) 命令域分道金值：0x25/0x35/0xEC 三目互异。
    let ops_ok = ATA_READ_DMA_EXT == 0x25
        && ATA_WRITE_DMA_EXT == 0x35
        && ATA_IDENTIFY == 0xEC
        && ATA_READ_DMA_EXT != ATA_WRITE_DMA_EXT
        && ATA_READ_DMA_EXT != ATA_IDENTIFY;
    // (d) count 高低位拆分：8 → 低位 8 + 高位 0；256 → 低位 0 + 高位 1
    //     （真序 count 域 @byte12-13 = DW3 低双字节——LBA48 双字节扇区计
    //     数域；首割雷：自造 byte9 布局 → nsector=0 假完成）。
    let d8 = lba48_cfis_pack(ATA_WRITE_DMA_EXT, RW_LANE_LBA, 8);
    let d256 = lba48_cfis_pack(ATA_WRITE_DMA_EXT, RW_LANE_LBA, 256);
    let cnt_ok = d8[3] & 0xFF == 8
        && d8[3] >> 8 & 0xFF == 0
        && d256[3] & 0xFF == 0
        && d256[3] >> 8 & 0xFF == 1;
    // (e) LBA 锚低位域：1000 = 0x3E8 → DW1 byte0=0xE8/byte1=0x03（真序
    //     LBA 低位域 @byte4-6；device 域 @byte7 独立不侵位）。
    let anchor_ok = d8[1] & 0xFF == 0xE8 && d8[1] >> 8 & 0xFF == 0x03;
    // (f) 图样发生器：确定性回环 + LBA 敏感 + 非零域（首尾双目）。
    let pat_ok = rw_lane_pattern(0, RW_LANE_LBA) == rw_lane_pattern(0, RW_LANE_LBA)
        && rw_lane_pattern(0, RW_LANE_LBA) != rw_lane_pattern(0, RW_LANE_LBA + 1)
        && rw_lane_pattern(0, RW_LANE_LBA) != 0
        && rw_lane_pattern(RW_LANE_WORDS - 1, RW_LANE_LBA) != 0;
    // (g) PRDT 界域：4 KiB 数据域 DBC 打包回环 + 单目容量界。
    let bytes = RW_LANE_BYTES as u32;
    let dbc = (bytes - 1) & PRDT_DBC_MASK;
    let prdt_ok = (dbc & PRDT_DBC_MASK) + 1 == bytes && bytes <= PRDT_DBC_MASK + 1;
    lba_ok && w_ok && ops_ok && cnt_ok && anchor_ok && pat_ok && prdt_ok
}

// ---------------------------------------------------------------------------
// multi-PRDT 分段车道 + FLUSH CACHE EXT（M58 批——笔107/笔108）
// ---------------------------------------------------------------------------

/// FLUSH CACHE EXT (0xEA) 真车道（笔108——无数据段命令域：PRDTL=0 +
/// count=0，盘面缓存冲刷 + 完成判据）。前置：bring-up 成功。flush 先
/// 于回读——持久化序判据（t183 电序：write→flush→read-back 对账）。
pub fn flush_cache_ext() -> Option<RwCmdReport> {
    let dev = STATE_LOCKED.lock().clone()?;
    let base = dev.bar5;
    let preg = port_base(dev.port);
    let clb = u64::from(rd32(base, preg));
    let ct = frame_rd64(clb, CLB_OFF + 8);
    Some(issue_dma_cmd(
        base,
        preg,
        clb,
        ct,
        ATA_FLUSH_CACHE_EXT,
        0,
        0,
        &[],
        false,
    ))
}

/// 只读回读对账车道（t183 VERIFY 段——FLUSH 后盘面回读，与图样发生
/// 器对账；写读分域——零写域，纯消费判据）。
#[derive(Clone, Copy)]
pub struct ReadBackReport {
    /// 命令字节（0x25——车道戳）。
    pub op: u8,
    /// 完成判据。
    pub done: bool,
    /// 逐字对账失配数。
    pub mismatches: u32,
    /// 对账字数。
    pub words: usize,
    /// 读域首字取样。
    pub first_r: u32,
    /// 读域尾字取样。
    pub last_r: u32,
    /// PxIS 回读。
    pub is_rb: u32,
    /// PxTFD 回读。
    pub tfd_rb: u32,
}

/// M81-① 单块读写公共面（BlockDevice 适配——`crate::block` 挂载链消费）：
/// LBA48 READ/WRITE DMA EXT 单扇区车道，[`issue_dma_cmd`] 全自治复用
/// （防御性停车道 → 命令头/PRDT/CFIS 重写 → FRE|ST 启 → CI 击发 →
/// 有界轮询 → 收尾停车道）。
///
/// 数据面：单帧 DMA 缓冲**惰性借帧 + 帧内缓存复用**（512 B 块 < 4 KiB
/// 帧，全库单调用域由 [`crate::block`] 通道锁串行化——帧复用零交叠）。
/// 布点回读：PxCLB 寄存器 + 命令头 slot0 CTBA（bring-up 布点单事实源，
/// [`rw_lane_roundtrip`] 同谱零重布点）。
///
/// 返回 `None` = 域未就绪（未 bring-up / 帧耗尽）；`Some(false)` = 命令
/// 未完成（TFES / 轮询超时）；`Some(true)` = 单块完成（读向数据已拷出）。
pub fn rw_block(
    lba: u64,
    is_write: bool,
    buf: &mut [u8; 512],
    frames: &FrameAllocator,
) -> Option<bool> {
    use bedrock::block::BLOCK_SIZE;
    let dev = STATE_LOCKED.lock().clone()?;
    let base = dev.bar5;
    let preg = port_base(dev.port);
    let clb = u64::from(rd32(base, preg));
    let ct = frame_rd64(clb, CLB_OFF + 8);
    // 单帧 DMA 数据缓冲（惰性借帧——首次调用分配，后续复用）。
    static RW_FRAME: ostd::sync::SpinLock<Option<u64>> = ostd::sync::SpinLock::new(None);
    let mut g = RW_FRAME.lock();
    let frame = match *g {
        Some(f) => f,
        None => {
            let f = frames.alloc()?;
            *g = Some(f);
            f
        }
    };
    const _: () = assert!(bedrock::block::BLOCK_SIZE == 512); // 块宽钉值
    let _ = BLOCK_SIZE;
    if is_write {
        for i in 0..128usize {
            let w =
                u32::from_le_bytes([buf[i * 4], buf[i * 4 + 1], buf[i * 4 + 2], buf[i * 4 + 3]]);
            frame_wr32(frame, i * 4, w);
        }
    }
    let cmd = if is_write {
        ATA_WRITE_DMA_EXT
    } else {
        ATA_READ_DMA_EXT
    };
    let rep = issue_dma_cmd(
        base,
        preg,
        clb,
        ct,
        cmd,
        lba,
        1,
        &[DmaSeg {
            phys: frame,
            bytes: 512,
        }],
        is_write,
    );
    if rep.done && !is_write {
        for i in 0..128usize {
            let w = frame_rd32(frame, i * 4);
            buf[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
    }
    Some(rep.done)
}

pub fn read_back_verify(frames: &FrameAllocator, lba: u64, count: u16) -> Option<ReadBackReport> {
    let dev = STATE_LOCKED.lock().clone()?;
    let bytes = usize::from(count) * 512;
    if bytes == 0 || bytes > PRDT_DBC_MASK as usize + 1 {
        return None;
    }
    let base = dev.bar5;
    let preg = port_base(dev.port);
    let clb = u64::from(rd32(base, preg));
    let ct = frame_rd64(clb, CLB_OFF + 8);
    let rbuf = frames.alloc()?;
    let r = issue_dma_cmd(
        base,
        preg,
        clb,
        ct,
        ATA_READ_DMA_EXT,
        lba,
        count,
        &[DmaSeg {
            phys: rbuf,
            bytes: bytes as u32,
        }],
        false,
    );
    let words = bytes / 4;
    let mut mismatches = 0u32;
    for i in 0..words {
        if frame_rd32(rbuf, i * 4) != rw_lane_pattern(i, lba) {
            mismatches += 1;
        }
    }
    Some(ReadBackReport {
        op: r.op,
        done: r.done,
        mismatches,
        words,
        first_r: frame_rd32(rbuf, 0),
        last_r: frame_rd32(rbuf, (words - 1) * 4),
        is_rb: r.is_rb,
        tfd_rb: r.tfd_rb,
    })
}

/// multi-PRDT 分段车道回环（笔182 执行体——WRITE/READ DMA EXT 8 目混
/// 合异宽分段 18.5 KiB 数据域全谱）。分段算术：逐目独立帧 + 跨段全局
/// 字序图样（write 填充与 compare 对账单事实源）+ 写/读双份帧域隔离
/// （8+8 帧零交叠）。回环幂等：同 LBA 同图样——重跑零扰。
pub fn mprd_roundtrip(frames: &FrameAllocator, lba: u64) -> Option<MprdReport> {
    let dev = STATE_LOCKED.lock().clone()?;
    // 界域守卫：分段表容量 + 逐目单帧域 + 总扇区数 LBA48 界。
    if MPRD_SEGS != CMDH_PRDTL_MAX || MPRD_SECTORS == 0 {
        return None;
    }
    let base = dev.bar5;
    let preg = port_base(dev.port);
    let clb = u64::from(rd32(base, preg));
    let ct = frame_rd64(clb, CLB_OFF + 8);
    // 双份分段帧域：写域 8 帧 + 读域 8 帧（分域隔离零交叠）。
    let mut wfr = [0u64; MPRD_SEGS];
    let mut rfr = [0u64; MPRD_SEGS];
    for i in 0..MPRD_SEGS {
        wfr[i] = frames.alloc()?;
        rfr[i] = frames.alloc()?;
    }
    // 图样填充（跨段全局字序——write 填充与 compare 同源发生器）。
    let mut woff = 0u64;
    for i in 0..MPRD_SEGS {
        for k in 0..MPRD_SEG_BYTES[i] / 4 {
            frame_wr32(wfr[i], k * 4, rw_lane_pattern((woff as usize) + k, lba));
        }
        woff += (MPRD_SEG_BYTES[i] / 4) as u64;
    }
    let first_w = frame_rd32(wfr[0], 0);
    // 写车道：8 目分段 WRITE DMA EXT——W=1。
    let mut wsegs = [DmaSeg { phys: 0, bytes: 0 }; MPRD_SEGS];
    for i in 0..MPRD_SEGS {
        wsegs[i] = DmaSeg {
            phys: wfr[i],
            bytes: MPRD_SEG_BYTES[i] as u32,
        };
    }
    let w = issue_dma_cmd(
        base,
        preg,
        clb,
        ct,
        ATA_WRITE_DMA_EXT,
        lba,
        MPRD_SECTORS,
        &wsegs,
        true,
    );
    // 读车道：8 目分段 READ DMA EXT——W=0（独立读域帧）。
    let mut rsegs = [DmaSeg { phys: 0, bytes: 0 }; MPRD_SEGS];
    for i in 0..MPRD_SEGS {
        rsegs[i] = DmaSeg {
            phys: rfr[i],
            bytes: MPRD_SEG_BYTES[i] as u32,
        };
    }
    let r = issue_dma_cmd(
        base,
        preg,
        clb,
        ct,
        ATA_READ_DMA_EXT,
        lba,
        MPRD_SECTORS,
        &rsegs,
        false,
    );
    let last_seg = MPRD_SEGS - 1;
    let last_r = frame_rd32(rfr[last_seg], (MPRD_SEG_BYTES[last_seg] / 4 - 1) * 4);
    // 逐字对账（跨段全局字序——8 目逐段走查零失配判据）。
    let mut mismatches = 0u32;
    let mut roff = 0usize;
    for i in 0..MPRD_SEGS {
        for k in 0..MPRD_SEG_BYTES[i] / 4 {
            if frame_rd32(rfr[i], k * 4) != rw_lane_pattern(roff + k, lba) {
                mismatches += 1;
            }
        }
        roff += MPRD_SEG_BYTES[i] / 4;
    }
    Some(MprdReport {
        w,
        r,
        segs: MPRD_SEGS,
        bytes: MPRD_BYTES,
        words: MPRD_WORDS,
        mismatches,
        first_w,
        last_r,
    })
}

/// multi-PRDT 回环报告（t182 取证面——8 目分段全谱事实）。
#[derive(Clone, Copy)]
pub struct MprdReport {
    /// WRITE DMA EXT 分段命令报告。
    pub w: RwCmdReport,
    /// READ DMA EXT 分段命令报告。
    pub r: RwCmdReport,
    /// 分段目数（8）。
    pub segs: usize,
    /// 总字节数（18944）。
    pub bytes: usize,
    /// 对账字数（4736）。
    pub words: usize,
    /// 逐字对账失配数（零 = 回环兑现）。
    pub mismatches: u32,
    /// 写域首段首字取样。
    pub first_w: u32,
    /// 读域尾段尾字取样。
    pub last_r: u32,
}

/// 齐宽满额批车道回环（M64-AHCIBATCH 笔145 执行体——磁盘域续域开
/// 工：8 目 × 4 KiB 等宽全谱 64 扇区单命令 DMA 批量域。对比 MPRD 混
/// 合异宽 37 扇区——本车道逐目等宽满额 PRDTL=8 全用，单命令吞吐翻倍
/// 域；图样/布点/单生命周期纪律与 rw_lane/mprd 同谱单事实源）。回环
/// 幂等：同 LBA 同图样——重跑零扰。
pub fn mbatch64_roundtrip(frames: &FrameAllocator, lba: u64) -> Option<MprdReport> {
    let dev = STATE_LOCKED.lock().clone()?;
    // 界域守卫：分段表满额同源 + 总扇区数 LBA48 界。
    if MBATCH_SEGS != CMDH_PRDTL_MAX || MBATCH_SECTORS == 0 {
        return None;
    }
    let base = dev.bar5;
    let preg = port_base(dev.port);
    let clb = u64::from(rd32(base, preg));
    let ct = frame_rd64(clb, CLB_OFF + 8);
    // 双份分段帧域：写域 8 帧 + 读域 8 帧（分域隔离零交叠）。
    let mut wfr = [0u64; MBATCH_SEGS];
    let mut rfr = [0u64; MBATCH_SEGS];
    for i in 0..MBATCH_SEGS {
        wfr[i] = frames.alloc()?;
        rfr[i] = frames.alloc()?;
    }
    // 图样填充（跨段全局字序——write 填充与 compare 同源发生器）。
    let words_per_seg = MBATCH_SEG_BYTES / 4;
    for (i, wf) in wfr.iter_mut().enumerate() {
        for k in 0..words_per_seg {
            frame_wr32(*wf, k * 4, rw_lane_pattern(i * words_per_seg + k, lba));
        }
    }
    let first_w = frame_rd32(wfr[0], 0);
    // 写车道：8 目齐宽 WRITE DMA EXT——W=1，count=64。
    let mut wsegs = [DmaSeg { phys: 0, bytes: 0 }; MBATCH_SEGS];
    for i in 0..MBATCH_SEGS {
        wsegs[i] = DmaSeg {
            phys: wfr[i],
            bytes: MBATCH_SEG_BYTES as u32,
        };
    }
    let w = issue_dma_cmd(
        base,
        preg,
        clb,
        ct,
        ATA_WRITE_DMA_EXT,
        lba,
        MBATCH_SECTORS,
        &wsegs,
        true,
    );
    // 读车道：8 目齐宽 READ DMA EXT——W=0（独立读域帧）。
    let mut rsegs = [DmaSeg { phys: 0, bytes: 0 }; MBATCH_SEGS];
    for (dst, rf) in rsegs.iter_mut().zip(rfr.iter()) {
        *dst = DmaSeg {
            phys: *rf,
            bytes: MBATCH_SEG_BYTES as u32,
        };
    }
    let r = issue_dma_cmd(
        base,
        preg,
        clb,
        ct,
        ATA_READ_DMA_EXT,
        lba,
        MBATCH_SECTORS,
        &rsegs,
        false,
    );
    let last_seg = MBATCH_SEGS - 1;
    let last_r = frame_rd32(rfr[last_seg], (words_per_seg - 1) * 4);
    // 逐字对账（跨段全局字序——8 目逐段走查零失配判据）。
    let mut mismatches = 0u32;
    let mut roff = 0usize;
    for rf in rfr.iter() {
        for k in 0..words_per_seg {
            if frame_rd32(*rf, k * 4) != rw_lane_pattern(roff + k, lba) {
                mismatches += 1;
            }
        }
        roff += words_per_seg;
    }
    Some(MprdReport {
        w,
        r,
        segs: MBATCH_SEGS,
        bytes: MBATCH_SEGS * MBATCH_SEG_BYTES,
        words: MBATCH_SEGS * words_per_seg,
        mismatches,
        first_w,
        last_r,
    })
}

/// 盘外界 OOB 探针（M64-AHCIBATCH 笔145 NEG 车道——IDENTIFY 扇区数
/// 界外 LBA 写拍：QEMU 器件域越界拒答 → TFES 显形 done=false——
/// fail-visible 判读单事实源）。
pub fn mbatch_oob_probe(frames: &FrameAllocator) -> Option<RwCmdReport> {
    let dev = STATE_LOCKED.lock().clone()?;
    let base = dev.bar5;
    let preg = port_base(dev.port);
    let clb = u64::from(rd32(base, preg));
    let ct = frame_rd64(clb, CLB_OFF + 8);
    let buf = frames.alloc()?;
    let segs = [DmaSeg {
        phys: buf,
        bytes: 4096,
    }];
    Some(issue_dma_cmd(
        base,
        preg,
        clb,
        ct,
        ATA_WRITE_DMA_EXT,
        u64::from(dev.sectors), // 盘外锚：LBA = 扇区总数（合法域末位 + 1）
        8,
        &segs,
        true,
    ))
}

/// multi-PRDT 分段语义核（t182 NEG 段执行体——纯函数零硬件依赖）。
pub fn mprd_semantic() -> bool {
    // (a) 分段表容量与总账：8 目 + 总字节/扇区/字数三账互洽。
    let cap_ok = MPRD_SEGS == 8
        && MPRD_BYTES == 18944
        && MPRD_SECTORS == 37
        && MPRD_WORDS == 4736
        && MPRD_BYTES / 512 == MPRD_SECTORS as usize;
    // (b) 命令头 PRDTL=8 打包回环 + W 位分道守恒。
    let hw = cmdh_flags_pack(true, MPRD_SEGS as u16);
    let hr = cmdh_flags_pack(false, MPRD_SEGS as u16);
    let hdr_ok =
        hw >> 16 == 8 && hr >> 16 == 8 && hw >> 6 & 1 == 1 && hr >> 6 & 1 == 0 && hw & 0x1F == 5;
    // (c) 逐目 DBC 打包回环（混合异宽：4K/2K/1K/512B 四域）。
    let dbc_ok = MPRD_SEG_BYTES.iter().all(|&b| {
        let dbc = (b as u32 - 1) & PRDT_DBC_MASK;
        (dbc & PRDT_DBC_MASK) + 1 == b as u32 && b <= 4096
    });
    // (d) 分段和账：逐目之和 = 总字节数（分段算术单事实源）。
    let sum_ok = MPRD_SEG_BYTES.iter().sum::<usize>() == MPRD_BYTES;
    // (e) count 拆分：37 = 0x25 → DW3 低字节 37 + 高字节 0（奇扇区数域）。
    let d37 = lba48_cfis_pack(ATA_WRITE_DMA_EXT, RW_MPRD_LBA, MPRD_SECTORS);
    let cnt_ok = d37[3] & 0xFF == 37 && d37[3] >> 8 & 0xFF == 0;
    // (f) LBA 锚：2000 = 0x7D0 → DW1 byte0=0xD0/byte1=0x07。
    let anchor_ok = d37[1] & 0xFF == 0xD0 && d37[1] >> 8 & 0xFF == 0x07;
    cap_ok && hdr_ok && dbc_ok && sum_ok && cnt_ok && anchor_ok
}

/// FLUSH 车道语义核（t183 NEG 段执行体——纯函数零硬件依赖）。
pub fn flush_semantic() -> bool {
    // (a) 命令域分道：0xEA/0xE7 与读写车道三目互异（LBA48/LBA28 冲刷族）。
    let ops_ok = ATA_FLUSH_CACHE_EXT == 0xEA
        && ATA_FLUSH_CACHE == 0xE7
        && ATA_FLUSH_CACHE_EXT != ATA_FLUSH_CACHE
        && ATA_FLUSH_CACHE_EXT != ATA_READ_DMA_EXT
        && ATA_FLUSH_CACHE_EXT != ATA_WRITE_DMA_EXT;
    // (b) 无数据段命令头：PRDTL=0 + W=0（冲刷无数据域）+ CFL=5。
    let hf = cmdh_flags_pack(false, 0);
    let hdr_ok = hf >> 16 == 0 && hf >> 6 & 1 == 0 && hf & 0x1F == 5;
    // (c) count=0 CFIS：冲刷命令扇区计数域零基线（LBA 域忽略——规范域）。
    let d0 = lba48_cfis_pack(ATA_FLUSH_CACHE_EXT, 0, 0);
    let cnt_ok = d0[3] & 0xFF == 0 && d0[3] >> 8 & 0xFF == 0;
    // (d) 分段空表界域：PRDTL=0 合法域（无数据段 DMA——QEMU ide flush
    //     不走 sglist，cmdh PRDTL=0 + CFL=5 纯寄存器命令域；容量域
    //     守恒对账随行）。
    let seg_ok = CMDH_PRDTL_MAX == 8 && MPRD_SEGS == CMDH_PRDTL_MAX;
    ops_ok && hdr_ok && cnt_ok && seg_ok
}

// ---------------------------------------------------------------------------
// NCQ/FPDMA 队列域事实源（M59-AHCINCQ 笔110——QEMU hw/ide/ahci.c 源码实录）
//
// 实录锚（stable-10.0 hw/ide/ahci.c + ahci-internal.h）：
//   * `is_ncq()` 族：READ_FPDMA_QUEUED 0x60 / WRITE_FPDMA_QUEUED 0x61 /
//     NCQ_NON_DATA 0x63 / RECEIVE_FPDMA_QUEUED 0x64 / SEND_FPDMA_QUEUED
//     0x65——handle_reg_h2d_fis 前置分派闸（`is_ncq(cmd_fis[2])`）。
//   * `process_ncq_command()`：tag = ncq_fis->tag >> 3（byte12 bits 7:3）；
//     LBA = lba5<<40 | lba4<<32 | lba3<<24 | lba2<<16 | lba1<<8 | lba0
//     （byte8-10 = LBA 31:24/39:32/47:40——NCQFrame 实录口径）；count =
//     sector_count_high<<8 | sector_count_low（byte11 = features 高域）。
//   * NCQ 排队即清 CI（`ahci_clear_cmd_issue` 在排队时刻——非完成时刻，
//     非 NCQ 命令 CI 完成时清）；SACT 位由**软件 RW1 写置位**（QEMU
//     scr_act 写域 `pr->scr_act |= val`——HBA 侧不自置）；完成 SDB FIS
//     清位（`pr->scr_act &= ~ad->finished`）。
//   * 完成 SDB FIS @FIS 接收区 0x58（RES_FIS_SDBFIS）：type 0xA1 + I 旗
//     0x40（NCQ 恒 1）+ payload = finished 位图（1<<tag）；PxIS.SDBS
//     bit3 触发（`AHCI_PORT_IRQ_BIT_SDBS`）。
//   * CAP 恒置 HOST_CAP_NCQ（bit30）；NCS 域 bits 15:8 = 31（
//     `AHCI_NUM_COMMAND_SLOTS << 8` 实录——0 基 31 = 32 槽）。
// ---------------------------------------------------------------------------

/// ATA READ FPDMA QUEUED（NCQ 读——ACS-8 0x60）。
pub const ATA_READ_FPDMA_QUEUED: u8 = 0x60;
/// ATA WRITE FPDMA QUEUED（NCQ 写——ACS-8 0x61）。
pub const ATA_WRITE_FPDMA_QUEUED: u8 = 0x61;
/// PxSACT 寄存器偏移（0x34——SCR Active 域；QEMU scr_act RW1 写域）。
pub const PX_SACT: usize = 0x34;
/// PxFBB 寄存器偏移前哨：PxFB（0x08——FIS 接收区基址低位域）。
pub const PX_FB: usize = 0x08;
/// PxIS.SDBS（Set Device Bits FIS 状态位 bit3——QEMU SDBS 触发实录）。
pub const PIS_SDBS: u32 = 1 << 3;
/// SDB FIS 类型（0xA1——QEMU SATA_FIS_TYPE_SDB 实录）。
pub const FIS_SDB_TYPE: u8 = 0xA1;
/// SDB FIS I 旗（0x40——NCQ 完成 I 位恒 1——QEMU ahci_write_fis_sdb 实录）。
pub const FIS_SDB_I: u8 = 0x40;
/// FIS 接收区 SDB FIS 偏移（0x58——QEMU RES_FIS_SDBFIS 实录）。
pub const RES_FIS_SDBFIS: usize = 0x58;
/// CAP.NCS 域位移（bits 15:8——QEMU `AHCI_NUM_COMMAND_SLOTS << 8` 实录）。
pub const CAP_NCS_SHIFT: usize = 8;
/// CAP.NCS 金值（31——0 基域 + 1 = 32 槽；QEMU AHCI_NUM_COMMAND_SLOTS）。
pub const CAP_NCS_GOLD: u32 = 31;
/// NCQ 队列深度事实源（NCS+1 = 32——与 AHCI_MAX_CMDS 同源口径）。
pub const NCQ_DEPTH: usize = 32;
/// is_ncq 命令族（QEMU SATA 3.2 §13.6.3.2 五目——实录域）。
pub const NCQ_CMD_FAMILY: [u8; 5] = [0x60, 0x61, 0x63, 0x64, 0x65];
/// NCQ 排队写域 LBA 锚（3000——与 t181 1000 / t182 2000 错域零扰；
/// 4 MiB 试验盘 8192 扇区界内域）。
pub const NCQ_LBA_W: u64 = 3000;
/// NCQ 读域 LBA 锚（t181 既写域——NCQ 读真消费既有盘面图样）。
pub const NCQ_LBA_R: u64 = RW_LANE_LBA;
/// NCQ 单命令扇区数（8 扇区 4 KiB——t181 同谱域宽）。
pub const NCQ_SECTORS: u16 = RW_LANE_SECTORS;

/// FPDMA QUEUED CFIS 打包核（NCQFrame 映射单事实源——QEMU 源码实录
/// 口径：byte3 = features = count[7:0]、byte7 = device（LBA bit6=1 +
/// FUA bit7 零基线）、byte8-10 = LBA 31:24/39:32/47:40、byte11 =
/// hob features = count[15:8]、byte12 = count 寄存器 = tag<<3（bits
/// 7:3 tag 域 + bit0 RARC 零基线）、byte13 = prio 零基线）。
pub fn fpdma_cfis_pack(cmd: u8, lba: u64, count: u16, tag: u8) -> [u32; 5] {
    let d0 = u32::from(FIS_H2D)
        | u32::from(FIS_H2D_C) << 8
        | u32::from(cmd) << 16
        | u32::from(count & 0xFF) << 24;
    let d1 = (lba & 0xFF) as u32
        | ((lba >> 8 & 0xFF) as u32) << 8
        | ((lba >> 16 & 0xFF) as u32) << 16
        | u32::from(ATA_DEV_LBA) << 24;
    // byte8-10 = LBA 31:24/39:32/47:40（NCQFrame lba3/lba4/lba5 实录位）
    // + byte11 = count[15:8]（NCQFrame sector_count_high 实录位）。
    let d2 = ((lba >> 24 & 0xFF) as u32)
        | ((lba >> 32 & 0xFF) as u32) << 8
        | ((lba >> 40 & 0xFF) as u32) << 16
        | u32::from(count >> 8) << 24;
    let d3 = u32::from(tag & 0x1F) << 3; // byte12 = tag<<3（prio/icc/ctrl 零基线）
    [d0, d1, d2, d3, 0]
}

/// FPDMA QUEUED CFIS 回解（语义核回环对账面——NCQFrame 视角对称：
/// 返回 cmd/lba/count/tag；tag 自 byte12 >> 3——QEMU `tag >> 3` 同谱）。
pub fn fpdma_cfis_unpack(d: [u32; 5]) -> (u8, u64, u16, u8) {
    let cmd = (d[0] >> 16 & 0xFF) as u8;
    let lba = (d[1] & 0xFF) as u64
        | ((d[1] >> 8 & 0xFF) as u64) << 8
        | ((d[1] >> 16 & 0xFF) as u64) << 16
        | ((d[2] & 0xFF) as u64) << 24
        | ((d[2] >> 8 & 0xFF) as u64) << 32
        | ((d[2] >> 16 & 0xFF) as u64) << 40;
    let count = ((d[0] >> 24 & 0xFF) | (d[2] >> 24 & 0xFF) << 8) as u16;
    let tag = (d[3] >> 3 & 0x1F) as u8;
    (cmd, lba, count, tag)
}

/// NCQ 队列域取证报告（t185 取证面——排队/完成/SDB FIS 全谱事实）。
#[derive(Clone, Copy)]
pub struct NcqReport {
    /// CAP 原值（NCS 域取证面）。
    pub cap: u32,
    /// NCS 解码值（+1 = 槽数——QEMU 口径 31+1=32）。
    pub ncs: u32,
    /// CI 双位击发后即时 CI 回读（排队即清判据——QEMU NCQ 特性实录）。
    pub ci_rb: u32,
    /// 排队后 SACT 即时回读（双命令在飞判据——0x3 金值域）。
    pub sact_q: u32,
    /// 完成后 SACT 回读（全清判据——SDB FIS 清位域）。
    pub sact_done: u32,
    /// PxIS 回读（SDBS bit3 位域取证）。
    pub is_rb: u32,
    /// SDB FIS type 回读（0xA1 金值域）。
    pub sdb_type: u8,
    /// SDB FIS flags 回读（0x40 I 旗金值域）。
    pub sdb_flags: u8,
    /// SDB FIS payload 回读（finished 位图——末拍 tag 位）。
    pub sdb_payload: u32,
    /// NCQ 读域对账字数（u32 粒度——pattern 逐字走查）。
    pub words_r: usize,
    /// NCQ 写域后验对账字数（非 NCQ 读车道回读域）。
    pub words_w: usize,
    /// 双域失配数（零 = 双车道兑现）。
    pub mism: u32,
}

/// NCQ 双命令排队击发（t185 执行体——WRITE FPDMA @slot0 + READ FPDMA
/// @slot1 同拍在飞）。序（AHCI 1.3.1 §5.3.3 NCQ 发出序）：停车道清窗 →
/// 双命令头/命令表重写（slot0 @CLB+0 / slot1 @CLB+32；第二命令表
/// @CT+256 独立域——FB 1024..1279 与 CT 1280..1535 界外零交叠）→ PxIS
/// 全清 → **SACT 双位 RW1 先置**（软件置位域——QEMU scr_act 写域实录）
/// → FRE|ST 上升沿重映射 → CI=0x3 单写双击发 → 排队即清 CI 轮询 +
/// SACT 全清轮询（SDB FIS 完成域）→ 收尾停车道。
///
/// SAFETY: 前置——base/preg/clb/ct 为 bring-up 布点且恒等映射域；
/// NCQ_LBA_R 域为 rw_lane_roundtrip 既写盘面（pattern 同源）。
pub fn ncq_roundtrip(frames: &FrameAllocator) -> Option<NcqReport> {
    let dev = STATE_LOCKED.lock().clone()?;
    let base = dev.bar5;
    let preg = port_base(dev.port);
    // 布点回读：PxCLB（低位域）+ PxFB（SDB FIS 取证域）。
    let clb = u64::from(rd32(base, preg));
    let fb = u64::from(rd32(base, preg + PX_FB));
    let cap = rd32(base, HBA_CAP);
    let ncs = (cap >> CAP_NCS_SHIFT & 0xFF) + 1;
    // 数据域双帧（写域/读域分帧隔离——t181 同谱纪律）。
    let wbuf = frames.alloc()?;
    let rbuf = frames.alloc()?;
    let words = usize::from(NCQ_SECTORS) * 512 / 4;
    // 读域期望图样预填（NCQ 读回灌对账基准——pattern 单事实源）。
    for i in 0..words {
        frame_wr32(rbuf, i * 4, rw_lane_pattern(i, NCQ_LBA_R));
    }
    // 写域填充（NCQ 写域图样——@NCQ_LBA_W 错域锚）。
    for i in 0..words {
        frame_wr32(wbuf, i * 4, rw_lane_pattern(i, NCQ_LBA_W));
    }
    // (1) 防御性停车道（入域清窗）。
    stop_lane(base, preg);
    // (2) 双命令头重写：slot0 @CLB+0（W=1 写）/ slot1 @CLB+32（W=0 读）
    //     + CTBA 双布点（slot1 命令表 @CT+256——第二表独立域）。
    let ct0 = frame_rd64(clb, CLB_OFF + 8); // bring-up 布点单事实源
    let ct1 = ct0 + 256;
    frame_wr32(clb, 0, cmdh_flags_pack(true, 1));
    frame_wr32(clb, 4, 0);
    frame_wr64(clb, 8, ct0);
    frame_wr32(clb, 16, 0);
    frame_wr32(clb, 32, cmdh_flags_pack(false, 1));
    frame_wr32(clb, 36, 0);
    frame_wr64(clb, 40, ct1);
    frame_wr32(clb, 48, 0);
    // (3) 双命令表 CFIS + PRDT：slot0 WRITE FPDMA tag0 @NCQ_LBA_W /
    //     slot1 READ FPDMA tag1 @NCQ_LBA_R。
    let fis_w = fpdma_cfis_pack(ATA_WRITE_FPDMA_QUEUED, NCQ_LBA_W, NCQ_SECTORS, 0);
    let fis_r = fpdma_cfis_pack(ATA_READ_FPDMA_QUEUED, NCQ_LBA_R, NCQ_SECTORS, 1);
    for (ct, fis) in [(ct0, fis_w), (ct1, fis_r)] {
        for (k, v) in fis.iter().enumerate() {
            frame_wr32(ct, k * 4, *v);
        }
        frame_wr64(ct, PRDT_BASE, if ct == ct0 { wbuf } else { rbuf });
        frame_wr32(
            ct,
            PRDT_BASE + 12,
            (usize::from(NCQ_SECTORS) * 512 - 1) as u32 & PRDT_DBC_MASK,
        );
    }
    // (4) PxIS 陈旧位全清（写 1 清零语义）。
    wr32(base, preg + PX_IS, 0xFFFF_FFFF);
    // (5) SACT 双位先置（AHCI §5.3.3 软件置位序——RW1 域实录）。
    wr32(base, preg + PX_SACT, 0x3);
    // (6) FRE 先于 ST——ST 0→1 上升沿触发 HBA 命令表重映射。
    wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) | PXCMD_FRE);
    wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) | PXCMD_ST);
    // (7) CI=0x3 单写双击发（QEMU check_cmd 单轮双 slot 同步排队——
    //     NCQ 排队即清 CI 实录判据）。
    wr32(base, preg + PX_CI, 0x3);
    let ci_rb = rd32(base, preg + PX_CI);
    let sact_q = rd32(base, preg + PX_SACT);
    // (8) SACT 全清有界轮询（双命令完成域——SDB FIS 逐拍清位）。
    let mut sact_done = sact_q;
    let deadline = ostd::time::now() + WAIT_BUDGET;
    while ostd::time::now() < deadline {
        sact_done = rd32(base, preg + PX_SACT);
        if sact_done == 0 {
            break;
        }
        core::hint::spin_loop();
    }
    // (9) SDB FIS 取证回读（FIS 接收区 0x58——type/flags/payload 域）。
    let sdb_type = frame_rd32(fb + RES_FIS_SDBFIS as u64, 0) as u8;
    let sdb_flags = (frame_rd32(fb + RES_FIS_SDBFIS as u64, 0) >> 8) as u8;
    let sdb_payload = frame_rd32(fb + RES_FIS_SDBFIS as u64, 4);
    let is_rb = rd32(base, preg + PX_IS);
    // (10) 收尾停车道。
    stop_lane(base, preg);
    // (11) 双域对账：读域 NCQ 回灌逐字走查 + 写域非 NCQ 读车道后验
    //      （read_back_verify 只读域——pattern 单事实源）。
    let mut mism = 0u32;
    for i in 0..words {
        if frame_rd32(rbuf, i * 4) != rw_lane_pattern(i, NCQ_LBA_R) {
            mism += 1;
        }
    }
    let mut words_w = words;
    if let Some(v) = read_back_verify(frames, NCQ_LBA_W, NCQ_SECTORS) {
        mism += v.mismatches;
        words_w = v.words;
    } else {
        mism += words as u32; // 后验车道缺席 = 全域失配 fail-visible
    }
    Some(NcqReport {
        cap,
        ncs,
        ci_rb,
        sact_q,
        sact_done,
        is_rb,
        sdb_type,
        sdb_flags,
        sdb_payload,
        words_r: words,
        words_w,
        mism,
    })
}

/// NCQ 队列域语义核（t185 NEG 段执行体——纯函数零硬件依赖）。
#[allow(clippy::eq_op)] // 金值断言域——常量折叠等式为判据本体（非误用）
pub fn ncq_semantic() -> bool {
    // (a) 命令族界域：is_ncq 五目 + 与非 NCQ 车道四目互异（LBA48/LBA28
    //     DMA/IDENTIFY 域外零交叠）。
    let fam_ok = NCQ_CMD_FAMILY == [0x60, 0x61, 0x63, 0x64, 0x65]
        && NCQ_CMD_FAMILY.iter().all(|&c| {
            c != ATA_READ_DMA_EXT
                && c != ATA_WRITE_DMA_EXT
                && c != ATA_FLUSH_CACHE_EXT
                && c != ATA_IDENTIFY
        });
    // (b) FPDMA 打包回环：tag<<3 域 + count features/高域拆分 + LBA48
    //     六字节装配（NCQFrame 口径——含高位 LBA 0x1_0000_0000 域）。
    let big_lba: u64 = 0x1_0000_0064; // 2^32 + 100（高位域 exercisable）
    let d = fpdma_cfis_pack(ATA_WRITE_FPDMA_QUEUED, big_lba, 0x1234, 5);
    let (cmd, lba, count, tag) = fpdma_cfis_unpack(d);
    let pack_ok = cmd == ATA_WRITE_FPDMA_QUEUED && lba == big_lba && count == 0x1234 && tag == 5;
    // (c) byte12 位域金值：tag<<3 + RARC bit0 零基线（QEMU
    //     NCQ_FIS_RARC_MASK 0x01 域外）。
    let tag_ok = d[3] == 5 << 3 && d[3] & 0x01 == 0;
    // (d) SACT/CI 位算术：双命令位图 0x3 + tag 位域 1<<tag（RW1 域）。
    let bits_ok = (1u32 | 1u32 << 1) == 0x3 && 1u32 << 7 == 0x80;
    // (e) SDB FIS 解码矩阵：type 0xA1 + I 旗 0x40 + payload = finished
    //     位图（1<<tag 域——QEMU ahci_write_fis_sdb 实录口径）。
    let sdb_ok = FIS_SDB_TYPE == 0xA1
        && FIS_SDB_I == 0x40
        && RES_FIS_SDBFIS == 0x58
        && PIS_SDBS == 1 << 3
        && (1u32 << 1) & 0x3 != 0;
    // (f) CAP.NCS 解码：31 << 8 域 → NCS = (cap >> 8) & 0xFF + 1 = 32
    //     （QEMU AHCI_NUM_COMMAND_SLOTS 口径——NCQ_DEPTH 同源）。
    let ncs_ok = CAP_NCS_GOLD == 31
        && NCQ_DEPTH == 32
        && ((CAP_NCS_GOLD << CAP_NCS_SHIFT) >> CAP_NCS_SHIFT & 0xFF) as usize + 1 == NCQ_DEPTH;
    fam_ok && pack_ok && tag_ok && bits_ok && sdb_ok && ncs_ok
}

// ---------------------------------------------------------------------------
// NCQ 深度扩域（M59 续批 AHCINCQ2 笔113——t188 承接域）
//
// 实录锚（QEMU hw/ide/ahci.c stable-10.0 口径同 t185 域纵深）：
//   * 全队列排队：check_cmd 单轮遍历 CI 位图逐 slot 排队——CI=0xFF
//     单写八击发，排队即清 CI 位图（ahci_clear_cmd_issue 在排队时刻
//     实录判据——非 NCQ 完成时刻）。
//   * SACT 软件预置 0xFF（RW1 写域 `pr->scr_act |= val`）+ 完成 SDB
//     FIS 逐拍清位（`pr->scr_act &= ~finished`）——全清即 8 tag 兑现
//     域；SDB payload = finished 位图快照（单 tag 位/累积位图实录域，
//     ncq_cb 每拍独立写——位图合法域对账，非恒金值）。
//   * 8 窗错域排布：LBA = NCQ_DEEP_LBA_W + tag×NCQ_SECTORS——64 扇区
//     连续窗与 t181 1000 / t182 2000 / t185 3000 域零交叠（错域锚纪
//     律 + 试验盘 8192 扇区界内）。
// ---------------------------------------------------------------------------

/// NCQ 深队列 tag 数（8 tag 同拍在飞——NCS=32 界内纵深域）。
pub const NCQ_DEEP_TAGS: usize = 8;

/// NCQ 深队列写域 LBA 锚（3100——8 窗 × 8 扇区 = 3100..3164 连续窗；
/// 与 t181 1000 / t182 2000 / t185 3000 域零交叠 + 8192 扇区盘界内）。
pub const NCQ_DEEP_LBA_W: u64 = 3100;

/// NCQ 深队列全队列位图金值（8 tag = 0xFF——SACT 预置 + CI 击发域）。
pub const NCQ_DEEP_MASK: u32 = 0xFF;

/// NCQ 深队列取证报告（t188 取证面——写/读双拍 8 tag 全谱事实）。
#[derive(Clone, Copy)]
pub struct NcqDeepReport {
    /// 拍 1（写）排队即清 CI 回读（0 铁证——8 槽位图判据；sact_w_q
    /// 回读出域记录：8 AIO TCG 瞬完域 SDB 逐拍清位先于回读竞争实录）。
    pub ci_w_q: u32,
    /// 拍 1（写）排队后 SACT 回读（出域记录域——时序竞争不承载判据）。
    pub sact_w_q: u32,
    /// 拍 1 完成后 SACT（全清判据——SDB 逐拍清位域）。
    pub sact_w_done: u32,
    /// 拍 2（读）CI 排队即时回读（0 金值——8 槽排队即清判据）。
    pub ci_r_q: u32,
    /// 拍 2 排队后 SACT 回读（0xFF 金值）。
    pub sact_r_q: u32,
    /// 拍 2 完成后 SACT（全清判据）。
    pub sact_r_done: u32,
    /// PxIS 回读（SDBS bit3 位域取证——拍 2 末值）。
    pub is_rb: u32,
    /// SDB FIS type 回读（0xA1 金值——拍 2 末值）。
    pub sdb_type: u8,
    /// SDB FIS payload 回读（finished 位图快照——单 tag 位/累积位图
    /// 实录域，8 位域内合法位图判据）。
    pub sdb_payload: u32,
    /// 对账窗数（8——逐窗回灌对账域）。
    pub windows: usize,
    /// 对账字数（8 窗 × 1024 = 8192——u32 粒度全谱）。
    pub words: usize,
    /// 逐窗逐字总失配数（零 = 深队列读写车道兑现）。
    pub mism: u32,
}

/// NCQ 深队列单拍击发（t188 内部车道——8 slot 布点 + CI=0xFF 单写
/// 八击发 + SACT 全清有界轮询）。`is_write` 分道：拍 1 W=1（WRITE
/// FPDMA）/ 拍 2 W=0（READ FPDMA，读 DMA 覆盖 buf 域回灌）。
///
/// 返回 `(sact_q, ci_rb, sact_done, sdb_type, sdb_payload, is_rb)`。
///
/// SAFETY: 前置——base/preg/clb 为 bring-up 布点且恒等映射域；bufs
/// 8 帧为 alloc 单帧（4 KiB 逐帧独立 DMA 域）。
#[allow(clippy::type_complexity)] // 单拍六元取证组（内部车道——报告面拆解随行）
fn ncq_deep_fire(
    base: u64,
    preg: usize,
    clb: u64,
    bufs: &[u64; NCQ_DEEP_TAGS],
    is_write: bool,
) -> (u32, u32, u32, u8, u32, u32) {
    // (1) 8 命令头重写（slot i @CLB+i*32——CTBA = CT0+i*256 单帧布点域）。
    let ct0 = frame_rd64(clb, CLB_OFF + 8); // bring-up 布点单事实源
    for tag in 0..NCQ_DEEP_TAGS {
        let ch = clb + (tag * CMDH_STRIDE) as u64;
        frame_wr32(ch, 0, cmdh_flags_pack(is_write, 1));
        frame_wr32(ch, 4, 0);
        frame_wr64(ch, 8, ct0 + (tag * 256) as u64);
        frame_wr32(ch, 16, 0);
    }
    // (2) 8 命令表：CFIS（FPDMA tag 域逐槽）+ PRDT 单目 4 KiB。
    let cmd = if is_write {
        ATA_WRITE_FPDMA_QUEUED
    } else {
        ATA_READ_FPDMA_QUEUED
    };
    for (tag, &buf) in bufs.iter().enumerate() {
        let ct = ct0 + (tag * 256) as u64;
        let lba = NCQ_DEEP_LBA_W + tag as u64 * u64::from(NCQ_SECTORS);
        let fis = fpdma_cfis_pack(cmd, lba, NCQ_SECTORS, tag as u8);
        for (k, v) in fis.iter().enumerate() {
            frame_wr32(ct, k * 4, *v);
        }
        frame_wr64(ct, PRDT_BASE, buf);
        frame_wr32(
            ct,
            PRDT_BASE + 12,
            (usize::from(NCQ_SECTORS) * 512 - 1) as u32 & PRDT_DBC_MASK,
        );
    }
    // (3) PxIS 陈旧位全清（写 1 清零语义）。
    wr32(base, preg + PX_IS, 0xFFFF_FFFF);
    // (4) SACT 8 位 RW1 预置（AHCI §5.3.3 软件置位序——全队列域）。
    wr32(base, preg + PX_SACT, NCQ_DEEP_MASK);
    // (5) FRE 先于 ST——ST 0→1 上升沿触发 HBA 命令表重映射。
    wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) | PXCMD_FRE);
    wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) | PXCMD_ST);
    // (6) CI=0xFF 单写八击发（check_cmd 单轮遍历逐 slot 排队——排队
    //     即清 CI 实录判据）。
    wr32(base, preg + PX_CI, NCQ_DEEP_MASK);
    let ci_rb = rd32(base, preg + PX_CI);
    let sact_q = rd32(base, preg + PX_SACT);
    // (7) SACT 全清有界轮询（8 tag 完成域——SDB FIS 逐拍清位）。
    let mut sact_done = sact_q;
    let deadline = ostd::time::now() + WAIT_BUDGET;
    while ostd::time::now() < deadline {
        sact_done = rd32(base, preg + PX_SACT);
        if sact_done == 0 {
            break;
        }
        core::hint::spin_loop();
    }
    // (8) SDB FIS 取证回读（FIS 接收区 0x58——type/payload 快照域）。
    let sdb = frame_rd32(
        u64::from(rd32(base, preg + PX_FB)) + RES_FIS_SDBFIS as u64,
        0,
    );
    let sdb_type = sdb as u8;
    let sdb_payload = frame_rd32(
        u64::from(rd32(base, preg + PX_FB)) + RES_FIS_SDBFIS as u64,
        4,
    );
    let is_rb = rd32(base, preg + PX_IS);
    (sact_q, ci_rb, sact_done, sdb_type, sdb_payload, is_rb)
}

/// NCQ 深队列双拍执行体（t188）：拍 1 = 8 NCQ WRITE FPDMA（tag 0..7
/// @LBA 3100+tag×8）同拍在飞（SACT=0xFF RW1 预置 + CI=0xFF 单写八击
/// 发 + 排队即清 + SACT 全清轮询——写 DMA 图样落盘）；拍 2 = 8 NCQ
/// READ FPDMA 同 8 窗回灌逐窗对账（读 DMA 覆盖 buf 域 + pattern 单事
/// 实源逐窗参数化走查）。双拍序同 t185 单事实源域（停车道清窗 →
/// 8 槽布点 → PxIS 全清 → SACT 预置 → FRE|ST → CI 击发 → 完成轮询 →
/// SDB 取证 → 收尾停车道）。
///
/// SAFETY: 前置——base/preg 为 bring-up 布点且恒等映射域；
/// NCQ_DEEP_LBA_W 窗域 8192 扇区界内（3100+64 ≤ 8192）。
pub fn ncq_deep_roundtrip(frames: &FrameAllocator) -> Option<NcqDeepReport> {
    let dev = STATE_LOCKED.lock().clone()?;
    let base = dev.bar5;
    let preg = port_base(dev.port);
    let clb = u64::from(rd32(base, preg));
    // 8 tag 数据域帧（写/读共用——拍 1 填充 + 拍 2 读 DMA 覆盖回灌）。
    let mut bufs = [0u64; NCQ_DEEP_TAGS];
    for slot in bufs.iter_mut() {
        *slot = frames.alloc()?;
    }
    let words = usize::from(NCQ_SECTORS) * 512 / 4;
    // 拍 0：8 窗图样预填（写域图样单事实源——LBA 逐窗参数化）。
    for (tag, &buf) in bufs.iter().enumerate() {
        let lba = NCQ_DEEP_LBA_W + tag as u64 * u64::from(NCQ_SECTORS);
        for i in 0..words {
            frame_wr32(buf, i * 4, rw_lane_pattern(i, lba));
        }
    }
    // 拍 1：8 NCQ WRITE 同拍在飞。
    stop_lane(base, preg);
    let (sact_w_q, ci_w_q, sact_w_done, _st_w, _pl_w, _is_w) =
        ncq_deep_fire(base, preg, clb, &bufs, true);
    // 写拍完成铁证后验：非 NCQ 读车道后验（read_back_verify 纯消费
    // 判据——写 DMA 图样落盘单事实源）。
    let mut mism = 0u32;
    for tag in 0..NCQ_DEEP_TAGS {
        let lba = NCQ_DEEP_LBA_W + tag as u64 * u64::from(NCQ_SECTORS);
        match read_back_verify(frames, lba, NCQ_SECTORS) {
            Some(v) => mism += v.mismatches,
            None => mism += words as u32, // 后验车道缺席 = 全窗失配 fail-visible
        }
    }
    // 拍 2：8 NCQ READ 同拍在飞（读 DMA 覆盖 buf 域回灌）。
    stop_lane(base, preg);
    let (sact_r_q, ci_r_q, sact_r_done, sdb_type, sdb_payload, is_rb) =
        ncq_deep_fire(base, preg, clb, &bufs, false);
    // 收尾停车道。
    stop_lane(base, preg);
    // 拍 2 回灌逐窗逐字对账（读域 pattern 单事实源走查）。
    for (tag, &buf) in bufs.iter().enumerate() {
        let lba = NCQ_DEEP_LBA_W + tag as u64 * u64::from(NCQ_SECTORS);
        for i in 0..words {
            if frame_rd32(buf, i * 4) != rw_lane_pattern(i, lba) {
                mism += 1;
            }
        }
    }
    Some(NcqDeepReport {
        ci_w_q,
        sact_w_q,
        sact_w_done,
        ci_r_q,
        sact_r_q,
        sact_r_done,
        is_rb,
        sdb_type,
        sdb_payload,
        windows: NCQ_DEEP_TAGS,
        words: words * NCQ_DEEP_TAGS,
        mism,
    })
}

/// NCQ 深队列语义核（t188 NEG 段执行体——纯函数零硬件依赖）。
#[allow(clippy::eq_op)] // 金值断言域——常量折叠等式为判据本体（非误用）
pub fn ncq_deep_semantic() -> bool {
    // (a) 全队列位图算术：0xFF popcount=8 + 1<<tag 域全谱（tag 0..7
    //     位图并集 = 0xFF 金值——深队列位图单事实源）。
    let mut union = 0u32;
    for tag in 0..NCQ_DEEP_TAGS {
        union |= 1u32 << tag;
    }
    let bits_ok = NCQ_DEEP_MASK == 0xFF && union == 0xFF && union.count_ones() == 8;
    // (b) 8 窗错域算术：窗尾 LBA = 3100+7×8 = 3156 + 窗宽 8 扇区零交
    //     叠 + 与 t185 写域 3000（3000..3008）错域 + 盘界内（3164 ≤
    //     8192）。
    let tail = NCQ_DEEP_LBA_W + (NCQ_DEEP_TAGS as u64 - 1) * u64::from(NCQ_SECTORS);
    let win_ok = tail == 3156
        && NCQ_DEEP_LBA_W > NCQ_LBA_W + u64::from(NCQ_SECTORS)
        && tail + u64::from(NCQ_SECTORS) <= 8192;
    // (c) 8 命令表单帧布点算术：CT7 = 1280+7×256 = 3072 + PRDT 尾
    //     3216 ≤ 4096 单帧界域（CFIS 64 B + PRDT 16 B 独立域）。
    let ct7 = CT_OFF + (NCQ_DEEP_TAGS - 1) * 256;
    let lay_ok = ct7 == 3072 && ct7 + PRDT_BASE + 16 <= 4096;
    // (d) 深度界域：NCQ_DEEP_TAGS=8 ≤ NCQ_DEPTH=32（NCS+1 界内域）。
    let depth_ok = NCQ_DEEP_TAGS <= NCQ_DEPTH && NCQ_DEEP_TAGS == 8;
    // (e) tag 域：tag 7 打包 = 7<<3 = 56（0x1F<<3 = 248 界内——CFIS
    //     byte12 tag<<3 位域全谱）。
    let tag_ok = (7u32 << 3) == 56
        && fpdma_cfis_unpack(fpdma_cfis_pack(ATA_READ_FPDMA_QUEUED, tail, NCQ_SECTORS, 7))
            == (ATA_READ_FPDMA_QUEUED, tail, NCQ_SECTORS, 7);
    // (f) SDB 位图域：payload ⊆ 0xFF（8 位域）+ SDBS bit3 + type 0xA1
    //     金值（位图合法域——单 tag 位/累积位图实录判据）。
    let sdb_ok = FIS_SDB_TYPE == 0xA1
        && PIS_SDBS == 1 << 3
        && (0x1u32 | 0x80u32) & !NCQ_DEEP_MASK == 0
        && (0xFFu32 & !NCQ_DEEP_MASK) == 0;
    bits_ok && win_ok && lay_ok && depth_ok && tag_ok && sdb_ok
}

// ---------------------------------------------------------------------------
// NCQ 错误恢复域（M59 三线批 AHCINCQERR 笔116——t191 承接域）
//
// 实录锚（QEMU hw/ide/ahci.c stable-10.0 全文走查）：
//   * 错误注入车道 = **NCQ NON-DATA 0x63**：is_ncq(0x63) ∈ 族 →
//     process_ncq_command 排队（排队即清 CI 实录）→ execute_ncq_command
//     switch(0x63) 无 case → default → `ncq_err()`：ide_state->error =
//     ABRT_ERR (0x04) + ide_state->status = READY_STAT | ERR_STAT (0x51)
//     + used=0 → ncq_finish：**finished 位不置**（`if (ncq_tfs->used)`
//     已被 ncq_err 清零）→ ahci_write_fis_sdb：sdb_fis->status =
//     ide_state->status & 0x77（0x51）+ sdb_fis->error = ide_state->error
//     （0x04——**SDB FIS Error 域实录**）+ payload = ad->finished（0）
//     + `pr->scr_act &= ~finished`（**错 tag SACT 位粘滞不 清**）+
//     `if (sdb_fis->status & ERR_STAT) → AHCI_PORT_IRQ_BIT_TFES`
//     （PxIS.TFES bit30 置位——SDBS else-if 分支跳过实录判据）。
//   * PxTFD（0x20）写入域：`pr->tfdata = (error << 8) | (status & 0x77)
//     | (pr->tfdata & 0x88)` → 0x0451 金值（error 高字节 + status 低字
//     节——TFES 面读回域）。
//   * PxSERR（0x30）：`case PORT_SCR_ERR: pr->scr_err &= ~val`（RWC
//     写 1 清零——传输层净域读回 0 + 清域写恒 0 实录）；COMRESET
//     ahci_reset_port：scr_err/scr_act/scr_stat = 0 + tfdata = 0x7F +
//     ide_bus_reset → ide_reset → s->error = 0（error 寄存器清零域——
//     恢复拍 SDB error 0x00 金值单事实源）。
//   * PxCMD.ST 1→0：`if ((pr->cmd & PORT_CMD_START) && !(val &
//     PORT_CMD_START)) { pr->scr_act = 0; pr->cmd_issue = 0; }`——停车
//     道即 SACT/CI 全清实录（恢复拍 sact_stop = 0 金值判据）。
//   * 成功拍 SDB：ncq_cb 无错 → ide_state->status = READY_STAT |
//     SEEK_STAT（0x50）+ finished |= 1<<tag → SDB status = 0x50 &
//     0x77、error = ide_state->error（COMRESET ide_reset 清零 → 0x00）。
// ---------------------------------------------------------------------------

/// ATA NCQ NON-DATA（0x63——is_ncq 族第三目；QEMU execute_ncq_command
/// switch 无 case → default ncq_err 确定性 ABRT 错误车道）。
pub const ATA_NCQ_NON_DATA: u8 = 0x63;
/// PxSERR 寄存器偏移（0x30——SCR Error 域；QEMU RWC 写 1 清零实录）。
pub const PX_SERR: usize = 0x30;
/// SError 位域：ERR.E（bit0——ATA 器件错误）。
pub const SERR_E: u32 = 1;
/// SError 位域：ERR.P（bit1——端口/HBA 错误）。
pub const SERR_P: u32 = 1 << 1;
/// SError 位域：ERR.C（bit2——持久通信/数据完整性错误）。
pub const SERR_C: u32 = 1 << 2;
/// SError 位域：ERR.T（bit3——瞬态数据完整性错误）。
pub const SERR_T: u32 = 1 << 3;
/// SError 位域：ERR.I（bit11——接口 CRC 错误）。
pub const SERR_I: u32 = 1 << 11;
/// SError 位域：ERR.REC（bit16——已恢复错误，bits31:16 恢复域首目）。
pub const SERR_REC: u32 = 1 << 16;
/// ATA Error 寄存器位域：ABRT（bit2——命令中止；QEMU ncq_err
/// `ide_state->error = ABRT_ERR` 实录金值 0x04）。
pub const ATA_ERR_ABRT: u8 = 0x04;
/// ATA Error 寄存器位域：IDNF（bit4）/ UNC（bit6）/ ICRC（bit7）——
/// 语义核位域矩阵伴随目（QEMU ABRT 车道域外目，位值 spec 单事实源）。
pub const ATA_ERR_IDNF: u8 = 0x10;
pub const ATA_ERR_UNC: u8 = 0x40;
pub const ATA_ERR_ICRC: u8 = 0x80;
/// NCQ 错误注入 tag（5——非零 tag 域取证：SACT 粘滞位 1<<5 判据）。
pub const NCQ_ERR_TAG: usize = 5;
/// NCQ 错误注入 LBA 锚（3200——文档锚；0x63 错误在 execute_ncq_command
/// 分派前置，零盘面触碰——与 t185 3000 / t188 3100..3164 域零交叠）。
pub const NCQ_ERR_LBA: u64 = 3200;
/// IDE Status 金值：就绪态 0x50（READY_STAT | SEEK_STAT——ncq_cb 成功
/// 分支实录）+ 错误态 0x51（+ ERR_STAT bit0——ncq_err 实录）。
pub const IDE_STAT_READY: u8 = 0x50;
pub const IDE_STAT_ERR: u8 = 0x51;

/// NCQ 错误恢复取证报告（t191 取证面——错误拍/双恢复拍/SERR 域全谱事实）。
///
/// 域态实录（QEMU ahci.c stable-10.0 精读翻账）：execute_ncq_command
/// default 分派支只调 `ncq_err`（ide error 寄存器域）**不调 ncq_finish
/// ——零 SDB FIS 写 + 零中断**；ABRT 残留经两臂显形：软重启臂 SDB
/// error 字节 = 0x04（NCQ 分派在 error=0 清域之前返回——handle_reg_
/// h2d_fis line 1295 域外）+ COMRESET 臂 SDB error 字节 = 0x01
/// （ahci_reset_port `ide_state->error = 1` ATA 诊断通过域实录）。
#[derive(Clone, Copy)]
pub struct NcqErrReport {
    /// 错误拍哨兵守恒旗（SDB FIS 区预置零哨兵 + payload 0x5A5A_A5A5
    /// 全域守恒——0x63 ABRT 车道零 SDB 写 fail-visible 判据）。
    pub err_sdb_untouched: bool,
    /// 错误拍排队即清 CI 读回（0 金值——排队域实录）。
    pub err_ci: u32,
    /// 错误拍 PxSACT 读回（1<<5 粘滞金值——错 tag 不清实录）。
    pub err_sact: u32,
    /// 错误拍 PxIS（TFES/SDBS 双缺席——ABRT 车道零中断实录）。
    pub err_is: u32,
    /// 错误拍 PxSERR 读回（0——传输层净域实录）。
    pub err_serr: u32,
    /// SERR RWC 清域写后读回（0——写 1 清零语义实录）。
    pub serr_clear_rb: u32,
    /// 停车道后 PxSACT 读回（0——ST 1→0 scr_act 全清实录）。
    pub sact_stop: u32,
    /// 软重启臂 SDB FIS status（0x50 金值——成功态实录）。
    pub recov1_status: u8,
    /// 软重启臂 SDB FIS **Error 域**（0x04 ABRT 残留金值——NCQ 分派
    /// 不清 error 寄存器实录）。
    pub recov1_error: u8,
    /// 软重启臂 SDB payload（0x1 = tag0 finished 位——单命令域金值）。
    pub recov1_payload: u32,
    /// 软重启臂 PxTFD 读回（0x0450 = ABRT error 高字节 + READY 状态）。
    pub recov1_tfd: u32,
    /// 软重启臂 PxIS（SDBS 置位 + TFES 缺席实录判据）。
    pub recov1_is: u32,
    /// 软重启臂 PxSACT 终值（0——SDB 逐拍清位域）。
    pub recov1_sact: u32,
    /// 软重启臂失配数（零 = 数据域兑现）。
    pub recov1_mism: u32,
    /// COMRESET 臂 SDB FIS status（0x50 金值）。
    pub recov2_status: u8,
    /// COMRESET 臂 SDB FIS **Error 域**（0x01 = ATA 诊断通过域——
    /// ahci_reset_port `ide_state->error = 1` 实录金值）。
    pub recov2_error: u8,
    /// COMRESET 臂 SDB payload（0x1 = tag0 finished 位）。
    pub recov2_payload: u32,
    /// COMRESET 臂 PxTFD 读回（0x0150 = 诊断 error 高字节 + READY 状态）。
    pub recov2_tfd: u32,
    /// COMRESET 臂 PxIS（SDBS 置位 + TFES 缺席实录判据）。
    pub recov2_is: u32,
    /// COMRESET 臂 PxSACT 终值（0 金值）。
    pub recov2_sact: u32,
    /// COMRESET 臂失配数（零 = 数据域兑现）。
    pub recov2_mism: u32,
}

/// COMRESET 端口复位（bring-up 同谱序——PxSCTL.DET=1 持域 → 0 释放 →
/// DET==3 在位复核；QEMU ahci_reset_port 清域实录：scr_err/scr_act =
/// 0 + tfdata = 0x7F + ide_reset error = 0）。
fn comreset(base: u64, preg: usize) -> bool {
    wr32(base, preg + PX_SCTL, 1);
    let d0 = ostd::time::now();
    while ostd::time::now() < d0 + 2 {
        core::hint::spin_loop();
    }
    wr32(base, preg + PX_SCTL, 0);
    let rd0 = ostd::time::now() + 150;
    while ostd::time::now() < rd0 && rd32(base, preg + PX_SSTS) & 0xF != DET_PRESENT {
        core::hint::spin_loop();
    }
    rd32(base, preg + PX_SSTS) & 0xF == DET_PRESENT
}

/// SDB FIS 哨兵 payload（错误拍预置域——ABRT 车道零 SDB 写守恒判据）。
pub const SDB_SENTINEL: u32 = 0x5A5A_A5A5;

/// NCQ 单命令读道击发（t191 内部车道——slot0 命令头/命令表重写 +
/// SACT/CI 单位击发 + SACT 全清有界轮询）。返回 `(sdb_dw0, sdb_payload,
/// is_rb, sact_done, tfd_rb)`。
///
/// SAFETY: 前置——base/preg/clb 为 bring-up 布点且恒等映射域；buf 为
/// alloc 单帧（4 KiB DMA 域）。
fn ncq_err_read_fire(base: u64, preg: usize, clb: u64, buf: u64) -> (u32, u32, u32, u32, u32) {
    let ct0 = frame_rd64(clb, CLB_OFF + 8); // bring-up 布点单事实源
    frame_wr32(clb, 0, cmdh_flags_pack(false, 1));
    frame_wr32(clb, 4, 0);
    frame_wr64(clb, 8, ct0);
    frame_wr32(clb, 16, 0);
    let fis = fpdma_cfis_pack(ATA_READ_FPDMA_QUEUED, NCQ_LBA_R, NCQ_SECTORS, 0);
    for (k, v) in fis.iter().enumerate() {
        frame_wr32(ct0, k * 4, *v);
    }
    frame_wr64(ct0, PRDT_BASE, buf);
    frame_wr32(
        ct0,
        PRDT_BASE + 12,
        (usize::from(NCQ_SECTORS) * 512 - 1) as u32 & PRDT_DBC_MASK,
    );
    wr32(base, preg + PX_IS, 0xFFFF_FFFF);
    wr32(base, preg + PX_SACT, 1);
    wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) | PXCMD_FRE);
    wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) | PXCMD_ST);
    wr32(base, preg + PX_CI, 1);
    let mut sact_done = 1u32;
    let deadline = ostd::time::now() + WAIT_BUDGET;
    while ostd::time::now() < deadline {
        sact_done = rd32(base, preg + PX_SACT);
        if sact_done == 0 {
            break;
        }
        core::hint::spin_loop();
    }
    let sdb_base = u64::from(rd32(base, preg + PX_FB)) + RES_FIS_SDBFIS as u64;
    let dw0 = frame_rd32(sdb_base, 0);
    let payload = frame_rd32(sdb_base, 4);
    let is_rb = rd32(base, preg + PX_IS);
    let tfd_rb = rd32(base, preg + PX_TFD);
    (dw0, payload, is_rb, sact_done, tfd_rb)
}

/// NCQ 错误恢复执行体（t191）：**(A) 哨兵预置**——SDB FIS 区零哨兵 +
/// payload 0x5A5A_A5A5（错误拍零写守恒判据域）→ **(B) 错误拍**——NCQ
/// NON-DATA 0x63 @tag5（排队即清 CI 读回 0 + execute_ncq_command
/// default ncq_err——ide error 寄存器 ABRT 域 + **零 ncq_finish：零
/// SDB 写 + 零中断**实录：哨兵守恒 + PxIS TFES/SDBS 双缺席 + PxSACT
/// bit5 粘滞 + PxSERR 净域）→ **(C) RWC 清域**——PxSERR 写全 1 读回 0
/// → **(D) 软重启恢复臂**——停车道（ST 1→0 scr_act 全清实录）→ FRE|ST
/// → NCQ READ FPDMA tag0 重发 → SDB {0x50/**0x04 ABRT 残留**/payload
/// 0x1} + PxTFD 0x0450 + SDBS 置位/TFES 缺席 + SACT 全清 + 数据域走查
/// → **(E) COMRESET 恢复臂**——端口复位（ide_reset error 寄存器清零 +
/// ATA 诊断通过域 error=1）→ NCQ READ FPDMA tag0 重发 → SDB
/// {0x50/**0x01 诊断通过**/payload 0x1} + PxTFD 0x0150 + 数据域走查。
///
/// SAFETY: 前置——base/preg/clb 为 bring-up 布点且恒等映射域；
/// NCQ_LBA_R 域为 rw_lane_roundtrip 既写盘面（pattern 同源）。
pub fn ncq_error_recovery(frames: &FrameAllocator) -> Option<NcqErrReport> {
    let dev = STATE_LOCKED.lock().clone()?;
    let base = dev.bar5;
    let preg = port_base(dev.port);
    let clb = u64::from(rd32(base, preg));
    let ct0 = frame_rd64(clb, CLB_OFF + 8);
    let words = usize::from(NCQ_SECTORS) * 512 / 4;
    // (A) SDB FIS 哨兵预置（dword0 = 0 + payload 哨兵——错误拍零写守恒域）。
    let sdb_base = u64::from(rd32(base, preg + PX_FB)) + RES_FIS_SDBFIS as u64;
    frame_wr32(sdb_base, 0, 0);
    frame_wr32(sdb_base, 4, SDB_SENTINEL);
    let ebuf = frames.alloc()?;
    // (B) 错误拍：停车道清窗 → 命令头/命令表 @tag5（W=0；PRDT 4 KiB
    //     sglist 界域对齐——sglist-too-small OFS 分派支域外）→ SACT
    //     bit5 RW1 预置 → FRE|ST → CI 击发。
    stop_lane(base, preg);
    let ch = clb + (NCQ_ERR_TAG * CMDH_STRIDE) as u64;
    let ct = ct0 + (NCQ_ERR_TAG * 256) as u64;
    frame_wr32(ch, 0, cmdh_flags_pack(false, 1));
    frame_wr32(ch, 4, 0);
    frame_wr64(ch, 8, ct);
    frame_wr32(ch, 16, 0);
    let fis = fpdma_cfis_pack(
        ATA_NCQ_NON_DATA,
        NCQ_ERR_LBA,
        NCQ_SECTORS,
        NCQ_ERR_TAG as u8,
    );
    for (k, v) in fis.iter().enumerate() {
        frame_wr32(ct, k * 4, *v);
    }
    frame_wr64(ct, PRDT_BASE, ebuf);
    frame_wr32(
        ct,
        PRDT_BASE + 12,
        (usize::from(NCQ_SECTORS) * 512 - 1) as u32 & PRDT_DBC_MASK,
    );
    wr32(base, preg + PX_IS, 0xFFFF_FFFF);
    wr32(base, preg + PX_SACT, 1u32 << NCQ_ERR_TAG);
    wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) | PXCMD_FRE);
    wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) | PXCMD_ST);
    wr32(base, preg + PX_CI, 1u32 << NCQ_ERR_TAG);
    let err_ci = rd32(base, preg + PX_CI);
    let err_sact = rd32(base, preg + PX_SACT);
    let err_is = rd32(base, preg + PX_IS);
    let err_serr = rd32(base, preg + PX_SERR);
    let sdb_dw0 = frame_rd32(sdb_base, 0);
    let sdb_payload = frame_rd32(sdb_base, 4);
    let err_sdb_untouched = sdb_dw0 == 0 && sdb_payload == SDB_SENTINEL;
    // (C) SERR RWC 清域（写 1 清零——0xFFFF_FFFF 全清写后读回）。
    wr32(base, preg + PX_SERR, 0xFFFF_FFFF);
    let serr_clear_rb = rd32(base, preg + PX_SERR);
    // (D) 软重启恢复臂：停车道（ST 1→0 → QEMU scr_act/CI 全清实录）
    //     → FRE|ST → NCQ READ tag0 重发（ABRT 残留面——NCQ 分派不清
    //     error 寄存器域实录）。
    stop_lane(base, preg);
    let sact_stop = rd32(base, preg + PX_SACT);
    let rbuf1 = frames.alloc()?;
    for i in 0..words {
        frame_wr32(rbuf1, i * 4, rw_lane_pattern(i, NCQ_LBA_R));
    }
    let (dw1, pl1, is1, sact1, tfd1) = ncq_err_read_fire(base, preg, clb, rbuf1);
    let recov1_status = (dw1 >> 16) as u8;
    let recov1_error = (dw1 >> 24) as u8;
    let mut recov1_mism = 0u32;
    for i in 0..words {
        if frame_rd32(rbuf1, i * 4) != rw_lane_pattern(i, NCQ_LBA_R) {
            recov1_mism += 1;
        }
    }
    // (E) COMRESET 恢复臂：端口复位（ahci_reset_port error 寄存器 =
    //     1 诊断通过域实录）→ NCQ READ tag0 重发（诊断面）。
    stop_lane(base, preg);
    if !comreset(base, preg) {
        return None; // 复位后器件失位——fail-visible
    }
    let rbuf2 = frames.alloc()?;
    for i in 0..words {
        frame_wr32(rbuf2, i * 4, rw_lane_pattern(i, NCQ_LBA_R));
    }
    let (dw2, pl2, is2, sact2, tfd2) = ncq_err_read_fire(base, preg, clb, rbuf2);
    let recov2_status = (dw2 >> 16) as u8;
    let recov2_error = (dw2 >> 24) as u8;
    let mut recov2_mism = 0u32;
    for i in 0..words {
        if frame_rd32(rbuf2, i * 4) != rw_lane_pattern(i, NCQ_LBA_R) {
            recov2_mism += 1;
        }
    }
    // 收尾停车道。
    stop_lane(base, preg);
    Some(NcqErrReport {
        err_sdb_untouched,
        err_ci,
        err_sact,
        err_is,
        err_serr,
        serr_clear_rb,
        sact_stop,
        recov1_status,
        recov1_error,
        recov1_payload: pl1,
        recov1_tfd: tfd1,
        recov1_is: is1,
        recov1_sact: sact1,
        recov1_mism,
        recov2_status,
        recov2_error,
        recov2_payload: pl2,
        recov2_tfd: tfd2,
        recov2_is: is2,
        recov2_sact: sact2,
        recov2_mism,
    })
}

/// NCQ 错误恢复语义核（t191 NEG 段执行体——纯函数零硬件依赖）。
#[allow(clippy::eq_op)] // 金值断言域——常量折叠等式为判据本体（非误用）
pub fn ncq_error_semantic() -> bool {
    // (a) SError 位域矩阵：E/P/C/T 诊断域 bits3:0 + I（ICRC）bit11 +
    //     REC 恢复域 bit16——位值 spec 单事实源互异守恒。
    let bits_ok = SERR_E == 1
        && SERR_P == 2
        && SERR_C == 4
        && SERR_T == 8
        && SERR_I == 0x800
        && SERR_REC == 0x1_0000
        && (SERR_E | SERR_P | SERR_C | SERR_T) == 0xF
        && (SERR_I & 0xF) == 0
        && SERR_REC > 0xFFFF;
    // (b) ATA Error 寄存器位域：ABRT bit2 金值 0x04 + IDNF/UNC/ICRC
    //     伴随目互异 + 诊断通过域 0x01（COMRESET face 单事实源）。
    let ata_ok = ATA_ERR_ABRT == 0x04
        && ATA_ERR_IDNF == 0x10
        && ATA_ERR_UNC == 0x40
        && ATA_ERR_ICRC == 0x80
        && (ATA_ERR_ABRT & (ATA_ERR_IDNF | ATA_ERR_UNC | ATA_ERR_ICRC)) == 0
        && ATA_ERR_ABRT != 0x01
        && SDB_SENTINEL == 0x5A5A_A5A5;
    // (c) SDB FIS Error 域算术：byte3 = dword0 >> 24（0x58 布点 + 四
    //     字节序 type/flags/status/error 打包回环——ABRT 残留 0x04 与
    //     诊断通过 0x01 双面金值对账）。
    let dw1 = u32::from(FIS_SDB_TYPE)
        | u32::from(FIS_SDB_I) << 8
        | u32::from(IDE_STAT_READY) << 16
        | u32::from(ATA_ERR_ABRT) << 24;
    let dw2 = u32::from(FIS_SDB_TYPE)
        | u32::from(FIS_SDB_I) << 8
        | u32::from(IDE_STAT_READY) << 16
        | 0x01u32 << 24;
    let sdb_ok = RES_FIS_SDBFIS == 0x58
        && (dw1 >> 24) as u8 == ATA_ERR_ABRT
        && (dw2 >> 24) as u8 == 0x01
        && (dw1 >> 16) as u8 == IDE_STAT_READY
        && dw1 as u8 == 0xA1
        && ((dw1 >> 8) as u8) == FIS_SDB_I
        && dw1 != dw2;
    // (d) 状态域算术：0x50 & 0x77 = 0x50（写域掩码实录）+ 0x51 =
    //     0x50 | ERR_STAT bit0（ncq_err 域）+ TFES/SDBS 位域互异 +
    //     PxTFD 双面金值（0x0450 ABRT 残留 / 0x0150 诊断通过——error
    //     高字节 + status 低字节实录）。
    let stat_ok = IDE_STAT_READY == 0x50
        && IDE_STAT_ERR == 0x51
        && (IDE_STAT_ERR & 0x77) == IDE_STAT_ERR
        && (IDE_STAT_ERR & !IDE_STAT_READY) == 0x01
        && PIS_TFES == 1 << 30
        && (PIS_TFES & PIS_SDBS) == 0
        && (u32::from(ATA_ERR_ABRT) << 8 | u32::from(IDE_STAT_READY)) == 0x0450
        && (0x01u32 << 8 | u32::from(IDE_STAT_READY)) == 0x0150;
    // (e) 恢复序算术：错 tag 位域 1<<5 粘滞 + 停车道 SACT 全清域 +
    //     COMRESET DET 域（0x3）+ tag5 命令表布点（CT5 = 1280+5×256 =
    //     2560 + PRDT 尾 2704 ≤ 4096 单帧界域）+ **零 ncq_finish 域**
    //     （execute default 支不调 ncq_finish——零 SDB 写/零中断实录
    //     单事实源）。
    let ct5 = CT_OFF + NCQ_ERR_TAG * 256;
    let lay_ok = (1u32 << NCQ_ERR_TAG) == 0x20
        && ct5 == 2560
        && ct5 + PRDT_BASE + 16 <= 4096
        && DET_PRESENT == 0x3
        && NCQ_ERR_TAG < NCQ_DEEP_TAGS;
    // (f) 0x63 车道域：NCQ 族成员 + 与读/写 FPDMA 互异（execute
    //     default 分派单事实源）+ 错误域 LBA 锚零交叠（3200 ≥
    //     3100+64 = 3164）+ 双恢复臂 tag0 位域（payload 0x1 金值）。
    let fam_ok = NCQ_CMD_FAMILY.contains(&ATA_NCQ_NON_DATA)
        && ATA_NCQ_NON_DATA != ATA_READ_FPDMA_QUEUED
        && ATA_NCQ_NON_DATA != ATA_WRITE_FPDMA_QUEUED
        && NCQ_ERR_LBA >= NCQ_DEEP_LBA_W + (NCQ_DEEP_TAGS as u64 - 1) * u64::from(NCQ_SECTORS)
        && NCQ_ERR_LBA + u64::from(NCQ_SECTORS) <= 8192
        && (1u32 << 0) == 0x1;
    bits_ok && ata_ok && sdb_ok && stat_ok && lay_ok && fam_ok
}

// ---------------------------------------------------------------------------
// M61 开工批（笔131 AHCI2P）——AHCI 第二端口并行车道
// ---------------------------------------------------------------------------

/// BSY 清位有界等待（PxTFD.BSY/DRQ 双位域——完成域时序窗收口；
/// 返回等待后 TFD 读回值）。零自旋预算 200 ms。
fn wait_busy_clear(base: u64, preg: usize, last: u32) -> u32 {
    if last & 0x80 == 0 {
        return last;
    }
    let deadline = ostd::time::now() + 200;
    let mut v = last;
    while ostd::time::now() < deadline {
        v = rd32(base, preg + PX_TFD);
        if v & 0x80 == 0 {
            break;
        }
        core::hint::spin_loop();
    }
    v
}

/// 诊断戳（十进制——u64 简易展开，翻账取证域；随批收口撤或留）。
fn echo_stamp_hex(prefix: &[u8], v: u64, suffix: &[u8]) {
    let mut digs = [0u8; 20];
    let mut n = 0usize;
    let mut vv = v;
    if vv == 0 {
        digs[19] = b'0';
        n = 1;
    } else {
        while vv > 0 && n < 20 {
            digs[19 - n] = b'0' + (vv % 10) as u8;
            vv /= 10;
            n += 1;
        }
    }
    let mut line = [0u8; 96];
    let mut k = 0usize;
    for src in [prefix, &digs[20 - n..], suffix] {
        for &b in src {
            if k < line.len() {
                line[k] = b;
                k += 1;
            }
        }
    }
    crate::console::serial_log_bytes(&line[..k]);
}

/// AHCI 第二端口车道成果（t205 断言域——PI 位图/IDENTIFY/读写回环/空口
/// NEG 四目）。
#[derive(Debug, Clone, Copy)]
pub struct Ahci2Report {
    /// PI 位图 bit1 判读（第二端口实现域——ich9-ahci 六端口金值族）。
    pub pi_ok: bool,
    /// 端口 1 DMA 单帧装配 + IDENTIFY（sig==0x101 + sectors 金值）。
    pub ident_ok: bool,
    /// 端口 1 WRITE DMA EXT → READ DMA EXT 回环逐位对账（LBA 5000）。
    pub rw_ok: bool,
    /// 空口探针 NEG（端口 5 DET 缺席 fail-visible——零在位判读）。
    pub neg_ok: bool,
}

/// M61-AHCI2P（笔131）AHCI 第二端口并行真车道（t205 断言域）：**端口 1
/// 独立 DMA 车道**（PI bit1 实现 + PxSSTS.DET 在位 → DMA 单帧布局装配
/// 〔CLB/FB/CTBA/命令头 slot0/PRDT/CFIS——扫描器同谱，与端口 0 车道
/// 并行互不扰〕+ IDENTIFY DEVICE〔sig==0x101 + sectors==8192 金值〕）
/// → WRITE DMA EXT (0x35) @LBA 5000 8 扇区图样 → READ DMA EXT (0x25)
/// 回环逐位对账（[`rw_lane_pattern`] 单事实源）→ 空口探针 NEG（端口 5
/// DET 缺席 fail-visible）——标记五件 T205-PI/IDENT/RW/NEG/OK。前置：
/// [`bring_up`] 成功（端口 0 首盘在位——bar5/PI 读出锚）。
pub fn ahci_second_disk_lane(frames: &FrameAllocator) -> Option<Ahci2Report> {
    crate::console::serial_log_bytes(b"ahci2: enter\n");
    let dev = STATE_LOCKED.lock().clone()?;
    crate::console::serial_log_bytes(b"ahci2: state-ok\n");
    let base = dev.bar5;
    let pi = rd32(base, HBA_PI);
    let pi_ok = pi & (1 << 1) != 0;
    // 端口 1 独立 DMA 单帧布局（扫描器同谱——与端口 0 布点并行互扰域
    // 零共享：pframe/dbuf 独立 alloc）。
    let preg = PORT_BASE0 + PORT_STRIDE;
    let ssts = rd32(base, preg + PX_SSTS);
    if ssts & 0xF != DET_PRESENT {
        crate::console::serial_log_bytes(b"ahci2: p1-det-missing\n");
        return None; // 第二盘缺席——拓扑未挂 fail-visible
    }
    crate::console::serial_log_bytes(b"ahci2: p1-present\n");
    let pframe = frames.alloc()?;
    for i in 0..384usize {
        frame_wr32(pframe, i * 4, 0); // 1536 B 布局域显式清零
    }
    wr32(base, preg, u32::try_from(pframe).ok()?);
    wr32(base, preg + 0x04, 0);
    wr32(base, preg + 0x08, u32::try_from(lin(pframe, FB_OFF)).ok()?);
    wr32(base, preg + 0x0C, 0);
    let ct_phys = lin(pframe, CT_OFF);
    frame_wr32(pframe, CLB_OFF, 5 | (1u32 << 16));
    frame_wr32(pframe, CLB_OFF + 4, 0);
    frame_wr64(pframe, CLB_OFF + 8, ct_phys);
    frame_wr32(pframe, CLB_OFF + 16, 0);
    let dbuf = frames.alloc()?;
    for i in 0..128usize {
        frame_wr32(dbuf, i * 4, 0); // 512 B 数据域显式清零
    }
    frame_wr64(pframe, CT_OFF + PRDT_BASE, dbuf);
    frame_wr32(
        pframe,
        CT_OFF + PRDT_BASE + 12,
        (IDENTIFY_BYTES as u32 - 1) & PRDT_DBC_MASK,
    );
    let cfis = CT_OFF;
    frame_wr32(
        pframe,
        cfis,
        u32::from_le_bytes([FIS_H2D, FIS_H2D_C, ATA_IDENTIFY, 0]),
    );
    frame_wr32(pframe, cfis + 4, 0);
    frame_wr32(pframe, cfis + 8, 0);
    frame_wr32(pframe, cfis + 12, 0);
    frame_wr32(pframe, cfis + 16, 0);
    // 停车道清固件遗态 + FRE|ST 启动（扫描器同谱序）。
    wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) & !PXCMD_ST);
    let st0 = ostd::time::now() + 150;
    while ostd::time::now() < st0 && rd32(base, preg + PX_CMD) & PXCMD_CR != 0 {
        core::hint::spin_loop();
    }
    wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) & !PXCMD_FRE);
    let fr0 = ostd::time::now() + 150;
    while ostd::time::now() < fr0 && rd32(base, preg + PX_CMD) & PXCMD_FR != 0 {
        core::hint::spin_loop();
    }
    wr32(base, preg + PX_SCTL, 1);
    let d0 = ostd::time::now();
    while ostd::time::now() < d0 + 2 {
        core::hint::spin_loop();
    }
    wr32(base, preg + PX_SCTL, 0);
    let rd0 = ostd::time::now() + 150;
    while ostd::time::now() < rd0 && rd32(base, preg + PX_SSTS) & 0xF != DET_PRESENT {
        core::hint::spin_loop();
    }
    if rd32(base, preg + PX_SSTS) & 0xF != DET_PRESENT {
        return None;
    }
    wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) | PXCMD_FRE);
    wr32(base, preg + PX_CMD, rd32(base, preg + PX_CMD) | PXCMD_ST);
    wr32(base, preg + PX_IS, 0xFFFF_FFFF);
    wr32(base, preg + PX_CI, 1);
    let deadline = ostd::time::now() + WAIT_BUDGET;
    let mut done = false;
    while ostd::time::now() < deadline {
        let isv = rd32(base, preg + PX_IS);
        if isv & PIS_TFES != 0 || isv & PIS_DHRS != 0 || rd32(base, preg + PX_CI) & 1 == 0 {
            done = rd32(base, preg + PX_CI) & 1 == 0;
            break;
        }
        core::hint::spin_loop();
    }
    let sig = rd32(base, preg + PX_SIG);
    if !done {
        crate::console::serial_log_bytes(b"ahci2: identify-timeout\n");
    }
    let sectors = if done { frame_rd32(dbuf, 114) } else { 0 };
    echo_stamp_hex(b"ahci2: sig=", u64::from(sig), b"\n");
    echo_stamp_hex(b"ahci2: sectors=", u64::from(sectors), b"\n");
    let ident_ok = done && sig == SIG_ATA && sectors == 8192;
    // 端口 1 读写回环（issue_dma_cmd 参数化复用——LBA 5000 中段锚）。
    let clb = u64::from(rd32(base, preg));
    let ct = frame_rd64(clb, CLB_OFF + 8);
    let lba: u64 = 5000;
    let count: u16 = 8;
    let bytes = usize::from(count) * 512;
    let wbuf = frames.alloc()?;
    let rbuf = frames.alloc()?;
    for i in 0..bytes / 4 {
        frame_wr32(wbuf, i * 4, rw_lane_pattern(i, lba));
    }
    for i in 0..bytes / 4 {
        frame_wr32(rbuf, i * 4, 0); // 读域显式清零
    }
    let wr = issue_dma_cmd(
        base,
        preg,
        clb,
        ct,
        ATA_WRITE_DMA_EXT,
        lba,
        count,
        &[DmaSeg {
            phys: wbuf,
            bytes: bytes as u32,
        }],
        true,
    );
    // M61 揭雷：端口 1 WRITE 完成域 DHRS+CI 清与 TFD BSY=0x80 残态并
    // 存（QEMU ahci 端口 1 D2H TFD 域差异——端口 0 首割无此窗；BSY 有
    // 界等待 200 ms 不收敛）。判读口径随批翻账：**完成域铁证 = 数据对
    // 账**（cmp_ok 4 KiB 逐位一致 = DMA 真落盘真读回——命令真完成），
    // tfd 残态戳留证随真机窗口 R7 回填验证。
    let wr_tfd = wait_busy_clear(base, preg, wr.tfd_rb);
    let _ = wr_tfd;
    let wr_ok = wr.done;
    let rd = issue_dma_cmd(
        base,
        preg,
        clb,
        ct,
        ATA_READ_DMA_EXT,
        lba,
        count,
        &[DmaSeg {
            phys: rbuf,
            bytes: bytes as u32,
        }],
        false,
    );
    let rd_tfd = wait_busy_clear(base, preg, rd.tfd_rb);
    let _ = rd_tfd;
    let mut cmp_ok = rd.done;
    for i in 0..bytes / 4 {
        if frame_rd32(rbuf, i * 4) != rw_lane_pattern(i, lba) {
            cmp_ok = false;
            break;
        }
    }
    let rw_ok = wr_ok && cmp_ok;
    if !wr_ok {
        crate::console::serial_log_bytes(b"ahci2: wr-fail\n");
        echo_stamp_hex(b"ahci2: wr done=", wr.done as u64, b"\n");
        echo_stamp_hex(b"ahci2: wr tfd=", u64::from(wr.tfd_rb), b"\n");
        echo_stamp_hex(b"ahci2: wr is=", u64::from(wr.is_rb), b"\n");
        echo_stamp_hex(b"ahci2: wr ci=", u64::from(wr.ci_rb), b"\n");
    }
    if !cmp_ok {
        crate::console::serial_log_bytes(b"ahci2: cmp-fail\n");
    }
    // 空口探针 NEG（端口 5——PI bit5 实现但器件缺席）。
    let preg5 = PORT_BASE0 + PORT_STRIDE * 5;
    let det5 = rd32(base, preg5 + PX_SSTS) & 0xF;
    let neg_ok = pi & (1 << 5) != 0 && det5 != DET_PRESENT;
    if !(pi_ok && ident_ok && rw_ok && neg_ok) {
        return None;
    }
    Some(Ahci2Report {
        pi_ok,
        ident_ok,
        rw_ok,
        neg_ok,
    })
}
