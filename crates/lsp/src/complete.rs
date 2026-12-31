//! What can be written at a place: after a dot the members of the value
//! before it and the functions that take it first, and elsewhere the names
//! that are seen there and the words of the language.

use std::collections::HashSet;

use encantis_core::sema::names::Kind;
use encantis_core::sema::offered::Part;
use encantis_core::syntax::lexer::{lex, Kw, Tok, Token, P};
use encantis_core::syntax::parser::PRIMITIVES;
use encantis_core::syntax::read;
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

/// What stands for the name that is being written, so that its line reads.
const WRITTEN: &str = "being_written";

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
    let text = format!("{}{WRITTEN}{}", &source[..start], &source[end..]);
    let tokens = lex(&text);
    // (in a comment or in a literal nothing is a name)
    let here = tokens.iter().position(|token| token.span.start as usize == start && token.span.text(&text) == WRITTEN)?;
    let before = here.checked_sub(1).map(|i| &tokens[i]);
    if before.is_some_and(|token| token.kind == Tok::P(P::Dot)) {
        return members(document, &text, start as u32);
    }
    Some(names(document, &text, start as u32, &tokens[..here]))
}

fn members(document: &Document, text: &str, at: u32) -> Option<Items> {
    let options = Options { tests: true, asked: Some(at), ..Options::default() };
    let compiled = compile_tree(&read(text).ast, text, options);
    let (types, offered) = (&compiled.program.types, compiled.offered?);
    let mut items = Items::default();
    for (name, part, ty) in &offered.parts {
        let ty = types.show(*ty);
        match part {
            Part::Field => items.add(0, name, Shown::Field, Some(ty), None),
            Part::Whole => items.add(1, name, Shown::Operator, Some(ty), None),
            Part::View => items.add(3, name, Shown::TypeParameter, Some(format!("{ty}: the memory read as {name}")), None),
        }
    }
    // The declarations are where they are in the text as it is but for those
    // after the name that is written: they are asked for in that text
    let read = document.with(text.to_string());
    for &declared in &offered.methods {
        let name = read.names().declared.iter().find(|name| name.at.start == declared).map(|name| name.at.text(text));
        if let Some(name) = name {
            items.add(2, name, Shown::Method, line(&read, name, declared, declared), comment(&read, declared));
        }
    }
    Some(items)
}

fn names(document: &Document, text: &str, at: u32, before: &[Token]) -> Items {
    let source = document.source();
    let ast = &document.reading().ast;
    let mut items = Items::default();
    let last = before.last();
    // After a value on its line, what makes another of it
    let value = |token: &Token| match token.kind {
        Tok::P(P::RParen | P::RBracket | P::RBrace) | Tok::Ident | Tok::TypeIdent => true,
        Tok::P(P::Star) => before.len() > 1 && before[before.len() - 2].kind == Tok::P(P::Dot),
        Tok::Kw(Kw::True | Kw::False | Kw::None) => true,
        Tok::Kw(_) | Tok::P(_) => false,
        _ => true,
    };
    let on_its_line = |token: &&Token| !text[token.span.end as usize..at as usize].contains('\n');
    if last.filter(on_its_line).is_some_and(value) {
        for word in [Kw::As, Kw::To, Kw::Asbits, Kw::Within].map(Kw::text) {
            items.add(0, word, Shown::Keyword, None, meaning(word));
        }
    }
    let mut seen: Vec<_> = scope::scopes(ast, source.len() as u32);
    seen.retain(|seen| seen.within.start <= at && at <= seen.within.end);
    // A `break` goes to a `do` or a loop, and a `continue` to a loop
    let to = last.map(|token| token.kind);
    for label in seen.iter().rev().filter(|seen| seen.kind == Kind::Label) {
        let is_loop = source[..label.name.span.start as usize].trim_end().ends_with("loop");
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
            Kind::Type if source[..declared as usize].trim_end().ends_with("enum") => Shown::Enum,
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
