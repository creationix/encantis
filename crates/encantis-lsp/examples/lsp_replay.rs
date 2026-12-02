//! Compares the Rust language server with what the TypeScript one sent, as
//! `bun crates/tools/lsp-oracle.ts` (target/oracle/lsp/driver) and the
//! tests under `--preload ./crates/tools/lsp-record.ts`
//! (target/oracle/lsp/tests) wrote it. Run from the repository's root.
//!
//!   cargo run --release -p encantis-lsp --example lsp_replay -- [-v] [file or directory ...]
//!
//! `-v`: every difference, not the first few of each feature.

#[path = "../tests/support/replay.rs"]
mod replay;

fn files(path: &str, found: &mut Vec<String>) {
    let at = std::path::Path::new(path);
    if at.is_dir() {
        let mut entries: Vec<String> = std::fs::read_dir(at).into_iter().flatten().flatten().map(|e| e.path().to_string_lossy().to_string()).collect();
        entries.sort();
        for entry in entries {
            files(&entry, found);
        }
    } else if path.ends_with(".jsonl") || path.ends_with(".jsonl.gz") {
        found.push(path.to_string());
    }
}

fn run() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let verbose = args.iter().any(|a| a == "-v");
    let mut paths: Vec<String> = args.into_iter().filter(|a| a != "-v").collect();
    if paths.is_empty() {
        paths = vec!["target/oracle/lsp/driver".to_string(), "target/oracle/lsp/tests".to_string()];
    }
    let mut found = Vec::new();
    for path in &paths {
        files(path, &mut found);
    }
    let mut run = replay::Run::new(verbose);
    for file in &found {
        run.replay_file(file);
    }
    for difference in &run.differences {
        println!("{difference}\n");
    }
    print!("{}", run.summary());
    if run.differing() > 0 { 1 } else { 0 }
}

fn main() {
    // The compiler recurses as deep as the source nests.
    let code = std::thread::Builder::new().stack_size(1 << 30).spawn(run).unwrap().join().unwrap();
    std::process::exit(code);
}
