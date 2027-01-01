//! The tests of a build that tests its proofs (`claims`): what the checker
//! took to be so, asked of the values the program has where it runs.
//!
//! Each test is a call of a function the compiler adds, which gives the
//! value back, or says which claim is false of which value and traps. So a
//! test is one value among others wherever a value stands, and a call,
//! which is run once, in its order, and is never left out.

use super::wide::is_below;
use super::*;
use num_bigint::BigInt;

use crate::claims::{asked, range_of, registers, Register};
use crate::sema::hir::{Claim, Within};
use crate::wasm::{MemOp, Said};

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
    /// A value with the tests of a test build around it taken off: the value
    /// that a plain build has there. What is decided by the form of a value
    /// is decided by this one, so that a mistake in the code of a plain
    /// build is in the build that tests it too, and not mended by the test.
    pub(super) fn untested<'c>(&self, mut code: &'c Instr) -> &'c Instr {
        while let Instr::Call(callee, args) = code {
            let helper = callee.checked_sub(self.imports + self.known.written).and_then(|at| self.helpers.get(at as usize));
            let Some(Helper::Fits(_) | Helper::CastNot0 | Helper::CastBelow(_)) = helper else { break };
            code = &args[0];
        }
        code
    }

    /// What is said of a value (`ExprKind::Promised`), tested.
    #[inline(never)]
    pub(super) fn promised(&mut self, value: &Expr, claim: &Claim, at: u32, ty: TyId) -> (Instr, bool) {
        match claim {
            Claim::NotZero => self.cast(value, None, at, ty),
            Claim::Below(bound) => self.cast(value, Some(**bound), at, ty),
            Claim::Holds(..) | Claim::Is(_) | Claim::Range | Claim::There | Claim::Viewed { .. } | Claim::Ended | Claim::Laid(_)
                if self.compound(ty) =>
            {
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
                let to = registers(&self.program.types, *to);
                let as_held = (self.val_type(from).unwrap_or(ValType::I32), self.signed(from));
                (to.into_iter().fold(code, |code, to| self.held(code, as_held, to, *blame, at)), true)
            }
            Claim::There => {
                let code = self.kept(value);
                (self.there(code, at), true)
            }
            Claim::Tag(variant, blame) => {
                let ExprKind::Tag(of) = &value.kind else { unreachable!("a tag is claimed of an enum") };
                let types = &self.program.types;
                let variants = types.variants(of.ty()).unwrap_or_default();
                let of = types.show(of.ty());
                let (fits, said) = match variant {
                    Some(index) => {
                        let fits = Fits { ty: ValType::I32, least: (*index).into(), count: 1 };
                        (fits, format!("{of}'s {}", variants[*index as usize].name))
                    }
                    None => (Fits { ty: ValType::I32, least: 0, count: variants.len() as i128 }, format!("one of {of}")),
                };
                let code = self.kept(value);
                (self.fits(code, fits, Fault::Claim { said: Said::Tag(said), blame: *blame }, at), true)
            }
            Claim::Is(number) => {
                let from = value.ty();
                let code = self.kept(value);
                let (held, signed) = (self.val_type(from).unwrap_or(ValType::I32), self.signed(from));
                let number = crate::wasm::number(low_bits(number) as i64, held, signed);
                let fits = Fits { ty: held, least: number, count: 1 };
                let said = Said::Is { number, held, signed };
                (self.fits(code, fits, Fault::Claim { said, blame: hir::Blame::Proof }, at), true)
            }
            Claim::Index => (self.index_below(value, at), true),
            Claim::Ended => (self.ended(value, at).pop().expect("a count"), true),
            Claim::Laid(laid) => {
                let held = self.val_type(ty).unwrap_or(ValType::I32);
                let code = self.kept(value);
                (self.mislaid(code, held, laid, at), true)
            }
            Claim::Range | Claim::Viewed { .. } => unreachable!("a range is a slice, and so is a view"),
        }
    }

    /// The same of a value of several registers, one instruction for each
    /// where that can be.
    #[inline(never)]
    pub(super) fn promised_values(&mut self, value: &Expr, claim: &Claim, at: u32) -> Vec<Instr> {
        match claim {
            Claim::Range => return self.range_within(value, at),
            // (said once, of the first register)
            Claim::Laid(laid) => {
                let held = self.types_of(value.ty())[0];
                let first = self.scratch_local(held);
                let mut out = self.values(value);
                let rest: Vec<u32> = self.types_of(value.ty())[1..].iter().map(|&ty| self.scratch_local(ty)).collect();
                out.extend(rest.iter().rev().chain([&first]).map(|&local| Instr::LocalTake(local)));
                out.push(self.mislaid(Instr::LocalGet(first), held, laid, at));
                out.extend(rest.into_iter().map(Instr::LocalGet));
                return vec![Instr::Block { label: String::new(), result: self.types_of(value.ty()), body: out }];
            }
            Claim::Viewed { from, to } => return self.view_of(value, *from, *to, at),
            Claim::Ended => return self.ended(value, at),
            Claim::NotZero | Claim::Below(_) => return vec![self.promised(value, claim, at, value.ty()).0],
            Claim::Is(number) => {
                let code = self.values(value);
                let n = self.program.types.count(value.ty()) as usize;
                let fault = Fault::Claim { said: Said::Wide(format!("not {number}")), blame: hir::Blame::Proof };
                return vec![self.fits_wide(code, n, (number, number), fault, at)];
            }
            _ => {}
        }
        let result = self.types_of(value.ty());
        let types = &self.program.types;
        let from = registers(types, value.ty());
        let signed = |from: Register| matches!(from, Register::Scalar(ty) if types.int(ty).is_some_and(|(_, signed)| signed));
        let held: Vec<(ValType, bool)> = result.iter().copied().zip(from.into_iter().map(signed)).collect();
        let claimed: Vec<Register> = match claim {
            Claim::Holds(to, _) => registers(types, *to),
            Claim::There => vec![Register::Any; held.len()],
            _ => unreachable!("a claim of one register"),
        };
        let test = |lower: &mut Self, i: usize, code: Instr| match claim {
            Claim::Holds(_, blame) => lower.held(code, held[i], claimed[i], *blame, at),
            // (the address of a slice says whether it is there)
            _ if i == 0 => lower.there(code, at),
            _ => code,
        };
        let mut out = self.values(value);
        // (what an enum holds is tested by its tag, both read from locals)
        let holds = |is: fn(&Register) -> bool| matches!(claim, Claim::Holds(..)) && claimed.iter().any(is);
        let holds_enum = holds(|register| matches!(register, Register::Tag(_)));
        // (and a wide integer is tested whole)
        let holds_wide = holds(|register| matches!(register, Register::Wide(_)));
        if !holds_enum && !holds_wide && self.split(&out, result.len()) {
            return out.into_iter().enumerate().map(|(i, code)| test(self, i, code)).collect();
        }
        let locals: Vec<u32> = result.iter().map(|&ty| self.scratch_local(ty)).collect();
        out.extend(locals.iter().rev().map(|&local| Instr::LocalTake(local)));
        if let (true, Claim::Holds(_, blame)) = (holds_enum, claim) {
            self.payloads_held(&claimed, &locals, *blame, at, &mut out);
        }
        let mut i = 0;
        while i < locals.len() {
            let n = self.wide_at(claimed[i]);
            if let (true, Claim::Holds(_, blame)) = (n > 1, claim) {
                let limbs = locals[i..i + n].iter().map(|&local| Instr::LocalGet(local)).collect();
                out.extend(self.wide_held(limbs, claimed[i], *blame, at));
            } else {
                out.push(test(self, i, Instr::LocalGet(locals[i])));
            }
            i += n;
        }
        vec![Instr::Block { label: String::new(), result, body: out }]
    }

    /// How many registers what is claimed of one is claimed of.
    fn wide_at(&self, register: Register) -> usize {
        match register {
            Register::Wide(ty) => self.program.types.count(ty) as usize,
            _ => 1,
        }
    }

    /// The limbs of an integer wider than 64 bits, tested to be a number of
    /// its type.
    fn wide_held(&mut self, limbs: Vec<Instr>, of: Register, blame: hir::Blame, at: u32) -> Vec<Instr> {
        let types = &self.program.types;
        let (Register::Wide(ty), true) = (of, asked(types, of, blame)) else { return limbs };
        let Some((least, most)) = range_of(types, of) else { return limbs };
        let (n, said) = (limbs.len(), Said::Wide(format!("no {}", types.show(ty))));
        vec![self.fits_wide(limbs, n, (&least, &most), Fault::Claim { said, blame }, at)]
    }

    /// The `n` limbs of a number, tested to be from one to another.
    fn fits_wide(&mut self, mut limbs: Vec<Instr>, n: usize, (least, most): (&BigInt, &BigInt), fault: Fault, at: u32) -> Instr {
        limbs.extend(Self::constant_limbs(least, n));
        limbs.extend(Self::constant_limbs(most, n));
        limbs.push(Instr::I32Const(self.site(at, fault)));
        Instr::Call(self.helper(Helper::FitsWide(n as u8)), limbs)
    }

    /// Tests what each enum among the registers of a value holds to be what
    /// the fields of the variant are that its tag says.
    fn payloads_held(&mut self, claimed: &[Register], locals: &[u32], blame: hir::Blame, at: u32, out: &mut Vec<Instr>) {
        for (tag, register) in claimed.iter().enumerate() {
            let Register::Tag(ty) = *register else { continue };
            let slots = self.program.types.slots(ty).to_vec();
            let payloads: Vec<_> = self.program.types.variants(ty).unwrap_or_default().iter().map(|variant| variant.payload).collect();
            for (index, payload) in payloads.iter().enumerate() {
                let Some(payload) = *payload else { continue };
                let types = &self.program.types;
                let (fields, own) = (registers(types, payload), types.val_types(payload));
                let mut tests = Vec::new();
                let mut held = Vec::new();
                for (i, &ty) in own.iter().enumerate() {
                    held.push(self.scratch_local(ty));
                    let value = out_of_slot(Instr::LocalGet(locals[tag + 1 + i]), ty, slots[i]);
                    tests.push(Instr::LocalSet(held[i], Box::new(value)));
                }
                let read = tests.len();
                for (i, &field) in fields.iter().enumerate() {
                    if let (Register::Wide(_), n) = (field, self.wide_at(field)) {
                        let limbs: Vec<Instr> = held[i..i + n].iter().map(|&local| Instr::LocalGet(local)).collect();
                        if asked(&self.program.types, field, blame) {
                            tests.extend(self.wide_held(limbs, field, blame, at));
                            tests.extend((0..n).map(|_| Instr::Drop));
                        }
                    } else if asked(&self.program.types, field, blame) {
                        let signed = matches!(field, Register::Scalar(ty) if self.signed(ty));
                        tests.push(self.held(Instr::LocalGet(held[i]), (own[i], signed), field, blame, at));
                        tests.push(Instr::Drop);
                    }
                }
                self.payloads_held(&fields, &held, blame, at, &mut tests);
                if tests.len() > read {
                    let cond = Instr::op2(Op::I32Eq, Instr::LocalGet(locals[tag]), Instr::I32Const(index as i32));
                    out.push(Instr::If { label: None, result: Vec::new(), cond: Box::new(cond), then: tests, otherwise: Vec::new() });
                }
            }
        }
    }

    /// The address of an optional that is known to be there, tested not to
    /// be 0.
    fn there(&mut self, address: Instr, at: u32) -> Instr {
        let fits = Fits { ty: ValType::I32, least: 1, count: u32::MAX.into() };
        self.fits(address, fits, Fault::Claim { said: Said::There, blame: hir::Blame::Proof }, at)
    }

    fn signed(&self, ty: TyId) -> bool {
        self.program.types.int(ty).is_some_and(|(_, signed)| signed)
    }

    /// A value held in one register, as a number with a sign or none, tested
    /// to be what the register `to` is: every number that it can have is
    /// tested, whatever is known of it.
    fn held(&mut self, code: Instr, (held, signed): (ValType, bool), to: Register, blame: hir::Blame, at: u32) -> Instr {
        let types = &self.program.types;
        let Some((least, most)) = range_of(types, to) else { return code };
        let narrow = |n: BigInt| n.to_i128().unwrap_or(i128::MAX);
        let (least, most) = (narrow(least), narrow(most));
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
        let ty = match to {
            Register::Scalar(ty) => types.show(ty),
            Register::Tag(ty) => format!("variant of {}", types.show(ty)),
            // (the limbs of a wide integer are tested together: `wide_held`)
            Register::Any | Register::Wide(_) => return code,
        };
        let said = Said::Holds { ty, held, signed };
        self.fits(code, fits, Fault::Claim { said, blame }, at)
    }

    /// A value that holds the address of data which is not laid out as it is
    /// used: said wherever it is asked for, as no number is right.
    fn mislaid(&mut self, value: Instr, held: ValType, of: &hir::Mislaid, at: u32) -> Instr {
        let types = &self.program.types;
        let said = Said::Laid { ty: types.show(of.ty), laid: types.show(of.laid), bytes: of.bytes, stored: of.stored };
        self.fits(value, Fits { ty: held, least: 0, count: 0 }, Fault::Claim { said, blame: hir::Blame::Proof }, at)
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
        let ExprKind::Range { of, start, end, len, size, tested: false } = &value.kind else {
            unreachable!("a range is claimed of a range")
        };
        let mut body = Vec::new();
        let (ptr, len) = self.sequence(of, known_len(len), &mut body);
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

impl FuncLower<'_> {
    /// A view, its length tested against the bytes it is of. Both have
    /// their sizes from the types here, and the view its own.
    fn view_of(&mut self, value: &Expr, from: u64, to: u64, at: u32) -> Vec<Instr> {
        let ExprKind::View { of, from: counted, to: into } = &value.kind else { unreachable!("a view is claimed of a view") };
        let mut body = Vec::new();
        let (ptr, len) = self.sequence(of, None, &mut body);
        let site = self.site(at, Fault::Claim { said: Said::Viewed { from, to }, blame: hir::Blame::Proof });
        let args = vec![
            Self::viewed(len.clone(), counted.number() as u32, into.number() as u32),
            len,
            Instr::I64Const(from as i64),
            Instr::I64Const(to as i64),
            Instr::I32Const(site),
        ];
        body.push(ptr);
        body.push(Instr::Call(self.helper(Helper::Viewed), args));
        vec![Instr::Block { label: String::new(), result: vec![ValType::I32, ValType::I32], body }]
    }

    /// What `cstr` and `cstr_len` count, tested against the elements that
    /// lie there.
    fn ended(&mut self, value: &Expr, at: u32) -> Vec<Instr> {
        let ExprKind::Builtin(builtin, args) = &value.kind else { unreachable!("a count is claimed of a count") };
        let slice = *builtin == Builtin::Cstr;
        let size = self.ends_at(args[0].ty());
        let first = self.address(&args[0]);
        let (start, count) = (self.scratch_local(ValType::I32), self.scratch_local(ValType::I32));
        let mut body = vec![Instr::LocalSet(start, Box::new(first)), self.scan_from(slice, Instr::LocalGet(start), size)];
        let site = self.site(at, Fault::Claim { said: Said::Ended, blame: hir::Blame::Proof });
        body.push(Instr::LocalTake(count));
        body.push(Instr::Call(
            self.helper(Helper::Ended(size)),
            vec![Instr::LocalGet(count), Instr::LocalGet(start), Instr::I32Const(site)],
        ));
        vec![Instr::Block { label: String::new(), result: vec![ValType::I32; 1 + usize::from(slice)], body }]
    }
}

/// Says which claim is false of a value, with what it was held to, and
/// stops: what each function that tests one does where it is false.
fn fails(site: Instr, value: Instr, bound: Instr) -> Vec<Instr> {
    let wide = |value: Instr| Instr::op1(Op::I64ExtendI32U, value);
    vec![Instr::Call(1, vec![site, wide(value), wide(bound)]), Instr::Unreachable]
}

/// The function that the length of a view goes through: with `count`
/// elements of `from` bytes, less than one of `to` bytes is left over.
pub(super) fn viewed() -> Func {
    use Instr::LocalGet;
    let bytes = |n: u32, size: u32| Instr::op2(Op::I64Mul, Instr::op1(Op::I64ExtendI32U, LocalGet(n)), LocalGet(size));
    let left = Instr::op2(Op::I64Sub, bytes(1, 2), bytes(0, 3));
    let wrong = Instr::If {
        label: None,
        result: Vec::new(),
        cond: Box::new(Instr::op2(Op::I64GeU, left, LocalGet(3))),
        then: fails(LocalGet(4), LocalGet(0), LocalGet(1)),
        otherwise: Vec::new(),
    };
    let params = [("value", ValType::I32), ("count", ValType::I32), ("from", ValType::I64), ("to", ValType::I64), ("site", ValType::I32)];
    Func {
        name: "__viewed".into(),
        params: params.map(|(name, ty)| (name.to_string(), ty)).into(),
        results: vec![ValType::I32],
        locals: Vec::new(),
        body: vec![wrong, LocalGet(0)],
    }
}

/// The function that a count of elements before a zero goes through: it
/// goes over them by itself, a byte at a time. An element is zero where
/// each of its bytes is.
pub(super) fn ended(size: u32) -> Func {
    use Instr::LocalGet;
    let (value, start, site, at) = (0, 1, 2, 3);
    let element = || Instr::op2(Op::I32Add, LocalGet(start), Instr::op2(Op::I32Mul, LocalGet(at), Instr::I32Const(size as i32)));
    let byte = |n: u32| Instr::Mem(MemOp::I32Load8U, n, vec![element()]);
    let zero = Instr::op1(Op::I32Eqz, (1..size).fold(byte(0), |all, n| Instr::op2(Op::I32Or, all, byte(n))));
    // (the first zero is where the count is, or the count is wrong)
    let first = Instr::If {
        label: None,
        result: Vec::new(),
        cond: Box::new(zero),
        then: vec![
            Instr::If {
                label: None,
                result: Vec::new(),
                cond: Box::new(Instr::op2(Op::I32Ne, LocalGet(at), LocalGet(value))),
                then: fails(LocalGet(site), LocalGet(value), LocalGet(start)),
                otherwise: Vec::new(),
            },
            LocalGet(value),
            Instr::Return,
        ],
        otherwise: Vec::new(),
    };
    let next = Instr::LocalSet(at, Box::new(Instr::op2(Op::I32Add, LocalGet(at), Instr::I32Const(1))));
    let params = [("value", ValType::I32), ("start", ValType::I32), ("site", ValType::I32)];
    Func {
        name: format!("__ended_{size}"),
        params: params.map(|(name, ty)| (name.to_string(), ty)).into(),
        results: vec![ValType::I32],
        locals: vec![("at".into(), ValType::I32)],
        body: vec![
            Instr::Loop { label: "next".into(), result: Vec::new(), body: vec![first, next, Instr::Br("next".into())] },
            Instr::Unreachable,
        ],
    }
}

/// The functions that the limbs of a wide integer go through: where it is
/// not below a bound that a cast says (`Helper::CastBelowWide`), and where it
/// is not from a least one to a most (`Helper::FitsWide`).
pub(super) fn cast_below(n: u32) -> Func {
    let limbs = |from: u32| (from..from + n).map(Instr::LocalGet).collect::<Vec<_>>();
    let wrong = Instr::If {
        label: None,
        result: Vec::new(),
        cond: Box::new(Instr::op1(Op::I32Eqz, is_below(&limbs(0), &limbs(n)))),
        then: vec![Instr::Call(0, vec![Instr::LocalGet(2 * n)]), Instr::Unreachable],
        otherwise: Vec::new(),
    };
    let name = format!("__cast_below{}", "_i64".repeat(n as usize));
    limbs_back(name, n, &["value", "bound"], wrong)
}

pub(super) fn fits_wide(n: u32) -> Func {
    let limbs = |from: u32| (from..from + n).map(Instr::LocalGet).collect::<Vec<_>>();
    let (value, least, most) = (limbs(0), limbs(n), limbs(2 * n));
    let site = Instr::LocalGet(3 * n);
    let wrong = Instr::If {
        label: None,
        result: Vec::new(),
        cond: Box::new(Instr::op2(Op::I32Or, is_below(&value, &least), is_below(&most, &value))),
        then: vec![Instr::Call(1, vec![site, value[0].clone(), most[0].clone()]), Instr::Unreachable],
        otherwise: Vec::new(),
    };
    limbs_back(format!("__fits_w{n}"), n, &["value", "least", "most"], wrong)
}

/// A function of numbers of `n` limbs and the site of a test, which gives the
/// first of them back where the test is passed.
fn limbs_back(name: String, n: u32, numbers: &[&str], test: Instr) -> Func {
    let limbs = numbers.iter().flat_map(|name| (0..n).map(move |i| (format!("{name}{i}"), ValType::I64)));
    Func {
        name,
        params: limbs.chain([("site".to_string(), ValType::I32)]).collect(),
        results: vec![ValType::I64; n as usize],
        locals: Vec::new(),
        body: std::iter::once(test).chain((0..n).map(Instr::LocalGet)).collect(),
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
