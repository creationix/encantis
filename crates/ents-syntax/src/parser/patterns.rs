//! Patterns: of `let`, `set` and globals, and of match arms and `if let`.

use super::{items, Parser};
use crate::kind::SyntaxKind::*;

/// `name` or `(a, (b, c), x:, y: py)`
pub(crate) fn pattern(p: &mut Parser) {
    match p.current() {
        IDENT => {
            p.start(IDENT_PAT);
            items::name(p);
            p.finish();
        }
        L_PAREN => {
            p.start(TUPLE_PAT);
            if p.enter() {
                p.bump();
                loop {
                    if p.at(IDENT) && p.nth_at(1, COLON) {
                        p.start(FIELD_PAT);
                        items::name(p);
                        p.bump();
                        if p.at(IDENT) {
                            p.start(IDENT_PAT);
                            items::name(p);
                            p.finish();
                        }
                        p.finish();
                    } else {
                        pattern(p);
                    }
                    if !p.eat(COMMA) || p.at(R_PAREN) {
                        break;
                    }
                }
                p.expect(R_PAREN, "to close the pattern");
                p.leave();
            }
            p.finish();
        }
        _ => p.error(format!("expected a name or a pattern in parentheses, found {}", p.found())),
    }
}

/// A pattern of a match arm or an `if let`
pub(crate) fn match_pattern(p: &mut Parser) {
    match p.current() {
        TYPE_IDENT => {
            p.start(VARIANT_PAT);
            items::name(p);
            if p.at(L_PAREN) {
                pattern_list(p);
            }
            p.finish();
        }
        L_PAREN => {
            p.start(TUPLE_PAT);
            pattern_list(p);
            p.finish();
        }
        UNDERSCORE => {
            p.start(WILDCARD_PAT);
            p.bump();
            p.finish();
        }
        IDENT => {
            p.start(IDENT_PAT);
            items::name(p);
            p.finish();
        }
        MINUS if matches!(p.nth(1), INT_NUMBER | FLOAT_NUMBER) && p.nth_adjacent(1) => {
            p.start(LITERAL_PAT);
            p.bump();
            p.bump();
            p.finish();
        }
        k if k.is_literal() => {
            p.start(LITERAL_PAT);
            p.bump();
            p.finish();
        }
        _ => p.error(format!("expected a pattern, found {}", p.found())),
    }
}

/// `(a, _, field: b, c:)` after a variant's name or as a tuple pattern
fn pattern_list(p: &mut Parser) {
    if !p.enter() {
        return;
    }
    p.bump();
    while !p.at(R_PAREN) && !p.at(EOF) {
        if p.at(IDENT) && p.nth_at(1, COLON) {
            p.start(FIELD_PAT);
            items::name(p);
            p.bump();
            if !matches!(p.current(), COMMA | R_PAREN) {
                match_pattern(p);
            }
            p.finish();
        } else {
            match_pattern(p);
        }
        if !p.at(R_PAREN) && !p.expect(COMMA, "between patterns") {
            break;
        }
    }
    p.expect(R_PAREN, "to close the pattern");
    p.leave();
}
