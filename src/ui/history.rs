//! 成绩查询窗口：读取 exe 同级的 history.jsonl，用 egui_extras 的 Table 展示。
//! 配色与发文窗口一致；窗口尺寸与控件宽高均由字体行高、文本宽度计算得出。

use std::cmp::Ordering;
use std::path::Path;

use eframe::egui::{
    self, Align2, Color32, Context, CornerRadius, FontId, Pos2, Rect, ResizeDirection, Sense, Stroke,
    StrokeKind, Ui, Vec2, ViewportCommand, ViewportId,
};
use egui_extras::{Column, TableBuilder};
use egui_plot::{
    GridInput, GridMark, HLine, HoverPosition, Legend, Line, LineStyle, MarkerShape, Plot,
    PlotPoints, Points,
};

use crate::app::TypingApp;
use crate::store::history::HistoryRecord;

/// 与发文窗口相同的底色。
use crate::ui::chrome::{text_width, OUTER_BG};
/// 表格距窗体左 / 右、下边界的间距。
const TABLE_MARGIN_X: f32 = 5.0;
const TABLE_MARGIN_BOTTOM: f32 = 5.0;
/// 图表区每行控件之间的上下间距（像素）。
const CHART_ROW_GAP: f32 = 5.0;

/// 表格视图每页行数。
const PAGE_SIZE: usize = 100;
/// 滚动条：滑块颜色 #BFC1C9、背景色 #E0E0E5。
const SCROLL_HANDLE: Color32 = Color32::from_rgb(0xBF, 0xC1, 0xC9);
const SCROLL_BG: Color32 = Color32::from_rgb(0xE0, 0xE0, 0xE5);
/// 边缘拖动调整大小的手柄宽度、角落判定尺寸。
const RESIZE_EDGE: f32 = 4.0;
/// 表头筛选按钮图标。
const FILTER_ICON: &str = "▾";
/// 带筛选按钮的列：「方案」「模式」「文件」（对应 COLUMNS 下标）。
const FILTER_COLS: &[usize] = &[2, 3, 4];

fn is_filterable(idx: usize) -> bool {
    FILTER_COLS.contains(&idx)
}

/// 成绩查询窗口的视口 Id（独立于主窗口）。
fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("typing_trainer_history")
}

/// 正文视图：表格 / 图表。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryView {
    Table,
    Chart,
}

impl HistoryView {
    pub const ALL: [Self; 2] = [Self::Table, Self::Chart];

    fn label(self) -> &'static str {
        match self {
            Self::Table => "表格",
            Self::Chart => "图表",
        }
    }
}

/// 成绩查询的数据范围：全部历史记录 / 当前这一轮练习的记录。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryScope {
    All,
    Session,
}

impl HistoryScope {
    pub const ALL: [Self; 2] = [Self::All, Self::Session];

    fn label(self) -> &'static str {
        match self {
            Self::All => "全部记录",
            Self::Session => "当前记录",
        }
    }
}

/// 图表中的一条指标序列：显示名、单位、配色与取值函数。
#[derive(Debug, Clone, Copy)]
struct MetricSeries {
    key: &'static str,
    name: &'static str,
    unit: &'static str,
    color: Color32,
    /// 数值越大是否越快/越好（码长越小越好）。
    higher_is_better: bool,
    /// 参考类指标（理论码长）画虚线，便于和实测值区分。
    dashed: bool,
    /// 平均时的权重（速度按用时、准确率按字数、键准按总键数、码长按字数，字数为 1）。
    weight: fn(&HistoryRecord) -> f64,
    /// None 表示该记录没有此项数据（如零按键时的键准），汇总时跳过。
    value: fn(&HistoryRecord) -> Option<f64>,
}

/// Y 轴可选指标组合。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YMetric {
    Speed,
    AccuracyKeys,
    WordCount,
    CodeLength,
}

impl YMetric {
    const ALL: [Self; 4] = [Self::Speed, Self::AccuracyKeys, Self::WordCount, Self::CodeLength];

    fn label(self) -> &'static str {
        match self {
            Self::Speed => "打字速度",
            Self::AccuracyKeys => "准确率+键准确率",
            Self::WordCount => "练习字数",
            Self::CodeLength => "码长+理论码长",
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Self::Speed => "字/分",
            Self::AccuracyKeys => "%",
            Self::WordCount => "字",
            Self::CodeLength => "码",
        }
    }

    fn series(self) -> Vec<MetricSeries> {
        match self {
            Self::Speed => vec![MetricSeries {
                key: "speed",
                name: "打字速度",
                unit: "字/分",
                color: Color32::from_rgb(0x20, 0x60, 0xC0),
                higher_is_better: true,
                dashed: false,
                weight: |r| r.seconds,
                value: |r| Some(r.speed),
            }],
            Self::AccuracyKeys => vec![
                MetricSeries {
                    key: "accuracy",
                    name: "准确率",
                    unit: "%",
                    color: Color32::from_rgb(0xD0, 0x60, 0x20),
                    higher_is_better: true,
                    dashed: false,
                    weight: |r| (r.correct_count + r.wrong_count) as f64,
                    value: |r| Some(r.accuracy),
                },
                MetricSeries {
                    key: "key_accuracy",
                    name: "键准确率",
                    unit: "%",
                    color: Color32::from_rgb(0x80, 0x45, 0xB0),
                    higher_is_better: true,
                    dashed: false,
                    // 键准是按按键数计算的比例，平均汇总须按总键数加权而非字数。
                    weight: |r| r.key_count as f64,
                    value: |r| r.key_accuracy,
                },
            ],
            Self::WordCount => vec![MetricSeries {
                key: "word_count",
                name: "练习字数",
                unit: "字",
                color: Color32::from_rgb(0x2E, 0x8B, 0x57),
                higher_is_better: true,
                dashed: false,
                weight: |_| 1.0,
                value: |r| Some(r.char_count as f64),
            }],
            Self::CodeLength => vec![
                MetricSeries {
                    key: "code_length",
                    name: "码长",
                    unit: "码",
                    color: Color32::from_rgb(0x0E, 0x8C, 0x9A),
                    higher_is_better: false,
                    dashed: false,
                    weight: |r| r.char_count as f64,
                    value: |r| Some(r.code_length),
                },
                MetricSeries {
                    key: "theory_code_length",
                    name: "理论码长",
                    unit: "码",
                    color: Color32::from_rgb(0x78, 0x7E, 0x8C),
                    higher_is_better: false,
                    dashed: true,
                    weight: |r| r.char_count as f64,
                    value: |r| Some(r.theory_code_length),
                },
            ],
        }
    }
}

/// 图表日期范围（顶部下拉菜单），默认今天。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DatePreset {
    #[default]
    Today,
    Last3Days,
    LastMonth,
    LastYear,
    All,
}

impl DatePreset {
    pub const ALL: [Self; 5] = [
        Self::Today,
        Self::Last3Days,
        Self::LastMonth,
        Self::LastYear,
        Self::All,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Today => "今天",
            Self::Last3Days => "最近三天",
            Self::LastMonth => "最近一个月",
            Self::LastYear => "最近一年",
            Self::All => "全部",
        }
    }

    /// 该范围最早日期（YYYY-MM-DD）；None 表示不限。
    fn start_date(self) -> Option<String> {
        let back_days = match self {
            Self::Today => 0,
            Self::Last3Days => 2,
            Self::LastMonth => 29,
            Self::LastYear => 364,
            Self::All => return None,
        };
        Some(date_from_days(today_days() - back_days))
    }
}

/// 采样精度：每条记录 / 按小时 / 天 / 周 / 月聚合。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SampleGranularity {
    #[default]
    Record,
    Hour,
    Day,
    Week,
    Month,
}

impl SampleGranularity {
    pub const ALL: [Self; 5] = [
        Self::Record,
        Self::Hour,
        Self::Day,
        Self::Week,
        Self::Month,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Record => "次",
            Self::Hour => "小时",
            Self::Day => "天",
            Self::Week => "周",
            Self::Month => "月",
        }
    }
}

/// 同一采样区间内多条记录的汇总方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChartAgg {
    #[default]
    Avg,
    Fastest,
    Slowest,
}

impl ChartAgg {
    pub const ALL: [Self; 3] = [Self::Avg, Self::Fastest, Self::Slowest];

    fn label(self) -> &'static str {
        match self {
            Self::Avg => "平均",
            Self::Fastest => "最快",
            Self::Slowest => "最慢",
        }
    }

    /// 把一个区间内的取值汇总成一个数；平均按权重（用时/字数）加权，
    /// 最快/最慢按指标方向取优/取劣。
    fn combine(self, values: &[f64], weights: &[f64], higher_is_better: bool) -> f64 {
        match self {
            Self::Avg => {
                let total: f64 = weights.iter().sum();
                if total > 0.0 {
                    values
                        .iter()
                        .zip(weights)
                        .map(|(value, weight)| value * weight)
                        .sum::<f64>()
                        / total
                } else if values.is_empty() {
                    0.0
                } else {
                    values.iter().sum::<f64>() / values.len() as f64
                }
            }
            Self::Fastest if higher_is_better => values.iter().copied().fold(f64::MIN, f64::max),
            Self::Fastest => values.iter().copied().fold(f64::MAX, f64::min),
            Self::Slowest if higher_is_better => values.iter().copied().fold(f64::MAX, f64::min),
            Self::Slowest => values.iter().copied().fold(f64::MIN, f64::max),
        }
    }
}

/// 单元格值：文本按字典序，整数/浮点按数值排序。
enum Cell {
    Text(String),
    Int(u64),
    Num(f64),
    /// 无数据（如零按键时的键准），排序时排在数值之前。
    Empty,
}

impl Cell {
    fn display(&self) -> String {
        match self {
            Cell::Text(s) => s.clone(),
            Cell::Int(n) => n.to_string(),
            Cell::Num(n) => format!("{n:.2}"),
            Cell::Empty => "—".to_owned(),
        }
    }

    fn compare(&self, other: &Cell) -> Ordering {
        match (self, other) {
            (Cell::Text(a), Cell::Text(b)) => a.cmp(b),
            (Cell::Int(a), Cell::Int(b)) => a.cmp(b),
            (Cell::Num(a), Cell::Num(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
            (Cell::Empty, Cell::Empty) => Ordering::Equal,
            (Cell::Empty, _) => Ordering::Less,
            (_, Cell::Empty) => Ordering::Greater,
            _ => Ordering::Equal,
        }
    }
}

/// 表格列：标题 + 取值（第二个参数为行号）。
struct ColumnDef {
    title: &'static str,
    value: fn(&HistoryRecord, usize) -> Cell,
}

/// 文件名去掉扩展名（如「常用单字前五百.txt」→「常用单字前五百」）。
fn file_stem(name: &str) -> String {
    Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(name)
        .to_owned()
}

/// 表格默认排序列：时间列，默认倒序（最新的在最上面）。
pub(crate) const DEFAULT_SORT_COL: usize = 1;

const COLUMNS: &[ColumnDef] = &[
    ColumnDef { title: "#", value: |_, i| Cell::Int(i as u64 + 1) },
    ColumnDef { title: "时间", value: |r, _| Cell::Text(r.time.clone()) },
    ColumnDef { title: "方案", value: |r, _| Cell::Text(r.scheme.clone()) },
    ColumnDef { title: "模式", value: |r, _| Cell::Text(r.mode.clone()) },
    ColumnDef { title: "文件", value: |r, _| Cell::Text(file_stem(&r.file)) },
    ColumnDef { title: "段", value: |r, _| Cell::Int(r.segment as u64) },
    ColumnDef { title: "速度(字/分)", value: |r, _| Cell::Num(r.speed) },
    ColumnDef { title: "击键率(键/秒)", value: |r, _| Cell::Num(r.keystroke_rate) },
    ColumnDef { title: "码长", value: |r, _| Cell::Num(r.code_length) },
    ColumnDef { title: "理论码长", value: |r, _| Cell::Num(r.theory_code_length) },
    ColumnDef { title: "正确字数", value: |r, _| Cell::Int(r.correct_count as u64) },
    ColumnDef { title: "总字数", value: |r, _| Cell::Int(r.char_count as u64) },
    ColumnDef { title: "错字数", value: |r, _| Cell::Int(r.wrong_count as u64) },
    ColumnDef { title: "用时(秒)", value: |r, _| Cell::Num(r.seconds) },
    ColumnDef { title: "回改", value: |r, _| Cell::Int(r.corrections as u64) },
    ColumnDef { title: "退格", value: |r, _| Cell::Int(r.backspaces as u64) },
    ColumnDef { title: "重复选", value: |r, _| Cell::Int(r.repeat_selects as u64) },
    ColumnDef { title: "回车", value: |r, _| Cell::Int(r.enters as u64) },
    ColumnDef { title: "总键数", value: |r, _| Cell::Int(r.key_count as u64) },
    ColumnDef { title: "准确率(%)", value: |r, _| Cell::Num(r.accuracy) },
    ColumnDef {
        title: "键准确率(%)",
        value: |r, _| r.key_accuracy.map_or(Cell::Empty, Cell::Num),
    },
];

/// 某列出现过的全部值（排序去重），供下拉筛选使用。
fn distinct_values(col: &ColumnDef, records: &[HistoryRecord]) -> Vec<String> {
    let mut values: Vec<String> = records.iter().map(|r| (col.value)(r, 0).display()).collect();
    values.sort();
    values.dedup();
    values
}

/// 由字体行高推导的尺寸，所有控件宽高与窗口大小据此计算，不写死像素。
struct Metrics {
    font: FontId,
    line_h: f32,
    cell_pad: f32,
    row_h: f32,
    header_h: f32,
    pad: f32,
    gap: f32,
    sort_mark_w: f32,
    scroll_allow: f32,
    button_pad: Vec2,
    icon_w: f32,
}

impl Metrics {
    fn from_ui(ui: &Ui) -> Self {
        let font = egui::TextStyle::Body.resolve(ui.style());
        let line_h = ui.fonts_mut(|f| f.row_height(&font)).max(1.0);
        let pad = (line_h * 0.5).round().max(2.0);
        let gap = (line_h * 0.36).round().max(2.0);
        let cell_pad = (line_h * 0.5).round().max(2.0);
        let row_h = (line_h * 1.45).round().max(line_h);
        let header_h = (row_h * 1.15).round().max(row_h);
        let sort_mark_w = text_width(ui, " ▼", &font);
        let scroll = ui.spacing().scroll;
        let scroll_allow = scroll.bar_width.max(scroll.floating_width) + scroll.bar_inner_margin;
        Self {
            font,
            line_h,
            cell_pad,
            row_h,
            header_h,
            pad,
            gap,
            sort_mark_w,
            scroll_allow,
            button_pad: ui.spacing().button_padding,
            icon_w: ui.spacing().icon_width,
        }
    }
}

/// 统计卡片行高度：原高度的一半，仍由字体行高推导。
fn stats_row_h(m: &Metrics) -> f32 {
    (m.line_h * 2.2 + m.pad) * 0.5
}

/// 每列理想宽度 = 表头（含排序箭头与筛选按钮）/ 所有单元格中较宽者 + 左右内边距。
fn column_widths(ui: &Ui, records: &[&HistoryRecord], m: &Metrics) -> Vec<f32> {
    COLUMNS
        .iter()
        .enumerate()
        .map(|(idx, col)| {
            let mut w = text_width(ui, col.title, &m.font) + m.sort_mark_w;
            if is_filterable(idx) {
                w += text_width(ui, FILTER_ICON, &m.font) + 2.0 * m.button_pad.x;
            }
            for r in records {
                w = w.max(text_width(ui, &(col.value)(r, 0).display(), &m.font));
            }
            w + 2.0 * m.cell_pad
        })
        .collect()
}

/// 当前视图 / 数据下窗口应有的尺寸。
/// 只在真正要设置窗口尺寸时调用，避免每帧把全部记录重新排版一遍算列宽。
fn window_size(ui: &Ui, app: &TypingApp, m: &Metrics) -> Vec2 {
    if app.history_view == HistoryView::Chart {
        chart_desired_size(ui, m)
    } else {
        desired_size(ui, &app.history_records, m)
    }
}

/// 由内容计算窗口尺寸：宽度取列宽总和，高度取可见行数，均受屏幕尺寸限制。
fn desired_size(ui: &Ui, records: &[HistoryRecord], m: &Metrics) -> Vec2 {
    let refs: Vec<&HistoryRecord> = records.iter().collect();
    let table_w: f32 = column_widths(ui, &refs, m).iter().sum();
    let monitor = ui.ctx().input(|i| i.viewport().monitor_size);
    let max_w = monitor.map(|s| s.x * 0.9).unwrap_or(1280.0);
    let max_h = monitor.map(|s| s.y * 0.8).unwrap_or(800.0);
    let min_w = m.pad * 2.0 + m.line_h * 12.0;
    // 高度 = 标题栏 + 表头 + 实际数据行 + 底部分页条 + 上下边距；不预留空行，避免底部大片空白。
    let title_h = crate::ui::chrome::TITLE_H;
    let pager_h = m.row_h + m.gap;
    let content_h = title_h
        + m.header_h
        + records.len() as f32 * m.row_h
        + pager_h
        + TABLE_MARGIN_BOTTOM
        + m.pad;
    let min_h = title_h + m.header_h + m.row_h + pager_h + TABLE_MARGIN_BOTTOM + m.pad;
    let w = (table_w + 2.0 * TABLE_MARGIN_X + m.scroll_allow).clamp(min_w, max_w);
    let h = content_h.clamp(min_h, max_h);
    Vec2::new(w, h)
}

/// 图表视图窗口尺寸：留出工具栏 + 统计卡片 + 足够高的绘图区。
fn chart_desired_size(ui: &Ui, m: &Metrics) -> Vec2 {
    let monitor = ui.ctx().input(|i| i.viewport().monitor_size);
    let max_w = monitor.map(|s| s.x * 0.9).unwrap_or(1280.0);
    let max_h = monitor.map(|s| s.y * 0.8).unwrap_or(800.0);
    let title_h = crate::ui::chrome::TITLE_H;
    // 与绘制顺序保持一致：工具栏 → 分隔线 → 统计卡片 → 图表区 → 采样精度切换行。
    let toolbar_h = m.row_h + CHART_ROW_GAP * 2.0 + 1.0;
    let stats_h = stats_row_h(m);
    let axis_row_h = ui.spacing().interact_size.y;
    let plot_h = m.line_h * 18.0;
    let min_w = m.pad * 2.0 + m.line_h * 28.0;
    let min_h = title_h
        + CHART_ROW_GAP
        + toolbar_h
        + stats_h
        + CHART_ROW_GAP
        + m.line_h * 12.0
        + CHART_ROW_GAP
        + axis_row_h
        + TABLE_MARGIN_BOTTOM;
    let max_w = max_w.max(min_w);
    let max_h = max_h.max(min_h);
    let w = (m.line_h * 64.0).clamp(min_w, max_w);
    let h = (title_h
        + CHART_ROW_GAP
        + toolbar_h
        + stats_h
        + CHART_ROW_GAP
        + plot_h
        + CHART_ROW_GAP
        + axis_row_h
        + TABLE_MARGIN_BOTTOM)
        .clamp(min_h, max_h);
    Vec2::new(w, h)
}

/// 标题栏胶囊分段控件：两个选项共用胶囊底色，选中项为白色内嵌块。
/// 返回（整组宽度, 被点击的选项下标）。
fn title_segment_group(
    ui: &mut Ui,
    painter: &egui::Painter,
    ids: [&'static str; 2],
    labels: [&str; 2],
    active: usize,
    left: f32,
    cy: f32,
    m: &Metrics,
) -> (f32, Option<usize>) {
    let pad = 2.0;
    let h = m.row_h;
    let widths = [
        text_width(ui, labels[0], &m.font) + 2.0 * m.button_pad.x,
        text_width(ui, labels[1], &m.font) + 2.0 * m.button_pad.x,
    ];
    let total = widths[0] + widths[1] + 2.0 * pad;
    let capsule = Rect::from_min_size(Pos2::new(left, cy - h * 0.5), Vec2::new(total, h));
    painter.rect_filled(capsule, CornerRadius::same((h * 0.5) as u8), Color32::from_gray(226));

    let seg_h = h - 2.0 * pad;
    let seg_radius = CornerRadius::same((seg_h * 0.5) as u8);
    let mut x = left + pad;
    let mut clicked = None;
    for i in 0..2 {
        let seg = Rect::from_min_size(Pos2::new(x, cy - seg_h * 0.5), Vec2::new(widths[i], seg_h));
        let resp = ui.interact(seg, ui.scope_id().with(ids[i]), Sense::click());
        if i == active {
            painter.rect_filled(seg, seg_radius, Color32::from_rgb(0x20, 0x60, 0xC0));
        } else if resp.hovered() {
            painter.rect_filled(seg, seg_radius, Color32::from_gray(238));
        }
        let color = if i == active { Color32::WHITE } else { Color32::from_gray(90) };
        painter.text(seg.center(), Align2::CENTER_CENTER, labels[i], m.font.clone(), color);
        if resp.clicked() {
            clicked = Some(i);
        }
        x += widths[i];
    }
    (total, clicked)
}

/// 标题栏文字胶囊按钮：灰底浅胶囊，悬停变浅，返回（按钮矩形, 是否点击）。
fn title_pill_button(
    ui: &mut Ui,
    id: &'static str,
    label: &str,
    right: f32,
    cy: f32,
    m: &Metrics,
) -> (Rect, bool) {
    let w = text_width(ui, label, &m.font) + 2.0 * m.button_pad.x;
    let h = m.row_h;
    let rect = Rect::from_min_size(Pos2::new(right - w, cy - h * 0.5), Vec2::new(w, h));
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    let bg = if resp.hovered() {
        Color32::from_gray(238)
    } else {
        Color32::from_gray(226)
    };
    let painter = ui.painter().clone();
    painter.rect_filled(rect, CornerRadius::same((h * 0.5) as u8), bg);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        m.font.clone(),
        Color32::from_gray(90),
    );
    (rect, resp.clicked())
}

/// 自绘标题栏：标题右侧为数据范围切换 / 切换视图按钮，最大化为“清理记录”按钮，
/// 记录数右对齐到该按钮左侧，最右为最小化 / 最大化 / 关闭。
struct TitleBarResult {
    height: f32,
    scope_clicked: Option<HistoryScope>,
    view_clicked: Option<HistoryView>,
    cleanup_clicked: bool,
    close_requested: bool,
}

fn draw_title_bar(
    ui: &mut Ui,
    full: Rect,
    title: &str,
    count: usize,
    view: HistoryView,
    scope: HistoryScope,
    maximized: bool,
    m: &Metrics,
) -> TitleBarResult {
    let h = crate::ui::chrome::TITLE_H;
    let geo = crate::ui::chrome::title_bar_geometry(full, 3);
    let bar = geo.bar;
    let painter = ui.painter().clone();
    crate::ui::chrome::title_bar_frame(
        ui,
        bar,
        crate::ui::typing::BOX_BG,
        ui.scope_id().with("history_title_drag"),
    );
    let cy = geo.cy;

    let title_font = FontId::proportional(14.0);
    let title_x = bar.left() + 14.0;
    let title_w = text_width(ui, title, &title_font);
    painter.text(
        Pos2::new(title_x, cy),
        Align2::LEFT_CENTER,
        title,
        title_font.clone(),
        Color32::from_gray(35),
    );

    // 标题右侧：数据范围（全部记录 / 当前记录）与视图（表格 / 图表）两组胶囊分段按钮。
    let mut cursor_x = title_x + title_w + m.gap;
    let (scope_w, scope_hit) = title_segment_group(
        ui,
        &painter,
        ["history_scope_all", "history_scope_session"],
        [HistoryScope::All.label(), HistoryScope::Session.label()],
        if scope == HistoryScope::All { 0 } else { 1 },
        cursor_x,
        cy,
        m,
    );
    let scope_clicked = scope_hit.map(|i| HistoryScope::ALL[i]);
    cursor_x += scope_w + m.gap;
    let (_, view_hit) = title_segment_group(
        ui,
        &painter,
        ["history_view_table", "history_view_chart"],
        [HistoryView::Table.label(), HistoryView::Chart.label()],
        if view == HistoryView::Table { 0 } else { 1 },
        cursor_x,
        cy,
        m,
    );
    let view_clicked = view_hit.map(|i| HistoryView::ALL[i]);

    // 右侧系统按钮：最小化 / 最大化 / 关闭（几何与主窗口共用）。
    let max_rect = geo.extra.expect("成绩查询标题栏有三个按钮");
    let min_resp = crate::ui::chrome::title_button(
        ui,
        geo.min,
        ui.scope_id().with("history_min"),
        crate::ui::chrome::TitleIcon::Minimize,
        Color32::from_gray(60),
        false,
    );
    if min_resp.clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
    }

    let max_resp = crate::ui::chrome::title_button(
        ui,
        max_rect,
        ui.scope_id().with("history_max"),
        crate::ui::chrome::TitleIcon::Maximize,
        Color32::from_gray(60),
        maximized,
    );
    if max_resp.clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }

    let close_resp = crate::ui::chrome::title_button(
        ui,
        geo.close,
        ui.scope_id().with("history_close"),
        crate::ui::chrome::TitleIcon::Close,
        Color32::from_gray(60),
        false,
    );

    // “清理记录”按钮紧贴最大化左侧，记录数文字再右对齐到该按钮左边。
    let (cleanup_rect, cleanup_clicked) = title_pill_button(
        ui,
        "history_cleanup",
        "清理记录",
        max_rect.left() - m.gap,
        cy,
        m,
    );
    painter.text(
        Pos2::new(cleanup_rect.left() - m.gap, cy),
        Align2::RIGHT_CENTER,
        format!("共{count}条记录"),
        m.font.clone(),
        Color32::from_gray(90),
    );

    TitleBarResult {
        height: h,
        scope_clicked,
        view_clicked,
        cleanup_clicked,
        close_requested: close_resp.clicked(),
    }
}

/// 在无边框窗口四边 / 四角放置透明拖拽手柄，实现拖动调整窗口大小。
fn add_resize_handles(ui: &mut Ui, full: Rect) {
    let id = ui.scope_id().with("history_resize");
    let edges: [(&str, Rect, ResizeDirection); 8] = [
        ("n", Rect::from_min_max(Pos2::new(full.min.x + RESIZE_EDGE, full.min.y), Pos2::new(full.max.x - RESIZE_EDGE, full.min.y + RESIZE_EDGE)), ResizeDirection::North),
        ("s", Rect::from_min_max(Pos2::new(full.min.x + RESIZE_EDGE, full.max.y - RESIZE_EDGE), Pos2::new(full.max.x - RESIZE_EDGE, full.max.y)), ResizeDirection::South),
        ("w", Rect::from_min_max(Pos2::new(full.min.x, full.min.y + RESIZE_EDGE), Pos2::new(full.min.x + RESIZE_EDGE, full.max.y - RESIZE_EDGE)), ResizeDirection::West),
        ("e", Rect::from_min_max(Pos2::new(full.max.x - RESIZE_EDGE, full.min.y + RESIZE_EDGE), Pos2::new(full.max.x, full.max.y - RESIZE_EDGE)), ResizeDirection::East),
        ("nw", Rect::from_min_max(full.min, Pos2::new(full.min.x + RESIZE_EDGE, full.min.y + RESIZE_EDGE)), ResizeDirection::NorthWest),
        ("ne", Rect::from_min_max(Pos2::new(full.max.x - RESIZE_EDGE, full.min.y), Pos2::new(full.max.x, full.min.y + RESIZE_EDGE)), ResizeDirection::NorthEast),
        ("sw", Rect::from_min_max(Pos2::new(full.min.x, full.max.y - RESIZE_EDGE), Pos2::new(full.min.x + RESIZE_EDGE, full.max.y)), ResizeDirection::SouthWest),
        ("se", Rect::from_min_max(Pos2::new(full.max.x - RESIZE_EDGE, full.max.y - RESIZE_EDGE), full.max), ResizeDirection::SouthEast),
    ];
    for (name, rect, dir) in edges {
        let resp = ui.interact(rect, id.with(name), Sense::click_and_drag());
        if resp.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }
}

/// 复选框筛选弹窗：表格表头与图表工具栏共用同一份筛选状态。
fn show_filter_popup(
    resp: egui::Response,
    records: &[HistoryRecord],
    idx: usize,
    allowed: &mut Option<Vec<String>>,
    m: &Metrics,
) {
    let col = &COLUMNS[idx];
    egui::Popup::menu(&resp).show(|ui| {
        // 去重值只在弹窗真正打开时统计，避免每帧遍历全部记录。
        let values = distinct_values(col, records);
        let max_vw = values
            .iter()
            .map(|s| text_width(ui, s, &m.font))
            .fold(0.0_f32, f32::max);
        ui.set_min_width((max_vw + m.icon_w + 2.0 * m.button_pad.x).max(m.line_h * 8.0));
        if ui.button("全选").clicked() {
            *allowed = None;
        }
        ui.separator();
        for value in &values {
            let mut checked = match &*allowed {
                None => true,
                Some(set) => set.contains(value),
            };
            if ui.checkbox(&mut checked, value.as_str()).clicked() {
                let mut set = (*allowed).clone().unwrap_or_else(|| values.to_vec());
                if checked {
                    if !set.contains(value) {
                        set.push(value.clone());
                    }
                } else {
                    set.retain(|v| v != value);
                }
                *allowed = Some(set);
            }
        }
    });
}

/// 工具栏筛选按钮文字：直接反映当前筛选状态。
fn filter_button_label(idx: usize, filters: &[Option<Vec<String>>]) -> String {
    let title = COLUMNS[idx].title;
    match &filters[idx] {
        None => format!("{title}：全部"),
        Some(set) if set.len() == 1 => format!("{title}：{}", set[0]),
        Some(set) => format!("{title}：{}项", set.len()),
    }
}

/// 下拉框宽度由最长选项文字 + 箭头 + 左右内边距推导。
fn combo_width(ui: &Ui, labels: &[&str], m: &Metrics) -> f32 {
    labels
        .iter()
        .map(|s| text_width(ui, s, &m.font))
        .fold(0.0_f32, f32::max)
        + m.icon_w
        + 2.0 * m.button_pad.x
}

/// 图表区顶部工具栏：Y 轴 / 类型下拉 + 方案 / 模式 / 文件筛选 + 日期范围下拉。
/// 采样精度放在图表下方。
fn draw_chart_toolbar(
    ui: &mut Ui,
    y_metric: &mut YMetric,
    chart_agg: &mut ChartAgg,
    filters: &mut [Option<Vec<String>>],
    records: &[HistoryRecord],
    date_preset: &mut DatePreset,
    m: &Metrics,
) {
    // 分隔线放在工具栏上方，与统计行隔开。
    ui.separator();
    let y_labels: Vec<&str> = YMetric::ALL.iter().map(|v| v.label()).collect();
    let agg_labels: Vec<&str> = ChartAgg::ALL.iter().map(|v| v.label()).collect();
    let preset_labels: Vec<&str> = DatePreset::ALL.iter().map(|v| v.label()).collect();
    let y_w = combo_width(ui, &y_labels, m);
    let agg_w = combo_width(ui, &agg_labels, m);
    let preset_w = combo_width(ui, &preset_labels, m);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = m.gap;
        ui.label("Y轴");
        egui::ComboBox::from_id_salt("history_y_metric")
            .selected_text(y_metric.label())
            .width(y_w)
            .show_ui(ui, |ui| {
                for value in YMetric::ALL {
                    ui.selectable_value(y_metric, value, value.label());
                }
            });

        for &idx in FILTER_COLS {
            let label = filter_button_label(idx, filters);
            let w = text_width(ui, &label, &m.font) + 2.0 * m.button_pad.x;
            let resp = ui.add_sized(Vec2::new(w, m.row_h), egui::Button::new(label));
            show_filter_popup(resp, records, idx, &mut filters[idx], m);
        }

        // 日期范围下拉：今天 / 最近三天 / 最近一个月 / 最近一年 / 全部。
        ui.label("日期");
        egui::ComboBox::from_id_salt("history_date_preset")
            .selected_text(date_preset.label())
            .width(preset_w)
            .show_ui(ui, |ui| {
                for value in DatePreset::ALL {
                    ui.selectable_value(date_preset, value, value.label());
                }
            });

        // “类型”下拉（平均 / 最快 / 最慢）放到本行最右侧。
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::ComboBox::from_id_salt("history_chart_agg")
                .selected_text(chart_agg.label())
                .width(agg_w)
                .show_ui(ui, |ui| {
                    for value in ChartAgg::ALL {
                        ui.selectable_value(chart_agg, value, value.label());
                    }
                });
            ui.label("类型");
        });
    });
}

/// 历史时间固定为 "YYYY-MM-DD HH:MM:SS"，前 10 字符即日期。
fn date_key(time: &str) -> &str {
    time.get(..10).unwrap_or(time)
}

/// 公历年月日 → 1970-01-01 起的天数（Howard Hinnant 算法）。
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// 1970-01-01 起的天数 → 公历年月日。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2), m as u32, d as u32)
}

/// "YYYY-MM-DD" → 天数；格式不符返回 None。
fn days_from_date(date: &str) -> Option<i64> {
    let y = date.get(0..4)?.parse::<i64>().ok()?;
    let m = date.get(5..7)?.parse::<u32>().ok()?;
    let d = date.get(8..10)?.parse::<u32>().ok()?;
    Some(days_from_civil(y, m, d))
}

/// 天数 → "YYYY-MM-DD"。
fn date_from_days(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// 本地“今天”的天数（0 = 1970-01-01）。
fn today_days() -> i64 {
    days_from_date(&crate::store::history::now_string()).unwrap_or(0)
}

#[derive(Debug, Clone)]
struct ChartSeries {
    def: MetricSeries,
    /// 每个桶的汇总值；None 表示该区间没有记录（折线在此断开）。
    values: Vec<Option<f64>>,
}

#[derive(Debug, Clone)]
struct ChartBucket {
    label: String,
    /// 该桶内的记录数（补齐的空白区间为 0）。
    count: usize,
    /// 点击数据点时定位表格用的行键。
    pick: Option<String>,
    /// 跳过空白区间时，说明距上一非空采样点跨越了多少个空白区间。
    gap_note: Option<String>,
}

#[derive(Debug, Clone)]
struct ChartData {
    buckets: Vec<ChartBucket>,
    series: Vec<ChartSeries>,
}

/// 表格行 / 图表数据点的唯一定位键。
fn row_key(record: &HistoryRecord) -> String {
    format!("{}|{}|{}", record.time, record.file, record.segment)
}

/// 最快/最慢统计时忽略过短的记录（部分输入、几秒即停）。
const EXTREME_MIN_SECONDS: f64 = 3.0;
const EXTREME_MIN_CHARS: usize = 10;

/// 一条记录在给定采样精度下的（分组键, 横轴标签）。
/// 时间固定为 "YYYY-MM-DD HH:MM:SS"，横轴标签只保留能区分的部分。
fn bucket_of(time: &str, granularity: SampleGranularity) -> (String, String) {
    let date = date_key(time);
    let month_day = date.get(5..10).unwrap_or(date);
    let hour_minute = time.get(5..16).unwrap_or(date); // "MM-DD HH:MM"
    match granularity {
        SampleGranularity::Record => (time.to_owned(), hour_minute.to_owned()),
        SampleGranularity::Hour => (
            time.get(..13).unwrap_or(time).to_owned(),
            format!("{}:00", time.get(5..13).unwrap_or(date)),
        ),
        SampleGranularity::Day => (date.to_owned(), month_day.to_owned()),
        SampleGranularity::Week => match days_from_date(date) {
            // 以周一为一周起点。
            Some(days) => {
                let start = date_from_days(days - (days + 3).rem_euclid(7));
                let label = start.get(5..10).unwrap_or(&start).to_owned();
                (start, label)
            }
            None => (date.to_owned(), month_day.to_owned()),
        },
        SampleGranularity::Month => (
            time.get(..7).unwrap_or(date).to_owned(),
            time.get(..7).unwrap_or(date).to_owned(),
        ),
    }
}

/// 补齐首尾之间没有记录的区间，生成连续的（键, 标签）序列；跨度过大时放弃补齐。
fn bucket_sequence(from: &str, to: &str, granularity: SampleGranularity) -> Vec<(String, String)> {
    const MAX_BUCKETS: i64 = 2000;
    match granularity {
        SampleGranularity::Record => Vec::new(),
        SampleGranularity::Hour => {
            let (Some(start), Some(end)) = (hour_ordinal(from), hour_ordinal(to)) else {
                return Vec::new();
            };
            if end < start || end - start > MAX_BUCKETS {
                return Vec::new();
            }
            (start..=end)
                .map(|ordinal| {
                    let date = date_from_days(ordinal.div_euclid(24));
                    let hour = ordinal.rem_euclid(24);
                    let label = format!("{} {hour:02}:00", date.get(5..10).unwrap_or(&date));
                    (format!("{date} {hour:02}"), label)
                })
                .collect()
        }
        SampleGranularity::Day | SampleGranularity::Week => {
            let (Some(start), Some(end)) = (days_from_date(from), days_from_date(to)) else {
                return Vec::new();
            };
            let step = if granularity == SampleGranularity::Week { 7 } else { 1 };
            if end < start || (end - start) / step > MAX_BUCKETS {
                return Vec::new();
            }
            let mut out = Vec::new();
            let mut day = start;
            while day <= end {
                let date = date_from_days(day);
                let label = date.get(5..10).unwrap_or(&date).to_owned();
                out.push((date, label));
                day += step;
            }
            out
        }
        SampleGranularity::Month => {
            let (Some(start), Some(end)) = (month_ordinal(from), month_ordinal(to)) else {
                return Vec::new();
            };
            if end < start || end - start > MAX_BUCKETS {
                return Vec::new();
            }
            (start..=end)
                .map(|ordinal| {
                    let key = format!(
                        "{:04}-{:02}",
                        ordinal.div_euclid(12),
                        ordinal.rem_euclid(12) + 1
                    );
                    (key.clone(), key)
                })
                .collect()
        }
    }
}

/// "YYYY-MM-DD HH" → 1970 起的第几个小时。
fn hour_ordinal(key: &str) -> Option<i64> {
    let day = days_from_date(key.get(..10)?)?;
    let hour = key.get(11..13)?.parse::<i64>().ok()?;
    Some(day * 24 + hour)
}

/// "YYYY-MM" → 1970 起的第几个月。
fn month_ordinal(key: &str) -> Option<i64> {
    let year = key.get(0..4)?.parse::<i64>().ok()?;
    let month = key.get(5..7)?.parse::<i64>().ok()?;
    Some(year * 12 + month - 1)
}

/// 按采样精度把（已按时间升序的）记录分桶、补齐空白区间，并按汇总方式生成绘图数据。
fn build_chart_data(
    records: &[&HistoryRecord],
    y_metric: YMetric,
    granularity: SampleGranularity,
    agg: ChartAgg,
    skip_empty: bool,
) -> ChartData {
    let defs = y_metric.series();
    let mut groups: Vec<(String, String, Vec<&HistoryRecord>)> = Vec::new();
    for record in records {
        let (key, label) = bucket_of(&record.time, granularity);
        match groups.last_mut() {
            Some((last_key, _, list)) if *last_key == key => list.push(record),
            _ => groups.push((key, label, vec![record])),
        }
    }

    // 同一天内的“次”精度只显示时:分，避免横轴标签过长。
    if granularity == SampleGranularity::Record {
        if let (Some(first), Some(last)) = (records.first(), records.last()) {
            if date_key(&first.time) == date_key(&last.time) {
                for (_, label, _) in &mut groups {
                    if label.len() > 6 {
                        *label = label[6..].to_owned();
                    }
                }
            }
        }
    }

    // 默认补齐首尾之间没有记录的区间，折线在空白处断开；
    // 开启「跳过空白日」时保留紧凑序列，让折线直接跨越空白区间。
    if !skip_empty && groups.len() > 1 {
        let (first, last) = (groups[0].0.clone(), groups[groups.len() - 1].0.clone());
        let wanted = bucket_sequence(&first, &last, granularity);
        if !wanted.is_empty() {
            let mut merged = Vec::with_capacity(wanted.len());
            let mut source = groups.into_iter().peekable();
            for (key, label) in wanted {
                match source.peek() {
                    Some((existing, _, _)) if *existing == key => {
                        if let Some(group) = source.next() {
                            merged.push(group);
                        }
                    }
                    _ => merged.push((key, label, Vec::new())),
                }
            }
            groups = merged;
        }
    }

    // 跳过空白区间后横轴等距排列，悬停时注明跨越的空白区间数，避免误读时间间隔。
    let gap_notes: Vec<Option<String>> = if skip_empty {
        let unit = match granularity {
            SampleGranularity::Hour => "小时",
            SampleGranularity::Day => "天",
            SampleGranularity::Week => "周",
            SampleGranularity::Month => "个月",
            SampleGranularity::Record => "",
        };
        groups
            .iter()
            .enumerate()
            .map(|(i, (key, _, _))| {
                if i == 0 || unit.is_empty() {
                    return None;
                }
                let prev = &groups[i - 1].0;
                let gap = match granularity {
                    SampleGranularity::Hour => hour_ordinal(key)? - hour_ordinal(prev)? - 1,
                    SampleGranularity::Day => days_from_date(key)? - days_from_date(prev)? - 1,
                    SampleGranularity::Week => {
                        (days_from_date(key)? - days_from_date(prev)?) / 7 - 1
                    }
                    SampleGranularity::Month => month_ordinal(key)? - month_ordinal(prev)? - 1,
                    SampleGranularity::Record => 0,
                };
                (gap > 0).then(|| format!("跳过 {gap} {unit}"))
            })
            .collect()
    } else {
        vec![None; groups.len()]
    };

    let mut buckets = Vec::with_capacity(groups.len());
    let mut series_values: Vec<Vec<Option<f64>>> = vec![Vec::new(); defs.len()];
    for (idx, (_, label, group)) in groups.iter().enumerate() {
        // 最快/最慢忽略过短记录（部分输入、几秒即停），避免极端值失真。
        let mut eligible: Vec<&HistoryRecord> = group.to_vec();
        if agg != ChartAgg::Avg {
            let filtered: Vec<&HistoryRecord> = group
                .iter()
                .copied()
                .filter(|r| {
                    r.seconds >= EXTREME_MIN_SECONDS
                        && r.correct_count + r.wrong_count >= EXTREME_MIN_CHARS
                })
                .collect();
            if !filtered.is_empty() {
                eligible = filtered;
            }
        }
        for (i, def) in defs.iter().enumerate() {
            let points: Vec<(f64, f64)> = eligible
                .iter()
                .filter_map(|r| (def.value)(r).map(|v| (v, (def.weight)(r))))
                .collect();
            let value = if points.is_empty() {
                None
            } else {
                let (values, weights): (Vec<f64>, Vec<f64>) = points.into_iter().unzip();
                Some(agg.combine(&values, &weights, def.higher_is_better))
            };
            series_values[i].push(value);
        }
        buckets.push(ChartBucket {
            label: label.clone(),
            count: group.len(),
            pick: group.first().map(|r| row_key(r)),
            gap_note: gap_notes[idx].clone(),
        });
    }

    let series = defs
        .into_iter()
        .zip(series_values)
        .map(|(def, values)| ChartSeries { def, values })
        .collect();
    ChartData { buckets, series }
}

/// 统计卡片：单张卡片的尺寸由字体行高与间距推导。
fn draw_stat_card(
    ui: &mut Ui,
    label: &str,
    value: &str,
    width: f32,
    height: f32,
    m: &Metrics,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let radius = CornerRadius::same((m.line_h * 0.25).round() as u8);
    ui.painter().rect_filled(rect, radius, Color32::from_gray(248));
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, Color32::from_gray(218)),
        StrokeKind::Middle,
    );
    let pad = m.pad * 0.6;
    let cy = rect.center().y;
    let label_font = FontId::proportional((m.line_h * 0.82).round().max(10.0));
    let value_font = FontId::proportional((m.line_h * 0.95).round().max(11.0));
    ui.painter().text(
        Pos2::new(rect.left() + pad, cy),
        Align2::LEFT_CENTER,
        label,
        label_font,
        Color32::from_gray(100),
    );
    ui.painter().text(
        Pos2::new(rect.right() - pad, cy),
        Align2::RIGHT_CENTER,
        value,
        value_font,
        Color32::from_gray(35),
    );
}

/// 当前记录范围内的平均速度：按用时对每条记录的 speed 加权。
/// 与图表「平均」采样同一口径，保证参考线始终落在各采样点之间。
fn average_speed(records: &[&HistoryRecord]) -> f64 {
    let total_seconds: f64 = records.iter().map(|r| r.seconds).sum();
    if total_seconds > 0.0 {
        let weighted: f64 = records.iter().map(|r| r.speed * r.seconds).sum();
        weighted / total_seconds
    } else if !records.is_empty() {
        records.iter().map(|r| r.speed).sum::<f64>() / records.len() as f64
    } else {
        0.0
    }
}

/// 当前记录范围内的平均准确率：按已输入字数对每条记录的 accuracy 加权。
fn average_accuracy(records: &[&HistoryRecord]) -> f64 {
    let total_typed: f64 = records
        .iter()
        .map(|r| (r.correct_count + r.wrong_count) as f64)
        .sum();
    if total_typed > 0.0 {
        let weighted: f64 = records
            .iter()
            .map(|r| r.accuracy * (r.correct_count + r.wrong_count) as f64)
            .sum();
        weighted / total_typed
    } else if !records.is_empty() {
        records.iter().map(|r| r.accuracy).sum::<f64>() / records.len() as f64
    } else {
        0.0
    }
}

/// 顶部统计摘要：让数据点较少时仍有足够信息密度（平均按用时/字数加权）。
fn draw_chart_summary(ui: &mut Ui, records: &[&HistoryRecord], m: &Metrics) {
    let avg_speed = average_speed(records);
    let avg_accuracy = average_accuracy(records);
    let max_speed = records.iter().map(|r| r.speed).fold(0.0_f64, f64::max);
    let cards = [
        ("记录数", records.len().to_string()),
        ("平均速度", format!("{avg_speed:.1} 字/分")),
        ("最高速度", format!("{max_speed:.1} 字/分")),
        ("平均准确率", format!("{avg_accuracy:.1}%")),
    ];
    let card_h = stats_row_h(m);
    let card_w = ((ui.available_width() - m.gap * (cards.len() - 1) as f32) / cards.len() as f32)
        .max(m.line_h * 5.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = m.gap;
        for (label, value) in cards {
            draw_stat_card(ui, label, &value, card_w, card_h, m);
        }
    });
}

/// 绘制成绩图表：折线 + 数据点，空白区间断开，支持缩放与点击定位到表格。
fn draw_chart(
    ui: &mut Ui,
    app: &mut TypingApp,
    data: &ChartData,
    y_metric: YMetric,
    avg_speed: f64,
    m: &Metrics,
) {
    // 行间距由调用方统一设为 CHART_ROW_GAP；统计行已由调用方画在工具栏上方。
    let point_count = data.buckets.len();
    let reset_zoom = std::mem::take(&mut app.history_reset_zoom);
    // 图表下方要放采样精度切换行：高度吃掉统计行与切换行以外的剩余空间。
    let axis_row_h = ui.spacing().interact_size.y;
    let plot_h = (ui.available_height() - m.pad * 2.0 - axis_row_h - CHART_ROW_GAP)
        .max(m.line_h * 14.0);
    let line_w = (m.line_h * 0.11).clamp(1.5, 2.5);
    let marker_r = (m.line_h * 0.18).clamp(2.5, 4.0);
    // 单序列才填充面积；两条线叠加填充会发浑。
    let fill_alpha = if data.series.len() == 1 { 0.10 } else { 0.0 };

    let frame = egui::Frame::new()
        .fill(Color32::from_gray(250))
        .stroke(Stroke::new(1.0, Color32::from_gray(220)))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(
            (m.pad.round() as i8).max(1),
            (m.pad.round() as i8).max(1),
        ));
    let plot_response = frame
        .show(ui, |ui| {
            let mut plot = Plot::new("history_chart")
                .legend(
                    Legend::default()
                        .position(egui_plot::Corner::RightTop)
                        .title(y_metric.label()),
                )
                .y_axis_label(y_metric.unit())
                .x_axis_formatter(|mark, _| {
                    let idx = (mark.value.round() as isize - 1).max(0) as usize;
                    data.buckets
                        .get(idx)
                        .map(|bucket| bucket.label.clone())
                        .unwrap_or_else(|| format!("{}", mark.value.round() as i64))
                })
                // 横轴最多标 8 个刻度，避免「次」精度下标签挤在一起。
                .x_grid_spacer(|input: GridInput| {
                    let (min, max) = input.bounds;
                    let step = ((max - min).max(1.0) / 8.0).ceil().max(1.0);
                    let mut marks = Vec::new();
                    let mut x = (min / step).ceil() * step;
                    while x <= max + 1e-6 && marks.len() < 64 {
                        marks.push(GridMark {
                            value: x,
                            step_size: step,
                        });
                        x += step;
                    }
                    marks
                })
                .y_axis_formatter(move |mark, _| format!("{}{}", mark.value.round() as i64, y_metric.unit()))
                .label_formatter(|pos| {
                    let position = match pos {
                        HoverPosition::NearDataPoint { position, .. } => position,
                        HoverPosition::Elsewhere { position } => position,
                    };
                    let idx = (position.x.round() as isize - 1).max(0) as usize;
                    let bucket = data.buckets.get(idx)?;
                    let mut text = bucket.label.clone();
                    if let Some(gap_note) = &bucket.gap_note {
                        text.push_str(&format!("（{gap_note}）"));
                    }
                    if bucket.count == 0 {
                        text.push_str("\n（无记录）");
                    } else if bucket.count > 1 {
                        text.push_str(&format!("\n共 {} 条记录", bucket.count));
                    }
                    for series in &data.series {
                        if let Some(Some(value)) = series.values.get(idx) {
                            text.push_str(&format!(
                                "\n{}：{:.2}{}",
                                series.def.name, value, series.def.unit
                            ));
                        }
                    }
                    Some(text)
                })
                .grid_color(Color32::from_gray(220))
                .grid_fade(0.9)
                .clamp_grid(true)
                .show_crosshair(true)
                .allow_scroll(false)
                .allow_zoom(true)
                .allow_drag(true)
                .height(plot_h)
                .include_x(0.5)
                .include_x(point_count as f64 + 0.5);
            // 准确率上限定 100；下限取数据最低值往下取整到十位（如 74.5 → 70），刻度更整齐。
            if y_metric == YMetric::AccuracyKeys {
                let lowest = data
                    .series
                    .iter()
                    .flat_map(|s| s.values.iter().flatten())
                    .fold(f64::INFINITY, |a, b| a.min(*b));
                let lower = if lowest.is_finite() {
                    let floored = (lowest / 10.0).floor() * 10.0;
                    // 全部为 100 时留出一格，避免上下限重合。
                    if floored >= 100.0 { 90.0 } else { floored.max(0.0) }
                } else {
                    0.0
                };
                plot = plot.include_y(lower).include_y(100.0);
            }
            plot.show(ui, |plot_ui| {
                if reset_zoom {
                    plot_ui.set_auto_bounds(egui::Vec2b::new(true, true));
                }
                if y_metric == YMetric::Speed && avg_speed > 0.0 {
                    plot_ui.hline(
                        HLine::new(format!("平均 {avg_speed:.1} 字/分"), avg_speed)
                            .color(Color32::from_gray(160))
                            .width(1.0)
                            .style(LineStyle::dashed_dense()),
                    );
                }
                for series in &data.series {
                    // 按连续区间分段绘制；空白桶（None）处断开折线。
                    let mut begin: Option<usize> = None;
                    let mut runs: Vec<(usize, usize)> = Vec::new();
                    for (i, value) in series.values.iter().enumerate() {
                        match (value.is_some(), begin) {
                            (true, None) => begin = Some(i),
                            (false, Some(start)) => {
                                runs.push((start, i));
                                begin = None;
                            }
                            _ => {}
                        }
                    }
                    if let Some(start) = begin {
                        runs.push((start, series.values.len()));
                    }
                    for (run_index, (start, end)) in runs.into_iter().enumerate() {
                        let points: PlotPoints = series.values[start..end]
                            .iter()
                            .enumerate()
                            .filter_map(|(offset, value)| {
                                value.map(|v| [(start + offset + 1) as f64, v])
                            })
                            .collect();
                        // 只有第一段进图例，避免同名分段重复出现在图例里。
                        let name = if run_index == 0 { series.def.name } else { "" };
                        plot_ui.line(
                            Line::new(name, points)
                                .color(series.def.color)
                                .width(line_w)
                                .style(if series.def.dashed {
                                    LineStyle::dashed_dense()
                                } else {
                                    LineStyle::Solid
                                })
                                .fill(0.0)
                                .fill_alpha(fill_alpha),
                        );
                    }
                    let markers: PlotPoints = series
                        .values
                        .iter()
                        .enumerate()
                        .filter_map(|(i, value)| value.map(|v| [(i + 1) as f64, v]))
                        .collect();
                    plot_ui.points(
                        Points::new("", markers)
                            .id((series.def.key, "marker"))
                            .shape(MarkerShape::Circle)
                            .radius(marker_r)
                            .filled(true)
                            .color(series.def.color),
                    );
                }
            })
        })
        .inner;

    // 单击数据点：切到表格视图并高亮对应记录（只认准星标附近，点到图例不会误触）。
    if plot_response.response.clicked() {
        if let Some(pos) = plot_response.response.interact_pointer_pos() {
            let x = plot_response.transform.value_from_position(pos).x;
            let idx = (x.round() as isize - 1)
                .clamp(0, point_count.saturating_sub(1) as isize) as usize;
            let hit = data.series.iter().any(|series| {
                matches!(series.values.get(idx), Some(Some(value)) if plot_response
                    .transform
                    .position_from_point(&egui_plot::PlotPoint::new((idx + 1) as f64, *value))
                    .distance(pos)
                    <= 12.0)
            });
            if hit {
                if let Some(pick) = data.buckets.get(idx).and_then(|bucket| bucket.pick.clone()) {
                    app.history_highlight = Some(pick);
                    app.history_view = HistoryView::Table;
                    app.history_page = 0;
                    app.history_size_set = false;
                }
            }
        }
    }

    // 采样精度与「跳过空白日」放在图表正下方并水平居中，右侧放「重置视图」。
    let g_labels: Vec<&str> = SampleGranularity::ALL.iter().map(|v| v.label()).collect();
    let g_w = combo_width(ui, &g_labels, m);
    let label = "采样精度";
    let skip_label = "跳过空白日";
    let skip_w = ui.spacing().icon_width + m.gap + text_width(ui, skip_label, &m.font);
    let content_w = text_width(ui, label, &m.font)
        + m.gap
        + g_w
        + m.gap
        + skip_w
        + ui.spacing().icon_width
        + 2.0 * m.button_pad.x;
    let left = ((ui.available_width() - content_w) * 0.5).max(0.0);
    ui.horizontal(|ui| {
        ui.add_space(left);
        ui.spacing_mut().item_spacing.x = m.gap;
        ui.label(label);
        egui::ComboBox::from_id_salt("history_sample_granularity")
            .selected_text(app.history_granularity.label())
            .width(g_w)
            .show_ui(ui, |ui| {
                for value in SampleGranularity::ALL {
                    ui.selectable_value(&mut app.history_granularity, value, value.label());
                }
            });
        ui.checkbox(&mut app.history_skip_empty_buckets, skip_label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("重置视图").clicked() {
                app.history_reset_zoom = true;
            }
        });
    });
}

pub fn ui(ctx: &Context, app: &mut TypingApp) {
    // 成绩查询窗口不透明（表格需要实底色），且允许用户拖动缩放。
    let builder = crate::ui::chrome::window_builder(crate::ui::chrome::WindowCfg {
        resizable: true,
        transparent: false,
        ..crate::ui::chrome::WindowCfg::new(
            "成绩查询",
            app.history_window_shown,
            app.always_on_top,
        )
    });

    ctx.show_viewport_immediate(viewport_id(), builder, |ui, _class| {
        let vctx = ui.ctx().clone();
        crate::win_edge::fix_window_top_edge("成绩查询");
        // ESC 关闭本窗口：先取走事件，避免触发主窗口的暂停/最小化热键。
        let esc_close =
            vctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        app.handle_hotkeys(&vctx);
        let mut close_requested = esc_close || vctx.input(|i| i.viewport().close_requested());
        let m = Metrics::from_ui(ui);
        ui.spacing_mut().scroll = crate::ui::typing::thin_scroll_style();
        // 滚动条配色：滑块 #BFC1C9、背景 #E0E0E5。
        ui.visuals_mut().widgets.inactive.bg_fill = SCROLL_HANDLE;
        ui.visuals_mut().widgets.hovered.bg_fill = SCROLL_HANDLE;
        ui.visuals_mut().widgets.active.bg_fill = SCROLL_HANDLE;
        ui.visuals_mut().extreme_bg_color = SCROLL_BG;

        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, OUTER_BG);

        let maximized = vctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let bar = draw_title_bar(
            ui,
            full,
            "成绩查询",
            app.history_records.len(),
            app.history_view,
            app.history_scope,
            maximized,
            &m,
        );
        if let Some(scope) = bar.scope_clicked {
            // 切换数据范围：重新取数、清空筛选、回到第一页，并按当前视图重算窗口尺寸。
            let records = match scope {
                HistoryScope::All => crate::store::history::load_records(),
                HistoryScope::Session => app.session_history_records(),
            };
            app.history_scope = scope;
            app.history_records = records;
            app.history_filters.clear();
            app.history_page = 0;
            app.history_size_set = false;
            vctx.send_viewport_cmd(ViewportCommand::InnerSize(window_size(ui, app, &m)));
        }
        if let Some(view) = bar.view_clicked {
            if view != app.history_view {
                app.history_view = view;
                app.history_size_set = false;
                vctx.send_viewport_cmd(ViewportCommand::InnerSize(window_size(ui, app, &m)));
            }
        }
        // 清理早于选定日期的记录：以文件中的全部记录统计条数，日期默认留空待选。
        if bar.cleanup_clicked && !app.show_cleanup {
            app.cleanup_records = crate::store::history::load_records();
            app.cleanup_before.clear();
            app.show_cleanup = true;
            // 清理窗口由根视口绘制，这里只收到本视口的点击，需额外请求根窗口重绘。
            vctx.request_repaint_of(egui::ViewportId::ROOT);
        }
        // 清理完成后按剩余记录数重设窗口尺寸（统计行高随行数变化）。
        if app.history_resize_pending {
            app.history_resize_pending = false;
            vctx.send_viewport_cmd(ViewportCommand::InnerSize(window_size(ui, app, &m)));
        }
        close_requested |= bar.close_requested;

        // 图表视图首行也要与标题栏保持 CHART_ROW_GAP 的间距；表格视图沿用 0 间距。
        let top_gap = if app.history_view == HistoryView::Chart {
            CHART_ROW_GAP
        } else {
            0.0
        };
        let table_rect = Rect::from_min_max(
            Pos2::new(full.min.x + TABLE_MARGIN_X, full.min.y + bar.height + top_gap),
            Pos2::new(full.max.x - TABLE_MARGIN_X, full.max.y - TABLE_MARGIN_BOTTOM),
        );
        let mut body = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(table_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        // 图表区各行的上下间距固定 5px；表格视图沿用按行高推导的间距。
        let row_gap = if app.history_view == HistoryView::Chart {
            CHART_ROW_GAP
        } else {
            m.gap
        };
        body.spacing_mut().item_spacing = egui::vec2(m.gap, row_gap);

        // 筛选状态长度对齐（各列可选值只在筛选弹窗打开时才统计）。
        if app.history_filters.len() < COLUMNS.len() {
            app.history_filters.resize(COLUMNS.len(), None);
        }

        let mut sort_col = app.history_sort_col;
        let mut sort_asc = app.history_sort_asc;

        // 先按方案 / 模式 / 文件筛选；日期范围只作用于图表。
        let filtered: Vec<&HistoryRecord> = app.history_records.iter().filter(|r| {
            FILTER_COLS.iter().all(|&idx| match &app.history_filters[idx] {
                None => true,
                Some(allowed) => allowed.contains(&(COLUMNS[idx].value)(r, 0).display()),
            })
        }).collect();
        // 表格按表头排序；排序键每条记录只取一次，避免比较时反复格式化（文本列会克隆整串时间）。
        let sort_def = COLUMNS.get(sort_col).unwrap_or(&COLUMNS[0]);
        let mut keyed: Vec<(usize, Cell)> = filtered
            .iter()
            .enumerate()
            .map(|(i, r)| (i, (sort_def.value)(r, 0)))
            .collect();
        keyed.sort_by(|a, b| {
            let ord = a.1.compare(&b.1);
            if sort_asc { ord } else { ord.reverse() }
        });
        let rows: Vec<&HistoryRecord> = keyed.into_iter().map(|(i, _)| filtered[i]).collect();

        if filtered.is_empty() {
            body.label("暂无成绩记录（exe 同级目录下未找到 history.jsonl 或文件为空）");
        } else if app.history_view == HistoryView::Chart {
            // 图表：按日期范围过滤后固定按时间升序（日期从左到右递增）。
            let start_date = app.history_date_preset.start_date();
            let mut chart_rows: Vec<&HistoryRecord> = filtered
                .iter()
                .copied()
                .filter(|r| match start_date.as_deref() {
                    None => true,
                    Some(start) => date_key(&r.time) >= start,
                })
                .collect();
            chart_rows.sort_by(|a, b| a.time.cmp(&b.time));

            if chart_rows.is_empty() {
                body.label("所选日期范围内暂无成绩记录");
                if app.history_date_preset != DatePreset::All
                    && body.button("查看全部记录").clicked()
                {
                    app.history_date_preset = DatePreset::All;
                }
            } else {
                // 统计卡片行在上，Y轴 / 类型 / 筛选工具栏在下。
                draw_chart_summary(&mut body, &chart_rows, &m);
                draw_chart_toolbar(
                    &mut body,
                    &mut app.history_y_metric,
                    &mut app.history_chart_agg,
                    &mut app.history_filters,
                    &app.history_records,
                    &mut app.history_date_preset,
                    &m,
                );
                // 图表数据按输入签名缓存，避免每帧重新分桶、补齐与字符串分配。
                let signature = format!(
                    "{:?}|{:?}|{}|{}|{}|{:?}|{:?}|{:?}|{:?}|{:?}",
                    app.history_scope,
                    app.history_filters,
                    chart_rows.len(),
                    chart_rows.first().map(|r| r.time.as_str()).unwrap_or(""),
                    chart_rows.last().map(|r| r.time.as_str()).unwrap_or(""),
                    app.history_date_preset,
                    app.history_granularity,
                    app.history_skip_empty_buckets,
                    app.history_chart_agg,
                    app.history_y_metric,
                );
                // 切换日期/精度/指标/筛选或数据范围后，自动恢复自适应坐标，
                // 避免上一次手动缩放的视窗残留。
                let zoom_id = body.scope_id().with("history_zoom_signature");
                let prev_signature = body
                    .ctx()
                    .memory(|memory| memory.data.get_temp::<String>(zoom_id));
                if prev_signature.as_deref() != Some(signature.as_str()) {
                    app.history_reset_zoom = true;
                    body.ctx().memory_mut(|memory| {
                        memory.data.insert_temp(zoom_id, signature.clone());
                    });
                }
                let cache_id = body.scope_id().with("history_chart_data");
                let cached = body
                    .ctx()
                    .memory(|memory| memory.data.get_temp::<(String, ChartData)>(cache_id));
                let data = match cached {
                    Some((cached_signature, data)) if cached_signature == signature => data,
                    _ => {
                        let built = build_chart_data(
                            &chart_rows,
                            app.history_y_metric,
                            app.history_granularity,
                            app.history_chart_agg,
                            app.history_skip_empty_buckets,
                        );
                        body.ctx().memory_mut(|memory| {
                            memory.data.insert_temp(cache_id, (signature, built.clone()));
                        });
                        built
                    }
                };
                let y_metric = app.history_y_metric;
                let avg_speed = average_speed(&chart_rows);
                draw_chart(&mut body, app, &data, y_metric, avg_speed, &m);
            }
        } else {
            // 分页显示，避免一次构建上千行导致卡顿。
            let page_count = rows.len().div_ceil(PAGE_SIZE).max(1);
            let page = app.history_page.min(page_count - 1);
            let start = page * PAGE_SIZE;
            let end = (start + PAGE_SIZE).min(rows.len());
            let page_rows = &rows[start..end];
            let widths = column_widths(ui, page_rows, &m);
            let highlight = app.history_highlight.clone();
            let filters = &mut app.history_filters;
            let pager_h = m.row_h + body.spacing().item_spacing.y;
            let table_h = (body.available_height() - pager_h).max(m.row_h);
            // 表格组件内部只支持垂直滚动，外层再套一个水平 ScrollArea 提供横向滚动。
            egui::ScrollArea::horizontal()
                .id_salt("history_hscroll")
                .auto_shrink([false, true])
                .max_height(table_h)
                .show(&mut body, |ui| {
                    let mut table = TableBuilder::new(ui)
                        .striped(true)
                        .resizable(true)
                        .sense(egui::Sense::click())
                        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                        .auto_shrink([false, true])
                        .min_scrolled_height(0.0);
                    for w in widths {
                        table = table.column(
                            Column::initial(w)
                                .at_least(2.0 * m.cell_pad + m.line_h)
                                .resizable(true)
                                .clip(true),
                        );
                    }
                    table
                        .header(m.header_h, |mut header| {
                            for (idx, col) in COLUMNS.iter().enumerate() {
                                header.col(|ui| {
                                    let hh = ui.available_height();
                                    let ww = ui.available_width();
                                    let filterable = is_filterable(idx);
                                    let filter_w = if filterable {
                                        text_width(ui, FILTER_ICON, &m.font) + 2.0 * m.button_pad.x
                                    } else {
                                        0.0
                                    };
                                    let gap = if filterable { m.gap } else { 0.0 };
                                    let sort_w = (ww - filter_w - gap).max(m.line_h);

                                    // 排序按钮铺满除筛选按钮外的整个单元格。
                                    let active = idx == sort_col;
                                    let mark = if active {
                                        if sort_asc { " ▲" } else { " ▼" }
                                    } else {
                                        ""
                                    };
                                    let btn = egui::Button::new(format!("{}{}", col.title, mark))
                                        .frame(false)
                                        .selected(active);
                                    if ui.add_sized(Vec2::new(sort_w, hh), btn).clicked() {
                                        if sort_col == idx {
                                            sort_asc = !sort_asc;
                                        } else {
                                            sort_col = idx;
                                            sort_asc = true;
                                        }
                                    }

                                    // 仅「方案」「文件」列带筛选按钮：下拉勾选出现过的值。
                                    if filterable {
                                        let fresp = ui.add_sized(
                                            Vec2::new(filter_w, hh),
                                            egui::Button::new(FILTER_ICON).frame(false),
                                        );
                                        show_filter_popup(
                                            fresp,
                                            &app.history_records,
                                            idx,
                                            &mut filters[idx],
                                            &m,
                                        );
                                    }
                                });
                            }
                        })
                        .body(|mut body_rows| {
                            for (i, rec) in page_rows.iter().enumerate() {
                                let idx = start + i;
                                body_rows.row(m.row_h, |mut row| {
                                    for col in COLUMNS {
                                        row.col(|ui| {
                                            ui.label((col.value)(rec, idx).display());
                                        });
                                    }
                                    let resp = row.response();
                                    // 从图表点击定位过来的行加一层浅色底（画在内容之上、透明度很低）。
                                    if highlight.as_deref() == Some(row_key(rec).as_str()) {
                                        resp.ctx.layer_painter(resp.layer_id).rect_filled(
                                            resp.rect,
                                            egui::CornerRadius::same(2),
                                            Color32::from_rgba_unmultiplied(0x5E, 0x93, 0xE0, 40),
                                        );
                                    }
                                    // 双击复制整行（Tab 分隔，便于粘贴到 Excel）。
                                    if resp.double_clicked() {
                                        let line = COLUMNS
                                            .iter()
                                            .map(|c| (c.value)(rec, idx).display())
                                            .collect::<Vec<_>>()
                                            .join("\t");
                                        vctx.copy_text(line);
                                    }
                                });
                            }
                        });
                });

            // 底部分页条（数据范围切换已移到标题栏，表格与图表共用）。
            body.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = m.gap;
                if ui
                    .add_enabled(page > 0, egui::Button::new("上一页"))
                    .clicked()
                {
                    app.history_page = page - 1;
                }
                ui.label(format!(
                    "第 {} / {} 页 · 共 {} 条",
                    page + 1,
                    page_count,
                    rows.len()
                ));
                if ui
                    .add_enabled(page + 1 < page_count, egui::Button::new("下一页"))
                    .clicked()
                {
                    app.history_page = page + 1;
                }
            });
        }

        app.history_sort_col = sort_col;
        app.history_sort_asc = sort_asc;

        if !app.history_window_shown {
            app.history_window_shown = true;
            let desired = window_size(ui, app, &m);
            if !app.history_size_set {
                app.history_size_set = true;
                vctx.send_viewport_cmd(ViewportCommand::InnerSize(desired));
            }
            // 打开时与主窗口一样按屏幕居中。
            app.center_sub_window(&vctx, desired);
            if !close_requested {
                vctx.send_viewport_cmd(ViewportCommand::Visible(true));
            }
        }

        if close_requested {
            app.show_history = false;
        }

        // 边缘拖拽手柄（放在最后绘制，交互优先级最高）。
        add_resize_handles(ui, full);
    });
}

/// 清理记录窗口的视口 Id。
fn cleanup_viewport_id() -> ViewportId {
    ViewportId::from_hash_of("typing_trainer_history_cleanup")
}

/// 是否是 YYYY-MM-DD 形式的日期文本（只校验格式）。
fn is_valid_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// 早于 `before` 的记录条数；before 为空时返回 0。
fn count_before(records: &[HistoryRecord], before: &str) -> usize {
    let before = before.trim();
    if before.is_empty() {
        return 0;
    }
    records
        .iter()
        .filter(|r| date_key(&r.time) < before)
        .count()
}

/// 在窗口内留出一圈内边距的内容区。
fn padded_ui(ui: &mut Ui, full: Rect, pad: f32) -> Ui {
    let rect = Rect::from_min_max(
        Pos2::new(full.min.x + pad, full.min.y + pad),
        Pos2::new(full.max.x - pad, full.max.y - pad),
    );
    ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    )
}

/// 清理记录窗口：选择截止日期，下方显示将清理（早于该日期）的记录条数，确认后从 history.jsonl 删除。
pub fn cleanup_ui(ctx: &Context, app: &mut TypingApp) {
    let builder = crate::ui::chrome::window_builder(crate::ui::chrome::WindowCfg::new(
        "清理记录",
        app.cleanup_window_shown,
        app.always_on_top,
    ));

    ctx.show_viewport_immediate(cleanup_viewport_id(), builder, |ui, _class| {
        let vctx = ui.ctx().clone();
        crate::win_edge::fix_window_top_edge("清理记录");
        // ESC 关闭本窗口：先取走事件，避免触发主窗口的暂停/最小化热键。
        let esc_close = vctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        app.handle_hotkeys(&vctx);
        let mut close_requested = esc_close || vctx.input(|i| i.viewport().close_requested());
        let current_size = ui.max_rect().size();
        let gap = ui.spacing().item_spacing.x;
        let full = ui.max_rect();
        crate::ui::chrome::paint_bg(ui, full, crate::ui::chrome::WINDOW_BG);
        let title_h = crate::ui::chrome::draw_title_bar(ui, full, "清理记录", "history_cleanup");
        let body_rect = Rect::from_min_max(
            Pos2::new(full.min.x, full.min.y + title_h),
            full.max,
        );
        let m = Metrics::from_ui(ui);
        let mut content = padded_ui(ui, body_rect, gap);

        {
            let ui = &mut content;
            egui::Grid::new("cleanup_before_grid")
                .num_columns(2)
                .spacing([gap, gap])
                .show(ui, |ui| {
                    ui.label("截止日期");
                    ui.add(
                        egui::TextEdit::singleline(&mut app.cleanup_before)
                            .hint_text("YYYY-MM-DD")
                            .desired_width(m.line_h * 7.0),
                    );
                    ui.end_row();
                });

            let before = app.cleanup_before.trim().to_owned();
            let valid = before.is_empty() || is_valid_date(&before);
            let count = if valid {
                count_before(&app.cleanup_records, &before)
            } else {
                0
            };

            ui.add_space(gap);
            let text = if !valid {
                "日期格式应为 YYYY-MM-DD".to_owned()
            } else if before.is_empty() {
                "请选择清理的截止日期".to_owned()
            } else {
                format!("将清理 {count} 条记录")
            };
            ui.label(text);
            ui.add_space(gap);
            ui.label(
                egui::RichText::new("清理后仅保留该日期及以后的记录")
                    .small()
                    .color(Color32::from_gray(120)),
            );

            let content_w = ui.min_rect().width();
            ui.add_space(gap);
            ui.allocate_ui_with_layout(
                Vec2::new(content_w, ui.spacing().interact_size.y),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    if ui
                        .add_enabled(count > 0, egui::Button::new(format!("清理 {count} 条")))
                        .clicked()
                    {
                        match crate::store::history::delete_before(&before) {
                            Ok(_) => {
                                // 重新取数：全部记录从文件重读；当前记录不受文件删除影响。
                                if app.history_scope == HistoryScope::All {
                                    app.history_records = crate::store::history::load_records();
                                }
                                app.history_filters.clear();
                                app.history_page = 0;
                                app.history_resize_pending = true;
                                vctx.request_repaint_of(viewport_id());
                                vctx.request_repaint_of(egui::ViewportId::ROOT);
                                close_requested = true;
                            }
                            Err(e) => eprintln!("[history] 清理 history.jsonl 失败: {}", e),
                        }
                    }
                    if ui.button("取消").clicked() {
                        close_requested = true;
                    }
                },
            );

            let used = ui.min_rect().size();
            let desired = Vec2::new(used.x + 2.0 * gap, title_h + used.y + 2.0 * gap);
            if (current_size - desired).length() > 0.5 {
                vctx.send_viewport_cmd(ViewportCommand::InnerSize(desired));
                vctx.request_repaint();
            }
            if !app.cleanup_window_shown {
                app.cleanup_window_shown = true;
                // 首次打开时与主窗口一样按屏幕居中。
                app.center_sub_window(&vctx, desired);
                if !close_requested {
                    vctx.send_viewport_cmd(ViewportCommand::Visible(true));
                }
            }
        }

        if close_requested {
            app.show_cleanup = false;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_column_is_filterable() {
        assert_eq!(COLUMNS[3].title, "模式");
        assert!(is_filterable(3), "模式列应带筛选按钮");
    }

    #[test]
    fn date_range_validation() {
        assert!(is_valid_date("2026-12-22"));
        assert!(!is_valid_date("2026-12-2"));
        assert!(!is_valid_date("2026/12/22"));
        assert!(!is_valid_date("abcdefghij"));
        assert!(!is_valid_date(""));
    }

    #[test]
    fn count_before_excludes_selected_date() {
        let mut m = crate::model::SessionMetrics::default();
        m.speed = 1.0;
        let lines = [
            crate::store::history::format_line(
                "2026-12-18 10:00:00",
                crate::dict::WubiScheme::Wubi86,
                "a.txt",
                1,
                &m,
            ),
            crate::store::history::format_line(
                "2026-12-19 10:00:00",
                crate::dict::WubiScheme::Wubi86,
                "a.txt",
                1,
                &m,
            ),
            crate::store::history::format_line(
                "2026-12-20 10:00:00",
                crate::dict::WubiScheme::Wubi86,
                "a.txt",
                1,
                &m,
            ),
        ];
        let recs: Vec<HistoryRecord> = lines
            .iter()
            .map(|line| crate::store::history::parse_line(line).unwrap())
            .collect();
        // 只统计早于截止日期的记录，截止日期当天保留。
        assert_eq!(count_before(&recs, "2026-12-20"), 2);
        assert_eq!(count_before(&recs, "2026-12-18"), 0);
        assert_eq!(count_before(&recs, "2026-12-21"), 3);
        assert_eq!(count_before(&recs, ""), 0);
    }

    #[test]
    fn file_stem_strips_extension() {
        assert_eq!(file_stem("常用单字前五百.txt"), "常用单字前五百");
        assert_eq!(file_stem("我的文章"), "我的文章");
        assert_eq!(file_stem("a.b.txt"), "a.b");
    }

    #[test]
    fn cell_compare_uses_numeric_order() {
        assert_eq!(Cell::Int(100).compare(&Cell::Int(20)), Ordering::Greater);
        assert_eq!(Cell::Num(9.5).compare(&Cell::Num(10.0)), Ordering::Less);
        assert_eq!(Cell::Text("a".into()).compare(&Cell::Text("b".into())), Ordering::Less);
    }

    #[test]
    fn distinct_values_are_sorted_and_unique() {
        let mut m = crate::model::SessionMetrics::default();
        m.speed = 1.0;
        let r1 = crate::store::history::format_line(
            "2026-12-19 10:00:00",
            crate::dict::WubiScheme::Wubi86,
            "a.txt",
            1,
            &m,
        );
        let r2 = crate::store::history::format_line(
            "2026-12-19 11:00:00",
            crate::dict::WubiScheme::Wubi86,
            "b.txt",
            1,
            &m,
        );
        let recs: Vec<HistoryRecord> = [r1, r2]
            .iter()
            .map(|line| crate::store::history::parse_line(line).unwrap())
            .collect();
        let values = distinct_values(&COLUMNS[4], &recs);
        assert_eq!(values, vec!["a".to_owned(), "b".to_owned()]);
    }

    #[test]
    fn chart_data_buckets_and_aggregates() {
        let mut m1 = crate::model::SessionMetrics::default();
        m1.speed = 60.0;
        m1.accuracy = 90.0;
        let mut m2 = crate::model::SessionMetrics::default();
        m2.speed = 80.0;
        m2.accuracy = 100.0;
        let lines = [
            crate::store::history::format_line(
                "2026-12-19 10:00:00",
                crate::dict::WubiScheme::Wubi86,
                "a.txt",
                1,
                &m1,
            ),
            crate::store::history::format_line(
                "2026-12-19 11:00:00",
                crate::dict::WubiScheme::Wubi86,
                "b.txt",
                2,
                &m2,
            ),
            crate::store::history::format_line(
                "2026-12-20 09:00:00",
                crate::dict::WubiScheme::Wubi86,
                "c.txt",
                3,
                &m2,
            ),
        ];
        let recs: Vec<HistoryRecord> = lines
            .iter()
            .map(|line| crate::store::history::parse_line(line).unwrap())
            .collect();
        let refs: Vec<&HistoryRecord> = recs.iter().collect();

        // 按天：同一天两条先按“平均”汇总，再与次日各成一个采样点。
        let by_day = build_chart_data(
            &refs,
            YMetric::Speed,
            SampleGranularity::Day,
            ChartAgg::Avg,
            false,
        );
        let labels: Vec<&str> = by_day.buckets.iter().map(|b| b.label.as_str()).collect();
        assert_eq!(labels, vec!["12-19", "12-20"]);
        assert_eq!(by_day.series.len(), 1);
        assert_eq!(by_day.series[0].values, vec![Some(70.0), Some(80.0)]);

        let fastest = build_chart_data(
            &refs,
            YMetric::Speed,
            SampleGranularity::Day,
            ChartAgg::Fastest,
            false,
        );
        assert_eq!(fastest.series[0].values, vec![Some(80.0), Some(80.0)]);

        // 采样精度“次”：每条记录一个点，标签带月日时分（跨天，不省略日期）。
        let per_record = build_chart_data(
            &refs,
            YMetric::AccuracyKeys,
            SampleGranularity::Record,
            ChartAgg::Avg,
            false,
        );
        assert_eq!(per_record.buckets[0].label, "12-19 10:00");
        assert_eq!(per_record.series.len(), 2);
        assert_eq!(per_record.series[0].values.len(), 3);
        assert!(per_record.buckets.iter().all(|b| b.count == 1));
    }

    #[test]
    fn chart_data_skip_empty_buckets_connects_sparse_days() {
        let mut m = crate::model::SessionMetrics::default();
        m.speed = 60.0;
        m.accuracy = 100.0;
        let lines = [
            crate::store::history::format_line(
                "2026-12-23 10:00:00",
                crate::dict::WubiScheme::Wubi86,
                "a.txt",
                1,
                &m,
            ),
            crate::store::history::format_line(
                "2026-12-25 10:00:00",
                crate::dict::WubiScheme::Wubi86,
                "b.txt",
                1,
                &m,
            ),
        ];
        let recs: Vec<HistoryRecord> = lines
            .iter()
            .map(|line| crate::store::history::parse_line(line).unwrap())
            .collect();
        let refs: Vec<&HistoryRecord> = recs.iter().collect();

        // 默认补齐空白日，12-24 为 None 使折线断开。
        let filled = build_chart_data(
            &refs,
            YMetric::Speed,
            SampleGranularity::Day,
            ChartAgg::Avg,
            false,
        );
        assert_eq!(filled.series[0].values, vec![Some(60.0), None, Some(60.0)]);
        assert!(filled.buckets.iter().all(|b| b.gap_note.is_none()));

        // 跳过空白日：两个有数据的日期直接相邻，折线可连；悬停注明跨越天数。
        let skipped = build_chart_data(
            &refs,
            YMetric::Speed,
            SampleGranularity::Day,
            ChartAgg::Avg,
            true,
        );
        assert_eq!(skipped.buckets.len(), 2);
        assert_eq!(skipped.series[0].values, vec![Some(60.0), Some(60.0)]);
        assert_eq!(skipped.buckets[0].gap_note, None);
        assert_eq!(skipped.buckets[1].gap_note.as_deref(), Some("跳过 1 天"));
    }

    #[test]
    fn chart_key_accuracy_weighted_by_key_count_and_skips_none() {
        let records = vec![
            HistoryRecord {
                time: "2026-12-19 10:00:00".to_owned(),
                correct_count: 10,
                key_count: 20,
                accuracy: 100.0,
                key_accuracy: Some(100.0),
                ..Default::default()
            },
            HistoryRecord {
                time: "2026-12-19 11:00:00".to_owned(),
                correct_count: 10,
                key_count: 60,
                accuracy: 100.0,
                key_accuracy: Some(80.0),
                ..Default::default()
            },
            // 零按键（如粘贴上屏）：键准无数据，不应按 0% 拉低曲线。
            HistoryRecord {
                time: "2026-12-20 10:00:00".to_owned(),
                correct_count: 10,
                key_count: 0,
                accuracy: 100.0,
                key_accuracy: None,
                ..Default::default()
            },
        ];
        let refs: Vec<&HistoryRecord> = records.iter().collect();
        let data = build_chart_data(
            &refs,
            YMetric::AccuracyKeys,
            SampleGranularity::Day,
            ChartAgg::Avg,
            false,
        );
        assert_eq!(data.series[1].def.key, "key_accuracy");
        // (20*100 + 60*80) / 80 = 85；若按字数加权会得到 90。
        assert_eq!(data.series[1].values, vec![Some(85.0), None]);
        // 准确率仍按字数加权。
        assert_eq!(data.series[0].values, vec![Some(100.0), Some(100.0)]);

        assert_eq!(Cell::Empty.display(), "—");
        assert_eq!(Cell::Empty.compare(&Cell::Num(0.0)), Ordering::Less);
        assert_eq!(Cell::Num(80.0).compare(&Cell::Empty), Ordering::Greater);
    }

    #[test]
    fn bucket_sequence_fills_missing_days() {
        let days = bucket_sequence("2026-12-19", "2026-12-22", SampleGranularity::Day);
        assert_eq!(days.len(), 4);
        assert_eq!(days[1].0, "2026-12-20");
        assert_eq!(days[1].1, "12-20");
        let hours = bucket_sequence("2026-12-19 23", "2026-12-20 01", SampleGranularity::Hour);
        assert_eq!(hours.len(), 3);
        assert_eq!(hours[2].0, "2026-12-20 01");
    }

    #[test]
    fn average_speed_stays_within_record_range() {
        // 两条记录 speed 60/3s、80/1s，用时加权平均 = 65，落在 [60,80] 内。
        let records = vec![
            HistoryRecord {
                speed: 60.0,
                seconds: 3.0,
                correct_count: 3,
                ..Default::default()
            },
            HistoryRecord {
                speed: 80.0,
                seconds: 1.0,
                correct_count: 4,
                ..Default::default()
            },
        ];
        let refs: Vec<&HistoryRecord> = records.iter().collect();
        assert_eq!(average_speed(&refs), 65.0);
        // 即使字段间不自洽（speed 与 correct/seconds 不匹配），参考线也不会越界。
        assert!(average_speed(&refs) >= 60.0 && average_speed(&refs) <= 80.0);
    }

    #[test]
    fn fastest_respects_metric_direction() {
        // 速度类指标越大越快；码长越小越快。
        let weights = [1.0, 1.0];
        assert_eq!(ChartAgg::Fastest.combine(&[3.0, 4.0], &weights, true), 4.0);
        assert_eq!(ChartAgg::Fastest.combine(&[3.0, 4.0], &weights, false), 3.0);
        assert_eq!(ChartAgg::Slowest.combine(&[3.0, 4.0], &weights, false), 4.0);
        // 平均按权重加权：3*1 + 7*3 = 24 / 4 = 6。
        assert_eq!(ChartAgg::Avg.combine(&[3.0, 7.0], &[1.0, 3.0], true), 6.0);
    }

    #[test]
    fn civil_days_round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        for (y, m, d) in [(1970, 1, 1), (2000, 2, 29), (1999, 12, 31), (2026, 12, 25)] {
            assert_eq!(civil_from_days(days_from_civil(y, m, d)), (y, m, d));
        }
    }

    #[test]
    fn date_presets_cover_expected_ranges() {
        let today = date_key(&crate::store::history::now_string()).to_owned();
        assert_eq!(
            DatePreset::Today.start_date().as_deref(),
            Some(today.as_str())
        );
        assert!(DatePreset::All.start_date().is_none());
        assert!(DatePreset::LastYear.start_date().unwrap() > date_from_days(days_from_civil(2000, 1, 1)));
    }

    #[test]
    fn buckets_group_by_hour_day_week_month() {
        // 2026-12-21 是周一。
        let time = "2026-12-21 09:30:00";
        assert_eq!(bucket_of(time, SampleGranularity::Hour).0, "2026-12-21 09");
        assert_eq!(bucket_of(time, SampleGranularity::Day).1, "12-21");
        assert_eq!(bucket_of(time, SampleGranularity::Week).0, "2026-12-21");
        assert_eq!(bucket_of(time, SampleGranularity::Month).0, "2026-12");
    }
}
