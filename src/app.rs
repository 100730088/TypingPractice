//! 应用状态机：发文（Push）→ 打字（Typing，打完后自动进入下一段/循环）。
//! 管理字典后台加载、键盘钩子事件、会话推进、配置持久化。

use std::sync::mpsc::{self, Receiver};

use eframe::egui;
use eframe::egui::{Align, Context, CornerRadius, Event, ImeEvent, Layout, Pos2, Sense, Stroke, Ui, UiBuilder, Vec2, ViewportCommand};

use crate::dict::{Dict, WubiScheme};
use crate::input::{Hotkey, KeyStats, KeyboardHook};
use crate::model::{
    ConditionJoin, ConditionMetric, ElseAction, InputMode, Mode, Session, SessionMetrics, TextSource,
};
use crate::model::text::Segments;
use crate::store::history::HistoryRecord;
use crate::store::Config;
use crate::ui::chrome::{TITLE_H, WINDOW_RADIUS};
use crate::ui::{push, settings, typing};

/// 启动时的欢迎跟打文本（仿原软件"快捷键介绍"默认界面）。
const WELCOME_TEXT: &str = "F1置顶 F2发文 F3重打 F4换段 F5乱序 F6成绩查询 F7显隐提示 F10开始/暂停 ESC最小化";
const WELCOME_FILE: &str = "快捷键介绍";

/// 标题栏字/编码/字根统一字号。
const TITLE_HINT_FONT_SIZE: f32 = 13.0;

/// 发文方式：分段练习（按每段字数切分）或练习全文（整篇一段）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartKind {
    Segments,
    Full,
}

/// 发文界面的状态（独立窗口）。
#[derive(Debug)]
pub struct PushState {
    /// 文章目录扫描结果（不含剪切板）。
    pub articles: Vec<TextSource>,
    /// 列表选中项：0 = 剪切板，i>=1 对应 articles[i-1]。
    pub selected: usize,
    /// 右侧编辑框里的当前文本（可编辑，开始练习时以此为准）。
    pub text: String,
    pub chars_per_segment: usize,
    pub shuffle: bool,
    /// NFKC 开关：选中后统一换行/Tab/去 BOM 并做 NFKC 兼容字符折叠。
    pub nfkc: bool,
    /// 发文前空格处理方式（索引到 push::SPACE_MODES）。
    pub space_mode: usize,
    /// 换行处理方式（索引到 push::NEWLINE_MODES）。
    pub newline_mode: usize,
    /// 发文前英文全半角转换方式（索引到 push::LETTER_MODES）。
    pub letter_mode: usize,
    /// 发文前数字全半角转换方式（索引到 push::DIGIT_MODES）。
    pub digit_mode: usize,
    /// 是否在编辑区实时预览上述处理结果（不修改原文）。
    pub preview: bool,
    /// 是否记录成绩到 history.jsonl。
    pub record_history: bool,
    pub mode: Mode,
    /// 发文窗口选中的提示设置方案（HintCardCfg.key）。
    pub scheme: String,
    /// 符号（中英文标点）转换方式（索引到 push::SYMBOL_MODES）。
    pub symbol_mode: usize,
    /// 换段方式为“条件换段”：开启时打完一段按右侧条件处理。
    pub auto_rule_enabled: bool,
    /// 非条件换段时：true 为自动换段（打完进入下一段），false 为手动换段（按 F4 换段）。
    pub auto_advance: bool,
    pub cond_metric1: ConditionMetric,
    pub cond_value1: f64,
    /// 两个条件之间的连接方式（或 / 且）。
    pub cond_join: ConditionJoin,
    pub cond_metric2: ConditionMetric,
    pub cond_value2: f64,
    pub else_action: ElseAction,
    /// 左侧列表搜索框内容（实时过滤）。
    pub list_filter: String,
    /// 右侧内容区搜索框内容（高亮匹配项）。
    pub content_filter: String,
    /// 原文修订号：正文发生任何变化时自增，供预览与匹配缓存失效。
    pub text_rev: u64,
    /// 预览文本修订号：preview_text 重新生成或清空时自增。
    pub preview_rev: u64,
    /// 原文搜索高亮缓存（不保存原文副本）。
    pub match_cache: std::cell::RefCell<push::RawMatchCache>,
    /// 预览搜索高亮缓存（按 preview_rev + 查询词）。
    pub preview_match_cache: std::cell::RefCell<push::PreviewMatchCache>,
    /// 预览区虚拟行缓存（按 preview_rev + 宽度 + 字体）。
    pub preview_rows: std::cell::RefCell<push::PreviewRowCache>,
    /// 原文编辑框 TextEdit 的 Galley 缓存（按 text_rev + 宽度 + 布局参数）。
    pub editor_galley_cache: std::cell::RefCell<typing::GalleyCache>,
    /// 预览结果缓存：(原文修订号, 格式选项)，未变化时复用 preview_text。
    preview_key: Option<(u64, crate::ui::push::FormatOptions)>,
    /// 预览转换后的文本。
    pub preview_text: String,
    /// 列表文本宽度缓存：(文章数量, 过滤词, 全部文件名最长宽度, 过滤后最长宽度)。
    /// 每帧重排全部文件名开销大，只在文章列表或过滤词变化时重算。
    list_width_cache: std::cell::RefCell<(usize, String, f32, f32)>,
    /// 原文非空白字数缓存：(原文修订号, 字数)。
    stats_count_cache: std::cell::Cell<(u64, usize)>,
    /// 点击“分段练习/练习全文”后置位，由 app 消费生成会话。
    pub start_requested: Option<StartKind>,
}

impl PushState {
    fn new(articles: Vec<TextSource>, cfg: &Config) -> Self {
        let mut state = Self {
            articles,
            selected: 0,
            text: String::new(),
            chars_per_segment: cfg.chars_per_segment,
            shuffle: cfg.shuffle,
            nfkc: cfg.nfkc,
            space_mode: cfg.space_mode,
            newline_mode: cfg.newline_mode,
            letter_mode: cfg.letter_mode,
            digit_mode: cfg.digit_mode,
            preview: true,
            record_history: cfg.record_history,
            mode: cfg.mode,
            scheme: cfg
                .effective_hint_card()
                .map(|c| c.key.clone())
                .unwrap_or_default(),
            symbol_mode: cfg.symbol_mode,
            auto_rule_enabled: cfg.auto_rule_enabled,
            auto_advance: cfg.auto_advance,
            cond_metric1: cfg.cond_metric1,
            cond_value1: cfg.cond_value1,
            cond_join: cfg.cond_join,
            cond_metric2: cfg.cond_metric2,
            cond_value2: cfg.cond_value2,
            else_action: cfg.else_action,
            list_filter: String::new(),
            content_filter: String::new(),
            text_rev: 1,
            preview_rev: 1,
            match_cache: std::cell::RefCell::new(push::RawMatchCache::default()),
            preview_match_cache: std::cell::RefCell::new(push::PreviewMatchCache::default()),
            preview_rows: std::cell::RefCell::new(push::PreviewRowCache::default()),
            editor_galley_cache: std::cell::RefCell::new(typing::GalleyCache::default()),
            preview_key: None,
            preview_text: String::new(),
            list_width_cache: std::cell::RefCell::new((usize::MAX, String::new(), 0.0, 0.0)),
            stats_count_cache: std::cell::Cell::new((u64::MAX, 0)),
            start_requested: None,
        };
        state.load_clipboard();
        state
    }

    /// 载入剪切板文本并选中剪切板项。
    pub fn load_clipboard(&mut self) {
        self.selected = 0;
        self.text = crate::model::text::read_clipboard_text().unwrap_or_default();
        self.text_rev = self.text_rev.wrapping_add(1);
    }

    /// 原文或格式选项变化时才重新生成预览文本。
    pub fn refresh_preview(&mut self) {
        let opts = crate::ui::push::FormatOptions::from_push(self);
        let stale = match &self.preview_key {
            Some((rev, cached_opts)) => *rev != self.text_rev || *cached_opts != opts,
            None => true,
        };
        if stale {
            self.preview_text = crate::ui::push::transform_text(&self.text, &opts);
            self.preview_key = Some((self.text_rev, opts));
            self.preview_rev = self.preview_rev.wrapping_add(1).max(1);
        }
    }

    /// 开始练习后释放预览相关的派生内存（原文保留，便于再次打开发文修改）。
    pub fn clear_preview_caches(&mut self) {
        self.preview_key = None;
        self.preview_text = String::new();
        self.preview_text.shrink_to_fit();
        self.preview_rev = self.preview_rev.wrapping_add(1).max(1);
        *self.preview_match_cache.borrow_mut() = push::PreviewMatchCache::default();
        *self.preview_rows.borrow_mut() = push::PreviewRowCache::default();
        *self.match_cache.borrow_mut() = push::RawMatchCache::default();
        *self.editor_galley_cache.borrow_mut() = typing::GalleyCache::default();
    }

    /// 预览文本恰好对应当前原文与格式选项时取走复用，避免开始练习时再转换一遍。
    pub fn take_fresh_preview(&mut self, opts: crate::ui::push::FormatOptions) -> Option<String> {
        if self.preview_key != Some((self.text_rev, opts)) {
            return None;
        }
        self.preview_key = None;
        self.preview_rev = self.preview_rev.wrapping_add(1).max(1);
        Some(std::mem::take(&mut self.preview_text))
    }

    /// 原文非空白字数（按原文修订号缓存，避免每帧扫描全文）。
    pub fn non_whitespace_count(&self) -> usize {
        let cached = self.stats_count_cache.get();
        if cached.0 == self.text_rev {
            return cached.1;
        }
        let count = self.text.chars().filter(|c| !c.is_whitespace()).count();
        self.stats_count_cache.set((self.text_rev, count));
        count
    }

    /// 载入指定列表项（0=剪切板，i>=1 为 articles[i-1]）。
    pub fn select_item(&mut self, index: usize) {
        if index == 0 {
            self.load_clipboard();
        } else if let Some(t) = self.articles.get_mut(index - 1) {
            self.selected = index;
            // 正文选中时才读盘，并直接交给编辑区（不再另外保留一份副本）。
            self.text = t.take_content().unwrap_or_default();
            self.text_rev = self.text_rev.wrapping_add(1);
        }
    }

    /// 当前选中项名称（用于打字页状态栏“标题”）。
    pub fn current_name(&self) -> String {
        if self.selected == 0 {
            "剪切板".to_owned()
        } else {
            self.articles
                .get(self.selected - 1)
                .map(|t| t.name.clone())
                .unwrap_or_else(|| "快捷键介绍".to_owned())
        }
    }

    /// 当前选中项文件名（用于成绩记录）。
    pub fn current_file_name(&self) -> String {
        if self.selected == 0 {
            "剪切板".to_owned()
        } else {
            self.articles
                .get(self.selected - 1)
                .map(|t| t.file_name.clone())
                .unwrap_or_else(|| "快捷键介绍".to_owned())
        }
    }

    /// 重新扫描文章目录；剪切板重新读取，同名文章保留当前选中与编辑内容。
    pub fn reload_texts(&mut self) {
        let fresh = crate::model::text::load_texts();
        // 每次打开发文窗口恢复默认“预览”状态。
        self.preview = true;
        // 文章列表可能被重命名/替换，清空宽度缓存。
        *self.list_width_cache.borrow_mut() = (usize::MAX, String::new(), 0.0, 0.0);
        let prev_name = if self.selected > 0 {
            self.articles.get(self.selected - 1).map(|t| t.name.clone())
        } else {
            None
        };
        self.articles = fresh;
        if self.selected == 0 {
            self.load_clipboard();
            return;
        }
        if let Some(name) = prev_name {
            if let Some(i) = self.articles.iter().position(|t| t.name == name) {
                self.selected = i + 1;
                return;
            }
        }
        self.load_clipboard();
    }

    /// 列表文本宽度：返回（全部文件名最长宽度, 当前过滤词下最长宽度）。
    /// 按（文章数量, 过滤词）缓存，避免每帧把全部文件名重新排版一遍。
    pub fn list_widths(&self, ui: &egui::Ui, font: &egui::FontId, filter: &str) -> (f32, f32) {
        let mut cache = self.list_width_cache.borrow_mut();
        if cache.0 != self.articles.len() || cache.1 != filter {
            let needle = filter.trim().to_lowercase();
            let mut all = 0.0_f32;
            let mut filtered = 0.0_f32;
            for name in std::iter::once("剪切板")
                .chain(self.articles.iter().map(|t| t.name.as_str()))
            {
                let w = crate::ui::chrome::text_width(ui, name, font);
                all = all.max(w);
                if needle.is_empty() || name.to_lowercase().contains(&needle) {
                    filtered = filtered.max(w);
                }
            }
            *cache = (self.articles.len(), filter.to_owned(), all, filtered);
        }
        (cache.2, cache.3)
    }
}

/// 成绩记录（每完成一段追加一条，供底部记录表和成绩查询窗口展示）。
#[derive(Debug, Clone)]
pub struct ScoreRecord {
    pub metrics: SessionMetrics,
    /// 该段完成时间（“YYYY-MM-DD HH:MM:SS”）。
    pub time: String,
    /// 段号（1-based）。
    pub segment: usize,
}

/// 主应用。
pub struct TypingApp {
    pub cfg: Config,
    pub dict: Option<Dict>,
    dict_rx: Option<Receiver<Dict>>,
    /// 当前字典对应的码表 key（三套码表只加载正在用的那一套；空串表示没有可用方案）。
    dict_key: String,
    /// 正在后台加载的码表 key（避免每帧重复起线程）。
    dict_loading: Option<String>,

    pub hook: KeyboardHook,
    pub keys: KeyStats,

    pub push: PushState,
    pub session: Option<Session>,
    /// 最近一段完成时的速度（字/分）。下一段尚未开始输入时状态栏胶囊沿用它，避免归 0。
    pub last_speed: f32,
    /// 最近一段完成时的完整指标。下一段尚未开始输入时状态栏胶囊的悬停明细沿用它。
    pub last_metrics: Option<SessionMetrics>,
    /// 当前段的五笔理论码长均值。换段 / 码表加载完成时算一次，
    /// 避免每帧把整段文字重新查一遍码表。
    pub theory_code_length: f64,
    /// 当前发文的所有段（共享同一份底层文本）。
    pub segments: Segments,
    /// 当前段索引（0-based）。
    pub segment_index: usize,
    /// 当前练习的文章文件名（用于成绩记录）。
    pub current_file: String,
    /// 上次退出时保存的练习进度（启动时状态栏显示“继续上次进度”胶囊）。
    pub resume: Option<crate::store::progress::Progress>,
    /// 下一次绘制输入框前把光标移到末尾（继续上次进度后，避免键入插到开头）。
    pub input_caret_to_end: bool,
    /// 打字界面的输入缓冲（绑定 TextEdit，IME 上屏后的文本）。
    pub typing_input: String,
    /// 本轮各段成绩。
    pub records: Vec<ScoreRecord>,
    /// 记录栏是否收起（只保留收起条，隐藏成绩表格）。
    pub record_collapsed: bool,
    /// 首次进入打字界面请求焦点。
    pub focus_request: bool,
    /// 输入栏当前是否聚焦（决定键盘钩子是否注册）。
    pub input_focused: bool,
    /// IME 是否处于组合中（Preedit 阶段，此时 typing_input 含临时占位符）。
    pub ime_composing: bool,
    /// 本帧处理 IME 事件前的组合态（识别“组合中被原样提交/直接上屏”的编码泄漏）。
    pub ime_composing_before: bool,
    /// IME 组合被打断的时刻（egui 时间，秒）。打断后短时间内的纯字母上屏视为编码泄漏。
    pub ime_interrupted_at: Option<f64>,
    /// 对照区 ScrollArea 当前滚动偏移（像素）。
    pub compare_scroll_y: f32,
    /// 对照区一次性滚动目标（重置 / 键盘翻页 / 自动跟随）。
    pub compare_scroll_target: Option<f32>,
    /// 对照区待应用的键盘翻页行数增量（正数向下）。
    pub compare_key_rows: i32,
    /// 输入发生变化后，下一帧自动把当前字所在行滚回可见区。
    pub compare_follow_pending: bool,
    /// 对照区 / 覆盖区虚拟行布局缓存（只保存每行字符区间，不保留整个 Galley）。
    pub row_cache: std::cell::RefCell<typing::RowLayoutCache>,
    /// 输入区 TextEdit 的 Galley 缓存（按 input_rev + 宽度 + 布局参数）。
    pub input_galley_cache: std::cell::RefCell<typing::GalleyCache>,
    /// 输入区 ScrollArea 当前滚动偏移（像素）。
    pub input_scroll_y: f32,
    /// 输入区一次性滚动目标（重置 / 行对齐）。
    pub input_scroll_target: Option<f32>,
    /// 输入区上一次的光标位置（主光标索引、副光标索引、是否优先下一行）。
    pub input_cursor: Option<(usize, usize, bool)>,
    /// 覆盖模式下的高亮位置：Some(i) 表示高亮第 i 个已输入字（左右键移动，用于删除错字）。
    pub overlay_sel: Option<usize>,
    /// 是否显示“发文/分段练习”独立窗口。
    pub show_push: bool,
    /// 是否显示“界面设置”窗口。
    pub show_settings: bool,
    /// 界面设置窗口是否已完成首帧绘制并显示（用于按内容算出尺寸后再显示）。
    pub settings_window_shown: bool,
    /// 界面设置里正在编辑哪种颜色（None 表示颜色选择窗口未打开）。
    pub color_picker: Option<settings::ColorTarget>,
    /// 颜色选择窗口是否已完成首帧绘制并显示。
    pub color_picker_shown: bool,
    /// 是否显示“提示设置”窗口。
    pub show_hint_settings: bool,
    /// 主窗口所在屏幕的尺寸（供子窗口首次打开时居中）。
    pub monitor_size: Option<egui::Vec2>,
    /// 上一次生效的字根卡片配置（用于检测路径/字体改动后重载字典和字体）。
    pub hint_applied: Vec<crate::store::HintCardCfg>,
    pub hint_applied_fallback: bool,
    /// 已注册到 egui 的示例区 / 输入区字体 key（未用到的字体不读入内存）。
    pub fonts_applied: (String, String),
    /// 是否已加载扩展区兜底字体（只有文本含 U+FFFF 以上汉字时才需要）。
    pub ext_font_applied: bool,
    /// 已应用的字根字体需求签名：(显示字根, 生效卡片 key, 字体路径, 字体家族, 回退开关)。
    pub roots_applied: (bool, String, String, String, bool),
    /// 界面设置变更后，下一帧按配置调整主窗口尺寸。
    pub resize_pending: bool,
    /// 启动后继续纠正窗口尺寸的剩余帧数（首帧会被上次保存的窗口尺寸覆盖）。
    pub startup_resize: u32,
    /// 窗口是否置顶。
    pub always_on_top: bool,
    /// 主窗口已下发的置顶状态（None 表示需要重新同步）。
    root_top_synced: Option<bool>,
    /// 本段已完成但按“不处理”停在本段时，避免重复触发完成动作。
    pub finish_handled: bool,
    /// 发文窗口是否已完成首帧绘制并显示（用于无闪烁打开）。
    pub push_window_shown: bool,
    /// 提示设置窗口是否已完成首帧绘制并显示（用于无闪烁打开）。
    pub hint_window_shown: bool,
    /// 是否显示“成绩查询”窗口。
    pub show_history: bool,
    /// 成绩查询窗口是否已完成首帧绘制并显示（用于无闪烁打开）。
    pub history_window_shown: bool,
    /// 成绩查询窗口当前显示的记录（全部历史或本轮成绩）。
    pub history_records: Vec<HistoryRecord>,
    /// 成绩查询的数据范围（全部历史记录 / 当前记录）。
    pub history_scope: crate::ui::history::HistoryScope,
    /// 成绩查询表格的排序列（对应 ui::history::COLUMNS 下标）。
    pub history_sort_col: usize,
    /// 成绩查询表格是否升序。
    pub history_sort_asc: bool,
    /// 成绩查询各列允许的值（None 表示不过滤），下标对应 ui::history::COLUMNS。
    pub history_filters: Vec<Option<Vec<String>>>,
    /// 成绩查询图表的日期范围（今天 / 最近三天 / 最近一个月 / 最近一年 / 全部）。
    pub history_date_preset: crate::ui::history::DatePreset,
    /// 成绩查询表格当前页（0 起，每页 table::PAGE_SIZE 行）。
    pub history_page: usize,
    /// 成绩查询正文视图：表格 / 图表。
    pub history_view: crate::ui::history::HistoryView,
    /// 成绩查询图表 Y 轴指标组合。
    pub history_y_metric: crate::ui::history::YMetric,
    /// 成绩查询图表的采样精度：次 / 小时 / 天 / 周 / 月。
    pub history_granularity: crate::ui::history::SampleGranularity,
    /// 是否跳过没有记录的采样区间，让折线跨越空白日直接相连。
    pub history_skip_empty_buckets: bool,
    /// 成绩查询图表同一采样区间内多条记录的汇总方式：平均 / 最快 / 最慢。
    pub history_chart_agg: crate::ui::history::ChartAgg,
    /// 图表点击数据点后要在表格中高亮的行（time|file|segment）。
    pub history_highlight: Option<String>,
    /// 图表「重置视图」请求：下一帧恢复自适应坐标。
    pub history_reset_zoom: bool,
    /// 成绩查询窗口尺寸是否已按内容计算并设置。
    pub history_size_set: bool,
    /// 清理记录后下一帧按剩余记录数重设成绩查询窗口尺寸。
    pub history_resize_pending: bool,
    /// 是否显示“清理记录”窗口。
    pub show_cleanup: bool,
    /// 清理记录窗口是否已完成首帧绘制并显示（用于无闪烁打开）。
    pub cleanup_window_shown: bool,
    /// 清理记录的截止日期：删除早于该日期的记录（空 = 未选择，格式 YYYY-MM-DD）。
    pub cleanup_before: String,
    /// 清理窗口打开时载入的全部历史记录，用于统计将清理的条数。
    pub cleanup_records: Vec<HistoryRecord>,
    /// 首帧拿到实际外框尺寸后，把主窗口居中一次。
    center_pending: bool,
    /// 等待主窗口尺寸就绪的帧数（防止尺寸始终不匹配时窗口一直隐藏）。
    center_wait_frames: u8,
}

impl TypingApp {
    pub fn new(cc: &eframe::CreationContext<'_>, resume_last: bool) -> Self {
        let mut cfg = Config::load();
        // 旧版只认三套内置方案，提示卡片选中项按 scheme 迁移；自定义卡片沿用 hint_card。
        if WubiScheme::from_key(&cfg.hint_card).is_some() {
            cfg.hint_card = cfg.scheme.key().to_owned();
        } else if !cfg.hint_cards.iter().any(|c| c.key == cfg.hint_card) {
            cfg.hint_card = cfg.scheme.key().to_owned();
        }
        // 浅色主题（仿原软件护眼风格）。
        let mut visuals = eframe::egui::Visuals::light();
        // 下拉菜单 / 弹出菜单（含标题栏右键菜单）背景色。
        visuals.window_fill = egui::Color32::from_rgb(0xF0, 0xF1, 0xF5);
        // 单选框未选中状态的底色统一为 #F4F4F4。
        visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(0xF4, 0xF4, 0xF4);
        cc.egui_ctx.set_visuals(visuals);
        // 全局滚动条统一使用 Thin 预设；悬停提示延迟 0.2s。
        cc.egui_ctx.all_styles_mut(|style| {
            style.spacing.scroll = typing::thin_scroll_style();
            style.interaction.tooltip_delay = 0.2;
        });

        let texts = crate::model::text::load_texts();

        // 字典后台加载，窗口先显示（只加载当前方案的那一套码表）。
        let (tx, rx) = mpsc::channel();
        let cards = cfg.hint_cards.clone();
        let dict_key = cfg
            .effective_hint_card()
            .map(|c| c.key.clone())
            .unwrap_or_default();
        let load_key = dict_key.clone();
        std::thread::spawn(move || {
            let dict = Dict::load(&cards, &load_key);
            let _ = tx.send(dict);
        });

        let push = PushState::new(texts, &cfg);

        // 启动即进入跟打界面：内置一段"快捷键介绍"欢迎文本（仿原软件默认界面）。
        let welcome = WELCOME_TEXT;
        let segments = Segments::single(welcome.to_owned());
        // 自由模式没有示例文本，启动时目标留空。
        let start_target = if cfg.mode == Mode::Free {
            ""
        } else {
            welcome
        };
        let session = Session::new(start_target, cfg.mode, 1, 1);
        let always_on_top = cfg.always_on_top;
        let record_collapsed = cfg.record_collapsed;
        let hint_applied = cfg.hint_cards.clone();
        let hint_applied_fallback = cfg.roots_fallback;

        let mut app = Self {
            cfg,
            dict: None,
            dict_rx: Some(rx),
            dict_key: String::new(),
            dict_loading: Some(dict_key),
            hook: KeyboardHook::new(),
            keys: KeyStats::default(),
            push,
            session: Some(session),
            last_speed: 0.0,
            last_metrics: None,
            theory_code_length: 0.0,
            segments,
            segment_index: 0,
            current_file: WELCOME_FILE.to_owned(),
            resume: crate::store::progress::Progress::load(),
            input_caret_to_end: false,
            typing_input: String::new(),
            records: Vec::new(),
            record_collapsed,
            focus_request: true,
            input_focused: false,
            ime_composing: false,
            ime_composing_before: false,
            ime_interrupted_at: None,
            compare_scroll_y: 0.0,
            compare_scroll_target: Some(0.0),
            compare_key_rows: 0,
            compare_follow_pending: false,
            row_cache: std::cell::RefCell::new(typing::RowLayoutCache::default()),
            input_galley_cache: std::cell::RefCell::new(typing::GalleyCache::default()),
            input_scroll_y: 0.0,
            input_scroll_target: Some(0.0),
            input_cursor: None,
            overlay_sel: None,
            show_push: false,
            show_settings: false,
            settings_window_shown: false,
            color_picker: None,
            color_picker_shown: false,
            show_hint_settings: false,
            hint_applied,
            hint_applied_fallback,
            fonts_applied: (String::new(), String::new()),
            ext_font_applied: false,
            roots_applied: (false, String::new(), String::new(), String::new(), false),
            resize_pending: true,
            startup_resize: 12,
            always_on_top,
            root_top_synced: None,
            finish_handled: false,
            push_window_shown: false,
            hint_window_shown: false,
            monitor_size: None,
            show_history: false,
            history_window_shown: false,
            history_records: Vec::new(),
            history_scope: crate::ui::history::HistoryScope::All,
            history_sort_col: crate::ui::history::DEFAULT_SORT_COL,
            history_sort_asc: false,
            history_filters: Vec::new(),
            history_date_preset: crate::ui::history::DatePreset::LastYear,
            history_page: 0,
            history_view: crate::ui::history::HistoryView::Chart,
            history_y_metric: crate::ui::history::YMetric::Speed,
            history_granularity: crate::ui::history::SampleGranularity::Day,
            history_skip_empty_buckets: true,
            history_chart_agg: crate::ui::history::ChartAgg::Avg,
            history_highlight: None,
            history_reset_zoom: false,
            history_size_set: false,
            history_resize_pending: false,
            show_cleanup: false,
            cleanup_window_shown: false,
            cleanup_before: String::new(),
            cleanup_records: Vec::new(),
            center_pending: true,
            center_wait_frames: 0,
        };
        // 启动参数 “last”：自动继续上次进度（等同点击状态栏的“继续上次进度”胶囊）。
        if resume_last {
            app.resume_progress();
        }
        // 按实际用到的字体注册（标题栏 / 菜单等界面文字依赖微软雅黑）。
        app.reinstall_fonts(&cc.egui_ctx);
        app
    }

    /// 文本里是否有 U+FFFF 以上的扩展区汉字（决定要不要加载 20MB 左右的扩展区兜底字体）。
    fn needs_ext_font(&self) -> bool {
        let has_ext = |s: &str| s.chars().any(|c| (c as u32) > 0xFFFF);
        has_ext(&self.push.text)
            || has_ext(&self.typing_input)
            || self.segments.contains_ext_char()
            || self
                .push
                .articles
                .iter()
                .filter_map(|t| t.loaded_content())
                .any(has_ext)
            || self
                .session
                .as_ref()
                .is_some_and(|s| s.target.iter().any(|c| (*c as u32) > 0xFFFF))
    }

    fn roots_signature(&self) -> (bool, String, String, String, bool) {
        let (key, path, family) = match self.cfg.effective_hint_card() {
            Some(c) => (c.key.clone(), c.font_path.clone(), c.font_family.clone()),
            None => (String::new(), String::new(), String::new()),
        };
        (
            self.cfg.show_roots,
            key,
            path,
            family,
            self.cfg.roots_fallback,
        )
    }

    /// 按当前配置与文本重新注册字体（字体选择变化 / 需要扩展区兜底时调用）。
    pub fn reinstall_fonts(&mut self, ctx: &Context) {
        let need_ext = self.needs_ext_font();
        crate::dict::fonts::install(ctx, &self.cfg, need_ext);
        self.fonts_applied = (self.cfg.compare_font.clone(), self.cfg.input_font.clone());
        self.ext_font_applied = need_ext;
        self.roots_applied = self.roots_signature();
    }

    /// 字体选择、用字或字根字体需求变化后才重装字体，避免每次设置变动都重读十几 MB 字库。
    pub fn sync_fonts(&mut self, ctx: &Context) {
        let changed = self.cfg.compare_font != self.fonts_applied.0
            || self.cfg.input_font != self.fonts_applied.1
            || self.needs_ext_font() != self.ext_font_applied
            || self.roots_signature() != self.roots_applied;
        if changed {
            self.reinstall_fonts(ctx);
            ctx.request_repaint();
        }
    }

    /// 自绘标题栏：左侧菜单按钮（下拉）/ 中间字根提示 / 右侧窗口按钮。
    /// 返回标题栏实际高度，内容区据此排布。
    fn draw_title_bar(&mut self, ui: &mut Ui, full: egui::Rect) -> f32 {
        let geo = crate::ui::chrome::title_bar_geometry(full, 3);
        let bar = geo.bar;
        let cy = geo.cy;
        let painter = ui.painter().clone();
        let bg = typing::BOX_BG;
        // 拖拽区先注册，控件压在上面才拿得到点击。
        // 按住拖动移动窗口；右键弹出“显示/隐藏提示”菜单。
        let drag = crate::ui::chrome::title_bar_frame(ui, bar, bg, egui::Id::unique("title_drag"));
        let hint_options: Vec<(String, String)> = self
            .cfg
            .hint_cards
            .iter()
            .filter(|c| c.show)
            .map(|c| (c.key.clone(), c.name.clone()))
            .collect();
        egui::Popup::context_menu(&drag).show(|ui| {
            crate::ui::chrome::apply_flat_menu_palette(ui);
            self.hint_menu_with(ui, hint_options);
        });

        // —— 左：菜单按钮（三横线）+ 下拉菜单 ——
        let menu_rect = egui::Rect::from_center_size(
            Pos2::new(bar.left() + 20.0, cy),
            Vec2::new(30.0, TITLE_H - 4.0),
        );
        let menu_resp = ui.interact(menu_rect, egui::Id::unique("title_menu"), Sense::click());
        if menu_resp.hovered() {
            painter.rect_filled(
                menu_rect,
                CornerRadius::same(4),
                crate::ui::chrome::BUTTON_HOVER,
            );
        }
        let mc = menu_rect.center();
        for dy in [-4.0, 0.0, 4.0] {
            painter.line_segment(
                [Pos2::new(mc.x - 6.0, mc.y + dy), Pos2::new(mc.x + 6.0, mc.y + dy)],
                Stroke::new(1.6, egui::Color32::from_gray(60)),
            );
        }
        menu_resp.clone().on_hover_text("菜单");

        egui::Popup::menu(&menu_resp).show(|ui| {
            crate::ui::chrome::apply_flat_menu_palette(ui);
            self.main_menu(ui);
        });

        // —— 右：置顶 / 最小化 / 关闭按钮 ——
        let pin_rect = geo.extra.expect("主窗口标题栏有三个按钮");
        let pin_color = if self.always_on_top {
            egui::Color32::from_rgb(0x20, 0x60, 0xC0)
        } else {
            egui::Color32::from_gray(60)
        };
        let pin_resp = crate::ui::chrome::title_button(
            ui,
            pin_rect,
            egui::Id::unique("title_pin"),
            crate::ui::chrome::TitleIcon::Pin,
            pin_color,
            false,
        )
        .on_hover_text(if self.always_on_top {
            "取消置顶 (F1)"
        } else {
            "窗口置顶 (F1)"
        });
        if pin_resp.clicked() {
            self.toggle_always_on_top(ui.ctx());
        }

        let min_resp = crate::ui::chrome::title_button(
            ui,
            geo.min,
            egui::Id::unique("title_min"),
            crate::ui::chrome::TitleIcon::Minimize,
            egui::Color32::from_gray(60),
            false,
        )
        .on_hover_text("最小化 (ESC)");
        if min_resp.clicked() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
        }

        let close_resp = crate::ui::chrome::title_button(
            ui,
            geo.close,
            egui::Id::unique("title_close"),
            crate::ui::chrome::TitleIcon::Close,
            egui::Color32::from_gray(60),
            false,
        );
        if close_resp.clicked() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }

        // —— 中：字根提示（当前字编码 / 字根图）——
        let hint_left = menu_rect.right() + 10.0;
        let hint_right = pin_rect.left() - 10.0;
        if hint_right > hint_left {
            let hint_rect = egui::Rect::from_min_max(
                Pos2::new(hint_left, bar.min.y + 2.0),
                Pos2::new(hint_right, bar.max.y - 2.0),
            );
            let mut hint_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(hint_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            hint_ui.set_clip_rect(hint_rect);
            self.draw_title_hint(&mut hint_ui);
        }

        TITLE_H
    }

    /// 标题栏左上角菜单：发文 / 重打 / 换段 / 成绩查询 / 模式 / 设置 / 退出。
    /// 标题栏菜单按钮与主窗口示例区右键菜单共用。
    pub fn main_menu(&mut self, ui: &mut Ui) {
        // 主窗口按内容自适应尺寸，可能比菜单还矮；超出窗口的部分会被系统窗口裁掉，
        // 因此按视口可用高度限高，窗口矮时菜单内部滚动。
        crate::ui::chrome::apply_flat_menu_palette(ui);
        crate::ui::typing::apply_menu_scrollbar_colors(ui);
        egui::ScrollArea::vertical()
            .max_height(crate::ui::chrome::popup_max_height(ui))
            .show(ui, |ui| self.main_menu_items(ui));
    }

    /// 主菜单的条目（外层套了限高滚动区）。
    fn main_menu_items(&mut self, ui: &mut Ui) {
        ui.set_min_width(140.0);
        if ui.button("发文… (F2)").clicked() {
            self.push.reload_texts();
            self.show_push = true;
            ui.close();
        }
        if ui.button("重打本段 (F3)").clicked() {
            self.retry_segment();
            ui.close();
        }
        if ui.button("换段 (F4)").clicked() {
            self.next_segment();
            ui.close();
        }
        if ui.button("成绩查询 (F6)").clicked() {
            self.open_history();
            ui.close();
        }
        ui.separator();
        let cur_mode = self.push.mode.label();
        ui.menu_button(format!("模式：{cur_mode}"), |ui| {
            crate::ui::chrome::apply_flat_menu_palette(ui);
            for mode in Mode::ALL {
                let selected = self.push.mode == mode;
                let btn = egui::Button::new(mode.label()).selected(selected);
                if ui.add(btn).clicked() {
                    self.push.mode = mode;
                    self.cfg.mode = mode;
                    if let Some(s) = self.session.as_mut() {
                        s.mode = mode;
                    }
                    // 自由模式没有对照文本，切换时重开一段，避免沿用上一段的输入与统计。
                    if mode == Mode::Free {
                        self.begin_segment();
                    }
                    self.write_progress();
                    // 模式切换会影响示例框显隐，窗口高度随之调整。
                    self.resize_pending = true;
                    ui.close();
                }
            }
        });
        ui.separator();
        let cur_input_mode = self.cfg.input_mode.label();
        ui.menu_button(format!("输入模式：{cur_input_mode}"), |ui| {
            crate::ui::chrome::apply_flat_menu_palette(ui);
            for mode in InputMode::ALL {
                let selected = self.cfg.input_mode == mode;
                let btn = egui::Button::new(mode.label()).selected(selected);
                if ui.add(btn).clicked() {
                    self.cfg.input_mode = mode;
                    self.cfg.save();
                    // 切换后直接聚焦输入位置（覆盖模式下即示例框），可以立即继续打字。
                    self.focus_request = true;
                    // 分栏 / 覆盖的框体数量不同，窗口高度随之调整。
                    self.resize_pending = true;
                    ui.close();
                }
            }
        });
        ui.menu_button("设置", |ui| {
            crate::ui::chrome::apply_flat_menu_palette(ui);
            if ui.button("界面设置").clicked() {
                self.show_settings = true;
                ui.close();
            }
            if ui.button("提示设置").clicked() {
                self.show_hint_settings = true;
                ui.close();
            }
        });
        ui.separator();
        if ui.button("退出").clicked() {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            ui.close();
        }
    }

    /// 子窗口首次打开时按屏幕居中（与主窗口启动时的居中逻辑一致）。
    pub fn center_sub_window(&self, ctx: &egui::Context, size: egui::Vec2) {
        if let Some(m) = ctx.input(|i| i.viewport().monitor_size).or(self.monitor_size) {
            if m.x > 1.0 && m.y > 1.0 {
                let pos = egui::Pos2::new(
                    ((m.x - size.x) * 0.5).max(0.0),
                    ((m.y - size.y) * 0.5).max(0.0),
                );
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
            }
        }
    }

    /// 标题栏右键菜单：文字 / 编码 / 字根开关 + 编码方案切换。
    fn hint_menu_with(&mut self, ui: &mut Ui, hint_options: Vec<(String, String)>) {
        // 同主菜单：窗口矮时限高滚动，避免菜单被窗口边缘裁掉。
        crate::ui::chrome::apply_flat_menu_palette(ui);
        crate::ui::typing::apply_menu_scrollbar_colors(ui);
        egui::ScrollArea::vertical()
            .max_height(crate::ui::chrome::popup_max_height(ui))
            .show(ui, |ui| self.hint_menu_items(ui, hint_options));
    }

    fn hint_menu_items(&mut self, ui: &mut Ui, hint_options: Vec<(String, String)>) {
        ui.set_min_width(140.0);
        let cur_hint_key = self.cfg.effective_hint_card().map(|c| c.key.clone());
        let cur_hint_name = self
            .cfg
            .effective_hint_card()
            .map(|c| c.name.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "无".to_owned());

        // 顶部：输入模式（覆盖 / 分栏）胶囊分段选择。
        let mut new_input_mode = None;
        ui.horizontal(|ui| {
            ui.label("输入模式");
            let active = if self.cfg.input_mode == InputMode::Overlay { 0 } else { 1 };
            let labels = [InputMode::Overlay.label(), InputMode::Split.label()];
            if let Some(i) = menu_segment(ui, labels, active) {
                new_input_mode = Some(InputMode::ALL[i]);
            }
        });
        if let Some(mode) = new_input_mode {
            if mode != self.cfg.input_mode {
                self.cfg.input_mode = mode;
                self.cfg.save();
                // 切换后直接聚焦输入位置（覆盖模式下即示例框），可以立即继续打字。
                self.focus_request = true;
                // 分栏 / 覆盖的框体数量不同，窗口高度随之调整。
                self.resize_pending = true;
                ui.ctx().request_repaint();
            }
        }
        ui.separator();

        let cfg = &mut self.cfg;
        let push_scheme = &mut self.push.scheme;
        // 文字 / 编码 / 字根三个开关排成一行。
        let mut toggled = false;
        ui.horizontal(|ui| {
            toggled |= menu_check(ui, &mut cfg.show_text, "文字");
            toggled |= menu_check(ui, &mut cfg.show_code, "编码");
            toggled |= menu_check(ui, &mut cfg.show_roots, "字根");
        });
        if toggled {
            ui.ctx().request_repaint();
        }
        ui.separator();
        let mut scheme_changed = false;
        ui.menu_button(format!("编码：{cur_hint_name}"), |ui| {
            crate::ui::chrome::apply_flat_menu_palette(ui);
            if hint_options.is_empty() {
                ui.label("（没有显示的码表）");
            }
            for (key, name) in &hint_options {
                let selected = cur_hint_key.as_deref() == Some(key.as_str());
                let label = if name.trim().is_empty() { key.as_str() } else { name.as_str() };
                if ui.add(egui::Button::new(label).selected(selected)).clicked() {
                    cfg.hint_card = key.clone();
                    *push_scheme = key.clone();
                    if let Some(scheme) = WubiScheme::from_key(key) {
                        cfg.scheme = scheme;
                    }
                    scheme_changed = true;
                    ui.close();
                }
            }
        });
        // 编码方案换了，理论码长要按新方案重算（当前段指标表会用到）。
        if scheme_changed {
            self.refresh_theory();
        }
    }

    /// 标题栏中央的字根提示：当前待打字的编码 / 字根图。
    /// 各段文字按同一基线手动排布（字根字体与界面字体的 ascent 不同，
    /// 分开放进 Label 或放进同一 LayoutJob 都无法真正对齐基线）。
    fn draw_title_hint(&self, ui: &mut Ui) {
        let Some(session) = &self.session else {
            return;
        };
        // 自由模式没有示例，也就没有待打字的编码提示。
        if session.mode == Mode::Free {
            return;
        }
        // 整段打完但有错字：已自动暂停，标题栏提示错字数量与重打方式。
        if session.input_count() >= session.target.len() && session.wrong_count() > 0 {
            let base_font = egui::FontId::proportional(TITLE_HINT_FONT_SIZE);
            let gray = egui::Color32::from_rgb(0x5D, 0x5D, 0x5D);
            let parts: Vec<(f32, String, egui::FontId, egui::Color32)> = vec![
                (0.0, "错字".to_owned(), base_font.clone(), gray),
                (0.0, ":".to_owned(), base_font.clone(), gray),
                (
                    0.0,
                    session.wrong_count().to_string(),
                    base_font.clone(),
                    self.cfg.wrong.color(),
                ),
                (
                    8.0,
                    "F3".to_owned(),
                    base_font.clone(),
                    crate::ui::chrome::ACCENT,
                ),
                (0.0, "重打".to_owned(), base_font.clone(), gray),
                (
                    8.0,
                    "F4".to_owned(),
                    base_font.clone(),
                    crate::ui::chrome::ACCENT,
                ),
                (0.0, "换下段".to_owned(), base_font.clone(), gray),
                (
                    8.0,
                    "F5".to_owned(),
                    base_font.clone(),
                    crate::ui::chrome::ACCENT,
                ),
                (0.0, "乱序".to_owned(), base_font, gray),
            ];
            self.draw_title_parts(ui, parts);
            return;
        }
        // 本段已完成（未自动换段时停在本段）：提示重打 / 换下段 / 乱序热键。
        if session.finished {
            let base_font = egui::FontId::proportional(TITLE_HINT_FONT_SIZE);
            let gray = egui::Color32::from_rgb(0x5D, 0x5D, 0x5D);
            let parts: Vec<(f32, String, egui::FontId, egui::Color32)> = vec![
                (0.0, "本段已完成".to_owned(), base_font.clone(), gray),
                (
                    8.0,
                    "F3".to_owned(),
                    base_font.clone(),
                    crate::ui::chrome::ACCENT,
                ),
                (0.0, "重打".to_owned(), base_font.clone(), gray),
                (
                    8.0,
                    "F4".to_owned(),
                    base_font.clone(),
                    crate::ui::chrome::ACCENT,
                ),
                (0.0, "换下段".to_owned(), base_font.clone(), gray),
                (
                    8.0,
                    "F5".to_owned(),
                    base_font.clone(),
                    crate::ui::chrome::ACCENT,
                ),
                (0.0, "乱序".to_owned(), base_font, gray),
            ];
            self.draw_title_parts(ui, parts);
            return;
        }
        let Some(ch) = session.current_char() else {
            // 已输满但仍未完成（有错字或多输的字）：不再显示“本段已完成”，
            // 由对照区 / 输入区的红字标出错误。
            return;
        };
        let card = self.cfg.effective_hint_card();
        let hint = card.and_then(|c| {
            self.dict
                .as_ref()
                .and_then(|d| d.hint(&c.key, ch))
        });
        let base_font = egui::FontId::proportional(TITLE_HINT_FONT_SIZE);

        // (前置间距, 文本, 字体, 颜色)
        let mut parts: Vec<(f32, String, egui::FontId, egui::Color32)> = Vec::new();
        if self.cfg.show_text {
            parts.push((0.0, format!("「{ch}」"), base_font.clone(), self.cfg.text_color.color()));
        }
        let lead_gap = |parts: &Vec<(f32, String, egui::FontId, egui::Color32)>| {
            if parts.is_empty() { 0.0 } else { 8.0 }
        };
        match hint {
            Some(h) => {
                if self.cfg.show_code {
                    // 编码提示比其余提示大 1px，便于快速扫读。
                    let code_font = egui::FontId::new(
                        TITLE_HINT_FONT_SIZE + 1.0,
                        crate::dict::fonts::code_family(),
                    );
                    parts.push((lead_gap(&parts), h.code, code_font, self.cfg.code_color.color()));
                }
                if self.cfg.show_roots {
                    let family = card.map(|c| c.font_family.as_str()).unwrap_or("");
                    let roots_font = egui::FontId::new(TITLE_HINT_FONT_SIZE, crate::dict::fonts::roots_family(family));
                    parts.push((lead_gap(&parts), h.roots, roots_font, self.cfg.roots_color.color()));
                }
            }
            None => {
                if self.cfg.show_code || self.cfg.show_roots {
                    parts.push((lead_gap(&parts), "（无编码数据）".to_owned(), base_font, egui::Color32::GRAY));
                }
            }
        }
        if parts.is_empty() {
            return;
        }

        self.draw_title_parts(ui, parts);
    }

    /// 标题栏提示的各段文字按同一基线排版绘制。
    fn draw_title_parts(
        &self,
        ui: &mut Ui,
        parts: Vec<(f32, String, egui::FontId, egui::Color32)>,
    ) {
        // 逐段排版，记录每段的基线与颜色。
        let mut laid: Vec<(f32, std::sync::Arc<egui::text::Galley>, egui::Color32, f32)> = Vec::new();
        for (gap, text, font, color) in parts {
            let mut job = egui::text::LayoutJob::single_section(
                text,
                egui::text::TextFormat {
                    font_id: font,
                    color,
                    ..Default::default()
                },
            );
            job.wrap.max_width = f32::INFINITY;
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            // 基线位置（相对 galley 顶部）：行偏移 + 首个字形的基线偏移。
            let baseline = galley
                .rows
                .first()
                .map(|row| {
                    row.pos.y
                        + row
                            .glyphs
                            .first()
                            .map(|g| g.pos.y)
                            .unwrap_or(row.size.y)
                })
                .unwrap_or(galley.size().y);
            laid.push((gap, galley, color, baseline));
        }

        // 所有段共用一条基线：容器高度 = 最大基线上伸 + 最大基线下伸。
        let max_ascent = laid
            .iter()
            .map(|(_, _, _, baseline)| *baseline)
            .fold(0.0_f32, f32::max);
        let max_descent = laid
            .iter()
            .map(|(_, galley, _, baseline)| (galley.size().y - baseline).max(0.0))
            .fold(0.0_f32, f32::max);
        let total_w: f32 = laid
            .iter()
            .map(|(gap, galley, _, _)| gap + galley.size().x)
            .sum();
        let total_h = max_ascent + max_descent;

        let (rect, _) = ui.allocate_exact_size(egui::vec2(total_w, total_h), Sense::hover());
        let mut x = rect.min.x;
        for (gap, galley, color, baseline) in laid {
            x += gap;
            let w = galley.size().x;
            let pos = Pos2::new(x, rect.min.y + max_ascent - baseline);
            ui.painter().galley(pos, galley, color);
            x += w;
        }
    }

    /// 后台重新加载字典（只加载当前在用的那一套码表；提示设置改路径、
    /// 编码选择 / 发文五笔方案切换后调用）。
    pub fn reload_dict(&mut self) {
        let key = self
            .cfg
            .effective_hint_card()
            .map(|c| c.key.clone())
            .unwrap_or_default();
        let cards = self.cfg.hint_cards.clone();
        let load_key = key.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let dict = Dict::load(&cards, &load_key);
            let _ = tx.send(dict);
        });
        self.dict_rx = Some(rx);
        self.dict_loading = Some(key);
    }

    /// 码表跟随当前方案：方案变了才重新加载（三套码表不同时驻留内存）。
    fn sync_dict(&mut self) {
        if self.dict_loading.is_some() {
            return;
        }
        let want = self
            .cfg
            .effective_hint_card()
            .map(|c| c.key.as_str())
            .unwrap_or("");
        if want != self.dict_key {
            self.reload_dict();
        }
    }

    /// 重新计算当前段的理论码长（码表尚未加载完成时保持 0）。
    /// 只在换段 / 码表加载完成 / 编码方案变化时调用，渲染路径直接读缓存值。
    fn refresh_theory(&mut self) {
        self.theory_code_length = match (self.session.as_ref(), self.dict.as_ref()) {
            (Some(s), Some(d)) => d.theoretical_code_length(
                &self.push.scheme,
                s.target.iter().copied(),
            ),
            _ => 0.0,
        };
    }

    /// 当前发文方案在成绩/进度里显示的名称（提示设置里的方案名）。
    fn current_scheme_name(&self) -> String {
        self.cfg
            .hint_cards
            .iter()
            .find(|c| c.key == self.push.scheme)
            .map(|c| c.display_name().to_owned())
            .unwrap_or_else(|| self.push.scheme.clone())
    }

    /// 每帧检查后台数据到达。
    fn poll_background(&mut self, ctx: &Context) {
        if let Some(rx) = &self.dict_rx {
            if let Ok(dict) = rx.try_recv() {
                self.dict = Some(dict);
                self.dict_rx = None;
                self.dict_key = self.dict_loading.take().unwrap_or_default();
                // 码表晚于会话加载完成：补算当前段的理论码长。
                self.refresh_theory();
                ctx.request_repaint();
            }
        }
    }

    /// 启动发文：按当前设置生成段落列表，进入打字界面。成功返回 true。
    fn start_session(&mut self, kind: StartKind) -> bool {
        let opts = push::FormatOptions::from_push(&self.push);
        let mut normalized = self
            .push
            .take_fresh_preview(opts)
            .unwrap_or_else(|| push::transform_text(&self.push.text, &opts));
        if self.push.shuffle {
            let mut chars: Vec<char> = normalized.chars().collect();
            crate::model::text::shuffle(&mut chars);
            normalized = chars.into_iter().collect();
        }
        // 去掉首尾空白：原地截断，避免再复制一份整段文本。
        let leading = normalized.len() - normalized.trim_start().len();
        let end = normalized.trim_end().len();
        if leading > 0 || end < normalized.len() {
            normalized.truncate(end);
            if leading > 0 {
                normalized.drain(..leading);
            }
        }
        if normalized.is_empty() {
            return false;
        }
        let segments = match kind {
            StartKind::Full => Segments::single(normalized),
            StartKind::Segments => {
                Segments::from_text(normalized, self.push.chars_per_segment)
            }
        };
        if segments.is_empty() {
            return false;
        }

        // 同步配置。
        self.cfg.chars_per_segment = self.push.chars_per_segment;
        self.cfg.shuffle = self.push.shuffle;
        self.cfg.nfkc = self.push.nfkc;
        self.cfg.space_mode = self.push.space_mode;
        self.cfg.newline_mode = self.push.newline_mode;
        self.cfg.letter_mode = self.push.letter_mode;
        self.cfg.digit_mode = self.push.digit_mode;
        self.cfg.record_history = self.push.record_history;
        self.cfg.mode = self.push.mode;
        if let Some(scheme) = WubiScheme::from_key(&self.push.scheme) {
            self.cfg.scheme = scheme;
        }
        self.cfg.auto_rule_enabled = self.push.auto_rule_enabled;
        self.cfg.auto_advance = self.push.auto_advance;
        self.cfg.cond_metric1 = self.push.cond_metric1;
        self.cfg.cond_value1 = self.push.cond_value1;
        self.cfg.cond_join = self.push.cond_join;
        self.cfg.cond_metric2 = self.push.cond_metric2;
        self.cfg.cond_value2 = self.push.cond_value2;
        self.cfg.else_action = self.push.else_action;
        self.cfg.symbol_mode = self.push.symbol_mode;
        self.cfg.hint_card = self.push.scheme.clone();
        // 应用后立即写入配置，下次默认使用最后一次的设置。
        self.cfg.save();

        self.segments = segments;
        self.segment_index = 0;
        self.current_file = self.push.current_file_name();
        self.resume = None;
        self.records.clear();
        self.keys.reset();
        self.begin_segment();
        // 开始新会话立即落盘：进度文件同步为新文章的全部分段与当前段，
        // 避免中途异常退出时仍残留上一次练习的进度。
        self.write_progress();
        // 开始练习后释放预览派生文本与匹配缓存；原文保留供再次打开发文编辑。
        self.push.clear_preview_caches();
        self.show_push = false;
        self.focus_request = true;
        self.resize_pending = true;
        true
    }

    /// 继续上次进度：恢复文章分段、所在段与已输入内容，计时接着上次的已用时长。
    pub fn resume_progress(&mut self) {
        let Some(p) = self.resume.take() else {
            return;
        };
        if p.segments.is_empty() {
            return;
        }
        // 模式与编码方案跟上次保持一致（标题栏提示、成绩记录都依赖它们）。
        self.push.mode = p.mode;
        self.cfg.mode = p.mode;
        self.push.scheme = p.scheme.clone();
        if let Some(scheme) = WubiScheme::from_key(&p.scheme) {
            self.cfg.scheme = scheme;
        }
        // 标题栏提示跟随恢复的方案，码表也据此换到对应的一套。
        self.cfg.hint_card = self.push.scheme.clone();
        // 发文列表选中项：让状态栏标题与文章名保持上次的样子。
        if p.selected <= self.push.articles.len() {
            self.push.select_item(p.selected);
        }
        self.segments = Segments::from_strings(p.segments);
        self.segment_index = p.segment_index.min(self.segments.len() - 1);
        self.current_file = if p.file.is_empty() {
            self.push.current_file_name()
        } else {
            p.file
        };
        self.records.clear();
        self.begin_segment();
        // 接着上次的位置：恢复已上屏文本、已用时长与按键统计。
        self.typing_input = p.input;
        if let Some(s) = self.session.as_mut() {
            s.feed(&self.typing_input);
            s.restore_elapsed(std::time::Duration::from_secs_f64(p.seconds.max(0.0)));
        }
        self.keys.total = p.key_total;
        self.keys.backspace = p.key_backspace;
        self.keys.enter = p.key_enter;
        self.keys.repeat_select = p.key_repeat_select;
        self.keys.corrections = p.key_corrections;
        // 当前输入位置可能不在首行：让对照区滚到当前行。
        self.compare_follow_pending = true;
        // 输入框的旧光标停在开头，必须移到已输入内容末尾，否则下一次键入会插到最前面。
        self.input_caret_to_end = true;
        self.focus_request = true;
        self.resize_pending = true;
    }

    /// 当前是否为启动欢迎文本“快捷键介绍”（不作为文章保存进度）。
    fn is_welcome_session(&self) -> bool {
        self.current_file == WELCOME_FILE && self.push.selected == 0
    }

    /// 立即把当前进度写盘（每段打完调用一次，异常退出也能从下一段继续）。
    fn write_progress(&self) {
        if self.is_welcome_session() {
            return;
        }
        let Some(session) = &self.session else {
            return;
        };
        crate::store::progress::Progress {
            segments: self.segments.to_strings(),
            segment_index: self.segment_index,
            input: self.typing_input.clone(),
            selected: self.push.selected,
            file: self.current_file.clone(),
            mode: session.mode,
            scheme: self.push.scheme.clone(),
            seconds: session.elapsed().as_secs_f64(),
            key_total: self.keys.total,
            key_backspace: self.keys.backspace,
            key_enter: self.keys.enter,
            key_repeat_select: self.keys.repeat_select,
            key_corrections: self.keys.corrections,
        }
        .save();
    }

    /// 关闭程序时记录当前进度；没有可继续的内容时删掉旧进度文件，
    /// 避免下次启动出现“已输入 0 字”的继续胶囊。
    fn save_progress(&self) {
        if self.is_welcome_session() {
            return;
        }
        let Some(session) = &self.session else {
            return;
        };
        // 已完成（会自动换段）或还没打任何字：没有可继续的进度。
        // 但尚未消费的“继续上次进度”胶囊要保留磁盘上的进度，
        // 否则启动后不点胶囊直接关闭会把上次的进度删掉。
        if session.finished || (session.input_count() == 0 && self.records.is_empty()) {
            if self.resume.is_none() {
                crate::store::progress::Progress::clear();
            }
            return;
        }
        self.write_progress();
    }

    /// 开始当前段。
    fn begin_segment(&mut self) {
        // 自由模式没有示例文本：目标留空，只统计已打的字数与速度。
        let target = if self.push.mode == Mode::Free {
            ""
        } else {
            self.segments.get(self.segment_index).unwrap_or("")
        };
        let session = Session::new(
            target,
            self.push.mode,
            self.segment_index + 1,
            self.segments.len(),
        );
        self.session = Some(session);
        self.typing_input.clear();
        self.keys.reset();
        self.focus_request = true;
        self.compare_scroll_y = 0.0;
        self.compare_scroll_target = Some(0.0);
        self.compare_key_rows = 0;
        self.compare_follow_pending = false;
        self.input_scroll_y = 0.0;
        self.input_scroll_target = Some(0.0);
        self.input_cursor = None;
        self.overlay_sel = None;
        self.finish_handled = false;
        // 理论码长只与当前段文字 / 编码方案有关，换段时算一次即可。
        self.refresh_theory();
    }

    /// 当前会话完成：记录成绩，按“换段条件”决定进入下一段或按“否则”处理当前段。
    fn finish_segment(&mut self) {
        let digits_as_select = self.digits_as_select();
        let _ = self.hook.drain(&mut self.keys, digits_as_select);
        let Some(session) = &self.session else {
            return;
        };
        // 只有逐字全对时才会产生 Finish（有错字时会先暂停等待重打），直接记账。
        let metrics = SessionMetrics::compute(session, &self.keys, self.theory_code_length);
        // 时间只取一次：写盘行与界面里本轮记录保持同一时刻。
        let time = crate::store::history::now_string();
        // 记住本段速度：进入下一段且尚未开始输入时，状态栏胶囊沿用它而不是显示 0。
        self.last_speed = metrics.speed as f32;
        self.last_metrics = Some(metrics.clone());
        if self.push.record_history {
            if let Err(e) = crate::store::history::append_record(
                &time,
                &self.current_scheme_name(),
                &self.current_file,
                session.segment,
                &metrics,
            ) {
                eprintln!("[history] 写入 history.jsonl 失败: {}", e);
            }
        }
        // 条件换段：按“或/且”合并两个条件决定是否换段；
        // 自动换段：打完直接进入下一段；手动换段：停留在当前段，等待 F4 换段。
        let advance = if self.push.auto_rule_enabled {
            let v1 = self.push.cond_metric1.value(&metrics);
            let v2 = self.push.cond_metric2.value(&metrics);
            self.push
                .cond_join
                .eval(v1 >= self.push.cond_value1, v2 <= self.push.cond_value2)
        } else {
            self.push.auto_advance
        };
        let record = ScoreRecord {
            metrics,
            time,
            segment: session.segment,
        };
        self.records.push(record);
        self.finish_handled = true;
        if advance {
            // 全部段打完回到第 1 段：没有可继续的内容，删掉进度文件，
            // 避免下次启动出现“已输入 0 字”的空进度胶囊。
            let was_last = self.segment_index + 1 >= self.segments.len();
            self.segment_index = if was_last { 0 } else { self.segment_index + 1 };
            self.begin_segment();
            // 每段打完立刻落一次进度：中途被关掉 / 崩溃后也能从下一段继续。
            if was_last {
                if !self.is_welcome_session() {
                    crate::store::progress::Progress::clear();
                }
            } else {
                self.write_progress();
            }
            return;
        }
        // 未换段时只有“条件换段”才按“否则”动作处理；手动换段什么都不做，等待 F4。
        if self.push.auto_rule_enabled {
            match self.push.else_action {
                ElseAction::Shuffle => {
                    self.segments.shuffle_segment(self.segment_index);
                    self.begin_segment();
                    self.write_progress();
                    return;
                }
                ElseAction::Retry => {
                    self.begin_segment();
                    self.write_progress();
                    return;
                }
                ElseAction::Ignore => {}
            }
        }
        // 停在当前段不再继续：冻结计时，记录里的时间 / 速度保持在本段完成时的数值。
        if let Some(session) = self.session.as_mut() {
            session.stop();
        }
    }

    /// 进入下一段；全部完成后回到第一段循环。
    pub(crate) fn next_segment(&mut self) {
        if self.segments.is_empty() {
            self.push.reload_texts();
            self.show_push = true;
            self.session = None;
            return;
        }
        self.segment_index = (self.segment_index + 1) % self.segments.len();
        self.begin_segment();
        self.write_progress();
    }

    /// 重打当前段。
    pub fn retry_segment(&mut self) {
        self.begin_segment();
        self.write_progress();
    }

    /// 状态图标双击“结束”：本段有输入时记入成绩，然后停表并清空输入区（不换段）。
    pub fn stop_and_record(&mut self) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        if session.input_count() > 0 {
            let metrics = SessionMetrics::compute(session, &self.keys, self.theory_code_length);
            // 时间只取一次：写盘行与界面里本轮记录保持同一时刻。
            let time = crate::store::history::now_string();
            if self.push.record_history {
                if let Err(e) = crate::store::history::append_record(
                    &time,
                    &self.current_scheme_name(),
                    &self.current_file,
                    session.segment,
                    &metrics,
                ) {
                    eprintln!("[history] 写入 history.jsonl 失败: {}", e);
                }
            }
            self.last_speed = metrics.speed as f32;
            self.last_metrics = Some(metrics.clone());
            self.records.push(ScoreRecord {
                metrics,
                time,
                segment: session.segment,
            });
        }
        // 停表（冻结计时）并清空输入区，目标文本保留，可再单击开始重打。
        if let Some(s) = self.session.as_mut() {
            s.stop();
            s.feed("");
        }
        self.typing_input.clear();
        self.keys.reset();
        self.compare_follow_pending = true;
        self.finish_handled = true;
    }

    /// 数字键是否按“选重”统计：跟打/盲打且当前待输入字不是数字时才视为选重。
    /// 文章里的数字本身就是要输入的内容、自由模式没有目标字，一律按普通键计。
    fn digits_as_select(&self) -> bool {
        self.session.as_ref().is_some_and(|s| {
            s.mode != Mode::Free && !s.current_char().is_some_and(|c| c.is_ascii_digit())
        })
    }

    /// 开始 / 暂停切换（状态栏图标与 F10 共用）：
    /// 运行中暂停；暂停中继续；未开始或已停止则重打本段并开始计时。
    pub fn toggle_start_pause(&mut self) {
        let restart = self
            .session
            .as_ref()
            .is_some_and(|s| s.stopped || !s.has_started());
        if restart {
            self.retry_segment();
            if let Some(s) = self.session.as_mut() {
                s.ensure_started();
            }
            return;
        }
        if let Some(s) = self.session.as_mut() {
            s.toggle_pause();
        }
    }

    /// 跳到指定段（0-based，状态栏段号胶囊用）。
    pub fn jump_to_segment(&mut self, index: usize) {
        if self.segments.is_empty() {
            return;
        }
        self.segment_index = index.min(self.segments.len() - 1);
        self.begin_segment();
        self.write_progress();
    }

    /// 设置 / 提示设置 / 成绩查询任一窗口处于打开状态。
    fn any_sub_window_open(&self) -> bool {
        self.show_settings || self.show_hint_settings || self.show_history || self.show_cleanup
    }

    /// 同步主窗口置顶状态：子窗口打开期间临时取消置顶，避免挡住子窗口；
    /// 全部关闭后恢复配置的置顶状态。
    fn apply_root_level(&mut self, ctx: &Context) {
        let want_top = self.cfg.always_on_top && !self.any_sub_window_open();
        if self.root_top_synced == Some(want_top) {
            return;
        }
        self.root_top_synced = Some(want_top);
        let level = if want_top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        };
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, ViewportCommand::WindowLevel(level));
    }

    /// 切换窗口置顶（标题栏按钮与 F1 共用）。
    fn toggle_always_on_top(&mut self, ctx: &Context) {
        self.always_on_top = !self.always_on_top;
        self.cfg.always_on_top = self.always_on_top;
        // 子窗口仍打开时主窗口保持非置顶，关闭后再恢复。
        self.root_top_synced = None;
        self.apply_root_level(ctx);
        if ctx.viewport_id() != egui::ViewportId::ROOT {
            let level = if self.always_on_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            };
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
        }
    }

    /// F2：打开/关闭发文窗口。
    pub(crate) fn toggle_push_window(&mut self) {
        if self.show_push {
            self.show_push = false;
        } else {
            self.push.reload_texts();
            self.show_push = true;
        }
    }

    /// 打开成绩查询窗口（全部历史记录 + 图表视图，与 F6 一致）。
    pub(crate) fn open_history(&mut self) {
        self.history_records = crate::store::history::load_records();
        self.history_scope = crate::ui::history::HistoryScope::All;
        self.history_view = crate::ui::history::HistoryView::Chart;
        // 每次打开图表默认回到“最近一年 / 按天”。
        self.history_date_preset = crate::ui::history::DatePreset::LastYear;
        self.history_granularity = crate::ui::history::SampleGranularity::Day;
        self.history_highlight = None;
        self.show_history = true;
    }

    /// F6：打开/关闭成绩查询窗口。
    fn toggle_history_window(&mut self) {
        if self.show_history {
            self.show_history = false;
        } else {
            self.open_history();
        }
    }

    /// 本轮各段成绩换算成成绩查询用的记录。
    pub(crate) fn session_history_records(&self) -> Vec<HistoryRecord> {
        let scheme = self.current_scheme_name();
        self.records
            .iter()
            .map(|r| {
                crate::store::history::to_record(
                    &r.time,
                    &scheme,
                    &self.current_file,
                    r.segment,
                    &r.metrics,
                )
            })
            .collect()
    }

    /// 双击主窗口记录栏：打开成绩查询窗口，默认表格视图，内容为本轮各段成绩。
    pub(crate) fn open_session_history(&mut self) {
        let records = self.session_history_records();
        self.history_records = records;
        self.history_scope = crate::ui::history::HistoryScope::Session;
        // 重置排序/筛选等查询条件，保证一打开就能看到本轮全部成绩。
        self.history_sort_col = crate::ui::history::DEFAULT_SORT_COL;
        self.history_sort_asc = false;
        self.history_filters.clear();
        self.history_page = 0;
        self.history_view = crate::ui::history::HistoryView::Table;
        self.history_highlight = None;
        self.history_size_set = false;
        self.show_history = true;
    }

    /// F5：打乱当前段并重打。
    fn shuffle_segment(&mut self) {
        if self.segments.is_empty() || self.session.is_none() {
            return;
        }
        self.segments.shuffle_segment(self.segment_index);
        self.begin_segment();
        self.write_progress();
    }

    /// 执行一个热键动作（egui 与 Raw Input 两条入口共用）。
    fn apply_hotkey(&mut self, ctx: &Context, hotkey: Hotkey) {
        match hotkey {
            Hotkey::Top => self.toggle_always_on_top(ctx),
            Hotkey::Push => self.toggle_push_window(),
            Hotkey::Retry => self.retry_segment(),
            Hotkey::Next => self.next_segment(),
            Hotkey::Shuffle => self.shuffle_segment(),
            Hotkey::History => self.toggle_history_window(),
            Hotkey::ToggleHints => {
                let show = !(self.cfg.show_text && self.cfg.show_code && self.cfg.show_roots);
                self.cfg.show_text = show;
                self.cfg.show_code = show;
                self.cfg.show_roots = show;
            }
            Hotkey::Minimize => {
                if let Some(s) = self.session.as_mut() {
                    s.toggle_pause();
                }
                ctx.send_viewport_cmd_to(
                    egui::ViewportId::ROOT,
                    ViewportCommand::Minimized(true),
                );
            }
            Hotkey::PlayPause => self.toggle_start_pause(),
        }
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    /// 统一热键：F1 置顶 / F2 发文 / F3 重打 / F4 换段 / F5 乱序 /
    /// F6 成绩查询 / F7 显隐提示 / ESC 暂停并最小化。
    /// 主视口输入聚焦时 Raw Input 已接管物理按键，这里只消费 egui 事件避免重复触发；
    /// 子窗口或输入未聚焦时仍由 egui 路径处理。
    pub fn handle_hotkeys(&mut self, ctx: &Context) {
        let root = ctx.viewport_id() == egui::ViewportId::ROOT;
        let (f1, f2, f3, f4, f5, f6, f7, f10, esc) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::F1),
                i.key_pressed(egui::Key::F2),
                i.key_pressed(egui::Key::F3),
                i.key_pressed(egui::Key::F4),
                i.key_pressed(egui::Key::F5),
                i.key_pressed(egui::Key::F6),
                i.key_pressed(egui::Key::F7),
                i.key_pressed(egui::Key::F10),
                i.key_pressed(egui::Key::Escape),
            )
        });

        // 无论由哪条路径执行，都先消费 egui 事件，避免 ESC 被其它控件抢先处理。
        if f1 || f2 || f6 || f7 || f10 || esc || (root && (f3 || f4 || f5)) {
            ctx.input_mut(|i| {
                if f1 {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::F1);
                }
                if f2 {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::F2);
                }
                if root && f3 {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::F3);
                }
                if root && f4 {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::F4);
                }
                if root && f5 {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::F5);
                }
                if f6 {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::F6);
                }
                if f7 {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::F7);
                }
                if f10 {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::F10);
                }
                if esc {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
                }
            });
        }

        // Raw Input 已注册时，物理按键事件稍后由同一个 apply_hotkey 执行；
        // 此时跳过 egui 路径，避免 F2/F6 这类开关被切两次。
        if self.hook.is_enabled() {
            return;
        }

        if f1 {
            self.apply_hotkey(ctx, Hotkey::Top);
        }
        if f2 {
            self.apply_hotkey(ctx, Hotkey::Push);
        }
        if root && f3 {
            self.apply_hotkey(ctx, Hotkey::Retry);
        }
        if root && f4 {
            self.apply_hotkey(ctx, Hotkey::Next);
        }
        if root && f5 {
            self.apply_hotkey(ctx, Hotkey::Shuffle);
        }
        if f6 {
            self.apply_hotkey(ctx, Hotkey::History);
        }
        if f7 {
            self.apply_hotkey(ctx, Hotkey::ToggleHints);
        }
        if f10 {
            self.apply_hotkey(ctx, Hotkey::PlayPause);
        }
        if esc {
            self.apply_hotkey(ctx, Hotkey::Minimize);
        }
    }
}

impl eframe::App for TypingApp {
    fn ui(&mut self, ui: &mut eframe::egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.monitor_size = ctx.input(|i| i.viewport().monitor_size);

        // 子窗口已关闭时重置“已显示”标记，下次打开重新走隐藏首帧流程。
        if !self.show_push {
            self.push_window_shown = false;
        }
        if !self.show_hint_settings {
            self.hint_window_shown = false;
        }
        if !self.show_settings {
            self.settings_window_shown = false;
            self.color_picker = None;
            self.color_picker_shown = false;
        }
        if !self.show_history {
            self.history_window_shown = false;
            self.history_size_set = false;
            // 清理记录窗口依附于成绩查询窗口，主窗口关闭时一并关闭。
            self.show_cleanup = false;
        }
        if !self.show_cleanup {
            self.cleanup_window_shown = false;
        }

        // 子窗口打开期间临时取消主窗口置顶，避免主窗口挡住子窗口。
        self.apply_root_level(&ctx);

        // ① 去掉无边框窗口顶部那 1px 深色非客户区（成功一次后自动跳过）。
        crate::win_edge::fix_top_edge();

        // 启动阶段：先把窗口调到配置尺寸并居中，期间不绘制任何内容（窗口全透明），
        // 就绪后再绘制，避免启动时先出现再缩放/移动的闪烁。
        if self.center_pending {
            let desired = typing::desired_window_size(&ctx, &self.cfg, self.record_collapsed);
            let outer = ctx.input(|i| i.viewport().outer_rect);
            let monitor_size = ctx.input(|i| i.viewport().monitor_size);
            let size_ok = outer.is_some_and(|r| {
                (r.width() - desired.x).abs() <= 4.0 && (r.height() - desired.y).abs() <= 4.0
            });
            let target = monitor_size.and_then(|m| {
                (m.x > 1.0 && m.y > 1.0)
                    .then(|| Pos2::new((m.x - desired.x) * 0.5, (m.y - desired.y) * 0.5))
            });
            let pos_ok = match (outer, target) {
                (Some(r), Some(t)) => (r.min.x - t.x).abs() <= 4.0 && (r.min.y - t.y).abs() <= 4.0,
                _ => false,
            };
            if size_ok && pos_ok {
                self.center_pending = false;
                self.resize_pending = false;
            } else if self.center_wait_frames >= 30 {
                // 拿不到尺寸/位置信息时兜底显示，避免窗口一直不可见。
                self.center_pending = false;
            } else {
                if !size_ok {
                    ctx.send_viewport_cmd(ViewportCommand::InnerSize(desired));
                }
                if let Some(t) = target {
                    if !pos_ok {
                        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(t));
                    }
                }
                self.resize_pending = false;
                self.center_wait_frames += 1;
                ctx.request_repaint();
                return;
            }
        }

        // ② 统一热键（F1-F7 / 回车 / ESC）。
        self.handle_hotkeys(&ctx);

        // ③ IME 组合态：Preedit 非空=组合中，Commit=组合结束。
        //    组合期间 typing_input 含临时占位符，不能喂给会话，否则对照区误红。
        //    组合「非空→空」且当帧没有 Commit，说明组合被外部打断（高负载下 IME 偶发掉线），
        //    紧随其后直接上屏的编码字母按泄漏处理（见 ui::typing::drop_ime_code_leak）。
        self.ime_composing_before = self.ime_composing;
        let now = ctx.input(|i| i.time);
        ctx.input(|i| {
            let mut committed = false;
            for ev in &i.events {
                match ev {
                    Event::Ime(ImeEvent::Preedit { text, .. }) => {
                        let was_composing = self.ime_composing;
                        self.ime_composing = !text.is_empty();
                        if self.ime_composing {
                            // 组合恢复，结束泄漏窗口。
                            self.ime_interrupted_at = None;
                        } else if was_composing && !committed {
                            self.ime_interrupted_at = Some(now);
                        }
                    }
                    Event::Ime(ImeEvent::Commit(_)) => {
                        committed = true;
                        self.ime_composing = false;
                        self.ime_interrupted_at = None;
                    }
                    _ => {}
                }
            }
        });

        // ③ 检查后台数据到达；排空键盘 Raw Input 事件并执行物理热键。
        self.poll_background(&ctx);
        // 编码选择 / 发文五笔方案切换后按需重新加载对应码表。
        self.sync_dict();
        let digits_as_select = self.digits_as_select();
        let raw_hotkeys = self.hook.drain(&mut self.keys, digits_as_select);
        // 子窗口获得焦点时，物理 ESC 属于“关闭子窗口”，不能再触发主窗口的暂停/最小化。
        let root_focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        for hotkey in raw_hotkeys {
            if hotkey == Hotkey::Minimize && !root_focused {
                continue;
            }
            self.apply_hotkey(&ctx, hotkey);
        }
        // 原版以首次按键为计时起点（而非首次上屏）。
        if self.keys.total > 0 {
            if let Some(session) = self.session.as_mut() {
                session.ensure_started();
            }
        }

        // 已经开始打字：本次启动的“继续上次进度”胶囊不再显示，标题恢复为文章名。
        if self.resume.is_some() && (self.keys.total > 0 || !self.typing_input.is_empty()) {
            self.resume = None;
        }

        // ④ 铺满窗口背景（无边框窗口默认深色，需自己刷成主背景色；圆角外透明）。
        crate::ui::chrome::apply_control_palette(ui);
        let full = ui.max_rect();
        ui.painter().rect_filled(full, CornerRadius::same(WINDOW_RADIUS), typing::BOX_BG);

        // ⑤ 自绘标题栏（含菜单按钮 / 字根提示 / 窗口按钮）。
        let title_h = self.draw_title_bar(ui, full);

        // ⑥ 内容区：限制在标题栏下方，各界面在此绘制。
        let body_rect = egui::Rect::from_min_max(
            Pos2::new(full.min.x, full.min.y + title_h),
            full.max,
        );
        let mut body_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(body_rect)
                .layout(Layout::top_down(Align::Min)),
        );

        match typing::ui(self, &mut body_ui, &ctx) {
            typing::Action::None => {}
            typing::Action::Finish => self.finish_segment(),
        }

        // 发文窗口（独立视口，参考原版分段练习界面）。
        if self.show_push {
            push::ui(&ctx, self);
        }
        if let Some(kind) = self.push.start_requested.take() {
            if self.start_session(kind) {
                // 选中的文章可能含扩展区汉字，字体按新文本补一次。
                self.sync_fonts(&ctx);
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                ctx.request_repaint();
            }
        }

        // 界面设置窗口（浮在主界面之上）。
        if self.show_settings {
            settings::ui(&ctx, self);
        }
        // 颜色选择窗口（界面设置里点击色块打开）。
        if self.show_settings && self.color_picker.is_some() {
            settings::color_picker_ui(&ctx, self);
        }

        // 提示设置窗口。
        if self.show_hint_settings {
            crate::ui::hint_settings::ui(&ctx, self);
        }

        // 清理记录窗口（成绩查询标题栏按钮打开）。
        if self.show_cleanup {
            crate::ui::history::cleanup_ui(&ctx, self);
        }

        // 每帧核对字体需求（含标题栏提示开关 / 方案切换 / 字根显示开关），变化时才重装。
        self.sync_fonts(&ctx);

        // 成绩查询窗口（独立视口，读取 exe 同级 history.jsonl）。
        if self.show_history {
            crate::ui::history::ui(&ctx, self);
        }

        // 设置变更后按“每行字数 / 行数 / 字号”调整主窗口尺寸。
        if self.resize_pending {
            self.resize_pending = false;
            let size = typing::desired_window_size(&ctx, &self.cfg, self.record_collapsed);
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
            ctx.request_repaint();
        }
        // 启动时窗口会先用上次保存的尺寸，前几帧继续请求目标尺寸，避免残留空白。
        if self.startup_resize > 0 {
            self.startup_resize -= 1;
            let size = typing::desired_window_size(&ctx, &self.cfg, self.record_collapsed);
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        }

        // 键盘 Raw Input 只在输入框聚焦时注册（用于击键/码长/键准等统计）。
        let want_hook = self.input_focused;
        self.hook.set_enabled(want_hook);

        // 只在计时进行中按 10fps 刷新实时指标；空闲/暂停/停止时不再常驻重绘，
        // 空闲自动暂停由输入界面的 500ms 定时器驱动。
        if self
            .session
            .as_ref()
            .is_some_and(|s| s.has_started() && !s.stopped && !s.is_paused())
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_progress();
        self.cfg.save();
    }

    fn clear_color(&self, _visuals: &eframe::egui::Visuals) -> [f32; 4] {
        // 透明底，窗口圆角外露出桌面。
        [0.0, 0.0, 0.0, 0.0]
    }
}

/// 菜单里的勾选项：与提示设置窗口一致，勾上后填强调色并画白色对勾。
/// 返回是否被点击切换。
fn menu_check(ui: &mut Ui, checked: &mut bool, label: &str) -> bool {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let line_h = ui.fonts_mut(|f| f.row_height(&font)).max(1.0);
    let box_sz = (line_h * 0.9).round().max(8.0);
    let text_gap = (line_h * 0.4).round().max(2.0);
    let text_w = crate::ui::chrome::text_width(ui, label, &font);
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(box_sz + text_gap + text_w, line_h),
        Sense::click(),
    );
    if resp.clicked() {
        *checked = !*checked;
    }
    let bx = egui::Rect::from_center_size(
        Pos2::new(rect.left() + box_sz * 0.5, rect.center().y),
        Vec2::splat(box_sz),
    );
    let radius = (box_sz * 0.21).round().max(1.0) as u8;
    if *checked {
        ui.painter()
            .rect_filled(bx, CornerRadius::same(radius), crate::ui::chrome::ACCENT);
        let c = bx.center();
        let stroke = Stroke::new((box_sz * 0.115).max(1.2), egui::Color32::WHITE);
        ui.painter().line_segment(
            [
                Pos2::new(c.x - box_sz * 0.25, c.y + box_sz * 0.02),
                Pos2::new(c.x - box_sz * 0.07, c.y + box_sz * 0.20),
            ],
            stroke,
        );
        ui.painter().line_segment(
            [
                Pos2::new(c.x - box_sz * 0.07, c.y + box_sz * 0.20),
                Pos2::new(c.x + box_sz * 0.27, c.y - box_sz * 0.19),
            ],
            stroke,
        );
    } else {
        ui.painter().rect(
            bx,
            CornerRadius::same(radius),
            egui::Color32::WHITE,
            Stroke::new(1.0, egui::Color32::from_gray(170)),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().text(
        Pos2::new(bx.right() + text_gap, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        ui.visuals().text_color(),
    );
    resp.clicked()
}

/// 胶囊分段控件的内边距：选项文字左右留白 / 胶囊轨道内边距。
pub(crate) const SEG_TEXT_PAD: f32 = 9.0;
pub(crate) const SEG_PAD: f32 = 2.0;

/// 菜单里的胶囊分段控件（两个选项）：灰底胶囊，选中项填强调色并显示白字。
/// 返回被点击的选项下标。
pub(crate) fn menu_segment(ui: &mut Ui, labels: [&str; 2], active: usize) -> Option<usize> {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let line_h = ui.fonts_mut(|f| f.row_height(&font)).max(1.0);
    let pad = SEG_PAD;
    let text_pad = SEG_TEXT_PAD;
    let widths = [
        crate::ui::chrome::text_width(ui, labels[0], &font) + 2.0 * text_pad,
        crate::ui::chrome::text_width(ui, labels[1], &font) + 2.0 * text_pad,
    ];
    let seg_h = line_h;
    let total_h = seg_h + 2.0 * pad;
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(widths[0] + widths[1] + 2.0 * pad, total_h),
        Sense::hover(),
    );
    let painter = ui.painter().clone();
    painter.rect_filled(
        rect,
        CornerRadius::same((total_h * 0.5) as u8),
        crate::ui::chrome::CAPSULE_TRACK,
    );
    let seg_radius = CornerRadius::same((seg_h * 0.5) as u8);
    let mut clicked = None;
    let mut x = rect.left() + pad;
    for (i, label) in labels.iter().enumerate() {
        let seg = egui::Rect::from_min_size(
            Pos2::new(x, rect.top() + pad),
            Vec2::new(widths[i], seg_h),
        );
        let resp = ui.interact(seg, ui.scope_id().with(("menu_segment", i)), Sense::click());
        if i == active {
            painter.rect_filled(seg, seg_radius, crate::ui::chrome::ACCENT);
        } else if resp.hovered() {
            painter.rect_filled(seg, seg_radius, crate::ui::chrome::CAPSULE_HOVER);
        }
        let color = if i == active {
            egui::Color32::WHITE
        } else {
            egui::Color32::from_gray(90)
        };
        painter.text(seg.center(), egui::Align2::CENTER_CENTER, *label, font.clone(), color);
        if resp.clicked() {
            clicked = Some(i);
        }
        x += widths[i];
    }
    clicked
}
