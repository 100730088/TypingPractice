//! 字体注册：界面中文字体（微软雅黑）+ 字根字体（文楷字根.ttf）。
//! 移植自 WindInput_Dict `src/fonts.rs`。
//! 字根码表存的是 PUA 私用区字符（U+E000 段），系统字体不覆盖，
//! 必须单独注册为 egui 自定义 FontFamily 才能渲染成字根图形。

use std::sync::{Arc, Mutex, OnceLock};

use eframe::egui::{Context, FontData, FontDefinitions, FontFamily};
use memmap2::Mmap;

use super::loader::resolve_path;
use crate::store::Config;

/// 已注册的字根字体家族名（渲染字根前先确认家族存在，避免 egui 找不到家族 panic）。
static ROOT_FAMILIES: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

/// 可供示例区 / 输入区选择的界面字体。
pub struct FontChoice {
    pub key: &'static str,
    pub label: &'static str,
    files: &'static [&'static str],
}

pub const FONT_CHOICES: &[FontChoice] = &[
    FontChoice { key: "msyh", label: "微软雅黑", files: &["msyh.ttc", "msyh.ttf"] },
    FontChoice { key: "simsun", label: "宋体", files: &["simsun.ttc"] },
    FontChoice { key: "simhei", label: "黑体", files: &["simhei.ttf"] },
    FontChoice { key: "simkai", label: "楷体", files: &["simkai.ttf"] },
    FontChoice { key: "simfang", label: "仿宋", files: &["simfang.ttf"] },
    FontChoice { key: "dengxian", label: "等线", files: &["Deng.ttf"] },
];

/// 实际注册成功的字体 key（只有当前在用的字体才会真正读入内存）。
static REGISTERED: OnceLock<Mutex<Vec<&'static str>>> = OnceLock::new();

/// 编码提示用的等宽字体是否注册成功（install 可重复执行，故用 Mutex 覆盖旧值）。
static MONO_REGISTERED: OnceLock<Mutex<bool>> = OnceLock::new();

/// 编码提示用的等宽字体家族；系统里没有等宽字体时退回 egui 默认等宽链。
pub fn code_family() -> FontFamily {
    let mono = MONO_REGISTERED
        .get()
        .and_then(|m| m.lock().ok())
        .is_some_and(|g| *g);
    if mono {
        FontFamily::Name(Arc::from("ui:mono"))
    } else {
        FontFamily::Monospace
    }
}

/// 系统里可用的候选字体（只检查字体文件是否存在，不读入内存，
/// 真正加载在使用该字体时由 install 按需完成）。
pub fn available_choices() -> Vec<&'static FontChoice> {
    FONT_CHOICES
        .iter()
        .filter(|c| has_system_font(c.files))
        .collect()
}

/// 字体 key 对应的 egui FontFamily；未注册时退回默认比例字体。
pub fn family(key: &str) -> FontFamily {
    let guard = REGISTERED.get().and_then(|m| m.lock().ok());
    let reg: &[&'static str] = guard.as_deref().map(Vec::as_slice).unwrap_or(&[]);
    if reg.contains(&key) {
        FontFamily::Name(Arc::from(format!("ui:{key}").as_str()))
    } else {
        FontFamily::Proportional
    }
}

/// 字根字体对应的 egui FontFamily（渲染 PUA 字根串时用）；家族未注册时退回默认比例字体。
pub fn roots_family(name: &str) -> FontFamily {
    let n = name.trim();
    if n.is_empty() {
        return FontFamily::Proportional;
    }
    let registered = ROOT_FAMILIES
        .get()
        .and_then(|m| m.lock().ok().map(|v| v.iter().any(|x| x == n)))
        .unwrap_or(false);
    if registered {
        FontFamily::Name(Arc::from(format!("roots:{n}").as_str()))
    } else {
        FontFamily::Proportional
    }
}

/// 把字体文件内存映射成 egui 的 FontData。
/// 映射是只读的，且只有真正被解析 / 栅格化到的页才进入工作集，
/// 十几 MB 的中文字体不再整份读进进程内存。
fn mmap_font(path: &std::path::Path) -> Option<FontData> {
    let file = std::fs::File::open(path).ok()?;
    // SAFETY: 只读映射；字体文件在本进程运行期间不会被本程序修改，
    // 即使在 Windows 上被其它进程替换/删除，已建立的映射仍然有效。
    let mmap = unsafe { Mmap::map(&file) }.ok()?;
    Some(FontData::from_blob(Arc::new(mmap), 0))
}

/// 从系统字体目录找第一个可映射的字体文件。
fn system_font_data(names: &[&str]) -> Option<FontData> {
    for name in names {
        let p = std::path::Path::new(name);
        if p.is_absolute() {
            if let Some(data) = mmap_font(p) {
                return Some(data);
            }
        }
    }
    for dir in system_font_dirs() {
        for name in names {
            let p = dir.join(name);
            if p.is_file() {
                if let Some(data) = mmap_font(&p) {
                    return Some(data);
                }
            }
        }
    }
    None
}

/// 系统字体目录列表（Windows 字体目录 + 用户自装字体目录）。
fn system_font_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs = vec![std::path::PathBuf::from(r"C:\Windows\Fonts")];
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        dirs.push(std::path::Path::new(&local).join(r"Microsoft\Windows\Fonts"));
    }
    dirs
}

/// 判断候选字体文件是否存在（只做存在性检查，不读盘，用于填字体下拉列表）。
fn has_system_font(names: &[&str]) -> bool {
    for name in names {
        let p = std::path::Path::new(name);
        if p.is_absolute() && p.is_file() {
            return true;
        }
    }
    system_font_dirs()
        .iter()
        .any(|dir| names.iter().any(|name| dir.join(name).is_file()))
}

/// 注册字体到 egui 上下文：
/// - 界面字体：微软雅黑（TTC 第 0 号字面）插到 Proportional / Monospace 首位；
/// - 示例区 / 输入区当前选择的字体各注册为独立家族 `ui:<key>`；
/// - 字根字体：按提示设置卡片里的字体路径 / 家族名注册为 `roots:<家族名>` 族，
///   字体链 [字根字体, 界面字体]；勾了“字根字体回退”再接扩展区兜底字体。
///
/// 每个中文字体文件都有十几 MB，只加载真正在用的那几个；
/// `need_ext` 只在文本里出现 U+FFFF 以上扩展区汉字时由调用方置位。
pub fn install(ctx: &Context, cfg: &Config, need_ext: bool) {
    let roots_fallback = cfg.roots_fallback;
    let mut fd = FontDefinitions::default();
    fd.families.entry(FontFamily::Proportional).or_default();
    fd.families.entry(FontFamily::Monospace).or_default();

    // 需要用到的界面字体：微软雅黑（基础字体链）+ 示例区 / 输入区选择的字体。
    let mut wanted: Vec<&'static str> = vec!["msyh"];
    for key in [&cfg.compare_font, &cfg.input_font] {
        if let Some(c) = FONT_CHOICES.iter().find(|c| c.key == key.as_str()) {
            if !wanted.contains(&c.key) {
                wanted.push(c.key);
            }
        }
    }

    // 界面字体：微软雅黑，找不到就留 egui 默认（不至于整片豆腐块）。
    let ui_key = "ui:msyh";
    let mut ui_font_key: Option<String> = None;
    if let Some(data) = system_font_data(&["msyh.ttc", "msyh.ttf"]) {
        fd.font_data.insert(ui_key.to_owned(), Arc::new(data));
        for fam in [FontFamily::Proportional, FontFamily::Monospace] {
            if let Some(list) = fd.families.get_mut(&fam) {
                list.insert(0, ui_key.to_owned());
            }
        }
        ui_font_key = Some(ui_key.to_owned());
    }

    // CJK 扩展区兜底：微软雅黑不含 U+20000 以上汉字，挂宋体扩展族到链尾。
    // 扩展区字体（simsunb.ttf）有 20MB 左右，只有真有扩展区汉字时才加载。
    let mut ext_keys: Vec<String> = Vec::new();
    if need_ext {
        for ext in ["simsunb.ttf", "SimSun-ExtB.ttf", "SimsunExtG.ttf", "SimSun-ExtG.ttf"] {
            let Some(data) = system_font_data(&[ext]) else {
                continue;
            };
            let key = format!("ui:ext:{ext}");
            if fd.font_data.contains_key(&key) {
                continue;
            }
            fd.font_data.insert(key.clone(), Arc::new(data));
            for fam in [FontFamily::Proportional, FontFamily::Monospace] {
                if let Some(list) = fd.families.get_mut(&fam) {
                    if !list.contains(&key) {
                        list.push(key.clone());
                    }
                }
            }
            ext_keys.push(key);
        }
    }

    // 编码提示用等宽字体：Consolas 单独注册为 `ui:mono` 家族，
    // 链尾接界面字体链，缺字（如汉字）仍由微软雅黑等补上。
    let mut mono_ok = false;
    if let Some(data) = system_font_data(&["consola.ttf", "consola.ttc", "CascadiaMono.ttf"]) {
        let mono_key = "ui:mono:consolas";
        fd.font_data.insert(mono_key.to_owned(), Arc::new(data));
        let mut chain = vec![mono_key.to_owned()];
        if let Some(list) = fd.families.get(&FontFamily::Proportional) {
            for k in list {
                if k != mono_key && !chain.contains(k) {
                    chain.push(k.clone());
                }
            }
        }
        fd.families
            .insert(FontFamily::Name(Arc::from("ui:mono")), chain);
        mono_ok = true;
    }
    *MONO_REGISTERED.get_or_init(|| Mutex::new(false)).lock().unwrap() = mono_ok;

    // 可选的界面字体：每个注册为独立 FontFamily（`ui:<key>`），
    // 字体链 [所选字体, 默认比例链...]，缺字由微软雅黑 / 扩展区兜底。
    let mut registered: Vec<&'static str> = Vec::new();
    for choice in FONT_CHOICES {
        if !wanted.contains(&choice.key) {
            continue;
        }
        let data_key = if choice.key == "msyh" && fd.font_data.contains_key(ui_key) {
            ui_key.to_owned()
        } else if let Some(data) = system_font_data(choice.files) {
            let key = format!("ui:font:{}", choice.key);
            fd.font_data.insert(key.clone(), Arc::new(data));
            key
        } else {
            continue;
        };
        let mut chain = vec![data_key.clone()];
        if let Some(list) = fd.families.get(&FontFamily::Proportional) {
            for k in list {
                if k != &data_key && !chain.contains(k) {
                    chain.push(k.clone());
                }
            }
        }
        fd.families.insert(
            FontFamily::Name(Arc::from(format!("ui:{}", choice.key).as_str())),
            chain,
        );
        registered.push(choice.key);
    }
    *REGISTERED.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap() = registered;

    // 字根字体按需加载：只有当前生效且勾选“显示”的卡片、且开启了“显示字根”时，
    // 才映射它的字根字体；没开字根提示时不占这份内存。
    let mut registered_families: Vec<String> = Vec::new();
    if cfg.show_roots {
        if let Some(card) = cfg.effective_hint_card() {
            let family = card.font_family.trim();
            if !family.is_empty() && !card.font_path.trim().is_empty() {
                let path = resolve_path(&card.font_path);
                if let Some(data) = mmap_font(&path) {
                    let key = format!("roots:{family}");
                    fd.font_data.insert(key.clone(), Arc::new(data));
                    let mut chain = vec![key.clone()];
                    if let Some(ui) = &ui_font_key {
                        chain.push(ui.clone());
                    }
                    if roots_fallback {
                        chain.extend(ext_keys.iter().cloned());
                    }
                    fd.families
                        .insert(FontFamily::Name(Arc::from(key.as_str())), chain);
                    registered_families.push(family.to_owned());
                } else {
                    eprintln!("[fonts] 字根字体读取失败: {}", path.display());
                }
            }
        }
    }
    if let Ok(mut list) = ROOT_FAMILIES.get_or_init(|| Mutex::new(Vec::new())).lock() {
        *list = registered_families;
    }

    ctx.set_fonts(fd);
}
