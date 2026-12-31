//! What this compiler says of functions given at compile time and of generic
//! types that the TypeScript compiler says otherwise
//! (docs/design/rust-compiler.md).

use encantis_core::diag::Severity;
use encantis_core::{compile, Options};
use encantis_tools::made_generic::{programs, try_all};
use encantis_tools::spec::{all_cases, repo_root};

fn said(source: &str) -> Vec<String> {
    let compiled = compile(source, Options { tests: true, ..Options::default() });
    assert!(compiled.module.is_none(), "it is refused");
    compiled.diagnostics.into_iter().filter(|d| d.severity != Severity::Warning).map(|d| d.message).collect()
}

/// A function whose own type is refused says that one error, and nothing
/// where it is given (reference 2.9).
#[test]
fn a_refused_function_that_is_given_says_one_error() {
    let source = "func bad(x: Missing) -> u32 => 1\n\
        func apply(comptime f: (u32) -> u32, x: u32) -> u32 => f(x)\n\
        func use_it() -> u32 => apply(bad, 1)\n";
    assert_eq!(said(source), ["unknown type 'Missing'"]);
}

/// A function in the type of its own parameter is given with the type that
/// it has, in one error.
#[test]
fn a_function_given_in_its_own_signature_is_one_error() {
    let source = "func Tally(comptime K: type, comptime hash: (K) -> u32) -> type => (n: [*]mut u32)\n\
        func own(t: Tally(u32, own)) -> u32 => 1\n";
    assert_eq!(said(source), ["'own' is (Tally(u32, own)) -> u32, but 'Tally' needs hash: (u32) -> u32"]);
}

/// A type parameter where a length is asked is named as it is written.
#[test]
fn a_type_for_a_length_is_named_as_it_is_written() {
    let source = "func Rows(comptime T: type) -> type => (all: *[T]u32)\nfunc f(r: Rows(u32)) -> u32 => 1\n";
    assert_eq!(said(source), ["'T' is a type; a type can only be passed for a comptime parameter, in Rows(u32)"]);
}

/// Types whose lengths ask for each other's sizes in a ring are one error,
/// in the first that is written.
#[test]
fn a_ring_of_sizes_is_one_error() {
    let source = "type A = (x: [sizeof(B)]u8)\ntype B = (x: [sizeof(C)]u8)\ntype C = (x: [sizeof(A)]u8)\n";
    assert_eq!(said(source), ["sizeof: cannot compute size of dynamically sized type"]);
}

/// What is wrong for every number is said where a generic is declared,
/// whether or not anything calls it (reference 8.7). The TypeScript compiler
/// says nothing of these.
#[test]
fn what_no_number_makes_right_is_said_at_the_declaration() {
    let optional = "cannot assign ?[]u8 to []u8: it may be none — resolve it with 'if let' or '??' first";
    let runtime = "runtime index on *[4]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] { ... })";
    for (source, error) in [
        ("func f(comptime n: u32, x: u32#(2 / 3)) {}", "range bound must be at least 1: u32#0 has no values"),
        (
            "func f(comptime n: u32, x: [1001]u32#n) {}",
            "the parameters are 1001 registers, more than the 1000 a wasm function takes — pass a large value by pointer",
        ),
        ("func f(comptime n: u32) { let x: [n]u32 = [0:u32; n + 16] }", "cannot assign [n + 16]u32#1 to [n]u32"),
        ("func f(comptime n: u32, q: *[100 - n]u8, b: u8) -> []u8 => q[b..]", optional),
        ("func f(comptime n: u32, s: []u8, x: u32) -> []u8 => s[x..x + n]", optional),
        (
            "func f(comptime n: u32, q: *[0]u8, i: u32#n) -> u8 => q[i]",
            "index type u32#n may exceed *[0]u8 bounds — narrow the index range to fit, or use '??'",
        ),
        ("func f(comptime n: u32, i: u32#n) -> u32#8001 => i + 8001", "cannot assign u32#(n + 8001) to u32#8001"),
        // (what is known of one address is not of another)
        ("func f(comptime n: u32, p: *[9]u32, r: *[9]u32, q: *[4]u8) -> u8 { if p[n] < 4 { return q[r[2]] } return 0 }", runtime),
    ] {
        assert_eq!(said(source), [error], "{source}");
    }
}

/// `300 as T` is another number in each instance, and so is a length with
/// it. The TypeScript compiler takes no number that is not the same for
/// every type of the class.
#[test]
fn a_number_cast_to_a_type_parameter_is_each_instances_own() {
    let source = "func size(comptime T: int, p: *[300 as T]T) -> u32 => p.len\n\
        func zeros(comptime T: int) -> u32 { let v = [0:u8; 300 as T]  return v.len }\n\
        test \"each has its own\" {\n\
          data bytes: *[44]u8 = [0; 44]\n\
          data words: *[300]u16 = [0; 300]\n\
          assert size(u8, bytes) == 44 && size(u16, words) == 300 && zeros(u8) == 44 && zeros(i64) == 300\n\
        }\n";
    let right = compile(source, Options { tests: true, ..Options::default() });
    assert!(right.module.is_some(), "{:?}", right.diagnostics);
    let wrong = "func size(comptime T: int, p: *[300 as T]T) -> u32 => p.len\n\
        func f(p: *[44]u16) -> u32 => size(u16, p)\n";
    assert_eq!(said(wrong), ["argument 2: cannot assign *[44]u16 to *[300]u16"]);
}

/// A number that is known is shown as what it is, in a generic as anywhere.
/// The TypeScript compiler shows it as it is written there.
#[test]
fn a_number_that_is_known_is_shown_as_it_is() {
    for (length, shown) in [("65536 >> 4", "4096"), ("n - n", "0"), ("n", "n"), ("n + 1 - 1", "n + 1 - 1")] {
        let source = format!("func f(comptime n: u32, p: *[{length}]u8, i: u32) -> u8 => p[i]");
        let error = format!("runtime index on *[{shown}]u8 requires 'if let' or '??' (as in xs[i] ?? v, or if let x = xs[i] {{ ... }})");
        assert_eq!(said(&source), [error]);
    }
}

/// Two brands of a generic type that is given numbers are one where the
/// numbers are, so whether they may be is asked as of two lengths. The
/// TypeScript compiler refuses the declaration, where it takes `[n]u8` for
/// `[4]u8`.
#[test]
fn a_brand_given_a_number_may_be_the_one_given_another() {
    let types = "func Ix(comptime n: u32) -> type => brand u32\nfunc f(comptime n: u32, x: Ix(n)) -> Ix(4) => x\n";
    let right = compile(&format!("{types}export func g() -> u32 => f(4, 1 as Ix(4)) as u32\n"), Options::default());
    assert!(right.module.is_some(), "{:?}", right.diagnostics);
    let wrong = format!("{types}export func g() -> u32 => f(5, 1 as Ix(5)) as u32\n");
    assert_eq!(said(&wrong), ["cannot assign Ix(5) to Ix(4), in f(n = 5)"]);
}

/// A type of a function or of a type made a parameter of it changes nothing,
/// and is refused only where some type of the parameter's class is wrong.
/// (`spec --made-generic` tries every program of the repository.)
#[test]
fn a_program_with_a_type_made_a_parameter_is_the_same_program() {
    let every = if cfg!(debug_assertions) { 80 } else { 8 };
    let cases = all_cases(&repo_root()).expect("the spec reads");
    let programs: Vec<_> = programs(&repo_root(), &cases).into_iter().step_by(every).collect();
    let tally = try_all(&programs, 5);
    assert!(tally.wrong.is_empty(), "{}", tally.wrong.join("\n\n"));
    assert!(
        tally.accepted > 50 && tally.refused > 200 && tally.types > 10,
        "{} accepted, {} refused, {} types",
        tally.accepted,
        tally.refused,
        tally.types
    );
}
