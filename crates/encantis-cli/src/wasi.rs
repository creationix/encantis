//! WASI preview1 for `encantis run`, as `node:wasi` gave it to the TypeScript
//! command: the arguments, the environment, the clocks, random bytes, and
//! standard input, output and error. No directory is opened for the program
//! (cli.ts gives no preopens), so every path call fails with EBADF.
//!
//! It is written here, not taken from `wasmtime-wasi`, because that one
//! refuses a pointer that is not aligned (`Pointer not aligned to 4`), which
//! node:wasi, Bun and a browser's polyfill take, and Encantis gives its data
//! no alignment: examples/wasi/tee would not run.

use std::io::{IsTerminal, Read, Write};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use wasmtime::{Caller, Error, Extern, ExternType, Func, Memory, Module, Store, Val, ValType};

const ESUCCESS: i32 = 0;
const EBADF: i32 = 8;
const EFAULT: i32 = 21;
const EINVAL: i32 = 28;
const EIO: i32 = 29;
const ENOSYS: i32 = 52;
const ESPIPE: i32 = 70;

const FILETYPE_UNKNOWN: u8 = 0;
const FILETYPE_CHARACTER_DEVICE: u8 = 2;
const FILETYPE_REGULAR_FILE: u8 = 4;

/// `proc_exit(code)`: what a call into the program fails with
#[derive(Debug)]
pub struct Exit(pub i32);

impl std::fmt::Display for Exit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the program exited with code {}", self.0)
    }
}

impl std::error::Error for Exit {}

pub struct WasiState {
    args: Vec<Vec<u8>>,
    env: Vec<Vec<u8>>,
    started: Instant,
}

impl WasiState {
    /// `args` are the program's, its name first; the environment is the
    /// process's.
    pub fn new(args: &[String]) -> WasiState {
        let env = std::env::vars_os().map(|(k, v)| format!("{}={}", k.to_string_lossy(), v.to_string_lossy()).into_bytes()).collect();
        WasiState { args: args.iter().map(|a| a.clone().into_bytes()).collect(), env, started: Instant::now() }
    }
}

/// What the module imports, in its order: each function of
/// `wasi_snapshot_preview1`. Anything else it imports is an error, as
/// instantiating it with only WASI's imports is in JavaScript.
pub fn imports(store: &mut Store<WasiState>, module: &Module) -> Result<Vec<Extern>, Error> {
    let mut externs = Vec::new();
    for import in module.imports() {
        let name = import.name().to_string();
        match import.ty() {
            ExternType::Func(ty) if import.module() == "wasi_snapshot_preview1" => {
                let result = ty.results().next();
                let func = Func::new(&mut *store, ty, move |caller, params, results| {
                    let code = call(&name, caller, params)?;
                    if let Some(slot) = results.first_mut() {
                        *slot = match result {
                            Some(ValType::I64) => Val::I64(i64::from(code)),
                            _ => Val::I32(code),
                        };
                    }
                    Ok(())
                });
                externs.push(func.into());
            }
            _ => return Err(Error::msg(format!("import {}:{name} must be an object", import.module()))),
        }
    }
    Ok(externs)
}

fn arg(params: &[Val], i: usize) -> u64 {
    match params.get(i) {
        Some(Val::I32(n)) => u64::from(*n as u32),
        Some(Val::I64(n)) => *n as u64,
        _ => 0,
    }
}

/// The program's memory: its export `memory`
fn memory(caller: &mut Caller<'_, WasiState>) -> Result<Memory, Error> {
    caller.get_export("memory").and_then(Extern::into_memory).ok_or_else(|| Error::msg("instance.exports.memory must be a WebAssembly.Memory"))
}

/// A WASI call's errno where a pointer leaves the memory
type Call<T> = Result<T, i32>;

fn slice(data: &[u8], at: u64, len: u64) -> Call<&[u8]> {
    let (at, len) = (usize::try_from(at).map_err(|_| EFAULT)?, usize::try_from(len).map_err(|_| EFAULT)?);
    data.get(at..at.checked_add(len).ok_or(EFAULT)?).ok_or(EFAULT)
}

fn slice_mut(data: &mut [u8], at: u64, len: u64) -> Call<&mut [u8]> {
    let (at, len) = (usize::try_from(at).map_err(|_| EFAULT)?, usize::try_from(len).map_err(|_| EFAULT)?);
    data.get_mut(at..at.checked_add(len).ok_or(EFAULT)?).ok_or(EFAULT)
}

fn put(data: &mut [u8], at: u64, bytes: &[u8]) -> Call<()> {
    slice_mut(data, at, bytes.len() as u64)?.copy_from_slice(bytes);
    Ok(())
}

fn u32_at(data: &[u8], at: u64) -> Call<u32> {
    Ok(u32::from_le_bytes(slice(data, at, 4)?.try_into().expect("four bytes")))
}

fn u64_at(data: &[u8], at: u64) -> Call<u64> {
    Ok(u64::from_le_bytes(slice(data, at, 8)?.try_into().expect("eight bytes")))
}

/// `(ptr, len)` of each of `count` iovecs at `iovs`
fn iovecs(data: &[u8], iovs: u64, count: u64) -> Call<Vec<(u64, u64)>> {
    let mut found = Vec::new();
    for i in 0..count {
        let at = iovs.checked_add(i.checked_mul(8).ok_or(EFAULT)?).ok_or(EFAULT)?;
        found.push((u64::from(u32_at(data, at)?), u64::from(u32_at(data, at + 4)?)));
    }
    Ok(found)
}

/// A list of strings as `args_get` and `environ_get` lay it out: a pointer
/// to each at `pointers`, the strings themselves, each ended by a zero, from
/// `buffer`.
fn put_strings(data: &mut [u8], strings: &[Vec<u8>], pointers: u64, buffer: u64) -> Call<()> {
    let mut at = buffer;
    for (i, string) in strings.iter().enumerate() {
        put(data, pointers + 4 * i as u64, &(at as u32).to_le_bytes())?;
        put(data, at, string)?;
        put(data, at + string.len() as u64, &[0])?;
        at += string.len() as u64 + 1;
    }
    Ok(())
}

fn put_sizes(data: &mut [u8], strings: &[Vec<u8>], count: u64, size: u64) -> Call<()> {
    put(data, count, &(strings.len() as u32).to_le_bytes())?;
    put(data, size, &(strings.iter().map(|s| s.len() + 1).sum::<usize>() as u32).to_le_bytes())
}

/// What a standard stream is: a terminal, a file, or something else (a pipe)
fn filetype(fd: u64) -> u8 {
    let terminal = match fd {
        0 => std::io::stdin().is_terminal(),
        1 => std::io::stdout().is_terminal(),
        _ => std::io::stderr().is_terminal(),
    };
    if terminal {
        FILETYPE_CHARACTER_DEVICE
    } else if std::fs::metadata(format!("/dev/fd/{fd}")).is_ok_and(|m| m.is_file()) {
        FILETYPE_REGULAR_FILE
    } else {
        FILETYPE_UNKNOWN
    }
}

fn nanoseconds(clock: u64, started: Instant) -> Call<u64> {
    match clock {
        // realtime
        0 => Ok(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64)),
        // monotonic, and the two CPU clocks
        1..=3 => Ok(started.elapsed().as_nanos() as u64),
        _ => Err(EINVAL),
    }
}

fn random(bytes: &mut [u8]) -> Call<()> {
    if let Ok(mut source) = std::fs::File::open("/dev/urandom") {
        if source.read_exact(bytes).is_ok() {
            return Ok(());
        }
    }
    // No such device: the hasher's keys are the system's random numbers
    use std::hash::{BuildHasher, Hasher};
    for chunk in bytes.chunks_mut(8) {
        let word = std::collections::hash_map::RandomState::new().build_hasher().finish().to_le_bytes();
        chunk.copy_from_slice(&word[..chunk.len()]);
    }
    Ok(())
}

fn call(name: &str, mut caller: Caller<'_, WasiState>, p: &[Val]) -> Result<i32, Error> {
    if name == "proc_exit" {
        return Err(Error::new(Exit(arg(p, 0) as i32)));
    }
    let memory = memory(&mut caller)?;
    let (data, state) = memory.data_and_store_mut(&mut caller);
    let done = |result: Call<()>| match result {
        Ok(()) => ESUCCESS,
        Err(errno) => errno,
    };
    let fd = arg(p, 0);
    Ok(match name {
        "args_get" => done(put_strings(data, &state.args, arg(p, 0), arg(p, 1))),
        "args_sizes_get" => done(put_sizes(data, &state.args, arg(p, 0), arg(p, 1))),
        "environ_get" => done(put_strings(data, &state.env, arg(p, 0), arg(p, 1))),
        "environ_sizes_get" => done(put_sizes(data, &state.env, arg(p, 0), arg(p, 1))),
        "clock_res_get" => done(nanoseconds(arg(p, 0), state.started).and_then(|_| put(data, arg(p, 1), &1u64.to_le_bytes()))),
        "clock_time_get" => done(nanoseconds(arg(p, 0), state.started).and_then(|now| put(data, arg(p, 2), &now.to_le_bytes()))),
        "random_get" => done(slice_mut(data, arg(p, 0), arg(p, 1)).and_then(random)),
        "sched_yield" => ESUCCESS,
        "fd_write" if fd == 1 || fd == 2 => done((|| {
            let mut total: u32 = 0;
            for (ptr, len) in iovecs(data, arg(p, 1), arg(p, 2))? {
                let bytes = slice(data, ptr, len)?;
                let written = if fd == 1 {
                    let mut stdout = std::io::stdout().lock();
                    stdout.write_all(bytes).and_then(|()| stdout.flush())
                } else {
                    std::io::stderr().lock().write_all(bytes)
                };
                written.map_err(|_| EIO)?;
                total = total.wrapping_add(len as u32);
            }
            put(data, arg(p, 3), &total.to_le_bytes())
        })()),
        "fd_read" if fd == 0 => done((|| {
            let mut total: u32 = 0;
            for (ptr, len) in iovecs(data, arg(p, 1), arg(p, 2))? {
                let buffer = slice_mut(data, ptr, len)?;
                let read = std::io::stdin().lock().read(buffer).map_err(|_| EIO)?;
                total = total.wrapping_add(read as u32);
                // Less than asked for: what there is now, or the end
                if read < buffer.len() {
                    break;
                }
            }
            put(data, arg(p, 3), &total.to_le_bytes())
        })()),
        "fd_fdstat_get" if fd <= 2 => done((|| {
            let filetype = filetype(fd);
            // Every right, but to seek and tell in a terminal
            let rights: u64 = if filetype == FILETYPE_CHARACTER_DEVICE { !((1 << 2) | (1 << 5)) } else { u64::MAX };
            let mut stat = [0u8; 24];
            stat[0] = filetype;
            stat[8..16].copy_from_slice(&rights.to_le_bytes());
            stat[16..24].copy_from_slice(&rights.to_le_bytes());
            put(data, arg(p, 1), &stat)
        })()),
        "fd_filestat_get" if fd <= 2 => done((|| {
            let mut stat = [0u8; 64];
            stat[16] = filetype(fd);
            put(data, arg(p, 1), &stat)
        })()),
        "fd_seek" | "fd_tell" if fd <= 2 => ESPIPE,
        "fd_close" | "fd_sync" | "fd_datasync" | "fd_fdstat_set_flags" if fd <= 2 => ESUCCESS,
        "poll_oneoff" => done(poll(data, state.started, arg(p, 0), arg(p, 1), arg(p, 2), arg(p, 3))),
        // No file is open but the standard three, and no directory to open one in
        _ if name.starts_with("fd_") || name.starts_with("path_") => EBADF,
        _ => ENOSYS,
    })
}

/// `poll_oneoff`: sleeps until the first clock asked for, and says it has
/// gone off; with no clock, every stream asked about is ready.
fn poll(data: &mut [u8], started: Instant, subscriptions: u64, events: u64, count: u64, stored: u64) -> Call<()> {
    if count == 0 {
        return Err(EINVAL);
    }
    // (userdata, kind, nanoseconds to wait for a clock)
    let mut asked: Vec<(u64, u8, u64)> = Vec::new();
    for i in 0..count {
        let at = subscriptions.checked_add(i.checked_mul(48).ok_or(EFAULT)?).ok_or(EFAULT)?;
        let userdata = u64_at(data, at)?;
        let kind = slice(data, at + 8, 1)?[0];
        let mut wait = 0;
        if kind == 0 {
            let clock = u64::from(u32_at(data, at + 16)?);
            let timeout = u64_at(data, at + 24)?;
            let absolute = slice(data, at + 40, 1)?[0] & 1 != 0;
            wait = if absolute { timeout.saturating_sub(nanoseconds(clock, started)?) } else { timeout };
        }
        asked.push((userdata, kind, wait));
    }
    let first = asked.iter().filter(|a| a.1 == 0).map(|a| a.2).min();
    if let Some(wait) = first {
        std::thread::sleep(Duration::from_nanos(wait));
    }
    let mut n: u32 = 0;
    for (userdata, kind, wait) in asked {
        let ready = match first {
            Some(first) => kind == 0 && wait == first,
            None => true,
        };
        if ready {
            let mut event = [0u8; 32];
            event[..8].copy_from_slice(&userdata.to_le_bytes());
            event[10] = kind;
            put(data, events + 32 * u64::from(n), &event)?;
            n += 1;
        }
    }
    put(data, stored, &n.to_le_bytes())
}
