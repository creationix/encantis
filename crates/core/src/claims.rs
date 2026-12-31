//! A build that tests its proofs (`Options::test_proofs`): a net under the
//! range proofs, which knows nothing of how they are made.
//!
//! The checker proves that an index is in range and that a value fits a
//! narrower type, and then nothing is written for it, so a wrong proof is
//! wrong code that says nothing. This pass goes over the finished typed
//! tree and writes out what the tree claims: each claim is a node of its
//! own (`ExprKind::Promised`), which lowering (`lower::tested`) tests with
//! the values the program has when it runs there. Nothing else of the
//! compiler is asked: the index, the length and the value are the ones that
//! run, and only what they are held to is the checker's.
//!
//! The rule is one, and every node is visited by it:
//!
//! - after `expr`, the value of an expression is tested to be of its type:
//!   below the bound of a ranged type, and a number of a narrow type where
//!   it is held with no mask;
//! - `given` tests it to be of the type of the place it is given to: a
//!   parameter, a result, a field, an element, a variable, a store;
//! - an index is tested to be below its length and a range to fit its
//!   sequence, with the length as it is there;
//! - the length of a view is tested against the bytes it is of, and what
//!   `cstr` counts against the elements there;
//! - a number the compiler has for something that runs is tested to be it.
//!
//! A value made of parts (a literal, an `if`) is of its type where its parts
//! are of theirs, so only the parts are tested, and what a call gives is
//! tested where its function returns it. A plain build and a test build do
//! not run the pass: the option alone does.

use std::collections::HashMap;

use num_traits::ToPrimitive;

use crate::sema::consts::Const;
use crate::sema::hir::{Blame, Block, Builtin, Bulk, Claim, Expr, ExprKind, LocalId, Place, Program, Stmt, Target, Test, Ty, Within};
use crate::sema::hir::{Conversion, Func, Taker, When};
use crate::sema::types::{Field, Fields, TyId, TyKind, Types, ValType};

/// The least and the most a value of a scalar type is: none for what is
/// no integer and no bool.
pub fn range(types: &Types, ty: TyId) -> Option<(i128, i128)> {
    if types.is_bool(ty) {
        return Some((0, 1));
    }
    types.int_range(ty)
}

/// The least and the most a register that holds a value of the type has
/// with nothing claimed: the instructions that give a number of it keep it
/// a number of the type without its range.
fn kept(types: &Types, ty: TyId, blame: Blame) -> Option<(i128, i128)> {
    match blame {
        // (the host gives a register whatever it likes)
        Blame::Host if types.int(ty).is_some_and(|(bits, _)| bits >= 32) => range(types, types.base(ty)),
        Blame::Host => (types.val_type(ty) == Some(ValType::I32)).then_some((0, u32::MAX.into())),
        // (a byte loaded as a bool is one only where a bool was stored)
        Blame::Memory if types.is_bool(ty) => Some((0, 255)),
        Blame::Memory | Blame::Proof => range(types, types.base(ty)),
    }
}

/// Whether every number of the one range is in the other.
fn inside(inner: Option<(i128, i128)>, outer: Option<(i128, i128)>) -> bool {
    match (inner, outer) {
        (Some(inner), Some(outer)) => outer.0 <= inner.0 && inner.1 <= outer.1,
        // (an address, a float: nothing is claimed of it)
        _ => true,
    }
}

/// Writes out what a checked program claims.
pub fn claim(program: &mut Program) {
    let mut funcs = std::mem::take(&mut program.funcs);
    let mut signatures = HashMap::new();
    for func in &funcs {
        let params = func.locals[..func.params].iter().map(|local| local.ty).collect();
        signatures.insert(func.id.0, (params, func.result));
    }
    let globals = program.globals.iter().map(|global| (global.ty, global.export.is_some())).collect();
    let mut claims =
        Claims { types: &mut program.types, signatures, globals, locals: Vec::new(), result: TyId::UNIT, asked: HashMap::new() };
    for func in &mut funcs {
        claims.func(func);
    }
    program.funcs = funcs;
}

struct Claims<'a> {
    types: &'a mut Types,
    /// The parameters and the result of each function, by its id
    signatures: HashMap<u32, (Vec<TyId>, TyId)>,
    /// The type of each global, and whether the host can write it
    globals: Vec<(TyId, bool)>,
    /// Of the function gone over: its locals' types, and its result
    locals: Vec<TyId>,
    result: TyId,
    /// What was asked of a type before (`needs`)
    asked: HashMap<(TyId, Blame), bool>,
}

fn says(value: Expr, claim: Claim) -> Expr {
    let (ty, span) = (value.ty.clone(), value.span);
    Expr { kind: ExprKind::Promised { value: Box::new(value), claim, at: span.start }, ty, span }
}

fn wrap(e: &mut Expr, claim: Claim) {
    let value = std::mem::replace(e, Expr::error(e.span));
    *e = says(value, claim);
}

impl Claims<'_> {
    fn func(&mut self, func: &mut Func) {
        self.locals = func.locals.iter().map(|local| local.ty).collect();
        self.result = func.result;
        self.stmts(&mut func.body);
        // What the host gives an exported function is its word. (A call of
        // the program is tested where it is.)
        if func.export.is_some() {
            let given = (0..func.params as u32).filter_map(|i| self.held(LocalId(i), Blame::Host, func.span)).collect::<Vec<_>>();
            func.body.splice(0..0, given);
        }
    }

    /// A statement that tests what a variable holds, where its type claims
    /// something.
    fn held(&mut self, local: LocalId, blame: Blame, span: crate::span::Span) -> Option<Stmt> {
        let ty = self.locals[local.0 as usize];
        self.needs(ty, blame).then(|| {
            Stmt::Expr(says(Expr { kind: ExprKind::Local(local, When::default()), ty: Ty::Is(ty), span }, Claim::Holds(ty, blame)))
        })
    }

    /// Whether a value read as the type is to be tested to be of it.
    fn needs(&mut self, ty: TyId, blame: Blame) -> bool {
        if let Some(&known) = self.asked.get(&(ty, blame)) {
            return known;
        }
        let needs = self.types.layout(ty).iter().any(|&(_, ty)| !inside(kept(self.types, ty, blame), range(self.types, ty)));
        self.asked.insert((ty, blame), needs);
        needs
    }

    /// Whether a value that is of the type `from` is one of `to`.
    fn implied(&self, from: TyId, to: TyId) -> bool {
        // (an address given for a slice, which is no number)
        if from == to || self.types.count(from) != self.types.count(to) {
            return true;
        }
        let (from, to) = (self.types.layout(from), self.types.layout(to));
        from.iter().zip(&to).all(|(from, to)| inside(range(self.types, from.1), range(self.types, to.1)))
    }

    /// An expression, and its value given to a place of a type.
    fn given(&mut self, e: &mut Expr, ty: TyId) {
        self.expr(e);
        if !self.implied(e.ty(), ty) && !self.constant_of(e, ty) {
            wrap(e, Claim::Holds(ty, Blame::Proof));
        }
    }

    /// Whether an expression is a constant that the type holds.
    fn constant_of(&self, e: &Expr, ty: TyId) -> bool {
        let number = match &e.kind {
            ExprKind::Const(Const::Int(n)) => n.to_i128(),
            ExprKind::Const(Const::Bool(b)) => Some(i128::from(*b)),
            ExprKind::Const(Const::Float(_)) => return true,
            ExprKind::Size(n) => Some(i128::from(*n)),
            _ => return false,
        };
        range(self.types, ty).is_none_or(|(least, most)| number.is_some_and(|n| least <= n && n <= most))
    }

    /// The type of the registers an assignment sets.
    fn target(&mut self, target: &Target) -> TyId {
        let root = match target.root {
            Place::Local(local) => self.locals[local.0 as usize],
            Place::Global(global) => self.globals[global.0 as usize].0,
        };
        if target.first == 0 && u64::from(target.count) == self.types.count(root) {
            return root;
        }
        let first = target.first as usize;
        let registers = self.types.layout(root)[first..first + target.count as usize].iter().map(|(_, ty)| *ty).collect();
        self.together(registers)
    }

    /// A type of so many registers, each of its own type.
    fn together(&mut self, registers: Vec<TyId>) -> TyId {
        self.types.tuple(Fields::packed(registers.into_iter().map(|ty| Field { name: None, ty }).collect()))
    }

    fn stmts(&mut self, stmts: &mut Vec<Stmt>) {
        for stmt in stmts {
            self.stmt(stmt);
        }
    }

    fn block(&mut self, block: &mut Block, ty: TyId) {
        self.stmts(&mut block.stmts);
        if let Some(value) = &mut block.value {
            if self.types.is_unit(ty) {
                self.expr(value);
            } else {
                self.given(value, ty);
            }
        }
    }

    fn when(&mut self, when: &mut Option<Expr>) {
        if let Some(cond) = when {
            self.expr(cond);
        }
    }

    fn stmt(&mut self, stmt: &mut Stmt) {
        match stmt {
            Stmt::Set(target, value) | Stmt::Let(target, value) => {
                let ty = self.target(target);
                self.given(value, ty);
            }
            Stmt::Store(place, value) => {
                // (the place is written and not read: its address runs)
                self.children(place);
                let ty = place.ty();
                self.given(value, ty);
            }
            Stmt::Bulk(bulk) => self.bulk(bulk),
            Stmt::Unpack(takers, value) => {
                let ty = self.taken(takers, value.ty());
                self.given(value, ty);
            }
            Stmt::Expr(value) | Stmt::Defer(value) => self.expr(value),
            Stmt::Assert { cond, .. } => self.expr(cond),
            Stmt::If { branches, otherwise } => {
                for (cond, body) in branches {
                    self.expr(cond);
                    self.stmts(body);
                }
                self.stmts(otherwise);
            }
            Stmt::While { cond, body } => {
                self.expr(cond);
                self.stmts(body);
            }
            Stmt::Loop { body, .. } | Stmt::Do { body, .. } => self.stmts(body),
            Stmt::For { count, body, .. } => {
                self.expr(count);
                self.stmts(body);
            }
            Stmt::Each { var, of, address, body, .. } => {
                self.expr(of);
                self.stmts(body);
                if let (Some(var), false) = (*var, *address) {
                    if let Some(test) = self.held(var, Blame::Memory, of.span) {
                        body.insert(0, test);
                    }
                }
            }
            Stmt::Return { value, when } => {
                self.when(when);
                if let Some(value) = value {
                    let result = self.result;
                    self.given(value, result);
                }
            }
            Stmt::Break { when, .. } | Stmt::Continue { when, .. } => self.when(when),
            Stmt::Unreachable => {}
        }
    }

    /// An assignment to a range: what is not tested there is claimed. (The
    /// two ranges are no values that something reads: lowering has their
    /// parts, and tests them.)
    fn bulk(&mut self, bulk: &mut Bulk) {
        self.children(&mut bulk.to);
        let elem = self.types.element(bulk.to.ty());
        match (&bulk.value.kind, elem) {
            (ExprKind::Range { .. }, _) if bulk.copies => self.children(&mut bulk.value),
            // (an array that is copied from where it lies)
            (ExprKind::At { .. }, _) if bulk.copies && self.types.is_array(bulk.value.ty()) => self.children(&mut bulk.value),
            (_, Some(elem)) if !bulk.copies => self.given(&mut bulk.value, elem),
            _ => self.expr(&mut bulk.value),
        }
        let tests = &mut bulk.tests;
        for test in [&mut tests.to, &mut tests.from, &mut tests.lengths, &mut tests.bytes] {
            if *test == Test::Known {
                *test = Test::Claimed;
            }
        }
    }

    /// The type of the places a pattern gives the registers of a value to.
    fn taken(&mut self, takers: &[Taker], value: TyId) -> TyId {
        let own = self.types.layout(value);
        let mut registers = Vec::with_capacity(own.len());
        for taker in takers {
            let own = &own[registers.len()..registers.len() + taker.count as usize];
            match &taker.to {
                // (an address taken for a slice is two registers, and no number)
                Some(target) if target.count == taker.count => {
                    let to = self.target(target);
                    registers.extend(self.types.layout(to).iter().map(|(_, ty)| *ty));
                }
                _ => registers.extend(own.iter().map(|(_, ty)| *ty)),
            }
        }
        self.together(registers)
    }

    /// An expression whose value is tested to be of its type.
    fn expr(&mut self, e: &mut Expr) {
        self.children(e);
        let ty = e.ty();
        let claim = match &e.kind {
            // What is computed is a number of its type: one of a narrow
            // type too, where it is held as it is with no mask
            ExprKind::Builtin(Builtin::Cstr | Builtin::CstrLen, _) => Some(Claim::Ended),
            ExprKind::Neg(_) | ExprKind::Complement(_) | ExprKind::Binary(..) | ExprKind::ShrExact(..) | ExprKind::Builtin(..) => {
                self.computed(ty)
            }
            ExprKind::Convert(Conversion::Widen, _) => None,
            ExprKind::Convert(..) => self.computed(ty),
            // What is read
            ExprKind::Local(..) | ExprKind::Part { .. } => {
                let blame = self.blame(e);
                self.needs(ty, blame).then_some(Claim::Holds(ty, blame))
            }
            ExprKind::Global(..) | ExprKind::At { .. } | ExprKind::Stored | ExprKind::Checked { place: false, .. } => {
                let blame = self.blame(e);
                self.needs(ty, blame).then_some(Claim::Holds(ty, blame))
            }
            // An index that is proven, and a range
            ExprKind::Move { index, within: Some(within), .. } => {
                let known = match (within, &index.kind) {
                    (Within::Length(len), ExprKind::Const(Const::Int(n))) => n.to_i128().is_some_and(|n| 0 <= n && n < i128::from(*len)),
                    _ => false,
                };
                (!known).then_some(Claim::Index)
            }
            // (one of addresses alone, `p[a..b]` of a `[*]T`, is as the
            // program says)
            ExprKind::Range { of, len, .. } => {
                (len.is_some() || matches!(self.types.kind(of.ty()), TyKind::Slice { .. })).then_some(Claim::Range)
            }
            // (the sizes are asked of the two types here, whatever lowering
            // counts with. Seen as elements of one size a slice is itself.)
            ExprKind::View { of, .. } => {
                let size = |ty: TyId| self.types.element(ty).map(|elem| self.types.size(elem));
                match (size(of.ty()), size(ty)) {
                    (Some(from), Some(to)) if from != to => Some(Claim::Viewed { from, to }),
                    _ => None,
                }
            }
            // A constant is looked at here: it is one of its type, or the
            // test of it fails wherever it is computed
            ExprKind::Const(_) | ExprKind::Size(_) => (!self.constant_of(e, ty)).then_some(Claim::Holds(ty, Blame::Proof)),
            ExprKind::Known { number, .. } => {
                let number = match number {
                    Const::Int(n) => n.to_i128(),
                    _ => None,
                };
                match (number, range(self.types, ty)) {
                    (Some(n), Some((least, most))) if n < least || n > most => Some(Claim::Holds(ty, Blame::Proof)),
                    _ => None,
                }
            }
            // A call gives what its function returns, which is tested there
            ExprKind::Call(func, _) => {
                let result = self.signatures[&func.0].1;
                (!self.implied(result, ty)).then_some(Claim::Holds(ty, Blame::Proof))
            }
            // (its parts are tested, or it is a bool that is made here, an
            // address, or a cast that is tested as the program's word)
            ExprKind::If { .. } | ExprKind::Tuple { .. } | ExprKind::Repeat(..) | ExprKind::After(..) => None,
            ExprKind::Not(_) | ExprKind::Compare(..) | ExprKind::And(..) | ExprKind::Or(..) => None,
            ExprKind::Move { within: None, .. } | ExprKind::Checked { place: true, .. } => None,
            ExprKind::Offset { .. } | ExprKind::Data(_) | ExprKind::Cell { .. } | ExprKind::Promised { .. } => None,
            ExprKind::Error | ExprKind::AtFloat => None,
        };
        if let Some(claim) = claim {
            wrap(e, claim);
        }
    }

    /// What is claimed of a number that is computed.
    fn computed(&self, ty: TyId) -> Option<Claim> {
        let narrow = self.types.int(ty).is_some_and(|(bits, _)| bits < 32);
        (narrow || self.types.bound(ty).is_some()).then_some(Claim::Holds(ty, Blame::Proof))
    }

    /// Whose word it is that what is read is of its type.
    fn blame(&self, e: &Expr) -> Blame {
        match &e.kind {
            ExprKind::Part { of, .. } => self.blame(of),
            ExprKind::Global(global, _) if self.globals[global.0 as usize].1 => Blame::Host,
            ExprKind::At { .. } | ExprKind::Stored | ExprKind::Checked { .. } => Blame::Memory,
            _ => Blame::Proof,
        }
    }

    /// What an expression is computed from.
    fn children(&mut self, e: &mut Expr) {
        let ty = e.ty();
        match &mut e.kind {
            ExprKind::Neg(a) | ExprKind::Complement(a) | ExprKind::Not(a) => self.expr(a),
            ExprKind::Offset { base: a, .. } | ExprKind::At { address: a, .. } => self.expr(a),
            ExprKind::Binary(_, a, b)
            | ExprKind::ShrExact(a, b)
            | ExprKind::Compare(_, a, b)
            | ExprKind::And(a, b)
            | ExprKind::Or(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            // (of a value of parts: a literal given its type. A number is
            // tested for the type it is taken to be with nothing written.)
            ExprKind::Convert(how, a) => {
                if *how == Conversion::Widen || self.types.count(ty) > 1 {
                    self.given(a, ty)
                } else {
                    self.expr(a)
                }
            }
            ExprKind::Call(func, args) => {
                let params = self.signatures[&func.0].0.clone();
                for (arg, param) in args.iter_mut().zip(params) {
                    self.given(arg, param);
                }
            }
            ExprKind::Builtin(_, args) => args.iter_mut().for_each(|arg| self.expr(arg)),
            ExprKind::If { branches, otherwise, .. } => {
                for (cond, block) in branches {
                    self.expr(cond);
                    self.block(block, ty);
                }
                if let Some(block) = otherwise {
                    self.block(block, ty);
                }
            }
            ExprKind::Tuple { parts, order, .. } => match self.types.kind(ty).clone() {
                TyKind::Tuple(fields) if fields.len() == parts.len() => {
                    for (i, field) in fields.iter().enumerate() {
                        let part = order.as_ref().map_or(i, |order| order[i] as usize);
                        self.given(&mut parts[part], field.ty);
                    }
                }
                TyKind::Array { elem, .. } => parts.iter_mut().for_each(|part| self.given(part, elem)),
                _ => parts.iter_mut().for_each(|part| self.expr(part)),
            },
            ExprKind::Repeat(element, _) => match *self.types.kind(ty) {
                TyKind::Array { elem, .. } => self.given(element, elem),
                _ => self.expr(element),
            },
            // (of a variable or a part of one, only the part is read)
            ExprKind::Part { of, .. } => match &of.kind {
                ExprKind::Local(..) | ExprKind::Global(..) | ExprKind::Part { .. } => self.children(of),
                _ => self.expr(of),
            },
            ExprKind::After(first, second) => {
                self.expr(first);
                self.given(second, ty);
            }
            // The number is what is written comes to
            ExprKind::Known { number, of, .. } => {
                self.expr(of);
                if let (Const::Int(n), Some(_)) = (number, self.types.int(ty)) {
                    let plain = matches!(of.kind, ExprKind::Size(_) | ExprKind::Const(_));
                    if let (Some(n), false) = (n.to_i128(), plain) {
                        wrap(of, Claim::Is(n as u64));
                    }
                }
            }
            ExprKind::Move { base, index, within, .. } => {
                if *within == Some(Within::Slice) {
                    self.whole_slice(base);
                }
                self.expr(base);
                self.expr(index);
            }
            ExprKind::Checked { of, index, fallback, place, .. } => {
                self.expr(of);
                self.expr(index);
                if *place {
                    self.expr(fallback);
                } else {
                    self.given(fallback, ty);
                }
            }
            ExprKind::View { of, .. } => self.expr(of),
            ExprKind::Range { of, start, end, .. } => {
                self.expr(of);
                for bound in start.iter_mut().chain(end.iter_mut()) {
                    self.expr(bound);
                }
            }
            ExprKind::Cell { stores, .. } => {
                let cell = self.cell(ty);
                for (offset, value) in stores {
                    match (offset, &cell) {
                        (Some(offset), Some(cell)) => {
                            let place = self.stored(cell, *offset, value.ty());
                            self.given(value, place);
                        }
                        _ => self.expr(value),
                    }
                }
            }
            // What a cast says is the program's word, which a test build
            // tests: its value is not of the type by any proof
            ExprKind::Promised { value, .. } => self.children(value),
            ExprKind::Error
            | ExprKind::AtFloat
            | ExprKind::Const(_)
            | ExprKind::Size(_)
            | ExprKind::Local(..)
            | ExprKind::Global(..)
            | ExprKind::Data(_)
            | ExprKind::Stored => {}
        }
    }

    /// The slice whose address a value is, in its place: the length is
    /// read with the address.
    fn whole_slice(&mut self, address: &mut Expr) {
        match &mut address.kind {
            ExprKind::Part { of, index: 0 } if matches!(self.types.kind(of.ty()), TyKind::Slice { .. }) => {
                *address = std::mem::replace(of, Expr::error(address.span));
            }
            // (the address of a slice in memory lies there, and its length
            // after it)
            ExprKind::At { .. } => {
                let TyKind::Many { mutable, to } = *self.types.kind(address.ty()) else { unreachable!("the address of a slice") };
                address.ty = Ty::Is(self.types.slice(mutable, to));
            }
            _ => unreachable!("an index into a slice starts at the slice's address"),
        }
    }

    /// What lies in the cell whose address is of the type: its size, and
    /// the scalar at each place of it, by bytes from its start.
    fn cell(&self, address: TyId) -> Option<(u64, HashMap<u64, TyId>)> {
        let to = match *self.types.kind(address) {
            TyKind::Pointer { to, .. } | TyKind::Many { to, .. } | TyKind::Terminated { elem: to } => to,
            _ => return None,
        };
        let size = self.types.size(to);
        (size > 0).then(|| (size, self.types.layout(to).into_iter().collect()))
    }

    /// The type of what a value is stored to, `offset` bytes from the
    /// start of a cell (of one of its elements, where it is of several).
    fn stored(&mut self, (size, places): &(u64, HashMap<u64, TyId>), offset: u32, value: TyId) -> TyId {
        let registers = self.types.layout(value);
        let there = registers.into_iter().map(|(at, own)| places.get(&((u64::from(offset) + at) % size)).copied().unwrap_or(own));
        let there = there.collect();
        self.together(there)
    }
}
