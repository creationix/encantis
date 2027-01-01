//! A comment says nothing to the compiler, wherever it stands
//! (`spec --comments`): every program of the repository with comments between
//! its tokens is the program without them. What is said of it is the same, at
//! the places that this moves to, and so are its module, and the answers of the
//! language server.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};

use encantis_core::sema::hir::{each_expr, ExprKind};
use encantis_core::sema::names::Thing;
use encantis_core::span::{LineIndex, Span};
use encantis_core::syntax::parse;
use encantis_core::wasm::emit::emit;
use encantis_core::{compile, Options, STACK};
use serde_json::{json, Value};

use crate::disturb::{apply, gaps, pieces, settle, Edit, Meaning};
use crate::format_diff::{programs, Program};
use crate::lsp_diff::Opened;
use crate::spec::{hash, repo_root};

/// What is written between two tokens, by turns: what a search of the text
/// would take for a part of the program.
const BETWEEN: [&str; 2] = ["/* ( : , as \"x */", "/* ) : , as \"x */"];
/// And at the end of a line.
const AT_END: &str = "// ( ) : , as \"x";

/// How many programs are made of one: each place has a comment in one of them.
const TURNS: usize = 4;
/// The most names of one program that the server is asked about.
const NAMES: usize = 12;
const WORKERS: usize = 3;

/// A text, and where the comments are that were put into it.
struct Text {
    text: String,
    put: Vec<Span>,
    lines: Vec<u32>,
}

impl Text {
    fn new(text: String) -> Text {
        let found = [BETWEEN[0], BETWEEN[1], AT_END].into_iter().flat_map(|comment| text.match_indices(comment));
        let mut put: Vec<Span> = found.map(|(at, comment)| Span::new(at as u32, (at + comment.len()) as u32)).collect();
        put.sort_by_key(|comment| comment.start);
        let lines = [0].into_iter().chain(text.match_indices('\n').map(|(at, _)| at as u32 + 1)).collect();
        Text { text, put, lines }
    }

    /// Where a place is in the text without them.
    fn place(&self, at: u32) -> String {
        if self.put.iter().any(|comment| comment.start < at && at < comment.end) {
            return "in a comment".to_string();
        }
        let before: u32 = self.put.iter().filter(|comment| comment.end <= at).map(|comment| comment.end - comment.start).sum();
        (at - before).to_string()
    }

    /// What is said, without the comments that it quotes.
    fn said(said: &str) -> String {
        BETWEEN.iter().chain([&AT_END]).fold(said.to_string(), |said, comment| said.replace(comment, ""))
    }

    /// The same of a message, which names other places by line and column.
    fn message(&self, message: &str) -> String {
        let mut shown = String::new();
        for (i, part) in Text::said(message).split(" at ").enumerate() {
            let place = || {
                let (line, rest) = part.split_once(':')?;
                let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                let (line, column) = (line.parse::<usize>().ok()?, rest[..digits].parse::<usize>().ok()?);
                let start = *self.lines.get(line.checked_sub(1)?)?;
                let mut units = 0;
                let before = self.text[start as usize..].chars().take_while(|c| {
                    units += c.len_utf16();
                    units < column
                });
                let at = start + before.map(char::len_utf8).sum::<usize>() as u32;
                Some(format!("{}{}", self.place(at), &rest[digits..]))
            };
            shown.push_str(if i == 0 { "" } else { " at " });
            shown.push_str(&place().filter(|_| i > 0).unwrap_or(part.to_string()));
        }
        // (the advice on a syntax error quotes blanks in a comment's place)
        while shown.contains("  ") {
            shown = shown.replace("  ", " ");
        }
        shown
    }

    /// Edits of the text, and whether they leave its comments in it.
    fn edited(&self, edits: &[(Span, String)]) -> String {
        let mut shown = String::new();
        for (at, new) in edits {
            shown.push_str(&format!(" {}..{} {:?}", self.place(at.start), self.place(at.end), Text::said(new)));
            let kept: usize = BETWEEN.iter().chain([&AT_END]).map(|comment| new.matches(comment).count()).sum();
            let inside = self.put.iter().filter(|comment| at.start <= comment.start && comment.end <= at.end).count();
            if kept != inside {
                shown.push_str(" (a comment is lost)");
            }
        }
        shown
    }

    /// An answer of the server, with its places as `place` has them.
    fn answer(&self, answer: &Value) -> Value {
        match answer {
            Value::String(text) => json!(self.message(text)),
            Value::Array(all) => all.iter().map(|one| self.answer(one)).collect(),
            Value::Object(fields) => match (fields.get("line"), fields.get("character")) {
                (Some(_), Some(_)) => json!(self.place(self.offset(answer))),
                _ => Value::Object(fields.iter().map(|(name, value)| (name.clone(), self.answer(value))).collect()),
            },
            other => other.clone(),
        }
    }

    fn offset(&self, position: &Value) -> u32 {
        let of = |name: &str| position[name].as_u64().unwrap_or_default() as u32;
        self.lines[of("line") as usize] + of("character")
    }

    /// The edits that a rename answers with.
    fn edits(&self, answer: &Value) -> Vec<(Span, String)> {
        let changes = answer["result"]["changes"].as_object().into_iter().flat_map(|changes| changes.values());
        let edits = changes.flat_map(|edits| edits.as_array().into_iter().flatten());
        let span = |range: &Value| Span::new(self.offset(&range["start"]), self.offset(&range["end"]));
        edits.map(|edit| (span(&edit["range"]), edit["newText"].as_str().unwrap_or_default().to_string())).collect()
    }

    /// All that is said of it, a line each.
    fn all(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for tests in [false, true] {
            let made = compile(&self.text, Options { tests, ..Options::default() });
            for one in &made.diagnostics {
                let from: Vec<_> = one.required_from.iter().map(|&at| self.place(at)).collect();
                out.insert(format!("{:?} {}: {} {from:?}", one.severity, self.place(one.span.start), self.message(&one.message)));
                out.extend(one.fixes.iter().map(|fix| format!("  {}:{}", Text::said(&fix.title), self.edited(&fix.edits))));
            }
            out.extend(made.untested.iter().map(|&at| format!("tested at {}", self.place(at))));
            out.extend(made.unchecked.iter().map(|&(at, what)| format!("unchecked at {}: {}", self.place(at), what.text())));
            for func in &made.program.funcs {
                each_expr(&func.body, &mut |e| {
                    if let ExprKind::Promised { at, .. } = &e.kind {
                        out.insert(format!("promised at {}", self.place(*at)));
                    }
                });
            }
            if !tests {
                out.insert(format!("module {:?}", made.module.as_ref().map(|module| hash(emit(module).into_iter()))));
                continue;
            }
            for name in &made.names.all {
                let thing = match name.thing {
                    Thing::Declared(at) => self.place(at),
                    other => format!("{other:?}"),
                };
                out.insert(format!("name {}..{} is {thing}, {}", self.place(name.at.start), self.place(name.at.end), name.label));
            }
            self.answers(&made.names.all.iter().map(|name| name.at.start).collect::<Vec<_>>(), &mut out);
        }
        out
    }

    /// What the server answers, about the text and about some of its names.
    fn answers(&self, names: &[u32], out: &mut BTreeSet<String>) {
        let lines = LineIndex::new(&self.text);
        let position = |at: u32| {
            let (line, _) = lines.line_col(&self.text, at);
            json!({ "line": line - 1, "character": at - self.lines[line as usize - 1] })
        };
        let mut server = Opened::speaking("utf-8", "file:///a.ents", &json!(self.text));
        let whole = json!({ "range": { "start": position(0), "end": position(self.text.len() as u32) } });
        let mut ask = |method: &str, at: Option<u32>, more: &Value| {
            let mut params = more.as_object().cloned().unwrap_or_default();
            params.extend(at.map(|at| ("position".to_string(), position(at))));
            let answer = server.ask(method, &Value::Object(params));
            let of = at.map_or(String::new(), |at| self.place(at));
            match self.edits(&answer) {
                edits if edits.is_empty() => {
                    // (a list is told apart by its parts)
                    // (a refusal names a place of the text that it would be)
                    let why = answer["error"]["message"].as_str().and_then(|why| why.split("(first declared at").next());
                    let result = answer.get("result").map_or(json!(why.map(Text::said)), |result| self.answer(result));
                    match result.as_array() {
                        Some(all) => out.extend(all.iter().map(|one| format!("{method} {of}: {one}"))),
                        None => drop(out.insert(format!("{method} {of}: {result}"))),
                    }
                }
                edits => drop(out.insert(format!("{method} {of}:{}", self.edited(&edits)))),
            }
        };
        ask("inlayHint", None, &whole);
        ask("documentSymbol", None, &Value::Null);
        ask("documentLink", None, &Value::Null);
        for at in names.iter().step_by(names.len().div_ceil(NAMES).max(1)) {
            for method in ["hover", "completion", "signatureHelp", "prepareRename"] {
                ask(method, Some(*at), &Value::Null);
            }
            ask("rename", Some(*at), &json!({ "newName": "renamed" }));
            ask("rename", Some(*at), &json!({ "newName": "Renamed" }));
        }
    }
}

/// A program, and what is written in each gap between two of its tokens where
/// a comment leaves it the program it is.
struct Open<'a> {
    source: &'a str,
    pieces: Vec<Span>,
    edits: Vec<Edit>,
}

impl<'a> Open<'a> {
    fn new(source: &'a str) -> Open<'a> {
        let pieces = pieces(source);
        let between = gaps(source, &pieces);
        let mut edits: Vec<Edit> = Vec::new();
        for (i, gap) in between.iter().enumerate().skip(1) {
            let after_comment = pieces[i - 1].text(source).starts_with("//");
            match gap.contains('\n') {
                true if !after_comment => edits.push((i, format!("{AT_END}{gap}"))),
                // (where the two touch, a text that does not read may be
                // another one)
                false if !gap.is_empty() || parse(source).is_ok() => edits.push((i, format!("{gap}{}", BETWEEN[i / TURNS % 2]))),
                _ => {}
            }
        }
        let was = Meaning::of(source);
        let mut kept = Vec::new();
        settle(&edits, &mut kept, &mut |edits| Meaning::of(&apply(source, &pieces, &between, edits)) == was);
        Open { source, pieces, edits: kept }
    }

    fn with(&self, edits: &[Edit]) -> Text {
        Text::new(apply(self.source, &self.pieces, &gaps(self.source, &self.pieces), edits))
    }

    /// What is said of the program and not with the comments in it, and the
    /// other way round.
    fn differs(&self, plain: &BTreeSet<String>, edits: &[Edit]) -> Option<(Text, Vec<String>)> {
        let text = self.with(edits);
        let all = text.all();
        let gone = plain.difference(&all).map(|line| format!("- {line}"));
        let lines: Vec<_> = gone.chain(all.difference(plain).map(|line| format!("+ {line}"))).collect();
        (!lines.is_empty()).then_some((text, lines))
    }
}

/// Where a comment changes what is said of a program: with a single comment,
/// where one alone does.
fn found(program: &Program) -> Vec<String> {
    let open = Open::new(&program.source);
    let plain = Text::new(program.source.clone()).all();
    let mut out = Vec::new();
    for turn in 0..TURNS {
        let edits: Vec<Edit> = open.edits.iter().skip(turn).step_by(TURNS).cloned().collect();
        let Some((_, all)) = open.differs(&plain, &edits) else { continue };
        let alone = edits.iter().find_map(|edit| open.differs(&plain, std::slice::from_ref(edit)));
        let (line, lines) = alone.map_or((String::new(), all), |(text, lines)| {
            let line = LineIndex::new(&text.text).line_col(&text.text, text.put[0].start).0;
            (text.text.lines().nth(line as usize - 1).unwrap_or_default().to_string(), lines)
        });
        let shown = lines.iter().map(|line| line.chars().take(400).collect::<String>());
        out.push(format!("{} {}\n    {}", program.id, line.trim(), shown.collect::<Vec<_>>().join("\n    ")));
    }
    out
}

/// Of one program of `every`: how many that are, and what is found.
pub fn differences(every: usize) -> (usize, Vec<String>) {
    let all = programs(&repo_root());
    let some: Vec<_> = all.iter().step_by(every).collect();
    let next = AtomicUsize::new(0);
    let work = || {
        let mut out = Vec::new();
        while let Some(program) = some.get(next.fetch_add(1, Ordering::Relaxed)) {
            out.extend(found(program));
        }
        out
    };
    let mut out: Vec<String> = std::thread::scope(|scope| {
        let start = |_| std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, work).expect("a thread");
        let workers: Vec<_> = (0..WORKERS).map(start).collect();
        workers.into_iter().flat_map(|worker| worker.join().expect("no program panics")).collect()
    });
    out.sort();
    (some.len(), out)
}

/// `spec --comments [--every N]`: all programs, or one of N.
pub fn main(args: &[String]) {
    let every = args.iter().position(|arg| arg == "--every").and_then(|at| args.get(at + 1)?.parse().ok());
    let (programs, differ) = differences(every.unwrap_or(1));
    differ.iter().for_each(|one| println!("{one}"));
    println!("comments: {programs} programs, {} places where one says something", differ.len());
    if !differ.is_empty() {
        std::process::exit(1);
    }
}
