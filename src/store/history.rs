//! 成绩历史：每段打完后追加一行 JSON 到 exe 同目录的 history.jsonl。

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;

use serde::Deserialize;

use crate::dict::loader::base_dir;
use crate::dict::WubiScheme;
use crate::model::SessionMetrics;

fn history_path() -> PathBuf {
    base_dir().join("history.jsonl")
}

/// 一条历史成绩记录，对应 `history.jsonl` 中的一行。
#[derive(Debug, Clone, Deserialize)]
pub struct HistoryRecord {
    pub time: String,
    pub scheme: String,
    pub file: String,
    pub segment: usize,
    pub speed: f64,
    pub keystroke_rate: f64,
    pub code_length: f64,
    pub theory_code_length: f64,
    pub correct_count: usize,
    pub char_count: usize,
    pub wrong_count: usize,
    pub seconds: f64,
    pub corrections: usize,
    pub backspaces: usize,
    pub repeat_selects: usize,
    pub key_count: usize,
    pub accuracy: f64,
    pub key_accuracy: f64,
}

/// 读取 exe 同目录的 `history.jsonl` 中的全部成绩。
/// 文件不存在或某行损坏时跳过该行，不影响其余记录。
pub fn load_records() -> Vec<HistoryRecord> {
    let text = match std::fs::read_to_string(history_path()) {
        Ok(text) => text,
        Err(_) => return Vec::new(),
    };
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// 成绩方案名：与发文界面下拉保持一致（五笔86 / 五笔98 / 五笔06）。
pub fn scheme_label(scheme: WubiScheme) -> &'static str {
    scheme.label()
}

/// 本地时间 "YYYY-MM-DD HH:MM:SS"。
#[cfg(windows)]
pub fn now_string() -> String {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut st) };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
    )
}

#[cfg(not(windows))]
pub fn now_string() -> String {
    String::new()
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn num(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    if r == 0.0 {
        "0".to_owned()
    } else {
        format!("{r}")
    }
}

/// 组装一行历史记录（不含结尾换行）。
pub fn format_line(
    time: &str,
    scheme: WubiScheme,
    file: &str,
    segment: usize,
    m: &SessionMetrics,
) -> String {
    format!(
        concat!(
            "{{\"time\":\"{}\",\"scheme\":\"{}\",\"file\":\"{}\",\"segment\":{},",
            "\"speed\":{},\"keystroke_rate\":{},\"code_length\":{},\"theory_code_length\":{},",
            "\"correct_count\":{},\"char_count\":{},\"wrong_count\":{},\"seconds\":{},",
            "\"corrections\":{},\"backspaces\":{},\"repeat_selects\":{},\"key_count\":{},",
            "\"accuracy\":{},\"key_accuracy\":{}}}"
        ),
        json_escape(time),
        json_escape(scheme_label(scheme)),
        json_escape(file),
        segment,
        num(m.speed),
        num(m.keystroke_rate),
        num(m.code_length),
        num(m.theory_code_length),
        m.correct_count,
        m.char_count,
        m.wrong_count,
        num(m.seconds),
        m.corrections,
        m.backspaces,
        m.repeat_selects,
        m.key_count,
        num(m.accuracy),
        num(m.key_accuracy),
    )
}

/// 由一段成绩构造查询记录（不写文件，供主窗口记录栏双击打开成绩查询时展示本轮成绩）。
pub fn to_record(
    time: &str,
    scheme: WubiScheme,
    file: &str,
    segment: usize,
    m: &SessionMetrics,
) -> HistoryRecord {
    HistoryRecord {
        time: time.to_owned(),
        scheme: scheme_label(scheme).to_owned(),
        file: file.to_owned(),
        segment,
        speed: m.speed,
        keystroke_rate: m.keystroke_rate,
        code_length: m.code_length,
        theory_code_length: m.theory_code_length,
        correct_count: m.correct_count,
        char_count: m.char_count,
        wrong_count: m.wrong_count,
        seconds: m.seconds,
        corrections: m.corrections,
        backspaces: m.backspaces,
        repeat_selects: m.repeat_selects,
        key_count: m.key_count,
        accuracy: m.accuracy,
        key_accuracy: m.key_accuracy,
    }
}

/// 追加一条成绩到 history.jsonl。
pub fn append_record(
    scheme: WubiScheme,
    file: &str,
    segment: usize,
    metrics: &SessionMetrics,
) -> std::io::Result<()> {
    let line = format_line(&now_string(), scheme, file, segment, metrics);
    append_line(&history_path(), &line)
}

fn append_line(path: &std::path::Path, line: &str) -> std::io::Result<()> {
    let mut f = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(f, "{line}")
}

/// 记录日期（time 的前 10 字符 YYYY-MM-DD）。
fn record_date(time: &str) -> &str {
    time.get(..10).unwrap_or(time)
}

/// 从整份历史文本中剔除日期早于 `before` 的行，返回（保留的文本, 删除条数）。
/// before 为空时不删除任何行；无法解析的行原样保留。
fn retain_not_before(text: &str, before: &str) -> (String, usize) {
    let before = before.trim();
    let mut kept = String::with_capacity(text.len());
    let mut removed = 0usize;
    for line in text.lines() {
        let outdated = serde_json::from_str::<HistoryRecord>(line)
            .map(|r| !before.is_empty() && record_date(&r.time) < before)
            .unwrap_or(false);
        if outdated {
            removed += 1;
        } else {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    (kept, removed)
}

/// 删除 history.jsonl 中日期早于 `before` 的记录，返回删除的条数。
pub fn delete_before(before: &str) -> std::io::Result<usize> {
    let path = history_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e),
    };
    let (kept, removed) = retain_not_before(&text, before);
    if removed > 0 {
        // 先写临时文件再替换，避免写入中途失败把原文件截断。
        let tmp = path.with_extension("jsonl.tmp");
        std::fs::write(&tmp, kept)?;
        std::fs::rename(&tmp, &path)?;
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_line_starts_with_time_and_has_fields() {
        let mut m = SessionMetrics::default();
        m.speed = 123.456;
        m.correct_count = 20;
        m.char_count = 20;
        let line = format_line("2026-12-19 15:20:30", WubiScheme::Wubi86, "二级简码.txt", 3, &m);
        assert!(line.starts_with("{\"time\":\"2026-12-19 15:20:30\","), "{line}");
        assert!(line.contains("\"scheme\":\"五笔86\""), "{line}");
        assert!(line.contains("\"file\":\"二级简码.txt\""), "{line}");
        assert!(line.contains("\"segment\":3"), "{line}");
        assert!(line.contains("\"speed\":123.46"), "{line}");
        assert!(line.ends_with('}'));
    }

    #[test]
    fn load_records_parses_written_line() {
        let mut m = SessionMetrics::default();
        m.speed = 96.29;
        m.correct_count = 10;
        m.char_count = 10;
        let line = format_line(
            "2026-12-19 15:35:28",
            WubiScheme::Wubi86,
            "常用单字前五百.txt",
            1,
            &m,
        );
        let r: HistoryRecord = serde_json::from_str(&line).unwrap();
        assert_eq!(r.time, "2026-12-19 15:35:28");
        assert_eq!(r.scheme, "五笔86");
        assert_eq!(r.file, "常用单字前五百.txt");
        assert_eq!(r.segment, 1);
        assert_eq!(r.speed, 96.29);
        assert_eq!(r.correct_count, 10);
    }

    #[test]
    fn scheme_labels() {
        assert_eq!(scheme_label(WubiScheme::Wubi86), "五笔86");
        assert_eq!(scheme_label(WubiScheme::Wubi98), "五笔98");
        assert_eq!(scheme_label(WubiScheme::Wubi06), "五笔06");
    }

    #[test]
    fn json_escape_quotes_and_backslashes() {
        assert_eq!(json_escape("a\"b\\c"), "a\\\"b\\\\c");
    }

    #[test]
    fn append_creates_and_appends_lines() {
        let path = std::env::temp_dir().join("typing_trainer_history_test.jsonl");
        let _ = std::fs::remove_file(&path);
        append_line(&path, "{\"a\":1}").unwrap();
        append_line(&path, "{\"b\":2}").unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(text, "{\"a\":1}\n{\"b\":2}\n");
    }

    #[test]
    fn retain_not_before_keeps_selected_date_and_later() {
        let mut m = SessionMetrics::default();
        m.speed = 1.0;
        let lines = [
            format_line("2026-12-18 10:00:00", WubiScheme::Wubi86, "a.txt", 1, &m),
            format_line("2026-12-19 10:00:00", WubiScheme::Wubi86, "a.txt", 2, &m),
            format_line("2026-12-20 10:00:00", WubiScheme::Wubi86, "a.txt", 3, &m),
            "{broken".to_owned(),
        ];
        let text = format!("{}\n", lines.join("\n"));

        // 只删早于选定日期的记录，选定日期当天的记录保留。
        let (kept, removed) = retain_not_before(&text, "2026-12-19");
        assert_eq!(removed, 1);
        assert!(!kept.contains("2026-12-18 10:00:00"));
        assert!(kept.contains("2026-12-19 10:00:00") && kept.contains("2026-12-20 10:00:00"));
        // 损坏行不属于任何日期，必须原样保留。
        assert!(kept.contains("{broken"));

        // 日期为空时不删除任何记录。
        let (same, removed) = retain_not_before(&text, "");
        assert_eq!(removed, 0);
        assert_eq!(same, text);
    }

    #[test]
    fn now_string_format() {
        let s = now_string();
        assert_eq!(s.len(), 19, "{s}");
        assert_eq!(s.as_bytes()[4], b'-');
        assert_eq!(s.as_bytes()[10], b' ');
        assert_eq!(s.as_bytes()[13], b':');
    }
}
