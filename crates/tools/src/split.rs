//! A program of one file written as a program of two: a part of its
//! declarations goes to a file of its own, exported there, and the rest
//! imports them (reference 7.1, Source modules). It is the same program, so
//! what the compiler makes of it is the same: the same errors, and the same
//! module but for names and the order of what it holds. This needs no other
//! compiler to say what is right.
//!
//! A generic is not imported yet, so one goes where all that names it does,
//! or each file has one of its own, which are two of one name.
//!
//! Where the program is right, it is written in other ways too (`others`):
//! with one name for two things of the two files, with a third file, and
//! with what only tests name imported by those tests.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use encantis_core::diag::Diagnostic;
use encantis_core::load::{Given, Loader, Sources};
use encantis_core::sema::hir::Builtin;
use encantis_core::span::Span;
use encantis_core::syntax::ast::{Ast, Body, Decl, DeclKind, FuncDecl, ImportKind, PatternKind, StmtKind, StrLit};
use encantis_core::syntax::lexer::{lex, Tok};
use encantis_core::syntax::parser::is_primitive;
use encantis_core::syntax::{parse, SyntaxError};
use encantis_core::wasm::{emit::emit, wat};
use encantis_core::{compile_sources, Compiled, Options};

use crate::fuzz::rng::Rng;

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
    /// The program of several files written in other ways, each with what is
    /// other in it
    others: Vec<(&'static str, String)>,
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
    /// Whether a module can give another what it declares. (A generic it
    /// cannot yet, and a function of a primitive type's name has none that
    /// either may have.)
    fn is_given(&self) -> bool {
        match &self.inner.kind {
            DeclKind::Func(func) => func.name.as_ref().is_some_and(|name| !is_primitive(&name.text)) && !is_generic(func),
            DeclKind::Global { pattern, .. } => matches!(pattern.kind, PatternKind::Name(_)),
            DeclKind::Def { .. } | DeclKind::Type(_) | DeclKind::Enum(_) => true,
            _ => false,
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
        let text = one_name_for_two(&split, rng);
        split.others.extend(text.map(|text| ("one name for two things", text)));
    }
    if rng.chance(50) {
        // (what the library gives stays in it)
        if let Some(library) = in_two(&split.lib, rng, Some("mid")) {
            let (_, line) = AFTER[1];
            let text = format!("{}{BETWEEN}{}{line}{}", split.main, library.main, library.lib);
            split.others.push((THIRD, text));
        }
    }
    Some(split)
}

/// The program with the name that something of the rest has given to what
/// the library has for itself: neither file names the other's.
fn one_name_for_two(split: &Split, rng: &mut Rng) -> Option<String> {
    // (the names of instances put them in order)
    if split.lib.contains("(comptime ") {
        return None;
    }
    let (main, lib) = (parse(&split.main).ok()?, parse(&split.lib).ok()?);
    let (here, there) = (names_in(&split.main), names_in(&split.lib));
    let own = lib.decls.iter().filter(|decl| !matches!(decl.kind, DeclKind::Import(_) | DeclKind::Export { .. }));
    // (not one that a builtin has too: what calls it may call the builtin)
    let free = |name: &String| !here.contains(name.as_str()) && Builtin::named(name).is_none();
    let own: Vec<String> = own.filter_map(|decl| declared(decl).into_iter().next()).filter(free).collect();
    let theirs = main.decls.iter().flat_map(declared).filter(|name| !there.contains(name.as_str()) && !is_primitive(name));
    let theirs: Vec<String> = theirs.collect();
    if own.is_empty() || theirs.is_empty() {
        return None;
    }
    let (from, to) = (&own[rng.below(own.len())], &theirs[rng.below(theirs.len())]);
    if is_type(from) != is_type(to) {
        return None;
    }
    let mut named = String::new();
    let mut at = 0;
    for token in lex(&split.lib) {
        if matches!(token.kind, Tok::Ident | Tok::TypeIdent) && token.span.text(&split.lib) == from {
            named.push_str(&split.lib[at..token.span.start as usize]);
            named.push_str(to);
            at = token.span.end as usize;
        }
    }
    named.push_str(&split.lib[at..]);
    Some(format!("{}{BETWEEN}{named}", split.main))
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
    // stays, or has its name too, or cannot be given to one. A generic that
    // both files name is written in both, in some of the programs.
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
    let in_both = rng.chance(60);
    let mut todo: Vec<usize> = (0..parts.len()).filter(|&i| goes[i] == Goes::Main).collect();
    while let Some(i) = todo.pop() {
        for (j, part) in parts.iter().enumerate() {
            let names_it = parts[i].names.iter().any(|name| part.uses.contains(name.as_str()) || part.names.contains(name));
            let named_by_it = !part.is_given() && part.names.iter().any(|name| parts[i].uses.contains(name.as_str()));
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
            let given = |name: &String| !moved(name) || declares[name.as_str()].iter().all(|&i| parts[i].is_given());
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
    // and no variant, and nothing that another import writes out
    let in_an_import = |name: &str| {
        let others = wanted.iter().filter(|(of, _)| *of != name).filter_map(|(_, written)| written.as_ref());
        others.into_iter().any(|written| names_in(written).contains(name))
    };
    let is_test = |part: &Part| matches!(part.inner.kind, DeclKind::Test(_));
    let by_tests = |name: &str| {
        let mut rest = parts.iter().zip(&goes).filter(|(_, goes)| **goes != Goes::Lib);
        rest.all(|(part, _)| is_test(part) || !part.uses.contains(name))
    };
    let of_tests: BTreeSet<String> =
        wanted.keys().filter(|name| !is_type(name) && !in_an_import(name) && by_tests(name)).cloned().collect();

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
        ("what tests name imported by them", text)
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

/// The declaration of an import written out, and the names that are in it:
/// none for what has none that is written so.
fn declaration(source: &str, ast: &Ast, decl: &Decl) -> Option<(Vec<String>, String)> {
    let text = match &decl.kind {
        DeclKind::Func(func) if !is_generic(func) => without_body(source, ast, func)?,
        DeclKind::Global { ty: Some(ty), pattern, .. } => {
            format!("global {}: {}", pattern.span.text(source), ast.ty(*ty).span.text(source))
        }
        DeclKind::Def { name, .. } => format!("def {}", name.text),
        DeclKind::Type(_) => decl.span.text(source).to_string(),
        _ => return None,
    };
    let names = names_in(&text).into_iter().map(str::to_string).collect();
    Some((names, text))
}

impl Split {
    /// What is other in the ways that the program is written in besides.
    pub fn others(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.others.iter().map(|(how, _)| *how)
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
        let own = |d: &&Diagnostic| !d.message.contains("page of memory");
        let lib = made(&self.lib, false)?;
        let of_lib = said(lib.errors().chain(lib.unsupported()).filter(own));
        let sources = sources_in(&self.text(), true).map_err(|e| e.message)?;
        let there = |d: &&Diagnostic| sources.file_at(d.span.start) > 0;
        let in_both = said(double.errors().chain(double.unsupported()).filter(own).filter(there));
        if of_lib != in_both {
            return Err(format!("the library has other errors\n  alone:   {of_lib:?}\n  in both: {in_both:?}"));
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
        let (Some(plain), Some(plain_two)) = (one(false)?.module, two(false)?.module) else {
            return Err("no module without the tests".to_string());
        };
        for (how, text) in &self.others {
            let (with, without) = (made(text, true)?, made(text, false)?);
            let (Some(with), Some(without)) = (&with.module, &without.module) else {
                return Err(format!("with {how} it is refused: {:?}\n{text}", errors_of(&with)));
            };
            // (the order of the declarations is another with a third file)
            let same = emit(without) == emit(&plain_two) || *how == THIRD && forms_of(without, true) == forms_of(&plain_two, true);
            if !same || gives(with) != gave_two {
                return Err(format!("with {how} it is another program\n{text}"));
            }
        }
        let (forms, forms_two) = (forms_of(&plain, false), forms_of(&plain_two, false));
        if forms == forms_two {
            return Ok(Held::Bytes);
        }
        // (the literals of the library's code lie before the rest's data)
        let (moved, moved_two) = (forms_of(&plain, true), forms_of(&plain_two, true));
        if moved == moved_two {
            return Ok(Held::Addresses);
        }
        let alone: Vec<&String> = forms.iter().filter(|form| !forms_two.contains(form)).collect();
        let apart: Vec<&String> = forms_two.iter().filter(|form| !forms.contains(form)).collect();
        Err(format!("the modules differ\n  one file:\n{}\n  two files:\n{}", list(&alone), list(&apart)))
    }
}

fn list(forms: &[&String]) -> String {
    forms.iter().map(|form| form.as_str()).collect::<Vec<_>>().join("\n")
}

/// How far the two are the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Held {
    /// The same functions, globals, data and exports
    Bytes,
    /// The same but for where the data lies
    Addresses,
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

/// What is said, in no order: without the places in it and what a name is
/// there, an import or what it imports, without the file of a function that
/// a generic is given, and without a name that is proposed, as a file sees
/// fewer.
fn said<'d>(diagnostics: impl Iterator<Item = &'d Diagnostic>) -> Vec<String> {
    let plain = |message: &str| {
        let message = message.split(" — did you mean '").next().unwrap_or(message).replace("lib.ents:", "").replace(" (lib.ents)", "");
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
    let mut said: Vec<String> = diagnostics.map(|d| plain(&d.message)).collect();
    said.sort();
    said
}

/// The forms of a module's text, in no order and each once, by the names
/// that one file has: an instance that a generic of each file makes is one.
/// `moved`: with no number that may be an address, and no data.
fn forms_of(module: &encantis_core::wasm::Module, moved: bool) -> Vec<String> {
    let mut text = wat::print(module).replace("~main.ents:", "~:");
    for file in ["lib", "mid"] {
        text = text.replace(&format!("{file}$"), "").replace(&format!("@{file}"), "").replace(&format!("~{file}.ents:"), "~:");
    }
    let mut forms: Vec<String> = Vec::new();
    for line in text.lines().skip(1).filter(|line| *line != ")") {
        match forms.last_mut() {
            Some(form) if !line.starts_with("  (") => {
                form.push('\n');
                form.push_str(line);
            }
            _ => forms.push(line.to_string()),
        }
    }
    if moved {
        forms.retain(|form| !form.starts_with("  (data "));
        for form in &mut forms {
            // (an address in an enum's value may be in an i64)
            for start in ["(i32.const ", "(i64.const "] {
                let mut pieces = form.split(start);
                let mut out = pieces.next().unwrap_or("").to_string();
                for piece in pieces {
                    let (number, rest) = piece.split_once(')').unwrap_or((piece, ""));
                    let number = if number.parse::<u32>().is_ok_and(|n| n >= 8) { "_" } else { number };
                    out.push_str(&format!("{start}{number}){rest}"));
                }
                *form = out;
            }
        }
    }
    let mut forms: Vec<String> = forms.iter().map(|form| without_offsets(form)).collect();
    forms.sort();
    forms.dedup();
    forms
}

/// A form with the numbers in the compiler's own names (`$__for_ptr_169`,
/// some of them places in the source) counted in the order they come in.
fn without_offsets(form: &str) -> String {
    let mut numbers: HashMap<&str, usize> = HashMap::new();
    let mut pieces = form.split("$__");
    let mut out = pieces.next().unwrap_or("").to_string();
    for piece in pieces {
        let (name, rest) = piece.split_at(piece.find([' ', ')', '\n']).unwrap_or(piece.len()));
        out.push_str("$_");
        for part in name.split('_') {
            out.push('_');
            if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
                let next = numbers.len();
                out.push_str(&numbers.entry(part).or_insert(next).to_string());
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
            assert_eq!(split.check(), Ok(Held::Bytes), "{}\n// lib.ents\n{}", split.main, split.lib);
            written += usize::from(split.main.contains(" func step(at: At) -> u32"));
            ways.insert(split.lib);
        }
        assert!(ways.len() > 5 && written > 0, "{} ways, {written} written out", ways.len());
    }

    #[test]
    fn a_generic_is_in_the_file_that_names_it() {
        let source = "func pick(comptime T: type, a: T, b: T, c: bool) -> T => if c { a } else { b }\n\
                      func Set(comptime K: type, comptime h: (K) -> u32) -> type => (k: K, n: u32)\n\
                      type Id = brand u32\nfunc hash(k: Id) -> u32 => k as u32 * 31\n\
                      func add(comptime K: type, comptime h: (K) -> u32, k: K) -> Set(K, h) => (k, h(k))\n\
                      export func small(a: u8, b: u8) -> u8 => pick(a, b, a < b)\n\
                      export func go(a: u32, b: u32) -> u32 => pick(a, b, a < b) + add(Id, hash, a as Id).n\n\
                      test \"both\" { assert small(3, 2) == 2 && go(1, 2) == 32 && add(Id, hash, 2 as Id).n == 62 }\n";
        let (mut moved, mut twice) = (0, 0);
        for seed in 0..60 {
            let Some(split) = split(source, &mut Rng::of(seed, 0)) else { continue };
            assert_eq!(split.check(), Ok(Held::Bytes), "{}\n// lib.ents\n{}", split.main, split.lib);
            for generic in ["func pick(", "func Set(", "func add("] {
                moved += usize::from(split.lib.contains(generic));
                twice += usize::from(split.lib.contains(generic) && split.main.contains(generic));
            }
        }
        assert!(twice > 5 && moved > twice, "{moved} in the library, {twice} in both");
    }

    #[test]
    fn what_is_said_is_compared_without_its_places() {
        let of = |source: &str| errors_of(&built(&Sources::of("a.ents", source).unwrap(), true));
        assert_eq!(of("func f() {}\n\nfunc f() -> u8 => 300"), of("func f() {}\nfunc f() -> u8 => 300"));
        assert_ne!(of("func f() -> u8 => 300"), of("func f() -> u8 => 301"));
        assert_eq!(of("func total() {}\nfunc g() { totl() }"), ["unknown identifier 'totl'"]);
    }
}
