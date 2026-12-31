//! Writes a program of range proofs from a stream of random numbers
//! (reference, Ranged Integers: Narrowing, How long it lasts): indexes of
//! one array that are compared and then used, with what may end the
//! comparison between the two. What it writes there is what a proof has
//! to see: an assignment, a store through a pointer held in a variable, a
//! struct, a tuple or an array, a loop, a nested function that captures
//! and writes and calls itself, a deferred call, a `let` with a ranged
//! type on one path, a `let` of a tuple or an array whose later part
//! writes what an earlier part read, a literal after `&` with a part
//! that is computed, a repeat that runs no times, the length of a slice
//! that is assigned, a fill of a range or a copy into one, and any of
//! these through a view of the memory as numbers of another type. A slice
//! is read through views too, below the length of a view. A way out of
//! what is around stands in every place one can (`leave`): with a label
//! and without, to each loop and `do` around, out of a branch that a
//! `do` or a loop is in, out of a condition and out of a count, and a
//! trap that no run reaches. A literal in memory has a type or none, and
//! elements that compare, leave, write and read (`element`); a pattern
//! takes a part that a later part writes; a difference, a comparison and
//! the start of a range have a right side that writes the left one
//! (`counted`); and a block that is left early has a deferred call that
//! writes what was read in it. An enum is taken apart by an `if let`, a
//! chain or a `while let` whose branch writes the name it bound or the
//! enum, held in registers or in memory (a field, an element, behind a
//! pointer), with a pointer or an optional in its payload; a brand of a
//! number is read as one, or is an index of a table; an `if let` or a `??`
//! tests an index or a range; and an optional pointer is compared with
//! `none` or bound, and then given `none`.
//!
//! The property is checked directly. Every index is into `buf`, twelve
//! zero bytes that nothing writes, with bytes of 7 before and after it,
//! and nothing in a function traps: no `assert`, no cast to a range, no
//! division. An optional pointer is to `far`, 48 zero bytes, and is read
//! at 40: through `none` that is address 40, where a 7 lies. So every
//! function gives 0 unless it read past `buf` or through `none`, and
//! each test asserts that it gives 0. A program that a compiler accepts
//! and whose test fails read memory that the compiler said it would not:
//! a proof that is not sound.

use super::rng::Rng;

/// The first line of every program written here: what the fuzzer knows
/// such a program by.
pub const MARK: &str = "// every index is into buf, which is zeros: a test fails where a read is past it\n";

const PRELUDE: &str = "data pre = mut [7:u8; 64]
data buf = mut [0:u8; 12]
data big = mut [7:u8; 4096]
type Cursor = (at: u32)
type Holder = (p: *mut Cursor, k: u32)
type P = (a: u32, b: u32)
type L = (p: *[2]u32, k: u32)
type R = (n: u32#12, m: u32)
enum E { No, One(n: u32), Two(a: u32, b: u32#12), Far(a: u32, m: u32) }
type Slot = (e: E, k: u32)
type Id = brand u32
type Ten = brand u32#12
type Cell = (e: E, at: u32)
enum F { Nil, On(p: *mut Cursor, k: u32), Way(way: ?*mut [48]u8) }
type Link = (way: ?*mut [48]u8, k: u32)
data far = mut [0:u8; 48]
data link: *mut Link = mut (far, 3)
data cur: *mut Cursor = mut (at: 3)
data cells = mut [3:u32, 3, 3, 3]
data cell: *mut Cell = mut (One(3), 3)
data list: *mut [2]E = mut [One(3), No]
data held = mut [On(cur, 3)]
global table: *[Ten]u8 = buf as *[Ten]u8
global seen: u32 = 0
func keep(v: u8) { seen += v as u32 }
func both(a: u32, b: u32) -> P => (a, b)
func ten(i: u32#12) -> u8 => buf[i]
func settle(c: *mut Cursor, v: u32) -> u32 {
  c.at = v
  return 0
}
func cut(l: *mut Link) -> u32 {
  l.way = none
  return 0
}
func change(c: *mut Cell, v: u32) -> u32 {
  c.e = One(v)
  c.at = v
  return 0
}
";

/// What is seen in a block: the numbers that can be an index, the
/// variables and the places in memory that can be assigned, the pointers
/// to a literal, and the nested functions that can be called.
#[derive(Default)]
struct Scope {
    sources: Vec<String>,
    vars: Vec<String>,
    places: Vec<String>,
    literals: Vec<String>,
    funcs: Vec<String>,
    /// The enums that can be taken apart and assigned
    enums: Vec<String>,
    /// The optional pointers in variables
    optionals: Vec<String>,
}

/// A loop or a `do` that the statement being written is in.
struct Frame {
    label: Option<String>,
    /// A loop, which `continue` goes to
    loops: bool,
    /// Whether it counts at its head, so that going there ends
    counts: bool,
    /// What it counts in
    counter: Option<String>,
}

struct Gen<'r> {
    rng: &'r mut Rng,
    out: String,
    scopes: Vec<Scope>,
    /// The next number for a name: no name is declared twice
    names: usize,
    /// How many blocks the statement being written is in
    depth: usize,
    /// How many statements may still be written
    left: usize,
    /// The variable that sums up what was read, in the function being written
    total: String,
    /// In a nested function: its name and its parameter
    nested: Option<(String, String)>,
    /// Whether the function has a variable named `unreachable`
    unreachable: bool,
    /// The loops and `do`s around, the innermost last
    frames: Vec<Frame>,
    /// The index that was compared and is still to be read: what is
    /// written between the two is aimed at it, more often than not
    hot: Option<String>,
    /// The names that a pattern bound, each with the enum it is of
    bound: Vec<(String, String)>,
    /// The variables of a brand
    ids: Vec<String>,
}

pub fn program(rng: &mut Rng) -> String {
    let mut gen = Gen {
        rng,
        out: String::new(),
        scopes: Vec::new(),
        names: 0,
        depth: 0,
        left: 0,
        total: String::new(),
        nested: None,
        frames: Vec::new(),
        unreachable: false,
        hot: None,
        bound: Vec::new(),
        ids: Vec::new(),
    };
    gen.module();
    gen.out
}

impl Gen<'_> {
    fn name(&mut self, stem: &str) -> String {
        self.names += 1;
        format!("{stem}{}", self.names)
    }

    fn line(&mut self, text: &str) {
        for line in text.split('\n') {
            for _ in 0..=self.depth {
                self.out.push_str("  ");
            }
            self.out.push_str(line);
            self.out.push('\n');
        }
    }

    fn all(&self, of: fn(&Scope) -> &Vec<String>) -> Vec<String> {
        self.scopes.iter().flat_map(|scope| of(scope).iter().cloned()).collect()
    }

    fn scope(&mut self) -> &mut Scope {
        self.scopes.last_mut().expect("a scope")
    }

    /// A number that can be an index: a variable, a place in memory, a
    /// part of a value in registers, and now and then a sum.
    fn index(&mut self) -> String {
        let sources = self.all(|s| &s.sources);
        let source = self.rng.pick(&sources).clone();
        match self.rng.below(14) {
            0 => format!("{source} + 1"),
            1 => format!("{source} - 1"),
            // (a sum of two)
            2 => format!("{source} + {}", self.rng.pick(&sources)),
            _ => source,
        }
    }

    /// A number that is no index of `buf`, or another number of the program.
    fn large(&mut self) -> String {
        match self.rng.below(9) {
            0 => "40".to_string(),
            1 => "2000".to_string(),
            2 => "13".to_string(),
            3 => "12".to_string(),
            // (and numbers that are indexes of `buf`)
            4 => "11".to_string(),
            5 => "3".to_string(),
            _ => {
                let sources = self.all(|s| &s.sources);
                self.rng.pick(&sources).clone()
            }
        }
    }

    /// Something that holds in some runs, or in some passes of a loop.
    fn sometimes(&mut self) -> String {
        let counters: Vec<String> = self.frames.iter().filter_map(|frame| frame.counter.clone()).collect();
        match self.rng.below(5) {
            0 | 1 if !counters.is_empty() => {
                let how = self.rng.below(2) + 1;
                format!("{} == {how}", self.rng.pick(&counters))
            }
            2 => "d < 2".to_string(),
            _ => "c".to_string(),
        }
    }

    /// A write of the index that is being proven, or of another place.
    fn hit(&mut self) {
        let memory = self.rng.chance(50);
        let text = self.aimed().unwrap_or_else(|| format!("{} = {}", self.target(memory), self.large()));
        self.line(&text);
    }

    /// Ways through branches, loops and `do`s, with ways out of each of
    /// them, and somewhere on the way a write of the index that is being
    /// proven. What is proven where they end depends on where each goes.
    fn ways(&mut self, deep: u32) {
        // (first a branch: what is written in the open is written for sure)
        let (steps, open) = if deep == 0 { (1, 1) } else { (self.rng.range(1, 2), 1) };
        for _ in 0..steps {
            let labelled = self.frames.iter().any(|frame| frame.label.is_some());
            let past = if labelled && deep < 2 { 4 } else { 0 };
            match self.rng.weighted(&[open, if deep < 2 { 5 } else { 0 }, if deep < 3 { 5 } else { 0 }, if deep > 0 { 5 } else { 0 }, past])
            {
                0 => self.hit(),
                1 => self.looped(false, |gen| gen.ways(deep + 1)),
                2 => {
                    let cond = self.sometimes();
                    self.line(&format!("if {cond} {{"));
                    self.depth += 1;
                    self.scopes.push(Scope::default());
                    if self.rng.chance(75) {
                        self.hit();
                    }
                    self.ways(deep + 1);
                    self.scopes.pop();
                    self.depth -= 1;
                    self.line("}");
                }
                4 => self.past_a_loop(),
                _ => {
                    let (way, cond) = (self.leave(), self.sometimes());
                    self.line(&format!("{way} when {cond}"));
                }
            }
        }
        // (a variable of that name is a value, and leaves nothing)
        if self.unreachable && self.rng.chance(30) {
            self.line("unreachable");
        } else {
            self.leaves(if deep == 0 { 0 } else { 70 });
        }
    }

    /// A branch that is left at its end, and before that, after a write in
    /// a loop of its own, by a label past that loop: what is written goes
    /// on where the label says, and not where the branch ends.
    fn past_a_loop(&mut self) {
        let labels: Vec<(String, bool)> = self.frames.iter().filter_map(|frame| Some((frame.label.clone()?, frame.loops))).collect();
        let (label, loops) = self.rng.pick(&labels).clone();
        let way = format!("{} {label}", if loops && self.rng.chance(60) { "continue" } else { "break" });
        let conds = [self.sometimes(), self.sometimes()];
        self.line(&format!("if {} {{", conds[0]));
        self.depth += 1;
        self.scopes.push(Scope::default());
        self.looped(false, |gen| {
            gen.line(&format!("if {} {{", conds[1]));
            gen.depth += 1;
            gen.hit();
            if gen.rng.chance(50) {
                let cond = gen.sometimes();
                gen.line(&format!("{way} when {cond}"));
                gen.leaves(100);
            } else {
                gen.line(&way);
            }
            gen.depth -= 1;
            gen.line("}");
        });
        self.leaves(100);
        self.scopes.pop();
        self.depth -= 1;
        self.line("}");
    }

    /// A way out of what is around the statement being written.
    fn leave(&mut self) -> String {
        let loops = self.frames.iter().rev().find(|frame| frame.loops).is_some_and(|frame| frame.counts);
        let labels: Vec<(String, bool)> = self.frames.iter().filter_map(|frame| Some((frame.label.clone()?, frame.loops))).collect();
        let weights = [6, if self.frames.is_empty() { 0 } else { 5 }, if loops { 3 } else { 0 }, if labels.is_empty() { 0 } else { 8 }];
        match self.rng.weighted(&weights) {
            0 => format!("return {}", self.total),
            1 => "break".to_string(),
            2 => "continue".to_string(),
            _ => {
                let (label, loops) = self.rng.pick(&labels).clone();
                let word = if loops && self.rng.chance(50) { "continue" } else { "break" };
                format!("{word} {label}")
            }
        }
    }

    /// A number that is 8 at most, by what its variable was given.
    fn tame(&mut self, place: &str) -> String {
        format!("{place} = {}", self.rng.pick(&["k", "k", "8"]))
    }

    /// The value `last` after what is aimed at the index being proven has
    /// run, or something else: in a branch, in both, or in a branch that
    /// the others leave by.
    fn after_effect(&mut self, last: &str, may_leave: bool) -> String {
        let attack = match self.aimed() {
            Some(text) => text,
            None => {
                let memory = self.rng.chance(50);
                let (place, to) = (self.target(memory), self.large());
                format!("{place} = {to}")
            }
        };
        // (a digit first on its line goes with an index that ends the line
        // before it, for the TypeScript compiler)
        let last = match last.strip_suffix(":u32") {
            Some(n) => format!("d - d + {n}"),
            None => last.to_string(),
        };
        match self.rng.below(if may_leave { 6 } else { 2 }) {
            0 => format!("(if c {{ {attack}\n  {last} }} else {{ {last} }})"),
            1 => format!("(if c {{ {attack}\n  {last} }} else {{ {attack}\n  {last} }})"),
            2 => format!("(if d < 9 {{ {attack}\n  {last} }} else {{ {} }})", self.leave()),
            // (the write is on the way out)
            3 => format!("(if c {{ {attack}\n  {} }} else {{ {last} }})", self.leave()),
            4 => {
                let way = if self.rng.chance(50) { "break".to_string() } else { self.leave_from_do() };
                format!("(if c {{ do {{ {attack}\n  {way} }}\n  {} }} else {{ {last} }})", self.leave())
            }
            _ => format!("(if d > 9 {{ {attack}\n  {} }} else {{ {last} }})", self.rng.pick(&["unreachable", "assert false"])),
        }
    }

    /// A way out from inside a `do` that is written in one line.
    fn leave_from_do(&mut self) -> String {
        self.frames.push(Frame { label: None, loops: false, counts: false, counter: None });
        let way = self.leave();
        self.frames.pop();
        way
    }

    /// A small number whose computing may write what the number beside it
    /// was read from: the length of a range of `buf`, which is a sum.
    fn counted(&mut self) -> String {
        let of = if self.rng.chance(75) { self.after_effect("buf", true) } else { "buf".to_string() };
        format!("{of}[..{}].len", self.rng.pick(&["1", "3", "k", "12"]))
    }

    /// An element of a literal: a number of 32 bits that compares, leaves,
    /// writes or reads.
    fn element(&mut self) -> String {
        let hot = self.hot.clone();
        match (self.rng.below(8), hot) {
            (7, Some(hot)) => {
                let last = self.after_effect("0:u32", true);
                format!("(if buf[{hot}] > 0 {{ seen += 1\n  1:u32 }} else {{ {last} }})")
            }
            (0 | 1, Some(hot)) => {
                let way = self.leave();
                format!("(if {hot} < 12 {{ 1:u32 }} else {{ {way} }})")
            }
            (2 | 3, Some(hot)) => format!("(if buf[{hot}] > 0 {{ seen += 1\n  1:u32 }} else {{ 0:u32 }})"),
            (4, _) => self.after_effect("0:u32", true),
            (5, Some(hot)) => format!("{hot} & 7"),
            (6, _) => "3:u32".to_string(),
            _ => self.index(),
        }
    }

    /// A literal of numbers, in memory and in registers, with a type
    /// written and without one: each part is computed after the ones
    /// before it, and a repeat computes its element again and again.
    fn literal(&mut self) {
        let name = self.name("l");
        let (a, b) = (self.element(), self.element());
        let n = self.rng.below(4);
        // (one that is computed no times may leave whichever way it goes:
        // what comes after the repeat is reached all the same)
        let each = if n == 0 && self.rng.chance(50) {
            let (test, one, other) = (self.element(), self.leave(), self.leave());
            format!("(if {test} > 0 {{ {one} }} else {{ {other} }})")
        } else {
            a.clone()
        };
        let text = match self.rng.weighted(&[2, 2, 2, 3, 3, 3, 2, 2, 2, 2, 1, 2]) {
            0 => format!("let {name}: *[2]u32 = &[{a}, {b}]"),
            1 => format!("let {name}: *(u32, u32) = &({a}, {b})"),
            2 => format!("let {name} = &[{a}, {b}]"),
            3 => format!("let {name}: *[{n}]u32 = &[{each}; {n}]"),
            4 => format!("let {name}: []u32 = &[{each}; {n}]"),
            5 => format!("let {name}: [{n}]u32 = [{each}; {n}]"),
            6 => format!("let {name}: *[2]P = &[({a}, 1), both({b}, 1)]"),
            7 => format!("let {name}: *[2]P = &[both({a}, 1), (1, {b})]"),
            8 => format!("let {name} = L(&[{a}, {b}], 5)"),
            9 => format!("let {name}: P = (b: {a}, a: {b})"),
            // (a cell that is read through the address its last pass gave)
            10 => {
                let q = self.name("r");
                format!(
                    "let {q}: *(u32, u32, u32) = &(3:u32, 3:u32, 3:u32)\nfor {q}i in 3 {{\n  {q} = &((if {q}.1 < 12 {{ 1:u32 }} else {{ break }}), (if {q}i > 0 {{ 40:u32 }} else {{ 3:u32 }}), (if buf[{q}.1] > 0 {{ seen += 1\n  1:u32 }} else {{ 0:u32 }}))\n}}"
                )
            }
            _ => format!("let {name} = [{a}, {b}]"),
        };
        self.line(&text);
    }

    /// A loop of any kind, or a `do`, around what `inner` writes. Its head
    /// may write what the index reads, and leave.
    fn looped(&mut self, only_loops: bool, inner: impl FnOnce(&mut Self)) {
        let kind = self.rng.weighted(&[2, 1, 4, if only_loops { 0 } else { 2 }]);
        let busy = self.rng.chance(30);
        let name = self.name("w");
        let mut first = Vec::new();
        let label = (kind >= 2 && self.rng.chance(75)).then(|| self.name("out"));
        let labelled = label.clone().map_or(String::new(), |label| format!(" {label}"));
        if kind != 3 {
            self.line(&format!("let {name}: u32 = 0"));
        }
        // (a `for` whose count is computed again has nothing that counts)
        let counter = matches!(kind, 1 | 2).then(|| name.clone());
        self.frames.push(Frame { label, loops: kind != 3, counts: kind != 0, counter });
        let mut sources = Vec::new();
        let open = match kind {
            0 => {
                let i = self.name("i");
                sources.push(i.clone());
                let count = match self.rng.below(4) {
                    0 if busy => {
                        // (the count is computed again, once or twice)
                        let attack = self.after_effect("0:u32", true);
                        format!("(if {name} < 2 && c {{ {name} += 1\n  let _ = {attack}\n  continue }} else {{ 2:u32 }})")
                    }
                    _ if busy => self.after_effect("2:u32", true),
                    _ => "2".to_string(),
                };
                format!("for {i} in {count}")
            }
            1 => {
                first.push(format!("{name} += 1"));
                match self.rng.below(3) {
                    0 if busy => {
                        let attack = self.after_effect("true", true);
                        format!("while {name} < 2 && (if c {{ {name} += 1\n  {attack} }} else {{ true }})")
                    }
                    _ if busy => {
                        let attack = self.after_effect("0:u32", false);
                        format!("while {name} < 3 && (if c {{ {name} += 1\n  let _ = {attack}\n  {} }} else {{ true }})", self.leave())
                    }
                    _ => format!("while {name} < 2"),
                }
            }
            2 => {
                first.push(format!("{name} += 1\nbreak when {name} > 2"));
                format!("loop{labelled}")
            }
            _ => format!("do{labelled}"),
        };
        if let Some(frame) = self.frames.last_mut() {
            frame.counts = frame.loops;
        }
        self.line(&format!("{open} {{"));
        self.depth += 1;
        self.scopes.push(Scope { sources, ..Scope::default() });
        for line in first {
            self.line(&line);
        }
        inner(self);
        self.scopes.pop();
        self.depth -= 1;
        self.line("}");
        self.frames.pop();
    }

    /// A loop that is written by hand: `counts` where a pass that goes on to
    /// the next one ends all the same.
    fn enters_loop(&mut self, counts: bool) {
        self.frames.push(Frame { label: None, loops: true, counts, counter: None });
    }

    /// The last statement of a block that is left early, now and then.
    fn leaves(&mut self, percent: u32) {
        if self.rng.chance(percent) {
            let way = self.leave();
            self.line(&way);
        }
    }

    /// A statement that changes what an index is: an assignment to the
    /// variable it reads, or a store to the place in memory it reads,
    /// through any of the addresses that reach the place. None for an
    /// index that nothing can change.
    fn attack(&mut self, index: &str) -> Option<String> {
        // (the place an index reads: `x + 1` reads `x`)
        let place = index.split(' ').next().unwrap_or(index).to_string();
        let to = *self.rng.pick(&["40", "2000", "13", "12"]);
        let vars = self.all(|s| &s.vars);
        // (a name that a pattern bound holds the field as it was, whatever
        // the enum is assigned)
        let of = self.bound.iter().find(|(name, _)| *name == place).map(|(_, of)| of.clone());
        if let Some(of) = of.filter(|_| self.rng.chance(35)) {
            return Some(format!("{of} = One({to})"));
        }
        // (`(id as u32)` reads `id`)
        if let Some(id) = place.strip_prefix('(').filter(|id| self.ids.iter().any(|known| known == id)) {
            return Some(match self.rng.below(3) {
                0 => format!("{id} = ({id} as u32 + 1) as Id"),
                _ => format!("{id} = {to}"),
            });
        }
        if place == "l.way" {
            return Some(self.rng.pick(&["l.way = none", "keep(cut(l) as u8)", "l.way = if c { none } else { far }"]).to_string());
        }
        if self.all(|s| &s.optionals).contains(&place) {
            return Some(match self.rng.below(4) {
                0 => format!("{place} = l.way"),
                1 => format!("{place} = if c {{ none }} else {{ far }}"),
                _ => format!("{place} = none"),
            });
        }
        // (what a write gives may be known, and what it took is not)
        if vars.contains(&place) && self.rng.chance(20) {
            return Some(self.tame(&place));
        }
        if place.ends_with(".at") {
            // (every address the functions are given is of the one cursor)
            let through = *self.rng.pick(&["q.at", "h.p.at", "tp.0.at", "ps[1].at", "ps[0].at"]);
            Some(match self.rng.below(11) {
                0 => format!("keep(settle(q, {to}) as u8)"),
                // (the place seen as numbers of another type: all are of
                // the pointer's own memory)
                8 => format!("{}.i32[0] = {to}", through.trim_end_matches(".at")),
                9 => format!("{}.u8[..] = 1", through.trim_end_matches(".at")),
                10 => format!("{}.u16[{}] = {to}", through.trim_end_matches(".at"), self.rng.below(2)),
                1 => format!("{through} += 1"),
                // (a range of one element, which is a store too)
                2 | 3 => {
                    let (name, bounds) = (self.name("w"), self.rng.pick(&["..1", "0..1", "..d - d + 1"]).to_string());
                    let from = *self.rng.pick(&["", "&[", "["]);
                    let to = if from.is_empty() { to.to_string() } else { format!("{from}{to}:u32]") };
                    format!("let {name} = q as [*]mut u32\n{name}[{bounds}] = {to}")
                }
                _ => format!("{through} = {to}"),
            })
        } else if place == "cs[1]" {
            Some(match self.rng.below(10) {
                0 => format!("cs[..] = {to}"),
                6 => format!("cs.u8[{}] = 40", 4 + self.rng.below(4)),
                7 => "cs.u64[0] = 0x2800000003".to_string(),
                8 => format!("cs.i16[2..{}] = {to}", 3 + self.rng.below(6)),
                9 => "cs.u64[..1] = [0x2800000003]".to_string(),
                1 => format!("cs[1..2] = {to}"),
                2 => format!("cs[..2] = [3, {to}]"),
                3 => format!("cs[..2] = &[3:u32, {to}]"),
                _ => format!("cs[1] = {to}"),
            })
        } else if place == "w.at" {
            Some(match self.rng.below(3) {
                0 => format!("keep(change(w, {to}) as u8)"),
                1 => format!("w.* = (One({to}), {to})"),
                _ => format!("w.at = {to}"),
            })
        } else if vars.contains(&place) {
            Some(match self.rng.below(3) {
                0 => format!("{place} += 1"),
                _ => format!("{place} = {to}"),
            })
        } else {
            None
        }
    }

    /// What is aimed at the index being proven, six times in ten.
    fn aimed(&mut self) -> Option<String> {
        let hot = self.hot.clone().filter(|_| self.rng.chance(60))?;
        self.attack(&hot)
    }

    /// A variable that can be assigned, or a place in memory.
    fn target(&mut self, memory: bool) -> String {
        let all = if memory { self.all(|s| &s.places) } else { self.all(|s| &s.vars) };
        self.rng.pick(&all).clone()
    }

    /// A number of 32 bits whose computing writes something. (Its value
    /// starts with a name: the TypeScript compiler reads `.0` and a number
    /// on the next line as one number.)
    fn effect(&mut self) -> String {
        let funcs = self.all(|s| &s.funcs);
        if let Some(text) = self.aimed() {
            return format!("(if c {{ {text}\n  d - d }} else {{ 0:u32 }})");
        }
        match self.rng.below(10) {
            6 | 7 => self.after_effect("0:u32", true),
            0 => {
                let (var, to) = (self.target(false), self.large());
                format!("(if c {{ {var} = {to}\n  d - d }} else {{ 0:u32 }})")
            }
            5 => {
                let (of, name, to) = (self.enumerated(), self.name("n"), self.variant());
                format!("(if let One({name}) = {of} {{ {of} = {to}\n  {name} }} else {{ 0:u32 }})")
            }
            1 => {
                let (place, to) = (self.target(true), self.large());
                format!("(if c {{ {place} = {to}\n  d - d }} else {{ 0:u32 }})")
            }
            2 => format!("settle(q, {})", self.large()),
            3 | 4 if !funcs.is_empty() => format!("{}(0) as u32", self.rng.pick(&funcs)),
            _ => "0:u32".to_string(),
        }
    }

    /// An enum: a variable or a field of one.
    fn enumerated(&mut self) -> String {
        let all = self.all(|s| &s.enums);
        self.rng.pick(&all).clone()
    }

    /// A value of the enum.
    fn variant(&mut self) -> String {
        match self.rng.below(9) {
            0 => "No".to_string(),
            1 => format!("One({})", self.large()),
            2 => format!("Two({}, 3)", self.index()),
            3 => format!("Two({}, {} % 12)", self.large(), self.index()),
            // (what lies where an index of another variant does)
            4 => format!("Far({}, {})", self.index(), self.large()),
            // (a field that may leave, before one is written)
            5 => format!("Two({}, 5)", self.after_effect("3:u32", true)),
            _ => format!("One({})", self.index()),
        }
    }

    /// The branch that a pattern on the enum `of` binds names for: the
    /// names are numbers of it, and what is written in it is aimed at them
    /// as at any other. `last`: the last statement of the branch.
    fn taken_apart(&mut self, open: &str, of: &str, two: bool, last: Option<&str>) {
        let first = self.name("n");
        let mut scope = Scope { sources: vec![first.clone(); 3], vars: vec![first.clone(); 2], ..Scope::default() };
        let pattern = if two {
            let second = self.name("n");
            // (its type says that it is an index, and it can be no other)
            scope.sources.push(second.clone());
            format!("Two({first}, {second})")
        } else {
            format!("One({first})")
        };
        self.bound.push((first, of.to_string()));
        self.scopes.push(scope);
        let statements = self.rng.range(1, 3) as usize;
        self.block(&format!("{open} {pattern} = {of}"), statements, last);
        self.scopes.pop();
    }

    /// An enum in memory whose payload holds a pointer or an optional,
    /// taken apart: what the names are bound to is held in registers, and
    /// what the pointer points to is not.
    fn payload_of_addresses(&mut self) {
        let total = self.total.clone();
        let of = "f.*";
        let to = ["Nil", "On(q, 40)", "Way(none)", "Way(far)", "On(q, x)"][self.rng.below(5)];
        if self.rng.chance(50) {
            let (p, k) = (self.name("p"), self.name("k"));
            // (the pointer is of the one cursor)
            let index = if self.rng.chance(60) { format!("{p}.at") } else { k.clone() };
            let around = self.hot.replace(if index == k { k.clone() } else { "q.at".to_string() });
            self.line(&format!("if let On({p}, {k}) = {of} {{"));
            self.depth += 1;
            self.scopes.push(Scope {
                sources: vec![format!("{p}.at"), k.clone()],
                vars: vec![k.clone(); 2],
                places: vec![format!("{p}.at")],
                ..Scope::default()
            });
            self.bound.push((k, of.to_string()));
            self.line(&format!("return {total} when {index} >= 12"));
            if self.rng.chance(40) {
                self.line(&format!("{of} = {to}"));
            }
            self.between();
            self.read(&index);
            self.hot = around;
        } else {
            let way = self.name("o");
            let around = self.hot.replace(way.clone());
            self.line(&format!("if let Way({way}) = {of} {{"));
            self.depth += 1;
            self.scopes.push(Scope { optionals: vec![way.clone(); 2], ..Scope::default() });
            self.line(&format!("return {total} when {way} == none"));
            if self.rng.chance(40) {
                self.line(&format!("{of} = {to}"));
            }
            self.between();
            self.line(&format!("{total} += {way}[40]"));
            self.hot = around;
        }
        self.scopes.pop();
        self.depth -= 1;
        self.line("}");
        if self.rng.chance(20) {
            self.otherwise();
        }
    }

    /// What is written next is written on the line of the last brace.
    fn after_brace(&mut self) {
        let closed = self.out.trim_end().len();
        self.out.truncate(closed);
        self.out.push(' ');
    }

    /// A read of `buf` at an index.
    fn read(&mut self, index: &str) {
        let total = self.total.clone();
        let text = match self.rng.below(8) {
            0 if self.rng.chance(30) => format!("if buf.i8[{index}] != 0 {{ {total} += 7 }}"),
            0 => format!("{total} += ten({index})"),
            1 => format!("keep(buf[{index}])"),
            2 => format!("defer keep(buf[{index}])"),
            3 => {
                let name = self.name("u");
                format!("let {name} = buf[{index}]\n{total} += {name}")
            }
            _ => format!("{total} += buf[{index}]"),
        };
        self.line(&text);
    }

    /// Statements between a comparison and the read it is for.
    fn between(&mut self) {
        if self.rng.chance(35) {
            return self.ways(0);
        }
        for _ in 0..self.rng.weighted(&[5, 4, 2]) {
            self.statement();
        }
    }

    /// `{ ... }` after what is written already.
    fn block(&mut self, open: &str, statements: usize, last: Option<&str>) {
        self.line(&format!("{open} {{"));
        self.depth += 1;
        self.scopes.push(Scope::default());
        for _ in 0..statements {
            self.statement();
        }
        if let Some(last) = last {
            self.line(last);
        }
        self.scopes.pop();
        self.depth -= 1;
        self.line("}");
    }

    /// A literal whose elements compare, write or read an index that may
    /// be compared before it and read after it.
    fn compared_in_literal(&mut self) {
        let index = self.hot.clone().unwrap_or_else(|| self.index());
        let around = self.hot.replace(index.clone());
        if self.rng.chance(50) {
            let guard = format!("return {} when {index} >= 12", self.total);
            self.line(&guard);
        }
        self.literal();
        if self.rng.chance(50) {
            self.read(&index);
        }
        self.hot = around;
    }

    /// An index that is compared, what may come between, and its read:
    /// in the shapes in which code runs that is not next in the text.
    fn compared(&mut self) {
        let index = self.index();
        let total = self.total.clone();
        let top = self.depth == 0 && self.nested.is_none();
        let shape = self.rng.weighted(&[
            6,                                          // 0: in an if
            3,                                          // 1: below a length
            3,                                          // 2: a let with a ranged type
            8,                                          // 3: after a return
            5,                                          // 4: read in a loop, written after the read
            4,                                          // 5: read by a deferred call
            if top { 5 } else { 0 },                    // 6: read by a nested function
            if top { 5 } else { 0 },                    // 7: written by a nested function
            if self.nested.is_some() { 14 } else { 0 }, // 8: across a call of itself
            5,                                          // 9: under another name
            2,                                          // 10: a ranged let on one path
            8,                                          // 11: a variable that was given what was compared
            5,                                          // 12: compared with a variable that was given a number
            4,                                          // 13: read in a block that a deferred call is left by
            4,                                          // 14: beside a number that writes it
            4,                                          // 15: taken by a pattern
            24,                                         // 16: read in a loop, with ways through the rest of its body
            8,                                          // 17: below the length of a view of a slice
        ]);
        let around = self.hot.replace(index.clone());
        match shape {
            0 => {
                self.line(&format!("if {index} < 12 {{"));
                self.depth += 1;
                self.scopes.push(Scope::default());
                self.between();
                self.read(&index);
                self.scopes.pop();
                self.depth -= 1;
                self.line("}");
            }
            1 => {
                // (below the length of a slice that is no longer than `buf`)
                self.line(&format!("return {total} when s.len > 12"));
                self.line(&format!("return {total} when {index} >= s.len"));
                self.between();
                self.read(&index);
            }
            2 => {
                let name = self.name("m");
                self.line(&format!("return {total} when {index} >= 12"));
                self.line(&format!("let {name}: u32#12 = {index}"));
                self.between();
                let read = if self.rng.chance(50) { name.clone() } else { index.clone() };
                self.read(&read);
                self.scope().sources.push(name);
            }
            4 => {
                self.line(&format!("return {total} when {index} >= 12"));
                self.looped(true, |gen| {
                    gen.read(&index);
                    gen.between();
                });
            }
            16 => {
                self.line(&format!("return {total} when {index} >= 12"));
                self.looped(true, |gen| {
                    gen.read(&index);
                    gen.ways(0);
                });
                if self.rng.chance(30) {
                    self.read(&index);
                }
            }
            17 => {
                let ty = *self.rng.pick(&["u16", "u16", "i16", "u32", "u8", "i8", "u64"]);
                let (of, len) = (self.name("s"), 1 + self.rng.below(12));
                // (what is read of 7s is none of them 0)
                let read = |slice: &str| format!("if {slice}[{index}] != 0 {{ seen += 1 }}");
                match self.rng.below(5) {
                    0 => {
                        self.line(&format!("return {total} when s.len > 12"));
                        self.line(&format!("return {total} when {index} >= s.{ty}.len"));
                        self.between();
                        self.line(&read(&format!("s.{ty}")));
                    }
                    // (its length, or all of it, is another when it is read)
                    1 | 2 => {
                        let longer = *self.rng.pick(&["big[..]", "big[..40]"]);
                        self.line(&format!("let {of}: []u8 = {longer}\nlet {of}v = {of}.{ty}"));
                        let below = if self.rng.chance(50) { format!("{of}.{ty}") } else { format!("{of}v") };
                        self.line(&format!("return {total} when {index} >= {below}.len"));
                        let held = format!("{of} = buf[..{len}]");
                        let once = match self.rng.below(3) {
                            0 => held,
                            // (where that did not run, nothing is read)
                            1 => format!("if c {{ {held} }}\nreturn {total} when {of}.len != {len}"),
                            _ => format!("for {of}i in 2 {{ if {of}i == d {{ {held} }} }}\nreturn {total} when {of}.len != {len}"),
                        };
                        self.line(&once);
                        self.between();
                        self.line(&read(&format!("{of}.{ty}")));
                    }
                    // (a view of what another view was measured by)
                    3 => {
                        let other = *self.rng.pick(&["u16", "u8", "u32"]);
                        self.line(&format!("let {of}: []u8 = buf[..{len}]\nlet {of}v = {of}.{ty}"));
                        self.line(&format!("return {total} when {index} >= {of}.{other}.len"));
                        self.between();
                        self.line(&read(&format!("{of}v")));
                    }
                    _ => {
                        self.line(&format!("let {of} = buf[..{len}].{ty}"));
                        self.line(&format!("return {total} when {index} >= {of}.len"));
                        self.between();
                        self.line(&read(&of));
                    }
                }
            }
            13 => {
                // (what it held is given to another variable before the
                // deferred call writes it, and compared by that name)
                let held = self.name("m");
                self.line(&format!("let {held}: u32 = 0"));
                let attack = self.after_effect("1:u32", false);
                self.line(&format!("do {{\n  defer min(1:u32, {attack})\n  {held} = {index}"));
                self.frames.push(Frame { label: None, loops: false, counts: false, counter: None });
                self.leaves(70);
                self.frames.pop();
                self.line("}");
                self.line(&format!("return {total} when {held} >= 12"));
                self.read(&index);
            }
            14 => {
                let count = self.counted();
                match self.rng.weighted(&[2, 5, 5, 1]) {
                    0 => {
                        let name = self.name("v");
                        let guard = format!("return {total} when {index} >= 12");
                        let taken = format!("let {name} = {index} - {count}");
                        let (first, second) = if self.rng.chance(50) { (guard, taken) } else { (taken, guard) };
                        self.line(&format!("{first}\n{second}"));
                        self.read(&name);
                    }
                    1 => {
                        self.line(&format!("return {total} when {index} >= {count}"));
                        self.read(&index);
                    }
                    2 => {
                        self.line(&format!("return {total} when {index} >= 12\nif {count} > {index} {{ seen += 0 }}"));
                        self.read(&index);
                    }
                    // (the start of a range of a slice that computing it
                    // assigns: the length is what the slice had)
                    _ => {
                        let (of, name, len) = (self.name("s"), self.name("t"), 1 + self.rng.below(12));
                        let start = format!("(if c {{ {of} = big[..]\n  buf }} else {{ {of} = big[..]\n  buf }})[..1].len");
                        self.line(&format!("let {of}: []u8 = buf[0..{len}]"));
                        self.line(&format!("let {name} = {of}[{start}..]"));
                        self.line(&format!("return {total} when {of}.len < 1 || 40 >= {of}.len - 1\n{total} += {name}[40]"));
                    }
                }
            }
            15 => {
                let (a, b, effect) = (self.name("i"), self.name("j"), self.after_effect("0:u32", true));
                let vars: Vec<String> = self.all(|s| &s.vars).into_iter().filter(|var| !var.contains('.')).collect();
                let var = self.rng.pick(&vars).clone();
                let before = self.rng.chance(50);
                if before {
                    self.line(&format!("return {total} when {index} >= 12"));
                }
                match self.rng.below(4) {
                    0 | 1 => self.line(&format!("let ({a}, {b}) = ({index}, {effect})")),
                    2 => self.line(&format!("let ({a}, {b}): (u32, u32) = ({index}, {effect})")),
                    _ => self.line(&format!("let ({a}, {b}) = (0:u32, 0:u32)\n({a}, {var}) = ({index}, {effect})")),
                }
                if !before {
                    self.line(&format!("return {total} when {index} >= 12"));
                }
                self.read(&a);
            }
            5 => {
                self.line(&format!("return {total} when {index} >= 12"));
                self.line(&format!("defer keep(buf[{index}])"));
                self.between();
            }
            6 => {
                let (name, param, sum) = (self.name("g"), self.name("d"), self.name("t"));
                self.line(&format!("return {total} when {index} >= 12"));
                self.line(&format!("func {name}({param}: u32) -> u8 {{\n  let {sum}: u8 = 0\n  {sum} += buf[{index}]\n  return {sum}\n}}"));
                self.between();
                self.line(&format!("{total} += {name}(d)"));
                self.scope().funcs.push(name);
            }
            7 => match self.attack(&index) {
                Some(attack) => {
                    let (name, param) = (self.name("g"), self.name("d"));
                    self.line(&format!("func {name}({param}: u32) -> u8 {{\n  {attack}\n  return 0\n}}"));
                    self.line(&format!("return {total} when {index} >= 12"));
                    let call = match self.rng.below(5) {
                        0 => format!("defer keep({name}(0))"),
                        1 => format!("if {name}(d) == 0 && c {{ {total} += 0 }}"),
                        2 => {
                            let held = self.name("t");
                            format!("let {held} = ({index}, {name}(0) as u32)")
                        }
                        3 => format!("{total} += d.{name}()"),
                        _ => format!("{total} += {name}(d)"),
                    };
                    self.line(&call);
                    self.read(&index);
                    self.scope().funcs.push(name);
                }
                None => {
                    self.line(&format!("return {total} when {index} >= 12"));
                    self.between();
                    self.read(&index);
                }
            },
            8 => {
                let (name, param) = self.nested.clone().unwrap_or_default();
                self.line(&format!("return {total} when {index} >= 12"));
                self.line(&format!("if {param} > 0 {{ {total} += {name}({param} - 1) }}"));
                self.read(&index);
                if let Some(attack) = self.attack(&index) {
                    self.line(&attack);
                }
            }
            9 => {
                // (the value is held twice: what is known of one of the
                // two is known of the other only while both hold it)
                let effect = self.effect();
                let other = match self.rng.below(3) {
                    0 => {
                        let name = self.name("a");
                        self.line(&format!("let {name} = [{index}, {effect}]"));
                        format!("{name}[0]")
                    }
                    1 => {
                        let name = self.name("p");
                        self.line(&format!("let {name} = P({index}, {effect})"));
                        format!("{name}.a")
                    }
                    _ => {
                        let name = self.name("t");
                        self.line(&format!("let {name} = ({index}, {effect})"));
                        format!("{name}.0")
                    }
                };
                let (compared, read) = if self.rng.chance(50) { (index.clone(), other.clone()) } else { (other.clone(), index.clone()) };
                self.line(&format!("return {total} when {compared} >= 12"));
                self.between();
                self.read(&read);
                self.scope().sources.push(other);
            }
            10 => {
                let name = self.name("m");
                self.line(&format!("if c {{\n  return {total} when {index} >= 12\n  let {name}: u32#12 = {index}\n}}"));
                self.read(&index);
            }
            11 => {
                // (an assignment gives a variable its value: a number, or
                // a sum that is compared before it or after it)
                let vars = self.all(|s| &s.vars);
                let var = self.rng.pick(&vars).clone();
                // (a sum of the variable itself is no sum to give)
                let index = if index.split(' ').next() == Some(var.as_str()) { "q.at".to_string() } else { index.clone() };
                match self.rng.below(6) {
                    0 => {
                        let number = *self.rng.pick(&["11", "3", "0", "12"]);
                        self.line(&format!("{var} = {number}"));
                    }
                    // (a variable that was given a value is read by the
                    // next value it is given)
                    5 => {
                        let number = *self.rng.pick(&["10", "3", "11"]);
                        self.line(&format!("{var} = {number}"));
                        let next = match self.rng.below(3) {
                            0 => format!("{var} = {var}"),
                            1 => format!("{var} = {var} + 1"),
                            _ => format!("{var} = {var} - 1"),
                        };
                        self.line(&next);
                    }
                    1 => {
                        self.line(&format!("{var} = {index}"));
                        self.line(&format!("return {total} when {index} >= 12"));
                    }
                    2 => {
                        self.line(&format!("{var} = {index}"));
                        self.line(&format!("return {total} when {var} >= 12"));
                    }
                    3 => {
                        self.line(&format!("return {total} when {index} >= 11"));
                        self.line(&format!("{var} = {index} + 1"));
                    }
                    _ => {
                        self.line(&format!("return {total} when {index} >= 12"));
                        self.line(&format!("{var} = {index}"));
                    }
                }
                // (what is written between is aimed at either)
                self.hot = Some(if self.rng.chance(50) { var.clone() } else { index.clone() });
                self.between();
                let read = match self.rng.below(4) {
                    0 => index.clone(),
                    _ => var.clone(),
                };
                self.read(&read);
            }
            12 => {
                let vars = self.all(|s| &s.vars);
                let var = self.rng.pick(&vars).clone();
                let index = if index.split(' ').next() == Some(var.as_str()) { "q.at".to_string() } else { index.clone() };
                let number = *self.rng.pick(&["12", "12", "8", "13"]);
                self.line(&format!("{var} = {number}"));
                self.hot = Some(if self.rng.chance(50) { var.clone() } else { index.clone() });
                if self.rng.chance(40) {
                    self.between();
                }
                self.line(&format!("return {total} when {index} >= {var}"));
                self.between();
                self.read(&index);
            }
            _ => {
                self.line(&format!("return {total} when {index} >= 12"));
                self.between();
                self.read(&index);
            }
        }
        self.hot = around;
    }

    /// Statements in a block, and what is last there.
    fn holding(&mut self, open: &str, last: &str) {
        self.line(&format!("{open} {{"));
        self.depth += 1;
        self.scopes.push(Scope::default());
        self.between();
        self.line(last);
        self.scopes.pop();
        self.depth -= 1;
        self.line("}");
    }

    /// An optional pointer: a variable, a part of one, or a place in memory,
    /// which a comparison says nothing of.
    fn optional(&mut self, memory: bool) -> String {
        let mut all = self.all(|s| &s.optionals);
        if memory {
            all.push("l.way".to_string());
        }
        self.rng.pick(&all).clone()
    }

    /// An optional pointer that is resolved, what may come between, and its
    /// read, in the shapes an index is proven in.
    fn resolved(&mut self) {
        let bound = self.rng.chance(35);
        let of = self.optional(bound);
        let total = self.total.clone();
        let read = format!("{total} += {of}[40]");
        let leave = format!("return {total} when {of} == none");
        let top = self.depth == 0 && self.nested.is_none();
        let around = self.hot.replace(of.clone());
        if bound {
            let name = self.name("n");
            let read = format!("{total} += {name}[40]");
            match self.rng.below(6) {
                0 => self.line(&format!("{total} += ({of} ?? far)[40]")),
                1 => {
                    self.line(&format!("let {name} = {of} ?? (l.way ?? far)"));
                    self.between();
                    self.line(&read);
                }
                2 => {
                    self.enters_loop(false);
                    self.holding(&format!("while let {name} = {of}"), &format!("{read}\nbreak"));
                    self.frames.pop();
                }
                _ => {
                    self.holding(&format!("if let {name} = {of}"), &read);
                    if self.rng.chance(30) {
                        self.otherwise();
                    }
                }
            }
            self.hot = around;
            return;
        }
        let shape = self.rng.weighted(&[
            6,                                          // 0: in an if
            8,                                          // 1: after a return
            5,                                          // 2: read in a loop, written after the read
            4,                                          // 3: while it is there
            4,                                          // 4: read by a deferred call
            if top { 5 } else { 0 },                    // 5: read by a nested function
            if top { 5 } else { 0 },                    // 6: written by a nested function
            if self.nested.is_some() { 14 } else { 0 }, // 7: across a call of itself
            6,                                          // 8: a copy of it
            4,                                          // 9: given one where it is none
            4,                                          // 10: in the comparison that asks
        ]);
        match shape {
            0 => self.holding(&format!("if {of} != none"), &read),
            2 => {
                let name = self.name("i");
                self.line(&leave);
                self.line(&format!("for {name} in 2 {{"));
                self.depth += 1;
                self.scopes.push(Scope::default());
                self.enters_loop(true);
                self.line(&read);
                self.between();
                self.frames.pop();
                self.scopes.pop();
                self.depth -= 1;
                self.line("}");
            }
            3 => {
                let last = if self.rng.chance(50) { "break".to_string() } else { format!("{of} = none") };
                self.enters_loop(false);
                self.holding(&format!("while {of} != none"), &format!("{read}\n{last}"));
                self.frames.pop();
            }
            4 => {
                self.line(&leave);
                self.line(&format!("defer keep({of}[40])"));
                self.between();
            }
            5 => {
                let (name, param, sum) = (self.name("g"), self.name("d"), self.name("t"));
                self.line(&leave);
                self.line(&format!("func {name}({param}: u32) -> u8 {{\n  let {sum}: u8 = 0\n  {sum} += {of}[40]\n  return {sum}\n}}"));
                self.between();
                self.line(&format!("{total} += {name}(d)"));
                self.scope().funcs.push(name);
            }
            6 => {
                let (name, param) = (self.name("g"), self.name("d"));
                let attack = self.attack(&of).unwrap_or_default();
                self.line(&format!("func {name}({param}: u32) -> u8 {{\n  {attack}\n  return 0\n}}"));
                self.line(&leave);
                self.line(&format!("{total} += {name}(d)"));
                self.line(&read);
                self.scope().funcs.push(name);
            }
            7 => {
                let (name, param) = self.nested.clone().unwrap_or_default();
                self.line(&leave);
                self.line(&format!("if {param} > 0 {{ {total} += {name}({param} - 1) }}"));
                self.line(&read);
                if let Some(attack) = self.attack(&of) {
                    self.line(&attack);
                }
            }
            8 => {
                // (what is asked of one of the two says nothing of the other)
                let effect = self.effect();
                let (copy, text) = match self.rng.below(3) {
                    0 => {
                        let name = self.name("o");
                        (name.clone(), format!("let {name} = {of}"))
                    }
                    1 => {
                        let name = self.name("t");
                        (format!("{name}.0"), format!("let {name} = ({of}, {effect})"))
                    }
                    _ => {
                        let name = self.name("k");
                        (format!("{name}.way"), format!("let {name} = Link({of}, {effect})"))
                    }
                };
                let before = self.rng.chance(40);
                if before {
                    self.line(&leave);
                }
                self.line(&text);
                if !before {
                    self.line(&format!("return {total} when {copy} == none"));
                }
                self.hot = Some(copy.clone());
                if !before {
                    self.scope().optionals.push(copy.clone());
                }
                self.between();
                self.line(&format!("{total} += {copy}[40]"));
            }
            9 => {
                self.line(&format!("if {of} == none {{ {of} = far }}"));
                self.between();
                self.line(&read);
            }
            10 => {
                self.holding(&format!("if {of} != none && {of}[40] == 0"), &read);
                self.line(&format!("return {total} when {of} == none || {of}[40] > 0"));
                self.between();
                self.line(&read);
            }
            _ => {
                self.line(&leave);
                self.between();
                self.line(&read);
            }
        }
        self.hot = around;
    }

    /// An index or a range of `buf` that is tested where it is used.
    fn tested(&mut self) {
        let index = match self.rng.below(10) {
            0 => format!("{} + {}", self.index(), self.effect()),
            1 | 2 => self.large(),
            _ => self.index(),
        };
        let total = self.total.clone();
        let around = self.hot.replace(index.clone());
        let name = self.name("v");
        match self.rng.below(9) {
            0 => self.line(&format!("{total} += buf[{index}] ?? 0")),
            1 => {
                let other = self.index();
                self.line(&format!("{total} += buf[{index}] ?? (buf[{other}] ?? 0)"));
            }
            2 => self.holding(&format!("if let {name} = &buf[{index}]"), &format!("{total} += {name}.*")),
            3 | 4 => {
                let end = self.large();
                let range = match self.rng.below(4) {
                    0 => format!("..{index}"),
                    1 => format!("{index}.."),
                    2 => format!("{index}..{index} + 3"),
                    _ => format!("{index}..{end}"),
                };
                let each = self.name("b");
                if self.rng.chance(50) {
                    self.holding(&format!("if let {name} = buf[{range}]"), &format!("for {each} in {name} {{ {total} += {each} }}"));
                } else {
                    self.line(&format!("let {name} = buf[{range}]"));
                    self.line(&format!("return {total} when {name} == none"));
                    self.between();
                    self.line(&format!("for {each} in {name} {{ {total} += {each} }}"));
                }
            }
            5 => {
                self.enters_loop(false);
                self.holding(&format!("while let {name} = buf[{index}]"), &format!("{total} += {name}\nbreak"));
                self.frames.pop();
            }
            _ => {
                self.holding(&format!("if let {name} = buf[{index}]"), &format!("{total} += {name}"));
                if self.rng.chance(30) {
                    self.otherwise();
                }
            }
        }
        // (that it was in range there says nothing of the index)
        if self.rng.chance(8) {
            self.read(&index);
        }
        self.hot = around;
    }

    /// `else { ... }` after a branch.
    fn otherwise(&mut self) {
        self.after_brace();
        self.out.push_str("else {\n");
        self.depth += 1;
        self.scopes.push(Scope::default());
        for _ in 0..self.rng.range(1, 2) {
            self.statement();
        }
        self.scopes.pop();
        self.depth -= 1;
        self.line("}");
    }

    fn statement(&mut self) {
        if self.left == 0 {
            return;
        }
        self.left -= 1;
        let total = self.total.clone();
        let deep = self.depth >= 3;
        let funcs = self.all(|s| &s.funcs);
        let literals = self.all(|s| &s.literals);
        let weights = [
            30,                                                            // 0: an index compared and read
            3,                                                             // 1: a read of an index as it is
            8,                                                             // 2: a variable is assigned
            8,                                                             // 3: a store
            5,                                                             // 4: a let of a number
            if deep { 0 } else { 8 },                                      // 5: a loop
            if deep { 0 } else { 5 },                                      // 6: an if
            if self.nested.is_none() && self.depth == 0 { 10 } else { 0 }, // 7: a nested function
            if funcs.is_empty() { 0 } else { 8 },                          // 8: a call of one
            7,                                                             // 9: a let of a literal
            5,                                                             // 10: a literal after &
            3,                                                             // 11: a repeat
            3,                                                             // 12: the length of the slice
            if literals.len() > 1 { 3 } else { 0 },                        // 13: a pointer to a literal is assigned
            if self.frames.is_empty() { 0 } else { 3 },                    // 14: a way out where something holds
            if self.nested.is_some() { 5 } else { 0 },                     // 15: a call of itself
            6,                                                             // 16: a fill or a copy
            8,                                                             // 17: a literal whose elements compare and write
            1,                                                             // 18: the address of a literal, as a number
            if deep { 0 } else { 9 },                                      // 19: an enum taken apart
            if deep { 0 } else { 4 },                                      // 20: a loop while it is a variant
            6,                                                             // 21: an enum is assigned
            3,                                                             // 22: a let of an enum
            4,                                                             // 23: a let of a brand
            if deep { 0 } else { 16 },                                     // 24: an optional pointer resolved and read
            if deep { 0 } else { 10 },                                     // 25: an index or a range tested
            4,                                                             // 26: an optional pointer is assigned
            3,                                                             // 27: a let of one
            if deep { 0 } else { 6 },                                      // 28: a payload of addresses
        ];
        match self.rng.weighted(&weights) {
            0 => self.compared(),
            1 => {
                let index = self.index();
                self.read(&index);
            }
            2 => {
                // (moved by 1 only, so that no index leaves the bytes
                // that lie around buf)
                let (var, to) = (self.target(false), self.large());
                let text = match (self.aimed(), self.rng.below(4)) {
                    (Some(text), _) => text,
                    (None, 0) => format!("{var} += 1"),
                    (None, 1) => format!("{var} -= 1"),
                    _ => format!("{var} = {to}"),
                };
                self.line(&text);
            }
            3 => {
                let (place, to) = (self.target(true), self.large());
                let text = match (self.aimed(), self.rng.below(4)) {
                    (Some(text), _) => text,
                    (None, 0) => format!("{place} += 1"),
                    _ => format!("{place} = {to}"),
                };
                self.line(&text);
            }
            4 => {
                let (name, index) = (self.name("v"), self.index());
                let text = match self.rng.below(8) {
                    0 => format!("let {name} = {index} & 7"),
                    1 => format!("let {name} = {index} % 12"),
                    2 => format!("let {name} = min({index}, 11)"),
                    3 => format!("let {name}: u32 = {}", ["3", "11", "12", "40"][self.rng.below(4)]),
                    4 => format!("let {name} = {index} + 1"),
                    _ => format!("let {name} = {index}"),
                };
                self.line(&text);
                self.scope().sources.push(name.clone());
                self.scope().vars.push(name);
            }
            5 => {
                let statements = self.rng.range(1, 3) as usize;
                self.looped(false, |gen| {
                    for _ in 0..statements {
                        gen.statement();
                    }
                    gen.leaves(25);
                });
            }
            6 => {
                let (cond, dead) = match self.rng.below(7) {
                    0 | 1 => (format!("{} < 12", self.index()), false),
                    2 | 3 => ("y > 3".to_string(), false),
                    // (what no run reaches may trap)
                    4 => ("d > 9".to_string(), true),
                    _ => ("c".to_string(), false),
                };
                let statements = self.rng.range(1, 3) as usize;
                let last = match dead {
                    true => Some(self.rng.pick(&["unreachable", "assert false"]).to_string()),
                    false if self.rng.chance(35) => Some(self.leave()),
                    false => None,
                };
                self.block(&format!("if {cond}"), statements, last.as_deref());
                if self.rng.chance(40) {
                    self.otherwise();
                }
            }
            7 => {
                let (name, param, sum) = (self.name("g"), self.name("d"), self.name("t"));
                let outer = std::mem::replace(&mut self.total, sum.clone());
                self.nested = Some((name.clone(), param.clone()));
                let frames = std::mem::take(&mut self.frames);
                self.line(&format!("func {name}({param}: u32) -> u8 {{"));
                self.depth += 1;
                self.scopes.push(Scope::default());
                self.line(&format!("let {sum}: u8 = 0"));
                for _ in 0..self.rng.range(1, 4) {
                    self.statement();
                }
                self.line(&format!("return {sum}"));
                self.scopes.pop();
                self.depth -= 1;
                self.line("}");
                self.frames = frames;
                self.nested = None;
                self.total = outer;
                // (called, more often than not: with a number that lets it
                // call itself)
                if self.rng.chance(80) {
                    let with = *self.rng.pick(&["d", "d", "2", "1"]);
                    self.line(&format!("{} += {name}({with})", self.total));
                }
                self.scope().funcs.push(name);
            }
            8 => {
                let func = self.rng.pick(&funcs).clone();
                let text = match self.rng.below(5) {
                    0 => format!("{total} += d.{func}()"),
                    1 => format!("defer keep({func}(0))"),
                    2 => format!("if {func}(d) == 0 && c {{ {total} += 0 }}"),
                    _ => format!("{total} += {func}(d)"),
                };
                self.line(&text);
            }
            9 => {
                let (index, effect) = (self.index(), self.effect());
                match self.rng.below(6) {
                    0 => {
                        let name = self.name("a");
                        self.line(&format!("let {name} = [{index}, {effect}]"));
                        self.scope().sources.push(format!("{name}[0]"));
                    }
                    1 => {
                        let name = self.name("p");
                        self.line(&format!("let {name} = P({index}, {effect})"));
                        self.scope().sources.push(format!("{name}.a"));
                        self.scope().vars.push(format!("{name}.a"));
                    }
                    2 => {
                        let name = self.name("p");
                        self.line(&format!("let {name}: P = ({index} & 7, {effect})"));
                        self.scope().sources.push(format!("{name}.a"));
                    }
                    3 => {
                        let name = self.name("r");
                        self.line(&format!("return {total} when {index} >= 12"));
                        self.line(&format!("let {name} = R({index}, {effect})"));
                        self.scope().sources.push(format!("{name}.n"));
                    }
                    _ => {
                        let name = self.name("t");
                        self.line(&format!("let {name} = ({index}, {effect})"));
                        self.scope().sources.push(format!("{name}.0"));
                        self.scope().vars.push(format!("{name}.0"));
                    }
                }
            }
            10 => {
                let (name, index) = (self.name("l"), self.index());
                let text = if self.rng.chance(50) {
                    format!("let {name}: *(u32, u32) = &({index}, 3:u32)")
                } else {
                    format!("let {name}: *(u32, u32) = &(3:u32, 3:u32)")
                };
                self.line(&text);
                self.scope().sources.push(format!("{name}.0"));
                self.scope().literals.push(name);
            }
            11 => {
                let (name, index, count) = (self.name("z"), self.index(), self.rng.below(3));
                let element = format!("(if {index} < 12 {{ 1:u8 }} else {{ return {total} }})");
                let text = match self.rng.below(3) {
                    0 => format!("let {name} = [[{element}; 2]; {count}]"),
                    _ => format!("let {name} = [{element}; {count}]"),
                };
                self.line(&text);
                self.between();
                self.read(&index);
            }
            12 => {
                let to = *self.rng.pick(&["40", "1", "12", "x"]);
                self.line(&format!("s.len = {to}"));
            }
            13 => {
                let (a, b) = (self.rng.pick(&literals).clone(), self.rng.pick(&literals).clone());
                self.line(&format!("{a} = {b}"));
            }
            14 => {
                let way = self.leave();
                let cond = match self.rng.below(3) {
                    0 => format!("{} == 0", self.after_effect("0:u32", false)),
                    1 => "y > 3".to_string(),
                    _ => "c".to_string(),
                };
                // (what is after one that always leaves is not reached)
                let always = self.rng.chance(12);
                self.line(&if always { way } else { format!("{way} when {cond}") });
            }
            17 => self.compared_in_literal(),
            18 => {
                let (name, a, b) = (self.name("a"), self.index(), self.index());
                self.line(&format!(
                    "let {name}: *[2]u32 = &[{a}, {b} & 7]\nlet {name}n = {name} as u32\nlet {name}m: u32#12 = {name}n\nif {name}n > 11 {{ seen += 1 }}"
                ));
            }
            16 => {
                // (its bounds keep it in `cs` whatever runs, and its value
                // is computed after them and before it writes)
                let bounds = *self.rng.pick(&["..", "1..", "1..2", "..x & 3", "x & 1..", "..min(q.at, 4)"]);
                let text = match self.rng.below(7) {
                    6 => format!("cs.i32[{bounds}] = {} as i32", self.large()),
                    0 | 1 => format!("cs[{bounds}] = {}", self.large()),
                    2 | 3 => format!("cs[{bounds}] = {}", self.effect()),
                    4 => format!("cs[1..3] = [{}, {}]", self.large(), self.effect()),
                    _ => format!("cs[..2] = cs[{}..{}]", 1 + self.rng.below(2), 3),
                };
                let text = if text.ends_with("cs[2..3]") { "cs[..1] = cs[2..3]".to_string() } else { text };
                self.line(&text);
            }
            19 => {
                let (of, two) = (self.enumerated(), self.rng.chance(40));
                self.taken_apart("if let", &of, two, None);
                match self.rng.below(5) {
                    // (a chain that names every variant)
                    0 => {
                        self.after_brace();
                        self.taken_apart("elif let", &of, !two, None);
                        self.after_brace();
                        self.block(&format!("elif let No = {of}"), 1, None);
                        self.after_brace();
                        self.block(&format!("elif let Far(_, _) = {of}"), 1, None);
                    }
                    1 => {
                        self.after_brace();
                        self.taken_apart("elif let", &of, !two, None);
                    }
                    2 => self.otherwise(),
                    _ => {}
                }
            }
            20 => {
                let (of, two) = (self.enumerated(), self.rng.chance(40));
                // (a pass is the last, or the next one finds another variant)
                let last = match self.rng.below(3) {
                    0 => "break".to_string(),
                    1 => format!("{of} = No"),
                    _ => format!("{of} = {}", if two { format!("One({})", self.large()) } else { "Two(40, 3)".to_string() }),
                };
                self.enters_loop(false);
                self.taken_apart("while let", &of, two, Some(&last));
                self.frames.pop();
            }
            21 => {
                let (of, to) = (self.enumerated(), self.variant());
                self.line(&format!("{of} = {to}"));
            }
            22 => {
                let (name, a, b) = (self.name("e"), self.variant(), self.variant());
                // (the address of one in memory is another way to it)
                if self.rng.chance(25) {
                    let of = *self.rng.pick(&["ls[1]", "ls[0]"]);
                    self.line(&format!("let {name} = &{of}"));
                    self.scope().enums.push(format!("{name}.*"));
                    return;
                }
                let text = match self.rng.below(3) {
                    0 => format!("let {name} = {a}"),
                    1 => format!("let {name} = {}", self.enumerated()),
                    _ => format!("let {name} = if c {{ {a} }} else {{ {b} }}"),
                };
                self.line(&text);
                self.scope().enums.push(name);
            }
            23 => {
                let (name, index) = (self.name("k"), self.index());
                // (an index of a table is proven by its type)
                if self.rng.chance(30) {
                    self.line(&format!("let {name} = (({index}) % 12) as Ten"));
                    self.between();
                    self.line(&format!("{total} += table[{name}]"));
                    self.scope().sources.push(format!("({name} as u32)"));
                    return;
                }
                self.line(&format!("let {name} = ({index}) as Id"));
                self.scope().sources.extend([format!("({name} as u32)"), format!("({name} as u32)")]);
                self.ids.push(name);
            }
            24 => self.resolved(),
            25 => self.tested(),
            26 => {
                let of = self.optional(true);
                let to = match self.rng.below(5) {
                    0 | 1 => "none".to_string(),
                    2 => "far".to_string(),
                    _ => self.optional(true),
                };
                self.line(&format!("{of} = {to}"));
            }
            27 => {
                let (name, of) = (self.name("o"), self.optional(true));
                let text = match self.rng.below(4) {
                    0 => format!("let {name}: ?*mut [48]u8 = far"),
                    1 => format!("let {name} = if c {{ none }} else {{ {of} }}"),
                    2 => format!("let {name}: ?*mut [48]u8 = none"),
                    _ => format!("let {name} = {of}"),
                };
                self.line(&text);
                self.scope().optionals.push(name);
            }
            28 => self.payload_of_addresses(),
            _ => {
                let Some((name, param)) = self.nested.clone() else { return };
                let text = match self.rng.below(4) {
                    0 => format!("if {param} > 0 {{ {total} += ({param} - 1).{name}() }}"),
                    1 => format!("if {param} > 0 && {name}({param} - 1) == 0 {{ {total} += 0 }}"),
                    _ => format!("if {param} > 0 {{ {total} += {name}({param} - 1) }}"),
                };
                self.line(&text);
            }
        }
    }

    fn module(&mut self) {
        self.out.push_str(MARK);
        // (some of the structs that lie in memory are laid out as C does)
        let mut prelude = PRELUDE.to_string();
        for fields in ["(at: u32)", "(a: u32, b: u32)", "(p: *[2]u32, k: u32)"] {
            if self.rng.chance(20) {
                prelude = prelude.replace(&format!("= {fields}"), &format!("= extern {fields}"));
            }
        }
        self.out.push_str(&prelude);
        let funcs = 1 + usize::from(self.rng.chance(30));
        for f in 0..funcs {
            self.out.push_str(&format!(
                "\nfunc f{f}(x: u32, y: u32, c: bool, d: u32, q: *mut Cursor, cs: *mut [4]u32, s: []u8, h: Holder, ps: [2]*mut Cursor, e: E, st: Slot, o: ?*mut [48]u8, lk: Link, l: *mut Link, w: *mut Cell, ls: *mut [2]E, f: *mut F) -> u8 {{\n"
            ));
            self.total = self.name("total");
            let strings = |of: &[&str]| of.iter().map(|s| s.to_string()).collect::<Vec<String>>();
            self.scopes = vec![Scope {
                sources: strings(&["x", "x", "y", "q.at", "q.at", "cs[1]", "h.k", "h.p.at", "tp.0.at", "ps[1].at", "st.k", "w.at"]),
                vars: strings(&["x", "x", "y", "h.k", "st.k"]),
                places: strings(&["q.at", "q.at", "cs[1]", "h.p.at", "tp.0.at", "ps[1].at", "ps[0].at", "w.at"]),
                literals: Vec::new(),
                funcs: Vec::new(),
                enums: strings(&["e", "e", "st.e", "w.e", "w.e", "ls[1]"]),
                optionals: strings(&["o", "o", "lk.way"]),
            }];
            self.depth = 0;
            self.left = self.rng.range(2, 9) as usize;
            let total = self.total.clone();
            self.line(&format!("let {total}: u8 = 0\nlet tp = (q, y)\nlet k = y & 7"));
            self.unreachable = self.rng.chance(4);
            if self.unreachable {
                self.line("let unreachable = d");
            }
            // (one shape by itself, with little that others refuse, and
            // several of them)
            if self.rng.chance(50) {
                self.left = 3;
                if self.rng.chance(75) {
                    self.compared();
                } else {
                    self.compared_in_literal();
                }
            } else {
                while self.left > 0 {
                    self.statement();
                }
            }
            self.line(&format!("return {total}"));
            self.out.push_str("}\n");
        }
        self.out.push_str("\ntest \"what lies around buf\" {\n  assert (40 as *u8).* == 7 && pre[63] == 7 && buf.ptr[12] == 7 && buf.ptr[40] == 7 && buf.ptr[2000] == 7 && buf.ptr[4000] == 7\n}\n");
        for f in 0..funcs {
            for run in 0..4 {
                let x = *self.rng.pick(&["3", "3", "11", "0", "2000", "40", "12"]);
                let y = *self.rng.pick(&["5", "0", "2000", "11"]);
                let c = if run % 2 == 0 { "true" } else { "false" };
                let d = self.rng.below(3);
                let k = *self.rng.pick(&["3", "3", "40"]);
                let to = *self.rng.pick(&["8", "12", "1"]);
                let e = *self.rng.pick(&["No", "One(3)", "One(3)", "One(40)", "Two(3, 11)", "Two(2000, 5)", "Far(3, 2000)"]);
                let (o, way) = (*self.rng.pick(&["far", "none"]), *self.rng.pick(&["far", "none"]));
                let variants = ["No", "One(5)", "One(2000)", "Two(3, 11)", "Far(5, 40)"];
                let held = *self.rng.pick(&variants);
                let (in_cell, listed) = (*self.rng.pick(&variants), *self.rng.pick(&variants));
                let at = *self.rng.pick(&["3", "3", "40"]);
                let address = *self.rng.pick(&["On(cur, 3)", "On(cur, 40)", "Way(far)", "Way(none)", "Way(far)"]);
                self.out.push_str(&format!(
                    "test \"f{f} run {run}\" {{\n  cur.at = 3\n  cells[1] = 3\n  link.way = far\n  cell.* = ({in_cell}, {at})\n  list[1] = {listed}\n  held[0] = {address}\n  seen = 0\n  assert f{f}({x}, {y}, {c}, {d}, cur, cells, buf[0..{to}], (p: cur, k: {k}), [cur, cur], {e}, (e: {held}, k: {k}), {o}, (way: {way}, k: 3), link, cell, list, &held[0]) == 0\n  assert seen == 0\n}}\n"
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The programs are the same from a seed, and each is one the fuzzer
    /// knows by its first line.
    #[test]
    fn a_seed_writes_one_program() {
        let (a, b) = (program(&mut Rng::of(7, 3)), program(&mut Rng::of(7, 3)));
        assert_eq!(a, b);
        assert!(a.starts_with(MARK));
        assert_ne!(a, program(&mut Rng::of(7, 4)));
    }
}
