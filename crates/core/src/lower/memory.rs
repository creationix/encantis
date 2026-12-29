//! Memory as wasm: loads, stores, copies and fills (reference 11.4), and
//! the addresses they take. What lies where is the type's layout
//! (`Types::layout`); nothing here decides a type.

use super::*;
use crate::wasm::{BulkOp, MemOp};

/// The most parts of a value that loads and stores move from one place in
/// memory to another, or store as one byte over and over: from six on, one
/// `memory.copy` or `memory.fill` is smaller and not slower.
const MOST_MOVED: u64 = 5;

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
fn reads_memory(code: &Instr) -> bool {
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
fn sets_local_of(code: &[Instr], address: &Instr) -> bool {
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
fn alters(code: &[Instr], read: &Instr) -> bool {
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
pub(super) fn element_at(ptr: Instr, index: Instr, size: u32) -> Instr {
    match index {
        Instr::I32Const(n) if n >= 0 => {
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

/// The accesses of a value in memory: where each starts, its load, its
/// store and the wasm value it is.
struct Access {
    offset: u32,
    load: MemOp,
    store: MemOp,
    ty: ValType,
}

impl FuncLower<'_> {
    fn is_slice(&self, ty: TyId) -> bool {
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
    pub(super) fn address(&mut self, e: &Expr) -> Instr {
        self.expr(e).0
    }

    /// An address moved by elements (`ExprKind::Move`).
    pub(super) fn moved(&mut self, base: &Expr, index: &Expr, size: u32, back: bool) -> Instr {
        let base = self.address(base);
        let op = if back { Op::I32Sub } else { Op::I32Add };
        // An element a constant picks is so many bytes on
        if let ExprKind::Const(Const::Int(n)) = &index.kind {
            if let Some(n) = num_traits::ToPrimitive::to_u32(n) {
                let bytes = n.wrapping_mul(size);
                return match (bytes, &base) {
                    (0, _) => base,
                    (_, Instr::I32Const(constant)) if !back => Instr::I32Const(constant.wrapping_add(bytes as i32)),
                    _ => Instr::op2(op, base, Instr::I32Const(bytes as i32)),
                };
            }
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
        let address = element_at(ptr, index, size);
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

    /// A literal laid out in memory: its parts that are computed are
    /// stored, and its address is the value.
    pub(super) fn cell(&mut self, data: hir::DataId, stores: &[(u32, Expr)]) -> Instr {
        let address = self.known.data[data.0 as usize] as i32;
        let mut body = Vec::new();
        // (each part's address is the cell's, that many bytes on)
        for (offset, value) in stores {
            // (a cell inside this one stores its own parts, and its
            // address is here already)
            if value.is_inner_cell() {
                let mut inner = self.values(value);
                let count = inner.len();
                inner.extend((0..count).map(|_| Instr::Drop));
                if count == 1 {
                    body.extend(inner);
                } else {
                    body.push(Instr::Block { label: String::new(), result: Vec::new(), body: inner });
                }
                continue;
            }
            self.store_value(value.ty(), |_| Instr::I32Const(address.wrapping_add(*offset as i32)), 0, value, &mut body);
        }
        body.push(Instr::I32Const(address));
        Instr::Seq(1, body)
    }

    /// The byte a literal is made of, where it is constants whose bytes
    /// are all the same one.
    fn literal_byte(&self, value: &Expr) -> Option<u8> {
        let types = &self.program.types;
        let ty = value.ty();
        match &value.kind {
            ExprKind::Tuple { parts, .. } if !self.is_slice(ty) => {
                let mut byte = None;
                for part in parts {
                    let b = self.literal_byte(part)?;
                    if byte.is_some_and(|byte| byte != b) {
                        return None;
                    }
                    byte = Some(b);
                }
                byte
            }
            ExprKind::Repeat(element, n) if *n > 0 => self.literal_byte(element),
            ExprKind::Convert(_, inner) if self.compound(ty) => self.literal_byte(inner),
            ExprKind::Const(c) => {
                let size = types.size(ty);
                if size == 0 {
                    return None;
                }
                match (c, types.kind(ty)) {
                    (Const::Bool(b), TyKind::Bool) => Some(*b as u8),
                    (Const::Float(f), TyKind::F32 | TyKind::F64) => (f.value == 0.0 && f.value.is_sign_positive()).then_some(0),
                    (Const::Int(v), TyKind::Int { .. }) => {
                        let bits = low_bits(v);
                        let bits = if size >= 8 { bits } else { bits & ((1u64 << (size * 8)) - 1) };
                        let byte = bits & 0xff;
                        let all = if size >= 8 { u64::MAX / 255 * byte } else { ((1u64 << (size * 8)) - 1) / 255 * byte };
                        (bits == all).then_some(byte as u8)
                    }
                    _ => None,
                }
            }
            _ => None,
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
                    if parts > MOST_MOVED && wide_count(size) > 1 {
                        out.push(Instr::Bulk(
                            BulkOp::Copy,
                            vec![address_of(to, offset), address_of(from, from_offset), Instr::I32Const(size as i32)],
                        ));
                        return;
                    }
                    let wide = self.wide_accesses(size);
                    let loaded = self.load_accesses(&wide, false, true, from, from_offset);
                    self.store_accesses(&wide, false, to, offset, loaded, out);
                    return;
                }
            }
            // A literal that is one byte over and over
            let wide = wide_count(size);
            if !(parts <= MOST_MOVED && wide >= parts) {
                if let Some(byte) = self.literal_byte(value) {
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

    /// `place = value`, `place op= value`: a store to a place in memory.
    pub(super) fn store(&mut self, place: &Expr, value: &Expr, out: &mut Vec<Instr>) {
        let ExprKind::At { address, offset, .. } = &place.kind else { return };
        let ty = place.ty();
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
