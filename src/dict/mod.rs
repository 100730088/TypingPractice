//! 字典引擎：五笔三套拆字码表 + 拼音反查表 + 字根字体注册。
//! 解析逻辑移植自本地项目 `D:\CodeBuddy\WindInput_Dict`。

pub mod fonts;
pub mod loader;

#[allow(unused_imports)]
pub use loader::{Dict, Hint, WubiScheme};
