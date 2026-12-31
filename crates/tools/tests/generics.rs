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

/// Nothing is wrong with a program, and it builds.
fn accepted(source: &str) {
    let compiled = compile(source, Options { tests: true, ..Options::default() });
    let said: Vec<_> = compiled.diagnostics.iter().map(|d| &d.message).collect();
    assert!(compiled.module.is_some(), "{said:?}");
}

/// A brand of a type parameter says what the parameter is, as a struct with
/// a field of it does (reference 8.5): the type of `x` decides.
#[test]
fn a_brand_of_a_type_parameter_decides_it() {
    accepted(
        "func Num(comptime T: type) -> type => brand T\n\
        func plain(comptime T: type, x: Num(T)) -> T => x as T\n\
        export func f(a: u32) -> u32 => plain(a as Num(u32))\n",
    );
}

/// An optional of a pointer to what holds it: the name in it is one of a
/// pointer, also while it is being resolved.
#[test]
fn a_pointer_to_a_struct_holds_an_optional_of_itself() {
    accepted(
        "type Link = *(v: u32, next: ?Link)\n\
        func Chain(comptime T: type) -> type => *(v: T, next: ?Chain(T))\n\
        func f(p: Link, q: Chain(u32)) -> u32 => (if let a = p.next { a.v } else { 0 }) + (if let a = q.next { a.v } else { 0 })\n",
    );
}

/// Parentheses around the type of a function parameter say nothing.
#[test]
fn the_function_type_of_a_generic_type_may_stand_in_parentheses() {
    accepted(
        "func Tally(comptime K: type, comptime hash: ((K) -> u32)) -> type => (n: [*]mut u32)\n\
        func exact(k: u32) -> u32 => k\n\
        func f(t: Tally(u32, exact)) -> u32 => 1\n",
    );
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

/// A length asks for the size of a type that points back to the one being
/// made, whichever of the two is written first.
#[test]
fn a_length_asks_for_the_size_of_a_type_that_points_back() {
    let (buf, cell) = ("type Buf = (raw: [sizeof(Cell) * 2]u8, used: u32)\n", "type Cell = (v: u8, home: ?*Buf)\n");
    let user = "export func size() -> u32 => sizeof(Buf)\n";
    accepted(&format!("{buf}{cell}{user}"));
    accepted(&format!("{cell}{buf}{user}"));
}

/// A table is indexed by the name of an application whose body is a brand,
/// wherever that name is declared.
#[test]
fn a_table_is_indexed_by_an_applied_brand_that_is_declared_below() {
    accepted(
        "type Row = [Id]Row\ntype Line = [Id](next: *Line, n: u32)\ntype Id = Numbered(u32)\n\
        func Numbered(comptime T: type) -> type => brand T\n\
        func at(r: Row, i: Id) -> Row => r[i] ?? r\n\
        func n(l: Line, i: Id) -> u32 => if let x = l[i] { x.n } else { 0 }\n",
    );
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

/// `x / 0:T` traps for every integer type, so what comes after it is not
/// reached: the declaration is as right as each instance (reference 3.3).
#[test]
fn a_division_by_a_zero_of_a_type_parameter_ends_its_path() {
    accepted(
        "func pick(comptime T: int, a: T) -> T {\n  let k: T\n  if a > 3 { k = 1 } else { a /= 0:T }\n  return k\n}\n\
        func f(a: u32) -> u32 => pick(a)\n",
    );
}
