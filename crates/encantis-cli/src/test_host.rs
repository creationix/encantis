//! Port of `packages/compiler/test-host.ts`: host imports for running a
//! module's inline tests, on wasmtime where TypeScript has the JavaScript
//! engine it runs in.
//!
//! Tests get `test.__assert_fail`, and a small WASI preview1 so modules that use
//! standard I/O can be tested: writes to fds 1 and 2 go to the host's stdout and
//! stderr, stdin reads as empty, and other calls fail with ENOSYS. Any other
//! imported function is a stub that fails if a test calls it, so a module that
//! imports from its host can still have its other code tested. An imported
//! global is given the zero of its wasm type (0, null), except one of a plain
//! host type, which is never null: it gets a stand-in, an object of no use but
//! that it is one, as a host keeps that type's promise
//! (program_to_wat_with_tests lists them).

use std::io::Write;

use wasmtime::{
    Caller, Config, Engine, Error, Extern, ExternRef, ExternType, Func, FuncType, Global, HeapType, Instance, Memory, Module, Store, Trap, Val, ValType,
};

const ENOSYS: i32 = 52;
const EBADF: i32 = 8;

/// Where a write to fd 1 or 2 goes
pub type WriteFn = Box<dyn FnMut(i32, &[u8]) + Send>;

/// What the host functions share with the command
pub struct HostState {
    /// The first memory the instance exports, so WASI calls can reach it
    memory: Option<Memory>,
    /// The offset `test.__assert_fail` was last called with, or -1
    pub failed_offset: i64,
    write: WriteFn,
}

/// An imported global that holds a plain host reference
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StandIn {
    pub module: String,
    pub name: String,
}

pub struct TestHost {
    pub store: Store<HostState>,
    /// What the module imports, in its order: `None` for an import the host
    /// has nothing for (a memory, a table, a global of a type with no zero)
    imports: Vec<(String, Option<Extern>)>,
}

/// The engine tests and programs run on: every feature of WebAssembly 2.0 is
/// on by default (SIMD, multi-value, bulk memory, reference types). Without
/// wasm backtraces, an error is the trap's own sentence. `wasm_stack` is how
/// much stack a module may use before `call stack exhausted`, where the
/// thread has more than that left: `None` for wasmtime's 512 KiB.
pub fn engine_with_stack(wasm_stack: Option<usize>) -> Result<Engine, Error> {
    let mut config = Config::new();
    config.wasm_backtrace_max_frames(None);
    if let Some(wasm_stack) = wasm_stack {
        config.async_stack_size(wasm_stack * 2);
        config.max_wasm_stack(wasm_stack);
    }
    Engine::new(&config)
}

pub fn engine() -> Result<Engine, Error> {
    engine_with_stack(None)
}

/// What a failed call or instantiation is said to have failed with: the
/// trap's sentence, or the host function's message.
pub fn message_of(error: &Error) -> String {
    match error.downcast_ref::<Trap>() {
        Some(trap) => trap.to_string(),
        None => error.to_string(),
    }
}

fn default_write(fd: i32, bytes: &[u8]) {
    if fd == 2 {
        let mut stderr = std::io::stderr().lock();
        let _ = stderr.write_all(bytes);
        let _ = stderr.flush();
    } else {
        let mut stdout = std::io::stdout().lock();
        let _ = stdout.write_all(bytes);
        let _ = stdout.flush();
    }
}

/// An argument as the number JavaScript would be given
fn number(val: Option<&Val>) -> i64 {
    match val {
        Some(Val::I32(n)) => i64::from(*n),
        Some(Val::I64(n)) => *n,
        Some(Val::F32(bits)) => f32::from_bits(*bits) as i64,
        Some(Val::F64(bits)) => f64::from_bits(*bits) as i64,
        _ => 0,
    }
}

/// A number as the result a function declares
fn give(results: &mut [Val], ty: &FuncType, n: i32) {
    if let (Some(slot), Some(result)) = (results.first_mut(), ty.results().next()) {
        *slot = match result {
            ValType::I64 => Val::I64(i64::from(n)),
            ValType::F32 => Val::F32((n as f32).to_bits()),
            ValType::F64 => Val::F64(f64::from(n).to_bits()),
            _ => Val::I32(n),
        };
    }
}

fn no_memory() -> Error {
    Error::msg("WASI call from a module that exports no memory")
}

fn outside() -> Error {
    Error::msg("Offset is outside the bounds of the DataView")
}

fn get_u32(data: &[u8], at: i64) -> Result<u32, Error> {
    let at = usize::try_from(at).map_err(|_| outside())?;
    let bytes = data.get(at..at.checked_add(4).ok_or_else(outside)?).ok_or_else(outside)?;
    Ok(u32::from_le_bytes(bytes.try_into().expect("four bytes")))
}

fn set_u32(data: &mut [u8], at: i64, value: u32) -> Result<(), Error> {
    let at = usize::try_from(at).map_err(|_| outside())?;
    let bytes = data.get_mut(at..at.checked_add(4).ok_or_else(outside)?).ok_or_else(outside)?;
    bytes.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

fn fd_write(mut caller: Caller<'_, HostState>, params: &[Val]) -> Result<i32, Error> {
    let fd = number(params.first());
    let iovs = number(params.get(1));
    let iovs_len = number(params.get(2));
    let nwritten = number(params.get(3));
    if fd != 1 && fd != 2 {
        return Ok(EBADF);
    }
    let memory = caller.data().memory.ok_or_else(no_memory)?;
    let mut total: u32 = 0;
    let mut i = 0;
    while i < iovs_len {
        let (data, state) = memory.data_and_store_mut(&mut caller);
        let ptr = get_u32(data, iovs + i * 8)? as usize;
        let len = get_u32(data, iovs + i * 8 + 4)?;
        let bytes = data.get(ptr..ptr + len as usize).ok_or_else(|| Error::msg("Out of bounds access"))?;
        (state.write)(fd as i32, bytes);
        total = total.wrapping_add(len);
        i += 1;
    }
    set_u32(memory.data_mut(&mut caller), nwritten, total)?;
    Ok(0)
}

fn fd_read(mut caller: Caller<'_, HostState>, params: &[Val]) -> Result<i32, Error> {
    let fd = number(params.first());
    let nread = number(params.get(3));
    if fd != 0 {
        return Ok(EBADF);
    }
    let memory = caller.data().memory.ok_or_else(no_memory)?;
    set_u32(memory.data_mut(&mut caller), nread, 0)?;
    Ok(0)
}

/// The host of one module's tests. `write` is where the module's writes to
/// fds 1 and 2 go: `None` for the process's stdout and stderr. `stand_ins`
/// are the imported globals that hold a plain host reference.
pub fn create_test_host(engine: &Engine, module: &Module, write: Option<WriteFn>, stand_ins: &[StandIn]) -> Result<TestHost, Error> {
    let state = HostState { memory: None, failed_offset: -1, write: write.unwrap_or_else(|| Box::new(default_write)) };
    let mut store = Store::new(engine, state);
    let mut imports: Vec<(String, Option<Extern>)> = Vec::new();
    for import in module.imports() {
        let (module_name, name) = (import.module().to_string(), import.name().to_string());
        let label = format!("{module_name}:{name}");
        let given: Option<Extern> = match import.ty() {
            ExternType::Func(ty) => {
                let func = if module_name == "test" && name == "__assert_fail" {
                    Func::new(&mut store, ty, |mut caller, params, _results| {
                        caller.data_mut().failed_offset = number(params.first());
                        Ok(())
                    })
                } else if module_name == "wasi_snapshot_preview1" {
                    let signature = ty.clone();
                    match name.as_str() {
                        "fd_write" => Func::new(&mut store, ty, move |caller, params, results| {
                            let code = fd_write(caller, params)?;
                            give(results, &signature, code);
                            Ok(())
                        }),
                        "fd_read" => Func::new(&mut store, ty, move |caller, params, results| {
                            let code = fd_read(caller, params)?;
                            give(results, &signature, code);
                            Ok(())
                        }),
                        "proc_exit" => Func::new(&mut store, ty, |_caller, params, _results| {
                            Err(Error::msg(format!("proc_exit({}) during a test", number(params.first()))))
                        }),
                        _ => Func::new(&mut store, ty, move |_caller, _params, results| {
                            give(results, &signature, ENOSYS);
                            Ok(())
                        }),
                    }
                } else {
                    let message = format!("host import {module_name}.{name} isn't available in tests");
                    Func::new(&mut store, ty, move |_caller, _params, _results| Err(Error::msg(message.clone())))
                };
                Some(func.into())
            }
            ExternType::Global(ty) => {
                let plain = stand_ins.iter().any(|g| g.module == module_name && g.name == name);
                let zero = match ty.content() {
                    ValType::I32 => Some(Val::I32(0)),
                    ValType::I64 => Some(Val::I64(0)),
                    ValType::F32 => Some(Val::F32(0)),
                    ValType::F64 => Some(Val::F64(0)),
                    // A JavaScript host has no v128 to give
                    ValType::V128 => None,
                    ValType::Ref(r) => match r.heap_type() {
                        HeapType::Extern if plain => Some(Val::ExternRef(Some(ExternRef::new(&mut store, ())?))),
                        HeapType::Extern if r.is_nullable() => Some(Val::ExternRef(None)),
                        HeapType::Func if r.is_nullable() => Some(Val::FuncRef(None)),
                        _ => None,
                    },
                };
                match zero {
                    Some(zero) => Some(Global::new(&mut store, ty.clone(), zero)?.into()),
                    None => None,
                }
            }
            _ => None,
        };
        imports.push((label, given));
    }
    Ok(TestHost { store, imports })
}

impl TestHost {
    /// The module's instance, with its memory known to the WASI calls. An
    /// error where the host has nothing for an import, or the module does
    /// not start.
    pub fn instantiate(&mut self, module: &Module) -> Result<Instance, Error> {
        let mut externs: Vec<Extern> = Vec::with_capacity(self.imports.len());
        for (label, given) in &self.imports {
            match given {
                Some(given) => externs.push(given.clone()),
                None => return Err(Error::msg(format!("import {label} is not something the test host provides"))),
            }
        }
        let instance = Instance::new(&mut self.store, module, &externs)?;
        let memory = instance.exports(&mut self.store).find_map(|export| export.into_memory());
        self.store.data_mut().memory = memory;
        Ok(instance)
    }
}
