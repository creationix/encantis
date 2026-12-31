//! What this compiler says of functions given at compile time, and of
//! values of a function type, that the TypeScript compiler says otherwise,
//! each as the reference has it (docs/design/rust-compiler.md).

use encantis_core::diag::Severity;
use encantis_core::{compile, Options};
use encantis_tools::run::{bytes_of, run_tests};

fn said(source: &str) -> Vec<String> {
    let compiled = compile(source, Options { tests: true, ..Options::default() });
    assert!(compiled.module.is_none(), "it is refused");
    compiled.diagnostics.into_iter().filter(|d| d.severity != Severity::Warning).map(|d| d.message).collect()
}

/// A comptime parameter whose type is a function type is a function's name
/// (reference 8.6), also where the type is in parentheses or is named by a
/// type that is.
#[test]
fn a_function_type_in_parentheses_is_one() {
    let source = "type Step = ((i32) -> i32)\n\
        func dbl(x: i32) -> i32 => x * 2\n\
        func once(comptime f: ((i32) -> i32), x: i32) -> i32 => f(x)\n\
        func twice(comptime f: Step, x: i32) -> i32 => once(f, f(x))\n\
        test \"given\" {\n  assert twice(dbl, 3) == 12\n}\n";
    assert_eq!(run_tests(&bytes_of(source, true, false).expect("it is built")), Ok(1));
}

/// A function has no run-time value (reference 3.4), so what a value of a
/// function type is called with is all that is checked of the call, whatever
/// names the type.
#[test]
fn calling_a_value_of_a_function_type_is_not_supported() {
    let source = "type F = (u32) -> u32\n\
        type Handler = (run: F, n: u32)\n\
        func named(f: F, x: u32) -> u32 => f(x)\n\
        func grouped(f: F, x: u32) -> u32 => (f)(x)\n\
        func element(fs: *[2]F, x: u32) -> u32 => fs[0](x)\n\
        func field(h: Handler, x: u32) -> u32 => h.run(x)\n";
    let not = "calling a function value is not supported yet: only a function named directly, or a comptime function parameter (comptime f: (u32) -> u32), can be called";
    assert_eq!(said(source), [not; 4]);
}

/// Two values of a function type do not compare, and no operator takes one
/// (reference 4.3: nothing else compares).
#[test]
fn no_operator_takes_a_value_of_a_function_type() {
    let source = "type F = (u32) -> u32\n\
        func same(f: F, g: F) -> bool => f == g\n\
        func before(f: F, g: F) -> bool => f < g\n\
        func nothing(f: F) -> bool => f == 0\n\
        func next(f: F) -> u32 => f + 1\n";
    assert_eq!(
        said(source),
        [
            "'==' cannot be applied to F and F",
            "'<' cannot be applied to F and F",
            "'==' cannot be applied to F and int(0)",
            "'+' cannot be applied to F and int(1)",
        ]
    );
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
