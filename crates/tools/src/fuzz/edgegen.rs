//! Writes small functions at the edges of the range proofs, for a build that
//! tests its proofs (`crate::proofs`): a number, what holds it below a
//! length said in one of many ways, right or wrong by one, something that
//! may end what was said, and an index, a range or a narrower type that
//! needs it, in the same function or in one declared in it. Nothing here knows which of them is right: the compiler says
//! which it proves, and each function it takes is called with numbers near
//! the ones it is written with, its claims tested.
//!
//! No other compiler is asked, so this is fast: `fuzz --edges`.

use super::rng::Rng;

const PRELUDE: &str = "memory 1
type Q = (at: u32, end: u32#12, s: []u8)
enum E { Nil, Near(i: u32#12, n: u32), Far(n: u32, m: u32), Held(p: *[12]u8, n: u32) }
global g: u32 = 3
data held = mut [Nil, Far(40, 50)]
func put(q: *mut Q, v: u32) -> u32 {
  q.at = v
  return 1
}
func drop(v: u32) {}
";

const PARAMETERS: &str =
    "x: u32, y: u32, r: u32#12, b: u8, h: u16, w: u64, s: []u8, u: []u8, p: *[12]u8, q: *mut Q, e: E, o: ?[]u8, z: ?*[12]u8, c: *mut [4]u32#12";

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
    /// Whether what is written is in a nested function
    nested: bool,
}

/// A program of one function, `f`.
pub fn program(rng: &mut Rng) -> String {
    let vars = ["x", "y"].map(String::from).to_vec();
    let mut edge = Edge { rng, lines: Vec::new(), depth: 1, vars, counters: Vec::new(), signed: Vec::new(), names: 0, nested: false };
    edge.line("let t: u32 = 0");
    for _ in 0..1 + edge.rng.below(2) {
        if edge.rng.chance(40) {
            edge.other();
        }
        match edge.rng.below(20) {
            0..=2 => edge.together(),
            3..=5 => edge.held_sum(),
            6 => edge.later(),
            _ => edge.stands(&mut |edge| edge.goal(2)),
        }
    }
    edge.line("return t");
    format!("{PRELUDE}func f({PARAMETERS}) -> u32 {{\n{}\n}}\n", edge.lines.join("\n"))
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
            13 => format!("s[{k}..].len"),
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

    /// Something is written where it stands, or in a nested function: what
    /// was said before it is then known there too, where nothing that the
    /// function or the rest of its block does ends it.
    fn stands(&mut self, body: &mut dyn FnMut(&mut Self)) {
        if self.rng.chance(8) {
            self.deferred(&mut |edge| edge.stands(body));
            if self.rng.chance(60) {
                self.other();
            }
            return;
        }
        if self.nested || self.rng.chance(85) {
            return body(self);
        }
        let (name, left) = (self.name("g"), self.name("d"));
        self.nested = true;
        self.block(&format!("func {name}({left}: u32) -> u32 {{"), &mut |edge| {
            edge.vars.push(left.clone());
            body(edge);
            if edge.rng.chance(25) {
                edge.other();
            }
            if edge.rng.chance(25) {
                edge.line(&format!("return {name}({left} - 1) when {left} > 0"));
            }
            edge.line("return 0");
        });
        self.nested = false;
        let called = match self.rng.below(4) {
            // (called from one declared beside it)
            0 => {
                let beside = self.name("g");
                self.nested = true;
                self.block(&format!("func {beside}({beside}d: u32) -> u32 {{"), &mut |edge| {
                    if edge.rng.chance(30) {
                        edge.other();
                    }
                    edge.line(&format!("return {name}({beside}d)"));
                });
                self.nested = false;
                beside
            }
            _ => name,
        };
        if self.rng.chance(15) {
            self.line(&format!("defer drop({called}(1))"));
        }
        if self.rng.chance(30) {
            self.other();
        }
        self.line(&format!("t += {called}(1)"));
        if self.rng.chance(20) {
            self.other();
        }
    }

    /// Something is written in the value of a deferred call, which runs
    /// where the block is left: what the rest of the block writes, it reads
    /// as it is then. Nothing leaves such a value, so each way out of the
    /// function is a trap there, but for those of a function nested in it.
    fn deferred(&mut self, body: &mut dyn FnMut(&mut Self)) {
        let from = self.lines.len();
        self.block("defer drop(if y < 9 {", &mut |edge| {
            body(edge);
            edge.line("1");
        });
        self.lines.pop();
        self.line("} else { 0 })");
        let mut nested: Option<String> = None;
        for line in &mut self.lines[from..] {
            let indent = " ".repeat(line.len() - line.trim_start().len());
            if nested.is_some() {
                nested = nested.filter(|end| line != end);
            } else if line.trim_start().starts_with("func ") {
                nested = (!line.ends_with('}')).then(|| format!("{indent}}}"));
            } else if let Some((_, cond)) = line.trim_start().strip_prefix("return ").and_then(|rest| rest.split_once(" when ")) {
                *line = format!("{indent}assert !({cond})");
            } else {
                *line = ["return 0", "return 1", "return 2"].iter().fold(line.clone(), |line, out| line.replace(out, "unreachable"));
            }
        }
    }

    /// An access in the value of a deferred call that is in the value of
    /// another, which is later still: the variable may be written after
    /// either.
    fn later(&mut self) {
        let var = self.rng.pick(&self.vars).clone();
        let (of, len) = if self.rng.chance(50) { ("s", "s.len") } else { ("p", "12") };
        let (within, after) = (self.rng.chance(10), self.rng.chance(40));
        let (op, k) = (self.one(&["+", "-"]), self.constant());
        self.line(&format!("return 0 when !({var} < {len})"));
        self.deferred(&mut |edge| {
            edge.deferred(&mut |edge| edge.line(&format!("t += {of}[{var}]")));
            if within {
                edge.moved(&var, op, &k.to_string());
            }
        });
        if after {
            self.moved(&var, op, &k.to_string());
        }
    }

    /// A nested function that needs what is known of two values where it is
    /// declared: that they are one, or that one is below the other, or the
    /// most and the least of one and a number. Either may be written, by the
    /// function, by one declared beside it or by a statement after it, and
    /// then they are not known to be that.
    fn together(&mut self) {
        let (held, at, name) = (self.name("l"), self.name("x"), self.name("g"));
        let (from, k) = (self.place(), self.small().min(4));
        // (what any nested function of a block writes ends at the first one
        // what was known of it, so what is said after one is another matter)
        if self.rng.chance(40) {
            self.line(&format!("func {name}0() {{}}"));
        }
        self.line(&format!("let {at}: u32 = {from}"));
        // (what one of the two holds, what is said of them, and what an
        // index of what needs in the nested function)
        let (holds, said, of, index, cond) = match self.rng.below(7) {
            0 => ("s.len".into(), None, "s", "i".into(), Some(format!("i < {held}"))),
            1 => (at.clone(), None, "s", at.clone(), Some(format!("{held} < s.len"))),
            2 => ("s.len".into(), Some(format!("{at} < {held}")), "s", at.clone(), None),
            3 => (k.to_string(), Some(format!("{at} < s.len && {at} >= {k}")), "s", format!("{at} - {k}"), None),
            4 => (k.to_string(), Some(format!("{at} + {k} < 12")), "p", format!("{at} + {held}"), None),
            5 => (at.clone(), Some("q.at < 12".into()), "p", "q.at".into(), None),
            _ => (at.clone(), Some(format!("{at} + {held} < 12")), "p", format!("{at} + {held}"), None),
        };
        self.line(&format!("let {held}: u32 = {holds}"));
        if let Some(said) = said {
            self.line(&format!("return 0 when !({said})"));
        }
        let writes = |edge: &mut Self, percent: u32| {
            if edge.rng.chance(percent) {
                let (var, k, other) = (edge.one(&[&held, &held, &at]).to_string(), edge.small(), edge.place());
                let written = match edge.rng.below(8) {
                    0 | 1 => format!("{var} += {k}"),
                    2 => format!("{var} = {k}"),
                    3 => format!("{var} = {other}"),
                    4 => "s = u".into(),
                    5 | 6 => format!("q.at += {k}"),
                    _ => format!("s.len = {}", k.min(1)),
                };
                edge.line(&written);
            }
        };
        self.block(&format!("func {name}(i: u32, d: u32) -> u32 {{"), &mut |edge| {
            writes(edge, 8);
            if let Some(cond) = cond.as_ref().filter(|_| edge.rng.chance(85)) {
                edge.line(&format!("return 0 when !({cond})"));
            }
            if edge.rng.chance(20) {
                edge.line(&format!("t += if d > 0 {{ {name}(i, d - 1) }} else {{ 0 }}"));
            }
            edge.line(&format!("t += {of}[{index}]"));
            writes(edge, 8);
            edge.line("return t");
        });
        let mut called = name.clone();
        if self.rng.chance(25) {
            called = self.name("g");
            self.block(&format!("func {called}(j: u32, n: u32) -> u32 {{"), &mut |edge| {
                writes(edge, 20);
                edge.line(&format!("return {name}(j, n)"));
            });
        }
        let given = [format!("{held} - 1"), held.clone(), at.clone(), "0".into()];
        let call = format!("{called}({}, 1)", self.rng.pick(&given));
        if self.rng.chance(20) {
            self.line(&format!("defer drop({call})"));
        }
        writes(self, 25);
        self.line(&format!("t += {call}"));
        writes(self, 15);
    }

    /// A variable that holds a sum is compared itself, and then used with a
    /// constant: what it holds may have wrapped, and so may what is taken
    /// from it or added to it, and either number may be one less than it
    /// takes. The access is in a nested function too.
    fn held_sum(&mut self) {
        let (held, from, by) = (self.name("m"), self.place(), self.constant());
        let (k, other) = (self.small().min(4), self.place());
        let sum = match self.rng.below(5) {
            0 | 1 => format!("{from} + {by}"),
            2 => format!("{from} - {by}"),
            3 => format!("{from} + {other} - {by}"),
            _ => format!("{from} * 3 + {k}"),
        };
        self.line(&format!("let {held}: u32 = {sum}"));
        // (the same value under another name)
        let asked = if self.rng.chance(25) { format!("({sum})") } else { held.clone() };
        let (of, len) = if self.rng.chance(50) { ("s", "s.len") } else { ("p", "12") };
        let (lost, added) = (self.rng.chance(15), self.rng.chance(40));
        let near = if self.rng.chance(20) { k.saturating_sub(1) } else { k };
        let (bound, limit) =
            if added { (format!("{asked} + {k} <= {len}"), "1000".into()) } else { (format!("{asked} <= {len}"), near.to_string()) };
        let wraps = if added { format!("{asked} > {limit}") } else { format!("{asked} < {limit}") };
        if self.rng.chance(50) {
            self.line(&format!("return 0 when {asked} > {len}"));
        }
        self.line(&format!("return 0 when !({bound})"));
        if !lost {
            self.line(&format!("return 0 when {wraps}"));
        }
        if self.rng.chance(20) {
            self.other();
        }
        let used = if added { held.clone() } else { format!("{held} - {k}") };
        self.stands(&mut |edge| {
            let last = edge.name("l");
            match edge.rng.below(4) {
                0 => {
                    edge.line(&format!("let {last} = {used}"));
                    edge.line(&format!("t += {of}[{last}]"));
                }
                1 if added => edge.line(&format!("t += {of}[{held}..{held} + {k}].len")),
                2 if !added => edge.line(&format!("t += {of}[{used}..{held}].len")),
                _ => edge.line(&format!("t += {of}[{used}]")),
            }
        });
    }

    /// What is said holds for what comes after, or in what `then` writes.
    fn holds(&mut self, a: &str, b: &str, then: &mut dyn FnMut(&mut Self)) {
        let then = &mut |edge: &mut Self| edge.stands(then);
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

    /// Something that may end what was said, or say more.
    fn other(&mut self) {
        let var = self.rng.pick(&self.vars).clone();
        match self.rng.below(19) {
            17 | 18 => {
                let (op, k) = (self.one(&["+", "-"]), self.constant());
                self.moved("q.at", op, &k.to_string());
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
            5 => self.line("s = u"),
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
        let index = self.number(depth);
        let (length, of) = match self.rng.below(5) {
            0 | 1 => ("12", "p"),
            2 | 3 => ("s.len", "s"),
            _ => ("q.s.len", "q.s"),
        };
        // (a variable that holds the length is the length)
        let held = if length != "12" && self.rng.chance(25) { self.name("l") } else { length.to_string() };
        if held != length {
            self.line(&format!("let {held} = {length}"));
        }
        let length = held.as_str();
        match self.rng.below(15) {
            // A ranged place in memory less a number that is said to be at
            // most what it holds, or and a number that is said to leave it
            // in its range. (A comparison gives what is in memory no range,
            // so only the difference is taken.)
            13 | 14 => {
                let mut place = self.one(&["q.end", "q.end", "c[1]", "c[1]", ""]).to_string();
                // (an element that a variable picks: the same one each time)
                if place.is_empty() {
                    let name = self.name("k");
                    self.line(&format!("let {name} = y & 3"));
                    place = format!("c[{name}]");
                }
                let by = if self.rng.chance(60) { self.small().to_string() } else { self.place() };
                let then = |edge: &mut Self, op: &str| {
                    if edge.rng.chance(30) {
                        edge.other();
                    }
                    edge.moved(&place, op, &by);
                    edge.line(&format!("t += {place}"));
                };
                if self.rng.chance(85) {
                    let least = by.parse::<u32>().map_or(by.clone(), |k| k.saturating_sub(1).to_string());
                    self.holds(&least, &place, &mut |edge| then(edge, "-"));
                } else {
                    let most = by.parse::<u32>().map_or(format!("(12 - {by})"), |k| 12u32.saturating_sub(k).to_string());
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
