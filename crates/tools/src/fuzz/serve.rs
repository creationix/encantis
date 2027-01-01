//! What the Rust compiler makes of a program, as one JSON object: the shape
//! `fuzz-oracle.ts` gives for the TypeScript compiler. `fuzz --serve` answers
//! a line of standard input with a line of standard output, in a process of
//! its own, so that a panic, a stack that runs out and a compile that does
//! not end are each something the fuzzer sees and goes on from.

use std::io::{BufRead, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Mutex;

use encantis_core::diag::Severity;
use encantis_core::span::LineIndex;
use encantis_core::wasm::emit::emit;
use encantis_core::{compile_sources, Options};
use serde_json::{json, Value};

use super::hostgen;
use crate::execute::{host, run, Which};
use crate::proofs;
use crate::split::{place_in, sources_in};

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The Rust compiler's answer for a source.
pub fn answer(source: &str, run_it: bool, with_wat: bool) -> Value {
    let mut out = serde_json::Map::new();
    let index = LineIndex::new(source);
    let (tested, sources) = match (sources_in(source, true), sources_in(source, false)) {
        (Ok(tested), Ok(sources)) => (tested, sources),
        (Err(e), _) | (_, Err(e)) => {
            let (line, col) = index.line_col(source, e.span.start);
            out.insert("parse".into(), json!({ "message": e.message, "line": line, "col": col }));
            return Value::Object(out);
        }
    };
    out.insert("parse".into(), Value::Null);
    let options = hostgen::options(source);
    let compiled = compile_sources(&tested, Options { tests: true, ..options });
    let place = |d: &encantis_core::diag::Diagnostic| {
        let (line, col) = index.line_col(source, place_in(source, &tested, d.span.start));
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
    let plain = compile_sources(&sources, options);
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
    match run(&bytes, Which::Exports) {
        Ok(mut ran) => {
            endless |= ran.endless;
            match host(&bytes, source) {
                Ok(host) => {
                    endless |= host.endless;
                    ran.calls.extend(host.calls);
                }
                Err(e) => drop(out.insert("callsFailed".into(), json!(e))),
            }
            out.insert("calls".into(), json!(ran.calls));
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
        Some(bytes) => match encantis_cli::validate(&bytes).and_then(|_| run(&bytes, Which::Tests)) {
            Ok(ran) => {
                endless |= ran.endless;
                let failed: Vec<&str> = ran.calls.iter().filter(|(_, r)| r == "trap").map(|(n, _)| n.as_str()).collect();
                let names: Vec<&str> = ran.calls.iter().map(|(n, _)| n.as_str()).collect();
                out.insert("tests".into(), json!({ "ran": names, "failed": failed }));
            }
            Err(e) => {
                out.insert("testBuild".into(), json!(e));
            }
        },
    }
    // And once more with every proof tested where the program runs
    out.insert("proofs".into(), json!(proofs::report(source)));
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
