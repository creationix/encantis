//! WASI preview1, as much of it as a program of standard input and output
//! needs: the command's own, small one. `run` gives a program its
//! arguments, the environment, the three standard streams, the clocks and
//! random bytes, and no file. `test` gives less (`test_call`): tests run
//! without the program's host.

use std::fmt;
use std::io::{Read, Write};

use wasmtime::{Caller, Config, Engine, Extern, ExternType, Linker, Module, Store, Val};

/// The module a WASI program imports from.
pub const MODULE: &str = "wasi_snapshot_preview1";

const EBADF: i32 = 8;
const EINVAL: i32 = 28;
const ENOSYS: i32 = 52;
const ESPIPE: i32 = 70;

/// What the host says where it fails a call: no trap of the engine's.
#[derive(Debug)]
pub struct HostError(pub String);

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for HostError {}

/// `proc_exit`: the program ends, with its status.
#[derive(Debug)]
struct Exit(i32);

impl fmt::Display for Exit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "proc_exit({})", self.0)
    }
}

impl std::error::Error for Exit {}

fn failed<T>(what: &str) -> Result<T, wasmtime::Error> {
    Err(HostError(what.to_string()).into())
}

/// An argument of a call that is an `i32`: an address, a length, a
/// descriptor.
fn arg(params: &[Val], i: usize) -> u32 {
    params.get(i).and_then(Val::i32).unwrap_or(0) as u32
}

/// The module's memory, which WASI reads and writes.
fn memory_of<T>(caller: &mut Caller<'_, T>, name: Option<&str>) -> Result<wasmtime::Memory, wasmtime::Error> {
    match name.and_then(|name| caller.get_export(name)) {
        Some(Extern::Memory(memory)) => Ok(memory),
        _ => failed("WASI call from a module that exports no memory"),
    }
}

fn bytes_at(data: &[u8], at: u32, len: u32) -> Result<&[u8], wasmtime::Error> {
    match data.get(at as usize..).and_then(|rest| rest.get(..len as usize)) {
        Some(bytes) => Ok(bytes),
        None => failed("a WASI call was given an address outside the memory"),
    }
}

fn put(data: &mut [u8], at: u32, bytes: &[u8]) -> Result<(), wasmtime::Error> {
    match data.get_mut(at as usize..).and_then(|rest| rest.get_mut(..bytes.len())) {
        Some(place) => {
            place.copy_from_slice(bytes);
            Ok(())
        }
        None => failed("a WASI call was given an address outside the memory"),
    }
}

fn u32_at(data: &[u8], at: u32) -> Result<u32, wasmtime::Error> {
    Ok(u32::from_le_bytes(bytes_at(data, at, 4)?.try_into().expect("four bytes")))
}

/// The byte ranges a call lists: each an address and a length.
fn ranges(data: &[u8], iovs: u32, count: u32) -> Result<Vec<(u32, u32)>, wasmtime::Error> {
    (0..count).map(|i| Ok((u32_at(data, iovs.wrapping_add(i * 8))?, u32_at(data, iovs.wrapping_add(i * 8 + 4))?))).collect()
}

/// `fd_write` to the standard output (1) or error (2): each buffer written,
/// and their bytes counted in the cell the last argument points to.
fn fd_write<T>(caller: &mut Caller<'_, T>, memory: Option<&str>, params: &[Val], write: Out) -> Result<i32, wasmtime::Error> {
    let fd = arg(params, 0);
    if fd != 1 && fd != 2 {
        return Ok(EBADF);
    }
    let memory = memory_of(caller, memory)?;
    let data = memory.data_mut(&mut *caller);
    let mut total: u32 = 0;
    let mut written = Vec::new();
    for (at, len) in ranges(data, arg(params, 1), arg(params, 2))? {
        written.extend_from_slice(bytes_at(data, at, len)?);
        total = total.wrapping_add(len);
    }
    write(fd, &written);
    put(data, arg(params, 3), &total.to_le_bytes())?;
    Ok(0)
}

/// Where a program's output goes: 1 is standard output, 2 standard error.
pub type Out = fn(u32, &[u8]);

/// To this process's own. A stream that is closed takes nothing, and the
/// program goes on.
pub fn to_streams(fd: u32, bytes: &[u8]) {
    let _ = if fd == 1 {
        let mut out = std::io::stdout().lock();
        out.write_all(bytes).and_then(|_| out.flush())
    } else {
        std::io::stderr().lock().write_all(bytes)
    };
}

/// What `test` gives a module for a function of WASI (reference 12.6): the
/// code it returns, or what fails the test.
pub fn test_call<T>(
    caller: &mut Caller<'_, T>,
    memory: Option<&str>,
    name: &str,
    params: &[Val],
    write: Out,
) -> Result<i32, wasmtime::Error> {
    match name {
        "fd_write" => fd_write(caller, memory, params, write),
        "fd_read" => {
            if arg(params, 0) != 0 {
                return Ok(EBADF);
            }
            let memory = memory_of(caller, memory)?;
            put(memory.data_mut(&mut *caller), arg(params, 3), &0u32.to_le_bytes())?;
            Ok(0)
        }
        "proc_exit" => failed(&format!("proc_exit({}) during a test", arg(params, 0) as i32)),
        _ => Ok(ENOSYS),
    }
}

/// What a program that `run` runs has of its host.
struct Program {
    args: Vec<Vec<u8>>,
    env: Vec<Vec<u8>>,
    started: std::time::Instant,
}

/// Strings laid out for the program: their addresses at `pointers`, and the
/// strings themselves, each ended by a 0, at `buffer`.
fn lay_out(data: &mut [u8], strings: &[Vec<u8>], pointers: u32, buffer: u32) -> Result<(), wasmtime::Error> {
    let mut at = buffer;
    for (i, string) in strings.iter().enumerate() {
        put(data, pointers.wrapping_add(i as u32 * 4), &at.to_le_bytes())?;
        put(data, at, string)?;
        put(data, at.wrapping_add(string.len() as u32), &[0])?;
        at = at.wrapping_add(string.len() as u32 + 1);
    }
    Ok(())
}

/// How many strings there are, and the bytes they take with their 0s.
fn sizes(data: &mut [u8], strings: &[Vec<u8>], count: u32, size: u32) -> Result<(), wasmtime::Error> {
    put(data, count, &(strings.len() as u32).to_le_bytes())?;
    put(data, size, &(strings.iter().map(|s| s.len() as u32 + 1).sum::<u32>()).to_le_bytes())
}

/// What `run` gives a program for a function of WASI.
fn run_call(caller: &mut Caller<'_, Program>, name: &str, params: &[Val]) -> Result<i32, wasmtime::Error> {
    const NAME: Option<&str> = Some("memory");
    let fd = arg(params, 0);
    match name {
        "fd_write" => return fd_write(caller, NAME, params, to_streams),
        "proc_exit" => return Err(Exit(fd as i32).into()),
        "sched_yield" => return Ok(0),
        "fd_close" => return Ok(if fd <= 2 { 0 } else { EBADF }),
        "fd_seek" | "fd_tell" => return Ok(if fd <= 2 { ESPIPE } else { EBADF }),
        // (no directory is opened for the program: it has no file)
        "fd_prestat_get" | "fd_prestat_dir_name" => return Ok(EBADF),
        _ => {}
    }
    let memory = memory_of(caller, NAME)?;
    let (data, program) = memory.data_and_store_mut(&mut *caller);
    match name {
        "args_sizes_get" => sizes(data, &program.args, arg(params, 0), arg(params, 1))?,
        "args_get" => lay_out(data, &program.args, arg(params, 0), arg(params, 1))?,
        "environ_sizes_get" => sizes(data, &program.env, arg(params, 0), arg(params, 1))?,
        "environ_get" => lay_out(data, &program.env, arg(params, 0), arg(params, 1))?,
        "fd_read" => {
            if fd != 0 {
                return Ok(EBADF);
            }
            // One read of the standard input, into the buffers in turn
            let ranges = ranges(data, arg(params, 1), arg(params, 2))?;
            let wanted: usize = ranges.iter().map(|&(_, len)| len as usize).sum();
            let mut read = vec![0; wanted.min(1 << 16)];
            let count = if read.is_empty() { 0 } else { std::io::stdin().lock().read(&mut read).unwrap_or(0) };
            let mut rest = &read[..count];
            for (at, len) in ranges {
                let (now, later) = rest.split_at(rest.len().min(len as usize));
                put(data, at, now)?;
                rest = later;
            }
            put(data, arg(params, 3), &(count as u32).to_le_bytes())?;
        }
        "fd_fdstat_get" => {
            if fd > 2 {
                return Ok(EBADF);
            }
            // A character device, with no flags and every right
            let mut stat = [0u8; 24];
            stat[0] = 2;
            stat[8..].fill(0xff);
            put(data, arg(params, 1), &stat)?;
        }
        "clock_time_get" => {
            let now = match fd {
                0 => std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64),
                1 => program.started.elapsed().as_nanos() as u64,
                _ => return Ok(EINVAL),
            };
            put(data, arg(params, 2), &now.to_le_bytes())?;
        }
        "clock_res_get" => {
            if fd > 1 {
                return Ok(EINVAL);
            }
            put(data, arg(params, 1), &1u64.to_le_bytes())?;
        }
        "random_get" => {
            // (the system's own random bytes, where it has a file of them)
            let mut bytes = vec![0; arg(params, 1) as usize];
            let Ok(()) = std::fs::File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes)) else { return Ok(ENOSYS) };
            put(data, arg(params, 0), &bytes)?;
        }
        _ => return Ok(ENOSYS),
    }
    Ok(0)
}

/// Runs a WASI program: its `_start` export, with the arguments given (the
/// first is its own name), this process's environment and its standard
/// streams. The status it ends with, or the sentence that says why it did
/// not run to its end.
pub fn run(bytes: &[u8], file: &str, args: &[String]) -> Result<i32, String> {
    let engine = Engine::new(&Config::new()).map_err(|e| e.to_string())?;
    let module = Module::new(&engine, bytes).map_err(|e| format!("{file} is no module the engine takes: {e}"))?;
    // What WASI needs of the module, said before it runs (reference 7.2)
    if !matches!(module.get_export("_start"), Some(ExternType::Func(_))) {
        return Err(format!("{file} exports no _start function to run: write export \"_start\" func main()"));
    }
    if !matches!(module.get_export("memory"), Some(ExternType::Memory(_))) {
        return Err(format!("{file} does not export its memory as \"memory\", which WASI reads: write export memory"));
    }
    let env =
        std::env::vars_os().map(|(name, value)| format!("{}={}", name.to_string_lossy(), value.to_string_lossy()).into_bytes()).collect();
    let program = Program { args: args.iter().map(|a| a.clone().into_bytes()).collect(), env, started: std::time::Instant::now() };
    let mut store = Store::new(&engine, program);
    let mut linker: Linker<Program> = Linker::new(&engine);
    for import in module.imports() {
        let (from, name) = (import.module(), import.name());
        let ExternType::Func(ty) = import.ty() else {
            return Err(format!("{file} did not start: {from}.{name} is no function, and run gives a module only the functions of WASI"));
        };
        if from != MODULE {
            return Err(format!("{file} did not start: {from}.{name} is no function of WASI, and run gives a module no other import"));
        }
        let name = name.to_string();
        linker
            .func_new(from, &name.clone(), ty, move |mut caller, params, results| {
                let code = run_call(&mut caller, &name, params)?;
                if let Some(result) = results.first_mut() {
                    *result = Val::I32(code);
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
    }
    let ended = |e: wasmtime::Error, how: &str| match e.downcast_ref::<Exit>() {
        Some(exit) => Ok(exit.0),
        None => Err(format!("{file} {how}: {}", crate::trap_text(&e))),
    };
    let instance = match linker.instantiate(&mut store, &module) {
        Ok(instance) => instance,
        Err(e) => return ended(e, "did not start"),
    };
    let start = instance.get_func(&mut store, "_start").expect("the module exports _start");
    let mut results = vec![Val::I32(0); start.ty(&store).results().len()];
    let status = match start.call(&mut store, &[], &mut results) {
        Ok(()) => Ok(0),
        Err(e) => ended(e, "trapped"),
    };
    let _ = std::io::stdout().flush();
    status
}
