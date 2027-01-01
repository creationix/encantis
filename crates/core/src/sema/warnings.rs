//! What the checker warns of (reference, Tools): a program that is built all
//! the same, and is not what its author meant.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::check::{Checker, Copied, Symbol};
use super::count::Count;
use super::hir::Builtin;
use super::imports::{known_as, warned_at};
use super::names::{Names, Thing};
use crate::diag::{Diagnostic, Severity};
use crate::span::Span;
use crate::syntax::ast::{self, DeclKind, PatternKind};
use crate::syntax::lexer::{lex, Tok, P};

/// What is looked at while the module is checked, to be told once every use
/// of each name is known.
#[derive(Default)]
pub(super) struct Watched {
    /// The nested functions that are not refused, by where each has its name
    pub nested: BTreeMap<u32, String>,
    /// The variables that hold a copy of a place in memory that can be
    /// written, by where each is declared: what is said of one that is
    /// written and never read
    copies: BTreeMap<u32, String>,
    /// Where a part of a variable is written, `r[0] = 9`, by the place of
    /// its name
    parts: HashSet<u32>,
    /// The expressions with a type written on them, `(a * a):u8`, and the
    /// casts
    pub typed: HashSet<Span>,
    /// The differences of unsigned values that are known not to go below 0
    /// where they are computed
    pub ordered: HashSet<Span>,
    /// What each operand with a range is below, before it takes the plain
    /// type that the operator computes in
    pub ranges: HashMap<Span, Count>,
}

impl<'a> Checker<'a> {
    /// A function with the name of a builtin is what the name calls: in the
    /// module, or in the function whose body declares it.
    pub(super) fn replaces_builtin(&mut self, name: &str, at: u32, place: &str) {
        if Builtin::named(name).is_some() {
            self.warn(at, format!("'{name}' replaces the builtin {name} in {place}"));
        }
    }

    /// The variable declared at `at` holds this copy, and may be written.
    pub(super) fn holds_copy(&mut self, name: &ast::Name, copy: &Copied) {
        if self.types().writable(copy.address) {
            let said = format!(
                "'{}' is a copy of {}, and what is written to it is never read: to change it in memory, {}",
                name.text, copy.of, copy.write
            );
            self.watched.copies.insert(name.span.start, said);
        }
    }

    /// It is assigned whole, and holds no copy from there on.
    pub(super) fn copy_replaced(&mut self, at: u32) {
        self.watched.copies.remove(&at);
    }

    pub(super) fn part_assigned(&mut self, root: &ast::Name) {
        self.watched.parts.insert(root.span.start);
    }

    /// What the names of the module say, once all of them are known.
    pub(super) fn warn_of_names(&mut self, names: &Names) {
        let mut uses: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for name in &names.all {
            if let Thing::Declared(at) = name.thing {
                uses.entry(at).or_default().push(name.at.start);
            }
        }
        // (one is where it is declared)
        let uses = |at: u32| uses.get(&at).into_iter().flatten().copied().filter(move |&place| place != at);
        let mut unused = Vec::new();
        let mut declared = |name: &ast::Name, at: u32| {
            // (a name that is declared again is the first one's, and the
            // types have none of this said)
            let own = self.module_at(name.span.start).declared(&name.text).filter(|own| own.at == name.span.start);
            let called =
                own.is_some_and(|own| !matches!(own.symbol, Symbol::Type(_) | Symbol::TypeFunc(_) | Symbol::Variant(..) | Symbol::Other));
            if called && uses(name.span.start).next().is_none() {
                unused.push((at, name.text.clone()));
            }
        };
        // (an exported one is in an `export`, and is used outside)
        for decl in &self.ast.decls {
            match &decl.kind {
                DeclKind::Func(ast::FuncDecl { name: Some(name), .. }) | DeclKind::Def { name, .. } => declared(name, decl.span.start),
                DeclKind::Data(data) => declared(&data.name, decl.span.start),
                DeclKind::Global { pattern: ast::Pattern { kind: PatternKind::Name(name), .. }, .. } => declared(name, name.span.start),
                DeclKind::Import(import) => {
                    for item in &import.items {
                        let name = known_as(item);
                        declared(&name, warned_at(item, self.module_at(item.at).symbol(&name.text)));
                    }
                }
                _ => {}
            }
        }
        for (&at, name) in &self.watched.nested {
            if uses(at).next().is_none() {
                unused.push((at, name.clone()));
            }
        }
        if !unused.is_empty() {
            let written = self.written_unseen(names);
            for (at, name) in unused {
                if !written[self.sources.file_at(at)].contains(name.as_str()) {
                    self.warn(at, format!("'{}' is never used", name.trim_start_matches('%')));
                }
            }
        }
        // A copy that is written in part, and never read: what is written is
        // lost, and was nearly always meant for the place in memory
        let copies = std::mem::take(&mut self.watched.copies);
        for (at, said) in copies {
            let mut uses = uses(at).peekable();
            if uses.peek().is_some() && uses.all(|place| self.watched.parts.contains(&place)) {
                self.warn(at, said);
            }
        }
    }

    /// The names that are written where nothing was looked at, of each file:
    /// in the tests, where a build leaves them out, and beside an error in
    /// what is refused. (They are read off the tokens, so what they name is
    /// not known: a variable of a name is a use of the name, too.)
    fn written_unseen(&self, names: &Names) -> Vec<HashSet<&'a str>> {
        let known: HashSet<u32> = names.all.iter().map(|name| name.at.start).collect();
        (0..self.sources.files.len()).map(|file| self.written_in(file, &known)).collect()
    }

    fn written_in(&self, file: usize, known: &HashSet<u32>) -> HashSet<&'a str> {
        let whole = self.sources.files[file].span;
        let refused = |d: &Diagnostic| d.severity == Severity::Error && self.sources.file_at(d.span.start) == file;
        let left_out = |decl: &&ast::Decl| matches!(decl.kind, DeclKind::Test(_)) && !(self.tests && file == 0);
        let unseen: Vec<Span> = match self.diagnostics.iter().any(refused) {
            true => vec![whole],
            false => self.sources.decls(file).iter().filter(left_out).map(|decl| decl.span).collect(),
        };
        let mut written = HashSet::new();
        for part in unseen {
            let text = part.text(self.source);
            let tokens = lex(text);
            for (i, token) in tokens.iter().enumerate().filter(|(_, token)| token.kind == Tok::Ident) {
                // (the name of a field is none of these, but where it is
                // called: `x.f(a)` may be `f(x, a)`)
                let is = |at: usize, p: P| tokens.get(at).is_some_and(|token| token.kind == Tok::P(p));
                let field = i > 0 && is(i - 1, P::Dot) && !is(i + 1, P::LParen);
                if !field && !known.contains(&(part.start + token.span.start)) {
                    written.insert(token.span.text(text));
                }
            }
        }
        written
    }
}
