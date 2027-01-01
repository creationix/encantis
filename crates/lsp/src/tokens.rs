//! Semantic tokens, as far as the syntax says them: the names that are
//! declared, each as what it is, the types that stand where a type does, and
//! the variants a pattern asks for. What a name in an expression is, is for
//! the checker to say, and is left to the editor's grammar until it does.

use encantis_core::order::sort_by_key;
use encantis_core::span::Span;
use encantis_core::syntax::ast::*;
use encantis_core::syntax::walk::Part;
use serde_json::{json, Value};

use crate::document::Document;

/// The kinds of a token, by the place of their names in the legend.
pub const TYPES: [&str; 8] = ["type", "function", "parameter", "variable", "property", "string", "number", "macro"];
const TYPE: u32 = 0;
const FUNCTION: u32 = 1;
const PARAMETER: u32 = 2;
const VARIABLE: u32 = 3;
const MACRO: u32 = 7;

/// The modifiers, each by the bit of its place in the legend.
pub const MODIFIERS: [&str; 5] = ["declaration", "readonly", "static", "defaultLibrary", "input"];
const DECLARATION: u32 = 1;
const READONLY: u32 = 2;
const STATIC: u32 = 4;
const INPUT: u32 = 16;

pub fn tokens(document: &Document) -> Value {
    let ast = &document.reading().ast;
    let mut found: Vec<(Span, u32, u32)> = Vec::new();
    ast.every(&mut |part| {
        let mut say = |name: &Name, kind: u32, modifiers: u32| found.push((name.span, kind, modifiers));
        match part {
            Part::Decl(decl) => match &decl.kind {
                DeclKind::Func(FuncDecl { name, sig, body, .. }) => {
                    name.iter().for_each(|name| say(name, FUNCTION, DECLARATION));
                    // The results of a block have names in it
                    if let (Some(result), Body::Block(_)) = (sig.result, body) {
                        if let TypeKind::Composite(fields) = &ast.ty(result).kind {
                            let names = fields.iter().filter_map(|field| field.name.as_ref());
                            names.for_each(|name| say(name, VARIABLE, DECLARATION));
                        }
                    }
                }
                DeclKind::TypeFunc(TypeFuncDecl { name, .. })
                | DeclKind::Type(TypeDecl { name, .. })
                | DeclKind::Enum(EnumDecl { name, .. }) => say(name, TYPE, DECLARATION),
                DeclKind::Data(DataDecl { name, .. }) | DeclKind::Def { name, .. } => say(name, MACRO, DECLARATION | READONLY),
                DeclKind::Global { pattern, .. } => bound(pattern, &mut |name| say(name, VARIABLE, DECLARATION | STATIC)),
                _ => {}
            },
            Part::Import(item) => match &item.kind {
                ImportKind::Func { name: Some(name), .. } => say(name, FUNCTION, DECLARATION),
                ImportKind::TypeFunc { name, .. } | ImportKind::Type(TypeDecl { name, .. }) => say(name, TYPE, DECLARATION),
                ImportKind::Global { name, .. } => say(name, VARIABLE, DECLARATION | STATIC),
                ImportKind::Def { name } => say(name, MACRO, DECLARATION | READONLY),
                // (what a name alone is, the other file says)
                ImportKind::Func { name: None, .. } | ImportKind::Name(_) => {}
            },
            Part::Param(param) => match &param.kind {
                ParamKind::Type { name, .. } => say(name, TYPE, DECLARATION),
                ParamKind::Value { name: Some(name), ty } => {
                    let function = param.comptime && matches!(ast.ty(*ty).kind, TypeKind::Func { .. });
                    let (kind, input) = if function { (FUNCTION, 0) } else { (PARAMETER, INPUT) };
                    say(name, kind, DECLARATION | input);
                }
                ParamKind::Value { name: None, .. } => {}
            },
            Part::Variant(variant) => say(&variant.name, MACRO, DECLARATION),
            Part::Type(TypeExpr { kind: TypeKind::Named(name) | TypeKind::Apply { name, .. }, .. }) => say(name, TYPE, 0),
            Part::Stmt(stmt) => match &stmt.kind {
                StmtKind::Let { pattern, .. } => bound(pattern, &mut |name| say(name, VARIABLE, DECLARATION)),
                StmtKind::For { index, value, .. } => {
                    let names = index.iter().chain([value]).filter_map(|name| name.name.as_ref());
                    names.for_each(|name| say(name, VARIABLE, DECLARATION));
                }
                _ => {}
            },
            Part::LetPattern(pattern) => match &pattern.kind {
                LetPatternKind::Constructor { name, elems } => {
                    say(name, MACRO, 0);
                    for elem in elems {
                        let (LetPatternElem::Named { binding, .. } | LetPatternElem::Positional(binding)) = elem;
                        binding.iter().for_each(|name| say(name, VARIABLE, DECLARATION));
                    }
                }
                LetPatternKind::Variant(name) => say(name, MACRO, 0),
                LetPatternKind::Binding(name) => name.iter().for_each(|name| say(name, VARIABLE, DECLARATION)),
            },
            _ => {}
        }
    });
    sort_by_key(&mut found, |(span, ..)| span.start);

    // Each token by how far it is from the one before it
    let mut data = Vec::new();
    let mut before = (0, 0);
    for (span, kind, modifiers) in found {
        let (line, character) = document.text.line_character(span.start);
        let length = document.text.line_character(span.end).1 - character;
        let from = if line == before.0 { before.1 } else { 0 };
        data.extend([(line - before.0) as u32, (character - from) as u32, length as u32, kind, modifiers]);
        before = (line, character);
    }
    json!({ "data": data })
}

/// The names a pattern binds.
pub fn bound<'a>(pattern: &'a Pattern, each: &mut dyn FnMut(&'a Name)) {
    match &pattern.kind {
        PatternKind::Name(name) => each(name),
        PatternKind::Discard => {}
        PatternKind::Tuple(elems) => {
            for elem in elems {
                match elem {
                    PatternElem::Named { binding, .. } => binding.iter().for_each(&mut *each),
                    PatternElem::Positional(inner) => bound(inner, each),
                }
            }
        }
    }
}
