//! 构建脚本：把 assets/app.ico 嵌入 Windows 可执行文件图标。
//! 使用 MinGW windres（GNU 工具链）；未安装 windres 时跳过，不影响编译，
//! 运行时窗口/任务栏图标仍由 main.rs 的 with_icon 提供。

use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR 应存在"),
    );
    let assets = manifest.join("assets");
    println!("cargo:rerun-if-changed={}", assets.join("app.ico").display());
    println!("cargo:rerun-if-changed={}", assets.join("app.rc").display());

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR 应存在")).join("app_icon.o");
    let status = Command::new("windres")
        .arg("--input")
        .arg(assets.join("app.rc"))
        .arg("--output")
        .arg(&out)
        .arg("--include-dir")
        .arg(&assets)
        .status();

    match status {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-arg-bins={}", out.display());
        }
        Ok(s) => println!("cargo:warning=windres 退出码 {s}，跳过 exe 图标"),
        Err(_) => println!("cargo:warning=未找到 windres，跳过 exe 图标"),
    }
}
