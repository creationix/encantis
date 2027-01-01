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
//! - a number the compiler has for something that runs is tested to be it;
//! - an optional that is read as what it is of is tested not to be none;
//! - a field that is read out of an enum is tested to be of the variant
//!   that its tag says, and a branch that is taken with no test, as the
//!   last one of a chain that names every variant, to be the one;
//! - the address of data is of the type the data is laid out as, wherever
//!   the program or other data names it, and what is stored into a literal
//!   lies inside it. No number that runs is needed to see that, so it is
//!   seen here, and what is false is said where the address is used.
//!
//! What the program tests by itself claims nothing: an index or a range
//! that an `if let` or a `??` tests, an optional that one of them binds.
//!
//! A value made of parts (a literal, an `if`) is of its type where its parts
//! are of theirs, so only the parts are tested, and what a call gives is
//! tested where its function returns it. A plain build and a test build do
//! not run the pass: the option alone does.

use std::collections::{HashMap, HashSet};

use num_traits::ToPrimitive;

use crate::sema::consts::Const;
use crate::sema::hir::{calls_among, part_of, Conversion, DataId, Datum, Func, Init, Lay, Mislaid, Taker, When};
use crate::sema::hir::{Blame, Block, Builtin, Bulk, Claim, Expr, ExprKind, LocalId, Place, Program, Stmt, Target, Test, Ty, Within};
use crate::sema::types::{Field, Fields, TyId, TyKind, Types, ValType};
use crate::sema::worked::Worked;

/// The least and the most a value of a scalar type is: none for what is
/// no integer and no bool.
pub fn range(types: &Types, ty: TyId) -> Option<(i128, i128)> {
    if types.is_bool(ty) {
        return Some((0, 1));
    }
    types.int_range(ty)
}

/// What one register of a value is.
#[derive(Clone, Copy, Debug)]
pub enum Register {
    /// A scalar of the type
    Scalar(TyId),
    /// The tag of an enum: the number of one of its variants
    Tag(TyId),
    /// A slot of an enum's payload, whose type the tag says
    /// (`payload_asked`), or a part of an address or of a slice, of which
    /// nothing is claimed as a number
    Any,
}

/// Each register of a value of the type, in order.
pub fn registers(types: &Types, ty: TyId) -> Vec<Register> {
    let mut out = Vec::new();
    for (_, ty) in types.leaves(ty) {
        match types.held(ty) {
            TyKind::Enum(_) => {
                out.push(Register::Tag(ty));
                out.extend(types.slots(ty).iter().map(|_| Register::Any));
            }
            TyKind::Slice { .. } => out.extend([Register::Any; 2]),
            _ => out.push(Register::Scalar(ty)),
        }
    }
    out
}

/// The least and the most a register is that is what is claimed of it.
pub fn range_of(types: &Types, register: Register) -> Option<(i128, i128)> {
    match register {
        Register::Scalar(ty) => range(types, ty),
        Register::Tag(ty) => Some((0, types.variants(ty).map_or(0, <[_]>::len) as i128 - 1)),
        Register::Any => None,
    }
}

/// The least and the most a register has with nothing claimed: the
/// instructions that give a number of a type keep it a number of the type
/// without its range.
fn kept(types: &Types, register: Register, blame: Blame) -> Option<(i128, i128)> {
    let ty = match (register, blame) {
        (Register::Scalar(ty), _) => ty,
        // (the program makes no tag but a variant's)
        (Register::Tag(_), Blame::Proof) | (Register::Any, _) => return range_of(types, register),
        (Register::Tag(ty), Blame::Memory | Blame::Host) => types.tag(ty),
    };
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

/// Whether a register is to be tested to be what is claimed of it.
pub fn asked(types: &Types, register: Register, blame: Blame) -> bool {
    !inside(kept(types, register, blame), range_of(types, register))
}

/// Whether what one of the variants of an enum holds is to be tested.
fn payload_asked(types: &Types, register: Register, blame: Blame) -> bool {
    let Register::Tag(ty) = register else { return false };
    let payloads = types.variants(ty).unwrap_or_default().iter().filter_map(|variant| variant.payload);
    let mut registers = payloads.flat_map(|payload| registers(types, payload));
    registers.any(|register| asked(types, register, blame) || payload_asked(types, register, blame))
}

/// Writes out what a checked program claims.
pub fn claim(program: &mut Program) {
    let mut funcs = std::mem::take(&mut program.funcs);
    let mut signatures = HashMap::new();
    for func in &funcs {
        let params = func.locals[..func.params].iter().map(|local| local.ty).collect();
        signatures.insert(func.id.0, (params, func.result));
    }
    let mut hosted = HashSet::new();
    for func in program.imports.iter().filter_map(|import| import.func()) {
        signatures.insert(func.id.0, (func.params.iter().map(|(_, ty)| *ty).collect(), func.result));
        hosted.insert(func.id.0);
    }
    let globals = program.globals.iter().map(|global| (global.ty, global.export.is_some() || global.from_host)).collect();
    let mislaid = Named::of(&program.types, &program.data);
    let set = program.globals.iter().map(|global| mislaid.in_global(&program.types, &program.data, global.ty, &global.value)).collect();
    let mut claims = Claims {
        types: &mut program.types,
        data: &program.data,
        mislaid,
        signatures,
        hosted,
        globals,
        set,
        locals: Vec::new(),
        result: TyId::UNIT,
        asked: HashMap::new(),
    };
    let whole = calls_among(&funcs);
    for (func, _) in funcs.iter_mut().zip(whole).filter(|(_, whole)| *whole) {
        claims.func(func);
    }
    program.funcs = funcs;
}

/// Of each of the data: the first address in it, or in what it names, that
/// is of another type than the data there.
struct Named(Vec<Option<Mislaid>>);

impl Named {
    fn of(types: &Types, data: &[Datum]) -> Named {
        let mut wrong: Vec<Option<Mislaid>> = vec![None; data.len()];
        let mut named_by: Vec<Vec<usize>> = vec![Vec::new(); data.len()];
        for (id, datum) in data.iter().enumerate() {
            let mut addresses = Vec::new();
            held_by(&datum.bytes, 0, &mut addresses);
            for (at, named, more) in addresses {
                named_by[named.0 as usize].push(id);
                let as_given = address_at(types, datum, at);
                wrong[id] = wrong[id].or_else(|| as_given.and_then(|ty| given_as(types, data, named, more, ty)));
            }
        }
        let mut todo: Vec<usize> = (0..data.len()).filter(|&id| wrong[id].is_some()).collect();
        while let Some(id) = todo.pop() {
            for &holder in &named_by[id] {
                if wrong[holder].is_none() {
                    wrong[holder] = wrong[id];
                    todo.push(holder);
                }
            }
        }
        Named(wrong)
    }

    /// The address of data, `more` bytes on, as a value of a type.
    fn at(&self, types: &Types, data: &[Datum], id: DataId, more: u64, ty: TyId) -> Option<Mislaid> {
        given_as(types, data, id, more, ty).or(self.0[id.0 as usize])
    }

    /// The addresses a global starts with, by what each of its registers
    /// has: of an enum, those of the variant its tag names.
    fn in_global(&self, types: &Types, data: &[Datum], ty: TyId, value: &[Init]) -> Option<Mislaid> {
        let mut first = 0;
        types.leaves(ty).into_iter().find_map(|(_, ty)| {
            // (one of the host has no value here)
            let own = value.get(first..)?;
            first += types.count(ty) as usize;
            match (own.first()?, types.variants(ty)) {
                (Init::Address(id, more), None) => self.at(types, data, *id, u64::from(*more), ty),
                // (in a slot that holds other numbers too)
                (Init::Worked(Worked::Slot(of, ..)), None) => match **of {
                    Worked::Address(id, more) => self.at(types, data, id, u64::from(more), ty),
                    _ => None,
                },
                (Init::Const(Const::Int(tag)), Some(variants)) => {
                    let payload = variants.get(tag.to_usize()?)?.payload?;
                    self.in_global(types, data, payload, &own[1..])
                }
                _ => None,
            }
        })
    }
}

/// The addresses of data that bytes hold: where each lies, the data, and
/// how many bytes on from it. (The copies of a repeat are alike.)
fn held_by(bytes: &Lay, at: u64, out: &mut Vec<(u64, DataId, u64)>) {
    match bytes {
        Lay::Address(id, more) | Lay::Copy(id, more) => out.push((at, *id, u64::from(*more))),
        Lay::Seq(parts) => {
            parts.iter().fold(at, |at, part| {
                held_by(part, at, out);
                at + part.size()
            });
        }
        Lay::Repeat(of, n) if *n > 0 => held_by(of, at, out),
        Lay::Repeat(..) | Lay::Bytes(_) | Lay::Zeros(_) | Lay::Worked(..) => {}
    }
}

/// The number that lies in so many bytes, where they hold one.
fn number_at(bytes: &Lay, at: u64, size: u64) -> Option<u64> {
    match bytes {
        Lay::Bytes(bytes) => {
            let bytes = bytes.get(at as usize..(at + size) as usize)?;
            Some(bytes.iter().rev().fold(0, |number, byte| number << 8 | u64::from(*byte)))
        }
        Lay::Zeros(n) => (at + size <= *n).then_some(0),
        Lay::Seq(parts) => {
            let mut start = 0;
            parts.iter().find_map(|part| {
                let own = at.checked_sub(start).filter(|own| own + size <= part.size());
                start += part.size();
                number_at(part, own?, size)
            })
        }
        Lay::Repeat(of, _) if of.size() > 0 => number_at(of, at % of.size(), size),
        Lay::Repeat(..) | Lay::Address(..) | Lay::Copy(..) | Lay::Worked(..) => None,
    }
}

/// A part of what data is laid out as: its type, and the byte it starts at.
type Part = (TyId, u64);

/// The field or the element that holds the byte `at` of data, inside a part
/// of it that does. (What an enum holds is of the variant its tag names.)
fn inward(types: &Types, bytes: &Lay, (ty, start): Part, at: u64) -> Option<Part> {
    let fields = |ty: TyId, start: u64| {
        let fields = types.fields(ty)?.iter().enumerate().map(|(i, field)| (field.ty, start + types.offset_of(ty, i)));
        let mut holding = fields.filter(|&(part, start)| start <= at && at < start + types.size(part).number());
        holding.next()
    };
    match types.kind(ty) {
        TyKind::Array { elem, .. } => {
            let each = types.size(*elem).number();
            (each > 0).then(|| (*elem, at - (at - start) % each))
        }
        TyKind::Tuple(_) => fields(ty, start),
        TyKind::Enum(variants) => {
            let size = types.size(types.tag(ty)).number();
            let payload = variants.get(number_at(bytes, start, size)? as usize)?.payload?;
            fields(payload, start + size)
        }
        _ => None,
    }
}

/// The pointer or the slice that lies at the byte `at` of data.
fn address_at(types: &Types, datum: &Datum, at: u64) -> Option<TyId> {
    let mut place = (datum.ty, 0);
    while let Some(inner) = inward(types, &datum.bytes, place, at) {
        place = inner;
    }
    (place.1 == at && types.takes_pointer(place.0)).then_some(place.0)
}

/// The address of data, `at` bytes on, given as a pointer or a slice: what
/// is wrong with that, where what it points to does not lie there. (What a
/// cast or a view reads as another type is the program's word.)
fn given_as(types: &Types, data: &[Datum], id: DataId, at: u64, ty: TyId) -> Option<Mislaid> {
    let datum = &data[id.0 as usize];
    let written = types.writable(ty);
    let (to, several) = match *types.held(ty) {
        TyKind::Pointer { to, .. } => (to, false),
        TyKind::Many { to: of, .. } | TyKind::Terminated { elem: of } | TyKind::Slice { of, .. } => (of, true),
        _ => return None,
    };
    // An array is also as many of the elements of a longer one
    let lies = |of: TyId, on: u64| match (types.kind(of), types.kind(to)) {
        _ if !several && on == 0 && types.reads_as(of, to, written) => true,
        (TyKind::Array { elem, .. }, _) if types.size(*elem).number() == 0 || !on.is_multiple_of(types.size(*elem).number()) => false,
        (TyKind::Array { elem, .. }, _) if several => types.reads_as(*elem, to, written),
        (TyKind::Array { elem, .. }, TyKind::Array { elem: read, .. }) => {
            types.reads_as(*elem, *read, written) && on + types.size(to).number() <= types.size(of).number()
        }
        _ => false,
    };
    let mut place = Some((datum.ty, 0));
    while place.is_some_and(|(of, start)| !lies(of, at - start)) {
        place = place.and_then(|place| inward(types, &datum.bytes, place, at));
    }
    // (nothing is read of what has no bytes)
    let as_laid = place.is_some() || datum.viewed || types.size(to).number() == 0;
    let bytes = datum.bytes.size();
    (!as_laid || types.size(datum.ty).number() != bytes).then_some(Mislaid { ty, laid: datum.ty, bytes, stored: false })
}

/// What is stored into a literal, each part `offset` bytes into it, where
/// one does not lie inside it on a number of its own size.
fn stored_out(types: &Types, datum: &Datum, stores: &[(Option<u32>, Expr)]) -> Option<Mislaid> {
    let places: HashMap<u64, TyId> = types.layout(datum.ty).into_iter().collect();
    let within = |offset: u32, value: TyId| {
        let mut registers = types.layout(value).into_iter();
        registers.all(|(at, own)| {
            let there = places.get(&(u64::from(offset) + at));
            there.is_some_and(|&there| types.size(there) == types.size(own) && types.val_type(there) == types.val_type(own))
        })
    };
    let out = stores.iter().find(|(offset, value)| offset.is_some_and(|offset| !within(offset, value.ty())))?;
    Some(Mislaid { ty: out.1.ty(), laid: datum.ty, bytes: datum.bytes.size(), stored: true })
}

struct Claims<'a> {
    types: &'a mut Types,
    data: &'a [Datum],
    mislaid: Named,
    /// The parameters and the result of each function, by its id
    signatures: HashMap<u32, (Vec<TyId>, TyId)>,
    /// The functions among them that the host gives
    hosted: HashSet<u32>,
    /// The type of each global, and whether the host can write it
    globals: Vec<(TyId, bool)>,
    /// An address it starts with that is of another type than the data
    /// there
    set: Vec<Option<Mislaid>>,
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
        let types = &*self.types;
        let needs = registers(types, ty).into_iter().any(|register| asked(types, register, blame) || payload_asked(types, register, blame));
        self.asked.insert((ty, blame), needs);
        needs
    }

    /// Whether a value that is of the type `from` is one of `to`.
    fn implied(&self, from: TyId, to: TyId) -> bool {
        let types = &*self.types;
        // (what is given for nothing, and an address for a slice, is no
        // number: nothing is claimed of it)
        from == to
            || types.parts_given(from, to).into_iter().all(|(from, to)| {
                let from = from.map_or(Vec::new(), |from| registers(types, from));
                let claimed = registers(types, to).into_iter().enumerate();
                let of = |register| range_of(types, register);
                claimed.into_iter().all(|(i, to)| of(to).is_none() || from.get(i).is_some_and(|&from| inside(of(from), of(to))))
            })
    }

    /// Whether a value of the type `from` may be none, and is read as one
    /// of `to`, which never is.
    fn resolves(&self, from: TyId, to: TyId) -> bool {
        self.types.present(from).is_some() && self.types.present(to).is_none()
    }

    /// The type that the place a value is read from has, where the
    /// expression is a variable or a part of one: what is known of a
    /// variable there may give the expression another.
    fn declared(&self, e: &Expr) -> TyId {
        match &e.kind {
            ExprKind::Local(local, _) => self.locals[local.0 as usize],
            ExprKind::Global(global, _) => self.globals[global.0 as usize].0,
            ExprKind::Part { of, index } => match self.types.kind(self.declared(of)) {
                TyKind::Tuple(fields) => fields[*index as usize].ty,
                TyKind::Array { elem, .. } => *elem,
                _ => e.ty(),
            },
            _ => e.ty(),
        }
    }

    /// An expression, and its value given to a place of a type.
    fn given(&mut self, e: &mut Expr, ty: TyId) {
        self.expr(e);
        if self.resolves(e.ty(), ty) {
            wrap(e, Claim::There);
        } else if !self.implied(e.ty(), ty) && !self.constant_of(e, ty) {
            wrap(e, Claim::Holds(ty, Blame::Proof));
        }
    }

    /// An expression, and its value written to a place in memory of a type.
    /// An enum that lies in memory is copied from there with all its bytes,
    /// whatever its tag: that is read where the copy is.
    fn placed(&mut self, e: &mut Expr, ty: TyId) {
        if matches!(e.kind, ExprKind::At { .. }) && self.types.holds_enum(ty) && self.implied(e.ty(), ty) {
            self.children(e);
        } else {
            self.given(e, ty);
        }
    }

    /// Whether an expression is a constant that the type holds.
    fn constant_of(&self, e: &Expr, ty: TyId) -> bool {
        let number = match &e.kind {
            ExprKind::Const(Const::Int(n)) => n.to_i128(),
            ExprKind::Const(Const::Bool(b)) => Some(i128::from(*b)),
            ExprKind::Const(Const::Float(_)) => return true,
            ExprKind::Size(n) => Some(i128::from(n.number())),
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
        let parts = self.parts(root, target.first, target.count);
        self.together(parts)
    }

    /// The leaves that are the `count` registers from `first` on of a value
    /// of the type.
    fn parts(&self, ty: TyId, first: u32, count: u32) -> Vec<TyId> {
        let mut at = 0;
        let mut parts = Vec::new();
        for (_, ty) in self.types.leaves(ty) {
            if (u64::from(first)..u64::from(first) + u64::from(count)).contains(&at) {
                parts.push(ty);
            }
            at += self.types.count(ty);
        }
        parts
    }

    /// A type of so many values, each of its own type: of one, that type.
    fn together(&mut self, parts: Vec<TyId>) -> TyId {
        if let [part] = parts[..] {
            return part;
        }
        self.types.tuple(Fields::packed(parts.into_iter().map(|ty| Field { name: None, ty }).collect()))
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
                self.placed(value, ty);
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
                    let bound = self.cond(cond);
                    self.stmts(body);
                    body.splice(0..0, bound);
                }
                self.stmts(otherwise);
            }
            Stmt::While { cond, body } => {
                let bound = self.cond(cond);
                self.stmts(body);
                body.splice(0..0, bound);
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
            Stmt::Known(cond) => {
                self.expr(cond);
                let cond = std::mem::replace(cond, Expr::error(cond.span));
                *stmt = Stmt::Expr(says(cond, Claim::Is(1)));
            }
            // (it is come to only where a tag is no variant's, which is
            // said where the tag is read)
            Stmt::NoVariant | Stmt::Unreachable | Stmt::At(_) => {}
        }
    }

    /// The condition of a branch, and what its body begins with: the test
    /// of what an `if let` bound to an element, which is read where it is
    /// known to be there.
    fn cond(&mut self, cond: &mut Expr) -> Option<Stmt> {
        self.expr(cond);
        match &cond.kind {
            ExprKind::Bind { value, to: Some(to) } if matches!(value.kind, ExprKind::Element { .. }) => {
                self.held(*to, Blame::Memory, value.span)
            }
            _ => None,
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
        let mut first = 0;
        let mut parts = Vec::with_capacity(takers.len());
        for taker in takers {
            match &taker.to {
                // (an address taken for a slice is two registers, and no number)
                Some(target) if target.count == taker.count => parts.push(self.target(target)),
                _ => parts.extend(self.parts(value, first, taker.count)),
            }
            first += taker.count;
        }
        self.together(parts)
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
            ExprKind::Global(global, _) if self.set[global.0 as usize].is_some() => self.set[global.0 as usize].map(Claim::Laid),
            // What is read. (A variable that is an optional is one of what
            // it is of where it is known to be there.)
            ExprKind::Local(..) | ExprKind::Part { .. } | ExprKind::Global(..) if self.resolves(self.declared(e), ty) => Some(Claim::There),
            ExprKind::Local(..)
            | ExprKind::Part { .. }
            | ExprKind::Global(..)
            | ExprKind::At { .. }
            | ExprKind::Stored
            | ExprKind::Coalesce { place: false, .. } => {
                let blame = self.blame(e);
                self.needs(ty, blame).then_some(Claim::Holds(ty, blame))
            }
            // A field of the variant that a pattern named: the tag says so
            // where it is read
            ExprKind::Payload { of, variant, .. } => {
                let (span, of) = (e.span, of.clone());
                // (what the program puts into an enum is tested there, and
                // what it reads from memory where it is read)
                let blame = self.blame(&of);
                let tag = says(Expr { kind: ExprKind::Tag(of), ty: Ty::Is(TyId::U32), span }, Claim::Tag(Some(*variant), Blame::Proof));
                if self.needs(ty, blame) {
                    wrap(e, Claim::Holds(ty, blame));
                }
                let read = std::mem::replace(e, Expr::error(span));
                *e = Expr { kind: ExprKind::After(Box::new(tag), Box::new(read)), ty: Ty::Is(ty), span };
                None
            }
            // (one held in a variable was tested where it was read)
            ExprKind::Tag(of) => {
                let blame = self.blame(of);
                self.needs(of.ty(), blame).then_some(Claim::Tag(None, blame))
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
            ExprKind::Range { of, len, tested: false, .. } => {
                (len.is_some() || matches!(self.types.kind(of.ty()), TyKind::Slice { .. })).then_some(Claim::Range)
            }
            // (the sizes are asked of the two types here, whatever lowering
            // counts with. Seen as elements of one size a slice is itself.)
            ExprKind::View { of, .. } => {
                let size = |ty: TyId| self.types.element(ty).map(|elem| self.types.size(elem).number());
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
            // A call gives what its function returns, which is tested there,
            // but for one of the host, whose word it is
            ExprKind::Call(func, _) => {
                let (result, hosted) = (self.signatures[&func.0].1, self.hosted.contains(&func.0));
                if !self.implied(result, ty) {
                    Some(Claim::Holds(ty, Blame::Proof))
                } else {
                    (hosted && self.needs(ty, Blame::Host)).then_some(Claim::Holds(ty, Blame::Host))
                }
            }
            // (its parts are tested, or it is a bool that is made here, an
            // address, or a cast that is tested as the program's word)
            ExprKind::If { .. } | ExprKind::Tuple { .. } | ExprKind::Repeat(..) | ExprKind::After(..) => None,
            ExprKind::Not(_) | ExprKind::Compare(..) | ExprKind::And(..) | ExprKind::Or(..) => None,
            ExprKind::Variant { .. } | ExprKind::Held { .. } => None,
            ExprKind::Move { within: None, .. } | ExprKind::Coalesce { place: true, .. } => None,
            // (tested where it runs: what is read of it then is claimed by
            // what it is in, a `Coalesce` or the branch of a `Bind`)
            ExprKind::Element { .. } | ExprKind::Range { tested: true, .. } => None,
            ExprKind::Bind { .. } | ExprKind::IsNone { .. } => None,
            // (a none that stands for a plain pointer or slice is a value it
            // cannot have)
            ExprKind::None => self.types.present(ty).is_none().then_some(Claim::There),
            ExprKind::Data(id) => self.mislaid.at(self.types, self.data, *id, 0, ty).map(Claim::Laid),
            ExprKind::Cell { data, stores } => {
                let out = stored_out(self.types, &self.data[data.0 as usize], stores);
                out.or_else(|| self.mislaid.at(self.types, self.data, *data, 0, ty)).map(Claim::Laid)
            }
            // (a part of data that has a place: of what it is an address of)
            ExprKind::Offset { base, offset } => match base.kind {
                ExprKind::Data(id) => self.mislaid.at(self.types, self.data, id, u64::from(*offset), ty).map(Claim::Laid),
                _ => None,
            },
            ExprKind::Promised { .. } => None,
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
            ExprKind::At { .. } | ExprKind::Stored | ExprKind::Coalesce { .. } => Blame::Memory,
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
                    let bound = self.cond(cond);
                    self.block(block, ty);
                    block.stmts.splice(0..0, bound);
                }
                if let Some(block) = otherwise {
                    self.block(block, ty);
                }
            }
            ExprKind::Tuple { parts, order, .. } => match self.types.kind(ty).clone() {
                TyKind::Tuple(fields) if fields.len() == parts.len() => {
                    for (i, field) in fields.iter().enumerate() {
                        self.given(&mut parts[part_of(order, i)], field.ty);
                    }
                }
                TyKind::Array { elem, .. } => parts.iter_mut().for_each(|part| self.given(part, elem)),
                // (a slice that may be none is none by its address, which
                // an optional pointer gives it as it is)
                _ if self.types.present(ty).is_some() => parts.iter_mut().for_each(|part| match part.kind {
                    ExprKind::Local(..) | ExprKind::Part { .. } | ExprKind::Global(..) if self.resolves(self.declared(part), part.ty()) => {
                        self.children(part)
                    }
                    _ => self.expr(part),
                }),
                _ => parts.iter_mut().for_each(|part| self.expr(part)),
            },
            ExprKind::Repeat(element, ..) => match *self.types.kind(ty) {
                TyKind::Array { elem, .. } => self.given(element, elem),
                _ => self.expr(element),
            },
            // (of a variable or a part of one, only the part is read: but
            // the address or the length of an optional slice that is known
            // to be there is one of what is there)
            ExprKind::Part { of, .. } => match &of.kind {
                ExprKind::Local(..) | ExprKind::Global(..) | ExprKind::Part { .. } if !self.resolves(self.declared(of), of.ty()) => {
                    self.children(of)
                }
                _ => self.expr(of),
            },
            // (an enum that is taken apart is a variable or a part of one)
            ExprKind::Tag(of) | ExprKind::Payload { of, .. } => self.children(of),
            ExprKind::Variant { index, parts, order } => {
                let payload = self.types.variants(ty).and_then(|variants| variants[*index as usize].payload);
                let fields = payload.and_then(|payload| self.types.fields(payload)).unwrap_or_default().to_vec();
                for (i, field) in fields.iter().enumerate() {
                    self.given(&mut parts[part_of(order, i)], field.ty);
                }
            }
            ExprKind::Held { local, value, then } => {
                let held = self.locals[local.0 as usize];
                self.given(value, held);
                self.expr(then);
            }
            ExprKind::Element { of, index, .. } => {
                self.expr(of);
                self.expr(index);
            }
            ExprKind::IsNone { of, .. } => self.expr(of),
            // (an optional is tested here, and what is there is given)
            ExprKind::Bind { value, to } => match to {
                Some(to) if self.types.present(value.ty()).is_none() => {
                    let to = self.locals[to.0 as usize];
                    self.given(value, to);
                }
                _ => self.expr(value),
            },
            ExprKind::Coalesce { of, fallback, place } => {
                self.expr(of);
                if *place {
                    self.expr(fallback);
                } else {
                    self.given(fallback, ty);
                }
            }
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
            ExprKind::View { of, .. } => self.expr(of),
            ExprKind::Range { of, start, end, .. } => {
                self.expr(of);
                for bound in start.iter_mut().chain(end.iter_mut()) {
                    self.expr(bound);
                }
            }
            ExprKind::Cell { data, stores } => {
                let cell = self.types.leaves(self.data[data.0 as usize].ty).into_iter().collect();
                for (offset, value) in stores {
                    match offset {
                        Some(offset) => {
                            let place = self.stored(&cell, *offset, value.ty());
                            self.placed(value, place);
                        }
                        None => self.expr(value),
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
            | ExprKind::None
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

    /// The type of what a value is stored to, `offset` bytes from the
    /// start of a cell, by what lies at each byte of that. (A slice is one
    /// part of it: an optional of one may be none there.)
    fn stored(&mut self, places: &HashMap<u64, TyId>, offset: u32, value: TyId) -> TyId {
        let parts = self.types.leaves(value);
        let there = parts.into_iter().map(|(at, own)| places.get(&(u64::from(offset) + at)).copied().unwrap_or(own));
        let there = there.collect();
        self.together(there)
    }
}
