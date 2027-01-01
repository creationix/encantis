//! The programs of the TypeScript compiler's tests, held to both compilers
//! (docs/design/rust-compiler.md):
//!
//!   sh crates/tools/test-texts.sh dir
//!   texts --cases dir [--most N] > cases.jsonl
//!   bun crates/tools/fuzz-oracle.ts < cases.jsonl > answers.jsonl
//!   texts --diff cases.jsonl answers.jsonl [--workers W] [--each] [--update [--all]]
//!
//! `--most N`: of the texts one line of a test makes, N at most (all of them
//! where it is not given). `--each`: every program that differs, as a JSON
//! object a line, and not the smallest of each kind. `--update`: writes the
//! texts that differ to `texts-differ.txt`, those that were in it with why as
//! it stood, and takes out what differs no more. `--all`: the cases are all the
//! texts there are, so what the list has of others goes as well.

use encantis_tools::format_diff::programs;
use encantis_tools::spec::repo_root;
use encantis_tools::texts::{asked, diff, pick, read, List};
use serde_json::json;

fn usage() -> ! {
    eprintln!("usage: texts --cases DIR [--most N] | --diff CASES ANSWERS [--workers W] [--each] [--update [--all]]");
    std::process::exit(2);
}

fn fail(path: &str, why: impl std::fmt::Display) -> ! {
    eprintln!("{path}: {why}");
    std::process::exit(1);
}

fn file(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| fail(path, e))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |flag: &str, or: usize| match args.iter().position(|a| a == flag) {
        Some(i) => args.get(i + 1).and_then(|n| n.parse().ok()).unwrap_or_else(|| usage()),
        None => or,
    };
    match args.first().map(String::as_str) {
        Some("--cases") => {
            let Some(folder) = args.get(1) else { usage() };
            let texts = pick(folder.as_ref(), number("--most", usize::MAX), &programs(&repo_root())).unwrap_or_else(|e| fail(folder, e));
            for text in &texts {
                println!("{}", asked(text));
            }
            eprintln!("{} texts", texts.len());
        }
        Some("--diff") => {
            let (Some(cases), Some(answers)) = (args.get(1), args.get(2)) else { usage() };
            let list = List::read().unwrap_or_else(|e| fail("texts-differ.txt", e));
            let texts = read(&file(cases)).unwrap_or_else(|e| fail(cases, e));
            let tally = diff(&texts, &file(answers), &list, number("--workers", 4));
            for (kind, found) in &tally.found {
                if args.iter().any(|a| a == "--each") {
                    for f in found {
                        println!(
                            "{}",
                            json!({ "kind": kind, "is": f.is.as_ref().map(|is| &is.kind), "said": f.is.as_ref().map(|is| &is.said), "id": f.id, "content": f.content, "detail": f.detail })
                        );
                    }
                    continue;
                }
                let least = &found[0];
                println!("== {} ({}): {kind}\n{}\n--\n{}\n", least.id, found.len(), least.content.trim_end(), least.detail.trim_end());
            }
            for (how, count) in &tally.counts {
                println!("{count:>8}  {how}");
            }
            let differ = tally.found.values().map(Vec::len).sum::<usize>();
            println!("{} texts, {differ} differ and are not listed, {} are listed and differ no more", texts.len(), tally.stale.len());
            if args.iter().any(|a| a == "--update") {
                let list = list.after(&tally, args.iter().any(|a| a == "--all"));
                list.write().unwrap_or_else(|e| fail("texts-differ.txt", e));
                let left = tally.found.values().flatten().filter(|found| found.is.is_none()).count();
                println!("{} texts listed, {left} differ in a way that no list excuses", list.lines.len());
                std::process::exit((left > 0) as i32);
            }
            if differ > 0 {
                std::process::exit(1);
            }
        }
        _ => usage(),
    }
}
