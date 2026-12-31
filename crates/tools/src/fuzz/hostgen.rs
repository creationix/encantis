//! The host, for a program that another generator wrote. Its functions are
//! exported, and a comment says how each is called, with registers made up
//! for what its parameters take: near what is checked where they come in
//! (reference 7.2, What the host sees), and else values that the function
//! can do something with. Both compilers' modules are called so
//! (`execute::host`, `fuzz-oracle.ts`).
//!
//! `// host: f(65532, 3, 18446744073709551615n)` is one call: a register for
//! each argument, an `i64` with an `n` after it. `// host: --check-host`
//! builds the program with that flag.
//!
//! What the reference leaves open is not asked: a number that its type does
//! not hold is given with the flag alone, and what a good address is of are
//! zeros, which every type has a value for. So each call is on an instance
//! of its own.

use encantis_core::host::named;
use encantis_core::sema::types::{TyId, TyKind, Types};
use encantis_core::wasm::ValType;
use encantis_core::{compile, sema, syntax, Options};

use super::rng::Rng;

/// What a call is written after.
pub const CALL: &str = "// host: ";
const CHECKED: &str = "// host: --check-host";

/// Where the memory begins that a program of this has nothing in.
pub const FREE: u64 = 32768;

/// The largest number of 32 bits.
const LAST: u64 = 0xffff_ffff;

/// The flags that a program is built with.
pub fn options(source: &str) -> Options {
    Options { check_host: source.lines().any(|line| line == CHECKED), ..Options::default() }
}

/// The program with its functions exported and called.
pub fn called(source: &str, rng: &mut Rng) -> String {
    let mut out = String::new();
    for line in source.lines() {
        let func = line.starts_with("func ") || line.starts_with("inline func ");
        if func && !line.contains("comptime") && rng.chance(80) {
            out.push_str("export ");
        }
        out.push_str(line);
        out.push('\n');
    }
    if !source.contains("memory") {
        out.push_str("export memory 1\n");
    }
    if rng.chance(35) {
        out.push_str(CHECKED);
        out.push('\n');
    }
    // (one that is refused is compared for its errors)
    let options = options(&out);
    let Some(module) = compile(&out, options).module else { return out };
    let Ok(ast) = syntax::parse(&out) else { return out };
    let program = sema::check(&ast, &out, &sema::Options { tests: false, tested: &[], asked: None }).program;
    let end = module.memory.map_or(0, |memory| u64::from(memory.pages) << 16);
    let mut calls = String::new();
    for func in program.funcs.iter().filter(|func| func.params > 0) {
        let Some(name) = &func.export else { continue };
        for _ in 0..5 {
            let mut host = Host { types: &program.types, rng, end, check_host: options.check_host, wrong: false, page: 0 };
            let args: Vec<String> = func.locals[..func.params].iter().flat_map(|param| host.value(param.ty)).map(shown).collect();
            calls.push_str(&format!("{CALL}{name}({})\n", args.join(", ")));
        }
    }
    out + &calls
}

/// A register, as the call says it.
fn shown((bits, ty): (u64, ValType)) -> String {
    match ty {
        ValType::I32 => (bits as u32).to_string(),
        ValType::I64 => format!("{bits}n"),
        ValType::F32 => format!("{:?}", f32::from_bits(bits as u32)),
        ValType::F64 => format!("{:?}", f64::from_bits(bits)),
    }
}

struct Host<'a, 'r> {
    types: &'a Types,
    rng: &'r mut Rng,
    /// Where the memory ends
    end: u64,
    check_host: bool,
    /// Something of this call is near an edge already: one thing at a
    /// time, or nearly every call would trap for the first
    wrong: bool,
    /// How many addresses the call has been given
    page: u64,
}

impl Host<'_, '_> {
    /// Whether what comes next is taken near an edge.
    fn at_edge(&mut self) -> bool {
        let edge = !self.wrong && self.rng.chance(20);
        self.wrong |= edge;
        edge
    }

    /// The registers of a value, each as its bits.
    fn value(&mut self, ty: TyId) -> Vec<(u64, ValType)> {
        let types = self.types;
        types.leaves(ty).into_iter().flat_map(|(_, part)| self.part(part)).collect()
    }

    fn part(&mut self, ty: TyId) -> Vec<(u64, ValType)> {
        let types = self.types;
        if let Some(variants) = types.variants(ty) {
            let edge = self.at_edge();
            let count = variants.len();
            let tag = if edge { *self.rng.pick(&[count as u64, 256, LAST]) } else { self.rng.below(count) as u64 };
            let payload = named(tag as u32, count).and_then(|variant| variants[variant].payload);
            let mut held = payload.map_or(Vec::new(), |payload| self.value(payload)).into_iter();
            // (a slot that is wider has anything above what it holds)
            let slots = types.val_types(ty).into_iter().skip(1).map(|slot| match held.next() {
                Some((bits, ValType::I32)) if slot == ValType::I64 && self.rng.chance(30) => (bits | 7 << 32, slot),
                Some((bits, _)) => (bits, slot),
                None => (0, slot),
            });
            return std::iter::once((tag, ValType::I32)).chain(slots).collect();
        }
        let none = types.present(ty).is_some() && self.rng.chance(25);
        let extent = match *types.held(ty) {
            TyKind::Pointer { to, .. } => types.size(to).number(),
            TyKind::Slice { of, .. } => types.size(of).number(),
            TyKind::Many { .. } | TyKind::Terminated { .. } => 1,
            TyKind::F32 => return vec![(self.rng.pick(&[0f32, 1.5, -2.0, 100.25]).to_bits().into(), ValType::F32)],
            TyKind::F64 => return vec![(self.rng.pick(&[0f64, 1.5, -2.0, 100.25]).to_bits(), ValType::F64)],
            _ => return self.number(ty),
        };
        self.page += 1;
        let free = FREE + 1024 * (self.page % 24) + self.rng.below(4) as u64;
        let last = self.end.saturating_sub(extent);
        let slice = matches!(types.held(ty), TyKind::Slice { .. });
        let edge = self.at_edge();
        let address = match edge && (!slice || self.rng.chance(40)) {
            _ if none => 0,
            true => *self.rng.pick(&[0, last, last + 1, self.end, LAST]),
            false => free,
        };
        let mut out = vec![(address, ValType::I32)];
        if slice {
            let (each, room) = (extent.max(1), self.end.saturating_sub(address));
            let lengths = [0, 1, room / each, room / each + 1, (1 << 32) / each, (1 << 32) / each + 1, LAST];
            let length = if edge { (*self.rng.pick(&lengths)).min(LAST) } else { self.rng.below(12) as u64 };
            out.push((length, ValType::I32));
        }
        out
    }

    fn number(&mut self, ty: TyId) -> Vec<(u64, ValType)> {
        let types = self.types;
        let small = *self.rng.pick(&[0, 1, 2, 3, 4, 5, 6, 7, 9, 12, 31, 100]);
        let edge = self.check_host && self.at_edge();
        let (bits, signed) = if types.is_bool(ty) { (1, false) } else { types.int(ty).unwrap_or((32, false)) };
        let register = if bits > 32 { ValType::I64 } else { ValType::I32 };
        let all = u64::MAX >> (64 - bits.min(64));
        if signed {
            let half = all / 2;
            let near = [half, half + 1, all, !half, !half - 1];
            return vec![(if edge { *self.rng.pick(&near) } else { small.min(half) }, register)];
        }
        let most = types.bound(ty).map_or(all, |bound| bound.number() - 1);
        let near = [most, most.wrapping_add(1), most.wrapping_add(256), u64::MAX];
        vec![(if edge { *self.rng.pick(&near) } else { small.min(most) }, register)]
    }
}

/// The calls of a program: each as it is written, the function and its
/// arguments.
pub fn calls(source: &str) -> impl Iterator<Item = (&str, &str, Vec<&str>)> {
    source.lines().filter_map(|line| {
        let call = line.strip_prefix(CALL)?;
        let (name, args) = call.strip_suffix(')')?.split_once('(')?;
        Some((call, name, args.split(", ").filter(|arg| !arg.is_empty()).collect()))
    })
}
