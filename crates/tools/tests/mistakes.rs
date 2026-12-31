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
    let unknown = "unknown identifier 'nope'";
    assert_eq!(said("func f() -> [1]u32 => [nope]\n"), [unknown]);
    assert_eq!(said("func f() -> u32 => [nope]\n"), [unknown, "cannot assign [1]? to u32"]);
    assert_eq!(said("func f(b: u64) -> bool => (b, nope)\n"), [unknown, "cannot assign (u64, ?) to bool"]);
    assert_eq!(
        said("func f(a: *[4]u8, x: u32) { let v = if x == 1 { nope } elif x == 2 { a[0] } else { a } }\n"),
        [
            unknown,
            "branches have different types: *[4]u8 and u8: give the value its type, as in let v: T = ..., and each branch is checked against T"
        ]
    );
}
