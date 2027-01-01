//! What calls what: the signature of the function whose arguments a place is
//! in, and the calls to a function and from it.

use std::collections::HashMap;

use encantis_core::order::sort_by_key;
use encantis_core::sema::names::{Kind, Thing};
use encantis_core::sema::types::{Field, Fields};
use encantis_core::span::Span;
use encantis_core::syntax::ast::{Decl, DeclKind, Expr, ExprKind, FuncDecl, FuncSig, ImportItem, ImportKind, Param};
use encantis_core::syntax::lexer::{Kw, Tok, Token, P};
use encantis_core::syntax::parser::is_primitive;
use encantis_core::syntax::walk::Part;
use serde_json::{json, Value};

use crate::document::Document;
use crate::outline::{self, outline, Outline, Symbol};
use crate::scope;
use crate::words::BUILTINS;

/// What the functions of a text are declared with, by where their names are.
pub fn signatures(document: &Document) -> HashMap<u32, &FuncSig> {
    let mut found = HashMap::new();
    document.reading().ast.every(&mut |part| {
        let (name, sig) = match part {
            Part::Decl(Decl { kind: DeclKind::Func(FuncDecl { name: Some(name), sig, .. }), .. }) => (name.span, sig),
            Part::Import(item @ ImportItem { kind: ImportKind::Func { name, sig }, .. }) => (item.called(name).span, sig),
            _ => return,
        };
        found.insert(name.start, sig);
    });
    found
}

/// Whether a call of a generic that writes no types leaves this parameter out
/// too, which is found in its arguments then: a type and a number are, and a
/// function that is of the type of another parameter.
fn left_out(document: &Document, sig: &FuncSig, param: &Param) -> bool {
    let function = || param.name().is_some_and(|name| document.names().functions.binary_search(&name.span.start).is_ok());
    param.comptime && (!function() || document.reading().ast.of_type(sig, param))
}

/// The parameters that the arguments of a call are for, all of them or those
/// that are not left out of it, and which of these the receiver of a method
/// call is for: the first that takes a value.
pub fn taking<'a>(document: &Document, sig: &'a FuncSig, all: bool) -> (Vec<&'a Param>, usize) {
    let taking: Vec<&Param> = sig.params.iter().filter(|param| all || !left_out(document, sig, param)).collect();
    let receiver = taking.iter().position(|param| !param.comptime).unwrap_or(0);
    (taking, receiver)
}

/// What a function that a generic is given takes and gives, by where its
/// parameter is declared.
fn given(document: &Document, at: u32) -> Option<(Vec<String>, String)> {
    let names = document.names();
    names.functions.binary_search(&at).ok()?;
    let (takes, gives) = document.compiled().program.types.signature(names.type_at(at)?)?;
    let shown = |parts: &Fields| -> Vec<String> {
        let shown = |part: &Field| part.name.iter().map(|name| format!("{name}: ")).chain([document.type_written(part.ty)]).collect();
        parts.iter().map(shown).collect()
    };
    let gives = match &gives[..] {
        [one] if one.name.is_none() => document.type_written(one.ty),
        _ => format!("({})", shown(gives).join(", ")),
    };
    Some((shown(takes), gives))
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

/// The token that each argument of a call starts with, by its parenthesis.
fn arguments(tokens: &[Token], open: usize) -> Vec<usize> {
    let (mut depth, mut starts) = (0, Vec::new());
    for (i, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            Tok::P(P::LParen | P::LBracket | P::LBrace) => depth += 1,
            Tok::P(P::RParen | P::RBracket | P::RBrace) => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            break;
        }
        let none = || matches!(tokens[i + 1].kind, Tok::P(P::RParen) | Tok::Eof);
        if i == open && !none() || depth == 1 && token.kind == Tok::P(P::Comma) {
            starts.push(i + 1);
        }
    }
    starts
}

pub fn signature_help(document: &Document, params: &Value) -> Value {
    help(document, params).unwrap_or_default()
}

fn help(document: &Document, params: &Value) -> Option<Value> {
    let (source, ast) = (document.source(), &document.reading().ast);
    let tokens = document.tokens();
    let (called, before) = around(tokens, document.place(params)?)?;
    let word = |i: usize| tokens[i].span.text(source);
    let name = word(called);
    let method = called > 0 && tokens[called - 1].kind == Tok::P(P::Dot);
    let scopes = scope::scopes(ast, source.len() as u32);
    let declared = scope::seen(&scopes, name, tokens[called].span.start).map(|seen| seen.name.span.start);
    let sig = declared.and_then(|at| signatures(document).remove(&at));
    let outline = Outline { ast, source };
    let (params, receiver, result) = match (sig, declared.and_then(|at| given(document, at))) {
        (Some(sig), _) => {
            // The types a generic is given are written or left out. The count
            // of the arguments says so, and while they are being written a
            // type that stands where one goes
            let given = arguments(tokens, called + 1);
            let is_type = |i: usize| match scope::seen(&scopes, word(i), tokens[i].span.start) {
                Some(seen) => tokens[i].kind == Tok::TypeIdent && seen.kind != Kind::Variant,
                None => is_primitive(word(i)),
            };
            let alone = |i: usize| is_type(i) && tokens[i + 1].kind != Tok::P(P::LParen);
            let (all, receiver) = taking(document, sig, true);
            let argument = |i: usize| given.get(i - usize::from(method && receiver < i));
            let typed = (0..all.len()).any(|i| left_out(document, sig, all[i]) && argument(i).is_some_and(|&i| alone(i)));
            let written = typed || given.len() + usize::from(method) > taking(document, sig, false).0.len();
            let (params, receiver) = taking(document, sig, written);
            (params.into_iter().map(|param| outline.param(param)).collect(), receiver, sig.result.map(|result| outline.ty(result)))
        }
        (None, Some((takes, gives))) => (takes, 0, Some(gives)),
        (None, None) => {
            let (_, signature, _) = BUILTINS.iter().find(|(builtin, ..)| *builtin == name)?;
            let (params, result) = signature.trim_start_matches('(').split_once(") -> ")?;
            (params.split(", ").map(String::from).collect::<Vec<_>>(), 0, Some(result.to_string()))
        }
    };
    let result = result.filter(|result| result != "()").map_or(String::new(), |result| format!(" -> {result}"));
    // (in UTF-16, however the client counts its places)
    let mut at = name.len() + 1;
    let place = |param: &String| {
        let (from, to) = (at, at + param.encode_utf16().count());
        at = to + 2;
        json!({ "label": [from, to] })
    };
    let places: Vec<Value> = params.iter().map(place).collect();
    // (the receiver of a method call is an argument of it)
    let active = (before + usize::from(method && before >= receiver)).min(params.len().saturating_sub(1));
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

/// Every place where a function is called, in order, with where that is
/// declared: a comptime function parameter is each function it is given.
fn calls(document: &Document) -> Vec<(Span, u32)> {
    let (ast, names) = (&document.reading().ast, document.names());
    let mut found = Vec::new();
    ast.every(&mut |part| {
        let Part::Expr(Expr { kind: ExprKind::Call { callee, .. }, .. }) = part else { return };
        let (ExprKind::Ident(name) | ExprKind::Field { name, .. }) = &ast.expr(*callee).kind else { return };
        let Some(Thing::Declared(declared)) = names.thing(name.span.start) else { return };
        if names.kind(declared) == Some(Kind::Func) {
            found.push((name.span, declared));
        }
        let given = names.given.iter().filter(|(param, _)| *param == declared);
        found.extend(given.map(|(_, func)| (name.span, *func)));
    });
    sort_by_key(&mut found, |(name, _)| name.start);
    found
}

/// The function, or the test, whose name is at a place.
pub fn prepare(document: &Document, params: &Value) -> Value {
    let Some(at) = document.place(params) else { return Value::Null };
    let (symbols, names) = (outline(document), document.names());
    let called = names.all.iter().filter(|name| name.at.start <= at && at <= name.at.end).find_map(|name| match name.thing {
        Thing::Declared(declared) if names.kind(declared) == Some(Kind::Func) => Some(declared),
        _ => None,
    });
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
