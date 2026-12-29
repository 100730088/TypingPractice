//! 打字界面（内容区，标题栏由 app 统一绘制）：
//! 对照区 / 输入区 / 指标表格 / 状态栏。
//! 所有尺寸按可用空间动态计算，不写死。

use std::rc::Rc;

use eframe::egui::{self, Context, FontId, RichText, Stroke, Ui};
use egui_extras::{Column, TableBuilder};

use crate::app::{ScoreRecord, TypingApp};
use crate::dict::fonts;
use crate::model::{CharState, InputMode, Mode, SessionMetrics};
use crate::store::Config;

/// 悬浮滚动条压在内容右侧，给文字预留的空隙，避免滚动条盖住文字。
const SCROLLBAR_SPACE: f32 = 9.0;

/// 框体 Frame 的左右内边距合计（每侧 8，不含描边）。
const FRAME_MARGIN_X: f32 = 16.0;
const FRAME_MARGIN_Y: f32 = 12.0;

/// 框体描边宽度（每侧 1px）。
const FRAME_STROKE: f32 = 1.0;

/// 框体外部总宽度：左右内边距 + 两侧描边。
const FRAME_OUTER_X: f32 = FRAME_MARGIN_X + 2.0 * FRAME_STROKE;

/// 主窗口左右两侧留白：示例框左右各距窗口边缘 5px。
const SIDE_PAD: f32 = 5.0;

/// 主窗口 / 示例框 / 输入框背景色 #EBECF0。
pub(crate) const BOX_BG: egui::Color32 = egui::Color32::from_rgb(0xEB, 0xEC, 0xF0);

/// 示例框与输入框之间的可见间距（像素）。
const BOX_GAP: f32 = 5.0;

/// 状态栏胶囊与上方分隔条（或记录表下沿）、窗口底部之间的可见间距（像素）。
const STATUS_GAP: f32 = 3.0;
/// 状态栏速度胶囊的固定高度（像素）。
const STATUS_PILL_H: f32 = 16.0;
/// 状态栏右侧相邻胶囊之间的间隔（像素）。
const STATUS_PILL_GAP: f32 = 6.0;

/// 指标表头 / 数据行的内容高度（不含单元格上下边距）。
const TABLE_HEADER_H: f32 = 18.0;
const TABLE_ROW_H: f32 = 22.0;

/// 单元格上下边距（每侧 2px，与 cell_margin 竖向分量一致）。
const TABLE_CELL_MARGIN_Y: f32 = 2.0;

/// 表头 / 数据行的实际占位高度（内容 + 上下边距）。
const TABLE_HEADER_OUTER_H: f32 = TABLE_HEADER_H + 2.0 * TABLE_CELL_MARGIN_Y;
const TABLE_ROW_OUTER_H: f32 = TABLE_ROW_H + 2.0 * TABLE_CELL_MARGIN_Y;

/// Thin 滚动条预设在悬浮时会为滚动条预留的宽度/高度（floating_allocated_width = 6）。
const SCROLLBAR_ALLOC: f32 = 6.0;

/// 示例框 / 输入框圆角半径（像素）。
const FRAME_RADIUS: u8 = 4;

/// 覆盖模式下已输入正确字的颜色（深蓝）。
const OVERLAY_CORRECT: egui::Color32 = egui::Color32::from_rgb(0x3F, 0x74, 0xC4);

/// 激活区域（对照区 / 输入区）的边框高亮色。
const FOCUS_STROKE_COLOR: egui::Color32 = egui::Color32::from_rgb(96, 150, 220);

/// 对照区的焦点 Id（点击对照区时激活，决定键盘翻页作用区域）。
pub(crate) fn compare_focus_id() -> egui::Id {
    egui::Id::unique("typing_compare_area")
}

/// 输入区 TextEdit 的固定 Id（框内空白处点击时用它请求焦点）。
fn typing_input_id() -> egui::Id {
    egui::Id::unique("typing_input_edit")
}

/// 继续上次进度后，把输入框光标移到已输入内容的末尾。
/// TextEdit 的旧光标仍停在上次（空输入时）的开头，不移动的话下一次键入会插到
/// 缓冲最前面，使已输入的正确字整体后移、全部变成错字。
fn place_caret_after_restore(app: &mut TypingApp, ctx: &Context) {
    if !app.input_caret_to_end {
        return;
    }
    app.input_caret_to_end = false;
    let id = typing_input_id();
    let end = app.typing_input.chars().count();
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(end))));
    state.store(ctx, id);
}

/// 滚动条手柄色 #A9ACB5。
const SCROLLBAR_HANDLE: egui::Color32 = egui::Color32::from_rgb(0xA9, 0xAC, 0xB5);

/// 滚动条背景色 #D8D9DE。
const SCROLLBAR_BG: egui::Color32 = egui::Color32::from_rgb(0xD8, 0xD9, 0xDE);

/// 菜单弹层内的滚动条手柄色 #BFC1C9（比正文滚动条浅一档）。
const MENU_SCROLLBAR_HANDLE: egui::Color32 = egui::Color32::from_rgb(0xBF, 0xC1, 0xC9);

/// 菜单弹层内的滚动条背景色 #E0E0E5。
const MENU_SCROLLBAR_BG: egui::Color32 = egui::Color32::from_rgb(0xE0, 0xE0, 0xE5);

/// 覆盖滚动条配色：egui 用 widgets.inactive/hovered/active
/// 的 bg_fill 画手柄、用 extreme_bg_color 画轨道。
fn set_scrollbar_colors(ui: &mut Ui, handle: egui::Color32, bg: egui::Color32) {
    let visuals = ui.visuals_mut();
    visuals.extreme_bg_color = bg;
    visuals.widgets.inactive.bg_fill = handle;
    visuals.widgets.hovered.bg_fill = handle;
    visuals.widgets.active.bg_fill = handle;
}

/// 正文滚动条配色。
pub(crate) fn apply_scrollbar_colors(ui: &mut Ui) {
    set_scrollbar_colors(ui, SCROLLBAR_HANDLE, SCROLLBAR_BG);
}

/// 菜单弹层（限高滚动）内的滚动条配色。
pub(crate) fn apply_menu_scrollbar_colors(ui: &mut Ui) {
    set_scrollbar_colors(ui, MENU_SCROLLBAR_HANDLE, MENU_SCROLLBAR_BG);
}

/// 全部滚动条统一使用 Thin 预设（静息细条、悬停展开、占位 6px），
/// 并保留 VisibleWhenNeeded 可见性；同时关闭滚动区边缘的渐隐遮罩。
pub(crate) fn thin_scroll_style() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        fade: egui::style::ScrollFadeStyle { strength: 0.0, size: 0.0 },
        ..egui::style::ScrollStyle::thin()
    }
}

/// 组合被打断后，允许按泄漏丢弃纯字母上屏的时间窗（秒）。
const IME_LEAK_WINDOW_SECS: f64 = 1.0;

/// 输入法编码泄漏防护。
/// 系统高负载时 IME 偶发掉线，已输入的编码字母会绕开组合态直接上屏：
/// 或作为普通文本事件（`Event::Text`）插入，或把未转换的组合串原样提交
/// （`ImeEvent::Commit`）。
/// 过滤范围尽量小，避免中文输入法下正常输入的英文被误吞：
/// - 组合中 / 组合刚被打断的那一帧：丢弃纯字母的直接上屏；
/// - 打断后的短时间内：只丢弃“整串编码”式的多字母提交，单个字母照常输入；
/// - 当前位置本来就该输入英文/数字/符号时，完全不过滤。
fn drop_ime_code_leak(app: &TypingApp, ctx: &Context) {
    let Some(session) = app.session.as_ref() else {
        return;
    };
    // 自由模式是自由打字（可能输入英文），不做过滤。
    if session.mode == Mode::Free {
        return;
    }
    // 当前位置本来就该输入英文/数字/符号时，字母上屏是正常输入；
    // 否则中文输入法下打正文里的英文会被误吞。
    if session.expects_ascii() {
        return;
    }
    let now = ctx.input(|i| i.time);
    let composing = app.ime_composing || app.ime_composing_before;
    let recently_interrupted = app
        .ime_interrupted_at
        .is_some_and(|t| (now - t).abs() <= IME_LEAK_WINDOW_SECS);
    if !composing && !recently_interrupted {
        return;
    }
    ctx.input_mut(|i| {
        i.events.retain(|ev| {
            let leak = if composing {
                is_code_leak(ev)
            } else {
                is_code_dump(ev)
            };
            !leak
        });
    });
}

/// 事件内容是否为纯英文字母的“直接上屏”编码。
fn is_code_leak(ev: &egui::Event) -> bool {
    let text = match ev {
        egui::Event::Text(t) => t,
        egui::Event::Ime(egui::ImeEvent::Commit(t)) => t,
        _ => return false,
    };
    !text.is_empty() && text.chars().all(|c| c.is_ascii_alphabetic())
}

/// 是否为“整串编码”原样提交（纯字母且至少两个字母）。
/// 单个字母可能是正常的英文输入，不能按泄漏丢弃。
fn is_code_dump(ev: &egui::Event) -> bool {
    let egui::Event::Ime(egui::ImeEvent::Commit(text)) = ev else {
        return false;
    };
    let mut letters = 0;
    for ch in text.chars() {
        if !ch.is_ascii_alphabetic() {
            return false;
        }
        letters += 1;
    }
    letters >= 2
}

/// 输入栏第一次按键时启动计时：不等上屏，也不等打对第一个字。
fn start_timer_on_first_key(app: &mut TypingApp, ctx: &Context) {
    if !app.input_focused {
        return;
    }
    let Some(session) = app.session.as_mut() else {
        return;
    };
    if ctx.input(|i| i.events.iter().any(is_typing_key)) {
        // 编码阶段的按键也算一次输入活动（避免输入法组词时被当成空闲）；
        // 停止 / 暂停状态下在输入栏按键，自动回到开始状态。
        session.resume_if_inactive();
        session.touch();
        session.ensure_started();
    }
}

/// 空闲多久自动暂停（秒）。
const AUTO_PAUSE_IDLE_SECS: u64 = 10;

/// 长时间（10 秒）没有输入时自动暂停；空闲期间靠定时重绘保证检查能触发。
fn auto_pause_when_idle(app: &mut TypingApp, ctx: &Context) {
    let Some(session) = app.session.as_mut() else {
        return;
    };
    if !session.has_started() || session.stopped || session.is_paused() {
        return;
    }
    session.auto_pause_if_idle(
        std::time::Instant::now(),
        std::time::Duration::from_secs(AUTO_PAUSE_IDLE_SECS),
    );
    // 无输入时 egui 不会自动重绘，按半秒节拍唤醒以完成空闲检测。
    ctx.request_repaint_after(std::time::Duration::from_millis(500));
}

/// 是否会往输入栏里产生字符的按键：排除功能键、ESC、方向/翻页/编辑类按键
/// 以及 Ctrl/Alt/Win 组合键（翻看文本不算输入，不应开始或恢复计时）。
fn is_typing_key(ev: &egui::Event) -> bool {
    match ev {
        egui::Event::Text(t) => !t.is_empty(),
        egui::Event::Ime(_) => true,
        egui::Event::Key { pressed: true, key, modifiers, .. } => {
            !modifiers.ctrl
                && !modifiers.alt
                && !modifiers.mac_cmd
                && !matches!(
                    key,
                    egui::Key::Escape
                        | egui::Key::Tab
                        | egui::Key::ArrowUp
                        | egui::Key::ArrowDown
                        | egui::Key::ArrowLeft
                        | egui::Key::ArrowRight
                        | egui::Key::PageUp
                        | egui::Key::PageDown
                        | egui::Key::Home
                        | egui::Key::End
                        | egui::Key::Insert
                        | egui::Key::Delete
                        | egui::Key::F1
                        | egui::Key::F2
                        | egui::Key::F3
                        | egui::Key::F4
                        | egui::Key::F5
                        | egui::Key::F6
                        | egui::Key::F7
                        | egui::Key::F8
                        | egui::Key::F9
                        | egui::Key::F10
                        | egui::Key::F11
                        | egui::Key::F12
                )
        }
        _ => false,
    }
}

/// 从旧文本变为新文本时被删掉的字符数（按公共前后缀计算，用于回改统计）。
fn removed_chars(old: &str, new: &str) -> usize {
    if old == new {
        return 0;
    }
    let a: Vec<char> = old.chars().collect();
    let b: Vec<char> = new.chars().collect();
    let mut prefix = 0;
    while prefix < a.len() && prefix < b.len() && a[prefix] == b[prefix] {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < a.len() - prefix
        && suffix < b.len() - prefix
        && a[a.len() - 1 - suffix] == b[b.len() - 1 - suffix]
    {
        suffix += 1;
    }
    a.len() - prefix - suffix
}

/// 输入字数不超过本段字数：多出的字（如最后一个字时整词上屏）直接截断丢弃。
fn clamp_input(input: &mut String, limit: usize) {
    if input.len() <= limit {
        return;
    }
    if let Some((idx, _)) = input.char_indices().nth(limit) {
        input.truncate(idx);
    }
}

/// 示例区字体（按界面设置）。
pub(crate) fn compare_font_id(cfg: &Config) -> FontId {
    FontId::new(cfg.font_size, fonts::family(&cfg.compare_font))
}

/// 输入区字体（字号跟随示例区，保证两行逐字对齐）。
pub(crate) fn input_font_id(cfg: &Config) -> FontId {
    FontId::new(cfg.font_size, fonts::family(&cfg.input_font))
}

/// 按像素取整的固定行高，保证每行高度完全一致、行顶可精确贴齐。
fn line_height_for(ctx: &Context, font_id: &FontId) -> f32 {
    let ppp = ctx.pixels_per_point();
    let extra = ctx.global_style().spacing.extra_text_line_spacing;
    let row_h = ctx.fonts_mut(|f| f.row_height(font_id));
    ((row_h + extra) * ppp).round() / ppp
}

/// 框体内容宽度（不含 Frame 内边距）：每行字数 × 字号，保证每行能放下“每行字数”。
fn box_content_width(chars_per_line: usize, font_size: f32) -> f32 {
    chars_per_line.max(1) as f32 * font_size + SCROLLBAR_SPACE
}

/// 按当前界面设置计算主窗口应处于的尺寸（宽度随每行字数、高度随各框行数变化）。
/// `record_collapsed` 为 true 时记录表收起，状态栏前的速度胶囊即为收起/展开按钮。
pub(crate) fn desired_window_size(ctx: &Context, cfg: &Config, record_collapsed: bool) -> egui::Vec2 {
    // 主窗口宽度 = 示例框外宽 + 左右各 5px。
    let width = box_content_width(cfg.chars_per_line, cfg.font_size) + FRAME_OUTER_X + 2.0 * SIDE_PAD;

    let compare_line_h = line_height_for(ctx, &compare_font_id(cfg));
    let input_line_h = line_height_for(ctx, &input_font_id(cfg));
    let compare_h = cfg.compare_rows.max(1) as f32 * compare_line_h + FRAME_MARGIN_Y + 2.0;
    let input_h = cfg.input_rows.max(1) as f32 * input_line_h + FRAME_MARGIN_Y + 2.0;
    let table_h = TABLE_HEADER_OUTER_H
        + cfg.record_rows.max(1) as f32 * TABLE_ROW_OUTER_H
        + SCROLLBAR_ALLOC;
    let gap = ctx.global_style().spacing.item_spacing.y;
    // 覆盖模式只显示示例框，直接在示例上输入（自由模式没有示例，仍按分栏处理）。
    let overlay = cfg.input_mode == InputMode::Overlay && cfg.mode != Mode::Free;
    // 自由模式隐藏示例框（连同它与输入框的间距）。
    let compare_block = if cfg.mode == Mode::Free {
        0.0
    } else if overlay {
        compare_h
    } else {
        compare_h + BOX_GAP
    };
    let input_block = if overlay { 0.0 } else { input_h };
    // 状态栏：分隔线后留 2px（胶囊上沿距分隔条 3px）→ 胶囊 → 窗口下沿 3px；
    // 记录表展开时胶囊位于记录表下沿 3px 处。
    let status_block = if record_collapsed {
        2.0
    } else {
        gap + 2.0 + table_h + STATUS_GAP
    };
    let height = crate::ui::chrome::TITLE_H
        + 2.0
        + compare_block
        + input_block
        + gap
        + 2.0
        + 1.0
        + status_block
        + STATUS_PILL_H
        + STATUS_GAP;
    egui::vec2(width.round(), height.round())
}

/// UI 产生的动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    Finish,
}

/// 渲染所需的会话只读快照（避免与 &mut app 借用冲突）。
struct View {
    target: std::sync::Arc<Vec<char>>,
    input: std::sync::Arc<Vec<char>>,
    states: std::sync::Arc<Vec<CharState>>,
    mode: Mode,
    session_id: u64,
    input_rev: u64,
    segment: usize,
    total: usize,
    paused: bool,
    /// 状态栏胶囊显示的速度：本段开始输入后为实时速度，未开始输入时沿用上一段结果。
    speed: f32,
    /// 发文窗口的换段条件当前是否已满足（满足时胶囊为深蓝底）。
    cond_met: bool,
    finished: bool,
    /// 本段是否已开始输入（未开始时记录表不显示空的实时行）。
    started: bool,
    /// 本段已结束（打完并停在本段），状态栏图标显示为停止。
    stopped: bool,
    metrics: SessionMetrics,
    text_name: String,
    /// 高亮位置（覆盖模式下可用左右键移动到已输入的字上）。
    highlight: usize,
}

pub fn ui(app: &mut TypingApp, ui: &mut Ui, ctx: &Context) -> Action {
    let mut action = Action::None;
    crate::ui::chrome::apply_control_palette(ui);

    // 输入法编码泄漏防护：必须在 TextEdit 处理事件之前执行。
    drop_ime_code_leak(app, ctx);

    // 输入栏按下第一个键就开始计时（IME 编码阶段尚未上屏时也不白等）。
    start_timer_on_first_key(app, ctx);

    // 10 秒没有输入自动暂停。
    auto_pause_when_idle(app, ctx);

    handle_navigation_shortcuts(app, ctx);
    handle_overlay_review(app, ctx);
    // 继续上次进度后，把输入框光标放到已输入内容末尾（必须在输入框绘制前改状态）。
    place_caret_after_restore(app, ctx);

    // 把 TextEdit 的输入同步给会话。IME 组合中（Preedit）时 typing_input 含
    // 临时占位符；Preedit/Commit 当帧 TextEdit 要到本帧绘制时才更新缓冲，
    // 此刻 typing_input 仍是旧占位符，必须等下一帧再同步，否则会把占位符当成
    // 上屏字（最后一个字时还会误判打完，字数显示成 9/10）。
    let ime_event_this_frame = ctx.input(|i| {
        i.events
            .iter()
            .any(|e| matches!(e, egui::Event::Ime(_)))
    });
    if !app.ime_composing && !ime_event_this_frame {
        let mut changed = false;
        let mut removed = 0usize;
        if let Some(session) = app.session.as_mut() {
            // 输入字数不超过本段字数：多出的字（如最后一个字时整词上屏）直接丢弃。
            if session.mode != Mode::Free {
                clamp_input(&mut app.typing_input, session.target.len());
            }
            if session.input != app.typing_input {
                let old_len = session.input_count();
                removed = removed_chars(&session.input, &app.typing_input);
                session.feed(&app.typing_input);
                // 又输入了新字：高亮回到输入末尾（退出查看/删除错字的状态）。
                if session.input_count() > old_len {
                    app.overlay_sel = None;
                }
                changed = true;
            }
        }
        if removed > 0 {
            app.keys.add_corrections(removed);
        }
        if changed {
            app.compare_follow_pending = true;
        }
        // 整段打满但存在错字：先暂停，等用户按 F3 重打或回车乱序重打。
        if let Some(session) = app.session.as_mut() {
            if session.mode != Mode::Free
                && session.has_started()
                && !session.stopped
                && !session.is_paused()
                && session.input_count() >= session.target.len()
                && session.wrong_count() > 0
            {
                session.toggle_pause();
            }
        }
    }

    let view = match build_view(app) {
        Some(v) => v,
        None => {
            ui.label("无会话");
            return Action::None;
        }
    };

    let stroke = Stroke::new(1.0, egui::Color32::from_gray(170));
    let compare_color = app.cfg.compare_color.color();
    let input_color = app.cfg.input_color.color();
    let compare_bg = app.cfg.compare_bg.color();
    let input_bg = app.cfg.input_bg.color();
    let wrong = app.cfg.wrong.color();
    let current_bg = app.cfg.current_bg.color();
    // 只取本帧真正用到的标量，避免整份 Config 深拷贝（其中含码表卡片的字符串）。
    let font_size = app.cfg.font_size;
    let chars_per_line = app.cfg.chars_per_line.max(1);
    let compare_rows = app.cfg.compare_rows.max(1);
    let input_rows = app.cfg.input_rows.max(1);
    let input_mode = app.cfg.input_mode;
    let compare_font = FontId::new(font_size, fonts::family(&app.cfg.compare_font));
    let input_font = FontId::new(font_size, fonts::family(&app.cfg.input_font));

    // 内容区左右留白固定 SIDE_PAD（主窗口宽度按示例框外宽 + 左右各 5px 计算）。
    let pad = SIDE_PAD;
    // 框体内容宽度由“每行字数 × 字号”决定；窗口过窄时收缩以适配。
    let content_w = box_content_width(chars_per_line, font_size)
        .min((ui.available_width() - 2.0 * pad - FRAME_OUTER_X).max(1.0));
    ui.vertical(|ui| {
        ui.set_width(ui.available_width() - pad);
        ui.add_space(2.0);

        // 覆盖模式只显示示例框，直接在示例文字上输入；自由模式没有示例，仍按分栏处理。
        let overlay = input_mode == InputMode::Overlay && view.mode != Mode::Free;
        if overlay {
            ui.horizontal_top(|ui| {
                ui.add_space(pad);
                draw_overlay_area(
                    ui, app, &view, compare_rows, chars_per_line, content_w, &compare_font,
                    compare_color, wrong, current_bg, compare_bg, stroke,
                );
            });
        } else {
            // 自由模式为自由打字，不显示示例框。
            if view.mode != Mode::Free {
                ui.horizontal_top(|ui| {
                    ui.add_space(pad);
                    draw_compare_area(
                        ui, app, &view, compare_rows, chars_per_line, content_w, &compare_font,
                        compare_color, wrong, current_bg, compare_bg, stroke,
                    );
                });

                ui.add_space(BOX_GAP - ui.spacing().item_spacing.y);
            }

            ui.horizontal_top(|ui| {
                ui.add_space(pad);
                draw_typing_area(
                    ui, app, &view, input_rows, chars_per_line, content_w, &input_font, input_color,
                    wrong, input_bg, stroke,
                );
            });
        }

        ui.add_space(2.0);

        // 分隔条：输入框下边缘 2px → 分隔线 1px → 2px → 记录区。
        let sep_rect = ui.available_rect_before_wrap();
        let sep_top = sep_rect.top();
        ui.painter().line_segment(
            [
                egui::pos2(sep_rect.left(), sep_rect.top()),
                egui::pos2(sep_rect.right(), sep_rect.top()),
            ],
            Stroke::new(1.0, egui::Color32::from_gray(190)),
        );
        ui.allocate_space(egui::vec2(0.0, 1.0));
        ui.add_space(2.0);

        // 展开时显示记录表；收起后状态栏直接跟随分隔条。
        if !app.record_collapsed {
            ui.horizontal_top(|ui| {
                ui.add_space(pad);
                // 本段开始输入且已有上屏内容后才显示实时记录行：
                // 双击结束后输入区已清空，不应再留一行全 0 的“实时指标”。
                let live = if view.started && !view.input.is_empty() {
                    Some(&view.metrics)
                } else {
                    None
                };
                if draw_metrics_table(ui, &app.records, app.cfg.record_rows, live, app.cfg.mode) {
                    app.open_session_history();
                }
            });
        }

        // 状态栏：胶囊上沿距分隔条（记录收起时）或记录表下沿（记录展开时）STATUS_GAP，
        // 下沿距窗口底部 STATUS_GAP；行高取上一帧实测值，用于抵消行盒与胶囊的高度差。
        let band_top = if app.record_collapsed {
            sep_top
        } else {
            ui.cursor().top() - ui.spacing().item_spacing.y
        };
        let row_h_id = ui.scope_id().with("status_row_h");
        let row_h = ui
            .data(|d| d.get_temp::<f32>(row_h_id))
            .unwrap_or(STATUS_PILL_H);
        let row_top = band_top + STATUS_GAP - (row_h - STATUS_PILL_H) * 0.5;
        ui.add_space(row_top - ui.cursor().top());
        let row = ui.horizontal_top(|ui| {
            ui.add_space(pad);
            // 状态栏最前面的胶囊：显示速度，点击收起/展开记录表（状态写入配置）。
            if draw_status_bar(ui, &view, app) {
                app.record_collapsed = !app.record_collapsed;
                app.cfg.record_collapsed = app.record_collapsed;
                app.cfg.save();
                app.resize_pending = true;
            }
            // 右侧胶囊与跟打模式一致：左边“已打字数”（自由模式无总数），右边“当前行/总行数”。
            let pill_top = row_top + (row_h - STATUS_PILL_H) * 0.5;
            let right_edge = ui.ctx().viewport_rect().right() - SIDE_PAD;
            let (rows_left, rows_changed) = draw_rows_capsule(ui, app, &view, pill_top, right_edge);
            let (_count_left, count_changed) =
                draw_count_capsule(ui, app, &view, pill_top, rows_left - STATUS_PILL_GAP);
            if rows_changed || count_changed {
                app.cfg.save();
                app.resize_pending = true;
            }
        });
        ui.data_mut(|d| d.insert_temp(row_h_id, row.response.rect.height()));
    });

    if action == Action::None && view.finished {
        action = Action::Finish;
    }

    action
}

/// 从 app 提取渲染所需的全部只读数据。
fn build_view(app: &TypingApp) -> Option<View> {
    let session = app.session.as_ref()?;
    // 状态、计数与输入字符都在 feed 时缓存，这里直接共享，不再每帧扫描分配。
    let (states, counts) = session.char_states_with_counts();
    let input = session.input_chars();
    let input_len = session.input_count();
    // 理论码长在换段 / 码表加载完成时已算好，这里直接读缓存。
    let metrics = SessionMetrics::compute_with(
        session,
        &app.keys,
        app.theory_code_length,
        counts,
        input_len,
    );
    // 打完一段进入下一段、本段尚未开始输入时，胶囊保留上一段速度而不是归 0。
    let speed = if session.has_started() {
        metrics.speed as f32
    } else {
        app.last_speed
    };
    // 同理，悬停明细也沿用上一段结果，与胶囊显示的速度保持一致。
    let metrics = if session.has_started() {
        metrics
    } else {
        app.last_metrics.clone().unwrap_or(metrics)
    };
    // 发文窗口的换段条件：开启且本段已开始输入时，按“或/且”实时判断当前指标是否已满足，
    // 满足时状态栏胶囊改为深蓝底。
    let cond_met = session.has_started()
        && app.push.auto_rule_enabled
        && app.push.cond_join.eval(
            app.push.cond_metric1.value(&metrics) >= app.push.cond_value1,
            app.push.cond_metric2.value(&metrics) <= app.push.cond_value2,
        );
    let text_name = app.push.current_name();
    // 覆盖模式下左右键把高亮移到已输入的字上（用于查看、删除错字），
    // 高亮位置从默认的“输入末尾”改为选中的字。
    let highlight = if app.cfg.input_mode == InputMode::Overlay {
        app.overlay_sel
            .map(|i| i.min(input_len))
            .unwrap_or(input_len)
    } else {
        input_len
    };
    // 高亮只移动底色，不改变字的颜色：错字仍为红色、正确字仍为蓝色。
    Some(View {
        target: session.target.clone(),
        input,
        states,
        mode: session.mode,
        session_id: session.id,
        input_rev: session.input_rev,
        segment: session.segment,
        total: session.total_segments,
        paused: session.is_paused(),
        speed,
        cond_met,
        finished: session.finished && !app.finish_handled,
        started: session.has_started(),
        stopped: session.stopped || session.finished,
        metrics,
        text_name,
        highlight,
    })
}

/// 一行对应的目标字区间（`newline` 为行尾 `\n` 的下标，不包含在 start..end 内）。
#[derive(Debug, Clone, Copy)]
struct RowSpan {
    start: usize,
    end: usize,
    newline: Option<usize>,
}

impl RowSpan {
    fn char_end(&self) -> usize {
        self.newline.map_or(self.end, |n| n + 1)
    }
}

#[derive(Debug, Clone, PartialEq)]
struct RowCacheKey {
    session_id: u64,
    target_len: usize,
    wrap_bits: u32,
    font_id: FontId,
    ppp_bits: u32,
    mode: Mode,
    display_rev: u64,
}

/// 对照区 / 覆盖区虚拟行缓存：只保存每行的字符区间，
/// 每帧只为可见的若干行构建 LayoutJob 与 Galley，长文不再整篇排版。
#[derive(Debug, Default)]
pub struct RowLayoutCache {
    key: Option<RowCacheKey>,
    rows: Option<Rc<Vec<RowSpan>>>,
}

/// 与 epaint 换行判定一致的断点候选（用于预览区按词换行）。
#[derive(Clone, Copy, Default)]
struct BreakCandidates {
    space: Option<usize>,
    cjk: Option<usize>,
    pre_cjk: Option<usize>,
    dash: Option<usize>,
    punctuation: Option<usize>,
    any: Option<usize>,
}

impl BreakCandidates {
    fn add(&mut self, index: usize, ch: char, next: Option<char>) {
        if is_breaking_space(ch) {
            self.space = Some(index);
        } else if is_cjk(ch) && next.is_none_or(is_cjk_break_allowed) {
            self.cjk = Some(index);
        } else if ch == '-' {
            self.dash = Some(index);
        } else if ch.is_ascii_punctuation() {
            self.punctuation = Some(index);
        } else if next.is_some_and(is_cjk) {
            self.pre_cjk = Some(index);
        }
        self.any = Some(index);
    }

    fn word_boundary(&self) -> Option<usize> {
        [self.space, self.cjk, self.pre_cjk]
            .into_iter()
            .max()
            .flatten()
    }

    fn get(&self, break_anywhere: bool) -> Option<usize> {
        if break_anywhere {
            self.any
        } else {
            self.word_boundary()
                .or(self.dash)
                .or(self.punctuation)
                .or(self.any)
        }
    }

    fn forget_before(&mut self, index: usize) {
        for slot in [
            &mut self.space,
            &mut self.cjk,
            &mut self.pre_cjk,
            &mut self.dash,
            &mut self.punctuation,
            &mut self.any,
        ] {
            if slot.is_some_and(|s| s < index) {
                *slot = None;
            }
        }
    }
}

fn is_breaking_space(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\u{00A0}' | '\u{2007}' | '\u{202F}')
}

fn is_cjk(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c)
        || ('\u{3400}'..='\u{4DBF}').contains(&c)
        || ('\u{2B740}'..='\u{2B81F}').contains(&c)
        || ('\u{3040}'..='\u{309F}').contains(&c)
        || ('\u{30A0}'..='\u{30FF}').contains(&c)
}

fn is_cjk_break_allowed(c: char) -> bool {
    !")]｝〕〉》」』】〙〗〟'\"｠»ヽヾーァィゥェォッャュョヮヵヶぁぃぅぇぉっゃゅょゎゕゖㇰㇱㇲㇳㇴㇵㇶㇷㇸㇹㇺㇻㇼㇽㇾㇿ々〻‐゠–〜?!‼⁇⁈⁉・、:;,。.！％），．：；？］”’…".contains(c)
}

fn char_advance_points<F: FnMut(&FontId, char) -> f32>(
    font_id: &FontId,
    ch: char,
    measure: &mut F,
) -> f32 {
    if ch == '\t' {
        4.0 * measure(font_id, ' ')
    } else if ch == '\u{2009}' || ch == '\u{202F}' {
        0.5 * measure(font_id, ' ')
    } else {
        measure(font_id, ch)
    }
}

/// 目标文本按对照区显示字形（空格→␣、盲打未输入→●）计算换行位置。
/// 换行位置依赖每个字的像素取整位置，与 epaint `break_anywhere` 的换行规则一致。
fn build_target_rows<F: FnMut(&FontId, char) -> f32>(
    chars: &[char],
    states: &[CharState],
    mode: Mode,
    font_id: &FontId,
    wrap_w: f32,
    ppp: f32,
    measure: &mut F,
) -> Vec<RowSpan> {
    let blind = mode == Mode::Blind;
    let ppp = ppp.max(0.01);
    let mut rows = Vec::new();
    let mut row_start = 0usize;
    let mut cursor_px = 0.0_f32;
    let mut row_start_px = 0.0_f32;
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\n' {
            rows.push(RowSpan {
                start: row_start,
                end: i,
                newline: Some(i),
            });
            i += 1;
            row_start = i;
            cursor_px = 0.0;
            row_start_px = 0.0;
            continue;
        }
        let state = states.get(i).copied().unwrap_or(CharState::Pending);
        let display = if blind && matches!(state, CharState::Pending | CharState::Current) {
            '●'
        } else if ch == ' ' {
            '␣'
        } else {
            ch
        };
        let adv_px = char_advance_points(font_id, display, measure) * ppp;
        let gx_px = cursor_px.round();
        let max_x_px = gx_px + adv_px;
        let potential = (max_x_px - row_start_px) / ppp;
        if i > row_start && wrap_w < potential {
            rows.push(RowSpan {
                start: row_start,
                end: i,
                newline: None,
            });
            row_start = i;
            row_start_px = gx_px;
        }
        cursor_px += adv_px;
        i += 1;
    }
    rows.push(RowSpan {
        start: row_start,
        end: chars.len(),
        newline: None,
    });
    rows
}

/// 预览区虚拟换行（按原 TextEdit 的按词换行规则）：只保存每行字节区间。
pub(crate) fn build_preview_rows<F: FnMut(&FontId, char) -> f32>(
    text: &str,
    font_id: &FontId,
    wrap_w: f32,
    ppp: f32,
    measure: &mut F,
) -> Vec<crate::ui::push::PreviewRow> {
    let ppp = ppp.max(0.01);
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut xs = vec![0.0_f32; chars.len()];
    let mut rows = Vec::new();
    let mut row_start = 0usize;
    let mut cursor_px = 0.0_f32;
    let mut row_start_px = 0.0_f32;
    let mut candidates = BreakCandidates::default();
    let mut i = 0usize;
    while i < chars.len() {
        let (byte, ch) = chars[i];
        if ch == '\n' {
            let start_byte = if row_start < chars.len() {
                chars[row_start].0
            } else {
                text.len()
            };
            rows.push(crate::ui::push::PreviewRow {
                start: start_byte,
                end: byte,
            });
            i += 1;
            row_start = i;
            cursor_px = 0.0;
            row_start_px = 0.0;
            candidates = BreakCandidates::default();
            continue;
        }
        let adv_px = char_advance_points(font_id, ch, measure) * ppp;
        let gx_px = cursor_px.round();
        let max_x_px = gx_px + adv_px;
        let potential = (max_x_px - row_start_px) / ppp;
        if row_start < i && wrap_w < potential {
            if let Some(last) = candidates.get(false) {
                let end_byte = chars.get(last + 1).map(|(b, _)| *b).unwrap_or(text.len());
                rows.push(crate::ui::push::PreviewRow {
                    start: chars[row_start].0,
                    end: end_byte,
                });
                row_start = last + 1;
                row_start_px = if row_start == i { gx_px } else { xs[row_start] };
                candidates.forget_before(row_start);
            }
        }
        xs[i] = gx_px;
        let next = chars
            .get(i + 1)
            .map(|(_, c)| *c)
            .filter(|c| *c != '\n');
        candidates.add(i, ch, next);
        cursor_px += adv_px;
        i += 1;
    }
    let start_byte = if row_start < chars.len() {
        chars[row_start].0
    } else {
        text.len()
    };
    rows.push(crate::ui::push::PreviewRow {
        start: start_byte,
        end: text.len(),
    });
    rows
}

fn target_rows(
    ui: &Ui,
    app: &TypingApp,
    view: &View,
    font_id: &FontId,
    wrap_w: f32,
) -> Rc<Vec<RowSpan>> {
    let ppp = ui.ctx().pixels_per_point();
    let key = RowCacheKey {
        session_id: view.session_id,
        target_len: view.target.len(),
        wrap_bits: wrap_w.to_bits(),
        font_id: font_id.clone(),
        ppp_bits: ppp.to_bits(),
        mode: view.mode,
        display_rev: if view.mode == Mode::Blind {
            view.input_rev
        } else {
            0
        },
    };
    let mut cache = app.row_cache.borrow_mut();
    if cache.key.as_ref() != Some(&key) {
        let rows = ui.fonts_mut(|fonts| {
            build_target_rows(
                &view.target,
                &view.states,
                view.mode,
                font_id,
                wrap_w,
                ppp,
                &mut |font, ch| fonts.glyph_width(font, ch),
            )
        });
        cache.key = Some(key);
        cache.rows = Some(Rc::new(rows));
    }
    cache
        .rows
        .clone()
        .unwrap_or_else(|| Rc::new(Vec::new()))
}

/// 对照区：原文逐字着色，按设置显示若干行；原生 ScrollArea 提供可见滚动条，
/// 鼠标滚轮 / 拖动滚动条 / 键盘翻页（仅在对照区激活时生效）。
#[allow(clippy::too_many_arguments)]
fn draw_compare_area(
    ui: &mut Ui,
    app: &mut TypingApp,
    view: &View,
    compare_rows: usize,
    chars_per_line: usize,
    content_w: f32,
    font_id: &FontId,
    compare_color: egui::Color32,
    wrong: egui::Color32,
    current_bg: egui::Color32,
    compare_bg: egui::Color32,
    stroke: Stroke,
) {
    let visible_rows = compare_rows.max(1);
    let wrap_w = (content_w - SCROLLBAR_SPACE)
        .min(chars_per_line.max(1) as f32 * font_id.size)
        .max(1.0);
    // 按像素取整并固定行高，各行高度完全一致，滚到底部时不会露出上一行残边。
    let line_h = line_height_for(ui.ctx(), font_id);
    let rows = target_rows(ui, app, view, font_id, wrap_w);
    let total_rows = rows.len();
    let total_h = total_rows as f32 * line_h;
    // 框体高度固定为所设行数，不随内容多少伸缩。
    let visible_h = line_h * visible_rows as f32;
    let max_top_row = total_rows.saturating_sub(visible_rows);
    let current_row = row_index_for_char(&rows, view.highlight);
    let nearest_row = |offset: f32| -> usize {
        ((offset / line_h).round().max(0.0) as usize).min(max_top_row)
    };

    let focus_id = compare_focus_id();
    let focused = ui.memory(|m| m.has_focus(focus_id));

    // 本帧需要一次性应用的滚动目标：重置 / 键盘翻页 / 自动跟随当前字。
    let mut target_y: Option<f32> = app.compare_scroll_target.take();
    if app.compare_key_rows != 0 {
        let delta = app.compare_key_rows;
        app.compare_key_rows = 0;
        let base = target_y.unwrap_or(app.compare_scroll_y);
        let cur_top = nearest_row(base);
        let new_top = (cur_top as i32 + delta).clamp(0, max_top_row as i32) as usize;
        target_y = Some(new_top as f32 * line_h);
    }
    if app.compare_follow_pending {
        app.compare_follow_pending = false;
        let base = target_y.unwrap_or(app.compare_scroll_y);
        let top_row = nearest_row(base);
        if current_row < top_row || current_row >= top_row + visible_rows {
            let new_top = current_row.min(max_top_row);
            target_y = Some(new_top as f32 * line_h);
        }
    }

    let frame_stroke = if focused {
        Stroke::new(1.0, FOCUS_STROKE_COLOR)
    } else {
        stroke
    };
    let frame = egui::Frame::new()
        .fill(compare_bg)
        .stroke(frame_stroke)
        .corner_radius(FRAME_RADIUS)
        .inner_margin(egui::Margin::symmetric(8, 6));
    frame.show(ui, |ui| {
        ui.set_width(content_w);

        // 先登记点击/拖动区域，再画 ScrollArea，避免盖住滚动条的点击/拖动。
        // 点击激活对照区；按住拖动则移动整个窗口。
        let area_rect = egui::Rect::from_min_size(
            ui.available_rect_before_wrap().min,
            egui::vec2(content_w, visible_h),
        );
        let focus_resp = ui.interact(area_rect, focus_id, egui::Sense::click_and_drag());
        if focus_resp.clicked() {
            focus_resp.request_focus();
        }
        if focus_resp.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        // 右键示例区弹出主菜单（与标题栏左上角菜单按钮一致）。
        egui::Popup::context_menu(&focus_resp).show(|ui| app.main_menu(ui));

        let prev_scroll = ui.spacing().scroll;
        ui.spacing_mut().scroll = thin_scroll_style();
        let prev_spacing_y = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 0.0;

        // 预留滚动条占位宽度，避免滚动条出现时把框体撑宽。
        let scroll_w = content_w - SCROLLBAR_ALLOC;
        let output = ui
            .scope(|ui| {
                apply_scrollbar_colors(ui);
                let mut area = egui::ScrollArea::vertical()
                    .id_salt("compare_area_scroll")
                    .max_height(visible_h)
                    .min_scrolled_height(visible_h)
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                    );
                if let Some(y) = target_y {
                    area = area.vertical_scroll_offset(y);
                }
                area.show_viewport(ui, |ui, viewport| {
                    ui.set_width(scroll_w);
                    let (rect, _) = ui
                        .allocate_exact_size(egui::vec2(scroll_w, total_h), egui::Sense::hover());
                    let content_min = rect.min;
                    let painter = ui.painter().clone();
                    let mark_color = ui.visuals().weak_text_color();
                    let mark_font = FontId::new(
                        (font_id.size * 0.5).max(8.0),
                        font_id.family.clone(),
                    );
                    let (first, last) = visible_rows_range(viewport, line_h, total_rows);
                    let chars: &[char] = &view.target;
                    for row_idx in first..last {
                        let row = &rows[row_idx];
                        let row_y = content_min.y + row_idx as f32 * line_h;
                        let row_chars = &chars[row.start..row.end];
                        if !row_chars.is_empty() {
                            let job = build_compare_job(
                                row_chars,
                                row.start,
                                &view.states,
                                view.mode,
                                font_id,
                                compare_color,
                                wrong,
                                current_bg,
                                view.highlight,
                                line_h,
                            );
                            let galley = ui.fonts_mut(|f| f.layout_job(job));
                            let pos = egui::pos2(content_min.x, row_y);
                            painter.galley(pos, galley.clone(), compare_color);
                            if row.newline.is_some() {
                                let here = galley.pos_from_cursor(egui::text::CCursor::new(
                                    row_chars.len(),
                                ));
                                let mark_pos = egui::pos2(
                                    pos.x + here.min.x + 2.0,
                                    pos.y + (here.min.y + here.max.y) * 0.5,
                                );
                                painter.text(
                                    mark_pos,
                                    egui::Align2::LEFT_CENTER,
                                    "↵",
                                    mark_font.clone(),
                                    mark_color,
                                );
                            }
                        } else if row.newline.is_some() {
                            let mark_pos = egui::pos2(content_min.x + 2.0, row_y + line_h * 0.5);
                            painter.text(
                                mark_pos,
                                egui::Align2::LEFT_CENTER,
                                "↵",
                                mark_font.clone(),
                                mark_color,
                            );
                        }
                    }
                })
            })
            .inner;

        ui.spacing_mut().scroll = prev_scroll;
        ui.spacing_mut().item_spacing.y = prev_spacing_y;

        app.compare_scroll_y = output.state.clamped_offset().y;
    });
}

/// 把一段同色文字追加成一个 section；`run` 为空时什么也不做。
/// 逐字 append 会为每个字建一个 section，这里按颜色合并连续字符，
/// 一段文本通常只剩 3~4 个 section，排版与分配都小一个量级。
fn push_run(
    job: &mut egui::text::LayoutJob,
    run: &mut String,
    color: egui::Color32,
    font: &FontId,
    line_h: f32,
) {
    if run.is_empty() {
        return;
    }
    job.append(
        run,
        0.0,
        egui::text::TextFormat {
            font_id: font.clone(),
            color,
            line_height: Some(line_h),
            ..Default::default()
        },
    );
    run.clear();
}

fn visible_rows_range(
    viewport: egui::Rect,
    line_h: f32,
    total_rows: usize,
) -> (usize, usize) {
    let first = ((viewport.min.y / line_h).floor() as isize - 1).max(0) as usize;
    let last = (((viewport.max.y / line_h).ceil() as isize) + 1).max(1) as usize;
    let first = first.min(total_rows);
    let last = last.min(total_rows).max(first);
    (first, last)
}

/// 对照区逐字 LayoutJob：正确/错误/当前字分别着色，当前字带底色。
/// 底色由 `highlight` 指定（覆盖模式左右键移动高亮时只移动底色，不改变字色）。
#[allow(clippy::too_many_arguments)]
fn build_compare_job(
    chars: &[char],
    offset: usize,
    states: &[CharState],
    mode: Mode,
    font_id: &FontId,
    compare_color: egui::Color32,
    wrong: egui::Color32,
    current_bg: egui::Color32,
    highlight: usize,
    line_h: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font = font_id.clone();
    let blind = mode == Mode::Blind;
    let mut run = String::new();
    let mut run_color = compare_color;

    for (j, ch) in chars.iter().copied().enumerate() {
        let i = offset + j;
        let state = states.get(i).copied().unwrap_or(CharState::Pending);
        let display = if ch == '\n' {
            '\n'
        } else if blind && matches!(state, CharState::Pending | CharState::Current) {
            '●'
        } else if ch == ' ' {
            // 空格用「␣」标出，便于看清空格的位置（与行尾 ↵ 风格一致）。
            '␣'
        } else {
            ch
        };
        let color = match state {
            CharState::Correct => compare_color,
            CharState::Wrong => wrong,
            // 高亮的当前字同样使用“示例文字颜色”设置，仅靠底色区分。
            CharState::Current => {
                if blind {
                    egui::Color32::GRAY
                } else {
                    compare_color
                }
            }
            CharState::Pending => {
                if blind {
                    egui::Color32::GRAY
                } else {
                    egui::Color32::from_gray(80)
                }
            }
        };
        // 带底色的字单独成一个 section，前后同色文字各自合并。
        if i == highlight {
            push_run(&mut job, &mut run, run_color, &font, line_h);
            let mut format = egui::text::TextFormat {
                font_id: font.clone(),
                color,
                line_height: Some(line_h),
                ..Default::default()
            };
            format.background = current_bg;
            format.background_corner_radius = egui::CornerRadius::same(4);
            // 底色框取的是字体的 ascent/descent，汉字墨迹比下伸空间更靠上，
            // 整块看着偏下：底部内缩约 10% 字号，让底色与字形视觉居中。
            format.background_margin = egui::Margin {
                left: 0,
                right: 0,
                top: 0,
                bottom: -((font.size * 0.1).round() as i8),
            };
            job.append(&display.to_string(), 0.0, format);
            continue;
        }
        if !run.is_empty() && color != run_color {
            push_run(&mut job, &mut run, run_color, &font, line_h);
        }
        run_color = color;
        run.push(display);
    }
    push_run(&mut job, &mut run, run_color, &font, line_h);
    job.wrap.max_width = f32::INFINITY;
    job
}

/// 行列表里第 char_idx 个字符所在的行号（换行符归属它所在的那一行）。
fn row_index_for_char(rows: &[RowSpan], char_idx: usize) -> usize {
    for (idx, row) in rows.iter().enumerate() {
        if char_idx < row.char_end() {
            return idx;
        }
    }
    rows.len().saturating_sub(1)
}

/// 输入区右键菜单（分栏输入框 / 覆盖模式示例框共用）：发文 / 重打本段 / 换段。
fn input_context_menu(app: &mut TypingApp, resp: &egui::Response) {
    egui::Popup::context_menu(resp).show(|ui| {
        crate::ui::chrome::apply_flat_menu_palette(ui);
        apply_menu_scrollbar_colors(ui);
        ui.set_min_width(120.0);
        if ui.button("发文… (F2)").clicked() {
            app.toggle_push_window();
            ui.close();
        }
        if ui.button("重打本段 (F3)").clicked() {
            app.retry_segment();
            ui.close();
        }
        if ui.button("换段 (F4)").clicked() {
            app.next_segment();
            ui.close();
        }
    });
}

/// 输入区：多行 TextEdit，IME 直接上屏；每个字按比对结果着色。
/// 高度按“输入框行数”固定，带可见滚动条；回车换行后滚动区贴齐整行，不露出上一行。
#[allow(clippy::too_many_arguments)]
fn draw_typing_area(
    ui: &mut Ui,
    app: &mut TypingApp,
    view: &View,
    input_rows: usize,
    chars_per_line: usize,
    content_w: f32,
    font_id: &FontId,
    input_color: egui::Color32,
    wrong: egui::Color32,
    input_bg: egui::Color32,
    stroke: Stroke,
) {
    let input_rows = input_rows.max(1);
    let wrap_w = (content_w - SCROLLBAR_SPACE)
        .min(chars_per_line.max(1) as f32 * font_id.size)
        .max(1.0);
    let frame_stroke = if app.input_focused {
        Stroke::new(1.0, FOCUS_STROKE_COLOR)
    } else {
        stroke
    };
    let frame = egui::Frame::new()
        .fill(input_bg)
        .stroke(frame_stroke)
        .corner_radius(FRAME_RADIUS)
        .inner_margin(egui::Margin::symmetric(8, 6));
    frame.show(ui, |ui| {
        ui.set_width(content_w);
        let text_w = (content_w - SCROLLBAR_SPACE).max(1.0);

        // 按像素取整，保证每行高度完全一致，行顶可精确贴齐。
        let line_h = line_height_for(ui.ctx(), font_id);
        let viewport_h = line_h * input_rows as f32;

        // 先登记框内整块点击区域：点在内边距等 TextEdit 之外的空白处也能激活输入。
        // 放在 ScrollArea/TextEdit 之前，让它们（含滚动条）优先处理各自区域内的点击。
        let area_rect = egui::Rect::from_min_size(
            ui.available_rect_before_wrap().min,
            egui::vec2(content_w, viewport_h),
        );
        let blank_resp = ui.interact(
            area_rect,
            egui::Id::unique("typing_input_blank"),
            egui::Sense::click(),
        );
        let blank_clicked = blank_resp.clicked();
        input_context_menu(app, &blank_resp);

        let prev_scroll = ui.spacing().scroll;
        ui.spacing_mut().scroll = thin_scroll_style();
        let prev_spacing_y = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 0.0;

        // 与示例框一致：预留滚动条占位宽度，滚动条出现时框体宽度不变。
        let scroll_w = content_w - SCROLLBAR_ALLOC;
        let output = ui
            .scope(|ui| {
                apply_scrollbar_colors(ui);
                let mut area = egui::ScrollArea::vertical()
                    .id_salt("typing_input_scroll")
                    .max_height(viewport_h)
                    .min_scrolled_height(viewport_h)
                    .auto_shrink([false, false])
                    .animated(false)
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                    );
                if let Some(y) = app.input_scroll_target.take() {
                    area = area.vertical_scroll_offset(y);
                }

                area.show(ui, |ui| {
                    ui.set_width(scroll_w);

                    // 自定义 layouter：与对照区同样的逐字颜色 + 允许任意字符处换行，
                    // 这样 TextEdit 自己绘制的文本就是彩色结果，无需再覆盖一层自绘。
                    let mode = view.mode;
                    let salt = GalleyCache::salt(&(
                        view.session_id,
                        mode as u8,
                        &font_id,
                        input_color.to_srgba_unmultiplied(),
                        wrong.to_srgba_unmultiplied(),
                        line_h.to_bits(),
                    ));
                    let out = {
                        let galley_cache = &app.input_galley_cache;
                        let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                            let wrap = wrap_width.min(wrap_w);
                            galley_cache.borrow_mut().layout(
                                ui,
                                view.input_rev,
                                salt,
                                wrap,
                                buf.as_str(),
                                || {
                                    build_input_job(
                                        buf.as_str(),
                                        &view.states,
                                        mode,
                                        font_id,
                                        input_color,
                                        wrong,
                                        wrap,
                                        line_h,
                                    )
                                },
                            )
                        };
                        egui::TextEdit::multiline(&mut app.typing_input)
                            .id(typing_input_id())
                            .font(font_id.clone())
                            .desired_width(text_w)
                            .desired_rows(input_rows)
                            .frame(egui::Frame::NONE)
                            .margin(egui::Margin::ZERO)
                            .layouter(&mut layouter)
                            .show(ui)
                    };

                    input_context_menu(app, &out.response);

                    app.input_focused = out.response.has_focus();
                    if app.focus_request || (blank_clicked && !out.response.has_focus()) {
                        out.response.request_focus();
                        app.focus_request = false;
                        app.input_focused = true;
                    }

                    // 光标移动或文本变化时，接管滚动：光标行超出可见区才滚动，
                    // 并精确对齐整行（覆盖 TextEdit 自带的 scroll_to_rect，它会外扩 1.5px
                    // 并加行距，从而在单行视口下露出上一行）。
                    let cursor_key = out.cursor_range.map(|r| {
                        (
                            r.primary.index.0,
                            r.secondary.index.0,
                            r.primary.prefer_next_row,
                        )
                    });
                    let cursor_moved = cursor_key != app.input_cursor;
                    app.input_cursor = cursor_key;
                    if out.response.changed() || cursor_moved {
                        if let Some(range) = out.cursor_range {
                            let pos = out.galley.pos_from_cursor(range.primary);
                            let cur_row = (pos.min.y / line_h).round().max(0.0) as usize;
                            let top_row =
                                (app.input_scroll_y / line_h).round().max(0.0) as usize;
                            let new_top = if cur_row < top_row {
                                cur_row
                            } else if cur_row >= top_row + input_rows {
                                cur_row + 1 - input_rows
                            } else {
                                top_row
                            };
                            let desired = new_top as f32 * line_h;
                            // ScrollArea 的 Align::TOP 目标：target = range.min - content_min - spacing。
                            // 令 range.min = content_min + desired + spacing，即可精确落到 desired。
                            let content_min = ui.min_rect().min;
                            let spacing_y = ui.spacing().item_spacing.y;
                            let target_rect = egui::Rect::from_min_size(
                                egui::pos2(content_min.x, content_min.y + desired + spacing_y),
                                egui::Vec2::ZERO,
                            );
                            ui.scroll_to_rect_animation(
                                target_rect,
                                Some(egui::Align::TOP),
                                ui.style().scroll_animation,
                            );
                        }
                    }
                })
            })
            .inner;
        app.input_scroll_y = output.state.clamped_offset().y;

        ui.spacing_mut().scroll = prev_scroll;
        ui.spacing_mut().item_spacing.y = prev_spacing_y;
    });
}

/// TextEdit layouter 的 Galley 缓存：文本修订号、布局参数、换行宽度与文本内容
/// 都未变时直接复用上一份排版结果，避免每帧重建 LayoutJob 与整篇 Galley。
#[derive(Default)]
pub(crate) struct GalleyCache {
    key: Option<GalleyKey>,
    galley: Option<std::sync::Arc<egui::Galley>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct GalleyKey {
    rev: u64,
    salt: u64,
    wrap_bits: u32,
    len: usize,
    hash: u64,
}

impl std::fmt::Debug for GalleyCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GalleyCache")
            .field("key", &self.key)
            .field("cached", &self.galley.is_some())
            .finish()
    }
}

impl GalleyCache {
    /// 把不参与独立键控的布局参数（字体、颜色、模式等）折叠成一个哈希盐。
    pub(crate) fn salt<T: std::hash::Hash>(value: &T) -> u64 {
        use std::hash::Hasher;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        value.hash(&mut hasher);
        hasher.finish()
    }

    pub(crate) fn layout<F>(
        &mut self,
        ui: &Ui,
        rev: u64,
        salt: u64,
        wrap_width: f32,
        text: &str,
        build: F,
    ) -> std::sync::Arc<egui::Galley>
    where
        F: FnOnce() -> egui::text::LayoutJob,
    {
        let key = GalleyKey {
            rev,
            salt,
            wrap_bits: wrap_width.to_bits(),
            len: text.len(),
            hash: fnv1a(text.as_bytes()),
        };
        if self.key.as_ref() == Some(&key) {
            if let Some(galley) = &self.galley {
                return galley.clone();
            }
        }
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(build()));
        self.key = Some(key);
        self.galley = Some(galley.clone());
        galley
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

/// 输入区逐字 LayoutJob：错字红色，其余正确色；行高固定为 line_h。
/// 自由模式没有对照文本，全部使用正常输入色，不做逐字比对着色。
#[allow(clippy::too_many_arguments)]
fn build_input_job(
    text: &str,
    states: &[CharState],
    mode: Mode,
    font_id: &FontId,
    input_color: egui::Color32,
    wrong: egui::Color32,
    wrap_w: f32,
    line_h: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font = font_id.clone();
    let free = mode == Mode::Free;
    let mut run = String::new();
    let mut run_color = input_color;
    for (i, ch) in text.chars().enumerate() {
        // 超出目标字数的多余输入（如最后一次上屏把整词带出来）同样标红。
        let color = if free {
            input_color
        } else {
            match states.get(i) {
                Some(CharState::Correct) => input_color,
                _ => wrong,
            }
        };
        // 同色字符合并成一个 section，避免逐字 append。
        if !run.is_empty() && color != run_color {
            push_run(&mut job, &mut run, run_color, &font, line_h);
        }
        run_color = color;
        run.push(ch);
    }
    push_run(&mut job, &mut run, run_color, &font, line_h);
    job.wrap.max_width = wrap_w;
    job.wrap.break_anywhere = true;
    job
}

/// 覆盖模式：只显示示例框，输入直接叠在示例文字上。
/// 已输入的字由 TextEdit 绘制（正确淡蓝、错误红色），示例原文只保留未输入部分；
/// 每个错字上方再画一个气泡显示输入的错字。
#[allow(clippy::too_many_arguments)]
fn draw_overlay_area(
    ui: &mut Ui,
    app: &mut TypingApp,
    view: &View,
    compare_rows: usize,
    chars_per_line: usize,
    content_w: f32,
    font_id: &FontId,
    compare_color: egui::Color32,
    wrong: egui::Color32,
    current_bg: egui::Color32,
    compare_bg: egui::Color32,
    stroke: Stroke,
) {
    let visible_rows = compare_rows.max(1);
    let wrap_w = (content_w - SCROLLBAR_SPACE)
        .min(chars_per_line.max(1) as f32 * font_id.size)
        .max(1.0);
    let line_h = line_height_for(ui.ctx(), font_id);
    let viewport_h = line_h * visible_rows as f32;

    let rows = target_rows(ui, app, view, font_id, wrap_w);
    let total_rows = rows.len();
    let total_h = total_rows as f32 * line_h;
    let max_top_row = total_rows.saturating_sub(visible_rows);
    let current_row = row_index_for_char(&rows, view.highlight);
    let nearest_row = |offset: f32| -> usize {
        ((offset / line_h).round().max(0.0) as usize).min(max_top_row)
    };

    // 本帧需要一次性应用的滚动目标：复位 / 键盘翻页 / 自动跟随当前字。
    let mut target_y: Option<f32> = app.compare_scroll_target.take();
    if app.compare_key_rows != 0 {
        let delta = app.compare_key_rows;
        app.compare_key_rows = 0;
        let base = target_y.unwrap_or(app.compare_scroll_y);
        let cur_top = nearest_row(base);
        let new_top = (cur_top as i32 + delta).clamp(0, max_top_row as i32) as usize;
        target_y = Some(new_top as f32 * line_h);
    }
    if app.compare_follow_pending {
        app.compare_follow_pending = false;
        let base = target_y.unwrap_or(app.compare_scroll_y);
        let top_row = nearest_row(base);
        if current_row < top_row || current_row >= top_row + visible_rows {
            let new_top = current_row.min(max_top_row);
            target_y = Some(new_top as f32 * line_h);
        }
    }

    let frame_stroke = if app.input_focused {
        Stroke::new(1.0, FOCUS_STROKE_COLOR)
    } else {
        stroke
    };
    let frame = egui::Frame::new()
        .fill(compare_bg)
        .stroke(frame_stroke)
        .corner_radius(FRAME_RADIUS)
        .inner_margin(egui::Margin::symmetric(8, 6));
    frame.show(ui, |ui| {
        ui.set_width(content_w);

        // 先登记框内整块点击区域：点在内边距等 TextEdit 之外的空白处也能激活输入。
        let area_rect = egui::Rect::from_min_size(
            ui.available_rect_before_wrap().min,
            egui::vec2(content_w, viewport_h),
        );
        let blank_resp = ui.interact(
            area_rect,
            egui::Id::unique("overlay_input_blank"),
            egui::Sense::click(),
        );
        let blank_clicked = blank_resp.clicked();
        input_context_menu(app, &blank_resp);

        let prev_scroll = ui.spacing().scroll;
        ui.spacing_mut().scroll = thin_scroll_style();
        let prev_spacing_y = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 0.0;

        // 与示例框一致：预留滚动条占位宽度，滚动条出现时框体宽度不变。
        let scroll_w = content_w - SCROLLBAR_ALLOC;
        let text_w = (content_w - SCROLLBAR_SPACE).max(1.0);
        let output = ui
            .scope(|ui| {
                apply_scrollbar_colors(ui);
                let mut area = egui::ScrollArea::vertical()
                    .id_salt("overlay_area_scroll")
                    .max_height(viewport_h)
                    .min_scrolled_height(viewport_h)
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                    );
                if let Some(y) = target_y {
                    area = area.vertical_scroll_offset(y);
                }
                area.show_viewport(ui, |ui, viewport| {
                    ui.set_width(scroll_w);
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(scroll_w, total_h),
                        egui::Sense::hover(),
                    );
                    let content_min = rect.min;
                    let painter = ui.painter().clone();
                    let mark_color = ui.visuals().weak_text_color();
                    let mark_font = FontId::new(
                        (font_id.size * 0.5).max(8.0),
                        font_id.family.clone(),
                    );
                    let small = FontId::new(
                        (font_id.size * 0.52).max(9.0),
                        font_id.family.clone(),
                    );
                    let example_font = FontId::new(small.size + 4.0, font_id.family.clone());
                    let (first, last) = visible_rows_range(viewport, line_h, total_rows);
                    let chars: &[char] = &view.target;

                    for row_idx in first..last {
                        let row = &rows[row_idx];
                        let row_y = content_min.y + row_idx as f32 * line_h;
                        let row_chars = &chars[row.start..row.end];
                        let galley = if row_chars.is_empty() {
                            None
                        } else {
                            let job = build_overlay_job(
                                row_chars,
                                row.start,
                                &view.states,
                                view.mode,
                                font_id,
                                compare_color,
                                current_bg,
                                view.highlight,
                                line_h,
                            );
                            let galley = ui.fonts_mut(|f| f.layout_job(job));
                            painter.galley(
                                egui::pos2(content_min.x, row_y),
                                galley.clone(),
                                compare_color,
                            );
                            Some(galley)
                        };

                        if row.newline.is_some() {
                            let end_x = galley.as_ref().map_or(0.0, |g| {
                                if row_chars.is_empty() {
                                    0.0
                                } else {
                                    g.pos_from_cursor(egui::text::CCursor::new(
                                        row_chars.len(),
                                    ))
                                    .min
                                    .x
                                }
                            });
                            let mark_pos =
                                egui::pos2(content_min.x + end_x + 2.0, row_y + line_h * 0.5);
                            painter.text(
                                mark_pos,
                                egui::Align2::LEFT_CENTER,
                                "↵",
                                mark_font.clone(),
                                mark_color,
                            );
                        }

                        if view.input.is_empty() {
                            continue;
                        }
                        for idx in row.start..row.char_end() {
                            if view.states.get(idx) != Some(&CharState::Wrong) {
                                continue;
                            }
                            let Some(ch) = view.input.get(idx).copied() else {
                                continue;
                            };
                            let Some(example) = chars.get(idx).copied() else {
                                continue;
                            };
                            let (x0_local, x1_local, top, bottom) =
                                if idx < row.end {
                                    if let Some(g) = &galley {
                                        let local = idx - row.start;
                                        let here = g.pos_from_cursor(
                                            egui::text::CCursor::new(local),
                                        );
                                        let next = g.pos_from_cursor(
                                            egui::text::CCursor::new(local + 1),
                                        );
                                        let x0 = here.min.x;
                                        let mut x1 = next.min.x;
                                        if (next.min.y - here.min.y).abs() > 0.5
                                            || x1 - x0 < 1.0
                                        {
                                            x1 = x0 + font_id.size * 0.9;
                                        }
                                        (x0, x1, row_y + here.min.y, row_y + here.max.y)
                                    } else {
                                        (0.0, font_id.size * 0.9, row_y, row_y + line_h)
                                    }
                                } else {
                                    let end_x = galley.as_ref().map_or(0.0, |g| {
                                        if row_chars.is_empty() {
                                            0.0
                                        } else {
                                            g.pos_from_cursor(egui::text::CCursor::new(
                                                row_chars.len(),
                                            ))
                                            .min
                                            .x
                                        }
                                    });
                                    (
                                        end_x,
                                        end_x + font_id.size * 0.9,
                                        row_y,
                                        row_y + line_h,
                                    )
                                };
                            let x0 = content_min.x + x0_local;
                            let x1 = content_min.x + x1_local;
                            let mid = (top + bottom) * 0.5;
                            let cx = (x0 + x1) * 0.5;
                            painter.text(
                                egui::pos2(cx, (top + mid) * 0.5),
                                egui::Align2::CENTER_CENTER,
                                visible_mark(example),
                                example_font.clone(),
                                compare_color,
                            );
                            painter.text(
                                egui::pos2(cx, (mid + bottom) * 0.5),
                                egui::Align2::CENTER_CENTER,
                                visible_mark(ch),
                                small.clone(),
                                wrong,
                            );
                        }
                    }

                    // 输入层：与示例文本同一字体、同一行高、同一换行宽度。
                    // 输入层完全透明：已上屏的字由示例原文着色显示；IME 组合中的编码
                    // 也不再画在示例上（输入法会先送占位符，画出来会盖住示例文字），
                    // 编码可在标题栏或输入法候选窗中查看。
                    let edit_rect = egui::Rect::from_min_size(
                        rect.min,
                        egui::vec2(text_w, total_h.max(viewport_h)),
                    );
                    let mut edit_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(edit_rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    // 关掉组合文字的下划线 / 选中样式，避免在示例文字上出现色块；
                    // 原生光标也隐藏（组合领域里它可能停在高亮字左侧），由下面自绘。
                    let visuals = edit_ui.visuals_mut();
                    visuals.ime_composition.legacy_visuals = false;
                    visuals.ime_composition.active_underline_stroke = Stroke::NONE;
                    visuals.ime_composition.inactive_underline_stroke = Stroke::NONE;
                    visuals.text_cursor.stroke.color = egui::Color32::TRANSPARENT;
                    visuals.text_cursor.preview = false;
                    let committed = view.input.len();
                    let salt = GalleyCache::salt(&(
                        view.session_id,
                        committed,
                        font_id,
                        line_h.to_bits(),
                    ));
                    let out = {
                        let galley_cache = &app.input_galley_cache;
                        let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                            let wrap = wrap_width.min(wrap_w);
                            galley_cache.borrow_mut().layout(
                                ui,
                                view.input_rev,
                                salt,
                                wrap,
                                buf.as_str(),
                                || {
                                    build_overlay_input_job(
                                        buf.as_str(),
                                        committed,
                                        font_id,
                                        wrap,
                                        line_h,
                                    )
                                },
                            )
                        };
                        egui::TextEdit::multiline(&mut app.typing_input)
                            .id(typing_input_id())
                            .font(font_id.clone())
                            .desired_width(text_w)
                            .desired_rows(visible_rows.max(total_rows))
                            .frame(egui::Frame::NONE)
                            .margin(egui::Margin::ZERO)
                            .layouter(&mut layouter)
                            .show(&mut edit_ui)
                    };

                    input_context_menu(app, &out.response);

                    app.input_focused = out.response.has_focus();
                    if app.focus_request || (blank_clicked && !out.response.has_focus()) {
                        out.response.request_focus();
                        app.focus_request = false;
                        app.input_focused = true;
                    }

                    // 接管滚动：TextEdit 自带的 scroll_to_rect 会按它自己的（短的）输入缓冲
                    // 滚动，从而把示例区拉回第一行。这里在文本变化时用当前行覆盖该请求：
                    // 当前行已可见就保持原偏移，不可见才滚到当前行。
                    if out.response.changed() {
                        let keep_y = if let Some(y) = target_y {
                            y
                        } else {
                            let top_row = nearest_row(app.compare_scroll_y);
                            if current_row >= top_row && current_row < top_row + visible_rows {
                                app.compare_scroll_y
                            } else {
                                current_row.min(max_top_row) as f32 * line_h
                            }
                        };
                        let target_rect = egui::Rect::from_min_size(
                            egui::pos2(content_min.x, content_min.y + keep_y),
                            egui::Vec2::ZERO,
                        );
                        ui.scroll_to_rect_animation(
                            target_rect,
                            Some(egui::Align::TOP),
                            ui.style().scroll_animation,
                        );
                    }
                })
            })
            .inner;
        app.compare_scroll_y = output.state.clamped_offset().y;

        ui.spacing_mut().scroll = prev_scroll;
        ui.spacing_mut().item_spacing.y = prev_spacing_y;
    });
}

/// 覆盖模式示例文字：已输入的正确字显示淡蓝色；错字的字格留空，
/// 由 `draw_wrong_cells` 在格内分上下两栏绘制（上：示例字，下：输入的字）；
/// 未输入的位置保留示例原文；盲打时未输入部分仍用 ●。
#[allow(clippy::too_many_arguments)]
fn build_overlay_job(
    chars: &[char],
    offset: usize,
    states: &[CharState],
    mode: Mode,
    font_id: &FontId,
    compare_color: egui::Color32,
    current_bg: egui::Color32,
    highlight: usize,
    line_h: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font = font_id.clone();
    let blind = mode == Mode::Blind;
    let mut run = String::new();
    let mut run_color = compare_color;

    for (j, ch) in chars.iter().copied().enumerate() {
        let i = offset + j;
        let state = states.get(i).copied().unwrap_or(CharState::Pending);
        let display = if ch == '\n' {
            '\n'
        } else if blind && matches!(state, CharState::Pending | CharState::Current) {
            '●'
        } else if ch == ' ' {
            // 空格用「␣」标出，便于看清空格的位置（与行尾 ↵ 风格一致）。
            '␣'
        } else {
            ch
        };
        let color = match state {
            // 正确字深蓝、错字红色，显示的都是示例上的字本身。
            CharState::Correct => OVERLAY_CORRECT,
            // 错字格留给下方自绘（上下两栏：示例字 / 输入的字）。
            CharState::Wrong => egui::Color32::TRANSPARENT,
            CharState::Current => {
                if blind {
                    egui::Color32::GRAY
                } else {
                    compare_color
                }
            }
            CharState::Pending => {
                if blind {
                    egui::Color32::GRAY
                } else {
                    egui::Color32::from_gray(80)
                }
            }
        };
        // 带底色的字单独成一个 section，前后同色文字各自合并。
        if i == highlight {
            push_run(&mut job, &mut run, run_color, &font, line_h);
            let mut format = egui::text::TextFormat {
                font_id: font.clone(),
                color,
                line_height: Some(line_h),
                ..Default::default()
            };
            format.background = current_bg;
            format.background_corner_radius = egui::CornerRadius::same(4);
            format.background_margin = egui::Margin {
                left: 0,
                right: 0,
                top: 0,
                bottom: -((font.size * 0.1).round() as i8),
            };
            job.append(&display.to_string(), 0.0, format);
            continue;
        }
        if !run.is_empty() && color != run_color {
            push_run(&mut job, &mut run, run_color, &font, line_h);
        }
        run_color = color;
        run.push(display);
    }
    push_run(&mut job, &mut run, run_color, &font, line_h);
    job.wrap.max_width = f32::INFINITY;
    job
}

/// 覆盖模式输入层：全部画成透明，只保留 TextEdit 的光标与输入处理。
/// 已上屏部分照常占位；IME 组合（含输入法先送的占位符）用极小字号近似零宽，
/// 避免不可见的组合文字把光标推到文字前面。
fn build_overlay_input_job(
    text: &str,
    committed: usize,
    font_id: &FontId,
    wrap_w: f32,
    line_h: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font = font_id.clone();
    let composing_font = egui::FontId::new(1.0, font_id.family.clone());
    let mut run = String::with_capacity(text.len());
    let mut run_committed = true;
    let mut has_run = false;
    for (i, ch) in text.chars().enumerate() {
        let is_committed = i < committed;
        if has_run && is_committed != run_committed {
            push_run(
                &mut job,
                &mut run,
                egui::Color32::TRANSPARENT,
                if run_committed { &font } else { &composing_font },
                line_h,
            );
        }
        run_committed = is_committed;
        has_run = true;
        run.push(ch);
    }
    push_run(
        &mut job,
        &mut run,
        egui::Color32::TRANSPARENT,
        if run_committed { &font } else { &composing_font },
        line_h,
    );
    job.wrap.max_width = wrap_w;
    job.wrap.break_anywhere = true;
    job
}

/// 字格内可见化：空格显示为 ␣、换行显示为 ↵（与示例区的标记一致），
/// 避免打错的空格 / 回车在格内看起来是一片空白。
fn visible_mark(ch: char) -> String {
    match ch {
        ' ' => "␣".to_owned(),
        '\n' => "↵".to_owned(),
        _ => ch.to_string(),
    }
}

/// 指标列名（与 `metric_cells` 顺序一致）。
/// 自由模式没有对照文本，不统计准确率 / 键准 / 理论码长。
fn metric_names(mode: Mode) -> &'static [&'static str] {
    if mode == Mode::Free {
        &["速度", "击键", "码长", "字数", "时间", "回改", "退格"]
    } else {
        &[
            "速度", "击键", "码长", "理论码长", "字数", "时间", "回改", "退格", "准确率", "键准",
        ]
    }
}

fn metric_cells(m: &SessionMetrics, mode: Mode) -> Vec<String> {
    if mode == Mode::Free {
        return vec![
            format!("{:.0} 字/分", m.speed),
            format!("{:.1} 键/秒", m.keystroke_rate),
            format!("{:.2}", m.code_length),
            format!("{}", m.char_count),
            format!("{:.1} 秒", m.seconds),
            format!("{}", m.corrections),
            format!("{}", m.backspaces),
        ];
    }
    vec![
        format!("{:.0} 字/分", m.speed),
        format!("{:.1} 键/秒", m.keystroke_rate),
        format!("{:.2}", m.code_length),
        format!("{:.2}", m.theory_code_length),
        format!("{}/{}", m.correct_count, m.char_count),
        format!("{:.1} 秒", m.seconds),
        format!("{}", m.corrections),
        format!("{}", m.backspaces),
        format!("{:.1}%", m.accuracy),
        m.key_accuracy
            .map_or_else(|| "—".to_owned(), |v| format!("{v:.0}%")),
    ]
}

/// 悬停提示的文本行：各指标一行一个字段，供 `metric_tooltip` 两栏排版。
fn record_tooltip_lines(names: &[&str], cells: &[String]) -> Vec<String> {
    names
        .iter()
        .zip(cells.iter())
        .map(|(name, value)| format!("{}: {}", name, value))
        .collect()
}

/// 指标悬停提示：两栏显示，左栏前 5 项、右栏后 5 项（记录行与状态栏胶囊共用）。
fn metric_tooltip(ui: &mut Ui, lines: &[String]) {
    let half = (lines.len() + 1) / 2;
    egui::Grid::new("metric_tooltip_grid")
        .num_columns(2)
        .spacing([16.0, 0.0])
        .show(ui, |ui| {
            for i in 0..half {
                ui.label(RichText::new(&lines[i]).size(12.0));
                match lines.get(i + half) {
                    Some(line) => {
                        ui.label(RichText::new(line).size(12.0));
                    }
                    None => {
                        ui.label("");
                    }
                }
                ui.end_row();
            }
        });
}

/// 指标记录表：egui_extras 原生 Table（条纹 + 可拖列 + 表头线），外层套横向滚动区；
/// `record_rows` 只决定表格可见高度（显示几行），本次全部记录都在表体内竖向滚动查看
/// （倒序：当前段实时指标在最上方，历史记录按段号从大到小往下排，不足补空行）。
/// 双击任意一行打开成绩查询窗口（默认表格视图，内容为本轮各段成绩）；
/// 右击数据行弹出菜单：复制该行（制表符分隔）/ 打开成绩查询。
fn draw_metrics_table(
    ui: &mut Ui,
    records: &[ScoreRecord],
    record_rows: usize,
    live: Option<&SessionMetrics>,
    mode: Mode,
) -> bool {
    let names = metric_names(mode);
    let visible = record_rows.max(1);
    let total = records.len() + usize::from(live.is_some()); // 已完成各段 + 当前段实时行（已开始输入才显示）
    let body_h = visible as f32 * TABLE_ROW_OUTER_H;
    let table_h = TABLE_HEADER_OUTER_H + body_h;
    let ctx = ui.ctx().clone();
    let mut open_history = false;

    // 与 egui_extras 的行高亮保持同一帧节奏：读取上一帧悬停行，本帧绘制后写回。
    let hover_id = egui::Id::unique("metrics_hovered_row");
    let hovered_row: Option<usize> = ui.data_mut(|d| d.remove_temp(hover_id));
    const HOVERED_TEXT_COLOR: egui::Color32 = egui::Color32::from_rgb(0xF8, 0xF8, 0xF8);

    let prev_scroll = ui.spacing().scroll;
    ui.spacing_mut().scroll = thin_scroll_style();
    // 表格内：不要文字选中（双击落到整行上）；只有横向滚动时滚轮也直接横向滚。
    let prev_selectable = ui.style().interaction.selectable_labels;
    let prev_always_scroll = ui.style().always_scroll_the_only_direction;
    ui.style_mut().interaction.selectable_labels = false;
    ui.style_mut().always_scroll_the_only_direction = true;

    ui.scope(|ui| {
        apply_scrollbar_colors(ui);
        egui::ScrollArea::horizontal()
            .id_salt("metrics_hscroll")
            .max_height(table_h + SCROLLBAR_ALLOC)
            .auto_shrink([false, true])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .show(ui, |ui| {
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                // 单元格文字不换行，配合 Column::auto 让列宽按内容自动扩展。
                let prev_wrap = ui.style().wrap_mode;
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                // 表体自身竖向滚动记录：纵向滚轮归表体（可查看本次全部记录），
                // 横向（Shift+滚轮）仍交给外层横向滚动区。
                let prev_table_always_scroll = ui.style().always_scroll_the_only_direction;
                ui.style_mut().always_scroll_the_only_direction = false;

                let mut builder = TableBuilder::new(ui)
                    .id_salt("metrics_table")
                    .striped(true)
                    .resizable(true)
                    .sense(egui::Sense::click())
                    .vscroll(true)
                    .min_scrolled_height(body_h)
                    .max_scroll_height(body_h)
                    .auto_shrink([true, false])
                    .cell_margin(egui::Margin::symmetric(6, 2));
                for i in 0..=names.len() {
                    let col = if i == 0 {
                        Column::auto().at_least(30.0)
                    } else {
                        Column::auto().at_least(48.0)
                    };
                    builder = builder.column(col.resizable(true));
                }
                builder
                    .header(TABLE_HEADER_H, |mut header| {
                        header.col(|_| {}); // Row 列表头为空
                        for name in names {
                            header.col(|ui| {
                                ui.centered_and_justified(|ui| {
                                    ui.label(
                                        RichText::new(*name)
                                            .size(12.0)
                                            .color(egui::Color32::GRAY),
                                    );
                                });
                            });
                        }
                    })
                    .body(|mut body| {
                        // 可见高度固定为 record_rows 行；记录超出时靠表体竖向滚动查看，
                        // 不足时补空行，保持框体高度不变。
                        for i in 0..visible.max(total) {
                            // 倒序排列：最新（当前段实时行）在最上方，历史记录按段号从大到小往下排。
                            // total 为 0（无记录且本段未开始）时不能减 1，否则 usize 下溢成巨大序号。
                            let g_opt = total
                                .checked_sub(1)
                                .and_then(|last| last.checked_sub(i));
                            let cells: Option<Vec<String>> = match g_opt {
                                Some(g) if g < records.len() => {
                                    Some(metric_cells(&records[g].metrics, mode))
                                }
                                Some(g) if g == records.len() => live.map(|m| metric_cells(m, mode)),
                                _ => None,
                            };
                            let num = match g_opt {
                                Some(g) => format!("{}", g + 1),
                                None => String::new(),
                            };
                            let row_text_color = if g_opt.is_some() && hovered_row == g_opt {
                                HOVERED_TEXT_COLOR
                            } else {
                                egui::Color32::GRAY
                            };
                            body.row(TABLE_ROW_H, |mut row| {
                                row.col(|ui| {
                                    ui.centered_and_justified(|ui| {
                                        ui.label(RichText::new(&num).size(12.0).color(row_text_color));
                                    });
                                });
                                for j in 0..names.len() {
                                    row.col(|ui| {
                                        let text = cells
                                            .as_ref()
                                            .map(|c| c[j].clone())
                                            .unwrap_or_default();
                                        ui.centered_and_justified(|ui| {
                                            ui.label(
                                                RichText::new(text)
                                                    .size(13.0)
                                                    .strong()
                                                    .color(row_text_color),
                                            );
                                        });
                                    });
                                }
                                // 右击记录行弹出菜单（复制 / 成绩查询）；双击记录栏打开成绩查询窗口。
                                let resp = row.response();
                                if let Some(g) = g_opt {
                                    if resp.hovered() {
                                        ctx.data_mut(|d| d.insert_temp(hover_id, g));
                                    }
                                }
                                if resp.double_clicked() {
                                    open_history = true;
                                }
                                if let Some(c) = &cells {
                                    egui::Popup::context_menu(&resp).show(|ui| {
                                        crate::ui::chrome::apply_flat_menu_palette(ui);
                                        apply_menu_scrollbar_colors(ui);
                                        if ui.button("复制").clicked() {
                                            ctx.copy_text(format!("{num}\t{}", c.join("\t")));
                                            ui.close();
                                        }
                                        if ui.button("成绩查询").clicked() {
                                            open_history = true;
                                            ui.close();
                                        }
                                    });
                                    // 悬停：两栏列出该条记录的各指标（与状态栏胶囊一致）。
                                    let lines = record_tooltip_lines(names, c);
                                    resp.on_hover_ui(|ui| metric_tooltip(ui, &lines));
                                }
                            });
                        }
                    });

                ui.style_mut().always_scroll_the_only_direction = prev_table_always_scroll;
                ui.style_mut().wrap_mode = prev_wrap;
            });
        });
    });

    ui.spacing_mut().scroll = prev_scroll;
    ui.style_mut().interaction.selectable_labels = prev_selectable;
    ui.style_mut().always_scroll_the_only_direction = prev_always_scroll;
    open_history
}

/// 状态栏最左侧的状态图标（与速度胶囊等高、垂直居中对齐）：
/// 运行中为淡绿色三角，暂停为两条黄色竖线，停止（未开始 / 已结束）为红色方块。
/// 单击切换开始/暂停，双击结束（记录成绩并清空输入区）。
/// 返回（是否单击，是否双击）。
fn draw_state_icon(ui: &mut Ui, view: &View) -> (bool, bool) {
    // 占位宽度按图形实际宽度（约 10px），使它与速度胶囊的视觉间距
    // 和两个胶囊之间的间距一致（胶囊占满自身矩形，图标图形居中）。
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(10.0, STATUS_PILL_H), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let clicked = resp.clicked();
    let double_clicked = resp.double_clicked();
    let center = rect.center();
    let painter = ui.painter();
    if !view.stopped && view.paused {
        // 两条黄色竖线。
        let color = egui::Color32::from_rgb(0xE8, 0xBE, 0x1E);
        let bar = egui::vec2(3.0, 11.0);
        let gap = 3.0;
        let top = center.y - bar.y * 0.5;
        let left = center.x - gap * 0.5 - bar.x;
        painter.rect_filled(egui::Rect::from_min_size(egui::pos2(left, top), bar), 0, color);
        painter.rect_filled(
            egui::Rect::from_min_size(egui::pos2(center.x + gap * 0.5, top), bar),
            0,
            color,
        );
        resp.on_hover_text("单击继续 / 双击结束");
    } else if !view.stopped && view.started {
        // 指向右的等边三角（旋转 -90°，与 egui 折叠箭头同一条绘制路径）：
        // 旋转后纵向边长 = rect 宽，横向高 = rect 高，等边要求 高 = 边长 × √3/2。
        let color = egui::Color32::from_rgb(0x7C, 0xC9, 0x7C);
        let tri = egui::Rect::from_center_size(center, egui::vec2(11.0, 11.0 * 0.866));
        painter.add(egui::Shape::rotated_triangle(
            tri,
            -std::f32::consts::TAU / 4.0,
            color,
        ));
        resp.on_hover_text("单击暂停 / 双击结束");
    } else {
        // 红色方块。
        let color = egui::Color32::from_rgb(0xE0, 0x5A, 0x5A);
        let side = 9.0;
        painter.rect_filled(
            egui::Rect::from_center_size(center, egui::vec2(side, side)),
            1,
            color,
        );
        resp.on_hover_text("单击开始 / 双击结束");
    }
    (clicked, double_clicked)
}

/// 底部状态栏：单行显示，宽度不够时不折行（超出部分直接裁掉）。
/// 最前面的胶囊按钮显示当前打字速度，点击后收起/展开记录表并返回 true。
fn draw_status_bar(ui: &mut Ui, view: &View, app: &mut TypingApp) -> bool {
    let prev_wrap = ui.style().wrap_mode;
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    let mut toggled = false;
    let mut start_pause = false;
    let mut stop = false;
    ui.horizontal(|ui| {
        // 最左侧的状态图标：单击切换开始/暂停，双击结束。
        let (icon_clicked, icon_double) = draw_state_icon(ui, view);
        if icon_double {
            stop = true;
        } else if icon_clicked {
            start_pause = true;
        }
        // 速度胶囊：只显示数字，固定高度 STATUS_PILL_H，点击收起/展开记录表。
        // 换段条件满足时底色为浅蓝 #5E93E0，数字用白色。
        let text = format!("{:.0}", view.speed);
        let font = egui::FontId::proportional(11.0);
        let text_color = if view.cond_met {
            egui::Color32::WHITE
        } else {
            egui::Color32::from_gray(75)
        };
        let galley = ui.fonts_mut(|f| f.layout_no_wrap(text.clone(), font, text_color));
        let size = egui::vec2(galley.size().x + 12.0, STATUS_PILL_H);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
        // 悬停内容与记录行一致：分左右两栏（左栏前半、右栏后半）。
        // 只在悬停时构造，避免每帧 10 次数字格式化。
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_ui(
            |ui| {
                let tooltip = record_tooltip_lines(
                    metric_names(view.mode),
                    &metric_cells(&view.metrics, view.mode),
                );
                metric_tooltip(ui, &tooltip);
            },
        );
        let fill = if view.cond_met {
            crate::ui::chrome::ACCENT
        } else if resp.hovered() {
            crate::ui::chrome::CAPSULE_HOVER
        } else {
            crate::ui::chrome::CAPSULE_TRACK
        };
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same((size.y * 0.5) as u8), fill);
        // 行框（含上下留白）比数字本身高，按字形墨迹包围盒垂直居中并做视觉修正。
        let text_pos = capsule_galley_pos(rect, &galley, &text);
        ui.painter().galley(text_pos, galley, text_color);
        // 右击速度胶囊：弹出“成绩查询”菜单（与 F6 一致，查看全部历史记录）。
        egui::Popup::context_menu(&resp).show(|ui| {
            crate::ui::chrome::apply_flat_menu_palette(ui);
            apply_menu_scrollbar_colors(ui);
            if ui.button("成绩查询(F6)").clicked() {
                app.open_history();
                ui.close();
            }
        });
        if resp.clicked() {
            toggled = true;
        }
        // 段号胶囊：显示“第X段/共N段”，点击可选段。
        draw_segment_capsule(ui, app, view);
        // 启动时存在上次进度：标题位置改为“继续上次进度”胶囊。
        if app.resume.is_some() {
            draw_resume_capsule(ui, app);
        } else {
            ui.label(
                RichText::new(view.text_name.clone())
                    .size(12.0)
                    .color(egui::Color32::GRAY),
            );
        }
    });
    ui.style_mut().wrap_mode = prev_wrap;
    if stop {
        app.stop_and_record();
    } else if start_pause {
        app.toggle_start_pause();
    }
    toggled
}

/// 状态栏胶囊内文字的绘制位置：按字形墨迹包围盒垂直居中；
/// 含中文时再上移约 3.5% 行高补偿中文字形在行高框内偏下的视觉偏移
/// （纯数字/ASCII 字形本身已居中，不能再上移）。
fn capsule_galley_pos(rect: egui::Rect, galley: &egui::Galley, text: &str) -> egui::Pos2 {
    let ink_center_y = galley
        .rows
        .first()
        .map(|row| row.pos.y + row.visuals.mesh_bounds.center().y);
    let cjk_shift = if text.chars().any(|c| !c.is_ascii()) {
        galley.size().y * 0.035
    } else {
        0.0
    };
    let y = match ink_center_y {
        Some(cy) => rect.center().y - cy - cjk_shift,
        None => rect.center().y - galley.size().y * 0.5,
    };
    egui::pos2(rect.center().x - galley.size().x * 0.5, y)
}

/// 状态栏“继续上次进度”胶囊：启动时若存在上次进度则显示在标题位置，点击恢复。
fn draw_resume_capsule(ui: &mut Ui, app: &mut TypingApp) {
    let tip = match app.resume.as_ref() {
        Some(p) => format!(
            "继续上次进度：{} 第{}段/共{}段，已输入 {} 字",
            if p.file.is_empty() { "上次文章" } else { p.file.as_str() },
            p.segment_index + 1,
            p.segments.len(),
            p.input.chars().count()
        ),
        None => return,
    };
    let text = "继续上次进度";
    let text_color = egui::Color32::BLACK;
    let font = egui::FontId::proportional(11.0);
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font, text_color));
    let size = egui::vec2(galley.size().x + 12.0, STATUS_PILL_H);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip);
    // 动作按钮：琥珀橙底黑字，突出显示。
    let fill = egui::Color32::from_rgb(0xE6, 0x7E, 0x00);
    ui.painter()
        .rect_filled(rect, egui::CornerRadius::same((size.y * 0.5) as u8), fill);
    // 与其它胶囊一致：按字形墨迹包围盒垂直居中。
    let text_pos = capsule_galley_pos(rect, &galley, text);
    ui.painter().galley(text_pos, galley, text_color);
    if resp.clicked() {
        let ctx = ui.ctx().clone();
        app.resume_progress();
        // 恢复的文章可能含扩展区汉字，字体按需补注册。
        app.sync_fonts(&ctx);
        ctx.request_repaint();
    }
}

/// 状态栏段号胶囊：显示“第X段/共N段”，点击向上弹出段列表，选中即跳到该段。
fn draw_segment_capsule(ui: &mut Ui, app: &mut TypingApp, view: &View) {
    let text = format!("第{}段/共{}段", view.segment, view.total);
    // 配色、字号与其它胶囊保持一致。
    let text_color = egui::Color32::from_gray(75);
    let font = egui::FontId::proportional(11.0);
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text.clone(), font, text_color));
    let size = egui::vec2(galley.size().x + 12.0, STATUS_PILL_H);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("选择段");
    let radius = egui::CornerRadius::same((size.y * 0.5) as u8);
    let fill = if resp.hovered() {
        crate::ui::chrome::CAPSULE_HOVER
    } else {
        crate::ui::chrome::CAPSULE_TRACK
    };
    ui.painter().rect_filled(rect, radius, fill);
    let text_pos = capsule_galley_pos(rect, &galley, &text);
    ui.painter().galley(text_pos, galley, text_color);

    // 状态栏在窗口底部，面板向上展开。
    egui::Popup::menu(&resp)
        .align(egui::RectAlign::TOP_START)
        .show(|ui| {
            crate::ui::chrome::apply_menu_palette(ui);
            apply_menu_scrollbar_colors(ui);
            // 窗口矮时限高滚动，避免面板被窗口边缘裁掉。
            egui::ScrollArea::vertical()
                .max_height(200.0f32.min(crate::ui::chrome::popup_max_height(ui)))
                .show(ui, |ui| {
                    egui::Grid::new("segment_pick_grid")
                        .num_columns(6)
                        .spacing([4.0, 4.0])
                        .show(ui, |ui| {
                            for i in 0..view.total {
                                let current = i + 1 == view.segment;
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(format!("{}", i + 1)).size(12.0),
                                        )
                                        .min_size(egui::vec2(26.0, 20.0))
                                        .selected(current),
                                    )
                                    .clicked()
                                {
                                    app.jump_to_segment(i);
                                    ui.close();
                                }
                                if (i + 1) % 6 == 0 {
                                    ui.end_row();
                                }
                            }
                        });
                });
        });
}

/// 状态栏右侧的灰色小胶囊：`right` 为胶囊右边缘，`top` 为上沿。
/// 返回胶囊矩形与点击响应。
fn status_capsule(
    ui: &mut Ui,
    top: f32,
    right: f32,
    text: &str,
    id: &str,
    tip: &str,
) -> (egui::Rect, egui::Response) {
    // 配色、字号与左侧速度胶囊保持一致。
    let text_color = egui::Color32::from_gray(75);
    let font = egui::FontId::proportional(11.0);
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font, text_color));
    let size = egui::vec2(galley.size().x + 12.0, STATUS_PILL_H);
    let rect = egui::Rect::from_min_size(egui::pos2(right - size.x, top), size);
    let resp = ui.interact(rect, ui.scope_id().with(id), egui::Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip);
    let radius = egui::CornerRadius::same((size.y * 0.5) as u8);
    let fill = if resp.hovered() {
        crate::ui::chrome::CAPSULE_HOVER
    } else {
        crate::ui::chrome::CAPSULE_TRACK
    };
    ui.painter().rect_filled(rect, radius, fill);
    // 与速度胶囊一致：按字形墨迹包围盒垂直居中。
    let text_pos = capsule_galley_pos(rect, &galley, text);
    ui.painter().galley(text_pos, galley, text_color);
    (rect, resp)
}

/// 右侧靠里的胶囊：“输入字数/总字数”，点击只弹出每行字数的调整。
/// 返回（胶囊左边缘，是否有调整）。
fn draw_count_capsule(ui: &mut Ui, app: &mut TypingApp, view: &View, top: f32, right: f32) -> (f32, bool) {
    // 自由模式没有对照文本，只显示已打字数；跟打/盲打显示“输入/总字数”。
    let text = if view.mode == Mode::Free {
        format!("{}", view.input.len())
    } else {
        format!("{}/{}", view.input.len(), view.target.len())
    };
    let (rect, resp) = status_capsule(ui, top, right, &text, "status_count_capsule", "调整每行字数");
    let mut changed = false;
    let mut shown = false;
    let mut edit_ended = false;
    // 状态栏在窗口底部，面板向上展开；右边缘与胶囊对齐。
    egui::Popup::menu(&resp)
        .align(egui::RectAlign::TOP_END)
        // 点击面板内的 −/+ 不关闭，只在主窗口上点击时关闭。
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            shown = true;
            ui.set_min_width(152.0);
            crate::ui::chrome::apply_menu_palette(ui);
            apply_menu_scrollbar_colors(ui);
            // 窗口矮时限高滚动，避免面板被窗口边缘裁掉。
            egui::ScrollArea::vertical()
                .max_height(crate::ui::chrome::popup_max_height(ui))
                .show(ui, |ui| {
                    egui::Grid::new("status_count_grid")
                        .num_columns(2)
                        .spacing([10.0, 6.0])
                        .show(ui, |ui| {
                            let (c, e) =
                                layout_stepper(ui, "字数", &mut app.cfg.chars_per_line, 5, 120);
                            changed |= c;
                            edit_ended |= e;
                        });
                });
        });
    // 数值编辑结束（或面板被点外面关掉）后把焦点还给输入栏，避免打不了字。
    if edit_ended || (!shown && clear_stepper_buf(ui, "字数")) {
        app.focus_request = true;
    }
    (rect.left(), changed)
}

/// 最右侧的胶囊：“示例栏当前行/总行数”，点击弹出示例行数 / 输入行数 / 记录行数的调整。
/// 返回（胶囊左边缘，是否有调整）。
fn draw_rows_capsule(ui: &mut Ui, app: &mut TypingApp, view: &View, top: f32, right: f32) -> (f32, bool) {
    let chars = app.cfg.chars_per_line.max(1);
    // 总行数：跟打/盲打按示例文本算；自由模式没有示例，按已打字数算。
    let total_len = if view.mode == Mode::Free {
        view.input.len()
    } else {
        view.target.len()
    };
    let total_rows = ((total_len + chars - 1) / chars).max(1);
    // 当前字所在行：已输入字数对应的行号（从 1 开始，最多到末行）。
    let cur_row = (view.input.len() / chars + 1).min(total_rows);
    let text = format!("{}/{}", cur_row, total_rows);
    let (rect, resp) = status_capsule(
        ui,
        top,
        right,
        &text,
        "status_rows_capsule",
        "调整示例/输入/记录行数",
    );
    let mut changed = false;
    let mut shown = false;
    let mut edit_ended = false;
    egui::Popup::menu(&resp)
        .align(egui::RectAlign::TOP_END)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            shown = true;
            ui.set_min_width(152.0);
            crate::ui::chrome::apply_menu_palette(ui);
            apply_menu_scrollbar_colors(ui);
            // 窗口矮时限高滚动，避免面板被窗口边缘裁掉。
            egui::ScrollArea::vertical()
                .max_height(crate::ui::chrome::popup_max_height(ui))
                .show(ui, |ui| {
                    egui::Grid::new("status_layout_grid")
                        .num_columns(2)
                        .spacing([10.0, 6.0])
                        .show(ui, |ui| {
                            let (c, e) =
                                layout_stepper(ui, "示例行数", &mut app.cfg.compare_rows, 1, 12);
                            changed |= c;
                            edit_ended |= e;
                            // 覆盖模式直接打在示例框上，没有独立的输入框。
                            let overlay =
                                app.cfg.input_mode == InputMode::Overlay && view.mode != Mode::Free;
                            if !overlay {
                                let (c, e) =
                                    layout_stepper(ui, "输入行数", &mut app.cfg.input_rows, 1, 12);
                                changed |= c;
                                edit_ended |= e;
                            }
                            let (c, e) =
                                layout_stepper(ui, "记录行数", &mut app.cfg.record_rows, 1, 10);
                            changed |= c;
                            edit_ended |= e;
                        });
                });
        });
    // 数值编辑结束（或面板被点外面关掉）后把焦点还给输入栏，避免打不了字。
    let closed_with_edit = !shown
        && ["示例行数", "输入行数", "记录行数"]
            .iter()
            .fold(false, |had, label| clear_stepper_buf(ui, label) || had);
    if edit_ended || closed_with_edit {
        app.focus_request = true;
    }
    (rect.left(), changed)
}

/// 调整面板中的一行：名称 + 一个胶囊（内含 −、数值、+）。
/// 胶囊内三个控件间距为常规间距的一半；数值上下限与设置窗口一致。
/// 返回（是否有调整，数值编辑是否刚结束）。
fn layout_stepper(
    ui: &mut Ui,
    label: &str,
    value: &mut usize,
    min: usize,
    max: usize,
) -> (bool, bool) {
    let mut changed = false;
    ui.label(RichText::new(label).size(12.0));
    // 胶囊：2 + 20 + 44 + 20 + 2 = 88，−/+ 分列两端，数值居中。
    let pill = egui::vec2(88.0, 18.0);
    let (rect, _) = ui.allocate_exact_size(pill, egui::Sense::hover());
    ui.painter().rect_filled(
        rect,
        egui::CornerRadius::same((pill.y * 0.5) as u8),
        crate::ui::chrome::CAPSULE_TRACK,
    );
    let mut inner = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(egui::vec2(2.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    inner.spacing_mut().item_spacing.x = 0.0;
    if stepper_symbol(&mut inner, "−") {
        *value = value.saturating_sub(1).max(min);
        changed = true;
    }
    let (value_changed, edit_ended) = stepper_value(&mut inner, label, value, min, max);
    changed |= value_changed;
    if stepper_symbol(&mut inner, "+") {
        *value = (*value + 1).min(max);
        changed = true;
    }
    ui.end_row();
    (changed, edit_ended)
}

/// 胶囊中间的数值：常态是居中文字，点击后变成单行输入框，直接键入数值；
/// 回车或点击别处提交（超出上下限时按上下限取值）。
fn stepper_value(
    ui: &mut Ui,
    label: &str,
    value: &mut usize,
    min: usize,
    max: usize,
) -> (bool, bool) {
    let buf_id = egui::Id::unique(("stepper_buf", label));
    let edit_id = egui::Id::unique(("stepper_edit", label));
    let fresh_id = egui::Id::unique(("stepper_fresh", label));
    let mut buf: Option<String> = ui.data(|d| d.get_temp(buf_id));
    if let Some(text) = buf.as_mut() {
        let resp = ui.add_sized(
            egui::vec2(44.0, 18.0),
            egui::TextEdit::singleline(text)
                .id(edit_id)
                .char_limit(3)
                .align(egui::Align2::CENTER_CENTER)
                .font(egui::FontId::proportional(12.0))
                .text_color(egui::Color32::from_gray(60))
                .margin(egui::Margin::ZERO)
                .frame(egui::Frame::NONE)
                .desired_width(44.0),
        );
        // 输入框首次出现时全选原值，直接键入就能替换（此时焦点已在上一帧预定）。
        if ui.data(|d| d.get_temp::<bool>(fresh_id)).unwrap_or(false) {
            let mut state = egui::TextEdit::load_state(ui.ctx(), edit_id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::select_all_str(text)));
            state.store(ui.ctx(), resp.id);
            ui.data_mut(|d| d.remove_temp::<bool>(fresh_id));
        }
        if resp.changed() {
            ui.data_mut(|d| d.insert_temp(buf_id, text.clone()));
        }
        if !resp.lost_focus() {
            return (false, false);
        }
        let mut changed = false;
        if let Ok(parsed) = text.trim().parse::<usize>() {
            let clamped = parsed.clamp(min, max);
            if clamped != *value {
                *value = clamped;
                changed = true;
            }
        }
        ui.data_mut(|d| d.remove_temp::<String>(buf_id));
        return (changed, true);
    }
    let (vrect, resp) = ui.allocate_exact_size(egui::vec2(44.0, 18.0), egui::Sense::click());
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::Text)
        .on_hover_text("点击直接输入");
    ui.painter().text(
        vrect.center(),
        egui::Align2::CENTER_CENTER,
        value.to_string(),
        egui::FontId::proportional(12.0),
        egui::Color32::from_gray(60),
    );
    if resp.clicked() {
        ui.data_mut(|d| d.insert_temp(buf_id, value.to_string()));
        ui.data_mut(|d| d.insert_temp(fresh_id, true));
        // 输入框要到下一帧才创建，先把焦点预定给它。
        ui.memory_mut(|m| m.request_focus(edit_id));
    }
    (false, false)
}

/// 面板关闭时清掉残留的编辑缓冲：返回是否确实清理过（需要把焦点还给输入栏）。
fn clear_stepper_buf(ui: &Ui, label: &str) -> bool {
    let buf_id = egui::Id::unique(("stepper_buf", label));
    ui.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique(("stepper_fresh", label))));
    ui.data_mut(|d| d.remove_temp::<String>(buf_id)).is_some()
}

/// 胶囊内的 − / + 按钮：20×18 的纯文字点击区。
fn stepper_symbol(ui: &mut Ui, text: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(20.0, 18.0), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let color = if resp.hovered() {
        egui::Color32::from_gray(20)
    } else {
        egui::Color32::from_gray(90)
    };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(13.0),
        color,
    );
    resp.clicked()
}

/// 覆盖模式：左右键把高亮移到已输入的字上；高亮在某个已输入字上时，
/// 退格 / 删除键移除该字（用于改掉打错的字）。
fn handle_overlay_review(app: &mut TypingApp, ctx: &Context) {
    if app.cfg.input_mode != InputMode::Overlay
        || app.cfg.mode == Mode::Free
        || app.ime_composing
    {
        return;
    }
    let Some(session) = app.session.as_ref() else {
        return;
    };
    let len = session.input.chars().count();
    let left = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft));
    let right = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight));
    if left {
        if len > 0 {
            let cur = app.overlay_sel.unwrap_or(len);
            app.overlay_sel = Some(cur.saturating_sub(1));
        }
    } else if right {
        if let Some(cur) = app.overlay_sel {
            app.overlay_sel = if cur + 1 < len { Some(cur + 1) } else { None };
        }
    }
    let Some(sel) = app.overlay_sel else {
        return;
    };
    if sel >= len {
        return;
    }
    // 高亮在已输入字上时，新输入的字覆盖该字（依次向右覆盖），而不是插入到末尾。
    let mut typed: Vec<char> = Vec::new();
    ctx.input_mut(|i| {
        i.events.retain(|ev| {
            let text = match ev {
                egui::Event::Text(t) => t,
                egui::Event::Ime(egui::ImeEvent::Commit(t)) => t,
                _ => return true,
            };
            typed.extend(text.chars());
            false
        });
    });
    if !typed.is_empty() {
        let mut chars: Vec<char> = app.typing_input.chars().collect();
        let mut idx = sel;
        for ch in typed {
            if idx < chars.len() {
                chars[idx] = ch;
            } else {
                chars.push(ch);
            }
            idx += 1;
        }
        app.typing_input = chars.into_iter().collect();
        let new_len = app.typing_input.chars().count();
        app.overlay_sel = if idx < new_len { Some(idx) } else { None };
        app.compare_follow_pending = true;
    }
    let back = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace));
    let delete = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Delete));
    if !(back || delete) {
        return;
    }
    let mut chars: Vec<char> = app.typing_input.chars().collect();
    if sel < chars.len() {
        chars.remove(sel);
        app.typing_input = chars.into_iter().collect();
        let new_len = app.typing_input.chars().count();
        app.overlay_sel = if sel < new_len { Some(sel) } else { None };
        app.compare_follow_pending = true;
    }
}

/// 翻页/方向快捷键。F1-F7 与 ESC 已由 `TypingApp::handle_hotkeys` 统一处理。
fn handle_navigation_shortcuts(app: &mut TypingApp, ctx: &Context) {
    // 翻页键作用范围跟随激活区域：对照区激活时控制对照区，否则控制输入区。
    let compare_active = ctx.memory(|m| m.has_focus(compare_focus_id()));
    if compare_active {
        let up = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp));
        let down = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown));
        let page_up = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::PageUp));
        let page_down = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::PageDown));

        let mut row_delta = 0i32;
        if up {
            row_delta -= 1;
        }
        if down {
            row_delta += 1;
        }
        let page = app.cfg.compare_rows.max(1) as i32;
        if page_up {
            row_delta -= page;
        }
        if page_down {
            row_delta += page;
        }
        if row_delta != 0 {
            app.compare_key_rows += row_delta;
            app.compare_follow_pending = false;
        }
    } else {
        // 输入区 PageUp/PageDown 等价于把光标上下移动一屏（行数=输入框可见行数）：
        // 由 TextEdit 移动光标，输入区随光标贴齐滚动，避免光标留在视口外。
        let page_up = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::PageUp));
        let page_down = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::PageDown));
        let key = if page_up {
            Some(egui::Key::ArrowUp)
        } else if page_down {
            Some(egui::Key::ArrowDown)
        } else {
            None
        };
        if let Some(key) = key {
            let steps = app.cfg.input_rows.max(1);
            ctx.input_mut(|i| {
                for _ in 0..steps {
                    for pressed in [true, false] {
                        i.events.push(egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        });
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui;

    use super::{clamp_input, is_code_dump, is_code_leak, is_typing_key, metric_cells, removed_chars};

    #[test]
    fn typing_keys_exclude_navigation_and_function_keys() {
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        // 真正会产生字符或编辑文字的按键仍算输入（开始/恢复计时）。
        for k in [egui::Key::A, egui::Key::Space, egui::Key::Backspace, egui::Key::Enter] {
            assert!(is_typing_key(&key(k)), "{k:?}");
        }
        // 方向键 / 翻页 / 行首尾 / 删除 / Tab / 功能键只是浏览，不算输入。
        for k in [
            egui::Key::ArrowLeft,
            egui::Key::ArrowRight,
            egui::Key::ArrowUp,
            egui::Key::ArrowDown,
            egui::Key::PageUp,
            egui::Key::PageDown,
            egui::Key::Home,
            egui::Key::End,
            egui::Key::Insert,
            egui::Key::Delete,
            egui::Key::Tab,
            egui::Key::Escape,
            egui::Key::F3,
            egui::Key::F10,
        ] {
            assert!(!is_typing_key(&key(k)), "{k:?}");
        }
        // Ctrl/Alt 组合键也不触发计时。
        assert!(!is_typing_key(&egui::Event::Key {
            key: egui::Key::C,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        }));
        // 文本与输入法事件照常算输入。
        assert!(is_typing_key(&egui::Event::Text("a".to_owned())));
        assert!(!is_typing_key(&egui::Event::Text(String::new())));
        assert!(is_typing_key(&egui::Event::Ime(egui::ImeEvent::Commit(
            "w".to_owned()
        ))));
    }

    #[test]
    fn clamp_input_truncates_extra_chars() {
        // 一次上屏多个字（词组）超出本段字数时，只保留前面的字。
        let mut s = String::from("箱助话或厚");
        clamp_input(&mut s, 3);
        assert_eq!(s, "箱助话");
        // 未超限时保持不变。
        let mut s = String::from("ab");
        clamp_input(&mut s, 5);
        assert_eq!(s, "ab");
    }

    #[test]
    fn metric_cells_show_dash_when_key_accuracy_missing() {
        let mut m = crate::model::SessionMetrics::default();
        m.key_accuracy = None;
        let cells = metric_cells(&m, crate::model::session::Mode::Follow);
        assert_eq!(cells.last().map(String::as_str), Some("—"));
        m.key_accuracy = Some(93.4);
        let cells = metric_cells(&m, crate::model::session::Mode::Follow);
        assert_eq!(cells.last().map(String::as_str), Some("93%"));
    }

    #[test]
    fn code_dump_only_multi_letter_commits() {
        // 组合被打断后的短时间窗内，只有整串编码（≥2 个字母）按泄漏丢弃；
        // 单个字母 / 普通文本事件照常输入，避免中文输入法下的英文被误吞。
        assert!(is_code_dump(&egui::Event::Ime(egui::ImeEvent::Commit(
            "abcd".to_owned()
        ))));
        assert!(is_code_dump(&egui::Event::Ime(egui::ImeEvent::Commit(
            "jf".to_owned()
        ))));
        assert!(!is_code_dump(&egui::Event::Ime(egui::ImeEvent::Commit(
            "a".to_owned()
        ))));
        assert!(!is_code_dump(&egui::Event::Text("abcd".to_owned())));
        assert!(!is_code_dump(&egui::Event::Ime(egui::ImeEvent::Commit(
            "中文".to_owned()
        ))));
    }

    #[test]
    fn code_leak_only_pure_ascii_letters() {
        assert!(is_code_leak(&egui::Event::Text("wqvb".to_owned())));
        assert!(is_code_leak(&egui::Event::Ime(egui::ImeEvent::Commit(
            "abcd".to_owned()
        ))));
        // 含中文 / 数字 / 混合内容不算编码泄漏，保持原样。
        assert!(!is_code_leak(&egui::Event::Text("中a".to_owned())));
        assert!(!is_code_leak(&egui::Event::Text("a1".to_owned())));
        assert!(!is_code_leak(&egui::Event::Ime(egui::ImeEvent::Commit(
            "中文".to_owned()
        ))));
        assert!(!is_code_leak(&egui::Event::Text(String::new())));
    }

    #[test]
    fn wrapped_row_first_char_positions_on_its_own_row() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        let font = egui::FontId::proportional(20.0);
        let measure = |text: &str, wrap_w: f32| {
            let chars: Vec<char> = text.chars().collect();
            let states = vec![crate::model::session::CharState::Correct; chars.len()];
            let mut job = super::build_overlay_job(
                &chars,
                0,
                &states,
                crate::model::session::Mode::Follow,
                &font,
                egui::Color32::WHITE,
                egui::Color32::GRAY,
                chars.len(),
                24.0,
            );
            job.wrap.max_width = wrap_w;
            ctx.fonts_mut(|f| f.layout_job(job))
        };
        let probe = measure("mmmm", 1000.0);
        let adv = probe.size().x / 4.0;
        // 每行恰好放下 4 个字符，第二个"段"（第二行）从索引 4 开始。
        let wrap_w = adv * 4.0 + 0.5;
        let galley = measure("mmmmmmmm", wrap_w);
        assert_eq!(galley.rows.len(), 2);
        assert_eq!(galley.rows[0].text(), "mmmm");
        assert_eq!(galley.rows[1].text(), "mmmm");

        let row1_top = galley.rows[1].pos.y;
        let mut start_cursor = egui::text::CCursor::new(4);
        start_cursor.prefer_next_row = true;
        let here = galley.pos_from_cursor(start_cursor);
        assert_eq!(here.min.y, row1_top);
        assert_eq!(here.min.x, 0.0);

        // 行尾字符的右边界仍应留在本行，不能跳到下一行。
        let last = galley.pos_from_cursor(egui::text::CCursor::new(3));
        let last_next = galley.pos_from_cursor(egui::text::CCursor::new(4));
        assert_eq!(last.min.y, galley.rows[0].pos.y);
        assert_eq!(last_next.min.y, galley.rows[0].pos.y);
        assert!(last_next.min.x > last.min.x);
    }

    #[test]
    fn removed_chars_counts_deletions_only() {
        assert_eq!(removed_chars("abc", "abc"), 0);
        assert_eq!(removed_chars("abc", "ab"), 1);
        assert_eq!(removed_chars("abc", ""), 3);
        assert_eq!(removed_chars("abc", "abcd"), 0);
        assert_eq!(removed_chars("abcd", "ad"), 2);
        assert_eq!(removed_chars("abc", "axc"), 1);
        // 回改后重新上屏正确字：只统计被删掉的旧字。
        assert_eq!(removed_chars("abX", "abY"), 1);
    }
}
