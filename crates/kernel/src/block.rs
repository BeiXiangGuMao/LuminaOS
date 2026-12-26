//! 块设备接入（M17-① 单盘位 → M81-① 多源探测链）：挂载源 →
//! `bedrock::block::BlockDevice` 适配器。
//!
//! 定位：bedrock 定义块契约（平台无关），ostd 提供寄存器面（[`AtaDisk`]），
//! [`crate::ahci`] 提供实机 SATA AHCI 数据面，本模块是内核侧粘合——
//! u16 扇区语义 → u8 块语义零转换拷贝 + 通道互斥锁（ATA 协议不可重入，
//! 与 swap 同款纪律）+ **挂载源探测链固化**（M81-①）。
//!
//! ## 多源探测链（M81-①——实机/ISO 挂载修复）
//!
//! 原谱硬编码 `PRIMARY_SLAVE` 单盘位（QEMU IDE 布局专用）——实机
//! ISO/硬盘引导时数据盘不在从盘位（主盘位/SATA AHCI 常见），
//! IDENTIFY 失败 → lfs1 永远挂不上（"fs: lfs1 not mounted"）。
//! 新探测链（顺序敏感，决策单事实源见 [`probe_chain`]）：
//!
//! 1. **ATA primary-slave**：QEMU 冒烟谱金值位——format_or_open 全语义
//!    （自动格式化承接：QEMU fresh 数据盘 + e2e 持久盘两谱零扰）；
//! 2. **AHCI 首在盘端口**（实机 SATA 域）：magic 闸——仅盘上已有
//!    LFS1 超级块才挂载（实机盘保护：无主盘拒收，`mkfs` 显式初始化）；
//! 3. **ATA primary-master / secondary-slave / secondary-master**（实机
//!    IDE 域）：magic 闸同 2（不自动格式化任何非从盘位——实机系统盘
//!    保护闸；secondary-master 为 swap 域盘位，magic 无效天然跳过）；
//! 4. **ramdisk 兜底**（512 KiB / 1024 块，堆域惰性）：全失败域文件
//!    命令面**不降级**——pwd/ls/cat/mkdir 全可用（非持久，`mkfs`
//!    可初始化真盘后重启接管）。
//!
//! ## 实机盘保护闸（三重）
//!
//! - 任何非 primary-slave 盘位：LBA0 需已有 `LFS1` magic 才入链；
//! - `mkfs` 显式初始化域：目标盘 LBA0 带 MBR 签名（0x55AA——有主
//!   文件系统）时拒收（"disk has MBR signature"），杜绝误格式化；
//! - ramdisk 兜底域证据行明示 `persist=0`（用户可见的非持久语义）。
//!
//! 容量面：IDENTIFY 字 60/61（LBA28 可寻址扇区数）在 init 时固化——
//! `block_count` 零端口读（冒烟面确定性）；LBA28 上界 2^32-1 扇区内
//! （AHCI 域 LBA48 由 ahci 车道内聚，块号守卫同界）。
//!
//! 形态：零尺寸包装 [`DataBlock`]（而非 `impl for AtaDisk`）——容量与
//! 盘位由本模块探测链固化，直 impl 到共享类型 AtaDisk 会让 swap 盘等
//! 全部实例误承数据盘容量（impl 污染；记档防再蹈）。

use core::fmt::Write as _;
use core::sync::atomic::{AtomicU64, AtomicU8, Ordering};

use bedrock::block::{BlockDevice, BlockError, BLOCK_SIZE};
use ostd::hw::ata::{AtaDisk, AtaError, SECTOR_WORDS};
use ostd::sync::SpinLock;

use crate::console::DualLog;

// ---------------------------------------------------------------------------
// 挂载源编码（探测链固化单事实源——u8 原子域）
// ---------------------------------------------------------------------------

/// ATA 主通道从盘（QEMU 冒烟谱金值——全语义）。
pub const SRC_ATA_PSLAVE: u8 = 0;
/// ATA 主通道主盘（实机 IDE——magic 闸）。
pub const SRC_ATA_PMASTER: u8 = 1;
/// ATA 从通道从盘（实机 IDE——magic 闸）。
pub const SRC_ATA_SSSLAVE: u8 = 2;
/// ATA 从通道主盘（swap 域盘位——magic 闸；swap 盘 LFS1 magic 天然无效）。
pub const SRC_ATA_SMASTER: u8 = 3;
/// AHCI 首在盘端口（实机 SATA——magic 闸）。
pub const SRC_AHCI: u8 = 4;
/// ramdisk 兜底（非持久——mkfs 通道提示域）。
pub const SRC_RAM: u8 = 5;

/// 挂载源（探测链固化；缺省 RAM——未探测域文件面不降级语义）。
static SOURCE: AtomicU8 = AtomicU8::new(SRC_RAM);
/// 源名（disk 命令/证据行消费——与 SRC_* 编码同源）。
pub fn source_name(src: u8) -> &'static str {
    match src {
        SRC_ATA_PSLAVE => "ata-primary-slave",
        SRC_ATA_PMASTER => "ata-primary-master",
        SRC_ATA_SSSLAVE => "ata-secondary-slave",
        SRC_ATA_SMASTER => "ata-secondary-master",
        SRC_AHCI => "ahci",
        _ => "ramdisk",
    }
}

/// 当前挂载源（disk 命令/证据行消费面）。
pub fn source() -> u8 {
    SOURCE.load(Ordering::Acquire)
}

/// ramdisk 兜底容量（块数——512 KiB：LFS1 最小挂载面裕量 ×64）。
pub const RAM_BLOCKS: u64 = 1024;

/// ramdisk 实例（堆域惰性——首次读写单建；512 KiB 全零块表）。
static RAM_DISK: SpinLock<Option<alloc::sync::Arc<bedrock::block::MemBlock>>> = SpinLock::new(None);

/// 通道互斥锁（ATA 协议不可重入；本盘与 swap 分属双通道，无交叉锁；
/// 主通道主/从盘位共用通道 0x1F0——本锁统一串行化）。
static DATA_LOCK: SpinLock<()> = SpinLock::new(());

/// IDENTIFY/bring-up 固化的可寻址扇区数（0 = 未探测/探测失败；ramdisk
/// 域 = RAM_BLOCKS）。
static SECTORS: AtomicU64 = AtomicU64::new(0);

/// LBA28 域上界（u32 扇区号；块号超域直接 OutOfRange）。
const LBA28_MAX: u64 = u32::MAX as u64;

/// 数据盘包装（零尺寸；BlockDevice 契约的内核承载——源分派域）。
pub struct DataBlock;

impl DataBlock {
    /// 共享实例句柄（fs 挂载面 `Arc::new(DataBlock)` 单例形态）。
    pub fn arced() -> alloc::sync::Arc<dyn BlockDevice> {
        alloc::sync::Arc::new(Self)
    }
}

/// 数据盘容量（LBA 数；探测固化；0 = 未探测/未就绪）。
pub fn data_lbas() -> u64 {
    SECTORS.load(Ordering::Acquire)
}

/// 盘位表（M81-① 多位探测域——[AtaDisk; 4] 单事实源）。
const ATA_SLOTS: [AtaDisk; 4] = [
    AtaDisk::PRIMARY_SLAVE,
    AtaDisk::PRIMARY_MASTER,
    AtaDisk::SECONDARY_SLAVE,
    AtaDisk::SECONDARY_MASTER,
];

/// 盘位源编码表（与 ATA_SLOTS 同序——探测链决策产物）。
const ATA_SLOT_SRC: [u8; 4] = [
    SRC_ATA_PSLAVE,
    SRC_ATA_PMASTER,
    SRC_ATA_SSSLAVE,
    SRC_ATA_SMASTER,
];

/// 探测链决策（纯函数——t239 语义核锚）：候选源序列 → 首个就绪源。
/// 序列语义（顺序敏感）：
/// - index 0 = primary-slave：identify 成功即选（QEMU 全语义）；
/// - index 1..3 = 实机 IDE 位：identify 成功 + LFS1 magic 有效才选；
/// - `ahci_ready` = AHCI 域就绪（bring-up + magic 闸双过）时优先于
///   实机 IDE 位（实机 SATA 现代域首选——primary-slave 之后第二序）；
/// - 全空 → ramdisk 兜底。
pub fn probe_chain(ata_ok: [bool; 4], ata_magic: [bool; 4], ahci_ready: bool) -> u8 {
    if ata_ok[0] {
        return SRC_ATA_PSLAVE; // QEMU 冒烟谱金值位（全语义）
    }
    if ahci_ready {
        return SRC_AHCI; // 实机 SATA 域第二序
    }
    for i in 1..4 {
        if ata_ok[i] && ata_magic[i] {
            return ATA_SLOT_SRC[i]; // 实机 IDE 位（magic 闸）
        }
    }
    SRC_RAM // 兜底——文件面不降级
}

/// LFS1 超级块 magic 检查（LBA0 前 4 字节 = "LFS1"；pub(crate) ——
/// t239 语义核消费面）。
pub(crate) fn lfs1_magic_ok(b0: &[u8; BLOCK_SIZE]) -> bool {
    &b0[0..4] == b"LFS1"
}

/// MBR 签名检查（LBA0 偏移 510 = 0x55 / 511 = 0xAA——有主文件系统；
/// pub(crate)——t239 语义核消费面）。
pub(crate) fn mbr_signed(b0: &[u8; BLOCK_SIZE]) -> bool {
    b0[510] == 0x55 && b0[511] == 0xAA
}

/// 探测数据盘（多源探测链——M81-①）；返回是否就绪（ramdisk 兜底域
/// 恒 true：文件面不降级）。
pub fn init(log: &mut DualLog) -> bool {
    // (A) ATA 四盘位 IDENTIFY 全谱（主通道锁内串行——QEMU 域 index 0
    //     命中即固化返回，后三位零轮询；实机域四位全谱 + magic 闸）。
    let mut ata_ok = [false; 4];
    let mut sectors = [0u64; 4];
    {
        let _g = DATA_LOCK.lock();
        for (i, disk) in ATA_SLOTS.iter().enumerate() {
            // QEMU 快径短路：primary-slave 命中后不再 identify 后三位
            // （t24/ring3 时序敏感自检的前置纪律——同谱时序零扰动）。
            if i > 0 && ata_ok[0] {
                break;
            }
            if let Ok(words) = disk.identify() {
                sectors[i] = u64::from(words[60]) | (u64::from(words[61]) << 16);
                if sectors[i] > 0 {
                    ata_ok[i] = true;
                }
            }
        }
    }
    // (B) AHCI 域（实机 SATA——bring-up + magic 闸）：仅当 QEMU 谱
    //     primary-slave 未命中时入域（命中域探测链第一序已定，AHCI
    //     检查零收益）；QEMU pc 无模型零开销快径（probe miss → None）。
    let mut ahci_ready = false;
    let mut ahci_sectors = 0u64;
    let mut ahci_note = "";
    if !ata_ok[0] {
        if let Some(frames) = crate::vmm::global_frames() {
            if let Some(dev) = crate::ahci::bring_up(frames) {
                let mut b0 = [0u8; BLOCK_SIZE];
                if crate::ahci::rw_block(0, false, &mut b0, frames) == Some(true)
                    && lfs1_magic_ok(&b0)
                {
                    ahci_ready = true;
                    ahci_sectors = u64::from(dev.sectors);
                } else {
                    ahci_note = " (LFS1 magic 无效——mkfs 可显式初始化该盘)";
                }
            }
        }
    }
    // (C) 探测链决策 + 源固化（magic 闸仅实机域——primary-slave 已
    //     命中域零额外读盘）。
    let mut ata_magic = [false; 4];
    if !ata_ok[0] {
        for i in 1..4 {
            if ata_ok[i] {
                // magic 闸：非从盘位读 LBA0 判 LFS1（读失败保守拒收）。
                let mut sector = [0u16; SECTOR_WORDS];
                let mut b0 = [0u8; BLOCK_SIZE];
                ata_magic[i] = {
                    let _g = DATA_LOCK.lock();
                    match ATA_SLOTS[i].read_sector(0, &mut sector) {
                        Ok(()) => {
                            sector_into_block(&sector, &mut b0);
                            lfs1_magic_ok(&b0)
                        }
                        Err(_) => false,
                    }
                };
            }
        }
    }
    let src = probe_chain(ata_ok, ata_magic, ahci_ready);
    let _ = writeln!(
        log,
        "block: probe chain ata={:?} ahci={} src={}",
        ata_ok,
        ahci_ready,
        source_name(src)
    );
    match src {
        SRC_ATA_PSLAVE | SRC_ATA_PMASTER | SRC_ATA_SSSLAVE | SRC_ATA_SMASTER => {
            // 源编码 → 盘位 index（ATA_SLOT_SRC 反查——首位命中单源）。
            let idx = ATA_SLOT_SRC.iter().position(|&s| s == src).unwrap_or(0);
            SECTORS.store(sectors[idx], Ordering::Release);
            SOURCE.store(src, Ordering::Release);
            let _ = writeln!(
                log,
                "block: ata identify ok sectors={} ({}) @{}",
                sectors[idx],
                sectors[idx] * 512 / 1024,
                source_name(src)
            );
            if src != SRC_ATA_PSLAVE {
                let _ = writeln!(log, "block: real-hw lane (LFS1 magic gate passed)");
            }
            true
        }
        SRC_AHCI => {
            SECTORS.store(ahci_sectors, Ordering::Release);
            SOURCE.store(SRC_AHCI, Ordering::Release);
            let _ = writeln!(
                log,
                "block: ahci identify ok sectors={} ({} KiB) port0-magic-pass",
                ahci_sectors,
                ahci_sectors * 512 / 1024
            );
            true
        }
        _ => {
            // ramdisk 兜底——文件面不降级（非持久域用户可见语义）。
            SECTORS.store(RAM_BLOCKS, Ordering::Release);
            SOURCE.store(SRC_RAM, Ordering::Release);
            let _ = writeln!(
                log,
                "block: ramdisk fallback blocks={} persist=0 (无真盘域——mkfs 可初始化 AHCI 盘{})",
                RAM_BLOCKS, ahci_note
            );
            true
        }
    }
}

/// 数据盘就绪态（sys_mount fs_type=1 的前置判定；ramdisk 兜底后恒 true
/// ——探测未跑域（SECTORS=0）仍按旧谱拒收）。
pub fn ready() -> bool {
    SECTORS.load(Ordering::Acquire) > 0
}

/// mkfs 显式初始化域（M81-①——shell `mkfs` 消费面）：AHCI 盘 format_or_open
/// 全语义（MBR 保护闸：有主盘拒收）。返回 (是否成功, 回显行)。
pub fn mkfs_real_disk() -> Result<&'static str, &'static str> {
    let Some(frames) = crate::vmm::global_frames() else {
        return Err("mkfs: no frame allocator");
    };
    let dev = match crate::ahci::bring_up(frames) {
        Some(d) => d,
        None => return Err("mkfs: no ahci disk (QEMU 域请用 primary-slave 全语义)"),
    };
    // MBR 保护闸（有主文件系统拒收——实机数据保护）。
    let mut b0 = [0u8; BLOCK_SIZE];
    if crate::ahci::rw_block(0, false, &mut b0, frames) != Some(true) {
        return Err("mkfs: read LBA0 failed");
    }
    if lfs1_magic_ok(&b0) {
        return Ok("mkfs: LFS1 already present (idempotent mount)");
    }
    if mbr_signed(&b0) {
        return Err("mkfs: disk has MBR signature (data at risk, refused)");
    }
    // 全语义接管：源切 AHCI + 容量固化（ramdisk 域数据不迁移——记档）。
    SOURCE.store(SRC_AHCI, Ordering::Release);
    SECTORS.store(u64::from(dev.sectors), Ordering::Release);
    Ok("mkfs: ahci disk formatted (LFS1 persistent lane armed)")
}

/// ramdisk 实例惰性单建（首次读写分配 512 KiB 堆域——BSS 零增长）。
fn ram_disk() -> alloc::sync::Arc<bedrock::block::MemBlock> {
    let mut g = RAM_DISK.lock();
    g.get_or_insert_with(|| bedrock::block::MemBlock::arced(RAM_BLOCKS))
        .clone()
}

/// AtaError → BlockError 折叠（单一入口）。
fn fold(e: AtaError) -> BlockError {
    match e {
        AtaError::NoDevice => BlockError::NoDevice,
        _ => BlockError::Io,
    }
}

/// u16 扇区（256 × u16）→ u8 块（512 × u8，小端语义一致）零转换拷贝。
fn sector_into_block(sector: &[u16; SECTOR_WORDS], block: &mut [u8; BLOCK_SIZE]) {
    for (i, w) in sector.iter().enumerate() {
        block[i * 2] = *w as u8;
        block[i * 2 + 1] = (*w >> 8) as u8;
    }
}

/// u8 块 → u16 扇区（与上对偶）。
fn block_into_sector(block: &[u8; BLOCK_SIZE], sector: &mut [u16; SECTOR_WORDS]) {
    for (i, w) in sector.iter_mut().enumerate() {
        *w = u16::from(block[i * 2]) | (u16::from(block[i * 2 + 1]) << 8);
    }
}

/// ATA 单块读写（盘位源分派——通道锁内聚）。
fn ata_rw(
    slot: usize,
    index: u64,
    block: &mut [u8; BLOCK_SIZE],
    write: bool,
) -> Result<(), BlockError> {
    if index > LBA28_MAX {
        return Err(BlockError::OutOfRange);
    }
    let disk = ATA_SLOTS[slot];
    let _g = DATA_LOCK.lock();
    if write {
        let mut sector = [0u16; SECTOR_WORDS];
        block_into_sector(block, &mut sector);
        disk.write_sector(index as u32, &sector).map_err(fold)
    } else {
        let mut sector = [0u16; SECTOR_WORDS];
        disk.read_sector(index as u32, &mut sector).map_err(fold)?;
        sector_into_block(&sector, block);
        Ok(())
    }
}

impl BlockDevice for DataBlock {
    fn read_block(&self, index: u64, dst: &mut [u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        match SOURCE.load(Ordering::Acquire) {
            s if s == SRC_AHCI => {
                let Some(frames) = crate::vmm::global_frames() else {
                    return Err(BlockError::NoDevice);
                };
                if crate::ahci::rw_block(index, false, dst, frames) == Some(true) {
                    Ok(())
                } else {
                    Err(BlockError::Io)
                }
            }
            SRC_ATA_PSLAVE => ata_rw(0, index, dst, false),
            SRC_ATA_PMASTER => ata_rw(1, index, dst, false),
            SRC_ATA_SSSLAVE => ata_rw(2, index, dst, false),
            SRC_ATA_SMASTER => ata_rw(3, index, dst, false),
            _ => ram_disk().read_block(index, dst),
        }
    }

    fn write_block(&self, index: u64, src: &[u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        match SOURCE.load(Ordering::Acquire) {
            s if s == SRC_AHCI => {
                let Some(frames) = crate::vmm::global_frames() else {
                    return Err(BlockError::NoDevice);
                };
                // 读写共用帧缓冲——src 只读借用经拷贝进可变中间域。
                let mut buf = *src;
                if crate::ahci::rw_block(index, true, &mut buf, frames) == Some(true) {
                    Ok(())
                } else {
                    Err(BlockError::Io)
                }
            }
            SRC_ATA_PSLAVE => {
                let mut b = *src;
                ata_rw(0, index, &mut b, true)
            }
            SRC_ATA_PMASTER => {
                let mut b = *src;
                ata_rw(1, index, &mut b, true)
            }
            SRC_ATA_SSSLAVE => {
                let mut b = *src;
                ata_rw(2, index, &mut b, true)
            }
            SRC_ATA_SMASTER => {
                let mut b = *src;
                ata_rw(3, index, &mut b, true)
            }
            _ => ram_disk().write_block(index, src),
        }
    }

    /// 容量 = 探测固化值；未探测 → 0（空设备语义）。
    fn block_count(&self) -> u64 {
        SECTORS.load(Ordering::Acquire)
    }
}
