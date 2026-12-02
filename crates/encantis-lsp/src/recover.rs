// =============================================================================
// Text that does not parse, made to parse by leaving out what is broken
//
// While one line is being written the rest of the text still means what it
// did. The declarations around the place the parser stopped are left out,
// blanked to spaces with their line breaks kept, so that every offset, line
// and column of the rest is where it is in the text, until the rest parses.
// An analysis of that text is an analysis of the text as it is now, but for
// what was left out.
// =============================================================================

use std::rc::Rc;

use encantis_compiler::ast::{Declaration, ExportItem, ImportItemKind, Module, Pattern, Span};
use encantis_compiler::checker::is_generic_decl;
use encantis_compiler::parser::ParseResult;
use indexmap::IndexSet;

use crate::scan::{pieces, PieceKind};
use crate::text::{index_of, is_name_start, is_space, is_word, string, trim, units, Text};

pub struct Recovered {
    // The text with what was left out blanked, and the module it parses to
    pub text: Text,
    pub module: Rc<Module>,
    // What was left out, in order
    pub left_out: Vec<Span>,
}

// A declaration starts a line, with its keyword in the first column, as
// the declarations of a module are written. (The keywords that can start
// one: Module in encantis-grammar.ohm.)
const DECLARATION: &[&str] = &["export", "import", "inline", "func", "type", "enum", "data", "def", "global", "memory", "test"];

fn starts_declaration(text: &[u16], at: usize) -> bool {
    DECLARATION.iter().any(|keyword| {
        let k = units(keyword);
        text.len() >= at + k.len() && text[at..at + k.len()] == k[..] && !text.get(at + k.len()).is_some_and(|c| is_word(*c))
    })
}

// How many times the text is parsed again at most: each one reads all of it.
const MAX_PARSES: usize = 8;

// The text with each span blanked: a line break stays one.
fn blank(text: &[u16], span: Span) -> Vec<u16> {
    let mut out = text.to_vec();
    let end = (span.end as usize).min(out.len());
    for c in &mut out[(span.start as usize).min(end)..end] {
        if *c != 13 && *c != 10 {
            *c = b' ' as u16;
        }
    }
    out
}

pub fn recover_parse(text: &Text, parse: &dyn Fn(&str) -> ParseResult, first: Option<ParseResult>) -> Option<Recovered> {
    let u = &text.u[..];
    // Where each line starts, and the lines that start a declaration
    let mut lines = vec![0usize];
    let mut i = index_of(u, &[10], 0);
    while let Some(at) = i {
        lines.push(at + 1);
        i = index_of(u, &[10], at + 1);
    }
    let starts: Vec<usize> = lines.iter().copied().filter(|at| starts_declaration(u, *at)).collect();
    let line_of = |offset: usize| {
        let mut line = 0;
        while line + 1 < lines.len() && lines[line + 1] <= offset {
            line += 1;
        }
        lines[line]
    };
    let before = |offset: usize| starts.iter().copied().filter(|at| *at < offset).next_back();
    let after = |offset: usize| starts.iter().copied().find(|at| *at > offset).unwrap_or(u.len());
    let span = |start: usize, end: usize| Span::new(start as u64, end as u64);

    let mut current = text.clone();
    let mut parses = if first.is_some() { 0 } else { 1 };
    let mut result = match first {
        Some(first) => first,
        None => parse(&text.str),
    };
    let mut left_out: Vec<Span> = Vec::new();
    while result.module.is_none() {
        let stopped = result.errors.first()?.span.start as usize;
        let line = line_of(stopped);
        let declared = starts.contains(&line);
        // Where it stopped, what could be broken, in the order tried: the
        // declaration a runaway literal or comment starts in; the declaration
        // before, where it stopped at the start of the next one (it did not
        // end); the line it stopped on, to the next declaration (a line between
        // declarations, see ownLine); the declaration it stopped in; and that with the one
        // before it.
        let own = if declared { Some(line) } else { before(stopped) };
        let mut candidates: Vec<Span> = Vec::new();
        // A quote opened and not closed (one being written) runs on to the
        // next quote of its kind or to the end of the text, a literal or a
        // comment the text ends in over everything after it: what is broken is
        // the declaration where the last of them before the parser stopped
        // starts, one the text ends in or a literal in quotes over lines.
        let mut runaway: Option<usize> = None;
        pieces(&current.u, stopped, |piece| {
            if piece.open || (piece.kind == PieceKind::Quoted && current.u[piece.start..piece.end].contains(&10)) {
                runaway = Some(piece.start);
            }
        });
        if let Some(runaway) = runaway {
            candidates.push(span(before(runaway + 1).unwrap_or_else(|| line_of(runaway)), after(runaway)));
        }
        if declared && stopped == line {
            if let Some(earlier) = before(line) {
                candidates.push(span(earlier, line));
            }
        }
        // A line on its own only where the parser stopped at its first word:
        // where it read on into the line, the line goes on with the declaration
        // before it (`def k = 1` and a line `  + 2 3`), which without it would
        // be another (k = 1), and is left out with it.
        let own_line = trim(current.units(line, stopped)).is_empty() || before(line).is_none();
        if !declared && own_line {
            candidates.push(span(line, after(stopped)));
        }
        // A function whose body does not end takes the declarations after it
        // into its body, as nested functions (reference 3.4), so the parser can
        // stop well past it: each declaration before the place, latest first,
        // on its own, before what is left out with the declarations after it.
        let alone: Vec<Span> = starts.iter().copied().filter(|at| *at < own.unwrap_or(stopped)).rev().map(|at| span(at, after(at))).collect();
        if let Some(own) = own {
            candidates.push(span(own, after(stopped)));
            candidates.extend(alone);
            if let Some(earlier) = before(own) {
                candidates.push(span(earlier, after(stopped)));
            }
        } else {
            candidates.extend(alone);
        }
        let mut next: Option<(Text, ParseResult, Span)> = None;
        for candidate in candidates {
            if parses >= MAX_PARSES {
                return None;
            }
            let blanked = Text::from_units(blank(&current.u, candidate));
            let tried = parse(&blanked.str);
            parses += 1;
            // Taken where the rest parses, or where the parser now gets past it
            // and stops at something else that is broken. Where it stops where it
            // did, what was left out was not what stopped it: a string over lines
            // before that place, written whole, is no runaway.
            let at = tried.errors.first().map(|e| e.span.start);
            if tried.module.is_some() || at.is_some_and(|at| at > candidate.end && at as usize != stopped) {
                next = Some((blanked, tried, candidate));
                break;
            }
        }
        let (text, tried, taken) = next?;
        current = text;
        result = tried;
        left_out.push(taken);
    }
    // What parses is the rest as it is written: no declaration runs into what
    // was left out (a line in a template's text can look like a declaration).
    let module = result.module?;
    if module.decls.iter().any(|decl| left_out.iter().any(|out| decl.span().start < out.end && out.start < decl.span().end)) {
        return None;
    }
    // One span for what was left out at one place
    let mut merged: Vec<Span> = Vec::new();
    left_out.sort_by_key(|out| out.start);
    for out in left_out {
        match merged.last_mut() {
            Some(last) if out.start <= last.end => last.end = last.end.max(out.end),
            _ => merged.push(out),
        }
    }
    Some(Recovered { text: current, module: Rc::new(module), left_out: merged })
}

// The runs of [A-Za-z0-9_-] in a part of a text
fn words_in(text: &[u16], span: Span, mut each: impl FnMut(&[u16])) {
    let end = (span.end as usize).min(text.len());
    let mut i = (span.start as usize).min(end);
    while i < end {
        if !is_word(text[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < end && is_word(text[i]) {
            i += 1;
        }
        each(&text[start..i]);
    }
}

// The names written in parts of a text, and the parts of a name with a
// hyphen in it
pub fn names_in(text: &Text, spans: &[Span]) -> IndexSet<String> {
    let mut names = IndexSet::new();
    for span in spans {
        words_in(&text.u, *span, |name| {
            names.insert(string(name));
            for part in name.split(|c| *c == b'-' as u16) {
                if !part.is_empty() {
                    names.insert(string(part));
                }
            }
        });
    }
    names
}

// The names declared in parts of a text that does not parse, as near as
// can be told: the name after each keyword that declares one. (A local's
// is seen in its function only, and its function was left out.)
fn declared_in(text: &Text, spans: &[Span]) -> IndexSet<String> {
    // /(?<![A-Za-z0-9_-])(?:func|type|enum|global|def|data)\s+([A-Za-z_][A-Za-z0-9_-]*)/g
    const KEYWORDS: &[&str] = &["func", "type", "enum", "global", "def", "data"];
    let mut names = IndexSet::new();
    for span in spans {
        let part = text.units(span.start as usize, span.end as usize);
        let mut i = 0;
        while i < part.len() {
            let found = (i == 0 || !is_word(part[i - 1])).then(|| {
                KEYWORDS.iter().find_map(|keyword| {
                    let k = units(keyword);
                    if part.len() < i + k.len() || part[i..i + k.len()] != k[..] {
                        return None;
                    }
                    let mut at = i + k.len();
                    let spaces = at;
                    while at < part.len() && is_space(part[at]) {
                        at += 1;
                    }
                    if at == spaces || at >= part.len() || !is_name_start(part[at]) {
                        return None;
                    }
                    let start = at;
                    while at < part.len() && is_word(part[at]) {
                        at += 1;
                    }
                    Some((start, at))
                })
            });
            match found.flatten() {
                Some((start, end)) => {
                    names.insert(string(&part[start..end]));
                    i = end;
                }
                None => i += 1,
            }
        }
    }
    names
}

struct Declared {
    span: Span,
    // What other declarations see of it: all of it but a function's body
    seen: Span,
    names: IndexSet<String>,
    generic: bool,
    words: IndexSet<String>,
    seen_words: IndexSet<String>,
}

// The declarations of the rest whose analysis can differ from the one the
// text will have once what was left out is written again (null for all of
// them): where it says something of what was left out, it does not know.
// - One with an error: a name declared in what was left out is unknown
//   there, and is shown as whatever the checker took it for.
// - One that names something declared in what was left out that the rest
//   also declares (a function of a name others have too) or the builtins
//   have (a function there takes the builtin's place): there it can be
//   that one, and nothing says it is not.
// - One that names a declaration whose type can differ: one of these where
//   it is written (a function's signature, a type, a global) and not only in
//   a function's body.
// - A generic that one of them names, or what was left out does: it is
//   shown as its instances make it, and they are made by its calls.
// `errors` are where the checker found errors, and where the calls are
// that asked for an instance in which it found one.
pub fn untrusted(module: &Module, text: &Text, left_out: &[Span], errors: &[usize], builtins: &[&str]) -> Option<Vec<Span>> {
    let declared: Vec<Declared> = module
        .decls
        .iter()
        .map(|decl| {
            let span = decl.span();
            let of = |seen: Span, names: Vec<String>, generic: bool| Declared {
                span,
                seen,
                names: names.into_iter().collect(),
                generic,
                words: names_in(text, &[span]),
                seen_words: names_in(text, &[seen]),
            };
            // The item of an export, as the declaration it is
            enum Item<'a> {
                Decl(&'a Declaration),
                Export(&'a ExportItem),
            }
            let item = match decl {
                Declaration::Export(e) => Item::Export(&e.item),
                other => Item::Decl(other),
            };
            let func = |f: &encantis_compiler::ast::P<encantis_compiler::ast::FuncDecl>| {
                of(Span::new(span.start, f.signature.span.end), f.ident.iter().map(|i| i.to_string()).collect(), is_generic_decl(f))
            };
            let global = |pattern: &Pattern| of(span, names_in(text, &[pattern.span()]).into_iter().collect(), false);
            match item {
                Item::Decl(Declaration::Func(f)) | Item::Export(ExportItem::Func(f)) => func(f),
                Item::Decl(Declaration::TypeFunc(t)) | Item::Export(ExportItem::TypeFunc(t)) => of(span, vec![t.ident.to_string()], true),
                Item::Decl(Declaration::Type(t)) => of(span, vec![t.ident.name.to_string()], false),
                Item::Decl(Declaration::Def(d)) => of(span, vec![d.ident.to_string()], false),
                Item::Decl(Declaration::Data(d)) => of(span, vec![d.ident.to_string()], false),
                Item::Decl(Declaration::Global(g)) | Item::Export(ExportItem::Global(g)) => global(&g.pattern),
                Item::Decl(Declaration::Enum(e)) => of(span, std::iter::once(e.ident.to_string()).chain(e.variants.iter().map(|v| v.name.to_string())).collect(), false),
                Item::Decl(Declaration::Import(import)) => of(
                    span,
                    import
                        .items
                        .iter()
                        .filter_map(|item| match &item.item {
                            ImportItemKind::Func(f) => f.ident.as_ref().map(|i| i.to_string()),
                            ImportItemKind::TypeFunc(t) => Some(t.ident.to_string()),
                            ImportItemKind::Global(g) => Some(g.ident.to_string()),
                        })
                        .collect(),
                    false,
                ),
                // A test's names are its own; a memory has none.
                _ => of(span, Vec::new(), false),
            }
        })
        .collect();
    let within = |at: usize, span: Span| at as u64 >= span.start && (at as u64) < span.end;
    let meets = |words: &IndexSet<String>, names: &IndexSet<String>| names.iter().any(|name| words.contains(name));

    let out = names_in(text, left_out);
    let every_name: IndexSet<&String> = declared.iter().flat_map(|d| d.names.iter()).collect();
    let shared: IndexSet<String> = declared_in(text, left_out).into_iter().filter(|name| builtins.contains(&name.as_str()) || every_name.contains(name)).collect();
    // By index of `declared`, in the order added
    let mut distrusted: IndexSet<usize> = IndexSet::new();
    // Those whose type can differ
    let mut retyped: IndexSet<usize> = IndexSet::new();
    for at in errors {
        let d = declared.iter().position(|d| within(*at, d.span))?;
        distrusted.insert(d);
        if within(*at, declared[d].seen) {
            retyped.insert(d);
        }
    }
    let mut grown = true;
    while grown {
        grown = false;
        let differing: IndexSet<String> = shared.iter().cloned().chain(retyped.iter().flat_map(|d| declared[*d].names.iter().cloned())).collect();
        for (i, d) in declared.iter().enumerate() {
            if !retyped.contains(&i) && meets(&d.seen_words, &differing) {
                retyped.insert(i);
                distrusted.insert(i);
                grown = true;
            }
            if distrusted.contains(&i) {
                continue;
            }
            let called = d.generic && (meets(&out, &d.names) || distrusted.iter().any(|other| meets(&declared[*other].words, &d.names)));
            if meets(&d.words, &differing) || called {
                distrusted.insert(i);
                grown = true;
            }
        }
    }
    Some(distrusted.into_iter().map(|d| declared[d].span).collect())
}
