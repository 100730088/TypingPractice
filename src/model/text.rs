//! 文本源：扫描 文章/ 目录、按字数分段、乱序。

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::dict::loader::base_dir;

/// 一篇文章。正文按需读取：启动时只登记文件名，选中时才读正文，
/// 避免把整个文集一次性读进内存。
#[derive(Debug, Clone)]
pub struct TextSource {
    /// 文章标题（文件主名，不带扩展名）。
    pub name: String,
    /// 文件名（带扩展名，用于成绩记录）。
    pub file_name: String,
    /// 文章文件路径（内置兜底文本为空，正文直接随结构体提供）。
    pub path: PathBuf,
    /// 已读取的正文（None 表示还没读过）。
    content: Option<String>,
}

impl TextSource {
    /// 已读取的正文（未读取时为 None，供按文本判断字体的逻辑使用）。
    pub fn loaded_content(&self) -> Option<&str> {
        self.content.as_deref()
    }

    /// 取出正文（不保留副本，选中后由编辑区独占；再次选中时按需重读）。
    pub fn take_content(&mut self) -> Option<String> {
        self.ensure_loaded();
        self.content.take()
    }

    /// 按需读取正文（首次选中该文章时调用）；读取失败保持未加载。
    pub fn ensure_loaded(&mut self) {
        if self.content.is_some() || self.path.as_os_str().is_empty() {
            return;
        }
        if let Some(text) = read_text_file(&self.path) {
            self.content = Some(text.trim().to_owned());
        }
    }
}

/// 内置兜底文本（文章目录为空时保证可用）。
fn builtin_text() -> TextSource {
    TextSource {
        name: "示例短文".to_owned(),
        file_name: "示例短文".to_owned(),
        path: PathBuf::new(),
        content: Some(
            "在工作或学习中遇到不开心的时候，不妨静下来好好想想，自己到底是对是错。\n\
            生活中不是你对别人好，别人就该对你好，你要明白这个道理。\n\
            有时间的话，不妨到处走走，在雄伟的高山之间，放声大喊，一吐心中的阴郁。"
                .to_owned(),
        ),
    }
}

/// 文章目录：发布版在 exe 同目录的 文章/（即 Releases/文章/），
/// 开发期 exe 在 target 下，回退到 crate 根目录的 Releases/文章/。
pub fn texts_dir() -> PathBuf {
    let base = base_dir();
    let candidates = [base.join("文章"), base.join("Releases").join("文章")];
    for dir in candidates {
        if dir.is_dir() {
            return dir;
        }
    }
    base.join("文章")
}

/// 扫描 文章/*.txt，按文件名排序；只登记文件名/路径，正文选中时再读。
/// 读不到/为空时用内置文本兜底。
pub fn load_texts() -> Vec<TextSource> {
    let dir = texts_dir();
    let mut list = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("txt"))
            .collect();
        files.sort();
        for path in files {
            // 零字节文件不可能有正文，直接跳过（其余为空白的文件选中时自然为空）。
            if fs::metadata(&path).map_or(true, |m| m.len() == 0) {
                continue;
            }
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("未命名")
                .to_owned();
            let file_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("未命名.txt")
                .to_owned();
            list.push(TextSource {
                name,
                file_name,
                path,
                content: None,
            });
        }
    }
    if list.is_empty() {
        list.push(builtin_text());
    }
    list
}

/// 读取文本文件：UTF-8（含 BOM）优先，否则按 GBK 解码（原版文集多为 GBK）。
pub(crate) fn read_text_file(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return std::str::from_utf8(rest).ok().map(str::to_owned);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        if rest.len() % 2 == 0 {
            let units: Vec<u16> = rest
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            return Some(String::from_utf16_lossy(&units));
        }
    }
    if let Ok(s) = std::str::from_utf8(&bytes) {
        return Some(s.to_owned());
    }
    decode_gbk(&bytes)
}

#[cfg(windows)]
fn decode_gbk(bytes: &[u8]) -> Option<String> {
    use windows_sys::Win32::Globalization::MultiByteToWideChar;
    if bytes.is_empty() {
        return Some(String::new());
    }
    let len = i32::try_from(bytes.len()).ok()?;
    let needed =
        unsafe { MultiByteToWideChar(936, 0, bytes.as_ptr(), len, std::ptr::null_mut(), 0) };
    if needed <= 0 {
        return None;
    }
    let mut wide = vec![0u16; needed as usize];
    let written =
        unsafe { MultiByteToWideChar(936, 0, bytes.as_ptr(), len, wide.as_mut_ptr(), needed) };
    if written <= 0 {
        return None;
    }
    wide.truncate(written as usize);
    Some(String::from_utf16_lossy(&wide))
}

#[cfg(not(windows))]
fn decode_gbk(_bytes: &[u8]) -> Option<String> {
    None
}

/// 读取系统剪切板中的 Unicode 文本；无文本或读取失败返回 None。
#[cfg(windows)]
pub fn read_clipboard_text() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
            return None;
        }
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let handle = GetClipboardData(CF_UNICODETEXT);
        if handle.is_null() {
            CloseClipboard();
            return None;
        }
        let ptr = GlobalLock(handle) as *const u16;
        let text = if ptr.is_null() {
            None
        } else {
            // 以全局内存块大小为界扫描，避免非 NUL 结尾的数据越界读取。
            let max_len = GlobalSize(handle) / std::mem::size_of::<u16>();
            let mut len = 0usize;
            while len < max_len && *ptr.add(len) != 0 {
                len += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
            GlobalUnlock(handle);
            Some(s)
        };
        CloseClipboard();
        text
    }
}

#[cfg(not(windows))]
pub fn read_clipboard_text() -> Option<String> {
    None
}

/// 清洗文本：保留换行（输入区需要回车换行），去掉 CR 并把 Tab 换成空格。
pub fn normalize(content: &str) -> String {
    content
        .chars()
        .filter_map(|c| match c {
            '\r' => None,
            '\t' => Some(' '),
            _ => Some(c),
        })
        .collect()
}

/// 按每段字数切分。返回的字符串每个都是"一段"。
/// 若换行符正好落在切分点之后，会把它归到上一段末尾，
/// 避免下一段以一个看不见的空格开头（打错的字会显示在空白格里）。
pub fn split_segments(content: &str, chars_per_segment: usize) -> Vec<String> {
    let chars: Vec<char> = normalize(content).chars().collect();
    let n = chars_per_segment.clamp(1, chars.len().max(1));
    let mut chunks: Vec<Vec<char>> = chars.chunks(n).map(|c| c.to_vec()).collect();
    for i in 1..chunks.len() {
        while chunks[i].first() == Some(&'\n') {
            let nl = chunks[i].remove(0);
            chunks[i - 1].push(nl);
        }
    }
    chunks
        .into_iter()
        .map(|c| c.into_iter().collect())
        .collect()
}

/// 用时间种子做 Fisher-Yates 洗牌（乱序发文 / F5 乱序重打）。
pub fn shuffle<T>(items: &mut [T]) {
    let mut seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    if seed == 0 {
        seed = 0x9E37_79B9_7F4A_7C15;
    }
    for i in (1..items.len()).rev() {
        // xorshift64*
        seed ^= seed >> 12;
        seed ^= seed << 25;
        seed ^= seed >> 27;
        let j = (seed.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % (i + 1);
        items.swap(i, j);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_by_chars() {
        let segs = split_segments("abcdefg", 3);
        assert_eq!(segs, vec!["abc", "def", "g"]);
    }

    #[test]
    fn split_moves_leading_newline_to_previous_segment() {
        let segs = split_segments("ab\ncd", 2);
        assert_eq!(segs, vec!["ab\n", "c", "d"]);
    }

    #[test]
    fn normalize_keeps_newlines() {
        assert_eq!(normalize("a\nb\r\nc\td"), "a\nb\nc d");
    }

    #[test]
    fn shuffle_keeps_elements() {
        let mut v: Vec<i32> = (0..20).collect();
        shuffle(&mut v);
        v.sort();
        assert_eq!(v, (0..20).collect::<Vec<_>>());
    }

    #[test]
    fn loads_articles_from_article_dir() {
        let texts = load_texts();
        let names: Vec<&str> = texts.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"二级简码"), "应遍历到 文章 目录: {names:?}");
        let mut first = texts.into_iter().find(|t| t.name == "二级简码").unwrap();
        // 启动扫描只登记文件名，正文要等选中时才读。
        assert!(first.loaded_content().is_none(), "扫描阶段不应读取正文");
        first.ensure_loaded();
        let content = first.loaded_content().unwrap_or_default();
        assert!(
            content.starts_with("开屯"),
            "GBK 文本应正确解码: {}",
            &content[..content.chars().take(4).map(char::len_utf8).sum::<usize>()]
        );
    }
}
