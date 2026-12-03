//! Byte offsets to lines and columns. Inside the compiler every position is
//! a byte offset; a line and a column are made here, at the edge: the
//! command counts columns in UTF-16 units from 1, the language server from 0.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineIndex {
    /// The byte offset each line starts at
    starts: Vec<u32>,
    text: std::sync::Arc<str>,
}

/// A line (from 1) and a column in UTF-16 units (from 0)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineCol {
    pub line: u32,
    pub col_utf16: u32,
}

impl LineIndex {
    pub fn new(text: std::sync::Arc<str>) -> LineIndex {
        let mut starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                starts.push(i as u32 + 1);
            }
        }
        LineIndex { starts, text }
    }

    pub fn line_col(&self, offset: u32) -> LineCol {
        let offset = offset.min(self.text.len() as u32);
        let line = match self.starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let start = self.starts[line] as usize;
        let mut end = offset as usize;
        while !self.text.is_char_boundary(end) {
            end -= 1;
        }
        let col_utf16 = self.text[start..end].encode_utf16().count() as u32;
        LineCol { line: line as u32 + 1, col_utf16 }
    }

    /// The text of a line (from 1), without its line end
    pub fn line_text(&self, line: u32) -> &str {
        let Some(&start) = self.starts.get(line as usize - 1) else { return "" };
        let end = self.starts.get(line as usize).map_or(self.text.len(), |&e| e as usize);
        self.text[start as usize..end].trim_end_matches(['\n', '\r'])
    }

    pub fn line_count(&self) -> u32 {
        self.starts.len() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_count_utf16_units() {
        let index = LineIndex::new("ab\n\u{1F600}x\r\nz".into());
        assert_eq!(index.line_col(0), LineCol { line: 1, col_utf16: 0 });
        assert_eq!(index.line_col(3), LineCol { line: 2, col_utf16: 0 });
        assert_eq!(index.line_col(7), LineCol { line: 2, col_utf16: 2 });
        assert_eq!(index.line_text(2), "\u{1F600}x");
        assert_eq!(index.line_col(10), LineCol { line: 3, col_utf16: 0 });
    }
}
