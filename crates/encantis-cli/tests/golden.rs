//! The .wasm of every example, library and fixture file, pinned by hash, so a
//! compiler change that is not meant to alter generated code shows that it
//! doesn't. A file that does not compile is pinned as such. The port of
//! `packages/compiler/golden.test.ts`, over the same list:
//! `packages/compiler/tests/golden/wasm-sha256.json`, which the TypeScript
//! compiler holds too.
//!
//! UPDATE_GOLDEN=1 cargo test -p encantis-cli --test golden   rewrites the
//! hashes; review the diff, and say in the commit why each changed entry is
//! meant to change.

mod support;

use std::panic::{catch_unwind, AssertUnwindSafe};

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use support::{compile_to_wasm, ents_files, panic_message, par_map, read, repo};

const GOLDEN: &str = "packages/compiler/tests/golden/wasm-sha256.json";
const DOES_NOT_COMPILE: &str = "does not compile";

fn files() -> Vec<String> {
    ents_files(&["examples", "lib", "packages/compiler/tests/fixtures"])
}

fn golden() -> Map<String, Value> {
    serde_json::from_str(&read(GOLDEN)).unwrap()
}

// The sha256 of a file's unoptimized module, or that it has none. A panic of
// the compiler is neither: it is said as it is, and matches no entry.
fn hash_of(file: &str) -> String {
    match catch_unwind(AssertUnwindSafe(|| compile_to_wasm(file))) {
        Ok(Ok(wasm)) => Sha256::digest(&wasm).iter().map(|b| format!("{b:02x}")).collect(),
        Ok(Err(_)) => DOES_NOT_COMPILE.to_string(),
        Err(payload) => format!("the compiler panicked: {}", panic_message(payload.as_ref())),
    }
}

#[test]
fn every_source_file_has_an_entry_and_every_entry_a_file() {
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        return;
    }
    let mut entries: Vec<String> = golden().keys().cloned().collect();
    entries.sort();
    assert_eq!(entries, files());
}

#[test]
fn golden_wasm() {
    let files = files();
    let hashes = par_map(&files, |file| hash_of(file));
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        let golden: Map<String, Value> = files.iter().zip(&hashes).map(|(file, hash)| (file.clone(), Value::from(hash.as_str()))).collect();
        std::fs::write(repo().join(GOLDEN), format!("{}\n", serde_json::to_string_pretty(&golden).unwrap())).unwrap();
        return;
    }
    let golden = golden();
    let mut different: Vec<String> = Vec::new();
    for (file, hash) in files.iter().zip(&hashes) {
        match golden.get(file).map(|pinned| pinned.as_str().unwrap_or("")) {
            Some(pinned) if pinned == hash => {}
            Some(pinned) => different.push(format!("{file}\n  is   {hash}\n  not  {pinned}")),
            None => different.push(format!("{file}\n  has no entry")),
        }
    }
    let compiled = hashes.iter().filter(|h| *h != DOES_NOT_COMPILE).count();
    println!("{} files: {compiled} compile, {} do not; {} differ from their entry", files.len(), files.len() - compiled, different.len());
    assert!(files.len() > 100, "only {} files", files.len());
    assert!(different.is_empty(), "{} of {} files are not what {GOLDEN} pins:\n\n{}\n", different.len(), files.len(), different.join("\n\n"));
}
