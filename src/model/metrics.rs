//! 指标计算：速度/准确率/击键/码长/回改/退格/键准等。

use serde::{Deserialize, Serialize};

use crate::input::KeyStats;
use crate::model::session::{Mode, Session};

/// 换段条件可用的指标（发文窗口“速度/回改”两个下拉框）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ConditionMetric {
    /// 击键（键/秒）。
    Keystroke,
    /// 速度（字/分）。
    #[default]
    Speed,
    /// 实际码长。
    CodeLength,
    /// 回改次数。
    Corrections,
    /// 退格次数。
    Backspaces,
    /// 选重次数。
    RepeatSelect,
    /// 键准（%）。
    KeyAccuracy,
    /// 总按键次数。
    Count,
}

impl ConditionMetric {
    pub const ALL: [Self; 8] = [
        Self::Keystroke,
        Self::Speed,
        Self::CodeLength,
        Self::Corrections,
        Self::Backspaces,
        Self::RepeatSelect,
        Self::KeyAccuracy,
        Self::Count,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Keystroke => "击键",
            Self::Speed => "速度",
            Self::CodeLength => "码长",
            Self::Corrections => "回改",
            Self::Backspaces => "退格",
            Self::RepeatSelect => "选重",
            Self::KeyAccuracy => "键准",
            Self::Count => "次数",
        }
    }

    pub fn value(self, m: &SessionMetrics) -> f64 {
        match self {
            Self::Keystroke => m.keystroke_rate,
            Self::Speed => m.speed,
            Self::CodeLength => m.code_length,
            Self::Corrections => m.corrections as f64,
            Self::Backspaces => m.backspaces as f64,
            Self::RepeatSelect => m.repeat_selects as f64,
            Self::KeyAccuracy => m.key_accuracy.unwrap_or(0.0),
            Self::Count => m.key_count as f64,
        }
    }
}

/// 两个换段条件之间的连接方式（发文窗口“或/且”下拉框）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ConditionJoin {
    /// 任一条件满足即可换段。
    Or,
    /// 两个条件同时满足才换段。
    #[default]
    And,
}

impl ConditionJoin {
    pub const ALL: [Self; 2] = [Self::Or, Self::And];

    pub fn label(self) -> &'static str {
        match self {
            Self::Or => "或",
            Self::And => "且",
        }
    }

    /// 按连接方式合并两个条件是否成立。
    pub fn eval(self, cond1: bool, cond2: bool) -> bool {
        match self {
            Self::Or => cond1 || cond2,
            Self::And => cond1 && cond2,
        }
    }
}

/// 未达换段条件时对当前段的处理方式（“否则”下拉框）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ElseAction {
    /// 把当前段文字打乱后重打。
    #[default]
    Shuffle,
    /// 原样重打当前段。
    Retry,
    /// 不处理，停在本段。
    Ignore,
}

impl ElseAction {
    pub const ALL: [Self; 3] = [Self::Shuffle, Self::Retry, Self::Ignore];

    pub fn label(self) -> &'static str {
        match self {
            Self::Shuffle => "乱序",
            Self::Retry => "重打",
            Self::Ignore => "不处理",
        }
    }
}

/// 一次会话的全部指标快照。
#[derive(Debug, Clone, Default)]
#[allow(dead_code)]
pub struct SessionMetrics {
    /// 打字模式（跟打 / 盲打 / 自由），随成绩一起记录，便于区分口径。
    pub mode: Mode,
    /// 速度（字/分）：正确上屏字数 ÷ 用时。
    pub speed: f64,
    /// 准确率（%）：正确字数 ÷ 已输入字数。
    pub accuracy: f64,
    /// 用时（秒）。
    pub seconds: f64,
    /// 字数：本段已输入字数（整段打满时即段目标字数）。
    pub char_count: usize,
    /// 正确字数。
    pub correct_count: usize,
    /// 错字数。
    pub wrong_count: usize,
    /// 击键（键/秒）：物理按键数 ÷ 用时。
    pub keystroke_rate: f64,
    /// 实际码长：物理按键数 ÷ 已输入字数。
    pub code_length: f64,
    /// 理论码长（五笔编码长度均值）。
    pub theory_code_length: f64,
    /// 回改次数（在跟打区删除已上屏字，按删除字数计）。
    pub corrections: usize,
    /// 退格次数（输入法候选/编码阶段的退格，不含回改）。
    pub backspaces: usize,
    /// 回车次数。
    pub enters: usize,
    /// 选重次数。
    pub repeat_selects: usize,
    /// 键准（%）：有效键数 ÷ 总键数，有效键数 = 总键数 − 物理退格次数；
    /// 没有任何物理按键时为 None（无数据，不记为 0%）。
    pub key_accuracy: Option<f64>,
    /// 总按键次数（物理按键）。
    pub key_count: usize,
}

impl SessionMetrics {
    /// 从会话 + 按键统计 + 理论码长计算快照。
    pub fn compute(session: &Session, keys: &KeyStats, theory_code_length: f64) -> Self {
        Self::compute_with(
            session,
            keys,
            theory_code_length,
            (session.correct_count(), session.wrong_count()),
            session.input_count(),
        )
    }

    /// 与 `compute` 相同，但复用调用方已遍历得到的结果：
    /// `counts` 为（正确字数, 错误字数），`input_count` 为已输入字数。
    /// 渲染路径每帧都要算指标，避免对同一份输入反复扫描。
    pub fn compute_with(
        session: &Session,
        keys: &KeyStats,
        theory_code_length: f64,
        counts: (usize, usize),
        input_count: usize,
    ) -> Self {
        let seconds = session.elapsed().as_secs_f64();
        // 自由模式没有示例文本：字数与速度按已输入字数统计。
        let free = session.mode == Mode::Free;
        let correct = if free { input_count } else { counts.0 };
        // 字数与码长分母统一按已输入字数：整段打满时与段目标字数相等；
        // 只输入一部分就结束（双击结束 / 实时记录行）时若用段目标字数，
        // 码长会偏小、正确字数/总字数也会与准确率互相矛盾。
        let char_count = input_count;

        let speed = if seconds > 0.0 {
            correct as f64 / seconds * 60.0
        } else {
            0.0
        };
        let accuracy = if input_count > 0 {
            correct as f64 / input_count as f64 * 100.0
        } else {
            100.0
        };
        let keystroke_rate = if seconds > 0.0 {
            keys.total as f64 / seconds
        } else {
            0.0
        };
        let code_length = if char_count > 0 {
            keys.total as f64 / char_count as f64
        } else {
            0.0
        };
        // 原版口径：回改 + 退格 = 物理退格键总次数；键准 = (键数 - 物理退格) / 键数。
        // 键准只惩罚物理退格键：修正按“删除字数”计、退格按“按键次数”计，
        // 用鼠标 / Delete 删除时修正可能大于物理退格次数，直接相加会重复扣分。
        let corrections = keys.corrections;
        let backspaces = keys.backspace.saturating_sub(corrections);
        let key_accuracy = (keys.total > 0).then(|| {
            keys.total.saturating_sub(keys.backspace) as f64 / keys.total as f64 * 100.0
        });

        Self {
            mode: session.mode,
            speed,
            accuracy,
            seconds,
            char_count,
            correct_count: correct,
            wrong_count: counts.1,
            keystroke_rate,
            code_length,
            theory_code_length,
            corrections,
            backspaces,
            enters: keys.enter,
            repeat_selects: keys.repeat_select,
            key_accuracy,
            key_count: keys.total,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::keyboard_hook::KeyEvent;
    use crate::model::session::Mode;

    #[test]
    fn metrics_follow_original_formulas() {
        let mut session = Session::new("abcde".into(), Mode::Follow, 1, 1);
        session.feed("abcde".into());
        let mut keys = KeyStats::default();
        for _ in 0..10 {
            keys.feed(KeyEvent::Key);
        }
        keys.feed(KeyEvent::Backspace);
        keys.feed(KeyEvent::Backspace);
        keys.feed(KeyEvent::Backspace);
        keys.feed(KeyEvent::RepeatSelect);
        // 3 次物理退格中 2 次是回改（删已上屏字），1 次是候选窗退格。
        keys.add_corrections(2);

        let m = SessionMetrics::compute(&session, &keys, 2.0);
        assert_eq!(m.mode, Mode::Follow);
        assert_eq!(m.corrections, 2);
        assert_eq!(m.backspaces, 1);
        // 码长 = 键数 / 字数
        assert!((m.code_length - 14.0 / 5.0).abs() < 1e-9);
        // 键准 = (14 - 2 - 1) / 14
        let expect = 11.0 / 14.0 * 100.0;
        assert!((m.key_accuracy.unwrap() - expect).abs() < 1e-9);
    }

    #[test]
    fn partial_input_uses_typed_count_for_length_and_accuracy() {
        // 只输入 4/10 个字就结束（双击结束 / 实时记录行）：字数与码长分母都按已输入字数，
        // “正确字数 / 总字数”才能与准确率一致。
        let mut session = Session::new("abcdefghij".into(), Mode::Follow, 1, 1);
        session.feed("abcx".into());
        let mut keys = KeyStats::default();
        for _ in 0..14 {
            keys.feed(KeyEvent::Key);
        }

        let m = SessionMetrics::compute(&session, &keys, 0.0);
        assert_eq!(m.char_count, 4);
        assert_eq!(m.correct_count, 3);
        assert_eq!(m.wrong_count, 1);
        assert!((m.accuracy - 75.0).abs() < 1e-9);
        // 码长 = 键数 / 已输入字数（而不是段目标字数 10）。
        assert!((m.code_length - 14.0 / 4.0).abs() < 1e-9);
    }

    #[test]
    fn key_accuracy_counts_only_physical_backspaces() {
        // 修正（删除字数）可能大于物理退格次数（鼠标选中删除 / Delete 键），
        // 键准只按物理退格扣分，不会被压到 0。
        let session = Session::new("ab".into(), Mode::Follow, 1, 1);
        let mut keys = KeyStats::default();
        keys.feed(KeyEvent::Key);
        keys.feed(KeyEvent::Backspace);
        keys.add_corrections(3);
        let m = SessionMetrics::compute(&session, &keys, 1.0);
        assert_eq!(m.corrections, 3);
        assert_eq!(m.backspaces, 0);
        // 2 个键里 1 次物理退格 → 50%，而不是 (2 - 3 - 0) / 2 被夹成 0%。
        assert!((m.key_accuracy.unwrap() - 50.0).abs() < 1e-9);
    }

    #[test]
    fn key_accuracy_is_none_without_physical_keys() {
        // 粘贴等不经 Raw Input 的上屏方式：有字数、无物理按键，键准应为“无数据”而不是 0%。
        let mut session = Session::new("ab".into(), Mode::Follow, 1, 1);
        session.feed("ab".into());
        let m = SessionMetrics::compute(&session, &KeyStats::default(), 2.0);
        assert_eq!(m.char_count, 2);
        assert!((m.accuracy - 100.0).abs() < 1e-9);
        assert_eq!(m.key_accuracy, None);
        assert_eq!(ConditionMetric::KeyAccuracy.value(&m), 0.0);
    }
}
