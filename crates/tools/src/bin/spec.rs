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
//!   spec --release ORACLE   compare the optimized modules and their compressed
//!                           sizes with the released command's (an oracle
//!                           written with --release, or programs.ts's rows)
//!   spec --maps [ORACLE]    the source map of every module, held to what has
//!                           to hold of each, and compared with the released
//!                           command's (map-oracle.ts); with the optimizer in
//!                           the build, of the optimized modules too. With
//!                           --plain only of the others, and with --part i/n
//!                           of every n-th case from the i-th
//!   spec --cases            the cases as JSON lines, for oracle.ts
//!   spec --parse            which sources the parser reads
//!   spec --format-cases     every program as JSON lines, for
//!                           format-oracle.ts; with --seed S --count N,
//!                           N programs made from them
//!   spec --format ORACLE    compare the formatter with the released one;
//!                           with --known, what is known to differ too
//!   spec --names ORACLE     compare which places of a program are one name
//!                           with the released library (names-oracle.ts, on
//!                           the rows of --format-cases); --known as with
//!                           --format
//!   spec --comments         every program with comments between its tokens,
//!                           which has to be the program without them; with
//!                           --every N, one program of N
//!   spec --edited           every program as a document that came to its text
//!                           by edits, which has to answer as the one that is
//!                           opened with it; with --every as above
//!   spec --fixes            every fix that is offered for a program without
//!                           errors, which has to leave one without errors, of
//!                           --count N programs from --seed S too
//!   spec --lsp-cases        every program as a document that is opened and
//!                           edited, as JSON lines for lsp-oracle.ts, with
//!                           --seed S and --edits N
//!   spec --lsp ORACLE       compare the language server with the released
//!                           one; --known as with --format
//!   spec --ask-cases        every program with questions about its names, as
//!                           JSON lines for ask-oracle.ts, with --seed S
//!   spec --ask ORACLE       compare what the two servers answer to them;
//!                           --known as with --format

use std::collections::BTreeMap;

use encantis_core::syntax::{parse_rule, Rule};
use encantis_tools::diff::{diff, read_oracle};
use encantis_tools::made_generic::{against_released, programs, try_all};
use encantis_tools::run::{run_case, Outcome};
use encantis_tools::spec::{all_cases, passing_path, repo_root};
use serde_json::json;

/// Which of how many parts of the cases are asked for: `--part 0/4`.
fn part_of(args: &[String]) -> Result<(usize, usize), String> {
    let Some(at) = args.iter().position(|arg| arg == "--part") else { return Ok((0, 1)) };
    let asked = args.get(at + 1).map_or("", String::as_str);
    let part = asked.split_once('/').and_then(|(i, n)| Some((i.parse().ok()?, n.parse().ok()?)));
    part.filter(|(i, n)| i < n).ok_or(format!("--part is i/n with i from 0 to n - 1, as in 0/4, not '{asked}'"))
}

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
                        "path": case.path, "files": case.files,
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
                "compared {}: unsupported {}, same errors {}, other places {}, other errors {}, same warnings {}, other warnings {}; of the modules built: same wasm {}, other wasm {}, other on purpose {}, built here alone {}; not answered {}; known bugs of the TypeScript compiler {}",
                tally.compared,
                tally.unsupported,
                tally.same_errors,
                tally.other_places,
                tally.other_errors,
                tally.same_warnings,
                tally.other_warnings,
                tally.same_wasm,
                tally.other_wasm,
                tally.listed,
                tally.only_built_here,
                tally.unanswered,
                tally.known_bugs
            );
            // What differs and is not listed is a bug, or a decision to
            // record; a case with no answer is compared with nothing
            let other = tally.other_places + tally.other_errors + tally.other_warnings + tally.other_wasm;
            if other + tally.only_built_here + tally.unanswered > 0 {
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
            let (otherwise, partial) = against_released(&tally.opaque, 2);
            for line in tally.wrong.iter().chain(&otherwise) {
                println!("WRONG {line}\n");
            }
            println!(
                "made generic: {} functions accepted, {} refused as a type of the class makes them wrong, {} as it meets another type (the TypeScript compiler says something else of {}, and cannot tell of {}), {} types, {} constants made a number and {} that make the function wrong; not supported yet {}; wrong {}; {:.1} s",
                tally.accepted,
                tally.refused,
                tally.opaque.len(),
                otherwise.len(),
                partial,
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
        Some("--release") => {
            use encantis_cli::optimize::{binaryen_version, Mode};
            let Some(path) = args.get(1) else {
                eprintln!("usage: spec --release oracle.jsonl (written with oracle.ts --release)");
                std::process::exit(2);
            };
            if binaryen_version().is_none() {
                eprintln!("spec --release needs binaryen: build with --features binaryen");
                std::process::exit(2);
            }
            let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
                eprintln!("{path}: {e}");
                std::process::exit(1);
            });
            let oracle = read_oracle(&text);
            let mut differ = 0;
            for (mode, flag) in [(Mode::Optimize, "-O"), (Mode::Release, "--release")] {
                let tally = encantis_tools::diff::diff_release(&cases, &oracle, mode);
                for line in &tally.lines {
                    println!("{line}");
                }
                println!(
                    "{flag}: of {} modules the released compiler builds, the same bytes {}, other bytes {}; of the {} this compiler builds to the same module ({} with their tests), the same bytes {}; {} bytes made {}, {} kept as they came",
                    tally.modules,
                    tally.same,
                    tally.other,
                    tally.built_alike,
                    tally.built_alike_tested,
                    tally.built_alike_same,
                    tally.before,
                    tally.after,
                    tally.kept
                );
                for (name, sizes) in [("gzip", &tally.gzip), ("brotli", &tally.brotli)] {
                    println!(
                        "{flag} --size, {name}: of {} sizes, the same {}; {} bytes here, {} there, the most one differs by {}",
                        sizes.compared, sizes.same, sizes.ours, sizes.theirs, sizes.most
                    );
                }
                differ += tally.other;
            }
            if differ > 0 {
                std::process::exit(1);
            }
        }
        Some("--ask-cases") => encantis_tools::ask_diff::cases(&args[1..]),
        Some("--ask") => encantis_tools::ask_diff::main(&args[1..]),
        Some("--maps") => {
            let (part, parts) = part_of(&args).unwrap_or_else(|why| {
                eprintln!("{why}");
                std::process::exit(2);
            });
            let modes = if args.iter().any(|arg| arg == "--plain") { 1 } else { 3 };
            if modes > 1 && encantis_cli::optimize::binaryen_version().is_none() {
                eprintln!("spec --maps of optimized modules needs binaryen: build with --features binaryen, or ask for --plain");
                std::process::exit(2);
            }
            let oracle = args.get(1).filter(|path| !path.starts_with("--")).map(|path| {
                let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
                    eprintln!("{path}: {e}");
                    std::process::exit(1);
                });
                read_oracle(&text)
            });
            let tally = encantis_tools::maps::check(cases.iter().skip(part).step_by(parts), modes, oracle.as_ref());
            for line in &tally.lines {
                println!("{line}");
            }
            println!("{} maps, of {} instructions with a place and {} with none", tally.maps, tally.placed, tally.nowhere);
            if oracle.is_some() {
                println!(
                    "beside the released command's: the same {}, the same but for a known reason {}, other {}, of other modules {}, of a known bug there {}, not answered {}",
                    tally.same, tally.known, tally.other, tally.other_modules, tally.bugs, tally.unanswered
                );
            }
            if !tally.lines.is_empty() {
                std::process::exit(1);
            }
        }
        Some("--lsp-cases") => encantis_tools::lsp_diff::cases(&args[1..]),
        Some("--lsp") => encantis_tools::lsp_diff::main(&args[1..]),
        Some("--format-cases") => encantis_tools::format_diff::cases(&args[1..]),
        Some("--format") => encantis_tools::format_diff::main(&args[1..]),
        Some("--names") => encantis_tools::names_diff::main(&args[1..]),
        Some("--comments") => encantis_tools::comments::main(&args[1..]),
        Some("--edited") => encantis_tools::edited::main(&args[1..]),
        Some("--fixes") => encantis_tools::fixes::main(&args[1..]),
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
            eprintln!("usage: spec [--list | --update | --proofs | --made-generic | --diff oracle.jsonl | --release oracle.jsonl | --syntax oracle.jsonl | --cases | --parse | --format-cases | --format oracle.jsonl | --names oracle.jsonl | --comments | --edited | --fixes | --lsp-cases | --lsp oracle.jsonl | --ask-cases | --ask oracle.jsonl]");
            std::process::exit(2);
        }
    }
}
