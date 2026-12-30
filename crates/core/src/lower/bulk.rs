//! An assignment to a range as wasm: a `memory.fill`, a `memory.copy`, or
//! the loop that stores a wider value into each element (reference 4.8,
//! Filling and Copying).
//!
//! The range is evaluated first, then the value. What is not known to hold
//! (`hir::Tests`) is tested after both, by one `if` that traps, before
//! anything is written. Each part of the range is read where it is used,
//! where it is a local or a constant that nothing after the range sets, and
//! the address where it is computed with no effect; else it waits in a
//! local named after the range.

use super::memory::{alters, is_simple, reads_memory, same_code, sets_local_of, RangeParts};
use super::*;
use crate::sema::hir::{Bulk, Tests};
use crate::wasm::BulkOp;

/// What is copied, evaluated: where it lies, or its registers.
enum Source {
    Range(Box<RangeParts>, u32),
    /// An array that is part of a value in memory
    Lies(Instr, u32),
    /// An array held in registers
    Registers(Vec<Instr>),
    /// A slice: its address and its length
    Slice(Vec<Instr>),
    /// The address of an array of so many elements
    Array(Instr, u32),
}

/// The range that is written: its parts, and how its address and its count
/// are read after what is evaluated since.
struct Written {
    setup: Vec<Instr>,
    /// What each is computed as
    at: Instr,
    count: Instr,
    /// The locals they wait in, where they do
    held_at: Option<u32>,
    held_count: Option<u32>,
    size: u32,
}

impl Written {
    fn at(&self) -> Instr {
        self.held_at.map_or_else(|| self.at.clone(), Instr::LocalGet)
    }

    fn count(&self) -> Instr {
        self.held_count.map_or_else(|| self.count.clone(), Instr::LocalGet)
    }

    fn set(&self, out: &mut Vec<Instr>) {
        out.extend(self.setup.iter().cloned());
        for (held, code) in [(self.held_at, &self.at), (self.held_count, &self.count)] {
            if let Some(local) = held {
                out.push(Instr::LocalSet(local, Box::new(code.clone())));
            }
        }
    }

    /// How many bytes its elements are.
    fn bytes(&self) -> Instr {
        let size = self.size;
        match self.count() {
            // (a constant count is a constant number of bytes, where that
            // is one: a count of more is tested, and traps first)
            Instr::I32Const(n) if n >= 0 && u64::from(n as u32) * u64::from(size) <= u64::from(u32::MAX) => {
                Instr::I32Const((n as u32).wrapping_mul(size) as i32)
            }
            count if size == 1 => count,
            count => Instr::op2(Op::I32Mul, count, Instr::I32Const(size as i32)),
        }
    }
}

/// Traps where a test fails: all of them are one.
fn trap(tests: &[Instr], out: &mut Vec<Instr>) {
    let Some(all) = all_of(tests) else { return };
    trap_unless(all, out);
}

fn all_of(tests: &[Instr]) -> Option<Instr> {
    tests.iter().cloned().reduce(|a, b| Instr::op2(Op::I32And, a, b))
}

fn trap_unless(test: Instr, out: &mut Vec<Instr>) {
    let fails = match test {
        Instr::Op(Op::I32Eqz, mut operand) if operand.len() == 1 => operand.remove(0),
        test => Instr::op1(Op::I32Eqz, test),
    };
    out.push(Instr::If { label: None, result: Vec::new(), cond: Box::new(fails), then: vec![Instr::Unreachable], otherwise: Vec::new() });
}

fn is_constant(code: &Instr) -> bool {
    matches!(code, Instr::I32Const(_) | Instr::I64Const(_) | Instr::F32Const(_) | Instr::F64Const(_))
}

fn is_zero(code: &Instr) -> bool {
    match code {
        Instr::I32Const(n) => *n == 0,
        Instr::I64Const(n) => *n == 0,
        // (a zero with a sign has a bit that is set)
        Instr::F32Const(n) => n.to_bits() == 0,
        Instr::F64Const(n) => n.to_bits() == 0,
        _ => false,
    }
}

impl FuncLower<'_> {
    #[inline(never)]
    pub(super) fn bulk(&mut self, bulk: &Bulk, out: &mut Vec<Instr>) {
        self.stores_to(&bulk.to, &bulk.value);
        let target = written(&bulk.to);
        let ExprKind::Range { of, start, end, len, size } = &target.kind else { return };
        let (uid, size) = (target.span.start, *size);
        // The source is computed after the range, and written first: what
        // it does to a local that the range reads is seen there
        let source = bulk.copies.then(|| self.copied(&bulk.value));
        let later: Vec<Instr> = match &source {
            Some(Source::Range(parts, size)) => {
                let (at, count) = parts.value(*size);
                parts.setup.iter().cloned().chain([at, count]).collect()
            }
            Some(Source::Registers(values) | Source::Slice(values)) => values.clone(),
            Some(Source::Lies(address, _) | Source::Array(address, _)) => vec![address.clone()],
            None => Vec::new(),
        };
        let parts = self.range_parts(target, of, (start.as_deref(), end.as_deref()), *len, &later);
        let mut tests = Vec::new();
        if bulk.tests.to {
            tests.extend(parts.fits());
        }
        let (at, count) = parts.value(size);
        let to = Written { setup: parts.setup, at, count, held_at: None, held_count: None, size };
        match source {
            Some(source) => {
                let to = self.read_after(to, &later, uid);
                self.copy(source, to, tests, (bulk.tests, bulk.value.ty()), out);
            }
            None => self.fill(&bulk.value, to, tests, (bulk.tests, uid), out),
        }
    }

    /// The range with its address and its count read where they are used,
    /// or waiting in locals, where what is evaluated `later` changes them.
    fn read_after(&mut self, mut to: Written, later: &[Instr], uid: u32) -> Written {
        let kept = |code: &Instr| is_simple(code) && !sets_local_of(later, code);
        if !kept(&to.at) && !(is_droppable(&to.at) && !alters(later, &to.at)) {
            to.held_at = Some(self.bulk_local("p", 0, ValType::I32, uid));
        }
        if !kept(&to.count) {
            to.held_count = Some(self.bulk_local("n", 1, ValType::I32, uid));
        }
        to
    }

    /// A local of the range that is written, the `nth` that stands there.
    fn bulk_local(&mut self, name: &str, nth: u32, ty: ValType, at: u32) -> u32 {
        self.kept_local_as(format!("__bulk_{name}_{at}"), ty, at, nth)
    }

    fn copied(&mut self, value: &Expr) -> Source {
        let value = written(value);
        let ty = value.ty();
        let types = &self.program.types;
        let (array, slice, len) = (types.is_array(ty), self.is_slice(ty), types.pointed_len(ty));
        match &value.kind {
            ExprKind::Range { of, start, end, len, size } => {
                let parts = self.range_parts(value, of, (start.as_deref(), end.as_deref()), *len, &[]);
                Source::Range(Box::new(parts), *size)
            }
            ExprKind::At { address, offset, .. } if array && types.size(ty) > 0 => Source::Lies(self.address(address), *offset),
            _ if array => Source::Registers(self.values(value)),
            _ if slice => Source::Slice(self.values(value)),
            _ => Source::Array(self.address(value), len.unwrap_or(0)),
        }
    }

    /// The test that the bytes of a count of elements are a number of 32
    /// bits.
    fn bytes_fit(count: Instr, size: u32) -> Instr {
        let over = if size.is_power_of_two() {
            // (below 2^(32 - k), so no bit from there up is set)
            Instr::op2(Op::I32ShrU, count, Instr::I32Const(32 - size.trailing_zeros() as i32))
        } else {
            Instr::op2(Op::I32GtU, count, Instr::I32Const((u32::MAX / size) as i32))
        };
        Instr::op1(Op::I32Eqz, over)
    }

    fn copy(&mut self, source: Source, to: Written, mut tests: Vec<Instr>, (tested, ty): (Tests, TyId), out: &mut Vec<Instr>) {
        let equal = |n: Instr| Instr::op2(Op::I32Eq, to.count(), n);
        let bytes_fit = tested.bytes.then(|| Self::bytes_fit(to.count(), to.size));
        let copy = |from: Instr| Instr::Bulk(BulkOp::Copy, vec![to.at(), from, to.bytes()]);
        // What is copied, read where it is used or held, and then the tests
        match source {
            // An array is as many elements as its type says
            Source::Lies(address, offset) => {
                let TyKind::Array { len, .. } = *self.program.types.kind(ty) else { return };
                if tested.lengths {
                    tests.push(equal(Instr::I32Const(len as i32)));
                }
                to.set(out);
                let address = if tests.is_empty() { address } else { self.held(address, out) };
                trap(&tests, out);
                self.copy_bytes(ty, (to.at(), 0), (address, offset), out);
            }
            Source::Registers(values) => {
                let TyKind::Array { len, .. } = *self.program.types.kind(ty) else { return };
                if tested.lengths {
                    tests.push(equal(Instr::I32Const(len as i32)));
                }
                to.set(out);
                let values = if tests.is_empty() {
                    values
                } else {
                    let temps: Vec<u32> = self.types_of(ty).into_iter().map(|ty| self.scratch_local(ty)).collect();
                    self.set_locals(&temps, values, out);
                    temps.into_iter().map(Instr::LocalGet).collect()
                };
                trap(&tests, out);
                self.store_registers(ty, to.at(), values, out);
            }
            Source::Range(parts, size) => {
                if tested.from {
                    tests.extend(parts.fits());
                }
                let (at, count) = parts.value(size);
                to.set(out);
                out.extend(parts.setup);
                let at = self.address_and_length((at, count), &to, tested.lengths, &mut tests, out);
                tests.extend(bytes_fit);
                trap(&tests, out);
                out.push(copy(at));
            }
            Source::Slice(values) if tested.lengths => {
                to.set(out);
                let at = if self.split(&values, 2) {
                    let mut values = values.into_iter();
                    let (at, count) = (values.next().unwrap(), values.next().unwrap());
                    self.address_and_length((at, count), &to, true, &mut tests, out)
                } else {
                    let (at, count) = (self.scratch_local(ValType::I32), self.scratch_local(ValType::I32));
                    self.set_locals(&[at, count], values, out);
                    tests.push(equal(Instr::LocalGet(count)));
                    Instr::LocalGet(at)
                };
                tests.extend(bytes_fit);
                trap(&tests, out);
                out.push(copy(at));
            }
            Source::Slice(_) | Source::Array(..) => {
                let address = match source {
                    Source::Array(address, len) => {
                        if tested.lengths {
                            tests.push(equal(Instr::I32Const(len as i32)));
                        }
                        address
                    }
                    Source::Slice(mut values) => {
                        if self.split(&values, 2) && is_droppable(&values[1]) {
                            values.swap_remove(0)
                        } else {
                            // (a length that is computed is computed all
                            // the same)
                            values.push(Instr::Drop);
                            Instr::Block { label: String::new(), result: vec![ValType::I32], body: values }
                        }
                    }
                    _ => return,
                };
                tests.extend(bytes_fit);
                to.set(out);
                let address = if tests.is_empty() { address } else { self.held(address, out) };
                trap(&tests, out);
                out.push(copy(address));
            }
        }
    }

    /// A value in a local of the compiler's own.
    fn held(&mut self, value: Instr, out: &mut Vec<Instr>) -> Instr {
        let local = self.scratch_local(ValType::I32);
        out.push(Instr::LocalSet(local, Box::new(value)));
        Instr::LocalGet(local)
    }

    /// The address of what is copied, and the test of its length, where
    /// that could be another: each read where it is used, where what comes
    /// after it does not change it, or held.
    fn address_and_length(
        &mut self,
        (at, count): (Instr, Instr),
        to: &Written,
        compared: bool,
        tests: &mut Vec<Instr>,
        out: &mut Vec<Instr>,
    ) -> Instr {
        let after = std::slice::from_ref(&count);
        let kept = is_simple(&at) && !sets_local_of(after, &at) || is_droppable(&at) && !alters(after, &at);
        let hold = |lower: &mut Self, held: bool| held.then(|| lower.scratch_local(ValType::I32));
        let (held_at, held_count) = (hold(self, !kept), hold(self, compared && !is_simple(&count)));
        let mut read = |held: Option<u32>, code: Instr| match held {
            Some(local) => {
                out.push(Instr::LocalSet(local, Box::new(code)));
                Instr::LocalGet(local)
            }
            None => code,
        };
        let (at, count) = (read(held_at, at), read(held_count, count));
        if compared && !same_code(&count, &to.count()) {
            tests.push(Instr::op2(Op::I32Eq, to.count(), count));
        }
        at
    }

    /// A fill computes its value once, after the range and before the
    /// tests. Bytes, and zeros or ones of any width, are one `memory.fill`;
    /// any other value is stored into each element.
    fn fill(&mut self, value: &Expr, to: Written, mut tests: Vec<Instr>, (tested, uid): (Tests, u32), out: &mut Vec<Instr>) {
        let ty = value.ty();
        let values = if self.is_slice(ty) || self.compound(ty) { self.values(value) } else { vec![self.expr(value).0] };
        let types = self.types_of(ty);
        let split = types.len() == 1 && values.len() == 1 || self.split(&values, types.len());
        let zeros = split && values.iter().all(is_zero);
        let ones = split && self.fills_place(ty) && values.iter().all(|value| matches!(value, Instr::I32Const(-1) | Instr::I64Const(-1)));
        if zeros || ones || (types.len() == 1 && to.size == 1) {
            let to = self.read_after(to, &values, uid);
            if tested.bytes {
                tests.push(Self::bytes_fit(to.count(), to.size));
            }
            let byte = match values.into_iter().next() {
                _ if zeros => Instr::I32Const(0),
                _ if ones => Instr::I32Const(255),
                Some(value) if !tests.is_empty() && !is_constant(&value) => {
                    let held = self.scratch_local(ValType::I32);
                    self.tested(&to, &tests, vec![Instr::LocalSet(held, Box::new(value))], out);
                    out.push(Instr::Bulk(BulkOp::Fill, vec![to.at(), Instr::LocalGet(held), to.bytes()]));
                    return;
                }
                Some(value) => value,
                None => return,
            };
            to.set(out);
            trap(&tests, out);
            out.push(Instr::Bulk(BulkOp::Fill, vec![to.at(), byte, to.bytes()]));
            return;
        }
        // (read where it is stored, where each part is a constant or a local)
        let mut set = Vec::new();
        let held: Vec<Instr> = if split && values.iter().all(|part| is_simple(part) || is_constant(part)) {
            values
        } else {
            let temps: Vec<u32> = match types[..] {
                [one] => vec![self.bulk_local("v", 2, one, uid)],
                _ => types.iter().map(|&ty| self.scratch_local(ty)).collect(),
            };
            set.extend(values);
            set.extend(temps.iter().rev().map(|&local| Instr::LocalTake(local)));
            temps.into_iter().map(Instr::LocalGet).collect()
        };
        self.fill_loop(ty, held, set, to, tests, (tested, uid), out);
    }

    /// The loop that stores a value into each element. Of a constant count
    /// it has a pass at least, and an element of one value is stored at an
    /// index; else a pointer steps from one element to the next, and what
    /// is left is counted down.
    #[allow(clippy::too_many_arguments)]
    fn fill_loop(
        &mut self,
        ty: TyId,
        held: Vec<Instr>,
        set: Vec<Instr>,
        mut to: Written,
        mut tests: Vec<Instr>,
        (tested, uid): (Tests, u32),
        out: &mut Vec<Instr>,
    ) {
        let size = to.size;
        let passes = match to.count {
            Instr::I32Const(n) if n >= 0 => Some(n),
            _ => None,
        };
        let next = format!("__fill_next_{uid}");
        let nothing = passes == Some(0);
        let indexed = passes.is_some_and(|n| n > 0) && held.len() == 1;
        // (the address and the count are stepped where the range holds
        // them, where that is in locals of its own)
        let own = |lower: &Self, code: &Instr| match code {
            Instr::LocalGet(local) if lower.slots[*local as usize].name.starts_with("__sl_") => Some(*local),
            _ => None,
        };
        let (mut own_at, mut own_count) = (None, None);
        if indexed {
            if !is_simple(&to.at) || sets_local_of(&set, &to.at) {
                to.held_at = Some(self.bulk_local("p", 0, ValType::I32, uid));
            }
        } else {
            if !nothing {
                (own_at, own_count) = (own(self, &to.at), own(self, &to.count));
            }
            if own_at.is_none() {
                to.held_at = Some(self.bulk_local("p", 0, ValType::I32, uid));
            }
            if own_count.is_none() {
                to.held_count = Some(self.bulk_local("n", 1, ValType::I32, uid));
            }
        }
        if tested.bytes {
            tests.push(Self::bytes_fit(to.count(), size));
        }
        self.tested(&to, &tests, set, out);
        if nothing {
            return;
        }
        if indexed {
            let i = self.bulk_local("n", 1, ValType::I32, uid);
            out.push(Instr::LocalSet(i, Box::new(Instr::I32Const(0))));
            let offset = Instr::op2(Op::I32Mul, Instr::LocalGet(i), Instr::I32Const(size as i32));
            let mut body = Vec::new();
            self.store_registers(ty, Instr::op2(Op::I32Add, to.at(), offset), held, &mut body);
            let step = Instr::LocalTee(i, Box::new(Instr::op2(Op::I32Add, Instr::LocalGet(i), Instr::I32Const(1))));
            body.push(Instr::BrIf(next.clone(), Box::new(Instr::op2(Op::I32LtU, step, to.count()))));
            out.push(Instr::Loop { label: next, result: Vec::new(), body });
            return;
        }
        let (Some(at), Some(left)) = (own_at.or(to.held_at), own_count.or(to.held_count)) else { return };
        let mut body = Vec::new();
        self.store_registers(ty, Instr::LocalGet(at), held, &mut body);
        let step = Instr::op2(Op::I32Add, Instr::LocalGet(at), Instr::I32Const(size as i32));
        body.push(Instr::LocalSet(at, Box::new(step)));
        let rest = Instr::LocalTee(left, Box::new(Instr::op2(Op::I32Sub, Instr::LocalGet(left), Instr::I32Const(1))));
        body.push(Instr::BrIf(next.clone(), Box::new(rest)));
        let passed = Instr::Loop { label: next, result: Vec::new(), body };
        out.push(match passes {
            Some(_) => passed,
            None => Instr::If {
                label: None,
                result: Vec::new(),
                cond: Box::new(Instr::LocalGet(left)),
                then: vec![passed],
                otherwise: Vec::new(),
            },
        });
    }

    /// The range, the value of a fill (`set`), and the tests, in the order
    /// they are evaluated. Where the value may change what the tests read,
    /// whether they hold is computed with the range, and trapped on after.
    fn tested(&mut self, to: &Written, tests: &[Instr], set: Vec<Instr>, out: &mut Vec<Instr>) {
        to.set(out);
        match all_of(tests) {
            Some(all) if !set.is_empty() && (alters(&set, &all) || reads_memory(&all)) => {
                let hold = self.scratch_local(ValType::I32);
                out.push(Instr::LocalSet(hold, Box::new(all)));
                out.extend(set);
                trap_unless(Instr::LocalGet(hold), out);
            }
            _ => {
                out.extend(set);
                trap(tests, out);
            }
        }
    }
}
