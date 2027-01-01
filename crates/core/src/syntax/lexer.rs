//! Source text to tokens. The lexer never fails: what is no token becomes an
//! `Error` token that says how far it could be read, and the parser reports
//! the first one it reaches. A literal that reads as one and is refused all
//! the same (`12a`, `''`, `x"abc"`) is a token of its kind that says why: the
//! parser says so once the rest of the source has been read.

use std::borrow::Cow;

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
    /// What is no token; `Token::fails_at` is how far it could be read.
    Error,
    Eof,
}

macro_rules! keywords {
    ($($name:ident $text:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Kw { $($name),* }
        impl Kw {
            pub const ALL: &[Kw] = &[$(Kw::$name),*];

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
        pub(super) const PUNCTUATION: &[(&str, P)] = &[$(($text, P::$name)),*];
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
    /// For an `Error` token: the place where reading it went wrong, the
    /// character after a backslash that starts no escape, or the end of the
    /// source for a string that is not closed. The token goes on to the
    /// string's end.
    pub fails_at: u32,
    /// For a literal the language refuses: why.
    pub refused: Option<String>,
}

pub fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The tokens of a source text, ending with `Eof`.
pub fn lex(source: &str) -> Vec<Token> {
    lex_noting(source, |_| {})
}

/// A piece of a source text without its comments: what a message quotes, and
/// what is asked of the way something is written.
pub fn without_comments(text: &str) -> Cow<'_, str> {
    if !text.contains("/*") && !text.contains("//") {
        return Cow::Borrowed(text);
    }
    let (mut written, mut from) = (String::new(), 0);
    lex_noting(text, |comment| {
        let (before, after) = (&text[from..comment.start as usize], &text[comment.end as usize..]);
        // (the blanks before it go with it, but where they part two words)
        let parted = after.starts_with(|c: char| !c.is_whitespace() && !",)]".contains(c));
        written.push_str(if parted { before } else { before.trim_end() });
        from = comment.end as usize;
    });
    Cow::Owned(written + &text[from..])
}

/// The tokens of a source text, and to `comment` the place of each comment
/// as it is passed, in order, and of a shebang line before them: what the
/// formatter keeps and the parser has no use for.
pub fn lex_noting(source: &str, mut comment: impl FnMut(Span)) -> Vec<Token> {
    let bytes = source.as_bytes();
    let mut tokens: Vec<Token> = Vec::new();
    let mut i = 0usize;
    // A byte order mark and a shebang line are no part of the program.
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        i = 3;
    }
    if bytes[i..].starts_with(b"#!") {
        let start = i;
        while i < bytes.len() && bytes[i] != b'\n' {
            i += 1;
        }
        comment(Span::new(start as u32, i as u32));
    }
    let mut newline = false;
    let mut trivia_start = i;
    // Whether a comment that opens may close: where one does not, none after
    // it does, and the source is looked through for that once
    let mut closes = true;
    loop {
        // Whitespace and comments
        while i < bytes.len() {
            match bytes[i] {
                b'\n' | b'\r' => {
                    newline = true;
                    i += 1;
                }
                b' ' | b'\t' => i += 1,
                b'/' if bytes.get(i + 1) == Some(&b'/') => {
                    let start = i;
                    while i < bytes.len() && bytes[i] != b'\n' {
                        i += 1;
                    }
                    comment(Span::new(start as u32, i as u32));
                }
                b'/' if closes && bytes.get(i + 1) == Some(&b'*') => {
                    // A comment that never ends is no comment: its / and *
                    // are read as the operators they are
                    let Some(length) = source[i + 2..].find("*/") else {
                        closes = false;
                        break;
                    };
                    let end = i + 2 + length + 2;
                    if bytes[i..end].iter().any(|b| matches!(b, b'\n' | b'\r')) {
                        newline = true;
                    }
                    comment(Span::new(i as u32, end as u32));
                    i = end;
                }
                _ => break,
            }
        }
        let joined = i == trivia_start && !tokens.is_empty();
        let after_dot = tokens.last().is_some_and(|t| t.kind == Tok::P(P::Dot));
        let mut push = |kind: Tok, start: usize, end: usize, fails_at: usize, refused: Option<String>, newline: &mut bool| {
            let span = Span::new(start as u32, end as u32);
            tokens.push(Token { kind, span, newline_before: *newline, joined, fails_at: fails_at as u32, refused });
            *newline = false;
        };
        if i >= bytes.len() {
            push(Tok::Eof, bytes.len(), bytes.len(), bytes.len(), None, &mut newline);
            return tokens;
        }
        let start = i;
        let c = bytes[i];
        if (c == b'x' || c == b'b') && bytes.get(i + 1) == Some(&b'"') {
            // A hex string, or a near miss of one
            match scan_string(bytes, i + 1) {
                Ok(end) => {
                    i = end;
                    match hex_string_error(&source[start..end]) {
                        Some(why) => push(Tok::Str, start, i, i, Some(why), &mut newline),
                        None => push(Tok::HexStr, start, i, i, None, &mut newline),
                    }
                }
                Err(at) => {
                    i = past_quote(bytes, start + 1);
                    push(Tok::Error, start, i, at, None, &mut newline);
                }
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
            push(kind, start, i, i, None, &mut newline);
        } else if c == b'_' {
            // `_` is a token of its own: before what a name goes on with
            // (`_count`) it is no name, which the parser says where one is due
            i += 1;
            push(Tok::Discard, start, i, i, None, &mut newline);
        } else if c.is_ascii_digit() {
            let (end, kind, refused) = scan_number(source, i, after_dot);
            i = end;
            push(kind, start, i, i, refused, &mut newline);
        } else if c == b'"' {
            match scan_string(bytes, i) {
                Ok(end) => {
                    i = end;
                    push(Tok::Str, start, i, i, None, &mut newline);
                }
                Err(at) => {
                    i = past_quote(bytes, start);
                    push(Tok::Error, start, i, at, None, &mut newline);
                }
            }
        } else if c == b'\'' {
            match scan_codepoint(source, i) {
                Ok((end, refused)) => {
                    i = end;
                    push(Tok::Codepoint, start, i, i, refused, &mut newline);
                }
                Err(at) => {
                    i = past_quote(bytes, start);
                    push(Tok::Error, start, i, at, None, &mut newline);
                }
            }
        } else if after_dot && c == b'*' {
            // `p.*= v` is `p.* = v`: the star after a dot is a token of its own
            i += 1;
            push(Tok::P(P::Star), start, i, i, None, &mut newline);
        } else if let Some(&(text, p)) = PUNCTUATION.iter().find(|(text, _)| bytes[i..].starts_with(text.as_bytes())) {
            i += text.len();
            push(Tok::P(p), start, i, i, None, &mut newline);
        } else {
            // One character that starts no token
            let ch = source[i..].chars().next().unwrap_or('\u{FFFD}');
            i += ch.len_utf8().max(1);
            while i < bytes.len() && !source.is_char_boundary(i) {
                i += 1;
            }
            push(Tok::Error, start, i, start, None, &mut newline);
        }
        trivia_start = i;
    }
}

/// A number from `start`: where it ends, what it is, and why it is refused
/// where it is. After a `.` only digits are read, so `pair.0.1` is two
/// indices. A number goes on as far as a name could: `12a`, `0x1g`, `1e-10`
/// and `1.0foo` are each one number that is refused, never a number followed
/// by the rest.
fn scan_number(source: &str, start: usize, after_dot: bool) -> (usize, Tok, Option<String>) {
    let bytes = source.as_bytes();
    let run = |from: usize, ok: fn(u8) -> bool| {
        let mut i = from;
        while i < bytes.len() && ok(bytes[i]) {
            i += 1;
        }
        i
    };
    let dec = |b: u8| b.is_ascii_digit();
    let digit_at = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_digit);
    // What a number does not end before: a letter of any script, a digit or _
    let tail = |i: usize| match source.get(i..).and_then(|rest| rest.chars().next()) {
        Some(c) if c.is_ascii_alphanumeric() || c == '_' || (!c.is_ascii() && c.is_alphabetic()) => c.len_utf8(),
        _ => 0,
    };
    let tail_at = |i: usize| tail(i) > 0;
    let whole = run(start, dec);
    if after_dot {
        return (whole, Tok::Int, None);
    }
    // A float: digits, a point, digits, and an exponent that has digits
    if bytes.get(whole) == Some(&b'.') && digit_at(whole + 1) {
        let mut end = run(whole + 1, dec);
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let sign = end + 1 + usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
            if digit_at(sign) {
                end = run(sign, dec);
            }
        }
        if !tail_at(end) {
            let text = &source[start..end];
            let finite = text.parse::<f64>().is_ok_and(f64::is_finite);
            let refused = (!finite).then(|| format!("{text} is no number: it is beyond the largest finite f64, about 1.8e308"));
            return (end, Tok::Float, refused);
        }
    } else {
        // An integer: hex, binary or decimal, the first of them it reads as
        let prefixed = |digit: fn(u8) -> bool| {
            let end = run(start + 2, digit);
            (end > start + 2).then_some(end)
        };
        let end = match (bytes[start], bytes.get(start + 1)) {
            (b'0', Some(b'x')) => prefixed(|b| b.is_ascii_hexdigit()),
            (b'0', Some(b'b')) => prefixed(|b| b == b'0' || b == b'1'),
            _ => None,
        }
        .unwrap_or(whole);
        // (0x1.5 is no hex number followed by a tuple index)
        let point = bytes.get(end) == Some(&b'.') && digit_at(end + 1);
        if !tail_at(end) && !point {
            return (end, Tok::Int, None);
        }
    }
    // Shaped as a float may be, then anything a name could go on with
    let mut end = whole;
    let mut kind = Tok::Int;
    if bytes.get(end) == Some(&b'.') && digit_at(end + 1) {
        end = run(end + 1, dec);
        kind = Tok::Float;
    }
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        end += 1 + usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        end = run(end, dec);
    }
    while tail_at(end) {
        end += tail(end);
    }
    let text = &source[start..end];
    let digits_then = |from: usize, ok: fn(u8) -> bool| {
        let i = run(from, ok);
        (i > from).then_some(i)
    };
    // 1e10, 1e-10: digits, e, a sign or none, digits, and nothing more
    let exponent_only = matches!(bytes.get(whole), Some(b'e' | b'E')) && {
        let sign = whole + 1 + usize::from(matches!(bytes.get(whole + 1), Some(b'+' | b'-')));
        digits_then(sign, dec) == Some(end)
    };
    // 2x3 right after a [
    let packed = bytes.get(whole) == Some(&b'x') && digits_then(whole + 1, dec) == Some(end) && start > 0 && bytes[start - 1] == b'[';
    let why = if text.starts_with("0d") {
        "dozenal literals (0d) were removed: write the number in decimal or hex".to_string()
    } else if text.starts_with("0x") {
        "a hex literal is 0x and digits 0 to 9 and a to f".to_string()
    } else if text.starts_with("0b") {
        "a binary literal is 0b and digits 0 and 1".to_string()
    } else if text.starts_with("0o") {
        "octal literals (0o) were removed: write the number in decimal or hex".to_string()
    } else if exponent_only {
        format!("a float has digits on both sides of its point: write {}.0e{}", &source[start..whole], &source[whole + 1..end])
    } else if packed {
        format!("packed arrays ([NxM]T) were removed: write nested arrays, [{}][{}]T", &source[start..whole], &source[whole + 1..end])
    } else {
        "a number is digits, and a name cannot start with one".to_string()
    };
    (end, kind, Some(format!("{text} is no number: {why}")))
}

/// Where the escape whose backslash is at `i` ends, or where it goes wrong:
/// `\n \t \r \\ \" \'` and `\xHH`.
fn scan_escape(bytes: &[u8], i: usize) -> Result<usize, usize> {
    match bytes.get(i + 1) {
        Some(b'n' | b't' | b'r' | b'\\' | b'"' | b'\'') => Ok(i + 2),
        Some(b'x') => {
            for at in [i + 2, i + 3] {
                if !bytes.get(at).is_some_and(u8::is_ascii_hexdigit) {
                    return Err(at.min(bytes.len()));
                }
            }
            Ok(i + 4)
        }
        _ => Err((i + 1).min(bytes.len())),
    }
}

/// A double-quoted string whose opening quote is at `quote`: where it ends,
/// or where it cannot be read on, which is the end of the source for one
/// that is not closed. A string may go over lines.
fn scan_string(bytes: &[u8], quote: usize) -> Result<usize, usize> {
    let mut i = quote + 1;
    loop {
        match bytes.get(i) {
            None => return Err(bytes.len()),
            Some(b'"') => return Ok(i + 1),
            Some(b'\\') => i = scan_escape(bytes, i)?,
            Some(_) => i += 1,
        }
    }
}

/// Where a literal that does not read ends, whose opening quote is at
/// `quote`: past the next such quote no backslash stands before, or at the
/// end of the source. What follows it is read, for the formatter.
fn past_quote(bytes: &[u8], quote: usize) -> usize {
    let mut i = quote + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b if b == bytes[quote] => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}

/// Why a string with a letter before its quote is refused: only `x"..."`
/// that holds pairs of hex digits, with nothing but blanks between pairs, is
/// one.
fn hex_string_error(text: &str) -> Option<String> {
    if text.starts_with('b') {
        return Some(format!("{text}: base64 strings (b\"…\") were removed: write the bytes as a hex string, x\"…\""));
    }
    let inner = &text.as_bytes()[2..text.len() - 1];
    let mut i = 0;
    while i < inner.len() {
        if matches!(inner[i], b' ' | b'\t' | b'\n' | b'\r') {
            i += 1;
        } else if inner[i].is_ascii_hexdigit() && inner.get(i + 1).is_some_and(u8::is_ascii_hexdigit) {
            i += 2;
        } else {
            return Some(format!("{text} is no hex string: x\"…\" holds hex digits, two to a byte, and whitespace between bytes"));
        }
    }
    None
}

/// A literal in single quotes whose opening quote is at `quote`: where it
/// ends and why it is refused (it holds one character, or one escape), or
/// where it cannot be read on.
fn scan_codepoint(source: &str, quote: usize) -> Result<(usize, Option<String>), usize> {
    let bytes = source.as_bytes();
    let mut i = quote + 1;
    let mut count = 0;
    loop {
        match bytes.get(i) {
            None => return Err(bytes.len()),
            Some(b'\'') => {
                i += 1;
                break;
            }
            Some(b'\\') => {
                i = scan_escape(bytes, i)?;
                count += 1;
            }
            Some(_) => {
                i += source[i..].chars().next().map_or(1, char::len_utf8);
                count += 1;
            }
        }
    }
    let text = &source[quote..i];
    let refused = match count {
        0 => Some("'' holds no character: write one between single quotes, or \"\" for an empty string".to_string()),
        1 => None,
        _ => Some(format!(
            "{text} holds {count} characters: a single-quoted literal is one codepoint; write a string in double quotes, or one codepoint each"
        )),
    };
    Ok((i, refused))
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

    #[test]
    fn what_is_written_beside_the_comments() {
        let written = |text| without_comments(text).into_owned();
        assert_eq!(written("a /* the rows */ + b"), "a + b");
        assert_eq!(written("f(a /* rows */, /* columns */ b /* ) */) // so"), "f(a, b)");
        assert_eq!(written("a/* \" */+ \"/* b */\""), "a+ \"/* b */\"");
        assert_eq!(written("a // one\n  + b"), "a\n  + b");
    }

    fn kinds(source: &str) -> Vec<Tok> {
        lex(source).into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn numbers_and_ranges() {
        assert_eq!(kinds("0..10"), [Tok::Int, Tok::P(P::DotDot), Tok::Int, Tok::Eof]);
        assert_eq!(kinds("1.5e-3 0xFF 0b101"), [Tok::Float, Tok::Int, Tok::Int, Tok::Eof]);
        assert_eq!(kinds("p.0.1"), [Tok::Ident, Tok::P(P::Dot), Tok::Int, Tok::P(P::Dot), Tok::Int, Tok::Eof]);
        // A number that is refused is one token all the same
        for bad in ["12a", "0x1g", "0b102", "1.0foo", "0d12", "1e10", "1e-10", "1.5e3x", "1_000", "0x", "1e"] {
            let tokens = lex(bad);
            assert_eq!(tokens.len(), 2, "{bad}");
            assert!(matches!(tokens[0].kind, Tok::Int | Tok::Float) && tokens[0].refused.is_some(), "{bad}");
        }
        let why = |text: &str| lex(text)[0].refused.clone().unwrap_or_default();
        assert_eq!(why("1e-10"), "1e-10 is no number: a float has digits on both sides of its point: write 1.0e-10");
        assert_eq!(why("0b102"), "0b102 is no number: a binary literal is 0b and digits 0 and 1");
        assert_eq!(why("1.0e309"), "1.0e309 is no number: it is beyond the largest finite f64, about 1.8e308");
        assert_eq!(
            lex("[2x3]")[1].refused.as_deref(),
            Some("2x3 is no number: packed arrays ([NxM]T) were removed: write nested arrays, [2][3]T")
        );
        assert_eq!(why("2x3"), "2x3 is no number: a number is digits, and a name cannot start with one");
        assert_eq!(kinds("0x1e-5"), [Tok::Int, Tok::P(P::Minus), Tok::Int, Tok::Eof]);
    }

    #[test]
    fn comments_are_told_of_and_are_no_tokens() {
        let source = "#!/bin/ents\ndef a = 1 // one\n/* two\n */ b /* open /* c";
        let mut comments = Vec::new();
        let tokens = lex_noting(source, |span| comments.push(span.text(source).to_string()));
        assert_eq!(comments, ["#!/bin/ents", "// one", "/* two\n */"]);
        assert_eq!(tokens.iter().map(|t| t.kind).collect::<Vec<_>>(), kinds(source));
        assert_eq!(kinds("a /* b"), [Tok::Ident, Tok::P(P::Slash), Tok::P(P::Star), Tok::Ident, Tok::Eof]);
    }

    #[test]
    fn a_string_that_does_not_read_ends_at_its_quote() {
        for bad in [r#""\q\"""#, r#"x"\q\"""#, r"'\q'"] {
            let tokens = lex(&format!("{bad} b"));
            assert_eq!(tokens.iter().map(|t| t.kind).collect::<Vec<_>>(), [Tok::Error, Tok::Ident, Tok::Eof], "{bad}");
            assert_eq!(tokens[0].span.end as usize, bad.len(), "{bad}");
        }
        let open = lex("\"a b");
        assert_eq!((open.len(), open[0].kind, open[0].span.end, open[0].fails_at), (2, Tok::Error, 4, 4));
    }

    #[test]
    fn strings() {
        assert_eq!(string_bytes(r#""a\n\x41""#), b"a\nA");
        assert_eq!(string_bytes(r#"x"48 65 6C""#), b"Hel");
        assert_eq!(codepoint_value("'a'"), 97);
        assert_eq!(codepoint_value("'é'"), 233);
        assert_eq!(codepoint_value(r"'\n'"), 10);
        assert_eq!(kinds(r#"x"abc""#), [Tok::Str, Tok::Eof]);
        assert!(lex(r#"x"abc""#)[0].refused.as_deref().unwrap().contains("is no hex string"));
        assert!(lex(r#"x"de /* note */ ad""#)[0].refused.is_some());
        assert!(lex("x\"de ad\n be\"")[0].refused.is_none());
        assert!(lex(r#"b"SGk=""#)[0].refused.as_deref().unwrap().contains("base64 strings"));
        assert_eq!(kinds("'ok'"), [Tok::Codepoint, Tok::Eof]);
        assert!(lex("'ok'")[0].refused.as_deref().unwrap().starts_with("'ok' holds 2 characters"));
        assert!(lex("''")[0].refused.as_deref().unwrap().starts_with("'' holds no character"));
    }

    #[test]
    fn what_is_no_token_says_how_far_it_reads() {
        let fails = |text: &str| {
            let tokens = lex(text);
            let bad = tokens.iter().find(|t| t.kind == Tok::Error).expect(text);
            bad.fails_at
        };
        // The character after the backslash of no escape
        assert_eq!(fails(r#"data nul = "a\0b""#), 14);
        assert_eq!(fails(r#""\x4z""#), 4);
        assert_eq!(fails(r#"'\u{df}'"#), 2);
        // The end of the source for what is not closed
        assert_eq!(fails("\"abc"), 4);
        assert_eq!(fails("'a"), 2);
        // A comment that is not closed is its operators
        assert_eq!(kinds("x /* abc"), [Tok::Ident, Tok::P(P::Slash), Tok::P(P::Star), Tok::Ident, Tok::Eof]);
        assert_eq!(fails("a $ b"), 2);
        // `_` before a name is a token of its own
        assert_eq!(kinds("_count"), [Tok::Discard, Tok::Ident, Tok::Eof]);
        assert!(lex("_count")[1].joined);
    }

    #[test]
    fn lines_and_joins() {
        let t = lex("f\n(a) u32#6 /* x\n */ b");
        assert!(t[1].newline_before && !t[2].newline_before);
        assert!(t[5].joined && t[6].joined);
        assert!(t[7].newline_before);
    }
}
