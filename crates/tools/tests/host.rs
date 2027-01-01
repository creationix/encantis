//! The host's edge (reference 7.2, What the host sees), asked three times
//! over: what the reference says of a value, written out here by hand for
//! each type (`Is`); the list of what is checked (`encantis_core::host`),
//! interpreted; and the module, called. For registers made up at the edges
//! of each type, all three say the same of whether the call traps: of what
//! the host calls an exported function with, of what an imported one
//! answers, and of what one is given (reference 9.6, At the host).

use encantis_core::host::{from_host, named, to_host, Check, Wrong};
use encantis_core::load::Sources;
use encantis_core::sema::{self, types::Types};
use encantis_core::wasm::{emit::emit, ExportKind, Imported, ValType};
use encantis_core::{compile, Options};
use num_bigint::BigUint;

/// The memory that addresses are given in: one page.
const MEMORY: u64 = 65536;

/// What a part of a value is, as the reference says it.
#[derive(Clone, Debug)]
enum Is {
    /// Every number is one
    Any,
    /// Every 64 bits are
    Wide,
    /// `*T` of so many bytes
    One(u64),
    /// `?*T`
    MaybeOne(u64),
    /// `[*]T`, `*[!]T`
    Address,
    /// `[]T` of elements of so many bytes
    Slice(u64),
    /// `?[]T`
    MaybeSlice(u64),
    /// An unsigned number up to this one
    UpTo(u64),
    /// The same in 64 bits
    WideUpTo(u64),
    /// A number of several limbs, the lowest first, up to this one
    LimbsUpTo(&'static [u64]),
    /// A signed number of so many bits
    Signed(u32),
    /// A struct, a tuple, an array
    All(Vec<Is>),
    /// An enum: what each variant holds, and how many slots there are
    Variants(usize, Vec<Vec<Is>>),
    /// Of what goes out to the host: the address of an extern struct that
    /// is aligned to so many bytes, or none
    Aligned(u64),
    /// And a slice of such structs
    AlignedSlice(u64),
}

use Is::*;

impl Is {
    fn registers(&self) -> usize {
        match self {
            Slice(_) | MaybeSlice(_) | AlignedSlice(_) => 2,
            All(parts) => parts.iter().map(Is::registers).sum(),
            Variants(slots, _) => 1 + slots,
            LimbsUpTo(most) => most.len(),
            _ => 1,
        }
    }

    /// Whether the registers are a value that the program takes. What the
    /// variants of an enum hold is in the low half of a slot of 64 bits.
    fn holds(&self, registers: &[u64], check_host: bool) -> bool {
        let low = |register: usize| registers[register] & 0xffff_ffff;
        let there = |address: u64, bytes: u64| address + bytes <= MEMORY;
        match self {
            Any | Wide => true,
            One(bytes) => low(0) != 0 && there(low(0), *bytes),
            MaybeOne(bytes) => low(0) == 0 || there(low(0), *bytes),
            Address => low(0) != 0,
            // (the empty slice may be at 0)
            Slice(each) => (low(0) != 0 || low(1) == 0) && there(low(0), low(1) * each),
            MaybeSlice(each) => low(0) == 0 || there(low(0), low(1) * each),
            UpTo(most) => !check_host || low(0) <= *most,
            WideUpTo(most) => !check_host || registers[0] <= *most,
            LimbsUpTo(most) => !check_host || registers[..most.len()].iter().rev().le(most.iter().rev()),
            Signed(bits) => {
                let value = low(0) as u32 as i32;
                let past = 32 - bits;
                !check_host || value << past >> past == value
            }
            Aligned(to) => low(0) % to == 0,
            AlignedSlice(to) => low(1) == 0 || low(0) % to == 0,
            All(parts) => of_parts(parts, registers, check_host),
            Variants(_, variants) => match variants.get(low(0) as usize) {
                Some(held) => of_parts(held, &registers[1..], check_host),
                None if check_host => false,
                // (the tag of an enum of two is read as a bool)
                None if variants.len() == 2 => of_parts(&variants[1], &registers[1..], check_host),
                None => true,
            },
        }
    }

    /// The numbers near what each register is held to.
    fn edges(&self) -> Vec<Vec<u64>> {
        const LAST: u64 = 0xffff_ffff;
        // (at the start of memory, at its end, and one past what fits)
        let addresses = |bytes: u64| vec![0, 1, 8, MEMORY - bytes, MEMORY - bytes + 1, MEMORY, LAST];
        let slice = |each: u64| {
            let (all, wraps) = (MEMORY / each, (1 << 32) / each);
            let lengths = [0, 1, all, all - 1, all + 1, (MEMORY - 8) / each, (MEMORY - 8) / each + 1, wraps - 1, wraps, wraps + 1, LAST];
            vec![addresses(each), lengths.into_iter().filter(|&length| length <= LAST).collect()]
        };
        match self {
            Any => vec![vec![0, 1, LAST]],
            Wide => vec![vec![0, 1, u64::MAX]],
            One(bytes) | MaybeOne(bytes) => vec![addresses(*bytes)],
            Address => vec![vec![0, 1, MEMORY, LAST]],
            Slice(each) | MaybeSlice(each) => slice(*each),
            UpTo(most) => vec![vec![0, 1, *most, most + 1, most + 256, LAST]],
            WideUpTo(most) => vec![vec![0, 1, *most, most + 1, 1 << 32, (1 << 32) + most, u64::MAX]],
            LimbsUpTo(most) => {
                let near = |&limb: &u64| {
                    let mut near = vec![0, 1, limb, limb.wrapping_add(1), limb.wrapping_sub(1), u64::MAX];
                    near.sort();
                    near.dedup();
                    near
                };
                most.iter().map(near).collect()
            }
            Signed(bits) => {
                let half = 1i64 << (bits - 1);
                vec![[0, 1, half - 1, half, 2 * half - 1, -1, -half, -half - 1].map(|n| n as u32 as u64).to_vec()]
            }
            Aligned(to) => vec![vec![0, 1, 8, 8 + to / 2, 8 + to, MEMORY - 1]],
            AlignedSlice(to) => vec![vec![0, 1, 8, 8 + to / 2, 8 + to, MEMORY - 1], vec![0, 1, LAST]],
            All(parts) => parts.iter().flat_map(Is::edges).collect(),
            Variants(slots, variants) => {
                let mut out: Vec<Vec<u64>> = vec![Vec::new(); 1 + slots];
                out[0] = (0..variants.len() as u64).chain([variants.len() as u64, 256, LAST]).collect();
                for held in variants {
                    for (slot, edges) in held.iter().flat_map(Is::edges).enumerate() {
                        out[1 + slot].extend(edges);
                    }
                }
                for edges in &mut out {
                    edges.sort();
                    edges.dedup();
                    if edges.is_empty() {
                        edges.push(0);
                    }
                }
                out
            }
        }
    }
}

fn of_parts(parts: &[Is], registers: &[u64], check_host: bool) -> bool {
    let mut at = 0;
    parts.iter().all(|part| {
        let here = at;
        at += part.registers();
        part.holds(&registers[here..], check_host)
    })
}

/// Whether what is checked lets a value in.
fn passes(checks: &[Check], registers: &[u64]) -> bool {
    let low = |register: u32| registers[register as usize] & 0xffff_ffff;
    let wrong = |wrong: &Wrong| match *wrong {
        Wrong::Null(address) => low(address) == 0,
        Wrong::NullWithElements(address) => low(address) == 0 && low(address + 1) != 0,
        Wrong::PastEnd { address, bytes } => low(address) + bytes > MEMORY,
        Wrong::ElementsPastEnd { address, each } => low(address) + low(address + 1) * each > MEMORY,
        Wrong::Above { register, most, wide: false } => low(register) > most,
        Wrong::Above { register, most, wide: true } => registers[register as usize] > most,
        Wrong::AboveWide { register, limbs, most } => {
            let limbs = registers[register as usize..][..limbs as usize].iter();
            let value = limbs.rev().fold(BigUint::ZERO, |above, &limb| (above << 64) + limb);
            value > BigUint::from(most)
        }
        Wrong::NotExtended { register, bits } => {
            let value = low(register) as u32;
            let extended = if bits == 8 { value as i8 as i32 } else { value as i16 as i32 };
            extended as u32 != value
        }
        Wrong::NoVariant { tag, variants } => low(tag) >= variants.into(),
        Wrong::Misaligned { address, align } => low(address) % u64::from(align) != 0,
    };
    checks.iter().all(|check| match check {
        Check::Refused(any) => !any.iter().any(wrong),
        Check::There(address, checks) => low(*address) == 0 || passes(checks, registers),
        Check::Holds { tag, each, .. } => named(low(*tag) as u32, each.len()).is_none_or(|variant| passes(&each[variant], registers)),
    })
}

/// A type, its declarations before it, and what it is.
fn types() -> Vec<(&'static str, &'static str, Is)> {
    let pointer = || One(1);
    let inner = || Variants(1, vec![vec![One(1)], vec![One(1)]]);
    let number_or_pointer = || Variants(1, vec![vec![One(1)], vec![UpTo(255)]]);
    vec![
        ("", "*u8", One(1)),
        ("", "*mut u32", One(4)),
        ("", "*[3]u16", One(6)),
        ("", "*(u8, u32)", One(5)),
        ("type X = extern (a: u8, b: u32)", "*X", One(8)),
        ("type P = *u32", "P", One(4)),
        ("type Spot = brand *u32", "Spot", One(4)),
        ("", "**u8", One(4)),
        ("", "?*u32", MaybeOne(4)),
        ("", "?*[4]u8", MaybeOne(4)),
        ("", "[*]u8", Address),
        ("", "?[*]u8", Any),
        ("", "*[!]u8", Address),
        ("", "?*[!]u8", Any),
        ("", "[]u8", Slice(1)),
        ("", "[]mut u32", Slice(4)),
        ("", "[](a: u8, b: u16)", Slice(3)),
        ("", "[][]u8", Slice(8)),
        ("type Name = brand []u8", "Name", Slice(1)),
        ("", "?[]u8", MaybeSlice(1)),
        ("", "?[]mut u64", MaybeSlice(8)),
        // (structs, tuples and arrays: each part of them)
        ("", "(p: *u8, s: []u16)", All(vec![One(1), Slice(2)])),
        ("", "[2]*u32", All(vec![One(4), One(4)])),
        ("type In = (n: u8, p: ?*u8)", "(In, *u16)", All(vec![All(vec![UpTo(255), MaybeOne(1)]), One(2)])),
        ("type X = extern (a: u8, p: *u8)", "X", All(vec![UpTo(255), One(1)])),
        // (numbers)
        ("", "u8", UpTo(255)),
        ("", "u16", UpTo(65535)),
        ("", "i8", Signed(8)),
        ("", "i16", Signed(16)),
        ("", "bool", UpTo(1)),
        ("", "u32", Any),
        ("", "i32", Any),
        ("", "u64", Wide),
        ("", "i64", Wide),
        ("", "u32#6", UpTo(5)),
        ("", "u32#1", UpTo(0)),
        ("", "u8#16", UpTo(15)),
        ("", "u32#4294967295", UpTo(0xffff_fffe)),
        ("", "u64#10", WideUpTo(9)),
        ("", "u64#1", WideUpTo(0)),
        ("", "u64#(1 << 40)", WideUpTo((1 << 40) - 1)),
        ("", "u128", All(vec![Wide, Wide])),
        ("", "u128#10", LimbsUpTo(&[9, 0])),
        ("", "u128#1", LimbsUpTo(&[0, 0])),
        ("", "u128#(1 << 64)", LimbsUpTo(&[u64::MAX, 0])),
        ("", "u128#((1 << 64) + 1)", LimbsUpTo(&[0, 1])),
        ("", "u128#(1 << 127)", LimbsUpTo(&[u64::MAX, u64::MAX >> 1])),
        ("", "u128#((1 << 128) - 1)", LimbsUpTo(&[u64::MAX - 1, u64::MAX])),
        ("", "u256#(1 << 128)", LimbsUpTo(&[u64::MAX, u64::MAX, 0, 0])),
        ("", "u256#((5 << 192) + 7)", LimbsUpTo(&[6, 0, 0, 5])),
        ("", "u512#((3 << 320) + (1 << 64))", LimbsUpTo(&[u64::MAX, 0, 0, 0, 0, 3, 0, 0])),
        ("type Id = brand u128#1000", "(n: u8, id: Id)", All(vec![UpTo(255), LimbsUpTo(&[999, 0])])),
        ("enum E { A(x: u128#10), B(p: *u32, y: i8), C }", "E", {
            Variants(2, vec![vec![LimbsUpTo(&[9, 0])], vec![One(4), Signed(8)], vec![]])
        }),
        ("type Slot = brand u32#8", "Slot", UpTo(7)),
        ("type Flag = brand bool", "Flag", UpTo(1)),
        ("", "(a: u8, b: [2]i8, c: bool)", All(vec![UpTo(255), All(vec![Signed(8), Signed(8)]), UpTo(1)])),
        // (enums: under the tag of each variant what it holds)
        ("enum E { N, O, S, W }", "E", Variants(0, vec![vec![], vec![], vec![], vec![]])),
        ("enum E { U, V }", "E", Variants(0, vec![vec![], vec![]])),
        ("enum E { One }", "E", Variants(0, vec![vec![]])),
        ("enum E { A(p: *u8) }", "E", Variants(1, vec![vec![pointer()]])),
        ("enum E { A(p: *u8), U }", "E", Variants(1, vec![vec![pointer()], vec![]])),
        ("enum E { U, A(p: *u8) }", "E", Variants(1, vec![vec![], vec![pointer()]])),
        ("enum E { A(p: *u8), B(q: *u8) }", "E", inner()),
        ("enum E { A(p: *u8), B(q: *u8), C(r: *u8) }", "E", Variants(1, vec![vec![pointer()], vec![pointer()], vec![pointer()]])),
        ("enum E { U, A(p: *u8), B(q: *u8) }", "E", Variants(1, vec![vec![], vec![pointer()], vec![pointer()]])),
        ("enum E { A(p: *u8), B(q: *u8), U }", "E", Variants(1, vec![vec![pointer()], vec![pointer()], vec![]])),
        (
            "enum E { A(p: *u8), U, B(q: *u8), C(r: *u8) }",
            "E",
            Variants(1, vec![vec![pointer()], vec![], vec![pointer()], vec![pointer()]]),
        ),
        ("enum E { U, A(p: *u8), B(q: *u8), C(r: *u8), V }", "E", {
            Variants(1, vec![vec![], vec![pointer()], vec![pointer()], vec![pointer()], vec![]])
        }),
        ("enum E { A(p: *u8), U, B(q: *u8), V, C(r: *u8) }", "E", {
            Variants(1, vec![vec![pointer()], vec![], vec![pointer()], vec![], vec![pointer()]])
        }),
        ("enum E { A(p: *u8, n: u8), B(q: *u8), C(r: *u8, m: *u8) }", "E", {
            Variants(2, vec![vec![pointer(), UpTo(255)], vec![pointer()], vec![pointer(), pointer()]])
        }),
        ("enum E { A(s: []u32), B(o: ?[]u32), C(n: u8, b: bool) }", "E", {
            Variants(2, vec![vec![Slice(4)], vec![MaybeSlice(4)], vec![UpTo(255), UpTo(1)]])
        }),
        // (in slots of 64 bits, and beside a float)
        ("enum E { A(x: u8), B(y: u64) }", "E", Variants(1, vec![vec![UpTo(255)], vec![Wide]])),
        ("enum E { A(p: *u32), B(y: u64#10), C(z: i16) }", "E", Variants(1, vec![vec![One(4)], vec![WideUpTo(9)], vec![Signed(16)]])),
        ("enum E { A(s: []u8), B(y: i64, z: f64), C(o: ?*u16, x: f32) }", "E", {
            Variants(2, vec![vec![Slice(1)], vec![Wide, Wide], vec![MaybeOne(2), Any]])
        }),
        ("enum E { A(s: *u8), B(x: f32) }", "E", Variants(1, vec![vec![One(1)], vec![Any]])),
        ("enum E { A(v: [2]*u8, k: (a: i8, b: bool)), B }", "E", {
            Variants(4, vec![vec![All(vec![One(1), One(1)]), All(vec![Signed(8), UpTo(1)])], vec![]])
        }),
        // (enums in enums, at one depth and at several)
        ("enum I { P, Q(b: bool) }\nenum E { X(i: I), Y }", "E", {
            Variants(2, vec![vec![Variants(1, vec![vec![], vec![UpTo(1)]])], vec![]])
        }),
        ("enum I { A(p: *u8), B(q: *u8) }\nenum E { C(i: I), D(j: I) }", "E", Variants(2, vec![vec![inner()], vec![inner()]])),
        ("enum I { A(p: *u8), B(q: *u8) }\nenum E { C(i: I, n: u8), D(j: I), U }", "E", {
            Variants(3, vec![vec![inner(), UpTo(255)], vec![inner()], vec![]])
        }),
        ("enum I { A(p: *u8), B(n: u8) }\nenum J { C(i: I), D(j: I) }\nenum E { F(i: I), G(j: J) }", "E", {
            Variants(3, vec![vec![number_or_pointer()], vec![Variants(2, vec![vec![number_or_pointer()], vec![number_or_pointer()]])]])
        }),
        ("enum I { A(x: u8), B(y: u64) }\nenum E { C(i: I), D(z: u64, p: *u8) }", "E", {
            Variants(2, vec![vec![Variants(1, vec![vec![UpTo(255)], vec![Wide]])], vec![Wide, One(1)]])
        }),
        ("enum E { A(p: *u8), B }", "[2]E", {
            let one = || Variants(1, vec![vec![pointer()], vec![]]);
            All(vec![one(), one()])
        }),
    ]
}

/// A type of what goes out, its declarations before it, and what the host
/// is promised of it.
fn types_out() -> Vec<(&'static str, &'static str, Is)> {
    vec![
        ("type X = extern (a: u8, b: u32)", "*X", Aligned(4)),
        ("type X = extern (a: u8, b: u32)", "?*mut X", Aligned(4)),
        ("type X = extern (a: u8, b: u64)", "*[3]X", Aligned(8)),
        ("type X = extern (a: u8, b: u16)", "*[2][3]X", Aligned(2)),
        ("type X = extern (a: u8, b: u32)", "[*]X", Aligned(4)),
        ("type X = extern (a: u8, b: u32)", "[]X", AlignedSlice(4)),
        ("type X = extern (a: u8, b: f64)", "?[]mut X", AlignedSlice(8)),
        ("type X = extern (a: u8, b: u32)", "[][2]X", AlignedSlice(4)),
        ("type I = extern (p: *u8, n: u64)\ntype X = extern (a: u8, i: I)", "*X", Aligned(8)),
        ("type X = extern (a: u8, b: u32)\ntype P = brand *X", "P", Aligned(4)),
        ("type X = extern (a: u8, b: u32)", "(n: u8, p: *X, s: [2][]X)", {
            All(vec![Any, Aligned(4), All(vec![AlignedSlice(4), AlignedSlice(4)])])
        }),
        ("type X = extern (a: u8, b: u32)\nenum E { A(p: *X), B(n: u8), C(s: []X) }", "E", {
            Variants(2, vec![vec![Aligned(4)], vec![Any], vec![AlignedSlice(4)]])
        }),
        ("type X = extern (a: u8, b: u32)\nenum E { A(p: *X), B(n: u64) }", "E", Variants(1, vec![vec![Aligned(4)], vec![Wide]])),
        // (nothing is promised of what no struct of C's lies at, nor of an
        // address behind an address)
        ("type X = extern (a: u8, b: u8)", "*X", Any),
        ("type X = extern (a: u8, b: u32)", "**X", Any),
        ("type X = extern (a: u8, b: u32)", "*(X, X)", Any),
        ("type X = extern (a: u8, b: u32)", "X", All(vec![Any, Any])),
        ("", "*u32", Any),
        ("", "[]u64", All(vec![Any, Any])),
        ("", "(a: u8, b: bool)", All(vec![Any, Any])),
    ]
}

/// Which way a value crosses.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    /// An exported function is called with it
    Argument,
    /// An imported function answers with it, alone or among other results
    Answer,
    OneOfSeveral,
    /// An imported function is given it
    Given,
}

/// A program in which a value of the type crosses. Where it can, the type
/// is beside a number on each side of it, so that no register is the first.
/// The function that the host calls gives 12 where the value was taken, and
/// gives an answer of the host back as it is.
fn source(declared: &str, ty: &str, way: Way) -> String {
    let program = match way {
        Way::Argument => format!("export func f(before: u32, x: {ty}, after: f64) -> u32 => before + 7"),
        Way::Answer => format!("import \"env\" \"x\" func give() -> {ty}\nexport func f() -> {ty} => give()"),
        Way::OneOfSeveral => {
            let results = format!("(before: u32, x: {ty}, after: f64)");
            format!("import \"env\" \"x\" func give(n: u32) -> {results}\nexport func f() -> {results} => give(5)")
        }
        // (an imported global is trusted, so it holds whatever is made up)
        Way::Given => format!(
            "import \"env\" (\n  \"x\" global x: {ty}\n  \"take\" func take(before: u32, x: {ty}, after: f64) -> u32\n)\nexport func f() -> u32 => take(5, x, 1.5)"
        ),
    };
    format!("export memory 1\n{declared}\n{program}\n")
}

/// Every way to pick one of each, and of more than there is time for, so
/// many spread over them.
fn picks(edges: &[Vec<u64>]) -> Vec<Vec<u64>> {
    const MOST: u64 = 6000;
    let all: u64 = edges.iter().map(|edges| edges.len() as u64).product();
    // (a step that shares no factor with how many there are reaches each)
    let step = if all <= MOST { 1 } else { (all / MOST..).find(|step| (2..=13).all(|n| step % n != 0)).unwrap() };
    let pick = |mut n: u64| {
        let of = |edges: &Vec<u64>| {
            let one = edges[(n % edges.len() as u64) as usize];
            n /= edges.len() as u64;
            one
        };
        edges.iter().map(of).collect()
    };
    (0..all.min(MOST)).map(|n| pick(n * step % all)).collect()
}

fn checked(source: &str) -> (Types, sema::types::TyId) {
    let sources = Sources::of("main.ents", source).unwrap_or_else(|e| panic!("{}\n{source}", e.message));
    let checked = sema::check(&sources, &sema::Options { tests: false, tested: &[] });
    let ty = checked.program.funcs[0].locals[1].ty;
    (checked.program.types, ty)
}

fn value(ty: ValType, bits: u64) -> wasmtime::Val {
    match ty {
        ValType::I32 => wasmtime::Val::I32(bits as i32),
        ValType::I64 => wasmtime::Val::I64(bits as i64),
        ValType::F32 => wasmtime::Val::F32(bits as u32),
        ValType::F64 => wasmtime::Val::F64(bits),
    }
}

/// The values as their bits, to be compared.
fn bits(values: &[wasmtime::Val]) -> Vec<u64> {
    let of = |value: &wasmtime::Val| match *value {
        wasmtime::Val::I32(n) => n as u32 as u64,
        wasmtime::Val::I64(n) => n as u64,
        wasmtime::Val::F32(n) => n as u64,
        wasmtime::Val::F64(n) => n,
        _ => panic!("a number"),
    };
    values.iter().map(of).collect()
}

/// Whether the value crosses, each time the module is called with others.
struct Crossing {
    engine: wasmtime::Engine,
    module: wasmtime::Module,
    way: Way,
    store: wasmtime::Store<Vec<wasmtime::Val>>,
    f: Option<wasmtime::Func>,
}

impl Crossing {
    fn new(engine: &wasmtime::Engine, bytes: &[u8], way: Way) -> Crossing {
        let module = wasmtime::Module::new(engine, bytes).expect("a module that is valid");
        Crossing { engine: engine.clone(), module, way, store: wasmtime::Store::new(engine, Vec::new()), f: None }
    }

    /// The function `f` of an instance: with what the host answers in the
    /// store, and what it is given left there.
    fn instance(&mut self, globals: &[wasmtime::Val]) -> wasmtime::Func {
        use wasmtime::{ExternType, Func, Global, Instance, Store, Val};
        self.store = Store::new(&self.engine, Vec::new());
        let mut globals = globals.iter();
        let mut given = Vec::new();
        for import in self.module.imports() {
            given.push(match import.ty() {
                ExternType::Global(ty) => Global::new(&mut self.store, ty, *globals.next().expect("a register")).expect("a global").into(),
                ExternType::Func(ty) if import.name() == "take" => {
                    let take = |mut caller: wasmtime::Caller<'_, Vec<Val>>, args: &[Val], results: &mut [Val]| {
                        *caller.data_mut() = args.to_vec();
                        results[0] = Val::I32(12);
                        Ok(())
                    };
                    Func::new(&mut self.store, ty, take).into()
                }
                ExternType::Func(ty) => {
                    let give = |caller: wasmtime::Caller<'_, Vec<Val>>, _: &[Val], results: &mut [Val]| {
                        results.copy_from_slice(caller.data());
                        Ok(())
                    };
                    Func::new(&mut self.store, ty, give).into()
                }
                _ => panic!("no import of the test's"),
            });
        }
        let instance = Instance::new(&mut self.store, &self.module, &given).expect("an instance");
        instance.get_func(&mut self.store, "f").expect("f")
    }

    /// Whether the value was taken, whole, and gave what it should.
    fn crosses(&mut self, given: &[wasmtime::Val]) -> bool {
        use wasmtime::Val;
        let beside: Vec<Val> = [&[Val::I32(5)], given, &[Val::F64(1.5f64.to_bits())]].concat();
        let f = match (self.way, self.f) {
            (Way::Given, _) => self.instance(given),
            (_, Some(f)) => f,
            _ => self.instance(&[]),
        };
        self.f = Some(f);
        let (args, answer, results) = match self.way {
            Way::Argument => (beside, vec![], vec![Val::I32(12)]),
            Way::Answer => (vec![], given.to_vec(), given.to_vec()),
            Way::OneOfSeveral => (vec![], beside.clone(), beside),
            Way::Given => (vec![], vec![], vec![Val::I32(12)]),
        };
        *self.store.data_mut() = answer;
        let mut gave = results.clone();
        gave.fill(Val::I32(0));
        if f.call(&mut self.store, &args, &mut gave).is_err() {
            return false;
        }
        assert_eq!(bits(&gave), bits(&results), "what the program gives");
        if self.way == Way::Given {
            let taken = [vec![5], bits(given), vec![1.5f64.to_bits()]].concat();
            assert_eq!(bits(self.store.data()), taken, "what the host is given");
        }
        true
    }
}

#[test]
fn what_the_host_gives_and_is_given_is_checked_at_each_edge() {
    let mut config = wasmtime::Config::new();
    config.wasm_backtrace_max_frames(None);
    let engine = wasmtime::Engine::new(&config).expect("an engine");
    let mut wrong = Vec::new();
    let mut calls = 0;
    let ways = |out: bool| if out { &[Way::Given][..] } else { &[Way::Argument, Way::Answer, Way::OneOfSeveral][..] };
    let all = types().into_iter().map(|of| (of, false)).chain(types_out().into_iter().map(|of| (of, true)));
    for ((declared, ty, is), out) in all {
        // (what the type is, in a program of the simplest kind)
        let (types, id) = checked(&source(declared, ty, Way::Argument));
        let registers = types.val_types(id);
        assert_eq!(registers.len(), is.registers(), "{ty}: the registers of {is:?}");
        for (&way, check_host) in ways(out).iter().flat_map(|way| [(way, false), (way, true)]) {
            let compiled = compile(&source(declared, ty, way), Options { check_host, ..Options::default() });
            let module = compiled.module.unwrap_or_else(|| panic!("{way:?} {ty}: {:?}", compiled.diagnostics));
            let checks = if out { to_host(&types, id) } else { from_host(&types, id, check_host) };
            // Where nothing is checked no function is added
            let ExportKind::Func(entered) = module.exports.iter().find(|export| export.name == "f").expect("f").kind else { panic!() };
            let imported = module.imports.iter().filter(|import| matches!(import.what, Imported::Func { .. })).count();
            let entered = &module.funcs[entered as usize - imported].name;
            let around = [entered, &module.funcs[0].name].into_iter().any(|name| name == "f%entry" || name == "give" || name == "take");
            assert_eq!(around, !checks.is_empty(), "{way:?} {declared} {ty}, --check-host {check_host}");
            let mut crossing = Crossing::new(&engine, &emit(&module), way);
            for given in picks(&is.edges()) {
                // (what is in a slot of 64 bits may have anything above it)
                for high in [0, 1 << 40] {
                    let is_wide = registers.contains(&ValType::I64);
                    let given: Vec<u64> =
                        given.iter().zip(&registers).map(|(&n, ty)| if *ty == ValType::I64 { n | high } else { n }).collect();
                    let values: Vec<wasmtime::Val> = given.iter().zip(&registers).map(|(&n, &ty)| value(ty, n)).collect();
                    let crossed = crossing.crosses(&values);
                    // (that a number it gives is one of its type is the
                    // program's word, which no flag asks)
                    let (expected, listed) = (is.holds(&given, check_host && !out), passes(&checks, &given));
                    calls += 1;
                    if (crossed, listed) != (expected, expected) {
                        wrong.push(format!(
                            "{way:?} {declared} {ty}, --check-host {check_host}, {given:x?}: the reference {expected}, the list {listed}, the module {crossed}"
                        ));
                    }
                    if !is_wide {
                        break;
                    }
                }
            }
        }
    }
    wrong.truncate(20);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(calls > 100_000, "{calls} calls");
}

/// Enums in enums: what is written grows with the depth, and does not
/// double with each.
#[test]
fn enums_in_enums_are_checked_in_bytes_that_grow_with_the_depth() {
    let bytes = |depth: usize| {
        let mut declared = "enum E0 { A0(p: *u8), B0(q: *u8), C0(n: u8) }".to_string();
        for n in 1..=depth {
            declared += &format!("\nenum E{n} {{ A{n}(a: E{}), B{n}(b: E{}), C{n}(n: u8) }}", n - 1, n - 1);
        }
        let compiled = compile(&source(&declared, &format!("E{depth}"), Way::Argument), Options { check_host: true, ..Options::default() });
        emit(&compiled.module.unwrap_or_else(|| panic!("{:?}", compiled.diagnostics))).len()
    };
    // (a type of 13 is past what a type may be)
    let more = |depth: usize| bytes(depth + 1) - bytes(depth);
    assert!(more(10) < more(2) + 20, "{} bytes more at 2, {} at 10", more(2), more(10));
}
