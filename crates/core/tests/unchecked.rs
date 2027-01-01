//! Where a program is taken at its word (`check --unchecked`, reference 9.4).
//! `spec --names` holds every program of the repository to the released list.

use encantis_core::diag::Severity;
use encantis_core::{compile, Options};

const TYPES: &str = "memory 1
type P = (x: u32, y: u32)
type S = (ptr: [*]mut u32, xs: []mut u32)
type Tag = brand u32
type Text = brand *u8
";

/// What is listed of a program, each with the text where it is.
#[track_caller]
fn listed(source: &str) -> Vec<(&'static str, String)> {
    let source = format!("{TYPES}{source}\n");
    let compiled = compile(&source, Options::default());
    let refused: Vec<_> = compiled.diagnostics.iter().filter(|d| d.severity != Severity::Warning).collect();
    assert!(refused.is_empty(), "{source}\n{refused:?}");
    let word = |at: u32| source[at as usize..].split([' ', ')', ']']).next().unwrap_or_default().to_string();
    compiled.unchecked.iter().map(|&(at, what)| (what.text(), word(at))).collect()
}

#[test]
fn each_read_write_length_and_cast_that_nothing_checks() {
    let (index, length) = ("index of a many-pointer", "length of a slice");
    let (address, pointee, range) = ("pointer from a number", "pointer to another type", "cast to a range");
    let cases: &[(&str, &[(&str, &str)])] = &[
        ("func f(p: [*]u32, i: u32) -> u32 => p[i]", &[(index, "i")]),
        ("func f(p: [*]mut u32, i: u32) { p[i] = 1 }", &[(index, "i")]),
        ("func f(p: [*]mut P, i: u32) { p[i].x += 1 }", &[(index, "i")]),
        ("func f(p: [*]mut P, i: u32) -> *mut u32 => &p[i].x", &[(index, "i")]),
        ("func f(s: *mut S, i: u32) { s.xs.ptr[i] = 1 }", &[(index, "i")]),
        ("func f(p: [*]u32, i: u32) -> u32 { func inner() -> u32 => p[i]\nreturn inner() }", &[(index, "i")]),
        ("func f(p: [*]mut u32, n: u32) { p[..n] = 0 }", &[(length, "n")]),
        ("func f(p: [*]mut u32, n: u32) -> []u32 => p[0..n]", &[(length, "n")]),
        ("func f(p: [*]mut u32, n: u32) -> []u32 => (p, n)", &[(length, "(p,")]),
        ("func f(s: *mut S, n: u32) { s.xs.len = n }", &[(length, "s.xs.len")]),
        ("func f(s: *mut S, p: [*]mut u32) { s.xs.ptr = p }", &[(length, "s.xs.ptr")]),
        ("func f(s: *mut S) { s.xs.ptr += 1 }", &[(length, "s.xs.ptr")]),
        ("func f(p: *mut []u32, n: u32) { p.len = n }", &[(length, "p.len")]),
        ("func f(xs: []u32) -> []u32 { let ys = xs  ys.len = 1  return ys }", &[(length, "ys.len")]),
        ("func f(p: [*]u8, i: u32) { assert p[i] == 0 }", &[(index, "i")]),
        ("func f(p: [*]?*u8, i: u32) -> u8 { if let q = p[i] { return q.* }\nreturn 2 }", &[(index, "i")]),
        ("func f(n: u32) -> *u8 => (n) as *u8", &[(address, "as")]),
        ("func f(g: (u32) -> u32) -> *u32 => g as *u32", &[(address, "as")]),
        ("func f(b: bool) -> *u8 => b as *u8", &[(address, "as")]),
        ("global g: *i32 = 16 as *i32", &[(address, "as")]),
        ("func f(p: *u8) -> *u32 => p as *u32", &[(pointee, "as")]),
        ("func f(x: u32) -> u32#4 => x as u32#4", &[(range, "as")]),
        ("func f(x: f64) -> u32#4 => x to u32#4", &[(range, "to")]),
        ("func f(x: f32) -> u32#4 => x asbits u32#4", &[(range, "asbits")]),
        ("func f() -> u32#2147483648 => (4294967296.0:f32) asbits u32#2147483648", &[]),
        ("func f(c: bool) -> u32#4 => (if c { 1.0 } else { 2.0 }) to u32#4", &[(range, "to")]),
        ("func f(c: bool) -> u32#4 => (if c { 1 } else { 9 }) as u32#4", &[(range, "as")]),
        // (a known one that traps, as no u32 holds it)
        ("func f() -> u32#4 => (4294967296.0:f32) to u32#4", &[(range, "to")]),
        ("func f() -> u32#4 => (-1.0:f64) to u32#4", &[(range, "to")]),
        ("func f(x: f32, p: *[4]u8) -> u8 => p[(x /* ) */ /* as */) asbits u32#4]", &[(range, "asbits")]),
        ("func f(x: u32) -> u32#4 => x /* as\n */ as u32#4", &[(range, "as")]),
        ("func f(b: bool) -> u32#1 => b as u32#1", &[(range, "as")]),
        ("func f(p: *u32) -> u32#9 => p as u32#9", &[(range, "as")]),
        // (once for all the instances of a generic, where it is written)
        (
            "func at(comptime T: type, p: [*]T, i: u32) -> T => p[i]\nfunc f(p: [*]u8, q: [*]u32) -> u32 => p.at(1) + q.at(2)",
            &[(index, "i")],
        ),
    ];
    for (source, wanted) in cases {
        let wanted: Vec<(&str, String)> = wanted.iter().map(|(what, word)| (*what, word.to_string())).collect();
        assert_eq!(listed(source), wanted, "{source}");
    }
}

#[test]
fn nothing_that_is_checked_or_known() {
    for source in [
        "func f(xs: []u32, i: u32) -> u32 => xs[i] ?? 0",
        "func f(xs: []mut u32, i: u32) { return when i >= xs.len\nxs[i] = 1 }",
        "func f(xs: []u32, n: u32) -> []u32 => xs[..n] ?? &[]",
        "func f(p: *[4]u32, i: u32#4) -> u32 => p[i]",
        "func f(p: *mut u32) -> *u32 => p as *u32",
        "func f(p: *u8) -> u32 => p as u32",
        "func f() -> (u32, u32) => (1, 2)",
        "func f(comptime T: type, p: [*]T, i: u32) -> T => p[i]     // in no program: nothing calls it",
        "test \"t\" { let p = 8 as [*]u8\nassert p[0] == 0 }",
        // A number that is one of the range whatever it is
        "func f(x: u32#3) -> u32#4 => x as u32#4",
        "func f() -> u32#4 => 3 as u32#4",
        "func f() -> u32#4 => (3.9:f64) to u32#4",
        "data buf = mut [0:u8; 4]\nfunc f() -> u32#9 => (buf as u32) as u32#9",
        "func f(b: bool) -> u32#2 => b as u32#2",
        "func f(b: bool) -> u32#4 => (if b { 1 } else { 2 }) as u32#4",
        "func f(x: u8) -> u32#256 => x as u32#256",
        "func f() -> u32#4 => sizeof(u8) as u32#4",
        "func f(p: *u32) -> u64#4294967296 => p as u64#4294967296",
        // A brand alone is new
        "func f(x: u32) -> Tag => x as Tag",
        "func f(p: *u8) -> Text => p as Text",
        "func f(text: Text) -> *u8 => text as *u8",
    ] {
        assert_eq!(listed(source), [], "{source}");
    }
}
