//! Optionals (reference 2.5, Optional Types): `?*T`, `?[]T`, `none`, `??`
//! and `if let name = value`.
//!
//! An optional is of a pointer or a slice, and is held as that is: none is
//! the address 0. `Types::present` is what one is where it is there, and
//! everything that reads through one asks for that first.
//!
//! - `optional_type`: `?Name` is the optional of the pointer or slice the
//!   name names, and of anything else an error.
//! - `none_to`: a `none` takes its type from the place it is given to,
//!   which has to be an optional. One beside other values (`part_with`) is
//!   of the type `TyId::NONE` until those agree on theirs.
//! - `none_compared`: `x == none` asks whether an optional is none, and
//!   says so of the variable on the two paths after it (`Presence`).
//! - `resolved_first`: what reads through a value takes no optional.
//! - `tested`: what `x ?? y` and `if let n = x` ask of `x`: an optional,
//!   or an element whose index nothing proves.

use std::collections::{HashMap, HashSet};

use num_traits::Zero;

use super::check::{Checker, Named, Symbol, TypeSource, TypeState};
use super::consts::Const;
use super::expr::{ungrouped, Taken};
use super::flow::{Flow, Value};
use super::hir::{Expr, ExprKind, GlobalId, LocalId, Place, Target, Ty};
use super::nested::FuncCx;
use super::types::{TyId, TyKind};
use super::writes::Capturing;
use crate::span::Span;
use crate::syntax::ast::{self, BinOp, ExprId, UnOp};

/// What comparisons with `none` said of the variables of a function.
///
/// A comparison is of the variable that is written in it, and not of what
/// it holds: a copy of it made before is still an optional (reference 2.5).
/// So a copy holds a value of its own (`registers_held`), and what is known
/// is of the value that the register holds. That has another value which
/// stands for whether it is there, and is at least 1 in the facts of a path
/// (`sema/flow.rs`) where it is. It is no more once the register is
/// written, as it holds another value then, and paths and loops join it as
/// they do any fact.
#[derive(Clone, Debug, Default)]
pub struct Presence {
    of: HashMap<Value, Value>,
    /// What was compared with `none`, for an error to say so
    asked: Vec<Asked>,
}

/// An optional that was compared with `none`.
#[derive(Clone, Debug)]
struct Asked {
    text: String,
    place: AskedOf,
    /// What stands for its being there
    there: Value,
}

impl Presence {
    /// Whether a value was compared on every path to a place, and is there.
    fn known(&self, value: Value, state: Option<&Flow>) -> bool {
        let stands = self.of.get(&value);
        stands.zip(state).is_some_and(|(stands, state)| state.facts.least(*stands) > 0)
    }
}

#[derive(Clone, Debug)]
enum AskedOf {
    /// A register of a variable, and the value it held
    Variable(LocalId, u32, Value),
    /// A place in memory, when so many assignments to one were checked,
    /// and what the variables that lead there held
    Memory(u32, Vec<(LocalId, u32, Value)>),
    Global(GlobalId),
}

/// Why `none` is refused for a type.
pub(super) const NONE_OF_OPTIONALS: &str = ": only an optional (?*T, ?[]T) has a none";

impl<'a> Checker<'a> {
    /// Where an expression is the literal `none`, in parentheses or not.
    pub fn written_none(&self, mut e: ExprId) -> Option<u32> {
        loop {
            match &self.ast.expr(e).kind {
                ast::ExprKind::Paren(inner) => e = *inner,
                ast::ExprKind::None => return Some(self.ast.expr(e).span.start),
                _ => return None,
            }
        }
    }

    /// `?T`: only a pointer or a slice has a none, and `?` is written
    /// before one or before a name. A name of anything else says so, and
    /// one of an optional is that optional.
    pub fn optional_type(&mut self, of: ast::TypeId, span: Span) -> TyId {
        let written = self.ast.ty(of);
        let resolved = match &written.kind {
            ast::TypeKind::Named(name) => {
                // (one that is not resolved yet is what its declaration writes)
                let names = self.names_an_address(name);
                let named = if names == Some(false) { TyId::ERROR } else { self.named_type(name) };
                // (a name that names no type says that, and no more)
                if names == Some(false) || (names.is_none() && named != TyId::ERROR && !self.types().takes_pointer(named)) {
                    self.error(span.start, format!("cannot make {} optional: only a pointer or a slice has a none", name.text));
                    return TyId::ERROR;
                }
                named
            }
            ast::TypeKind::Apply { .. } => {
                self.unsupported(span, "an optional generic type");
                TyId::ERROR
            }
            _ => self.type_part(of),
        };
        if resolved == TyId::ERROR {
            return TyId::ERROR;
        }
        self.program.types.optional(resolved)
    }

    /// Of a declared type that is not resolved yet: whether it is a pointer
    /// or a slice, by what is written, also through the names of others.
    pub(super) fn names_an_address(&self, name: &ast::Name) -> Option<bool> {
        let (mut name, mut met) = (name, HashSet::new());
        let mut undone = None;
        loop {
            let Some(Symbol::Type(id)) = self.by_name.get(&name.text).map(|&i| self.symbols[i].1) else { return undone };
            let mut ty = match &self.type_decls[id] {
                TypeState::Done(ty) => return undone.map(|_| self.types().takes_pointer(*ty)),
                TypeState::Pending(TypeSource::Type(decl), _) | TypeState::Busy(TypeSource::Type(decl), _) => decl.ty,
                _ => return Some(false),
            };
            undone = Some(false);
            if !met.insert(id) {
                return undone;
            }
            name = loop {
                match &self.ast.ty(ty).kind {
                    ast::TypeKind::Pointer { .. } | ast::TypeKind::ManyPointer { .. } | ast::TypeKind::Slice { .. } => return Some(true),
                    ast::TypeKind::Composite(fields) if fields.len() == 1 && fields[0].name.is_none() => ty = fields[0].ty,
                    ast::TypeKind::Optional(of) => ty = *of,
                    ast::TypeKind::Named(name) => break name,
                    // (a table of a brand of `u32` is a slice)
                    ast::TypeKind::Array { len: ast::ArrayLen::Expr(len), .. } => {
                        let slice = matches!(&self.ast.expr(*len).kind, ast::ExprKind::TypeName(brand) if self.names_a_slice(brand));
                        return if slice { Some(true) } else { undone };
                    }
                    _ => return undone,
                }
            };
        }
    }

    /// `none` given to a place of a type: only an optional has a none.
    /// `at`: where the `none` is written.
    pub fn none_to(&mut self, at: u32, span: Span, want: TyId, prefix: &str) -> Expr {
        if want == TyId::NONE {
            return self.none_alone(at, span);
        }
        if self.types().present(want).is_some() {
            return Expr { kind: ExprKind::None, ty: Ty::Is(want), span };
        }
        // (a place of a refused type has said what is wrong with it)
        if want != TyId::ERROR {
            let to = self.show(want);
            self.error(at, format!("{prefix}cannot assign none to {to}{NONE_OF_OPTIONALS}"));
        }
        Expr::error(span)
    }

    /// A `none`, or an `if` whose values are nones alone, given for a type.
    pub(super) fn nones_to(&mut self, mut value: Expr, want: TyId, prefix: &str) -> Expr {
        // (a literal that is yet to meet its type)
        if want == TyId::NONE {
            return value;
        }
        let span = value.span;
        let ExprKind::If { branches, otherwise, .. } = &mut value.kind else {
            return self.none_to(ungrouped(self.source, span), span, want, prefix);
        };
        if self.program.types.present(want).is_none() {
            return self.nones_alone(&value);
        }
        for block in branches.iter_mut().map(|(_, block)| block).chain(otherwise.iter_mut()) {
            if let Some(none) = block.value.as_mut().filter(|none| none.ty == Ty::Is(TyId::NONE)) {
                let written = std::mem::replace(&mut **none, Expr::error(span));
                **none = self.nones_to(written, want, prefix);
            }
        }
        value.ty = Ty::Is(want);
        value
    }

    /// An operand: an `if` whose values are nones alone is none.
    pub(super) fn no_none(&mut self, value: Expr) -> Expr {
        if value.ty == Ty::Is(TyId::NONE) {
            return self.nones_alone(&value);
        }
        value
    }

    /// Whether a literal of the type has a none that nothing gave a type.
    pub(super) fn nones_in(&self, ty: TyId) -> bool {
        match self.types().written(ty) {
            TyKind::None => true,
            TyKind::Array { elem, .. } => self.nones_in(*elem),
            TyKind::Tuple(fields) => fields.iter().any(|field| self.nones_in(field.ty)),
            _ => false,
        }
    }

    /// An expression that is read with no type and meets one after: so does
    /// what each `&` in it lays out, with the nones there.
    pub(super) fn infer_open(&mut self, e: ExprId) -> Expr {
        let open = self.nones_wait(e);
        // (what is no literal, an operator, meets nothing in its operands)
        let around = std::mem::replace(&mut self.meets_after, !open.is_empty());
        let value = self.infer(e);
        self.meets_after = around;
        for operand in open {
            self.nones_open.remove(&operand);
        }
        value
    }

    /// What each `&` in a literal lays out may hold nones, from here to
    /// `nones_met`. (In a set that is one of these already nothing is new.)
    pub(super) fn nones_wait(&mut self, e: ExprId) -> Vec<ExprId> {
        let mut open = Vec::new();
        self.addressed_in(e, &mut open);
        open.retain(|&operand| self.nones_open.insert(operand));
        open
    }

    /// The members of a set have agreed: a none that none of them gave a
    /// type has one only where the set is to meet it.
    pub(super) fn nones_met(&mut self, open: Vec<ExprId>, value: Expr) -> Expr {
        for operand in &open {
            self.nones_open.remove(operand);
        }
        if !open.is_empty() && !self.meets_after && matches!(value.ty, Ty::Is(ty) if self.holds_none(ty)) {
            return self.nones_alone(&value);
        }
        value
    }

    /// The two sides of a comparison, each with literals that may hold nones
    /// (`nones_wait`): these are what the other side has there.
    #[inline(never)]
    pub(super) fn nones_beside(&mut self, nones: (Vec<ExprId>, Vec<ExprId>), a: Expr, b: Expr) -> (Expr, Expr) {
        let held = |this: &Self, side: &Expr| matches!(side.ty, Ty::Is(ty) if this.holds_none(ty));
        let (a, b) = if held(self, &a) || held(self, &b) { self.beside(a, b) } else { (a, b) };
        let around = std::mem::replace(&mut self.meets_after, false);
        let sides = (self.nones_met(nones.0, a), self.nones_met(nones.1, b));
        self.meets_after = around;
        sides
    }

    /// What each `&` in a literal lays out: the literal's own, and those of
    /// its parts.
    fn addressed_in(&self, e: ExprId, out: &mut Vec<ExprId>) {
        let ast = self.ast;
        match &ast.expr(e).kind {
            ast::ExprKind::Paren(inner) => self.addressed_in(*inner, out),
            ast::ExprKind::Unary { op: ast::UnOp::Ref, operand } => {
                out.push(*operand);
                self.addressed_in(*operand, out);
            }
            ast::ExprKind::Tuple(args) => args.iter().filter_map(|arg| arg.value).for_each(|part| self.addressed_in(part, out)),
            ast::ExprKind::Array(elements) => elements.iter().for_each(|&element| self.addressed_in(element, out)),
            ast::ExprKind::Repeat { value, .. } => self.addressed_in(*value, out),
            // (an element of an array written out)
            ast::ExprKind::Index { expr, .. }
                if matches!(ast.expr(self.ungrouped(*expr)).kind, ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. }) =>
            {
                self.addressed_in(*expr, out)
            }
            ast::ExprKind::If { branches, else_block } => {
                for block in branches.iter().map(|branch| branch.block).chain(*else_block) {
                    if let Some(ast::StmtKind::Expr(value)) = ast.block(block).stmts.last().map(|&stmt| &ast.stmt(stmt).kind) {
                        self.addressed_in(*value, out);
                    }
                }
            }
            _ => {}
        }
    }

    /// Whether a type that was found from literals has a none that nothing
    /// gave a type, also behind an address.
    pub(super) fn holds_none(&self, ty: TyId) -> bool {
        let (mut todo, mut met) = (vec![ty], HashSet::new());
        while let Some(ty) = todo.pop() {
            if !met.insert(ty) {
                continue;
            }
            match self.types().written(ty) {
                TyKind::None => return true,
                TyKind::Optional(of) | TyKind::Pointer { to: of, .. } | TyKind::Slice { of, .. } | TyKind::Array { elem: of, .. } => {
                    todo.push(*of)
                }
                TyKind::Tuple(fields) => todo.extend(fields.iter().map(|field| field.ty)),
                _ => {}
            }
        }
        false
    }

    /// The value of a set of nones where nothing gives them a type: each is
    /// told where it is written.
    pub fn nones_alone(&mut self, value: &Expr) -> Expr {
        let (mut nones, mut todo, mut met) = (Vec::new(), vec![value.clone()], HashSet::new());
        while let Some(value) = todo.pop() {
            value.each(&mut |e| match &e.kind {
                ExprKind::None if e.ty == Ty::Is(TyId::NONE) => nones.push(e.span),
                // (in what a literal lays out apart)
                ExprKind::Data(id) | ExprKind::Cell { data: id, .. } if met.insert(*id) => {
                    todo.extend(self.open_literals.get(id).map(|open| open.value.clone()));
                }
                _ => {}
            });
        }
        nones.sort_by_key(|span| span.start);
        nones.dedup();
        for span in nones {
            self.none_alone(ungrouped(self.source, span), span);
        }
        Expr::error(value.span)
    }

    /// `none` where nothing gives it a type: an operand, a condition, the
    /// value of a `let` that writes no type.
    pub fn none_alone(&mut self, at: u32, span: Span) -> Expr {
        self.error(at, "none takes its type from where it is used: give it one, as in let p: ?*u8 = none");
        Expr::error(span)
    }

    /// A part of a literal, or the value of a branch. A `none` there is of
    /// the optional that the place asks for. Where it asks for none, it
    /// takes the type the other values settle on, and has no say in it.
    pub fn part_with(&mut self, e: ExprId, layout: Option<TyId>) -> Expr {
        if self.written_none(e).is_some() {
            let ty = layout.filter(|&want| self.types().present(want).is_some()).unwrap_or(TyId::NONE);
            return Expr { kind: ExprKind::None, ty: Ty::Is(ty), span: self.ast.expr(e).span };
        }
        self.infer_with(e, layout)
    }

    // ------------------------------------------------------- what is there

    /// `x == none`, `none != x`: whether an optional is none. What is no
    /// optional is never none, and two nones compare nothing.
    pub fn none_compared(&mut self, op: BinOp, lhs: ExprId, rhs: ExprId, span: Span) -> Expr {
        let refused = Expr { kind: ExprKind::Error, ty: Ty::Is(TyId::BOOL), span };
        let (left, right) = (self.written_none(lhs), self.written_none(rhs));
        if left.is_some() && right.is_some() {
            self.error(span.start, format!("none {} none compares nothing: compare an optional with none", op.text()));
            return refused;
        }
        let other = self.infer(if left.is_some() { rhs } else { lhs });
        let other = self.no_none(other);
        if other.is_error() {
            return refused;
        }
        if !matches!(other.ty, Ty::Is(ty) if self.types().takes_pointer(ty)) {
            let shown = self.show_ty(&other.ty);
            let (a, b) = if left.is_some() { ("none", shown.as_str()) } else { (shown.as_str(), "none") };
            self.error(span.start, format!("'{}' cannot be applied to {a} and {b}: {shown} is no optional, and is never none", op.text()));
            return refused;
        }
        let other = self.defaulted(other, Taken::Nothing);
        if other.is_error() {
            return refused;
        }
        let there = op == BinOp::Ne;
        if self.types().present(other.ty()).is_some() {
            self.asked_of(&other, there);
        }
        Expr { kind: ExprKind::IsNone { of: Box::new(other), there }, ty: Ty::Is(TyId::BOOL), span }
    }

    /// An optional is compared with `none`: it is there on the path where
    /// `x != none` holds (`there`), or where `x == none` does not. That is
    /// said of a variable or a part of one. Of a place in memory and of a
    /// global it is kept for an error to say that it resolves nothing.
    fn asked_of(&mut self, optional: &Expr, there: bool) {
        self.said = None;
        if self.state.is_none() {
            return;
        }
        let (place, stands) = if let Some((local, index)) = self.register_read(optional) {
            // (the register is asked of from here on)
            let Some(value) = self.register(local, index).and_then(|_| self.value_read(optional)) else { return };
            (AskedOf::Variable(local, index, value), self.stands_for(value))
        } else if let ExprKind::At { .. } = optional.kind {
            let mut held = Vec::new();
            optional.each(&mut |e| {
                held.extend(self.register_read(e).zip(self.value_read(e)).map(|((local, index), value)| (local, index, value)))
            });
            (AskedOf::Memory(self.hints.stores, held), self.make())
        } else if let Some(global) = Self::global_read(optional) {
            (AskedOf::Global(global), self.make())
        } else {
            return;
        };
        let text = super::expr::ungrouped_span(self.source, optional.span).text(self.source).to_string();
        self.sums.present.asked.push(Asked { text, place, there: stands });
        let (Some(mut present), Some(none)) = (self.state.clone(), self.state.clone()) else { return };
        present.facts.at_least(stands, 1);
        self.said = Some(if there { (Some(present), Some(none)) } else { (Some(none), Some(present)) });
    }

    /// A register of a variable, with the value it holds here.
    fn holds_now(&self, local: LocalId, index: u32) -> Option<(LocalId, u32, Value)> {
        let register = self.registers.of(local, index)?;
        Some((local, index, self.state.as_ref()?.facts.value(register)))
    }

    /// The value that stands for a register's being there with a value.
    fn stands_for(&mut self, value: Value) -> Value {
        if let Some(&stands) = self.sums.present.of.get(&value) {
            return stands;
        }
        let stands = self.make();
        self.sums.present.of.insert(value, stands);
        stands
    }

    /// Whether an optional read from a variable was compared with `none`
    /// on every path to here, and is there.
    pub(super) fn is_there(&self, optional: &Expr) -> bool {
        let Some((place, value)) = self.register_read(optional).zip(self.value_read(optional)) else { return false };
        self.register_there(place, value)
    }

    /// The same of a register of a variable that holds a value.
    fn register_there(&self, (local, index): (LocalId, u32), value: Value) -> bool {
        let Some(register) = self.registers.of(local, index) else { return false };
        self.sums.present.known(value, self.state.as_ref())
            // (it holds what it did where the function started)
            || (value == register && self.there_at_start(self.outer.len(), self.capturing.as_ref(), &self.cx, (local, index)))
    }

    /// Whether a variable that a nested function takes from the function
    /// around it, the `level`th, is there in all of the nested function:
    /// it was there at the declaration, and holds the same at each call
    /// (`Capturing::held_at_start`).
    fn there_at_start(&self, level: usize, capturing: Option<&Capturing>, cx: &FuncCx, (local, index): (LocalId, u32)) -> bool {
        let Some(outer) = level.checked_sub(1).and_then(|at| self.outer.get(at)) else { return false };
        let Some(theirs) = cx.captures.iter().find(|c| c.local == local).map(|c| c.outer) else { return false };
        let Some(held) = capturing.and_then(|capturing| capturing.held_at_start(theirs, index)) else { return false };
        let Some(register) = outer.registers.of(theirs, index) else { return false };
        outer.sums.present.known(held, outer.state.as_ref())
            || (held == register && self.there_at_start(level - 1, outer.capturing.as_ref(), &outer.cx, (theirs, index)))
    }

    // --------------------------------------------------- what reads through

    /// An optional that is read through, indexed, walked or computed with
    /// is resolved first: said here, and the value is taken as if it were.
    /// `what` is done with it, and the expression that does it is at `at`.
    pub(super) fn resolved_first(&mut self, mut value: Expr, at: u32, what: &str) -> Expr {
        let Ty::Is(ty) = value.ty else { return value };
        let Some(there) = self.types().present(ty) else { return value };
        let (shown, hint) = (self.show(ty), self.none_hint(at));
        self.error(at, format!("cannot {what} {shown}: it may be none — resolve it with 'if let' or '??' first{hint}"));
        value.ty = Ty::Is(there);
        value
    }

    /// Why a value of one type is not one of another, where that is only
    /// that it may be none. `at`: where the value is written.
    pub(super) fn unresolved(&self, have: TyId, want: TyId, at: u32) -> Option<String> {
        let there = self.types().present(have)?;
        let types = self.types();
        (types.present(want).is_none() && types.converts(there, want))
            .then(|| format!(": it may be none — resolve it with 'if let' or '??' first{}", self.none_hint(at)))
    }

    /// Why what is written at a place may be none though it was compared
    /// with `none` before: it was written since, or it is no variable of
    /// the function's own.
    pub(super) fn asked_hint(&self, at: u32) -> String {
        let Some(state) = &self.state else { return String::new() };
        let written = &self.source[at as usize..];
        let begins =
            |text: &str| written.strip_prefix(text).is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'));
        let known = self.sums.present.asked.iter().filter(|asked| state.facts.least(asked.there) > 0 && begins(&asked.text));
        let Some(Asked { text, place, .. }) = known.max_by_key(|asked| asked.text.len()) else { return String::new() };
        let copied = "could change it: copy it to a local before the comparison, and compare that";
        match place {
            &AskedOf::Variable(local, index, value) => {
                let now = self.holds_now(local, index).map(|(.., now)| now);
                match now.filter(|&now| now != value).and_then(|now| self.written_since(now, value)) {
                    Some(how) => format!(". '{text}' was compared with none, but {how}: compare it again before this"),
                    None => String::new(),
                }
            }
            AskedOf::Memory(stores, held)
                if *stores == self.hints.stores && held.iter().all(|&was| self.holds_now(was.0, was.1) == Some(was)) =>
            {
                format!(". A comparison with none doesn't resolve {text}, a place in memory, since a call or a write through a pointer {copied}")
            }
            AskedOf::Global(_) => {
                format!(". A comparison with none doesn't resolve {text}, a global, since a call {copied}")
            }
            AskedOf::Memory(..) => String::new(),
        }
    }

    /// A global is assigned: what was compared of it is no more.
    pub(super) fn asked_global_written(&mut self, global: GlobalId) {
        self.sums.present.asked.retain(|asked| !matches!(asked.place, AskedOf::Global(of) if of == global));
    }

    /// The type that a part of an assignment's target is picked of: an
    /// optional variable, or a part of one, that is not known to be there
    /// is resolved first (`what` is done with it, by what starts at `at`).
    pub(super) fn target_there(&mut self, target: Option<Target>, ty: TyId, at: u32, what: &str) -> TyId {
        let Some(there) = self.types().present(ty) else { return ty };
        let known = target.is_some_and(|target| match target.root {
            Place::Local(local) => {
                self.holds_now(local, target.first).is_some_and(|(.., value)| self.register_there((local, target.first), value))
            }
            Place::Global(_) => false,
        });
        if !known {
            let value = Expr { kind: ExprKind::Error, ty: Ty::Is(ty), span: Span::new(at, at) };
            self.resolved_first(value, at, what);
        }
        there
    }

    /// Why an assignment to a variable whose type is that of what its `let`
    /// gives it, or to a part of one, takes no value that may be none, and
    /// how to write a `let` of one that does.
    pub(super) fn always_there(&mut self, target: ExprId, value: ExprId, given: Option<TyId>, ty: TyId) -> String {
        let types = self.types();
        let optional = given.and_then(|given| types.present(given));
        if self.written_none(value).is_none() && !optional.is_some_and(|there| types.present(ty).is_none() && types.converts(there, ty)) {
            return String::new();
        }
        if !self.types().is_pointer(ty) {
            return String::new();
        }
        let wanted = self.program.types.optional(ty);
        let Some((name, whole)) = self.with_part(target, wanted) else { return String::new() };
        let Some((Named::Local { local, .. }, 0, _)) = self.scoped(&name) else { return String::new() };
        if !self.hints.placed.contains(&local) {
            return String::new();
        }
        let (text, shown, whole) = (self.ast.expr(target).span.text(self.source), self.types().show_a(ty), self.show(whole));
        format!(". '{text}' is {shown}, the type of what its let gives it, which is always there: for one that may be none, write let {name}: {whole} = ...")
    }

    /// The variable that a target is, or is a part of, and its type with
    /// `ty` in the place of the part's.
    fn with_part(&mut self, target: ExprId, ty: TyId) -> Option<(String, TyId)> {
        let ast = self.ast;
        let (of, step) = match &ast.expr(target).kind {
            ast::ExprKind::Paren(inner) => return self.with_part(*inner, ty),
            ast::ExprKind::Ident(name) => return Some((name.text.clone(), ty)),
            ast::ExprKind::Field { expr, name } => (*expr, &name.text),
            ast::ExprKind::TupleIndex { expr, index } => (*expr, &index.text),
            _ => return None,
        };
        let whole = self.seen_type(of)?;
        let mut fields = self.types().fields(whole)?.clone();
        let index = fields.iter().enumerate().position(|(i, f)| f.name.as_ref() == Some(step) || *step == i.to_string())?;
        fields[index].ty = ty;
        let whole = self.program.types.tuple(fields);
        self.with_part(of, whole)
    }

    // ----------------------------------------------------- operators, casts

    /// An optional compares for equality only, with a value of its own
    /// type: by whether it is none, and where it points (a slice, also by
    /// its length). The one converts to the other's type where it can, as
    /// a `*T` to a `?*T`. Its none is written `none`: 0 is a number.
    #[inline(never)]
    pub(super) fn optionals_compared(&mut self, op: BinOp, a: Expr, b: Expr, span: Span) -> Expr {
        let types = self.types();
        let no = format!("'{}' cannot be applied to {} and {}", op.text(), self.show_ty(&a.ty), self.show_ty(&b.ty));
        let optional = |side: &Expr| matches!(side.ty, Ty::Is(ty) if types.present(ty).is_some());
        let zero =
            |side: &Expr| matches!((&side.ty, side.number()), (Ty::Lit(_), Some(Const::Int(n))) if n.is_zero()) && self.zero_written(side);
        let bare = |side: &Expr| matches!(&side.kind, ExprKind::Tuple { literal: Some(_), .. } | ExprKind::Repeat(..));
        let held = |side: &Expr| match side.ty {
            Ty::Is(ty) if types.takes_pointer(ty) => Some(types.there(ty)),
            _ => None,
        };
        let why = if (optional(&a) && zero(&b)) || (optional(&b) && zero(&a)) {
            Some(format!(": none is written none, as in x {} none", if op == BinOp::Ne { "!=" } else { "==" }))
        } else if !matches!(op, BinOp::Eq | BinOp::Ne) {
            Some(": an optional compares with == and != only".to_string())
        } else if bare(&a) || bare(&b) {
            Some(String::new())
        } else {
            match (held(&a), held(&b)) {
                (Some(x), Some(y)) if types.is_slice(x) != types.is_slice(y) => {
                    Some(format!(": a pointer is no slice: compare p[..] {} s", op.text()))
                }
                (Some(x), Some(y)) if types.is_address(x) && !types.same(types.unwritable(x), types.unwritable(y)) => {
                    Some(format!(": pointers of two types compare as numbers, (p as u32) {} (q as u32)", op.text()))
                }
                (Some(_), Some(_)) if types.widens(a.ty(), b.ty()) || types.widens(b.ty(), a.ty()) => None,
                _ => Some(String::new()),
            }
        };
        if let Some(why) = why {
            self.error(span.start, format!("{no}{why}"));
            return Expr { kind: ExprKind::Error, ty: Ty::Is(TyId::BOOL), span };
        }
        Expr { kind: ExprKind::Compare(op, Box::new(a), Box::new(b)), ty: Ty::Is(TyId::BOOL), span }
    }

    /// Whether a value is the literal 0 as it is written, also in
    /// parentheses or as each value of an `if`: what is computed is none.
    fn zero_written(&self, value: &Expr) -> bool {
        match &value.kind {
            ExprKind::If { branches, otherwise, .. } => {
                let mut blocks = branches.iter().map(|(_, block)| block).chain(otherwise.iter());
                blocks.all(|block| block.value.as_ref().is_none_or(|value| self.zero_written(value)))
            }
            _ => self.written_literal_at(value.span),
        }
    }

    /// `p as ?*T`: an address made one that may be none, or one that may be
    /// none made another. The value back for any other cast.
    pub(super) fn optional_cast(&mut self, mut value: Expr, to: TyId, how: ast::Conversion, span: Span) -> Result<Expr, Expr> {
        let types = self.types();
        let address = |ty: TyId| types.is_address(types.there(ty));
        let plain = matches!(how, ast::Conversion::As | ast::Conversion::To);
        if !plain || types.present(to).is_none() || !address(to) || !address(value.ty()) {
            return Err(value);
        }
        value.ty = Ty::Is(to);
        value.span = span;
        Ok(value)
    }

    /// Why a cast that is refused is, where one of its types is an
    /// optional: no number is one, and one that may be none is no address.
    pub(super) fn optional_cast_hint(&self, value: &Expr, to: TyId) -> Option<String> {
        let types = self.types();
        let from = value.ty();
        let text = value.span.text(self.source);
        let x = if text.len() <= 40 && !text.contains('\n') { text } else { "x" };
        if let Some(there) = types.present(to).filter(|_| !types.takes_pointer(from)) {
            let address = match types.int(from) {
                Some((bits, _)) if types.is_address(there) && !matches!(value.known(), Some((Const::Int(n), _)) if n.is_zero()) => {
                    let cast = if bits > 32 { "to" } else { "as" };
                    format!(", and an address is made a plain pointer, {x} {cast} {}", self.show(there))
                }
                _ => String::new(),
            };
            return Some(format!(": none is written none{address}"));
        }
        let there = types.present(from)?;
        if types.is_address(there) && types.is_bool(to) {
            return Some(format!(": compare it with none instead ({x} != none)"));
        }
        let resolve = types.is_address(there) || (types.is_slice(to) && types.converts(there, to));
        resolve.then(|| ": it may be none — resolve it with 'if let' or '??' first".to_string())
    }

    // ----------------------------------------------------- what is tested

    /// The value that `??` and `if let` test for being there (`what`): an
    /// optional, or an element whose index is tested where nothing proves
    /// it (`ExprKind::Element`). Any other value is always there, or is
    /// none that can be tested (`can_be_tested`).
    pub(super) fn tested(&mut self, e: ExprId, what: &str) -> Expr {
        let inner = self.ungrouped(e);
        let index = match &self.ast.expr(inner).kind {
            ast::ExprKind::Index { index, .. } => Some(*index),
            _ => None,
        };
        self.testing.extend(index.map(|index| (index, true)));
        let value = self.infer(e);
        if index.is_some() {
            self.testing.pop();
        }
        let value = self.defaulted(value, Taken::Nothing);
        self.nothing_to_test(inner, what);
        value
    }

    /// Whether a value is one that `??` and `if let` take: one that may be
    /// none, a plain pointer or slice, which never is, or an element.
    pub(super) fn can_be_tested(&self, e: ExprId, value: &Expr) -> bool {
        matches!(self.ast.expr(self.ungrouped(e)).kind, ast::ExprKind::Index { .. }) || self.types().takes_pointer(value.ty())
    }

    /// An index into what has no length is never tested: `p[i]` and `&p[i]`
    /// of a many-pointer or of a pointer to one value. (An element that is
    /// an optional itself is tested for that.)
    fn nothing_to_test(&mut self, e: ExprId, what: &str) {
        let ast = self.ast;
        let (index, address) = match &ast.expr(e).kind {
            ast::ExprKind::Unary { op: UnOp::Ref, operand } => (self.ungrouped(*operand), true),
            _ => (e, false),
        };
        let ast::ExprKind::Index { expr, .. } = &ast.expr(index).kind else { return };
        let Some(of) = self.seen_type(*expr).filter(|&of| of != TyId::ERROR) else { return };
        let types = self.types();
        if !types.is_address(of) || types.pointed_len(of).is_some() {
            return;
        }
        let elem = match types.kind(of) {
            TyKind::Pointer { to, .. } => Some(*to),
            _ => types.element(of),
        };
        if !address && elem.is_some_and(|elem| types.present(elem).is_some()) {
            return;
        }
        let shown = self.show(of);
        let at = ast.expr(index).span.start;
        self.error(
            at,
            format!("{what} has nothing to check here: {shown} has no length, so its index is never checked — index it directly"),
        );
    }
}
