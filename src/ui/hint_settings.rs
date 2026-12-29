//! 提示设置窗口：标题栏文字/编码/字根提示的开关、颜色，以及动态字根码表卡片。
//! 改动即时生效，关闭窗口时写盘。
//! 窗口尺寸与控件位置全部由字体度量和内容宽度计算得出，不写死像素。

use eframe::egui::{
    self, Align, Color32, Context, FontId, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, Ui,
    UiBuilder, Vec2, ViewportCommand, ViewportId,
};

use crate::app::TypingApp;
use crate::store::config::Rgb;
use crate::store::{Config, HintCardCfg};

use crate::ui::chrome::{ACCENT, WINDOW_BG as OUTER_BG};
const CARD_BG: Color32 = Color32::from_rgb(0xF8, 0xF8, 0xF8);
const CARD_BORDER: Color32 = Color32::from_gray(200);

const SEP_H: f32 = 1.0;
/// 底部按钮距上方分隔线、距窗口下沿的间距（像素）。
const FOOTER_GAP: f32 = 5.0;

/// 提示设置窗口的视口 Id（独立于主窗口）。
fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("typing_trainer_hint_settings")
}

/// 由字体行高与 egui 样式推导出的尺寸，控件位置/宽高均据此计算。
struct Metrics {
    font: FontId,
    gap: f32,
    row_gap: f32,
    section_gap: f32,
    card_gap: f32,
    pad: f32,
    field_h: f32,
    edit_margin: Vec2,
    box_sz: f32,
    box_text_gap: f32,
    card_pad_x: f32,
    card_pad_y: f32,
    small_font_size: f32,
    color_btn_w: f32,
    label_w: f32,
    name_field_w: f32,
    field_w_browse: f32,
    field_w_plain: f32,
    browse_w: f32,
    delete_w: f32,
    add_w: f32,
    confirm_w: f32,
    close_w: f32,
    content_w: f32,
    card_inner_w: f32,
    card_h: f32,
    /// 除卡片滚动区以外的总高度（标题栏 + 开关行 + 分隔线 + 按钮栏 + 留白）。
    fixed_h: f32,
}

fn text_width(ui: &Ui, font: &FontId, text: &str) -> f32 {
    crate::ui::chrome::text_width(ui, text, font)
}

impl Metrics {
    fn new(ui: &Ui, cfg: &Config, title_h: f32) -> Self {
        let font = egui::TextStyle::Body.resolve(ui.style());
        let line_h = ui.fonts_mut(|f| f.row_height(&font)).max(1.0);
        let gap = ui.spacing().item_spacing.x.max(1.0);
        let row_gap = (line_h * 0.4).round().max(2.0);
        let section_gap = row_gap;
        let card_gap = row_gap;
        let edit_margin = Vec2::new(
            (line_h * 0.35).round().max(2.0),
            (line_h * 0.25).round().max(2.0),
        );
        let field_h = (line_h + 2.0 * edit_margin.y).max(ui.spacing().interact_size.y);
        let pad = gap;
        let box_sz = (line_h * 0.9).round().max(8.0);
        let box_text_gap = (line_h * 0.4).round().max(2.0);
        let card_pad_x = gap.round();
        let card_pad_y = (line_h * 0.35).round().max(2.0);
        let small_font_size = (font.size * 0.8).round().max(8.0);

        let check_w = |s: &str| box_sz + box_text_gap + text_width(ui, &font, s);
        let max_check_w = ["显示文字", "显示编码", "显示字根"]
            .iter()
            .map(|s| check_w(s))
            .fold(0.0_f32, f32::max);
        let color_label_w = ["文字颜色", "编码颜色", "字根颜色"]
            .iter()
            .map(|s| text_width(ui, &font, s))
            .fold(0.0_f32, f32::max);
        let color_btn_w = ui.spacing().interact_size.x;
        let small_font = FontId::proportional(small_font_size);
        let hex_w = text_width(ui, &small_font, "#FFFFFF");
        let toggle_w = max_check_w + color_label_w + color_btn_w + hex_w + 3.0 * gap;

        let labels = ["方案名：", "字根路径：", "字体路径：", "字体家族名"];
        let label_w = labels
            .iter()
            .map(|s| text_width(ui, &font, s))
            .fold(0.0_f32, f32::max)
            .ceil();

        let btn_w = |s: &str| (text_width(ui, &font, s) + 2.0 * gap).ceil();
        let browse_w = btn_w("浏览...");
        let delete_w = btn_w("删除");
        let add_w = btn_w("＋ 添加方案");
        let confirm_w = btn_w("确认");
        let close_w = btn_w("关闭");

        // 输入框自然宽度取当前配置与默认配置里最长文本推导，避免逐字输入时窗口宽度抖动。
        let defaults = Config::default().hint_cards;
        let (mut name_tw, mut field_tw) = (0.0_f32, 0.0_f32);
        for card in cfg.hint_cards.iter().chain(defaults.iter()) {
            name_tw = name_tw.max(text_width(ui, &font, &card.name));
            for text in [&card.spelling_path, &card.font_path, &card.font_family] {
                field_tw = field_tw.max(text_width(ui, &font, text));
            }
        }
        let name_w = (name_tw + 2.0 * edit_margin.x + line_h).ceil();
        let field_w = (field_tw + 2.0 * edit_margin.x + line_h).ceil();

        let display_check_w = check_w("显示");
        let name_row_w = label_w + gap + name_w + gap + display_check_w + gap + delete_w;
        let field_row_w = label_w + gap + field_w + gap + browse_w;
        let card_inner_nat = name_row_w.max(field_row_w);
        let stroke_w = 1.0;
        let card_outer_nat = card_inner_nat + 2.0 * (card_pad_x + stroke_w);

        let fallback_check_w = check_w("字根字体回退");
        let footer_w = add_w + gap + fallback_check_w + 2.0 * gap + confirm_w + gap + close_w;

        let scroll = ui.spacing().scroll;
        let scroll_allow = scroll.bar_width.max(scroll.floating_width) + scroll.bar_inner_margin;
        let content_w = toggle_w
            .max(footer_w)
            .max(card_outer_nat + scroll_allow)
            .ceil();

        let card_outer_w = (content_w - scroll_allow).max(card_outer_nat);
        let card_inner_w = (card_outer_w - 2.0 * (card_pad_x + stroke_w)).max(card_inner_nat);
        let name_field_w =
            (card_inner_w - label_w - display_check_w - delete_w - 3.0 * gap).max(name_w);
        let field_w_browse = (card_inner_w - label_w - browse_w - 2.0 * gap).max(field_w);
        let field_w_plain = (card_inner_w - label_w - gap).max(field_w);

        let header_h = 3.0 * field_h + 2.0 * row_gap;
        let card_h = 4.0 * field_h + 3.0 * row_gap + 2.0 * (card_pad_y + stroke_w);
        let fixed_h = title_h
            + pad
            + header_h
            + section_gap
            + SEP_H
            + section_gap
            + section_gap
            + SEP_H
            + FOOTER_GAP
            + field_h
            + FOOTER_GAP;

        Self {
            font,
            gap,
            row_gap,
            section_gap,
            card_gap,
            pad,
            field_h,
            edit_margin,
            box_sz,
            box_text_gap,
            card_pad_x,
            card_pad_y,
            small_font_size,
            color_btn_w,
            label_w,
            name_field_w,
            field_w_browse,
            field_w_plain,
            browse_w,
            delete_w,
            add_w,
            confirm_w,
            close_w,
            content_w,
            card_inner_w,
            card_h,
            fixed_h,
        }
    }
}

pub fn ui(ctx: &Context, app: &mut TypingApp) {
    let builder = crate::ui::chrome::window_builder(crate::ui::chrome::WindowCfg::new(
        "提示设置",
        app.hint_window_shown,
        app.always_on_top,
    ));

    ctx.show_viewport_immediate(viewport_id(), builder, |ui, _class| {
        let ctx = ui.ctx().clone();
        crate::win_edge::fix_window_top_edge("提示设置");
        // ESC 关闭本窗口：先取走事件，避免触发主窗口的暂停/最小化热键。
        let esc_close = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        app.handle_hotkeys(&ctx);
        let mut close_requested = esc_close || ctx.input(|i| i.viewport().close_requested());
        let mut any_field_focused = false;
        let mut field_committed = false;
        let mut remove_card: Option<usize> = None;
        let mut add_card = false;
        let mut changed = false;

        let current_size = ui.max_rect().size();
        ui.spacing_mut().scroll = crate::ui::typing::thin_scroll_style();
        crate::ui::chrome::apply_control_palette(ui);
        let full = ui.max_rect();
        crate::ui::chrome::paint_bg(ui, full, OUTER_BG);
        let title_h = crate::ui::chrome::draw_title_bar(ui, full, "提示设置", "hint_settings");
        let m = Metrics::new(ui, &app.cfg, title_h);

        let card_count = app.cfg.hint_cards.len() as f32;
        let cards_total_h = if card_count > 0.0 {
            card_count * m.card_h + (card_count - 1.0) * m.card_gap
        } else {
            0.0
        };
        let cards_cap = ctx
            .input(|i| i.viewport().monitor_size)
            .map(|s| s.y)
            .filter(|h| *h > 1.0)
            .map(|h| ((h * 0.85).round() - m.fixed_h).max(m.card_h))
            .unwrap_or(f32::INFINITY);
        let cards_area_h = cards_total_h.min(cards_cap);
        let desired = Vec2::new(
            (m.content_w + 2.0 * m.pad).ceil(),
            (m.fixed_h + cards_area_h).ceil(),
        );

        let content_rect = Rect::from_min_size(
            Pos2::new(full.min.x + m.pad, full.min.y + title_h + m.pad),
            Vec2::new(m.content_w, desired.y - title_h - m.pad),
        );
        let mut body_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(content_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        body_ui.spacing_mut().item_spacing = egui::vec2(m.gap, 0.0);
        body_ui.spacing_mut().scroll = crate::ui::typing::thin_scroll_style();

        // 文字 / 编码 / 字根三行开关与颜色，列宽由 Grid 统一对齐。
        egui::Grid::new("hint_toggle_grid")
            .num_columns(4)
            .spacing([m.gap, m.row_gap])
            .show(&mut body_ui, |ui| {
                changed |= toggle_row(
                    ui,
                    &mut app.cfg.show_text,
                    "显示文字",
                    "文字颜色",
                    &mut app.cfg.text_color,
                    &m,
                );
                ui.end_row();
                changed |= toggle_row(
                    ui,
                    &mut app.cfg.show_code,
                    "显示编码",
                    "编码颜色",
                    &mut app.cfg.code_color,
                    &m,
                );
                ui.end_row();
                changed |= toggle_row(
                    ui,
                    &mut app.cfg.show_roots,
                    "显示字根",
                    "字根颜色",
                    &mut app.cfg.roots_color,
                    &m,
                );
                ui.end_row();
            });

        body_ui.add_space(m.section_gap);
        separator(&mut body_ui, m.content_w);
        body_ui.add_space(m.section_gap);

        if cards_area_h > 0.0 {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height(cards_area_h)
                .id_salt("hint_cards_scroll")
                .show(&mut body_ui, |ui| {
                    crate::ui::typing::apply_scrollbar_colors(ui);
                    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                    let count = app.cfg.hint_cards.len();
                    for (i, card) in app.cfg.hint_cards.iter_mut().enumerate() {
                        egui::Frame::default()
                            .fill(CARD_BG)
                            .stroke(Stroke::new(1.0, CARD_BORDER))
                            .corner_radius(egui::CornerRadius::same(5))
                            .inner_margin(Margin {
                                left: m.card_pad_x as i8,
                                right: m.card_pad_x as i8,
                                top: m.card_pad_y as i8,
                                bottom: m.card_pad_y as i8,
                            })
                            .show(ui, |ui| {
                                ui.set_width(m.card_inner_w);
                                ui.spacing_mut().item_spacing = egui::vec2(m.gap, m.row_gap);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = m.gap;
                                    label_cell(ui, "方案名：", &m);
                                    ui.add_sized(
                                        Vec2::new(m.name_field_w, m.field_h),
                                        egui::TextEdit::singleline(&mut card.name)
                                            .margin(m.edit_margin),
                                    );
                                    changed |= check_box(ui, &mut card.show, "显示", &m);
                                    if ui
                                        .add_sized(
                                            Vec2::new(m.delete_w, m.field_h),
                                            egui::Button::new("删除"),
                                        )
                                        .clicked()
                                    {
                                        remove_card = Some(i);
                                    }
                                });
                                changed |= field_row(
                                    ui,
                                    "字根路径：",
                                    &mut card.spelling_path,
                                    Some(("文本文件", &["txt"])),
                                    &mut any_field_focused,
                                    &mut field_committed,
                                    &m,
                                );
                                changed |= field_row(
                                    ui,
                                    "字体路径：",
                                    &mut card.font_path,
                                    Some(("字体文件", &["ttf", "otf", "ttc"])),
                                    &mut any_field_focused,
                                    &mut field_committed,
                                    &m,
                                );
                                changed |= field_row(
                                    ui,
                                    "字体家族名",
                                    &mut card.font_family,
                                    None,
                                    &mut any_field_focused,
                                    &mut field_committed,
                                    &m,
                                );
                            });
                        if i + 1 < count {
                            ui.add_space(m.card_gap);
                        }
                    }
                });
        }

        body_ui.add_space(m.section_gap);
        separator(&mut body_ui, m.content_w);
        body_ui.add_space(FOOTER_GAP);
        body_ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = m.gap;
            if ui
                .add_sized(
                    Vec2::new(m.add_w, m.field_h),
                    egui::Button::new("＋ 添加方案"),
                )
                .clicked()
            {
                add_card = true;
            }
            changed |= check_box(ui, &mut app.cfg.roots_fallback, "字根字体回退", &m);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_sized(Vec2::new(m.close_w, m.field_h), egui::Button::new("关闭"))
                    .clicked()
                {
                    close_requested = true;
                }
                if ui
                    .add_sized(
                        Vec2::new(m.confirm_w, m.field_h),
                        egui::Button::new("确认"),
                    )
                    .clicked()
                {
                    close_requested = true;
                }
            });
        });

        // 窗口大小按内容计算，尺寸不符时下发调整命令（下一帧生效）。
        if (current_size - desired).length() > 0.5 {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(desired));
            ctx.request_repaint();
        }

        // 首帧已绘制，显示窗口（命令在本帧 swap_buffers 后生效）。
        if !app.hint_window_shown {
            app.hint_window_shown = true;
            // 打开时与主窗口一样按屏幕居中。
            app.center_sub_window(&ctx, desired);
            if !close_requested {
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            }
        }

        if let Some(i) = remove_card {
            if i < app.cfg.hint_cards.len() {
                let removed = app.cfg.hint_cards.remove(i);
                if app.cfg.hint_card == removed.key {
                    app.cfg.hint_card = app
                        .cfg
                        .hint_cards
                        .first()
                        .map(|c| c.key.clone())
                        .unwrap_or_default();
                }
                changed = true;
            }
        }
        if add_card {
            let mut n = 1usize;
            let key = loop {
                let k = format!("wubi{n:02}");
                if !app.cfg.hint_cards.iter().any(|c| c.key == k) {
                    break k;
                }
                n += 1;
            };
            let name = format!("方案{}", app.cfg.hint_cards.len() + 1);
            app.cfg.hint_cards.push(HintCardCfg {
                key,
                name,
                spelling_path: String::new(),
                font_path: String::new(),
                font_family: String::new(),
                show: true,
            });
            changed = true;
        }

        // 路径/字体改动在文本框失焦、点击别处或关闭窗口时应用，避免逐字重载字典。
        if close_requested {
            field_committed = true;
        }
        if (field_committed || !any_field_focused || close_requested)
            && (app.cfg.hint_cards != app.hint_applied
                || app.cfg.roots_fallback != app.hint_applied_fallback)
        {
            let mut dict_changed = false;
            let mut fonts_changed = app.cfg.roots_fallback != app.hint_applied_fallback;
            if app.cfg.hint_cards.len() != app.hint_applied.len() {
                dict_changed = true;
                fonts_changed = true;
            } else {
                for (a, b) in app.cfg.hint_cards.iter().zip(app.hint_applied.iter()) {
                    if a.key != b.key || a.spelling_path != b.spelling_path {
                        dict_changed = true;
                    }
                    if a.show != b.show
                        || a.font_path != b.font_path
                        || a.font_family != b.font_family
                    {
                        fonts_changed = true;
                    }
                }
            }
            if fonts_changed {
                app.reinstall_fonts(&ctx);
            }
            if dict_changed {
                app.reload_dict();
            }
            app.hint_applied = app.cfg.hint_cards.clone();
            app.hint_applied_fallback = app.cfg.roots_fallback;
            changed = true;
        }

        if changed {
            ctx.request_repaint();
        }
        if close_requested {
            app.show_hint_settings = false;
        }
        if !app.show_hint_settings {
            app.cfg.save();
        }
    });
}

/// 一行“开关 + 颜色”：
/// 开关勾选框 | 颜色标签 | 色块按钮 | 十六进制值。
fn toggle_row(
    ui: &mut Ui,
    checked: &mut bool,
    label: &str,
    color_label: &str,
    color: &mut Rgb,
    m: &Metrics,
) -> bool {
    let mut changed = check_box(ui, checked, label, m);
    ui.label(color_label);
    let mut rgb = [color.0, color.1, color.2];
    let btn_w = m.color_btn_w;
    let btn = ui
        .allocate_ui_with_layout(
            Vec2::new(btn_w, m.field_h),
            Layout::left_to_right(Align::Center),
            |ui| ui.color_edit_button_srgb(&mut rgb),
        )
        .inner;
    if btn.changed() {
        *color = Rgb(rgb[0], rgb[1], rgb[2]);
        changed = true;
    }
    ui.label(
        RichText::new(format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]))
            .size(m.small_font_size)
            .color(Color32::GRAY),
    );
    changed
}

fn separator(ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, SEP_H), Sense::hover());
    let color = ui.visuals().widgets.noninteractive.bg_stroke.color;
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(SEP_H, color),
    );
}

fn label_cell(ui: &mut Ui, text: &str, m: &Metrics) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(m.label_w, m.field_h), Sense::hover());
    ui.painter().text(
        Pos2::new(rect.left(), rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        m.font.clone(),
        ui.visuals().text_color(),
    );
}

#[allow(clippy::too_many_arguments)]
fn field_row(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    pick: Option<(&str, &[&str])>,
    any_field_focused: &mut bool,
    field_committed: &mut bool,
    m: &Metrics,
) -> bool {
    let mut changed = false;
    let field_w = if pick.is_some() { m.field_w_browse } else { m.field_w_plain };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = m.gap;
        label_cell(ui, label, m);
        let resp = ui.add_sized(
            Vec2::new(field_w, m.field_h),
            egui::TextEdit::singleline(value).margin(m.edit_margin),
        );
        if resp.has_focus() {
            *any_field_focused = true;
        }
        if resp.lost_focus() {
            *field_committed = true;
        }
        changed |= resp.changed();
        if let Some((name, exts)) = pick {
            if ui
                .add_sized(Vec2::new(m.browse_w, m.field_h), egui::Button::new("浏览..."))
                .clicked()
            {
                let mut dlg = rfd::FileDialog::new().add_filter(name, exts);
                let dir = if value.trim().is_empty() {
                    crate::dict::loader::resolve_path("字根编码")
                } else {
                    crate::dict::loader::resolve_path(value)
                        .parent()
                        .map(std::path::Path::to_path_buf)
                        .unwrap_or_default()
                };
                if dir.is_dir() {
                    dlg = dlg.set_directory(dir);
                }
                if let Some(path) = dlg.pick_file() {
                    *value = path.display().to_string();
                    changed = true;
                }
            }
        }
    });
    changed
}

/// 与发文窗口一致的勾选框：方框 + 文字，勾上后填强调色并画白色对勾。
fn check_box(ui: &mut Ui, checked: &mut bool, label: &str, m: &Metrics) -> bool {
    let text_w = text_width(ui, &m.font, label);
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(m.box_sz + m.box_text_gap + text_w, m.field_h),
        Sense::click(),
    );
    let mut changed = false;
    if resp.clicked() {
        *checked = !*checked;
        changed = true;
    }
    let bx = Rect::from_center_size(
        Pos2::new(rect.left() + m.box_sz * 0.5, rect.center().y),
        Vec2::splat(m.box_sz),
    );
    let radius = (m.box_sz * 0.21).round().max(1.0) as u8;
    if *checked {
        ui.painter()
            .rect_filled(bx, egui::CornerRadius::same(radius), ACCENT);
        let c = bx.center();
        let sw = (m.box_sz * 0.115).max(1.2);
        let stroke = Stroke::new(sw, Color32::WHITE);
        ui.painter().line_segment(
            [
                Pos2::new(c.x - m.box_sz * 0.25, c.y + m.box_sz * 0.02),
                Pos2::new(c.x - m.box_sz * 0.07, c.y + m.box_sz * 0.20),
            ],
            stroke,
        );
        ui.painter().line_segment(
            [
                Pos2::new(c.x - m.box_sz * 0.07, c.y + m.box_sz * 0.20),
                Pos2::new(c.x + m.box_sz * 0.27, c.y - m.box_sz * 0.19),
            ],
            stroke,
        );
    } else {
        ui.painter().rect(
            bx,
            egui::CornerRadius::same(radius),
            Color32::WHITE,
            Stroke::new(1.0, Color32::from_gray(170)),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().text(
        Pos2::new(bx.right() + m.box_text_gap, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        m.font.clone(),
        ui.visuals().text_color(),
    );
    changed
}
