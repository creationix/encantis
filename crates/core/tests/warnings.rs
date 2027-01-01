//! What `spec/warnings.md` does not state of the warnings: where each is,
//! that a build without the tests has the same ones, and that either thing
//! that a warning says to write ends it.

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
    // (the range of the other one is no type to compute in)
    (
        "(c: bool, a: u8, x: u32#200) -> u32",
        "if c { a * a } else { x }",
        "if c { (a as u32) * a } else { x }",
        "if c { (a * a) as u8 } else { x }",
    ),
    ("(a: u8) -> u32", "(a * a)", "((a as u32) * a)", "((a * a) as u8)"),
    // In a part of a literal that is an operand
    ("(a: u8, b: u8) -> u32", "((a * b, 1).0) * 6", "(((a as u32) * b, 1).0) * 6", "(((a * b, 1).0) * 6) as u8"),
    ("(a: u8, b: u8) -> u32", "b + [a * b, 1][0]", "b + [(a as u32) * b, 1][0]", "(b + [a * b, 1][0]) as u8"),
];

/// Each says what it is computed as and what to write. Either thing written
/// ends the warning, and the second changes nothing of the module.
#[test]
fn either_thing_it_says_to_write_ends_the_warning() {
    let module = |source: &str| compile(source, Options::default()).module.map(|module| emit(&module));
    for (signature, body, first, kept) in LOST {
        let source = |body: &str| format!("export func f{signature} => {body}");
        let said = warned(&source(body), true);
        let [(said, _)] = said.as_slice() else { panic!("{body}: {said:?}") };
        let (made, rest) = said.split_once(" is computed as ").expect("it says what it is computed as");
        let (_, both) = rest.split_once(": write ").expect("it says what to write");
        let (widened, wrapped) = both.trim_end_matches(" if the wrap is meant").split_once(", or ").expect("two things");
        assert_eq!([body.replacen(made, widened, 1), body.replacen(made, wrapped, 1)], [*first, *kept]);
        for body in [first, kept] {
            assert_eq!(warned(&source(body), true), [], "{body}");
        }
        assert!(module(&source(body)).is_some() && module(&source(body)) == module(&source(kept)), "{body}");
    }
}

/// The value of a def is computed where the def is used, and stands before or
/// after that.
#[test]
fn a_def_is_computed_in_another_place() {
    let used = "export func f(a: u8) -> u32 => a * (k)\nexport func g() -> f64 => half\n";
    let defs = "def k = 2:u8 + 3\ndef half = (2.5:f32 * 0.1) to f64\n";
    for source in [format!("{used}{defs}"), format!("{defs}{used}")] {
        let said = "a * (k) is computed as u8 and can wrap before it widens to u32: write (a as u32) * (k), or (a * (k)) as u8 if the wrap is meant";
        assert_eq!(warned(&source, true), [(said.to_string(), "a * (k)\nexpo".to_string())]);
    }
}

/// A part of a literal takes the type of its place, and is widened there. One
/// that a type is written for has that, and there is nothing to widen.
#[test]
fn a_part_that_has_its_type_is_not_widened_too_late() {
    let warnings = |body: &str| {
        let source = format!("type P = (x: u8, y: u8)\nexport func f(a: u8, c: bool, t: (u8, i32)) -> u32 => {body}\n");
        warned(&source, true).len()
    };
    for body in ["(a * a, 1).0", "[a * a, 1][0]", "[a * a; 2][1]", "(if c { (a * a, 1) } else { (2, a) }).0"] {
        assert_eq!(warnings(body), 1, "{body}");
    }
    for body in [
        "P(a * a, 0).x",
        "(P(a * a, 0), 1).0.x",
        "((a * a, 1): (u8, i32)).0",
        "[(a * a, 1), t][0].0",
        "(if c { (a * a, 1) } else { t }).0",
        "(if c { a * a } else { a }):u8",
        "((if c { a * a } else { 1 }):u8)",
        "(-(if c { a * a } else { a })):u8",
    ] {
        assert_eq!(warnings(body), 0, "{body}");
    }
}

/// What is in a comment or in a literal is no part of what is computed.
#[test]
fn a_parenthesis_in_a_comment_closes_nothing() {
    let cases = [
        ("(a /* ( */) * (a /* ) */)", "((a) as u32) * (a), or ((a) * (a)) as u8"),
        ("(a + '(') * (a + ')')", "((a as u32) + '(') * ((a as u32) + ')'), or ((a + '(') * (a + ')')) as u8"),
        ("(a /* ) */ * a)", "(a as u32) * a, or (a * a) as u8"),
    ];
    for (body, both) in cases {
        let said = warned(&format!("export func f(a: u8) -> u32 => {body}\n"), true);
        let [(said, _)] = said.as_slice() else { panic!("{body}: {said:?}") };
        assert!(said.ends_with(&format!(": write {both} if the wrap is meant")), "{said}");
    }
}

/// A constant that is added is a step, on either side.
#[test]
fn a_step_loses_nothing() {
    for body in ["a + 1", "1 + a"] {
        assert_eq!(warned(&format!("export func f(a: u8) -> u32 => {body}"), true), []);
    }
}

/// A number that a generic is given may be any: what loses nothing for one of
/// them is not warned of.
#[test]
fn a_number_that_a_generic_is_given() {
    let warnings = |body: &str| {
        let source = format!("func f(comptime n: u8, a: u8, i: u8#n) -> u32 => {body}\nexport func g() -> u32 => f(3, 1, 2)\n");
        warned(&source, true).len()
    };
    for body in ["a * n", "a + n", "i * 2", "i + i"] {
        assert_eq!(warnings(body), 0, "{body}");
    }
    assert_eq!(warnings("a * a + n"), 1);
}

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
    // (a field that a test reads is no function of its name)
    let source = "type P = (x: u32)\nfunc x() -> u32 => 1\ntest \"a\" { let p = P(1)  assert p.x == 1 }\n";
    for tests in [true, false] {
        assert_eq!(warned(source, tests), [("'x' is never used".to_string(), "func x() -> ".to_string())], "with the tests: {tests}");
    }
    // (an import is told at its declaration, by the name it is known by)
    let source = "import \"env\" (
  \"used\" func() -> u32
  \"a.b\" func() -> u32
  \"now\" func(at: u32) -> f64
  \"log\" func own(at: u32)
  \"size\" global size: u32
)
export func f() -> u32 => used()
";
    let expected = [("a.b", "func() -> u3"), ("now", "func(at: u32"), ("own", "func own(at:"), ("size", "global size:")];
    let expected: Vec<(String, String)> = expected.map(|(name, at)| (format!("'{name}' is never used"), at.to_string())).into();
    assert_eq!(warned(source, true), expected);
    let said =
        ["'min' replaces the builtin min in this module", "'min' is never used"].map(|said| (said.to_string(), "func min(a: ".to_string()));
    assert_eq!(warned("import \"env\" \"min\" func min(a: u32) -> u32\n", true), said);
}
