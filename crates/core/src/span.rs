//! Places in a source text. Offsets are bytes; lines and columns are worked
//! out at the edge, where a message is printed or an editor asks.

/// A range of bytes of one source text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn new(start: u32, end: u32) -> Span {
        Span { start, end }
    }

    /// From the start of `self` to the end of `other`.
    pub fn to(self, other: Span) -> Span {
        Span { start: self.start, end: other.end.max(self.end) }
    }

    pub fn text(self, source: &str) -> &str {
        &source[self.start as usize..self.end as usize]
    }

    /// The text of this after a part of it. None where the other is no part of
    /// it, as the value of a def is none of the name that stands for it.
    pub fn after(self, part: Span, source: &str) -> Option<&str> {
        let nested = self.start <= part.start && part.end <= self.end;
        nested.then(|| Span::new(part.end, self.end).text(source))
    }
}

/// Where each line of a text starts, to turn an offset into a line and a
/// column. Lines are 1-based. Columns count UTF-16 units, as the command line
/// and editors do, and are 1-based here: an editor subtracts one.
pub struct LineIndex {
    starts: Vec<u32>,
}

impl LineIndex {
    pub fn new(source: &str) -> LineIndex {
        let mut starts = vec![0];
        for (i, b) in source.bytes().enumerate() {
            if b == b'\n' {
                starts.push(i as u32 + 1);
            }
        }
        LineIndex { starts }
    }

    pub fn line_col(&self, source: &str, offset: u32) -> (u32, u32) {
        let line = match self.starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let start = self.starts[line] as usize;
        let end = (offset as usize).min(source.len());
        let col = source.get(start..end).map_or(end - start, |s| s.encode_utf16().count());
        (line as u32 + 1, col as u32 + 1)
    }

    /// The text of a 1-based line, without its line end.
    pub fn line_text<'a>(&self, source: &'a str, line: u32) -> Option<&'a str> {
        let i = line.checked_sub(1)? as usize;
        let start = *self.starts.get(i)? as usize;
        let end = self.starts.get(i + 1).map_or(source.len(), |&e| e as usize);
        Some(source[start..end].trim_end_matches(['\n', '\r']))
    }

    pub fn lines(&self) -> u32 {
        self.starts.len() as u32
    }
}
