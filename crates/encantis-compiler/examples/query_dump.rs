//! Compares the Rust editor modules (meta, queries, formatter) with what the
//! TypeScript ones said, as `bun crates/tools/query-oracle.ts` wrote it to
//! target/oracle/queries.jsonl: every case of that file is answered again
//! here, as the CLI answers it (`checkedInProgram` of packages/cli/src/cli.ts),
//! and the two answers are compared.
//!
//!   cargo run --release --example query_dump -- [-v] [--file <jsonl>] [--cmd <cmd>] [filter]
//!
//! `filter`: only the files whose path holds it. `-v`: every difference, not
//! the first few of each command.
//!
//! With `--ask <cmd> <file> [offset]` it answers one question instead and
//! prints the answer (meta, symbols, fmt, hover, definition, references,
//! signature, rename): the call paths of the CLI's commands.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::rc::Rc;

use encantis_compiler::ast::Module;
use encantis_compiler::checker::{self, TypeCheckResult, TypecheckOptions};
use encantis_compiler::formatter::format_encantis;
use encantis_compiler::instances;
use encantis_compiler::loader::{self, LoadOptions};
use encantis_compiler::meta::{build_meta, MetaOptions};
use encantis_compiler::parser::{parse, ParseOptions};
use encantis_compiler::queries::{self, Location, SymbolInfo};
use indexmap::IndexMap;
use serde_json::{json, Map, Value};

fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

// Every file under a directory, at any depth
fn list(dir: &str) -> Vec<String> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return found };
    for entry in entries.flatten() {
        let path = entry.path();
        let text = path.to_string_lossy().to_string();
        if path.is_dir() {
            found.extend(list(&text));
        } else {
            found.push(text);
        }
    }
    found
}

/// A file and its check for the queries: as part of its program where it
/// imports other source files and they can be read, so that what it imports
/// is known; else on its own, by the signatures its imports write.
struct Checked {
    module: Rc<Module>,
    check: TypeCheckResult,
    sources: Option<IndexMap<String, Rc<str>>>,
}

fn checked_in_program(file: &str, parsed: Rc<Module>) -> Checked {
    if !loader::get_source_imports(&parsed, true).is_empty() {
        let load = loader::load_module(file, LoadOptions { include_tests: true }, &read);
        if load.errors.is_empty() {
            let modules = encantis_compiler::codegen::checker_modules(&load.modules);
            let options = TypecheckOptions { include_tests: Some(true), ..Default::default() };
            let mut check = checker::typecheck_program(&modules, &load.entry.path, Some(&options));
            if let Some(result) = check.results.shift_remove(load.entry.path.as_str()) {
                let sources = load.modules.iter().map(|(path, loaded)| (path.clone(), loaded.source.clone())).collect();
                return Checked { module: load.entry.module.clone(), check: result, sources: Some(sources) };
            }
        }
    }
    let check = checker::typecheck(&parsed, None);
    Checked { module: parsed, check, sources: None }
}

fn location(l: &Location) -> Value {
    json!({ "offset": l.offset, "length": l.length })
}

fn symbols_json(symbols: &[SymbolInfo]) -> Value {
    Value::Array(symbols.iter().map(SymbolInfo::to_json).collect())
}

fn answer(cmd: &str, source: &str, checked: &Checked, at: u64) -> Value {
    let (module, check) = (&checked.module, &checked.check);
    match cmd {
        "hover" => match queries::hover(source, module, check, at) {
            Some(r) => json!({ "json": r.to_json(), "text": queries::hover_text(&r) }),
            None => Value::Null,
        },
        "definition" => match queries::goto_definition(source, module, check, at) {
            Some(r) => json!({ "name": r.name, "location": location(&r.location) }),
            None => Value::Null,
        },
        "references" => match queries::find_references(source, module, check, at) {
            Some(r) => {
                let mut o = Map::new();
                o.insert("definition".into(), location(&r.definition));
                o.insert("references".into(), Value::Array(r.references.iter().map(location).collect()));
                if let Some(elsewhere) = &r.elsewhere {
                    o.insert("elsewhere".into(), Value::Array(elsewhere.iter().map(|e| json!({ "path": e.path, "offset": e.offset, "label": e.label, "length": e.length })).collect()));
                }
                Value::Object(o)
            }
            None => Value::Null,
        },
        "signature" => queries::signature_help(source, module, check, at).map_or(Value::Null, |r| r.to_json()),
        "rename" => match queries::rename(source, module, check, at) {
            Some(r) => {
                let mut o = Map::new();
                o.insert("oldName".into(), json!(r.old_name));
                let locations = r.locations.iter().map(|l| if l.field { json!({ "offset": l.offset, "length": l.length, "field": true }) } else { json!({ "offset": l.offset, "length": l.length }) });
                o.insert("locations".into(), Value::Array(locations.collect()));
                if let Some(refused) = &r.refused {
                    o.insert("refused".into(), json!(refused));
                }
                if let Some(field) = r.field {
                    o.insert("field".into(), json!(field));
                }
                Value::Object(o)
            }
            None => Value::Null,
        },
        _ => json!({ "unknown": cmd }),
    }
}

fn meta_of(file: &str, source: &str, checked: &Checked) -> Value {
    let name = file.rsplit('/').next().unwrap_or(file);
    let src_path = format!("file://./{name}");
    let options = MetaOptions { src_path: Some(&src_path), check_result: Some(&checked.check), sources: checked.sources.as_ref() };
    match build_meta(&checked.module, source, Some(&options)) {
        Ok(meta) => json!(meta.to_json_string()),
        Err(e) => json!({ "threw": e }),
    }
}

#[derive(Default)]
struct Tally {
    compared: usize,
    same: usize,
    shown: usize,
}

struct Run {
    repo: String,
    verbose: bool,
    tallies: BTreeMap<String, Tally>,
}

impl Run {
    fn compare(&mut self, cmd: &str, file: &str, at: Option<u64>, got: &Value, want: &Value) {
        let tally = self.tallies.entry(cmd.to_string()).or_default();
        tally.compared += 1;
        // Written out, so that the order of an object's keys counts
        let (got_text, want_text) = (got.to_string(), want.to_string());
        if got_text == want_text {
            tally.same += 1;
            return;
        }
        tally.shown += 1;
        if self.verbose || tally.shown <= 5 {
            let place = at.map_or(String::new(), |at| format!(" @{at}"));
            if let (Some(got), Some(want)) = (got.as_str(), want.as_str()) {
                println!("--- {cmd} {file}{place}");
                let (got, want): (Vec<&str>, Vec<&str>) = (got.lines().collect(), want.lines().collect());
                let first = (0..got.len().max(want.len())).find(|i| got.get(*i) != want.get(*i)).unwrap_or(0);
                for i in first.saturating_sub(2)..(first + 6).min(got.len().max(want.len())) {
                    if got.get(i) == want.get(i) {
                        println!("       {}", got.get(i).unwrap_or(&""));
                    } else {
                        println!("  rust {}\n    ts {}", got.get(i).unwrap_or(&"<end>"), want.get(i).unwrap_or(&"<end>"));
                    }
                }
            } else {
                println!("--- {cmd} {file}{place}\n  rust {got_text}\n    ts {want_text}");
            }
        }
    }

    fn file(&mut self, file: &str, records: &[Value], only: Option<&str>) {
        let abs = if file.starts_with('/') { file.to_string() } else { format!("{}/{file}", self.repo) };
        let wanted = |cmd: &str| only.is_none_or(|only| only == cmd);
        // A block of a document: its source is in the record
        if let Some(source) = records[0].get("source").and_then(Value::as_str) {
            for record in records {
                if wanted("fmt") {
                    self.compare("fmt", file, None, &json!(format_encantis(source)), &record["out"]);
                }
            }
            return;
        }
        if records[0]["cmd"] == "workspace" {
            for record in records.iter().filter(|_| wanted("workspace")) {
                let symbols = queries::workspace_symbols(&abs, record["query"].as_str(), &list, &read);
                self.compare("workspace", file, None, &symbols_json(&symbols), &record["out"]);
            }
            return;
        }
        let Some(source) = read(&abs) else {
            println!("cannot read {abs}");
            return;
        };
        let mut checked: Option<Checked> = None;
        for record in records {
            let cmd = record["cmd"].as_str().unwrap_or("");
            if cmd == "fmt" {
                if wanted("fmt") {
                    self.compare("fmt", file, None, &json!(format_encantis(&source)), &record["out"]);
                }
                continue;
            }
            if cmd == "parse" {
                let parsed = parse(&source, &ParseOptions { file_path: Some(abs.clone()), ..Default::default() });
                self.compare("parse", file, None, &json!(if parsed.errors.is_empty() && parsed.module.is_some() { "ok" } else { "error" }), &record["out"]);
                continue;
            }
            if !wanted(cmd) {
                continue;
            }
            if checked.is_none() {
                let parsed = parse(&source, &ParseOptions { file_path: Some(abs.clone()), ..Default::default() });
                let Some(module) = parsed.module.filter(|_| parsed.errors.is_empty()) else {
                    self.compare("parse", file, None, &json!("error"), &json!("ok"));
                    return;
                };
                checked = Some(checked_in_program(&abs, Rc::new(module)));
            }
            let checked = checked.as_ref().expect("checked");
            let got = instances::cached(&checked.module, &checked.check, || match cmd {
                "meta" => meta_of(file, &source, checked),
                "symbols" => symbols_json(&queries::document_symbols(&source, &checked.module, &checked.check)),
                _ => answer(cmd, &source, checked, record["at"].as_u64().unwrap_or(0)),
            });
            self.compare(cmd, file, record["at"].as_u64(), &got, &record["out"]);
        }
    }
}

fn ask(args: &[String]) {
    let (cmd, file) = (args[0].as_str(), args[1].as_str());
    let abs = std::fs::canonicalize(file).map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| file.to_string());
    let source = read(&abs).expect("the file can be read");
    if cmd == "fmt" {
        print!("{}", format_encantis(&source));
        return;
    }
    let parsed = parse(&source, &ParseOptions { file_path: Some(abs.clone()), ..Default::default() });
    let Some(module) = parsed.module.filter(|_| parsed.errors.is_empty()) else {
        eprintln!("{}", parsed.errors[0].message);
        std::process::exit(1);
    };
    let checked = checked_in_program(&abs, Rc::new(module));
    let out = match cmd {
        "meta" => meta_of(file, &source, &checked),
        "symbols" => symbols_json(&queries::document_symbols(&source, &checked.module, &checked.check)),
        _ => answer(cmd, &source, &checked, args.get(2).and_then(|a| a.parse().ok()).unwrap_or(0)),
    };
    match out.as_str() {
        Some(text) => println!("{text}"),
        None => println!("{out}"),
    }
}

fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(at) = args.iter().position(|a| a == "--ask") {
        return ask(&args[at + 1..]);
    }
    let repo = std::env::current_dir().unwrap().to_string_lossy().to_string();
    let mut verbose = false;
    let mut path = format!("{repo}/target/oracle/queries.jsonl");
    let mut only: Option<String> = None;
    let mut filter: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-v" => verbose = true,
            "--file" => {
                i += 1;
                path = args[i].clone();
            }
            "--cmd" => {
                i += 1;
                only = Some(args[i].clone());
            }
            other => filter = Some(other.to_string()),
        }
        i += 1;
    }
    let file = std::fs::File::open(&path).unwrap_or_else(|_| panic!("{path}: run `bun crates/tools/query-oracle.ts` first"));
    let mut run = Run { repo, verbose, tallies: BTreeMap::new() };
    // The cases of one file follow each other
    let mut group: Vec<Value> = Vec::new();
    let flush = |group: &mut Vec<Value>, run: &mut Run| {
        if let Some(first) = group.first() {
            let name = first["file"].as_str().unwrap_or("").to_string();
            if filter.as_ref().is_none_or(|f| name.contains(f.as_str())) {
                run.file(&name, group, only.as_deref());
            }
        }
        group.clear();
    };
    for line in BufReader::new(file).lines() {
        let record: Value = serde_json::from_str(&line.expect("a line")).expect("a JSON record");
        let apart = group.first().is_some_and(|first| first["file"] != record["file"] || (first["cmd"] == "workspace") != (record["cmd"] == "workspace"));
        if apart {
            flush(&mut group, &mut run);
        }
        group.push(record);
    }
    flush(&mut group, &mut run);
    let mut differ = 0;
    for (cmd, tally) in &run.tallies {
        println!("{cmd}: {} of {} identical", tally.same, tally.compared);
        differ += tally.compared - tally.same;
    }
    if differ > 0 {
        std::process::exit(1);
    }
}

fn main() {
    // The compiler recurses as deep as the source nests.
    std::thread::Builder::new().stack_size(1 << 30).spawn(run).unwrap().join().unwrap();
}
