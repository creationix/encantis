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
global g: u32 = 3
func put(q: *mut Q, v: u32) -> u32 {
  q.at = v
  return 1
}
";

const PARAMETERS: &str = "x: u32, y: u32, r: u32#12, b: u8, w: u64, s: []u8, u: []u8, p: *[12]u8, q: *mut Q";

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
}

/// A program of one function, `f`.
pub fn program(rng: &mut Rng) -> String {
    let vars = ["x", "y"].map(String::from).to_vec();
    let mut edge = Edge { rng, lines: Vec::new(), depth: 1, vars, counters: Vec::new(), signed: Vec::new(), names: 0 };
    edge.line("let t: u32 = 0");
    for _ in 0..1 + edge.rng.below(2) {
        if edge.rng.chance(40) {
            edge.other();
        }
        edge.goal(2);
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

    /// Something that is written down: a variable, a field, a length.
    fn place(&mut self) -> String {
        let of: Vec<String> = self.vars.iter().chain(&self.counters).cloned().collect();
        match self.rng.below(12) {
            0 => "q.at".into(),
            1 => "s.len".into(),
            2 => "r".into(),
            3 => "q.end".into(),
            4 => "b".into(),
            5 => "q.s.len".into(),
            6 if !self.signed.is_empty() => format!("({} as u32)", self.rng.pick(&self.signed)),
            _ => self.rng.pick(&of).clone(),
        }
    }

    /// A number of 32 bits.
    fn number(&mut self, depth: usize) -> String {
        if depth == 0 || self.rng.chance(35) {
            return self.place();
        }
        let a = self.number(depth - 1);
        let k = self.small();
        match self.rng.below(16) {
            0 | 1 => format!("({a} + {k})"),
            2 | 3 => format!("({a} - {k})"),
            4 => format!("({k} - {a})"),
            5 => format!("({a} & {k})"),
            6 => format!("({a} % {})", k + 1),
            7 => format!("({a} >> {})", k % 5),
            8 => format!("({a} / {})", k + 1),
            9 => format!("({a} * {k})"),
            10 => format!("min({a}, {k})"),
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

    /// Something that may end what was said, or say more.
    fn other(&mut self) {
        let var = self.rng.pick(&self.vars).clone();
        match self.rng.below(14) {
            0 | 1 => {
                let value = self.number(1);
                self.line(&format!("{var} = {value}"));
            }
            2 => {
                let (op, k) = (self.one(&["+=", "-="]), self.small());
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
            11 | 12 => {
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
        let index = self.number(depth);
        let (length, of) = match self.rng.below(5) {
            0 | 1 => ("12", "p"),
            2 | 3 => ("s.len", "s"),
            _ => ("q.s.len", "q.s"),
        };
        match self.rng.below(10) {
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
