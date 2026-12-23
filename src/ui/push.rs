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
use crate::model::{ConditionMetric, ElseAction, Mode};

/// 发文窗口的视口 Id（独立于主窗口）。
fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("typing_trainer_push")
}

/// 符号替换下拉选项。
pub const SYMBOL_MODES: [&str; 4] = ["不处理", "标点转英文", "标点转中文", "去除标点"];

use crate::ui::chrome::{text_width, OUTER_BG};
const SEARCH_BG: Color32 = Color32::from_rgb(0xF4, 0xF4, 0xF4);
const PANEL_BG: Color32 = Color32::from_rgb(0xEB, 0xEC, 0xF0);
const BORDER: Color32 = Color32::from_gray(160);
const SELECT_BG: Color32 = Color32::from_rgb(0xCC, 0xE4, 0xFF);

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

fn check_button_width(ui: &Ui, label: &str, m: &Metrics) -> f32 {
    m.icon_w + m.row_text_pad + text_width(ui, label, &m.font) + 2.0 * m.button_pad.x
}

pub fn ui(ctx: &Context, app: &mut TypingApp) {
    // 首次打开先隐藏窗口，首帧绘制完成后再显示，避免闪烁。
    let builder = crate::ui::chrome::window_builder(crate::ui::chrome::WindowCfg {
        size: Some([700.0, 540.0]),
        min_size: Some([600.0, 420.0]),
        resizable: true,
        ..crate::ui::chrome::WindowCfg::new("发文", app.push_window_shown, app.always_on_top)
    });

    ctx.show_viewport_immediate(viewport_id(), builder, |ui, _class| {
        let vctx = ui.ctx().clone();
        crate::win_edge::fix_window_top_edge("发文");
        app.handle_hotkeys(&vctx);
        let close_requested = vctx.input(|i| i.viewport().close_requested());

        // 下方选择项与数值随时同步到配置，退出时持久化。
        app.cfg.chars_per_segment = app.push.chars_per_segment;
        app.cfg.shuffle = app.push.shuffle;
        app.cfg.remove_spaces = app.push.remove_spaces;
        app.cfg.record_history = app.push.record_history;
        app.cfg.mode = app.push.mode;
        app.cfg.scheme = app.push.scheme;
        app.cfg.hint_card = app.push.scheme.key().to_owned();
        app.cfg.symbol_mode = app.push.symbol_mode;
        app.cfg.auto_rule_enabled = app.push.auto_rule_enabled;
        app.cfg.cond_metric1 = app.push.cond_metric1;
        app.cfg.cond_value1 = app.push.cond_value1;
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

        let bottom_h = m.row_h + m.gap + m.row_h + m.gap + m.btn_h;
        let min_top_h = m.search_h + m.inner_gap + m.list_row_h * 4.0 + 2.0 * m.panel_pad;
        let top_h = (body_ui.available_height() - bottom_h).max(min_top_h);

        draw_top(app, &mut body_ui, top_h, &m);
        draw_stats_row(app, &mut body_ui, &m);
        draw_condition_row(app, &mut body_ui, &m);
        draw_button_row(app, &mut body_ui, &m);

        // 首帧已绘制，显示窗口（命令在本帧 swap_buffers 后生效）。
        if !app.push_window_shown {
            app.push_window_shown = true;
            if !close_requested {
                vctx.send_viewport_cmd(ViewportCommand::Visible(true));
            }
        }

        if close_requested || app.push.start_requested.is_some() {
            app.show_push = false;
        }
    });
}

/// 上半区：左侧列表（剪切板 + 文章）+ 右侧可编辑文本区，占满 top_h。
fn draw_top(app: &mut TypingApp, ui: &mut Ui, top_h: f32, m: &Metrics) {
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), top_h),
        Sense::hover(),
    );

    // 列表宽度按最长文件名计算，并限制在可用宽度内，剩余空间归右侧内容区。
    let widest = std::iter::once("剪切板")
        .chain(app.push.articles.iter().map(|t| t.name.as_str()))
        .map(|name| text_width(ui, name, &m.font))
        .fold(0.0_f32, f32::max);
    let min_list_w = max_text_width(ui, ["剪切板", "搜索"].into_iter(), &m.font)
        + 2.0 * m.row_text_pad
        + m.scroll_allow;
    let max_list_w = ((rect.width() - m.pane_gap) / 3.0).max(min_list_w);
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
    let mut entries: Vec<(usize, String)> = Vec::new();
    if matches("剪切板") {
        entries.push((0, "剪切板".to_owned()));
    }
    for (i, t) in app.push.articles.iter().enumerate() {
        if matches(&t.name) {
            entries.push((i + 1, t.name.clone()));
        }
    }

    let font = m.font.clone();
    let widest = entries
        .iter()
        .map(|(_, name)| text_width(&list_ui, name, &font))
        .fold(0.0_f32, f32::max);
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
                    name,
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

/// 右侧文本区：顶部内容搜索框，下方可直接编辑，字号比界面默认大 1。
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

    // —— 文本编辑区 ——
    let editor_rect = Rect::from_min_max(
        Pos2::new(inner.left(), search_rect.max.y + m.inner_gap),
        inner.max,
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

/// 第一行：总字数 / 五笔方案 / 打字模式 / 去除空格 / 符号替换 / 不处理。
fn draw_stats_row(app: &mut TypingApp, ui: &mut Ui, m: &Metrics) {
    let count = app.push.text.chars().filter(|c| !c.is_whitespace()).count();
    let scheme_w = combo_width(ui, WubiScheme::ALL.iter().map(|s| s.label()), m);
    let mode_w = combo_width(ui, Mode::ALL.iter().map(|x| x.label()), m);
    let symbol_w = combo_width(ui, SYMBOL_MODES.iter().copied(), m);
    let symbol_btn_w = button_width(ui, "符号替换：", m);
    let remove_w = check_button_width(ui, "去除空格", m);
    let record_w = check_button_width(ui, "记录成绩", m);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = m.gap;
        ui.label(format!("总字数: {count}"));
        ui.add_space(m.inner_gap);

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

        if check_button(
            ui,
            "记录成绩",
            &app.push.record_history,
            record_w,
            m.small_btn_h,
            m,
        )
        .on_hover_text("选中后，每段打完成绩会追加记录到 history.jsonl")
        .clicked()
        {
            app.push.record_history = !app.push.record_history;
            app.cfg.record_history = app.push.record_history;
            app.cfg.save();
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let cur = SYMBOL_MODES[app.push.symbol_mode.min(SYMBOL_MODES.len() - 1)];
            egui::ComboBox::from_id_salt("push_symbol_mode")
                .selected_text(cur)
                .width(symbol_w)
                .show_ui(ui, |ui| {
                    for (i, label) in SYMBOL_MODES.iter().enumerate() {
                        ui.selectable_value(&mut app.push.symbol_mode, i, *label);
                    }
                });

            if ui
                .add_sized(
                    [symbol_btn_w, m.small_btn_h],
                    egui::Button::new("符号替换："),
                )
                .clicked()
            {
                let mode = app.push.symbol_mode;
                if mode != 0 {
                    apply_symbols(&mut app.push.text, mode);
                }
            }

            if check_button(
                ui,
                "去除空格",
                &app.push.remove_spaces,
                remove_w,
                m.small_btn_h,
                m,
            )
            .on_hover_text("选中后，点击“分段练习/练习全文”时先去除空格再发文")
            .clicked()
            {
                app.push.remove_spaces = !app.push.remove_spaces;
            }
        });
    });
}

/// 第二行（原版保留）：每段字数 / 开启换段条件 / 条件一 / 条件二 / 自动换段 否则 动作。
fn draw_condition_row(app: &mut TypingApp, ui: &mut Ui, m: &Metrics) {
    let seg_w = (text_width(ui, "500字", &m.font) + 2.0 * m.button_pad.x)
        .max(ui.spacing().interact_size.x);
    let val1_w = (text_width(ui, &format!("{:.2}", app.push.cond_value1), &m.font)
        + 2.0 * m.button_pad.x)
        .max(text_width(ui, "000.00", &m.font) + 2.0 * m.button_pad.x);
    let val2_w = (text_width(ui, &format!("{:.2}", app.push.cond_value2), &m.font)
        + 2.0 * m.button_pad.x)
        .max(text_width(ui, "000.00", &m.font) + 2.0 * m.button_pad.x);
    let metric_w = combo_width(ui, ConditionMetric::ALL.iter().map(|x| x.label()), m);
    let else_w = combo_width(ui, ElseAction::ALL.iter().map(|x| x.label()), m);
    let check_w = check_button_width(ui, "开启", m);
    let ge_w = text_width(ui, ">=", &m.font);
    let le_w = text_width(ui, "<=", &m.font);
    let auto_w = text_width(ui, "自动换段", &m.font);
    let else_label_w = text_width(ui, "否则", &m.font);

    let widths = [
        seg_w, check_w, metric_w, ge_w, val1_w, metric_w, le_w, val2_w, auto_w, else_label_w,
        else_w,
    ];
    let total: f32 = widths.iter().sum();
    let spaces = (widths.len() - 1) as f32;
    let min_gap = (m.line_h * 0.15).max(1.0);
    let row_gap = ((ui.available_width() - total) / spaces).clamp(min_gap, m.gap);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = row_gap;
        ui.add_sized(
            [seg_w, m.row_h],
            egui::DragValue::new(&mut app.push.chars_per_segment)
                .range(1..=500)
                .speed(1)
                .suffix("字"),
        );

        if check_button(
            ui,
            "开启",
            &app.push.auto_rule_enabled,
            check_w,
            m.row_h,
            m,
        )
        .on_hover_text("打完后按后面设置的条件处理")
        .clicked()
        {
            app.push.auto_rule_enabled = !app.push.auto_rule_enabled;
        }

        let cur1 = app.push.cond_metric1.label();
        egui::ComboBox::from_id_salt("push_cond_metric1")
            .selected_text(cur1)
            .width(metric_w)
            .show_ui(ui, |ui| {
                for m in ConditionMetric::ALL {
                    ui.selectable_value(&mut app.push.cond_metric1, m, m.label());
                }
            });

        ui.label(">=");

        ui.add_sized(
            [val1_w, m.row_h],
            egui::DragValue::new(&mut app.push.cond_value1)
                .range(-1e9..=1e9)
                .speed(0.1)
                .fixed_decimals(2),
        );

        let cur2 = app.push.cond_metric2.label();
        egui::ComboBox::from_id_salt("push_cond_metric2")
            .selected_text(cur2)
            .width(metric_w)
            .show_ui(ui, |ui| {
                for m in ConditionMetric::ALL {
                    ui.selectable_value(&mut app.push.cond_metric2, m, m.label());
                }
            });

        ui.label("<=");

        ui.add_sized(
            [val2_w, m.row_h],
            egui::DragValue::new(&mut app.push.cond_value2)
                .range(-1e9..=1e9)
                .speed(0.1)
                .fixed_decimals(2),
        );

        ui.label("自动换段");
        ui.label("否则");

        let cur_else = app.push.else_action.label();
        egui::ComboBox::from_id_salt("push_else_action")
            .selected_text(cur_else)
            .width(else_w)
            .show_ui(ui, |ui| {
                for a in ElseAction::ALL {
                    ui.selectable_value(&mut app.push.else_action, a, a.label());
                }
            });
    });
}

/// 第三行：乱序 / 分段练习 / 练习全文（三等分可用宽度）。
fn draw_button_row(app: &mut TypingApp, ui: &mut Ui, m: &Metrics) {
    let avail = ui.available_width();
    let gap = m.gap;
    let min_btn_w = check_button_width(ui, "乱序", m)
        .max(button_width(ui, "分段练习", m))
        .max(button_width(ui, "练习全文", m));
    let btn_w = ((avail - gap * 2.0) / 3.0).max(min_btn_w);
    let can_start = !app.push.text.trim().is_empty();

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;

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
                egui::Button::new(RichText::new("分段练习").strong())
                    .min_size(Vec2::new(btn_w, m.btn_h)),
            )
            .clicked()
        {
            app.push.start_requested = Some(StartKind::Segments);
        }

        if ui
            .add_enabled(
                can_start,
                egui::Button::new(RichText::new("练习全文").strong())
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
    painter.rect(
        rect,
        vis.corner_radius,
        vis.weak_bg_fill,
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
    let radius = (box_sz * 0.21).round().max(1.0) as u8;
    let accent = Color32::from_rgb(0x20, 0x60, 0xC0);
    if *checked {
        painter.rect_filled(box_rect, CornerRadius::same(radius), accent);
        let c = box_rect.center();
        let sw = (box_sz * 0.115).max(1.2);
        painter.line_segment(
            [
                Pos2::new(c.x - box_sz * 0.25, c.y + box_sz * 0.02),
                Pos2::new(c.x - box_sz * 0.07, c.y + box_sz * 0.20),
            ],
            Stroke::new(sw, Color32::WHITE),
        );
        painter.line_segment(
            [
                Pos2::new(c.x - box_sz * 0.07, c.y + box_sz * 0.20),
                Pos2::new(c.x + box_sz * 0.27, c.y - box_sz * 0.19),
            ],
            Stroke::new(sw, Color32::WHITE),
        );
    } else {
        painter.rect(
            box_rect,
            CornerRadius::same(radius),
            Color32::WHITE,
            Stroke::new(1.0, Color32::from_gray(170)),
            StrokeKind::Inside,
        );
    }
    painter.text(
        Pos2::new(box_rect.right() + gap, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        text_color,
    );
    resp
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
}
