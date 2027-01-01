//! Integers wider than 64 bits (`u128`, `u256`, `u512`; reference 2.1 and
//! 11.5). Such a number is its limbs, numbers of 64 bits, the lowest first:
//! so many registers, as the fields of a struct are, so what holds, passes,
//! loads, stores and compares a value of several registers does it for these
//! too. What is here is their arithmetic.
//!
//! An operation that treats each limb by itself (`&`, `|`, `^`, `~`, `==`,
//! `!=`) is one instruction for each, where the limbs of its operands stand
//! apart (`FuncLower::split`) and the second operand does nothing that the
//! first can tell (`go_together`): then a limb of the second is computed
//! before the first is read whole. Any other, and one of these on a value
//! that comes off the stack in one piece, is a call of a function that the
//! compiler adds to the module, `$__w2_add`: it takes the limbs of each
//! operand and gives those of the result. So an operation is written once
//! for each time it is used, whatever its operands are.

use super::memory::go_together;
use super::*;
use crate::wasm::MemOp;

/// An operation on numbers of so many limbs that is a function of its own.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Wide {
    Add,
    Sub,
    Mul,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Rotl,
    Rotr,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    Min,
    Max,
    Not,
    Neg,
    /// A number with a sign as one of so many limbs
    Sext(u8),
    /// Writes a number to memory, at an address given before it
    Store,
}

impl Wide {
    fn of(op: BinOp) -> Wide {
        match op {
            BinOp::Add => Wide::Add,
            BinOp::Sub => Wide::Sub,
            BinOp::Mul => Wide::Mul,
            BinOp::BitAnd => Wide::And,
            BinOp::BitOr => Wide::Or,
            BinOp::BitXor => Wide::Xor,
            BinOp::Shl => Wide::Shl,
            BinOp::Shr => Wide::Shr,
            BinOp::Rotl => Wide::Rotl,
            BinOp::Rotr => Wide::Rotr,
            BinOp::Eq => Wide::Eq,
            BinOp::Ne => Wide::Ne,
            BinOp::Lt => Wide::Lt,
            BinOp::Gt => Wide::Gt,
            BinOp::Le => Wide::Le,
            BinOp::Ge => Wide::Ge,
            BinOp::Div | BinOp::Rem | BinOp::And | BinOp::Or | BinOp::Coalesce => unreachable!("no operator on a wide integer"),
        }
    }

    /// What it does to each limb, where a limb of the result is made of the
    /// same limb of each operand.
    fn by_limb(self) -> Option<Op> {
        match self {
            Wide::And => Some(Op::I64And),
            Wide::Or => Some(Op::I64Or),
            Wide::Xor => Some(Op::I64Xor),
            _ => None,
        }
    }

    /// How many registers it gives, of numbers of `n` limbs.
    pub(super) fn gives(self, n: u8) -> u8 {
        match self {
            Wide::Eq | Wide::Ne | Wide::Lt | Wide::Gt | Wide::Le | Wide::Ge => 1,
            Wide::Sext(to) => to,
            Wide::Store => 0,
            _ => n,
        }
    }

    fn name(self, n: u8) -> String {
        let op = match self {
            Wide::Add => "add",
            Wide::Sub => "sub",
            Wide::Mul => "mul",
            Wide::And => "and",
            Wide::Or => "or",
            Wide::Xor => "xor",
            Wide::Shl => "shl",
            Wide::Shr => "shr_u",
            Wide::Rotl => "rotl",
            Wide::Rotr => "rotr",
            Wide::Eq => "eq",
            Wide::Ne => "ne",
            Wide::Lt => "lt_u",
            Wide::Gt => "gt_u",
            Wide::Le => "le_u",
            Wide::Ge => "ge_u",
            Wide::Min => "min_u",
            Wide::Max => "max_u",
            Wide::Not => "not",
            Wide::Neg => "neg",
            Wide::Sext(to) => return format!("__w{n}_sext_{to}"),
            Wide::Store => "store",
        };
        format!("__w{n}_{op}")
    }
}

impl FuncLower<'_> {
    /// Of an integer wider than 64 bits: how many limbs it has.
    pub(super) fn limbs(&self, ty: TyId) -> Option<usize> {
        self.program.types.limbs(ty)
    }

    fn wide_call(&mut self, n: usize, op: Wide, args: Vec<Instr>) -> Instr {
        Instr::Call(self.helper(Helper::Wide(n as u8, op)), args)
    }

    /// The limbs of a number that is computed here: a constant, a
    /// conversion, or what an operator or a builtin gives.
    #[inline(never)]
    pub(super) fn wide_values(&mut self, e: &Expr, n: usize) -> Vec<Instr> {
        match &e.kind {
            ExprKind::Const(Const::Int(value)) => Self::constant_limbs(value, n),
            ExprKind::Convert(_, inner) => self.widened(inner, e.ty(), n),
            ExprKind::Binary(op, a, b) => self.wide_binary(*op, a, b, n),
            ExprKind::ShrExact(a, b) => self.wide_shr_exact(a, b, n),
            ExprKind::Neg(a) => {
                let a = self.values(a);
                vec![self.wide_call(n, Wide::Neg, a)]
            }
            ExprKind::Complement(a) => {
                let a = self.values(a);
                match self.split(&a, n) {
                    true => a.into_iter().map(|limb| Instr::op2(Op::I64Xor, limb, Instr::I64Const(-1))).collect(),
                    false => vec![self.wide_call(n, Wide::Not, a)],
                }
            }
            // (none of them is below 0)
            ExprKind::Builtin(Builtin::Abs, args) => self.values(&args[0]),
            ExprKind::Builtin(builtin, args) => {
                let op = if *builtin == Builtin::Min { Wide::Min } else { Wide::Max };
                let both = self.both(&args[0], &args[1]);
                vec![self.wide_call(n, op, both)]
            }
            ExprKind::Stored => {
                let Some((address, offset)) = self.stored.clone() else { unreachable!("a place is read where it is stored to") };
                self.load(e.ty(), address, offset)
            }
            _ => unreachable!("a value that any value of several registers may be"),
        }
    }

    pub(super) fn constant_limbs(value: &num_bigint::BigInt, n: usize) -> Vec<Instr> {
        crate::sema::consts::limbs_of(value, n).into_iter().map(|limb| Instr::I64Const(limb as i64)).collect()
    }

    /// The registers of two values, one after the other.
    #[inline(never)]
    fn both(&mut self, a: &Expr, b: &Expr) -> Vec<Instr> {
        let mut both = self.values(a);
        both.extend(self.values(b));
        both
    }

    /// Whether an operation on two numbers of `n` limbs is done limb by limb.
    fn by_limbs(&self, a: &[Instr], b: &[Instr], n: usize) -> bool {
        self.split(a, n) && self.split(b, n) && go_together(a, b)
    }

    #[inline(never)]
    fn wide_binary(&mut self, op: BinOp, a: &Expr, b: &Expr, n: usize) -> Vec<Instr> {
        let mut a = self.values(a);
        let b = match op {
            BinOp::Shl | BinOp::Shr | BinOp::Rotl | BinOp::Rotr => self.wide_count_of(b, n),
            _ => self.values(b),
        };
        let op = Wide::of(op);
        if let (Some(each), true) = (op.by_limb(), self.by_limbs(&a, &b, n)) {
            return a.into_iter().zip(b).map(|(a, b)| Instr::op2(each, a, b)).collect();
        }
        a.extend(b);
        vec![self.wide_call(n, op, a)]
    }

    /// A comparison of two numbers of `n` limbs.
    #[inline(never)]
    pub(super) fn wide_compare(&mut self, op: BinOp, a: &Expr, b: &Expr, n: usize) -> Instr {
        let (mut a, b) = (self.values(a), self.values(b));
        if matches!(op, BinOp::Eq | BinOp::Ne) && self.by_limbs(&a, &b, n) {
            let equal = all_equal(a.into_iter().zip(b));
            return if op == BinOp::Eq { equal } else { Instr::op1(Op::I32Eqz, equal) };
        }
        a.extend(b);
        self.wide_call(n, Wide::of(op), a)
    }

    /// A number converted to one of `n` limbs (`resized`).
    #[inline(never)]
    fn widened(&mut self, e: &Expr, to: TyId, n: usize) -> Vec<Instr> {
        let e = written(e);
        let from = e.ty();
        if let Some(has) = self.limbs(from) {
            let low = self.low_limbs(e, has, n);
            return self.resized(low, has.min(n), false, to);
        }
        let signed = matches!(self.program.types.int(from), Some((_, true)));
        let low = self.convert(Conversion::Convert, e, if signed { TyId::I64 } else { TyId::U64 }).0;
        self.resized(vec![low], 1, signed, to)
    }

    /// The registers of an integer of type `to` from the `has` limbs of
    /// another, which are `limbs`, or lie on the stack already where that
    /// is nothing. A wider number has zeros above them, or the sign of an
    /// `i64` (`signed`). A narrower one is the lowest limbs, and the low
    /// bits of the lowest where it is 32 bits or less.
    pub(super) fn resized(&mut self, limbs: Vec<Instr>, has: usize, signed: bool, to: TyId) -> Vec<Instr> {
        let Some(n) = self.limbs(to) else {
            let mut low = self.fewer(limbs, has, 1);
            if self.val_type(to) == Some(ValType::I32) {
                let operands = if low.len() == 1 { low.split_off(0) } else { Vec::new() };
                low.push(Instr::Op(Op::I32WrapI64, operands));
            }
            return low;
        };
        if signed {
            return vec![self.wide_call(has, Wide::Sext(n as u8), limbs)];
        }
        let mut value = self.fewer(limbs, has, n);
        value.extend((has..n).map(|_| Instr::I64Const(0)));
        value
    }

    /// The lowest `n` of the `has` limbs of a number, all of them where it
    /// has fewer. The others are left out as a field that nothing takes is:
    /// where they stand apart they are not named. Where they come off the
    /// stack with the rest, or compute something that may trap, they are
    /// dropped.
    fn fewer(&self, mut limbs: Vec<Instr>, has: usize, n: usize) -> Vec<Instr> {
        if !self.as_released && self.split(&limbs, has) && limbs.iter().skip(n).all(is_droppable) {
            limbs.truncate(n);
        } else {
            limbs.extend((n..has).map(|_| Instr::Drop));
        }
        limbs
    }

    /// The lowest `n` limbs of a number that `has` so many (`fewer`). Of a
    /// number in memory the others are not loaded.
    #[inline(never)]
    pub(super) fn low_limbs(&mut self, e: &Expr, has: usize, n: usize) -> Vec<Instr> {
        let e = written(e);
        if let (ExprKind::At { address, offset, .. }, true) = (&e.kind, n < has && !self.as_released) {
            let accesses = self.limb_accesses(n);
            let address = self.address(address);
            let loaded = self.load_accesses(&accesses, true, true, address, *offset);
            return self.all_of_expr(e, loaded);
        }
        let limbs = self.values(e);
        self.fewer(limbs, has, n)
    }

    /// The count of a shift of a number of `n` limbs, as one: the function
    /// it is given to takes the rest of its lowest limb by the width.
    #[inline(never)]
    fn wide_count_of(&mut self, count: &Expr, n: usize) -> Vec<Instr> {
        let count = written(count);
        if let Some(Const::Int(known)) = count.constant() {
            return Self::constant_limbs(known, n);
        }
        let has = self.limbs(count.ty());
        let mut value = match has {
            Some(has) => self.low_limbs(count, has, n),
            // (what is below 0 has the same rest as the number of 32 or 64
            // bits that its bits are)
            None if self.val_type(count.ty()) == Some(ValType::I64) => vec![self.kept(count)],
            None => vec![match self.wide_count(count) {
                Some(counted) => counted,
                None => extended(self.kept(count), false),
            }],
        };
        value.extend((has.unwrap_or(1)..n).map(|_| Instr::I64Const(0)));
        value
    }

    /// `a >> b` where the count may be the width or more (`shr_exact`).
    #[inline(never)]
    fn wide_shr_exact(&mut self, a: &Expr, b: &Expr, n: usize) -> Vec<Instr> {
        let width = 64 * n as i32;
        let (mut first, count) = (self.values(a), self.expr(b).0);
        let held = self.scratch_local(ValType::I32);
        let past = || Instr::op2(Op::I32GeU, Instr::LocalGet(held), Instr::I32Const(width));
        let amount = |count: Instr| std::iter::once(extended(count, false)).chain((1..n).map(|_| Instr::I64Const(0)));
        first.extend(amount(Instr::select(Instr::I32Const(width - 1), Instr::LocalTee(held, Box::new(count)), past())));
        let mut rest = vec![self.wide_call(n, Wide::Shr, first)];
        rest.extend(amount(past()));
        vec![self.wide_call(n, Wide::Shr, rest)]
    }

    /// A number of `n` limbs written to memory: one store for each limb,
    /// as an assignment of several parts is (`store_accesses`). Where the
    /// limbs are on the stack in one piece a function stores them, which
    /// takes them as they are, but for a place at an offset: a store takes
    /// that as its own, and does not wrap past the end of memory.
    #[inline(never)]
    pub(super) fn store_limbs(&mut self, n: usize, to: Instr, offset: u32, mut value: Vec<Instr>, out: &mut Vec<Instr>) {
        if offset == 0 && !self.split(&value, n) {
            value.insert(0, to);
            out.push(self.wide_call(n, Wide::Store, value));
            return;
        }
        let accesses = self.limb_accesses(n);
        self.store_accesses(&accesses, true, to, offset, value, out);
    }
}

/// That each of some pairs of `i64`s is two equal ones.
fn all_equal(pairs: impl Iterator<Item = (Instr, Instr)>) -> Instr {
    let equal = pairs.map(|(a, b)| Instr::op2(Op::I64Eq, a, b));
    equal.reduce(|all, next| Instr::op2(Op::I32And, all, next)).unwrap_or(Instr::I32Const(1))
}

/// That a number is below another, each given by its limbs: a limb is, and
/// those above it are equal.
pub(super) fn is_below(a: &[Instr], b: &[Instr]) -> Instr {
    let limbs = a.iter().zip(b);
    let less = |a: &Instr, b: &Instr| Instr::op2(Op::I64LtU, a.clone(), b.clone());
    let below = limbs.fold(None, |rest, (a, b)| {
        Some(match rest {
            None => less(a, b),
            Some(rest) => {
                let equal = Instr::op2(Op::I64Eq, a.clone(), b.clone());
                Instr::op2(Op::I32Or, less(a, b), Instr::op2(Op::I32And, equal, rest))
            }
        })
    });
    below.unwrap_or(Instr::I32Const(0))
}

/// The function of an operation. `number`: what a call of another that the
/// compiler adds names it by.
pub(super) fn function(n: u8, op: Wide, number: &mut dyn FnMut(Helper) -> u32) -> Func {
    let limbs = u32::from(n);
    let (a, b) = (|i: u32| Instr::LocalGet(i), move |i: u32| Instr::LocalGet(limbs + i));
    let unary = matches!(op, Wide::Not | Wide::Neg | Wide::Sext(_));
    let names = |name: &str| (0..n).map(|i| (format!("{name}{i}"), ValType::I64)).collect::<Vec<_>>();
    let mut params = names("a");
    if !unary && op != Wide::Store {
        params.extend(names("b"));
    }
    let results = match op {
        Wide::Eq | Wide::Ne | Wide::Lt | Wide::Gt | Wide::Le | Wide::Ge => vec![ValType::I32],
        _ => vec![ValType::I64; op.gives(n).into()],
    };
    let (mut locals, mut body) = (Vec::new(), Vec::new());
    match op {
        Wide::Add | Wide::Sub => {
            locals = [vec![("t".to_string(), ValType::I64), ("c".to_string(), ValType::I64)], names("r")].concat();
            sum(limbs, op == Wide::Add, &mut body);
        }
        Wide::Mul => {
            locals = ["t", "c", "lo", "hi"].map(|name| (name.to_string(), ValType::I64)).to_vec();
            locals.extend(names("r"));
            product(limbs, number(Helper::MulHi), &mut body);
        }
        Wide::And | Wide::Or | Wide::Xor => {
            let each = op.by_limb().expect("an operation by limb");
            body.extend((0..limbs).map(|i| Instr::op2(each, a(i), b(i))));
        }
        Wide::Shl | Wide::Shr => {
            locals = ["k", "q", "s"].map(|name| (name.to_string(), ValType::I64)).to_vec();
            shifted(limbs, op == Wide::Shl, &mut body);
        }
        // What is shifted out at one end comes in at the other
        Wide::Rotl | Wide::Rotr => {
            locals = vec![("k".to_string(), ValType::I64)];
            let (k, width) = (2 * limbs, 64 * i64::from(n));
            body.push(rest_by(k, b(0), width));
            let (by, back) = if op == Wide::Rotl { (Wide::Shl, Wide::Shr) } else { (Wide::Shr, Wide::Shl) };
            // (in the order they are written, the one around the others first)
            let [or, by, back] = [Wide::Or, by, back].map(|op| number(Helper::Wide(n, op)));
            let shift = |by: u32, count: Instr| {
                let args = (0..limbs).map(a).chain([count]).chain((1..n).map(|_| Instr::I64Const(0)));
                Instr::Call(by, args.collect())
            };
            let left = Instr::op2(Op::I64Sub, Instr::I64Const(width), Instr::LocalGet(k));
            body.push(Instr::Call(or, vec![shift(by, Instr::LocalGet(k)), shift(back, left)]));
        }
        Wide::Eq | Wide::Ne => {
            let equal = all_equal((0..limbs).map(|i| (a(i), b(i))));
            body.push(if op == Wide::Eq { equal } else { Instr::op1(Op::I32Eqz, equal) });
        }
        // The highest limb that differs decides
        Wide::Lt | Wide::Gt | Wide::Le | Wide::Ge => {
            let test = if matches!(op, Wide::Lt | Wide::Le) { Op::I64LtU } else { Op::I64GtU };
            body.extend((0..limbs).rev().map(|i| Instr::If {
                label: None,
                result: Vec::new(),
                cond: Box::new(Instr::op2(Op::I64Ne, a(i), b(i))),
                then: vec![Instr::op2(test, a(i), b(i)), Instr::Return],
                otherwise: Vec::new(),
            }));
            body.push(Instr::I32Const(matches!(op, Wide::Le | Wide::Ge).into()));
        }
        Wide::Min | Wide::Max => {
            let first = Helper::Wide(n, if op == Wide::Min { Wide::Lt } else { Wide::Gt });
            body.push(Instr::If {
                label: None,
                result: results.clone(),
                cond: Box::new(Instr::Call(number(first), (0..2 * limbs).map(a).collect())),
                then: (0..limbs).map(a).collect(),
                otherwise: (0..limbs).map(b).collect(),
            });
        }
        Wide::Not => body.extend((0..limbs).map(|i| Instr::op2(Op::I64Xor, a(i), Instr::I64Const(-1)))),
        Wide::Neg => {
            let args = (0..n).map(|_| Instr::I64Const(0)).chain((0..limbs).map(a)).collect();
            body.push(Instr::Call(number(Helper::Wide(n, Wide::Sub)), args));
        }
        Wide::Sext(to) => {
            body.extend((0..limbs).map(a));
            body.extend((n..to).map(|_| Instr::op2(Op::I64ShrS, a(limbs - 1), Instr::I64Const(63))));
        }
        Wide::Store => {
            params.insert(0, ("p".to_string(), ValType::I32));
            body.extend((0..limbs).map(|i| Instr::store(MemOp::I64Store, 8 * i, Instr::LocalGet(0), Instr::LocalGet(1 + i))));
        }
    }
    Func { name: op.name(n), params, results, locals, body }
}

fn set(n: u32, value: Instr) -> Instr {
    Instr::LocalSet(n, Box::new(value))
}

/// Keeps the rest of a count by the width of the number it shifts.
fn rest_by(k: u32, count: Instr, width: i64) -> Instr {
    set(k, Instr::op2(Op::I64RemU, count, Instr::I64Const(width)))
}

/// `a + b` or `a - b`, limb by limb with the carry: in each limb at most one
/// of the two steps (the other limb, then the carry) goes past its end.
fn sum(n: u32, add: bool, body: &mut Vec<Instr>) {
    use Instr::LocalGet;
    let (t, c, r) = (2 * n, 2 * n + 1, 2 * n + 2);
    let op = if add { Op::I64Add } else { Op::I64Sub };
    for i in 0..n {
        body.push(set(t, Instr::op2(op, LocalGet(i), LocalGet(n + i))));
        body.push(set(r + i, Instr::op2(op, LocalGet(t), LocalGet(c))));
        let past = match add {
            true => [(t, i), (r + i, t)],
            false => [(i, n + i), (t, c)],
        };
        let [first, second] = past.map(|(a, b)| Instr::op2(Op::I64LtU, LocalGet(a), LocalGet(b)));
        body.push(set(c, Instr::op1(Op::I64ExtendI32U, Instr::op2(Op::I32Or, first, second))));
    }
    body.extend((0..n).map(|i| LocalGet(r + i)));
}

/// The low `n` limbs of `a * b`: each limb of the one by each of the other
/// whose product reaches them, with the high half of the product and the
/// carries going into the next limb. (The high half is at most 2^64 - 2,
/// and is added to with the carry of the low half alone: a limb, a product
/// and a carry are less than 2^128 together.)
fn product(n: u32, mul_hi: u32, body: &mut Vec<Instr>) {
    use Instr::LocalGet;
    let [t, c, lo, hi, r] = [0, 1, 2, 3, 4].map(|i| 2 * n + i);
    let carried = |to: u32, high: u32, sum: u32, part: u32| {
        let past = Instr::op1(Op::I64ExtendI32U, Instr::op2(Op::I64LtU, LocalGet(sum), LocalGet(part)));
        set(to, Instr::op2(Op::I64Add, LocalGet(high), past))
    };
    for i in 0..n {
        body.push(set(c, Instr::I64Const(0)));
        for j in 0..n - i {
            let r = r + i + j;
            let factors = || vec![LocalGet(i), LocalGet(n + j)];
            body.push(set(lo, Instr::Op(Op::I64Mul, factors())));
            body.push(set(hi, Instr::Call(mul_hi, factors())));
            body.push(set(t, Instr::op2(Op::I64Add, LocalGet(r), LocalGet(lo))));
            body.push(carried(hi, hi, t, lo));
            body.push(set(r, Instr::op2(Op::I64Add, LocalGet(t), LocalGet(c))));
            body.push(carried(c, hi, r, t));
        }
    }
    body.extend((0..n).map(|i| LocalGet(r + i)));
}

/// `a << b` or `a >> b` with the count taken by the width: by `q` whole limbs
/// and `s` bits. A limb of the result is the one `q` places along with the
/// bits that come into it from the one past that, for the `q` there is.
/// (Shifted by `64 - s` bits where `s` is 0, an `i64` would be as it is.)
fn shifted(n: u32, left: bool, body: &mut Vec<Instr>) {
    use Instr::{I64Const, LocalGet};
    let [k, q, s] = [0, 1, 2].map(|i| 2 * n + i);
    body.push(rest_by(k, LocalGet(n), 64 * i64::from(n)));
    body.push(set(q, Instr::op2(Op::I64ShrU, LocalGet(k), I64Const(6))));
    body.push(set(s, Instr::op2(Op::I64And, LocalGet(k), I64Const(63))));
    let (along, back) = if left { (Op::I64Shl, Op::I64ShrU) } else { (Op::I64ShrU, Op::I64Shl) };
    // (limb `i` of the operand, and nothing past its ends)
    let limb = |i: Option<u32>| i.filter(|&i| i < n).map_or(I64Const(0), LocalGet);
    body.extend((0..n).map(|i| {
        (0..n).rev().fold(I64Const(0), |others, by| {
            let (main, next) = match left {
                true => (i.checked_sub(by), i.checked_sub(by + 1)),
                false => (Some(i + by), Some(i + by + 1)),
            };
            let out = Instr::op2(back, limb(next), Instr::op2(Op::I64Sub, I64Const(64), LocalGet(s)));
            let comes = Instr::select(out, I64Const(0), Instr::op2(Op::I64Ne, LocalGet(s), I64Const(0)));
            let here = Instr::op2(Op::I64Or, Instr::op2(along, limb(main), LocalGet(s)), comes);
            Instr::select(here, others, Instr::op2(Op::I64Eq, LocalGet(q), I64Const(by.into())))
        })
    }));
}

/// Adds the functions that the compiler adds to a module, after the
/// program's own. Those of wide integers stand in the order that the code of
/// the program calls them, and then `$__mul_hi`, which one of them calls.
/// `first`: the number that the first helper is called by until they have
/// their places.
pub(super) fn add_helpers(module: &mut Module, mut helpers: Vec<Helper>, first: u32) {
    let mut wide: Vec<(usize, Func)> = Vec::new();
    if helpers.iter().any(|helper| matches!(helper, Helper::Wide(..))) {
        let (mut called, mut met) = (Vec::new(), vec![false; helpers.len()]);
        for instr in module.funcs.iter().flat_map(|func| &func.body) {
            instr.walk(&mut |i| {
                let Instr::Call(callee, _) = i else { return };
                let Some(at) = callee.checked_sub(first).map(|at| at as usize) else { return };
                if !std::mem::replace(&mut met[at], true) {
                    called.push(at);
                }
            });
        }
        // (what the one added last calls comes next)
        let mut pending = vec![called];
        while let Some(called) = pending.pop() {
            for at in called {
                let Helper::Wide(n, op) = helpers[at] else { continue };
                if wide.iter().any(|(has, _)| *has == at) {
                    continue;
                }
                let mut inner = Vec::new();
                let func = function(n, op, &mut |helper| {
                    let at = helpers.iter().position(|known| *known == helper).unwrap_or(helpers.len());
                    if at == helpers.len() {
                        helpers.push(helper);
                    }
                    inner.push(at);
                    first + at as u32
                });
                wide.push((at, func));
                pending.push(inner);
            }
        }
    }
    let of_products = helpers.iter().position(|helper| *helper == Helper::MulHi);
    let others = (0..helpers.len()).filter(|&at| !matches!(helpers[at], Helper::Wide(..) | Helper::MulHi));
    let order: Vec<usize> = wide.iter().map(|(at, _)| *at).chain(of_products).chain(others).collect();
    module.funcs.extend(wide.into_iter().map(|(_, func)| func));
    module.funcs.extend(order.iter().filter_map(|&at| {
        Some(match helpers[at] {
            Helper::Wide(..) => return None,
            Helper::MulHi => mul_hi(),
            Helper::CastNot0 => cast_check(None),
            Helper::CastBelow(ty) => cast_check(Some(ty)),
            Helper::CastBelowWide(n) => tested::cast_below(n.into()),
            helper @ (Helper::Fits(_) | Helper::Below | Helper::AtMost) => tested::test(helper),
            Helper::FitsWide(n) => tested::fits_wide(n.into()),
            Helper::Viewed => tested::viewed(),
            Helper::Ended(size) => tested::ended(size),
        })
    }));
    if order.iter().enumerate().all(|(to, &at)| to == at) {
        return;
    }
    let mut to = vec![0; helpers.len()];
    for (place, &at) in order.iter().enumerate() {
        to[at] = first + place as u32;
    }
    for instr in module.funcs.iter_mut().flat_map(|func| &mut func.body) {
        instr.walk_mut(&mut |i| {
            if let Instr::Call(callee, _) = i {
                if let Some(at) = callee.checked_sub(first) {
                    *callee = to[at as usize];
                }
            }
        });
    }
}
