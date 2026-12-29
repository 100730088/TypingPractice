//! 界面设置窗口（独立小窗口）：字体/字号/字体颜色/背景颜色、每行字数、示例框/输入框/记录行数。
//! 窗口尺寸按内容实测结果自动调整，控件位置全部由布局计算得出。

use eframe::egui::{
    self, Context, Pos2, Rect, Sense, Stroke, Ui, Vec2, ViewportCommand, ViewportId,
};

use crate::app::TypingApp;
use crate::dict::fonts::{self, FontChoice};
use crate::store::config::Rgb;

/// 关闭按钮下方到窗口底边的留白（像素）。
const BOTTOM_GAP: f32 = 5.0;

use crate::ui::chrome::{ACCENT, WINDOW_BG as OUTER_BG};

/// 界面设置里可编辑的四组颜色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorTarget {
    CompareText,
    CompareBg,
    InputText,
    InputBg,
}

impl ColorTarget {
    fn label(self) -> &'static str {
        match self {
            Self::CompareText => "示例区字体颜色",
            Self::CompareBg => "示例区背景颜色",
            Self::InputText => "输入区字体颜色",
            Self::InputBg => "输入区背景颜色",
        }
    }

    fn get(self, cfg: &crate::store::Config) -> Rgb {
        match self {
            Self::CompareText => cfg.compare_color,
            Self::CompareBg => cfg.compare_bg,
            Self::InputText => cfg.input_color,
            Self::InputBg => cfg.input_bg,
        }
    }

    fn set(self, cfg: &mut crate::store::Config, c: Rgb) {
        match self {
            Self::CompareText => cfg.compare_color = c,
            Self::CompareBg => cfg.compare_bg = c,
            Self::InputText => cfg.input_color = c,
            Self::InputBg => cfg.input_bg = c,
        }
    }
}

/// 设置窗口的视口 Id（独立于主窗口）。
fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of("typing_trainer_settings")
}

/// 颜色选择窗口的视口 Id。
fn color_viewport_id() -> ViewportId {
    ViewportId::from_hash_of("typing_trainer_color_picker")
}

/// 在窗口内留出一圈内边距的内容区，返回的子 Ui 的 min_rect 即真实内容尺寸。
fn content_ui(ui: &mut Ui, full: Rect, pad_x: f32, pad_top: f32, pad_bottom: f32) -> Ui {
    let rect = Rect::from_min_max(
        Pos2::new(full.min.x + pad_x, full.min.y + pad_top),
        Pos2::new(full.max.x - pad_x, full.max.y - pad_bottom),
    );
    ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    )
}

pub fn ui(ctx: &Context, app: &mut TypingApp) {
    let builder = crate::ui::chrome::window_builder(crate::ui::chrome::WindowCfg::new(
        "界面设置",
        app.settings_window_shown,
        app.always_on_top,
    ));

    ctx.show_viewport_immediate(viewport_id(), builder, |ui, _class| {
        let ctx = ui.ctx().clone();
        crate::win_edge::fix_window_top_edge("界面设置");
        // ESC 关闭本窗口：先取走事件，避免触发主窗口的暂停/最小化热键。
        let esc_close = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        app.handle_hotkeys(&ctx);
        let current_size = ui.max_rect().size();
        let mut changed = false;
        let mut close_requested = esc_close || ctx.input(|i| i.viewport().close_requested());
        let desired_size: Option<Vec2>;

        let gap = ui.spacing().item_spacing.x;
        crate::ui::chrome::apply_control_palette(ui);
        let full = ui.max_rect();
        crate::ui::chrome::paint_bg(ui, full, OUTER_BG);
        let title_h = crate::ui::chrome::draw_title_bar(ui, full, "界面设置", "interface_settings");
        let body = Rect::from_min_max(Pos2::new(full.min.x, full.min.y + title_h), full.max);

        let mut content = content_ui(ui, body, gap, gap, BOTTOM_GAP);
        {
            let ui = &mut content;
            let choices = fonts::available_choices();

            egui::Grid::new("settings_grid")
                .num_columns(8)
                .spacing([gap, gap])
                .show(ui, |ui| {
                    ui.label("示例区字体");
                    changed |= font_combo(ui, "compare_font", &mut app.cfg.compare_font, &choices);
                    ui.label("字号");
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut app.cfg.font_size)
                                .range(10.0..=72.0)
                                .speed(0.5)
                                .suffix(" px"),
                        )
                        .changed();
                    ui.label("字体颜色");
                    color_swatch(ui, app, ColorTarget::CompareText);
                    ui.label("背景颜色");
                    color_swatch(ui, app, ColorTarget::CompareBg);
                    ui.end_row();

                    ui.label("输入区字体");
                    changed |= font_combo(ui, "input_font", &mut app.cfg.input_font, &choices);
                    ui.label("字号");
                    ui.label("随示例区");
                    ui.label("字体颜色");
                    color_swatch(ui, app, ColorTarget::InputText);
                    ui.label("背景颜色");
                    color_swatch(ui, app, ColorTarget::InputBg);
                    ui.end_row();
                });

            ui.add_space(gap);
            egui::Grid::new("settings_options_grid")
                .num_columns(8)
                .spacing([gap, gap])
                .show(ui, |ui| {
                    ui.label("每行字数");
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut app.cfg.chars_per_line)
                                .range(5..=120)
                                .speed(1),
                        )
                        .changed();
                    ui.label("示例框行数");
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut app.cfg.compare_rows)
                                .range(1..=12)
                                .speed(1),
                        )
                        .changed();
                    ui.label("输入框行数");
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut app.cfg.input_rows)
                                .range(1..=12)
                                .speed(1),
                        )
                        .changed();
                    ui.label("记录行数");
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut app.cfg.record_rows)
                                .range(1..=10)
                                .speed(1),
                        )
                        .changed();
                    ui.end_row();
                });

            let content_w = ui.min_rect().width();
            let line_color = ui.visuals().widgets.noninteractive.bg_stroke.color;
            ui.add_space(gap);
            let (line_rect, _) = ui.allocate_exact_size(Vec2::new(content_w, 1.0), Sense::hover());
            ui.painter().line_segment(
                [line_rect.left_center(), line_rect.right_center()],
                Stroke::new(1.0, line_color),
            );
            // add_space 的间距会额外叠加 item_spacing.y，这里扣掉以保证分隔线到按钮正好 BOTTOM_GAP。
            let button_gap = (BOTTOM_GAP - ui.spacing().item_spacing.y).max(0.0);
            ui.add_space(button_gap);

            ui.allocate_ui_with_layout(
                Vec2::new(content_w, ui.spacing().interact_size.y),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    if ui.button("恢复默认").clicked() {
                        reset_defaults(&mut app.cfg);
                        changed = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("关闭").clicked() {
                            close_requested = true;
                        }
                        if ui.button("确定").clicked() {
                            close_requested = true;
                        }
                    });
                },
            );

            let used = ui.min_rect().size();
            desired_size = Some(Vec2::new(
                used.x + 2.0 * gap,
                title_h + used.y + gap + BOTTOM_GAP,
            ));
        }

        if let Some(size) = desired_size {
            if (current_size - size).length() > 0.5 {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
                ctx.request_repaint();
            }
        }
        if !app.settings_window_shown {
            app.settings_window_shown = true;
            // 首次打开时与主窗口一样按屏幕居中。
            if let Some(size) = desired_size {
                app.center_sub_window(&ctx, size);
            }
            if !close_requested {
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            }
        }

        if changed {
            app.sync_fonts(&ctx);
            app.resize_pending = true;
            ctx.request_repaint();
        }
        if close_requested {
            app.show_settings = false;
        }
        if !app.show_settings {
            app.cfg.save();
        }
    });
}

/// 颜色选择窗口：在独立小窗口里展示 egui 取色器，避免紧凑的设置窗口把弹窗裁掉。
pub fn color_picker_ui(ctx: &Context, app: &mut TypingApp) {
    let Some(target) = app.color_picker else {
        return;
    };
    let title = format!("选择颜色 - {}", target.label());
    let builder = crate::ui::chrome::window_builder(crate::ui::chrome::WindowCfg::new(
        &title,
        app.color_picker_shown,
        app.always_on_top,
    ));

    ctx.show_viewport_immediate(color_viewport_id(), builder, |ui, _class| {
        let ctx = ui.ctx().clone();
        crate::win_edge::fix_window_top_edge(&title);
        app.handle_hotkeys(&ctx);
        let current_size = ui.max_rect().size();
        let close_requested = ctx.input(|i| i.viewport().close_requested());
        let mut changed = false;
        let desired_size: Option<Vec2>;

        ui.spacing_mut().scroll = crate::ui::typing::thin_scroll_style();
        crate::ui::chrome::apply_control_palette(ui);
        let full = ui.max_rect();
        crate::ui::chrome::paint_bg(ui, full, OUTER_BG);
        let title_h = crate::ui::chrome::draw_title_bar(ui, full, &title, "color_picker");
        let body_rect = Rect::from_min_max(Pos2::new(full.min.x, full.min.y + title_h), full.max);
        let gap = ui.spacing().item_spacing.x;
        let mut content = content_ui(ui, body_rect, gap, gap, gap);
        {
            let ui = &mut content;
            let slider_w = ui.spacing().interact_size.y * 12.0;
            ui.spacing_mut().slider_width = slider_w;
            let mut srgba = target.get(&app.cfg).color();
            if egui::color_picker::color_picker_color32(
                ui,
                &mut srgba,
                egui::color_picker::Alpha::Opaque,
            ) {
                target.set(&mut app.cfg, Rgb(srgba.r(), srgba.g(), srgba.b()));
                changed = true;
            }
            let used = ui.min_rect().size();
            desired_size = Some(Vec2::new(used.x + 2.0 * gap, title_h + used.y + 2.0 * gap));
        }

        if let Some(size) = desired_size {
            if (current_size - size).length() > 0.5 {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
                ctx.request_repaint();
            }
        }
        if !app.color_picker_shown {
            app.color_picker_shown = true;
            if !close_requested {
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            }
        }
        if changed {
            ctx.request_repaint();
        }
        if close_requested {
            app.color_picker = None;
            app.color_picker_shown = false;
        }
    });
}

/// 颜色色块按钮：点击打开颜色选择窗口；正在编辑的颜色用强调色描边。
fn color_swatch(ui: &mut Ui, app: &mut TypingApp, target: ColorTarget) {
    let color = target.get(&app.cfg).color();
    let size = Vec2::new(
        (ui.spacing().interact_size.y * 1.5).round(),
        ui.spacing().interact_size.y,
    );
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let stroke = if app.color_picker == Some(target) {
        Stroke::new(2.0, ACCENT)
    } else {
        ui.style().interact(&resp).bg_stroke
    };
    let corner = ui.style().interact(&resp).corner_radius;
    ui.painter()
        .rect(rect, corner, color, stroke, egui::StrokeKind::Inside);
    let resp = resp.on_hover_text(target.label());
    if resp.clicked() {
        if app.color_picker == Some(target) {
            app.color_picker = None;
            app.color_picker_shown = false;
        } else {
            app.color_picker = Some(target);
        }
        ui.ctx().request_repaint();
    }
}

fn font_combo(
    ui: &mut egui::Ui,
    id: &str,
    key: &mut String,
    choices: &[&FontChoice],
) -> bool {
    let before = key.clone();
    let selected: String = choices
        .iter()
        .find(|c| c.key == key.as_str())
        .map(|c| c.label.to_owned())
        .unwrap_or_else(|| {
            if key == "msyh" {
                "微软雅黑".to_owned()
            } else {
                key.clone()
            }
        });
    egui::ComboBox::from_id_salt(id)
        .selected_text(selected)
        .width(110.0)
        .show_ui(ui, |ui| {
            crate::ui::chrome::apply_menu_palette(ui);
            for c in choices {
                ui.selectable_value(key, c.key.to_owned(), c.label);
            }
        });
    *key != before
}

fn reset_defaults(cfg: &mut crate::store::Config) {
    let d = crate::store::Config::default();
    cfg.compare_font = d.compare_font;
    cfg.input_font = d.input_font;
    cfg.font_size = d.font_size;
    cfg.compare_color = d.compare_color;
    cfg.input_color = d.input_color;
    cfg.compare_bg = d.compare_bg;
    cfg.input_bg = d.input_bg;
    cfg.chars_per_line = d.chars_per_line;
    cfg.compare_rows = d.compare_rows;
    cfg.input_rows = d.input_rows;
    cfg.record_rows = d.record_rows;
}
