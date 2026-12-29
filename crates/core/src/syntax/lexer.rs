//! Source text to tokens. The lexer never fails: what is no token becomes an
//! `Error` token with its message, and the parser reports the first one it
//! reaches.

use crate::span::Span;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tok {
    /// A name that starts with a lower-case letter and is no keyword.
    Ident,
    /// A name that starts with a capital.
    TypeIdent,
    /// `_` alone.
    Discard,
    Kw(Kw),
    Int,
    Float,
    Str,
    HexStr,
    Codepoint,
    /// Punctuation, as written.
    P(P),
    /// What is no token; `Token::error` says why.
    Error,
    Eof,
}

macro_rules! keywords {
    ($($name:ident $text:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Kw { $($name),* }
        impl Kw {
            pub fn of(text: &str) -> Option<Kw> {
                match text { $($text => Some(Kw::$name),)* _ => None }
            }
            pub fn text(self) -> &'static str {
                match self { $(Kw::$name => $text),* }
            }
        }
    };
}

keywords! {
    If "if", Elif "elif", Else "else", While "while", For "for", In "in", Loop "loop",
    Do "do", Match "match", Break "break", Continue "continue", Return "return",
    When "when", Defer "defer", Func "func", Let "let", Set "set", Global "global",
    Data "data", Def "def", Type "type", Enum "enum", Import "import", Export "export",
    Memory "memory", Inline "inline", Mut "mut", Extern "extern", As "as", To "to",
    Asbits "asbits", Within "within", True "true", False "false", None "none",
    Sizeof "sizeof", Comptime "comptime",
}

macro_rules! punctuation {
    ($($name:ident $text:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum P { $($name),* }
        impl P {
            pub fn text(self) -> &'static str {
                match self { $(P::$name => $text),* }
            }
        }
        /// Longest first, so the first that matches is the token.
        const PUNCTUATION: &[(&str, P)] = &[$(($text, P::$name)),*];
    };
}

punctuation! {
    RotlEq "<<<=", RotrEq ">>>=",
    Rotl "<<<", Rotr ">>>", ShlEq "<<=", ShrEq ">>=",
    Shl "<<", Shr ">>", Le "<=", Ge ">=", EqEq "==", Ne "!=", Arrow "->", FatArrow "=>",
    DotDot "..", Coalesce "??", OrOr "||", AndAnd "&&",
    PlusEq "+=", MinusEq "-=", StarEq "*=", SlashEq "/=", PercentEq "%=",
    AmpEq "&=", PipeEq "|=", CaretEq "^=",
    LParen "(", RParen ")", LBracket "[", RBracket "]", LBrace "{", RBrace "}",
    Comma ",", Colon ":", Semi ";", Dot ".", Eq "=", Lt "<", Gt ">",
    Plus "+", Minus "-", Star "*", Slash "/", Percent "%",
    Amp "&", Pipe "|", Caret "^", Tilde "~", Bang "!", Question "?", Hash "#", At "@",
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: Tok,
    pub span: Span,
    /// A line break, or a comment that holds one, stands before the token.
    pub newline_before: bool,
    /// Nothing stands between the token before and this one.
    pub joined: bool,
    /// For an `Error` token.
    pub error: Option<String>,
}

pub fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The tokens of a source text, ending with `Eof`.
pub fn lex(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let mut tokens: Vec<Token> = Vec::new();
    let mut i = 0usize;
    // A byte order mark and a shebang line are no part of the program.
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        i = 3;
    }
    if bytes[i..].starts_with(b"#!") {
        while i < bytes.len() && bytes[i] != b'\n' {
            i += 1;
        }
    }
    let mut newline = false;
    let mut trivia_start = i;
    loop {
        // Whitespace and comments
        let mut pending: Option<(usize, usize, String)> = None;
        while i < bytes.len() {
            match bytes[i] {
                b'\n' | b'\r' => {
                    newline = true;
                    i += 1;
                }
                b' ' | b'\t' => i += 1,
                b'/' if bytes.get(i + 1) == Some(&b'/') => {
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                }
                b'/' if bytes.get(i + 1) == Some(&b'*') => {
                    let start = i;
                    i += 2;
                    let mut closed = false;
                    while i < bytes.len() {
                        if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                            i += 2;
                            closed = true;
                            break;
                        }
                        if bytes[i] == b'\n' || bytes[i] == b'\r' {
                            newline = true;
                        }
                        i += 1;
                    }
                    if !closed {
                        pending = Some((start, i, "a /* comment that never ends: close it with */".into()));
                        break;
                    }
                }
                _ => break,
            }
        }
        let joined = i == trivia_start && !tokens.is_empty();
        let after_dot = tokens.last().is_some_and(|t| t.kind == Tok::P(P::Dot));
        let mut push = |kind: Tok, start: usize, end: usize, error: Option<String>, newline: &mut bool| {
            tokens.push(Token { kind, span: Span::new(start as u32, end as u32), newline_before: *newline, joined, error });
            *newline = false;
        };
        if let Some((start, end, message)) = pending {
            push(Tok::Error, start, end, Some(message), &mut newline);
            trivia_start = i;
            continue;
        }
        if i >= bytes.len() {
            push(Tok::Eof, bytes.len(), bytes.len(), None, &mut newline);
            return tokens;
        }
        let start = i;
        let c = bytes[i];
        if (c == b'x' || c == b'b') && bytes.get(i + 1) == Some(&b'"') {
            // A hex string, or a near miss of one
            let (end, error) = scan_string(bytes, i + 1);
            i = end;
            let error = error.or_else(|| hex_string_error(&source[start..end]));
            match error {
                Some(e) => push(Tok::Error, start, i, Some(e), &mut newline),
                None => push(Tok::HexStr, start, i, None, &mut newline),
            }
        } else if c.is_ascii_alphabetic() {
            while i < bytes.len() && is_ident_char(bytes[i]) {
                i += 1;
            }
            let text = &source[start..i];
            let kind = if c.is_ascii_uppercase() {
                Tok::TypeIdent
            } else if let Some(kw) = Kw::of(text) {
                Tok::Kw(kw)
            } else {
                Tok::Ident
            };
            push(kind, start, i, None, &mut newline);
        } else if c == b'_' {
            while i < bytes.len() && is_ident_char(bytes[i]) {
                i += 1;
            }
            if i - start == 1 {
                push(Tok::Discard, start, i, None, &mut newline);
            } else {
                let message = format!("a name starts with a letter: {}", &source[start..i]);
                push(Tok::Error, start, i, Some(message), &mut newline);
            }
        } else if c.is_ascii_digit() {
            let (end, kind, error) = scan_number(bytes, i, after_dot);
            i = end;
            match error {
                Some(e) => push(Tok::Error, start, i, Some(e), &mut newline),
                None => push(kind, start, i, None, &mut newline),
            }
        } else if c == b'"' {
            let (end, error) = scan_string(bytes, i);
            i = end;
            match error {
                Some(e) => push(Tok::Error, start, i, Some(e), &mut newline),
                None => push(Tok::Str, start, i, None, &mut newline),
            }
        } else if c == b'\'' {
            let (end, error) = scan_codepoint(source, i);
            i = end;
            match error {
                Some(e) => push(Tok::Error, start, i, Some(e), &mut newline),
                None => push(Tok::Codepoint, start, i, None, &mut newline),
            }
        } else if after_dot && c == b'*' {
            // `p.*= v` is `p.* = v`: the star after a dot is a token of its own
            i += 1;
            push(Tok::P(P::Star), start, i, None, &mut newline);
        } else if let Some(&(text, p)) = PUNCTUATION.iter().find(|(text, _)| bytes[i..].starts_with(text.as_bytes())) {
            i += text.len();
            push(Tok::P(p), start, i, None, &mut newline);
        } else {
            // One character that starts no token
            let ch = source[i..].chars().next().unwrap_or('\u{FFFD}');
            i += ch.len_utf8().max(1);
            while i < bytes.len() && !source.is_char_boundary(i) {
                i += 1;
            }
            let message = if ch.is_ascii() {
                format!("{ch:?} starts nothing here")
            } else {
                format!("{ch:?} starts nothing here: names are ASCII letters, digits and _")
            };
            push(Tok::Error, start, i, Some(message), &mut newline);
        }
        trivia_start = i;
    }
}

/// A number from `start`: where it ends, what it is, and what is wrong with
/// it. After a `.` only digits are read, so `pair.0.1` is two indices.
fn scan_number(bytes: &[u8], start: usize, after_dot: bool) -> (usize, Tok, Option<String>) {
    let mut i = start;
    let digits = |i: &mut usize, ok: fn(u8) -> bool| {
        let from = *i;
        while *i < bytes.len() && ok(bytes[*i]) {
            *i += 1;
        }
        *i > from
    };
    let dec = |b: u8| b.is_ascii_digit();
    if after_dot {
        digits(&mut i, dec);
        return (i, Tok::Int, None);
    }
    let mut kind = Tok::Int;
    let mut what = "a number";
    let radix = if bytes[i] == b'0' { bytes.get(i + 1).copied() } else { None };
    let ok = match radix {
        Some(b'x') => {
            i += 2;
            what = "a hex number (0x and the digits 0-9, a-f)";
            digits(&mut i, |b| b.is_ascii_hexdigit())
        }
        Some(b'b') => {
            i += 2;
            what = "a binary number (0b and the digits 0 and 1)";
            digits(&mut i, |b| b == b'0' || b == b'1')
        }
        _ => {
            digits(&mut i, dec);
            // A point makes a float only with a digit after it: 0..10 is a range.
            if bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(|b| b.is_ascii_digit()) {
                i += 1;
                digits(&mut i, dec);
                kind = Tok::Float;
                what = "a float (digits, a point, digits, and an exponent such as e10 or e-3)";
                if matches!(bytes.get(i), Some(b'e' | b'E')) {
                    let mut j = i + 1;
                    if matches!(bytes.get(j), Some(b'+' | b'-')) {
                        j += 1;
                    }
                    if digits(&mut j, dec) {
                        i = j;
                    }
                }
            }
            true
        }
    };
    // What a name could go on with makes the whole thing no number.
    let tail = i;
    while i < bytes.len() && is_ident_char(bytes[i]) {
        i += 1;
    }
    if kind == Tok::Float || i > tail {
        // 1.0foo, 1e-10 and the like run on through their point and exponent
        while i < bytes.len()
            && (is_ident_char(bytes[i]) || (bytes[i] == b'.' && bytes.get(i + 1).is_some_and(|b| b.is_ascii_digit()) && i > tail))
        {
            i += 1;
        }
    }
    if !ok || i > tail {
        let text = String::from_utf8_lossy(&bytes[start..i]).into_owned();
        return (i, kind, Some(format!("{text} is not {what}")));
    }
    (i, kind, None)
}

/// A double-quoted string whose opening quote is at `quote`: where it ends,
/// and what is wrong with it.
fn scan_string(bytes: &[u8], quote: usize) -> (usize, Option<String>) {
    let mut i = quote + 1;
    let mut error = None;
    loop {
        match bytes.get(i) {
            None => return (i, Some("a string that never ends: close it with \"".into())),
            Some(b'"') => return (i + 1, error),
            Some(b'\\') => {
                let ok = match bytes.get(i + 1) {
                    Some(b'n' | b't' | b'r' | b'\\' | b'"' | b'\'') => {
                        i += 2;
                        true
                    }
                    Some(b'x')
                        if bytes.get(i + 2).is_some_and(u8::is_ascii_hexdigit) && bytes.get(i + 3).is_some_and(u8::is_ascii_hexdigit) =>
                    {
                        i += 4;
                        true
                    }
                    _ => false,
                };
                if !ok {
                    let shown = bytes.get(i + 1).map_or(String::new(), |&b| (b as char).to_string());
                    error.get_or_insert(format!("\\{shown} is no escape: the escapes are \\n \\t \\r \\\\ \\\" \\' and \\xHH"));
                    i += 2.min(bytes.len() - i);
                }
            }
            Some(_) => i += 1,
        }
    }
}

fn hex_string_error(text: &str) -> Option<String> {
    let inner = &text[2..text.len() - 1];
    if text.starts_with('b') {
        return Some(format!("{text} is no string: a string is written \"...\", and hex bytes x\"48 65\""));
    }
    let hex: Vec<u8> = inner.bytes().filter(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r')).collect();
    if !hex.len().is_multiple_of(2) || !hex.iter().all(u8::is_ascii_hexdigit) {
        return Some(format!("{text} is no hex string: it holds pairs of hex digits, as in x\"48 65\""));
    }
    // A pair is not split by a blank
    let mut run = 0;
    for b in inner.bytes() {
        if b.is_ascii_hexdigit() {
            run += 1;
        } else {
            if run % 2 != 0 {
                return Some(format!("{text} is no hex string: it holds pairs of hex digits, as in x\"48 65\""));
            }
            run = 0;
        }
    }
    None
}

/// A codepoint literal whose opening quote is at `quote`.
fn scan_codepoint(source: &str, quote: usize) -> (usize, Option<String>) {
    let bytes = source.as_bytes();
    let mut i = quote + 1;
    let mut count = 0;
    let mut error = None;
    loop {
        match bytes.get(i) {
            None | Some(b'\n') => return (i, Some("a codepoint that never ends: close it with '".into())),
            Some(b'\'') => {
                i += 1;
                break;
            }
            Some(b'\\') => {
                match bytes.get(i + 1) {
                    Some(b'n' | b't' | b'r' | b'\\' | b'"' | b'\'') => i += 2,
                    Some(b'x')
                        if bytes.get(i + 2).is_some_and(u8::is_ascii_hexdigit) && bytes.get(i + 3).is_some_and(u8::is_ascii_hexdigit) =>
                    {
                        i += 4
                    }
                    other => {
                        let shown = other.map_or(String::new(), |&b| (b as char).to_string());
                        error.get_or_insert(format!("\\{shown} is no escape: the escapes are \\n \\t \\r \\\\ \\\" \\' and \\xHH"));
                        i += 2.min(bytes.len() - i);
                    }
                }
                count += 1;
            }
            Some(_) => {
                let ch = source[i..].chars().next().map_or(1, char::len_utf8);
                i += ch;
                count += 1;
            }
        }
    }
    let text = &source[quote..i.min(source.len())];
    if count == 0 {
        error.get_or_insert("'' holds no codepoint: single quotes hold one character, as in 'a'".into());
    } else if count > 1 {
        error.get_or_insert(format!("{text} holds {count} codepoints: single quotes hold one, and a string is written \"...\""));
    }
    (i, error)
}

/// The bytes a string token stands for.
pub fn string_bytes(text: &str) -> Vec<u8> {
    if let Some(hex) = text.strip_prefix("x\"") {
        let digits: Vec<u8> = hex.bytes().filter(u8::is_ascii_hexdigit).collect();
        return digits.chunks(2).map(|p| hex_value(p[0]) << 4 | hex_value(*p.get(1).unwrap_or(&b'0'))).collect();
    }
    let inner = text.as_bytes();
    let inner = &inner[1..inner.len().saturating_sub(1).max(1)];
    unescape(inner)
}

/// The value of a codepoint token.
pub fn codepoint_value(text: &str) -> u32 {
    let inner = &text[1..text.len() - 1];
    if inner.starts_with("\\x") {
        return unescape(inner.as_bytes()).first().map_or(0, |&b| b as u32);
    }
    if inner.starts_with('\\') {
        return unescape(inner.as_bytes()).first().map_or(0, |&b| b as u32);
    }
    inner.chars().next().map_or(0, |c| c as u32)
}

fn hex_value(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        _ => b - b'A' + 10,
    }
}

fn unescape(inner: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(inner.len());
    let mut i = 0;
    while i < inner.len() {
        if inner[i] == b'\\' && i + 1 < inner.len() {
            match inner[i + 1] {
                b'n' => out.push(b'\n'),
                b't' => out.push(b'\t'),
                b'r' => out.push(b'\r'),
                b'x' if i + 3 < inner.len() => {
                    out.push(hex_value(inner[i + 2]) << 4 | hex_value(inner[i + 3]));
                    i += 2;
                }
                other => out.push(other),
            }
            i += 2;
        } else {
            out.push(inner[i]);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(source: &str) -> Vec<Tok> {
        lex(source).into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn numbers_and_ranges() {
        assert_eq!(kinds("0..10"), [Tok::Int, Tok::P(P::DotDot), Tok::Int, Tok::Eof]);
        assert_eq!(kinds("1.5e-3 0xFF 0b101"), [Tok::Float, Tok::Int, Tok::Int, Tok::Eof]);
        assert_eq!(kinds("p.0.1"), [Tok::Ident, Tok::P(P::Dot), Tok::Int, Tok::P(P::Dot), Tok::Int, Tok::Eof]);
        for bad in ["12a", "0x1g", "0b102", "1.0foo", "0d12", "1e10"] {
            assert_eq!(kinds(bad), [Tok::Error, Tok::Eof], "{bad}");
        }
    }

    #[test]
    fn strings() {
        assert_eq!(string_bytes(r#""a\n\x41""#), b"a\nA");
        assert_eq!(string_bytes(r#"x"48 65 6C""#), b"Hel");
        assert_eq!(codepoint_value("'a'"), 97);
        assert_eq!(codepoint_value("'é'"), 233);
        assert_eq!(codepoint_value(r"'\n'"), 10);
        assert_eq!(kinds(r#"x"abc""#), [Tok::Error, Tok::Eof]);
        assert_eq!(kinds("'ok'"), [Tok::Error, Tok::Eof]);
    }

    #[test]
    fn lines_and_joins() {
        let t = lex("f\n(a) u32#6 /* x\n */ b");
        assert!(t[1].newline_before && !t[2].newline_before);
        assert!(t[5].joined && t[6].joined);
        assert!(t[7].newline_before);
    }
}
