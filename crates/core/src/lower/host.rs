//! The functions the host enters (reference 7.2, What the host sees): what
//! is checked of the arguments (`crate::host`), as wasm. An exported
//! function that has something to check is exported through one of these,
//! `f%entry`; a call from inside the module goes to `f` and checks nothing.

use super::*;
use crate::host::{from_host, named, Check, Wrong};
use crate::sema::types::Types;

/// The function through which the host enters an exported one, whose number
/// is `number`, or none where the host may call the function itself.
pub(super) fn entry(types: &Types, func: &hir::Func, number: u32, build: &Build) -> Option<Func> {
    let mut params = Vec::new();
    let mut before = Vec::new();
    for param in &func.locals[..func.params] {
        let first = params.len() as u32;
        let registers = types.val_types(param.ty);
        let mut checked = Checked { registers: &registers, first, as_released: build.as_released, made: HashMap::new() };
        before.extend(checked.list(&from_host(types, param.ty, build.check_host)));
        params.extend(registers);
    }
    crossing(format!("{}%entry", func.name), number, params, types.val_types(func.result), before)
}

/// A function that stands between the host and another: it does what is
/// asked before the call, calls the function `callee` with what it is given
/// itself, and gives back what that gives. None where nothing is asked. (No
/// other name holds a `%`.)
///
/// An import is called through one too, when there are imports: `before` are
/// then the alignments that the host is promised (reference 9.6), and what
/// comes back is checked after the call by the list that arguments are.
fn crossing(name: String, callee: u32, params: Vec<ValType>, results: Vec<ValType>, before: Vec<Instr>) -> Option<Func> {
    if before.is_empty() {
        return None;
    }
    let mut body = before;
    body.push(Instr::Call(callee, (0..params.len() as u32).map(Instr::LocalGet).collect()));
    let params = params.into_iter().map(|ty| (String::new(), ty)).collect();
    Some(Func { name, params, results, locals: Vec::new(), body })
}

/// The checks of one value, which is in the locals from `first` on.
struct Checked<'a> {
    registers: &'a [ValType],
    first: u32,
    /// (`Build::as_released`)
    as_released: bool,
    /// What the variants of an enum hold is written once for each place
    /// that shares it (`Check::Holds`): enums in enums are as many places
    /// as they are deep, and as many ways to get there as double with each.
    made: HashMap<*const Vec<Vec<Check>>, Vec<Instr>>,
}

impl Checked<'_> {
    /// The instructions of some checks, each one that traps by itself.
    fn list(&mut self, checks: &[Check]) -> Vec<Instr> {
        let mut out = Vec::new();
        for check in checks {
            match check {
                Check::Refused(wrong) => {
                    let tests = wrong.iter().map(|&wrong| self.wrong(wrong));
                    let any = tests.reduce(|a, b| Instr::op2(Op::I32Or, a, b)).expect("a check asks something");
                    let check = only_if(any, vec![Instr::Unreachable]);
                    // The end of a slice that is not at address 0 lies in
                    // memory only where its elements are less than 4 GiB:
                    // that they are is no check of its own
                    out.push(match wrong[..] {
                        [.., Wrong::ElementsPastEnd { address, each: each @ 2.. }] if self.as_released => {
                            let bytes = Instr::op2(Op::I64Mul, self.wide(address + 1), Instr::I64Const(each as i64));
                            let many = Instr::op2(Op::I64GtU, bytes, Instr::I64Const(0xffff_ffff));
                            Instr::Seq(0, vec![check, only_if(many, vec![Instr::Unreachable])])
                        }
                        _ => check,
                    });
                }
                Check::There(address, there) => {
                    let there = self.list(there);
                    out.push(only_if(self.narrow(*address), there));
                }
                Check::Holds { tag, known, each } => {
                    let key = std::rc::Rc::as_ptr(each);
                    if let Some(made) = self.made.get(&key) {
                        out.extend(made.iter().cloned());
                        continue;
                    }
                    let each = each.iter().map(|held| self.list(held)).collect::<Vec<_>>();
                    let made = by_variant(&each, &self.narrow(*tag), *known);
                    out.extend(made.iter().cloned());
                    self.made.insert(key, made);
                }
            }
        }
        out
    }

    /// A register of 32 bits, out of the slot of 64 that may hold it.
    fn narrow(&self, register: u32) -> Instr {
        match self.registers[register as usize] {
            ValType::I64 => Instr::op1(Op::I32WrapI64, self.whole(register)),
            _ => self.whole(register),
        }
    }

    fn whole(&self, register: u32) -> Instr {
        Instr::LocalGet(self.first + register)
    }

    /// An address or a length in 64 bits, where a sum of them does not wrap
    /// to an address in memory.
    fn wide(&self, register: u32) -> Instr {
        Instr::op1(Op::I64ExtendI32U, self.narrow(register))
    }

    /// The test that something is wrong.
    fn wrong(&self, wrong: Wrong) -> Instr {
        let past = |address: u32, bytes: Instr| {
            let end = Instr::op2(Op::I64Add, self.wide(address), bytes);
            let pages = Instr::op1(Op::I64ExtendI32U, Instr::MemorySize);
            Instr::op2(Op::I64GtU, end, Instr::op2(Op::I64Shl, pages, Instr::I64Const(16)))
        };
        match wrong {
            Wrong::Null(address) => Instr::op1(Op::I32Eqz, self.narrow(address)),
            Wrong::NullWithElements(address) => {
                let some = Instr::op2(Op::I32Ne, self.narrow(address + 1), Instr::I32Const(0));
                Instr::op2(Op::I32And, Instr::op1(Op::I32Eqz, self.narrow(address)), some)
            }
            Wrong::PastEnd { address, bytes } => past(address, Instr::I64Const(bytes as i64)),
            Wrong::ElementsPastEnd { address, each: 1 } => past(address, self.wide(address + 1)),
            Wrong::ElementsPastEnd { address, each } => {
                past(address, Instr::op2(Op::I64Mul, self.wide(address + 1), Instr::I64Const(each as i64)))
            }
            // (where 0 is all it may be, the number is the test)
            Wrong::Above { register, most, wide: true } => match most {
                0 => Instr::op2(Op::I64Ne, self.whole(register), Instr::I64Const(0)),
                _ => Instr::op2(Op::I64GtU, self.whole(register), Instr::I64Const(most as i64)),
            },
            Wrong::Above { register, most: 0, .. } => self.narrow(register),
            Wrong::Above { register, most, .. } => Instr::op2(Op::I32GtU, self.narrow(register), Instr::I32Const(most as i32)),
            Wrong::NotExtended { register, bits } => {
                let extend = if bits == 8 { Op::I32Extend8S } else { Op::I32Extend16S };
                Instr::op2(Op::I32Ne, self.narrow(register), Instr::op1(extend, self.narrow(register)))
            }
            Wrong::NoVariant { tag, variants: 1 } => self.narrow(tag),
            Wrong::NoVariant { tag, variants } => Instr::op2(Op::I32GeU, self.narrow(tag), Instr::I32Const(variants as i32)),
        }
    }
}

fn only_if(cond: Instr, then: Vec<Instr>) -> Instr {
    Instr::If { label: None, result: Vec::new(), cond: Box::new(cond), then, otherwise: Vec::new() }
}

/// What is checked for each variant of an enum, by its tag. The order is
/// free, since a check does nothing but trap: what several variants ask
/// alike is written once, under one test of the tag, unless that takes more
/// bytes than to write it for each.
fn by_variant(each: &[Vec<Instr>], tag: &Instr, known: bool) -> Vec<Instr> {
    // (each check, or all of a variant's as one)
    let shared = under(each.iter().map(|held| held.iter().map(std::slice::from_ref).collect()).collect(), tag, known);
    let whole = under(each.iter().map(|held| if held.is_empty() { vec![] } else { vec![&held[..]] }).collect(), tag, known);
    if bytes(&shared) <= bytes(&whole) {
        shared
    } else {
        whole
    }
}

/// Each part under the test of the variants that ask it: `of[k]` are those
/// of the variant `k`.
fn under(of: Vec<Vec<&[Instr]>>, tag: &Instr, known: bool) -> Vec<Instr> {
    let count = of.len();
    // The variants that ask each part, and then the parts that the same
    // variants ask, both in the order they are first met
    let mut asked: Vec<(&[Instr], Vec<u32>)> = Vec::new();
    for (k, parts) in of.into_iter().enumerate() {
        for part in parts {
            match asked.iter_mut().find(|(before, _)| *before == part) {
                // (a variant may ask one thing twice)
                Some((_, by)) if by.last() == Some(&(k as u32)) => {}
                Some((_, by)) => by.push(k as u32),
                None => asked.push((part, vec![k as u32])),
            }
        }
    }
    let mut groups: Vec<(Vec<u32>, Vec<Instr>)> = Vec::new();
    for (part, by) in asked {
        match groups.iter_mut().find(|(same, _)| *same == by) {
            Some((_, parts)) => parts.extend(part.iter().cloned()),
            None => groups.push((by, part.to_vec())),
        }
    }
    let mut out = Vec::new();
    for (by, parts) in groups {
        match tag_in(tag, &by, count, known) {
            Some(test) => out.push(only_if(test, parts)),
            None => out.extend(parts),
        }
    }
    out
}

/// The test that a tag names one of these variants, in order, or none where
/// it always does (`crate::host::named`). `known`: it is one the enum has.
fn tag_in(tag: &Instr, by: &[u32], count: usize, known: bool) -> Option<Instr> {
    let every = by.len() == count;
    if every && (known || named(u32::MAX, count).is_some()) {
        return None;
    }
    let is = |k: u32| enums::tag_is(tag.clone(), k as usize, count);
    if let [one] = by {
        return Some(is(*one));
    }
    if known && by.len() == count - 1 {
        // (all but one of them)
        let other = by.iter().zip(0..).find(|(&k, at)| k != *at).map_or(count as u32 - 1, |(_, at)| at);
        match other {
            0 => return Some(tag.clone()),
            other if (other as usize) < count - 1 => return Some(Instr::op2(Op::I32Ne, tag.clone(), Instr::I32Const(other as i32))),
            _ => {}
        }
    }
    // One test for each run of variants
    let mut tests = Vec::new();
    let mut rest = by;
    while let [first, ..] = rest {
        let run = rest.iter().zip(*first..).take_while(|(&k, at)| k == *at).count();
        rest = &rest[run..];
        let from = if *first == 0 { tag.clone() } else { Instr::op2(Op::I32Sub, tag.clone(), Instr::I32Const(*first as i32)) };
        tests.push(if run == 1 { is(*first) } else { Instr::op2(Op::I32LtU, from, Instr::I32Const(run as i32)) });
    }
    tests.into_iter().reduce(|a, b| Instr::op2(Op::I32Or, a, b))
}

/// About how many bytes some instructions take in a module: one for each,
/// two more for the type and the end of an `if`, and those of the constants
/// and of the numbers of locals.
fn bytes(code: &[Instr]) -> u32 {
    let constant = |n: u64| 2 + n.max(1).ilog2().saturating_add(1) / 7;
    let mut bytes = 0;
    for instr in code {
        instr.walk(&mut |i| {
            bytes += match i {
                Instr::If { .. } => 3,
                Instr::I32Const(n) => constant(*n as u32 as u64),
                Instr::I64Const(n) => constant(*n as u64),
                Instr::LocalGet(_) | Instr::MemorySize => 2,
                _ => 1,
            }
        });
    }
    bytes
}
