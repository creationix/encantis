//! A text as JavaScript has it, and a document of one.
//!
//! The server's offsets are UTF-16 code unit offsets, as LSP's positions and
//! the compiler's offsets are, and TypeScript indexes its strings by them. A
//! `Text` holds the code units, for what is written over `text[i]` and
//! `text.slice(a, b)`, and the same text as a `str`, for the compiler.
//!
//! `TextDocument` is the port of `vscode-languageserver-textdocument`
//! (1.0.12): a line ends at `\n`, `\r\n` or `\r`, and a position past a
//! line's end is at its end.

use std::rc::Rc;

use serde_json::Value;

#[derive(Clone, Debug)]
pub struct Text {
    pub str: Rc<str>,
    pub u: Rc<[u16]>,
}

impl PartialEq for Text {
    fn eq(&self, other: &Text) -> bool {
        Rc::ptr_eq(&self.u, &other.u) || self.u == other.u
    }
}

/// `[A-Za-z0-9_-]`
pub fn is_word(c: u16) -> bool {
    is_alnum(c) || c == b'_' as u16 || c == b'-' as u16
}

/// `[A-Za-z0-9]`
pub fn is_alnum(c: u16) -> bool {
    is_alpha(c) || is_digit(c)
}

/// `[A-Za-z]`
pub fn is_alpha(c: u16) -> bool {
    (c >= b'a' as u16 && c <= b'z' as u16) || (c >= b'A' as u16 && c <= b'Z' as u16)
}

/// `[A-Za-z_]`
pub fn is_name_start(c: u16) -> bool {
    is_alpha(c) || c == b'_' as u16
}

/// `[0-9]`
pub fn is_digit(c: u16) -> bool {
    c >= b'0' as u16 && c <= b'9' as u16
}

/// JavaScript's `\s`
pub fn is_space(c: u16) -> bool {
    matches!(c, 0x09..=0x0d | 0x20 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff)
}

/// The code units of a `str`
pub fn units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// The text of code units (`String.prototype.slice` of them)
pub fn string(u: &[u16]) -> String {
    String::from_utf16_lossy(u)
}

/// `String.prototype.trim` on code units
pub fn trim(u: &[u16]) -> &[u16] {
    trim_end(trim_start(u))
}

pub fn trim_start(mut u: &[u16]) -> &[u16] {
    while let Some((first, rest)) = u.split_first() {
        if !is_space(*first) {
            break;
        }
        u = rest;
    }
    u
}

pub fn trim_end(mut u: &[u16]) -> &[u16] {
    while let Some((last, rest)) = u.split_last() {
        if !is_space(*last) {
            break;
        }
        u = rest;
    }
    u
}

/// `haystack.indexOf(needle, from)` on code units
pub fn index_of(haystack: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if from > haystack.len() {
        return if needle.is_empty() { Some(haystack.len()) } else { None };
    }
    if needle.is_empty() {
        return Some(from);
    }
    if needle.len() == 1 {
        return haystack[from..].iter().position(|c| *c == needle[0]).map(|i| i + from);
    }
    haystack[from..].windows(needle.len()).position(|w| w == needle).map(|i| i + from)
}

/// `haystack.lastIndexOf(needle, from)`: the last one that starts at or
/// before `from`
pub fn last_index_of(haystack: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if needle.len() > haystack.len() {
        return None;
    }
    let mut i = from.min(haystack.len() - needle.len());
    loop {
        if &haystack[i..i + needle.len()] == needle {
            return Some(i);
        }
        if i == 0 {
            return None;
        }
        i -= 1;
    }
}

impl Text {
    pub fn new(s: &str) -> Text {
        Text { str: s.into(), u: s.encode_utf16().collect::<Vec<u16>>().into() }
    }

    pub fn from_units(u: Vec<u16>) -> Text {
        Text { str: String::from_utf16_lossy(&u).into(), u: u.into() }
    }

    pub fn len(&self) -> usize {
        self.u.len()
    }

    pub fn is_empty(&self) -> bool {
        self.u.is_empty()
    }

    /// `text[i]`: 0 where JavaScript gives undefined, which is no character
    /// anything here looks for
    pub fn at(&self, i: usize) -> u16 {
        self.u.get(i).copied().unwrap_or(0)
    }

    /// `text[i - 1]`, for an `i` that may be 0
    pub fn before(&self, i: usize) -> u16 {
        if i == 0 { 0 } else { self.at(i - 1) }
    }

    /// `text.slice(start, end)` for offsets in order (clamped to the text)
    pub fn slice(&self, start: usize, end: usize) -> String {
        string(self.units(start, end))
    }

    pub fn units(&self, start: usize, end: usize) -> &[u16] {
        let end = end.min(self.u.len());
        let start = start.min(end);
        &self.u[start..end]
    }

    /// `text.indexOf(needle, from)`
    pub fn index_of(&self, needle: &str, from: usize) -> Option<usize> {
        index_of(&self.u, &units(needle), from)
    }

    /// `text.startsWith(needle, at)`
    pub fn starts_with(&self, needle: &str, at: usize) -> bool {
        let n = units(needle);
        at + n.len() <= self.u.len() && self.u[at..at + n.len()] == n[..]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    pub character: usize,
}

impl Position {
    pub fn json(self) -> Value {
        serde_json::json!({ "line": self.line, "character": self.character })
    }

    /// A position a client sent: a number that is no index of a line or a
    /// character is the nearest one
    pub fn from_json(value: &Value) -> (i64, i64) {
        let number = |v: Option<&Value>| v.and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))).unwrap_or(0);
        (number(value.get("line")), number(value.get("character")))
    }
}

pub fn range_json(start: Position, end: Position) -> Value {
    serde_json::json!({ "start": start.json(), "end": end.json() })
}

fn is_eol(c: u16) -> bool {
    c == 13 || c == 10
}

fn compute_line_offsets(text: &[u16]) -> Vec<usize> {
    let mut result = vec![0];
    let mut i = 0;
    while i < text.len() {
        let ch = text[i];
        if is_eol(ch) {
            if ch == 13 && i + 1 < text.len() && text[i + 1] == 10 {
                i += 1;
            }
            result.push(i + 1);
        }
        i += 1;
    }
    result
}

/// An open document. Its text and version change in place, as the
/// TypeScript object's do: what holds the document sees the newest.
#[derive(Debug)]
pub struct TextDocument {
    pub uri: String,
    pub version: Value,
    pub text: Text,
    line_offsets: Vec<usize>,
}

impl TextDocument {
    pub fn new(uri: &str, version: Value, content: &str) -> TextDocument {
        let text = Text::new(content);
        let line_offsets = compute_line_offsets(&text.u);
        TextDocument { uri: uri.to_string(), version, text, line_offsets }
    }

    /// `TextDocument.update`: each change in turn, one with a range in the
    /// text as the changes before it left it
    pub fn update(&mut self, changes: &[Value], version: Value) -> Result<(), String> {
        for change in changes {
            let text = change.get("text").and_then(Value::as_str);
            let range = change.get("range").filter(|r| !r.is_null());
            match (text, range) {
                (Some(text), Some(range)) => {
                    let mut start = Position::from_json(range.get("start").unwrap_or(&Value::Null));
                    let mut end = Position::from_json(range.get("end").unwrap_or(&Value::Null));
                    if start.0 > end.0 || (start.0 == end.0 && start.1 > end.1) {
                        std::mem::swap(&mut start, &mut end);
                    }
                    let start_offset = self.offset_at_raw(start.0, start.1);
                    let end_offset = self.offset_at_raw(end.0, end.1);
                    let mut next: Vec<u16> = self.text.u[..start_offset].to_vec();
                    next.extend(text.encode_utf16());
                    next.extend_from_slice(&self.text.u[end_offset.max(start_offset)..]);
                    self.set(Text::from_units(next));
                }
                (Some(text), None) => self.set(Text::new(text)),
                _ => return Err("Unknown change event received".to_string()),
            }
        }
        self.version = version;
        Ok(())
    }

    fn set(&mut self, text: Text) {
        self.line_offsets = compute_line_offsets(&text.u);
        self.text = text;
    }

    pub fn position_at(&self, offset: usize) -> Position {
        let offset = offset.min(self.text.len());
        let offsets = &self.line_offsets;
        let (mut low, mut high) = (0, offsets.len());
        while low < high {
            let mid = (low + high) / 2;
            if offsets[mid] > offset {
                high = mid;
            } else {
                low = mid + 1;
            }
        }
        let line = low - 1;
        let offset = self.ensure_before_eol(offset, offsets[line]);
        Position { line, character: offset - offsets[line] }
    }

    /// `offsetAt` of a position as a client sent it
    pub fn offset_at(&self, position: &Value) -> usize {
        let (line, character) = Position::from_json(position);
        self.offset_at_raw(line, character)
    }

    pub fn offset_of(&self, position: Position) -> usize {
        self.offset_at_raw(position.line as i64, position.character as i64)
    }

    fn offset_at_raw(&self, line: i64, character: i64) -> usize {
        let offsets = &self.line_offsets;
        if line >= offsets.len() as i64 {
            return self.text.len();
        } else if line < 0 {
            return 0;
        }
        let line = line as usize;
        let line_offset = offsets[line];
        if character <= 0 {
            return line_offset;
        }
        let next_line_offset = if line + 1 < offsets.len() { offsets[line + 1] } else { self.text.len() };
        let offset = line_offset.saturating_add(character as usize).min(next_line_offset);
        self.ensure_before_eol(offset, line_offset)
    }

    fn ensure_before_eol(&self, mut offset: usize, line_offset: usize) -> usize {
        while offset > line_offset && is_eol(self.text.at(offset - 1)) {
            offset -= 1;
        }
        offset
    }
}
