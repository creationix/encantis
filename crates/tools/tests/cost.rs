//! What checking a program costs grows with what is written in it: each step
//! of a chain uses the step before it twice, and may not cost twice as much.
//! What is kept of a value, or walked for a question about it, would double
//! at each step if it were kept or walked once for each use.
//!
//! Every operator, cast, builtin and kind of type has a chain, as the lists
//! here are also matches that the compiler checks. Each is checked in the look
//! at a generic's declaration, and with an instance of it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use encantis_core::diag::Severity;
use encantis_core::sema::hir::Builtin;
use encantis_core::syntax::ast::{BinOp, Conversion, UnOp};
use encantis_core::{compile, Options};

// ------------------------------------------------------------- what it costs

/// The system's allocator, which counts what each thread asks of it.
struct Counted;

thread_local! {
    static TAKEN: Cell<u64> = const { Cell::new(0) };
    static HELD: Cell<i64> = const { Cell::new(0) };
    static MOST: Cell<i64> = const { Cell::new(0) };
}

fn count(bytes: i64) {
    HELD.set(HELD.get() + bytes);
    MOST.set(MOST.get().max(HELD.get()));
    TAKEN.set(TAKEN.get() + bytes.max(0) as u64);
}

// SAFETY: the system's allocator does all of it. The counts are numbers of
// the thread, which nothing has to be allocated or dropped for.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(layout.size() as i64);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        count(-(layout.size() as i64));
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static COUNTED: Counted = Counted;

#[derive(Clone, Debug)]
struct Cost {
    time: Duration,
    /// All the bytes that were asked for
    taken: u64,
    /// The most that were held at once
    most: i64,
    said: Option<String>,
}

fn cost(source: &str) -> Cost {
    let (taken, held) = (TAKEN.get(), HELD.get());
    MOST.set(held);
    let began = Instant::now();
    let compiled = compile(source, Options::default());
    let time = began.elapsed();
    let error = compiled.diagnostics.iter().find(|d| d.severity != Severity::Warning);
    Cost { time, taken: TAKEN.get() - taken, most: MOST.get() - held, said: error.map(|d| d.message.clone()) }
}

const FEW: usize = 8;
const MORE: usize = 16;
const MANY: usize = 40;

/// What becomes of a program.
#[derive(Clone, Copy)]
enum Becomes {
    Accepted,
    /// Refused where it has many steps, with an error that has this in it
    Refused(&'static str),
}

/// A program by how many steps the chain in it has.
struct Program {
    name: String,
    chain: Box<dyn Fn(usize) -> String + Send>,
    becomes: Becomes,
}

/// What is wrong with what a chain costs. The short ones are tried first: a
/// chain that doubles is seen there, before it takes all the memory there is.
fn problem(Program { chain, becomes, .. }: &Program) -> Option<String> {
    let none = cost(&chain(0));
    let mut before: Option<(usize, f64)> = None;
    for steps in [FEW, MORE, MANY] {
        let now = cost(&chain(steps));
        match (&now.said, becomes) {
            (None, Becomes::Accepted) => {}
            (Some(said), Becomes::Refused(part)) if said.contains(part) => {}
            (None, Becomes::Refused(_)) if steps < MANY => {}
            (said, _) => return Some(format!("{steps} steps: {said:?}")),
        }
        if now.time > Duration::from_secs(1) || now.most > 64 << 20 {
            return Some(format!("{steps} steps took {:?} and {} bytes", now.time, now.most));
        }
        // What one step takes, which is the same for each but for what is
        // asked of all those before it
        let each = now.taken.saturating_sub(none.taken) as f64 / steps as f64;
        if let Some((fewer, before)) = before.filter(|_| now.said.is_none()) {
            if each > 4096.0 && each > before * steps as f64 / fewer as f64 {
                return Some(format!("a step takes {before:.0} bytes of {fewer}, and {each:.0} of {steps}"));
            }
        }
        before = Some((steps, each));
    }
    None
}

/// Tries each of these programs on a thread of its own, which is left behind
/// where one does not end.
fn try_all(programs: Vec<Program>) {
    let count = programs.len();
    let (says, said) = mpsc::channel();
    let tries = move || {
        for program in programs {
            let _ = says.send((program.name.clone(), None));
            if let Some(problem) = problem(&program) {
                let _ = says.send((format!("{}: {problem}\n{}", program.name, (program.chain)(2)), Some(())));
            }
        }
    };
    std::thread::Builder::new().stack_size(64 << 20).spawn(tries).expect("a thread");
    let (mut last, mut wrong, mut tried) = (String::new(), Vec::new(), 0);
    loop {
        match said.recv_timeout(Duration::from_secs(60)) {
            Ok((name, None)) => (last, tried) = (name, tried + 1),
            Ok((problem, Some(()))) => wrong.push(problem),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                wrong.push(format!("{last}: does not end"));
                break;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    assert!(wrong.is_empty(), "{} of {count} chains:\n{}", wrong.len(), wrong[..wrong.len().min(40)].join("\n"));
    assert_eq!(tried, count);
}

// ----------------------------------------------------------- what the steps are

/// A step, in which `$` is the step before it and `E` its type, and the types
/// it is made in: `u` `u32`, `i` `i32`, `l` `u64`, `b` `u8`, `f` `f64`, `o`
/// `bool`, `T` a type parameter of integers, `F` one of floats, `s` a slice.
type Step = (&'static str, &'static str);

const INTEGERS: &str = "uilbT";
const NUMBERS: &str = "uilbfTF";

/// A list that has something for each variant: one that is left out is an
/// error of the match.
macro_rules! each {
    ($all:ident, $of:ident { $($variant:ident => $steps:expr),* $(,)? }) => {
        fn $all() -> Vec<(String, Vec<Step>)> {
            fn _all(of: $of) {
                match of {
                    $($of::$variant => {})*
                }
            }
            vec![$((format!("{}::{}", stringify!($of), stringify!($variant)), Vec::<Step>::from($steps))),*]
        }
    };
}

each!(operators, BinOp {
    Add => [("$ + $", NUMBERS)],
    Sub => [("$ - $", NUMBERS)],
    Mul => [("$ * $", NUMBERS)],
    Div => [("$ / $", NUMBERS)],
    Rem => [("$ % $", INTEGERS)],
    BitAnd => [("$ & $", "uilbTo")],
    BitOr => [("$ | $", "uilbTo")],
    BitXor => [("$ ^ $", "uilbTo"), ("$ ^ ($ >> 1)", INTEGERS)],
    Shl => [("$ << $", INTEGERS)],
    Shr => [("$ >> $", INTEGERS)],
    Rotl => [("$ <<< $", INTEGERS)],
    Rotr => [("$ >>> $", INTEGERS)],
    Eq => [("if $ == $ { $ } else { x }", "uilbfTFo")],
    Ne => [("if $ != $ { $ } else { x }", "uilbfTFo")],
    Lt => [("if $ < $ { $ } else { x }", NUMBERS)],
    Le => [("if $ <= $ { $ } else { x }", NUMBERS)],
    Gt => [("if $ > $ { $ } else { x }", NUMBERS)],
    Ge => [("if $ >= $ { $ } else { x }", NUMBERS)],
    And => [("$ && $", "o"), ("if $ < x && $ > x { $ } else { x }", NUMBERS)],
    Or => [("$ || $", "o"), ("if $ < x || $ > x { $ } else { x }", NUMBERS)],
    Coalesce => [("(xs[0] ?? $) + $", NUMBERS), ("xs[$ + $] ?? $", "u"), ("$[1..] ?? $", "s")],
});

each!(signs, UnOp {
    Neg => [("-$ + $", "ifTF")],
    Complement => [("~$ + $", INTEGERS)],
    Not => [("!$ | $", "o")],
    Ref => [("(&[$, $])[1]", "uilbfo")],
    // (a cell is declared by `data`, of constants)
    Mut => [],
});

each!(casts, Conversion {
    As => [("(($ as u8) as E) + (($ as u16) as E)", "uib")],
    To => [
        ("(($ to u8) to E) + (($ to u16) to E)", "lTf"),
        ("(($ to f32) to E) + (($ to f32) to E)", "fF"),
        ("(($ to f64) to E) + $", "uib"),
    ],
    Asbits => [("($ asbits f32) asbits E", "ui"), ("(($ asbits u64) + ($ asbits u64)) asbits E", "f")],
    Within => [("(($ within i32) to E) + $", "f")],
});

each!(builtins, Builtin {
    Sqrt => [("sqrt($) + $", "fF")],
    Ceil => [("ceil($) + $", "fF")],
    Floor => [("floor($) + $", "fF")],
    Trunc => [("trunc($) + $", "fF")],
    Nearest => [("nearest($) + $", "fF")],
    Copysign => [("copysign($, $)", "fF")],
    Abs => [("abs($) + $", "ifTF")],
    Min => [("min($, $)", NUMBERS)],
    Max => [("max($, $)", NUMBERS)],
    Clz => [("(clz($) as E) + $", INTEGERS)],
    Ctz => [("(ctz($) as E) + $", INTEGERS)],
    Popcnt => [("(popcnt($) as E) + $", INTEGERS)],
    MulHi => [("mul_hi($, $)", "l")],
    CstrLen => [("cstr_len(z) + $ + $", "u")],
    Cstr => [("cstr(z).len + $ + $", "u")],
    View => [("view(u8, $)", "s")],
});

/// What is no operator: an index, a range, a part, a call.
fn others() -> Vec<(String, Vec<Step>)> {
    let named = |name: &str, steps: &[Step]| (name.to_string(), steps.to_vec());
    vec![
        named("an index", &[("(xs[$ % 4] ?? $) + $", "u"), ("[$, $, x][0]", "uilbfoTF")]),
        named("a range", &[("$[$.len / 2..] ?? $", "s"), ("(xs[$..] ?? xs).len + $", "u")]),
        named("a part", &[("($, $).0", "uilbfoTF"), ("(a: $, b: $).b", "uilbfoTF")]),
        named("a call", &[("h($, $)", "u")]),
        named("a repeat", &[("[$; 3][2]", "uilbfoTF")]),
    ]
}

fn all_steps() -> Vec<(String, Vec<Step>)> {
    [operators(), signs(), casts(), builtins(), others()].concat()
}

/// A function with a chain in it.
struct Function {
    name: &'static str,
    /// The types of the steps it is for
    class: char,
    comptime: &'static str,
    /// What an instance is given
    given: &'static str,
    elem: &'static str,
    /// What the first step is, in the order in which less is known of it: a
    /// number that each instance has otherwise, one that runs, and one of both
    starts: &'static [&'static str],
}

const FUNCTIONS: [Function; 13] = [
    Function { name: "u32", class: 'u', comptime: "comptime n: u32, ", given: "3, ", elem: "u32", starts: &["n", "x", "x * n"] },
    Function { name: "i32", class: 'i', comptime: "comptime n: i32, ", given: "3, ", elem: "i32", starts: &["n", "x", "x * n"] },
    Function { name: "u64", class: 'l', comptime: "comptime n: u64, ", given: "3, ", elem: "u64", starts: &["n", "x", "x * n"] },
    Function { name: "u8", class: 'b', comptime: "comptime n: u8, ", given: "3, ", elem: "u8", starts: &["n", "x", "x * n"] },
    Function {
        name: "f64",
        class: 'f',
        comptime: "comptime n: u32, ",
        given: "3, ",
        elem: "f64",
        starts: &["n to f64", "x", "x * (n to f64)"],
    },
    Function { name: "bool", class: 'o', comptime: "comptime n: u32, ", given: "3, ", elem: "bool", starts: &["n > 3", "x"] },
    Function { name: "slice", class: 's', comptime: "comptime n: u32, ", given: "3, ", elem: "[]u8", starts: &["x", "x[n..] ?? x"] },
    Function { name: "T: int", class: 'T', comptime: "comptime T: int, ", given: "u32, ", elem: "T", starts: &["5:T", "x", "300 as T"] },
    Function { name: "T: float", class: 'F', comptime: "comptime T: float, ", given: "f32, ", elem: "T", starts: &["5.0:T", "x"] },
    Function {
        name: "sizeof(T)",
        class: 'u',
        comptime: "comptime T: type, ",
        given: "u64, ",
        elem: "u32",
        starts: &["sizeof(T)", "x * sizeof(T)"],
    },
    Function {
        name: "n and T",
        class: 'T',
        comptime: "comptime n: u32, comptime T: int, ",
        given: "3, i64, ",
        elem: "T",
        starts: &["n as T", "x * (n as T)"],
    },
    Function { name: "no generic", class: 'u', comptime: "", given: "", elem: "u32", starts: &["x"] },
    Function { name: "no generic, f64", class: 'f', comptime: "", given: "", elem: "f64", starts: &["x"] },
];

/// How a chain stands in its function.
#[derive(Clone, Copy, Debug)]
enum Style {
    /// Each step a variable of its own
    Lets,
    /// One variable, which each step writes
    Assigned,
    /// The same in a loop
    InLoop,
    /// Each step in a branch of an `if`
    Branches,
    /// In a nested function, which captures what the first step is made of
    Nested,
    /// Each step is asked of, as an index and as a range
    Asked,
}

const STYLES: [Style; 6] = [Style::Lets, Style::Assigned, Style::InLoop, Style::Branches, Style::Nested, Style::Asked];

fn function(of: &Function, start: &str, style: Style, step: &str, steps: usize, instance: bool) -> String {
    let (elem, comptime) = (of.elem, of.comptime);
    let list = if of.class == 's' { "u32" } else { elem };
    let step = step.replace('E', elem);
    let made = |before: &str| step.replace('$', before);
    let mut body = String::new();
    match style {
        Style::Assigned | Style::InLoop => {
            let (open, close) = if let Style::InLoop = style { ("  for _ in 4 {\n", "  }\n") } else { ("", "") };
            body += &format!("  let a: {elem} = {start}\n{open}");
            (0..steps).for_each(|_| body += &format!("    a = {}\n", made("a")));
            body += &format!("{close}  return a\n");
        }
        Style::Nested => {
            body += &format!("  func inner(y: {elem}) -> {elem} {{\n    let a0: {elem} = {start}\n");
            (1..=steps).for_each(|i| body += &format!("    let a{i}: {elem} = {}\n", made(&format!("a{}", i - 1))));
            body += &format!("    return a{steps}\n  }}\n  return inner(x)\n");
        }
        _ => {
            body += &format!("  let a0: {elem} = {start}\n  let r: u32 = 0\n");
            for i in 1..=steps {
                let value = made(&format!("a{}", i - 1));
                match style {
                    Style::Branches => body += &format!("  let a{i}: {elem} = if c {{ {value} }} else {{ a{} }}\n", i - 1),
                    _ => body += &format!("  let a{i}: {elem} = {value}\n"),
                }
                if let Style::Asked = style {
                    let index = if of.class == 's' { format!("a{i}.len") } else { format!("a{i}") };
                    body +=
                        &format!("  if {index} < ws.len {{ r += ws[{index}] }}\n  if let w = ws[{index}..{index} + 4] {{ r += w.len }}\n");
                }
            }
            body += &format!("  return a{steps}\n");
        }
    }
    let mut source = format!(
        "export memory 1\nfunc h(a: u32, b: u32) -> u32 => a ^ b\n\
         func f({comptime}x: {elem}, xs: []{list}, ws: []u32, z: *[!]u8, c: bool) -> {elem} {{\n{body}}}\n"
    );
    if instance {
        let given = of.given;
        source += &format!(
            "export func g(x: {elem}, xs: []{list}, ws: []u32, z: *[!]u8, c: bool) -> {elem} => f({given}x, xs, ws, z, c)\n",
            elem = if elem == "T" { given.trim_end_matches(", ").rsplit(", ").next().unwrap_or("") } else { elem },
            list = if list == "T" { given.trim_end_matches(", ").rsplit(", ").next().unwrap_or("") } else { list },
        );
    }
    source
}

#[test]
fn a_chain_of_values_costs_what_its_steps_do() {
    let mut programs = Vec::new();
    for (name, steps) in all_steps() {
        for (step, classes) in steps {
            for of in FUNCTIONS.iter().filter(|of| classes.contains(of.class)) {
                for &start in of.starts {
                    for style in STYLES {
                        if matches!(style, Style::Asked) && !(of.elem == "u32" || of.class == 's') {
                            continue;
                        }
                        for instance in [false, true] {
                            let chain = move |steps: usize| function(of, start, style, step, steps, instance);
                            let name = format!("{name} {step}, {} from {start}, {style:?}, instance {instance}", of.name);
                            programs.push(Program { name, chain: Box::new(chain), becomes: Becomes::Accepted });
                        }
                    }
                }
            }
        }
    }
    try_all(programs);
}

// ------------------------------------------------------------------ the types

/// What a step that is a constant is written with, in a generic of `n`, `T` of
/// integers and `F` of floats: by its class, the step before it, the type of
/// the step, and how its number is made a `u32`.
const CONSTANTS: [(char, &str, &str, &str); 10] = [
    ('u', "n", "u32", "#"),
    ('b', "(n to u8)", "u8", "(#) as u32"),
    ('i', "(n as i32)", "i32", "(#) as u32"),
    ('l', "(n as u64)", "u64", "(#) to u32"),
    ('f', "(n to f64)", "f64", "(#) to u32"),
    ('f', "((n to f64) * 1.5)", "f64", "(#) to u32"),
    ('T', "(n as T)", "T", "(#) to u32"),
    ('T', "(300 as T)", "T", "(#) to u32"),
    ('T', "(5:T)", "T", "(#) to u32"),
    ('F', "(n to F)", "F", "(#) to u32"),
];

/// What a generic type may be given for a number: every step that no program
/// has to run for. `instance`: what is also a number in the one that is made.
fn constants(instance: bool) -> Vec<String> {
    let runs = |name: &str, step: &str| {
        let compares = ["Eq", "Ne", "Lt", "Le", "Gt", "Ge", "And", "Or", "Coalesce", "Rotl", "Rotr"].map(|op| format!("BinOp::{op}"));
        let computed = ["Sqrt", "Ceil", "Floor", "Trunc", "Nearest", "Clz", "Ctz", "Popcnt", "MulHi", "CstrLen", "Cstr"];
        compares.contains(&name.to_string())
            || computed.iter().any(|builtin| name == format!("Builtin::{builtin}"))
            || ["UnOp::Ref", "an index", "a range", "a call", "a repeat"].contains(&name)
            || step.contains('x')
    };
    let mut all = vec!["sizeof(T) + sizeof(T)".to_string(), "sizeof((T, [n]u8)) % 9 + n".to_string()];
    for (name, steps) in all_steps() {
        for (step, classes) in steps.iter().filter(|(step, _)| !runs(&name, step)) {
            for (_, before, elem, number) in CONSTANTS.iter().filter(|(class, ..)| classes.contains(*class)) {
                // (more than its type holds, or a shift by more than it has bits)
                let wrong = (before.contains("300") && (step.contains("<<") || step.contains(">>"))) || step.contains("asbits u64");
                let number = number.replace('#', &step.replace('E', elem).replace('$', before));
                match instance {
                    // (each is given 1, whatever the number is)
                    true if !wrong => all.push(format!("({number}) * 0 + 1")),
                    true => {}
                    false => all.push(number),
                }
            }
        }
    }
    all
}

/// Each generic type applies the one before it to a number computed from its
/// own. That is the same number each time it is asked for: the type around it
/// is resolved again once it has the one before it, and would not find it.
#[test]
fn a_chain_of_types_given_numbers_costs_what_its_steps_do() {
    let mut programs = Vec::new();
    for instance in [false, true] {
        for number in constants(instance) {
            let name = format!("{number}, instance {instance}");
            let chain = move |steps: usize| {
                let params = "comptime n: u32, comptime T: int, comptime F: float";
                let mut source = format!("func A0({params}) -> type => (v: *[n]T, w: F)\n");
                for i in 1..=steps {
                    let before = format!("A{}({number}, T, F)", i - 1);
                    source += &format!("func A{i}({params}) -> type => (a: *{before}, v: *[{number}]u8)\n");
                }
                source += &format!("func f({params}, p: *A{steps}(n, T, F)) -> *A{steps}(n, T, F) => p\n");
                if instance {
                    let given = format!("*A{steps}(1, i64, f32)");
                    source += &format!("export func g(p: {given}) -> {given} => f(1, i64, f32, p)\n");
                }
                source
            };
            programs.push(Program { name, chain: Box::new(chain), becomes: Becomes::Accepted });
        }
    }
    try_all(programs);
}

/// What a type may have of another, for each kind of type, and what becomes of
/// a chain in which each type has the one before it twice. (A type has at most
/// 65536 parts, written out in full.)
fn kinds() -> Vec<(&'static str, Becomes)> {
    use encantis_core::syntax::ast::TypeKind;
    // (a kind that is left out is an error here)
    fn _all(kind: &TypeKind) {
        match kind {
            TypeKind::Prim { .. } | TypeKind::Named(_) | TypeKind::Apply { .. } | TypeKind::Optional(_) => {}
            TypeKind::Pointer { .. } | TypeKind::ManyPointer { .. } | TypeKind::Slice { .. } => {}
            TypeKind::Array { .. } | TypeKind::Composite(_) | TypeKind::Func { .. } => {}
        }
    }
    let too_large = Becomes::Refused("is too large");
    vec![
        ("u32#(sizeof($))", Becomes::Accepted),
        ("*[sizeof($)]u8", Becomes::Accepted),
        ("$", too_large),
        ("*$", too_large),
        ("?*mut $", too_large),
        ("[*]$", too_large),
        ("[]$", too_large),
        ("*[2]$", too_large),
        ("*(x: $)", too_large),
        ("*Same($)", too_large),
        ("($) -> u8", too_large),
        ("() -> $", too_large),
    ]
}

/// The same of types that are made of types, and of two such chains that are
/// one type though they have other names.
#[test]
fn a_chain_of_types_made_of_types_costs_what_its_steps_do() {
    let mut programs = Vec::new();
    for (kind, twice) in kinds() {
        for (times, becomes) in [(1, Becomes::Accepted), (2, twice)] {
            for instance in [false, true] {
                let chain = move |steps: usize| {
                    let mut source = "func Same(comptime T: type) -> type => T\n".to_string();
                    for name in ["A", "B"] {
                        source += &format!("func {name}0(comptime T: eq) -> type => (v: u32, w: *T)\n");
                        for i in 1..=steps {
                            let held = kind.replace('$', &format!("{name}{}(T)", i - 1));
                            let held = if times == 1 { format!("a: {held}") } else { format!("a: {held}, b: {held}") };
                            source += &format!("func {name}{i}(comptime T: eq) -> type => ({held})\n");
                        }
                    }
                    source += &format!("func f(comptime T: eq, p: *A{steps}(T)) -> *B{steps}(T) => p\n");
                    if instance {
                        source += &format!("export func g(p: *A{steps}(u8)) -> *B{steps}(u8) => f(u8, p)\n");
                    }
                    source
                };
                programs.push(Program { name: format!("{times} times {kind}, instance {instance}"), chain: Box::new(chain), becomes });
            }
        }
    }
    try_all(programs);
}

/// Each function calls the one before it twice, for a number or a type that is
/// computed from its own: there is one instance for each.
#[test]
fn a_chain_of_generic_calls_costs_what_its_steps_do() {
    let mut programs: Vec<Program> = Vec::new();
    let mut add =
        |name: String, becomes: Becomes, chain: Box<dyn Fn(usize) -> String + Send>| programs.push(Program { name, chain, becomes });
    for instance in [false, true] {
        for number in constants(instance) {
            let chain = move |steps: usize| {
                let params = "comptime n: u32, comptime T: int, comptime F: float, x: u32";
                let mut source = format!("func f0({params}) -> u32 => x + n\n");
                for i in 1..=steps {
                    let before = format!("f{}({number}, T, F, x)", i - 1);
                    source += &format!("func f{i}({params}) -> u32 => {before} + {before}\n");
                }
                source + &if instance { format!("export func g(x: u32) -> u32 => f{steps}(1, i64, f32, x)\n") } else { String::new() }
            };
            add(format!("{}, instance {instance}", chain(1).lines().nth(1).unwrap_or_default()), Becomes::Accepted, Box::new(chain));
        }
    }
    for (found, arg, becomes) in [
        ("T", "x", Becomes::Accepted),
        ("T", "min(x, x)", Becomes::Accepted),
        ("T", "[x, x]", Becomes::Refused("more than the 1000 a wasm function takes")),
        ("T", "(x, x)", Becomes::Refused("type arguments grow without end")),
    ] {
        let class = if arg.contains("min") { "int" } else { "type" };
        for instance in [false, true] {
            let chain = move |steps: usize| {
                let mut source = format!("func f0(comptime {found}: {class}, x: T) -> u32 => 1\n");
                for i in 1..=steps {
                    let before = format!("f{}({arg})", i - 1);
                    source += &format!("func f{i}(comptime {found}: {class}, x: T) -> u32 => {before} + {before}\n");
                }
                source + &if instance { format!("export func g(x: u32) -> u32 => f{steps}(x)\n") } else { String::new() }
            };
            add(format!("found in {arg}, instance {instance}"), if instance { becomes } else { Becomes::Accepted }, Box::new(chain));
        }
    }
    try_all(programs);
}

/// A generic type that names itself in a place where a type is written, with a
/// number that it is given or a function: in the type of a parameter, a bound,
/// a length, an argument, and the parts that these are computed from.
const PLACES: [(&str, Becomes); 24] = [
    ("func @(comptime n: u32#(sizeof($(1)))) -> type => (v: u32)", Becomes::Refused("the type of its parameter 'n' applies it")),
    ("func @(comptime n: u32#((1, sizeof($(1))).1)) -> type => (v: u32)", Becomes::Refused("the type of its parameter 'n' applies it")),
    (
        "func @(comptime n: u32#(min(sizeof($(1)), 9) + 1)) -> type => (v: u32)",
        Becomes::Refused("the type of its parameter 'n' applies it"),
    ),
    ("func @(comptime n: u32#(1 as u32#(sizeof($(1))))) -> type => (v: u32)", Becomes::Refused("the type of its parameter 'n' applies it")),
    ("func @(comptime n: u32#(1:u32#(sizeof($(1))))) -> type => (v: u32)", Becomes::Refused("the type of its parameter 'n' applies it")),
    ("func @(comptime n: u32#(sizeof(*$(1)))) -> type => (v: u32)", Becomes::Refused("the type of its parameter 'n' applies it")),
    (
        "func @(comptime n: u32, comptime h: (*$(1, one)) -> u32) -> type => (v: u32)",
        Becomes::Refused("the type of its parameter 'h' applies it"),
    ),
    ("func @(comptime n: u32) -> type => (v: u32#(sizeof($(1))))", Becomes::Refused("cannot compute size")),
    ("func @(comptime n: u32) -> type => (v: [sizeof($(1))]u8)", Becomes::Refused("cannot compute size")),
    ("func @(comptime n: u32) -> type => (v: *[sizeof($(1))]u8)", Becomes::Refused("cannot compute size")),
    ("func @(comptime n: u32) -> type => (v: *Row(sizeof($(1))))", Becomes::Refused("cannot compute size")),
    ("func @(comptime n: u32) -> type => (v: *$(sizeof($(1))))", Becomes::Refused("cannot compute size")),
    ("func @(comptime n: u32) -> type => (v: *[(sizeof($(1)), 4).1]u8)", Becomes::Refused("cannot compute size")),
    ("func @(comptime n: u32) -> type => (v: *[min(sizeof($(1)), 4)]u8)", Becomes::Refused("cannot compute size")),
    ("func @(comptime n: u32) -> type => (v: *[1 as u32#(sizeof($(1)))]u8)", Becomes::Refused("cannot compute size")),
    ("func @(comptime n: u32) -> type => (v: *[1:u32#(sizeof($(1)))]u8)", Becomes::Refused("cannot compute size")),
    ("func @(comptime n: u32) -> type => brand u32#(sizeof($(1)))", Becomes::Refused("cannot compute size")),
    ("func @(comptime n: u32) -> type => brand $(1)", Becomes::Refused("contains itself")),
    ("func @(comptime n: u32) -> type => $(1)", Becomes::Refused("contains itself")),
    ("func @(comptime n: u32) -> type => (v: $(1))", Becomes::Refused("contains itself")),
    ("func @(comptime n: u32) -> type => (v: [2]$(1))", Becomes::Refused("contains itself")),
    ("func @(comptime n: u32) -> type => (v: *$(n + 1))", Becomes::Refused("nested more than")),
    ("func @(comptime n: u32) -> type => (v: *$(1), w: []$(1), x: ?[*]$(1))", Becomes::Accepted),
    ("func @(comptime n: u32) -> type => (v: ($(1)) -> $(1))", Becomes::Accepted),
];

/// A type that comes back to itself is one behind an address, or one error:
/// by itself, through another, and through two.
#[test]
fn a_generic_type_that_names_itself_comes_to_an_end() {
    let mut programs = Vec::new();
    for (place, becomes) in PLACES {
        for through in 1..=3 {
            for of in ["1", "n"] {
                let names = &["Box", "Jar", "Tub"][..through];
                let mut source = "func Row(comptime n: u32) -> type => (v: [n]u8)\nfunc one(x: *u8) -> u32 => 1\n".to_string();
                for (i, name) in names.iter().enumerate() {
                    source += &format!("{}\n", place.replace('@', name).replace('$', names[(i + 1) % through]));
                }
                let given = if place.contains("comptime h") { format!("{of}, one") } else { of.to_string() };
                source += &format!("func f(comptime n: u32, p: *Box({given})) -> u32 => 1\n");
                // (in the look at a declaration that is any number)
                let becomes = if of == "n" && place.contains("n + 1") { Becomes::Accepted } else { becomes };
                programs.push(Program {
                    name: format!("{place} through {through}, {of}"),
                    chain: Box::new(move |_| source.clone()),
                    becomes,
                });
            }
        }
    }
    try_all(programs);
}

// ------------------------------------------------------------- what is long

/// A hundred million elements written as a repeat, each time where something
/// is asked of them: whether they are constants, how many, which one. That is
/// one element and a number, and none of them is written out to answer. (Data
/// of zeros is no bytes.)
const LONG: [(&str, &str); 12] = [
    ("a data", "data d = (a: $)"),
    ("a part taken of a tuple, in a data", "data d = (a: ($, true).0)"),
    ("one in it again", "data d = (a: (($, 0), true).0)"),
    ("one given a type", "type S = (v: [100000000]u8, b: bool)\ndata d = (a: (($, true): S).v)"),
    ("one in a variant", "enum E { A(v: [100000000]u8), B }\ndata d = (a: (A($), true).0)"),
    ("one in a cell", "data d = (p: &[($, true).0], n: 0:u8)"),
    ("the part beside it, in a data", "data d = (a: ($, 1:u8).1)"),
    ("the part beside it, in a global", "global g = ($, 1:u8).1"),
    ("its length, in a def", "def d = $.len"),
    ("its length, in a global", "global g = $.len"),
    ("the length of a part", "global g = ($, 1:u8).0.len"),
    ("the length of a type", "type S = (v: [($, 1:u8).0.len]u8)\nglobal g = sizeof(S)"),
];

#[test]
fn what_is_asked_of_a_long_repeat_writes_none_of_it_out() {
    let costs = LONG.map(|(name, source)| (name, cost(&source.replace('$', "[0:u8; 100000000]"))));
    let (most, long) = (1 << 20, Duration::from_secs(1));
    let wrong: Vec<_> = costs.iter().filter(|(_, now)| now.most > most || now.time > long || now.said.is_some()).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}
