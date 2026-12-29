//! The Rust compiler beside the TypeScript one, case by case: the oracle
//! (`oracle.ts`) says what the TypeScript compiler makes of each case, and
//! this says where the Rust compiler makes something else. The TypeScript
//! compiler is scaffolding, not truth: a difference is a bug here or a
//! change made on purpose, to be recorded.

use std::collections::HashMap;

use encantis_core::diag::Severity;
use encantis_core::span::LineIndex;
use encantis_core::syntax::Rule;
use encantis_core::wasm::emit::emit;
use encantis_core::{compile, Options};
use serde_json::Value;

use crate::spec::Case;

#[derive(Default, Debug)]
pub struct Tally {
    /// Module cases the oracle has an answer for
    pub compared: usize,
    pub unsupported: usize,
    pub same_errors: usize,
    /// The same messages, at other places
    pub other_places: usize,
    pub other_errors: usize,
    pub same_wasm: usize,
    pub other_wasm: usize,
    pub lines: Vec<String>,
}

pub fn read_oracle(text: &str) -> HashMap<String, Value> {
    text.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| Some((v.get("id")?.as_str()?.to_string(), v)))
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn diff(cases: &[Case], oracle: &HashMap<String, Value>) -> Tally {
    let mut tally = Tally::default();
    for case in cases {
        if Rule::named(case.rule()) != Some(Rule::Module) {
            continue;
        }
        let Some(theirs) = oracle.get(&case.id()) else { continue };
        if !theirs.get("parse").is_some_and(Value::is_null) {
            continue;
        }
        let Some(their_errors) = theirs.get("errors").and_then(Value::as_array) else { continue };
        tally.compared += 1;
        let source = &case.block.content;
        let compiled = compile(source, Options { tests: true });
        if compiled.unsupported().next().is_some() {
            tally.unsupported += 1;
            continue;
        }
        let index = LineIndex::new(source);
        let ours: Vec<(String, u32, u32)> = compiled
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| {
                let (line, col) = index.line_col(source, d.span.start);
                (d.message.clone(), line, col)
            })
            .collect();
        let theirs_list: Vec<(String, u32, u32)> = their_errors
            .iter()
            .map(|e| {
                let n = |k: &str| e.get(k).and_then(Value::as_u64).unwrap_or(0) as u32;
                (e.get("message").and_then(Value::as_str).unwrap_or("").to_string(), n("line"), n("col"))
            })
            .collect();
        let same_messages = ours.len() == theirs_list.len() && ours.iter().zip(&theirs_list).all(|(a, b)| a.0 == b.0);
        if !same_messages {
            tally.other_errors += 1;
            tally.lines.push(format!("{} errors differ\n    rust: {:?}\n    ts:   {:?}", case.id(), ours, theirs_list));
            continue;
        }
        if ours == theirs_list {
            tally.same_errors += 1;
        } else {
            tally.other_places += 1;
            tally.lines.push(format!("{} places differ\n    rust: {:?}\n    ts:   {:?}", case.id(), ours, theirs_list));
        }
        if !ours.is_empty() {
            continue;
        }
        let Some(their_wasm) = theirs.get("wasm").and_then(Value::as_str) else { continue };
        let plain = compile(source, Options { tests: false });
        let Some(module) = &plain.module else { continue };
        if hex(&emit(module)) == their_wasm {
            tally.same_wasm += 1;
        } else {
            tally.other_wasm += 1;
            let wat = encantis_core::wasm::wat::print(module);
            let their_wat = theirs.get("wat").and_then(Value::as_str).unwrap_or("");
            tally.lines.push(format!("{} wasm differs\n--- rust\n{wat}--- ts\n{their_wat}\n", case.id()));
        }
    }
    tally
}
