//! Programs made from others by changing what a formatter puts right: other
//! indentation, other spaces, lines joined and split, comments put in. The
//! tokens stay the same, and so does the tree of a program that parses.

use encantis_core::span::Span;
use encantis_core::syntax::lexer::{lex_noting, Tok};
use encantis_core::syntax::parse;

use crate::fuzz::rng::Rng;

/// A program made of `source` by the numbers of `rng`.
pub fn disturbed(source: &str, rng: &mut Rng) -> String {
    let pieces = pieces(source);
    let gaps: Vec<&str> = gaps(source, &pieces);
    // Each program is changed in some of the ways, and in few or many places
    let ways: Vec<Way> = WAYS.iter().copied().filter(|_| rng.chance(40)).collect();
    let often = *rng.pick(&[2, 10, 40]);
    let mut edits: Vec<Edit> = Vec::new();
    if !ways.is_empty() {
        for (i, gap) in gaps.iter().enumerate() {
            let indented = i > 0 && gap.contains('\n') && ways.contains(&Way::Indentation);
            if indented || rng.chance(often) {
                let way = if indented { Way::Indentation } else { *rng.pick(&ways) };
                if let Some(edit) = way.edit(gap, i, &pieces, source, rng) {
                    edits.push((i, edit));
                }
            }
        }
    }
    let was = Meaning::of(source);
    let mut kept = Vec::new();
    settle(&edits, &mut kept, &mut |edits| Meaning::of(&apply(source, &pieces, &gaps, edits)) == was);
    apply(source, &pieces, &gaps, &kept)
}

/// What stands before a piece instead, and which piece it is.
pub(crate) type Edit = (usize, String);

#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// Every line starts anywhere
    Indentation,
    /// Spaces and tabs between tokens, more or none
    Spaces,
    Joined,
    Split,
    /// Blank lines, and blanks at the end of a line
    Blank,
    LineComment,
    BlockComment,
}

const WAYS: [Way; 7] = [Way::Indentation, Way::Spaces, Way::Joined, Way::Split, Way::Blank, Way::LineComment, Way::BlockComment];

impl Way {
    /// What stands in a gap instead, if the way changes one like it.
    fn edit(self, gap: &str, i: usize, pieces: &[Span], source: &str, rng: &mut Rng) -> Option<String> {
        let breaks = gap.contains('\n');
        let after_line_comment = i > 0 && pieces[i - 1].text(source).starts_with("//");
        let blanks = |rng: &mut Rng| -> String { rng.pick(&["", "", " ", "  ", "   ", "\t", "      ", "         "]).to_string() };
        match self {
            Way::Indentation if breaks => Some(format!("{}{}", &gap[..=gap.rfind('\n')?], blanks(rng))),
            Way::Spaces if !breaks => Some(if gap.is_empty() { " ".to_string() } else { blanks(rng) }),
            Way::Joined if breaks && !after_line_comment => Some(" ".to_string()),
            Way::Split if !breaks && i > 0 => Some(format!("\n{}", blanks(rng))),
            Way::Blank if breaks => Some(format!("{}\n{}{gap}", blanks(rng), blanks(rng))),
            Way::LineComment if breaks && !after_line_comment => Some(match rng.below(3) {
                0 => format!("{}// c + {{ \"{}{gap}", blanks(rng), blanks(rng)),
                1 => format!("\n{}// c{gap}", blanks(rng)),
                _ => format!("\n{}// one\n\n  // two, (three){gap}", blanks(rng)),
            }),
            Way::BlockComment => Some(match rng.below(4) {
                0 => format!("{}/* c */{gap}", blanks(rng)),
                1 => format!("{gap}/* c, ( */{}", blanks(rng)),
                2 if breaks => format!("\n  /* one  \n  two */{gap}"),
                _ => format!(" /* c */ /* d */ {gap}"),
            }),
            _ => None,
        }
    }
}

/// The places of the tokens and comments, and of what is after the last.
pub(crate) fn pieces(source: &str) -> Vec<Span> {
    let mut pieces = Vec::new();
    let tokens = lex_noting(source, |comment| pieces.push(comment));
    pieces.extend(tokens.iter().map(|t| t.span));
    pieces.sort_by_key(|span| (span.start, span.end));
    pieces
}

/// The text before each piece.
pub(crate) fn gaps<'a>(source: &'a str, pieces: &[Span]) -> Vec<&'a str> {
    let ends = std::iter::once(0).chain(pieces.iter().map(|span| span.end));
    ends.zip(pieces).map(|(end, next)| &source[end as usize..next.start as usize]).collect()
}

pub(crate) fn apply(source: &str, pieces: &[Span], gaps: &[&str], edits: &[Edit]) -> String {
    let mut out = String::with_capacity(source.len() * 2);
    let mut edits = edits.iter().peekable();
    for (i, (piece, gap)) in pieces.iter().zip(gaps).enumerate() {
        out.push_str(edits.next_if(|(at, _)| *at == i).map_or(*gap, |(_, text)| text));
        out.push_str(piece.text(source));
    }
    out
}

/// Keeps the edits that all together change nothing the test looks at,
/// leaving out one by one those that do.
pub(crate) fn settle(edits: &[Edit], kept: &mut Vec<Edit>, same: &mut dyn FnMut(&[Edit]) -> bool) {
    if edits.is_empty() {
        return;
    }
    let before = kept.len();
    kept.extend_from_slice(edits);
    if same(kept) {
        return;
    }
    kept.truncate(before);
    if edits.len() > 1 {
        let (a, b) = edits.split_at(edits.len() / 2);
        settle(a, kept, same);
        settle(b, kept, same);
    }
}

/// What a program is besides its layout: its tokens, and its tree where it
/// parses.
#[derive(PartialEq)]
pub struct Meaning {
    tokens: Vec<(Tok, String)>,
    tree: Option<String>,
}

impl Meaning {
    pub fn of(source: &str) -> Meaning {
        let tokens = lex_noting(source, |_| {}).iter().map(|t| (t.kind, t.span.text(source).to_string())).collect();
        Meaning { tokens, tree: parse(source).ok().map(|ast| without_places(&format!("{ast:?}"))) }
    }

    /// Whether the other program has it too. (One that does not parse may
    /// parse once a space is out of it: `f(v: Vec (u32))`.)
    pub fn is_in(&self, other: &Meaning) -> bool {
        self.tokens == other.tokens && (self.tree.is_none() || self.tree == other.tree)
    }
}

/// The text of a tree without its spans and its places.
fn without_places(tree: &str) -> String {
    let without = |tree: &str, from: &str, to: char| {
        let mut out = String::with_capacity(tree.len());
        for (i, part) in tree.split(from).enumerate() {
            out.push_str(if i == 0 { part } else { part.split_once(to).map_or("", |(_, rest)| rest) });
        }
        out
    };
    without(&without(tree, "Span { ", '}'), "{ at: ", ',')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disturbed_program_is_the_same_program() {
        let source = "func f(a: i32) -> i32 {\n  let b = a - 1 // one\n  (b, _) = (1, 2)\n  return Vec(b)\n}\n";
        let mut other = 0;
        for i in 0..200 {
            let made = disturbed(source, &mut Rng::of(1, i));
            assert!(Meaning::of(&made) == Meaning::of(source), "{made}");
            other += usize::from(made != source);
        }
        assert!(other > 100, "{other}");
    }

    #[test]
    fn the_tree_has_no_places() {
        assert_eq!(without_places("Name { text: \"a\", span: Span { start: 1, end: 2 } }"), "Name { text: \"a\", span:  }");
        assert!(Meaning::of("def a = (1 - 2)") == Meaning::of("def a=\n(1-2)"));
        assert!(Meaning::of("func f() { x\n(a, b) = (b, a) }") != Meaning::of("func f() { x (a, b) = (b, a) }"));
    }
}
