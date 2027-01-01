//! A program of one file written as a program of two: a part of its
//! declarations goes to a file of its own, exported there, and the rest
//! imports them (reference 7.1, Source modules). It is the same program, so
//! what the compiler makes of it is the same: the same errors, and the same
//! module but for names and the order of what it holds. This needs no other
//! compiler to say what is right.
//!
//! A generic is given as anything else is, and the functions given to one are
//! of either file. In some of the programs it is not, and goes where all that
//! names it does, or each file has one of its own, which are two of one name.
//!
//! Where the program is right, it is written in other ways too (`others`):
//! with one name for two things of the two files, with another name for what
//! is imported, with a third file, and with what only tests name imported by
//! those tests.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use encantis_core::diag::Diagnostic;
use encantis_core::load::{Given, Loader, Sources};
use encantis_core::sema::hir::Builtin;
use encantis_core::span::Span;
use encantis_core::syntax::ast::{Ast, Body, Decl, DeclKind, FuncDecl, ImportKind, PatternKind, StmtKind, StrLit};
use encantis_core::syntax::lexer::{lex, Tok};
use encantis_core::syntax::parser::is_primitive;
use encantis_core::syntax::{parse, SyntaxError};
use encantis_core::wasm::emit::emit;
use encantis_core::{compile_sources, Compiled, Options};

use crate::fuzz::rng::Rng;
use crate::same::{same, unquoted, Same};

/// A program in both forms.
pub struct Split {
    /// Of one file, which has the declarations of the other two in the order
    /// that those are checked in: the library's, then the rest. What moved
    /// is not exported to the host, which sees the entry's exports alone.
    pub one: String,
    pub main: String,
    /// `lib.ents`, which `main` imports
    pub lib: String,
    /// Something is written in both, by the import or as a generic of each,
    /// or is a def that the library gives: what is wrong with it may be said
    /// more than once
    twice: bool,
    /// The program of several files written in other ways
    others: Vec<Other>,
}

/// A program written in another way.
struct Other {
    /// What is other in it
    how: &'static str,
    text: String,
    /// What it is held to, where that is not the program of two files
    like: Option<String>,
}

impl Other {
    fn new(how: &'static str, text: String) -> Self {
        Other { how, text, like: None }
    }
}

/// A declaration of a program.
struct Part<'a> {
    decl: &'a Decl,
    /// The declaration without its `export`
    inner: &'a Decl,
    /// The names that it declares
    names: Vec<String>,
    /// The names written in it, its own too, and those of what is no
    /// declaration: more than it uses, and never fewer
    uses: BTreeSet<&'a str>,
}

impl Part<'_> {
    /// Whether a module can give another what it declares. (A function of a
    /// primitive type's name has none that either may have.)
    fn is_given(&self) -> bool {
        match &self.inner.kind {
            DeclKind::Func(func) => func.name.as_ref().is_some_and(|name| !is_primitive(&name.text)),
            DeclKind::Global { pattern, .. } => matches!(pattern.kind, PatternKind::Name(_)),
            DeclKind::Def { .. } | DeclKind::Type(_) | DeclKind::Enum(_) | DeclKind::TypeFunc(_) => true,
            _ => false,
        }
    }

    fn is_generic(&self) -> bool {
        match &self.inner.kind {
            DeclKind::Func(func) => is_generic(func),
            kind => matches!(kind, DeclKind::TypeFunc(_)),
        }
    }

    /// Whether each file may have what it declares as its own and it is
    /// what it was: a generic, but for a brand, which would be two.
    fn may_be_two(&self) -> bool {
        match &self.inner.kind {
            DeclKind::Func(func) => func.name.is_some() && is_generic(func),
            DeclKind::TypeFunc(func) => !func.brand,
            _ => false,
        }
    }
}

fn is_generic(func: &FuncDecl) -> bool {
    func.sig.params.iter().any(|param| param.comptime)
}

/// Where a declaration of a program goes.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Goes {
    Lib,
    Both,
    Main,
}

/// The names written in a part of a source.
fn names_in(source: &str) -> BTreeSet<&str> {
    let tokens = lex(source);
    tokens.iter().filter(|token| matches!(token.kind, Tok::Ident | Tok::TypeIdent)).map(|token| token.span.text(source)).collect()
}

/// The names that a declaration gives something.
pub fn declared(decl: &Decl) -> Vec<String> {
    let text = |name: &StrLit| String::from_utf8_lossy(&name.bytes).into_owned();
    match &decl.kind {
        DeclKind::Func(func) => func.name.iter().map(|name| name.text.clone()).collect(),
        DeclKind::TypeFunc(func) => vec![func.name.text.clone()],
        DeclKind::Type(ty) => vec![ty.name.text.clone()],
        DeclKind::Enum(of) => std::iter::once(&of.name).chain(of.variants.iter().map(|v| &v.name)).map(|name| name.text.clone()).collect(),
        DeclKind::Data(data) => vec![data.name.text.clone()],
        DeclKind::Def { name, .. } => vec![name.text.clone()],
        DeclKind::Global { pattern, .. } => match &pattern.kind {
            PatternKind::Name(name) => vec![name.text.clone()],
            _ => Vec::new(),
        },
        DeclKind::Import(import) => import
            .items
            .iter()
            .map(|item| match &item.kind {
                ImportKind::Func { name: Some(name), .. }
                | ImportKind::Global { name, .. }
                | ImportKind::Def { name }
                | ImportKind::Type(encantis_core::syntax::ast::TypeDecl { name, .. })
                | ImportKind::TypeFunc { name, .. }
                | ImportKind::Name(name) => name.text.clone(),
                ImportKind::Func { name: None, .. } => text(&item.name),
            })
            .collect(),
        DeclKind::Export { item, .. } => declared(item),
        DeclKind::Memory { .. } | DeclKind::Test(_) => Vec::new(),
    }
}

/// Whether the program, or a test of it, imports another file.
fn imports_a_file(ast: &Ast) -> bool {
    let source = |decl: &Decl| matches!(&decl.kind, DeclKind::Import(import) if encantis_core::load::is_source(&import.module.bytes));
    let mut items: Vec<_> = Vec::new();
    for decl in &ast.decls {
        if source(decl) {
            return true;
        }
        if let DeclKind::Test(test) = &decl.kind {
            items.extend(test.items.iter().copied());
        }
    }
    while let Some(item) = items.pop() {
        let StmtKind::Item(decl) = &ast.stmt(item).kind else { continue };
        if source(decl) {
            return true;
        }
        if let DeclKind::Test(test) = &decl.kind {
            items.extend(test.items.iter().copied());
        }
    }
    false
}

const MAIN: &str = "/main.ents";
const THIRD: &str = "a third file";

/// The files that come after it in a program that is written as one text,
/// as the fuzzer hands one over (`fuzz-oracle.ts` reads the first too), and
/// the line before each. It is a comment, so the text is still one that
/// parses, and is made small as any.
const AFTER: [(&str, &str); 2] = [("/lib.ents", BETWEEN), ("/mid.ents", "//// mid.ents\n")];
const BETWEEN: &str = "//// lib.ents\n";

/// The files of a program that is one text: each its path, its text and
/// where that begins.
pub fn files_in(text: &str) -> Vec<(&'static str, &str, u32)> {
    let mut files = vec![(MAIN, text, 0)];
    for (path, line) in AFTER {
        let (_, rest, from) = files[files.len() - 1];
        let Some((before, after)) = rest.split_once(line).filter(|(before, _)| before.ends_with('\n')) else { break };
        files.last_mut().expect("the entry").1 = before;
        files.push((path, after, from + (before.len() + line.len()) as u32));
    }
    files
}

/// The program that a text is (`files_in`). An error's place is one of the
/// text.
pub fn sources_in(text: &str, tests: bool) -> Result<Sources, SyntaxError> {
    let files = files_in(text);
    if files.len() == 1 {
        return Sources::of(MAIN, text);
    }
    let mut loader = Loader::new(MAIN, tests);
    while !loader.wanted().is_empty() {
        for path in loader.wanted().to_vec() {
            let file = files.iter().find(|(of, ..)| *of == path);
            loader.give(&path, file.map(|(_, text, _)| Given { text: text.to_string(), is: path.clone() }));
        }
    }
    loader.finish().map_err(|errors| {
        let unread = files.iter().find_map(|(_, text, from)| parse(text).err().map(|e| (e, *from)));
        match unread {
            Some((e, from)) => SyntaxError { span: Span::new(e.span.start + from, e.span.end + from), ..e },
            None => SyntaxError { span: Span::new(0, 0), message: errors[0].message.clone() },
        }
    })
}

/// Where a place in a program is in the text that it was given as.
pub fn place_in(text: &str, sources: &Sources, at: u32) -> u32 {
    let file = sources.file_at(at);
    let (path, from) = (&sources.files[file].path, sources.files[file].span.start);
    let start = files_in(text).iter().find(|(of, ..)| of == path).map_or(0, |(.., start)| *start);
    at - from + start
}

/// A function's declaration without its body, as an import writes it.
pub fn without_body(source: &str, ast: &Ast, func: &FuncDecl) -> Option<String> {
    let start = func.name.as_ref()?.span.start;
    let end = match func.body {
        Body::Block(block) => ast.block(block).span.start,
        Body::Arrow(value) => ast.expr(value).span.start,
    };
    let head = Span::new(start, end).text(source).trim_end();
    Some(format!("func {}", head.strip_suffix("=>").unwrap_or(head).trim_end()))
}

/// Splits a program. The library needs nothing of the rest, as files do not
/// import each other in a circle: what a declaration left behind names goes
/// where it can. None where nothing can move, or the source does not parse
/// or has files already.
pub fn split(source: &str, rng: &mut Rng) -> Option<Split> {
    let mut split = in_two(source, rng, None)?;
    if rng.chance(50) {
        let other = one_name_for_two(&split, rng);
        split.others.extend(other);
    }
    if rng.chance(50) {
        let text = by_another_name(&split);
        split.others.extend(text.map(|text| Other::new("another name for what is imported", text)));
    }
    if rng.chance(50) {
        // (what the library gives stays in it)
        if let Some(library) = in_two(&split.lib, rng, Some("mid")) {
            let (_, line) = AFTER[1];
            let text = format!("{}{BETWEEN}{}{line}{}", split.main, library.main, library.lib);
            split.others.push(Other::new(THIRD, text));
        }
    }
    Some(split)
}

/// The program with the name that something of the rest has given to what
/// the library has for itself: neither file names the other's. It is held to
/// the one with a name of its own there, which in the names of instances,
/// that put them in order, stands where this one does.
fn one_name_for_two(split: &Split, rng: &mut Rng) -> Option<Other> {
    let (main, lib) = (parse(&split.main).ok()?, parse(&split.lib).ok()?);
    let (here, there) = (names_in(&split.main), names_in(&split.lib));
    let own = lib.decls.iter().filter(|decl| !matches!(decl.kind, DeclKind::Import(_) | DeclKind::Export { .. }));
    // (a name of the language's may be called as what it is there, and the
    // declaration named beside it)
    let free = |name: &String| !is_primitive(name) && Builtin::named(name).is_none();
    let own = own.filter_map(|decl| declared(decl).into_iter().next()).filter(|name| !here.contains(name.as_str()) && free(name));
    let own: Vec<String> = own.collect();
    let theirs = main.decls.iter().flat_map(declared).filter(|name| !there.contains(name.as_str()) && free(name));
    let theirs: Vec<String> = theirs.collect();
    if own.is_empty() || theirs.is_empty() {
        return None;
    }
    let (from, to) = (&own[rng.below(own.len())], &theirs[rng.below(theirs.len())]);
    if is_type(from) != is_type(to) {
        return None;
    }
    let own = format!("{to}0");
    if here.contains(own.as_str()) || there.contains(own.as_str()) {
        return None;
    }
    let text = |name: &str| format!("{}{BETWEEN}{}", split.main, renamed(&split.lib, from, name));
    Some(Other { how: "one name for two things", text: text(to), like: Some(text(&own)) })
}

/// The program with other names for what it imports with a declaration, where
/// that is all the name is in the library.
fn by_another_name(split: &Split) -> Option<String> {
    let main = parse(&split.main).ok()?;
    let tokens = lex(&split.lib);
    let mut text = split.main.clone();
    // (the parts of a global are exported by the names of its fields)
    let own = lex(&split.main);
    let is_global = |decl: &Decl| matches!(&decl.kind, DeclKind::Export { item, .. } if matches!(item.kind, DeclKind::Global { .. }));
    let exports_fields = main.decls.iter().any(is_global);
    let is_field = |name: &str| own.windows(2).any(|pair| pair[0].span.text(&split.main) == name && pair[1].span.text(&split.main) == ":");
    for import in main.decls.iter().filter_map(|decl| if let DeclKind::Import(import) = &decl.kind { Some(import) } else { None }) {
        for item in &import.items {
            let (ImportKind::Func { name: Some(name), .. }
            | ImportKind::TypeFunc { name, .. }
            | ImportKind::Global { name, .. }
            | ImportKind::Def { name }) = &item.kind
            else {
                continue;
            };
            // (a variable of a builtin's name leaves the builtin to be called)
            if Builtin::named(&name.text).is_some() || exports_fields && is_field(&name.text) {
                continue;
            }
            let other = format!("{}_here", name.text);
            if tokens.iter().filter(|token| token.span.text(&split.lib) == name.text).count() == 1 && !text.contains(&other) {
                text = renamed(&text, &name.text, &other);
            }
        }
    }
    (text != split.main).then(|| format!("{text}{BETWEEN}{}", split.lib))
}

/// A text with another name wherever it has this one.
fn renamed(text: &str, from: &str, to: &str) -> String {
    let mut out = String::new();
    let mut at = 0;
    for token in lex(text) {
        if matches!(token.kind, Tok::Ident | Tok::TypeIdent) && token.span.text(text) == from {
            out.push_str(&text[at..token.span.start as usize]);
            out.push_str(to);
            at = token.span.end as usize;
        }
    }
    out.push_str(&text[at..]);
    out
}

/// The program in two files, and written in other ways. `library`: what is
/// split is a library itself, whose exports stay in it, and this is the name
/// of the file that it imports.
fn in_two(source: &str, rng: &mut Rng, library: Option<&str>) -> Option<Split> {
    let ast = parse(source).ok()?;
    if imports_a_file(&ast) {
        return None;
    }
    let parts: Vec<Part> = ast
        .decls
        .iter()
        .map(|decl| {
            let inner = if let DeclKind::Export { item, .. } = &decl.kind { item } else { decl };
            Part { decl, inner, names: declared(decl), uses: names_in(decl.span.text(source)) }
        })
        .collect();
    let mut declares: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, part) in parts.iter().enumerate() {
        for name in &part.names {
            declares.entry(name).or_default().push(i);
        }
    }
    // What stays: the tests, some of the others (more of the exports, which
    // the host sees of the entry alone), and then whatever names one that
    // stays, or has its name too, or cannot be given to one. In some of the
    // programs no generic is given, and one that both files name is written
    // in both, in some of those.
    let mut left = |part: &Part| {
        let is_exported = matches!(part.decl.kind, DeclKind::Export { .. });
        let stays = matches!(part.inner.kind, DeclKind::Test(_))
            || is_exported && library.is_some()
            || rng.chance(if is_exported { 50 } else { 15 });
        if stays {
            Goes::Main
        } else {
            Goes::Lib
        }
    };
    let mut goes: Vec<Goes> = parts.iter().map(&mut left).collect();
    let generics_given = rng.chance(70);
    // (of two of one name, where one is a generic, nothing more is said in
    // their file, and an import that names one has no second)
    let contested = |name: &String| {
        let by = &declares[name.as_str()];
        by.len() > 1 && by.iter().any(|&i| parts[i].is_generic())
    };
    let is_given = |part: &Part| part.is_given() && (generics_given || !part.is_generic()) && !part.names.iter().any(contested);
    let in_both = rng.chance(60);
    let mut todo: Vec<usize> = (0..parts.len()).filter(|&i| goes[i] == Goes::Main).collect();
    while let Some(i) = todo.pop() {
        for (j, part) in parts.iter().enumerate() {
            let names_it = parts[i].names.iter().any(|name| part.uses.contains(name.as_str()) || part.names.contains(name));
            let named_by_it = !is_given(part) && part.names.iter().any(|name| parts[i].uses.contains(name.as_str()));
            let to = if goes[i] == Goes::Main && names_it {
                Goes::Main
            } else if !named_by_it {
                continue;
            } else if in_both && part.may_be_two() && declares[part.names[0].as_str()].len() == 1 {
                Goes::Both
            } else {
                Goes::Main
            };
            if to > goes[j] {
                goes[j] = to;
                todo.push(j);
            }
        }
    }

    let moved = |name: &str| declares.get(name).is_some_and(|by| by.iter().any(|&i| goes[i] == Goes::Lib));
    // What the import gives, by its names here, in the order that they are
    // written. An import written with its declaration names more.
    let mut wanted: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut found: Vec<String> = Vec::new();
    for (part, _) in parts.iter().zip(&goes).filter(|(_, goes)| **goes != Goes::Lib) {
        found.extend(part.uses.iter().filter(|name| moved(name)).map(|name| name.to_string()));
    }
    found.sort();
    let mut exported: HashMap<usize, Option<String>> = HashMap::new();
    while let Some(name) = found.pop() {
        if wanted.contains_key(&name) {
            continue;
        }
        // (of an enum of a name that is declared already, nothing is)
        let &i = declares[name.as_str()].iter().find(|&&i| goes[i] == Goes::Lib && declares[parts[i].names[0].as_str()][0] == i)?;
        let mut written = None;
        if rng.chance(30) {
            let given = |name: &String| !moved(name) || declares[name.as_str()].iter().all(|&i| is_given(&parts[i]));
            if let Some((more, text)) = declaration(source, &ast, parts[i].inner).filter(|(more, _)| more.iter().all(given)) {
                // (a type is exported by its own name)
                let by = match &parts[i].inner.kind {
                    DeclKind::Type(_) => None,
                    _ => rng.chance(50).then(|| format!("the {name}")),
                };
                written = Some(format!("\"{}\" {text}", by.as_deref().unwrap_or(&name)));
                exported.insert(i, by);
                found.extend(more.into_iter().filter(|name| moved(name)));
            }
        }
        exported.entry(i).or_default();
        wanted.insert(name, written);
    }
    if wanted.is_empty() {
        return None;
    }
    // What tests alone name, which they may import for themselves: no type
    // but a generic one and no variant, and nothing that another import
    // writes out
    let in_an_import = |name: &str| {
        let others = wanted.iter().filter(|(of, _)| *of != name).filter_map(|(_, written)| written.as_ref());
        others.into_iter().any(|written| names_in(written).contains(name))
    };
    let is_test = |part: &Part| matches!(part.inner.kind, DeclKind::Test(_));
    let by_tests = |name: &str| {
        let mut rest = parts.iter().zip(&goes).filter(|(_, goes)| **goes != Goes::Lib);
        rest.all(|(part, _)| is_test(part) || !part.uses.contains(name))
    };
    let may = |name: &str| !is_type(name) || declares[name].iter().all(|&i| parts[i].is_generic());
    let of_tests: BTreeSet<String> = wanted.keys().filter(|name| may(name) && !in_an_import(name) && by_tests(name)).cloned().collect();

    let mut lib = String::new();
    // (what a comment tells the fuzzer is of the whole program)
    let comment = |line: &&str| line.starts_with("// ");
    let mut one: String = source.lines().filter(comment).map(|line| format!("{line}\n")).collect();
    let items: BTreeMap<String, String> = wanted
        .into_iter()
        .map(|(name, written)| {
            let item = written.unwrap_or_else(|| format!("\"{name}\""));
            (name, item)
        })
        .collect();
    let import = |which: &dyn Fn(&str) -> bool| {
        let items: Vec<&str> = items.iter().filter(|(name, _)| which(name)).map(|(_, item)| item.as_str()).collect();
        (!items.is_empty()).then(|| format!("import \"./{}\" ({})", library.unwrap_or("lib"), items.join("\n  ")))
    };
    let mut main = format!("{one}{}\n", import(&|_| true)?);
    // (the program has the library without its tests too)
    let mut tests_import =
        import(&|name| !of_tests.contains(name)).filter(|_| !of_tests.is_empty()).map(|import| format!("{one}{import}\n"));
    for (i, part) in parts.iter().enumerate().filter(|(i, _)| goes[*i] != Goes::Main) {
        let text = part.inner.span.text(source);
        one.push_str(&format!("{text}\n"));
        let export = match (exported.get(&i), &part.inner.kind) {
            (Some(None), _) => "export ".to_string(),
            (Some(Some(by)), _) => format!("export \"{by}\" "),
            // (the memory is the program's, wherever it is declared)
            (None, DeclKind::Memory { .. }) => Span::new(part.decl.span.start, part.inner.span.start).text(source).to_string(),
            (None, _) => String::new(),
        };
        lib.push_str(&format!("{export}{text}\n"));
        if matches!(part.inner.kind, DeclKind::Memory { .. }) {
            one.truncate(one.len() - text.len() - 1);
            one.push_str(&format!("{export}{text}\n"));
        }
    }
    for (part, goes) in parts.iter().zip(&goes).filter(|(_, goes)| **goes != Goes::Lib) {
        let text = part.decl.span.text(source);
        if *goes == Goes::Main {
            one.push_str(&format!("{text}\n"));
        }
        main.push_str(&format!("{text}\n"));
        if let Some(program) = &mut tests_import {
            let own = import(&|name| is_test(part) && of_tests.contains(name) && part.uses.contains(name)).unwrap_or_default();
            let (title, body) = text.split_at(if own.is_empty() { 0 } else { body_of(text)? });
            program.push_str(&format!("{title}{own}{body}\n"));
        }
    }
    // (what is wrong with a def of the library is said at each name of it)
    let gives_a_def = exported.keys().any(|&i| matches!(parts[i].inner.kind, DeclKind::Def { .. }));
    let twice = goes.contains(&Goes::Both) || gives_a_def || items.values().any(|item| !item.ends_with('"'));
    let others = tests_import.map(|program| {
        // (and has nothing of the library's tests)
        let text = format!("{program}{BETWEEN}{lib}test \"the library's\" {{ assert is_not_there }}\n");
        Other::new("what tests name imported by them", text)
    });
    Some(Split { one, main, lib, twice, others: others.into_iter().collect() })
}

/// Where the body of a test begins, behind its brace.
fn body_of(test: &str) -> Option<usize> {
    lex(test).iter().find(|token| token.span.text(test) == "{").map(|token| token.span.end as usize)
}

fn is_type(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
}

/// The declaration of an import written out, and the names that it needs:
/// none for what has none that is written so. (Of a generic's nothing is
/// looked up but its classes.)
fn declaration(source: &str, ast: &Ast, decl: &Decl) -> Option<(Vec<String>, String)> {
    let text = match &decl.kind {
        DeclKind::Func(func) => without_body(source, ast, func)?,
        DeclKind::TypeFunc(func) => {
            let head = Span::new(func.name.span.start, ast.ty(func.body).span.start).text(source).trim_end();
            format!("func {}", head.strip_suffix("brand").unwrap_or(head).trim_end().strip_suffix("=>")?.trim_end())
        }
        DeclKind::Global { ty: Some(ty), pattern, .. } => {
            format!("global {}: {}", pattern.span.text(source), ast.ty(*ty).span.text(source))
        }
        DeclKind::Def { name, .. } => format!("def {}", name.text),
        DeclKind::Type(_) => decl.span.text(source).to_string(),
        _ => return None,
    };
    let of_generic = match &decl.kind {
        DeclKind::Func(func) => is_generic(func),
        kind => matches!(kind, DeclKind::TypeFunc(_)),
    };
    let names = if of_generic { Vec::new() } else { names_in(&text).into_iter().map(str::to_string).collect() };
    Some((names, text))
}

impl Split {
    /// What is other in the ways that the program is written in besides.
    pub fn others(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.others.iter().map(|other| other.how)
    }

    /// The two files as one text (`files_in`).
    pub fn text(&self) -> String {
        format!("{}{BETWEEN}{}", self.main, self.lib)
    }

    /// Holds the program of two files to the one of one file.
    pub fn check(&self) -> Result<Held, String> {
        let made = |text: &str, tests: bool| sources_in(text, tests).map_err(|e| e.message).map(|sources| built(&sources, tests));
        let (one, two) = (|tests: bool| made(&self.one, tests), |tests: bool| made(&self.text(), tests));
        let (single, double) = (one(true)?, two(true)?);
        if single.unsupported().next().is_some() {
            return Ok(Held::Unsupported);
        }
        let (mut alone, mut apart) = (errors_of(&single), errors_of(&double));
        if self.twice {
            alone.dedup();
            apart.dedup();
        }
        if alone != apart {
            return Err(format!("the errors differ\n  one file:  {alone:?}\n  two files: {apart:?}"));
        }
        // What is wrong with the library is what is wrong with it alone: a
        // mistake of the rest is said of the rest. (Not so of its memory,
        // which is the program's: the rest may write it, or need more.)
        let own = |d: &&Diagnostic| !d.message.contains("page of memory") && d.required_from.is_empty();
        let sources = sources_in(&self.lib, false).map_err(|e| e.message)?;
        let there = |d: &&Diagnostic| !in_a_generic_type(&sources, d.span.start);
        let lib = built(&sources, false);
        let of_lib = said(lib.errors().chain(lib.unsupported()).filter(own).filter(there));
        // (Nor of what is asked of the library's generics, and a generic type
        // is looked at where it is first applied.)
        let sources = sources_in(&self.text(), true).map_err(|e| e.message)?;
        let there = |d: &&Diagnostic| sources.file_at(d.span.start) > 0 && !in_a_generic_type(&sources, d.span.start);
        let in_both = said(double.errors().chain(double.unsupported()).filter(own).filter(there));
        if of_lib != in_both {
            return Err(format!("the library has other errors\n  alone:   {of_lib:?}\n  in both: {in_both:?}"));
        }
        // And one that is refused for what the other file asks of it is told of
        // there, where it asks for it: of the first that is wrong in that.
        let is_main = |at: u32| sources.file_at(at) == 0;
        let asked_at = |d: &Diagnostic, at: u32| !is_main(d.span.start) && d.required_from.contains(&at);
        let place = |at: u32| {
            let (line, col) = sources.line_col(at);
            format!("({}:{line}:{col})", sources.shown(sources.file_at(at)))
        };
        let told = |at: u32| {
            let mut told = double.errors().filter(|d| d.span.start == at && TOLD.iter().any(|told| d.message.contains(told)));
            told.any(|told| {
                let mut asked = double.errors().filter(|d| asked_at(d, at));
                asked.any(|d| told.message.contains(&place(d.span.start)))
            })
        };
        for wrong in double.errors().filter(|d| !is_main(d.span.start)) {
            let mut from = wrong.required_from.iter().filter(|&&at| is_main(at)).peekable();
            if from.peek().is_some() && !from.any(|&at| told(at)) {
                return Err(format!("the one that imports is not told of what it asks for: {}", wrong.message));
            }
        }
        let (Some(with), Some(with_two)) = (&single.module, &double.module) else {
            return if alone.is_empty() { Err("no module, and no error".to_string()) } else { Ok(Held::Errors) };
        };
        let gives = |module: &encantis_core::wasm::Module| {
            let ran = encantis_cli::validate(&emit(module)).and_then(|()| encantis_cli::run_tests(&emit(module)));
            ran.map(|(ran, failed)| (ran, failed.into_iter().map(|failure| (failure.test, failure.trap)).collect::<Vec<_>>()))
        };
        let (gave, gave_two) = (gives(with), gives(with_two));
        if gave != gave_two {
            return Err(format!("the tests give something else\n  one file:  {gave:?}\n  two files: {gave_two:?}"));
        }
        // (the literals of the library's code lie before the rest's data)
        let (Some(plain), Some(plain_two)) = (one(false)?.module, two(false)?.module) else {
            return Err("no module without the tests".to_string());
        };
        let held = |one: &str, two: &str, tests: bool| {
            let sources = |text: &str| sources_in(text, tests).map_err(|e| e.message);
            same(&sources(one)?, &sources(two)?, tests)
        };
        let same = held(&self.one, &self.text(), false).map_err(|why| format!("the modules differ: {why}"))?;
        let tested = held(&self.one, &self.text(), true).map_err(|why| format!("the modules with their tests differ: {why}"))?;
        for Other { how, text, like } in &self.others {
            let (with, without) = (made(text, true)?, made(text, false)?);
            let (Some(with), Some(without)) = (&with.module, &without.module) else {
                return Err(format!("with {how} it is refused: {:?}\n{text}", errors_of(&with)));
            };
            if gives(with) != gave_two {
                return Err(format!("with {how} the tests give something else\n{text}"));
            }
            let like = like.as_ref().map(|like| made(like, false)).transpose()?.and_then(|like| like.module);
            // (the order of the declarations is another with a third file)
            if emit(without) != emit(like.as_ref().unwrap_or(&plain_two)) {
                let same = if *how == THIRD { held(text, &self.text(), false) } else { Err("other bytes".to_string()) };
                same.map_err(|why| format!("with {how} it is another module: {why}\n{text}"))?;
            }
        }
        Ok(match same {
            _ if same.worked + tested.worked > 0 => Held::Worked,
            _ if same.close || tested.close => Held::Close,
            _ if same.far || tested.far => Held::Far,
            _ if emit(&plain) == emit(&plain_two) => Held::Bytes,
            Same { moved: 0, .. } => Held::Order,
            _ => Held::Addresses,
        })
    }
}

/// How far the two are the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Held {
    Bytes,
    /// The same functions, globals, data and exports, in another order
    Order,
    /// The same but for where the data lies: each address is that of the
    /// same data in the other
    Addresses,
    /// The same but for that, with the data of both moved on: where it lies
    /// the code has one or the other form by how long an address is
    Far,
    /// The same but for that, and of an address at the end of a literal it is
    /// not known whether it is the next one's
    Close,
    /// The same but for that, and for numbers worked out from addresses
    Worked,
    /// The same errors
    Errors,
    Unsupported,
}

fn built(sources: &Sources, tests: bool) -> Compiled {
    compile_sources(sources, Options { tests, ..Options::default() })
}

fn errors_of(compiled: &Compiled) -> Vec<String> {
    said(compiled.errors().chain(compiled.unsupported()))
}

/// Whether a place is in the declaration of a generic type.
fn in_a_generic_type(sources: &Sources, at: u32) -> bool {
    sources.decls(sources.file_at(at)).iter().any(|decl| {
        let inner = if let DeclKind::Export { item, .. } = &decl.kind { item } else { decl };
        matches!(inner.kind, DeclKind::TypeFunc(_)) && decl.span.start <= at && at < decl.span.end
    })
}

/// What another module is told beside an error that is said where it is.
const TOLD: [&str; 3] = [" cannot be instantiated: ", " cannot be applied: ", " is refused where it is declared ("];

/// What is said, in no order: without the places in it and what a name is
/// there, an import or what it imports, without the file of a function that
/// a generic is given, without a name that is proposed, as a file sees
/// fewer, and without what another module is told.
fn said<'d>(diagnostics: impl Iterator<Item = &'d Diagnostic>) -> Vec<String> {
    let plain = |message: &str| {
        let message = message.split(" — did you mean '").next().unwrap_or(message).replace("lib.ents:", "").replace(" (lib.ents)", "");
        let message = message.replace(" (main.ents)", "");
        let message = message.replace(", in lib.ents", "").replace(", in main.ents", "");
        let mut out = String::new();
        let mut rest = message.as_str();
        // (`3:14`, and `on line 3`)
        while let Some(at) = rest.find(|c: char| c.is_ascii_digit()) {
            let (before, number) = rest.split_at(at);
            let digits = |text: &str| text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let line = digits(number);
            let place = number[line..].strip_prefix(':').map(digits).filter(|&col| col > 0);
            let end = line + place.map_or(0, |col| col + 1);
            out.push_str(before);
            out.push_str(if place.is_some() || before.ends_with(" line ") { "_" } else { &number[..end] });
            rest = &number[end..];
        }
        out.push_str(rest);
        match out.split_once("cannot reuse the name of ").zip(out.rfind(" (first declared")) {
            Some(((before, _), first)) => format!("{before}cannot reuse the name of _{}", &out[first..]),
            None => out,
        }
    };
    let told = |d: &&Diagnostic| TOLD.iter().any(|told| d.message.contains(told));
    let mut said: Vec<String> = diagnostics.filter(|d| !told(d)).map(|d| plain(&d.message)).collect();
    said.sort();
    said
}

/// A form with the numbers in the compiler's own names (`$__for_ptr_169`,
/// some of them places in the source) counted in the order they come in. (A
/// name in quotes is the program's.)
pub(crate) fn without_offsets(form: &str) -> String {
    let mut numbers = HashMap::new();
    unquoted(form, |names| numbers_counted(names, &mut numbers))
}

fn numbers_counted(form: &str, numbers: &mut HashMap<String, usize>) -> String {
    let mut pieces = form.split("$__");
    let mut out = pieces.next().unwrap_or("").to_string();
    for piece in pieces {
        let (name, rest) = piece.split_at(piece.find([' ', ')', '\n']).unwrap_or(piece.len()));
        out.push_str("$_");
        for part in name.split('_') {
            out.push('_');
            if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
                let next = numbers.len();
                out.push_str(&numbers.entry(part.to_string()).or_insert(next).to_string());
            } else {
                out.push_str(part);
            }
        }
        out.push_str(rest);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_split_and_is_the_same() {
        let source = "export def side = 4\nglobal turns: u32 = 0\ndata row = mut [0:u8; side]\n\
                      type At = (x: u32, y: u32)\nenum Move { Stay, Go(At) }\n\
                      export func go(m: Move) -> u32 => if let Go(at) = m { step(at) } else { 0 }\n\
                      func step(at: At) -> u32 {\n  turns += 1\n  row[0] = 7\n  return at.x + at.y + side\n}\n\
                      test \"one\" { assert go(Go((1, 2))) == 7 && turns == 1 && go(Stay) == 0 }\n";
        let mut ways = BTreeSet::new();
        let mut written = 0;
        for seed in 0..200 {
            let Some(split) = split(source, &mut Rng::of(seed, 0)) else { continue };
            let again = super::split(source, &mut Rng::of(seed, 0)).map(|again| again.text());
            assert_eq!(again, Some(split.text()), "a seed is one program");
            let held = split.check();
            assert!(matches!(held, Ok(Held::Bytes | Held::Order)), "{held:?}\n{}\n// lib.ents\n{}", split.main, split.lib);
            written += usize::from(split.main.contains(" func step(at: At) -> u32"));
            ways.insert(split.lib);
        }
        assert!(ways.len() > 5 && written > 0, "{} ways, {written} written out", ways.len());
    }

    #[test]
    fn a_generic_is_given_or_in_the_file_that_names_it() {
        let source = "func pick(comptime T: type, a: T, b: T, c: bool) -> T => if c { a } else { b }\n\
                      func Set(comptime K: type, comptime h: (K) -> u32) -> type => (k: K, n: u32)\n\
                      type Id = brand u32\nfunc hash(k: Id) -> u32 => k as u32 * 31\n\
                      func add(comptime K: type, comptime h: (K) -> u32, k: K) -> Set(K, h) => (k, h(k))\n\
                      export func small(a: u8, b: u8) -> u8 => pick(a, b, a < b)\n\
                      export func go(a: u32, b: u32) -> u32 => pick(a, b, a < b) + add(Id, hash, a as Id).n\n\
                      test \"both\" { assert small(3, 2) == 2 && go(1, 2) == 32 && add(Id, hash, 2 as Id).n == 62 }\n";
        let (mut moved, mut twice, mut given) = (0, 0, BTreeSet::new());
        for seed in 0..100 {
            let Some(split) = split(source, &mut Rng::of(seed, 0)) else { continue };
            let held = split.check();
            assert!(matches!(held, Ok(Held::Bytes | Held::Order)), "{held:?}\n{}\n// lib.ents\n{}", split.main, split.lib);
            for generic in ["func pick(", "func Set(", "func add("] {
                moved += usize::from(split.lib.contains(generic));
                twice += usize::from(split.lib.contains(generic) && split.main.contains(&format!("\n{generic}")));
                let exported = split.lib.contains(&format!("export {generic}")) || split.lib.contains(&format!("\" {generic}"));
                given.extend(exported.then_some((generic, split.main.contains("\nfunc hash("))));
            }
        }
        assert!(twice > 5 && moved > twice, "{moved} in the library, {twice} in both");
        // (each, and with a function of the file that imports it)
        assert!(given.len() == 6, "{given:?}");
    }

    #[test]
    fn what_is_said_is_compared_without_its_places() {
        let of = |source: &str| errors_of(&built(&Sources::of("a.ents", source).unwrap(), true));
        assert_eq!(of("func f() {}\n\nfunc f() -> u8 => 300"), of("func f() {}\nfunc f() -> u8 => 300"));
        assert_ne!(of("func f() -> u8 => 300"), of("func f() -> u8 => 301"));
        assert_eq!(of("func total() {}\nfunc g() { totl() }"), ["unknown identifier 'totl'"]);
    }
}
