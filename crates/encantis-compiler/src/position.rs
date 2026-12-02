//! Position utilities for converting offsets to LSP-compatible line:col: the
//! port of `packages/compiler/position.ts`.
//! All positions are 0-indexed to match LSP Position interface.
//!
//! An offset is a UTF-16 code unit offset into the source, as every offset
//! of the compiler is (`crates/PORTING.md`), and a column counts UTF-16 code
//! units, as a JavaScript string index does.
#![allow(dead_code)]

use crate::ast::Offset;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Position {
    pub line: usize, // 0-indexed
    pub col: usize,  // 0-indexed
}

/// LineMap provides efficient offset to line:col conversion.
/// Build once per source file, then O(log n) lookups via binary search.
pub struct LineMap {
    // The source as JavaScript holds it: UTF-16 code units
    source: Vec<u16>,
    // Offset where each line starts (index = line number, 0-indexed)
    line_starts: Vec<Offset>,
}

impl LineMap {
    pub fn new(source: &str) -> LineMap {
        let source: Vec<u16> = source.encode_utf16().collect();
        let mut line_starts = vec![0]; // Line 0 starts at offset 0

        for (i, unit) in source.iter().enumerate() {
            if *unit == '\n' as u16 {
                line_starts.push(i as Offset + 1); // Next line starts after the newline
            }
        }
        LineMap { source, line_starts }
    }

    /// Convert offset to 0-indexed line:col position.
    pub fn offset_to_position(&self, offset: Offset) -> Position {
        // Binary search to find the line containing this offset
        let mut low = 0;
        let mut high = self.line_starts.len() - 1;

        while low < high {
            let mid = (low + high + 1) / 2;
            if self.line_starts[mid] <= offset {
                low = mid;
            } else {
                high = mid - 1;
            }
        }

        let line = low;
        let col = (offset - self.line_starts[line]) as usize;

        Position { line, col }
    }

    /// Format position as "line:col" string (0-indexed).
    pub fn position_key(&self, offset: Offset) -> String {
        let pos = self.offset_to_position(offset);
        format!("{}:{}", pos.line, pos.col)
    }

    // The code units of a span, as String.prototype.slice takes them: an end
    // past the source is its end, and an end before the start is no text.
    fn slice(&self, start: Offset, end: Offset) -> &[u16] {
        let len = self.source.len() as Offset;
        let (start, end) = (start.min(len) as usize, end.min(len) as usize);
        if start >= end {
            return &[];
        }
        &self.source[start..end]
    }

    /// Get span length in characters (for the "len" field in hints).
    /// For ASCII, this equals byte length. For text with characters outside
    /// the basic plane, this returns the actual character count.
    pub fn span_length(&self, start: Offset, end: Offset) -> usize {
        // Extract the substring and count characters: a surrogate pair is
        // one, and half of one alone is one, as `[...text].length` counts.
        char::decode_utf16(self.slice(start, end).iter().copied()).count()
    }

    /// Convert 0-indexed line:col position back to offset. None (TypeScript:
    /// -1) for a line the source does not have.
    pub fn position_to_offset(&self, pos: Position) -> Option<Offset> {
        if pos.line >= self.line_starts.len() {
            return None;
        }
        Some(self.line_starts[pos.line] + pos.col as Offset)
    }

    /// Get the source text for a span.
    pub fn get_text(&self, start: Offset, end: Offset) -> String {
        String::from_utf16_lossy(self.slice(start, end))
    }

    /// Get total number of lines.
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }
}

/// Format position as "line:col" string.
pub fn position_key(pos: Position) -> String {
    format!("{}:{}", pos.line, pos.col)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: usize, col: usize) -> Position {
        Position { line, col }
    }

    // === constructor ===

    #[test]
    fn empty_source_has_one_line() {
        assert_eq!(LineMap::new("").line_count(), 1);
    }

    #[test]
    fn single_line_without_newline() {
        assert_eq!(LineMap::new("hello").line_count(), 1);
    }

    #[test]
    fn single_line_with_newline() {
        assert_eq!(LineMap::new("hello\n").line_count(), 2);
    }

    #[test]
    fn multiple_lines() {
        assert_eq!(LineMap::new("line1\nline2\nline3").line_count(), 3);
    }

    #[test]
    fn empty_lines() {
        assert_eq!(LineMap::new("\n\n\n").line_count(), 4);
    }

    // === offsetToPosition ===

    #[test]
    fn single_line_positions() {
        let map = LineMap::new("hello");
        assert_eq!(map.offset_to_position(0), at(0, 0));
        assert_eq!(map.offset_to_position(2), at(0, 2));
        assert_eq!(map.offset_to_position(5), at(0, 5));
    }

    #[test]
    fn multi_line_positions() {
        let map = LineMap::new("abc\ndef\nghi");
        // Line 0: 'abc\n' (offsets 0-3)
        assert_eq!(map.offset_to_position(0), at(0, 0));
        assert_eq!(map.offset_to_position(2), at(0, 2));
        assert_eq!(map.offset_to_position(3), at(0, 3)); // newline char

        // Line 1: 'def\n' (offsets 4-7)
        assert_eq!(map.offset_to_position(4), at(1, 0));
        assert_eq!(map.offset_to_position(6), at(1, 2));

        // Line 2: 'ghi' (offsets 8-10)
        assert_eq!(map.offset_to_position(8), at(2, 0));
        assert_eq!(map.offset_to_position(10), at(2, 2));
    }

    #[test]
    fn positions_at_line_boundaries() {
        let map = LineMap::new("a\nb\nc");
        assert_eq!(map.offset_to_position(1), at(0, 1)); // newline
        assert_eq!(map.offset_to_position(2), at(1, 0)); // start of line 1
        assert_eq!(map.offset_to_position(3), at(1, 1)); // newline
        assert_eq!(map.offset_to_position(4), at(2, 0)); // start of line 2
    }

    #[test]
    fn binary_search_correctness_with_many_lines() {
        let lines: Vec<String> = (0..100).map(|i| format!("line{i}")).collect();
        let source = lines.join("\n");
        let map = LineMap::new(&source);

        // Check various positions
        assert_eq!(map.offset_to_position(0), at(0, 0));
        assert_eq!(map.offset_to_position(5), at(0, 5)); // 'line0'

        // Line 50 starts after 50 lines of "lineN\n" (each ~6-7 chars)
        let line50_start = source.find("line50").unwrap() as Offset;
        assert_eq!(map.offset_to_position(line50_start), at(50, 0));
    }

    #[test]
    fn columns_count_utf16_code_units() {
        let map = LineMap::new("a\u{1F600}b\n\u{e9}x");
        assert_eq!(map.offset_to_position(3), at(0, 3)); // 'b', after the pair
        assert_eq!(map.offset_to_position(5), at(1, 0));
        assert_eq!(map.offset_to_position(6), at(1, 1)); // 'x'
    }

    // === positionToOffset ===

    #[test]
    fn round_trip_conversion() {
        let map = LineMap::new("abc\ndef\nghi");
        for offset in [0, 2, 4, 6, 8, 10] {
            let pos = map.offset_to_position(offset);
            assert_eq!(map.position_to_offset(pos), Some(offset));
        }
    }

    #[test]
    fn returns_none_for_invalid_line() {
        // (A line before the first, -1 in TypeScript, is not a Position here.)
        let map = LineMap::new("abc\ndef");
        assert_eq!(map.position_to_offset(at(5, 0)), None);
    }

    #[test]
    fn handles_column_beyond_line_length() {
        let map = LineMap::new("abc\ndef");
        // Column 10 on line 0 - returns offset even if beyond line end
        assert_eq!(map.position_to_offset(at(0, 10)), Some(10));
    }

    // === positionKey ===

    #[test]
    fn formats_offset_as_line_col() {
        let map = LineMap::new("abc\ndef");
        assert_eq!(map.position_key(0), "0:0");
        assert_eq!(map.position_key(2), "0:2");
        assert_eq!(map.position_key(4), "1:0");
        assert_eq!(map.position_key(6), "1:2");
    }

    // === spanLength ===

    #[test]
    fn ascii_characters() {
        let map = LineMap::new("hello world");
        assert_eq!(map.span_length(0, 5), 5); // 'hello'
        assert_eq!(map.span_length(0, 11), 11); // 'hello world'
    }

    #[test]
    fn multi_unit_characters() {
        // Emoji \u{1F600} takes 2 UTF-16 code units in JS strings
        let source = "hello\u{1F600}world";
        let map = LineMap::new(source);
        assert_eq!(map.span_length(0, 5), 5); // 'hello'
        // Emoji is 2 UTF-16 code units but 1 character when spread
        assert_eq!(map.span_length(5, 7), 1); // just the emoji (2 code units, 1 char)
        // 'hello' (5) + emoji (2 code units) + 'world' (5) = 12 code units, 11 chars
        assert_eq!(map.span_length(0, 12), 11);
        // Half of the pair is one character
        assert_eq!(map.span_length(5, 6), 1);
    }

    #[test]
    fn empty_span() {
        let map = LineMap::new("hello");
        assert_eq!(map.span_length(2, 2), 0);
    }

    // === getText ===

    #[test]
    fn extracts_substring() {
        let map = LineMap::new("hello world");
        assert_eq!(map.get_text(0, 5), "hello");
        assert_eq!(map.get_text(6, 11), "world");
    }

    #[test]
    fn handles_multi_line() {
        let map = LineMap::new("abc\ndef\nghi");
        assert_eq!(map.get_text(0, 3), "abc");
        assert_eq!(map.get_text(4, 7), "def");
        assert_eq!(map.get_text(0, 11), "abc\ndef\nghi");
    }

    // === positionKey standalone function ===

    #[test]
    fn formats_position_as_line_col() {
        assert_eq!(position_key(at(0, 0)), "0:0");
        assert_eq!(position_key(at(5, 10)), "5:10");
        assert_eq!(position_key(at(100, 42)), "100:42");
    }
}
