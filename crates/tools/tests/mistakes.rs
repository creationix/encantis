//! What is said beside a mistake, where the TypeScript compiler says more or
//! less and nothing records it but the design document. The cases that both
//! have are in `spec/values.md`, "What stands beside a mistake".

use encantis_core::diag::Severity;
use encantis_core::{compile, Options};

fn said(source: &str) -> Vec<String> {
    let compiled = compile(source, Options::default());
    assert!(compiled.module.is_none(), "it is refused");
    compiled.diagnostics.into_iter().filter(|d| d.severity != Severity::Warning).map(|d| d.message).collect()
}

/// A refused test is a bool, also between literals of two kinds.
#[test]
fn a_refused_test_is_a_bool() {
    assert_eq!(said("func f() -> i16 => 1 == 1.5\n"), ["integer and float literals do not mix: write 1.0", "cannot assign bool to i16"]);
}

/// A member that is refused is of no type, and nothing is said that would
/// show the type of what it is in, in an error or in the hint of one.
#[test]
fn a_refused_member_has_no_type() {
    let unknown = "unknown identifier 'nope'";
    assert_eq!(said("func f() -> [1]u32 => [nope]\n"), [unknown]);
    assert_eq!(said("func f() -> u32 => [nope]\n"), [unknown]);
    assert_eq!(said("func f(b: u64) -> bool => (b, nope)\n"), [unknown]);
    for body in [
        "let v = (nope, 1)  return v.x",
        "let v = (1:u32, nope)  return v()",
        "let v = [(nope, 1)]  return v + 1",
        "let v = &(1, nope, 2.0)  return v.x",
        "let v = if c { 1 } else { (nope, 1) }  return 1",
        "return c.missing(nope)",
    ] {
        assert_eq!(said(&format!("func f(c: bool) -> u32 {{ {body} }}\n")), [unknown], "{body}");
    }
    assert_eq!(
        said("func f(a: *[4]u8, i: u32#4, n: u32) -> u8 {\n  let v = (nope, i)\n  v.1 = n\n  return a[v.1]\n}\n"),
        [unknown, "runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })"]
    );
    assert_eq!(
        said("func f(a: *[4]u8, x: u32) { let v = if x == 1 { nope } elif x == 2 { a[0] } else { a } }\n"),
        [
            unknown,
            "branches have different types: *[4]u8 and u8: give the value its type, as in let v: T = ..., and each branch is checked against T"
        ]
    );
}

/// What is read of a value whose type is refused where it is written has
/// nothing of its own to say.
#[test]
fn what_a_refused_type_is_of_says_no_more() {
    let program = |line: &str| said(&format!("data w = [nope, no]\nfunc is(p: *u8) -> bool => p.* == 1\nfunc f() {{ {line} }}\n"));
    for line in ["let a = w[0]", "let b = &w[1]", "let c = w.u8[0]", "if is(&w[0]) { }"] {
        assert_eq!(program(line), ["unknown identifier 'nope'", "unknown identifier 'no'"], "{line}");
    }
    let program =
        |line: &str| said(&format!("func Vec(comptime T: type) -> type => (ptr: [*]mut U, len: T)\nfunc f(p: [*]mut u8) {{ {line} }}\n"));
    for line in ["let a = sizeof(Vec(u32))", "let b = Vec(u32)(p, 0)", "let c = p as *Vec(u32)", "let d = (p, 0):Vec(u32)"] {
        assert_eq!(program(line), ["unknown type 'U'"], "{line}");
    }
}

/// A none in a literal that is refused is shown as what it is, where the
/// TypeScript compiler shows the type it made up for one, `i32`; and it is
/// said of each none, in its place, that nothing gives it a type.
#[test]
fn a_refused_literal_shows_its_nones() {
    let untyped = "none takes its type from where it is used: give it one, as in let p: ?*u8 = none";
    let node = |body: &str| said(&format!("type Node = (a: u8, next: ?*Node)\nfunc b(x: u8) -> u8 => {body}\n"));
    assert_eq!(
        node("(&(a: x, next: &(a: 1, next: none))).b()"),
        ["receiver: cannot assign *(a: u8, next: *(a: int(1), next: none)) to u8", untyped]
    );
    assert_eq!(node("b((a: x, next: none))"), ["argument 1: cannot assign (a: u8, next: none) to u8", untyped]);
    assert_eq!(said("func f() -> u8 { let v: u8 = [none, none]  return v }\n"), ["cannot assign [2]none to u8", untyped, untyped]);
    assert_eq!(
        said("func f() -> u8 { let v: *(u8, u8) = &((none, 2), 1)  let w: u8 = true  return v.0 }\n"),
        ["cannot assign (none, int(2)) to u8", untyped, "cannot assign bool to u8"]
    );
}

/// A row of numbers with no type fits beside one that does not: each element
/// of the refused row is a mistake, where the TypeScript compiler says one of
/// each element of both.
#[test]
fn a_row_of_numbers_fits_beside_a_refused_one() {
    let one = "cannot assign i32 to u8";
    assert_eq!(said("func f(x: i32) -> *[2][2]u8 => &[[x, 1], [2, 3]]\n"), [one, one]);
}

/// A range that is right for some numbers is wrong in the instance of
/// another, where the TypeScript compiler refuses the declaration for every
/// number (#963).
#[test]
fn a_range_that_a_number_makes_wrong_is_the_instances() {
    let source = "func first(comptime n: u32, p: *[n - 1]u8, b: u8) -> u32 { let t = p[..b as u32]  return t.len }\n\
        func f(p: *[254]u8, b: u8) -> u32 => first(255, p, b)\n";
    assert_eq!(
        said(source),
        ["cannot use .len on ?[]u8: it may be none \u{2014} resolve it with 'if let' or '??' first, in first(n = 255)"]
    );
}
