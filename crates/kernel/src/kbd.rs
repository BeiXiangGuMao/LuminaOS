//! PS/2 键盘驱动（M23-①）——scancode set 1 翻译 + 无锁按键环形缓冲。
//!
//! 分层纪律：IRQ1 桩（ostd）读 scancode 后转交本模块钩子；翻译、
//! 环形缓冲、与 tty 的衔接全部在本模块。缓冲 = [`SpscRing`]（单生产
//! 者 = BSP IRQ1 桩体，单消费者 = tty 读侧），生产侧仅在 ISR 语境、
//! 消费侧仅在任务语境，各自单线程推进——SPSC 契约成立。
//!
//! **双车道分域**（M42-WAYCOMP17 笔⑰——kbd→waycomp 转接臂落域）：
//! IRQ1 桩体转交点双投递——〔tty 车道 [`feed`]：scancode → 翻译 →
//! ASCII 控制面 → [`KBD_RING`]（既有，行规程读侧消费）〕+〔waycomp
//! 车道 [`forward_waycomp`]：键态语义直传（释放位剥离 → state 0/1
//! 编码）→ [`crate::waycomp::input_key_isr`] ISR 臂（会话环 drain
//! 消费）。两车道独立消费互不相扰；ISR 语境纪律由臂面承载（内核语
//! 境旗随批 + try_lock 有界退避随批——waycomp 模块文档同源）。
//!
//! 驱动旁路缩编首割（M31-N1）：scancode set 1 翻译面 crate 化外移至
//! `morse`（纯函数零依赖零 IO——ADR-0004 混合态渐进第一块可移动物）；
//! 本模块保留电气/机制面（IRQ1 钩子、环形缓冲、Shift 态寄存、注入面）。
//!
//! 自检注入面 [`inject`]：与 ISR 钩子走同一入环函数（差异仅触发源），
//! t64 据此对「scancode → 翻译 → 行规程 → 读侧」全链做活体断言，
//! 不依赖批跑环境的真实键入。**ISR 臂面 [`inject_isr`]**（笔⑰）：与
//! IRQ1 桩体全谱同路径（on_scancode 双车道——feed + 转接臂，差异仅
//! 触发源），t118 据此对 ISR 臂全链做活体断言。
//!
//! **PS/2 aux（IRQ12）电气源接线域**（M42-AUX25 笔㉕）：IRQ12 桩体
//! （ostd，源位判读 + 级联双 EOI）→ [`on_aux_byte`] → [`AUX_RING`]
//! 原始字节环（驱动车道——未来 aux 驱动进程消费域）。**双车道扩谱**
//! （笔㉔挂账「kbd.rs 双车道接线随 aux 驱动批次」兑现任务面）：
//! 〔电气车道 [`on_aux_byte`]：IRQ12 桩体 → 原始字节入环〕+
//! 〔指针生产车道 [`aux_pump`]：三字节包状态机（标准 PS/2 兼容鼠
//! 标包：字节 0 bit3 恒 1 + 按钮位 + 溢出位，字节 1/2 = dx/dy 9 位
//! 二补）→ 增量累积光标绝对坐标（屏域钳制）→
//! [`crate::waycomp::input_pointer_motion`] / [`input_pointer_button`]
//! 任务语境生产出线——waycomp 会话环 drain 消费〕。包状态机 = 任务
//! 语境消费域（[`aux_pump`]——waycomp drain 前置泵 + 测试直调双
//! 入口；ISR 语境零重活纪律保持——桩体只做源位判读 + 入环）。溢出
//! 包（bit6/7）整包丢弃 fail-visible（[`AUX_OVF`]）；中包杂码重同
//! 步（[`AUX_RESYNC`]）；注入面 [`inject_aux`] 与 IRQ12 桩体全谱同
//! 路径（t125 活体承载——批跑无鼠标输入无副作用）。
//!
//! **IntelliMouse 轮询命令链域**（M42-WHEEL32 笔㉜）：控制器使能面
//! （ostd ps2 aux_port_enable——0xA8 + 配置 bit1）+ 击键链
//! [`aux_wheel_enable`]（F6×3 复位 + F3 200/200/80 击键 + F4 重使能
//! ——QEMU ps2 口径：mouse_type=3 转化，包从三字节拓四字节）+ ACK
//! 过滤臂（设备 ACK 0xFA/NACK 0xFE 预算窗——[`AUX_ACK_BUDGET`] 预
//! 算内态 0 零旁路丢弃，归零出窗恢复 bit3 契约面）+ 四字节包状态机
//! 扩展（态 4 = 轮增量字节——QEMU type3 口径：字节 3 = dz 8 位二补
//! 〔铁 ±127〕；dz ≠ 0 → axis 事件生产〔120 轮单位——t115 同谱原字
//! 口径〕+ frame 分组终结，dz = 0 零扰不出域）。
//!
//! **Explorer 型别链 + IMEX 族谱解码域**（M43-HWDW40 笔㊺）：
//! [`aux_explorer_enable`]（击键 200/200/80 + 0xF2 identify + F4——
//! **QEMU 10.0.13 判官实况：击键 200/200/80 实切 IMEX type4**
//! 〔hw/input/ps2.c mouse_detect_state 0→1→3→4 域——v0 笔㉜
//! 「mouse_type=3」记载与判官实况分立域随行揭雷如实落账〕）+ ID
//! 门域（预算窗内非 ACK 字节 = 型别应答——[`AUX_ID_RET`] 捕获：
//! 0x04 = IMEX 双旗武装 / 0x03 = wheel 单旗 / 其余 fail-visible）+
//! 族谱解码 [`aux_wheel_family_decode`]（bit6 0x40 旗标域：置位 =
//! dw 横轮 6 位二补 ±31〔QEMU 钳制域〕→ **HORIZONTAL axis** +
//! frame；清零 = dz 竖轮 4 位二补 nibble ±7 + 按钮 4/5 位面
//! bit4/5 → BTN_SIDE/BTN_EXTRA 沿域）——v0 8 位 dz 解码面
//! [`aux_wheel_decode`] 原貌维持（t132/t135 判据面零扰动，双轨
//! 并存；boot 接线切换 M44-AUXW43 笔㊽落域——[`aux_boot_settle`]）。

use morse::{is_release, shift_event, translate};
use ostd::sync::spsc::SpscRing;

/// 按键环形缓冲深度（64 键 = 行编辑充足余量；溢出静默丢弃并计数）。
const KBD_CAP: usize = 64;

/// 无锁按键环（元素 = 翻译后的 ASCII 控制面字节）。
static KBD_RING: SpscRing<u8, KBD_CAP> = SpscRing::new();

/// 环满丢弃计数（取证面：消费者侧读取，溢出可观测）。
pub static KBD_DROP: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// 当前 Shift 按下态（0x2A 左 / 0x36 右；释放位 bit7=1 清除）。
static SHIFT: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// 当前 Ctrl 按下态（0x1D 按下 / 0x9D 释放——M76-DESKED 入列：
/// Ctrl+S 保存键的修饰面寄存。SHIFT 同谱：ISR 语境单写、任务语境
/// 单读，AtomicBool 契约）。
static CTRL: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// 0xE0 前缀挂起态（扩展域双字节序列状态机——M76 入列：方向键族
/// E0 48/50/4B/4D → 哨兵字节。morse 纯翻译面不承载序列状态，状态
/// 机归本电气侧〔SHIFT/CTRL 同族的单字节挂起位〕）。
static E0_PEND: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// 扩展域哨兵字节（E0 前缀 + 第二字节 → 控制台/编辑器消费域；
/// M76-DESKED 批入列。取值域与 ASCII 控制面〔0x00..=0x1F + 可打印
/// 0x20..=0x7E〕零交叠——消费面可安全分流）。
const SENT_UP: u8 = 0x81;
/// 0x82 = Down。
const SENT_DOWN: u8 = 0x82;
/// 0x83 = Left。
const SENT_LEFT: u8 = 0x83;
/// 0x84 = Right。
const SENT_RIGHT: u8 = 0x84;
/// 0x85 = PageUp（M77-DESKED 编辑器自由滚动键面）。
const SENT_PGUP: u8 = 0x85;
/// 0x86 = PageDown。
const SENT_PGDN: u8 = 0x86;
/// 0x87 = Home（行首——与 Ctrl 家族零交叠）。
const SENT_HOME: u8 = 0x87;
/// 0x88 = End（行尾）。
const SENT_END: u8 = 0x88;
/// M79-DESKED 选区键族（Shift + E0 键族 → 高位哨兵 0x89..0x8E：
/// Shift 态在 E0 第二字节拍读取〔Shift 按下是独立 scancode，先于
/// E0 序列到达——拍内已就位〕；与 ASCII 控制面及 0x81..0x88 基族
/// 零交叠，消费面安全分流谱维持）。
const SENT_S_UP: u8 = 0x89;
/// 0x8A = Shift+Down。
const SENT_S_DOWN: u8 = 0x8A;
/// 0x8B = Shift+Left。
const SENT_S_LEFT: u8 = 0x8B;
/// 0x8C = Shift+Right。
const SENT_S_RIGHT: u8 = 0x8C;
/// 0x8D = Shift+Home（选区至行首）。
const SENT_S_HOME: u8 = 0x8D;
/// 0x8E = Shift+End（选区至行尾）。
const SENT_S_END: u8 = 0x8E;

/// 桌面轮档累积器（M77-FILEMAN/DESKED 桌面滚动车道：PS/2 dz / IMEX
/// nibble dz / USB wheel 三源合流，正 = 向上滚动〔QEMU 谱两源同极性〕；
/// 桌面域 10ms 子拍 take-drain 消费〔`desktop_wheel_take`〕，零消费者
/// 累积饱和钳制 ±i16::MAX 防溢出）。ISR/任务双语境写入。
static DESKTOP_WHEEL: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(0);

/// 桌面轮档累积读出并清零（消费面：desktop_input_poll 滚轮车道——
/// 光标所在窗 Files/Editor 视口滚动承载；窗未命中丢弃记档）。
pub fn desktop_wheel_take() -> i32 {
    DESKTOP_WHEEL.swap(0, core::sync::atomic::Ordering::AcqRel)
}

/// 轮档累积写入（饱和钳制防溢出；三源共面）。
fn desktop_wheel_add(dz: i32) {
    if dz == 0 {
        return;
    }
    let cur = DESKTOP_WHEEL.fetch_add(dz, core::sync::atomic::Ordering::AcqRel);
    if cur.abs() > i16::MAX as i32 {
        // 饱和钳制（长期无消费面窗域防溢出——钳回边界值）。
        DESKTOP_WHEEL.store(
            dz.signum() * i16::MAX as i32,
            core::sync::atomic::Ordering::Release,
        );
    }
}

/// t64 取证：中断驱动入环计数（IRQ1 活体触发面，批跑环境通常为 0）。
pub static KBD_IRQ_COUNT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// 初始化：注册 IRQ1 桩钩子（PIC 解 mask 由 interrupts 初始化序负责）。
/// M42-AUX25 笔㉕随批：IRQ12 aux 钩子同序注册（电气源接线就位）。
pub fn init() {
    ostd::interrupt::stubs::set_kbd_hook(on_scancode);
    ostd::interrupt::stubs::set_aux_hook(on_aux_byte);
}

/// IRQ1 桩体转交点（ostd 钩子）：原始 scancode 入口。
fn on_scancode(sc: u8) {
    KBD_IRQ_COUNT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    feed(sc); // tty 车道（既有——scancode → 翻译 → ASCII 控制面）
    forward_waycomp(sc); // waycomp 转接臂车道（笔⑰——键态语义直传）
}

/// waycomp 转接臂出线（M42-WAYCOMP17 笔⑰）：IRQ1 桩体 → waycomp 输
/// 入队列 ISR 臂——键态语义直传（释放位 bit7 剥离 → state 0/1 编码
/// ——waycomp 会话域 modifiers 语义核自带修饰键态机〔笔⑮〕，kbd
/// SHIFT 寄存面为 tty 车道域不跨车道；0xE0 前缀扩展域字节原样直传
/// ——evdev 域外拒收 UNMAPPED 取证 fail-visible，扩展域挂账既录维
/// 持）。ISR 语境纪律由臂面承载（内核语境旗随批 + try_lock 有界退
/// 避随批——[`crate::waycomp::input_key_isr`]）。返回臂受理值（入环
/// 成功 = true；退避耗尽/队满 = false——丢弃域 fail-visible 可辨）。
fn forward_waycomp(sc: u8) -> bool {
    let (code, state) = if sc & 0x80 != 0 {
        (sc & 0x7F, 0u32) // 释放域：bit7 剥离 → state=0
    } else {
        (sc, 1u32) // 按下域：state=1
    };
    crate::waycomp::input_key_isr(code, state)
}

/// 自检/测试注入入口：与 ISR 同路径（feed → 翻译 → 入环）。
pub fn inject(sc: u8) {
    feed(sc);
}

/// 自检/测试注入入口（M42-WAYCOMP17 笔⑰——ISR 臂面）：与 IRQ1 桩体
/// 全谱同路径（on_scancode 三步同序——IRQ 计数随行 + feed + 转接臂，
/// 差异仅触发源；t64 inject 先例同谱扩展——v0 inject 仅 tty 单车道）。
/// 返回臂受理值（t118 据此对 ISR 臂全链做活体断言——(c) 争用域
/// accepted=false 断言消费）。钩子签名约束：on_scancode 保持 fn(u8)
/// 桩体形态——本入口为三步同序展开，路径等价。
pub fn inject_isr(sc: u8) -> bool {
    KBD_IRQ_COUNT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    feed(sc);
    forward_waycomp(sc)
}

/// 统一入口：scancode set 1 翻译 → ASCII 控制面 → 入环。
///
/// 只处理按下事件（bit7=1 的释放事件仅维护 Shift/Ctrl 态）；非映射键
/// 静默忽略。控制面：`\n`（0x1C Enter）、`\x08`（0x0E Backspace）、
/// `\t`（0x0F Tab）、`\x1b`（0x01 Esc）、可打印 ASCII（字母大小写随
/// Shift、数字行符号随 Shift 最小集）。
/// M76-DESKED 扩展面：①E0 前缀双字节序列（方向键四族 → 哨兵
/// 0x81..0x84；多媒体键族域外字节丢弃——morse 域 E0 直传挂账收敛
/// 的 kbd 消费侧首割）；②Ctrl+小写字母 → 控制字节（`b-0x60` ASCII
/// 语义——Ctrl+S = 0x13 编辑器保存键）。
/// 翻译表与事件分类在 `morse`（M31-N1 外移）；Shift/Ctrl/E0 态寄存留
/// 本模块（电气侧相邻状态——ISR 语境单写，任务语境单读，AtomicBool
/// 契约）。
fn feed(sc: u8) {
    // E0 扩展域：首字节挂起；第二字节裁量（方向键 → 哨兵入环；
    // 释放域〔bit7 置位〕与多媒体族域外字节丢弃）。
    if sc == 0xE0 {
        E0_PEND.store(true, core::sync::atomic::Ordering::Relaxed);
        return;
    }
    if E0_PEND.swap(false, core::sync::atomic::Ordering::Relaxed) {
        // M79-DESKED：Shift 态判读（独立 scancode 先到——拍内已就位；
        // Shift+E0 键族 → 选区哨兵族 0x89..0x8E）。
        let sft = SHIFT.load(core::sync::atomic::Ordering::Relaxed);
        let sent = match sc {
            0x48 => Some(if sft { SENT_S_UP } else { SENT_UP }),
            0x50 => Some(if sft { SENT_S_DOWN } else { SENT_DOWN }),
            0x4B => Some(if sft { SENT_S_LEFT } else { SENT_LEFT }),
            0x4D => Some(if sft { SENT_S_RIGHT } else { SENT_RIGHT }),
            // M77-DESKED：编辑器自由滚动键面四族（E0 49/51/47/4F——
            // 释放域 bit7 置位同旧谱丢弃）。
            0x49 => Some(SENT_PGUP),
            0x51 => Some(SENT_PGDN),
            0x47 => Some(if sft { SENT_S_HOME } else { SENT_HOME }),
            0x4F => Some(if sft { SENT_S_END } else { SENT_END }),
            _ => None,
        };
        if let Some(b) = sent {
            if KBD_RING.send(b).is_err() {
                KBD_DROP.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            }
        }
        return;
    }
    if let Some(down) = shift_event(sc) {
        SHIFT.store(down, core::sync::atomic::Ordering::Relaxed);
        return;
    }
    // Ctrl 态寄存（0x1D 按下 / 0x9D 释放——SHIFT 同谱电气侧相邻态）。
    match sc {
        0x1D => {
            CTRL.store(true, core::sync::atomic::Ordering::Relaxed);
            return;
        }
        0x9D => {
            CTRL.store(false, core::sync::atomic::Ordering::Relaxed);
            return;
        }
        _ => {}
    }
    if is_release(sc) {
        return; // 其余释放事件忽略
    }
    let shift = SHIFT.load(core::sync::atomic::Ordering::Relaxed);
    let ctrl = CTRL.load(core::sync::atomic::Ordering::Relaxed);
    if let Some(b) = translate(sc, shift) {
        // Ctrl+小写字母 → 控制字节（仅小写域——其余键随常态翻译
        // 不受 Ctrl 干扰；Ctrl+S = 0x13 保存键首用）。
        let out = if ctrl && b.is_ascii_lowercase() {
            b - 0x60
        } else {
            b
        };
        if KBD_RING.send(out).is_err() {
            KBD_DROP.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// Ctrl 修饰态公共读取面（M79-FILEMAN：Files 窗多选 Ctrl+点击谱——
/// 桌面指针车道与键盘域同源判读）。
pub fn ctrl_held() -> bool {
    CTRL.load(core::sync::atomic::Ordering::Relaxed)
}

/// Shift 修饰态公共读取面（M80-FILEMAN v4：Files 窗范围选 Shift+点击
/// 谱——桌面指针车道与键盘选区域〔0x89..0x8E 哨兵族〕同源判读）。
pub fn shift_held() -> bool {
    SHIFT.load(core::sync::atomic::Ordering::Relaxed)
}

/// 非阻塞单键读取（tty 消费侧）。
pub fn pop() -> Option<u8> {
    KBD_RING.recv()
}

/// 键环非空判定（M41-笔④ tty 阻塞读探针消费面）。
pub fn avail() -> bool {
    !KBD_RING.is_empty()
}

/// 字节直注入（M41-笔④ t100 装置面）：绕过 scancode 翻译直入键环
/// （ASCII 控制面字节——与 feed 出口同域；SPSC 生产者侧 = 注入方
/// 任务语境，批跑无真实键入 = 事实单生产者，契约保持如实登记）。
/// 入环后唤醒 tty 阻塞读等待者（任务语境 wake——先注入后读者时序
/// 由登记窗探针免疫兜底，先读者后注入时序由本唤醒承载）。
pub fn inject_raw(b: u8) {
    if KBD_RING.send(b).is_err() {
        KBD_DROP.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }
    crate::task::wake_tasks(|w| matches!(w, crate::task::WaitWhat::TtyRead));
}

// ---- M42-AUX25 笔㉕：PS/2 aux（IRQ12）电气源接线域 ----

/// aux 原始字节环深度（64 字节 = 包流缓冲余量；溢出丢弃计数显形）。
const AUX_CAP: usize = 64;

/// aux 原始字节环（驱动车道——IRQ12 桩体单生产 ISR 语境 / [`aux_pump`]
/// 单消费任务语境，SPSC 契约成立；注入面批跑域事实单生产者纪律同
/// [`inject_raw`] 先例如实登记）。
static AUX_RING: SpscRing<u8, AUX_CAP> = SpscRing::new();

/// IRQ12 电气源触发计数（t125 静态对账面；批跑环境通常为 0——无鼠
/// 标输入，t64 [`KBD_IRQ_COUNT`] 同口径）。
pub static AUX_IRQ_COUNT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// aux 环满丢弃计数（消费域停滞窗溢出显形——fail-visible）。
pub static AUX_DROP: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// 解码包产出计数（指针生产车道活体取证——t125 断言面）。
pub static AUX_PACKETS: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// 溢出整包丢弃计数（字节 0 bit6/7 溢出位在场——fail-visible）。
pub static AUX_OVF: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// 中包杂码重同步计数（包流对齐失步——bit3 恒 1 契约面）。
pub static AUX_RESYNC: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// aux 光标绝对坐标 x（增量累积 + 屏域钳制——[`crate::fb::WIDTH`]）。
static AUX_CUR_X: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(0);
/// aux 光标绝对坐标 y（增量累积 + 屏域钳制——[`crate::fb::HEIGHT`]；
/// PS/2 dy 正值 = 向上 = 屏 y 递减方向，极性反转在包出口）。
static AUX_CUR_Y: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(0);

/// 上包按钮位（bit0 left / bit1 right / bit2 middle——沿检测寄存面）。
static AUX_BTN_PREV: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// 包状态机态（0 = 等包头 / 1 = 已收包头 / 2 = 已收 dx / 3 = 溢出吞字节）。
static AUX_ST: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
/// 包头暂存（按钮位 + 符号位——出包域消费）。
static AUX_HEAD: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
/// dx 暂存。
static AUX_DX: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
/// dy 暂存（M43-AV12036 笔㊱揭雷②收口——轮询四字节包态 2 转态 4
/// 时 dy 字节落槽：v0 实现把态 4 的 dz 字节兼作 dy 位喂公共臂——
/// dy 字节丢失 + dz 推动光标 y + dz≠0 时零位移闸被穿透，wheel 包
/// 离域 leave → 轴族事件静默。dy/dz 分离后 dz 纯 axis 域承载）。
static AUX_DY: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
/// 溢出包待吞字节计数（包头后 dx/dy 两字节——整包丢弃域）。
static AUX_SKIP: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// 包状态机互斥（[`aux_pump`] 双入口串行化——waycomp drain 前置泵 +
/// 测试直调并发窗；锁窗 = 状态机步进 + 指针生产即放，零嵌套持有：
/// [`crate::waycomp::input_pointer_motion`] 内 IN_MU → SCHED 单向序
/// 在本锁窗内展开，锁序 AUX_ST_MU → IN_MU → SCHED 单向不回环）。
static AUX_ST_MU: ostd::sync::SpinLock<u32> = ostd::sync::SpinLock::new(0);

/// IRQ12 桩体转交点（ostd 钩子）：原始 aux 字节入口（电气车道）。
fn on_aux_byte(b: u8) {
    AUX_IRQ_COUNT.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    if AUX_RING.send(b).is_err() {
        AUX_DROP.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }
    // AuxRead 阻塞唤醒（M42-AUXR3——IRQ12 出字域；接管态下唯一消费
    // 者 = ring3 驱动，ISR 语境 wake_tasks 可达〔CompIn 同谱先例〕）。
    crate::task::wake_tasks(|w| matches!(w, crate::task::WaitWhat::AuxRead));
}

/// 自检/测试注入入口（M42-AUX25 笔㉕）：与 IRQ12 桩体全谱同路径
/// （IRQ 计数随行 + 入环，差异仅触发源；t125 活体承载——v0 批跑无
/// 鼠标输入，事实单生产者纪律同 [`inject_raw`] 先例如实登记）。
pub fn inject_aux(b: u8) {
    on_aux_byte(b);
}

/// aux 光标绝对坐标读面（增量累积域对账——t125 断言面）。
pub fn aux_cursor() -> (i32, i32) {
    (
        AUX_CUR_X.load(core::sync::atomic::Ordering::Acquire),
        AUX_CUR_Y.load(core::sync::atomic::Ordering::Acquire),
    )
}

/// aux 指针按钮位当前态读面（M73 桌面窗口交互域——bit0 左 / bit1 右
/// / bit2 中；`aux_emit_packet` 每包寄存 = 按钮态单一事实源，桌面子
/// 拍轮询消费沿检测）。PS/2 仅变更上报——无包域 = 态保持，读面恒
/// 反映设备当前按钮位。
pub fn aux_buttons() -> u8 {
    AUX_BTN_PREV.load(core::sync::atomic::Ordering::Acquire) as u8 & 0x07
}

/// aux 光标种子放置（M72 桌面输入域）：桌面 face 入场把光标绝对坐标
/// 种到屏幕中心（(0,0) 出厂基线 → 中心——无鼠标域光标可见性 + 首包
/// 位移从中心起步）。仅 seed：不产生 motion 事件、不触按钮沿（纯坐
/// 标寄存——消费域 sprite 服务以同位重注门控零扰动）。
pub fn aux_cursor_place(x: i32, y: i32) {
    let w = crate::fb::width() as i32;
    let h = crate::fb::height() as i32;
    let cx = x.clamp(0, (w - 1).max(0));
    let cy = y.clamp(0, (h - 1).max(0));
    AUX_CUR_X.store(cx, core::sync::atomic::Ordering::Release);
    AUX_CUR_Y.store(cy, core::sync::atomic::Ordering::Release);
    // waycomp 光标权威寄存同位同步（aux_emit_packet 生产核同谱——
    // cursor_store 屏域钳制 + CUR_X/Y 寄存）。
    crate::waycomp::input_cursor_seed(cx, cy);
}

/// aux 计数读面（packets, ovf, resync, drop, irq——t125 全谱对账）。
pub fn aux_counts() -> (usize, usize, usize, usize, usize) {
    (
        AUX_PACKETS.load(core::sync::atomic::Ordering::Acquire),
        AUX_OVF.load(core::sync::atomic::Ordering::Acquire),
        AUX_RESYNC.load(core::sync::atomic::Ordering::Acquire),
        AUX_DROP.load(core::sync::atomic::Ordering::Acquire),
        AUX_IRQ_COUNT.load(core::sync::atomic::Ordering::Acquire),
    )
}

// ---- M42-AUXR3 笔㉚：ring3 aux 驱动消费车道（接管态仲裁域）----

/// 环属主旗（boot 双轨回归锚纪律——默认 false = 内核 aux_pump 车道
/// 持有〔t125 断言面原貌〕；显式声明才移交 ring3 aux-svc-elf 驱动。
/// 声明面 = 内核内部仲裁 [`aux_elf_claim`]——ABI 面不设接管臂，ring3
/// 不可改写环属主）。
static AUX_ELF_OWNED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// 接管声明/释放（内核内部仲裁面——t130 活体显式切换； wahr 冪等）。
pub fn aux_elf_claim(on: bool) {
    AUX_ELF_OWNED.store(on, core::sync::atomic::Ordering::Release);
    // AuxRead 阻塞唤醒（claim 双向——接管放行消费域 / 释放回收哨兵
    // 让步域；wake_tasks 自带 IntWindow，任务语境可达）。
    crate::task::wake_tasks(|w| matches!(w, crate::task::WaitWhat::AuxRead));
}

/// 接管态读面（t130 对账域）。
pub fn aux_elf_owned() -> bool {
    AUX_ELF_OWNED.load(core::sync::atomic::Ordering::Acquire)
}

/// [`SYS_AUX_READ`](bedrock::abi::SYS_AUX_READ) 承接面：ring3 aux 驱
/// 动单字节读出（**阻塞式**——M42-AUXR3 揭雷收口）。三态语义：接管
/// 未声明 → `AUX_RET_NOT_OWNER` 立返后**登记阻塞**（AuxRead 等待——
/// claim 唤醒；v0 轮询口径退役——boot 忙式 idle 环 ~37k polls/s 调度
/// 洪水拉宽 exit_current→Zombie 竞窗〔t95 早退实录〕+ t124 短收）；
/// 接管声明 → 环出单字节 / 环空登记阻塞（on_aux_byte/inject_aux 唤
/// 醒）。探针 = 接管态与环空双读零锁（CompIn 探针同款纪律——SCHED 锁
/// 窗内零 AUX_ST_MU 取锁，锁序 AUX_ST_MU → SCHED 单向保持）。SPSC 单
/// 消费者契约：接管态下唯一消费者 = ring3 驱动（内核 aux_pump 同期零
/// 消费）。返回：字节 0..=255 / AUX_RET_NOT_OWNER / AUX_RET_EMPTY
/// （唤醒后竞窗域——驱动侧让步重试承载）。
pub fn sys_aux_read() -> u64 {
    use bedrock::abi::{AUX_RET_EMPTY, AUX_RET_NOT_OWNER};
    if !AUX_ELF_OWNED.load(core::sync::atomic::Ordering::Acquire) {
        // 未接管：立返哨兵 + 登记 AuxRead 阻塞（claim 唤醒——idle 零
        // CPU 零扰动，RESIDENT/ACCEPT_B 同族形态）。
        crate::task::block_current_unless(crate::task::WaitWhat::AuxRead, true, || {
            !AUX_ELF_OWNED.load(core::sync::atomic::Ordering::Acquire)
        });
        return AUX_RET_NOT_OWNER;
    }
    match AUX_RING.recv() {
        Some(b) => u64::from(b),
        None => {
            // 接管但环空：登记阻塞（on_aux_byte/inject_aux 唤醒）。
            crate::task::block_current_unless(crate::task::WaitWhat::AuxRead, true, || {
                AUX_ELF_OWNED.load(core::sync::atomic::Ordering::Acquire) && AUX_RING.is_empty()
            });
            AUX_RET_EMPTY
        }
    }
}

/// aux 环深度读面（驱动车道待消费字节——t125 排空对账）。
pub fn aux_pending() -> usize {
    AUX_RING.len()
}

// ---- M42-WHEEL32 笔㉜：IntelliMouse 轮询命令链 + 四字节包域 ----

/// 设备 ACK 字节（0xFA——命令/参数确认）。
const AUX_ACK_BYTE: u8 = 0xFA;
/// 设备 NACK/重传字节（0xFE——预算窗内同臂过滤）。
const AUX_NAK_BYTE: u8 = 0xFE;

/// 击键序列（QEMU ps2 口径）：0xF6×3（Set Defaults 复位）、0xF3,200、
/// 0xF3,200、0xF3,80（IntelliMouse 击键——sample_rate 探测态机
/// 200→200→80 命中即 mouse_type=3）、0xF4（Enable Data Reporting
/// ——0xF6 复位会关流式上报，重使能收尾）。长度 10 = 预算窗基数。
pub const WHEEL_KNOCK: [u8; 10] = [0xF6, 0xF6, 0xF6, 0xF3, 200, 0xF3, 200, 0xF3, 80, 0xF4];

/// 轮增量轴值原字步长（v0 口径：每格 120 轮单位——t115 扫掠 -120/-240
/// 同谱原字口径；fixed 24.8 原字直传面，编码器零位移）。
pub const WHEEL_NOTCH_RAW: i32 = 120;

/// 轮询模式旗（击键链成功后置位——包状态机四字节拓域闸；boot 默认
/// false = 三字节标准包，t125 断言面原貌）。
static AUX_WHEEL_MODE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// ACK 过滤预算窗（击键链预期 ACK 数 10 = 7 命令 + 3 参数；泵态 0
/// 消费 0xFA/0xFE 递减，归零出窗恢复 bit3 契约面）。
static AUX_ACK_BUDGET: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// ACK 过滤命中计数（预算窗内 0xFA/0xFE 零旁路丢弃显形——t132 对账）。
pub static AUX_ACK: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// 轮增量轴生产笔数（dz ≠ 0 包的 axis 事件出域计数——t132 断言面；
/// dz = 0 零扰包不计）。
pub static AUX_WHEEL_AXIS: core::sync::atomic::AtomicUsize =
    core::sync::atomic::AtomicUsize::new(0);

/// 轮增量字节解码（QEMU type3 口径：字节 3 = dz 8 位二补〔铁 ±127
/// ——QEMU ps2_mouse_send_packet 钳制域〕；纯函数面——t132 锚单元）。
#[inline]
pub fn aux_wheel_decode(b: u8) -> i32 {
    i32::from(b as i8)
}

/// 击键链（M42-WHEEL32 笔㉜）：控制器使能（0xA8 + 配置 bit1）→
/// ACK 预算窗武装（[`WHEEL_KNOCK`] 长度）→ 击键逐笔写（0xD4 前缀）→
/// 轮询模式置位。任一笔超限即 false fail-visible（预算窗解除——残
/// 窗零遗留）。QEMU 口径：击键命中后 mouse_type=3，包态机四字节拓
/// 域（[`aux_pump`] 态 4）。真硬件差异域（spec 4-bit nibble 口径）远
/// 线既录——宿主判官 QEMU 口径如实登记。
pub fn aux_wheel_enable() -> bool {
    if !ostd::hw::ps2::aux_port_enable() {
        return false;
    }
    AUX_ACK_BUDGET.store(WHEEL_KNOCK.len(), core::sync::atomic::Ordering::Release);
    for &b in WHEEL_KNOCK.iter() {
        if !ostd::hw::ps2::aux_write(b) {
            AUX_ACK_BUDGET.store(0, core::sync::atomic::Ordering::Release);
            return false;
        }
    }
    AUX_WHEEL_MODE.store(true, core::sync::atomic::Ordering::Release);
    true
}

/// 轮询域计数读面（mode, ack_budget, ack, wheel_axis——t132 对账）。
pub fn aux_wheel_counts() -> (bool, usize, usize, usize) {
    (
        AUX_WHEEL_MODE.load(core::sync::atomic::Ordering::Acquire),
        AUX_ACK_BUDGET.load(core::sync::atomic::Ordering::Acquire),
        AUX_ACK.load(core::sync::atomic::Ordering::Acquire),
        AUX_WHEEL_AXIS.load(core::sync::atomic::Ordering::Acquire),
    )
}

// ---- M43-HWDW40 笔㊺：Explorer 型别链 + IMEX 族谱解码域 ----

/// Explorer 型别击键序列（QEMU 10.0.13 判官实况口径）：0xF6×3（Set
/// Defaults——单 ACK 应答面）+ 0xF3,200/0xF3,200/0xF3,80（击键——
/// **QEMU ps2.c mouse_detect_state 0→1→3→4 实切 IMEX type4**）+
/// 0xF2（identify——应答 ACK + mouse_type 字节）+ 0xF4（重使能收
/// 尾）。长度 11 = 击键笔数 = ACK 数（11 笔各一 ACK——F6×3 + F3/参
/// 数×6 + F2 + F4；ID 应答字节无 ACK，经 ID 门域捕获）。
pub const EXPLORER_KNOCK: [u8; 11] = [0xF6, 0xF6, 0xF6, 0xF3, 200, 0xF3, 200, 0xF3, 80, 0xF2, 0xF4];

/// 设备 identify 应答字节（0x04 = IMEX Explorer / 0x03 = IMPS/2——
/// QEMU AUX_GET_TYPE 应答面 ps2_queue_2(ACK, mouse_type)）。
pub const AUX_ID_IMEX: u8 = 0x04;
const AUX_ID_IMPS2: u8 = 0x03;

/// IMEX 族谱模式旗（ID 门域武装——[`AUX_ID_RET`] = 0x04 时置位；
/// 包态机态 4 分岔族谱解码面，v0 8 位 dz 口径默认 false 维持
/// t132/t135 判据面）。
static AUX_IMEX_MODE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// identify 应答待收旗（[`aux_explorer_enable`] 武装——1 笔应答字
/// 节捕获即解除；预算窗收口随行解除 fail-visible）。
pub static AUX_ID_EXPECT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// identify 应答字节捕获槽（0 = 未捕获——ID 0x03/0x04 非零值域）。
pub static AUX_ID_RET: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// 横轮 dw 域 axis 生产笔数（dw ≠ 0 包的 HORIZONTAL axis 出域计数
/// ——t139 断言面；dw = 0 零扰包不计）。
pub static AUX_HWHEEL: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// 按钮 4/5 沿域计数（IMEX dz 域 bit4/5 → BTN_SIDE/BTN_EXTRA 沿出
/// 线计数——t139 断言面）。
pub static AUX_BTN_HI: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// 按钮 4/5 前态寄存（沿检测面——bit0 = BTN_SIDE / bit1 = BTN_EXTRA）。
static AUX_BTN_HI_PREV: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// IMEX type4 第 4 字节族谱判读（QEMU 10.0.13 ps2.c 实况口径——纯
/// 函数面，t139 锚单元）。返回 (kind, value, hi_btns)：kind 1 = dw
/// 域（bit6 0x40 旗标置位——横轮 6 位二补 ±31〔QEMU 钳制域〕，按
/// 钮位属 dw 值域无定义）；kind 0 = dz 域（竖轮 4 位二补 nibble
/// ±7〔QEMU 钳制域〕+ 按钮 4/5 位面 bit4/5）。
#[inline]
pub fn aux_wheel_family_decode(b: u8) -> (u8, i32, u8) {
    if b & 0x40 != 0 {
        let v = i32::from(b & 0x3F);
        let dw = if v & 0x20 != 0 { v - 64 } else { v };
        (1, dw, 0)
    } else {
        let v = i32::from(b & 0x0F);
        let dz = if v & 0x08 != 0 { v - 16 } else { v };
        (0, dz, (b >> 4) & 0x03)
    }
}

/// Explorer 型别链（M43-HWDW40 笔㊺）：控制器使能（0xA8 + 配置
/// bit1）→ ACK 预算窗武装（击键 11 笔 = 11 ACK）+ ID 门域武装 →
/// 击键逐笔写（0xD4 前缀）。型别武装随 ID 字节到达异步完成
/// （[`aux_pump`] ID 门域捕获——预算窗收口随行解除 fail-visible）。
/// 任一笔写超限即 false fail-visible（预算窗/ID 门解除——残窗零遗
/// 留）。QEMU 10.0.13 判官实况：击键 200/200/80 实切 IMEX type4
/// 〔v0 笔㉜「mouse_type=3」记载分立域随行揭雷如实落账〕，0xF2 应
/// 答 0x04 → wheel + IMEX 双旗武装。真硬件 type3/4 设备对账域（
/// identify ID 逐设备判读——双轨同谱）挂账远线。
pub fn aux_explorer_enable() -> bool {
    if !ostd::hw::ps2::aux_port_enable() {
        return false;
    }
    AUX_ACK_BUDGET.store(EXPLORER_KNOCK.len(), core::sync::atomic::Ordering::Release);
    AUX_ID_EXPECT.store(1, core::sync::atomic::Ordering::Release);
    for &b in EXPLORER_KNOCK.iter() {
        if !ostd::hw::ps2::aux_write(b) {
            AUX_ACK_BUDGET.store(0, core::sync::atomic::Ordering::Release);
            AUX_ID_EXPECT.store(0, core::sync::atomic::Ordering::Release);
            return false;
        }
    }
    true
}

/// Explorer 型别域计数读面（imex_mode, id_ret, hwheel, btn_hi——
/// t139 对账）。
pub fn aux_explorer_counts() -> (bool, usize, usize, usize) {
    (
        AUX_IMEX_MODE.load(core::sync::atomic::Ordering::Acquire),
        AUX_ID_RET.load(core::sync::atomic::Ordering::Acquire),
        AUX_HWHEEL.load(core::sync::atomic::Ordering::Acquire),
        AUX_BTN_HI.load(core::sync::atomic::Ordering::Acquire),
    )
}

// ---- M44-AUXW43 笔㊽：boot wheel/explorer 接线切换域 ----

/// boot 接线切换域（M44-AUXW43 笔㊽——笔㊺挂账「boot wheel/explorer
/// 链接线切换（随 aux 驱动 ring3 批次）」兑现任务面）：Explorer 型别
/// 链 boot 武装（[`aux_explorer_enable`]——0xA8 端口使能 + 击键 11 笔
/// 与 identify 与 F4 重使能）+ 应答窗收口泵（kmain 语境有界泵窗——
/// ACK 预算窗 11 与 ID 门域捕获经 IRQ12 异步入环，本泵排空至预算窗
/// 收口且 ID 门解除；v0「无 boot 使能——真实鼠标 boot 期离线」口径
/// 退役：boot 起鼠标即 type4 IMEX 族谱流式上报在环）。返回
/// (armed, id) 双值：armed = wheel 与 IMEX 双旗武装实况（预算窗收口
/// 且 ID 捕获后读）；id = 型别应答字节（0x04 = IMEX、0x03 = IMPS/2、
/// 零值 = 未捕获 fail-visible——预算窗超限即残窗零武装显形零静默）。
/// 调用域 = kmain boot 语境（中断已在环——IRQ12 出字承接；内核车道
/// 持有期 [`AUX_ELF_OWNED`] = false 原貌，ring3 驱动 idle 让步环零
/// 争抢）。
pub fn aux_boot_settle(ms_budget: u64) -> (bool, usize) {
    let ok = aux_explorer_enable();
    if !ok {
        return (false, 0);
    }
    let dl = ostd::time::now_ms() + ms_budget;
    while (AUX_ACK_BUDGET.load(core::sync::atomic::Ordering::Acquire) > 0
        || AUX_ID_EXPECT.load(core::sync::atomic::Ordering::Acquire) > 0)
        && ostd::time::now_ms() < dl
    {
        aux_pump();
    }
    // M72 流窗收口（实机谱防御）：应答窗超限（实机鼠标 ACK/ID 节奏
    // 慢于 QEMU 判官域——预算窗悬置）时强制归零预算窗 + 解除 ID 门：
    // 悬置窗会把后续真实包流中的 0xFA/0xFE 字节静默吞没（0xFE 是合
    // 法包头字节域——位碰撞谱），流对齐被持续毒化。收口后 3 字节标
    // 准包态机原谱承载（真三键鼠/两键鼠全兼容），fail-visible 语义
    // 不变（armed=false id=0 证据行如实显形）。
    if AUX_ACK_BUDGET.load(core::sync::atomic::Ordering::Acquire) > 0
        || AUX_ID_EXPECT.load(core::sync::atomic::Ordering::Acquire) > 0
    {
        AUX_ACK_BUDGET.store(0, core::sync::atomic::Ordering::Release);
        AUX_ID_EXPECT.store(0, core::sync::atomic::Ordering::Release);
    }
    (
        AUX_WHEEL_MODE.load(core::sync::atomic::Ordering::Acquire)
            && AUX_IMEX_MODE.load(core::sync::atomic::Ordering::Acquire),
        AUX_ID_RET.load(core::sync::atomic::Ordering::Acquire),
    )
}

/// 包出口公共臂（ 笔㉜ 重构面——态 2 三字节直出 / 态 4 四字节拓域
/// 共用）：符号扩展 + 极性反转 + 屏域钳制 + 光标寄存 + motion 生产
/// + 按钮沿检测。返回 (nx, ny)（对账面）。
fn aux_emit_packet(head: u8, dx_raw: u8, dy_raw: u8) -> (i32, i32) {
    let dxi = if head & 0x10 != 0 {
        i32::from(dx_raw) - 256
    } else {
        i32::from(dx_raw)
    };
    let dyi = if head & 0x20 != 0 {
        i32::from(dy_raw) - 256
    } else {
        i32::from(dy_raw)
    };
    let w = crate::fb::width() as i32;
    let h = crate::fb::height() as i32;
    let nx = (AUX_CUR_X.load(core::sync::atomic::Ordering::Acquire) + dxi).clamp(0, w - 1);
    // 正 dy = 向上 = 屏 y 递减（PS/2 极性反转在包出口）。
    let ny = (AUX_CUR_Y.load(core::sync::atomic::Ordering::Acquire) - dyi).clamp(0, h - 1);
    AUX_CUR_X.store(nx, core::sync::atomic::Ordering::Release);
    AUX_CUR_Y.store(ny, core::sync::atomic::Ordering::Release);
    // 指针生产出线（受理域 fail-visible 由 waycomp 计数戳承载——队
    // 满丢弃可辨）。**零位移包零重发**（M43-AV12036 笔㊱揭雷收口——
    // wheel 包 dx=dy=0 的绝对坐标重发 motion(同位) 在消费域 hit-test
    // 下触发离域 leave（光标 (1914,0) 出窗格 → 焦点清零 → 轴族事件
    // 静默——value120 离散步进语义在真实 wheel 路径失活，t135 流内序
    // 锚 [enter,leave,source,frame] 实锤）。零位移 = 光标未动 = 零事
    // 件（官方语义：motion 只在位移域出域）——三/四字节包一致闸；
    // 光标态寄存与按钮沿检测不受闸影响。
    if dxi != 0 || dyi != 0 {
        let _ = crate::waycomp::input_pointer_motion(nx, ny);
    }
    // 按钮沿检测（bit0/1/2 → evdev BTN_LEFT/RIGHT/MIDDLE）。
    let btns = usize::from(head & 0x07);
    let prev = AUX_BTN_PREV.load(core::sync::atomic::Ordering::Acquire);
    for bit in 0..3u32 {
        let mask = 1usize << bit;
        if btns & mask != prev & mask {
            let code = match bit {
                0 => 0x110u32, // BTN_LEFT
                1 => 0x111u32, // BTN_RIGHT
                _ => 0x112u32, // BTN_MIDDLE
            };
            let state = if btns & mask != 0 { 1 } else { 0 };
            let _ = crate::waycomp::input_pointer_button(code, state);
        }
    }
    AUX_BTN_PREV.store(btns, core::sync::atomic::Ordering::Release);
    (nx, ny)
}

/// 指针生产车道（M42-AUX25 笔㉕双车道扩谱任务面；M42-WHEEL32 笔㉜
/// 四字节拓域）：排空 [`AUX_RING`] → ACK 过滤臂（预算窗）→ 包状态
/// 机（三字节标准包 / 四字节轮询包双形态）→ 增量累积光标绝对坐标
/// （屏域钳制）→ [`crate::waycomp::input_pointer_motion`] /
/// [`input_pointer_button`] / dz ≠ 0 时 [`input_pointer_axis`]（120
/// 轮单位原字 + wheel 源）+ [`input_pointer_frame`] 分组终结任务语
/// 境生产出线。返回本轮解码包数。
///
/// 包格式（标准 PS/2 兼容鼠标流——QEMU i8042 第二通道默认形）：
/// 字节 0 = bit3 恒 1 + bit6/7 溢出位 + bit4/5 dx/dy 符号位 +
/// bit0/1/2 左/右/中按钮；字节 1 = dx（9 位二补低 8 位）；字节 2 =
/// dy；轮询模式第 4 字节 = dz 8 位二补（QEMU type3 口径）。正 dy =
/// 向上（屏 y 递减）——极性反转在包出口。
///
/// 调用域 = 任务语境（waycomp drain 前置泵 + t125 直调——ISR 语境
/// 零重活纪律：桩体只做源位判读 + 入环，状态机全谱在此）。互斥 =
/// [`AUX_ST_MU`]（双入口串行化——锁窗内指针/轴生产 IN_MU 单向序展
/// 开，锁序 AUX_ST_MU → IN_MU → SCHED 单向不回环保持）。
pub fn aux_pump() -> usize {
    // M42-AUXR3 笔㉚接管态让步门（boot 双轨回归锚纪律——ring3 驱动
    // 持有期内核车道零消费零争抢：单消费者契约以属主旗承载；显形计
    // 数域 fail-visible，零静默）。
    if AUX_ELF_OWNED.load(core::sync::atomic::Ordering::Acquire) {
        return 0;
    }
    let _g = AUX_ST_MU.lock();
    let mut produced = 0usize;
    while let Some(b) = AUX_RING.recv() {
        // ACK 过滤臂（M42-WHEEL32 笔㉜——击键链预算窗）：0xFA/0xFE
        // 在预算窗内零旁路丢弃（bit3=1 与包头契约碰撞域——预算窗闸
        // 保真实包头语义；归零出窗即恢复契约面）。
        if AUX_ACK_BUDGET.load(core::sync::atomic::Ordering::Acquire) > 0
            && (b == AUX_ACK_BYTE || b == AUX_NAK_BYTE)
        {
            AUX_ACK.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            let left = AUX_ACK_BUDGET.fetch_sub(1, core::sync::atomic::Ordering::Release) - 1;
            if left == 0 {
                // 预算窗收口 = 链收尾——ID 门随行解除（fail-visible：
                // 应答字节未捕获即 [`AUX_ID_RET`] = 0 显形，零静默）。
                AUX_ID_EXPECT.store(0, core::sync::atomic::Ordering::Release);
            }
            continue;
        }
        // ID 门域（M43-HWDW40 笔㊺——Explorer identify 应答捕获）：预
        // 算窗内非 ACK 字节 = 型别应答字节（0x03/0x04——bit3=0 包头
        // 契约外域），捕获即型别武装（0x04 = wheel + IMEX 双旗 / 0x03
        // = wheel 单旗 v0 口径 / 其余 fail-visible 零武装）。
        if AUX_ID_EXPECT.load(core::sync::atomic::Ordering::Acquire) > 0 {
            AUX_ID_RET.store(usize::from(b), core::sync::atomic::Ordering::Release);
            AUX_ID_EXPECT.store(0, core::sync::atomic::Ordering::Release);
            match b {
                AUX_ID_IMEX => {
                    AUX_WHEEL_MODE.store(true, core::sync::atomic::Ordering::Release);
                    AUX_IMEX_MODE.store(true, core::sync::atomic::Ordering::Release);
                }
                AUX_ID_IMPS2 => {
                    AUX_WHEEL_MODE.store(true, core::sync::atomic::Ordering::Release);
                }
                _ => {}
            }
            continue;
        }
        match AUX_ST.load(core::sync::atomic::Ordering::Acquire) {
            0 => {
                if b & 0x08 == 0 {
                    // 包流对齐失步（bit3 恒 1 契约面）——fail-visible
                    // 重同步（字节丢弃，态不变）。
                    AUX_RESYNC.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                } else if b & 0xC0 != 0 {
                    // 溢出包（bit6/7）整包丢弃——包头后 dx/dy（轮询模
                    // 式含 dz 共三字节）吞没域（流对齐保持）。
                    AUX_OVF.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                    let skip = if AUX_WHEEL_MODE.load(core::sync::atomic::Ordering::Acquire) {
                        3
                    } else {
                        2
                    };
                    AUX_SKIP.store(skip, core::sync::atomic::Ordering::Relaxed);
                    AUX_ST.store(3, core::sync::atomic::Ordering::Release);
                } else {
                    AUX_HEAD.store(b, core::sync::atomic::Ordering::Relaxed);
                    AUX_ST.store(1, core::sync::atomic::Ordering::Release);
                }
            }
            1 => {
                AUX_DX.store(b, core::sync::atomic::Ordering::Relaxed);
                AUX_ST.store(2, core::sync::atomic::Ordering::Release);
            }
            2 => {
                // 出包域分岔（笔㉜）：三字节态直出；轮询模式转态 4
                // （dz 字节待收——包长四字节拓域；M43-AV12036 揭雷②
                // 收口——dy 字节落槽 AUX_DY，态 4 出包用真 dy，dz 纯
                // axis 域承载）。
                if AUX_WHEEL_MODE.load(core::sync::atomic::Ordering::Acquire) {
                    AUX_DY.store(b, core::sync::atomic::Ordering::Relaxed);
                    AUX_ST.store(4, core::sync::atomic::Ordering::Release);
                } else {
                    let head = AUX_HEAD.load(core::sync::atomic::Ordering::Relaxed);
                    let dx_raw = AUX_DX.load(core::sync::atomic::Ordering::Relaxed);
                    let _ = aux_emit_packet(head, dx_raw, b);
                    AUX_PACKETS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                    produced += 1;
                    AUX_ST.store(0, core::sync::atomic::Ordering::Release);
                }
            }
            3 => {
                // 溢出吞字节域（3）：dx/dy（轮询模式含 dz）静默吞没
                // ——流对齐保持。
                let left = AUX_SKIP.load(core::sync::atomic::Ordering::Acquire);
                if left <= 1 {
                    AUX_SKIP.store(0, core::sync::atomic::Ordering::Relaxed);
                    AUX_ST.store(0, core::sync::atomic::Ordering::Release);
                } else {
                    AUX_SKIP.store(left - 1, core::sync::atomic::Ordering::Relaxed);
                }
            }
            _ => {
                // 轮增量出包域（4，笔㉜）：公共臂出包〔真 dy——
                // M43-AV12036 揭雷②收口：v0 dz 兼 dy 位退役〕→ 轮增
                // 量域分岔（M43-HWDW40 笔㊺）：IMEX 族谱模式（ID 门
                // 域 0x04 武装）→ [`aux_wheel_family_decode`] 族谱判
                // 读〔bit6 0x40 旗标域：dw 横轮 6 位二补 → HORIZONTAL
                // axis + frame + [`AUX_HWHEEL`]；dz 竖轮 nibble →
                // VERTICAL axis + frame + [`AUX_WHEEL_AXIS`] + 按钮
                // 4/5 沿域 BTN_SIDE/BTN_EXTRA + [`AUX_BTN_HI`]〕；v0
                // wheel 模式（type3 口径判据面——t132/t135 同谱）→ dz
                // 8 位二补解码 VERTICAL axis + frame。轮增量 ≠ 0 生产
                // （120 轮单位原字 + wheel 源前置声明 + frame 分组终
                // 结——t115 扫掠语义同谱：源声明先于轴值，帧标记收束
                // 分组）；增量 = 0 零扰不出域。
                let head = AUX_HEAD.load(core::sync::atomic::Ordering::Relaxed);
                let dx_raw = AUX_DX.load(core::sync::atomic::Ordering::Relaxed);
                let dy_raw = AUX_DY.load(core::sync::atomic::Ordering::Relaxed);
                let _ = aux_emit_packet(head, dx_raw, dy_raw);
                if AUX_IMEX_MODE.load(core::sync::atomic::Ordering::Acquire) {
                    let (kind, val, hi) = aux_wheel_family_decode(b);
                    if kind == 1 {
                        // dw 横轮域（bit6 旗标——按钮位属 dw 值域无
                        // 定义，沿域零触碰）。
                        if val != 0 {
                            use prism::wayland::{AXIS_HORIZONTAL_SCROLL, AXIS_SOURCE_WHEEL};
                            let _ = crate::waycomp::input_pointer_axis(
                                AXIS_HORIZONTAL_SCROLL,
                                val * WHEEL_NOTCH_RAW,
                                AXIS_SOURCE_WHEEL,
                            );
                            let _ = crate::waycomp::input_pointer_frame();
                            AUX_HWHEEL.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                        }
                    } else {
                        // dz 竖轮 nibble 域 + 按钮 4/5 沿域。
                        if val != 0 {
                            use prism::wayland::{AXIS_SOURCE_WHEEL, AXIS_VERTICAL_SCROLL};
                            let _ = crate::waycomp::input_pointer_axis(
                                AXIS_VERTICAL_SCROLL,
                                val * WHEEL_NOTCH_RAW,
                                AXIS_SOURCE_WHEEL,
                            );
                            let _ = crate::waycomp::input_pointer_frame();
                            AUX_WHEEL_AXIS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                            // M77 桌面轮车道合流（正 = 向上滚动）。
                            desktop_wheel_add(val);
                        }
                        let prev_hi = AUX_BTN_HI_PREV.load(core::sync::atomic::Ordering::Acquire);
                        for bit in 0..2u32 {
                            let mask = 1u8 << bit;
                            if hi & mask != prev_hi & mask {
                                let code = if bit == 0 { 0x113u32 } else { 0x114u32 };
                                let state = if hi & mask != 0 { 1 } else { 0 };
                                let _ = crate::waycomp::input_pointer_button(code, state);
                                AUX_BTN_HI.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                            }
                        }
                        AUX_BTN_HI_PREV.store(hi, core::sync::atomic::Ordering::Release);
                    }
                } else {
                    let dz = aux_wheel_decode(b);
                    if dz != 0 {
                        use prism::wayland::{AXIS_SOURCE_WHEEL, AXIS_VERTICAL_SCROLL};
                        let _ = crate::waycomp::input_pointer_axis(
                            AXIS_VERTICAL_SCROLL,
                            dz * WHEEL_NOTCH_RAW,
                            AXIS_SOURCE_WHEEL,
                        );
                        let _ = crate::waycomp::input_pointer_frame();
                        AUX_WHEEL_AXIS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                        // M77 桌面轮车道合流（正 = 向上滚动）。
                        desktop_wheel_add(dz);
                    }
                }
                AUX_PACKETS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                produced += 1;
                AUX_ST.store(0, core::sync::atomic::Ordering::Release);
            }
        }
    }
    produced
}

// ---------------------------------------------------------------------------
// M74-USBPTR：USB 指针设备车道（xHCI HID 合流承载面）
// ---------------------------------------------------------------------------
//
// 意象与分层（PS/2 aux 双车道同谱的 USB 域镜像）：
// - 电气车道（`crate::xhci`）：xHCI 主控 → usb-mouse（boot 4 B rel 报告）
//   + usb-tablet（report 6 B abs 报告）双器件 EP1 IN 真件字节流域；
// - 指针生产车道（本节 [`usb_ptr_poll`]）：桌面常驻环 10ms 子拍调用
//   [`crate::xhci::ptr_poll_peek`] 零忙等悬置轮询（armed 语义——无数据
//   NAK 悬挂零成本，报告到达单目出域）→ [`usb_ptr_consume`] 合流消费
//   （相对域 dx/dy 累积 / 绝对域 0..=0x7FFF 屏域线性映射 → 光标寄存
//   [`AUX_CUR_X`]/[`AUX_CUR_Y`] + [`crate::waycomp::input_pointer_motion`]
//   motion 生产 + 按钮沿检测 [`input_pointer_button`] + 轮轴族
//   [`input_pointer_axis`]——aux_emit_packet 同谱纪律）。
//
// 极性域注记（两源差异——解码面分立承载）：
// - PS/2：正 dy = 向上（屏 y 递减——`aux_emit_packet` 出口反转）；
// - USB HID：正 dy = 向下（屏 y 递增——零反转直加）；
// - USB wheel：QEMU hid_pointer_poll 出口已反极性（+1 = 向上滚动）。

/// USB 指针按钮位域（当前拍——deskwin 按钮车道联合读面，与 PS/2
/// [`aux_buttons`] 按位或合成桌面按钮态）。
static USB_PTR_BTN: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);
/// USB 指针 motion 生产计数（位移非零拍——取证面）。
pub static USB_PTR_MOTIONS: core::sync::atomic::AtomicUsize =
    core::sync::atomic::AtomicUsize::new(0);
/// USB 指针按钮沿计数（取证面）。
pub static USB_PTR_BTNS: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
/// USB 指针轮轴事件计数（取证面）。
pub static USB_PTR_AXES: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
/// USB 指针器件在场位图（bit0 = mouse / bit1 = tablet——System 窗直读面）。
pub static USB_PTR_DEVS: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

/// USB 指针按钮位域读面（deskwin 按钮车道联合消费）。
pub fn usb_ptr_buttons() -> u8 {
    USB_PTR_BTN.load(core::sync::atomic::Ordering::Acquire)
}

/// USB 指针健康度四元读面（motions / btns / axes / devs——System 窗
/// mouse 行 USB 侧直读 + t224 对账域）。
pub fn usb_ptr_counts() -> (usize, usize, usize, u8) {
    (
        USB_PTR_MOTIONS.load(core::sync::atomic::Ordering::Acquire),
        USB_PTR_BTNS.load(core::sync::atomic::Ordering::Acquire),
        USB_PTR_AXES.load(core::sync::atomic::Ordering::Acquire),
        USB_PTR_DEVS.load(core::sync::atomic::Ordering::Acquire),
    )
}

/// 绝对轴 → 屏域线性映射（0..=0x7FFF → 0..=span-1——整域定比分，
/// 无浮点确定性：v = (a × (span-1)) / 0x7FFF）。
fn usb_abs_to_screen(v: i32, span: i32) -> i32 {
    if span <= 1 {
        return 0;
    }
    let v = v.clamp(0, morse::hid::TABLET_AXIS_MAX);
    ((v as i64 * (span as i64 - 1)) / i64::from(morse::hid::TABLET_AXIS_MAX)) as i32
}

/// USB 指针报告消费（合流出口——aux_emit_packet 同谱纪律）：光标态
/// 无条件寄存（M73 光标态无条件化继承）+ 零位移零 motion 重发（位移域
/// 出域闸）+ 按钮沿差分（bit0/1/2 → evdev BTN_*）+ 轮轴族（120 轮单位
/// 原字 + wheel 源 + frame 分组终结）。
///
/// - `abs`：true = tablet 绝对域（a/b = 0..=0x7FFF 坐标）；false = mouse
///   相对域（a/b = dx/dy 增量——HID 极性 dy 正 = 向下零反转）。
/// - `wheel`：QEMU 谱 +1 = 向上滚动（hid_pointer_poll 出口反极性域）。
fn usb_ptr_consume(abs: bool, a: i32, b: i32, buttons: u8, wheel: i8) {
    let w = crate::fb::width() as i32;
    let h = crate::fb::height() as i32;
    let (nx, ny) = if abs {
        (
            usb_abs_to_screen(a, w).clamp(0, (w - 1).max(0)),
            usb_abs_to_screen(b, h).clamp(0, (h - 1).max(0)),
        )
    } else {
        (
            (AUX_CUR_X.load(core::sync::atomic::Ordering::Acquire) + a).clamp(0, (w - 1).max(0)),
            (AUX_CUR_Y.load(core::sync::atomic::Ordering::Acquire) + b).clamp(0, (h - 1).max(0)),
        )
    };
    let moved = nx != AUX_CUR_X.load(core::sync::atomic::Ordering::Acquire)
        || ny != AUX_CUR_Y.load(core::sync::atomic::Ordering::Acquire);
    AUX_CUR_X.store(nx, core::sync::atomic::Ordering::Release);
    AUX_CUR_Y.store(ny, core::sync::atomic::Ordering::Release);
    if moved {
        let _ = crate::waycomp::input_pointer_motion(nx, ny);
        USB_PTR_MOTIONS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    }
    // 按钮沿差分（与 aux_emit_packet 同谱——evdev BTN_LEFT/RIGHT/MIDDLE）。
    let prev = USB_PTR_BTN.swap(buttons & 0x07, core::sync::atomic::Ordering::AcqRel);
    for bit in 0..3u32 {
        let mask = 1u8 << bit;
        if buttons & mask != prev & mask {
            let code = match bit {
                0 => 0x110u32, // BTN_LEFT
                1 => 0x111u32, // BTN_RIGHT
                _ => 0x112u32, // BTN_MIDDLE
            };
            let state = if buttons & mask != 0 { 1 } else { 0 };
            let _ = crate::waycomp::input_pointer_button(code, state);
            USB_PTR_BTNS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        }
    }
    // 轮轴族（增量 ≠ 0 生产——120 轮单位原字 + wheel 源 + frame 收束）。
    if wheel != 0 {
        use prism::wayland::{AXIS_SOURCE_WHEEL, AXIS_VERTICAL_SCROLL};
        let _ = crate::waycomp::input_pointer_axis(
            AXIS_VERTICAL_SCROLL,
            i32::from(wheel) * WHEEL_NOTCH_RAW,
            AXIS_SOURCE_WHEEL,
        );
        let _ = crate::waycomp::input_pointer_frame();
        USB_PTR_AXES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        // M77 桌面轮车道合流（QEMU 谱 +1 = 向上——与 PS/2 dz 同极性）。
        desktop_wheel_add(i32::from(wheel));
    }
}

/// USB 指针车道轮询（M74-USBPTR 桌面承载面——desktop_input_poll 步①.5
/// 承载）：登记面快照 → [`crate::xhci::ptr_poll_peek`] 零忙等悬置轮询
/// （有界 4 目出域/拍——10ms 子拍环预算域）→ mouse boot 4 B / tablet
/// report 6 B 解码合流 → 回写登记面。器件缺席（soft 域——QEMU 无
/// xHCI / 无指针器件拓扑）即零轮询直退（found_dev None 快径）。
///
/// 调用域 = kmain 桌面常驻环 10ms 子拍（任务语境——与自检域
/// `mouse_poll_report`/`tablet_poll_report` 忙等拉取零交叠：自检先于
/// 常驻环完结，armed 悬置域稳态零争用）。
pub fn usb_ptr_poll() {
    let Some(mut dev) = crate::xhci::found_dev() else {
        return; // 无 xHC（零模型域）——零轮询直退
    };
    let mut devs = 0u8;
    if dev.mouse_slot != 0 && dev.mouse_ep1_state == 1 {
        devs |= 1;
    }
    if dev.tablet_slot != 0 && dev.tablet_ep1_state == 1 {
        devs |= 2;
    }
    for _ in 0..4 {
        match crate::xhci::ptr_poll_peek(&mut dev) {
            Some(crate::xhci::PtrReport::Mouse(rep)) => {
                // boot 4 B：[btn, dx, dy, wheel]——HID 极性 dy 正 = 向下。
                usb_ptr_consume(
                    false,
                    i32::from(rep[1] as i8),
                    i32::from(rep[2] as i8),
                    rep[0],
                    rep[3] as i8,
                );
            }
            Some(crate::xhci::PtrReport::Tablet(rep)) => {
                if let Some(t) = morse::hid::decode_tablet(&rep) {
                    usb_ptr_consume(true, t.x, t.y, t.buttons, t.wheel);
                }
            }
            None => break, // 事件环净——本拍出域收束
        }
    }
    crate::xhci::put_dev(&dev);
    USB_PTR_DEVS.store(devs, core::sync::atomic::Ordering::Release);
}

/// abs→屏域映射纯核取证（M74-USBPTR t224 NEG 段——合成屏宽域金值：
/// 满域 0x7FFF → span-1 / 零域 0 → 0 / 中域定比分〔0x4000@1920 = 3840〕
/// / 单位跨度退化 0）。
pub fn usb_abs_map_probe() -> bool {
    usb_abs_to_screen(0x7FFF, 1920) == 1919
        && usb_abs_to_screen(0x7FFF, 1280) == 1279
        && usb_abs_to_screen(0, 1920) == 0
        && usb_abs_to_screen(0x4000, 1920) == (0x4000i64 * 1919 / 0x7FFF) as i32
        && usb_abs_to_screen(0x2000, 1280) == (0x2000i64 * 1279 / 0x7FFF) as i32
        && usb_abs_to_screen(0x7FFF, 1) == 0
}
