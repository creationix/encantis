//! Writes a program around one proof and the paths that lead to it: a
//! comparison, something that may end what it said, and an index, a range
//! or a narrower type that needs it. What stands between the two is the
//! point. One place is the hot one, that the proof is of; it is spoilt and
//! put right again inside a `do`, a loop or a branch, with ways out in
//! between (`dirty`), and a value that is computed may do anything on its
//! way: assign, store, call, leave to any label, return and trap (`value`,
//! `leaving`). So a path that leaves in the middle of an assignment, of a
//! literal or of the arguments of a call is written often, and with it
//! what the other parts have been given by then.
//!
//! Nothing here knows which proof is right. The programs are run in a
//! build that tests its proofs (`crate::proofs`), where a claim that is
//! false says so, and a test may trap: an `assert` and a division by 0
//! are among the ways out. Each ends, as `tick` counts what may run again.

use super::rng::{one, Rng};

/// The first line of every program written here.
pub const MARK: &str = "// each proof is tested where the program runs, and a test may trap\n";

const PRELUDE: &str = "type C = (at: u32, n: u32)
type H = (p: *mut C, k: u32)
type P = (a: u32, b: u32)
type R = (n: u32#12, m: u32)
data pre = mut [7:u8; 64]
data buf = mut [0:u8; 12]
data big = mut [7:u8; 4096]
data cur = mut C(3, 3)
data oth = mut C(4, 4)
data cells = mut [3:u32, 3, 3, 3]
global g: u32 = 5
global gp: P = (3, 4)
global fuel: u32 = 40
func setg(v: u32) -> u32 {
  g = v
  gp.a = v
  return 1
}
func setc(e: *mut C, v: u32) -> u32 {
  e.at = v
  return 1
}
inline func iset(e: *mut C, v: u32) -> u32 {
  e.at = v
  return 1
}
inline func fst(m: u32, n: u32) -> u32 => m
inline func snd(m: u32, n: u32) -> u32 => n
inline func early(m: u32, k: bool) -> u32 {
  return 3 when k
  m += 1
  return m - 1
}
inline func bump(m: u32, n: u32) -> u32 {
  let o = m
  m = n
  if m > 9 { n = o } else { return m }
  return n
}
inline func pair(m: u32, n: u32) -> P => (m, n)
inline func deft(e: *mut C, m: u32) -> u32 {
  defer setc(e, 2000)
  return e.at + m - m
}
func duo(m: u32, n: u32) -> P => (m, n)
inline func rd(i: u32#12) -> u32 => buf[i] as u32
func tick() -> bool {
  fuel -= 1
  return fuel == 0
}
";

const HEAD: &str = "func f(x: u32, y: u32, d: u32, c: bool, q: *mut C, s: []mut u8) -> u32 {
let r: u32 = 0
let k: u32 = 4
let t: (u32, u32) = (x, y)
let a: [2]u32 = [x, 4]
let p: P = (x, y)
let h: H = (p: q, k: x)
let z0 = d & 7
let z1: u32 = d + 1
assert z1 < 12
let u: []mut u8 = buf[..]
";

const TAIL: &str = "return r
}
func go(x: u32, y: u32, d: u32, c: bool) {
  fuel = 40
  g = x
  gp = (x, y)
  cur.* = C(x, 3)
  oth.* = C(y, 4)
  cells[..] = x
  f(x, y, d, c, cur, buf)
}
test \"a\" { go(3, 5, 0, true) }
test \"b\" { go(3, 5, 0, false) }
test \"c\" { go(3, 11, 1, true) }
test \"d\" { go(0, 12, 1, false) }
test \"e\" { go(11, 2000, 2, true) }
test \"f\" { go(4, 7, 2, false) }
test \"g\" { go(12, 3, 3, true) }
test \"h\" { go(2000, 3, 1, true) }
";

/// The numbers in registers that can be assigned, those in memory, and
/// the globals.
const SCALARS: [&str; 9] = ["x", "y", "t.0", "t.1", "a[0]", "a[1]", "p.a", "p.b", "k"];
const STORED: [&str; 5] = ["q.at", "cur.at", "h.p.at", "cells[1]", "h.k"];
const GLOBALS: [&str; 2] = ["g", "gp.a"];

#[derive(Clone, Copy, PartialEq)]
enum Around {
    Do,
    Loop,
    While,
    For,
}

struct Gen<'r> {
    rng: &'r mut Rng,
    names: usize,
    /// How many statements may still be written
    left: usize,
    /// The loops and `do`s around, the innermost last
    frames: Vec<(Option<String>, Around)>,
    /// The nested functions that can be called
    funcs: Vec<String>,
    /// Whether what is written is in a nested function
    nested: bool,
    /// The place that the proof is of
    hot: String,
    /// Whether a value that is computed leaves often
    leaves: bool,
}

pub fn program(rng: &mut Rng) -> String {
    let left = *rng.pick(&[0, 1, 1, 2, 2, 3, 3, 4, 6, 8]);
    let places: Vec<&str> = SCALARS.iter().chain(&SCALARS).chain(&STORED).chain(&GLOBALS).copied().collect();
    let hot = rng.pick(&places).to_string();
    let g = &mut Gen { rng, names: 0, left, frames: Vec::new(), funcs: Vec::new(), nested: false, hot, leaves: false };
    let mut body: Vec<String> = Vec::new();
    if g.chance(50) {
        let index = g.hot.clone();
        let (says, how) = guard(g, &index);
        g.left = 2;
        if g.chance(25) {
            body.extend(statements(g, 1, 1));
        }
        body.push(one!(g, format!("assert {says}"), format!("return r when !({says})"), format!("if !({says}) {{ return r }}")));
        body.push(dirty(g, 1));
        if g.chance(15) {
            body.push(dirty(g, 1));
        }
        body.push(uses(g, &index, how));
        g.left = 0;
    } else if g.chance(35) {
        body.push(statement(g, 0));
    }
    if g.left > 0 {
        body.push(proof(g, 0));
    }
    while g.left > 4 {
        body.push(statement(g, 0));
    }
    if g.chance(25) {
        body.push(proof(g, 0));
    }
    format!("{MARK}{PRELUDE}{HEAD}{}\n{TAIL}", body.join("\n"))
}

impl Gen<'_> {
    fn chance(&mut self, percent: u32) -> bool {
        self.rng.chance(percent)
    }

    fn name(&mut self, stem: &str) -> String {
        self.names += 1;
        format!("{stem}{}", self.names)
    }

    fn place(&mut self) -> String {
        if self.chance(70) {
            return self.rng.pick(&SCALARS).to_string();
        }
        let places: Vec<&str> = STORED.iter().chain(&GLOBALS).copied().collect();
        self.rng.pick(&places).to_string()
    }

    /// The hot place, more often than not.
    fn aimed(&mut self) -> String {
        if self.chance(65) {
            self.hot.clone()
        } else {
            self.place()
        }
    }

    /// The way back out of the function being written.
    fn back(&self) -> &'static str {
        if self.nested {
            "return 1"
        } else {
            "return r"
        }
    }
}

/// A number that no index is, most of the time.
fn bad(g: &mut Gen) -> String {
    one!(g, "2000", "d * 1000", "2000", "x + 2000", "4000000000", "12", "y", "d - d - 1")
}

fn number(g: &mut Gen) -> String {
    one!(g, "3", "z0", "d & 7", "z1", "0", g.place())
}

/// A way out of what is around.
fn leave(g: &mut Gen) -> String {
    let mut ways = vec![g.back().to_string()];
    for (label, around) in &g.frames {
        if let Some(label) = label {
            ways.push(format!("break {label}"));
            if *around == Around::Loop {
                ways.push(format!("continue {label}"));
            }
        }
    }
    if let Some((_, innermost)) = g.frames.last() {
        ways.extend(["break".into(), "break".into()]);
        if g.frames.iter().any(|(_, around)| *around != Around::Do) || *innermost != Around::Do {
            ways.push("continue".into());
        }
    }
    g.rng.pick(&ways).clone()
}

/// A value with something that is done on its way, or a plain one.
fn part(g: &mut Gen, deep: u32) -> String {
    if g.chance(35) {
        leaving(g, deep)
    } else if deep < 2 && g.chance(50) {
        value(g, deep + 1)
    } else {
        number(g)
    }
}

/// An assignment of the hot place that gives it a number no index is:
/// alone, with others, whole, or through what else reaches it.
fn spoilt(g: &mut Gen, deep: u32) -> String {
    let hot = g.hot.clone();
    let bad = bad(g);
    let plain = format!("{hot} = {bad}");
    match hot.as_str() {
        "t.0" | "t.1" | "a[0]" | "a[1]" | "p.a" | "p.b" if g.chance(60) => {
            let other = part(g, deep);
            let first = hot.ends_with('0') || hot == "a[0]" || hot == "p.a";
            let (a, b) = if first { (bad, other) } else { (other, bad) };
            match &hot[..1] {
                "t" => format!("t = ({a}, {b})"),
                "a" => format!("a = [{a}, {b}]"),
                _ => one!(g, format!("p = P({a}, {b})"), format!("p = pair({a}, {b})"), format!("p = (b: {b}, a: {a})")),
            }
        }
        "x" | "y" | "k" if g.chance(50) => {
            let others: Vec<&str> = ["x", "y", "k"].into_iter().filter(|other| *other != hot).collect();
            let other = *g.rng.pick(&others);
            let with = part(g, deep);
            one!(
                g,
                format!("({hot}, {other}) = ({bad}, {with})"),
                format!("({other}, {hot}) = ({with}, {bad})"),
                format!("({hot}, {other}) = duo({bad}, {with})"),
                format!("({other}, {hot}) = pair({with}, {bad})"),
            )
        }
        "cells[1]" if g.chance(70) => {
            let (v, with) = (g.name("v"), part(g, deep));
            one!(
                g,
                format!("cells[..] = {bad}"),
                "cells[1..3] = [2000, 5]",
                format!("cells[1..3] = [{bad}, {with}]"),
                format!("cells.* = [3, {bad}, {with}, 1]"),
                format!("cells[d & 3] = {bad}"),
                format!("let {v} = (cells as [*]mut u32)[1..2]"),
            )
        }
        "h.k" if g.chance(70) => one!(g, format!("h = (p: oth, k: {bad})"), format!("h = H(q, {bad})")),
        "q.at" | "cur.at" | "h.p.at" if g.chance(70) => {
            let (v, with) = (g.name("v"), part(g, deep));
            one!(
                g,
                format!("q.* = C({bad}, {with})"),
                format!("q.* = (n: {with}, at: {bad})"),
                format!("cur.* = C({bad}, {with})"),
                format!("h.p.* = C({bad}, {with})"),
                "q = oth",
                "h.p = oth",
                format!("let {v} = setc(q, 2000)"),
                format!("let {v} = iset(h.p, 2000)"),
                format!("let {v} = deft(q, 1)"),
                "defer setc(q, 2000)",
                "(q as [*]mut u32)[0] = 2000",
                "q.*.at = 2000",
            )
        }
        "g" if g.chance(70) => {
            let (v, with) = (g.name("v"), part(g, deep));
            one!(
                g,
                "setg(2000)",
                format!("g = {bad}"),
                format!("(g, k) = ({bad}, {with})"),
                format!("let {v} = setg({bad})"),
                "defer setg(2000)"
            )
        }
        "gp.a" if g.chance(70) => {
            let (v, with) = (g.name("v"), part(g, deep));
            one!(
                g,
                "setg(2000)",
                format!("gp = ({bad}, {with})"),
                format!("gp.a = {bad}"),
                format!("gp = pair({bad}, {with})"),
                format!("let {v} = setg({bad})"),
                format!("gp = P({bad}, {with})"),
            )
        }
        _ => plain,
    }
}

/// A statement that may end what is known.
fn attack(g: &mut Gen, deep: u32) -> String {
    if g.chance(45) {
        return spoilt(g, deep);
    }
    let (at, bad) = (g.aimed(), bad(g));
    let plain = format!("{at} = {bad}");
    match g.rng.below(100) {
        34..=39 => {
            let op = *g.rng.pick(&["+=", "-=", "*=", "|=", "<<="]);
            format!("{at} {op} {}", one!(g, "1", "2", "9", "y"))
        }
        40..=45 => {
            let (a, b) = (value(g, deep + 1), value(g, deep + 1));
            one!(g, format!("p = P({a}, {b})"), format!("t = ({a}, {b})"), format!("a = [{a}, {b}]"))
        }
        46..=49 => {
            let first = *g.rng.pick(&["x", "y", "k"]);
            let rest: Vec<&str> = ["x", "y", "k"].into_iter().filter(|name| *name != first).collect();
            let second = if rest.contains(&g.hot.as_str()) { g.hot.clone() } else { g.rng.pick(&rest).to_string() };
            format!("({first}, {second}) = ({}, {bad})", value(g, deep + 1))
        }
        50..=53 => format!("{}.* = C({bad}, 1)", one!(g, "q", "cur", "q")),
        54..=57 => one!(
            g,
            "q = oth",
            "h.p = oth",
            "h = (p: oth, k: 2000)",
            "q = cur",
            "u = buf[..3]",
            "u = s",
            "s = big[..2000]",
            "u = big[..]",
            "s = buf[..]",
            "s = s[1..] ?? s",
            "cells[..] = 2000",
            "cells[1..3] = [5, 2000]",
        ),
        58..=61 => one!(
            g,
            "let _ = setc(q, 2000)",
            "let _ = iset(q, 2000)",
            "let _ = setc(h.p, 2000)",
            "iset(cur, 2000)",
            "q.setc(2000)",
            "let _ = deft(q, 1)",
        ),
        62..=65 => one!(g, "setg(2000)", "g = 2000", "gp = (2000, 1)", "(g, _) = (2000, 1)", "gp = P(2000, 1)"),
        66..=75 if !g.funcs.is_empty() => {
            let f = g.rng.pick(&g.funcs).clone();
            one!(g, format!("{f}(1)"), format!("let _ = {f}(0)"), format!("defer {f}(1)"), format!("defer {f}(2)"))
        }
        76..=79 => one!(g, "defer setc(q, 2000)", "defer iset(cur, 2000)"),
        80..=89 if deep < 2 => {
            let mut text = format!("if {} {{ {} }}", condition(g), attack(g, deep + 1));
            if g.chance(40) {
                text += &format!(" elif {} {{ {} }}", condition(g), attack(g, deep + 1));
            }
            if g.chance(50) {
                text += &format!(" else {{ {} }}", attack(g, deep + 1));
            }
            text
        }
        90..=93 => one!(g, "let _ = d / (0:u32)", "unreachable", "assert false"),
        _ => plain,
    }
}

fn condition(g: &mut Gen) -> String {
    if g.chance(7) {
        return "d / (0:u32) > 1".into();
    }
    one!(
        g,
        "c",
        "d > 0",
        "d < 2",
        "c || d > 1",
        format!("{} < {}", g.place(), one!(g, "5", "12", "y", "2000")),
        "c && d == 1",
        "buf[d & 3] == 0",
    )
}

/// A value that one of its paths leaves.
fn leaving(g: &mut Gen, deep: u32) -> String {
    let (mut away, stays) = (leave(g), number(g));
    if g.chance(25) {
        away = format!("{}\n{away}", attack(g, deep + 1));
    }
    let when = condition(g);
    one!(
        g,
        format!("(if {when} {{ {away} }} else {{ {stays} }})"),
        format!("(if {when} {{ {stays} }} else {{ {away} }})"),
        format!("(cells[{stays}] ?? (if {when} {{ {away} }} else {{ {stays} }}))"),
        format!("(cells[d + 3] ?? (if {when} {{ {away} }} else {{ {stays} }}))"),
    )
}

/// A number that does something where it is computed.
fn value(g: &mut Gen, deep: u32) -> String {
    let how = g.rng.below(100);
    if how < 30 || deep > 2 {
        return number(g);
    }
    match how {
        30..=61 => {
            let last = number(g);
            let often = if g.leaves { 55 } else { 20 };
            let away = g.chance(often).then(|| leave(g));
            let before = if away.is_none() || g.chance(35) { attack(g, deep + 1) } else { "k += 0".into() };
            let given = format!("{before}\n{}", away.unwrap_or(last));
            let other = if g.chance(80) { number(g) } else { format!("{}\n{}", attack(g, deep + 1), number(g)) };
            if g.chance(15) {
                return format!("(if {} {{ {given} }} elif {} {{ {other} }} else {{ {} }})", condition(g), condition(g), number(g));
            }
            format!("(if {} {{ {given} }} else {{ {other} }})", condition(g))
        }
        62..=71 => {
            let of = *g.rng.pick(&["fst", "snd", "bump", "min", "max", "bump"]);
            format!("{of}({}, {})", value(g, deep + 1), value(g, deep + 1))
        }
        72..=75 => format!("early({}, c)", value(g, deep + 1)),
        76..=79 => one!(g, "setc(q, 2000)", "iset(q, 2000)", "deft(q, d)", "setc(cur, 2000)"),
        80..=83 => "setg(2000)".into(),
        84..=89 if !g.funcs.is_empty() => format!("{}(1)", g.rng.pick(&g.funcs)),
        90..=94 => format!("({} {} {})", value(g, deep + 1), one!(g, "+", "-", "&"), one!(g, "1", "7", "3")),
        _ => format!("(cells[{}] ?? {})", value(g, deep + 1), value(g, deep + 1)),
    }
}

/// What is read below what was compared.
#[derive(Clone, Copy, PartialEq)]
enum Reads {
    Buf,
    /// `buf` one further on
    Next,
    /// The slice of the function's own, `u`, and its parameter, `s`
    Own,
    Given,
}

/// What is true where `index` is one of `buf` or of a slice.
fn guard(g: &mut Gen, index: &str) -> (String, Reads) {
    match g.rng.below(100) {
        0..=44 => {
            let says = one!(g, format!("{index} < 12"), format!("12 > {index}"), format!("{index} <= 11"), format!("!({index} >= 12)"));
            (says, Reads::Buf)
        }
        45..=59 => {
            let end = g.place();
            let says = one!(
                g,
                format!("{index} < {end} && {end} <= 12"),
                format!("{end} <= 12 && {index} < {end}"),
                format!("{index} <= {end} && {end} < 12"),
            );
            (says, Reads::Buf)
        }
        60..=69 => (format!("{index} + 1 < 12"), Reads::Next),
        70..=84 => (format!("{index} < u.len"), Reads::Own),
        85..=91 => (format!("{index} < s.len"), Reads::Given),
        _ => (format!("{index} < 12 && {} < 100000", value(g, 1)), Reads::Buf),
    }
}

/// A use of an index that needs what was compared.
fn uses(g: &mut Gen, index: &str, how: Reads) -> String {
    let v = g.name("v");
    let of = match how {
        Reads::Next => {
            return one!(
                g,
                format!("r += buf[{index} + 1] as u32"),
                format!("r += buf[{index}] as u32"),
                format!("{index} += 1\nr += buf[{index}] as u32")
            )
        }
        Reads::Buf => {
            return match g.rng.below(100) {
                0..=39 => format!("r += buf[{index}] as u32"),
                40..=49 => format!("r += rd({index})"),
                50..=59 => format!("let {v}: u32#12 = {index}\nr += buf[{v}] as u32"),
                60..=65 => format!("r += buf[{index}..12].len"),
                66..=71 => format!("r += buf[{index}..].len + buf[..{index}].len"),
                72..=77 => format!("defer rd({index})"),
                78..=83 => format!("buf[{index}] = 0"),
                84..=87 => format!("let {v} = {index} + 1\nr += buf[{v} - 1] as u32"),
                88..=91 => format!("buf[{index}] += (({}) & 0) as u8", value(g, 1)),
                92..=95 => format!("let {v} = ({index}, {})\nr += buf[{v}.0] as u32", value(g, 1)),
                _ => format!("let {v} = [{index}, {}]\nr += buf[{v}[0]] as u32", value(g, 1)),
            }
        }
        Reads::Own => "u",
        Reads::Given => "s",
    };
    one!(
        g,
        format!("r += {of}[{index}] as u32"),
        format!("r += {of}[{index}..].len"),
        format!("r += {of}[{index}..{of}.len].len"),
        format!("r += {of}[..{index} + 1].len"),
        format!("let {v} = {of}[{index}]"),
    )
}

fn statements(g: &mut Gen, count: usize, deep: u32) -> Vec<String> {
    let mut out = Vec::new();
    for _ in 0..count {
        if g.left == 0 {
            break;
        }
        g.left -= 1;
        out.push(statement(g, deep));
    }
    if out.is_empty() {
        out.push("k += 0".into());
    }
    out
}

/// The hot place is an index again, or this path ends.
fn put_right(g: &mut Gen) -> String {
    let (hot, back) = (g.hot.clone(), g.back());
    let how = g.rng.below(100);
    if !["x", "y", "k"].contains(&hot.as_str()) && !g.frames.is_empty() && how < 60 {
        return one!(g, back, back, leave(g));
    }
    match how {
        0..=44 => one!(g, format!("{hot} = z0"), format!("{hot} = z1")),
        45..=64 if !g.frames.is_empty() => back.into(),
        65..=74 if !g.frames.is_empty() => leave(g),
        45..=74 => format!("{hot} = z1"),
        75..=79 => one!(g, format!("{hot} = 3"), format!("{hot} = d & 7")),
        _ => one!(g, format!("assert {hot} < 12"), format!("{back} when {hot} >= 12")),
    }
}

/// A block with what is around it: a `do`, a loop, or an `if`.
fn blocked(g: &mut Gen, around: Option<Around>, inner: impl FnOnce(&mut Gen) -> Vec<String>) -> String {
    let label = matches!(around, Some(Around::Do | Around::Loop)) && g.chance(45);
    let label = label.then(|| g.name("lb"));
    let funcs = g.funcs.len();
    g.frames.extend(around.map(|around| (label.clone(), around)));
    let body = inner(g).join("\n");
    if around.is_some() {
        g.frames.pop();
    }
    // (a function is declared in its block)
    g.funcs.truncate(funcs);
    let label = label.map_or(String::new(), |label| format!(" {label}"));
    let back = g.back();
    match around {
        Some(Around::Do) => format!("do{label} {{\n{body}\n}}"),
        Some(Around::Loop) => format!("loop{label} {{\n{back} when tick()\n{body}\nbreak when d < 9\n}}"),
        Some(Around::While) => format!("while {} {{\n{back} when tick()\n{body}\n}}", condition(g)),
        Some(Around::For) => {
            let (i, count) = (g.name("i"), one!(g, "1", "2", "3", "d & 3", format!("({} & 3)", value(g, 1))));
            format!("for {i} in {count} {{\n{body}\n}}")
        }
        None => format!("if {} {{\n{body}\n}}", condition(g)),
    }
}

/// The hot place is spoilt and put right again: a path that leaves between
/// the two is what matters.
fn dirty(g: &mut Gen, deep: u32) -> String {
    use Around::*;
    let around = *g.rng.pick(&[Some(Do), Some(Do), Some(Do), Some(Do), Some(Do), Some(Loop), Some(For), None]);
    blocked(g, around, |g| {
        let before = std::mem::replace(&mut g.leaves, true);
        let mut body = Vec::new();
        for _ in 0..*g.rng.pick(&[1, 1, 2]) {
            body.push(if g.chance(75) { attack(g, 1) } else { statement(g, deep + 1) });
        }
        g.leaves = before;
        if g.chance(35) {
            let does = if g.frames.is_empty() { attack(g, 2) } else { leave(g) };
            body.push(format!("if {} {{ {does} }}", condition(g)));
        }
        body.push(put_right(g));
        if g.chance(25) {
            body.insert(0, put_right(g));
        }
        body
    })
}

fn statement(g: &mut Gen, deep: u32) -> String {
    if deep < 3 && g.chance(28) {
        return dirty(g, deep);
    }
    match g.rng.below(100) {
        _ if deep > 3 => attack(g, 0),
        42..=49 => {
            let (v, given) = (g.name("k"), value(g, 0));
            format!("let {v}: u32 = {given}\nk = {v}")
        }
        50..=53 => format!("{} = {}", g.aimed(), value(g, 0)),
        54..=57 if !g.nested && g.funcs.len() < 2 && g.chance(50) => {
            let f = g.name("fn");
            let frames = std::mem::take(&mut g.frames);
            g.nested = true;
            let mut body = statements(g, 2, 3);
            if g.chance(40) {
                body.push(format!("if v_ > 1 {{ {f}(v_ - 1) }}"));
            }
            g.nested = false;
            g.frames = frames;
            g.funcs.push(f.clone());
            format!("func {f}(v_: u32) -> u32 {{\nreturn 0 when tick()\n{}\nreturn 3\n}}", body.join("\n"))
        }
        54..=71 => {
            use Around::*;
            let around = *g.rng.pick(&[Do, Do, Loop, While, For, For]);
            blocked(g, Some(around), |g| {
                let count = g.rng.range(1, 3) as usize;
                let mut body = statements(g, count, deep + 1);
                if g.chance(40) {
                    let at = g.rng.below(body.len() + 1);
                    let way = format!("if {} {{ {} }}", condition(g), leave(g));
                    body.insert(at, way);
                }
                body
            })
        }
        72..=81 => {
            let mut text = blocked(g, None, |g| {
                let mut body = statements(g, 2, deep + 1);
                if g.chance(20) {
                    body.push(leave(g));
                }
                body
            });
            let funcs = g.funcs.len();
            if g.chance(35) {
                text += &format!(" elif {} {{\n{}\n}}", condition(g), statements(g, 1, deep + 1).join("\n"));
                g.funcs.truncate(funcs);
            }
            if g.chance(35) {
                text += &format!(" else {{\n{}\n}}", statements(g, 1, deep + 1).join("\n"));
                g.funcs.truncate(funcs);
            }
            text
        }
        82..=91 => proof(g, deep),
        _ => attack(g, 0),
    }
}

/// The steps of a proof of more than one, and the use that needs them.
fn steps(g: &mut Gen, i: &str) -> (Vec<String>, String) {
    let j = &g.place();
    let (v, w, z) = (&g.name("v"), &g.name("v"), &g.name("v"));
    let below = format!("assert {i} < 12");
    let of = |steps: &[String]| steps.to_vec();
    match g.rng.below(30) {
        0 => (of(&[format!("assert {j} <= 12"), format!("assert {i} < {j}")]), format!("r += buf[{i}] as u32")),
        1 => (of(&[format!("assert {i} < {j}"), format!("assert {j} <= 12")]), format!("r += buf[{i}] as u32")),
        2 => (of(&[format!("assert {j} < 12"), format!("assert {i} <= {j}")]), format!("r += buf[{i}..{j}].len")),
        3 => (
            of(&[format!("assert {i} <= {j} && {j} <= 12"), format!("let {v} = buf[{i}..{j}]"), format!("assert k < {v}.len")]),
            format!("r += {v}[k] as u32"),
        ),
        4 => (
            of(&[format!("assert {i} <= {j} && {j} <= 12"), format!("let {v} = buf[{i}..{j}]"), format!("assert k < {j} - {i}")]),
            format!("r += {v}[k] as u32"),
        ),
        5 => (
            of(&[format!("let {v} = s"), format!("assert {i} < {v}.len")]),
            one!(g, format!("r += s[{i}] as u32"), format!("r += {v}[{i}] as u32")),
        ),
        6 => (
            of(&[format!("assert {i} < s.len"), format!("let {v} = s[{i}..]")]),
            one!(g, format!("r += {v}[0] as u32"), format!("r += s[s.len - {v}.len] as u32")),
        ),
        7 => (of(&[below, format!("let {v}: u32#12 = {i}")]), format!("r += buf[{v}] as u32 + buf[{i}] as u32")),
        8 => (of(&[format!("let {v} = min({i}, 11)"), format!("let {w} = min({v}, {j})")]), format!("r += buf[{w}] as u32")),
        9 => (of(&[format!("let {v} = {i} & 7"), format!("let {w} = max({v}, {} & 7)", value(g, 1))]), format!("r += buf[{w}] as u32")),
        10 => (of(&[format!("let {v} = {i} % 12")]), format!("r += buf[{v}] as u32")),
        11 => (of(&[format!("assert {i} >= 3"), format!("assert {i} < 15")]), format!("r += buf[{i} - 3] as u32")),
        12 => (of(&[format!("assert {j} >= {i}"), format!("assert {j} - {i} < 12")]), format!("r += buf[{j} - {i}] as u32")),
        13 => (of(&[format!("buf[{i}..] = 0")]), format!("r += buf[{i}..].len")),
        14 => (
            of(&[format!("buf[{i}..{j}] = 0")]),
            one!(g, format!("r += buf[{i}..{j}].len"), format!("r += buf[{i}..].len"), format!("r += buf[..{j}].len")),
        ),
        15 => (of(&[format!("buf[{i}..{j}] = buf[{i}..{j}]")]), one!(g, format!("r += buf[{i}..{j}].len"), format!("r += buf[..{j}].len"))),
        16 => (of(&[format!("let {v}: R = (min({i}, 11), {})", value(g, 1))]), format!("r += buf[{v}.n] as u32")),
        17 => {
            (of(&[format!("let {v}: R = (3, 1)"), below, format!("{v} = (m: {}, n: {i})", value(g, 1))]), format!("r += buf[{v}.n] as u32"))
        }
        18 => (of(&[format!("let {v}: *R = &({i} & 7, {})", value(g, 1))]), format!("r += buf[{v}.n] as u32")),
        19 => (
            of(&[below, format!("let {v}: *[2]u32#12 = &[{i}, {} & 7]", value(g, 1))]),
            format!("r += buf[{v}[0]] as u32 + buf[{v}[1]] as u32"),
        ),
        20 => (
            of(&[format!("let {v} = q"), format!("assert {v}.at < 12")]),
            one!(g, "r += buf[q.at] as u32", format!("r += buf[{v}.at] as u32")),
        ),
        21 => (
            of(&[format!("let {v} = {i}"), format!("assert {v} < 12")]),
            one!(g, format!("r += buf[{i}] as u32"), format!("r += buf[{v}] as u32")),
        ),
        22 => (of(&[below, format!("{j} = {i}")]), format!("r += buf[{j}] as u32")),
        23 => (
            of(&[below, format!("let {v}: P = ({i}, {})", value(g, 1)), format!("let {w} = {v}.a + {v}.b")]),
            format!("r += buf[{v}.a] as u32"),
        ),
        24 => (of(&[format!("let {v} = {i} as i32"), format!("assert {v} >= 0 && {v} < 12")]), format!("r += buf[{v} as u32] as u32")),
        25 => (
            of(&[format!("let {v} = {i} as u8"), format!("assert {v} < 12")]),
            one!(g, format!("r += buf[{v}] as u32"), format!("r += buf[{i}] as u32")),
        ),
        26 => (of(&[below]), format!("for {v} in {i} {{\n{}\nr += buf[{v}] as u32\n}}", attack(g, 0))),
        27 => (
            of(&[format!("assert {i} <= u.len"), format!("let {v} = u[{i}..]")]),
            format!("for {w} in {v} {{\n{}\nr += {w} as u32\n}}", attack(g, 0)),
        ),
        // (a value read whole is read in each of its parts)
        28 => (
            of(&[format!("assert {i} < 12"), format!("let {v} = q.*")]),
            one!(g, format!("r += buf[{v}.at] as u32"), format!("assert {v}.n < 12\nr += buf[q.n] as u32")),
        ),
        _ => (
            of(&[format!("assert {i} <= s.len"), format!("let {v} = s[..{i}]")]),
            format!("for {z}, {w} in {v} {{\n{}\nr += s[{z}] as u32 + {w} as u32\n}}", attack(g, 0)),
        ),
    }
}

/// A comparison, what stands after it, and an index that needs it.
fn proof(g: &mut Gen, deep: u32) -> String {
    let index = g.hot.clone();
    let back = g.back();
    let funcs = g.funcs.len();
    if g.chance(38) {
        // Several steps, with what may end one between them
        let (steps, last) = steps(g, &index);
        let mut out = Vec::new();
        for step in steps {
            out.push(step);
            if g.chance(20) {
                out.push(dirty(g, deep + 1));
            } else {
                let count = *g.rng.pick(&[0, 0, 1, 1]);
                out.extend(statements(g, count, deep + 1));
            }
        }
        out.push(last);
        return out.join("\n");
    }
    let (says, how) = guard(g, &index);
    let mut body = if g.chance(40) {
        vec![dirty(g, deep + 1)]
    } else {
        let count = *g.rng.pick(&[0, 1, 1, 2]);
        statements(g, count, deep + 1)
    };
    body.push(uses(g, &index, how));
    let body = body.join("\n");
    let which = g.rng.below(100);
    let mut text = match which {
        0..=29 => format!("assert {says}\n{body}"),
        30..=54 => format!("{back} when !({says})\n{body}"),
        55..=74 => format!("if {says} {{\n{body}\n}}"),
        75..=84 => format!("if !({says}) {{ {} }}\n{body}", leave(g)),
        85..=91 => format!("while {says} {{\n{back} when tick()\n{body}\n}}"),
        _ => format!("if c && ({says}) {{\n{body}\n}} else {{\n{}\n}}", statements(g, 1, deep + 1).join("\n")),
    };
    if g.chance(30) {
        text += &format!("\n{}", uses(g, &index, how));
    }
    if which >= 55 && !(75..=84).contains(&which) {
        g.funcs.truncate(funcs);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_writes_one_program() {
        let (a, b) = (program(&mut Rng::of(7, 3)), program(&mut Rng::of(7, 3)));
        assert_eq!(a, b);
        assert!(a.starts_with(MARK));
        assert_ne!(a, program(&mut Rng::of(7, 4)));
    }
}
