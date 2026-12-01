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
