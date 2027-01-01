//! Writes functions that are given numbers at compile time, `comptime n: u32`
//! and `comptime m: u32`, or of a wide integer type, and a type `T` whose size
//! is a third one: lengths, bounds, indexes, ranges and conditions that they
//! are in.
//!
//! No other compiler is needed to tell whether such a declaration is judged
//! right (`judged`), as the same function can be written out for numbers:
//!
//! - one that is refused where it is declared is right for no number
//!   (reference 8.7), so written out it is refused for each that is tried;
//! - one that is accepted is, given numbers, the function written out for them:
//!   the same bytes, or refused as that one is.
//!
//! The numbers that matter are the small and the odd ones: 0 and 1, the one
//! where a length becomes 0 or as long as another, and the last that fits.
//! `Body::given` finds them from the lengths and the bounds of the body.

use std::cmp::Ordering;
use std::collections::BTreeSet;

use encantis_core::diag::Severity;
use encantis_core::wasm::emit::emit;
use encantis_core::{compile, Options};

use super::rng::Rng;
use crate::proofs::in_threads;
use crate::run::without_custom_sections;

/// The first line of every program written here.
pub const MARK: &str = "// numbers\n";

const CONSTANTS: [u32; 20] = [0, 1, 2, 3, 4, 5, 7, 8, 16, 31, 32, 100, 255, 256, 257, 1000, 4096, 5000, 65536, 123456];
/// What `T` is given, each with its size.
const TYPES: [(&str, u32); 5] = [("u8", 1), ("u64", 8), ("bool", 1), ("(u32, u32, u32)", 12), ("[100]u32", 400)];
/// How many of its numbers a body is given that is accepted.
const GIVEN_TO_ONE: usize = 12;
const HELPERS: &str = "func take(x: u32) -> u32 => x\n\
    func size(comptime k: u32, comptime E: type, p: *[k]E) -> u32 => k\n\
    func both(comptime I: int, x: I, y: I) -> I => x + y\n";

/// What the parameters are given: `n`, `m`, and one of `TYPES`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Numbers {
    n: u32,
    m: u32,
    of: usize,
}

/// A number that is known when the program is compiled.
#[derive(Clone)]
enum Known {
    Constant(u32),
    N,
    M,
    Size,
    Op(Box<Known>, &'static str, Box<Known>),
}

impl Known {
    fn text(&self) -> String {
        match self {
            Known::Constant(c) => c.to_string(),
            Known::N => "n".into(),
            Known::M => "m".into(),
            Known::Size => "sizeof(T)".into(),
            Known::Op(a, op, b) => format!("({} {op} {})", a.text(), b.text()),
        }
    }

    /// What it comes to: none where a step of it is no `u32`.
    fn value(&self, by: Numbers) -> Option<u32> {
        Some(match self {
            Known::Constant(c) => *c,
            Known::N => by.n,
            Known::M => by.m,
            Known::Size => TYPES[by.of].1,
            Known::Op(a, op, b) => {
                let (a, b) = (a.value(by)?, b.value(by)?);
                return match *op {
                    "+" => a.checked_add(b),
                    "-" => a.checked_sub(b),
                    "*" => a.checked_mul(b),
                    "/" => a.checked_div(b),
                    "%" => a.checked_rem(b),
                    ">>" => a.checked_shr(b),
                    _ => Some(a & b),
                };
            }
        })
    }
}

/// A function that is given numbers, and what is asked of it.
pub struct Body {
    /// The type of `n` and `m`
    number: &'static str,
    /// Its parameters, each with its type
    params: Vec<(&'static str, String)>,
    /// What stands after them
    rest: String,
    /// The numbers in it, and the constants in those
    known: Vec<Known>,
    constants: Vec<u32>,
}

/// How declarations were judged.
#[derive(Default)]
pub struct Judged {
    pub refused: usize,
    pub accepted: usize,
    /// Those with something in them that is not supported yet
    pub unsupported: usize,
    /// How many numbers they were held to
    pub held: usize,
    /// Those judged wrong, and what is wrong of each
    pub wrong: Vec<String>,
}

/// Judges so many bodies.
pub fn judged(seed: u64, count: usize, workers: usize) -> Judged {
    let mut all = Judged::default();
    for of in in_threads(count, workers, |judged: &mut Judged, index| {
        let mut rng = Rng::of(seed, index as u64);
        let body = body(&mut rng);
        if let Err(wrong) = body.judge(&mut rng, judged) {
            judged.wrong.push(format!("seed {seed} body {index}: {wrong}"));
        }
    }) {
        all.refused += of.refused;
        all.accepted += of.accepted;
        all.unsupported += of.unsupported;
        all.held += of.held;
        all.wrong.extend(of.wrong);
    }
    all.wrong.sort_by_key(String::len);
    all
}

struct Gen<'r> {
    rng: &'r mut Rng,
    /// What a value can be read from
    locals: Vec<String>,
    names: usize,
    known: Vec<Known>,
    constants: Vec<u32>,
}

pub fn body(rng: &mut Rng) -> Body {
    let locals = ["i", "j", "b", "v.len", "v.at"].map(String::from).to_vec();
    let mut g = Gen { rng, locals, names: 0, known: Vec::new(), constants: Vec::new() };
    let [p, q, i, len] = [g.length(), g.length(), g.length(), g.length()];
    let params = vec![
        ("p", format!("*mut [{p}]u32")),
        ("q", format!("*[{q}]u8")),
        ("i", format!("u32#({i})")),
        ("s", "[]u8".into()),
        ("j", "u32".into()),
        ("b", "u8".into()),
        ("v", format!("*mut (len: u32#({len}), at: u32, of: *[{p}]u32)")),
        ("a", format!("[{q}]u32#({i})")),
        ("t", format!("*[{p}]T")),
    ];
    let count = 1 + g.rng.below(3);
    let of = g.statements(count, 2);
    let (result, bound) = (g.value(1), g.known(1));
    let rest = format!(") -> u32 {{\nfunc inner(x: u32#({bound})) -> u32 => x * 3\n{of}\nreturn {result}\n}}\n");
    let (known, constants) = (g.known, g.constants);
    let number = *rng.pick(&["u32", "u32", "u32", "u128", "u512"]);
    Body { number, params, rest, known, constants }
}

/// A program for both compilers: a body, and two calls of it.
pub fn program(rng: &mut Rng) -> String {
    let body = body(rng);
    let given = body.given(rng, 2);
    let calls = given.iter().enumerate().map(|(i, &by)| body.caller(&format!("uses{i}"), by, true));
    MARK.to_string() + &body.generic() + &calls.collect::<String>()
}

/// A text with what the parameters are given in the place of their names.
fn written_out(text: &str, number: &str, by: Numbers) -> String {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut out = String::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let end = rest.find(|c| !word(c)).filter(|&end| end > 0).unwrap_or(if word(first) { rest.len() } else { first.len_utf8() });
        let (name, after) = rest.split_at(end);
        match name {
            "n" => out.push_str(&format!("({}:{number})", by.n)),
            "m" => out.push_str(&format!("({}:{number})", by.m)),
            "T" => out.push_str(TYPES[by.of].0),
            _ => out.push_str(name),
        }
        rest = after;
    }
    out
}

/// The module of a program, its errors, or nothing where it has something
/// that is not supported yet.
fn built(source: &str) -> Option<Result<Vec<u8>, Vec<String>>> {
    let compiled = compile(source, Options::default());
    let errors = || compiled.diagnostics.iter().filter(|d| d.severity != Severity::Warning);
    if errors().any(|d| d.severity == Severity::Unsupported) {
        return None;
    }
    let module = compiled.module.as_ref().map(|module| without_custom_sections(&emit(module)));
    Some(module.ok_or_else(|| errors().map(|d| d.message.clone()).collect()))
}

impl Body {
    fn declared(&self, given: &str) -> String {
        let params: Vec<String> = self.params.iter().map(|(name, ty)| format!("{name}: {ty}")).collect();
        format!("func f({given}{}{}", params.join(", "), self.rest)
    }

    /// The function as it is declared, given its numbers.
    pub fn generic(&self) -> String {
        let number = self.number;
        HELPERS.to_string() + &self.declared(&format!("comptime n: {number}, comptime m: {number}, comptime T: type, "))
    }

    /// The function written out for numbers.
    fn by_hand(&self, by: Numbers) -> String {
        HELPERS.to_string() + &written_out(&self.declared(""), self.number, by)
    }

    /// One that calls it: `given` numbers, or as it is written out for them.
    fn caller(&self, name: &str, by: Numbers, given: bool) -> String {
        let params: Vec<String> = self.params.iter().map(|(name, ty)| format!("{name}: {}", written_out(ty, self.number, by))).collect();
        let names: Vec<&str> = self.params.iter().map(|(name, _)| *name).collect();
        let first = if given { format!("{}, {}, {}, ", by.n, by.m, TYPES[by.of].0) } else { String::new() };
        format!("func {name}({}) -> u32 => f({first}{})\n", params.join(", "), names.join(", "))
    }

    /// What it is asked with: 0 and 1, and the numbers where a length or a
    /// bound becomes 0, becomes as long as another, or does not fit any more.
    /// So many of them, and all of them where `most` is 0.
    pub fn given(&self, rng: &mut Rng, most: usize) -> Vec<Numbers> {
        let mut near: BTreeSet<u32> = [0, 1, 2, 3, u32::MAX].into();
        for &a in &self.constants {
            near.extend([a.saturating_sub(1), a, a + 1, 2 * a]);
            near.extend(self.constants.iter().flat_map(|&b| [a + b, a.abs_diff(b)]));
        }
        let near: Vec<u32> = near.into_iter().collect();
        let mut all = BTreeSet::new();
        for of in [0, 3, 4] {
            for other in [0, 1, 2, 8] {
                let (n, m) = (|n| Numbers { n, m: other, of }, |m| Numbers { n: other, m, of });
                all.extend([0, 1].map(n).into_iter().chain([0, 1].map(m)));
                all.extend(self.turns(&near, &n));
                all.extend(self.turns(&near, &m));
            }
        }
        let mut all: Vec<Numbers> = all.into_iter().collect();
        while most > 0 && all.len() > most {
            all.swap_remove(rng.below(all.len()));
        }
        // (a type of the same size as another in the place of it)
        for by in &mut all {
            by.of = if by.of == 0 { rng.below(3) } else { by.of };
        }
        all
    }

    /// The numbers on both sides of each place where the answer to a
    /// question about a length changes: whether there is one, whether it is
    /// 0, and how it compares with another.
    fn turns(&self, near: &[u32], by: &impl Fn(u32) -> Numbers) -> Vec<Numbers> {
        let mut found = Vec::new();
        let mut turns = |of: &dyn Fn(Numbers) -> Option<Ordering>| {
            for pair in near.windows(2) {
                let (mut low, mut high) = (pair[0], pair[1]);
                let (before, after) = (of(by(low)), of(by(high)));
                if before == after {
                    continue;
                }
                while high - low > 1 {
                    let middle = low + (high - low) / 2;
                    if of(by(middle)) == before {
                        low = middle;
                    } else {
                        high = middle;
                    }
                }
                found.extend([by(low), by(high)]);
            }
        };
        for (at, one) in self.known.iter().enumerate() {
            turns(&|by| Some(one.value(by)?.cmp(&0)));
            for other in &self.known[..at] {
                turns(&|by| Some(one.value(by)?.cmp(&other.value(by)?)));
            }
        }
        found
    }

    /// Whether the compiler judges the declaration as reference 8.7 has it:
    /// what is wrong where it does not.
    fn judge(&self, rng: &mut Rng, judged: &mut Judged) -> Result<(), String> {
        let generic = self.generic();
        let Some(declared) = built(&generic) else {
            judged.unsupported += 1;
            return Ok(());
        };
        if let Err(errors) = declared {
            judged.refused += 1;
            for by in self.given(rng, 0) {
                judged.held += 1;
                if matches!(built(&self.by_hand(by)), Some(Ok(_))) {
                    let of = TYPES[by.of].0;
                    let errors = errors.join("\n  ");
                    return Err(format!("refused, and right for n = {}, m = {} and T = {of}:\n  {errors}\n{generic}", by.n, by.m));
                }
            }
            return Ok(());
        }
        judged.accepted += 1;
        for by in self.given(rng, GIVEN_TO_ONE) {
            judged.held += 1;
            let program = generic.clone() + &self.caller("uses", by, true);
            let by_hand = self.by_hand(by) + &self.caller("uses", by, false);
            let wrong = match (built(&program), built(&by_hand)) {
                (None, _) | (_, None) | (Some(Err(_)), Some(Err(_))) => continue,
                (Some(Ok(a)), Some(Ok(b))) if a == b => continue,
                (Some(Ok(_)), Some(Ok(_))) => "other bytes than written out".to_string(),
                (Some(Err(errors)), _) => format!("refused, and written out it is right:\n  {}", errors.join("\n  ")),
                (_, Some(Err(errors))) => format!("accepted, and written out it is refused:\n  {}", errors.join("\n  ")),
            };
            return Err(format!("{wrong}\n{program}--\n{by_hand}"));
        }
        Ok(())
    }
}

impl Gen<'_> {
    fn name(&mut self, start: &str) -> String {
        self.names += 1;
        format!("{start}{}", self.names)
    }

    fn step(&mut self, depth: usize) -> Known {
        match self.rng.below(if depth == 0 { 3 } else { 7 }) {
            0 => {
                let c = *self.rng.pick(&CONSTANTS);
                self.constants.push(c);
                Known::Constant(c)
            }
            1 | 2 => match (self.rng.below(6), self.rng.below(4)) {
                (0, _) => Known::Size,
                (_, 0) => Known::M,
                _ => Known::N,
            },
            _ => {
                let (a, b) = (self.step(depth - 1), self.step(depth - 1));
                Known::Op(Box::new(a), self.rng.pick(&["+", "-", "*", "/", "%", "+", "-", ">>", "&"]), Box::new(b))
            }
        }
    }

    /// A number known when the program is compiled.
    fn known(&mut self, depth: usize) -> String {
        let known = self.step(depth);
        let text = known.text();
        self.known.push(known);
        text
    }

    fn length(&mut self) -> String {
        if self.rng.below(3) == 0 {
            self.known.push(Known::N);
            return "n".into();
        }
        self.known(1)
    }

    fn value(&mut self, depth: usize) -> String {
        let below = depth.saturating_sub(1);
        match self.rng.below(if depth == 0 { 4 } else { 18 }) {
            0..=2 => {
                let locals = self.locals.clone();
                self.rng.pick(&locals).clone()
            }
            3 => self.known(1),
            4 => format!("p[{}]", self.value(below)),
            5 => format!("q[{}]", self.value(below)),
            6 => self.rng.pick(&["p.len", "q.len", "s.len", "v.of[n]"]).to_string(),
            7 => format!("{}({}, {})", self.rng.pick(&["min", "max"]), self.value(below), self.value(below)),
            8 => format!("(q[{}] ?? {})", self.value(below), self.value(below)),
            9 => format!("{}[{}]", self.rng.pick(&["a", "p.*", "v.of.*"]), self.known(1)),
            10 => format!("({} as {})", self.value(below), self.rng.pick(&["u8", "u32", "u16"])),
            11 => format!("(if {} {{ {} }} else {{ {} }})", self.condition(), self.value(below), self.value(below)),
            12 => match self.rng.below(5) {
                0 => "size(p)".into(),
                1 => "size(q)".into(),
                2 => format!("both({}, n)", self.value(below)),
                3 => "p.u8.len".into(),
                _ => format!("inner({})", self.value(below)),
            },
            13 => {
                let (a, b, at) = (self.element(below), self.element(below), self.known(1));
                match self.rng.below(3) {
                    0 => format!("[({a}, 1), ({b}, 2)][({at}) % 2].0"),
                    _ => format!("[{a}, {b}][({at}) % 2]"),
                }
            }
            _ => {
                let op = *self.rng.pick(&["+", "-", "*", "/", "%", "&", ">>", "<<"]);
                format!("({} {op} {})", self.value(below), self.value(below))
            }
        }
    }

    /// An element of an array written out, which takes its type from the
    /// others or from its place where it is a literal.
    fn element(&mut self, depth: usize) -> String {
        match self.rng.below(3) {
            0 => self.value(depth),
            _ => self.rng.pick(&["1", "3", "4", "300"]).to_string(),
        }
    }

    fn condition(&mut self) -> String {
        let op = *self.rng.pick(&["<", "<=", ">", "==", "!=", "<"]);
        format!("{} {op} {}", self.value(1), self.value(1))
    }

    fn statements(&mut self, count: usize, depth: usize) -> String {
        (0..count).map(|_| self.statement(depth)).collect::<Vec<_>>().join("\n")
    }

    /// A block with a variable of its own, if it has one.
    fn block(&mut self, depth: usize, own: Option<&str>) -> String {
        let outer = self.locals.clone();
        self.locals.extend(own.map(String::from));
        let count = 1 + self.rng.below(2);
        let of = self.statements(count, depth - 1);
        self.locals = outer;
        of
    }

    /// One of the rows of an array, which are slices where they are not as
    /// long as each other.
    fn row(&mut self) -> String {
        match self.rng.below(6) {
            0 | 1 => "q".into(),
            2 => "&[1:u8, 2]".into(),
            4 => "&[3, 4, 5]".into(),
            3 => format!("&[1:u8; {}]", self.known(1)),
            _ => "s".into(),
        }
    }

    fn statement(&mut self, depth: usize) -> String {
        match self.rng.below(if depth > 0 { 23 } else { 17 }) {
            0 | 1 => {
                let (given, x) = (self.value(2), self.name("x"));
                self.locals.push(x.clone());
                format!("let {x} = {given}")
            }
            2 => {
                let (given, bound, x) = (self.value(2), self.known(1), self.name("x"));
                self.locals.push(x.clone());
                format!("let {x}: u32#({bound}) = {given}")
            }
            3 => format!("p[{}] = {}", self.value(1), self.value(1)),
            4 => format!("{} = {}", self.rng.pick(&["v.len", "v.at"]), self.value(1)),
            5 => format!("assert {}", self.condition()),
            6 => {
                let (of, ty) = *self.rng.pick(&[("p", "u32"), ("q", "u8"), ("s", "u8")]);
                let ends = self.rng.below(3);
                let from = if ends == 1 { String::new() } else { self.value(1) };
                let to = if ends == 2 { String::new() } else { self.value(1) };
                format!("let {}: []{ty} = {of}[{from}..{to}]", self.name("x"))
            }
            7 => format!("let {}: [{}]u32 = [{}; {}]", self.name("x"), self.known(1), self.value(1), self.known(1)),
            8 => {
                let (of, ty) = *self.rng.pick(&[("p", "u32"), ("q", "u8"), ("v.of", "u32")]);
                format!("let {}: *[{}]{ty} = {of}", self.name("x"), self.known(1))
            }
            9 => {
                let (given, x) = (self.value(1), self.name("x"));
                self.locals.push(x.clone());
                format!("let {x}: u8 = {given}")
            }
            10 => format!("let {}: u32 = take({} as u32)", self.name("x"), self.value(1)),
            11 => {
                let (a, b, x) = (self.value(1), self.value(1), self.name("x"));
                self.locals.extend([format!("{x}.0"), format!("{x}.1")]);
                format!("let {x} = ({a}, {b})")
            }
            12 => format!("let {}: (u32#({}), u8) = ({}, {})", self.name("x"), self.known(1), self.value(1), self.value(1)),
            13 | 14 => {
                let [a, b, c, d] = [self.row(), self.row(), self.row(), self.row()];
                let nested = self.rng.below(3) == 0;
                let ty = if self.rng.below(3) < 2 { "[]u8".to_string() } else { format!("*[{}]u8", self.known(1)) };
                let (x, held) = (self.name("x"), self.name("x"));
                self.locals.push(format!("{held}[0]{}.len", if nested { "[1]" } else { "" }));
                if !nested {
                    let at = self.known(1);
                    self.locals.extend([format!("{x}[0].len"), format!("{x}[1][{at}]")]);
                }
                let rows = if nested { format!("[[{a}, {b}], [{c}, {d}]]") } else { format!("[{a}, {b}]") };
                format!("let {x} = {rows}\nlet {held}: {}[2]{ty} = {x}", if nested { "[2]" } else { "" })
            }
            15 => {
                let (a, b, x) = (self.value(1), self.value(1), self.name("x"));
                let picked = [self.known(1), self.known(1)].map(|at| format!("{x}[({at}) % 2]"));
                self.locals.extend(picked);
                self.locals.push(format!("{x}[0]"));
                format!("let {x} = [{a} as u32, {b} as u32]")
            }
            16 => {
                let (a, b, at) = (self.row(), self.row(), self.known(1));
                let (from, x) = (format!("[{a}, {b}][({at}) % 2]"), self.name("x"));
                let given = match self.rng.below(5) {
                    0 => format!("{x}: (u32, u8) = [({}, 2), (3, {})][({at}) % 2]", self.element(1), self.element(1)),
                    1 => format!("{x} = {from}"),
                    2 => format!("{x}: *[{}]u8 = {from}", self.known(1)),
                    _ => format!("{x}: []u8 = {from}"),
                };
                self.locals.push(if given.contains("(u32, u8)") { format!("{x}.0") } else { format!("{x}.len") });
                format!("let {given}")
            }
            17 | 18 => format!("if {} {{\n{}\n}}", self.condition(), self.block(depth, None)),
            19 => {
                let (asked, read, x) = (self.known(1), self.known(1), self.name("x"));
                let block = self.block(depth, None);
                format!("let {x}: [2]?[]u8 = [s, none]\nif {x}[({asked}) % 2] != none {{\nlet {x}s: []u8 = {x}[({read}) % 2]\n{block}\n}}")
            }
            20 => {
                let over = match self.rng.below(4) {
                    0 => self.known(1),
                    1 => self.value(1),
                    2 => "p".into(),
                    _ => "q".into(),
                };
                let k = self.name("k");
                format!("for {k} in {over} {{\n{}\n}}", self.block(depth, Some(&k)))
            }
            _ => {
                let (at, k) = (self.value(1), self.name("k"));
                format!("if let {k} = p[{at}] {{\n{}\n}}", self.block(depth, Some(&k)))
            }
        }
    }
}
