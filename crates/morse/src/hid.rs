//! HID boot 协议报告翻译面（M57-HIDPIPE t177——②统一消费面）。
//!
//! 意象承接：[`crate`]（PS/2 scancode set 1 翻译面）同谱异件——USB
//! HID boot 协议报告（keyboard 8 B / mouse 4 B·3 B）→ evdev 键码 →
//! Wayland 键码两级换算 + 键集边沿差分 + 指针补码解码。映射表对位
//! Linux `hid-input.c` 语义（usage page 7 键盘码 → evdev 键码）。
//!
//! **统一消费面**（[`HidEvent`]）：PS/2 现行路径（[`crate::evdev`]）与
//! USB HID boot 报告两条电气源在此合流——合成器消费面单一事件形态
//! （Key/Pointer 双域）。PS/2 桥臂 [`ps2_to_event`] 供 `kernel::kbd`
//! 侧后续接线（v0 车道：消费面 API 先行，接线随输入域批次）。
//!
//! **USB 真件车道挂账登记**（零虚构纪律）：xHCI 主控栈（PCI 0x0C0330
//! bring-up + EP1 收包环）随回收事故与本基线并行失联（salvage-m56
//! 归档在案），真件字节流车道待 USB 栈重建批次兑现；本批消费面以
//! 语义核 + 合成 boot 报告金值链承运（t177 锚点全谱 + NEG 拒收域），
//! 真件击发属预期演进——USB 栈批次挂账。
//!
//! 零依赖零堆零 unsafe（morse crate 纪律延续——纯函数 + 定容状态）。

use crate::KEYCODE_WL_OFFSET;
/// HID boot 键盘报告定长（8 B：修饰 1 + 保留 1 + 键集 6）。
pub const KBD_REPORT_LEN: usize = 8;
/// HID boot 指针报告现代定长（4 B：按钮 1 + dx 1 + dy 1 + wheel 1）。
pub const MOUSE_REPORT_LEN: usize = 4;
/// HID boot 指针报告传统定长（3 B：无 wheel 域）。
pub const MOUSE_REPORT_LEGACY_LEN: usize = 3;
/// HID tablet 报告定长（6 B——M74-USBPTR：QEMU usb-tablet report 协议
/// 实谱。dev-hid.c desc_iface_tablet 无 boot 协议〔bInterfaceProtocol
/// = 0x00——SET_PROTOCOL 类请求非 kbd/mouse 器件 fail 域〕，恒 report
/// 协议单形：〔btn 1 + X16LE 2 + Y16LE 2 + wheel 1〕）。
pub const TABLET_REPORT_LEN: usize = 6;
/// tablet 绝对轴域上界（QEMU qemu_tablet_hid_report_descriptor 实谱：
/// Logical/Physical Maximum 0x7FFF——16 位有符号域内无符号全谱 0..=32767）。
pub const TABLET_AXIS_MAX: i32 = 0x7FFF;
/// 键集槽位（boot 协议 6 键无冲）。
pub const KEYS_SLOTS: usize = 6;
/// 指针按钮位域：bit0 左 / bit1 右 / bit2 中（boot 协议三钮——
/// bit3+ 越域 AC pan 等扩展位：boot 语义域外，拒收 fail-visible）。
/// 按钮位域：左。
pub const BTN_LEFT: u8 = 1 << 0;
/// 按钮位域：右。
pub const BTN_RIGHT: u8 = 1 << 1;
/// 按钮位域：中。
pub const BTN_MIDDLE: u8 = 1 << 2;
/// 按钮合法位域掩码（bit0-2）。
pub const BTN_VALID_MASK: u8 = 0x07;
/// 修饰键位域掩码（byte0 全 8 位合法）。
pub const MOD_MASK: u8 = 0xFF;
/// 键集保留键值（槽位空）。
const KEY_NONE: u8 = 0;

/// tablet 报告解码形态（M74-USBPTR：绝对坐标 + 按钮 + 轮——usb-mouse
/// boot 报告的绝对坐标系）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabletReport {
    /// 按钮位域（bit0 左 / bit1 右 / bit2 中）。
    pub buttons: u8,
    /// 绝对 X（0..=0x7FFF——屏域映射由消费方承载）。
    pub x: i32,
    /// 绝对 Y（0..=0x7FFF）。
    pub y: i32,
    /// wheel（int8 二补；QEMU hid_pointer_poll 出口反极性后 +1 = 向上）。
    pub wheel: i8,
}

/// tablet 真件报告解码（解析闸 + 无状态纯函数——桌面车道逐报告消费面）。
///
/// 解析闸：长度不齐（≠6）或按钮越域位（bit3+）即拒收（None——零静默
/// 由调用方 fail-visible 计数承载）。字节序 = hid_pointer_poll 实谱
/// 〔buf0 = buttons / buf1..2 = X LE / buf3..4 = Y LE / buf5 = wheel〕。
pub fn decode_tablet(report: &[u8]) -> Option<TabletReport> {
    if report.len() != TABLET_REPORT_LEN {
        return None;
    }
    if report[0] & !BTN_VALID_MASK != 0 {
        return None; // 越域按钮位（三钮谱域外）
    }
    Some(TabletReport {
        buttons: report[0] & BTN_VALID_MASK,
        x: i32::from(report[1]) | i32::from(report[2]) << 8,
        y: i32::from(report[3]) | i32::from(report[4]) << 8,
        wheel: report[5] as i8,
    })
}

/// 统一消费事件（PS/2 与 USB HID 两源合流的单一形态）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HidEvent {
    /// 键事件：evdev 键码 + Wayland 键码 + 沿（true = 按下）。
    Key {
        /// Linux evdev 键码。
        evdev: u16,
        /// Wayland 键码（evdev + [`KEYCODE_WL_OFFSET`]）。
        wl: u16,
        /// 沿：true = 按下，false = 释放。
        press: bool,
    },
    /// 指针事件：位移（补码解码后）+ 按钮。
    Pointer {
        /// dx（int8 补码）。
        dx: i16,
        /// dy（int8 补码）。
        dy: i16,
        /// wheel（int8 补码；传统 3 B 报告恒 0）。
        wheel: i8,
        /// 按钮位域（bit0 左 / bit1 右 / bit2 中）。
        buttons: u8,
    },
}

/// HID usage page 7（键盘）→ evdev 键码映射（hid-input.c 同谱子集：
/// 字母 / 数字行 / 功能域 / 控制域 / 方向域——金值链消费域全覆盖）。
pub fn usage_to_evdev(usage: u8) -> Option<u16> {
    let ev: u16 = match usage {
        0x04..=0x1D => u16::from(usage) - 4 + 30, // 'a'..'z' → KEY_A(30)..KEY_Z(54)
        0x1E..=0x26 => u16::from(usage) - 0x1E + 2, // '1'..'9' → KEY_1(2)..KEY_9(10)
        0x27 => 11,                               // '0' → KEY_0(11)
        0x28 => 42,                               // Enter → KEY_ENTER(42)
        0x29 => 14,                               // Esc → KEY_ESC(14)
        0x2A => 14,                               // Backspace → KEY_BACKSPACE(14)
        0x2B => 15,                               // Tab → KEY_TAB(15)
        0x2C => 57,                               // Space → KEY_SPACE(57)
        0x2D..=0x38 => u16::from(usage) - 0x2D + 12, // -=\[];'`,./ → 同族
        0x39 => 58,                               // CapsLock → KEY_CAPSLOCK(58)
        0x4F => 106,                              // → → KEY_RIGHT(106)
        0x50 => 105,                              // ← → KEY_LEFT(105)
        0x51 => 108,                              // ↓ → KEY_DOWN(108)
        0x52 => 103,                              // ↑ → KEY_UP(103)
        0xE0 => 29,                               // LCtrl → KEY_LEFTCTRL(29)
        0xE1 => 42,                               // LShift → KEY_LEFTSHIFT(42)
        0xE2 => 56,                               // LAlt → KEY_LEFTALT(56)
        0xE3 => 125,                              // LGui → KEY_LEFTMETA(125)
        0xE4 => 97,                               // RCtrl → KEY_RIGHTCTRL(97)
        0xE5 => 54,                               // RShift → KEY_RIGHTSHIFT(54)
        0xE6 => 100,                              // RAlt → KEY_RIGHTALT(100)
        0xE7 => 126,                              // RGui → KEY_RIGHTMETA(126)
        _ => return None,                         // 域外 usage——消费方 NEG
    };
    Some(ev)
}

/// PS/2 桥臂（现行路径合流域）：scancode set 1 按下码 + Shift 态 →
/// 统一 [`HidEvent`]（复用 [`crate::evdev`] 单一事实源——PS/2 侧
/// evdev 对位 + WL 偏移两级换算）。
pub fn ps2_to_event(sc: u8, shift: bool) -> Option<HidEvent> {
    if crate::is_release(sc) {
        return crate::evdev(sc & 0x7F).map(|ev| HidEvent::Key {
            evdev: ev,
            wl: ev + KEYCODE_WL_OFFSET,
            press: false,
        });
    }
    if crate::shift_event(sc).is_some() {
        return None; // Shift 沿不产键事件（语义由消费方修饰态承载）
    }
    crate::evdev(sc).map(|ev| {
        let _ = shift; // ASCII 面语义：键码域不含 Shift 修饰（修饰态消费方承载）
        HidEvent::Key {
            evdev: ev,
            wl: ev + KEYCODE_WL_OFFSET,
            press: true,
        }
    })
}

/// 消费状态（字段账面 + 边沿差分基线——消费方持有，非 Copy）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HidState {
    /// 已消费键盘报告数。
    pub kbd_reports: u64,
    /// 已消费指针报告数。
    pub mouse_reports: u64,
    /// 键按下沿累计。
    pub presses: u64,
    /// 键释放沿累计。
    pub releases: u64,
    /// 当前键集在册键数（边沿差分后的集合基数）。
    pub keys_n: usize,
    /// 上一键事件 Wayland 键码。
    pub wl_last: Option<u16>,
    /// 上一键事件 evdev 键码。
    pub ev_last: Option<u16>,
    /// dx 累计（补码解码后）。
    pub dx_acc: i32,
    /// dy 累计（补码解码后——M62-MOUSEEP1 真件车道对账域）。
    pub dy_acc: i32,
    /// 左按钮沿在案旗。
    pub btn_left_seen: bool,
    /// 解析闸拒收累计（fail-visible 域——零静默）。
    pub rejects: u64,
    /// 修饰位域最后值。
    pub mod_last: u8,
    /// wheel 累计。
    pub wheel_acc: i32,
    /// 上一指针事件（统一消费面直读域）。
    pub ptr_last: Option<HidEvent>,
    /// 已消费 tablet 报告数（M74-USBPTR）。
    pub tablet_reports: u64,
    /// tablet 绝对 X 末值（0..=0x7FFF——M74-USBPTR）。
    pub tab_x_last: i32,
    /// tablet 绝对 Y 末值（0..=0x7FFF——M74-USBPTR）。
    pub tab_y_last: i32,
    /// 差分基线（上一报告键集——释放沿判定域）。
    prev: [u8; KEYS_SLOTS],
}

impl Default for HidState {
    fn default() -> Self {
        Self {
            kbd_reports: 0,
            mouse_reports: 0,
            presses: 0,
            releases: 0,
            keys_n: 0,
            wl_last: None,
            ev_last: None,
            dx_acc: 0,
            dy_acc: 0,
            btn_left_seen: false,
            rejects: 0,
            mod_last: 0,
            wheel_acc: 0,
            ptr_last: None,
            tablet_reports: 0,
            tab_x_last: 0,
            tab_y_last: 0,
            prev: [KEY_NONE; KEYS_SLOTS],
        }
    }
}

impl HidState {
    /// 新建消费状态（空基线）。
    pub fn new() -> Self {
        Self::default()
    }

    /// 键盘 boot 报告消费（8 B 解析闸 + 修饰位域 + 键集边沿差分）。
    ///
    /// 解析闸：长度不齐（≠8）即拒收（rejects+1，零静默）。
    /// 边沿差分：新报告键集相对基线——新键 = 按下沿、基线失位 = 释放沿；
    /// usage → evdev → WL 两级换算出域。
    pub fn feed_kbd(&mut self, report: &[u8]) {
        if report.len() != KBD_REPORT_LEN {
            self.rejects += 1;
            return;
        }
        self.kbd_reports += 1;
        self.mod_last = report[0] & MOD_MASK;
        let new_keys = &report[2..2 + KEYS_SLOTS];
        // 释放沿：基线在册而新报告失位。
        for &pk in &self.prev {
            if pk != KEY_NONE && !new_keys.contains(&pk) {
                if let Some(code) = usage_to_evdev(pk) {
                    self.releases += 1;
                    self.ev_last = Some(code);
                    self.wl_last = Some(code + KEYCODE_WL_OFFSET);
                }
            }
        }
        // 按下沿：新报告在册而基线失位。
        let mut n = 0usize;
        for &k in new_keys {
            if k == KEY_NONE {
                continue;
            }
            n += 1;
            if !self.prev.contains(&k) {
                if let Some(code) = usage_to_evdev(k) {
                    self.presses += 1;
                    self.ev_last = Some(code);
                    self.wl_last = Some(code + KEYCODE_WL_OFFSET);
                }
            }
        }
        self.keys_n = n;
        // 基线刷新（差分基线推进）。
        for (i, slot) in self.prev.iter_mut().enumerate() {
            *slot = *new_keys.get(i).unwrap_or(&KEY_NONE);
        }
    }

    /// 指针 boot 报告消费（4 B/3 B 解析闸 + 补码解码 + 按钮位域）。
    ///
    /// 解析闸：长度不齐（∉{3,4}）或按钮越域位（bit3+）即拒收。
    /// dx/dy/wheel int8 补码解码（u8 → i8 符号位语义）。
    pub fn feed_mouse(&mut self, report: &[u8]) {
        if report.len() != MOUSE_REPORT_LEN && report.len() != MOUSE_REPORT_LEGACY_LEN {
            self.rejects += 1;
            return;
        }
        if report[0] & !BTN_VALID_MASK != 0 {
            self.rejects += 1; // 越域按钮位（boot 三钮域外）——零静默
            return;
        }
        self.mouse_reports += 1;
        let dx = report[1] as i8 as i16;
        let dy = report[2] as i8 as i16;
        let (wheel, buttons) = if report.len() == MOUSE_REPORT_LEN {
            (report[3] as i8, report[0] & BTN_VALID_MASK)
        } else {
            (0i8, report[0] & BTN_VALID_MASK)
        };
        self.dx_acc += i32::from(dx);
        self.dy_acc += i32::from(dy);
        self.wheel_acc += i32::from(wheel);
        if report[0] & BTN_LEFT != 0 {
            self.btn_left_seen = true;
        }
        self.ptr_last = Some(HidEvent::Pointer {
            dx,
            dy,
            wheel,
            buttons,
        });
    }

    /// tablet 真件报告消费（M74-USBPTR：6 B report 协议解析闸 + 绝对
    /// 轴寄存 + 按钮沿 + wheel 累计——〔decode_tablet〕状态面承载）。
    ///
    /// 解析闸拒收 = rejects 推进零状态污染（feed_mouse 同谱）；判真 =
    /// tablet_reports 推进 + 绝对坐标末值寄存 + 左钮沿旗 + wheel 入账。
    pub fn feed_tablet(&mut self, report: &[u8]) {
        let Some(t) = decode_tablet(report) else {
            self.rejects += 1;
            return;
        };
        self.tablet_reports += 1;
        self.tab_x_last = t.x;
        self.tab_y_last = t.y;
        self.wheel_acc += i32::from(t.wheel);
        if t.buttons & BTN_LEFT != 0 {
            self.btn_left_seen = true;
        }
        self.ptr_last = Some(HidEvent::Pointer {
            dx: t.x as i16,
            dy: t.y as i16,
            wheel: t.wheel,
            buttons: t.buttons,
        });
    }
}

/// NEG 语义核（解析闸矩阵自证——t177 NEG 段宿主臂）。
///
/// 拒收全谱：kbd 长度不齐（7/9 B）/ mouse 长度越域（2/5 B）/ mouse
/// 按钮越域位（bit3+）——各目 rejects 推进且零状态污染（fail-visible）。
pub fn neg_matrix() -> bool {
    let mut st = HidState::new();
    let r0 = st.rejects;
    st.feed_kbd(&[0; 7]); // kbd 长度不齐
    st.feed_kbd(&[0; 9]); // kbd 超长
    st.feed_mouse(&[0; 2]); // mouse 短帧
    st.feed_mouse(&[0; 5]); // mouse 超长
    st.feed_mouse(&[0x08, 0, 0, 0]); // 按钮越域位（bit3）
    st.feed_mouse(&[0x80, 0, 0, 0]); // 按钮越域位（bit7）
    let gate_ok = st.rejects == r0 + 6;
    // 零污染域：合法报告消费计数未动。
    let clean_ok = st.kbd_reports == 0 && st.mouse_reports == 0;
    gate_ok && clean_ok
}

/// 金值语义核（'a' 按下沿 → evdev 30 → wl 38 两级换算 + 全零释放沿
/// 回收 + dx≥120 累计 + 左键沿——t177 LIVE 段宿主臂；t172 真件链
/// 同源形态消费）。
pub fn gold_matrix() -> bool {
    let mut st = HidState::new();
    // (a) 键盘：'a'（usage 0x04）按下沿。
    st.feed_kbd(&[0x00, 0, 0x04, 0, 0, 0, 0, 0]);
    let press_ok =
        st.presses == 1 && st.ev_last == Some(30) && st.wl_last == Some(38) && st.keys_n == 1;
    // (b) 全零释放沿回收。
    st.feed_kbd(&[0x00, 0, 0, 0, 0, 0, 0, 0]);
    let release_ok = st.releases == 1 && st.keys_n == 0 && st.ev_last == Some(30);
    // (c) 指针：dx=120 双拍累计 + 左键沿（4 B 现代域）。
    st.feed_mouse(&[0x01, 60, 0, 0]);
    st.feed_mouse(&[0x01, 60, 0, 0]);
    let mouse_ok = st.mouse_reports == 2 && st.dx_acc == 120 && st.btn_left_seen;
    // (d) wheel 域（现代 4 B）：+1 递进。
    st.feed_mouse(&[0x00, 0, 0, 1]);
    let wheel_ok = st.wheel_acc == 1;
    // (e) 传统 3 B 域：无 wheel 位（恒 0）合法消费。
    st.feed_mouse(&[0x02, 5, 3]);
    let legacy_ok = st.mouse_reports == 4 && st.ptr_last.is_some();
    // (f) PS/2 桥臂合流：0x1E 'a' 按下码 → evdev 30 → wl 38。
    let bridge = ps2_to_event(0x1E, false);
    let bridge_ok = bridge
        == Some(HidEvent::Key {
            evdev: 30,
            wl: 38,
            press: true,
        });
    press_ok && release_ok && mouse_ok && wheel_ok && legacy_ok && bridge_ok
}

// ---------------------------------------------------------------------------
// M63-HIDDESC 笔139：HID report descriptor 解析语义核（item 流 → 字段
// 布局表——定容零堆纯函数，真件 descriptor 读回域的对账事实源）
// ---------------------------------------------------------------------------

/// boot 报告字段布局表（解析产物——boot 语义核简化域：按钮位域 +
/// 桌面轴字节偏移序 + 报告长 + Report ID 旗标）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HidFieldMap {
    /// 报告总长（字节——bit cursor 尾对齐）。
    pub report_len: usize,
    /// 按钮位域起始 bit（Usage Page Button 0x09 域——无按钮 = USIZE_NIL）。
    pub btn_bit: usize,
    /// 按钮位宽（bits——0 = 无按钮域）。
    pub btn_bits: usize,
    /// 桌面轴字节偏移序（Usage Page Generic Desktop 0x01 域 Input
    /// Data+Var 依 descriptor 出现序——0xFF = 缺席槽）。
    pub axes: [u8; AXES_CAP],
    /// 轴域在账数。
    pub axes_n: usize,
    /// descriptor 带 Report ID 域（boot 协议应无——NEG 判读域）。
    pub report_id: bool,
}

/// 轴域定容（boot 域 X/Y/Wheel 三轴 + 1 冗余槽——定容零堆纪律）。
pub const AXES_CAP: usize = 4;

/// 布局表缺席哨兵（btn_bit 未登记域）。
pub const USIZE_NIL: usize = usize::MAX;

/// descriptor 读回缓冲定容（HID report descriptor 上界——boot 器件
/// 实谱 50 B 量级，64 B 覆盖域 fail-visible）。
pub const HID_DESC_CAP: usize = 64;

/// HID item 前缀域掩码（size[0:2] / type[2:4] / tag[4:8]——HID 1.11
/// 6.2.2.1 短 item 编码）。
const ITEM_TYPE_MAIN: u8 = 0;
const ITEM_TYPE_GLOBAL: u8 = 1;
const ITEM_TYPE_LOCAL: u8 = 2;

/// 解析语义核（item 流走读——Global 域 [Usage Page/Report Size/Report
/// Count/Report ID] + Local 域 [Usage] + Main 域 [Input 布局登记]：
/// Data+Var+8bit 域按 usage page 分流（Button → 位域登记 / Desktop →
/// 轴字节偏移登记），Const 域 padding 直通推进；截断流 = None
/// fail-visible）。
pub fn parse_report_desc(d: &[u8]) -> Option<HidFieldMap> {
    let mut map = HidFieldMap {
        report_len: 0,
        btn_bit: USIZE_NIL,
        btn_bits: 0,
        axes: [0xFF; AXES_CAP],
        axes_n: 0,
        report_id: false,
    };
    let mut bit_cursor = 0usize;
    let mut rep_size = 0usize;
    let mut rep_count = 0usize;
    let mut usage_page = 0u32;
    let mut i = 0usize;
    while i < d.len() {
        let b0 = d[i];
        let size = match b0 & 0x3 {
            0 => 0usize,
            1 => 1usize,
            2 => 2usize,
            _ => 4usize,
        };
        let ty = (b0 >> 2) & 0x3;
        let tag = (b0 >> 4) & 0xF;
        if i + 1 + size > d.len() {
            return None; // 截断流 fail-visible
        }
        let mut val = 0u32;
        for k in 0..size {
            val |= u32::from(d[i + 1 + k]) << (8 * k);
        }
        i += 1 + size;
        match ty {
            ITEM_TYPE_GLOBAL => match tag {
                0x0 => usage_page = val,          // Usage Page
                0x7 => rep_size = val as usize,   // Report Size
                0x9 => rep_count = val as usize,  // Report Count
                0x8 => map.report_id |= val != 0, // Report ID 域（boot 应无）
                _ => {}
            },
            ITEM_TYPE_LOCAL => {
                if tag == 0x0 {
                    // Usage（M63-HIDDESC v0 按出现序登记域——usage 判
                    // 别扩展挂账随批，消费面零依赖零扰动）。
                }
            }
            ITEM_TYPE_MAIN => {
                if tag == 0x8 {
                    // Input item：bit0 Data(0)/Const(1) + bit1
                    // Array(0)/Var(1)——HID 1.11 6.2.2.5 位序。
                    let is_data = val & 0x1 == 0;
                    let is_var = val & 0x2 != 0;
                    if is_data && is_var {
                        if usage_page == 0x09 {
                            // Button 位域登记（任意位宽——boot 三钮
                            // 1 bit/钮谱）。
                            map.btn_bit = bit_cursor;
                            map.btn_bits = rep_count;
                        } else if usage_page == 0x01 && rep_size == 8 {
                            // Desktop 轴字节偏移登记（8 bit Data+Var
                            // 域——rep_count 展开连续字节：X/Y 合段
                            // count=2 域两目 + Wheel 单目，依出现序）。
                            for k in 0..rep_count {
                                if map.axes_n >= AXES_CAP {
                                    break;
                                }
                                map.axes[map.axes_n] =
                                    u8::try_from(bit_cursor / 8 + k).unwrap_or(0xFF);
                                map.axes_n += 1;
                            }
                        }
                    }
                    bit_cursor += rep_size * rep_count;
                } else if tag == 0x9 || tag == 0xB {
                    // Output/Feature：bit cursor 同域推进（boot 描述符
                    // 零谱——算术完备性登记）。
                    bit_cursor += rep_size * rep_count;
                }
                // Collection(0xA)/End Collection(0xC)：零 cursor 扰动。
            }
            _ => {}
        }
    }
    if bit_cursor == 0 || !bit_cursor.is_multiple_of(8) {
        return None; // 空流/非字节对齐 fail-visible
    }
    map.report_len = bit_cursor / 8;
    Some(map)
}

// ---------------------------------------------------------------------------
// M63-HIDUSE 笔142：descriptor usage 精判语义核（Local Usage 域捕获 →
// usage 键控布局表——X/Y/Wheel 精确字节偏移 + 按钮 usage min/max + 域
// 外 usage 计账零静默——v0 [`parse_report_desc`] 出现序登记的精判扩展，
// boot 报告域零虚构对账事实源）
// ---------------------------------------------------------------------------

/// Usage Page：Generic Desktop（桌面轴域）。
pub const PAGE_GENERIC_DESKTOP: u32 = 0x01;
/// Usage Page：Button（按钮位域域）。
pub const PAGE_BUTTON: u32 = 0x09;
/// Generic Desktop usage：X 轴。
pub const AXIS_USAGE_X: u32 = 0x30;
/// Generic Desktop usage：Y 轴。
pub const AXIS_USAGE_Y: u32 = 0x31;
/// Generic Desktop usage：Z 轴（boot 鼠标消费域外——精判 NEG 锚）。
pub const AXIS_USAGE_Z: u32 = 0x32;
/// Generic Desktop usage：Wheel。
pub const AXIS_USAGE_WHEEL: u32 = 0x38;
/// Local item tag：Usage（HID 1.11 6.2.2.7）。
const LOCAL_TAG_USAGE: u8 = 0x0;
/// Local item tag：Usage Minimum。
const LOCAL_TAG_USAGE_MIN: u8 = 0x1;
/// Local item tag：Usage Maximum。
const LOCAL_TAG_USAGE_MAX: u8 = 0x2;
/// Local usage 队列定容（boot 域 5 钮 + 三轴 ≤ 8 目——定容零堆纪律）。
const LOCAL_USAGE_CAP: usize = 8;

/// usage 精判布局表（usage 键控——轴字节偏移按 Local Usage 精确判定
/// 而非 v0 出现序；按钮域带 usage min/max 界；域外 usage Data+Var 目
/// 计账零静默——fail-visible 面）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HidUsageMap {
    /// 报告总长（bit cursor 尾对齐）。
    pub report_len: usize,
    /// Report ID 域旗标（boot 应无——NEG 判读域）。
    pub report_id: bool,
    /// 按钮位域起始 bit（Page Button 域——无按钮 = USIZE_NIL）。
    pub btn_bit: usize,
    /// 按钮位宽（bits——0 = 无按钮域）。
    pub btn_bits: usize,
    /// 按钮 usage 下界（Usage Minimum——缺省 1）。
    pub btn_usage_min: u32,
    /// 按钮 usage 上界（Usage Maximum——缺省按钮数派生）。
    pub btn_usage_max: u32,
    /// X 轴字节偏移（usage 0x30 精判——None = 缺席/域外）。
    pub x_off: Option<u8>,
    /// Y 轴字节偏移（usage 0x31 精判）。
    pub y_off: Option<u8>,
    /// Wheel 字节偏移（usage 0x38 精判）。
    pub wheel_off: Option<u8>,
    /// 域外 usage Data+Var 目计数（定义在案而 boot 消费域外 + 未定义
    /// usage 双域合账——零静默）。
    pub unknown_vars: usize,
}

/// usage 精判解析（item 流走读——v0 [`parse_report_desc`] 同谱扩展）：
/// Global 域四 tag 同 v0 + Local 域三 tag 捕获〔Usage 入队 / Usage
/// Min/Max 界域暂存〕+ Main 拍 usage 键控分流〔Desktop 8 bit Data+Var
/// 逐目 usage 消费（HID 1.11 6.2.2.8——usage 队列按目依序消费，缺目 =
/// 尾目重复）→ X/Y/Wheel 精确字节偏移登记 + 域外 usage 计账 / Button
/// 位域 → min/max 界域登记 / 域外 page → 全目计账〕+ Main item 边界
/// Local 队列/界域清零（Local 不跨 Main 持续——HID 1.11 6.2.2.8）。
/// 截断/空流 None fail-visible 同 v0 口径。
pub fn parse_report_desc_usage(d: &[u8]) -> Option<HidUsageMap> {
    let mut m = HidUsageMap {
        report_len: 0,
        report_id: false,
        btn_bit: USIZE_NIL,
        btn_bits: 0,
        btn_usage_min: 0,
        btn_usage_max: 0,
        x_off: None,
        y_off: None,
        wheel_off: None,
        unknown_vars: 0,
    };
    let mut bit_cursor = 0usize;
    let mut rep_size = 0usize;
    let mut rep_count = 0usize;
    let mut usage_page = 0u32;
    let mut local = [0u32; LOCAL_USAGE_CAP];
    let mut local_n = 0usize;
    let mut usage_min = 0u32;
    let mut usage_max = 0u32;
    let mut i = 0usize;
    while i < d.len() {
        let b0 = d[i];
        let size = match b0 & 0x3 {
            0 => 0usize,
            1 => 1usize,
            2 => 2usize,
            _ => 4usize,
        };
        let ty = (b0 >> 2) & 0x3;
        let tag = (b0 >> 4) & 0xF;
        if i + 1 + size > d.len() {
            return None; // 截断流 fail-visible
        }
        let mut val = 0u32;
        for k in 0..size {
            val |= u32::from(d[i + 1 + k]) << (8 * k);
        }
        i += 1 + size;
        match ty {
            ITEM_TYPE_GLOBAL => match tag {
                0x0 => usage_page = val,         // Usage Page
                0x7 => rep_size = val as usize,  // Report Size
                0x9 => rep_count = val as usize, // Report Count
                0x8 => m.report_id |= val != 0,  // Report ID 域
                _ => {}
            },
            ITEM_TYPE_LOCAL => match tag {
                LOCAL_TAG_USAGE => {
                    if local_n < LOCAL_USAGE_CAP {
                        local[local_n] = val;
                        local_n += 1;
                    }
                }
                LOCAL_TAG_USAGE_MIN => usage_min = val,
                LOCAL_TAG_USAGE_MAX => usage_max = val,
                _ => {}
            },
            ITEM_TYPE_MAIN => {
                // Input(0x8)/Output(0x9)/Feature(0xB)——bit0
                // Data(0)/Const(1) + bit1 Array(0)/Var(1) 同 v0 位序。
                let is_data = val & 0x1 == 0;
                let is_var = val & 0x2 != 0;
                if tag == 0x8 && is_data && is_var {
                    if usage_page == PAGE_BUTTON {
                        // Button 位域登记（任意位宽）+ usage 界域
                        // 精判（min/max 暂存消费——缺省 1..=钮数）。
                        m.btn_bit = bit_cursor;
                        m.btn_bits = rep_count;
                        m.btn_usage_min = if usage_min != 0 { usage_min } else { 1 };
                        m.btn_usage_max = if usage_max != 0 {
                            usage_max
                        } else {
                            rep_count as u32
                        };
                    } else if usage_page == PAGE_GENERIC_DESKTOP && rep_size == 8 {
                        // Desktop 轴逐目 usage 键控精判（8 bit
                        // Data+Var 域——byte 偏移 = bit_cursor/8 + k）。
                        for k in 0..rep_count {
                            let u = if local_n == 0 {
                                0
                            } else {
                                local[k.min(local_n - 1)]
                            };
                            let byte = u8::try_from(bit_cursor / 8 + k).unwrap_or(0xFF);
                            match u {
                                AXIS_USAGE_X => m.x_off = Some(byte),
                                AXIS_USAGE_Y => m.y_off = Some(byte),
                                AXIS_USAGE_WHEEL => m.wheel_off = Some(byte),
                                _ => m.unknown_vars += 1,
                            }
                        }
                    } else {
                        // 域外 page（vendor/其它）Data+Var 全目计账。
                        m.unknown_vars += rep_count;
                    }
                }
                // Input/Output/Feature 数据域 cursor 推进（Collection
                // 0xA/End Collection 0xC 零 cursor 扰动——v0 同谱）。
                if tag == 0x8 || tag == 0x9 || tag == 0xB {
                    bit_cursor += rep_size * rep_count;
                }
                // Main item 边界（Input/Output/Feature/Collection/End
                // Collection 全谱——HID 1.11 6.2.2.8「Local item 不跨
                // Main 持续」语义核：Collection 亦 Main item——gold 序
                // 列 Usage (Pointer) 于 Collection 前声明，不清零即污
                // 染 X/Y 精判）：Local 队列/界域清零。
                local_n = 0;
                usage_min = 0;
                usage_max = 0;
            }
            _ => {}
        }
    }
    if bit_cursor == 0 || !bit_cursor.is_multiple_of(8) {
        return None; // 空流/非字节对齐 fail-visible
    }
    m.report_len = bit_cursor / 8;
    Some(m)
}

/// usage 精判金值语义核（t216 USE/LAYOUT/NEG 段宿主同源锚——合成 50 B
/// 金值序列精判全谱四目：X@1/Y@2/Wheel@3 精确字节偏移 + 按钮 3 钮
/// usage min1/max3 + 域外 Z 轴置换计账零污染 + 截断/空流 NEG）。
pub fn usage_matrix() -> bool {
    // (a) GOLD：金值序列精判 → usage 键控布局全谱。
    let gold_bytes = mouse_desc_gold();
    let Some(m) = parse_report_desc_usage(&gold_bytes) else {
        return false;
    };
    let gold_ok = m.report_len == 4
        && !m.report_id
        && m.btn_bit == 0
        && m.btn_bits == 3
        && m.btn_usage_min == 1
        && m.btn_usage_max == 3
        && m.x_off == Some(1)
        && m.y_off == Some(2)
        && m.wheel_off == Some(3)
        && m.unknown_vars == 0;
    // (b) BOOT-COMPAT：精判布局 = boot 消费域逐域对账（feed_mouse 4 B
    //     域——btn byte0 + dx byte1 + dy byte2 + wheel byte3）。
    let boot_ok = m.report_len == MOUSE_REPORT_LEN
        && m.btn_bit / 8 == 0
        && m.x_off == Some(1)
        && m.y_off == Some(2)
        && m.wheel_off == Some(3);
    // (c) NEG-UNKNOWN：X usage 精判置换（0x30 → 0x32 Z 轴——定义在案
    //     而 boot 鼠标消费域外）→ x_off 缺席 + unknown_vars 计账 +
    //     Y/Wheel 零污染（单字节置换 index 29——gold 序列 Usage (X)
    //     值位；定容零堆域——重拼数组无 Vec）。
    let mut sw = [0u8; HID_DESC_CAP];
    sw[..gold_bytes.len()].copy_from_slice(&gold_bytes);
    sw[29] = AXIS_USAGE_Z as u8;
    let m2 = parse_report_desc_usage(&sw[..gold_bytes.len()]);
    let neg_unknown = m2.is_some_and(|m2| {
        m2.x_off.is_none() && m2.y_off == Some(2) && m2.wheel_off == Some(3) && m2.unknown_vars == 1
    });
    // (d) NEG：截断流/空流 None fail-visible（v0 同谱）。
    let neg_trunc = parse_report_desc_usage(&gold_bytes[..19]).is_none();
    let neg_empty = parse_report_desc_usage(&[]).is_none();
    gold_ok && boot_ok && neg_unknown && neg_trunc && neg_empty
}

/// QEMU usb-mouse boot descriptor 金值序列（语义核自证锚——50 B 合成
/// 序列：Button 三钮位域 + 5 bit padding + Desktop X/Y/Wheel 三轴）。
pub fn mouse_desc_gold() -> [u8; 50] {
    [
        0x05, 0x09, // Usage Page (Button)
        0x19, 0x01, // Usage Min (1)
        0x29, 0x03, // Usage Max (3)
        0x15, 0x00, // Logical Min (0)
        0x25, 0x01, // Logical Max (1)
        0x95, 0x03, // Report Count (3)
        0x75, 0x01, // Report Size (1)
        0x81, 0x02, // Input (Data,Var,Abs)
        0x95, 0x01, // Report Count (1)
        0x75, 0x05, // Report Size (5)
        0x81, 0x03, // Input (Const,Var,Abs)
        0x05, 0x01, // Usage Page (Generic Desktop)
        0x09, 0x01, // Usage (Pointer)
        0xA1, 0x00, // Collection (Physical)
        0x09, 0x30, // Usage (X)
        0x09, 0x31, // Usage (Y)
        0x15, 0x81, // Logical Min (-127)
        0x25, 0x7F, // Logical Max (127)
        0x75, 0x08, // Report Size (8)
        0x95, 0x02, // Report Count (2)
        0x81, 0x06, // Input (Data,Var,Rel)
        0x09, 0x38, // Usage (Wheel)
        0x95, 0x01, // Report Count (1)
        0x81, 0x06, // Input (Data,Var,Rel)
        0xC0, // End Collection
        0xC0, // End Collection
    ]
}

/// descriptor 解析金值语义核（合成 50 B 金值序列解析产物逐字段对账 +
/// 截断流 NEG 双目——t213 GOLD/NEG 段宿主同源锚）。
pub fn desc_matrix() -> bool {
    // (a) GOLD：金值序列解析 → boot 4 B 布局全谱（btn 3 钮@bit0 +
    //     axes [1,2,3] X/Y/Wheel + report_len=4 + 零 Report ID）。
    let d = mouse_desc_gold();
    let Some(m) = parse_report_desc(&d) else {
        return false;
    };
    let gold_ok = m.report_len == 4
        && m.btn_bit == 0
        && m.btn_bits == 3
        && m.axes_n == 3
        && m.axes[0] == 1
        && m.axes[1] == 2
        && m.axes[2] == 3
        && !m.report_id;
    // (b) NEG：截断流（多字节 item 中段被切——0x75 0x05 Report Size
    //     item 尾字节截位）→ None fail-visible。
    let trunc = parse_report_desc(&d[..19]);
    let neg_trunc = trunc.is_none();
    // (c) NEG：空流 → None。
    let neg_empty = parse_report_desc(&[]).is_none();
    // (d) Report ID 旗标域：带 0x85 0x01 Report ID item → 旗标置位
    //     （定容零堆域——尾段重拼数组无 Vec）。
    let mut rid = [0u8; HID_DESC_CAP];
    let mut rn = 0usize;
    let mut put = |b: &[u8]| {
        for &x in b {
            rid[rn] = x;
            rn += 1;
        }
    };
    put(&d[..d.len() - 2]);
    put(&[0x85, 0x01]); // Report ID (1)
    put(&[0xC0, 0xC0]); // End Collection ×2
    let m2 = parse_report_desc(&rid[..rn]);
    let rid_ok = m2.is_some_and(|m| m.report_id);
    gold_ok && neg_trunc && neg_empty && rid_ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gold_and_neg_matrices() {
        assert!(gold_matrix());
        assert!(neg_matrix());
    }

    #[test]
    fn tablet_decode_gold_and_neg() {
        // 金值谱（QEMU hid_pointer_poll 实谱镜像）：X=0x4000 / Y=0x2000
        // / 左钮 / wheel +1 —— buf = [btn, xl, xh, yl, yh, wheel]。
        assert!(
            decode_tablet(&[0x01, 0x00, 0x40, 0x00, 0x20, 0x01]).is_some_and(|t| (
                t.buttons, t.x, t.y, t.wheel
            ) == (
                0x01, 0x4000, 0x2000, 1
            ))
        );
        // 满域角点（0x7FFF）+ 多钮 + 负轮。
        assert!(
            decode_tablet(&[0x05, 0xFF, 0x7F, 0xFF, 0x7F, 0xFF]).is_some_and(|t| (
                t.buttons, t.x, t.y, t.wheel
            ) == (
                0x05,
                TABLET_AXIS_MAX,
                TABLET_AXIS_MAX,
                -1
            ))
        );
        // 解析闸 NEG：长度不齐（5/7 B）+ 按钮越域位（bit3+）。
        assert!(decode_tablet(&[0; 5]).is_none());
        assert!(decode_tablet(&[0; 7]).is_none());
        assert!(decode_tablet(&[0x08, 0, 0, 0, 0, 0]).is_none());
        assert!(decode_tablet(&[0x80, 0, 0, 0, 0, 0]).is_none());
    }

    #[test]
    fn tablet_feed_state_and_rejects() {
        let mut st = HidState::new();
        // 合法双拍：绝对末值寄存 + 报告计数 + 左钮沿 + wheel 入账。
        st.feed_tablet(&[0x01, 0x00, 0x40, 0x00, 0x20, 0x01]);
        st.feed_tablet(&[0x05, 0x34, 0x12, 0x78, 0x56, 0xFF]);
        assert_eq!(st.tablet_reports, 2);
        assert_eq!(st.tab_x_last, 0x1234);
        assert_eq!(st.tab_y_last, 0x5678);
        assert!(st.btn_left_seen);
        assert_eq!(st.wheel_acc, 0);
        // 拒收拍：长度不齐 + 越域按钮——零状态污染。
        st.feed_tablet(&[0; 5]);
        st.feed_tablet(&[0x10, 0, 0, 0, 0, 0]);
        assert_eq!(st.tablet_reports, 2);
        assert_eq!(st.rejects, 2);
        assert_eq!(st.tab_x_last, 0x1234);
    }

    #[test]
    fn desc_parse_matrix() {
        assert!(desc_matrix());
        // 直接消费面：金值序列解析产物即 boot 报告布局表（feed_mouse
        // 4 B 域同谱——report_len 与 MOUSE_REPORT_LEN 对账）。
        let m = match parse_report_desc(&mouse_desc_gold()) {
            Some(m) => m,
            None => panic!("gold 序列解析失败"),
        };
        assert_eq!(m.report_len, MOUSE_REPORT_LEN);
    }

    #[test]
    fn usage_parse_matrix() {
        // M63-HIDUSE 笔142：usage 精判语义核宿主同源（gold 全谱 + boot
        // 域对账 + 域外 Z 置换 + 截断/空流 NEG 五目）。
        assert!(usage_matrix());
        // 精判结构面直证：usage 键控布局 = boot 报告消费域。
        let m = match parse_report_desc_usage(&mouse_desc_gold()) {
            Some(m) => m,
            None => panic!("gold 精判失败"),
        };
        assert_eq!(m.report_len, MOUSE_REPORT_LEN);
        assert_eq!(m.x_off, Some(1));
        assert_eq!(m.y_off, Some(2));
        assert_eq!(m.wheel_off, Some(3));
        assert_eq!((m.btn_bits, m.btn_usage_min, m.btn_usage_max), (3, 1, 3));
        assert_eq!(m.unknown_vars, 0);
        // usage 常量域谱（HID 1.11 附表值锚）。
        assert_eq!(PAGE_GENERIC_DESKTOP, 0x01);
        assert_eq!(PAGE_BUTTON, 0x09);
        assert_eq!(AXIS_USAGE_X, 0x30);
        assert_eq!(AXIS_USAGE_Y, 0x31);
        assert_eq!(AXIS_USAGE_WHEEL, 0x38);
    }
}
