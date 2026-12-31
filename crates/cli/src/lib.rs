//! What the command line does with a module the core compiled: validate it,
//! and run its tests.

pub mod wasi;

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
    use wasmtime::{Caller, Config, Engine, Extern, Instance, Linker, Module, Store};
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
    let given = given(&mut store, &module, &linker, wasi::to_streams)?;
    let instance = Instance::new(&mut store, &module, &given).map_err(|e| format!("cannot instantiate: {e}"))?;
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

/// What a module is given for each of its imports where the program's host
/// is not there (reference 12.6): what `own` has, and else a stand-in.
/// `fd_write` of WASI gives what it is given to `write`, `fd_read` reads
/// nothing, `proc_exit` fails, and every other function of WASI answers that
/// there is none (52). Any other function fails where it is called, and a
/// global is the zero of its type.
///
/// (By the import's place, as two of one name may have two types.)
pub fn given<T: 'static>(
    store: &mut wasmtime::Store<T>,
    module: &wasmtime::Module,
    own: &wasmtime::Linker<T>,
    write: wasi::Write,
) -> Result<Vec<wasmtime::Extern>, String> {
    use wasmtime::{ExternType, Func, Global, Val};
    let memory: Option<String> = module.exports().find(|e| matches!(e.ty(), ExternType::Memory(_))).map(|e| e.name().to_string());
    let mut given = Vec::new();
    for import in module.imports() {
        let (from, name) = (import.module(), import.name().to_string());
        if let Ok(own) = own.get(&mut *store, from, &name) {
            given.push(own);
            continue;
        }
        given.push(match import.ty() {
            ExternType::Func(ty) if from == wasi::MODULE => {
                let memory = memory.clone();
                let call = move |mut caller: wasmtime::Caller<'_, T>, params: &[Val], results: &mut [Val]| {
                    let code = wasi::test_call(&mut caller, memory.as_deref(), &name, params, write)?;
                    if let Some(result) = results.first_mut() {
                        *result = Val::I32(code);
                    }
                    Ok(())
                };
                Func::new(&mut *store, ty, call).into()
            }
            ExternType::Func(ty) => {
                let said = format!("host import {from}.{name} isn't available in tests");
                Func::new(&mut *store, ty, move |_, _, _| Err(wasi::HostError(said.clone()).into())).into()
            }
            ExternType::Global(ty) => {
                let zero = Val::default_for_ty(ty.content()).ok_or("a global with no zero")?;
                Global::new(&mut *store, ty, zero).map_err(|e| e.to_string())?.into()
            }
            _ => return Err(format!("the module imports {from}.{name}, which is no function and no global")),
        });
    }
    Ok(given)
}
