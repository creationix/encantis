//! Compares the Rust checker with what the TypeScript compiler said, as
//! `bun crates/tools/oracle.ts` wrote it to target/oracle.
//!
//!   cargo run --release --example oracle_diff -- [spec|files|extra] [-v] [filter]
//!
//! A case is the same when its errors are: offsets, messages and notes, in
//! order. A panic (a part not ported yet) is counted by its message.

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use encantis_compiler::checker::{self, TypeError, TypecheckOptions};
use encantis_compiler::loader::{self, LoadOptions};
use encantis_compiler::parser::{parse, ParseOptions};
use indexmap::IndexMap;
use serde_json::{json, Value};

fn errors_json(errors: &[TypeError]) -> Value {
    Value::Array(
        errors
            .iter()
            .map(|e| {
                let mut o = serde_json::Map::new();
                o.insert("offset".into(), json!(e.offset));
                o.insert("message".into(), json!(e.message));
                if let Some(notes) = &e.notes {
                    o.insert(
                        "notes".into(),
                        Value::Array(
                            notes
                                .iter()
                                .map(|n| {
                                    let mut m = serde_json::Map::new();
                                    m.insert("offset".into(), json!(n.offset));
                                    m.insert("message".into(), json!(n.message));
                                    if let Some(p) = &n.path {
                                        m.insert("path".into(), json!(&**p));
                                    }
                                    Value::Object(m)
                                })
                                .collect(),
                        ),
                    );
                }
                Value::Object(o)
            })
            .collect(),
    )
}

/// The errors of one module given as text, as the spec runner checks it
fn check_source(content: &str) -> Value {
    let parsed = parse(content, &ParseOptions::default());
    let Some(module) = parsed.module.filter(|_| parsed.errors.is_empty()) else {
        return json!("parse error");
    };
    let options = TypecheckOptions { source: Some(content.into()), ..Default::default() };
    let result = checker::typecheck(&Rc::new(module), Some(&options));
    errors_json(&result.errors)
}

fn check_program(repo: &str, file: &str, include_tests: bool) -> Value {
    // As path.join gives it: a file of another checkout is ../.. from the repo
    let abs = loader::resolve("/", &if file.starts_with('/') { file.to_string() } else { format!("{repo}/{file}") });
    let read = |path: &str| std::fs::read_to_string(path).ok();
    let load = loader::load_module(&abs, LoadOptions { include_tests }, &read);
    let strip = |m: &str| m.replace(&format!("{repo}/"), "");
    if !load.errors.is_empty() {
        return json!({ "loadErrors": load.errors.iter().map(|e| strip(&e.message)).collect::<Vec<_>>() });
    }
    let modules: IndexMap<_, _> = load
        .modules
        .iter()
        .map(|(path, m)| (path.as_str().into(), checker::LoadedModule { module: m.module.clone(), source: Some(m.source.clone()) }))
        .collect();
    let options = TypecheckOptions { include_tests: Some(include_tests), ..Default::default() };
    let result = checker::typecheck_program(&modules, &abs, Some(&options));
    let mut errors = errors_json(&result.errors);
    for e in errors.as_array_mut().unwrap() {
        let m = strip(e["message"].as_str().unwrap());
        e["message"] = json!(m);
    }
    json!({ "loadErrors": [], "errors": errors })
}

fn panic_text(p: Box<dyn std::any::Any + Send>) -> String {
    let text = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "panic".into());
    text.lines().next().unwrap_or("").chars().take(110).collect()
}

fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let verbose = args.iter().any(|a| a == "-v");
    let words: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
    let mode = words.first().map(|s| s.as_str()).unwrap_or("spec");
    let filter = words.get(1).map(|s| s.as_str());
    let repo = std::env::current_dir().unwrap().to_string_lossy().to_string();
    std::panic::set_hook(Box::new(|_| {}));
    let (mut same, mut differ, mut panicked) = (0, 0, 0);
    let mut panics: BTreeMap<String, usize> = BTreeMap::new();
    let mut report = |name: &str, want: &Value, got: Result<Value, String>| match got {
        Ok(got) if &got == want => same += 1,
        Ok(got) => {
            differ += 1;
            if verbose {
                println!("DIFFER {name}\n  ts:   {want}\n  rust: {got}");
            } else {
                println!("DIFFER {name}");
            }
        }
        Err(text) => {
            panicked += 1;
            if verbose {
                println!("PANIC {name}: {text}");
            }
            *panics.entry(text).or_default() += 1;
        }
    };
    if mode == "spec" {
        let text = std::fs::read_to_string("target/oracle/spec.json").expect("run bun crates/tools/oracle.ts first");
        let cases: Vec<Value> = serde_json::from_str(&text).unwrap();
        for case in &cases {
            let name = format!("{}:{}", case["file"].as_str().unwrap(), case["line"]);
            if case["rule"] != "Module" || filter.is_some_and(|f| !name.contains(f)) {
                continue;
            }
            let Some(want) = case["ts"].get("errors") else { continue };
            let content = case["content"].as_str().unwrap();
            let got = catch_unwind(AssertUnwindSafe(|| check_source(content))).map_err(panic_text);
            report(&name, want, got);
            for twin in case["expectations"].as_array().unwrap() {
                let Some(want) = twin.get("ts").and_then(|t| t.get("errors")) else { continue };
                let content = twin["content"].as_str().unwrap();
                let got = catch_unwind(AssertUnwindSafe(|| check_source(content))).map_err(panic_text);
                report(&format!("{name} twin"), want, got);
            }
        }
    } else {
        let text = std::fs::read_to_string(format!("target/oracle/{mode}.json")).expect("run bun crates/tools/oracle.ts first");
        let files: Vec<Value> = serde_json::from_str(&text).unwrap();
        for file in &files {
            let name = file["file"].as_str().unwrap();
            if filter.is_some_and(|f| !name.contains(f)) {
                continue;
            }
            for (key, include_tests) in [("plain", false), ("tests", true)] {
                let ts = &file[key];
                let mut want = json!({ "loadErrors": ts["loadErrors"] });
                if let Some(errors) = ts.get("errors") {
                    want["errors"] = errors.clone();
                }
                let got = catch_unwind(AssertUnwindSafe(|| check_program(&repo, name, include_tests))).map_err(panic_text);
                report(&format!("{name} ({key})"), &want, got);
            }
        }
    }
    let mut by_count: Vec<_> = panics.into_iter().collect();
    by_count.sort_by(|a, b| b.1.cmp(&a.1));
    for (text, n) in by_count.iter().take(40) {
        println!("{n:5} panics: {text}");
    }
    println!("same {same}, differ {differ}, panicked {panicked}");
}

fn main() {
    // The compiler recurses as deep as the source nests.
    std::thread::Builder::new().stack_size(1 << 30).spawn(run).unwrap().join().unwrap();
}
