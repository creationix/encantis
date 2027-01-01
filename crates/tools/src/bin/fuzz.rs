//! The differential fuzzer's command (docs/design/rust-compiler.md).
//!
//!   fuzz --seed S --count N [--workers W] [--mutants P] [--proofs P] [--paths P] [--once P] [--sets P] [--cells P] [--wide P] [--generics P] [--numbers P] [--memory P] [--host P] [--split P] [--out FILE] [--keep]
//!                           write N programs from seed S, compare both
//!                           compilers on each, and list each difference once,
//!                           with the smallest program that shows it
//!   fuzz --show S I         print program I of seed S
//!   fuzz --file FILE...     what both compilers make of a source
//!   fuzz --probes FILE [--all]
//!                           the same for each `--- NAME` section of a file:
//!                           the ones that differ, or all of them; a
//!                           section `--- NAME on purpose: WHY` differs by
//!                           a decision, and is counted apart
//!   fuzz --reduce FILE [--workers W]
//!                           each section of such a file that differs, made
//!                           small while it shows the same difference
//!   fuzz --edges [--of proofs|paths] --seed S --count N [--workers W]
//!                           write N small functions at the edges of the
//!                           range proofs, and call each that this compiler
//!                           takes with its proofs tested: no other compiler
//!                           is asked, so this is fast. `--of`: the programs
//!                           of `--proofs` or of `--paths` in their place
//!   fuzz --judge --seed S --count N [--workers W]
//!                           write N functions that are given numbers, and hold
//!                           what is said where each is declared, and what each
//!                           compiles to, to the function written out for
//!                           numbers: no other compiler is asked
//!   fuzz --serve            answer for the Rust compiler, a line a program
//!
//! `--mutants P`: P programs in a hundred are a case of the spec, changed
//! (25 where it is not given), `--generics P`: P of a hundred of the others
//! are of generic functions and generic types (25), `--numbers P`: P of a
//! hundred of the rest are of functions that are given numbers (0), and
//! `--memory P`: P of a hundred of those left are of data, pointers and slices
//! (30). `--keep`: the programs are listed as found,
//! not made small. It needs `bun` and the repository's `node_modules`.
//!
//! `--proofs P`: P of a hundred written programs are of range proofs (0),
//! each with tests that fail where a function reads past its array. One
//! that a compiler accepts and whose test fails is listed as UNSOUND. One
//! that one compiler accepts and the other refuses, and whose tests pass,
//! is no difference to mend by itself: those are counted and listed apart
//! (`accepted here alone`, `refused here alone`), each kind once.
//! `--paths P`: P of a hundred of the others are of one proof and the ways
//! to it, with a way out in every place one can stand (0), `--once P`: of
//! operands that are written while what they are of runs (0), `--sets P`: of
//! literals whose parts decide each other's type (0), and `--cells P`: of
//! literals behind addresses, read as the type they meet last (0), and
//! `--wide P`: of integers wider than 64 bits, each with tests that say
//! what is right (5).
//! `--host P`: in P of a hundred of all of them the host calls the
//! functions, with registers made up near what is checked (20). `--split P`:
//! P of a hundred of all of them are written as two files, one that imports
//! the other (10): `//// lib.ents` is the line between them.

use std::io::Write;

use encantis_tools::fuzz::{self, Config, Mix, Pair, Verdict};

fn usage() -> ! {
    eprintln!("usage: fuzz --seed S --count N [--workers W] [--mutants P] [--proofs P] [--paths P] [--once P] [--sets P] [--cells P] [--wide P] [--generics P] [--numbers P] [--memory P] [--host P] [--split P] [--out FILE] [--keep] | --show S I | --file FILE... | --probes FILE [--all] | --reduce FILE [--workers W] | --edges [--of proofs|paths] --seed S --count N [--workers W] | --judge --seed S --count N [--workers W] | --serve");
    std::process::exit(2);
}

fn main() {
    encantis_cli::with_stack(run)
}

fn show(pair: &mut Pair, name: &str, source: &str, verbose: bool) -> bool {
    let (ours, theirs) = pair.answers(source, false);
    let verdict = fuzz::compare(source, &ours, &theirs);
    match &verdict {
        Verdict::Same(how) => {
            if verbose {
                println!("== {name}: the same: {how}");
                for (message, line, col) in &ours.errors {
                    println!("    {line}:{col} {message}");
                }
                if let Some((ran, failed)) = &ours.tests {
                    println!("    tests: ran {ran:?}, failed {failed:?}");
                }
                if let Some(calls) = &ours.calls {
                    println!("    calls: {calls:?}");
                }
            }
            true
        }
        Verdict::Skip(why) => {
            println!("== {name}: not compared: {why}");
            true
        }
        Verdict::Differ(kind, detail) | Verdict::Alone(kind, detail) => {
            println!("== {name}: {kind}\n{}", detail.trim_end());
            false
        }
    }
}

fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let number = |flag: &str, or: u64| value(flag).map_or(or, |v| v.parse().unwrap_or_else(|_| usage()));
    let mix = || {
        let (mix, share) = (Mix::default(), |flag: &str, or: u32| number(flag, or.into()) as u32);
        Mix {
            mutants: share("--mutants", mix.mutants),
            proofs: share("--proofs", mix.proofs),
            paths: share("--paths", mix.paths),
            once: share("--once", mix.once),
            sets: share("--sets", mix.sets),
            cells: share("--cells", mix.cells),
            wide: share("--wide", mix.wide),
            generics: share("--generics", mix.generics),
            numbers: share("--numbers", mix.numbers),
            memory: share("--memory", mix.memory),
            host: share("--host", mix.host),
            split: share("--split", mix.split),
        }
    };
    match args.first().map(String::as_str) {
        Some("--serve") => fuzz::serve::serve(),
        Some("--edges") => {
            let edges = encantis_tools::proofs::edges(
                match value("--of").as_deref() {
                    None => fuzz::edgegen::program,
                    Some("proofs") => fuzz::proofgen::program,
                    Some("paths") => fuzz::pathgen::program,
                    Some(_) => usage(),
                },
                number("--seed", 1),
                number("--count", 10_000),
                number("--workers", 4) as usize,
            );
            for (kind, (count, source)) in &edges.wrong {
                println!("== UNSOUND ({count} programs): {kind}\n{source}");
            }
            let mut errors: Vec<(&String, &usize)> = edges.errors.iter().collect();
            errors.sort_by_key(|(_, count)| std::cmp::Reverse(**count));
            for (error, count) in errors.into_iter().take(12) {
                println!("{count:>8}  refused: {error}");
            }
            println!("edges: {} functions taken, {} refused, {} kinds of false claims", edges.taken, edges.refused, edges.wrong.len());
            std::process::exit(if edges.wrong.is_empty() { 0 } else { 1 });
        }
        Some("--judge") => {
            let found = fuzz::numbergen::judged(number("--seed", 1), number("--count", 1000) as usize, number("--workers", 4) as usize);
            for wrong in &found.wrong {
                println!("== {wrong}");
            }
            println!(
                "judged: {} declarations refused, {} accepted, {} with something unsupported, held to {} numbers; wrong {}",
                found.refused,
                found.accepted,
                found.unsupported,
                found.held,
                found.wrong.len()
            );
            std::process::exit(if found.wrong.is_empty() { 0 } else { 1 });
        }
        Some("--show") => {
            let (Some(seed), Some(index)) = (args.get(1).and_then(|a| a.parse().ok()), args.get(2).and_then(|a| a.parse().ok())) else {
                usage()
            };
            let mix = mix();
            let cases = if mix.mutants > 0 { fuzz::mutate::cases() } else { Vec::new() };
            print!("{}", fuzz::program(seed, index, mix, &cases).0);
        }
        Some("--file") => {
            let mut pair = Pair::start();
            let mut same = true;
            for path in &args[1..] {
                let source = std::fs::read_to_string(path).unwrap_or_else(|e| {
                    eprintln!("{path}: {e}");
                    std::process::exit(1);
                });
                same &= show(&mut pair, path, &source, true);
            }
            std::process::exit(if same { 0 } else { 1 });
        }
        Some("--probes") => {
            let Some(path) = args.get(1) else { usage() };
            let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
                eprintln!("{path}: {e}");
                std::process::exit(1);
            });
            let all = args.iter().any(|a| a == "--all");
            let mut pair = Pair::start();
            let (mut same, mut differ, mut decided) = (0, 0, 0);
            for part in text.split("\n--- ").map(|p| p.strip_prefix("--- ").unwrap_or(p)) {
                let Some((name, source)) = part.split_once('\n') else { continue };
                // A probe that differs by a decision says which, after its
                // name: `--- name on purpose: why`. It has to differ still
                match name.trim().split_once(" on purpose: ") {
                    None if show(&mut pair, name.trim(), source, all) => same += 1,
                    None => differ += 1,
                    Some((name, why)) => match pair.verdict(source) {
                        Verdict::Differ(_, detail) => {
                            println!("== {name}: not compared: on purpose: {why}");
                            if all {
                                println!("{}", detail.trim_end());
                            }
                            decided += 1;
                        }
                        _ => {
                            println!("== {name}: is marked on purpose and does not differ: take the mark out");
                            differ += 1;
                        }
                    },
                }
            }
            println!("same {same}, differ {differ}, on purpose {decided}");
            std::process::exit(if differ == 0 { 0 } else { 1 });
        }
        Some("--reduce") => {
            let Some(path) = args.get(1) else { usage() };
            let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
                eprintln!("{path}: {e}");
                std::process::exit(1);
            });
            let sections: Vec<(&str, &str)> =
                text.split("\n--- ").map(|p| p.strip_prefix("--- ").unwrap_or(p)).filter_map(|part| part.split_once('\n')).collect();
            let work = std::sync::Mutex::new(sections);
            let rust = std::sync::Arc::new(std::sync::Mutex::new(fuzz::Server::rust(std::time::Duration::from_secs(20))));
            std::thread::scope(|scope| {
                for _ in 0..number("--workers", 4).max(1) {
                    let (work, rust) = (&work, rust.clone());
                    scope.spawn(move || {
                        let mut pair = Pair::beside(rust);
                        loop {
                            let Some((name, source)) = work.lock().unwrap().pop() else { break };
                            let Verdict::Differ(kind, detail) = pair.verdict(source) else { continue };
                            let small = fuzz::reduce::reduce(
                                source,
                                600,
                                |candidate| matches!(pair.verdict(candidate), Verdict::Differ(k, _) if k == kind),
                            );
                            let detail = match pair.verdict(&small) {
                                Verdict::Differ(k, d) if k == kind => d,
                                _ => detail,
                            };
                            let name = name.split_whitespace().next().unwrap_or("f");
                            println!("--- {name} {kind}\n{}\n--\n{}\n", small.trim_end(), detail.trim_end());
                        }
                    });
                }
            });
        }
        Some(_) if value("--count").is_some() => {
            let config = Config {
                seed: number("--seed", 1),
                count: number("--count", 1000),
                workers: number("--workers", 4) as usize,
                mix: mix(),
                out: value("--out").map(Into::into),
                minimize: !args.iter().any(|a| a == "--keep"),
            };
            let report = fuzz::run(&config);
            let mut text = Vec::new();
            report.print(&mut text).expect("a report");
            std::io::stdout().write_all(&text).expect("standard output");
            if let Some(path) = &config.out {
                std::fs::write(path, &text).unwrap_or_else(|e| eprintln!("{}: {e}", path.display()));
            }
            std::process::exit(if report.findings.is_empty() { 0 } else { 1 });
        }
        _ => usage(),
    }
}
