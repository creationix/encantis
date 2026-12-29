//! The limits the compiler itself sets (reference 2.12), each at its edge.

use encantis_cli::with_stack;
use encantis_core::lower::MAX_NESTING;
use encantis_core::syntax::parser::MAX_DEPTH;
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
        let bytes = bytes_of(&source, true, false).expect("the chain compiles to a valid module");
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

/// The count of a function's registers looks at the typed body once, not
/// once for each `if`: four times the `if`s take about four times as long,
/// where a count that walks the body for each takes sixteen times.
#[test]
fn many_ifs_are_counted_in_time_that_grows_with_them() {
    let ifs = |n: usize| format!("func f(c: bool) -> i32 {{\n  let p = 1\n{}  return p\n}}\n", "  p = if c { 7 } else { p }\n".repeat(n));
    let time = |n: usize| {
        let source = ifs(n);
        let start = std::time::Instant::now();
        let compiled = compile(&source, Options::default());
        assert!(compiled.module.is_some(), "{:?}", compiled.diagnostics.first());
        start.elapsed().as_secs_f64()
    };
    let (few, many) = (time(3000), time(12000));
    assert!(many < 8.0 * few + 0.5, "3000 ifs took {few} s and 12000 took {many} s");
}

const TOO_DEEP: &str = "nested more than 2000 deep: operators, calls, and the types and blocks in them nest 2000 deep at most";

/// What compiling says first, or nothing where it gives a valid module.
fn said(source: &str) -> Option<String> {
    let compiled = compile(source, Options::default());
    if let Some(first) = compiled.diagnostics.iter().find(|d| d.severity != encantis_core::diag::Severity::Warning) {
        return Some(first.message.clone());
    }
    bytes_of(source, false, false).err()
}

/// Operators nest as deep as the limit and no deeper (reference 2.12): an
/// expression is one deeper than its deepest operand, and a statement and a
/// block one deeper than what they hold.
#[test]
fn operators_nest_as_deep_as_the_limit_and_no_deeper() {
    with_stack(|| {
        let chain = |op: &str, terms: u32| format!("a{}", format!(" {op} a").repeat(terms as usize - 1));
        for (ty, op) in [("u32", "+"), ("bool", "||"), ("bool", "&&"), ("u8", "*"), ("f64", "+"), ("i64", "<<")] {
            let arrow = |terms| format!("export func f(a: {ty}) -> {ty} => {}\n", chain(op, terms));
            assert_eq!(said(&arrow(MAX_DEPTH)), None, "{op}");
            assert_eq!(said(&arrow(MAX_DEPTH + 1)).as_deref(), Some(TOO_DEEP), "{op}");
            // (in a block body: the return, and the block)
            let block = |terms| format!("export func f(a: {ty}) -> {ty} {{\n  return {}\n}}\n", chain(op, terms));
            assert_eq!(said(&block(MAX_DEPTH - 2)), None, "{op}");
            assert_eq!(said(&block(MAX_DEPTH - 1)).as_deref(), Some(TOO_DEEP), "{op}");
        }
        let calls = |n: u32| format!("func g(a: u32) -> u32 => a + 1\nexport func f(a: u32) -> u32 => a{}\n", ".g()".repeat(n as usize));
        // (a method call is two: the call, and the name after the dot)
        assert_eq!(said(&calls(MAX_DEPTH / 2 - 1)), None);
        assert_eq!(said(&calls(MAX_DEPTH / 2)).as_deref(), Some(TOO_DEEP));
        let constant = |terms: u32| format!("def k = 1{}\nexport func f() -> u32 => k\n", " + 1".repeat(terms as usize - 1));
        assert_eq!(said(&constant(MAX_DEPTH)), None);
        assert_eq!(said(&constant(MAX_DEPTH + 1)).as_deref(), Some(TOO_DEEP));
    });
}

/// The depth is counted through the blocks an `if` holds and the types an
/// expression names, so that no walk of a program is deeper than the limit.
#[test]
fn depth_counts_through_blocks_and_types() {
    with_stack(|| {
        // Each level: a chain whose first operand is an if that holds the level below
        let nest = |levels: u32, terms: u32| {
            let mut inner = String::from("a");
            for _ in 0..levels {
                inner = format!("(if a > 1 {{ {inner}{} }} else {{ a }})", " + a".repeat(terms as usize));
            }
            format!("export func f(a: u32) -> u32 => {inner}\n")
        };
        // A level is its chain and four more: the statement that is the
        // block's value, the block, the if and the group. 50 levels of 39
        // are 1950 deep around the innermost a, and of 40 are 2000.
        assert_eq!(said(&nest(50, 35)), None);
        assert_eq!(said(&nest(50, 36)).as_deref(), Some(TOO_DEEP));
        assert_eq!(said(&nest(60, 1900)).as_deref(), Some(TOO_DEEP));
        let loops = |terms: u32| {
            let open: String = (0..100).map(|i| format!("while a > {i} {{ ")).collect();
            format!("export func f(a: u32) -> u32 {{\n  {open}a = a{}{}\n  return a\n}}\n", " + a".repeat(terms as usize), " }".repeat(100))
        };
        assert_eq!(said(&loops(1700)), None);
        assert_eq!(said(&loops(1900)).as_deref(), Some(TOO_DEEP));
        let length = format!("func f(p: *[1{}]u8) {{ }}\n", " + 1".repeat(2100));
        assert_eq!(compile(&length, Options::default()).diagnostics[0].message, TOO_DEEP);
    });
}
