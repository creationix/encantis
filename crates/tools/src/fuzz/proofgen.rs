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
//! that is assigned, an enum taken apart by an `if let`, a chain or a
//! `while let` whose branch writes the name it bound or the enum, held in
//! registers or in memory (a field, an element, behind a pointer), with a
//! pointer or an optional in its payload, a brand
//! of a number read as one or an index of a table, an index or a range that an `if let` or a `??`
//! tests, an optional pointer that is compared with `none` or bound and
//! then given `none`.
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
type R = (n: u32#12, m: u32)
enum E { No, One(n: u32), Two(a: u32, b: u32#12) }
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
    /// Whether the innermost loop is one that `continue` ends a pass of
    /// with its counter moved on
    counted: Vec<bool>,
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
        counted: Vec::new(),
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
        if place.ends_with(".at") {
            // (every address the functions are given is of the one cursor)
            let through = *self.rng.pick(&["q.at", "h.p.at", "tp.0.at", "ps[1].at", "ps[0].at"]);
            Some(match self.rng.below(5) {
                0 => format!("keep(settle(q, {to}) as u8)"),
                1 => format!("{through} += 1"),
                _ => format!("{through} = {to}"),
            })
        } else if place == "cs[1]" {
            Some(format!("cs[1] = {to}"))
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
        match self.rng.below(8) {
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
        match self.rng.below(6) {
            0 => "No".to_string(),
            1 => format!("One({})", self.large()),
            2 => format!("Two({}, 3)", self.index()),
            3 => format!("Two({}, {} % 12)", self.large(), self.index()),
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
                let name = self.name("i");
                self.line(&format!("return {total} when {index} >= 12"));
                self.line(&format!("for {name} in 2 {{"));
                self.depth += 1;
                self.scopes.push(Scope::default());
                self.counted.push(true);
                self.read(&index);
                self.between();
                self.counted.pop();
                self.scopes.pop();
                self.depth -= 1;
                self.line("}");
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
                    self.counted.push(false);
                    self.holding(&format!("while let {name} = {of}"), &format!("{read}\nbreak"));
                    self.counted.pop();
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
                self.counted.push(true);
                self.line(&read);
                self.between();
                self.counted.pop();
                self.scopes.pop();
                self.depth -= 1;
                self.line("}");
            }
            3 => {
                let last = if self.rng.chance(50) { "break".to_string() } else { format!("{of} = none") };
                self.counted.push(false);
                self.holding(&format!("while {of} != none"), &format!("{read}\n{last}"));
                self.counted.pop();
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
                self.counted.push(false);
                self.holding(&format!("while let {name} = buf[{index}]"), &format!("{total} += {name}\nbreak"));
                self.counted.pop();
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
            if self.counted.is_empty() { 0 } else { 2 },                   // 14: break or continue
            if self.nested.is_some() { 5 } else { 0 },                     // 15: a call of itself
            if deep { 0 } else { 9 },                                      // 16: an enum taken apart
            if deep { 0 } else { 4 },                                      // 17: a loop while it is a variant
            6,                                                             // 18: an enum is assigned
            3,                                                             // 19: a let of an enum
            4,                                                             // 20: a let of a brand
            if deep { 0 } else { 16 },                                     // 21: an optional pointer resolved and read
            if deep { 0 } else { 10 },                                     // 22: an index or a range tested
            4,                                                             // 23: an optional pointer is assigned
            3,                                                             // 24: a let of one
            if deep { 0 } else { 6 },                                      // 25: a payload of addresses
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
                match self.rng.below(3) {
                    0 => {
                        let name = self.name("i");
                        self.counted.push(true);
                        self.scopes.push(Scope { sources: vec![name.clone()], ..Scope::default() });
                        self.block(&format!("for {name} in 2"), statements, None);
                        self.scopes.pop();
                    }
                    1 => {
                        let name = self.name("w");
                        self.line(&format!("let {name}: u32 = 0"));
                        self.counted.push(false);
                        self.block(&format!("while {name} < 2"), statements, Some(&format!("{name} += 1")));
                    }
                    _ => {
                        self.counted.push(false);
                        self.block("loop", statements, Some("break"));
                    }
                }
                self.counted.pop();
            }
            6 => {
                let cond = match self.rng.below(3) {
                    0 => format!("{} < 12", self.index()),
                    1 => "y > 3".to_string(),
                    _ => "c".to_string(),
                };
                let statements = self.rng.range(1, 3) as usize;
                self.block(&format!("if {cond}"), statements, None);
                if self.rng.chance(40) {
                    self.otherwise();
                }
            }
            7 => {
                let (name, param, sum) = (self.name("g"), self.name("d"), self.name("t"));
                let outer = std::mem::replace(&mut self.total, sum.clone());
                self.nested = Some((name.clone(), param.clone()));
                let counted = std::mem::take(&mut self.counted);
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
                self.counted = counted;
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
                let word = if self.counted.last() == Some(&true) && self.rng.chance(50) { "continue" } else { "break" };
                self.line(&format!("{word} when c"));
            }
            16 => {
                let (of, two) = (self.enumerated(), self.rng.chance(40));
                self.taken_apart("if let", &of, two, None);
                match self.rng.below(5) {
                    // (a chain that names every variant)
                    0 => {
                        self.after_brace();
                        self.taken_apart("elif let", &of, !two, None);
                        self.after_brace();
                        self.block(&format!("elif let No = {of}"), 1, None);
                    }
                    1 => {
                        self.after_brace();
                        self.taken_apart("elif let", &of, !two, None);
                    }
                    2 => self.otherwise(),
                    _ => {}
                }
            }
            17 => {
                let (of, two) = (self.enumerated(), self.rng.chance(40));
                // (a pass is the last, or the next one finds another variant)
                let last = match self.rng.below(3) {
                    0 => "break".to_string(),
                    1 => format!("{of} = No"),
                    _ => format!("{of} = {}", if two { format!("One({})", self.large()) } else { "Two(40, 3)".to_string() }),
                };
                self.counted.push(false);
                self.taken_apart("while let", &of, two, Some(&last));
                self.counted.pop();
            }
            18 => {
                let (of, to) = (self.enumerated(), self.variant());
                self.line(&format!("{of} = {to}"));
            }
            19 => {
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
            20 => {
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
            21 => self.resolved(),
            22 => self.tested(),
            23 => {
                let of = self.optional(true);
                let to = match self.rng.below(5) {
                    0 | 1 => "none".to_string(),
                    2 => "far".to_string(),
                    _ => self.optional(true),
                };
                self.line(&format!("{of} = {to}"));
            }
            24 => {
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
            25 => self.payload_of_addresses(),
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
        self.out.push_str(PRELUDE);
        let funcs = self.rng.range(1, 2) as usize;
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
            self.line(&format!("let {total}: u8 = 0\nlet tp = (q, y)"));
            while self.left > 0 {
                self.statement();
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
                let e = *self.rng.pick(&["No", "One(3)", "One(3)", "One(40)", "Two(3, 11)", "Two(2000, 5)"]);
                let (o, way) = (*self.rng.pick(&["far", "none"]), *self.rng.pick(&["far", "none"]));
                let variants = ["No", "One(5)", "One(2000)", "Two(3, 11)"];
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
