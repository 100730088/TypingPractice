//! 数据模型：文本源、打字会话、指标计算。

pub mod metrics;
pub mod session;
pub mod text;

pub use metrics::{ConditionJoin, ConditionMetric, ElseAction, SessionMetrics};
pub use session::{CharState, InputMode, Mode, Session};
pub use text::TextSource;
