//! What this compiler says of functions given at compile time that the
//! TypeScript compiler says otherwise (docs/design/rust-compiler.md).

use encantis_core::diag::Severity;
use encantis_core::{compile, Options};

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
