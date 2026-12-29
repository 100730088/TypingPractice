//! 上次练习进度：退出时写入 exe 同目录的 progress.toml，
//! 下次启动时状态栏显示“继续上次进度”胶囊，点击即可接着打。

use std::path::PathBuf;

use serde::{Deserialize, Deserializer, Serialize};

use crate::dict::loader::base_dir;
use crate::model::Mode;

fn default_scheme_key() -> String {
    "wubi86".to_owned()
}

/// 兼容旧版进度文件里的枚举名（Wubi86 / Wubi98 / Wubi06），统一转成提示卡片 key。
fn deserialize_scheme<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    Ok(match value.as_str() {
        "Wubi86" => "wubi86".to_owned(),
        "Wubi98" => "wubi98".to_owned(),
        "Wubi06" => "wubi06".to_owned(),
        _ => value,
    })
}

fn progress_path() -> PathBuf {
    base_dir().join("progress.toml")
}

/// 退出时保存的练习进度（当前文章的分段、所在段、已输入内容与计时）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Progress {
    /// 当前文章切分出的全部段落。
    #[serde(default)]
    pub segments: Vec<String>,
    /// 当前段索引（0-based）。
    #[serde(default)]
    pub segment_index: usize,
    /// 当前段已上屏的文本。
    #[serde(default)]
    pub input: String,
    /// 发文列表的选中项（0 = 剪切板）。
    #[serde(default)]
    pub selected: usize,
    /// 当前练习的文章文件名（用于成绩记录与状态栏标题）。
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub mode: Mode,
    #[serde(default = "default_scheme_key", deserialize_with = "deserialize_scheme")]
    pub scheme: String,
    /// 本段已用时长（秒，扣除暂停）。
    #[serde(default)]
    pub seconds: f64,
    /// 本段物理按键统计（击键 / 码长 / 键准接着累计）。
    #[serde(default)]
    pub key_total: usize,
    #[serde(default)]
    pub key_backspace: usize,
    #[serde(default)]
    pub key_enter: usize,
    #[serde(default)]
    pub key_repeat_select: usize,
    #[serde(default)]
    pub key_corrections: usize,
}

impl Progress {
    /// 读取上次进度；文件不存在、解析失败或内容为空时返回 None。
    pub fn load() -> Option<Self> {
        let text = std::fs::read_to_string(progress_path()).ok()?;
        match toml::from_str::<Self>(&text) {
            Ok(p) if !p.segments.is_empty() || !p.input.is_empty() => Some(p),
            Ok(_) => None,
            Err(e) => {
                eprintln!("[progress] 解析失败: {e}");
                None
            }
        }
    }

    pub fn save(&self) {
        match toml::to_string_pretty(self) {
            Ok(text) => {
                // 每段打完都会写一次进度：先写临时文件再改名，
                // 避免写到一半被中断留下半截 TOML 导致下次启动读不出进度。
                let path = progress_path();
                let tmp = path.with_extension("toml.tmp");
                if let Err(e) =
                    std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &path))
                {
                    eprintln!("[progress] 写盘失败: {e}");
                    let _ = std::fs::remove_file(&tmp);
                }
            }
            Err(e) => eprintln!("[progress] 序列化失败: {e}"),
        }
    }

    /// 删除进度文件（没有可继续的进度时调用），避免下次启动展示过期的“继续上次进度”。
    pub fn clear() {
        match std::fs::remove_file(progress_path()) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => eprintln!("[progress] 删除进度文件失败: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_toml_roundtrip() {
        let p = Progress {
            segments: vec!["第一段".to_owned(), "第二段".to_owned()],
            segment_index: 1,
            input: "第二".to_owned(),
            selected: 3,
            file: "常用单字.txt".to_owned(),
            mode: Mode::Blind,
            scheme: "wubi98".to_owned(),
            seconds: 12.5,
            key_total: 40,
            key_backspace: 2,
            key_enter: 1,
            key_repeat_select: 3,
            key_corrections: 1,
        };
        let text = toml::to_string_pretty(&p).expect("进度应能序列化");
        let parsed: Progress = toml::from_str(&text).expect("进度应能解析回 Progress");
        assert_eq!(parsed.segments, p.segments);
        assert_eq!(parsed.segment_index, 1);
        assert_eq!(parsed.input, "第二");
        assert_eq!(parsed.selected, 3);
        assert_eq!(parsed.file, "常用单字.txt");
        assert_eq!(parsed.mode, Mode::Blind);
        assert_eq!(parsed.scheme, "wubi98");
        assert_eq!(parsed.seconds, 12.5);
        assert_eq!((parsed.key_total, parsed.key_corrections), (40, 1));
    }

    #[test]
    fn partial_progress_uses_defaults() {
        let parsed: Progress = toml::from_str("segment_index = 2\n").expect("缺字段也应能解析");
        assert_eq!(parsed.segment_index, 2);
        assert!(parsed.segments.is_empty());
        assert_eq!(parsed.mode, Mode::Follow);
        assert_eq!(parsed.scheme, "wubi86");
    }

    #[test]
    fn legacy_enum_scheme_maps_to_card_key() {
        let parsed: Progress =
            toml::from_str("scheme = \"Wubi98\"\n").expect("旧版枚举值也应能解析");
        assert_eq!(parsed.scheme, "wubi98");
    }
}
