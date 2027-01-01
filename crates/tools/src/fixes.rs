//! What an editor offers for a warning may be written (`spec --fixes`): each
//! fix of a program without errors leaves one without errors, and a warning
//! less. Asked of every program of the repository, and of programs that
//! are written here, as few of those have such a warning.

use encantis_core::diag::{Diagnostic, Severity};
use encantis_core::wasm::emit::emit;
use encantis_core::{compile, Options};
use serde_json::{json, Value};

use crate::format_diff::programs;
use crate::fuzz::rng::Rng;
use crate::lsp_diff::{offset, position, Opened};
use crate::net;
use crate::spec::repo_root;

/// Writes arithmetic of `u8`s, and wherever it may stand on its way to a
/// place that is wider.
struct Gen {
    rng: Rng,
}

impl Gen {
    fn one(&mut self, of: &[&str]) -> String {
        self.rng.pick(of).to_string()
    }

    /// A number with no arithmetic in it.
    fn number(&mut self) -> String {
        let of = [
            "a",
            "b",
            "(a)",
            "p.x",
            "t.0",
            "row[1]",
            "f(a)",
            "~a",
            "b as u8",
            "a & 15",
            "if c { a } else { b }",
            "a.g()",
            "m.*",
            "sizeof(u8)",
            "300 - 297",
        ];
        self.one(&of)
    }

    fn arithmetic(&mut self, deep: u32) -> String {
        let side = |gen: &mut Gen| match gen.rng.below(8) {
            0 => gen.one(&["3", "3:u8", "'x'", "k", "300 - 297"]),
            1 if deep > 0 => format!("({})", gen.value(deep - 1)),
            2 if deep > 0 => format!("(if c {{ {} }} else {{ {} }})", gen.value(deep - 1), gen.number()),
            _ => format!("({})", gen.number()),
        };
        let (left, right) = (side(self), side(self));
        match self.rng.below(8) {
            0 => format!("-{left}"),
            1 => format!("{left} << n"),
            2 => format!("{left} - {right}"),
            3 | 4 => format!("{left} + {right}"),
            _ => format!("{left} * {right}"),
        }
    }

    /// A `u8`, most often of arithmetic that is a part of something.
    fn value(&mut self, deep: u32) -> String {
        if deep == 0 {
            return self.arithmetic(0);
        }
        let of = self.value(deep - 1);
        // (a whole of which it is the part `x`, `0` or `[0]`, alone or as
        // one of two)
        let (whole, beside, part) = match self.rng.below(9) {
            0 => return self.arithmetic(deep),
            1 => return format!("if c {{ {of} }} else {{ {} }}", self.number()),
            2 => (format!("({of}, 1)"), self.one(&["t", "(b, 2)", "(3, 2)"]), ".0"),
            3 => (format!("(x: {of}, y: 1)"), self.one(&["p", "(x: b, y: 2)", "P(1, 2)"]), ".x"),
            4 => (format!("P({of}, 0)"), self.one(&["p", "(x: b, y: 2)"]), ".x"),
            5 => (format!("[{of}, {}]", self.one(&["b", "3", "3:u8"])), self.one(&["row", "[b, 2]", "[b; 2]"]), "[0]"),
            6 => (format!("[{of}; 2]"), self.one(&["row", "[b, 2]", "[b; 2]"]), "[0]"),
            7 => (format!("(({of}, 1), 2)"), self.one(&["((b, 2), 3)", "(t, 1)"]), ".0.0"),
            _ => (format!("[({of}, 1), {}]", self.one(&["t", "(b, 2)"])), self.one(&["[t, t]", "[(b, 2); 2]"]), "[0].0"),
        };
        match self.rng.below(5) {
            0 => format!("(if c {{ {whole} }} else {{ {beside} }}){part}"),
            1 => format!("(if c {{ {beside} }} else {{ {whole} }}){part}"),
            _ => format!("{whole}{part}"),
        }
    }

    fn program(&mut self) -> String {
        let deep = self.rng.below(4) as u32;
        let value = self.value(deep);
        let body = match self.rng.below(17) {
            0 => format!("let v: u32 = {value}\n  return v"),
            1 => format!("w = {value}\n  return w"),
            2 => format!("w += {value}\n  return w"),
            3 => format!("return w + ({value})"),
            4 => format!("return 1 when w < ({value})\n  return 2"),
            5 => format!("return wide({value})"),
            6 => format!("return ({value}).wide()"),
            7 => format!("return if c {{ w }} else {{ {value} }}"),
            8 => format!("return [w, {value}][1]"),
            9 => format!("return W({value}, 1).x"),
            10 => format!("let e: E = At({value})\n  return if let At(v) = e {{ v }} else {{ 0 }}"),
            11 => format!("let (v, u): (u32, u32) = ({value}, 1)\n  return v + u"),
            12 => format!("let r: u32#{} = {value}\n  return r", self.one(&["256", "300", "70000"])),
            13 => format!("return q[{value}]"),
            14 => format!("let i: u32 = {value}\n  return q[i]"),
            15 => format!("return q[..{value}].len"),
            _ => format!("return {value}"),
        };
        format!(
            "type P = (x: u8, y: u8)\ntype W = (x: u32, y: u32)\nenum E {{ No, At(v: u32) }}\ndef k = 2:u8 + 3\n\
             func f(x: u8) -> u8 => x\nfunc g(x: u8) -> u8 => x\nfunc wide(x: u32) -> u32 => x\n\
             export func h(a: u8, b: u8, c: bool, n: u32, m: *u8, p: P, t: (u8, i32), row: [2]u8, q: *[256]u8, start: u32) -> u32 {{\n  \
             let w = start\n  {body}\n}}\n"
        )
    }
}

/// The errors of a text, and its warnings.
fn said(text: &str) -> (Vec<String>, Vec<String>) {
    let said = compile(text, Options { tests: true, ..Options::default() }).diagnostics;
    let (warnings, errors): (Vec<_>, Vec<_>) = said.into_iter().partition(|one| one.severity == Severity::Warning);
    let messages = |all: Vec<Diagnostic>| all.into_iter().map(|one| one.message).collect();
    (messages(errors), messages(warnings))
}

/// The fixes that the server offers for a program without errors, each with
/// what is wrong with it.
fn tried(source: &str) -> Vec<(String, Option<String>)> {
    let (errors, before) = said(source);
    if !errors.is_empty() || before.is_empty() {
        return Vec::new();
    }
    let bytes = |text: &str| compile(text, Options::default()).module.map(|module| emit(&module));
    let all = json!({ "range": { "start": position(source, 0), "end": position(source, source.len()) } });
    let offered = Opened::new("file:///a.ents", &json!(source)).ask("codeAction", &all);
    let tried = |action: &Value| {
        let mut text = source.to_string();
        for edit in action["edit"]["changes"]["file:///a.ents"].as_array().into_iter().flatten().rev() {
            let [start, end] = ["start", "end"].map(|end| offset(source, &edit["range"][end]));
            text.replace_range(start..end, edit["newText"].as_str().unwrap_or_default());
        }
        let (title, (errors, after)) = (action["title"].as_str().unwrap_or_default(), said(&text));
        let left = |message: &String| {
            let count = |all: &[String]| all.iter().filter(|one| *one == message).count();
            count(&after) >= count(&before)
        };
        let wrong = match errors.first() {
            Some(error) => Some(error.to_string()),
            None if before.iter().all(left) => Some("no warning is gone".to_string()),
            None if title.starts_with("Keep") && bytes(&text) != bytes(source) => Some("it is another module".to_string()),
            None => None,
        };
        (text, wrong.map(|wrong| format!("{title}: {wrong}")))
    };
    offered["result"].as_array().into_iter().flatten().map(tried).collect()
}

/// Of the programs of the repository and of so many that are written here:
/// how many fixes they have, and those that are wrong.
pub fn differences(seed: u64, count: u64) -> (usize, Vec<String>) {
    let written = (0..count).map(|i| (format!("seed {seed} program {i}"), Gen { rng: Rng::of(seed, i) }.program()));
    let of_repository = programs(&repo_root()).into_iter().map(|program| (program.id, program.source));
    let all: Vec<(String, String)> = of_repository.chain(written).collect();
    let fixes = std::sync::atomic::AtomicUsize::new(0);
    let found = net::all(&all, |(id, source)| {
        let tried = tried(source);
        fixes.fetch_add(tried.len(), std::sync::atomic::Ordering::Relaxed);
        tried.into_iter().filter_map(|(text, wrong)| Some(format!("{id}: {}\n{text}", wrong?))).collect()
    });
    (fixes.into_inner(), found)
}

/// `spec --fixes [--seed S] [--count N]`: with N programs (5000) from a seed.
pub fn main(args: &[String]) {
    let number = |flag: &str, default: usize| net::number(args, flag).unwrap_or(default) as u64;
    let (fixes, wrong) = differences(number("--seed", 1), number("--count", 5000));
    net::report(&wrong, format!("fixes: {fixes} written, {} wrong", wrong.len()));
}
