//! M82-VGPU 笔1：virtio-gpu 硬件加速通道（GPU 硬件队列窗口——承用户令
//! 「GPU 硬件加速窗口，virtio-gpu 通道：设备探测 + virtqueue 环 + 2D
//! 命令族（set scanout / transfer / flush）→ framebuffer 直通渲染」）。
//!
//! 谱系定位：M81-GPUDESK 命令管线（prism::gfx 软核批量执行）为退让基座；
//! 本模块 = 第二后端（virtio-gpu 2D 通道——host/GPU 侧硬件加速域）。
//! [`crate::vnet`] modern virtio 传输层同谱（PCI cap 四窗走查 + common
//! cfg 状态机 + split vring 装配 + 轮询收割——无中断面，e1k t165 纯
//! 轮询先例）；[`crate::e1k`] PCI 探针/幂等 bring_up 同谱。
//!
//! 双域判读（承用户令）：QEMU virtio-gpu 域可测（S8/boot-test 拓扑挂
//! `-device virtio-gpu-device`——pmodes[0] 几何断言）；TCG 无 virtio-gpu
//! 拓扑域 soft 退让（probe miss → 零注册 → deskgfx 走 M81 软核零扰动）。
//! 真机 GOP/VBE 兜底链 = 真机窗口批次挂账域（VBE 线性帧缓冲主显示通道
//! 恒为主通道——vgpu 为加速副通道）。
//!
//! framebuffer 直通：ATTACH_BACKING addr = VBE LFB 物理基址（零拷贝
//! ——设备 DMA 直读帧缓冲），TRANSFER_TO_HOST_2D 推 dirty 区，RESOURCE_
//! FLUSH 上屏。deskgfx 拍内 dirty 聚合（位域打包零 BSS 额外），
//! [`crate::deskgfx_frame`] 帧尾收口单 flush。

use alloc::boxed::Box;
use ostd::mm::frame::FrameAllocator;
use ostd::mm::page::{Entry, IdentityAccess, PageError, Walker};

// ---------------------------------------------------------------------------
// PCI 事实源（virtio 1.0 非 transitional——QEMU -device virtio-gpu-device）
// ---------------------------------------------------------------------------

/// virtio 供应商 ID。
const VIRTIO_VENDOR: u16 = 0x1AF4;
/// virtio-gpu modern 设备 ID（0x1040 基 + gpu=16——非 transitional，
/// modern-only 传输）。
const VIRTIO_DEV_GPU_MODERN: u16 = 0x1050;

/// virtio PCI 能力类型（vnet 同谱——vendor-specific cap 0x09 子类型）。
const CAP_COMMON: u8 = 1;
/// 通知窗。
const CAP_NOTIFY: u8 = 2;
/// ISR 窗（记录面——纯轮询谱不消费）。
#[allow(dead_code)]
const CAP_ISR: u8 = 3;
/// 设备配置窗（virtio-gpu config——events 域，v0 不消费）。
#[allow(dead_code)]
const CAP_DEVICE: u8 = 4;

/// 设备状态位（vnet 同谱）。
const S_ACK: u8 = 1;
const S_DRIVER: u8 = 2;
const S_DRIVER_OK: u8 = 4;
const S_FEAT_OK: u8 = 8;

/// VIRTIO_F_VERSION_1（virtio 1.0 必选——其余特性全弃，v0 最小驱动面）。
const F_VERSION_1: u32 = 1;

/// common config 窗寄存器偏移（virtio 1.0 §4.1.4.3——vnet 同谱）。
mod cc {
    /// 设备特性字选择（u32）。
    pub const DEV_FEAT_SEL: usize = 0x00;
    /// 设备特性字（u32）。
    pub const DEV_FEAT: usize = 0x04;
    /// 驱动特性字选择（u32）。
    pub const DRV_FEAT_SEL: usize = 0x08;
    /// 驱动特性字（u32）。
    pub const DRV_FEAT: usize = 0x0C;
    /// 设备状态（u8）。
    pub const STATUS: usize = 0x14;
    /// 队列选择（u16）。
    pub const Q_SELECT: usize = 0x16;
    /// 队列深度（u16）。
    pub const Q_SIZE: usize = 0x18;
    /// 队列使能（u16）。
    pub const Q_ENABLE: usize = 0x1C;
    /// 队列 notify 槽位（u16；kick 地址 = notify 基址 + 此值 × multiplier）。
    pub const Q_NOTIFY_OFF: usize = 0x1E;
    /// 队列 desc 表物理基址（u64）。
    pub const Q_DESC: usize = 0x20;
    /// 队列 avail 环物理基址（u64）。
    pub const Q_AVAIL: usize = 0x28;
    /// 队列 used 环物理基址（u64）。
    pub const Q_USED: usize = 0x30;
}

// ---------------------------------------------------------------------------
// virtio-gpu 协议事实源（Virtio GPU Device Specification §5.7）
// ---------------------------------------------------------------------------

/// 控制头（所有命令/响应共用前缀——24 B：
/// {type: u32, flags: u32, fence_id: u64, ctx_id: u32, _pad: u32}）。
const HDR_BYTES: usize = 24;

/// 命令：读显示拓扑（pmodes[16]）。
const CMD_GET_DISPLAY_INFO: u32 = 0x0100;
/// 命令：创建 2D 资源（spec 1.2 真值 0x0101——首割误用 0x0102〔=
/// RESOURCE_UNREF〕致资源永不创建、后续全族 ERR_INVALID_RESOURCE_ID）。
const CMD_RESOURCE_CREATE_2D: u32 = 0x0101;
/// 命令：scanout 绑定资源矩形。
const CMD_SET_SCANOUT: u32 = 0x0103;
/// 命令：资源矩形上屏（host/GPU 合成域）。
const CMD_RESOURCE_FLUSH: u32 = 0x0104;
/// 命令：backing 内存矩形推入资源（设备 DMA 读）。
const CMD_TRANSFER_TO_HOST_2D: u32 = 0x0105;
/// 命令：backing 内存绑定（addr/len 条目）。
const CMD_RESOURCE_ATTACH_BACKING: u32 = 0x0106;

/// 响应：无数据体成功（virtio-gpu spec 1.2 真值 0x1100——0x0200 为
/// 老草案值，首割误谱致 OK 响应被误判 err 实录）。
const RESP_OK_NODATA: u32 = 0x1100;
/// 响应：显示拓扑体成功（spec 1.2 真值 0x1101）。
const RESP_OK_DISPLAY_INFO: u32 = 0x1101;

/// 像素格式：B8G8R8A8_UNORM（host 字节序 32bpp——VBE 线性帧缓冲同构）。
const FORMAT_B8G8R8A8: u32 = 2;

/// GET_DISPLAY_INFO 响应体尺寸（pmodes[16] × 24 B + hdr）。
const RESP_DISPLAY_INFO_BYTES: usize = HDR_BYTES + 16 * 24;

/// 提交/收割轮询预算（TCG 量级兜底——vnet ARP_SPIN_BUDGET 同谱缩域：
/// 2D 命令响应微秒级，预算纯最坏兜底）。
const SPIN_BUDGET: u64 = 8_000_000;

// ---------------------------------------------------------------------------
// PCI 探针 + 能力走查（vnet 同谱——e1k pci_read/write 同源内嵌）
// ---------------------------------------------------------------------------

/// PCI type-1 配置空间双字读（CF8/CFC）。
fn pci_read_dword(bus: u8, dev: u8, func: u8, offset: u8) -> u32 {
    let addr = 0x8000_0000u32
        | (u32::from(bus)) << 16
        | (u32::from(dev)) << 11
        | (u32::from(func)) << 8
        | (u32::from(offset & 0xFC));
    ostd::hw::ports::write_u32(0xCF8, addr);
    ostd::hw::ports::read_u32(0xCFC)
}

/// PCI type-1 配置空间双字写。
fn pci_write_dword(bus: u8, dev: u8, func: u8, offset: u8, val: u32) {
    let addr = 0x8000_0000u32
        | (u32::from(bus)) << 16
        | (u32::from(dev)) << 11
        | (u32::from(func)) << 8
        | (u32::from(offset & 0xFC));
    ostd::hw::ports::write_u32(0xCF8, addr);
    ostd::hw::ports::write_u32(0xCFC, val);
}

/// 能力窗三元组（bar 基址 + 窗内偏移 + 长度）。
type CapWin = (u64, usize, usize);

/// 能力走查成果（common 必有；notify/isr/device 可缺——vnet 同谱）。
struct Caps {
    common: CapWin,
    notify: Option<CapWin>,
    notify_mult: u32,
    #[allow(dead_code)]
    isr: Option<CapWin>,
    #[allow(dead_code)]
    device: Option<CapWin>,
}

/// 能力表走查（vnet walk_caps 同谱——vndr=0x09 白名单 + 四型收集）。
/// fail-closed：common 缺失 → None。
fn walk_caps(dev: u8, bars: &[u32; 6]) -> Option<Caps> {
    let mut common = None;
    let mut notify = None;
    let mut notify_mult = 0u32;
    let mut isr = None;
    let mut device = None;
    let first = pci_read_dword(0, dev, 0, 0x34);
    let mut ptr = (first & 0xFF) as u8;
    let mut hops = 0;
    while ptr != 0 && hops < 48 {
        hops += 1;
        // cap 布局（virtio 1.0 §4.1.4.4）：vndr(0) next(1) len(2) cfg_type(3)
        // bar(4) idver(5) pad(6..8) offset(8..12) length(12..16)。
        let d0 = pci_read_dword(0, dev, 0, ptr);
        let d1 = pci_read_dword(0, dev, 0, ptr + 4);
        let d2 = pci_read_dword(0, dev, 0, ptr + 8);
        let d3 = pci_read_dword(0, dev, 0, ptr + 12);
        // notify cap 扩展域 notify_off_multiplier（cap 基址 +16）。
        let d4 = pci_read_dword(0, dev, 0, ptr + 16);
        let vndr = d0 & 0xFF;
        let ty = ((d0 >> 24) & 0xFF) as u8;
        let bar = d1 & 0xFF;
        let off = d2 as u64;
        let len = d3 as u64;
        ptr = ((d0 >> 8) & 0xFF) as u8;
        if vndr != 0x09 {
            continue; // 非 vendor-specific cap（MSI-X 等），跳过
        }
        if bar as usize >= 6 {
            continue;
        }
        let base = u64::from(bars[bar as usize] & 0xFFFF_FFF0);
        if base == 0 {
            continue;
        }
        let win = (base, off as usize, len as usize);
        match ty {
            CAP_COMMON => common = Some(win),
            CAP_NOTIFY => {
                notify = Some(win);
                notify_mult = d4;
            }
            CAP_ISR => isr = Some(win),
            CAP_DEVICE => device = Some(win),
            _ => {}
        }
    }
    if common.is_none() {
        // 排障实录：common cap 缺失（静默 None 域收口——M82 揭雷排障
        // 显形：hops + 四窗命中谱 + vendor cap 全清单 id/ty/bar）。
        crate::console::serial_log_bytes(b"vgpu: caps no-common (walk fail)");
    }
    Some(Caps {
        common: common?,
        notify,
        notify_mult,
        isr,
        device,
    })
}

/// 恒等映射一段物理窗进引导根（vnet/e1k map_window 同谱：Walker +
/// IdentityAccess + 帧分配器补中间表，4 KiB 逐页；PCI hole 段 PDPT 新
/// 分支域）。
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
// 驱动态（堆域惰性盒——BSS 零增长纪律：SpinLock<Option<Box<VgpuState>>
// 承载，deskgfx/DESKED_UNDO M80 同谱）
// ---------------------------------------------------------------------------

/// vgpu 全局驱动态。
pub struct VgpuState {
    /// notify 窗基址（kick 地址 = base + notify_off0 × mult）。
    notify_base: u64,
    notify_off0: u64,
    notify_mult: u32,
    /// ctrl vring 三表基址 + 深度 + 双游标。
    vq_desc: u64,
    vq_avail: u64,
    vq_used: u64,
    vq_num: u16,
    vq_next_idx: u16,
    vq_last_used: u16,
    /// 命令/响应缓冲物理基址（各 1 帧复用——同步单命令谱）。
    cmd_buf: u64,
    resp_buf: u64,
    /// 2D 资源登记（fb 直通资源恒 id 1）。
    resource_id: u32,
    /// 显示拓扑（GET_DISPLAY_INFO 读回——scanout 0 几何）。
    scanout_w: u32,
    scanout_h: u32,
    /// 命令收发账面（t245/e2e 判读锚）。
    pub submits: u64,
    pub ok_count: u64,
    pub err_count: u64,
}

/// 全局单例（堆域惰性盒——首武装拍分配；None = 未武装/软核退让谱）。
static VGPU: ostd::sync::SpinLock<Option<Box<VgpuState>>> = ostd::sync::SpinLock::new(None);

/// 武装在位判定（deskgfx 后端分流面 + 延后服务谱幂等闸）。
pub fn armed() -> bool {
    VGPU.lock().is_some()
}

// ---------------------------------------------------------------------------
// MMIO / 物理内存原语（volatile 单拍——x86 TSO 承载发布序；vnet 谱）
// ---------------------------------------------------------------------------

/// common cfg 窗 u8 读。
///
/// SAFETY: 前置——base 为 probe 成功映射窗；off < 窗界。
unsafe fn rd8(base: u64, off: usize) -> u8 {
    // SAFETY: 界内 1 B volatile 读（映射域自 bring-up 登记）。
    unsafe { core::ptr::read_volatile((base + off as u64) as *const u8) }
}

/// common cfg 窗 u8 写。
///
/// SAFETY: 同 [`rd8`]。
unsafe fn wr8(base: u64, off: usize, v: u8) {
    // SAFETY: 界内 1 B volatile 写。
    unsafe { core::ptr::write_volatile((base + off as u64) as *mut u8, v) }
}

/// common cfg 窗 u16 读。
///
/// SAFETY: 同 [`rd8`]。
unsafe fn rd16(base: u64, off: usize) -> u16 {
    // SAFETY: 界内 2 B volatile 读。
    unsafe { core::ptr::read_volatile((base + off as u64) as *const u16) }
}

/// common cfg 窗 u16 写。
///
/// SAFETY: 同 [`rd8`]。
unsafe fn wr16(base: u64, off: usize, v: u16) {
    // SAFETY: 界内 2 B volatile 写。
    unsafe { core::ptr::write_volatile((base + off as u64) as *mut u16, v) }
}

/// common cfg 窗 u32 读。
///
/// SAFETY: 同 [`rd8`]。
unsafe fn rd32(base: u64, off: usize) -> u32 {
    // SAFETY: 界内 4 B volatile 读。
    unsafe { core::ptr::read_volatile((base + off as u64) as *const u32) }
}

/// common cfg 窗 u32 写。
///
/// SAFETY: 同 [`rd8`]。
unsafe fn wr32(base: u64, off: usize, v: u32) {
    // SAFETY: 界内 4 B volatile 写。
    unsafe { core::ptr::write_volatile((base + off as u64) as *mut u32, v) }
}

/// common cfg 窗 u64 读。
///
/// SAFETY: 同 [`rd8`]（8 B 对齐域由寄存器偏移 0x20/0x28/0x30 保证）。
unsafe fn rd64(base: u64, off: usize) -> u64 {
    // SAFETY: 界内 8 B volatile 读。
    unsafe { core::ptr::read_volatile((base + off as u64) as *const u64) }
}

/// common cfg 窗 u64 写。
///
/// SAFETY: 同 [`rd64`]。
unsafe fn wr64(base: u64, off: usize, v: u64) {
    // SAFETY: 界内 8 B volatile 写。
    unsafe { core::ptr::write_volatile((base + off as u64) as *mut u64, v) }
}

/// 物理帧字节写（vnet poke 同谱——逐字节 volatile 单写）。
fn poke(base: u64, off: usize, bytes: &[u8]) {
    for (i, b) in bytes.iter().enumerate() {
        // SAFETY: 帧分配器单帧（恒等映射）+ 调用方界内（off+len ≤ 4096）。
        unsafe { core::ptr::write_volatile((base + off as u64 + i as u64) as *mut u8, *b) }
    }
}

/// 物理帧字节读（vnet drain_used 逐字段谱的通用化——逐字节 volatile）。
fn peek(base: u64, off: usize, len: usize, out: &mut [u8]) {
    for (i, slot) in out[..len].iter_mut().enumerate() {
        // SAFETY: 帧分配器单帧（恒等映射）+ 调用方界内。
        *slot = unsafe { core::ptr::read_volatile((base + off as u64 + i as u64) as *const u8) };
    }
}

// ---------------------------------------------------------------------------
// vring 原语（vnet set_desc/push_avail/kick/drain_used 同谱——split 布局）
// ---------------------------------------------------------------------------

/// desc 标志：设备可写（响应缓冲语义）。
const DFLAG_WRITE: u16 = 2;

/// desc 标志：链下一描述符（virtio 规范 VRING_DESC_F_NEXT = 1）。
const DFLAG_NEXT: u16 = 1;

/// desc 写（16 B 槽：addr/len/flags/next——next 域由调用方承载链语义）。
fn set_desc(s: &VgpuState, i: u16, addr: u64, len: u32, flags: u16, next: u16) {
    let d = s.vq_desc + 16 * u64::from(i);
    // SAFETY: desc 表物理基址自 bring-up 连续帧；i < vq_num 界内
    //（调用方：i ∈ {0,1}，vq_num ≥ 16）。
    unsafe {
        core::ptr::write_volatile(d as *mut u64, addr);
        core::ptr::write_volatile((d + 8) as *mut u32, len);
        core::ptr::write_volatile((d + 12) as *mut u16, flags);
        core::ptr::write_volatile((d + 14) as *mut u16, next);
    }
}

/// avail 环发布（vnet push_avail 同谱——环项先行 idx 后拍 + 游标自增）。
fn push_avail(s: &mut VgpuState, head: u16) {
    let slot = s.vq_avail + 4 + 2 * u64::from(s.vq_next_idx % s.vq_num);
    // SAFETY: avail 表自 bring-up 单帧；槽位 = next_idx % num 界内。
    unsafe {
        core::ptr::write_volatile(slot as *mut u16, head);
        core::ptr::write_volatile((s.vq_avail + 2) as *mut u16, s.vq_next_idx.wrapping_add(1));
    }
    s.vq_next_idx = s.vq_next_idx.wrapping_add(1);
}

/// 队列击发（vnet kick 同谱——notify 地址 = 基址 + notify_off × mult）。
fn kick(s: &VgpuState) {
    let addr = s.notify_base + s.notify_off0 * u64::from(s.notify_mult);
    // SAFETY: notify 窗自 cap 走查映射（span 已含 notify 段）。
    unsafe { core::ptr::write_volatile(addr as *mut u16, 0) } // queue index 0（ctrl vq）
}

/// used 环收割（vnet drain_used 同谱——影子游标推进，单完成项读回）。
fn reap_one(s: &mut VgpuState) -> Option<(u32, u32)> {
    // SAFETY: used 表自 bring-up 连续帧；idx/elem volatile 单读。
    let target = unsafe { core::ptr::read_volatile((s.vq_used + 2) as *const u16) };
    if s.vq_last_used == target {
        return None; // 空转拍（预算由调用方承载）
    }
    let e = s.vq_used + 4 + 8 * u64::from(s.vq_last_used % s.vq_num);
    // SAFETY: 完成项 8 B 逐字段 volatile 单读。
    let (id, len) = unsafe {
        (
            core::ptr::read_volatile(e as *const u32),
            core::ptr::read_volatile((e + 4) as *const u32),
        )
    };
    s.vq_last_used = s.vq_last_used.wrapping_add(1);
    Some((id, len))
}

// ---------------------------------------------------------------------------
// 命令提交（同步轮询谱——desc 双目链：cmd 设备读 + resp 设备写）
// ---------------------------------------------------------------------------

/// 同步命令提交：写命令体 → 双 desc 链（0 = cmd，1 = resp[WRITE]）→
/// avail 发布 + kick → used 收割预算轮询 → 响应头 type 读回。
/// 成功返回响应 type；超时/错误 None（fail-visible 记账）。
fn submit(s: &mut VgpuState, cmd_body: &[u8], resp_len: u32) -> Option<u32> {
    s.submits += 1;
    // 命令体落物理缓冲 + 响应区清零。
    poke(s.cmd_buf, 0, cmd_body);
    // 排障实录（M82 揭雷域）：命令体逐字节 hex 显形——设备读值错位
    // 对账（trace 设备读 ss 与内核写入谱逐位对齐定谳）。
    {
        let n = cmd_body.len().min(56);
        // 容量界：前缀 9 + n×3 ≤ 9 + 168 = 177 → 192 定容（M78 长度雷
        // 防御域——上界先算后写纪律）。
        let mut m = [0u8; 192];
        let pre = b"vgpu cmd:";
        m[..pre.len()].copy_from_slice(pre);
        let mut k = pre.len();
        for b in &cmd_body[..n] {
            m[k] = b' ';
            k += 1;
            let (hi, lo) = (b >> 4, b & 0xF);
            m[k] = if hi < 10 { b'0' + hi } else { b'a' + hi - 10 };
            m[k + 1] = if lo < 10 { b'0' + lo } else { b'a' + lo - 10 };
            k += 2;
        }
        crate::console::serial_log_bytes(&m[..k]);
    }
    // SAFETY: 响应帧单帧独占（write_zero 契约：恒等映射 + 8 B 倍长）。
    ostd::hw::phys::write_zero(s.resp_buf, 4096);
    // desc 链：0 = cmd（设备读 + NEXT 指向 1），1 = resp（设备写，链尾）。
    // M82 揭雷：缺 NEXT flag 时设备视 desc0 为独立命令——resp desc 不入
    // 链、响应缓冲永不落笔（type=0 恒 err 实录）。
    set_desc(s, 0, s.cmd_buf, cmd_body.len() as u32, DFLAG_NEXT, 1);
    set_desc(s, 1, s.resp_buf, resp_len, DFLAG_WRITE, 0);
    push_avail(s, 0);
    kick(s);
    // 收割预算轮询（TCG 量级兜底——vnet ARP_SPIN_BUDGET 同谱）。
    let mut spins = 0u64;
    while spins < SPIN_BUDGET {
        spins += 1;
        if let Some((id, _len)) = reap_one(s) {
            if id == 0 {
                let mut hdr = [0u8; 4];
                peek(s.resp_buf, 0, 4, &mut hdr);
                let ty = u32::from_le_bytes(hdr);
                if ty == RESP_OK_NODATA || ty == RESP_OK_DISPLAY_INFO {
                    s.ok_count += 1;
                } else {
                    s.err_count += 1;
                    // 排障实录：响应 type 原始 hex 显形（M82 揭雷域）。
                    // 排障 dump：响应头前 16 B 原始字节（hex 串 60 B 定容：
                    // 前缀 10 + 16×3(两 hex+空) + 余量——M78 长度雷防御域）。
                    let mut m = [0u8; 64];
                    let pre = b"vgpu dump:";
                    m[..pre.len()].copy_from_slice(pre);
                    let mut k = pre.len();
                    let mut raw = [0u8; 16];
                    peek(s.resp_buf, 0, 16, &mut raw);
                    for b in raw.iter() {
                        m[k] = b' ';
                        k += 1;
                        let hi = b >> 4;
                        let lo = b & 0xF;
                        m[k] = if hi < 10 { b'0' + hi } else { b'a' + hi - 10 };
                        m[k + 1] = if lo < 10 { b'0' + lo } else { b'a' + lo - 10 };
                        k += 2;
                    }
                    crate::console::serial_log_bytes(&m[..k]);
                }
                return Some(ty);
            }
        }
        ostd::hw::tsc::read(); // 预算节流域（vnet 同谱——非忙等语义锚）
    }
    s.err_count += 1;
    crate::console::serial_log_bytes(b"vgpu: submit timeout");
    None
}

/// 命令容器（定容 64 B——最大命令 TRANSFER_TO_HOST_2D 56 B 界内
/// 富余；M78 字面量长度雷同谱防御：越界即编译期拦截）。
const CMD_MAX: usize = 64;

/// 控制头打包（type 写入首 4 B，余零——fence/ctx v0 不消费）。
fn hdr(ty: u32) -> [u8; CMD_MAX] {
    let mut b = [0u8; CMD_MAX];
    b[..4].copy_from_slice(&ty.to_le_bytes());
    b
}

/// box 打包（r{x,y,width,height}——16 B）。
fn box_bytes(x: u32, y: u32, w: u32, h: u32) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[..4].copy_from_slice(&x.to_le_bytes());
    b[4..8].copy_from_slice(&y.to_le_bytes());
    b[8..12].copy_from_slice(&w.to_le_bytes());
    b[12..].copy_from_slice(&h.to_le_bytes());
    b
}

// ---------------------------------------------------------------------------
// 2D 命令族（五命令 + GET_DISPLAY_INFO——承用户令面）
// ---------------------------------------------------------------------------

/// GET_DISPLAY_INFO：读回 pmodes[0] 几何（scanout 0 域；hdr-only 命令）。
fn get_display_info(s: &mut VgpuState) -> Option<(u32, u32)> {
    let req = hdr(CMD_GET_DISPLAY_INFO);
    let ty = submit(s, &req[..HDR_BYTES], RESP_DISPLAY_INFO_BYTES as u32)?;
    if ty != RESP_OK_DISPLAY_INFO {
        return None;
    }
    // pmodes[0] 布局：{r: box(16) + enabled: u32 + flags: u32} = 24 B。
    let mut b = [0u8; 24];
    peek(s.resp_buf, HDR_BYTES, 24, &mut b);
    let w = u32::from_le_bytes([b[8], b[9], b[10], b[11]]);
    let h = u32::from_le_bytes([b[12], b[13], b[14], b[15]]);
    let enabled = u32::from_le_bytes([b[16], b[17], b[18], b[19]]);
    if enabled == 0 || w == 0 || h == 0 {
        return None;
    }
    Some((w, h))
}

/// RESOURCE_CREATE_2D：2D 资源登记（B8G8R8A8 + fb 几何）。
fn resource_create_2d(s: &mut VgpuState, resource_id: u32, w: u32, h: u32) -> Option<u32> {
    let mut req = hdr(CMD_RESOURCE_CREATE_2D);
    req[24..28].copy_from_slice(&resource_id.to_le_bytes());
    req[28..32].copy_from_slice(&FORMAT_B8G8R8A8.to_le_bytes());
    req[32..36].copy_from_slice(&w.to_le_bytes());
    req[36..40].copy_from_slice(&h.to_le_bytes());
    submit(s, &req[..40], HDR_BYTES as u32).filter(|t| *t == RESP_OK_NODATA)
}

/// RESOURCE_ATTACH_BACKING：backing 绑定（addr = fb 物理基址——零拷贝
/// 直通域）。
fn resource_attach_backing(
    s: &mut VgpuState,
    resource_id: u32,
    addr: u64,
    len: u32,
) -> Option<u32> {
    let mut req = hdr(CMD_RESOURCE_ATTACH_BACKING);
    req[24..28].copy_from_slice(&resource_id.to_le_bytes());
    req[28..32].copy_from_slice(&1u32.to_le_bytes()); // nr_entries = 1
                                                      // entry：addr u64 + length u32 + pad u32（cap 基 +32）。
    req[32..40].copy_from_slice(&addr.to_le_bytes());
    req[40..44].copy_from_slice(&len.to_le_bytes());
    submit(s, &req[..48], HDR_BYTES as u32).filter(|t| *t == RESP_OK_NODATA)
}

/// SET_SCANOUT：scanout 0 绑定资源全矩形。
/// 域序（M82 揭雷定谳——spec 1.2 / QEMU 10 头文件真值）：
/// `{hdr, r: rect, scanout_id, resource_id}`——**rect 在前**、id 双字在后；
/// 首割按老草案域序 `{hdr, scanout_id, resource_id, r}` 打包 → 设备把
/// r.width 读作 scanout_id（trace 实录 `id 1920, res 0x438` = 1920/1080
/// ← 我们的 r.width/r.height）、resource_id 读作 r.y（=1）→
/// `ERR_INVALID_SCANOUT_ID (0x1202)` 全谱实录。
fn set_scanout(s: &mut VgpuState, resource_id: u32, w: u32, h: u32) -> Option<u32> {
    let mut req = hdr(CMD_SET_SCANOUT);
    req[24..40].copy_from_slice(&box_bytes(0, 0, w, h)); // r（rect 先行）
    req[40..44].copy_from_slice(&0u32.to_le_bytes()); // scanout_id = 0
    req[44..48].copy_from_slice(&resource_id.to_le_bytes());
    submit(s, &req[..48], HDR_BYTES as u32).filter(|t| *t == RESP_OK_NODATA)
}

/// TRANSFER_TO_HOST_2D：backing → 资源矩形推入（设备 DMA 读 fb）。
fn transfer_to_host_2d(
    s: &mut VgpuState,
    resource_id: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
) -> Option<u32> {
    let mut req = hdr(CMD_TRANSFER_TO_HOST_2D);
    req[24..40].copy_from_slice(&box_bytes(x, y, w, h));
    // offset：backing 行首偏移（y × stride + x × 4——backing 单段整面）。
    let stride = u64::from(s.scanout_w) * 4;
    let offset = u64::from(y) * stride + u64::from(x) * 4;
    req[40..48].copy_from_slice(&offset.to_le_bytes());
    req[48..52].copy_from_slice(&resource_id.to_le_bytes());
    submit(s, &req[..56], HDR_BYTES as u32).filter(|t| *t == RESP_OK_NODATA)
}

/// RESOURCE_FLUSH：资源矩形上屏（host/GPU 合成域）。
fn resource_flush(
    s: &mut VgpuState,
    resource_id: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
) -> Option<u32> {
    let mut req = hdr(CMD_RESOURCE_FLUSH);
    req[24..40].copy_from_slice(&box_bytes(x, y, w, h));
    req[40..44].copy_from_slice(&resource_id.to_le_bytes());
    submit(s, &req[..48], HDR_BYTES as u32).filter(|t| *t == RESP_OK_NODATA)
}

// ---------------------------------------------------------------------------
// bring_up（幂等域——e1k bring_up 同谱）+ 桌面武装面
// ---------------------------------------------------------------------------

/// bring-up 成果（t245 断言域）。
pub struct VgpuDev {
    /// PCI 槽位。
    pub slot: u8,
    /// ctrl 队列深度。
    pub queue_size: u16,
    /// 终态设备状态（应 = 0x0F）。
    pub status: u8,
    /// scanout 0 几何。
    pub width: u32,
    pub height: u32,
    /// 2D 资源 id（fb 直通资源恒 1）。
    pub resource_id: u32,
}

/// 探测 virtio-gpu（bus 0 全扫）：vendor 0x1AF4 + device 0x1050。
/// miss 域诊断实录：vendor 命中槽位的 device id 逐槽串口显形（M82
/// 揭雷排障域——首割 device id 形态定谳后收编退役候选）。
fn probe() -> Option<(u8, [u32; 6])> {
    for dev in 0..32u8 {
        let id = pci_read_dword(0, dev, 0, 0x00);
        if id & 0xFFFF == 0xFFFF {
            continue; // 空槽
        }
        if id & 0xFFFF == u32::from(VIRTIO_VENDOR) {
            // 诊断实录：所有 virtio 槽位 device id 显形（排障域）。
            let mut msg = [0u8; 40];
            let pre = b"vgpu: scan dev=";
            msg[..pre.len()].copy_from_slice(pre);
            let mut k = pre.len();
            msg[k] = b'0' + dev / 10;
            msg[k + 1] = b'0' + dev % 10;
            k += 2;
            let d = b" id=0x";
            msg[k..k + d.len()].copy_from_slice(d);
            k += d.len();
            for b in (id >> 16).to_le_bytes() {
                msg[k] = if b >> 4 < 10 {
                    b'0' + (b >> 4)
                } else {
                    b'a' + (b >> 4) - 10
                };
                msg[k + 1] = if b & 0xF < 10 {
                    b'0' + (b & 0xF)
                } else {
                    b'a' + (b & 0xF) - 10
                };
                k += 2;
            }
            crate::console::serial_log_bytes(&msg[..k]);
            if id >> 16 == u32::from(VIRTIO_DEV_GPU_MODERN) {
                let mut bars = [0u32; 6];
                for (i, b) in bars.iter_mut().enumerate() {
                    *b = pci_read_dword(0, dev, 0, (0x10 + 4 * i) as u8);
                }
                return Some((dev, bars));
            }
        }
    }
    None
}

/// bring-up 全链（幂等——已武装直读登记面；probe miss → None = soft
/// 退让谱零扰动）：PCI 探针 → cap 四窗走查 → 状态机（ACK|DRIVER →
/// 特性 VERSION_1 → FEAT_OK → ctrl vq 装配 → DRIVER_OK）→
/// GET_DISPLAY_INFO → RESOURCE_CREATE_2D + ATTACH_BACKING(fb) +
/// SET_SCANOUT。
pub fn bring_up(frames: &FrameAllocator) -> Option<VgpuDev> {
    {
        let g = VGPU.lock();
        if let Some(s) = g.as_ref() {
            return Some(VgpuDev {
                slot: 0,
                queue_size: s.vq_num,
                status: 0x0F,
                width: s.scanout_w,
                height: s.scanout_h,
                resource_id: s.resource_id,
            });
        }
    }
    let (dev, bars) = probe()?;
    let caps = walk_caps(dev, &bars)?;
    crate::console::serial_log_bytes(b"vgpu: ms1 caps-ok");
    let (common_base, common_off, common_len) = caps.common;
    crate::console::serial_log_bytes(b"vgpu: ms0 probe-ok");
    // cap 窗合并映射（M82 揭雷：modern virtio 四 cap 同落一个 64-bit BAR
    // 的不同偏移——分段二次映射同物理页触发 Walker PageError〔已映射
    // 页重 map 拒收〕。合并谱：span 取各 cap 界上确界一次成窗）。
    let (n_bar, n_off) = match caps.notify {
        Some((b, off, _len)) => (b, off),
        None => return None, // modern 设备 notify 必有（fail-closed）
    };
    let span_end = (common_off + common_len).max(64).max(n_off + 8);
    let cc_span = (span_end + 4095) & !4095;
    map_window(frames, common_base, cc_span as u64).ok()?;
    crate::console::serial_log_bytes(b"vgpu: ms2 ccmap-ok");
    let cc_win = common_base + common_off as u64;
    // notify 段独立 BAR 域（罕见拓扑——QEMU 四 cap 同 BAR 恒走合并谱）。
    let notify_base = if n_bar == common_base {
        common_base + n_off as u64
    } else {
        map_window(frames, n_bar, (n_off + 8).max(4096) as u64).ok()?;
        n_bar + n_off as u64
    };
    // PCI 命令字：MEMORY SPACE + BUS MASTER（DMA 前提——vnet C2 揭雷同谱）。
    crate::console::serial_log_bytes(b"vgpu: ms3 notify-ok");
    let cmd = pci_read_dword(0, dev, 0, 0x04);
    pci_write_dword(0, dev, 0, 0x04, cmd | 0x0006);
    // ---- 状态机（vnet bring_up 同谱——每步读回验证 fail-closed） ----
    // SAFETY: cc_win 自 probe 映射窗（common cfg 界内偏移；下同）。
    unsafe {
        wr8(cc_win, cc::STATUS, 0); // 复位遗态
        wr8(cc_win, cc::STATUS, S_ACK | S_DRIVER);
        // 特性协商：VERSION_1 only（低字；高字全弃）。
        wr32(cc_win, cc::DEV_FEAT_SEL, 0);
        let _dev_lo = rd32(cc_win, cc::DEV_FEAT);
        wr32(cc_win, cc::DRV_FEAT_SEL, 0);
        wr32(cc_win, cc::DRV_FEAT, F_VERSION_1);
        wr32(cc_win, cc::DRV_FEAT_SEL, 1);
        wr32(cc_win, cc::DRV_FEAT, 0);
        wr8(cc_win, cc::STATUS, S_ACK | S_DRIVER | S_FEAT_OK);
        if rd8(cc_win, cc::STATUS) & S_FEAT_OK == 0 {
            crate::console::serial_log_bytes(b"vgpu: feat-ok miss");
            return None;
        }
        // ---- ctrl vq 装配（queue 0——split 布局，vnet setup_queue 同谱）----
        wr16(cc_win, cc::Q_SELECT, 0);
        let n = rd16(cc_win, cc::Q_SIZE);
        if n == 0 || n > 4096 {
            crate::console::serial_log_bytes(b"vgpu: bad qsize");
            return None;
        }
        let notify_off = rd16(cc_win, cc::Q_NOTIFY_OFF);
        let nu = u64::from(n);
        let desc = alloc_contig(frames, (nu * 16).div_ceil(4096) as usize)?;
        let avail = frames.alloc()?;
        let used = alloc_contig(frames, ((4 + nu * 8 + 2).div_ceil(4096)) as usize)?;
        // 帧内清零（alloc 不保证零页——三表 flags/idx/desc flag 域零起步）。
        let desc_frames = (nu * 16).div_ceil(4096);
        let used_frames = (4 + nu * 8 + 2).div_ceil(4096);
        for i in 0..desc_frames {
            ostd::hw::phys::write_zero(desc + i * 4096, 4096);
        }
        ostd::hw::phys::write_zero(avail, 4096);
        for i in 0..used_frames {
            ostd::hw::phys::write_zero(used + i * 4096, 4096);
        }
        wr64(cc_win, cc::Q_DESC, desc);
        wr64(cc_win, cc::Q_AVAIL, avail);
        wr64(cc_win, cc::Q_USED, used);
        wr16(cc_win, cc::Q_ENABLE, 1);
        // 编程对账面（vnet rb-mismatch 同谱——设备实收 ≠ 本地基址即破）。
        wr16(cc_win, cc::Q_SELECT, 0);
        if rd64(cc_win, cc::Q_DESC) != desc
            || rd64(cc_win, cc::Q_AVAIL) != avail
            || rd64(cc_win, cc::Q_USED) != used
        {
            crate::console::serial_log_bytes(b"vgpu: vring rb-mismatch");
            return None;
        }
        // 命令/响应缓冲（各 1 帧复用）。
        let cmd_buf = frames.alloc()?;
        let resp_buf = frames.alloc()?;
        // 排障实录：五帧物理基址（重叠检查域——M82 揭雷）。
        {
            let mut m = [0u8; 128]; // 五段 hex(16×5) + 前缀 13 + 分隔 4 = 97 → 128 定容（M78 长度雷防雷实录）
            let pre = b"vgpu frames d=";
            m[..pre.len()].copy_from_slice(pre);
            let mut k = pre.len();
            k += put_hex64(&mut m[k..], desc);
            m[k] = b' ';
            k += 1;
            m[k] = b'a';
            k += 1;
            k += put_hex64(&mut m[k..], avail);
            m[k] = b' ';
            k += 1;
            m[k] = b'u';
            k += 1;
            k += put_hex64(&mut m[k..], used);
            m[k] = b' ';
            k += 1;
            m[k] = b'c';
            k += 1;
            k += put_hex64(&mut m[k..], cmd_buf);
            m[k] = b' ';
            k += 1;
            m[k] = b'r';
            k += 1;
            k += put_hex64(&mut m[k..], resp_buf);
            crate::console::serial_log_bytes(&m[..k]);
        }
        // DRIVER_OK（队列装配后）。
        crate::console::serial_log_bytes(b"vgpu: ms4 vq-ok");
        wr8(
            cc_win,
            cc::STATUS,
            S_ACK | S_DRIVER | S_FEAT_OK | S_DRIVER_OK,
        );
        let status = rd8(cc_win, cc::STATUS);
        if status != 0x0F {
            crate::console::serial_log_bytes(b"vgpu: status != 0x0F");
            return None;
        }
        // 状态登记（堆域惰性盒）。
        let mut g = VGPU.lock();
        *g = Some(Box::new(VgpuState {
            notify_base,
            notify_off0: u64::from(notify_off),
            notify_mult: caps.notify_mult,
            vq_desc: desc,
            vq_avail: avail,
            vq_used: used,
            vq_num: n,
            vq_next_idx: 0,
            vq_last_used: 0,
            cmd_buf,
            resp_buf,
            resource_id: 1,
            scanout_w: 0,
            scanout_h: 0,
            submits: 0,
            ok_count: 0,
            err_count: 0,
        }));
    }
    // ---- 2D 通道武装：fb 直通三件套 ----
    let fb = crate::fb::fb_base();
    if fb == 0 {
        crate::console::serial_log_bytes(b"vgpu: fb not mapped");
        return None;
    }
    crate::console::serial_log_bytes(b"vgpu: ms5 drvok");
    let (w, h, vq_num) = {
        let mut g = VGPU.lock();
        let s = g.as_mut()?;
        let (w, h) = get_display_info(s)?;
        s.scanout_w = w;
        s.scanout_h = h;
        // scanout 几何原子缓存发布（dirty_union 屏域裁剪消费域——
        // 先于 set_scanout 成功面发布：失败路径 SCANOUT_WH 保持 0 =
        // 脏聚合零入域，失败重入谱同栆零污染）。
        SCANOUT_WH.store(
            (u64::from(w) << 32) | u64::from(h),
            core::sync::atomic::Ordering::Relaxed,
        );
        let rid = s.resource_id;
        let fb_len = u32::try_from(u64::from(w) * u64::from(h) * 4).unwrap_or(u32::MAX);
        resource_create_2d(s, rid, w, h)?;
        resource_attach_backing(s, rid, fb, fb_len)?;
        set_scanout(s, rid, w, h)?;
        (w, h, s.vq_num)
    };
    Some(VgpuDev {
        slot: dev,
        queue_size: vq_num,
        status: 0x0F,
        width: w,
        height: h,
        resource_id: 1,
    })
}

// ---------------------------------------------------------------------------
// dirty 聚合（deskgfx 拍内 union——位域打包 AtomicU64 零 BSS 额外）
// ---------------------------------------------------------------------------

/// dirty 矩形位域：bit60 active 旗 + min_x(15) | min_y(15) | max_x(15) |
/// max_y(15)（32767 像素域——1920×1080 界内富余）。
static DIRTY: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// scanout 几何原子缓存（`w<<32 | h`——bring_up 尾单次写入；dirty_union
/// 零锁读消费域）。
static SCANOUT_WH: core::sync::atomic::AtomicU64 =
    core::sync::atomic::AtomicU64::new(0);

/// dirty 聚合（deskgfx_fill/blend 拍内——union 矩形扩展；负/零尺寸
/// 零动作；**屏域裁剪**〔M82 揭雷根修：t244 polish-ios 屏域外
/// fill(4000,4000,8,8) clip 计账臂裸聚合入域 → t245 2D 段包围盒
/// 4008×4008 越界 → transfer rect 0x1205 ERR_INVALID_PARAMETER 实录
/// ——屏外矩形整块丢弃、跨界矩形 clamp 到 scanout 界〕；未武装域
/// SCANOUT_WH=0 零聚合（flush 侧恒空转——聚合面等价省略）。
pub fn dirty_union(x: i32, y: i32, w: i32, h: i32) {
    if w <= 0 || h <= 0 {
        return;
    }
    let wh = SCANOUT_WH.load(core::sync::atomic::Ordering::Relaxed);
    if wh == 0 {
        return; // 未武装域零聚合（软核退让谱——flush 恒空转）
    }
    let sw = (wh >> 32) as i32;
    let sh = (wh & 0xFFFF_FFFF) as i32;
    let x0 = x.max(0);
    let y0 = y.max(0);
    if x0 >= sw || y0 >= sh {
        return; // 屏域外整块丢弃（clip 域不同步镜像）
    }
    let x1 = (x + w).clamp(0, sw);
    let y1 = (y + h).clamp(0, sh);
    let (x0, y0, x1, y1) = (x0 as u64, y0 as u64, x1 as u64, y1 as u64);
    loop {
        let cur = DIRTY.load(core::sync::atomic::Ordering::Relaxed);
        let next = if cur >> 60 == 0 {
            // 首拍：min = (x0,y0)，max = (x1,y1)。
            (1u64 << 60) | (y1 << 45) | (x1 << 30) | (y0 << 15) | x0
        } else {
            let cx0 = cur & 0x7FFF;
            let cy0 = (cur >> 15) & 0x7FFF;
            let cx1 = (cur >> 30) & 0x7FFF;
            let cy1 = (cur >> 45) & 0x7FFF;
            (1u64 << 60)
                | (cy1.max(y1) << 45)
                | (cx1.max(x1) << 30)
                | (cy0.min(y0) << 15)
                | cx0.min(x0)
        };
        if DIRTY
            .compare_exchange_weak(
                cur,
                next,
                core::sync::atomic::Ordering::Relaxed,
                core::sync::atomic::Ordering::Relaxed,
            )
            .is_ok()
        {
            return;
        }
    }
}

/// 帧尾收口：dirty 矩形 TRANSFER_TO_HOST_2D + RESOURCE_FLUSH（deskgfx_
/// frame 消费——单拍双命令；无 dirty/未武装零动作）。
pub fn flush_dirty() -> bool {
    let cur = DIRTY.swap(0, core::sync::atomic::Ordering::Relaxed);
    if cur >> 60 == 0 {
        return false; // 静息帧零收口
    }
    let x = (cur & 0x7FFF) as u32;
    let y = ((cur >> 15) & 0x7FFF) as u32;
    let x1 = ((cur >> 30) & 0x7FFF) as u32;
    let y1 = ((cur >> 45) & 0x7FFF) as u32;
    // 防御纵深（M82 揭雷城防谱）：解出矩形 clamp 到 scanout 界——
    // 聚合侧裁剪失漏时此处兕底，确保 transfer/flush rect 恒界内。
    let wh = SCANOUT_WH.load(core::sync::atomic::Ordering::Relaxed);
    if wh == 0 {
        return false; // 未武装域（DIRTY 残余兑底谱）
    }
    let sw = (wh >> 32) as u32;
    let sh = (wh & 0xFFFF_FFFF) as u32;
    let x = x.min(sw);
    let y = y.min(sh);
    let w = x1.saturating_sub(x).min(sw.saturating_sub(x));
    let h = y1.saturating_sub(y).min(sh.saturating_sub(y));
    if w == 0 || h == 0 {
        return false; // clamp 后空矩形（屏外残余谱）
    }
    let mut g = VGPU.lock();
    let Some(s) = g.as_mut() else {
        return false;
    };
    let rid = s.resource_id;
    transfer_to_host_2d(s, rid, x, y, w, h).is_some()
        && resource_flush(s, rid, x, y, w, h).is_some()
}

/// 账面快照（t245/GPUDESK 证据行消费：submits/ok/err 三元）。
pub fn stats() -> (u64, u64, u64) {
    let g = VGPU.lock();
    match g.as_ref() {
        Some(s) => (s.submits, s.ok_count, s.err_count),
        None => (0, 0, 0),
    }
}

/// scanout 几何读面（t245 判读）。
pub fn scanout() -> Option<(u32, u32)> {
    let g = VGPU.lock();
    let s = g.as_ref()?;
    Some((s.scanout_w, s.scanout_h))
}

/// 排障域：u64 → 8 hex 字符（M82-VGPU 揭雷辅助——16 字符防歧义截半）。
fn put_hex64(out: &mut [u8], v: u64) -> usize {
    for (i, slot) in out[..16].iter_mut().enumerate() {
        let nib = ((v >> (60 - i * 4)) & 0xF) as u8;
        *slot = if nib < 10 {
            b'0' + nib
        } else {
            b'a' + nib - 10
        };
    }
    16
}

// ---------------------------------------------------------------------------
// 连续物理帧申请（vnet alloc_contig 同谱内嵌）
// ---------------------------------------------------------------------------

fn alloc_contig(frames: &FrameAllocator, k: usize) -> Option<u64> {
    for _attempt in 0..8 {
        let mut got = [0u64; 4];
        let mut ok = true;
        for i in 0..k {
            match frames.alloc() {
                Some(f) if i == 0 => got[0] = f,
                Some(f) if got[i - 1].abs_diff(f) == 4096 => got[i] = f,
                Some(f) => {
                    frames.dealloc(f);
                    for &g in &got[..i] {
                        frames.dealloc(g);
                    }
                    ok = false;
                    break;
                }
                None => {
                    for &g in &got[..i] {
                        frames.dealloc(g);
                    }
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            let mut base = got[0];
            for &g in &got[1..k] {
                if g < base {
                    base = g;
                }
            }
            return Some(base);
        }
    }
    None
}
