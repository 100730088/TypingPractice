//! 中英文标点排版核心，移植自 MIT 许可的 typeset-rs：
//! https://github.com/woct0rdho/typeset-rs （Copyright (c) woct0rdho）。
//! 在原实现基础上增加 ForceLang（强制中文/英文标点）与 convert_symbols（只改标点，
//! 保留空白、换行、字母和数字全半角），供发文窗口的“符号：转中文/转英文”使用。
use unicode_normalization::UnicodeNormalization;
use whichlang::{Lang as WhichLang, detect_language};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharType {
    ZhLetter,
    ZhLPunc,
    ZhRPunc,
    ZhMPunc,
    ZhQuote,
    EnLetter,
    EnLPunc,
    EnRPunc,
    EnMPunc,
    EnQuote,
    Digit,
    Space,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineLang {
    Zh,
    En,
}

/// 标点语言策略：自动按行检测，或强制中文/英文标点。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ForceLang {
    #[default]
    Auto,
    Zh,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Token {
    kind: TokenKind,
    char_type: CharType,
    had_space_before: bool,
    source_char: Option<char>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PreparedChar {
    ch: char,
    source_char: Option<char>,
}

impl Token {
    fn new(kind: TokenKind, had_space_before: bool, source_char: Option<char>) -> Self {
        Self {
            char_type: kind.spacing_type(),
            kind,
            had_space_before,
            source_char,
        }
    }

    fn set_char(&mut self, ch: char) {
        if let TokenKind::Char(c) = &mut self.kind {
            *c = ch;
            self.char_type = classify_char(ch);
        }
    }

    fn representative_char(self) -> char {
        self.kind.representative_char()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenKind {
    Char(char),
    ZhDoubleQuoteOpen,
    ZhDoubleQuoteClose,
    ZhSingleQuoteOpen,
    ZhSingleQuoteClose,
    EnDoubleQuoteOpen,
    EnDoubleQuoteClose,
    EnSingleQuoteOpen,
    EnSingleQuoteClose,
    ZhEllipsis,
    EnEllipsis,
}

impl TokenKind {
    fn spacing_type(self) -> CharType {
        match self {
            TokenKind::Char(c) => classify_char(c),
            TokenKind::ZhDoubleQuoteOpen
            | TokenKind::ZhDoubleQuoteClose
            | TokenKind::ZhSingleQuoteOpen
            | TokenKind::ZhSingleQuoteClose => CharType::ZhQuote,
            TokenKind::EnDoubleQuoteOpen
            | TokenKind::EnDoubleQuoteClose
            | TokenKind::EnSingleQuoteOpen
            | TokenKind::EnSingleQuoteClose => CharType::EnQuote,
            TokenKind::ZhEllipsis => CharType::ZhMPunc,
            TokenKind::EnEllipsis => CharType::EnRPunc,
        }
    }

    fn representative_char(self) -> char {
        match self {
            TokenKind::Char(c) => c,
            TokenKind::ZhDoubleQuoteOpen | TokenKind::ZhDoubleQuoteClose => '“',
            TokenKind::ZhSingleQuoteOpen | TokenKind::ZhSingleQuoteClose => '‘',
            TokenKind::EnDoubleQuoteOpen | TokenKind::EnDoubleQuoteClose => '"',
            TokenKind::EnSingleQuoteOpen | TokenKind::EnSingleQuoteClose => '\'',
            TokenKind::ZhEllipsis => '…',
            TokenKind::EnEllipsis => '.',
        }
    }

    fn is_en_open_quote(self) -> bool {
        matches!(self, TokenKind::EnDoubleQuoteOpen | TokenKind::EnSingleQuoteOpen)
    }

    fn is_en_close_quote(self) -> bool {
        matches!(self, TokenKind::EnDoubleQuoteClose | TokenKind::EnSingleQuoteClose)
    }

    fn as_bracket_char(self) -> Option<char> {
        match self {
            TokenKind::Char(c @ ('(' | ')' | '（' | '）')) => Some(c),
            _ => None,
        }
    }

    fn append_text(self, tex_quote: bool, out: &mut String) {
        match self {
            TokenKind::Char(c) => out.push(c),
            TokenKind::ZhDoubleQuoteOpen => out.push('“'),
            TokenKind::ZhDoubleQuoteClose => out.push('”'),
            TokenKind::ZhSingleQuoteOpen => out.push('‘'),
            TokenKind::ZhSingleQuoteClose => out.push('’'),
            TokenKind::EnDoubleQuoteOpen => {
                if tex_quote {
                    out.push_str("``");
                } else {
                    out.push('"');
                }
            }
            TokenKind::EnDoubleQuoteClose => {
                if tex_quote {
                    out.push_str("''");
                } else {
                    out.push('"');
                }
            }
            TokenKind::EnSingleQuoteOpen => out.push(if tex_quote { '`' } else { '\'' }),
            TokenKind::EnSingleQuoteClose => out.push('\''),
            TokenKind::ZhEllipsis => out.push_str("……"),
            TokenKind::EnEllipsis => out.push_str("..."),
        }
    }
}

pub fn classify_char(c: char) -> CharType {
    if c >= '\u{4e00}' && c <= '\u{9fa5}' {
        CharType::ZhLetter
    } else if "（【《￥".contains(c) {
        CharType::ZhLPunc
    } else if "，。？！：；）】》".contains(c) {
        CharType::ZhRPunc
    } else if "·～—…".contains(c) {
        CharType::ZhMPunc
    } else if "“‘「『”’」』".contains(c) {
        CharType::ZhQuote
    } else if (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') {
        CharType::EnLetter
    } else if "([{@#$".contains(c) {
        CharType::EnLPunc
    } else if ",.?!:;)]}%".contains(c) {
        CharType::EnRPunc
    } else if "+-*/\\=<>_^&|~".contains(c) {
        CharType::EnMPunc
    } else if "'\"`".contains(c) {
        CharType::EnQuote
    } else if c.is_ascii_digit() {
        CharType::Digit
    } else if c.is_whitespace() {
        CharType::Space
    } else {
        CharType::Other
    }
}

pub fn zh_char(c: char) -> bool {
    let ct = classify_char(c);
    matches!(ct, CharType::ZhLetter | CharType::ZhLPunc | CharType::ZhRPunc | CharType::ZhMPunc | CharType::ZhQuote)
}

pub fn zh_letter(c: char) -> bool {
    classify_char(c) == CharType::ZhLetter
}

pub fn en_char(c: char) -> bool {
    let ct = classify_char(c);
    matches!(ct, CharType::EnLetter | CharType::EnLPunc | CharType::EnRPunc | CharType::EnMPunc | CharType::EnQuote)
}

pub fn en_letter(c: char) -> bool {
    classify_char(c) == CharType::EnLetter
}

pub fn en_r_punc_digit(c: char) -> bool {
    "?!;)]}%".contains(c)
}

pub struct Typesetter {
    pub minor_space: String,
    pub tex_quote: bool,
    pub zh_period: String,
    pub zh_quote: String,
    pub guess_lang_window: usize,
    pub normalize_unicode: bool,
    pub comment_mark: String,
    pub force_lang: ForceLang,
}

impl Default for Typesetter {
    fn default() -> Self {
        Self {
            minor_space: "".to_string(),
            tex_quote: false,
            zh_period: "empty".to_string(),
            zh_quote: "curly".to_string(),
            guess_lang_window: 4,
            normalize_unicode: false,
            comment_mark: "".to_string(),
            force_lang: ForceLang::Auto,
        }
    }
}

impl Typesetter {
    pub fn format(&self, input: &str) -> String {
        let mut result = String::with_capacity(input.len());
        for line in input.lines() {
            let formatted_line = self.format_line(line);
            result.push_str(&formatted_line);
            result.push('\n');
        }
        result
    }

    pub fn format_line(&self, line: &str) -> String {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return String::new();
        }

        if !self.comment_mark.is_empty() && trimmed.starts_with(&self.comment_mark) {
            return line.to_string();
        }

        let collapsed = self.collapse_whitespace(trimmed);

        let normalized: String = if self.normalize_unicode {
            collapsed.nfkc().collect()
        } else {
            collapsed
        };

        let prepared = self.prepare_chars(&normalized);
        let lang = self.guess_lang(&prepared);

        self.normalize_line_once(&prepared, lang)
    }

    /// 只转换标点（中文标点↔英文标点、引号、省略号），保留原始空白、换行，
    /// 以及字母/数字的全半角形式，以便与其它发文选项正交组合。
    pub fn convert_symbols(&self, input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        for chunk in input.split_inclusive('\n') {
            let (line, lf) = match chunk.strip_suffix('\n') {
                Some(body) => (body, "\n"),
                None => (chunk, ""),
            };
            let (line, cr) = match line.strip_suffix('\r') {
                Some(body) => (body, "\r"),
                None => (line, ""),
            };
            let lang = self.guess_lang(&self.prepare_chars(line));
            out.push_str(&self.convert_symbols_line(line, lang));
            out.push_str(cr);
            out.push_str(lf);
        }
        out
    }

    fn convert_symbols_line(&self, line: &str, lang: LineLang) -> String {
        let forced = self.force_lang != ForceLang::Auto;
        let chars: Vec<char> = line.chars().collect();
        let mut units: Vec<(String, Token)> = Vec::new();
        let mut pending_space = String::new();
        let mut quote_state = false;
        let mut quote_state_2 = false;
        let mut prev_sig: Option<char> = None;
        let mut i = 0;

        while i < chars.len() {
            let c = chars[i];
            if c.is_whitespace() {
                pending_space.push(c);
                i += 1;
                continue;
            }
            let next = chars[i + 1..].iter().copied().find(|ch| !ch.is_whitespace());

            if Self::is_ellipsis_char(c) {
                let mut j = i;
                let mut count = 0;
                while j < chars.len() && Self::is_ellipsis_char(chars[j]) {
                    count += if chars[j] == '…' { 3 } else { 1 };
                    j += 1;
                }
                if count >= 3 {
                    let space = std::mem::take(&mut pending_space);
                    units.push((
                        space,
                        Token::new(
                            if lang == LineLang::Zh {
                                TokenKind::ZhEllipsis
                            } else {
                                TokenKind::EnEllipsis
                            },
                            true,
                            None,
                        ),
                    ));
                    prev_sig = Some(chars[j - 1]);
                    i = j;
                    continue;
                }
            }

            // 强制中文/英文时，把另一种语言的字母也视作本语言上下文，
            // 使 "Hello, world!" -> "Hello， world!"、"你好，世界。" -> "你好, 世界."。
            // 数字仍不视作上下文，以免破坏 3.14 这类小数点。
            let zh_prev = if forced && prev_sig.is_some_and(|p| matches!(classify_char(p), CharType::EnLetter)) {
                Some('中')
            } else {
                prev_sig
            };
            let zh_next = if forced && next.is_some_and(|p| matches!(classify_char(p), CharType::EnLetter)) {
                Some('文')
            } else {
                next
            };
            let en_prev = if forced && prev_sig.is_some_and(|p| matches!(classify_char(p), CharType::ZhLetter)) {
                Some('a')
            } else {
                prev_sig
            };
            let en_next = if forced && next.is_some_and(|p| matches!(classify_char(p), CharType::ZhLetter)) {
                Some('b')
            } else {
                next
            };

            let kind = match lang {
                LineLang::Zh => {
                    self.tokenize_zh_char(c, zh_prev, zh_next, &mut quote_state, &mut quote_state_2)
                }
                LineLang::En => {
                    if forced && matches!(c, '「' | '」' | '『' | '』') {
                        match c {
                            '「' => { quote_state = true; TokenKind::EnDoubleQuoteOpen }
                            '」' => { quote_state = false; TokenKind::EnDoubleQuoteClose }
                            '『' => { quote_state_2 = true; TokenKind::EnSingleQuoteOpen }
                            '』' => { quote_state_2 = false; TokenKind::EnSingleQuoteClose }
                            _ => unreachable!(),
                        }
                    } else {
                        self.tokenize_en_char(c, en_prev, en_next, &mut quote_state)
                    }
                }
            };
            units.push((
                std::mem::take(&mut pending_space),
                Token::new(kind, true, None),
            ));
            prev_sig = Some(c);
            i += 1;
        }

        let mut tokens: Vec<Token> = units.iter().map(|(_, t)| *t).collect();
        Self::normalize_bracket_tokens(&mut tokens, lang);
        Self::normalize_end_punctuation_tokens(&mut tokens, lang);
        if forced {
            Self::normalize_bracket_tokens_forced(&mut tokens, lang);
            Self::normalize_end_punctuation_forced(&mut tokens, lang);
        }
        for (unit, token) in units.iter_mut().zip(tokens.iter()) {
            unit.1 = *token;
        }

        let mut out = String::with_capacity(line.len());
        for (space, token) in &units {
            out.push_str(space);
            self.append_rendered_token(*token, &mut out);
        }
        out.push_str(&pending_space);
        out
    }

    fn collapse_whitespace(&self, s: &str) -> String {
        let mut parts = s.split_whitespace();
        let Some(first) = parts.next() else {
            return String::new();
        };

        let mut result = String::with_capacity(s.len());
        result.push_str(first);
        for part in parts {
            result.push(' ');
            result.push_str(part);
        }
        result
    }

    fn prepare_chars(&self, s: &str) -> Vec<PreparedChar> {
        let chars: Vec<char> = s.chars().collect();
        let mut prepared = Vec::with_capacity(chars.len() + chars.len() / 8);
        let mut i = 0;

        while i < chars.len() {
            if i + 1 < chars.len() && chars[i] == '‘' && chars[i + 1] == '‘' {
                prepared.push(PreparedChar { ch: '“', source_char: None });
                i += 2;
                continue;
            }
            if i + 1 < chars.len() && chars[i] == '’' && chars[i + 1] == '’' {
                prepared.push(PreparedChar { ch: '”', source_char: None });
                i += 2;
                continue;
            }

            match chars[i] {
                '０'..='９' => prepared.push(PreparedChar { ch: (chars[i] as u32 - 0xFF10 + 0x0030) as u8 as char, source_char: None }),
                'Ａ'..='Ｚ' => prepared.push(PreparedChar { ch: (chars[i] as u32 - 0xFF21 + 0x0041) as u8 as char, source_char: None }),
                'ａ'..='ｚ' => prepared.push(PreparedChar { ch: (chars[i] as u32 - 0xFF41 + 0x0061) as u8 as char, source_char: None }),
                '－' => prepared.push(PreparedChar { ch: '-', source_char: None }),
                '／' => prepared.push(PreparedChar { ch: '/', source_char: None }),
                '．' => {
                    prepared.push(PreparedChar { ch: '.', source_char: None });
                    prepared.push(PreparedChar { ch: ' ', source_char: None });
                }
                '％' => prepared.push(PreparedChar { ch: '%', source_char: None }),
                '＃' => prepared.push(PreparedChar { ch: '#', source_char: None }),
                '＠' => prepared.push(PreparedChar { ch: '@', source_char: None }),
                '＆' => prepared.push(PreparedChar { ch: '&', source_char: None }),
                '＜' => prepared.push(PreparedChar { ch: '<', source_char: None }),
                '＞' => prepared.push(PreparedChar { ch: '>', source_char: None }),
                '［' => prepared.push(PreparedChar { ch: '[', source_char: None }),
                '］' => prepared.push(PreparedChar { ch: ']', source_char: None }),
                '｛' => prepared.push(PreparedChar { ch: '{', source_char: None }),
                '｝' => prepared.push(PreparedChar { ch: '}', source_char: None }),
                '＼' => prepared.push(PreparedChar { ch: '\\', source_char: None }),
                '｜' => prepared.push(PreparedChar { ch: '|', source_char: None }),
                '＋' => prepared.push(PreparedChar { ch: '+', source_char: None }),
                '＝' => prepared.push(PreparedChar { ch: '=', source_char: None }),
                '＿' => prepared.push(PreparedChar { ch: '_', source_char: None }),
                '＾' => prepared.push(PreparedChar { ch: '^', source_char: None }),
                '｀' => prepared.push(PreparedChar { ch: '`', source_char: None }),
                c @ ('「' | '」' | '『' | '』') => prepared.push(PreparedChar { ch: c, source_char: Some(c) }),
                c => prepared.push(PreparedChar { ch: c, source_char: None }),
            }

            i += 1;
        }

        prepared
    }

    fn guess_lang(&self, prepared: &[PreparedChar]) -> LineLang {
        match self.force_lang {
            ForceLang::Zh => return LineLang::Zh,
            ForceLang::En => return LineLang::En,
            ForceLang::Auto => {}
        }
        let sample = self.language_sample(prepared);
        if sample.is_empty() {
            return LineLang::Zh;
        }

        match detect_language(&sample) {
            WhichLang::Cmn => LineLang::Zh,
            _ => LineLang::En,
        }
    }

    fn language_sample(&self, prepared: &[PreparedChar]) -> String {
        if self.guess_lang_window == 0 {
            return String::new();
        }

        let letters: Vec<char> = prepared
            .iter()
            .map(|unit| unit.ch)
            .filter(|c| matches!(classify_char(*c), CharType::ZhLetter | CharType::EnLetter))
            .collect();

        if letters.is_empty() {
            return String::new();
        }

        let window = self.guess_lang_window.min(letters.len());
        if letters.len() <= window * 2 {
            return letters.into_iter().collect();
        }

        let mut sample = String::with_capacity(window * 2);
        sample.extend(letters.iter().take(window));
        sample.extend(letters.iter().skip(letters.len() - window));
        sample
    }

    fn normalize_line_once(&self, prepared: &[PreparedChar], lang: LineLang) -> String {
        let tokens = self.tokenize_line(prepared, lang);
        self.render_tokens(&tokens)
    }

    fn tokenize_line(&self, prepared: &[PreparedChar], lang: LineLang) -> Vec<Token> {
        let mut tokens = Vec::with_capacity(prepared.len());
        let mut pending_space = false;
        let mut i = 0;
        let mut quote_state = false;
        let mut quote_state_2 = false;
        let mut prev_sig = None;
        let mut next_sig_idx = Self::next_significant_index(prepared, 0);

        while i < prepared.len() {
            let c = prepared[i].ch;
            if c.is_whitespace() {
                pending_space = true;
                i += 1;
                continue;
            }

            if Self::is_ellipsis_char(c) {
                let mut count = if c == '…' { 3 } else { 1 };
                let mut j = i + 1;
                while j < prepared.len() && Self::is_ellipsis_char(prepared[j].ch) {
                    count += if prepared[j].ch == '…' { 3 } else { 1 };
                    j += 1;
                }
                if count >= 3 {
                    tokens.push(Token::new(
                        if lang == LineLang::Zh {
                            TokenKind::ZhEllipsis
                        } else {
                            TokenKind::EnEllipsis
                        },
                        pending_space,
                        prepared[i].source_char,
                    ));
                    pending_space = false;
                    prev_sig = Some(prepared[j - 1].ch);
                    next_sig_idx = Self::next_significant_index(prepared, j);
                    i = j;
                    continue;
                }
            }

            if next_sig_idx == i {
                next_sig_idx = Self::next_significant_index(prepared, i + 1);
            }
            let next = if next_sig_idx < prepared.len() {
                Some(prepared[next_sig_idx].ch)
            } else {
                None
            };
            let kind = match lang {
                LineLang::Zh => self.tokenize_zh_char(c, prev_sig, next, &mut quote_state, &mut quote_state_2),
                LineLang::En => self.tokenize_en_char(c, prev_sig, next, &mut quote_state),
            };

            tokens.push(Token::new(kind, pending_space, prepared[i].source_char));
            pending_space = false;
            prev_sig = Some(c);
            i += 1;
        }

        Self::normalize_bracket_tokens(&mut tokens, lang);
        Self::normalize_end_punctuation_tokens(&mut tokens, lang);
        tokens
    }

    fn next_significant_index(prepared: &[PreparedChar], mut start: usize) -> usize {
        while start < prepared.len() && prepared[start].ch.is_whitespace() {
            start += 1;
        }
        start
    }

    fn tokenize_zh_char(
        &self,
        c: char,
        prev: Option<char>,
        next: Option<char>,
        quote_state: &mut bool,
        quote_state_2: &mut bool,
    ) -> TokenKind {
        if "\"“”".contains(c) {
            let kind = if *quote_state {
                TokenKind::ZhDoubleQuoteClose
            } else {
                TokenKind::ZhDoubleQuoteOpen
            };
            *quote_state = !*quote_state;
            return kind;
        }
        if "‘’".contains(c) {
            let kind = if *quote_state_2 {
                TokenKind::ZhSingleQuoteClose
            } else {
                TokenKind::ZhSingleQuoteOpen
            };
            *quote_state_2 = !*quote_state_2;
            return kind;
        }
        if c == '「' {
            return TokenKind::ZhDoubleQuoteOpen;
        }
        if c == '」' {
            return TokenKind::ZhDoubleQuoteClose;
        }
        if c == '『' {
            return TokenKind::ZhSingleQuoteOpen;
        }
        if c == '』' {
            return TokenKind::ZhSingleQuoteClose;
        }

        let mapped = if let Some(mapped) = Self::map_en_end_to_zh(c) {
            if prev.is_some_and(Self::is_zh_context_char) {
                mapped
            } else {
                c
            }
        } else if c == '(' && prev.is_some_and(Self::is_zh_context_char) {
            '（'
        } else if c == ')' && next.is_some_and(Self::is_zh_context_char) {
            '）'
        } else {
            c
        };

        TokenKind::Char(mapped)
    }

    fn tokenize_en_char(
        &self,
        c: char,
        prev: Option<char>,
        next: Option<char>,
        quote_state: &mut bool,
    ) -> TokenKind {
        if "\"“”".contains(c) {
            let kind = if *quote_state {
                TokenKind::EnDoubleQuoteClose
            } else {
                TokenKind::EnDoubleQuoteOpen
            };
            *quote_state = !*quote_state;
            return kind;
        }
        if c == '‘' {
            return TokenKind::EnSingleQuoteOpen;
        }
        if c == '’' {
            return TokenKind::EnSingleQuoteClose;
        }

        let mapped = if let Some(mapped) = Self::map_zh_end_to_en(c) {
            if prev.is_some_and(Self::is_en_context_char) {
                mapped
            } else {
                c
            }
        } else if c == '（' && prev.is_some_and(Self::is_en_context_char) {
            '('
        } else if c == '）' && next.is_some_and(Self::is_en_context_char) {
            ')'
        } else {
            c
        };

        TokenKind::Char(mapped)
    }

    fn is_zh_context_char(c: char) -> bool {
        zh_char(c) || c == '"'
    }

    fn is_en_context_char(c: char) -> bool {
        en_char(c) || "“”‘’".contains(c)
    }

    fn is_ellipsis_char(c: char) -> bool {
        matches!(c, '.' | '。' | '·' | '…')
    }

    fn normalize_bracket_tokens(tokens: &mut [Token], lang: LineLang) {
        let mut stack = Vec::new();

        for i in 0..tokens.len() {
            match tokens[i].kind.as_bracket_char() {
                Some('(') | Some('（') => stack.push(i),
                Some(')') | Some('）') => {
                    if let Some(open) = stack.pop() {
                        let open_char = tokens[open].kind.as_bracket_char().unwrap();
                        let close_char = tokens[i].kind.as_bracket_char().unwrap();
                        let parent_char = stack
                            .last()
                            .and_then(|&parent| tokens[parent].kind.as_bracket_char());
                        match lang {
                            LineLang::Zh
                                if open_char == '（'
                                    || close_char == '）'
                                    || parent_char == Some('（') =>
                            {
                                tokens[open].set_char('（');
                                tokens[i].set_char('）');
                            }
                            LineLang::En
                                if open_char == '('
                                    || close_char == ')'
                                    || parent_char == Some('(') =>
                            {
                                tokens[open].set_char('(');
                                tokens[i].set_char(')');
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn normalize_end_punctuation_tokens(tokens: &mut [Token], lang: LineLang) {
        for i in 0..tokens.len() {
            let prev_token = if i > 0 { Some(tokens[i - 1]) } else { None };
            let TokenKind::Char(current) = tokens[i].kind else {
                continue;
            };

            match lang {
                LineLang::Zh => {
                    if let Some(mapped) = Self::map_en_end_to_zh(current) {
                        if prev_token.is_some_and(Self::is_zh_context_token) {
                            tokens[i].set_char(mapped);
                        }
                    }
                }
                LineLang::En => {
                    if let Some(mapped) = Self::map_zh_end_to_en(current) {
                        if prev_token.is_some_and(Self::is_en_context_token) {
                            tokens[i].set_char(mapped);
                        }
                    }
                }
            }
        }
    }

    /// 强制标点语言时，把已成对的括号全部统一到目标语言。
    fn normalize_bracket_tokens_forced(tokens: &mut [Token], lang: LineLang) {
        let mut stack = Vec::new();
        for i in 0..tokens.len() {
            match tokens[i].kind.as_bracket_char() {
                Some('(') | Some('（') => stack.push(i),
                Some(')') | Some('）') => {
                    if let Some(open) = stack.pop() {
                        match lang {
                            LineLang::Zh => {
                                tokens[open].set_char('（');
                                tokens[i].set_char('）');
                            }
                            LineLang::En => {
                                tokens[open].set_char('(');
                                tokens[i].set_char(')');
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// 强制标点语言时，句末标点跟在字母后即转换；英文模式还允许数字后接中文标点
    /// （中文标点不会是小数点），以免 URL 或全角数字后的中国逗号漏转。
    fn normalize_end_punctuation_forced(tokens: &mut [Token], lang: LineLang) {
        for i in 1..tokens.len() {
            let (TokenKind::Char(current), TokenKind::Char(prev)) =
                (tokens[i].kind, tokens[i - 1].kind)
            else {
                continue;
            };
            let prev_type = classify_char(prev);
            let is_letter = matches!(prev_type, CharType::ZhLetter | CharType::EnLetter);
            let is_digit = prev.is_ascii_digit() || ('０'..='９').contains(&prev);
            match lang {
                LineLang::Zh if is_letter => {
                    if let Some(mapped) = Self::map_en_end_to_zh(current) {
                        tokens[i].set_char(mapped);
                    }
                }
                LineLang::En if is_letter || is_digit => {
                    if let Some(mapped) = Self::map_zh_end_to_en(current) {
                        tokens[i].set_char(mapped);
                    }
                }
                _ => {}
            }
        }
    }

    fn is_zh_context_token(token: Token) -> bool {
        matches!(
            token.char_type,
            CharType::ZhLetter | CharType::ZhLPunc | CharType::ZhRPunc | CharType::ZhMPunc | CharType::ZhQuote
        )
    }

    fn is_en_context_token(token: Token) -> bool {
        matches!(
            token.char_type,
            CharType::EnLetter | CharType::EnLPunc | CharType::EnRPunc | CharType::EnMPunc | CharType::EnQuote
        )
    }

    fn render_tokens(&self, tokens: &[Token]) -> String {
        let mut result = String::with_capacity(tokens.len() * 2);

        for (i, token) in tokens.iter().enumerate() {
            if i > 0 {
                let prev = tokens[i - 1];
                if self.should_emit_separator(prev, *token) {
                    result.push(' ');
                } else if self.should_emit_minor_space(prev.char_type, token.char_type) {
                    result.push_str(&self.minor_space);
                }
            }
            self.append_rendered_token(*token, &mut result);
        }

        result
    }

    fn append_rendered_token(&self, token: Token, out: &mut String) {
        match token.kind {
            TokenKind::Char(c) => self.append_styled_char(c, out),
            TokenKind::ZhDoubleQuoteOpen
            | TokenKind::ZhDoubleQuoteClose
            | TokenKind::ZhSingleQuoteOpen
            | TokenKind::ZhSingleQuoteClose => self.append_zh_quote(token, out),
            _ => token.kind.append_text(self.tex_quote, out),
        }
    }

    fn append_styled_char(&self, c: char, out: &mut String) {
        match c {
            '。' => match self.zh_period.as_str() {
                "dot" => out.push('．'),
                "en_dot" => out.push_str(". "),
                _ => out.push('。'),
            },
            '．' => match self.zh_period.as_str() {
                "empty" => out.push('。'),
                "en_dot" => out.push_str(". "),
                _ => out.push('．'),
            },
            '「' | '」' | '『' | '』' => {
                let kind = match c {
                    '「' => TokenKind::ZhDoubleQuoteOpen,
                    '」' => TokenKind::ZhDoubleQuoteClose,
                    '『' => TokenKind::ZhSingleQuoteOpen,
                    '』' => TokenKind::ZhSingleQuoteClose,
                    _ => unreachable!(),
                };
                self.append_zh_quote(
                    Token {
                        kind,
                        char_type: kind.spacing_type(),
                        had_space_before: false,
                        source_char: Some(c),
                    },
                    out,
                );
            }
            _ => out.push(c),
        }
    }

    fn append_zh_quote(&self, token: Token, out: &mut String) {
        match self.zh_quote.as_str() {
            "rect" => match token.kind {
                TokenKind::ZhDoubleQuoteOpen => out.push('「'),
                TokenKind::ZhDoubleQuoteClose => out.push('」'),
                TokenKind::ZhSingleQuoteOpen => out.push('『'),
                TokenKind::ZhSingleQuoteClose => out.push('』'),
                _ => unreachable!(),
            },
            "straight" => match token.kind {
                TokenKind::ZhDoubleQuoteOpen => out.push_str(" \""),
                TokenKind::ZhDoubleQuoteClose => out.push_str("\" "),
                TokenKind::ZhSingleQuoteOpen => out.push_str(" '"),
                TokenKind::ZhSingleQuoteClose => out.push_str("' "),
                _ => unreachable!(),
            },
            "tex" => match token.kind {
                TokenKind::ZhDoubleQuoteOpen => out.push_str(" ``"),
                TokenKind::ZhDoubleQuoteClose => out.push_str("'' "),
                TokenKind::ZhSingleQuoteOpen => out.push_str(" `"),
                TokenKind::ZhSingleQuoteClose => out.push_str("' "),
                _ => unreachable!(),
            },
            "free" => {
                if let Some(source @ ('「' | '」' | '『' | '』')) = token.source_char {
                    out.push(source);
                } else {
                    match token.kind {
                        TokenKind::ZhDoubleQuoteOpen => out.push('“'),
                        TokenKind::ZhDoubleQuoteClose => out.push('”'),
                        TokenKind::ZhSingleQuoteOpen => out.push('‘'),
                        TokenKind::ZhSingleQuoteClose => out.push('’'),
                        _ => unreachable!(),
                    }
                }
            }
            _ => match token.kind {
                TokenKind::ZhDoubleQuoteOpen => out.push('“'),
                TokenKind::ZhDoubleQuoteClose => out.push('”'),
                TokenKind::ZhSingleQuoteOpen => out.push('‘'),
                TokenKind::ZhSingleQuoteClose => out.push('’'),
                _ => unreachable!(),
            },
        }
    }

    fn should_emit_separator(&self, prev: Token, curr: Token) -> bool {
        if prev.char_type == CharType::ZhQuote
            || curr.char_type == CharType::ZhQuote
            || prev.kind.is_en_open_quote()
            || curr.kind.is_en_close_quote()
        {
            return false;
        }
        if curr.kind.is_en_open_quote() {
            return true;
        }
        if matches!(prev.kind, TokenKind::EnDoubleQuoteClose) && !self.tex_quote {
            return true;
        }

        if curr.had_space_before {
            !Self::should_remove_space_types(prev.char_type, curr.char_type)
        } else {
            Self::should_add_space_types(prev.char_type, curr.char_type, prev.representative_char())
        }
    }

    fn should_emit_minor_space(&self, prev: CharType, curr: CharType) -> bool {
        if self.minor_space.is_empty() {
            return false;
        }

        matches!(
            (prev, curr),
            (CharType::ZhLetter, CharType::EnLetter)
                | (CharType::EnLetter, CharType::ZhLetter)
                | (CharType::ZhLetter, CharType::Digit)
                | (CharType::Digit, CharType::ZhLetter)
        )
    }

    fn should_remove_space_types(lc: CharType, rc: CharType) -> bool {
        use CharType::*;

        matches!((lc, rc),
            (ZhLetter | ZhLPunc | ZhRPunc | ZhMPunc | ZhQuote, ZhLetter | ZhLPunc | ZhRPunc | ZhMPunc | ZhQuote) |
            (ZhLetter | ZhLPunc | ZhRPunc | ZhMPunc | ZhQuote, Digit) |
            (Digit, ZhLetter | ZhLPunc | ZhRPunc | ZhMPunc | ZhQuote) |
            (ZhLetter, EnLetter) |
            (EnLetter, ZhLetter) |
            (ZhLetter, EnRPunc) |
            (EnLPunc, ZhLetter) |
            (ZhLPunc | ZhRPunc | ZhMPunc, EnLetter | EnLPunc | EnRPunc | EnMPunc | EnQuote) |
            (EnLetter | EnLPunc | EnRPunc | EnMPunc | EnQuote, ZhLPunc | ZhRPunc | ZhMPunc) |
            (EnLetter, EnRPunc) |
            (EnLPunc, EnLetter) |
            (EnLPunc, EnLPunc) |
            (EnLPunc, EnRPunc) |
            (EnLPunc, EnMPunc) |
            (EnRPunc, EnRPunc) |
            (EnMPunc, EnRPunc) |
            (EnMPunc, EnMPunc) |
            (Digit, EnRPunc) |
            (EnLPunc, Digit)
        )
    }

    fn should_add_space_types(lc: CharType, rc: CharType, l: char) -> bool {
        use CharType::*;

        matches!((lc, rc),
            (ZhLetter, EnLPunc) |
            (ZhLetter, EnMPunc) |
            (EnRPunc, ZhLetter) |
            (EnMPunc, ZhLetter) |
            (EnLetter, EnLPunc) |
            (EnLetter, EnMPunc) |
            (EnRPunc, EnLetter) |
            (EnMPunc, EnLetter) |
            (EnRPunc, EnLPunc) |
            (EnRPunc, EnMPunc) |
            (EnMPunc, EnLPunc) |
            (Digit, EnLPunc) |
            (Digit, EnMPunc) |
            (EnMPunc, Digit)
        ) || (lc == EnRPunc && rc == Digit && en_r_punc_digit(l))
    }

    fn map_en_end_to_zh(c: char) -> Option<char> {
        match c {
            ',' => Some('，'),
            '.' => Some('。'),
            '?' => Some('？'),
            '!' => Some('！'),
            ':' => Some('：'),
            ';' => Some('；'),
            _ => None,
        }
    }

    fn map_zh_end_to_en(c: char) -> Option<char> {
        match c {
            '，' => Some(','),
            '。' => Some('.'),
            '？' => Some('?'),
            '！' => Some('!'),
            '：' => Some(':'),
            '；' => Some(';'),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn converter(force: ForceLang) -> Typesetter {
        Typesetter {
            force_lang: force,
            zh_period: "free".into(),
            zh_quote: "free".into(),
            ..Default::default()
        }
    }

    #[test]
    fn convert_symbols_preserves_whitespace_and_widths() {
        let ts = converter(ForceLang::Zh);
        assert_eq!(
            ts.convert_symbols("你好, 世界! 用 Rust(test) 写ＡＢ１２...\r\n"),
            "你好， 世界！ 用 Rust（test） 写ＡＢ１２……\r\n"
        );
        let ts = converter(ForceLang::En);
        assert_eq!(
            ts.convert_symbols("你好，世界。测试(内容)……\n"),
            "你好,世界.测试(内容)...\n"
        );
    }

    #[test]
    fn force_lang_overrides_detection() {
        assert_eq!(converter(ForceLang::Zh).convert_symbols("Hello, world!"), "Hello， world！");
        assert_eq!(converter(ForceLang::En).convert_symbols("你好，世界。"), "你好,世界.");
    }

    #[test]
    fn decimals_stay_intact() {
        assert_eq!(converter(ForceLang::Zh).convert_symbols("版本 3.14，好!"), "版本 3.14，好！");
        assert_eq!(converter(ForceLang::En).convert_symbols("版本 3.14，好！"), "版本 3.14,好!");
    }
}
