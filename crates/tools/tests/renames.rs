//! A rename in one file of a program of two leaves the program as it was,
//! or is refused, and the server finds no error in either file: in programs
//! of the spec, each written as two files, every name that either declares.
//! `RENAMES=1` takes every program, and not one in 20.

use encantis_core::load::{Given, Loader};
use encantis_core::wasm::emit::emit;
use encantis_core::{compile, compile_sources, Options};
use encantis_lsp::{Server, FIND_FILES};
use encantis_tools::fuzz::rng::Rng;
use encantis_tools::spec::{all_cases, repo_root};
use encantis_tools::split::split;
use serde_json::{json, Value};

/// The files of a program, its entry first: each its path and its text.
type Files = [(&'static str, String); 2];

/// What the program is, or what is wrong with it.
fn module(files: &Files) -> Result<Vec<u8>, String> {
    let mut loader = Loader::new(files[0].0, false);
    while let Some(path) = loader.wanted().first().cloned() {
        let file = files.iter().find(|(of, _)| *of == path);
        loader.give(&path, file.map(|(_, text)| Given { text: text.clone(), is: path.clone() }));
    }
    let sources = loader.finish().map_err(|errors| errors[0].message.clone())?;
    let compiled = compile_sources(&sources, Options::default());
    compiled.module.map(|module| emit(&module)).ok_or_else(|| compiled.diagnostics[0].message.clone())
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

    /// The edits that give what is named at a place another name.
    fn renamed(&mut self, open: usize, at: u32, new: &str) -> Option<Value> {
        let uri = |file: usize| format!("file://{}", self.files[file].0);
        let (_, text) = &self.files[open];
        let before = &text[..at as usize];
        let character = before.rsplit('\n').next().unwrap_or_default().encode_utf16().count();
        let position = json!({ "line": before.matches('\n').count(), "character": character });
        let params = json!({ "textDocument": { "uri": uri(open) }, "position": position, "newName": new });
        let mut said = self.server.handle(json!({ "jsonrpc": "2.0", "id": 0, "method": "textDocument/rename", "params": params }));
        while said[0]["method"].is_string() {
            let answer = |asked: &Value| match asked["method"] == FIND_FILES {
                true => json!([uri(0), uri(1)]),
                false => (0..2)
                    .find(|&file| asked["params"]["uri"] == uri(file))
                    .map_or(Value::Null, |file| json!({ "text": self.files[file].1, "uri": uri(file) })),
            };
            let answers: Vec<Value> = said.iter().map(|one| json!({ "jsonrpc": "2.0", "id": one["id"], "result": answer(one) })).collect();
            said = answers.into_iter().flat_map(|answer| self.server.handle(answer)).collect();
        }
        Some(said[0]["result"]["changes"].get(uri(open))?.clone())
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
        let step = std::env::var("RENAMES").ok().and_then(|n| n.parse().ok()).unwrap_or(20);
        let cases = all_cases(&repo_root()).expect("the spec reads");
        let (mut programs, mut renamed, mut refused) = (0, 0, 0);
        let mut wrong = Vec::new();
        let whole = |case: &&(usize, &encantis_tools::spec::Case)| case.1.rule() == "Module" && case.1.files.is_empty();
        for (i, case) in cases.iter().enumerate().filter(|one| whole(&one)).step_by(step) {
            let Some(split) = split(&case.block.content, &mut Rng::of(0, i as u64)) else { continue };
            let files: Files = [("/main.ents", split.main.clone()), ("/lib.ents", split.lib.clone())];
            let Ok(before) = module(&files) else { continue };
            programs += 1;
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
                for &(at, name) in &names {
                    let new = if name.starts_with(|c: char| c.is_ascii_uppercase()) { "Renamed" } else { "renamed" };
                    let Some(edits) = editor.renamed(open, at, new) else {
                        refused += 1;
                        continue;
                    };
                    renamed += 1;
                    let mut after = files.clone();
                    after[open].1 = edited(&files[open].1, &edits);
                    let why = match module(&after) {
                        // (two variables of one name may have one register, and
                        // instances are in the order of their names)
                        Ok(after) if after == before || twice(name) || split.main.contains("(comptime ") => continue,
                        Ok(_) => "another module".to_string(),
                        Err(why) => why,
                    };
                    wrong.push(format!("{} {name} in {}: {why}\n{}//// lib.ents\n{}", case.id(), files[open].0, after[0].1, after[1].1));
                }
            }
        }
        eprintln!("{programs} programs, {renamed} renamed, {refused} refused");
        assert!(wrong.is_empty(), "{} answers are wrong:\n{}", wrong.len(), wrong[..wrong.len().min(20)].join("\n---\n"));
        assert!(programs > 1000 / step && renamed > 10 * programs && refused > programs, "{programs} {renamed} {refused}");
    });
}
