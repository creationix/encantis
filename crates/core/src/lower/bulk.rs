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

use super::enums::StoredPart;
use super::memory::{alters, is_simple, reads_memory, same_code, sets_local_of, RangeParts, Until};
use super::*;
use crate::sema::hir::{Bulk, Test, Tests};
use crate::wasm::{BulkOp, Said};

/// What is copied, evaluated: where it lies, or its registers.
enum Source {
    Range(Box<RangeParts>),
    /// An array that is part of a value in memory
    Lies(Instr, u32),
    /// An array held in registers
    Registers(Vec<Instr>),
    /// A slice: its address and its length
    Slice(Vec<Instr>),
    /// The address of an array of so many elements
    Array(Instr, u32),
}

/// What a fill stores into each element, computed before its loop.
enum Filled {
    /// Its registers
    Registers(Vec<Instr>),
    /// The parts of one that holds an enum and is written as variants
    Parts(Vec<StoredPart>),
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

/// What is asked before anything is written.
#[derive(Default)]
struct Asked {
    /// Each is 1 where it holds
    tests: Vec<Instr>,
    /// What the checker knows to hold, in a build that tests its proofs:
    /// calls that say which claim is false (`tested`). Of a range that it
    /// fits
    ranges: Vec<Instr>,
    /// And of a count, that it is another or is few: it may be known of a
    /// range that fits, so these come after the tests
    counts: Vec<Instr>,
}

impl Asked {
    fn is_empty(&self) -> bool {
        self.tests.is_empty()
    }

    fn all(&self) -> Option<Instr> {
        self.tests.iter().cloned().reduce(|a, b| Instr::op2(Op::I32And, a, b))
    }

    /// Traps where a test fails: all of them are one.
    fn trap(&self, out: &mut Vec<Instr>) {
        claimed(&self.ranges, out);
        if let Some(all) = self.all() {
            trap_unless(all, out);
        }
        claimed(&self.counts, out);
    }
}

/// Claims, each of which gives back the value it is of.
fn claimed(claims: &[Instr], out: &mut Vec<Instr>) {
    for claim in claims {
        out.push(claim.clone());
        out.push(Instr::Drop);
    }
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
        let ExprKind::Range { size, .. } = &target.kind else { return };
        let (uid, size) = (target.span.start, *size);
        // The source is computed after the range, and written first: what
        // it does to a local that the range reads is seen there
        let source = bulk.copies.then(|| self.copied(&bulk.value));
        let later: Vec<Instr> = match &source {
            Some(Source::Range(parts)) => parts.setup.iter().cloned().chain([parts.at(), parts.count.clone()]).collect(),
            Some(Source::Registers(values) | Source::Slice(values)) => values.clone(),
            Some(Source::Lies(address, _) | Source::Array(address, _)) => vec![address.clone()],
            None => Vec::new(),
        };
        // (a fill computes its value after the range: `fill`)
        let until = if source.is_some() { Until::Runs(&later) } else { Until::Held };
        let parts = self.range_parts(target, until);
        let mut tests = Asked::default();
        self.range_fits(bulk.tests.to, &parts, uid, &mut tests);
        let at = parts.at();
        let to = Written { setup: parts.setup, at, count: parts.count, held_at: None, held_count: None, size };
        match source {
            Some(source) => {
                let to = self.read_after(to, &later, uid);
                self.copy(source, to, tests, (bulk.tests, &bulk.value, uid), out);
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
            ExprKind::Range { .. } => Source::Range(Box::new(self.range_parts(value, Until::Read))),
            ExprKind::At { address, offset, .. } if array && types.size(ty).number() > 0 => Source::Lies(self.address(address), *offset),
            _ if array => Source::Registers(self.values(value)),
            _ if slice => Source::Slice(self.values(value)),
            _ => Source::Array(self.address(value), len.map_or(0, |len| len.number() as u32)),
        }
    }

    /// That a range fits what it is taken of.
    fn range_fits(&mut self, test: Test, parts: &RangeParts, at: u32, asked: &mut Asked) {
        match test {
            Test::Known => {}
            Test::Runs => asked.tests.extend(parts.test()),
            Test::Claimed => {
                for (said, low, high) in parts.ordered() {
                    let claim = self.against(Helper::AtMost, low, high, said, at);
                    asked.ranges.push(claim);
                }
            }
        }
    }

    /// That as many elements are copied as the range has.
    fn as_many(&mut self, test: Test, (range, copied): (Instr, Instr), at: u32, asked: &mut Asked) {
        match test {
            Test::Known => {}
            Test::Runs => asked.tests.push(Instr::op2(Op::I32Eq, range, copied)),
            Test::Claimed => {
                let claim = self.claimed_equal(range, copied, Said::Count, at);
                asked.counts.push(claim);
            }
        }
    }

    /// That the bytes of a count of elements are a number of 32 bits.
    fn counted_bytes(&mut self, test: Test, count: Instr, size: u32, at: u32, asked: &mut Asked) {
        match test {
            Test::Known => {}
            Test::Runs => asked.tests.push(Self::bytes_fit(count, size)),
            // (of no bytes, and of single ones, every count is one)
            Test::Claimed if size <= 1 => {}
            Test::Claimed => {
                let most = Instr::I32Const((u32::MAX / size) as i32);
                let claim = self.against(Helper::AtMost, count, most, Said::Bytes, at);
                asked.counts.push(claim);
            }
        }
    }

    fn bytes_fit(count: Instr, size: u32) -> Instr {
        let over = if size.is_power_of_two() {
            // (below 2^(32 - k), so no bit from there up is set)
            Instr::op2(Op::I32ShrU, count, Instr::I32Const(32 - size.trailing_zeros() as i32))
        } else {
            Instr::op2(Op::I32GtU, count, Instr::I32Const((u32::MAX / size) as i32))
        };
        Instr::op1(Op::I32Eqz, over)
    }

    fn copy(&mut self, source: Source, to: Written, mut tests: Asked, (tested, value, uid): (Tests, &Expr, u32), out: &mut Vec<Instr>) {
        let ty = value.ty();
        let copy = |from: Instr| Instr::Bulk(BulkOp::Copy, vec![to.at(), from, to.bytes()]);
        // What is copied, read where it is used or held, and then the tests
        match source {
            // An array is as many elements as its type says
            Source::Lies(address, offset) => {
                let TyKind::Array { len, .. } = *self.program.types.kind(ty) else { return };
                self.as_many(tested.lengths, (to.count(), Instr::I32Const(len.number() as i32)), uid, &mut tests);
                to.set(out);
                let address = if tests.is_empty() { address } else { self.waits(address, out) };
                tests.trap(out);
                self.copy_bytes(ty, (to.at(), 0), (address, offset, Some(value)), out);
            }
            Source::Registers(values) => {
                let TyKind::Array { len, .. } = *self.program.types.kind(ty) else { return };
                self.as_many(tested.lengths, (to.count(), Instr::I32Const(len.number() as i32)), uid, &mut tests);
                to.set(out);
                let values = if tests.is_empty() {
                    values
                } else {
                    let temps: Vec<u32> = self.types_of(ty).into_iter().map(|ty| self.scratch_local(ty)).collect();
                    self.set_locals(&temps, values, out);
                    temps.into_iter().map(Instr::LocalGet).collect()
                };
                tests.trap(out);
                self.store_registers(ty, to.at(), values, out);
            }
            Source::Range(parts) => {
                self.range_fits(tested.from, &parts, uid, &mut tests);
                let at = parts.at();
                to.set(out);
                out.extend(parts.setup);
                let at = self.address_and_length((at, parts.count), &to, (tested.lengths, uid), &mut tests, out);
                self.counted_bytes(tested.bytes, to.count(), to.size, uid, &mut tests);
                tests.trap(out);
                out.push(copy(at));
            }
            Source::Slice(values) if tested.lengths != Test::Known => {
                to.set(out);
                let at = if self.split(&values, 2) {
                    let mut values = values.into_iter();
                    let (at, count) = (values.next().unwrap(), values.next().unwrap());
                    self.address_and_length((at, count), &to, (tested.lengths, uid), &mut tests, out)
                } else {
                    let (at, count) = (self.scratch_local(ValType::I32), self.scratch_local(ValType::I32));
                    self.set_locals(&[at, count], values, out);
                    self.as_many(tested.lengths, (to.count(), Instr::LocalGet(count)), uid, &mut tests);
                    Instr::LocalGet(at)
                };
                self.counted_bytes(tested.bytes, to.count(), to.size, uid, &mut tests);
                tests.trap(out);
                out.push(copy(at));
            }
            Source::Slice(_) | Source::Array(..) => {
                let address = match source {
                    Source::Array(address, len) => {
                        self.as_many(tested.lengths, (to.count(), Instr::I32Const(len as i32)), uid, &mut tests);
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
                self.counted_bytes(tested.bytes, to.count(), to.size, uid, &mut tests);
                to.set(out);
                let address = if tests.is_empty() { address } else { self.waits(address, out) };
                tests.trap(out);
                out.push(copy(address));
            }
        }
    }

    /// A value in a local of the compiler's own.
    fn waits(&mut self, value: Instr, out: &mut Vec<Instr>) -> Instr {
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
        (test, uid): (Test, u32),
        tests: &mut Asked,
        out: &mut Vec<Instr>,
    ) -> Instr {
        let compared = test != Test::Known;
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
            self.as_many(test, (to.count(), count), uid, tests);
        }
        at
    }

    /// A fill computes its value once, after the range and before the
    /// tests. Bytes, and zeros or ones of any width, are one `memory.fill`;
    /// any other value is stored into each element.
    fn fill(&mut self, value: &Expr, to: Written, mut tests: Asked, (tested, uid): (Tests, u32), out: &mut Vec<Instr>) {
        let ty = value.ty();
        if self.program.types.holds_enum(ty) {
            return self.fill_holding(value, to, tests, (tested, uid), out);
        }
        let values = if self.is_slice(ty) || self.compound(ty) { self.values(value) } else { vec![self.expr(value).0] };
        let types = self.types_of(ty);
        let split = types.len() == 1 && values.len() == 1 || self.split(&values, types.len());
        let zeros = split && values.iter().all(is_zero);
        let ones = split && self.fills_place(ty) && values.iter().all(|value| matches!(value, Instr::I32Const(-1) | Instr::I64Const(-1)));
        if zeros || ones || (types.len() == 1 && to.size == 1) {
            let to = self.read_after(to, &values, uid);
            self.counted_bytes(tested.bytes, to.count(), to.size, uid, &mut tests);
            let byte = match values.into_iter().next() {
                _ if zeros => Instr::I32Const(0),
                _ if ones => Instr::I32Const(255),
                Some(value) if !tests.is_empty() && !is_constant(&value) => {
                    let held = self.scratch_local(ValType::I32);
                    self.set_and_test(&to, &tests, vec![Instr::LocalSet(held, Box::new(value))], out);
                    out.push(Instr::Bulk(BulkOp::Fill, vec![to.at(), Instr::LocalGet(held), to.bytes()]));
                    return;
                }
                Some(value) => value,
                None => return,
            };
            to.set(out);
            tests.trap(out);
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
        self.fill_loop(ty, Filled::Registers(held), set, to, tests, (tested, uid), out);
    }

    /// A fill of elements that hold an enum, each stored as an assignment
    /// stores it: by its parts where it is written as variants (one whose
    /// parts are all zeros is a `memory.fill`), and else from all of its
    /// registers.
    fn fill_holding(&mut self, value: &Expr, to: Written, mut tests: Asked, (tested, uid): (Tests, u32), out: &mut Vec<Instr>) {
        let ty = value.ty();
        let mut set = Vec::new();
        let filled = match self.written_parts(ty, value, 0) {
            Some(parts) if parts.iter().all(|part| is_zero(&part.value)) => {
                let to = self.read_after(to, &[], uid);
                self.counted_bytes(tested.bytes, to.count(), to.size, uid, &mut tests);
                to.set(out);
                tests.trap(out);
                out.push(Instr::Bulk(BulkOp::Fill, vec![to.at(), Instr::I32Const(0), to.bytes()]));
                return;
            }
            // (each part is computed once, in its turn, before the loop: a
            // constant is what it is there, and so is a local that no part
            // after it sets)
            Some(mut parts) => {
                for at in 0..parts.len() {
                    let (part, later) = parts[at..].split_first_mut().expect("a part");
                    let value = self.untested(&part.value);
                    let kept = |code| is_simple(code) && !later.iter().any(|later| sets_local_of(std::slice::from_ref(&later.value), code));
                    if is_constant(value) || kept(value) {
                        continue;
                    }
                    let held = self.scratch_local(part.ty);
                    set.push(std::mem::replace(&mut part.value, Instr::LocalGet(held)));
                    set.push(Instr::LocalTake(held));
                }
                Filled::Parts(parts)
            }
            None => {
                set.extend(self.values(value));
                let temps: Vec<u32> = self.types_of(ty).into_iter().map(|ty| self.scratch_local(ty)).collect();
                set.extend(temps.iter().rev().map(|&local| Instr::LocalTake(local)));
                Filled::Registers(temps.into_iter().map(Instr::LocalGet).collect())
            }
        };
        self.fill_loop(ty, filled, set, to, tests, (tested, uid), out);
    }

    /// Stores a value into an element.
    fn store_filled(&mut self, ty: TyId, to: Instr, filled: Filled, out: &mut Vec<Instr>) {
        match filled {
            Filled::Registers(held) if self.program.types.holds_enum(ty) => self.store_part(ty, &to, 0, &held, out),
            Filled::Registers(held) => self.store_registers(ty, to, held, out),
            Filled::Parts(parts) => self.store_parts(parts, to, out),
        }
    }

    /// The loop that stores a value into each element. Of a constant count
    /// it has a pass at least, and an element of one value is stored at an
    /// index; else a pointer steps from one element to the next, and what
    /// is left is counted down.
    #[allow(clippy::too_many_arguments)]
    fn fill_loop(
        &mut self,
        ty: TyId,
        filled: Filled,
        set: Vec<Instr>,
        mut to: Written,
        mut tests: Asked,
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
        let indexed = passes.is_some_and(|n| n > 0) && self.program.types.count(ty) == 1;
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
        self.counted_bytes(tested.bytes, to.count(), size, uid, &mut tests);
        self.set_and_test(&to, &tests, set, out);
        if nothing {
            return;
        }
        if indexed {
            let i = self.bulk_local("n", 1, ValType::I32, uid);
            out.push(Instr::LocalSet(i, Box::new(Instr::I32Const(0))));
            let offset = Instr::op2(Op::I32Mul, Instr::LocalGet(i), Instr::I32Const(size as i32));
            let mut body = Vec::new();
            self.store_filled(ty, Instr::op2(Op::I32Add, to.at(), offset), filled, &mut body);
            let step = Instr::LocalTee(i, Box::new(Instr::op2(Op::I32Add, Instr::LocalGet(i), Instr::I32Const(1))));
            body.push(Instr::BrIf(next.clone(), Box::new(Instr::op2(Op::I32LtU, step, to.count()))));
            out.push(Instr::Loop { label: next, result: Vec::new(), body });
            return;
        }
        let (Some(at), Some(left)) = (own_at.or(to.held_at), own_count.or(to.held_count)) else { return };
        let mut body = Vec::new();
        self.store_filled(ty, Instr::LocalGet(at), filled, &mut body);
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
    fn set_and_test(&mut self, to: &Written, tests: &Asked, set: Vec<Instr>, out: &mut Vec<Instr>) {
        to.set(out);
        claimed(&tests.ranges, out);
        match tests.all() {
            Some(all) if !set.is_empty() && (alters(&set, &all) || reads_memory(&all)) => {
                let hold = self.scratch_local(ValType::I32);
                out.push(Instr::LocalSet(hold, Box::new(all)));
                out.extend(set);
                trap_unless(Instr::LocalGet(hold), out);
            }
            all => {
                out.extend(set);
                if let Some(all) = all {
                    trap_unless(all, out);
                }
            }
        }
        claimed(&tests.counts, out);
    }
}
