//! pmwin —— 物理机专属窗六项（M65-PMWIN 笔148——GUI 窗域续域：真机
//! 专属窗语义核）。
//!
//! 动机：REALHW-WINDOW v1.4 车道面 R1-R8 全谱在环，但六项物理机专属
//! 窗（R1 bit24 物理判读 / R3 24h-72h 长稳 / R1′ 真机电域 / R4 真
//! ICD / R6 人手真件 / R8 真损域）始终以挂账形式存在——车道在环而
//! **窗不在环**。本模块把六项成像为窗域一等对象：每项一个专属窗槽
//! （车道 + 态 + 成像时戳 + 成像世代 + 保留 z 秩 + 标题带消费名），
//! 由 [`boot_gate`] 按 [`ostd::hw::cpuid::recon_window_of`] 三源判
//! 定核（t146 同源）成像——**真机窗（bit24=1）六窗齐现，记录式锚窗
//! （QEMU TCG）/ 判定存疑域六窗全缺**（专属语义：物理机限定，零虚
//! 报——TCG 冒烟域缺席面即主证之一）。
//!
//! 域纪律：
//! - 窗槽为内核态合成器窗对象（waycomp 窗域语义核同带——标题名供
//!   `waycomp::title_bar_text_px` 标题带消费，保留 z 秩落诊断层
//!   14..19：低于政策 tiling 回退域（≤ [`crate::waycomp::POLICY_Z_BASE`]
//!   = 20）、高于 stage 底层（z=0）——像素级渲染接线随批挂账如实）；
//! - 成像幂等（再成像零新增——世代计数承日）；retire 收场（复核域
//!   清场）；`probe_*` 探针域 = 合成裁决注入（TCG 域观测 RealMachine
//!   成像路径——零虚构：探针域不宣称真机值，仅语义核成像面）；
//! - SpinLock 账面（klog 同谱——任务域成像纪律，ISR 域成像不适用）。

use ostd::sync::SpinLock;

// ---- 物理机专属窗像素级渲染接线（M65-PXWIN 笔150——M65 开工批挂账兑现：
//      pmwin 窗槽 → fb 合成执行器窗格，标题带/边框像素面落域）----
//
// 域设计：六窗 = fb Surface 覆盖层（ARGB8888，surf_register/surf_px_write
// 官方车道），右缘诊断列纵排固定几何（纯函数金值），像素面三域 =
// ①外圈 1 px 边框环（PMWIN_EDGE 钢蓝描边）②标题带行（ly < 16 →
// waycomp::title_bar_text_px 同带同源字形域——LANE_TITLES 消费名出像素）
// ③内域全透明（a=0——诊断 HUD 语义：窗格叠加不遮屏，合成执行器 over
// 仲裁透 stage）。z 秩承 t221 保留域 14..19（低于政策 tiling 回退域、
// 高于 stage 底层）——合成执行器逐像素仲裁与 waycomp 窗域正交共存。

/// 窗格 Surface id 基（lane i → 基 + i；0x700 段 = 内核诊断层专用段——
/// ring3 客户端会话 id 域以 FB_ID_SESSION_STRIDE(0x1000) 步进分域，stage
/// 保留 id 0 不可用；t88 历史低段 id 1/2/9/99 零扰）。
pub const PMWIN_SURF_ID_BASE: u32 = 0x700;

/// 窗格宽（像素——标题带 8 字节 ASCII 消费名 + 边框环 + 内域诊断面）。
pub const PMWIN_PANE_W: u32 = 224;
/// 窗格高（像素——标题带 16 + 内域；GLYPH_H 同谱）。
pub const PMWIN_PANE_H: u32 = 64;
/// 窗格列 x 右距（像素——右缘诊断列；M69b 自适应：列 x = 运行时屏宽
/// − 右距 − 窗宽；QEMU 1080p 域 = 1920−16−224 = 1680 与旧常量恒等）。
const PMWIN_PANE_PAD: i32 = 16;
/// 窗格首行 y（屏域绝对——16 顶距）。
pub const PMWIN_PANE_Y0: i32 = 16;
/// 窗格行距（h 64 + 8 间隙——六窗纵列零重叠）。
pub const PMWIN_PANE_DY: i32 = 72;
/// 边框环描边色（ARGB——钢蓝诊断描边；标题带底/前景复用 waycomp
/// PANE_TITLE_BG/FG 同带同源，不另设字形域第二事实源）。
pub const PMWIN_EDGE: u32 = 0xFF3A_6EA5;

/// 窗格屏域矩形（纯函数——lane i 固定列纵排：x 恒列，y = Y0 + i·DY；
/// M69b 屏幕自适应：右缘列随运行时屏宽推导（QEMU 1080p 域 1680 金值
/// 恒等；自适应小屏域列内推仍界内——六窗全谱末窗 y+h = 440 ≤ 480
/// （VGA 地板几何），x+w = w−16 ≤ w 恒界内）。
pub fn pane_rect(lane: usize) -> (i32, i32, u32, u32) {
    let x = crate::fb::width() as i32 - PMWIN_PANE_PAD - PMWIN_PANE_W as i32;
    (
        x,
        PMWIN_PANE_Y0 + lane as i32 * PMWIN_PANE_DY,
        PMWIN_PANE_W,
        PMWIN_PANE_H,
    )
}

/// 窗格 Surface id（lane i → [`PMWIN_SURF_ID_BASE`] + i——六 id 阶梯
/// 与 LANE_NAMES 槽位一一对应）。
pub fn pane_id(lane: usize) -> u32 {
    PMWIN_SURF_ID_BASE + lane as u32
}

/// 窗格像素面（纯函数——标题带/边框像素语义核；(lx,ly) 窗格局部坐标，
/// 面内紧排行主序同 surf 像素契约）：
/// ① 域外 → 0（越界 fail-soft 同 surf_px_write 口径）；
/// ② 外圈 1 px 边框环 → [`PMWIN_EDGE`]；
/// ③ 标题带行（ly < [`crate::waycomp::PANE_TITLE_H`]）→
///    `waycomp::title_bar_text_px(LANE_TITLES[lane])` 同带同源字形域；
/// ④ 内域 → 0（ARGB a=0 全透明——叠加不遮屏，透 stage）。
pub fn pane_px(lane: usize, lx: i32, ly: i32) -> u32 {
    let w = PMWIN_PANE_W as i32;
    let h = PMWIN_PANE_H as i32;
    if lx < 0 || ly < 0 || lx >= w || ly >= h {
        return 0;
    }
    if lx == 0 || ly == 0 || lx == w - 1 || ly == h - 1 {
        return PMWIN_EDGE;
    }
    if ly < crate::waycomp::PANE_TITLE_H as i32 {
        return crate::waycomp::title_bar_text_px(LANE_TITLES[lane].as_bytes(), lx, ly);
    }
    0
}

/// 像素级渲染接线执行体（pmwin 窗槽 → fb 合成执行器窗格）：全谱成像槽
/// 逐窗 surf_register（z = [`PmWinSlot::z_reserved`] 保留秩；在账窗幂等
/// 跳登记）+ 逐像素 [`pane_px`] 写面（surf_px_write 官方车道）+
/// sys_fb_sync 损伤入账（compose 执行器拍由调用方收口）。返回写入像素
/// 总数（活体断言域——全谱成像 = CAP × W × H）；缺窗槽零登记零写
/// （专属语义：TCG/锚窗域全缺零写零扰，boot 域零成本）。
pub fn paint_panes() -> usize {
    let mut snaps = [SLOT_VACANT; PMWIN_CAP];
    snapshot(&mut snaps);
    let mut px = 0usize;
    for s in snaps.iter() {
        if s.state != PMWIN_MATERIALIZED {
            continue;
        }
        let (x, y, w, h) = pane_rect(s.lane);
        let id = pane_id(s.lane);
        let slot = match crate::fb::surf_slot_of(id) {
            Some(k) => k, // 在账窗幂等——仅重刷像素零重复登记
            None => match crate::fb::surf_register(id, x, y, w, h, s.z_reserved()) {
                Ok(k) => k,
                Err(_) => continue, // 槽池/帧耗尽 fail-soft（诊断层不致命）
            },
        };
        let pages = crate::fb::surf_slot_pages(slot);
        for ly in 0..h as i32 {
            for lx in 0..w as i32 {
                crate::fb::surf_px_write(slot, pages, w, lx, ly, pane_px(s.lane, lx, ly));
            }
        }
        px += (w as usize) * (h as usize);
        let _ = crate::fb::sys_fb_sync(x as u64, y as u64, u64::from(w), u64::from(h));
    }
    px
}

/// 窗格卸绘（收场/复核域清场——retire 随行）：六窗 Surface 全摘除；
/// 返回摘除数（未登记窗幂等零计）。
pub fn unpaint_panes() -> usize {
    let mut n = 0;
    for lane in 0..PMWIN_CAP {
        if crate::fb::surf_remove(pane_id(lane)).is_ok() {
            n += 1;
        }
    }
    n
}

/// 专属窗容量（六项——R1 / R3 / R1′ / R4 / R6 / R8 固定名册）。
pub const PMWIN_CAP: usize = 6;

/// 窗槽态：缺席（专属语义主证——记录式锚窗 / 判定存疑域恒缺）。
pub const PMWIN_VACANT: u8 = 0;
/// 窗槽态：成像（真机窗 bit24=1 判据主位——六窗齐现）。
pub const PMWIN_MATERIALIZED: u8 = 1;

/// 车道名权威表（取证串口径——`lane=` 字段消费；六项与 REALHW-WINDOW
/// v1.4 物理机专属窗挂账清单一一对应）。
pub const LANE_NAMES: [&str; PMWIN_CAP] = [
    "pm-recon",   // R1 bit24 物理判读（ReconWindow 判定核消费面）
    "pm-longrun", // R3 24h/72h 1080p@60 长稳（LONGRUN-RECORD 底稿消费）
    "pm-elec",    // R1′ 真机电域（PCI level+low 口径复评消费）
    "pm-icd",     // R4 真 ICD（GPU ICD 清单扫描非空消费）
    "pm-hid",     // R6 人手真件（usb-mouse EP1 人手域消费）
    "pm-loss",    // R8 真损域（真丢包注入重传真击发消费）
];

/// 标题带消费名（`waycomp::title_bar_text_px` 标题带同源字形域——
/// 成像后窗格标题面；ASCII 短行纪律同谱）。
pub const LANE_TITLES: [&str; PMWIN_CAP] = [
    "PM-RECON",
    "PM-LONGRUN",
    "PM-ELEC",
    "PM-ICD",
    "PM-HID",
    "PM-LOSS",
];

/// 协议档引用权威表（REALHW-WINDOW v1.4 实测执行单槽位——车道在环
/// 主证溯源；R1′ = R1′ 真机 PCI level+low 槽位）。
pub const LANE_PROTOCOL: [&str; PMWIN_CAP] = [
    "R1-bit24",
    "R3-24h72h",
    "R1P-ELEC",
    "R4-ICD",
    "R6-HID",
    "R8-LOSS",
];

/// 专属窗槽（定容零堆——六项固定名册）。
#[derive(Clone, Copy)]
pub struct PmWinSlot {
    /// 车道号（0..[`PMWIN_CAP`]——`LANE_NAMES` 槽位）。
    pub lane: usize,
    /// 态（[`PMWIN_VACANT`] / [`PMWIN_MATERIALIZED`]）。
    pub state: u8,
    /// 成像时戳（now_ms——最近一次成像拍；Vacant 域零值）。
    pub ts_ms: u64,
    /// 成像世代（每次 Vacant→Materialized 晋升 +1——幂等零增承日）。
    pub gen: u64,
}

impl PmWinSlot {
    /// 保留 z 秩（诊断层 14..19——低于政策 tiling 回退域、高于 stage
    /// 底层；`POLICY_Z_BASE − 1 − lane` 派生式金值随批钉定）。
    pub fn z_reserved(&self) -> i32 {
        crate::waycomp::POLICY_Z_BASE - 1 - self.lane as i32
    }

    /// 车道名（取证串口径）。
    pub fn name(&self) -> &'static str {
        LANE_NAMES[self.lane]
    }

    /// 标题带消费名。
    pub fn title(&self) -> &'static str {
        LANE_TITLES[self.lane]
    }
}

/// Vacant 初始槽（const 形态——数组初始化零堆）。
const SLOT_VACANT: PmWinSlot = PmWinSlot {
    lane: 0,
    state: PMWIN_VACANT,
    ts_ms: 0,
    gen: 0,
};

/// 窗册（SpinLock 承载——boot 闸 + 探针域串行成像）。
static PMWINS: SpinLock<[PmWinSlot; PMWIN_CAP]> = SpinLock::new([SLOT_VACANT; PMWIN_CAP]);

/// 三源判定核承接（t146 同源三源——bit24 主位 / hypervisor 锚旗 /
/// 四段计划面就绪）：真机窗成像判据唯一权威面。
pub fn gate_verdict() -> Option<ostd::hw::cpuid::ReconWindow> {
    let ecx = ostd::hw::cpuid::leaf1_ecx();
    let bit24 = ecx & (1 << 24) != 0;
    let anchor = ecx & (1 << 31) != 0; // hypervisor 位——记录式锚环境在位
    let plan_ready = ostd::hw::cpuid::RECON_SEGMENTS.len() == 4;
    ostd::hw::cpuid::recon_window_of(bit24, anchor, plan_ready)
}

/// 裁决期望窗数（真机窗 = 六窗齐现；记录式锚窗 / 存疑域 = 全缺）。
/// 域可移植判据——TCG 与真机同代码不同观测值，双域自洽（t221 (b)/(d)
/// 段判定基准）。
pub fn expected_for_verdict(v: Option<ostd::hw::cpuid::ReconWindow>) -> usize {
    match v {
        Some(ostd::hw::cpuid::ReconWindow::RealMachine) => PMWIN_CAP,
        _ => 0,
    }
}

/// 裁决名（取证串口径——`verdict=` 字段消费；None = 判定存疑零宣称）。
pub fn verdict_name(v: Option<ostd::hw::cpuid::ReconWindow>) -> &'static str {
    match v {
        Some(w) => w.name(),
        None => "undetermined",
    }
}

/// 成像全谱（裁决驱动的窗册晋升核心）：每 Vacant 槽晋升 Materialized
/// （时戳 + 世代记账），已成像槽零扰动（幂等）。返回**新晋**窗数。
fn materialize_all() -> usize {
    let mut new = 0;
    let mut w = PMWINS.lock();
    for i in 0..PMWIN_CAP {
        if w[i].state == PMWIN_VACANT {
            w[i] = PmWinSlot {
                lane: i,
                state: PMWIN_MATERIALIZED,
                ts_ms: ostd::time::now_ms(),
                gen: w[i].gen + 1,
            };
            new += 1;
        }
    }
    new
}

/// 收场全谱（复核域清场——Materialized → Vacant；世代保持承日）。
/// 返回收场窗数。
pub fn retire_all() -> usize {
    let mut n = 0;
    let mut w = PMWINS.lock();
    for i in 0..PMWIN_CAP {
        if w[i].state == PMWIN_MATERIALIZED {
            w[i].state = PMWIN_VACANT;
            w[i].ts_ms = 0;
            n += 1;
        }
    }
    n
}

/// boot 闸（裁决注入形态——`boot_gate` 与探针域共同承接）：真机窗
/// 裁决 → 六窗齐现成像；其余裁决 → 零成像（专属语义：全缺即主证）。
/// 返回新晋窗数。
pub fn boot_gate_with(v: Option<ostd::hw::cpuid::ReconWindow>) -> usize {
    match v {
        Some(ostd::hw::cpuid::ReconWindow::RealMachine) => materialize_all(),
        _ => 0,
    }
}

/// boot 闸（三源判定核现值驱动——boot 面调用点：真机 boot 六窗齐现，
/// TCG boot 全缺 + `LUMINA-PMWIN-BOOT` 证据行随行）。
pub fn boot_gate() -> usize {
    boot_gate_with(gate_verdict())
}

/// 现成像窗数（取证面）。
pub fn pmwin_count() -> usize {
    PMWINS
        .lock()
        .iter()
        .filter(|s| s.state == PMWIN_MATERIALIZED)
        .count()
}

/// 缺席窗数（专属语义主证面——`absent=` 字段消费）。
pub fn pmwin_absent() -> usize {
    PMWIN_CAP - pmwin_count()
}

/// 探针成像（合成真机裁决注入——TCG 域观测 RealMachine 成像路径；
/// 零虚构：探针域仅语义核成像面，不宣称真机实测值——挂账远线不变）。
pub fn probe_materialize() -> usize {
    boot_gate_with(Some(ostd::hw::cpuid::ReconWindow::RealMachine))
}

/// 探针收场（复核域清场快捷面——retire_all 直通）。
pub fn probe_retire() -> usize {
    retire_all()
}

/// 快照（六槽全谱拷出——t221 断言面 + 证据行消费）。
pub fn snapshot(out: &mut [PmWinSlot; PMWIN_CAP]) {
    let w = PMWINS.lock();
    *out = *w;
}

/// 判定存疑探针（None 裁决注入——三源不一致域零成像 fail-visible
/// 主证：bit24=0 无锚 → 判定核 None → 全缺）。
pub fn probe_undetermined() -> usize {
    boot_gate_with(None)
}
