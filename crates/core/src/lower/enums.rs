//! Enums in memory as wasm (reference 2.9, Memory Representation): the tag
//! in the smallest unsigned integer that counts the variants, then the
//! fields of the variant it names, then padding, which nothing writes.
//!
//! A value that holds an enum is loaded and stored part by part, in field
//! order: which parts an enum has is known only by its tag.

use super::memory::{is_repeated, is_simple, reads_memory, sets_local_of, writes_memory, Access};
use super::*;
use crate::wasm::MemOp;

/// An address that the code which loads a value names many times: as it is
/// where it is repeated, else computed once, where it is first named, into
/// a local of the compiler's own.
struct Once {
    first: Option<Instr>,
    rest: Instr,
}

impl Once {
    fn next(&mut self) -> Instr {
        self.first.take().unwrap_or_else(|| self.rest.clone())
    }
}

/// A part of a value as it lies in memory: where, and what is stored there.
#[derive(Clone)]
pub(super) struct StoredPart {
    /// Which of the parts of the value is the first of the enum it is in
    of_enum: Option<usize>,
    offset: u32,
    store: MemOp,
    pub ty: ValType,
    pub value: Instr,
}

/// The test that a tag is variant `index`'s. That of an enum of two
/// variants is tested as a bool.
pub(super) fn tag_is(tag: Instr, index: usize, variants: usize) -> Instr {
    match (variants, index) {
        (2, 0) => Instr::op1(Op::I32Eqz, tag),
        (2, _) => tag,
        _ => Instr::op2(Op::I32Eq, tag, Instr::I32Const(index as i32)),
    }
}

/// Stores parts once all of them are computed: they go on the stack, each
/// above its address, and are stored the last first.
fn store_at_once(parts: Vec<StoredPart>, address: &mut Once, out: &mut Vec<Instr>) {
    let mut stores = Vec::with_capacity(parts.len());
    for part in parts {
        out.push(address.next());
        out.push(part.value);
        stores.push(Instr::Mem(part.store, part.offset, Vec::new()));
    }
    out.extend(stores.into_iter().rev());
}

impl FuncLower<'_> {
    /// The fields of each variant of an enum that has some, with where
    /// each lies in memory from the enum's start.
    fn payloads(&self, ty: TyId) -> Vec<(usize, Vec<(u32, TyId)>)> {
        let types = &self.program.types;
        let tag = types.size(types.tag(ty)).number() as u32;
        let variants = types.variants(ty).unwrap_or_default();
        let with = variants.iter().enumerate().filter_map(|(index, variant)| Some((index, variant.payload?)));
        with.map(|(index, payload)| {
            let mut at = tag;
            let fields = types.fields(payload).unwrap_or_default().iter();
            let placed = fields.map(|field| {
                let here = at;
                at += types.size(field.ty).number() as u32;
                (here, field.ty)
            });
            (index, placed.collect())
        })
        .collect()
    }

    /// The parts of a type in memory that holds an enum: each field or
    /// element, with where it lies. None for an enum, and for what holds none.
    fn members(&self, ty: TyId) -> Option<Vec<(u32, TyId)>> {
        let types = &self.program.types;
        let of = match types.kind(ty) {
            TyKind::Tuple(fields) => fields.iter().map(|field| field.ty).collect(),
            TyKind::Array { len, elem } => vec![*elem; len.number() as usize],
            _ => return None,
        };
        let mut at = 0;
        let placed = of.into_iter().map(|ty| {
            let here = at;
            at += types.size(ty).number() as u32;
            (here, ty)
        });
        Some(placed.collect())
    }

    /// How many times the code that loads or stores a value of the type
    /// names its address: at each enum's tag, and at each scalar of every
    /// variant.
    fn address_uses(&self, ty: TyId) -> usize {
        let types = &self.program.types;
        match types.kind(ty) {
            TyKind::Enum(variants) => {
                1 + variants.iter().filter_map(|variant| variant.payload).map(|payload| self.address_uses(payload)).sum::<usize>()
            }
            TyKind::Tuple(fields) => fields.iter().map(|field| self.address_uses(field.ty)).sum(),
            TyKind::Array { len, elem } => len.number() as usize * self.address_uses(*elem),
            _ => types.count(ty) as usize,
        }
    }

    /// The value of a type that holds an enum, at `ptr` plus `offset`.
    #[inline(never)]
    pub(super) fn load_holding(&mut self, ty: TyId, ptr: Instr, offset: u32) -> Vec<Instr> {
        let mut address = if is_repeated(&ptr, self.address_uses(ty)) {
            Once { first: None, rest: ptr }
        } else {
            let tmp = self.scratch_local(ValType::I32);
            Once { first: Some(Instr::LocalTee(tmp, Box::new(ptr))), rest: Instr::LocalGet(tmp) }
        };
        let mut out = Vec::new();
        self.load_part(ty, &mut address, offset, &mut out);
        out
    }

    #[inline(never)]
    fn load_part(&mut self, ty: TyId, address: &mut Once, offset: u32, out: &mut Vec<Instr>) {
        if self.program.types.variants(ty).is_some() {
            return self.load_enum(ty, address, offset, out);
        }
        match self.members(ty).filter(|_| self.program.types.holds_enum(ty)) {
            Some(members) => members.into_iter().for_each(|(at, ty)| self.load_part(ty, address, offset + at, out)),
            None => out.extend(self.accesses(ty).iter().map(|a| Instr::load(a.load, offset + a.offset, address.next()))),
        }
    }

    /// An enum: its tag's load, then one test for each variant that has
    /// fields, each in the `else` of the one before, whose value is the
    /// slots. A variant with no fields, and a tag no variant has, gives
    /// zeros.
    #[inline(never)]
    fn load_enum(&mut self, ty: TyId, address: &mut Once, offset: u32, out: &mut Vec<Instr>) {
        let types = &self.program.types;
        let tag_op = self.accesses(types.tag(ty))[0].load;
        let tag = Instr::load(tag_op, offset, address.next());
        let slots = types.slots(ty).to_vec();
        if slots.is_empty() {
            return out.push(tag);
        }
        if slots.len() as u64 > MAX_REGISTERS {
            self.wide = Some(ty);
            return out.push(tag);
        }
        let variants = types.variants(ty).map_or(0, |variants| variants.len());
        let kept = self.scratch_local(ValType::I32);
        let zero = |slot: &ValType| constant_of(&crate::sema::consts::zero_of(*slot), *slot);
        let mut tests = Vec::new();
        for (index, fields) in self.payloads(ty) {
            let mut values = Vec::new();
            let mut held = 0;
            for (field, (at, of)) in fields.into_iter().enumerate() {
                let registers = self.program.types.field_slots(ty, index, field);
                held += registers.len();
                let mut loaded = Vec::new();
                self.load_part(of, address, offset + at, &mut loaded);
                self.in_slots(loaded, &registers, &mut values);
            }
            values.extend(slots[held..].iter().map(zero));
            tests.push((tag_is(Instr::LocalGet(kept), index, variants), values));
        }
        out.push(Instr::LocalTee(kept, Box::new(tag)));
        let otherwise = slots.iter().map(zero).collect();
        out.extend(self.test_chain(tests, otherwise, slots));
    }

    /// Writes a value of a type that holds an enum to memory. One that is
    /// written there as variants is stored as the struct of its tags and
    /// its fields. Any other is computed whole, its registers kept, and
    /// then stored part by part, an enum by its tag and one test for each
    /// variant that has fields.
    #[inline(never)]
    pub(super) fn store_holding(
        &mut self,
        ty: TyId,
        base: impl FnOnce(&mut Self) -> Instr,
        offset: u32,
        value: &Expr,
        out: &mut Vec<Instr>,
    ) {
        match self.written_parts(ty, value, offset) {
            Some(parts) => {
                let ptr = base(self);
                self.store_parts(parts, ptr, out);
            }
            None => self.store_whole(ty, base, offset, value, out),
        }
    }

    #[inline(never)]
    fn store_whole(&mut self, ty: TyId, base: impl FnOnce(&mut Self) -> Instr, offset: u32, value: &Expr, out: &mut Vec<Instr>) {
        let code = self.values(value);
        let ptr = base(self);
        self.store_computed(ty, (ptr, offset), code, out);
    }

    /// Writes a value of a type that holds an enum, whose code this is, to
    /// memory.
    #[inline(never)]
    pub(super) fn store_computed(&mut self, ty: TyId, (ptr, offset): (Instr, u32), code: Vec<Instr>, out: &mut Vec<Instr>) {
        let wasm = self.types_of(ty);
        let plain = |i: &Instr| {
            is_simple(i) || matches!(i, Instr::GlobalGet(_)) || matches!(i, Instr::I64Const(_) | Instr::F32Const(_) | Instr::F64Const(_))
        };
        let sets = sets_local_of(&code, &ptr);
        let mut setup = Vec::new();
        let registers = if code.len() == wasm.len() && code.iter().all(plain) {
            code
        } else {
            let temps: Vec<u32> = wasm.iter().map(|&ty| self.scratch_local(ty)).collect();
            setup = code;
            setup.extend(temps.iter().rev().map(|&temp| Instr::LocalTake(temp)));
            temps.into_iter().map(Instr::LocalGet).collect()
        };
        // (the address is computed first)
        let ptr = if is_repeated(&ptr, self.address_uses(ty)) && !sets {
            ptr
        } else {
            let tmp = self.scratch_local(ValType::I32);
            out.push(Instr::LocalSet(tmp, Box::new(ptr)));
            Instr::LocalGet(tmp)
        };
        out.extend(setup);
        self.store_part(ty, &ptr, offset, &registers, out);
    }

    /// Stores the registers of a value of the type, part by part.
    #[inline(never)]
    pub(super) fn store_part(&mut self, ty: TyId, ptr: &Instr, offset: u32, registers: &[Instr], out: &mut Vec<Instr>) {
        if self.program.types.variants(ty).is_some() {
            return self.store_enum(ty, ptr, offset, registers, out);
        }
        let Some(members) = self.members(ty).filter(|_| self.program.types.holds_enum(ty)) else {
            let accesses: Vec<Access> = self.accesses(ty);
            out.extend(
                accesses.iter().zip(registers).map(|(a, value)| Instr::store(a.store, offset + a.offset, ptr.clone(), value.clone())),
            );
            return;
        };
        let mut first = 0;
        for (at, of) in members {
            let count = self.program.types.count(of) as usize;
            self.store_part(of, ptr, offset + at, &registers[first..first + count], out);
            first += count;
        }
    }

    #[inline(never)]
    fn store_enum(&mut self, ty: TyId, ptr: &Instr, offset: u32, registers: &[Instr], out: &mut Vec<Instr>) {
        let types = &self.program.types;
        let tag_op = self.accesses(types.tag(ty))[0].store;
        let variants = types.variants(ty).map_or(0, |variants| variants.len());
        let (tag, slots) = (&registers[0], &registers[1..]);
        out.push(Instr::store(tag_op, offset, ptr.clone(), tag.clone()));
        let mut tests = Vec::new();
        for (index, fields) in self.payloads(ty) {
            let mut stores = Vec::new();
            let mut held = 0;
            for (field, (at, of)) in fields.into_iter().enumerate() {
                let own = self.program.types.field_slots(ty, index, field);
                let count = own.len();
                let held_in = &slots[held..held + count];
                // (as they are where the slots are of the values' own types:
                // an enum in an enum in an enum has most of them so)
                if own.iter().all(|(own, slot)| own == slot) {
                    drop(own);
                    self.store_part(of, ptr, offset + at, held_in, &mut stores);
                } else {
                    let values: Vec<Instr> =
                        held_in.iter().zip(own).map(|(value, (own, slot))| out_of_slot(value.clone(), own, slot)).collect();
                    self.store_part(of, ptr, offset + at, &values, &mut stores);
                }
                held += count;
            }
            tests.push((tag_is(tag.clone(), index, variants), stores));
        }
        out.extend(self.test_chain(tests, Vec::new(), Vec::new()));
    }

    /// The parts of a value that is written as variants, `offset` bytes
    /// from where its first part lies; none for any other value.
    pub(super) fn written_parts(&mut self, ty: TyId, value: &Expr, offset: u32) -> Option<Vec<StoredPart>> {
        if !self.written_out(ty, value) {
            return None;
        }
        self.tried(|this| {
            let mut parts = Vec::new();
            this.fixed_parts(ty, value, offset, &mut parts).then_some(parts)
        })
    }

    /// Whether every enum in a value of the type is a variant written
    /// there, its fields in their order.
    fn written_out(&self, ty: TyId, value: &Expr) -> bool {
        let types = &self.program.types;
        if !types.holds_enum(ty) {
            return true;
        }
        match (&value.kind, types.kind(ty)) {
            (ExprKind::Variant { index, parts, order: None }, TyKind::Enum(variants)) => match variants[*index as usize].payload {
                Some(payload) => {
                    let fields = types.fields(payload).unwrap_or_default();
                    parts.iter().zip(fields).all(|(part, field)| self.written_out(field.ty, part))
                }
                None => true,
            },
            // (by position: given by their names they are a value that is
            // computed whole)
            (ExprKind::Tuple { parts, order: None, literal, .. }, TyKind::Tuple(fields)) => {
                literal.as_ref().is_none_or(|names| names.iter().all(Option::is_none))
                    && parts.iter().zip(fields).all(|(part, field)| self.written_out(field.ty, part))
            }
            _ => false,
        }
    }

    /// The parts of a value that is written as variants (`written_out`).
    /// False where a part of it is not one instruction for each register.
    #[inline(never)]
    fn fixed_parts(&mut self, ty: TyId, value: &Expr, offset: u32, out: &mut Vec<StoredPart>) -> bool {
        if !self.program.types.holds_enum(ty) {
            let accesses = self.accesses(ty);
            let values = self.values(value);
            if values.len() != accesses.len() || (values.len() != 1 && !self.split(&values, accesses.len())) {
                return false;
            }
            let parts = accesses.iter().zip(values);
            out.extend(parts.map(|(a, value)| StoredPart { of_enum: None, offset: offset + a.offset, store: a.store, ty: a.ty, value }));
            return true;
        }
        match &value.kind {
            ExprKind::Variant { index, parts, .. } => {
                let first = out.len();
                let tag = self.accesses(self.program.types.tag(ty))[0].store;
                out.push(StoredPart { of_enum: None, offset, store: tag, ty: ValType::I32, value: Instr::I32Const(*index as i32) });
                let payloads = self.payloads(ty);
                let fields = payloads.iter().find(|(of, _)| of == &(*index as usize)).map_or(&[][..], |(_, fields)| fields);
                let fixed = parts.iter().zip(fields).all(|(part, (at, of))| self.fixed_parts(*of, part, offset + at, out));
                out[first..].iter_mut().for_each(|part| part.of_enum = Some(first));
                fixed
            }
            ExprKind::Tuple { parts, .. } => {
                let members = self.members(ty).unwrap_or_default();
                parts.iter().zip(members).all(|(part, (at, of))| self.fixed_parts(of, part, offset + at, out))
            }
            _ => false,
        }
    }

    /// Stores parts one after another, or, where a part after the first
    /// reads or writes memory, all of them at once. So are those of an enum
    /// where a part of it after its tag leaves (a `break` in it): it is not
    /// left with the tag of one variant and the fields of another.
    pub(super) fn store_parts(&mut self, parts: Vec<StoredPart>, ptr: Instr, out: &mut Vec<Instr>) {
        let repeat = is_repeated(&ptr, parts.len()) && !parts.iter().any(|part| sets_local_of(std::slice::from_ref(&part.value), &ptr));
        let mut address = if repeat {
            Once { first: None, rest: ptr }
        } else {
            let tmp = self.scratch_local(ValType::I32);
            Once { first: Some(Instr::LocalTee(tmp, Box::new(ptr))), rest: Instr::LocalGet(tmp) }
        };
        if parts.iter().skip(1).any(|part| reads_memory(&part.value) || writes_memory(&part.value)) {
            return store_at_once(parts, &mut address, out);
        }
        let leaves = |part: &StoredPart| part.of_enum.filter(|_| part.value.leaves());
        let left: Vec<usize> = parts.iter().filter_map(leaves).collect();
        let mut parts = parts.into_iter().peekable();
        while let Some(part) = parts.next() {
            match part.of_enum {
                Some(first) if left.contains(&first) => {
                    let mut these = vec![part];
                    while let Some(part) = parts.next_if(|part| part.of_enum == Some(first)) {
                        these.push(part);
                    }
                    store_at_once(these, &mut address, out);
                }
                _ => out.push(Instr::store(part.store, part.offset, address.next(), part.value)),
            }
        }
    }
}
