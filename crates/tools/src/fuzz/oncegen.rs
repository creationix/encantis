//! Writes programs of what is read once, and when: a loop over a range, a
//! count, a fill, a copy and a store whose operands are written while they
//! run (`loops`), and two operands of one construct, the second of which
//! writes what the first has read (`operands`).
//!
//! No proof is needed: what is indexed at run time is a many-pointer. So
//! both compilers accept every program, and what is compared is the bytes
//! and what the exports give. Of two operands there is more to say than
//! that two compilers agree: they are computed from left to right, so the
//! construct gives what it gives where each was computed in a `let` before
//! it, which a test asserts (`operands`).

use super::rng::{one, Rng};

/// The first line of every program written here.
pub const MARK: &str = "// each operand is read once, where it stands: a test fails where one is read later\n";

pub fn program(rng: &mut Rng) -> String {
    if rng.chance(35) {
        return operands(rng);
    }
    loops(rng)
}

// ------------------------------------------------ ranges and what runs in them

/// An element type: its name, values of it, and `v` of it as a `u32`.
/// (No value is cut to its type: a fill leaves that out, by a decision, and
/// the bytes would differ.)
struct Element {
    name: &'static str,
    values: &'static [&'static str],
    read: &'static str,
    /// The first value of its data, and what element `z` starts as: `%`
    /// is a number of the data's own
    first: &'static str,
    starts: &'static str,
}

const ELEMENTS: [Element; 8] = [
    Element {
        name: "u8",
        values: &["3", "(x & 255) as u8", "(i & 7) as u8"],
        read: "v as u32",
        first: "1:u8",
        starts: "((z * % + 1) & 255) as u8",
    },
    Element { name: "u16", values: &["300", "(x & 255) as u16"], read: "v as u32", first: "1:u16", starts: "(z * % + 1) as u16" },
    Element { name: "u32", values: &["7", "x", "i", "2000"], read: "v", first: "1:u32", starts: "z * % + 1" },
    Element { name: "u64", values: &["7", "x", "5000000000"], read: "(v & 0xffffff) to u32", first: "1:u64", starts: "(z * % + 1) as u64" },
    Element {
        name: "i16",
        values: &["-3", "((x & 255) as i16)"],
        read: "((v as i32) as u32)",
        first: "1:i16",
        starts: "(z * % + 1) as i16",
    },
    Element { name: "E", values: &["E(1, x)", "E(x, i)", "E(i, 2)"], read: "(v.a * 3 + v.b)", first: "E(1, 1)", starts: "E(z * %, z + 1)" },
    Element {
        name: "F",
        values: &["F(x as u8, i, 5)", "F(1, 2, 3)"],
        read: "(v.k as u32 * 5 + v.l * 3 + v.m)",
        first: "F(1, 1, 1)",
        starts: "F(z as u8, z * %, z + 2)",
    },
    Element {
        name: "[3]u32",
        values: &["[1, x, i]", "[i, 2, x]"],
        read: "(v[0] + v[1] * 3 + v[2] * 5)",
        first: "[1:u32, 1, 1]",
        starts: "[z * %, z, z + 1]",
    },
];

/// The numbers and the pointers that an operand is read from.
const NUMBERS: [&str; 10] = ["i", "j", "t.0", "a[1]", "e.a", "g", "q.a", "h.q.a", "x", "sl.len"];
const POINTERS: [&str; 6] = ["m", "h.m", "n", "gm", "q2.*", "sl.ptr"];

struct Gen<'r> {
    rng: &'r mut Rng,
    element: &'static Element,
    /// The places that the statement being written has read
    used: Vec<String>,
}

impl Gen<'_> {
    fn chance(&mut self, percent: u32) -> bool {
        self.rng.chance(percent)
    }

    fn place(&mut self) -> String {
        let of: &[&str] = if self.chance(60) { &NUMBERS } else { &["i", "j"] };
        self.rng.pick(of).to_string()
    }

    fn pointer(&mut self) -> String {
        self.rng.pick(&["m", "m", "m", "h.m", "n", "gm", "q2.*", "sl.ptr"]).to_string()
    }
}

fn small(g: &mut Gen) -> String {
    one!(g, "0", "1", "2", "3", "5", "6", "i", "j")
}

/// A write of a place that an operand was read from.
fn attack(g: &mut Gen) -> String {
    let at = if !g.used.is_empty() && g.chance(70) { g.rng.pick(&g.used).clone() } else { g.place() };
    let pointer = POINTERS.contains(&at.as_str());
    let to = if pointer { one!(g, "m2", "m2", "m") } else { small(g) };
    let whole = g.chance(35);
    match at.as_str() {
        "sl.ptr" | "sl.len" if g.chance(40) => return one!(g, "sl = s2", "sl = s2", "sl = m2[..4]"),
        "t.0" if whole => return format!("t = ({to}, 9)"),
        "a[1]" if whole => return format!("a = [1, {to}, 2]"),
        "e.a" if whole => return format!("e = E({to}, 9)"),
        "q.a" | "h.q.a" if whole => return one!(g, format!("q.* = E({to}, 1)"), "q = q3", "h = (m: m2, q: q3)", format!("stq(q, {to})")),
        "g" | "gm" if whole => return "gset()".into(),
        "i" | "j" | "m" | "x" if whole => {
            let to = small(g);
            return one!(g, format!("nset({to})"), format!("defer nset({to})"), format!("nset({to})"));
        }
        "h.m" if whole => return "h = (m: m2, q: q3)".into(),
        _ => {}
    }
    if !pointer && g.chance(20) {
        return format!("{at} {} 1", one!(g, "+=", "-=", "^="));
    }
    format!("{at} = {to}")
}

fn writes(g: &mut Gen) -> String {
    let attack = attack(g);
    match g.rng.below(100) {
        _ if attack.starts_with("defer") => attack,
        0..=49 => attack,
        50..=74 => format!("if {} {{ {attack} }}", one!(g, "c", "x < 5", "i < j", "r > 9")),
        _ => format!("{attack}\n{}", self::attack(g)),
    }
}

/// A number: a place, or one that is computed while a write runs.
fn number(g: &mut Gen, deep: bool) -> String {
    let at = g.place();
    g.used.push(at.clone());
    match g.rng.below(100) {
        _ if !deep => at,
        0..=44 => at,
        45..=54 => format!("({at} + 1)"),
        55..=61 => one!(g, "2", "3", "0"),
        62..=89 => {
            let other = number(g, false);
            format!("(if {} {{ {}\n{other} }} else {{ {at} }})", one!(g, "c", "x < 5"), writes(g))
        }
        _ => format!("{}({at}, {})", one!(g, "min", "max", "fst", "snd", "isnd"), number(g, false)),
    }
}

fn base(g: &mut Gen) -> String {
    let at = g.pointer();
    g.used.push(at.clone());
    if g.chance(18) {
        return format!("(if c {{ {}\n{at} }} else {{ {} }})", writes(g), g.pointer());
    }
    at
}

/// A range of memory. What is assigned to starts with a name (`target`).
fn range(g: &mut Gen, target: bool) -> String {
    let of = if target { g.pointer() } else { base(g) };
    g.used.push(of.clone());
    let from = number(g, true);
    let to = if g.chance(45) && from.len() < 12 {
        format!("{from} + {}", one!(g, "3", "4", "(x & 3)", number(g, false)))
    } else {
        number(g, true)
    };
    if g.chance(20) {
        return format!("{of}[..{to}]");
    }
    format!("{of}[{from}..{to}]")
}

/// A value of the element's type, which may write on its way.
fn element(g: &mut Gen, percent: u32) -> String {
    let mut value = g.rng.pick(g.element.values).to_string();
    if g.chance(40) {
        value = format!("(if c {{ {}\n{value} }} else {{ {value} }})", writes(g));
    }
    if !matches!(g.element.name, "E" | "F" | "[3]u32") || !g.chance(percent) {
        return value;
    }
    let (a, b, c) = (number(g, true), number(g, true), number(g, true));
    match g.element.name {
        "E" => format!("E({a}, {b})"),
        "F" => format!("F(({a}) as u8, {b}, {c})"),
        _ => format!("[{a}, {b}, {c}]"),
    }
}

fn statement(g: &mut Gen, at: usize) -> String {
    g.used.clear();
    let read = g.element.read;
    match g.rng.below(100) {
        0..=49 => {
            let over = if g.chance(85) { range(g, false) } else { one!(g, "sl", "n5", "q5") };
            if over == "sl" {
                g.used.extend(["sl.len".into(), "sl.ptr".into()]);
            }
            let counts = g.chance(35);
            let mut body = vec![format!("r = r * 3 + {read}{}", if counts { " + z" } else { "" }), "return r when tick()".to_string()];
            let place = g.rng.below(3);
            body.insert(place, writes(g));
            if g.chance(20) {
                let place = g.rng.below(4);
                body.insert(place, one!(g, "continue when x == 3", "break when r > 100000", "continue when i == 2"));
            }
            format!("for {}v in {over} {{\n{}\n}}", if counts { "z, " } else { "" }, body.join("\n"))
        }
        50..=59 => format!("for z in {} {{\nr = r * 3 + z\nreturn r when tick()\n{}\n}}", number(g, true), writes(g)),
        60..=71 => {
            let value = element(g, 40);
            format!("{} = {value}", range(g, true))
        }
        72..=83 => format!("{} = {}", range(g, true), one!(g, range(g, false), range(g, false), "sl", "n5[0..3]")),
        84..=93 => {
            let value = element(g, 60);
            let of = g.pointer();
            g.used.push(of.clone());
            format!("{of}[{} & 7] = {value}", number(g, true))
        }
        _ => {
            let name = format!("w{at}");
            let of = named(read, "v", &name);
            format!("let {name} = {}[{} & 7]\nr = r * 3 + {of}", base(g), number(g, true))
        }
    }
}

/// A text with one name in the place of another.
fn named(text: &str, from: &str, to: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    for c in text.chars().chain([' ']) {
        if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        out.push_str(if word == from { to } else { &word });
        word.clear();
        out.push(c);
    }
    out.pop();
    out
}

fn loops(rng: &mut Rng) -> String {
    let element = &ELEMENTS[rng.below(ELEMENTS.len())];
    let g = &mut Gen { rng, element, used: Vec::new() };
    let count = *g.rng.pick(&[1, 1, 2]);
    let body = (0..count).map(|at| statement(g, at)).collect::<Vec<_>>().join("\n");
    let Element { name: t, read, first, starts, .. } = element;
    let (one, two) = (starts.replace('%', "7"), starts.replace('%', "11"));
    let mut text = format!(
        "{MARK}type E = (a: u32, b: u32)
type F = (k: u8, l: u32, m: u32)
type H = (m: [*]mut {t}, q: *mut E)
data d1 = mut [{first}; 64]
data d2 = mut [{first}; 64]
data qe = mut E(2, 5)
data qf = mut E(4, 6)
data mm: *mut [1][*]mut {t} = mut [d1.ptr]
global g: u32 = 2
global gm: [*]mut {t} = d1.ptr
global fuel: u32 = 30
func tick() -> bool {{
  fuel -= 1
  return fuel == 0
}}
func gset() {{
  g = 5
  gm = d2.ptr
}}
func stq(q: *mut E, v: u32) {{ q.a = v }}
func fst(u: u32, w: u32) -> u32 => u
func snd(u: u32, w: u32) -> u32 => w
inline func isnd(u: u32, w: u32) -> u32 => w
func f(m: [*]mut {t}, m2: [*]mut {t}, i: u32, j: u32, x: u32, c: bool, q: *mut E, q3: *mut E, q2: *mut [*]mut {t}) -> u32 {{
let r: u32 = 0
let t: (u32, u32) = (i ^ 1, 8)
let a: [3]u32 = [8, j ^ 1, 9]
let e: E = (i ^ 2, 9)
let h: H = (m: m, q: q)
let n = m
let sl: []mut {t} = m[0..5]
let s2: []mut {t} = m2[1..4]
let n5: []mut {t} = m[2..6]
let q5: []mut {t} = d1[..4]
func nset(v: u32) {{
  i = v
  j = v + 1
  m = m2
}}
{body}
return r + i * 1009 + j * 2003 + t.0 * 77 + a[1] * 79 + e.a * 83 + sl.len * 7
}}
func sum() -> u32 {{
  let r: u32 = 0
  for v in d1 {{ r = r * 3 + {read} }}
  for v in d2 {{ r = r * 3 + {read} }}
  return r + qe.a * 3 + qf.a * 5 + g * 7
}}
func go(i: u32, j: u32, x: u32, c: bool) -> u32 {{
  fuel = 30
  g = 2
  gm = d1.ptr
  mm[0] = d1.ptr
  qe.* = E(2, 5)
  qf.* = E(4, 6)
  for z in 64 {{
    d1[z] = {one}
    d2[z] = {two}
  }}
  let r = f(d1.ptr, d2.ptr, i, j, x, c, qe, qf, &mm[0])
  return r * 31 + sum()
}}
"
    );
    for run in 0..8 {
        let (i, j, x) = (g.rng.below(4), 3 + g.rng.below(4), g.rng.below(8));
        text += &format!("export func go{run}() -> u32 => go({i}, {j}, {x}, {})\n", run % 2 == 0);
    }
    text
}

// ------------------------------------------------ two operands of one construct

const HEAD: &str = "type C = (at: u32, n: u32)
type H = (p: *mut C, k: u32)
type P = (a: u32, b: u32)
data cur = mut C(5, 9)
data oth = mut C(11, 13)
data w1 = mut [1:u32, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
data w2 = mut [101:u32, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112]
data dd = mut [0:u32; 16]
global g: u32 = 5
func f2(a: u32, b: u32) -> u32 => a * 31 + b
func f3(a: u32, b: u32, c: u32) -> u32 => a * 961 + b * 31 + c
inline func i2(a: u32, b: u32) -> u32 => a * 31 + b
inline func irev(a: u32, b: u32) -> u32 => b + a * 31
inline func idup(a: u32, b: u32) -> u32 => a * 31 + b + a
inline func ione(a: u32, b: u32) -> u32 => b * 3
inline func iwr(a: u32, b: u32) -> u32 {
  a += b
  b = a * 3
  return a + b
}
inline func iblk(a: u32, b: u32) -> u32 {
  let z = b
  return z + a * 31
}
func two(a: u32, b: u32) -> (u32, u32) => (a, b)
inline func itwo(a: u32, b: u32) -> (u32, u32) => (b, a)
func sl(s: []u32) -> u32 => s.len * 1000 + (s[0] ?? 0)
func big64(a: u64, b: u64) -> u32 => ((a * 31 + b) & 0xffffff) to u32
func by(a: u8, b: u8) -> u32 => a as u32 * 31 + b as u32
func dsum() -> u32 {
  let r: u32 = 0
  for v in dd { r = r * 3 + v }
  for v in w1 { r = r * 3 + v }
  for v in w2 { r = r * 3 + v }
  return r
}
func reset() {
  cur.* = C(5, 9)
  oth.* = C(11, 13)
  g = 5
  for i in 16 { dd[i] = 0 }
  for i in 12 {
    w1[i] = i + 1
    w2[i] = i + 101
  }
}
";

/// What the first operand reads, and what writes it.
const READS: [(&str, &str); 24] = [
    ("x", "x = 7"),
    ("t.0", "t.0 = 7"),
    ("t.0", "t = (7, 8)"),
    ("a[1]", "a[1] = 7"),
    ("s.len", "s.len = 7"),
    ("s.len", "s = w2[..7]"),
    ("s.ptr[0]", "s = w2[..7]"),
    ("s.ptr[2]", "s.ptr[2] = 7"),
    ("q.at", "q.at = 7"),
    ("q.at", "q = oth"),
    ("q.*.at", "q.* = C(7, 8)"),
    ("h.p.at", "q.at = 7"),
    ("h.p.at", "h.p = oth"),
    ("g", "g = 7"),
    ("(b as u32)", "b = 7"),
    ("(y to u32)", "y = 7"),
    ("(k as u32)", "k = 7"),
    ("(x + 1)", "x = 7"),
    ("(x & 15)", "x = 7"),
    ("q.n", "q.n = 7"),
    ("(x, t.1).0", "x = 7"),
    ("(if c { x } else { x + 1 })", "x = 7"),
    ("min(x, 9)", "x = 7"),
    ("(&w1[x & 3]).*", "x = 2"),
];

/// The second operand: `%W` is the write, `%V` its value.
const SECONDS: [&str; 4] = [
    "(if c { %W\n %V } else { %V })",
    "w(%V)",
    "(if c && (if c { %W\n true } else { false }) { %V } else { %V })",
    "(s.ptr[..1][9] ?? (if c { %W\n %V } else { %V }))",
];

/// What the two are operands of: `%A` and `%B`. Its value is `r`.
const CONSTRUCTS: &[&str] = &[
    "let r = %A + %B",
    "let r = %A - %B",
    "let r = %A * %B",
    "let r = %A & %B",
    "let r = %A | %B",
    "let r = %A ^ %B",
    "let r = %A << (%B & 7)",
    "let r = (%A * 1000) >> (%B & 7)",
    "let r = (%A * 1000) / (%B | 1)",
    "let r = (%A * 1000) % (%B | 1)",
    "let r = if %A < %B { 1:u32 } else { 2 }",
    "let r = if %A >= %B { 1:u32 } else { 2 }",
    "let r = if %A == %B { 1:u32 } else { 2 }",
    "let r: u32 = 1\nr += %A * 31 + %B",
    "let r = min(%A, %B)",
    "let r = max(%A, %B)",
    "let r = min(%A * 100, 90) + %B",
    "let r = f2(%A, %B)",
    "let r = f3(%A, %B, %A)",
    "let r = f3(1, %A, %B)",
    "let r = (%A).f2(%B)",
    "let r = i2(%A, %B)",
    "let r = irev(%A, %B)",
    "let r = idup(%A, %B)",
    "let r = ione(%A, %B)",
    "let r = iwr(%A, %B)",
    "let r = iblk(%A, %B)",
    "let r = (%A).irev(%B)",
    "let r = i2(i2(%A, %B), %A)",
    "let r = irev(irev(%A, 1), %B)",
    "let r = n2(%A, %B)",
    "let u = (%A, %B)\nlet r = u.0 * 31 + u.1",
    "let r = (%A, %B).0",
    "let r = (%A, %B).1",
    "let u = P(b: %A, a: %B)\nlet r = u.a * 31 + u.b",
    "let u: P = (b: %A, a: %B)\nlet r = u.a * 31 + u.b",
    "let u = ((1:u32, %A), (%B, 2:u32))\nlet r = u.0.1 * 31 + u.1.0",
    "let u = [%A, %B]\nlet r = u[0] * 31 + u[1]",
    "let u = &[%A, %B]\nlet r = u[0] * 31 + u[1]",
    "let u: *[2]u32 = &[%A, %B]\nlet r = u[0] * 31 + u[1]",
    "let u: *P = &(%A, %B)\nlet r = u.a * 31 + u.b",
    "let u: *P = &(b: %A, a: %B)\nlet r = u.a * 31 + u.b",
    "let u: *[2](u32, u32) = &[(%A, 1), (%B, 2)]\nlet r = u[0].0 * 31 + u[1].0",
    "let u: []u32 = &[%A, %B]\nlet r = u.ptr[0] * 31 + u.ptr[1]",
    "let r = sl(&[%A, %B]) + f2(%A, 1)",
    "let (i, j) = (%A, %B)\nlet r = i * 31 + j",
    "let i: u32\nlet j: u32\n(i, j) = (%A, %B)\nlet r = i * 31 + j",
    "(x, y2) = (%A, %B)\nlet r = x * 31 + y2",
    "let (i, j) = two(%A, %B)\nlet r = i * 31 + j",
    "let (i, j) = itwo(%A, %B)\nlet r = i * 31 + j",
    "x = %A * 31 + %B\nlet r = x",
    "x += %B\nlet r = x + %A",
    "t.0 = %A * 31 + %B\nlet r = t.0 * 7 + t.1",
    "a[1] = %A * 31 + %B\nlet r = a[0] + a[1] * 7 + a[2] * 3",
    "q.at = %A * 31 + %B\nlet r = q.at * 7 + cur.at * 31 + oth.at",
    "g = %A * 31 + %B\nlet r = g",
    "s.ptr[%A & 7] = %B\nlet r = dsum()",
    "s.ptr[%A & 7] += %B\nlet r = dsum()",
    "dd[%A & 15] = %B\nlet r = dsum()",
    "q.* = C(%A, %B)\nlet r = cur.at * 7 + cur.n * 3 + oth.at * 31 + oth.n",
    "let r = w1[(%A & 3) + (%B & 3)]",
    "let r = s[%B] ?? (%A)",
    "let r = (s[%A] ?? 99) * 31 + %B",
    "let u = w1[(%A & 3)..4 + (%B & 3)]\nlet r = sl(u)",
    "let r = sl(w1[(%A & 3)..4 + (%B & 3)]) + %A",
    "let r = sl(s.ptr[(%A & 3)..4 + (%B & 3)])",
    "dd[(%A & 3)..4 + (%B & 3)] = 9\nlet r = dsum()",
    "dd[(%A & 3)..8] = %B\nlet r = dsum()",
    "dd[(%A & 3)..(%A & 3) + 2] = w1[(%B & 3)..(%B & 3) + 2]\nlet r = dsum()",
    "dd[(%A & 3)..(%A & 3) + 2] = [%A, %B]\nlet r = dsum()",
    "dd[..2] = &[%A, %B]\nlet r = dsum()",
    "s.ptr[(%A & 3)..8] = %B\nlet r = dsum()",
    "let r: u32 = 0\nfor i in %A + %B { r += 1 }",
    "let r = big64(%A as u64, %B as u64)",
    "let r = by((%A & 255) as u8, (%B & 255) as u8)",
    "let r = ((%A as u64) * 31 + (%B as u64)) to u32",
    "let r = if %A < 6 && %B > 2 && %A < 6 { 1:u32 } else { 2 }",
    "let r = if %A > 6 || %B > 9 || %A > 6 { 1:u32 } else { 2 }",
    "let u = [%A * 31 + %B; 3]\nlet r = u[0] * 7 + u[1] * 3 + u[2]",
    "let r = (%A * 7 + %B) * 7 + %A",
    "let r = (if %A > 6 { %B } else { %B + 1 }) + %A",
    "let r = %A * 31 + (s[%B] ?? %A)",
    "let r = (%A as u8) as u32 * 31 + (%B as u8) as u32",
    "let r = (%A as i32 * -3 + %B as i32) as u32",
    "let r = if c {\nlet z = %A\n%B + z * 31\n} else { %A * 31 + %B }",
];

/// Whether a construct computes each operand once, the first one first: a
/// `let` of each before it gives the same then. Not where the construct
/// itself reads a part of what the second one writes, or stores through it.
fn computed_once(construct: &str, write: &str) -> bool {
    let once = |operand: &str| construct.matches(operand).count() <= 1;
    let in_order = construct.find("%A").is_none_or(|first| Some(first) < construct.find("%B"));
    let written = &write[..1];
    let reads = construct.contains(&format!("{written}.")) || construct.contains(&format!("{written}["));
    once("%A") && once("%B") && in_order && !reads && !construct.contains("; 3]")
}

fn operands(rng: &mut Rng) -> String {
    let construct = *rng.pick(CONSTRUCTS);
    let (read, write) = *rng.pick(&READS);
    let value = *rng.pick(&["(3:u32)", "(x + 2)"]);
    let second = rng.pick(&SECONDS).replace("%W", write).replace("%V", value);
    let form = |name: &str, first: &str, second: &str, before: &str| {
        let body = construct.replace("%A", first).replace("%B", second);
        // (a function that writes what is captured, where one is called)
        let mut nested = String::new();
        if second.starts_with("w(") || before.contains("w(") {
            nested += &format!("func w(v: u32) -> u32 {{\nif c {{ {write} }}\nreturn v\n}}\n");
        }
        if construct.contains("n2(") {
            nested += "func n2(a_: u32, b_: u32) -> u32 => a_ * 31 + b_ + x * 0\n";
        }
        format!(
            "func {name}(x: u32, q: *mut C, s: []mut u32, c: bool) -> u32 {{
let t: (u32, u32) = (x, 6)
let a: [3]u32 = [4, x, 6]
let h: H = (p: q, k: 3)
let b: u8 = 5
let y: u64 = 5
let y2: u32 = 1
let k: i32 = 5
{nested}{before}{body}
return r + x * 1000003 + t.0 * 10007 + t.1 * 13 + a[0] + a[1] * 101 + a[2] + s.len * 5 + q.at * 17 + h.p.at * 19 + g * 23 + b as u32 + y to u32 + k as u32 + y2
}}
"
        )
    };
    let mut text = format!("{MARK}{HEAD}{}", form("plain", read, &second, ""));
    for c in [true, false] {
        text += &format!(
            "export func gives_{c}() -> u32 {{\nreset()\nlet r = plain(5, cur, w1[..9], {c})\nreturn r * 31 + dsum() + cur.at * 3 + oth.at * 5 + g * 7\n}}\n"
        );
    }
    if computed_once(construct, write) {
        text += &form("before", "la", "lb", &format!("let la = {read}\nlet lb = {second}\n"));
        for c in [true, false] {
            text += &format!(
                "test \"{c}\" {{\nreset()\nlet r = before(5, cur, w1[..9], {c})\nlet all = r * 31 + dsum() + cur.at * 3 + oth.at * 5 + g * 7\nassert all == gives_{c}()\n}}\n"
            );
        }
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

    #[test]
    fn a_name_is_replaced_whole() {
        assert_eq!(named("(v.a * 3 + v.b) as vv", "v", "w1"), "(w1.a * 3 + w1.b) as vv");
    }
}
