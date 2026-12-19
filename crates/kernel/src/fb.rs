//! Lumina FB —— stdvga（bochs dispi）线性帧缓冲驱动面。
//!
//! M23-B 线：multiboot1 头未申请图形模式（flags 无 bit12），引导停在
//! 80×25 文本模式；本模块由 64 位内核直编 QEMU stdvga 的 VBE dispi
//! 寄存器（IO 0x1CE/0x1CF）设定 1920×1080@32bpp 线性模式（M28-R1 起
//! P3 目标分辨率；首帧 1024×768 时代见 v0.24.0），经 PCI 配置
//! 空间探测 00:02.0 的 BAR0 取 VRAM 物理基址，沿 LAPIC MMIO 同款惯例
//! （[`Walker`] + [`IdentityAccess`] + 帧分配器补中间表，见 `smp::pre_init`）
//! 恒等映射进引导根。合成语义由 mirror 驱动（损伤盒裁剪 + 逐像素上屏），
//! 首帧三帧面（全量 → 局部 → 跳帧）见 `main.rs` t67。
//!
//! 语境边界：LFB 恒等映射仅落引导根（kmain 自检段语境）；任务根的显示
//! 映射与用户态显示服务留 M24 组合器服务化时统一。图形模式切换后 VGA
//! 文本缓冲不再可见（写 0xB8xxx 仍为合法 VRAM 写、无内存风险），日志
//! 主通道为串口（DualLog 双写面不变）。
//!
//! unsafe 白名单说明（SPEC 第十七章）：本模块是「框架内核白名单模块」，
//! dispi 端口序、PCI 配置空间访问与 VRAM 裸写无法以 safe Rust 表达；
//! 端口 IO 一律经 [`ostd::hw::ports`] 白名单原语，VRAM 访问逐处携带
//! SAFETY 注释并做界内断言（像素坐标先钳制后寻址，无越界写路径）。

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use mirror::{DamageTracker, Rect};
use ostd::hw::control::read_cr3;
use ostd::hw::ports;
use ostd::mm::frame::FrameAllocator;
use ostd::mm::page::{Entry, IdentityAccess, PageError, Walker};
use ostd::sync::SpinLock;

/// dispi 索引寄存器端口（bochs VBE 接口）。
const DISPI_INDEX: u16 = 0x1CE;
/// dispi 数据寄存器端口。
const DISPI_DATA: u16 = 0x1CF;

/// PCI type-1 配置地址端口。
const PCI_ADDR_PORT: u16 = 0xCF8;
/// PCI type-1 配置数据端口。
const PCI_DATA_PORT: u16 = 0xCFC;

/// 首帧分辨率：宽（像素）。
/// 1080p（P3 显示栈闭环目标域，M28-R1）。
pub const WIDTH: u32 = 1920;
/// 首帧分辨率：高（像素）。
pub const HEIGHT: u32 = 1080;

/// 运行时屏宽读面（M69b 屏幕自适应——bring_up 登记后的几何单一
/// 事实源；未上电域回退 [`WIDTH`] 默认值）。face/waycomp/pmwin 消费
/// 域统一经本口取值：QEMU 参考域恒等默认（dispi 车道定谱），
/// VMware SVGA 域按固件模式自适应（见 [`bring_up_vmware`]）。
pub fn width() -> u32 {
    let v = FB_W.load(Ordering::Acquire);
    if v == 0 {
        WIDTH
    } else {
        v
    }
}

/// 运行时屏高读面（M69b——同 [`width`] 谱）。
pub fn height() -> u32 {
    let v = FB_H.load(Ordering::Acquire);
    if v == 0 {
        HEIGHT
    } else {
        v
    }
}

/// 运行时行距读面（M70——pitch 单一事实源；MB2 GOP 车道谱 pitch 可
/// 含对齐填充 ≠ w×4。未上电域回退 `width()×4` 恒等式——dispi/vmware
/// 车道即此谱，QEMU 参考域零扰动）。
pub fn stride() -> u32 {
    let v = FB_STRIDE.load(Ordering::Acquire);
    if v == 0 {
        width() * 4
    } else {
        v
    }
}

/// dispi 寄存器索引与使能位（bochs VBE DISPI 规范域）。
mod dispi {
    /// 实现版本号寄存器。
    pub const ID: u16 = 0;
    /// X 分辨率。
    pub const XRES: u16 = 1;
    /// Y 分辨率。
    pub const YRES: u16 = 2;
    /// 每像素位数。
    pub const BPP: u16 = 3;
    /// 使能寄存器。
    pub const ENABLE: u16 = 4;
    /// 虚拟宽度。
    pub const VIRT_WIDTH: u16 = 6;
    /// 虚拟高度。
    pub const VIRT_HEIGHT: u16 = 7;
    /// 视口 X 偏移。
    pub const X_OFFSET: u16 = 8;
    /// 视口 Y 偏移。
    pub const Y_OFFSET: u16 = 9;
    /// 使能位。
    pub const ENABLED: u16 = 0x01;
    /// 线性帧缓冲位。
    pub const LFB: u16 = 0x40;
    /// 不清屏位（保留 VRAM 既有内容）。
    pub const NO_CLEAR: u16 = 0x80;
    /// 最低实现版本（QEMU stdvga 实测报 0xB0C5）。
    pub const ID_MIN: u16 = 0xB0C0;
}

/// 探测结果：VRAM 物理基址 + dispi 实现版本（证据行取证域）。
pub struct Probe {
    /// VRAM 物理基址（PCI BAR0，QEMU stdvga 16 MiB 预取 MMIO）。
    pub vram_base: u64,
    /// dispi 实现版本寄存器值（≥ 0xB0C0）。
    pub dispi_id: u16,
}

/// dispi 寄存器写（索引→数据两拍）。
fn dispi_write(index: u16, value: u16) {
    ports::write_u16(DISPI_INDEX, index);
    ports::write_u16(DISPI_DATA, value);
}

/// dispi 寄存器读（索引→数据两拍）。
fn dispi_read(index: u16) -> u16 {
    ports::write_u16(DISPI_INDEX, index);
    ports::read_u16(DISPI_DATA)
}

/// PCI 配置空间双字读（type-1 机制：地址端口打包含使能位 + BDF + 偏移）。
fn pci_read_dword(bus: u8, dev: u8, func: u8, offset: u8) -> u32 {
    let addr = 0x8000_0000u32
        | (u32::from(bus)) << 16
        | (u32::from(dev)) << 11
        | (u32::from(func)) << 8
        | u32::from(offset & 0xFC);
    ports::write_u32(PCI_ADDR_PORT, addr);
    ports::read_u32(PCI_DATA_PORT)
}

/// 探测 stdvga（QEMU pc 机器 00:02.0）：PCI 标识 1234:1111 + dispi 版本。
///
/// fail-closed：任一标识不符返回 `None`（非 QEMU 参考环境不强行上屏）。
pub fn probe() -> Option<Probe> {
    let id = pci_read_dword(0, 2, 0, 0x00);
    if id & 0xFFFF != 0x1234 || id >> 16 != 0x1111 {
        return None;
    }
    let bar0 = pci_read_dword(0, 2, 0, 0x10);
    // 内存空间 BAR（bit0=0），基址域 mask 低 4 位标志；零基址拒绝。
    if bar0 & 0x1 != 0 {
        return None;
    }
    let base = u64::from(bar0 & 0xFFFF_FFF0);
    if base == 0 {
        return None;
    }
    let dispi_id = dispi_read(dispi::ID);
    if dispi_id < dispi::ID_MIN {
        return None;
    }
    Some(Probe {
        vram_base: base,
        dispi_id,
    })
}

/// 设定 32bpp 线性图形模式（先停 → 参数齐备 → 使能 LFB | NO_CLEAR；
/// 视口归零、虚拟尺寸等于物理尺寸——首帧不做平移滚动）。
pub fn set_mode(w: u16, h: u16) {
    dispi_write(dispi::ENABLE, 0);
    dispi_write(dispi::XRES, w);
    dispi_write(dispi::YRES, h);
    dispi_write(dispi::BPP, 32);
    dispi_write(dispi::VIRT_WIDTH, w);
    dispi_write(dispi::VIRT_HEIGHT, h);
    dispi_write(dispi::X_OFFSET, 0);
    dispi_write(dispi::Y_OFFSET, 0);
    dispi_write(dispi::ENABLE, dispi::ENABLED | dispi::LFB | dispi::NO_CLEAR);
}

/// 恒等映射 LFB 进引导根（LAPIC MMIO 同款惯例：[`Walker`] 配
/// [`IdentityAccess`]，帧分配器按需补中间表；4 KiB 页逐页映射——
/// 引导根低 1 GiB 为 2 MiB 大页恒等区且 M3 不拆页，LFB 落 PDPT[3]
/// 新分支（0xE0000000 段）无冲突，与 0xFEE00000 的 LAPIC 页同分支共存）。
pub fn map_lfb(frames: &FrameAllocator, phys: u64, bytes: u64) -> Result<(), PageError> {
    let boot_cr3 = read_cr3() & !0xFFF;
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

/// 上电三步：PCI/dispi 探测 → 32bpp 线性模式 → LFB 恒等映射。
/// 任一步失败返回 `None`（fail-closed；QEMU 参考环境恒有 stdvga）。
/// 成功返回（帧缓冲句柄，dispi 实现版本）——版本号供证据行取证。
/// 成功同时登记显示服务句柄（[`FB_BASE`] 族 statics）——Surface 表
/// 与 [`sys_fb_map`] 的数据源（M23-S1）。
pub fn bring_up(frames: &FrameAllocator) -> Option<(Framebuffer, u16)> {
    let p = probe()?;
    set_mode(WIDTH as u16, HEIGHT as u16);
    let bytes = u64::from(WIDTH) * u64::from(HEIGHT) * 4;
    map_lfb(frames, p.vram_base, bytes).ok()?;
    FB_BASE.store(p.vram_base, Ordering::Release);
    FB_W.store(WIDTH, Ordering::Release);
    FB_H.store(HEIGHT, Ordering::Release);
    // M70 车道登记面：stride = w×4 恒等谱 + dispi 源标签 + 映射预算。
    FB_STRIDE.store(WIDTH * 4, Ordering::Release);
    FB_BPP.store(32, Ordering::Release);
    FB_SRC.store(FbSource::StdVgaDispi.code(), Ordering::Release);
    FB_MAP_BYTES.store(bytes, Ordering::Release);
    Some((
        Framebuffer {
            base: p.vram_base,
            w: WIDTH,
            h: HEIGHT,
            stride: WIDTH * 4,
            bpp: 32,
        },
        p.dispi_id,
    ))
}

// ---- M69-VMSVGA：VMware SVGA II 适配域（实机显示修复批）----
//
// 病灶（承用户报障「桌面无法启动显示」）：[`probe`] 严格匹配 QEMU
// stdvga 的 PCI 1234:1111 + dispi 版本——VMware SVGA II（15ad:0405）
// 域恒 None → bring_up 失败 → 图形模式永不设定 → 桌面常驻域无屏可画
//（census 域 t66 FAIL 面 + stage/LFB 全链失效）。
// 本节补第二车道：PCI 总线 0 扫描 15ad:0405 → BAR0（VRAM MMIO）+
// BAR1（I/O 端口对）→ SVGA II 寄存器序列设 1920×1080@32bpp 直通帧
// 缓冲模式。端口谱系与 bochs dispi 无关（SVGA 索引/数据双端口 =
// BAR1 基 +0/+1，32 位 I/O）；寄存器号按 VMware SVGA II 规范
//（svga_reg.h 谱系）：ID=0/ENABLE=1/WIDTH=2/HEIGHT=3/MAX_WIDTH=4/
// MAX_HEIGHT=5/DEPTH=6/BITS_PER_PIXEL=7/RED_MASK=9/GREEN_MASK=10/
// BLUE_MASK=11/BYTES_PER_LINE=12/FB_START=13/VRAM_SIZE=15/
// CONFIG_DONE=20。直写帧缓冲语义：FIFO 零初始化（无加速命令面），
// ENABLE=1 + CONFIG_DONE=1 后 VRAM 写即扫描输出。QEMU `-vga vmware`
// 设备模型（vmsvga.c 同谱）与 VMware Workstation 同域——沙箱实测域。

/// VMware SVGA II PCI 标识：vendor 15ad / device 0405（SVGA3D 0710 域外
/// 挂账——仅直写帧缓冲面）。
const VMSVGA_VENDOR: u16 = 0x15AD;
const VMSVGA_DEVICE: u16 = 0x0405;
/// SVGA II 接口魔数：SVGA_MAGIC<<8 | 2 = 0x90000002。
const SVGA_ID_2: u32 = 0x9000_0002;

/// SVGA 寄存器索引（VMware SVGA II 规范域）。
mod svga {
    /// 实现版本寄存器（写 SVGA_ID_2 宣告驱动，读回一致 = 接口在场）。
    pub const ID: u32 = 0;
    /// 使能寄存器（0 = VGA 兼容态，1 = SVGA 态）。
    pub const ENABLE: u32 = 1;
    pub const WIDTH: u32 = 2;
    pub const HEIGHT: u32 = 3;
    pub const MAX_WIDTH: u32 = 4;
    pub const MAX_HEIGHT: u32 = 5;
    pub const DEPTH: u32 = 6;
    pub const BITS_PER_PIXEL: u32 = 7;
    pub const RED_MASK: u32 = 9;
    pub const GREEN_MASK: u32 = 10;
    pub const BLUE_MASK: u32 = 11;
    pub const BYTES_PER_LINE: u32 = 12;
    pub const FB_START: u32 = 13;
    pub const VRAM_SIZE: u32 = 15;
    pub const CONFIG_DONE: u32 = 20;
    /// 使能值（SVGA 态）。
    pub const ENABLED: u32 = 1;
}

/// VMware SVGA II 探测结果。
pub struct VmwareProbe {
    /// VRAM 物理基址（PCI BAR1，32 位内存 BAR——QEMU/实机双布局一致）。
    pub vram_base: u64,
    /// SVGA 寄存器 I/O 基址（I/O BAR 三梯：QEMU BAR0 / 实机 BAR2 /
    /// 传统基址 0x4560——索引端口 +0 / 数据端口 +1，见 [`probe_vmware`]）。
    pub io_base: u16,
}

/// SVGA 寄存器写（索引端口 → 数据端口两拍，32 位 I/O）。
fn svga_write(io_base: u16, index: u32, value: u32) {
    ports::write_u32(io_base, index);
    ports::write_u32(io_base + 1, value);
}

/// SVGA 寄存器读（索引端口 → 数据端口两拍，32 位 I/O）。
fn svga_read(io_base: u16, index: u32) -> u32 {
    ports::write_u32(io_base, index);
    ports::read_u32(io_base + 1)
}

/// 探测 VMware SVGA II（M70 实机 BAR 谱系双布局收口）：PCI 总线 0
/// 逐设备扫描 15ad:0405。
///
/// **双布局揭雷（M70 黑屏报障判因实锤）**：QEMU `-vga vmware` 域 =
/// BAR0 I/O 端口对 + BAR1 VRAM；VMware Workstation/ESX 实机域 =
/// BAR0 **MMIO**（寄存器 + FIFO）+ BAR1 VRAM + **BAR2 I/O 端口对**
///（SVGA II 规范谱系）。M69b 前谱仅认 QEMU 布局——实机 BAR0=MMIO
///（bit0=0 非零）恒 `return None` → 显示车道永不设定 → 实机全黑屏
///（QEMU 实测域无法显形的谱系盲区）。修法 = VRAM 恒取 BAR1（双布局
/// 一致）+ I/O 基址三梯：BAR0(I/O)【QEMU】→ BAR2(I/O)【实机】→
/// 传统基址 0x4560（SVGA_LEGACY_BASE 规范兼容域）。错梯由
/// [`bring_up_vmware`] ID 握手 fail-closed 兑底（读回不符即拒收）。
/// fail-closed：标识不符 / VRAM BAR 形状不符返回 None。
pub fn probe_vmware() -> Option<VmwareProbe> {
    for dev in 0..32u8 {
        let id = pci_read_dword(0, dev, 0, 0x00);
        if id == 0xFFFF_FFFF {
            continue; // 无设备（配置空间全 1）
        }
        if id & 0xFFFF != u32::from(VMSVGA_VENDOR) || id >> 16 != u32::from(VMSVGA_DEVICE) {
            continue;
        }
        let bar0 = pci_read_dword(0, dev, 0, 0x10);
        let bar1 = pci_read_dword(0, dev, 0, 0x14);
        let bar2 = pci_read_dword(0, dev, 0, 0x18);
        // BAR1 = VRAM（32 位内存 BAR：bit0=0 非 I/O、bit2=0 非 64 位；
        // bit1 预取位合法——双布局一致承载）。零基址拒收。
        if bar1 & 0x5 != 0 {
            return None;
        }
        let vram_base = u64::from(bar1 & 0xFFFF_FFF0);
        if vram_base == 0 {
            return None;
        }
        // I/O 基址三梯（M70）：BAR0 I/O（QEMU 布局）→ BAR2 I/O（实机
        // 布局）→ 传统基址 0x4560（规范兼容域——BAR 未指派谱）。
        let io_base = if bar0 & 0x1 == 1 {
            (bar0 & 0xFFFF_FFFC) as u16
        } else if bar2 & 0x1 == 1 {
            (bar2 & 0xFFFF_FFFC) as u16
        } else {
            0x4560
        };
        return Some(VmwareProbe { vram_base, io_base });
    }
    None
}

/// 自适应固件模式地板：宽/高下限（BIOS 临态拒收域）。
const FW_MIN_W: u32 = 800;
/// 自适应固件模式地板：高下限（文本域 720×400 / logo 域 640×480 拒收）。
const FW_MIN_H: u32 = 600;

/// VMware SVGA II 单段模式设定（停 → 几何 → 掩码 → FB 基址 → 起 →
/// 配置完成）。几何参数化（自适应目标几何消费）。
fn vmware_setmode(p: &VmwareProbe, w: u32, h: u32) {
    svga_write(p.io_base, svga::ENABLE, 0);
    svga_write(p.io_base, svga::WIDTH, w);
    svga_write(p.io_base, svga::HEIGHT, h);
    svga_write(p.io_base, svga::BITS_PER_PIXEL, 32);
    svga_write(p.io_base, svga::DEPTH, 24);
    svga_write(p.io_base, svga::RED_MASK, 0x00FF_0000);
    svga_write(p.io_base, svga::GREEN_MASK, 0x0000_FF00);
    svga_write(p.io_base, svga::BLUE_MASK, 0x0000_00FF);
    svga_write(p.io_base, svga::BYTES_PER_LINE, w * 4);
    // FB_START：写入 BAR0 基址（旧接口兼容），读回值承载设备侧解析的
    // 帧缓冲物理基址（读零回退 BAR0——防御面，[`fb_phys_vmware`] 消费）。
    svga_write(p.io_base, svga::FB_START, p.vram_base as u32);
    let _ = svga_read(p.io_base, svga::FB_START);
    svga_write(p.io_base, svga::ENABLE, svga::ENABLED);
    svga_write(p.io_base, svga::CONFIG_DONE, 1);
}

/// SVGA FB 物理基址解析（FB_START 读回值承载设备侧解析基址——读零
/// 回退 BAR0/VRAM 基址防御面）。
fn fb_phys_vmware(p: &VmwareProbe) -> u64 {
    let fb_read = svga_read(p.io_base, svga::FB_START);
    if fb_read == 0 {
        p.vram_base
    } else {
        u64::from(fb_read)
    }
}

/// VMware SVGA II 上电序列：ID 握手 → 能力闸（VRAM ≥ 8 MiB 映射窗预算 +
/// 设备最大几何覆盖目标分辨率）→ **固件模式读取（M69b 屏幕自适应）**
/// → 停 → 几何四件 + 掩码三件 → FB_START 写读回 → 起 → 配置完成 →
/// 设定回读对账（fail-closed：任一步不符即拒收——文本态维持可辨）。
/// 成功返回（帧缓冲句柄，SVGA 版本 2）并登记 [`FB_BASE`] 服务句柄
///（dispi 车道同款登记面）。
///
/// **几何自适应梯（M69b）**：固件当前模式优先——VMware 域固件在
/// 引导前已设的当前几何 = VM 显示尺寸代理（UEFI GOP 域 = 固件为
/// 控制台选定的真实显示几何；读 SVGA_REG_WIDTH/HEIGHT，位于任何
/// 几何写之前）。有效判据：≥ 800×600（地板拒收 BIOS 临态——文本域
/// 720×400 / logo 域 640×480 非真实尺寸信号；QEMU BIOS 域实测
/// fw=640×480/720×400 两谱均拒）+ ≤ 设备最大几何 + 帧预算 ≤
/// [`LFB_BYTES`]（stage 8 MiB 后备同谱闸）。缺席/越界回退默认 1080p。
///
/// **QEMU 域谱系（实测）**：BIOS 域（SeaBIOS）固件模式读 640×480
///（logo VBE 态）/720×400（文本态）——两谱均被地板拒收 → 恒回退
/// 1080p（QEMU 证据域与 M69 逐位同谱零扰动）；UEFI 域（OVMF GOP
/// ≥ 800×600）fw 命中 → 自适应几何采纳。**QEMU vmsvga 表面重建怪
/// 疕实录**：vmsvga_check_size 仅在新几何与当前控制台表面【不同】时
/// 才以 vram_ptr 重建表面——fw 恰等于初态表面的唯一怪癖域
///（640×480）恰被地板拒收，回退 1080p ≠ 初态表面 → 表面重建恒触发
///（直写 VRAM 上屏链路在环；BIOS 残影黑屏谱型不可达）。
pub fn bring_up_vmware(p: &VmwareProbe, frames: &FrameAllocator) -> Option<(Framebuffer, u16)> {
    // ID 握手：SVGA II 接口在场判（旧版 SVGA_ID_1/VGA 兼容域拒收——
    // 32bpp 直通几何仅 SVGA II 契约承载）。
    svga_write(p.io_base, svga::ID, SVGA_ID_2);
    if svga_read(p.io_base, svga::ID) != SVGA_ID_2 {
        return None;
    }
    let vram = svga_read(p.io_base, svga::VRAM_SIZE);
    let max_w = svga_read(p.io_base, svga::MAX_WIDTH);
    let max_h = svga_read(p.io_base, svga::MAX_HEIGHT);
    if u64::from(vram) < LFB_BYTES {
        return None;
    }
    // M69b 固件模式读取（任何几何写之前——当前模式 = 固件所设几何）。
    let fw_w = svga_read(p.io_base, svga::WIDTH);
    let fw_h = svga_read(p.io_base, svga::HEIGHT);
    let fw_ok = fw_w >= FW_MIN_W
        && fw_h >= FW_MIN_H
        && fw_w <= max_w
        && fw_h <= max_h
        && u64::from(fw_w) * u64::from(fw_h) * 4 <= LFB_BYTES;
    let (w, h) = if fw_ok { (fw_w, fw_h) } else { (WIDTH, HEIGHT) };
    if max_w < w || max_h < h {
        return None;
    }
    // 证据行（M69b）：vram/max 能力面 + fw 固件模式 + tgt 最终采纳几何。
    {
        let mut buf = [0u8; 112];
        let mut n = put(&mut buf, 0, b"LUMINA-FB-VMSVGA vram=");
        n = put_udec(&mut buf, n, u64::from(vram));
        n = put(&mut buf, n, b" max=");
        n = put_udec(&mut buf, n, u64::from(max_w));
        n = put(&mut buf, n, b"x");
        n = put_udec(&mut buf, n, u64::from(max_h));
        n = put(&mut buf, n, b" fw=");
        n = put_udec(&mut buf, n, u64::from(fw_w));
        n = put(&mut buf, n, b"x");
        n = put_udec(&mut buf, n, u64::from(fw_h));
        n = put(&mut buf, n, b" tgt=");
        n = put_udec(&mut buf, n, u64::from(w));
        n = put(&mut buf, n, b"x");
        n = put_udec(&mut buf, n, u64::from(h));
        n = put(&mut buf, n, b" src=");
        n = put(
            &mut buf,
            n,
            if fw_ok {
                b"fw-native"
            } else {
                b"default-1080p"
            },
        );
        crate::console::serial_log_bytes(&buf[..n]);
    }
    // 单段式 setmode（M69b：fw==初态表面的 QEMU 表面重建怪癖域已被
    // 地板拒收——回退 1080p ≠ 初态表面，表面重建恒触发；真机 SVGA II
    // 按编程几何扫描，无怪癖域）。
    vmware_setmode(p, w, h);
    let fb_phys = fb_phys_vmware(p);
    // 设定回读对账（fail-closed：设备未接受几何即拒收）。
    if svga_read(p.io_base, svga::WIDTH) != w
        || svga_read(p.io_base, svga::HEIGHT) != h
        || svga_read(p.io_base, svga::BITS_PER_PIXEL) != 32
    {
        return None;
    }
    // LFB 映射窗恒为 LFB_BYTES（8 MiB——QEMU 域恒等不变；自适应小屏
    // 域越可见区的用户态写落入 VRAM 余量无效应，零页故障面）。
    map_lfb(frames, fb_phys, LFB_BYTES).ok()?;
    FB_BASE.store(fb_phys, Ordering::Release);
    FB_W.store(w, Ordering::Release);
    FB_H.store(h, Ordering::Release);
    // M70 车道登记面：stride = w×4 恒等谱 + vmware 源标签 + 映射预算。
    FB_STRIDE.store(w * 4, Ordering::Release);
    FB_BPP.store(32, Ordering::Release);
    FB_SRC.store(FbSource::VmwareSvga2.code(), Ordering::Release);
    FB_MAP_BYTES.store(LFB_BYTES, Ordering::Release);
    Some((
        Framebuffer {
            base: fb_phys,
            w,
            h,
            stride: w * 4,
            bpp: 32,
        },
        0x0002, // SVGA 版本 2（证据域：与 dispi 0xB0Cx 谱系互斥可辨）
    ))
}

/// 显示 bring-up 源标签（M69 双车道取证面；M70 第三车道扩容）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FbSource {
    /// QEMU stdvga bochs dispi（PCI 1234:1111 + IO 0x1CE/0x1CF）。
    StdVgaDispi,
    /// VMware SVGA II（PCI 15ad:0405 + I/O 端口对三梯）。
    VmwareSvga2,
    /// MB2 引导器帧缓冲（M70 第三车道——GRUB EFI GOP/VBE tag 8 交接；
    /// 真机 UEFI 域主车道）。
    Mb2Gop,
}

impl FbSource {
    /// 证据行源名（t66/fastboot 证据域）。
    pub fn name(self) -> &'static str {
        match self {
            FbSource::StdVgaDispi => "stdvga-dispi",
            FbSource::VmwareSvga2 => "vmware-svga2",
            FbSource::Mb2Gop => "mb2-gop",
        }
    }

    /// 车道编码（FB_SRC static u8 域；0 保留 = 未上电）。
    fn code(self) -> u8 {
        match self {
            FbSource::StdVgaDispi => 1,
            FbSource::VmwareSvga2 => 2,
            FbSource::Mb2Gop => 3,
        }
    }

    /// 车道解码（[`fb_source`] 消费面；非法编码 = None 防御式拒收）。
    fn from_code(v: u8) -> Option<FbSource> {
        match v {
            1 => Some(FbSource::StdVgaDispi),
            2 => Some(FbSource::VmwareSvga2),
            3 => Some(FbSource::Mb2Gop),
            _ => None,
        }
    }
}

/// MB2 引导器帧缓冲上下文（M70 第三车道数据面——kmain MB2 域经
/// [`set_mb2_fb`] 登记，[`bring_up_chain`] 消费；MB1 域恒 None）。
static MB2_FB: SpinLock<Option<crate::multiboot2::Mb2Fb>> = SpinLock::new(None);

/// MB2 帧缓冲上下文登记（kmain 引导早期——任何 bring_up_chain 消费
/// 之前；重复登记后者胜）。
pub fn set_mb2_fb(f: crate::multiboot2::Mb2Fb) {
    *MB2_FB.lock() = Some(f);
}

/// MB2 帧缓冲车道字节预算上限（M70）：stage 画布容量闸 8192 页 ×
/// 4 KiB = 32 MiB（4K 域 3840×2160×4 ≈ 29.5 MiB 覆盖；越界模式
/// 拒收 fail-visible——5K+ GOP 模式实务域不可达，GRUB 菜单控制台模式
/// 恒远小于面板原生几何）。
const MB2_FB_MAX_BYTES: u64 = 32 * 1024 * 1024;

/// MB2 引导器帧缓冲第三车道（M70 黑屏收口主车道——真机 UEFI 域
/// GRUB GOP 已设图形模式而内核无车道消费 = 全黑屏病灶；本车道直绘
/// 固件祝福模式，不重编程显示〔GRUB 菜单已在该模式绘制 = 模式可用性
/// 由引导器在环自证〕）。采纳契约：type=2 RGB 直色 + bpp=32 + 掩码
/// 位序 xRGB（16/8/0——GOP 标准谱）+ 几何 sane + pitch 预算 ≤
/// 32 MiB。拒收谱面串口 fail-visible 显形（`LUMINA-FB-MB2 reject=`）。
fn bring_up_mb2(f: &crate::multiboot2::Mb2Fb, frames: &FrameAllocator) -> Option<Framebuffer> {
    let reject = |reason: &str| {
        let mut buf = [0u8; 96];
        let mut n = put(&mut buf, 0, b"LUMINA-FB-MB2 reject=");
        n = put(&mut buf, n, reason.as_bytes());
        n = put(&mut buf, n, b" type=");
        n = put_udec(&mut buf, n, u64::from(f.fb_type));
        n = put(&mut buf, n, b" bpp=");
        n = put_udec(&mut buf, n, u64::from(f.bpp));
        crate::console::serial_log_bytes(&buf[..n]);
    };
    // 采纳契约（M70 定谱）：type=1 RGB（MB2 规范常量——见 multiboot2.rs
    // 揭雷记档）+ **bpp = 32**（真机 GOP 恒 32bpp 谱）+ 掩码位序
    // xRGB（16/8/0）。24bpp 拒收回落（OVMF QemuVideoDxe VBE 24bpp
    // 沙盒谱——用户态 fbdev/waycomp 域 32bpp 帧布局契约破坏实录：
    // ISO EFI 域全谱 27 败件 + t159 挂死；内核侧 face 24bpp 渲染
    // 逐像素 PASS 证据已收〔m70_uefi_gop_verify 800x600x24 采纳轮〕
    // ——24bpp 用户态面挂账）。拒收 = 车道链回退 dispi/vmware 承载。
    if f.fb_type != 1 || f.bpp != 32 {
        reject("type-or-bpp");
        return None;
    }
    if f.r_pos != 16 || f.g_pos != 8 || f.b_pos != 0 {
        reject("mask-layout");
        return None;
    }
    if !(320..=8192).contains(&f.w) || !(200..=8192).contains(&f.h) {
        reject("geometry");
        return None;
    }
    let pitch = u64::from(f.pitch);
    let min_pitch = u64::from(f.w) * u64::from(f.bpp) / 8;
    // 32bpp 域 4 字节对齐闸（u32 单写谱）；24bpp 域逐字节写无对齐需求。
    let align_ok = f.bpp == 24 || pitch % 4 == 0;
    if pitch < min_pitch || !align_ok || pitch > (1 << 20) {
        reject("pitch");
        return None;
    }
    let budget = pitch * u64::from(f.h);
    if budget > MB2_FB_MAX_BYTES {
        reject("budget");
        return None;
    }
    if f.addr == 0 {
        reject("addr");
        return None;
    }
    let bytes = budget.next_multiple_of(4096);
    map_lfb(frames, f.addr, bytes).ok()?;
    FB_BASE.store(f.addr, Ordering::Release);
    FB_W.store(f.w, Ordering::Release);
    FB_H.store(f.h, Ordering::Release);
    FB_STRIDE.store(f.pitch, Ordering::Release);
    FB_BPP.store(u32::from(f.bpp), Ordering::Release);
    FB_SRC.store(FbSource::Mb2Gop.code(), Ordering::Release);
    FB_MAP_BYTES.store(bytes, Ordering::Release);
    // 采纳证据行（几何/基址/pitch 全谱显形——实机域黑屏判读锚点）。
    {
        let mut buf = [0u8; 128];
        let mut n = put(&mut buf, 0, b"LUMINA-FB-MB2 addr=");
        n = put_udec(&mut buf, n, f.addr);
        n = put(&mut buf, n, b" w=");
        n = put_udec(&mut buf, n, u64::from(f.w));
        n = put(&mut buf, n, b" h=");
        n = put_udec(&mut buf, n, u64::from(f.h));
        n = put(&mut buf, n, b" pitch=");
        n = put_udec(&mut buf, n, pitch);
        crate::console::serial_log_bytes(&buf[..n]);
    }
    Some(Framebuffer {
        base: f.addr,
        w: f.w,
        h: f.h,
        stride: f.pitch,
        bpp: u32::from(f.bpp),
    })
}

/// 显示 bring-up 链（M69 双车道 → M70 三车道）。序：**MB2 引导器帧
/// 缓冲优先**〔固件祝福模式——真机 UEFI 域主车道〕→ stdvga dispi
///〔QEMU 参考域——MB1/`-kernel` 恒无 MB2 上下文即本车道承载，行为
/// 与 M69 逐位同谱零回归〕→ VMware SVGA II〔实机/QEMU `-vga vmware`
/// 域——M70 实机 BAR 双布局收口〕。返回句柄 + 源标签（证据行取证域）。
pub fn bring_up_chain(frames: &FrameAllocator) -> Option<(Framebuffer, u16, FbSource)> {
    if let Some(f) = *MB2_FB.lock() {
        if let Some(fb) = bring_up_mb2(&f, frames) {
            return Some((fb, 0, FbSource::Mb2Gop));
        }
    }
    if let Some((fb, id)) = bring_up(frames) {
        return Some((fb, id, FbSource::StdVgaDispi));
    }
    let p = probe_vmware()?;
    let (fb, v) = bring_up_vmware(&p, frames)?;
    Some((fb, v, FbSource::VmwareSvga2))
}

// ---- M23-S2 文本渲染服务：8x16 位图字体 + SYS_FB_TEXT 主体 ----

/// 文本前景色（xRGB 白）。
const TEXT_FG: u32 = 0x00F0_F0F0;
/// 文本底色（黑）。
const TEXT_BG: u32 = 0x0000_0000;

/// 前景色读出（t70 探针对账面；保持单一事实源）。
pub fn text_fg_color() -> u32 {
    TEXT_FG
}
/// 字形单元宽/高（像素）。
const CELL_W: i64 = 8;
const CELL_H: i64 = 16;

/// 单帧缓冲句柄重建（FB_* 服务句柄 → [`Framebuffer`]；bring_up 登记
/// 后调用——stride = 运行时屏宽×4 恒等式，[`bring_up`]/[`bring_up_vmware`]
/// 构造同源〔M69b 自适应几何——QEMU 域与旧常量恒等〕）。
fn fb_handle() -> Option<Framebuffer> {
    let base = FB_BASE.load(Ordering::Acquire);
    if base == 0 {
        return None;
    }
    let w = FB_W.load(Ordering::Acquire);
    let h = FB_H.load(Ordering::Acquire);
    let s = FB_STRIDE.load(Ordering::Acquire);
    let b = FB_BPP.load(Ordering::Acquire);
    Some(Framebuffer {
        base,
        w,
        h,
        stride: if s == 0 { w * 4 } else { s },
        bpp: if b == 0 { 32 } else { b },
    })
}

/// 文本渲染核心：`s` 逐字符 8x16 单元直画（底黑整格 + 前景白位展开，
/// 越屏像素经 [`Framebuffer::px`] 静默裁剪）。可打印域 0x20..=0x7E
/// 之外的字节画空格（防御面——用户串不做编码假设）。返回前景像素
/// 总数（t70 计数面；空格串恒 0）。
fn draw_text(fb: &Framebuffer, x: i64, y: i64, s: &[u8]) -> u64 {
    let mut fg_px = 0u64;
    for (i, &c) in s.iter().enumerate() {
        let gx = x + i as i64 * CELL_W;
        let glyph = if (0x20..=0x7E).contains(&c) {
            &crate::font_gen::FONT8X16[(c as usize - 0x20) * 16..(c as usize - 0x20) * 16 + 16]
        } else {
            &crate::font_gen::FONT8X16[..16]
        };
        for row in 0..CELL_H {
            let bits = glyph[row as usize];
            for col in 0..CELL_W {
                let fg = bits & (0x80 >> col) != 0;
                if fg {
                    fg_px += 1;
                }
                let color = if fg { TEXT_FG } else { TEXT_BG };
                // SAFETY: px 内部做界内检查/越界丢弃（损伤裁剪语义）。
                fb.px((gx + col) as i32, (y + row) as i32, color);
            }
        }
    }
    fg_px
}

/// SYS_FB_TEXT 主体（M23-S2）：校验（设备/长度/用户串窗）→ 渲染 →
/// 证据行。返回实渲染字符数；无 fb → ENODEV(19)；len > 512 →
/// EINVAL(22)；串窗校验失败 → EFAULT(14)。
pub fn sys_fb_text(x: u64, y: u64, buf: u64, len: u64) -> u64 {
    const EFAULT: u64 = 14;
    const EINVAL: u64 = 22;
    const ENODEV: u64 = 19;
    if FB_BASE.load(Ordering::Acquire) == 0 {
        return ENODEV;
    }
    if len > 512 {
        return EINVAL;
    }
    if len == 0 {
        return 0;
    }
    let Some(s) = crate::syscall::validate_user_slice(buf, len) else {
        return EFAULT;
    };
    let Some(fb) = fb_handle() else {
        return ENODEV;
    };
    let chars = s.len() as u64;
    let fg_px = draw_text(&fb, x as i64, y as i64, s);
    // 证据行单调用交付
    let mut out = [0u8; 96];
    let mut n = put(&mut out, 0, b"LUMINA-FB-TEXT chars=");
    n = put_udec(&mut out, n, chars);
    n = put(&mut out, n, b" fg=");
    n = put_udec(&mut out, n, fg_px);
    n = put(&mut out, n, b" x=");
    n = put_i64(&mut out, n, x as i64);
    n = put(&mut out, n, b" y=");
    n = put_i64(&mut out, n, y as i64);
    crate::console::serial_log_bytes(&out[..n]);
    chars
}

/// 文本自检面（t70 断言域）：主串前景像素计数 + 空格串零前景 +
/// 'L' 首个前景位读回（表驱动探针——位坐标自字体表导出，读回断言
/// 像素级活体）。返回 (主串前景px, 空格串前景px, 探针色)。
pub fn text_selftest() -> Option<(u64, u64, u32)> {
    let fb = fb_handle()?;
    let main_fg = draw_text(&fb, 32, 40, b"LUMINA OS");
    let blank_fg = draw_text(&fb, 32, 80, b"    ");
    // 表驱动探针：'L'（表槽 0x4C-0x20=44）首个前景位（row,col）→
    // 屏坐标 (32+col, 40+row) 读回——若显存写通路破，读回 ≠ 前景色。
    let mut probe = 0u32;
    for (row, &bits) in crate::font_gen::FONT8X16[44 * 16..44 * 16 + 16]
        .iter()
        .enumerate()
    {
        if bits != 0 {
            let col = bits.leading_zeros() as i64; // MSB 起首前景列
            probe = fb.px_read((32 + col) as i32, (40 + row) as i32);
            break;
        }
    }
    Some((main_fg, blank_fg, probe))
}

// ---- M23-S1 显示服务面：Surface 表 + 任务根 LFB 映射 + 损伤屏障 ----

/// LFB 字节数（WIDTH × HEIGHT × 4 = 3 MiB；映射域与证据行共用）。
pub const LFB_BYTES: u64 = (WIDTH as u64) * (HEIGHT as u64) * 4;

/// 帧缓冲物理基址（0 = 未上电；bring_up 登记后只读）。
static FB_BASE: AtomicU64 = AtomicU64::new(0);
/// 屏宽/屏高（bring_up 登记后只读；sys_fb_sync 求交域）。
static FB_W: AtomicU32 = AtomicU32::new(0);
static FB_H: AtomicU32 = AtomicU32::new(0);
/// 帧缓冲行距 pitch（bring_up 登记后只读；M70 MB2 GOP 车道谱。0 =
/// 未上电——消费面 [`stride`] 回退 w×4 恒等式）。
static FB_STRIDE: AtomicU32 = AtomicU32::new(0);
/// 帧缓冲每像素位数（bring_up 登记后只读；M70 MB2 GOP 车道 24bpp
/// 采纳域——0/32 = 未上电或 32bpp 旧谱恒等）。
static FB_BPP: AtomicU32 = AtomicU32::new(0);
/// 显示车道源标签（M70——u8 编码 [`FbSource::code`]；0 = 未上电。
/// 桌面 face 信息行 / 取证行消费面）。
static FB_SRC: AtomicU8 = AtomicU8::new(0);
/// LFB 映射字节预算（bring_up 登记后只读；sys_fb_map 用户窗取
/// `max(LFB_BYTES, 本值)`——QEMU 1080p 域与既有 8 MiB 窗恒等，
/// M70 MB2 大几何域扩容承载）。
static FB_MAP_BYTES: AtomicU64 = AtomicU64::new(0);

/// 显示车道源读面（M70——bring_up 登记后非 None；桌面 face 信息行
/// `src=` 域消费：`fb::fb_source().map(|s| s.name())`）。
pub fn fb_source() -> Option<FbSource> {
    FbSource::from_code(FB_SRC.load(Ordering::Acquire))
}

/// LFB 物理基址读出（t101 (g) 成像对账面——fbdev 用户态直写 × 内核
/// 侧 VRAM 物理读回同源锚；bring_up 登记后非零，未上电 = 0）。
pub fn fb_base() -> u64 {
    FB_BASE.load(Ordering::Acquire)
}

/// Surface 表（v0 单面）：owner pid（`u64::MAX` = 未占用）。首请求者
/// 独占（CAS 登记），二次请求 → `EEXIST`——多任务 Surface 复用属
/// 后续里程碑（abi [`bedrock::abi::SYS_FB_MAP`] 契约同源）。
static SURFACE_OWNER: AtomicU64 = AtomicU64::new(u64::MAX);

/// Surface 表占用哨兵（空闲域）。
const SURFACE_FREE: u64 = u64::MAX;

/// Surface 生命周期释放面（M42-FBSVC2 常驻服务化前置修复）：任务终结
/// 路径消费——退出任务若为当前持有者（SURFACE_OWNER == pid）则单面
/// 登记回收到空闲域；非持有者零触碰（CAS 失败即返回 false，无副作用）。
///
/// **揭雷背景（如实登记）**：t101 一次性 fbdev 认领 Surface 后退出，
/// 无释放路径——SURFACE_OWNER 恒驻亡 pid，继任常驻服务 FB_MAP 必撞
/// EEXIST（单面 CAS 契约的终态卡死域）。释放职责挂任务终结清算窗
/// （[`crate::task::finish_and_switch_away`] revoke_all_handles 同窗
/// ——句柄/管道/Surface 三域同一清算点），持有者存续期语义不变。
pub fn surface_release_if_owner(pid: u64) -> bool {
    SURFACE_OWNER
        .compare_exchange(pid, SURFACE_FREE, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

// ---- M24-S1 损伤策略对账面：SYS_FB 帧损伤累计器 ----

/// SYS_FB 帧损伤累计器（M24-S1）：ring3 每笔 SYS_FB_SYNC 的交盒经
/// mirror [`DamageTracker`] 细则策略（矩形并集合并 / 上限 16 翻转全帧 /
/// 指针 16px 粒度——指针面留合成器直标，syscall 面只流矩形）累积成
/// 帧级损伤计划。合成器消费面（M28 组合器服务化）就绪前，本累计器
/// 以证据行 `rects=`/`full=` 字段实时显形（记账活体）。
static SYNC_DAMAGE: SpinLock<DamageTracker> = SpinLock::new(DamageTracker::new());
/// 损伤入账累计数（M42-DMG20 联合域取证——sys_fb_sync mark 域计数：
/// 每块非空交盒入账 +1；联合域对账面〔t121 相邻联合域 marks 对账〕）。
static DAMAGE_MARKS: AtomicU64 = AtomicU64::new(0);

/// 帧损伤计划读出：(合并后矩形数, 全帧翻转标志)。t72 对账域 +
/// 未来合成器 flush 前置询问面（M28）。
pub fn fb_damage_plan() -> (usize, bool) {
    let acc = SYNC_DAMAGE.lock();
    (acc.rects().len(), acc.is_full())
}

/// 损伤入账累计读面（M42-DMG20 联合域取证——mark 域计数；联合域
/// 对账面消费〔marks = 入账块数，rects = 合并后块数——联合显形域〕）。
pub fn fb_damage_marks() -> u64 {
    DAMAGE_MARKS.load(Ordering::Relaxed)
}

/// 合成节拍累计读面（M42-DMG20——改写域联合合成对账面：批尾单合成
/// 与逐窗合成的 tick 差分对账域，t121 断言面）。
pub fn fb_compose_ticks() -> u64 {
    COMPOSE_TICKS.load(Ordering::Relaxed)
}

/// 帧损伤复位（合成器帧提交后清账；t72 相位隔离同用此口）。
pub fn fb_damage_reset() {
    SYNC_DAMAGE.lock().clear();
}

/// 内核侧损伤入账（M69 桌面 face 域——face/时钟刷新的合成前置车道）：
/// 矩形求交入账 [`SYNC_DAMAGE`]（细则策略面同 [`sys_fb_sync`]），零证据
/// 行（face 每拍刷新高频域——活体取证由 COMPOSE_TICKS/ticks 递增承载）。
pub fn fb_damage_mark_kernel(x: i32, y: i32, w: u32, h: u32) {
    if w == 0 || h == 0 || x < 0 || y < 0 {
        return;
    }
    // M69b：全幅基准 = 运行时几何（未上电域 FB_W=0 → 空交盒不入账）。
    let full = Rect {
        x: 0,
        y: 0,
        w: FB_W.load(Ordering::Acquire),
        h: FB_H.load(Ordering::Acquire),
    };
    let req = Rect { x, y, w, h };
    if let Some(c) = full.intersection(&req) {
        if c.w > 0 && c.h > 0 {
            SYNC_DAMAGE.lock().mark(c);
        }
    }
}

/// SYS_FB_MAP 主体（M23-S1）：把 LFB 映射进调用方任务根并登记 Surface。
///
/// - `va` 已由 abi parse 层预检（页对齐 + [`bedrock::abi::FB_VA_BASE`]
///   域内），此处只做登记/映射（纵深防御：越域双检）；
/// - 逐页 4 KiB 映射 P|W|U（无 NX——EFER.NXE 未启用，bit63 属保留位
///   语义，置位将致保留位 #PF，如实记档）；用户根 PDPT[1] 全新分支
///   （用户态既有域均在 PDPT[0] 低 1 GiB 区），中间表由帧分配器现配；
/// - 内核证据行 `LUMINA-FB-SURFACE` 落串口（demo 取证锚点）。
pub fn sys_fb_map(va: u64) -> u64 {
    const EFAULT: u64 = 14;
    const EEXIST: u64 = 17;
    const ENODEV: u64 = 19;
    const ENOMEM: u64 = 9;
    let base = FB_BASE.load(Ordering::Acquire);
    if base == 0 {
        return ENODEV;
    }
    // 用户窗字节预算（M70）：max(LFB_BYTES, 车道映射预算)——QEMU
    // 1080p 域恒等 LFB_BYTES（旧谱零扰动），MB2 GOP 大几何域扩容
    // （窗口上限 1 GiB 恒容纳——FB_VA_BASE..FB_VA_LIMIT 域）。
    let bytes = LFB_BYTES.max(FB_MAP_BYTES.load(Ordering::Acquire));
    // 纵深防御：abi parse 层已检域，此处双检（防未来绕过 parse 的路径）
    if !(bedrock::abi::FB_VA_BASE..bedrock::abi::FB_VA_LIMIT).contains(&va)
        || va & 0xFFF != 0
        || va
            .checked_add(bytes)
            .is_none_or(|end| end > bedrock::abi::FB_VA_LIMIT)
    {
        return EFAULT;
    }
    // Surface 单面登记（CAS：首请求者独占）
    if SURFACE_OWNER
        .compare_exchange(
            SURFACE_FREE,
            crate::procs::current_pid(),
            Ordering::AcqRel,
            Ordering::Acquire,
        )
        .is_err()
    {
        return EEXIST;
    }
    let Some(frames) = crate::vmm::global_frames() else {
        SURFACE_OWNER.store(SURFACE_FREE, Ordering::Release);
        return ENODEV;
    };
    let user_root = crate::task::current_user_root();
    if user_root == 0 {
        SURFACE_OWNER.store(SURFACE_FREE, Ordering::Release);
        return EFAULT;
    }
    let pages = bytes / 4096;
    let mut walker = Walker {
        mem: &mut IdentityAccess,
        alloc_table: || frames.alloc(),
    };
    let mut mapped = 0u64;
    for i in 0..pages {
        let phys = base + i * 4096;
        match walker.map(
            user_root,
            va + i * 4096,
            phys,
            Entry::PRESENT | Entry::WRITABLE | Entry::USER,
        ) {
            Ok(()) => mapped += 1,
            Err(_) => break,
        }
    }
    if mapped != pages {
        // 半程映射不回滚（任务根私有分支，页表留存无全局副作用）；
        // Surface 释放允许重试（ENOMEM 语义）。
        SURFACE_OWNER.store(SURFACE_FREE, Ordering::Release);
        crate::console::serial_log_bytes(b"LUMINA-FB-MAP-ERR");
        return ENOMEM;
    }
    // ring3 走查链 USER 补齐：Walker.map 中间层走 [`Entry::table`]
    // （P|W 内核表语义，无 U 位）——x86 要求走查链**每级** U=1 才放行
    // ring3，缺位即用户态首像素写 #PF（vec=14，demo 实录）。对本次
    // 新建分支逐级 OR USER：PML4[0]（用户空间既有链，构建器已带 U，
    // 幂等再 OR）→ PDPT[va>>30] → 窗口覆盖的全部 PD 槽。叶子已带
    // USER（本函数映射 flags）；补齐后无需 INVLPG（新建项无陈旧译作）。
    or_user_chain(user_root, va, va + bytes);
    let mut buf = [0u8; 96];
    let mut n = put(&mut buf, 0, b"LUMINA-FB-SURFACE pid=");
    n = put_udec(&mut buf, n, crate::procs::current_pid());
    n = put(&mut buf, n, b" va=");
    n = put_udec(&mut buf, n, va);
    n = put(&mut buf, n, b" bytes=");
    n = put_udec(&mut buf, n, bytes);
    crate::console::serial_log_bytes(&buf[..n]);
    0
}

/// SYS_FB_SYNC 主体（M23-S1，M24-S1 对账）：损伤盒与全屏求交，返回交
/// 盒字节数。几何单一事实源——交盒由 mirror [`Rect::intersection`]
/// 给出（不再手搓裁剪）；同时把交盒喂入帧损伤累计器（
/// [`SYNC_DAMAGE`]，细则策略面：并集合并/上限 16 翻转/指针 16px），
/// 证据行追加 `rects=`/`full=` 字段实时显形。无 VRAM 访问（直写映射
/// 下像素已实时上屏）。
pub fn sys_fb_sync(x: u64, y: u64, w: u64, h: u64) -> u64 {
    const ENODEV: u64 = 19;
    let (sw, sh) = (
        FB_W.load(Ordering::Acquire) as i64,
        FB_H.load(Ordering::Acquire) as i64,
    );
    if sw == 0 {
        return ENODEV;
    }
    // i64 语义（abi 约定可负）：负坐标/负尺寸经饱和裁剪入界
    let (x, y) = (x as i64, y as i64);
    let (w, h) = (w as i64, h as i64);
    let (w, h) = (w.max(0), h.max(0));
    // 证据行域（与 M23-S1 行格式逐字节同源：坐标钳屏 + 交差）
    let x0 = x.clamp(0, sw);
    let y0 = y.clamp(0, sh);
    let x1 = (x.checked_add(w).unwrap_or(sw)).clamp(0, sw);
    let w_out = (x1 - x0).max(0);
    // 几何单一事实源（M24-S1 对账）：交盒与字节数走 mirror 求交。
    // 坐标收敛 i32 安全窗（屏 ≤ 64Ki 像素，窗外截断与求交结果等价）。
    let win = |v: i64| v.clamp(-(1 << 29), 1 << 29) as i32;
    let dim = |v: i64| v.min(1 << 29) as u32;
    let full = Rect {
        x: 0,
        y: 0,
        w: sw as u32,
        h: sh as u32,
    };
    let req = Rect {
        x: win(x),
        y: win(y),
        w: dim(w),
        h: dim(h),
    };
    let bytes = full.intersection(&req).map_or(0, |c| c.area() * 4);
    // 帧损伤累计（细则策略面在累计器内发生）：空交盒不入账
    let (rects_n, full_flip) = {
        let mut acc = SYNC_DAMAGE.lock();
        if let Some(c) = full.intersection(&req) {
            if c.w > 0 && c.h > 0 {
                acc.mark(c);
                DAMAGE_MARKS.fetch_add(1, Ordering::Relaxed); // 联合域取证（M42-DMG20）
            }
        }
        (acc.rects().len(), acc.is_full())
    };
    // 证据行单调用交付（serial_log_bytes 每调用追加 CRLF——分次会撕行）
    let mut buf = [0u8; 96];
    let mut n = put(&mut buf, 0, b"LUMINA-FB-SYNC x=");
    n = put_i64(&mut buf, n, x0);
    n = put(&mut buf, n, b" y=");
    n = put_i64(&mut buf, n, y0);
    n = put(&mut buf, n, b" w=");
    n = put_udec(&mut buf, n, w_out as u64);
    n = put(&mut buf, n, b" bytes=");
    n = put_udec(&mut buf, n, bytes);
    n = put(&mut buf, n, b" rects=");
    n = put_udec(&mut buf, n, rects_n as u64);
    n = put(&mut buf, n, b" full=");
    n = put(&mut buf, n, if full_flip { b"1" } else { b"0" });
    crate::console::serial_log_bytes(&buf[..n]);
    bytes
}

/// 指针损伤入账累计数（M42-DMG28 笔㉘联动取证——sys_fb_sync_pointer
/// mark_pointer 域计数：每笔光标损伤入账 +1；16px 粗粒度域对账面）。
static DAMAGE_PTR_MARKS: AtomicU64 = AtomicU64::new(0);

/// 指针损伤入账累计读面（M42-DMG28 笔㉘——16px 联动对账，t128 断言面）。
pub fn fb_damage_ptr_marks() -> u64 {
    DAMAGE_PTR_MARKS.load(Ordering::Relaxed)
}

/// 指针面损伤入账（M42-DMG28 笔㉘「指针 16px 粗粒度域联动」——合成
/// 器光标域直标车道）：交盒经 mirror [`DamageTracker::mark_pointer`]
/// 16px 网格外扩吸附入账（v0「指针面留合成器直标」注记域兑现——
/// syscall 面只流矩形，指针面走本口）。
///
/// **零证据行设计**：光标移动高频域〔每格跳变两笔〕——sys_fb_sync
/// 逐调用串口证据行在指针流量下将淹没串口日志〔longrun 双面板取证
/// 域污染〕，本口仅计数显形（[`DAMAGE_PTR_MARKS`]），几何对账由
/// t128 活体 + mirror 宿主测试谱承载。
pub fn sys_fb_sync_pointer(x: u64, y: u64, w: u64, h: u64) -> u64 {
    const ENODEV: u64 = 19;
    let (sw, sh) = (
        FB_W.load(Ordering::Acquire) as i64,
        FB_H.load(Ordering::Acquire) as i64,
    );
    if sw == 0 {
        return ENODEV;
    }
    // 几何单一事实源同 [`sys_fb_sync`]（mirror 求交 + i32 收敛窗）。
    let (x, y) = (x as i64, y as i64);
    let (w, h) = (w as i64, h as i64);
    let (w, h) = (w.max(0), h.max(0));
    let win = |v: i64| v.clamp(-(1 << 29), 1 << 29) as i32;
    let dim = |v: i64| v.min(1 << 29) as u32;
    let full = Rect {
        x: 0,
        y: 0,
        w: sw as u32,
        h: sh as u32,
    };
    let req = Rect {
        x: win(x),
        y: win(y),
        w: dim(w),
        h: dim(h),
    };
    // 指针面损伤累计（16px 网格外扩吸附在 mark_pointer 内发生）：
    // 空交盒不入账；零证据行（计数显形——高频光标流量防串口淹没）。
    let mut acc = SYNC_DAMAGE.lock();
    if let Some(c) = full.intersection(&req) {
        if c.w > 0 && c.h > 0 {
            acc.mark_pointer(c);
            DAMAGE_PTR_MARKS.fetch_add(1, Ordering::Relaxed);
        }
    }
    0
}

// ---- M42-SPRITE29 笔㉙：光标 sprite 渲染面（compose 执行器顶层平面域）----
//
// 硬件光标平面语义：sprite 不入 [`SURFACES`] 表（零槽位零登记零 z 仲裁
// ——surf_count/活体断言面零扰动），由 compose 执行器在 blend 结果之上
// 逐像素顶层盖章（[`cursor_plane_stamp`]）。位置域 = waycomp 消费域联动
// 寄存（热点对位 + 屏域钳制），显示资产单事实源 = mirror::cursor（描边
// /填充/透明三态纯函数——宿主测试谱同源同脸）。

/// 光标 sprite 平面位置（打包 i64：高 32 = 画布左上 sx，低 32 = sy；
/// 屏域钳制后域——boot 基线 (0,0)）。
static CURSOR_PLANE: core::sync::atomic::AtomicI64 = core::sync::atomic::AtomicI64::new(0);

/// 光标 sprite 平面位置寄存（waycomp 消费域联动调用——[`crate::waycomp`]
/// cursor_sprite_move 承接；位置无关盖章：compose 逐像素重判，旧画布域
/// 清除 = 调用方旧/新域损伤记账承载）。
pub fn fb_cursor_plane_set(x: i32, y: i32) {
    CURSOR_PLANE.store(
        ((x as i64) << 32) | (y as i64 & 0xFFFF_FFFF),
        core::sync::atomic::Ordering::Release,
    );
}

/// 光标 sprite 平面位置读面（t129 对账域——画布左上角 (sx, sy)）。
pub fn fb_cursor_plane() -> (i32, i32) {
    let p = CURSOR_PLANE.load(core::sync::atomic::Ordering::Acquire);
    ((p >> 32) as i32, (p & 0xFFFF_FFFF) as i32)
}

/// sprite 平面顶层盖章（compose_one 逐像素消费——(x,y) 落画布域且
/// sprite 像素不透明时覆写 blend 结果；透明像素保持底层合成原样。
/// mirror [`mirror::cursor_px`] 单事实源，alpha 位 = 盖章判据——顶层
/// 平面语义：z 仲裁域之上的确定性覆盖，与 SURFACES 表正交）。
fn cursor_plane_stamp(x: i32, y: i32, rgb: u32) -> u32 {
    let p = CURSOR_PLANE.load(core::sync::atomic::Ordering::Acquire);
    let sx = (p >> 32) as i32;
    let sy = (p & 0xFFFF_FFFF) as i32;
    if x < sx || y < sy || x >= sx + mirror::CURSOR_W as i32 || y >= sy + mirror::CURSOR_H as i32 {
        return rgb;
    }
    let px = mirror::cursor_px((x - sx) as u32, (y - sy) as u32);
    if px >> 24 == 0 {
        rgb // 透明域——底层合成原样
    } else {
        px & 0x00FF_FFFF // 不透明盖章（ARGB → RGB，compose_one 写域同谱）
    }
}

// ---- M28-K1 组合器服务化：stage 后备缓冲 + 损伤驱动局部上屏 ----
//
// 双轨语义（ADR-0004）：SYS_FB_MAP 直写路径不动（ring3 写 VRAM、SYNC 记账
// 仅显形）；stage 面登记后（SYS_FB_STAGE）ring3 改写内核后备缓冲，合成
// 执行器在帧边界 drain 损伤计划、经 prism 仲裁把 stage 交盒局部上屏——
// 交盒外字节零触碰（t77 哨兵面证）。v0 单层（stage 全屏覆盖），多 Surface
// 表扩容挂账。

/// stage 页帧表容量（页数上限：M70 大几何域 8192 页 = 32 MiB 画布——
/// 4K〔3840×2160×4 ≈ 29.5 MiB〕覆盖；QEMU 1080p 域恒 2048 页与旧谱
/// 恒等。u64 × 8192 = 64 KiB 静态域）。
const STAGE_MAX_PAGES: usize = 8192;
/// stage 画布行距（字节；装填时由运行时 fb pitch 锁定——M70 前
/// WIDTH×4 常量谱在 MB2 GOP 大几何域产生行重叠〔w > 1920 时〕/稀疏
/// 〔w < 1920〕错谱，本口单一事实源。0 = 未装填——回退 WIDTH×4
/// 既有谱〔QEMU 1080p 域恒等〕）。
static STAGE_STRIDE: AtomicU32 = AtomicU32::new(0);

/// stage 画布行距读面（未装填域回退 [`WIDTH`]×4 旧谱——QEMU 域恒等；
/// 装填后恒等 fb 运行时 pitch〔与 fb_handle 同源〕）。
#[inline]
fn stage_stride_now() -> u32 {
    let s = STAGE_STRIDE.load(Ordering::Acquire);
    if s == 0 {
        WIDTH * 4
    } else {
        s
    }
}

/// stage 页帧表（物理基址逐页；stage_init 装填后不可变——读面用
/// Relaxed 免伪共享开销，装填/消费以 [`STAGE_PAGES`] 计数发布/订阅）。
static STAGE_FRAMES: [AtomicU64; STAGE_MAX_PAGES] = [const { AtomicU64::new(0) }; STAGE_MAX_PAGES];
/// 已装填页数（0 = 未登记；发布Latch：置位前帧表全部就绪）。
static STAGE_PAGES: AtomicU64 = AtomicU64::new(0);
/// stage 登记占用哨兵（CAS 契约同 [`SURFACE_OWNER`]；v0 单面）。
static STAGE_OWNER: AtomicU64 = AtomicU64::new(SURFACE_FREE);
/// stage 激活旗（ADR-0004 双轨开关：false = 直写路径，合成器无操作）。
static STAGE_ACTIVE: AtomicBool = AtomicBool::new(false);
/// 合成 tick 计数（证据行取证域）。
static COMPOSE_TICKS: AtomicU64 = AtomicU64::new(0);
/// 累计上屏像素（证据行取证域）。
static COMPOSE_PX: AtomicU64 = AtomicU64::new(0);

/// 显示服务在线读面（M69 face 域——fb 链成面判）。
pub fn fb_online() -> bool {
    FB_BASE.load(Ordering::Acquire) != 0
}

/// stage 在账读面（M69 face 域——stage 装填判）。
pub fn stage_online() -> bool {
    STAGE_PAGES.load(Ordering::Acquire) > 0
}

/// stage 页帧登记（内核侧初始化面，[`sys_fb_stage`] 与 t77 裸机活体同
/// 源）：帧分配器取 LFB_BYTES 页 + 低 1 GiB 恒等域逐帧断言（fail-closed，
/// 违域即整体放弃）+ 全零清洁（确定性基线——t77 哨兵/等值断言依赖）。
/// 幂等：已登记返回既有首帧基址。失败返回 None。
pub fn stage_init() -> Option<u64> {
    stage_init_with(0)
}

/// stage 页帧登记（桌面 face 域变体——[`stage_init`] 同序，填充色由
/// 调用方给定：M69 fastboot 桌面以背景色一次成面替代「零清洁 + 全幅
/// 重涂」双 8 MiB 谱）。census 域维持 [`stage_init`] 全零基线零接触。
pub fn stage_init_fill(fill: u32) -> Option<u64> {
    stage_init_with(fill)
}

/// stage 登记执行体（单写者初始化窗口；fill = 逐像素初始化色）。
fn stage_init_with(fill: u32) -> Option<u64> {
    let n = STAGE_PAGES.load(Ordering::Acquire);
    if n > 0 {
        return Some(STAGE_FRAMES[0].load(Ordering::Acquire));
    }
    let alloc = crate::vmm::global_frames()?;
    // M70 运行时几何：画布容量 = max(LFB_BYTES, pitch×h)（QEMU 1080p
    // 域恒等 LFB_BYTES——既有谱零扰动；MB2 GOP 大几何域扩容承载），
    // 上限 [`STAGE_MAX_PAGES`]（容量闸与 fb.rs [`crate::fb`] MB2 预算
    // 闸同源）。未上电域回退 LFB_BYTES 旧谱（census 无 fb 域防御面）。
    let sw = FB_W.load(Ordering::Acquire);
    let sh = FB_H.load(Ordering::Acquire);
    let need = if sw == 0 || sh == 0 {
        0
    } else {
        u64::from(stride()) * u64::from(sh)
    };
    let bytes = LFB_BYTES.max(need).next_multiple_of(4096);
    let pages = (bytes / 4096) as usize;
    if pages == 0 || pages > STAGE_MAX_PAGES {
        return None;
    }
    for slot in STAGE_FRAMES.iter().take(pages) {
        let Some(p) = alloc.alloc() else {
            // 帧耗尽：装填 Latch 归零回滚（fail-closed）
            STAGE_PAGES.store(0, Ordering::Release);
            return None;
        };
        // 恒等域断言：帧分配器必须落低 1 GiB 恒等区（stage 内容读面
        // 以物理地址直取——与 [`or_user_chain`] 同一物理语义）。
        if p == 0 || p >= 0x4000_0000 {
            STAGE_PAGES.store(0, Ordering::Release);
            return None;
        }
        slot.store(p, Ordering::Release);
    }
    STAGE_PAGES.store(pages as u64, Ordering::Release);
    // 逐 u32 volatile 写（确定性基线；fill=0 = 全零清洁同 [`stage_init`]）。
    for slot in STAGE_FRAMES.iter().take(pages) {
        let phys = slot.load(Ordering::Relaxed);
        for off in (0..4096).step_by(4) {
            let addr = (phys + off) as usize;
            // SAFETY: 前置条件 —— phys 自帧分配器出且 < 0x4000_0000（恒等
            //          区），addr = phys+off < 页界；页内 4 字节对齐。
            // 不变式 —— write_volatile 防合并；零化仅在装填 Latch 置位后
            //          消费前（单线程初始化窗口）。
            unsafe {
                core::ptr::write_volatile(addr as *mut u32, fill);
            }
        }
    }
    // M37-A1b：stage = 合成栈底入表（id 0 保留层，z=0 全屏）——
    // SurfaceTable 电气化的栈底锚；空表首插结构性不可满（Err 域不可达
    // ——fail-closed 不吞：回滚 Latch 整体放弃）。M70：bounds = 运行时
    // 几何（QEMU 1080p 域与 WIDTH/HEIGHT 常量恒等；未上电回退常量旧谱）。
    {
        let mut table = SURFACES.lock();
        if table
            .insert(prism::Layer {
                id: STAGE_LAYER_ID,
                z: 0,
                visible: true,
                bounds: Rect {
                    x: 0,
                    y: 0,
                    w: if sw == 0 { WIDTH } else { sw },
                    h: if sh == 0 { HEIGHT } else { sh },
                },
            })
            .is_err()
        {
            STAGE_PAGES.store(0, Ordering::Release);
            STAGE_ACTIVE.store(false, Ordering::Release);
            return None;
        }
    }
    STAGE_STRIDE.store(stride(), Ordering::Release);
    STAGE_ACTIVE.store(true, Ordering::Release);
    Some(STAGE_FRAMES[0].load(Ordering::Acquire))
}

/// stage 字节偏移 → 恒等区线性地址（散帧翻译：页号查 [`STAGE_FRAMES`]）。
/// 越域（≥ 已装填域）返回 None。
#[inline]
fn stage_addr(pages: u64, byte_off: u64) -> Option<usize> {
    if pages == 0 || byte_off >= pages * 4096 {
        return None;
    }
    let phys = STAGE_FRAMES[(byte_off >> 12) as usize].load(Ordering::Relaxed);
    if phys == 0 {
        return None;
    }
    Some((phys + (byte_off & 0xFFF)) as usize)
}

/// stage 像素读（合成执行器消费面；(x,y) 须屏内——compose 交盒裁剪保证）。
#[inline]
fn stage_px_read(pages: u64, stride: u32, x: i32, y: i32) -> u32 {
    let off = (y as u64) * stride as u64 + (x as u64) * 4;
    let Some(addr) = stage_addr(pages, off) else {
        return 0;
    };
    // SAFETY: 前置条件 —— addr 自 stage_addr 界内翻译（页帧恒等映射，
    //          stage_init 域断言）；4 字节对齐（页对齐帧 + 像素步长）。
    // 不变式 —— read_volatile 防删除/合并；越域路径不可达（前置 None）。
    unsafe { core::ptr::read_volatile(addr as *const u32) }
}

/// VRAM 直写探针（t77 哨兵面——合成执行器交盒外零触碰的对照写入；
/// (x,y) 屏内由调用方保证）。
pub fn fb_probe_px_write(x: i32, y: i32, color: u32) {
    if let Some(fb) = fb_handle() {
        fb.px(x, y, color);
    }
}

/// VRAM 直读探针（t77 等值/哨兵断言面；屏外读返 0）。
pub fn fb_probe_px_read(x: i32, y: i32) -> u32 {
    fb_handle().map_or(0, |fb| fb.px_read(x, y))
}

/// stage 像素直读（M42-COMP4 t104 取证面——pane 回退基线对账：teardown
/// 后 VRAM == stage 直读 = 合成回退链显形；屏外读返 0）。
pub fn stage_probe_px_read(x: i32, y: i32) -> u32 {
    let pages = STAGE_PAGES.load(Ordering::Acquire);
    if pages == 0 || x < 0 || y < 0 {
        return 0;
    }
    stage_px_read(pages, stage_stride_now(), x, y)
}

/// stage 像素写（t77 裸机活体组帧面——ring3 写后备缓冲语义的内核侧
/// 等价写入；(x,y) 屏内由调用方保证，越界静默丢弃）。
pub fn stage_px_write(x: i32, y: i32, color: u32) {
    let pages = STAGE_PAGES.load(Ordering::Acquire);
    if pages == 0 || x < 0 || y < 0 {
        return;
    }
    let stride = stage_stride_now();
    let off = (y as u64) * stride as u64 + (x as u64) * 4;
    if let Some(addr) = stage_addr(pages, off) {
        // SAFETY: 前置条件 —— addr 自 stage_addr 界内翻译（页帧恒等映射，
        //          stage_init 域断言）；4 字节对齐（页对齐帧 + 像素步长）。
        // 不变式 —— write_volatile 防合并/重排；越域路径不可达（None 已滤）。
        unsafe { core::ptr::write_volatile(addr as *mut u32, color) };
    }
}

/// stage 矩形填充（M70 face 域——色块/条带/装饰线绘制原语；越屏
/// 静默裁剪同 [`stage_px_write`]）。返回填充像素数（取证面）。
pub fn stage_fill_rect(x: i32, y: i32, w: i32, h: i32, color: u32) -> u64 {
    let mut n = 0u64;
    for dy in 0..h {
        for dx in 0..w {
            stage_px_write(x + dx, y + dy, color);
            n += 1;
        }
    }
    n
}

/// stage 文本绘制（M69 桌面 face 域）：8×16 位图字形逐字符写入 stage
/// 后备（bg 整格承载 + fg 位展开；越屏经 [`stage_px_write`] 静默裁剪）。
/// 返回前景像素数（取证面）。与 [`draw_text`] 的 LFB 直写车道相区分：
/// 本口写 stage 后备缓冲，呈现经损伤入账 → [`fb_compose_tick`] 合成
/// 车道（BEAT 心跳 ticks 增量的官方语义域）。
pub fn stage_text(x: i32, y: i32, s: &[u8], fg: u32, bg: u32) -> u64 {
    let mut fg_px = 0u64;
    for (i, &c) in s.iter().enumerate() {
        let gx = x + i as i32 * CELL_W as i32;
        let glyph = if (0x20..=0x7E).contains(&c) {
            &crate::font_gen::FONT8X16[(c as usize - 0x20) * 16..(c as usize - 0x20) * 16 + 16]
        } else {
            &crate::font_gen::FONT8X16[..16]
        };
        for row in 0..CELL_H as i32 {
            let bits = glyph[row as usize];
            for col in 0..CELL_W as i32 {
                let on = bits & (0x80 >> col) != 0;
                if on {
                    fg_px += 1;
                }
                stage_px_write(gx + col, y + row, if on { fg } else { bg });
            }
        }
    }
    fg_px
}

/// stage 前景位文本（M70 face 渐变域——bg 不整格承载，仅 fg 位展开：
/// 渐变背景上文字无色块衬底；越屏静默裁剪同 [`stage_px_write`]）。
/// 返回前景像素数（取证面）。
pub fn stage_text_fg(x: i32, y: i32, s: &[u8], fg: u32) -> u64 {
    let mut fg_px = 0u64;
    for (i, &c) in s.iter().enumerate() {
        let gx = x + i as i32 * CELL_W as i32;
        let glyph = if (0x20..=0x7E).contains(&c) {
            &crate::font_gen::FONT8X16[(c as usize - 0x20) * 16..(c as usize - 0x20) * 16 + 16]
        } else {
            &crate::font_gen::FONT8X16[..16]
        };
        for row in 0..CELL_H as i32 {
            let bits = glyph[row as usize];
            for col in 0..CELL_W as i32 {
                if bits & (0x80 >> col) != 0 {
                    stage_px_write(gx + col, y + row, fg);
                    fg_px += 1;
                }
            }
        }
    }
    fg_px
}

/// stage 前景位放大文本（M70 face 渐变域 wordmark——bg 不承载，
/// scale×scale 块展开）。返回前景像素数。
pub fn stage_text_scaled_fg(x: i32, y: i32, s: &[u8], fg: u32, scale: i32) -> u64 {
    let mut fg_px = 0u64;
    for (i, &c) in s.iter().enumerate() {
        let gx = x + i as i32 * CELL_W as i32 * scale;
        let glyph = if (0x20..=0x7E).contains(&c) {
            &crate::font_gen::FONT8X16[(c as usize - 0x20) * 16..(c as usize - 0x20) * 16 + 16]
        } else {
            &crate::font_gen::FONT8X16[..16]
        };
        for row in 0..CELL_H as i32 {
            let bits = glyph[row as usize];
            for col in 0..CELL_W as i32 {
                if bits & (0x80 >> col) != 0 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            stage_px_write(gx + col * scale + dx, y + row * scale + dy, fg);
                        }
                    }
                    fg_px += u64::try_from(scale * scale).unwrap_or(0);
                }
            }
        }
    }
    fg_px
}

/// SYS_FB_STAGE 主体（M28-K1）：stage 后备缓冲登记 + 调用方任务根映射。
///
/// 返回 0；无 fb → `ENODEV(19)`；va ≠ 基址 → `EFAULT(14)`；二次登记 →
/// `EEXIST(17)`；帧耗尽/映射半程 → `ENOMEM(9)`。
///
/// - v0 单面契约：va 恰为 [`bedrock::abi::STAGE_VA_BASE`]（abi parse 层
///   已检窗 + 页对齐，此处双检 + 恰址收紧；多 Surface 扩容挂账）；
/// - 页帧一次登记（[`stage_init`] 幂等）+ 逐页映射进调用方任务根
///   （P|W|U，[`or_user_chain`] 走查链 USER 补齐——[`sys_fb_map`] 同款）；
/// - 成功置 [`STAGE_ACTIVE`]（合成执行器启用；直写路径不受影响）。
pub fn sys_fb_stage(va: u64) -> u64 {
    const EFAULT: u64 = 14;
    const EEXIST: u64 = 17;
    const ENODEV: u64 = 19;
    const ENOMEM: u64 = 9;
    if FB_BASE.load(Ordering::Acquire) == 0 {
        return ENODEV;
    }
    if va != bedrock::abi::STAGE_VA_BASE {
        return EFAULT;
    }
    // 单面 CAS 登记（首请求者独占）
    if STAGE_OWNER
        .compare_exchange(
            SURFACE_FREE,
            crate::procs::current_pid(),
            Ordering::AcqRel,
            Ordering::Acquire,
        )
        .is_err()
    {
        return EEXIST;
    }
    if stage_init().is_none() {
        STAGE_OWNER.store(SURFACE_FREE, Ordering::Release);
        return ENOMEM;
    }
    let Some(frames) = crate::vmm::global_frames() else {
        STAGE_OWNER.store(SURFACE_FREE, Ordering::Release);
        return ENOMEM;
    };
    let user_root = crate::task::current_user_root();
    if user_root == 0 {
        STAGE_OWNER.store(SURFACE_FREE, Ordering::Release);
        return EFAULT;
    }
    let pages = STAGE_PAGES.load(Ordering::Acquire) as usize;
    let mut walker = Walker {
        mem: &mut IdentityAccess,
        alloc_table: || frames.alloc(),
    };
    let mut mapped = 0u64;
    for (i, slot) in STAGE_FRAMES.iter().enumerate().take(pages) {
        match walker.map(
            user_root,
            va + i as u64 * 4096,
            slot.load(Ordering::Acquire),
            Entry::PRESENT | Entry::WRITABLE | Entry::USER,
        ) {
            Ok(()) => mapped += 1,
            Err(_) => break,
        }
    }
    if mapped != pages as u64 {
        // 半程不回滚（任务根私有分支，页表留存无全局副作用；页帧保留
        // ——幂等重试仅补映射，语义同 [`sys_fb_map`] 注记）。
        STAGE_OWNER.store(SURFACE_FREE, Ordering::Release);
        crate::console::serial_log_bytes(b"LUMINA-FB-STAGE-ERR");
        return ENOMEM;
    }
    or_user_chain(user_root, va, va + pages as u64 * 4096);
    // 证据行单调用交付
    let mut buf = [0u8; 96];
    let mut n = put(&mut buf, 0, b"LUMINA-FB-STAGE pid=");
    n = put_udec(&mut buf, n, crate::procs::current_pid());
    n = put(&mut buf, n, b" va=");
    n = put_udec(&mut buf, n, va);
    n = put(&mut buf, n, b" pages=");
    n = put_udec(&mut buf, n, pages as u64);
    n = put(&mut buf, n, b" bytes=");
    n = put_udec(&mut buf, n, pages as u64 * 4096);
    crate::console::serial_log_bytes(&buf[..n]);
    0
}

/// 合成执行器（M28-K1 帧边界消费面，M37-A1b 多 Surface 电气化）：drain
/// [`SYNC_DAMAGE`] 计划 → [`compose_snapshot`] SurfaceTable→Stack 快照
/// → `Stack::blend` 透明度感知逐像素混合（不透明快速路径与胜者单写
/// 严格同构——空表退化为 stage 单层 v0 语义逐位同构，t77/longrun
/// 回归锚不变）→ 交盒局部上屏（交盒外字节零触碰）。stage 未激活/
/// 未登记时静默清账返回 0（直写双轨共存——直写像素已在屏，无操作即
/// 正确语义）。返回本次上屏像素数（活体断言域）。
pub fn fb_compose_tick() -> u64 {
    // M34-P4 电源协同显示侧（旧「PR-P04」引用为编号误引——手册无对应
    // 编号项，勘误随 M39-DPMS/PDF-RECON §二 2.11；PR-P04 正名 = Vulkan
    // 计算着色器，prism::compute 语义面 v0 随 M40-PRP04）：blank 态合成器完全无操作——
    // 拦截在 drain 之前，损伤账保留（unblank 后下一拍自然重放，不做
    // 全量重放语义；blank 期内容冻结）。blank 默认 false，t77/t79-f/
    // longrun B 断言域零扰动。
    if DISPLAY_BLANKED.load(Ordering::Acquire) {
        return 0;
    }
    let plan = SYNC_DAMAGE.lock().drain_plan();
    if plan.is_skip() {
        return 0;
    }
    let Some(fb) = fb_handle() else {
        return 0;
    };
    let pages = STAGE_PAGES.load(Ordering::Acquire);
    if pages == 0 || !STAGE_ACTIVE.load(Ordering::Acquire) {
        return 0;
    }
    // prism 合成栈快照（M37-A1b SurfaceTable→Stack 电气化：stage 底层
    // 在表锚 + 覆盖层 blend 仲裁——空表退化为 [stage] 单层 = v0 语义
    // 逐位同构，t77/longrun 回归锚不变）
    let (stack, snaps) = compose_snapshot();
    let full = Rect {
        x: 0,
        y: 0,
        w: fb.w,
        h: fb.h,
    };
    let mut px = 0u64;
    if plan.full {
        px = compose_one(&stack, &snaps, pages, &fb, &full);
    } else {
        for r in &plan.rects {
            px += compose_one(&stack, &snaps, pages, &fb, r);
        }
    }
    let ticks = COMPOSE_TICKS.fetch_add(1, Ordering::AcqRel) + 1;
    COMPOSE_PX.fetch_add(px, Ordering::AcqRel);
    // 证据行单调用交付
    let mut buf = [0u8; 96];
    let mut n = put(&mut buf, 0, b"LUMINA-FB-COMPOSE rects=");
    n = put_udec(
        &mut buf,
        n,
        if plan.full {
            1
        } else {
            plan.rects.len() as u64
        },
    );
    n = put(&mut buf, n, b" full=");
    n = put(&mut buf, n, if plan.full { b"1" } else { b"0" });
    n = put(&mut buf, n, b" px=");
    n = put_udec(&mut buf, n, px);
    n = put(&mut buf, n, b" ticks=");
    n = put_udec(&mut buf, n, ticks);
    crate::console::serial_log_bytes(&buf[..n]);
    px
}

// ---- M34-P4 电源协同显示侧挂接结构面（PR-P04 首割）----
//
// 语义面在 power::display（三态状态机 + 档位契约 + 协同指令映射，
// 宿主对账 6 例）；本面为 kernel 登记面：电源策略决策结果经内部接线
// 落此处登记旗（blank/unblank/亮度档位），合成执行器入口消费 blank 旗。
// 口径裁决（M34-计划注 ②）：零电气改动——DPMS 寄存器读写与背光调光
// 执行面挂账真机窗口；亮度档位 = 登记契约面，无物理调光效应。

/// 熄屏登记旗（blank 态合成器无操作，见 [`fb_compose_tick`] 入口拦截）。
static DISPLAY_BLANKED: AtomicBool = AtomicBool::new(false);
/// 亮度档位登记值（0-100；On=100 / Blank=0 / Dim=档位表值契约镜像）。
static DISPLAY_BRIGHTNESS: AtomicU32 = AtomicU32::new(100);

/// 熄屏登记（电源协同指令 Blank 消费面）：无 fb → false（fail-visible）；
/// 亮度登记同步清 0（Blank 域契约镜像）。幂等：重复 blank 幂等成功
/// （登记面幂等——状态机严格性在 power::display Err 显形面）。
pub fn fb_display_blank() -> bool {
    if fb_handle().is_none() {
        return false;
    }
    DISPLAY_BLANKED.store(true, Ordering::Release);
    DISPLAY_BRIGHTNESS.store(0, Ordering::Release);
    // M39-DPMS：Blank 语义域电气挂接（消隐位 + 双极性翻转——SR01/MISCC
    // 读回取证面 t94；真机 DPMS 语义窗口裁决不变）。
    dpms_set(DpmsLevel::Off);
    true
}

/// 解熄屏登记（Restore/唤醒消费面）：无 fb → false；亮度登记恢复 100
/// （Restore 全亮协同口径——用户级调光记忆随服务化批次，v0 不虚设）。
pub fn fb_display_unblank() -> bool {
    if fb_handle().is_none() {
        return false;
    }
    DISPLAY_BLANKED.store(false, Ordering::Release);
    DISPLAY_BRIGHTNESS.store(100, Ordering::Release);
    // M39-DPMS：Restore 语义域电气挂接（消隐清 + 极性正——全亮活跃域）。
    dpms_set(DpmsLevel::On);
    true
}

/// 亮度档位登记（DimTo 档位消费面）：>100 或无 fb → false（fail-visible）；
/// 档位闭集闸（DIM_STEPS）在 power::display 语义面，本面收 0-100 全域
/// 登记（Blank=0 由 blank/unblank 维护，直写 0 合法 = 贴 Blank 域值）。
pub fn fb_display_set_brightness(level: u32) -> bool {
    if level > 100 || fb_handle().is_none() {
        return false;
    }
    DISPLAY_BRIGHTNESS.store(level, Ordering::Release);
    true
}

/// 显示电源登记态读面（取证/对账域）：`(blanked, brightness)`。
pub fn fb_display_state() -> (bool, u32) {
    (
        DISPLAY_BLANKED.load(Ordering::Acquire),
        DISPLAY_BRIGHTNESS.load(Ordering::Acquire),
    )
}

// ---- M37-A1b 多 Surface 合成电气面：注册表 + 散帧后备 + blend 采样 ----
//
// prism SurfaceTable（M36-A1 纯函数面）的 kernel 电气承接。stage 后备
// 缓冲 = 合成栈底（id 0 保留层，[`stage_init`] 入表锚定）；ring3/内核侧
// 经 [`sys_fb_surface`] / 本节核心面注册/更新/注销 ARGB 覆盖层；
// [`fb_compose_tick`] 合成执行器自 [`SURFACES`] 快照出栈 →
// `Stack::blend` 透明度感知逐像素混合（over 结合律——不透明层快速路径
// 与 v0 胜者单写严格同构）→ 交盒局部上屏。无覆盖层时栈退化为 [stage]
// 单层——v0 语义逐位同构（ADR-0004 双轨共存不变，t77/longrun 回归锚）。
//
// 像素契约：stage = XRGB8888（顶字节无效——采样归一 a=255，VRAM 写回
// 规范化低 24 位）；Surface = ARGB8888（a=0 全透明，零清基线 = 登记
// 即不可见；后备 = 面内紧排行主序 row stride = w×4，屏坐标经 bounds
// 平转入面内局部坐标——采样/写窗/组帧三面同源）。快照语义：合成拍内
// table/槽页表整体快照后放锁（帧保留
// 不回收——读面恒在），登记/移动次拍生效（一帧滞后，活体批跑单线程
// 确定性域不受影响）。槽帧保留纪律：注销不还帧（分配器无 free 面，
// stage 半程不回滚同源），槽复用时增长补配 + 全零重清。

/// stage 底层保留 id（Surface 注册域 1..=u32::MAX，abi 契约同源）。
const STAGE_LAYER_ID: u32 = 0;
/// Surface 槽数（prism MAX_SURFACES 16 − stage 底层 1 = 15 覆盖层）。
const SURF_SLOTS: usize = 15;
/// 每槽页帧上限（全屏 1080p = 2026 页 < 2048，STAGE 同源口径）。
const SURF_MAX_PAGES: usize = STAGE_MAX_PAGES;

/// Surface 散帧后备槽：`frames` 逐页物理基址（恒等区断言同 stage）、
/// `pages` 已占页数 Latch（发布/订阅同 [`STAGE_PAGES`] 纪律）、`id`
/// 占用标识（0 = 空槽；Surface id ≥ 1）。
struct SurfStore {
    frames: [AtomicU64; SURF_MAX_PAGES],
    pages: AtomicU64,
    id: AtomicU64,
}

/// 槽池（15 槽 × 2048 页 × 8 B = 240 KiB .bss 静态域——定容零堆）。
static SURF_STORES: [SurfStore; SURF_SLOTS] = [const {
    SurfStore {
        frames: [const { AtomicU64::new(0) }; SURF_MAX_PAGES],
        pages: AtomicU64::new(0),
        id: AtomicU64::new(0),
    }
}; SURF_SLOTS];

/// 多 Surface 注册表（prism 承接；stage 底层 [`stage_init`] 入表）。
static SURFACES: SpinLock<prism::SurfaceTable> = SpinLock::new(prism::SurfaceTable::new());
/// 注册会话占用哨兵（v0 单客户 CAS 契约，同 [`STAGE_OWNER`]）。
static SURF_OWNER: AtomicU64 = AtomicU64::new(SURFACE_FREE);

/// Surface 槽字节偏移 → 恒等区线性地址（散帧翻译同 [`stage_addr`]）。
#[inline]
fn surf_addr(slot: usize, pages: u64, byte_off: u64) -> Option<usize> {
    if slot >= SURF_SLOTS || pages == 0 || byte_off >= pages * 4096 {
        return None;
    }
    let phys = SURF_STORES[slot].frames[(byte_off >> 12) as usize].load(Ordering::Relaxed);
    if phys == 0 {
        return None;
    }
    Some((phys + (byte_off & 0xFFF)) as usize)
}

/// Surface 像素读（blend 采样面；局部坐标 + 面内紧排行主序——
/// row stride = w×4；(lx,ly) 须面内，越域 0 = 全透明 fail-soft）。
#[inline]
fn surf_px_read(slot: usize, pages: u64, w: u32, lx: i32, ly: i32) -> u32 {
    if lx < 0 || ly < 0 {
        return 0;
    }
    let stride = u64::from(w) * 4;
    let Some(addr) = surf_addr(slot, pages, (ly as u64) * stride + (lx as u64) * 4) else {
        return 0;
    };
    // SAFETY: 前置条件 —— addr 自 surf_addr 界内翻译（页帧恒等映射 +
    //          恒等域断言）；4 字节对齐（页对齐帧 + 像素步长）。
    // 不变式 —— read_volatile 防删除/合并；越域路径不可达（None 已滤）。
    unsafe { core::ptr::read_volatile(addr as *const u32) }
}

/// Surface 像素写（内核侧组帧面——t88 裸机活体与 ring3 写窗语义同源：
/// 面内紧排行主序 row stride = w×4；越界静默丢弃同 [`stage_px_write`]）。
pub fn surf_px_write(slot: usize, pages: u64, w: u32, lx: i32, ly: i32, color: u32) {
    if lx < 0 || ly < 0 {
        return;
    }
    let stride = u64::from(w) * 4;
    if let Some(addr) = surf_addr(slot, pages, (ly as u64) * stride + (lx as u64) * 4) {
        // SAFETY: 前置条件 —— addr 自 surf_addr 界内翻译（页帧恒等映射 +
        //          恒等域断言）；4 字节对齐（页对齐帧 + 像素步长）。
        // 不变式 —— write_volatile 防合并/重排；越域路径不可达（None 已滤）。
        unsafe { core::ptr::write_volatile(addr as *mut u32, color) };
    }
}

/// 注册表计数读面（t88 结构断言域——stage 底层锚 + 覆盖层在账数）。
pub fn surf_count() -> usize {
    SURFACES.lock().len()
}

/// Surface 层视图读面（M42-COMP4 t104 取证域——合成器侧仲裁策略承接
/// 对账：cascade tiling 平面矩形/z 序注入 → prism Layer 落账读回——
/// 「策略面产出 = 表内登记」同源对账锚）。返回 (z, visible, bounds)；
/// 未登记 id → None。
pub fn surf_layer_of(id: u32) -> Option<(i32, bool, Rect)> {
    SURFACES.lock().get(id).map(|l| (l.z, l.visible, l.bounds))
}

/// Surface id → 槽号读面（M65-PXWIN 笔150——pmwin 窗格幂等重刷像素
/// 寻槽面；在账 id → 槽号，未登记 id → None）。槽池线性走查（15 槽
/// 定容——O(SURF_SLOTS) 诊断面频度零忧）。
pub fn surf_slot_of(id: u32) -> Option<usize> {
    SURF_STORES
        .iter()
        .position(|s| s.id.load(Ordering::Acquire) == u64::from(id))
}

/// Surface 槽页数读面（M42-COMP4 waycomp 代 Paint 域——[`surf_px_write`]
/// pages 参数寻源；越槽域 0 = 静默跳过同 fail-soft 口径）。
pub fn surf_slot_pages(slot: usize) -> u64 {
    if slot >= SURF_SLOTS {
        return 0;
    }
    SURF_STORES[slot].pages.load(Ordering::Acquire)
}

/// Surface 登记核心（内核侧；[`sys_fb_surface`] 与 t88 裸机活体同源）：
/// 屏域校验 + 表登记（重复 id 拒收）+ 空槽绑定 + 散帧配齐（增长复用——
/// 已占页保留）+ 全零透明基线。成功返回槽号。
///
/// 错误域：EINVAL(22)（id 0 保留/零尺寸/越屏/超页上限）、EEXIST(17)
/// （id 重复）、ENOSPC(28)（槽池耗尽或表满）、ENOMEM(9)（帧耗尽）。
pub fn surf_register(id: u32, x: i32, y: i32, w: u32, h: u32, z: i32) -> Result<usize, u64> {
    const EINVAL: u64 = 22;
    const EEXIST: u64 = 17;
    const ENOSPC: u64 = 28;
    const ENOMEM: u64 = 9;
    if id == STAGE_LAYER_ID
        || w == 0
        || h == 0
        || x < 0
        || y < 0
        // M69b：屏域界 = 运行时几何（QEMU 域与默认常量恒等；VMware
        // 自适应域按实际几何拒收越屏面）。
        || i64::from(x) + i64::from(w) > i64::from(width())
        || i64::from(y) + i64::from(h) > i64::from(height())
    {
        return Err(EINVAL);
    }
    let need = (u64::from(w) * u64::from(h) * 4).div_ceil(4096);
    if need > SURF_MAX_PAGES as u64 {
        return Err(EINVAL);
    }
    let Some(alloc) = crate::vmm::global_frames() else {
        return Err(ENOMEM);
    };
    let mut table = SURFACES.lock();
    if table.get(id).is_some() {
        return Err(EEXIST);
    }
    let Some(slot) = SURF_STORES
        .iter()
        .position(|s| s.id.load(Ordering::Acquire) == 0)
    else {
        return Err(ENOSPC);
    };
    let store = &SURF_STORES[slot];
    let have = store.pages.load(Ordering::Acquire);
    if have < need {
        for k in have..need {
            let Some(p) = alloc.alloc() else {
                // 帧耗尽：已占页保留（增长复用纪律），本次登记放弃
                return Err(ENOMEM);
            };
            if p == 0 || p >= 0x4000_0000 {
                // 恒等域断言 fail-closed（同 stage_init 域闸）
                return Err(ENOMEM);
            }
            store.frames[k as usize].store(p, Ordering::Release);
        }
    }
    // 全零透明基线（ARGB a=0 全透明 = 登记即不可见；复用槽含陈旧域
    // 整段重清——确定性基线纪律同 stage_init）
    for k in 0..need {
        let phys = store.frames[k as usize].load(Ordering::Relaxed);
        for off in (0..4096).step_by(4) {
            let addr = (phys + off) as usize;
            // SAFETY: 前置条件 —— phys 自帧分配器出且 < 0x4000_0000（恒等
            //          区），addr = phys+off < 页界；页内 4 字节对齐。
            // 不变式 —— write_volatile 防合并；零化在表登记生效前
            //          （SURFACES 锁内单写者窗口）。
            unsafe {
                core::ptr::write_volatile(addr as *mut u32, 0);
            }
        }
    }
    if table
        .insert(prism::Layer {
            id,
            z,
            visible: true,
            bounds: Rect { x, y, w, h },
        })
        .is_err()
    {
        // 表满（16 槽对账破坏——stage + 15 覆盖）：fail-visible
        return Err(ENOSPC);
    }
    store.id.store(u64::from(id), Ordering::Release);
    store.pages.store(need, Ordering::Release);
    Ok(slot)
}

/// Surface 更新核心（移动/显隐/z 改写一体——prism `update` 同构）。
/// **重排改写面（M42-GEOM6 域①——UPDATE 几何演进，M42-COMP4 挂账域
/// 兑现）**：REGISTER 形状锁退役——w/h 与登记不一致时进入**演进域**：
/// 散帧增长补配（增长复用纪律同 [`surf_register`]——已占页保留，仅
/// 补配增量页）+ **全量透明基线清零**（面内紧排行主序 row stride =
/// w×4——形状演进 = 旧像素布局随行距失效，[0..need) 全域零化 = 确定
/// 性透明基线；呈现内容由重排改写执行面全幅重呈现承接——waycomp
/// policy_rewrite 同笔落域）+ pages Latch 改写 + 表 bounds 改写；
/// 同形更新（移动/显隐/z 改写）零清零直改写——内容随层平移语义保持
/// （store 面位置无关，bounds 平转即呈现域平移）。收缩域（need <
/// have）：Latch 收紧即可——超配帧保留不回收（分配器无 free 面，
/// register 纪律同源）。
///
/// 错误域：ENOENT(2)（id 未登记）、EINVAL(22)（零尺寸/越屏/超页上限
/// ）、ENOMEM(9)（演进域帧耗尽——**旧态完整保留**：表 bounds/已占页
/// latch/旧内容零触碰，fail-visible 零副作用）。
pub fn surf_update(
    id: u32,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    z: i32,
    visible: bool,
) -> Result<(), u64> {
    const ENOENT: u64 = 2;
    const EINVAL: u64 = 22;
    const ENOMEM: u64 = 9;
    if w == 0
        || h == 0
        || x < 0
        || y < 0
        // M69b：屏域界 = 运行时几何（同 [`surf_register`] 谱）。
        || i64::from(x) + i64::from(w) > i64::from(width())
        || i64::from(y) + i64::from(h) > i64::from(height())
    {
        return Err(EINVAL);
    }
    let need = (u64::from(w) * u64::from(h) * 4).div_ceil(4096);
    if need > SURF_MAX_PAGES as u64 {
        return Err(EINVAL);
    }
    // 单写者窗口（register 同谱）：存在性快照 + 槽定位 + 演进域清零 +
    // pages Latch + 表 bounds 改写全程 SURFACES 锁内——compose 快照
    // （table/槽页表整体快照同锁域）要么全旧要么全新，无中间态显形。
    let mut table = SURFACES.lock();
    let Some(cur) = table.get(id) else {
        return Err(ENOENT);
    };
    let Some(slot) = SURF_STORES
        .iter()
        .position(|s| s.id.load(Ordering::Acquire) == u64::from(id))
    else {
        return Err(ENOENT);
    };
    let store = &SURF_STORES[slot];
    let evolved = cur.bounds.w != w || cur.bounds.h != h;
    if evolved {
        let have = store.pages.load(Ordering::Acquire);
        if have < need {
            let Some(alloc) = crate::vmm::global_frames() else {
                return Err(ENOMEM);
            };
            for k in have..need {
                let Some(p) = alloc.alloc() else {
                    // 帧耗尽：已占页保留（增长复用纪律），本次演进放弃
                    // ——表 bounds/pages Latch/旧内容零触碰（fail-visible
                    // 零副作用——旧呈现域完整存续）
                    return Err(ENOMEM);
                };
                if p == 0 || p >= 0x4000_0000 {
                    // 恒等域断言 fail-closed（同 register 域闸）
                    return Err(ENOMEM);
                }
                store.frames[k as usize].store(p, Ordering::Release);
            }
        }
        // 全量透明基线（形状演进 = 行距/像素布局失效——[0..need) 全域
        // 零化；零化在表 bounds 改写生效前——锁内单写者窗口）
        for k in 0..need {
            let phys = store.frames[k as usize].load(Ordering::Relaxed);
            for off in (0..4096).step_by(4) {
                let addr = (phys + off) as usize;
                // SAFETY: 前置条件 —— phys 自帧分配器出且 < 0x4000_0000
                //          （恒等域断言已过），addr = phys+off < 页界；
                //          页内 4 字节对齐。
                // 不变式 —— write_volatile 防合并；零化在表改写生效前
                //          （SURFACES 锁内——compose 快照无中间态）。
                unsafe {
                    core::ptr::write_volatile(addr as *mut u32, 0);
                }
            }
        }
        store.pages.store(need, Ordering::Release);
    }
    if !table.update(id, Rect { x, y, w, h }, visible, z) {
        return Err(ENOENT);
    }
    Ok(())
}

/// Surface 注销核心（表移除 + 槽解绑；帧保留不回收——槽复用增长补配
/// 纪律见 [`surf_register`]）。
pub fn surf_remove(id: u32) -> Result<(), u64> {
    const ENOENT: u64 = 2;
    let removed = {
        let mut table = SURFACES.lock();
        table.remove(id)
    };
    if !removed {
        return Err(ENOENT);
    }
    for s in SURF_STORES.iter() {
        if s.id.load(Ordering::Acquire) == u64::from(id) {
            s.id.store(0, Ordering::Release);
            break;
        }
    }
    Ok(())
}

/// Surface 注册请求参数（ABI `Syscall::FbSurface` 变体字段直传——
/// sys_fb_surface 八参收口面）。
pub struct SurfReq {
    /// 操作码（0 登记 / 1 更新 / 2 注销）。
    pub op: u64,
    /// Surface 标识（1..=u32::MAX；0 保留 stage 底层）。
    pub id: u64,
    /// 屏上域 x（i32 语义）。
    pub x: i32,
    /// 屏上域 y（i32 语义）。
    pub y: i32,
    /// 宽。
    pub w: u32,
    /// 高。
    pub h: u32,
    /// z 序（i32 语义，越大越靠上）。
    pub z: i32,
    /// 可见性（REGISTER 恒 true）。
    pub visible: bool,
}

/// SYS_FB_SURFACE 主体（M37-A1b）：三操作分派 + ring3 写窗映射。
///
/// - op 0 登记：单客户 CAS（同 [`sys_fb_stage`] 契约）→ [`surf_register`]
///   → 写窗逐页映射进调用方任务根（P|W|U + [`or_user_chain`]——
///   [`sys_fb_stage`] 同款）；返回槽窗基址
///   `bedrock::abi::SURF_VA_BASE + slot×SURF_SLOT_STRIDE`；
/// - op 1 更新 / op 2 注销：核心面直通（0 = 成功，错误码 fail-visible）。
///
/// 无 fb → ENODEV(19)；kmain 自检段语境（无用户根）登记 → EFAULT(14)。
pub fn sys_fb_surface(req: SurfReq) -> u64 {
    const EFAULT: u64 = 14;
    const ENODEV: u64 = 19;
    const ENOMEM: u64 = 9;
    const EINVAL: u64 = 22;
    let SurfReq {
        op,
        id,
        x,
        y,
        w,
        h,
        z,
        visible,
    } = req;
    if FB_BASE.load(Ordering::Acquire) == 0 {
        return ENODEV;
    }
    match op {
        0 => {
            if SURF_OWNER
                .compare_exchange(
                    SURFACE_FREE,
                    crate::procs::current_pid(),
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_err()
            {
                return 17; // EEXIST：会话占用（v0 单客户）
            }
            let slot = match surf_register(id as u32, x, y, w, h, z) {
                Ok(s) => s,
                Err(e) => {
                    SURF_OWNER.store(SURFACE_FREE, Ordering::Release);
                    return e;
                }
            };
            let Some(frames) = crate::vmm::global_frames() else {
                SURF_OWNER.store(SURFACE_FREE, Ordering::Release);
                return ENOMEM;
            };
            let user_root = crate::task::current_user_root();
            if user_root == 0 {
                SURF_OWNER.store(SURFACE_FREE, Ordering::Release);
                return EFAULT;
            }
            let pages = SURF_STORES[slot].pages.load(Ordering::Acquire);
            let va = bedrock::abi::SURF_VA_BASE + slot as u64 * bedrock::abi::SURF_SLOT_STRIDE;
            let mut walker = Walker {
                mem: &mut IdentityAccess,
                alloc_table: || frames.alloc(),
            };
            // 写窗前置清域（M42-WAYCOMP8——会话环回环域）：teardown→重
            // 连→重登记回环中，前会话的写窗映射残留在调用方任务根（对象
            // 存续纪律——op0 从不回收映射），且重登记页帧为新铸帧（旧叶
            // 指向旧物理帧）——不清理则 Walker::map AlreadyMapped 拒
            // （t110 round1 LUMINA-FB-SURF-ERR 实录）。逐页 unmap 幂等
            // 前置（未映射页忽略——首轮登记零扰动），map 语义保持单写者
            // 严格性不变。
            for k in 0..pages {
                let _ = walker.unmap(user_root, va + k * 4096);
            }
            let mut mapped = 0u64;
            for k in 0..pages {
                let phys = SURF_STORES[slot].frames[k as usize].load(Ordering::Acquire);
                match walker.map(
                    user_root,
                    va + k * 4096,
                    phys,
                    Entry::PRESENT | Entry::WRITABLE | Entry::USER,
                ) {
                    Ok(()) => mapped += 1,
                    Err(_) => break,
                }
            }
            if mapped != pages {
                // 半程不回滚（任务根私有分支；页帧保留——幂等重试仅补映射，
                // 语义同 sys_fb_stage 注记）
                SURF_OWNER.store(SURFACE_FREE, Ordering::Release);
                crate::console::serial_log_bytes(b"LUMINA-FB-SURF-ERR");
                return ENOMEM;
            }
            or_user_chain(user_root, va, va + pages * 4096);
            // 证据行单调用交付
            let mut buf = [0u8; 96];
            let mut n = put(&mut buf, 0, b"LUMINA-FB-SURFACE-REG pid=");
            n = put_udec(&mut buf, n, crate::procs::current_pid());
            n = put(&mut buf, n, b" id=");
            n = put_udec(&mut buf, n, id);
            n = put(&mut buf, n, b" slot=");
            n = put_udec(&mut buf, n, slot as u64);
            n = put(&mut buf, n, b" va=");
            n = put_udec(&mut buf, n, va);
            n = put(&mut buf, n, b" pages=");
            n = put_udec(&mut buf, n, pages);
            crate::console::serial_log_bytes(&buf[..n]);
            va
        }
        1 => match surf_update(id as u32, x, y, w, h, z, visible) {
            Ok(()) => 0,
            Err(e) => e,
        },
        2 => match surf_remove(id as u32) {
            Ok(()) => {
                // 属主生命周期闭环（M42-WAYCOMP8——ELF 会话环回环域）：
                // ring3 REGISTER（op0）单客户 CAS 取主，REMOVE 随行释放
                // ——同 pid teardown→重连→重登记回环不再 EEXIST（waycomp
                // ELF 化迁移会话环第二会话域；内核侧 surf_register 直调
                // 不经 CAS 不受扰，t88 单次登记面语义不变）
                if SURF_OWNER.load(Ordering::Acquire) == crate::procs::current_pid() {
                    SURF_OWNER.store(SURFACE_FREE, Ordering::Release);
                }
                0
            }
            Err(e) => e,
        },
        _ => EINVAL,
    }
}

/// Surface 槽快照行（id 占用 + 已占页数 + 屏上域——合成拍一致性视图）。
struct SurfSnap {
    id: u32,
    pages: u64,
    bounds: Rect,
}

/// 合成快照：表整体出栈（[`prism::SurfaceTable::to_stack`]——16 槽
/// 容量对账）+ 槽页表行拷贝，锁内一次成影、拍内消费（登记/移动次拍
/// 生效——一帧滞后快照语义，批跑活体确定性域不受影响）。
fn compose_snapshot() -> (prism::Stack, [SurfSnap; SURF_SLOTS]) {
    let zero = Rect {
        x: 0,
        y: 0,
        w: 0,
        h: 0,
    };
    let (table, snaps) = {
        let t = SURFACES.lock();
        let mut snaps = [const {
            SurfSnap {
                id: 0,
                pages: 0,
                bounds: Rect {
                    x: 0,
                    y: 0,
                    w: 0,
                    h: 0,
                },
            }
        }; SURF_SLOTS];
        for (i, s) in SURF_STORES.iter().enumerate() {
            let sid = s.id.load(Ordering::Acquire) as u32;
            let bounds = t.get(sid).map_or(zero, |l| l.bounds);
            snaps[i] = SurfSnap {
                id: sid,
                pages: s.pages.load(Ordering::Acquire),
                bounds,
            };
        }
        (t.clone(), snaps)
    };
    let stack = match table.to_stack() {
        Ok(st) => st,
        Err(_) => {
            // 16 槽容量对账破坏（结构域不可达）——取证行 + 空栈退避
            //（显示路径禁 panic 纪律，fail-visible 不吞）
            crate::console::serial_log_bytes(b"LUMINA-FB-SURF-SNAP-ERR");
            prism::Stack::new()
        }
    };
    (stack, snaps)
}

/// 合成采样（快照域）：id 寻址像素 → Argb 归一。stage = XRGB a=255
/// （不透明底锚）；Surface = ARGB 直读；缺席 id = 全透明 fail-soft
/// （快照滞后一帧语义）。
fn sample_snap(
    snaps: &[SurfSnap; SURF_SLOTS],
    stage_pages: u64,
    x: i32,
    y: i32,
    id: u32,
) -> prism::Argb {
    if id == STAGE_LAYER_ID {
        let v = stage_px_read(stage_pages, stage_stride_now(), x, y);
        return prism::Argb {
            a: 255,
            r: (v >> 16) as u8,
            g: (v >> 8) as u8,
            b: v as u8,
        };
    }
    for (slot, s) in snaps.iter().enumerate() {
        if s.id == id {
            // 屏坐标 → 面内局部坐标（bounds 平移 + 面内紧排行主序）
            let v = surf_px_read(slot, s.pages, s.bounds.w, x - s.bounds.x, y - s.bounds.y);
            return prism::Argb {
                a: (v >> 24) as u8,
                r: (v >> 16) as u8,
                g: (v >> 8) as u8,
                b: v as u8,
            };
        }
    }
    prism::Argb::transparent()
}

/// 单交盒合成：prism blend 逐像素混合 → VRAM 规范化写（低 24 位——
/// XRGB 顶字节归零，X 通道无效应语义）。交盒先与屏幅求交（几何单一
/// 事实源），空交盒返回 0。
fn compose_one(
    stack: &prism::Stack,
    snaps: &[SurfSnap; SURF_SLOTS],
    stage_pages: u64,
    fb: &Framebuffer,
    r: &Rect,
) -> u64 {
    let full = Rect {
        x: 0,
        y: 0,
        w: fb.w,
        h: fb.h,
    };
    let Some(clip) = full.intersection(r) else {
        return 0;
    };
    let mut n = 0u64;
    for y in clip.y..clip.y + clip.h as i32 {
        for x in clip.x..clip.x + clip.w as i32 {
            let (px, _) = stack.blend(x, y, |id| sample_snap(snaps, stage_pages, x, y, id));
            let rgb = (u32::from(px.r) << 16) | (u32::from(px.g) << 8) | u32::from(px.b);
            // M42-SPRITE29 笔㉙：光标 sprite 平面顶层盖章（blend 之上的
            // 确定性覆盖——透明域底层原样，不透明域覆写）
            fb.px(x, y, cursor_plane_stamp(x, y, rgb));
            n += 1;
        }
    }
    n
}

/// 片段拷入栈缓冲（界内截断；证据行组装专用；M69b 切片化——
/// 定长 96 域退役，自适应证据行 112 域随行）。
fn put(buf: &mut [u8], at: usize, src: &[u8]) -> usize {
    let m = src.len().min(buf.len().saturating_sub(at));
    if at < buf.len() {
        buf[at..at + m].copy_from_slice(&src[..m]);
    }
    at + m
}

/// u64 十进制追加（无堆；0 特例先行）。
fn put_udec(buf: &mut [u8], at: usize, mut v: u64) -> usize {
    if v == 0 {
        return put(buf, at, b"0");
    }
    let mut digits = [0u8; 20];
    let mut n = 0;
    while v > 0 {
        digits[n] = b'0' + (v % 10) as u8;
        v /= 10;
        n += 1;
    }
    let mut at = at;
    for i in (0..n).rev() {
        at = put(buf, at, &[digits[i]]);
    }
    at
}

/// i64 十进制追加（负号前置；坐标可负语义面）。
fn put_i64(buf: &mut [u8], at: usize, v: i64) -> usize {
    if v < 0 {
        let at = put(buf, at, b"-");
        return put_udec(buf, at, v.unsigned_abs());
    }
    put_udec(buf, at, v as u64)
}

/// 走查链 USER 位补齐（ring3 可达面）：对 `[va_start, va_end)` 窗口
/// 的 PML4/PDPT/PD 中间层逐槽 OR `Entry::USER`（幂等；叶子由映射方
/// 自带）。经 `ostd::hw::phys` 恒等直读直写——页表帧均在低 1 GiB
/// 恒等区（帧分配器域），与 [`IdentityAccess`] 同一物理语义。
pub(crate) fn or_user_chain(root: u64, va_start: u64, va_end: u64) {
    use ostd::hw::phys;
    use ostd::mm::page::Entry;
    // PML4 层（窗口 < 1 GiB → 单槽）
    let slot = root + ((va_start >> 39) & 0x1FF) * 8;
    let cur = Entry::from_bits(phys::read_u64(slot));
    if !cur.is_present() {
        return; // fail-closed：链断即返（映射已完成，此处不该发生）
    }
    phys::write_u64(slot, cur.bits() | Entry::USER);
    // PDPT 层（单槽）
    let slot = cur.addr() + ((va_start >> 30) & 0x1FF) * 8;
    let cur = Entry::from_bits(phys::read_u64(slot));
    if !cur.is_present() {
        return;
    }
    phys::write_u64(slot, cur.bits() | Entry::USER);
    // PD 层（逐 2 MiB 槽；窗口可跨多槽，越 512 槽截断）
    let pd = cur.addr();
    let mut pdi = (va_start >> 21) & 0x1FF;
    let pd_end = ((va_end - 1) >> 21) & 0x1FF;
    while pdi <= pd_end {
        let slot = pd + pdi * 8;
        let cur = Entry::from_bits(phys::read_u64(slot));
        if !cur.is_present() {
            return;
        }
        phys::write_u64(slot, cur.bits() | Entry::USER);
        pdi += 1;
    }
}

/// 线性帧缓冲句柄（像素色值 `0x00RRGGBB`——bpp = 32〔XRGB：内存
/// 字节序 B-G-R-X，u32 单写〕或 24〔RGB 三字节包：B-G-R 逐字节写——
/// M70 MB2 GOP 车道 OVMF VBE 24bpp 模式谱〕；[`Framebuffer::px`] /
/// [`Framebuffer::px_read`] 内部逐 bpp 分派，消费面无感）。
pub struct Framebuffer {
    /// VRAM 物理基址 == 恒等映射线性基址。
    pub base: u64,
    /// 宽（像素）。
    pub w: u32,
    /// 高（像素）。
    pub h: u32,
    /// 行距（字节）。
    pub stride: u32,
    /// 每像素位数（24 或 32；M70 MB2 GOP 车道 24bpp 采纳域）。
    pub bpp: u32,
}

impl Framebuffer {
    /// 像素坐标 → 帧内字节偏移（调用方保证界内；内部仅做寻址——
    /// 24bpp 三字节步、32bpp 四字节步）。
    fn off(&self, x: i32, y: i32) -> usize {
        y as usize * self.stride as usize + x as usize * if self.bpp == 24 { 3 } else { 4 }
    }

    /// 像素写（越界静默丢弃——损伤盒裁剪后仍可能贴边出界，丢弃即合成语义）。
    pub fn px(&self, x: i32, y: i32, color: u32) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let addr = self.base as usize + self.off(x, y);
        // SAFETY: 前置条件 —— 坐标已界内检查（off < stride*h ≤ 映射长度），
        //          基址自 map_lfb 起恒等映射；写分派保证字节/4 字节对齐
        //          语义（24bpp 逐字节、32bpp 4 字节）。
        // 不变式 —— write_volatile 防合并/重排；24bpp 域三相邻字节写为
        //          独立字节事务（回避非对齐 u32 跨字节撕裂面）。
        // 并发 —— 首帧绘制限 kmain 自检段（引导根单语境），无并发写者。
        // 违反后果 —— 界内断言使越界路径不可达；错基址将误写映射邻区。
        unsafe {
            if self.bpp == 24 {
                core::ptr::write_volatile(addr as *mut u8, (color & 0xFF) as u8);
                core::ptr::write_volatile((addr + 1) as *mut u8, ((color >> 8) & 0xFF) as u8);
                core::ptr::write_volatile((addr + 2) as *mut u8, ((color >> 16) & 0xFF) as u8);
            } else {
                core::ptr::write_volatile(addr as *mut u32, color);
            }
        }
    }

    /// 像素读（t66/t67 读回对账专用；界内断言同 [`Framebuffer::px`]）。
    pub fn px_read(&self, x: i32, y: i32) -> u32 {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return 0;
        }
        let addr = self.base as usize + self.off(x, y);
        // SAFETY: 前置条件 —— 坐标已界内检查，映射面同 [`Framebuffer::px`]。
        // 不变式 —— read_volatile 防删除/合并；24bpp 域三字节包读归一。
        // 并发 —— 自检段单语境读（无并发写者）。
        // 违反后果 —— 同 [`Framebuffer::px`]。
        unsafe {
            if self.bpp == 24 {
                let b = core::ptr::read_volatile(addr as *const u8) as u32;
                let g = core::ptr::read_volatile((addr + 1) as *const u8) as u32;
                let r = core::ptr::read_volatile((addr + 2) as *const u8) as u32;
                (r << 16) | (g << 8) | b
            } else {
                core::ptr::read_volatile(addr as *const u32)
            }
        }
    }

    /// 损伤盒重绘：bbox 先与屏幕全幅求交（mirror [`Rect`] 语义）裁剪，
    /// 交盒内逐像素调 `paint` 上屏；返回实际上屏字节数（空盒/全出界
    /// 返回 0——跳帧快速通道的量化面）。
    pub fn fill(&self, bbox: Rect, paint: impl Fn(i32, i32) -> u32) -> u64 {
        let full = Rect {
            x: 0,
            y: 0,
            w: self.w,
            h: self.h,
        };
        let Some(clip) = full.intersection(&bbox) else {
            return 0;
        };
        let mut n = 0u64;
        for y in clip.y..clip.y + clip.h as i32 {
            for x in clip.x..clip.x + clip.w as i32 {
                self.px(x, y, paint(x, y));
                n += 4;
            }
        }
        n
    }
}

// ---- M39-DPMS 电气面（stdvga VGA 寄存器域——M39-计划 口径注④） ----
//
// 真机 DPMS 语义（背光调光/面板响应）窗口裁决不变（M34-P4 既录）；本面
// 落 QEMU stdvga 可取证域：序列器 SR01 消隐位 + Misc Output 同步极性域，
// 写/读回电气在环（t94）。端口 IO 经 [`ostd::hw::ports`] 白名单原语
// （内核 unsafe 允许层 +N 随行登记）。

/// VGA 序列器索引端口。
const VGA_SEQ_INDEX: u16 = 0x3C4;
/// VGA 序列器数据端口。
const VGA_SEQ_DATA: u16 = 0x3C5;
/// VGA 杂项输出寄存器写端口。
const VGA_MISC_WRITE: u16 = 0x3C2;
/// VGA 杂项输出寄存器读端口。
const VGA_MISC_READ: u16 = 0x3CC;

/// SR01 bit5 = screen off（消隐位——VGA 序列器时钟域口径）。
const SR01_SCREEN_OFF: u8 = 1 << 5;
/// Misc Output bit6 = hsync 极性选择（DPMS Standby 域）。
const MISCC_HSYNC_POL: u8 = 1 << 6;
/// Misc Output bit7 = vsync 极性选择（DPMS Suspend 域）。
const MISCC_VSYNC_POL: u8 = 1 << 7;

/// DPMS 电气四态（VESA 显示电源口径的 VGA 寄存器域映射）：
/// On = 消隐清 + 双极性正；Standby = hsync 极性翻转；Suspend = vsync
/// 极性翻转；Off = 消隐置位 + 双极性翻转（no-sync）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DpmsLevel {
    /// 全亮活跃（消隐清 + 极性正）。
    On,
    /// 待机（hsync 极性翻转）。
    Standby,
    /// 挂起（vsync 极性翻转）。
    Suspend,
    /// 熄屏（消隐置位 + 双极性翻转）。
    Off,
}

/// 序列器寄存器读（索引写 + 数据读回——QEMU stdvga 读路径可取证）。
fn dpms_seq_read(index: u8) -> u8 {
    ports::write_u8(VGA_SEQ_INDEX, index);
    ports::read_u8(VGA_SEQ_DATA)
}

/// 序列器寄存器写。
fn dpms_seq_write(index: u8, value: u8) {
    ports::write_u8(VGA_SEQ_INDEX, index);
    ports::write_u8(VGA_SEQ_DATA, value);
}

/// SR01 消隐位读回（bit5 域——t94 相位断言消费）。
pub fn dpms_sr01_screen_off() -> bool {
    dpms_seq_read(1) & SR01_SCREEN_OFF != 0
}

/// Misc Output 寄存器读回（极性位域取证面——t94 相位断言消费）。
pub fn dpms_misc_read() -> u8 {
    ports::read_u8(VGA_MISC_READ)
}

/// DPMS 电气设定（唯一入口——AF-P06 同构纪律）：四态 → SR01 消隐位 +
/// Misc Output 同步极性域一次成型写。读回域经 [`dpms_sr01_screen_off`]
/// / [`dpms_misc_read`] 取证（写/读回闭环在环）。
pub fn dpms_set(level: DpmsLevel) {
    let sr01 = dpms_seq_read(1);
    let misc = ports::read_u8(VGA_MISC_READ);
    let (new_sr01, new_misc) = match level {
        DpmsLevel::On => (
            sr01 & !SR01_SCREEN_OFF,
            misc & !(MISCC_HSYNC_POL | MISCC_VSYNC_POL),
        ),
        DpmsLevel::Standby => (
            sr01 & !SR01_SCREEN_OFF,
            (misc & !MISCC_VSYNC_POL) | MISCC_HSYNC_POL,
        ),
        DpmsLevel::Suspend => (
            sr01 & !SR01_SCREEN_OFF,
            (misc & !MISCC_HSYNC_POL) | MISCC_VSYNC_POL,
        ),
        DpmsLevel::Off => (
            sr01 | SR01_SCREEN_OFF,
            misc | MISCC_HSYNC_POL | MISCC_VSYNC_POL,
        ),
    };
    dpms_seq_write(1, new_sr01);
    ports::write_u8(VGA_MISC_WRITE, new_misc);
}
