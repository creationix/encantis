//! Prints the AST of a file as JSON, as `bun packages/cli/src/cli.ts ast` does.
//!
//!   ast_dump <file.ents> [StartRule]
//!   ast_dump --batch <dir>
//!
//! With `--batch`, parses every case of `<dir>/manifest.json` (written by
//! `crates/tools/parser-oracle.ts`: `[{ "id", "rule" }]`, the source in
//! `<dir>/cases/<id>.ents`) and writes `<dir>/rs/<id>.json`, the result as
//! that script writes the TypeScript parser's: `{ "ast", "errors" }`.

use std::fs;

use encantis_compiler::ast_json::{module_to_json, node_to_json};
use encantis_compiler::parser::{parse, ParseOptions, ParseResult};
use serde_json::{json, Value};

fn result_json(result: &ParseResult) -> Value {
    let ast = match (&result.module, &result.node) {
        (Some(module), _) => module_to_json(module),
        (None, Some(node)) => node_to_json(node),
        _ => Value::Null,
    };
    let errors: Vec<Value> = result
        .errors
        .iter()
        .map(|e| {
            json!({
                "message": e.message,
                "shortMessage": e.short_message,
                "span": { "start": e.span.start, "end": e.span.end },
                "expected": e.expected,
            })
        })
        .collect();
    json!({ "ast": ast, "errors": errors })
}

fn run() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--batch") {
        let dir = &args[1];
        let manifest: Value = serde_json::from_str(&fs::read_to_string(format!("{dir}/manifest.json")).unwrap()).unwrap();
        fs::create_dir_all(format!("{dir}/rs")).unwrap();
        for case in manifest.as_array().unwrap() {
            let id = case["id"].as_str().unwrap();
            let source = fs::read_to_string(format!("{dir}/cases/{id}.ents")).unwrap();
            let options = ParseOptions { file_path: None, start_rule: case["rule"].as_str().map(String::from) };
            let result = parse(&source, &options);
            fs::write(format!("{dir}/rs/{id}.json"), serde_json::to_string(&result_json(&result)).unwrap()).unwrap();
        }
        return 0;
    }
    let Some(path) = args.first() else {
        eprintln!("usage: ast_dump <file.ents> [StartRule] | --batch <dir>");
        return 2;
    };
    let source = fs::read_to_string(path).unwrap();
    let result = parse(&source, &ParseOptions { file_path: Some(path.clone()), start_rule: args.get(1).cloned() });
    if !result.errors.is_empty() {
        for error in &result.errors {
            eprintln!("{}", error.message);
        }
        return 1;
    }
    println!("{}", serde_json::to_string_pretty(&result_json(&result)["ast"]).unwrap());
    0
}

fn main() {
    // The parser recurses as deep as the source nests.
    let code = std::thread::Builder::new().stack_size(1 << 30).spawn(run).unwrap().join().unwrap();
    std::process::exit(code);
}
