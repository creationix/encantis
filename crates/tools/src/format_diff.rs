//! The Rust formatter beside the released one, on every program of the
//! repository and on programs made from them with other spaces, line breaks
//! and comments (`spec --format-cases`, `spec --format ORACLE.jsonl`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use encantis_core::syntax::format::{format, kept};
use encantis_core::syntax::lexer::{lex_noting, Kw, Tok, P};
use encantis_core::syntax::parse;
use serde_json::{json, Value};

use crate::disturb::{disturbed, Meaning};
use crate::fuzz::rng::Rng;
use crate::spec::repo_root;

/// A program and where it is from: a file, or a fence of a Markdown file by
/// its line.
pub struct Program {
    pub id: String,
    pub source: String,
    /// The issue of the TypeScript compiler that its fence names
    /// (`known-bug=#123`)
    pub known_bug: Option<String>,
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "node_modules" && name != "target" && name != ".git" {
                files(&path, out);
            }
        } else if name.ends_with(".ents") || name.ends_with(".md") {
            out.push(path);
        }
    }
}

/// Every `.ents` file under a directory, and every program in its Markdown:
/// all of them, also where no spec region is and where one is refused.
pub fn programs(root: &Path) -> Vec<Program> {
    let mut paths = Vec::new();
    files(root, &mut paths);
    let mut out = Vec::new();
    for path in paths {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let file = path.strip_prefix(root).unwrap_or(&path).display().to_string();
        if file.ends_with(".ents") {
            out.push(Program { id: file, source: text, known_bug: None });
            continue;
        }
        let mut open: Option<Program> = None;
        for (n, line) in text.lines().enumerate() {
            match &mut open {
                Some(_) if line.starts_with("```") => out.extend(open.take()),
                Some(program) => {
                    program.source.push_str(line);
                    program.source.push('\n');
                }
                None => {
                    let mut words = line.strip_prefix("```").unwrap_or_default().split_whitespace();
                    if matches!(words.next(), Some("ents" | "encantis")) {
                        let known_bug = words.find_map(|word| word.strip_prefix("known-bug=")).map(String::from);
                        open = Some(Program { id: format!("{file}:{}", n + 1), source: String::new(), known_bug });
                    }
                }
            }
        }
    }
    out
}

/// `spec --format-cases [--seed S --count N]`: the programs of the repository
/// as JSON lines for `format-oracle.ts`, or that many made from them
/// (`disturb`).
pub fn cases(args: &[String]) {
    let number = |flag: &str| {
        let at = args.iter().position(|arg| arg == flag)?;
        args.get(at + 1)?.parse::<u64>().ok()
    };
    let (seed, count) = (number("--seed").unwrap_or(1), number("--count"));
    let all = programs(&repo_root());
    let show = |id: &str, source: &str| println!("{}", json!({ "id": id, "source": source }));
    match count {
        None => all.iter().for_each(|program| show(&program.id, &program.source)),
        Some(count) => {
            for i in 0..count {
                let mut rng = Rng::of(seed, i);
                let program = rng.pick(&all);
                show(&format!("{seed}/{i} {}", program.id), &disturbed(&program.source, &mut rng));
            }
        }
    }
}

// --------------------------------------------------- what is known to differ

/// A token or a comment of a formatted text, and what stands before it.
struct Piece<'a> {
    /// None for a comment
    kind: Option<Tok>,
    text: &'a str,
    gap: &'a str,
}

fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut comments = Vec::new();
    let tokens = lex_noting(text, |span| comments.push((span, None)));
    let mut all: Vec<_> = tokens.iter().map(|t| (t.span, Some(t.kind))).chain(comments).collect();
    all.sort_by_key(|(span, _)| (span.start, span.end));
    let mut end = 0;
    let mut out = Vec::new();
    for (span, kind) in all {
        out.push(Piece { kind, text: span.text(text), gap: &text[end..span.start as usize] });
        end = span.end as usize;
    }
    out
}

impl Piece<'_> {
    fn is(&self, texts: &[&str]) -> bool {
        self.kind.is_some() && texts.contains(&self.text)
    }
    fn starts_line(&self) -> bool {
        self.gap.contains('\n')
    }
    /// What the released formatter reads no further than, on the line it
    /// ends on
    fn stops(&self) -> bool {
        self.text.starts_with("/*") || self.text.contains('\n')
    }
}

/// The places where the two formatters differ, each with why it is known to
/// (docs/design/rust-compiler.md, "The formatter"), or with nothing where it
/// is a difference to look into.
fn differences(source: &str, theirs: &str, ours: &str) -> Vec<(Option<&'static str>, String)> {
    let (a, b) = (pieces(theirs), pieces(ours));
    if a.len() != b.len() || a.iter().zip(&b).any(|(a, b)| a.text.trim_end() != b.text.trim_end()) {
        // (what the Rust one writes has the tokens of the source: `main`)
        let changed = kept(theirs) != kept(source);
        return vec![(changed.then_some("the released one changes a token"), String::new())];
    }
    let parses = parse(source).is_ok();
    let mut out = Vec::new();
    let mut say = |i: usize, why: Option<&'static str>| {
        let line = |all: &[Piece]| {
            let from = (0..=i).rev().find(|&k| k == 0 || all[k].starts_line()).unwrap_or(0);
            let to = (i + 1..all.len()).find(|&k| all[k].starts_line()).unwrap_or(all.len());
            all[from..to].iter().map(|p| p.gap.rsplit('\n').next().unwrap_or("").to_string() + p.text).collect::<String>()
        };
        out.push((why, format!("  - {}\n  + {}", line(&a), line(&b))));
    };
    // The brackets open here: how far each one's line is moved here from
    // where the released one has it, and whether a line in it is known to be
    let mut open: Vec<(i64, Option<&'static str>, &str)> = vec![(0, None, "")];
    let mut balanced = true;
    for piece in &b {
        match piece.text {
            "(" | "[" | "{" => open.push((0, None, piece.text)),
            ")" | "]" | "}" => {
                balanced &=
                    open.pop().is_some_and(|(_, _, opener)| ["()", "[]", "{}"].contains(&(opener.to_string() + piece.text).as_str()))
            }
            _ => {}
        }
    }
    balanced &= open.len() == 1;
    open.truncate(1);
    let (mut line, mut moved) = (0, 0);
    for i in 0..b.len() {
        let (x, y) = (&a[i], &b[i]);
        // The tokens before this one, the nearest first
        let before: Vec<&Piece> = b[..i].iter().rev().filter(|p| p.kind.is_some()).take(4).collect();
        let was = |n: usize, texts: &[&str]| before.get(n).is_some_and(|p| p.is(texts));
        if i == 0 || y.starts_line() {
            line = i;
            let columns = |p: &Piece| p.gap.rsplit('\n').next().map_or(0, str::len) as i64;
            moved = columns(y) - columns(x);
            let depth = open.len() - 1;
            let last_line = (0..i).rev().find(|&k| b[k].kind.is_some() && (k == 0 || b[k].starts_line())).unwrap_or(0);
            // The operator this line starts with or the one before it ends
            // with, which the released one looks for as text: what it misses
            // here it may count one line late
            let joined = |k: usize| a.get(k).is_some_and(|p| p.gap.is_empty());
            let last = (0..i).rev().find(|&k| b[k].kind.is_some());
            let goes_on = last.is_some_and(|k| b[k].is(OPERATORS));
            let missed = if y.is(&["=", "&", "-", "*", "<<<", ".", "@"]) || y.is(OPERATORS) && (y.text.ends_with('=') || joined(i + 1)) {
                Some("a line that starts with an operator")
            } else if was(0, &["&", "<<<", "->", "@", "!", "~", "?", "*", "-", "#"])
                || goes_on && last.is_some_and(|k| b[k].text.ends_with('=') || joined(k))
            {
                Some("a line that ends with an operator")
            } else if goes_on && b[last_line..i].iter().any(|p| p.is(&["(", "[", "{", ")", "]", "}"])) {
                Some("a line after an operator that a bracket stands before")
            } else {
                open[depth].1.filter(|_| goes_on)
            };
            let why = if y.is(&["elif", "else"]) {
                Some("elif and else are in as their if")
            } else if !balanced {
                Some("brackets that do not match")
            } else if missed.is_some() {
                missed
            } else {
                let comment = y.text.starts_with("/*") || open[depth].1 == Some(COMMENT) || b[last_line..i].iter().any(Piece::stops);
                comment.then_some(COMMENT)
            };
            if moved != open[depth].0 {
                say(i, why);
            }
            if y.kind.is_some() && open[depth].1 != Some(COMMENT) {
                open[depth].1 = if moved != open[depth].0 { why } else { missed };
            }
        } else if x.gap != y.gap {
            let kinds = |n: usize| before.get(n).and_then(|p| p.kind);
            let odd = |p: Option<Tok>| matches!(p, Some(Tok::Error | Tok::P(P::Hash) | Tok::Discard));
            let prefix = |n: usize| was(n, &["-", "&", "*", "!", "~", "?"]);
            let value = |n: usize| matches!(kinds(n), Some(Tok::Kw(Kw::True | Kw::False | Kw::None)));
            let starts_line = before.first().is_some_and(|p| p.starts_line());
            // (after `assert` also one that only follows, on the same line)
            let rest = b[i..].iter().enumerate().take_while(|(k, p)| *k == 0 || !p.starts_line());
            let why = if b[line..=i].iter().any(Piece::stops) || was(0, &["assert"]) && rest.map(|(_, p)| p).any(Piece::stops) {
                Some(COMMENT)
            } else if was(0, &["brand"]) || was(1, &["brand"]) && prefix(0) {
                Some("brand is a keyword")
            } else if (was(0, &["*"]) && was(1, &["."])) || (prefix(0) && was(1, &["*"]) && was(2, &["."])) {
                Some("p.* is a value (#909)")
            } else if was(0, &[":"]) && was(1, &[")"]) {
                Some("the type of a pattern (#912)")
            } else if was(0, &["int", "float"]) || was(1, &["int", "float"]) {
                Some("int and float are names")
            } else if value(1) && prefix(0) || value(0) && y.is(&["["]) {
                Some("true, false and none are values")
            } else if starts_line && prefix(0) {
                Some("a line that starts with an operator")
            } else if was(0, &[":"]) && (starts_line || before.get(1).is_some_and(|p| p.starts_line() || was(2, &[","]))) {
                Some("a value's type where a line or an element starts")
            } else if matches!(kinds(0), Some(Tok::TypeIdent | Tok::Ident)) && y.is(&["("]) {
                Some("a type's name takes no parenthesis written apart")
            } else if was(0, &["]"]) || was(1, &["]"]) && prefix(0) {
                Some("an array is no type")
            } else if was(0, &["&&"]) {
                Some("&& before an operand is two addresses")
            } else if was(0, &["!", "~"]) {
                Some("! and ~ have no value before them")
            } else if was(1, &["defer"]) && prefix(0) {
                Some("defer is a keyword")
            } else if !parses && (was(0, &["assert"]) || was(1, &["assert"])) {
                Some("assert in a block that does not parse")
            } else if odd(kinds(0)) || odd(y.kind) || was(0, &[":"]) && odd(kinds(2)) {
                Some("what is no token is left as written")
            } else {
                None
            };
            say(i, why);
        }
        match y.text {
            "(" | "[" | "{" => open.push((moved, b[line..i].iter().any(Piece::stops).then_some(COMMENT), y.text)),
            ")" | "]" | "}" if open.len() > 1 => drop(open.pop()),
            _ => {}
        }
    }
    if out.is_empty() {
        out.push((b.iter().any(Piece::stops).then_some(COMMENT), "  (line breaks or comments)".to_string()));
    }
    out
}

const COMMENT: &str = "a line with a block comment, or that a string ends on, is left as written";

/// What a line goes on after, or with.
const OPERATORS: &[&str] = &[
    "=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<=", ">>=", "<<<=", ">>>=", "=>", "->", "??", "||", "&&", "|", "^", "&", "==",
    "!=", "<", ">", "<=", ">=", "<<", ">>", "<<<", ">>>", "+", "-", "*", "/", "%", "@",
];

/// `spec --format ORACLE.jsonl [--known]`: the programs the two formatters
/// lay out in two ways, but for what is known to differ, and how often each
/// known thing is met; with `--known` those programs too. It fails on any
/// other difference, on a program whose tokens or comments are not kept and
/// on one that is formatted otherwise a second time.
pub fn main(args: &[String]) {
    let Some(path) = args.first() else {
        eprintln!("usage: spec --format formatted.jsonl [--known]");
        std::process::exit(2);
    };
    let show_known = args.iter().any(|arg| arg == "--known");
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
        eprintln!("{path}: {e}");
        std::process::exit(1);
    });
    let (mut compared, mut same, mut known, mut other) = (0, 0, 0, 0);
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for row in text.lines() {
        let Ok(row) = serde_json::from_str::<Value>(row) else {
            println!("a row that is no JSON");
            other += 1;
            continue;
        };
        let of = |key: &str| row.get(key).and_then(Value::as_str).unwrap_or_default();
        let (id, source, theirs) = (of("id"), of("source"), of("formatted"));
        compared += 1;
        let ours = format(source);
        let mut wrong = Vec::new();
        if kept(source) != kept(&ours) || !Meaning::of(source).is_in(&Meaning::of(&ours)) {
            wrong.push("  its tokens, its comments or its tree are not kept".to_string());
        }
        if format(&ours) != ours {
            wrong.push("  formatted again it is another text".to_string());
        }
        let found = if ours == theirs { Vec::new() } else { differences(source, theirs, &ours) };
        for (why, shown) in &found {
            match why {
                Some(why) => {
                    *counts.entry(why).or_default() += 1;
                    if show_known {
                        println!("{id}: {why}\n{shown}");
                    }
                }
                None => wrong.push(shown.clone()),
            }
        }
        if !wrong.is_empty() {
            other += 1;
            println!("{id}\n{}", wrong.join("\n"));
        } else if found.is_empty() {
            same += 1;
        } else {
            known += 1;
        }
    }
    for (why, count) in counts {
        println!("{count:>6} {why}");
    }
    println!("compared {compared}: the same {same}, known to differ {known}, other {other}");
    if other > 0 || compared == 0 {
        std::process::exit(1);
    }
}
