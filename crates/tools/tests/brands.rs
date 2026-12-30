//! What a brand costs, and what this compiler says of brands that the
//! TypeScript compiler says otherwise, each a bug of that compiler
//! (docs/design/rust-compiler.md).

use encantis_core::diag::Severity;
use encantis_core::{compile, Options};
use encantis_tools::run::{bytes_of, run_tests};

fn said(source: &str) -> Vec<String> {
    let compiled = compile(source, Options { tests: true });
    assert!(compiled.module.is_none(), "it is refused");
    compiled.diagnostics.into_iter().filter(|d| d.severity != Severity::Warning).map(|d| d.message).collect()
}

fn built(source: &str) -> Vec<u8> {
    bytes_of(source, true).expect("it is built")
}

/// A brand is checked and then gone: a program with brands is the bytes
/// of the same program with each brand the type it is of (reference 2.13).
#[test]
fn a_program_with_brands_is_the_bytes_of_the_program_without() {
    let program = |rope: &str, flag: &str, pair: &str, ids: &str, shade: &str, real: &str| {
        // (a struct is made by its constructor, and a brand of one with `as`)
        let made = if pair.is_empty() { "Pair(n, n)" } else { "(n, n) as Pair" };
        format!(
            "enum Color {{ Red, Green, Grey(l: u8) }}\n\
             type RopeId = {rope}u32\ntype Flag = {flag}bool\ntype Pair = {pair}(a: u32, b: u32)\n\
             type Ids = {ids}[3]u32\ntype Shade = {shade}Color\ntype Real = {real}f64\n\
             type Rope = (id: RopeId, on: Flag, at: Pair)\n\
             global next: RopeId = 1\n\
             def first = 7 as RopeId\n\
             func after(r: RopeId) -> RopeId => (r as u32 + 1) as RopeId\n\
             func sum(p: Pair) -> u32 => p.a + p.b\n\
             func light(s: Shade) -> u8 => if let Grey(l) = s {{ l }} elif let Red = s {{ 1 }} else {{ 0 }}\n\
             export func rope(n: u32, c: bool) -> u32 {{\n  \
               let r = n as RopeId\n  \
               let g: Flag = true\n  \
               let h = c as Flag\n  \
               let p: Pair = (1, 2)\n  \
               let q = {made}\n  \
               let i: Ids = [1, 2, 3]\n  \
               let made: Rope = (after(r), h, q)\n  \
               next = if r == first || g == h {{ made.id }} else {{ max(r, 3) }}\n  \
               i[1] = sum(made.at)\n  \
               return (next as u32) + i[1] + sum(p) + (min(r, first) as u32)\n\
             }}\n\
             export func shade(x: Real) -> f64 {{\n  \
               let s = Grey(9) as Shade\n  \
               let y: Real = 1.5\n  \
               return if x < y {{ x as f64 }} else {{ light(s) to f64 }}\n\
             }}\n\
             test \"brands\" {{\n  assert rope(4, true) == 5 + 8 + 3 + 4\n  assert shade(2.5) == 9.0\n}}\n"
        )
    };
    let branded = program("brand ", "brand ", "brand ", "brand ", "brand ", "brand ");
    let plain = program("", "", "", "", "", "");
    // (a test build writes where each assert is, so the module without
    // its tests is compared, and the tests are run)
    let module = |source: &str| bytes_of(source, false).expect("it is built");
    assert_eq!(module(&branded), module(&plain));
    assert_eq!(run_tests(&built(&branded)), Ok(1));
    // (and each brand alone)
    for only in 0..6 {
        let brand = |i: usize| if i == only { "brand " } else { "" };
        let one = program(brand(0), brand(1), brand(2), brand(3), brand(4), brand(5));
        assert_eq!(module(&one), module(&plain), "brand {only}");
    }
}

/// A tuple written with a typed part is made a brand with `as`, also
/// where it is a part of a larger literal (reference 2.13). The
/// TypeScript compiler takes the inner tuple as it is.
#[test]
fn a_literal_with_a_typed_part_is_no_brand_inside_another() {
    let source = "type Pair = brand (a: u32, b: u32)\n\
        type Holds = (p: Pair, n: u32)\n\
        export func f(a: u32) -> u32 {\n  \
          let j: Holds = ((a, 2), 3)\n  \
          let k: [2]Pair = [(a, 1), (1, 2)]\n  \
          return j.n + k[0].a\n\
        }\n";
    assert_eq!(
        said(source),
        [
            "cannot assign (u32, int(2)) to Pair: a brand is made from typed values with as, (…) as Pair",
            "cannot assign (u32, int(1|2)) to Pair: a brand is made from typed values with as, (…) as Pair",
        ]
    );
    // (written out of untyped constants it is one)
    let untyped = "type Pair = brand (a: u32, b: u32)\n\
        type Holds = (p: Pair, n: u32)\n\
        export func f() -> u32 {\n  let j: Holds = ((1, 2), 3)\n  let k: [2]Pair = [(4, 1), (1, 2)]\n  return j.p.b + k[0].a\n}\n";
    built(untyped);
}

/// `min` and `max` are of numbers, and a brand of what is none has no
/// least and no most. The TypeScript compiler says nothing and writes a
/// call of a function `$min` that the module has not.
#[test]
fn a_brand_of_what_is_no_number_has_no_least() {
    let source = "enum Dir { North, South }\n\
        type Flag = brand bool\ntype Pair = brand (a: u32, b: u32)\ntype Way = brand Dir\n\
        export func f(g: Flag, p: Pair, w: Way) -> bool {\n  \
          let a = min(g, g)\n  let b = max(p, p)\n  let c = min(w, w)\n  return a == g\n\
        }\n";
    assert_eq!(
        said(source),
        ["min requires a numeric type, got Flag", "max requires a numeric type, got Pair", "min requires a numeric type, got Way"]
    );
}

/// `true` and `false` written where a brand of `bool` is wanted are
/// values of it (reference 2.13), also where that is a part of a tuple
/// or an element of an array. The TypeScript compiler takes one there
/// for a `bool`.
#[test]
fn a_bool_written_in_a_literal_is_a_value_of_a_brand_of_bool() {
    let source = "type Flag = brand bool\n\
        func on(g: Flag) -> u32 => if g == true { 1 } else { 0 }\n\
        test \"flags in literals\" {\n  \
          let q: (Flag, u32) = (true, 1)\n  \
          let r: [2]Flag = [true, false]\n  \
          assert on(q.0) + on(r[0]) + on(r[1]) == 2\n\
        }\n";
    assert_eq!(run_tests(&built(source)), Ok(1));
    // (beside a value of the brand the elements agree first, as in both compilers)
    let beside = "type Flag = brand bool\nfunc f(g: Flag) {\n  let s: [2]Flag = [g, false]\n}\n";
    assert_eq!(said(beside), ["elements have different types: Flag and bool (cast one explicitly)"]);
}
