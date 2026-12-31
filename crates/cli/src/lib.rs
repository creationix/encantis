//! The Encantis command line in Rust: what `ents` does with the module the
//! core compiled. `command` is the command itself; the rest is what it is
//! made of, which the tools use too: validating a module and running its
//! tests (here), the optimizer (`optimize`), the compressed sizes
//! (`sizes`), the C library (`clib`), WASI (`wasi`) and the language server's
//! pipes (`lsp`).

pub mod args;
pub mod clib;
pub mod command;
pub mod lsp;
pub mod optimize;
pub mod sizes;
pub mod wasi;

use encantis_core::lower::ASSERT_FAIL;

/// The command's name, in what it says of itself: `encantis` at the flip.
pub const COMMAND: &str = "ents";

/// The compiler's version: the crate's own.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A test of a test build that failed.
#[derive(Debug)]
pub struct Failure {
    /// The export, `test:` and the name
    pub test: String,
    /// The offset of the `assert` that was false, if one was
    pub assert: Option<u32>,
    /// What the engine said of the trap that ended it
    pub trap: String,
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
    /// The offset the last false `assert` gave
    failed: Option<u32>,
}

/// Runs each `test:` export of a test build, in the order they are written,
/// on one instance of the module (reference 12.3): what one test leaves in a
/// global or in memory is there for the next. For the compiler's own checks:
/// each has a bound on how long it runs, which `ents test` has not. The names
/// of the tests that ran and the ones that failed.
pub fn run_tests(bytes: &[u8]) -> Result<(Vec<String>, Vec<Failure>), String> {
    let mut ran = Vec::new();
    let mut failures = Vec::new();
    run_tests_each(bytes, Some(FUEL), &mut |_, _| true, &mut |_, name, failure| {
        ran.push(name.to_string());
        failures.extend(failure);
    })?;
    Ok((ran, failures))
}

/// Runs the `test:` exports of a test build that `wanted` picks, by their
/// place among the tests and their export's name, and tells `each` how the
/// test went as soon as it ends. An error where the module does not start.
///
/// Tests run without the program's host (reference 12.6). `fd_write` of
/// WASI writes to this process's standard output and error and `fd_read`
/// reads nothing, `proc_exit` fails the test, and every other function of
/// WASI answers that there is none (52). Any other imported function fails
/// the test that calls it, and an imported global is the zero of its type.
///
/// `fuel` bounds how long the start and each test may run. With none a test
/// takes as long as it takes: the reference sets no bound.
pub fn run_tests_each(
    bytes: &[u8],
    fuel: Option<u64>,
    wanted: &mut dyn FnMut(usize, &str) -> bool,
    each: &mut dyn FnMut(usize, &str, Option<Failure>),
) -> Result<(), String> {
    use wasmtime::{Config, Engine, Extern, ExternType, Global, Linker, Module, Store, Val};
    let mut config = Config::new();
    config.consume_fuel(fuel.is_some());
    let engine = Engine::new(&config).map_err(|e| e.to_string())?;
    let module = Module::new(&engine, bytes).map_err(|e| format!("the engine refuses the module: {e}"))?;
    let tests: Vec<String> = module.exports().filter(|e| e.name().starts_with("test:")).map(|e| e.name().to_string()).collect();
    let memory: Option<String> = module.exports().find(|e| matches!(e.ty(), ExternType::Memory(_))).map(|e| e.name().to_string());
    let mut store: Store<TestState> = Store::new(&engine, TestState::default());
    if let Some(fuel) = fuel {
        store.set_fuel(fuel).map_err(|e| e.to_string())?;
    }
    let mut linker: Linker<TestState> = Linker::new(&engine);
    for import in module.imports() {
        let (from, name) = (import.module(), import.name());
        let defined = match import.ty() {
            ExternType::Func(_) if from == "test" && name == ASSERT_FAIL => linker
                .func_wrap(from, name, |mut caller: wasmtime::Caller<'_, TestState>, offset: i32| {
                    caller.data_mut().failed = Some(offset as u32);
                })
                .map(|_| ()),
            ExternType::Func(ty) if from == wasi::MODULE => {
                let (name, memory) = (name.to_string(), memory.clone());
                linker
                    .func_new(from, &name.clone(), ty, move |mut caller, params, results| {
                        let code = wasi::test_call(&mut caller, memory.as_deref(), &name, params)?;
                        if let Some(result) = results.first_mut() {
                            *result = Val::I32(code);
                        }
                        Ok(())
                    })
                    .map(|_| ())
            }
            ExternType::Func(ty) => {
                let said = format!("host import {from}.{name} isn't available in tests");
                linker.func_new(from, name, ty, move |_, _, _| Err(wasi::HostError(said.clone()).into())).map(|_| ())
            }
            ExternType::Global(ty) => match Val::default_for_ty(ty.content()) {
                Some(zero) => Global::new(&mut store, ty, zero).and_then(|global| linker.define(&store, from, name, global).map(|_| ())),
                None => Ok(()),
            },
            // (a memory or a table the host gives is not given here: the module does not start)
            _ => Ok(()),
        };
        defined.map_err(|e| e.to_string())?;
    }
    let instance = linker.instantiate(&mut store, &module).map_err(|e| format!("{e:#}").lines().last().unwrap_or("").trim().to_string())?;
    for (i, name) in tests.iter().enumerate() {
        if !wanted(i, name) {
            continue;
        }
        let Some(Extern::Func(func)) = instance.get_export(&mut store, name) else { continue };
        store.data_mut().failed = None;
        if let Some(fuel) = fuel {
            store.set_fuel(fuel).map_err(|e| e.to_string())?;
        }
        let failure = func.call(&mut store, &[], &mut []).err().map(|e| Failure {
            test: name.clone(),
            assert: store.data().failed,
            trap: trap_text(&e),
        });
        each(i, name, failure);
    }
    Ok(())
}
