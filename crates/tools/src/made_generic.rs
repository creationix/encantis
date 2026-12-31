//! Programs of the spec, the reference and the examples with a type of one
//! of their declarations made a type parameter. What is right follows from
//! what a generic is, so no other compiler is asked, but for one thing:
//! where the declaration is refused as a `T` meets a value of another type,
//! `against_released` has the TypeScript compiler say so too.
//!
//! - A function compiled for a type is the function with that type written in
//!   it (reference 8), so the module is the same bytes.
//! - The declaration is refused only where some type of the parameter's class
//!   makes it wrong: so where it is refused, the function written out for each
//!   type of the class has to be refused for one of them.
//! - A generic type that is applied is the type written out.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use encantis_core::diag::Severity;
use encantis_core::span::Span;
use encantis_core::syntax::ast::{
    ArrayLen, Ast, Decl, DeclKind, ExprKind, FuncDecl, Param, ParamKind, Stmt, StmtKind, TypeDecl, TypeExpr, TypeId, TypeKind,
};
use encantis_core::wasm::emit::emit;
use encantis_core::{compile, syntax, Options};

use crate::run::without_custom_sections;
use crate::spec::Case;

/// The type parameter's name, which no program of the repository has.
const PARAM: &str = "Tgiven";
const CLASSES: [&str; 5] = ["int", "float", "ord", "eq", "type"];
/// The types that a function is written out for: some of every class, and
/// those that differ in what may be done with them.
const TYPES: [&str; 23] = [
    "u8",
    "i8",
    "u16",
    "i16",
    "u32",
    "i32",
    "u64",
    "i64",
    "f32",
    "f64",
    "bool",
    "Pair__",
    "Named__",
    "[3]u8",
    "*u8",
    "*mut (a: u8, b: u8)",
    "[]u16",
    "?*u8",
    "[*]u32",
    "Unit__",
    "Full__",
    "Brand__",
    "Func__",
];
/// What some of them are declared as.
const DECLARED: &str = "enum Unit__ { Ua__, Ub__ }\nenum Full__ { Fa__, Fb__(u32) }\ntype Brand__ = brand u32\n\
    type Pair__ = (u8, u16)\ntype Named__ = (x: f32, y: f32)\ntype Func__ = (u32) -> u32\n";

/// What was tried, and what is not as it has to be.
#[derive(Default)]
pub struct Tally {
    /// Functions made generic that are accepted where they are declared, and
    /// give the bytes of the original
    pub accepted: usize,
    /// Those refused, as one of the types of the class makes them wrong
    pub refused: usize,
    /// Types made generic, applied to what they were written with
    pub types: usize,
    /// Those refused as a value of a type parameter meets one of no other
    /// type (reference 8.3), though each type of the class would widen to
    /// it: what each is, and the program
    pub opaque: Vec<(String, String)>,
    /// Those that something not supported yet keeps from being told
    pub unsupported: usize,
    /// Accepted where it is declared, though a type of the class makes it
    /// wrong: which kind of error an instance says, and how often
    pub late: BTreeMap<String, (usize, String)>,
    /// What is wrong, and the program
    pub wrong: Vec<String>,
}

impl Tally {
    fn add(&mut self, other: Tally) {
        self.accepted += other.accepted;
        self.refused += other.refused;
        self.types += other.types;
        self.opaque.extend(other.opaque);
        self.unsupported += other.unsupported;
        for (kind, (count, source)) in other.late {
            self.late.entry(kind).or_insert((0, source)).0 += count;
        }
        self.wrong.extend(other.wrong);
    }
}

enum Built {
    Module(Vec<u8>),
    Refused(String),
    Unsupported,
}

fn build(source: &str) -> Built {
    let compiled = compile(source, Options::default());
    let mut errors = compiled.diagnostics.iter().filter(|d| d.severity != Severity::Warning);
    match (&compiled.module, errors.next()) {
        (Some(module), _) => Built::Module(without_custom_sections(&emit(module))),
        (None, Some(first)) if first.severity != Severity::Unsupported && errors.all(|d| d.severity != Severity::Unsupported) => {
            Built::Refused(first.message.clone())
        }
        _ => Built::Unsupported,
    }
}

/// A text with parts of it written otherwise.
#[derive(Clone, Default)]
struct Rewrite(Vec<(usize, usize, String)>);

impl Rewrite {
    fn put(&mut self, span: Span, text: impl Into<String>) {
        self.0.push((span.start as usize, span.end as usize, text.into()));
    }

    fn insert(&mut self, at: usize, text: impl Into<String>) {
        self.0.push((at, at, text.into()));
    }

    /// The part of `source` from `start` to `end`, rewritten.
    fn part(&self, source: &str, start: usize, end: usize) -> String {
        let mut edits: Vec<_> = self.0.iter().filter(|edit| edit.0 >= start && edit.1 <= end).collect();
        edits.sort_by_key(|edit| (edit.0, edit.1));
        let (mut out, mut at) = (String::new(), start);
        for (from, to, text) in edits {
            out.push_str(&source[at..*from]);
            out.push_str(text);
            at = *to;
        }
        out + &source[at..end]
    }

    fn whole(&self, source: &str) -> String {
        self.part(source, 0, source.len())
    }
}

fn text(source: &str, span: Span) -> &str {
    &source[span.start as usize..span.end as usize]
}

fn inside(span: Span, of: Span) -> bool {
    span.start >= of.start && span.end <= of.end
}

/// Each place in a part of the program where a type is written so, and that
/// is in no other such place.
fn written(ast: &Ast, source: &str, of: Span, ty: &str) -> Vec<Span> {
    let types = ast.types.iter().map(|ty| ty.span);
    let named = ast.exprs.iter().filter(|e| matches!(e.kind, ExprKind::TypeName(_))).map(|e| e.span);
    let mut found: Vec<Span> = types.chain(named).filter(|&span| inside(span, of) && text(source, span) == ty).collect();
    found.sort_by_key(|span| span.start);
    found.dedup_by_key(|span| span.start);
    found
}

/// The types written in a part of the program, each once. Not the brand that
/// a table is indexed by, which a type parameter is not, nor `[!]T`, which is
/// a type only behind its `*`, nor the results and the parameters that are
/// written as the fields of a struct.
fn types_in(ast: &Ast, source: &str, of: Span) -> Vec<String> {
    let indexed = |ty: &TypeExpr| match ty.kind {
        TypeKind::Array { len: ArrayLen::Expr(len), .. } => Some(text(source, ast.expr(len).span)),
        _ => None,
    };
    let fields = |ty: TypeId| matches!(ast.ty(ty).kind, TypeKind::Composite(_)).then(|| text(source, ast.ty(ty).span));
    let named = |ty: &TypeId| matches!(&ast.ty(*ty).kind, TypeKind::Composite(fields) if fields.iter().any(|field| field.name.is_some()));
    let results = ast.decls.iter().filter_map(|decl| function(decl)?.2.sig.result.filter(named).and_then(fields));
    let params = ast.types.iter().filter_map(|ty| if let TypeKind::Func { param, .. } = ty.kind { fields(param) } else { None });
    let not: Vec<&str> = ast.types.iter().filter_map(indexed).chain(results).chain(params).chain(["()"]).collect();
    let mut found: Vec<String> = Vec::new();
    for ty in ast.types.iter().filter(|ty| inside(ty.span, of)) {
        let ty = text(source, ty.span);
        if !found.iter().any(|other| other == ty) && !not.contains(&ty) && !ty.starts_with("[!]") {
            found.push(ty.to_string());
        }
    }
    found
}

/// A function that a module declares, and whether it exports it.
fn function(decl: &Decl) -> Option<(&Decl, bool, &FuncDecl)> {
    let (item, exported) = match &decl.kind {
        DeclKind::Export { item, .. } => (&**item, true),
        _ => (decl, false),
    };
    match &item.kind {
        DeclKind::Func(f) => Some((item, exported, f)),
        _ => None,
    }
}

/// The programs of the spec, the reference and `examples/`, each with a name.
pub fn programs(root: &Path, cases: &[Case]) -> Vec<(String, String)> {
    let modules = cases.iter().filter(|case| case.rule() == "Module");
    let mut programs: Vec<(String, String)> = modules.map(|case| (case.id(), case.block.content.clone())).collect();
    let mut todo = vec![root.join("examples")];
    while let Some(path) = todo.pop() {
        if let Ok(entries) = std::fs::read_dir(&path) {
            let mut inside: Vec<PathBuf> = entries.filter_map(|entry| Some(entry.ok()?.path())).collect();
            inside.sort();
            todo.extend(inside.into_iter().filter(|path| !path.ends_with("node_modules")));
        } else if path.extension().is_some_and(|extension| extension == "ents") {
            let id = path.strip_prefix(root).unwrap_or(&path).display().to_string();
            programs.extend(std::fs::read_to_string(&path).ok().map(|source| (id, source)));
        }
    }
    programs
}

/// Tries every function and every type of the sources that compile.
pub fn try_all(sources: &[(String, String)], threads: usize) -> Tally {
    let next = AtomicUsize::new(0);
    let tally = Mutex::new(Tally::default());
    let members: Vec<(&str, Vec<&str>)> = CLASSES.iter().map(|&class| (class, members(class))).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let work = || {
                while let Some((id, source)) = sources.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let found = try_program(id, source, &members);
                    tally.lock().expect("no thread stopped").add(found);
                }
            };
            std::thread::Builder::new().stack_size(encantis_core::STACK).spawn_scoped(scope, work).expect("a thread");
        }
    });
    let mut tally = tally.into_inner().expect("no thread stopped");
    tally.wrong.sort();
    tally
}

/// The types of `TYPES` that a class has.
fn members(class: &str) -> Vec<&'static str> {
    TYPES.into_iter().filter(|ty| is_of(DECLARED, ty, class)).collect()
}

fn is_of(source: &str, ty: &str, class: &str) -> bool {
    let asked = format!("{source}\nfunc asked__(comptime {PARAM}: {class}) -> u32 => 1\nfunc asks__() -> u32 => asked__({ty})\n");
    matches!(build(&asked), Built::Module(_))
}

fn try_program(id: &str, source: &str, members: &[(&str, Vec<&str>)]) -> Tally {
    let mut tally = Tally::default();
    let Ok(ast) = syntax::parse(source) else { return tally };
    if !matches!(build(source), Built::Module(_)) {
        return tally;
    }
    for decl in &ast.decls {
        if let Some((item, exported, f)) = function(decl) {
            try_function(id, source, &ast, (decl, item, exported), f, members, &mut tally);
        }
        if let DeclKind::Type(ty) = &decl.kind {
            if !ty.extern_layout {
                try_type(id, source, &ast, decl, ty, &mut tally);
            }
        }
    }
    tally
}

/// One type declaration, with each type written in it made its parameter.
fn try_type(id: &str, source: &str, ast: &Ast, item: &Decl, ty: &TypeDecl, tally: &mut Tally) {
    let Built::Module(plain) = build(source) else { return };
    let (name, body) = (&ty.name.text, ast.ty(ty.ty).span);
    let brand = if ty.brand { "brand " } else { "" };
    for given in types_in(ast, source, body) {
        // (a type that holds itself has its own name as an argument, where
        // the argument has to be made first)
        if given.contains(name.as_str()) {
            continue;
        }
        let mut made = Rewrite::default();
        for span in written(ast, source, body, &given) {
            made.put(span, PARAM);
        }
        let body = made.part(source, body.start as usize, body.end as usize);
        let mut applied = Rewrite::default();
        applied.put(
            item.span,
            format!("func {name}Given__(comptime {PARAM}: type) -> type => {brand}{body}\ntype {name} = {name}Given__({given})\n"),
        );
        let program = applied.whole(source);
        match build(&program) {
            Built::Module(bytes) if bytes == plain => tally.types += 1,
            Built::Module(_) => tally.wrong.push(format!("{id}: type {name} of {given} gives other bytes\n{program}")),
            Built::Refused(why) => tally.wrong.push(format!("{id}: type {name} of {given} is refused: {why}\n{program}")),
            Built::Unsupported => tally.unsupported += 1,
        }
    }
}

/// One function, with each type of its signature made its parameter, for each
/// class that has the type.
fn try_function(
    id: &str,
    source: &str,
    ast: &Ast,
    (decl, item, exported): (&Decl, &Decl, bool),
    f: &FuncDecl,
    members: &[(&str, Vec<&str>)],
    tally: &mut Tally,
) {
    let Some(name) = &f.name else { return };
    let mut params = Vec::new();
    for param in &f.sig.params {
        match &param.kind {
            ParamKind::Value { name: Some(_), ty } if !param.comptime => params.push(ast.ty(*ty).span),
            _ => return,
        }
    }
    if f.sig.plain {
        return;
    }
    // (in a function with a parameter of its name a call names that)
    let hides = |param: &Param| matches!(&param.kind, ParamKind::Value { name: Some(hides), .. } if hides.text == name.text);
    if ast.decls.iter().filter_map(function).any(|(_, _, other)| other.sig.params.iter().any(hides)) {
        return;
    }
    // The calls of it, by where their arguments begin. (One that is given as
    // a function is left as it is: a generic is none.)
    let open = |after: u32| source[after as usize..].find('(').map(|at| after as usize + at + 1);
    let (mut calls, mut names) = (Vec::new(), vec![name.span]);
    for e in &ast.exprs {
        let ExprKind::Call { callee, args } = &e.kind else { continue };
        let callee = ast.expr(*callee);
        let named = match &callee.kind {
            ExprKind::Ident(called) => called,
            ExprKind::Field { name: called, .. } => called,
            _ => continue,
        };
        if named.text == name.text {
            // (the parser may have read a call twice)
            let Some(at) = open(named.span.end) else { return };
            if !names.contains(&named.span) {
                calls.push((at, args.is_empty()));
                names.push(named.span);
            }
        }
    }
    if ast.exprs.iter().any(|e| matches!(&e.kind, ExprKind::Ident(used) if used.text == name.text && !names.contains(&used.span))) {
        return;
    }
    let Some(first) = open(name.span.end) else { return };
    let signature = Span {
        start: name.span.end,
        end: params.iter().chain(f.sig.result.map(|ty| ast.ty(ty).span).iter()).map(|s| s.end).max().unwrap_or(0),
    };

    // (a generic that is exported gives the host nothing)
    let mut plain = Rewrite::default();
    if exported {
        plain.0.push((decl.span.start as usize, item.span.start as usize, String::new()));
    }
    // One that calls it with arguments of the types it takes
    let caller = |made: &Rewrite, callee: &str, called: &str, types: &str| {
        let written = |span: Span| made.part(source, span.start as usize, span.end as usize).replace(PARAM, called);
        let takes: Vec<String> = params.iter().enumerate().map(|(i, &span)| format!("p{i}__: {}", written(span))).collect();
        let given: Vec<String> = (0..params.len()).map(|i| format!("p{i}__")).collect();
        let given = [types.to_string(), given.join(", ")].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ");
        match f.sig.result {
            Some(ty) => format!("\nfunc uses_{callee}({}) -> {} => {callee}({given})\n", takes.join(", "), written(ast.ty(ty).span)),
            None => format!("\nfunc uses_{callee}({}) {{ {callee}({given}) }}\n", takes.join(", ")),
        }
    };
    let whole = plain.whole(source) + &caller(&plain, &name.text, "", "");
    let Built::Module(bytes) = build(&whole) else { return };

    for ty in types_in(ast, source, signature) {
        let mut made = plain.clone();
        for span in written(ast, source, item.span, &ty) {
            made.put(span, PARAM);
        }
        // The function written out for a type, beside the original
        let copy = |ty: &str| {
            let mut copy = made.clone();
            for &span in names.iter().filter(|&&span| inside(span, item.span)) {
                copy.put(span, "copy__");
            }
            let copied = copy.part(source, item.span.start as usize, item.span.end as usize).replace(PARAM, ty);
            format!("{whole}\n{DECLARED}{copied}{}", caller(&made, "copy__", ty, ""))
        };
        let comma = |none: bool| if none { "" } else { ", " };
        let mut generic = made.clone();
        for &(at, none) in &calls {
            let inner = inside(Span { start: at as u32, end: at as u32 }, item.span);
            generic.insert(at, format!("{}{}", if inner { PARAM } else { &ty }, comma(none)));
        }
        for (class, members) in members {
            if !is_of(source, &ty, class) {
                continue;
            }
            let mut generic = generic.clone();
            generic.insert(first, format!("comptime {PARAM}: {class}{}", comma(params.is_empty())));
            let declared = generic.whole(source);
            let program = format!("{declared}{}", caller(&made, &name.text, &ty, &ty));
            let what = format!("{id}: {} with {ty} for a {class}", name.text);
            match build(&program) {
                Built::Unsupported => tally.unsupported += 1,
                Built::Module(given) if given == bytes => {
                    tally.accepted += 1;
                    // An instance for each other type is as the function
                    // written out for it
                    for other in members {
                        let instance =
                            format!("{program}\n{DECLARED}{}", caller(&made, &name.text, other, other).replace("uses_", "also_"));
                        match (build(&instance), build(&copy(other))) {
                            (Built::Unsupported, _) | (_, Built::Unsupported) | (Built::Module(_), Built::Module(_)) => {}
                            (Built::Refused(why), Built::Refused(_)) => {
                                let kind = format!("{class}: {}", kind_of(&why));
                                tally.late.entry(kind).or_insert((0, format!("{what}, given {other}: {why}\n{instance}"))).0 += 1;
                            }
                            (Built::Refused(why), _) => {
                                tally.wrong.push(format!("{what} is refused for {other} alone: {why}\n{instance}"));
                            }
                            (_, Built::Refused(why)) => {
                                let copied = copy(other);
                                tally.wrong.push(format!("{what} is accepted for {other}, written out it is refused: {why}\n{copied}"));
                            }
                        }
                    }
                }
                Built::Module(_) => tally.wrong.push(format!("{what} gives other bytes\n{program}")),
                Built::Refused(why) => {
                    // (those that differ most from a number are the last)
                    let mut unsupported = false;
                    let wrong = members.iter().rev().any(|other| match build(&copy(other)) {
                        Built::Refused(_) => true,
                        Built::Unsupported => {
                            unsupported = true;
                            false
                        }
                        Built::Module(_) => false,
                    });
                    if wrong {
                        tally.refused += 1;
                    } else if is_opaque(&why) {
                        tally.opaque.push((what, program));
                    } else if unsupported {
                        tally.unsupported += 1;
                    } else {
                        tally.wrong.push(format!("{what} is refused: {why}\n{program}"));
                    }
                }
            }
        }
    }
}

/// A program without its tests that import another file: the TypeScript
/// compiler is given the text alone and would find none. What is after them
/// stays on its line.
fn by_itself(source: &str) -> String {
    let Ok(ast) = syntax::parse(source) else { return source.to_string() };
    let of_file = |item: &Stmt| {
        let StmtKind::Item(item) = &item.kind else { return false };
        let DeclKind::Import(import) = &item.kind else { return false };
        [&b"./"[..], b"../", b"/"].iter().any(|start| import.module.bytes.starts_with(start))
    };
    let mut without = Rewrite::default();
    for decl in &ast.decls {
        let DeclKind::Test(test) = &decl.kind else { continue };
        if test.items.iter().any(|&item| of_file(ast.stmt(item))) {
            without.put(decl.span, "\n".repeat(text(source, decl.span).matches('\n').count()));
        }
    }
    without.whole(source)
}

/// Those of the programs that the TypeScript compiler says something else
/// of: where they are refused as a `T` meets another type, the first error
/// has to be the same, at the same place. (What else is said of a program
/// that is refused may differ.) With them how many it cannot answer, which
/// import a name from another file.
pub fn against_released(programs: &[(String, String)], workers: usize) -> (Vec<String>, usize) {
    let (next, wrong, partial) = (AtomicUsize::new(0), Mutex::new(Vec::new()), AtomicUsize::new(0));
    let rust = crate::fuzz::shared_rust();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                let mut pair = crate::fuzz::Pair::beside(rust.clone());
                while let Some((what, program)) = programs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let program = &by_itself(program);
                    let (ours, theirs) = pair.answers(program, false);
                    if theirs.partial {
                        partial.fetch_add(1, Ordering::Relaxed);
                    } else if ours.errors.first() != theirs.errors.first() {
                        let said = |errors: &[(String, u32, u32)]| {
                            errors.iter().map(|(message, line, col)| format!("  {line}:{col} {message}\n")).collect::<String>()
                        };
                        let detail = format!("rust:\n{}ts:\n{}", said(&ours.errors), said(&theirs.errors));
                        wrong.lock().unwrap().push(format!("{what} is refused otherwise by the TypeScript compiler\n{detail}{program}"));
                    }
                }
            });
        }
    });
    (wrong.into_inner().unwrap(), partial.into_inner())
}

/// Whether an error is that a value of the type parameter meets one of
/// another type, and nothing more. That it is right to say so is not known
/// from the program: `against_released` asks the TypeScript compiler.
fn is_opaque(why: &str) -> bool {
    // (without what it says to write, and of which variable)
    let why =
        [": give the value", ": a value of the type parameter", ": '"].iter().fold(why, |why, hint| why.split(hint).next().unwrap_or(why));
    // (a variable that a pattern assigns, and what a call is given)
    let one = [format!("({PARAM}) from a field of type "), format!(" accepts ({PARAM})")];
    if one.iter().any(|one| why.contains(one)) {
        return true;
    }
    let sides = [("cannot assign ", " to "), ("cannot be applied to ", " and "), ("different types: ", " and "), ("operands: ", " and ")];
    sides.iter().any(|(start, between)| {
        let Some((_, rest)) = why.split_once(start) else { return false };
        let Some((left, right)) = rest.split_once(between) else { return false };
        // (by itself, or as a part of what each side is)
        left.contains(PARAM) != right.contains(PARAM)
    })
}

/// An error without the names and the numbers in it.
fn kind_of(message: &str) -> String {
    let message = message.split(", in ").next().unwrap_or(message);
    let mut kind = String::new();
    let mut quoted = false;
    for c in message.chars() {
        match c {
            '\'' => {
                quoted = !quoted;
                kind.push(c);
            }
            _ if quoted => {}
            c if c.is_ascii_digit() && kind.ends_with('#') => {}
            c if c.is_ascii_digit() => kind.push('#'),
            c => kind.push(c),
        }
    }
    kind
}
