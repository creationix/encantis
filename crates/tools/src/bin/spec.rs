//! The spec runner's command.
//!
//!   spec                    run every case; a summary, and a table by file
//!   spec --list             each case's outcome, one a line
//!   spec --update           rewrite passing.txt with the cases that pass
//!   spec --diff ORACLE      compare with the TypeScript compiler's answers
//!   spec --proofs           run every case that passes with each of its
//!                           proofs tested, and list the claims that are false
//!   spec --made-generic     every function and every type of the programs that
//!                           compile, with a type of it made a type parameter
//!                           (asks the TypeScript compiler of some)
//!   spec --cases            the cases as JSON lines, for oracle.ts
//!   spec --parse            which sources the parser reads

use std::collections::BTreeMap;

use encantis_core::syntax::{parse_rule, Rule};
use encantis_tools::diff::{diff, read_oracle};
use encantis_tools::made_generic::{against_released, programs, try_all};
use encantis_tools::run::{run_case, Outcome};
use encantis_tools::spec::{all_cases, passing_path, repo_root};
use serde_json::json;

fn main() {
    encantis_cli::with_stack(run)
}

fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cases = match all_cases(&repo_root()) {
        Ok(cases) => cases,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    match args.first().map(String::as_str) {
        Some("--cases") => {
            for case in &cases {
                let twin = case.twin().filter(|t| t.lang == "ents").map(|t| json!({ "content": t.content, "checkHost": t.check_host }));
                println!(
                    "{}",
                    json!({
                        "id": case.id(), "rule": case.rule(), "content": case.block.content,
                        "compile": case.block.compile, "checkHost": case.block.check_host, "twin": twin,
                    })
                );
            }
        }
        Some("--parse") => {
            for case in &cases {
                let Some(rule) = Rule::named(case.rule()) else {
                    println!("{}", json!({ "id": case.id(), "rule": case.rule() }));
                    continue;
                };
                let error = parse_rule(&case.block.content, rule).err().map(|e| e.render(&case.block.content));
                println!("{}", json!({ "id": case.id(), "parse": error }));
            }
        }
        Some("--diff") => {
            let Some(path) = args.get(1) else {
                eprintln!("usage: spec --diff oracle.jsonl");
                std::process::exit(2);
            };
            let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
                eprintln!("{path}: {e}");
                std::process::exit(1);
            });
            let tally = diff(&cases, &read_oracle(&text));
            for line in &tally.lines {
                println!("{line}");
            }
            println!(
                "compared {}: unsupported {}, same errors {}, other places {}, other errors {}; of the modules built: same wasm {}, other wasm {}, other on purpose {}, built here alone {}; not answered {}; known bugs of the TypeScript compiler {}",
                tally.compared,
                tally.unsupported,
                tally.same_errors,
                tally.other_places,
                tally.other_errors,
                tally.same_wasm,
                tally.other_wasm,
                tally.listed,
                tally.only_built_here,
                tally.unanswered,
                tally.known_bugs
            );
            // What differs and is not listed is a bug, or a decision to
            // record; a case with no answer is compared with nothing
            if tally.other_places + tally.other_errors + tally.other_wasm + tally.only_built_here + tally.unanswered > 0 {
                std::process::exit(1);
            }
        }
        Some("--proofs") => {
            let started = std::time::Instant::now();
            let tally = encantis_tools::proofs::spec(&cases);
            for line in tally.wrong.iter().chain(&tally.changed).chain(&tally.broken) {
                println!("{line}");
            }
            println!(
                "proofs tested in {} cases, {} of them with tests, and {} functions called: wrong {}, another outcome {}, promises broken {}; {:.1} s",
                tally.cases,
                tally.tests,
                tally.called,
                tally.wrong.len(),
                tally.changed.len(),
                tally.broken.len(),
                started.elapsed().as_secs_f64()
            );
            if tally.wrong.len() + tally.changed.len() > 0 {
                std::process::exit(1);
            }
        }
        Some("--made-generic") => {
            let started = std::time::Instant::now();
            let sources = programs(&repo_root(), &cases);
            let tally = try_all(&sources, 5);
            for (kind, (count, program)) in &tally.late {
                println!("late: {kind} ({count} times), as in {program}\n");
            }
            // (whether a `T` that meets another type is refused as it has to
            // be is what the released compiler says)
            let otherwise = against_released(&tally.opaque, 2);
            for line in tally.wrong.iter().chain(&otherwise) {
                println!("WRONG {line}\n");
            }
            println!(
                "made generic: {} functions accepted, {} refused as a type of the class makes them wrong, {} as it meets another type (the TypeScript compiler says something else of {}), {} types, {} constants made a number and {} that make the function wrong; not supported yet {}; wrong {}; {:.1} s",
                tally.accepted,
                tally.refused,
                tally.opaque.len(),
                otherwise.len(),
                tally.types,
                tally.numbers,
                tally.not_numbers,
                tally.unsupported,
                tally.wrong.len(),
                started.elapsed().as_secs_f64()
            );
            if !tally.wrong.is_empty() || !otherwise.is_empty() {
                std::process::exit(1);
            }
        }
        Some("--syntax") => encantis_tools::syntax_diff::main(&cases, &args[1..]),
        None | Some("--list") | Some("--update") => {
            let list = args.first().is_some_and(|a| a == "--list");
            let mut by_file: BTreeMap<&str, [usize; 3]> = BTreeMap::new();
            let mut passing = Vec::new();
            for case in &cases {
                let outcome = run_case(case);
                // (the programs of a folder are one line)
                let line = match case.file.split_once('/') {
                    Some((folder, name)) if name.ends_with(".ents") => folder,
                    _ => case.file.as_str(),
                };
                let counts = by_file.entry(line).or_default();
                match &outcome {
                    Outcome::Pass => {
                        counts[0] += 1;
                        passing.push(case.key());
                    }
                    Outcome::Fail(why) => {
                        counts[1] += 1;
                        if list {
                            println!("FAIL {} {why}", case.id());
                        }
                    }
                    Outcome::Unsupported(what) => {
                        counts[2] += 1;
                        if list {
                            println!("TODO {} {what}", case.id());
                        }
                    }
                }
            }
            let mut total = [0; 3];
            println!("{:<40} {:>6} {:>6} {:>6}", "file", "pass", "fail", "todo");
            for (file, counts) in &by_file {
                println!("{file:<40} {:>6} {:>6} {:>6}", counts[0], counts[1], counts[2]);
                for i in 0..3 {
                    total[i] += counts[i];
                }
            }
            println!("{:<40} {:>6} {:>6} {:>6}", "all", total[0], total[1], total[2]);
            if args.first().is_some_and(|a| a == "--update") {
                passing.sort();
                passing.dedup();
                let path = passing_path();
                std::fs::write(&path, passing.join("\n") + "\n").expect("passing.txt is written");
                println!("wrote {} cases to {}", passing.len(), path.display());
            }
        }
        _ => {
            eprintln!("usage: spec [--list | --update | --proofs | --diff oracle.jsonl | --cases | --parse]");
            std::process::exit(2);
        }
    }
}
