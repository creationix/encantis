//! Declarations: what a module and a test hold.

use super::{patterns, stmts, Parser};
use crate::kind::SyntaxKind::{self, *};

/// Whether a declaration can start at the current token
pub(crate) fn at_decl_start(p: &Parser) -> bool {
    match p.current() {
        IMPORT_KW | EXPORT_KW | FUNC_KW | INLINE_KW | TYPE_KW | ENUM_KW | DATA_KW | DEF_KW | GLOBAL_KW | MEMORY_KW => true,
        IDENT => at_test(p),
        _ => false,
    }
}

/// `test` followed by its name or its block starts a test
pub(crate) fn at_test(p: &Parser) -> bool {
    p.at_word("test") && matches!(p.nth(1), STRING | L_BRACE)
}

pub(crate) fn module(p: &mut Parser) {
    while !p.at(EOF) {
        if at_decl_start(p) {
            decl(p);
        } else {
            recover_to_decl(p);
        }
    }
}

/// Skips what cannot start a declaration, as one error
fn recover_to_decl(p: &mut Parser) {
    let message = if p.at(R_BRACE) {
        "a '}' that closes nothing".to_string()
    } else if stmts::at_statement_start(p) {
        format!("expected a declaration, found {}: statements stand in function bodies and tests", p.found())
    } else {
        format!("expected a declaration, found {}", p.found())
    };
    p.error(message);
    p.start(ERROR);
    let mut braces = 0u32;
    while !p.at(EOF) {
        if braces == 0 && at_decl_start(p) {
            break;
        }
        match p.current() {
            L_BRACE => braces += 1,
            R_BRACE => braces = braces.saturating_sub(1),
            _ => {}
        }
        p.bump();
    }
    p.finish();
}

pub(crate) fn decl(p: &mut Parser) {
    match p.current() {
        IMPORT_KW => import_decl(p),
        EXPORT_KW => export_decl(p),
        FUNC_KW | INLINE_KW => func_decl(p),
        TYPE_KW => type_decl(p),
        ENUM_KW => enum_decl(p),
        DATA_KW => def_like(p, DATA_DECL),
        DEF_KW => def_like(p, DEF_DECL),
        GLOBAL_KW => global_decl(p),
        MEMORY_KW => memory_decl(p),
        IDENT if at_test(p) => test_decl(p),
        _ => recover_to_decl(p),
    }
}

fn import_decl(p: &mut Parser) {
    p.start(IMPORT_DECL);
    p.bump();
    p.expect(STRING, "naming the module imported from");
    if p.at(L_PAREN) {
        if p.enter() {
            p.bump();
            while !p.at(R_PAREN) && !p.at(EOF) {
                if p.at(STRING) {
                    import_item(p);
                } else {
                    p.error_and_bump(format!("expected the name of an import in quotes, found {}", p.found()));
                }
            }
            p.expect(R_PAREN, "to close the imports");
            p.leave();
        }
    } else {
        import_item(p);
    }
    p.finish();
}

fn import_item(p: &mut Parser) {
    p.start(IMPORT_ITEM);
    p.expect(STRING, "naming what is imported");
    match p.current() {
        FUNC_KW => {
            p.bump();
            if p.at(TYPE_IDENT) {
                // A generic type: `func Vec(comptime T: type) -> type`
                name(p);
                param_list(p);
                p.expect(THIN_ARROW, "before 'type'");
                p.expect(TYPE_KW, "as the result of a generic type");
            } else {
                if p.at(IDENT) {
                    name(p);
                }
                signature(p);
            }
        }
        GLOBAL_KW => {
            p.bump();
            if p.at(IDENT) {
                name(p);
            } else {
                p.error(format!("expected the global's name, found {}", p.found()));
            }
            type_annot(p, true);
        }
        _ => p.error(format!("expected 'func' or 'global' after the imported name, found {}", p.found())),
    }
    p.finish();
}

fn export_decl(p: &mut Parser) {
    p.start(EXPORT_DECL);
    p.bump();
    p.eat(STRING);
    match p.current() {
        FUNC_KW | INLINE_KW => func_decl(p),
        GLOBAL_KW => global_decl(p),
        MEMORY_KW => memory_decl(p),
        _ => p.error(format!("expected 'func', 'global' or 'memory' after 'export', found {}", p.found())),
    }
    p.finish();
}

/// A name being declared
pub(crate) fn name(p: &mut Parser) {
    p.start(NAME);
    p.bump();
    p.finish();
}

pub(crate) fn func_decl(p: &mut Parser) {
    if p.at(FUNC_KW) && p.nth_at(1, TYPE_IDENT) {
        type_func_decl(p);
        return;
    }
    p.start(FUNC_DECL);
    p.eat(INLINE_KW);
    p.expect(FUNC_KW, "");
    if p.at(IDENT) {
        name(p);
    } else if p.at(TYPE_IDENT) {
        p.error("a function's name starts with a lower-case letter");
        name(p);
    }
    signature(p);
    body(p, "the function's body");
    p.finish();
}

/// `func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32)`
fn type_func_decl(p: &mut Parser) {
    p.start(TYPE_FUNC_DECL);
    p.bump();
    name(p);
    param_list(p);
    p.expect(THIN_ARROW, "before 'type'");
    p.expect(TYPE_KW, "as the result of a generic type");
    if p.expect(FAT_ARROW, "before the type a generic type is") {
        p.ty();
    }
    p.finish();
}

/// A function's parameters and result: `(a: i32) -> i32`, or the plain form
/// with one unnamed input, `i32 -> i32`
pub(crate) fn signature(p: &mut Parser) {
    if p.at(L_PAREN) {
        param_list(p);
    } else if p.at_type_start() {
        // The plain form: the input is a base type, not a function type
        p.start(PARAM_LIST);
        p.start(PARAM);
        p.base_ty();
        p.finish();
        p.finish();
    } else {
        p.error(format!("expected the parameter list, found {}", p.found()));
    }
    if p.at(THIN_ARROW) {
        p.start(RET_TYPE);
        p.bump();
        p.ty();
        p.finish();
    }
}

pub(crate) fn param_list(p: &mut Parser) {
    p.start(PARAM_LIST);
    if !p.at(L_PAREN) {
        p.error(format!("expected '(' to open the parameter list, found {}", p.found()));
        p.finish();
        return;
    }
    if p.enter() {
        p.bump();
        while !p.at(R_PAREN) && !p.at(EOF) {
            param(p);
            if !p.at(R_PAREN) && !p.expect(COMMA, "between parameters") {
                if matches!(p.current(), L_BRACE | FAT_ARROW | THIN_ARROW) {
                    break;
                }
                p.start(ERROR);
                p.bump();
                p.finish();
            }
        }
        p.expect(R_PAREN, "to close the parameter list");
        p.leave();
    }
    p.finish();
}

fn param(p: &mut Parser) {
    p.start(PARAM);
    p.eat(COMPTIME_KW);
    if matches!(p.current(), IDENT | TYPE_IDENT) && p.nth_at(1, COLON) {
        name(p);
        p.bump();
        if !p.eat(TYPE_KW) {
            p.ty();
        }
    } else if p.at_type_start() {
        p.ty();
    } else {
        p.error(format!("expected a parameter, found {}", p.found()));
    }
    p.finish();
}

/// `: Type`, which `required` asks for
pub(crate) fn type_annot(p: &mut Parser, required: bool) {
    if p.at(COLON) {
        p.start(TYPE_ANNOT);
        p.bump();
        p.ty();
        p.finish();
    } else if required {
        p.error(format!("expected ':' and a type, found {}", p.found()));
    }
}

/// A block, or `=> expression`
pub(crate) fn body(p: &mut Parser, what: &str) {
    match p.current() {
        L_BRACE => stmts::block(p),
        FAT_ARROW => {
            p.start(ARROW_BODY);
            p.bump();
            p.expr();
            p.finish();
        }
        _ => p.error(format!("expected '{{' or '=>' to start {what}, found {}", p.found())),
    }
}

pub(crate) fn type_decl(p: &mut Parser) {
    p.start(TYPE_DECL);
    p.bump();
    if p.at(TYPE_IDENT) {
        name(p);
    } else if p.at(IDENT) {
        p.error("a type's name starts with a capital letter");
        name(p);
    } else {
        p.error(format!("expected the type's name, found {}", p.found()));
    }
    if p.expect(EQ, "before the type") {
        if p.at_word("host") && !p.nth_at(1, THIN_ARROW) {
            p.start(HOST_TYPE);
            p.bump();
            p.finish();
        } else {
            p.ty();
        }
    }
    p.finish();
}

pub(crate) fn enum_decl(p: &mut Parser) {
    p.start(ENUM_DECL);
    p.bump();
    if p.at(TYPE_IDENT) {
        name(p);
    } else {
        p.error(format!("expected the enum's name, a capitalised name, found {}", p.found()));
    }
    if p.at(L_PAREN) {
        p.error("an enum has no type parameters");
    }
    if p.at(L_BRACE) && p.enter() {
        p.bump();
        while !p.at(R_BRACE) && !p.at(EOF) {
            if p.at(TYPE_IDENT) {
                p.start(ENUM_VARIANT);
                name(p);
                if p.at(L_PAREN) {
                    p.ty_tuple(true);
                }
                p.eat(COMMA);
                p.finish();
            } else {
                p.error_and_bump(format!("expected a variant, a capitalised name, found {}", p.found()));
            }
        }
        p.expect(R_BRACE, "to close the enum");
        p.leave();
    } else {
        p.error(format!("expected '{{' to open the enum's variants, found {}", p.found()));
    }
    p.finish();
}

fn def_like(p: &mut Parser, kind: SyntaxKind) {
    p.start(kind);
    p.bump();
    if p.at(IDENT) {
        name(p);
    } else {
        p.error(format!("expected a name, found {}", p.found()));
    }
    type_annot(p, false);
    if p.expect(EQ, "before the value") {
        p.expr();
    }
    p.finish();
}

fn global_decl(p: &mut Parser) {
    p.start(GLOBAL_DECL);
    p.bump();
    patterns::pattern(p);
    type_annot(p, false);
    if p.eat(EQ) {
        p.expr();
    }
    p.finish();
}

fn memory_decl(p: &mut Parser) {
    p.start(MEMORY_DECL);
    p.bump();
    if p.eat(INT_NUMBER) {
        p.eat(INT_NUMBER);
    }
    p.finish();
}

pub(crate) fn test_decl(p: &mut Parser) {
    p.start(TEST_DECL);
    p.bump_any();
    p.eat(STRING);
    if p.at(L_BRACE) && p.enter() {
        p.start(TEST_BODY);
        p.bump();
        while !p.at(R_BRACE) && !p.at(EOF) {
            match p.current() {
                IMPORT_KW | DATA_KW | DEF_KW | FUNC_KW | INLINE_KW => decl(p),
                IDENT if at_test(p) => test_decl(p),
                EXPORT_KW => p.error_and_bump("'export' stands at module level only: a test exports nothing"),
                _ if stmts::at_statement_start(p) => stmts::statement(p),
                _ => stmts::recover_in_block(p),
            }
        }
        p.expect(R_BRACE, "to close the test");
        p.finish();
        p.leave();
    } else {
        p.error(format!("expected '{{' to open the test, found {}", p.found()));
    }
    p.finish();
}
