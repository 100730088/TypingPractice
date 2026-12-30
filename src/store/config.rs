//! 配置持久化（TOML）：每段字数、乱序、模式、五笔方案、字号、颜色。
//! 存到 exe 同目录 config.toml，退出时写回。

use std::path::PathBuf;

use eframe::egui::Color32;
use serde::{Deserialize, Serialize};

use crate::dict::WubiScheme;
use crate::model::{ConditionJoin, ConditionMetric, ElseAction, InputMode, Mode};

/// 颜色（序列化为 RGB 三元组，避开 egui::Color32 的 serde 依赖）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub fn color(self) -> Color32 {
        Color32::from_rgb(self.0, self.1, self.2)
    }
}

/// 提示设置里的一套字根码表（对应标题栏“编码/字根”提示的数据来源）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HintCardCfg {
    /// 稳定标识，用于记住“编码选择”选中的是哪张卡片。
    pub key: String,
    /// 列名：显示在“编码选择”二级菜单里。
    pub name: String,
    /// 拆字/编码码表路径（相对程序目录，如 字根编码/wubi86_spelling.txt）。
    pub spelling_path: String,
    /// 字根字体文件路径。
    pub font_path: String,
    /// 字根字体家族名。
    pub font_family: String,
    /// 是否显示（不显示的卡片不出现在“编码选择”菜单里）。
    pub show: bool,
}

impl HintCardCfg {
    /// 显示用名称：方案名为空时退回 key。
    pub fn display_name(&self) -> &str {
        if self.name.trim().is_empty() {
            &self.key
        } else {
            &self.name
        }
    }
}

fn default_hint_cards() -> Vec<HintCardCfg> {
    [
        ("wubi86", "五笔86", "wubi86_spelling.txt"),
        ("wubi98", "五笔98", "98wb_spelling.txt"),
        ("wubi06", "五笔06", "06wb_spelling.txt"),
    ]
    .into_iter()
    .map(|(key, name, file)| HintCardCfg {
        key: key.to_owned(),
        name: name.to_owned(),
        spelling_path: format!("字根编码/{file}"),
        font_path: "字根编码/文楷字根.ttf".to_owned(),
        font_family: "文楷字根".to_owned(),
        show: true,
    })
    .collect()
}

fn default_true() -> bool {
    true
}
fn default_text_color() -> Rgb {
    Rgb(0x00, 0x00, 0x00)
}
fn default_box_bg() -> Rgb {
    Rgb(0xEB, 0xEC, 0xF0)
}
fn default_code_color() -> Rgb {
    // 原提示文字色 = egui 浅色主题 text_color（gray 80）。
    Rgb(0x50, 0x50, 0x50)
}
fn default_roots_color() -> Rgb {
    Rgb(0x20, 0x60, 0xC0)
}
fn default_hint_card() -> String {
    "wubi86".to_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_chars_per_segment")]
    pub chars_per_segment: usize,
    #[serde(default)]
    pub shuffle: bool,
    /// 发文前空格处理方式（索引到 push::SPACE_MODES）。
    #[serde(default)]
    pub space_mode: usize,
    /// 是否记录成绩到 history.jsonl（发文界面“记录成绩”开关）。
    #[serde(default = "default_true")]
    pub record_history: bool,
    #[serde(default = "default_mode")]
    pub mode: Mode,
    /// 输入模式：分栏（示例在上、输入在下）/ 覆盖（直接在示例上输入）。
    #[serde(default)]
    pub input_mode: InputMode,
    #[serde(default = "default_scheme")]
    pub scheme: WubiScheme,
    /// 示例区字号。
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    #[serde(default = "default_roots_font_size")]
    pub roots_font_size: f32,
    #[serde(default = "default_bg_color")]
    pub bg: Rgb,
    /// 示例区正确文字颜色。
    #[serde(default = "default_text_color")]
    pub compare_color: Rgb,
    /// 输入区正确文字颜色。
    #[serde(default = "default_text_color")]
    pub input_color: Rgb,
    /// 示例框背景色。
    #[serde(default = "default_box_bg")]
    pub compare_bg: Rgb,
    /// 输入框背景色。
    #[serde(default = "default_box_bg")]
    pub input_bg: Rgb,
    #[serde(default = "default_wrong_color")]
    pub wrong: Rgb,
    #[serde(default = "default_current_bg_color")]
    pub current_bg: Rgb,
    /// 标题栏提示是否显示当前文字。
    #[serde(default = "default_true")]
    pub show_text: bool,
    /// 标题栏提示的文字颜色。
    #[serde(default = "default_text_color")]
    pub text_color: Rgb,
    /// 标题栏提示是否显示编码。
    #[serde(default = "default_true")]
    pub show_code: bool,
    /// 标题栏提示的编码文字颜色。
    #[serde(default = "default_code_color")]
    pub code_color: Rgb,
    /// 标题栏提示是否显示字根。
    #[serde(default = "default_true")]
    pub show_roots: bool,
    /// 标题栏提示的字根文字颜色。
    #[serde(default = "default_roots_color")]
    pub roots_color: Rgb,
    /// “编码选择”选中的卡片 key（仅影响标题栏提示，不影响发文界面的五笔方案）。
    #[serde(default = "default_hint_card")]
    pub hint_card: String,
    /// 字根字体回退：勾上后字根字体链接上界面字体与扩展区兜底。
    #[serde(default)]
    pub roots_fallback: bool,
    /// 示例区字体（fonts::FONT_CHOICES 中的 key）。
    #[serde(default = "default_font")]
    pub compare_font: String,
    /// 输入区字体。
    #[serde(default = "default_font")]
    pub input_font: String,
    /// 每行字数（示例区与输入区同步，决定框体与主窗口宽度）。
    #[serde(default = "default_chars_per_line")]
    pub chars_per_line: usize,
    /// 示例框可见行数。
    #[serde(default = "default_compare_rows")]
    pub compare_rows: usize,
    /// 输入框可见行数。
    #[serde(default = "default_input_rows")]
    pub input_rows: usize,
    /// 下方记录区可见行数。
    #[serde(default = "default_record_rows")]
    pub record_rows: usize,
    /// 记录栏是否收起（只保留收起条，隐藏成绩表格）。
    #[serde(default)]
    pub record_collapsed: bool,
    /// 窗口是否置顶。
    #[serde(default)]
    pub always_on_top: bool,
    /// 换段方式是否为“条件换段”（开启后每段打完按条件处理）。
    #[serde(default)]
    pub auto_rule_enabled: bool,
    /// 非条件换段时：true 自动换段（打完进下一段）/ false 手动换段（按 F4 换段）。
    #[serde(default = "default_true")]
    pub auto_advance: bool,
    /// 条件一指标与阈值（指标1 >= 阈值1）。
    #[serde(default)]
    pub cond_metric1: ConditionMetric,
    #[serde(default = "default_cond_value1")]
    pub cond_value1: f64,
    /// 两个条件之间的连接方式（或 / 且）。
    #[serde(default)]
    pub cond_join: ConditionJoin,
    /// 条件二指标与阈值（指标2 <= 阈值2）。
    #[serde(default = "default_cond_metric2")]
    pub cond_metric2: ConditionMetric,
    #[serde(default)]
    pub cond_value2: f64,
    /// 未达条件时的处理方式。
    #[serde(default)]
    pub else_action: ElseAction,
    /// 发文窗口“符号”下拉选中的方式（索引到 push::SYMBOL_MODES：转中文/转英文）。
    #[serde(default)]
    pub symbol_mode: usize,
    /// 发文窗口“NFKC”开关：统一换行/Tab/去 BOM 并做 NFKC 兼容字符折叠。
    #[serde(default)]
    pub nfkc: bool,
    /// 发文窗口“换行”下拉选中的方式（索引到 push::NEWLINE_MODES）。
    #[serde(default)]
    pub newline_mode: usize,
    /// 发文窗口“英文”下拉选中的方式（索引到 push::LETTER_MODES）。
    #[serde(default)]
    pub letter_mode: usize,
    /// 发文窗口“数字”下拉选中的方式（索引到 push::DIGIT_MODES）。
    #[serde(default)]
    pub digit_mode: usize,
    /// 配置文件版本，用于旧配置语义迁移；当前为 2。
    #[serde(default)]
    pub config_version: u32,
    /// 旧版“字符”下拉（已拆为英文/数字），仅用于迁移旧配置，不再写出。
    #[serde(default, rename = "char_mode", skip_serializing)]
    pub legacy_char_mode: Option<usize>,
    /// 提示设置的码表卡片列表（放最后，TOML 要求表数组写在标量字段之后）。
    #[serde(default = "default_hint_cards")]
    pub hint_cards: Vec<HintCardCfg>,
}

fn default_cond_value1() -> f64 {
    60.0
}

fn default_cond_metric2() -> ConditionMetric {
    ConditionMetric::Corrections
}

fn default_font() -> String {
    "msyh".to_owned()
}
fn default_font_size() -> f32 {
    28.0
}
fn default_roots_font_size() -> f32 {
    22.0
}
fn default_chars_per_segment() -> usize {
    20
}
fn default_mode() -> Mode {
    Mode::Follow
}
fn default_scheme() -> WubiScheme {
    WubiScheme::Wubi86
}
fn default_bg_color() -> Rgb {
    Rgb(0xf4, 0xf7, 0xfc)
}
fn default_wrong_color() -> Rgb {
    Rgb(0xFF, 0x30, 0x30)
}
fn default_current_bg_color() -> Rgb {
    Rgb(0xFF, 0xC1, 0x25)
}
fn default_chars_per_line() -> usize {
    32
}
fn default_compare_rows() -> usize {
    2
}
fn default_input_rows() -> usize {
    1
}
fn default_record_rows() -> usize {
    1
}

impl Default for Config {
    fn default() -> Self {
        Self {
            chars_per_segment: 20,
            shuffle: false,
            space_mode: 0,
            record_history: true,
            mode: Mode::Follow,
            input_mode: InputMode::Split,
            scheme: WubiScheme::Wubi86,
            font_size: 28.0,
            roots_font_size: 22.0,
            // 对齐原软件：护眼底色 #f4f7fc、错误红 #FF3030、正确黑。
            bg: Rgb(0xf4, 0xf7, 0xfc),
            compare_color: default_text_color(),
            input_color: default_text_color(),
            compare_bg: default_box_bg(),
            input_bg: default_box_bg(),
            wrong: Rgb(0xFF, 0x30, 0x30),
            current_bg: Rgb(0xFF, 0xC1, 0x25),
            show_text: true,
            text_color: default_text_color(),
            show_code: true,
            code_color: default_code_color(),
            show_roots: true,
            roots_color: default_roots_color(),
            hint_cards: default_hint_cards(),
            hint_card: default_hint_card(),
            roots_fallback: false,
            compare_font: default_font(),
            input_font: default_font(),
            chars_per_line: default_chars_per_line(),
            compare_rows: default_compare_rows(),
            input_rows: default_input_rows(),
            record_rows: default_record_rows(),
            record_collapsed: false,
            always_on_top: false,
            auto_rule_enabled: false,
            auto_advance: true,
            cond_metric1: ConditionMetric::Speed,
            cond_value1: default_cond_value1(),
            cond_join: ConditionJoin::And,
            cond_metric2: default_cond_metric2(),
            cond_value2: 0.0,
            else_action: ElseAction::Shuffle,
            symbol_mode: 0,
            nfkc: false,
            newline_mode: 0,
            letter_mode: 0,
            digit_mode: 0,
            config_version: 2,
            legacy_char_mode: None,
        }
    }
}

fn config_path() -> PathBuf {
    crate::dict::loader::base_dir().join("config.toml")
}

impl Config {
    /// 当前实际生效的提示码表卡片：优先选中的且“显示”的，否则退回第一张“显示”的。
    pub fn effective_hint_card(&self) -> Option<&HintCardCfg> {
        self.hint_cards
            .iter()
            .find(|c| c.show && c.key == self.hint_card)
            .or_else(|| self.hint_cards.iter().find(|c| c.show))
    }

    pub fn load() -> Self {
        let path = config_path();
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        match toml::from_str::<Config>(&text) {
            Ok(mut cfg) => {
                cfg.migrate_legacy();
                cfg
            }
            Err(e) => {
                eprintln!("[config] 解析失败，使用默认配置: {}", e);
                Self::default()
            }
        }
    }

    /// 旧配置迁移：
    /// - 最早“标点”下拉（1 = 转英文、2 = 转中文）→ v1 改为 不处理/转全角/转半角/去除，
    ///   需互换 1↔2；v2 改为 不处理/转中文/转英文/去除，编号与 v1 正好一致，无需再换；
    /// - 旧版“字符”下拉拆成英文/数字两个：旧值非零且新项都未设置时，两边同时沿用旧值。
    fn migrate_legacy(&mut self) {
        if self.config_version < 1 {
            self.symbol_mode = match self.symbol_mode {
                1 => 2,
                2 => 1,
                n => n,
            };
            self.config_version = 1;
        }
        if let Some(mode) = self.legacy_char_mode.take() {
            let mode = mode.min(2);
            if self.letter_mode == 0 && self.digit_mode == 0 && mode != 0 {
                self.letter_mode = mode;
                self.digit_mode = mode;
            }
        }
    }

    pub fn save(&self) {
        let path = config_path();
        let text = match toml::to_string_pretty(self) {
            Ok(text) => text,
            Err(e) => {
                eprintln!("[config] 序列化失败: {}", e);
                return;
            }
        };
        // 内容与磁盘上完全一致时不写盘：退出时的保存、点击未改变设置的控件等
        // 都不应刷新文件时间或重排格式。
        if std::fs::read_to_string(&path).is_ok_and(|old| old == text) {
            return;
        }
        if let Err(e) = std::fs::write(&path, text) {
            eprintln!("[config] 写盘失败: {}", e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_toml_roundtrip() {
        let cfg = Config::default();
        let text = toml::to_string_pretty(&cfg).expect("默认配置应能序列化");
        let parsed: Config = toml::from_str(&text).expect("序列化结果应能解析回 Config");
        assert_eq!(parsed.hint_cards, cfg.hint_cards);
        assert_eq!(parsed.chars_per_segment, 20);
        assert_eq!(parsed.bg.0, 0xf4);
        assert_eq!(text.matches("[[hint_cards]]").count(), 3);
    }

    #[test]
    fn input_mode_roundtrip() {
        let mut cfg = Config::default();
        cfg.input_mode = InputMode::Overlay;
        let text = toml::to_string_pretty(&cfg).expect("配置应能序列化");
        let parsed: Config = toml::from_str(&text).expect("序列化结果应能解析回 Config");
        assert_eq!(parsed.input_mode, InputMode::Overlay);
    }

    #[test]
    fn legacy_symbol_mode_swaps_full_and_half_width() {
        let mut cfg: Config = toml::from_str("symbol_mode = 1\n").expect("旧配置应能解析");
        cfg.migrate_legacy();
        assert_eq!(cfg.symbol_mode, 2);
        let mut cfg: Config = toml::from_str("symbol_mode = 2\n").expect("旧配置应能解析");
        cfg.migrate_legacy();
        assert_eq!(cfg.symbol_mode, 1);
        // v1 的 1=转全角、2=转半角 与 v2 的 1=转中文、2=转英文 编号一致，无需迁移。
        let cfg: Config =
            toml::from_str("symbol_mode = 1\nconfig_version = 1\n").expect("v1 配置应能解析");
        assert_eq!(cfg.symbol_mode, 1);
    }

    #[test]
    fn legacy_char_mode_splits_into_letter_and_digit() {
        let mut cfg: Config = toml::from_str("char_mode = 2\n").expect("旧配置应能解析");
        cfg.migrate_legacy();
        assert_eq!(cfg.letter_mode, 2);
        assert_eq!(cfg.digit_mode, 2);
        let saved = toml::to_string_pretty(&cfg).expect("应能序列化");
        assert!(!saved.contains("char_mode"), "旧字段不应再写出");
    }

    #[test]
    fn partial_config_uses_defaults() {
        // 旧版/手改配置缺少字段时，应逐字段回落默认值，而不是整份解析失败。
        let text = "chars_per_segment = 12\nfont_size = 30.0\n";
        let parsed: Config = toml::from_str(text).expect("缺少字段也应能解析");
        assert_eq!(parsed.chars_per_segment, 12);
        assert_eq!(parsed.font_size, 30.0);
        assert_eq!(parsed.mode, Mode::Follow);
        assert_eq!(parsed.input_mode, InputMode::Split);
        assert_eq!(parsed.scheme, WubiScheme::Wubi86);
        assert_eq!(parsed.roots_font_size, 22.0);
        assert_eq!(parsed.bg.0, 0xf4);
        assert!(parsed.record_history);
    }
}
