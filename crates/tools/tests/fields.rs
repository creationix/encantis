//! A literal of two fields holds what it is given, whichever of the two is
//! written first, and each part of it runs once: of every pair of types, with
//! parts that are constant and parts that are computed, in registers, in
//! memory, in another literal, in an array and in an enum, and in data.
//!
//! The checker and lowering have cases of their own for a literal that lies in
//! memory with an address in it, for a slice and for what is constant: a pair
//! that one of them takes for another shows here (#1031).

use encantis_tools::run::{bytes_of, run_tests};

/// A type, and values of it: what is written, and what holds of `_` then. `x`
/// is the `u8` 5 and `q` points to a 4.
type Values = (&'static str, &'static [(&'static str, &'static str)]);

const COMPUTED: &[Values] = &[
    ("*[1]u8", &[("&[x]", "_[0] == 5"), ("&[7:u8]", "_[0] == 7"), ("q", "_[0] == 4")]),
    (
        "[]u8",
        &[
            ("&[x, 1]", "_.len == 2 && (_[0] ?? 0) == 5"),
            ("\"ab\"", "_.len == 2 && (_[0] ?? 0) == 97"),
            ("((len: 1, ptr: q as [*]u8): []u8)", "_.len == 1 && (_[0] ?? 0) == 4"),
            ("((ptr: q as [*]u8, len: tick()): []u8)", "_.len == 2 && (_[0] ?? 0) == 4"),
            ("((len: tick(), ptr: q as [*]u8): []u8)", "_.len == 2 && (_[0] ?? 0) == 4"),
        ],
    ),
    (
        "[*]u8",
        &[
            ("((len: tick(), ptr: table): []u8).ptr", "_[1] == 8"),
            ("((ptr: table, len: tick()): []u8).ptr", "_[1] == 8"),
            ("((len: 2, ptr: table): []u8).ptr", "_[1] == 8"),
        ],
    ),
    ("?*[1]u8", &[("&[x]", "_ != none"), ("none", "_ == none")]),
    ("u8", &[("3", "_ == 3"), ("x", "_ == 5")]),
    ("u32", &[("3", "_ == 3"), ("tick()", "_ == 2")]),
    ("u64", &[("3", "_ == 3"), ("x", "_ == 5")]),
    ("bool", &[("true", "_"), ("x == 5", "_")]),
];

const CONSTANT: &[Values] = &[
    ("*[1]u8", &[("&[7:u8]", "_[0] == 7")]),
    (
        "[]u8",
        &[
            ("\"ab\"", "_.len == 2 && (_[0] ?? 0) == 97"),
            ("((len: 3, ptr: 8 as [*]u8): []u8)", "_.len == 3 && _.ptr as u32 == 8"),
            ("((ptr: table, len: 2): []u8)", "_.len == 2 && (_[1] ?? 0) == 8"),
            ("((len: 2, ptr: table): []u8)", "_.len == 2 && (_[1] ?? 0) == 8"),
        ],
    ),
    (
        "[*]u8",
        &[
            ("((len: 2, ptr: table): []u8).ptr", "_[1] == 8"),
            ("((ptr: table, len: (table as u32) & 3): []u8).ptr", "_[1] == 8"),
            ("((len: (table as u32) * 2 + 1, ptr: table): []u8).ptr", "_[1] == 8"),
            ("((len: min(table as u32, 5), ptr: table): []u8).ptr", "_[1] == 8"),
            ("((ptr: table, len: ((table as u32) / 4) as u16): []u8).ptr", "_[1] == 8"),
            // (a test build tests no cast of an address of data)
            ("((ptr: table, len: ((table as u32) as *u8) as u32): []u8).ptr", "_[1] == 8"),
        ],
    ),
    ("?*[1]u8", &[("none", "_ == none"), ("&[7:u8]", "_ != none")]),
    ("u8", &[("3", "_ == 3")]),
    ("u32", &[("3", "_ == 3")]),
    ("u64", &[("3", "_ == 3")]),
    ("bool", &[("true", "_")]),
];

const BEFORE: &str = "memory 1\ndata table = [7:u8, 8]\nglobal n: u32 = 0\nfunc tick() -> u32 { n += 1  return 2 }\n";

/// Each pair of values of the two types, by their names in both orders: what
/// is written, and what holds of `a` and of `b`.
fn pairs(a: &Values, b: &Values) -> Vec<(String, &'static str, &'static str)> {
    let mut out = Vec::new();
    for (a, holds_a) in a.1 {
        for (b, holds_b) in b.1 {
            out.push((format!("a: {a}, b: {b}"), *holds_a, *holds_b));
            out.push((format!("b: {b}, a: {a}"), *holds_a, *holds_b));
        }
    }
    out
}

fn computed(a: &Values, b: &Values) -> String {
    let mut out = format!("{BEFORE}type Q = (a: {}, b: {})\nenum E {{ Z, V(a: {}, b: {}) }}\n", a.0, b.0, a.0, b.0);
    for (i, (args, holds_a, holds_b)) in pairs(a, b).iter().enumerate() {
        let ticks = args.matches("tick()").count();
        let places = [
            ("Q", format!("Q({args})"), "r"),
            ("*Q", format!("&Q({args})"), "r"),
            ("*(Q, u8)", format!("&(Q({args}), 9)"), "r.0"),
            ("*[1]Q", format!("&[Q({args})]"), "r[0]"),
            ("*(E, u8)", format!("&(V({args}), 9)"), ""),
        ];
        for (at, (ty, literal, place)) in places.iter().enumerate() {
            let holds = match *place {
                "" => {
                    format!("(if let V(a, b) = r.0 {{ {} && {} }} else {{ false }})", holds_a.replace('_', "a"), holds_b.replace('_', "b"))
                }
                place => format!("{} && {}", holds_a.replace('_', &format!("{place}.a")), holds_b.replace('_', &format!("{place}.b"))),
            };
            out += &format!("func make{i}_{at}(x: u8, q: *[1]u8) -> {ty} => {literal}\n");
            out += &format!("test \"{i} {at}\" {{\n  let before = n  let r = make{i}_{at}(5, &[4:u8])\n");
            out += &format!("  assert {holds}  // {ty}\n  assert n == before + {ticks}\n}}\n");
        }
    }
    out
}

fn constant(a: &Values, b: &Values) -> String {
    let mut out = format!("{BEFORE}type Q = (a: {}, b: {})\n", a.0, b.0);
    for (i, (args, holds_a, holds_b)) in pairs(a, b).iter().enumerate() {
        let places = [
            ("*Q", format!("({args})"), "."),
            ("*(Q, u8)", format!("(Q({args}), 9)"), ".0."),
            ("*[2]Q", format!("[Q({args}), Q({args})]"), "[1]."),
        ];
        for (at, (ty, literal, place)) in places.iter().enumerate() {
            let field = |holds: &str, name: &str| holds.replace('_', &format!("d{i}_{at}{place}{name}"));
            out += &format!("data d{i}_{at}: {ty} = {literal}\n");
            out += &format!("test \"data {i} {at}\" {{ assert {} && {} }}\n", field(holds_a, "a"), field(holds_b, "b"));
        }
    }
    out
}

/// What is asked of a slice where the program is compiled, of one that is
/// written there as its address and its length: a view, a range, its length
/// as that of an array, an element that is known to be there.
#[test]
fn a_slice_of_two_parts_is_a_constant_in_either_order() {
    encantis_cli::with_stack(|| {
        for pair in ["(table, 3)", "(ptr: table, len: 3)", "(len: 3, ptr: table)"] {
            let slice = format!("({pair}: []u16)");
            let source = format!(
                "memory 1
data table = [7:u16, 8, 9]
global bytes: []u8 = {slice}.u8
global rest: []u16 = {slice}[1..]
data lie: *[2][]u16 = [{slice}[..2], {slice}[2..]]
data as_many: *[{slice}.len]u8 = [1, 2, 3]
func one() -> u16 => {slice}[1] ?? 0
func picked(i: u32) -> u16 => {slice}[i % 3] ?? 0
test \"globals\" {{ assert bytes.len == 6 && (bytes[2] ?? 0) == 8 && rest.len == 2 && (rest[1] ?? 0) == 9 }}
test \"data\" {{ assert lie[0].len == 2 && (lie[0][1] ?? 0) == 8 && lie[1].len == 1 && (lie[1][0] ?? 0) == 9 && as_many[2] == 3 }}
test \"elements\" {{ assert one() == 8 && picked(2) == 9 }}
"
            );
            let passed = bytes_of(&source, true, false).and_then(|bytes| run_tests(&bytes));
            assert_eq!(passed, Ok(3), "{pair}");
        }
    });
}

#[test]
fn a_literal_holds_what_it_is_given_in_any_order() {
    encantis_cli::with_stack(|| {
        let (mut ran, mut wrong) = (0, Vec::new());
        for (values, program) in [(COMPUTED, computed as fn(&Values, &Values) -> String), (CONSTANT, constant)] {
            for a in values {
                for b in values {
                    let source = program(a, b);
                    let tests = source.matches("\ntest ").count();
                    match bytes_of(&source, true, false).and_then(|bytes| run_tests(&bytes)) {
                        Ok(passed) if passed == tests => ran += tests,
                        Ok(passed) => wrong.push(format!("({}, {}): {passed} of {tests} tests ran", a.0, b.0)),
                        Err(why) => wrong.push(format!("({}, {}): {why}", a.0, b.0)),
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{} of the pairs of types:\n{}", wrong.len(), wrong.join("\n"));
        eprintln!("{ran} literals");
        assert!(ran > 4000, "{ran}");
    });
}

/// The address of a slice alone is laid out as a constant only where nothing
/// has to run for the length beside it, and a trap has to.
#[test]
fn a_length_that_traps_traps_where_its_address_alone_is_taken() {
    encantis_cli::with_stack(|| {
        for (length, trap) in [
            ("(1.0e10:f64) to u32", "RuntimeError: Integer overflow"),
            ("((n + 7) to f64 * 1.0e10) to u32", "RuntimeError: Integer overflow"),
            ("(table as u32) / n", "RuntimeError: Division by zero"),
            ("(table as u32) % n", "RuntimeError: Division by zero"),
            // (a test build tests a cast of what runs)
            ("(n as *u8) as u32", "a check of the test build"),
        ] {
            for slice in [format!("(ptr: table, len: {length})"), format!("(len: {length}, ptr: table)")] {
                let source =
                    format!("{BEFORE}func f() -> *[1][*]u8 => &[({slice}: []u8).ptr]\ntest \"t\" {{ let p = f()  assert p[0][1] == 8 }}\n");
                let ran = bytes_of(&source, true, false).map(|bytes| run_tests(&bytes));
                let why = ran.expect("it compiles").expect_err(&slice);
                assert!(why.contains(trap), "{slice}: {why}");
            }
        }
    });
}

/// An address that is worked out from data and comes to 0 is refused where
/// the program is compiled, in every build, also in a length that is left out.
#[test]
fn an_address_worked_out_to_0_is_refused_where_it_is_left_out() {
    encantis_cli::with_stack(|| {
        let length = "(((table as u32) - (table as u32)) as *u8) as u32";
        for slice in [format!("(ptr: table, len: {length})"), format!("(len: {length}, ptr: table)")] {
            let source = format!("{BEFORE}export func f() -> *[1][*]u8 => &[({slice}: []u8).ptr]\n");
            for tests in [true, false] {
                let refused = bytes_of(&source, tests, false).expect_err(&slice);
                assert!(refused.contains("to *u8: a plain pointer is never 0"), "{slice}: {refused}");
            }
        }
    });
}

/// Each part of a literal has the range of what it is given, by every way
/// that a literal comes to a variable, wherever it stands among parts that
/// are held in more numbers than what they are given: the one that has none
/// proves no index, and the one that has proves it still.
#[test]
fn a_part_has_the_range_of_what_it_is_given() {
    const WAYS: [(&str, &str); 7] = [
        ("let w: T = if c { A } else { B }", "w"),
        ("let w: T = if c { A } elif x > 9 { B } else { A }", "w"),
        ("let w: T = if c { A } else { if x > 9 { B } else { A } }", "w"),
        ("let w: [2]T = [A; 2]", "w[1]"),
        ("let w: [2]T = [A, if c { A } else { B }]", "w[1]"),
        ("let w: (n: u32, t: T, m: u32) = (x, if c { A } else { B }, x)", "w.t"),
        ("let w: (n: u32, t: [2]T) = (t: [if c { A } else { B }; 2], n: x)", "w.t[0]"),
    ];
    // What a part is, and what two literals give it
    const PARTS: [(&str, &str, &str); 8] = [
        ("[0]u32", "empty", "[]"),
        ("[]u8", "four", "\"ab\""),
        ("?[]u8", "four", "none"),
        ("?[]u8", "maybe", "four"),
        ("E", "Nil", "One(x)"),
        ("u64", "b", "7"),
        ("(s: []u8, k: u32)", "(four, x)", "(k: x, s: four)"),
        ("[2][]u8", "[four, four]", "[\"ab\", \"cd\"]"),
    ];
    encantis_cli::with_stack(|| {
        let mut wrong = Vec::new();
        for (ty, a, b) in PARTS {
            for (way, place) in WAYS {
                let a = [format!("({a}, x, x & 3)"), format!("(low: x & 3, part: {a}, at: x)")];
                let b = [format!("({b}, x, x & 1)"), format!("(at: x, low: x & 1, part: {b})")];
                for (a, b) in a.iter().flat_map(|a| b.iter().map(move |b| (a, b))) {
                    let given = way.replace('A', a).replace('B', b);
                    let program = |part: &str| {
                        format!(
                            "type T = (part: {ty}, at: u32, low: u32)\nenum E {{ Nil, One(n: u32) }}\ndata four: *[4]u8 = [1, 2, 3, 4]\n\
                             func f(x: u32, b: u8, c: bool, maybe: ?*[4]u8, empty: [0]u32) -> u8 {{\n  {given}\n  return four[{place}.{part}]\n}}\n\
                             test \"t\" {{ assert f(7, 1, true, none, []) == 4 }}\n"
                        )
                    };
                    match bytes_of(&program("low"), true, false).and_then(|bytes| run_tests(&bytes)) {
                        Ok(1) => {}
                        other => wrong.push(format!("{ty}: {given}: the part below 4 gives {other:?}")),
                    }
                    match bytes_of(&program("at"), true, false) {
                        Err(why) if why.contains("runtime index on *[4]u8 requires") => {}
                        other => wrong.push(format!("{ty}: {given}: the other part gives {:?}", other.map(|_| "a module"))),
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
    });
}

/// So has each part of what a `??` gives, the larger range of its two sides,
/// where the fallback's numbers are of another type than those in memory:
/// beside a part that is held in no register, in several, or in fewer.
#[test]
fn a_part_of_a_value_or_its_fallback_has_the_larger_range() {
    const PARTS: [(&str, &str); 12] = [
        ("[0]u32", "empty"),
        ("[0](u32, u8)", "[]"),
        ("[2][0]u32", "[empty; 2]"),
        ("(z: [0]u32, n: u32#9)", "(empty, p)"),
        ("()", "()"),
        ("[]u8", "four"),
        ("?[]u8", "none"),
        ("E", "One(x)"),
        ("u64", "b"),
        ("[2]u32#9", "[p, p]"),
        ("[2](u32#3, u32)", "[(p, x); 2]"),
        ("[2](s: []u8, n: u32#3)", "[(four, p); 2]"),
    ];
    encantis_cli::with_stack(|| {
        let mut wrong = Vec::new();
        for (ty, part) in PARTS {
            for element in [format!("(part: {ty}, at: u32#16, low: u32#4)"), "T".to_string()] {
                for other in [format!("({part}, p, p)"), format!("(low: p, part: {part}, at: p)")] {
                    let program = |index: &str| {
                        format!(
                            "type T = (part: {ty}, at: u32#16, low: u32#4)\nenum E {{ Nil, One(n: u32) }}\ndata four: *[4]u8 = [1, 2, 3, 4]\n\
                             func f(rows: []{element}, i: u32, p: u64#2, x: u32, b: u8, empty: [0]u32) -> u8 {{\n  let w = rows[i] ?? {other}\n  \
                             return four[w.{index}]\n}}\ntest \"t\" {{ assert f(&[], 3, 1, 7, 1, []) == 2 }}\n"
                        )
                    };
                    match bytes_of(&program("low"), true, false).and_then(|bytes| run_tests(&bytes)) {
                        Ok(1) => {}
                        found => wrong.push(format!("{element} ?? {other}: the part below 4 gives {found:?}")),
                    }
                    match bytes_of(&program("at"), true, false) {
                        Err(why) if why.contains("index type u32#16 may exceed *[4]u8") => {}
                        found => wrong.push(format!("{element} ?? {other}: the other part gives {:?}", found.map(|_| "a module"))),
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
    });
}
