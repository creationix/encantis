//! Writes programs of integers wider than 64 bits, each with tests that
//! say what is right, as two compilers that agree may both be wrong.
//!
//! Two operands of one construct (`operands`), the second of which writes
//! what the first has read: a variable, a part of one, a global, a place in
//! memory, from a branch, a nested function or a plain one, and gives its
//! own value as a number of any width. A wide integer is computed limb by
//! limb where its operands allow it, and then a limb of the second is
//! computed before the last of the first is read. Operands are computed
//! from left to right, each whole, so the construct gives what it gives
//! where each was computed in a `let` before it.
//!
//! And a number with a range, given to a type of another width (`places`),
//! at every place that takes a value: a variable, a part of a pattern, an
//! argument, a result, a field, an element, a payload, a branch. The
//! generator knows the number, and a test asks for it.

use super::rng::Rng;

/// The first line of every program written here.
pub const MARK: &str = "// a number of several limbs is one number: a test fails where a part of it is another's\n";

const TYPES: [(&str, usize); 3] = [("u128", 2), ("u256", 4), ("u512", 8)];

pub fn program(rng: &mut Rng) -> String {
    if rng.chance(60) {
        operands(rng)
    } else {
        places(rng)
    }
}

/// Whether a program is of two operands of one construct.
pub fn of_operands(source: &str) -> bool {
    source.starts_with(MARK) && source.contains("\ninline func irev(")
}

/// A number of `limbs` limbs, none of which is 0 and no two likely alike.
fn number(rng: &mut Rng, limbs: usize) -> String {
    let limbs: String = (0..limbs).map(|_| format!("{:016x}", rng.draw() | 1 << 60)).collect();
    format!("0x{limbs}")
}

// ------------------------------------------------ two operands of one construct

/// What the first operand reads, what writes it, whether it is a place, and
/// whether a function outside can write it. `%N` is another number.
const READS: [(&str, &str, bool, bool); 26] = [
    ("x", "x = %N", true, false),
    ("x", "x ^= %N", true, false),
    ("t.1", "t.1 = %N", true, false),
    ("t.1", "t = (7, %N)", true, false),
    ("a[1]", "a[1] = %N", true, false),
    ("a[1]", "a = [%N, 3]", true, false),
    ("q.b", "q.b = %N", true, false),
    ("q.b", "q.* = P(7, %N, 8)", true, false),
    ("q.b", "q = q2", true, false),
    ("s[1]", "s[1] = %N", true, false),
    ("s[1]", "s = s2", true, false),
    ("cell[k & 3]", "k = 2", true, false),
    ("cell[k & 3]", "cell[k & 3] = %N", true, false),
    ("g", "g = %N", true, true),
    ("g", "g = 0", true, true),
    ("gt.1", "gt.1 = %N", true, true),
    ("gt.1", "gt = (9, %N)", true, true),
    ("pd.b", "pd.b = %N", true, true),
    ("cell[1]", "cell[1] = %N", true, true),
    ("(x | 1)", "x = %N", false, false),
    ("(~g)", "g = %N", false, true),
    ("(g ^ x)", "g = %N", false, true),
    ("(q.b & cell[2])", "q.b = %N", false, false),
    ("(if c { x } else { g })", "x = %N", false, false),
    ("(z to W)", "z = 5", false, false),
    ("((pd.b to H) to W)", "pd.b = %N", false, true),
];

/// The second operand: `%W` is the write, `%V` its value.
const SECONDS: [&str; 10] = [
    "(if c { %W\n %V } else { %V })",
    "w(%V)",
    "(wh() to W)",
    "(wn() to W)",
    "(wb() to W)",
    "wn()",
    "((if c { %W\n k } else { k }) to W)",
    "((if c { %W\n y } else { y }) to W)",
    "(if c && (if c { %W\n true } else { false }) { %V } else { %V })",
    "((if c { %W\n z } else { z }) to W)",
];

/// The same from a function outside, which writes what is a global's or in memory.
const OUTSIDE: [&str; 3] = ["(top() to W)", "topw()", "(toph() to W)"];

/// What the two are operands of. Its value is `r`.
const CONSTRUCTS: &[&str] = &[
    "let r: W = %A & %B",
    "let r: W = %A | %B",
    "let r: W = %A ^ %B",
    "let r: W = if %A == %B { 1 } else { 2 }",
    "let r: W = if %A != %B { 1 } else { 2 }",
    "let r: W = ~%A & %B",
    "let r: W = (%A & %K) | %B",
    "let r: W = (%A ^ %B) & %K",
    "let r: W = %A | (%B ^ %K)",
    "let r: W = %A + %B",
    "let r: W = %A - %B",
    "let r: W = %A * %B",
    "let r: W = if %A < %B { 1 } else { 2 }",
    "let r: W = if %A >= %B { 1 } else { 2 }",
    "let r: W = min(%A, %B)",
    "let r: W = max(%A, %B)",
    "let r: W = %A << (%B & 511)",
    "let r: W = %A >> (%B to u32)",
    "let r: W = %A <<< %B",
    "let r: W = f2(%A, %B)",
    "let r: W = (%A).f2(%B)",
    "let r: W = i2(%A, %B)",
    "let r: W = irev(%A, %B)",
    "let r: W = ((%A | %B) to H) to W",
    "let u = (%A, %B)\nlet r: W = u.0 * 31 + u.1",
    "let r: W = (%A, %B).0",
    "let u = P(b: %A, a: %B to u32, c: 3)\nlet r: W = u.b * 31 + u.a",
    "let u: [2]W = [%A, %B]\nlet r: W = u[0] * 31 + u[1]",
    "let u: *[2]W = &[%A, %B]\nlet r: W = u[0] * 31 + u[1]",
    "let e: E = Two(%A, %B)\nlet r: W = 0\nif let Two(i, j) = e { r = i * 31 + j }",
    "let (i, j) = (%A, %B)\nlet r: W = i * 31 + j",
    "let i: W\nlet j: W\n(i, j) = (%A, %B)\nlet r: W = i * 31 + j",
    "x = %A ^ %B\nlet r: W = x",
    "g = %A | %B\nlet r: W = g",
    "gt.1 = %A & %B\nlet r: W = gt.1",
    "gt = (4, %A ^ %B)\nlet r: W = gt.1",
    "t.1 = %A ^ %B\nlet r: W = t.1",
    "q.b = %A ^ %B\nlet r: W = pd.b",
    "s[1] = %A | %B\nlet r: W = cell[1]",
    "q.* = P(3, %A & %B, 4)\nlet r: W = pd.b",
    "cell[(%A to u32) & 3] = %B\nlet r: W = 0",
    "%P &= %B\nlet r: W = %P",
    "%P |= %B\nlet r: W = %P",
    "%P ^= %B\nlet r: W = %P",
    "%P += %B\nlet r: W = %P",
];

/// A program of two operands, in the order written (`before` has each in a
/// `let`): the two give the same, in the same state.
fn operands(rng: &mut Rng) -> String {
    let (wide, limbs) = *rng.pick(&TYPES);
    let half = if limbs == 2 { "u64" } else { "u128" };
    let construct = *rng.pick(CONSTRUCTS);
    let of_place = construct.contains("%P");
    let (read, write, _, outside) = loop {
        let read = *rng.pick(&READS);
        let (_, write, place, _) = read;
        // (the address of what is assigned to is computed first, and a write
        // of the pointer before it would give another)
        let moved = ["q = ", "s = ", "k = "].iter().any(|moves| {
            write.starts_with(moves)
                && (of_place || construct.contains(&format!("\n{}", &moves[..1])) || construct.starts_with(&moves[..1]))
        });
        if (place || !of_place) && !moved {
            break read;
        }
    };
    let write = write.replace("%N", &number(rng, limbs));
    let second = if outside && rng.chance(35) { *rng.pick(&OUTSIDE) } else { *rng.pick(&SECONDS) };
    let value = ["(%K:W)", "(x + 1)", "(z to W)"][rng.below(3)].replace("%K", &number(rng, limbs));
    let second = second.replace("%W", &write).replace("%V", &value);
    let construct = construct.replace("%K", &format!("({}:W)", number(rng, limbs)));
    let form = |name: &str, body: &str| {
        let mut nested = String::new();
        for (call, gives, value) in [("w(v: W)", "W", "v"), ("wn()", "u32", "9"), ("wb()", "u64", "0x1234567890"), ("wh()", "H", "z")] {
            let name = &call[..=call.find('(').unwrap_or(0)];
            if [" ", "(", "\n"].iter().any(|before| body.contains(&format!("{before}{name}"))) {
                nested += &format!("func {call} -> {gives} {{\nif c {{ {write} }}\nreturn {value}\n}}\n");
            }
        }
        format!(
            "func {name}(x: W, y: u64, k: u32, q: *mut P, q2: *mut P, s: [*]mut W, s2: [*]mut W, c: bool) -> W {{
let t: (u32, W) = (6, x)
let a: [2]W = [x, x]
let z: H = 7
{nested}{body}
return r * 31 + x + t.1 * 3 + (t.0 to W) + a[0] * 5 + a[1] * 7 + q.b * 11 + s[1] * 13 + (z to W) + (k to W)
}}
"
        )
    };
    let plain = construct.replace("%P", read).replace("%A", read).replace("%B", &second);
    let apart = if of_place {
        let (op, _) = construct.split_once("= %B").unwrap_or_default();
        format!("{read} = la {} lb\nlet r: W = {read}", op.trim_start_matches("%P "))
    } else {
        construct.replace("%A", "la").replace("%B", "lb")
    };
    let apart = format!("let la = {read}\nlet lb = {second}\n{apart}");
    let mut text = format!(
        "{MARK}type W = {wide}
type H = {half}
type P = (a: u32, b: W, c: u64)
enum E {{ Nil, Two(W, W) }}
data cell = mut [0:W, 0, 0, 0]
data cell2 = mut [0:W, 0, 0, 0]
data pd = mut P(1, 2, 3)
data pe = mut P(4, 5, 6)
global g: W = 1
global gt: (u32, W) = (1, 2)
func f2(a: W, b: W) -> W => a * 31 + b
inline func i2(a: W, b: W) -> W => (a ^ b) + b
inline func irev(a: W, b: W) -> W => b + a * 31
"
    );
    if outside {
        for (name, gives, value) in [("top", "u32", "9"), ("topw", "W", "cell2[1]"), ("toph", "H", "7")] {
            text += &format!("func {name}() -> {gives} {{\n{write}\nreturn {value}\n}}\n");
        }
    }
    text += "func reset() {\n";
    for place in ["cell[0]", "cell[1]", "cell[2]", "cell[3]", "cell2[0]", "cell2[1]", "cell2[2]", "cell2[3]", "g"] {
        text += &format!("{place} = {}\n", number(rng, limbs));
    }
    text += &format!("pd.* = P(1, {}, 3)\npe.* = P(4, {}, 6)\n", number(rng, limbs), number(rng, limbs));
    text += &format!("gt = (1, {})\n}}\n", number(rng, limbs));
    text += "func all() -> W {\nlet r: W = g * 3 + gt.1 * 5 + (gt.0 to W) + pd.b * 7 + (pd.a to W) + pe.b * 9 + (pe.a to W)\nfor v in cell { r = r * 31 + v }\nfor v in cell2 { r = r * 31 + v }\nreturn r\n}\n";
    text += &form("plain", &plain);
    text += &form("before", &apart);
    let x = number(rng, limbs);
    for c in [true, false] {
        for name in ["plain", "before"] {
            text += &format!(
                "export func {name}_{c}() -> W {{\nreset()\nlet r = {name}({x}, 5, 1, pd, pe, cell.ptr, cell2.ptr, {c})\nreturn r * 31 + all()\n}}\n"
            );
        }
        text += &format!("test \"{c}\" {{ assert plain_{c}() == before_{c}() }}\n");
    }
    text
}

// ------------------------------------- a number with a range, at every place

/// Where the number comes from: a `W`, or a variable of a type with no
/// range that was given one, or given a `T`.
const SOURCES: [&str; 11] =
    ["v", "w.b", "gv", "src[1].b", "src[w.a & 1].b", "(if c { v } else { w.b })", "given(v)", "iid(v)", "parts(v).2", "held", "wider"];

/// What takes it, as a `T`: the value of `y` at the end is the number.
/// `%S` is the number, and `%O` the same one from elsewhere.
const PLACES: &[&str] = &[
    "let y: T = %S",
    "let y: T = 0\ny = %S",
    "let y: T = 0\n(y, _) = (%S, 5:u32)",
    "let y: T = 0\n(_, y) = (5:u32, %S)",
    "let y: T = 0\nlet z: u32 = 0\n(z, y, _) = (w.a, %S, w.c)\nif z != w.a { y = 0 }",
    "let y: T = 0\nlet m: (u64, W, W) = (5, %S, %O)\n(_, y, _) = m",
    "let y: T = 0\n(_, _, y) = parts(%S)",
    "let y: T = 0\nlet u: u32 = 0\n(y, u, _) = parts(%S)\nif u != 5 { y = 0 }",
    "let y: T = 0\nlet o: T = 0\n(y, _, o) = parts(%S)\nif y != o { y = 0 }",
    "let y: T = 0\n(_, y, _) = w",
    "let y: T = 0\n((_, y), _) = ((1:u32, %S), 2:u64)",
    "let y: T = 0\n(g, y) = (%S, %O)\nif g != y { y = 0 }",
    "let y: T = 0\n(_, g, _) = src[1]\ny = g",
    "let (y2, _) = (%S, 1:u32)\nlet y: T = y2",
    "let (_, y2, _) = w\nlet y: T = y2",
    "let y = same(%S)",
    "let y = second(1, %S, 2)",
    "let y = put(%S, 7)",
    "let y = result(%S)",
    "let (y, _) = both(%S)",
    "let y = both(%S).a",
    "let y: T = if c { %S } else { 0 }",
    "let y: T = if c { %S } else { %O }",
    "let y: T = if !c { 1 } elif w.a == 7 { %S } else { %O }",
    "let h: Q = (a: %S, b: 4)\nlet y = h.a",
    "let h = Q(%S, 4)\nlet y = h.a",
    "let h: Q = (b: 4, a: %S)\nlet y = h.a",
    "let h = Q(0, 4)\nh.a = %S\nlet y = h.a",
    "one.a = %S\nlet y = one.a",
    "one.* = Q(%S, 3)\nlet y = one.a",
    "let h: [3]T = [0, %S, 1]\nlet y = h[1]",
    "let h: [3]T = [0, 1, 1]\nh[2] = %S\nlet y = h[2]",
    "let h: *[2]T = &[%S, 1]\nlet y = h[0]",
    "let h: []T = &[1, %S]\nlet y = h[1] ?? 0",
    "mem[1] = %S\nlet y = mem[1]",
    "mem[w.a & 3] = %S\nlet y = mem[3]",
    "mem[1..3] = %S\nlet y = mem[2]",
    "let e: En = One(%S)\nlet y: T = 0\nif let One(i) = e { y = i }",
    "let e: En = Two(3, %S, 4)\nlet y: T = 0\nif let Two(_, i, _) = e { y = i }",
    "let e: Held = Has(1, %S)\nlet y: T = 0\nif let Has(_, i) = e { y = i }",
    "let y: T = 0\nfor e in src { y = e.b }",
    "g = %S\nlet y = g",
    "let y: T = 0\ny += %S",
    "let y: T = 0\ny |= %S",
    "g = 0\ng ^= %S\nlet y = g",
    "mem[2] = 0\nmem[2] += %S\nlet y = mem[2]",
    "let h: []T = mem[..]\nlet y: T = h[w.a] ?? %S",
    "let y: T = 0\nif n < limit { y = n }",
    "let y: T = 0\nif n < limit && c { (_, y) = (c, n) }",
    "return 0 when n >= limit\nlet y: T = n",
    "let y: T = 0\nfunc give() { y = %S }\ngive()",
    "let y: T = 0\nfunc got() -> T => %S\ny = got()",
    "let y: T = 0\nlet m = (5:u64, %S, %O)\n(_, y, _) = m",
    "let y: T = 0\nlet m = (c, (%S, 5:u32))\n(_, (y, _)) = m",
    "let m = [%S, %S]\nlet y: T = m[1]",
    "let y: T = 0\nif n <= t { y = n }",
    "return 0 when n != t\nlet y: T = n",
    "g = t\nlet y: T = 0\nif g >= n { (y, _) = (n, c) }",
    "let y = (%S) to T",
    "let y = (%S).same()",
];

fn places(rng: &mut Rng) -> String {
    // (one of 64 bits goes to another width by the same rules)
    let (wide, limbs) = if rng.chance(20) { ("u64", 1) } else { *rng.pick(&TYPES) };
    // The range, and a number in it: its highest, often
    let bits = *rng.pick(&[1, 3, 7, 8, 9, 15, 16, 20, 31, 32, 33, 50, 63, 64, 65, 100, 128, 150]);
    let bits = std::cmp::min(bits, [50, 100, 150][std::cmp::min(limbs, 3) - 1]);
    let small = bits < 60 && rng.chance(50);
    let (bound, most) = if small {
        let n = (1u64 << bits) - rng.draw() % (1u64 << (bits - 1));
        (n.to_string(), if rng.chance(50) { n - 1 } else { rng.draw() % n }.to_string())
    } else {
        // (2^bits, and a number of `bits` bits whose highest is 1)
        let digits = |of: &dyn Fn(u32) -> bool| {
            let nibble = |at: u32| (0..4).map(|i| u32::from(of(at * 4 + i)) << i).sum::<u32>();
            (0..=bits / 4).rev().map(|at| char::from_digit(nibble(at), 16).unwrap_or('0')).collect::<String>()
        };
        let (low, high) = (rng.draw(), rng.draw());
        let bit = |i: u32| if i < 64 { low >> i & 1 == 1 } else { high >> ((i - 64) % 64) & 1 == 1 };
        (format!("0x{}", digits(&|i| i == bits)), format!("0x{}", digits(&|i| i + 1 == bits || i < bits && bit(i))))
    };
    // A type that holds the range, of any width
    let fits: Vec<(&str, u32)> = [("u8", 8), ("u16", 16), ("u32", 32), ("u64", 64), ("u128", 128), ("u256", 256), ("u512", 512)]
        .into_iter()
        .filter(|&(_, width)| width >= bits)
        .collect();
    let (to, width) = if rng.chance(75) { fits[0] } else { *rng.pick(&fits) };
    let to = if width > bits && rng.chance(20) { format!("{to}#(limit + 1)") } else { to.to_string() };
    let mut text = format!(
        "{MARK}def limit = {bound}
type W = {wide}#limit
type T = {to}
type Q = (a: T, b: u32)
type V = (a: u32, b: W, c: u8)
enum En {{ Nil, One(T), Two(u8, T, u64) }}
enum Held {{ No, Has(u8, W) }}
data mem: *mut [4]T = mut [0, 0, 0, 0]
data src = [V(7, {most}, 8), V(9, {most}, 10)]
data one = mut Q(0, 0)
global g: T = 0
global gv: W = {most}
func same(v: T) -> T => v
inline func put(v: T, w: u32) -> T => if w > 3 {{ v }} else {{ 0 }}
func second(u: u64, v: T, w: u8) -> T => v
func result(v: W) -> T => v
func both(v: W) -> (a: T, b: T) => (v, v)
func parts(v: W) -> (W, u32, W) => (v, 5, v)
func given(v: W) -> W => v
inline func iid(v: W) -> W => v
"
    );
    for at in 0..1 + rng.below(3) {
        let place = loop {
            let place = rng.pick(PLACES);
            // (what is added to may be past the range)
            if !(to.contains('#') && ["+= ", "|= ", "^= "].iter().any(|op| place.contains(op))) {
                break place;
            }
        };
        // (a plain type says what a number is below where it is narrower
        // than 32 bits, and that may be more than the range)
        let told = matches!(to.as_str(), "u8" | "u16") || to.contains('#');
        let ranged = ["parts(", "result(", "both(", "W, W)", "Has("].iter().any(|takes| place.contains(takes));
        let told = SOURCES.len() - usize::from(!told || ranged);
        let (source, other) = (SOURCES[rng.below(told)], SOURCES[rng.below(told)]);
        let mut body = place.replace("%S", source).replace("%O", other);
        for (name, given) in [("held", "v"), ("wider", "t")] {
            if body.contains(name) {
                body = format!("let {name}: {wide} = {given}\n{body}");
            }
        }
        // (what is left on the stack is refused where the end of a block is
        // reached, and is another number without a word where it is not)
        let body = match rng.below(6) {
            0 => format!("{body}\nif c {{ return y }} else {{ return 0 }}"),
            1 => format!("if c {{\n{body}\nreturn y\n}} else {{\nreturn 0\n}}"),
            2 => format!("loop {{\n{body}\nreturn y\n}}"),
            _ => format!("{body}\nreturn y"),
        };
        text += &format!("export func f{at}(v: W, w: V, t: T, n: {wide}, c: bool) -> T {{\n{body}\n}}\n");
        text += &format!("test \"{at}\" {{ assert f{at}({most}, src[0], {most}, {most}, true) == {most} }}\n");
    }
    text
}

#[cfg(test)]
mod tests {
    use encantis_core::wasm::emit::emit;
    use encantis_core::{compile, Options};

    use super::*;
    use crate::execute::{run, Which};

    #[test]
    fn a_seed_writes_one_program() {
        let (a, b) = (program(&mut Rng::of(7, 3)), program(&mut Rng::of(7, 3)));
        assert_eq!(a, b);
        assert!(a.starts_with(MARK));
        assert_ne!(a, program(&mut Rng::of(7, 4)));
    }

    /// The errors of a program, and which of its tests fail.
    fn outcome(source: &str) -> (Vec<String>, Vec<String>) {
        let options = Options { tests: true, ..Options::default() };
        let compiled = encantis_cli::with_stack(|| compile(source, options));
        let Some(module) = &compiled.module else {
            return (compiled.diagnostics.iter().map(|d| d.message.clone()).collect(), Vec::new());
        };
        let ran = run(&emit(module), Which::Tests).unwrap_or_else(|why| panic!("{why}\n{source}"));
        assert!(!ran.calls.is_empty(), "{source}");
        (Vec::new(), ran.calls.into_iter().filter(|(_, gave)| gave == "trap").map(|(name, _)| name).collect())
    }

    /// Every program is built, and its tests pass.
    #[test]
    fn each_says_what_is_right() {
        for index in 0..400 {
            let source = program(&mut Rng::of(1, index));
            assert_eq!(outcome(&source), (vec![], vec![]), "program {index}\n{source}");
        }
    }

    /// What is known of a number is known of it in a type of any width: a
    /// place that takes it as a `u64` takes it as a `u128`.
    #[test]
    fn a_range_is_known_at_any_width() {
        let mut asked = 0;
        for index in 0..400 {
            let source = places(&mut Rng::of(2, index));
            let limit = source.lines().find_map(|line| line.strip_prefix("def limit = ")).unwrap_or_default();
            let wide = !source.contains("type W = u64#");
            if !wide || limit.strip_prefix("0x").is_some_and(|digits| digits.len() > 16) {
                continue;
            }
            let narrow = TYPES.iter().fold(source.clone(), |source, (wide, _)| {
                source.replace(&format!("type W = {wide}#"), "type W = u64#").replace(&format!(": {wide}"), ": u64")
            });
            asked += 1;
            assert_eq!(outcome(&source), outcome(&narrow), "program {index}\n{source}");
        }
        assert!(asked > 200, "{asked}");
    }
}
