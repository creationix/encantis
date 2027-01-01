//! The Encantis command line in Rust: what `ents` does with the module the
//! core compiled. `command` is the command itself; the rest is what it is
//! made of, which the tools use too: validating a module and running its
//! tests (here), the optimizer (`optimize`), the compressed sizes
//! (`sizes`), the sizes of a module's functions (`functions`), the source map
//! (`sourcemap`), the C library (`clib`), WASI (`wasi`) and the language
//! server's pipes (`lsp`).

// What the command prints goes through these, in place of the standard
// library's of the same names, which panic where a stream is closed.
macro_rules! print {
    ($($text:tt)*) => { $crate::to_stdout(format_args!($($text)*)) };
}
macro_rules! println {
    () => { print!("\n") };
    ($($text:tt)*) => { print!("{}\n", format_args!($($text)*)) };
}
macro_rules! eprintln {
    ($($text:tt)*) => { $crate::to_stderr(format_args!("{}\n", format_args!($($text)*))) };
}

pub mod args;
pub mod clib;
pub mod code;
pub mod command;
pub mod functions;
pub mod lsp;
pub mod optimize;
pub mod program;
pub mod sizes;
pub mod sourcemap;
pub mod wasi;

use std::io::Write;

use encantis_core::load::Sources;
use encantis_core::lower::{ASSERT_FAIL, CLAIM_FALSE};
use encantis_core::wasm::{Report, Site};

/// The command's name, in what it says of itself: `encantis` at the flip.
pub const COMMAND: &str = "ents";

/// The compiler's version: the crate's own.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Prints to standard output. What nobody reads any more (`ents ... | head`)
/// goes nowhere, without a word: the command does the rest of its work and
/// ends with the status it has.
fn to_stdout(text: std::fmt::Arguments) {
    let mut out = std::io::stdout().lock();
    match out.write_fmt(text).and_then(|()| out.flush()) {
        Err(e) if e.kind() != std::io::ErrorKind::BrokenPipe => {
            to_stderr(format_args!("Error: couldn't write to standard output: {e}\n"));
            std::process::exit(1)
        }
        _ => {}
    }
}

/// Prints to standard error, which has no place to say that it can't.
fn to_stderr(text: std::fmt::Arguments) {
    let _ = std::io::stderr().lock().write_fmt(text);
}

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
    /// What the engine said of the trap that ended it
    pub trap: String,
}

impl Failure {
    /// The place of the build's list that failed.
    fn site<'a>(&self, build: &'a Report) -> Option<&'a Site> {
        self.at.filter(|at| *at < 0).and_then(|at| build.sites.get((-(at as i64) - 1) as usize))
    }

    /// What was wrong: what the build says of the place, or what the engine
    /// says of the trap.
    pub fn error(&self, build: &Report) -> String {
        match self.site(build) {
            Some(site) => site.fault.said(self.with),
            // (that the trap is an error of the engine's says nothing of a
            // false assert)
            None if self.at.is_some() => self.trap.trim_start_matches("RuntimeError: ").to_string(),
            None => self.trap.clone(),
        }
    }

    /// Where it failed, with that source line, and what was wrong where the
    /// line does not say it.
    fn place(&self, sources: &Sources, named: &dyn Fn(usize) -> String, build: &Report) -> String {
        let site = self.site(build);
        let offset = site.map(|site| site.offset).or(self.at.and_then(|at| u32::try_from(at).ok()));
        let Some(offset) = offset else { return self.trap.clone() };
        let (line, _) = sources.line_col(offset);
        let said = site.map_or(String::new(), |_| format!("{}: ", self.error(build)));
        format!("{}:{line}: {said}{}", named(sources.file_at(offset)), sources.line_text(offset).trim())
    }
}

/// What is printed of a test that ran, by its export (reference 12.5): a
/// line, and under a failed one where it failed and why, with the name that
/// `named` gives the file it failed in.
pub fn report(export: &str, failure: Option<&Failure>, sources: &Sources, named: &dyn Fn(usize) -> String, build: &Report) -> String {
    let title = build.title(export);
    match failure {
        None => format!("  pass: {title}"),
        Some(failure) => format!("  FAIL: {title}\n         {}", failure.place(sources, named, build)),
    }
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

/// What an engine says of the error that ended a call, in the words the
/// reference uses for a trap (`RuntimeError: Division by zero`), which were
/// the released command's engine's.
pub fn trap_text(error: &wasmtime::Error) -> String {
    use wasmtime::Trap;
    if let Some(said) = error.downcast_ref::<wasi::HostError>() {
        return format!("Error: {}", said.0);
    }
    let Some(trap) = error.downcast_ref::<Trap>() else {
        return format!("Error: {}", format!("{error:#}").lines().last().unwrap_or("").trim());
    };
    match trap {
        Trap::UnreachableCodeReached => "RuntimeError: Unreachable code should not be executed".to_string(),
        Trap::IntegerDivisionByZero => "RuntimeError: Division by zero".to_string(),
        Trap::IntegerOverflow => "RuntimeError: Integer overflow".to_string(),
        Trap::MemoryOutOfBounds => "RuntimeError: Out of bounds memory access".to_string(),
        Trap::BadConversionToInteger => "RuntimeError: Out of bounds Trunc operation".to_string(),
        Trap::StackOverflow => "RangeError: Maximum call stack size exceeded.".to_string(),
        Trap::IndirectCallToNull | Trap::BadSignature => "RuntimeError: call_indirect to a signature that does not match".to_string(),
        Trap::TableOutOfBounds => "RuntimeError: Out of bounds call_indirect".to_string(),
        Trap::OutOfFuel => "RuntimeError: it ran longer than a test may (2000000000 units of fuel)".to_string(),
        other => format!("RuntimeError: {other}"),
    }
}

/// How long a test may run where the compiler's own checks run it, in
/// wasmtime's fuel: a program it made wrong may never end.
const FUEL: u64 = 2_000_000_000;

/// What the tests' host knows while a test runs.
#[derive(Default)]
struct TestState {
    /// What the build said of what failed (`Failure::at`, `Failure::with`)
    failed: Option<(i32, (i64, i64))>,
}

/// Runs each `test:` export of a test build, in the order they are written,
/// on one instance of the module (reference 12.3): what one test leaves in a
/// global or in memory is there for the next. For the compiler's own checks:
/// each has a bound on how long it runs, which `ents test` has not. The names
/// of the tests that ran and the ones that failed.
pub fn run_tests(bytes: &[u8]) -> Result<(Vec<String>, Vec<Failure>), String> {
    let mut ran = Vec::new();
    let mut failures = Vec::new();
    run_tests_each(bytes, Some(FUEL), &mut |_| true, &mut |name, failure| {
        ran.push(name.to_string());
        failures.extend(failure);
    })?;
    Ok((ran, failures))
}

/// Runs the `test:` exports of a test build that `wanted` picks, by the name
/// of the export, and tells `each` how the test went as soon as it ends. An error where the module does not start.
///
/// Tests run without the program's host (`given`): what one writes with
/// WASI goes to this process's standard output and error.
///
/// `fuel` bounds how long the start and each test may run. With none a test
/// takes as long as it takes: the reference sets no bound.
pub fn run_tests_each(
    bytes: &[u8],
    fuel: Option<u64>,
    wanted: &mut dyn FnMut(&str) -> bool,
    each: &mut dyn FnMut(&str, Option<Failure>),
) -> Result<(), String> {
    use wasmtime::{Caller, Config, Engine, Extern, Instance, Linker, Module, Store};
    let mut config = Config::new();
    config.consume_fuel(fuel.is_some());
    let engine = Engine::new(&config).map_err(|e| e.to_string())?;
    let module = Module::new(&engine, bytes).map_err(|e| format!("the engine refuses the module: {e}"))?;
    let tests: Vec<String> = module.exports().filter(|e| e.name().starts_with("test:")).map(|e| e.name().to_string()).collect();
    let mut store: Store<TestState> = Store::new(&engine, TestState::default());
    if let Some(fuel) = fuel {
        store.set_fuel(fuel).map_err(|e| e.to_string())?;
    }
    let mut linker: Linker<TestState> = Linker::new(&engine);
    linker
        .func_wrap("test", ASSERT_FAIL, |mut caller: Caller<'_, TestState>, at: i32| {
            caller.data_mut().failed = Some((at, (0, 0)));
        })
        .map_err(|e| e.to_string())?;
    linker
        .func_wrap("test", CLAIM_FALSE, |mut caller: Caller<'_, TestState>, at: i32, value: i64, bound: i64| {
            caller.data_mut().failed = Some((at, (value, bound)));
        })
        .map_err(|e| e.to_string())?;
    let given = given(&mut store, &module, &linker, wasi::to_streams)?;
    let instance =
        Instance::new(&mut store, &module, &given).map_err(|e| format!("{e:#}").lines().last().unwrap_or("").trim().to_string())?;
    for name in &tests {
        if !wanted(name) {
            continue;
        }
        let Some(Extern::Func(func)) = instance.get_export(&mut store, name) else { continue };
        store.data_mut().failed = None;
        if let Some(fuel) = fuel {
            store.set_fuel(fuel).map_err(|e| e.to_string())?;
        }
        let failure = func.call(&mut store, &[], &mut []).err().map(|e| {
            let (at, with) = store.data().failed.map_or((None, (0, 0)), |(at, with)| (Some(at), with));
            Failure { test: name.clone(), at, with, trap: trap_text(&e) }
        });
        each(name, failure);
    }
    Ok(())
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
    write: wasi::Out,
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
