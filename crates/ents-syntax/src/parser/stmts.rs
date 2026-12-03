//! Statements and blocks.

use super::{items, patterns, Parser};
use crate::kind::SyntaxKind::{self, *};

/// Whether an expression can start with this token
pub(crate) fn can_start_expr(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        INT_NUMBER
            | FLOAT_NUMBER
            | STRING
            | HEX_STRING
            | BASE64_STRING
            | CODEPOINT
            | TEMPLATE_FULL
            | TEMPLATE_HEAD
            | TRUE_KW
            | FALSE_KW
            | IDENT
            | TYPE_IDENT
            | L_PAREN
            | L_BRACK
            | IF_KW
            | MATCH_KW
            | SIZEOF_KW
            | MINUS
            | TILDE
            | AMP
            | AMP2
            | MUT_KW
            | BANG
    )
}

pub(crate) fn at_statement_start(p: &Parser) -> bool {
    matches!(
        p.current(),
        FUNC_KW | INLINE_KW | LET_KW | SET_KW | WHILE_KW | FOR_KW | LOOP_KW | RETURN_KW | BREAK_KW | CONTINUE_KW | DEFER_KW
    ) || can_start_expr(p.current())
}

pub(crate) fn block(p: &mut Parser) {
    p.start(BLOCK);
    if p.enter() {
        p.expect(L_BRACE, "");
        while !p.at(R_BRACE) && !p.at(EOF) {
            if at_statement_start(p) {
                statement(p);
            } else {
                recover_in_block(p);
            }
        }
        p.expect(R_BRACE, "to close the block");
        p.leave();
    }
    p.finish();
}

/// Skips what cannot start a statement, as one error
pub(crate) fn recover_in_block(p: &mut Parser) {
    let message = match p.current() {
        EXPORT_KW if matches!(p.nth(1), FUNC_KW | INLINE_KW | STRING) => super::hints::EXPORT_IN_BODY.to_string(),
        EXPORT_KW => "'export' stands at module level only, not in a body or a test".to_string(),
        TYPE_KW | ENUM_KW | GLOBAL_KW | MEMORY_KW | IMPORT_KW => format!("{} declarations stand at module level only", p.current().describe()),
        _ => format!("expected a statement or '}}', found {}", p.found()),
    };
    p.error(message);
    p.start(ERROR);
    p.bump();
    while !p.at(EOF) && !p.at(R_BRACE) && !at_statement_start(p) && !items::at_decl_start(p) {
        p.bump();
    }
    p.finish();
}

pub(crate) fn statement(p: &mut Parser) {
    if !p.descend() {
        return;
    }
    match p.current() {
        FUNC_KW | INLINE_KW => items::func_decl(p),
        LET_KW => let_stmt(p, LET_STMT),
        SET_KW => let_stmt(p, SET_STMT),
        WHILE_KW => {
            p.start(WHILE_STMT);
            p.bump();
            p.expr();
            items::body(p, "the loop's body");
            p.finish();
        }
        FOR_KW => for_stmt(p),
        LOOP_KW => {
            p.start(LOOP_STMT);
            p.bump();
            items::body(p, "the loop's body");
            p.finish();
        }
        RETURN_KW => {
            p.start(RETURN_STMT);
            p.bump();
            if can_start_expr(p.current()) {
                p.expr();
            }
            when_clause(p);
            p.finish();
        }
        BREAK_KW | CONTINUE_KW => {
            let kind = if p.at(BREAK_KW) { BREAK_STMT } else { CONTINUE_STMT };
            p.start(kind);
            p.bump();
            when_clause(p);
            p.finish();
        }
        DEFER_KW => {
            p.start(DEFER_STMT);
            p.bump();
            p.expr();
            p.finish();
        }
        IDENT if p.at_word("assert") && can_start_expr(p.nth(1)) => {
            p.start(ASSERT_STMT);
            p.bump_any();
            p.expr();
            if p.at(COMMA) {
                p.error("'assert' takes no message: write a comment beside it");
            }
            p.finish();
        }
        _ => expr_or_assign(p),
    }
    p.ascend();
}

fn when_clause(p: &mut Parser) {
    if p.at(WHEN_KW) {
        p.start(WHEN_CLAUSE);
        p.bump();
        p.expr();
        p.finish();
    }
}

fn expr_or_assign(p: &mut Parser) {
    let cp = p.checkpoint();
    p.expr();
    if p.current().is_assign_op() {
        p.start_at(cp, ASSIGN_STMT);
        p.bump();
        p.expr();
        p.finish();
    } else {
        p.start_at(cp, EXPR_STMT);
        p.finish();
    }
}

fn let_stmt(p: &mut Parser, kind: SyntaxKind) {
    p.start(kind);
    p.bump();
    if p.at(IDENT) && p.nth_at(1, COMMA) {
        p.start(MULTI_PAT);
        items::name(p);
        while p.eat(COMMA) {
            if p.at(IDENT) {
                items::name(p);
            } else {
                p.error(format!("expected a name, found {}", p.found()));
                break;
            }
        }
        p.finish();
        if p.expect(EQ, "before the value") {
            p.expr();
        }
    } else {
        patterns::pattern(p);
        items::type_annot(p, false);
        if kind == SET_STMT {
            if p.expect(EQ, "before the value") {
                p.expr();
            }
        } else if p.eat(EQ) {
            p.expr();
        }
    }
    p.finish();
}

fn for_stmt(p: &mut Parser) {
    p.start(FOR_STMT);
    p.bump();
    p.start(FOR_BINDING);
    if p.at(IDENT) {
        items::name(p);
        if p.eat(COMMA) {
            if p.at(IDENT) {
                items::name(p);
            } else {
                p.error(format!("expected the element's name after the index, found {}", p.found()));
            }
        }
    } else {
        p.error(format!("expected the loop variable's name, found {}", p.found()));
    }
    p.finish();
    p.expect(IN_KW, "after the loop variable");
    p.expr();
    items::body(p, "the loop's body");
    p.finish();
}
