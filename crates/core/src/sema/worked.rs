//! What is worked out from the address of data: `(table as u32) * 2`. The
//! compiler decides where data lies, so it is a constant of a global's
//! value and of a value in `data` (reference 3.3, Addresses in Static
//! Storage), known once the data is laid out: the checker keeps how it is
//! worked out, and the layout works it out (`Worked::number`).

use super::check::Checker;
use super::consts::{self, Const, Float};
use super::expr::wrap;
use super::hir::{Builtin, Claim, Conversion, DataId, Expr, ExprKind, Ty};
use super::types::{TyId, TyKind, ValType};
use super::whole::Whole;
use crate::diag::Diagnostic;
use crate::span::Span;
use crate::syntax::ast::BinOp;
use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive, Zero};

/// A number worked out from addresses of data, by operations that have a
/// result for every one of them.
#[derive(Clone, Debug)]
pub enum Worked {
    Number(Const),
    /// The address of data, and bytes on from it
    Address(DataId, u32),
    Neg(Box<Worked>, Held),
    Complement(Box<Worked>, Held),
    Binary(BinOp, Box<Worked>, Box<Worked>, Held),
    /// `min` where it is set, and `max`
    Pick(bool, Box<Worked>, Box<Worked>),
    Abs(Box<Worked>, Held),
    Convert(Box<Worked>, Held),
    /// A register of an enum's payload, as the bits its slot holds
    Slot(Box<Worked>, ValType, ValType),
}

/// The numbers a result is one of.
#[derive(Clone, Copy, Debug)]
pub enum Held {
    Int { bits: u16, signed: bool },
    F32,
    F64,
}

impl Worked {
    /// The data whose addresses it is worked out from, in the order written.
    pub fn named(&self, out: &mut Vec<DataId>) {
        match self {
            Worked::Number(_) => {}
            Worked::Address(id, _) => out.push(*id),
            Worked::Neg(a, _) | Worked::Complement(a, _) | Worked::Abs(a, _) | Worked::Convert(a, _) | Worked::Slot(a, ..) => a.named(out),
            Worked::Binary(_, a, b, _) | Worked::Pick(_, a, b) => {
                a.named(out);
                b.named(out);
            }
        }
    }

    /// The number in each register that one of `bits` bits is held in.
    pub fn in_registers(self, bits: u16) -> Vec<Worked> {
        if bits <= 64 {
            return vec![self];
        }
        let whole = Held::Int { bits, signed: false };
        let limb = |i: u16| match &self {
            Worked::Number(number) => Worked::Number(Const::Int(consts::limbs_of(&int(number), i.into()).pop().unwrap_or_default().into())),
            run => {
                let by = Worked::Number(Const::Int((64 * (i - 1)).into()));
                let high = Worked::Binary(BinOp::Shr, Box::new(run.clone()), Box::new(by), whole);
                Worked::Convert(Box::new(high), Held::Int { bits: 64, signed: false })
            }
        };
        (1..=bits / 64).map(limb).collect()
    }

    /// The number, `at` being where each data lies.
    pub fn number(&self, at: &dyn Fn(DataId) -> u32) -> Const {
        match self {
            Worked::Number(number) => number.clone(),
            Worked::Address(id, more) => Const::Int(BigInt::from(at(*id).wrapping_add(*more))),
            Worked::Neg(a, held) => match a.number(at) {
                Const::Float(f) => Const::Float(Float::exact(-f.value)),
                other => held.of(-int(&other)),
            },
            Worked::Complement(a, held) => held.of(-int(&a.number(at)) - 1),
            Worked::Binary(op, a, b, held) => match (a.number(at), b.number(at), held) {
                (Const::Float(x), Const::Float(y), Held::F32) => {
                    let (x, y) = (consts::narrow_f64(x.value), consts::narrow_f64(y.value));
                    held.float(consts::widen_f32(match op {
                        BinOp::Add => x + y,
                        BinOp::Sub => x - y,
                        BinOp::Mul => x * y,
                        _ => x / y,
                    }))
                }
                (Const::Float(x), Const::Float(y), _) => held.float(consts::float_op(*op, x.value, y.value).unwrap_or_default()),
                (a, b, _) => {
                    // (a count takes the low bits that its register reads)
                    let count = matches!(op, BinOp::Shl | BinOp::Shr);
                    let register = if let Held::Int { bits, .. } = *held { bits.max(32) } else { 32 };
                    let b = if count { BigInt::from(consts::low_bits(&int(&b)) % u64::from(register)) } else { int(&b) };
                    held.of(consts::int_op(*op, &int(&a), &b).unwrap_or_default())
                }
            },
            Worked::Pick(min, a, b) => match (a.number(at), b.number(at)) {
                (Const::Float(x), Const::Float(y)) => Const::Float(Float::computed(consts::float_min_max(*min, x.value, y.value))),
                (a, b) => Const::Int(if *min { int(&a).min(int(&b)) } else { int(&a).max(int(&b)) }),
            },
            Worked::Abs(a, held) => match a.number(at) {
                Const::Float(f) => Const::Float(Float::exact(f.value.abs())),
                other => held.of(int(&other).abs()),
            },
            Worked::Convert(a, held) => match a.number(at) {
                Const::Float(f) => held.float(f.value),
                other => held.of(int(&other)),
            },
            Worked::Slot(a, own, slot) => consts::in_slot(&a.number(at), *own, *slot),
        }
    }
}

fn int(number: &Const) -> BigInt {
    match number {
        Const::Int(n) => n.clone(),
        Const::Bool(b) => BigInt::from(*b as u8),
        // (what is worked out is worked out for the numbers of a function
        // that is compiled)
        Const::Float(_) | Const::Open(_) => BigInt::zero(),
    }
}

impl Held {
    /// An integer as one of these numbers: cut to the width, or the
    /// nearest float.
    fn of(self, number: BigInt) -> Const {
        match self {
            Held::Int { bits, signed } => Const::Int(wrap(&number, bits, signed)),
            Held::F32 => {
                let near = number.to_i64().map(|n| n as f32).or(number.to_u64().map(|n| n as f32));
                Const::Float(Float::computed(consts::widen_f32(near.unwrap_or_default())))
            }
            Held::F64 => {
                let near = number.to_i64().map(|n| n as f64).or(number.to_u64().map(|n| n as f64));
                Const::Float(Float::computed(near.unwrap_or_default()))
            }
        }
    }

    /// Whether an operator that computes one of these always has a result,
    /// with `by` the constant on its right: a shift is by a constant, and a
    /// division of integers by one that is not 0, nor the -1 that the least
    /// number has no quotient by.
    fn takes(self, op: BinOp, by: Option<&BigInt>) -> bool {
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => true,
            BinOp::Shl | BinOp::Shr => by.is_some(),
            BinOp::Div | BinOp::Rem if !matches!(self, Held::Int { .. }) => true,
            BinOp::Div | BinOp::Rem => by.is_some_and(|n| !n.is_zero() && *n != BigInt::from(-1)),
            _ => false,
        }
    }

    fn float(self, number: f64) -> Const {
        Const::Float(Float::computed(match self {
            Held::F32 => consts::widen_f32(consts::narrow_f64(number)),
            _ => number,
        }))
    }
}

/// A cast to a ranged type of a number that no code computes, or none has
/// to: the cast says that it is below the bound, and the compiler sees
/// whether it is (reference, Ranged Integers: a wrong promise about a
/// constant is an error in every build).
#[derive(Clone, Debug)]
pub struct Promise {
    pub number: Worked,
    pub below: Whole,
    /// What is cast and to what, as the error writes them
    pub written: String,
    pub span: Span,
}

impl Promise {
    /// What is said where the number is not in the range.
    pub fn refused(&self, number: &Const) -> Option<Diagnostic> {
        let (Const::Int(n), written, below) = (number, &self.written, self.below) else { return None };
        let fits = !n.is_negative() && *n < BigInt::from(below);
        (!fits).then(|| Diagnostic::error(self.span, format!("cannot cast {written}: it is {n}, not below {below}")))
    }
}

impl<'a> Checker<'a> {
    /// A number that is worked out from the address of data with the
    /// operators a def takes. None for one that has to run, or that may
    /// have no result: a division by what is no constant, or by the -1
    /// that the least number has no quotient by. (A shift is by a constant
    /// too, as a def's is.)
    pub(super) fn worked(&self, value: &Expr) -> Option<Worked> {
        if let Some(number) = self.constant_value(value) {
            return Some(Worked::Number(number));
        }
        let Ty::Is(ty) = value.ty else { return None };
        let held = self.held_as(ty)?;
        if let Some((id, more)) = self.static_address(value) {
            let address = Worked::Address(id, more);
            return Some(match held {
                Held::Int { signed: true, .. } => Worked::Convert(Box::new(address), held),
                _ => address,
            });
        }
        let of = |e: &Expr| self.worked(e).map(Box::new);
        match &value.kind {
            ExprKind::Neg(a) => Some(Worked::Neg(of(a)?, held)),
            ExprKind::Complement(a) => Some(Worked::Complement(of(a)?, held)),
            ExprKind::ShrExact(a, b) => Some(Worked::Binary(BinOp::Shr, of(a)?, of(b)?, held)),
            ExprKind::Binary(op, a, b) => {
                let (a, b) = (of(a)?, of(b)?);
                let by = match &*b {
                    Worked::Number(Const::Int(n)) => Some(n),
                    _ => None,
                };
                let taken = held.takes(*op, by);
                taken.then_some(Worked::Binary(*op, a, b, held))
            }
            ExprKind::Builtin(builtin @ (Builtin::Min | Builtin::Max), operands) => {
                Some(Worked::Pick(*builtin == Builtin::Min, of(&operands[0])?, of(&operands[1])?))
            }
            ExprKind::Builtin(Builtin::Abs, operands) => Some(Worked::Abs(of(&operands[0])?, held)),
            // (a float has no integer of every type)
            ExprKind::Convert(Conversion::Widen | Conversion::Convert, a) => {
                self.converts(a, held).then(|| of(a).map(|a| Worked::Convert(a, held)))?
            }
            ExprKind::Promised { value, .. } => self.worked(value),
            _ => None,
        }
    }

    /// Whether nothing has to run for a number, by the rules of `worked`,
    /// which it does not compute: each part is looked at once, however
    /// deep addresses and the lengths beside them lie in one another.
    pub(super) fn settled(&self, value: &Expr) -> bool {
        let Ty::Is(ty) = value.ty else { return self.constant_value(value).is_some() };
        let Some(held) = self.held_as(ty) else { return false };
        match &value.kind {
            ExprKind::Neg(a) | ExprKind::Complement(a) => self.settled(a),
            ExprKind::ShrExact(a, b) => self.settled(a) && self.settled(b),
            ExprKind::Binary(op, a, b) => {
                let by = match b.number() {
                    Some(Const::Int(n)) => Some(n),
                    _ => None,
                };
                held.takes(*op, by.as_ref()) && self.settled(a) && self.settled(b)
            }
            ExprKind::Builtin(Builtin::Min | Builtin::Max | Builtin::Abs, operands) => operands.iter().all(|e| self.settled(e)),
            ExprKind::Convert(Conversion::Widen | Conversion::Convert, a) => self.converts(a, held) && self.settled(a),
            ExprKind::Promised { value, claim, .. } => match claim {
                // (one that is not below its bound is an error before the
                // program runs)
                Claim::Below(_) => self.settled(value),
                // (that one is 0 is seen where it runs, in a test build)
                Claim::NotZero => matches!(self.constant_value(value), Some(Const::Int(n)) if !n.is_zero()),
                _ => false,
            },
            _ => self.constant_value(value).is_some() || self.static_address(value).is_some(),
        }
    }

    /// Whether a number is another type's with no trap: a float has no
    /// integer of every type.
    fn converts(&self, from: &Expr, to: Held) -> bool {
        let Ty::Is(from) = from.ty else { return false };
        self.held_as(from).is_some_and(|from| !matches!((from, to), (Held::F32 | Held::F64, Held::Int { .. })))
    }

    /// The numbers a register of a type holds: an address is one of 32 bits.
    fn held_as(&self, ty: TyId) -> Option<Held> {
        match self.types().kind(ty) {
            TyKind::F32 => Some(Held::F32),
            TyKind::F64 => Some(Held::F64),
            TyKind::Bool => Some(Held::Int { bits: 32, signed: false }),
            _ if self.types().is_address(self.types().there(ty)) => Some(Held::Int { bits: 32, signed: false }),
            _ => self.types().int(ty).map(|(bits, signed)| Held::Int { bits, signed }),
        }
    }
}
