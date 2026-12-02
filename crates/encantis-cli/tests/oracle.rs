//! The command's own pieces on what the TypeScript compiler writes for every
//! source file of the repository, so that they are known to work whatever
//! the state of the Rust compiler: `bun crates/tools/oracle.ts` writes
//! `target/oracle/files.json` (per file: the WAT of the plain build, the
//! sha256 of wabt's binary for it, the WAT of the test build and its tests).
//! Without that file each test here says so and passes.

use std::path::{Path, PathBuf};

use encantis_cli::wasm::wat_to_wasm;
use serde_json::Value;
use sha2::{Digest, Sha256};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn oracle() -> Option<Vec<Value>> {
    let path = repo().join("target/oracle/files.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        eprintln!("skipped: no {} (bun crates/tools/oracle.ts writes it)", path.display());
        return None;
    };
    Some(serde_json::from_str::<Value>(&text).unwrap().as_array().unwrap().clone())
}

/// wabt drops an `else` with nothing in it, which the `wat` crate keeps: the
/// TypeScript generator writes some, the Rust one never does.
fn has_empty_else(wat: &str) -> bool {
    let mut rest = wat;
    while let Some(at) = rest.find("(else") {
        rest = &rest[at + 5..];
        if rest.trim_start().starts_with(')') {
            return true;
        }
    }
    false
}

// The module assembled here is wabt's, byte for byte.
#[test]
fn assembling_gives_wabts_bytes() {
    let Some(files) = oracle() else { return };
    let (mut same, mut skipped) = (0, 0);
    let mut different: Vec<String> = Vec::new();
    for file in &files {
        let name = file["file"].as_str().unwrap();
        let (Some(wat), Some(sha256)) = (file["plain"]["wat"].as_str(), file["plain"]["sha256"].as_str()) else { continue };
        if has_empty_else(wat) {
            // Still a module that assembles and validates
            wat_to_wasm(wat).unwrap_or_else(|e| panic!("{name}: {e}"));
            skipped += 1;
            continue;
        }
        let wasm = wat_to_wasm(wat).unwrap_or_else(|e| panic!("{name}: {e}"));
        let digest: String = Sha256::digest(&wasm).iter().map(|b| format!("{b:02x}")).collect();
        if digest == sha256 {
            same += 1;
        } else {
            different.push(name.to_string());
        }
    }
    eprintln!("assembled {same} files to wabt's bytes; {skipped} with an empty (else) only assembled");
    assert!(different.is_empty(), "not wabt's bytes: {different:?}");
    assert!(same > 50, "only {same} files compared");
}

// Every test of every file of the repository passes on the test host, as it
// does in `bun packages/cli/src/cli.ts test`.
#[cfg(feature = "run")]
#[test]
fn the_test_builds_of_the_repository_pass_on_the_test_host() {
    use encantis_cli::test_host::{create_test_host, engine, message_of};
    use encantis_cli::wasmtime::{Module, Val};

    let Some(files) = oracle() else { return };
    let engine = engine().unwrap();
    let (mut modules, mut passed) = (0, 0);
    let mut failed: Vec<String> = Vec::new();
    for file in &files {
        let name = file["file"].as_str().unwrap();
        let Some(wat) = file["tests"]["wat"].as_str() else { continue };
        let exports: Vec<&str> = file["tests"]["testExports"].as_array().unwrap().iter().map(|e| e.as_str().unwrap()).collect();
        if exports.is_empty() {
            continue;
        }
        modules += 1;
        let wasm = wat_to_wasm(wat).unwrap_or_else(|e| panic!("{name}: {e}"));
        let module = Module::new(&engine, &wasm).unwrap();
        // Tests may write: kept from the test's own output
        let mut host = create_test_host(&engine, &module, Some(Box::new(|_, _| {})), &[]).unwrap();
        let instance = match host.instantiate(&module) {
            Ok(instance) => instance,
            Err(e) => {
                failed.push(format!("{name}: the module did not start: {}", message_of(&e)));
                continue;
            }
        };
        for export in exports {
            let func = instance.get_func(&mut host.store, export).unwrap();
            let mut results = vec![Val::I32(0); func.ty(&host.store).results().len()];
            match func.call(&mut host.store, &[], &mut results) {
                Ok(()) => passed += 1,
                Err(e) => failed.push(format!("{name}: {export}: {}", message_of(&e))),
            }
        }
    }
    eprintln!("{passed} tests of {modules} modules passed on the test host");
    assert!(failed.is_empty(), "{failed:#?}");
    assert!(passed > 100, "only {passed} tests ran");
}

// The release build of each program scripts/size-budgets.json lists is
// within its budget, and valid WebAssembly 2.0.
#[cfg(feature = "opt")]
#[test]
fn release_builds_are_within_the_size_budgets() {
    use encantis_cli::opt::{optimize_wasm, OptimizeMode};

    let Some(files) = oracle() else { return };
    let budgets: Value = serde_json::from_str(&std::fs::read_to_string(repo().join("scripts/size-budgets.json")).unwrap()).unwrap();
    let mut over: Vec<String> = Vec::new();
    for (name, entry) in budgets["budgets"].as_object().unwrap() {
        let file = files.iter().find(|f| f["file"] == name.as_str()).unwrap_or_else(|| panic!("{name} is not in the oracle"));
        let unoptimized = wat_to_wasm(file["plain"]["wat"].as_str().unwrap()).unwrap();
        let release = optimize_wasm(&unoptimized, OptimizeMode::Release).unwrap_or_else(|e| panic!("{name}: {e}"));
        encantis_cli::wasm::validate(&release).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(release.len() <= unoptimized.len());
        let (measured, budget) = (entry["measured"].as_u64().unwrap() as usize, entry["budget"].as_u64().unwrap() as usize);
        eprintln!("{name}: {} bytes (binaryen 129.0.0: {measured}, budget {budget})", release.len());
        if release.len() > budget {
            over.push(format!("{name}: {} > {budget}", release.len()));
        }
    }
    assert!(over.is_empty(), "{over:?}");
}
