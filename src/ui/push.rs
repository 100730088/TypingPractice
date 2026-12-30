//! 发文独立窗口（参考原版布局）：
//! 左侧为剪切板 + 文章/ 目录文件列表（带搜索框与双向滚动），右侧可编辑文本区，
//! 下方为字数统计、换段条件行与操作按钮。
//! 使用自绘标题栏（无系统边框），与主窗口风格一致。

use eframe::egui::{
    self, Align, Align2, Color32, Context, CornerRadius, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2, ViewportCommand, ViewportId,
};

use crate::app::{StartKind, TypingApp};
use crate::dict::WubiScheme;
use crate::model::{ConditionJoin, ConditionMetric, ElseAction, Mode};

/// 发文窗口的视口 Id（独立于主窗口）。
fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("typing_trainer_push")
}

/// 符号（标点）处理下拉选项：1/2 由 typeset-rs 按语言转换中英文标点。
pub const SYMBOL_MODES: [&str; 4] = ["不处理", "转中文", "转英文", "去除"];
/// 换行处理下拉选项。
pub const NEWLINE_MODES: [&str; 3] = ["不处理", "去重复", "去除"];
/// 英文（字母）全半角下拉选项。
pub const LETTER_MODES: [&str; 3] = ["不处理", "转全角", "转半角"];
/// 数字全半角下拉选项。
pub const DIGIT_MODES: [&str; 3] = ["不处理", "转全角", "转半角"];
/// 空格处理下拉选项。
pub const SPACE_MODES: [&str; 4] = ["不处理", "转全角", "转半角", "去除"];

use crate::ui::chrome::{text_width, OUTER_BG};
const SEARCH_BG: Color32 = Color32::from_rgb(0xF4, 0xF4, 0xF4);
const PANEL_BG: Color32 = Color32::from_rgb(0xEB, 0xEC, 0xF0);
const BORDER: Color32 = Color32::from_gray(160);
const SELECT_BG: Color32 = Color32::from_rgb(0xCC, 0xE4, 0xFF);

/// 发文窗口高度固定；宽度按各行内容自动计算。
const PUSH_HEIGHT: f32 = 540.0;

/// 原文编辑器搜索高亮缓存：按文本指纹（长度 + FNV 哈希）与查询词复用，
/// 不保存整份原文副本；查询词为空时完全不扫描。
#[derive(Debug)]
pub struct RawMatchCache {
    valid: bool,
    hash: u64,
    len: usize,
    query: String,
    matches: Vec<(usize, usize)>,
}

impl Default for RawMatchCache {
    fn default() -> Self {
        Self {
            valid: false,
            hash: 0,
            len: 0,
            query: String::new(),
            matches: Vec::new(),
        }
    }
}

/// 预览区搜索高亮缓存：按预览修订号与查询词复用匹配区间。
#[derive(Debug)]
pub struct PreviewMatchCache {
    rev: u64,
    query: String,
    matches: std::rc::Rc<Vec<(usize, usize)>>,
}

impl Default for PreviewMatchCache {
    fn default() -> Self {
        Self {
            rev: 0,
            query: String::new(),
            matches: std::rc::Rc::new(Vec::new()),
        }
    }
}

/// 预览区一行（字节区间，不包含行尾 \n）。
#[derive(Debug, Clone, Copy)]
pub struct PreviewRow {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq)]
struct PreviewRowKey {
    preview_rev: u64,
    wrap_bits: u32,
    font_id: FontId,
    ppp_bits: u32,
}

/// 预览区虚拟换行缓存：只保存每行的字节起止，排版时仅布局可见行。
#[derive(Debug, Default)]
pub struct PreviewRowCache {
    key: Option<PreviewRowKey>,
    rows: Option<std::rc::Rc<Vec<PreviewRow>>>,
}

/// 由字体行高与 egui 样式推导出的尺寸，所有控件位置/宽高据此计算，不写死像素。
struct Metrics {
    font: FontId,
    line_h: f32,
    gap: f32,
    inner_gap: f32,
    row_text_pad: f32,
    panel_pad: f32,
    body_pad: f32,
    pane_gap: f32,
    row_h: f32,
    small_btn_h: f32,
    btn_h: f32,
    list_row_h: f32,
    search_h: f32,
    button_pad: Vec2,
    icon_w: f32,
    icon_spacing: f32,
    scroll_allow: f32,
}

impl Metrics {
    fn from_ui(ui: &Ui) -> Self {
        let font = egui::TextStyle::Body.resolve(ui.style());
        let line_h = ui.fonts_mut(|f| f.row_height(&font)).max(1.0);
        let gap = (line_h * 0.36).round().max(2.0);
        let panel_pad = (line_h * 0.24).round().max(1.0);
        let row_h = (line_h * 1.45).round().max(line_h);
        let scroll = ui.spacing().scroll;
        Self {
            font,
            line_h,
            gap,
            inner_gap: panel_pad,
            row_text_pad: gap,
            panel_pad,
            body_pad: (line_h * 0.5).round().max(2.0),
            pane_gap: (line_h * 0.5).round().max(2.0),
            row_h,
            small_btn_h: (row_h * 0.92).round().max(line_h),
            btn_h: (row_h * 1.25).round().max(row_h),
            list_row_h: (row_h * 0.96).round().max(line_h),
            search_h: row_h,
            button_pad: ui.spacing().button_padding,
            icon_w: ui.spacing().icon_width,
            icon_spacing: ui.spacing().icon_spacing,
            scroll_allow: scroll.bar_width.max(scroll.floating_width) + scroll.bar_inner_margin,
        }
    }
}

fn max_text_width<'a>(ui: &Ui, texts: impl Iterator<Item = &'a str>, font: &FontId) -> f32 {
    texts
        .map(|t| text_width(ui, t, font))
        .fold(0.0_f32, f32::max)
}

fn button_width(ui: &Ui, text: &str, m: &Metrics) -> f32 {
    text_width(ui, text, &m.font) + 2.0 * m.button_pad.x
}

fn combo_width<'a>(ui: &Ui, options: impl Iterator<Item = &'a str>, m: &Metrics) -> f32 {
    max_text_width(ui, options, &m.font)
        + 2.0 * m.button_pad.x
        + m.icon_w
        + m.icon_spacing
}

fn prefixed_combo_width(ui: &Ui, prefix: &str, labels: &[&str], m: &Metrics) -> f32 {
    let texts: Vec<String> = labels.iter().map(|s| format!("{prefix}{s}")).collect();
    max_text_width(ui, texts.iter().map(|s| s.as_str()), &m.font)
        + 2.0 * m.button_pad.x
        + m.icon_w
        + m.icon_spacing
}

fn check_button_width(ui: &Ui, label: &str, m: &Metrics) -> f32 {
    m.icon_w + m.row_text_pad + text_width(ui, label, &m.font) + 2.0 * m.button_pad.x
}

/// 带前缀标签的处理方式下拉：选中文本显示为“标签：当前项”。
fn mode_combo(
    ui: &mut Ui,
    id: &str,
    label: &str,
    modes: &[&str],
    current: &mut usize,
    width: f32,
) {
    let cur = modes[(*current).min(modes.len() - 1)];
    egui::ComboBox::from_id_salt(id)
        .selected_text(format!("{label}：{cur}"))
        .width(width)
        .show_ui(ui, |ui| {
            for (i, mode) in modes.iter().enumerate() {
                ui.selectable_value(current, i, *mode);
            }
        });
}

pub fn ui(ctx: &Context, app: &mut TypingApp) {
    // 首次打开先隐藏窗口，首帧绘制完成后再显示，避免闪烁。
    let builder = crate::ui::chrome::window_builder(crate::ui::chrome::WindowCfg {
        size: Some([840.0, PUSH_HEIGHT]),
        min_size: Some([560.0, 420.0]),
        resizable: true,
        ..crate::ui::chrome::WindowCfg::new("发文", app.push_window_shown, app.always_on_top)
    });

    ctx.show_viewport_immediate(viewport_id(), builder, |ui, _class| {
        let vctx = ui.ctx().clone();
        crate::win_edge::fix_window_top_edge("发文");
        // ESC 关闭本窗口：先取走事件，避免触发主窗口的暂停/最小化热键。
        let esc_close = vctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        app.handle_hotkeys(&vctx);
        let close_requested = esc_close || vctx.input(|i| i.viewport().close_requested());

        // F3 / F4：在发文窗口内直接开始分段练习 / 练习全文。
        let (f3, f4) = vctx.input(|i| {
            (
                i.key_pressed(egui::Key::F3),
                i.key_pressed(egui::Key::F4),
            )
        });
        if f3 || f4 {
            vctx.input_mut(|i| {
                if f3 {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::F3);
                }
                if f4 {
                    i.consume_key(egui::Modifiers::NONE, egui::Key::F4);
                }
            });
            if !app.push.text.trim().is_empty() {
                app.push.start_requested =
                    Some(if f3 { StartKind::Segments } else { StartKind::Full });
            }
        }

        // 方案只从提示设置里“显示”的卡片取；当前方案被隐藏/删除时回落到第一张显示的。
        if !app.cfg.hint_cards.iter().any(|c| c.show && c.key == app.push.scheme) {
            app.push.scheme = app
                .cfg
                .hint_cards
                .iter()
                .find(|c| c.show)
                .map(|c| c.key.clone())
                .unwrap_or_default();
        }

        // 下方选择项与数值随时同步到配置，退出时持久化。
        app.cfg.chars_per_segment = app.push.chars_per_segment;
        app.cfg.shuffle = app.push.shuffle;
        app.cfg.nfkc = app.push.nfkc;
        app.cfg.space_mode = app.push.space_mode;
        app.cfg.newline_mode = app.push.newline_mode;
        app.cfg.letter_mode = app.push.letter_mode;
        app.cfg.digit_mode = app.push.digit_mode;
        app.cfg.record_history = app.push.record_history;
        app.cfg.mode = app.push.mode;
        if let Some(scheme) = WubiScheme::from_key(&app.push.scheme) {
            app.cfg.scheme = scheme;
        }
        app.cfg.hint_card = app.push.scheme.clone();
        app.cfg.symbol_mode = app.push.symbol_mode;
        app.cfg.auto_rule_enabled = app.push.auto_rule_enabled;
        app.cfg.auto_advance = app.push.auto_advance;
        app.cfg.cond_metric1 = app.push.cond_metric1;
        app.cfg.cond_value1 = app.push.cond_value1;
        app.cfg.cond_join = app.push.cond_join;
        app.cfg.cond_metric2 = app.push.cond_metric2;
        app.cfg.cond_value2 = app.push.cond_value2;
        app.cfg.else_action = app.push.else_action;

        // 圆角底色（透明底，圆角外透出桌面）。
        ui.spacing_mut().scroll = crate::ui::typing::thin_scroll_style();
        crate::ui::chrome::apply_control_palette(ui);
        let full = ui.max_rect();
        crate::ui::chrome::paint_bg(ui, full, OUTER_BG);
        let title_h = crate::ui::chrome::draw_title_bar(ui, full, "发文", "push");

        let m = Metrics::from_ui(ui);
        let body_rect = Rect::from_min_max(
            Pos2::new(full.min.x, full.min.y + title_h),
            full.max,
        );
        let inner = body_rect.shrink(m.body_pad);
        let mut body_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::top_down(Align::Min)),
        );
        body_ui.spacing_mut().item_spacing = egui::vec2(m.gap, m.gap);
        body_ui.spacing_mut().scroll = crate::ui::typing::thin_scroll_style();

        // 只有“条件换段”才显示换段条件行；自动/手动换段时隐藏，上方编辑区占用其高度。
        let show_cond = app.push.auto_rule_enabled;
        let cond_row_h = if show_cond { m.row_h + m.gap } else { 0.0 };
        let bottom_h = m.row_h + m.gap + cond_row_h + m.btn_h;
        let min_top_h = m.search_h + m.inner_gap + m.list_row_h * 4.0 + 2.0 * m.panel_pad;
        let top_h = (body_ui.available_height() - bottom_h).max(min_top_h);

        let min_list_w = max_text_width(&body_ui, ["剪切板", "搜索"].into_iter(), &m.font)
            + 2.0 * m.row_text_pad
            + m.scroll_allow;
        let right_need =
            editor_controls_width(&body_ui, &m) + 2.0 * m.panel_pad;
        let (widest, _) = app.push.list_widths(&body_ui, &m.font, &app.push.list_filter);
        let preferred_list_w = widest + 2.0 * m.row_text_pad + m.scroll_allow;
        // 初始宽度：容纳最长文件名（同时不超过右侧所需宽度的一半，超长名走横向滚动）。
        let list_need = preferred_list_w
            .clamp(min_list_w, (right_need * 0.5).max(min_list_w));
        draw_top(app, &mut body_ui, top_h, &m, right_need);
        let stats_w = draw_stats_row(app, &mut body_ui, &m);
        let cond_w = condition_row_content_width(&body_ui, app, &m);
        if show_cond {
            draw_condition_row(app, &mut body_ui, &m);
        }
        draw_button_row(app, &mut body_ui, &m);

        // 首帧已绘制，显示窗口（命令在本帧 swap_buffers 后生效）。
        if !app.push_window_shown {
            app.push_window_shown = true;
            if !close_requested {
                // 窗口宽度按最长一行的内容宽度（含“自动换段”那一行）计算，避免多余留白。
                let content_w = stats_w
                    .max(cond_w)
                    .max(list_need + m.pane_gap + right_need);
                let width = (content_w + 2.0 * m.body_pad + 2.0).ceil();
                vctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(
                    width,
                    PUSH_HEIGHT,
                )));
                vctx.send_viewport_cmd(ViewportCommand::Visible(true));
            }
        }

        if close_requested {
            app.show_push = false;
        }
    });
}

/// 上半区：左侧列表（剪切板 + 文章）+ 右侧可编辑文本区，占满 top_h。
fn draw_top(app: &mut TypingApp, ui: &mut Ui, top_h: f32, m: &Metrics, right_need: f32) {
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), top_h),
        Sense::hover(),
    );

    // 列表宽度按最长文件名计算，并限制在可用宽度内，剩余空间归右侧内容区。
    // 宽度按（文章数量, 过滤词）缓存，避免每帧重排全部文件名。
    let (widest, _) = app.push.list_widths(ui, &m.font, &app.push.list_filter);
    let min_list_w = max_text_width(ui, ["剪切板", "搜索"].into_iter(), &m.font)
        + 2.0 * m.row_text_pad
        + m.scroll_allow;
    let max_list_by_third = ((rect.width() - m.pane_gap) / 3.0).max(min_list_w);
    let max_list_by_right = (rect.width() - m.pane_gap - right_need).max(min_list_w);
    let max_list_w = max_list_by_third.min(max_list_by_right);
    let preferred = widest + 2.0 * m.row_text_pad + m.scroll_allow;
    let list_w = preferred.clamp(min_list_w, max_list_w);

    let left_rect = Rect::from_min_size(rect.min, Vec2::new(list_w, rect.height()));
    let right_rect = Rect::from_min_max(
        Pos2::new(left_rect.max.x + m.pane_gap, rect.top()),
        rect.max,
    );

    draw_article_list(app, ui, left_rect, m);
    draw_editor(app, ui, right_rect, m);
}

fn draw_panel_frame(ui: &Ui, rect: Rect) {
    ui.painter().rect(
        rect,
        CornerRadius::same(2),
        PANEL_BG,
        Stroke::new(1.0, BORDER),
        StrokeKind::Inside,
    );
}

/// 左侧面板：上方原生搜索框 + 下方可双向滚动的列表。
/// 列表第一项为“剪切板”，其后为文章/ 目录的文本文件；搜索实时过滤。
fn draw_article_list(app: &mut TypingApp, ui: &mut Ui, rect: Rect, m: &Metrics) {
    draw_panel_frame(ui, rect);
    let inner = rect.shrink(m.panel_pad);

    // —— 搜索框 ——
    let search_rect = Rect::from_min_size(inner.min, Vec2::new(inner.width(), m.search_h));
    let mut search_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(search_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    search_ui.add(
        egui::TextEdit::singleline(&mut app.push.list_filter)
            .id(egui::Id::unique("push_list_filter"))
            .hint_text("搜索")
            .background_color(SEARCH_BG)
            .desired_width(f32::INFINITY),
    );

    // —— 列表 ——
    let list_rect = Rect::from_min_max(
        Pos2::new(inner.left(), search_rect.max.y + m.inner_gap),
        inner.max,
    );
    let mut list_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(list_rect)
            .layout(Layout::top_down(Align::Min)),
    );

    let filter = app.push.list_filter.trim().to_lowercase();
    let matches = |name: &str| filter.is_empty() || name.to_lowercase().contains(&filter);
    // 只借用文件名，避免每帧把全部列表项克隆成新字符串。
    let mut entries: Vec<(usize, &str)> = Vec::new();
    if matches("剪切板") {
        entries.push((0, "剪切板"));
    }
    for (i, t) in app.push.articles.iter().enumerate() {
        if matches(&t.name) {
            entries.push((i + 1, t.name.as_str()));
        }
    }

    let font = m.font.clone();
    // 行宽用缓存的最长文件名宽度，不每帧重新排版列表项。
    let (_, widest) = app.push.list_widths(&list_ui, &font, &app.push.list_filter);
    let row_w = widest + 2.0 * m.row_text_pad;

    let mut clicked: Option<usize> = None;
    crate::ui::typing::apply_scrollbar_colors(&mut list_ui);
    egui::ScrollArea::both()
        .id_salt("push_article_list")
        .auto_shrink([false, false])
        .show(&mut list_ui, |ui| {
            crate::ui::typing::apply_scrollbar_colors(ui);
            ui.spacing_mut().item_spacing.y = 0.0;
            let row_w = row_w.max(ui.available_width());
            for (i, name) in &entries {
                let selected = *i == app.push.selected;
                let (row_rect, resp) = ui.allocate_exact_size(
                    Vec2::new(row_w, m.list_row_h),
                    Sense::click(),
                );
                let bg = if selected {
                    Some(SELECT_BG)
                } else if resp.hovered() {
                    Some(Color32::from_gray(225))
                } else {
                    None
                };
                if let Some(bg) = bg {
                    ui.painter().rect_filled(row_rect, CornerRadius::same(2), bg);
                }
                let text_color = if selected {
                    Color32::from_rgb(0x10, 0x30, 0x60)
                } else {
                    ui.visuals().text_color()
                };
                ui.painter().with_clip_rect(row_rect).text(
                    Pos2::new(row_rect.left() + m.row_text_pad, row_rect.center().y),
                    Align2::LEFT_CENTER,
                    *name,
                    font.clone(),
                    text_color,
                );
                if resp.clicked() {
                    clicked = Some(*i);
                }
            }
        });

    if let Some(i) = clicked {
        // 点击剪切板始终重新读取；点击其它项切到对应文章。
        if i == 0 || i != app.push.selected {
            app.push.select_item(i);
        }
    }
}

/// 右侧文本区：顶部内容搜索框，下方可直接编辑，字号比界面默认大 1，
/// 底部两行处理方式（NFKC/空格/换行、标点/英文/数字）与上下排列的原文/预览胶囊。
/// 搜索框有内容时，文本区中所有匹配项以黄底高亮。
fn draw_editor(app: &mut TypingApp, ui: &mut Ui, rect: Rect, m: &Metrics) {
    draw_panel_frame(ui, rect);
    let inner = rect.shrink(m.panel_pad);

    // —— 内容搜索框 ——
    let search_rect = Rect::from_min_size(inner.min, Vec2::new(inner.width(), m.search_h));
    let mut search_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(search_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    search_ui.add(
        egui::TextEdit::singleline(&mut app.push.content_filter)
            .id(egui::Id::unique("push_content_filter"))
            .hint_text("搜索内容")
            .background_color(SEARCH_BG)
            .desired_width(f32::INFINITY),
    );

    // —— 底部处理方式：第一行 NFKC / 空格 / 换行，第二行 标点 / 英文 / 数字，
    //    右侧为上下排列的原文/预览胶囊 ——
    let row_gap = m.gap;
    let controls_h = m.row_h * 2.0 + row_gap;
    let controls_rect = Rect::from_min_max(
        Pos2::new(inner.left(), inner.max.y - controls_h),
        inner.max,
    );
    let (preview_w, preview_h) = preview_switch_size(ui, m);
    let left_rect = Rect::from_min_max(
        controls_rect.min,
        Pos2::new(
            controls_rect.right() - preview_w - m.gap,
            controls_rect.bottom(),
        ),
    );
    let nfkc_w = check_button_width(ui, "NFKC标准化", m);
    let space_w = prefixed_combo_width(ui, "空格：", &SPACE_MODES, m);
    let newline_w = prefixed_combo_width(ui, "换行：", &NEWLINE_MODES, m);
    let symbol_w = prefixed_combo_width(ui, "符号：", &SYMBOL_MODES, m);
    let letter_w = prefixed_combo_width(ui, "英文：", &LETTER_MODES, m);
    let digit_w = prefixed_combo_width(ui, "数字：", &DIGIT_MODES, m);

    let mut controls_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(left_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    controls_ui.spacing_mut().item_spacing = egui::vec2(m.gap, row_gap);
    controls_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = m.gap;
        if check_button(ui, "NFKC标准化", &app.push.nfkc, nfkc_w, m.row_h, m)
            .on_hover_text("统一换行符、Tab 转空格、删除 BOM，并做 NFKC 兼容字符折叠")
            .clicked()
        {
            app.push.nfkc = !app.push.nfkc;
        }
        mode_combo(
            ui,
            "push_space_mode",
            "空格",
            &SPACE_MODES,
            &mut app.push.space_mode,
            space_w,
        );
        mode_combo(
            ui,
            "push_newline_mode",
            "换行",
            &NEWLINE_MODES,
            &mut app.push.newline_mode,
            newline_w,
        );
    });
    controls_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = m.gap;
        mode_combo(
            ui,
            "push_symbol_mode",
            "符号",
            &SYMBOL_MODES,
            &mut app.push.symbol_mode,
            symbol_w,
        );
        mode_combo(
            ui,
            "push_letter_mode",
            "英文",
            &LETTER_MODES,
            &mut app.push.letter_mode,
            letter_w,
        );
        mode_combo(
            ui,
            "push_digit_mode",
            "数字",
            &DIGIT_MODES,
            &mut app.push.digit_mode,
            digit_w,
        );
    });

    let switch_rect = Rect::from_min_size(
        Pos2::new(
            left_rect.right() + m.gap,
            controls_rect.center().y - preview_h * 0.5,
        ),
        Vec2::new(preview_w, preview_h),
    );
    let mut switch_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(switch_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    draw_preview_switch(&mut switch_ui, app, m);

    let preview_mode = app.push.preview;
    if preview_mode {
        app.push.refresh_preview();
    }

    // —— 文本编辑区 ——
    let editor_rect = Rect::from_min_max(
        Pos2::new(inner.left(), search_rect.max.y + m.inner_gap),
        Pos2::new(inner.right(), controls_rect.top() - m.inner_gap),
    );
    let mut editor_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(editor_rect)
            .layout(Layout::top_down(Align::Min)),
    );

    let editor_font = FontId::new(m.font.size + 1.0, m.font.family.clone());
    let editor_line_h = editor_ui
        .fonts_mut(|f| f.row_height(&editor_font))
        .max(1.0);
    let rows = ((editor_rect.height() / editor_line_h).floor() as usize).max(1);
    let query = app.push.content_filter.clone();

    let editor_color = editor_ui.visuals().text_color();
    let highlight_bg = Color32::from_rgb(0xFF, 0xE3, 0x7A);
    let edit_margin = egui::Margin::symmetric(
        m.panel_pad.round() as i8,
        m.button_pad.y.round() as i8,
    );

    crate::ui::typing::apply_scrollbar_colors(&mut editor_ui);
    if preview_mode {
        let preview_rev = app.push.preview_rev;
        let text: &str = &app.push.preview_text;
        let matches = {
            let mut cache = app.push.preview_match_cache.borrow_mut();
            if query.is_empty() {
                std::rc::Rc::new(Vec::new())
            } else if cache.rev != preview_rev || cache.query != query {
                cache.matches = std::rc::Rc::new(find_matches(text, &query));
                cache.rev = preview_rev;
                cache.query = query.clone();
                cache.matches.clone()
            } else {
                cache.matches.clone()
            }
        };
        let row_cache = &app.push.preview_rows;
        let ppp = editor_ui.ctx().pixels_per_point();
        let top_pad = edit_margin.top as f32;
        let bottom_pad = edit_margin.bottom as f32;
        let min_content_h = editor_ui.available_height().max(editor_line_h);
        egui::ScrollArea::vertical()
            .id_salt("push_editor_scroll")
            .auto_shrink([false, false])
            .show_viewport(&mut editor_ui, |ui, viewport| {
                crate::ui::typing::apply_scrollbar_colors(ui);
                let content_w = ui.available_width().max(1.0);
                let wrap_w = (content_w - edit_margin.sum().x).max(1.0);
                let key = PreviewRowKey {
                    preview_rev,
                    wrap_bits: wrap_w.to_bits(),
                    font_id: editor_font.clone(),
                    ppp_bits: ppp.to_bits(),
                };
                let row_list = {
                    let mut cache = row_cache.borrow_mut();
                    if cache.key.as_ref() != Some(&key) {
                        let built = ui.fonts_mut(|fonts| {
                            crate::ui::typing::build_preview_rows(
                                text,
                                &editor_font,
                                wrap_w,
                                ppp,
                                &mut |font, ch| fonts.glyph_width(font, ch),
                            )
                        });
                        cache.key = Some(key);
                        cache.rows = Some(std::rc::Rc::new(built));
                    }
                    cache
                        .rows
                        .clone()
                        .unwrap_or_else(|| std::rc::Rc::new(Vec::new()))
                };
                let total_rows = row_list.len();
                let text_h = total_rows as f32 * editor_line_h;
                let content_h = (top_pad + text_h + bottom_pad).max(min_content_h);
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(content_w, content_h), Sense::hover());
                let content_min = rect.min;
                let painter = ui.painter().clone();
                let text_x = content_min.x + edit_margin.left as f32;
                let text_top = content_min.y + top_pad;
                let first = ((((viewport.min.y - top_pad) / editor_line_h).floor() as isize - 1)
                    .max(0) as usize)
                    .min(total_rows);
                let last = ((((viewport.max.y - top_pad) / editor_line_h).ceil() as isize + 1)
                    .max(1) as usize)
                    .min(total_rows)
                    .max(first);
                for row_idx in first..last {
                    let row = &row_list[row_idx];
                    if row.end <= row.start {
                        continue;
                    }
                    let job = build_preview_row_job(
                        text,
                        row,
                        &matches,
                        &editor_font,
                        editor_color,
                        highlight_bg,
                        editor_line_h,
                    );
                    let galley = ui.fonts_mut(|f| f.layout_job(job));
                    let pos = Pos2::new(text_x, text_top + row_idx as f32 * editor_line_h);
                    painter.galley(pos, galley, editor_color);
                }
            });
    } else {
        let editor_id = egui::Id::unique("push_editor");
        let match_cache = &app.push.match_cache;
        let galley_cache = &app.push.editor_galley_cache;
        let text_rev = app.push.text_rev;
        let salt = crate::ui::typing::GalleyCache::salt(&(
            &editor_font,
            editor_line_h.to_bits(),
            editor_color.to_srgba_unmultiplied(),
            highlight_bg.to_srgba_unmultiplied(),
            &query,
        ));
        let changed = {
            let raw_text = &mut app.push.text;
            let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                let text = buf.as_str();
                galley_cache.borrow_mut().layout(
                    ui,
                    text_rev,
                    salt,
                    wrap_width,
                    text,
                    || {
                        let base = egui::text::TextFormat {
                            font_id: editor_font.clone(),
                            color: editor_color,
                            line_height: Some(editor_line_h),
                            ..Default::default()
                        };
                        let mut job = egui::text::LayoutJob::default();
                        job.wrap.max_width = wrap_width;
                        job.keep_trailing_whitespace = true;
                        if query.is_empty() {
                            job.append(text, 0.0, base);
                        } else {
                            let hash = fnv1a(text.as_bytes());
                            let mut cache = match_cache.borrow_mut();
                            if !cache.valid
                                || cache.len != text.len()
                                || cache.hash != hash
                                || cache.query != query
                            {
                                cache.matches = find_matches(text, &query);
                                cache.valid = true;
                                cache.len = text.len();
                                cache.hash = hash;
                                cache.query = query.clone();
                            }
                            let mut pos = 0usize;
                            for &(start, end) in &cache.matches {
                                if start > pos {
                                    job.append(&text[pos..start], 0.0, base.clone());
                                }
                                let mut hl = base.clone();
                                hl.background = highlight_bg;
                                hl.background_corner_radius = CornerRadius::same(4);
                                job.append(&text[start..end], 0.0, hl);
                                pos = end;
                            }
                            if pos < text.len() {
                                job.append(&text[pos..], 0.0, base);
                            }
                        }
                        job
                    },
                )
            };
            egui::ScrollArea::vertical()
                .id_salt("push_editor_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    crate::ui::typing::apply_scrollbar_colors(ui);
                    egui::TextEdit::multiline(raw_text)
                        .id(editor_id)
                        .font(editor_font.clone())
                        .frame(egui::Frame::NONE)
                        .margin(edit_margin)
                        .desired_width(f32::INFINITY)
                        .desired_rows(rows)
                        .lock_focus(true)
                        .layouter(&mut layouter)
                        .show(ui)
                        .response
                        .changed()
                })
                .inner
        };
        if changed {
            app.push.text_rev = app.push.text_rev.wrapping_add(1);
        }
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn build_preview_row_job(
    text: &str,
    row: &PreviewRow,
    matches: &[(usize, usize)],
    font_id: &FontId,
    color: Color32,
    highlight_bg: Color32,
    line_h: f32,
) -> egui::text::LayoutJob {
    let base = egui::text::TextFormat {
        font_id: font_id.clone(),
        color,
        line_height: Some(line_h),
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.keep_trailing_whitespace = true;
    if row.end <= row.start {
        return job;
    }
    let mut pos = row.start;
    let first = matches.partition_point(|m| m.1 <= row.start);
    for &(ms, me) in &matches[first..] {
        if ms >= row.end {
            break;
        }
        let start = ms.max(row.start);
        let end = me.min(row.end);
        if end <= start {
            continue;
        }
        if start > pos {
            job.append(&text[pos..start], 0.0, base.clone());
        }
        let mut hl = base.clone();
        hl.background = highlight_bg;
        hl.background_corner_radius = CornerRadius::same(4);
        job.append(&text[start..end], 0.0, hl);
        pos = end;
    }
    if pos < row.end {
        job.append(&text[pos..row.end], 0.0, base);
    }
    job
}

/// 不区分大小写地查找 query 在 text 中所有不重叠匹配的字节区间。
fn find_matches(text: &str, query: &str) -> Vec<(usize, usize)> {
    fn lower_first(c: char) -> char {
        if c.is_ascii() {
            c.to_ascii_lowercase()
        } else {
            c.to_lowercase().next().unwrap_or(c)
        }
    }
    let needle: Vec<char> = query.chars().map(lower_first).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    // 只保留最近 needle.len() 个字符的滑动窗口，不再把全文展开成 Vec<(usize, char)>。
    let mut window: std::collections::VecDeque<(usize, usize, char)> =
        std::collections::VecDeque::with_capacity(needle.len());
    for (byte_idx, c) in text.char_indices() {
        window.push_back((byte_idx, byte_idx + c.len_utf8(), lower_first(c)));
        if window.len() > needle.len() {
            window.pop_front();
        }
        if window.len() == needle.len()
            && window.iter().map(|(_, _, c)| *c).eq(needle.iter().copied())
        {
            let start = window.front().map_or(0, |x| x.0);
            let end = window.back().map_or(0, |x| x.1);
            out.push((start, end));
            window.clear();
        }
    }
    out
}

/// 第一行：总字数 / 五笔方案 / 打字模式 / 每段字数 / 换段方式胶囊（最右）。
/// 返回该行内容的自然宽度（用于计算窗口宽度）。
fn draw_stats_row(app: &mut TypingApp, ui: &mut Ui, m: &Metrics) -> f32 {
    let count = app.push.non_whitespace_count();
    let count_w = text_width(ui, &format!("总字数: {count}"), &m.font);
    let seg_label_w = text_width(ui, "每段字数：", &m.font);
    let scheme_options: Vec<(String, String)> = app
        .cfg
        .hint_cards
        .iter()
        .filter(|c| c.show)
        .map(|c| (c.key.clone(), c.display_name().to_owned()))
        .collect();
    let cur_scheme = scheme_options
        .iter()
        .find(|(key, _)| *key == app.push.scheme)
        .map(|(_, name)| name.clone())
        .unwrap_or_else(|| "（无方案）".to_owned());
    let scheme_w = combo_width(
        ui,
        scheme_options
            .iter()
            .map(|(_, name)| name.as_str())
            .chain(std::iter::once(cur_scheme.as_str())),
        m,
    );
    let mode_w = combo_width(ui, Mode::ALL.iter().map(|x| x.label()), m);
    let switch_w = switch_width(ui, m);
    // 每段字数的数值框宽度：随位数变化，最少容纳 3 位数。
    let seg_w = (text_width(ui, &format!("{}", app.push.chars_per_segment), &m.font)
        + 2.0 * m.button_pad.x)
        .max(text_width(ui, "500", &m.font) + 2.0 * m.button_pad.x);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = m.gap;
        ui.label(format!("总字数: {count}"));
        ui.add_space(m.inner_gap);

        // 每段字数：标签与数值框之间不留间距；数值框用浅蓝底 + 白字。
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.label("每段字数：");
            // 编辑中时保持默认深色文字（底为 #F4F4F4），非编辑态用白色文字。
            let edit_key = egui::Id::unique("push_seg_value_editing");
            let editing = ui.data(|d| d.get_temp::<bool>(edit_key).unwrap_or(false));
            let vis = ui.visuals_mut();
            for w in [
                &mut vis.widgets.inactive,
                &mut vis.widgets.hovered,
                &mut vis.widgets.active,
            ] {
                w.bg_fill = SWITCH_ACCENT;
                w.weak_bg_fill = SWITCH_ACCENT;
                w.bg_stroke = Stroke::NONE;
                if !editing {
                    w.fg_stroke = Stroke::new(1.0, Color32::WHITE);
                }
            }
            vis.extreme_bg_color = Color32::from_rgb(0xF4, 0xF4, 0xF4);
            let resp = ui.add_sized(
                [seg_w, m.small_btn_h],
                egui::DragValue::new(&mut app.push.chars_per_segment)
                    .range(1..=500)
                    .speed(1),
            );
            let focused = ui.memory(|m| m.has_focus(resp.id));
            ui.data_mut(|d| d.insert_temp(edit_key, focused));
        });

        egui::ComboBox::from_id_salt("push_scheme")
            .selected_text(cur_scheme)
            .width(scheme_w)
            .show_ui(ui, |ui| {
                if scheme_options.is_empty() {
                    ui.label("（没有显示的方案）");
                }
                for (key, name) in &scheme_options {
                    ui.selectable_value(&mut app.push.scheme, key.clone(), name);
                }
            });

        let cur_mode = app.push.mode.label();
        egui::ComboBox::from_id_salt("push_mode")
            .selected_text(cur_mode)
            .width(mode_w)
            .show_ui(ui, |ui| {
                for mode in Mode::ALL {
                    ui.selectable_value(&mut app.push.mode, mode, mode.label());
                }
            });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            draw_switch(ui, app, m);
        });
    });

    count_w
        + m.gap
        + m.inner_gap
        + scheme_w
        + m.gap
        + mode_w
        + m.gap
        + seg_label_w
        + seg_w
        + m.gap
        + switch_w
}

/// 换段方式胶囊的三个选项：自动换段（无条件进入下一段）/ 手动换段（按 F4 换段）/ 条件换段。
const SWITCH_LABELS: [&str; 3] = ["自动换段", "手动换段", "条件换段"];
/// 预览方式胶囊的两个选项：原文 / 预览。
const PREVIEW_LABELS: [&str; 2] = ["原文", "预览"];

/// 换段方式胶囊选中段的底色。
const SWITCH_ACCENT: Color32 = crate::ui::chrome::ACCENT;

/// 定宽左对齐文字：位置取整到像素，避免与相邻控件因半像素偏移而粗细不一。
fn fixed_label(ui: &mut Ui, text: &str, width: f32, height: f32, m: &Metrics) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    ui.painter().with_clip_rect(rect).text(
        Pos2::new(rect.left().round(), rect.center().y.round()),
        Align2::LEFT_CENTER,
        text,
        m.font.clone(),
        ui.visuals().text_color(),
    );
}

/// 换段方式胶囊三段的宽度。
fn switch_segment_widths(ui: &Ui, m: &Metrics) -> [f32; 3] {
    let pad = crate::app::SEG_TEXT_PAD;
    SWITCH_LABELS.map(|label| (text_width(ui, label, &m.font) + 2.0 * pad).round())
}

fn switch_width(ui: &Ui, m: &Metrics) -> f32 {
    switch_segment_widths(ui, m).into_iter().sum::<f32>() + 2.0 * crate::app::SEG_PAD
}

/// 当前换段方式：0 自动换段 / 1 手动换段 / 2 条件换段。
fn advance_mode(app: &TypingApp) -> usize {
    if app.push.auto_rule_enabled {
        2
    } else if app.push.auto_advance {
        0
    } else {
        1
    }
}

fn set_advance_mode(app: &mut TypingApp, mode: usize) {
    match mode {
        0 => {
            app.push.auto_rule_enabled = false;
            app.push.auto_advance = true;
        }
        1 => {
            app.push.auto_rule_enabled = false;
            app.push.auto_advance = false;
        }
        _ => app.push.auto_rule_enabled = true,
    }
}

/// 胶囊内文字的垂直视觉居中位置：中文字形在行高框内略偏下，需上移约行高的 5%。
fn capsule_text_center(seg: Rect, m: &Metrics) -> Pos2 {
    Pos2::new(seg.center().x.round(), seg.center().y - m.line_h * 0.05)
}

/// 原文/预览纵向胶囊尺寸：两段上下排列，宽度取两段文本较宽者。
fn preview_switch_size(ui: &Ui, m: &Metrics) -> (f32, f32) {
    let pad = crate::app::SEG_TEXT_PAD;
    let seg_w = (text_width(ui, PREVIEW_LABELS[0], &m.font)
        .max(text_width(ui, PREVIEW_LABELS[1], &m.font))
        + 2.0 * pad)
        .round();
    let outer = crate::app::SEG_PAD;
    (seg_w + 2.0 * outer, 2.0 * m.line_h + 2.0 * outer)
}

/// 编辑区底部处理区所需宽度（两行下拉 + 右侧纵向的原文/预览胶囊 + 间距）。
fn editor_controls_width(ui: &Ui, m: &Metrics) -> f32 {
    let nfkc_w = check_button_width(ui, "NFKC标准化", m);
    let space_w = prefixed_combo_width(ui, "空格：", &SPACE_MODES, m);
    let newline_w = prefixed_combo_width(ui, "换行：", &NEWLINE_MODES, m);
    let symbol_w = prefixed_combo_width(ui, "符号：", &SYMBOL_MODES, m);
    let letter_w = prefixed_combo_width(ui, "英文：", &LETTER_MODES, m);
    let digit_w = prefixed_combo_width(ui, "数字：", &DIGIT_MODES, m);
    let row1 = nfkc_w + space_w + newline_w + 2.0 * m.gap;
    let row2 = symbol_w + letter_w + digit_w + 2.0 * m.gap;
    let (preview_w, _) = preview_switch_size(ui, m);
    row1.max(row2) + m.gap + preview_w
}

/// 预览方式分段控件：上段「原文」，下段「预览」，点哪段切到哪段。
fn draw_preview_switch(ui: &mut Ui, app: &mut TypingApp, m: &Metrics) {
    let font = m.font.clone();
    let pad = crate::app::SEG_PAD;
    let seg_h = m.line_h;
    let (total_w, total_h) = preview_switch_size(ui, m);
    let seg_w = total_w - 2.0 * pad;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::hover());
    let painter = ui.painter().clone();
    let outer_radius = (m.line_h * 0.45).round().max(1.0);
    let inner_radius = (outer_radius - pad).max(1.0);
    painter.rect_filled(
        rect,
        CornerRadius::same(outer_radius as u8),
        crate::ui::chrome::CAPSULE_TRACK,
    );
    let radius = CornerRadius::same(inner_radius as u8);
    let top = Rect::from_min_size(
        Pos2::new(rect.left() + pad, rect.top() + pad),
        Vec2::new(seg_w, seg_h),
    );
    let bottom = Rect::from_min_size(
        Pos2::new(top.left(), top.bottom()),
        Vec2::new(seg_w, seg_h),
    );
    let preview = app.push.preview;
    let top_resp = ui.interact(top, ui.scope_id().with("push_preview_original"), Sense::click());
    let bottom_resp = ui.interact(bottom, ui.scope_id().with("push_preview_preview"), Sense::click());
    if !preview {
        painter.rect_filled(top, radius, SWITCH_ACCENT);
    } else if top_resp.hovered() {
        painter.rect_filled(top, radius, crate::ui::chrome::CAPSULE_HOVER);
    }
    if preview {
        painter.rect_filled(bottom, radius, SWITCH_ACCENT);
    } else if bottom_resp.hovered() {
        painter.rect_filled(bottom, radius, crate::ui::chrome::CAPSULE_HOVER);
    }

    let top_color = if preview { Color32::from_gray(90) } else { Color32::WHITE };
    let bottom_color = if preview { Color32::WHITE } else { Color32::from_gray(90) };
    painter.text(
        capsule_text_center(top, m),
        Align2::CENTER_CENTER,
        PREVIEW_LABELS[0],
        font.clone(),
        top_color,
    );
    painter.text(
        capsule_text_center(bottom, m),
        Align2::CENTER_CENTER,
        PREVIEW_LABELS[1],
        font,
        bottom_color,
    );

    if top_resp.clicked() {
        app.push.preview = false;
    }
    if bottom_resp.clicked() {
        app.push.preview = true;
    }
}

/// 换段方式胶囊：自动换段 / 手动换段 / 条件换段，点哪段切到哪段。
fn draw_switch(ui: &mut Ui, app: &mut TypingApp, m: &Metrics) {
    let font = m.font.clone();
    let widths = switch_segment_widths(ui, m);
    let pad = crate::app::SEG_PAD;
    let seg_h = m.line_h;
    let total_h = seg_h + 2.0 * pad;
    let total_w: f32 = widths.iter().sum::<f32>() + 2.0 * pad;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(
        rect,
        CornerRadius::same((total_h * 0.5) as u8),
        crate::ui::chrome::CAPSULE_TRACK,
    );
    let radius = CornerRadius::same((seg_h * 0.5) as u8);
    let selected = advance_mode(app);
    let mut x = rect.left() + pad;
    let mut clicked = None;
    for (i, w) in widths.into_iter().enumerate() {
        let seg = Rect::from_min_size(
            Pos2::new(x, rect.top() + pad),
            Vec2::new(w, seg_h),
        );
        x += w;
        let resp = ui.interact(
            seg,
            ui.scope_id().with(("push_switch_seg", i)),
            Sense::click(),
        );
        if i == selected {
            painter.rect_filled(seg, radius, SWITCH_ACCENT);
        } else if resp.hovered() {
            painter.rect_filled(seg, radius, crate::ui::chrome::CAPSULE_HOVER);
        }
        let color = if i == selected {
            Color32::WHITE
        } else {
            Color32::from_gray(90)
        };
        painter.text(
            capsule_text_center(seg, m),
            Align2::CENTER_CENTER,
            SWITCH_LABELS[i],
            font.clone(),
            color,
        );
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    if let Some(i) = clicked {
        set_advance_mode(app, i);
    }
}

/// 换段条件行各控件宽度（依次为：标签 / 指标1 / 比较符1 / 值1 / 连接 / 指标2 / 比较符2 / 值2 / 否则 / 动作）。
fn condition_row_widths(ui: &Ui, app: &TypingApp, m: &Metrics) -> [f32; 10] {
    let val1_w = (text_width(ui, &format!("{:.2}", app.push.cond_value1), &m.font)
        + 2.0 * m.button_pad.x)
        .max(text_width(ui, "000.00", &m.font) + 2.0 * m.button_pad.x)
        .round();
    let val2_w = (text_width(ui, &format!("{:.2}", app.push.cond_value2), &m.font)
        + 2.0 * m.button_pad.x)
        .max(text_width(ui, "000.00", &m.font) + 2.0 * m.button_pad.x)
        .round();
    let metric_w = combo_width(ui, ConditionMetric::ALL.iter().map(|x| x.label()), m).round();
    let join_w = combo_width(ui, ConditionJoin::ALL.iter().map(|x| x.label()), m).round();
    let else_w = combo_width(ui, ElseAction::ALL.iter().map(|x| x.label()), m).round();
    let ge_w = text_width(ui, ">=", &m.font).round();
    let le_w = text_width(ui, "<=", &m.font).round();
    let else_label_w = text_width(ui, "否则", &m.font).round();
    let label_w = text_width(ui, "换段条件：", &m.font).round();
    [
        label_w, metric_w, ge_w, val1_w, join_w, metric_w, le_w, val2_w, else_label_w, else_w,
    ]
}

/// 条件行的自然宽度（用于计算初始窗口宽度，即使条件行暂时隐藏也纳入）。
fn condition_row_content_width(ui: &Ui, app: &TypingApp, m: &Metrics) -> f32 {
    let widths = condition_row_widths(ui, app, m);
    widths.iter().sum::<f32>() + (widths.len() - 1) as f32 * m.gap
}

/// 第二行：换段条件 / 条件一 / 或且 / 条件二 / 否则 动作（仅条件换段时显示）。
fn draw_condition_row(app: &mut TypingApp, ui: &mut Ui, m: &Metrics) {
    let [label_w, metric1_w, ge_w, val1_w, join_w, metric2_w, le_w, val2_w, else_label_w, else_w] =
        condition_row_widths(ui, app, m);
    let inner_widths = [
        label_w, metric1_w, ge_w, val1_w, join_w, metric2_w, le_w, val2_w, else_label_w, else_w,
    ];
    let total: f32 = inner_widths.iter().sum();
    let spaces = (inner_widths.len() - 1) as f32;
    let min_gap = (m.line_h * 0.15).max(1.0);
    // 间距取整：所有控件都落在整数像素上，避免个别字因半像素偏移显得粗细不一。
    let row_gap = ((ui.available_width() - total) / spaces)
        .clamp(min_gap, m.gap)
        .floor();
    let content_w = total + spaces * row_gap;

    ui.horizontal(|ui| {
        // 整行靠右对齐：左侧补上剩余宽度。
        let left_pad = (ui.available_width() - content_w).max(0.0);
        ui.add_space(left_pad);
        ui.spacing_mut().item_spacing.x = row_gap;

        fixed_label(ui, "换段条件：", label_w, m.row_h, m);

        let cur1 = app.push.cond_metric1.label();
        egui::ComboBox::from_id_salt("push_cond_metric1")
            .selected_text(RichText::new(cur1).font(m.font.clone()))
            .width(metric1_w)
            .show_ui(ui, |ui| {
                for m in ConditionMetric::ALL {
                    ui.selectable_value(&mut app.push.cond_metric1, m, m.label());
                }
            });

        fixed_label(ui, ">=", ge_w, m.row_h, m);

        ui.add_sized(
            [val1_w, m.row_h],
            egui::DragValue::new(&mut app.push.cond_value1)
                .range(-1e9..=1e9)
                .speed(0.1)
                .fixed_decimals(2),
        );

        let cur_join = app.push.cond_join.label();
        egui::ComboBox::from_id_salt("push_cond_join")
            .selected_text(RichText::new(cur_join).font(m.font.clone()))
            .width(join_w)
            .show_ui(ui, |ui| {
                for j in ConditionJoin::ALL {
                    ui.selectable_value(&mut app.push.cond_join, j, j.label());
                }
            });

        let cur2 = app.push.cond_metric2.label();
        egui::ComboBox::from_id_salt("push_cond_metric2")
            .selected_text(RichText::new(cur2).font(m.font.clone()))
            .width(metric2_w)
            .show_ui(ui, |ui| {
                for m in ConditionMetric::ALL {
                    ui.selectable_value(&mut app.push.cond_metric2, m, m.label());
                }
            });

        fixed_label(ui, "<=", le_w, m.row_h, m);

        ui.add_sized(
            [val2_w, m.row_h],
            egui::DragValue::new(&mut app.push.cond_value2)
                .range(-1e9..=1e9)
                .speed(0.1)
                .fixed_decimals(2),
        );

        fixed_label(ui, "否则", else_label_w, m.row_h, m);

        let cur_else = app.push.else_action.label();
        egui::ComboBox::from_id_salt("push_else_action")
            .selected_text(RichText::new(cur_else).font(m.font.clone()))
            .width(else_w)
            .show_ui(ui, |ui| {
                for a in ElseAction::ALL {
                    ui.selectable_value(&mut app.push.else_action, a, a.label());
                }
            });
    });
}

/// 第三行：记录成绩 / 乱序 / 分段练习 / 练习全文（四等分可用宽度）。
fn draw_button_row(app: &mut TypingApp, ui: &mut Ui, m: &Metrics) {
    let avail = ui.available_width();
    let gap = m.gap;
    let record_w = check_button_width(ui, "记录成绩", m);
    let min_btn_w = record_w
        .max(check_button_width(ui, "乱序", m))
        .max(button_width(ui, "分段练习 F3", m))
        .max(button_width(ui, "练习全文 F4", m));
    let btn_w = ((avail - gap * 3.0) / 4.0).max(min_btn_w);
    let can_start = !app.push.text.trim().is_empty();

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;

        // 记录成绩：选中后每段打完成绩追加到 history.jsonl。
        if check_button(
            ui,
            "记录成绩",
            &app.push.record_history,
            btn_w,
            m.btn_h,
            m,
        )
        .on_hover_text("选中后，每段打完成绩会追加记录到 history.jsonl")
        .clicked()
        {
            app.push.record_history = !app.push.record_history;
            app.cfg.record_history = app.push.record_history;
            app.cfg.save();
        }

        // 乱序开关：选中后，点击“分段练习/练习全文”时先将文本打乱再发文。
        if check_button(ui, "乱序", &app.push.shuffle, btn_w, m.btn_h, m)
            .on_hover_text("选中后，点击“分段练习/练习全文”将乱序发文")
            .clicked()
        {
            app.push.shuffle = !app.push.shuffle;
        }

        if ui
            .add_enabled(
                can_start,
                egui::Button::new(RichText::new("分段练习 F3").strong())
                    .min_size(Vec2::new(btn_w, m.btn_h)),
            )
            .clicked()
        {
            app.push.start_requested = Some(StartKind::Segments);
        }

        if ui
            .add_enabled(
                can_start,
                egui::Button::new(RichText::new("练习全文 F4").strong())
                    .min_size(Vec2::new(btn_w, m.btn_h)),
            )
            .clicked()
        {
            app.push.start_requested = Some(StartKind::Full);
        }
    });
}

/// 内嵌复选框的按钮：按钮外观里画方框 + 文字，点击切换选中状态。
fn check_button(
    ui: &mut Ui,
    label: &str,
    checked: &bool,
    width: f32,
    height: f32,
    m: &Metrics,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let painter = ui.painter().clone();
    let vis = ui.style().interact(&resp);
    let fill = if resp.is_pointer_button_down_on() {
        crate::ui::chrome::BUTTON_ACTIVE
    } else if resp.hovered() {
        crate::ui::chrome::CHECK_BUTTON_HOVER
    } else {
        crate::ui::chrome::CHECK_BUTTON_BG
    };
    painter.rect(
        rect,
        vis.corner_radius,
        fill,
        Stroke::new(1.0, crate::ui::chrome::BUTTON_BORDER),
        StrokeKind::Inside,
    );

    let font = m.font.clone();
    let text_color = ui.visuals().text_color();
    let text_w = text_width(ui, label, &font);
    let box_sz = m.icon_w;
    let gap = m.row_text_pad;
    let total_w = box_sz + gap + text_w;
    let start_x = rect.center().x - total_w * 0.5;
    let box_rect = Rect::from_center_size(
        Pos2::new(start_x + box_sz * 0.5, rect.center().y),
        Vec2::new(box_sz, box_sz),
    );
    paint_check_box(&painter, box_rect, *checked);
    painter.text(
        Pos2::new(box_rect.right() + gap, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        text_color,
    );
    resp
}

/// 画复选框方框：未选为白底灰边，选中为强调色底 + 白勾。
fn paint_check_box(painter: &egui::Painter, box_rect: Rect, checked: bool) {
    let radius = (box_rect.width() * 0.21).round().max(1.0) as u8;
    let accent = Color32::from_rgb(0x20, 0x60, 0xC0);
    if checked {
        painter.rect_filled(box_rect, CornerRadius::same(radius), accent);
        let c = box_rect.center();
        let s = box_rect.width();
        let sw = (s * 0.115).max(1.2);
        painter.line_segment(
            [
                Pos2::new(c.x - s * 0.25, c.y + s * 0.02),
                Pos2::new(c.x - s * 0.07, c.y + s * 0.20),
            ],
            Stroke::new(sw, Color32::WHITE),
        );
        painter.line_segment(
            [
                Pos2::new(c.x - s * 0.07, c.y + s * 0.20),
                Pos2::new(c.x + s * 0.27, c.y - s * 0.19),
            ],
            Stroke::new(sw, Color32::WHITE),
        );
    } else {
        painter.rect(
            box_rect,
            CornerRadius::same(radius),
            Color32::from_rgb(0xF4, 0xF4, 0xF4),
            Stroke::new(1.0, Color32::from_gray(170)),
            StrokeKind::Inside,
        );
    }
}

#[cfg(test)]
pub(crate) fn apply_symbols(text: &mut String, mode: usize) {
    match mode {
        1 => *text = convert_symbols_with_protection(text, crate::typeset::ForceLang::Zh),
        2 => *text = convert_symbols_with_protection(text, crate::typeset::ForceLang::En),
        3 => text.retain(|c| !is_punctuation(c)),
        _ => {}
    }
}

/// 用 typeset-rs 转换标点为指定语言风格，保留空白、换行、字母/数字全半角；
/// 围栏代码块、行内代码与 URL 原样跳过。
pub(crate) fn convert_symbols_with_protection(src: &str, force: crate::typeset::ForceLang) -> String {
    let ts = crate::typeset::Typesetter {
        force_lang: force,
        zh_period: "free".to_string(),
        zh_quote: "free".to_string(),
        ..Default::default()
    };
    let mut out = String::with_capacity(src.len());
    let mut in_fence = false;
    for chunk in src.split_inclusive('\n') {
        let (line, lf) = match chunk.strip_suffix('\n') {
            Some(body) => (body, "\n"),
            None => (chunk, ""),
        };
        let (line, cr) = match line.strip_suffix('\r') {
            Some(body) => (body, "\r"),
            None => (line, ""),
        };
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
        }
        if in_fence {
            out.push_str(line);
        } else {
            out.push_str(&convert_line_with_protection(&ts, line));
        }
        out.push_str(cr);
        out.push_str(lf);
    }
    out
}

fn convert_line_with_protection(ts: &crate::typeset::Typesetter, line: &str) -> String {
    if line.is_empty() {
        return String::new();
    }
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let mut protected = vec![false; line.len()];

    // 行内代码：`...`（未闭合则到行尾）。
    let mut i = 0;
    while i < chars.len() {
        if chars[i].1 == '`' {
            let start = chars[i].0;
            let mut end = start + 1;
            let mut j = i + 1;
            while j < chars.len() {
                end = chars[j].0 + chars[j].1.len_utf8();
                if chars[j].1 == '`' {
                    j += 1;
                    break;
                }
                j += 1;
            }
            if j <= chars.len() {
                for b in start..end {
                    protected[b] = true;
                }
                i = j;
                continue;
            }
        }
        i += 1;
    }

    // URL：http://、https://、www.，遇到空白或常见标点终止。
    let lower = line.to_ascii_lowercase();
    for &(byte_idx, _) in &chars {
        if protected[byte_idx] {
            continue;
        }
        let rest = &lower[byte_idx..];
        if !(rest.starts_with("https://") || rest.starts_with("http://") || rest.starts_with("www.")) {
            continue;
        }
        let mut end = byte_idx;
        for (off, ch) in rest.char_indices() {
            if ch.is_whitespace()
                || matches!(
                    ch,
                    '，' | '。' | '！' | '？' | '；' | '：' | '（' | '）' | '【' | '】'
                        | '《' | '》' | '、' | '“' | '”' | '‘' | '’' | '…' | '—' | '～'
                        | '·' | '"' | '\'' | ')' | ']' | '}'
                )
            {
                break;
            }
            end = byte_idx + off + ch.len_utf8();
        }
        for b in byte_idx..end {
            protected[b] = true;
        }
    }

    let mut out = String::with_capacity(line.len());
    let mut seg_start = 0;
    let mut idx = 0;
    let mut context_char: Option<char> = None;
    while idx <= protected.len() {
        let is_protected = idx < protected.len() && protected[idx];
        let prev_protected = seg_start < protected.len() && protected[seg_start];
        if idx == protected.len() || is_protected != prev_protected {
            let seg = &line[seg_start..idx];
            if prev_protected {
                out.push_str(seg);
            } else {
                // 借用前一段最后一个字符提供语境（如 URL 后的中文逗号），
                // 转换后丢弃这个临时前缀。
                let input = match context_char {
                    Some(c) => format!("{c}{seg}"),
                    None => seg.to_owned(),
                };
                let converted = ts.convert_symbols(&input);
                let skip = if context_char.is_some() {
                    converted.chars().next().map_or(0, |c| c.len_utf8())
                } else {
                    0
                };
                out.push_str(&converted[skip..]);
            }
            context_char = seg.chars().last();
            seg_start = idx;
        }
        idx += 1;
    }
    out
}

/// 发文格式处理选项（预览与正式发文共用）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct FormatOptions {
    pub nfkc: bool,
    pub space_mode: usize,
    pub newline_mode: usize,
    pub symbol_mode: usize,
    pub letter_mode: usize,
    pub digit_mode: usize,
}

impl FormatOptions {
    pub(crate) fn from_push(p: &crate::app::PushState) -> Self {
        Self {
            nfkc: p.nfkc,
            space_mode: p.space_mode,
            newline_mode: p.newline_mode,
            symbol_mode: p.symbol_mode,
            letter_mode: p.letter_mode,
            digit_mode: p.digit_mode,
        }
    }
}

pub(crate) fn transform_text(raw: &str, opts: &FormatOptions) -> String {
    let has_post = opts.space_mode != 0
        || opts.newline_mode != 0
        || opts.symbol_mode != 0
        || opts.letter_mode != 0
        || opts.digit_mode != 0;
    if opts.nfkc {
        let normalized = crate::model::text::normalize(raw);
        if !has_post {
            return normalized;
        }
        apply_format_transforms(&normalized, opts)
    } else if !has_post {
        raw.to_owned()
    } else {
        apply_format_transforms(raw, opts)
    }
}

/// 在 NFKC 之后按“空格 → 换行 → 符号 → 英文 → 数字”的顺序完成其余转换：
/// 符号转中文/英文由 typeset-rs 逐行处理并保留空白，其余转换单遍完成。
fn apply_format_transforms(src: &str, opts: &FormatOptions) -> String {
    let stage1 = apply_space_newline(src, opts);
    let stage2 = match opts.symbol_mode {
        1 => convert_symbols_with_protection(&stage1, crate::typeset::ForceLang::Zh),
        2 => convert_symbols_with_protection(&stage1, crate::typeset::ForceLang::En),
        _ => stage1,
    };

    fn map_char(mut c: char, opts: &FormatOptions) -> Option<char> {
        if opts.symbol_mode == 3 && is_punctuation(c) {
            return None;
        }
        match opts.letter_mode {
            1 => {
                if c.is_ascii_alphabetic() {
                    c = char::from_u32(c as u32 + 0xFEE0).unwrap_or(c);
                }
            }
            2 => {
                if ('\u{FF21}'..='\u{FF3A}').contains(&c)
                    || ('\u{FF41}'..='\u{FF5A}').contains(&c)
                {
                    c = char::from_u32(c as u32 - 0xFEE0).unwrap_or(c);
                }
            }
            _ => {}
        }
        match opts.digit_mode {
            1 => {
                if c.is_ascii_digit() {
                    c = char::from_u32(c as u32 + 0xFEE0).unwrap_or(c);
                }
            }
            2 => {
                if ('\u{FF10}'..='\u{FF19}').contains(&c) {
                    c = char::from_u32(c as u32 - 0xFEE0).unwrap_or(c);
                }
            }
            _ => {}
        }
        Some(c)
    }

    let mut out = String::with_capacity(stage2.len());
    for c in stage2.chars() {
        if let Some(c) = map_char(c, opts) {
            out.push(c);
        }
    }
    out
}

/// 空格与换行处理（空格“去除”同时删掉所有空白含换行）。
fn apply_space_newline(src: &str, opts: &FormatOptions) -> String {
    let map_space = |c: char| match opts.space_mode {
        1 if c == ' ' => '\u{3000}',
        2 if c == '\u{3000}' => ' ',
        _ => c,
    };

    let mut out = String::with_capacity(src.len());
    if opts.space_mode == 3 {
        for c in src.chars() {
            if !c.is_whitespace() {
                out.push(map_space(c));
            }
        }
        return out;
    }

    let mut chars = src.chars().peekable();
    let mut prev_newline = false;
    while let Some(c) = chars.next() {
        let c = map_space(c);
        match opts.newline_mode {
            1 => {
                if is_newline_char(c) {
                    // CRLF 视为一个换行。
                    if c == '\r' && chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    if !prev_newline {
                        out.push('\n');
                    }
                    prev_newline = true;
                    continue;
                }
                prev_newline = false;
            }
            2 => {
                if is_newline_char(c) {
                    continue;
                }
            }
            _ => {}
        }
        out.push(c);
    }
    out
}

fn is_newline_char(c: char) -> bool {
    matches!(
        c,
        '\r' | '\n' | '\u{2028}' | '\u{2029}' | '\u{0085}' | '\u{000B}' | '\u{000C}'
    )
}

/// 换行处理：1 去重复（连续多个换行合并成一个 `\n`） / 2 去除（删掉所有换行）。
#[cfg(test)]
pub(crate) fn apply_newlines(text: &mut String, mode: usize) {
    match mode {
        1 => {
            let mut out = String::with_capacity(text.len());
            let mut chars = text.chars().peekable();
            let mut prev_newline = false;
            while let Some(c) = chars.next() {
                if is_newline_char(c) {
                    // CRLF 视为一个换行。
                    if c == '\r' && chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    if !prev_newline {
                        out.push('\n');
                    }
                    prev_newline = true;
                } else {
                    out.push(c);
                    prev_newline = false;
                }
            }
            *text = out;
        }
        2 => text.retain(|c| !is_newline_char(c)),
        _ => {}
    }
}

/// 英文全半角转换：1 转全角 / 2 转半角。
#[cfg(test)]
pub(crate) fn apply_letters(text: &mut String, mode: usize) {
    match mode {
        1 => {
            *text = text
                .chars()
                .map(|c| match c {
                    'A'..='Z' | 'a'..='z' => char::from_u32(c as u32 + 0xFEE0).unwrap_or(c),
                    _ => c,
                })
                .collect();
        }
        2 => {
            *text = text
                .chars()
                .map(|c| match c {
                    'Ａ'..='Ｚ' | 'ａ'..='ｚ' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
                    _ => c,
                })
                .collect();
        }
        _ => {}
    }
}

/// 数字全半角转换：1 转全角 / 2 转半角。
#[cfg(test)]
pub(crate) fn apply_digits(text: &mut String, mode: usize) {
    match mode {
        1 => {
            *text = text
                .chars()
                .map(|c| match c {
                    '0'..='9' => char::from_u32(c as u32 + 0xFEE0).unwrap_or(c),
                    _ => c,
                })
                .collect();
        }
        2 => {
            *text = text
                .chars()
                .map(|c| match c {
                    '０'..='９' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
                    _ => c,
                })
                .collect();
        }
        _ => {}
    }
}

#[cfg(test)]
pub(crate) fn apply_spaces(text: &mut String, mode: usize) {
    match mode {
        1 => {
            *text = text
                .chars()
                .map(|c| if c == ' ' { '\u{3000}' } else { c })
                .collect();
        }
        2 => {
            *text = text
                .chars()
                .map(|c| if c == '\u{3000}' { ' ' } else { c })
                .collect();
        }
        3 => {
            text.retain(|c| !c.is_whitespace());
        }
        _ => {}
    }
}

fn is_punctuation(c: char) -> bool {
    if matches!(
        c,
        '，' | '。'
            | '！'
            | '？'
            | '；'
            | '：'
            | '、'
            | '“'
            | '”'
            | '‘'
            | '’'
            | '（'
            | '）'
            | '【'
            | '】'
            | '《'
            | '》'
            | '〈'
            | '〉'
            | '「'
            | '」'
            | '『'
            | '』'
            | '…'
            | '—'
            | '～'
            | '·'
    ) || c.is_ascii_punctuation()
        || ('\u{FF61}'..='\u{FF65}').contains(&c)
    {
        return true;
    }
    let cp = c as u32;
    (0xFF01..=0xFF5E).contains(&cp)
        && char::from_u32(cp - 0xFEE0).is_some_and(|a| a.is_ascii_punctuation())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbol_conversions() {
        let mut s = "你好,世界!".to_owned();
        apply_symbols(&mut s, 1);
        assert_eq!(s, "你好，世界！");
        apply_symbols(&mut s, 2);
        assert_eq!(s, "你好,世界!");
        apply_symbols(&mut s, 3);
        assert_eq!(s, "你好世界");
    }

    #[test]
    fn symbol_language_conversion_uses_typeset_rules() {
        // 转中文：句末标点与成对括号转中文，保留空白与其它字符。
        let mut s = "你好, 世界! 用 Rust(test) 写...\n".to_owned();
        apply_symbols(&mut s, 1);
        assert_eq!(s, "你好， 世界！ 用 Rust（test） 写……\n");
        // 转英文：中文标点与括号转英文。
        apply_symbols(&mut s, 2);
        assert_eq!(s, "你好, 世界! 用 Rust(test) 写...\n");
        // 全角字母数字、书名号等不受标点转换影响。
        let mut s = "你好，“引号”《书名》ＡＢ１２。".to_owned();
        apply_symbols(&mut s, 2);
        assert_eq!(s, "你好,\"引号\"《书名》ＡＢ１２.");
    }

    #[test]
    fn symbol_conversion_protects_code_and_urls() {
        let raw = "见 https://example.com/a?b=1, 还有 `a, b!` 和\n```\nfoo, bar!\n```\n结束, 谢谢!";
        let zh = transform_text(raw, &FormatOptions { symbol_mode: 1, ..Default::default() });
        assert_eq!(
            zh,
            "见 https://example.com/a?b=1, 还有 `a, b!` 和\n```\nfoo, bar!\n```\n结束， 谢谢！"
        );
        let en = transform_text("你好，见 https://a.com/x?y=1，还有 `甲，乙。`", &FormatOptions { symbol_mode: 2, ..Default::default() });
        assert_eq!(en, "你好,见 https://a.com/x?y=1,还有 `甲，乙。`");
    }

    #[test]
    fn symbol_removal_handles_fullwidth_and_halfwidth_punctuation_without_nfkc() {
        let opts = FormatOptions {
            symbol_mode: 3,
            ..Default::default()
        };
        assert_eq!(transform_text("甲．乙＋丙＃丁｡戊､己", &opts), "甲乙丙丁戊己");
    }

    #[test]
    fn letter_and_digit_conversions() {
        let mut s = "abc 123，XY".to_owned();
        apply_letters(&mut s, 1);
        assert_eq!(s, "ａｂｃ 123，ＸＹ");
        apply_digits(&mut s, 1);
        assert_eq!(s, "ａｂｃ １２３，ＸＹ");
        apply_letters(&mut s, 2);
        assert_eq!(s, "abc １２３，XY");
        apply_digits(&mut s, 2);
        assert_eq!(s, "abc 123，XY");
    }

    #[test]
    fn newline_conversions() {
        let raw = "a\n\n\nb\r\n\r\nc\rd";
        let mut s = raw.to_owned();
        apply_newlines(&mut s, 1);
        assert_eq!(s, "a\nb\nc\nd");
        let mut s = raw.to_owned();
        apply_newlines(&mut s, 2);
        assert_eq!(s, "abcd");
        let mut s = raw.to_owned();
        apply_newlines(&mut s, 0);
        assert_eq!(s, raw);
    }

    #[test]
    fn space_conversions() {
        let mut s = "a b\u{3000}c\nd".to_owned();
        apply_spaces(&mut s, 1);
        assert_eq!(s, "a\u{3000}b\u{3000}c\nd");
        apply_spaces(&mut s, 2);
        assert_eq!(s, "a b c\nd");
        apply_spaces(&mut s, 3);
        assert_eq!(s, "abcd");
    }

    #[test]
    fn transform_text_combines_options() {
        let opts = FormatOptions {
            nfkc: true,
            space_mode: 3,
            newline_mode: 0,
            symbol_mode: 2,
            letter_mode: 1,
            digit_mode: 1,
        };
        assert_eq!(transform_text("A1 你好，世界！", &opts), "Ａ１你好,世界!");
    }

    #[test]
    fn transform_text_without_nfkc_keeps_raw_text() {
        let raw = "ａｂｃ\r\n　｡";
        assert_eq!(transform_text(raw, &FormatOptions::default()), raw);
        let opts = FormatOptions {
            nfkc: true,
            ..Default::default()
        };
        assert_eq!(transform_text(raw, &opts), "abc\n 。");
    }

    #[test]
    fn split_segments_keeps_translated_punctuation() {
        let opts = FormatOptions {
            symbol_mode: 1,
            ..Default::default()
        };
        let text = transform_text("甲乙:丙，丁", &opts);
        assert_eq!(text, "甲乙：丙，丁");
        let segs = crate::model::text::split_segments(&text, 2);
        assert_eq!(segs.concat(), "甲乙：丙，丁");
    }

    #[test]
    fn find_matches_is_case_insensitive_and_non_overlapping() {
        assert_eq!(find_matches("AbcabcABC", "abc"), vec![(0, 3), (3, 6), (6, 9)]);
        assert_eq!(find_matches("aaaa", "aa"), vec![(0, 2), (2, 4)]);
        assert_eq!(find_matches("你好世界你好", "你好"), vec![(0, 6), (12, 18)]);
        assert_eq!(find_matches("a你b", "你"), vec![(1, 4)]);
        assert_eq!(find_matches("abc", "ABCD"), Vec::new());
        assert_eq!(find_matches("abc", ""), Vec::new());
        assert_eq!(find_matches("", "a"), Vec::new());
    }

    #[test]
    fn transform_text_matches_sequential_passes() {
        fn reference(raw: &str, opts: &FormatOptions) -> String {
            let mut text = if opts.nfkc {
                crate::model::text::normalize(raw)
            } else {
                raw.to_owned()
            };
            if opts.space_mode != 0 {
                apply_spaces(&mut text, opts.space_mode);
            }
            if opts.newline_mode != 0 {
                apply_newlines(&mut text, opts.newline_mode);
            }
            if opts.symbol_mode != 0 {
                apply_symbols(&mut text, opts.symbol_mode);
            }
            if opts.letter_mode != 0 {
                apply_letters(&mut text, opts.letter_mode);
            }
            if opts.digit_mode != 0 {
                apply_digits(&mut text, opts.digit_mode);
            }
            text
        }
        let raws = [
            "A1 a,b\r\n\r\nC\tD",
            "你好，世界！\n\n 123",
            "\r\n \u{3000}abc..\r\n",
            "甲．乙＋丙＃丁｡戊､己",
            "x\n,\ny\r\nz",
        ];
        let opts_list = [
            FormatOptions::default(),
            FormatOptions { nfkc: true, ..Default::default() },
            FormatOptions { space_mode: 1, ..Default::default() },
            FormatOptions { space_mode: 2, ..Default::default() },
            FormatOptions { space_mode: 3, ..Default::default() },
            FormatOptions { newline_mode: 1, ..Default::default() },
            FormatOptions { newline_mode: 2, ..Default::default() },
            FormatOptions { symbol_mode: 1, ..Default::default() },
            FormatOptions { symbol_mode: 2, ..Default::default() },
            FormatOptions { symbol_mode: 3, ..Default::default() },
            FormatOptions { letter_mode: 1, ..Default::default() },
            FormatOptions { letter_mode: 2, ..Default::default() },
            FormatOptions { digit_mode: 1, ..Default::default() },
            FormatOptions { digit_mode: 2, ..Default::default() },
            FormatOptions { space_mode: 1, newline_mode: 1, symbol_mode: 3, letter_mode: 1, digit_mode: 1, nfkc: false },
            FormatOptions { space_mode: 2, newline_mode: 2, symbol_mode: 1, letter_mode: 2, digit_mode: 2, nfkc: false },
            FormatOptions { space_mode: 3, newline_mode: 1, symbol_mode: 2, letter_mode: 1, digit_mode: 2, nfkc: false },
            FormatOptions { space_mode: 1, newline_mode: 1, symbol_mode: 2, letter_mode: 2, digit_mode: 1, nfkc: true },
            FormatOptions { space_mode: 0, newline_mode: 1, symbol_mode: 3, letter_mode: 0, digit_mode: 0, nfkc: false },
            FormatOptions { space_mode: 3, newline_mode: 2, symbol_mode: 3, letter_mode: 1, digit_mode: 1, nfkc: true },
        ];
        for raw in raws {
            for opts in &opts_list {
                assert_eq!(
                    transform_text(raw, opts),
                    reference(raw, opts),
                    "raw={raw:?} opts={opts:?}"
                );
            }
        }
    }
}
