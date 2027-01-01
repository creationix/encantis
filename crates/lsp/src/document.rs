//! A document as the server answers for it: its text, what of it reads, and
//! what the compiler says of it.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use encantis_core::data::lay_out;
use encantis_core::diag::{Diagnostic, Fix, Severity};
use encantis_core::load::{Given, Loader, Sources};
use encantis_core::order::sort_by_key;
use encantis_core::sema::hir::Builtin;
use encantis_core::sema::names::{Declared, Kind, Named, Names, Thing};
use encantis_core::sema::types::{TyId, Types};
use encantis_core::span::Span;
use encantis_core::syntax::ast::*;
use encantis_core::syntax::lexer::Token;
use encantis_core::syntax::parser::is_primitive;
use encantis_core::syntax::walk::Part;
use encantis_core::syntax::{format::format, read, Reading};
use encantis_core::{compile_sources, Compiled, Options};
use serde_json::{json, Value};

use crate::hover;
use crate::others::{program, Files};
use crate::scope;
use crate::text::{Encoding, Text};

/// A type as it may be written: a message says `func(u32) -> u32`.
pub fn type_written(types: &Types, ty: TyId) -> String {
    types.show(ty).replace("func(", "(")
}

pub struct Document {
    pub uri: String,
    pub text: Text,
    encoding: Encoding,
    /// Its path, and the files that it may import. It is checked alone
    /// without them.
    beside: Option<(String, Arc<Files>)>,
    reading: OnceCell<Reading>,
    sources: OnceCell<(Sources, Option<String>)>,
    compiled: OnceCell<Compiled>,
    names: OnceCell<Names>,
    written: OnceCell<HashMap<u32, String>>,
    addresses: OnceCell<Vec<u32>>,
}

impl Document {
    pub fn new(uri: &str, text: String, encoding: Encoding) -> Document {
        let text = Text::new(text, encoding);
        Document {
            uri: uri.to_string(),
            text,
            encoding,
            beside: None,
            reading: OnceCell::new(),
            sources: OnceCell::new(),
            compiled: OnceCell::new(),
            names: OnceCell::new(),
            written: OnceCell::new(),
            addresses: OnceCell::new(),
        }
    }

    /// The document with another text.
    pub fn with(&self, text: String) -> Document {
        Document { beside: self.beside.clone(), ..Document::new(&self.uri, text, self.encoding) }
    }

    /// The document in its program: what it imports is read too.
    pub fn beside(&self, path: String, files: Files) -> Document {
        Document { beside: Some((path, Arc::new(files))), ..self.with(self.source().to_string()) }
    }

    pub fn source(&self) -> &str {
        self.text.as_str()
    }

    /// The words and signs of the text, without its comments.
    pub fn tokens(&self) -> &[Token] {
        &self.reading().tokens
    }

    /// The places of the text that do not read.
    pub fn broken(&self) -> Vec<Span> {
        let ast = &self.reading().ast;
        let mut broken = ast.broken.clone();
        ast.every(&mut |part| match part {
            Part::Block(block) => broken.extend(&block.broken),
            Part::Decl(Decl { kind: DeclKind::Test(test), .. }) => broken.extend(&test.broken),
            _ => {}
        });
        broken
    }

    /// The token that ends before a place, or at it.
    pub fn before(&self, at: u32) -> Option<&Token> {
        let after = self.tokens().partition_point(|token| token.span.end <= at);
        self.tokens()[..after].last()
    }

    /// The token that starts after a place, or at it.
    pub fn after(&self, at: u32) -> Option<&Token> {
        let before = self.tokens().partition_point(|token| token.span.start < at);
        self.tokens().get(before)
    }

    /// What of the text reads: worked out once, when it is first asked for, as
    /// all that follows.
    pub fn reading(&self) -> &Reading {
        self.reading.get_or_init(|| read(self.source()))
    }

    /// The program of what reads, whose text begins with the document's: and
    /// that is all of it where something is wrong with a file that it imports,
    /// which is said.
    fn sources(&self) -> &(Sources, Option<String>) {
        self.sources.get_or_init(|| {
            let tree = || self.reading().ast.clone();
            let alone = |wrong: Option<String>| (Sources::of_tree("main.ents", self.source(), tree()), wrong);
            let Some((path, files)) = &self.beside else { return alone(None) };
            let is = files.get(path).and_then(Option::as_ref).map_or(path, |own| &own.is).clone();
            let loader = Loader::from(path, Given { text: self.source().to_string(), is }, tree());
            program(files, loader).map_or_else(|wrong| alone(Some(wrong)), |sources| (sources, None))
        })
    }

    /// What the compiler makes of it.
    pub fn compiled(&self) -> &Compiled {
        self.compiled.get_or_init(|| compile_sources(&self.sources().0, Options { tests: true, ..Options::default() }))
    }

    /// Why the compiler does not see all of the program: the first thing that
    /// is wrong with it, or that it can't do yet.
    pub fn wrong(&self) -> Option<String> {
        let refused = || self.compiled().diagnostics.iter().find(|said| said.severity != Severity::Warning);
        let read = self.reading().error.as_ref().map(|error| error.message.clone()).or(self.sources().1.clone());
        read.or_else(|| refused().map(|said| format!("{} at {}", said.message, self.shown_at(said.span.start))))
    }

    /// The file that a place of the program is in, by its name: none for the
    /// document's own.
    pub fn file_of(&self, at: u32) -> Option<String> {
        let sources = &self.sources().0;
        Some(sources.file_at(at)).filter(|&file| file > 0).map(|file| sources.shown(file))
    }

    /// A place of the program as a message names it.
    pub fn shown_at(&self, at: u32) -> String {
        let (line, col) = self.sources().0.line_col(at);
        let file = self.file_of(at).map_or(String::new(), |file| file + ":");
        format!("{file}{line}:{col}")
    }

    /// What the program writes at a place.
    pub fn written_at(&self, at: Span) -> &str {
        at.text(&self.sources().0.text)
    }

    pub fn type_written(&self, ty: TyId) -> String {
        type_written(&self.compiled().program.types, ty)
    }

    /// What each name of what reads stands for, by its place. Beside an error
    /// the compiler does not come to every name: one that it leaves is what
    /// the syntax says.
    pub fn names(&self) -> &Names {
        self.names.get_or_init(|| {
            let mut names = self.compiled().names.clone();
            let ast = &self.reading().ast;
            let known: HashSet<(u32, bool)> = names.all.iter().map(|name| (name.at.start, name.label)).collect();
            let scopes = scope::scopes(ast, self.source().len() as u32);
            let left = |name: &Name| !known.contains(&(name.span.start, false));
            for scope::Seen { name, kind, .. } in scopes.iter().filter(|seen| left(&seen.name)) {
                names.all.push(Named { at: name.span, thing: Thing::Declared(name.span.start), label: false });
                names.declared.push(Declared { at: name.span, kind: *kind });
            }
            let (mut labels, mut fields, mut unknown, mut classes) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            ast.every(&mut |part| {
                let mut used = |name: &Name| {
                    if left(name) {
                        let thing = match scope::seen(&scopes, &name.text, name.span.start) {
                            Some(seen) => Thing::Declared(seen.name.span.start),
                            None if is_primitive(&name.text) || Builtin::named(&name.text).is_some() => Thing::Builtin,
                            None if name.text == "unreachable" => Thing::Builtin,
                            None => Thing::Unknown,
                        };
                        names.all.push(Named { at: name.span, thing, label: false });
                    }
                };
                match part {
                    Part::Expr(Expr { kind: ExprKind::Ident(name) | ExprKind::TypeName(name), .. }) => used(name),
                    Part::Type(TypeExpr { kind: TypeKind::Named(name) | TypeKind::Apply { name, .. }, .. }) => used(name),
                    Part::Type(TypeExpr { kind: TypeKind::Prim { bound: Some(Bound::Name(name)), .. }, .. }) => used(name),
                    // (what a member or a variant is, the type of the value says)
                    Part::Expr(Expr { kind: ExprKind::Field { name, .. }, .. })
                    | Part::LetPattern(LetPattern { kind: LetPatternKind::Variant(name), .. }) => unknown.push(name),
                    Part::Param(Param { kind: ParamKind::Type { classes: list, .. }, .. }) => classes.extend(list),
                    Part::Type(TypeExpr { kind: TypeKind::Composite(list), .. }) => {
                        fields.extend(list.iter().filter_map(|field| field.name.as_ref()).filter(|name| left(name)));
                    }
                    Part::Expr(Expr { kind: ExprKind::Tuple(args) | ExprKind::Call { args, .. }, .. }) => {
                        args.iter().filter(|arg| arg.value.is_none()).filter_map(|arg| arg.name.as_ref()).for_each(&mut used);
                        labels.extend(args.iter().filter_map(|arg| arg.name.as_ref()));
                    }
                    Part::Pattern(Pattern { kind: PatternKind::Tuple(elems), .. }) => {
                        labels.extend(elems.iter().filter_map(|elem| match elem {
                            PatternElem::Named { field, .. } => Some(field),
                            PatternElem::Positional(_) => None,
                        }))
                    }
                    Part::LetPattern(LetPattern { kind: LetPatternKind::Constructor { name, elems }, .. }) => {
                        unknown.push(name);
                        labels.extend(elems.iter().filter_map(|elem| match elem {
                            LetPatternElem::Named { field, .. } => Some(field),
                            LetPatternElem::Positional(_) => None,
                        }));
                    }
                    _ => {}
                }
            });
            // (a single value may have a name in its type, which is no field)
            let named: HashSet<u32> = names.declared.iter().map(|name| name.at.start).collect();
            for name in fields.into_iter().filter(|name| !named.contains(&name.span.start)) {
                names.all.push(Named { at: name.span, thing: Thing::Declared(name.span.start), label: false });
                names.declared.push(Declared { at: name.span, kind: Kind::Field });
            }
            // A field that the compiler says nothing of. (`(x: u32)` may be a
            // type, which declares it)
            let kind = |at: u32| self.compiled().names.kind(at);
            labels.retain(|name| !known.contains(&(name.span.start, true)) && kind(name.span.start) != Some(Kind::Field));
            names.all.extend(labels.into_iter().map(|name| Named { at: name.span, thing: Thing::Unknown, label: true }));
            let unknown = unknown.into_iter().filter(|name| left(name));
            names.all.extend(unknown.map(|name| Named { at: name.span, thing: Thing::Unknown, label: false }));
            names.all.extend(classes.into_iter().map(|name: &Name| Named { at: name.span, thing: Thing::Builtin, label: false }));
            // A variable that has a def's name is refused, and where it is
            // read the compiler takes the def. The variable is meant
            let end = self.source().len() as u32;
            let def = |name: &&mut Named| name.at.end <= end && matches!(name.thing, Thing::Declared(at) if kind(at) == Some(Kind::Def));
            for name in names.all.iter_mut().filter(def) {
                let seen = scope::seen(&scopes, name.at.text(self.source()), name.at.start);
                if let Some(scope::Seen { name: meant, kind: Kind::Param | Kind::Variable, .. }) = seen {
                    name.thing = Thing::Declared(meant.span.start);
                }
            }
            sort_by_key(&mut names.all, |name| (name.at.start, name.label));
            sort_by_key(&mut names.declared, |declared| declared.at.start);
            names
        })
    }

    /// The declarations as hover shows them, by where their names are.
    pub fn written(&self) -> &HashMap<u32, String> {
        self.written.get_or_init(|| hover::written(self))
    }

    /// Where each `data` lies in memory, by its number: nothing where they
    /// have no room in it.
    pub fn addresses(&self) -> &[u32] {
        self.addresses.get_or_init(|| lay_out(&self.compiled().program, true).map_or(Vec::new(), |laid| laid.addresses))
    }

    /// The place that a request is about.
    pub fn place(&self, params: &Value) -> Option<u32> {
        let (at, _) = self.text.offset(params.get("position")?)?;
        Some(at as u32)
    }

    /// The document after changes to its text, each to what the ones before it
    /// left. It is another one, which has nothing that was worked out for the
    /// text before.
    pub fn changed(&self, changes: &[Value]) -> Document {
        let mut document = self.with(self.source().to_string());
        for change in changes {
            if let Some(text) = document.text.changed(change) {
                document.text = text;
            }
        }
        document
    }

    /// What is named at a place: a name in the quotes of an import may be
    /// written with an escape.
    pub fn named(&self, at: Span) -> String {
        let mut name = at.text(self.source()).to_string();
        if name.contains('\\') {
            self.reading().ast.every(&mut |part| match part {
                Part::Import(item) if item.quoted().span == at => name = item.quoted().text,
                _ => {}
            });
        }
        name
    }

    /// What `ents check` says of the text: the first syntax error alone, or
    /// everything the compiler finds. Where that is something this compiler
    /// doesn't have yet, it is all that is said: an error beside it may only
    /// follow from it.
    fn said(&self) -> Vec<Diagnostic> {
        let reading = self.reading();
        let mut found = match &reading.error {
            Some(error) => vec![Diagnostic::error(error.span, &error.message)],
            None => self.compiled().diagnostics.clone(),
        };
        let unsupported = |diagnostic: &Diagnostic| diagnostic.severity == Severity::Unsupported;
        if found.iter().any(unsupported) {
            found.retain(unsupported);
        }
        // (the warnings after the errors, as `ents check` prints them)
        sort_by_key(&mut found, |diagnostic| diagnostic.severity == Severity::Warning);
        found
    }

    pub fn diagnostics(&self) -> Vec<Value> {
        self.said().iter().map(|diagnostic| self.diagnostic(diagnostic)).collect()
    }

    /// What mends the diagnostics that a part of the text is about, where it
    /// leaves no error.
    pub fn code_actions(&self, params: &Value) -> Value {
        let place = |end: &str| params.pointer(&format!("/range/{end}")).and_then(|at| self.text.offset(at)).map(|(at, _)| at as u32);
        let (Some(from), Some(to)) = (place("start"), place("end")) else { return json!([]) };
        let only = params.pointer("/context/only").and_then(Value::as_array);
        if only.is_some_and(|only| !only.contains(&json!("quickfix"))) {
            return json!([]);
        }
        let mut out = Vec::new();
        for said in self.said() {
            let edited = said.fixes.iter().flat_map(|fix| &fix.edits).map(|(at, _)| at.end);
            if from > edited.fold(said.span.start, u32::max) || to < said.span.start {
                continue;
            }
            // (the client's own, of this place and message)
            let shown = self.diagnostic(&said);
            let same = |one: &&Value| one["message"] == shown["message"] && one["range"]["start"] == shown["range"]["start"];
            let of: Vec<&Value> =
                params.pointer("/context/diagnostics").and_then(Value::as_array).into_iter().flatten().filter(same).collect();
            // (a range may need that the number is no larger, as the index
            // of an array does)
            let errors = |document: &Document| document.said().iter().filter(|said| said.severity != Severity::Warning).count();
            let whole = Span::new(0, self.source().len() as u32);
            let mends = |fix: &&Fix| errors(&self.with(fix.written(self.source(), whole))) <= errors(self);
            for (i, fix) in said.fixes.iter().filter(mends).enumerate() {
                let edits = fix.edits.iter().map(|(at, new)| json!({ "range": self.text.range(*at), "newText": new }));
                let edits: Vec<Value> = edits.collect();
                let mut action = json!({ "title": fix.title, "kind": "quickfix", "diagnostics": of, "edit": edits });
                if i == 0 {
                    action["isPreferred"] = json!(true);
                }
                out.push(action);
            }
        }
        out.into()
    }

    fn diagnostic(&self, found: &Diagnostic) -> Value {
        let severity = match found.severity {
            Severity::Error => 1,
            Severity::Warning => 2,
            // (it says something of the compiler and nothing of the program)
            Severity::Unsupported => 3,
        };
        let mut said = json!({
            "range": self.text.range(self.shown(found.span)),
            "severity": severity,
            "source": "encantis",
            "message": found.message,
        });
        if found.message.contains("is never used") {
            said["tags"] = json!([1]);
        }
        if !found.required_from.is_empty() {
            let range = |at: u32| self.text.range(self.shown(Span::new(at, at)));
            let call = |&at: &u32| json!({ "location": { "uri": self.uri, "range": range(at) }, "message": "required from" });
            said["relatedInformation"] = found.required_from.iter().map(call).collect();
        }
        said
    }

    /// What is underlined for a place: the name that starts there, or what
    /// stands there up to the next blank, and one character at least. A
    /// diagnostic is about where it starts, and what the compiler says of a
    /// whole function would underline all of it.
    fn shown(&self, span: Span) -> Span {
        let rest = &self.source()[span.start as usize..];
        let run = |of: fn(char) -> bool| rest.find(|c| !of(c)).unwrap_or(rest.len());
        let name = if rest.starts_with(|c: char| c.is_ascii_digit()) { 0 } else { run(|c| c.is_ascii_alphanumeric() || c == '_') };
        let one = rest.chars().next().filter(|c| !matches!(c, '\n' | '\r')).map_or(0, char::len_utf8);
        let length = if name > 0 { name } else { run(|c| !c.is_whitespace()).max(one) };
        Span::new(span.start, span.start + length as u32)
    }

    /// One edit that writes the whole text as the formatter has it, or none.
    pub fn formatting(&self) -> Value {
        let formatted = format(self.source());
        if formatted == self.source() {
            return json!([]);
        }
        json!([{ "range": self.text.range(Span::new(0, self.source().len() as u32)), "newText": formatted }])
    }
}
