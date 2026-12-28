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

/// 符号替换下拉选项。
pub const SYMBOL_MODES: [&str; 4] = ["不处理", "转英文", "转中文", "去除"];
/// 字符（字母数字）全半角下拉选项。
pub const CHAR_MODES: [&str; 3] = ["不处理", "转全角", "转半角"];
/// 空格处理下拉选项。
pub const SPACE_MODES: [&str; 4] = ["不处理", "转全角", "转半角", "去除"];

use crate::ui::chrome::{text_width, OUTER_BG};
const SEARCH_BG: Color32 = Color32::from_rgb(0xF4, 0xF4, 0xF4);
const PANEL_BG: Color32 = Color32::from_rgb(0xEB, 0xEC, 0xF0);
const BORDER: Color32 = Color32::from_gray(160);
const SELECT_BG: Color32 = Color32::from_rgb(0xCC, 0xE4, 0xFF);

/// 发文窗口高度固定；宽度按各行内容自动计算。
const PUSH_HEIGHT: f32 = 540.0;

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

        // 下方选择项与数值随时同步到配置，退出时持久化。
        app.cfg.chars_per_segment = app.push.chars_per_segment;
        app.cfg.shuffle = app.push.shuffle;
        app.cfg.space_mode = app.push.space_mode;
        app.cfg.char_mode = app.push.char_mode;
        app.cfg.record_history = app.push.record_history;
        app.cfg.mode = app.push.mode;
        app.cfg.scheme = app.push.scheme;
        app.cfg.hint_card = app.push.scheme.key().to_owned();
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

        if close_requested || app.push.start_requested.is_some() {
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
/// 底部为空格 / 标点 / 字符处理下拉与原文/预览切换胶囊。搜索框有内容时，文本区中所有匹配项以黄底高亮。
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

    // —— 底部处理方式下拉 ——
    let controls_rect = Rect::from_min_max(
        Pos2::new(inner.left(), inner.max.y - m.row_h),
        inner.max,
    );
    let space_w = prefixed_combo_width(ui, "空格：", &SPACE_MODES, m);
    let symbol_w = prefixed_combo_width(ui, "标点：", &SYMBOL_MODES, m);
    let char_w = prefixed_combo_width(ui, "字符：", &CHAR_MODES, m);
    let mut controls_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(controls_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    controls_ui.spacing_mut().item_spacing.x = m.gap;

    let cur_space = SPACE_MODES[app.push.space_mode.min(SPACE_MODES.len() - 1)];
    egui::ComboBox::from_id_salt("push_space_mode")
        .selected_text(format!("空格：{cur_space}"))
        .width(space_w)
        .show_ui(&mut controls_ui, |ui| {
            for (i, label) in SPACE_MODES.iter().enumerate() {
                ui.selectable_value(&mut app.push.space_mode, i, *label);
            }
        });

    let cur = SYMBOL_MODES[app.push.symbol_mode.min(SYMBOL_MODES.len() - 1)];
    egui::ComboBox::from_id_salt("push_symbol_mode")
        .selected_text(format!("标点：{cur}"))
        .width(symbol_w)
        .show_ui(&mut controls_ui, |ui| {
            for (i, label) in SYMBOL_MODES.iter().enumerate() {
                ui.selectable_value(&mut app.push.symbol_mode, i, *label);
            }
        });

    let cur_char = CHAR_MODES[app.push.char_mode.min(CHAR_MODES.len() - 1)];
    egui::ComboBox::from_id_salt("push_char_mode")
        .selected_text(format!("字符：{cur_char}"))
        .width(char_w)
        .show_ui(&mut controls_ui, |ui| {
            for (i, label) in CHAR_MODES.iter().enumerate() {
                ui.selectable_value(&mut app.push.char_mode, i, *label);
            }
        });

    controls_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        draw_preview_switch(ui, app, m);
    });

    let mut preview_text = app.push.preview.then(|| {
        transform_text(
            &app.push.text,
            app.push.space_mode,
            app.push.symbol_mode,
            app.push.char_mode,
        )
    });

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
    // 高亮区间按“文本 + 查询词”缓存：rank 排版每帧都会重跑，命中缓存时省掉全文折叠。
    let match_cache = &app.push.match_cache;

    let editor_color = editor_ui.visuals().text_color();
    let highlight_bg = Color32::from_rgb(0xFF, 0xE3, 0x7A);
    let edit_margin = egui::Margin::symmetric(
        m.panel_pad.round() as i8,
        m.button_pad.y.round() as i8,
    );

    let editor_id = egui::Id::unique("push_editor");
    crate::ui::typing::apply_scrollbar_colors(&mut editor_ui);
    egui::ScrollArea::vertical()
        .id_salt("push_editor_scroll")
        .auto_shrink([false, false])
        .show(&mut editor_ui, |ui| {
            crate::ui::typing::apply_scrollbar_colors(ui);
            let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                let text = buf.as_str();
                let base = egui::text::TextFormat {
                    font_id: editor_font.clone(),
                    color: editor_color,
                    ..Default::default()
                };
                let mut job = egui::text::LayoutJob::default();
                job.wrap.max_width = wrap_width;
                job.keep_trailing_whitespace = true;
                let mut pos = 0usize;
                let mut cache = match_cache.borrow_mut();
                if cache.0 != text || cache.1 != query {
                    cache.2 = find_matches(text, &query);
                    cache.0 = text.to_owned();
                    cache.1 = query.clone();
                }
                for &(start, end) in &cache.2 {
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
                ui.fonts_mut(|f| f.layout_job(job))
            };

            if let Some(preview) = preview_text.as_mut() {
                egui::TextEdit::multiline(preview)
                    .id(editor_id)
                    .font(editor_font.clone())
                    .frame(egui::Frame::NONE)
                    .margin(edit_margin)
                    .desired_width(f32::INFINITY)
                    .desired_rows(rows)
                    .interactive(false)
                    .layouter(&mut layouter)
                    .show(ui);
            } else {
                egui::TextEdit::multiline(&mut app.push.text)
                    .id(editor_id)
                    .font(editor_font.clone())
                    .frame(egui::Frame::NONE)
                    .margin(edit_margin)
                    .desired_width(f32::INFINITY)
                    .desired_rows(rows)
                    .lock_focus(true)
                    .layouter(&mut layouter)
                    .show(ui);
            }
        });
}

/// 不区分大小写地查找 query 在 text 中所有不重叠匹配的字节区间。
fn find_matches(text: &str, query: &str) -> Vec<(usize, usize)> {
    let needle: Vec<char> = query
        .chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let hay: Vec<(usize, char)> = text
        .char_indices()
        .map(|(i, c)| (i, c.to_lowercase().next().unwrap_or(c)))
        .collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + needle.len() <= hay.len() {
        if hay[i..i + needle.len()]
            .iter()
            .map(|(_, c)| *c)
            .eq(needle.iter().copied())
        {
            let start = hay[i].0;
            let end_idx = i + needle.len();
            let end = if end_idx < hay.len() {
                hay[end_idx].0
            } else {
                text.len()
            };
            out.push((start, end));
            i = end_idx;
        } else {
            i += 1;
        }
    }
    out
}

/// 第一行：总字数 / 五笔方案 / 打字模式 / 每段字数 / 换段方式胶囊（最右）。
/// 返回该行内容的自然宽度（用于计算窗口宽度）。
fn draw_stats_row(app: &mut TypingApp, ui: &mut Ui, m: &Metrics) -> f32 {
    let count = app.push.text.chars().filter(|c| !c.is_whitespace()).count();
    let count_w = text_width(ui, &format!("总字数: {count}"), &m.font);
    let seg_label_w = text_width(ui, "每段字数：", &m.font);
    let scheme_w = combo_width(ui, WubiScheme::ALL.iter().map(|s| s.label()), m);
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

        let cur_scheme = app.push.scheme.label();
        egui::ComboBox::from_id_salt("push_scheme")
            .selected_text(cur_scheme)
            .width(scheme_w)
            .show_ui(ui, |ui| {
                for scheme in WubiScheme::ALL {
                    ui.selectable_value(&mut app.push.scheme, scheme, scheme.label());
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

/// 换段方式胶囊选中段的底色：比主强调色浅一些。
const SWITCH_ACCENT: Color32 = Color32::from_rgb(0x5E, 0x93, 0xE0);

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

fn preview_switch_segment_widths(ui: &Ui, m: &Metrics) -> (f32, f32) {
    let pad = crate::app::SEG_TEXT_PAD;
    let w1 = (text_width(ui, PREVIEW_LABELS[0], &m.font) + 2.0 * pad).round();
    let w2 = (text_width(ui, PREVIEW_LABELS[1], &m.font) + 2.0 * pad).round();
    (w1, w2)
}

/// 编辑区底部控件行所需宽度（空格/标点/字符下拉 + 原文/预览胶囊 + 间距）。
fn editor_controls_width(ui: &Ui, m: &Metrics) -> f32 {
    let space_w = prefixed_combo_width(ui, "空格：", &SPACE_MODES, m);
    let symbol_w = prefixed_combo_width(ui, "标点：", &SYMBOL_MODES, m);
    let char_w = prefixed_combo_width(ui, "字符：", &CHAR_MODES, m);
    let (w1, w2) = preview_switch_segment_widths(ui, m);
    let preview_w = w1 + w2 + 2.0 * crate::app::SEG_PAD;
    space_w + symbol_w + char_w + preview_w + 3.0 * m.gap
}

/// 预览方式胶囊：左段「原文」，右段「预览」，点哪段切到哪段。
fn draw_preview_switch(ui: &mut Ui, app: &mut TypingApp, m: &Metrics) {
    let font = m.font.clone();
    let (w1, w2) = preview_switch_segment_widths(ui, m);
    let pad = crate::app::SEG_PAD;
    let seg_h = m.line_h;
    let total_h = seg_h + 2.0 * pad;
    let total_w = w1 + w2 + 2.0 * pad;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(
        rect,
        CornerRadius::same((total_h * 0.5) as u8),
        Color32::from_gray(226),
    );
    let radius = CornerRadius::same((seg_h * 0.5) as u8);
    let left = Rect::from_min_size(
        Pos2::new(rect.left() + pad, rect.top() + pad),
        Vec2::new(w1, seg_h),
    );
    let right = Rect::from_min_size(
        Pos2::new(left.right(), left.top()),
        Vec2::new(w2, seg_h),
    );
    let preview = app.push.preview;
    let left_resp = ui.interact(left, ui.scope_id().with("push_preview_original"), Sense::click());
    let right_resp = ui.interact(right, ui.scope_id().with("push_preview_preview"), Sense::click());
    if !preview {
        painter.rect_filled(left, radius, SWITCH_ACCENT);
    } else if left_resp.hovered() {
        painter.rect_filled(left, radius, Color32::from_gray(238));
    }
    if preview {
        painter.rect_filled(right, radius, SWITCH_ACCENT);
    } else if right_resp.hovered() {
        painter.rect_filled(right, radius, Color32::from_gray(238));
    }

    let left_color = if preview { Color32::from_gray(90) } else { Color32::WHITE };
    let right_color = if preview { Color32::WHITE } else { Color32::from_gray(90) };
    painter.text(
        capsule_text_center(left, m),
        Align2::CENTER_CENTER,
        PREVIEW_LABELS[0],
        font.clone(),
        left_color,
    );
    painter.text(
        capsule_text_center(right, m),
        Align2::CENTER_CENTER,
        PREVIEW_LABELS[1],
        font,
        right_color,
    );

    if left_resp.clicked() {
        app.push.preview = false;
    }
    if right_resp.clicked() {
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
        Color32::from_gray(226),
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
            painter.rect_filled(seg, radius, Color32::from_gray(238));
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
    // 未选中时统一使用 #F4F4F4 底色。
    let fill = if *checked {
        vis.weak_bg_fill
    } else {
        Color32::from_rgb(0xF4, 0xF4, 0xF4)
    };
    painter.rect(
        rect,
        vis.corner_radius,
        fill,
        vis.bg_stroke,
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

pub(crate) fn apply_symbols(text: &mut String, mode: usize) {
    match mode {
        1 => {
            *text = text
                .chars()
                .map(|c| match c {
                    '，' => ',',
                    '。' => '.',
                    '！' => '!',
                    '？' => '?',
                    '；' => ';',
                    '：' => ':',
                    '、' => ',',
                    '“' | '”' => '"',
                    '‘' | '’' => '\'',
                    '（' => '(',
                    '）' => ')',
                    '【' | '】' => '[',
                    '《' | '》' | '〈' | '〉' => '<',
                    '「' | '」' | '『' | '』' => '"',
                    '—' | '…' => '-',
                    '～' => '~',
                    '＠' => '@',
                    '＃' => '#',
                    '＆' => '&',
                    '％' => '%',
                    '￥' => '$',
                    '·' => '.',
                    _ => c,
                })
                .collect();
        }
        2 => {
            *text = text
                .chars()
                .map(|c| match c {
                    ',' => '，',
                    '.' => '。',
                    '!' => '！',
                    '?' => '？',
                    ';' => '；',
                    ':' => '：',
                    '(' => '（',
                    ')' => '）',
                    '[' => '【',
                    ']' => '】',
                    '"' => '“',
                    '\'' => '‘',
                    _ => c,
                })
                .collect();
        }
        3 => {
            text.retain(|c| !is_punctuation(c));
        }
        _ => {}
    }
}

pub(crate) fn transform_text(
    raw: &str,
    space_mode: usize,
    symbol_mode: usize,
    char_mode: usize,
) -> String {
    let mut text = crate::model::text::normalize(raw);
    if space_mode != 0 {
        apply_spaces(&mut text, space_mode);
    }
    if symbol_mode != 0 {
        apply_symbols(&mut text, symbol_mode);
    }
    if char_mode != 0 {
        apply_chars(&mut text, char_mode);
    }
    text
}

pub(crate) fn apply_chars(text: &mut String, mode: usize) {
    match mode {
        1 => *text = text.chars().map(to_fullwidth_alnum).collect(),
        2 => *text = text.chars().map(to_halfwidth_alnum).collect(),
        _ => {}
    }
}

fn to_fullwidth_alnum(c: char) -> char {
    match c {
        '0'..='9' | 'A'..='Z' | 'a'..='z' => {
            char::from_u32(c as u32 + 0xFEE0).unwrap_or(c)
        }
        _ => c,
    }
}

fn to_halfwidth_alnum(c: char) -> char {
    match c {
        '０'..='９' | 'Ａ'..='Ｚ' | 'ａ'..='ｚ' => {
            char::from_u32(c as u32 - 0xFEE0).unwrap_or(c)
        }
        _ => c,
    }
}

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
    matches!(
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbol_conversions() {
        let mut s = "你好，世界！".to_owned();
        apply_symbols(&mut s, 1);
        assert_eq!(s, "你好,世界!");
        apply_symbols(&mut s, 2);
        assert_eq!(s, "你好，世界！");
        apply_symbols(&mut s, 3);
        assert_eq!(s, "你好世界");
    }

    #[test]
    fn char_conversions() {
        let mut s = "abc 123，XY".to_owned();
        apply_chars(&mut s, 1);
        assert_eq!(s, "ａｂｃ １２３，ＸＹ");
        apply_chars(&mut s, 2);
        assert_eq!(s, "abc 123，XY");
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
        assert_eq!(transform_text("A1 你好，世界！", 3, 1, 1), "Ａ１你好,世界!");
    }
}
