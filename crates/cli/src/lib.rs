//! What the command line does with a module the core compiled: validate it,
//! and run its tests.

use encantis_core::lower::{ASSERT_FAIL, CLAIM_FALSE};
use encantis_core::span::LineIndex;
use encantis_core::wasm::{Report, Site};

/// A test of a test build that failed.
#[derive(Debug)]
pub struct Failure {
    /// The export, `test:` and the name
    pub test: String,
    /// What the build said of it before it trapped, if it did: the offset
    /// of the `assert` of the test that was false, or a negative number,
    /// which is a place of the build's list (`Report::sites`)
    pub at: Option<i32>,
    /// Of a claim that is false (`Fault::Claim`): the value, and what it
    /// was held to
    pub with: (i64, i64),
    /// What the engine said, where the build said nothing: a trap
    pub trap: String,
}

impl Failure {
    /// The place of the build's list that failed.
    pub fn site<'a>(&self, build: &'a Report) -> Option<&'a Site> {
        self.at.filter(|at| *at < 0).and_then(|at| build.sites.get((-(at as i64) - 1) as usize))
    }
}

/// What a run of a file's tests says (reference 12.5): a line for each
/// test, under a failed one where it failed and why, and how many passed.
pub fn report(file: &str, source: &str, build: &Report, ran: &[String], failed: &[Failure]) -> Vec<String> {
    let index = LineIndex::new(source);
    let line_of = |offset: u32| {
        let (line, _) = index.line_col(source, offset);
        (line, index.line_text(source, line).unwrap_or("").trim())
    };
    let mut lines = Vec::new();
    for export in ran {
        let title = build.tests.iter().find(|(name, _)| name == export).map_or(export.trim_start_matches("test:"), |(_, title)| title);
        let Some(failure) = failed.iter().find(|failure| &failure.test == export) else {
            lines.push(format!("  pass: {title}"));
            continue;
        };
        lines.push(format!("  FAIL: {title}"));
        lines.push(match (failure.at, failure.site(build)) {
            (_, Some(site)) => {
                let (line, text) = line_of(site.offset);
                format!("         {file}:{line}: {}: {text}", site.fault.said(failure.with))
            }
            (Some(offset), None) if offset >= 0 => {
                let (line, text) = line_of(offset as u32);
                format!("         {file}:{line}: {text}")
            }
            _ => format!("         {}", failure.trap),
        });
    }
    lines.push(String::new());
    lines.push(format!("{} passed, {} failed", ran.len() - failed.len(), failed.len()));
    lines
}

/// Runs the compiler's work on a thread that has the stack it needs
/// (`encantis_core::STACK`): the stack a program starts with is the
/// system's choice, and as little as 1 MiB.
pub fn with_stack<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(encantis_core::STACK).spawn_scoped(scope, work);
        match thread.expect("a thread for the compiler").join() {
            Ok(done) => done,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}

/// Whether the bytes are a wasm module an engine of WebAssembly 2.0 takes.
pub fn validate(bytes: &[u8]) -> Result<(), String> {
    wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::WASM2).validate_all(bytes).map(|_| ()).map_err(|e| e.to_string())
}

/// Runs each `test:` export of a test build, in the order they are written,
/// on one instance of the module (reference 12.3): what one test leaves in a
/// global or in memory is there for the next. Each has a bound on how long
/// it runs. The names of the tests that ran and the ones that failed.
pub fn run_tests(bytes: &[u8]) -> Result<(Vec<String>, Vec<Failure>), String> {
    use wasmtime::{Caller, Config, Engine, Extern, Linker, Module, Store};
    /// What the build said before it trapped: which place, and with which
    /// numbers
    type Said = Option<(i32, (i64, i64))>;
    let mut config = Config::new();
    config.consume_fuel(true);
    let engine = Engine::new(&config).map_err(|e| e.to_string())?;
    let module = Module::new(&engine, bytes).map_err(|e| format!("the engine refuses the module: {e}"))?;
    let tests: Vec<String> = module.exports().filter(|e| e.name().starts_with("test:")).map(|e| e.name().to_string()).collect();
    let mut failures = Vec::new();
    let mut store: Store<Said> = Store::new(&engine, None);
    store.set_fuel(2_000_000_000).map_err(|e| e.to_string())?;
    let mut linker: Linker<Said> = Linker::new(&engine);
    linker
        .func_wrap("test", ASSERT_FAIL, |mut caller: Caller<'_, Said>, at: i32| {
            *caller.data_mut() = Some((at, (0, 0)));
        })
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap("test", CLAIM_FALSE, |mut caller: Caller<'_, Said>, at: i32, value: i64, bound: i64| {
            *caller.data_mut() = Some((at, (value, bound)));
        })
        .map_err(|e| e.to_string())?;
    let instance = linker.instantiate(&mut store, &module).map_err(|e| format!("cannot instantiate: {e}"))?;
    for name in &tests {
        let Some(Extern::Func(func)) = instance.get_export(&mut store, name) else { continue };
        *store.data_mut() = None;
        store.set_fuel(2_000_000_000).map_err(|e| e.to_string())?;
        if let Err(trap) = func.call(&mut store, &[], &mut []) {
            let trap = format!("{trap:#}").lines().last().unwrap_or("").trim().to_string();
            let (at, with) = store.data().map_or((None, (0, 0)), |(at, with)| (Some(at), with));
            failures.push(Failure { test: name.clone(), at, with, trap });
        }
    }
    Ok((tests, failures))
}
