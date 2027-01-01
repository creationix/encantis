//! What can be written at a place: after a dot the members of the value
//! before it and the functions that take it first, and elsewhere the names
//! that are seen there and the words of the language.

use std::collections::HashSet;

use encantis_core::sema::names::Kind;
use encantis_core::sema::offered;
use encantis_core::span::Span;
use encantis_core::syntax::ast::{Decl, DeclKind, Stmt, StmtKind};
use encantis_core::syntax::lexer::{Kw, Tok, Token, P};
use encantis_core::syntax::parser::PRIMITIVES;
use encantis_core::syntax::walk::Part;
use encantis_core::{compile_tree, Options};
use serde_json::{json, Value};

use crate::document::Document;
use crate::hover::{comment, line};
use crate::scope;
use crate::words::{BUILTINS, MEANT};

/// What an item is shown as (`CompletionItemKind`).
#[derive(Clone, Copy)]
enum Shown {
    Method = 2,
    Function = 3,
    Field = 5,
    Variable = 6,
    Enum = 13,
    Keyword = 14,
    Reference = 18,
    EnumMember = 20,
    Constant = 21,
    Struct = 22,
    Operator = 24,
    TypeParameter = 25,
}

/// What stands for the name that is being written, so that its line reads:
/// the name of a value or of a type.
const WRITTEN: [&str; 2] = ["being_written", "Being_written"];

/// The items of an answer, each name once.
#[derive(Default)]
struct Items {
    known: HashSet<String>,
    all: Vec<Value>,
}

impl Items {
    /// `group`: which come first.
    fn add(&mut self, group: u8, name: &str, shown: Shown, detail: Option<String>, does: Option<String>) {
        if !self.known.insert(name.to_string()) {
            return;
        }
        let mut item = json!({ "label": name, "kind": shown as u32, "sortText": format!("{group}{name}") });
        if let Some(detail) = detail {
            item["detail"] = json!(detail);
        }
        if let Some(does) = does {
            item["documentation"] = json!({ "kind": "markdown", "value": does });
        }
        self.all.push(item);
    }
}

pub fn completion(document: &Document, params: &Value) -> Value {
    completed(document, params).unwrap_or_default().all.into()
}

fn completed(document: &Document, params: &Value) -> Option<Items> {
    let (source, at) = (document.source(), document.place(params)? as usize);
    let in_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let start = source[..at].trim_end_matches(in_word).len();
    let end = source.len() - source[at..].trim_start_matches(in_word).len();
    // (a number is no name)
    if source[start..].starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let [value, ty] = WRITTEN.map(|written| document.with(format!("{}{written}{}", &source[..start], &source[end..])));
    // (in a comment or in a literal nothing is a name)
    let start = start as u32;
    value.after(start).filter(|token| token.span.start == start && token.kind == Tok::Ident)?;
    if value.before(start).is_some_and(|token| token.kind == Tok::P(P::Dot)) {
        return members(&value, start);
    }
    // (`brand` and the `u32` of `u32#8` are words, and a name of neither)
    let word = (start < end as u32).then_some(document);
    let read = [&value, &ty].into_iter().chain(word).find(|read| reads(read, start));
    Some(names(read.unwrap_or(&value), start))
}

/// Whether what is written at a place reads.
fn reads(document: &Document, at: u32) -> bool {
    let ast = &document.reading().ast;
    let holds = |broken: &[Span]| broken.iter().any(|span| span.start <= at && at < span.end);
    let mut lost = holds(&ast.broken);
    ast.every(&mut |part| match part {
        Part::Block(block) => lost |= holds(&block.broken),
        Part::Decl(Decl { kind: DeclKind::Test(test), .. }) => lost |= holds(&test.broken),
        _ => {}
    });
    !lost
}

/// What is seen after the dot before the name that is written at a place.
fn members(document: &Document, at: u32) -> Option<Items> {
    let options = Options { tests: true, asked: Some(at), ..Options::default() };
    let compiled = compile_tree(&document.reading().ast, document.source(), options);
    let (types, offered) = (&compiled.program.types, compiled.offered?);
    let mut items = Items::default();
    for (name, part, ty) in &offered.parts {
        let ty = types.show(*ty);
        match part {
            offered::Part::Field => items.add(0, name, Shown::Field, Some(ty), None),
            offered::Part::Whole => items.add(1, name, Shown::Operator, Some(ty), None),
            offered::Part::View => items.add(3, name, Shown::TypeParameter, Some(format!("{ty}: the memory read as {name}")), None),
        }
    }
    for &declared in &offered.methods {
        if let Some(name) = document.names().declaration(declared).map(|name| name.at.text(document.source())) {
            items.add(2, name, Shown::Method, line(document, name, declared, declared), comment(document, declared));
        }
    }
    Some(items)
}

/// What is seen where the name is that is written at a place.
fn names(document: &Document, at: u32) -> Items {
    let ast = &document.reading().ast;
    let mut items = Items::default();
    let last = document.before(at);
    // After a value on its line, what makes another of it
    let value = |token: &Token| match token.kind {
        Tok::P(P::RParen | P::RBracket | P::RBrace) | Tok::Ident | Tok::TypeIdent => true,
        Tok::P(P::Star) => document.before(token.span.start).is_some_and(|token| token.kind == Tok::P(P::Dot)),
        Tok::Kw(Kw::True | Kw::False | Kw::None) => true,
        Tok::Kw(_) | Tok::P(_) => false,
        _ => true,
    };
    let on_its_line = |_: &&Token| document.after(at).is_some_and(|written| !written.newline_before);
    if last.filter(on_its_line).is_some_and(value) {
        for word in [Kw::As, Kw::To, Kw::Asbits, Kw::Within].map(Kw::text) {
            items.add(0, word, Shown::Keyword, None, meaning(word));
        }
    }
    let mut seen: Vec<_> = scope::scopes(ast, document.source().len() as u32);
    // (it may be written where a name is declared)
    seen.retain(|seen| seen.within.start <= at && at <= seen.within.end && seen.name.span.start != at);
    let (mut enums, mut loops) = (HashSet::new(), HashSet::new());
    ast.every(&mut |part| match part {
        Part::Decl(Decl { kind: DeclKind::Enum(decl), .. }) => drop(enums.insert(decl.name.span.start)),
        Part::Stmt(Stmt { kind: StmtKind::Loop { label: Some(label), .. }, .. }) => drop(loops.insert(label.span.start)),
        _ => {}
    });
    // A `break` goes to a `do` or a loop, and a `continue` to a loop
    let to = last.map(|token| token.kind);
    for label in seen.iter().rev().filter(|seen| seen.kind == Kind::Label) {
        let is_loop = loops.contains(&label.name.span.start);
        if to == Some(Tok::Kw(Kw::Break)) || to == Some(Tok::Kw(Kw::Continue)) && is_loop {
            let word = if is_loop { "loop" } else { "do" };
            items.add(0, &label.name.text, Shown::Reference, Some(format!("{word} {}", label.name.text)), None);
        }
    }
    for seen in seen.iter().rev().filter(|seen| seen.kind != Kind::Label) {
        let (name, declared) = (&seen.name.text, seen.name.span.start);
        let shown = match seen.kind {
            Kind::Func => Shown::Function,
            Kind::Global | Kind::Variable => Shown::Variable,
            Kind::Def | Kind::Data => Shown::Constant,
            Kind::Variant => Shown::EnumMember,
            Kind::Param if seen.name.text.starts_with(|c: char| c.is_ascii_uppercase()) => Shown::TypeParameter,
            Kind::Param | Kind::Field | Kind::Label => Shown::Variable,
            Kind::Type if enums.contains(&declared) => Shown::Enum,
            Kind::Type => Shown::Struct,
        };
        let group = if seen.within.start == 0 { 1 } else { 0 };
        items.add(group, name, shown, line(document, name, declared, declared), comment(document, declared).filter(|_| group == 1));
    }
    for (name, signature, does) in BUILTINS {
        items.add(2, name, Shown::Function, Some(signature.to_string()), Some(does.to_string()));
    }
    for name in PRIMITIVES {
        items.add(3, name, Shown::Keyword, meaning(name), None);
    }
    // (two words are kept from what the language had)
    let words = Kw::ALL.iter().filter(|word| !matches!(word, Kw::Match | Kw::Set)).map(|word| word.text());
    for word in words.chain(["assert", "test", "unreachable"]) {
        items.add(4, word, Shown::Keyword, None, None);
    }
    items
}

fn meaning(word: &str) -> Option<String> {
    MEANT.iter().find(|(name, _)| *name == word).map(|(_, said)| said.to_string())
}
