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
use std::time::Duration;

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
    /// The time the thread was on the processor for it
    time: Duration,
    /// All the bytes that were asked for
    taken: u64,
    /// The most that were held at once
    most: i64,
    said: Option<String>,
}

/// The time this thread has had on the processor. What else the machine does
/// is not in it, as it is in the time a clock on the wall shows: a thread that
/// waits for its turn would look like one that works.
#[cfg(unix)]
fn on_processor() -> Duration {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: the clock of this thread is read into a value of this frame.
    let read = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) };
    assert_eq!(read, 0, "the clock of the thread");
    Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
}

/// (Where a thread has no clock of its own, the one on the wall: the least of
/// several times is what is judged, `least_time`.)
#[cfg(not(unix))]
fn on_processor() -> Duration {
    static BEGAN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    BEGAN.get_or_init(std::time::Instant::now).elapsed()
}

fn cost(source: &str) -> Cost {
    let (taken, held) = (TAKEN.get(), HELD.get());
    MOST.set(held);
    let began = on_processor();
    let compiled = compile(source, Options::default());
    let time = on_processor().saturating_sub(began);
    let error = compiled.diagnostics.iter().find(|d| d.severity != Severity::Warning);
    Cost { time, taken: TAKEN.get() - taken, most: MOST.get() - held, said: error.map(|d| d.message.clone()) }
}

/// How often a program whose time looks too long is tried again before that
/// is said. A machine that does other things only adds to a time (the caches
/// it shares, a processor it slows), so the least of several is the nearest
/// to what the program takes, and a program that does take too long takes it
/// each time.
const AGAIN: usize = 8;

/// What a program costs, with the least time of several tries where the first
/// is more than `bound`. The bytes are the same each time.
fn least_time(source: &str, mut now: Cost, bound: Duration) -> Cost {
    for _ in 0..AGAIN {
        if now.time <= bound {
            break;
        }
        now.time = now.time.min(cost(source).time);
    }
    now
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

/// What writes a program of so many steps, or so long.
type Writes = Box<dyn Fn(usize) -> String + Send>;

/// A program by how many steps the chain in it has.
struct Program {
    name: String,
    chain: Writes,
    becomes: Becomes,
}

/// What is wrong with what a chain costs. The short ones are tried first: a
/// chain that doubles is seen there, before it takes all the memory there is.
fn problem(Program { chain, becomes, .. }: &Program) -> Option<String> {
    let none = cost(&chain(0));
    let mut before: Option<(usize, f64)> = None;
    for steps in [FEW, MORE, MANY] {
        let source = chain(steps);
        let now = least_time(&source, cost(&source), Duration::from_secs(1));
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

/// The lengths that something long is tried at.
const LONG: [usize; 3] = [1000, 2000, 4000];

/// What is wrong with what a long program costs: one that is four times as
/// long may take about four times the time and the memory, and not the
/// sixteen times that looking at all of it once for each part of it takes.
fn problem_of_length(Program { chain, becomes, .. }: &Program) -> Option<String> {
    let mut costs = Vec::new();
    for length in LONG {
        let source = chain(length);
        // (the least of three: what else the machine does is in the others)
        let now = (0..3).map(|_| cost(&source)).min_by_key(|cost| cost.time).expect("one of three");
        let now = least_time(&source, now, Duration::from_secs(2));
        match (&now.said, becomes) {
            (None, Becomes::Accepted) => {}
            (Some(said), Becomes::Refused(part)) if said.contains(part) => {}
            (said, _) => return Some(format!("of {length}: {said:?}")),
        }
        if now.time > Duration::from_secs(2) || now.most > 256 << 20 {
            return Some(format!("{length} took {:?} and {} bytes", now.time, now.most));
        }
        costs.push((source, now));
    }
    let [(short_source, short), _, (long_source, long)] = &mut costs[..] else { unreachable!("three lengths") };
    let (few, many) = (LONG[0], LONG[2]);
    if long.taken > 6 * short.taken {
        return Some(format!("{few} ask for {} bytes, and {many} for {}", short.taken, long.taken));
    }
    if long.most > 6 * short.most {
        return Some(format!("{few} hold {} bytes, and {many} {}", short.most, long.most));
    }
    // (a time this short is not told from none, and a machine that does
    // other things takes twice as long. One that looks too long is taken
    // again, the short and the long alike: the least of each is judged)
    let too_long = |short: &Cost, long: &Cost| long.time > Duration::from_millis(50) && long.time > 10 * short.time;
    for _ in 0..AGAIN {
        if !too_long(short, long) {
            return None;
        }
        short.time = short.time.min(cost(short_source).time);
        long.time = long.time.min(cost(long_source).time);
    }
    too_long(short, long).then(|| format!("{few} take {:?}, and {many} {:?}", short.time, long.time))
}

/// Tries each of these programs on a thread of its own, which is left behind
/// where one does not end.
fn try_all(programs: Vec<Program>) {
    try_each(programs, problem);
}

fn try_each(programs: Vec<Program>, problem: fn(&Program) -> Option<String>) {
    let count = programs.len();
    let (says, said) = mpsc::channel();
    let tries = move || {
        for program in programs {
            let _ = says.send((program.name.clone(), None));
            if let Some(problem) = problem(&program) {
                let shown: String = (program.chain)(2).chars().take(2000).collect();
                let _ = says.send((format!("{}: {problem}\n{shown}", program.name), Some(())));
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
/// computed from its own: there is one instance for each. (They are `s0` to
/// `s40`: an `f32` is a name that no function takes.)
#[test]
fn a_chain_of_generic_calls_costs_what_its_steps_do() {
    let mut programs: Vec<Program> = Vec::new();
    let mut add =
        |name: String, becomes: Becomes, chain: Box<dyn Fn(usize) -> String + Send>| programs.push(Program { name, chain, becomes });
    for instance in [false, true] {
        for number in constants(instance) {
            let chain = move |steps: usize| {
                let params = "comptime n: u32, comptime T: int, comptime F: float, x: u32";
                let mut source = format!("func s0({params}) -> u32 => x + n\n");
                for i in 1..=steps {
                    let before = format!("s{}({number}, T, F, x)", i - 1);
                    source += &format!("func s{i}({params}) -> u32 => {before} + {before}\n");
                }
                source + &if instance { format!("export func g(x: u32) -> u32 => s{steps}(1, i64, f32, x)\n") } else { String::new() }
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
                let mut source = format!("func s0(comptime {found}: {class}, x: T) -> u32 => 1\n");
                for i in 1..=steps {
                    let before = format!("s{}({arg})", i - 1);
                    source += &format!("func s{i}(comptime {found}: {class}, x: T) -> u32 => {before} + {before}\n");
                }
                source + &if instance { format!("export func g(x: u32) -> u32 => s{steps}(x)\n") } else { String::new() }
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

/// A def that names the one before it twice is worked out once, wherever the
/// last is named: also where a loop is looked through for what it writes.
#[test]
fn a_chain_of_defs_costs_what_its_steps_do() {
    let bodies = [
        "p[$] = k",
        "for i in k { p[$] = i }",
        "for i in k { p[$:u32] = i }",
        "for i in k { let a = [i; $ + 1]  p[0] = a[0] }",
        "while p[$] > k { do { p[$] -= 1 } }",
        "for i in k { for j in k { p[$] += p[$ + 1] } }",
    ];
    let programs = bodies.into_iter().map(|body| {
        let chain = move |steps: usize| {
            let defs: String = (1..=steps).map(|i| format!("def d{i} = d{0} + d{0}\n", i - 1)).collect();
            format!("def d0 = 0\n{defs}export func f(p: *mut [4]u32, k: u32) {{\n  {}\n}}\n", body.replace('$', &format!("d{steps}")))
        };
        Program { name: body.to_string(), chain: Box::new(chain), becomes: Becomes::Refused("def values") }
    });
    try_all(programs.collect());
}

// ------------------------------------------------------------- what is long

/// A hundred million elements written as a repeat, each time where something
/// is asked of them: whether they are constants, how many, which one. That is
/// one element and a number, and none of them is written out to answer. (Data
/// of zeros is no bytes.)
const REPEATS: [(&str, &str); 12] = [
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
    let costs = REPEATS.map(|(name, source)| (name, cost(&source.replace('$', "[0:u8; 100000000]"))));
    let (most, long) = (1 << 20, Duration::from_secs(1));
    let wrong: Vec<_> = costs.iter().filter(|(_, now)| now.most > most || now.time > long || now.said.is_some()).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A value of a billion elements beside one of other types: what each of the
/// two gives is asked of their types, and no element is counted out for it
/// before the value is refused.
#[test]
fn a_fallback_of_a_billion_elements_is_refused_before_it_is_counted_out() {
    const DEEP: &str = "type A = (v: [1000]u32#9, n: u8)\ntype B = (v: [1000]A, n: u8)\ntype C = (v: [1000]B, n: u8)\n";
    let programs = [
        "func f(xs: [][1000000000]u8, i: u32, x: u8) -> u8 => (xs[i] ?? [x; 1000000000])[3]",
        "func f(xs: [][1000000000]u32, i: u32, x: u8) -> u32 => (xs[i] ?? [x; 1000000000])[3]",
        "func f(xs: [][500000000](u32#9, u8), i: u32, x: u64#5) -> u32 => (xs[i] ?? [(x, 1); 500000000])[3].0",
        "func f(xs: [][500000000](u32#9, u8), i: u32, p: *[500000000](u8, u8)) -> u32 => (xs[i] ?? p.*)[3].0",
        "func f(xs: []C, i: u32, x: u64#5) -> u32 => (xs[i] ?? (v: [(v: [(v: [x; 1000], n: 0); 1000], n: 0); 1000], n: 0)).v[3].v[3].v[3]",
    ];
    let costs = programs.map(|source| (source, cost(&format!("{DEEP}{source}\n"))));
    let (most, long) = (1 << 20, Duration::from_secs(1));
    let wrong: Vec<_> = costs.iter().filter(|(_, now)| now.most > most || now.time > long || now.said.is_none()).collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

// ------------------------------------------------------------------ the nests

/// What the calls of a nest are of: generics that are given a number or a
/// type, or find it in what they are given.
const CALLED: &str = "\
func f(comptime n: u32, p: *[n]u8, x: u32) -> u32 => x + n
func w(comptime n: u32, a: [n]u8, x: u32) -> u32 => x + n
func S(comptime n: u32) -> type => (a: [n]u8)
func s(comptime n: u32, p: *S(n), x: u32) -> u32 => x + n
func v(comptime n: u32, q: S(n), x: u32) -> u32 => x + n
func t(comptime T: int, a: T, b: T) -> T => a + b
func k(comptime T: int, comptime n: u32, a: T, p: *[n]u8) -> T => a
func m(comptime T: type, ps: [2](x: u32, y: T), x: u32) -> u32 => ps[0].x + x
func c(comptime h: (u32) -> u32, x: u32) -> u32 => h(x)
func hu(x: u32) -> u32 => x
func plain(p: *[1]u8, x: u32) -> u32 => x
func fn(comptime n: u32, p: *[n]u8) -> u32 => n
func wn(comptime n: u32, a: [n]u8) -> u32 => n
func sn(comptime n: u32, p: *S(n)) -> u32 => n
func vn(comptime n: u32, q: S(n)) -> u32 => n
func tn(comptime T: type, comptime n: u32, a: T) -> u32 => n
export memory 1
";

/// A call that has a call of its own kind among its arguments, `$`: by the
/// function's name and as a method, with what the generic is given written
/// out and left out, of each kind of receiver, and with the call in a literal.
const NESTS: [&str; 39] = [
    // (a number, which a length decides)
    "f(p, $)",
    "f(1, p, $)",
    "p.f($)",
    "p.f(1, $)",
    "[p, p][0].f($)",
    "[p, p][0].f(1, $)",
    "(p, 2).0.f($)",
    "w([7], $)",
    "w(1, [7], $)",
    "[7].w($)",
    "[7].w(1, $)",
    "s(q, $)",
    "q.s($)",
    "q.s(1, $)",
    "v(r, $)",
    "r.v($)",
    "r.v(1, $)",
    "(a: [7]).v($)",
    // (a type, which the arguments agree on)
    "t($, 1)",
    "t(u32, $, 1)",
    "$.t(1)",
    "$.t(u32, 1)",
    "(1).t($)",
    "k($, p)",
    "k(u32, 1, $, p)",
    "$.k(p)",
    "$.k(u32, 1, p)",
    "[(x: x, y: 1.0:f32), (y: 2.0:f32, x: 7)].m($)",
    "[(x, y: 1.0:f32), (y: 2.0:f32, x: 7)].m(f32, $)",
    "m([(x: x, y: 1.0:f32), (y: 2.0:f32, x: 7)], $)",
    // (a function)
    "c(hu, $)",
    "$.c(hu)",
    // (the call in a literal, and in what is no call of a generic)
    "p.f([$, 1][0])",
    "p.f(($, 1).0)",
    "p.f((a: $).a)",
    "p.f(plain(p, $))",
    "p.plain($)",
    // (what is refused at each level)
    "p.f(n: $)",
    "p.f(1, 1, $)",
];

/// The same where the call inside is what the generic is given for its
/// number, as a method call writes it: a call is no constant, so each is
/// refused from the second level on, and is read once all the same.
const NESTS_OF_NUMBERS: [&str; 14] = [
    "p.fn($)",
    "fn($, p)",
    "[p, p][0].fn($)",
    "(p, 2).0.fn($)",
    "[7].wn($)",
    "wn($, [7])",
    "q.sn($)",
    "sn($, q)",
    "r.vn($)",
    "(a: [7]).vn($)",
    "x.tn($)",
    "x.tn(u32, $)",
    "tn(u32, $, x)",
    "p.fn(n: $)",
];

/// What the innermost is: a value, and three that are wrong.
const INNERMOST: [(&str, bool); 4] = [("x", true), ("true", false), ("nope", false), ("p.f()", false)];

/// Each level of a nest is looked at once for the level around it, and not
/// once for each way there is to read that one: what is read to find what a
/// call is of is kept, and never read again.
#[test]
fn a_nest_of_calls_costs_what_its_levels_do() {
    let mut programs = Vec::new();
    for (nest, number) in NESTS.iter().map(|nest| (*nest, false)).chain(NESTS_OF_NUMBERS.iter().map(|nest| (*nest, true))) {
        for (innermost, right) in INNERMOST.into_iter().chain([("1", true)].into_iter().filter(|_| number)) {
            let chain = move |levels: usize| {
                let value = (0..levels).fold(innermost.to_string(), |inside, _| nest.replace('$', &inside));
                format!("{CALLED}export func g(p: *[1]u8, q: *S(1), r: S(1), x: u32) -> u32 => {value}\n")
            };
            let refused = !right || number || nest.contains("n: $") || nest.contains("1, 1, $");
            let becomes = if refused { Becomes::Refused("") } else { Becomes::Accepted };
            programs.push(Program { name: format!("{nest} around {innermost}"), chain: Box::new(chain), becomes });
        }
    }
    try_all(programs);
}

/// A length of something that holds such a length itself, `$`: of an array
/// written out, by each operator that goes by its right side and by one that
/// does not, and of a range whose end it is.
const NESTS_OF_LENGTHS: [&str; 6] = [
    "[(\"x\" as u32) + $].len",
    "[(\"x\" as u32) >> $].len",
    "[(\"x\" as u32) / $].len",
    "[min(\"x\" as u32, $)].len",
    "\"abcdef\"[..$][0..].len",
    "((ptr: \"x\", len: $): []u8)[0..][0..].len",
];

/// Whether anything runs for such a length is asked of each level once.
#[test]
fn a_nest_of_lengths_costs_what_its_levels_do() {
    let mut programs = Vec::new();
    for nest in NESTS_OF_LENGTHS {
        for (of, place) in [("a body", "func g() -> u32 => $"), ("a def", "def d = $\nfunc g() -> u32 => d"), ("a global", "global g = $")]
        {
            let chain = move |levels: usize| {
                let value = (0..levels).fold("1:u32".to_string(), |inside, _| nest.replace('$', &inside));
                format!("{}\n", place.replace('$', &value))
            };
            programs.push(Program { name: format!("{nest} in {of}"), chain: Box::new(chain), becomes: Becomes::Accepted });
        }
    }
    try_all(programs);
}

// ------------------------------------------------------------------ the length

/// So many numbers, none of them large.
fn numbers(count: usize, each: impl Fn(usize) -> String) -> String {
    (0..count).map(each).collect::<Vec<_>>().join(", ")
}

/// Each thing that a program may have many of, by how many it has: the
/// elements of an array and the bytes of a string, given to a generic that
/// finds its type or its number in them and to one that is told, and as they
/// lie in a `data`; the arguments of a call; the variants of an enum; the
/// branches of an `if`; the statements of a body.
fn long_things() -> Vec<(&'static str, Writes)> {
    const GIVEN: &str = "\
func count(comptime T: type, s: []T) -> u32 => s.len
func many(comptime n: u32, comptime T: type, s: *[n]T) -> u32 => n
func plain(s: []u32) -> u32 => s.len
func field(comptime n: u32, comptime T: type, p: *(xs: [n]T, k: u32)) -> u32 => n + p.k
export memory 4
";
    let small = |i: usize| (i % 200).to_string();
    let given = |call: &'static str, elements: fn(usize) -> String| -> Writes {
        Box::new(move |length| {
            let call = call.replace('$', &elements(length)).replace('#', &length.to_string());
            match call.starts_with('{') {
                true => format!("{GIVEN}export func g(x: u32) -> u32 {call}\n"),
                false => format!("{GIVEN}export func g(x: u32) -> u32 => {call}\n"),
            }
        })
    };
    // (each number another, as a literal of no type yet is one of those it may be)
    let list = |length: usize| format!("[{}]", numbers(length, |i| i.to_string()));
    let rows = |length: usize| format!("[{}]", numbers(length, |i| format!("[{i}, {}]", i % 7)));
    let tuples = |length: usize| format!("[{}]", numbers(length, |i| format!("({i}, {})", i % 7)));
    let structs = |length: usize| format!("[{}]", numbers(length, |i| format!("(a: {i}, b: {})", i % 7)));
    let runs = |length: usize| format!("[{}]", numbers(length, |i| format!("x + {}", i % 200)));
    let text = |length: usize| format!("\"{}\"", "abcdefghij".repeat(length / 10));
    let repeat = |length: usize| format!("[7:u32; {length}]");
    // (`$` is what is long, and `#` its length)
    let mut all: Vec<(&'static str, Writes)> = vec![
        ("elements, their type found", given("count(&$)", list)),
        ("elements, their type written", given("count(u32, &$)", list)),
        ("elements, their number found", given("many(&$)", list)),
        ("elements, their number written", given("many(#, u32, &$)", list)),
        ("elements, for no generic", given("plain(&$)", list)),
        ("elements that run", given("count(&$)", runs)),
        ("elements of a variable", given("{ let a: []u32 = &$\n  return count(a) + a[x % 7] }", list)),
        ("rows", given("count(&$)", rows)),
        ("tuples", given("count(&$)", tuples)),
        ("structs", given("count(&$)", structs)),
        ("a field", given("field(&(xs: $, k: 3))", list)),
        ("the bytes of a string", given("count($)", text)),
        ("the bytes of a string, written", given("count(u8, $)", text)),
        ("a repeat", given("many(&$)", repeat)),
        ("a repeat, written", given("many(#, u32, &$)", repeat)),
    ];
    let data = |of: fn(usize) -> String| -> Writes {
        Box::new(move |length| format!("{GIVEN}data table = {}\nexport func g(x: u32) -> u32 => many(table)\n", of(length)))
    };
    all.push(("a data", data(|length| format!("[0:u32, {}]", numbers(length.max(2) - 1, |i| (i % 200).to_string())))));
    all.push(("a data of rows", data(|length| format!("[{}]", numbers(length, |i| format!("[{}:u8, {}]", i % 200, i % 7))))));
    all.push(("a data of a string", data(|length| format!("\"{}\"", "abcdefghij".repeat(length / 10)))));
    all.push(("a data of a repeat", data(|length| format!("[0:u8; {length}]"))));
    // (what a cast says of an address is found for each literal that is laid out)
    all.push((
        "a data of addresses that are cast",
        Box::new(|length| {
            let cells = numbers(length, |_| "&[(table as u32) as u32#1000000]".to_string());
            format!(
                "data table = [1:u8, 2, 3]\ndata d: *[{length}]*[1]u32#1000000 = [{cells}]\nexport func g(x: u32) -> u32 => d[1][0] + x\n"
            )
        }),
    ));
    // (a function takes at most 1000 registers: a quarter of the length)
    all.push((
        "the arguments of a call",
        Box::new(move |length| {
            let count = (length / 4).max(2);
            let (params, args) = (numbers(count, |i| format!("a{i}: u32")), numbers(count, small));
            format!("func f({params}) -> u32 => a0 + a{}\nexport func g() -> u32 => f({args})\n", count - 1)
        }),
    ));
    all.push((
        "the arguments of a call, their type found",
        Box::new(move |length| {
            let count = (length / 4).max(2);
            let (params, args) = (numbers(count, |i| format!("a{i}: T")), numbers(count, small));
            format!("func f(comptime T: int, {params}) -> T => a0 + a{}\nexport func g() -> i32 => f({args})\n", count - 1)
        }),
    ));
    all.push((
        "the numbers given to a generic",
        Box::new(move |length| {
            let count = (length / 4).max(2);
            let (params, args) = (numbers(count, |i| format!("comptime a{i}: u32")), numbers(count, small));
            format!("func f({params}) -> u32 => a0 + a{}\nexport func g() -> u32 => f({args})\n", count - 1)
        }),
    ));
    all.push((
        "the variants of an enum",
        Box::new(|length| {
            let length = length.max(2);
            let variants = numbers(length, |i| if i % 2 == 0 { format!("V{i}") } else { format!("V{i}(a: u32)") });
            format!(
                "enum E {{ {variants} }}\nfunc f(e: E) -> u32 => if let V{}(a) = e {{ a }} else {{ 0 }}\n\
                 export func g(x: u32) -> u32 => f(V{}(x)) + f(V{})\n",
                length - 1,
                length - 1,
                length - 2
            )
        }),
    ));
    all.push((
        "the branches of an if",
        Box::new(|length| {
            let branches: String = (1..length).map(|i| format!("  elif x == {i} {{ r = {} }}\n", i % 9)).collect();
            format!("export func g(x: u32) -> u32 {{\n  let r: u32 = 0\n  if x == 0 {{ r = 1 }}\n{branches}  else {{ r = 2 }}\n  return r\n}}\n")
        }),
    ));
    all.push((
        "the branches of an if that take an enum apart",
        Box::new(|length| {
            let count = (length / 4).max(2);
            let variants = numbers(count, |i| format!("V{i}(a: u32)"));
            let branches: String = (1..count).map(|i| format!("  elif let V{i}(a) = e {{ r = a + {} }}\n", i % 9)).collect();
            format!(
                "enum E {{ {variants} }}\nexport func g(x: u32) -> u32 {{\n  let e: E = V1(x)\n  let r: u32 = 0\n  \
                 if let V0(a) = e {{ r = a }}\n{branches}  return r\n}}\n"
            )
        }),
    ));
    all.push((
        "the statements of a body",
        Box::new(|length| {
            let statements: String = (0..length).map(|i| format!("  r += x ^ {}\n", i % 200)).collect();
            format!("export func g(x: u32) -> u32 {{\n  let r: u32 = 0\n{statements}  return r\n}}\n")
        }),
    ));
    all.push((
        "the variables of a body",
        Box::new(|length| {
            let length = length.max(2);
            let statements: String = (1..length).map(|i| format!("  let a{i} = a{} ^ {}\n", i - 1, i % 200)).collect();
            format!("export func g(x: u32) -> u32 {{\n  let a0 = x\n{statements}  return a{}\n}}\n", length - 1)
        }),
    ));
    // (in the look at a generic's declaration a sum may be another for some
    // number: a read asks the sums that may, and not all that were made)
    let after_a_number = |name: &'static str, first: &'static str, each: &'static str| -> (&'static str, Writes) {
        let chain = move |length: usize| {
            let statements: String = (1..length.max(2)).map(|i| format!("  let a{i} = {}\n", each.replace('$', &i.to_string()))).collect();
            // (nothing calls it: the look at the declaration is what is asked)
            format!(
                "export memory 1\nfunc sums(comptime n: u32#3, p: *[{length}]u32, x: u32) -> u32 {{\n  let v: [3]u32 = [x, x, x]\n  \
                 let a0 = {first}\n  let b = x + n\n{statements}  return a0 + b\n}}\n"
            )
        };
        (name, Box::new(chain))
    };
    all.push(after_a_number("the sums of a variable, beside a number of each instance", "x", "x + $"));
    all.push(after_a_number("the sums of a variable and a number of each instance", "x", "x + n + $"));
    all.push(after_a_number("what is read from memory, beside a number of each instance", "p[0]", "p[$] + a0"));
    all.push(after_a_number("the sums of an element that a number picks", "x", "v[n] + $"));
    // (and where every step names the number: `$` is the step, `^` the one
    // before it)
    let with_a_number = |name: &'static str, each: &'static str| -> (&'static str, Writes) {
        let steps = move |length: usize| {
            let step = |i: usize| format!("  {}\n", each.replace('$', &i.to_string()).replace('^', &(i - 1).to_string()));
            let statements: String = (1..length.max(2)).map(step).collect();
            format!(
                "export memory 1\nfunc steps(comptime n: u32, comptime m: u32, p: *[n]u8, q: *mut [m]u8, x: u32, y: u32) -> (t: u32) {{\n  \
                 t = 0\n  let v = [x, y, x + 1, y + 1]\n  let a0: u32 = x\n{statements}}}\n"
            )
        };
        (name, Box::new(steps))
    };
    all.push(with_a_number("a chain that adds a number of each instance in every step", "let a$: u32 = a^ + n"));
    all.push(with_a_number("the comparisons of a sum with a number of each instance", "if x + $ < n { t += p[x + $] }"));
    all.push(with_a_number("the products of a number of each instance, below another", "let a$ = x * (n + $)\n  if a$ < m { q[a$] = 1 }"));
    all.push(with_a_number("the variables that are below a number of each instance", "let a$: u32 = y + $\n  if a$ < m { q[a$] = 1 }"));
    all.push(with_a_number("the elements of an array in registers that a number picks", "t += v[(n + $) % 4]"));
    all.push((
        "the functions of a module",
        Box::new(|length| {
            let count = (length / 4).max(2);
            let functions: String = (1..count).map(|i| format!("func fn{i}(x: u32) -> u32 => fn{}(x) + {}\n", i - 1, i % 9)).collect();
            format!("func fn0(x: u32) -> u32 => x\n{functions}export func g(x: u32) -> u32 => fn{}(x)\n", count - 1)
        }),
    ));
    all
}

/// What a program costs grows as its length does: nothing is looked at, or
/// kept, once for each part of what is long.
#[test]
fn what_is_long_costs_what_its_length_does() {
    let programs = long_things().into_iter().map(|(name, chain)| Program { name: name.to_string(), chain, becomes: Becomes::Accepted });
    try_each(programs.collect(), problem_of_length);
}

/// Comptime parameters that each name the one before it, in the type that a
/// number parameter has, in a length and in what a generic type is given:
/// the order they are resolved in is found once, and each type is resolved
/// with the names it names.
#[test]
fn parameters_that_name_each_other_cost_what_their_number_does() {
    let chains: [(&str, &str, &str); 7] = [
        // (and that name none: each is resolved with nothing)
        ("comptime a$: u32", "func", "u32 => a0"),
        ("comptime a$: u32", "type", "type => (v: [a0]u8)"),
        ("comptime a$: u32#a%", "func", "u32 => a0"),
        ("comptime a$: u32#(a% + 1)", "func", "u32 => a0"),
        ("comptime a$: u32#(sizeof([a%]u8) + 1)", "func", "u32 => a0"),
        ("comptime a$: u32#a%", "type", "type => (v: [a0]u8)"),
        ("comptime a$: u32#(a% + 1)", "type", "type => (v: [a0]u8)"),
    ];
    let mut programs = Vec::new();
    for (param, kind, gives) in chains {
        for instance in [false, true] {
            let chain = move |length: usize| {
                let count = (length / 4).max(2);
                let params = numbers(count - 1, |i| param.replace('$', &(i + 1).to_string()).replace('%', &i.to_string()));
                // (each is less than the one before it)
                let given = numbers(count, |i| (count - i).to_string());
                let mut source = match kind {
                    "func" => format!("func f(comptime a0: u32, {params}) -> {gives}\n"),
                    _ => format!("func F(comptime a0: u32, {params}) -> {gives}\nfunc f(comptime n: u32, p: *[n]u8) -> u32 => n\n"),
                };
                if instance {
                    source += &match kind {
                        "func" => format!("export func g() -> u32 => f({given})\n"),
                        _ => format!("export memory 1\nexport func g(p: *F({given})) -> u32 => f(&p.v)\n"),
                    };
                }
                source
            };
            programs.push(Program {
                name: format!("{kind} ({param}), instance {instance}"),
                chain: Box::new(chain),
                becomes: Becomes::Accepted,
            });
        }
    }
    try_each(programs, problem_of_length);
}
