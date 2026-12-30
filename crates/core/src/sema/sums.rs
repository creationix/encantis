//! A number as a sum: values with constant factors and one constant, in
//! the 32-bit arithmetic of wasm, which wraps (reference, Ranged Integers:
//! Two values). `n - 1 - 1` and `n + 1 - 3` are one sum, `n` less 2.
//!
//! A value is what a register holds (`sema/flow.rs` numbers them), or what
//! is read from a place in memory as memory is then: a store or a call
//! makes memory another, so what is read after it is another value. A sum
//! of more than one value has a number of its own, by which facts know it;
//! a sum that is one value is that value. So a variable that a `let` gives
//! a sum holds that sum, and what is known of either is known of both.
//!
//! Two sums of the same values and constant are equal whatever the values
//! are, wrapped or not. That one is less than another is never told from
//! the sums alone: `sema/proof.rs` has those rules.

use std::collections::HashMap;

use num_traits::ToPrimitive;

use super::check::Checker;
use super::consts::Const;
use super::flow::Value;
use super::hir::{Conversion, DataId, Expr, ExprKind, Ty};
use super::types::{TyId, TyKind};
use crate::syntax::ast::BinOp;

/// The most values a sum is of. A variable given a sum of others given
/// sums could otherwise read ever more of them.
const MOST_VALUES: usize = 8;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Sum {
    /// Each value with its factor, which is not 0: by the value's number
    terms: Vec<(Value, u32)>,
    constant: u32,
}

impl Sum {
    pub fn number(n: u32) -> Sum {
        Sum { terms: Vec::new(), constant: n }
    }

    pub fn value(value: Value) -> Sum {
        Sum { terms: vec![(value, 1)], constant: 0 }
    }

    /// The number it is, where it has no values.
    pub fn as_number(&self) -> Option<u32> {
        self.terms.is_empty().then_some(self.constant)
    }

    /// The one value it is, where it is that.
    fn as_value(&self) -> Option<Value> {
        match self.terms[..] {
            [(value, 1)] if self.constant == 0 => Some(value),
            _ => None,
        }
    }

    /// Its values.
    pub fn values(&self) -> impl Iterator<Item = Value> + '_ {
        self.terms.iter().map(|&(value, _)| value)
    }

    /// The sum with one value in the place of another.
    pub fn replaced(&self, value: Value, with: Value) -> Option<Sum> {
        match self.terms.iter().find(|(held, _)| *held == value) {
            Some(&(_, factor)) => self.add(&Sum::value(with), factor)?.add(&Sum::value(value), factor.wrapping_neg()),
            None => Some(self.clone()),
        }
    }

    /// `self + other * factor`. None where it is of too many values.
    pub fn add(&self, other: &Sum, factor: u32) -> Option<Sum> {
        let mut terms = Vec::with_capacity(self.terms.len() + other.terms.len());
        let (mut a, mut b) = (self.terms.iter().peekable(), other.terms.iter().peekable());
        loop {
            let next = match (a.peek(), b.peek()) {
                (Some(&&(x, n)), Some(&&(y, m))) if x == y => {
                    a.next();
                    b.next();
                    (x, n.wrapping_add(m.wrapping_mul(factor)))
                }
                (Some(&&(x, n)), Some(&&(y, _))) if x < y => {
                    a.next();
                    (x, n)
                }
                (Some(&&(x, n)), None) => {
                    a.next();
                    (x, n)
                }
                (_, Some(&&(y, m))) => {
                    b.next();
                    (y, m.wrapping_mul(factor))
                }
                (None, None) => break,
            };
            if next.1 != 0 {
                terms.push(next);
            }
        }
        (terms.len() <= MOST_VALUES).then(|| Sum { terms, constant: self.constant.wrapping_add(other.constant.wrapping_mul(factor)) })
    }

    /// Its values without its constant, and the constant as what it adds
    /// (`Ok`) or takes away (`Err`), where it has both: a constant of the
    /// upper half of the numbers is one taken away.
    pub fn moved(&self) -> Option<(Sum, Result<u32, u32>)> {
        if self.terms.is_empty() || self.constant == 0 {
            return None;
        }
        let values = Sum { terms: self.terms.clone(), constant: 0 };
        let by = if self.constant < 1 << 31 { Ok(self.constant) } else { Err(self.constant.wrapping_neg()) };
        Some((values, by))
    }
}

/// A place in memory that a value is read from, as memory is then.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Read {
    /// The address, as a sum's number or a number
    address: Result<Value, u32>,
    /// What is read there: a type says how many bytes
    ty: TyId,
    memory: Value,
}

/// The sums of a function, and what its values are by their types.
#[derive(Default)]
pub struct Sums {
    /// The number of each sum of more than one value
    ids: HashMap<Sum, Value>,
    of: HashMap<Value, Sum>,
    reads: HashMap<Read, Value>,
    read_of: HashMap<Value, Read>,
    data: HashMap<DataId, Value>,
    /// The number of each pair of sums that a comparison was of
    pairs: HashMap<(Value, Value), u32>,
    /// What a value is at most whatever path was taken: by the range that
    /// the type of the place it is read from writes (`u32#8`). The width
    /// of a narrow type is none: it bounds a read of the place where the
    /// read is asked of (`Side::typed`), and not a variable that is given
    /// the value
    typed: HashMap<Value, u64>,
}

impl Sums {
    /// The number of a pair of sums, low then high: none where no
    /// comparison was of it.
    pub fn pair(&self, low: Value, high: Value) -> Option<u32> {
        self.pairs.get(&(low, high)).copied()
    }

    pub fn pair_made(&mut self, low: Value, high: Value) -> u32 {
        let next = self.pairs.len() as u32;
        *self.pairs.entry((low, high)).or_insert(next)
    }

    /// The number of a sum that has values, where it has one: a sum of
    /// more than one value that nothing has asked of has none.
    pub fn id(&self, sum: &Sum) -> Option<Value> {
        match sum.as_value() {
            Some(value) => Some(value),
            None => self.ids.get(sum).copied(),
        }
    }

    /// Where a value was read from memory, as a sum's number or a number,
    /// and what memory was then: none for a value that was not read from
    /// memory.
    pub fn read_from(&self, value: Value) -> Option<(Result<Value, u32>, Value)> {
        self.read_of.get(&value).map(|read| (read.address, read.memory))
    }

    /// What was read as a value was, at another address or when memory
    /// was another.
    pub fn read_as(&self, value: Value, address: Result<Value, u32>, memory: Value) -> Option<Value> {
        let read = self.read_of.get(&value)?;
        self.reads.get(&Read { address, ty: read.ty, memory }).copied()
    }

    pub fn typed(&self, value: Value) -> Option<u64> {
        self.typed.get(&value).copied()
    }

    /// A value is at most `most` on every path that has it.
    pub fn typed_most(&mut self, value: Value, most: u64) {
        let known = self.typed.entry(value).or_insert(most);
        *known = (*known).min(most);
    }
}

/// One side of a question about two numbers.
#[derive(Clone, Debug)]
pub struct Side {
    /// The number it is, where it is one
    pub number: Option<u64>,
    pub sum: Sum,
    /// The number of the sum: none for a number
    pub id: Option<Value>,
    /// What it is at most by the type it has where it is read
    pub typed: Option<u64>,
}

impl Side {
    pub fn of_number(n: u64) -> Side {
        Side { number: Some(n), sum: Sum::number(n as u32), id: None, typed: None }
    }
}

impl<'a> Checker<'a> {
    /// Whether a value of the type is one register of at most 32 bits
    /// that a sum can be of: an unsigned number, or an address.
    fn word(&self, ty: TyId) -> bool {
        match self.types().int(ty) {
            Some((bits, signed)) => bits <= 32 && !signed,
            None => self.types().is_address(ty),
        }
    }

    /// The number of a sum that has values, made where it has none yet.
    pub(super) fn sum_id(&mut self, sum: &Sum) -> Value {
        if let Some(id) = self.sums.id(sum) {
            return id;
        }
        let id = self.make();
        self.sums.ids.insert(sum.clone(), id);
        self.sums.of.insert(id, sum.clone());
        id
    }

    /// The sum a value is: a number as the sum of its values, or itself.
    pub(super) fn value_sum(&self, value: Value) -> Sum {
        self.sums.of.get(&value).cloned().unwrap_or_else(|| Sum::value(value))
    }

    /// The type a register that is read was declared with.
    fn declared(&self, read: &Expr) -> Option<TyId> {
        match &read.kind {
            ExprKind::Local(local) => Some(self.locals[local.0 as usize].ty),
            ExprKind::Part { of, index } => match self.types().kind(self.declared(of)?) {
                TyKind::Tuple(fields) => fields.get(*index as usize).map(|field| field.ty),
                TyKind::Array { elem, .. } => Some(*elem),
                TyKind::Slice { .. } if *index == 1 => Some(TyId::U32),
                _ => None,
            },
            _ => None,
        }
    }

    /// What a type says a value of it is at most: its range, or all that
    /// a type narrower than 32 bits holds.
    pub(super) fn most_of_type(&self, ty: TyId) -> Option<u64> {
        let width = self.width(ty)?;
        match self.types().bound(ty) {
            Some(bound) => Some(bound - 1),
            None => (width < 1 << 32).then(|| width as u64 - 1),
        }
    }

    /// The most a value of an unsigned type is by the range the type
    /// writes: none for a plain type, however narrow.
    pub(super) fn most_written(&self, ty: TyId) -> Option<u64> {
        self.width(ty)?;
        self.types().bound(ty).map(|bound| bound - 1)
    }

    /// The value a register holds that an expression reads, where it reads
    /// one: a variable, or a part of one held in registers.
    pub(super) fn value_read(&mut self, read: &Expr) -> Option<Value> {
        let (local, index) = self.register_read(read)?;
        let register = self.register(local, index);
        let value = self.state.as_ref()?.facts.value(register);
        // (every value the register holds is one of its declared type)
        if let Some(most) = self.declared(read).and_then(|ty| self.most_written(ty)) {
            self.sums.typed_most(value, most);
        }
        Some(value)
    }

    /// The sum an expression is, where it is one: what `+`, `-` and a
    /// product with a constant make of values and numbers, computed in 32
    /// bits. Computed where the expression has just been: its values are
    /// those the registers and memory hold there.
    pub(super) fn sum(&mut self, e: &Expr) -> Option<Sum> {
        let Ty::Is(ty) = e.ty else { return None };
        // (a number that is known is that number, of whatever type: one
        // that something runs for, the length of a receiver that is
        // computed, is a value of which nothing is known)
        match (e.known(), &e.kind) {
            (Some((Const::Int(n), true)), _) => return n.to_u32().map(Sum::number),
            (Some(_), ExprKind::After(..)) => return None,
            (Some(_), ExprKind::Known { of, .. }) => return self.sum(of),
            _ => {}
        }
        if !self.word(ty) {
            return None;
        }
        if let Some(value) = self.value_read(e) {
            return Some(self.value_sum(value));
        }
        let base = self.types().base(ty);
        match &e.kind {
            // (a narrower unsigned number is the same number in 32 bits)
            ExprKind::Convert(Conversion::Widen, inner) => self.sum(inner),
            ExprKind::Promised { value, .. } => self.sum(value),
            ExprKind::Binary(op @ (BinOp::Add | BinOp::Sub), a, b) if base == TyId::U32 => {
                let (a, b) = (self.sum(a)?, self.sum(b)?);
                a.add(&b, if *op == BinOp::Add { 1 } else { u32::MAX })
            }
            ExprKind::Binary(BinOp::Mul, a, b) if base == TyId::U32 => {
                let (a, b) = (self.sum(a)?, self.sum(b)?);
                match (a.as_number(), b.as_number()) {
                    (_, Some(by)) => Sum::default().add(&a, by),
                    (Some(by), _) => Sum::default().add(&b, by),
                    _ => None,
                }
            }
            ExprKind::At { address, offset, .. } => {
                let address = self.sum(address)?.add(&Sum::number(*offset), 1)?;
                let address = match address.as_number() {
                    Some(n) => Err(n),
                    None => Ok(self.sum_id(&address)),
                };
                let memory = self.state.as_ref()?.facts.memory();
                let read = Read { address, ty: base, memory };
                let value = match self.sums.reads.get(&read) {
                    Some(&value) => value,
                    None => {
                        let value = self.make();
                        self.sums.read_of.insert(value, read.clone());
                        self.sums.reads.insert(read, value);
                        value
                    }
                };
                // (memory is typed, so a range in it holds)
                if let Some(most) = self.most_written(ty) {
                    self.sums.typed_most(value, most);
                }
                Some(Sum::value(value))
            }
            ExprKind::Offset { base, offset } => self.sum(base)?.add(&Sum::number(*offset), 1),
            ExprKind::Move { base, index, size, back, .. } => {
                let (base, index) = (self.sum(base)?, self.sum(index)?);
                base.add(&index, if *back { size.wrapping_neg() } else { *size })
            }
            ExprKind::Data(data) => {
                let value = match self.sums.data.get(data) {
                    Some(&value) => value,
                    None => {
                        let value = self.make();
                        self.sums.data.insert(*data, value);
                        value
                    }
                };
                Some(Sum::value(value))
            }
            // (the length of a range)
            ExprKind::Part { of, index: 1 } if matches!(of.kind, ExprKind::Range { .. }) => self.length_sum(of),
            _ => None,
        }
    }

    /// The sum that the length of a slice is. The slice is looked at where
    /// it stands: no copy of it is made to ask, so a range of a range of a
    /// range costs its depth, and not its size at every level.
    pub(super) fn length_sum(&mut self, slice: &Expr) -> Option<Sum> {
        let span = slice.span;
        match &slice.kind {
            // (data that is a slice: its address and its length)
            ExprKind::Tuple { parts, literal: None, .. } => parts.get(1).and_then(|len| self.sum(len)),
            // The length of a range is its end less its start, which it
            // is proven to be at most
            ExprKind::Range { of, start, end, len, .. } => {
                let end = match (end, len) {
                    (Some(end), _) => self.sum(end)?,
                    (None, Some(len)) => Sum::number(*len),
                    (None, None) => self.length_sum(of)?,
                };
                match start {
                    Some(start) => end.add(&self.sum(start)?, u32::MAX),
                    None => Some(end),
                }
            }
            // (a slice in memory: its length lies after its address)
            ExprKind::At { address, offset, element } => {
                let len = Expr {
                    kind: ExprKind::At { address: address.clone(), offset: offset + 4, element: *element },
                    ty: Ty::Is(TyId::U32),
                    span,
                };
                self.sum(&len)
            }
            // (a variable or a part of one: its second register)
            _ if self.register_read(slice).is_some() => {
                let len = Expr { kind: ExprKind::Part { of: Box::new(slice.clone()), index: 1 }, ty: Ty::Is(TyId::U32), span };
                self.sum(&len)
            }
            _ => None,
        }
    }

    /// An expression as one side of a question about two numbers: none
    /// for what is no unsigned number. What is no sum is a value of its
    /// own, of which its type says the most.
    pub(super) fn side(&mut self, e: &Expr) -> Option<Side> {
        let ty = match &e.ty {
            Ty::Lit(set) => {
                return match set.single() {
                    Some(Const::Int(n)) => n.to_u64().map(Side::of_number),
                    _ => None,
                };
            }
            Ty::Is(ty) => *ty,
        };
        // (a number that is known is that number, of whatever type)
        if let Some(Const::Int(n)) = e.number() {
            return n.to_u64().map(Side::of_number);
        }
        let width = self.width(ty)?;
        let sum = match self.sum(e) {
            Some(sum) => sum,
            // (a number of 64 bits is a value, and no sum is made of it)
            None => match self.value_read(e).filter(|_| width > 1 << 32) {
                Some(value) => Sum::value(value),
                None => Sum::value(self.make()),
            },
        };
        if let Some(n) = sum.as_number() {
            return Some(Side::of_number(n as u64));
        }
        let id = self.sum_id(&sum);
        Some(Side { number: None, sum, id: Some(id), typed: self.most_of_type(ty) })
    }

    /// A sum as a side, with the number it has: none where nothing has
    /// asked of it.
    pub(super) fn side_of(&self, sum: Sum) -> Side {
        match sum.as_number() {
            Some(n) => Side::of_number(n as u64),
            None => Side { number: None, id: self.sums.id(&sum), sum, typed: None },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sum_is_its_values_and_one_constant() {
        let (n, m) = (Sum::value(7), Sum::value(9));
        let one = Sum::number(1);
        // n - 1 - 1 and n + 1 - 3
        let a = n.add(&one, u32::MAX).unwrap().add(&one, u32::MAX).unwrap();
        let b = n.add(&one, 1).unwrap().add(&Sum::number(3), u32::MAX).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.moved(), Some((n.clone(), Err(2))));
        assert_eq!(n.add(&Sum::number(4), 1).unwrap().moved(), Some((n.clone(), Ok(4))));
        assert_eq!(n.moved(), None);
        // n - m - 1 is n - m less 1
        let difference = n.add(&m, u32::MAX).unwrap();
        assert_eq!(difference.add(&one, u32::MAX).unwrap().moved(), Some((difference.clone(), Err(1))));
        // at + n - at is n
        assert_eq!(n.add(&m, 1).unwrap().add(&n, u32::MAX).unwrap(), m);
        assert_eq!(n.add(&n, u32::MAX).unwrap().as_number(), Some(0));
        // A product with a constant
        let twice = Sum::default().add(&n.add(&one, 1).unwrap(), 2).unwrap();
        assert_eq!(twice, n.add(&n, 1).unwrap().add(&Sum::number(2), 1).unwrap());
    }

    #[test]
    fn a_sum_is_of_few_values() {
        let mut sum = Sum::default();
        for value in 0..MOST_VALUES as u32 {
            sum = sum.add(&Sum::value(value), 1).unwrap();
        }
        assert_eq!(sum.add(&Sum::value(99), 1), None);
        assert!(sum.add(&Sum::value(3), 1).is_some());
    }
}
