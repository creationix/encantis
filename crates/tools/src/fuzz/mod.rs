//! The differential fuzzer: programs inside what the Rust compiler does
//! today, written from a seed (`gen`) or made of the spec's cases
//! (`mutate`), are given to both compilers, and where they differ the
//! program is made small (`reduce`) and the difference listed once for each
//! pair of things said.
//!
//! Each compiler answers in a process of its own, a line in and a line out:
//! `fuzz --serve` for this one and `bun crates/tools/fuzz-oracle.ts` for the
//! TypeScript one. So no start is waited for, and a compiler that panics,
//! dies or does not end is a finding and not the end of the run.

pub mod cellgen;
pub mod edgegen;
pub mod gen;
pub mod genericgen;
pub mod hostgen;
pub mod memgen;
mod moved;
pub mod mutate;
pub mod numbergen;
pub mod oncegen;
pub mod pathgen;
pub mod proofgen;
pub mod reduce;
pub mod rng;
pub mod serve;
pub mod setgen;
pub mod widegen;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use encantis_core::wasm::emit::emit;
use encantis_core::{compile_sources, compile_testing, Options};
use serde_json::{json, Value};

use self::serve::hex;
use crate::spec::repo_root;
use crate::split::{sources_in, split};
use crate::syntax_diff::their_error;

/// One compiler, answering in its own process.
pub struct Server {
    command: Vec<String>,
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    wait: Duration,
}

impl Server {
    pub fn start(command: &[String], wait: Duration) -> Server {
        let mut child = Command::new(&command[0])
            .args(&command[1..])
            .current_dir(repo_root())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap_or_else(|e| panic!("cannot start {}: {e}", command.join(" ")));
        let stdin = child.stdin.take().expect("its standard input");
        let stdout = child.stdout.take().expect("its standard output");
        let (send, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        Server { command: command.to_vec(), child, stdin, lines, wait }
    }

    pub fn rust(wait: Duration) -> Server {
        // (the fuzzer beside this program, which may be it)
        let fuzz = format!("fuzz{}", std::env::consts::EXE_SUFFIX);
        let exe = std::env::current_exe().expect("this program's path").with_file_name(fuzz);
        Server::start(&[exe.to_string_lossy().to_string(), "--serve".into()], wait)
    }

    pub fn typescript(wait: Duration) -> Server {
        Server::start(&["bun".into(), "crates/tools/fuzz-oracle.ts".into()], wait)
    }

    fn restart(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        *self = Server::start(&self.command, self.wait);
    }

    /// The answer to a request, or why there is none: the process died, or
    /// took longer than it is given. It is started again then.
    pub fn ask(&mut self, request: &Value) -> Result<Value, String> {
        if writeln!(self.stdin, "{request}").and_then(|_| self.stdin.flush()).is_err() {
            self.restart();
            return Err("the process died".into());
        }
        match self.lines.recv_timeout(self.wait) {
            Ok(line) => serde_json::from_str(&line).map_err(|e| format!("an answer that is no JSON: {e}")),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                self.restart();
                Err(format!("no answer in {} seconds", self.wait.as_secs()))
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                self.restart();
                Err("the process died".into())
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What a compiler makes of a program.
#[derive(Clone, Debug, Default)]
pub struct Answer {
    /// It panicked, threw, died or did not end
    pub crash: Option<String>,
    /// A syntax error: its line, its column, its sentence
    pub parse: Option<(u32, u32, String)>,
    pub errors: Vec<(String, u32, u32)>,
    pub unsupported: Vec<String>,
    /// The module without its tests, in hex
    pub wasm: Option<String>,
    /// Why a program with no error has no module
    pub build: Option<String>,
    pub calls: Option<Vec<(String, String)>>,
    pub tests: Option<(Vec<String>, Vec<String>)>,
    pub test_build: Option<String>,
    pub endless: bool,
    pub wat: Option<String>,
    /// What a run with each proof tested found (`crate::proofs`), of the
    /// Rust compiler
    pub proofs: Option<Tested>,
}

/// A run of a program with each of its proofs tested.
#[derive(Clone, Debug, Default)]
pub struct Tested {
    /// Why there was none
    pub failed: Option<String>,
    pub calls: Vec<(String, String)>,
    /// The claims that are false
    pub wrong: Vec<String>,
    /// What the program promised that is not so
    pub broken: Vec<String>,
    /// A function that does something else than without
    pub changed: Option<String>,
    pub endless: bool,
}

fn calls(value: Option<&Value>) -> Option<Vec<(String, String)>> {
    let calls = value.and_then(Value::as_array)?;
    Some(calls.iter().filter_map(|c| Some((c.get(0)?.as_str()?.to_string(), c.get(1)?.as_str()?.to_string()))).collect())
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value.and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default()
}

impl Answer {
    fn read(answer: Result<Value, String>, typescript: bool) -> Answer {
        let value = match answer {
            Ok(value) => value,
            Err(why) => return Answer { crash: Some(why), ..Answer::default() },
        };
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_string);
        let mut out = Answer { crash: text("panic").or(text("threw")), ..Answer::default() };
        out.parse = match value.get("parse") {
            Some(Value::String(message)) if typescript => {
                let (line, col, sentence) = their_error(message);
                Some((line, col, sentence.to_string()))
            }
            Some(Value::Object(e)) => {
                let n = |k: &str| e.get(k).and_then(Value::as_u64).unwrap_or(0) as u32;
                Some((n("line"), n("col"), e.get("message").and_then(Value::as_str).unwrap_or("").to_string()))
            }
            _ => None,
        };
        if let Some(errors) = value.get("errors").and_then(Value::as_array) {
            out.errors = errors
                .iter()
                .map(|e| {
                    let n = |k: &str| e.get(k).and_then(Value::as_u64).unwrap_or(0) as u32;
                    (e.get("message").and_then(Value::as_str).unwrap_or("").to_string(), n("line"), n("col"))
                })
                .collect();
        }
        out.unsupported = strings(value.get("unsupported"));
        out.wasm = text("wasm");
        out.build = text("build");
        out.test_build = text("testBuild");
        out.wat = text("wat");
        out.endless = value.get("endless").and_then(Value::as_bool).unwrap_or(false);
        out.calls = calls(value.get("calls"));
        out.proofs = value.get("proofs").map(|tested| Tested {
            failed: tested.get("failed").and_then(Value::as_str).map(str::to_string),
            calls: calls(tested.get("calls")).unwrap_or_default(),
            wrong: strings(tested.get("wrong")),
            broken: strings(tested.get("broken")),
            changed: tested.get("changed").and_then(Value::as_str).map(str::to_string),
            endless: tested.get("endless").and_then(Value::as_bool).unwrap_or(false),
        });
        out.tests = value.get("tests").map(|t| (strings(t.get("ran")), strings(t.get("failed"))));
        out
    }
}

/// How a program came out.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// Both compilers say the same of it
    Same(&'static str),
    /// Not compared: outside what the Rust compiler does, or a difference on purpose
    Skip(&'static str),
    /// They differ: what kind of difference it is, in a line that is the
    /// same for every program that shows it, and what each said
    Differ(String, String),
    /// A program of proofs (`proofgen`) that one compiler accepts and the
    /// other refuses, and whose tests pass where it is accepted: one
    /// proves what the other does not. Its kind, and what was said
    Alone(String, String),
}

/// The test of a program of proofs that says where its data lies, as it
/// is exported.
const LAID_OUT: &str = "what_lies_around_buf";

/// Whether an error is of a proof that was not made: an index or a range
/// that is not known to fit, or an optional not known to be there.
fn of_a_proof(message: &str) -> bool {
    ["requires 'if let' or '??'", "may exceed", "u32#", "it may be none"].iter().any(|part| message.contains(part))
}

/// A line of a program without the numbers in its names.
fn line_shape(source: &str, line: u32) -> String {
    let text = source.lines().nth(line.saturating_sub(1) as usize).unwrap_or("").trim();
    let mut out = String::new();
    let mut named = false;
    for c in text.chars() {
        if c.is_ascii_digit() && named {
            continue;
        }
        named = c.is_ascii_alphabetic() || c == '_';
        out.push(c);
    }
    out
}

/// Whether the module of the TypeScript compiler, `wasm`, is the one that
/// is built here where some of the indexes and ranges that the program
/// tests, and that are proven here, are tested all the same. (So nothing
/// else differs: it is the same module, byte for byte, or the one with
/// more in it than is needed, `Options::as_released`.)
fn but_for_tests(source: &str, wasm: &str) -> bool {
    encantis_cli::with_stack(|| {
        let options = hostgen::options(source);
        let Ok(sources) = sources_in(source, false) else { return false };
        let proven = compile_sources(&sources, options).untested;
        // (all of them where there are too many to try each choice)
        let choices = if proven.len() > 7 { 1..2 } else { 1..1 << proven.len() };
        choices.into_iter().any(|choice: u32| {
            let all = proven.len() > 7;
            let tested: Vec<u32> = proven.iter().enumerate().filter(|(i, _)| all || choice >> i & 1 == 1).map(|(_, &at)| at).collect();
            [false, true].into_iter().any(|as_released| {
                let module = compile_testing(&sources, Options { as_released, ..options }, &tested).module;
                module.is_some_and(|module| hex(&emit(&module)) == wasm)
            })
        })
    })
}

const GLOBAL_UNFOUND: &str = "a bug of the TypeScript compiler: a global exported under another name is not found (#988)";
const OPERANDS_MIXED: &str = "a bug of the TypeScript compiler: the limbs of two operands of a wide integer are read in turn (#1059)";
const WIDENED_FORGETS: &str = "a bug of the TypeScript compiler: a wider variable forgets the range of what it is given (#964)";
const VARIANT_LEFT: &str = "a bug of the TypeScript compiler: an enum is left with its tag set where a field of the variant leaves (#925)";

/// Whether a field of a variant that is made leaves: a `return`, a `break`
/// or a `continue` in the parentheses after a capitalised name.
fn variant_left(source: &str) -> bool {
    source.match_indices('(').any(|(open, _)| {
        let name = source[..open].rsplit(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or_default();
        if !name.starts_with(|c: char| c.is_ascii_uppercase()) {
            return false;
        }
        let mut depth = 0;
        let close = source[open..].find(|c| {
            depth += i32::from(c == '(') - i32::from(c == ')');
            depth == 0
        });
        let inside = &source[open..close.map_or(source.len(), |close| open + close)];
        inside.split(|c: char| !c.is_ascii_alphanumeric()).any(|word| matches!(word, "return" | "break" | "continue"))
    })
}

/// What it says of a compiler where a test of a program fails that it
/// accepts, by who wrote the program.
fn failing(source: &str) -> Option<&'static str> {
    // (every index is into zeros that nothing writes, and a test fails
    // where a function read anything else: it was proven what is not so)
    if source.starts_with(proofgen::MARK) {
        return Some("UNSOUND, {who} accepts it and a read is past its array");
    }
    if source.starts_with(widegen::MARK) {
        return Some("{who} takes a part of a wide integer for another");
    }
    source.starts_with(oncegen::MARK).then_some("{who} reads an operand at another time")
}

/// Whether a program is one of those that a compiler may refuse alone, for
/// a proof that the other makes.
fn of_proofs(source: &str) -> bool {
    [proofgen::MARK, pathgen::MARK, oncegen::MARK, widegen::MARK].iter().any(|mark| source.starts_with(mark))
}

/// How a program of proofs comes out, where that is not as any program
/// does.
fn proven(source: &str, ours: &Answer, theirs: &Answer) -> Option<Verdict> {
    let others = |answer: &Answer| answer.errors.iter().filter(|(message, _, _)| !of_a_proof(message)).cloned().collect::<Vec<_>>();
    // (only what these programs are made of: a ranged wide number at a place
    // of another width. Its tests pass here, so it is the same number there)
    let forgets = |(message, _, _): &(String, u32, u32)| message.contains("cannot assign u");
    let passes = ours.tests.as_ref().is_some_and(|(ran, failed)| !ran.is_empty() && failed.is_empty());
    if source.starts_with(widegen::MARK)
        && ours.errors.is_empty()
        && passes
        && !theirs.errors.is_empty()
        && theirs.errors.iter().all(forgets)
    {
        return Some(Verdict::Skip(WIDENED_FORGETS));
    }
    if others(ours) != others(theirs) {
        return None;
    }
    if !others(ours).is_empty() {
        return Some(Verdict::Same("proofs: refused by both for another reason"));
    }
    // What the tests of a compiler that accepts it say
    let run = |answer: &Answer, who: &str| -> Option<Verdict> {
        let (ran, failed) = answer.tests.as_ref()?;
        let detail = format!("{who}: ran {} tests, failed {failed:?}\n", ran.len());
        if failed.iter().any(|name| name.contains(LAID_OUT)) {
            return Some(Verdict::Differ(format!("proofs: {who} does not lay buf out where the generator has it"), detail));
        }
        let said = failing(source).filter(|_| !failed.is_empty())?;
        Some(Verdict::Differ(format!("proofs: {}", said.replace("{who}", who)), detail))
    };
    let (here, there) = (ours.errors.is_empty(), theirs.errors.is_empty());
    if here {
        if ours.tests.is_none() && ours.build.is_none() && !ours.endless {
            let why = ours.test_build.clone().unwrap_or_else(|| "nothing said".into());
            return Some(Verdict::Differ("proofs: accepted here, and its tests did not run".into(), format!("rust: {why}\n")));
        }
        if let Some(verdict) = run(ours, "rust") {
            return Some(verdict);
        }
    }
    if there {
        if let Some(verdict) = run(theirs, "ts") {
            if variant_left(source) {
                return Some(Verdict::Skip(VARIANT_LEFT));
            }
            // (and every test passes here, which says what is right)
            if here && widegen::of_operands(source) {
                return Some(Verdict::Skip(OPERANDS_MIXED));
            }
            return Some(verdict);
        }
    }
    let shown = |(message, line, _): &(String, u32, u32)| format!("{} at `{}`", plain(message), line_shape(source, *line));
    let first = |answer: &Answer| answer.errors.first().map(shown);
    let detail = format!("rust:\n{}ts:\n{}", listed(&ours.errors), listed(&theirs.errors));
    match (here, there) {
        // (compared as any program is: the bytes, what the exports give)
        (true, true) => None,
        (true, false) => Some(Verdict::Alone(format!("accepted here alone: {}", first(theirs).unwrap_or_default()), detail)),
        (false, true) => Some(Verdict::Alone(format!("refused here alone: {}", first(ours).unwrap_or_default()), detail)),
        (false, false) => {
            // (an index that is refused here and not there is a fact that
            // was lost, also in a program that both refuse)
            let refuses = |answer: &Answer, at: (u32, u32)| answer.errors.iter().any(|(_, line, col)| (*line, *col) == at);
            let alone = |one: &Answer, other: &Answer| one.errors.iter().find(|(_, line, col)| !refuses(other, (*line, *col))).map(shown);
            Some(match (alone(ours, theirs), alone(theirs, ours)) {
                (Some(lost), _) => Verdict::Alone(format!("refused here alone, in a program that both refuse: {lost}"), detail),
                (None, Some(_)) => Verdict::Skip("proofs: refused by both, some indexes by the TypeScript compiler alone"),
                (None, None) => Verdict::Same("proofs: refused by both, at the same indexes"),
            })
        }
    }
}

/// Whether a program may write past what is laid out where it writes: it
/// casts something to an address, or has a many-pointer, which has no
/// length.
fn writes_anywhere(source: &str) -> bool {
    ["as *", "as [", "to *", "to [", ".ptr"].iter().any(|how| source.contains(how))
}

/// What a run with each proof tested found (`crate::proofs`): a claim that
/// is false where the program runs is a wrong proof, whether or not a
/// result shows it. And a program does the same with its proofs tested as
/// without, or the test of them is wrong.
fn claimed(source: &str, ours: &Answer) -> Option<Verdict> {
    let tested = ours.proofs.as_ref()?;
    if let Some(why) = &tested.failed {
        return Some(Verdict::Differ(format!("proofs tested: the program does not run: {}", plain(why)), format!("rust: {why}\n")));
    }
    // (memory holds what its type does not where a cast of an address said
    // so, or a write went past the end of something. Any other program has
    // only what was stored there.)
    let stored = tested.broken.iter().find(|said| said.starts_with("memory holds") && !writes_anywhere(source));
    if let Some(claim) = tested.wrong.first().or(stored) {
        let (what, line) = claim.split_once(" in ").unwrap_or((claim, ""));
        let line = line.split_once(": ").map_or("", |(_, line)| line);
        let kind = format!("UNSOUND, a claim is false where the program runs: {} at `{}`", plain(what), line_shape(line, 1));
        return Some(Verdict::Differ(kind, tested.wrong.iter().chain(&tested.broken).map(|claim| format!("rust: {claim}\n")).collect()));
    }
    if let Some(changed) = &tested.changed {
        let kind = "proofs tested: a function does something else".to_string();
        return Some(Verdict::Differ(kind, format!("rust: {changed}\n")));
    }
    // (what the program breaks itself it does no more after)
    if ours.endless || tested.endless || !tested.broken.is_empty() {
        return None;
    }
    let failed = ours.tests.iter().flat_map(|(_, failed)| failed);
    let traps = |name: &String| failed.clone().any(|test| test == name);
    // (after a trap, which may leave an assignment half made, the next has
    // other things in memory)
    let last = tested.calls.iter().position(|(_, gave)| gave == "trap").map_or(tested.calls.len(), |at| at + 1);
    let other = tested.calls[..last].iter().find(|(name, gave)| {
        match ours.calls.as_ref().and_then(|calls| calls.iter().find(|(of, _)| of == name)) {
            Some((_, plain)) => gave != plain,
            None => (gave == "trap") != traps(name),
        }
    });
    other.map(|(name, gave)| {
        let kind = "proofs tested: the program does something else".to_string();
        Verdict::Differ(kind, format!("rust: {name} gives {gave} where its proofs are tested\nplain: {:?} {:?}\n", ours.calls, ours.tests))
    })
}

/// A message without what is the program's own: its names and its numbers.
pub fn plain(message: &str) -> String {
    let mut out = String::new();
    let mut chars = message.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            // ('name', and not the apostrophe of "doesn't")
            let rest: String = chars.clone().take_while(|&c| c != '\'').collect();
            let closed = chars.clone().nth(rest.chars().count()) == Some('\'');
            if closed && !rest.is_empty() && !rest.contains(' ') {
                out.push_str("'_'");
                for _ in 0..rest.chars().count() + 1 {
                    chars.next();
                }
                continue;
            }
            out.push(c);
        } else if c.is_ascii_digit() {
            let glued = out.chars().last().is_some_and(|p| (p.is_ascii_alphanumeric() && p != 'N') || p == '_');
            if glued {
                // (the 32 of u32 is the type's)
                out.push(c);
                continue;
            }
            while chars.peek().is_some_and(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '+') {
                chars.next();
            }
            out.push('N');
        } else {
            out.push(c);
        }
    }
    out.chars().take(160).collect()
}

fn listed(errors: &[(String, u32, u32)]) -> String {
    if errors.is_empty() {
        return "    (none)\n".into();
    }
    errors.iter().map(|(m, l, c)| format!("    {l}:{c} {m}\n")).collect()
}

/// An error in a def's value is said once by this compiler, where the def
/// is, and by the TypeScript one again at each use (a decision,
/// docs/design/rust-compiler.md): the errors are the same but for errors of
/// the TypeScript compiler that it has said before.
fn said_again(ours: &[(String, u32, u32)], theirs: &[(String, u32, u32)], source: &str) -> bool {
    if !source.contains("def ") || ours.is_empty() || theirs.len() <= ours.len() {
        return false;
    }
    let mut seen: Vec<&str> = Vec::new();
    let mut once: Vec<&(String, u32, u32)> = Vec::new();
    for e in theirs {
        if !seen.contains(&e.0.as_str()) {
            seen.push(&e.0);
            once.push(e);
        }
    }
    once.len() == ours.len() && once.iter().zip(ours).all(|(a, b)| *a == b)
}

/// A module in hex as text, both compilers' by one printer.
fn printed(hex: Option<&str>) -> String {
    let Some(hex) = hex else { return String::new() };
    let bytes: Vec<u8> = (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()).collect();
    wasmprinter::print_bytes(&bytes).unwrap_or_else(|e| format!("(no module: {e})"))
}

/// Whether a program writes a bool as a number, `true to i32`: the
/// TypeScript compiler computes nothing with it, as with a constant it converts.
fn counts_bool(source: &str) -> bool {
    // (and a def that is one of the two, by its name)
    let mut words: Vec<&str> = vec!["true", "false"];
    for line in source.lines() {
        if let Some((name, value)) = line.trim().strip_prefix("def ").and_then(|rest| rest.split_once(" = ")) {
            if matches!(value.trim(), "true" | "false") {
                words.push(name.trim());
            }
        }
    }
    words.iter().any(|word| {
        source.match_indices(word).any(|(at, _)| {
            let rest = source[at + word.len()..].trim_start_matches([')', ' ']);
            rest.starts_with("as ") || rest.starts_with("to ")
        })
    })
}

/// A module's text without the sign extensions of 8 bits, and how many it has.
fn without_extensions(text: &str) -> (String, usize) {
    let lines = text.lines().map(str::trim);
    let kept: Vec<&str> = lines.clone().filter(|line| *line != "i32.extend8_s").collect();
    (kept.join("\n"), lines.count() - kept.len())
}

/// A module as text without the blocks in it, and how many those are. What
/// a branch to one names is left as it is: with one, the texts differ.
fn without_blocks(text: &str) -> (String, usize) {
    let mut left = String::new();
    let (mut inside, mut blocks) = (Vec::new(), 0);
    for line in text.lines().map(|line| line.split(";;").next().unwrap_or(line).trim()) {
        let first = line.split_whitespace().next().unwrap_or("");
        let block = first == "block";
        blocks += block as usize;
        if matches!(first, "block" | "loop" | "if") {
            inside.push(block);
        }
        if !(block || (first.starts_with("end") && inside.pop() == Some(true))) {
            left.push_str(line);
            left.push('\n');
        }
    }
    (left, blocks)
}

/// A module without the instructions that cut a value to 8 or 16 bits, and
/// how many it has.
fn without_cuts(text: &str) -> (String, usize) {
    let (mut kept, mut cuts): (Vec<&str>, usize) = (Vec::new(), 0);
    for line in text.lines().map(str::trim) {
        let masked = line == "i32.and" && matches!(kept.last(), Some(&("i32.const 255" | "i32.const 65535")));
        if masked {
            kept.pop();
        }
        if masked || matches!(line, "i32.extend8_s" | "i32.extend16_s") {
            cuts += 1;
        } else {
            kept.push(line);
        }
    }
    (kept.join("\n"), cuts)
}

/// Whether the errors differ only by a def that a constant's value names
/// above the def's declaration: the TypeScript compiler takes it where a
/// type has named the def before, and refuses it otherwise.
fn def_named_above(ours: &[(String, u32, u32)], theirs: &[(String, u32, u32)], source: &str) -> bool {
    let lines: Vec<&str> = source.lines().collect();
    let below = |e: &&(String, u32, u32)| {
        let name = e.0.strip_prefix("unknown identifier '").and_then(|rest| rest.split('\'').next());
        let declares = |line: &&str, name: &str| {
            let line = line.trim_start();
            line.strip_prefix("export ").unwrap_or(line).strip_prefix("def ").is_some_and(|rest| rest.starts_with(&format!("{name} =")))
        };
        name.is_some_and(|name| lines.iter().skip(e.1 as usize).any(|line| declares(line, name)))
    };
    let mut only_ours = ours.iter().filter(|e| !theirs.contains(e)).peekable();
    theirs.iter().all(|e| ours.contains(e)) && only_ours.peek().is_some() && only_ours.all(|e| below(&e))
}

/// Whether a def's value calls something as a method: `(1.0:f32).abs()`.
fn def_calls_method(source: &str) -> bool {
    source.lines().filter(|line| line.trim_start().starts_with("def ")).any(|line| {
        let bytes = line.as_bytes();
        (1..bytes.len()).any(|i| {
            bytes[i] == b'.'
                && bytes.get(i + 1).is_some_and(|c| c.is_ascii_lowercase())
                && line[i + 1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').count()
                    == line[i + 1..].find('(').unwrap_or(usize::MAX)
        })
    })
}

/// How many operations on floats a module has, constants aside.
fn float_operations(text: &str) -> usize {
    text.lines().map(str::trim).filter(|line| (line.starts_with("f32.") || line.starts_with("f64.")) && !line.contains(".const ")).count()
}

/// How many 64-bit constants a module cuts to 32 bits where it runs: a
/// literal that took its type from a value of 64 bits.
fn narrowed(text: &str) -> usize {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    lines.windows(2).filter(|w| w[0].starts_with("i64.const ") && w[1].starts_with("i32.wrap_i64")).count()
}

/// How many `f32` constants a module widens to an `f64` where it runs: a
/// literal that a set gave its type, met by a wider float.
fn promoted(text: &str) -> usize {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    lines.windows(2).filter(|w| w[0].starts_with("f32.const ") && w[1].starts_with("f64.promote_f32")).count()
}

/// The first lines two texts differ at, without their numbers, and the
/// lines around them in both.
fn first_difference(ours: &str, theirs: &str) -> (String, String) {
    let (a, b): (Vec<&str>, Vec<&str>) = (ours.lines().collect(), theirs.lines().collect());
    let at = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
    let line = |lines: &[&str], i: usize| lines.get(i).map_or("(end)".to_string(), |l| plain(l.trim()));
    let around = |lines: &[&str]| {
        let from = at.saturating_sub(6);
        lines.iter().enumerate().skip(from).take(16).map(|(i, l)| format!("{} {l}\n", if i == at { ">" } else { " " })).collect::<String>()
    };
    (format!("{} / {}", line(&a, at), line(&b, at)), format!("--- rust\n{}--- ts\n{}", around(&a), around(&b)))
}

/// Whether two modules, as printed, are the same but for the numbers their
/// functions give their locals: each local of one is one local of the other.
fn renumbered(a: &str, b: &str) -> bool {
    use std::collections::HashMap;
    let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().map(str::trim).collect(), b.lines().map(str::trim).collect());
    if a.len() != b.len() {
        return false;
    }
    let local = |line: &str| -> Option<(String, String)> {
        let (op, number) = line.split_once(' ')?;
        (matches!(op, "local.get" | "local.set" | "local.tee") && number.bytes().all(|b| b.is_ascii_digit()))
            .then(|| (op.to_string(), number.to_string()))
    };
    let (mut to, mut back): (HashMap<String, String>, HashMap<String, String>) = (HashMap::new(), HashMap::new());
    for (x, y) in a.iter().zip(&b) {
        if x.starts_with("(func") {
            to.clear();
            back.clear();
        }
        match (local(x), local(y)) {
            (Some((op, n)), Some((their_op, m))) => {
                if op != their_op || *to.entry(n.clone()).or_insert_with(|| m.clone()) != m || *back.entry(m).or_insert(n.clone()) != n {
                    return false;
                }
            }
            (None, None) if x.starts_with("(local ") && y.starts_with("(local ") => {
                let sorted = |line: &str| {
                    let mut types: Vec<&str> = line.trim_end_matches(')').split(' ').skip(1).collect();
                    types.sort_unstable();
                    types.join(" ")
                };
                if sorted(x) != sorted(y) {
                    return false;
                }
            }
            (None, None) if x == y => {}
            _ => return false,
        }
    }
    true
}

/// Whether a program has a brand and a `min` or a `max`: of constants of a
/// brand the two are a constant, which the TypeScript compiler computes
/// where the program runs (issue 904).
fn least_of_a_brand(source: &str) -> bool {
    source.contains("brand ") && (source.contains("min(") || source.contains("max("))
}

/// Whether the errors differ only by what follows from a `min` or a `max`
/// that is a constant here and none in the TypeScript compiler: here a
/// constant that does not fit, there a place that wants a constant.
fn least_is_a_constant(ours: &[(String, u32, u32)], theirs: &[(String, u32, u32)]) -> bool {
    const NO_CONSTANT: [&str; 4] = [
        "repeat count must be a compile-time integer",
        "global initializer must be a compile-time constant",
        "def value must be a compile-time constant",
        "array length must be a compile-time constant",
    ];
    let mut only_theirs = theirs.iter().filter(|e| !ours.contains(e));
    let mut only_ours = ours.iter().filter(|e| !theirs.contains(e));
    only_theirs.all(|(message, _, _)| NO_CONSTANT.iter().any(|sentence| message.starts_with(sentence)))
        && only_ours.all(|(message, _, _)| message.contains(" does not fit ") && message.contains(": a constant does not wrap"))
}

/// Whether the TypeScript compiler refuses a value of a brand of a struct
/// or of an array beside a literal of untyped constants (issue 906): it has
/// the two agree on the type the brand is of, which the brand is no value
/// of, and here they agree on the brand. Each error that it alone says is
/// that one, of a brand the program declares. What uses the set is checked
/// here alone, so this compiler may say more.
fn brand_beside_a_literal(ours: &[(String, u32, u32)], theirs: &[(String, u32, u32)], source: &str) -> bool {
    let brands: Vec<&str> = source
        .lines()
        .filter_map(|line| line.trim_start().trim_start_matches("export ").strip_prefix("type "))
        .filter_map(|rest| rest.split_once(" = brand "))
        .filter(|(_, of)| of.starts_with('(') || of.starts_with('['))
        .map(|(name, _)| name.trim())
        .collect();
    let refused = |message: &str| {
        brands.iter().any(|brand| {
            message
                .strip_prefix("cannot assign ")
                .and_then(|rest| rest.strip_prefix(brand))
                .and_then(|rest| rest.strip_prefix(" to "))
                .is_some_and(|to| to.starts_with('(') || to.starts_with('['))
        })
    };
    let mut only_theirs = theirs.iter().filter(|e| !ours.contains(e)).peekable();
    only_theirs.peek().is_some() && only_theirs.all(|(message, _, _)| refused(message))
}

/// Whether a program has an integer wider than 64 bits.
fn has_wide(source: &str) -> bool {
    ["u128", "u256", "u512"].iter().any(|ty| source.contains(ty))
}

/// How many operations on limbs a module has: those of an `i64`, and calls,
/// of which some are of the functions that the compiler adds for a wide
/// integer.
fn on_limbs(text: &str) -> usize {
    let one = |line: &&str| line.starts_with("i64.") && !line.starts_with("i64.const ") || line.starts_with("call ") || *line == "drop";
    text.lines().map(str::trim).filter(one).count()
}

/// How many `select`s a module has: a `min` or a `max` of integers that runs.
fn selects(text: &str) -> usize {
    text.lines().filter(|line| line.trim() == "select").count()
}

/// Whether a program takes the address of an element of a view of numbers,
/// `&s.u32[i]`.
fn addresses_view(source: &str) -> bool {
    source.split('&').skip(1).any(|rest| {
        // (the path after the `&`, with what its brackets hold left out)
        let (mut path, mut depth) = (String::new(), 0);
        for c in rest.chars() {
            match c {
                '[' => depth += 1,
                ']' if depth > 0 => depth -= 1,
                _ if depth > 0 => continue,
                _ if c.is_ascii_alphanumeric() || c == '_' || c == '.' => {}
                _ => break,
            }
            path.push(c);
        }
        ["8", "16", "32", "64"].iter().any(|bits| ["u", "i", "f"].iter().any(|kind| path.contains(&format!(".{kind}{bits}["))))
    })
}

/// Whether the errors differ only by what the TypeScript compiler says of
/// a length it takes for no constant: each error of its own is one of
/// those, and each of ours is that an index is out of bounds.
fn length_of_a_place(ours: &[(String, u32, u32)], theirs: &[(String, u32, u32)]) -> bool {
    const NO_CONSTANT: [&str; 5] = [
        "dynamic index on value type",
        "repeat count must be a compile-time integer",
        "global initializer must be a compile-time constant",
        "def value must be a compile-time constant",
        "array length must be a compile-time constant",
    ];
    let only_theirs = theirs.iter().filter(|e| !ours.contains(e));
    let only_ours = ours.iter().filter(|e| !theirs.contains(e));
    only_theirs.clone().count() > 0
        && only_theirs.clone().all(|(message, _, _)| NO_CONSTANT.iter().any(|sentence| message.starts_with(sentence)))
        && only_ours.clone().all(|(message, _, _)| message.contains("out of bounds for"))
}

/// Whether a function of the program has a capitalised name, which is a
/// type's: this compiler says so and leaves every type its name.
fn function_named_as_a_type(ours: &[(String, u32, u32)]) -> bool {
    ours.iter().any(|(message, _, _)| message.starts_with("a function's name starts with a lower-case letter"))
}

/// A message without the name an unknown type is proposed.
fn without_proposal(message: &str) -> &str {
    match message.split_once(" — did you mean ") {
        Some((said, _)) if said.starts_with("unknown type ") => said,
        _ => message,
    }
}

/// Whether the errors are the same but for the name this compiler
/// proposes for an unknown type in the declaration of a type.
fn proposed_in_a_type(ours: &[(String, u32, u32)], theirs: &[(String, u32, u32)]) -> bool {
    ours.len() == theirs.len()
        && ours.iter().zip(theirs).all(|(a, b)| (a.1, a.2) == (b.1, b.2) && (a.0 == b.0 || (without_proposal(&a.0) == b.0)))
}

/// Whether the first error of two programs that are refused is the same,
/// but for two texts: a type parameter where a length is asked is named as
/// it is written here (a decision), and the TypeScript compiler leaves out
/// the number of `an address needs an explicit cast (1 as *T)`.
fn first_as_there(ours: &[(String, u32, u32)], theirs: &[(String, u32, u32)]) -> bool {
    let (Some(ours), Some(theirs)) = (ours.first(), theirs.first()) else { return false };
    let named = |message: &str| message.split_once("' is a type; ").map(|(_, rest)| rest.to_string());
    let cast = |message: &str| message.split_once("an address needs an explicit cast (").map(|(said, _)| said.to_string());
    let alike = |of: &dyn Fn(&str) -> Option<String>| of(&ours.0).is_some() && of(&ours.0) == of(&theirs.0);
    (ours.1, ours.2) == (theirs.1, theirs.2) && (ours.0 == theirs.0 || alike(&named) || alike(&cast))
}

const CAST_NO_CONSTANT: &str = "a bug of the TypeScript compiler: a constant cast to a type parameter is no constant in a type (#973)";

/// Whether the TypeScript compiler alone says that a number of a type is no
/// constant, on a line that casts to a type parameter (`[300 as T]u8`), and
/// all else is the same. A type parameter is a name that the program
/// declares as one, `comptime T:`, and as nothing else: a cast to a type
/// that is declared, `x as Word`, is not this bug.
fn cast_to_a_parameter(ours: &[(String, u32, u32)], theirs: &[(String, u32, u32)], source: &str) -> bool {
    let lines: Vec<&str> = source.lines().collect();
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let declared = |name: &str| {
        let as_type = |kind: &str| source.split(&format!("{kind} {name}")).skip(1).any(|after| !after.starts_with(word));
        source.contains(&format!("comptime {name}:")) && !as_type("type") && !as_type("enum")
    };
    let to_parameter = |text: &str, cast: &str| {
        let mut names = text.split(cast).skip(1).map(|after| after.split(|c| !word(c)).next().unwrap_or(""));
        names.any(|name| name.starts_with(|c: char| c.is_ascii_uppercase()) && declared(name))
    };
    let cast = |(message, line, _): &(String, u32, u32)| {
        let text = line.checked_sub(1).and_then(|line| lines.get(line as usize)).copied().unwrap_or("");
        message.contains("must be a compile-time constant") && (to_parameter(text, " as ") || to_parameter(text, " to "))
    };
    let mut rest = theirs.iter();
    let alone: Vec<&(String, u32, u32)> = theirs.iter().filter(|said| !ours.contains(said)).collect();
    !alone.is_empty() && ours.iter().all(|said| rest.any(|theirs| theirs == said)) && alone.into_iter().all(cast)
}

/// Whether two programs of numbers are refused at the same places: which of
/// the errors is the declaration's, and which each call's own, is a
/// compiler's own (reference 8.7), and the numbers in one are shown so.
fn said_elsewhere(ours: &[(String, u32, u32)], theirs: &[(String, u32, u32)]) -> bool {
    let places = |errors: &[(String, u32, u32)]| errors.iter().map(|(_, line, col)| (*line, *col)).collect::<BTreeSet<_>>();
    !ours.is_empty() && places(ours) == places(theirs)
}

/// Whether the errors differ only by what the TypeScript compiler goes on
/// to say of a type that this compiler refused whole: a `type` or an
/// `enum` whose declaration has an error here, of which the TypeScript
/// compiler says all this compiler says, and more.
fn type_refused_whole(ours: &[(String, u32, u32)], theirs: &[(String, u32, u32)], source: &str) -> bool {
    let lines: Vec<&str> = source.lines().collect();
    let declares = |line: u32| {
        let text = lines.get(line as usize - 1).map_or("", |l| l.trim_start().trim_start_matches("export "));
        text.starts_with("type ") || text.starts_with("enum ")
    };
    let in_a_type = ours.iter().any(|(_, line, _)| *line > 0 && declares(*line));
    let mut rest = theirs.iter();
    in_a_type && theirs.len() > ours.len() && ours.iter().all(|e| rest.any(|t| t == e))
}

/// A message with the ranges of its types left out: `u32#256` is `u32`.
fn without_ranges(message: &str) -> String {
    let mut parts = message.split('#');
    let mut out = parts.next().unwrap_or("").to_string();
    for part in parts {
        out.push_str(part.trim_start_matches(|c: char| c.is_ascii_digit()));
    }
    out
}

/// Whether the errors differ only by a few that are settled each, and
/// which: what the TypeScript compiler alone refuses, and what the two say
/// in other words at one place.
fn settled(ours: &[(String, u32, u32)], theirs: &[(String, u32, u32)], source: &str) -> Option<&'static str> {
    let mut why = None;
    let alone = |message: &str| {
        let brand = |name: &str| source.contains(&format!("type {name} = brand "));
        let to = message.strip_prefix("cannot assign ").and_then(|rest| rest.split_once(" to "));
        if to.is_some_and(|(from, to)| brand(from) && to.contains('#') && !to.contains(' ')) {
            return Some("a bug of the TypeScript compiler: a constant beside a constant of a brand is refused (#929)");
        }
        // (literals alone are divided where the program is compiled)
        if ["operator '/' on u", "operator '%' on u"].iter().any(|said| message.starts_with(said)) {
            return Some("a bug of the TypeScript compiler: a division of literals given to a wide integer is refused (#1037)");
        }
        let later = message.starts_with("cannot make ") && message.ends_with(" optional: only a pointer or a slice has a none");
        later.then_some("a bug of the TypeScript compiler: a type does not see what one declared after it is (#921)")
    };
    let mut rest = Vec::new();
    for error in theirs {
        match alone(&error.0).filter(|_| !ours.contains(error)) {
            Some(bug) => why = Some(bug),
            None => rest.push(error),
        }
    }
    // (of such a division it is a literal that does not fit that is refused)
    let step = |message: &str| message.starts_with("cannot assign int(") && ["u128", "u256", "u512"].iter().any(|ty| message.ends_with(ty));
    if rest.is_empty() && why.is_some_and(|why| why.contains("#1037")) && ours.iter().all(|(message, _, _)| step(message)) {
        return why;
    }
    if rest.len() != ours.len() {
        return None;
    }
    for (own, their) in ours.iter().zip(rest) {
        if own == their {
            continue;
        }
        why = Some(if (own.1, own.2) != (their.1, their.2) {
            return None;
        } else if without_ranges(&own.0) == their.0 {
            "on purpose: a message shows the range that is known here alone"
        } else if own.0.starts_with("tuple has 0 fields, ") && their.0 == "cannot destructure non-tuple type: ()" {
            "on purpose: () is the empty tuple, whatever gives it"
        } else {
            return None;
        });
    }
    why
}

pub fn compare(source: &str, ours: &Answer, theirs: &Answer) -> Verdict {
    if let Some(crash) = &ours.crash {
        return Verdict::Differ(format!("rust crash: {}", plain(crash)), format!("rust: {crash}\n"));
    }
    // What is put in has limits in this compiler (a decision,
    // docs/design/rust-compiler.md): the TypeScript one writes a program
    // over them out, or gives up on it
    if ours.errors.iter().any(|(message, _, _)| message.contains(encantis_core::sema::PUT_IN)) {
        return Verdict::Skip("on purpose: what is put in has limits");
    }
    if let Some(crash) = &theirs.crash {
        return Verdict::Differ(format!("ts crash: {}", plain(crash)), format!("ts: {crash}\n"));
    }
    match (&ours.parse, &theirs.parse) {
        (None, None) => {}
        (Some((line, col, sentence)), Some((their_line, their_col, their_sentence))) => {
            let generated = their_sentence.starts_with("Expected") && !their_sentence.contains("does not end before this declaration");
            let same_place = (line, col) == (their_line, their_col);
            if same_place && (generated || sentence == their_sentence) {
                return Verdict::Same("a syntax error in both");
            }
            let kind = if generated { "another place".to_string() } else { format!("{} / {}", plain(sentence), plain(their_sentence)) };
            return Verdict::Differ(
                format!("syntax: {kind}"),
                format!("rust: {line}:{col} {sentence}\nts:   {their_line}:{their_col} {their_sentence}\n"),
            );
        }
        (Some((line, col, sentence)), None) => {
            return Verdict::Differ(
                format!("syntax: only rust refuses: {}", plain(sentence)),
                format!("rust: {line}:{col} {sentence}\nts:   reads it\n"),
            );
        }
        (None, Some((line, col, sentence))) => {
            return Verdict::Differ(
                format!("syntax: only ts refuses: {}", plain(sentence)),
                format!("rust: reads it\nts:   {line}:{col} {sentence}\n"),
            );
        }
    }
    if !ours.unsupported.is_empty() {
        return Verdict::Skip("not supported yet");
    }
    if let Some(verdict) = claimed(source, ours) {
        return verdict;
    }
    if of_proofs(source) {
        if let Some(verdict) = proven(source, ours, theirs) {
            return verdict;
        }
    }
    if ours.errors != theirs.errors {
        // The length of a place is a constant (a decision): the TypeScript
        // compiler takes it for none of a global (issue 884)
        if source.contains(".len") && length_of_a_place(&ours.errors, &theirs.errors) {
            return Verdict::Skip("on purpose: the length of a global is a constant (#884)");
        }
        if least_of_a_brand(source) && least_is_a_constant(&ours.errors, &theirs.errors) {
            return Verdict::Skip("on purpose: min and max of constants of a brand are a constant (#904)");
        }
        if brand_beside_a_literal(&ours.errors, &theirs.errors, source) {
            return Verdict::Skip(
                "on purpose: a literal of constants beside a brand of a struct or an array is a value of the brand (#906)",
            );
        }
        if def_named_above(&ours.errors, &theirs.errors, source) {
            return Verdict::Skip("a bug of the TypeScript compiler: a constant sees a def below it once a type has named the def");
        }
        if said_again(&ours.errors, &theirs.errors, source) {
            return Verdict::Skip("on purpose: an error in a def's value is said once");
        }
        if function_named_as_a_type(&ours.errors) {
            return Verdict::Skip("on purpose: a function named as a type takes no name from one");
        }
        if proposed_in_a_type(&ours.errors, &theirs.errors) {
            return Verdict::Skip("on purpose: a type's declaration is proposed a type declared anywhere");
        }
        if type_refused_whole(&ours.errors, &theirs.errors, source) {
            return Verdict::Skip("on purpose: a type with a part that is refused is refused whole");
        }
        if let Some(why) = settled(&ours.errors, &theirs.errors, source) {
            return Verdict::Skip(why);
        }
        if cast_to_a_parameter(&ours.errors, &theirs.errors, source) {
            return Verdict::Skip(CAST_NO_CONSTANT);
        }
        if source.starts_with(genericgen::MARK) && first_as_there(&ours.errors, &theirs.errors) {
            return Verdict::Skip("generics: refused by both, with the same first error");
        }
        if source.starts_with(numbergen::MARK) && said_elsewhere(&ours.errors, &theirs.errors) {
            return Verdict::Skip("on purpose: what no number makes right is said at the declaration, and what one may at the call");
        }
        let detail = format!("rust:\n{}ts:\n{}", listed(&ours.errors), listed(&theirs.errors));
        // The first error that is another one, or at another place
        let at = ours.errors.iter().zip(&theirs.errors).position(|(a, b)| a != b).unwrap_or(ours.errors.len().min(theirs.errors.len()));
        let (a, b) = (ours.errors.get(at), theirs.errors.get(at));
        let kind = match (a, b) {
            (Some(a), Some(b)) if a.0 == b.0 => format!("errors: another place: {}", plain(&a.0)),
            (Some(a), Some(b)) => format!("errors: {} / {}", plain(&a.0), plain(&b.0)),
            (Some(a), None) => format!("errors: only rust: {}", plain(&a.0)),
            (None, Some(b)) => format!("errors: only ts: {}", plain(&b.0)),
            (None, None) => "errors".to_string(),
        };
        return Verdict::Differ(kind, detail);
    }
    if !ours.errors.is_empty() {
        return Verdict::Same("refused by both, with the same errors");
    }
    if let Some(why) = &ours.build {
        return Verdict::Differ(format!("rust builds no module: {}", plain(why)), format!("rust: {why}\n"));
    }
    if let Some(why) = &theirs.build {
        if unfound(source, why) {
            return Verdict::Skip(GLOBAL_UNFOUND);
        }
        return Verdict::Differ(format!("ts builds no module: {}", plain(why)), format!("ts: {why}\n"));
    }
    if ours.wasm != theirs.wasm {
        // An index that a program tests and that is known to be in range
        // is not tested (reference 4.7): which are known is a compiler's
        // own, and more are here
        let same_runs = ours.calls == theirs.calls && ours.tests == theirs.tests;
        if same_runs && theirs.wasm.as_deref().is_some_and(|wasm| but_for_tests(source, wasm)) {
            return Verdict::Skip("on purpose: an index that is tested is proven here alone, and the module is the same but for the test");
        }
        let other_results = other_outcome(source, ours, theirs);
        let ran = match (&ours.calls, &theirs.calls) {
            (Some(a), Some(b)) if a != b => format!("the exports give other results:\n  rust: {a:?}\n  ts:   {b:?}\n"),
            _ if other_results => format!(
                "the tests come out otherwise:\n  rust: {:?} {:?}\n  ts:   {:?} {:?}\n",
                ours.tests, ours.test_build, theirs.tests, theirs.test_build
            ),
            (Some(a), Some(_)) if !a.is_empty() => "the exports give the same results\n".to_string(),
            _ => String::new(),
        };
        // A part of a slice that nothing takes is not loaded, and none of a
        // view is computed (a decision): the other compiler loads the
        // length and drops it (issue 952), and the limbs that a cast leaves
        // out (issue 1040). And a slice from the host has one
        // check (issue 946). The rest of the module is compared with it as
        // it writes them
        let released = |sources| compile_sources(&sources, Options { as_released: true, ..hostgen::options(source) }).module;
        let more = sources_in(source, false).ok().and_then(released).map(|module| hex(&emit(&module)));
        if more.is_some() && more != ours.wasm && !other_results {
            if more == theirs.wasm {
                return Verdict::Skip("on purpose: less is loaded of a slice (#952) or a wide integer (#1040), or a slice has one check where it comes in (#946)");
            }
            return compare(source, &Answer { wasm: more, ..ours.clone() }, theirs);
        }
        let (a, b) = (printed(ours.wasm.as_deref()), printed(theirs.wasm.as_deref()));
        // The values of an array given to a constructor of a generic type
        // in a literal in memory are never stored there
        let stores = |text: &str| text.lines().filter(|line| line.contains(".store")).count();
        if source.starts_with(genericgen::MARK) && source.contains(")([") && stores(&a) > stores(&b) {
            return Verdict::Skip("a bug of the TypeScript compiler: parts of an array in &Row(T)([&[x]]) are not stored");
        }
        if counts_bool(source) && !other_results {
            return Verdict::Skip("on purpose: a constant converted to another type is one constant (a bool written as a number)");
        }
        // (and a literal that a set gave an `f32`, which the TypeScript
        // compiler widens where the program runs)
        if promoted(&b) > promoted(&a) && !other_results {
            return Verdict::Skip("on purpose: a constant converted to another type is one constant (a literal typed by a set)");
        }
        // A `min` or a `max` of constants of a brand is a constant, as of
        // numbers: the TypeScript compiler computes it where the program
        // runs (issue 904)
        // An operation on constants of a wide integer is one constant, as of
        // any other (a decision), and `x &= y` of one is `x = x & y`
        // (reference 11.5), where the TypeScript compiler calls a function
        let calls = |text: &str| text.lines().filter(|line| line.trim().starts_with("call ")).count();
        if has_wide(source) && (on_limbs(&b) > on_limbs(&a) || calls(&b) > calls(&a)) && !other_results {
            return Verdict::Skip("on purpose: constants of a wide integer are one constant, and x &= y is in place (#1038)");
        }
        // (and where the second operand may write what the first one reads,
        // the limbs are computed in a function, each operand before it)
        if widegen::of_operands(source) && calls(&a) > calls(&b) && !other_results {
            return Verdict::Skip(OPERANDS_MIXED);
        }
        if least_of_a_brand(source) && selects(&b) > selects(&a) && !other_results {
            return Verdict::Skip("on purpose: min and max of constants of a brand are a constant (#904)");
        }
        // (and a literal that took 64 bits from what it stands beside, a
        // ranged value or another branch, and is given a type of 32 bits,
        // which the TypeScript compiler cuts where the program runs)
        if narrowed(&b) > narrowed(&a) && !other_results {
            return Verdict::Skip("on purpose: a constant converted to another type is one constant (a literal of 64 bits given 32)");
        }
        // A def is the number its value comes to (a decision): the
        // TypeScript compiler writes a float operation out where a builtin
        // in the def's value is called as a method
        if def_calls_method(source) && float_operations(&b) > float_operations(&a) && !other_results {
            return Verdict::Skip("on purpose: a def is the number it comes to");
        }
        // The locals of calls put in are numbered in the order the calls
        // are written out (a decision): the TypeScript compiler places a
        // deferred call's by a local it then leaves out
        if source.contains("defer") && source.contains("inline") && renumbered(&a, &b) && !other_results {
            return Verdict::Skip("on purpose: the locals of a deferred call put in are numbered where it is written out");
        }
        // The local that holds the lengths of slices stored in a literal
        // stands where the first literal needs it (a decision): the
        // TypeScript compiler declares it at an earlier array of addresses,
        // which holds nothing in it
        if source.contains("&[") && renumbered(&a, &b) && !other_results {
            return Verdict::Skip("on purpose: the local for the lengths of slices stands where the first literal needs it");
        }
        // The address of an element of a view is computed where it is used
        // (a decision): the TypeScript compiler holds that of the slice in
        // a local first
        if addresses_view(source) && !other_results {
            return Verdict::Skip("on purpose: the address of a view is not held (#952)");
        }
        // A bool is 0 or 1 (a decision): given an `i8` it is one as it
        // stands, where the TypeScript compiler extends what `&`, `|` and
        // `^` give of it (issue 896)
        let ((plain_a, extended_a), (plain_b, extended_b)) = (without_extensions(&a), without_extensions(&b));
        let given = source.contains(" to i8") || source.contains(" as i8");
        if given && plain_a == plain_b && extended_b > extended_a && !other_results {
            return Verdict::Skip("on purpose: a bool is 0 or 1 wherever it is a number");
        }
        // A fill stores the low bits of its value (a decision): the
        // TypeScript compiler cuts the value to its type first, which a
        // `memory.fill` of bytes and a store as narrow do themselves
        let fills = source.lines().any(|line| line.contains("] = ") && line.contains(".."));
        let ((plain_a, cuts_a), (plain_b, cuts_b)) = (without_cuts(&a), without_cuts(&b));
        if fills && plain_a == plain_b && cuts_b > cuts_a && !other_results {
            return Verdict::Skip("on purpose: a fill's value is not cut to its type");
        }
        // What a variable is given of an array written out has no block
        // around it (a decision), as the TypeScript compiler's has
        let ((flat_a, blocks_a), (flat_b, blocks_b)) = (without_blocks(&a), without_blocks(&b));
        if flat_a == flat_b && blocks_b > blocks_a && !other_results {
            return Verdict::Skip("on purpose: what a variable is given of an array has no block around it");
        }
        if variant_left(source) {
            return Verdict::Skip(VARIANT_LEFT);
        }
        // Which cell of a literal lies before which is given by no rule of
        // the reference (a decision)
        if !other_results && moved::data_moved(&a, &b) {
            return Verdict::Skip("on purpose: the cells of one literal lie in another order");
        }
        // What reads the low bits of a value alone takes a narrow rotation
        // as it is (a decision), as it takes a shift; and what is computed
        // from one is cut once, where that is read
        if (source.contains("<<<") || source.contains(">>>")) && plain_a == plain_b && cuts_b >= cuts_a && !other_results {
            return Verdict::Skip("on purpose: a rotation is cut to its type only where that is read");
        }
        let (kind, shown) = first_difference(&a, &b);
        let what = if other_results { "wasm, and other results" } else { "wasm" };
        return Verdict::Differ(format!("{what}: {kind}"), format!("{ran}{shown}"));
    }
    if ours.endless {
        return Verdict::Same("built by both, the same bytes");
    }
    if let (Some(a), Some(b)) = (&ours.calls, &theirs.calls) {
        if a != b {
            return Verdict::Differ("results: the same bytes give other results".into(), format!("rust: {a:?}\nts:   {b:?}\n"));
        }
    }
    match (&ours.tests, &theirs.tests) {
        (Some(a), Some(b)) if a == b => {}
        (Some(a), Some(b)) => {
            let kind = if a.0 != b.0 { "tests: other tests run" } else { "tests: other tests fail" };
            return Verdict::Differ(kind.into(), format!("rust: ran {:?}, failed {:?}\nts:   ran {:?}, failed {:?}\n", a.0, a.1, b.0, b.1));
        }
        _ => {
            if ours.test_build.is_none() && theirs.test_build.as_ref().is_some_and(|why| unfound(source, why)) {
                return Verdict::Skip(GLOBAL_UNFOUND);
            }
            if ours.test_build.is_some() || theirs.test_build.is_some() {
                let said = |t: &Option<String>| t.clone().unwrap_or_else(|| "builds".into());
                let kind = format!("test build: {} / {}", plain(&said(&ours.test_build)), plain(&said(&theirs.test_build)));
                return Verdict::Differ(kind, format!("rust: {}\nts:   {}\n", said(&ours.test_build), said(&theirs.test_build)));
            }
        }
    }
    Verdict::Same("built by both, the same bytes")
}

/// Whether the TypeScript compiler builds no module as it does not find a
/// global exported under another name (issue 988).
fn unfound(source: &str, why: &str) -> bool {
    why.contains("undefined global variable") && source.contains("export \"")
}

/// Whether two modules are known to do something else where they run: an
/// export gives another result, other tests run or fail, or one of the two
/// has no test build. Whatever else differs of them by a decision is no
/// reason to set that aside.
fn other_outcome(source: &str, ours: &Answer, theirs: &Answer) -> bool {
    fn differ<T: PartialEq>(a: &Option<T>, b: &Option<T>) -> bool {
        a.is_some() && b.is_some() && a != b
    }
    let fails = |answer: &Answer| answer.test_build.as_ref().is_some_and(|why| !unfound(source, why));
    differ(&ours.calls, &theirs.calls) || differ(&ours.tests, &theirs.tests) || fails(ours) != fails(theirs)
}

/// Both compilers, for one worker.
pub struct Pair {
    /// (the Rust compiler answers in a hundredth of the time, so the workers share one process of it)
    pub rust: Arc<Mutex<Server>>,
    pub typescript: Server,
    asked: u64,
    /// Whether the programs asked of are made smaller ones, which may not
    /// end: none is run by the TypeScript compiler that did not end here
    pub reducing: bool,
}

/// The Rust compiler, for the workers to share.
pub fn shared_rust() -> Arc<Mutex<Server>> {
    Arc::new(Mutex::new(Server::rust(Duration::from_secs(20))))
}

impl Pair {
    pub fn start() -> Pair {
        Pair::beside(shared_rust())
    }

    /// A worker of its own TypeScript process, and a Rust process it shares.
    pub fn beside(rust: Arc<Mutex<Server>>) -> Pair {
        Pair { rust, typescript: Server::typescript(Duration::from_secs(40)), asked: 0, reducing: false }
    }

    pub fn answers(&mut self, source: &str, wat: bool) -> (Answer, Answer) {
        self.asked += 1;
        let asked = self.rust.lock().unwrap().ask(&json!({ "id": self.asked, "content": source, "run": true, "wat": wat }));
        let ours = Answer::read(asked, false);
        // (a program that does not end here is not run there, where nothing stops it)
        // (nor one that built no module here, which says nothing of where it ends)
        let built = ours.parse.is_none() && ours.unsupported.is_empty() && ours.errors.is_empty() && ours.build.is_none();
        // (a program of proofs ends, as it is written: it is run there
        // also where it is refused here, which is where a proof of the
        // TypeScript compiler's that is not sound shows)
        let proofs = of_proofs(source) && !self.reducing && ours.parse.is_none();
        let run = (built || proofs) && !ours.endless && ours.crash.is_none();
        let theirs = Answer::read(self.typescript.ask(&json!({ "id": self.asked, "content": source, "run": run, "wat": wat })), true);
        (ours, theirs)
    }

    /// How a program comes out, and for bytes that differ, where.
    pub fn verdict(&mut self, source: &str) -> Verdict {
        let (ours, theirs) = self.answers(source, false);
        let verdict = compare(source, &ours, &theirs);
        let Verdict::Differ(kind, detail) = &verdict else { return verdict };
        if !kind.contains("UNSOUND") {
            return verdict;
        }
        // Whether a read past the array is what fails the test: with zeros
        // around it none can. (So a program that is made small keeps the
        // read, and a test that fails by itself is told apart.)
        let (ours, theirs) = self.answers(&source.replace("mut [7:u8;", "mut [0:u8;"), false);
        let fails = |answer: &Answer| answer.tests.as_ref().is_some_and(|(_, failed)| failed.iter().any(|name| !name.contains(LAID_OUT)));
        if fails(&ours) || fails(&theirs) {
            return Verdict::Differ(
                kind.replace("a read is past its array", "a test fails whatever lies around its array"),
                detail.clone(),
            );
        }
        verdict
    }
}

/// The programs that show one difference.
#[derive(Default, Debug)]
struct Found {
    count: usize,
    /// The shortest of them, with what was said, and which program it was
    least: Option<(String, String, String)>,
}

/// What the programs of a run are, each of a hundred of those that the
/// ones before it leave.
#[derive(Clone, Copy)]
pub struct Mix {
    /// Made of a case of the spec
    pub mutants: u32,
    /// Of proofs (`proofgen`)
    pub proofs: u32,
    /// Of a proof and the paths to it (`pathgen`)
    pub paths: u32,
    /// Of what is read once (`oncegen`)
    pub once: u32,
    /// Of literals whose parts decide each other's type (`setgen`)
    pub sets: u32,
    /// Of literals behind addresses (`cellgen`)
    pub cells: u32,
    /// Of integers wider than 64 bits (`widegen`)
    pub wide: u32,
    /// Of generics (`genericgen`)
    pub generics: u32,
    /// Of generics that are given numbers (`numbergen`)
    pub numbers: u32,
    /// Of memory (`memgen`)
    pub memory: u32,
    /// And of all of them, those whose functions the host calls (`hostgen`)
    pub host: u32,
    /// And those that are written as two files (`crate::split`)
    pub split: u32,
}

impl Default for Mix {
    fn default() -> Mix {
        Mix {
            mutants: 25,
            proofs: 0,
            paths: 0,
            once: 0,
            sets: 0,
            cells: 0,
            wide: 5,
            generics: 25,
            numbers: 0,
            memory: 30,
            host: 20,
            split: 10,
        }
    }
}

pub struct Config {
    pub seed: u64,
    pub count: u64,
    pub workers: usize,
    pub mix: Mix,
    pub out: Option<PathBuf>,
    pub minimize: bool,
}

/// A difference: its kind, how many programs showed it, the smallest, what
/// each compiler said of that one, and which program it was.
pub type Finding = (String, usize, String, String, String);

/// What a run found: how the programs came out, and each difference once.
pub struct Report {
    pub tally: BTreeMap<String, usize>,
    /// The kind, how many programs showed it, the smallest, what was said, where it came from
    pub findings: Vec<Finding>,
    /// The programs of proofs that one compiler accepts alone, by kind
    pub alone: Vec<Finding>,
}

/// Program `index` of a run: written from the seed, or made of a case.
pub fn program(seed: u64, index: u64, mix: Mix, cases: &[String]) -> (String, String) {
    let mut rng = rng::Rng::of(seed, index);
    let (source, of) = if !cases.is_empty() && rng.chance(mix.mutants) {
        (mutate::mutant(&mut rng, cases), ", of a case")
    } else if mix.proofs > 0 && rng.chance(mix.proofs) {
        (proofgen::program(&mut rng), ", of proofs")
    } else if mix.paths > 0 && rng.chance(mix.paths) {
        (pathgen::program(&mut rng), ", of paths")
    } else if mix.once > 0 && rng.chance(mix.once) {
        (oncegen::program(&mut rng), ", of what is read once")
    } else if mix.sets > 0 && rng.chance(mix.sets) {
        (setgen::program(&mut rng), ", of literals")
    } else if mix.cells > 0 && rng.chance(mix.cells) {
        (cellgen::program(&mut rng), ", of literals behind addresses")
    } else if mix.wide > 0 && rng.chance(mix.wide) {
        (widegen::program(&mut rng), ", of wide integers")
    } else if rng.chance(mix.generics) {
        (genericgen::program(&mut rng), ", of generics")
    } else if mix.numbers > 0 && rng.chance(mix.numbers) {
        (numbergen::program(&mut rng), ", of numbers")
    } else if rng.chance(mix.memory) {
        (memgen::program(&mut rng), ", of memory")
    } else {
        (gen::program(&mut rng), "")
    };
    let (mut source, mut from) = (source, format!("seed {seed} program {index}{of}"));
    if mix.host > 0 && rng.chance(mix.host) {
        // (a program that the compiler does not end well on is found where
        // it is compared)
        let called = std::panic::AssertUnwindSafe(|| encantis_cli::with_stack(|| hostgen::called(&source, &mut rng)));
        if let Ok(called) = std::panic::catch_unwind(called) {
            (source, from) = (called, from + ", called by the host");
        }
    }
    // (one of proofs says where its data lies, which two files change)
    if mix.split > 0 && rng.chance(mix.split) && !of_proofs(&source) {
        if let Some(split) = split(&source, &mut rng) {
            (source, from) = (split.text(), from + ", in two files");
        }
    }
    (source, from)
}

pub fn run(config: &Config) -> Report {
    let cases = Arc::new(if config.mix.mutants > 0 { mutate::cases() } else { Vec::new() });
    let tally: Arc<Mutex<BTreeMap<String, usize>>> = Arc::default();
    let found: Arc<Mutex<BTreeMap<String, Found>>> = Arc::default();
    let workers = config.workers.max(1);
    let done = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let rust = shared_rust();
    std::thread::scope(|scope| {
        for worker in 0..workers {
            let (cases, tally, found, done, rust) = (cases.clone(), tally.clone(), found.clone(), done.clone(), rust.clone());
            scope.spawn(move || {
                let mut pair = Pair::beside(rust);
                let mut mine: BTreeMap<String, usize> = BTreeMap::new();
                let mut index = worker as u64;
                while index < config.count {
                    let (source, from) = program(config.seed, index, config.mix, &cases);
                    let verdict = pair.verdict(&source);
                    let key = match &verdict {
                        Verdict::Same(how) => how.to_string(),
                        Verdict::Skip(why) => format!("not compared: {why}"),
                        Verdict::Differ(..) => "differ".to_string(),
                        Verdict::Alone(kind, _) if kind.contains("both refuse") => {
                            format!("proofs: {}", kind.split(':').next().unwrap_or("alone"))
                        }
                        Verdict::Alone(kind, _) => format!("proofs: {}, and its tests pass", kind.split(':').next().unwrap_or("alone")),
                    };
                    *mine.entry(key).or_default() += 1;
                    if let Verdict::Differ(kind, detail) | Verdict::Alone(kind, detail) = verdict {
                        let mut found = found.lock().unwrap();
                        let entry = found.entry(kind).or_default();
                        entry.count += 1;
                        if entry.least.as_ref().is_none_or(|(least, _, _)| source.len() < least.len()) {
                            entry.least = Some((source, detail, from));
                        }
                    }
                    index += workers as u64;
                    let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    if n % 5000 == 0 {
                        eprintln!("{n} programs, {} differences so far", found.lock().unwrap().len());
                    }
                }
                let mut tally = tally.lock().unwrap();
                for (key, n) in mine {
                    *tally.entry(key).or_default() += n;
                }
            });
        }
    });
    let found = Arc::try_unwrap(found).expect("the workers are done").into_inner().unwrap();
    let mut list: Vec<Finding> =
        found.into_iter().filter_map(|(kind, f)| f.least.map(|(source, detail, from)| (kind, f.count, source, detail, from))).collect();
    if config.minimize {
        // Each difference's smallest program, made smaller while it shows the same one
        let work = Arc::new(Mutex::new(std::mem::take(&mut list)));
        let small: Arc<Mutex<Vec<Finding>>> = Arc::default();
        std::thread::scope(|scope| {
            for _ in 0..workers {
                let (work, small, rust) = (work.clone(), small.clone(), rust.clone());
                scope.spawn(move || {
                    let mut pair = Pair::beside(rust);
                    pair.reducing = true;
                    loop {
                        let Some((kind, count, source, detail, from)) = work.lock().unwrap().pop() else { break };
                        let reduced = reduce::reduce(
                            &source,
                            600,
                            |candidate| matches!(pair.verdict(candidate), Verdict::Differ(k, _) | Verdict::Alone(k, _) if k == kind),
                        );
                        let detail = match pair.verdict(&reduced) {
                            Verdict::Differ(k, d) | Verdict::Alone(k, d) if k == kind => d,
                            _ => detail,
                        };
                        small.lock().unwrap().push((kind, count, reduced, detail, from));
                    }
                });
            }
        });
        list = Arc::try_unwrap(small).expect("the workers are done").into_inner().unwrap();
    }
    list.sort_by(|a, b| a.0.cmp(&b.0));
    let tally = Arc::try_unwrap(tally).expect("the workers are done").into_inner().unwrap();
    let (alone, findings): (Vec<Finding>, Vec<Finding>) =
        list.into_iter().partition(|(kind, ..)| kind.starts_with("accepted here alone") || kind.starts_with("refused here alone"));
    Report { tally, findings, alone }
}

impl Report {
    pub fn print(&self, out: &mut dyn Write) -> std::io::Result<()> {
        for (n, (kind, count, source, detail, from)) in self.findings.iter().enumerate() {
            writeln!(out, "== {} ({count} program{}; {from}): {kind}", n + 1, if *count == 1 { "" } else { "s" })?;
            writeln!(out, "{}", source.trim_end())?;
            writeln!(out, "--")?;
            writeln!(out, "{}", detail.trim_end())?;
            writeln!(out)?;
        }
        for (n, (kind, count, source, detail, from)) in self.alone.iter().enumerate() {
            writeln!(out, "== alone {} ({count} program{}; {from}): {kind}", n + 1, if *count == 1 { "" } else { "s" })?;
            writeln!(out, "{}", source.trim_end())?;
            writeln!(out, "--")?;
            writeln!(out, "{}", detail.trim_end())?;
            writeln!(out)?;
        }
        let total: usize = self.tally.values().sum();
        writeln!(out, "{total} programs:")?;
        for (how, n) in &self.tally {
            writeln!(out, "  {n:>8}  {:>5.1}%  {how}", *n as f64 * 100.0 / total.max(1) as f64)?;
        }
        writeln!(out, "{} differences, {} kinds of proof made by one compiler alone", self.findings.len(), self.alone.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a compiler makes of a program of proofs: its errors, and the
    /// tests that fail where it has none.
    fn answer(errors: &[&str], failed: &[&str]) -> Answer {
        let errors: Vec<(String, u32, u32)> = errors.iter().map(|message| (message.to_string(), 3, 1)).collect();
        let tests = errors.is_empty().then(|| (vec!["test:f0_run_0".to_string()], failed.iter().map(|name| name.to_string()).collect()));
        Answer { errors, tests, ..Answer::default() }
    }

    #[test]
    fn a_cast_to_a_type_parameter_is_the_known_bug() {
        let source = "func Box(comptime T: type) -> type => (item: T)\nfunc Wide(comptime T: int) -> type => (b: Box([300 as T]u8))\n";
        let said = |message: &str, line: u32| (message.to_string(), line, 48);
        let theirs = [said("array length must be a compile-time constant, in Wide(T)", 2)];
        assert!(cast_to_a_parameter(&[], &theirs, source));
        // (no other error of theirs alone, none of ours alone, and no other line)
        assert!(!cast_to_a_parameter(&[], &[said("cannot assign u32 to u8", 2)], source));
        assert!(!cast_to_a_parameter(&[said("cannot assign u32 to u8", 1)], &theirs, source));
        assert!(!cast_to_a_parameter(&[], &[said("array length must be a compile-time constant", 1)], source));
        assert!(!cast_to_a_parameter(&[], &[], source));
        // (a cast to a type that is declared is another matter, also where
        // a parameter of another generic has the name)
        let alias = "type Word = u32\nfunc f(x: u64) -> u32 { let v = [0:u8; x as Word]  return v.len }\n";
        let said = [("array length must be a compile-time constant".to_string(), 2, 42)];
        assert!(!cast_to_a_parameter(&[], &said, alias));
        let both = format!("{alias}func g(comptime Word: int, x: Word) -> Word => x\n");
        assert!(!cast_to_a_parameter(&[], &said, &both));
        let parameter = "func f(comptime Word: int) -> u32 {\n  let v = [0:u8; 300 as Word]\n  return v.len\n}\n";
        assert!(cast_to_a_parameter(&[], &said, parameter));
    }

    #[test]
    fn a_field_that_leaves_is_told_by_its_parentheses() {
        assert!(variant_left("loop { e = Pick(if c { break } else { f(1) }, 2)  break }"));
        assert!(!variant_left("loop { e = Pick(if c { f(1) } else { 1 }, 2)  break }"));
        assert!(!variant_left("loop { p = (1, if c { break } else { 2 }) }"));
    }

    #[test]
    fn a_block_is_all_that_is_left_out() {
        let flat = "local.get 0\nif  ;; label = @1\n  nop\nelse\n  drop\nend\nlocal.set 1\n";
        let block = "block  ;; label = @1\n  local.get 0\n  if  ;; label = @2\n    nop\n  else\n    drop\n  end\nend\nlocal.set 1\n";
        assert_eq!(without_blocks(flat).0, without_blocks(block).0);
        assert_eq!((without_blocks(flat).1, without_blocks(block).1), (0, 1));
        assert_ne!(without_blocks(flat).0, without_blocks(&block.replace("nop", "drop")).0);
    }

    const UNPROVEN: &str = "runtime index on *mut [12]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })";

    /// A program of proofs that a compiler accepts and whose test fails
    /// is listed as unsound, whatever the other compiler says of it; one
    /// that a compiler accepts alone and whose tests pass is counted
    /// apart, and is no difference.
    #[test]
    fn a_program_of_proofs_is_held_to_its_tests() {
        let source = format!("{}func f0() {{}}\n\nbuf[x]\n", proofgen::MARK);
        let verdict = |ours: &Answer, theirs: &Answer| compare(&source, ours, theirs);
        let (passes, fails, refuses) = (answer(&[], &[]), answer(&[], &["test:f0_run_0"]), answer(&[UNPROVEN], &[]));
        for theirs in [&passes, &fails, &refuses] {
            assert!(matches!(verdict(&fails, theirs), Verdict::Differ(kind, _) if kind.contains("UNSOUND, rust")), "{theirs:?}");
        }
        assert!(matches!(verdict(&refuses, &fails), Verdict::Differ(kind, _) if kind.contains("UNSOUND, ts")));
        assert!(matches!(verdict(&passes, &refuses), Verdict::Alone(kind, _) if kind.starts_with("accepted here alone")));
        assert!(matches!(verdict(&refuses, &passes), Verdict::Alone(kind, _) if kind.starts_with("refused here alone")));
        assert!(matches!(verdict(&refuses, &refuses), Verdict::Same(_)));
        // (the data does not lie where the tests take it to: no proof is blamed)
        let moved = answer(&[], &["test:what_lies_around_buf"]);
        assert!(matches!(verdict(&moved, &moved), Verdict::Differ(kind, _) if kind.contains("does not lay buf out")));
        // Any other program is compared as it always was
        assert!(matches!(compare("func f() {}\n", &passes, &refuses), Verdict::Differ(kind, _) if kind.starts_with("errors: only ts")));
    }

    /// A difference on purpose is one of two modules that do the same: one
    /// whose tests come out otherwise, or that has no test build, is a
    /// difference whatever else its bytes say.
    #[test]
    fn what_differs_on_purpose_does_the_same() {
        let written = |last: &str| format!("export func f(x: u128) -> u128 => x & {last}\n");
        let source = written("~(1:u128)");
        let answer = |source: &str, failed: &[&str]| {
            let module = compile_sources(&sources_in(source, false).unwrap(), Options::default()).module.unwrap();
            Answer { wasm: Some(serve::hex(&emit(&module))), ..answer(&[], failed) }
        };
        let (ours, other) = (answer(&source, &[]), written("(~x | 7)"));
        let theirs = answer(&other, &[]);
        assert!(
            matches!(compare(&source, &ours, &theirs), Verdict::Skip(why) if why.starts_with("on purpose: constants of a wide integer"))
        );
        let fails = answer(&other, &["test:f0_run_0"]);
        assert!(
            matches!(compare(&source, &ours, &fails), Verdict::Differ(kind, detail) if kind.starts_with("wasm, and other results") && detail.contains("the tests come out otherwise"))
        );
        let builds_no_test = Answer { tests: None, test_build: Some("it does not validate".into()), ..theirs };
        assert!(
            matches!(compare(&source, &ours, &builds_no_test), Verdict::Differ(kind, _) if kind.starts_with("wasm, and other results"))
        );
    }

    /// A program of wide integers says what is right: a compiler whose
    /// tests fail is wrong, and one fault of the other is known.
    #[test]
    fn a_wide_program_is_held_to_its_tests() {
        let (passes, fails) = (answer(&[], &[]), answer(&[], &["test:f0_run_0"]));
        let (mut operands, mut places) = (0, 0);
        for index in 0..20 {
            let source = widegen::program(&mut rng::Rng::of(1, index));
            for theirs in [&passes, &fails] {
                assert!(matches!(compare(&source, &fails, theirs), Verdict::Differ(kind, _) if kind.contains("rust takes a part")));
            }
            match compare(&source, &passes, &fails) {
                Verdict::Skip(why) => operands += u32::from(why == OPERANDS_MIXED),
                Verdict::Differ(kind, _) => places += u32::from(kind.contains("ts takes a part")),
                _ => panic!("{source}"),
            }
        }
        assert!(operands > 0 && places > 0 && operands + places == 20, "{operands} {places}");
    }

    /// A range that the other compiler forgets is known of it, where the
    /// tests pass here. One that is forgotten here is a difference.
    #[test]
    fn a_range_that_is_forgotten_there_is_known() {
        let source =
            (0..20).map(|index| widegen::program(&mut rng::Rng::of(1, index))).find(|source| !widegen::of_operands(source)).unwrap();
        let (passes, fails) = (answer(&[], &[]), answer(&[], &["test:f0_run_0"]));
        let refuses = answer(&["cannot assign u512 to T"], &[]);
        let known = |ours, theirs| matches!(compare(&source, ours, theirs), Verdict::Skip(why) if why == WIDENED_FORGETS);
        assert!(known(&passes, &refuses));
        assert!(!known(&fails, &refuses) && !known(&refuses, &passes));
        assert!(!known(&passes, &answer(&["cannot assign u512 to T", "unknown identifier 'x'"], &[])));
    }

    /// A module that differs from the one built here in the test of an
    /// index that is proven here is no difference; one that differs in
    /// anything else is one, also beside such an index.
    #[test]
    fn a_test_that_is_left_out_is_all_that_differs() {
        let read = |least: &str| {
            format!(
                "data xs = [1:u32, 2, 3]\nexport func f(i: u32, k: u32) -> u32 {{\n  return 9 when i >= 3\n  if let x = xs[i] {{ return x }}\n  return xs[k] ?? {least}\n}}\n"
            )
        };
        let (source, other) = (read("4"), read("5"));
        let options = Options::default();
        let program = |source: &str| sources_in(source, false).unwrap();
        let proven = compile_sources(&program(&source), options).untested;
        assert_eq!(proven, [source.find("i] {").unwrap() as u32]);
        let built = |source: &str, tested: &[u32]| {
            let module = compile_testing(&program(source), options, tested).module.unwrap();
            Answer { wasm: Some(serve::hex(&emit(&module))), tests: Some((vec![], vec![])), ..Answer::default() }
        };
        let ours = built(&source, &[]);
        let tested = built(&source, &proven);
        assert_ne!(ours.wasm, tested.wasm);
        assert!(matches!(compare(&source, &ours, &tested), Verdict::Skip(why) if why.starts_with("on purpose: an index that is tested")));
        assert!(matches!(compare(&source, &ours, &built(&other, &proven)), Verdict::Differ(..)));
        assert!(matches!(compare(&source, &ours, &built(&other, &[])), Verdict::Differ(..)));
    }
}
