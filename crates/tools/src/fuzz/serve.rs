//! What the Rust compiler makes of a program, as one JSON object: the shape
//! `fuzz-oracle.ts` gives for the TypeScript compiler. `fuzz --serve` answers
//! a line of standard input with a line of standard output, in a process of
//! its own, so that a panic, a stack that runs out and a compile that does
//! not end are each something the fuzzer sees and goes on from.

use std::io::{BufRead, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Mutex, OnceLock};

use encantis_core::diag::Severity;
use encantis_core::lower::ASSERT_FAIL;
use encantis_core::span::LineIndex;
use encantis_core::syntax::{parse_rule, Rule};
use encantis_core::wasm::emit::emit;
use encantis_core::{compile, Options};
use serde_json::{json, Value};

/// What a call of an export may use before it is taken not to end.
const FUEL: u64 = 3_000_000;

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn engine() -> &'static wasmtime::Engine {
    static ENGINE: OnceLock<wasmtime::Engine> = OnceLock::new();
    ENGINE.get_or_init(|| {
        let mut config = wasmtime::Config::new();
        config.consume_fuel(true);
        wasmtime::Engine::new(&config).expect("an engine")
    })
}

/// A result as `fuzz-oracle.ts` writes it: an i64 in decimal, any other
/// number by the bits of the f64 it is.
fn shown(value: Option<&wasmtime::Val>) -> String {
    let bits = |f: f64| if f.is_nan() { "nan".to_string() } else { format!("{:x}", f.to_bits()) };
    match value {
        None => "none".into(),
        Some(wasmtime::Val::I32(n)) => bits(*n as f64),
        Some(wasmtime::Val::I64(n)) => format!("i{n}"),
        Some(wasmtime::Val::F32(f)) => bits(f32::from_bits(*f) as f64),
        Some(wasmtime::Val::F64(f)) => bits(f64::from_bits(*f)),
        Some(_) => "other".into(),
    }
}

/// Calls the exports of a module that take nothing, in the order written, on
/// one instance: each with what it gave, or `trap`. With `tests`, the
/// `test:` exports alone. The flag says that one did not end in its fuel, or
/// ran out of stack, which another engine may do at another depth.
fn run(bytes: &[u8], tests: bool) -> Result<(Vec<(String, String)>, bool), String> {
    use wasmtime::{Extern, Linker, Module, Store, Val};
    let module = Module::new(engine(), bytes).map_err(|e| format!("the engine refuses the module: {e}"))?;
    let mut store: Store<()> = Store::new(engine(), ());
    store.set_fuel(FUEL).map_err(|e| e.to_string())?;
    let mut linker: Linker<()> = Linker::new(engine());
    linker.func_wrap("test", ASSERT_FAIL, |_offset: i32| {}).map_err(|e| e.to_string())?;
    let instance = linker.instantiate(&mut store, &module).map_err(|e| format!("cannot instantiate: {e}"))?;
    let names: Vec<String> = module.exports().map(|e| e.name().to_string()).collect();
    let mut out = Vec::new();
    let mut endless = false;
    for name in names {
        if tests != name.starts_with("test:") {
            continue;
        }
        let Some(Extern::Func(func)) = instance.get_export(&mut store, &name) else { continue };
        let ty = func.ty(&store);
        if ty.params().len() != 0 {
            continue;
        }
        let mut results = vec![Val::I32(0); ty.results().len()];
        store.set_fuel(FUEL).map_err(|e| e.to_string())?;
        match func.call(&mut store, &[], &mut results) {
            // (a value of several registers is each of them, in order)
            Ok(()) if results.len() > 1 => {
                let each: Vec<String> = results.iter().map(|value| shown(Some(value))).collect();
                out.push((name, each.join(",")));
            }
            Ok(()) => out.push((name, shown(results.first()))),
            Err(trap) => {
                let said = format!("{trap:#}");
                if said.contains("fuel") || said.contains("call stack exhausted") {
                    endless = true;
                }
                out.push((name, "trap".into()));
            }
        }
    }
    Ok((out, endless))
}

/// The Rust compiler's answer for a source.
pub fn answer(source: &str, run_it: bool, with_wat: bool) -> Value {
    let mut out = serde_json::Map::new();
    if let Err(e) = parse_rule(source, Rule::Module) {
        let (line, col) = LineIndex::new(source).line_col(source, e.span.start);
        out.insert("parse".into(), json!({ "message": e.message, "line": line, "col": col }));
        return Value::Object(out);
    }
    out.insert("parse".into(), Value::Null);
    let compiled = compile(source, Options { tests: true, check_host: false });
    let index = LineIndex::new(source);
    let place = |d: &encantis_core::diag::Diagnostic| {
        let (line, col) = index.line_col(source, d.span.start);
        json!({ "message": d.message, "line": line, "col": col })
    };
    let errors: Vec<Value> = compiled.diagnostics.iter().filter(|d| d.severity == Severity::Error).map(place).collect();
    let unsupported: Vec<Value> = compiled.unsupported().map(|d| Value::String(d.message.clone())).collect();
    let stop = !errors.is_empty() || !unsupported.is_empty();
    out.insert("errors".into(), Value::Array(errors));
    out.insert("unsupported".into(), Value::Array(unsupported));
    if stop {
        return Value::Object(out);
    }
    // The module as `ents wasm` builds it, without its tests
    let plain = compile(source, Options { tests: false, check_host: false });
    let Some(module) = &plain.module else {
        let why =
            plain.diagnostics.iter().find(|d| d.severity != Severity::Warning).map_or("no module and no error", |d| d.message.as_str());
        out.insert("build".into(), json!(format!("without its tests: {why}")));
        return Value::Object(out);
    };
    let bytes = emit(module);
    if with_wat {
        out.insert("wat".into(), json!(encantis_core::wasm::wat::print(module)));
    }
    if let Err(e) = encantis_cli::validate(&bytes) {
        out.insert("build".into(), json!(format!("invalid wasm: {e}")));
        return Value::Object(out);
    }
    out.insert("wasm".into(), json!(hex(&bytes)));
    if !run_it {
        return Value::Object(out);
    }
    let mut endless = false;
    match run(&bytes, false) {
        Ok((calls, more)) => {
            endless |= more;
            out.insert("calls".into(), json!(calls));
        }
        Err(e) => {
            out.insert("callsFailed".into(), json!(e));
        }
    }
    let built = compiled.module.as_ref().map(emit);
    match built {
        None => {
            out.insert("testBuild".into(), json!("no module"));
        }
        Some(bytes) => match encantis_cli::validate(&bytes).and_then(|_| run(&bytes, true)) {
            Ok((ran, more)) => {
                endless |= more;
                let failed: Vec<&str> = ran.iter().filter(|(_, r)| r == "trap").map(|(n, _)| n.as_str()).collect();
                let names: Vec<&str> = ran.iter().map(|(n, _)| n.as_str()).collect();
                out.insert("tests".into(), json!({ "ran": names, "failed": failed }));
            }
            Err(e) => {
                out.insert("testBuild".into(), json!(e));
            }
        },
    }
    out.insert("endless".into(), json!(endless));
    Value::Object(out)
}

/// `fuzz --serve`: a request a line, `{ id, content, run, wat }`, and its
/// answer a line. A panic is an answer too, with where it was.
pub fn serve() {
    static LAST_PANIC: Mutex<String> = Mutex::new(String::new());
    std::panic::set_hook(Box::new(|info| {
        let at = info.location().map_or(String::new(), |l| format!(" at {}:{}", l.file(), l.line()));
        let said =
            info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned());
        *LAST_PANIC.lock().unwrap_or_else(|e| e.into_inner()) = format!("{}{at}", said.unwrap_or_default());
    }));
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(ask) = serde_json::from_str::<Value>(&line) else { continue };
        let id = ask.get("id").cloned().unwrap_or(Value::Null);
        let source = ask.get("content").and_then(Value::as_str).unwrap_or("");
        let run_it = ask.get("run").and_then(Value::as_bool).unwrap_or(true);
        let with_wat = ask.get("wat").and_then(Value::as_bool).unwrap_or(false);
        let mut out = match catch_unwind(AssertUnwindSafe(|| answer(source, run_it, with_wat))) {
            Ok(out) => out,
            Err(_) => json!({ "panic": LAST_PANIC.lock().unwrap_or_else(|e| e.into_inner()).clone() }),
        };
        out["id"] = id;
        let mut lock = stdout.lock();
        if writeln!(lock, "{out}").and_then(|_| lock.flush()).is_err() {
            break;
        }
    }
}
