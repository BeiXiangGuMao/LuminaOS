//! M22-① 败点名内化：自检 census 面（无锁原子计数 + 单行短发射）。
//!
//! 动机（串口丢线盲区）：批跑环境中 QEMU 进程被宿主清理或双核串口交叠
//! 时，长进度/转储行最易丢失——事后尸检只见「无判定行无 fault 行」的
//! 腰斩轮（M20 批 t39 两连杀即实例），败点无从定位。census 把败点信息
//! 内化进内核计数行：
//! ①每 8 项由 report 发射一行 ≤60B 短行（丢行窗口 ≤8 项）；
//! ②fault_hook 入口在任何长转储之前先落 census 短行（转储多行丢失时
//!   项号+vector+rip 定位信息仍在）；
//! ③任何退出路径（kernel_exit，含成功/失败/fail_exit/panic）写调试口
//!   之前必落一行终局 census。
//!
//! 上下文安全性：全原子操作、无锁、无分配——可在异常/panic 现场直写
//! （fault_hook / kernel_exit 均可能处于不可信现场）。

use core::fmt;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// 已完成判定的自检项数（第 N 项 report 后 = N；1..=63）。
static SEQ: AtomicU32 = AtomicU32::new(0);
/// 累计 PASS 项数。
static PASS_N: AtomicU32 = AtomicU32::new(0);
/// 累计 FAIL 项数。
static FAIL_N: AtomicU32 = AtomicU32::new(0);
/// 首败项号（0 = 无）。
static FF_T: AtomicU32 = AtomicU32::new(0);
/// 首败签名：0=无；0xFFFF_FFFF=自检断言败；其余=异常 vector。
static FF_VEC: AtomicU32 = AtomicU32::new(0);
/// 首败异常 rip（仅异常面；断言败为 0）。
static FF_RIP: AtomicU64 = AtomicU64::new(0);

/// 自检断言败签名（非异常 vector——x86 异常 vector 界 ≤32，哨兵取满值）。
const VEC_ASSERT: u32 = 0xFFFF_FFFF;

/// 逐件账单位图字数（M63-LOGARC 笔140——4×64 = 256 件容量定容域；
/// **M83-RTL8152DP 笔4 扩容 4→8 字（512 件）**：自检总数 257 越 256
/// 界——T214-SELF 首割揭雷实录；t 号即件号：bit N-1 = 第 N 件 FAIL 位）。
const FAILMAP_WORDS: usize = 8;
/// 逐件账单位图（t214 LEDGER 域事实源——record fail 拍置位，全账
/// 历史零覆写；dump 面逐件展开行）。全原子——census 无锁纪律同谱。
static FAILMAP: [AtomicU64; FAILMAP_WORDS] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];

/// report 每项判定后调用：记账并返回项号（1..=63）。
pub fn record(ok: bool) -> u32 {
    let n = SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    if ok {
        PASS_N.fetch_add(1, Ordering::Relaxed);
    } else {
        FAIL_N.fetch_add(1, Ordering::Relaxed);
        // 逐件账单置位（t 号 → bit——定容界域守卫：t ≤ 512 域，越界
        // 件号零置位零扰动 fail-visible 尾随计数面）。
        let t = n as usize;
        if (1..=FAILMAP_WORDS * 64).contains(&t) {
            FAILMAP[(t - 1) / 64].fetch_or(1 << ((t - 1) % 64), Ordering::Relaxed);
        }
        // 首败回填：CAS 防 later 败覆盖（first-fail 语义）
        let _ = FF_T.compare_exchange(0, n, Ordering::Relaxed, Ordering::Relaxed);
        let _ = FF_VEC.compare_exchange(0, VEC_ASSERT, Ordering::Relaxed, Ordering::Relaxed);
    }
    n
}

/// FAIL_N 计数读面（t214 LEDGER 恒等式对账域——census 无锁纪律同谱
/// 原子读）。
pub fn fail_n() -> u32 {
    FAIL_N.load(Ordering::Relaxed)
}

/// 逐件账单 FAIL 位计数（t214 LEDGER 对账域——位图 popcount 与
/// FAIL_N 计数恒等式事实源）。
pub fn fail_popcount() -> u32 {
    FAILMAP
        .iter()
        .map(|w| w.load(Ordering::Relaxed).count_ones())
        .sum()
}

/// 逐件账单 dump（t214 DUMP 域——FAIL 位展开件号列表行：
/// `LUMINA-T214-DUMP fail_t=100,105,203`；全零域 = `fail_t=none`
/// 空账金值行——单行短发射纪律同谱）。
pub fn fail_map_dump(w: &mut impl fmt::Write) {
    let _ = write!(w, "LUMINA-T214-DUMP fail_t=");
    let mut any = false;
    for (wi, word) in FAILMAP.iter().enumerate() {
        let bits = word.load(Ordering::Relaxed);
        for b in 0..64 {
            if bits & (1 << b) != 0 {
                let _ = write!(w, "{}{}", if any { "," } else { "" }, wi * 64 + b + 1);
                any = true;
            }
        }
    }
    if !any {
        let _ = write!(w, "none");
    }
    let _ = writeln!(w);
}

/// 周期发射判据：每 8 项（8/16/.../56）——末项 63 由 kernel_exit 终局行
/// 兜底，不再重复发射。
pub fn periodic(n: u32) -> bool {
    n != 0 && n.is_multiple_of(8)
}

/// fault_hook 入口调用：回填异常签名（首败语义）——必须先于一切转储。
/// 当前项 = 已完成 SEQ + 1（fault 发生在第 SEQ+1 项执行中）。
pub fn fault_mark(vector: u64, rip: u64) {
    let _ = FF_T.compare_exchange(
        0,
        SEQ.load(Ordering::Relaxed) + 1,
        Ordering::Relaxed,
        Ordering::Relaxed,
    );
    let _ = FF_VEC.compare_exchange(
        0,
        (vector & 0xFFFF) as u32,
        Ordering::Relaxed,
        Ordering::Relaxed,
    );
    FF_RIP.store(rip, Ordering::Relaxed);
}

/// 单行 census 写出（≤64B）：任何通道（DualLog / 裸串口）。
/// 行格式：`LUMINA-CENSUS n<p> p<p> f<f> ff<t> v<vec> r<rip>`。
pub fn write_to(w: &mut impl fmt::Write) {
    let _ = writeln!(
        w,
        "LUMINA-CENSUS n{} p{} f{} ff{} v{:#x} r{:#x}",
        SEQ.load(Ordering::Relaxed),
        PASS_N.load(Ordering::Relaxed),
        FAIL_N.load(Ordering::Relaxed),
        FF_T.load(Ordering::Relaxed),
        FF_VEC.load(Ordering::Relaxed),
        FF_RIP.load(Ordering::Relaxed),
    );
}

// ---------------------------------------------------------------------------
// M68-BOOTPROF：逐件耗时台账（启动速度画像——单事实源 = report 调用点）
// ---------------------------------------------------------------------------

/// 逐件耗时（ms；件号 → 下标 N-1）。u32 上界 ~49 天，单件自检足够。
static DUR_MS: [AtomicU32; 512] = [const { AtomicU32::new(0) }; 512];
/// 上次 report 时刻（ms；0 = 台账未起——首件耗时含引导前段）。
static LAST_MS: AtomicU64 = AtomicU64::new(0);

/// report 调用点记时：件 N 耗时 = 本次 report 时刻 − 上次 report 时刻
/// （报告行本身的串口发射开销归入本件——画像口径如实）。
pub fn timing_record(n: u32) {
    let now = ostd::time::now_ms();
    let last = LAST_MS.swap(now, Ordering::Relaxed);
    let dt = now.saturating_sub(last) as u32;
    let i = (n as usize).wrapping_sub(1);
    if i < DUR_MS.len() {
        DUR_MS[i].store(dt, Ordering::Relaxed);
    }
}

/// 耗时画像写出：总耗时 + 最慢 TOP12 单行（`LUMINA-BOOTPROF total=…
/// top=t28:87342,t112:…`）。零分配/原子读面——终局路径可调用。
pub fn timing_top(w: &mut impl fmt::Write) {
    let mut pairs: [(u32, u32); 12] = [(0, 0); 12];
    let mut total: u64 = 0;
    for (i, slot) in DUR_MS.iter().enumerate() {
        let v = slot.load(Ordering::Relaxed) as u64;
        total += v;
        let v = v as u32;
        if v > pairs[11].1 {
            let mut j = 11;
            while j > 0 && pairs[j - 1].1 < v {
                pairs[j] = pairs[j - 1];
                j -= 1;
            }
            pairs[j] = (i as u32 + 1, v);
        }
    }
    let _ = write!(w, "LUMINA-BOOTPROF total={total}ms top=");
    let mut any = false;
    for (t, ms) in pairs {
        if ms == 0 {
            continue;
        }
        let _ = write!(w, "{}t{t}:{ms}ms", if any { "," } else { "" });
        any = true;
    }
    if !any {
        let _ = write!(w, "none");
    }
    let _ = writeln!(w);
}
