//! The text of a document, and places in it as a client names them: a line
//! and a character, both from 0, where a character is a unit of the encoding
//! the client and the server agreed on.

use encantis_core::span::Span;
use serde_json::{json, Value};

/// What a character of a position counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    /// What a client that says nothing counts
    #[default]
    Utf16,
    Utf32,
}

impl Encoding {
    pub fn named(name: &str) -> Option<Encoding> {
        [Encoding::Utf8, Encoding::Utf16, Encoding::Utf32].into_iter().find(|encoding| encoding.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Encoding::Utf8 => "utf-8",
            Encoding::Utf16 => "utf-16",
            Encoding::Utf32 => "utf-32",
        }
    }

    fn units(self, c: char) -> usize {
        match self {
            Encoding::Utf8 => c.len_utf8(),
            Encoding::Utf16 => c.len_utf16(),
            Encoding::Utf32 => 1,
        }
    }

    /// How many characters a piece of text is.
    pub fn length(self, text: &str) -> usize {
        text.chars().map(|c| self.units(c)).sum()
    }
}

pub struct Text {
    text: String,
    /// Where each line starts. A line ends at `\n`, `\r\n` or `\r`.
    starts: Vec<usize>,
    encoding: Encoding,
}

impl Text {
    pub fn new(text: String, encoding: Encoding) -> Text {
        let mut starts = vec![0];
        let bytes = text.as_bytes();
        let ends = |i: usize| bytes[i] == b'\n' || bytes[i] == b'\r' && bytes.get(i + 1) != Some(&b'\n');
        starts.extend((0..bytes.len()).filter(|&i| ends(i)).map(|i| i + 1));
        Text { text, starts, encoding }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The line an offset is on, and its character there.
    pub fn line_character(&self, offset: u32) -> (usize, usize) {
        let offset = (offset as usize).min(self.text.len());
        let line = self.starts.partition_point(|&start| start <= offset) - 1;
        (line, self.encoding.length(&self.text[self.starts[line]..offset]))
    }

    pub fn position(&self, offset: u32) -> Value {
        let (line, character) = self.line_character(offset);
        json!({ "line": line, "character": character })
    }

    pub fn range(&self, span: Span) -> Value {
        json!({ "start": self.position(span.start), "end": self.position(span.end) })
    }

    /// The offset of a position. One past the end of its line is the end of
    /// the line, one past the last line the end of the text, and one inside
    /// a character that character's start.
    pub fn offset(&self, position: &Value) -> Option<usize> {
        let part = |name: &str| position.get(name).and_then(Value::as_u64).map(|n| n as usize);
        let (line, mut character) = (part("line")?, part("character")?);
        let Some(&start) = self.starts.get(line) else { return Some(self.text.len()) };
        for (i, c) in self.text[start..].char_indices() {
            let units = self.encoding.units(c);
            if character < units || matches!(c, '\n' | '\r') {
                return Some(start + i);
            }
            character -= units;
        }
        Some(self.text.len())
    }

    /// The text with one change made to it: a range of it written anew, or
    /// all of it.
    pub fn changed(&self, change: &Value) -> Option<Text> {
        let new = change.get("text")?.as_str()?;
        let Some(range) = change.get("range") else { return Some(Text::new(new.to_string(), self.encoding)) };
        let (start, end) = (self.offset(range.get("start")?)?, self.offset(range.get("end")?)?);
        let mut text = self.text.clone();
        text.replace_range(start.min(end)..start.max(end), new);
        Some(Text::new(text, self.encoding))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_is_a_unit_of_the_encoding() {
        let source = "a\u{e9}\u{1f600}b\r\nc\rd\n";
        for (encoding, b) in [(Encoding::Utf8, 7), (Encoding::Utf16, 4), (Encoding::Utf32, 3)] {
            let text = Text::new(source.to_string(), encoding);
            let at = source.find('b').unwrap() as u32;
            assert_eq!(text.position(at), json!({ "line": 0, "character": b }));
            assert_eq!(text.offset(&json!({ "line": 0, "character": b })), Some(at as usize));
            assert_eq!(text.line_character(source.find('c').unwrap() as u32), (1, 0));
            assert_eq!(text.line_character(source.find('d').unwrap() as u32), (2, 0));
            assert_eq!(text.line_character(source.len() as u32), (3, 0));
        }
    }

    #[test]
    fn a_position_that_is_none_is_the_nearest_before_it() {
        let text = Text::new("a\u{1f600}b\r\nc".to_string(), Encoding::Utf16);
        let offset = |line: u32, character: u32| text.offset(&json!({ "line": line, "character": character })).unwrap();
        assert_eq!(offset(0, 2), 1);
        assert_eq!(offset(0, 99), 6);
        assert_eq!(offset(1, 99), 9);
        assert_eq!(offset(9, 0), 9);
        assert_eq!(text.offset(&json!({ "line": 0 })), None);
    }

    #[test]
    fn a_change_is_of_a_range_or_of_all() {
        let text = Text::new("one\ntwo\n".to_string(), Encoding::Utf16);
        let range = json!({ "start": { "line": 0, "character": 3 }, "end": { "line": 1, "character": 1 } });
        assert_eq!(text.changed(&json!({ "range": range, "text": " t" })).unwrap().as_str(), "one two\n");
        assert_eq!(text.changed(&json!({ "text": "x" })).unwrap().as_str(), "x");
        assert!(text.changed(&json!({ "range": {}, "text": "x" })).is_none());
    }
}
