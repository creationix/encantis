//! A rename leaves the program as it was, or is refused: in programs of the
//! spec, each written as two files, every name that either declares, to a new
//! name and to ones that the program has. With a line that does not read,
//! nothing is renamed but what is renamed in the program without that.
//! `RENAMES=1` takes every program, and not one in 20.

use std::collections::{BTreeSet, HashMap};

use encantis_core::diag::Severity;
use encantis_core::load::{is_source, Given, Loader};
use encantis_core::sema::names::{Named, Names, Thing};
use encantis_core::syntax::ast::{Decl, DeclKind, Param, ParamKind, StmtKind};
use encantis_core::syntax::lexer::{lex, Tok, Token};
use encantis_core::syntax::parser::is_primitive;
use encantis_core::syntax::walk::Part;
use encantis_core::syntax::{ast, parse};
use encantis_core::wasm::emit::emit;
use encantis_core::{compile, compile_sources, Compiled, Options};
use encantis_lsp::{Server, FIND_FILES};
use encantis_tools::format_diff::programs;
use encantis_tools::fuzz::rng::Rng;
use encantis_tools::spec::{all_cases, repo_root, Case};
use encantis_tools::split::split;
use serde_json::{json, Value};

/// The files of a program, its entry first: each its path and its text.
type Files = [(&'static str, String); 2];

/// Of how many programs one is taken.
fn step() -> usize {
    std::env::var("RENAMES").ok().and_then(|n| n.parse().ok()).unwrap_or(20)
}

/// The first thing that is wrong with a program.
fn refused(compiled: &Compiled) -> Option<String> {
    compiled.diagnostics.iter().find(|one| one.severity != Severity::Warning).map(|one| one.message.clone())
}

/// What the program is, and what each of its names stands for, in its tests
/// too: or what is wrong with it.
fn module(files: &Files) -> Result<(Vec<u8>, Vec<Thing>), String> {
    let compiled = |tests: bool| {
        let mut loader = Loader::new(files[0].0, tests);
        while let Some(path) = loader.wanted().first().cloned() {
            let file = files.iter().find(|(of, _)| *of == path);
            loader.give(&path, file.map(|(_, text)| Given { text: text.clone(), is: path.clone() }));
        }
        let sources = loader.finish().map_err(|errors| errors[0].message.clone())?;
        let compiled = compile_sources(&sources, Options { tests, ..Options::default() });
        refused(&compiled).map_or(Ok(compiled), Err)
    };
    // (the module of the tests says where each assertion is)
    let module = compiled(false)?.module.ok_or("there is no module")?;
    Ok((emit(&module), meaning(&compiled(true)?.names)))
}

/// What each name stands for, in order: what is declared is told by which of
/// the names declares it.
fn meaning(names: &Names) -> Vec<Thing> {
    let mut all: Vec<&Named> = names.all.iter().collect();
    all.sort_by_key(|name| name.label);
    let declares = |(i, name): (usize, &&Named)| (name.thing == Thing::Declared(name.at.start)).then_some((name.thing, i as u32));
    let declared: HashMap<Thing, u32> = all.iter().enumerate().filter_map(declares).collect();
    all.iter().map(|name| declared.get(&name.thing).map_or(name.thing, |&i| Thing::Declared(i))).collect()
}

/// The names that a text writes.
fn words(text: &str) -> Vec<Token> {
    lex(text).into_iter().filter(|token| matches!(token.kind, Tok::Ident | Tok::TypeIdent)).collect()
}

fn is_type(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
}

/// A name that no program has, and some others to give in the place of one.
fn others<'a>(name: &str, words: &BTreeSet<&'a str>, some: usize, rng: &mut Rng) -> Vec<&'a str> {
    let fit: Vec<&str> = words.iter().copied().filter(|word| *word != name && is_type(word) == is_type(name)).collect();
    let picked = (0..some).filter(|_| !fit.is_empty()).map(|_| *rng.pick(&fit)).collect::<Vec<_>>();
    [if is_type(name) { "Renamed" } else { "renamed" }].into_iter().chain(picked).collect()
}

/// The server with one file of a program open, and the other on the disk.
struct Editor<'a> {
    server: Server,
    files: &'a Files,
}

impl Editor<'_> {
    fn new(files: &Files, open: usize) -> Editor<'_> {
        let mut server = Server::new();
        let message = |method: &str, params: Value| json!({ "jsonrpc": "2.0", "id": 0, "method": method, "params": params });
        server.handle(message("initialize", json!({ "capabilities": {}, "workspaceFolders": [{ "uri": "file:///" }] })));
        let document = json!({ "uri": format!("file://{}", files[open].0), "version": 0, "text": files[open].1 });
        let mut opened = message("textDocument/didOpen", json!({ "textDocument": document }));
        opened.as_object_mut().expect("a message").remove("id");
        server.handle(opened);
        Editor { server, files }
    }

    /// The edits that give what is named at a place another name, or what
    /// came back where there are none.
    fn renamed(&mut self, open: usize, at: u32, new: &str) -> Result<Value, Value> {
        let uri = |file: usize| format!("file://{}", self.files[file].0);
        let (_, text) = &self.files[open];
        let before = &text[..at as usize];
        let character = before.rsplit('\n').next().unwrap_or_default().encode_utf16().count();
        let position = json!({ "line": before.matches('\n').count(), "character": character });
        let params = json!({ "textDocument": { "uri": uri(open) }, "position": position, "newName": new });
        let mut said = self.server.handle(json!({ "jsonrpc": "2.0", "id": 0, "method": "textDocument/rename", "params": params }));
        while said[0]["method"].is_string() {
            let file = |file: usize| json!({ "text": self.files[file].1, "uri": uri(file) });
            let answer = |asked: &Value| match asked["method"] == FIND_FILES {
                true => json!([uri(0), uri(1)]),
                false => (0..2).find(|&file| asked["params"]["uri"] == uri(file)).map_or(Value::Null, file),
            };
            let answers: Vec<Value> = said.iter().map(|one| json!({ "jsonrpc": "2.0", "id": one["id"], "result": answer(one) })).collect();
            said = answers.into_iter().flat_map(|answer| self.server.handle(answer)).collect();
        }
        said[0]["result"]["changes"].get(uri(open)).cloned().ok_or_else(|| said[0].clone())
    }
}

/// A text with edits made to it.
fn edited(text: &str, edits: &Value) -> String {
    let starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)).collect();
    let offset = |place: &Value| {
        let (line, mut units) = (starts[place["line"].as_u64().expect("a line") as usize], place["character"].as_u64().expect("a place"));
        line + text[line..]
            .chars()
            .take_while(|c| {
                let inside = units > 0;
                units = units.saturating_sub(c.len_utf16() as u64);
                inside
            })
            .map(char::len_utf8)
            .sum::<usize>()
    };
    let mut out = text.to_string();
    for edit in edits.as_array().expect("edits").iter().rev() {
        let range = offset(&edit["range"]["start"])..offset(&edit["range"]["end"]);
        out.replace_range(range, edit["newText"].as_str().expect("a text"));
    }
    out
}

#[test]
fn a_rename_in_one_file_is_right_for_both() {
    encantis_cli::with_stack(|| {
        let cases = all_cases(&repo_root()).expect("the spec reads");
        let (mut programs, mut renamed, mut refused) = (0, [0, 0], [0, 0]);
        let mut wrong = Vec::new();
        let whole = |case: &&(usize, &Case)| case.1.rule() == "Module" && case.1.files.is_empty();
        for (i, case) in cases.iter().enumerate().filter(|one| whole(&one)).step_by(step()) {
            let mut rng = Rng::of(0, i as u64);
            let Some(split) = split(&case.block.content, &mut rng) else { continue };
            let files: Files = [("/main.ents", split.main.clone()), ("/lib.ents", split.lib.clone())];
            let Ok(before) = module(&files) else { continue };
            programs += 1;
            let language = ["len", "ptr", "test", "assert", "unreachable", "brand"];
            let words: BTreeSet<&str> =
                files.iter().flat_map(|(_, text)| words(text).into_iter().map(|word| word.span.text(text))).chain(language).collect();
            for open in 0..2 {
                let mut editor = Editor::new(&files, open);
                // (an import is all that it says something of, and is no error)
                let said = editor.server.idle().expect("what it says of a file")["params"]["diagnostics"].take();
                if said.as_array().expect("a list").iter().any(|one| one["severity"] == 1) {
                    wrong.push(format!("{} {}: {said}\n{}", case.id(), files[open].0, files[open].1));
                }
                let names = compile(&files[open].1, Options { tests: true, ..Options::default() }).names.declared;
                let names: Vec<(u32, &str)> = names.iter().map(|one| (one.at.start, one.at.text(&files[open].1))).collect();
                let twice = |name: &str| names.iter().filter(|(_, other)| *other == name).count() > 1;
                let generic = files.iter().any(|(_, text)| text.contains("(comptime "));
                for &(at, name) in &names {
                    for (n, new) in others(name, &words, 2, &mut rng).into_iter().enumerate() {
                        let has = n.min(1);
                        let Ok(edits) = editor.renamed(open, at, new) else {
                            refused[has] += 1;
                            continue;
                        };
                        renamed[has] += 1;
                        let mut after = files.clone();
                        after[open].1 = edited(&files[open].1, &edits);
                        let why = match module(&after) {
                            Ok(after) if after.1 != before.1 => "another meaning".to_string(),
                            // (two variables of one name may have one register,
                            // and instances are in the order of their names)
                            Ok(after) if after.0 == before.0 || has == 1 || twice(name) || generic => continue,
                            Ok(_) => "another module".to_string(),
                            Err(why) => why,
                        };
                        let (main, lib) = (&after[0].1, &after[1].1);
                        wrong.push(format!("{} {name} to {new} in {}: {why}\n{main}//// lib.ents\n{lib}", case.id(), files[open].0));
                    }
                }
            }
        }
        eprintln!(
            "{programs} programs; to a new name {} renamed, {} refused; to one it has {} and {}",
            renamed[0], refused[0], renamed[1], refused[1]
        );
        assert!(wrong.is_empty(), "{} answers are wrong:\n{}", wrong.len(), wrong[..wrong.len().min(20)].join("\n---\n"));
        assert!(programs > 800 / step() && renamed[0] > 8 * programs && refused[1] > programs, "{programs} {renamed:?} {refused:?}");
    });
}

/// A line that does not read, made of one that does: where it is broken, and
/// how much is written there before the rest of the line, if that is left.
fn broken(line: &str, rng: &mut Rng) -> (String, u64, Option<u64>) {
    let inside = |at: usize| line[..at].ends_with(is_word) && line[at..].starts_with(is_word);
    let places: Vec<usize> = (1..=line.len()).filter(|&at| !line[..at].trim().is_empty() && !inside(at)).collect();
    let at = *rng.pick(&places);
    let more = *rng.pick(&["\"", "'", "/*", "(", ")", " = = ", " \"", ""]);
    let rest = ![" \"", ""].contains(&more);
    let text = line[..at].to_string() + more + if rest { &line[at..] } else { "" };
    (text, at as u64, rest.then_some(more.len() as u64))
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

#[test]
fn a_rename_beside_a_line_that_does_not_read_is_that_of_the_whole_text() {
    encantis_cli::with_stack(|| {
        let (mut renamed, mut refused) = (0, 0);
        let mut wrong = Vec::new();
        let whole = programs(&repo_root()).into_iter().filter(|one| (100..12000).contains(&one.source.len())).step_by(step());
        for (i, program) in whole.enumerate() {
            let (text, mut rng) = (program.source, Rng::of(0, i as u64));
            if self::refused(&compile(&text, Options { tests: true, ..Options::default() })).is_some() {
                continue;
            }
            let lines: Vec<&str> = text.lines().collect();
            let code = |line: &usize| lines[*line].is_ascii() && lines[*line].trim().len() > 5 && !lines[*line].trim().starts_with("//");
            let code: Vec<usize> = (0..lines.len()).filter(code).collect();
            let line = *rng.pick(&code);
            let (other, place, by) = broken(lines[line], &mut rng);
            let with = |line_is: &str| {
                lines.iter().enumerate().map(|(i, one)| if i == line { line_is } else { one }.to_string() + "\n").collect::<String>()
            };
            let files = |text: String| [("/main.ents", text), ("/lib.ents", String::new())];
            let (before, after) = (files(with(lines[line])), files(with(&other)));
            let (mut there, mut here) = (Editor::new(&before, 0), Editor::new(&after, 0));
            let from: u32 = lines[..line].iter().map(|line| line.len() as u32 + 1).sum();
            let to = from + lines[line].len() as u32;
            let named = words(&text);
            let all: BTreeSet<&str> = named.iter().map(|word| word.span.text(&text)).collect();
            // (a name whose declaration is taken away is another one, and what
            // is left of a line that is cut goes on in the next. `test` and
            // `assert` may be names behind it)
            let cut = lines[line..].iter().take(2).flat_map(|line| line.split(|c| !is_word(c))).collect::<BTreeSet<_>>();
            let gone = |name: &str| by.is_none() && cut.contains(name);
            let is_asked = |name: &str| !gone(name) && !["test", "assert"].contains(&name);
            let asked = |word: &&Token| (word.span.end < from || word.span.start > to) && is_asked(word.span.text(&text));
            let named: Vec<&Token> = named.iter().filter(asked).collect();
            for _ in 0..10.min(named.len()) {
                let word = rng.pick(&named).span;
                let at = if word.start > to { word.start + other.len() as u32 - lines[line].len() as u32 } else { word.start };
                for new in others(word.text(&text), &all, 1, &mut rng) {
                    let Ok(edits) = here.renamed(0, at, new) else {
                        refused += 1;
                        continue;
                    };
                    renamed += 1;
                    let why = match there.renamed(0, word.start, new) {
                        // (what the break takes away, no name can meet)
                        Err(_) if by.is_none() => continue,
                        Err(why) => why["error"]["message"].to_string(),
                        Ok(there) if edits != moved(&there, line, place, by) => "the edits are others".to_string(),
                        Ok(_) => continue,
                    };
                    wrong.push(format!("{} {} to {new}, line {}: {why}\n{}", program.id, word.text(&text), line + 1, after[0].1));
                }
            }
        }
        eprintln!("{renamed} renamed, {refused} refused");
        assert!(wrong.is_empty(), "{} answers are wrong:\n{}", wrong.len(), wrong[..wrong.len().min(20)].join("\n---\n"));
        assert!(renamed > 8000 / step() && refused > renamed, "{renamed} {refused}");
    });
}

/// Edits of a text, as they are where one of its lines is broken.
fn moved(edits: &Value, line: usize, place: u64, by: Option<u64>) -> Value {
    let moved = |mut edit: Value| {
        if edit["range"]["start"]["line"] == line && edit["range"]["start"]["character"].as_u64() >= Some(place) {
            for end in ["start", "end"] {
                edit["range"][end]["character"] = json!(edit["range"][end]["character"].as_u64()? + by?);
            }
        }
        Some(edit)
    };
    edits.as_array().expect("edits").iter().cloned().filter_map(moved).collect()
}

/// A rename is given where the compiler has said of every place that writes
/// the name what it is there. So it says it of every one that a program has,
/// but the words of the language and what an import of the host takes.
#[test]
fn every_word_of_a_program_is_known() {
    encantis_cli::with_stack(|| {
        let (mut all, mut left) = (0, Vec::new());
        for program in programs(&repo_root()) {
            let text = &program.source;
            let compiled = compile(text, Options { tests: true, ..Options::default() });
            let (Ok(tree), None) = (parse(text), refused(&compiled)) else { continue };
            let known: BTreeSet<u32> = compiled.names.all.iter().map(|name| name.at.start).collect();
            let (mut language, mut host) = (BTreeSet::new(), Vec::new());
            tree.every(&mut |part| match part {
                Part::Param(Param { kind: ParamKind::Type { classes, .. }, .. }) => {
                    language.extend(classes.iter().map(|class| class.span.start))
                }
                Part::Decl(Decl { kind: DeclKind::Test(_), span }) | Part::Stmt(ast::Stmt { kind: StmtKind::Assert(_), span }) => {
                    language.insert(span.start);
                }
                Part::Decl(Decl { kind: DeclKind::Import(import), span }) if !is_source(&import.module.bytes) => host.push(*span),
                _ => {}
            });
            for word in words(text) {
                all += 1;
                let (at, name) = (word.span.start, word.span.text(text));
                let of_language = is_primitive(name) || ["brand", "unreachable"].contains(&name) || language.contains(&at);
                if !known.contains(&at) && !of_language && !host.iter().any(|import| import.start < at && at < import.end) {
                    left.push(format!("{} {name}: {}", program.id, text[..at as usize].lines().count()));
                }
            }
        }
        assert!(left.is_empty() && all > 50000, "{all} {}", left.join("\n"));
    });
}
