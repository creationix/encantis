//! What the two language servers answer about places in a text: every
//! program of the repository, asked about some of its names
//! (`spec --ask-cases`, `spec --ask ORACLE.jsonl`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{BufRead, BufReader};

use encantis_core::diag::Severity;
use encantis_core::load::is_source;
use encantis_core::sema::hir::Builtin;
use encantis_core::sema::names::{is_literal, is_read, Kind, Thing};
use encantis_core::span::Span;
use encantis_core::syntax::ast::{Body, Decl, DeclKind, Expr, ExprKind, FuncDecl, ImportItem, ImportKind, Name, Param, Stmt};
use encantis_core::syntax::lexer::{is_ident_char, lex, Tok, Token, P};
use encantis_core::syntax::walk::Part;
use encantis_core::syntax::{parse, read, Reading};
use encantis_core::{compile_tree, Compiled, Options};
use serde_json::{json, Value};

use crate::format_diff::programs;
use crate::fuzz::rng::Rng;
use crate::lsp_diff::{offset, position, Opened};
use crate::spec::{hash, repo_root};

/// The most names of one program that are asked about.
const PLACES: usize = 24;
/// The most values that no name stands for.
const UNNAMED: usize = 1000;
/// How many of the names are asked what else could stand there.
const COMPLETED: usize = 4;
/// And the most places in the arguments of calls.
const CALLS: usize = 8;

/// `spec --ask-cases [--seed S]`: every program with what it is asked, as
/// JSON lines for `ask-oracle.ts`.
pub fn cases(args: &[String]) {
    let at = args.iter().position(|arg| arg == "--seed");
    let seed = at.and_then(|at| args.get(at + 1)?.parse().ok()).unwrap_or(1);
    let root = repo_root();
    for program in programs(&root) {
        // (a program keeps its places, whatever is written before it)
        let mut rng = Rng::of(seed, hash(program.source.bytes()));
        let file = program.id.split(':').next().unwrap_or_default();
        let uri = format!("file://{}/{file}", root.display());
        let asks = asks(&program.source, &uri, &mut rng);
        println!("{}", json!({ "id": program.id, "uri": uri, "text": program.source, "known_bug": program.known_bug, "asks": asks }));
    }
}

/// What the document of a text is asked.
pub(crate) fn asks(text: &str, uri: &str, rng: &mut Rng) -> Vec<Value> {
    let mut names: Vec<_> = lex(text).into_iter().filter(|token| matches!(token.kind, Tok::Ident | Tok::TypeIdent)).collect();
    while names.len() > PLACES {
        names.swap_remove(rng.below(names.len()));
    }
    let mut asks = Vec::new();
    for (n, token) in names.iter().enumerate() {
        let position = position(text, token.span.start as usize);
        let mut ask = |method: &str, more: Value| {
            let mut params = json!({ "position": position });
            params.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
            asks.push(json!({ "method": method, "params": params }));
        };
        ask("definition", json!({}));
        ask("references", json!({ "context": { "includeDeclaration": true } }));
        ask("documentHighlight", json!({}));
        ask("hover", json!({}));
        ask("prepareCallHierarchy", json!({}));
        ask("prepareRename", json!({}));
        let item = json!({ "item": { "uri": uri, "selectionRange": { "start": position, "end": position } } });
        ask("incomingCalls", item.clone());
        ask("outgoingCalls", item);
        // To a name that is new, and to one that the text has
        if n < 2 {
            let kind = if token.kind == Tok::Ident { "renamed" } else { "Renamed" };
            ask("rename", json!({ "newName": kind }));
            ask("rename", json!({ "newName": rng.pick(&names).span.text(text) }));
        }
    }
    // What has a type and no name
    let mut unnamed = unnamed(text);
    while unnamed.len() > UNNAMED {
        unnamed.swap_remove(rng.below(unnamed.len()));
    }
    let of_unnamed = unnamed.iter().map(|&at| json!({ "position": position(text, at as usize) }));
    asks.extend(of_unnamed.map(|params| json!({ "method": "hover", "params": params })));
    // Before some of the names, and behind the dot of a member
    for token in names.iter().take(COMPLETED) {
        asks.push(json!({ "method": "completion", "params": { "position": position(text, token.span.start as usize) } }));
    }
    // In the arguments of calls, and once of the whole text
    let mut opened: Vec<_> = lex(text).into_iter().filter(|token| matches!(token.kind, Tok::P(P::LParen | P::Comma))).collect();
    while opened.len() > CALLS {
        opened.swap_remove(rng.below(opened.len()));
    }
    let in_calls = opened.iter().map(|token| json!({ "position": position(text, token.span.end as usize) }));
    asks.extend(in_calls.map(|params| json!({ "method": "signatureHelp", "params": params })));
    let range = json!({ "start": position(text, 0), "end": position(text, text.len()) });
    asks.push(json!({ "method": "inlayHint", "params": { "range": range } }));
    asks.push(json!({ "method": "codeAction", "params": { "range": range, "context": { "diagnostics": [] } } }));
    asks
}

/// Where a text that parses has values that no name stands for: where a
/// literal starts, and the last of `a[i]` and `p.*`.
fn unnamed(text: &str) -> Vec<u32> {
    let mut places = Vec::new();
    if let Ok(ast) = parse(text) {
        ast.every(&mut |part| match part {
            Part::Expr(e) if is_literal(&e.kind) => places.push(e.span.start),
            Part::Expr(e) if is_read(&e.kind) => places.push(e.span.end - 1),
            _ => {}
        });
    }
    places
}

/// An answer with what no client looks at taken out, the order of a list of
/// places and how the edits of a document are named, and what is said of a
/// function in the call hierarchy and of a name to complete, which is what
/// the outline and the hover say of it.
fn plain(answer: &Value) -> Value {
    fn undetailed(answer: &mut Value) {
        answer.as_array_mut().into_iter().flatten().for_each(undetailed);
        if let Some(fields) = answer.as_object_mut() {
            for told in ["detail", "documentation", "sortText"] {
                fields.remove(told);
            }
            fields.values_mut().filter(|field| field.is_object()).for_each(undetailed);
        }
    }
    let mut answer = answer.clone();
    undetailed(&mut answer);
    if let Some(changes) = answer.get("changes") {
        answer = changes.as_object().and_then(|changes| changes.values().next()).cloned().unwrap_or(json!([]));
    }
    if let Some(all) = answer.as_array_mut() {
        // (`nullable(p)` was removed, and is still offered there)
        all.retain(|one| one["label"] != "nullable");
        // (whatever order an object has its fields in)
        all.sort_by_key(|one| match one {
            Value::Object(fields) => format!("{:?}", fields.iter().collect::<BTreeMap<_, _>>()),
            one => one.to_string(),
        });
        all.dedup();
    }
    answer
}

const DECIDED: &str = "what the numbers of a generic decide is shown with what it is in each instance alone";
const IN_A_GENERIC: &str = "a type in a generic is shown with the generic's parameters in it";
const AN_ERROR: &str = "a program with an error";
const LITERAL_WRITTEN: &str = "a literal or an element is shown in other words there, with the same type (#993, 14)";
const BRANDS_BESIDE_LITERALS: &str = "a brand of a struct or an array beside a literal is refused there (#906)";
const AS_WRITTEN: &str = "a declaration is shown as it is written";
const ANY_TYPE: &str = "a builtin is shown for any type";
const KNOWN_OF_IT: &str = "a variable is shown with what is known of it there";
const GONE_OVER: &str = "the range of what a loop goes over is not shown where it is an `if`";
const NAMED_TYPE: &str = "a type is shown by the name that it has, or by its fields where a literal is the first to be it";

/// A text that is asked about, and what the compiler says of it: by these a
/// reason tells whether it is the one.
struct Asked<'a> {
    text: &'a str,
    reading: Reading,
    compiled: Compiled,
}

/// The names that are offered, each with its kind
type Offered = BTreeMap<String, u64>;

impl Asked<'_> {
    fn of(text: &str) -> Asked<'_> {
        let reading = read(text);
        let compiled = compile_tree(reading.ast.clone(), text, Options { tests: true, ..Options::default() });
        Asked { text, reading, compiled }
    }

    /// Why the two answers about a place may differ, where that is known. A
    /// reason says what is different, and holds for no more than that.
    fn known(&self, ask: &Value, ours: &Value, theirs: &Value) -> Option<&'static str> {
        let params = &ask["params"];
        let at = offset(self.text, if params["item"].is_null() { &params["position"] } else { &params["item"]["selectionRange"]["start"] });
        let why = match ask["method"].as_str()? {
            "hover" if ours.is_null() && self.picked_from(at) => Some("what is picked from a literal, and what is not, may have no type"),
            "hover" if ours.is_null() && self.before(at).is_some_and(|word| ["<<", ">>", "mut"].contains(&word)) => {
                Some("how far a constant is shifted, and a string that `mut` copies, have no type")
            }
            "hover" if self.decided(at, ours) => Some(DECIDED),
            "hover" if self.unnamed(at) => self.known_unnamed(at, ours, theirs),
            "hover" => self.known_hover(at, ours, theirs),
            "completion" => self.known_completion(at, ours, theirs),
            "inlayHint" => self.known_hints(ours, theirs),
            "signatureHelp" => self.known_help(at, ours, theirs),
            "incomingCalls" | "outgoingCalls" => self.known_calls(ours, theirs),
            "prepareRename" | "rename" => self.known_rename(at, params["newName"].as_str().unwrap_or_default(), ours, theirs),
            _ => self.known_places(at, ours, theirs),
        };
        why.or_else(|| self.beside_an_error(at))
    }

    /// Whether the checker may come to less of a place, or take it for
    /// something else: an error is in the declaration that it is in, or in
    /// one that this reaches by the names in it.
    fn beside_an_error(&self, at: usize) -> Option<&'static str> {
        let holds = |span: Span, at: u32| span.start <= at && at <= span.end;
        let decls: Vec<Span> = self.reading.ast.decls.iter().map(|decl| decl.span).collect();
        let keyword = |word: &str| ["func", "type", "enum", "data", "def", "global"].contains(&word);
        let declared =
            self.compiled.names.declared.iter().filter(|name| !matches!(name.kind, Kind::Param | Kind::Variable)).map(|name| name.at);
        let tokens = self.reading.tokens.windows(2).filter(|pair| keyword(pair[0].span.text(self.text))).map(|pair| pair[1].span);
        let names: Vec<Span> = declared.chain(tokens).collect();
        let of = |name: Span| decls.iter().find(|decl| holds(**decl, name.start)).copied();
        let mut reached = vec![of(Span::new(at as u32, at as u32)).unwrap_or(Span::new(at as u32, at as u32))];
        let mut i = 0;
        while let Some(&from) = reached.get(i) {
            let words: HashSet<&str> = lex(from.text(self.text)).iter().map(|token| token.span.text(from.text(self.text))).collect();
            for name in names.iter().filter(|name| words.contains(name.text(self.text))) {
                reached.extend(of(*name).filter(|other| !reached.contains(other)));
            }
            i += 1;
        }
        let near = |error: Span| reached.iter().any(|decl| holds(*decl, error.start));
        let of = |severity: Severity| self.compiled.diagnostics.iter().any(|one| one.severity == severity && near(one.span));
        if of(Severity::Unsupported) {
            Some("not supported by the new compiler yet")
        } else if of(Severity::Error) {
            Some(AN_ERROR)
        } else {
            self.reading.error.as_ref().map(|_| "a text that does not parse")
        }
    }

    /// The same where something is found in one of the answers alone.
    fn beside_errors(&self, places: impl IntoIterator<Item = usize>) -> Option<&'static str> {
        places.into_iter().map(|at| self.beside_an_error(at)).reduce(|one, other| one.and(other)).flatten()
    }

    /// The places where a name is written.
    fn named(&self, name: &str) -> Vec<usize> {
        let all = self.reading.tokens.iter().filter(|token| token.span.text(self.text) == name);
        all.map(|token| token.span.start as usize).collect()
    }

    /// Why the name at a place has no other places here: one of them is
    /// beside an error.
    fn unsure(&self, at: usize) -> Option<&'static str> {
        self.named(self.word(at)).into_iter().filter(|other| *other != at).find_map(|other| self.beside_an_error(other))
    }

    /// Whether a place is in a literal that one part is picked from, or is
    /// the name of the part.
    fn picked_from(&self, at: usize) -> bool {
        let mut found = false;
        self.reading.ast.every(&mut |part| {
            let Part::Expr(Expr { kind: ExprKind::TupleIndex { expr, .. } | ExprKind::Field { expr, .. }, span }) = part else { return };
            let literal = matches!(self.reading.ast.expr(*expr).kind, ExprKind::Tuple(_));
            found |= literal && (span.start as usize..span.end as usize).contains(&at);
        });
        found
    }

    /// Whether the numbers of a generic decide what is at a place: it has a
    /// type in an instance alone, or is a member of what has.
    fn decided(&self, at: usize, ours: &Value) -> bool {
        let (names, at) = (&self.compiled.names, at as u32);
        if ours.is_null() {
            let wrong = self.compiled.diagnostics.iter().any(|one| one.severity != Severity::Warning);
            return !wrong && names.thing(at) == Some(Thing::Unknown);
        }
        // (a variable that is written is the one that is declared)
        let declared = if let Some(Thing::Declared(declared)) = names.thing(at) { declared } else { at };
        // (the name of a generic has a type in an instance alone, whatever it is given)
        let typed = |at: u32| names.type_at(at).is_some() || names.kind(at) == Some(Kind::Func);
        !typed(at) && !typed(declared) && names.in_instances.iter().any(|&(place, ..)| place == at || place == declared)
    }

    fn unnamed(&self, at: usize) -> bool {
        unnamed(self.text).contains(&(at as u32))
    }

    /// The word at a place.
    fn word(&self, at: usize) -> &str {
        let length = self.text[at..].bytes().take_while(|&b| is_ident_char(b)).count();
        &self.text[at..at + length]
    }

    /// The word or the sign before a place.
    fn before(&self, at: usize) -> Option<&str> {
        self.reading.tokens.iter().take_while(|token| token.span.end as usize <= at).last().map(|token| token.span.text(self.text))
    }

    /// The words of the text from a place on.
    fn words(&self, from: usize) -> impl Iterator<Item = &str> {
        self.reading.tokens.iter().filter(move |token| token.span.start as usize >= from).map(|token| token.span.text(self.text))
    }

    /// Whether a line is a part of the text as it is written, but for the
    /// comments and the commas, and with the result of a function where it
    /// has one.
    fn writes(&self, line: &str) -> bool {
        let line = lex(line).iter().map(|token| token.span.text(line)).filter(|word| !["", ","].contains(word)).collect::<Vec<_>>();
        let text = self.words(0).filter(|word| *word != ",").collect::<Vec<_>>();
        let more = |rest: &[&str]| rest.first() == Some(&"->") && rest.get(1) != Some(&"(");
        text.windows(line.len()).enumerate().any(|(i, words)| words == line && !more(&text[i + line.len()..]))
    }

    /// Whether a place is in what a generic takes and gives, in the type that
    /// a generic type is, or anywhere in a generic of which there is no
    /// instance.
    fn in_signature(&self, at: usize) -> bool {
        let mut found = false;
        self.reading.ast.every(&mut |part| {
            let holds = |span: Span| (span.start as usize..span.end as usize).contains(&at);
            found |= match part {
                Part::Decl(Decl { kind: DeclKind::Func(func), span }) => {
                    let body = match func.body {
                        Body::Block(block) => self.reading.ast.block(block).span,
                        Body::Arrow(value) => self.reading.ast.expr(value).span,
                    };
                    let of_it = |name: &Name| format!("{}(", name.text);
                    let made = func
                        .name
                        .as_ref()
                        .map(of_it)
                        .is_some_and(|of_it| self.compiled.names.instances.iter().any(|one| one.starts_with(&of_it)));
                    func.sig.params.iter().any(|param| param.comptime) && holds(*span) && !(made && holds(body))
                }
                Part::Decl(Decl { kind: DeclKind::TypeFunc(_), span }) => holds(*span),
                Part::Import(ImportItem { kind: ImportKind::TypeFunc { .. } | ImportKind::Func { .. }, span, .. }) => holds(*span),
                _ => false,
            };
        });
        found
    }

    /// Whether a place is among what a generic type is given.
    fn applies(&self, at: usize) -> bool {
        self.called(at).is_some_and(|name| self.text[name..].starts_with(|c: char| c.is_ascii_uppercase()))
    }

    /// The same of the places of a name: that it is found in more of them.
    fn known_places(&self, at: usize, ours: &Value, theirs: &Value) -> Option<&'static str> {
        let places = |answer: &Value| -> BTreeMap<usize, Value> {
            let all = answer.as_array().cloned().unwrap_or_else(|| vec![answer.clone()]);
            let place =
                |one: &Value| offset(self.text, &one[if one["selectionRange"].is_object() { "selectionRange" } else { "range" }]["start"]);
            // (a name in the quotes of an import starts at the quote there)
            let named = |one: &Value| place(one) + self.text[place(one)..].starts_with('"') as usize;
            all.iter().filter(|one| one["range"].is_object()).map(|one| (named(one), one.clone())).collect()
        };
        let (own, their) = (places(ours), places(theirs));
        // (where it is found there at all, and where it stands then)
        let left: Vec<usize> = own.keys().copied().filter(|place| !their.contains_key(place)).collect();
        let differ: Vec<usize> = their.keys().copied().filter(|place| !own.contains_key(place)).collect();
        let given = |place: &usize| self.text[..*place].ends_with(").");
        let declares = |place: &usize| *place == at || given(place) || self.compiled.names.declaration(*place as u32).is_some();
        let apart = || left.iter().chain(&differ);
        if (given(&at) || own.keys().chain(their.keys()).any(given)) && apart().all(declares) && !(left.is_empty() && differ.is_empty()) {
            return Some("a part of what a function that is given gives is there one of the function's, and not of its type");
        }
        let label = |at: usize| self.words(at).nth(1) == Some(":");
        // (`[(len: n, ptr: p), (len: 2, ptr: p)]`)
        let of_a_slice = |at: usize| ["len", "ptr"].contains(&self.word(at)) && label(at);
        if !differ.is_empty() && own.len() == 1 && apart().chain([&at]).all(|&place| of_a_slice(place)) {
            return Some("the parts of a slice that is written out are named by it alone");
        }
        if !differ.is_empty() {
            return if own.is_empty() { self.unsure(at) } else { self.beside_errors(apart().copied()) };
        }
        if left.is_empty() {
            let quoted = |at: &usize| self.text[..*at].ends_with('"');
            let written = |at: &usize, one: &Value| one["kind"] == 3 && (self.in_test(*at) || label(*at));
            let why = match own.keys().any(quoted) {
                true => "a name in the quotes of an import starts at the quote there",
                false => "a name that a tuple assignment writes by a field, or in a test, is shown as read there (#993, 6)",
            };
            return own.iter().all(|(at, one)| *one == their[at] || quoted(at) || written(at, one)).then_some(why);
        }
        self.left_out(if their.is_empty() { vec![at] } else { left.clone() })
            .or_else(|| self.beside_errors(left.into_iter().filter(|place| *place != at)))
    }

    fn in_test(&self, at: usize) -> bool {
        let mut found = false;
        self.reading.ast.every(&mut |part| {
            let Part::Decl(Decl { kind: DeclKind::Test(_), span }) = part else { return };
            found |= (span.start as usize..span.end as usize).contains(&at);
        });
        found
    }

    /// Why a name is none there at some places where it is one.
    fn left_out(&self, places: Vec<usize>) -> Option<&'static str> {
        let text = self.text;
        let (mut globals, mut quoted, mut taken) = (Vec::new(), Vec::new(), Vec::new());
        self.reading.ast.every(&mut |part| match part {
            Part::Decl(Decl { kind: DeclKind::Export { item, .. }, .. }) => {
                if let DeclKind::Global { pattern, .. } = &item.kind {
                    globals.push(pattern.span);
                }
            }
            Part::Import(item) => match &item.kind {
                ImportKind::Func { name: None, .. } => quoted.push(item.quoted().span),
                ImportKind::Global { name, .. } => taken.push(name.text.as_str()),
                _ => {}
            },
            _ => {}
        });
        let all = |is: &dyn Fn(usize) -> bool| places.iter().all(|&at| is(at));
        let of = |spans: &[Span], at: usize| spans.iter().any(|span| (span.start as usize..=span.end as usize).contains(&at));
        let counted = |at: usize| {
            let before = &text[..at];
            let (fill, opened) = (before.rfind("; "), before.rfind(['[', '\n']));
            fill > opened && !before[fill.unwrap_or(0)..].contains(']')
        };
        // (`[row.len]u8` and `u32#(row.len)`)
        let length = |at: usize| {
            let within = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
            let end = text.len() - text[at..].trim_start_matches(within).len();
            let of_type = text[..at].trim_end_matches(within).ends_with("#(");
            text[..end].ends_with(".len") && (text[end..].starts_with(']') || of_type && text[end..].starts_with(')'))
        };
        if all(&|at| of(&globals, at)) {
            Some("the name of an exported global is none there, where it is declared (#993, 3)")
        } else if all(&length) {
            Some("the length of an array that a type names is not shown there")
        } else if all(&counted) {
            Some("a name in how often a fill repeats is none there (#993, 4)")
        } else if all(&|at| of(&quoted, at)) {
            Some("a name in the quotes of an import starts at the quote there")
        } else if all(&|at| taken.contains(&self.word(at)) && self.in_test(at)) {
            Some("a global that a test imports is no name there")
        } else if all(&|at| self.in_signature(at) || self.applies(at)) {
            Some("a name in the parameters of a generic, or a field of a generic type that nothing applies, is left out there (#972, #993, 5)")
        } else if text.contains("brand (") {
            Some(BRANDS_BESIDE_LITERALS)
        } else if text.contains("= *(") {
            Some("a type that is the address of a struct with itself in it has no fields there")
        } else {
            None
        }
    }

    /// The same of another name for what is at a place.
    fn known_rename(&self, at: usize, new: &str, ours: &Value, theirs: &Value) -> Option<&'static str> {
        let refused = |said: &Value, what: &str| said.as_str().is_some_and(|said| said.contains(what));
        let text = self.text;
        if refused(theirs, "'assert' is a keyword")
            || refused(theirs, "'test' is a keyword")
            || theirs.is_null() && text[at..].starts_with("test")
        {
            Some("test and assert are names where they start no statement (#993, 2)")
        } else if ours.is_null() && theirs["placeholder"].as_str().is_some_and(|name| Builtin::named(name).is_some()) {
            Some("a builtin has no other name, also beside a variable of its name (#993, 1)")
        } else if refused(ours, " is not known: ") {
            Some("a rename is given where the compiler sees all that has the one name or the other")
        } else if ours.is_string() && theirs.is_string() {
            Some("a rename that is refused names the first of several errors")
        } else if refused(ours, "the global that the host knows as ") {
            Some("a field that the host's name of a global is made of is renamed there (#1017)")
        } else if refused(theirs, &format!("unknown type '{}'", self.word(at))) && self.in_signature(at) {
            self.left_out(vec![at])
        } else if refused(theirs, "would not check: cannot assign (") && refused(theirs, "), in ") {
            Some("two structs that differ by a field's name are one instance there")
        } else if let Some((_, said)) = theirs.as_str().and_then(|said| said.split_once(" would not check: ")) {
            // (an error that the program has without it)
            let errors = self.compiled.diagnostics.iter().filter(|one| one.severity == Severity::Error).count();
            (errors > 0 && !said.contains(&format!("'{new}'"))).then_some(AN_ERROR)
        } else if theirs.is_null() || theirs.is_string() {
            self.left_out(vec![at])
        } else if refused(ours, "the program would not check: ") && self.imports_a_file() {
            Some("a program with a file that is not found is not checked there after a rename")
        } else {
            self.known_places(at, ours, theirs)
        }
    }

    fn imports_a_file(&self) -> bool {
        let mut found = false;
        self.reading.ast.every(&mut |part| {
            found |= matches!(part, Part::Decl(Decl { kind: DeclKind::Import(import), .. }) if is_source(&import.module.bytes));
        });
        found
    }

    /// The same of who calls whom, where a generic is given a function: that
    /// is no call, and the generic calls it.
    fn known_calls(&self, ours: &Value, theirs: &Value) -> Option<&'static str> {
        let places = |answer: &Value| -> BTreeSet<usize> {
            let ranges = answer.as_array().into_iter().flatten().flat_map(|call| call["fromRanges"].as_array().into_iter().flatten());
            ranges.map(|range| offset(self.text, &range["start"])).collect()
        };
        let tokens = &self.reading.tokens;
        let called = |at: usize| tokens.windows(2).any(|pair| pair[0].span.start as usize == at && pair[1].kind == Tok::P(P::LParen));
        let (own, their) = (places(ours), places(theirs));
        let given = their.difference(&own).all(|at| !called(*at));
        if given && ours != theirs {
            return Some("a function that a generic is given is called where the generic calls it");
        }
        self.beside_errors(own.symmetric_difference(&their).copied())
    }

    // ------------------------------------------------------------ completion

    /// The same of the names that could stand at a place.
    fn known_completion(&self, at: usize, ours: &Value, theirs: &Value) -> Option<&'static str> {
        let names = |answer: &Value| -> Offered {
            let named = |item: &Value| Some((item["label"].as_str()?.to_string(), item["kind"].as_u64()?));
            answer.as_array().into_iter().flatten().filter_map(named).collect()
        };
        let (ours, theirs) = (names(ours), names(theirs));
        let member = self.text[..at].trim_end().ends_with('.');
        if member && theirs.is_empty() {
            return Some("the value before a dot may be any, also a call (#993, 9)");
        }
        let (mut ours, mut theirs) = (ours, theirs);
        let declared = self.compiled.names.declaration(at as u32).is_some();
        if declared {
            ours.remove(self.word(at));
            theirs.remove(self.word(at));
        }
        let mut why = declared.then_some("a name is not offered where it is declared");
        for (name, kind) in theirs.iter().filter(|(name, kind)| ours.get(*name) != Some(kind)) {
            why = Some(match kind {
                // (told apart below)
                _ if ours.contains_key(name) => continue,
                _ if ["u128", "u256", "u512"].contains(&name.as_str()) => "not supported by the new compiler yet",
                2 if !self.calls(at, name) => "a function is offered where a call of it checks (#993, 8)",
                3 | 21 if !member && self.seen(at, name).is_none() => {
                    "what is declared in a function or a test is seen in that one alone (#993, 7)"
                }
                6 if !member && !matches!(self.seen(at, name), Some(Kind::Param | Kind::Variable)) => {
                    "a variable is not seen in its own value (#993, 7)"
                }
                _ => return None,
            });
        }
        for (name, kind) in ours.iter().filter(|(name, kind)| theirs.get(*name) != Some(kind)) {
            why = Some(match kind {
                14 if ["test", "assert", "unreachable"].contains(&name.as_str()) && theirs.get(name) == Some(&6) => {
                    "test and assert are names where they start no statement (#993, 2)"
                }
                3 if theirs.get(name) == Some(&21) && self.imported_alone(name) => "a function that is imported by its name alone is one",
                22 if theirs.get(name) == Some(&13) && self.types().contains_key(name.as_str()) => "a brand of an enum is no enum",
                6 if theirs.get(name) == Some(&3) && self.given(at, name) => {
                    "a function or a number that a generic is given is a parameter"
                }
                2 if self.calls(at, name) => "a function is offered where a call of it checks (#993, 8)",
                3 | 21 if theirs.get(name) == Some(&6) => "a variable is not seen in its own value (#993, 7)",
                6 if self.of_test(at, name) => "the variables of a test are seen in it (#993, 7)",
                6 | 25 if self.in_signature(at) => "a type that a generic is given is seen in all of its signature",
                // (what is declared with an error is none there)
                _ => self.beside_errors(self.named(name))?,
            });
        }
        why
    }

    /// Whether a name is a comptime parameter of the function a place is in.
    fn given(&self, at: usize, name: &str) -> bool {
        let mut found = false;
        self.reading.ast.every(&mut |part| {
            let Part::Decl(Decl { kind: DeclKind::Func(FuncDecl { sig, .. }), span }) = part else { return };
            let named = |param: &Param| param.comptime && param.name().is_some_and(|own| own.text == name);
            found |= (span.start as usize..span.end as usize).contains(&at) && sig.params.iter().any(named);
        });
        found
    }

    /// The text with something else in the place of a word.
    fn with(&self, at: usize, written: &str) -> Compiled {
        let text = format!("{}{written}{}", &self.text[..at], &self.text[at + self.word(at).len()..]);
        compile_tree(read(&text).ast, &text, Options { tests: true, ..Options::default() })
    }

    /// What a name is that is written at a place, or in the length of an
    /// array there, where a type is written.
    fn seen(&self, at: usize, name: &str) -> Option<Kind> {
        let found = |written: String| {
            let names = self.with(at, &written).names;
            let place = at + written.find(name).unwrap_or_default();
            match names.thing(place as u32) {
                Some(Thing::Declared(to)) if to as usize != place => names.declaration(to).map(|one| one.kind),
                _ => None,
            }
        };
        found(name.to_string()).or_else(|| found(format!("[{name}]u8")))
    }

    /// The places where a name is declared.
    fn declared(&self, name: &str) -> Vec<usize> {
        let all = self.compiled.names.declared.iter().filter(|one| one.at.text(self.text) == name);
        all.map(|one| one.at.start as usize).collect()
    }

    /// Whether a variable of this name is declared in the test around a place.
    fn of_test(&self, at: usize, name: &str) -> bool {
        let decls = &self.reading.ast.decls;
        let Some(test) = decls.iter().find(|decl| (decl.span.start as usize..decl.span.end as usize).contains(&at)) else { return false };
        let declared = self.declared(name).into_iter().any(|one| (test.span.start as usize..at).contains(&one));
        matches!(test.kind, DeclKind::Test(_)) && declared
    }

    fn imported_alone(&self, name: &str) -> bool {
        let mut found = false;
        self.reading.ast.every(&mut |part| {
            found |= matches!(part, Part::Import(ImportItem { kind: ImportKind::Name(own), .. }) if own.text == name);
        });
        found
    }

    /// Whether a function can be called on the value before a place: as a
    /// statement of its own, where the place is in one.
    fn calls(&self, at: usize, name: &str) -> bool {
        let ast = &self.reading.ast;
        let dot = self.text[..at].trim_end().len() - 1;
        let (mut more, mut receiver, mut statement) = (0, "", None);
        ast.every(&mut |part| match part {
            Part::Decl(Decl { kind: DeclKind::Func(FuncDecl { name: Some(own), sig, .. }), .. }) if own.text == name => {
                more = sig.params.iter().filter(|param| !param.comptime).count().saturating_sub(1);
            }
            Part::Expr(Expr { span, .. }) if span.end as usize == dot && span.text(self.text).len() > receiver.len() => {
                receiver = span.text(self.text);
            }
            Part::Stmt(Stmt { span, .. }) if (span.start as usize..span.end as usize).contains(&at) => statement = Some(*span),
            _ => {}
        });
        let call = format!("{name}({})", vec!["unknown"; more].join(", "));
        let compiled = match statement {
            Some(Span { start, end }) => {
                let text = format!("{}{receiver}.{call}{}", &self.text[..start as usize], &self.text[end as usize..]);
                compile_tree(read(&text).ast, &text, Options { tests: true, ..Options::default() })
            }
            None => self.with(at, &call),
        };
        let starts = ["argument ", "receiver: ", &format!("{name} takes ")];
        let of_it = |said: &str| starts.iter().any(|start| said.starts_with(start)) || said.contains(&format!("'{name}'"));
        !compiled.diagnostics.iter().any(|one| one.severity == Severity::Error && of_it(&one.message))
    }

    // ------------------------------------------------ hints, and what a call takes

    /// The same of the hints of the text.
    fn known_hints(&self, ours: &Value, theirs: &Value) -> Option<&'static str> {
        // (the type behind an `x:` has no colon of its own)
        let plain = |label: &str| label.trim_start_matches(": ").to_string();
        let of = |answer: &Value, kind: u32| -> BTreeMap<usize, String> {
            let all = answer.as_array().into_iter().flatten().filter(|hint| hint["kind"] == kind);
            all.filter_map(|hint| Some((offset(self.text, &hint["position"]), hint["label"].as_str().map(plain)?))).collect()
        };
        let mut why = None;
        let (own, their) = (of(ours, 1), of(theirs, 1));
        for (at, label) in &own {
            why = Some(match their.get(at) {
                Some(other) if other == label => continue,
                Some(other) if self.same_type(label, other) => NAMED_TYPE,
                Some(other) if unranged(other) == *label && self.looped(at - 1) => GONE_OVER,
                Some(other) if self.generic(label, other) => IN_A_GENERIC,
                Some(other) if other == "[2]i32" && self.text.contains("brand (") => BRANDS_BESIDE_LITERALS,
                None if self.in_signature(*at) => "a generic of which there is no instance is not looked at there",
                None if self.branded(label) => "a variable with a brand in its type may have no hint there",
                None if self.text[..*at].rfind('\n') < self.text[*at..].find("; ").map(|to| at + to) => {
                    "a fill that a name says the length of has a type"
                }
                _ => self.beside_an_error(*at)?,
            });
        }
        for at in their.keys().filter(|at| !own.contains_key(at)) {
            let named = self.compiled.names.all.iter().find(|name| name.at.end as usize == *at);
            let decided = named.is_some_and(|name| self.decided(name.at.start as usize, ours));
            why = Some(if decided { DECIDED } else { self.beside_an_error(*at)? });
        }
        let (own, their) = (of(ours, 2), of(theirs, 2));
        for (at, _) in own.iter().filter(|(at, label)| their.get(at) != Some(label)) {
            let called = self.called(*at);
            why = Some(match their.contains_key(at) {
                false if self.nested(called) => "a parameter of a function in a function has its name hinted too (#993, 17)",
                false if self.of_generic(called) => "what a method call gives a generic is hinted too",
                _ => self.beside_an_error(*at)?,
            });
        }
        for at in their.keys().filter(|at| !own.contains_key(at)) {
            let more = !matches!(self.words(*at).nth(1), Some("," | ")"));
            let func = matches!(self.compiled.names.thing(*at as u32), Some(Thing::Declared(to)) if self.compiled.names.kind(to) == Some(Kind::Func));
            let said = "a literal that starts a cast or a sum gets no hint (#993, 17), nor what a function that a generic is given takes";
            why = Some(if more || func || self.of_generic(self.called(*at)) { said } else { self.beside_an_error(*at)? });
        }
        why
    }

    /// Whether the name at a place is that of a function in a function.
    fn nested(&self, name: Option<usize>) -> bool {
        let Some(Thing::Declared(to)) = name.and_then(|at| self.compiled.names.thing(at as u32)) else { return false };
        let around = self.reading.ast.decls.iter().any(|decl| decl.span.start <= to && to < decl.span.end);
        let own = |item: &Decl| matches!(&item.kind, DeclKind::Func(FuncDecl { name: Some(name), .. }) if name.span.start == to);
        let top = self.reading.ast.decls.iter().any(|decl| match &decl.kind {
            DeclKind::Export { item, .. } => own(item),
            DeclKind::Import(_) => true,
            _ => own(decl),
        });
        around && !top && self.compiled.names.kind(to) == Some(Kind::Func)
    }

    /// Whether the function called is a generic, or one that it is given.
    fn of_generic(&self, name: Option<usize>) -> bool {
        let Some(Thing::Declared(to)) = name.and_then(|at| self.compiled.names.thing(at as u32)) else { return false };
        let mut found = self.compiled.names.kind(to) == Some(Kind::Param);
        self.reading.ast.every(&mut |part| {
            let Part::Decl(Decl { kind: DeclKind::Func(FuncDecl { name: Some(name), sig, .. }), .. }) = part else { return };
            found |= name.span.start == to && sig.params.iter().any(|param| param.comptime);
        });
        found
    }

    /// Whether the name at a place is the first that a `for` declares.
    fn looped(&self, at: usize) -> bool {
        let of_loop =
            |pair: &[Token]| pair[0].span.text(self.text) == "for" && (pair[1].span.start..pair[1].span.end).contains(&(at as u32));
        self.reading.tokens.windows(2).any(of_loop)
    }

    /// Whether a type has a parameter of a generic in it where the other has
    /// what an instance is given.
    fn generic(&self, ours: &str, theirs: &str) -> bool {
        let mut params = HashSet::new();
        self.reading.ast.every(&mut |part| {
            if let Part::Param(param @ Param { comptime: true, .. }) = part {
                params.extend(param.name().map(|name| name.text.as_str()));
            }
        });
        let words: Vec<&str> = lex(ours).iter().map(|token| token.span.text(ours)).collect();
        ours != theirs && words.iter().any(|word| params.contains(word))
    }

    fn known_help(&self, at: usize, ours: &Value, theirs: &Value) -> Option<&'static str> {
        if ours.is_null() {
            let declares = self.called(at).is_some_and(|name| self.word(name) == "func" || self.before(name) == Some("func"));
            return declares.then_some("the parentheses after `func f` are no call (#993, 15)");
        }
        // (the function called, before the parenthesis)
        let called = self.called(at);
        let name = called.map_or("", |at| self.word(at));
        let builtin =
            Builtin::named(name).is_some() && self.compiled.names.thing(called.unwrap_or_default() as u32) == Some(Thing::Builtin);
        if builtin && !self.declared(name).is_empty() {
            return Some("a builtin is called beside a variable of its name too (#993, 1)");
        }
        if theirs.is_null() && self.in_signature(at) {
            return Some("a generic of which there is no instance is not looked at there");
        }
        let label = |answer: &Value| answer["signatures"][0]["label"].as_str().unwrap_or_default().to_string();
        let (own, their) = (label(ours), label(theirs));
        let params = |answer: &Value| -> Vec<String> {
            let label: Vec<u16> = label(answer).encode_utf16().collect();
            let end = |param: &Value, end: usize| (param["label"][end].as_u64().unwrap_or_default() as usize).min(label.len());
            let all = answer["signatures"][0]["parameters"].as_array().into_iter().flatten();
            all.map(|param| String::from_utf16_lossy(&label[end(param, 0)..end(param, 1)])).collect()
        };
        // (the parameters that a value is given for, and how many of them
        // are before the one that is written)
        let value = |param: &&String| !param.starts_with("comptime ");
        let values = |answer: &Value| params(answer).iter().filter(value).cloned().collect::<Vec<_>>();
        let active = |answer: &Value| answer["activeParameter"].as_u64().unwrap_or_default() as usize;
        let before = |answer: &Value| params(answer).iter().take(active(answer)).filter(value).count();
        // (where a call writes the type of a generic by its name, that is
        // counted among the arguments there, and is none of the parameters)
        let last = params(theirs).len().saturating_sub(1);
        let counted = active(ours).min(last) == active(theirs) && own.contains("comptime ") && !their.contains("comptime ");
        let typed = params(ours).get(active(ours)).is_some_and(|param| !value(&param));
        if own.split('(').next() != Some(name) || !their.starts_with(&format!("{name}(")) {
            return None;
        }
        if self.before(at) == Some("(") && before(ours) == 0 && before(theirs) > 0 {
            return Some("the argument behind `..` is counted as the second there");
        }
        if before(ours) != before(theirs) && !typed && !counted {
            return None;
        }
        if builtin && self.for_any_type(&own, &their) {
            Some(ANY_TYPE)
        } else if own.contains("comptime ") && values(ours) == values(theirs) {
            Some("a type or a function that a call writes is in the signature of a generic")
        } else {
            // (the type of what a generic is given has no name in it)
            (own == their || self.writes(&own) || self.writes(&own[name.len()..])).then_some(AS_WRITTEN)
        }
    }

    /// Where the name before the parenthesis around a place starts.
    fn called(&self, at: usize) -> Option<usize> {
        let before: Vec<_> = self.reading.tokens.iter().take_while(|token| token.span.end as usize <= at).collect();
        let mut depth = 0;
        let open = before.iter().rposition(|token| {
            depth += (token.kind == Tok::P(P::RParen)) as i32 - (token.kind == Tok::P(P::LParen)) as i32;
            depth < 0
        })?;
        Some(before[open.checked_sub(1)?].span.start as usize)
    }

    /// Whether one line is the other with a `T` in the place of each type
    /// that the other names.
    fn for_any_type(&self, ours: &str, theirs: &str) -> bool {
        // (`view(T, p: []U)` takes a type, as `view((a: u8), p: []u8)` does)
        let names = |line: &str| {
            let mut depth = 0;
            let flat: String = line
                .chars()
                .filter(|c| {
                    depth += (*c == '(') as i32 - (*c == ')') as i32;
                    depth < 2 && *c != ')'
                })
                .collect();
            let params = flat.split(" -> ").next().unwrap_or_default().to_string();
            params.split(", ").map(|param| param.split_once(':').map(|(name, _)| name.trim().to_string())).collect::<Vec<_>>()
        };
        names(ours) == names(theirs) && ours.contains('T')
    }

    /// The types that the text names: whether each has a brand, and what it
    /// is.
    fn types(&self) -> HashMap<&str, (bool, &str)> {
        let mut types = HashMap::new();
        self.reading.ast.every(&mut |part| {
            if let Part::Decl(Decl { kind: DeclKind::Type(decl), .. }) = part {
                types.insert(decl.name.text.as_str(), (decl.brand, self.reading.ast.ty(decl.ty).span.text(self.text)));
            }
        });
        types
    }

    /// A type with the names in it written out, as deep as is asked, and the
    /// length it has where a brand indexes it.
    fn spelled(&self, ty: &str, deep: usize) -> String {
        let types = self.types();
        (0..deep).fold(ty.to_string(), |ty, _| {
            let (mut out, mut from) = (String::new(), 0);
            for token in lex(&ty) {
                let (word, span) = (token.span.text(&ty), token.span.start as usize..token.span.end as usize);
                let index = ty[..span.start].ends_with('[') && ty[span.end..].starts_with(']');
                let under =
                    types.get(word).map_or(word, |(brand, ty)| if *brand && index { ty.split('#').nth(1).unwrap_or_default() } else { ty });
                out += &ty[from..span.start];
                out += under;
                from = span.end;
            }
            out
        })
    }

    fn branded(&self, ty: &str) -> bool {
        let types = self.types();
        let brand = |ty: String| lex(&ty).iter().any(|token| types.get(token.span.text(&ty)).is_some_and(|(brand, _)| *brand));
        (0..3).any(|deep| brand(self.spelled(ty, deep)))
    }

    /// Whether two types are one, by the compiler: as they are, or with the
    /// names in them written out, which a brand is there.
    fn same_type(&self, one: &str, other: &str) -> bool {
        let same = |one: &str, other: &str| {
            let text = format!("{}\nfunc same_type(p: *mut {one}) -> *mut {other} => p\n", self.text);
            let (ast, behind) = (read(&text).ast, |span: Span| span.start as usize > self.text.len());
            // (what is no type does not read)
            let reads = ast.decls.last().is_some_and(|decl| behind(decl.span));
            let said = compile_tree(ast, &text, Options::default()).diagnostics;
            reads && !said.iter().any(|one| one.severity == Severity::Error && behind(one.span))
        };
        one == other || same(one, other) || same(&self.spelled(one, 3), &self.spelled(other, 3))
    }

    // ------------------------------------------------------------------ hover

    /// The same of what is shown of a name: a line of code, then notes and
    /// what a comment says.
    fn known_hover(&self, at: usize, ours: &Value, theirs: &Value) -> Option<&'static str> {
        // (a message writes a function's type as `func(x: u32)`)
        let written = |said: &str| said.replace("`func (", "`func(").replace(": func(", ": (");
        let shown = |answer: &Value| answer["contents"]["value"].as_str().map(written);
        let parts = |said: &str| {
            let mut lines = said.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with("```")).map(String::from);
            (lines.next().unwrap_or_default(), lines.collect::<Vec<_>>())
        };
        let (one, notes) = shown(ours).map(|said| parts(&said))?;
        let Some((other, more)) = shown(theirs).map(|said| parts(&said)) else {
            let label = self.words(at).nth(1) == Some(":") && !self.in_signature(at);
            return if label {
                Some("a field that a literal or a pattern names is shown with its type (#993, 13)")
            } else {
                self.left_out(vec![at])
            };
        };
        let line = self.known_line(at, &one, &other)?;
        // (their lines of what a generic is in each instance, and of a call)
        let instance = |line: &String| {
            ["- in ", "- and ", "calls ", "the call ", "nested in ", "captured from "].iter().any(|start| line.starts_with(start))
        };
        // (what a comment says that stands behind something)
        let behind = |line: &String| {
            let comment = |own: &str| own.starts_with("//") || own.starts_with("/*");
            !self.text.lines().any(|own| comment(own.trim_start()) && own.contains(line.as_str()))
        };
        let own = notes.iter().filter(|line| !more.contains(line)).collect::<Vec<_>>();
        let their = more.iter().filter(|line| !notes.contains(line)).collect::<Vec<_>>();
        if !own.iter().all(|line| instance(line)) || !their.iter().all(|line| instance(line) || behind(line)) {
            return None;
        }
        Some(match their.iter().all(|line| instance(line)) {
            _ if one != other => line,
            true if own.is_empty() && their.is_empty() => "a member is marked alone, and not what it is of",
            true => "what is the same in each instance, a type parameter and a method call are not told more of",
            false => "a comment behind the line above is no comment on a declaration (#993, 11)",
        })
    }

    /// The same of the line of code alone.
    fn known_line(&self, at: usize, one: &str, other: &str) -> Option<&'static str> {
        if one == other {
            return Some("");
        }
        let words = |line: &str| lex(line).iter().map(|token| token.span.text(line).to_string()).collect::<Vec<_>>();
        let (own, their) = (words(one), words(other));
        let same_name = own.get(1) == their.get(1);
        // What is behind the name: its type, and its value or its address
        let parts = |line: &str| {
            let (line, value) = line.split_once(" = ").map_or((line, None), |(line, value)| (line, Some(value.to_string())));
            (behind_colon(line).unwrap_or_default().to_string(), value)
        };
        let ((ty, value), (their_ty, their_value)) = (parts(one), parts(other));
        // (`u32#1025 or u32#4097`, in two instances)
        let ranged = unranged(&ty) == unranged(their_ty.split(" or ").next().unwrap_or_default());
        let generic = self.generic(&ty, &their_ty);
        // (a brand of an optional is one where it is known to be there, too)
        let named = self.same_type(&ty, &their_ty) || self.same_type(&ty, &format!("?{their_ty}"));
        let same_type = ranged || generic || named;
        // (and a number that the text gives no type is shown with none)
        let typed = !ty.is_empty() || !self.writes(&format!("def {} =", own.get(1).map_or("", |name| name)));
        let same_value = their_value.is_none() || number(&value) == number(&their_value);
        // (a path to it, and a value: `a[0].len: u32 = 3`)
        let kinds = ["builtin", "comptime", "data", "def", "enum", "func", "global", "inline", "input", "let", "type", "variant"];
        let alone = !own.first().is_some_and(|kind| kinds.contains(&kind.as_str()));
        let member = || {
            alone && (other.contains("...") || their.iter().any(|word| word.trim_matches('"').rsplit('.').next() == Some(self.word(at))))
        };
        Some(match own.first()?.as_str() {
            "data" if same_name && self.writes(&format!("data {}: {ty} =", own[1])) => AS_WRITTEN,
            "data" if same_name && same_type => "data is shown with its address, and not its size",
            "def" if same_name && same_type && value.is_none() && ty.starts_with('f') => "a float that a def computes is shown by its type",
            "def" if same_name && same_type && ty.starts_with(['*', '[']) => "a def that is an address is 0 there",
            "def" if same_name && same_value && (same_type || !typed) => "a def is shown with its value, and a type where it has one",
            "builtin" if same_name && self.for_any_type(one, other) => ANY_TYPE,
            "builtin" if other.starts_with('"') => "a cast is shown at the name that it starts with",
            "enum" | "func" | "type" | "inline" if self.writes(one) => AS_WRITTEN,
            "let" | "input" if same_name && ranged && ty.contains('#') => KNOWN_OF_IT,
            "let" if same_name && ranged && self.looped(at) => GONE_OVER,
            "let" | "input" if same_name && their_ty.strip_prefix('?') == Some(&ty) => KNOWN_OF_IT,
            "let" | "input" if same_name && generic => AS_WRITTEN,
            "let" | "input" if same_name && !ty.is_empty() && self.generic(&their_ty, &ty) => {
                "a number in a type is shown as what it is for every number that is given"
            }
            "let" | "input" | "global" if same_name && named => NAMED_TYPE,
            // (`[0; v.len]`: `v: u32`)
            "data" | "global" | "input" if own.get(1) == their.first() && other.ends_with(": u32") => {
                "a name in how often a fill repeats is none there (#993, 4)"
            }
            _ if same_type && member() => "a member is shown by its name",
            _ if member() && their_ty.strip_prefix('*').is_some_and(|to| to.trim_start_matches("mut ") == ty) => {
                "a member that `&` takes the address of is shown as what it is"
            }
            // (`xs.u8`, and the type)
            _ if !one.contains(':') && member() => "the type that memory is seen as is shown as a type",
            _ => return None,
        })
    }

    /// The same of what is shown of a value that no name stands for: `3: u8`,
    /// or a type alone.
    fn known_unnamed(&self, at: usize, ours: &Value, theirs: &Value) -> Option<&'static str> {
        let line = |answer: &Value| answer["contents"]["value"].as_str().and_then(|said| said.lines().nth(1)).map(String::from);
        // (behind the last colon that is in no parentheses, and with no range,
        // address or number behind it)
        let ty = |said: String| unranged(behind_colon(&said).unwrap_or(&said).split(" = ").next().unwrap_or_default());
        let place = |answer: &Value, end: &str| (answer["range"][end]["line"].as_u64(), answer["range"][end]["character"].as_u64());
        let (starts, ends) = (place(theirs, "start") <= place(ours, "start"), place(ours, "end") <= place(theirs, "end"));
        let part = ours["range"] != theirs["range"] && starts && ends;
        // (an element is told at its `]`)
        let index = place(ours, "end") == place(theirs, "start");
        // (or at the `[` of a literal that it starts with)
        let element = ours["range"] != theirs["range"] && place(ours, "start") == place(theirs, "start") && !ends;
        let instances = ours["contents"]["value"].as_str().unwrap_or_default().lines().filter(|line| line.starts_with("- in "));
        let in_instances = instances.map(String::from).collect::<Vec<_>>();
        let Some(theirs) = line(theirs).map(ty) else {
            return Some("a literal, an element or what an address points to is not shown there (#993, 14)");
        };
        // (`[:[2] 1 | 2`, and what is computed from the literal)
        let numbers = theirs.rsplit(['(', ' ']).any(|one| one.trim_end_matches([',', ')']).parse::<f64>().is_ok());
        let Some(ours) = line(ours).map(ty) else {
            return numbers.then_some("the number of a def, and a part that nothing reads, has no type");
        };
        let elements = |address: &str, array: &str| {
            let kinds = ["*mut ", "*[!]", "*", "[]mut ", "[]", "[*]mut ", "[*]", ""];
            let inner = |ty: &str| ty.split_once(']').map(|(_, elem)| elem.to_string());
            let address = address.trim_start_matches('?');
            kinds.iter().filter_map(|kind| address.strip_prefix(kind)).any(|to| to == array || Some(to.to_string()) == inner(array))
        };
        let number = |ty: &str| Some((ty.chars().next()?, ty.get(1..)?.parse::<u32>().ok()?));
        let slice = theirs
            .split_once(']')
            .is_some_and(|(_, elem)| theirs.starts_with("*[") && ours.trim_start_matches("[]").trim_start_matches("mut ") == elem);
        let widened = slice
            || matches!((number(&theirs), number(&ours)), (Some((one, narrow)), Some((other, wide))) if one == other && narrow < wide);
        if ours == theirs {
            Some(LITERAL_WRITTEN)
        } else if self.generic(&ours, &theirs) {
            Some(IN_A_GENERIC)
        } else if in_instances.iter().any(|line| line.ends_with(&format!("`{theirs}`"))) {
            Some(DECIDED)
        } else if numbers {
            Some("a number that nothing gives a type is shown there by what it may be")
        } else if elements(&theirs, &ours) {
            Some("the literal of an array is shown as the array, and not as the address it is laid out at")
        } else if self.words(at).nth(1).is_some_and(|word| word.starts_with('"')) && ours.ends_with("]u8") {
            Some("strings that a place takes as bytes, one behind the other, are shown as those")
        } else if ours.contains(char::is_uppercase) || widened {
            Some("a literal is shown with the type of its place, by the name that has")
        } else if part {
            Some("a part of an element or a literal is shown, and not all of it")
        } else if element {
            Some("an element is shown at its `]`, and not at the `[` of a literal before it")
        } else if index {
            Some("an element that nothing gives a type is not shown, and its index is")
        } else {
            None
        }
    }
}

/// A number that is written in one of several ways.
fn number(value: &Option<String>) -> Option<String> {
    let value = value.as_ref()?;
    Some(value.parse::<f64>().map_or(value.clone(), |number| number.to_string()))
}

/// A type without the ranges in it: `#4`, `#n` and `#(n + 1)`.
fn unranged(ty: &str) -> String {
    let mut parts = ty.split('#');
    let first = parts.next().unwrap_or_default().to_string();
    parts.fold(first, |ty, part| {
        let mut depth = 0;
        let bound = |c: char| {
            depth += (c == '(') as i32 - (c == ')') as i32;
            depth > 0 || c == ')' && depth == 0 || c.is_ascii_alphanumeric() || c == '_'
        };
        ty + part.trim_start_matches(bound)
    })
}

/// What is behind the last colon of a line that is in no parentheses.
fn behind_colon(line: &str) -> Option<&str> {
    let mut depth = 0;
    let colon = line.char_indices().rev().find(|(_, c)| {
        depth += [')', ']'].contains(c) as i32 - ['(', '['].contains(c) as i32;
        *c == ':' && depth <= 0
    });
    colon.map(|(at, _)| line[at + 1..].trim())
}

/// `spec --ask ANSWERS.jsonl [--known]`: where the two servers answer in two
/// ways, but for what is known to differ, and how often that is met; with
/// `--known` each of those too, and with `--all` every answer. It fails on any other difference.
pub fn main(args: &[String]) {
    let file = std::fs::File::open(&args[0]).unwrap_or_else(|e| panic!("{}: {e}", args[0]));
    let shown = |flag: &str| args.iter().any(|arg| arg == flag);
    let (show_known, show_all) = (shown("--known"), shown("--all"));
    let mut reasons: BTreeMap<&str, usize> = BTreeMap::new();
    // By method: how many were asked, answered alike, and in another way
    let mut counts: BTreeMap<String, [usize; 3]> = BTreeMap::new();
    for row in BufReader::new(file).lines() {
        let row: Value = serde_json::from_str(&row.expect("a line")).expect("a row of the oracle");
        let text = |key: &str| row[key].as_str().unwrap_or_default();
        let list = |key: &str| row[key].as_array().cloned().unwrap_or_default();
        let mut opened = Opened::new(text("uri"), &row["text"]);
        let mut asked = None;
        for (ask, theirs) in list("asks").iter().zip(list("answers")) {
            let method = ask["method"].as_str().unwrap_or_default();
            let ours = opened.ask(method, &ask["params"]);
            let shown = |answer: &Value| match answer.get("error") {
                // (no name has a -)
                Some(error) => json!(error.get("message").unwrap_or(error).as_str().map(|said| said.replace(", _ and -", " and _"))),
                None if method.ends_with("Calls") && answer["result"].is_null() => json!([]),
                None => plain(&answer["result"]),
            };
            let (ours, theirs) = (shown(&ours), shown(&theirs));
            let count = counts.entry(method.to_string()).or_default();
            count[0] += 1;
            if show_all {
                println!("{method} {}\n  - {theirs}\n  + {ours}", ask["params"]);
            }
            if ours == theirs {
                count[1] += 1;
                continue;
            }
            let asked = asked.get_or_insert_with(|| Asked::of(text("text")));
            let why = asked.known(ask, &ours, &theirs).or(row["known_bug"].is_string().then_some("a program of a known bug"));
            match why {
                Some(why) => *reasons.entry(why).or_default() += 1,
                None => count[2] += 1,
            }
            if !show_all && (why.is_none() || show_known) {
                println!("{} {method} {}: {}\n  - {theirs}\n  + {ours}", text("id"), ask["params"], why.unwrap_or("OTHER"));
            }
        }
    }
    for (why, count) in &reasons {
        println!("{count} known: {why}");
    }
    for (method, [asked, same, other]) in &counts {
        println!("{method}: asked {asked}, the same {same}, known {}, other {other}", asked - same - other);
    }
    if counts.is_empty() || counts.values().any(|[_, _, other]| *other > 0) {
        std::process::exit(1);
    }
}
