//! What is shown of the word at a place: a name as it is declared, with its
//! type there, and what the comment above its declaration says.

use std::collections::HashMap;

use encantis_core::sema::hir::{Capture, Func, FuncId};
use encantis_core::sema::names::{is_literal, Kind, Thing};
use encantis_core::span::Span;
use encantis_core::syntax::ast::{
    DeclKind, ExprId, ExprKind, Field, FuncDecl, FuncSig, ImportItem, ImportKind, Name, TypeDecl, TypeFuncDecl,
};
use encantis_core::syntax::lexer::{Tok, Token, P};
use encantis_core::syntax::walk::Part;
use serde_json::{json, Value};

use crate::branches;
use crate::document::Document;
use crate::outline::Outline;
use crate::words::{BUILTINS, MEANT};

/// The most types of a name of a generic that are listed.
const MOST_INSTANCES: usize = 8;

pub fn hover(document: &Document, params: &Value) -> Value {
    let Some(at) = document.place(params) else { return Value::Null };
    let what = |token| name(document, token).or_else(|| value(document, token)).or_else(|| word(document, token));
    let said = branches::goes(document, at).or_else(|| tokens(document, at).find_map(what));
    said.map_or(
        Value::Null,
        |(span, said)| json!({ "contents": { "kind": "markdown", "value": said }, "range": document.text.range(span) }),
    )
}

fn code(line: &str) -> String {
    format!("```encantis\n{line}\n```")
}

fn name(document: &Document, token: Span) -> Option<(Span, String)> {
    let names = document.names();
    // (an import may have its name in the quotes)
    let here = |at: Span| at.start <= token.start && token.end <= at.end || at == Span::new(token.start + 1, token.end - 1);
    let name = names.all.iter().find(|name| here(name.at))?;
    let text = &document.named(name.at);
    let typed = |at: u32| names.type_at(at).map(|ty| document.type_written(ty));
    let Thing::Declared(declared) = name.thing else {
        let member = typed(name.at.start).filter(|_| name.thing == Thing::Builtin)?;
        return Some((name.at, code(&format!("{text}: {member}"))));
    };
    let kind = names.kind(declared)?;
    let said = [
        Some(code(&line(document, text, name.at.start, declared)?)),
        nested(document, name.at.start, declared),
        instances(document, name.at.start).or_else(|| instances(document, declared)),
        comment(document, declared).filter(|_| !matches!(kind, Kind::Field | Kind::Param | Kind::Variable)),
    ];
    Some((name.at, said.into_iter().flatten().collect::<Vec<_>>().join("\n\n")))
}

/// What a name is, on one line, as it would be declared: with its type
/// where it stands.
pub fn line(document: &Document, text: &str, at: u32, declared: u32) -> Option<String> {
    let names = document.names();
    let ty = names.type_at(at).or_else(|| names.type_at(declared));
    let ty = ty.map_or(String::new(), |ty| format!(": {}", document.type_written(ty)));
    // (`f().n`, of a result n)
    let member = document.before(at).is_some_and(|token| token.kind == Tok::P(P::Dot));
    let written = || document.written().get(&declared).cloned();
    Some(match names.kind(declared)? {
        Kind::Variable if member => format!("{text}{ty}"),
        Kind::Variable => format!("let {text}{ty}"),
        Kind::Global => format!("global {text}{ty}"),
        Kind::Data => format!("data {text}{ty}{}", laid_out(document, declared)),
        Kind::Def => {
            let value = names.values.iter().find(|(at, _)| *at == declared);
            format!("def {text}{ty}{}", value.map_or(String::new(), |(_, value)| format!(" = {value}")))
        }
        Kind::Field if !ty.is_empty() => format!("{text}{ty}"),
        Kind::Param => written().unwrap_or_else(|| format!("input {text}{ty}")),
        Kind::Func | Kind::Type | Kind::Variant | Kind::Field => written()?,
        Kind::Label => return None,
    })
}

/// Where a `data` lies in memory.
fn laid_out(document: &Document, declared: u32) -> String {
    let data = document.names().data.iter().find(|(at, _)| *at == declared);
    let address = data.and_then(|(_, id)| document.addresses().get(id.0 as usize));
    address.map_or(String::new(), |address| format!(" = {address:#x}"))
}

/// What a name of a generic is in each instance, where that is not what it
/// is shown as; or which instance a call calls.
fn instances(document: &Document, at: u32) -> Option<String> {
    let names = document.names();
    let label = |instance: u32| format!("`{}`", names.instances[instance as usize]);
    if let Some((_, instance)) = names.calls.iter().find(|(call, _)| *call == at) {
        return Some(format!("calls {}", label(*instance)));
    }
    let types = &document.compiled().program.types;
    let own = names.type_at(at).map(|ty| types.show(ty));
    // By the type, the instances that it is the type in
    let mut shown: Vec<(String, Vec<String>)> = Vec::new();
    for &(_, instance, ty) in names.in_instances.iter().filter(|(place, ..)| *place == at) {
        let ty = types.show(ty);
        match shown.iter_mut().find(|(other, _)| *other == ty) {
            Some((_, of)) => of.push(label(instance)),
            None => shown.push((ty, vec![label(instance)])),
        }
    }
    if shown.iter().all(|(ty, _)| Some(ty) == own.as_ref()) {
        return None;
    }
    let more = shown.len().saturating_sub(MOST_INSTANCES);
    let lines = shown.iter().take(MOST_INSTANCES).map(|(ty, of)| format!("- in {}: `{ty}`", of.join(", ")));
    let more = (more > 0).then(|| format!("- and {more} more"));
    Some(lines.chain(more).collect::<Vec<_>>().join("\n"))
}

/// The declarations of what says itself what it is, as each is written, by
/// where its name is: a function, a type, a part of one, or what a generic is
/// given.
pub fn written(document: &Document) -> HashMap<u32, String> {
    let ast = &document.reading().ast;
    let outline = Outline { ast, source: document.source() };
    let func = |name: &Name, sig: &FuncSig| format!("func {}{}", name.text, outline.signature(sig).trim_end_matches(" -> ()"));
    let mut found = HashMap::new();
    ast.every(&mut |part| {
        let mut said = |name: &Name, line: String| {
            found.insert(name.span.start, line);
        };
        match part {
            Part::Decl(decl) => match &decl.kind {
                DeclKind::Func(FuncDecl { name: Some(name), inline, sig, .. }) => {
                    let inline = if *inline { "inline " } else { "" };
                    said(name, format!("{inline}{}", func(name, sig)));
                }
                DeclKind::TypeFunc(TypeFuncDecl { name, .. }) | DeclKind::Type(TypeDecl { name, .. }) => {
                    said(name, outline.text(decl.span));
                }
                DeclKind::Enum(of) => {
                    let variants: Vec<String> = of.variants.iter().map(|variant| outline.text(variant.span)).collect();
                    said(&of.name, format!("enum {} {{ {} }}", of.name.text, variants.join(", ")));
                    for (tag, variant) in of.variants.iter().enumerate() {
                        let fields = outline.text(Span::new(variant.name.span.end, variant.span.end));
                        let made = if fields.is_empty() { of.name.text.clone() } else { format!("{fields} -> {}", of.name.text) };
                        said(&variant.name, format!("variant {}: {made} = {tag}", variant.name.text));
                    }
                }
                _ => {}
            },
            Part::Import(item @ ImportItem { kind: ImportKind::Func { name, sig }, .. }) => {
                let name = item.called(name);
                said(&name, func(&name, sig));
            }
            Part::Param(param) if param.comptime => param.name().into_iter().for_each(|name| said(name, outline.text(param.span))),
            Part::Field(Field { name: Some(name), ty }) => said(name, format!("{}: {}", name.text, outline.ty(*ty))),
            _ => {}
        }
    });
    found
}

/// Where a nested function is, and what it takes of the function around it
/// (reference 3.4); of a variable that it takes, whose it is.
fn nested(document: &Document, at: u32, declared: u32) -> Option<String> {
    let funcs = &document.compiled().program.funcs;
    let of = |id: FuncId| funcs.iter().find(|func| func.id == id);
    // (one in an instance of a generic, `later<u32>`, is in the generic)
    let shown = |func: &Func| match &func.title {
        Some(title) => format!("test \"{title}\""),
        None => func.name.split('<').next().unwrap_or_default().to_string(),
    };
    // The innermost function that a place is in, and the one around it
    let around = |place: u32| {
        let here = funcs.iter().filter(|func| func.span.start <= place && place < func.span.end);
        let func = here.max_by_key(|func| func.span.start)?;
        Some((func, of(func.nested_in?)?))
    };
    if document.names().kind(declared) != Some(Kind::Func) {
        let (func, outer) = around(at)?;
        let taken = func.captures.iter().any(|capture| outer.locals[capture.outer.0 as usize].at == declared);
        return taken.then(|| format!("captured from `{}`", shown(outer)));
    }
    let (func, outer) = around(declared)?;
    let named = |captures: &mut dyn Iterator<Item = &Capture>| -> String {
        captures.map(|capture| outer.locals[capture.outer.0 as usize].name.as_str()).collect::<Vec<_>>().join(", ")
    };
    let taken = named(&mut func.captures.iter());
    let written = named(&mut func.captures.iter().filter(|capture| capture.written));
    let taken = if taken.is_empty() { String::new() } else { format!("; captures {taken}") };
    let written = if written.is_empty() { String::new() } else { format!(" (writes {written})") };
    Some(format!("nested in `{}`{taken}{written}", shown(outer)))
}

/// What the comments right above a declaration say, each on lines of its
/// own. One that starts with a rule, `// ---`, heads a section of the file.
pub fn comment(document: &Document, declared: u32) -> Option<String> {
    let (source, comments) = (document.source(), &document.reading().comments);
    let rule = |said: &str| ["---", "===", "***", "###", "~~~", "___", "+++", "///"].iter().any(|rule| said.starts_with(rule));
    let blank = |from: usize, to: usize| source[from..to].bytes().all(|b| matches!(b, b' ' | b'\t' | b'\r'));
    let mut end = source[..declared as usize].rfind('\n')?;
    let mut lines = Vec::new();
    for comment in comments[..comments.partition_point(|comment| comment.end as usize <= end)].iter().rev() {
        let line = source[..comment.start as usize].rfind('\n').map_or(0, |above| above + 1);
        let text = comment.text(source);
        let said = text.strip_prefix("//").unwrap_or_else(|| text.trim_start_matches("/*").trim_end_matches("*/")).trim();
        if !blank(line, comment.start as usize) || !blank(comment.end as usize, end) || rule(said) {
            break;
        }
        lines.extend(said.rsplit('\n').map(str::trim));
        end = line.saturating_sub(1);
    }
    lines.reverse();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The token at a place, and behind it a word, a number or a string that
/// ends there.
fn tokens(document: &Document, at: u32) -> impl Iterator<Item = Span> + '_ {
    let word = |token: &Span| token.text(document.source()).ends_with(|c: char| c.is_alphanumeric() || "_\"'".contains(c));
    let here = move |token: &Span| token.start <= at && (at < token.end || at == token.end && word(token));
    document.tokens().iter().map(|token| token.span).filter(here).rev()
}

/// A value that no name stands for. A literal is told at the token that it
/// starts or ends with, a number with its type, and a string or one with
/// parts by the type alone. What `a[i]` and `p.*` read is told at the
/// brackets and at the `*`.
fn value(document: &Document, token: Span) -> Option<(Span, String)> {
    let (ast, source) = (&document.reading().ast, document.source());
    let mut found = None;
    ast.every(&mut |part| {
        let Part::Expr(e) = part else { return };
        let (starts, ends) = (e.span.start == token.start, e.span.end == token.end);
        let bracket = |after: &&Token| after.span == token && after.kind == Tok::P(P::LBracket);
        let opens = |of: ExprId| document.after(ast.expr(of).span.end).filter(bracket).is_some();
        let at = match e.kind {
            ExprKind::Index { expr, .. } | ExprKind::Range { expr, .. } if ends || opens(expr) => e.span.end - 1,
            ExprKind::Deref(_) if ends => e.span.end - 1,
            _ if is_literal(&e.kind) && (starts || ends) => e.span.start,
            _ => return,
        };
        found = Some((e, at));
    });
    let (e, at) = found?;
    let line = |ty: String| match e.kind {
        ExprKind::Str(_) | ExprKind::Unit | ExprKind::Tuple(_) | ExprKind::Array(_) | ExprKind::Repeat { .. } => ty,
        ExprKind::Codepoint(number) => format!("{}: {ty} = {number}", e.span.text(source)),
        _ => format!("{}: {ty}", e.span.text(source)),
    };
    // (the numbers of a generic may decide the type, which only its instances
    // have then)
    let own = document.names().type_at(at).map(|ty| code(&line(document.type_written(ty))));
    let said = [own, instances(document, at)].into_iter().flatten().collect::<Vec<_>>();
    (!said.is_empty()).then(|| (e.span, said.join("\n\n")))
}

/// A word of the language.
fn word(document: &Document, token: Span) -> Option<(Span, String)> {
    let text = token.text(document.source());
    let builtin = BUILTINS.iter().find(|(name, ..)| *name == text);
    let said = builtin.map(|(name, signature, does)| format!("{}\n\n{does}", code(&format!("builtin {name}{signature}"))));
    let said = said.or_else(|| MEANT.iter().find(|(word, _)| *word == text).map(|(_, said)| said.to_string()))?;
    Some((token, said))
}
