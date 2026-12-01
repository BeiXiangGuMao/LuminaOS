//! 早期控制台：VGA 文本（80×25）+ COM1 串口（115200 8N1）双通道。
//!
//! 约定：内核控制台输出使用 ASCII——VGA 文本模式字体为 CP437，仅含
//! Latin-1 图形集；中文诊断文本一律记录在宿主侧开发日志
//! （lumina-build/logs/devlog.md），不写入内核串口/屏幕路径。
//!
//! 硬件访问全部经由 [`ostd::hw`] 的 safe 包装；本模块自身零 unsafe。
//!
//! **行级发射纪律**（M57-SERLOCK t175——t124 撕行实录收口域）：SMP
//! 多核并发写串口曾发生真实撕行（t124 长稳窗：AP 免分配直写 × BSP
//! DualLog 行中交错——行中字节级交叠实录在案）。收口三车道：
//! ① [`SERIAL_LINE_LOCK`] 行级锁（irqsave 语义——持锁窗 cli 封中断，
//!    同核 ISR 不得行中插入；跨核自旋互斥）+ [`serial_line_write`]
//!    整行原子发射车道；② [`DualLog`] 行缓冲整行发射（行中零让出）；
//! ③ raw 车道（[`serial_log_bytes`]/[`serial_send_raw`]）保留给
//!    ISR/panic/anomaly 语境——**raw 禁入纪律**：中断上下文与 panic
//!    路径不得触碰行锁（持锁者被本核中断打断 + ISR 等锁 = 死锁模式，
//!    ostd 锁看门狗 M19-① 同款取证面），遇行锁持有者时 raw 字节在
//!    行间让出窗口落笔（v0 口径：ISR 取证行短且稀，行级判据以锁定
//!    车道为准）。行锁为叶子锁：持锁窗不得再取任何其他锁。

use core::fmt;
use core::sync::atomic::{AtomicBool, Ordering};

use ostd::console::Console;
use ostd::hw::intr;
use ostd::hw::ports;
use ostd::hw::vga_text;

/// VGA 默认属性：黑底白字。
const ATTR: u16 = 0x0F00;

/// VGA 文本控制台：内部维护光标，满行换行、满屏滚动。
pub struct VgaConsole {
    row: usize,
    col: usize,
}

impl VgaConsole {
    /// 清屏并复位光标。
    pub fn new() -> Self {
        for i in 0..vga_text::COLS * vga_text::ROWS {
            vga_text::write_cell(i, (b' ' as u16) | ATTR);
        }
        Self { row: 0, col: 0 }
    }

    fn newline(&mut self) {
        self.col = 0;
        self.row += 1;
        if self.row >= vga_text::ROWS {
            self.scroll();
        }
    }

    fn scroll(&mut self) {
        for r in 1..vga_text::ROWS {
            for c in 0..vga_text::COLS {
                let cell = vga_text::read_cell(r * vga_text::COLS + c);
                vga_text::write_cell((r - 1) * vga_text::COLS + c, cell);
            }
        }
        for c in 0..vga_text::COLS {
            vga_text::write_cell(
                (vga_text::ROWS - 1) * vga_text::COLS + c,
                (b' ' as u16) | ATTR,
            );
        }
        self.row = vga_text::ROWS - 1;
    }

    fn putc(&mut self, ch: char) {
        if ch == '\n' {
            self.newline();
            return;
        }
        let idx = self.row * vga_text::COLS + self.col;
        vga_text::write_cell(idx, ((ch as u32 & 0xFF) as u16) | ATTR);
        self.col += 1;
        if self.col >= vga_text::COLS {
            self.newline();
        }
    }
}

impl Default for VgaConsole {
    fn default() -> Self {
        Self::new()
    }
}

impl Console for VgaConsole {
    fn write_str(&mut self, s: &str) {
        for ch in s.chars() {
            self.putc(ch);
        }
    }
}

impl fmt::Write for VgaConsole {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        Console::write_str(self, s);
        Ok(())
    }
}

/// COM1 串口（0x3F8）。
pub struct SerialPort {
    base: u16,
}

impl SerialPort {
    /// 基址 0x3F8 的 COM1。
    pub fn com1() -> Self {
        Self { base: 0x3F8 }
    }

    /// 初始化：115200 波特、8N1、FIFO 使能。
    pub fn init(&self) {
        ports::write_u8(self.base + 1, 0x00); // 关中断（轮询驱动）
        ports::write_u8(self.base + 3, 0x80); // DLAB=1
        ports::write_u8(self.base, 0x01); // 除数低 8 位：1 → 115200
        ports::write_u8(self.base + 1, 0x00); // 除数高 8 位
        ports::write_u8(self.base + 3, 0x03); // 8N1，DLAB=0
        ports::write_u8(self.base + 2, 0xC7); // FIFO 使能并清空
        ports::write_u8(self.base + 4, 0x0B); // RTS/DSR/OUT2
    }

    fn send(&self, b: u8) {
        while ports::read_u8(self.base + 5) & 0x20 == 0 {
            core::hint::spin_loop();
        }
        ports::write_u8(self.base, b);
    }
}

/// 系统调用 SYS_LOG 直写路径：免分配逐字节输出（控制字符过滤为 '.'）。
/// M34-D2 消费面切换：翻译核外移 [`quill::console::translate_log_bytes`]
/// （纯函数面，宿主对账在库）——本函数保持电气发送域（端口 I/O），
/// 逐字节语义与 M13-② 原核同构（quill golden 对账）。
pub fn serial_log_bytes(bytes: &[u8]) {
    let sp = SerialPort::com1();
    quill::console::translate_log_bytes(bytes, |b| sp.send(b));
}

/// 原始字节直写（TLV 帧回传用）：不做任何控制字符翻译。
pub fn serial_send_raw(bytes: &[u8]) {
    let sp = SerialPort::com1();
    for &b in bytes {
        sp.send(b);
    }
}

/// 尝试从 COM1 读一字节（LSR 就绪位轮询；无数据返回 None）。
pub fn serial_try_read() -> Option<u8> {
    let sp = SerialPort::com1();
    if ports::read_u8(sp.base + 5) & 0x01 != 0 {
        Some(ports::read_u8(sp.base))
    } else {
        None
    }
}

// ---------------------------------------------------------------------------
// 行级锁 + 整行原子发射车道（M57-SERLOCK t175——t124 撕行实录收口域）
// ---------------------------------------------------------------------------

/// 串口行级锁（全局唯一——跨核 + 本核 ISR 双域互斥）。
///
/// irqsave 语义：`lock()` 先记忆本核 IF 状态并 `cli`，再 CAS 抢锁——
/// 持锁窗内本核中断不达（同核 ISR 行中插入域封死），跨核写入者自旋
/// 等待（Acquire/Release 配对）。`Drop` 先放锁后按需 `sti` 还原。
/// 死锁纪律：ISR/panic/anomaly 语境禁入（raw 车道承运）；叶子锁——
/// 持锁窗不得取其他锁。
pub struct LineLock {
    held: AtomicBool,
}

/// 行锁持有窗守卫：Drop = 放锁（Release）→ IF 还原。
pub struct LineGuard<'a> {
    lock: &'a LineLock,
    restore_if: bool,
}

impl LineLock {
    /// 创建未持有状态的行锁（const——静态登记面用）。
    pub const fn new() -> Self {
        Self {
            held: AtomicBool::new(false),
        }
    }

    /// 取行锁（irqsave：先 cli 后抢锁；抢锁自旋期间保持 IF=0）。
    pub fn lock(&self) -> LineGuard<'_> {
        let restore_if = intr::if_enabled();
        intr::disable();
        while self
            .held
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        LineGuard {
            lock: self,
            restore_if,
        }
    }

    /// 尝试取行锁（同样 irqsave：失败即还原 IF，零副作用）。
    pub fn try_lock(&self) -> Option<LineGuard<'_>> {
        let restore_if = intr::if_enabled();
        intr::disable();
        match self
            .held
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        {
            Ok(_) => Some(LineGuard {
                lock: self,
                restore_if,
            }),
            Err(_) => {
                if restore_if {
                    intr::enable();
                }
                None
            }
        }
    }

    /// 是否已被持有（断言与诊断面；不做同步判断依据）。
    pub fn is_locked(&self) -> bool {
        self.held.load(Ordering::Relaxed)
    }
}

impl Drop for LineGuard<'_> {
    fn drop(&mut self) {
        // 放锁先于 sti：放锁（Release）先发布临界区写入，后还原 IF。
        self.lock.held.store(false, Ordering::Release);
        if self.restore_if {
            intr::enable();
        }
    }
}

/// 全局串口行级锁（t124 收口事实源——DualLog 行发射 / AP 直写域 /
/// 跨核竞速自检三方共用）。
pub static SERIAL_LINE_LOCK: LineLock = LineLock::new();

/// 整行原子发射车道：整行持锁一次发射（CRLF 换行规范与
/// [`SerialPort`] 一致）。零分配——调用方给行字节（不含结尾 \n，
/// 本车道补发）；ISR/panic 禁入（raw 车道承运）。
pub fn serial_line_write(line: &[u8]) {
    let _g = SERIAL_LINE_LOCK.lock();
    serial_line_locked_emit(line);
}

/// 持锁发射臂（调用方已持 [`SERIAL_LINE_LOCK`]——竞速域驻留垫 +
/// 发射同窗用；独立调用者请走 [`serial_line_write`]）。
pub fn serial_line_locked_emit(line: &[u8]) {
    let sp = SerialPort::com1();
    for &b in line {
        if b == b'\n' {
            sp.send(b'\r');
        }
        sp.send(b);
    }
    sp.send(b'\r');
    sp.send(b'\n');
}

impl Console for SerialPort {
    fn write_str(&mut self, s: &str) {
        for &b in s.as_bytes() {
            if b == b'\n' {
                self.send(b'\r'); // 串口侧换行规范为 CRLF
            }
            self.send(b);
        }
    }
}

impl fmt::Write for SerialPort {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        Console::write_str(self, s);
        Ok(())
    }
}

/// 双通道启动日志：先串口（宿主断言面），后 VGA（现场观察面）。
///
/// 行级发射（t175）：串口侧按行缓冲——`write_str` 分片写入行缓冲，
/// 行满（容量界）或遇 `\n` 时整行持 [`SERIAL_LINE_LOCK`] 一次发射
/// （行中零让出——跨核/AP 直写域撕行域收口）；VGA 侧按原分片写出
/// （BSP 专属域，无跨核竞争）。行缓冲容量 512 B——超出界即整行提前
/// 发射（长行拆多段原子行，行级判据仍以每段整行为准；证据行紧凑
/// ASCII 纪律 M53 收尾既录——长中文行字节丢弃雷同源规避）。
pub struct DualLog {
    vga: VgaConsole,
    serial: SerialPort,
    line_buf: [u8; LINE_BUF_CAP],
    line_len: usize,
}

/// 行缓冲容量（512 B——证据行 ASCII 纪律下的 4 倍余量）。
const LINE_BUF_CAP: usize = 512;

impl DualLog {
    /// 初始化两路硬件控制台（清屏 + 串口参数复位）。
    pub fn new() -> Self {
        let serial = SerialPort::com1();
        serial.init();
        Self {
            vga: VgaConsole::new(),
            serial,
            line_buf: [0u8; LINE_BUF_CAP],
            line_len: 0,
        }
    }

    /// 整行原子发射：行缓冲内容持行锁一次出域（含结尾 CRLF），随后
    /// 清空行缓冲。零分配。
    fn flush_line(&mut self) {
        if self.line_len == 0 {
            return;
        }
        let _g = SERIAL_LINE_LOCK.lock();
        for &b in &self.line_buf[..self.line_len] {
            if b == b'\n' {
                self.serial.send(b'\r');
            }
            self.serial.send(b);
        }
        // 行尾无 \n 的分段提前发射（容量界拆段）才补 CRLF；行内已含
        // \n 者循环内已按 CRLF 规范出域，不再追加（双 CRLF 边角守卫）。
        if self.line_buf[self.line_len - 1] != b'\n' {
            self.serial.send(b'\r');
            self.serial.send(b'\n');
        }
        self.line_len = 0;
    }
}

impl Default for DualLog {
    fn default() -> Self {
        Self::new()
    }
}

impl Console for DualLog {
    fn write_str(&mut self, s: &str) {
        // VGA 侧按原分片直写（BSP 专属域）。
        Console::write_str(&mut self.vga, s);
        // 串口侧行缓冲整行发射：逐字节入缓冲，遇 \n 即行界发射。
        for &b in s.as_bytes() {
            if b == b'\n' {
                self.line_buf[self.line_len] = b'\n';
                self.line_len += 1;
                self.flush_line();
            } else {
                if self.line_len == LINE_BUF_CAP {
                    // 容量界：整行提前发射（拆段原子——判据仍整行）。
                    self.flush_line();
                }
                self.line_buf[self.line_len] = b;
                self.line_len += 1;
            }
        }
    }
}

impl fmt::Write for DualLog {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        Console::write_str(self, s);
        Ok(())
    }
}
