//! The Rust language server beside the released one, on every program of the
//! repository, opened and then edited (`spec --lsp-cases`,
//! `spec --lsp ORACLE.jsonl`).

use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, BufReader};

use encantis_core::diag::{Diagnostic, Severity};
use encantis_core::span::{LineIndex, Span};
use encantis_core::syntax::ast::{DeclKind, ImportKind, StmtKind};
use encantis_core::syntax::lexer::{lex, lex_noting, Tok};
use encantis_core::syntax::walk::Part;
use encantis_core::syntax::{parse, read};
use encantis_core::{compile, Options};
use encantis_lsp::Server;
use serde_json::{json, Value};

use crate::format_diff::programs;
use crate::fuzz::rng::Rng;
use crate::spec::repo_root;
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
    match rng.weighted(&[3, 4, 2, 1, 1, 3]) {
        // A token is taken out, and a text is written before one
        0 => (start, end, String::new()),
        1 => (start, start, rng.pick(&WRITTEN).to_string()),
        // A line is taken out, or written once more
        2 => (line, next, String::new()),
        3 => (line, line, text[line..next].to_string()),
        // The rest is gone
        4 => (start, text.len(), String::new()),
        // What was done is undone
        _ => {
            let same = text.bytes().zip(before.bytes()).take_while(|(a, b)| a == b).count();
            let same = (0..=same).rev().find(|&at| text.is_char_boundary(at) && before.is_char_boundary(at)).unwrap_or(0);
            (same, text.len(), before[same..].to_string())
        }
    }
}

/// A place in a text as a client names it.
fn position(text: &str, offset: usize) -> Value {
    let line = text[..offset].rfind('\n').map_or(0, |at| at + 1);
    let lines = text[..offset].matches('\n').count();
    json!({ "line": lines, "character": text[line..offset].encode_utf16().count() })
}

/// `spec --lsp-cases [--seed S] [--edits N]`: every program as a document
/// that is opened and then edited N times (3), as JSON lines for
/// `lsp-oracle.ts`. Not the programs of `corpus/programs`: there are more of
/// them than of all the others, and the released server takes minutes.
pub fn cases(args: &[String]) {
    let number = |flag: &str, default: u64| {
        let at = args.iter().position(|arg| arg == flag);
        at.and_then(|at| args.get(at + 1)?.parse().ok()).unwrap_or(default)
    };
    let (seed, edits) = (number("--seed", 1), number("--edits", 3));
    let root = repo_root();
    let held = programs(&root).into_iter().filter(|program| !program.id.starts_with("corpus/programs/"));
    for (i, program) in held.enumerate() {
        let mut rng = Rng::of(seed, i as u64);
        let mut text = program.source.clone();
        let mut before = text.clone();
        let mut steps = vec![json!({ "changes": [{ "text": text }], "text": text })];
        for _ in 0..edits {
            let mut changes = Vec::new();
            let was = text.clone();
            // (an editor sends several at once too, each made to what the
            // ones before it left)
            for _ in 0..if rng.chance(20) { 2 } else { 1 } {
                let (start, end, new) = change(&text, &before, &mut rng);
                changes.push(json!({ "range": { "start": position(&text, start), "end": position(&text, end) }, "text": new }));
                text.replace_range(start..end, &new);
            }
            before = was;
            steps.push(json!({ "changes": changes, "text": text }));
        }
        let file = program.id.split(':').next().unwrap_or_default();
        println!("{}", json!({ "id": program.id, "uri": format!("file://{}/{file}", root.display()), "steps": steps }));
    }
}

/// The Rust server with one document.
struct Opened {
    server: Server,
    uri: String,
}

impl Opened {
    fn new(uri: &str, text: &Value) -> Opened {
        let mut server = Server::new();
        server.handle(json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "capabilities": {} } }));
        let document = json!({ "uri": uri, "languageId": "encantis", "version": 0, "text": text });
        server.handle(json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": document } }));
        Opened { server, uri: uri.to_string() }
    }

    fn change(&mut self, version: usize, changes: &Value) {
        let params = json!({ "textDocument": { "uri": self.uri, "version": version }, "contentChanges": changes });
        self.server.handle(json!({ "jsonrpc": "2.0", "method": "textDocument/didChange", "params": params }));
    }

    /// What it answers of the text as it is now.
    fn answers(&mut self) -> Value {
        let diagnostics = self.server.idle().map(|sent| sent["params"]["diagnostics"].clone());
        let mut ask = |method: &str| {
            let params = json!({ "textDocument": { "uri": self.uri } });
            let sent =
                self.server.handle(json!({ "jsonrpc": "2.0", "id": 1, "method": format!("textDocument/{method}"), "params": params }));
            sent.first().map(|sent| sent["result"].clone())
        };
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

const UNNAMED: &str = "a name imported alone is what the other file says it is";
const WRITTEN_TYPE: &str = "a type is shown as it is written, and where none is written none is";

/// What each of the two answers of a text, by one request.
struct Answers<'a> {
    text: &'a str,
    parses: bool,
    ours: &'a Value,
    theirs: &'a Value,
}

fn list<'a>(answers: &'a Value, key: &str) -> &'a [Value] {
    answers[key].as_array().map_or(&[], Vec::as_slice)
}

/// A difference and why, where the two are not the same.
fn differ(out: &mut Vec<Difference>, why: Option<&'static str>, ours: &Value, theirs: &Value) {
    if ours != theirs {
        out.push((why, format!("  - {theirs}\n  + {ours}")));
    }
}

/// The offset of a place, in a text of lines that end at `\n`.
fn offset(text: &str, place: &Value) -> usize {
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

impl Answers<'_> {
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
            // (`t.1  9`: the grammar's `digit+` skips what is blank. What is
            // wrong then is the index, or how many arguments there are)
            let (before, after) = self.text.split_at(offset(self.text, &ours[0]["range"]["start"]));
            let digit = |c: char| c.is_ascii_digit();
            let index = before.trim_end().trim_end_matches(digit);
            let apart = !listed && after.starts_with(digit) && index.ends_with('.') && index.len() < before.trim_end().len();
            let why = if second {
                Some("a mut before no literal, which the released parser takes (#879)")
            } else if apart {
                Some("an index of a tuple with a space in it, which the released parser takes (#861)")
            } else {
                (same && listed).then_some("the parser generator's list of what it expected")
            };
            differ(&mut out, why, &said(ours, 1), &said(theirs, 1));
            differ(&mut out, Some("a syntax error covers the word it is at"), &ours[0]["range"], &theirs[0]["range"]);
        } else {
            differ(&mut out, Some("the compilers differ, which spec --diff and the fuzzer are for"), &said(ours, 1), &said(theirs, 1));
            differ(&mut out, Some("the new compiler gives no warnings yet"), &said(ours, 2), &said(theirs, 2));
            if out.is_empty() {
                differ(&mut out, None, &ours.into(), &theirs.into());
            }
        }
        out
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
            let why = if alone { Some(UNNAMED) } else { self.written(own, around.last().copied()).then_some(WRITTEN_TYPE) };
            differ(&mut out, why, &own["detail"], &symbol["detail"]);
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
    /// it, or of a comment in a declaration that reads.
    fn in_one(&self, at: usize) -> bool {
        let holds = |span: Span| (span.start as usize) < at && at < span.end as usize;
        let mut comment = false;
        let mut one = lex_noting(self.text, |span| comment |= holds(span)).iter().any(|token| token.kind == Tok::Str && holds(token.span));
        read(self.text).ast.every(&mut |part| match part {
            Part::Decl(decl) => one |= comment && holds(decl.span),
            Part::Stmt(stmt) => one |= holds(stmt.span) && !words(stmt.span.text(self.text)).contains(&"{"),
            _ => {}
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
    let (mut compared, mut broken, mut same, mut known, mut other) = (0, 0, 0, 0, 0);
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
            let both = Answers { text, parses: parse(text).is_ok(), ours: &ours, theirs };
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
                true => other += 1,
                false if found.is_empty() => same += 1,
                false => known += 1,
            }
        }
    }
    for (why, count) in counts {
        println!("{count:>6} {why}");
    }
    println!("compared {compared}, {broken} of them texts that do not parse: the same {same}, known to differ {known}, other {other}");
    if other > 0 || compared == 0 {
        std::process::exit(1);
    }
}
