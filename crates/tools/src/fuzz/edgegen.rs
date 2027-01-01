//! Writes small functions at the edges of the range proofs, for a build that
//! tests its proofs (`crate::proofs`): a number, what holds it below a
//! length said in one of many ways, right or wrong by one, something that
//! may end what was said, and an index, a range or a narrower type that
//! needs it. Nothing here knows which of them is right: the compiler says
//! which it proves, and each function it takes is called with numbers near
//! the ones it is written with, its claims tested.
//!
//! No other compiler is asked, so this is fast: `fuzz --edges`.

use super::rng::Rng;

const PRELUDE: &str = "memory 1
type Q = (at: u32, end: u32#12, s: []u8)
type Two = (low: u32, high: u32)
enum E { Nil, Near(i: u32#12, n: u32), Far(n: u32, m: u32), Held(p: *[12]u8, n: u32) }
global g: u32 = 3
data held = mut [Nil, Far(40, 50)]
data few = [1:u8, 2, 3, 4]
func put(q: *mut Q, v: u32) -> u32 {
  q.at = v
  return 1
}
";

const PARAMETERS: &str =
    "x: u32, y: u32, r: u32#12, b: u8, h: u16, w: u64, s: []u8, u: []u8, p: *[12]u8, q: *mut Q, e: E, o: ?[]u8, z: ?*[12]u8, c: *mut [4]u32#12";

/// What it is called with by a function that has the same parameters.
const ARGUMENTS: &str = "x, y, r, b, h, w, s, u, p, q, e, o, z, c";

/// The parts that a struct is made of (`Edge::given`): numbers, some with a
/// range of their own, and the others. What is given for those may be held
/// in fewer registers, and two are held in none.
const PARTS: [&str; 12] =
    ["u32", "u32#16", "u32#4", "u32", "[]u8", "[]u8", "?[]u8", "E", "u64", "(s: []u8, i: u32)", "[0]u32", "[0](u32, u8)"];

/// The numbers at which a `u8`, a `u16`, an `i32` and a `u32` end, and those
/// beside them: what is computed with one of them is where a sum wraps, and
/// 12 less than the most is what a number below 12 still fits under.
const WIDE: [u64; 14] = [
    255,
    256,
    257,
    65535,
    65536,
    65537,
    (1 << 31) - 1,
    1 << 31,
    (1 << 31) + 1,
    (1 << 32) - 13,
    (1 << 32) - 12,
    (1 << 32) - 2,
    (1 << 32) - 1,
    1 << 32,
];

struct Edge<'r> {
    rng: &'r mut Rng,
    lines: Vec<String>,
    depth: usize,
    /// The variables that hold a number, which are assigned too
    vars: Vec<String>,
    /// Those that are only read: a loop's
    counters: Vec<String>,
    /// And those of a signed type, which are compared as unsigned numbers
    signed: Vec<String>,
    names: usize,
    /// The types and functions of the program beside `f`
    beside: String,
}

/// A program of one function, `f`.
pub fn program(rng: &mut Rng) -> String {
    let vars = ["x", "y"].map(String::from).to_vec();
    let mut edge =
        Edge { rng, lines: Vec::new(), depth: 1, vars, counters: Vec::new(), signed: Vec::new(), names: 0, beside: String::new() };
    edge.line("let t: u32 = 0");
    // (a program of its own, as most of the others are refused)
    let given = edge.rng.chance(15);
    if given {
        edge.given();
    }
    for _ in 0..if given { 0 } else { 1 + edge.rng.below(2) } {
        if edge.rng.chance(40) {
            edge.other();
        }
        edge.goal(2);
    }
    edge.line("return t");
    format!("{PRELUDE}{}func f({PARAMETERS}) -> u32 {{\n{}\n}}\n", edge.beside, edge.lines.join("\n"))
}

impl Edge<'_> {
    fn line(&mut self, text: &str) {
        self.lines.push(format!("{}{text}", "  ".repeat(self.depth)));
    }

    fn name(&mut self, stem: &str) -> String {
        self.names += 1;
        format!("{stem}{}", self.names)
    }

    fn one<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.rng.below(of.len())]
    }

    fn small(&mut self) -> usize {
        *self.rng.pick(&[0, 1, 1, 2, 3, 4, 7, 8, 11, 12, 13])
    }

    /// A constant that a number is computed with: a small one, or one at
    /// the end of a type.
    fn constant(&mut self) -> u64 {
        if self.rng.chance(25) {
            *self.rng.pick(&WIDE)
        } else {
            self.small() as u64
        }
    }

    /// Something that is written down: a variable, a field, a length.
    fn place(&mut self) -> String {
        let of: Vec<String> = self.vars.iter().chain(&self.counters).cloned().collect();
        match self.rng.below(12) {
            0 => "q.at".into(),
            1 => "s.len".into(),
            2 => "r".into(),
            3 => "q.end".into(),
            4 => self.one(&["b", "b", "h"]).into(),
            5 => "q.s.len".into(),
            6 if !self.signed.is_empty() => format!("({} as u32)", self.rng.pick(&self.signed)),
            _ => self.rng.pick(&of).clone(),
        }
    }

    /// A place in memory is computed with what it holds: in one statement,
    /// or read and then written, which is the same (`Edges::add` holds the
    /// compiler to that for every such statement).
    fn moved(&mut self, place: &str, op: &str, by: &str) {
        if self.rng.chance(60) {
            self.line(&format!("{place} {op}= {by}"));
        } else {
            self.line(&format!("{place} = {place} {op} {by}"));
        }
    }

    /// A number of 32 bits.
    fn number(&mut self, depth: usize) -> String {
        if depth == 0 || self.rng.chance(35) {
            return self.place();
        }
        let a = self.number(depth - 1);
        let (k, c) = (self.small(), self.constant());
        match self.rng.below(16) {
            0 | 1 => format!("({a} + {c})"),
            2 | 3 => format!("({a} - {c})"),
            4 => format!("({c} - {a})"),
            5 => format!("({a} & {c})"),
            6 => format!("({a} % {})", c + 1),
            7 => format!("({a} >> {})", k % 5),
            8 => format!("({a} / {})", c + 1),
            9 => format!("({a} * {c})"),
            10 => format!("min({a}, {c})"),
            11 => {
                let other = self.number(depth - 1);
                format!("({a} {} {other})", self.rng.pick(&["+", "-", "%", "*", "/"]))
            }
            12 => {
                let (cond, other) = (self.said(&a, "12"), self.number(depth - 1));
                format!("(if {cond} {{ {a} }} else {{ {other} }})")
            }
            13 if self.rng.chance(50) => format!("s[{k}..].len"),
            // (one part of what is written for it alone)
            13 => {
                let (other, taken) =
                    (self.small(), self.one(&["((len: K, ptr: few): []u8).len", "Two(high: K, low: N).high", "Two(high: N, low: K).low"]));
                taken.replace('K', &k.to_string()).replace('N', &other.to_string())
            }
            14 => {
                let op = self.one(&["+", "-", "*"]);
                format!("(({a} as i32 {op} {k}) as u32)")
            }
            _ => a,
        }
    }

    /// A comparison that says, or nearly says, that `a` is below `b`.
    fn said(&mut self, a: &str, b: &str) -> String {
        let more = b.parse::<u32>().map_or(format!("{b} + 1"), |n| (n + 1).to_string());
        let less = b.parse::<u32>().map_or(format!("{b} - 1"), |n| n.saturating_sub(1).to_string());
        match self.rng.below(16) {
            0..=3 => format!("{a} < {b}"),
            4 => format!("{b} > {a}"),
            5 => format!("!({a} >= {b})"),
            6 => format!("!({b} <= {a})"),
            7 => format!("{a} <= {less}"),
            8 => format!("{a} <= {b}"),
            9 => format!("{b} >= {a}"),
            10 => format!("!({b} < {a})"),
            11 => format!("!({a} > {b})"),
            12 => format!("{a} != {b}"),
            13 => format!("{a} < {more}"),
            14 => format!("{a} == {less}"),
            _ => format!("{a} + 1 < {more}"),
        }
    }

    /// What is said holds for what comes after, or in what `then` writes.
    fn holds(&mut self, a: &str, b: &str, then: &mut dyn FnMut(&mut Self)) {
        let mut cond = self.said(a, b);
        if self.rng.chance(20) {
            let (c, d) = (self.place(), self.place());
            let other = self.said(&c, &d);
            cond = if self.rng.chance(60) { format!("{cond} && {other}") } else { format!("({cond} || {other})") };
        }
        match self.rng.below(7) {
            0 | 1 => {
                self.line(&format!("return 0 when !({cond})"));
                then(self);
            }
            2 => {
                self.line(&format!("assert {cond}"));
                then(self);
            }
            3 => self.block(&format!("if {cond} {{"), then),
            4 => {
                self.line(&format!("if !({cond}) {{ return 1 }}"));
                then(self);
            }
            5 => self.block(&format!("while {cond} {{"), &mut |edge| {
                then(edge);
                edge.other();
            }),
            _ => {
                self.block(&format!("if !({cond}) {{"), &mut |edge| edge.other());
                self.lines.pop();
                self.block("} else {", then);
            }
        }
    }

    fn block(&mut self, head: &str, body: &mut dyn FnMut(&mut Self)) {
        let seen = (self.vars.len(), self.counters.len(), self.signed.len());
        self.line(head);
        self.depth += 1;
        body(self);
        self.depth -= 1;
        self.line("}");
        self.vars.truncate(seen.0);
        self.counters.truncate(seen.1);
        self.signed.truncate(seen.2);
    }

    /// A slice written as its address and its length, which is any number:
    /// what it is indexed with has to be below that, and is not below the
    /// address. In a variable, in a struct or behind an address: how it is
    /// named, and a name for its length.
    fn made(&mut self) -> (String, String) {
        let (address, name) = (self.one(&["s.ptr", "p.ptr", "(8 as [*]u8)"]), self.name("a"));
        let len = match self.rng.below(3) {
            0 => self.small().to_string(),
            1 => self.rng.pick(&self.vars).clone(),
            _ => self.number(1),
        };
        let pair = if self.rng.chance(50) { format!("(len: {len}, ptr: {address})") } else { format!("({address}, {len})") };
        let of = match self.rng.below(5) {
            0..=2 => {
                self.line(&format!("let {name}: []u8 = {pair}"));
                name
            }
            3 => {
                let (at, end) = (self.number(1), self.small().min(11));
                self.line(&format!("let {name}: Q = ({at}, {end}, {pair})"));
                self.vars.push(format!("{name}.at"));
                format!("{name}.s")
            }
            _ => {
                self.line(&format!("let {name}: *[2][]u8 = &[s, {pair}]"));
                format!("{name}[1]")
            }
        };
        let length = if self.rng.chance(60) { format!("{of}.len") } else { len };
        (length, of)
    }

    /// Something that may end what was said, or say more.
    fn other(&mut self) {
        let var = self.rng.pick(&self.vars).clone();
        match self.rng.below(21) {
            17 | 18 => {
                let (op, k) = (self.one(&["+", "-"]), self.constant());
                // (or a part of a variable, which registers hold)
                let parts: Vec<&String> = self.vars.iter().filter(|var| var.contains('.')).collect();
                let part = (!parts.is_empty() && self.rng.chance(60)).then(|| self.rng.pick(&parts).to_string());
                self.moved(part.as_deref().unwrap_or("q.at"), op, &k.to_string());
            }
            // Two numbers in one variable, one of them said to be anything
            19 | 20 => {
                let (name, known, other) = (self.name("w"), self.small(), self.number(1));
                let (low, high) = if self.rng.chance(50) { (known.to_string(), other) } else { (other, known.to_string()) };
                let pair = if self.rng.chance(60) { format!("(high: {high}, low: {low})") } else { format!("({low}, {high})") };
                self.line(&format!("let {name}: Two = {pair}"));
                self.vars.extend([format!("{name}.low"), format!("{name}.high")]);
            }
            12 => {
                let of = self.one(&["e", "e", "held[1]"]);
                self.assigned(of, &mut |edge, way| edge.variant(way));
            }
            13 => {
                let to = self.one(&["o = none", "z = none", "o = u", "z = p", "o = s"]);
                self.line(to);
            }
            14 => {
                let of = self.one(&["o", "z"]);
                self.assigned(of, &mut |edge, way| edge.leaving("none", way));
            }
            0 | 1 => {
                let value = self.number(1);
                self.line(&format!("{var} = {value}"));
            }
            2 => {
                let (op, k) = (self.one(&["+=", "-="]), self.constant());
                self.line(&format!("{var} {op} {k}"));
            }
            3 => {
                let value = self.number(1);
                self.line(&format!("q.at = {value}"));
            }
            4 => self.line(&format!("t += put(q, {var})")),
            5 if self.rng.chance(50) => self.line("s = u"),
            5 => {
                let (at, end) = (self.number(1), self.small().min(11));
                self.line(&format!("q.* = ({at}, {end}, u)"));
            }
            6 => {
                let (value, name) = (self.number(2), self.name("z"));
                self.line(&format!("let {name}: u32 = {value}"));
                self.vars.push(name);
            }
            7 => {
                let k = self.small();
                self.holds("1", "s.len", &mut |edge| edge.line(&format!("s = s[{}..]", k % 2)));
            }
            8 => {
                let cond = self.said("y", "12");
                self.block(&format!("if {cond} {{"), &mut |edge| edge.other());
            }
            9 => {
                let (name, count) = (self.name("i"), self.number(1));
                self.block(&format!("for {name} in {count} {{"), &mut |edge| {
                    edge.counters.push(name.clone());
                    edge.goal(1);
                    edge.other();
                });
            }
            10 => {
                let (a, b) = (self.place(), self.place());
                self.line(&format!("(x, y) = ({a}, {b})"));
            }
            // A signed variable, given a number of an unsigned type
            11 | 15 => {
                let value = self.number(1);
                let given = format!("{value} as i32");
                let given = self.one(&["b", "r", &given, &given]).to_string();
                if !self.signed.is_empty() && self.rng.chance(30) {
                    let (name, small) = (self.rng.pick(&self.signed).clone(), self.one(&["b", "r"]));
                    self.line(&format!("{name} = {small}"));
                    return;
                }
                let name = self.name("n");
                let ty = if given.len() == 1 { self.one(&["i32", "i16"]) } else { "i32" };
                self.line(&format!("let {name}: {ty} = {given}"));
                self.signed.push(name);
            }
            _ => {
                let name = self.name("i");
                self.block(&format!("for {name} in 2 {{"), &mut |edge| edge.other());
            }
        }
    }

    /// The value, or a way out in its place.
    fn leaving(&mut self, value: &str, way: &str) -> String {
        let cond = self.said("y", "12");
        format!("if {cond} {{ {way} }} else {{ {value} }}")
    }

    /// An assignment of a value that a part of may leave: out of the
    /// function, or of a loop of its own, so that what the place was left
    /// with is read after it.
    fn assigned(&mut self, of: &str, value: &mut dyn FnMut(&mut Self, &str) -> String) {
        if self.rng.chance(70) {
            let to = value(self, "break");
            self.line(&format!("loop {{ {of} = {to}  break }}"));
        } else {
            let to = value(self, "return 2");
            self.line(&format!("{of} = {to}"));
        }
    }

    /// A value of the enum, a field of which may leave.
    fn variant(&mut self, way: &str) -> String {
        let (n, k) = (self.number(1), self.small().min(11).to_string());
        let n = if self.rng.chance(30) { self.leaving(&n, way) } else { n };
        let k = if self.rng.chance(30) { self.leaving(&k, way) } else { k };
        match self.rng.below(5) {
            0 => "Nil".into(),
            1 => format!("Near({k}, {n})"),
            2 => format!("Held({}, {n})", self.one(&["p", "z ?? p"])),
            _ => format!("Far({n}, {n})"),
        }
    }

    /// Something that is taken apart or tested, and a use in the branch
    /// that needs what that says.
    fn taken(&mut self) {
        let (a, b) = (self.name("m"), self.name("m"));
        let of = self.one(&["e", "e", "held[1]"]);
        match self.rng.below(8) {
            0 | 1 => self.block(&format!("if let Near({a}, {b}) = {of} {{"), &mut |edge| {
                edge.vars.push(b.clone());
                edge.counters.push(a.clone());
                edge.other();
                edge.line(&format!("t += p[{a}]"));
                edge.goal(1);
            }),
            2 => self.block(&format!("if let Held({a}, {b}) = {of} {{"), &mut |edge| {
                edge.vars.push(b.clone());
                edge.other();
                edge.holds(&b, "12", &mut |edge| edge.line(&format!("t += {a}[{b}]")));
            }),
            3 => self.block(&format!("if let Far({a}, {b}) = {of} {{"), &mut |edge| {
                edge.vars.extend([a.clone(), b.clone()]);
                edge.goal(1);
            }),
            // (the test says that the index is below the length)
            4 => {
                let (index, of) = (self.number(1), self.one(&["s", "s", "q.s", "p"]));
                self.block(&format!("if let {a} = {of}[{index}] {{"), &mut |edge| {
                    edge.other();
                    edge.line(&format!("t += {a} + {of}[{index}]"));
                });
            }
            5 => {
                let (index, of) = (self.number(1), self.one(&["o", "s[2..]", "o"]));
                self.block(&format!("if let {a} = {of} {{"), &mut |edge| {
                    edge.other();
                    edge.holds(&index, &format!("{a}.len"), &mut |edge| edge.line(&format!("t += {a}[{index}]")));
                });
            }
            6 => {
                let index = self.number(1);
                self.line("return 0 when z == none");
                self.other();
                self.holds(&index, "12", &mut |edge| edge.line(&format!("t += z[{index}]")));
            }
            _ => {
                let index = self.number(1);
                self.block("if o != none {", &mut |edge| {
                    edge.other();
                    edge.holds(&index, "o.len", &mut |edge| edge.line(&format!("t += o[{index}]")));
                });
            }
        }
    }

    /// What a part of a struct is given (`PARTS`): often something with
    /// other registers than the part has, and a number in a range or not. An
    /// address and a length are no slice beside one, so only a literal that
    /// is `alone` has them.
    fn part(&mut self, kind: usize, alone: bool) -> String {
        // (now and then one with a range that is to be found out)
        let n = if self.rng.chance(20) { self.number(1) } else { self.one(&["x", "y", "s.len", "(x + 1)"]).into() };
        let k = self.small();
        match kind {
            1 => match self.rng.below(3) {
                0 => format!("({n} & {})", self.one(&["15", "7", "1"])),
                _ => self.one(&["(w & 15)", "(w & 1)", "(b & 15)", "1"]).into(),
            },
            2 => match self.rng.below(3) {
                0 => format!("({n} & {})", self.one(&["3", "1"])),
                _ => self.one(&["(w & 3)", "(w & 1)", "(b & 3)", "1"]).into(),
            },
            0 | 3 => match self.rng.below(5) {
                0 | 1 => format!("({n} & {})", self.one(&["3", "1", "7"])),
                2 => self.one(&["r", "b", "1", "(w & 1)", "(w & 3)"]).into(),
                _ => n,
            },
            4 | 5 => match self.rng.below(4) {
                0 if alone => format!("(p.ptr, {n})"),
                1 if alone => format!("(len: {k}, ptr: p.ptr)"),
                _ => self.one(&["p", "p", "few", "\"abc\"", "s", "few[..]"]).into(),
            },
            6 => self.one(&["p", "p", "none", "o", "z", "s"]).into(),
            7 => match self.rng.below(3) {
                0 => "Nil".into(),
                1 => format!("Near({}, {n})", k.min(11)),
                _ => format!("Far({n}, {k})"),
            },
            8 => self.one(&["b", "h", "w", "r", "7"]).into(),
            9 => format!("({}, {})", self.one(&["p", "few", "s"]), self.part(0, alone)),
            _ => "[]".into(),
        }
    }

    /// A struct of the parts, in order or by their names in any.
    fn parts(&mut self, kinds: &[usize], alone: bool) -> String {
        let mut parts: Vec<String> = kinds.iter().map(|&kind| self.part(kind, alone)).collect();
        if self.rng.chance(40) {
            parts.iter_mut().enumerate().for_each(|(i, part)| *part = format!("f{i}: {part}"));
            for i in (1..parts.len()).rev() {
                parts.swap(i, self.rng.below(i + 1));
            }
        }
        format!("({})", parts.join(", "))
    }

    /// One such struct, or several of which a condition picks one.
    fn picked(&mut self, kinds: &[usize]) -> String {
        if self.rng.chance(20) {
            return self.parts(kinds, true);
        }
        let (a, b) = (self.parts(kinds, false), self.parts(kinds, false));
        match self.rng.below(4) {
            0 | 1 => format!("if {} {{ {a} }} else {{ {b} }}", self.said("x", "12")),
            2 => format!("if y > 3 {{ {a} }} else {{ if x == 2 {{ {b} }} else {{ {} }} }}", self.parts(kinds, false)),
            _ => format!("if y > 3 {{ {a} }} elif x == 2 {{ {b} }} else {{ {} }}", self.parts(kinds, false)),
        }
    }

    /// A struct whose parts are given something narrower than they are, a
    /// slice an address and a `u64` a `u8`, so that a part has another place
    /// among the registers of what it is given than it has in the struct.
    /// It comes to a variable in one of many ways, and each number of it is
    /// an index.
    fn given(&mut self) {
        // (two numbers at least, and one part that is no number. Those in
        // memory have a range each, which a fallback may widen)
        let way = self.rng.below(10);
        let number = |edge: &mut Self| if (4..=6).contains(&way) { 1 + edge.rng.below(2) } else { edge.rng.below(4) };
        let mut kinds = vec![number(self), number(self)];
        for of in [4..PARTS.len(), 0..PARTS.len()].into_iter().take(1 + self.rng.below(2)) {
            let kind = of.start + self.rng.below(of.len());
            kinds.insert(self.rng.below(kinds.len() + 1), kind);
        }
        let fields: Vec<String> = kinds.iter().enumerate().map(|(i, &kind)| format!("f{i}: {}", PARTS[kind])).collect();
        let mut ty = format!("({})", fields.join(", "));
        if self.rng.chance(50) {
            let name = self.name("T");
            self.beside += &format!("type {name} = {ty}\n");
            ty = name;
        }
        let name = self.name("j");
        let of = match way {
            0 | 1 => {
                let value = self.picked(&kinds);
                self.line(&format!("let {name}: {ty} = {value}"));
                name
            }
            2 => {
                let value = self.picked(&kinds);
                self.line(&format!("let {name}: [2]{ty} = [{value}; 2]"));
                format!("{name}[1]")
            }
            3 => {
                let (a, b) = (self.parts(&kinds, false), self.picked(&kinds));
                self.line(&format!("let {name}: [2]{ty} = [{a}, {b}]"));
                format!("{name}[{}]", self.rng.below(2))
            }
            // (the fallback beside what lies in memory)
            4..=6 => {
                let (a, b, other, rows) = (self.parts(&kinds, false), self.parts(&kinds, false), self.picked(&kinds), self.name("j"));
                self.line(&format!("let {rows}: []{ty} = &[{a}, {b}]"));
                self.line(&format!("let {name} = {rows}[y] ?? ({other})"));
                name
            }
            7 => {
                let (value, n) = (self.picked(&kinds), self.number(1));
                self.line(&format!("let {name}: (s: []u8, n: {ty}, z: u32) = (p, {value}, {n})"));
                format!("{name}.n")
            }
            // (what another function returns is of its parameters alone)
            8 => {
                let own = (std::mem::take(&mut self.vars), std::mem::take(&mut self.counters), std::mem::take(&mut self.signed));
                self.vars = vec!["x".into(), "y".into()];
                let value = self.picked(&kinds);
                (self.vars, self.counters, self.signed) = own;
                self.beside += &format!("func {name}_of({PARAMETERS}) -> {ty} => {value}\n");
                self.line(&format!("let {name} = {name}_of({ARGUMENTS})"));
                name
            }
            _ => {
                let value = self.picked(&kinds);
                let takers: Vec<String> = (0..kinds.len()).map(|i| format!("{name}_{i}")).collect();
                self.line(&format!("let ({}): {ty} = {value}", takers.join(", ")));
                name + "_"
            }
        };
        let field = |i: usize| if of.ends_with('_') { format!("{of}{i}") } else { format!("{of}.f{i}") };
        let numbers = kinds.iter().enumerate().filter_map(|(i, kind)| match kind {
            0..=3 => Some(field(i)),
            9 => Some(format!("{}.i", field(i))),
            _ => None,
        });
        // (one that is tested is never refused)
        for index in numbers.collect::<Vec<String>>() {
            let from = self.one(&["p", "p", "few", "c"]);
            if self.rng.chance(92) {
                let element = self.name("m");
                self.line(&format!("if let {element} = {from}[{index}] {{ t += {element} }}"));
            } else {
                self.line(&format!("t += {from}[{index}]"));
            }
        }
    }

    /// A number as an index or a bound is written: in a signed type too.
    fn used(&mut self, index: &str) -> String {
        match index.strip_prefix('(').and_then(|rest| rest.strip_suffix(" as u32)")) {
            Some(name) if self.signed.iter().any(|signed| signed == name) => name.to_string(),
            _ if self.rng.chance(20) => format!("{index} as i32"),
            _ => index.to_string(),
        }
    }

    /// A number that is said to be in range, and a use that needs it.
    fn goal(&mut self, depth: usize) {
        if self.rng.chance(20) {
            return self.taken();
        }
        // (of two numbers in one variable, one)
        let part = self.vars.iter().rposition(|var| var.ends_with(".low") || var.ends_with(".high"));
        let index = match part.filter(|_| self.rng.chance(50)) {
            Some(high) => self.vars[high - self.rng.below(2)].clone(),
            None => self.number(depth),
        };
        let (length, of) = match self.rng.below(7) {
            0 | 1 => ("12".into(), "p".into()),
            2 | 3 => ("s.len".into(), "s".into()),
            4 => ("q.s.len".into(), "q.s".into()),
            _ => self.made(),
        };
        let (length, of) = (length.as_str(), of.as_str());
        match self.rng.below(15) {
            // A ranged place less a number that is said to be at
            // most what it holds, or and a number that is said to leave it
            // in its range. (A comparison gives what is in memory no range,
            // so only the difference is taken.)
            13 | 14 => {
                let mut place = self.one(&["q.end", "q.end", "c[1]", "c[1]", "", "held"]).to_string();
                // (and a field of a struct that registers hold)
                if place == "held" {
                    let (name, end) = (self.name("h"), self.one(&["q.end", "c[2]", "3"]));
                    self.line(&format!("let {name}: Q = (x, {end}, s)"));
                    place = format!("{name}.end");
                }
                // (an element that a variable picks: the same one each time)
                if place.is_empty() {
                    let name = self.name("k");
                    self.line(&format!("let {name} = y & 3"));
                    place = format!("c[{name}]");
                }
                // (or a number computed there, which has a range of its own)
                let mask = self.rng.chance(25).then(|| *self.rng.pick(&[1u32, 3, 7]));
                let by = match mask {
                    Some(mask) => format!("({} & {mask})", self.place()),
                    None if self.rng.chance(60) => self.small().to_string(),
                    None => self.place(),
                };
                let then = |edge: &mut Self, op: &str| {
                    if edge.rng.chance(30) {
                        edge.other();
                    }
                    edge.moved(&place, op, &by);
                    edge.line(&format!("t += {place}"));
                };
                if self.rng.chance(if mask.is_some() { 30 } else { 85 }) {
                    let least = by.parse::<u32>().map_or(by.clone(), |k| k.saturating_sub(1).to_string());
                    self.holds(&least, &place, &mut |edge| then(edge, "-"));
                } else {
                    let most = match mask.or_else(|| by.parse().ok()) {
                        Some(k) => 12u32.saturating_sub(k).to_string(),
                        None => format!("(12 - {by})"),
                    };
                    self.holds(&place, &most, &mut |edge| then(edge, "+"));
                }
            }
            // A number that is said to be in range, and an index that is
            // that number by a way round: less a constant and as much more,
            // or one off, computed in its own type or in a wider one. It is
            // the same number only where nothing wraps on the way.
            10 | 11 => {
                let place = self.one(&["x", "y", "b", "b", "h", "h", "r", "q.at"]).to_string();
                let k = self.constant();
                let back = match self.rng.below(6) {
                    0 => k + 1,
                    1 => k.saturating_sub(1),
                    _ => k,
                };
                let (there, again) = if self.rng.chance(50) { ("-", "+") } else { ("+", "-") };
                let name = self.name("z");
                let ty = self.one(&[": u32", ": u32", "", ": u64"]);
                let index = match ty {
                    ": u64" => format!("({name} {again} {back}) to u32"),
                    _ => format!("{name} {again} {back}"),
                };
                self.holds(&place, length, &mut |edge| {
                    edge.line(&format!("let {name}{ty} = {place} {there} {k}"));
                    edge.line(&format!("t += {of}[{index}]"));
                });
            }
            // A range that ends at a number and so much more, and an index
            // of it at the number and as much less one, or at its end
            12 => {
                let place = self.one(&["x", "y", "b", "h", "q.at"]).to_string();
                let k = self.constant().max(1);
                let at = if self.rng.chance(70) { k - 1 } else { k };
                let name = self.name("v");
                let end = format!("{place} + {k}");
                self.holds(&format!("({end})"), &format!("({length} + 1)"), &mut |edge| {
                    edge.line(&format!("let {name} = {of}[..{end}]"));
                    edge.line(&format!("t += {name}[{place} + {at}]"));
                });
            }
            // An index of a range of it
            8 | 9 => {
                let (start, end, name) = (self.small().min(3), 6 + self.rng.below(6), self.name("v"));
                self.holds(&end.to_string(), &format!("({length} + 1)"), &mut |edge| {
                    let written = if edge.rng.chance(50) { String::new() } else { end.to_string() };
                    edge.line(&format!("let {name} = {of}[{start}..{written}]"));
                    let own = format!("{name}.len");
                    let near = [(end - start).to_string(), end.to_string(), format!("({length} - {start})")];
                    let near: Vec<&str> = near.iter().map(String::as_str).chain([own.as_str(), own.as_str(), length]).collect();
                    let near = edge.one(&near).to_string();
                    edge.holds(&index, &near, &mut |edge| {
                        let index = edge.used(&index);
                        edge.line(&format!("t += {name}[{index}]"));
                    });
                });
            }
            // An index
            0..=3 => {
                let mut then = |edge: &mut Self| {
                    if edge.rng.chance(35) {
                        edge.other();
                    }
                    let index = edge.used(&index);
                    edge.line(&format!("t += {of}[{index}]"));
                };
                if self.rng.chance(15) {
                    then(self);
                } else {
                    self.holds(&index, length, &mut then);
                }
            }
            // A range
            4 | 5 => {
                let end = if self.rng.chance(50) { length.to_string() } else { self.number(1) };
                let left_out = end == length && self.rng.chance(50);
                let written = if left_out { "" } else { &end };
                let name = self.name("v");
                self.holds(&index, &format!("({end} + 1)"), &mut |edge| {
                    edge.holds(&end, &format!("({length} + 1)"), &mut |edge| {
                        let index = edge.used(&index);
                        edge.line(&format!("let {name} = {of}[{index}..{written}]"));
                        edge.line(&format!("t += {name}.len"));
                        edge.line(&format!("return {name}[0] when {name}.len > 0"));
                    });
                });
            }
            // A narrower type
            _ => {
                let (ty, bound) = *self.rng.pick(&[("u8", "256"), ("u32#12", "12"), ("u16", "65536"), ("i8", "128"), ("u8#200", "200")]);
                let name = self.name("n");
                self.holds(&index, bound, &mut |edge| {
                    edge.line(&format!("let {name}: {ty} = {index}"));
                    edge.line(&format!("t += {name} to u32"));
                });
            }
        }
    }
}
