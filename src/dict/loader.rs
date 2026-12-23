//! 码表 / 拼音数据加载与解析。
//! 数据格式与 WindInput_Dict 一致：
//!   五笔拆字: 字符<TAB>字根序列(PUA)<TAB>编码<TAB>U+码点
//!   拼音反查: U+XXXX: py1,py2  # 汉字

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::store::HintCardCfg;

/// 五笔方案。三套数据全部加载，可随时切换。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub enum WubiScheme {
    #[default]
    Wubi86,
    Wubi98,
    Wubi06,
}

impl WubiScheme {
    pub const ALL: [WubiScheme; 3] = [
        WubiScheme::Wubi86,
        WubiScheme::Wubi98,
        WubiScheme::Wubi06,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WubiScheme::Wubi86 => "五笔86",
            WubiScheme::Wubi98 => "五笔98",
            WubiScheme::Wubi06 => "五笔06",
        }
    }

    /// 对应的提示设置卡片 key（默认三张卡片用同一组 key）。
    pub fn key(self) -> &'static str {
        match self {
            WubiScheme::Wubi86 => "wubi86",
            WubiScheme::Wubi98 => "wubi98",
            WubiScheme::Wubi06 => "wubi06",
        }
    }
}

/// 码表一条记录。
#[derive(Debug, Clone)]
pub struct Entry {
    #[allow(dead_code)]
    pub character: char,
    /// 字根序列（PUA 私用区字符，需字根字体渲染）。
    pub roots: String,
    pub code: String,
}

#[derive(Debug, Default)]
pub struct WubiTable {
    pub by_char: HashMap<char, Vec<Entry>>,
    #[allow(dead_code)]
    pub entries: usize,
}

/// 程序资源目录：优先 exe 同目录（发布时字根编码/文章/配置都跟着 exe 走），
/// 开发期 cargo run 时 exe 在 target 下，回退到 crate 根目录。
pub fn base_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let is_release_dir = ["字根编码", "data", "文章"]
                .iter()
                .any(|name| dir.join(name).is_dir())
                || dir.join("config.toml").is_file();
            if is_release_dir {
                return dir.to_path_buf();
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// 解析配置式路径（相对程序目录，如 `字根编码/wubi86_spelling.txt`）。
/// 开发期资源在 crate 的 Releases/ 下，找不到时再试 Releases/ 前缀。
pub fn resolve_path(raw: &str) -> PathBuf {
    let s = raw.trim();
    if s.is_empty() {
        return PathBuf::new();
    }
    let p = Path::new(s);
    if p.is_absolute() {
        return p.to_path_buf();
    }
    let base = base_dir();
    let rel = s.trim_start_matches(['\\', '/']);
    let direct = base.join(rel);
    if direct.exists() {
        return direct;
    }
    let in_releases = base.join("Releases").join(rel);
    if in_releases.exists() {
        return in_releases;
    }
    direct
}

fn parse_wubi(text: &str) -> WubiTable {
    let mut table = WubiTable::default();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 3 {
            continue;
        }
        let Some(character) = fields[0].trim().chars().next() else {
            continue;
        };
        let code = fields[2].trim().to_ascii_lowercase();
        if code.is_empty() {
            continue;
        }
        let entry = Entry {
            character,
            roots: fields[1].to_string(),
            code,
        };
        table.by_char.entry(character).or_default().push(entry);
        table.entries += 1;
    }
    table
}

fn parse_pinyin(text: &str) -> HashMap<char, Vec<String>> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let head = line.split('#').next().unwrap_or("").trim();
        let Some((code, pinyins)) = head.split_once(':') else {
            continue;
        };
        let hex = code.trim().trim_start_matches("U+").trim_start_matches("u+");
        let Ok(cp) = u32::from_str_radix(hex, 16) else {
            continue;
        };
        let Some(ch) = char::from_u32(cp) else {
            continue;
        };
        let list: Vec<String> = pinyins
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if !list.is_empty() {
            map.insert(ch, list);
        }
    }
    map
}

/// 去掉声调符号，便于显示/搜索无调拼音（如 gōng → gong）。
fn plain_pinyin(s: &str) -> String {
    s.trim()
        .to_ascii_lowercase()
        .chars()
        .filter_map(|c| match c {
            'ā' | 'á' | 'ǎ' | 'à' | 'ä' | 'â' | 'ã' | 'å' => Some('a'),
            'ē' | 'é' | 'ě' | 'è' | 'ë' | 'ê' => Some('e'),
            'ế' | 'ề' | 'ể' | 'ễ' | 'ệ' => Some('e'),
            'ī' | 'í' | 'ǐ' | 'ì' | 'ï' | 'î' => Some('i'),
            'ō' | 'ó' | 'ǒ' | 'ò' | 'ö' | 'ô' | 'õ' => Some('o'),
            'ū' | 'ú' | 'ǔ' | 'ù' | 'û' => Some('u'),
            'ǖ' | 'ǘ' | 'ǚ' | 'ǜ' | 'ü' => Some('v'),
            'ń' | 'ň' | 'ǹ' => Some('n'),
            'ḿ' => Some('m'),
            c if c.is_ascii() => Some(c),
            _ => None,
        })
        .collect()
}

/// 当前字的提示信息。
#[derive(Debug, Clone, Default)]
pub struct Hint {
    /// 五笔编码（当前方案）。
    pub code: String,
    /// 字根序列（PUA 字符，用字根字体渲染）。
    pub roots: String,
    /// 拼音（带调，取最常用读音）。
    pub pinyin: String,
    /// 拼音（无调）。
    pub pinyin_plain: String,
}

/// 全部字典数据。
#[derive(Debug, Default)]
pub struct Dict {
    /// 按提示设置卡片的 key 存码表。
    tables: HashMap<String, WubiTable>,
    pinyin: HashMap<char, Vec<String>>,
}

impl Dict {
    /// 按提示设置里的卡片列表加载码表（约 3MB，后台线程调用），另加载拼音表。
    pub fn load(cards: &[HintCardCfg]) -> Self {
        let mut dict = Dict::default();
        for card in cards {
            if card.spelling_path.trim().is_empty() {
                continue;
            }
            let path = resolve_path(&card.spelling_path);
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    dict.tables.insert(card.key.clone(), parse_wubi(&text));
                }
                Err(e) => {
                    eprintln!("[dict] 读取 {} 失败: {}", path.display(), e);
                }
            }
        }
        let path = resolve_path("字根编码/pinyin_map.txt");
        match std::fs::read_to_string(&path) {
            Ok(text) => dict.pinyin = parse_pinyin(&text),
            Err(e) => eprintln!("[dict] 读取拼音表失败: {}", e),
        }
        dict
    }

    /// 查询某个字在指定卡片码表下的编码 / 字根 / 拼音。
    pub fn hint(&self, card_key: &str, ch: char) -> Option<Hint> {
        let mut hint = Hint::default();
        if let Some(table) = self.tables.get(card_key) {
            if let Some(entries) = table.by_char.get(&ch) {
                if let Some(e) = entries.first() {
                    hint.code = e.code.clone();
                    hint.roots = e.roots.clone();
                }
            }
        }
        if let Some(pys) = self.pinyin.get(&ch) {
            if let Some(py) = pys.first() {
                hint.pinyin = py.clone();
                hint.pinyin_plain = plain_pinyin(py);
            }
        }
        if hint.code.is_empty() && hint.roots.is_empty() && hint.pinyin.is_empty() {
            None
        } else {
            Some(hint)
        }
    }

    /// 理论码长：文本中各字五笔编码长度的平均值。
    pub fn theoretical_code_length(&self, scheme: WubiScheme, text: &str) -> f64 {
        let Some(table) = self.tables.get(scheme.key()) else {
            return 0.0;
        };
        let mut total = 0usize;
        let mut count = 0usize;
        for ch in text.chars() {
            if let Some(entries) = table.by_char.get(&ch) {
                if let Some(e) = entries.first() {
                    total += e.code.len();
                    count += 1;
                }
            }
        }
        if count == 0 {
            0.0
        } else {
            total as f64 / count as f64
        }
    }

    /// 字典是否加载完成（至少有一套码表）。
    /// 是否已成功加载（测试用）。
    #[allow(dead_code)]
    pub fn is_ready(&self) -> bool {
        !self.tables.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_wubi_four_columns() {
        let text = "# 注释\n工\taaaa根\taaaa\tU+5DE5\n";
        let table = parse_wubi(text);
        assert_eq!(table.entries, 1);
        let e = &table.by_char.get(&'工').unwrap()[0];
        assert_eq!(e.code, "aaaa");
        assert_eq!(e.roots, "aaaa根");
    }

    #[test]
    fn parse_pinyin_multi() {
        let text = "# 注释\nU+3007: líng,yuán,xīng  # 〇\n";
        let map = parse_pinyin(text);
        assert_eq!(map.get(&'〇').unwrap(), &["líng", "yuán", "xīng"]);
    }

    #[test]
    fn plain_pinyin_strips_tones() {
        assert_eq!(plain_pinyin("líng"), "ling");
        assert_eq!(plain_pinyin("lǜ"), "lv");
    }

    #[test]
    fn real_data_loads_and_schemes_differ() {
        let cards = crate::store::Config::default().hint_cards;
        let dict = Dict::load(&cards);
        assert!(dict.is_ready(), "真实 data 目录应成功加载");

        // 同一字在三套五笔下编码不同（"为"：86=ylyi / 98=yeyi / 06=ytny）。
        let wei86 = dict.hint("wubi86", '为').expect("86 应有'为'");
        let wei98 = dict.hint("wubi98", '为').expect("98 应有'为'");
        let wei06 = dict.hint("wubi06", '为').expect("06 应有'为'");
        assert_eq!(wei86.code, "ylyi");
        assert_eq!(wei98.code, "yeyi");
        assert_eq!(wei06.code, "ytny");

        // 字根串非空且为 PUA 区字符（U+E000 段），需字根字体渲染。
        assert!(!wei86.roots.is_empty(), "字根串不应为空");
        assert!(
            wei86.roots.chars().any(|c| (0xE000..=0xE230).contains(&(c as u32))),
            "字根串应含 PUA 字符"
        );

        // 拼音反查可用。
        let de = dict.hint("wubi86", '的').expect("应有'的'");
        assert!(!de.pinyin.is_empty(), "应有拼音");
        assert_eq!(de.pinyin_plain, "de");

        // 理论码长可计算（"字的"两字）。
        let len = dict.theoretical_code_length(WubiScheme::Wubi86, "字为");
        assert!(len > 0.0 && len <= 4.0, "理论码长应在合理范围: {}", len);
    }
}
