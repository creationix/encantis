//! What a test build checks that no other build does (reference 12.5), and
//! what the runner says of a test that fails: the reference's own lines.

use encantis_core::wasm::emit::emit;
use encantis_core::{compile, Options};

/// The lines `ents test` prints for a file.
fn run(source: &str) -> Vec<String> {
    let compiled = compile(source, Options { tests: true, check_host: false });
    let said: Vec<&str> = compiled.diagnostics.iter().map(|d| d.message.as_str()).collect();
    let module = compiled.module.as_ref().unwrap_or_else(|| panic!("no module: {said:?}"));
    let bytes = emit(module);
    encantis_cli::validate(&bytes).expect("a valid module");
    let (ran, failed) = encantis_cli::run_tests(&bytes).expect("the tests run");
    encantis_cli::report("t.ents", source, &module.report, &ran, &failed)
}

/// The text of a plain build.
fn plain(source: &str) -> String {
    let compiled = compile(source, Options::default());
    encantis_core::wasm::wat::print(compiled.module.as_ref().expect("a module"))
}

#[test]
fn a_false_assert_of_a_test_says_its_line() {
    let lines = run(concat!(
        "func strip(n: u32) -> u32 => n * 2\n",
        "test \"a square\" { assert strip(2) == 4 }\n",
        "test \"rectangles\" {\n",
        "  test \"no rows\" {\n",
        "    assert strip(0) == 1\n",
        "  }\n",
        "}\n",
    ));
    assert_eq!(
        lines,
        ["  pass: a square", "  FAIL: rectangles > no rows", "         t.ents:5: assert strip(0) == 1", "", "1 passed, 1 failed"]
    );
}

#[test]
fn an_assert_of_a_function_is_a_trap() {
    let lines = run(concat!(
        "func must(x: u32) -> u32 {\n",
        "  assert x > 1\n",
        "  return x\n",
        "}\n",
        "inline func first(x: u32) -> u32 {\n",
        "  assert x > 1\n",
        "  return x\n",
        "}\n",
        "test \"in a function\" { assert must(0) == 0 }\n",
        "test \"in a body put in\" { assert first(0) == 0 }\n",
    ));
    assert_eq!(lines[0], "  FAIL: in a function");
    assert!(lines[1].contains("unreachable"), "{}", lines[1]);
    assert_eq!(lines[2..], ["  FAIL: in a body put in", "         t.ents:6: assert x > 1", "", "0 passed, 2 failed"]);
}

#[test]
fn a_number_0_cast_to_a_plain_pointer_fails_at_the_cast() {
    let source = concat!(
        "func mk(x: u32) -> *u8 => x as *u8\n",
        "func wide(x: u64) -> [*]u32 => x to [*]u32\n",
        "test \"a cast of 0\" { let p = mk(0)  assert (p as u32) == 0 }\n",
        "test \"a cast of 8\" { let p = mk(8)  assert (p as u32) == 8 }\n",
        "test \"the low bits are 0\" { assert (wide(0x100000000) as u32) == 0 }\n",
        "test \"a constant\" { assert ((16 as *u8) as u32) == 16 }\n",
    );
    assert_eq!(
        run(source),
        [
            "  FAIL: a cast of 0",
            "         t.ents:1: the cast to *u8 is not true: the value is 0: func mk(x: u32) -> *u8 => x as *u8",
            "  pass: a cast of 8",
            "  FAIL: the low bits are 0",
            "         t.ents:2: the cast to [*]u32 is not true: the value is 0: func wide(x: u64) -> [*]u32 => x to [*]u32",
            "  pass: a constant",
            "",
            "2 passed, 2 failed",
        ]
    );
    // (a build that is no test build takes the program at its word)
    let text = plain(source);
    assert!(!text.contains("__cast_not_0") && !text.contains("__assert_fail"), "{text}");
}

#[test]
fn a_read_of_a_global_that_is_not_set_fails_at_the_read() {
    let source = concat!(
        "type Rng = (state: u32)\n",
        "global gen: *mut Rng\n",
        "global heap: (len: u32, items: [*]mut u32)\n",
        "global ends: [2]*Rng\n",
        "data own: *mut Rng = mut (state: 1)\n",
        "data cells: *mut [2]u32 = mut [5, 6]\n",
        "func draw() -> u32 {\n",
        "  gen.state = gen.state * 1103515245 + 12345\n",
        "  return gen.state >> 16\n",
        "}\n",
        "func whole() -> u32 {\n",
        "  let h = heap\n",
        "  return h.len\n",
        "}\n",
        "test \"a draw before any generator\" { assert draw() == 0 }\n",
        "test \"a part that is no pointer\" { assert heap.len == 0 }\n",
        "test \"a part that is one\" { assert heap.items[0] == 5 }\n",
        "test \"the whole\" { assert whole() == 0 }\n",
        "test \"an element\" { assert ends[1].state == 1 }\n",
        "test \"an assignment reads nothing\" {\n",
        "  gen = own\n",
        "  heap.items = cells as [*]mut u32\n",
        "  ends = [own, own]\n",
        "  assert draw() == 16838\n",
        "  assert heap.items[1] == 6 && whole() == 0 && ends[1].state == gen.state\n",
        "}\n",
        "test \"what a test sets stays set\" { assert draw() > 0 }\n",
    );
    assert_eq!(
        run(source),
        [
            "  FAIL: a draw before any generator",
            "         t.ents:8: 'gen' is read before it is set: gen.state = gen.state * 1103515245 + 12345",
            "  pass: a part that is no pointer",
            "  FAIL: a part that is one",
            "         t.ents:17: 'heap.items' is read before it is set: test \"a part that is one\" { assert heap.items[0] == 5 }",
            "  FAIL: the whole",
            "         t.ents:12: 'heap.items' is read before it is set: let h = heap",
            "  FAIL: an element",
            "         t.ents:19: 'ends[1]' is read before it is set: test \"an element\" { assert ends[1].state == 1 }",
            "  pass: an assignment reads nothing",
            "  pass: what a test sets stays set",
            "",
            "3 passed, 4 failed",
        ]
    );
    let text = plain(source);
    assert!(!text.contains("__assert_fail"), "{text}");
}
