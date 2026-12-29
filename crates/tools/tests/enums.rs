//! What this compiler says of enums and optionals that the TypeScript
//! compiler says otherwise, each a decision (docs/design/rust-compiler.md)
//! or a bug of that compiler.

use encantis_core::diag::Severity;
use encantis_core::{compile, Options};

fn said(source: &str) -> Vec<String> {
    let compiled = compile(source, Options { tests: true });
    assert!(compiled.module.is_none(), "it is refused");
    compiled.diagnostics.into_iter().filter(|d| d.severity != Severity::Warning).map(|d| d.message).collect()
}

/// The warnings of a program that is built, each with the offset it is at.
fn warned(source: &str) -> Vec<(usize, String)> {
    let compiled = compile(source, Options { tests: true });
    assert!(compiled.module.is_some(), "it is built");
    compiled.diagnostics.into_iter().filter(|d| d.severity == Severity::Warning).map(|d| (d.span.start as usize, d.message)).collect()
}

/// A branch that names a variant an earlier one took never runs: that is
/// a warning, where its pattern is, and the program is built (reference
/// 6.3). A spec page's `errors` block holds no warning, so they are here.
#[test]
fn a_variant_taken_again_is_a_warning() {
    let source = "enum Dir { North, East, South }\n\
        export func f(d: Dir) -> u32 => if let North = d { 1 } elif let North = d { 9 } elif let East = d { 2 } elif let South = d { 3 }\n\
        export func g(d: Dir) -> u32 {\n  if let North = d { return 1 }\n  elif let East = d { return 2 }\n  elif let East = d { return 9 }\n  else { return 3 }\n}\n";
    let at = |nth: usize, word: &str| source.match_indices(word).nth(nth).map(|(at, _)| at + "elif let ".len()).unwrap();
    assert_eq!(
        warned(source),
        [
            (at(0, "elif let North"), "'North' is taken by an earlier branch: this one never runs".to_string()),
            (at(2, "elif let East"), "'East' is taken by an earlier branch: this one never runs".to_string()),
        ]
    );
    // (branches on two values are no chain, and neither is one with a bool)
    let apart = "enum Dir { North, South }\n\
        export func f(a: Dir, b: Dir, c: bool) -> u32 {\n  if let North = a { return 1 } elif let North = b { return 2 }\n  \
        if let North = a { return 3 } elif c { return 4 } elif let North = a { return 5 }\n  return 0\n}\n";
    assert_eq!(warned(apart), []);
}

/// An enum that is refused says its one error: what takes a value of it
/// apart, makes one or holds one says nothing more (reference 2.9).
#[test]
fn a_refused_enum_says_one_error() {
    let uses = |name: &str, first: &str, pattern: &str| {
        format!(
            "func f(e: {name}) -> u32 => if let {pattern} = e {{ 1 }} elif let {first} = e {{ 2 }}\n\
             func g(e: {name}) -> u32 {{\n  if let {pattern} = e {{ return 1 }}\n  while let {first} = e {{ return 2 }}\n  return 0\n}}\n\
             func h(e: {name}) -> u32 => if let {pattern} = e {{ 1 }}\n\
             func make() -> {name} => {first}\n\
             global start: {name} = {first}\n\
             type Held = (e: {name}, n: u32)\n\
             func held(h: Held) -> u32 => if let {first} = h.e {{ h.n }} else {{ 0 }}\n"
        )
    };
    let list = "enum List { Nil, Cons(head: u32, tail: List) }\n".to_string() + &uses("List", "Nil", "Cons(head, tail)");
    assert_eq!(said(&list), ["type 'List' contains itself: a type can only refer to itself through a pointer or a slice"]);

    let mut large = String::from("type D0 = (a: u8, b: u8)\n");
    for i in 1..14 {
        large.push_str(&format!("type D{i} = (a: D{}, b: D{})\n", i - 1, i - 1));
    }
    large.push_str("enum I { B, A(D13, D13) }\n");
    large.push_str(&uses("I", "B", "A(x, y)"));
    assert_eq!(said(&large), ["type 'I' is too large: written out in full it has more than 65536 parts"]);

    let never = "enum Never {}\nfunc f(n: Never) -> u32 => if let A = n { 1 } else { 2 }\nfunc g(n: Never) -> bool => n == n\n";
    assert_eq!(said(never), ["enum 'Never' has no variants"]);

    let unknown = "enum Box { Empty, Full(n: Missing) }\n".to_string() + &uses("Box", "Empty", "Full(n)");
    assert_eq!(said(&unknown), ["unknown type 'Missing'"]);
}

/// A `none` that a method is called on has nothing to take its type from.
/// The TypeScript compiler says nothing of it, and then cannot write the
/// call.
#[test]
fn a_none_that_a_method_is_called_on_has_no_type() {
    let source = "func twice(n: u32) -> u32 => n * 2\nexport func h() -> u32 => none.twice()\n";
    assert_eq!(said(source), ["none takes its type from where it is used: give it one, as in let p: ?*u8 = none"]);
}
