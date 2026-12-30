//! The tests of a build that tests its proofs (`claims`): what the checker
//! took to be so, asked of the values the program has where it runs.
//!
//! Each test is a call of a function the compiler adds, which gives the
//! value back, or says which claim is false of which value and traps. So a
//! test is one value among others wherever a value stands, and a call,
//! which is run once, in its order, and is never left out.

use super::*;
use crate::claims::range;
use crate::sema::hir::{Claim, Within};
use crate::wasm::Said;

/// What a value has to be, to be what is claimed of it: one of `count`
/// numbers from `least` on, as the bits of its register.
struct Fits {
    ty: ValType,
    least: i128,
    count: i128,
}

/// A number as a constant of a register.
fn bits(ty: ValType, n: i128) -> Instr {
    match ty {
        ValType::I64 => Instr::I64Const(n as i64),
        _ => Instr::I32Const(n as i32),
    }
}

impl FuncLower<'_> {
    /// What is said of a value (`ExprKind::Promised`), tested.
    #[inline(never)]
    pub(super) fn promised(&mut self, value: &Expr, claim: &Claim, at: u32, ty: TyId) -> (Instr, bool) {
        match claim {
            Claim::NotZero => self.cast(value, None, at, ty),
            Claim::Below(bound) => self.cast(value, Some(*bound), at, ty),
            Claim::Holds(..) | Claim::Range if self.compound(ty) => {
                let mut values = self.promised_values(value, claim, at);
                let one = values.len() == 1;
                (if one { values.pop().unwrap() } else { Instr::Seq(self.program.types.count(ty) as u32, values) }, true)
            }
            Claim::Holds(to, blame) => {
                let from = value.ty();
                let (code, clean) = self.expr(value);
                // (the high bits of a value that is not normalized are cut
                // where they are read: nothing was left out for it yet)
                if !clean && self.program.types.bound(*to).is_none() && self.program.types.int(*to) == self.program.types.int(from) {
                    return (code, false);
                }
                let code = if clean { code } else { self.normalize(code, from) };
                (self.held(code, from, *to, *blame, at), true)
            }
            Claim::Is(number) => {
                let from = value.ty();
                let code = self.kept(value);
                let (held, signed) = (self.val_type(from).unwrap_or(ValType::I32), self.signed(from));
                let number = crate::wasm::number(*number as i64, held, signed);
                let fits = Fits { ty: held, least: number, count: 1 };
                let said = Said::Is { number, held, signed };
                (self.fits(code, fits, Fault::Claim { said, blame: hir::Blame::Proof }, at), true)
            }
            Claim::Index => (self.index_below(value, at), true),
            Claim::Range => unreachable!("a range is a slice"),
        }
    }

    /// The same of a value of several registers, one instruction for each
    /// where that can be.
    #[inline(never)]
    pub(super) fn promised_values(&mut self, value: &Expr, claim: &Claim, at: u32) -> Vec<Instr> {
        let Claim::Holds(to, blame) = claim else { return self.range_within(value, at) };
        let types = &self.program.types;
        let registers: Vec<(TyId, TyId)> =
            types.layout(value.ty()).into_iter().zip(types.layout(*to)).map(|((_, from), (_, to))| (from, to)).collect();
        let mut out = self.values(value);
        if self.split(&out, registers.len()) {
            return out.into_iter().zip(registers).map(|(code, (from, to))| self.held(code, from, to, *blame, at)).collect();
        }
        let result = self.types_of(value.ty());
        let locals: Vec<u32> = result.iter().map(|&ty| self.scratch_local(ty)).collect();
        out.extend(locals.iter().rev().map(|&local| Instr::LocalTake(local)));
        for (local, (from, to)) in locals.into_iter().zip(registers) {
            out.push(self.held(Instr::LocalGet(local), from, to, *blame, at));
        }
        vec![Instr::Block { label: String::new(), result, body: out }]
    }

    fn signed(&self, ty: TyId) -> bool {
        self.program.types.int(ty).is_some_and(|(_, signed)| signed)
    }

    /// A value held in one register as a `from`, tested to be a `to`: every
    /// number the register can have is tested, whatever is known of it.
    fn held(&mut self, code: Instr, from: TyId, to: TyId, blame: hir::Blame, at: u32) -> Instr {
        let (Some((least, most)), Some(held)) = (range(&self.program.types, to), self.val_type(from)) else { return code };
        let signed = self.signed(from);
        let whole: (i128, i128) = match (held, signed) {
            (ValType::I32, true) => (i32::MIN.into(), i32::MAX.into()),
            (ValType::I32, false) => (0, u32::MAX.into()),
            (ValType::I64, true) => (i64::MIN.into(), i64::MAX.into()),
            (ValType::I64, false) => (0, u64::MAX.into()),
            (ValType::F32 | ValType::F64, _) => return code,
        };
        let (least, most) = (least.max(whole.0), most.min(whole.1));
        if (least, most) == whole {
            return code;
        }
        // (no value is of a type with a bound of 0)
        let fits = Fits { ty: held, least, count: (most - least + 1).max(0) };
        let said = Said::Holds { ty: self.program.types.show(to), held, signed };
        self.fits(code, fits, Fault::Claim { said, blame }, at)
    }

    fn fits(&mut self, value: Instr, fits: Fits, fault: Fault, at: u32) -> Instr {
        let site = self.site(at, fault);
        let args = vec![value, bits(fits.ty, fits.least), bits(fits.ty, fits.count), Instr::I32Const(site)];
        Instr::Call(self.helper(Helper::Fits(fits.ty)), args)
    }

    /// Of a value of 32 bits that a number is held to where the program
    /// runs: an index and a length.
    pub(super) fn against(&mut self, helper: Helper, value: Instr, bound: Instr, said: Said, at: u32) -> Instr {
        let site = self.site(at, Fault::Claim { said, blame: hir::Blame::Proof });
        Instr::Call(self.helper(helper), vec![value, bound, Instr::I32Const(site)])
    }

    /// That a number of 32 bits is another.
    pub(super) fn claimed_equal(&mut self, value: Instr, to: Instr, said: Said, at: u32) -> Instr {
        let site = self.site(at, Fault::Claim { said, blame: hir::Blame::Proof });
        Instr::Call(self.helper(Helper::Fits(ValType::I32)), vec![value, to, Instr::I32Const(1), Instr::I32Const(site)])
    }

    /// Keeps the address and the length of a sequence in memory in locals:
    /// of a slice its own, of an array its type's.
    fn sequence(&mut self, of: &Expr, len: Option<u32>, setup: &mut Vec<Instr>) -> (Instr, Instr) {
        setup.extend(self.values(of));
        let ptr = self.scratch_local(ValType::I32);
        if self.is_slice(of.ty()) {
            let len = self.scratch_local(ValType::I32);
            setup.push(Instr::LocalTake(len));
            setup.push(Instr::LocalTake(ptr));
            return (Instr::LocalGet(ptr), Instr::LocalGet(len));
        }
        setup.push(Instr::LocalTake(ptr));
        (Instr::LocalGet(ptr), Instr::I32Const(len.expect("a sequence of a known length") as i32))
    }

    /// The address of the element an index picks, the index tested to be
    /// below the length there is.
    fn index_below(&mut self, value: &Expr, at: u32) -> Instr {
        let ExprKind::Move { base, index, size, within: Some(within), .. } = &value.kind else {
            unreachable!("an index is claimed of the address it picks")
        };
        let mut body = Vec::new();
        let known = match within {
            Within::Length(len) => Some(*len),
            Within::Slice => None,
        };
        let (ptr, len) = self.sequence(base, known, &mut body);
        let index = self.kept(index);
        let index = self.against(Helper::Below, index, len, Said::Index, at);
        body.push(Instr::op2(Op::I32Add, ptr, Instr::op2(Op::I32Mul, index, Instr::I32Const(*size as i32))));
        Instr::Block { label: String::new(), result: vec![ValType::I32], body }
    }

    /// A range of a sequence, its start tested to be at most its end, and
    /// its end at most the length there is.
    fn range_within(&mut self, value: &Expr, at: u32) -> Vec<Instr> {
        let ExprKind::Range { of, start, end, len, size } = &value.kind else { unreachable!("a range is claimed of a range") };
        let mut body = Vec::new();
        let (ptr, len) = self.sequence(of, *len, &mut body);
        let (first, last) = (self.scratch_local(ValType::I32), self.scratch_local(ValType::I32));
        for (local, bound, otherwise) in [(first, start, Instr::I32Const(0)), (last, end, len.clone())] {
            let code = bound.as_deref().map_or(otherwise, |bound| self.kept(bound));
            body.push(Instr::LocalSet(local, Box::new(code)));
        }
        let start = self.against(Helper::AtMost, Instr::LocalGet(first), Instr::LocalGet(last), Said::Start, at);
        let end = self.against(Helper::AtMost, Instr::LocalGet(last), len, Said::End, at);
        body.push(Instr::op2(Op::I32Add, ptr, Instr::op2(Op::I32Mul, start, Instr::I32Const(*size as i32))));
        body.push(Instr::op2(Op::I32Sub, end, Instr::LocalGet(first)));
        vec![Instr::Block { label: String::new(), result: vec![ValType::I32, ValType::I32], body }]
    }
}

/// The function a tested value goes through, which gives it back: of a
/// value that is to be one of `count` numbers from `least` on (`Fits`), or
/// below or at most another (`Below`, `AtMost`). Where it is not, the host
/// is told which claim is false (`CLAIM_FALSE`), of which value, held to
/// which, and the program stops.
pub(super) fn test(helper: Helper) -> Func {
    use Instr::LocalGet;
    let ty = if let Helper::Fits(ty) = helper { ty } else { ValType::I32 };
    let wide = |value: Instr| if ty == ValType::I64 { value } else { Instr::op1(Op::I64ExtendI32U, value) };
    let (name, params, holds) = match helper {
        Helper::Fits(ValType::I64) => {
            let from_least = Instr::op2(Op::I64Sub, LocalGet(0), LocalGet(1));
            ("__fits_i64", vec!["value", "least", "count"], Instr::op2(Op::I64LtU, from_least, LocalGet(2)))
        }
        Helper::Fits(_) => {
            let from_least = Instr::op2(Op::I32Sub, LocalGet(0), LocalGet(1));
            ("__fits_i32", vec!["value", "least", "count"], Instr::op2(Op::I32LtU, from_least, LocalGet(2)))
        }
        Helper::AtMost => ("__at_most", vec!["value", "most"], Instr::op2(Op::I32LeU, LocalGet(0), LocalGet(1))),
        _ => ("__below", vec!["value", "bound"], Instr::op2(Op::I32LtU, LocalGet(0), LocalGet(1))),
    };
    let site = params.len() as u32;
    let mut params: Vec<(String, ValType)> = params.into_iter().map(|name| (name.to_string(), ty)).collect();
    params.push(("site".to_string(), ValType::I32));
    let fails = Instr::If {
        label: None,
        result: Vec::new(),
        cond: Box::new(Instr::op1(Op::I32Eqz, holds)),
        then: vec![Instr::Call(1, vec![LocalGet(site), wide(LocalGet(0)), wide(LocalGet(1))]), Instr::Unreachable],
        otherwise: Vec::new(),
    };
    Func { name: name.into(), params, results: vec![ty], locals: Vec::new(), body: vec![fails, LocalGet(0)] }
}
