//! Comment extraction utility for Encantis: the port of
//! `packages/compiler/comments.ts`.
//! Extracts comments with positions for doc comment support

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommentKind {
    /// `//`
    Line,
    /// `/* */`
    Block,
}

impl CommentKind {
    /// `'line'` or `'block'`, as TypeScript has it
    pub fn as_str(self) -> &'static str {
        match self {
            CommentKind::Line => "line",
            CommentKind::Block => "block",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    /// Comment text (without // or /* */)
    pub text: String,
    /// Start line (0-indexed)
    pub line: usize,
    /// Start column (0-indexed, in UTF-16 code units)
    pub col: usize,
    /// End line (0-indexed)
    pub end_line: usize,
    /// End column (0-indexed)
    pub end_col: usize,
    /// Whether this is a line comment (//) or block comment (/* */)
    pub kind: CommentKind,
}

/// JavaScript's `String.prototype.trim` of UTF-16 text
fn trimmed(units: &[u16]) -> String {
    let is_space = |u: &u16| {
        matches!(*u, 9..=13 | 0x20 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff)
    };
    let start = units.iter().position(|u| !is_space(u)).unwrap_or(units.len());
    let end = units.iter().rposition(|u| !is_space(u)).map_or(start, |i| i + 1);
    String::from_utf16_lossy(&units[start..end])
}

/// Extract all comments from source code.
/// Returns comments with 0-indexed line/col positions (LSP-compatible).
pub fn extract_comments(source: &str) -> Vec<Comment> {
    let source: Vec<u16> = source.encode_utf16().collect();
    let at = |i: usize, c: u8| source.get(i) == Some(&(c as u16));
    let mut comments = Vec::new();
    let mut i = 0;
    let mut line = 0;
    let mut col = 0;

    while i < source.len() {
        // Line comment
        if at(i, b'/') && at(i + 1, b'/') {
            let start_line = line;
            let start_col = col;
            i += 2;
            col += 2;

            let text_start = i;
            while i < source.len() && !at(i, b'\n') {
                i += 1;
                col += 1;
            }

            comments.push(Comment {
                text: trimmed(&source[text_start..i]),
                line: start_line,
                col: start_col,
                end_line: line,
                end_col: col,
                kind: CommentKind::Line,
            });
            continue;
        }

        // Block comment
        if at(i, b'/') && at(i + 1, b'*') {
            let start_line = line;
            let start_col = col;
            i += 2;
            col += 2;

            let text_start = i;
            while i < source.len() && !(at(i, b'*') && at(i + 1, b'/')) {
                if at(i, b'\n') {
                    line += 1;
                    col = 0;
                } else {
                    col += 1;
                }
                i += 1;
            }

            let text = trimmed(&source[text_start..i]);
            let end_line = line;
            let end_col = col;

            // Skip closing */
            if i < source.len() {
                i += 2;
                col += 2;
            }

            comments.push(Comment { text, line: start_line, col: start_col, end_line, end_col, kind: CommentKind::Block });
            continue;
        }

        // Track position for other characters
        if at(i, b'\n') {
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
        i += 1;
    }

    comments
}

/// Find doc comments for a declaration at the given position.
/// A doc comment is a comment that immediately precedes a declaration
/// (on the previous line(s) with no blank lines between).
///
/// `comments`: all comments in the source. `decl_line`: declaration line
/// (0-indexed). Returns the doc comment text (lines joined) or `None`.
pub fn find_doc_comment(comments: &[Comment], decl_line: usize) -> Option<String> {
    // Find comments that end immediately before the declaration
    // Allow consecutive comment lines
    let mut doc_comments: Vec<&Comment> = Vec::new();
    // A line before the first is no line: -1 in TypeScript
    let mut expected_line = decl_line as i64 - 1;

    // Work backwards through comments to find consecutive ones before the decl
    let mut sorted: Vec<&Comment> = comments.iter().collect();
    sorted.sort_by(|a, b| b.end_line.cmp(&a.end_line).then(b.end_col.cmp(&a.end_col)));

    for comment in sorted {
        if comment.end_line as i64 == expected_line || comment.line as i64 == expected_line {
            doc_comments.insert(0, comment);
            expected_line = comment.line as i64 - 1;
        } else if (comment.end_line as i64) < expected_line {
            // Passed the relevant region
            break;
        }
    }

    if doc_comments.is_empty() {
        return None;
    }

    // Join doc comment texts
    Some(doc_comments.iter().map(|c| &*c.text).collect::<Vec<_>>().join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_line_and_block_comments() {
        let comments = extract_comments("// one\nfunc f() {} /* two\n three */ // four");
        assert_eq!(comments.len(), 3);
        assert_eq!(
            comments[0],
            Comment { text: "one".into(), line: 0, col: 0, end_line: 0, end_col: 6, kind: CommentKind::Line }
        );
        assert_eq!(
            comments[1],
            Comment { text: "two\n three".into(), line: 1, col: 12, end_line: 2, end_col: 7, kind: CommentKind::Block }
        );
        assert_eq!(comments[2].text, "four");
    }

    #[test]
    fn finds_the_comment_lines_right_above() {
        let comments = extract_comments("// a\n\n// b\n// c\nfunc f() {}");
        assert_eq!(find_doc_comment(&comments, 4), Some("b\nc".into()));
        assert_eq!(find_doc_comment(&comments, 0), None);
    }
}

/// Whether `offset` lies in a comment or in a literal: a string, a codepoint
/// literal such as 'ok', or a template's text (what its ${...} holds is code).
/// Text there names nothing. `source` is the text's UTF-16 code units.
pub fn in_comment_or_quote(source: &[u16], offset: usize) -> bool {
    crate::scan::piece_at(source, offset).is_some()
}
