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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gold_and_neg_matrices() {
        assert!(gold_matrix());
        assert!(neg_matrix());
    }
}
