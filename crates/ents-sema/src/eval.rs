//! The one evaluator of compile-time values (docs/compiler-design.md, 5.4).
//!
//! An expression of constants with no type of its own is computed in the
//! type it meets, step by step, wrapping as values of that type do. An
//! expression with types (a global's initializer, `5:u8 + 3`) is computed in
//! the types the check gave it. A chain of operators is as long as the
//! source makes it, so the walk keeps its own stack.

use num_bigint::BigInt;
use num_traits::{ToPrimitive, Zero};

use crate::check::{BodyTypes, Coerce};
use crate::env::{ModuleEnv, Ref};
use crate::hir::*;
use crate::konst::{self, Const, FloatConst};
use crate::ty::{Conversion, FloatTy, IntTy, TypeData, TypeId, Types};

/// Why an expression has no value at compile time
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvalError {
    /// It is no constant: it reads a variable, calls a function, ...
    NotConstant,
    /// It is a constant, and computing it fails: the message says why
    Message(String),
}

pub struct EvalCtx<'a> {
    pub items: &'a ModuleItems,
    pub env: &'a ModuleEnv,
    pub types: &'a Types,
}

#[derive(Clone, Copy)]
enum Mode {
    /// Every node is a constant with no type, computed in this type
    In(TypeId),
    /// Each node is computed in its own type
    Typed,
}

enum Work<'a> {
    Eval { body: &'a Body, bt: &'a BodyTypes, e: ExprId, mode: Mode },
    Apply { body: &'a Body, bt: &'a BodyTypes, e: ExprId, mode: Mode },
    /// The value on top of the stack meets a type
    Coerce { to: TypeId },
}

/// The largest constant: a step past it is an error, not a number the
/// compiler spends its memory on
pub const MAX_BITS: u64 = 4096;

/// The value of an untyped constant expression computed in `ty`
pub fn eval_in(ctx: &EvalCtx, body: &Body, bt: &BodyTypes, e: ExprId, ty: TypeId) -> Result<Const, EvalError> {
    run(ctx, Work::Eval { body, bt, e, mode: Mode::In(ty) })
}

/// The value of a checked expression, in the type the check gave it (after
/// the conversion it meets, if any)
pub fn eval_typed(ctx: &EvalCtx, body: &Body, bt: &BodyTypes, e: ExprId) -> Result<Const, EvalError> {
    run(ctx, Work::Eval { body, bt, e, mode: Mode::Typed })
}

fn run<'a>(ctx: &EvalCtx<'a>, start: Work<'a>) -> Result<Const, EvalError> {
    let mut work = vec![start];
    let mut values: Vec<Const> = Vec::new();
    while let Some(w) = work.pop() {
        match w {
            Work::Eval { body, bt, e, mode } => {
                if let Mode::Typed = mode {
                    // A node whose value the check fixed, or that meets a type
                    match bt.coerce.get(e.index()) {
                        Some(Coerce::Settle(_, v)) => {
                            values.push(v.clone());
                            continue;
                        }
                        Some(Coerce::Convert(_, to)) => {
                            work.push(Work::Coerce { to: *to });
                        }
                        _ => {}
                    }
                }
                match body.expr(e) {
                    Expr::Int(v) => values.push(in_mode_int(ctx, v, mode)?),
                    Expr::Float(f) => values.push(in_mode_float(ctx, f, mode)?),
                    Expr::Bool(b) => values.push(Const::Bool(*b)),
                    Expr::Codepoints(cps) if cps.len() == 1 => values.push(in_mode_int(ctx, &BigInt::from(cps[0]), mode)?),
                    Expr::Paren(x) => work.push(Work::Eval { body, bt, e: *x, mode }),
                    Expr::Annot { expr, .. } => work.push(Work::Eval { body, bt, e: *expr, mode }),
                    Expr::Unary { op: UnaryOp::Neg | UnaryOp::Complement | UnaryOp::Not, expr } => {
                        work.push(Work::Apply { body, bt, e, mode });
                        work.push(Work::Eval { body, bt, e: *expr, mode });
                    }
                    Expr::Cast { expr, .. } => {
                        if let Mode::In(_) = mode {
                            return Err(EvalError::NotConstant);
                        }
                        work.push(Work::Apply { body, bt, e, mode });
                        work.push(Work::Eval { body, bt, e: *expr, mode });
                    }
                    Expr::Binary { op, lhs, rhs } if *op != BinOp::Coalesce => {
                        work.push(Work::Apply { body, bt, e, mode });
                        work.push(Work::Eval { body, bt, e: *rhs, mode });
                        work.push(Work::Eval { body, bt, e: *lhs, mode });
                    }
                    Expr::Name(_) => match bt.refs.get(e.index()).copied().flatten() {
                        Some(Ref::Def(d)) => {
                            let item = &ctx.items.defs[d.index()];
                            let Some(dv) = ctx.env.defs[d.index()].as_ref() else { return Err(EvalError::NotConstant) };
                            let Some(Root::Expr(root)) = item.value.root else { return Err(EvalError::NotConstant) };
                            match mode {
                                Mode::In(_) => work.push(Work::Eval { body: &item.value, bt: &dv.types, e: root, mode }),
                                Mode::Typed => match &dv.value {
                                    Some(v) => values.push(v.clone()),
                                    None => return Err(EvalError::NotConstant),
                                },
                            }
                        }
                        _ => return Err(EvalError::NotConstant),
                    },
                    _ => return Err(EvalError::NotConstant),
                }
            }
            Work::Apply { body, bt, e, mode } => {
                let result = match body.expr(e) {
                    Expr::Unary { op, expr } => {
                        let v = values.pop().ok_or(EvalError::NotConstant)?;
                        let ty = match mode {
                            Mode::In(t) => t,
                            Mode::Typed => after(bt, *expr),
                        };
                        unary(ctx.types, *op, v, ty)?
                    }
                    Expr::Binary { op, lhs, rhs } => {
                        let r = values.pop().ok_or(EvalError::NotConstant)?;
                        let l = values.pop().ok_or(EvalError::NotConstant)?;
                        let (lt, rt) = match mode {
                            Mode::In(t) => (t, t),
                            Mode::Typed => (after(bt, *lhs), after(bt, *rhs)),
                        };
                        binary(ctx.types, *op, l, r, lt, rt)?
                    }
                    Expr::Cast { expr, .. } => {
                        let v = values.pop().ok_or(EvalError::NotConstant)?;
                        cast(ctx.types, v, after(bt, *expr), bt.exprs[e.index()])?
                    }
                    _ => return Err(EvalError::NotConstant),
                };
                values.push(result);
            }
            Work::Coerce { to } => {
                let v = values.pop().ok_or(EvalError::NotConstant)?;
                values.push(convert(ctx.types, v, to)?);
            }
        }
    }
    values.pop().ok_or(EvalError::NotConstant)
}

/// The type of an expression's value once it has met what it meets
pub fn after(bt: &BodyTypes, e: ExprId) -> TypeId {
    match bt.coerce.get(e.index()) {
        Some(Coerce::Settle(t, _)) | Some(Coerce::Convert(_, t)) => *t,
        _ => bt.exprs[e.index()],
    }
}

fn in_mode_int(ctx: &EvalCtx, v: &BigInt, mode: Mode) -> Result<Const, EvalError> {
    match mode {
        Mode::In(t) => Ok(int_in(ctx.types, v, t)),
        Mode::Typed => Ok(Const::Int(v.clone())),
    }
}

fn in_mode_float(ctx: &EvalCtx, f: &FloatConst, mode: Mode) -> Result<Const, EvalError> {
    match mode {
        Mode::In(t) => match ctx.types.as_float(t) {
            Some(ft) => Ok(Const::Float(FloatConst::from_f64(f.in_type(ft)))),
            None => Err(EvalError::Message(format!("cannot assign float({}) to {}", f.display(), ctx.types.display(t)))),
        },
        Mode::Typed => Ok(Const::Float(f.clone())),
    }
}

/// An integer as a value of a type: wrapped to an integer type, the nearest
/// value of a float type
pub fn int_in(types: &Types, v: &BigInt, ty: TypeId) -> Const {
    match types.get(ty) {
        TypeData::Int(i) => Const::Int(konst::wrap(v, *i)),
        TypeData::Float(f) => Const::Float(FloatConst::from_f64(round(konst::int_to_f64(v), *f))),
        _ => Const::Int(v.clone()),
    }
}

fn round(v: f64, ty: FloatTy) -> f64 {
    match ty {
        FloatTy::F32 => v as f32 as f64,
        FloatTy::F64 => v,
    }
}

fn too_large(v: &BigInt) -> Result<(), EvalError> {
    if v.bits() > MAX_BITS {
        Err(EvalError::Message(format!("this constant is too large: more than {MAX_BITS} bits")))
    } else {
        Ok(())
    }
}

/// The exact value of an operator on two integers with no type, as the
/// check computes it; `None` where it has none (a rotation, which needs a
/// width)
pub fn exact_binary(op: BinOp, a: &BigInt, b: &BigInt) -> Result<Option<BigInt>, String> {
    let v = match op {
        BinOp::Add | BinOp::SatAdd => a + b,
        BinOp::Sub | BinOp::SatSub => a - b,
        BinOp::Mul | BinOp::SatMul => a * b,
        BinOp::Div | BinOp::Rem => {
            if b.is_zero() {
                return Err("division by zero".to_string());
            }
            if op == BinOp::Div {
                a / b
            } else {
                a % b
            }
        }
        BinOp::And => a & b,
        BinOp::Or => a | b,
        BinOp::Xor => a ^ b,
        BinOp::Shl | BinOp::Shr => {
            let Some(n) = b.to_i64().filter(|n| (0..=MAX_BITS as i64).contains(n)) else {
                return Err(format!("a constant shifted by {b} is out of range"));
            };
            if op == BinOp::Shl {
                a << (n as u64)
            } else {
                a >> (n as u64)
            }
        }
        _ => return Ok(None),
    };
    if v.bits() > MAX_BITS {
        return Err(format!("this constant is too large: more than {MAX_BITS} bits"));
    }
    Ok(Some(v))
}

fn int_ty(types: &Types, t: TypeId) -> Option<IntTy> {
    types.as_int(t)
}

fn unary(types: &Types, op: UnaryOp, v: Const, ty: TypeId) -> Result<Const, EvalError> {
    match (op, v) {
        (UnaryOp::Not, Const::Bool(b)) => Ok(Const::Bool(!b)),
        (UnaryOp::Neg, Const::Int(i)) => {
            too_large(&i)?;
            Ok(match int_ty(types, ty) {
                Some(it) => Const::Int(konst::wrap(&-i, it)),
                None => int_in(types, &-i, ty),
            })
        }
        (UnaryOp::Neg, Const::Float(f)) => Ok(Const::Float(FloatConst::from_f64(-f.value()))),
        (UnaryOp::Complement, Const::Int(i)) => {
            let n = -i - 1;
            Ok(match int_ty(types, ty) {
                Some(it) => Const::Int(konst::wrap(&n, it)),
                None => Const::Int(n),
            })
        }
        (UnaryOp::Complement, Const::Float(_)) => Err(EvalError::Message(format!("'~' needs an integer, not {}", types.display(ty)))),
        _ => Err(EvalError::NotConstant),
    }
}

fn binary(types: &Types, op: BinOp, l: Const, r: Const, lt: TypeId, rt: TypeId) -> Result<Const, EvalError> {
    match (l, r) {
        (Const::Int(a), Const::Int(b)) => {
            let Some(it) = int_ty(types, lt) else { return Err(EvalError::NotConstant) };
            if op.is_comparison() {
                let c = match op {
                    BinOp::Eq => a == b,
                    BinOp::Ne => a != b,
                    BinOp::Lt => a < b,
                    BinOp::Le => a <= b,
                    BinOp::Gt => a > b,
                    _ => a >= b,
                };
                return Ok(Const::Bool(c));
            }
            let width = if it.bits <= 32 { 32 } else { u64::from(it.bits) };
            let v = match op {
                BinOp::Shl | BinOp::Shr | BinOp::Rotl | BinOp::Rotr => {
                    let count_bits = int_ty(types, rt).map(|c| u32::from(c.bits)).unwrap_or(64);
                    let count = konst::wrap(&b, IntTy { bits: count_bits.max(8) as u16, signed: false });
                    let modulus = if matches!(op, BinOp::Rotl | BinOp::Rotr) { u64::from(it.bits) } else { width };
                    let n = (count % BigInt::from(modulus)).to_u64().unwrap_or(0);
                    match op {
                        BinOp::Shl => a << n,
                        BinOp::Shr => a >> n,
                        _ => {
                            let bits = u64::from(it.bits);
                            let unsigned = konst::wrap(&a, IntTy { bits: it.bits, signed: false });
                            let n = if op == BinOp::Rotl { n } else { (bits - n) % bits };
                            let mask = (BigInt::from(1) << bits) - 1;
                            ((&unsigned << n) | (&unsigned >> (bits - n))) & mask
                        }
                    }
                }
                _ => match exact_binary(op, &a, &b) {
                    Ok(Some(v)) => v,
                    Ok(None) => return Err(EvalError::NotConstant),
                    Err(m) => return Err(EvalError::Message(m)),
                },
            };
            Ok(Const::Int(konst::wrap(&v, it)))
        }
        (Const::Float(a), Const::Float(b)) => {
            let Some(ft) = types.as_float(lt) else { return Err(EvalError::NotConstant) };
            let (x, y) = (a.value(), b.value());
            let v = match op {
                BinOp::Add | BinOp::SatAdd => x + y,
                BinOp::Sub | BinOp::SatSub => x - y,
                BinOp::Mul | BinOp::SatMul => x * y,
                BinOp::Div => x / y,
                BinOp::Eq => return Ok(Const::Bool(x == y)),
                BinOp::Ne => return Ok(Const::Bool(x != y)),
                BinOp::Lt => return Ok(Const::Bool(x < y)),
                BinOp::Le => return Ok(Const::Bool(x <= y)),
                BinOp::Gt => return Ok(Const::Bool(x > y)),
                BinOp::Ge => return Ok(Const::Bool(x >= y)),
                _ => return Err(EvalError::Message(format!("'{}' needs integer operands, not {}", op.text(), types.display(lt)))),
            };
            Ok(Const::Float(FloatConst::from_f64(round(v, ft))))
        }
        (Const::Bool(a), Const::Bool(b)) => Ok(Const::Bool(match op {
            BinOp::LogicAnd | BinOp::And => a && b,
            BinOp::LogicOr | BinOp::Or => a || b,
            BinOp::Xor | BinOp::Ne => a != b,
            BinOp::Eq => a == b,
            _ => return Err(EvalError::NotConstant),
        })),
        _ => Err(EvalError::NotConstant),
    }
}

/// An implicit conversion of a constant
fn convert(types: &Types, v: Const, to: TypeId) -> Result<Const, EvalError> {
    match (v, types.get(to)) {
        (Const::Int(i), TypeData::Int(t)) => Ok(Const::Int(konst::wrap(&i, *t))),
        (Const::Int(i), TypeData::Float(f)) => Ok(Const::Float(FloatConst::from_f64(round(konst::int_to_f64(&i), *f)))),
        (Const::Float(x), TypeData::Float(f)) => Ok(Const::Float(FloatConst::from_f64(round(x.value(), *f)))),
        (v, _) => Ok(v),
    }
}

/// `x as T` of a constant, with the value the cast gives at run time
pub fn cast(types: &Types, v: Const, from: TypeId, to: TypeId) -> Result<Const, EvalError> {
    let _ = from;
    match (v, types.get(to)) {
        (Const::Int(i), TypeData::Int(t)) => Ok(Const::Int(konst::wrap(&i, *t))),
        (Const::Int(i), TypeData::Float(f)) => Ok(Const::Float(FloatConst::from_f64(round(konst::int_to_f64(&i), *f)))),
        (Const::Bool(b), TypeData::Int(_)) => Ok(Const::Int(BigInt::from(u8::from(b)))),
        (Const::Bool(b), TypeData::Float(_)) => Ok(Const::Float(FloatConst::from_f64(f64::from(u8::from(b))))),
        (Const::Float(x), TypeData::Float(f)) => Ok(Const::Float(FloatConst::from_f64(round(x.value(), *f)))),
        (Const::Float(x), TypeData::Int(t)) => {
            let v = x.value().trunc();
            // It has to be a value of the wasm integer the target is held in
            let held = if t.bits <= 32 { IntTy { bits: 32, signed: t.signed } } else { *t };
            if !v.is_finite() {
                return Err(EvalError::NotConstant);
            }
            let Some(exact) = num_bigint_from_f64(v) else { return Err(EvalError::NotConstant) };
            if !konst::int_fits(&exact, held) {
                return Err(EvalError::NotConstant);
            }
            Ok(Const::Int(konst::wrap(&exact, *t)))
        }
        (Const::Bool(b), TypeData::Bool) => Ok(Const::Bool(b)),
        _ => Err(EvalError::NotConstant),
    }
}

fn num_bigint_from_f64(v: f64) -> Option<BigInt> {
    use num_traits::FromPrimitive;
    BigInt::from_f64(v)
}

/// A constant as the `Conversion` the check recorded makes it
pub fn apply_conversion(types: &Types, v: Const, _conv: Conversion, to: TypeId) -> Const {
    convert(types, v.clone(), to).unwrap_or(v)
}
