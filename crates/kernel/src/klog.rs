//! klog —— 内核结构化日志环形账面（M64-KLOG 笔146——日志域续域开工）。
//!
//! 动机：kernel 侧诊断线此前均为裸 `writeln!(log, …)` 直发（DualLog 行
//! 缓冲），无等级/无域标签/无时间戳/无保留账面——串口证据丢失即历史丢
//! 失（census 账面只承载自检判定，不承载诊断流）。klog 提供内核侧第
//! 一张结构化日志账面：
//! ①等级四域（ERROR/WARN/INFO/DEBUG——数值越小越严重）；
//! ②域标签（`&'static str` 静态零拷贝——net/fs/gui/usb/…）；
//! ③毫秒时间戳（ostd::time::now_ms——M42-WAYCOMP19 时间源同谱）；
//! ④定容零堆环形覆盖（KLOG_CAP 32 目——满环覆写最旧，WRAP 计数承日）；
//! ⑤楼层过滤（emit 时抑制——SUPP 计数；快照面等级/域双过滤消费）。
//!
//! 上下文安全性：SpinLock 账面（任务域发射——ISR 域发射挂账如实记档，
//! 异常/panic 现场直写走 census 无锁纪律，不进本账面）。

use core::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use ostd::sync::SpinLock;

/// 等级常量（数值越小越严重——filter 语义 = 楼层 F 存 level ≤ F）。
/// ERROR/WARN 两档由消费方按值取用（t219 数值轮转域）——全谱在档。
#[allow(dead_code)]
pub const KLOG_LEVEL_ERROR: u8 = 0;
/// WARN 等级。
#[allow(dead_code)]
pub const KLOG_LEVEL_WARN: u8 = 1;
/// INFO 等级。
pub const KLOG_LEVEL_INFO: u8 = 2;
/// DEBUG 等级（最不严重）。
pub const KLOG_LEVEL_DEBUG: u8 = 3;
/// 等级域上界（界域闸——越界 emit 拒收 fail-visible）。
pub const KLOG_LEVEL_MAX: u8 = 3;

/// 环容量（32 目——定容零堆；census 256 件账面同量级裁量）。
pub const KLOG_CAP: usize = 32;
/// 单条目消息承载上界（96 B——DualLog 行缓冲 512 B 的短行裁剪域；
/// 超长截断计账零静默——len 承载实际字节数）。
pub const KLOG_MSG_CAP: usize = 96;

/// 单条目（定容零堆——domain 为 `&'static str` 静态标签零拷贝）。
#[derive(Clone, Copy)]
pub struct KlogEntry {
    /// 单调流水号（1 起——emit 分配，抑制域不占号）。
    pub seq: u64,
    /// 等级（KLOG_LEVEL_* 常量域）。
    pub level: u8,
    /// 毫秒时间戳（now_ms 承接——同拍批粒度口径；M65-KLOGOUT 笔149
    /// ts_ms 直读面兑现：format_line 行成像 + SYS_KLOG_CLOCK 同源
    /// 直读——直读挂账摘牌）。
    pub ts_ms: u64,
    /// 域标签（静态零拷贝——"net"/"fs"/"gui"/…）。
    pub domain: &'static str,
    /// 消息有效字节数（≤ KLOG_MSG_CAP——超长截断）。
    pub len: usize,
    /// 消息字节域（ASCII 证据行短行纪律同谱）。
    pub msg: [u8; KLOG_MSG_CAP],
}

impl KlogEntry {
    /// 消息只读视图（快照消费面）。
    pub fn text(&self) -> &[u8] {
        &self.msg[..self.len]
    }
}

/// 环账面（SpinLock 承载——任务域发射纪律）。
struct Ring {
    entries: [Option<KlogEntry>; KLOG_CAP],
    head: usize,
    count: usize,
}

static RING: SpinLock<Ring> = SpinLock::new(Ring {
    entries: [None; KLOG_CAP],
    head: 0,
    count: 0,
});

/// 楼层（存 level ≤ F——默认 DEBUG 全存）。
static FLOOR: AtomicU8 = AtomicU8::new(KLOG_LEVEL_DEBUG);
/// 流水号铸造器。
static SEQ_N: AtomicU64 = AtomicU64::new(0);
/// 入账累计（抑制域不占号不计）。
static EMIT_N: AtomicU64 = AtomicU64::new(0);
/// 楼层抑制累计（emit 时被过滤的拍数）。
static SUPP_N: AtomicU64 = AtomicU64::new(0);
/// 环满覆写累计（满环后每入账恰一计）。
static WRAP_N: AtomicU64 = AtomicU64::new(0);

/// 楼层注入（emit 时闸——DEBUG 关闭域典型用法）。
pub fn set_floor(level: u8) {
    FLOOR.store(level.min(KLOG_LEVEL_MAX), Ordering::Relaxed);
}

/// 楼层读面（取证面——set_floor 注入域回读对账；本批发射域消费面
/// 挂账随批）。
#[allow(dead_code)]
pub fn floor() -> u8 {
    FLOOR.load(Ordering::Relaxed)
}

/// 账面统计三元组（入账 / 楼层抑制 / 环满覆写——t219 对账域）。
pub fn stats() -> (u64, u64, u64) {
    (
        EMIT_N.load(Ordering::Relaxed),
        SUPP_N.load(Ordering::Relaxed),
        WRAP_N.load(Ordering::Relaxed),
    )
}

/// 发射（等级 + 静态域标签 + 短行消息）：入账返回 true。楼层过滤拍
/// 返回 true 但零入账（SUPP 计数——合法抑制域非错误）；等级越界拒收
/// fail-visible 返回 false。
pub fn emit(level: u8, domain: &'static str, msg: &str) -> bool {
    if level > KLOG_LEVEL_MAX {
        return false; // 等级域界闸
    }
    if level > FLOOR.load(Ordering::Relaxed) {
        SUPP_N.fetch_add(1, Ordering::Relaxed);
        return true; // 楼层抑制（合法域——计账零静默）
    }
    let mut e = KlogEntry {
        seq: SEQ_N.fetch_add(1, Ordering::Relaxed) + 1,
        level,
        ts_ms: ostd::time::now_ms(),
        domain,
        len: msg.len().min(KLOG_MSG_CAP),
        msg: [0; KLOG_MSG_CAP],
    };
    e.msg[..e.len].copy_from_slice(&msg.as_bytes()[..e.len]);
    EMIT_N.fetch_add(1, Ordering::Relaxed);
    let mut r = RING.lock();
    if r.count == KLOG_CAP {
        WRAP_N.fetch_add(1, Ordering::Relaxed);
    }
    let h = r.head;
    r.entries[h] = Some(e);
    r.head = (h + 1) % KLOG_CAP;
    if r.count < KLOG_CAP {
        r.count += 1;
    }
    true
}

/// 全量快照（seq 序最旧在前——环满域自 head 起读满 CAP 目）。
pub fn snapshot(out: &mut [KlogEntry]) -> usize {
    let r = RING.lock();
    let start = if r.count == KLOG_CAP { r.head } else { 0 };
    let mut n = 0;
    for i in 0..r.count {
        if n >= out.len() {
            break;
        }
        if let Some(e) = r.entries[(start + i) % KLOG_CAP] {
            out[n] = e;
            n += 1;
        }
    }
    n
}

/// 域标签过滤快照（seq 序——精确匹配）。
pub fn snapshot_domain(domain: &str, out: &mut [KlogEntry]) -> usize {
    let r = RING.lock();
    let start = if r.count == KLOG_CAP { r.head } else { 0 };
    let mut n = 0;
    for i in 0..r.count {
        if let Some(e) = r.entries[(start + i) % KLOG_CAP] {
            if e.domain == domain && n < out.len() {
                out[n] = e;
                n += 1;
            }
        }
    }
    n
}

/// 等级过滤快照（level ≤ max_level 在账——快照面二次闸）。
pub fn snapshot_level(max_level: u8, out: &mut [KlogEntry]) -> usize {
    let r = RING.lock();
    let start = if r.count == KLOG_CAP { r.head } else { 0 };
    let mut n = 0;
    for i in 0..r.count {
        if let Some(e) = r.entries[(start + i) % KLOG_CAP] {
            if e.level <= max_level && n < out.len() {
                out[n] = e;
                n += 1;
            }
        }
    }
    n
}

// ---- 出域消费面（M65-KLOGOUT 笔149——日志域续域：行格式化 + ts_ms
// 直读 + ABI 两号 SYS_KLOG_SNAPSHOT(52)/SYS_KLOG_CLOCK(53) 承接）----

/// 单行格式化承载上界（msg 96 B + 前缀/域/等级段预算 64 B——定容
/// 零堆；域标签超预算段时 msg 尾截断如实承载，零半行契约保持）。
pub const KLOG_LINE_CAP: usize = KLOG_MSG_CAP + 64;

/// 等级名权威表（行格式化 `lvl=` 字段——ERR/WRN/INF/DBG 四域全谱；
/// emit 界闸不变式保证 level ≤ [`KLOG_LEVEL_MAX`]，越界值按最严重
/// 档 ERR 成像——快照域不出越界条目，防御口径如实记档）。
pub fn lvl_name(level: u8) -> &'static str {
    match level {
        KLOG_LEVEL_WARN => "WRN",
        KLOG_LEVEL_INFO => "INF",
        KLOG_LEVEL_DEBUG => "DBG",
        _ => "ERR",
    }
}

/// 无堆十进制写入（ASCII 尾插——buf 容量由调用方前缀预算保证；
/// 返回写入后位置）。
fn put_dec(buf: &mut [u8], pos: &mut usize, mut v: u64) {
    if v == 0 {
        buf[*pos] = b'0';
        *pos += 1;
        return;
    }
    let mut tmp = [0u8; 20];
    let mut n = 0;
    while v > 0 {
        tmp[n] = b'0' + (v % 10) as u8;
        v /= 10;
        n += 1;
    }
    for i in (0..n).rev() {
        buf[*pos] = tmp[i];
        *pos += 1;
    }
}

fn put_bytes(buf: &mut [u8], pos: &mut usize, src: &[u8]) {
    let room = buf.len() - *pos;
    let n = src.len().min(room);
    buf[*pos..*pos + n].copy_from_slice(&src[..n]);
    *pos += n;
}

/// 行格式化（ts_ms 直读消费面——条目毫秒时戳在此首次出域成像）：
/// `[ts=<ms> seq=<n> lvl=<LVL> dom=<d>] <msg>\n`。返回该行需要的
/// 字节数；`out` 容得下时整行写入（**零半行契约**——容不下零写入，
/// 调用方换更大缓冲重试即得整行）。msg 尾截断域：前缀 + 域 + 换行
/// 预算超出 [`KLOG_LINE_CAP`] 时 msg 取余量（截断在行内如实显形
/// ——证据行短行纪律同谱）。
pub fn format_line(e: &KlogEntry, out: &mut [u8]) -> usize {
    let mut line = [0u8; KLOG_LINE_CAP];
    let mut n = 0;
    put_bytes(&mut line, &mut n, b"[ts=");
    put_dec(&mut line, &mut n, e.ts_ms);
    put_bytes(&mut line, &mut n, b" seq=");
    put_dec(&mut line, &mut n, e.seq);
    put_bytes(&mut line, &mut n, b" lvl=");
    put_bytes(&mut line, &mut n, lvl_name(e.level).as_bytes());
    put_bytes(&mut line, &mut n, b" dom=");
    put_bytes(&mut line, &mut n, e.domain.as_bytes());
    put_bytes(&mut line, &mut n, b"] ");
    put_bytes(&mut line, &mut n, e.text());
    if n < line.len() {
        line[n] = b'\n';
        n += 1;
    }
    if out.len() >= n {
        out[..n].copy_from_slice(&line[..n]);
    }
    n
}

/// 行格式化快照（出域消费核——全环 seq 序整行填充 `out`）：返回
/// `(行数, 字节总数)`；`out` 容不下下一整行即停（行界齐整零半行）。
pub fn snapshot_lines(out: &mut [u8]) -> (usize, usize) {
    let mut snaps = [KlogEntry {
        seq: 0,
        level: 0,
        ts_ms: 0,
        domain: "",
        len: 0,
        msg: [0; KLOG_MSG_CAP],
    }; KLOG_CAP];
    let n = snapshot(&mut snaps);
    let mut lines = 0;
    let mut bytes = 0;
    for e in snaps.iter().take(n) {
        let need = format_line(e, &mut []);
        if bytes + need > out.len() {
            break; // 整行容不下——行界停（零半行）
        }
        let _ = format_line(e, &mut out[bytes..]);
        bytes += need;
        lines += 1;
    }
    (lines, bytes)
}

/// SYS_KLOG_SNAPSHOT(52) 慢路径（v0.27——出域消费面承接）：调用方
/// 缓冲经用户域白名单校验后整行填充。EFAULT(14) = 缓冲域外 / 零长 /
/// 连一行都容不下（fail-visible——零静默空读）。成功 = `(行数 << 32)
/// | 字节数`。
pub fn sys_klog_snapshot(buf: u64, buf_len: u64) -> u64 {
    const EFAULT: u64 = 14;
    let Some(dst) = crate::syscall::validate_user_slice_mut(buf, buf_len) else {
        return EFAULT;
    };
    let (lines, bytes) = snapshot_lines(dst);
    if lines == 0 {
        return EFAULT; // 一行都容不下——fail-visible
    }
    ((lines as u64) << 32) | bytes as u64
}

/// SYS_KLOG_CLOCK(53) 慢路径（v0.27——ts_ms 直读面承接）：内核单调
/// 毫秒时钟现值（条目 `ts_ms` 恰取本源——同钟同谱直读）。
pub fn sys_klog_clock() -> u64 {
    ostd::time::now_ms()
}
