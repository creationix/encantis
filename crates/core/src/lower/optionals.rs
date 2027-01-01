//! Optionals as wasm (reference 2.5, 4.7, 4.8): what `??`, `if let` and
//! `== none` test, and what a slice variable holds of a range.
//!
//! An optional is an address, and none is 0. But an index, a range or an
//! element's address that is tested in the place it is written in is never
//! made an optional first: whether it is there is whether it fits, one
//! test, and what it is is read only where it does (`tested`).

use super::memory::{is_simple, same_code, sets_local_of, CheckedIndex, RangeParts, Until};
use super::*;
use crate::sema::hir::Reads;

/// A value that is tested for being there.
struct Tested {
    /// What runs first, whatever the test says
    setup: Vec<Instr>,
    /// The test
    fits: Instr,
    /// Its registers, where it is there
    value: Vec<Instr>,
    /// Whether those are locals of the compiler's own that hold it
    held: bool,
}

/// A branch of an `if`: what runs before its test, the test, and its body,
/// with the name an `if let` binds set first.
pub(super) struct Arm {
    pub setup: Vec<Instr>,
    /// None for a branch that is always taken where it is come to
    pub test: Option<Instr>,
    pub body: Vec<Instr>,
    /// The range an `if let` tests, where loops in the body are all that
    /// read it
    range: Option<RangeParts>,
}

/// A slice of which only the elements and their number are read, as a loop
/// reads one: where an empty one starts is never seen, so none of the
/// addresses that a range chooses for one is chosen.
pub(super) struct Elements {
    /// What runs first
    pub setup: Vec<Instr>,
    pub pair: Vec<Instr>,
    /// The range where the slice is one, or is one where it fits and has
    /// no elements where it does not (`tested`)
    pub range: Option<RangeParts>,
    pub tested: bool,
}

impl Elements {
    /// The address and the length, as one value where something runs first.
    pub(super) fn pair(&mut self) -> Vec<Instr> {
        let pair = std::mem::take(&mut self.pair);
        if self.setup.is_empty() {
            return pair;
        }
        let mut body = std::mem::take(&mut self.setup);
        body.extend(pair);
        vec![Instr::Block { label: String::new(), result: vec![ValType::I32, ValType::I32], body }]
    }
}

/// What runs first, and then a value: several expressions for one value.
fn beside(mut setup: Vec<Instr>, value: Instr) -> Instr {
    if setup.is_empty() {
        return value;
    }
    setup.push(value);
    Instr::Beside(setup)
}

impl FuncLower<'_> {
    /// Whether an expression is an optional.
    fn is_optional(&self, e: &Expr) -> bool {
        matches!(e.ty, Ty::Is(ty) if self.program.types.present(ty).is_some())
    }

    /// A value tested in the place it is written in. What it holds goes
    /// into locals named after that place (`word`, and where it is).
    #[inline(never)]
    fn tested(&mut self, (word, at): (&str, u32), value: &Expr) -> Tested {
        let value = written(value);
        match &value.kind {
            // (an element that is an optional itself is there where its
            // index is in range and it is: one value, held)
            ExprKind::Element { of, index, len, size, loads: true } if !self.is_optional(value) => {
                let CheckedIndex { setup, fits, address } = self.checked_index(Some((word, at)), (of, index), known_len(len), *size);
                Tested { setup, fits, value: self.load(value.ty(), address, 0), held: false }
            }
            ExprKind::Element { of, index, len, size, loads: false } => {
                let names = ("addr", self.program.starts(value));
                let CheckedIndex { setup, fits, address } = self.checked_index(Some(names), (of, index), known_len(len), *size);
                Tested { setup, fits, value: vec![address], held: false }
            }
            ExprKind::Range { tested: true, .. } => {
                let mut parts = self.range_parts(value, Until::Read);
                let setup = std::mem::take(&mut parts.setup);
                Tested { setup, fits: parts.fits(), value: vec![parts.present(), parts.count], held: false }
            }
            _ => {
                let mut setup = self.values(value);
                let ptr = self.named_local(format!("__{word}_ptr_{at}"), ValType::I32, at);
                let mut held = vec![Instr::LocalGet(ptr)];
                if self.is_slice(value.ty()) {
                    let len = self.named_local(format!("__{word}_len_{at}"), ValType::I32, at);
                    setup.push(Instr::LocalTake(len));
                    setup.push(Instr::LocalTake(ptr));
                    held.push(Instr::LocalGet(len));
                } else {
                    let address = setup.pop().unwrap_or(Instr::I32Const(0));
                    setup.push(Instr::LocalSet(ptr, Box::new(address)));
                }
                Tested { setup, fits: Instr::LocalGet(ptr), value: held, held: true }
            }
        }
    }

    /// Two slices compared (`==`, `!=`): they are equal where their
    /// addresses and their lengths are. Where one may be none they are also
    /// where both are, whatever length lies beside the address 0.
    #[inline(never)]
    pub(super) fn compare_slices(&mut self, op: BinOp, a: &Expr, b: &Expr) -> Instr {
        let optional = self.is_optional(a) || self.is_optional(b);
        let mut left = self.values(a);
        let right = self.values(b);
        // (the left one is read before the right one runs, which may write it)
        if !matches!(right[..], [Instr::I32Const(_), Instr::I32Const(_)]) {
            left = vec![Instr::Block { label: String::new(), result: vec![ValType::I32; 2], body: left }];
        }
        let mut body = Vec::new();
        let [a, a_len] = self.read_twice(left, &mut body);
        let [b, b_len] = self.read_twice(right, &mut body);
        let mut lengths = Instr::op2(Op::I32Eq, a_len, b_len);
        if optional {
            lengths = Instr::op2(Op::I32Or, Instr::op1(Op::I32Eqz, a.clone()), lengths);
        }
        let equal = Instr::op2(Op::I32And, Instr::op2(Op::I32Eq, a, b), lengths);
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

    /// An element whose index is tested (`ExprKind::Element`) as a value:
    /// none where it is out of range.
    #[inline(never)]
    pub(super) fn element(&mut self, e: &Expr) -> Instr {
        let ExprKind::Element { of, index, len, size, loads } = &e.kind else { unreachable!("an element") };
        let result = self.types_of(e.ty());
        let names = (!loads).then_some(("addr", self.program.starts(e)));
        let CheckedIndex { mut setup, fits, address } = self.checked_index(names, (of, index), known_len(len), *size);
        let then = if *loads { self.load(e.ty(), address, 0) } else { vec![address] };
        let otherwise = result.iter().map(|_| Instr::I32Const(0)).collect();
        let value = Instr::If { label: None, result: result.clone(), cond: Box::new(fits), then, otherwise };
        if setup.is_empty() {
            return value;
        }
        setup.push(value);
        Instr::Block { label: String::new(), result, body: setup }
    }

    /// `x ?? y` (`ExprKind::Coalesce`). Where both lie in memory (`place`)
    /// it is the address of the one it is.
    #[inline(never)]
    pub(super) fn coalesce(&mut self, e: &Expr) -> Instr {
        let ExprKind::Coalesce { of, fallback, place } = &e.kind else { unreachable!("a value or its fallback") };
        let names = ("coal", self.program.starts(e));
        let result = self.types_of(e.ty());
        // (the fallback is written first)
        let otherwise = self.values(fallback);
        let (mut setup, fits, then) = match &of.kind {
            ExprKind::Element { of, index, len, size, .. } if *place => {
                let CheckedIndex { setup, fits, address } = self.checked_index(Some(names), (of, index), known_len(len), *size);
                (setup, fits, vec![address])
            }
            _ => {
                let Tested { setup, fits, value, .. } = self.tested(names, of);
                // (the arms may be taken apart, and with them the `if`)
                (setup, fits, self.all_of_expr(e, value))
            }
        };
        let test = Instr::If { label: None, result: result.clone(), cond: Box::new(fits), then, otherwise };
        if setup.is_empty() {
            return test;
        }
        setup.push(test);
        if *place {
            Instr::Block { label: String::new(), result, body: setup }
        } else {
            Instr::Beside(setup)
        }
    }

    /// `x == none`, and `x != none` where it asks whether it is `there`.
    #[inline(never)]
    pub(super) fn is_none(&mut self, of: &Expr, there: bool) -> Instr {
        // What is no optional is never none: it is computed for what it does
        if !self.is_optional(of) {
            let mut effects = Vec::new();
            self.stmt(&Stmt::Expr(of.clone()), &mut effects);
            return beside(effects, Instr::I32Const(there as i32));
        }
        let value = written(of);
        if matches!(value.kind, ExprKind::Range { tested: true, .. } | ExprKind::Element { loads: false, .. }) {
            let Tested { setup, fits, .. } = self.tested(("addr", self.program.starts(value)), value);
            let present = beside(setup, fits);
            return if there { present } else { Instr::op1(Op::I32Eqz, present) };
        }
        let mut value = self.values(value);
        let address = if !self.is_slice(of.ty()) {
            value.pop().unwrap_or(Instr::I32Const(0))
        } else if self.split(&value, 2) && is_simple(&value[1]) {
            value.swap_remove(0)
        } else {
            value.push(Instr::Drop);
            Instr::Block { label: String::new(), result: vec![ValType::I32], body: value }
        };
        if there {
            Instr::op2(Op::I32Ne, address, Instr::I32Const(0))
        } else {
            Instr::op1(Op::I32Eqz, address)
        }
    }

    // ------------------------------------------------------------- branches

    /// A branch of an `if` whose condition is `cond`. `branch` writes the
    /// block that runs where it holds.
    #[inline(never)]
    pub(super) fn arm(&mut self, cond: &Expr, branch: &mut dyn FnMut(&mut Self) -> Vec<Instr>) -> Arm {
        if let ExprKind::Bind { value, to } = &cond.kind {
            let mut arm = self.let_arm(cond.span.start, value, *to, branch);
            let at = value.span.start;
            self.all_of_statement(at, 0, &mut arm.setup);
            arm.test = arm.test.map(|test| self.of_statement(at, test));
            return arm;
        }
        let test = self.kept(cond);
        let test = Some(self.of_statement(cond.span.start, test));
        Arm { setup: Vec::new(), test, body: branch(self), range: None }
    }

    /// `if let name = value`: the branch runs where the value is there,
    /// with the variable `to` set to what it is.
    fn let_arm(&mut self, at: u32, value: &Expr, to: Option<hir::LocalId>, branch: &mut dyn FnMut(&mut Self) -> Vec<Instr>) -> Arm {
        let value = written(value);
        let reads = to.map_or(Reads::None, |to| self.func.locals[to.0 as usize].reads);
        let names: Vec<u32> = to.map_or(Vec::new(), |to| self.locals[to.0 as usize].clone());
        // A range tested where it is read is bound where it fits, and one
        // that is proven always, with no test
        let tested = matches!(value.kind, ExprKind::Range { tested: true, .. });
        let proven = matches!(value.kind, ExprKind::Range { tested: false, .. }) && to.is_some() && reads != Reads::All;
        if tested || proven {
            return self.range_arm(value, to, tested, reads, &names, branch);
        }
        // (the branch is written first)
        let rest = branch(self);
        let bind = |value: Vec<Instr>, out: &mut Vec<Instr>| {
            if to.is_none() {
                return;
            }
            match (names.as_slice(), value.len()) {
                (&[name], 1) => out.extend(value.into_iter().map(|value| Instr::LocalSet(name, Box::new(value)))),
                _ => {
                    out.extend(value);
                    out.extend(names.iter().rev().map(|&name| Instr::LocalTake(name)));
                }
            }
        };
        let mut body = Vec::new();
        // What is always there is bound, with no test
        if !self.is_optional(value) && !matches!(value.kind, ExprKind::Element { .. }) {
            match to {
                Some(_) => bind(self.values(value), &mut body),
                None => {
                    if !self.discarded(value, true, &mut body) {
                        let count = self.program.types.count(value.ty()) as usize;
                        let value = self.values(value);
                        self.dropped(value, count, &mut body);
                    }
                }
            }
            self.all_binds(value, &mut body);
            body.extend(rest);
            return Arm { setup: Vec::new(), test: None, body, range: None };
        }
        let Tested { setup, fits, value: parts, held } = self.tested(("iflet", at), value);
        if held {
            body.extend(names.iter().zip(parts).map(|(&name, part)| Instr::LocalSet(name, Box::new(part))));
        } else {
            bind(parts, &mut body);
        }
        self.all_binds(value, &mut body);
        body.extend(rest);
        Arm { setup, test: Some(fits), body, range: None }
    }

    /// `if let r = xs[a..b]` (`let_arm`).
    fn range_arm(
        &mut self,
        value: &Expr,
        to: Option<hir::LocalId>,
        tested: bool,
        reads: Reads,
        names: &[u32],
        branch: &mut dyn FnMut(&mut Self) -> Vec<Instr>,
    ) -> Arm {
        // (what the branch changes of it is looked for below)
        let mut range = self.range_parts(value, Until::Held);
        let setup = std::mem::take(&mut range.setup);
        let test = tested.then(|| range.fits());
        let Some(to) = to else {
            return Arm { setup, test, body: branch(self), range: None };
        };
        let pair = vec![if reads == Reads::All { range.present() } else { range.at() }, range.count.clone()];
        // Loops over it read the range's parts where they are, unless
        // something in the branch sets one: it is then written again, with
        // them held, and so is what is in it
        if reads == Reads::Loops && range.walks() && !self.holding {
            let mut bound = Vec::new();
            self.set_to_range(to, &range, pair.clone(), (reads, false, false), &mut bound);
            self.all_binds(value, &mut bound);
            let body = branch(self);
            if ![&range.ptr, &range.start, &range.end].into_iter().any(|part| sets_local_of(&body, part)) {
                let mut named = false;
                for instr in &body {
                    instr.walk(&mut |i| {
                        if let Instr::LocalGet(n) | Instr::LocalSet(n, _) | Instr::LocalTee(n, _) | Instr::LocalTake(n) = i {
                            named |= names.contains(n);
                        }
                    });
                }
                if named {
                    bound.extend(body);
                    return Arm { setup, test, body: bound, range: None };
                }
                return Arm { setup, test, body, range: tested.then_some(range) };
            }
        }
        let around = std::mem::replace(&mut self.holding, true);
        let mut body = Vec::new();
        self.set_to_range(to, &range, pair, (reads, true, false), &mut body);
        self.all_binds(value, &mut body);
        body.extend(branch(self));
        self.holding = around;
        Arm { setup, test, body, range: None }
    }

    /// The branches of an `if`, tried in turn (reference 11.3).
    pub(super) fn chain(&mut self, mut arms: Vec<Arm>, mut otherwise: Vec<Instr>, result: Vec<ValType>) -> Vec<Instr> {
        // A branch that is one loop over the range it is for is that loop,
        // with the range tested once: there is no pass where it is none or
        // empty
        if let (true, [Arm { range: Some(range), body, setup, .. }]) = (otherwise.is_empty(), arms.as_mut_slice()) {
            let walked = range.is_walked();
            if let (1, Some(Instr::If { label: Some(label), cond, .. })) = (body.len(), body.first_mut().map(Instr::bare_mut)) {
                if label == "break" && same_code(cond, &walked) {
                    **cond = range.fits_walked();
                    setup.append(body);
                    return std::mem::take(setup);
                }
            }
        }
        // A branch that is always taken is the else of those before it
        if let Some(at) = arms.iter().position(|arm| arm.test.is_none()) {
            let Arm { setup, body, .. } = arms.swap_remove(at);
            arms.truncate(at);
            otherwise = setup;
            otherwise.extend(body);
        }
        let tests = arms.into_iter().map(|Arm { mut setup, test, body, .. }| {
            let test = test.expect("a branch that is always taken is no test");
            if setup.is_empty() {
                return (test, body);
            }
            setup.push(test);
            (Instr::Seq(1, setup), body)
        });
        self.test_chain(tests.collect(), otherwise, result)
    }

    // ------------------------------------------------- the elements of a slice

    /// What the elements of a slice are read from (`Elements`).
    #[inline(never)]
    pub(super) fn elements_of(&mut self, e: &Expr) -> Elements {
        let e = written(e);
        match &e.kind {
            ExprKind::Range { tested: false, .. } => {
                let mut range = self.range_parts(e, Until::Read);
                let setup = std::mem::take(&mut range.setup);
                Elements { setup, pair: vec![range.at(), range.count.clone()], range: Some(range), tested: false }
            }
            ExprKind::Coalesce { of, fallback, .. } if matches!(written(of).kind, ExprKind::Range { tested: true, .. }) => {
                let mut range = self.range_parts(written(of), Until::Read);
                let setup = std::mem::take(&mut range.setup);
                let other = self.elements_of(fallback).pair();
                // A fallback of no elements, whatever its address: a length
                // of 0, or that of the slice itself, which `xs[1..]` does
                // not fit only where it has none
                let none = self.split(&other, 2) && is_droppable(&other[0]) && {
                    let whole = |len: &Instr| range.known_start == Some(1) && same_code(&other[1], len) && same_code(&range.end, len);
                    matches!(other[1], Instr::I32Const(0)) || range.len.as_ref().is_some_and(whole)
                };
                let (at, count, fits) = (range.at(), range.count.clone(), range.fits());
                if none {
                    let count = Instr::select(count, Instr::I32Const(0), fits);
                    return Elements { setup, pair: vec![at, count], range: Some(range), tested: true };
                }
                let result = vec![ValType::I32, ValType::I32];
                let value = Instr::If { label: None, result, cond: Box::new(fits), then: vec![at, count], otherwise: other };
                Elements { setup, pair: vec![value], range: None, tested: false }
            }
            _ => Elements { setup: Vec::new(), pair: self.values(e), range: None, tested: false },
        }
    }

    /// Sets a slice variable to a range that fits, as far as what sees it
    /// reads it: where only loops do, they walk the range itself
    /// (`each_loop`), by its parts as they are here, `held` in locals that
    /// nothing after sets.
    pub(super) fn set_to_range(
        &mut self,
        to: hir::LocalId,
        range: &RangeParts,
        pair: Vec<Instr>,
        (reads, held, tested): (Reads, bool, bool),
        out: &mut Vec<Instr>,
    ) {
        let regs = Registers::of(self.locals[to.0 as usize].clone());
        self.set_registers(&regs, pair, out);
        if reads != Reads::Loops || !range.walks() {
            return;
        }
        let mut hold = |lower: &mut Self, code: &Instr| {
            if !held || matches!(code, Instr::I32Const(_)) {
                return code.clone();
            }
            let local = lower.scratch_local(ValType::I32);
            out.push(Instr::LocalSet(local, Box::new(code.clone())));
            Instr::LocalGet(local)
        };
        let (ptr, start, end) = (hold(self, &range.ptr), hold(self, &range.start), hold(self, &range.end));
        let len = match &range.len {
            Some(len) if tested => Some(if same_code(len, &range.end) { end.clone() } else { hold(self, len) }),
            _ => None,
        };
        let count = range.count.clone();
        let held = RangeParts { setup: Vec::new(), ptr, len, start, end, count, known_start: range.known_start, size: range.size };
        self.ranges.insert(to.0, (held, tested));
    }

    /// A value that `_` takes, where it is read no more than it has to be:
    /// of a proven range what its slice and its bounds do, and of an
    /// element at a proven index what its address does, where it is data's
    /// own, which no load of traps, or where nothing asks for it
    /// (`unloaded`). Whether it is one of those.
    pub(super) fn discarded(&mut self, e: &Expr, unloaded: bool, out: &mut Vec<Instr>) -> bool {
        match &written(e).kind {
            ExprKind::Range { of, start, end, tested: false, .. } => {
                for part in [Some(of), start.as_ref(), end.as_ref()].into_iter().flatten() {
                    self.stmt(&Stmt::Expr((**part).clone()), out);
                }
                true
            }
            ExprKind::At { address, .. } if self.data_element(address) || (unloaded && self.indexed_element(address)) => {
                let address = self.address(address);
                effects_of(address, out);
                true
            }
            _ => false,
        }
    }

    /// Whether an address is that of an element at an index that is proven.
    fn indexed_element(&self, address: &Expr) -> bool {
        matches!(&address.kind, ExprKind::Move { base, picked: true, .. }
            if !matches!(self.program.types.kind(base.ty()), TyKind::Many { .. }))
    }
}
