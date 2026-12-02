//! Compares the Rust editor modules (meta, queries, formatter) with what the
//! TypeScript ones said, as `bun crates/tools/query-oracle.ts` wrote it to
//! target/oracle/queries.jsonl: every case of that file is answered again
//! here, as the CLI answers it (`checkedInProgram` of packages/cli/src/cli.ts),
//! and the two answers are compared. Run from the repository's root.
//!
//!   cargo run --release --example query_dump -- [-v] [--file <jsonl>] [--cmd <cmd>] [filter]
//!
//! `filter`: only the files whose path holds it. `-v`: every difference, not
//! the first few of each command.
//!
//! With `--ask <cmd> <file> [offset]` it answers one question instead and
//! prints the answer (meta, symbols, fmt, hover, definition, references,
//! signature, rename): the call paths of the CLI's commands.

#[path = "../tests/support/replay.rs"]
mod replay;

use encantis_compiler::formatter::format_encantis;
use encantis_compiler::queries;
use replay::{answer, checked_file, meta_of, read, symbols_json, Run};

fn ask(args: &[String]) {
    let (cmd, file) = (args[0].as_str(), args[1].as_str());
    let abs = std::fs::canonicalize(file).map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| file.to_string());
    let source = read(&abs).expect("the file can be read");
    if cmd == "fmt" {
        print!("{}", format_encantis(&source));
        return;
    }
    let checked = match checked_file(&abs, &source) {
        Ok(checked) => checked,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(1);
        }
    };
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
    let mut run = Run::new(&repo, verbose);
    run.replay(&path, filter.as_deref(), only.as_deref());
    for (cmd, tally) in &run.tallies {
        println!("{cmd}: {} of {} identical", tally.same, tally.compared);
    }
    if run.differing() > 0 {
        std::process::exit(1);
    }
}

fn main() {
    // The compiler recurses as deep as the source nests.
    std::thread::Builder::new().stack_size(1 << 30).spawn(run).unwrap().join().unwrap();
}
