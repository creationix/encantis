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

/// What a constructor of a generic type is given in a literal in memory is
/// stored there, as with a constructor of any struct. (The TypeScript
/// compiler never stores it, where the constructor is given an array.)
#[test]
fn the_parts_of_an_array_given_to_a_generic_constructor_are_stored() {
    let stores = |row: &str| {
        let source = format!(
            "func Rows(comptime T: type) -> type => (a: [1][]T)\n\
            type Plain = (a: [1][]u8)\n\
            export func f(d: u8) -> u8 {{\n  let x = &{row}([&[d]])\n  return x.a[0][0] ?? 0\n}}\n"
        );
        let module = compile(&source, Options { tests: false, ..Options::default() }).module.expect("it builds");
        encantis_core::wasm::wat::print(&module)
    };
    assert_eq!(stores("Rows(u8)"), stores("Plain"));
    assert!(stores("Plain").contains("i32.store8"));
}
