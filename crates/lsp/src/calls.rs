//! What calls what: the signature of the function whose arguments a place is
//! in, and the calls to a function and from it.

use encantis_core::sema::names::{Kind, Thing};
use encantis_core::span::Span;
use encantis_core::syntax::ast::{Decl, DeclKind, FuncDecl, FuncSig, ImportItem, ImportKind};
use encantis_core::syntax::lexer::{lex, Kw, Tok, Token, P};
use encantis_core::syntax::parser::is_primitive;
use encantis_core::syntax::walk::Part;
use serde_json::{json, Value};

use crate::document::Document;
use crate::outline::{self, outline, Outline, Symbol};
use crate::scope;
use crate::words::BUILTINS;

/// What the function that a name stands for is declared with.
pub fn declared(document: &Document, at: u32) -> Option<&FuncSig> {
    let name = document.names().all.iter().find(|name| name.at.start == at && !name.label)?;
    let Thing::Declared(at) = name.thing else { return None };
    signature(document, at)
}

fn signature(document: &Document, declared: u32) -> Option<&FuncSig> {
    let mut found = None;
    document.reading().ast.every(&mut |part| {
        let (at, sig) = match part {
            Part::Decl(Decl { kind: DeclKind::Func(FuncDecl { name: Some(name), sig, .. }), .. }) => (name.span.start, sig),
            Part::Import(item @ ImportItem { kind: ImportKind::Func { name, sig }, .. }) => (item.called(name).span.start, sig),
            _ => return,
        };
        if at == declared {
            found = Some(sig);
        }
    });
    found
}

/// The call that a place is in the arguments of, by the brackets before it,
/// as its line seldom reads while it is written: the number of the token that
/// is the name called, and how many arguments are before the place.
fn around(tokens: &[Token], at: u32) -> Option<(usize, usize)> {
    let (mut depth, mut before) = (0, 0);
    for i in (0..tokens.partition_point(|token| token.span.end <= at)).rev() {
        match tokens[i].kind {
            Tok::P(P::RParen | P::RBracket | P::RBrace) => depth += 1,
            Tok::P(P::LParen) if depth == 0 => {
                let name = i.checked_sub(1)?;
                let declared = name > 0 && tokens[name - 1].kind == Tok::Kw(Kw::Func);
                return (matches!(tokens[name].kind, Tok::Ident | Tok::Kw(Kw::Sizeof)) && !declared).then_some((name, before));
            }
            Tok::P(P::LBracket | P::LBrace) if depth == 0 => return None,
            Tok::P(P::LParen | P::LBracket | P::LBrace) => depth -= 1,
            Tok::P(P::Comma) if depth == 0 => before += 1,
            _ => {}
        }
    }
    None
}

pub fn signature_help(document: &Document, params: &Value) -> Value {
    help(document, params).unwrap_or_default()
}

fn help(document: &Document, params: &Value) -> Option<Value> {
    let (source, ast) = (document.source(), &document.reading().ast);
    let tokens = lex(source);
    let (called, before) = around(&tokens, document.place(params)?)?;
    let word = |i: usize| tokens[i].span.text(source);
    let name = word(called);
    let method = called > 0 && tokens[called - 1].kind == Tok::P(P::Dot);
    let scopes = scope::scopes(ast, source.len() as u32);
    let sig = scope::seen(&scopes, name, tokens[called].span.start).and_then(|seen| signature(document, seen.name.span.start));
    let (params, result) = match sig {
        Some(sig) => {
            // The types a generic is given are written or left out
            let first = tokens.get(called + 2).is_some_and(|token| token.kind == Tok::TypeIdent || is_primitive(token.span.text(source)));
            let written = first && tokens.get(called + 3).is_some_and(|token| token.kind == Tok::P(P::Comma));
            let outline = Outline { ast, source };
            let shown = sig.params.iter().filter(|param| written || !param.comptime);
            (shown.map(|param| outline.param(param)).collect(), sig.result.map(|result| outline.ty(result)))
        }
        None => {
            let (_, signature, _) = BUILTINS.iter().find(|(builtin, ..)| *builtin == name)?;
            let (params, result) = signature.trim_start_matches('(').split_once(") -> ")?;
            (params.split(", ").map(String::from).collect::<Vec<_>>(), Some(result.to_string()))
        }
    };
    let result = result.filter(|result| result != "()").map_or(String::new(), |result| format!(" -> {result}"));
    let mut at = name.len() + 1;
    let place = |param: &String| {
        let from = at;
        at += param.len() + 2;
        json!({ "label": [from, from + param.len()] })
    };
    let places: Vec<Value> = params.iter().map(place).collect();
    // (of a method call the receiver is the first argument)
    let active = (before + usize::from(method)).min(params.len().saturating_sub(1));
    let signature = json!({ "label": format!("{name}({}){result}", params.join(", ")), "parameters": places });
    Some(json!({ "signatures": [signature], "activeSignature": 0, "activeParameter": active }))
}

// ------------------------------------------------------------ call hierarchy

/// A symbol of the outline as an item of the hierarchy.
fn item(document: &Document, symbol: &Symbol) -> Value {
    let mut item = symbol.shown(document);
    item["uri"] = json!(document.uri);
    item
}

/// The innermost symbol of an outline that holds a place, of those that can
/// call or be called.
fn holder(symbols: &[Symbol], at: u32) -> Option<&Symbol> {
    use outline::Kind::{EnumMember, Field, Module};
    let here = |symbol: &&Symbol| symbol.span.start <= at && at < symbol.span.end;
    let symbol = symbols.iter().find(here)?;
    holder(&symbol.inside, at).or(Some(symbol).filter(|symbol| !matches!(symbol.kind, EnumMember | Field | Module)))
}

/// Every place that names a function, but for where it is declared, with
/// where that is.
fn calls(document: &Document) -> impl Iterator<Item = (Span, u32)> + '_ {
    let names = document.names();
    names.all.iter().filter_map(|name| {
        let Thing::Declared(declared) = name.thing else { return None };
        (declared != name.at.start && names.kind(declared) == Some(Kind::Func)).then_some((name.at, declared))
    })
}

/// The function, or the test, whose name is at a place.
pub fn prepare(document: &Document, params: &Value) -> Value {
    let Some(at) = document.place(params) else { return Value::Null };
    let symbols = outline(document);
    let called = calls(document).find(|(name, _)| name.start <= at && at <= name.end).map(|(_, declared)| declared);
    let Some(symbol) = holder(&symbols, called.unwrap_or(at)) else { return Value::Null };
    let callable = matches!(symbol.kind, outline::Kind::Function | outline::Kind::Namespace);
    let named = called.is_some() || symbol.at.start <= at && at <= symbol.at.end;
    if callable && named {
        json!([item(document, symbol)])
    } else {
        Value::Null
    }
}

/// The calls that `picked` gives the other end of, by that end: each is one
/// answer, with all the places of its calls.
fn grouped(document: &Document, end: &str, picked: impl Fn(&[Symbol], Span, u32) -> Option<u32>) -> Value {
    let symbols = outline(document);
    let mut found: Vec<(u32, Vec<Value>)> = Vec::new();
    for (name, declared) in calls(document) {
        let Some(other) = picked(&symbols, name, declared) else { continue };
        let range = document.text.range(name);
        match found.iter_mut().find(|(known, _)| *known == other) {
            Some((_, ranges)) => ranges.push(range),
            None => found.push((other, vec![range])),
        }
    }
    let shown = |(other, ranges): (u32, Vec<Value>)| Some(json!({ end: item(document, holder(&symbols, other)?), "fromRanges": ranges }));
    found.into_iter().filter_map(shown).collect()
}

fn asked(document: &Document, params: &Value) -> Option<u32> {
    let (at, _) = document.text.offset(params.pointer("/item/selectionRange/start")?)?;
    Some(at as u32)
}

/// What calls a function, each with where it does.
pub fn incoming(document: &Document, params: &Value) -> Value {
    let asked = asked(document, params);
    let caller = |symbols: &[Symbol], name: Span, declared: u32| {
        (Some(declared) == asked).then(|| holder(symbols, name.start).map(|symbol| symbol.at.start)).flatten()
    };
    grouped(document, "from", caller)
}

/// What a function calls. The calls of a function in it are that one's own.
pub fn outgoing(document: &Document, params: &Value) -> Value {
    let asked = asked(document, params);
    let called = |symbols: &[Symbol], name: Span, declared: u32| {
        (holder(symbols, name.start).map(|symbol| symbol.at.start) == asked).then_some(declared)
    };
    grouped(document, "to", called)
}
