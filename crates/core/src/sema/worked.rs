//! What is worked out from the address of data: `(table as u32) * 2`. The
//! compiler decides where data lies, so it is a constant of a global's
//! value and of a value in `data` (reference 3.3, Addresses in Static
//! Storage), known once the data is laid out: the checker keeps how it is
//! worked out, and the layout works it out (`Worked::number`).

use super::check::Checker;
use super::consts::{self, Const, Float, LitSet};
use super::expr::wrap;
use super::hir::{Builtin, Claim, Conversion, DataId, Expr, ExprKind, Ty};
use super::types::{TyId, TyKind, ValType};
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
                    let register = if matches!(held, Held::Int { bits: 64, .. }) { 64 } else { 32 };
                    let b = if count { BigInt::from(consts::low_bits(&int(&b)) % register) } else { int(&b) };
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

    /// What an operator of a type computes, as `takes` asks it: of a type
    /// parameter, whose numbers another instance has otherwise, what holds
    /// for an integer.
    fn computed_in(ty: &Ty) -> Held {
        match ty {
            Ty::Is(TyId::F32) => Held::F32,
            Ty::Is(TyId::F64) | Ty::Lit(LitSet::Floats(_)) => Held::F64,
            _ => Held::Int { bits: 64, signed: true },
        }
    }

    fn float(self, number: f64) -> Const {
        Const::Float(Float::computed(match self {
            Held::F32 => consts::widen_f32(consts::narrow_f64(number)),
            _ => number,
        }))
    }
}

/// A cast of a number that no code computes, or none has to: to a ranged
/// type it says that the number is below the bound, and to a plain pointer
/// that it is not 0, and the compiler sees whether it is so (reference,
/// Ranged Integers: a wrong promise about a constant is an error in every
/// build).
#[derive(Clone, Debug)]
pub struct Promise {
    pub number: Worked,
    pub claim: Claim,
    /// What is cast and to what, as the error writes them
    pub written: String,
    pub span: Span,
}

impl Promise {
    /// What is said where the number is not what the cast says.
    pub fn refused(&self, number: &Const) -> Option<Diagnostic> {
        let Const::Int(n) = number else { return None };
        let why = match self.claim {
            Claim::Below(below) if n.is_negative() || *n >= BigInt::from(below) => format!("it is {n}, not below {below}"),
            Claim::NotZero if n.is_zero() => "a plain pointer is never 0".to_string(),
            _ => return None,
        };
        Some(Diagnostic::error(self.span, format!("cannot cast {}: {why}", self.written)))
    }
}

impl Expr {
    /// Whether nothing has to run for a value: a constant, the address of
    /// data, and what is computed from them with no load, no call and no
    /// trap, by the rules of `Checker::worked`, which computes it. Here each
    /// part is looked at once, however deep addresses and the lengths
    /// beside them lie in one another. What is left out is taken to run.
    pub(super) fn settled(&self) -> bool {
        let bound = |bound: &Option<Box<Expr>>| bound.as_ref().is_none_or(|bound| bound.number().is_some());
        match &self.kind {
            ExprKind::Data(_) => true,
            // (a `Conversion::Whole` with no number may trap)
            ExprKind::Neg(of) | ExprKind::Complement(of) | ExprKind::Convert(Conversion::Widen | Conversion::Convert, of) => of.settled(),
            ExprKind::Binary(op, a, b) => {
                // (the right side is asked once: for its number, where the
                // operator goes by that, and a number has nothing to run)
                let held = Held::computed_in(&self.ty);
                let right = held.takes(*op, None) && b.settled()
                    || !held.takes(*op, None) && matches!(b.number(), Some(Const::Int(n)) if held.takes(*op, Some(&n)));
                right && a.settled()
            }
            ExprKind::ShrExact(a, b) => a.settled() && b.settled(),
            ExprKind::Builtin(Builtin::Min | Builtin::Max | Builtin::Abs, operands) => operands.iter().all(Expr::settled),
            ExprKind::Move { base, index, .. } => index.number().is_some() && base.settled(),
            ExprKind::Element { of, index, loads: false, .. } => index.number().is_some() && of.settled(),
            ExprKind::Offset { base: of, .. } | ExprKind::Part { of, .. } | ExprKind::View { of, .. } | ExprKind::Repeat(of, ..) => {
                of.settled()
            }
            ExprKind::Range { of, start, end, .. } => of.settled() && bound(start) && bound(end),
            ExprKind::Tuple { parts, .. } => parts.iter().all(Expr::settled),
            // (that it is not below its bound is an error before the
            // program runs; that an address is 0 is seen where it runs, but
            // for one that is worked out, which no test is made for)
            ExprKind::Promised { value, claim: Claim::Below(_), .. } => value.settled(),
            _ => self.number().is_some(),
        }
    }
}

impl<'a> Checker<'a> {
    /// The part that is taken of a tuple or a slice written out, where
    /// nothing has to run for the others. An element of an array is no
    /// constant, also of one that is written out.
    pub(super) fn field_alone<'e>(&self, value: &'e Expr) -> Option<&'e Expr> {
        let ExprKind::Part { of, .. } = &value.kind else { return None };
        let array = matches!(of.ty, Ty::Is(ty) if matches!(self.types().held(ty), TyKind::Array { .. }));
        (!array).then(|| value.part_alone()).flatten()
    }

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
            let address = id.map_or_else(|| Worked::Number(Const::Int(more.into())), |id| Worked::Address(id, more));
            let address = match held {
                Held::Int { signed: true, .. } => Worked::Convert(Box::new(address), held),
                _ => address,
            };
            // (one that is a number is that number here)
            return Some(if id.is_none() { Worked::Number(address.number(&|_| 0)) } else { address });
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
            // (a float has no integer of every type: `Conversion::Whole`)
            ExprKind::Convert(Conversion::Widen | Conversion::Convert, a) => Some(Worked::Convert(of(a)?, held)),
            ExprKind::Promised { value, .. } => self.worked(value),
            ExprKind::Part { .. } => self.worked(self.field_alone(value)?),
            _ => None,
        }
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
