//! What folds: a pair of brackets, a comment, a run of line comments and a
//! string, each where it goes over lines. An editor that is given folds uses
//! no other, so these are all there are. They are of the tokens, so a text
//! that does not parse folds as it did.

use encantis_core::order::sort_by_key;
use encantis_core::span::Span;
use encantis_core::syntax::lexer::{lex_noting, Tok, P};
use serde_json::{json, Value};

use crate::document::Document;

pub fn folding(document: &Document) -> Value {
    let source = document.source();
    let line = |offset: u32| document.text.line_character(offset).0;
    let mut folds: Vec<(usize, usize, Option<&str>)> = Vec::new();
    let mut comments: Vec<Span> = Vec::new();
    let mut open: Vec<(P, u32)> = Vec::new();
    let cuts = &document.reading().cuts;
    for (from, to) in [0].iter().chain(cuts).zip(cuts.iter().chain([&source.len()])) {
        let at = |span: Span| Span::new(span.start + *from as u32, span.end + *from as u32);
        for token in lex_noting(&source[*from..*to], |comment| comments.push(at(comment))) {
            let span = at(token.span);
            match token.kind {
                Tok::P(P::LParen) => open.push((P::RParen, span.start)),
                Tok::P(P::LBracket) => open.push((P::RBracket, span.start)),
                Tok::P(P::LBrace) => open.push((P::RBrace, span.start)),
                // A bracket closes the nearest that is its own. What it ends
                // on stays in sight: `} else {`
                Tok::P(closer @ (P::RParen | P::RBracket | P::RBrace)) => {
                    if let Some(i) = open.iter().rposition(|(closes, _)| *closes == closer) {
                        folds.push((line(open[i].1), line(span.start).saturating_sub(1), None));
                        open.truncate(i);
                    }
                }
                Tok::Str | Tok::HexStr => folds.push((line(span.start), line(span.end), None)),
                _ => {}
            }
        }
    }
    // Line comments one below the other, on lines that hold nothing else, are one
    let mut runs: Vec<(usize, usize, bool)> = Vec::new();
    for comment in comments {
        let (first, last) = (line(comment.start), line(comment.end));
        let before = source[..comment.start as usize].trim_end_matches([' ', '\t']);
        let alone = comment.text(source).starts_with("//") && (before.is_empty() || before.ends_with(['\n', '\r']));
        match runs.last_mut() {
            Some((_, end, true)) if alone && *end + 1 == first => *end = last,
            _ => runs.push((first, last, alone)),
        }
    }
    folds.extend(runs.into_iter().map(|(start, end, _)| (start, end, Some("comment"))));

    // One at most starts on a line: the longest
    folds.retain(|(start, end, _)| start < end);
    sort_by_key(&mut folds, |&(start, end, _)| (start, std::cmp::Reverse(end)));
    folds.dedup_by_key(|(start, ..)| *start);
    let fold = |(start, end, kind): (usize, usize, Option<&str>)| {
        let mut fold = json!({ "startLine": start, "endLine": end });
        if let Some(kind) = kind {
            fold["kind"] = json!(kind);
        }
        fold
    };
    folds.into_iter().map(fold).collect()
}
