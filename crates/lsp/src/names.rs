//! What a name of a document stands for: where that is declared, where it is
//! used and written, and what giving it another name changes. The compiler
//! says it (`encantis_core::sema::names`).

use std::collections::{BTreeSet, HashMap};

use encantis_core::diag::{Diagnostic, Severity};
use encantis_core::order::sort_by_key;
use encantis_core::sema::hir::{Builtin, Imported, Program};
use encantis_core::sema::names::{Kind, Named, Thing};
use encantis_core::span::Span;
use encantis_core::syntax::ast::{
    Decl, DeclKind, ExprKind, Field, ImportItem, ImportKind, Name, Pattern, PatternElem, PatternKind, Stmt, StmtKind,
};
use encantis_core::syntax::lexer::{is_ident_char, lex, Tok, Token, P};
use encantis_core::syntax::parser::is_primitive;
use encantis_core::syntax::walk::Part;
use serde_json::{json, Value};

use crate::branches;
use crate::document::Document;

/// How a client shows a place (`DocumentHighlightKind`).
const TEXT: u32 = 1;
const READ: u32 = 2;
const WRITE: u32 = 3;

/// What a name stands for that the document declares.
struct Known {
    /// The name that was asked about, and where it stands
    text: String,
    name: Span,
    /// Where it is declared
    declared: u32,
    /// Everywhere it stands, in order. One written `x:` for a field and the
    /// variable of its name is there for each of the two that this is.
    all: Vec<Named>,
}

impl Known {
    fn at(document: &Document, params: &Value) -> Option<Known> {
        let at = document.place(params)?;
        let names = &document.names().all;
        let name = names.iter().find(|name| name.at.start <= at && at <= name.at.end)?;
        let Thing::Declared(declared) = name.thing else { return None };
        let all = names.iter().filter(|other| other.thing == name.thing).copied().collect();
        Some(Known { text: document.named(name.at), name: name.at, declared, all })
    }

    /// Where it stands: one in the quotes of an import may be written with
    /// an escape, and be longer than the others.
    fn places(&self) -> Vec<Span> {
        let mut places: Vec<Span> = self.all.iter().map(|name| name.at).collect();
        places.dedup();
        places
    }

    /// Whether it is written as a member or a label, and whether it is
    /// written alone. A result is both: a variable of its function, and a
    /// field to who calls that.
    fn written_as(&self, document: &Document) -> (bool, bool) {
        let mut field = false;
        document.reading().ast.every(&mut |part| {
            if let Part::Field(Field { name: Some(name), .. }) = part {
                field |= name.span.start == self.declared;
            }
        });
        let alone = document.names().kind(self.declared) != Some(Kind::Field);
        (field || !alone, alone)
    }

    /// Whether the name is also written where it is not known what it is: in
    /// what does not read, or as a member or a label of a value that is
    /// refused. Then not all that it stands for can be told.
    fn is_unsure(&self, document: &Document) -> bool {
        let (source, text) = (document.source(), self.text.as_str());
        let (field, alone) = self.written_as(document);
        let tokens = document.tokens();
        // (`test` and `assert` are names but where they start something)
        let mut starts = BTreeSet::new();
        document.reading().ast.every(&mut |part| {
            if let Part::Decl(Decl { kind: DeclKind::Test(_), span }) | Part::Stmt(Stmt { kind: StmtKind::Assert(_), span }) = part {
                starts.insert(span.start);
            }
        });
        let is = |i: Option<usize>, p: P| i.and_then(|i| tokens.get(i)).is_some_and(|token| token.kind == Tok::P(p));
        let unsure = |(i, token): (usize, &Token)| {
            let (member, label) = (is(i.checked_sub(1), P::Dot), is(Some(i + 1), P::Colon));
            // `x.f(a)` may be the call `f(x, a)`, and `x:` alone is a field
            // and the variable of its name
            let called = member && is(Some(i + 1), P::LParen);
            let both = label && (is(Some(i + 2), P::Comma) || is(Some(i + 2), P::RParen));
            if !(if member || label { field } else { alone }) && !called && !both {
                return false;
            }
            let mut here = document.names().all.iter().filter(|name| name.at.start == token.span.start).peekable();
            here.peek().is_none() && !is_primitive(text) || (field || member) && here.any(|name| name.thing == Thing::Unknown)
        };
        let written = |(_, token): &(usize, &Token)| token.span.text(source) == text && !starts.contains(&token.span.start);
        // (in what does not read, what stands in a string or a comment may be
        // outside of it once its end is written)
        let bytes = source.as_bytes();
        let word = |at: usize| !is_ident_char(bytes[at - 1]) && !bytes.get(at + text.len()).copied().is_some_and(is_ident_char);
        let hidden = |at: usize| word(at) && tokens.binary_search_by_key(&at, |token| token.span.start as usize).is_err();
        let hides = |span: &Span| span.text(source).match_indices(text).any(|(at, _)| at > 0 && hidden(span.start as usize + at));
        tokens.iter().enumerate().filter(written).any(unsure) || document.broken().iter().any(hides)
    }
}

pub fn definition(document: &Document, params: &Value) -> Value {
    let Some(known) = Known::at(document, params) else { return Value::Null };
    let declared = document.names().declaration(known.declared).map_or(known.name, |declared| declared.at);
    json!({ "uri": document.uri, "range": document.text.range(declared) })
}

pub fn references(document: &Document, params: &Value) -> Value {
    let Some(known) = Known::at(document, params).filter(|known| !known.is_unsure(document)) else { return Value::Null };
    let declared = params.pointer("/context/includeDeclaration") == Some(&json!(true));
    let places = known.places().into_iter().filter(|at| declared || at.start != known.declared);
    places.map(|at| json!({ "uri": document.uri, "range": document.text.range(at) })).collect()
}

/// The places of a name in the text, and which of them write it; or a loop
/// and what goes to it.
pub fn highlights(document: &Document, params: &Value) -> Value {
    let shown = |at: Span, kind: u32| json!({ "range": document.text.range(at), "kind": kind });
    if let Some(group) = document.place(params).and_then(|at| branches::group(document, at)) {
        return group.into_iter().map(|at| shown(at, TEXT)).collect();
    }
    let Some(known) = Known::at(document, params).filter(|known| !known.is_unsure(document)) else { return Value::Null };
    let written = written(document);
    // (`(x:, y:) = p` writes the variable, and reads the field)
    let read = |at: Span| known.all.iter().any(|name| name.at == at && name.label);
    let kind = |at: Span| if at.start == known.declared || written.contains(&at.start) && !read(at) { WRITE } else { READ };
    known.places().into_iter().map(|at| shown(at, kind(at))).collect()
}

/// The names that an assignment writes, by their places.
fn written(document: &Document) -> BTreeSet<u32> {
    let ast = &document.reading().ast;
    let mut out = BTreeSet::new();
    ast.every(&mut |part| {
        let Part::Stmt(stmt) = part else { return };
        match &stmt.kind {
            StmtKind::Assign { target, .. } => {
                if let ExprKind::Ident(name) | ExprKind::Field { name, .. } = &ast.expr(*target).kind {
                    out.insert(name.span.start);
                }
            }
            StmtKind::PatternAssign { pattern, .. } => ast.all_of(Part::Pattern(pattern), &mut |part| match part {
                Part::Pattern(Pattern { kind: PatternKind::Name(name), .. }) => {
                    out.insert(name.span.start);
                }
                Part::Pattern(Pattern { kind: PatternKind::Tuple(elems), .. }) => out.extend(elems.iter().filter_map(|elem| match elem {
                    PatternElem::Named { binding, .. } => Some(binding.as_ref()?.span.start),
                    PatternElem::Positional(_) => None,
                })),
                _ => {}
            }),
            _ => {}
        }
    });
    out
}

// -------------------------------------------------------------------- rename

/// The names that imports write alone. What each is, its file says.
fn imported_alone(document: &Document) -> impl Iterator<Item = &Name> {
    let mut names = Vec::new();
    document.reading().ast.every(&mut |part| {
        if let Part::Import(ImportItem { kind: ImportKind::Name(name), .. }) = part {
            names.push(name);
        }
    });
    names.into_iter()
}

/// The name that can be renamed at a place, or why it cannot be.
fn renamed(document: &Document, params: &Value) -> Result<Option<Known>, String> {
    let Some(known) = Known::at(document, params) else { return Ok(None) };
    let name = &known.text;
    if known.is_unsure(document) {
        return Err(format!("'{name}' is also written where the text does not parse yet, or is refused"));
    }
    if imported_alone(document).any(|name| name.span.start == known.declared) {
        // (a capital may be an enum's, which has no other name anywhere)
        let own = match name.starts_with(|c: char| c.is_ascii_uppercase()) {
            true => String::new(),
            false => format!(", or write its declaration after \"{name}\" to give it a name of its own here"),
        };
        let why = "is imported by its name alone, which is the name it is exported by: rename it in the file that exports it";
        return Err(format!("'{name}' {why}{own}"));
    }
    Ok(Some(known))
}

pub fn prepare_rename(document: &Document, params: &Value) -> Result<Value, String> {
    let known = renamed(document, params)?;
    let shown = |known: Known| json!({ "range": document.text.range(known.name), "placeholder": known.text });
    Ok(known.map_or(Value::Null, shown))
}

/// The edits that give what is named at a place another name, where the
/// program means the same with it.
pub fn rename(document: &Document, params: &Value) -> Result<Value, String> {
    let Some(known) = renamed(document, params)? else { return Ok(Value::Null) };
    let (source, name) = (document.source(), known.text.as_str());
    let new = params.get("newName").and_then(Value::as_str).unwrap_or_default();
    refused_name(name, new)?;
    if new == name {
        return Ok(json!([]));
    }
    if known.written_as(document).1 && imported_alone(document).any(|other| other.text == new) {
        // (a def, which no variable may have the name of, or anything else)
        return Err(format!("'{new}' is imported here by its name alone: choose another name"));
    }
    let edits = edits(document, &known, new);
    let mut text = source.to_string();
    for (at, written) in edits.iter().rev() {
        text.replace_range(at.start as usize..at.end as usize, written);
    }
    let after = document.with(text);
    means_the_same(document, &after, &edits, name, new)?;
    same_for_the_host(&document.compiled().program, &after.compiled().program, new)?;
    Ok(edits.iter().map(|(at, written)| json!({ "range": document.text.range(*at), "newText": written })).collect())
}

/// The name at a place, where another file may have it too: that of a field,
/// a type or a variant. Anything else that is exported goes on being exported
/// by the name it has.
pub fn goes_out(document: &Document, params: &Value) -> Option<String> {
    let known = Known::at(document, params)?;
    let (field, _) = known.written_as(document);
    (field || matches!(document.names().kind(known.declared), Some(Kind::Type | Kind::Variant))).then_some(known.text)
}

/// Whether the host knows every global by the name that it did.
pub fn same_for_the_host(before: &Program, after: &Program, new: &str) -> Result<(), String> {
    match host_names(before).iter().zip(&host_names(after)).find(|(before, after)| before != after) {
        Some((before, after)) => Err(format!("renamed to '{new}', the global that the host knows as '{before}' would be '{after}'")),
        None => Ok(()),
    }
}

/// The names by which the host knows the globals: one of several values has a
/// name for each, made from the names of its fields.
fn host_names(program: &Program) -> Vec<String> {
    let exported = program.globals.iter().filter_map(|global| Some((global, global.export.as_ref()?)));
    let imported = program.imports.iter().filter_map(|import| match import.what {
        Imported::Global(id) => Some((&program.globals[id.0 as usize], &import.name)),
        Imported::Func(_) => None,
    });
    exported.chain(imported).flat_map(|(global, name)| program.types.global_names(global.ty, name)).collect()
}

/// Why a name cannot take the place of another.
fn refused_name(old: &str, new: &str) -> Result<(), String> {
    let kind = lex(new).first().filter(|token| token.span.text(new) == new).map(|token| token.kind);
    let is_type = old.starts_with(|c: char| c.is_ascii_uppercase());
    Err(match kind {
        Some(Tok::TypeIdent) if is_type => return Ok(()),
        _ if is_type => format!("'{new}' is not a type's name: it starts with an upper case letter, followed by letters, digits and _"),
        Some(Tok::Kw(_)) => format!("'{new}' is a keyword: choose another name"),
        Some(Tok::Ident) if is_primitive(new) => format!("'{new}' is a type"),
        Some(Tok::Ident) if Builtin::named(new).is_some() => format!("'{new}' is a builtin"),
        Some(Tok::Ident) => return Ok(()),
        _ => format!("'{new}' is not a name: it starts with a lower case letter, followed by letters, digits and _"),
    })
}

/// What a rename writes, and in the place of what, in order.
fn edits(document: &Document, known: &Known, new: &str) -> Vec<(Span, String)> {
    let (source, name) = (document.source(), known.text.as_str());
    let names = &document.names().all;
    let mut edits: Vec<(Span, String)> = Vec::new();
    // (an import with no name of its own gets one, after its `func`: the
    // one in the quotes is the host's)
    let mut quoted = None;
    document.reading().ast.every(&mut |part| {
        if let Part::Import(item @ ImportItem { kind: ImportKind::Func { name: None, .. }, .. }) = part {
            quoted = quoted.or((item.quoted().span.start == known.declared).then_some(item.at + 4));
        }
    });
    edits.extend(quoted.map(|at| (Span::new(at, at), format!(" {new}"))));
    for at in known.places().into_iter().filter(|at| quoted.is_none() || at.start != known.declared) {
        let here: Vec<&Named> = names.iter().filter(|other| other.at.start == at.start).collect();
        let ours: Vec<&Named> = known.all.iter().filter(|other| other.at.start == at.start).collect();
        if here.len() == ours.len() {
            edits.push((at, new.to_string()));
            continue;
        }
        // `x:` is a field and a variable, and one of them keeps its name
        let colon = document.after(at.end).map_or(at.end, |colon| colon.span.end);
        edits.push(if ours[0].label {
            (Span::new(at.start, colon), format!("{new}{} {name}", Span::new(at.end, colon).text(source)))
        } else {
            (Span::new(colon, colon), format!(" {new}"))
        });
    }
    // What is exported by the name it has goes on being exported by it
    for decl in &document.reading().ast.decls {
        let DeclKind::Export { name: None, item } = &decl.kind else { continue };
        let own = match &item.kind {
            DeclKind::Func(func) => func.name.as_ref(),
            DeclKind::TypeFunc(func) => Some(&func.name),
            DeclKind::Def { name, .. } => Some(name),
            DeclKind::Global { pattern: Pattern { kind: PatternKind::Name(name), .. }, .. } => Some(name),
            _ => None,
        };
        if own.is_some_and(|own| own.span.start == known.declared) {
            edits.push((Span::new(item.span.start, item.span.start), format!("\"{name}\" ")));
        }
    }
    sort_by_key(&mut edits, |(at, _)| (at.start, at.end));
    edits
}

/// Whether the text after a rename means what it meant: nothing more is
/// refused, and every name in it stands for what it did.
fn means_the_same(before: &Document, after: &Document, edits: &[(Span, String)], name: &str, new: &str) -> Result<(), String> {
    // Where a place of the text is, once what is before it is written
    let moved = |at: u32| {
        let before = edits.iter().filter(|(edit, _)| edit.start < at);
        before.fold(at as i64, |at, (edit, written)| at + written.len() as i64 - i64::from(edit.end - edit.start))
    };
    let refused = |document: &Document| -> Vec<Diagnostic> {
        let all = &document.compiled().diagnostics;
        all.iter().filter(|said| said.severity != Severity::Warning).cloned().collect()
    };
    // (the same may be said of it by its old name and by its new one, and a
    // place that it tells, `the let at 2:14`, may have moved along its line)
    let without = |said: &str| -> Vec<String> {
        let words = said.split(|c: char| c != ':' && !(c.is_ascii() && is_ident_char(c as u8)));
        let words = words.filter_map(|word| word.split(':').next());
        words.filter(|word| ![name, new].contains(word)).map(String::from).collect()
    };
    let known: Vec<(i64, Vec<String>)> = refused(before).iter().map(|said| (moved(said.span.start), without(&said.message))).collect();
    let refused = refused(after);
    let added = refused.iter().find(|said| !known.contains(&(said.span.start.into(), without(&said.message))));
    if let Some(said) = added.or(refused.first().filter(|_| refused.len() > known.len())) {
        return Err(format!("renamed to '{new}', the program would not check: {}", said.message));
    }
    if meaning(before) != meaning(after) {
        return Err(format!("'{new}' is a name here already: renamed to it, some of its uses would mean another thing"));
    }
    Ok(())
}

/// What each name of a text stands for, in order: what is declared is told
/// by which of the names declares it, and not by a place, which an edit
/// before it moves.
fn meaning(document: &Document) -> Vec<Thing> {
    let mut names = document.names().all.clone();
    // (`x: new` has its two names in another order than `x:`)
    sort_by_key(&mut names, |name| name.label);
    let declares = |(i, name): (usize, &Named)| (name.thing == Thing::Declared(name.at.start)).then_some((name.thing, i as u32));
    let declared: HashMap<Thing, u32> = names.iter().enumerate().filter_map(declares).collect();
    names.iter().map(|name| declared.get(&name.thing).map_or(name.thing, |&i| Thing::Declared(i))).collect()
}
