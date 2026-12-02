//! The test host (`test_host.rs`, the port of test-host.ts) on modules
//! written by hand, as the generator writes a test build: `test:<name>`
//! exports, `test.__assert_fail`, and whatever else a module imports.
#![cfg(feature = "run")]

use std::sync::{Arc, Mutex};

use encantis_cli::test_host::{create_test_host, engine, message_of, StandIn, TestHost, WriteFn};
use encantis_cli::wasm::wat_to_wasm;
use encantis_cli::wasmtime::{Instance, Module, Val};

struct Hosted {
    host: TestHost,
    instance: Instance,
    written: Arc<Mutex<Vec<(i32, Vec<u8>)>>>,
}

fn start(wat: &str, stand_ins: &[StandIn]) -> Result<Hosted, String> {
    let engine = engine().unwrap();
    let module = Module::new(&engine, wat_to_wasm(wat).unwrap()).unwrap();
    let written: Arc<Mutex<Vec<(i32, Vec<u8>)>>> = Arc::default();
    let sink = written.clone();
    let write: WriteFn = Box::new(move |fd, bytes| sink.lock().unwrap().push((fd, bytes.to_vec())));
    let mut host = create_test_host(&engine, &module, Some(write), stand_ins).map_err(|e| message_of(&e))?;
    let instance = host.instantiate(&module).map_err(|e| message_of(&e))?;
    Ok(Hosted { host, instance, written })
}

impl Hosted {
    /// A test's outcome: `Ok`, or what it failed with and the offset its
    /// assert gave
    fn call(&mut self, name: &str) -> Result<(), (String, i64)> {
        self.host.store.data_mut().failed_offset = -1;
        let func = self.instance.get_func(&mut self.host.store, name).unwrap();
        let mut results = vec![Val::I32(0); func.ty(&self.host.store).results().len()];
        func.call(&mut self.host.store, &[], &mut results).map_err(|e| (message_of(&e), self.host.store.data().failed_offset))
    }
}

#[test]
fn a_failed_assert_gives_its_offset_and_traps() {
    let mut m = start(
        r#"(module
  (import "test" "__assert_fail" (func $__assert_fail (param i32)))
  (func $add (param $a i32) (param $b i32) (result i32) (i32.add (local.get $a) (local.get $b)))
  (func (export "test:adds")
    (if (i32.eqz (i32.eq (call $add (i32.const 1) (i32.const 2)) (i32.const 3))) (then (call $__assert_fail (i32.const 40)) (unreachable))))
  (func (export "test:fails")
    (if (i32.eqz (i32.eq (call $add (i32.const 1) (i32.const 2)) (i32.const 4))) (then (call $__assert_fail (i32.const 77)) (unreachable))))
  (func (export "test:plain trap") (unreachable)))"#,
        &[],
    )
    .unwrap();
    assert_eq!(m.call("test:adds"), Ok(()));
    assert_eq!(m.call("test:fails"), Err(("wasm trap: wasm `unreachable` instruction executed".to_string(), 77)));
    // The offset of one test is not the next one's
    assert_eq!(m.call("test:plain trap"), Err(("wasm trap: wasm `unreachable` instruction executed".to_string(), -1)));
    assert_eq!(m.call("test:adds"), Ok(()));
}

#[test]
fn traps_are_worded_by_the_engine() {
    let mut m = start(
        r#"(module
  (memory (export "mem") 1)
  (func $rec (param i32) (result i32) (i32.add (call $rec (local.get 0)) (i32.const 1)))
  (func (export "test:div0") (drop (i32.div_s (i32.const 4) (i32.const 0))))
  (func (export "test:overflow") (drop (i32.div_s (i32.const -2147483648) (i32.const -1))))
  (func (export "test:oob") (drop (i32.load (i32.const -16))))
  (func (export "test:trunc") (drop (i32.trunc_f64_s (f64.const 1e300))))
  (func (export "test:nan") (drop (i32.trunc_f64_s (f64.const nan))))
  (func (export "test:stack") (drop (call $rec (i32.const 0)))))"#,
        &[],
    )
    .unwrap();
    let message = |m: &mut Hosted, name: &str| m.call(name).unwrap_err().0;
    assert_eq!(message(&mut m, "test:div0"), "wasm trap: integer divide by zero");
    assert_eq!(message(&mut m, "test:overflow"), "wasm trap: integer overflow");
    assert_eq!(message(&mut m, "test:oob"), "wasm trap: out of bounds memory access");
    assert_eq!(message(&mut m, "test:trunc"), "wasm trap: integer overflow");
    assert_eq!(message(&mut m, "test:nan"), "wasm trap: invalid conversion to integer");
    assert_eq!(message(&mut m, "test:stack"), "wasm trap: call stack exhausted");
}

const WASI: &str = r#"(module
  (import "wasi_snapshot_preview1" "fd_write" (func $fd_write (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_read" (func $fd_read (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_sync" (func $fd_sync (param i32) (result i32)))
  (import "wasi_snapshot_preview1" "clock_time_get" (func $clock (param i32 i64 i32) (result i32)))
  (import "wasi_snapshot_preview1" "proc_exit" (func $proc_exit (param i32)))
  MEMORY
  (data (i32.const 64) "hello, world\n")
  ;; two iovecs at 16: (64, 7) and (71, 6)
  (data (i32.const 16) "\40\00\00\00\07\00\00\00\47\00\00\00\06\00\00\00")
  (func (export "test:writes") (result i32)
    (call $fd_write (i32.const 1) (i32.const 16) (i32.const 2) (i32.const 8)))
  (func (export "test:written") (result i32) (i32.load (i32.const 8)))
  (func (export "test:stderr") (result i32)
    (call $fd_write (i32.const 2) (i32.const 16) (i32.const 1) (i32.const 8)))
  (func (export "test:bad fd") (result i32)
    (call $fd_write (i32.const 3) (i32.const 16) (i32.const 2) (i32.const 8)))
  (func (export "test:outside") (result i32)
    (call $fd_write (i32.const 1) (i32.const -8) (i32.const 1) (i32.const 8)))
  (func (export "test:reads") (result i32)
    (i32.store (i32.const 8) (i32.const 99))
    (call $fd_read (i32.const 0) (i32.const 16) (i32.const 1) (i32.const 8)))
  (func (export "test:reads a file") (result i32)
    (call $fd_read (i32.const 4) (i32.const 16) (i32.const 1) (i32.const 8)))
  (func (export "test:enosys") (result i32)
    (i32.add (call $fd_sync (i32.const 1)) (call $clock (i32.const 0) (i64.const 0) (i32.const 0))))
  (func (export "test:exits") (call $proc_exit (i32.const 4))))"#;

fn result_of(m: &mut Hosted, name: &str) -> Result<i32, String> {
    let func = m.instance.get_func(&mut m.host.store, name).unwrap();
    let mut results = vec![Val::I32(-1); func.ty(&m.host.store).results().len()];
    func.call(&mut m.host.store, &[], &mut results).map_err(|e| message_of(&e))?;
    Ok(results.first().map_or(-1, Val::unwrap_i32))
}

#[test]
fn wasi_writes_reach_the_host_stdin_is_empty_and_the_rest_is_enosys() {
    let mut m = start(&WASI.replace("MEMORY", r#"(memory (export "memory") 1)"#), &[]).unwrap();
    assert_eq!(result_of(&mut m, "test:writes"), Ok(0));
    assert_eq!(result_of(&mut m, "test:written"), Ok(13));
    assert_eq!(*m.written.lock().unwrap(), [(1, b"hello, ".to_vec()), (1, b"world\n".to_vec())]);
    assert_eq!(result_of(&mut m, "test:stderr"), Ok(0));
    assert_eq!(result_of(&mut m, "test:written"), Ok(7));
    assert_eq!(m.written.lock().unwrap().last().unwrap(), &(2, b"hello, ".to_vec()));
    // EBADF, and nothing written
    assert_eq!(result_of(&mut m, "test:bad fd"), Ok(8));
    assert_eq!(result_of(&mut m, "test:reads a file"), Ok(8));
    assert_eq!(m.written.lock().unwrap().len(), 3);
    assert_eq!(result_of(&mut m, "test:outside"), Err("Offset is outside the bounds of the DataView".to_string()));
    // Nothing to read: 0 bytes
    assert_eq!(result_of(&mut m, "test:reads"), Ok(0));
    assert_eq!(result_of(&mut m, "test:written"), Ok(0));
    assert_eq!(result_of(&mut m, "test:enosys"), Ok(104));
    assert_eq!(result_of(&mut m, "test:exits"), Err("proc_exit(4) during a test".to_string()));
}

#[test]
fn a_wasi_call_needs_an_exported_memory() {
    let mut m = start(&WASI.replace("MEMORY", "(memory 1)"), &[]).unwrap();
    assert_eq!(result_of(&mut m, "test:writes"), Err("WASI call from a module that exports no memory".to_string()));
    assert_eq!(result_of(&mut m, "test:reads"), Err("WASI call from a module that exports no memory".to_string()));
    // The fd is looked at first
    assert_eq!(result_of(&mut m, "test:bad fd"), Ok(8));
    assert_eq!(result_of(&mut m, "test:enosys"), Ok(104));
}

#[test]
fn any_other_imported_function_fails_when_a_test_calls_it() {
    let mut m = start(
        r#"(module
  (import "env" "log" (func $log (param i32)))
  (import "dom" "every" (func $every (param i32) (result externref)))
  (import "env" "wide" (func $wide (param i64 f64 v128) (result i32 i64)))
  (func (export "test:quiet") (result i32) (i32.const 1))
  (func (export "test:logs") (call $log (i32.const 1)))
  (func (export "test:every") (drop (call $every (i32.const 1)))))"#,
        &[],
    )
    .unwrap();
    assert_eq!(result_of(&mut m, "test:quiet"), Ok(1));
    assert_eq!(m.call("test:logs"), Err(("host import env.log isn't available in tests".to_string(), -1)));
    assert_eq!(m.call("test:every"), Err(("host import dom.every isn't available in tests".to_string(), -1)));
}

const GLOBALS: &str = r#"(module
  (import "env" "c" (global $c externref))
  (import "env" "plain" (global $plain externref))
  (import "env" "n" (global $n i32))
  (import "env" "big" (global $big (mut i64)))
  (import "env" "x" (global $x f64))
  (import "env" "f" (global $f funcref))
  (func (export "test:zeros") (result i32)
    (i32.and
      (i32.and (ref.is_null (global.get $c)) (i32.eqz (global.get $n)))
      (i32.and (i64.eqz (global.get $big)) (i32.and (f64.eq (global.get $x) (f64.const 0)) (ref.is_null (global.get $f))))))
  (func (export "test:plain is null") (result i32) (ref.is_null (global.get $plain)))
  (func $__host_globals (if (ref.is_null (global.get $plain)) (then (unreachable))))
  START)"#;

#[test]
fn an_imported_global_is_the_zero_of_its_type_but_a_plain_host_reference() {
    let plain = [StandIn { module: "env".to_string(), name: "plain".to_string() }];
    let mut m = start(&GLOBALS.replace("START", "(start $__host_globals)"), &plain).unwrap();
    assert_eq!(result_of(&mut m, "test:zeros"), Ok(1));
    assert_eq!(result_of(&mut m, "test:plain is null"), Ok(0));
    // Without the stand-in the module's own check stops it as it starts
    let stopped = start(&GLOBALS.replace("START", "(start $__host_globals)"), &[]).err().unwrap();
    assert_eq!(stopped, "wasm trap: wasm `unreachable` instruction executed");
    let mut unchecked = start(&GLOBALS.replace("START", ""), &[]).unwrap();
    assert_eq!(result_of(&mut unchecked, "test:plain is null"), Ok(1));
}

#[test]
fn a_module_that_does_not_start_says_why() {
    // Data that does not fit its memory
    let data = start(r#"(module (memory 1 1) (data (i32.const 65530) "0123456789") (func (export "test:never")))"#, &[]).err().unwrap();
    assert_eq!(data, "wasm trap: out of bounds memory access");
    // Nothing a JavaScript host could give: a memory, a table, a v128
    for (import, label) in [("(memory 1)", "env:m"), ("(table 1 funcref)", "env:m"), ("(global v128)", "env:m")] {
        let wat = format!(r#"(module (import "env" "m" {import}) (func (export "test:never")))"#);
        assert_eq!(start(&wat, &[]).err().unwrap(), format!("import {label} is not something the test host provides"));
    }
}

#[test]
fn simd_multi_value_and_bulk_memory_run() {
    let mut m = start(
        r#"(module
  (memory (export "mem") 1)
  (func $pair (result i32 i32) (i32.const 40) (i32.const 2))
  (func (export "test:all") (result i32)
    (memory.fill (i32.const 0) (i32.const 7) (i32.const 16))
    (i32.add
      (i32.add (call $pair))
      (i32x4.extract_lane 1 (i32x4.add (v128.load (i32.const 0)) (i32x4.splat (i32.const 1)))))))"#,
        &[],
    )
    .unwrap();
    assert_eq!(result_of(&mut m, "test:all"), Ok(42 + 0x0707_0707 + 1));
}
