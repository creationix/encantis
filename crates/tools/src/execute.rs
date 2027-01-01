//! Runs what a module exports, for the tools that compare what programs do.

use std::sync::OnceLock;

use encantis_core::lower::{ASSERT_FAIL, CLAIM_FALSE};

use crate::fuzz::hostgen;
use crate::fuzz::rng::Rng;

/// What a call of an export may use before it is taken not to end.
const FUEL: u64 = 3_000_000;
/// And what a test has: one of a program of `examples/` may compute a whole
/// picture, or sign a message, with each claim of it tested
const TEST_FUEL: u64 = 1_000_000_000;

fn engine() -> &'static wasmtime::Engine {
    static ENGINE: OnceLock<wasmtime::Engine> = OnceLock::new();
    ENGINE.get_or_init(|| {
        let mut config = wasmtime::Config::new();
        config.consume_fuel(true);
        wasmtime::Engine::new(&config).expect("an engine")
    })
}

/// A result as `fuzz-oracle.ts` writes it: an i64 in decimal, any other
/// number by the bits of the f64 it is.
fn shown(value: Option<&wasmtime::Val>) -> String {
    let bits = |f: f64| if f.is_nan() { "nan".to_string() } else { format!("{:x}", f.to_bits()) };
    match value {
        None => "none".into(),
        Some(wasmtime::Val::I32(n)) => bits(*n as f64),
        Some(wasmtime::Val::I64(n)) => format!("i{n}"),
        Some(wasmtime::Val::F32(f)) => bits(f32::from_bits(*f) as f64),
        Some(wasmtime::Val::F64(f)) => bits(f64::from_bits(*f)),
        Some(_) => "other".into(),
    }
}

/// Which exports are called.
#[derive(Clone, Copy, PartialEq)]
pub enum Which {
    /// The `test:` exports alone
    Tests,
    /// The others
    Exports,
    All,
}

/// What a module's exports did.
#[derive(Default)]
pub struct Ran {
    /// Each that was called, with what it gave, or `trap`
    pub calls: Vec<(String, String)>,
    /// Each that failed at a claim or a check of the test build: which
    /// place of its list
    pub said: Vec<(String, Claimed)>,
    /// One did not end in its fuel, or ran out of stack, which another
    /// engine may do at another depth
    pub endless: bool,
}

/// What the build says before it traps: which place of its list, and with
/// which numbers (`__claim_false`).
pub type Claimed = (i32, (i64, i64));

/// What an instance says to the host of it.
#[derive(Default)]
struct Heard {
    said: Option<Claimed>,
    /// How often it called the host's functions
    asked: usize,
    /// And the first of those calls, each with its arguments
    calls: Vec<String>,
}

/// How many calls of the host are told apart.
const ASKED: usize = 24;

type Store = wasmtime::Store<Heard>;

/// A register as a comment of a program says it (`fuzz::hostgen`).
fn register(ty: &wasmtime::ValType, said: &str) -> Option<wasmtime::Val> {
    use wasmtime::{Val, ValType};
    match (ty, said.strip_suffix('n')) {
        (ValType::I64, Some(n)) => n.parse::<u64>().ok().map(|n| Val::I64(n as i64)),
        (ValType::I32, None) => said.parse::<u32>().ok().map(|n| Val::I32(n as i32)),
        (ValType::F32, None) => said.parse::<f32>().ok().map(|n| Val::F32(n.to_bits())),
        (ValType::F64, None) => said.parse::<f64>().ok().map(|n| Val::F64(n.to_bits())),
        _ => None,
    }
}

fn registers(tys: impl ExactSizeIterator<Item = wasmtime::ValType>, said: &[&str]) -> Option<Vec<wasmtime::Val>> {
    let fits = tys.len() == said.len();
    tys.zip(said).map(|(ty, said)| register(&ty, said)).collect::<Option<_>>().filter(|_| fits)
}

/// An instance of a module, whose host gives it what the comments of its
/// program say (`fuzz::hostgen`), and the stand-in of a test for the rest.
fn instance(store: &mut Store, module: &wasmtime::Module, source: &str) -> Result<wasmtime::Instance, String> {
    use wasmtime::{Caller, ExternType, Global, Instance, Linker, Val};
    let mut own: Linker<Heard> = Linker::new(engine());
    let assert_fail = |mut caller: Caller<'_, Heard>, at: i32| caller.data_mut().said = Some((at, (0, 0)));
    own.func_wrap("test", ASSERT_FAIL, assert_fail).map_err(|e| e.to_string())?;
    let claim_false = |mut caller: Caller<'_, Heard>, at: i32, value: i64, bound: i64| caller.data_mut().said = Some((at, (value, bound)));
    own.func_wrap("test", CLAIM_FALSE, claim_false).map_err(|e| e.to_string())?;
    own.allow_shadowing(true);
    for import in module.imports() {
        let (from, name) = (import.module(), import.name());
        let Some(answers) = hostgen::gives(source, name).filter(|_| from != "test") else { continue };
        match import.ty() {
            ExternType::Global(ty) => {
                let Some(value) = answers[0].first().and_then(|said| register(ty.content(), said)) else { continue };
                let global = Global::new(&mut *store, ty, value).map_err(|e| e.to_string())?;
                own.define(&mut *store, from, name, global).map_err(|e| e.to_string())?;
            }
            ExternType::Func(ty) => {
                let answers: Option<Vec<Vec<Val>>> = answers.iter().map(|answer| registers(ty.results(), answer)).collect();
                let (Some(answers), called) = (answers, name.to_string()) else { continue };
                let answer = move |mut caller: Caller<'_, Heard>, args: &[Val], results: &mut [Val]| {
                    let heard = caller.data_mut();
                    results.copy_from_slice(&answers[heard.asked % answers.len()]);
                    heard.asked += 1;
                    if heard.calls.len() < ASKED {
                        let args: Vec<String> = args.iter().map(|arg| shown(Some(arg))).collect();
                        heard.calls.push(format!("{called}({})", args.join(", ")));
                    }
                    Ok(())
                };
                own.func_new(from, name, ty, answer).map_err(|e| e.to_string())?;
            }
            _ => {}
        }
    }
    let given = encantis_cli::given(&mut *store, module, &own, |_, _| {})?;
    Instance::new(store, module, &given).map_err(|e| format!("cannot instantiate: {e}"))
}

fn store(fuel: u64) -> Result<Store, String> {
    let mut store = Store::new(engine(), Heard::default());
    store.set_fuel(fuel).map_err(|e| e.to_string())?;
    Ok(store)
}

/// Calls the exports of a module that take nothing, in the order written:
/// the tests on one instance, and the others on one of their own, as what
/// one leaves in a global or in memory is there for the next.
pub fn run(bytes: &[u8], which: Which) -> Result<Ran, String> {
    use wasmtime::{Extern, Module, Val};
    let module = Module::new(engine(), bytes).map_err(|e| format!("the engine refuses the module: {e}"))?;
    let mut ran = Ran::default();
    for (tests, left_out) in [(false, Which::Tests), (true, Which::Exports)] {
        if which == left_out {
            continue;
        }
        let mut store = store(FUEL)?;
        // (the host of a program has no part in this)
        let instance = instance(&mut store, &module, "")?;
        for export in module.exports().filter(|e| e.name().starts_with("test:") == tests) {
            let name = export.name().to_string();
            let Some(Extern::Func(func)) = instance.get_export(&mut store, &name) else { continue };
            let ty = func.ty(&store);
            if ty.params().len() != 0 {
                continue;
            }
            let mut results = vec![Val::I32(0); ty.results().len()];
            store.set_fuel(if tests { TEST_FUEL } else { FUEL }).map_err(|e| e.to_string())?;
            store.data_mut().said = None;
            match func.call(&mut store, &[], &mut results) {
                // (a value of several registers is each of them, in order)
                Ok(()) if results.len() > 1 => {
                    let each: Vec<String> = results.iter().map(|value| shown(Some(value))).collect();
                    ran.calls.push((name, each.join(",")));
                }
                Ok(()) => ran.calls.push((name, shown(results.first()))),
                Err(trap) => {
                    let said = format!("{trap:#}");
                    if said.contains("fuel") || said.contains("call stack exhausted") {
                        ran.endless = true;
                    }
                    if let Some(claimed) = store.data().said.filter(|(at, _)| *at < 0) {
                        ran.said.push((name.clone(), claimed));
                    }
                    ran.calls.push((name, "trap".into()));
                }
            }
        }
    }
    Ok(ran)
}

/// Calls a module's exports as the comments of its program say that the
/// host does (`fuzz::hostgen`), each on an instance of its own: what each
/// gives, with the memory it leaves, or `trap`, and how it called the host.
pub fn host(bytes: &[u8], source: &str) -> Result<Ran, String> {
    use wasmtime::{Module, Val};
    let mut ran = Ran::default();
    let mut calls = hostgen::calls(source).peekable();
    if calls.peek().is_none() {
        return Ok(ran);
    }
    let module = Module::new(engine(), bytes).map_err(|e| format!("the engine refuses the module: {e}"))?;
    for (call, name, args) in calls {
        let mut store = store(FUEL)?;
        let instance = instance(&mut store, &module, source)?;
        // (a program that was made smaller may have lost the function, or
        // a parameter of it)
        let Some(func) = instance.get_func(&mut store, name) else { continue };
        let ty = func.ty(&store);
        let Some(given) = registers(ty.params(), &args) else { continue };
        let mut results = vec![Val::I32(0); ty.results().len()];
        let gave = match func.call(&mut store, &given, &mut results) {
            Ok(()) => {
                let each: Vec<String> = results.iter().map(|value| shown(Some(value))).collect();
                let left = instance.get_memory(&mut store, "memory").map_or(0, |memory| free_memory(memory.data(&store)));
                format!("{}; {left:x}", each.join(","))
            }
            Err(trap) => {
                let said = format!("{trap:#}");
                ran.endless |= said.contains("fuel") || said.contains("call stack exhausted");
                "trap".into()
            }
        };
        let asked: String = store.data().calls.iter().map(|call| format!("; {call}")).collect();
        ran.calls.push((call.to_string(), gave + &asked));
    }
    Ok(ran)
}

/// What is in the first page of a memory past where a program has its data
/// (which two compilers may lay out in another order), as one number.
fn free_memory(bytes: &[u8]) -> u32 {
    let free = bytes.get(hostgen::FREE as usize..65536).unwrap_or_default();
    let words = free.as_chunks::<4>().0.iter().map(|&word| u32::from_le_bytes(word));
    words.fold(0x811c_9dc5, |sum, word| (sum ^ word).wrapping_mul(0x0100_0193))
}

/// A register of an argument that is made up for a function.
#[derive(Clone, Debug)]
pub enum Made {
    /// An integer from the least to the most its type holds
    Number(i128, i128),
    Float,
    /// The address of zeros
    Address,
    /// How many elements lie there
    Length,
    /// The slots of an enum, with registers whose own types these are
    Slots(Vec<Made>, Vec<encantis_core::wasm::ValType>),
    /// The registers of one or another, of as many each: an optional that
    /// is none or there, a variant of an enum
    OneOf(Vec<Vec<Made>>),
}

impl Made {
    /// How many addresses it has at most.
    fn addresses(&self) -> usize {
        match self {
            Made::Address => 1,
            Made::Slots(made, _) => made.iter().map(Made::addresses).sum(),
            Made::OneOf(ways) => ways.iter().map(|way| way.iter().map(Made::addresses).sum()).max().unwrap_or(0),
            Made::Number(..) | Made::Float | Made::Length => 0,
        }
    }

    /// The registers, one way picked where there are several (the first
    /// where `first`), each with the type of its own where it is in a slot.
    fn registers(made: &[Made], first: bool, rng: &mut Rng) -> Vec<(Made, Option<encantis_core::wasm::ValType>)> {
        let mut out = Vec::new();
        for made in made {
            match made {
                Made::OneOf(ways) => out.extend(Made::registers(if first { &ways[0] } else { rng.pick(ways) }, first, rng)),
                Made::Slots(made, own) => {
                    let held = Made::registers(made, first, rng);
                    out.extend(held.into_iter().zip(own).map(|((made, inner), own)| (made, inner.or(Some(*own)))));
                }
                made => out.push((made.clone(), None)),
            }
        }
        out
    }
}

/// How often a function is called with arguments that are made up, and the
/// fuel each such call has: most need little, and a loop to a large number
/// says no more late than soon.
const TRIES: u64 = 40;
const LITTLE_FUEL: u64 = 100_000;

/// The numbers that are given, where a type holds them, beside the ones
/// that the program is written with: those near a length, a width, a wrap.
const NUMBERS: [i128; 26] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 16, 20, 31, 63, 100, 127, 200, 255, 300, 2000, 65535, -1, -128];

/// What the calls of functions with arguments that are made up did.
#[derive(Default)]
pub struct Tried {
    /// What a claim says is false, and in which function
    pub said: Vec<(String, Claimed)>,
    /// What each call did, in their order, up to one after which another
    /// build of the program may do something else and be right: one that a
    /// claim stopped, or that ran out of fuel or of stack
    pub calls: Vec<Call>,
}

/// A call, with its arguments, and what it gave: `trap`, or its results and
/// what is in memory after it.
#[derive(PartialEq)]
pub struct Call {
    pub call: String,
    pub gave: String,
    pub left: u64,
}

/// An instance of a module that functions are called on.
struct Live {
    store: Store,
    instance: wasmtime::Instance,
    memory: Option<wasmtime::Memory>,
    /// Where the zeros are that addresses are given of
    zeros: u32,
}

impl Live {
    fn new(module: &wasmtime::Module, source: &str, memory: &str, addresses: usize) -> Result<Live, String> {
        let mut store = store(FUEL)?;
        let instance = instance(&mut store, module, source)?;
        let memory = instance.get_memory(&mut store, memory);
        let zeros = match memory {
            Some(memory) if addresses > 0 => memory.grow(&mut store, addresses as u64).map_err(|e| e.to_string())? << 16,
            _ => 0,
        };
        Ok(Live { store, instance, memory, zeros: zeros as u32 })
    }

    /// The bytes in memory as one number, of the first million of them.
    fn left(&self) -> u64 {
        const MOST: usize = 1 << 20;
        let bytes = self.memory.map_or(&[][..], |memory| memory.data(&self.store));
        let words = bytes[..bytes.len().min(MOST)].as_chunks::<8>().0.iter().map(|&word| u64::from_le_bytes(word));
        words.fold(0, |sum, word| (sum ^ word).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(23))
    }
}

/// Calls functions with arguments that are made up, on one instance, and on
/// a new one after a trap, which may leave an assignment half made: each
/// function by the name of its export, with what its registers take. The
/// module exports its memory, as `memory`, where it has one: what an address
/// is given are zeros past all that the program has there, a page for each.
/// A proof that is wrong by one is wrong where two numbers are the same, or
/// next to each other: so half of what is given is `near`, the numbers of
/// the program and those beside them, and some calls give one number alone.
/// The arguments are the same for another build of the program, and so is
/// what the host answers (`source`).
pub fn try_out(bytes: &[u8], source: &str, memory: &str, near: &[i128], funcs: &[(String, Vec<Made>)]) -> Result<Tried, String> {
    use encantis_core::wasm::ValType as Own;
    use wasmtime::{Extern, Module, Val, ValType};
    let module = Module::new(engine(), bytes).map_err(|e| format!("the engine refuses the module: {e}"))?;
    let addresses = funcs.iter().map(|(_, made)| made.iter().map(Made::addresses).sum()).max().unwrap_or(0);
    let mut live = Live::new(&module, source, memory, addresses)?;
    let (mut tried, mut the_same) = (Tried::default(), true);
    for (index, (name, made)) in funcs.iter().enumerate() {
        let func = |live: &mut Live| live.instance.get_export(&mut live.store, name).and_then(Extern::into_func);
        let Some(first) = func(&mut live) else { continue };
        let ty = first.ty(&live.store);
        let mut results = vec![Val::I32(0); ty.results().len()];
        let mut rng = Rng::of(TRIES, index as u64);
        for try_number in 0..if made.is_empty() { 1 } else { TRIES } {
            let registers = Made::registers(made, try_number == 0, &mut rng);
            let mut page = 0;
            let one = (try_number % 4 == 3).then(|| if near.is_empty() { *rng.pick(&NUMBERS) } else { *rng.pick(near) });
            let mut number = |least: i128, most: i128| {
                let fits = |n: &i128| least <= *n && *n <= most;
                // (the first try is of what is least)
                if try_number == 0 {
                    return if fits(&0) { 0 } else { least };
                }
                if let Some(one) = one.filter(fits) {
                    return one;
                }
                let from: &[i128] = if near.is_empty() || rng.chance(50) { &NUMBERS } else { near };
                let held: Vec<i128> = from.iter().copied().chain([least, most]).filter(fits).collect();
                *rng.pick(&held)
            };
            let args: Vec<Val> = registers
                .into_iter()
                .zip(ty.params())
                .map(|((made, own), ty)| {
                    let own = own.unwrap_or(match ty {
                        ValType::I64 => Own::I64,
                        ValType::F32 => Own::F32,
                        ValType::F64 => Own::F64,
                        _ => Own::I32,
                    });
                    let number = match made {
                        Made::Number(least, most) => number(least, most),
                        Made::Float => number(-1000, 1 << 40),
                        Made::Address => {
                            page += 1;
                            i128::from(live.zeros) + (page - 1) * 65536
                        }
                        Made::Length => number(0, 5000),
                        Made::Slots(..) | Made::OneOf(_) => unreachable!("these are registers"),
                    };
                    let bits = match own {
                        Own::I32 => u64::from(number as u32),
                        Own::I64 => number as u64,
                        Own::F32 => u64::from((number as f32 + 0.5).to_bits()),
                        Own::F64 => (number as f64 + 0.5).to_bits(),
                    };
                    match ty {
                        ValType::I64 => Val::I64(bits as i64),
                        ValType::F32 => Val::F32(bits as u32),
                        ValType::F64 => Val::F64(bits),
                        _ => Val::I32(bits as i32),
                    }
                })
                .collect();
            live.store.set_fuel(LITTLE_FUEL).map_err(|e| e.to_string())?;
            live.store.data_mut().said = None;
            let Some(func) = func(&mut live) else { break };
            let ended = func.call(&mut live.store, &args, &mut results);
            let claimed = live.store.data().said.filter(|(at, _)| *at < 0);
            let (gave, left) = match &ended {
                Ok(()) => (results.iter().map(|value| shown(Some(value))).collect::<Vec<_>>().join(","), live.left()),
                Err(trap) => {
                    let why = format!("{trap:#}");
                    the_same &= claimed.is_none() && !why.contains("fuel") && !why.contains("call stack exhausted");
                    ("trap".into(), 0)
                }
            };
            if the_same {
                let args: Vec<String> = args.iter().map(|value| shown(Some(value))).collect();
                tried.calls.push(Call { call: format!("{name}({})", args.join(", ")), gave, left });
            }
            if ended.is_err() {
                live = Live::new(&module, source, memory, addresses)?;
            }
            if let (Err(_), Some(claimed)) = (&ended, claimed) {
                tried.said.push((name.clone(), claimed));
                break;
            }
        }
    }
    Ok(tried)
}
