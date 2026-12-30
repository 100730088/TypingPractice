//! 极速跟打器 · Rust 离线版
//! 核心闭环：发文 → 打字 → 结果。无联网功能。

// 隐藏控制台窗口（否则会多出一个标题为 exe 路径的黑色窗口）。
#![windows_subsystem = "windows"]

mod app;
mod dict;
mod input;
mod model;
mod store;
// 移植自 typeset-rs 的排版核心：保留原始完整算法以便后续启用更多排版功能，
// 目前发文窗口只调用其中的标点转换，因此允许未使用的上游 API。
#[allow(dead_code)]
mod typeset;
mod ui;
mod win_edge;

use eframe::egui::{IconData, ViewportBuilder};

/// 窗口 / 任务栏标题（win_edge 按此标题匹配主窗口，需保持一致）。
pub const APP_TITLE: &str = "TypingPractice";

/// 窗口 / 任务栏图标：⌨️（256×256 未预乘 RGBA，构建期从 assets 嵌入）。
const ICON_RGBA: &[u8] = include_bytes!("../assets/icon_256.rgba");

fn main() -> eframe::Result<()> {
    // 启动参数 “last”：启动后自动继续上次进度。
    let resume_last = std::env::args()
        .skip(1)
        .any(|a| a.trim_start_matches('-').eq_ignore_ascii_case("last"));
    let cfg = store::Config::load();
    let window_level = if cfg.always_on_top {
        eframe::egui::WindowLevel::AlwaysOnTop
    } else {
        eframe::egui::WindowLevel::Normal
    };
    let icon = IconData {
        rgba: ICON_RGBA.to_vec(),
        width: 256,
        height: 256,
    };
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([960.0, 290.0])
            .with_min_inner_size([260.0, 160.0])
            .with_title(APP_TITLE)
            .with_icon(icon)
            // 去掉系统标题栏，改用自绘标题栏（含菜单/字根提示/窗口按钮）；
            // 透明底配合自绘圆角。
            .with_decorations(false)
            .with_transparent(true)
            .with_window_level(window_level),
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        APP_TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(app::TypingApp::new(cc, resume_last)))),
    )
}
