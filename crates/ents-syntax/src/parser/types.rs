//! Types.

use super::{array_framings, items, Parser};
use crate::kind::{is_primitive_type_name, is_unsigned_type_name, SyntaxKind::*};

impl Parser<'_> {
    /// Whether a type can start here
    pub(crate) fn at_type_start(&self) -> bool {
        match self.current() {
            QUESTION | STAR | L_BRACK | CARET | L_PAREN | INT_KW | FLOAT_KW | TYPE_IDENT => true,
            IDENT => {
                let text = self.current_text();
                is_primitive_type_name(text) || text == "host"
            }
            _ => false,
        }
    }

    /// `Type`: a base type, or a function type `A -> B -> C` (to the right)
    pub(crate) fn ty(&mut self) {
        if !self.descend() {
            return;
        }
        let mut open = 0;
        loop {
            let cp = self.checkpoint();
            self.base_ty();
            if !self.at(THIN_ARROW) {
                break;
            }
            if !self.enter() {
                break;
            }
            self.start_at(cp, FUNC_TYPE);
            self.bump();
            open += 1;
        }
        for _ in 0..open {
            self.finish();
            self.leave();
        }
        self.ascend();
    }

    /// A type that is no function type, unless in parentheses
    pub(crate) fn base_ty(&mut self) {
        match self.current() {
            QUESTION => self.prefixed(OPTIONAL_TYPE, 1, false, true),
            STAR => self.prefixed(POINTER_TYPE, 1, true, false),
            CARET => self.prefixed(BOUNDARY_TYPE, 1, false, false),
            L_BRACK => self.bracket_ty(),
            L_PAREN => self.ty_tuple(false),
            INT_KW | FLOAT_KW => {
                let float = self.at(FLOAT_KW);
                self.start(COMPTIME_TYPE);
                self.bump();
                if self.expect(L_PAREN, "") {
                    if self.at(MINUS) {
                        self.bump();
                    }
                    let want = if float { FLOAT_NUMBER } else { INT_NUMBER };
                    self.expect(want, "");
                    self.expect(R_PAREN, "");
                }
                self.finish();
            }
            IDENT => {
                let text = self.current_text();
                if is_unsigned_type_name(text) && self.nth_at(1, HASH) && self.nth_adjacent(1) {
                    self.ranged_ty();
                } else if is_primitive_type_name(text) {
                    self.start(PRIMITIVE_TYPE);
                    self.bump();
                    self.finish();
                } else if text == "host" {
                    self.start(HOST_TYPE);
                    self.bump();
                    self.finish();
                } else {
                    self.error(format!("expected a type, found '{text}': a type's name starts with a capital letter"));
                }
            }
            TYPE_IDENT => {
                if self.nth_at(1, L_PAREN) && self.nth_adjacent(1) {
                    self.type_apply();
                } else {
                    self.start(NAMED_TYPE);
                    self.bump();
                    self.finish();
                }
            }
            _ => self.error(format!("expected a type, found {}", self.found())),
        }
    }

    /// A prefix of `tokens` tokens (`*`, `?`, `^`), `mut` where `mut_ok`, and
    /// what it applies to: a type, or a base type where `base`
    fn prefixed(&mut self, kind: crate::SyntaxKind, tokens: usize, mut_ok: bool, base: bool) {
        if !self.enter() {
            return;
        }
        self.start(kind);
        for _ in 0..tokens {
            self.bump();
        }
        if mut_ok {
            self.eat(MUT_KW);
        }
        if base {
            self.base_ty();
        } else {
            self.ty();
        }
        self.finish();
        self.leave();
    }

    /// `[*]T`, `[]T`, `[N]T`, `[2x3]T`, `[!]T`, `[n * 2]T`
    fn bracket_ty(&mut self) {
        if self.nth_at(1, STAR) && self.nth_adjacent(1) && self.nth_at(2, R_BRACK) && self.nth_adjacent(2) {
            return self.prefixed(MANY_POINTER_TYPE, 3, true, false);
        }
        if self.nth_at(1, R_BRACK) && self.nth_adjacent(1) {
            return self.prefixed(SLICE_TYPE, 2, true, false);
        }
        if !self.enter() {
            return;
        }
        self.start(ARRAY_TYPE);
        let bracket = self.offset();
        self.bump();
        let framed = if self.offset() == bracket + 1 { array_framings(self.rest_text()) } else { Err(0) };
        match framed {
            Ok(len) => {
                self.start(ARRAY_DIMS);
                let end = bracket + 1 + len as u32;
                while self.offset() < end && !self.at(EOF) {
                    self.bump();
                }
                self.finish();
            }
            Err(failed) => {
                if matches!(self.current(), STAR | BANG | QUESTION) && self.follows_directly() {
                    // `[*:0]`, `[!u8]`: a near miss of `[*]`, `[!]` or `[?]`,
                    // wrong where the framing stops
                    let what = self.current().describe();
                    self.error_at(bracket + 1 + failed as u32, format!("expected ']' after {what}: '[*]', '[!]' and '[?]' are written so"));
                    while !matches!(self.current(), R_BRACK | EOF | R_PAREN | COMMA | L_BRACE) {
                        self.bump();
                    }
                } else {
                    self.expr();
                }
            }
        }
        self.expect(R_BRACK, "to close the array's length");
        self.eat(MUT_KW);
        self.ty();
        self.finish();
        self.leave();
    }

    /// `u32#16`, `u32#n`, `u32#(n + 1)`
    fn ranged_ty(&mut self) {
        self.start(RANGED_TYPE);
        self.bump();
        self.bump();
        if !self.follows_directly() {
            self.error("no space goes after the '#' of a ranged type: u32#16");
        }
        match self.current() {
            INT_NUMBER | IDENT => self.bump(),
            L_PAREN => {
                if self.enter() {
                    self.bump();
                    self.expr();
                    self.expect(R_PAREN, "to close the bound");
                    self.leave();
                }
            }
            _ => self.error(format!("expected the bound after '#', a number, a name or (an expression), found {}", self.found())),
        }
        self.finish();
    }

    /// `Vec(u32)`, `Ring(8, u32)`, `Map(K, Vec(V))`
    fn type_apply(&mut self) {
        self.start(TYPE_APPLY);
        items::name(self);
        if self.enter() {
            self.bump();
            while !self.at(R_PAREN) && !self.at(EOF) {
                self.start(TYPE_ARG);
                if self.at_type_start() {
                    self.ty();
                } else {
                    self.expr();
                }
                self.finish();
                if self.at(R_PAREN) || !self.expect(COMMA, "between type arguments") {
                    break;
                }
            }
            self.expect(R_PAREN, "to close the type arguments");
            self.leave();
        }
        self.finish();
    }

    /// `(T, U)`, `(x: f64, y: f64)`, `()`; a variant's payload where
    /// `nonempty`
    pub(crate) fn ty_tuple(&mut self, nonempty: bool) {
        if !self.enter() {
            return;
        }
        self.start(TUPLE_TYPE);
        self.bump();
        if nonempty && self.at(R_PAREN) {
            self.error("a variant's payload has at least one field: write the variant without parentheses");
        }
        while !self.at(R_PAREN) && !self.at(EOF) {
            self.start(FIELD);
            if self.at(IDENT) && self.nth_at(1, COLON) {
                items::name(self);
                self.bump();
            } else if self.at(COMPTIME_KW) {
                self.error("expected a type, found 'comptime': 'comptime' stands only in the parameters of a function or a generic type");
                self.bump();
            }
            self.ty();
            self.finish();
            if self.at(R_PAREN) || !self.expect(COMMA, "between fields") {
                break;
            }
        }
        self.expect(R_PAREN, "to close the type");
        self.finish();
        self.leave();
    }
}
