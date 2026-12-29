//! The limits the compiler itself sets (reference 2.12), each at its edge.

use encantis_core::lower::MAX_NESTING;
use encantis_core::{compile, Options};
use encantis_tools::run::{bytes_of, run_tests};

fn chain(arms: u32, value: bool) -> String {
    let mut source = String::from(if value {
        "export func code(d: u32) -> u32 => if d == 0 { 0 }\n"
    } else {
        "export func code(d: u32) -> u32 {\n  if d == 0 { return 0 }\n"
    });
    for i in 1..arms {
        source.push_str(&if value { format!("  elif d == {i} {{ {i} }}\n") } else { format!("  elif d == {i} {{ return {i} }}\n") });
    }
    source.push_str(if value { "  else { 9 }\n" } else { "  return 9\n}\n" });
    source.push_str(&format!(
        "test \"the last branch and the else\" {{\n  assert code({}) == {}\n  assert code({arms}) == 9\n}}\n",
        arms - 1,
        arms - 1
    ));
    source
}

/// A chain of elifs is ifs in elses, however long (reference 11.3): its
/// length costs the compiler no stack, and the module runs.
#[test]
fn a_long_chain_of_elifs_nests_and_runs() {
    for value in [false, true] {
        let source = chain(3000, value);
        let bytes = bytes_of(&source, true).expect("the chain compiles to a valid module");
        assert_eq!(run_tests(&bytes), Ok(1));
        let plain = compile(&source, Options::default()).module.expect("it compiles");
        assert_eq!(encantis_core::lower::nesting(&plain.funcs[0].body), 3000);
    }
}

#[test]
fn code_nests_as_deep_as_the_limit_and_no_deeper() {
    let at = compile(&chain(MAX_NESTING, false), Options::default());
    assert!(at.module.is_some(), "{:?}", at.diagnostics.first());
    let over = compile(&chain(MAX_NESTING + 1, false), Options::default());
    assert!(over.module.is_none());
    assert_eq!(
        over.diagnostics[0].message,
        "function 'code' nests its code 10001 deep in wasm: its ifs, blocks and loops are at most 10000 one inside another"
    );
    assert_eq!(over.diagnostics[0].span.start, 0);
}
