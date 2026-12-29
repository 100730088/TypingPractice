//! 独立子窗口（发文 / 提示设置）共用的自绘标题栏与无边框窗口配置。

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    Ui, Vec2, ViewportBuilder, ViewportCommand,
};

/// 标题栏高度（所有窗口统一）。
pub const TITLE_H: f32 = 26.0;
pub const WINDOW_RADIUS: u8 = 4;

/// 强调蓝（激活态 / 选中色），各窗口统一。
pub const ACCENT: Color32 = Color32::from_rgb(0x20, 0x60, 0xC0);
/// 主窗口与设置类窗口的底色 #EBECF0。
pub const WINDOW_BG: Color32 = Color32::from_rgb(0xEB, 0xEC, 0xF0);
/// 发文 / 成绩查询窗口的外层底色（灰 240）。
pub const OUTER_BG: Color32 = Color32::from_gray(240);

/// 发文 / 成绩窗口的胶囊轨道底色。
pub const CAPSULE_TRACK: Color32 = Color32::from_rgb(0xC9, 0xD0, 0xDB);
/// 胶囊未选中段悬停底色。
pub const CAPSULE_HOVER: Color32 = Color32::from_rgb(0xD8, 0xDE, 0xE8);
/// 发文 / 成绩窗口的普通按钮底色。
pub const BUTTON_BG: Color32 = Color32::from_rgb(0xDC, 0xE2, 0xEB);
/// 普通按钮悬停底色。
pub const BUTTON_HOVER: Color32 = Color32::from_rgb(0xD0, 0xD7, 0xE2);
/// 普通按钮按下底色。
pub const BUTTON_ACTIVE: Color32 = Color32::from_rgb(0xC0, 0xC9, 0xD6);
/// 按钮边框色。
pub const BUTTON_BORDER: Color32 = Color32::from_rgb(0xAE, 0xB7, 0xC4);
/// 复选框式按钮未选中底色。
pub const CHECK_BUTTON_BG: Color32 = Color32::from_rgb(0xDD, 0xE3, 0xEC);
/// 复选框式按钮悬停底色。
pub const CHECK_BUTTON_HOVER: Color32 = Color32::from_rgb(0xD2, 0xD9, 0xE4);

/// 给发文 / 成绩窗口内 egui 自绘的按钮、下拉框套用统一按钮配色：
/// 只改 weak_bg_fill（按钮/下拉底色）与 bg_stroke，bg_fill 留给滚动条使用。
pub fn apply_control_palette(ui: &mut Ui) {
    let w = &mut ui.visuals_mut().widgets;
    for (state, fill) in [
        (&mut w.inactive, BUTTON_BG),
        (&mut w.hovered, BUTTON_HOVER),
        (&mut w.active, BUTTON_ACTIVE),
        (&mut w.open, BUTTON_HOVER),
    ] {
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, BUTTON_BORDER);
    }
}

/// 弹层 / 菜单内使用：在普通控件配色基础上，把选中项统一为强调蓝底白字。
pub fn apply_menu_palette(ui: &mut Ui) {
    apply_control_palette(ui);
    let visuals = ui.visuals_mut();
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
}

/// 主菜单 / 右键菜单的扁平菜单项：默认无底色、无边框，
/// 悬停或展开时浅蓝灰底，选中项强调蓝底白字。
pub fn apply_flat_menu_palette(ui: &mut Ui) {
    let w = &mut ui.visuals_mut().widgets;
    for (state, fill) in [
        (&mut w.inactive, Color32::TRANSPARENT),
        (&mut w.hovered, CAPSULE_HOVER),
        (&mut w.active, BUTTON_ACTIVE),
        (&mut w.open, CAPSULE_HOVER),
    ] {
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::NONE;
        state.corner_radius = CornerRadius::same(3);
    }
    let visuals = ui.visuals_mut();
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
}

/// 单行文本的排版宽度（各窗口按文本算控件宽度时共用）。
pub fn text_width(ui: &Ui, text: &str, font: &FontId) -> f32 {
    ui.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font.clone(), Color32::BLACK).size().x)
}

/// 弹层的可用高度（视口高度减去上下留白）。
/// egui 弹层只能在窗口客户区内绘制，比窗口还高的菜单会被系统窗口裁掉，
/// 所以弹层内容需按此高度限高并允许滚动。
pub fn popup_max_height(ui: &Ui) -> f32 {
    (ui.ctx().content_rect().height() - 16.0).max(48.0)
}

/// 子窗口构造参数：各窗口只有尺寸、可缩放、透明三项不同，其余共用。
pub struct WindowCfg<'a> {
    pub title: &'a str,
    /// 首次打开时的窗口尺寸；None 表示由首帧内容算出尺寸后再设置。
    pub size: Option<[f32; 2]>,
    pub min_size: Option<[f32; 2]>,
    pub resizable: bool,
    pub transparent: bool,
    /// 为 false 时先以隐藏状态创建，等首帧绘制完成后再显示，避免打开时闪烁。
    pub shown: bool,
    pub always_on_top: bool,
}

impl<'a> WindowCfg<'a> {
    /// 缺省：不可缩放、透明圆角、尺寸由内容决定。
    pub fn new(title: &'a str, shown: bool, always_on_top: bool) -> Self {
        Self {
            title,
            size: None,
            min_size: None,
            resizable: false,
            transparent: true,
            shown,
            always_on_top,
        }
    }
}

/// 构造无系统标题栏的子窗口配置。
pub fn window_builder(cfg: WindowCfg<'_>) -> ViewportBuilder {
    let mut builder = ViewportBuilder::default()
        .with_title(cfg.title)
        .with_resizable(cfg.resizable)
        .with_decorations(false)
        .with_transparent(cfg.transparent)
        .with_visible(cfg.shown)
        .with_window_level(if cfg.always_on_top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        });
    if let Some(size) = cfg.size {
        builder = builder.with_inner_size(size);
    }
    if let Some(min_size) = cfg.min_size {
        builder = builder.with_min_inner_size(min_size);
    }
    builder
}

/// 画圆角窗口底色（圆角外透明）。
pub fn paint_bg(ui: &Ui, full: Rect, bg: Color32) {
    ui.painter().rect_filled(full, CornerRadius::same(WINDOW_RADIUS), bg);
}

/// 自绘标题栏：可拖拽移动，左侧标题，右侧最小化/关闭。
pub fn draw_title_bar(ui: &mut Ui, full: Rect, title: &str, id_prefix: &str) -> f32 {
    let geo = title_bar_geometry(full, 2);
    title_bar_frame(
        ui,
        geo.bar,
        crate::ui::typing::BOX_BG,
        Id::unique(format!("{id_prefix}_title_drag")),
    );

    ui.painter().text(
        Pos2::new(geo.bar.left() + 14.0, geo.cy),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(14.0),
        Color32::from_gray(35),
    );

    let min = title_button(
        ui,
        geo.min,
        Id::unique(format!("{id_prefix}_title_min")),
        TitleIcon::Minimize,
        Color32::from_gray(60),
        false,
    );
    if min.clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
    }

    let close = title_button(
        ui,
        geo.close,
        Id::unique(format!("{id_prefix}_title_close")),
        TitleIcon::Close,
        Color32::from_gray(60),
        false,
    );
    if close.clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
    }

    TITLE_H
}

/// 标题栏几何：右侧按钮从右往左依次是 关闭 / 最小化 / 第三个（置顶或最大化）。
pub struct TitleBarGeometry {
    pub bar: Rect,
    pub cy: f32,
    pub close: Rect,
    pub min: Rect,
    /// 第三个按钮：主窗口为置顶，成绩查询为最大化。
    pub extra: Option<Rect>,
}

/// 按右侧按钮个数（1~3）计算标题栏几何。
/// 按钮为 (TITLE_H-4) 见方的正方形，关闭按钮右边缘距窗口右边缘 3，相邻按钮间隔 2。
pub fn title_bar_geometry(full: Rect, buttons: usize) -> TitleBarGeometry {
    let bar = Rect::from_min_size(full.min, Vec2::new(full.width(), TITLE_H));
    let cy = bar.center().y;
    let size = Vec2::splat(TITLE_H - 4.0);
    let step = size.x + 2.0;
    let close = Rect::from_center_size(Pos2::new(bar.right() - 3.0 - size.x * 0.5, cy), size);
    let min = Rect::from_center_size(Pos2::new(close.center().x - step, cy), size);
    let extra =
        (buttons >= 3).then(|| Rect::from_center_size(Pos2::new(min.center().x - step, cy), size));
    TitleBarGeometry { bar, cy, close, min, extra }
}

/// 画标题栏底板（上沿圆角 + 底部 1px 分隔线），并注册拖拽区。
pub fn title_bar_frame(ui: &mut Ui, bar: Rect, bg: Color32, id: Id) -> Response {
    let painter = ui.painter().clone();
    painter.rect_filled(
        bar,
        CornerRadius { nw: WINDOW_RADIUS, ne: WINDOW_RADIUS, sw: 0, se: 0 },
        bg,
    );
    painter.line_segment(
        [Pos2::new(bar.min.x, bar.max.y - 1.0), Pos2::new(bar.max.x, bar.max.y - 1.0)],
        Stroke::new(1.0, Color32::from_gray(210)),
    );
    let drag = ui.interact(bar, id, Sense::click_and_drag());
    // click_and_drag 要等指针移动超过 max_click_dist（默认 6px）才判定为拖动，
    // 表现为“先移动一小段才开始拖”。这里改成按住后指针一开始动就交拖给窗口，
    // 跟手且不留 6px 空档。
    // 不在“按下当帧”就拖：单纯点一下标题栏也会进系统拖动循环，窗口会闪一下。
    let moved = ui.input(|i| i.pointer.delta() != Vec2::ZERO);
    if drag.is_pointer_button_down_on() && moved {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    } else if drag.drag_started_by(egui::PointerButton::Primary) {
        // 兜底：按下当帧未命中（如首帧还没有控件矩形）时仍按原拖动阈值触发。
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    drag
}

/// 标题栏按钮图标。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TitleIcon {
    /// 置顶：顶部横条 + 向上箭头。
    Pin,
    /// 最小化：一道横线。
    Minimize,
    /// 最大化 / 还原：方框（还原为双层方框）。
    Maximize,
    /// 关闭：叉。
    Close,
}

/// 画一个标题栏按钮（悬停底色 + 图标），返回交互响应。
/// `icon_color` 为非悬停时的图标颜色（置顶按钮按是否置顶传入不同颜色）。
pub fn title_button(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    icon: TitleIcon,
    icon_color: Color32,
    maximized: bool,
) -> Response {
    let resp = ui.interact(rect, id, Sense::click());
    let painter = ui.painter().clone();
    // 关闭按钮悬停为红底白叉，其余为浅灰底。
    let hover_bg = if icon == TitleIcon::Close {
        Color32::from_rgb(232, 17, 35)
    } else {
        Color32::from_gray(225)
    };
    if resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(4), hover_bg);
    }
    let color = if icon == TitleIcon::Close && resp.hovered() {
        Color32::WHITE
    } else {
        icon_color
    };
    let c = rect.center();
    match icon {
        TitleIcon::Pin => {
            // 横条与竖杆落在整数像素上，避免抗锯齿让重心偏移。
            let cx = c.x.round();
            let cy = c.y.round();
            let (y_bar, y_tip, y_tail) = (cy - 6.0, cy - 5.0, cy + 6.0);
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(cx - 7.0, y_bar), Pos2::new(cx + 7.0, y_bar + 1.0)),
                0.0,
                color,
            );
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(cx - 1.0, y_tip), Pos2::new(cx + 1.0, y_tail)),
                0.0,
                color,
            );
            let stroke = Stroke::new(1.6, color);
            painter.line_segment([Pos2::new(cx - 5.0, y_tip + 5.0), Pos2::new(cx, y_tip)], stroke);
            painter.line_segment([Pos2::new(cx + 5.0, y_tip + 5.0), Pos2::new(cx, y_tip)], stroke);
        }
        TitleIcon::Minimize => {
            painter.line_segment(
                [Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x + 5.0, c.y)],
                Stroke::new(1.4, color),
            );
        }
        TitleIcon::Maximize => {
            let s = 5.0;
            let stroke = Stroke::new(1.4, color);
            if maximized {
                // 还原图标：两层方框错开。
                painter.rect_stroke(
                    Rect::from_center_size(
                        Pos2::new(c.x + 1.5, c.y - 1.5),
                        Vec2::new(2.0 * s - 3.0, 2.0 * s - 3.0),
                    ),
                    CornerRadius::same(0),
                    stroke,
                    StrokeKind::Middle,
                );
                painter.rect_stroke(
                    Rect::from_center_size(
                        Pos2::new(c.x - 1.5, c.y + 1.5),
                        Vec2::new(2.0 * s - 3.0, 2.0 * s - 3.0),
                    ),
                    CornerRadius::same(0),
                    stroke,
                    StrokeKind::Middle,
                );
            } else {
                painter.rect_stroke(
                    Rect::from_center_size(c, Vec2::new(2.0 * s, 2.0 * s)),
                    CornerRadius::same(0),
                    stroke,
                    StrokeKind::Middle,
                );
            }
        }
        TitleIcon::Close => {
            let d = 5.0;
            let stroke = Stroke::new(1.4, color);
            painter.line_segment(
                [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
                stroke,
            );
        }
    }
    resp
}
