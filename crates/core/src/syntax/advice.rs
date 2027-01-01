//! What a syntax error says in place of the list of what was expected: the
//! sentence for a mistake carried over from another language (`let mut`, a
//! capitalised or reserved name, `*p`, a lambda), for a form the language had
//! and no longer has, for a body that is not closed, and what to write
//! instead where that is certain.
//!
//! The parser gives the place it failed at and what it had tried there; the
//! rest is read off the text around that place, comments left out. Each rule
//! looks only at what stands at or before the place, so a source that parses
//! never reaches one. The sentences, and the cases each is said in, are those
//! of the reference's list of syntax errors.

use num_bigint::BigInt;

use super::lexer::Kw;
use super::parser::{reads, Part, MAX_NESTING};

/// What the parser had tried at the place it failed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tried {
    /// `=`: the value of a let or a global
    pub eq: bool,
    /// A name
    pub name: bool,
    /// An operand of an expression
    pub operand: bool,
    /// `{`: a block
    pub brace: bool,
    /// `=>`: a body that is an expression
    pub arrow: bool,
    /// `}`: the end of a block
    pub close: bool,
}

/// A sentence for a syntax error, and the place it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Advice {
    pub at: usize,
    pub sentence: String,
}

fn said(at: usize, sentence: impl Into<String>) -> Option<Advice> {
    Some(Advice { at, sentence: sentence.into() })
}

pub const NO_LAMBDAS: &str =
    "there are no lambdas: declare a nested function, func name(x: T) -> R => ..., before this statement, and call it or pass its name";
pub const BODY_IS_BLOCK: &str = "the body of an if, elif, else or loop is a block: write { ... } in place of => ...";
pub const FN_IS_FUNC: &str = "a function is declared with func: func name(x: T) -> R { ... }";
pub const FUNC_NOT_A_VALUE: &str =
    "a function is not a value: declare it as a statement, func name(x: T) -> R => ..., and call it or pass its name";
pub const EXPORT_IN_BODY: &str = "export is written at module level: a function declared in a body cannot be exported";
const ONE_CONVERSION: &str = "a value takes one conversion: write the first in parentheses";

/// The functions the compiler answers to itself, which need no declaration.
const BUILTIN_NAMES: &[&str] = &[
    "sqrt", "ceil", "floor", "trunc", "nearest", "copysign", "min", "max", "abs", "clz", "ctz", "popcnt", "sizeof", "mul_hi", "nullable",
    "cstr_len", "cstr", "view",
];

/// The sentence for a syntax error at `pos`, if it is one of the mistakes
/// that has one. The rules are tried in the order of the reference: a body
/// that is not closed, a let or a global without a value, a mistake from
/// another language, function syntax the language does not have, a form
/// that was removed.
pub fn advise(source: &str, pos: usize, tried: &Tried) -> Option<Advice> {
    let pos = pos.min(source.len());
    if !source.is_char_boundary(pos) {
        return None;
    }
    if let Some((at, opened)) = unclosed_body(source, pos) {
        return said(at, format!("Expected \"}}\": the body that starts at line {opened} does not end before this declaration"));
    }
    let missing = if tried.eq { missing_value(source, pos) } else { None };
    if let Some(advice) = missing.or_else(|| common_mistake(source, pos, tried)) {
        return Some(advice);
    }
    let sentence = unsupported_function_syntax(source, pos, tried).map(str::to_string).or_else(|| removed_form(source, pos))?;
    said(pos, sentence)
}

// ------------------------------------------------------------------ text

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

fn starts_name(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn starts_lower(b: u8) -> bool {
    b.is_ascii_lowercase() || b == b'_'
}

fn is_keyword(word: &str) -> bool {
    Kw::of(word).is_some()
}

/// The length of a text as a message counts it.
fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The word (letters, digits and `_`) a text starts with.
fn first_word(text: &str) -> &str {
    let end = text.bytes().position(|b| !is_word(b)).unwrap_or(text.len());
    &text[..end]
}

/// The word a text ends with.
fn last_word(text: &str) -> &str {
    &text[word_start(text.as_bytes(), text.len())..]
}

/// The name (a word that starts with a letter or `_`) a text starts with.
fn first_name(text: &str) -> &str {
    if text.bytes().next().is_some_and(starts_name) {
        first_word(text)
    } else {
        ""
    }
}

/// The name in lower case a text starts with.
fn first_lower(text: &str) -> &str {
    if text.bytes().next().is_some_and(starts_lower) {
        first_word(text)
    } else {
        ""
    }
}

/// Whether a text starts with the word, and not with a longer one.
fn starts_word(text: &str, word: &str) -> bool {
    first_word(text) == word
}

/// Whether a text ends with the word, and not with a longer one.
fn ends_word(text: &str, word: &str) -> bool {
    last_word(text) == word
}

fn skip_space(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && is_space(bytes[i]) {
        i += 1;
    }
    i
}

fn skip_blanks(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    i
}

/// Where the last word of the text before `end` starts; `end` where there is none.
fn word_start(bytes: &[u8], end: usize) -> usize {
    let mut i = end.min(bytes.len());
    while i > 0 && is_word(bytes[i - 1]) {
        i -= 1;
    }
    i
}

/// The offset past the last character before `end` that is no space.
fn space_start(bytes: &[u8], end: usize) -> usize {
    let mut i = end.min(bytes.len());
    while i > 0 && is_space(bytes[i - 1]) {
        i -= 1;
    }
    i
}

/// The byte before `at`, or 0 at the start.
fn before_byte(bytes: &[u8], at: usize) -> u8 {
    if at == 0 {
        0
    } else {
        bytes.get(at - 1).copied().unwrap_or(0)
    }
}

/// A comment, or a string or a literal in single quotes from quote to quote.
struct Piece {
    comment: bool,
    start: usize,
    end: usize,
}

/// The comments and quoted literals of a text, in order.
fn pieces(text: &str) -> Vec<Piece> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'/' && matches!(bytes.get(i + 1), Some(b'/' | b'*')) {
            // A line comment ends at its line's end, which is no part of it
            let line = bytes[i + 1] == b'/';
            let close = if line { text[i + 2..].find('\n') } else { text[i + 2..].find("*/") };
            let end = match close {
                None => bytes.len(),
                Some(at) if line => i + 2 + at,
                Some(at) => i + 2 + at + 2,
            };
            out.push(Piece { comment: true, start: i, end });
            i = end;
        } else if c == b'"' || c == b'\'' {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != c {
                i += if bytes[i] == b'\\' { 2 } else { 1 };
            }
            let end = (i + 1).min(bytes.len());
            out.push(Piece { comment: false, start, end });
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// The text with each piece of one kind written over: every byte of it but
/// a line break in a comment becomes `fill`, so that offsets stay.
fn blanked(text: &str, comments: bool, fill: u8) -> String {
    let mut out = text.as_bytes().to_vec();
    for piece in pieces(text) {
        if piece.comment != comments {
            continue;
        }
        for b in &mut out[piece.start..piece.end] {
            if !(comments && *b == b'\n') {
                *b = fill;
            }
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// The source with its comments blanked, line breaks kept.
fn without_comments(source: &str) -> String {
    blanked(source, true, b' ')
}

/// The text with each string and literal in single quotes as one word of
/// its length, so that what is in it is read as nothing else.
fn without_quotes(text: &str) -> String {
    blanked(text, false, b'_')
}

/// Where the bracket that the one at `at` closes, or opens, is.
fn matching(bare: &[u8], at: usize) -> Option<usize> {
    let back = matches!(bare.get(at)?, b')' | b']' | b'}');
    let mut depth = 0i64;
    let mut i = at;
    loop {
        match bare[i] {
            b'(' | b'[' | b'{' => depth += if back { -1 } else { 1 },
            b')' | b']' | b'}' => depth -= if back { -1 } else { 1 },
            _ => {}
        }
        if depth == 0 {
            return Some(i);
        }
        if back {
            i = i.checked_sub(1)?;
        } else {
            i += 1;
            if i >= bare.len() {
                return None;
            }
        }
    }
}

/// The line (from 1) an offset is on.
fn line_of(source: &str, at: usize) -> usize {
    source.as_bytes()[..at].iter().filter(|&&b| b == b'\n').count() + 1
}

// ------------------------------------------------------ a body left open

/// Where a syntax error at `pos` comes from a body that is not closed: `pos`
/// is at the end of the input, or at the first character of a line that
/// starts with a declaration keyword, and a line at or before it starts, at
/// its first character, with func, inline or export inside a `{` not closed
/// before it. Braces are counted outside comments and strings. Gives that
/// line's offset and the line of the outermost `{` open there.
fn unclosed_body(source: &str, pos: usize) -> Option<(usize, usize)> {
    const DECLARATIONS: &[&str] = &["func", "inline", "export", "import", "global", "type", "def", "data", "memory", "enum", "test"];
    const FUNCTIONS: &[&str] = &["func", "inline", "export"];
    let bytes = source.as_bytes();
    let rest = &source[pos..];
    let at_line_start = pos == 0 || bytes[pos - 1] == b'\n';
    if !rest.trim().is_empty() && !(at_line_start && DECLARATIONS.contains(&first_word(rest))) {
        return None;
    }
    let mut open: Vec<usize> = Vec::new();
    let mut i = 0;
    while i <= pos && i < bytes.len() {
        if (i == 0 || bytes[i - 1] == b'\n') && !open.is_empty() && FUNCTIONS.contains(&first_word(&source[i..])) {
            return Some((i, line_of(source, open[0])));
        }
        let c = bytes[i];
        if c == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if c == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = source[i + 2..].find("*/").map_or(bytes.len(), |end| i + 2 + end + 2);
        } else if c == b'"' || c == b'\'' {
            i += 1;
            while i < bytes.len() && bytes[i] != c && bytes[i] != b'\n' {
                i += if bytes[i] == b'\\' { 2 } else { 1 };
            }
            i += 1;
        } else {
            if c == b'{' {
                open.push(i);
            } else if c == b'}' {
                open.pop();
            }
            i += 1;
        }
        // (an escape or a comment may end past a character's first byte)
        while i < bytes.len() && !source.is_char_boundary(i) {
            i += 1;
        }
    }
    None
}

// ------------------------------------------------- a value that is missing

/// The sentence for a let or a global that ends after its name, with no
/// type and no value, at the end of its declaration: the parser stopped on
/// a later line, or at the end of this one.
fn missing_value(source: &str, pos: usize) -> Option<Advice> {
    let before = source[..pos].trim_end();
    let line = &before[before.rfind('\n').map_or(0, |at| at + 1)..];
    let bytes = line.as_bytes();
    let mut i = skip_space(bytes, 0);
    if starts_word(&line[i..], "export") {
        let after = skip_space(bytes, i + 6);
        if after > i + 6 {
            i = after;
        }
    }
    let word = if line[i..].starts_with("global") { "global" } else { "let" };
    if !line[i..].starts_with(word) {
        return None;
    }
    let rest = &line[i + word.len()..];
    if !rest.bytes().next().is_some_and(is_space) || rest.contains(['=', ':']) {
        return None;
    }
    // Stopped inside the declaration's own line, the parser could not read
    // the type, which says so itself
    let rest_of_line = source[pos..].split('\n').next().unwrap_or("");
    let same_line = !source[before.len()..pos].contains('\n');
    if same_line && !rest_of_line.trim().is_empty() {
        return None;
    }
    said(before.len(), format!("a {} needs a type or a value", if word == "let" { "declaration" } else { "global" }))
}

// ------------------------------------------------------------- operands

/// The type written at the start of text: `[*]u8`, `*[4]mut u8`,
/// `u32#(n + 1)`, `(u8, u8)`, `Vec(u8)`, `(u32) -> u32`.
fn type_text(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let mut i = 0;
    loop {
        // ?, *, mut and spaces before the type
        loop {
            if matches!(bytes.get(i), Some(b'?' | b'*')) {
                i += 1;
            } else if bytes.get(i).is_some_and(|&b| is_space(b)) {
                i = skip_space(bytes, i);
            } else if text[i..].starts_with("mut") && bytes.get(i + 3).is_some_and(|&b| is_space(b)) {
                i = skip_space(bytes, i + 3);
            } else {
                break;
            }
        }
        if bytes.get(i) == Some(&b'[') {
            if let Some(close) = matching(bytes, i) {
                i = close + 1;
                continue;
            }
        }
        let mut name = first_name(&text[i..]).len();
        if name > 0 && bytes.get(i + name) == Some(&b'#') {
            let bound = first_word(&text[i + name + 1..]).len();
            if bound > 0 {
                name += 1 + bound;
            } else if bytes.get(i + name + 1) == Some(&b'(') {
                name += 1;
            }
        }
        let named = &text[i..i + name];
        i += name;
        // ( starts a tuple, the bound of u32#(n + 1) or what Vec(u8) is given
        let applied = named.is_empty() || named.ends_with('#') || named.as_bytes()[0].is_ascii_uppercase();
        if bytes.get(i) == Some(&b'(') && applied {
            i = matching(bytes, i)? + 1;
        } else if named.is_empty() {
            return None;
        }
        let arrow = skip_space(bytes, i);
        if !text[arrow..].starts_with("->") {
            return Some(&text[..i]);
        }
        i = arrow + 2;
    }
}

/// Where the type that ends `bare` at `end` starts. A name before a `(` is
/// of the type where it starts with a capital letter.
fn type_start(bare: &[u8], end: usize) -> Option<usize> {
    let mut end = end;
    // (a function type, a -> b, is read from its result back to its start)
    'part: loop {
        let mut i = end;
        if before_byte(bare, i) == b')' {
            i = matching(bare, i - 1)?;
            let hash = before_byte(bare, i) == b'#';
            let name = word_start(bare, if hash { i - 1 } else { i });
            if hash || bare.get(name).is_some_and(u8::is_ascii_uppercase) {
                i = name;
            }
        } else {
            i = word_start(bare, i);
            if i == end {
                return None;
            }
            if before_byte(bare, i) == b'#' {
                i = word_start(bare, i - 1);
            }
        }
        loop {
            let at = space_start(bare, i);
            let last = before_byte(bare, at);
            if last == b'*' || last == b'?' {
                i = at - 1;
            } else if last == b']' {
                i = matching(bare, at - 1)?;
            } else if &bare[word_start(bare, at)..at] == b"mut" {
                i = at - 3;
            } else if at >= 2 && &bare[at - 2..at] == b"->" {
                end = space_start(bare, at - 2);
                continue 'part;
            } else {
                return Some(i);
            }
        }
    }
}

/// Whether an operand ends at `end`, which a `(` or `[` after it goes on
/// and a `-` after it is subtracted from. No keyword ends one but a value
/// and sizeof, nor does assert where it starts a statement.
fn ends_operand(code: &str, bare: &[u8], end: usize) -> bool {
    let start = word_start(bare, end);
    let word = &bare[start..end.min(bare.len())];
    if word.is_empty() {
        return matches!(before_byte(bare, end), b')' | b']' | b'}') || (end >= 2 && &bare[end - 2..end] == b".*");
    }
    if word == b"assert" {
        return !starts_statement(code, start);
    }
    let word = std::str::from_utf8(word).unwrap_or("");
    !is_keyword(word) || matches!(word, "true" | "false" | "none" | "sizeof")
}

/// Where the operand that ends at `end` starts, read backwards once: a
/// name, a number, a literal, a value in brackets or a braced if, with the
/// fields, indexes and calls after it.
fn operand_start(code: &str, bare: &[u8], end: usize) -> Option<usize> {
    let word_before = |i: usize| &bare[word_start(bare, i)..i];
    let mut i = space_start(bare, end);
    loop {
        let c = before_byte(bare, i);
        if c == b'*' && i >= 2 && bare[i - 2] == b'.' {
            i -= 1;
        } else if c == b')' || c == b']' {
            i = matching(bare, i - 1)?;
            // A call or an index goes on an operand before it; a ( on the
            // next line starts a statement
            let prior = space_start(bare, i);
            if !ends_operand(code, bare, prior) || (c == b')' && bare[prior..i].contains(&b'\n')) {
                return Some(i);
            }
            i = prior;
            continue;
        } else if c == b'}' {
            // The if of the last block of a braced one
            let mut word: &[u8] = b"";
            while word != b"if" {
                if before_byte(bare, i) != b'}' {
                    return None;
                }
                i = matching(bare, i - 1)?;
                i = space_start(bare, i);
                word = word_before(i);
                while word != b"if" && word != b"elif" && word != b"else" {
                    // Back over the condition, a word or a bracket at a time
                    if matches!(before_byte(bare, i), b')' | b']') {
                        i = matching(bare, i - 1)?;
                    } else if i == 0 {
                        return None;
                    } else {
                        i -= word.len().max(1);
                    }
                    if i == 0 || matches!(bare[i - 1], b'(' | b'[' | b'{' | b'}' | b',' | b';') {
                        return None;
                    }
                    i = space_start(bare, i);
                    word = word_before(i);
                }
                i = space_start(bare, i - word.len());
                if word == b"if" {
                    // (the offset of the if itself)
                    i = (i..bare.len().saturating_sub(1)).find(|&at| &bare[at..at + 2] == b"if")?;
                }
            }
            return Some(i);
        } else {
            let word = word_start(bare, i);
            if word == i || !ends_operand(code, bare, i) {
                return None;
            }
            i = word;
            // The rest of a number, 5.0e-2
            if bare[i].is_ascii_digit() && matches!(before_byte(bare, i), b'+' | b'-') {
                let mantissa = word_before(i - 1);
                let exponent =
                    matches!(mantissa.last(), Some(b'e' | b'E')) && mantissa[..mantissa.len() - 1].iter().all(u8::is_ascii_digit);
                if exponent {
                    i = word_start(bare, i - 1);
                }
            }
        }
        // What a . comes before is of the operand before it, or a number's
        // (a .. is a range's)
        let dot = space_start(bare, i);
        if before_byte(bare, dot) != b'.' || (dot >= 2 && bare[dot - 2] == b'.') {
            // The - of a number is part of it, where it subtracts from nothing
            let minus = bare.get(i).is_some_and(u8::is_ascii_digit)
                && before_byte(bare, i) == b'-'
                && !ends_operand(code, bare, space_start(bare, i - 1));
            return Some(if minus { i - 1 } else { i });
        }
        i = space_start(bare, dot - 1);
    }
}

/// The text on one line, or None where that could be read otherwise: a
/// block has statements, and a `(` on the next line starts one.
fn on_one_line(text: &str) -> Option<String> {
    let bare = without_quotes(text);
    if text.contains('\n') {
        let bytes = bare.as_bytes();
        let paren_next = (0..bytes.len()).any(|i| bytes[i] == b'\n' && bytes.get(skip_space(bytes, i)) == Some(&b'('));
        if bare.contains('{') || paren_next {
            return None;
        }
    }
    // A run of spaces outside a quoted literal that is closed becomes one
    let bytes = text.as_bytes();
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'"' || c == b'\'' {
            let mut j = i + 1;
            let closed = loop {
                match bytes.get(j) {
                    None => break false,
                    Some(&b) if b == c => break true,
                    Some(b'\\') if matches!(bytes.get(j + 1), None | Some(b'\n' | b'\r')) => break false,
                    Some(b'\\') => j += 2,
                    Some(_) => j += 1,
                }
            };
            if closed {
                out.push_str(&text[i..j + 1]);
                i = j + 1;
                continue;
            }
        }
        if is_space(c) {
            out.push(' ');
            i = skip_space(bytes, i);
        } else {
            let len = text[i..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&text[i..i + len]);
            i += len;
        }
    }
    Some(out)
}

/// A number type as it is written: whether it is a float, its letter, and
/// its bits.
fn number_type(name: &str) -> Option<(u8, f64)> {
    let letter = *name.as_bytes().first()?;
    if !matches!(letter, b'i' | b'u' | b'f') {
        return None;
    }
    let digits = &name[1..];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((letter, digits.parse().unwrap_or(f64::INFINITY)))
}

/// The least and the most of an integer type.
fn int_bounds(name: &str) -> Option<(BigInt, BigInt)> {
    let (letter, bits) = number_type(name)?;
    let bits = bits as u32;
    let known = match letter {
        b'i' => matches!(bits, 8 | 16 | 32 | 64),
        b'u' => matches!(bits, 8 | 16 | 32 | 64 | 128 | 256 | 512),
        _ => false,
    };
    if !known || name[1..].starts_with('0') {
        return None;
    }
    let one = BigInt::from(1);
    Some(if letter == b'i' { (-(&one << (bits - 1)), (&one << (bits - 1)) - 1) } else { (BigInt::from(0), (&one << bits) - 1) })
}

/// Whether a value of the one type is a value of the other as it is, or
/// widened.
fn assignable(to: &str, from: &str) -> bool {
    if to == from || (from == "f32" && to == "f64") {
        return true;
    }
    match (int_bounds(from), int_bounds(to)) {
        (Some((low, high)), Some((to_low, to_high))) => low >= to_low && high <= to_high,
        _ => false,
    }
}

/// Whether `op` ("" for an annotation) converts a value of the one type,
/// as it is written, to the other. Numbers only: what else a name is, the
/// parser does not know, and an annotation to it is not certain.
fn converts(from: &str, op: &str, to: &str) -> bool {
    let (Some((f, bits)), Some((t, to_bits))) = (number_type(from), number_type(to)) else {
        return !op.is_empty();
    };
    let (floating, to_float) = (f == b'f', t == b'f');
    match op {
        "to" => true,
        "within" => floating && !to_float && (to_bits == 32.0 || to_bits == 64.0),
        "asbits" => floating != to_float && bits == to_bits,
        "as" if floating == to_float => {
            if floating {
                bits <= to_bits
            } else {
                bits <= 32.0 || to_bits >= 64.0
            }
        }
        "" => assignable(to, from),
        _ => false,
    }
}

/// Whether a first conversion, or annotation, of a literal is one it takes:
/// `256:u8` is not. True of what is no literal.
fn literal_takes(operand: &str) -> bool {
    let bytes = operand.as_bytes();
    let Some(&first) = bytes.first() else { return true };
    if first == b'\'' || first == b'"' {
        // (a quote, then a colon: the literal is annotated)
        return !(0..bytes.len()).any(|i| matches!(bytes[i], b'\'' | b'"') && bytes.get(skip_space(bytes, i + 1)) == Some(&b':'));
    }
    if first != b'-' && !first.is_ascii_digit() {
        return true;
    }
    // The type the text ends with, the conversion before it, and the number
    let digits_from = bytes.iter().rposition(|b| !b.is_ascii_digit()).map_or(0, |at| at + 1);
    if digits_from == bytes.len() || digits_from == 0 || !matches!(bytes[digits_from - 1].to_ascii_lowercase(), b'i' | b'u' | b'f') {
        return false;
    }
    let ty = operand[digits_from - 1..].to_ascii_lowercase();
    let before_type = space_start(bytes, digits_from - 1);
    let lower = operand[..before_type].to_ascii_lowercase();
    let Some(op) = [":", "asbits", "within", "as", "to"].into_iter().find(|op| lower.ends_with(op)) else { return false };
    let number = &lower[..space_start(bytes, before_type - op.len())];
    let (negative, number) = match number.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, number),
    };
    let digits = |text: &str, radix: u32| text.bytes().take_while(|b| (*b as char).is_digit(radix)).count();
    let (radix, skip, whole) = match number.as_bytes() {
        [b'0', b'x', ..] if digits(&number[2..], 16) > 0 => (16, 2, digits(&number[2..], 16)),
        [b'0', b'b', ..] if digits(&number[2..], 2) > 0 => (2, 2, digits(&number[2..], 2)),
        _ => (10, 0, digits(number, 10)),
    };
    if whole == 0 {
        return false;
    }
    let fraction = &number[skip + whole..];
    if !fraction.is_empty() {
        let shaped =
            fraction.len() >= 2 && fraction.starts_with('.') && fraction.as_bytes()[1].is_ascii_digit() && !fraction.bytes().any(is_space);
        if !shaped {
            return false;
        }
        return if op == ":" { ty.starts_with('f') } else { converts("f64", op, &ty) };
    }
    let Some(mut value) = BigInt::parse_bytes(&number.as_bytes()[skip..skip + whole], radix) else { return false };
    if negative {
        value = -value;
    }
    let fits = |name: &str| int_bounds(name).is_some_and(|(low, high)| value >= low && value <= high);
    if op == ":" {
        return fits(&ty);
    }
    fits("i32") && converts("i32", op, &ty)
}

/// The conversion a text starts with: its operator ("" for an annotation)
/// and where the type after it starts.
fn conversion(text: &str) -> Option<(&'static str, usize)> {
    let bytes = text.as_bytes();
    let i = skip_space(bytes, 0);
    if bytes.get(i) == Some(&b':') {
        return Some(("", skip_space(bytes, i + 1)));
    }
    for op in ["as", "to", "asbits", "within"] {
        let after = i + op.len();
        if text[i..].starts_with(op) && bytes.get(after).is_some_and(|&b| is_space(b)) {
            return Some((op, skip_space(bytes, after)));
        }
    }
    None
}

/// The sentence for a second conversion or annotation, `here`, after an
/// operand that has one, `x to u32 as u8` or `x as u8:u32`: each takes one,
/// and the first goes in parentheses. It is written out where the operand
/// is certain, short and parses so. None where `before` ends with no
/// conversion.
fn second_conversion(code: &str, before: &str, here: &str) -> Option<String> {
    let bare = without_quotes(before);
    let bare = bare.as_bytes();
    let ty = type_start(bare, before.len())?;
    let at = space_start(bare, ty);
    let annotated = before_byte(bare, at) == b':';
    let word = word_start(bare, at);
    if !annotated && !matches!(&bare[word..at], b"as" | b"to" | b"asbits" | b"within") {
        return None;
    }
    let start = operand_start(code, bare, if annotated { at - 1 } else { word });
    // (let x: u32 as u8 declares x, and converts nothing)
    let prior = before[..start.unwrap_or(word)].trim_end();
    if annotated && (declared_thing(prior).is_some() || ends_word(prior, "comptime")) {
        return None;
    }
    // (nor does a field's, in a type: p: (x: u32 as u8))
    if let Some(start) = start {
        let name = first_name(&before[start..]);
        let named = !name.is_empty() && before.as_bytes().get(skip_space(before.as_bytes(), start + name.len())) == Some(&b':');
        if annotated && prior.ends_with(['(', ',']) && named {
            return None;
        }
    }
    let one = || Some(ONE_CONVERSION.to_string());
    let operand = match start {
        Some(start) if length(&before[start..]) <= 400 => on_one_line(&before[start..]),
        _ => None,
    };
    let Some(operand) = operand else { return one() };
    // (in (x:u16 as u8 as u32), x is the name of a field)
    let first = first_word(&operand);
    if first == "bool" || number_type(first).is_some() || !literal_takes(&operand) {
        return one();
    }
    // An annotated name in parentheses is a struct of a field of that name,
    // (x:u32): the name goes in parentheses of its own, ((x):u32)
    let mut write = operand.clone();
    let name = first_name(&operand);
    if annotated && !name.is_empty() && operand.as_bytes().get(skip_space(operand.as_bytes(), name.len())) == Some(&b':') {
        write = format!("({name}){}", &operand[name.len()..]);
    }
    let mut rest = here;
    let mut from = before[ty..].to_string();
    while let Some((op, type_at)) = conversion(rest) {
        let mut end = (type_at + 80).min(rest.len());
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let Some(to) = type_text(&rest[type_at..end]) else { return one() };
        if length(&write) > 80 || !converts(&from, op, to) {
            return one();
        }
        write = if op.is_empty() { format!("({write}):{to}") } else { format!("({write}) {op} {to}") };
        from = to.to_string();
        rest = &rest[type_at + to.len()..];
    }
    if length(&write) <= 80 && !write.contains('\n') && reads(&write, Part::Expr) {
        Some(format!("{ONE_CONVERSION}, {write}"))
    } else {
        one()
    }
}

/// The operand at `from` where it is simple and whole, so that a rewrite of
/// it is right: a name and its fields and indexes, with no space in it (`p`,
/// `ps[i].next`), followed by no other suffix, word or quote: a `.` or a `[`
/// goes on on the next line too.
fn simple_operand(code: &str, from: usize) -> Option<&str> {
    let text = code.get(from..)?;
    let bytes = text.as_bytes();
    let name = first_lower(text);
    if name.is_empty() || is_keyword(name) {
        return None;
    }
    let mut end = name.len();
    loop {
        // (the name of a field, or an index that is a name or a number)
        let word = if matches!(bytes.get(end), Some(b'.' | b'[')) { first_word(&text[end + 1..]).len() } else { 0 };
        if bytes.get(end) == Some(&b'.') && word > 0 {
            end += 1 + word;
        } else if bytes.get(end) == Some(&b'[') && word > 0 && bytes.get(end + 1 + word) == Some(&b']') {
            end += word + 2;
        } else {
            break;
        }
    }
    let goes_on = matches!(bytes.get(skip_space(bytes, end)), Some(b'.' | b'['))
        || bytes.get(skip_blanks(bytes, end)).is_some_and(|&b| matches!(b, b'(' | b'[' | b'"' | b'\'') || is_word(b));
    (!goes_on).then(|| &text[..end])
}

/// The value of an assignment, from the text after its operator: the rest
/// of the line where that is an expression (or is one and the `}` of its
/// block), and `…` where it is not.
fn assigned_value(rest: &str) -> &str {
    let line = rest.split('\n').next().unwrap_or("").trim();
    let unbraced = line.trim_end_matches('}');
    let unbraced = if unbraced.len() < line.len() { unbraced.trim_end() } else { line };
    for text in [line, unbraced] {
        if !text.is_empty() && length(text) <= 40 && reads(text, Part::Expr) {
            return text;
        }
    }
    "…"
}

/// The parts of a parenthesized list, at its top level; None where the text
/// is no list in parentheses.
fn list_parts(text: &str) -> Option<Vec<&str>> {
    if text.len() < 2 || !text.starts_with('(') || !text.ends_with(')') {
        return None;
    }
    let bytes = text.as_bytes();
    let mut parts = Vec::new();
    let mut depth = 0i64;
    let mut start = 1;
    for (i, &c) in bytes.iter().enumerate().take(bytes.len() - 1).skip(1) {
        if matches!(c, b'(' | b'[' | b'{') {
            depth += 1;
        } else if matches!(c, b')' | b']' | b'}') {
            depth -= 1;
            if depth < 0 {
                return None;
            }
        } else if c == b',' && depth == 0 {
            parts.push(text[start..i].trim());
            start = i + 1;
        }
    }
    parts.push(text[start..text.len() - 1].trim());
    (depth == 0).then_some(parts)
}

/// What reaches the place a target names, and the accesses after it:
/// `view(F, p)[..n]` is `view(F, p)` and `[..n]`. The accesses are empty
/// where the target is a value of its own (`5`, `f()`, `a + b`).
fn place_base(target: &str) -> (&str, &str) {
    let bytes = target.as_bytes();
    let mut end = target.len();
    loop {
        // A member: . and a name, a number or *
        let name = if before_byte(bytes, end) == b'*' { end - 1 } else { word_start(bytes, end) };
        let dot = space_start(bytes, name);
        if name < end && before_byte(bytes, dot) == b'.' {
            end = dot - 1;
            continue;
        }
        if before_byte(bytes, end) != b']' {
            break;
        }
        let mut depth = 0;
        let mut open = None;
        for i in (0..end).rev() {
            if bytes[i] == b']' {
                depth += 1;
            } else if bytes[i] == b'[' {
                depth -= 1;
                if depth == 0 {
                    open = Some(i);
                    break;
                }
            }
        }
        // [..] after a ] or a name is an access; a [ that starts the target is an array
        match open {
            Some(i) if i > 0 => end = i,
            _ => break,
        }
    }
    (target[..end].trim_end(), target[end..].trim())
}

/// The names (words that start with a letter or `_`) a text writes.
fn names_in(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut names = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if starts_name(bytes[i]) {
            let name = first_word(&text[i..]);
            names.push(name);
            i += name.len();
        } else {
            i += 1;
        }
    }
    names
}

/// A maker of names that no name the source writes has, nor one made
/// before: a let of one would declare it again or hide it.
struct FreshNames {
    written: Vec<String>,
}

impl FreshNames {
    fn new(texts: &[&str]) -> FreshNames {
        FreshNames { written: names_in(&texts.join(" ")).into_iter().map(str::to_string).collect() }
    }

    fn make(&mut self, base: &str) -> String {
        let first = if base.bytes().next().is_some_and(|b| b.is_ascii_digit()) || is_keyword(base) {
            format!("v_{base}")
        } else {
            base.to_string()
        };
        let mut name = first.clone();
        let mut n = 2;
        while self.written.contains(&name) {
            name = format!("{first}{n}");
            n += 1;
        }
        self.written.push(name.clone());
        name
    }
}

/// `a`, `a and b`, `a, b and c`
fn and(texts: &[String]) -> String {
    match texts {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// A name for the value of a place: `a.owner` is `a_owner`.
fn place_name(fresh: &mut FreshNames, part: &str) -> String {
    let mut base = String::new();
    let mut gap = false;
    for c in part.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            if gap {
                base.push('_');
                gap = false;
            }
            base.push(c);
        } else {
            gap = true;
        }
    }
    let base = base.trim_matches('_').to_ascii_lowercase();
    fresh.make(if base.is_empty() { "v" } else { &base })
}

/// Each place of a pattern with the part of the value that goes to it,
/// where the value is a list of the pattern's shape.
fn flat<'a>(place: &'a str, value: Option<&'a str>) -> Option<Vec<(&'a str, &'a str)>> {
    let places = match list_parts(place) {
        Some(places) if places.len() >= 2 => places,
        _ => return Some(vec![(place, value.unwrap_or(""))]),
    };
    let values = list_parts(value?)?;
    if values.len() != places.len() {
        return None;
    }
    let mut out = Vec::new();
    for (place, value) in places.into_iter().zip(values) {
        out.extend(flat(place, Some(value))?);
    }
    Some(out)
}

/// Whether a value reads what an assignment to the names may change: a
/// field, an element or a call, or one of the names.
fn reads_assigned(value: &str, assigned: &[&str]) -> bool {
    // Its quoted literals and its numbers left out
    let bytes = value.as_bytes();
    let mut bare = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'"' || c == b'\'' {
            let mut j = i + 1;
            let closed = loop {
                match bytes.get(j) {
                    None => break false,
                    Some(&b) if b == c => break true,
                    Some(b'\\') if matches!(bytes.get(j + 1), None | Some(b'\n' | b'\r')) => break false,
                    Some(b'\\') => j += 2,
                    Some(_) => j += 1,
                }
            };
            if closed {
                i = j + 1;
                continue;
            }
        }
        if c.is_ascii_digit() && !is_word(before_byte(bytes, i)) {
            i += 1;
            loop {
                if matches!(bytes.get(i), Some(b'e' | b'E')) && matches!(bytes.get(i + 1), Some(b'+' | b'-')) {
                    i += 2;
                } else if bytes.get(i).is_some_and(|&b| is_word(b) || b == b'.') {
                    i += 1;
                } else {
                    break;
                }
            }
            continue;
        }
        let len = value[i..].chars().next().map_or(1, char::len_utf8);
        bare.push_str(&value[i..i + len]);
        i += len;
    }
    bare.contains(['.', '[', '(']) || names_in(&bare).iter().any(|name| assigned.contains(name))
}

/// Why a target that does not start with a name is no place, and what to
/// write: a pattern of places assigns variables only; a place reached
/// through a value is reached through a binding of it; a value alone is
/// none.
fn place_problem(target: &str, op: &str, value: &str, code: &str) -> String {
    let parts = list_parts(target).filter(|parts| parts.len() > 1);
    if let Some(parts) = parts {
        let values = if value.starts_with('(') { list_parts(value) } else { None };
        if !op.is_empty() {
            let each = match values {
                Some(values) if values.len() == parts.len() => {
                    let sets: Vec<String> = parts.iter().zip(&values).map(|(part, value)| format!("'{part} {op}= {value}'")).collect();
                    format!(": {}", and(&sets))
                }
                _ => String::new(),
            };
            return format!("a tuple pattern takes only '=', and assigns variables only: apply '{op}=' to each place separately{each}");
        }
        let mut fresh = FreshNames::new(&[code, target, value]);
        // Where the value is a list of the parts, each part goes to its
        // place: directly where its value reads nothing the assignment may
        // change (a literal, a variable not assigned), through a binding
        // where it does
        let pairs = if value == "…" { None } else { flat(target, Some(value)) };
        if let Some(pairs) = pairs {
            let assigned = names_in(target);
            let mut bound: Vec<(&str, &str, String)> = Vec::new();
            for &(place, value) in &pairs {
                if reads_assigned(value, &assigned) {
                    bound.push((place, value, place_name(&mut fresh, place)));
                }
            }
            let binding = match bound.as_slice() {
                [] => String::new(),
                [(_, value, name)] => format!("'let {name} = {value}', then "),
                _ => {
                    let names: Vec<&str> = bound.iter().map(|b| b.2.as_str()).collect();
                    let values: Vec<&str> = bound.iter().map(|b| b.1).collect();
                    format!("'let ({}) = ({})', then ", names.join(", "), values.join(", "))
                }
            };
            let sets: Vec<String> = pairs
                .iter()
                .map(|&(place, value)| {
                    let from = bound.iter().find(|b| b.0 == place).map_or(value, |b| b.2.as_str());
                    format!("'{place} = {from}'")
                })
                .collect();
            return format!("a pattern assigns variables only, not fields or elements: write {binding}{}", and(&sets));
        }
        // Otherwise a binding of the same shape, a name for each place
        fn shape(place: &str, fresh: &mut FreshNames, sets: &mut Vec<String>) -> String {
            match list_parts(place) {
                Some(places) if places.len() > 1 => {
                    let inner: Vec<String> = places.into_iter().map(|p| shape(p, fresh, sets)).collect();
                    format!("({})", inner.join(", "))
                }
                _ => {
                    let name = place_name(fresh, place);
                    sets.push(format!("'{place} = {name}'"));
                    name
                }
            }
        }
        let mut sets = Vec::new();
        let pattern = shape(target, &mut fresh, &mut sets);
        return format!("a pattern assigns variables only, not fields or elements: write 'let {pattern} = {value}', then {}", and(&sets));
    }
    let (base, accesses) = place_base(target);
    if accesses.is_empty() {
        let shown = if length(target) <= 40 { format!("'{target}'") } else { "this".to_string() };
        return format!("{shown} is a value, not a place: a place is a variable, or a field, element or .* reached from one");
    }
    let inner = match list_parts(base) {
        Some(parts) if parts.len() == 1 => base[1..base.len() - 1].trim(),
        _ => base,
    };
    let callee = first_lower(inner);
    let called = !callee.is_empty() && inner.as_bytes().get(skip_space(inner.as_bytes(), callee.len())) == Some(&b'(');
    let shown = if length(inner) <= 40 {
        inner.to_string()
    } else if called {
        format!("{callee}(…)")
    } else {
        "…".to_string()
    };
    let v = FreshNames::new(&[code, target, value]).make("v");
    // A cast to a const address reaches memory nothing is written through
    let bound = match address_cast(&shown) {
        Some(cast) if !cast.mutable => {
            let (word, mark) = (&shown[cast.at..cast.at + 2], &shown[cast.mark..cast.end]);
            format!("{}{word} {mark}mut {}", &shown[..cast.at], &shown[cast.end..])
        }
        _ => shown.clone(),
    };
    let fix = format!("'let {v} = {bound}', then '{v}{accesses} {op}= {value}'");
    // A view, a cast to an address or a .* reaches memory; a call's result
    // may be a struct of its own, which no assignment changes
    let view = starts_word(inner, "view") && inner.as_bytes().get(skip_space(inner.as_bytes(), 4)) == Some(&b'(');
    if view || address_cast(inner).is_some() || accesses.starts_with(".*") {
        format!("a place being assigned starts with a name: bind what it is reached through first, {fix}")
    } else {
        format!("a place being assigned starts with a name: where {shown} gives a pointer, bind it first, {fix}")
    }
}

/// A cast to an address in a text, `as [*]`, `to *` or `as []`: where its
/// word is, where its `[*]`, `*` or `[]` starts and ends, and whether `mut`
/// follows it.
struct AddressCast {
    at: usize,
    mark: usize,
    end: usize,
    mutable: bool,
}

/// The first cast to a const address in a text, or else the first to a
/// writable one.
fn address_cast(text: &str) -> Option<AddressCast> {
    let bytes = text.as_bytes();
    let mut found = None;
    for i in 0..bytes.len() {
        if !is_word(bytes[i]) || (i > 0 && is_word(bytes[i - 1])) || !matches!(first_word(&text[i..]), "as" | "to") {
            continue;
        }
        let at = skip_space(bytes, i + 2);
        if at == i + 2 {
            continue;
        }
        let Some(mark) = ["[*]", "*", "[]"].into_iter().find(|mark| text[at..].starts_with(mark)) else { continue };
        let end = at + mark.len();
        let rest = &text[skip_space(bytes, end)..];
        let mutable = starts_word(rest, "mut");
        // (the first that is to a const address is the one rewritten)
        if !mutable {
            return Some(AddressCast { at: i, mark: at, end, mutable });
        }
        found.get_or_insert(AddressCast { at: i, mark: at, end, mutable });
    }
    found
}

/// The sentence for stars before an operand: its rewrite where the operand
/// is simple, and the advice alone where it is not. An element's index may
/// have to be checked before what it points to is read.
fn dereference(stars: &str, operand: Option<&str>) -> String {
    match operand {
        None => "a * before a value is no dereference: write '.*' after the pointer".to_string(),
        Some(operand) if operand.contains('[') => format!(
            "'{stars}{operand}' is no dereference: write '.*' after the pointer; an element of a slice or a fixed array whose index is not \
             known to be in range is taken with if let first"
        ),
        Some(operand) => format!("'{stars}{operand}' is no dereference: write '{operand}{}'", ".*".repeat(stars.len())),
    }
}

// ----------------------------------------------------- what is declared

/// The text before the `(` that `before` is inside of, or None outside one.
fn opener(before: &str) -> Option<&str> {
    let bare = without_quotes(before);
    let bare = bare.as_bytes();
    let mut depth = 0;
    for i in (0..bare.len()).rev() {
        if bare[i] == b')' {
            depth += 1;
        } else if bare[i] == b'(' {
            if depth == 0 {
                return Some(before[..i].trim_end());
            }
            depth -= 1;
        }
    }
    None
}

/// Whether a text ends with `func`, or with `func` and a name.
fn ends_func(text: &str) -> bool {
    if ends_word(text, "func") {
        return true;
    }
    let name = last_word(text);
    let before = &text[..text.len() - name.len()];
    name.bytes().next().is_some_and(starts_name)
        && before.ends_with(|c: char| c.is_ascii() && is_space(c as u8))
        && ends_word(before.trim_end(), "func")
}

/// Whether a text ends with `for`, a name and a comma: `for i,`
fn ends_for_index(text: &str) -> bool {
    let Some(rest) = text.strip_suffix(',') else { return false };
    let rest = &rest[..space_start(rest.as_bytes(), rest.len())];
    let name = last_word(rest);
    let before = &rest[..rest.len() - name.len()];
    name.bytes().next().is_some_and(starts_lower)
        && before.ends_with(|c: char| c.is_ascii() && is_space(c as u8))
        && ends_word(&before[..space_start(before.as_bytes(), before.len())], "for")
}

/// Whether a text ends with the word at the start of a line, a capitalised
/// name after it and then `tail`: `type Point =`, `enum Shape {`
fn ends_declaration(text: &str, word: &str, tail: u8) -> bool {
    let bytes = text.as_bytes();
    if bytes.last() != Some(&tail) {
        return false;
    }
    let name_end = space_start(bytes, bytes.len() - 1);
    let name = word_start(bytes, name_end);
    if name == name_end || !bytes[name].is_ascii_uppercase() {
        return false;
    }
    let word_end = space_start(bytes, name);
    if word_end == name || !ends_word(&text[..word_end], word) {
        return false;
    }
    // Only spaces between the word and the start of its line
    let start = word_end - word.len();
    let line = space_start(bytes, start);
    line == 0 || bytes[line..start].contains(&b'\n')
}

/// What a name declared at the end of `before` would name, from what comes
/// before it: a function, a variable, a parameter, ...; None where it is no
/// declaration (an argument, a tuple).
fn declared_thing(before: &str) -> Option<&'static str> {
    if ends_word(before, "func") {
        return Some("function");
    }
    if ends_word(before, "let") || ends_word(before, "global") || ends_word(before, "for") || ends_for_index(before) {
        return Some("variable");
    }
    if ends_word(before, "def") {
        return Some("def");
    }
    if ends_word(before, "data") {
        return Some("data block");
    }
    if !before.ends_with(['(', ',']) {
        return None;
    }
    // In parentheses: what they follow says what is declared in them
    let open = opener(before)?;
    if ends_func(open) {
        return Some("parameter");
    }
    if ends_word(open, "let") {
        return Some("variable");
    }
    let typed = ends_declaration(open, "type", b'=')
        || (ends_word(open, "extern") && ends_declaration(open[..open.len() - 6].trim_end(), "type", b'='));
    if typed || open.ends_with("->") {
        return Some("field");
    }
    // A variant's payload: enum Shape { Circle(r: f32) }
    let bytes = open.as_bytes();
    let variant = word_start(bytes, bytes.len());
    if variant < bytes.len()
        && bytes[variant].is_ascii_uppercase()
        && variant >= 2
        && (is_space(bytes[variant - 1]) || matches!(bytes[variant - 1], b'{' | b','))
    {
        for brace in (0..variant - 1).rev() {
            if bytes[brace] == b'}' {
                break;
            }
            if bytes[brace] == b'{' && ends_declaration(&open[..brace + 1], "enum", b'{') {
                return Some("field");
            }
        }
    }
    None
}

/// A snake_case name for a capitalised one (`N` is `n`, `BufLen`
/// `buf_len`), or None where that is a keyword (`Data`).
fn snake_name(name: &str) -> Option<String> {
    let bytes = name.as_bytes();
    let mut snake = String::new();
    let mut i = 0;
    while i < bytes.len() {
        snake.push(bytes[i].to_ascii_lowercase() as char);
        let lower = bytes[i].is_ascii_lowercase() || bytes[i].is_ascii_digit();
        if lower && bytes.get(i + 1).is_some_and(u8::is_ascii_uppercase) {
            snake.push('_');
            snake.push(bytes[i + 1].to_ascii_lowercase() as char);
            i += 1;
        }
        i += 1;
    }
    (!is_keyword(&snake)).then_some(snake)
}

/// Whether the `(` that `before` is inside of is a call's: it follows a
/// lower-case name that is no keyword (`f(`, `x.f(`), and starts no
/// function's parameters. A type is never called with a lower-case name.
fn in_call(before: &str) -> bool {
    let Some(open) = opener(before) else { return false };
    if ends_func(open) {
        return false;
    }
    let callee = last_word(open);
    callee.bytes().next().is_some_and(starts_lower) && !is_keyword(callee)
}

/// A new line can continue an expression, including a call's argument
/// list: a statement starts only inside a body, outside any open `(` or `[`
/// in it.
fn starts_statement(code: &str, at: usize) -> bool {
    let before = code[..at.min(code.len())].trim_end();
    if before.is_empty() || before.ends_with('{') {
        return true;
    }
    let last = before.as_bytes()[before.len() - 1];
    let ends_value = is_word(last) || matches!(last, b')' | b']' | b'}' | b'"' | b'\'') || before.ends_with(".*");
    if !ends_value || matches!(last_word(before), "return" | "when" | "if" | "while" | "defer" | "in") {
        return false;
    }
    let bytes = before.as_bytes();
    let mut stack = Vec::new();
    let mut skip = pieces(before).into_iter().peekable();
    let mut i = 0;
    while i < bytes.len() {
        if skip.peek().is_some_and(|piece| piece.start == i) {
            i = skip.next().map_or(i + 1, |piece| piece.end.max(i + 1));
            continue;
        }
        if matches!(bytes[i], b'(' | b'[' | b'{') {
            stack.push(bytes[i]);
        } else if matches!(bytes[i], b')' | b']' | b'}') {
            stack.pop();
        }
        i += 1;
    }
    stack.last() == Some(&b'{')
}

// ---------------------------------------- mistakes from other languages

/// Whether the keyword a text starts with is followed as a name would be:
/// by `:`, `=`, a bracket, a comma, a dot, `in`, or the end.
fn followed_as_name(here: &str) -> bool {
    let word = first_word(here);
    // (the `in` of `within` is read as one)
    if word.ends_with("in") && word.len() > 2 {
        return true;
    }
    let bytes = here.as_bytes();
    let next = skip_space(bytes, word.len());
    match bytes.get(next) {
        None => true,
        Some(b':' | b'=' | b'(' | b',' | b')' | b'.' | b'[' | b']' | b'}') => true,
        Some(_) => starts_word(&here[next..], "in"),
    }
}

/// The sentence for a syntax error at `pos` that is a mistake carried over
/// from another language (let mut, a capitalised or reserved name, a C
/// dereference, a function without a body, a Rust pattern), with the offset
/// it is about. Each looks at the text around `pos` only, comments left out.
/// `import "./lib" "stone"` at the end of the text, or with one declaration
/// on a line after it and the text ending on that line: the module and the
/// name, as written. The first import that the text ends so decides, and it
/// gives nothing where the declaration has the name, as an import's own does.
fn imported_alone(before: &str) -> Option<(&str, &str)> {
    let bytes = before.as_bytes();
    let mut from = 0;
    while let Some(found) = before[from..].find("import") {
        let at = from + found;
        from = at + 6;
        if at > 0 && is_word(bytes[at - 1]) {
            continue;
        }
        if let Some((module, name, declared)) = alone_from(before, from) {
            return (declared != Some(name)).then_some((module, name));
        }
    }
    None
}

/// What follows an `import`, where it is a source module, a name, and then
/// nothing or one declaration: the module, the name, and the name declared.
fn alone_from(before: &str, after: usize) -> Option<(&str, &str, Option<&str>)> {
    let bytes = before.as_bytes();
    let at = |index: usize| bytes.get(index).copied().unwrap_or(0);
    let word_end = |mut index: usize| {
        while is_word(at(index)) {
            index += 1;
        }
        index
    };
    // "./lib", "../lib" or "/lib"
    let open = skip_space(bytes, after);
    let dots = (open + 1..).take_while(|&index| at(index) == b'.').count();
    if open == after || at(open) != b'"' || dots > 2 || at(open + 1 + dots) != b'/' {
        return None;
    }
    let close = open + 1 + bytes[open + 1..].iter().position(|&b| b == b'"' || b == b'\n')?;
    if bytes[close] != b'"' {
        return None;
    }
    // "name"
    let quote = skip_space(bytes, close + 1);
    let end = word_end(quote + 1);
    if quote == close + 1 || at(quote) != b'"' || !at(quote + 1).is_ascii_alphabetic() || at(end) != b'"' {
        return None;
    }
    let (module, name) = (&before[open..=close], &before[quote + 1..end]);
    if end + 1 == bytes.len() {
        return Some((module, name, None));
    }
    // and on a line after it: func name, def name, global name, type Name
    let mut line = end + 1;
    while matches!(at(line), b' ' | b'\t') {
        line += 1;
    }
    if at(line) != b'\n' {
        return None;
    }
    let keyword = skip_space(bytes, line + 1);
    let rest = &before[keyword..];
    let length = ["func", "def", "global", "type"].iter().find(|word| rest.starts_with(**word))?.len();
    let declared = skip_space(bytes, keyword + length);
    let declared_end = word_end(declared);
    if declared == keyword + length || declared_end == declared || bytes[declared_end..].contains(&b'\n') {
        return None;
    }
    Some((module, name, Some(&before[declared..declared_end])))
}

fn common_mistake(source: &str, pos: usize, tried: &Tried) -> Option<Advice> {
    let code = without_comments(source);
    let code = code.as_str();
    let bytes = code.as_bytes();
    let here = &code[pos..];
    let here_bytes = here.as_bytes();
    let before = code[..pos].trim_end();

    // let mut x = 0, for mut i in n, let (mut a, b) = g(), func f(mut x: u32)
    // (let mut = 1 and for mut in xs give the name mut, a keyword's: below)
    if here.starts_with("mut") && here_bytes.get(3).is_some_and(|&b| is_space(b)) {
        let next = skip_space(here_bytes, 3);
        let named = here_bytes.get(next).is_some_and(|&b| is_word(b) || b == b'(') && !starts_word(&here[next..], "in");
        if named {
            if ends_word(before, "let") {
                return said(pos, "there is no 'let mut': every let can be assigned; remove 'mut'");
            }
            if ends_word(before, "for") || ends_for_index(before) {
                return said(
                    pos,
                    "a loop variable is read-only and takes no 'mut': remove it, and copy the variable into a let to change it",
                );
            }
            let thing = if starts_lower(here_bytes[next]) { declared_thing(before) } else { None };
            if let Some(thing @ ("variable" | "parameter")) = thing {
                return said(pos, format!("there is no 'mut' before a name: every {thing} can be assigned; remove 'mut'"));
            }
        }
    }

    // let &a = x, if let &a = &buf[i]. What is bound may not be one that can
    // be (the address of what is in registers), so no line is written out.
    if here.starts_with('&') && ends_word(before, "let") {
        let name_at = skip_space(here_bytes, 1);
        let name = first_lower(&here[name_at..]);
        let eq = skip_space(here_bytes, name_at + name.len());
        let assigned = !name.is_empty() && here_bytes.get(eq) == Some(&b'=') && !matches!(here_bytes.get(eq + 1), Some(b'=' | b'>'));
        if assigned {
            if is_keyword(name) {
                return said(pos, format!("a binding takes no &, and '{name}' is a keyword: remove the &, and choose another name"));
            }
            // Only if let binds the pointer itself: a let of an address that
            // may be out of range is an optional
            let address = here_bytes.get(skip_space(here_bytes, eq + 1)) == Some(&b'&');
            let conditional = {
                let lets = &before[..before.len() - 3];
                let spaced = space_start(lets.as_bytes(), lets.len());
                spaced < lets.len() && matches!(last_word(&lets[..spaced]), "if" | "elif")
            };
            let reads = address && conditional && name.as_bytes()[0].is_ascii_lowercase();
            let then = if reads { format!(", then '{name}.*' reads or writes what it points to") } else { String::new() };
            return said(pos, format!("a binding takes no &: remove the & before '{name}'{then}"));
        }
    }

    // (a : before anything but a type is one of another language's, if x as u8:)
    let converting = {
        let word = first_word(here);
        let typed = here.strip_prefix(':').is_some_and(|after| {
            let after = after.trim_start_matches([' ', '\t']).as_bytes();
            match after.first() {
                Some(b'i' | b'u' | b'f') if after.get(1).is_some_and(u8::is_ascii_digit) => true,
                Some(b'A'..=b'Z' | b'(' | b'*' | b'?' | b'[') => true,
                _ => after.starts_with(b"bool") && !after.get(4).is_some_and(|&b| is_word(b)),
            }
        });
        (matches!(word, "as" | "to" | "asbits" | "within") && here_bytes.get(word.len()).is_some_and(|&b| is_space(b))) || typed
    };
    if converting {
        if let Some(sentence) = second_conversion(code, before, here) {
            return said(pos, sentence);
        }
    }

    // A name imported alone, without its parentheses: the declaration on
    // the next line reads as its own
    if let Some((module, name)) = imported_alone(before) {
        return said(pos, format!("a name imported alone goes in parentheses: import {module} (\"{name}\")"));
    }

    // An import in a group names what it imports, "name" func name(...)
    let kind = first_word(here);
    if matches!(kind, "func" | "global") {
        let name_at = skip_space(here_bytes, kind.len());
        let name = first_name(&here[name_at..]);
        let imported = opener(before).is_some_and(|open| {
            // import "module" (
            let Some(rest) = open.strip_suffix('"') else { return false };
            let Some(quote) = rest.rfind('"') else { return false };
            let module = &rest[quote + 1..];
            let spaced = space_start(rest.as_bytes(), quote);
            !module.contains('\n') && spaced < quote && ends_word(&rest[..spaced], "import")
        });
        let line_start = matches!(code[..pos].trim_end_matches([' ', '\t']).as_bytes().last(), Some(b'(' | b'\n'));
        if name_at > kind.len() && !name.is_empty() && imported && line_start {
            if is_keyword(name) {
                return said(pos + name_at, format!("'{name}' is a keyword: choose another name"));
            }
            let rest = if kind == "func" { "(…)" } else { ": …" };
            return said(pos, format!("an import names what it imports: write '\"{name}\" {kind} {name}{rest}'"));
        }
    }

    // A keyword used as a name, including a field or a comptime parameter.
    // In a declaration, "func set()" names a function even though the
    // statement "set ..." has its own diagnostic.
    let keyword = first_word(here);
    if is_keyword(keyword) && followed_as_name(here) {
        // (and a named argument: copy(to: x))
        let argument =
            here_bytes.get(skip_space(here_bytes, keyword.len())) == Some(&b':') && before.ends_with(['(', ',']) && in_call(before);
        let name = declared_thing(before).is_some() || before.ends_with('.') || ends_word(before, "comptime") || argument;
        if name || (tried.name && removed_form(source, pos).is_none() && unsupported_function_syntax(source, pos, tried).is_none()) {
            return said(pos, format!("'{keyword}' is a keyword: choose another name"));
        }
    }

    // A capitalised name where a name is declared: let N = 5, (N: u32), for X in xs
    let mut capital: Option<(&str, usize, Option<&'static str>)> = None;
    let upper = first_word(here);
    if upper.bytes().next().is_some_and(|b| b.is_ascii_uppercase()) {
        let next = skip_space(here_bytes, upper.len());
        let follows =
            matches!(here_bytes.get(next), Some(b':' | b'=' | b',' | b')')) || (next > upper.len() && starts_word(&here[next..], "in"));
        if follows {
            capital = Some((upper, pos, declared_thing(before)));
        }
    }
    if capital.is_none_or(|c| c.2.is_none()) {
        // The name before the place, after a ( or a comma, with its colon or before one
        let colon = before.ends_with(':');
        let name_end = if colon { space_start(before.as_bytes(), before.len() - 1) } else { before.len() };
        let name_at = word_start(before.as_bytes(), name_end);
        let name = &before[name_at..name_end];
        let lead = space_start(before.as_bytes(), name_at);
        let listed = lead == 0 || matches!(before.as_bytes()[lead - 1], b'(' | b',');
        let class = matches!(first_word(here).to_ascii_lowercase().as_str(), "type" | "int" | "float" | "eq" | "ord");
        if name.bytes().next().is_some_and(|b| b.is_ascii_uppercase()) && listed && (if colon { !class } else { here.starts_with(':') }) {
            capital = Some((name, name_at, declared_thing(code[..name_at].trim_end())));
        }
    }
    if let Some((name, at, Some(thing))) = capital {
        let write = snake_name(name).map_or(String::new(), |lower| format!(": write '{lower}'"));
        return said(
            at,
            format!(
                "'{name}' starts with an upper-case letter, so it names a type; a {thing}'s name starts with a lower-case letter{write}"
            ),
        );
    }

    // *p = v at the start of a line, also after another statement, where the
    // line break was read as a multiplication and the parser stops at the =
    let line_start = bytes[..pos.max(1).min(bytes.len())].iter().rposition(|&b| b == b'\n').map_or(0, |at| at + 1);
    let star_at = skip_blanks(bytes, line_start);
    let stars = bytes[star_at.min(bytes.len())..].iter().take_while(|&&b| b == b'*').count();
    if stars > 0 {
        if let Some(operand) = simple_operand(code, star_at + stars) {
            let end = star_at + stars + operand.len();
            if let Some((assign, _)) = assignment(&code[end..], true) {
                if pos >= star_at && pos <= end + assign && starts_statement(code, star_at) {
                    return said(star_at, dereference(&code[star_at..star_at + stars], Some(operand)));
                }
            }
        }
    }

    // A compound operator may have been read up to its final =.
    if let Some((assign, written)) = assignment(here, false) {
        let start = line_start.max(before.rfind('{').map_or(0, |at| at + 1)).min(pos);
        let line = code[start..pos].trim_start();
        let at = pos - line.len();
        // (the longest operator the line ends with, not after a dot: p.* is a place)
        let op = ["<<<", ">>>", "<<", ">>", "-", "+", "*", "/", "%", "&", "|", "^"]
            .into_iter()
            .find(|op| line.ends_with(op) && before_byte(line.as_bytes(), line.len() - op.len()) != b'.')
            .unwrap_or("");
        let target = line[..line.len() - op.len()].trim_end();
        if !target.is_empty() && starts_statement(code, at) {
            let compound = if op.is_empty() { written } else { op };
            let value = assigned_value(&code[pos + assign..]);
            if !compound.is_empty() && target.starts_with('(') && reads(target, Part::Pattern) {
                // (b) += 1: a name in parentheses is a pattern of one
                let lone = target[1..].strip_suffix(')').unwrap_or("").trim();
                if !lone.is_empty() && first_lower(lone) == lone {
                    return said(
                        at,
                        format!("a name in parentheses is a pattern, which takes only '=': write '{lone} {compound}= {value}'"),
                    );
                }
                return said(at, format!("a tuple pattern takes only '=': apply '{compound}=' to each variable separately"));
            }
            if reads(target, Part::Postfix) && !reads(target, Part::LValue) {
                return said(at, place_problem(target, compound, value, code));
            }
        }
    }

    // *p where an operand was wanted; a ** b is no dereference
    if here.starts_with('*') && tried.operand {
        if before_byte(bytes, pos) == b'*' {
            return said(pos - 1, "there is no ** operator");
        }
        let stars = here_bytes.iter().take_while(|&&b| b == b'*').count();
        let name = first_lower(&here[stars..]);
        if !name.is_empty() && !is_keyword(name) {
            return said(pos, dereference(&here[..stars], simple_operand(code, pos + stars)));
        }
    }

    // f(*p): in a call's arguments, where a type can be too, the parser
    // reads *p as a pointer type and stops at p. Only a call's, and only a
    // name that is no type's: anywhere else it is a type.
    let arg_stars = before.bytes().rev().take_while(|&b| b == b'*').count();
    if arg_stars > 0 {
        let stars_at = before.len() - arg_stars;
        let lead = space_start(before.as_bytes(), stars_at);
        let argument = first_lower(here);
        let listed = lead > 0 && matches!(before.as_bytes()[lead - 1], b'(' | b',');
        let typed = argument == "bool" || number_type(argument).is_some();
        if listed && in_call(before) && !argument.is_empty() && !is_keyword(argument) && !typed {
            return said(stars_at, dereference(&before[stars_at..], simple_operand(code, pos)));
        }
    }

    // func sqrt(x: f64) -> f64, with no body: the parser stops on the next
    // line, at the end of the file, or at a ; after it (a C prototype)
    let line_ends = {
        let at = here_bytes.iter().position(|b| !matches!(b, b' ' | b'\t' | b'\r')).unwrap_or(here.len());
        matches!(here_bytes.get(at), None | Some(b'\n'))
    };
    if (tried.brace || tried.arrow) && (code[before.len()..pos].contains('\n') || line_ends || here.starts_with(';')) {
        if let Some(body) = bodyless(before) {
            if body.type_result {
                return said(before.len(), "a generic type needs a body: '=> T', the type it is");
            }
            let builtin = if !body.exported && BUILTIN_NAMES.contains(&body.name) {
                format!("; '{}' is a builtin, so no declaration is needed", body.name)
            } else {
                String::new()
            };
            return said(before.len(), format!("a function needs a body: '{{ ... }}' or '=> expr'{builtin}"));
        }
    }
    None
}

/// The assignment operator a text starts with, `=` or a compound one that
/// is no `==` or `=>`: its length and what it applies ("" for `=` alone).
/// After a place, spaces and tabs may come first, and no rotation is read.
fn assignment(text: &str, spaced: bool) -> Option<(usize, &str)> {
    let bytes = text.as_bytes();
    let start = if spaced { skip_blanks(bytes, 0) } else { 0 };
    let rest = &text[start..];
    let ops: &[&str] = if spaced { &["<<", ">>"] } else { &["<<<", ">>>", "<<", ">>"] };
    let singles = ["-", "+", "*", "/", "%", "&", "|", "^"];
    let op = ops.iter().chain(&singles).find(|op| rest.starts_with(**op) && rest[op.len()..].starts_with('=')).copied().unwrap_or("");
    let eq = start + op.len();
    if bytes.get(eq) != Some(&b'=') || matches!(bytes.get(eq + 1), Some(b'=' | b'>')) {
        return None;
    }
    Some((eq + 1, op))
}

/// A function whose signature ends a text, with no body.
struct Bodyless<'a> {
    /// "" for none
    name: &'a str,
    exported: bool,
    /// Its result is `type`: a generic type
    type_result: bool,
}

/// The function whose signature `before` (comments left out) ends with,
/// where it has no body; None where `before` ends with anything else.
fn bodyless(before: &str) -> Option<Bodyless<'_>> {
    let bytes = before.as_bytes();
    // The last line that starts with func, or export and func
    let mut last: Option<(usize, bool)> = None;
    let mut line = 0;
    let mut taken = 0;
    loop {
        if line >= taken {
            let mut i = skip_blanks(bytes, line);
            let mut exported = false;
            if starts_word(&before[i..], "export") {
                let mut after = skip_space(bytes, i + 6);
                if after > i + 6 && bytes.get(after) == Some(&b'"') {
                    // (its name)
                    let close = before[after + 1..].find(['"', '\n']).map(|at| after + 1 + at);
                    match close {
                        Some(close) if bytes[close] == b'"' && bytes.get(close + 1).is_some_and(|&b| is_space(b)) => {
                            after = skip_space(bytes, close + 1);
                        }
                        _ => after = i + 6,
                    }
                }
                if after > i + 6 {
                    exported = true;
                    i = after;
                }
            }
            if starts_word(&before[i..], "func") {
                last = Some((i + 4, exported));
                taken = i + 4;
            }
        }
        match before[line..].find('\n') {
            Some(at) => line += at + 1,
            None => break,
        }
    }
    let (start, exported) = last?;
    let signature = &before[start..];
    let sig = signature.as_bytes();
    // func name(x: T) -> R, or func name T -> R (a single unnamed parameter)
    let starts_type = |b: u8| starts_name(b) || matches!(b, b'(' | b'*' | b'[' | b'?');
    let name_at = skip_space(sig, 0);
    let word = first_name(&signature[name_at..]);
    let name = if word.is_empty() {
        if !sig.get(name_at).is_some_and(|&b| starts_type(b)) {
            return None;
        }
        ""
    } else if sig.get(skip_space(sig, name_at + word.len())).is_some_and(|&b| starts_type(b)) {
        word
    } else {
        // (the name as far as a letter of it is left to start a type)
        let end = (1..word.len()).rev().find(|&at| starts_name(word.as_bytes()[at])).unwrap_or(0);
        &word[..end]
    };
    if signature.contains(['{', '}', '=', ';']) {
        return None;
    }
    let mut depth = 0;
    for &c in sig {
        if c == b'(' {
            depth += 1;
        } else if c == b')' {
            depth -= 1;
            if depth < 0 {
                return None;
            }
        }
    }
    let ends = sig.last().is_some_and(|&b| is_word(b) || matches!(b, b')' | b']'));
    if depth != 0 || !ends || signature.trim() == name {
        return None;
    }
    let type_result = ends_word(signature, "type") && signature[..signature.len() - 4].trim_end().ends_with("->");
    Some(Bodyless { name, exported, type_result })
}

// ------------------------------------------------------- removed forms

/// The sentence for a syntax error at `pos` that is a form the language
/// had and no longer has, saying what is written instead.
fn removed_form(source: &str, pos: usize) -> Option<String> {
    let here = &source[pos..];
    let bytes = here.as_bytes();
    let before = source[..pos].trim_end();
    let after_space = |from: usize| bytes.get(skip_space(bytes, from)).copied();
    // let a, and def x
    let declares = |word: &str| {
        let name = last_word(before);
        let rest = &before[..before.len() - name.len()];
        let spaced = space_start(rest.as_bytes(), rest.len());
        name.bytes().next().is_some_and(starts_lower) && spaced < rest.len() && ends_word(&rest[..spaced], word)
    };
    if starts_word(here, "set") {
        return Some("set was removed: assign through a pattern, (a, b) = v, or to one variable, x = v".into());
    }
    if starts_word(here, "match") {
        return Some(
            "match was removed: write if, elif and else, and take an enum apart with if let and elif let, if let Rgb(r, g, b) = c { ... } elif \
             let Grey(v) = c { ... }"
                .into(),
        );
    }
    if here.starts_with(',') && declares("let") {
        return Some("a let takes several names in parentheses: let (a, b) = v".into());
    }
    if starts_word(here, "host") && before.ends_with('=') {
        return Some("host types (type X = host) were removed".into());
    }
    if matches!(first_word(here), "i128" | "i256" | "i512") {
        return Some(format!("{} was removed: the wide integers are unsigned, u128, u256 and u512", &here[..4]));
    }
    if here.starts_with("int(") || here.starts_with("float(") {
        let form = if here.starts_with("int") { "int(N)" } else { "float(N)" };
        return Some(format!("{form} was removed: the type of a constant is not written"));
    }
    if here.starts_with('_') && after_space(1) == Some(b']') && before.ends_with('[') {
        return Some("[_]T was removed: write the length, [3]T".into());
    }
    if (here.starts_with('?') || here.starts_with('#')) && after_space(1) == Some(b']') && before.ends_with('[') {
        return Some(format!("[{}]T was removed: store a sequence as a []T, its address and its length", &here[..1]));
    }
    if here.starts_with('!') {
        let next = skip_space(bytes, 1);
        if bytes.get(next) == Some(&b'*') || (bytes.get(next) == Some(&b'[') && after_space(next + 1) == Some(b'*')) {
            return Some("!*T was removed: address 0 is none, so a ?*T is one word, 0 for none: write ?*T".into());
        }
    }
    if here.starts_with('|') && before.ends_with(['-', '+', '*']) {
        return Some("saturating operators (+| -| *|) were removed: compute in a wider type and clamp with min and max".into());
    }
    if here.starts_with('`') {
        return Some("template literals were removed: write the pieces as a list, &[\"Hi \", name, \"!\"]".into());
    }
    if here.starts_with('{') && ends_word(before, "test") {
        return Some("a test needs a name: test \"what it checks\" { ... }".into());
    }
    if here.starts_with(':') && declares("def") {
        return Some("a def's type is written on its value: def x = 5:u32".into());
    }
    // (a size in any base: 0x10, 0b1)
    if bytes.first().is_some_and(u8::is_ascii_digit) {
        let size = last_word(before);
        let rest = &before[..before.len() - size.len()];
        let spaced = space_start(rest.as_bytes(), rest.len());
        if size.bytes().next().is_some_and(|b| b.is_ascii_digit()) && spaced < rest.len() && ends_word(&rest[..spaced], "memory") {
            return Some("memory takes one size, its pages at the start: memory 1".into());
        }
    }
    if starts_word(here, "data") && ends_word(before, "sizeof") {
        return Some("sizeof data was removed".into());
    }
    if here.starts_with("u{") && before.ends_with('\\') {
        // In single quotes a codepoint is one character, not its UTF-8 bytes
        let quoted = pieces(source).into_iter().find(|piece| {
            let open = piece.end == source.len() && !closes(source, piece);
            pos >= piece.start && (pos < piece.end || (open && pos == piece.end))
        });
        return Some(if quoted.is_some_and(|piece| source.as_bytes()[piece.start] == b'\'') {
            "\\u{...} escapes were removed: write the character itself, 'é', or its number".into()
        } else {
            "\\u{...} escapes were removed: write the UTF-8 bytes, \\xHH each".into()
        });
    }
    None
}

/// Whether a piece that reaches the end of the text is closed there.
fn closes(text: &str, piece: &Piece) -> bool {
    let bytes = text.as_bytes();
    if piece.comment {
        return bytes[piece.start + 1] == b'/' || text[piece.start + 2..].ends_with("*/");
    }
    // A quote of its kind that is no part of an escape
    let mut i = piece.start + 1;
    while i < bytes.len() && bytes[i] != bytes[piece.start] {
        i += if bytes[i] == b'\\' { 2 } else { 1 };
    }
    i < bytes.len()
}

// ------------------------------------- function syntax there is none of

/// Whether `before` ends where an if, elif, else or loop has its body:
/// going back over what is in parentheses, brackets and braces, the first
/// of these words that no block after it belongs to. What encloses the end,
/// and another `=>`, begins something else.
fn awaits_body(before: &str) -> bool {
    let bytes = before.as_bytes();
    // The brackets, the arrows and the words that begin a body, in order
    let mut tokens: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if matches!(c, b'(' | b')' | b'[' | b']' | b'{' | b'}') {
            tokens.push(c);
            i += 1;
        } else if c == b'=' && bytes.get(i + 1) == Some(&b'>') {
            tokens.push(b'=');
            i += 2;
        } else if is_word(c) {
            let word = first_word(&before[i..]);
            if matches!(word, "if" | "elif" | "else" | "while" | "for" | "loop") {
                tokens.push(b'w');
            }
            i += word.len();
        } else {
            i += 1;
        }
    }
    let mut depth = 0;
    let mut blocks = 0;
    for &token in tokens.iter().rev() {
        match token {
            b')' | b']' | b'}' => {
                if token == b'}' && depth == 0 {
                    blocks += 1;
                }
                depth += 1;
            }
            b'(' | b'[' | b'{' => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            _ if depth == 0 => {
                if token == b'=' {
                    return false;
                }
                if blocks == 0 {
                    return true;
                }
                blocks -= 1;
            }
            _ => {}
        }
    }
    false
}

/// Whether a text starts with a lambda's parameter list: `|x|`, `|a, b|`,
/// `|x: u32|`
fn bar_params(here: &str) -> bool {
    let bytes = here.as_bytes();
    if bytes.first() != Some(&b'|') {
        return false;
    }
    let mut i = 1;
    loop {
        i = skip_space(bytes, i);
        let name = first_lower(&here[i..]);
        if name.is_empty() {
            return false;
        }
        i += name.len();
        // Its type, as far as the next | or comma or the end of the line
        let colon = skip_space(bytes, i);
        if bytes.get(colon) == Some(&b':') {
            let spaced = skip_space(bytes, colon + 1);
            let end = (spaced..bytes.len()).find(|&at| matches!(bytes[at], b'|' | b',' | b'\n')).unwrap_or(bytes.len());
            if end > spaced {
                i = end;
            } else if spaced > colon + 1 && bytes[spaced - 1] != b'\n' {
                i = spaced;
            }
        }
        i = skip_space(bytes, i);
        match bytes.get(i) {
            Some(b',') => i += 1,
            Some(b'|') => return true,
            _ => return false,
        }
    }
}

/// Whether a line writes `fn` as a function is declared, at or before
/// `upto`: as its first word, or after `{`, `;`, `(` or a comma, with a
/// parameter list after it, or a name and one.
fn declares_with_fn(line: &str, upto: usize) -> bool {
    let bytes = line.as_bytes();
    (0..bytes.len().min(upto + 1)).any(|at| {
        if !bytes[at..].starts_with(b"fn") || (at > 0 && is_word(bytes[at - 1])) {
            return false;
        }
        let lead = space_start(bytes, at);
        if lead > 0 && !matches!(bytes[lead - 1], b'{' | b';' | b'(' | b',') {
            return false;
        }
        if bytes.get(at + 2) == Some(&b'(') {
            return true;
        }
        let name_at = skip_space(bytes, at + 2);
        let name = first_name(&line[name_at..]);
        name_at > at + 2 && !name.is_empty() && bytes.get(name_at + name.len()) == Some(&b'(')
    })
}

/// Whether a source declares a function named `fn`, which it may then call.
fn declares_fn(source: &str) -> bool {
    let bytes = source.as_bytes();
    source.match_indices("func").any(|(at, _)| {
        if at > 0 && is_word(bytes[at - 1]) {
            return false;
        }
        let name = skip_space(bytes, at + 4);
        name > at + 4 && source[name..].starts_with("fn") && bytes.get(skip_space(bytes, name + 2)) == Some(&b'(')
    })
}

/// Whether a text starts with `export`, a name in quotes or none, and
/// `func` or `inline func`.
fn exports_func(here: &str) -> bool {
    let bytes = here.as_bytes();
    if !here.starts_with("export") {
        return false;
    }
    let spaced = |from: usize| {
        let after = skip_space(bytes, from);
        (after > from).then_some(after)
    };
    let func = |from: usize| {
        let Some(mut i) = spaced(from) else { return false };
        if here[i..].starts_with("inline") {
            match spaced(i + 6) {
                Some(after) => i = after,
                None => return false,
            }
        }
        starts_word(&here[i..], "func")
    };
    if func(6) {
        return true;
    }
    // With its name: a string on one line
    let Some(quote) = spaced(6).filter(|&at| bytes[at..].first() == Some(&b'"')) else { return false };
    let mut i = quote + 1;
    loop {
        match bytes.get(i) {
            Some(b'"') => return func(i + 1),
            Some(b'\\') if !matches!(bytes.get(i + 1), None | Some(b'\n' | b'\r')) => i += 2,
            None | Some(b'\n' | b'\\') => return false,
            Some(_) => i += 1,
        }
    }
}

/// The sentence for a syntax error at `pos` that is function syntax the
/// language does not have: `fn`, a lambda in bars, `=>` as the body of an
/// if or a loop, a lambda with an arrow, `func` as a value, `export` in a
/// body. Each rule is on the text at or before `pos`.
fn unsupported_function_syntax(source: &str, pos: usize, tried: &Tried) -> Option<&'static str> {
    let bytes = source.as_bytes();
    let line_start = source[..pos].rfind('\n').map_or(0, |at| at + 1);
    let line_end = source[pos..].find('\n').map_or(source.len(), |at| pos + at);
    // fn twice(x: u32) ..., xs.any(fn(x) { ... }). Not in a file that
    // declares a function named fn, where fn(x) is a call of it.
    if declares_with_fn(&source[line_start..line_end], pos - line_start) && !declares_fn(source) {
        return Some(FN_IS_FUNC);
    }
    let here = &source[pos..];
    // |x| x > n, || true
    if !tried.arrow && (here.starts_with("||") || bar_params(here)) {
        return Some(NO_LAMBDAS);
    }
    if here.starts_with("=>") {
        // The body of an if, elif, else or loop is a block: if c => x
        if awaits_body(&without_quotes(&without_comments(source))[..pos]) {
            return Some(BODY_IS_BLOCK);
        }
        // (x) => ..., x => ...
        let before = source[..pos].trim_end();
        let word = last_word(before);
        let named = word.bytes().any(starts_name) && !word.as_bytes()[0].is_ascii_digit();
        if before.ends_with(')') || named {
            return Some(NO_LAMBDAS);
        }
    }
    // The > of -> where a - was read as a minus: (x: u32) -> u32 => ...
    if bytes.get(pos) == Some(&b'>') && before_byte(bytes, pos) == b'-' {
        return Some(NO_LAMBDAS);
    }
    // func where an expression is wanted
    if starts_word(here, "func") {
        return Some(FUNC_NOT_A_VALUE);
    }
    // export of a function inside a body or a test, where a } is expected
    if exports_func(here) && tried.close {
        return Some(EXPORT_IN_BODY);
    }
    None
}

// ---------------------------------------------------------------- nesting

/// Where the source first nests more than `MAX_NESTING` deep, as the parser
/// nests calls: a level for each open bracket, and for each prefix before
/// an operand that is still to come (`-`, `*`, `?`, `&`, `mut`, and `[]`,
/// `[*]`, `[4]` where no value stands before it). A run of prefixes ends at
/// its operand; one before a bracket lasts as long as the bracket does.
pub fn too_deep(source: &str) -> Option<usize> {
    let limit = MAX_NESTING as usize;
    let bytes = source.as_bytes();
    // For each open bracket: the levels outside it
    let mut open: Vec<usize> = Vec::new();
    let mut levels = 0;
    let mut run = 0;
    let mut after_operand = false;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
        } else if c == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i = source[i + 2..].find("*/").map_or(bytes.len(), |end| i + 2 + end + 2);
        } else if c == b'"' || c == b'\'' {
            i += 1;
            while i < bytes.len() && bytes[i] != c {
                i += if bytes[i] == b'\\' { 2 } else { 1 };
            }
            i += 1;
            run = 0;
            after_operand = true;
        } else if is_word(c) {
            let word = first_word(&source[i..]);
            if word == "mut" {
                run += 1;
                after_operand = false;
                if levels + run > limit {
                    return Some(i);
                }
            } else {
                run = 0;
                after_operand = true;
            }
            i += word.len();
        } else if c == b'[' && !after_operand && bracket_prefix(&bytes[i..]).is_some() {
            run += 1;
            if levels + run > limit {
                return Some(i);
            }
            i += bracket_prefix(&bytes[i..]).unwrap_or(1);
        } else if matches!(c, b'(' | b'{' | b'[') {
            open.push(levels);
            levels += run + 1;
            run = 0;
            after_operand = false;
            if levels > limit {
                return Some(i);
            }
            i += 1;
        } else if matches!(c, b')' | b']' | b'}') {
            levels = open.pop().unwrap_or(0);
            run = 0;
            after_operand = true;
            i += 1;
        } else if !after_operand && matches!(c, b'-' | b'~' | b'!' | b'&' | b'*' | b'?' | b'^') {
            run += 1;
            if levels + run > limit {
                return Some(i);
            }
            i += 1;
        } else {
            if !is_space(c) {
                run = 0;
                after_operand = false;
            }
            i += 1;
        }
    }
    None
}

/// The length of `[]`, `[*]`, `[4]`, `[!]` or `[?]` at the start of a text.
fn bracket_prefix(bytes: &[u8]) -> Option<usize> {
    let mut i = 1;
    if bytes.get(1) == Some(&b'*') {
        i = 2;
    } else {
        while i < 64 && bytes.get(i).is_some_and(|b| b.is_ascii_digit() || matches!(b, b'!' | b'?')) {
            i += 1;
        }
    }
    (i < 64 && bytes.get(i) == Some(&b']')).then_some(i + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::span::LineIndex;
    use crate::syntax::{parse, parse_rule, Rule};

    /// The line, the column and the sentence of the error a source gives.
    fn says(source: &str) -> (u32, u32, String) {
        said_of(source, Rule::Module)
    }

    fn said_of(source: &str, rule: Rule) -> (u32, u32, String) {
        let error = match parse_rule(source, rule) {
            Ok(_) => panic!("parsed: {source}"),
            Err(error) => error,
        };
        let (line, col) = LineIndex::new(source).line_col(source, error.span.start);
        (line, col, error.message)
    }

    /// Each source is refused at the line and column with the sentence.
    fn all_say(cases: &[(&str, u32, u32, &str)]) {
        for &(source, line, col, sentence) in cases {
            assert_eq!(says(source), (line, col, sentence.to_string()), "{source}");
        }
    }

    #[test]
    fn a_body_that_is_not_closed() {
        all_say(&[
            (
                "func a() -> u32 {\n  return 1\n\nexport func b() -> u32 => 1\n",
                4,
                1,
                "Expected \"}\": the body that starts at line 1 does not end before this declaration",
            ),
            (
                "func a() -> u32 {\n  let x = 1\n\nfunc b() -> u32 => 2\n",
                4,
                1,
                "Expected \"}\": the body that starts at line 1 does not end before this declaration",
            ),
        ]);
        // A brace in a string or a comment opens nothing
        assert!(says("func a() {\n  let s = \"{\"\n}\nfunc b() { // {\n}\nfunc c() => (\n").2.starts_with("Expected"));
    }

    #[test]
    fn a_let_or_a_global_without_a_value() {
        all_say(&[
            ("global g\n)", 1, 9, "a global needs a type or a value"),
            ("export global g\n]", 1, 16, "a global needs a type or a value"),
            ("func f() {\n  let x\n  )\n}", 2, 8, "a declaration needs a type or a value"),
        ]);
        // Alone on its line a let parses: the checker says what it needs
        assert!(parse("func f() {\n  let x\n}").is_ok());
    }

    #[test]
    fn mut_before_a_name() {
        all_say(&[
            ("func f() { let mut x: u32 }", 1, 16, "there is no 'let mut': every let can be assigned; remove 'mut'"),
            (
                "func f() {\n  for mut i in 10 { i += 1 }\n}",
                2,
                7,
                "a loop variable is read-only and takes no 'mut': remove it, and copy the variable into a let to change it",
            ),
            ("func f(x: u32, mut y: u32) {}", 1, 16, "there is no 'mut' before a name: every parameter can be assigned; remove 'mut'"),
            (
                "func f() {\n  let (mut a, b) = g()\n}",
                2,
                8,
                "there is no 'mut' before a name: every variable can be assigned; remove 'mut'",
            ),
        ]);
    }

    #[test]
    fn an_address_in_a_binding() {
        all_say(&[
            ("func f(x: *u32) { let &a = x }", 1, 23, "a binding takes no &: remove the & before 'a'"),
            ("func f(p: *u8) {\n  let &_p = p\n}", 2, 7, "a binding takes no &: remove the & before '_p'"),
            (
                "func f(p: *u8) {\n  let &data = p\n}",
                2,
                7,
                "a binding takes no &, and 'data' is a keyword: remove the &, and choose another name",
            ),
        ]);
    }

    #[test]
    fn a_second_conversion() {
        all_say(&[
            ("func f() -> u32 => 256:u8:u32", 1, 26, "a value takes one conversion: write the first in parentheses"),
            ("func f(x: u16) -> u32 => x:u16:u32", 1, 31, "a value takes one conversion: write the first in parentheses, ((x):u16):u32"),
            ("def d = -1:i32 as u32", 1, 16, "a value takes one conversion: write the first in parentheses, (-1:i32) as u32"),
        ]);
    }

    #[test]
    fn names_that_are_keywords_or_capitalised() {
        all_say(&[
            ("func as() {}", 1, 6, "'as' is a keyword: choose another name"),
            ("func to() {}", 1, 6, "'to' is a keyword: choose another name"),
            (
                "func g(N: Foo) {}",
                1,
                8,
                "'N' starts with an upper-case letter, so it names a type; a parameter's name starts with a lower-case letter: write 'n'",
            ),
            (
                "global MAX_LEN: u32 = 5",
                1,
                8,
                "'MAX_LEN' starts with an upper-case letter, so it names a type; a variable's name starts with a lower-case letter: write 'max_len'",
            ),
            ("import \"env\" (\n  \"a\" func a()\n  func now() -> f64\n)", 3, 3, "an import names what it imports: write '\"now\" func now(…)'"),
        ]);
    }

    #[test]
    fn a_star_before_a_pointer() {
        all_say(&[
            ("func f(x: u32) {\n  g(x,\n    *p)\n}", 3, 5, "'*p' is no dereference: write 'p.*'"),
            ("func f(p: **u32) {\n  g()\n  **p = 5\n}", 3, 3, "'**p' is no dereference: write 'p.*.*'"),
            (
                "func f(ptrs: []*u32, i: u32) -> u32 => 1 + *ptrs[i]",
                1,
                44,
                "'*ptrs[i]' is no dereference: write '.*' after the pointer; an element of a slice or a fixed array whose index is not known to be in \
                 range is taken with if let first",
            ),
            ("func f() -> u32 => *get(\")\")", 1, 20, "a * before a value is no dereference: write '.*' after the pointer"),
            ("func f(a: u32, b: u32) -> u32 => a ** b", 1, 36, "there is no ** operator"),
        ]);
    }

    #[test]
    fn a_target_that_is_no_place() {
        all_say(&[
            ("func f() { 5 = x }", 1, 12, "'5' is a value, not a place: a place is a variable, or a field, element or .* reached from one"),
            ("func f() { f() = 1 }", 1, 12, "'f()' is a value, not a place: a place is a variable, or a field, element or .* reached from one"),
            ("func f() { (b) += 1 }", 1, 12, "a name in parentheses is a pattern, which takes only '=': write 'b += 1'"),
            ("func f() { (a, b) += (1, 2) }", 1, 12, "a tuple pattern takes only '=': apply '+=' to each variable separately"),
            (
                "func f() { (a.x, b) += (1, 2) }",
                1,
                12,
                "a tuple pattern takes only '=', and assigns variables only: apply '+=' to each place separately: 'a.x += 1' and 'b += 2'",
            ),
            (
                "func f() {\n  (p.x, b, xs[i]) = (b, p.x, 0)\n}",
                2,
                3,
                "a pattern assigns variables only, not fields or elements: write 'let (p_x, b2) = (b, p.x)', then 'p.x = p_x', 'b = b2' and 'xs[i] = 0'",
            ),
            (
                "func f() { (a.owner, b.owner) = (b.owner, a.owner) }",
                1,
                12,
                "a pattern assigns variables only, not fields or elements: write 'let (a_owner, b_owner) = (b.owner, a.owner)', then 'a.owner = \
                 a_owner' and 'b.owner = b_owner'",
            ),
            (
                "func f() { f().* = 1 }",
                1,
                12,
                "a place being assigned starts with a name: bind what it is reached through first, 'let v = f()', then 'v.* = 1'",
            ),
            (
                "func f() { (q + 3)[..n] = 0 }",
                1,
                12,
                "a place being assigned starts with a name: where q + 3 gives a pointer, bind it first, 'let v = q + 3', then 'v[..n] = 0'",
            ),
        ]);
    }

    #[test]
    fn a_function_without_a_body() {
        all_say(&[
            ("func f() -> u32 // result.\nfunc g() {}", 1, 16, "a function needs a body: '{ ... }' or '=> expr'"),
            (
                "func sqrt(x: f64) -> f64;\nfunc g() {}",
                1,
                25,
                "a function needs a body: '{ ... }' or '=> expr'; 'sqrt' is a builtin, so no declaration is needed",
            ),
            ("func Vec(comptime T: type) -> type\nfunc g() {}", 1, 35, "a generic type needs a body: '=> T', the type it is"),
        ]);
    }

    #[test]
    fn function_syntax_of_other_languages() {
        all_say(&[
            ("fn twice(x: u32) -> u32 { x * 2 }", 1, 1, FN_IS_FUNC),
            ("func f(xs: []u32) -> bool => xs.any(|| true)", 1, 37, NO_LAMBDAS),
            ("export func dbl(x: u32 -> u32 => x * 2\n", 1, 31, NO_LAMBDAS),
            ("func f() {\n  loop => break\n}", 2, 8, BODY_IS_BLOCK),
            ("func f() -> u32 => func g() -> u32 => 1", 1, 20, FUNC_NOT_A_VALUE),
            ("test \"t\" {\n  export func g() { }\n}", 2, 3, EXPORT_IN_BODY),
        ]);
    }

    #[test]
    fn forms_that_were_removed() {
        all_say(&[
            ("func f() {\n  set a = 1\n}", 2, 3, "set was removed: assign through a pattern, (a, b) = v, or to one variable, x = v"),
            ("func f() {\n  let a, b = (1, 2)\n}", 2, 8, "a let takes several names in parentheses: let (a, b) = v"),
            ("type Canvas = host", 1, 15, "host types (type X = host) were removed"),
            ("func f(*i128) {}", 1, 9, "i128 was removed: the wide integers are unsigned, u128, u256 and u512"),
            ("func f(a: int(5)) -> u8 => 1", 1, 11, "int(N) was removed: the type of a constant is not written"),
            ("global g: float(1.5) = 1.5", 1, 11, "float(N) was removed: the type of a constant is not written"),
            ("func f(p: *[_]u8) -> u8 => 1", 1, 13, "[_]T was removed: write the length, [3]T"),
            ("func f(p: *[?]u8) -> u8 => 1", 1, 13, "[?]T was removed: store a sequence as a []T, its address and its length"),
            ("func f(p: !*u8) -> u8 => 1", 1, 11, "!*T was removed: address 0 is none, so a ?*T is one word, 0 for none: write ?*T"),
            (
                "func f(a: u8) -> u8 => a +| 1",
                1,
                27,
                "saturating operators (+| -| *|) were removed: compute in a wider type and clamp with min and max",
            ),
            (
                "func f(a: []u8) -> [][]u8 => &`a${a}`",
                1,
                31,
                "template literals were removed: write the pieces as a list, &[\"Hi \", name, \"!\"]",
            ),
            ("test { assert true }", 1, 6, "a test needs a name: test \"what it checks\" { ... }"),
            ("def x: u32 = 5", 1, 6, "a def's type is written on its value: def x = 5:u32"),
            ("memory 1 2", 1, 10, "memory takes one size, its pages at the start: memory 1"),
            ("func f() -> u32 => sizeof data", 1, 27, "sizeof data was removed"),
            ("def c = '\\u{df}'", 1, 11, "\\u{...} escapes were removed: write the character itself, 'é', or its number"),
            ("data d = \"\\u{41}\"", 1, 12, "\\u{...} escapes were removed: write the UTF-8 bytes, \\xHH each"),
        ]);
        let (line, col, sentence) = says("func f(a: u32) {\n  match a {\n    _ => {}\n  }\n}");
        assert_eq!((line, col), (2, 3));
        assert!(sentence.starts_with("match was removed: write if, elif and else"));
    }

    #[test]
    fn literals_the_language_refuses() {
        all_say(&[
            ("def o = 0o17", 1, 9, "0o17 is no number: octal literals (0o) were removed: write the number in decimal or hex"),
            (
                "func dozen() -> u32 => 0d12",
                1,
                24,
                "0d12 is no number: dozenal literals (0d) were removed: write the number in decimal or hex",
            ),
            ("func rgb() -> u32 => 0x1g", 1, 22, "0x1g is no number: a hex literal is 0x and digits 0 to 9 and a to f"),
            ("func f() -> u32 => 2x3", 1, 20, "2x3 is no number: a number is digits, and a name cannot start with one"),
            ("def million = 1_000_000", 1, 15, "1_000_000 is no number: a number is digits, and a name cannot start with one"),
            (
                "func f(p: *[2x3]u8) -> u8 => 1",
                1,
                13,
                "2x3 is no number: packed arrays ([NxM]T) were removed: write nested arrays, [2][3]T",
            ),
            ("def big = 1e10", 1, 11, "1e10 is no number: a float has digits on both sides of its point: write 1.0e10"),
            ("func f() -> f64 => 1.0e309", 1, 20, "1.0e309 is no number: it is beyond the largest finite f64, about 1.8e308"),
            ("data d = b\"SGk=\"", 1, 10, "b\"SGk=\": base64 strings (b\"…\") were removed: write the bytes as a hex string, x\"…\""),
            (
                "data h = x\"de /* note */ ad\"",
                1,
                10,
                "x\"de /* note */ ad\" is no hex string: x\"…\" holds hex digits, two to a byte, and whitespace between bytes",
            ),
            ("import \"e\\xe2\\x82\" (\"g\" func g(x: u32))", 1, 8, "a module an import names is UTF-8 text: \\xe2 is no character of it"),
            ("import \"env\" \"b\\xff\" func g(x: u32)", 1, 14, "the name an import gives is UTF-8 text: \\xff is no character of it"),
            ("export \"a\\x80\" func f() -> u32 => 1", 1, 8, "an export's name is UTF-8 text: \\x80 is no character of it"),
        ]);
        let expr = |source: &str| said_of(source, Rule::Expr);
        assert_eq!(expr("[1e5, 2]"), (1, 2, "1e5 is no number: a float has digits on both sides of its point: write 1.0e5".to_string()));
        assert_eq!(
            expr("'ok'"),
            (
                1,
                1,
                "'ok' holds 2 characters: a single-quoted literal is one codepoint; write a string in double quotes, or one codepoint each"
                    .to_string()
            )
        );
        assert_eq!(expr("''"), (1, 1, "'' holds no character: write one between single quotes, or \"\" for an empty string".to_string()));
        // What does not parse says so before any literal in it is refused
        assert!(says("def a = 12a\ndef b = (").2.starts_with("Expected"));
    }

    #[test]
    fn mut_where_it_is_not_written() {
        all_say(&[
            ("func f(x: u8) -> u8 => mut x", 1, 24, "mut goes before a literal (an array, a string or a tuple), not before x"),
            (
                "func fill(s: []mut u8) -> u32 => s.len\nfunc f() -> u32 => mut \"ab\".fill()",
                2,
                20,
                "mut goes on the literal itself: write (mut \"ab\").fill()",
            ),
            ("func f(p: *[3]mut u8) { p[0] = 1 }", 1, 12, "[3]mut u8 is no type: mut is written after *, [] or [*], as in *mut [3]u8"),
        ]);
        assert!(parse("func f() -> []mut u8 => mut [1, 2]").is_ok());
    }

    #[test]
    fn nesting_has_a_limit() {
        let deep = |open: &str, close: &str, n: usize| format!("def x = {}1{}", open.repeat(n), close.repeat(n));
        assert!(parse(&deep("(", ")", 100)).is_ok());
        let (line, col, sentence) = says(&deep("(", ")", 200));
        assert_eq!((line, col), (1, 9 + 128));
        assert_eq!(sentence, "nested more than 128 deep: brackets, and prefixes such as -, * and [], nest 128 deep at most");
        assert_eq!(says(&deep("-", "", 200)).1, 9 + 128);
        // What the count of the text leaves out is deep for the parser at some depth
        let ifs = format!("def x = {} 1", "-if ".repeat(100_000));
        assert_eq!(
            says(&ifs),
            (1, 1, "nested too deeply to parse: brackets, and prefixes such as -, * and [], nest 128 deep at most".to_string())
        );
        assert_eq!(too_deep(&deep("[", "]", 100_000)), Some(8 + 128));
        // A bracket in a string or a comment nests nothing
        assert_eq!(too_deep(&format!("def s = \"{}\" // {}", "(".repeat(500), "[".repeat(500))), None);
    }

    #[test]
    fn where_the_generated_message_stands() {
        // The place is the character the grammar could not read
        let place = |source: &str| {
            let (line, col, sentence) = says(source);
            assert!(sentence.starts_with("Expected"), "{source}: {sentence}");
            (line, col)
        };
        assert_eq!(place("func f(a: u32, b: u32) -> u32 => a | | b"), (1, 37));
        assert_eq!(place("func a() -> u32 => 1 /* x\nfunc b() -> u32 => 2\n"), (1, 23));
        assert_eq!(place("func f() -> u32 {\n  let x = (1 +\n  return x\n}"), (3, 3));
        assert_eq!(place("data nul = \"a\\0b\""), (1, 15));
    }

    #[test]
    fn a_word_that_starts_with_a_shorter_one() {
        // A keyword that could stand there is read, and then refused
        all_say(&[
            ("defer", 1, 4, "Expected not an identChar"),
            ("func f(a: u32) -> u32 => a assert", 1, 30, "Expected not an identChar"),
            ("funcfunc g", 1, 5, FUNC_NOT_A_VALUE),
            ("defdef", 1, 4, "'def' is a keyword: choose another name"),
            ("func f(x: u32, c: boolset) {}", 1, 23, "set was removed: assign through a pattern, (a, b) = v, or to one variable, x = v"),
        ]);
        // The name of a number type is the type, whatever follows it
        assert_eq!(
            says("func f(p: *P) -> u8 => p.xs[2] to u32as  u8"),
            (1, 38, "a value takes one conversion: write the first in parentheses, (p.xs[2] to u32) as u8".to_string())
        );
        assert!(parse("func f() {\n  let a: u32u32 = 1\n}").is_ok());
        // A word that could not stand there is one word
        assert_eq!(says("func f() { g(1 format) }").1, 16);
        assert_eq!(says("func f() { g(1 total) }"), (1, 18, "Expected not an identChar".to_string()));
        // The x of a hex string is a name where a name is due
        assert_eq!((says("func f(x\"zz\") {}").0, says("func f(x\"zz\") {}").1), (1, 9));
    }

    #[test]
    fn a_number_as_far_as_it_is_read() {
        all_say(&[
            ("export memory 0b12", 1, 18, "memory takes one size, its pages at the start: memory 1"),
            ("def x = 4\u{e9}", 1, 9, "4\u{e9} is no number: a number is digits, and a name cannot start with one"),
        ]);
        assert!(parse("memory 1export\nmemory 2").is_ok());
        assert_eq!((says("memory 1.2").0, says("memory 1.2").1), (1, 9));
        assert_eq!((says("memory -").0, says("memory -").1), (1, 9));
        assert_eq!(says("func f(i: u32# 4) {}").1, 15);
    }

    #[test]
    fn a_reading_that_is_given_up() {
        // Arguments that do not read are no call: the ( starts a statement
        assert!(parse("func f() { g(p: *u32) }").is_ok());
        assert_eq!((says("func f() { g(_) }").0, says("func f() { g(_) }").1), (1, 17));
        assert!(parse("func f() { let x = [,] }").is_ok());
        assert!(parse("func Point -> Point => p").is_ok());
        assert!(parse("import \"./m\" \"Map\" func Map").is_ok());
        // mut before a value in parentheses, or a def that is a literal
        assert!(parse("def k = 5\nfunc g(a: u8) -> u8 => mut (a) + mut k").is_ok());
        let second = "mut goes before a literal (an array, a string or a tuple), not before mut";
        assert_eq!(says("data d = mut mut [1]"), (1, 10, format!("{second} [1]")));
        assert_eq!(says("def k = 5\ndata d = mut mut k"), (2, 10, format!("{second} k")));
        assert_eq!(
            says("def k = g()\nfunc g() -> u8 => mut k").2,
            "mut goes before a literal (an array, a string or a tuple), not before k"
        );
        // The index of a loop takes no &
        assert_eq!((says("func f() { for &i, c in a {} }").0, says("func f() { for &i, c in a {} }").1), (1, 18));
    }

    #[test]
    fn operators_read_by_their_first_character() {
        all_say(&[
            ("func f(a: u32) -> u32 => a | || a", 1, 29, "Expected not \"|\""),
            ("func f(a: u32) -> u32 => a & &= a", 1, 29, "Expected not \"&\""),
            ("func f(s: P) {\n  (a:, b:) = = s\n}", 2, 13, "Expected not \"=\""),
            ("func f(s: P) {\n  (a, b: c) =\n  => s\n}", 2, 14, "Expected not \"=\""),
            ("func f() { if let Box(min:, max: break ) = s { } }", 1, 34, "'break' is a keyword: choose another name"),
        ]);
        let place = |source: &str| (says(source).0, says(source).1);
        assert_eq!(place("func f() { for &&x in v { } }"), (1, 17));
        assert_eq!(place("func f(a: u32, b: u32) -> bool => a !=!= b"), (1, 39));
        assert_eq!(place("func f(comptime T: int +=, x: T) {}"), (1, 25));
        assert_eq!(place("func f(p: ?*=P) {}"), (1, 13));
    }

    #[test]
    fn a_comment_after_break_ends_on_its_line() {
        all_say(&[
            ("func f() { loop { break /* a */ /* b\n } }", 1, 37, "Expected \"*/\""),
            ("func f() { loop a { break a /* b\n } }", 1, 33, "Expected \"*/\""),
            ("func f() { loop a { continue a /* b */ /* c", 1, 44, "Expected \"*/\""),
        ]);
        assert!(parse("func f() { loop a { break /* b */ a /* c */ } }").is_ok());
    }

    #[test]
    fn a_name_imported_alone() {
        assert!(parse("import \"./a\" (\"x\" \"Vec\" \"y\")").is_ok());
        assert!(parse("import \"./a\" (\n  \"stone\" // one\n  \"cells\" /* two */ \"limit\" def most\n)").is_ok());
        assert!(parse("import \"./a\" (\"x\" func f(a: u32) \"y\" \"z\" global g: u32)").is_ok());
        // (a word that is a keyword only where the language reads one is a name)
        assert!(parse("import \"./a\" (\"test\" \"int\" \"u32\")").is_ok());
        all_say(&[
            // A string that is no name needs one
            (
                "import \"./a\" (\"x\" \"set\")",
                1,
                19,
                "\"set\" can't be a name here: give it one in its declaration, as in \"set\" def its_name",
            ),
            (
                "import \"env\" (\"a b\" \"tick\")",
                1,
                15,
                "\"a b\" can't be a name here: give it one in its declaration, as in \"a b\" def its_name",
            ),
            ("import \"./a\" (x\"zz\")", 1, 15, "x\"zz\" can't be a name here: give it one in its declaration, as in x\"zz\" def its_name"),
            // Only another source file says what a name alone is
            (
                "import \"env\" (\"log\" func log(x: i32) \"tick\")",
                1,
                38,
                "\"tick\" of the host needs its declaration, as in \"log\" func log(x: i32): only the host knows what it is",
            ),
            // Without the parentheses the next declaration reads as its own
            ("import \"./a\" \"stone\"", 1, 21, "a name imported alone goes in parentheses: import \"./a\" (\"stone\")"),
            ("import \"./a\" \"stone\"\nfunc f() {}", 2, 10, "a name imported alone goes in parentheses: import \"./a\" (\"stone\")"),
            ("import \"../a\" \"stone\"\n\n  def k = 5", 3, 9, "a name imported alone goes in parentheses: import \"../a\" (\"stone\")"),
            ("import \"./a\" \"x\" \"y\"", 1, 18, "a name imported alone goes in parentheses: import \"./a\" (\"x\")"),
        ]);
        // (an import with its declaration, and one of the host, say nothing of it)
        assert!(parse("import \"./a\" \"f\"\nfunc f(x: i32)\nfunc g() {}").is_ok());
        let place = |source: &str| (says(source).0, says(source).1);
        assert!(says("import \"./a\" \"f\"\nfunc f() {}").2.starts_with("Expected"));
        assert!(says("import \"env\" \"stone\"\nfunc f() {}").2.starts_with("Expected"));
        assert_eq!(place("import \"./a\" (\"x\" 5)"), (1, 19));
        assert_eq!(place("import \"./a\" (\"x\" \"k\" def)"), (1, 26));
        assert_eq!(place("import \"./a\" ()"), (1, 15));
    }

    #[test]
    fn mut_before_a_def() {
        let not_before = |what: &str| format!("mut goes before a literal (an array, a string or a tuple), not before {what}");
        // A def of another file, or a name that may be one, is left for the checker
        for read in [
            "import \"./a\" (\"stone\")\ndata hand = mut stone:u8",
            "import \"./a\" (\"stone\" def most)\ndata hand = mut -most",
            "import \"./a\" (\"stone\")\ndef two = f(stone)\ndata hand = mut two",
            "test \"t\" { data hand = mut stone:u8 }\nimport \"./a\" (\"stone\")",
            "import \"./a\" (\"stone\")\ntest \"t\" { data stone = [1] }\ndata hand = mut stone",
            // A def that is numbers alone is those numbers
            "test \"t\" { def k = 5\n test \"u\" { data d = mut k } }",
            "def k = 5\ndata d = mut -k",
            "def j = 5\ndef k = -j\ndata d = mut k",
            "def n = 2:u8\ndata cell = mut n",
            "def n = (2:u8)\ndata cell = mut n:u8",
            "def n =mut 2:u8\ndata cell = mut n",
            "def k = g()\ndata d = mut k(1)",
            "data d = mut -mut'a'",
            // (a name in a type of the value is a name of the value, and what a statement binds is none)
            "def x = 4\ndef n = 2:u32#x\ndata d = mut n",
            "def n = (if true { let x = 1\n 2 } else { 2 }, 1)\ndata d = mut n",
            "def n = (x: , y: 2)\ndata d = mut n",
        ] {
            assert!(parse(read).is_ok(), "{read}");
        }
        assert_eq!(says("data hand = mut stone:u8\nimport \"./a\" (\"stone\")"), (1, 13, not_before("stone:u8")));
        assert_eq!(says("import \"./a\" (\"stone\")\ndata hand = mut -stone:u8"), (2, 13, not_before("-stone:u8")));
        assert_eq!(
            says("import \"./a\" (\"stone\")\ntest \"t\" { data stone = [1]\n data hand = mut stone }"),
            (3, 14, not_before("stone"))
        );
        assert_eq!(says("test \"t\" { def k = 5 }\ndata d = mut k"), (2, 10, not_before("k")));
        assert_eq!(says("def k = 5:u8\ndata d = mut -k"), (2, 10, not_before("-k")));
        assert_eq!(says("def n = 2:u8\ndata cell = mut n:u8"), (2, 13, not_before("n:u8")));
        assert_eq!(says("def a = 5\ndef a = f()\ndata d = mut a"), (3, 10, not_before("a")));
        assert_eq!(says("def n = 2:u32#x\ndata d = mut n"), (2, 10, not_before("n")));
        assert_eq!(says("def n = (if true { for i in 3 { x = i } } else { 2 }, 1)\ndata d = mut n"), (2, 10, not_before("n")));
        // Called or reached, a def that is a literal is the literal meant
        assert_eq!(says("def k = 5\ndata d = mut k(1)"), (2, 10, "mut goes on the literal itself: write (mut k)(1)".to_string()));
        assert_eq!(says("def k = (1, 2)\ndata d = mut k.0"), (2, 10, "mut goes on the literal itself: write (mut k).0".to_string()));
        assert_eq!(says("def k = 5\ndata d = mut k(1):P"), (2, 10, not_before("k(1):P")));
        assert_eq!(says("def k = g()\ndata d = mut k.0"), (2, 10, not_before("k.0")));
    }

    #[test]
    fn the_defs_and_imports_are_looked_at_first() {
        let beyond = |number: &str| format!("{number} is no number: it is beyond the largest finite f64, about 1.8e308");
        assert_eq!(says("func f() -> f64 => 1.0e309\ndef k = 1.0e400"), (2, 9, beyond("1.0e400")));
        assert_eq!(says("func f() -> f64 => 1.0e309\nexport def k = 1.0e400"), (2, 16, beyond("1.0e400")));
        assert_eq!((says("func f() -> f64 => 1.0e309\nimport \"env\" (\"log\")").0), 2);
        assert_eq!((says("import \"env\" (\"log\")\ndef k = 1.0e400").0), 1);
        // What ends at a place comes before a literal that starts there
        assert_eq!(
            says("test \"t\" { def k = 5\n data d = mut k[3]12a }"),
            (2, 11, "mut goes on the literal itself: write (mut k)[3]".to_string())
        );
    }

    #[test]
    fn no_text_makes_the_advice_fail() {
        // Places inside characters of several bytes, and at each end
        let texts = ["ö", "*pö = 1", "func f() { *ö.x = 1 }", "let &é = é", "x as ö to é", "fn ö()", "(é, ö) += 1", "\"é", "'ö", "é:é:é"];
        let tried = Tried { eq: true, name: true, operand: true, brace: true, arrow: true, close: true };
        for text in texts {
            for at in 0..=text.len() + 1 {
                advise(text, at, &tried);
                advise(text, at, &Tried::default());
            }
            too_deep(text);
            let _ = parse(text);
        }
    }
}
