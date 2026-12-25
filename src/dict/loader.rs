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
/// 紧凑存储：编码与字根都拼在码表共享的字符串缓冲里，这里只存区间，
/// 每条 16 字节且不再各自做两次堆分配（三套码表共九万多条，能省下约二十 MB）。
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    code_start: u32,
    code_len: u32,
    roots_start: u32,
    roots_len: u32,
}

#[derive(Debug, Default)]
pub struct WubiTable {
    /// 每个字的条目是定长切片（构建期用 Vec，收尾时压紧），避免 Vec 容量冗余。
    pub by_char: HashMap<char, Box<[Entry]>>,
    /// 全部编码拼在一起（ASCII 小写）。
    codes: String,
    /// 全部字根串（PUA 字符）拼在一起。
    roots: String,
    #[allow(dead_code)]
    pub entries: usize,
}

impl WubiTable {
    /// 某条记录的编码。
    pub fn code(&self, e: &Entry) -> &str {
        let start = e.code_start as usize;
        &self.codes[start..start + e.code_len as usize]
    }

    /// 某条记录的字根串。
    pub fn roots(&self, e: &Entry) -> &str {
        let start = e.roots_start as usize;
        &self.roots[start..start + e.roots_len as usize]
    }
}

/// 构建期缓冲：追加方便，建好后一次性收尾压成 `WubiTable`。
#[derive(Debug, Default)]
struct TableBuilder {
    by_char: HashMap<char, Vec<Entry>>,
    codes: String,
    roots: String,
    entries: usize,
}

impl TableBuilder {
    fn push(&mut self, ch: char, roots: &str, code: &str) {
        let entry = Entry {
            code_start: self.codes.len() as u32,
            code_len: code.len() as u32,
            roots_start: self.roots.len() as u32,
            roots_len: roots.len() as u32,
        };
        self.codes.push_str(code);
        self.roots.push_str(roots);
        self.by_char.entry(ch).or_default().push(entry);
        self.entries += 1;
    }

    /// 收尾：条目改成定长 `Box<[Entry]>`、字符串缓冲与哈希表收缩到实际大小，
    /// 去掉 Vec 增长留下的容量冗余和哈希表的空桶（九万多条可省下约 3MB）。
    fn finish(mut self) -> WubiTable {
        let mut by_char: HashMap<char, Box<[Entry]>> = HashMap::with_capacity(self.by_char.len());
        for (ch, list) in self.by_char.drain() {
            by_char.insert(ch, list.into_boxed_slice());
        }
        by_char.shrink_to_fit();
        self.codes.shrink_to_fit();
        self.roots.shrink_to_fit();
        WubiTable {
            by_char,
            codes: self.codes,
            roots: self.roots,
            entries: self.entries,
        }
    }
}

/// 程序资源目录：优先 exe 同目录（发布时字根编码/文章/配置都跟着 exe 走），
/// 开发期 cargo run 时 exe 在 target 下，回退到 crate 根目录。
pub fn base_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let is_release_dir = ["字根编码", "文章"]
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
    let mut table = TableBuilder::default();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split('\t');
        let Some(character) = fields.next().and_then(|f| f.trim().chars().next()) else {
            continue;
        };
        let Some(roots) = fields.next() else {
            continue;
        };
        let Some(raw_code) = fields.next() else {
            continue;
        };
        let code = raw_code.trim().to_ascii_lowercase();
        if code.is_empty() {
            continue;
        }
        table.push(character, roots, &code);
    }
    table.finish()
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
    /// 按提示设置卡片的 key 存码表（只保留正在使用的那一套，三套同时驻留约 14MB）。
    tables: HashMap<String, WubiTable>,
    pinyin: HashMap<char, Vec<String>>,
}

impl Dict {
    /// 加载当前在用的一套码表（约 1MB 文本，后台线程调用）与拼音表。
    /// 三套码表结构与内容完全相同、只是编码不同，用到哪套才解析哪套，
    /// 切换方案时由调用方重新加载。
    pub fn load(cards: &[HintCardCfg], active_key: &str) -> Self {
        let mut dict = Dict::default();
        if let Some(card) = cards.iter().find(|c| c.key == active_key) {
            if !card.spelling_path.trim().is_empty() {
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
                    hint.code = table.code(e).to_owned();
                    hint.roots = table.roots(e).to_owned();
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
                    total += table.code(e).len();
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
        assert_eq!(table.code(e), "aaaa");
        assert_eq!(table.roots(e), "aaaa根");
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

        // 只加载当前方案的一套码表，其余方案不驻留内存。
        let dict = Dict::load(&cards, "wubi86");
        assert!(dict.is_ready(), "真实码表应成功加载");
        assert!(dict.hint("wubi98", '为').is_none(), "未加载的方案不应有编码");

        // 同一字在三套五笔下编码不同（"为"：86=ylyi / 98=yeyi / 06=ytny）。
        for (key, code) in [("wubi86", "ylyi"), ("wubi98", "yeyi"), ("wubi06", "ytny")] {
            let dict = Dict::load(&cards, key);
            let hint = dict.hint(key, '为').unwrap_or_else(|| panic!("{key} 应有'为'"));
            assert_eq!(hint.code, code, "{key} 的编码应正确");

            // 字根串非空且为 PUA 区字符（U+E000 段），需字根字体渲染。
            assert!(!hint.roots.is_empty(), "字根串不应为空");
            assert!(
                hint.roots.chars().any(|c| (0xE000..=0xE230).contains(&(c as u32))),
                "字根串应含 PUA 字符"
            );
        }

        // 理论码长可计算（"字的"两字）。
        let len = dict.theoretical_code_length(WubiScheme::Wubi86, "字为");
        assert!(len > 0.0 && len <= 4.0, "理论码长应在合理范围: {}", len);
    }
}
