//! Memory as wasm: loads, stores, copies and fills (reference 11.4), and
//! the addresses they take. What lies where is the type's layout
//! (`Types::layout`); nothing here decides a type.

use super::*;
use crate::wasm::{BulkOp, MemOp, Said};

/// The most parts of a value that loads and stores move from one place in
/// memory to another, or store as one byte over and over: from six on, one
/// `memory.copy` or `memory.fill` is smaller and not slower.
use crate::sema::hir::MOST_MOVED;

/// The load of a scalar of a type.
fn load_op(program: &Program, ty: TyId) -> MemOp {
    match *program.types.kind(ty) {
        TyKind::Bool => MemOp::I32Load8U,
        TyKind::Int { bits: 8, signed, .. } => {
            if signed {
                MemOp::I32Load8S
            } else {
                MemOp::I32Load8U
            }
        }
        TyKind::Int { bits: 16, signed, .. } => {
            if signed {
                MemOp::I32Load16S
            } else {
                MemOp::I32Load16U
            }
        }
        TyKind::Int { bits: 64, .. } => MemOp::I64Load,
        TyKind::F32 => MemOp::F32Load,
        TyKind::F64 => MemOp::F64Load,
        _ => MemOp::I32Load,
    }
}

fn store_op(program: &Program, ty: TyId) -> MemOp {
    match *program.types.kind(ty) {
        TyKind::Bool | TyKind::Int { bits: 8, .. } => MemOp::I32Store8,
        TyKind::Int { bits: 16, .. } => MemOp::I32Store16,
        TyKind::Int { bits: 64, .. } => MemOp::I64Store,
        TyKind::F32 => MemOp::F32Store,
        TyKind::F64 => MemOp::F64Store,
        _ => MemOp::I32Store,
    }
}

/// The widest accesses that cover so many bytes: of 8 bytes, then at most
/// one each of 4, 2 and 1. Each with where it starts.
fn wide_parts(size: u64) -> Vec<(u64, u32)> {
    let mut parts: Vec<(u64, u32)> = (0..size / 8).map(|i| (i * 8, 8)).collect();
    let mut at = size / 8 * 8;
    for width in [4u32, 2, 1] {
        if size & width as u64 != 0 {
            parts.push((at, width));
            at += width as u64;
        }
    }
    parts
}

fn wide_count(size: u64) -> u64 {
    size / 8 + [4u64, 2, 1].iter().filter(|&&n| size & n != 0).count() as u64
}

fn wide_ops(width: u32) -> (MemOp, MemOp, ValType) {
    match width {
        8 => (MemOp::I64Load, MemOp::I64Store, ValType::I64),
        4 => (MemOp::I32Load, MemOp::I32Store, ValType::I32),
        2 => (MemOp::I32Load16U, MemOp::I32Store16, ValType::I32),
        _ => (MemOp::I32Load8U, MemOp::I32Store8, ValType::I32),
    }
}

/// Whether an address used `uses` times is written out at each: a local's
/// read is, and a constant that takes no more bytes so than in a local.
fn is_repeated(ptr: &Instr, uses: usize) -> bool {
    match ptr {
        Instr::LocalGet(_) => true,
        Instr::I32Const(constant) => {
            let mut bytes = 2;
            let mut n = *constant;
            while !(-64..=63).contains(&n) {
                bytes += 1;
                n >>= 7;
            }
            (uses as i64 - 1) * (bytes - 2) <= 4
        }
        _ => false,
    }
}

fn loads_memory(code: &Instr) -> bool {
    let mut found = false;
    code.walk(&mut |i| found |= matches!(i, Instr::Mem(op, ..) if !op.is_store()));
    found
}

/// Whether code reads memory, or could through a call.
pub(super) fn reads_memory(code: &Instr) -> bool {
    let mut found = false;
    code.walk(&mut |i| found |= matches!(i, Instr::Call(..)) || matches!(i, Instr::Mem(op, ..) if !op.is_store()));
    found
}

/// Whether code writes memory, or could through a call.
fn writes_memory(code: &Instr) -> bool {
    let mut found = false;
    code.walk(&mut |i| found |= matches!(i, Instr::Call(..) | Instr::Bulk(..)) || matches!(i, Instr::Mem(op, ..) if op.is_store()));
    found
}

fn reads_global(code: &Instr) -> bool {
    let mut found = false;
    code.walk(&mut |i| found |= matches!(i, Instr::GlobalGet(_)));
    found
}

/// Whether `code` sets a local that `address` reads.
pub(super) fn sets_local_of(code: &[Instr], address: &Instr) -> bool {
    let mut read = Vec::new();
    address.walk(&mut |i| {
        if let Instr::LocalGet(n) = i {
            read.push(*n);
        }
    });
    if read.is_empty() {
        return false;
    }
    let mut found = false;
    for instr in code {
        instr.walk(&mut |i| {
            if let Instr::LocalSet(n, _) | Instr::LocalTee(n, _) | Instr::LocalTake(n) = i {
                found |= read.contains(n);
            }
        });
    }
    found
}

/// Whether `second` can be evaluated before `first` for the same values:
/// `first` does nothing else and cannot trap, and `second` changes nothing
/// that it reads.
fn commutes(first: &Instr, second: &[Instr]) -> bool {
    is_droppable(first) && !alters(second, first)
}

/// Whether `code` can change what `read` gives, as far as that is locals
/// and globals: by setting one it reads, or, where it reads a global, by a
/// call.
pub(super) fn alters(code: &[Instr], read: &Instr) -> bool {
    if sets_local_of(code, read) {
        return true;
    }
    let mut globals = Vec::new();
    read.walk(&mut |i| {
        if let Instr::GlobalGet(n) = i {
            globals.push(*n);
        }
    });
    if globals.is_empty() {
        return false;
    }
    let mut found = false;
    for instr in code {
        instr.walk(&mut |i| {
            found |= match i {
                Instr::Call(..) => true,
                Instr::GlobalSet(n, _) | Instr::GlobalTake(n) => globals.contains(n),
                _ => false,
            }
        });
    }
    found
}

/// Whether a slice's two values are read from one place in memory, its
/// address and then its length 4 bytes on.
fn is_slice_in_memory(ptr: &Instr, len: &Instr) -> bool {
    match (ptr, len) {
        (Instr::Mem(MemOp::I32Load, at, a), Instr::Mem(MemOp::I32Load, next, b)) => {
            *next == at.wrapping_add(4)
                && a.len() == 1
                && b.len() == 1
                && is_repeatable(&a[0])
                && format!("{:?}", a[0]) == format!("{:?}", b[0])
        }
        _ => false,
    }
}

/// The address of an element. A known index is a known number of bytes
/// on, and an add of them, not the offset of a load: the address wraps at
/// 32 bits, where a load at an offset past them traps.
///
/// `unsigned`: the index is of an unsigned type, so a constant of it is the
/// number above 2147483647 that its bits are, and no negative one.
pub(super) fn element_at(ptr: Instr, index: Instr, size: u32, unsigned: bool) -> Instr {
    match index {
        Instr::I32Const(n) if n >= 0 || unsigned => {
            let bytes = (n as u32).wrapping_mul(size);
            match ptr {
                Instr::I32Const(start) if start >= 0 => Instr::I32Const(start.wrapping_add(bytes as i32)),
                ptr if bytes == 0 => ptr,
                ptr => Instr::op2(Op::I32Add, ptr, Instr::I32Const(bytes as i32)),
            }
        }
        index if size == 1 => Instr::op2(Op::I32Add, ptr, index),
        index => Instr::op2(Op::I32Add, ptr, Instr::op2(Op::I32Mul, index, Instr::I32Const(size as i32))),
    }
}

/// A place as an address of its own, as a copy or a fill takes it.
fn address_of(base: Instr, offset: u32) -> Instr {
    match (offset, &base) {
        (0, _) => base,
        (_, Instr::I32Const(constant)) => Instr::I32Const(constant.wrapping_add(offset as i32)),
        _ => Instr::op2(Op::I32Add, base, Instr::I32Const(offset as i32)),
    }
}

/// What runs between where a range is computed and where its parts are
/// last read, which may change a local that one is read from. Whoever asks
/// for the parts says which it is.
#[derive(Clone, Copy)]
pub(super) enum Until<'c> {
    /// Nothing of the program's: they are read at once
    Read,
    /// This: a part that it changes waits in a local of its own
    Runs(&'c [Instr]),
    /// Code that whoever asks for the parts looks at, who holds what it
    /// changes where they wait for it
    Held,
}

/// The parts of a range (`range_parts`): what is set up for them, the
/// address of what it is a range of, its start, and its end, or the
/// count where the end is written as the start plus one.
#[derive(Clone)]
pub(super) struct RangeParts {
    pub setup: Vec<Instr>,
    ptr: Instr,
    first: Instr,
    last: Instr,
    added: bool,
    /// The start, where it is a constant
    known_first: Option<u32>,
    /// The length of what it is taken of: none for a many-pointer
    len: Option<Instr>,
}

impl RangeParts {
    /// Whether a loop over the range goes from its start to its end: one
    /// from 0, or whose end is a count from its start, is walked as any
    /// slice is.
    fn walked(&self) -> bool {
        !self.added && self.known_first != Some(0)
    }

    /// The address of the first element, and how many there are.
    pub fn value(&self, size: u32) -> (Instr, Instr) {
        let (ptr, first, last) = (self.ptr.clone(), self.first.clone(), self.last.clone());
        let count = if self.added || self.known_first == Some(0) { last } else { Instr::op2(Op::I32Sub, last, first.clone()) };
        // (a constant offset wraps as the product would)
        let address = match self.known_first {
            Some(0) => ptr,
            Some(a) => Instr::op2(Op::I32Add, ptr, Instr::I32Const(a.wrapping_mul(size) as i32)),
            None if size == 1 => Instr::op2(Op::I32Add, ptr, first),
            None => Instr::op2(Op::I32Add, ptr, Instr::op2(Op::I32Mul, first, Instr::I32Const(size as i32))),
        };
        (address, count)
    }

    /// The test that the range fits, `start <= end <= length`, without
    /// what holds of any value: a start of 0, and an end that is the
    /// length. None where nothing is left of it.
    pub fn fits(&self) -> Option<Instr> {
        let holds = self.ordered().map(|(_, low, high)| Instr::op2(Op::I32LeU, low, high));
        holds.reduce(|a, b| Instr::op2(Op::I32And, a, b))
    }

    /// What that is made of: each a number that is at most another.
    pub fn ordered(&self) -> impl Iterator<Item = (Said, Instr, Instr)> {
        let end = if self.added { Instr::op2(Op::I32Add, self.first.clone(), self.last.clone()) } else { self.last.clone() };
        let starts = (self.known_first != Some(0)).then(|| (Said::Start, self.first.clone(), end.clone()));
        let len = self.len.clone();
        let ends = len.clone().filter(|len| !same_code(&end, len)).map(|len| (Said::End, end, len));
        starts.filter(|_| len.is_some()).into_iter().chain(ends)
    }
}

/// A read of a local or a constant: read where it is used, it is what it
/// was unless the local is set before.
pub(super) fn is_simple(code: &Instr) -> bool {
    matches!(code, Instr::LocalGet(_) | Instr::I32Const(_))
}

pub(super) fn same_code(a: &Instr, b: &Instr) -> bool {
    format!("{a:?}") == format!("{b:?}")
}

/// The accesses of a value in memory: where each starts, its load, its
/// store and the wasm value it is.
struct Access {
    offset: u32,
    load: MemOp,
    store: MemOp,
    ty: ValType,
}

impl FuncLower<'_> {
    pub(super) fn is_slice(&self, ty: TyId) -> bool {
        matches!(self.program.types.kind(ty), TyKind::Slice { .. })
    }

    /// One access for each register of a type, in their order.
    fn accesses(&self, ty: TyId) -> Vec<Access> {
        let program = self.program;
        program
            .types
            .layout(ty)
            .into_iter()
            .map(|(offset, scalar)| Access {
                offset: offset as u32,
                load: load_op(program, scalar),
                store: store_op(program, scalar),
                ty: program.types.val_type(scalar).unwrap_or(ValType::I32),
            })
            .collect()
    }

    fn wide_accesses(&self, size: u64) -> Vec<Access> {
        wide_parts(size)
            .into_iter()
            .map(|(offset, width)| {
                let (load, store, ty) = wide_ops(width);
                Access { offset: offset as u32, load, store, ty }
            })
            .collect()
    }

    /// How many loads a value of a type takes, counted no further than `most`.
    fn parts_up_to(&self, ty: TyId, most: u64) -> u64 {
        let types = &self.program.types;
        match types.kind(ty) {
            TyKind::Slice { .. } => 2,
            TyKind::Array { len, elem } => most.min(self.parts_up_to(*elem, most).saturating_mul(*len as u64)),
            TyKind::Tuple(fields) => {
                let mut n = 0u64;
                for field in fields {
                    n = n.saturating_add(self.parts_up_to(field.ty, most));
                    if n >= most {
                        return most;
                    }
                }
                n
            }
            _ => 1,
        }
    }

    /// Even a place of no bytes evaluates its address.
    fn unused_address(&self, ptr: Instr, out: &mut Vec<Instr>) {
        if !is_droppable(&ptr) {
            out.push(ptr);
            out.push(Instr::Drop);
        }
    }

    /// The value of a type that lies at `ptr` plus `offset`: one load for
    /// each register, at its place. The address is evaluated once: one
    /// that is more than a local or a constant goes into a local of the
    /// compiler's own with the first load.
    #[inline(never)]
    pub(super) fn load(&mut self, ty: TyId, ptr: Instr, offset: u32) -> Vec<Instr> {
        let accesses = self.accesses(ty);
        self.load_accesses(&accesses, self.is_slice(ty), self.compound(ty), ptr, offset)
    }

    fn load_accesses(&mut self, accesses: &[Access], slice: bool, compound: bool, ptr: Instr, offset: u32) -> Vec<Instr> {
        if slice {
            let loads = |p: &Instr| -> Vec<Instr> { accesses.iter().map(|a| Instr::load(a.load, offset + a.offset, p.clone())).collect() };
            if is_repeatable(&ptr) {
                return loads(&ptr);
            }
            let tmp = self.scratch_local(ValType::I32);
            let mut body = vec![Instr::LocalSet(tmp, Box::new(ptr))];
            body.extend(loads(&Instr::LocalGet(tmp)));
            return vec![Instr::Block { label: String::new(), result: accesses.iter().map(|a| a.ty).collect(), body }];
        }
        if !compound {
            return accesses.first().map(|a| Instr::load(a.load, offset + a.offset, ptr)).into_iter().collect();
        }
        if accesses.is_empty() {
            let mut out = Vec::new();
            self.unused_address(ptr, &mut out);
            return if out.is_empty() { out } else { vec![Instr::Seq(0, out)] };
        }
        let (first, rest) = self.once(ptr, accesses.len());
        accesses
            .iter()
            .enumerate()
            .map(|(i, a)| Instr::load(a.load, offset + a.offset, if i == 0 { first.clone() } else { rest.clone() }))
            .collect()
    }

    /// An address used several times: as it is where it is repeated, and
    /// else in a local of the compiler's own, set at its first use.
    fn once(&mut self, ptr: Instr, uses: usize) -> (Instr, Instr) {
        if uses <= 1 || is_repeated(&ptr, uses) {
            return (ptr.clone(), ptr);
        }
        let tmp = self.scratch_local(ValType::I32);
        (Instr::LocalTee(tmp, Box::new(ptr)), Instr::LocalGet(tmp))
    }

    /// An address: a pointer's value, a slice's first register.
    #[inline(never)]
    pub(super) fn address(&mut self, e: &Expr) -> Instr {
        self.expr(e).0
    }

    /// Whether a value is of an unsigned integer type.
    fn unsigned(&self, e: &Expr) -> bool {
        self.program.types.int(e.ty()).is_some_and(|(_, signed)| !signed)
    }

    /// The address that an index counts from: a slice's own (`of_slice`),
    /// with its length not loaded where the slice lies in memory.
    #[inline(never)]
    pub(super) fn base(&mut self, base: &Expr, of_slice: bool) -> Instr {
        let (true, ExprKind::At { address, offset, .. }) = (of_slice && self.whole_slices, &base.kind) else {
            return self.address(base);
        };
        let mut accesses = self.accesses(TyId::U32);
        accesses.extend(self.accesses(TyId::U32).into_iter().map(|length| Access { offset: 4, ..length }));
        let address = self.address(address);
        let mut body = self.load_accesses(&accesses, true, false, address, *offset);
        body.push(Instr::Drop);
        Instr::Block { label: String::new(), result: vec![ValType::I32], body }
    }

    /// An address moved by elements (`ExprKind::Move`).
    #[inline(never)]
    pub(super) fn moved(&mut self, base: Instr, index: &Expr, size: u32, back: bool, picked: bool) -> Instr {
        let op = if back { Op::I32Sub } else { Op::I32Add };
        // An element a constant picks is so many bytes on, in the 32 bits
        // of an address. What is written is what is emitted: a move by 0
        // is an addition of 0.
        // (an index below 0 is left as it is written)
        let constant = match &index.kind {
            ExprKind::Const(Const::Int(n)) if !picked || !num_traits::Signed::is_negative(n) => Some(n),
            _ => None,
        };
        if let Some(n) = constant {
            let bytes = (low_bits(n) as u32).wrapping_mul(size);
            // (the first element is where the base is, and an element of
            // what lies at an address that is known lies at one too)
            if picked && num_traits::Zero::is_zero(n) {
                return base;
            }
            if let (true, Instr::I32Const(constant)) = (picked, &base) {
                return Instr::I32Const(constant.wrapping_add(bytes as i32));
            }
            return Instr::op2(op, base, Instr::I32Const(bytes as i32));
        }
        let index = self.kept(index);
        let bytes = if size == 1 { index } else { Instr::op2(Op::I32Mul, index, Instr::I32Const(size as i32)) };
        Instr::op2(op, base, bytes)
    }

    /// `xs[i] ?? v` (`ExprKind::Checked`): the object and the index are
    /// each evaluated once, in that order, whatever the test says. A part
    /// is read where it is used, the address after the test, where that
    /// changes nothing; any other is held in a local of the place's name.
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    pub(super) fn checked(
        &mut self,
        e: &Expr,
        of: &Expr,
        index: &Expr,
        len: Option<u32>,
        size: u32,
        fallback: &Expr,
        place: bool,
    ) -> Instr {
        let at = e.span.start;
        let ty = e.ty();
        let result = if place { vec![ValType::I32] } else { self.types_of(ty) };
        let otherwise = if place { vec![self.address(fallback)] } else { self.values(fallback) };
        let unsigned = self.unsigned(index);
        let index = self.kept(index);
        let object = self.values(of);
        let parts = match len {
            Some(len) => Some((object[0].clone(), Instr::I32Const(len as i32))),
            None if self.split(&object, 2) => Some((object[0].clone(), object[1].clone())),
            None => None,
        };
        let (keep_ptr, keep_len) = match &parts {
            Some((ptr, len)) => {
                // (a slice in memory is beside its length, so reading that
                // traps where reading it would)
                let beside = is_slice_in_memory(ptr, len) && is_repeatable(&index);
                let after = [len.clone(), index.clone()];
                let keep_ptr = !(beside || commutes(ptr, &after));
                let keep_len = !(commutes(len, std::slice::from_ref(&index))
                    || commutes(&index, std::slice::from_ref(len))
                    || (is_repeatable(len) && is_repeatable(&index)));
                (keep_ptr, keep_len)
            }
            None => (true, true),
        };
        let simple = matches!(index, Instr::LocalGet(_) | Instr::I32Const(_));
        let keep_idx = !(simple && !sets_local_of(&object, &index));
        let local =
            |keep: bool, part: &str, lower: &mut Self| keep.then(|| lower.named_local(format!("__coal_{part}_{at}"), ValType::I32, at));
        let idx_local = local(keep_idx, "idx", self);
        let ptr_local = local(keep_ptr, "ptr", self);
        let len_local = local(keep_len, "len", self);
        let mut setup = Vec::new();
        let (ptr, len) = match parts {
            Some((ptr, len)) => {
                let mut hold = |local: Option<u32>, value: Instr| match local {
                    Some(local) => {
                        setup.push(Instr::LocalSet(local, Box::new(value)));
                        Instr::LocalGet(local)
                    }
                    None => value,
                };
                let ptr = hold(ptr_local, ptr);
                (ptr, hold(len_local, len))
            }
            // (a slice that is computed, on the stack)
            None => {
                let (ptr, len) = (ptr_local.unwrap_or(0), len_local.unwrap_or(0));
                setup.extend(object);
                setup.push(Instr::LocalTake(len));
                setup.push(Instr::LocalTake(ptr));
                (Instr::LocalGet(ptr), Instr::LocalGet(len))
            }
        };
        let (tested, index) = match idx_local {
            Some(local) => (Instr::LocalTee(local, Box::new(index)), Instr::LocalGet(local)),
            None => (index.clone(), index),
        };
        let fits = Instr::op2(Op::I32LtU, tested, len);
        let address = element_at(ptr, index, size, unsigned);
        let then = if place { vec![address] } else { self.load(ty, address, 0) };
        let test = Instr::If { label: None, result: result.clone(), cond: Box::new(fits), then, otherwise };
        if setup.is_empty() {
            return test;
        }
        setup.push(test);
        if place {
            Instr::Block { label: String::new(), result, body: setup }
        } else {
            Instr::Seq(result.len() as u32, setup)
        }
    }

    /// The parts of `xs[a..b]`: the address of what it is taken of, its
    /// start, and its end, or the count where the end is the start plus
    /// one (`added`). Each part is read where it stands where it is a
    /// local or a constant that nothing after it sets, and else kept in a
    /// local named after the range, so that it is computed once and in
    /// order.
    pub(super) fn range_parts(
        &mut self,
        e: &Expr,
        of: &Expr,
        (start, end): (Option<&Expr>, Option<&Expr>),
        len: Option<u32>,
        until: Until,
    ) -> RangeParts {
        let slice = matches!(self.program.types.kind(of.ty()), TyKind::Slice { .. });
        let unsigned = start.is_some_and(|bound| self.unsigned(bound));
        let object = self.values(of);
        let bounds = (start.map(|bound| self.kept(bound)), end.map(|bound| self.kept(bound)));
        self.kept_parts(e.span.start, slice, object, bounds, (unsigned, len), until)
    }

    /// The parts of a range from the code of each: what it is a range of,
    /// its start and its end. (`unsigned`: a start that is a constant of
    /// an unsigned type is the number its bits are.)
    #[inline(never)]
    fn kept_parts(
        &mut self,
        at: u32,
        slice: bool,
        object: Vec<Instr>,
        (start, given): (Option<Instr>, Option<Instr>),
        (unsigned, len): (bool, Option<u32>),
        until: Until,
    ) -> RangeParts {
        let later = match until {
            Until::Runs(later) => later,
            Until::Read | Until::Held => &[],
        };
        let mut setup: Vec<Instr> = Vec::new();
        let keep = |lower: &mut Self, code: Instr, name: &str, rest: &[&Instr], setup: &mut Vec<Instr>| -> Instr {
            let set = |later: &[Instr]| sets_local_of(later, &code);
            if is_simple(&code) && !set(later) && !rest.iter().any(|later| set(std::slice::from_ref(*later))) {
                return code;
            }
            let local = lower.named_local(format!("__sl_{name}_{at}"), ValType::I32, at);
            setup.push(Instr::LocalSet(local, Box::new(code)));
            Instr::LocalGet(local)
        };
        let bounds: Vec<&Instr> = start.iter().chain(given.iter()).collect();
        let (ptr, length) = if slice {
            if self.split(&object, 2) {
                let mut parts = object.into_iter();
                let (p, n) = (parts.next().unwrap(), parts.next().unwrap());
                let after: Vec<&Instr> = std::iter::once(&n).chain(bounds.iter().copied()).collect();
                let ptr = keep(self, p, "p", &after, &mut setup);
                let n = n.clone();
                (ptr, Some(keep(self, n, "n", &bounds, &mut setup)))
            } else {
                let (p, n) = (
                    self.named_local(format!("__sl_p_{at}"), ValType::I32, at),
                    self.named_local(format!("__sl_n_{at}"), ValType::I32, at),
                );
                setup.extend(object);
                setup.push(Instr::LocalTake(n));
                setup.push(Instr::LocalTake(p));
                (Instr::LocalGet(p), Some(Instr::LocalGet(n)))
            }
        } else {
            let pointer = object.into_iter().next().unwrap_or(Instr::I32Const(0));
            (keep(self, pointer, "p", &bounds, &mut setup), len.map(|n| Instr::I32Const(n as i32)))
        };
        let of_len = length.clone();
        let same = same_code;
        let written = start.clone();
        let first = match start {
            Some(code) => keep(self, code, "a", &given.iter().collect::<Vec<_>>(), &mut setup),
            None => Instr::I32Const(0),
        };
        // An end that is the start plus a count, `p[at..at + n]`, has that
        // count, as wrapping arithmetic gives it
        let added = match (&written, &given) {
            (Some(written), Some(Instr::Op(Op::I32Add, sum))) if same(written, &first) && sum.len() == 2 => {
                if same(&sum[0], &first) {
                    Some(sum[1].clone())
                } else if same(&sum[1], &first) && !sets_local_of(std::slice::from_ref(&sum[0]), &first) {
                    Some(sum[0].clone())
                } else {
                    None
                }
            }
            _ => None,
        };
        let known_first = match &first {
            Instr::I32Const(n) if *n >= 0 || unsigned => Some(*n as u32),
            _ => None,
        };
        let (last, added) = match added {
            Some(added) => (keep(self, added, "b", &[], &mut setup), true),
            None => {
                let last = given.or(length).unwrap_or(Instr::I32Const(0));
                (keep(self, last, "b", &[], &mut setup), false)
            }
        };
        RangeParts { setup, ptr, first, last, added, known_first, len: of_len }
    }

    /// `xs[a..b]`, proven to fit (reference 4.8): the address of what it
    /// is taken of plus the bytes of its start, and its end minus its
    /// start. Each part is read where it stands where it is a local or a
    /// constant that nothing after it sets, and else kept in a local
    /// named after the range, so that it is computed once and in order.
    #[inline(never)]
    pub(super) fn range(
        &mut self,
        e: &Expr,
        of: &Expr,
        (start, end): (Option<&Expr>, Option<&Expr>),
        len: Option<u32>,
        size: u32,
    ) -> Instr {
        // (what a range is of may be a range, as deep as ranges go: this
        // holds the code of the three while they are asked for, and the
        // work on them is `ranged`)
        let slice = matches!(self.program.types.kind(of.ty()), TyKind::Slice { .. });
        let unsigned = start.is_some_and(|bound| self.unsigned(bound));
        let object = self.values(of);
        let bounds = (start.map(|bound| self.kept(bound)), end.map(|bound| self.kept(bound)));
        self.ranged(e.span.start, slice, object, bounds, unsigned, (len, size))
    }

    #[inline(never)]
    fn ranged(
        &mut self,
        at: u32,
        slice: bool,
        object: Vec<Instr>,
        bounds: (Option<Instr>, Option<Instr>),
        unsigned: bool,
        (len, size): (Option<u32>, u32),
    ) -> Instr {
        let parts = self.kept_parts(at, slice, object, bounds, (unsigned, len), Until::Read);
        Self::range_value(parts, size)
    }

    /// A range as a value: the address of its start, and how many
    /// elements it is of.
    fn range_value(parts: RangeParts, size: u32) -> Instr {
        let (address, count) = parts.value(size);
        let mut setup = parts.setup;
        if setup.is_empty() {
            return Instr::Seq(2, vec![address, count]);
        }
        setup.push(address);
        setup.push(count);
        Instr::Block { label: String::new(), result: vec![ValType::I32, ValType::I32], body: setup }
    }

    /// The memory that a slice reaches seen as elements of another type
    /// (`ExprKind::View`): the slice's address, and its length counted in
    /// them, rounded down. Of the same size it is the slice. Where neither
    /// size is a multiple of the other it is computed in 64 bits, where
    /// the bytes of any slice fit.
    #[inline(never)]
    pub(super) fn view_values(&mut self, of: &Expr, from: u32, to: u32) -> Vec<Instr> {
        let mut body = self.values(of);
        if from == to {
            return body;
        }
        let len = self.scratch_local(ValType::I32);
        body.push(Instr::LocalTake(len));
        body.push(Self::viewed(Instr::LocalGet(len), from, to));
        vec![Instr::Block { label: String::new(), result: vec![ValType::I32, ValType::I32], body }]
    }

    /// Two slices compared (`==`, `!=`): they are equal where their
    /// addresses and their lengths are.
    #[inline(never)]
    pub(super) fn compare_slices(&mut self, op: BinOp, a: &Expr, b: &Expr) -> Instr {
        let mut left = self.values(a);
        let right = self.values(b);
        // (the left one is read before the right one runs, which may write it)
        if !matches!(right[..], [Instr::I32Const(_), Instr::I32Const(_)]) {
            left = vec![Instr::Block { label: String::new(), result: vec![ValType::I32; 2], body: left }];
        }
        let mut body = Vec::new();
        let [a, a_len] = self.read_twice(left, &mut body);
        let [b, b_len] = self.read_twice(right, &mut body);
        let equal = Instr::op2(Op::I32And, Instr::op2(Op::I32Eq, a, b), Instr::op2(Op::I32Eq, a_len, b_len));
        let equal = if body.is_empty() {
            equal
        } else {
            body.push(equal);
            Instr::Block { label: String::new(), result: vec![ValType::I32], body }
        };
        if op == BinOp::Ne {
            Instr::op1(Op::I32Eqz, equal)
        } else {
            equal
        }
    }

    /// The two registers of a slice, each as code that may be written more
    /// than once: as they are, or held in locals first.
    fn read_twice(&mut self, slice: Vec<Instr>, setup: &mut Vec<Instr>) -> [Instr; 2] {
        match <[Instr; 2]>::try_from(slice) {
            Ok(pair) if pair.iter().all(is_simple) => pair,
            slice => {
                setup.extend(slice.map_or_else(|slice| slice, Vec::from));
                let (ptr, len) = (self.scratch_local(ValType::I32), self.scratch_local(ValType::I32));
                setup.extend([Instr::LocalTake(len), Instr::LocalTake(ptr)]);
                [Instr::LocalGet(ptr), Instr::LocalGet(len)]
            }
        }
    }

    /// How many elements of `to` bytes there are in `len` of `from` bytes.
    pub(super) fn viewed(len: Instr, from: u32, to: u32) -> Instr {
        let word = |n: u32| Instr::I32Const(n as i32);
        if from.is_multiple_of(to) {
            Instr::op2(Op::I32Mul, len, word(from / to))
        } else if to.is_multiple_of(from) {
            Instr::op2(Op::I32DivU, len, word(to / from))
        } else {
            let bytes = Instr::op2(Op::I64Mul, Instr::op1(Op::I64ExtendI32U, len), Instr::I64Const(from.into()));
            Instr::op1(Op::I32WrapI64, Instr::op2(Op::I64DivU, bytes, Instr::I64Const(to.into())))
        }
    }

    /// `cstr_len(z)`: the elements of an array that a zero ends, counted
    /// up to the zero. And `cstr(z)`, the `slice` of them: the address,
    /// computed once, and that count.
    #[inline(never)]
    pub(super) fn scan(&mut self, slice: bool, z: &Expr) -> Instr {
        let first = self.address(z);
        self.scan_from(slice, first, self.ends_at(z.ty()))
    }

    /// The size of the elements of an array that a zero ends.
    pub(super) fn ends_at(&self, ty: TyId) -> u32 {
        match self.program.types.kind(ty) {
            TyKind::Terminated { elem } => self.program.types.size(*elem) as u32,
            _ => unreachable!("a scan is of an array that a zero ends"),
        }
    }

    /// The same from an address on.
    pub(super) fn scan_from(&mut self, slice: bool, mut first: Instr, stride: u32) -> Instr {
        let start = slice.then(|| self.scratch_local(ValType::I32));
        let start = start.map(|start| {
            let address = std::mem::replace(&mut first, Instr::LocalGet(start));
            Instr::LocalTee(start, Box::new(address))
        });
        let (at, n) = (self.scratch_local(ValType::I32), self.scratch_local(ValType::I32));
        let (word, zero) = terminator(stride);
        let count = || Instr::LocalGet(n);
        let offset = if stride == 1 { count() } else { Instr::op2(Op::I32Mul, count(), Instr::I32Const(stride as i32)) };
        let element = Instr::Mem(word, 0, vec![Instr::op2(Op::I32Add, Instr::LocalGet(at), offset)]);
        let pass = vec![
            Instr::BrIf("__scan".into(), Box::new(Instr::op1(zero, element))),
            Instr::LocalSet(n, Box::new(Instr::op2(Op::I32Add, count(), Instr::I32Const(1)))),
            Instr::Br("__next".into()),
        ];
        let body = vec![
            Instr::LocalSet(at, Box::new(first)),
            Instr::LocalSet(n, Box::new(Instr::I32Const(0))),
            Instr::Block {
                label: "__scan".into(),
                result: Vec::new(),
                body: vec![Instr::Loop { label: "__next".into(), result: Vec::new(), body: pass }],
            },
            count(),
        ];
        let counted = Instr::Block { label: String::new(), result: vec![ValType::I32], body };
        match start {
            None => counted,
            Some(start) => Instr::Block { label: String::new(), result: vec![ValType::I32, ValType::I32], body: vec![start, counted] },
        }
    }

    /// A `let` of a range that only loops read: each walks the range
    /// itself, from its start to its end, so what those are here is kept
    /// for them (reference, Elements).
    pub(super) fn let_walked(&mut self, target: &Target, value: &Expr, out: &mut Vec<Instr>) -> bool {
        let Place::Local(local) = target.root else { return false };
        let ExprKind::Range { of, start: Some(start), end, len, size } = &value.kind else { return false };
        if self.func.locals[local.0 as usize].reads != hir::Reads::Loops {
            return false;
        }
        let mut parts = self.range_parts(value, of, (Some(start), end.as_deref()), *len, Until::Read);
        out.append(&mut parts.setup);
        let (address, count) = parts.value(*size);
        let slots = self.locals[local.0 as usize].clone();
        self.set_locals(&slots, vec![address, count], out);
        if parts.walked() {
            for part in [&mut parts.ptr, &mut parts.first, &mut parts.last] {
                if !matches!(part, Instr::I32Const(_)) {
                    let held = self.scratch_local(ValType::I32);
                    let code = std::mem::replace(part, Instr::LocalGet(held));
                    out.push(Instr::LocalSet(held, Box::new(code)));
                }
            }
            self.walked.insert(local, parts);
        }
        true
    }

    /// `for x in xs` over a sequence in memory (`Stmt::Each`, reference
    /// 11.3). A pointer walks from the first element by the element's
    /// size, and each pass loads the element it is at, so none needs a
    /// bounds check. A walk of a `*[N]T` is tested after each pass for the
    /// pointer being at the end, a slice's counts the elements left, and a
    /// terminated array's tests each element before its pass. With an
    /// index, the loop is the count loop over it, and no pointer is stepped.
    pub(super) fn each_loop(&mut self, stmt: &Stmt, out: &mut Vec<Instr>) {
        let Stmt::Each { var, index, of, of_continues, elem, address, body, breaks, at: named, body_at: at, .. } = stmt else { return };
        let (var, index, elem, address, breaks, named, at) = (*var, *index, *elem, *address, *breaks, *named, *at);
        let types = &self.program.types;
        let stride = types.size(elem) as u32;
        let (slice, terminated, len) = match types.kind(of.ty()) {
            TyKind::Slice { .. } => (true, false, None),
            TyKind::Terminated { .. } => (false, true, None),
            _ => (false, false, types.pointed_len(of.ty())),
        };
        let value: Vec<u32> = var.map_or(Vec::new(), |var| self.locals[var.0 as usize].clone());
        let counter = index.map(|index| self.locals[index.0 as usize][0]);
        // The body is written before what is looped over
        self.frames.push(Frame { break_label: "break".into(), continue_label: Some("continue".into()), blocks: self.deferred.len() });
        let pass = self.block(body);
        // A range that has a start, and whose end is no count from it, is
        // walked by the index of its elements in what it is a range of,
        // from the start until the end
        let mut walked = None;
        let iter = match &written(of).kind {
            ExprKind::Range { of: ranged, start: Some(start), end, len, size } if !of_continues => {
                // (what the body changes of it is held below)
                let parts = self.range_parts(written(of), ranged, (Some(start), end.as_deref()), *len, Until::Held);
                if parts.walked() && stride > 0 {
                    walked = Some(parts);
                    Vec::new()
                } else {
                    match Self::range_value(parts, *size) {
                        Instr::Seq(_, parts) => parts,
                        whole => vec![whole],
                    }
                }
            }
            // (or a variable that a `let` gave such a range)
            ExprKind::Local(local, _) if stride > 0 && self.walked.contains_key(local) => {
                walked = self.walked.get(local).cloned();
                Vec::new()
            }
            // (a continue in it computes it again)
            _ if *of_continues => {
                let result = self.types_of(of.ty());
                vec![Instr::Loop { label: "continue".into(), result, body: self.values(of) }]
            }
            _ => self.values(of),
        };
        self.frames.pop();
        let (ptr_name, end_name) =
            (format!("__for_ptr_{named}"), if slice { format!("__for_left_{named}") } else { format!("__for_end_{named}") });
        let bind = |lower: &mut Self, element: Vec<Instr>, out: &mut Vec<Instr>| {
            if value.len() == 1 && element.len() == 1 {
                let mut element = element;
                out.push(Instr::LocalSet(value[0], Box::new(element.pop().unwrap())));
            } else if !value.is_empty() {
                out.extend(element);
                out.extend(value.iter().rev().map(|&slot| Instr::LocalTake(slot)));
            }
            let _ = lower;
        };
        let start_index = counter.map(|i| Instr::LocalSet(i, Box::new(Instr::I32Const(0))));
        let step_index = counter.map(|i| Instr::LocalSet(i, Box::new(Instr::op2(Op::I32Add, Instr::LocalGet(i), Instr::I32Const(1)))));
        let block = |label: &str, body: Vec<Instr>| Instr::Block { label: label.into(), result: Vec::new(), body };
        let the_loop = |body: Vec<Instr>| Instr::Loop { label: "__next".into(), result: Vec::new(), body };
        let guarded = |cond: Instr, then: Instr| Instr::If {
            label: Some("break".into()),
            result: Vec::new(),
            cond: Box::new(cond),
            then: vec![then],
            otherwise: Vec::new(),
        };

        // What each pass reads of where the walk is, in the elements it is
        // of: read where it is, where it is a constant or a variable that
        // no pass changes, and else held from before the first
        let own: Vec<u32> = value.iter().copied().chain(counter).collect();
        let kept = |code: &Instr| match code {
            Instr::I32Const(_) => true,
            Instr::LocalGet(n) => !own.contains(n) && !pass.iter().any(|instr| changes(instr, code)),
            Instr::GlobalGet(_) => !pass.iter().any(|instr| changes(instr, code)),
            _ => false,
        };

        if let Some(RangeParts { setup, ptr: base, first, last, .. }) = walked {
            let walker = self.named_local(ptr_name, ValType::I32, at);
            let mut then = Vec::new();
            let mut hold = |code: &Instr, then: &mut Vec<Instr>| {
                if kept(code) {
                    return code.clone();
                }
                let local = self.scratch_local(ValType::I32);
                then.push(Instr::LocalSet(local, Box::new(code.clone())));
                Instr::LocalGet(local)
            };
            let (base, end) = (hold(&base, &mut then), hold(&last, &mut then));
            // (an index counts from the start)
            let from = if counter.is_some() { hold(&first, &mut then) } else { first.clone() };
            then.push(Instr::LocalSet(walker, Box::new(first.clone())));
            let mut inner = Vec::new();
            let mut pass = pass;
            if let Some(i) = counter {
                // (the index and the start, summed, are where the walk is)
                let is = |code: &Instr| matches!(code, Instr::LocalGet(n) if *n == i);
                for instr in &mut pass {
                    instr.walk_mut(&mut |code| {
                        if let Instr::Op(Op::I32Add, sum) = code {
                            if let [a, b] = sum.as_slice() {
                                if is(a) && same_code(b, &from) || is(b) && same_code(a, &from) {
                                    *code = Instr::LocalGet(walker);
                                }
                            }
                        }
                    });
                }
                inner.push(Instr::LocalSet(i, Box::new(Instr::op2(Op::I32Sub, Instr::LocalGet(walker), from))));
            }
            let offset = if stride == 1 {
                Instr::LocalGet(walker)
            } else {
                Instr::op2(Op::I32Mul, Instr::LocalGet(walker), Instr::I32Const(stride as i32))
            };
            let place = Instr::op2(Op::I32Add, base, offset);
            let element = if address {
                vec![place]
            } else if value.is_empty() {
                Vec::new()
            } else {
                self.load(elem, place, 0)
            };
            if !value.is_empty() {
                self.set_locals(&value, element, &mut inner);
            }
            inner.push(block("continue", pass));
            let step = Instr::LocalTee(walker, Box::new(Instr::op2(Op::I32Add, Instr::LocalGet(walker), Instr::I32Const(1))));
            inner.push(Instr::BrIf("__next".into(), Box::new(Instr::op2(Op::I32Ne, step, end))));
            then.push(the_loop(inner));
            out.extend(setup);
            out.push(Instr::If {
                label: Some("break".into()),
                result: Vec::new(),
                cond: Box::new(Instr::op2(Op::I32Ne, first, last)),
                then,
                otherwise: Vec::new(),
            });
            return;
        }

        // With an index, which the body cannot assign, the walk is the
        // count loop over it: each element is at the first one's address
        // plus the index times its size.
        if let (Some(i), true) = (counter, stride > 0 && (slice || (len.is_some_and(|n| n > 0) && !terminated))) {
            let parts = match (slice, self.split(&iter, 2)) {
                (true, true) => Some((iter[0].clone(), Some(iter[1].clone()))),
                (true, false) => None,
                (false, _) => Some((iter[0].clone(), None)),
            };
            let (keep_base, keep_count) = match &parts {
                Some((p, n)) => {
                    (kept(p) && n.as_ref().is_none_or(|n| !sets_local_of(std::slice::from_ref(n), p)), n.as_ref().is_none_or(kept))
                }
                None => (false, false),
            };
            let ptr = (!keep_base).then(|| self.named_local(ptr_name.clone(), ValType::I32, at));
            let end = (!keep_count).then(|| self.named_local(end_name.clone(), ValType::I32, at));
            let mut setup: Vec<Instr> = start_index.into_iter().collect();
            let (base, count) = match parts {
                None => {
                    setup.extend(iter);
                    setup.push(Instr::LocalTake(end.unwrap()));
                    setup.push(Instr::LocalTake(ptr.unwrap()));
                    (Instr::LocalGet(ptr.unwrap()), Instr::LocalGet(end.unwrap()))
                }
                Some((p, n)) => {
                    let base = match ptr {
                        Some(ptr) => {
                            setup.push(Instr::LocalSet(ptr, Box::new(p)));
                            Instr::LocalGet(ptr)
                        }
                        None => p,
                    };
                    let count = match (n, end) {
                        (None, _) => Instr::I32Const(len.unwrap_or(0) as i32),
                        (Some(n), Some(end)) => {
                            setup.push(Instr::LocalSet(end, Box::new(n)));
                            Instr::LocalGet(end)
                        }
                        (Some(n), None) => n,
                    };
                    (base, count)
                }
            };
            let offset =
                if stride == 1 { Instr::LocalGet(i) } else { Instr::op2(Op::I32Mul, Instr::LocalGet(i), Instr::I32Const(stride as i32)) };
            let place = Instr::op2(Op::I32Add, base, offset);
            let element = if address {
                vec![place]
            } else if value.is_empty() {
                Vec::new()
            } else {
                self.load(elem, place, 0)
            };
            let mut inner = Vec::new();
            bind(self, element, &mut inner);
            inner.push(block("continue", pass));
            let step = Instr::LocalTee(i, Box::new(Instr::op2(Op::I32Add, Instr::LocalGet(i), Instr::I32Const(1))));
            inner.push(Instr::BrIf("__next".into(), Box::new(Instr::op2(Op::I32LtU, step, count.clone()))));
            let walk = the_loop(inner);
            out.extend(setup);
            // A `*[N]T` with N above 0 has a first pass; a slice's length is tested
            out.push(if slice {
                guarded(count, walk)
            } else if breaks {
                block("break", vec![walk])
            } else {
                walk
            });
            return;
        }

        let ptr = self.named_local(ptr_name, ValType::I32, at);
        let element = if address {
            vec![Instr::LocalGet(ptr)]
        } else if value.is_empty() {
            Vec::new()
        } else {
            self.load(elem, Instr::LocalGet(ptr), 0)
        };
        let step = Instr::op2(Op::I32Add, Instr::LocalGet(ptr), Instr::I32Const(stride as i32));
        out.extend(start_index);
        if slice {
            // The length is tested once, and then the elements left after each pass
            let left = self.named_local(end_name, ValType::I32, at);
            out.extend(iter);
            out.push(Instr::LocalTake(left));
            out.push(Instr::LocalTake(ptr));
            let mut inner = Vec::new();
            bind(self, element, &mut inner);
            inner.push(block("continue", pass));
            inner.push(Instr::LocalSet(ptr, Box::new(step)));
            inner.extend(step_index);
            let rest = Instr::LocalTee(left, Box::new(Instr::op2(Op::I32Sub, Instr::LocalGet(left), Instr::I32Const(1))));
            inner.push(Instr::BrIf("__next".into(), Box::new(rest)));
            out.push(guarded(Instr::LocalGet(left), the_loop(inner)));
            return;
        }
        let first = iter.into_iter().next().unwrap_or(Instr::I32Const(0));
        if terminated {
            // Up to the first zero element, tested before each pass, where
            // the variable is set: each element is loaded once
            let (word, zero) = terminator(stride);
            out.push(Instr::LocalSet(ptr, Box::new(first)));
            let mut inner = Vec::new();
            let mut element = element;
            let tested = match (address, value.len(), element.len()) {
                (false, 1, 1) => Instr::LocalTee(value[0], Box::new(element.pop().unwrap())),
                _ => Instr::Mem(word, 0, vec![Instr::LocalGet(ptr)]),
            };
            inner.push(Instr::BrIf("break".into(), Box::new(Instr::op1(zero, tested))));
            if address {
                bind(self, element, &mut inner);
            }
            inner.push(block("continue", pass));
            inner.push(Instr::LocalSet(ptr, Box::new(step)));
            inner.extend(step_index);
            inner.push(Instr::Br("__next".into()));
            out.push(block("break", vec![the_loop(inner)]));
            return;
        }
        let count = len.unwrap_or(0);
        // A `*[0]T` has no element: the pointer is evaluated, and there is no pass
        if count == 0 {
            out.push(first);
            out.push(Instr::Drop);
            return;
        }
        out.push(Instr::LocalSet(ptr, Box::new(first)));
        let end = self.named_local(end_name, ValType::I32, at);
        let mut inner = Vec::new();
        bind(self, element, &mut inner);
        inner.push(block("continue", pass));
        inner.extend(step_index);
        if stride == 0 {
            // Elements of no bytes are all at one address: the walk counts its passes down
            out.push(Instr::LocalSet(end, Box::new(Instr::I32Const(count as i32))));
            let rest = Instr::LocalTee(end, Box::new(Instr::op2(Op::I32Sub, Instr::LocalGet(end), Instr::I32Const(1))));
            inner.push(Instr::BrIf("__next".into(), Box::new(rest)));
        } else {
            // Any other has a pass, so the walk is tested after each one
            let bytes = count.wrapping_mul(stride);
            out.push(Instr::LocalSet(end, Box::new(Instr::op2(Op::I32Add, Instr::LocalGet(ptr), Instr::I32Const(bytes as i32)))));
            let moved = Instr::LocalTee(ptr, Box::new(step));
            inner.push(Instr::BrIf("__next".into(), Box::new(Instr::op2(Op::I32Ne, moved, Instr::LocalGet(end)))));
        }
        out.push(block("break", vec![the_loop(inner)]));
    }

    /// A literal laid out in memory: its parts that are computed are
    /// stored, and its address is the value. `e`: the literal.
    #[inline(never)]
    pub(super) fn cell(&mut self, data: hir::DataId, stores: &[(Option<u32>, Expr)], e: &Expr) -> Instr {
        let address = self.known.data[data.0 as usize] as i32;
        let types = &self.program.types;
        // (what the elements of an array are, of rows or not)
        let mut elem = match *types.kind(e.ty()) {
            TyKind::Pointer { to, .. } if types.is_array(to) => Some(to),
            TyKind::Many { to, .. } => Some(to),
            _ => None,
        };
        let (array, end) = (elem.is_some(), e.span.end);
        while let Some(TyKind::Array { elem: inner, .. }) = elem.map(|elem| types.kind(elem)) {
            elem = Some(*inner);
        }
        let slices = elem.is_some_and(|elem| self.is_slice(elem));
        let mut body = Vec::new();
        // (each part's address is the cell's, that many bytes on)
        for (offset, value) in stores {
            // (a cell inside this one stores its own parts, and its
            // address is here already)
            let Some(offset) = offset else {
                let mut inner = self.values(value);
                let count = self.types_of(value.ty()).len();
                inner.extend((0..count).map(|_| Instr::Drop));
                if count == 1 {
                    body.extend(inner);
                } else {
                    body.push(Instr::Block { label: String::new(), result: Vec::new(), body: inner });
                }
                continue;
            };
            // (an element that is repeated is written out for each)
            let at = address.wrapping_add(*offset as i32);
            // (a row that is no literal is a value of its own, of several)
            let slice = slices && self.is_slice(value.ty());
            self.written_again(value.span, |lower| match slice {
                true => lower.store_element(value, at, end, &mut body),
                false => lower.store_value(value.ty(), |_| Instr::I32Const(at), 0, value, &mut body),
            });
        }
        if self.slot_at.is_none() && !stores.is_empty() && array {
            self.slot_at = Some(end.saturating_sub(1));
        }
        body.push(Instr::I32Const(address));
        Instr::Seq(1, body)
    }

    /// A slice that is an element of an array literal laid out in memory,
    /// known only when the program runs, stored at `at`: its address and its
    /// length are each stored by themselves, at an address of their own.
    fn store_element(&mut self, value: &Expr, at: i32, end: u32, out: &mut Vec<Instr>) {
        let values = self.values(value);
        if values.len() == 2 && self.split(&values, 2) {
            let places = [at, at.wrapping_add(4)].map(Instr::I32Const);
            out.extend(places.into_iter().zip(values).map(|(at, value)| Instr::store(MemOp::I32Store, 0, at, value)));
        } else {
            // (the address is stored where it is, once the length is out of
            // its way: in one local for all that a function stores)
            let len = self.named_local("__slot_len".into(), ValType::I32, self.slot_at.unwrap_or(end.saturating_sub(1)));
            out.push(Instr::I32Const(at));
            out.extend(values);
            out.extend([Instr::LocalTake(len), Instr::Mem(MemOp::I32Store, 0, Vec::new())]);
            out.push(Instr::store(MemOp::I32Store, 0, Instr::I32Const(at.wrapping_add(4)), Instr::LocalGet(len)));
        }
    }

    /// A value written to the place of type `ty` at `base` plus `offset`
    /// (reference 11.4). `base` gives the address where it is asked for.
    pub(super) fn store_value(&mut self, ty: TyId, base: impl FnOnce(&mut Self) -> Instr, offset: u32, value: &Expr, out: &mut Vec<Instr>) {
        let types = &self.program.types;
        let size = types.size(ty);
        // A number that `to` cut from 64 bits is stored from there
        if let (ExprKind::Convert(Conversion::Convert, inner), Some((bits, _))) = (&value.kind, types.int(ty)) {
            let from_wide = types.int(inner.ty()).is_some_and(|(from, _)| from == 64);
            if from_wide && bits < 64 {
                let op = match bits {
                    8 => MemOp::I64Store8,
                    16 => MemOp::I64Store16,
                    _ => MemOp::I64Store32,
                };
                let value = self.expr(inner).0;
                let base = base(self);
                out.push(Instr::store(op, offset, base, value));
                return;
            }
        }
        let parts = self.parts_up_to(ty, MOST_MOVED + 1);
        // A value that lies in memory as this place holds it is its bytes
        if parts >= 2 && size > 0 {
            if let ExprKind::At { address: from, offset: from_offset, .. } = &value.kind {
                if types.same(value.ty(), ty) {
                    let (from, from_offset) = (&**from, *from_offset);
                    let to = base(self);
                    let from = self.address(from);
                    self.copy_bytes(ty, (to, offset), (from, from_offset), out);
                    return;
                }
            }
            // A literal that is one byte over and over
            let wide = wide_count(size);
            if !(parts <= MOST_MOVED && wide >= parts) {
                if let Some(byte) = crate::sema::hir::literal_byte(&self.program.types, value) {
                    let to = base(self);
                    if parts > MOST_MOVED && !(wide == 1 && (byte == 0 || byte == 255)) {
                        out.push(Instr::Bulk(
                            BulkOp::Fill,
                            vec![address_of(to, offset), Instr::I32Const(byte as i32), Instr::I32Const(size as i32)],
                        ));
                        return;
                    }
                    let accesses = self.wide_accesses(size);
                    let all = 0x0101_0101_0101_0101u64.wrapping_mul(byte as u64);
                    let values = wide_parts(size)
                        .into_iter()
                        .map(|(_, width)| match width {
                            8 => Instr::I64Const(all as i64),
                            4 => Instr::I32Const(all as u32 as i32),
                            2 => Instr::I32Const(all as u16 as i16 as i32),
                            _ => Instr::I32Const(all as u8 as i8 as i32),
                        })
                        .collect();
                    self.store_accesses(&accesses, false, to, offset, values, out);
                    return;
                }
            }
        }
        let accesses = self.accesses(ty);
        let (slice, compound) = (self.is_slice(ty), self.compound(ty));
        let values = if slice || compound { self.values(value) } else { vec![self.expr(value).0] };
        let to = base(self);
        if !slice && !compound {
            match (accesses.first(), values.into_iter().next()) {
                (Some(access), Some(value)) => out.push(Instr::store(access.store, offset, to, value)),
                (_, value) => {
                    self.unused_address(to, out);
                    out.extend(value);
                }
            }
            return;
        }
        self.store_accesses(&accesses, slice, to, offset, values, out);
    }

    /// The bytes of a value of a type, from one place in memory to
    /// another: by loads and stores as wide as they can be, or by one
    /// `memory.copy`, where it has more parts than are moved so.
    pub(super) fn copy_bytes(&mut self, ty: TyId, to: (Instr, u32), from: (Instr, u32), out: &mut Vec<Instr>) {
        let size = self.program.types.size(ty);
        if self.parts_up_to(ty, MOST_MOVED + 1) > MOST_MOVED && wide_count(size) > 1 {
            out.push(Instr::Bulk(BulkOp::Copy, vec![address_of(to.0, to.1), address_of(from.0, from.1), Instr::I32Const(size as i32)]));
            return;
        }
        let wide = self.wide_accesses(size);
        let loaded = self.load_accesses(&wide, false, true, from.0, from.1);
        self.store_accesses(&wide, false, to.0, to.1, loaded, out);
    }

    /// The registers of a value of a type written to its place.
    pub(super) fn store_registers(&mut self, ty: TyId, to: Instr, values: Vec<Instr>, out: &mut Vec<Instr>) {
        let accesses = self.accesses(ty);
        self.store_accesses(&accesses, self.is_slice(ty), to, 0, values, out);
    }

    /// Whether each of the values of an element of a type is all of its
    /// place in memory, with a store of the width of its register.
    pub(super) fn fills_place(&self, ty: TyId) -> bool {
        self.accesses(ty).iter().all(|access| matches!(access.store, MemOp::I32Store | MemOp::I64Store))
    }

    /// The stores of a value of several parts, one for each, as its loads
    /// read them. An assignment reads its whole value before it writes
    /// any of it: where a part after the first reads memory, or may write
    /// it, all the parts go on the stack, each above its address, before
    /// the stores run. A value that arrives on the stack in one piece
    /// waits in locals of the compiler's own.
    fn store_accesses(&mut self, accesses: &[Access], slice: bool, ptr: Instr, base: u32, values: Vec<Instr>, out: &mut Vec<Instr>) {
        let n = accesses.len();
        if n == 0 {
            self.unused_address(ptr, out);
            out.extend(values);
            return;
        }
        let split = values.len() == n && (n == 1 || self.split(&values, n));
        if n == 1 && values.len() == 1 {
            let value = values.into_iter().next().unwrap();
            out.push(Instr::store(accesses[0].store, base + accesses[0].offset, ptr, value));
            return;
        }
        let plain = values.iter().all(is_repeatable);
        let repeat = (is_repeated(&ptr, n) || (slice && is_repeatable(&ptr) && !loads_memory(&ptr) && !(reads_global(&ptr) && !plain)))
            && !sets_local_of(&values, &ptr);
        let (first, rest) = if repeat {
            (ptr.clone(), ptr)
        } else {
            let tmp = self.scratch_local(ValType::I32);
            (Instr::LocalTee(tmp, Box::new(ptr)), Instr::LocalGet(tmp))
        };
        let at = |i: usize| if i == 0 { first.clone() } else { rest.clone() };
        if split {
            if !values.iter().skip(1).any(|v| reads_memory(v) || writes_memory(v)) {
                for (i, value) in values.into_iter().enumerate() {
                    let (op, value) = narrow_store(accesses[i].store, value);
                    out.push(Instr::store(op, base + accesses[i].offset, at(i), value));
                }
                return;
            }
            for (i, value) in values.into_iter().enumerate() {
                out.push(at(i));
                out.push(value);
            }
            for access in accesses.iter().rev() {
                out.push(Instr::Mem(access.store, base + access.offset, Vec::new()));
            }
            return;
        }
        // The first part is stored straight off the stack once the others
        // are out of its way
        let temps: Vec<u32> = accesses[1..].iter().map(|a| self.scratch_local(a.ty)).collect();
        out.push(first);
        out.extend(values);
        out.extend(temps.iter().rev().map(|&t| Instr::LocalTake(t)));
        out.push(Instr::Mem(accesses[0].store, base + accesses[0].offset, Vec::new()));
        for (i, &t) in temps.iter().enumerate() {
            out.push(Instr::store(accesses[i + 1].store, base + accesses[i + 1].offset, rest.clone(), Instr::LocalGet(t)));
        }
    }

    /// An assignment to memory: the locals of its value stand before those
    /// of its target.
    pub(super) fn stores_to(&mut self, target: &Expr, value: &Expr) {
        let (start, mid, end) = (target.span.start, target.span.end, value.span.end);
        if start < mid && mid < end {
            self.stored_to.push((start, mid, end));
        }
    }

    /// `place = value`, `place op= value`: a store to a place in memory.
    pub(super) fn store(&mut self, place: &Expr, value: &Expr, out: &mut Vec<Instr>) {
        let ExprKind::At { address, offset, .. } = &place.kind else { return };
        let ty = place.ty();
        self.stores_to(place, value);
        if reads_stored(value) {
            // The place is read for its new value: its address is computed
            // once, before the value
            let mut base = self.address(address);
            if !is_repeatable(&base) {
                let tmp = self.scratch_local(ValType::I32);
                out.push(Instr::LocalSet(tmp, Box::new(base)));
                base = Instr::LocalGet(tmp);
            }
            let was = self.stored.replace((base.clone(), *offset));
            self.store_value(ty, |_| base, *offset, value, out);
            self.stored = was;
            return;
        }
        self.store_value(ty, |lower| lower.address(address), *offset, value, out);
    }
}

/// Whether a value reads the place it is stored to (`ExprKind::Stored`).
fn reads_stored(e: &Expr) -> bool {
    let mut found = false;
    e.each(&mut |e| found |= matches!(e.kind, ExprKind::Stored));
    found
}

/// A store of 8, 16 or 32 bits takes the low bits itself: where they are
/// the low bits of an `i64`, it is stored from there.
fn narrow_store(op: MemOp, value: Instr) -> (MemOp, Instr) {
    let width = match op {
        MemOp::I32Store8 => 8,
        MemOp::I32Store16 => 16,
        MemOp::I32Store => 32,
        _ => return (op, value),
    };
    let low: i64 = (1i64 << width) - 1;
    let mut inner = &value;
    loop {
        match inner {
            Instr::Op(Op::I32And, operands) if operands.len() == 2 => match &operands[1] {
                Instr::I32Const(mask) if (*mask as u32 as i64) & low == low => inner = &operands[0],
                _ => break,
            },
            Instr::Op(Op::I32Extend8S, operands) if width <= 8 && operands.len() == 1 => inner = &operands[0],
            Instr::Op(Op::I32Extend16S, operands) if width <= 16 && operands.len() == 1 => inner = &operands[0],
            _ => break,
        }
    }
    match inner {
        Instr::Op(Op::I32WrapI64, operands) if operands.len() == 1 => {
            let op = match width {
                8 => MemOp::I64Store8,
                16 => MemOp::I64Store16,
                _ => MemOp::I64Store32,
            };
            (op, operands[0].clone())
        }
        _ => (op, value),
    }
}

/// How the element that ends an array of elements of so many bytes is
/// read, and what is true of it alone: all its bits are zero.
fn terminator(stride: u32) -> (MemOp, Op) {
    match stride {
        1 => (MemOp::I32Load8U, Op::I32Eqz),
        2 => (MemOp::I32Load16U, Op::I32Eqz),
        8 => (MemOp::I64Load, Op::I64Eqz),
        _ => (MemOp::I32Load, Op::I32Eqz),
    }
}
