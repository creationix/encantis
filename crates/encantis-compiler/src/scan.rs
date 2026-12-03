//! What a place in the text is in: code, a comment, or a literal. The port
//! of `packages/compiler/scan.ts`, over UTF-16 code units as JavaScript
//! indexes a text. The language server's scanner is this one.


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PieceKind {
    Comment,
    Quoted,
    Text,
}

// A comment, a string or a literal in single quotes ('a', 'ok') from quote to
// quote, or a piece of a template's text, from its backtick or the } that
// closes an interpolation to its closing backtick or the next ${ (the
// delimiters are not the piece's). `open` where the text ends before it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub kind: PieceKind,
    pub start: usize,
    pub end: usize,
    pub open: bool,
}

const SLASH: u16 = b'/' as u16;
const STAR: u16 = b'*' as u16;
const BACKSLASH: u16 = b'\\' as u16;
const BACKTICK: u16 = b'`' as u16;
const DOLLAR: u16 = b'$' as u16;
const OPEN: u16 = b'{' as u16;
const CLOSE: u16 = b'}' as u16;
const NEWLINE: u16 = b'\n' as u16;

// The pieces of the text, read from its start past comments and escapes, in
// order, up to the one that `until` is in or on. Each can go on over lines, a
// template's text most of all, and only from the start of the text is it
// known whether a line starts in one. What a template's ${...} holds is read
// as code, where a quote may hold a } or a backtick.
// `each` is given every piece (TypeScript's generator, read to its end).
pub fn pieces(text: &[u16], until: usize, mut each: impl FnMut(Piece)) {
    // For each ${ that is open, how many braces were open where it opened:
    // the } that closes it is the one that leaves that many open.
    let mut interpolations: Vec<i64> = Vec::new();
    let mut braces: i64 = 0;
    let mut i = 0;
    let at = |i: usize| text.get(i).copied().unwrap_or(0);
    while i < text.len() && i <= until {
        let ch = text[i];
        if ch == SLASH && (at(i + 1) == SLASH || at(i + 1) == STAR) {
            // A line comment ends at its line's end, which is no part of it.
            let line = at(i + 1) == SLASH;
            let found = index_of(text, if line { &[NEWLINE] } else { &[STAR, SLASH] }, i + 2);
            let end = match found {
                None => text.len(),
                Some(found) => if line { found } else { found + 2 },
            };
            each(Piece { kind: PieceKind::Comment, start: i, end, open: found.is_none() && !line });
            i = end;
            continue;
        }
        if ch == b'"' as u16 || ch == b'\'' as u16 {
            let start = i;
            i += 1;
            while i < text.len() && text[i] != ch {
                i += if text[i] == BACKSLASH { 2 } else { 1 };
            }
            let end = (i + 1).min(text.len());
            each(Piece { kind: PieceKind::Quoted, start, end, open: i >= text.len() });
            i = end;
            continue;
        }
        if ch == BACKTICK || (ch == CLOSE && interpolations.last() == Some(&braces)) {
            if ch == CLOSE {
                interpolations.pop();
            }
            let start = i + 1;
            i = start;
            while i < text.len() && text[i] != BACKTICK && !(text[i] == DOLLAR && at(i + 1) == OPEN) {
                i += if text[i] == BACKSLASH { 2 } else { 1 };
            }
            each(Piece { kind: PieceKind::Text, start, end: i.min(text.len()), open: i >= text.len() });
            if i < text.len() && text[i] == DOLLAR {
                interpolations.push(braces);
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if ch == OPEN {
            braces += 1;
        } else if ch == CLOSE {
            braces -= 1;
        }
        i += 1;
    }
}

// The piece that `offset` is in or on, or null in code. The end of the text
// is in a piece that is open there.
pub fn piece_at(text: &[u16], offset: usize) -> Option<Piece> {
    let mut found = None;
    pieces(text, offset, |piece| {
        if found.is_none() && offset >= piece.start && (offset < piece.end || (piece.open && offset == piece.end)) {
            found = Some(piece);
        }
    });
    found
}

/// A word of the text: what is written from `start` to `end`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Word {
    pub word: Vec<u16>,
    pub start: usize,
    pub end: usize,
}

// The literal that `offset` is in or on (a string, one in single quotes, a
// piece of a template's text), as a word: null in code and in a comment.
pub fn literal_at(text: &[u16], offset: usize) -> Option<Word> {
    let piece = piece_at(text, offset)?;
    if piece.kind == PieceKind::Comment || offset >= piece.end {
        return None;
    }
    Some(Word { word: text[piece.start..piece.end].to_vec(), start: piece.start, end: piece.end })
}

// Whether text[at, at + length) is a whole name, not a part of a longer one.
// /[A-Za-z0-9_]/ before it and after it
pub fn whole_name(text: &[u16], at: usize, length: usize) -> bool {
    let word = |c: Option<&u16>| c.is_some_and(|c| *c < 128 && ((*c as u8).is_ascii_alphanumeric() || *c == b'_' as u16));
    !word(at.checked_sub(1).and_then(|i| text.get(i))) && !word(text.get(at + length))
}

// Where a name is first written as a whole name in a text, from an offset on:
// not as a part of a longer name (see wholeName), or -1.
pub fn name_after(text: &[u16], name: &[u16], from: usize) -> Option<usize> {
    let mut at = index_of(text, name, from);
    while let Some(found) = at {
        if whole_name(text, found, name.len()) {
            return Some(found);
        }
        // An empty name is found at every place, the end too, from where
        // indexOf finds it again: TypeScript looks there for ever.
        if found >= text.len() {
            return None;
        }
        at = index_of(text, name, found + 1);
    }
    None
}

/// `haystack.indexOf(needle, from)` on code units
fn index_of(haystack: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if from > haystack.len() {
        return if needle.is_empty() { Some(haystack.len()) } else { None };
    }
    if needle.is_empty() {
        return Some(from);
    }
    haystack[from..].windows(needle.len()).position(|w| w == needle).map(|i| i + from)
}
