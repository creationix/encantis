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

/// A member that is refused is of no type, and none is shown for it.
#[test]
fn a_refused_member_has_no_type() {
    let alone = ["unknown identifier 'nope'"];
    assert_eq!(said("func f() -> u32 => [nope]\n"), alone);
    assert_eq!(said("func f(b: u64) -> bool => (b, nope)\n"), alone);
    assert_eq!(
        said("func f(a: *[4]u8, x: u32) { let v = if x == 1 { nope } elif x == 2 { a[0] } else { a } }\n"),
        [
            "unknown identifier 'nope'",
            "branches have different types: *[4]u8 and u8: give the value its type, as in let v: T = ..., and each branch is checked against T"
        ]
    );
}

/// A call in a def's value is no constant, and that is for the def to say:
/// not for the length that asks for it first, where the TypeScript compiler
/// does not know the function yet.
#[test]
fn a_def_says_itself_that_it_is_no_constant() {
    let alone = ["def value must be a compile-time constant"];
    let of = |rest: &str| said(&format!("func h() -> u32 => 2\ndef n = h()\n{rest}"));
    assert_eq!(of("func f() -> u32 => n\n"), alone);
    assert_eq!(of("type Row = [n]u8\nfunc f(p: *Row) -> u32 => 1\n"), alone);
    assert_eq!(of("func f(p: *[n]u8) -> u32 => 1\n"), alone);
    assert_eq!(of("func Row(comptime T: type) -> type => [n]T\nfunc f(p: *Row(u8)) -> u32 => 1\n"), alone);
}

/// A def that asks for the size of a type whose length it is: one error,
/// where the TypeScript compiler may say too that the def is no constant.
#[test]
fn a_ring_of_a_def_and_a_type_is_one_error() {
    let alone = ["sizeof: cannot compute size of dynamically sized type"];
    let (row, n) = ("type Row = [n]u8\n", "def n = sizeof(Row)\n");
    assert_eq!(said(&format!("{n}{row}func f() -> u32 => n\n")), alone);
    assert_eq!(said(&format!("{row}{n}func f() -> u32 => n\n")), alone);
    let all = "func Two(comptime T: type) -> type => [2]T\nfunc Of(comptime T: type) -> type => (a: Two(T), b: [n]T)\n";
    assert_eq!(said(&format!("{all}type Row = (a: Of(u8), b: u8)\n{n}func f() -> u32 => n\n")), alone);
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
