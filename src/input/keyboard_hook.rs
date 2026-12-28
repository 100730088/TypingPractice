//! Windows Raw Input（RegisterRawInputDevices + WM_INPUT）键盘事件采集。
//! 捕获物理按键（含 IME 候选期间被输入法消费的按键），用于击键/码长统计。
//! 不依赖全局低级键盘钩子（WH_KEYBOARD_LL），不会被其它程序的钩子链截断。
//! 主窗口过程（win_edge::wnd_proc）收到 WM_INPUT 时调用 on_raw_input，经 mpsc 送到 egui 主线程。
//! 仅统计本程序窗口处于前台时的按键。

use std::ffi::c_void;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT,
    RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEKEYBOARD,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// 热键类型（与打字统计无关，用于 IME 吞掉 egui 按键事件时兜底）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hotkey {
    Top,
    Push,
    Retry,
    Next,
    Shuffle,
    History,
    ToggleHints,
    Minimize,
    /// 开始 / 暂停（状态栏左下角图标）。
    PlayPause,
}

/// 按键类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyEvent {
    /// 普通按键（编码输入）。
    Key,
    /// 退格。
    Backspace,
    /// 回车（选重/上屏）。
    Enter,
    /// 数字键选重（1-9）。
    RepeatSelect,
    /// 热键（只触发动作，不计击键）。
    Hotkey(Hotkey),
}

/// 按键统计（主线程累加）。
#[derive(Debug, Clone, Default)]
pub struct KeyStats {
    /// 总按键数（键数）。
    pub total: usize,
    /// 物理退格键总次数（= 回改 + 退格）。
    pub backspace: usize,
    pub enter: usize,
    pub repeat_select: usize,
    /// 回改次数：在跟打区删除已上屏字（按删除字数计）。
    pub corrections: usize,
}

impl KeyStats {
    pub fn feed(&mut self, ev: KeyEvent) {
        match ev {
            KeyEvent::Key => self.total += 1,
            KeyEvent::Backspace => {
                self.total += 1;
                self.backspace += 1;
            }
            KeyEvent::Enter => {
                self.total += 1;
                self.enter += 1;
            }
            KeyEvent::RepeatSelect => {
                self.total += 1;
                self.repeat_select += 1;
            }
            KeyEvent::Hotkey(_) => {}
        }
    }

    /// 记录回改：删除已上屏字时累加被删字数。
    pub fn add_corrections(&mut self, n: usize) {
        self.corrections += n;
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    #[allow(dead_code)]
    pub fn total(&self) -> usize {
        self.total
    }
}

/// Caps Lock：显式不注册、不计数。
const VK_CAPITAL: u32 = 0x14;

/// RAWKEYBOARD.Flags：按键抬起。
const RI_KEY_BREAK: u16 = 0x0001;

/// 全局事件发送器（窗口过程是裸函数，只能通过全局状态取 sender）。
static EVENT_SENDER: OnceLock<Mutex<Option<Sender<KeyEvent>>>> = OnceLock::new();

/// 由 win_edge 的窗口过程在收到 WM_INPUT 时调用。
pub(crate) fn on_raw_input(lparam: isize) {
    let mut raw: RAWINPUT = unsafe { std::mem::zeroed() };
    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
    let got = unsafe {
        GetRawInputData(
            lparam as *mut c_void,
            RID_INPUT,
            &mut raw as *mut RAWINPUT as *mut c_void,
            &mut size,
            std::mem::size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if got == 0 || got == u32::MAX || raw.header.dwType != RIM_TYPEKEYBOARD {
        return;
    }
    // 仅统计前台窗口属于本程序时的按键。
    unsafe {
        let fg = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, &mut pid);
        if pid != std::process::id() {
            return;
        }
        let kb = raw.data.keyboard;
        if let Some(ev) = key_event_from_raw(kb.VKey, kb.Flags) {
            if let Some(sender) = EVENT_SENDER
                .get()
                .and_then(|m| m.lock().ok())
                .and_then(|g| g.as_ref().cloned())
            {
                let _ = sender.send(ev);
            }
        }
    }
}

/// Raw Input 键盘事件 → 按键类型。
/// 只统计按下（忽略抬起），忽略 overrun 与 Caps Lock。
fn key_event_from_raw(vk: u16, flags: u16) -> Option<KeyEvent> {
    if flags & RI_KEY_BREAK != 0 {
        return None;
    }
    // 0xFF = 键盘缓冲区溢出等无效码。
    let vk = vk as u32;
    if vk == 0xFF || vk == VK_CAPITAL {
        return None;
    }
    classify(vk)
}

/// 虚拟键码 → 事件类型。
/// 只识别真正用于打字的按键；Caps Lock / Shift / Ctrl / Alt / 功能键 / 方向键等
/// 全部返回 None，不计入击键/码长，也不当作选重。
fn classify(vk: u32) -> Option<KeyEvent> {
    const VK_BACK: u32 = 0x08;
    const VK_ESCAPE: u32 = 0x1B;
    const VK_RETURN: u32 = 0x0D;
    const VK_SPACE: u32 = 0x20;
    const VK_0: u32 = 0x30;
    const VK_9: u32 = 0x39;
    const VK_A: u32 = 0x41;
    const VK_Z: u32 = 0x5A;
    const VK_F1: u32 = 0x70;
    const VK_F2: u32 = 0x71;
    const VK_F3: u32 = 0x72;
    const VK_F4: u32 = 0x73;
    const VK_F5: u32 = 0x74;
    const VK_F6: u32 = 0x75;
    const VK_F7: u32 = 0x76;
    const VK_F10: u32 = 0x79;
    // 主键盘数字 1-9 用于候选选重；0 仍是普通编码键。
    const VK_1: u32 = 0x31;
    match vk {
        VK_BACK => Some(KeyEvent::Backspace),
        VK_RETURN => Some(KeyEvent::Enter),
        VK_1..=VK_9 => Some(KeyEvent::RepeatSelect),
        VK_SPACE | VK_0 | VK_A..=VK_Z => Some(KeyEvent::Key),
        // 主键盘标点键（; = , - . / ` [ \ ] '），文本里出现时要计入码长。
        0xBA..=0xC0 | 0xDB..=0xDE => Some(KeyEvent::Key),
        VK_F1 => Some(KeyEvent::Hotkey(Hotkey::Top)),
        VK_F2 => Some(KeyEvent::Hotkey(Hotkey::Push)),
        VK_F3 => Some(KeyEvent::Hotkey(Hotkey::Retry)),
        VK_F4 => Some(KeyEvent::Hotkey(Hotkey::Next)),
        VK_F5 => Some(KeyEvent::Hotkey(Hotkey::Shuffle)),
        VK_F6 => Some(KeyEvent::Hotkey(Hotkey::History)),
        VK_F7 => Some(KeyEvent::Hotkey(Hotkey::ToggleHints)),
        VK_F10 => Some(KeyEvent::Hotkey(Hotkey::PlayPause)),
        VK_ESCAPE => Some(KeyEvent::Hotkey(Hotkey::Minimize)),
        _ => None,
    }
}

const USAGE_PAGE_GENERIC: u16 = 0x01;
const USAGE_GENERIC_KEYBOARD: u16 = 0x06;

fn keyboard_device(flags: u32, hwnd_target: HWND) -> RAWINPUTDEVICE {
    RAWINPUTDEVICE {
        usUsagePage: USAGE_PAGE_GENERIC,
        usUsage: USAGE_GENERIC_KEYBOARD,
        dwFlags: flags,
        hwndTarget: hwnd_target,
    }
}

/// Raw Input 键盘采集器。new() 不注册；set_enabled(true) 注册到主窗口，
/// set_enabled(false) 注销；Drop 时兜底注销。
pub struct KeyboardHook {
    enabled: bool,
    /// 注册失败只打印一次日志（失败后仍每帧重试，但不刷屏）。
    register_failed: bool,
    pub rx: Receiver<KeyEvent>,
}

impl KeyboardHook {
    /// 创建事件通道，但**不注册** Raw Input；只有输入栏激活时才调用 set_enabled(true)。
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let sender_slot = EVENT_SENDER.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = sender_slot.lock() {
            *guard = Some(tx);
        }
        Self {
            enabled: false,
            register_failed: false,
            rx,
        }
    }

    /// Raw Input 是否已注册（决定是否由物理按键通道执行热键）。
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// 按需注册/注销键盘 Raw Input。
    pub fn set_enabled(&mut self, enabled: bool) {
        if enabled == self.enabled {
            return;
        }
        if enabled {
            let hwnd = crate::win_edge::main_hwnd();
            if hwnd == 0 {
                // 主窗口尚未就绪，下一帧再试。
                return;
            }
            let dev = keyboard_device(RIDEV_INPUTSINK, hwnd as HWND);
            let ok = unsafe {
                RegisterRawInputDevices(&dev, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32)
            };
            if ok == 0 {
                // 失败后下一帧仍会重试（窗口可能还没就绪），但日志只打一次。
                if !self.register_failed {
                    eprintln!("[keyboard] RegisterRawInputDevices 失败");
                    self.register_failed = true;
                }
                return;
            }
            self.register_failed = false;
        } else {
            let dev = keyboard_device(RIDEV_REMOVE, std::ptr::null_mut());
            unsafe {
                RegisterRawInputDevices(&dev, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32);
            }
        }
        self.enabled = enabled;
    }

    /// 排空按键事件：普通键交给统计器，热键返回给应用执行。
    /// `digits_as_select` 决定数字键是否算“选重”：目标本身是数字时为 false，
    /// 此时数字键按普通编码键统计（总键数不变，只影响“选重”次数）。
    pub fn drain(&self, stats: &mut KeyStats, digits_as_select: bool) -> Vec<Hotkey> {
        let mut hotkeys = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            let ev = normalize_event(ev, digits_as_select);
            if let KeyEvent::Hotkey(h) = ev {
                hotkeys.push(h);
            }
            stats.feed(ev);
        }
        hotkeys
    }
}

/// 按上下文归一化数字键：当前待输入字不是数字时，数字键不再算选重，按普通键计。
fn normalize_event(ev: KeyEvent, digits_as_select: bool) -> KeyEvent {
    match ev {
        KeyEvent::RepeatSelect if !digits_as_select => KeyEvent::Key,
        other => other,
    }
}

impl Drop for KeyboardHook {
    fn drop(&mut self) {
        self.set_enabled(false);
        if let Some(m) = EVENT_SENDER.get() {
            if let Ok(mut guard) = m.lock() {
                *guard = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_keys() {
        assert_eq!(classify(0x08), Some(KeyEvent::Backspace));
        assert_eq!(classify(0x0D), Some(KeyEvent::Enter));
        assert_eq!(classify(0x31), Some(KeyEvent::RepeatSelect));
        assert_eq!(classify(0x39), Some(KeyEvent::RepeatSelect));
        assert_eq!(classify(0x30), Some(KeyEvent::Key)); // 0 不是选重
        assert_eq!(classify(0x41), Some(KeyEvent::Key)); // A
        assert_eq!(classify(0x5A), Some(KeyEvent::Key)); // Z
        assert_eq!(classify(0x20), Some(KeyEvent::Key)); // Space
        assert_eq!(classify(0xBA), Some(KeyEvent::Key)); // ;
        assert_eq!(classify(0xDE), Some(KeyEvent::Key)); // '
    }

    #[test]
    fn classify_ignores_non_typing_keys() {
        // 修饰键 / 大写锁定 / 方向键 / 小键盘 / 系统键都不计击键。
        for vk in [
            0x14, // Caps Lock
            0x10, // Shift
            0x11, // Ctrl
            0x12, // Alt
            0x15, // Shift (right)
            0x25, // Left
            0x26, // Up
            0x60, // NumPad 0
            0x5B, // Windows
            0x09, // Tab
            0x2D, // Insert
            0x2E, // Delete
        ] {
            assert_eq!(classify(vk), None, "vk=0x{vk:02X}");
        }
    }

    #[test]
    fn classify_hotkeys() {
        assert_eq!(classify(0x70), Some(KeyEvent::Hotkey(Hotkey::Top)));
        assert_eq!(classify(0x71), Some(KeyEvent::Hotkey(Hotkey::Push)));
        assert_eq!(classify(0x72), Some(KeyEvent::Hotkey(Hotkey::Retry)));
        assert_eq!(classify(0x73), Some(KeyEvent::Hotkey(Hotkey::Next)));
        assert_eq!(classify(0x74), Some(KeyEvent::Hotkey(Hotkey::Shuffle)));
        assert_eq!(classify(0x75), Some(KeyEvent::Hotkey(Hotkey::History)));
        assert_eq!(classify(0x76), Some(KeyEvent::Hotkey(Hotkey::ToggleHints)));
        assert_eq!(classify(0x79), Some(KeyEvent::Hotkey(Hotkey::PlayPause)));
        assert_eq!(classify(0x1B), Some(KeyEvent::Hotkey(Hotkey::Minimize)));
    }

    #[test]
    fn raw_key_event_filter() {
        // 按下统计，抬起忽略。
        assert_eq!(key_event_from_raw(0x41, 0), Some(KeyEvent::Key));
        assert_eq!(key_event_from_raw(0x41, RI_KEY_BREAK), None);
        assert_eq!(key_event_from_raw(0x08, 0), Some(KeyEvent::Backspace));
        assert_eq!(key_event_from_raw(0x0D, 0), Some(KeyEvent::Enter));
        assert_eq!(key_event_from_raw(0x31, 0), Some(KeyEvent::RepeatSelect));
        // Caps Lock、overrun、小键盘数字不计数。
        assert_eq!(key_event_from_raw(VK_CAPITAL as u16, 0), None);
        assert_eq!(key_event_from_raw(0xFF, 0), None);
        assert_eq!(key_event_from_raw(0x61, 0), None);
    }

    #[test]
    fn digits_become_plain_keys_when_target_is_digit() {
        // 目标字是数字时，数字键按普通键计；否则保留“选重”。
        assert_eq!(
            normalize_event(KeyEvent::RepeatSelect, true),
            KeyEvent::RepeatSelect
        );
        assert_eq!(normalize_event(KeyEvent::RepeatSelect, false), KeyEvent::Key);
        assert_eq!(normalize_event(KeyEvent::Enter, false), KeyEvent::Enter);
    }

    #[test]
    fn stats_feed() {
        let mut s = KeyStats::default();
        s.feed(KeyEvent::Key);
        s.feed(KeyEvent::Backspace);
        s.feed(KeyEvent::Enter);
        s.feed(KeyEvent::RepeatSelect);
        assert_eq!(s.total, 4);
        assert_eq!(s.backspace, 1);
        assert_eq!(s.corrections, 0);
        assert_eq!(s.enter, 1);
        assert_eq!(s.repeat_select, 1);
        s.add_corrections(2);
        assert_eq!(s.corrections, 2);
    }
}
