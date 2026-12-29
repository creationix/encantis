//! What the command line does with a module the core compiled: validate it,
//! and run its tests.

use encantis_core::lower::ASSERT_FAIL;

/// A test of a test build that failed.
#[derive(Debug)]
pub struct Failure {
    /// The export, `test:` and the name
    pub test: String,
    /// The offset of the `assert` that was false, if one was
    pub assert: Option<u32>,
    /// What the engine said, where no assert was false: a trap
    pub trap: String,
}

/// Whether the bytes are a wasm module an engine of WebAssembly 2.0 takes.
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

pub fn validate(bytes: &[u8]) -> Result<(), String> {
    wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::WASM2).validate_all(bytes).map(|_| ()).map_err(|e| e.to_string())
}

/// Runs each `test:` export of a test build, in the order they are written,
/// on one instance of the module (reference 12.3): what one test leaves in a
/// global or in memory is there for the next. Each has a bound on how long
/// it runs. The names of the tests that ran and the ones that failed.
pub fn run_tests(bytes: &[u8]) -> Result<(Vec<String>, Vec<Failure>), String> {
    use wasmtime::{Caller, Config, Engine, Extern, Linker, Module, Store};
    let mut config = Config::new();
    config.consume_fuel(true);
    let engine = Engine::new(&config).map_err(|e| e.to_string())?;
    let module = Module::new(&engine, bytes).map_err(|e| format!("the engine refuses the module: {e}"))?;
    let tests: Vec<String> = module.exports().filter(|e| e.name().starts_with("test:")).map(|e| e.name().to_string()).collect();
    let mut failures = Vec::new();
    let mut store: Store<Option<u32>> = Store::new(&engine, None);
    store.set_fuel(2_000_000_000).map_err(|e| e.to_string())?;
    let mut linker: Linker<Option<u32>> = Linker::new(&engine);
    linker
        .func_wrap("test", ASSERT_FAIL, |mut caller: Caller<'_, Option<u32>>, offset: i32| {
            *caller.data_mut() = Some(offset as u32);
        })
        .map_err(|e| e.to_string())?;
    let instance = linker.instantiate(&mut store, &module).map_err(|e| format!("cannot instantiate: {e}"))?;
    for name in &tests {
        let Some(Extern::Func(func)) = instance.get_export(&mut store, name) else { continue };
        *store.data_mut() = None;
        store.set_fuel(2_000_000_000).map_err(|e| e.to_string())?;
        if let Err(trap) = func.call(&mut store, &[], &mut []) {
            let trap = format!("{trap:#}").lines().last().unwrap_or("").trim().to_string();
            failures.push(Failure { test: name.clone(), assert: *store.data(), trap });
        }
    }
    Ok((tests, failures))
}
