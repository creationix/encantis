//! Fields given by name, in a program that another generator wrote. A
//! literal gives a struct, the payload of a variant and a slice their fields
//! by position, or by name in any order (reference 2.8), and nothing of the
//! value may depend on which is written first. What takes the first part for
//! the first field goes wrong only where the names say otherwise, and a
//! program that gives its fields in their order never shows it.
//!
//! The typed program says what the fields of a literal in a function are
//! called, and the type that is written with a `data` or a `global` those of
//! its value. Some are then given by name, in any order. And a slice that a
//! variable holds is written out now and then as the address and the length
//! of it, in either order, where it is an argument, a part or what a variable
//! is given: the same slice, whose length is known by another way.

use std::collections::{HashMap, HashSet};

use encantis_core::load::Sources;
use encantis_core::sema::hir::{each_expr, ExprKind as Typed};
use encantis_core::sema::types::{TyId, TyKind, Types};
use encantis_core::sema::{self};
use encantis_core::span::Span;
use encantis_core::syntax;
use encantis_core::syntax::ast::{Arg, Ast, Decl, DeclKind, ExprId, ExprKind, Field, StmtKind, TypeId, TypeKind, UnOp};

use super::rng::Rng;

const SLICE: [&str; 2] = ["ptr", "len"];

/// The program with some of its literals written by name. As it was, where
/// it does not parse.
pub fn named(source: &str, rng: &mut Rng) -> String {
    let (Ok(ast), Ok(sources)) = (syntax::parse(source), Sources::of("main.ents", source)) else { return source.to_string() };
    let program = sema::check(&sources, &sema::Options { tests: true, tested: &[] }).program;
    let mut found = Found { ast: &ast, fields: HashMap::new(), met: HashSet::new() };
    let mut slices = HashMap::new();
    for func in &program.funcs {
        each_expr(&func.body, &mut |e| match &e.kind {
            // (one with no type but its own has the fields it writes)
            Typed::Tuple { literal: Some(names), .. } if names.iter().any(Option::is_some) => {}
            Typed::Tuple { .. } => found.of_type(&program.types, e.ty(), e.span),
            Typed::Convert(_, of) if matches!(of.kind, Typed::Tuple { .. }) => found.of_type(&program.types, e.ty(), e.span),
            Typed::Variant { index, .. } => {
                let payload = program.types.variants(e.ty()).and_then(|variants| variants[*index as usize].payload);
                payload.into_iter().for_each(|payload| found.of_type(&program.types, payload, e.span));
            }
            Typed::Local(..) if program.types.is_slice(e.ty()) => drop(slices.insert(e.span, program.types.show(e.ty()))),
            _ => {}
        });
    }
    ast.decls.iter().for_each(|decl| found.declared(decl));
    let fields = found.fields;
    let mut new: HashMap<Span, Written> = HashMap::new();
    for e in &ast.exprs {
        let (ExprKind::Tuple(args) | ExprKind::Call { args, .. }) = &e.kind else { continue };
        if let Some(names) = fields.get(&e.span).filter(|names| names.len() == args.len()) {
            if rng.chance(50) {
                new.extend(by_name(args, names, rng).map(|parts| (e.span, Written::Parts(parts))));
            }
        }
    }
    for (e, typed) in values(&ast) {
        let Some(ty) = slices.get(&e).filter(|_| rng.chance(25)) else { continue };
        let name = e.text(source);
        let mut parts = SLICE.map(|field| format!("{field}: {name}.{field}"));
        if rng.chance(60) {
            parts.reverse();
        }
        let pair = format!("({})", parts.join(", "));
        new.insert(e, Written::Text(if typed && rng.chance(50) { pair } else { format!("({pair}: {ty})") }));
    }
    Writes { source, ast: &ast, new }.text(Span { start: 0, end: source.len() as u32 }, None)
}

/// Each value that a slice may be written out for, and whether its place
/// says its type. (Not in a generic, where a type parameter may stand in it,
/// and the name of it is no type there.)
fn values(ast: &Ast) -> Vec<(Span, bool)> {
    let generic: Vec<Span> = ast.decls.iter().filter(|decl| takes_comptime(decl)).map(|decl| decl.span).collect();
    let mut all = Vec::new();
    for e in &ast.exprs {
        match &e.kind {
            ExprKind::Call { args, .. } => all.extend(args.iter().filter_map(|arg| Some((arg.value?, true)))),
            ExprKind::Tuple(args) => all.extend(args.iter().filter_map(|arg| Some((arg.value?, false)))),
            ExprKind::Array(parts) => all.extend(parts.iter().map(|part| (*part, false))),
            _ => {}
        }
    }
    for stmt in &ast.stmts {
        match &stmt.kind {
            StmtKind::Let { ty, value: Some(value), .. } => all.push((*value, ty.is_some())),
            StmtKind::Assign { value, .. } => all.push((*value, true)),
            StmtKind::Return { value: Some(value), .. } => all.push((*value, true)),
            _ => {}
        }
    }
    let spans =
        all.into_iter().filter(|(e, _)| matches!(ast.expr(*e).kind, ExprKind::Ident(_))).map(|(e, typed)| (ast.expr(e).span, typed));
    spans.filter(|(e, _)| !generic.iter().any(|func| func.start <= e.start && e.end <= func.end)).collect()
}

fn takes_comptime(decl: &Decl) -> bool {
    match &decl.kind {
        DeclKind::Export { item, .. } => takes_comptime(item),
        DeclKind::Func(func) => func.sig.params.iter().any(|param| param.comptime),
        _ => false,
    }
}

/// What the fields of literals are called, by where each is written.
struct Found<'a> {
    ast: &'a Ast,
    fields: HashMap<Span, Vec<String>>,
    /// Each type and value that `given` has been asked of: a type may be
    /// written with itself (`type R = ?R`, which the compiler refuses)
    met: HashSet<(TypeId, ExprId)>,
}

impl Found<'_> {
    fn of_type(&mut self, types: &Types, ty: TyId, at: Span) {
        let names: Option<Vec<String>> = match types.kind(ty) {
            TyKind::Tuple(fields) => fields.iter().map(|field| field.name.clone()).collect(),
            TyKind::Slice { .. } => Some(SLICE.map(String::from).to_vec()),
            _ => None,
        };
        self.fields.extend(names.map(|names| (at, names)));
    }

    /// Of a declaration, what it says by itself: the type of a `data` or a
    /// `global`, and any constructor, which names its own.
    fn declared(&mut self, decl: &Decl) {
        match &decl.kind {
            DeclKind::Export { item, .. } => self.declared(item),
            DeclKind::Data(data) => data.ty.into_iter().for_each(|ty| self.given(ty, data.value)),
            DeclKind::Global { ty: Some(ty), value: Some(value), .. } => self.given(*ty, *value),
            DeclKind::Type(decl) => {
                if let TypeKind::Composite(fields) = &self.ast.ty(decl.ty).kind {
                    self.constructed(&decl.name.text, fields);
                }
            }
            DeclKind::Enum(decl) => decl.variants.iter().for_each(|variant| self.constructed(&variant.name.text, &variant.fields)),
            _ => {}
        }
    }

    fn constructed(&mut self, of: &str, fields: &[Field]) {
        let Some(names) = names(fields) else { return };
        for e in &self.ast.exprs {
            let ExprKind::Call { callee, .. } = &e.kind else { continue };
            if matches!(&self.ast.expr(*callee).kind, ExprKind::TypeName(name) if name.text == of) {
                self.fields.insert(e.span, names.clone());
            }
        }
    }

    /// The literals of a value that a type is written for.
    fn given(&mut self, ty: TypeId, value: ExprId) {
        if !self.met.insert((ty, value)) {
            return;
        }
        let (ast, e) = (self.ast, self.ast.expr(value));
        match (&ast.ty(ty).kind, &e.kind) {
            (_, ExprKind::Unary { op: UnOp::Mut | UnOp::Ref, operand }) => self.given(ty, *operand),
            (TypeKind::Named(name), _) => {
                let of = |decl: &Decl| match &decl.kind {
                    DeclKind::Type(decl) if decl.name.text == name.text => Some(decl.ty),
                    _ => None,
                };
                ast.decls.iter().find_map(of).into_iter().for_each(|ty| self.given(ty, value));
            }
            (TypeKind::Optional(of) | TypeKind::Pointer { to: of, .. }, _) => self.given(*of, value),
            (TypeKind::Array { of, .. } | TypeKind::Slice { of, .. }, ExprKind::Array(parts)) => {
                parts.iter().for_each(|part| self.given(*of, *part));
            }
            (TypeKind::Array { of, .. } | TypeKind::Slice { of, .. }, ExprKind::Repeat { value, .. }) => self.given(*of, *value),
            (TypeKind::Slice { .. }, ExprKind::Tuple(_)) => drop(self.fields.insert(e.span, SLICE.map(String::from).to_vec())),
            (TypeKind::Composite(fields), ExprKind::Tuple(args) | ExprKind::Call { args, .. }) => {
                for (at, arg) in args.iter().enumerate() {
                    let named = |name: &str| fields.iter().position(|field| field.name.as_ref().is_some_and(|own| own.text == name));
                    let field = arg.name.as_ref().map_or(Some(at), |name| named(&name.text)).and_then(|field| fields.get(field));
                    if let (Some(field), Some(value)) = (field, arg.value) {
                        self.given(field.ty, value);
                    }
                }
                self.fields.extend(names(fields).map(|names| (e.span, names)));
            }
            _ => {}
        }
    }
}

fn names(fields: &[Field]) -> Option<Vec<String>> {
    fields.iter().map(|field| field.name.as_ref().map(|name| name.text.clone())).collect()
}

/// The parts of a literal in another order, each with its name, but some of
/// the first, which now and then stay where they are. None where one is for
/// no field, or for one that another is for.
fn by_name(args: &[Arg], names: &[String], rng: &mut Rng) -> Option<Vec<(Option<String>, Arg)>> {
    let mut parts: Vec<(Option<String>, Arg)> = Vec::new();
    for (at, arg) in args.iter().enumerate() {
        let name = arg.name.as_ref().map_or(&names[at], |name| &name.text);
        if !names.contains(name) || parts.iter().any(|(there, _)| there.as_ref() == Some(name)) {
            return None;
        }
        parts.push((Some(name.clone()), arg.clone()));
    }
    let stay = if rng.chance(15) { args.iter().take_while(|arg| arg.name.is_none()).count().min(1) } else { 0 };
    parts[..stay].iter_mut().for_each(|(name, _)| *name = None);
    for last in (stay + 1..parts.len()).rev() {
        let other = stay + rng.below(last + 1 - stay);
        parts.swap(last, other);
    }
    Some(parts)
}

enum Written {
    Parts(Vec<(Option<String>, Arg)>),
    Text(String),
}

struct Writes<'a> {
    source: &'a str,
    ast: &'a Ast,
    new: HashMap<Span, Written>,
}

impl Writes<'_> {
    /// The text of a span, what is written anew in it (but for the span
    /// `but` itself) in the place of what stood there.
    fn text(&self, span: Span, but: Option<Span>) -> String {
        let (mut out, mut at) = (String::new(), span.start);
        let inside = |own: &&Span| span.start <= own.start && own.end <= span.end && Some(**own) != but;
        let mut spans: Vec<&Span> = self.new.keys().filter(inside).collect();
        spans.sort_by_key(|own| (own.start, std::cmp::Reverse(own.end)));
        for own in spans {
            if own.start < at {
                continue;
            }
            out.push_str(&self.source[at as usize..own.start as usize]);
            out.push_str(&self.anew(*own));
            at = own.end;
        }
        out + &self.source[at as usize..span.end as usize]
    }

    fn anew(&self, span: Span) -> String {
        let parts = match &self.new[&span] {
            Written::Text(text) => return text.clone(),
            Written::Parts(parts) => parts,
        };
        let parts = parts.iter().map(|(name, arg)| match (name, arg.value) {
            (Some(name), Some(value)) => format!("{name}: {}", self.text(self.ast.expr(value).span, None)),
            (Some(name), None) => format!("{name}:"),
            (None, _) => self.text(arg.span, None),
        });
        let parts = parts.collect::<Vec<_>>().join(", ");
        // (what a constructor names stands before its parentheses)
        let callee = self.ast.exprs.iter().find_map(|e| match &e.kind {
            ExprKind::Call { callee, .. } if e.span == span => Some(self.ast.expr(*callee).span),
            _ => None,
        });
        format!("{}({parts})", callee.map_or("", |callee| callee.text(self.source)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use encantis_core::{compile, Options};

    const SOURCE: &str = "type P = (a: u32, b: u32)
enum E { No, Two(p: P, n: u32) }
data one: *P = (1, 2)
data rows: *[2](s: []u8, p: P) = [(\"ab\", (1, 2)), (\"c\", P(3, 4))]
global g: E = Two((5, 6), 7)
func sum(s: []u8, e: E) -> u32 => if let Two(p, n) = e { p.a + p.b * 10 + n * 100 + s.len } else { s.len }
export func f(s: []u8, n: u32) -> u32 {
  let t: []u8 = s
  let p: P = (n, 2)
  p = (p.b, p.a + 1)
  return sum(t, Two(p, 1)) + sum(s, g) + one.a + rows[1].p.b
}
";

    /// A type that is written with itself has no fields to find.
    #[test]
    fn a_type_that_is_itself_comes_to_an_end() {
        for source in ["type R = ?R\nglobal g: R = (1, 2)\n", "type A = ?B\ntype B = *A\ndata d: A = &(1, 2)\n"] {
            assert!(!named(source, &mut Rng::of(1, 1)).is_empty());
        }
    }

    /// A program says the same however its fields are given: each that is
    /// made of this one is accepted, and every kind of literal is among
    /// those whose first field is given last.
    #[test]
    fn each_kind_of_literal_is_given_in_another_order() {
        let all: Vec<String> = (0..60).map(|i| named(SOURCE, &mut Rng::of(3, i))).collect();
        for source in &all {
            let errors: Vec<String> = compile(source, Options::default()).errors().map(|d| d.message.clone()).collect();
            assert!(errors.is_empty(), "{errors:?}\n{source}");
        }
        let kinds = [
            "data one: *P = (b: 2, a: 1)",
            "P(b: 4, a: 3)",
            "= Two(n: 7, p: ",
            "p = (b: p.a + 1, a: p.b)",
            "let p: P = (b: 2, a: n)",
            "let t: []u8 = (len: s.len, ptr: s.ptr)",
            "((len: s.len, ptr: s.ptr): []u8)",
            "(p: (b: 2, a: 1), s: \"ab\")",
            "Two((",
        ];
        for kind in kinds {
            assert!(all.iter().any(|source| source.contains(kind)), "no program has {kind}\n{}", all.join("\n"));
        }
    }
}
