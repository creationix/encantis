//! The Rust compiler beside the TypeScript one, case by case: the oracle
//! (`oracle.ts`) says what the TypeScript compiler makes of each case, and
//! this says where the Rust compiler makes something else. The TypeScript
//! compiler is scaffolding, not truth: a difference is a bug here or a
//! change made on purpose, to be recorded.

use std::collections::HashMap;

use encantis_core::diag::Severity;
use encantis_core::syntax::Rule;
use encantis_core::wasm::emit::emit;
use encantis_core::{compile_sources, Compiled, Options};
use serde_json::Value;

use crate::lsp_diff::in_generic;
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
    /// Programs with no error whose warnings are the same, in the order of
    /// the source, and those whose are not
    pub same_warnings: usize,
    pub other_warnings: usize,
    /// Cases the oracle has no answer for: no row, or one that says the
    /// TypeScript compiler threw, where that is no known bug of it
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
/// why on each line. `differs-maps.txt` lists those whose source map is
/// another, in the same way.
pub fn read_listed(file: &str) -> HashMap<String, String> {
    let path = crate::spec::repo_root().join("crates/tools").join(file);
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| l.split_once('\t'))
        .map(|(key, why)| (key.to_string(), why.to_string()))
        .collect()
}

pub fn diff(cases: &[Case], oracle: &HashMap<String, Value>) -> Tally {
    let mut tally = Tally::default();
    let listed = read_listed("differs.txt");
    for case in cases {
        if Rule::named(case.rule()) != Some(Rule::Module) {
            continue;
        }
        // Every case has an answer: an oracle that lacks one is cut short,
        // or is of another tree than this one
        let answer = oracle.get(&case.id()).filter(|row| row.get("threw").is_none());
        let Some((theirs, parse)) = answer.and_then(|row| Some((row, row.get("parse")?))) else {
            let why = match oracle.get(&case.id()).and_then(|row| row.get("threw")) {
                // (a known bug of it may be that it throws: a signature
                // that needs itself overflows its stack)
                Some(_) if case.block.known_bug.is_some() => {
                    tally.known_bugs += 1;
                    continue;
                }
                Some(threw) => format!("the TypeScript compiler threw: {threw}"),
                None => "the oracle has no row for it".to_string(),
            };
            tally.unanswered += 1;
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
        let own = Options { check_host: case.block.check_host, ..Options::default() };
        // What is said, and where: in which file, by its whole path, since
        // two files may have one name
        type Said = (String, String, u32, u32);
        let (ours, mut warned, in_generics): (Vec<Said>, Vec<Said>, Vec<Said>) = match case.sources(&case.block.content, true) {
            Err(errors) => (errors.into_iter().map(|e| (e.message, e.path, 0, 0)).collect(), Vec::new(), Vec::new()),
            Ok(sources) => {
                let compiled = compile_sources(&sources, Options { tests: true, ..own });
                if compiled.unsupported().next().is_some() {
                    tally.unsupported += 1;
                    continue;
                }
                let said = |severity: Severity, generic: bool| -> Vec<Said> {
                    let of = compiled.diagnostics.iter().filter(|d| d.severity == severity);
                    let of = of.filter(|d| !generic || in_generic(&sources.ast, d.span.start));
                    let placed = of.map(|d| {
                        let (line, col) = sources.line_col(d.span.start);
                        (d.message.clone(), sources.files[sources.file_at(d.span.start)].path.clone(), line, col)
                    });
                    placed.collect()
                };
                (said(Severity::Error, false), said(Severity::Warning, false), said(Severity::Warning, true))
            }
        };
        let said_there = |list: &[Value]| -> Vec<Said> {
            let placed = list.iter().map(|e| {
                let n = |k: &str| e.get(k).and_then(Value::as_u64).unwrap_or(0) as u32;
                let text = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or("");
                // (of a program of one file it says no file)
                let file = if text("file").is_empty() { &case.path } else { text("file") };
                (text("message").to_string(), file.to_string(), n("line"), n("col"))
            });
            placed.collect()
        };
        let theirs_list = said_there(their_errors);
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
        let their_warnings = theirs.get("warnings").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        let mut warned_there = said_there(their_warnings);
        // (one in a generic is said once here, where it is declared, and there
        // it may not be said at all, #975 and #1079)
        warned.retain(|one| warned_there.contains(one) || !in_generics.contains(one));
        for all in [&mut warned, &mut warned_there] {
            all.sort_by(|(_, a, a_line, a_col), (_, b, b_line, b_col)| (a, a_line, a_col).cmp(&(b, b_line, b_col)));
        }
        if warned == warned_there {
            tally.same_warnings += 1;
        } else {
            tally.other_warnings += 1;
            tally.lines.push(format!("{} warnings differ\n    rust: {warned:?}\n    ts:   {warned_there:?}", case.id()));
        }
        let Some(module) = &built(case, own).and_then(|plain| plain.module) else { continue };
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
            let released = built(case, Options { as_released: true, ..own }).and_then(|released| released.module);
            let known = released.is_some_and(|module| hex(&emit(&module)) == their_wasm);
            let known = if known { ", and is the same as_released (#946, #952)" } else { "" };
            tally.lines.push(format!("{} wasm differs (key {}){known}\n--- rust\n{wat}--- ts\n{their_wat}\n", case.id(), case.key()));
        }
    }
    tally
}

/// The program of a case, where its files can all be read.
fn built(case: &Case, options: Options) -> Option<Compiled> {
    Some(compile_sources(&case.sources(&case.block.content, options.tests).ok()?, options))
}

/// How the optimized modules compare with the released command's.
#[derive(Default, Debug)]
pub struct ReleaseTally {
    /// Modules the released compiler builds, each optimized here from its
    /// bytes
    pub modules: usize,
    pub same: usize,
    pub other: usize,
    /// Of them, the modules this compiler builds to the same bytes, and
    /// those of them whose optimized bytes are the same
    pub built_alike: usize,
    pub built_alike_same: usize,
    /// Of them, the modules whose test build this compiler supports too:
    /// what `spec --diff` counts as the same wasm
    pub built_alike_tested: usize,
    /// Bytes of the modules as they came, and of the builds here
    pub before: usize,
    pub after: usize,
    /// Builds kept as the module came, since nothing made it smaller
    pub kept: usize,
    /// The sizes `--size` prints, gzip's and brotli's: how many are the
    /// released command's, how many were compared, and the bytes of all
    /// here and there
    pub gzip: Sizes,
    pub brotli: Sizes,
    pub lines: Vec<String>,
}

#[derive(Default, Debug)]
pub struct Sizes {
    pub compared: usize,
    pub same: usize,
    pub ours: usize,
    pub theirs: usize,
    /// The most one size is off by
    pub most: usize,
}

impl Sizes {
    fn add(&mut self, ours: usize, theirs: Option<u64>) {
        let Some(theirs) = theirs.map(|t| t as usize) else { return };
        self.compared += 1;
        self.same += usize::from(ours == theirs);
        self.ours += ours;
        self.theirs += theirs;
        self.most = self.most.max(ours.abs_diff(theirs));
    }
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

/// Every module of the oracle, optimized by this command's binaryen as
/// `mode` asks, beside what the released command's makes of the same bytes
/// (the oracle's `optimized` or `release`, written with
/// `oracle.ts --release`): the same bytes. A row is a case of the spec, or
/// a program of its own (`programs.ts`). The compressed sizes of each
/// module and of its build are compared with the released command's too.
pub fn diff_release(cases: &[Case], oracle: &HashMap<String, Value>, mode: encantis_cli::optimize::Mode) -> ReleaseTally {
    use encantis_cli::optimize::{optimize_by_plan, Mode};
    use encantis_cli::sizes::{brotli_size, gzip_size};
    let key = if mode == Mode::Release { "release" } else { "optimized" };
    let mut tally = ReleaseTally::default();
    let by_id: HashMap<String, &Case> = cases.iter().map(|c| (c.id(), c)).collect();
    let mut ids: Vec<&String> = oracle.keys().collect();
    ids.sort();
    for id in ids {
        let row = &oracle[id];
        let Some(wasm) = row.get("wasm").and_then(Value::as_str).and_then(unhex) else { continue };
        tally.modules += 1;
        // Whether this compiler builds the module to the same bytes
        let case = by_id.get(id).filter(|case| Rule::named(case.rule()) == Some(Rule::Module));
        let alike = case
            .is_some_and(|case| built(case, Options::default()).and_then(|plain| plain.module).is_some_and(|module| emit(&module) == wasm));
        tally.built_alike += usize::from(alike);
        tally.built_alike_tested += usize::from(
            alike
                && case.is_some_and(|case| {
                    built(case, Options { tests: true, ..Options::default() }).is_some_and(|with| with.module.is_some())
                }),
        );
        let size = |of: &str, i: usize| row.get("sizes").and_then(|s| s.get(of)).and_then(|s| s.get(i)).and_then(Value::as_u64);
        if mode == Mode::Release {
            tally.gzip.add(gzip_size(&wasm), size("wasm", 0));
            tally.brotli.add(brotli_size(&wasm), size("wasm", 1));
        }
        let theirs = row.get(key);
        match (optimize_by_plan(&wasm, mode), theirs.and_then(Value::as_str)) {
            (Ok((made, plan)), Some(their)) if hex(&made) == their => {
                tally.same += 1;
                tally.built_alike_same += usize::from(alike);
                tally.before += wasm.len();
                tally.after += made.len();
                tally.kept += usize::from(plan.is_none());
                tally.gzip.add(gzip_size(&made), size(key, 0));
                tally.brotli.add(brotli_size(&made), size(key, 1));
            }
            (ours, their) => {
                tally.other += 1;
                let ours = match ours {
                    Ok((made, plan)) => format!("{} bytes by {plan:?}: {}", made.len(), hex(&made)),
                    Err(why) => format!("refused: {why}"),
                };
                let theirs = match (their, theirs.and_then(|t| t.get("failed")).and_then(Value::as_str)) {
                    (Some(their), _) => format!("{} bytes: {their}", their.len() / 2),
                    (None, Some(failed)) => format!("refused: {failed}"),
                    (None, None) => format!("the oracle has no '{key}' for it: write it with oracle.ts --release"),
                };
                tally.lines.push(format!("{id} {key} differs (from {} bytes)\n    rust: {ours}\n    ts:   {theirs}", wasm.len()));
            }
        }
    }
    tally
}
