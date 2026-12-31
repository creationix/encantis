//! What the checker warns of (reference, Tools), and what it doesn't: the
//! released one's tests (`packages/compiler`: `widened`, `array-rows`,
//! `checker`, `queries`, `nested`, `generics`).

use encantis_core::diag::Severity;
use encantis_core::wasm::emit::emit;
use encantis_core::{compile, Options};

/// The warnings of a program with no error, with the text each is at, in the
/// order of the source.
#[track_caller]
fn warned(source: &str, tests: bool) -> Vec<(String, String)> {
    let compiled = compile(source, Options { tests, ..Options::default() });
    let mut said = compiled.diagnostics;
    assert!(said.iter().all(|d| d.severity == Severity::Warning), "{source}\n{said:?}");
    said.sort_by_key(|d| d.span.start);
    said.into_iter().map(|d| (d.message, source[d.span.start as usize..].chars().take(12).collect())).collect()
}

#[track_caller]
fn messages(source: &str) -> Vec<String> {
    warned(source, true).into_iter().map(|(message, _)| message).collect()
}

/// The warnings of arithmetic that is widened too late.
#[track_caller]
fn late(source: &str) -> Vec<String> {
    messages(source).into_iter().filter(|message| message.contains("can wrap before it widens")).collect()
}

fn module(source: &str) -> Option<Vec<u8>> {
    compile(source, Options::default()).module.map(|module| emit(&module))
}

// ------------------------------------------------------- widened too late

/// A function's signature and its body, and the two things to write instead.
const LOST: &[(&str, &str, &str, &str)] = &[
    ("(a: u8) -> u32", "a * a", "(a as u32) * a", "(a * a) as u8"),
    ("(a: u8) -> u16", "a * 3", "(a as u16) * 3", "(a * 3) as u8"),
    ("(a: u8) -> u16", "3 * a", "3 * (a as u16)", "(3 * a) as u8"),
    ("(a: i32, b: i32) -> i64", "a * b", "(a as i64) * b", "(a * b) as i32"),
    ("(a: u8, b: u8) -> i32", "a + b", "(a as i32) + b", "(a + b) as u8"),
    ("(a: i8, b: i8) -> i32", "a - b", "(a as i32) - b", "(a - b) as i8"),
    ("(a: u32, b: u32) -> i64", "a - b", "(a as i64) - b", "(a - b) as u32"),
    ("(a: u8) -> i32", "1 - a", "1 - (a as i32)", "(1 - a) as u8"),
    ("(a: u8) -> i32", "-a", "-(a as i32)", "(-a) as u8"),
    ("(a: u32, n: u32) -> u64", "a << n", "(a as u64) << n", "(a << n) as u32"),
    ("(n: u32) -> i64", "1 << n", "1:i64 << n", "(1 << n) as i32"),
    ("(n: u32) -> u64", "1:u32 << n", "1:u64 << n", "(1:u32 << n) as u32"),
    // As an operand of a wider one, and of a comparison
    ("(t: i64, a: i32, b: i32) -> i64", "t + a * b", "t + (a as i64) * b", "t + (a * b) as i32"),
    ("(t: i64, a: i32, b: i32) -> bool", "t < a * b", "t < (a as i64) * b", "t < (a * b) as i32"),
    // Several operations in one type
    ("(a: i32, b: i32, c: i32, d: i32) -> i64", "a * b - c * d", "(a as i64) * b - (c as i64) * d", "(a * b - c * d) as i32"),
    ("(a: i32, b: i32) -> i64", "(a + b) * 3", "((a as i64) + b) * 3", "((a + b) * 3) as i32"),
    ("(a: i32, b: i32) -> i64", "(a + b) * (a - b)", "((a as i64) + b) * ((a as i64) - b)", "((a + b) * (a - b)) as i32"),
    ("(a: i32, b: i32) -> i64", "a * b + 1", "(a as i64) * b + 1", "(a * b + 1) as i32"),
    ("(a: i32, b: i32) -> i64", "a / b * a", "((a / b) as i64) * a", "(a / b * a) as i32"),
    // Under a negation, which changes nothing of what its operand lost
    ("(a: i32, b: i32) -> i64", "-(a + b)", "-((a as i64) + b)", "(-(a + b)) as i32"),
    ("(a: i8) -> i16", "-(a << 1)", "-((a as i16) << 1)", "(-(a << 1)) as i8"),
    (
        "(a: i16, b: i16) -> i64",
        "-(if a > 3 { b * a } else { a + a })",
        "-(if a > 3 { (b as i64) * a } else { (a as i64) + a })",
        "(-(if a > 3 { b * a } else { a + a })) as i16",
    ),
    // In a branch of an operand
    (
        "(c: bool, a: i32, b: i32) -> i64",
        "(if c { a * b } else { 1 }) + b",
        "(if c { (a as i64) * b } else { 1 }) + b",
        "((if c { a * b } else { 1 }) + b) as i32",
    ),
    (
        "(c: bool, a: i32, b: i32) -> i64",
        "(if c { a * b } else { b }) + 1",
        "(if c { (a as i64) * b } else { b }) + 1",
        "((if c { a * b } else { b }) + 1) as i32",
    ),
    // In a branch, and in parentheses
    ("(c: bool, a: u8) -> u32", "if c { a * a } else { 7 }", "if c { (a as u32) * a } else { 7 }", "if c { (a * a) as u8 } else { 7 }"),
    ("(a: u8) -> u32", "(a * a)", "((a as u32) * a)", "((a * a) as u8)"),
];

/// Each says what it is computed as and what to write. Either thing written
/// ends the warning, and the second changes nothing of the module.
#[test]
fn arithmetic_that_can_wrap_before_it_widens() {
    for (signature, body, first, kept) in LOST {
        let source = |body: &str| format!("export func f{signature} => {body}");
        let said = late(&source(body));
        let [said] = said.as_slice() else { panic!("{body}: {said:?}") };
        let (made, rest) = said.split_once(" is computed as ").expect("it says what it is computed as");
        let (_, both) = rest.split_once(": write ").expect("it says what to write");
        let (widened, wrapped) = both.trim_end_matches(" if the wrap is meant").split_once(", or ").expect("two things");
        assert_eq!([body.replacen(made, widened, 1), body.replacen(made, wrapped, 1)], [*first, *kept]);
        assert_eq!([late(&source(first)), late(&source(kept))], [Vec::<String>::new(), Vec::new()], "{body}");
        assert!(module(&source(body)).is_some() && module(&source(body)) == module(&source(kept)), "{body}");
    }
}

#[test]
fn one_that_is_long_is_not_written_out() {
    let name = "a_name_that_is_rather_long_for_an_operand";
    assert_eq!(
        late(&format!("export func f({name}: u8) -> u32 => {name} * {name}")),
        ["this is computed as u8 and can wrap before it widens to u32: widen its operands first, or write as u8 after it if the wrap is meant"]
    );
}

#[test]
fn it_is_said_wherever_a_value_widens() {
    for body in [
        "{ let x: u32 = a * b  return x }",
        "{ let x: u32 = 0  x = a * b  return x }",
        "{ let x: u32 = 0  x += a * b  return x }",
        "{ return a * b }",
        "=> take(a * b)",
        "=> (a * b).take()",
        "=> P(a * b, a * b).x",
        "=> max(a * b, 7:u32)",
        "=> (a * b):u32",
        "{ func g() -> u32 => a * b  return g() }",
    ] {
        let source = format!("export func take(x: u32) -> u32 => x\ntype P = (x: u32, y: u8)\nexport func f(a: u8, b: u8) -> u32 {body}");
        assert_eq!(late(&source).len(), 1, "{body}");
    }
}

#[test]
fn nothing_is_said_where_nothing_is_lost() {
    for code in [
        // Nothing is widened, or a variable was given it first
        "(a: u8) -> u8 => a * a",
        "(a: u8) -> u32 { let v = a * a  return v }",
        // A conversion or a type says that it is meant
        "(a: u8) -> u32 => (a * a) as u8",
        "(a: u8) -> u32 => (a * a):u8",
        "(a: u8) -> u32 => (a * a) as u32",
        // Ranges, and the types that were cast, rule it out
        "(a: u8#16, b: u8#16) -> u32 => a * b",
        "(a: u8) -> u32 => (a & 15) * 17",
        "(a: u8) -> u32 { return 0 when a > 100  return a * 2 }",
        "(a: u8, b: u8) -> u64 => (a as u32) * b",
        "(a: i16, b: i16) -> i64 => (a as i32) * b",
        "(a: i16, b: i16) -> i64 => (a as i32) * b + (b as i32) * 3",
        "(n: u32#32) -> u64 => 1:u32 << n",
        // A comparison does
        "(a: u32, b: u32) -> i64 { return 0 when a < b  return a - b }",
        "(a: u32, b: u32) -> i64 => if b <= a { a - b } else { 0 }",
        // A step by a constant
        "(a: u32) -> u64 => a + 1",
        "(a: i32) -> i64 => a - 1",
        "(c: u8) -> i32 => c - '0'",
        // No wider unsigned type holds a number below 0
        "(a: u8, b: u8) -> u32 => a - b",
        "(a: u8) -> u32 => -a",
        // Only the least number of a signed type has no negation in it
        "(a: i32) -> i64 => -a",
        "(a: i32, c: bool) -> i64 => -(if c { a } else { -a })",
        "(a: i32) -> i64 => -(a + 1)",
        // What is no growing operation
        "(a: u8, b: u8) -> u32 => a / b",
        "(a: u8, b: u8) -> u32 => a ^ b",
        "(a: u8) -> u32 => ~a",
    ] {
        assert_eq!(late(&format!("export func f{code}")), Vec::<String>::new(), "{code}");
    }
}

/// A generic is asked where it is declared, with an instance or without.
#[test]
fn a_generic_says_it_once() {
    let generic = "export func f(comptime T: int, v: T, a: u8) -> u32 => a * a\n";
    for uses in ["", "export func g(a: u8) -> u32 => f(1:i32, a) + f(1:i64, a)"] {
        assert_eq!(late(&format!("{generic}{uses}")).len(), 1, "{uses}");
    }
}

// ------------------------------------------------------------- lost writes

const ROWS: &str = "type Pool = (n: u32, rows: [4][3]u8)\n";

#[test]
fn a_copy_that_is_written_and_never_read() {
    let said = |body: &str| messages(&format!("{ROWS}export func f(p: *mut Pool, i: u32#4, j: u32#4) {{ {body} }}"));
    let lost = "'r' is a copy of p.rows[i], and what is written to it is never read: to change it in memory, write let r = &p.rows[i]";
    for body in ["let r = p.rows[i]\nr[0] = 9", "let r = p.rows[i]\nr[0] += 9", "let r = p.rows[i]\nr[0] = 9\nr[1] = 8"] {
        assert_eq!(said(body), [lost], "{body}");
    }
    for body in [
        "let r = p.rows[i]\nr[0] = 9\np.rows[j] = r",
        "let r = p.rows[i]\nr[0] = r[1]",
        "let r = p.rows[i]",
        "let r = [1:u8, 2, 3]\nr[0] = 9",
        "let r = p.rows[i]\nr = p.rows[j]\nr[0] = 9",
        "let r = &p.rows[i]\nr[0] = 9",
        "let r = p.rows[i]\nfor k in 3 { r[0] += 1\nassert r[0] > 0 }",
    ] {
        assert_eq!(said(body), Vec::<String>::new(), "{body}");
    }
    // (what is written through a const pointer has nowhere else to go)
    assert_eq!(messages(&format!("{ROWS}export func f(p: *Pool) {{ let r = p.rows[1]\nr[0] = 9 }}")), Vec::<String>::new());
}

/// Once for each place, also in a generic.
#[test]
fn a_struct_is_a_copy_too() {
    let source = "type P = (x: i32, y: i32)
export func f(ps: []mut P) { if let s = ps[0] { s.x = 1 } }
func g(comptime T: type, ps: *mut [4](T, T), v: T) {
  let s = ps[0]
  s.0 = v
}
export func h(ps: *mut [4](u8, u8), qs: *mut [4](u32, u32)) {
  g(ps, 1)
  g(qs, 1)
}
";
    assert_eq!(
        messages(source),
        [
            "'s' is a copy of ps[0], and what is written to it is never read: to change it in memory, write if let s = &ps[0]",
            "'s' is a copy of ps[0], and what is written to it is never read: to change it in memory, write let s = &ps[0]",
        ]
    );
}

// ------------------------------------------------------------------ names

/// What only a test uses is used, whether or not the tests are checked.
#[test]
fn what_nothing_uses() {
    let source = "def k = 5
def spare = 6
data bytes = [1:u8, 2]
data text = \"never\"
global total: u32 = 0
global last: u32 = 0
type Unused = (x: u32)
func helper(x: u32) -> u32 => x
func f(x: u32) -> u32 => helper(x)
func method(x: u32) -> u32 => x
func each(comptime T: int, x: T) -> T => kept(x)
func kept(comptime T: int, x: T) -> T => x
func again(n: u32) -> u32 => if n == 0 { 0 } else { again(n - 1) }
func unused(x: u32) -> u32 => 1
export func out() -> u32 {
  func inner() -> u32 => 1
  func called() -> u32 => 2
  return called()
}
test \"outer\" {
  test \"inner\" {
    let n: u32 = 1
    total = 2
    (last, n) = (n, 3)
    assert f(k) == 5 && bytes[0] == 1 && n.method() == 3 && each(n) == 3
  }
}
";
    let expected = [
        ("'spare' is never used", "def spare = "),
        ("'text' is never used", "data text = "),
        ("'unused' is never used", "func unused("),
        ("'inner' is never used", "inner() -> u"),
    ];
    let expected: Vec<(String, String)> = expected.map(|(said, at)| (said.to_string(), at.to_string())).into();
    for tests in [true, false] {
        assert_eq!(warned(source, tests), expected, "with the tests: {tests}");
    }
}

/// What a generic names is used by it, also where nothing instantiates it. A
/// name that it declares itself is not the module's.
#[test]
fn what_a_generic_uses_is_used() {
    let source = "type Pt = (q: i32, r: i32)
global calls: u32 = 0
func helper(a: u32) -> u32 => a + 1
func inner(comptime T: type, a: T) -> T => a
export func outer(comptime T: int, a: T) -> u32 {
  calls += 1
  let p: Pt = (q: 1, r: 2)
  return helper(3) + (inner(a) to u32)
}
func shadows(comptime T: type, helper2: T) -> T => helper2
func helper2(a: u32) -> u32 => a
func unused_plain(a: u32) -> u32 => a
";
    let expected = ["'shadows' is never used", "'helper2' is never used", "'unused_plain' is never used"];
    assert_eq!(messages(source), expected);
}

/// Once for each function that takes a builtin's name, and none for a
/// variable or a parameter of the name.
#[test]
fn a_function_named_like_a_builtin() {
    let source = "func max(a: f64, b: f64) -> f64 => if a > b { a } else { b }
func min(comptime T: type, a: T, b: T) -> T => a
func maximum(a: u32) -> u32 => a
func pick(a: u32, b: u32) -> u32 => a * 100 + b
func app(comptime abs: (u32, u32) -> u32, a: u32) -> u32 => abs(a, 1)
func id(comptime f: (u32, u32) -> u32, floor: u32) -> u32 => f(floor, 1)
export func f(a: u32, b: f64, sqrt: f64) -> f64 {
  func ctz(x: u32) -> u32 => x
  let popcnt = min(a, a) + maximum(a) + app(pick, a) + id(pick, a) + ctz(a)
  return max(b, b) + sqrt(sqrt) + popcnt to f64
}
test \"t\" {
  func ceil(x: f64) -> f64 => x
  assert ceil(1.5) == 1.5
}
";
    let expected = [
        ("'max' replaces the builtin max in this module", "func max(a: "),
        ("'min' replaces the builtin min in this module", "func min(com"),
        ("'abs' replaces the builtin abs in the body of 'app'", "comptime abs"),
        ("'ctz' replaces the builtin ctz in the body of 'f'", "ctz(x: u32) "),
        ("'ceil' replaces the builtin ceil in the body of test \"t\"", "ceil(x: f64)"),
    ];
    let expected: Vec<(String, String)> = expected.map(|(said, at)| (said.to_string(), at.to_string())).into();
    assert_eq!(warned(source, true), expected);
}
