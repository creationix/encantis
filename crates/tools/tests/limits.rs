//! The limits the compiler itself sets (reference 2.12), each at its edge.

use encantis_cli::with_stack;
use encantis_core::lower::MAX_NESTING;
use encantis_core::sema::{MAX_PUT_IN, MAX_TAKEN_IN};
use encantis_core::syntax::parser::MAX_DEPTH;
use encantis_core::{compile, compile_sources, Options};
use encantis_tools::run::{bytes_of, run_tests};
use encantis_tools::split::sources_in;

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

/// A function is named as its own file writes it, whichever file of the
/// program that is: the place that is said beside it names the file.
#[test]
fn a_function_of_another_file_is_named_as_it_is_there() {
    let lib = chain(MAX_NESTING + 1, false);
    let text = format!("import \"./lib\" (\"code\")\nexport func e(d: u32) -> u32 => code(d)\n//// lib.ents\n{lib}");
    let sources = sources_in(&text, false).expect("the program parses");
    let over = compile_sources(&sources, Options::default());
    assert_eq!(
        over.diagnostics[0].message,
        "function 'code' nests its code 10001 deep in wasm: its ifs, blocks and loops are at most 10000 one inside another"
    );
    assert_eq!(sources.shown(sources.file_at(over.diagnostics[0].span.start)), "lib.ents");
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

/// A range that an `if let` tests is written again with its parts held
/// where the branch sets what its bounds are read from. The branch is then
/// lowered again once, and not once for each range around it.
#[test]
fn ranges_in_ranges_are_written_again_once() {
    let ranges = |depth: usize| {
        let mut source = String::from("export memory\ndata xs = mut [1:u32, 2, 3, 4]\n");
        source += "export func f(a: u32, b: u32) -> u32 {\n  let r: u32 = 0\n";
        for i in 0..depth {
            source += &format!("  if let s{i} = xs[a..b] {{\n    for x in s{i} {{ r += x }}\n");
        }
        source += "  a = 0\n  b = 2\n";
        for i in (0..depth).rev() {
            source += &format!("  for x in s{i} {{ r += x * 2 }} }}\n");
        }
        source + "  return r\n}\ntest \"f\" { assert f(1, 3) == " + &(15 * depth).to_string() + " }\n"
    };
    let time = |depth: usize| {
        let start = std::time::Instant::now();
        let bytes = bytes_of(&ranges(depth), true, false).expect("a valid module");
        let took = start.elapsed().as_secs_f64();
        assert_eq!(run_tests(&bytes), Ok(1));
        took
    };
    let (few, many) = (time(8), time(18));
    assert!(many < 20.0 * few + 0.5, "8 ranges took {few} s and 18 took {many} s");
}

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

// ------------------------------------------------- what a function takes in

const ONE_INSIDE_ANOTHER: &str = "inline bodies and def values are at most 100 one inside another";
const NO_INLINE: &str = "declare it without inline";
const ITS_NUMBER: &str = "write the number it comes to as its value";

fn takes_in_too_many(body: &str, name: &str, counts: u32, advice: &str) -> String {
    format!(
        "{body} takes in more than 10000 inline bodies and def values, counted through what each takes in (here '{name}' is {counts} of them); {advice}"
    )
}

fn nests_too_deep(what: &str, deep: u32, advice: &str) -> String {
    format!(
        "{what} put in here nests {deep} deep: operators, calls, statements and blocks nest 2000 deep at most, counted through the inline bodies and def values put in; {advice}"
    )
}

/// The one thing compiling refuses, and where: none where it gives a valid
/// module whose tests pass.
fn refused(source: &str) -> Option<(String, usize)> {
    let compiled = compile(source, Options { tests: true, ..Options::default() });
    let errors: Vec<_> = compiled.diagnostics.iter().filter(|d| d.severity != encantis_core::diag::Severity::Warning).collect();
    match errors.as_slice() {
        [] => {
            let bytes = bytes_of(source, true, false).expect("a valid module");
            run_tests(&bytes).expect("its tests pass");
            None
        }
        [one] => Some((one.message.clone(), one.span.start as usize)),
        several => panic!("one error, not {}: {:?}", several.len(), several.iter().map(|d| &d.message).collect::<Vec<_>>()),
    }
}

/// How many times the function `f` of a source sets a global: once for
/// each body of `bump` that is written out in it.
fn bodies_written(source: &str) -> usize {
    let module = compile(source, Options::default()).module.expect("it compiles");
    let f = module.funcs.iter().find(|func| func.name == "f").expect("the function f");
    let mut sets = 0;
    for instr in &f.body {
        instr.walk(&mut |i| sets += matches!(i, encantis_core::wasm::Instr::GlobalSet(..)) as usize);
    }
    sets
}

/// Where the last `part` of a source is.
fn last(source: &str, part: &str) -> usize {
    source.rfind(part).expect("the part is in the source")
}

/// `count` inline functions, each calling the one before `calls` times, and
/// what `user` writes after them.
fn inline_functions(count: u32, calls: u32, user: &str) -> String {
    let mut source = String::from("inline func a0(x: u32) -> u32 => x + 1\n");
    for i in 1..count {
        let call = format!("a{}(x)", i - 1);
        source.push_str(&format!("inline func a{i}(x: u32) -> u32 => {}\n", vec![call; calls as usize].join(" + ")));
    }
    source + user
}

/// The same of defs: each names the one before `uses` times.
fn defs(count: u32, uses: u32, user: &str) -> String {
    let mut source = String::from("def a0 = 1\n");
    for i in 1..count {
        source.push_str(&format!("def a{i} = {}\n", vec![format!("a{}", i - 1); uses as usize].join(" + ")));
    }
    source + user
}

/// Bodies and values are put in one inside another as deep as the limit
/// and no deeper (reference 2.12), whichever of the two each is.
#[test]
fn bodies_and_values_are_put_in_as_deep_as_the_limit_and_no_deeper() {
    let calls = |count: u32| {
        let user = format!("export func f(x: u32) -> u32 => a{}(x)\ntest \"it runs\" {{ assert f(1) == 2 }}\n", count - 1);
        inline_functions(count, 1, &user)
    };
    assert_eq!(refused(&calls(MAX_PUT_IN)), None);
    let over = calls(MAX_PUT_IN + 1);
    let message = format!("inline 'a100' is put in 101 deep here: {ONE_INSIDE_ANOTHER}; {NO_INLINE}");
    assert_eq!(refused(&over), Some((message, last(&over, "a100(x)\ntest"))));

    let names = |count: u32| defs(count, 1, &format!("export func f() -> u32 => a{}\ntest \"it runs\" {{ assert f() == 1 }}\n", count - 1));
    assert_eq!(refused(&names(MAX_PUT_IN)), None);
    let over = names(MAX_PUT_IN + 1);
    let message = format!("def 'a100' is put in 101 deep here: {ONE_INSIDE_ANOTHER}; {ITS_NUMBER}");
    assert_eq!(refused(&over), Some((message, last(&over, "a100\ntest"))));

    // A body that names a def is one deeper than the def's value
    let mixed = |count: u32| {
        let user =
            format!("inline func g() -> u32 => a{}\nexport func f() -> u32 => g()\ntest \"it runs\" {{ assert f() == 1 }}\n", count - 1);
        defs(count, 1, &user)
    };
    assert_eq!(refused(&mixed(MAX_PUT_IN - 1)), None);
    let over = mixed(MAX_PUT_IN);
    let message = format!("inline 'g' is put in 101 deep here: {ONE_INSIDE_ANOTHER}; {NO_INLINE}");
    assert_eq!(refused(&over), Some((message, last(&over, "g()\ntest"))));
}

/// One function takes in as many bodies and values as the limit and no
/// more (reference 2.12), counted through what each takes in.
#[test]
fn a_function_takes_in_as_many_as_the_limit_and_no_more() {
    // A call counts one
    let calls = |count: u32| {
        let lines = "  y = g(y)\n".repeat(count as usize);
        format!(
            "inline func g(x: u32) -> u32 => x + 1\nexport func f(x: u32) -> u32 {{\n  let y = x\n{lines}  return y\n}}\ntest \"it runs\" {{ assert f(0) == {count} }}\n"
        )
    };
    assert_eq!(refused(&calls(MAX_TAKEN_IN)), None);
    let over = calls(MAX_TAKEN_IN + 1);
    assert_eq!(refused(&over), Some((takes_in_too_many("function 'f'", "g", 1, NO_INLINE), last(&over, "g(y)"))));

    // And what its body takes in: a12 takes in 8190, so a call of it is 8191
    let tree = |more: u32| {
        let lines = "  y = a0(y)\n".repeat(more as usize);
        let user = format!(
            "export func f(x: u32) -> u32 {{\n  let y = a12(x)\n{lines}  return y\n}}\ntest \"it runs\" {{ assert f(0) == {} }}\n",
            4096 + more
        );
        inline_functions(13, 2, &user)
    };
    assert_eq!(refused(&tree(MAX_TAKEN_IN - 8191)), None);
    let over = tree(MAX_TAKEN_IN - 8190);
    assert_eq!(refused(&over), Some((takes_in_too_many("function 'f'", "a0", 1, NO_INLINE), last(&over, "a0(y)"))));
    // (an inline function is held to it where it is declared, and what calls it says nothing more)
    let over = inline_functions(14, 2, "export func f(x: u32) -> u32 => a13(x) + a13(x)\n");
    assert_eq!(refused(&over), Some((takes_in_too_many("inline 'a13'", "a12", 8191, NO_INLINE), last(&over, "a12(x)\nexport"))));

    // A name of a def counts as a call does, in a function, a test and a global's value
    let names = |count: u32| {
        let lines = "  y += k\n".repeat(count as usize);
        format!(
            "def k = 2\nexport func f() -> u32 {{\n  let y: u32 = 0\n{lines}  return y\n}}\ntest \"it runs\" {{ assert f() == {} }}\n",
            2 * count
        )
    };
    assert_eq!(refused(&names(MAX_TAKEN_IN)), None);
    let over = names(MAX_TAKEN_IN + 1);
    assert_eq!(refused(&over), Some((takes_in_too_many("function 'f'", "k", 1, ITS_NUMBER), last(&over, "k\n  return"))));
    let test = |count: u32| {
        format!("def k = 2\ntest \"sums\" {{\n  let y: u32 = 0\n{}  assert y == {}\n}}\n", "  y += k\n".repeat(count as usize), 2 * count)
    };
    assert_eq!(refused(&test(MAX_TAKEN_IN)), None);
    let over = test(MAX_TAKEN_IN + 1);
    assert_eq!(refused(&over), Some((takes_in_too_many("test 'sums'", "k", 1, ITS_NUMBER), last(&over, "k\n  assert"))));
    // (a12 is 4096, and names 8190 values: 4095 of its own, and as many again)
    let global = |uses: &str| defs(13, 2, &format!("global g: u32 = {uses}\nexport func f() -> u32 => g\n"));
    assert_eq!(refused(&(global("a11 + a10 + a9 + a9 + a0") + "test \"it runs\" { assert f() == 4097 }\n")), None);
    let over = global("a12 + a12");
    assert_eq!(refused(&over), Some((takes_in_too_many("global 'g'", "a12", 8191, ITS_NUMBER), last(&over, "a12\nexport"))));
    // (the second is not put in at all: the function says so once every body is checked)
    let over = defs(13, 2, "export func f() -> u32 => a12 + a12\n");
    assert_eq!(refused(&over), Some((takes_in_too_many("function 'f'", "a12", 8191, ITS_NUMBER), last(&over, "a12\n"))));
    let over = defs(14, 2, "export func f() -> u32 => a13\n");
    assert_eq!(refused(&over), Some((takes_in_too_many("def 'a13'", "a12", 8191, ITS_NUMBER), last(&over, "a12\nexport"))));
}

/// A deferred call is written out at each way out of its block (reference
/// 5.4), and what it takes in counts at each.
#[test]
fn a_deferred_call_counts_where_it_is_written_out() {
    // At each return after it, and at the end of its block
    let returns = |count: u32| {
        let lines: String = (0..count).map(|i| format!("  return when x == {i}\n")).collect();
        format!(
            "global n: u32 = 0\ninline func bump() {{ n += 1 }}\nexport func f(x: u32) {{\n  defer bump()\n{lines}}}\ntest \"it runs\" {{\n  f(0)\n  f({count})\n  assert n == 2\n}}\n"
        )
    };
    assert_eq!(refused(&returns(MAX_TAKEN_IN - 1)), None);
    // (what is counted is what is written out, one for one)
    assert_eq!(bodies_written(&returns(MAX_TAKEN_IN - 1)), MAX_TAKEN_IN as usize);
    let over = returns(MAX_TAKEN_IN);
    assert_eq!(refused(&over), Some((takes_in_too_many("function 'f'", "bump", 1, NO_INLINE), last(&over, "bump()\n  return"))));
    // (a block that ends by leaving is not left twice)
    let leaves = |count: u32| {
        let lines: String = (0..count - 1).map(|i| format!("  return when x == {i}\n")).collect();
        format!(
            "global n: u32 = 0\ninline func bump() {{ n += 1 }}\nexport func f(x: u32) {{\n  defer bump()\n{lines}  return\n}}\ntest \"it runs\" {{\n  f(0)\n  f({count})\n  assert n == 2\n}}\n"
        )
    };
    assert_eq!(refused(&leaves(MAX_TAKEN_IN)), None);
    assert_eq!(bodies_written(&leaves(MAX_TAKEN_IN)), MAX_TAKEN_IN as usize);
    assert!(refused(&leaves(MAX_TAKEN_IN + 1)).is_some());
    // A break and a continue write out what was deferred in the loop they leave
    let loops = |count: u32| {
        let lines: String = (0..count / 2).map(|i| format!("    continue when i == {i}\n    break when x == {i}\n")).collect();
        format!(
            "global n: u32 = 0\ninline func bump() {{ n += 1 }}\nexport func f(x: u32) {{\n  for i in 3 {{\n    defer bump()\n{lines}  }}\n}}\ntest \"it runs\" {{\n  f({count})\n  assert n == 3\n}}\n"
        )
    };
    assert_eq!(refused(&loops(MAX_TAKEN_IN - 2)), None);
    assert_eq!(bodies_written(&loops(MAX_TAKEN_IN - 2)), MAX_TAKEN_IN as usize - 1);
    assert!(refused(&loops(MAX_TAKEN_IN)).is_some());
    // Two deferred calls, one in a block of the other's block, and a
    // call that is not deferred: each way out writes what it leaves
    let nested = "global n: u32 = 0\ninline func bump() { n += 1 }\nexport func f(x: u32) {\n  defer bump()\n  bump()\n  if x > 1 {\n    defer bump()\n    return when x == 2\n    bump()\n  }\n  return when x == 3\n}\n";
    // (the return in the if: both; the end of the if: its own; the return after it and the end: the first; and the two calls)
    assert_eq!(bodies_written(nested), 7);
    let filled =
        |more: u32| nested.replace("  return when x == 3\n", &format!("  return when x == 3\n{}", "  bump()\n".repeat(more as usize)));
    assert_eq!(refused(&filled(MAX_TAKEN_IN - 7)), None);
    assert_eq!(bodies_written(&filled(MAX_TAKEN_IN - 7)), MAX_TAKEN_IN as usize);
    assert!(refused(&filled(MAX_TAKEN_IN - 6)).is_some());
}

/// The programs of issue 864, and chains far longer than the limit: each
/// is refused at once, where it goes over, on a stack of any size.
#[test]
fn what_would_be_written_out_without_end_is_refused_at_once() {
    let quickly = |source: &str| {
        let started = std::time::Instant::now();
        let said = refused(source);
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(10), "refused after {took:?}");
        said.expect("it is refused")
    };
    // 2^40 terms
    let doubling = defs(41, 2, "export func f() -> i64 => a40\n");
    assert_eq!(quickly(&doubling), (takes_in_too_many("def 'a13'", "a12", 8191, ITS_NUMBER), last(&doubling, "a12\ndef a14")));
    // 2^22 bodies
    let tree = inline_functions(23, 2, "export func f(x: u32) -> u32 => a22(x)\n");
    assert_eq!(quickly(&tree), (takes_in_too_many("inline 'a13'", "a12", 8191, NO_INLINE), last(&tree, "a12(x)\ninline func a14")));
    let deep_call = format!("inline 'a100' is put in 101 deep here: {ONE_INSIDE_ANOTHER}; {NO_INLINE}");
    let deep_name = format!("def 'a100' is put in 101 deep here: {ONE_INSIDE_ANOTHER}; {ITS_NUMBER}");
    for count in [3000, 100_000] {
        let chain = inline_functions(count, 1, &format!("export func f(x: u32) -> u32 => a{}(x)\n", count - 1));
        assert_eq!(quickly(&chain), (deep_call.clone(), last(&chain, "a100(x)\ninline func a102")));
        let chain = defs(count, 1, &format!("export func f() -> i64 => a{}\n", count - 1));
        assert_eq!(quickly(&chain), (deep_name.clone(), last(&chain, "a100\ndef a102")));
    }
    // (each declared before the one it calls)
    let mut backwards = String::from("export func f(x: u32) -> u32 => a99999(x)\n");
    for i in (1..100_000).rev() {
        backwards.push_str(&format!("inline func a{i}(x: u32) -> u32 => a{}(x)\n", i - 1));
    }
    backwards.push_str("inline func a0(x: u32) -> u32 => x + 1\n");
    assert_eq!(quickly(&backwards), (deep_call, last(&backwards, "a100(x)\ninline func a100(")));
}

/// A body or a value put in nests as deep as where it is put in and its own
/// depth together, and that is no deeper than a program nests (reference
/// 2.12): the compiler walks what it has put in, too.
#[test]
fn nesting_counts_through_what_is_put_in() {
    with_stack(|| {
        let terms = |first: &str, more: &str, count: u32| format!("{first}{}", more.repeat(count as usize - 1));
        // A body is one deeper than its call: 1000 and 1000
        let call = |count: u32| {
            format!(
                "inline func g(x: u32) -> u32 => {}\nexport func f(x: u32) -> u32 => {}\ntest \"it runs\" {{ assert f(1) == {} }}\n",
                terms("x", " + x", 1000),
                terms("g(x)", " + x", count),
                999 + count
            )
        };
        assert_eq!(refused(&call(1000)), None);
        let over = call(1001);
        assert_eq!(refused(&over), Some((nests_too_deep("inline 'g'", 2001, NO_INLINE), last(&over, "g(x)"))));
        // A value is as deep as its name: 1000 where the 1001st is
        let name = |count: u32| {
            format!(
                "def k = {}\nexport func f() -> u32 => {}\ntest \"it runs\" {{ assert f() == {} }}\n",
                terms("1", " + 1", 1000),
                terms("k", " + 1", count),
                999 + count
            )
        };
        assert_eq!(refused(&name(1001)), None);
        let over = name(1002);
        assert_eq!(refused(&over), Some((nests_too_deep("def 'k'", 2001, ITS_NUMBER), last(&over, "k + 1"))));
        // A hundred bodies one inside another, each 20 deep where it calls
        // the next: 1981 below the call in f
        let bodies = |each: u32, top: u32| {
            let mut source = String::from("inline func a0(x: u32) -> u32 => x\n");
            for i in 1..MAX_PUT_IN {
                source.push_str(&format!("inline func a{i}(x: u32) -> u32 => {}\n", terms(&format!("a{}(x)", i - 1), " + x", each)));
            }
            let result = (MAX_PUT_IN - 1) * (each - 1) + top;
            source
                + &format!(
                    "export func f(x: u32) -> u32 => {}\ntest \"it runs\" {{ assert f(1) == {result} }}\n",
                    terms("a99(x)", " + x", top)
                )
        };
        assert_eq!(refused(&bodies(20, 19)), None);
        // (on the part of its stack the compiler is said to need for a
        // program that nests as deep, encantis_core::STACK)
        let part = if cfg!(debug_assertions) { 2 } else { 10 };
        let at = bodies(20, 19);
        let small = std::thread::Builder::new().stack_size(encantis_core::STACK / part);
        let built = small.spawn(move || compile(&at, Options::default()).module.is_some()).expect("a thread").join();
        assert!(matches!(built, Ok(true)));
        let over = bodies(20, 20);
        assert_eq!(refused(&over), Some((nests_too_deep("inline 'a99'", 2001, NO_INLINE), last(&over, "a99(x)"))));
        // (each as deep as a program nests: the walk of what was put in
        // would be 200000 deep, on a stack that holds 2000)
        let over = bodies(MAX_DEPTH - 1, MAX_DEPTH - 1);
        assert_eq!(refused(&over), Some((nests_too_deep("inline 'a1'", 3999, NO_INLINE), last(&over, "a1(x)"))));
        // A deferred call is as deep as the way out it is written at: each
        // `if` around the return is three (the statement, the `if`, its
        // block), and the body is 1702 deep
        let deferred = |ifs: u32| {
            let open: String = (0..ifs).map(|i| format!("if x > {i} {{ ")).collect();
            format!(
                "global n: u32 = 0\ninline func g(x: u32) {{ n = {} }}\nexport func f(x: u32) {{\n  defer g(x)\n  {open}return{}\n}}\ntest \"it runs\" {{\n  f(1)\n  assert n == 1700\n}}\n",
                terms("x", " + x", 1700),
                " }".repeat(ifs as usize)
            )
        };
        assert_eq!(refused(&deferred(98)), None);
        let over = deferred(99);
        assert_eq!(refused(&over), Some((nests_too_deep("inline 'g'", 2002, NO_INLINE), last(&over, "g(x)\n  if"))));
    });
}

/// A def and a call of an inline function count where they are a part of a
/// value of several registers as they do anywhere: in a tuple, a struct by
/// position and by name, an array, a repeat and a pattern, and where a type
/// gives a literal its layout.
#[test]
fn what_is_put_in_counts_in_values_of_several_registers() {
    with_stack(|| {
        // Two for a line: a call, then a name
        let shapes = [
            ("let p: (u32, u32) = (0, 0)", "p = (g(p.0), k)", "p.0"),
            ("let p: P = P(0, 0)", "p = P(g(p.x), k)", "p.x"),
            ("let p: P = P(0, 0)", "p = P(y: g(p.y), x: k)", "p.y"),
            ("let p: P = (0, 0)", "p = (y: g(p.y), x: k)", "p.y"),
            ("let p: [2]u32 = [0, 0]", "p = [g(p[0]), k]", "p[0]"),
            ("let a: u32 = 0\n  let b: u32 = 0", "(a, b) = (g(a), k)", "a"),
        ];
        for (declared, line, result) in shapes {
            let program = |lines: u32| {
                format!(
                    "def k = 2\ntype P = (x: u32, y: u32)\nglobal n: u32 = 0\ninline func g(x: u32) -> u32 {{\n  n += 1\n  return x + 1\n}}\nexport func f() -> u32 {{\n  {declared}\n{}  return {result}\n}}\ntest \"it runs\" {{ assert f() == {lines} }}\n",
                    format!("  {line}\n").repeat(lines as usize)
                )
            };
            let most = MAX_TAKEN_IN / 2;
            assert_eq!(refused(&program(most)), None, "{line}");
            // (what is counted is what is written out: the element of a repeat once)
            assert_eq!(bodies_written(&program(most)), most as usize, "{line}");
            let over = program(most + 1);
            assert_eq!(refused(&over), Some((takes_in_too_many("function 'f'", "g", 1, NO_INLINE), last(&over, "g("))), "{line}");
        }
        // A pattern in a `let` takes what its value does
        let lets = format!(
            "def k = 2\nglobal n: u32 = 0\ninline func g(x: u32) -> u32 {{\n  n += 1\n  return x + 1\n}}\nexport func f() -> u32 {{\n  let a: u32 = 0\n{}  return a\n}}\ntest \"it runs\" {{ assert f() == 1000 }}\n",
            "  if true { let (c, d) = (g(a), (k):u32)\n    a = c + d - 2 }\n".repeat(1000)
        );
        assert_eq!(refused(&lets), None);
        assert_eq!(bodies_written(&lets), 1000);
        // The element of a repeat is written out for each element, and an
        // inline body in it counts as often: 2 a line, and 1 for the name
        let repeats = |lines: u32| {
            format!(
                "def k = 0\nglobal n: u32 = 0\ninline func g(x: u32) -> u32 {{\n  n += 1\n  return x + 1\n}}\nexport func f() -> u32 {{\n  let p: [2]u32 = [0; 2]\n{}  return p[1]\n}}\ntest \"it runs\" {{ assert f() == {lines} }}\n",
                "  p = [g(p[0]) + k; 2]\n".repeat(lines as usize)
            )
        };
        let most = MAX_TAKEN_IN / 3;
        assert_eq!(refused(&repeats(most)), None);
        assert_eq!(bodies_written(&repeats(most)), 2 * most as usize);
        // (3333 lines are 9999, and the call of the next 2 more)
        let over = repeats(most + 1);
        assert_eq!(refused(&over), Some((takes_in_too_many("function 'f'", "g", 1, NO_INLINE), last(&over, "g("))));
        // (a def's value is not counted again: the registers hold it)
        let filled = "def k = 7\nexport func f() -> u32 {\n  let p: [20000]u32 = [k; 20000]\n  return p[19999]\n}\ntest \"it runs\" { assert f() == 7 }\n";
        assert_eq!(refused(filled), None);
        // (a repeat in a repeat is as many times as both)
        let squares = "global n: u32 = 0\ninline func g() -> u32 {\n  n += 1\n  return 1\n}\nexport func f() -> u32 {\n  let p = [[g(); 100]; 100]\n  return p[99][99]\n}\n";
        assert_eq!(bodies_written(squares), 10000);
        let over = squares.replace("[[g(); 100]; 100]", "[[g(); 100]; 101]");
        assert_eq!(refused(&over), Some((takes_in_too_many("function 'f'", "g", 1, NO_INLINE), last(&over, "g("))));
        // The parts of a literal nest as operators do, also where a type
        // gives it its layout: in a literal 50 deep a body 1900 deep is put
        // in, and one 1960 deep is not
        let nested = |terms: usize, typed: bool| {
            let body = format!("x{}", " + x".repeat(terms - 1));
            let ty = format!("{}u32{}", "(".repeat(50), ", u32)".repeat(50));
            let literal = format!("{}g(x){}", "(".repeat(50), ", 1)".repeat(50));
            let written = if typed { format!("let v: T = {literal}") } else { format!("let v = {literal}") };
            format!(
                "inline func g(x: u32) -> u32 => {body}\ntype T = {ty}\nexport func f(x: u32) -> u32 {{\n  {written}\n  return x\n}}\ntest \"it runs\" {{ assert f(1) == 1 }}\n"
            )
        };
        for typed in [false, true] {
            assert_eq!(refused(&nested(1900, typed)), None);
            let over = nested(1960, typed);
            let (message, at) = refused(&over).expect("it nests too deep");
            assert!(message.starts_with("inline 'g' put in here nests "), "{message}");
            assert_eq!(at, last(&over, "g(x)"));
        }
    });
}

/// A call in a constant is refused as no constant, and puts nothing in: it
/// is no call of the function by itself. And what names a def that is
/// refused is told what it was told before there were limits.
#[test]
fn a_constant_that_is_refused_says_what_it_did() {
    let source = "inline func f() -> u32 => 1\ndef g = f()\nexport func h() -> u32 => g\n";
    assert_eq!(refused(source), Some(("def value must be a compile-time constant".to_string(), last(source, "def g"))));
    let source = "def k2 = k1\ndef k1 = 63\nglobal g: u32 = k2 as u32 << 1\n";
    let said: Vec<String> = compile(source, Options::default()).diagnostics.into_iter().map(|d| d.message).collect();
    assert_eq!(said, ["unknown identifier 'k1'", "global initializer must be a compile-time constant"]);
}

const FOUND: &str = "enum Found { Missing, At(i: u32) }\n";

/// The limits on what is put in hold through an enum: a call in a value of
/// a variant, in the value an `if let` takes apart and in the body of an
/// inline function that takes an enum counts as it does anywhere.
#[test]
fn what_is_put_in_counts_through_variants_and_patterns() {
    // One inside another, in a variant's value that a pattern takes apart
    let deep = |count: u32| {
        let user = format!(
            "{FOUND}export func f(x: u32) -> u32 => if let At(i) = At(a{}(x)) {{ i }} else {{ 0 }}\ntest \"it runs\" {{ assert f(1) == 2 }}\n",
            count - 1
        );
        inline_functions(count, 1, &user)
    };
    assert_eq!(refused(&deep(MAX_PUT_IN)), None);
    let over = deep(MAX_PUT_IN + 1);
    let message = format!("inline 'a100' is put in 101 deep here: {ONE_INSIDE_ANOTHER}; {NO_INLINE}");
    assert_eq!(refused(&over), Some((message, last(&over, "a100(x)) {"))));

    // (and through an inline function that takes the enum apart)
    let through = |count: u32| {
        let user = format!(
            "{FOUND}inline func at(f: Found) -> u32 => if let At(i) = f {{ i }} elif let Missing = f {{ 0 }}\nexport func f(x: u32) -> u32 => at(At(a{}(x)))\ntest \"it runs\" {{ assert f(1) == 2 }}\n",
            count - 1
        );
        inline_functions(count, 1, &user)
    };
    assert_eq!(refused(&through(MAX_PUT_IN)), None);
    let over = through(MAX_PUT_IN + 1);
    let message = format!("inline 'a100' is put in 101 deep here: {ONE_INSIDE_ANOTHER}; {NO_INLINE}");
    assert_eq!(refused(&over), Some((message, last(&over, "a100(x)))"))));

    // As many as the limit in one function: a12 takes in 8190, so a call of
    // it is 8191, and each `if let` after it takes one in
    let many = |more: u32| {
        let lines = "  if let At(i) = At(a0(y)) { y = i }\n".repeat(more as usize);
        let user = format!(
            "{FOUND}export func f(x: u32) -> u32 {{\n  let y = x\n  if let At(i) = At(a12(y)) {{ y = i }}\n{lines}  return y\n}}\ntest \"it runs\" {{ assert f(0) == {} }}\n",
            4096 + more
        );
        inline_functions(13, 2, &user)
    };
    assert_eq!(refused(&many(MAX_TAKEN_IN - 8191)), None);
    let over = many(MAX_TAKEN_IN - 8190);
    assert_eq!(refused(&over), Some((takes_in_too_many("function 'f'", "a0", 1, NO_INLINE), last(&over, "a0(y)"))));

    // An inline function that gives an enum counts where it is called
    let gives = |more: u32| {
        let lines = "  if let At(i) = next(y) { y = i }\n".repeat(more as usize);
        let user = format!(
            "{FOUND}inline func next(x: u32) -> Found => At(x + 1)\nexport func f(x: u32) -> u32 {{\n  let y = a12(x)\n{lines}  return y\n}}\ntest \"it runs\" {{ assert f(0) == {} }}\n",
            4096 + more
        );
        inline_functions(13, 2, &user)
    };
    assert_eq!(refused(&gives(MAX_TAKEN_IN - 8191)), None);
    let over = gives(MAX_TAKEN_IN - 8190);
    assert_eq!(refused(&over), Some((takes_in_too_many("function 'f'", "next", 1, NO_INLINE), last(&over, "next(y)"))));

    // A def in a variant's value counts in a function and in a global's value
    let global = |uses: &str| {
        defs(13, 2, &format!("{FOUND}global g: Found = At({uses})\nexport func f() -> u32 => if let At(i) = g {{ i }} else {{ 0 }}\n"))
    };
    assert_eq!(refused(&(global("a11 + a10 + a9 + a9 + a0") + "test \"it runs\" { assert f() == 4097 }\n")), None);
    let over = global("a12 + a12");
    assert_eq!(refused(&over), Some((takes_in_too_many("global 'g'", "a12", 8191, ITS_NUMBER), last(&over, "a12)\nexport"))));
    let over = defs(13, 2, &format!("{FOUND}export func f() -> u32 => if let At(i) = At(a12 + a12) {{ i }} else {{ 0 }}\n"));
    assert_eq!(refused(&over), Some((takes_in_too_many("function 'f'", "a12", 8191, ITS_NUMBER), last(&over, "a12) {"))));
}

/// An enum costs time that grows with what is written: its variants, the
/// enums of a module and the branches of a chain each take about four
/// times as long where there are four times as many. So do the functions
/// of a module that each give an `if`, and the brands of a module.
#[test]
fn enums_take_time_that_grows_with_them() {
    let time = |source: String| {
        let start = std::time::Instant::now();
        let compiled = compile(&source, Options::default());
        assert!(compiled.module.is_some(), "{:?}", compiled.diagnostics.first());
        start.elapsed().as_secs_f64()
    };
    let variants = |n: usize| {
        let list: Vec<String> = (0..n).map(|i| format!("V{i}(n: u32)")).collect();
        format!(
            "enum E {{ {} }}\nfunc f(e: E) -> u32 => if let V{}(n) = e {{ n }} else {{ 0 }}\nfunc g() -> E => V{}(1)\n",
            list.join(", "),
            n - 1,
            n / 2
        )
    };
    let enums = |n: usize| {
        (0..n)
            .map(|i| format!("enum E{i} {{ A{i}, B{i}(n: u32) }}\nfunc get{i}(e: E{i}) -> u32 => if let B{i}(n) = e {{ n }} elif let A{i} = e {{ 0 }}\n"))
            .collect::<String>()
    };
    let chain = |n: usize| {
        let list: Vec<String> = (0..n).map(|i| format!("V{i}(n: u32)")).collect();
        let branches: Vec<String> = (0..n).map(|i| format!("let V{i}(n) = e {{ n + {i} }}\n")).collect();
        format!("enum E {{ {} }}\nfunc f(e: E) -> u32 =>\n  if {}", list.join(", "), branches.join("  elif "))
    };
    // (what an agreement of branches says is looked for only where it is said)
    let ifs =
        |n: usize| (0..n).map(|i| format!("func g{i}(a: u32, b: u32) -> u32 => if a == 0 {{ b }} else {{ 7 }}\n")).collect::<String>();
    // (a brand is found by its own facts, whatever it is a brand of)
    let brands = |n: usize| {
        (0..n)
            .map(|i| {
                format!(
                    "type B{i} = brand u32
type P{i} = brand (a: B{i}, b: u32)
                     func get{i}(b: B{i}, p: P{i}) -> bool => b == p.a && b == {i} && p.b == (b as u32) && max(b, 3) == b
                     func make{i}(n: u32) -> P{i} => (n as B{i}, n) as P{i}
"
                )
            })
            .collect::<String>()
    };
    let brand_of_brand = |n: usize| {
        let chain: String = (1..n)
            .map(|i| {
                format!(
                    "type B{i} = brand B{}
",
                    i - 1
                )
            })
            .collect();
        format!(
            "type B0 = brand u32
{chain}func f(b: B{}) -> bool => b == 3 && (b as u32) == 3 && b == (3 as B0) as B{}
",
            n - 1,
            n - 1
        )
    };
    // (each names the one that is declared below it, and the last the
    // first. One link each: what lies behind an address counts too, so
    // with two of them the types are too large)
    let trees = |n: usize| {
        let list = (0..n).map(|i| format!("enum T{i} {{ A{i}, B{i}(a: *T{}, b: [I]u8) }}\n", (i + 1) % n));
        format!("type I = brand u32\n{}func f(p: *mut T0, q: *T0) {{ let a = q.*  p.* = a }}\n", list.collect::<String>())
    };
    let in_memory = |n: usize| {
        let list: Vec<String> = (0..n).map(|i| format!("V{i}(n: u32)")).collect();
        format!("enum E {{ {} }}\nfunc f(p: *mut [2]E, q: *[2]E) {{ let a = q.*  p.* = a  p[1] = V3(1) }}\n", list.join(", "))
    };
    for (what, few, many) in [
        ("types that name each other", trees(1000), trees(4000)),
        ("variants in memory", in_memory(1250), in_memory(5000)),
        ("brands", brands(2500), brands(10000)),
        ("brands of brands", brand_of_brand(250), brand_of_brand(1000)),
        ("variants", variants(1250), variants(5000)),
        ("enums", enums(1250), enums(5000)),
        ("branches", chain(500), chain(2000)),
        ("functions that give an if", ifs(10000), ifs(40000)),
    ] {
        let (few, many) = (time(few), time(many));
        assert!(many < 8.0 * few + 0.5, "{what}: a quarter took {few} s and the whole {many} s");
    }
}

/// An enum in memory is read by an `if` for each variant that has fields,
/// whose value is the payload: a wasm block gives back 1000 registers. A
/// store of one, and a copy from place to place, has no such value.
#[test]
fn an_enum_that_is_read_from_memory_is_what_a_wasm_block_gives_back() {
    let source = |n: u32| {
        format!(
            "enum E {{ Gone, Has(xs: [{n}]u8) }}
data es = mut [Gone, Has([7; {n}])]
func copy() {{ es[0] = es[1]  es[1] = Gone }}
func last(p: *E) -> u32 => if let Has(xs) = p.* {{ xs[{n} - 1] as u32 }} else {{ 0 }}
test \"read\" {{ copy()  assert last(&es[0]) == 7 && last(&es[1]) == 0 }}
"
        )
    };
    let stored =
        source(1001).replace("last(p: *E) -> u32 => if let Has(xs) = p.* { xs[1001 - 1] as u32 } else { 0 }", "last(p: *E) -> u32 => 0");
    assert_eq!(refused(&source(1000)), None);
    assert_eq!(refused(&stored.replace("last(&es[0]) == 7 && ", "")), None);
    let (message, at) = refused(&source(1001)).expect("it is refused");
    assert_eq!(at, source(1001).find("func last").unwrap());
    assert_eq!(
        message,
        "function 'last' reads E from memory, whose payload is 1001 registers, more than the 1000 a wasm block gives back — keep the payload behind a pointer"
    );
}

/// What lies in memory takes in what it names as what is held in
/// registers does (reference 2.12): a literal that is laid out, a store,
/// an index, and the value of a `data`.
#[test]
fn memory_takes_in_as_many_as_the_limit_and_no_more() {
    let list = |what: &str, count: u32| vec![what; count as usize].join(", ");
    // A def named in a literal after `&`, and a call of an inline function
    let named = |count: u32| {
        format!(
            "def k = 2\nfunc f() -> u32 {{\n  let p: *[{count}]u32 = &[{}]\n  return p[{}]\n}}\ntest \"it runs\" {{ assert f() == 2 }}\n",
            list("k", count),
            count - 1
        )
    };
    assert_eq!(refused(&named(MAX_TAKEN_IN)), None);
    let over = named(MAX_TAKEN_IN + 1);
    assert_eq!(refused(&over), Some((takes_in_too_many("function 'f'", "k", 1, ITS_NUMBER), last(&over, "k]"))));
    let called = |count: u32| {
        format!(
            "inline func g(x: u32) -> u32 => x + 1\nfunc f(x: u32) -> u32 {{\n  let p: *[{count}]u32 = &[{}]\n  return p[{}]\n}}\ntest \"it runs\" {{ assert f(1) == 2 }}\n",
            list("g(x)", count),
            count - 1
        )
    };
    assert_eq!(refused(&called(MAX_TAKEN_IN)), None);
    let over = called(MAX_TAKEN_IN + 1);
    assert_eq!(refused(&over), Some((takes_in_too_many("function 'f'", "g", 1, NO_INLINE), last(&over, "g(x)]"))));

    // The element of a fill that is laid out is stored for each element
    let filled = |each: u32, count: u32| {
        format!(
            "inline func g(x: u32) -> u32 => x + 1\nfunc f(x: u32) -> u32 {{\n  let p: *[{count}]u32 = &[{}; {count}]\n  return p[{}]\n}}\ntest \"it runs\" {{ assert f(1) == {} }}\n",
            vec!["g(x)"; each as usize].join(" + "),
            count - 1,
            2 * each
        )
    };
    assert_eq!(refused(&filled(100, MAX_TAKEN_IN / 100)), None);
    let over = filled(100, MAX_TAKEN_IN / 100 + 1);
    assert_eq!(refused(&over), Some((takes_in_too_many("function 'f'", "g", 1, NO_INLINE), last(&over, "g(x);"))));

    // A store's value and an index
    let stored = |count: u32| {
        format!(
            "inline func g(x: u32) -> u32 => x + 1\ndata cells = mut [0:u32; 4]\nfunc f(p: *mut [4]u32, x: u32) {{\n{}}}\ntest \"it runs\" {{\n  f(cells, 1)\n  assert cells[0] == 2\n}}\n",
            "  p[0] = g(x)\n".repeat(count as usize)
        )
    };
    assert_eq!(refused(&stored(MAX_TAKEN_IN)), None);
    let over = stored(MAX_TAKEN_IN + 1);
    assert_eq!(refused(&over), Some((takes_in_too_many("function 'f'", "g", 1, NO_INLINE), last(&over, "g(x)\n}"))));
    let indexed = |count: u32| {
        format!(
            "def k = 2\ndata cells = mut [0:u32; 4]\nfunc f(p: *mut [4]u32) {{\n{}}}\ntest \"it runs\" {{\n  f(cells)\n  assert cells[2] == 1\n}}\n",
            "  p[k] = 1\n".repeat(count as usize)
        )
    };
    assert_eq!(refused(&indexed(MAX_TAKEN_IN)), None);
    let over = indexed(MAX_TAKEN_IN + 1);
    assert_eq!(refused(&over), Some((takes_in_too_many("function 'f'", "k", 1, ITS_NUMBER), last(&over, "k] = 1\n}"))));

    // The value of a data, by itself and through what a def takes in
    let table = |count: u32| {
        format!("def k = 2\ndata d = [{}]\nfunc f() -> i32 => d[{}]\ntest \"it runs\" {{ assert f() == 2 }}\n", list("k", count), count - 1)
    };
    assert_eq!(refused(&table(MAX_TAKEN_IN)), None);
    let over = table(MAX_TAKEN_IN + 1);
    assert_eq!(refused(&over), Some((takes_in_too_many("data 'd'", "k", 1, ITS_NUMBER), last(&over, "k]"))));
    // (a12 takes in 8190: a name of it is 8191)
    let through = |uses: &str| defs(13, 2, &format!("data d = [{uses}]\nfunc f() -> i32 => d[0]\n"));
    assert_eq!(refused(&(through("a12, a9, a8, a0") + "test \"it runs\" { assert f() == 4096 }\n")), None);
    let over = through("a12, a12");
    assert_eq!(refused(&over), Some((takes_in_too_many("data 'd'", "a12", 8191, ITS_NUMBER), last(&over, "a12]"))));
    // (a def in the element of a fill counts once, as in registers)
    let fill = "def k = 2\ndata d = [k; 20000]\nfunc f() -> i32 => d[19999]\ntest \"it runs\" { assert f() == 2 }\n";
    assert_eq!(refused(fill), None);
}

// ------------------------------------------- the stack the proofs walk on

/// Programs that the compiler walks as deep as they are written, through
/// the proofs of memory too. `deep` is how much of a shape there is: the
/// links of a chain, or the terms of the chain at each of the 50 levels
/// of a shape with brackets (brackets nest 128 deep at most, and a chain
/// makes the rest of the depth).
fn deep_shape(shape: &str, deep: u32) -> String {
    let n = deep as usize;
    let terms = " + 0".repeat(n);
    let nested =
        |innermost: &str, around: &dyn Fn(usize, &str) -> String| (0..50).fold(innermost.to_string(), |inner, level| around(level, &inner));
    match shape {
        // Each `if` says a fact of `a` and holds the next in a chain, and
        // the innermost index is proven by the last
        "ifs that teach" => {
            let inner = nested("p[a]", &|level, inner| format!("(if a < {} {{ {inner}{terms} }} else {{ 0 }})", 256 + level));
            format!("func f(p: *[256]u8, a: u32) -> u8 => {inner}\n")
        }
        // One condition: `&&` says every comparison on its true side
        "a condition of comparisons" => {
            let all: String = (0..n).map(|i| format!(" && a < {}", 256 + n - i)).collect();
            format!("func f(p: *[256]u8, a: u32) -> u8 {{\n  if a < 256{all} {{ return p[a] }}\n  return 0\n}}\n")
        }
        // An index in an index: each is below 256 by the width of a u8
        "an index in an index" => format!("func f(p: *[256]u8) -> u8 => {}\n", nested("p[0]", &|_, inner| format!("p[{inner}{terms}]"))),
        // The end of each range is the length of the range inside it, in a sum
        "a range in a bound" => {
            format!("func f(p: *[256]u8) -> u32 => {}\n", nested("p[..4].len", &|_, inner| format!("p[..{inner}{terms}].len")))
        }
        // A range of a range: each starts at 0, which is at most any length
        "a range of a range" => format!("func f(p: *[256]u8) -> u32 => p{}.len\n", "[0..]".repeat(n)),
        "a range of a slice" => format!("func f(s: []u8) -> u32 => s{}.len\n", "[0..]".repeat(n)),
        "a store through ranges" => format!("func f(p: *mut [256]u8) {{\n  p{}[0] = 1\n}}\n", "[0..]".repeat(n)),
        "a loop over ranges" => {
            format!(
                "func f(p: *[256]u8) -> u8 {{\n  let t: u8 = 0\n  for x in p{} {{\n    t += x\n  }}\n  return t\n}}\n",
                "[0..]".repeat(n)
            )
        }
        // A sum of a ranged value and constants, which a range keeps below
        // the length at every step
        "a sum that keeps its range" => format!("func f(p: *[4096]u8, a: u32#8) -> u8 => p[a{}]\n", " + 1".repeat(n)),
        // A difference whose order a comparison said, asked at each term
        "a difference in order" => format!(
            "func f(p: *[4096]u8, a: u32#4096, b: u32) -> u8 {{\n  if b <= a {{ return p[a{}] }}\n  return 0\n}}\n",
            " - b + b".repeat(n / 2 + 1)
        ),
        // Reads of memory, each proven, in one sum and in one condition
        "reads in a sum" => {
            let reads: String = (0..n).map(|i| format!(" + p[{}]", i % 256)).collect();
            format!("func f(p: *[256]u8) -> u32 => p[0]{reads}\n")
        }
        "reads in a condition" => {
            let reads: String = (0..n).map(|i| format!(" && p[{}] < 5", i % 256)).collect();
            format!("func f(p: *[256]u8) -> bool => p[0] < 5{reads}\n")
        }
        // Each call is the receiver of the next
        "a chain of method calls" => {
            format!("func g(p: *[256]u8) -> *[256]u8 => p\nfunc f(p: *[256]u8) -> u8 => p{}[0]\n", ".g()".repeat(n))
        }
        // What is refused at its innermost link is walked as deep before
        // it is: nothing of the first link has what the second asks for
        "a chain of .*, refused" => format!("func f(p: *u8) -> u8 => p{}\n", ".*".repeat(n)),
        "a chain of [0], refused" => format!("func f(p: *[4]u8) -> u8 => p{}\n", "[0]".repeat(n)),
        "a chain of .x, refused" => format!("func f(p: *(x: u8)) -> u8 => p{}\n", ".x".repeat(n)),
        "a chain of .0, refused" => format!("func f(p: (u8, u8)) -> u8 => p{}\n", ".0".repeat(n)),
        _ => unreachable!(),
    }
}

/// The compiler walks a program as deep as it nests on the stack it is
/// said to need (`encantis_core::STACK`): a tenth of it built optimized,
/// half of it built without. That is so of the checker, with the proofs
/// of memory, and of every pass after it, and of a program that is
/// refused as of one that is accepted. Each shape is taken at the deepest
/// the parser accepts, which is found here, so that a change of how the
/// depth is counted moves the test with it.
#[test]
fn the_deepest_programs_of_memory_are_walked_on_the_stack_the_compiler_has() {
    let part = if cfg!(debug_assertions) { 2 } else { 10 };
    let shapes = [
        ("ifs that teach", true),
        ("a condition of comparisons", true),
        ("an index in an index", true),
        ("a range in a bound", true),
        ("a range of a range", true),
        ("a range of a slice", true),
        ("a store through ranges", true),
        ("a loop over ranges", true),
        ("a sum that keeps its range", true),
        ("a difference in order", true),
        ("reads in a sum", true),
        ("reads in a condition", true),
        ("a chain of method calls", true),
        ("a chain of .*, refused", false),
        ("a chain of [0], refused", false),
        ("a chain of .x, refused", false),
        ("a chain of .0, refused", false),
    ];
    for (shape, accepted) in shapes {
        let deepest = with_stack(|| {
            let too_deep =
                |deep: u32| compile(&deep_shape(shape, deep), Options::default()).diagnostics.iter().any(|d| d.message == TOO_DEEP);
            // (the last that is not too deep, by halving: more of a shape
            // is deeper)
            let (mut low, mut high) = (1, MAX_DEPTH + 1);
            assert!(!too_deep(low) && too_deep(high), "{shape}");
            while high - low > 1 {
                let middle = (low + high) / 2;
                if too_deep(middle) {
                    high = middle;
                } else {
                    low = middle;
                }
            }
            low
        });
        let source = deep_shape(shape, deepest);
        // (what is accepted is a valid module, with the stack the command
        // line gives)
        let whole = source.clone();
        assert_eq!(with_stack(move || said(&whole).is_none()), accepted, "{shape} at {deepest}");
        // The stack that is left when a pass overflows it is no test's to
        // catch: the test ends there, with the name of this thread
        let small = std::thread::Builder::new().name(format!("deepest: {shape}")).stack_size(encantis_core::STACK / part);
        let walked = small.spawn(move || {
            let compiled = compile(&source, Options::default());
            // (and the passes after the checker: the bytes, and the text)
            if let Some(module) = &compiled.module {
                encantis_core::wasm::emit::emit(module);
                encantis_core::wasm::wat::print(module);
            }
            compiled.module.is_some()
        });
        assert_eq!(walked.expect("a thread").join().ok(), Some(accepted), "{shape} at {deepest}");
    }
}

/// Generic types are made one inside another 1000 deep, and one type is of
/// at most 65536 parts written out in full (reference 8.5). The deepest are
/// made on a tenth of the stack: none is made inside another.
#[test]
fn generic_types_nest_as_deep_as_the_limit_and_no_deeper() {
    // Each names the next in its body, and the last names none
    let chain = |count: u32| {
        let link = |i: u32| format!("func C{i}(comptime T: type) -> type => (a: T, next: *C{}(T))\n", i + 1);
        let links: String = (0..count - 1).map(link).collect();
        format!("{links}func C{}(comptime T: type) -> type => (a: T)\nfunc f(p: *C0(u32)) -> u32 => p.next.next.a\n", count - 1)
    };
    let doubled = |times: u32| {
        let twice = "func Two(comptime T: type) -> type => (a: T, b: T)\ntype D0 = Two(u8)\n";
        let types: String = (1..times).map(|i| format!("type D{i} = Two(D{})\n", i - 1)).collect();
        format!("{twice}{types}func f(p: *D{}) -> u32 => 1\n", times - 1)
    };
    // As deep as brackets nest, of a type that is its argument
    let written = format!("func Id(comptime T: type) -> type => T\nfunc f(x: {}u32{}) -> u32 => x\n", "Id(".repeat(120), ")".repeat(120));
    let programs = [
        (chain(1000), None),
        (chain(1001), Some("generic types are nested more than 1000 deep in 'C0(u32)'")),
        (doubled(15), None),
        (doubled(16), Some("type 'Two(D14)' is too large: written out in full it has more than 65536 parts")),
        (written, None),
    ];
    let part = if cfg!(debug_assertions) { 2 } else { 10 };
    for (source, message) in programs {
        let small = std::thread::Builder::new().stack_size(encantis_core::STACK / part);
        let walked = small.spawn(move || compile(&source, Options::default()));
        let compiled = walked.expect("a thread").join().expect("it is walked on that stack");
        assert_eq!(compiled.diagnostics.first().map(|d| d.message.as_str()), message);
    }
}

/// No data holds its own address: a cell given the address of what is laid
/// out where the cell itself is written is another cell, so a walk of the
/// data ends. (`mut [5]` for a `*mut *mut [1]u8` once named itself, and
/// the count of what it lays out did not end.)
#[test]
fn no_data_holds_its_own_address() {
    for source in [
        "data d: *(e: *mut *mut [1]u8) = (e: mut [5])\n",
        "data d: *(e: *mut *[1]u8) = (e: mut [5])\n",
        "data d: *[1]*mut *mut [1]u8 = [mut [5]]\n",
        "data d: *(e: **mut [1]u8) = (e: mut [5])\n",
        "data d: *(e: *mut []u8) = (e: mut [5])\n",
        "data d: *(e: *mut *(u8, u8)) = (e: mut (1, 2))\n",
        "data d: *mut *mut [1]u8 = mut [5]\n",
        "data d: *(e: **[1]u8) = (e: &[5])\n",
        "data d: *[2]*mut *mut [1]u8 = [mut [5]; 2]\n",
    ] {
        for tests in [false, true] {
            let sources = encantis_core::load::Sources::of("main.ents", source).expect("it parses");
            let checked = encantis_core::sema::check(&sources, &encantis_core::sema::Options { tests, tested: &[] });
            for (id, datum) in checked.program.data.iter().enumerate() {
                assert!(!datum.bytes.names(encantis_core::sema::hir::DataId(id as u32)), "{source}");
            }
            // (and what counts and lays the data out ends, on the stack a
            // test has)
            compile(source, Options { tests, ..Options::default() });
        }
    }
}

/// A value of more registers than a function has is refused where they
/// are counted, and nothing writes it out to say what each holds. (A `let`
/// of a fill of a billion numbers once asked for 16 GB to name them.)
#[test]
fn a_value_of_too_many_registers_is_not_written_out() {
    for value in ["[1:u8 + 1; 1000025000]", "[[0:u8; 60000]; 60000]", "[(1:u8, 2:u32); 4000000000]"] {
        let source = format!("func f() -> u8 {{\n  let b = {value}\n  b = {value}\n  return 0\n}}\n");
        assert!(said(&source).is_some(), "{value}");
    }
}

/// The elements of a table have one literal type, of all their values. It
/// is read once, and not once for each element: four times the numbers take
/// about four times as long. (20000 of them given to a generic function once
/// took 20 s.) A message gives the first few of them.
#[test]
fn a_large_table_takes_time_that_grows_with_it() {
    type Each = fn(u32) -> String;
    let list = |n: u32, each: Each| (0..n).map(each).collect::<Vec<_>>().join(", ");
    let table = |n: u32, each: Each, call: &str| {
        let generic = "func count(comptime T: type, s: []T) -> u32 => s.len\n\
             func pairs(comptime T: type, s: [](a: T, b: T)) -> u32 => s.len\n\
             func beside(comptime T: type, s: []T, x: T) -> u32 => s.len\n";
        format!("{generic}func f(x: u32) -> u32 => {}\n", call.replace("TABLE", &format!("&[{}]", list(n, each))))
    };
    let number = |i: u32| i.to_string();
    let cases: [(Each, &str); 7] = [
        (number, "count(TABLE)"),
        (number, "(TABLE).count()"),
        (number, "beside(TABLE, x)"),
        (number, "count(if x == 0 { TABLE } else { TABLE })"),
        (|i| format!("({i}, {})", i + 1), "pairs(TABLE)"),
        (|i| format!("(a: {i}, b: {})", i % 7), "count(TABLE)"),
        (|i| format!("&[{i}, 1]"), "count(TABLE)"),
    ];
    for (each, call) in cases {
        let time = |n: u32| {
            let source = table(n, each, call);
            let start = std::time::Instant::now();
            let compiled = compile(&source, Options::default());
            assert!(compiled.module.is_some(), "{call}: {:?}", compiled.diagnostics.first());
            start.elapsed().as_secs_f64()
        };
        let (few, many) = (time(4000), time(16000));
        assert!(many < 10.0 * few + 1.0, "{call}: 4000 took {few} s and 16000 took {many} s");
    }
    let shown = said(&format!("func f() -> u32 {{\n  let t: u32 = [{}]\n  return t\n}}\n", list(300, number)));
    assert_eq!(shown.as_deref(), Some("cannot assign [300]int(0|1|2|3|4|5|6|7|... 300 values) to u32"));
}
