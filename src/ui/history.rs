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
    Bar, BarChart, HoverPosition, Legend, Line, MarkerShape, Plot, PlotPoints, Points,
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
/// 只有「方案」「文件」两列带筛选按钮（对应 COLUMNS 下标）。
const FILTER_COLS: &[usize] = &[2, 3];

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
    value: fn(&HistoryRecord) -> f64,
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
                value: |r| r.speed,
            }],
            Self::AccuracyKeys => vec![
                MetricSeries {
                    key: "accuracy",
                    name: "准确率",
                    unit: "%",
                    color: Color32::from_rgb(0xD0, 0x60, 0x20),
                    value: |r| r.accuracy,
                },
                MetricSeries {
                    key: "key_accuracy",
                    name: "键准确率",
                    unit: "%",
                    color: Color32::from_rgb(0x80, 0x45, 0xB0),
                    value: |r| r.key_accuracy,
                },
            ],
            Self::WordCount => vec![MetricSeries {
                key: "word_count",
                name: "练习字数",
                unit: "字",
                color: Color32::from_rgb(0x2E, 0x8B, 0x57),
                value: |r| r.char_count as f64,
            }],
            Self::CodeLength => vec![
                MetricSeries {
                    key: "code_length",
                    name: "码长",
                    unit: "码",
                    color: Color32::from_rgb(0x0E, 0x8C, 0x9A),
                    value: |r| r.code_length,
                },
                MetricSeries {
                    key: "theory_code_length",
                    name: "理论码长",
                    unit: "码",
                    color: Color32::from_rgb(0x78, 0x7E, 0x8C),
                    value: |r| r.theory_code_length,
                },
            ],
        }
    }
}

/// X 轴模式：按记录序号或按每条记录的日期显示。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XMode {
    PerRecord,
    ByDate,
}

impl XMode {
    const ALL: [Self; 2] = [Self::PerRecord, Self::ByDate];

    fn label(self) -> &'static str {
        match self {
            Self::PerRecord => "每次",
            Self::ByDate => "日期区间",
        }
    }
}

/// 图表类型：折线或堆叠条形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartKind {
    Line,
    Bar,
}

impl ChartKind {
    const ALL: [Self; 2] = [Self::Line, Self::Bar];

    fn label(self) -> &'static str {
        match self {
            Self::Line => "折线图",
            Self::Bar => "条形图",
        }
    }
}

/// 单元格值：文本按字典序，整数/浮点按数值排序。
enum Cell {
    Text(String),
    Int(u64),
    Num(f64),
}

impl Cell {
    fn display(&self) -> String {
        match self {
            Cell::Text(s) => s.clone(),
            Cell::Int(n) => n.to_string(),
            Cell::Num(n) => format!("{n:.2}"),
        }
    }

    fn compare(&self, other: &Cell) -> Ordering {
        match (self, other) {
            (Cell::Text(a), Cell::Text(b)) => a.cmp(b),
            (Cell::Int(a), Cell::Int(b)) => a.cmp(b),
            (Cell::Num(a), Cell::Num(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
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
    ColumnDef { title: "修正", value: |r, _| Cell::Int(r.corrections as u64) },
    ColumnDef { title: "退格", value: |r, _| Cell::Int(r.backspaces as u64) },
    ColumnDef { title: "重复选", value: |r, _| Cell::Int(r.repeat_selects as u64) },
    ColumnDef { title: "总键数", value: |r, _| Cell::Int(r.key_count as u64) },
    ColumnDef { title: "准确率(%)", value: |r, _| Cell::Num(r.accuracy) },
    ColumnDef { title: "键准确率(%)", value: |r, _| Cell::Num(r.key_accuracy) },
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
    // 与绘制顺序保持一致：工具栏 → 分隔线 → 统计卡片 → 图表区 → X 轴切换行。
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
    values: &[String],
    allowed: &mut Option<Vec<String>>,
    m: &Metrics,
) {
    egui::Popup::menu(&resp).show(|ui| {
        let max_vw = values
            .iter()
            .map(|s| text_width(ui, s, &m.font))
            .fold(0.0_f32, f32::max);
        ui.set_min_width((max_vw + m.icon_w + 2.0 * m.button_pad.x).max(m.line_h * 8.0));
        if ui.button("全选").clicked() {
            *allowed = None;
        }
        ui.separator();
        for value in values {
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

/// 日期区间筛选按钮文字：空字符串表示该端不限。
fn date_range_label(from: &str, to: &str) -> String {
    let from = from.trim();
    let to = to.trim();
    match (from.is_empty(), to.is_empty()) {
        (true, true) => "日期：全部".to_owned(),
        (false, true) => format!("日期：{from} 起"),
        (true, false) => format!("日期：至 {to}"),
        (false, false) => format!("日期：{from} ~ {to}"),
    }
}

/// 日期区间筛选弹窗：两个输入框（YYYY-MM-DD），留空表示不限。
/// 用 CloseOnClickOutside：点输入框编辑时不会把弹窗关掉。
fn show_date_range_popup(resp: egui::Response, from: &mut String, to: &mut String, m: &Metrics) {
    egui::Popup::menu(&resp)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(m.line_h * 12.0);
            for (label, value) in [("起始", &mut *from), ("结束", &mut *to)] {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = m.gap;
                    ui.label(label);
                    ui.add(
                        egui::TextEdit::singleline(value)
                            .hint_text("YYYY-MM-DD")
                            .desired_width(m.line_h * 7.0),
                    );
                });
            }
            ui.separator();
            if ui.button("清除").clicked() {
                from.clear();
                to.clear();
            }
        });
}

/// 工具栏筛选按钮文字：直接反映当前筛选状态。
fn filter_button_label(
    idx: usize,
    filters: &[Option<Vec<String>>],
    distinct: &[Vec<String>],
) -> String {
    let title = COLUMNS[idx].title;
    match &filters[idx] {
        None => format!("{title}：全部"),
        Some(set) if set.len() == distinct[idx].len() => format!("{title}：全部"),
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

/// 图表区顶部工具栏：Y 轴 / 类型下拉 + 方案 / 文件筛选。
/// X 轴切换放在图表下方（替代原来的轴名），这里不再显示。
fn draw_chart_toolbar(
    ui: &mut Ui,
    y_metric: &mut YMetric,
    chart_kind: &mut ChartKind,
    filters: &mut [Option<Vec<String>>],
    distinct: &[Vec<String>],
    date_from: &mut String,
    date_to: &mut String,
    m: &Metrics,
) {
    // 分隔线放在工具栏上方，与统计行隔开。
    ui.separator();
    let y_labels: Vec<&str> = YMetric::ALL.iter().map(|v| v.label()).collect();
    let kind_labels: Vec<&str> = ChartKind::ALL.iter().map(|v| v.label()).collect();
    let y_w = combo_width(ui, &y_labels, m);
    let kind_w = combo_width(ui, &kind_labels, m);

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
            let label = filter_button_label(idx, filters, distinct);
            let w = text_width(ui, &label, &m.font) + 2.0 * m.button_pad.x;
            let resp = ui.add_sized(Vec2::new(w, m.row_h), egui::Button::new(label));
            show_filter_popup(resp, &distinct[idx], &mut filters[idx], m);
        }

        // 日期区间筛选放在“方案 / 文件”右侧。
        let label = date_range_label(date_from, date_to);
        let w = text_width(ui, &label, &m.font) + 2.0 * m.button_pad.x;
        let resp = ui.add_sized(Vec2::new(w, m.row_h), egui::Button::new(label));
        show_date_range_popup(resp, date_from, date_to, m);

        // “类型”下拉放到本行最右侧。
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::ComboBox::from_id_salt("history_chart_kind")
                .selected_text(chart_kind.label())
                .width(kind_w)
                .show_ui(ui, |ui| {
                    for value in ChartKind::ALL {
                        ui.selectable_value(chart_kind, value, value.label());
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

/// X 轴刻度只显示月日。
fn short_date(date: &str) -> &str {
    date.get(5..10).unwrap_or(date)
}

#[derive(Debug, Clone)]
struct ChartSeries {
    def: MetricSeries,
    values: Vec<f64>,
}

#[derive(Debug, Clone)]
struct ChartData {
    labels: Vec<String>,
    series: Vec<ChartSeries>,
}

/// 按 X 轴模式整理绘图数据；日期模式仅把 X 轴标签换成日期，不做聚合平均。
fn build_chart_data(
    records: &[&HistoryRecord],
    y_metric: YMetric,
    x_mode: XMode,
) -> ChartData {
    let defs = y_metric.series();
    let labels = match x_mode {
        XMode::PerRecord => (1..=records.len()).map(|i| format!("第{i}次")).collect(),
        XMode::ByDate => records.iter().map(|r| date_key(&r.time).to_owned()).collect(),
    };
    let series = defs
        .into_iter()
        .map(|def| ChartSeries {
            def,
            values: records.iter().map(|r| (def.value)(r)).collect(),
        })
        .collect();
    ChartData { labels, series }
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

/// 顶部统计摘要：让数据点较少时仍有足够信息密度。
fn draw_chart_summary(ui: &mut Ui, records: &[&HistoryRecord], m: &Metrics) {
    let divisor = records.len().max(1) as f64;
    let avg_speed = records.iter().map(|r| r.speed).sum::<f64>() / divisor;
    let max_speed = records.iter().map(|r| r.speed).fold(0.0_f64, f64::max);
    let avg_accuracy = records.iter().map(|r| r.accuracy).sum::<f64>() / divisor;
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

/// 构造一条柱状序列；双指标时第二根柱通过 stack_on 堆叠在第一根上。
fn make_bar_chart(series: &ChartSeries, labels: &[String], bar_width: f64) -> BarChart {
    let bars: Vec<Bar> = series
        .values
        .iter()
        .enumerate()
        .map(|(i, value)| {
            let label = labels.get(i).map(String::as_str).unwrap_or("");
            Bar::new((i + 1) as f64, *value)
                .name(format!("{label}：{value:.2}{}", series.def.unit))
                .fill(series.def.color.linear_multiply(0.72))
                .stroke(Stroke::new(1.0, series.def.color))
                .width(bar_width)
        })
        .collect();
    BarChart::new(series.def.name, bars)
        .id((series.def.key, "bar"))
        .color(series.def.color)
        .width(bar_width)
        .vertical()
}

/// 按当前轴 / 类型设置绘制成绩图表。
fn draw_chart(
    ui: &mut Ui,
    records: &[&HistoryRecord],
    y_metric: YMetric,
    x_mode: &mut XMode,
    chart_kind: ChartKind,
    m: &Metrics,
) {
    // 行间距由调用方统一设为 CHART_ROW_GAP；统计行已由调用方画在工具栏上方。
    let by_date = *x_mode == XMode::ByDate;
    let data = build_chart_data(records, y_metric, *x_mode);
    let point_count = data.labels.len();
    // 图表下方要放 X 轴切换行：高度吃掉统计行与轴切换行以外的剩余空间。
    let axis_row_h = ui.spacing().interact_size.y;
    let plot_h = (ui.available_height() - m.pad * 2.0 - axis_row_h - CHART_ROW_GAP)
        .max(m.line_h * 14.0);
    let line_w = (m.line_h * 0.11).clamp(1.5, 2.5);
    let marker_r = (m.line_h * 0.18).clamp(2.5, 4.0);
    let bar_w = 0.72_f64;

    let frame = egui::Frame::new()
        .fill(Color32::from_gray(250))
        .stroke(Stroke::new(1.0, Color32::from_gray(220)))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(
            (m.pad.round() as i8).max(1),
            (m.pad.round() as i8).max(1),
        ));
    frame.show(ui, |ui| {
        Plot::new("history_chart")
            .legend(
                Legend::default()
                    .position(egui_plot::Corner::RightTop)
                    .title(y_metric.label()),
            )
            .y_axis_label(y_metric.unit())
            .x_axis_formatter(|mark, _| {
                let idx = (mark.value.round() as isize - 1).max(0) as usize;
                match data.labels.get(idx) {
                    Some(label) if by_date => short_date(label).to_owned(),
                    Some(_) => format!("{}", idx + 1),
                    None => format!("{}", mark.value.round() as i64),
                }
            })
            .y_axis_formatter(move |mark, _| format!("{}{}", mark.value.round() as i64, y_metric.unit()))
            .label_formatter(|pos| {
                let position = match pos {
                    HoverPosition::NearDataPoint { position, .. } => position,
                    HoverPosition::Elsewhere { position } => position,
                };
                let idx = (position.x.round() as isize - 1).max(0) as usize;
                if idx >= data.labels.len() {
                    return None;
                }
                let mut text = data.labels[idx].clone();
                for series in &data.series {
                    if let Some(value) = series.values.get(idx) {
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
            .height(plot_h)
            .include_x(0.5)
            .include_x(point_count as f64 + 0.5)
            .include_y(0.0)
            .show(ui, |plot_ui| match chart_kind {
                ChartKind::Line => {
                    for series in &data.series {
                        let line_points: PlotPoints = series
                            .values
                            .iter()
                            .enumerate()
                            .map(|(i, value)| [(i + 1) as f64, *value])
                            .collect();
                        let marker_points: PlotPoints = series
                            .values
                            .iter()
                            .enumerate()
                            .map(|(i, value)| [(i + 1) as f64, *value])
                            .collect();
                        plot_ui.line(
                            Line::new(series.def.name, line_points)
                                .color(series.def.color)
                                .width(line_w)
                                .fill(0.0)
                                .fill_alpha(0.10),
                        );
                        plot_ui.points(
                            Points::new("", marker_points)
                                .id((series.def.key, "marker"))
                                .shape(MarkerShape::Circle)
                                .radius(marker_r)
                                .filled(true)
                                .color(series.def.color),
                        );
                    }
                }
                ChartKind::Bar => match data.series.as_slice() {
                    [first, second] => {
                        let first_chart = make_bar_chart(first, &data.labels, bar_w);
                        let second_chart =
                            make_bar_chart(second, &data.labels, bar_w).stack_on(&[&first_chart]);
                        plot_ui.bar_chart(first_chart);
                        plot_ui.bar_chart(second_chart);
                    }
                    [only] => plot_ui.bar_chart(make_bar_chart(only, &data.labels, bar_w)),
                    _ => {}
                },
            });
    });

    // X 轴切换放在图表正下方并水平居中，替代原来的“记录序号”轴名。
    let x_labels: Vec<&str> = XMode::ALL.iter().map(|v| v.label()).collect();
    let x_w = combo_width(ui, &x_labels, m);
    let label = "X轴";
    let content_w = text_width(ui, label, &m.font)
        + m.gap
        + x_w
        + ui.spacing().icon_width
        + 2.0 * m.button_pad.x;
    let left = ((ui.available_width() - content_w) * 0.5).max(0.0);
    ui.horizontal(|ui| {
        ui.add_space(left);
        ui.spacing_mut().item_spacing.x = m.gap;
        ui.label(label);
        egui::ComboBox::from_id_salt("history_x_mode")
            .selected_text(x_mode.label())
            .width(x_w)
            .show_ui(ui, |ui| {
                for value in XMode::ALL {
                    ui.selectable_value(x_mode, value, value.label());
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
        let desired = if app.history_view == HistoryView::Chart {
            chart_desired_size(ui, &m)
        } else {
            desired_size(ui, &app.history_records, &m)
        };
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
            let new_size = if app.history_view == HistoryView::Chart {
                chart_desired_size(ui, &m)
            } else {
                desired_size(ui, &app.history_records, &m)
            };
            vctx.send_viewport_cmd(ViewportCommand::InnerSize(new_size));
        }
        if let Some(view) = bar.view_clicked {
            if view != app.history_view {
                app.history_view = view;
                let new_size = if app.history_view == HistoryView::Chart {
                    chart_desired_size(ui, &m)
                } else {
                    desired_size(ui, &app.history_records, &m)
                };
                app.history_size_set = false;
                vctx.send_viewport_cmd(ViewportCommand::InnerSize(new_size));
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
            vctx.send_viewport_cmd(ViewportCommand::InnerSize(desired));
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

        // 筛选状态长度对齐，并收集各列可选值（基于全部记录）。
        if app.history_filters.len() < COLUMNS.len() {
            app.history_filters.resize(COLUMNS.len(), None);
        }
        let distinct: Vec<Vec<String>> = COLUMNS
            .iter()
            .map(|c| distinct_values(c, &app.history_records))
            .collect();

        let mut sort_col = app.history_sort_col;
        let mut sort_asc = app.history_sort_asc;

        // 先算出行数据：图表视图的统计卡片行要画在工具栏上方。
        let date_from = app.history_date_from.trim().to_owned();
        let date_to = app.history_date_to.trim().to_owned();
        let mut rows: Vec<&HistoryRecord> = app.history_records.iter().filter(|r| {
            let date = date_key(&r.time);
            (date_from.is_empty() || date >= date_from.as_str())
                && (date_to.is_empty() || date <= date_to.as_str())
                && FILTER_COLS.iter().all(|&idx| match &app.history_filters[idx] {
                    None => true,
                    Some(allowed) => allowed.contains(&(COLUMNS[idx].value)(r, 0).display()),
                })
        }).collect();
        let sort_def = COLUMNS.get(sort_col).unwrap_or(&COLUMNS[0]);
        rows.sort_by(|a, b| {
            let ord = (sort_def.value)(a, 0).compare(&(sort_def.value)(b, 0));
            if sort_asc { ord } else { ord.reverse() }
        });

        // 图表视图：统计卡片行在上，Y轴 / 类型 / 筛选工具栏在下。
        if app.history_view == HistoryView::Chart && !rows.is_empty() {
            draw_chart_summary(&mut body, &rows, &m);
            draw_chart_toolbar(
                &mut body,
                &mut app.history_y_metric,
                &mut app.history_chart_kind,
                &mut app.history_filters,
                &distinct,
                &mut app.history_date_from,
                &mut app.history_date_to,
                &m,
            );
        }

        if rows.is_empty() {
            body.label("暂无成绩记录（exe 同级目录下未找到 history.jsonl 或文件为空）");
        } else if app.history_view == HistoryView::Chart {
            draw_chart(
                &mut body,
                &rows,
                app.history_y_metric,
                &mut app.history_x_mode,
                app.history_chart_kind,
                &m,
            );
        } else {
            // 分页显示，避免一次构建上千行导致卡顿。
            let page_count = rows.len().div_ceil(PAGE_SIZE).max(1);
            let page = app.history_page.min(page_count - 1);
            let start = page * PAGE_SIZE;
            let end = (start + PAGE_SIZE).min(rows.len());
            let page_rows = &rows[start..end];
            let widths = column_widths(ui, page_rows, &m);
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
                                            &distinct[idx],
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
                                    // 双击复制整行（Tab 分隔，便于粘贴到 Excel）。
                                    if row.response().double_clicked() {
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
            .map(|line| serde_json::from_str(line).unwrap())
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
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let values = distinct_values(&COLUMNS[3], &recs);
        assert_eq!(values, vec!["a".to_owned(), "b".to_owned()]);
    }

    #[test]
    fn chart_data_by_date_keeps_raw_values() {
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
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let refs: Vec<&HistoryRecord> = recs.iter().collect();

        let by_date = build_chart_data(&refs, YMetric::Speed, XMode::ByDate);
        assert_eq!(
            by_date.labels,
            vec![
                "2026-12-19".to_owned(),
                "2026-12-19".to_owned(),
                "2026-12-20".to_owned()
            ]
        );
        assert_eq!(by_date.series.len(), 1);
        assert_eq!(by_date.series[0].values, vec![60.0, 80.0, 80.0]);

        let per_record = build_chart_data(&refs, YMetric::AccuracyKeys, XMode::PerRecord);
        assert_eq!(
            per_record.labels,
            vec!["第1次".to_owned(), "第2次".to_owned(), "第3次".to_owned()]
        );
        assert_eq!(per_record.series.len(), 2);
        assert_eq!(per_record.series[0].values.len(), 3);
    }
}
