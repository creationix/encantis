//! What the tests over the repository's own sources share: where the
//! repository is, its `.ents` files, and a program built as `encantis wasm`
//! builds it (as `compileToWasm` of packages/compiler/test-utils.ts does).
//!
//! A program is loaded by its path from the repository's root, written with
//! `/` and a leading `/` (`/examples/alloc/stack.ents`), and its files are
//! read from there: the loader resolves imports as POSIX paths, so the tests
//! do not depend on how the platform writes a path.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use encantis_cli::wasm::wat_to_wasm;
use encantis_compiler::checker::{typecheck_program, ProgramCheckResult, TypecheckOptions};
use encantis_compiler::codegen::{checker_modules, program_to_wat, program_to_wat_with_tests, TestProgram};
use encantis_compiler::loader::{load_module, LoadOptions, LoadResult};

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A text file of the repository, by its path from the root. A checkout may
/// have CRLF line ends (git on Windows); the sources are read as they are.
pub fn read(file: &str) -> String {
    fs::read_to_string(repo().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// Every `.ents` file under the directories given, by its path from the
/// repository's root with `/` on every platform, sorted.
pub fn ents_files(dirs: &[&str]) -> Vec<String> {
    fn walk(root: &Path, dir: &str, found: &mut Vec<String>) {
        for entry in fs::read_dir(root.join(dir)).unwrap_or_else(|e| panic!("{dir}: {e}")) {
            let entry = entry.unwrap();
            let path = format!("{dir}/{}", entry.file_name().to_str().unwrap());
            if entry.file_type().unwrap().is_dir() {
                walk(root, &path, found);
            } else if path.ends_with(".ents") {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    for dir in dirs {
        walk(&repo(), dir, &mut found);
    }
    found.sort();
    found
}

/// The loader's path of a file of the repository
pub fn entry_of(file: &str) -> String {
    format!("/{file}")
}

/// A program of the repository, loaded from disk
pub fn load(file: &str, include_tests: bool) -> LoadResult {
    let root = repo();
    load_module(&entry_of(file), LoadOptions { include_tests }, &|path: &str| fs::read_to_string(root.join(path.trim_start_matches('/'))).ok())
}

pub fn check(load: &LoadResult, file: &str, include_tests: bool) -> ProgramCheckResult {
    let options = TypecheckOptions { include_tests: Some(include_tests), ..TypecheckOptions::default() };
    typecheck_program(&checker_modules(&load.modules), &entry_of(file), Some(&options))
}

/// The WAT of a program without its tests, or the stage it failed at and
/// why: `load`, `check` or `codegen`.
pub fn wat_of(file: &str) -> Result<String, String> {
    let load = load(file, false);
    if let Some(error) = load.errors.first() {
        return Err(format!("load: {}", error.message));
    }
    let check = check(&load, file, false);
    if let Some(error) = check.errors.first() {
        return Err(format!("check: {}", error.message));
    }
    program_to_wat(&load.modules, &check.results, &entry_of(file), None).map_err(|e| format!("codegen: {}", e.message()))
}

/// The unoptimized module of a program, as `encantis wasm` writes it
pub fn compile_to_wasm(file: &str) -> Result<Vec<u8>, String> {
    wat_to_wasm(&wat_of(file)?).map_err(|e| format!("wat validation: {e}"))
}

/// A program built with its tests, as `encantis test` builds it
pub fn test_program_of(file: &str) -> Result<TestProgram, String> {
    let load = load(file, true);
    if !load.errors.is_empty() {
        return Err(format!("load failed: {}", load.errors.iter().map(|e| e.message.as_str()).collect::<Vec<_>>().join("\n")));
    }
    let check = check(&load, file, true);
    if !check.errors.is_empty() {
        return Err(format!("check failed: {}", check.errors.iter().map(|e| e.message.as_str()).collect::<Vec<_>>().join("\n")));
    }
    program_to_wat_with_tests(&load.modules, &check.results, &entry_of(file), None).map_err(|e| format!("codegen failed: {}", e.message()))
}

/// The compiler recurses as deep as a source nests, and a test's thread has
/// 2 MB of stack: run on one with room.
pub fn with_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    match std::thread::Builder::new().stack_size(256 << 20).spawn(f).unwrap().join() {
        Ok(value) => value,
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

/// `f` of every item, in the items' order, on as many threads as the machine
/// has processors, each with the stack the compiler needs. A panic of `f` is
/// the caller's.
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, R)>> = Mutex::new(Vec::with_capacity(items.len()));
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(items.len().max(1));
    std::thread::scope(|scope| {
        let running: Vec<_> = (0..threads)
            .map(|_| {
                let work = || loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(i) else { break };
                    let result = f(item);
                    results.lock().unwrap().push((i, result));
                };
                std::thread::Builder::new().stack_size(256 << 20).spawn_scoped(scope, work).unwrap()
            })
            .collect();
        for thread in running {
            if let Err(payload) = thread.join() {
                std::panic::resume_unwind(payload);
            }
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|(i, _)| *i);
    results.into_iter().map(|(_, result)| result).collect()
}

/// What a panic said
pub fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    match (payload.downcast_ref::<&str>(), payload.downcast_ref::<String>()) {
        (Some(message), _) => (*message).to_string(),
        (_, Some(message)) => message.clone(),
        _ => "a panic".to_string(),
    }
}
