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
//! And some of its functions and globals are the host's: the body is taken
//! off, and what is left is an import. `// host gives f: (5, 7n) (1, 2n)` is
//! what one answers, the first the first time that the program calls the
//! host, the second the next, and round again; a global has a line for each
//! register. A run says how each was called, so what goes out is compared
//! too, and when.
//!
//! What the reference leaves open is not asked: a number that its type does
//! not hold is given with the flag alone, and what a good address is of are
//! zeros, which every type has a value for. So each call is on an instance
//! of its own.

use encantis_core::host::named;
use encantis_core::load::Sources;
use encantis_core::sema::consts::limbs_of;
use encantis_core::sema::count::Count;
use encantis_core::sema::hir::Imported;
use encantis_core::sema::types::{TyId, TyKind, Types};
use encantis_core::syntax::ast::{Ast, Decl, DeclKind, ParamKind, PatternKind};
use encantis_core::wasm::ValType;
use encantis_core::{compile, sema, syntax, Options};

use super::rng::Rng;
use super::{oncegen, pathgen, proofgen};
use crate::split::without_body;

/// What a call is written after.
pub const CALL: &str = "// host: ";
const CHECKED: &str = "// host: --check-host";
/// And the name of an import, with what it gives
const GIVES: &str = "// host gives ";

/// Where the memory begins that a program of this has nothing in.
pub const FREE: u64 = 32768;

/// The largest number of 32 bits.
const LAST: u64 = 0xffff_ffff;

/// The flags that a program is built with.
pub fn options(source: &str) -> Options {
    Options { check_host: source.lines().any(|line| line == CHECKED), ..Options::default() }
}

/// A function or a global written as an import, but for `import "env"`:
/// `"f" func f(n: u32) -> u8`. None where no import says as much: one that
/// is put in where it is called, a generic, a global whose type is its
/// value's.
fn as_import(source: &str, ast: &Ast, decl: &Decl, rng: &mut Rng) -> Option<(usize, usize, String)> {
    let item = if let DeclKind::Export { item, .. } = &decl.kind { &**item } else { decl };
    let (name, text) = match &item.kind {
        DeclKind::Func(func) if !func.inline => {
            let typed = |kind: &ParamKind| matches!(kind, ParamKind::Value { .. });
            if func.sig.params.iter().any(|param| param.comptime || !typed(&param.kind)) {
                return None;
            }
            (func.name.as_ref()?, without_body(source, ast, func)?)
        }
        DeclKind::Global { pattern, ty: Some(ty), .. } => {
            let PatternKind::Name(name) = &pattern.kind else { return None };
            let ty = ast.ty(*ty).span;
            (name, format!("global {}: {}", name.text, source.get(ty.start as usize..ty.end as usize)?))
        }
        _ => return None,
    };
    let given = if rng.chance(20) { "host." } else { "" };
    Some((decl.span.start as usize, decl.span.end as usize, format!("\"{given}{}\" {text}", name.text)))
}

/// Some of a program's own functions and globals taken from the host, so
/// that however it calls one, it calls the host. Where none can be (a
/// global is assigned), it is as it was, or now and then refused.
fn taken_from_host(source: &str, rng: &mut Rng) -> Option<String> {
    let builds = |source: &str| compile(source, Options { tests: true, ..Options::default() }).module.is_some();
    let ast = syntax::parse(source).ok().filter(|_| builds(source))?;
    let mut items = Vec::new();
    for decl in &ast.decls {
        items.extend(as_import(source, &ast, decl, rng).filter(|_| rng.chance(40)));
    }
    // (each by itself, or all in the place of the first)
    let in_one = rng.chance(40);
    let with = |items: &[(usize, usize, String)]| {
        let (mut out, mut at) = (String::new(), 0);
        for (i, (from, to, item)) in items.iter().enumerate() {
            out.push_str(&source[at..*from]);
            at = *to;
            match i {
                _ if !in_one => out.push_str(&format!("import \"env\" {item}")),
                0 => {
                    let all: Vec<String> = items.iter().map(|(_, _, item)| format!("  {item}\n")).collect();
                    out.push_str(&format!("import \"env\" (\n{})", all.concat()));
                }
                _ => {}
            }
        }
        out + &source[at..]
    };
    if items.is_empty() {
        return None;
    }
    let all = with(&items);
    if builds(&all) || rng.chance(10) {
        return Some(all);
    }
    items.iter().map(|item| with(std::slice::from_ref(item))).find(|one| builds(one))
}

/// The program with its functions exported and called, and some of what it
/// has the host's.
pub fn called(source: &str, rng: &mut Rng) -> String {
    // (a program of proofs says itself what its functions do)
    let of_proofs = [proofgen::MARK, pathgen::MARK, oncegen::MARK].iter().any(|mark| source.starts_with(mark));
    let taken = if !of_proofs && rng.chance(50) { taken_from_host(source, rng) } else { None };
    let mut out = String::new();
    for line in taken.as_deref().unwrap_or(source).lines() {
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
    let Ok(sources) = Sources::of("main.ents", &out) else { return out };
    let program = sema::check(&sources, &sema::Options { tests: false, tested: &[] }).program;
    let types = &program.types;
    let end = module.memory.map_or(0, |memory| u64::from(memory.pages) << 16);
    let mut value = |ty: TyId, edges: bool| -> Vec<String> {
        let mut host = Host { types, rng, end, check_host: options.check_host, wrong: !edges, page: 0 };
        if types.val_types(ty).is_empty() {
            return Vec::new();
        }
        host.value(ty).into_iter().map(shown).collect()
    };
    let mut said = String::new();
    for import in &program.imports {
        match &import.what {
            Imported::Func(func) => {
                let answers = [true, false, true].map(|edges| format!("({})", value(func.result, edges).join(", ")));
                said.push_str(&format!("{GIVES}{}: {}\n", import.name, answers.join(" ")));
            }
            // (nothing checks what a global holds)
            Imported::Global(id) => {
                let ty = program.globals[id.0 as usize].ty;
                for (name, register) in types.global_names(ty, &import.name).iter().zip(value(ty, false)) {
                    said.push_str(&format!("{GIVES}{name}: ({register})\n"));
                }
            }
        }
    }
    for func in &program.funcs {
        let Some(name) = &func.export else { continue };
        // (one that takes nothing is called by itself, and the host is not
        // there then)
        let times = if func.params > 0 { 5 } else { usize::from(!program.imports.is_empty()) };
        for _ in 0..times {
            let mut host = Host { types, rng, end, check_host: options.check_host, wrong: false, page: 0 };
            let args: Vec<String> = func.locals[..func.params].iter().flat_map(|param| host.value(param.ty)).map(shown).collect();
            said.push_str(&format!("{CALL}{name}({})\n", args.join(", ")));
        }
    }
    out + &said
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
            _ if types.limbs(ty).is_some() => return self.limbs(ty),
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

    /// An integer wider than 64 bits. At an edge it is the most that its
    /// type has, one above that, or has a limb that is too large above
    /// others that are not.
    fn limbs(&mut self, ty: TyId) -> Vec<(u64, ValType)> {
        let n = self.types.limbs(ty).unwrap_or(1);
        let edge = self.check_host && self.at_edge();
        let Some(bound) = self.types.bound(ty).and_then(Count::whole) else {
            return (0..n).map(|_| (*self.rng.pick(&[0, 1, 7, 1 << 63, u64::MAX]), ValType::I64)).collect();
        };
        let mut limbs = limbs_of(&bound.less(1u64.into()).into(), n);
        match edge.then(|| self.rng.below(3)) {
            // (any number below the bound: a limb less than the highest has)
            None => {
                let top = limbs.iter().rposition(|&limb| limb > 0).unwrap_or(0);
                limbs[top] = limbs[top].saturating_sub(1).min(self.rng.below(9) as u64);
                for limb in &mut limbs[..top] {
                    *limb = *self.rng.pick(&[0, 1, u64::MAX]);
                }
                if top == 0 {
                    return limbs.into_iter().map(|limb| (limb, ValType::I64)).collect();
                }
            }
            Some(0) => {}
            Some(1) => {
                for limb in &mut limbs {
                    let (more, carry) = limb.overflowing_add(1);
                    *limb = more;
                    if !carry {
                        break;
                    }
                }
            }
            _ => limbs[n - 1] = limbs[n - 1].wrapping_add(1),
        }
        limbs.into_iter().map(|limb| (limb, ValType::I64)).collect()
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
        Some((call, name, listed(args)))
    })
}

/// What an import gives, each time that the host is called, where the
/// program says so.
pub fn gives<'s>(source: &'s str, import: &str) -> Option<Vec<Vec<&'s str>>> {
    source.lines().find_map(|line| {
        let (name, answers) = line.strip_prefix(GIVES)?.rsplit_once(": (")?;
        (name == import).then(|| answers.strip_suffix(')').unwrap_or(answers).split(") (").map(listed).collect())
    })
}

fn listed(registers: &str) -> Vec<&str> {
    registers.split(", ").filter(|register| !register.is_empty()).collect()
}
