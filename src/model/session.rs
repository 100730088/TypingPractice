//! 打字会话：逐字比对、上屏缓冲、错字状态、计时。

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

/// 打字模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    /// 跟打：上方原文对照，下方输入。
    #[default]
    Follow,
    /// 盲打：隐藏原文，输入后校验。
    Blind,
    /// 自由：无对照，自由输入，仅统计速度/字数。
    Free,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Follow, Mode::Blind, Mode::Free];
    pub fn label(self) -> &'static str {
        match self {
            Mode::Follow => "跟打",
            Mode::Blind => "盲打",
            Mode::Free => "自由",
        }
    }
}

/// 输入模式：决定示例框与输入框的排布方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum InputMode {
    /// 分栏：上方示例框、下方输入框。
    #[default]
    Split,
    /// 覆盖：只显示示例框，直接在示例文字上输入。
    Overlay,
}

impl InputMode {
    pub const ALL: [InputMode; 2] = [InputMode::Overlay, InputMode::Split];
    pub fn label(self) -> &'static str {
        match self {
            InputMode::Split => "分栏",
            InputMode::Overlay => "覆盖",
        }
    }
}

/// 单个目标字的比对状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharState {
    /// 已输入且正确。
    Correct,
    /// 已输入但错误。
    Wrong,
    /// 当前待输入位置。
    Current,
    /// 尚未输入。
    Pending,
}

/// 一个段落的打字会话。
#[derive(Debug)]
pub struct Session {
    /// 会话唯一编号（用于渲染缓存失效，避免按文本内容比较）。
    pub id: u64,
    /// 目标文本（当前段）。多个视图共享同一份字符数据，不再每帧克隆。
    pub target: Arc<Vec<char>>,
    /// 输入修订号：每次 feed 自增，盲打等随输入变化的显示据此失效缓存。
    pub input_rev: u64,
    /// 用户上屏文本（来自 IME Commit 后的 TextEdit）。
    pub input: String,
    /// 输入文本的字符数组（随 feed 重建，渲染直接共享）。
    input_chars: Arc<Vec<char>>,
    /// 逐字比对状态（随 feed 重建）。
    states: Arc<Vec<CharState>>,
    /// 已输入字数 / 正确字数 / 错误字数（随 feed 缓存）。
    input_count: usize,
    correct_count: usize,
    wrong_count: usize,
    pub mode: Mode,
    /// 段号（从 1 开始）。
    pub segment: usize,
    /// 总段数。
    pub total_segments: usize,
    /// 首字上屏时刻（计时起点）。
    started: Option<Instant>,
    /// 暂停累计时长。
    paused_duration: Duration,
    /// 当前暂停开始时刻（Some 表示暂停中）。
    pause_start: Option<Instant>,
    pub finished: bool,
    /// 手动结束本段（状态栏图标点“结束”）：计时冻结，图标显示为停止。
    pub stopped: bool,
    /// 最后一次输入活动时刻（用于 10 秒无输入自动暂停）。
    last_input_at: Option<Instant>,
}

impl Session {
    pub fn new(target: &str, mode: Mode, segment: usize, total_segments: usize) -> Self {
        let mut session = Self {
            id: NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed),
            target: Arc::new(target.chars().collect()),
            input_rev: 0,
            input: String::new(),
            input_chars: Arc::new(Vec::new()),
            states: Arc::new(Vec::new()),
            input_count: 0,
            correct_count: 0,
            wrong_count: 0,
            mode,
            segment,
            total_segments,
            started: None,
            paused_duration: Duration::ZERO,
            pause_start: None,
            finished: false,
            stopped: false,
            last_input_at: None,
        };
        session.rebuild_cached();
        session
    }

    /// 重建输入字符数组、逐字状态与计数（只在输入变化时调用一次）。
    fn rebuild_cached(&mut self) {
        let mut input_chars = Vec::with_capacity(self.input.len().min(self.target.len().max(8)));
        let mut states = Vec::with_capacity(self.target.len());
        let mut input = self.input.chars();
        let mut correct = 0;
        let mut wrong = 0;
        let mut exhausted = false;
        for target in self.target.iter() {
            match input.next() {
                Some(c) => {
                    input_chars.push(c);
                    if c == *target {
                        correct += 1;
                        states.push(CharState::Correct);
                    } else {
                        wrong += 1;
                        states.push(CharState::Wrong);
                    }
                }
                None => {
                    states.push(if exhausted {
                        CharState::Pending
                    } else {
                        CharState::Current
                    });
                    exhausted = true;
                }
            }
        }
        input_chars.extend(input);
        self.input_count = input_chars.len();
        self.correct_count = correct;
        self.wrong_count = wrong;
        self.input_chars = Arc::new(input_chars);
        self.states = Arc::new(states);
    }

    /// 开始计时（若尚未开始）。原版以首次按键为计时起点。
    /// 首次按键开始的时刻（用于首次启动计时）。若尚未开始则开始计时。
    pub fn ensure_started(&mut self) {
        if self.started.is_none() {
            self.started = Some(Instant::now());
            self.last_input_at = self.started;
        }
    }

    /// 本段是否已开始输入（首个非空上屏后才算开始，用于延迟创建记录行）。
    pub fn has_started(&self) -> bool {
        self.started.is_some()
    }

    /// 恢复上次进度：把已用时长作为计时起点偏移，并以暂停状态等待继续。
    /// 已用时长不丢，速度 / 击键等指标接着上次累计；按键后自动继续计时。
    pub fn restore_elapsed(&mut self, elapsed: Duration) {
        if elapsed.is_zero() {
            return;
        }
        let now = Instant::now();
        self.started = Some(now.checked_sub(elapsed).unwrap_or(now));
        self.paused_duration = Duration::ZERO;
        self.pause_start = None;
        self.last_input_at = Some(now);
        self.toggle_pause();
    }

    /// 当前待输入的位置是否应输入 ASCII 字符（英文、数字、符号）。
    pub fn expects_ascii(&self) -> bool {
        self.target.get(self.input_count).is_some_and(|ch| ch.is_ascii())
    }

    /// 记录一次输入活动（用于长时间无输入自动暂停）。
    pub fn touch(&mut self) {
        self.last_input_at = Some(Instant::now());
    }

    /// 超过 `idle` 没有输入时自动暂停，返回是否刚触发暂停。
    pub fn auto_pause_if_idle(&mut self, now: Instant, idle: Duration) -> bool {
        if self.started.is_none() || self.stopped || self.is_paused() {
            return false;
        }
        let Some(last) = self.last_input_at else {
            return false;
        };
        if now.duration_since(last) < idle {
            return false;
        }
        self.toggle_pause();
        true
    }

    /// 喂入新的上屏文本。首次非空时启动计时。
    pub fn feed(&mut self, text: &str) {
        if !text.is_empty() {
            self.ensure_started();
        }
        self.touch();
        self.input.clear();
        self.input.push_str(text);
        self.input_rev = self.input_rev.wrapping_add(1);
        self.rebuild_cached();
        // 输入长度达到目标长度且逐字全对才算完成（跟打/盲打）。
        // 最后一个字打错时不判定完成，改对后才完成。
        self.finished = self.mode != Mode::Free
            && !self.target.is_empty()
            && self.input_count >= self.target.len()
            && self.wrong_count == 0;
        if self.finished && self.pause_start.is_some() && !self.stopped {
            self.toggle_pause();
        }
    }

    /// 逐字比对状态，同时返回（正确字数, 错误字数）。
    /// 状态与计数都在 feed 时缓存，这里只共享 Arc 与读取计数。
    pub fn char_states_with_counts(&self) -> (Arc<Vec<CharState>>, (usize, usize)) {
        (self.states.clone(), (self.correct_count, self.wrong_count))
    }

    /// 输入字符数组（共享）。
    pub fn input_chars(&self) -> Arc<Vec<char>> {
        self.input_chars.clone()
    }

    /// 当前待输入字（用于字根提示）。输入已满返回 None。
    pub fn current_char(&self) -> Option<char> {
        self.target.get(self.input_count).copied()
    }

    pub fn correct_count(&self) -> usize {
        self.correct_count
    }

    pub fn wrong_count(&self) -> usize {
        self.wrong_count
    }

    pub fn input_count(&self) -> usize {
        self.input_count
    }

    pub fn toggle_pause(&mut self) {
        // 已手动结束的段不再恢复计时（点“开始”会重打本段）。
        if self.started.is_none() || self.stopped {
            return;
        }
        match self.pause_start.take() {
            Some(t) => {
                self.paused_duration += t.elapsed();
                // 恢复后重新计时，否则空闲计时仍停在上次输入时刻会立刻再次暂停。
                self.last_input_at = Some(Instant::now());
            }
            None => self.pause_start = Some(Instant::now()),
        }
    }

    pub fn is_paused(&self) -> bool {
        self.pause_start.is_some()
    }

    /// 手动结束本段：冻结计时并标记为已停止（不触发换段/记账流程）。
    pub fn stop(&mut self) {
        if self.started.is_some() && self.pause_start.is_none() {
            self.toggle_pause();
        }
        self.stopped = true;
    }

    /// 在输入栏重新按键时回到开始状态：停止与暂停都恢复计时。
    pub fn resume_if_inactive(&mut self) {
        if self.stopped {
            self.stopped = false;
        }
        if self.started.is_some() && self.pause_start.is_some() {
            self.toggle_pause();
        }
    }

    /// 有效打字时长（扣除暂停）。
    pub fn elapsed(&self) -> Duration {
        let Some(started) = self.started else {
            return Duration::ZERO;
        };
        let total = started.elapsed();
        let paused = self.paused_duration
            + self.pause_start.map(|t| t.elapsed()).unwrap_or(Duration::ZERO);
        total.saturating_sub(paused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn char_states_compare() {
        let mut s = Session::new("abc", Mode::Follow, 1, 1);
        assert_eq!(s.char_states_with_counts().0[0], CharState::Current);
        s.feed("aX");
        let (states, counts) = s.char_states_with_counts();
        assert_eq!(states[0], CharState::Correct);
        assert_eq!(states[1], CharState::Wrong);
        assert_eq!(states[2], CharState::Current);
        assert_eq!(counts, (1, 1));
        assert_eq!(s.current_char(), Some('c'));
    }

    #[test]
    fn expects_ascii_tracks_target_char() {
        let mut s = Session::new("F1中", Mode::Follow, 1, 1);
        assert!(s.expects_ascii());
        s.feed("F");
        assert!(s.expects_ascii());
        s.feed("F1");
        assert!(!s.expects_ascii());
        s.feed("F1中");
        assert!(!s.expects_ascii());
    }

    #[test]
    fn finish_when_input_reaches_target() {
        let mut s = Session::new("ab", Mode::Follow, 1, 1);
        s.feed("ab");
        assert!(s.finished);
    }

    #[test]
    fn last_char_wrong_not_finished() {
        let mut s = Session::new("ab", Mode::Follow, 1, 1);
        s.feed("aX");
        assert!(!s.finished);
        // 改对最后一个字后才完成。
        s.feed("ab");
        assert!(s.finished);
    }

    #[test]
    fn free_mode_never_auto_finishes() {
        let mut s = Session::new("ab", Mode::Free, 1, 1);
        s.feed("abxyz");
        assert!(!s.finished);
    }

    #[test]
    fn stop_freezes_timer_without_finishing() {
        let mut s = Session::new("ab", Mode::Follow, 1, 1);
        s.feed("a");
        s.stop();
        assert!(s.stopped);
        // 结束后计时冻结（等价于暂停），但不触发完成流程。
        assert!(s.is_paused());
        assert!(!s.finished);
    }

    #[test]
    fn char_states_marks_current_and_pending() {
        let mut s = Session::new("abc", Mode::Follow, 1, 1);
        // 未输入：第一个字为当前字，其余待输入。
        assert_eq!(
            s.char_states_with_counts().0.as_slice(),
            &[CharState::Current, CharState::Pending, CharState::Pending]
        );
        // 输入一个对、一个错：当前字顺延到最后一位。
        s.feed("ax");
        let (states, counts) = s.char_states_with_counts();
        assert_eq!(
            states.as_slice(),
            &[CharState::Correct, CharState::Wrong, CharState::Current]
        );
        assert_eq!(counts, (1, 1));
        assert_eq!(s.char_states_with_counts().1, (1, 1));
        assert_eq!(s.correct_count(), 1);
        assert_eq!(s.wrong_count(), 1);
    }

    #[test]
    fn auto_pause_after_idle() {
        let mut s = Session::new("ab", Mode::Follow, 1, 1);
        s.feed("a");
        let idle = Duration::from_secs(10);
        // 未到 10 秒不暂停。
        assert!(!s.auto_pause_if_idle(Instant::now() + Duration::from_secs(3), idle));
        assert!(!s.is_paused());
        // 超过 10 秒自动暂停，且暂停后不再重复触发。
        let later = Instant::now() + Duration::from_secs(11);
        assert!(s.auto_pause_if_idle(later, idle));
        assert!(s.is_paused());
        assert!(!s.auto_pause_if_idle(later, idle));
    }

    #[test]
    fn restore_elapsed_keeps_elapsed_and_pauses() {
        let mut s = Session::new("abc", Mode::Follow, 1, 1);
        s.feed("a");
        s.restore_elapsed(Duration::from_secs(30));
        assert!(s.has_started());
        assert!(s.is_paused());
        let secs = s.elapsed().as_secs_f64();
        assert!((secs - 30.0).abs() < 0.2, "{secs}");
        // 已暂停时不再触发空闲自动暂停。
        assert!(!s.auto_pause_if_idle(Instant::now() + Duration::from_secs(60), Duration::from_secs(10)));
        // 继续后计时接着上次的已用时长。
        s.resume_if_inactive();
        assert!(!s.is_paused());
        assert!(s.elapsed() >= Duration::from_secs(30));
    }

    #[test]
    fn typing_resumes_from_stopped() {
        let mut s = Session::new("ab", Mode::Follow, 1, 1);
        s.feed("a");
        s.stop();
        assert!(s.stopped && s.is_paused());
        // 停止后在输入栏按键：回到开始状态并继续计时。
        s.resume_if_inactive();
        assert!(!s.stopped);
        assert!(!s.is_paused());
        // 暂停后在输入栏按键：同样回到开始状态。
        s.toggle_pause();
        assert!(s.is_paused());
        s.resume_if_inactive();
        assert!(!s.is_paused());
    }
}
