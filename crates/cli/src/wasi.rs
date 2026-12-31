//! WASI preview1, as much of it as a test has (reference 12.6): tests run
//! without the program's host.

use std::fmt;
use std::io::Write as _;

use wasmtime::{Caller, Extern, Val};

/// The module a WASI program imports from.
pub const MODULE: &str = "wasi_snapshot_preview1";

const EBADF: i32 = 8;
const ENOSYS: i32 = 52;

/// What the host says where it fails a call: no trap of the engine's.
#[derive(Debug)]
pub struct HostError(pub String);

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for HostError {}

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
fn fd_write<T>(caller: &mut Caller<'_, T>, memory: Option<&str>, params: &[Val], write: Write) -> Result<i32, wasmtime::Error> {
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
pub type Write = fn(u32, &[u8]);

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
    write: Write,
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
