//! What a test build checks that no other build does (reference 12.5), and
//! what the runner says of a test that fails: the reference's own lines.

use encantis_core::load::Sources;
use encantis_core::wasm::emit::emit;
use encantis_core::{compile, compile_sources, Options};

/// The lines `ents test` prints for the tests of a file.
fn run(source: &str) -> Vec<String> {
    run_with(source, Options { tests: true, ..Options::default() })
}

fn run_with(source: &str, options: Options) -> Vec<String> {
    let sources = Sources::of("t.ents", source).expect("it parses");
    let compiled = compile_sources(&sources, options);
    let said: Vec<&str> = compiled.diagnostics.iter().map(|d| d.message.as_str()).collect();
    let module = compiled.module.as_ref().unwrap_or_else(|| panic!("no module: {said:?}"));
    let bytes = emit(module);
    encantis_cli::validate(&bytes).expect("a valid module");
    let (ran, failed) = encantis_cli::run_tests(&bytes).expect("the tests run");
    let named = |_: usize| "t.ents".to_string();
    let failure = |name: &String| failed.iter().find(|failure| &failure.test == name);
    let printed = ran.iter().map(|name| encantis_cli::report(name, failure(name), &sources, &named, &module.report));
    printed.collect::<Vec<_>>().join("\n").lines().map(String::from).collect()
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
    assert_eq!(lines, ["  pass: a square", "  FAIL: rectangles > no rows", "         t.ents:5: assert strip(0) == 1"]);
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
    assert_eq!(lines[1], "         RuntimeError: Unreachable code should not be executed");
    assert_eq!(lines[2..], ["  FAIL: in a body put in", "         t.ents:6: assert x > 1"]);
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
        ]
    );
    let text = plain(source);
    assert!(!text.contains("__assert_fail"), "{text}");
}

/// A cast that is not true is told where its word is, whichever that is.
#[test]
fn a_cast_that_is_not_true_is_told_at_its_word() {
    for (ty, value, word) in [("u32", "9", "as"), ("f32", "9.0", "to"), ("f32", "9.0", "asbits")] {
        let test = format!("test \"it is more\" {{ assert f({value}) == 9 }}");
        let source = format!("func f(x: {ty}) -> u32#4 => (x // as )\n  ) {word} u32#4\n{test}\n");
        let said = format!("t.ents:2: the cast to u32#4 is not true: the value is 4 or more: ) {word} u32#4");
        assert_eq!(run(&source), ["  FAIL: it is more".to_string(), format!("         {said}")]);
    }
}

/// A cast to a range inside a literal that is laid out is checked as any
/// cast is (issue 829 of the TypeScript compiler, which lays such a literal
/// out unchecked): a constant is refused when the program is compiled, also
/// one that is known only once the data is placed, and a value that is known
/// where the program runs fails at the cast in a test build. The report names
/// the type the cast is written to, whatever type the literal's element is
/// given to.
#[test]
fn a_cast_to_a_range_inside_a_literal_is_checked() {
    let source = concat!(
        "data cell = mut [0:u32]\n",
        "func two(x: u32) -> *[2]u32 => &[x, (x + 1) as u32#4]\n",
        "func fits() -> *[2]u32 => &[(8 as *u8) as u32#9, (cell as u32) as u32#9]\n",
        "func stored(p: *mut [1]u32, x: u32) { p.* = [x as u32#4] }\n",
        "test \"a literal of parts\" { assert two(1)[1] == 2 && two(3)[1] == 4 }\n",
        "test \"a cast that is true\" { assert fits()[0] == 8 && fits()[1] == 8 }\n",
        "test \"a literal that is stored\" {\n",
        "  stored(cell, 3)\n",
        "  assert cell[0] == 3\n",
        "  stored(cell, 8)\n",
        "}\n",
    );
    assert_eq!(
        run(source),
        [
            "  FAIL: a literal of parts",
            "         t.ents:2: the cast to u32#4 is not true: the value is 4 or more: func two(x: u32) -> *[2]u32 => &[x, (x + 1) as u32#4]",
            "  pass: a cast that is true",
            "  FAIL: a literal that is stored",
            "         t.ents:4: the cast to u32#4 is not true: the value is 4 or more: func stored(p: *mut [1]u32, x: u32) { p.* = [x as u32#4] }",
        ]
    );
    for tests in [false, true] {
        let compiled =
            compile("func f() -> *[2]u32 => &[1, (g as u32) as u32#4]\ndata g = [1:u8]\n", Options { tests, ..Options::default() });
        let said: Vec<&str> = compiled.errors().map(|d| d.message.as_str()).collect();
        assert_eq!(said, ["cannot cast (g as u32) to u32#4: it is 8, not below 4"]);
    }
    // A plain build checks nothing
    let text = plain(source);
    assert!(!text.contains("unreachable") && !text.contains("(import"), "{text}");
}

/// What this compiler proves and the TypeScript compiler does not
/// (docs/design/rust-compiler.md, the range proofs' differences on
/// purpose): each of these is accepted here, and runs right.
#[test]
fn what_is_proven_here_alone_runs_right() {
    let source = concat!(
        "data buf = mut [1:u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]\n",
        "data one = mut [9:u8]\n",
        "data wide = mut [0:u8; 256]\n",
        "data cell = mut (at: 3:u32)\n",
        "func cast(x: u32) -> u8 {\n",
        "  let j = x as u32#12\n",
        "  return buf[x] + buf[j]\n",
        "}\n",
        "func difference(x: u32, y: u32) -> u8 {\n",
        "  assert y <= 11 && x - 1 <= y\n",
        "  return buf[x - 1]\n",
        "}\n",
        "func count(n: u32) -> u32 {\n",
        "  return 0 when n > 12\n",
        "  let total: u32 = 0\n",
        "  for i in n {\n",
        "    total += buf[i]\n",
        "    n += 100\n",
        "  }\n",
        "  return total\n",
        "}\n",
        "func index(s: []u8, t: []u8) -> u8 {\n",
        "  func h() -> u32#4 {\n",
        "    s = t\n",
        "    return 3\n",
        "  }\n",
        "  assert s.len >= 4\n",
        "  return s[h()]\n",
        "}\n",
        "func bound(s: []u8, t: []u8) -> u32 {\n",
        "  func h() -> u32#4 {\n",
        "    s = t\n",
        "    return 3\n",
        "  }\n",
        "  assert s.len >= 4\n",
        "  let r = s[..h()]\n",
        "  return r.len\n",
        "}\n",
        "func value(x: u32) -> u8 {\n",
        "  let n = (if x < 12 { [1:u8, 2] } else { return 0 }).len\n",
        "  return buf[x] + n as u8\n",
        "}\n",
        "func row(q: *[2]u8, p: *[12]u8) -> u8 {\n",
        "  let rows = [q, p]\n",
        "  return rows[1][11]\n",
        "}\n",
        "func chain(s: []u8, q: *[1]u32) -> u8 {\n",
        "  return 0 when s.len > 12\n",
        "  return 0 when q[0] >= s.len\n",
        "  return buf[q[0]]\n",
        "}\n",
        "global seen: u32 = 0\n",
        "func keep(v: u8) { seen += v as u32 }\n",
        "func deferred(q: *[1]u32) {\n",
        "  return when q[0] >= 12\n",
        "  defer keep(buf[q[0]])\n",
        "}\n",
        "func names(q: *[1]u32, y: u32) -> u8 {\n",
        "  let held = (q, y)\n",
        "  return 0 when held.0[0] >= 12\n",
        "  return buf[q[0]]\n",
        "}\n",
        "func twice(y: u32) -> u8 {\n",
        "  let pair = (y, 0:u32)\n",
        "  return 0 when pair.0 >= 12\n",
        "  return buf[y]\n",
        "}\n",
        "func read(q: *mut (at: u32), y: u32) -> u8 {\n",
        "  return 0 when q.at >= 12\n",
        "  y = q.at\n",
        "  q.at = 40\n",
        "  return buf[y]\n",
        "}\n",
        "func signed(b: u8, c: u8, k: bool) -> u8 {\n",
        "  let i: i32 = b\n",
        "  let t = (i, 1)\n",
        "  if k { i = c }\n",
        "  b = 0\n",
        "  c = 0\n",
        "  return wide[i] + wide[t.0]\n",
        "}\n",
        "func narrower(b: u8) -> u8 => wide[b as i16] + wide[b as u16]\n",
        "type P = (a: u32, b: u32)\n",
        "func taken(x: u32) -> u8 {\n",
        "  let p = P(x & 3, x)\n",
        "  let (a: i, b: t) = p\n",
        "  return buf[i]\n",
        "}\n",
        "func given(x: u32, y: u32) -> u8 {\n",
        "  let k: u32 = y & 7\n",
        "  x = k\n",
        "  return buf[x]\n",
        "}\n",
        "func counted() -> u32 {\n",
        "  let n = 8:u32\n",
        "  let total: u32 = 0\n",
        "  for i in n { total += buf[i] }\n",
        "  return total\n",
        "}\n",
        "func offset(q: [*]u32, i: u32) -> u8 {\n",
        "  return 0 when q[i + 1] >= 12\n",
        "  let r = q + 1\n",
        "  return buf[r[i]]\n",
        "}\n",
        "func walked(s: []u8, t: []u8) -> u32 {\n",
        "  assert s.len <= 12\n",
        "  let total: u32 = 0\n",
        "  for i, v in s {\n",
        "    s = t\n",
        "    total += buf[i]\n",
        "  }\n",
        "  return total\n",
        "}\n",
        "func trapped(x: u32) -> u32 {\n",
        "  assert x < 12\n",
        "  let total: u32 = 0\n",
        "  for i in 3 {\n",
        "    total += buf[x]\n",
        "    if i > 9 { x = 40  unreachable }\n",
        "  }\n",
        "  return total\n",
        "}\n",
        "func after(x: u32, c: bool) -> u8 {\n",
        "  assert x < 12\n",
        "  loop { if c { break  x = 40 }  return 0 }\n",
        "  return buf[x]\n",
        "}\n",
        "func both(a: u32, b: u32) -> P => (a, b)\n",
        "func element(x: u32) -> u32 {\n",
        "  let l: *[2]P = &[both((if x < 12 { 1:u32 } else { return 0 }), 1), (buf[x] as u32, 1)]\n",
        "  return l[1].a\n",
        "}\n",
        "func repeated(x: u32) -> u8 {\n",
        "  let l: *[2]u32 = &[(if x < 12 { 1:u32 } else { return 0 }); 2]\n",
        "  return buf[x] + l[1] as u8\n",
        "}\n",
        "func only(x: u32, c: bool) -> u8 {\n",
        "  if c { x = 3 } else { return 0 }\n",
        "  return buf[x]\n",
        "}\n",
        "func chosen(a: u32, b: u32, c: bool) -> u8 {\n",
        "  return 0 when a >= 4 || b >= 12\n",
        "  let i: u32 = 0\n",
        "  if c { i = a } else { i = b }\n",
        "  return buf[i]\n",
        "}\n",
        "func side(x: u32, c: bool) -> u8 {\n",
        "  if (if c { x += 1  12:u32 } else { 3:u32 }) > x { return buf[x] }\n",
        "  return 0\n",
        "}\n",
        "func left(x: u32, c: bool) -> u8 {\n",
        "  return 0 when x >= 12\n",
        "  loop { x = (if c { break } else { 3000 })  return 0 }\n",
        "  return buf[x]\n",
        "}\n",
        "func traps(x: u32, c: bool) -> u8 {\n",
        "  return 0 when x >= 12\n",
        "  if c { let k = x / (0:u32)  x = 2000 }\n",
        "  return buf[x]\n",
        "}\n",
        "type Q = (at: u32, n: u32, s: []u8)\n",
        "func whole(q: *Q) -> u8 {\n",
        "  return 0 when q.at >= 12\n",
        "  let w = q.*\n",
        "  return buf[w.at]\n",
        "}\n",
        "func before(q: *Q, i: u32) -> u8 {\n",
        "  let w = q.*\n",
        "  return 0 when w.at >= 12 || i >= w.s.len\n",
        "  return buf[q.at] + q.s[i]\n",
        "}\n",
        "func inner(p: *(Q, u32), a: *[3]u32) -> u8 {\n",
        "  return 0 when p.0.at >= 12 || a[1] >= 12\n",
        "  let all = a.*\n",
        "  let w = (p.0, 1:u32)\n",
        "  return buf[w.0.at] + buf[all[1]]\n",
        "}\n",
        "func stops(x: u32, c: bool) -> u8 {\n",
        "  return 0 when x >= 12\n",
        "  if c {\n",
        "    x = 100\n",
        "    assert false\n",
        "  }\n",
        "  return buf[x]\n",
        "}\n",
        "func skipped(x: u32) -> u8 {\n",
        "  return 0 when x >= 12\n",
        "  do {\n",
        "    break\n",
        "    x = 100\n",
        "  }\n",
        "  return buf[x]\n",
        "}\n",
        "func leaves(x: u32, n: u32) -> u8 {\n",
        "  return 0 when x >= 12\n",
        "  for _ in n {\n",
        "    x = 100\n",
        "    return 1\n",
        "  }\n",
        "  return buf[x]\n",
        "}\n",
        "func inside(x: u32, y: u32) -> u8 {\n",
        "  return 0 when y >= 12\n",
        "  do { x = y }\n",
        "  return buf[x]\n",
        "}\n",
        "func next(x: u32, y: u32, c: bool) -> u8 {\n",
        "  return 0 when x >= 12 || y >= 12\n",
        "  if c { x = y }\n",
        "  let next = x + 1\n",
        "  return buf[next - 1]\n",
        "}\n",
        "func none_of(d: [*]mut u8, q: *P) {\n",
        "  let h = (q, 0:u32)\n",
        "  d[q.a..h.0.a] = 99\n",
        "}\n",
        "func too_much(x: u32, c: bool) -> u8 {\n",
        "  return 0 when x >= 12\n",
        "  if c { let k = (3.0e10:f64) to u32  x = 2000 }\n",
        "  return buf[x]\n",
        "}\n",
        "func bounds(a: u32, b: u32) -> u32 {\n",
        "  let r: u32 = 0\n",
        "  return 0 when a > b || b > 12\n",
        "  for v in buf[a..b] {\n",
        "    r = r * 10 + v\n",
        "    a = 20\n",
        "    b = 0\n",
        "  }\n",
        "  return r\n",
        "}\n",
        "func in_value(x: u32, c: bool) {\n",
        "  let t: (u32, u32) = (x, 4)\n",
        "  return when t.0 >= 12\n",
        "  do {\n",
        "    t = (2000, if c {\n",
        "      defer keep(buf[t.0])\n",
        "      break\n",
        "    } else { return })\n",
        "  }\n",
        "}\n",
        "func stays(x: u32, c: bool, d: bool) -> u32 {\n",
        "  let (z, r) = (0:u32, 0:u32)\n",
        "  return 0 when x >= 12\n",
        "  for i in 3 {\n",
        "    r += buf[x]\n",
        "    for j in 2 { r += j }\n",
        "    if d { continue }\n",
        "    (x, z) = (2000, if c { for k in 2 { continue }  5 } else { 4 })\n",
        "    return z + r\n",
        "  }\n",
        "  return r\n",
        "}\n",
        "test \"a cast to a range is of the value\" { assert cast(3) == 8 }\n",
        "test \"a difference that was compared\" { assert difference(4, 11) == 4 }\n",
        "test \"a count that the body changes\" { assert count(12) == 78 }\n",
        "test \"an index that assigns the slice\" { assert index(buf, one) == 4 }\n",
        "test \"a bound that assigns the slice\" { assert bound(buf, one) == 3 }\n",
        "test \"an if that leaves, in a value\" { assert value(3) == 6 && value(40) == 0 }\n",
        "test \"below a length that is at most the array's\" { assert chain(buf[0..8], &[3]) == 4 && chain(buf[0..2], &[3]) == 0 }\n",
        "test \"one place under two names\" { assert names(&[3], 0) == 4 && names(&[40], 0) == 0 }\n",
        "test \"one value under two names\" { assert twice(3) == 4 && twice(40) == 0 }\n",
        "test \"a deferred read of memory that nothing stores to after it\" {\n",
        "  deferred(&[3])\n",
        "  deferred(&[40])\n",
        "  assert seen == 4\n",
        "}\n",
        "test \"an assignment gives what memory held\" {\n",
        "  assert read(cell, 0) == 4 && cell.at == 40 && read(cell, 0) == 0\n",
        "}\n",
        "test \"a pattern takes what a variable holds\" { assert taken(15) == 4 }\n",
        "test \"an assignment gives the value, with its range\" { assert given(40, 13) == 6 }\n",
        "test \"a count that is a variable given a number\" { assert counted() == 36 }\n",
        "test \"one place through another address\" { assert offset(&[0:u32, 3], 0) == 4 && offset(&[0:u32, 40], 0) == 0 }\n",
        "test \"an index below the length its loop started with\" { assert walked(buf, one) == 78 }\n",
        "test \"a write before a trap\" { assert trapped(3) == 12 }\n",
        "test \"a write that is not reached\" { assert after(3, true) == 4 && after(3, false) == 0 }\n",
        "test \"an element after a call\" { assert element(3) == 4 && element(40) == 0 }\n",
        "test \"an element that is repeated\" { assert repeated(3) == 5 && repeated(40) == 0 }\n",
        "test \"a number given on the one path that goes on\" { assert only(9, true) == 4 && only(9, false) == 0 }\n",
        "test \"a value given on each path\" { assert chosen(3, 11, true) == 4 && chosen(3, 11, false) == 12 }\n",
        "test \"a side that writes the other\" { assert side(9, true) == 11 && side(9, false) == 0 }\n",
        "test \"a write before an assert that is false\" { assert stops(5, false) == 6 && stops(12, false) == 0 }\n",
        "test \"a write after a way out\" { assert skipped(5) == 6 && skipped(12) == 0 }\n",
        "test \"a write in a pass that always leaves\" { assert leaves(5, 0) == 6 && leaves(5, 2) == 1 }\n",
        "test \"a value given in a block\" { assert inside(40, 5) == 6 && inside(5, 40) == 0 }\n",
        "test \"a sum of a value given on one path\" { assert next(3, 11, true) == 12 && next(3, 11, false) == 4 }\n",
        "test \"a count that is known through two names\" {\n",
        "  none_of(one, &(0, 1))\n",
        "  assert one[0] == 9\n",
        "}\n",
        "test \"a cast of a number its type cannot hold\" { assert too_much(5, false) == 6 && too_much(12, false) == 0 }\n",
        "test \"a loop over a range whose bounds its body writes\" { assert bounds(2, 5) == 345 }\n",
        "test \"a deferred call in a value reads the target as it was\" {\n",
        "  seen = 0\n",
        "  in_value(3, true)\n",
        "  assert seen == 4\n",
        "}\n",
        "test \"a way out that stays in the value\" { assert stays(5, true, false) == 12 && stays(5, false, true) == 21 }\n",
        "data q: *Q = (3, 4, \"abc\")\n",
        "data far: *Q = (12, 4, \"\")\n",
        "data both_of: *(Q, u32) = ((11, 4, \"\"), 1)\n",
        "data three = [100:u32, 1, 12]\n",
        "test \"a way out from inside a value\" { assert left(5, true) == 6 && left(5, false) == 0 && traps(5, false) == 6 }\n",
        "test \"a value read whole\" {\n",
        "  assert whole(q) == 4 && whole(far) == 0 && before(q, 2) == 4 + 99 && before(far, 0) == 0\n",
        "  assert inner(both_of, three) == 14\n",
        "}\n",
        "test \"a signed number of a width that is known\" {\n",
        "  wide[200] = 7\n",
        "  wide[30] = 5\n",
        "  assert signed(200, 30, true) == 12 && signed(200, 30, false) == 14 && narrower(200) == 14\n",
        "}\n",
    );
    let said = run(source);
    // (and so with each proof tested where it runs)
    assert_eq!(run_with(source, Options { test_proofs: true, ..Options::default() }), said);
    assert_eq!(
        said,
        [
            "  pass: a cast to a range is of the value",
            "  pass: a difference that was compared",
            "  pass: a count that the body changes",
            "  pass: an index that assigns the slice",
            "  pass: a bound that assigns the slice",
            "  pass: an if that leaves, in a value",
            "  pass: below a length that is at most the array's",
            "  pass: one place under two names",
            "  pass: one value under two names",
            "  pass: a deferred read of memory that nothing stores to after it",
            "  pass: an assignment gives what memory held",
            "  pass: a pattern takes what a variable holds",
            "  pass: an assignment gives the value, with its range",
            "  pass: a count that is a variable given a number",
            "  pass: one place through another address",
            "  pass: an index below the length its loop started with",
            "  pass: a write before a trap",
            "  pass: a write that is not reached",
            "  pass: an element after a call",
            "  pass: an element that is repeated",
            "  pass: a number given on the one path that goes on",
            "  pass: a value given on each path",
            "  pass: a side that writes the other",
            "  pass: a write before an assert that is false",
            "  pass: a write after a way out",
            "  pass: a write in a pass that always leaves",
            "  pass: a value given in a block",
            "  pass: a sum of a value given on one path",
            "  pass: a count that is known through two names",
            "  pass: a cast of a number its type cannot hold",
            "  pass: a loop over a range whose bounds its body writes",
            "  pass: a deferred call in a value reads the target as it was",
            "  pass: a way out that stays in the value",
            "  pass: a way out from inside a value",
            "  pass: a value read whole",
            "  pass: a signed number of a width that is known",
        ]
    );
}

/// What a proof does not say is tested where the program runs. Each of
/// these asks for more than there is, after something that ended what was
/// known: a write of a global by a pattern, or on one of two paths, and a
/// length that is one of two, of elements of two sizes.
#[test]
fn what_is_not_proven_traps() {
    let source = concat!(
        "data few = mut [0:u8; 12]\n",
        "data dst = mut [0:u8; 12]\n",
        "data words = mut [1:u64, 2, 3, 4]\n",
        "global g: u32 = 9\n",
        "global h: u32 = 0\n",
        "func by_pattern(c: bool, s: []u8) {\n",
        "  dst[..g] = (if c { (g, h) = (3, 1)  s } else { s })[..g]\n",
        "}\n",
        "func on_a_path(c: bool, s: []u8) {\n",
        "  dst[..g] = (if c { s } else { g = 3  s })[..g]\n",
        "}\n",
        "func of_two(c: bool, a: []u64, b: []u8, p: [*]mut u64, q: [*]u64) {\n",
        "  let k = a.len\n",
        "  if c { k = b.len }\n",
        "  p[..k] = q[..k]\n",
        "}\n",
        "func of_another(n: u32, m: u32) { dst[..n] = few[..m] }\n",
        "test \"a pattern wrote the count\" { g = 9  by_pattern(true, few[..3]) }\n",
        "test \"one path wrote the count\" { g = 9  on_a_path(false, few[..3]) }\n",
        "test \"as many bytes as no address counts\" { of_two(true, words[..1], few.ptr[..0x20000001], words.ptr, words.ptr + 2) }\n",
        "test \"fewer than the range has\" { of_another(4, 3) }\n",
        "test \"more than the range has\" { of_another(3, 4) }\n",
        "test \"as many as there are\" {\n",
        "  g = 3\n",
        "  of_another(4, 4)\n",
        "  by_pattern(true, few[..3])\n",
        "  on_a_path(false, few[..3])\n",
        "  of_two(true, words[..1], few[..2], words.ptr, words.ptr + 2)\n",
        "  assert words[0] == 3 && words[1] == 4\n",
        "}\n",
    );
    for options in [Options { tests: true, ..Options::default() }, Options { test_proofs: true, ..Options::default() }] {
        let said = run_with(source, options);
        let of_a_test = |line: &&String| line.starts_with("  FAIL") || line.starts_with("  pass");
        assert_eq!(
            said.iter().filter(of_a_test).collect::<Vec<_>>(),
            [
                "  FAIL: a pattern wrote the count",
                "  FAIL: one path wrote the count",
                "  FAIL: as many bytes as no address counts",
                "  FAIL: fewer than the range has",
                "  FAIL: more than the range has",
                "  pass: as many as there are",
            ]
        );
    }
}

#[test]
fn an_error_in_an_instance_names_the_calls_it_was_required_from() {
    let source = concat!(
        "func many(comptime T: type, x: T) -> T => [x; 40000][1]\n",
        "func twice(comptime T: type, x: T) -> T => many(x)\n",
        "export func f(p: (u32, u32)) -> u32 => twice(p).0\n",
    );
    let compiled = compile(source, Options::default());
    let index = encantis_core::span::LineIndex::new(source);
    let place = |at: u32| index.line_col(source, at);
    let [said] = &compiled.diagnostics[..] else { panic!("{:?}", compiled.diagnostics) };
    assert!(said.message.starts_with("function 'many' needs more than 50000 registers"), "{}", said.message);
    assert!(said.message.ends_with(", in many(T = (u32, u32))"), "{}", said.message);
    assert_eq!(
        (place(said.span.start), &said.required_from.iter().map(|&at| place(at)).collect::<Vec<_>>()[..]),
        ((1, 44), &[(2, 44), (3, 40)][..])
    );
}
