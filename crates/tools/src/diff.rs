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
    /// Other bytes that `differs.txt` lists, with why
    pub listed: usize,
    /// Cases the oracle has no answer for: no row, or one that says the
    /// TypeScript compiler threw
    pub unanswered: usize,
    /// Modules only this compiler builds: the TypeScript one has no errors
    /// for them and writes none
    pub only_built_here: usize,
    /// Cases that state what is right where the TypeScript compiler is
    /// known to be wrong (`known-bug=#N`): the spec holds this compiler to
    /// them, and the other is not asked
    pub known_bugs: usize,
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

/// The cases whose module is other bytes than the TypeScript compiler's and
/// is meant to be, or is until a milestone: `differs.txt`, a case's key and
/// why on each line.
pub fn read_listed() -> HashMap<String, String> {
    let path = crate::spec::repo_root().join("crates/tools/differs.txt");
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| l.split_once('\t'))
        .map(|(key, why)| (key.to_string(), why.to_string()))
        .collect()
}

pub fn diff(cases: &[Case], oracle: &HashMap<String, Value>) -> Tally {
    let mut tally = Tally::default();
    let listed = read_listed();
    for case in cases {
        if Rule::named(case.rule()) != Some(Rule::Module) {
            continue;
        }
        // Every case has an answer: an oracle that lacks one is cut short,
        // or is of another tree than this one
        let answer = oracle.get(&case.id()).filter(|row| row.get("threw").is_none());
        let Some((theirs, parse)) = answer.and_then(|row| Some((row, row.get("parse")?))) else {
            tally.unanswered += 1;
            let why = match oracle.get(&case.id()).and_then(|row| row.get("threw")) {
                Some(threw) => format!("the TypeScript compiler threw: {threw}"),
                None => "the oracle has no row for it".to_string(),
            };
            tally.lines.push(format!("{} is not answered: {why}", case.id()));
            continue;
        };
        // (a syntax error is compared by `spec --syntax`)
        if !parse.is_null() {
            continue;
        }
        let Some(their_errors) = theirs.get("errors").and_then(Value::as_array) else {
            tally.unanswered += 1;
            tally.lines.push(format!("{} is not answered: the oracle's row has no errors", case.id()));
            continue;
        };
        if case.block.known_bug.is_some() {
            tally.known_bugs += 1;
            continue;
        }
        tally.compared += 1;
        let source = &case.block.content;
        let compiled = compile(source, Options { tests: true, check_host: case.block.check_host, ..Options::default() });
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
        let plain = compile(source, Options { tests: false, check_host: case.block.check_host, ..Options::default() });
        let Some(module) = &plain.module else { continue };
        let Some(their_wasm) = theirs.get("wasm").and_then(Value::as_str) else {
            // (a difference as any other: listed with why, or a failure)
            if listed.contains_key(&case.key()) {
                tally.listed += 1;
            } else {
                tally.only_built_here += 1;
                let why = theirs.get("build").and_then(Value::as_str).unwrap_or("it gives no reason");
                tally.lines.push(format!("{} builds here alone (key {}): the TypeScript compiler says {why}", case.id(), case.key()));
            }
            continue;
        };
        let same = hex(&emit(module)) == their_wasm;
        if let Some(why) = listed.get(&case.key()) {
            if same {
                tally.lines.push(format!("{} is listed in differs.txt but its wasm is the same: take it out ({why})", case.id()));
            } else {
                tally.listed += 1;
            }
        } else if same {
            tally.same_wasm += 1;
        } else {
            tally.other_wasm += 1;
            let wat = encantis_core::wasm::wat::print(module);
            let their_wat = theirs.get("wat").and_then(Value::as_str).unwrap_or("");
            // (whether that is all there is to it, for who lists it)
            let options = Options { check_host: case.block.check_host, as_released: true, ..Options::default() };
            let known = compile(source, options).module.is_some_and(|module| hex(&emit(&module)) == their_wasm);
            let known = if known { ", and is the same as_released (#946, #952)" } else { "" };
            tally.lines.push(format!("{} wasm differs (key {}){known}\n--- rust\n{wat}--- ts\n{their_wat}\n", case.id(), case.key()));
        }
    }
    tally
}
