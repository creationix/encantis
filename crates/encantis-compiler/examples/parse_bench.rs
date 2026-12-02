//! Times the parser alone: every `.ents` file of the given files and
//! directories (searched through), parsed N times in one process.
//!
//!   parse_bench [-n N] <file-or-dir>...
//!
//! Prints how long the first parse of the process takes (the grammar is
//! worked out then), and, for each argument and in total, the best and the
//! mean time of a pass over its files, and the lines and bytes parsed per
//! second (best pass).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use encantis_compiler::parser::{parse, ParseOptions};

fn collect(path: &Path, into: &mut Vec<PathBuf>) {
    if path.is_dir() {
        let mut entries: Vec<PathBuf> = fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).collect();
        entries.sort();
        for entry in entries {
            collect(&entry, into);
        }
    } else if path.extension().is_some_and(|e| e == "ents") {
        into.push(path.to_path_buf());
    }
}

struct Set {
    name: String,
    sources: Vec<String>,
    lines: usize,
    bytes: usize,
    best: f64,
    total: f64,
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut n = 20;
    if args.first().map(String::as_str) == Some("-n") {
        n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(n);
        args.drain(..2);
    }
    let mut sets: Vec<Set> = Vec::new();
    for arg in &args {
        let mut files = Vec::new();
        collect(Path::new(arg), &mut files);
        let sources: Vec<String> = files.iter().filter_map(|f| fs::read_to_string(f).ok()).collect();
        sets.push(Set {
            name: arg.clone(),
            lines: sources.iter().map(|s| s.lines().count()).sum(),
            bytes: sources.iter().map(|s| s.len()).sum(),
            sources,
            best: f64::INFINITY,
            total: 0.0,
        });
    }
    let options = ParseOptions::default();
    // The first parse of a process works the grammar out.
    let start = Instant::now();
    std::hint::black_box(parse("func f() => 1", &options));
    println!("first parse of the process: {:.3} ms", start.elapsed().as_secs_f64() * 1000.0);
    let mut failed = 0;
    for pass in 0..n {
        for set in &mut sets {
            let start = Instant::now();
            for source in &set.sources {
                let result = parse(source, &options);
                if pass == 0 && !result.errors.is_empty() {
                    failed += 1;
                }
                std::hint::black_box(&result);
            }
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            set.best = set.best.min(ms);
            set.total += ms;
        }
    }
    let report = |name: &str, files: usize, lines: usize, bytes: usize, best: f64, mean: f64| {
        println!(
            "{name}: {files} files, {lines} lines, {bytes} bytes: best {best:.2} ms, mean {mean:.2} ms, {:.0} lines/s, {:.2} MB/s",
            lines as f64 / best * 1000.0,
            bytes as f64 / best * 1000.0 / 1e6,
        );
    };
    for set in &sets {
        report(&set.name, set.sources.len(), set.lines, set.bytes, set.best, set.total / n as f64);
    }
    if sets.len() > 1 {
        report(
            "total",
            sets.iter().map(|s| s.sources.len()).sum(),
            sets.iter().map(|s| s.lines).sum(),
            sets.iter().map(|s| s.bytes).sum(),
            sets.iter().map(|s| s.best).sum(),
            sets.iter().map(|s| s.total).sum::<f64>() / n as f64,
        );
    }
    if failed > 0 {
        println!("{failed} files did not parse");
    }
}
