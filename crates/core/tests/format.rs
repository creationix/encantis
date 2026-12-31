//! The formatter: the released one's tests (`packages/compiler/
//! formatter.test.ts`), what the Rust one does otherwise, and sources of any
//! shape and size. Each test also asks that the tokens and comments are kept
//! and that formatting a second time changes nothing.

use std::time::Instant;

use encantis_core::syntax::format::{format, kept};

/// The source is formatted so, and what is formatted stays as it is.
#[track_caller]
fn gives(source: &str, expected: &str) {
    assert_eq!(format(source), expected);
    assert_eq!(kept(source), kept(expected));
    assert_eq!(format(expected), expected, "formatted a second time");
}

#[track_caller]
fn stays(source: &str) {
    gives(source, source);
}

/// The source without its indentation.
fn flat(source: &str) -> String {
    source.lines().map(|line| line.trim_start().to_string() + "\n").collect()
}

// ------------------------------------------------ the released one's tests

#[test]
fn generics_stay_as_they_are_written() {
    stays(
        "type Pt = (q: i32, r: i32)

func max(comptime T: type, a: T, b: T) -> T => if a > b { a } else { b }
func at(xs: []T, comptime T: type, i: u32) -> T => xs.ptr[i]
func head(comptime T: type, xs: []T) -> T => xs.ptr[0]
func both(comptime A: type, comptime B: type, p: (A, B)) -> A => p.0
func bytes(comptime T: type, n: u32) -> u32 => n * sizeof(T)
func fact(comptime T: type, n: T) -> T => if n <= 1 { 1 } else { n * fact(T, n - 1) }
func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) {}

func swap(comptime T: type, a: *mut T, b: *mut T) {
  let tmp = a.*
  a.* = b.*
  b.* = tmp
}

func cast(comptime T: type, p: u32) -> [*]mut T {
  return p as [*]mut T
}

export func a(p: Pt, q: Pt) -> Pt => max(Pt, p, q)
export func b(xs: [][]u8) -> []u8 => head([]u8, xs)
export func c(xs: []*mut Pt) -> *mut Pt => head(*mut Pt, xs)
export func d(xs: []?*Pt) -> ?*Pt => head(?*Pt, xs)
export func e(xs: [][*]u8, ys: []u8#16) -> u8#16 => head(u8#16, ys) + head([*]u8, xs)[0]
export func f(p: (i32, i32), q: (i32, i32)) -> (i32, i32) => max((i32, i32), p, q)
export func g(xs: [][4]u8) -> u32 => bytes([4]u8, xs.len) + max(u32, 1, -2 as u32)
export func h(x: f64) -> f64 => max(x, 0.5) + fact(f64, 3.0)

test \"generics\" {
  assert max(u32, 1, 2) == 2
  assert max(i64, -1, 5) == 5
  let x = &1:u32
  let y = &2:u32
  swap(x, y)
  swap(u32, x, y)
}
",
    );
}

#[test]
fn generic_types_stay_as_they_are_written() {
    stays(
        "func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func Pair(comptime A: type, comptime B: type) -> type => (first: A, second: B)
export func Slot(comptime K: type) -> type => (used: bool, key: K)

type Bytes = Vec(u8)
global shelf: Vec(u16)

func last(comptime T: type, v: *Vec(T)) -> T => v.ptr[v.len - 1]
func swapped(comptime A: type, comptime B: type, p: Pair(A, B)) -> Pair(B, A) => Pair(B, A)(p.second, p.first)
func make(comptime T: type, x: i32) -> T => T(x, x)

func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) {
  if xs.len > 1 && before(xs.ptr[1], xs.ptr[0]) {
    let x = xs.ptr[0]
    xs.ptr[0] = xs.ptr[1]
    xs.ptr[1] = x
  }
}

func ascending(a: i32, b: i32) -> bool => a < b

export func f(v: *mut Vec(u32), p: Pair(u8, Vec(u8)), xs: []mut i32) -> u32 {
  let w: Vec(u8) = Vec(u8)(8 as [*]mut u8, 0, 0)
  let q = Pair(u8, u16)(first: 1, second: 2)
  let r = swapped(Pair(u8, u16)(1, 2))
  sort(xs, ascending)
  sort(i32, xs, ascending)
  return last(v) + last(u32, v) + w.len + sizeof(Vec(Pair(u8, Slot(u8)))) + (v as *Vec(u8)).len + make((i32, i32), 1).0 as u32
}
",
    );
}

#[test]
fn method_calls_stay_as_they_are_written() {
    let source = "func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
type Box = (u32s: u32, boolish: bool)

func push(comptime T: type, v: *mut Vec(T), x: T) {
  v.ptr[v.len] = x
  v.len += 1
}

func items(comptime T: type, v: *Vec(T)) -> []T => v.ptr[0..v.len]
func hash(k: u32) -> u32 => k * 0x45d9f3b
func hash(k: []u8) -> u32 => k.len
func i8_le(b: Box) -> u32 => b.u32s
func double(n: u32) -> u32 => n * 2

export \"hash_bytes\" func hash(k: [*]u8, n: u32) -> u32 => k[0..n].hash()

export func f(v: *mut Vec(u8), b: Box, p: *u8) -> u32 {
  v.push(7)
  v.push(u8, 9)
  let n = v.items().hash().double().min(b.i8_le())
  let m = (5:u32).hash() + (n + 1).double() + v.items().len.double() + p.u32[0] + p.u32 - 1
  return if b.boolish { n.max(m) } else { v.*.len.hash() }
}

test \"methods\" {
  assert (3:u32).double() == 6
  assert \"four\".hash() == 4
}
";
    gives(&source.replace("p.u32 - 1", "p.u32-1"), source);
}

#[test]
fn a_name_is_followed_by_a_colon_and_a_space_a_typed_literal_by_neither() {
    gives(
        "def k:u32 = 3\ndata t = [3 : u32, 1]\nfunc f(a:i32, c:*mut u8) -> (s:i32) {\n  let p = P(x:1.5, y:-2 :f32, n:)\n  let c = 'a':u8\n  let w = a[0] : i64 * b:i64 + (a):u32\n  assert w:i64 == 3:i64\n  s = a\n}\nfunc g(\n  x:u32,\n  y:u32,\n) {}\n",
        "def k: u32 = 3\ndata t = [3:u32, 1]\nfunc f(a: i32, c: *mut u8) -> (s: i32) {\n  let p = P(x: 1.5, y: -2:f32, n:)\n  let c = 'a':u8\n  let w = a[0]:i64 * b:i64 + (a):u32\n  assert w:i64 == 3:i64\n  s = a\n}\nfunc g(\n  x: u32,\n  y: u32,\n) {}\n",
    );
}

#[test]
fn a_late_let_and_a_named_result_are_declarations() {
    gives(
        "func f(n:u32)->(p:*u32){\nlet x:*u32\nx=&[n][0]\np=x\n}\n",
        "func f(n: u32) -> (p: *u32) {\n  let x: *u32\n  x = &[n][0]\n  p = x\n}\n",
    );
}

#[test]
fn the_ampersand_of_an_element_address_loop_stands_against_its_name() {
    gives(
        "func f(s: []u8) {\n  for i ,  & x in s { f(x) }\n  for &  y in s { f(y) }\n}\n",
        "func f(s: []u8) {\n  for i, &x in s { f(x) }\n  for &y in s { f(y) }\n}\n",
    );
}

#[test]
fn calls_are_spaced_alike() {
    // a method's like a function's
    gives(
        "func f(v: *mut V)->u32=>v . items( ) .hash ( ).min( v.u32s ,2 )\n",
        "func f(v: *mut V) -> u32 => v.items().hash().min(v.u32s, 2)\n",
    );
    // a type applied and one called
    gives(
        "func Vec( comptime T: type )->type=>( ptr: [*]mut T ,len: u32 )\nfunc f(v: *Vec( u32 ))->u32=>Vec(u32)( v.ptr ,0 ).len\n",
        "func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32)\nfunc f(v: *Vec(u32)) -> u32 => Vec(u32)(v.ptr, 0).len\n",
    );
    gives(
        "func max( comptime   T: type ,a :T)->T=>a\nfunc f(a: i32)->i32=>max (i32 , -a)\n",
        "func max(comptime T: type, a: T) -> T => a\nfunc f(a: i32) -> i32 => max(i32, -a)\n",
    );
    gives("def n = sizeof ( u32 ) + sizeof(u8)\n", "def n = sizeof(u32) + sizeof(u8)\n");
}

#[test]
fn prefix_operators_in_assertions_stay_next_to_their_operands() {
    gives(
        "func ok(x: u32) -> bool => x > 1
func f(n: i32, x: u32) {
  assert ! ok(0)
  assert - n < 1
  assert ~ x != 0
  assert & n != & n
  assert((-n as i64) < 1)
  if true { assert ! ok(0) }
}
test \"neg\" { assert - 0x10 == -16 }
",
        "func ok(x: u32) -> bool => x > 1
func f(n: i32, x: u32) {
  assert !ok(0)
  assert -n < 1
  assert ~x != 0
  assert &n != &n
  assert ((-n as i64) < 1)
  if true { assert !ok(0) }
}
test \"neg\" { assert -0x10 == -16 }
",
    );
}

#[test]
fn assert_used_as_a_name_keeps_the_spacing_of_calls_and_binary_operators() {
    stays(
        "func assert(x: i32) -> i32 => x
func f(x: i32) -> i32 => assert(x) - 1
func g(assert: i32, n: i32) -> i32 {
  return
  assert - n
}
func h(assert: i32, n: i32) -> i32 {
  return assert /* subtraction */ - n
}
func i(assert: i32, n: i32) -> i32 {
  let pair = (0,
    assert - n)
  return pair.1
}
",
    );
}

/// (The released one leaves what follows a block comment on its line as it is
/// written, so `let unformatted=1` stays there.)
#[test]
fn block_comments_stay_intact_next_to_assertions_and_their_operators() {
    gives(
        "func f(n: i32) {
  assert /*  gap */ - n < 0
  /* α */ assert - n < 0
  assert - /* operand */ n < 0
  /* assert - n */ let unformatted=1
}
",
        "func f(n: i32) {
  assert /*  gap */ -n < 0
  /* α */ assert -n < 0
  assert - /* operand */ n < 0
  /* assert - n */ let unformatted = 1
}
",
    );
}

/// (The released one asks the grammar what `assert` is, so in a block that
/// does not parse it cannot tell and keeps `assert &  n`.)
#[test]
fn an_incomplete_block_is_formatted_as_a_complete_one() {
    let broken = "func f(n: i32) {
  assert !ok(0)
  foo()
  assert -n < 0
  assert &  n != &n
  let =
}
";
    gives(broken, &broken.replace("&  n", "&n"));
    let unclosed = broken.replace("  let =\n}\n", "");
    gives(&unclosed, &unclosed.replace("&  n", "&n"));
    let complete = broken.replace("let =", "let x = 1");
    gives(&complete, &complete.replace("&  n", "&n"));
}

#[test]
fn an_operator_is_the_same_past_a_comment() {
    let source = "func f(n: i32) {
  assert -n == f(1, /* c */ /* d */ -2, /* e */ ! false, /* f */ & &n, n /* g */ -2)
}
";
    gives(source, &source.replace("! false", "!false").replace("/* g */ -2", "/* g */ - 2"));
}

#[test]
fn a_block_comment_that_closes_before_a_literal_of_several_lines_stays_intact() {
    stays("func f() {\n  /* comment\n  end */ let s = \"abc  \ndef\"\n  /* next\nend */ let q = \"a\n b\"\n}\n");
}

#[test]
fn assertions_are_told_from_expressions_that_go_on() {
    let source = "func f(n: i32, assert: i32) {
FOOS  if true {
    assert & n != 0
  }
  assert - n < 0
  break
  assert - n < 1
  return n
  assert - n < 2
  let n = assert
  assert - n < 3
  let size = sizeof /* in bytes */ (u64)
  assert - n < 4
  let negated = -1
  assert - n < 5
  let ranged = n as u32#assert
  assert - n < 6
  let other = n ??
  assert &n
  let cell = p. *
  assert & n != 0
  assert assert &n
  defer /* continuation */
  assert -n
}
func arms(n: i32, assert: i32) -> i32 {
FOOS  return if n == 1 { 0 } else { n } + (assert -n)
}
"
    .replace("FOOS", &"  foo()\n".repeat(300));
    let expected = source
        .replace("assert & n", "assert &n")
        .replace("assert - n <", "assert -n <")
        .replace("  assert &n\n", "    assert & n\n")
        .replace("assert assert &n", "assert assert & n")
        .replace("p. *", "p.*")
        .replace("  assert -n\n", "  assert - n\n")
        .replace("(assert -n)", "(assert - n)");
    gives(&source, &expected);
}

#[test]
fn a_long_comment_changes_nothing_of_what_follows_it() {
    let source = format!(
        "func f(n: i32, assert: i32) {{
  /* {} */
  let name = assert
  assert - n < 0
  return /* continuation */
  assert -n
}}
",
        "words not code ".repeat(300)
    );
    gives(&source, &source.replace("assert - n < 0", "assert -n < 0").replace("  assert -n\n", "  assert - n\n"));
}

#[test]
fn a_subtraction_after_a_member_is_spaced() {
    gives(
        "func f(p: *u8,s: []u8,x: S)->u32=>p.u32 -1+s.len-1+x.u32_count+(p.u32)-1\n",
        "func f(p: *u8, s: []u8, x: S) -> u32 => p.u32 - 1 + s.len - 1 + x.u32_count + (p.u32) - 1\n",
    );
    gives("func f(p: *u8)->u32=>p.u32-1\n", "func f(p: *u8) -> u32 => p.u32 - 1\n");
    gives("func f(a: u32, b: u32)->u32=>a-b\n", "func f(a: u32, b: u32) -> u32 => a - b\n");
}

#[test]
fn a_number_and_a_string_literal_are_never_split() {
    let mut lines: Vec<String> = Vec::new();
    for n in ["0x1F", "0b101", "31", "2.5", "1.5e3", "1.0e-12", "6.022E+23", "0x1F:u32", "-1", "-1.5e-10", "n"] {
        lines.extend([
            format!("let a = p[0..{n}]"),
            format!("let a = p[{n}..]"),
            format!("let a = p[..{n}]"),
            format!("let a = p[{n}..{n}]"),
        ]);
    }
    lines.extend(["let f = 1.0e300", "let s = x\"48 69\"", "let q = t.0.len + t.0.1", "let d = 0x755 * 0b1010"].map(String::from));
    let body: String = lines.iter().map(|line| format!("  {line}\n")).collect();
    let program = format!("export func f(p: *[64]u8, t: ((*[2]u8, u8), u8), n: u32) {{\n{body}}}\n");
    gives(&program.replace(": ", ":"), &program);
}

#[test]
fn a_string_that_goes_on_over_lines_keeps_its_text() {
    let program = |indent: &dyn Fn(&str) -> String| {
        let literal = "\"ab   \n      \n\n\n   cd { [ ( // not a comment\n  ef\"";
        let hex = "x\"01\n        02 03\"";
        let (a, c, ret) = (indent("let a ="), indent("let c ="), indent("return a.len + c.len"));
        format!("export func f(n: u32) -> u32 {{\n{a} {literal}\n{c} {hex}\n{ret}\n}}\n")
    };
    gives(&program(&|line| format!("      {}", line.replace(' ', "   "))), &program(&|line| format!("  {line}")));
}

#[test]
fn literals_are_kept_as_written() {
    gives(
        "def tab = '\\t'\nfunc f(c: u8)->bool=>c=='a'||c==   '\\''||c=='é'\nfunc g()->i32{\n  let o='o'\n  return o -'\\x30'\n}\n",
        "def tab = '\\t'\nfunc f(c: u8) -> bool => c == 'a' || c == '\\'' || c == 'é'\nfunc g() -> i32 {\n  let o = 'o'\n  return o - '\\x30'\n}\n",
    );
    stays("data h = x\"41 42\"\n");
}

#[test]
fn a_length_and_a_bound_that_are_expressions_keep_their_meaning() {
    gives(
        "func Ring(comptime n: u32, comptime T: type)->type=>(head: u32#n, count: u32#(n+1), items: *mut [n*2]T)\nfunc f(comptime n: u32, x: *Ring(n*2,u32), y: Ring( 8 ,u32 ), i: u32#16)->u32=>sizeof(Ring(4+4,u32))\n",
        "func Ring(comptime n: u32, comptime T: type) -> type => (head: u32#n, count: u32#(n + 1), items: *mut [n * 2]T)\nfunc f(comptime n: u32, x: *Ring(n * 2, u32), y: Ring(8, u32), i: u32#16) -> u32 => sizeof(Ring(4 + 4, u32))\n",
    );
}

#[test]
fn comptime_is_spaced_as_a_keyword() {
    gives("func f(comptime(T): type) {}\n", "func f(comptime (T):type) {}\n");
    gives("func f(comptime[n]u8) {}\n", "func f(comptime [n]u8) {}\n");
    stays("func f(computed(T), computed[n]) {}\n");
}

#[test]
fn an_optional_type_keeps_its_question_mark_against_what_it_makes_optional() {
    gives(
        "func first(paths: [] ? []u8, p: ? *u32, q: [*]?[]u8, s: []? Pt)->? []u8 {\n  return paths[0] ?? 0\n}\n",
        "func first(paths: []?[]u8, p: ?*u32, q: [*]?[]u8, s: []?Pt) -> ?[]u8 {\n  return paths[0] ?? 0\n}\n",
    );
}

#[test]
fn after_an_index_a_keyword_is_spaced_after_a_type_it_is_not() {
    gives(
        "func f(xs: []u8, p: [*]u8, i: u32, a: []mut u8)->[]*[!]u8 {\n  a[0] = xs[i]as u8\n  let q = p[..i]when i > 0\n  let t = xs[0] * xs[1] + a[i]*2\n  return 0\n}\n",
        "func f(xs: []u8, p: [*]u8, i: u32, a: []mut u8) -> []*[!]u8 {\n  a[0] = xs[i] as u8\n  let q = p[..i] when i > 0\n  let t = xs[0] * xs[1] + a[i] * 2\n  return 0\n}\n",
    );
    let source = "func f(xs: [3]f64) -> u32 => xs[0] to u32 + xs[1] within u32 + ((xs[2] asbits u64) to u32)
func address(xs: [3]u64) -> *u8 => xs[0] to *u8
";
    gives(&source.replace("] ", "]").replace("to *u8", "to* u8"), source);
    stays("func f() { let n = x[i] process(n) }\n");
}

#[test]
fn a_comment_after_code_keeps_the_spaces_before_it() {
    stays("global top: u32 = 0      // aligned\nglobal n: u32 = 0 // one\nglobal k: u32 = 0  // two\n");
}

#[test]
fn a_line_that_goes_on_with_an_operator_is_one_level_in() {
    gives(
        "func f(a: u32, b: u32) -> u32 {\n  return (a << 8)\n| b\n    | 1\n}\nfunc g(a: bool, b: bool) -> bool => a\n&& b\n",
        "func f(a: u32, b: u32) -> u32 {\n  return (a << 8)\n    | b\n    | 1\n}\nfunc g(a: bool, b: bool) -> bool => a\n  && b\n",
    );
    gives(
        "func f(a: u32) -> u32 =>\na * 2\nfunc g(a: u32) -> u32 {\n  let b = a +\n  1\n  return b\n}\n",
        "func f(a: u32) -> u32 =>\n  a * 2\nfunc g(a: u32) -> u32 {\n  let b = a +\n    1\n  return b\n}\n",
    );
    gives("func f(x:i32)->i32 => (x+\nx +\nx)\n", "func f(x: i32) -> i32 => (x +\n  x +\n  x)\n");
}

#[test]
fn an_arrow_body_on_several_lines_stays_one_level_in_and_so_does_what_its_brackets_hold() {
    let source = "func clamp(x: i32, lo: i32, hi: i32) -> i32 =>\n  if x < lo { lo }\n  elif x > hi { hi }\n  else { x }\nfunc f(x: i32) -> i32 =>\n  if x < 0 {\n    0\n  } else {\n    x\n  }\nfunc g() -> i32 => 1\n";
    gives(&flat(source), source);
}

#[test]
fn assert_and_defer_keep_the_space_before_a_bracket_that_starts_their_operand() {
    let source = "func f(x: u32) -> u32 {\n  defer (bump(1))\n  assert (x + 1) == 3\n  assert [1:u32, 2][0] == 1\n  let y = assert(x)\n  if (x) == 2 { assert (x) == 2 }\n  return (x) + 1\n}\n";
    gives(&source.replace("  assert (", "  assert(").replace("assert [", "assert[").replace("defer (", "defer("), source);
    stays("func assert(x: i32) -> i32 => x\nfunc g(x: i32) -> i32 =>\n  assert(x)\nfunc h(x: i32) {\n  if true {} assert (x) == 2\n}\n");
}

#[test]
fn operands_that_go_on_in_a_bracket_opened_on_a_line_share_its_level() {
    let source = "func f(x: f64) -> f64 {\n  return 1.0 + (x +\n    x +\n    x) * x\n}\nfunc g(x: f64) -> f64 {\n  let y =\n    x +\n    x\n  return y +\n    x +\n    x\n}\n";
    gives(&flat(source), source);
}

#[test]
fn each_line_of_a_wrapped_list_in_parentheses_is_one_level_in() {
    let source = "type Wide = (a: i32, b: i32,\n  c: i32, d: i32,\n  e: i32, f: i32)\nfunc f() -> i32 => g(1,\n  2,\n  3) + 1\n";
    gives(&flat(source), source);
}

#[test]
fn a_tuple_assignment_after_a_conversion_stays_separate_from_the_type() {
    for cast in ["as Count", "to Count", "within Count", "asbits T", "within u32"] {
        stays(&format!("func f() {{ let n = x {cast} (a, b) = (b, a) }}\n"));
    }
    stays("func f() { let n = x to Count(u32) }\n");
}

#[test]
fn a_label_keeps_its_line() {
    let source = "export func f(n: u32) -> u32 {
  let t: u32 = 0
  loop outer {
    for i in n {
      do skip {
        break skip when i == 0
        continue outer when t > 9
        t += i
      }
      do {
        break
      }
    }
    break outer
  }
  return t
}
";
    stays(source);
    let loose = source
        .replace("do skip {", "do   skip{")
        .replace("break skip when i == 0", "break    skip   when i==0")
        .replace("break outer", "break  outer");
    gives(&loose, source);
}

// ------------------------------------------- where the released one is wrong

/// `p.*` is a value, as a name is (#909), and so are `true` and `none`: an
/// operator after one stands between two.
#[test]
fn an_operator_after_a_value_is_binary() {
    stays("func f(p: *u32, k: u32) -> u32 => p.* * k + p.* - k\n");
    stays("func f(p: *[4]u32, q: *(u32) -> u32) -> u32 => p.*[0] + q.*(1)\n");
    stays("func f(x: bool) -> bool => true & x\n");
    stays("func f() -> u32 => [1, 2][0] * 3\n");
}

#[test]
fn an_operator_after_a_keyword_or_a_colon_is_a_prefix() {
    stays("func f(p: *u32) {\n  defer -g()\n  defer !g()\n}\n");
    stays("func f() -> bool => a && b == &&x\n");
    stays("type P = brand *u8\ntype S = brand []u8\ntype T = brand (a: u32)\nfunc Id(comptime T: type) -> type => brand T\n");
}

#[test]
fn what_a_colon_stands_after_says_its_spaces() {
    // a pattern's type (#912), a parameter named as a class, elements
    stays("func f() {\n  let (x, y): (u32, u32)\n  let (a, b): Pair = p\n}\n");
    stays("func pick(test: u32, int: u32, float: f32) -> u32 => int\n");
    stays("data d = [a:u8, b:u8,\n  c:u8]\nfunc f() {\n  x:u32\n}\n");
}

/// Written against the type's name the parenthesis would be its arguments.
#[test]
fn a_statement_after_a_type_stays_a_statement() {
    stays("func f() { let x: Count (a, b) = (b, a) }\n");
    stays("func f() { x as *Count (a, b) = (b, a) }\n");
    stays("func f() { let x = [1, 2] foo() }\n");
}

#[test]
fn what_is_refused_keeps_its_tokens() {
    stays("def a = 1e-10\n");
    stays("data b = b\"abc\"\n");
    stays("type T = ? ?u32\n");
    stays("func f() {\n  let größe = \"é\"\n  let 😀 = 1\n  let _count = $ 1\n}\n");
    gives("func f(){let a=\"\\q\" let b=\"one", "func f() { let a = \"\\q\" let b = \"one\n");
    stays("func f(x: u32) -> u32 => x #3\n");
}

/// Line breaks say nothing of where a statement ends, so a line that starts
/// or ends with any operator goes on with the one beside it.
#[test]
fn a_line_goes_on_after_and_with_any_operator() {
    stays("func f(a: u32, b: u32) -> u32 =>\n  a\n  - b\n  & b\n  <<< 3\n");
    stays("func f() {\n  a =\n    b &\n    c <<<\n    d\n  a\n    += 1\n  let p: *\n    u32 = q\n}\nfunc g() ->\n  u32 => 1\n");
    stays("func f() -> u32 {\n  return g(1,\n    2) +\n    3\n}\n");
    stays("data url = \"http://a\" +\n  b // c +\ndata d = 1\n");
    stays("func f() {\n  return a + /* one */\n    b\n}\n");
}

#[test]
fn an_elif_and_an_else_are_in_as_their_if() {
    stays("func f() {\n  if a\n    && b { 1 }\n  else { 2 }\n  let x = if a { 1 }\n  elif b { (1,\n    2) }\n  else { 3 }\n}\n");
}

#[test]
fn brackets_that_open_and_close_on_the_same_lines_are_one_level() {
    stays("func f() {\n  g((1, [\n    2,\n    3,\n  ]))\n  h((\n      1,\n    ), (\n      2,\n  ))\n}\n");
    // a closer with no opener closes nothing, and one that comes before the
    // brackets inside its own are closed closes them too
    stays("func f()) {\n  a\n}\nfunc g() {\n  h(1, [2\n}\nfunc i() {\n  j\n}\n");
}

// ------------------------------------------------------- comments and blanks

#[test]
fn blank_lines_are_one_and_none_at_the_ends() {
    gives("\n\n  \ndef a = 1\n\n\n\t\ndef b = 2   \r\n\r\n\n", "def a = 1\n\ndef b = 2\n");
    gives("", "");
    gives(" \n\t\n", "");
    gives("def a = 1", "def a = 1\n");
    gives("\u{feff}def a=1", "def a = 1\n");
    gives("#!/usr/bin/env ents\n\n\ndef a=1", "#!/usr/bin/env ents\n\ndef a = 1\n");
}

#[test]
fn comments_are_in_as_the_code_around_them() {
    gives(
        "func f() {\n// one  \n/* two */\nlet x = a +\n// three\nb\n// four\n}\n// five",
        "func f() {\n  // one\n  /* two */\n  let x = a +\n    // three\n    b\n  // four\n}\n// five\n",
    );
    gives("func f(/*a*/x:u32/*b*/,y:u32)/*c*/{/*d*/}//e\n", "func f(/*a*/ x: u32 /*b*/, y: u32) /*c*/ { /*d*/ } //e\n");
    // the lines of one stay beside each other, with their blank ones
    stays("func f() {\n   /* one\n\n        two\n    three */\n  x\n}\n");
    // one that is not closed goes on to the end
    gives("def a=1 /* b\n  c=2\n\n ", "def a = 1 /* b\n  c=2\n");
}

// ------------------------------------------------------- any shape and size

/// What stands anywhere, cut anywhere: no token lost, no panic, and the
/// second time nothing changes.
#[test]
fn any_text_is_formatted() {
    let source = "#!x\nimport \"./a\" (\"b\" \"C\")\nfunc f(comptime T: type, x: []u8#(n + 1)) -> ?*T { // é\n  let (a, _b): P = x'41' /* c\n d */ - p.*[1..]\n  \"s\\q\" }) else elif [2]u8 & &x <<<= 'ab' 1e5 $ \\ ` \u{1F600}\n";
    let ends: Vec<usize> = source.char_indices().map(|(i, _)| i).collect();
    for &a in &ends {
        for &b in ends.iter().step_by(3) {
            for text in [format!("{}{}", &source[..a], &source[b..]), source[a.min(b)..b.max(a)].to_string()] {
                let once = format(&text);
                assert_eq!(kept(&text), kept(&once), "{text:?}");
                assert_eq!(format(&once), once, "{text:?}");
            }
        }
    }
}

/// Time grows as the source does, and the stack does not.
#[test]
fn large_sources_are_formatted_in_proportion() {
    let n = 100_000;
    let sources = [
        ("lines", "func f(a: u32) -> u32 {\n  return a+1 // one\n}\n\n".repeat(n / 4)),
        ("a long line", format!("def a = 1{}", "+ x".repeat(333_333))),
        ("lines that go on", format!("def a = 1{}", "\n+ x".repeat(n))),
        ("open brackets", "([{".repeat(n / 3)),
        ("open brackets on lines", "f(\n[\n{\n".repeat(n / 3)),
        ("closed brackets", format!("{}{}", "(\n".repeat(n), ")\n".repeat(n))),
        ("closers", "}\n)".repeat(n)),
        ("closers that skip", format!("{}{}", "(".repeat(n), "]".repeat(n))),
        ("open comments", "/* ".repeat(n)),
        ("comments", "/**/ // a\n".repeat(n)),
        ("open strings", "\" ' ".repeat(n)),
        ("bad escapes", "\"\\q\" ".repeat(n)),
        ("assertions", "func f() { assert -a }\n".repeat(n / 4)),
    ];
    for (what, source) in &sources {
        let start = Instant::now();
        let once = format(source);
        assert!(kept(source) == kept(&once), "{what}: a token or a comment is not kept");
        assert!(format(&once) == once, "{what}: another text the second time");
        // (what grows with the square of these takes minutes. An unoptimized
        // build takes 8 seconds for the slowest, and 27 on a machine that has
        // much else to do.)
        assert!(start.elapsed().as_secs() < 60, "{what}: {:?}", start.elapsed());
    }
}
