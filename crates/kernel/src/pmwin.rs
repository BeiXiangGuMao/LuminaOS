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
