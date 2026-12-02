//! The size budgets of `scripts/size-budgets.json`: a change that makes an
//! example's release build larger than its budget fails here. The port of
//! `scripts/size.test.ts` (and of what it takes from `scripts/size.ts`).
//!
//! The budgets were measured with the TypeScript command's binaryen
//! (129.0.0); this build has binaryen 133, whose release builds are the same
//! size or smaller (`crates/DIVERGENCES.md`). Setting new budgets is the
//! TypeScript script's: `bun run size --update`.
#![cfg(feature = "opt")]

mod support;

use encantis_cli::opt::{optimize_wasm, OptimizeMode};
use encantis_cli::wasm::validate;
use serde_json::Value;

use support::{compile_to_wasm, par_map, read};

struct Budget {
    file: String,
    measured: usize,
    budget: usize,
}

fn budgets() -> Vec<Budget> {
    let budgets: Value = serde_json::from_str(&read("scripts/size-budgets.json")).unwrap();
    let entries = budgets["budgets"].as_object().unwrap();
    let number = |value: &Value| value.as_u64().unwrap() as usize;
    entries.iter().map(|(file, entry)| Budget { file: file.clone(), measured: number(&entry["measured"]), budget: number(&entry["budget"]) }).collect()
}

// The module `encantis wasm --release` writes for a program.
fn release(file: &str) -> Result<Vec<u8>, String> {
    let unoptimized = compile_to_wasm(file).map_err(|e| format!("{file}: {e}"))?;
    optimize_wasm(&unoptimized, OptimizeMode::Release).map_err(|e| format!("{file}: {e}"))
}

// What is said of a build over its budget.
fn over_budget(size: usize, entry: &Budget) -> String {
    let Budget { file, measured, budget } = entry;
    format!(
        "{file}: the release build is {size} bytes, {} over its budget of {budget} (it was {measured} when the budget was set). If the growth is meant, run `bun run size --update`.",
        size - budget
    )
}

// Each example's `--release` bytes are within its budget, and a valid module.
// gzip and brotli sizes are not held: they depend on the zlib a platform has.
#[test]
fn size_budgets() {
    let budgets = budgets();
    assert!(budgets.len() >= 14, "only {} budgets", budgets.len());
    let outcomes = par_map(&budgets, |entry| {
        let wasm = release(&entry.file)?;
        validate(&wasm).map_err(|e| format!("{}: the release build: {e}", entry.file))?;
        if wasm.len() > entry.budget {
            return Err(over_budget(wasm.len(), entry));
        }
        Ok(wasm.len())
    });
    let mut over: Vec<String> = Vec::new();
    for (entry, outcome) in budgets.iter().zip(outcomes) {
        match outcome {
            Ok(size) => println!("{}: {size} bytes (budget {}; {} with binaryen 129.0.0)", entry.file, entry.budget, entry.measured),
            Err(message) => over.push(message),
        }
    }
    assert!(over.is_empty(), "{} of {} programs:\n{}", over.len(), budgets.len(), over.join("\n"));
}

// What is measured is what the command writes: `encantis wasm --release`
// writes the same bytes for a budgeted example.
#[test]
#[cfg_attr(windows, ignore = "the command's loader does not read Windows paths yet (crates/DIVERGENCES.md)")]
fn the_budgets_measure_what_encantis_wasm_release_writes() {
    let file = "examples/containers/main.ents";
    let dir = tempfile::Builder::new().prefix("encantis-size-").tempdir().unwrap();
    let out = dir.path().join("main.wasm");
    let source = support::repo().canonicalize().unwrap().join(file);
    let ran = std::process::Command::new(env!("CARGO_BIN_EXE_encantis")).arg("wasm").arg(&source).arg("--release").arg("-o").arg(&out).output().unwrap();
    assert_eq!(ran.status.code(), Some(0), "{}", String::from_utf8_lossy(&ran.stderr));
    assert_eq!(std::fs::read(&out).unwrap(), release(file).unwrap());
}
