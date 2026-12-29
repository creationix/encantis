//! What this compiler says of enums that the TypeScript compiler says
//! otherwise, each a decision (docs/design/rust-compiler.md).

use encantis_core::diag::Severity;
use encantis_core::{compile, Options};

fn said(source: &str) -> Vec<String> {
    let compiled = compile(source, Options { tests: true });
    assert!(compiled.module.is_none(), "it is refused");
    compiled.diagnostics.into_iter().filter(|d| d.severity != Severity::Warning).map(|d| d.message).collect()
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

    let never = "enum Never {}\nfunc f(n: Never) -> u32 => if let A = n { 1 } else { 2 }\nfunc g(n: Never) -> u32 => if let A = n { 1 }\n";
    assert_eq!(said(never), ["enum 'Never' has no variants"]);

    let unknown = "enum Box { Empty, Full(n: Missing) }\n".to_string() + &uses("Box", "Empty", "Full(n)");
    assert_eq!(said(&unknown), ["unknown type 'Missing'"]);
}
