//! 输入捕获：Windows 低级键盘钩子。

pub mod keyboard_hook;

pub use keyboard_hook::{Hotkey, KeyStats, KeyboardHook};
