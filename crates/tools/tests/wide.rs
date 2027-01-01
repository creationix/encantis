//! Integers wider than 64 bits (reference 2.1, Wide integers), held to what
//! the numbers are: for `u128`, `u256` and `u512` each operator, builtin and
//! cast is compiled for operands of every kind (a parameter, memory, a call's
//! result, a constant, the place of a compound assignment), run on the
//! numbers where carries, products and shifts go wrong and on random ones,
//! and compared with what `num-bigint` computes. No other compiler is asked.

use std::fmt::Write;

use encantis_core::wasm::{emit::emit, Module};
use encantis_core::{compile, Options};
use encantis_tools::fuzz::rng::Rng;
use num_bigint::{BigInt, Sign};

/// A number type of the language, by its name.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Int(&'static str);

const BOOL: Int = Int("bool");

impl Int {
    fn bits(self) -> usize {
        if self == BOOL {
            1
        } else {
            self.0[1..].parse().expect("a width")
        }
    }

    fn signed(self) -> bool {
        self.0.starts_with('i')
    }

    fn registers(self) -> usize {
        self.bits().div_ceil(64)
    }

    /// The value of the type with the low bits of a number.
    fn wrap(self, n: &BigInt) -> BigInt {
        let all = BigInt::from(1) << self.bits();
        let low = ((n % &all) + &all) % &all;
        if self.signed() && low >= &all >> 1 {
            low - all
        } else {
            low
        }
    }

    fn holds(self, n: &BigInt) -> bool {
        self.wrap(n) == *n
    }

    fn values(self, n: &BigInt) -> Vec<wasmtime::Val> {
        let all = BigInt::from(1) << 512;
        let low: BigInt = ((n % &all) + &all) % &all;
        let bytes = [low.to_bytes_le().1, vec![0; 64]].concat();
        let limb = |i: usize| u64::from_le_bytes(bytes[8 * i..8 * i + 8].try_into().unwrap());
        match self.bits() {
            // (a narrow one is held as the number it is)
            ..=32 => vec![wasmtime::Val::I32(i32::try_from(n).unwrap_or(limb(0) as u32 as i32))],
            _ => (0..self.registers()).map(|i| wasmtime::Val::I64(limb(i) as i64)).collect(),
        }
    }

    /// The number that registers are.
    fn number(self, registers: &[wasmtime::Val]) -> BigInt {
        match registers {
            [wasmtime::Val::I32(n)] if self.signed() => BigInt::from(*n),
            [wasmtime::Val::I32(n)] => BigInt::from(*n as u32),
            [wasmtime::Val::I64(n)] if self.signed() => BigInt::from(*n),
            limbs => {
                let bytes: Vec<u8> = limbs.iter().flat_map(|limb| limb.unwrap_i64().to_le_bytes()).collect();
                BigInt::from_bytes_le(Sign::Plus, &bytes)
            }
        }
    }
}

const WIDE: [Int; 3] = [Int("u128"), Int("u256"), Int("u512")];
const NARROW: [Int; 8] = [Int("u8"), Int("i8"), Int("u16"), Int("i16"), Int("u32"), Int("i32"), Int("u64"), Int("i64")];

/// What an operation gives before it wraps to the type of its result.
type Gives = fn(&BigInt, &BigInt, usize) -> BigInt;

#[derive(Clone, Copy, PartialEq)]
enum Constant {
    /// It is computed exactly, and a result that the type has not is an error
    Exact,
    /// The same of a shift, whose count has to be below the width
    Shifts,
    /// A cast, which wraps: the operand alone is one
    Wraps,
    /// It is computed where the program runs, and its count is held to be
    /// below the width
    Turns,
    /// Several steps, which wrap where the program runs
    Runs,
}

/// An operation, written with `X` and `Y` for its operands.
struct Op {
    text: String,
    x: Int,
    y: Int,
    gives: Int,
    number: Gives,
    constant: Constant,
    /// Whether `X op= Y` is written for it too
    assigns: bool,
}

/// The count of a shift of a number of so many bits.
fn by(count: &BigInt, bits: usize) -> usize {
    let bits = BigInt::from(bits);
    usize::try_from(((count % &bits) + &bits) % &bits).unwrap()
}

/// What is shifted out at the one end comes in at the other.
fn turned(x: &BigInt, left: usize, bits: usize) -> BigInt {
    (x << left) | (x >> (bits - left))
}

fn ops(w: Int) -> Vec<Op> {
    let mut all = Vec::new();
    let mut add = |text: &str, x: Int, y: Int, gives: Int, constant: Constant, number: Gives| {
        let assigns = y == x && gives == x && text.starts_with("X ") && text.ends_with(" Y");
        all.push(Op { text: text.to_string(), x, y, gives, number, constant, assigns })
    };
    use Constant::*;
    add("X + Y", w, w, w, Exact, |x, y, _| x + y);
    add("X - Y", w, w, w, Exact, |x, y, _| x - y);
    add("X * Y", w, w, w, Exact, |x, y, _| x * y);
    add("X & Y", w, w, w, Exact, |x, y, _| x & y);
    add("X | Y", w, w, w, Exact, |x, y, _| x | y);
    add("X ^ Y", w, w, w, Exact, |x, y, _| x ^ y);
    add("min(X, Y)", w, w, w, Exact, |x, y, _| x.min(y).clone());
    add("max(X, Y)", w, w, w, Exact, |x, y, _| x.max(y).clone());
    add("abs(X)", w, w, w, Exact, |x, _, _| x.clone());
    add("-X", w, w, w, Exact, |x, _, _| -x);
    add("~X", w, w, w, Wraps, |x, _, _| !x);
    // (several at once: of what stands apart, and of what comes in one piece)
    add("X & ~Y | Y ^ X", w, w, w, Runs, |x, y, _| (x & !y) | (y ^ x));
    add("~(X * Y) ^ (X + Y)", w, w, w, Runs, |x, y, _| !(x * y) ^ (x + y));
    add("-(X + Y) * (X - Y) + X", w, w, w, Runs, |x, y, _| -(x + y) * (x - y) + x);
    add("X == Y", w, w, BOOL, Exact, |x, y, _| (x == y).into());
    add("X != Y", w, w, BOOL, Exact, |x, y, _| (x != y).into());
    add("X < Y", w, w, BOOL, Exact, |x, y, _| (x < y).into());
    add("X <= Y", w, w, BOOL, Exact, |x, y, _| (x <= y).into());
    add("X > Y", w, w, BOOL, Exact, |x, y, _| (x > y).into());
    add("X >= Y", w, w, BOOL, Exact, |x, y, _| (x >= y).into());
    add("(X * Y) == (Y * X)", w, w, BOOL, Runs, |_, _, _| 1.into());
    add("(X + Y) != X", w, w, BOOL, Runs, |_, y, _| (*y != BigInt::ZERO).into());
    let counts = ["u8", "i8", "u16", "u32", "i32", "u64", "i64"].map(Int);
    for count in counts.into_iter().chain(WIDE) {
        add("X << Y", w, count, w, Shifts, |x, y, bits| x << by(y, bits));
        add("X >> Y", w, count, w, Shifts, |x, y, bits| x >> by(y, bits));
        add("X <<< Y", w, count, w, Turns, |x, y, bits| turned(x, by(y, bits), bits));
        add("X >>> Y", w, count, w, Turns, |x, y, bits| turned(x, bits - by(y, bits), bits));
    }
    // A wide count of a number that is not wide
    for of in [Int("u32"), Int("u64")] {
        add("X << Y", of, w, of, Shifts, |x, y, bits| x << by(y, bits));
        add("X >> Y", of, w, of, Shifts, |x, y, bits| x >> by(y, bits));
        add("X <<< Y", of, w, of, Turns, |x, y, bits| turned(x, by(y, bits), bits));
    }
    add("X >> Y", Int("i64"), w, Int("i64"), Shifts, |x, y, bits| x >> by(y, bits));
    for other in NARROW.into_iter().chain(WIDE) {
        add(&format!("X to {}", other.0), w, w, other, Wraps, |x, _, _| x.clone());
        add(&format!("X to {}", w.0), other, other, w, Wraps, |x, _, _| x.clone());
        if !other.signed() && other.bits() <= w.bits() {
            add("X + Y", w, other, w, Runs, |x, y, _| x + y);
            add("X", other, other, w, Runs, |x, _, _| x.clone());
            add("X < Y", w, other, BOOL, Exact, |x, y, _| (x < y).into());
            add("X == Y", other, w, BOOL, Exact, |x, y, _| (x == y).into());
        }
    }
    all
}

/// Where an operand comes from.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Place {
    Parameter,
    Memory,
    Call,
    Global,
}

/// A function of the operation with its operands from there.
fn function(name: &str, op: &Op, x: Place, y: Place) -> String {
    let mut before = String::new();
    let mut given = |from: Place, name: &str, of: Int| match from {
        Place::Parameter => name.to_string(),
        Place::Memory => {
            writeln!(before, "  cells_{}.at_{name} = {name}", of.0).unwrap();
            format!("cells_{}.at_{name}", of.0)
        }
        Place::Call => format!("same_{}({name})", of.0),
        Place::Global => {
            writeln!(before, "  global_{}_{name} = {name}", of.0).unwrap();
            format!("global_{}_{name}", of.0)
        }
    };
    let text = op.text.replace('X', &given(x, "x", op.x)).replace('Y', &given(y, "y", op.y));
    format!("export \"{name}\" func {name}(x: {}, y: {}) -> {} {{\n{before}  return {text}\n}}\n", op.x.0, op.y.0, op.gives.0)
}

/// The same as a compound assignment, to a variable and to memory.
fn assignments(name: &str, op: &Op) -> String {
    let (of, op) = (op.x.0, op.text[2..op.text.len() - 2].trim());
    let mut out = String::new();
    writeln!(out, "export \"{name}_v\" func {name}_v(x: {of}, y: {of}) -> {of} {{\n  let z = x\n  z {op}= y\n  return z\n}}").unwrap();
    writeln!(
        out,
        "export \"{name}_m\" func {name}_m(x: {of}, y: {of}) -> {of} {{\n  cells_{of}.at_x = x\n  cells_{of}.at_x {op}= y\n  return cells_{of}.at_x\n}}"
    )
    .unwrap();
    writeln!(
        out,
        "export \"{name}_i\" func {name}_i(x: {of}, y: {of}) -> {of} {{\n  rows_{of}[next(0)] = x\n  rows_{of}[next(1)] {op}= same_{of}(y)\n  return rows_{of}[2]\n}}"
    )
    .unwrap();
    out
}

/// What the functions read and write, a place that no limb is at a multiple
/// of eight bytes in.
fn places() -> String {
    let mut out = "func next(n: u32) -> u32#3 { if n < 2 { return 2 } return 0 }\n".to_string();
    for int in NARROW.into_iter().chain(WIDE) {
        let of = int.0;
        writeln!(out, "type Cells_{of} = (first: u8, at_x: {of}, at_y: {of}, last: u8)").unwrap();
        writeln!(out, "data cells_{of} = mut (255, 1, 2, 255):Cells_{of}").unwrap();
        writeln!(out, "data rows_{of} = mut [0:{of}; 3]").unwrap();
        writeln!(out, "global global_{of}_x: {of} = 1\nglobal global_{of}_y: {of} = 1").unwrap();
        writeln!(out, "func same_{of}(x: {of}) -> {of} => x").unwrap();
    }
    out.replace("type Cells_", "type Cells").replace(":Cells_", ":Cells")
}

struct Machine {
    store: wasmtime::Store<()>,
    instance: wasmtime::Instance,
}

fn compiled(source: &str, options: Options) -> Result<Module, Vec<String>> {
    let compiled = compile(source, options);
    compiled.module.ok_or_else(|| {
        let line = |at: u32| source[..at as usize].matches('\n').count();
        let said = compiled.diagnostics.iter();
        said.map(|d| format!("{}: {}", d.message, source.lines().nth(line(d.span.start)).unwrap_or(""))).collect()
    })
}

/// A way to build a module: what is asked of the compiler, and what is done
/// with the bytes it writes.
struct Build {
    name: &'static str,
    options: Options,
    then: fn(Vec<u8>) -> Vec<u8>,
}

/// As it is written, with its proofs tested, and, where the optimizer is
/// built in (the feature `binaryen`), as `-O` and `--release` leave it.
fn builds() -> Vec<Build> {
    let test_proofs = Options { test_proofs: true, ..Options::default() };
    let mut builds = vec![
        Build { name: "as written", options: Options::default(), then: |bytes| bytes },
        Build { name: "proofs tested", options: test_proofs, then: |bytes| bytes },
    ];
    if cfg!(feature = "binaryen") {
        use encantis_cli::optimize::{optimize_by_plan, Mode};
        let optimized = |bytes: Vec<u8>| optimize_by_plan(&bytes, Mode::Optimize).expect("a module to optimize").0;
        let release = |bytes: Vec<u8>| optimize_by_plan(&bytes, Mode::Release).expect("a module to release").0;
        builds.push(Build { name: "-O", options: Options::default(), then: optimized });
        builds.push(Build { name: "--release", options: Options::default(), then: release });
    }
    builds
}

impl Machine {
    fn new(source: &str, options: Options) -> Machine {
        Machine::of(source, &Build { name: "", options, then: |bytes| bytes })
    }

    fn of(source: &str, build: &Build) -> Machine {
        let module = compiled(source, build.options).unwrap_or_else(|errors| panic!("{}", errors.join("\n")));
        let engine = wasmtime::Engine::default();
        let module = wasmtime::Module::new(&engine, (build.then)(emit(&module))).expect("a module that is valid");
        let mut store = wasmtime::Store::new(&engine, ());
        let given = encantis_cli::given(&mut store, &module, &wasmtime::Linker::new(&engine), |_, _| {}).expect("its imports");
        let instance = wasmtime::Instance::new(&mut store, &module, &given).expect("an instance");
        Machine { store, instance }
    }

    /// The number that a call gives, or none where it traps.
    fn call(&mut self, name: &str, args: &[wasmtime::Val], gives: Int) -> Option<BigInt> {
        let func = self.instance.get_func(&mut self.store, name).unwrap_or_else(|| panic!("no export {name}"));
        let mut results = vec![wasmtime::Val::I32(0); gives.registers()];
        func.call(&mut self.store, args, &mut results).ok()?;
        Some(gives.number(&results))
    }
}

/// The numbers of a type where an operation goes wrong: the ends, and both
/// sides of each limb and of the count that it is.
fn edges(of: Int) -> Vec<BigInt> {
    let one = BigInt::from(1);
    let mut all: Vec<BigInt> = (0..=2).map(BigInt::from).collect();
    for bit in [3, 5, 7, 8, 15, 16, 31, 32, 33].into_iter().chain((63..=512).filter(|bit| [63, 0, 1].contains(&(bit % 64)))) {
        all.extend([(&one << bit) - 1, &one << bit, (&one << bit) + 1]);
    }
    // (and the counts of shifts there, and those that are past the width)
    all.extend((63..=1025).filter(|n| [63, 0, 1].contains(&(n % 64))).map(BigInt::from));
    if of.signed() {
        all.extend(all.clone().into_iter().map(|n| -n));
    }
    let most: BigInt = (&one << of.bits()) - 1;
    all.extend([&most - 1, most.clone(), &most / 3, &most / 5]);
    all.retain(|n| of.holds(n));
    all.sort();
    all.dedup();
    all
}

/// A number whose limbs are each zeros, ones, a bit at an end, or any.
fn random(of: Int, rng: &mut Rng) -> BigInt {
    let limb = |rng: &mut Rng| match rng.below(8) {
        0 | 1 => 0,
        2 | 3 => u64::MAX,
        4 => 1,
        5 => 1 << 63,
        _ => rng.draw(),
    };
    let limbs = (0..8).fold(BigInt::ZERO, |n, _| (n << 64) + limb(rng));
    // (half of them are as short as a count or a narrow number is)
    let short = if rng.chance(50) { 0 } else { rng.below(of.bits()) };
    of.wrap(&(of.wrap(&limbs) >> short))
}

fn pairs(op: &Op, many: usize, rng: &mut Rng) -> Vec<(BigInt, BigInt)> {
    let (xs, ys) = (edges(op.x), edges(op.y));
    let all = xs.len() * ys.len();
    (0..many)
        .map(|n| match n % 3 {
            // (every pair of the edges, or as many spread over them)
            0 | 1 => {
                let at = if all <= many { n % all } else { rng.below(all) };
                (xs[at % xs.len()].clone(), ys[at / xs.len()].clone())
            }
            _ => (random(op.x, rng), random(op.y, rng)),
        })
        .collect()
}

impl Op {
    fn expected(&self, x: &BigInt, y: &BigInt) -> BigInt {
        // (a comparison gives 0 or 1, and a shift takes the width of what it
        // shifts)
        self.gives.wrap(&(self.number)(x, y, self.x.bits()))
    }

    fn at(&self, x: &BigInt, y: &BigInt) -> String {
        format!("{} for X = {x}:{}, Y = {y}:{}", self.text, self.x.0, self.y.0)
    }
}

/// Every operation, with its operands from every place that changes what is
/// written for it, in each build.
#[test]
fn what_runs_is_what_the_numbers_are() {
    use Place::*;
    const PLACES: [(Place, Place); 7] =
        [(Parameter, Parameter), (Memory, Memory), (Call, Call), (Global, Parameter), (Parameter, Call), (Call, Memory), (Memory, Global)];
    let (mut wrong, mut calls) = (Vec::new(), 0);
    for w in WIDE {
        let ops = ops(w);
        let mut source = places();
        for (i, op) in ops.iter().enumerate() {
            for (n, &(x, y)) in PLACES.iter().enumerate() {
                source += &function(&format!("f{i}_{n}"), op, x, y);
            }
            if op.assigns {
                source += &assignments(&format!("f{i}"), op);
            }
        }
        for build in builds() {
            let mut machine = Machine::of(&source, &build);
            let mut rng = Rng::of(7, w.bits() as u64);
            for (i, op) in ops.iter().enumerate() {
                let mut names: Vec<String> = (0..PLACES.len()).map(|n| format!("f{i}_{n}")).collect();
                if op.assigns {
                    names.extend(["v", "m", "i"].map(|way| format!("f{i}_{way}")));
                }
                for (n, (x, y)) in pairs(op, if build.options.test_proofs { 150 } else { 900 }, &mut rng).iter().enumerate() {
                    let args = [op.x.values(x), op.y.values(y)].concat();
                    let expected = op.expected(x, y);
                    // (each pair with the plain function and with one of the others)
                    for name in [&names[0], &names[1 + n % (names.len() - 1)]] {
                        calls += 1;
                        let gave = machine.call(name, &args, op.gives);
                        if gave.as_ref() != Some(&expected) {
                            wrong.push(format!("{name}, {}: {}: {gave:?}, and is {expected}", build.name, op.at(x, y)));
                        }
                    }
                }
            }
        }
    }
    wrong.truncate(20);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(calls > 500_000, "{calls} calls");
}

/// What the compiler says of an operation on constants, where it says
/// anything (reference 4.1, Constants do not wrap).
fn refused(op: &Op, x: Option<&BigInt>, y: &BigInt) -> Option<&'static str> {
    let bits = BigInt::from(op.x.bits());
    if matches!(op.constant, Constant::Shifts | Constant::Turns) {
        if *y < BigInt::ZERO {
            return Some("is negative");
        }
        if *y >= bits {
            return Some("is not below the width");
        }
    }
    let x = x?;
    let exact = matches!(op.constant, Constant::Exact | Constant::Shifts);
    (exact && op.gives != BOOL && !op.gives.holds(&(op.number)(x, y, op.x.bits()))).then_some("does not fit")
}

/// The same with a constant for one operand or for both.
#[test]
fn what_is_known_is_what_the_numbers_are() {
    let (mut wrong, mut said, mut known) = (Vec::new(), 0, 0);
    for w in WIDE {
        let mut rng = Rng::of(11, w.bits() as u64);
        let (mut source, mut asked) = (String::new(), Vec::new());
        for op in ops(w) {
            let op = std::rc::Rc::new(op);
            for (n, (x, y)) in pairs(&op, 36, &mut rng).into_iter().enumerate() {
                let constant = |n: &BigInt, of: Int| format!("({n}:{})", of.0);
                let (known_x, known_y) = (n % 3 != 0, n % 3 != 1);
                if op.constant == Constant::Runs && known_x && known_y {
                    continue;
                }
                let name = format!("c{}", asked.len());
                let operand = |known: bool, name: &str, n: &BigInt, of: Int| if known { constant(n, of) } else { name.to_string() };
                let text = op.text.replace('X', &operand(known_x, "x", &x, op.x)).replace('Y', &operand(known_y, "y", &y, op.y));
                let func = format!("export \"{name}\" func {name}(x: {}, y: {}) -> {} => {text}\n", op.x.0, op.y.0, op.gives.0);
                let reads = |name: char| op.text.contains(name);
                let refusal = match (known_x || !reads('X'), known_y || !reads('Y')) {
                    (true, true) => refused(&op, Some(&x), &y),
                    (false, true) => refused(&op, None, &y),
                    _ => None,
                };
                if let Some(why) = refusal {
                    said += 1;
                    match compiled(&func, Options::default()) {
                        Err(errors) if errors.len() == 1 && errors[0].contains(why) => {}
                        other => wrong.push(format!("{func}: {:?}, and {why}", other.map(|_| "taken"))),
                    }
                    continue;
                }
                source += &func;
                asked.push((name, op.clone(), x, y, known_x && known_y));
            }
        }
        let mut machine = Machine::new(&source, Options::default());
        for (name, op, x, y, both) in asked {
            known += usize::from(both);
            let gave = machine.call(&name, &[op.x.values(&x), op.y.values(&y)].concat(), op.gives);
            let expected = op.expected(&x, &y);
            if gave.as_ref() != Some(&expected) {
                wrong.push(format!("{name}, both known {both}: {}: {gave:?}, and is {expected}", op.at(&x, &y)));
            }
        }
    }
    wrong.truncate(20);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(said > 300 && known > 1500, "{said} refused, {known} known");
}

/// An operation of literals, each one of two that the program picks, is exact
/// (reference 3.3), a shift by the width and more too: what a wide type is
/// given is one of four numbers, which the program computes.
#[test]
fn literals_that_the_program_picks_are_exact() {
    let ops: [(&str, Gives); 8] = [
        ("+", |x, y, _| x + y),
        ("-", |x, y, _| x - y),
        ("*", |x, y, _| x * y),
        ("&", |x, y, _| x & y),
        ("|", |x, y, _| x | y),
        ("^", |x, y, _| x ^ y),
        ("<<", |x, y, _| x << usize::try_from(y).unwrap()),
        (">>", |x, y, _| x >> usize::try_from(y).unwrap()),
    ];
    let (mut wrong, mut calls) = (Vec::new(), 0);
    for w in WIDE {
        let (mut rng, mut source, mut asked) = (Rng::of(17, w.bits() as u64), String::new(), Vec::new());
        let counts: Vec<BigInt> = edges(Int("u16")).into_iter().filter(|n| *n <= BigInt::from(2 * w.bits() + 1)).collect();
        for (op, number) in ops {
            let (mut made, shift) = (0, op.len() == 2);
            while made < 60 {
                let mut pick = || {
                    let n = if rng.chance(50) { rng.pick(&edges(w)).clone() } else { random(w, &mut rng) };
                    // (so that sums, products and what is shifted up fit)
                    if matches!(op, "*" | "+" | "<<") {
                        n >> (1 + rng.below(w.bits()))
                    } else {
                        n
                    }
                };
                let (a, b, c, d) = (pick(), pick(), pick(), pick());
                let (c, d) = if shift { (rng.pick(&counts).clone(), rng.pick(&counts).clone()) } else { (c, d) };
                let all = [(1, 1), (1, 0), (0, 1), (0, 0)].map(|(p, q)| {
                    let (x, y) = (if p == 1 { &a } else { &b }, if q == 1 { &c } else { &d });
                    (p, q, number(x, y, w.bits()))
                });
                if all.iter().any(|(.., n)| !w.holds(n)) {
                    continue;
                }
                made += 1;
                let name = format!("l{}", asked.len());
                writeln!(
                    source,
                    "export \"{name}\" func {name}(p: bool, q: bool) -> {} => (if p {{ {a} }} else {{ {b} }}) {op} (if q {{ {c} }} else {{ {d} }})",
                    w.0
                )
                .unwrap();
                asked.push((name, all, format!("{{{a}, {b}}} {op} {{{c}, {d}}}")));
            }
        }
        let mut machine = Machine::new(&source, Options::default());
        for (name, all, text) in asked {
            for (p, q, expected) in all {
                calls += 1;
                let gave = machine.call(&name, &[wasmtime::Val::I32(p), wasmtime::Val::I32(q)], w);
                if gave.as_ref() != Some(&expected) {
                    wrong.push(format!("{text} as {}, {p} and {q}: {gave:?}, and is {expected}", w.0));
                }
            }
        }
    }
    wrong.truncate(20);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(calls == 3 * 8 * 60 * 4, "{calls} calls");
}

/// A cast to a range, and a promise, hold where the value is below it
/// (reference 2.10 and 12.5): a test build stops at any other. So does one
/// that tests its proofs where a place in memory holds a number that its type
/// has not.
#[test]
fn a_range_is_tested_over_all_the_limbs() {
    let one = || BigInt::from(1);
    let (mut wrong, mut taken, mut stopped) = (Vec::new(), 0, 0);
    for w in WIDE {
        let (bits, mut rng) = (w.bits(), Rng::of(13, w.bits() as u64));
        let most = one() << bits;
        let mut bounds = vec![one(), BigInt::from(10), one() << 64, (one() << 64) + 1, (one() << 64) - 1, &most - 1, one() << (bits - 1)];
        bounds.extend((0..6).map(|_| random(w, &mut rng) + 1).filter(|n| *n < most));
        for bound in bounds {
            let cast = format!("export \"f\" func f(x: {0}) -> {0} => x to {0}#({bound})\ntest \"t\" {{ assert true }}\n", w.0);
            let read = format!(
                "data cells = mut [0:{0}; 1]\nexport \"f\" func f(x: {0}) -> {0}#({bound}) {{\n  cells[0] = x\n  return (cells as *{0}#({bound})).*\n}}\n",
                w.0
            );
            let mut machines = [
                Machine::new(&cast, Options { tests: true, ..Options::default() }),
                Machine::new(&read, Options { test_proofs: true, ..Options::default() }),
            ];
            let near = [&bound - 1, bound.clone(), &bound + 1, &bound ^ one(), &bound ^ (one() << 64), &bound ^ (one() << (bits - 1))];
            let numbers = near.into_iter().chain(edges(w)).chain((0..40).map(|_| random(w, &mut rng))).filter(|n| w.holds(n));
            for n in numbers.collect::<Vec<_>>() {
                let expected = (n < bound).then(|| n.clone());
                *(if expected.is_some() { &mut taken } else { &mut stopped }) += 1;
                for (way, machine) in ["cast", "read"].into_iter().zip(&mut machines) {
                    let gave = machine.call("f", &w.values(&n), w);
                    if gave != expected {
                        wrong.push(format!("{n} {way} as {}#({bound}): {gave:?}", w.0));
                    }
                }
            }
        }
    }
    wrong.truncate(20);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(taken > 500 && stopped > 500, "{taken} below the bound, {stopped} not");
}

/// A chain of operations takes as many more bytes and locals as it is
/// longer, and each function that the compiler adds is there once.
#[test]
fn a_chain_costs_what_its_length_is() {
    let of = |chain: String| {
        let source = format!("export \"f\" func f(x: u512, y: u512, p: *mut u512) -> u512 {{\n{chain}\n}}\n");
        let module = compiled(&source, Options::default()).unwrap_or_else(|errors| panic!("{}", errors.join("\n")));
        let func = module.funcs.iter().find(|func| func.name == "f").expect("f");
        (emit(&module).len(), func.locals.len(), module.funcs.len())
    };
    let chains: [fn(usize) -> String; 9] = [
        |n| format!("  return x{}", " + y".repeat(n)),
        |n| format!("  return x{}", " * y + x".repeat(n)),
        |n| format!("  return x{}", " ^ y & x".repeat(n)),
        |n| format!("  return {}x{}", "~(".repeat(n / 16), " * y)".repeat(n / 16)),
        |n| format!("  return {}x{}", "max(y, ".repeat(n / 16), ")".repeat(n / 16)),
        |n| format!("{}  return x", "  p.* = x * p.*\n".repeat(n)),
        |n| format!("{}  return x", "  x += y\n  p.* ^= x\n".repeat(n)),
        |n| format!("  return x{}", " >> (y to u32) << 3".repeat(n)),
        |n| format!("  return {}x{}", "(((".repeat(n / 40), " ^ y) to u256) as u512)".repeat(n / 40)),
    ];
    for (i, chain) in chains.into_iter().enumerate() {
        let (small, twice, more) = (of(chain(200)), of(chain(400)), of(chain(800)));
        let (first, then) = (twice.0 - small.0, more.0 - twice.0);
        assert!(then <= 2 * first + first / 10, "chain {i}: {first} bytes more, and then {then}");
        assert!(more.1 <= small.1, "chain {i}: {} locals, and {} in the longer", small.1, more.1);
        assert!(more.2 == small.2, "chain {i}: {} functions, and {} in the longer", small.2, more.2);
    }
}
