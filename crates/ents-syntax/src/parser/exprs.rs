//! Expressions, by precedence climbing (grammar.md, "Precedence").

use super::{items, patterns, stmts::can_start_expr, Parser};
use crate::kind::{is_primitive_type_name, is_unsigned_type_name, SyntaxKind, SyntaxKind::*};

/// Precedence levels, loosest first
const OR: u8 = 2;
const AND: u8 = 3;
const NOT: u8 = 4;

fn infix_level(kind: SyntaxKind) -> Option<u8> {
    Some(match kind {
        PIPE2 => OR,
        AMP2 => AND,
        EQ2 | NEQ | LT | GT | LTEQ | GTEQ => 5,
        PIPE => 6,
        CARET => 7,
        AMP => 8,
        SHL | SHR | ROTL | ROTR => 9,
        PLUS | MINUS | PLUS_PIPE | MINUS_PIPE => 10,
        STAR | SLASH | PERCENT | STAR_PIPE => 11,
        _ => return None,
    })
}

impl Parser<'_> {
    /// `Expr`: a coalescing expression, `a ?? b`, or an `||` chain
    pub(crate) fn expr(&mut self) {
        if !self.descend() {
            return;
        }
        if !can_start_expr(self.current()) {
            self.expr_missing();
            self.ascend();
            return;
        }
        let cp = self.checkpoint();
        let plain = self.bin_expr(OR);
        if self.at(QUESTION2) {
            if !plain {
                self.error("the left side of '??' is one operand (an index, a call, a member or a name): put an expression in parentheses");
            }
            self.start_at(cp, BIN_EXPR);
            self.bump();
            self.bin_expr(OR);
            self.finish();
            if self.at(QUESTION2) {
                self.error("'??' does not chain: write a ?? (b ?? c)");
            }
        }
        self.ascend();
    }

    fn expr_missing(&mut self) {
        match self.current() {
            PIPE | PIPE2 => self.error("Encantis has no lambda: declare a nested function, `func f(x: u32) -> bool => ...`, and pass its name"),
            FUNC_KW => self.error("a function is not an expression: declare it as a statement, `func f(x: u32) -> u32 => ...`, and use its name"),
            _ => self.error(format!("expected an expression, found {}", self.found())),
        }
        // A token no construct can continue with is skipped, so the caller
        // does not stop at it again
        if matches!(self.current(), PIPE | PIPE2 | FUNC_KW | QUESTION | QUESTION2 | HASH | ERROR_TOKEN | DOT | DOT2 | STAR | SLASH | PERCENT) {
            self.start(ERROR);
            self.bump();
            self.finish();
        }
    }

    /// Operators of level `min` and tighter. Whether what was parsed is a
    /// single postfix expression (no operator applied), which `??` asks of
    /// its left side.
    fn bin_expr(&mut self, min: u8) -> bool {
        let cp = self.checkpoint();
        let mut plain;
        if self.at(BANG) {
            if min > NOT {
                self.error("'!' binds more loosely than comparisons and arithmetic: write (!x)");
            }
            if !self.enter() {
                return false;
            }
            self.start(PREFIX_EXPR);
            self.bump();
            self.bin_expr(NOT);
            self.finish();
            self.leave();
            plain = false;
        } else {
            plain = self.unary_expr();
        }
        while let Some(level) = infix_level(self.current()) {
            if level < min {
                break;
            }
            self.start_at(cp, BIN_EXPR);
            self.bump();
            if self.at(BANG) && level > NOT {
                self.error("'!' binds more loosely than comparisons and arithmetic: write (!x)");
                self.bin_expr(NOT);
            } else {
                self.bin_expr(level + 1);
            }
            self.finish();
            plain = false;
        }
        plain
    }

    /// Prefix operators `-`, `~`, `&`, `mut`, then a cast
    fn unary_expr(&mut self) -> bool {
        match self.current() {
            MINUS | TILDE | AMP | AMP2 | MUT_KW => {
                if !self.enter() {
                    return false;
                }
                self.start(PREFIX_EXPR);
                self.bump();
                if can_start_expr(self.current()) && !self.at(BANG) {
                    self.unary_expr();
                } else {
                    self.expr_missing();
                }
                self.finish();
                self.leave();
                false
            }
            _ => self.cast_expr(),
        }
    }

    /// `x as T` and `x:T`, which bind more tightly than a prefix
    fn cast_expr(&mut self) -> bool {
        let cp = self.checkpoint();
        self.postfix_expr();
        match self.current() {
            AS_KW => {
                self.start_at(cp, CAST_EXPR);
                self.bump();
                self.ty();
                self.finish();
                false
            }
            COLON => {
                self.start_at(cp, ANNOT_EXPR);
                self.bump();
                self.ty();
                self.finish();
                false
            }
            _ => true,
        }
    }

    /// A primary expression and its suffixes: members, indexes, calls
    fn postfix_expr(&mut self) {
        let cp = self.checkpoint();
        self.primary();
        loop {
            match self.current() {
                DOT => {
                    self.bump();
                    match self.current() {
                        IDENT | INT_NUMBER | STAR => self.bump(),
                        TYPE_IDENT => {
                            self.error("a member's name starts with a lower-case letter");
                            self.bump();
                        }
                        _ => self.error(format!("expected a member's name after '.', found {}", self.found())),
                    }
                    self.start_at(cp, MEMBER_EXPR);
                    self.finish();
                }
                L_BRACK if self.index_follows() => {
                    if !self.enter() {
                        return;
                    }
                    self.bump();
                    let mut kind = INDEX_EXPR;
                    if self.at(DOT2) {
                        kind = RANGE_INDEX_EXPR;
                        self.bump();
                        if !self.at(R_BRACK) {
                            self.expr();
                        }
                    } else {
                        self.expr();
                        if self.eat(DOT2) {
                            kind = RANGE_INDEX_EXPR;
                            if !self.at(R_BRACK) {
                                self.expr();
                            }
                        }
                    }
                    self.expect(R_BRACK, "to close the index");
                    self.leave();
                    self.start_at(cp, kind);
                    self.finish();
                }
                L_PAREN => {
                    self.start_at(cp, CALL_EXPR);
                    self.arg_list();
                    self.finish();
                }
                _ => break,
            }
        }
    }

    /// Whether the `[` here opens an index or a range, and not an array
    /// literal that starts the next statement (`(at: p)` and `[a, b]` on the
    /// line after): an index holds no `,` or `;` and is not empty. The
    /// grammar is a PEG, where a suffix that does not match is not taken.
    fn index_follows(&self) -> bool {
        let mut depth = 0u32;
        let mut n = 0;
        loop {
            match self.nth(n) {
                L_BRACK | L_PAREN | L_BRACE | TEMPLATE_HEAD => depth += 1,
                R_BRACK | R_PAREN | R_BRACE | TEMPLATE_TAIL => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return n > 1;
                    }
                }
                COMMA | SEMI if depth == 1 => return false,
                EOF => return true,
                _ => {}
            }
            n += 1;
        }
    }

    fn primary(&mut self) {
        match self.current() {
            k if k.is_literal() => {
                self.start(LITERAL);
                self.bump();
                self.finish();
            }
            TEMPLATE_FULL => {
                self.start(TEMPLATE_EXPR);
                self.bump();
                self.finish();
            }
            TEMPLATE_HEAD => self.template(),
            IDENT => {
                self.start(NAME_REF);
                self.bump();
                self.finish();
            }
            TYPE_IDENT => {
                self.start(TYPE_NAME_REF);
                self.bump();
                self.finish();
            }
            L_PAREN => self.paren_or_tuple(),
            L_BRACK => self.array_literal(),
            IF_KW => self.if_expr(),
            MATCH_KW => self.match_expr(),
            SIZEOF_KW => {
                self.start(SIZEOF_EXPR);
                self.bump();
                if !self.eat(DATA_KW) && self.expect(L_PAREN, "after 'sizeof'") {
                    self.ty();
                    self.expect(R_PAREN, "to close 'sizeof'");
                }
                self.finish();
            }
            _ => self.expr_missing(),
        }
    }

    fn template(&mut self) {
        self.start(TEMPLATE_EXPR);
        if self.enter() {
            self.bump();
            loop {
                self.expr();
                match self.current() {
                    TEMPLATE_MIDDLE => self.bump(),
                    TEMPLATE_TAIL => {
                        self.bump();
                        break;
                    }
                    _ => {
                        self.error(format!("expected '}}' to close the template's '${{', found {}", self.found()));
                        break;
                    }
                }
            }
            self.leave();
        }
        self.finish();
    }

    /// `()`, `(e)`, `(a, b)`, `(x: 1, y:)`
    fn paren_or_tuple(&mut self) {
        let cp = self.checkpoint();
        if !self.enter() {
            return;
        }
        self.bump();
        let mut count = 0;
        let mut named = false;
        let mut comma = false;
        while !self.at(R_PAREN) && !self.at(EOF) {
            named |= self.arg();
            count += 1;
            if self.at(R_PAREN) {
                break;
            }
            if !self.expect(COMMA, "between the elements") {
                break;
            }
            comma = true;
        }
        self.expect(R_PAREN, "to close the parenthesis");
        self.leave();
        let kind = if count == 1 && !named && !comma { PAREN_EXPR } else { TUPLE_EXPR };
        self.start_at(cp, kind);
        self.finish();
    }

    /// A call's arguments
    fn arg_list(&mut self) {
        self.start(ARG_LIST);
        if self.enter() {
            self.bump();
            while !self.at(R_PAREN) && !self.at(EOF) {
                self.arg();
                if self.at(R_PAREN) {
                    break;
                }
                if !self.expect(COMMA, "between arguments") {
                    break;
                }
            }
            self.expect(R_PAREN, "to close the arguments");
            self.leave();
        }
        self.finish();
    }

    /// An argument or an element of a tuple or struct literal: `e`, `name: e`,
    /// `name:`, or a type (`[]u8`, `(u32) -> u32`). Whether it has a name.
    fn arg(&mut self) -> bool {
        self.start(ARG);
        let named = self.at(IDENT) && self.nth_at(1, COLON);
        if named {
            items::name(self);
            self.bump();
            if !matches!(self.current(), COMMA | R_PAREN) {
                self.arg_value();
            }
        } else {
            self.arg_value();
        }
        if self.at(FAT_ARROW) {
            self.error("Encantis has no lambda: declare a nested function, `func f(x: u32) -> u32 => ...`, and pass its name");
        }
        self.finish();
        named
    }

    fn arg_value(&mut self) {
        if self.at_type_only_start() {
            self.start(TYPE_EXPR);
            self.ty();
            self.finish();
            return;
        }
        let cp = self.checkpoint();
        self.expr();
        if self.at(THIN_ARROW) {
            // A function type whose inputs were read as an expression:
            // `(u32) -> u32`, `u32 -> u32`
            self.start_at(cp, FUNC_TYPE);
            self.bump();
            self.ty();
            self.finish();
            self.start_at(cp, TYPE_EXPR);
            self.finish();
        }
    }

    /// Whether a type that no expression can be starts here: `?T`, `*T`,
    /// `[]T`, `[*]T`, `[N]T`, `u8#n`, `^T`
    fn at_type_only_start(&self) -> bool {
        match self.current() {
            QUESTION | STAR | CARET => true,
            IDENT => is_unsigned_type_name(self.current_text()) && self.nth_at(1, HASH) && self.nth_adjacent(1),
            L_BRACK => {
                // Brackets, one group after another, then a type
                let mut n = 0;
                loop {
                    if !self.nth_at(n, L_BRACK) {
                        break;
                    }
                    let mut depth = 0u32;
                    loop {
                        match self.nth(n) {
                            L_BRACK => depth += 1,
                            R_BRACK => {
                                depth -= 1;
                                if depth == 0 {
                                    n += 1;
                                    break;
                                }
                            }
                            EOF => return false,
                            _ => {}
                        }
                        n += 1;
                    }
                }
                if self.nth_at(n, MUT_KW) {
                    n += 1;
                }
                match self.nth(n) {
                    TYPE_IDENT | STAR | QUESTION | L_BRACK | L_PAREN | CARET | INT_KW | FLOAT_KW => true,
                    IDENT => {
                        let text = self.nth_text(n);
                        is_primitive_type_name(text) || text == "host"
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// `[a, b, c]` or `[value; count]`
    fn array_literal(&mut self) {
        let cp = self.checkpoint();
        if !self.enter() {
            return;
        }
        self.bump();
        let mut kind = ARRAY_EXPR;
        if !self.at(R_BRACK) {
            self.expr();
            if self.eat(SEMI) {
                kind = REPEAT_EXPR;
                self.expr();
            } else {
                while self.eat(COMMA) {
                    if self.at(R_BRACK) {
                        break;
                    }
                    self.expr();
                }
            }
        }
        self.expect(R_BRACK, "to close the array");
        self.leave();
        self.start_at(cp, kind);
        self.finish();
    }

    fn if_expr(&mut self) {
        self.start(IF_EXPR);
        self.bump();
        self.condition();
        items::body(self, "the branch");
        while self.at(ELIF_KW) {
            self.start(ELIF_BRANCH);
            self.bump();
            self.condition();
            items::body(self, "the branch");
            self.finish();
        }
        if self.at(ELSE_KW) {
            self.start(ELSE_BRANCH);
            self.bump();
            if self.at(IF_KW) {
                self.error("write 'elif', not 'else if'");
            }
            items::body(self, "the branch");
            self.finish();
        }
        self.finish();
    }

    /// The condition of an `if` or `elif`: an expression, or `let pattern = e`
    fn condition(&mut self) {
        if self.at(LET_KW) {
            self.start(LET_COND);
            self.bump();
            patterns::match_pattern(self);
            if self.expect(EQ, "after the pattern") {
                self.expr();
            }
            self.finish();
        } else {
            self.expr();
        }
    }

    fn match_expr(&mut self) {
        self.start(MATCH_EXPR);
        self.bump();
        self.expr();
        if self.at(L_BRACE) && self.enter() {
            self.bump();
            while !self.at(R_BRACE) && !self.at(EOF) {
                let before = self.offset();
                self.start(MATCH_ARM);
                loop {
                    patterns::match_pattern(self);
                    if !self.eat(COMMA) {
                        break;
                    }
                }
                if self.at(IF_KW) {
                    self.error("a match arm has no guard: compare inside the arm");
                }
                if self.expect(FAT_ARROW, "after the arm's patterns") {
                    if self.at(L_BRACE) {
                        super::stmts::block(self);
                    } else {
                        self.expr();
                    }
                }
                self.eat(COMMA);
                self.finish();
                if self.offset() == before {
                    // Nothing was taken: skip a token so the loop goes on
                    self.start(ERROR);
                    self.bump();
                    self.finish();
                }
            }
            self.expect(R_BRACE, "to close the match");
            self.leave();
        } else {
            self.error(format!("expected '{{' to open the match's arms, found {}", self.found()));
        }
        self.finish();
    }
}
