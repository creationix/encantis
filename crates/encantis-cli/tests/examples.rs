//! The example programs and the shared library: what `examples/examples.test.ts`
//! and `scripts/examples.ts` hold the compiler to.
//!
//! - Every file of `examples/` and `lib/` that has inline tests builds with
//!   them (load, check, codegen, a valid module), and each test passes on the
//!   test host, in an instance of its own (examples.test.ts).
//! - What generics compile to has no function table and no indirect call
//!   (examples.test.ts, "compiles to direct calls only").
//! - Every entry file of `examples/` checks without its tests and compiles to
//!   a valid module (`bun scripts/examples.ts check` and `all`). The `.wat`
//!   and `.wasm` files that script leaves beside the sources are not written.

mod support;

use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};

use support::{compile_to_wasm, ents_files, panic_message, par_map};

// /^\s*test\s+"/m: whether a source has a line that starts a test
fn has_tests(source: &str) -> bool {
    let starts = std::iter::once(0).chain(source.match_indices('\n').map(|(at, _)| at + 1));
    starts.into_iter().any(|at| {
        let Some(rest) = source[at..].trim_start().strip_prefix("test") else { return false };
        rest.starts_with(char::is_whitespace) && rest.trim_start().starts_with('"')
    })
}

// The entry files of the examples, as scripts/examples.ts finds them: of a
// directory, its `main.ents`, or the file named as the directory is, or
// every file it has.
fn entry_files() -> Vec<String> {
    let mut by_dir: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for file in ents_files(&["examples"]) {
        let (dir, _) = file.rsplit_once('/').unwrap();
        by_dir.entry(dir.to_string()).or_default().push(file);
    }
    let mut entries: Vec<String> = Vec::new();
    for (dir, files) in by_dir {
        let dir_name = dir.rsplit('/').next().unwrap();
        let named = |name: &str| files.iter().find(|f| f.rsplit('/').next() == Some(name)).cloned();
        match named("main.ents").or_else(|| named(&format!("{dir_name}.ents"))) {
            Some(entry) => entries.push(entry),
            None => entries.extend(files),
        }
    }
    entries.sort();
    entries
}

#[test]
fn every_entry_file_of_the_examples_compiles_to_a_valid_module() {
    let entries = entry_files();
    let outcomes = par_map(&entries, |file| catch_unwind(AssertUnwindSafe(|| compile_to_wasm(file))).unwrap_or_else(|payload| Err(format!("the compiler panicked: {}", panic_message(payload.as_ref())))));
    let failed: Vec<String> = entries.iter().zip(&outcomes).filter_map(|(file, outcome)| outcome.as_ref().err().map(|e| format!("FAIL {file}: {e}"))).collect();
    println!("{} passed, {} failed", entries.len() - failed.len(), failed.len());
    assert!(entries.len() > 50, "only {} entry files", entries.len());
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

// The files of examples/ and lib/ with inline tests, each built with them
#[cfg(feature = "run")]
mod inline_tests {
    use super::*;

    use encantis_cli::test_host::{create_test_host, engine_with_stack, message_of, StandIn};
    use encantis_cli::wasm::wat_to_wasm;
    use encantis_cli::wasmtime::{Engine, Module, Val};
    use crate::support::{read, test_program_of};

    // Where an offset of a source is, as examples.test.ts says it:
    // `<file>:<line>: <the line, trimmed>`
    fn place_of(file: &str, source: &str, failed_offset: usize) -> String {
        let lines: Vec<&str> = source.split('\n').collect();
        let mut line = 1;
        let mut pos = 0;
        while pos < failed_offset && line <= lines.len() {
            let length = lines[line - 1].encode_utf16().count();
            if pos + length + 1 > failed_offset {
                break;
            }
            pos += length + 1;
            line += 1;
        }
        format!("{file}:{line}: {}", lines.get(line - 1).map_or("", |l| l.trim()))
    }

    // How many tests of a file passed, and what failed: the build, or a test
    fn run_file(engine: &Engine, file: &str) -> (usize, Vec<String>) {
        let source = read(file);
        let built = test_program_of(file).and_then(|program| {
            let bytes = wat_to_wasm(&program.wat).map_err(|e| format!("wat validation failed: {e}"))?;
            Ok((program, bytes))
        });
        let (program, bytes) = match built {
            Ok(built) => built,
            Err(message) => return (0, vec![format!("{file} > builds\n  {message}")]),
        };
        let mut failures: Vec<String> = Vec::new();
        if program.test_exports.is_empty() {
            return (0, failures);
        }

        // Generics exist at compile time only: what they compile to has no
        // function table and no indirect call. The container library and the
        // example that uses it are generics throughout.
        if file.starts_with("examples/generics/") || file.starts_with("examples/containers/") || file.starts_with("lib/") {
            for forbidden in ["call_indirect", "(table", "(elem", "ref.func", "funcref"] {
                if program.wat.contains(forbidden) {
                    failures.push(format!("{file} > compiles to direct calls only\n  its WAT has {forbidden}"));
                }
            }
        }

        let module = match Module::new(engine, &bytes) {
            Ok(module) => module,
            Err(e) => return (0, vec![format!("{file} > builds\n  {}", message_of(&e))]),
        };
        let stand_ins: Vec<StandIn> = program.stand_ins.iter().map(|g| StandIn { module: g.module.clone(), name: g.name.clone() }).collect();
        let mut passed = 0;
        for (name, title) in program.test_exports.iter().zip(&program.test_titles) {
            // Each test in an instance of its own; what it writes is dropped
            let ran = create_test_host(engine, &module, Some(Box::new(|_, _| {})), &stand_ins).and_then(|mut host| {
                let instance = host.instantiate(&module)?;
                let func = instance.get_func(&mut host.store, name).ok_or_else(|| encantis_cli::wasmtime::Error::msg(format!("the module exports no function '{name}'")))?;
                let mut results = vec![Val::I32(0); func.ty(&host.store).results().len()];
                let called = func.call(&mut host.store, &[], &mut results);
                Ok((called, host.store.data().failed_offset))
            });
            match ran {
                Ok((Ok(()), offset)) if offset < 0 => passed += 1,
                Ok((_, offset)) if offset >= 0 => failures.push(format!("{file} > {title}\n  Assertion failed at {}", place_of(file, &source, offset as usize))),
                Ok((Err(e), _)) | Err(e) => failures.push(format!("{file} > {title}\n  {}", message_of(&e))),
                Ok((Ok(()), _)) => unreachable!(),
            }
        }
        (passed, failures)
    }

    #[test]
    fn the_inline_tests_of_the_examples_and_the_library_pass() {
        let files: Vec<String> = ents_files(&["examples"]).into_iter().chain(ents_files(&["lib"])).filter(|file| has_tests(&read(file))).collect();
        // As the command: a module may use 2 MiB of stack
        let engine = engine_with_stack(Some(2 << 20)).unwrap();
        let outcomes = par_map(&files, |file| catch_unwind(AssertUnwindSafe(|| run_file(&engine, file))).unwrap_or_else(|payload| (0, vec![format!("{file} > builds\n  the compiler panicked: {}", panic_message(payload.as_ref()))])));
        let passed: usize = outcomes.iter().map(|(passed, _)| passed).sum();
        let failures: Vec<String> = outcomes.into_iter().flat_map(|(_, failures)| failures).collect();
        println!("{passed} tests of {} files passed, {} failed", files.len(), failures.len());
        assert!(passed > 100, "only {passed} tests passed");
        assert!(failures.is_empty(), "{} failed:\n\n{}\n", failures.len(), failures.join("\n\n"));
    }
}

#[test]
fn a_test_starts_a_line() {
    assert!(has_tests("func f() => 1\n\n  test \"f\" {\n}\n"));
    assert!(has_tests("test\t\"f\" {}"));
    assert!(!has_tests("// a test \"f\"\nfunc test() => 1\ntests \"x\""));
}
