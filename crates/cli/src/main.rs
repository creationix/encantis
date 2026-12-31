//! `ents`: the Encantis command line in Rust, while the compiler grows
//! beside the TypeScript one.
//!
//!   ents check FILE          say what is wrong with a program
//!   ents compile FILE [-o OUT.wat]   its WebAssembly text
//!   ents wasm FILE -o OUT.wasm       its WebAssembly binary
//!   ents test FILE [--test-proofs]   build its tests and run them
//!
//! `--check-host`, with the last three: a module that checks every value
//! the host gives it

use std::process::ExitCode;

use encantis_core::diag::Severity;
use encantis_core::span::LineIndex;
use encantis_core::wasm::{emit::emit, wat};
use encantis_core::{compile, Options};

const USAGE: &str = "usage: ents check FILE | compile FILE [-o OUT.wat] | wasm FILE -o OUT.wasm | test FILE [--test-proofs]

--check-host, with compile, wasm and test: check that every value the host
gives is one of its type, and trap where it is not.
--test-proofs: also test, where the program runs, what the compiler proved
and wrote no check for: that an index is in range, that a value is of its
type. A test that fails with 'wrong proof' found a bug of the compiler.";

fn main() -> ExitCode {
    encantis_cli::with_stack(run)
}

fn run() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let test_proofs = args.first().is_some_and(|command| command == "test") && args.iter().any(|arg| arg == "--test-proofs");
    if test_proofs {
        args.retain(|arg| arg != "--test-proofs");
    }
    let given = args.len();
    args.retain(|arg| arg != "--check-host");
    let check_host = args.len() < given;
    let (Some(command), Some(file)) = (args.first(), args.get(1)) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let out = match args.get(2).map(String::as_str) {
        Some("-o") => match args.get(3) {
            Some(path) => Some(path.as_str()),
            None => {
                eprintln!("-o needs a file\n{USAGE}");
                return ExitCode::from(2);
            }
        },
        Some(other) => {
            eprintln!("unknown argument {other}\n{USAGE}");
            return ExitCode::from(2);
        }
        None => None,
    };
    let source = match std::fs::read_to_string(file) {
        Ok(source) => source,
        Err(e) => {
            eprintln!("{file}: {e}");
            return ExitCode::FAILURE;
        }
    };
    // (ENTS_TESTS: the test build as text, to read what a test compiles to,
    // and with `proofs` the one that tests its proofs)
    let shown = std::env::var_os("ENTS_TESTS");
    let tests = matches!(command.as_str(), "check" | "test") || shown.is_some();
    let test_proofs = test_proofs || shown.is_some_and(|which| which == "proofs");
    let compiled = compile(&source, Options { tests, test_proofs, check_host, ..Options::default() });
    let index = LineIndex::new(&source);
    for d in &compiled.diagnostics {
        eprintln!("{}", d.render(file, &source, &index));
    }
    let Some(module) = &compiled.module else {
        // (a file that does not check counts as one failure)
        if command == "test" {
            println!("\n0 passed, 1 failed");
        }
        return ExitCode::FAILURE;
    };
    debug_assert!(!compiled.diagnostics.iter().any(|d| d.severity == Severity::Error));
    let write = |path: Option<&str>, bytes: &[u8]| match path {
        Some(path) => std::fs::write(path, bytes).map_err(|e| format!("{path}: {e}")),
        None => {
            use std::io::Write;
            std::io::stdout().write_all(bytes).map_err(|e| e.to_string())
        }
    };
    let result = match command.as_str() {
        "check" => {
            println!("OK: {file}");
            Ok(())
        }
        "compile" => write(out, wat::print(module).as_bytes()),
        "wasm" => match out {
            Some(_) => write(out, &emit(module)),
            None => Err(format!("wasm writes a binary: give it a file with -o\n{USAGE}")),
        },
        "test" => {
            let bytes = emit(module);
            encantis_cli::validate(&bytes).and_then(|_| encantis_cli::run_tests(&bytes)).and_then(|(ran, failed)| {
                if ran.is_empty() {
                    println!("No tests found");
                }
                for line in encantis_cli::report(file, &source, &module.report, &ran, &failed).iter().filter(|_| !ran.is_empty()) {
                    println!("{line}");
                }
                if failed.is_empty() {
                    Ok(())
                } else {
                    Err(String::new())
                }
            })
        }
        other => Err(format!("unknown command {other}\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            if !message.is_empty() {
                eprintln!("{message}");
            }
            ExitCode::FAILURE
        }
    }
}
