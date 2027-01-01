//! The Rust language server beside the released one, on every program of the
//! repository, opened and then edited (`spec --lsp-cases`,
//! `spec --lsp ORACLE.jsonl`).

use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, BufReader};

use encantis_core::diag::{Diagnostic, Severity};
use encantis_core::span::{LineIndex, Span};
use encantis_core::syntax::ast::{Ast, DataDecl, Decl, DeclKind, Expr, ImportKind, Stmt, StmtKind};
use encantis_core::syntax::lexer::{lex, lex_noting, Tok};
use encantis_core::syntax::walk::Part;
use encantis_core::syntax::{parse, read};
use encantis_core::{compile, Options};
use encantis_lsp::Server;
use serde_json::{json, Value};

use crate::format_diff::programs;
use crate::fuzz::rng::Rng;
use crate::spec::{hash, repo_root};
use crate::split::declared;

/// What is written into a text at a place, as somebody who writes would, or
/// as somebody who is not done.
const WRITTEN: [&str; 18] =
    ["(", ")", "{", "}", "[", "\"", "'", ",", " = ", "let x = ", "\n", "\r\n", "// ", "/*", "*/", "func f() {\n", "é", "\u{1f600}"];

/// One change of a text: the range of it, in bytes, and what stands there
/// instead.
fn change(text: &str, before: &str, rng: &mut Rng) -> (usize, usize, String) {
    let tokens = lex(text);
    let token = rng.pick(&tokens).span;
    let (start, end) = (token.start as usize, token.end as usize);
    let line = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let next = text[start..].find('\n').map_or(text.len(), |at| start + at + 1);
    match rng.weighted(&[3, 4, 2, 1, 1, 3, 3]) {
        // A token is taken out, and a text is written before one
        0 => (start, end, String::new()),
        1 => (start, start, rng.pick(&WRITTEN).to_string()),
        // A line is taken out, or written once more
        2 => (line, next, String::new()),
        3 => (line, line, text[line..next].to_string()),
        // The rest is gone
        4 => (start, text.len(), String::new()),
        // What was done is undone
        5 => {
            let same = text.bytes().zip(before.bytes()).take_while(|(a, b)| a == b).count();
            let same = (0..=same).rev().find(|&at| text.is_char_boundary(at) && before.is_char_boundary(at)).unwrap_or(0);
            (same, text.len(), before[same..].to_string())
        }
        // A word of the text stands before another
        _ => {
            let word = rng.pick(&tokens).span;
            (start, start, format!("{} ", &text[word.start as usize..word.end as usize]))
        }
    }
}

/// Changes a text, and gives what an editor sends of it. (It sends several at
/// once too, each made to what the ones before it left.) `before` is what the
/// text was before the last ones.
pub(crate) fn changes(text: &mut String, before: &str, rng: &mut Rng) -> Value {
    let mut changes = Vec::new();
    for _ in 0..if rng.chance(20) { 2 } else { 1 } {
        let (start, end, new) = change(text, before, rng);
        changes.push(json!({ "range": { "start": position(text, start), "end": position(text, end) }, "text": new }));
        text.replace_range(start..end, &new);
    }
    changes.into()
}

/// A place in a text as a client names it.
pub(crate) fn position(text: &str, offset: usize) -> Value {
    let line = text[..offset].rfind('\n').map_or(0, |at| at + 1);
    let lines = text[..offset].matches('\n').count();
    json!({ "line": lines, "character": text[line..offset].encode_utf16().count() })
}

/// `spec --lsp-cases [--seed S] [--edits N]`: every program as a document
/// that is opened and then edited N times (3), as JSON lines for
/// `lsp-oracle.ts`.
pub fn cases(args: &[String]) {
    let number = |flag: &str, default: u64| {
        let at = args.iter().position(|arg| arg == flag);
        at.and_then(|at| args.get(at + 1)?.parse().ok()).unwrap_or(default)
    };
    let (seed, edits) = (number("--seed", 1), number("--edits", 3));
    let root = repo_root();
    for program in programs(&root) {
        // (a program keeps its edits, whatever is written before it)
        let mut rng = Rng::of(seed, hash(program.source.bytes()));
        let mut text = program.source.clone();
        let mut before = text.clone();
        let mut steps = vec![json!({ "changes": [{ "text": text }], "text": text })];
        for _ in 0..edits {
            let was = text.clone();
            let changes = changes(&mut text, &before, &mut rng);
            before = was;
            steps.push(json!({ "changes": changes, "text": text }));
        }
        let file = program.id.split(':').next().unwrap_or_default();
        println!(
            "{}",
            json!({ "id": program.id, "uri": format!("file://{}/{file}", root.display()), "known_bug": program.known_bug, "steps": steps })
        );
    }
}

/// The Rust server with one document.
pub(crate) struct Opened {
    server: Server,
    uri: String,
}

impl Opened {
    pub(crate) fn new(uri: &str, text: &Value) -> Opened {
        Opened::speaking("utf-16", uri, text)
    }

    /// The places in a line counted as a client asks for.
    pub(crate) fn speaking(encoding: &str, uri: &str, text: &Value) -> Opened {
        let mut server = Server::new();
        let capabilities = json!({ "general": { "positionEncodings": [encoding] } });
        server.handle(json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "capabilities": capabilities } }));
        let document = json!({ "uri": uri, "languageId": "encantis", "version": 0, "text": text });
        server.handle(json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": document } }));
        Opened { server, uri: uri.to_string() }
    }

    pub(crate) fn change(&mut self, version: usize, changes: &Value) {
        let params = json!({ "textDocument": { "uri": self.uri, "version": version }, "contentChanges": changes });
        self.server.handle(json!({ "jsonrpc": "2.0", "method": "textDocument/didChange", "params": params }));
    }

    /// What it sends back for a request about the document.
    pub(crate) fn ask(&mut self, method: &str, more: &Value) -> Value {
        let mut params = json!({ "textDocument": { "uri": self.uri } });
        params.as_object_mut().expect("params").extend(more.as_object().cloned().unwrap_or_default());
        let of = if method.ends_with("Calls") { "callHierarchy" } else { "textDocument" };
        let method = format!("{of}/{method}");
        let mut sent = self.server.handle(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }));
        // (it asks for the files that the document imports: there is none)
        while sent.first().is_some_and(|one| one["method"].is_string()) {
            let none = |asked: Value| json!({ "jsonrpc": "2.0", "id": asked["id"], "result": null });
            sent = sent.into_iter().flat_map(|asked| self.server.handle(none(asked))).collect();
        }
        sent.into_iter().next().unwrap_or_default()
    }

    /// What it answers of the text as it is now.
    pub(crate) fn answers(&mut self) -> Value {
        let diagnostics = self.server.idle().map(|sent| sent["params"]["diagnostics"].clone());
        let mut ask = |method: &str| self.ask(method, &Value::Null)["result"].take();
        json!({
            "diagnostics": diagnostics,
            "symbols": ask("documentSymbol"),
            "tokens": ask("semanticTokens/full"),
            "links": ask("documentLink"),
            "formatting": ask("formatting"),
            "folding": ask("foldingRange"),
        })
    }
}

// --------------------------------------------------- what is known to differ

/// Why the two servers differ somewhere, where that is known
/// (docs/design/rust-compiler.md, "The language server"), and what shows it.
type Difference = (Option<&'static str>, String);

/// Why the released compiler says an error that is not said here, where what
/// it follows from is not said by both: what that one says here, what the
/// error says, and the reason.
const FOLLOWS: &[(&str, &[&str], &str)] = &[
    ("", &[" a wasm module can "], "how much data a module holds is asked once the program checks"),
    (
        "elements have different types",
        &["cannot assign ", " fields, got ", "' not found in ", "out of bounds for ", " doesn't fit "],
        "elements of different types are no array",
    ),
    ("array elements must agree", &[": cannot assign ["], "elements of different types are no array"),
    ("?? requires an optional", &[" to [0]i32"], EMPTY_INDEX),
    ("out of bounds for [0]int()", &["int()", "cannot assign ["], EMPTY_INDEX),
    ("unknown identifier ", &COUNTS, COUNTED),
];
const FOLLOWS_BOTH: &str = "what is said after a mistake that both say, in its declaration or in one that names that";
const ONE_CELL: &str = "a literal after `mut` is one cell";
const MORE_DIGITS: &str = "the digits after a tuple index are read as more of it there";
const COUNTS: [&str; 2] = [" argument, got ", " arguments, got "];
const COUNTED: &str = "the arguments of a method are counted there, whatever its receiver is";
const AS_ONE: &str = "an array is refused as one, and not each of its elements";
const EMPTY_INDEX: &str = "an empty index is no index (#968)";

const UNNAMED: &str = "a name imported alone is what the other file says it is";
const NO_TYPE: &str = "what has no type is shown as itself, and not as i32";
const SECOND_MUT: &str = "a mut before no literal, which the released parser takes (#879)";
const CELL: &str = "a cell is shown as one that is written";
const AS_WRITTEN: &str = "a data has the type that is written for it";
const A_FIELD: &str = "an array has its len, whatever its elements are";
const LITERALS: &str = "an array literal for a `*[]T` waits for the rework of literals";
const WRITABLE: &str = "` would be a writable cell, which only `data` declares";

/// What each of the two answers of a text, by one request.
struct Answers<'a> {
    text: &'a str,
    /// Whether the program it was made from is a known bug's
    known_bug: bool,
    parses: bool,
    ours: &'a Value,
    theirs: &'a Value,
}

fn list<'a>(answers: &'a Value, key: &str) -> &'a [Value] {
    list_of(&answers[key])
}

fn list_of(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// A difference and why, where the two are not the same.
fn differ(out: &mut Vec<Difference>, why: Option<&'static str>, ours: &Value, theirs: &Value) {
    if ours != theirs {
        out.push((why, format!("  - {theirs}\n  + {ours}")));
    }
}

/// The offset of a place, in a text of lines that end at `\n`.
pub(crate) fn offset(text: &str, place: &Value) -> usize {
    let number = |name: &str| place[name].as_u64().unwrap_or(0) as usize;
    let line: usize = text.split_inclusive('\n').take(number("line")).map(str::len).sum();
    let mut units = 0;
    let before = text[line..].chars().take_while(|c| {
        units += c.len_utf16();
        units <= number("character")
    });
    line + before.map(char::len_utf8).sum::<usize>()
}

/// The words a text is made of.
fn words(text: &str) -> Vec<&str> {
    lex(text).iter().map(|token| token.span.text(text)).filter(|word| !word.is_empty()).collect()
}

/// Whether a place is in a generic function.
pub fn in_generic(ast: &Ast, at: u32) -> bool {
    let mut found = false;
    ast.every(&mut |part| {
        let Part::Decl(Decl { kind: DeclKind::Func(func), span }) = part else { return };
        found |= func.sig.params.iter().any(|param| param.comptime) && (span.start..span.end).contains(&at);
    });
    found
}

impl Answers<'_> {
    /// Whether one of the two takes a text that the other refuses.
    fn refused_by_one(&self) -> bool {
        let refused = |by: &Value| list(by, "diagnostics").iter().any(|one| one["severity"] == 1);
        refused(self.ours) != refused(self.theirs)
    }

    fn diagnostics(&self) -> Vec<Difference> {
        let mut out = Vec::new();
        let (ours, theirs) = (list(self.ours, "diagnostics"), list(self.theirs, "diagnostics"));
        let said = |all: &[Value], severity: u64| -> Value {
            all.iter().filter(|one| one["severity"] == severity).map(|one| json!([one["range"]["start"], one["message"]])).collect()
        };
        // The server says what the compiler says
        let lines = LineIndex::new(self.text);
        let compiled = compile(self.text, Options { tests: true, ..Options::default() }).diagnostics;
        let of = |severity: Severity| -> Vec<&Diagnostic> { compiled.iter().filter(|one| one.severity == severity).collect() };
        let (errors, unsupported) = (of(Severity::Error), of(Severity::Unsupported));
        let shown = if unsupported.is_empty() { errors } else { unsupported };
        let place = |one: &Diagnostic| {
            let (line, _) = lines.line_col(self.text, one.span.start);
            let before = &self.text[..one.span.start as usize];
            let character = before.rsplit('\n').next().unwrap_or("").encode_utf16().count();
            json!([{ "line": line - 1, "character": character }, one.message])
        };
        let severity = if ours.iter().any(|one| one["severity"] == 3) { 3 } else { 1 };
        differ(&mut out, None, &said(ours, severity), &shown.into_iter().map(place).collect());

        if severity == 3 {
            out.push((Some("not supported by the new compiler yet"), String::new()));
        } else if !self.parses {
            let same = ours[0]["range"]["start"] == theirs[0]["range"]["start"];
            let listed = theirs[0]["message"].as_str().is_some_and(|message| message.starts_with("Line "));
            let second = ours[0]["message"].as_str().is_some_and(|message| message.starts_with("mut goes before"));
            let why = if ours[0]["message"].as_str().is_some_and(|message| message.ends_with(" needs a type or a value")) {
                Some("that a name has no value is not said there where a comment is behind it")
            } else if self.spaced() {
                Some(MORE_DIGITS)
            } else if second {
                Some(SECOND_MUT)
            } else if listed && theirs[0]["message"].as_str().is_some_and(|message| message.ends_with("expected not \"=\"")) {
                Some("where a second = stands is where it is")
            } else {
                (same && listed).then_some("the parser generator's list of what it expected")
            };
            differ(&mut out, why, &said(ours, 1), &said(theirs, 1));
            differ(&mut out, Some("a syntax error covers the word it is at"), &ours[0]["range"], &theirs[0]["range"]);
        } else {
            out.extend(self.errors(list_of(&said(ours, 1)), list_of(&said(theirs, 1))));
            let placed = |all: &[Value]| -> Vec<Value> {
                let mut all = all.to_vec();
                all.sort_by_key(|one| (offset(self.text, &one["range"]["start"]), one["message"].to_string()));
                all
            };
            let (ours, theirs) = (placed(ours), placed(theirs));
            out.extend(self.warnings(list_of(&said(&ours, 2)), list_of(&said(&theirs, 2)), list_of(&said(&theirs, 1))));
            if out.is_empty() {
                let bare = |all: &[Value]| -> Vec<Value> { all.iter().map(|one| json!([one["range"], one["message"]])).collect() };
                let why = (bare(&ours) == bare(&theirs)).then_some("the first place that asks for a generic type is the first in the file");
                differ(&mut out, why, &ours.into(), &theirs.into());
            }
        }
        out
    }

    /// The same of each warning that one of them gives alone.
    fn warnings(&self, ours: &[Value], theirs: &[Value], errors: &[Value]) -> Vec<Difference> {
        let mistakes: Vec<usize> = errors.iter().map(|one| offset(self.text, &one[0])).collect();
        let message = |one: &Value| one[1].as_str().unwrap_or_default().to_string();
        let unused = |one: &Value| !errors.is_empty() && message(one).ends_with("' is never used");
        // (`…, in pick(T = u8)`, for each instance)
        let of_instance = |one: &Value, all: &Value| one[0] == all[0] && message(one).starts_with(&format!("{}, in ", message(all)));
        let why = |one: &Value, here: bool| {
            let instances =
                if here { theirs.iter().any(|other| of_instance(other, one)) } else { ours.iter().any(|all| of_instance(one, all)) };
            let at = offset(self.text, &one[0]);
            if unused(one) {
                Some("beside an error, another name is taken to be used")
            } else if instances || here && in_generic(&read(self.text).ast, at as u32) {
                Some("a warning in a generic is said once, where it is declared (#975)")
            } else {
                (!here && self.follows(at, &mistakes)).then_some("what is refused has warnings there")
            }
        };
        let mut out = Vec::new();
        for one in ours.iter().filter(|one| !theirs.contains(one)) {
            differ(&mut out, why(one, true), &json!([one]), &json!([]));
        }
        for one in theirs.iter().filter(|one| !ours.contains(one)) {
            differ(&mut out, why(one, false), &json!([]), &json!([one]));
        }
        if out.is_empty() {
            differ(&mut out, None, &ours.into(), &theirs.into());
        }
        out
    }

    /// Whether digits stand behind a tuple index: `p.0 7`.
    fn spaced(&self) -> bool {
        self.text.match_indices(|c: char| c.is_whitespace()).any(|(i, _)| {
            self.text[..i].ends_with(char::is_numeric)
                && self.text[..i].trim_end_matches(char::is_numeric).ends_with('.')
                && self.text[i..].trim_start().starts_with(char::is_numeric)
        })
    }

    /// Each error that one of them says alone, of a text that parses. (An
    /// editor shows them by place, whatever their order.)
    fn errors<'a>(&self, ours: &'a [Value], theirs: &'a [Value]) -> Vec<Difference> {
        let mut out = Vec::new();
        let place = |one: &Value| offset(self.text, &one[0]);
        let message = |one: &'a Value| one[1].as_str().unwrap_or_default();
        let mut mistakes: Vec<usize> = ours.iter().filter(|one| theirs.contains(one)).map(place).collect();
        let mut left: Vec<&Value> = theirs.iter().filter(|one| !ours.contains(one)).collect();
        let (mut alone, mut otherwise) = (Vec::new(), Vec::new());
        for one in ours.iter().filter(|one| !theirs.contains(one)) {
            let Some(at) = left.iter().position(|other| other[0] == one[0]) else {
                alone.push(one);
                continue;
            };
            let other = left.remove(at);
            let why = self.said_otherwise(one, other);
            mistakes.extend(why.map(|_| place(one)));
            otherwise.push((one, other, why));
        }
        let follows = |one: &Value| self.follows(place(one), &mistakes).then_some(FOLLOWS_BOTH);
        for (one, other, why) in otherwise {
            differ(&mut out, why.or_else(|| follows(one)).or(self.known_bug()), &json!([one]), &json!([other]));
        }
        for one in alone {
            let why = follows(one).or_else(|| match one {
                _ if left.iter().any(|other| other[1] == one[1]) => Some(AS_ONE),
                _ if message(one).starts_with("unknown identifier ")
                    && left.iter().any(|other| COUNTS.iter().any(|count| message(other).contains(count))) =>
                {
                    Some(COUNTED)
                }
                _ => self.said_alone(place(one), message(one)),
            });
            differ(&mut out, why.or(self.known_bug()), &json!([one]), &json!([]));
        }
        let own: Vec<&str> = ours.iter().map(message).collect();
        for one in left {
            let why = follows(one).or_else(|| self.said_there(message(one), &own));
            differ(&mut out, why.or(self.known_bug()), &json!([]), &json!([one]));
        }
        out
    }

    /// Whether what is said at a place may follow from a mistake that both
    /// say: one before the end of the statement or the value it is in, in
    /// its declaration, or one in a declaration that this one reaches by the
    /// names in it. (So a text that one of them takes is never said to.)
    fn follows(&self, at: usize, mistakes: &[usize]) -> bool {
        let holds = |span: Span, at: usize| (span.start as usize..span.end as usize).contains(&at);
        let ast = read(self.text).ast;
        let Some(home) = ast.decls.iter().find(|decl| holds(decl.span, at)) else { return false };
        let mut around = None;
        ast.all_of(Part::Decl(home), &mut |part| match part {
            Part::Stmt(Stmt { span, .. }) | Part::Expr(Expr { span, .. }) if holds(*span, at) => around = around.or(Some(*span)),
            _ => {}
        });
        let end = around.unwrap_or(home.span).end;
        let mut named: Vec<(usize, &str)> = Vec::new();
        for symbol in list(self.ours, "symbols") {
            let inner = [2, 10].iter().any(|kind| symbol["kind"] == *kind).then(|| list(symbol, "children"));
            let names = [symbol].into_iter().chain(inner.into_iter().flatten());
            named.extend(names.filter_map(|one| Some((offset(self.text, &symbol["range"]["start"]), one["name"].as_str()?))));
        }
        let mut reached = vec![home.span];
        let mut i = 0;
        while let Some(&decl) = reached.get(i) {
            let words = words(decl.text(self.text));
            for (at, _) in named.iter().filter(|(_, name)| words.contains(name)) {
                let other = ast.decls.iter().map(|decl| decl.span).find(|span| holds(*span, *at));
                reached.extend(other.filter(|other| !reached.contains(other)));
            }
            i += 1;
        }
        let of =
            |mistake: usize| holds(home.span, mistake) && mistake < end as usize || reached[1..].iter().any(|&decl| holds(decl, mistake));
        mistakes.iter().any(|&mistake| of(mistake))
    }

    fn known_bug(&self) -> Option<&'static str> {
        self.known_bug.then_some("a program of a known bug")
    }

    /// Why an error is said in two ways at one place.
    fn said_otherwise(&self, ours: &Value, theirs: &Value) -> Option<&'static str> {
        let (own, their) = (ours[1].as_str()?, theirs[1].as_str()?);
        // (`*int(7)` and `*i32`)
        let typed = |message: &str| {
            let mut out = String::new();
            let mut rest = message;
            while let Some((at, kind)) = ["int(", "float("].iter().filter_map(|kind| Some((rest.find(kind)?, *kind))).min() {
                out += &rest[..at];
                out += if kind == "int(" { "i32" } else { "f64" };
                rest = rest[at..].split_once(')').map_or("", |(_, rest)| rest);
            }
            out + rest
        };
        // (`*[3]u64#102` and `*[3]u64`)
        let unranged = |message: &str| {
            let mut parts = message.split('#');
            let first = parts.next().unwrap_or_default().to_string();
            parts.fold(first, |out, part| out + part.trim_start_matches(char::is_numeric))
        };
        fn first(message: &str) -> Option<&str> {
            Some(message.split_once("(first declared at ")?.0)
        }
        if own.contains("may be unassigned here") && their.ends_with("assign the whole variable before writing a part") {
            Some("a write through an address reads the variable that holds it")
        } else if their.starts_with("argument ") && their.split_once(": ").is_some_and(|(_, rest)| rest == own) {
            Some("a part of an argument is refused as itself")
        } else if their.split_once(" — did you mean '").is_some_and(|(rest, _)| rest == own) {
            Some("a guess that would not do is not made")
        } else if own.starts_with("elements have different types: ")
            && own.rsplit_once(" (").map(|(said, _)| said) == their.rsplit_once(" (").map(|(said, _)| said)
        {
            Some("a cast is advised where one would do")
        } else if own.ends_with(" expects 3 fields, got 4") && own == their.replacen("#4294967296", "", 1) {
            Some("a literal is shown with the type of its place")
        } else if own.ends_with("': it is not a variable") && their.starts_with("no field '") {
            Some("what is no variable is not written, whatever its fields are")
        } else if first(own).is_some() && first(own) == first(their) {
            Some("the first declaration of a name is said to be where that one is")
        } else if own == "cannot infer element type of empty array literal" {
            Some(EMPTY_INDEX)
        } else if own.contains(WRITABLE) && their.contains(WRITABLE) {
            Some("the data that is advised is one that checks")
        } else if own.contains("cannot assign [") && their.contains("is laid out at compile time") {
            Some(LITERALS)
        } else if own.starts_with("unknown identifier ") && their.starts_with("view expects a type first") {
            Some("a view of what is unknown is a call of that")
        } else if own.replacen("*mut ", "*", 1) == their {
            Some(CELL)
        } else if own == their.replacen("*mut ", "*", 1) {
            Some(AS_WRITTEN)
        } else if own.ends_with("is a function, which has no run-time value yet") {
            Some("a function is no operand, whatever the other one is")
        } else if own.contains("is assigned on line ") && their.contains("is assigned on line ") {
            Some("a place that is written on two lines is where it starts")
        } else if own.starts_with("a literal is laid out in memory only where") && their.starts_with("a literal is laid out in memory") {
            Some("a def is written out as its value, also one that is refused")
        } else if own.starts_with("cannot call non-function type: ") {
            Some(A_FIELD)
        } else if own.split_once(": ").is_some_and(|(_, rest)| rest == their) {
            Some("a part of a slice is said with the argument it is in")
        } else if own.contains(" is a codepoint, not a string") && their.contains(" is bytes in memory, not a character") {
            Some("beside a string it is the quoted character that is named")
        } else if own.contains(": an address needs an explicit cast") && their.contains(": a plain pointer is never 0") {
            Some("a number that is 0 in its low 32 bits is not 0")
        } else if own == format!("cannot assign () to *{}", their.strip_prefix("cannot assign () to ").unwrap_or_default()) {
            Some(ONE_CELL)
        } else if self.shown_itself(own, their) {
            Some(NO_TYPE)
        } else if unranged(own) == unranged(their) {
            Some("the address of an array literal is shown with the range of its elements, or without")
        } else {
            // (`*[1]int(2)` and `*[1]u8`)
            let open = own.contains("int(") && self.shown_itself(&typed(own).replace("i32", "?"), their);
            (open || typed(own) == typed(their)).then_some("the address of a literal is shown with the type it has by default")
        }
    }

    /// Whether two messages are the same but where theirs shows an `i32` for
    /// a none, a function or what is refused, or any type for a `?`.
    fn shown_itself(&self, ours: &str, theirs: &str) -> bool {
        if let Some((start, rest)) = ours.split_once('?') {
            let (between, end) = rest.rsplit_once('?').unwrap_or(("", rest));
            let shown = theirs.strip_prefix(start).and_then(|shown| shown.strip_suffix(end));
            if shown.is_some_and(|shown| between.split('?').try_fold(shown, |shown, part| Some(shown.split_once(part)?.1)).is_some()) {
                return true;
            }
        }
        let words = |message: &str| message.split([' ', ',', '(', ')', ']']).map(String::from).collect::<Vec<_>>();
        let (ours, theirs) = (words(ours), words(theirs));
        let untyped = |word: &str| ["none", "?"].contains(&word) || self.text.contains(&format!("func {word}("));
        ours.len() == theirs.len() && ours.iter().zip(&theirs).all(|(own, their)| own == their || their == "i32" && untyped(own))
    }

    /// Why an error is said here alone.
    fn said_alone(&self, at: usize, message: &str) -> Option<&'static str> {
        let holds = |span: Span, at: usize| (span.start as usize..span.end as usize).contains(&at);
        let ast = parse(self.text).ok()?;
        let mut why = if message.starts_with("the data takes at least ") {
            Some("how much memory the data takes is said before it is laid out")
        } else if message.starts_with("pointers and slices need at least 1 page") {
            Some("that a memory has no page is said beside any other error")
        } else if message.starts_with("elements have different types: ") {
            Some("elements of different types are no array, whatever its place is")
        } else if ["(?", ", ?", ": ?", "]?"].iter().any(|part| message.contains(part)) {
            Some("a literal with a refused part is held to its place by the others")
        } else {
            None
        };
        for decl in &ast.decls {
            // `data t: *[2]u8 = mut [1, 2]`
            if let DeclKind::Data(DataDecl { ty: Some(ty), value, .. }) = &decl.kind {
                let ty = ast.ty(*ty).span.text(self.text);
                let writes = [" to *mut ", " to []mut ", " through const "].iter().any(|part| message.contains(part));
                if ast.expr(*value).span.text(self.text).starts_with("mut") {
                    why = why.or((!ty.contains("mut") && writes).then_some(AS_WRITTEN));
                    why = why.or((ty.starts_with("*mut *") && holds(decl.span, at)).then_some(ONE_CELL));
                }
            }
        }
        ast.every(&mut |part| match part {
            Part::Stmt(Stmt { kind: StmtKind::Expr(_), span }) if span.start as usize == at && message.contains("empty array literal") => {
                why = why.or(Some("an empty literal as a statement has no type (#968)"));
            }
            _ => {}
        });
        // (spec/memory.md: `*(a: [1](*mut u8, *mut u8)) = (a: mut [(mut 7, mut 8)])`)
        let inner = message.contains("cannot assign int(") && self.text[..at].ends_with("mut ");
        why.or(inner.then_some("a mut in a part of a mut literal is a cell there, which is a bug here"))
    }

    /// Why an error is said by the released server alone. `ours`: those that
    /// are said here, of which one is the mistake that it follows from.
    fn said_there(&self, message: &str, ours: &[&str]) -> Option<&'static str> {
        let follows = |(mistake, others, _): &&(&str, &[&str], &str)| {
            ours.iter().any(|own| own.contains(mistake)) && others.iter().any(|other| message.contains(other))
        };
        let widened = message.starts_with("runtime index on ") && self.text.contains(": u32 = ");
        let widened = widened.then_some("a u32 that is given a u8 is below 256 (#964)");
        let as_one = (message.starts_with("cannot assign ") && ours.contains(&message)).then_some(AS_ONE);
        let index = (message == "invalid tuple index" && self.spaced()).then_some(MORE_DIGITS);
        FOLLOWS.iter().find(follows).map(|(_, _, why)| *why).or(widened).or(as_one).or(index)
    }

    fn symbols(&self) -> Vec<Difference> {
        /// Each symbol with those around it, the nearest last
        fn flat<'a>(symbols: &'a [Value], around: &[&'a Value], out: &mut Vec<(Vec<&'a Value>, &'a Value)>) {
            for symbol in symbols {
                out.push((around.to_vec(), symbol));
                flat(list(symbol, "children"), &[around, &[symbol]].concat(), out);
            }
        }
        let (mut ours, mut theirs) = (Vec::new(), Vec::new());
        flat(list(self.ours, "symbols"), &[], &mut ours);
        flat(list(self.theirs, "symbols"), &[], &mut theirs);
        let broken = |why: &'static str| (!self.parses).then_some(why);
        let mut out = Vec::new();
        for (n, (around, symbol)) in theirs.iter().enumerate() {
            let named = |same: &dyn Fn(&Value) -> bool| ours.iter().position(|(_, other)| other["name"] == symbol["name"] && same(other));
            let place = |range: &str| symbol.pointer(range);
            let same = named(&|other| other["selectionRange"] == symbol["selectionRange"])
                .or_else(|| named(&|other| other.pointer("/selectionRange/start/line") == place("/selectionRange/start/line")))
                .or_else(|| named(&|other| other.pointer("/range/start") == place("/range/start")));
            let Some(at) = same else {
                let place = |symbol: &Value| [symbol["name"].clone(), symbol["selectionRange"].clone()];
                let why = if symbol["name"] == "_" {
                    Some("_ is no name")
                } else if theirs[..n].iter().any(|(_, before)| place(before) == place(symbol)) {
                    broken("the released server lists a declaration twice")
                } else if self.in_one(offset(self.text, &symbol["range"]["start"])) {
                    broken("what reads is one thing, however many lines it is on")
                } else {
                    broken("what has no name yet is not listed").filter(|_| !self.names(symbol))
                };
                differ(&mut out, why, &Value::Null, symbol);
                continue;
            };
            let (_, own) = ours.swap_remove(at);
            let imported = around.last().is_some_and(|parent| parent["kind"] == 2);
            let alone = imported && words(self.at(&own["range"])).len() == 1;
            // (`type` may declare an alias, and `func` a generic type)
            let kinds = [&own["kind"], &symbol["kind"]].iter().all(|kind| [12, 23, 26].iter().any(|one| *kind == one));
            let why = if alone {
                Some(UNNAMED)
            } else {
                broken("a declaration that does not read has the kind of its first word").filter(|_| kinds)
            };
            differ(&mut out, why, &own["kind"], &symbol["kind"]);
            let (from, to) = (&own["range"], &symbol["range"]);
            let why = match symbol["kind"].as_u64() {
                Some(22) if self.at(to).strip_suffix(',').map(str::trim_end) == Some(self.at(from)) => {
                    Some("a variant ends before its comma")
                }
                Some(14) if self.at(from).starts_with("export") && self.at(from).ends_with(self.at(to)) => {
                    Some("the range of an exported def has its export")
                }
                _ => broken("where what does not read ends"),
            };
            differ(&mut out, why, from, to);
            let selected = self.at(&own["selectionRange"]).trim_matches('"');
            let quoted = symbol["name"].as_str().is_some_and(|name| name.contains(selected)) || !self.parses;
            differ(
                &mut out,
                quoted.then_some("the name that is selected is the one in the quotes"),
                &own["selectionRange"],
                &symbol["selectionRange"],
            );
            let why = if alone { Some(UNNAMED) } else { self.detailed(own, symbol, around.last().copied()) };
            differ(&mut out, why.or(self.known_bug()), &own["detail"], &symbol["detail"]);
        }
        for (around, symbol) in ours {
            let nested = around.iter().any(|parent| parent["kind"] == 12) && around.iter().chain([&symbol]).any(|one| one["kind"] == 23);
            let why = if nested {
                Some("a generic type in a body is listed")
            } else {
                broken("what stands beside something that does not read is listed")
            };
            differ(&mut out, why, symbol, &Value::Null);
        }
        out
    }

    fn at(&self, range: &Value) -> &str {
        &self.text[offset(self.text, &range["start"])..offset(self.text, &range["end"])]
    }

    /// Whether a place is inside of a string, of a statement with no block in
    /// it, or of a comment.
    fn in_one(&self, at: usize) -> bool {
        let holds = |span: Span| (span.start as usize) < at && at < span.end as usize;
        let mut comment = false;
        let string = lex_noting(self.text, |span| comment |= holds(span)).iter().any(|token| token.kind == Tok::Str && holds(token.span));
        let mut one = string || comment;
        read(self.text).ast.every(&mut |part| {
            if let Part::Stmt(stmt) = part {
                one |= holds(stmt.span) && !words(stmt.span.text(self.text)).contains(&"{");
            }
        });
        one
    }

    /// Whether a declaration of theirs starts with the words of one that has
    /// a name: its keyword, and the name on the same line.
    fn names(&self, symbol: &Value) -> bool {
        let line = self.text[offset(self.text, &symbol["range"]["start"])..].lines().next().unwrap_or("");
        let tokens = lex(line);
        let word = |i: usize| tokens.get(i).map_or("", |token| token.span.text(line));
        let mut i = usize::from(word(0) == "export");
        i += usize::from(i == 1 && word(1).starts_with('"')) + usize::from(word(i) == "inline");
        let kind = tokens.get(i + 1).map(|token| token.kind);
        match word(i) {
            "memory" => true,
            "test" | "import" => kind == Some(Tok::Str),
            // (`func Point {` has no name, and takes a Point)
            "func" if kind == Some(Tok::TypeIdent) => word(i + 2) == "(",
            "func" | "type" | "enum" | "data" | "def" | "global" => matches!(kind, Some(Tok::Ident | Tok::TypeIdent)),
            _ => false,
        }
    }

    /// Why the two show another detail of a symbol.
    fn detailed(&self, own: &Value, symbol: &Value, parent: Option<&Value>) -> Option<&'static str> {
        let [ours, theirs] = [own, symbol].map(|symbol| symbol["detail"].as_str().unwrap_or(""));
        let refused = !self.parses || list(self.ours, "diagnostics").iter().any(|one| one["severity"] != 2);
        Some(if ours.is_empty() && refused {
            "of what is refused no type is known"
        } else if !ours.is_empty() && self.written(own, parent) {
            "a type that is written is shown as it is written"
        } else if theirs.is_empty() && refused {
            "a type is shown where another place has an error too"
        } else if ours.strip_prefix("export ").is_some_and(|ty| theirs == ty || theirs == "export") {
            "what is exported is shown so, with its type"
        } else if ours.replacen("*mut ", "*", 1) == theirs {
            CELL
        } else if words(self.text).contains(&"brand") && theirs == "u32" && ours.starts_with(char::is_uppercase) {
            "a value of a brand is shown as one"
        } else if self.shown_itself(ours, theirs) {
            NO_TYPE
        } else if self.text.contains("mut mut ") {
            SECOND_MUT
        } else {
            return None;
        })
    }

    /// Whether the detail of a symbol of ours is made of the words of its
    /// declaration, in their order.
    fn written(&self, symbol: &Value, parent: Option<&Value>) -> bool {
        let detail = symbol["detail"].as_str().unwrap_or("");
        let owner = parent.filter(|_| symbol["kind"] == 22).and_then(|parent| parent["name"].as_str()).unwrap_or("");
        let detail = detail.strip_suffix(owner).unwrap_or(detail);
        let mut source = words(self.at(&symbol["range"])).into_iter();
        // (`-> ()` is shown of a function that writes no result, and the
        // variants of an enum are written with commas or without)
        words(detail).into_iter().all(|word| ["(", ")", "->", ","].contains(&word) || source.any(|written| written == word))
    }

    fn tokens(&self) -> Vec<Difference> {
        if !self.parses {
            // (they may be of an older text)
            return Vec::new();
        }
        let decoded = |answers: &Value| -> BTreeMap<(u64, u64), Value> {
            let data: Vec<u64> = list(&answers["tokens"], "data").iter().filter_map(Value::as_u64).collect();
            let (mut line, mut from) = (0, 0);
            let token = |token: &[u64]| {
                from = if token[0] == 0 { from + token[1] } else { token[1] };
                line += token[0];
                ((line, from), json!(token[2..]))
            };
            data.chunks(5).map(token).collect()
        };
        let (ours, theirs) = (decoded(self.ours), decoded(self.theirs));
        let wrong = list(self.theirs, "diagnostics").iter().any(|one| one["severity"] == 1);
        let mut out = Vec::new();
        let at = |place: &(u64, u64)| offset(self.text, &json!({ "line": place.0, "character": place.1 }));
        for (place, token) in &ours {
            let why = if wrong { Some("the names of a program with an error") } else { self.untold(at(place), token) };
            let their = theirs.get(place).unwrap_or(&Value::Null);
            differ(&mut out, why, &json!([place, token]), &json!([place, their]));
        }
        for (place, token) in theirs.iter().filter(|(place, token)| token[2].as_u64().unwrap_or(0) & 1 == 1 && !ours.contains_key(place)) {
            let why = match self.text[at(place)..].chars().next() {
                Some('_') => Some("_ is no name"),
                Some('"') => Some("the quote of an import with no name of its own"),
                _ => self.text[..at(place)].ends_with('"').then_some(UNNAMED),
            };
            differ(&mut out, why, &Value::Null, &json!([place, token]));
        }
        out
    }

    /// Why the released server leaves out the token of a name in a program
    /// that is right.
    fn untold(&self, at: usize, token: &Value) -> Option<&'static str> {
        let mut why = match (token[1].as_u64()?, token[2].as_u64()?) {
            (0, 0) => Some("the name of a type in the declaration of one, in an argument or in a sizeof"),
            (7, 0) => Some("a variant of an enum of another file"),
            _ => None,
        };
        let ast = parse(self.text).ok()?;
        let mut alone = HashSet::new();
        ast.every(&mut |part| match part {
            Part::Import(item) if matches!(item.kind, ImportKind::Name(_)) => drop(alone.insert(item.name.bytes.clone())),
            _ => {}
        });
        // (that is an error, which neither server says where a file that is
        // imported is not there. The released one then knows one of the two
        // declarations of the name alone)
        let (mut names, mut twice) = (HashSet::new(), HashSet::new());
        twice.extend(ast.decls.iter().flat_map(declared).filter(|name| !names.insert(name.clone())));
        for decl in &ast.decls {
            let named = declared(decl).iter().any(|name| twice.contains(name));
            if named && (decl.span.start as usize..decl.span.end as usize).contains(&at) {
                why = why.or(Some("a name that is declared twice"));
            }
        }
        ast.every(&mut |part| {
            let (span, said) = match part {
                Part::Import(item) => (item.span, "the names in what an import declares"),
                Part::Decl(decl) => match &decl.kind {
                    DeclKind::Import(_) => return,
                    _ if declared(decl).iter().any(|name| alone.contains(name.as_bytes())) => {
                        (decl.span, "a declaration whose name is imported alone too")
                    }
                    DeclKind::Func(func) if func.sig.params.iter().any(|param| param.comptime) => {
                        (decl.span, "the variables of a generic function that nothing calls")
                    }
                    DeclKind::Export { item, .. } if matches!(item.kind, DeclKind::Global { .. }) => {
                        (decl.span, "the name of an exported global")
                    }
                    _ => return,
                },
                // (the variables of a pattern are told with their types)
                Part::Stmt(stmt) => match &stmt.kind {
                    StmtKind::Let { value: Some(value), .. }
                        if words(ast.expr(*value).span.text(self.text)).iter().any(|word| alone.contains(word.as_bytes())) =>
                    {
                        (stmt.span, UNNAMED)
                    }
                    _ => return,
                },
                _ => return,
            };
            if (span.start as usize..span.end as usize).contains(&at) {
                why = why.or(Some(said));
            }
        });
        why
    }

    fn links(&self) -> Vec<Difference> {
        let (ours, theirs) = (list(self.ours, "links"), list(self.theirs, "links"));
        let more = !self.parses && theirs.iter().all(|link| ours.contains(link));
        let mut out = Vec::new();
        differ(&mut out, more.then_some("the links of a text that does not parse"), &ours.into(), &theirs.into());
        out
    }

    /// The texts are `spec --format`'s to compare.
    fn formatting(&self) -> Vec<Difference> {
        let range = |answers: &Value| answers["formatting"][0]["range"].clone();
        let (ours, theirs) = (range(self.ours), range(self.theirs));
        let mut out = Vec::new();
        let one = ours.is_null() || theirs.is_null();
        differ(&mut out, one.then_some("one of the formatters changes nothing"), &ours, &theirs);
        out
    }
}

/// `spec --lsp ANSWERS.jsonl [--known]`: where the two servers answer in two
/// ways, but for what is known to differ, and how often each known thing is
/// met; with `--known` each of those too. It fails on any other difference,
/// and on a document that answers after an edit as it doesn't when it is
/// opened.
pub fn main(args: &[String]) {
    let Some(path) = args.first() else {
        eprintln!("usage: spec --lsp answers.jsonl [--known]");
        std::process::exit(2);
    };
    let show_known = args.iter().any(|arg| arg == "--known");
    let file = std::fs::File::open(path).unwrap_or_else(|e| {
        eprintln!("{path}: {e}");
        std::process::exit(1);
    });
    let (mut compared, mut broken, mut same, mut known, mut other, mut by_one) = (0, 0, 0, 0, 0, 0);
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for row in BufReader::new(file).lines() {
        let row: Value = row.ok().and_then(|row| serde_json::from_str(&row).ok()).unwrap_or_default();
        let (id, uri) = (row["id"].as_str().unwrap_or("a row that is no JSON"), row["uri"].as_str().unwrap_or(""));
        let (steps, answers) = (list(&row, "steps"), list(&row, "answers"));
        if steps.is_empty() || steps.len() != answers.len() {
            println!("{id}: not answered {}", row["threw"]);
            other += 1;
            continue;
        }
        let mut opened = Opened::new(uri, &steps[0]["text"]);
        for (n, (step, theirs)) in steps.iter().zip(answers).enumerate() {
            if n > 0 {
                opened.change(n, &step["changes"]);
            }
            let ours = opened.answers();
            let text = step["text"].as_str().unwrap_or("");
            let both = Answers { text, known_bug: row["known_bug"].is_string(), parses: parse(text).is_ok(), ours: &ours, theirs };
            let mut found = [both.diagnostics(), both.symbols(), both.tokens(), both.links(), both.formatting()].concat();
            differ(&mut found, None, &ours, &Opened::new(uri, &step["text"]).answers());
            compared += 1;
            broken += usize::from(!both.parses);
            for (why, shown) in &found {
                if let Some(why) = why {
                    *counts.entry(why).or_default() += 1;
                }
                if why.is_none() || show_known {
                    println!("{id}, edit {n}: {}\n{shown}", why.unwrap_or("not known"));
                }
            }
            match found.iter().any(|(why, _)| why.is_none()) {
                true => {
                    other += 1;
                    by_one += usize::from(both.refused_by_one());
                }
                false if found.is_empty() => same += 1,
                false => known += 1,
            }
        }
    }
    for (why, count) in counts {
        println!("{count:>6} {why}");
    }
    println!("compared {compared}, {broken} of them texts that do not parse: the same {same}, known to differ {known}, other {other}");
    println!("of these, refused by one side alone: {by_one}");
    if other > 0 || compared == 0 {
        std::process::exit(1);
    }
}
