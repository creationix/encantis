//! What a client writes into the lines beside the source: the type of each
//! name that is declared without one, and which parameter a literal is given
//! for.

use encantis_core::order::sort_by_key;
use encantis_core::sema::names::Kind;
use encantis_core::span::Span;
use encantis_core::syntax::ast::{Expr, ExprKind, UnOp};
use encantis_core::syntax::walk::Part;
use serde_json::{json, Value};

use crate::calls;
use crate::document::Document;
use crate::scope;

/// How a client shows a hint (`InlayHintKind`).
const TYPE: u32 = 1;
const PARAMETER: u32 = 2;

/// A type longer than this is cut, as a line has little room, and is whole
/// where the client shows more of the hint.
const LONGEST: usize = 48;

pub fn hints(document: &Document, params: &Value) -> Value {
    let place = |end: &str| params.pointer(&format!("/range/{end}")).and_then(|at| document.text.offset(at)).map(|(at, _)| at as u32);
    let (Some(from), Some(to)) = (place("start"), place("end")) else { return json!([]) };
    let mut found = types(document);
    found.extend(parameters(document));
    found.retain(|(at, _)| (from..=to).contains(at));
    sort_by_key(&mut found, |&(at, _)| at);
    let position = |at: u32| document.text.range(Span::new(at, at))["start"].take();
    let shown = |(at, mut hint): (u32, Value)| {
        hint["position"] = position(at);
        hint
    };
    found.into_iter().map(shown).collect()
}

/// The types of names.
fn types(document: &Document) -> Vec<(u32, Value)> {
    let (source, types) = (document.source(), &document.compiled().program.types);
    let scopes = scope::scopes(&document.reading().ast, source.len() as u32);
    let untyped = scopes.iter().filter(|seen| !seen.typed && matches!(seen.kind, Kind::Variable | Kind::Global | Kind::Data));
    let hint = |seen: &scope::Seen| {
        let ty = types.show(document.names().type_at(seen.name.span.start)?);
        let cut = ty.chars().count() > LONGEST;
        let short = if cut { ty.chars().take(LONGEST - 1).chain(['…']).collect() } else { ty.clone() };
        // A field that gives a variable its name, `x:`, has its colon
        let after = &source[seen.name.span.end as usize..];
        let colon = after.find(|c: char| !c.is_whitespace()).filter(|&i| after[i..].starts_with(':'));
        let (at, mut hint) = match colon {
            Some(i) => (seen.name.span.end + i as u32 + 1, json!({ "label": short, "paddingLeft": true })),
            None => (seen.name.span.end, json!({ "label": format!(": {short}") })),
        };
        hint["kind"] = json!(TYPE);
        if cut {
            hint["tooltip"] = json!(ty);
        }
        Some((at, hint))
    };
    untyped.filter_map(hint).collect()
}

/// The parameters that literals are given for.
fn parameters(document: &Document) -> Vec<(u32, Value)> {
    let ast = &document.reading().ast;
    let mut out = Vec::new();
    ast.every(&mut |part| {
        let Part::Expr(Expr { kind: ExprKind::Call { callee, args }, .. }) = part else { return };
        let (name, method) = match &ast.expr(*callee).kind {
            ExprKind::Ident(name) => (name, false),
            ExprKind::Field { name, .. } => (name, true),
            _ => return,
        };
        let Some(sig) = calls::declared(document, name.span.start) else { return };
        // The parameters of a generic that are types or functions are given
        // or left out all together; where only some are, which is which is
        // not told by their number
        let given = args.len() + usize::from(method);
        let plain: Vec<_> = sig.params.iter().filter(|param| !param.comptime).collect();
        let params = if given == plain.len() { plain } else { sig.params.iter().collect() };
        if given != params.len() {
            return;
        }
        for (arg, param) in args.iter().zip(params.iter().skip(usize::from(method))) {
            let literal = |expr: &Expr| match &expr.kind {
                ExprKind::Int { .. } | ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Codepoint(_) | ExprKind::Bool(_) => true,
                ExprKind::Unary { op: UnOp::Neg, operand } => matches!(ast.expr(*operand).kind, ExprKind::Int { .. } | ExprKind::Float(_)),
                _ => false,
            };
            if let (None, Some(value), Some(name)) = (&arg.name, arg.value, param.name()) {
                if literal(ast.expr(value)) {
                    out.push((arg.span.start, json!({ "label": format!("{}:", name.text), "kind": PARAMETER, "paddingRight": true })));
                }
            }
        }
    });
    out
}
