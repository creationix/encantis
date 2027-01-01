//! Memory (reference 9 and 11.4): pointers, places in memory, `data` and
//! the literals `&` lays out.
//!
//! A place in memory is a node of the typed tree, `ExprKind::At`: an
//! address, bytes on from it, and the type of what lies there. A field of
//! it is the node with the field's offset and type, so an array inside a
//! struct in memory is reached where it lies, and `&` of the node is its
//! address. A write names the node (`Stmt::Store`).

use num_bigint::BigInt;
use num_traits::{ToPrimitive, Zero};

use super::check::{Checker, Symbol, TypeSource, TypeState};
use super::consts::Const;
use super::count::Count;
use super::expr::Taken;
use super::hints::Placed;
use std::collections::HashSet;
use std::rc::Rc;

use super::hints::Cause;
use super::hir::{part_of, Claim, DataId, Datum, Expr, ExprKind, Lay, LocalId, Ty, Within};
use super::optionals::NONE_OF_OPTIONALS;
use super::sums::Side;
use super::types::{Class, TyId, TyKind, Types};
use super::values::{branch_values, Need, Set};
use super::worked::{Promise, Worked};
use crate::span::Span;
use crate::syntax::ast::{self, ExprId, TypeKind, UnOp};

/// Whether slices are checked yet.
const SLICES: bool = true;

/// The two registers of a range are what its bounds come to, and no place
/// that holds them.
const PART_OF_RANGE: &str =
    "cannot assign to a part of a range: it is worked out from its source, not stored — write to its elements, or to the source";

/// The address of an element whose index is proven, with what it is below.
fn within_length(mut address: Expr, length: Within) -> Expr {
    if let ExprKind::Move { within, .. } = &mut address.kind {
        *within = Some(length);
    }
    address
}

fn is(ty: TyId) -> Ty {
    Ty::Is(ty)
}

/// A `data` declaration: its type once its value is checked.
#[derive(Clone, Copy, Debug)]
pub enum DataState {
    Pending,
    /// Being looked at before its turn
    Looked,
    Done(TyId, DataId),
    Refused,
}

/// What the fallback of a `??` is given for.
#[derive(Clone, Copy)]
pub enum Fallback {
    /// The place of the whole, of this type
    For(TyId),
    /// A parameter of this type, in which the whole decides a type parameter
    Decides(TyId),
}

/// A literal written after `&` with no type given: the place that it is
/// given to, or what the others of a set are, says what it is laid out as
/// (`Checker::laid_out`).
pub struct Open {
    /// The data it is
    pub id: DataId,
    /// The literal as it was read, with no type given. Of a string, the
    /// array that lies at its address: a place, and not the string again,
    /// so what follows the literals in a literal ends there
    pub value: Expr,
    pub written: ExprId,
}

/// An address that is known once the data is laid out: one of the data, or
/// none where it is a number, and the bytes on from there.
pub type Fixed = (Option<DataId>, u32);

/// What is said of a pair as the value of a `data`: nothing is laid out for
/// the slice that it is.
const PAIR_IS_SLICE: &str = "data value must be a literal to lay out: a (ptr, len) pair is a slice already";

/// The cell to declare for a literal that is not written of constants
/// alone.
const STORED_CELL: &str = "declare a `data` cell, store the values into it and use its name";

/// A written type as a message shows it: a space after `mut`, a comma and
/// a colon, and around the operators of a length, and nowhere else.
fn type_text(source: &str) -> String {
    let mut written = String::new();
    // (a `*` or a `-` is an operator but where a type or a number begins)
    let begins = |written: &str| written.is_empty() || written.ends_with(['(', '[', ',', ':']);
    let mut computes = false;
    for word in source.split_whitespace() {
        let after = written.ends_with(',') || written.ends_with(':') || written.ends_with("mut") || written.ends_with("->");
        let operator = matches!(word, "+" | "-" | "*" | "/" | "%" | "&" | "|" | "^" | "<<" | ">>" | "as" | "to") && !begins(&written);
        if after || operator || computes || word.starts_with("->") {
            written.push(' ');
        }
        written.push_str(word);
        computes = operator;
    }
    written
}

/// What the address of a literal is given to: the pointer type a message
/// says it is, and what place that is.
#[derive(Clone, Copy, Default)]
struct Shown<'p> {
    shown: Option<TyId>,
    prefix: &'p str,
}

/// What `p[i]` is, of a sequence in memory.
pub enum Indexed {
    /// The element, at an index that needs no check
    Element(Expr),
    /// What an index that nothing proves would read: of a slice, or of the
    /// address of an array of `len` elements
    Unproven { of: Box<Expr>, index: Box<Expr>, len: Option<Count>, of_len: Option<Side>, elem: TyId },
}

/// How much of what is told was told at some point: the turns that data took, what still waits for one,
/// and the errors.
struct Told {
    turns: usize,
    fresh: usize,
    unplaced: usize,
    said: usize,
}

impl<'a> Checker<'a> {
    // ------------------------------------------------------------------ types

    /// `*T`, `*mut T`, `*[!]T`.
    pub fn pointer_type(&mut self, mutable: bool, to: ast::TypeId, span: Span) -> TyId {
        if let TypeKind::Array { len: ast::ArrayLen::NullTerminated, of, .. } = &self.ast.ty(to).kind {
            let elem = self.pointee(*of);
            if elem.is_error() {
                return TyId::ERROR;
            }
            self.sequence_type(elem, "", span, false);
            if mutable {
                let shown = self.show(elem);
                self.error(
                    span.start,
                    format!("*mut [!]{shown} is no type: a terminated array is read-only, *[!]{shown} (write a buffer, then end it with a zero)"),
                );
            } else {
                self.sequence_type(elem, "", span, true);
            }
            return self.program.types.terminated(elem);
        }
        let to = self.pointee(to);
        if to.is_error() {
            return TyId::ERROR;
        }
        if let TyKind::Array { elem, .. } = *self.types().kind(to) {
            self.sequence_type(elem, "", span, false);
        }
        self.program.types.pointer(mutable, to)
    }

    /// `[!]T` that no `*` is before: a terminated array is held as its
    /// pointer, which is what is meant, so that its uses say no more.
    pub fn terminated_type(&mut self, of: ast::TypeId, span: Span) -> TyId {
        let written = type_text(span.text(self.source));
        self.error(span.start, format!("{written} is a terminated array, held as its pointer: write *{written}"));
        let elem = self.pointee(of);
        if elem.is_error() {
            return TyId::ERROR;
        }
        self.sequence_type(elem, "*", span, true);
        self.program.types.terminated(elem)
    }

    pub fn many_type(&mut self, mutable: bool, to: ast::TypeId, span: Span) -> TyId {
        let to = self.pointee(to);
        if to.is_error() {
            return TyId::ERROR;
        }
        self.sequence_type(to, "", span, false);
        self.program.types.many(mutable, to)
    }

    /// A sequence in memory is of elements that have a size, so that
    /// each has an address of its own; and one that a zero ends is of
    /// integers or pointers (`terminated`). A type declared further down
    /// is looked at once the types all are. `before`: what the type
    /// lacks before it, for the message.
    fn sequence_type(&mut self, elem: TyId, before: &str, span: Span, terminated: bool) {
        if elem.is_error() {
            return;
        }
        let written = format!("{before}{}", type_text(span.text(self.source)));
        match &mut self.sequence_checks {
            Some(checks) if terminated || self.program.types.open(elem) => checks.push((span.start, written, elem, terminated)),
            _ => self.sequence_check(span.start, &written, elem, terminated),
        }
    }

    /// A type as it is written, for a message: with a space after `mut`, a
    /// comma and a colon, and nowhere else.
    pub(super) fn type_text(&self, span: Span) -> String {
        type_text(span.text(self.source))
    }

    pub fn sequence_check(&mut self, at: u32, written: &str, elem: TyId, terminated: bool) {
        let types = self.types();
        // (one that was refused said all there is to say)
        if types.open(elem) || types.holds_refused(elem) {
            return;
        }
        if terminated {
            let ends = types.int(elem).is_some_and(|(bits, _)| bits <= 64)
                || types.in_class(elem, Class::Int)
                || matches!(types.kind(elem), TyKind::Pointer { .. } | TyKind::Many { .. } | TyKind::Terminated { .. });
            if !ends {
                self.error(
                    at,
                    format!("{written}: the elements of a terminated array are integers or pointers, which end it where they are zero"),
                );
            }
        } else if types.size(elem).any().no() {
            let shown = self.show(elem);
            self.error(
                at,
                format!(
                    "{written} is a sequence in memory of {shown}, which has no size: its elements would have no addresses of their own"
                ),
            );
        }
    }

    pub fn slice_type(&mut self, mutable: bool, of: ast::TypeId, span: Span) -> TyId {
        if !SLICES {
            self.unsupported(span, "a slice type");
            return TyId::ERROR;
        }
        let of = self.pointee(of);
        if of.is_error() {
            return TyId::ERROR;
        }
        self.sequence_type(of, "", span, false);
        self.program.types.slice(mutable, of)
    }

    /// The type behind a pointer: a declared type that is being resolved
    /// is named there, and stands in for itself until it is.
    pub(super) fn pointee(&mut self, ty: ast::TypeId) -> TyId {
        let was = std::mem::replace(&mut self.needs, Need::Behind);
        let resolved = self.type_part(ty);
        self.needs = was;
        resolved
    }

    // ----------------------------------------------------------------- places

    /// Why a type that is a function, or holds one, has no size: a function
    /// has no run-time value, so no memory holds one (reference 3.4).
    pub(super) fn holds_function(&self, ty: TyId) -> Option<String> {
        let func = self.types().func_in(ty)?;
        let itself = self.types().signature(ty).is_some();
        let what = if itself { "a function".to_string() } else { format!("it holds a {}, and a function", self.show(func)) };
        Some(format!("{what} has no run-time value yet"))
    }

    /// Whether a type has no place in memory, which is said here: what would
    /// lie there, and where its parts do, is nothing the program could know.
    pub(super) fn placeless(&mut self, ty: TyId, at: u32) -> bool {
        let Some(why) = self.holds_function(ty) else { return false };
        self.error(at, format!("{} has no place in memory: {why}", self.show(ty)));
        true
    }

    /// The place a pointer points to.
    pub fn place_at(&mut self, address: Expr, ty: TyId, span: Span) -> Expr {
        if self.placeless(ty, span.start) {
            return Expr::error(span);
        }
        let when = self.now();
        self.narrowed(Expr { kind: ExprKind::At { address: Box::new(address), offset: 0, element: 0, when }, ty: is(ty), span })
    }

    /// Whether a place in memory is written through its address.
    pub fn place_writable(&self, place: &Expr) -> bool {
        match &place.kind {
            ExprKind::At { address, .. } => self.types().writable(address.ty()),
            _ => false,
        }
    }

    /// `p.*`: what a pointer points to.
    #[inline(never)]
    pub fn deref(&mut self, operand: ExprId, span: Span) -> Expr {
        let value = self.infer(operand);
        self.deref_of(value, operand, span)
    }

    /// `value.*` (`deref`).
    #[inline(never)]
    fn deref_of(&mut self, value: Expr, operand: ExprId, span: Span) -> Expr {
        let value = self.decided(value);
        if value.is_error() {
            return Expr::unknown(&[value], span);
        }
        let value = self.resolved_first(value, span.start, "dereference");
        let ty = value.ty();
        match *self.types().kind(ty) {
            TyKind::Pointer { to, .. } => {
                if self.types().open(to) {
                    self.unsupported(span, "a type that names itself, read where it is declared");
                    return Expr::error(span);
                }
                self.place_at(value, to, span)
            }
            TyKind::Many { .. } | TyKind::Terminated { .. } => {
                let shown = self.show(ty);
                self.error(span.start, format!("cannot use .* on {shown} - use [0] to access the first element"));
                Expr::error(span)
            }
            // (a slice's element is what it would be, for what reads it)
            TyKind::Slice { of, .. } => {
                let shown = self.show(ty);
                self.error(span.start, format!("cannot use .* on {shown} - use [0] to access the first element"));
                Expr { ty: is(of), ..Expr::error(span) }
            }
            // (an array held by value is its value already)
            TyKind::Array { .. } => {
                let (shown, text) = (self.show(ty), self.expr_text(operand, 0));
                let text = text.unwrap_or_else(|| "this".to_string());
                let copy = if let ExprKind::Local(local, _) = value.kind { self.copy_hint(local) } else { None };
                let hint = copy.unwrap_or_else(|| format!(": {text} is the array's value already, so drop the .*"));
                self.error(span.start, format!("cannot use .* on {shown}{hint}"));
                Expr::error(span)
            }
            _ => {
                let shown = self.show(ty);
                self.error(span.start, format!("cannot dereference non-pointer type {shown}"));
                Expr::error(span)
            }
        }
    }

    /// The address of a place in memory, so many bytes on from the one it is
    /// reached by.
    fn address_of(&mut self, place: Expr, span: Span) -> Expr {
        self.address_on(place, span, 0)
    }

    /// The same where the last `apart` of those bytes are added on their own.
    fn address_on(&mut self, place: Expr, span: Span, apart: u32) -> Expr {
        let ty = place.ty();
        let ExprKind::At { address, offset, .. } = place.kind else { return Expr::error(span) };
        let mutable = self.types().writable(address.ty());
        let pointer = self.program.types.pointer(mutable, ty);
        let mut value = *address;
        for bytes in [offset - apart, apart] {
            if bytes > 0 {
                value = Expr { kind: ExprKind::Offset { base: Box::new(value), offset: bytes }, ty: is(pointer), span };
            }
        }
        value.ty = is(pointer);
        value.span = span;
        value
    }

    /// `&x`: the address of a place in memory, or of a literal laid out.
    #[inline(never)]
    pub fn reference(&mut self, operand: ExprId, span: Span, want: Option<TyId>) -> Expr {
        self.in_cell(operand, |checker| checker.reference_shown(operand, span, want, Shown::default()))
    }

    /// Reads what stands after `&`. What may be stored into a cell where
    /// the program runs is a write of memory, and all of the literal is
    /// after it, from its start to its end: no part of it reads through
    /// what was known of memory before it (reference, Ranged Integers:
    /// Facts). Nor through what an earlier part of it was compared by:
    /// each part is stored before the next one is computed, and the cell
    /// may be read through an address of it that was given out before
    /// (`part_computed`).
    fn in_cell<T>(&mut self, operand: ExprId, read: impl FnOnce(&mut Self) -> T) -> T {
        if !self.stored_when_run(operand) {
            return read(self);
        }
        self.stored();
        let around = std::mem::replace(&mut self.storing, true);
        let value = read(self);
        self.storing = around;
        self.stored();
        value
    }

    /// A part of a literal has been computed. In one that is stored where
    /// the program runs it is stored here: by no statement of its own, so
    /// no error says so.
    pub(super) fn part_computed(&mut self) {
        if self.storing {
            let cause = std::mem::replace(&mut self.cause, Cause::Part);
            self.stored();
            self.cause = cause;
        }
    }

    /// The value of a `data` whose type is refused. That type would say
    /// what each element is, a row of any length or a cell of its own, so
    /// they don't have to agree: each says what is wrong in it.
    fn elements_alone(&mut self, e: ExprId) {
        let ast = self.ast;
        match &ast.expr(self.ungrouped(e)).kind {
            ast::ExprKind::Array(elements) => elements.iter().for_each(|&element| self.elements_alone(element)),
            ast::ExprKind::Tuple(args) => args.iter().filter_map(|arg| arg.value).for_each(|value| self.elements_alone(value)),
            ast::ExprKind::Repeat { value, count } => {
                self.elements_alone(*value);
                self.repeat_count(*count);
            }
            ast::ExprKind::Unary { op: UnOp::Ref | UnOp::Mut, operand } if self.literal_form(*operand) => self.elements_alone(*operand),
            _ => drop(self.infer(e)),
        }
    }

    /// A literal by itself, laid out as a type: where its elements have a
    /// type, and one that is no element there, that is said of all of them.
    /// What is wrong with an element is said before a count that is not the
    /// one asked for, of the type `shown`.
    fn laid_as_elements(&mut self, mut value: Expr, to: TyId, shown: TyId, prefix: &str) -> Expr {
        let types = self.types();
        let from = match value.ty {
            Ty::Is(from) => from,
            Ty::Lit(_) => return self.coerce(value, to, prefix),
        };
        if let (&TyKind::Array { elem: from, .. }, &TyKind::Array { elem, .. }) = (types.kind(from), types.kind(to)) {
            // (numbers alone: of any other elements each says so itself)
            if types.is_number(from) && types.is_number(elem) && !types.literal(from) && !types.converts(from, elem) {
                let (from, to) = (self.show(from), self.show(elem));
                let at = if let ExprKind::Repeat(element, ..) = &value.kind { element.span } else { value.span };
                self.error(at.start, format!("{prefix}cannot assign {from} to {to}"));
                return Expr::error(value.span);
            }
        }
        // (a string that is refused among the elements is said already)
        let parts = match &value.kind {
            ExprKind::Tuple { parts, .. } => &parts[..],
            ExprKind::Repeat(element, ..) => std::slice::from_ref(&**element),
            _ => &[],
        };
        let refused = parts.iter().any(Expr::is_error).then(|| Expr::unknown(parts, value.span));
        let counted =
            refused.is_none() || !matches!(self.types().kind(to), &TyKind::Array { elem, .. } if self.types().int(elem).is_some());
        let types = self.types();
        if let (TyKind::Array { len, .. }, &TyKind::Array { len: ref asked, elem }) = (types.kind(from), types.kind(to)) {
            if len.is(asked).no() && counted && matches!(value.kind, ExprKind::Tuple { literal: Some(_), .. } | ExprKind::Repeat(..)) {
                let len = len.clone();
                let own = self.program.types.array(&len, elem);
                value = self.coerce(value, own, prefix);
                if !value.is_error() {
                    let (shown, plural) = (self.show(shown), if len.known() == Some(1) { "" } else { "s" });
                    self.error(value.span.start, format!("{prefix}cannot assign {len} element{plural} to {shown}"));
                }
                return Expr::error(value.span);
            }
        }
        if let Some(refused) = refused {
            return refused;
        }
        // (an array has its turn before what its elements hold the address
        // of: that is laid out with it, in the order written. And an element
        // is for the array, whatever that is for)
        let array = self.types().is_array(to);
        self.placing += array as u32;
        let value = self.coerce(value, to, if array { "" } else { prefix });
        self.placing -= array as u32;
        value
    }

    fn reference_shown(&mut self, operand: ExprId, span: Span, want: Option<TyId>, given: Shown) -> Expr {
        let Shown { shown, prefix } = given;
        let ast = self.ast;
        let written = self.addressed(operand);
        let laid = self.literal_form(operand);
        let numeral = self.literal_number(written);
        let string = matches!(ast.expr(written).kind, ast::ExprKind::Str(_));
        let said = self.diagnostics.len();
        // (`none` is no value that is laid out)
        if self.written_none(operand).is_some() {
            self.error(span.start, "none has no address: & takes a literal laid out in memory, a value in memory or an element");
            return Expr::error(span);
        }
        if let Some(literal) = self.cell_written(operand) {
            return self.address_of_cell(operand, literal, span, want, prefix);
        }
        // `& &literal`: the address of a literal is an address already,
        // which is said before what the literal says of itself
        if let ast::ExprKind::Unary { op: UnOp::Ref, operand: inner } = &ast.expr(self.ungrouped(operand)).kind {
            if self.literal_form(*inner) && !matches!(ast.expr(self.addressed(*inner)).kind, ast::ExprKind::Str(_)) {
                let literal = self.infer(*inner);
                if !literal.is_error() {
                    let (text, shown) = (ast.expr(operand).span.text(self.source), self.show_ty(&literal.ty));
                    self.error(span.start, format!("'{text}' is already a pointer (*{shown}): drop the &"));
                    let address = self.infer(operand);
                    self.decided(address);
                    return Expr::error(span);
                }
            }
        }
        // (a cast written right after & binds tighter than it: its error
        // says what was meant)
        let around = self.under_address;
        if matches!(ast.expr(operand).kind, ast::ExprKind::Cast { .. }) {
            self.under_address = Some(ast.expr(operand).span.start);
        }
        // (the part of a tuple literal that it is, and what it takes from
        // its place)
        let part = self.part_at.take() == Some(span.start);
        let pointed = self.pointed.take();
        let took = self.took;
        // (a cell that holds an address or a slice: of a string, or of
        // elements laid out apart)
        let held = match want {
            Some(want) if self.types().takes_pointer(want) => Some(want),
            _ => None,
        };
        let value = match want {
            Some(want) if laid && !string => {
                let shown = shown.unwrap_or_else(|| self.program.types.pointer(false, want));
                self.other_layout(operand, want, shown, prefix);
                // (one value is laid out as the one element of an array is:
                // what it lays out apart is laid out when the program is
                // compiled)
                let around = if self.types().is_array(want) { self.laid_in } else { self.laid_in.replace(shown) };
                let value = self.laid_for(operand, want, shown, prefix);
                self.laid_in = around;
                value
            }
            _ => {
                // (what is inside a literal that is laid out is laid out
                // with it)
                self.laying += laid as u32;
                // (the address of an element is taken where nothing proves
                // its index too, and is none where that is out of range)
                let index = match &ast.expr(self.ungrouped(operand)).kind {
                    ast::ExprKind::Index { index, .. } => Some(*index),
                    _ => None,
                };
                self.testing.extend(index.map(|index| (index, false)));
                let value = match pointed.filter(|_| laid) {
                    Some(address) => {
                        let layout = match *self.types().held(address) {
                            TyKind::Slice { of, .. } | TyKind::Many { to: of, .. } => self.set_of(of),
                            // (an array written out for a cell that holds
                            // the address of its elements)
                            TyKind::Pointer { to, .. } if self.types().takes_pointer(to) && self.array_written_at(operand) => {
                                self.types().element(to).map_or(to, |of| self.set_of(of))
                            }
                            TyKind::Pointer { to, .. } => to,
                            _ => address,
                        };
                        let around = (std::mem::replace(&mut self.alone_first, true), self.laid_in.replace(address));
                        self.strings_lie = self.array_written_at(operand);
                        let value = self.infer_with(operand, Some(layout));
                        (self.alone_first, self.laid_in) = around;
                        value
                    }
                    None => self.infer(operand),
                };
                if index.is_some() {
                    self.testing.pop();
                }
                self.laying -= laid as u32;
                value
            }
        };
        self.under_address = around;
        // (`&p[1] as u32` is `&(p[1] as u32)`: where something in the cast
        // of a place was refused, the & is taken as meant, and nothing
        // more is said)
        let refused = self.diagnostics.len() != said;
        if refused && !self.cast_precedence(operand).is_empty() {
            return Expr::error(span);
        }
        // (what has a type whatever it is of, a cast, a test, a size, or an
        // `if` by its other branches, is refused as the value it would be)
        let typed = match &ast.expr(self.ungrouped(operand)).kind {
            ast::ExprKind::Cast { .. } | ast::ExprKind::Sizeof(_) => true,
            ast::ExprKind::Binary { op, .. } => op.is_test(),
            ast::ExprKind::If { .. } => !value.is_error(),
            _ => false,
        };
        if value.is_error() {
            if typed {
                self.error(span.start, "& requires a literal, a value in memory, or an element of an array, slice or many-pointer");
            }
            return Expr::unknown(&[value], span);
        }
        // (a place on whose way an index was refused is somewhere, and its
        // address has its type)
        if value.refused() {
            if let Some(ty) = self.refused_place(operand, value.ty()) {
                return Expr { kind: ExprKind::Error, ty: is(ty), span };
            }
            if matches!(ast.expr(self.ungrouped(operand)).kind, ast::ExprKind::Index { .. }) {
                return Expr::error(span);
            }
        }
        let place = self.written_place(operand);
        match value.kind {
            // (an element that a constant picks from an array is that many
            // bytes on from the array's address)
            ExprKind::At { element, .. } if place => {
                let either = self.proven_for_some.take() == Some(ast.expr(self.ungrouped(operand)).span);
                let mut address = self.address_on(value, span, element);
                if let (true, Ty::Is(ty)) = (either, &address.ty) {
                    address.ty = is(self.program.types.either(*ty));
                }
                return address;
            }
            ExprKind::Element { loads: false, .. } => return Expr { span, ..value },
            _ => {}
        }
        // (a string for a cell that holds its address or its slice)
        let value = match held {
            Some(want) if laid && string => {
                let span = super::expr::ungrouped_span(self.source, value.span);
                let value = self.coerce(Expr { span, ..value }, want, prefix);
                if value.is_error() {
                    return Expr::unknown(&[value], span);
                }
                value
            }
            _ => value,
        };
        let address = matches!(value.ty, Ty::Is(ty) if self.types().takes_pointer(ty));
        let held = laid && held.is_some();
        // A string literal is its own address, as it is without the &
        if laid && !numeral && address && !held {
            if let (ExprKind::Data(id), &TyKind::Pointer { to, .. }, None) = (&value.kind, self.types().kind(value.ty()), want) {
                let id = *id;
                let bytes = self.place_at(value.clone(), to, value.span);
                // (with the type that is written on it, if one is)
                let written = self.ungrouped(operand);
                self.open_literals.insert(id, Rc::new(Open { id, value: bytes, written }));
            }
            // (and what is wrong with one that is a slice is said there)
            let slice = string && self.types().is_slice(value.ty());
            return if slice { value } else { Expr { span, ..value } };
        }
        // An address that lies nowhere in memory has no address itself
        // (nor has a refused cast to one, which says no more)
        if address && !held && refused && matches!(ast.expr(operand).kind, ast::ExprKind::Cast { .. }) {
            return Expr::error(span);
        }
        if address && !held {
            let (text, shown) = (ast.expr(operand).span.text(self.source), self.shown_type(&value));
            let hint = self.cast_precedence(operand);
            self.error(span.start, format!("'{text}' is already a pointer ({shown}): drop the &{hint}"));
            return Expr::error(span);
        }
        if laid {
            // (a cell that holds an address is written where the & is: the
            // literal it holds the address of has the literal's place)
            let mut value = value;
            if held {
                value.span = span;
            }
            if want.is_none() {
                return self.unlaid(value, written, span);
            }
            let strings = self.string_elements(&value);
            let cell = self.cell(value, false, span);
            if let ExprKind::Data(id) | ExprKind::Cell { data: id, .. } = &cell.kind {
                // (one that holds an address is a cell for that, and has its
                // turn where it is read, right after what lies there)
                let waits = self.placing > 0 || (self.agreeing > 0 && !self.in_data) || ((part || self.agreeing > 0) && self.took == took);
                if waits && !held {
                    self.waits(&cell);
                    self.wait_with(*id, strings);
                } else {
                    // (looked at with no type before, it has one now, and
                    // its turn is where it is written)
                    self.has_turn(*id);
                }
            }
            return cell;
        }
        if value.refused() && !typed {
            return Expr::error(span);
        }
        // A variable is held in registers, and so is a field of one
        let held = self.ungrouped(operand);
        let mut root = held;
        while let ast::ExprKind::Field { expr, .. } | ast::ExprKind::TupleIndex { expr, .. } = &ast.expr(root).kind {
            root = self.ungrouped(*expr);
        }
        let variable = match &ast.expr(root).kind {
            ast::ExprKind::Ident(name) if self.type_of_name(name).is_some() => Some(name.text.as_str()),
            _ => None,
        };
        match variable {
            // (said before what reading the variable was told)
            Some(name) => {
                let message = if root == held {
                    format!("'{name}' has no address: a variable is held in registers")
                } else {
                    let text = ast.expr(held).span.text(self.source);
                    format!("'{text}' has no address: it is part of '{name}', a variable held in registers")
                };
                self.error(span.start, message);
                let error = self.diagnostics.pop().unwrap();
                self.diagnostics.insert(said, error);
            }
            None => {
                let mut hint = self.cast_precedence(operand);
                // (an element of a copy of a place is told where the place
                // is)
                if let (true, ExprKind::Part { of, .. }) = (hint.is_empty(), &value.kind) {
                    if matches!(ast.expr(held).kind, ast::ExprKind::Index { .. }) {
                        hint = self.address_hint(of, None, false).unwrap_or_default();
                    }
                }
                self.error(
                    span.start,
                    format!("& requires a literal, a value in memory, or an element of an array, slice or many-pointer{hint}"),
                );
            }
        }
        Expr::error(span)
    }

    /// `&p[1] as u32` is `&(p[1] as u32)`: what was meant, said after the
    /// message that refuses the &.
    fn cast_precedence(&self, operand: ExprId) -> String {
        let ast = self.ast;
        let ast::ExprKind::Cast { expr, .. } = &ast.expr(operand).kind else { return String::new() };
        if self.cast_place != Some(ast.expr(operand).span.start) {
            return String::new();
        }
        self.cast_meant(ast.expr(operand).span, ast.expr(*expr).span.text(self.source))
    }

    /// The same for a cast by where it is written and what it casts.
    pub fn cast_meant(&self, cast: Span, inner: &str) -> String {
        let text = cast.text(self.source);
        match text.strip_prefix(inner) {
            Some(rest) => format!(" (a cast binds tighter than &: for the address of {inner}, write (&{inner}) {})", rest.trim()),
            None => String::new(),
        }
    }

    pub fn ungrouped(&self, mut e: ExprId) -> ExprId {
        while let ast::ExprKind::Paren(inner) = &self.ast.expr(e).kind {
            e = *inner;
        }
        e
    }

    /// What is written, through parentheses and the name of a def: a def
    /// stands for its value as it is written (reference 3.1), so where
    /// the question is how a literal is written, the name of a def is
    /// the def's value. No variable can have the name of a def.
    pub fn standing(&self, e: ExprId) -> ExprId {
        let mut e = self.ungrouped(e);
        // (a def names no def after it, so the walk ends: the count is
        // for a program that is refused for one that does)
        for _ in 0..64 {
            let ast::ExprKind::Ident(name) = &self.ast.expr(e).kind else { break };
            let Some(Symbol::Def(def)) = self.lookup_symbol(name) else { break };
            let Some(&value) = self.def_exprs.get(def) else { break };
            e = self.ungrouped(value);
        }
        e
    }

    /// A literal written out again, for an error that shows how to write
    /// it: in full where it is short, else as its brackets or quotes
    /// around an ellipsis.
    pub fn written_literal(&self, e: ExprId) -> String {
        let full = self.literal_text(e);
        if full.encode_utf16().count() <= 40 {
            return full;
        }
        match &self.ast.expr(self.ungrouped(e)).kind {
            ast::ExprKind::Int { .. }
            | ast::ExprKind::Float(_)
            | ast::ExprKind::Str(_)
            | ast::ExprKind::Codepoint(_)
            | ast::ExprKind::Bool(_)
            | ast::ExprKind::None => "\"...\"".to_string(),
            ast::ExprKind::Tuple(_) => "(...)".to_string(),
            _ => "[...]".to_string(),
        }
    }

    /// Each part of a literal as the language writes it; `...` for a part
    /// that is no literal, name or call.
    fn literal_text(&self, e: ExprId) -> String {
        let ast = self.ast;
        let spelled = |codepoints: &mut dyn Iterator<Item = u32>, quote: char| {
            let mut out = String::from(quote);
            for cp in codepoints {
                match char::from_u32(cp) {
                    Some(c) if c == quote || c == '\\' => {
                        out.push('\\');
                        out.push(c);
                    }
                    Some('\n') => out.push_str("\\n"),
                    Some('\t') => out.push_str("\\t"),
                    Some('\r') => out.push_str("\\r"),
                    _ if cp < 0x20 || cp == 0x7f => out.push_str(&format!("\\x{cp:02x}")),
                    Some(c) => out.push(c),
                    None => {}
                }
            }
            out.push(quote);
            out
        };
        let args = |args: &[ast::Arg]| {
            let parts: Vec<String> = args
                .iter()
                .map(|arg| match (&arg.name, arg.value) {
                    (Some(name), Some(value)) => format!("{}: {}", name.text, self.literal_text(value)),
                    (Some(name), None) => format!("{}:", name.text),
                    (None, Some(value)) => self.literal_text(value),
                    (None, None) => "...".to_string(),
                })
                .collect();
            parts.join(", ")
        };
        match &ast.expr(e).kind {
            ast::ExprKind::Int { negative, radix, digits } => {
                let digits: String = digits.chars().filter(|c| *c != '_').collect();
                let Some(value) = BigInt::parse_bytes(digits.as_bytes(), *radix) else { return "...".to_string() };
                let sign = if *negative && !value.is_zero() { "-" } else { "" };
                if *radix == 16 {
                    format!("{sign}0x{}", value.to_str_radix(16))
                } else {
                    format!("{sign}{value}")
                }
            }
            ast::ExprKind::Float(written) => {
                let digits: String = written.chars().filter(|c| *c != '_').collect();
                digits.parse::<f64>().map_or_else(|_| written.clone(), super::consts::show_f64)
            }
            ast::ExprKind::Codepoint(cp) => spelled(&mut std::iter::once(*cp), '\''),
            ast::ExprKind::Bool(b) => b.to_string(),
            ast::ExprKind::None => "none".to_string(),
            ast::ExprKind::Str(bytes) => match std::str::from_utf8(bytes) {
                Ok(text) => spelled(&mut text.chars().map(|c| c as u32), '"'),
                Err(_) => format!("x\"{}\"", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()),
            },
            ast::ExprKind::Array(elements) => {
                format!("[{}]", elements.iter().map(|&element| self.literal_text(element)).collect::<Vec<_>>().join(", "))
            }
            ast::ExprKind::Repeat { value, count } => format!("[{}; {}]", self.literal_text(*value), self.literal_text(*count)),
            ast::ExprKind::Tuple(parts) => format!("({})", args(parts)),
            ast::ExprKind::Unary { op: UnOp::Mut, operand } => format!("mut {}", self.literal_text(*operand)),
            // (the value of a def, which may be written of another)
            ast::ExprKind::Unary { op: UnOp::Neg, operand } => format!("-{}", self.literal_text(*operand)),
            ast::ExprKind::Annotation { expr, ty } => {
                format!("{}:{}", self.literal_text(*expr), ast.ty(*ty).span.text(self.source))
            }
            // (the name of a def is its value, and so is the name in
            // parentheses)
            _ if self.standing(e) != self.ungrouped(e) => self.literal_text(self.standing(e)),
            ast::ExprKind::Paren(inner) => format!("({})", self.literal_text(*inner)),
            ast::ExprKind::Ident(name) | ast::ExprKind::TypeName(name) => name.text.clone(),
            ast::ExprKind::Type(ty) => self.type_text(ast.ty(*ty).span),
            ast::ExprKind::Call { callee, args: given } => format!("{}({})", self.literal_text(*callee), args(given)),
            _ => "...".to_string(),
        }
    }

    /// What `&` is written before, seen through parentheses and a type
    /// written on it.
    pub(super) fn addressed(&self, operand: ExprId) -> ExprId {
        let inner = self.ungrouped(operand);
        match &self.ast.expr(inner).kind {
            ast::ExprKind::Annotation { expr, .. } => self.ungrouped(*expr),
            _ => inner,
        }
    }

    /// Whether what is read from memory is written as the place it is read
    /// from. A cast, a type written on it, a `??` and an `if` give a value,
    /// and so does the `.len` or the `.ptr` of a slice.
    fn written_place(&mut self, e: ExprId) -> bool {
        let e = self.ungrouped(e);
        if self.is_member(e) {
            return false;
        }
        let of = match &self.ast.expr(e).kind {
            ast::ExprKind::Field { expr, .. } | ast::ExprKind::TupleIndex { expr, .. } | ast::ExprKind::Index { expr, .. } => *expr,
            kind => {
                return !matches!(
                    kind,
                    ast::ExprKind::Cast { .. }
                        | ast::ExprKind::Annotation { .. }
                        | ast::ExprKind::Binary { op: ast::BinOp::Coalesce, .. }
                        | ast::ExprKind::If { .. }
                )
            }
        };
        let through = self.seen_type(of).is_some_and(|of| self.types().takes_pointer(of));
        through || self.written_place(of)
    }

    /// The type of the address or the slice that a written place is
    /// reached through: the last one on the way to it. None for what no
    /// address leads to.
    fn reached_through(&mut self, e: ExprId) -> Option<TyId> {
        let e = self.ungrouped(e);
        if self.is_member(e) {
            return None;
        }
        let of = match &self.ast.expr(e).kind {
            ast::ExprKind::Field { expr, .. }
            | ast::ExprKind::TupleIndex { expr, .. }
            | ast::ExprKind::Index { expr, .. }
            | ast::ExprKind::Deref(expr) => *expr,
            _ => return None,
        };
        match self.seen_type(of) {
            Some(of) if self.types().takes_pointer(of) => Some(of),
            _ => self.reached_through(of),
        }
    }

    /// The type of the address of a place of the type `ty` where something
    /// on the way to it was refused: it writes where what the place is
    /// reached through does.
    fn refused_place(&mut self, e: ExprId, ty: TyId) -> Option<TyId> {
        let through = self.reached_through(e)?;
        Some(self.program.types.pointer(self.types().writable(through), ty))
    }

    /// Whether `x.name` is the length or the address of a slice or an
    /// array, and no field of a struct: `x`, or what it points to, has no
    /// fields.
    fn is_member(&mut self, e: ExprId) -> bool {
        let ast::ExprKind::Field { expr, .. } = &self.ast.expr(e).kind else { return false };
        let Some(mut of) = self.seen_type(*expr) else { return false };
        while let TyKind::Pointer { to, .. } = *self.types().kind(self.types().there(of)) {
            of = to;
        }
        self.types().fields(of).is_none()
    }

    /// A literal laid out by itself with a type written on it: the literal,
    /// and the type.
    fn typed_literal(&self, e: ExprId) -> Option<(ExprId, ast::TypeId)> {
        let ast::ExprKind::Annotation { expr, ty } = &self.ast.expr(self.ungrouped(e)).kind else { return None };
        let literal = self.ungrouped(*expr);
        matches!(self.ast.expr(literal).kind, ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. } | ast::ExprKind::Str(_))
            .then_some((literal, *ty))
    }

    /// A literal given to a place in memory (reference 1.5, 3.2). One walk
    /// from the type of the place down the literal says what each level
    /// lays out:
    ///
    /// - an array literal for an array: its elements in place, each given
    ///   to the element's place;
    /// - an array literal for a slice, or for a pointer to elements (a
    ///   `*[N]T`, a `[*]T`, a `*[!]T`): its elements apart, and their
    ///   address in the place (`laid_apart`);
    /// - in a `data`, a literal written `mut` for a pointer: a cell of its
    ///   own, written when the program runs;
    /// - anything else: the value as it is given anywhere (`check_to`),
    ///   an address of other data and what is computed from one among
    ///   them, which `lay_of` writes once the data has its address.
    ///
    /// `shown`: the type a message says the literal is given to. `prefix`:
    /// what the place is, where a message names it (`field a: `).
    pub fn laid(&mut self, e: ExprId, want: TyId, shown: TyId) -> Expr {
        self.laid_for(e, want, shown, "")
    }

    pub fn laid_for(&mut self, e: ExprId, want: TyId, shown: TyId, prefix: &str) -> Expr {
        if let Some(cell) = self.cell_outside(e, Some((want, prefix))) {
            return cell;
        }
        if let (TyKind::Pointer { to, .. }, (true, literal)) = (self.types().kind(want).clone(), self.written_cell(e, want)) {
            self.other_layout(literal, to, want, prefix);
        }
        self.laying += 1;
        // (a string among its elements is refused as what the literal is
        // given to: `argument 1: `)
        let around = (!prefix.is_empty()).then(|| std::mem::replace(&mut self.string_prefix, prefix.to_string()));
        let inherited = self.string_prefix.clone();
        let literal = matches!(
            self.ast.expr(self.written_cell(e, want).1).kind,
            ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. } | ast::ExprKind::Str(_)
        );
        let prefix = if prefix.is_empty() && literal { inherited.as_str() } else { prefix };
        let value = self.meets(|checker| checker.laid_as(e, want, shown, prefix));
        if let Some(around) = around {
            self.string_prefix = around;
        }
        self.laying -= 1;
        // (a function's count asks what each literal was given as)
        self.saw(e, &value);
        let inner = self.ungrouped(e);
        if inner != e {
            self.saw(inner, &value);
        }
        value
    }

    /// A literal that names its struct (`E(1, 2)`, `(1, 2):E`), laid out
    /// for a place that holds the address of a `cell`, is that struct in
    /// memory (reference 1.5): where the two lie apart there its address is
    /// none of the place's type, which is said. True where it is.
    fn other_layout(&mut self, written: ExprId, cell: TyId, shown: TyId, prefix: &str) -> bool {
        let ast = self.ast;
        let e = self.ungrouped(written);
        let said = self.diagnostics.len();
        let (made, name) = match &ast.expr(e).kind {
            ast::ExprKind::Annotation { ty, .. } => (self.resolve_type(*ty), ast.ty(*ty).span.text(self.source).to_string()),
            ast::ExprKind::Call { callee, .. } if self.constructs(*callee) => match &ast.expr(*callee).kind {
                ast::ExprKind::TypeName(name) | ast::ExprKind::Ident(name) => (self.named_type(name), name.text.clone()),
                // (an application of a generic type, `Pair(u32)(1, 2)`)
                _ => match self.type_given(*callee) {
                    Some(ty) => (ty, self.show(ty)),
                    None => return false,
                },
            },
            _ => return false,
        };
        // (what is wrong with the type is said where the literal is read)
        self.diagnostics.truncate(said);
        if !matches!(self.types().kind(made), TyKind::Tuple(_)) {
            return false;
        }
        let (own, to) = (self.program.types.pointer(false, made), self.program.types.pointer(false, cell));
        if self.types().same(own, to) || self.types().converts(own, to) {
            return false;
        }
        let shown = self.show(shown);
        self.error(
            ast.expr(e).span.start,
            format!("{prefix}cannot convert *{name} to {shown}: they point to structs laid out apart in memory"),
        );
        true
    }

    /// A literal given for `want` as it is written, and whether it is a
    /// cell that the program writes: one with `mut` before it in a `data`,
    /// or one that the literal around it lays out apart, where that is
    /// written `mut`: what is written with it needs no `mut` of its own
    /// (reference 1.5).
    fn written_cell(&self, e: ExprId, want: TyId) -> (bool, ExprId) {
        let inner = self.ungrouped(e);
        let covered = self.in_data && self.covering > 0 && self.types().writable(want);
        match &self.ast.expr(inner).kind {
            ast::ExprKind::Unary { op: UnOp::Mut, operand } if self.in_data => (true, self.ungrouped(*operand)),
            ast::ExprKind::Unary { op: UnOp::Ref, operand } if covered && self.literal_form(*operand) => (true, self.ungrouped(*operand)),
            ast::ExprKind::Str(_) => (covered, inner),
            _ => (false, inner),
        }
    }

    /// Whether a literal written `mut` is laid out for a place that holds
    /// an address: any for a pointer, which is a cell of its own, and
    /// elements or a string for the other addresses. A literal with its type
    /// written on it is a value of that type, which the place takes or
    /// refuses: it is read as it is, and nothing lays it out as another.
    pub(super) fn lays_cell(&self, e: ExprId, want: TyId) -> bool {
        let (cell, literal) = self.written_cell(e, want);
        cell && match self.ast.expr(literal).kind {
            _ if matches!(self.types().held(want), TyKind::Pointer { .. }) => true,
            ast::ExprKind::Str(_) => true,
            ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. } => self.types().element(want).is_some(),
            _ => false,
        }
    }

    /// The literal below a `mut` written before it.
    fn below_mut(&self, e: ExprId) -> ExprId {
        let inner = self.ungrouped(e);
        match &self.ast.expr(inner).kind {
            ast::ExprKind::Unary { op: UnOp::Mut, operand } => self.ungrouped(*operand),
            _ => inner,
        }
    }

    fn laid_as(&mut self, e: ExprId, want: TyId, shown: TyId, prefix: &str) -> Expr {
        let ast = self.ast;
        let inner = self.ungrouped(e);
        let span = ast.expr(e).span;
        let (cell, literal) = self.written_cell(e, want);
        let listed = matches!(ast.expr(literal).kind, ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. });
        if let Some(refused) = self.typed_literal_given(e, want, prefix) {
            return refused;
        }
        match self.types().held(want).clone() {
            TyKind::Array { len, elem } if listed && !cell => self.laid_in_place(e, len, elem, want, shown, prefix),
            // (a string for a row: its bytes are the row's elements)
            TyKind::Array { .. }
                if self.string_bytes(e).is_some()
                    && self.filled(want).is_some()
                    && (self.untyped_string(e).is_some() || self.string_as_values_text(want).is_none()) =>
            {
                if let Some(refused) = self.string_as_values(e, want, prefix) {
                    return refused;
                }
                self.string_row(self.string_bytes(e).unwrap_or_default(), want, span, prefix)
            }
            // (a tuple is no array: that is said of the address, as of a
            // literal with another number of elements)
            TyKind::Array { .. }
                if shown != want && !self.types().writable(shown) && matches!(ast.expr(inner).kind, ast::ExprKind::Tuple(_)) =>
            {
                let value = self.infer(e);
                if !value.is_error() {
                    let (from, to) = (self.show_ty(&value.ty), self.show(shown));
                    self.error(ast.expr(inner).span.start, format!("{prefix}cannot assign {from} to {to}"));
                }
                Expr::error(span)
            }
            _ if listed && self.types().element(want).is_some() => self.laid_apart(e, want, prefix),
            // A string written `mut`: a copy of its own
            TyKind::Slice { .. } | TyKind::Pointer { .. } | TyKind::Many { .. } | TyKind::Terminated { .. }
                if cell && matches!(ast.expr(literal).kind, ast::ExprKind::Str(_)) =>
            {
                let ast::ExprKind::Str(bytes) = &ast.expr(literal).kind else { unreachable!() };
                // (one that a zero ends is laid out with it)
                if matches!(self.types().kind(want), TyKind::Terminated { .. }) {
                    let string = self.infer(literal);
                    let copy = match self.terminated_string(&string, want, prefix) {
                        Some(copy) => copy,
                        None => return self.coerce(string, want, prefix),
                    };
                    if let ExprKind::Data(id) = &copy.kind {
                        self.program.data[id.0 as usize].own = true;
                    }
                    return copy;
                }
                // (bytes that are the elements of another type)
                let array = self.program.types.array(bytes.len() as u32, TyId::U8);
                let own = self.program.types.pointer(true, array);
                if !self.types().widens(own, want) && self.types().slices(own, want).is_none() {
                    let mut string = self.infer(literal);
                    if let ExprKind::Data(id) = string.kind {
                        self.program.data[id.0 as usize].own = true;
                        string.ty = is(own);
                    }
                    return self.coerce(string, want, prefix);
                }
                let copy = self.string_copy(bytes, ast.expr(literal).span);
                if self.placing > 0 {
                    self.waits(&copy);
                }
                self.coerce(copy, want, prefix)
            }
            // (a cell holds its value, and a literal that is laid out apart
            // is no address by itself: `mut [5]` is a cell of an array,
            // and no cell of the address of one)
            // (a pair is a slice, whose cell is as any other)
            TyKind::Pointer { to, .. }
                if cell
                    && match ast.expr(self.below_mut(e)).kind {
                        ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. } => self.types().is_pointer(to),
                        ast::ExprKind::Tuple(_) => self.types().is_address(to),
                        _ => false,
                    } =>
            {
                let literal = self.below_mut(e);
                if let Some(refused) = self.struct_for_address(literal, to, prefix) {
                    return refused;
                }
                let value = self.check_to(literal, want, prefix);
                if !value.is_error() {
                    self.unsupported(span, "a writable cell that holds the address of a literal");
                }
                Expr::error(span)
            }
            TyKind::Pointer { to, .. } if cell => {
                let ast::ExprKind::Unary { operand, .. } = &ast.expr(inner).kind else { unreachable!() };
                // (what it lays out apart is written with it)
                self.covering += 1;
                let value = self.laid(*operand, to, to);
                self.covering -= 1;
                if value.is_error() {
                    return Expr::unknown(&[value], span);
                }
                let cell = self.inner_cell(value, true, span);
                // (in an element of an array laid out it waits for the array)
                if self.placing > 0 {
                    self.waits(&cell);
                }
                self.literal_given(cell, want, prefix)
            }
            // (what is wrong with an element that is a slice is said where
            // it is written, inside its parentheses)
            TyKind::Slice { .. } if self.laid_in.is_some() && inner != e => {
                let mut value = self.check_to(inner, want, prefix);
                value.span = span;
                value
            }
            _ => self.check_to(e, want, prefix),
        }
    }

    /// A struct's literal written `mut` for a cell that holds an address:
    /// it is said of the cell's own type, and no `&` is proposed, which
    /// `mut` goes before no more than before a name. None for anything else.
    fn struct_for_address(&mut self, literal: ExprId, to: TyId, prefix: &str) -> Option<Expr> {
        let written = self.ast.expr(literal);
        if !matches!(written.kind, ast::ExprKind::Tuple(_)) {
            return None;
        }
        let value = self.infer(literal);
        if !value.is_error() {
            let (from, to) = (self.show_ty(&value.ty), self.show(to));
            self.error(written.span.start, format!("{prefix}cannot assign {from} to {to}"));
        }
        Some(Expr::error(written.span))
    }

    /// An array literal for an array: each element is given to the
    /// element's place. What is wrong with an element is said before a
    /// count that is not the one asked for.
    fn laid_in_place(&mut self, e: ExprId, len: Count, elem: TyId, want: TyId, shown: TyId, prefix: &str) -> Expr {
        let ast = self.ast;
        let span = ast.expr(e).span;
        let count = |checker: &mut Self, n: u64| {
            let (shown, plural) = (checker.show(shown), if n == 1 { "" } else { "s" });
            checker.error(span.start, format!("{prefix}cannot assign {n} element{plural} to {shown}"));
            Expr::error(span)
        };
        match &ast.expr(self.ungrouped(e)).kind {
            ast::ExprKind::Array(elements) => {
                let around = self.laid_among(shown);
                let around_noting = (std::mem::replace(&mut self.noting_own, true), std::mem::take(&mut self.noted_other));
                let numbers = self.types().is_number(elem) && !elements.iter().any(|&element| self.string_bytes(element).is_some());
                // What a value by itself in it lays out, a constructor or a
                // call, is laid out before what the literals in it do, and
                // what is wrong with it is said before. (They are computed
                // in the order they are written: `each_element`.) One
                // written `mut` is the literal behind it.
                let written = |checker: &Self, element: ExprId| {
                    matches!(
                        ast.expr(checker.below_mut(element)).kind,
                        ast::ExprKind::Tuple(_) | ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. } | ast::ExprKind::Str(_)
                    )
                };
                let mut said = vec![self.diagnostics.len()];
                let mut agreed = true;
                let parts: Vec<Vec<Expr>> = if numbers {
                    let row = around.is_some() && self.types().is_array(shown);
                    let parts = self.laid_numbers(elements, span, elem, row, prefix);
                    agreed = parts.is_some();
                    parts.into_iter().flatten().map(|part| vec![part]).collect()
                } else {
                    self.each_element(elements, |checker, element| {
                        let parts = checker.laid_element(element, elem);
                        said.push(checker.diagnostics.len());
                        parts
                    })
                };
                let (literals, others): (Vec<usize>, Vec<usize>) = (0..elements.len()).partition(|&i| written(self, elements[i]));
                if !numbers && literals.first().zip(others.last()).is_some_and(|(literal, other)| literal < other) {
                    self.said_in(&said, others.into_iter().chain(literals));
                }
                let mut parts: Vec<Expr> = parts.into_iter().flatten().collect();
                self.laid_in = around;
                // (a string that is refused is as many elements all the same,
                // but among integers of more than one byte)
                let strings = |part: &Expr| {
                    self.types().int(elem).is_none()
                        && elements.iter().any(|&e| ast.expr(e).span == part.span && self.untyped_string(e).is_some())
                };
                let counted = parts.iter().filter(|part| part.is_error()).all(strings);
                let refused = parts.iter().any(Expr::is_error);
                // (what all have the type of their places agrees)
                if !refused && !numbers && self.noted_other {
                    agreed = self.elements_agree(&mut parts, elem);
                }
                (self.noting_own, self.noted_other) = (around_noting.0, around_noting.1 || self.noted_other);
                if !counted {
                    return Expr::unknown(&parts, span);
                }
                // (where the elements do not agree, their number is another
                // mistake)
                let written = if numbers { elements.len() } else { parts.len() };
                if len.is(written as u64).no() {
                    return count(self, written as u64);
                }
                if !agreed || refused {
                    return Expr::unknown(&parts, span);
                }
                Expr {
                    kind: ExprKind::Tuple { literal: Some(vec![None; parts.len()]), parts, order: None, constants: false },
                    ty: is(want),
                    span,
                }
            }
            ast::ExprKind::Repeat { value, count: times } => {
                let Some(n) = self.noted(|notes| notes.repeat_times.get(times).cloned()).or_else(|| self.repeat_count(*times)) else {
                    self.infer(*value);
                    return Expr::error(span);
                };
                let around = self.laid_among(shown);
                let (mut one, _) = self.repeated(*value, |_| Some(n.clone()), |checker| checker.laid_element(*value, elem));
                self.laid_in = around;
                // (a cell of its own for each is one of constants)
                let own = self.in_data && one.iter().any(|part| self.holds_own_cell(part));
                if own && !self.computed_parts(one.iter()).is_empty() {
                    let (shown, written) = (self.show(shown), ast.expr(self.ungrouped(*value)));
                    let at = match written.kind {
                        ast::ExprKind::Unary { op: UnOp::Mut, operand } => ast.expr(operand).span.start,
                        _ => written.span.start,
                    };
                    self.error(at, format!("an element of {shown} is laid out at compile time: its values must be constants"));
                    return Expr::error(span);
                }
                // (a string among bytes is as many elements as it has bytes)
                let each = one.len() as u64;
                let refused = one.iter().any(Expr::is_error);
                let n_of = n.times(each);
                if len.is(&n_of).no() && !(refused && self.spread(*value, elem).is_some()) {
                    return count(self, n_of.laid());
                }
                if refused {
                    return Expr::unknown(&one, span);
                }
                if each == 1 {
                    let element = one.pop().unwrap_or_else(|| Expr::error(span));
                    return Expr { kind: ExprKind::Repeat(Box::new(element), n, false), ty: is(want), span };
                }
                // (the bytes of the string, as often as is written)
                let row = self.program.types.array(each as u32, elem);
                let row = Expr {
                    kind: ExprKind::Tuple { literal: Some(vec![None; one.len()]), parts: one, order: None, constants: false },
                    ty: is(row),
                    span,
                };
                let rows = self.program.types.array(&n, row.ty());
                let mut value = Expr { kind: ExprKind::Repeat(Box::new(row), n, false), ty: is(rows), span };
                // (as many bytes, read as the array asked for)
                value.ty = is(want);
                value
            }
            _ => Expr::error(span),
        }
    }

    /// The bytes of a string written among elements of one byte: there it
    /// is as many elements as it has bytes (reference 2.5).
    fn spread(&self, element: ExprId, elem: TyId) -> Option<&'a [u8]> {
        self.string_bytes(element).filter(|_| self.one_byte(elem))
    }

    /// Whether the bytes of a string are elements of a type.
    fn one_byte(&self, elem: TyId) -> bool {
        matches!(self.types().kind(elem), TyKind::Bool) || self.types().int(elem).is_some_and(|(bits, _)| bits == 8)
    }

    /// The bytes of a string literal, seen through parentheses and a type
    /// written on it.
    pub(super) fn string_bytes(&self, e: ExprId) -> Option<&'a [u8]> {
        let ast = self.ast;
        let mut inner = self.ungrouped(e);
        while let ast::ExprKind::Annotation { expr, .. } = &ast.expr(inner).kind {
            inner = self.ungrouped(*expr);
        }
        match &ast.expr(inner).kind {
            ast::ExprKind::Str(bytes) => Some(bytes),
            _ => None,
        }
    }

    /// The same of a string that has no type written on it.
    pub(super) fn untyped_string(&self, e: ExprId) -> Option<&'a [u8]> {
        match &self.ast.expr(self.ungrouped(e)).kind {
            ast::ExprKind::Str(bytes) => Some(bytes),
            _ => None,
        }
    }

    /// The integers that the bytes of a string fill in a type: of an
    /// array, through its rows, its elements.
    fn filled(&self, ty: TyId) -> Option<TyId> {
        let mut filled = ty;
        while let TyKind::Array { elem, .. } = *self.types().kind(filled) {
            filled = elem;
        }
        let types = self.types();
        let fills = types.int(filled).is_some()
            || match types.kind(filled) {
                TyKind::Bool => true,
                TyKind::Tuple(_) => types.no_bytes(filled).is_none(),
                _ => false,
            };
        fills.then_some(filled)
    }

    /// An element of an array literal that is laid out, given to the
    /// element's place: one value, or the bytes of a string written among
    /// elements of one byte.
    fn laid_element(&mut self, element: ExprId, elem: TyId) -> Vec<Expr> {
        // (what it names the address of is laid out with the array, where
        // the array holds it)
        self.agreeing += 1;
        self.placing += 1;
        let parts = self.laid_member(element, elem);
        self.placing -= 1;
        self.agreeing -= 1;
        // (an array written as the element is laid out apart, for an
        // address or a slice: the first part of that is its address)
        if matches!(self.ast.expr(self.below_mut(element)).kind, ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. }) {
            for part in &parts {
                match &part.kind {
                    ExprKind::Tuple { parts, .. } if self.types().takes_pointer(elem) => parts.iter().for_each(|part| self.waits(part)),
                    _ => self.waits(part),
                }
            }
        }
        parts
    }

    /// The elements of a literal at `span`, an array of numbers that is
    /// laid out. They agree on a type, as those of any array do
    /// (reference, Implicit Widening), and each is then given to its place.
    /// A type that does not fit is said once, of the literal, and in a
    /// `row` of another literal of each element that does not fit. None
    /// where they do not agree.
    fn laid_numbers(&mut self, elements: &[ExprId], span: Span, elem: TyId, row: bool, prefix: &str) -> Option<Vec<Expr>> {
        self.laying += 1;
        self.agreeing += 1;
        self.placing += 1;
        let mut met: Vec<bool> = Vec::with_capacity(elements.len());
        let mut parts = self.each_element(elements, |checker, element| {
            let value = checker.read_for(element, elem, "");
            met.push(value.is_err());
            value.unwrap_or_else(|given| given)
        });
        let refused = parts.iter().any(Expr::is_error);
        // (literals of one kind have nothing to agree on. What is no number,
        // and a float literal beside an integer that has a type, is refused
        // by its place)
        let of_kind = |int: bool| {
            let of = move |part: &Expr| matches!(&part.ty, Ty::Lit(set) if set.is_int() == int);
            (parts.iter().any(of), parts.iter().all(of))
        };
        let ((_, ints), (float, floats)) = (of_kind(true), of_kind(false));
        let typed = |part: &Expr| matches!(part.ty, Ty::Is(ty) if self.types().is_int(ty));
        let number = |part: &Expr| match part.ty {
            Ty::Is(ty) => self.types().is_number(ty),
            Ty::Lit(_) => true,
        };
        let by_place = ints || floats || (float && parts.iter().any(typed)) || !parts.iter().all(number);
        let agrees = !refused && !by_place;
        let agreed = agrees.then(|| {
            let mut members: Vec<&mut Expr> = parts.iter_mut().collect();
            self.agree(&mut members, Set::Elements, None)
        });
        if agreed == Some(None) {
            self.placing -= 1;
            self.agreeing -= 1;
            self.laying -= 1;
            return None;
        }
        let said = self.diagnostics.len();
        let mut given = Vec::with_capacity(parts.len());
        for ((part, &element), met) in parts.into_iter().zip(elements).zip(met) {
            let part = if met || part.is_error() { part } else { self.meet_place(element, part, elem, "") };
            self.saw(element, &part);
            given.push(part);
        }
        if let (Some(Some(agreed)), true, false) = (agreed, given.iter().any(Expr::is_error), row) {
            self.diagnostics.truncate(said);
            let (from, to) = (self.show_ty(&agreed), self.show(elem));
            self.error(span.start, format!("{prefix}cannot assign {from} to {to}"));
        }
        self.placing -= 1;
        self.agreeing -= 1;
        self.laying -= 1;
        Some(given)
    }

    fn laid_member(&mut self, element: ExprId, elem: TyId) -> Vec<Expr> {
        let span = self.ast.expr(element).span;
        let untyped = self.untyped_string(element).is_some();
        // (one that has its type written on it is a value of that type, but
        // among bytes, where it is its own)
        let bytes = |string: &&[u8]| untyped || (!string.is_empty() && matches!(self.types().int(elem), Some((8, _))));
        if let Some(among) = self.string_bytes(element).filter(bytes).and_then(|bytes| self.string_among(bytes, elem, span)) {
            return among;
        }
        if let Some(why) = untyped.then(|| self.string_behind(elem)).flatten() {
            let prefix = self.string_prefix.clone();
            self.error(super::expr::ungrouped_span(self.source, span).start, format!("{prefix}{why}"));
            return vec![Expr::error(span)];
        }
        vec![self.laid(element, elem, elem)]
    }

    /// Why a string is no element that is an address, and what to write.
    /// None where it may be one, or where its bytes lie in an array.
    fn string_behind(&self, elem: TyId) -> Option<String> {
        let types = self.types();
        match *types.held(elem) {
            TyKind::Slice { of, .. } | TyKind::Many { to: of, .. } => self.string_as_values_text(of),
            TyKind::Pointer { to, .. } if !types.is_array(to) => self.string_as_values_text(to).or_else(|| {
                if types.takes_pointer(to) {
                    let holds = if matches!(types.held(to), TyKind::Slice { .. }) { "slice" } else { "address" };
                    let elem = self.show(elem);
                    return Some(format!("cannot assign a string literal to {elem}: write & before it, for a cell that holds its {holds}"));
                }
                let part = types.is_float(to).then_some(to).or_else(|| types.no_bytes(to));
                part.map(|part| super::expr::string_as_other_text(&self.show(part)))
            }),
            _ => None,
        }
    }

    /// A string written among elements of a type: as many of them as it has
    /// bytes, where one is a byte. A string is bytes, and no elements of
    /// another number type and no structs, which is said here. None where it
    /// is one element: a row, an address or a slice.
    fn string_among(&mut self, bytes: &[u8], elem: TyId, span: Span) -> Option<Vec<Expr>> {
        let span = super::expr::ungrouped_span(self.source, span);
        let prefix = self.string_prefix.clone();
        let shown = self.show(elem);
        let said = match *self.types().kind(elem) {
            TyKind::Bool | TyKind::Enum(_) => self.string_as_values_text(elem)?,
            TyKind::Int { bits: 8, .. } => {
                let over = |bound: u64| bytes.iter().position(|&byte| byte as u64 >= bound);
                let Some(i) = self.types().bound(elem).and_then(|bound| bound.known()).and_then(over) else {
                    return Some(bytes.iter().map(|&byte| self.byte_value(byte, elem, span)).collect());
                };
                self.error(span.start, format!("byte {i} value 0x{:x} exceeds {shown} range", bytes[i]));
                return Some(vec![Expr::error(span); bytes.len()]);
            }
            TyKind::Tuple(_) if self.types().no_bytes(elem).is_some() => {
                let part = self.types().no_bytes(elem).unwrap_or(elem);
                super::expr::string_as_other_text(&self.show(part))
            }
            TyKind::Int { .. } | TyKind::Tuple(_) | TyKind::Func { .. } => {
                let example = if self.types().is_number(elem) { " ([1, 2, 3])" } else { "" };
                format!(
                    "cannot use a string literal among {shown} elements — a string is bytes ([]u8); write the {shown} elements as an array literal{example}"
                )
            }
            _ if self.types().is_float(elem) => super::expr::string_as_other_text(&shown),
            _ => return None,
        };
        self.error(span.start, format!("{prefix}{said}"));
        let elements = if matches!(self.types().kind(elem), TyKind::Bool) { bytes.len().max(1) } else { 1 };
        Some(vec![Expr::error(span); elements])
    }

    /// One byte of a string as a number of a one-byte type.
    fn byte_value(&self, byte: u8, ty: TyId, span: Span) -> Expr {
        let signed = self.types().int(ty).is_some_and(|(_, signed)| signed);
        let number = if signed { BigInt::from(byte as i8) } else { BigInt::from(byte) };
        Expr { kind: ExprKind::Const(Const::Int(number)), ty: is(ty), span }
    }

    /// Whether an expression is an array literal or a repeat.
    pub(super) fn array_written_at(&self, e: ExprId) -> bool {
        matches!(self.ast.expr(self.ungrouped(e)).kind, ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. })
    }

    /// The elements of an array literal after `&`, whose place says what an
    /// element is. A string is an address by itself, which agrees with no
    /// number and no row beside it, so there it is given its place first:
    /// its bytes are elements, or a row. Strings alone agree as they are.
    pub(super) fn strings_among(&mut self, parts: Vec<Expr>, elem: TyId, span: Span) -> Vec<Expr> {
        let strings = parts.iter().filter(|part| self.lies_as(part, elem)).count();
        if strings == 0 || strings == parts.len() {
            return parts;
        }
        let array = self.program.types.array(parts.len() as u32, elem);
        let kind = ExprKind::Tuple { literal: Some(vec![None; parts.len()]), parts, order: None, constants: false };
        match self.strings_spread(Expr { kind, ty: is(array), span }, array).kind {
            ExprKind::Tuple { parts, .. } => parts,
            _ => unreachable!("an array literal"),
        }
    }

    /// Whether an element is a string that lies as one of a type, or an
    /// array literal with one in it.
    fn lies_as(&self, part: &Expr, elem: TyId) -> bool {
        let types = self.types();
        if types.takes_pointer(elem) {
            return false;
        }
        if self.written_string(part).is_some() {
            return true;
        }
        let (&TyKind::Array { elem, .. }, Ty::Is(ty)) = (types.kind(elem), &part.ty) else { return false };
        match &part.kind {
            ExprKind::Tuple { parts, literal: Some(_), .. } if types.is_array(*ty) => parts.iter().any(|part| self.lies_as(part, elem)),
            ExprKind::Repeat(part, ..) => self.lies_as(part, elem),
            _ => false,
        }
    }

    /// A string for a row of integers: its bytes are the row's elements,
    /// all of them.
    fn string_row(&mut self, bytes: &[u8], row: TyId, span: Span, prefix: &str) -> Expr {
        let span = super::expr::ungrouped_span(self.source, span);
        if self.types().size(row).is(bytes.len() as u64).no() {
            let (n, plural, to) = (bytes.len(), if bytes.len() == 1 { "" } else { "s" }, self.show(row));
            self.error(span.start, format!("{prefix}cannot assign a string of {n} byte{plural} to {to}"));
            return Expr::error(span);
        }
        if self.filled(row).is_some_and(|filled| self.string_over(bytes, filled, span)) {
            return Expr::error(span);
        }
        self.bytes_value(bytes, row, span).unwrap_or_else(|| Expr::error(span))
    }

    /// Whether the bytes of a string, read as elements of a type, make a
    /// number that is none of its ranged type, which is said at its first
    /// byte: an element, or a number in a struct that is one.
    fn string_over(&mut self, bytes: &[u8], elem: TyId, span: Span) -> bool {
        let types = self.types();
        let each = types.laid(elem).max(1) as usize;
        let ranged: Vec<(usize, u64, TyId)> =
            types.layout(elem).into_iter().filter_map(|(at, ty)| Some((at as usize, types.bound(ty)?.known()?, ty))).collect();
        if ranged.is_empty() {
            return false;
        }
        for (i, element) in bytes.chunks_exact(each).enumerate() {
            for &(at, bound, ty) in &ranged {
                let number = &element[at..at + self.types().laid(ty) as usize];
                if BigInt::from_bytes_le(num_bigint::Sign::Plus, number) >= BigInt::from(bound) {
                    let (byte, shown) = (i * each + at, self.show(ty));
                    self.error(span.start, format!("byte {byte} value 0x{:x} exceeds {shown} range", bytes[byte]));
                    return true;
                }
            }
        }
        false
    }

    /// The bytes of a string as a value of a type they fill: an array of
    /// integers, through its rows. None where they do not fill it.
    fn bytes_value(&mut self, bytes: &[u8], ty: TyId, span: Span) -> Option<Expr> {
        match *self.types().kind(ty) {
            TyKind::Array { ref len, elem } => {
                let each = self.types().laid(elem) as usize;
                if each == 0 || len.times(each as u64).is(bytes.len() as u64).no() {
                    return None;
                }
                let parts: Option<Vec<Expr>> = bytes.chunks(each).map(|chunk| self.bytes_value(chunk, elem, span)).collect();
                let parts = parts?;
                Some(Expr {
                    kind: ExprKind::Tuple { literal: Some(vec![None; parts.len()]), parts, order: None, constants: false },
                    ty: is(ty),
                    span,
                })
            }
            TyKind::Int { bits, signed, .. } => {
                if bytes.len() * 8 != bits as usize {
                    return None;
                }
                let mut number = BigInt::from_bytes_le(num_bigint::Sign::Plus, bytes);
                if signed && number >= BigInt::from(1u8) << (bits as usize - 1) {
                    number -= BigInt::from(1u8) << bits as usize;
                }
                Some(Expr { kind: ExprKind::Const(Const::Int(number)), ty: is(ty), span })
            }
            TyKind::F32 => {
                let bits = f32::from_bits(u32::from_le_bytes(bytes.try_into().ok()?));
                let number = Const::Float(super::consts::Float::exact(super::consts::widen_f32(bits)));
                Some(Expr { kind: ExprKind::Const(number), ty: is(ty), span })
            }
            TyKind::F64 => {
                let bits = f64::from_bits(u64::from_le_bytes(bytes.try_into().ok()?));
                Some(Expr { kind: ExprKind::Const(Const::Float(super::consts::Float::exact(bits))), ty: is(ty), span })
            }
            // (its fields as they lie, with no padding among them)
            TyKind::Tuple(ref fields) => {
                let fields = fields.clone();
                let mut rest = bytes;
                let mut parts = Vec::with_capacity(fields.len());
                for field in &fields {
                    let (own, more) = rest.split_at_checked(self.types().laid(field.ty) as usize)?;
                    parts.push(self.bytes_value(own, field.ty, span)?);
                    rest = more;
                }
                rest.is_empty().then(|| Expr {
                    kind: ExprKind::Tuple { parts, order: None, literal: None, constants: false },
                    ty: is(ty),
                    span,
                })
            }
            _ => None,
        }
    }

    /// An array literal for a slice or for a pointer to elements: the
    /// elements are laid out apart, as an array of as many as are written,
    /// and the place holds their address (reference 1.5). Its cell is
    /// constant, and shared, unless the literal is written `mut` or the
    /// place writes through it; under a `mut`, what a literal lays out
    /// apart is written with it, and needs no `mut` of its own.
    fn laid_apart(&mut self, e: ExprId, want: TyId, prefix: &str) -> Expr {
        let ast = self.ast;
        let span = ast.expr(e).span;
        let (cell, literal) = self.written_cell(e, want);
        let Some(elem) = self.types().element(want) else { return Expr::error(span) };
        let writes = self.types().writable(want);
        let covers = cell || writes;
        self.covering += covers as u32;
        let value = match *self.types().held(want) {
            // (a count that is not the one asked for is said of the pointer)
            TyKind::Pointer { to, .. } => self.laid_for(literal, to, want, prefix),
            _ => self.laid_elements(literal, elem, want, prefix),
        };
        self.covering -= covers as u32;
        if value.is_error() {
            return Expr::unknown(&[value], span);
        }
        // A literal is constant unless `mut` says otherwise
        if writes && !cell && self.covering == 0 && !self.nothing_to_write(literal, want) {
            self.needs_mut(literal, want, prefix);
            return Expr::error(span);
        }
        // (among the elements of an array it is laid out when the program
        // is compiled, a function's too)
        let mut address = if self.laid_in.is_some() { self.inner_cell(value, covers, span) } else { self.cell(value, covers, span) };
        if address.is_error() {
            return address;
        }
        match *self.types().held(want) {
            TyKind::Terminated { elem } => {
                let (ExprKind::Data(id) | ExprKind::Cell { data: id, .. }) = address.kind else { return Expr::error(span) };
                let bytes = std::mem::replace(&mut self.program.data[id.0 as usize].bytes, Lay::Zeros(0));
                let (bytes, laid) = self.with_zero(bytes, elem);
                let datum = &mut self.program.data[id.0 as usize];
                (datum.bytes, datum.ty, datum.first) = (bytes, laid, true);
                address.ty = is(want);
                address
            }
            _ => self.literal_given(address, want, prefix),
        }
    }

    /// The bytes of an array that a zero ends, with that zero after them,
    /// and what they are laid out as.
    fn with_zero(&mut self, bytes: Lay, elem: TyId) -> (Lay, TyId) {
        let each = self.types().laid(elem);
        let bytes = Lay::Seq(vec![bytes, Lay::Zeros(each)]);
        let len = bytes.size() / each.max(1);
        (bytes, self.program.types.array(len as u32, elem))
    }

    /// A literal with no `mut` where its place writes through it: the
    /// error says what to write. Only `data` declares a writable cell:
    /// outside one the cell is to be declared.
    pub(super) fn needs_mut(&mut self, literal: ExprId, want: TyId, prefix: &str) {
        // (a def in parentheses is the def's value, where its name is)
        let written = if self.standing(literal) != self.ungrouped(literal) { self.ungrouped(literal) } else { literal };
        let at = self.ast.expr(written).span.start;
        let text = self.written_literal(literal);
        let cell = if self.in_data { None } else { self.declared_cell(literal, &text, Some(want)) };
        self.needs_mut_at(at, &text, cell, want, prefix);
    }

    /// `cell`: the declaration of the cell, where a `data` can have the
    /// literal as it is written.
    fn needs_mut_at(&mut self, at: u32, text: &str, cell: Option<String>, want: TyId, prefix: &str) {
        let shown = self.show(want);
        if self.in_data {
            self.literal_mistake(at, format!("{prefix}a literal is constant: write `mut {text}` for a {shown}"));
            return;
        }
        let cell = match cell {
            Some(cell) => format!("declare a cell, `{cell}`, and use its name"),
            None => STORED_CELL.to_string(),
        };
        self.literal_mistake(
            at,
            format!("{prefix}a literal is constant, and a {shown} is writable: {cell}, or allocate the memory (lib/stack.ents)"),
        );
    }

    /// The `data` that declares the cell a literal is written as, where the
    /// literal is written of constants alone.
    pub fn declared_cell(&mut self, literal: ExprId, text: &str, want: Option<TyId>) -> Option<String> {
        // (a `data` is in no generic: it knows no type of one)
        if !self.constant_literal(literal) || want.is_some_and(|want| self.mentions(want, None)) {
            return None;
        }
        // (what it is by itself as the value of a `data`, looked at with
        // nothing kept of what the look says)
        let said = self.diagnostics.len();
        let was = std::mem::replace(&mut self.in_data, true);
        self.covering += 1;
        let value = self.infer(literal);
        self.covering -= 1;
        self.in_data = was;
        let value = self.defaulted(value, Taken::Nothing);
        let value = self.unranged(value);
        self.diagnostics.truncate(said);
        let own = match value.ty {
            Ty::Is(ty) if !value.is_error() => Some(match *self.types().kind(ty) {
                TyKind::Pointer { to, .. } => self.program.types.pointer(true, to),
                _ => self.program.types.pointer(true, ty),
            }),
            _ => None,
        };
        Some(self.cell_declared(own, text, want))
    }

    /// The literal of `mut literal`. None for anything else.
    fn cell_written(&self, e: ExprId) -> Option<ExprId> {
        let ast::ExprKind::Unary { op: UnOp::Mut, operand } = self.ast.expr(self.ungrouped(e)).kind else { return None };
        self.literal_form(operand).then_some(operand)
    }

    /// `&mut literal`, which is no way to write anything: `mut` before a
    /// literal is its writable cell already (reference 1.5). Outside a
    /// `data` that is what is wrong with it.
    fn address_of_cell(&mut self, cell: ExprId, literal: ExprId, span: Span, want: Option<TyId>, prefix: &str) -> Expr {
        if self.cell_outside(cell, None).is_some() {
            return Expr::error(span);
        }
        let value = self.infer(literal);
        if value.is_error() {
            return Expr::error(span);
        }
        let listed = matches!(self.ast.expr(self.addressed(literal)).kind, ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. });
        let held = want.unwrap_or_else(|| self.defaulted(value, Taken::Nothing).ty());
        let how = if listed || self.types().takes_pointer(held) {
            " already: drop the &".to_string()
        } else {
            let to = self.program.types.pointer(true, held);
            format!(" where a {} is wanted: drop the & and give the value that type", self.show(to))
        };
        let text = self.ast.expr(self.ungrouped(cell)).span.text(self.source);
        self.error(span.start, format!("{prefix}`{text}` is a writable cell of its own{how}"));
        Expr::error(span)
    }

    /// The declaration of a cell whose literal has the type `own` by
    /// itself: it writes the type that is wanted where that is another.
    fn cell_declared(&self, own: Option<TyId>, text: &str, want: Option<TyId>) -> String {
        let typed = match (want, own) {
            (Some(want), Some(own)) if self.types().widens(own, want) || self.types().slices(own, want).is_some() => String::new(),
            // (data is never none)
            (Some(want), _) => format!(": {}", self.show(self.types().there(want))),
            (None, _) => String::new(),
        };
        format!("data name{typed} = mut {text}")
    }

    /// A literal written `mut` that is no data's value: only `data`
    /// declares a writable cell. It is checked as the cell that it would
    /// be there, and is refused if nothing is wrong with it by itself.
    /// None for anything else.
    pub fn cell_outside(&mut self, e: ExprId, want: Option<(TyId, &str)>) -> Option<Expr> {
        let ast = self.ast;
        let inner = match ast.expr(self.ungrouped(e)).kind {
            // (with a `&` before it, it is that cell)
            ast::ExprKind::Unary { op: UnOp::Ref, operand } if self.cell_written(operand).is_some() => self.ungrouped(operand),
            _ => self.ungrouped(e),
        };
        let ast::ExprKind::Unary { op: UnOp::Mut, operand } = ast.expr(inner).kind else { return None };
        if self.in_data {
            return None;
        }
        // (`mut` before a call that makes no struct)
        if let ast::ExprKind::Call { callee, .. } = &ast.expr(self.ungrouped(operand)).kind {
            if !self.makes_a_struct(*callee) {
                self.no_literal(operand, ast.expr(self.ungrouped(operand)).span.start);
                self.infer(operand);
                return Some(Expr::error(ast.expr(inner).span));
            }
        }
        let said = self.diagnostics.len();
        self.in_data = true;
        let value = match want {
            // (`none` is of whatever type the cell is declared with)
            Some(_) if self.written_none(operand).is_some() => Expr::error(ast.expr(inner).span),
            Some((want, prefix)) => self.check_to(inner, want, prefix),
            // (one of elements is its address, as the data's is)
            None => match self.infer(inner) {
                value if matches!(&value.ty, Ty::Is(ty) if self.types().is_array(*ty)) => {
                    let value = self.defaulted(value, Taken::Nothing);
                    let value = self.unranged(value);
                    self.cell(value, true, ast.expr(inner).span)
                }
                value => value,
            },
        };
        self.in_data = false;
        if self.diagnostics.len() == said {
            let span = ast.expr(operand).span;
            let text = span.text(self.source);
            // (where a value is wanted, the cell is one that holds it; and
            // the cell of one value is declared as one that is written)
            let listed = matches!(ast.expr(self.addressed(operand)).kind, ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. });
            // (data is never none)
            let want = want.map(|(want, _)| self.types().there(want));
            let want = want.map(|want| match *self.types().kind(want) {
                TyKind::Pointer { to, .. } if !listed => self.program.types.pointer(true, to),
                _ if self.types().is_pointer(want) => want,
                _ => self.program.types.pointer(true, want),
            });
            let declare = match self.declared_cell(operand, text, want) {
                Some(cell) => format!("declare `{cell}` and use its name"),
                None => STORED_CELL.to_string(),
            };
            self.cells_outside.push((
                span.start,
                format!(
                    "`mut {text}` would be a writable cell, which only `data` declares: {declare}, allocate the memory (lib/stack.ents), or drop `mut` where nothing writes it"
                ),
            ));
        }
        Some(value)
    }

    /// `mut` stands before a call that makes no struct, which is said last.
    fn no_literal(&mut self, call: ExprId, at: u32) {
        let text = self.expr_text(call, 0).unwrap_or_else(|| "a call".to_string());
        self.late_errors.push((at, format!("mut goes before a literal (an array, a string, a tuple or a constructor), not before {text}")));
    }

    /// Whether a literal is written of constants alone: a `data` can have
    /// it as its value, as it is written.
    fn constant_literal(&self, e: ExprId) -> bool {
        let ast = self.ast;
        let each = |e: &ExprId| self.constant_literal(*e);
        match &ast.expr(self.standing(e)).kind {
            ast::ExprKind::Int { .. }
            | ast::ExprKind::Float(_)
            | ast::ExprKind::Codepoint(_)
            | ast::ExprKind::Bool(_)
            | ast::ExprKind::Str(_)
            | ast::ExprKind::None
            | ast::ExprKind::Unit => true,
            ast::ExprKind::Annotation { expr, .. } => each(expr),
            ast::ExprKind::Unary { op: UnOp::Neg | UnOp::Mut, operand } => each(operand),
            ast::ExprKind::Array(elements) => elements.iter().all(each),
            ast::ExprKind::Repeat { value, count } => each(value) && matches!(ast.expr(*count).kind, ast::ExprKind::Int { .. }),
            // (a field written `v:` reads the variable v, which no data sees)
            ast::ExprKind::Tuple(args) => args.iter().all(|arg| arg.value.as_ref().is_some_and(each)),
            ast::ExprKind::Call { callee, args } => {
                let made = matches!(ast.expr(*callee).kind, ast::ExprKind::TypeName(_)) || self.constructs(*callee);
                made && args.iter().all(|arg| arg.value.as_ref().is_some_and(each))
            }
            _ => false,
        }
    }

    /// An array literal, or in a `data` a literal written `mut`, where an
    /// address or a slice is wanted. Inside a literal that is laid out it
    /// is laid out with it. Anywhere else an array literal is refused with
    /// what to write: a literal is laid out in memory only where the
    /// source says so (reference 1.5). None for any other expression.
    pub fn literal_to(&mut self, e: ExprId, want: TyId, prefix: &str) -> Option<Expr> {
        let ast = self.ast;
        if !self.types().takes_pointer(want) {
            return None;
        }
        if let Some(refused) = self.typed_literal_given(e, want, prefix) {
            return Some(refused);
        }
        let span = ast.expr(e).span;
        if self.lays_cell(e, want) {
            return Some(self.laid_for(e, want, want, prefix));
        }
        let (_, literal) = self.written_cell(e, want);
        let listed = matches!(ast.expr(literal).kind, ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. });
        let elem = self.types().element(want);
        let (true, Some(elem)) = (listed, elem) else { return None };
        // The empty literal, for a slice, is the empty slice: nothing is
        // laid out
        if let (ast::ExprKind::Array(elements), TyKind::Slice { .. }) = (&ast.expr(literal).kind, self.types().held(want)) {
            if elements.is_empty() {
                return Some(self.empty_slice(want, span));
            }
        }
        // (a `mut` before it says that it is laid out, also where it has
        // the type of an address written on it)
        if self.laying > 0 || (self.in_data && self.covering > 0) {
            return Some(self.laid_for(e, want, want, prefix));
        }
        // What is wrong with it for the place, laid out, is all that is
        // said: no `&` would make it such a value. (Where its elements are
        // addresses, each of them that is a literal needs an `&` too, which
        // is said beside what this one needs)
        let mut fits = true;
        let around = (!prefix.is_empty()).then(|| std::mem::replace(&mut self.string_prefix, prefix.to_string()));
        let written = match &ast.expr(literal).kind {
            ast::ExprKind::Array(elements) if self.types().takes_pointer(elem) => {
                for &element in elements {
                    fits &= self.element_fits(element, elem, want);
                }
                Some(Count::from(elements.len() as u64))
            }
            ast::ExprKind::Repeat { value, count } if self.types().takes_pointer(elem) => {
                fits = self.element_fits(*value, elem, want);
                self.repeat_count(*count)
            }
            _ => {
                let said = self.diagnostics.len();
                self.laid_for(e, want, want, prefix);
                fits = self.diagnostics.len() == said;
                None
            }
        };
        if let Some(around) = around {
            self.string_prefix = around;
        }
        if !fits {
            return Some(Expr::error(span));
        }
        let at = ast.expr(literal).span.start;
        let (text, shown) = (self.written_literal(literal), self.show(want));
        // (a pointer to an array has as many elements as are asked for)
        if let (Some(len), Some(n)) = (self.types().pointed_len(want), written) {
            if len.is(&n).no() {
                let plural = if n.known() == Some(1) { "" } else { "s" };
                self.error(at, format!("{prefix}cannot assign {n} element{plural} to {shown}"));
                return Some(Expr::error(span));
            }
        }
        // Only data declares a writable cell
        if self.types().writable(want) {
            self.needs_mut(literal, want, prefix);
        } else {
            // (before a method's dot it is written in parentheses)
            let address = if prefix.starts_with("receiver") { format!("(&{text})") } else { format!("&{text}") };
            self.literal_mistake(
                at,
                format!("{prefix}a literal is laid out in memory only where written so: write `{address}` for a {shown}"),
            );
        }
        Some(Expr::error(span))
    }

    /// Checks an element of a literal that is given for `around` with no
    /// `&` before it. Whether it is one: what is wrong inside it, or that
    /// it is written with no `&` itself, leaves it the element it is.
    fn element_fits(&mut self, element: ExprId, elem: TyId, around: TyId) -> bool {
        let ast = self.ast;
        // (a string whose bytes would be bools or enums, or that lies behind
        // no such address, is told what to write)
        if self.untyped_string(element).is_some() {
            let values = || self.string_as_values_text(elem).filter(|_| self.types().element(elem).is_none());
            if let Some(why) = self.string_behind(elem).or_else(values) {
                let (at, prefix) = (super::expr::ungrouped_span(self.source, ast.expr(element).span).start, &self.string_prefix);
                self.error(at, format!("{prefix}{why}"));
                return false;
            }
        }
        let said = self.diagnostics.len();
        if self.types().is_array(elem) {
            // (a row lies in place)
            self.laid(element, elem, elem);
        } else {
            self.check_to(element, elem, "");
        }
        if self.diagnostics.len() == said {
            return true;
        }
        match ast.expr(self.ungrouped(element)).kind {
            ast::ExprKind::Unary { op: UnOp::Ref, .. } => true,
            // (one that lies apart is of constants, whatever is before it)
            ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. } if self.types().takes_pointer(elem) => {
                let constant = self.constant_literal(element);
                if !constant {
                    let shown = self.show(around);
                    let at = ast.expr(element).span.start;
                    self.error(at, format!("an element of {shown} is laid out at compile time: its values must be constants"));
                }
                constant
            }
            _ => {
                let said = self.diagnostics.len();
                let alone = self.infer(element);
                self.diagnostics.truncate(said);
                alone.is_error() || (alone.refused() && matches!(alone.ty, Ty::Is(ty) if self.types().widens(ty, elem)))
            }
        }
    }

    /// A slice of so many elements from an address.
    pub fn slice_of(&mut self, ptr: Expr, len: Count, ty: TyId, span: Span) -> Expr {
        let len = Expr { kind: ExprKind::Const(len.into()), ty: is(TyId::U32), span };
        Expr { kind: ExprKind::Tuple { parts: vec![ptr, len], order: None, literal: None, constants: false }, ty: is(ty), span }
    }

    /// A value given where a slice is wanted: a slice that writes as much,
    /// or a pointer to an array, which is a slice of its length. An
    /// optional takes either, and an optional of either: none stays none,
    /// as its address is 0. Err for any other value.
    pub fn sliced(&mut self, mut value: Expr, want: TyId) -> Result<Expr, Expr> {
        let TyKind::Slice { mutable, of } = *self.types().held(want) else { return Err(value) };
        let Ty::Is(have) = value.ty else { return Err(value) };
        let span = value.span;
        match *self.types().held(have) {
            TyKind::Slice { .. } if self.types().widens(have, want) => {
                value.ty = is(want);
                Ok(value)
            }
            TyKind::Pointer { .. } => match self.types().slices(have, want) {
                // (each branch of a choice is one)
                Some(_) if self.is_choice(&value) => Ok(self.joined(value, want)),
                Some(len) => {
                    value.ty = is(self.program.types.many(mutable, of));
                    Ok(self.slice_of(value, len, want, span))
                }
                None => Err(value),
            },
            _ => Err(value),
        }
    }

    /// A pair where a slice is wanted: `(p, n)`, `(len: n, ptr: p)`. None
    /// for any other value.
    pub fn pair_slice(&mut self, value: Expr, want: TyId, prefix: &str) -> Result<Expr, Expr> {
        let TyKind::Slice { mutable, of } = *self.types().held(want) else { return Err(value) };
        let span = value.span;
        let order = match &value.kind {
            // (a tuple: an array literal of two elements is no pair)
            ExprKind::Tuple { parts, literal: Some(names), .. }
                if (parts.len() == 2 || names.iter().any(Option::is_some))
                    && matches!(value.ty, Ty::Is(ty) if matches!(self.types().kind(ty), TyKind::Tuple(_))) =>
            {
                // (a part with no name is the one of its place)
                let mut order = Vec::with_capacity(names.len());
                for (i, name) in names.iter().enumerate() {
                    order.push(match name.as_ref().map(|(name, at)| (name.as_str(), at)) {
                        None => i,
                        Some(("ptr", _)) => 0,
                        Some(("len", _)) => 1,
                        Some((name, at)) => {
                            let to = self.show(want);
                            self.error(*at, format!("{prefix}field '{name}' not found in {to}: a slice's fields are ptr and len"));
                            return Ok(Expr::error(span));
                        }
                    });
                }
                let to = self.show(want);
                let [ptr, len] = [0, 1].map(|part| order.contains(&part));
                if order.len() != 2 {
                    let missing = if ptr { "len" } else { "ptr" };
                    let hint = if order.len() < 2 { format!(": no value for {missing}") } else { String::new() };
                    self.error(span.start, format!("{prefix}{to} expects 2 fields, got {}{hint}", order.len()));
                    return Ok(Expr::error(span));
                }
                if !(ptr && len) {
                    let at = names[1].as_ref().map_or(parts[1].span.start, |(_, at)| *at);
                    let twice = if ptr { "ptr" } else { "len" };
                    self.error(at, format!("{prefix}{to}: field '{twice}' is given twice"));
                    return Ok(Expr::error(span));
                }
                Some(order[0] == 1)
            }
            _ => None,
        };
        let Some(swapped) = order else { return Err(value) };
        let ExprKind::Tuple { mut parts, .. } = value.kind else { unreachable!() };
        let second = parts.pop().unwrap();
        let first = parts.pop().unwrap();
        let (ptr, len) = if swapped { (second, first) } else { (first, second) };
        let many = self.program.types.many(mutable, of);
        let ptr = self.coerce(ptr, many, &format!("{prefix}slice pointer: "));
        let len = self.coerce(len, TyId::U32, &format!("{prefix}slice length: "));
        if ptr.is_error() || len.is_error() {
            return Ok(Expr::unknown(&[ptr, len], span));
        }
        // (the parts are computed in the order written)
        let (parts, order) = if swapped { (vec![len, ptr], Some(vec![1, 0])) } else { (vec![ptr, len], None) };
        Ok(Expr { kind: ExprKind::Tuple { parts, order, literal: None, constants: false }, ty: is(want), span })
    }

    /// The elements of an array literal given where a slice of `of` is
    /// wanted: an array of as many as are written.
    fn laid_elements(&mut self, e: ExprId, of: TyId, shown: TyId, prefix: &str) -> Expr {
        let ast = self.ast;
        let span = ast.expr(e).span;
        // (a string among bytes is as many elements as it has bytes)
        let each = |checker: &Self, element: ExprId| checker.spread(element, of).map_or(1, |bytes| bytes.len() as u64);
        let count = match &ast.expr(self.ungrouped(e)).kind {
            ast::ExprKind::Array(elements) => elements.iter().map(|&element| each(self, element)).sum::<u64>().into(),
            ast::ExprKind::Repeat { value, count } => match self.repeat_count(*count) {
                Some(n) => n.times(each(self, *value)),
                None => {
                    self.infer(*value);
                    return Expr::error(span);
                }
            },
            _ => return Expr::error(span),
        };
        if count.at_most(u32::MAX).no() {
            self.unsupported(span, "a literal of so many elements");
            return Expr::error(span);
        }
        let array = self.program.types.array(count, of);
        self.laid_for(e, array, shown, prefix)
    }

    /// The elements that are checked next are those of a literal shown as
    /// this type; a row of one lies in place, and is a part of it. Gives
    /// what they were among before.
    fn laid_among(&mut self, shown: TyId) -> Option<TyId> {
        let row = self.types().is_array(shown) && self.laid_in.is_some();
        if row {
            self.laid_in
        } else {
            self.laid_in.replace(shown)
        }
    }

    /// Whether a value holds the address of a cell of its own: of a
    /// literal written `mut`.
    fn holds_own_cell(&self, value: &Expr) -> bool {
        let mut found = false;
        value.each(&mut |part| {
            if let ExprKind::Data(id) | ExprKind::Cell { data: id, .. } = part.kind {
                let datum = &self.program.data[id.0 as usize];
                found |= datum.own && datum.name.is_none();
            }
        });
        found
    }

    /// A cell inside a literal laid out: it is laid out when the program
    /// is compiled, a function's too.
    fn inner_cell(&mut self, value: Expr, mutable: bool, span: Span) -> Expr {
        // (in a `data` every part is a constant: what is wrong with one is
        // said of the data, unless elements are what is laid out apart)
        let listed = matches!(&value.ty, Ty::Is(ty) if self.types().is_array(*ty)) && !span.text(self.source).starts_with('&');
        let cell = self.cell(value, mutable, span);
        if self.in_data && !listed {
            return cell;
        }
        if let (ExprKind::Cell { .. }, Some(around)) = (&cell.kind, self.laid_in) {
            let shown = self.show(around);
            // (what is laid out is the literal, after its `mut`)
            let written = span.text(self.source);
            let after = written.strip_prefix("mut").map_or(0, |rest| written.len() - rest.trim_start().len());
            self.error(
                span.start + after as u32,
                format!("an element of {shown} is laid out at compile time: its values must be constants"),
            );
            return Expr::error(span);
        }
        cell
    }

    /// The address of a string (`&"ab"`), given to a place that points to a
    /// slice or an address: a cell that holds the string as one.
    fn string_cell(&mut self, value: Expr, holds: TyId, prefix: &str) -> Expr {
        let span = value.span;
        // (in the cell it is the string by itself, with no `&` before it)
        if matches!(*self.types().held(holds), TyKind::Pointer { to, .. } if !self.types().is_array(to)) {
            let (from, to) = (self.show_ty(&value.ty), self.show(holds));
            self.error(span.start, format!("{prefix}cannot assign {from} to {to}"));
            return Expr::error(span);
        }
        let value = self.coerce(value, holds, prefix);
        if value.is_error() {
            return value;
        }
        self.cell(value, false, span)
    }

    /// The address of a literal that nothing gives a type where it is read.
    /// It has a place among the data, and nothing is laid out there: the
    /// numbers in it stay what they may be, however deep they are, until it
    /// meets the type of its place or a default closes it (`laid_out`).
    fn unlaid(&mut self, literal: Expr, written: ExprId, span: Span) -> Expr {
        let ty = self.id_of(&literal.ty);
        let pointer = self.program.types.pointer(false, ty);
        let address = self.program.types.unlaid(pointer);
        let strings = self.string_elements(&literal);
        let id = self.datum(Datum {
            bytes: Lay::Zeros(0),
            ty: address,
            viewed: false,
            align: 1,
            own: true,
            first: false,
            late: self.cx.test.is_some() || self.names().late,
            at: None,
            name: None,
            span: literal.span,
            order: 0,
        });
        self.open_literals.insert(id, Rc::new(Open { id, value: literal, written }));
        // (with no type given it is laid out where its function ends. One
        // of no type yet, by itself or through an address it holds, takes
        // the type it has by default here, and has its turn here)
        if self.types().undecided(ty) {
            if self.in_fresh.insert(id) {
                self.fresh.push(id);
            }
            if !strings.is_empty() {
                self.with_cell.insert(id, strings);
            }
        } else {
            self.wait(id);
            self.wait_with(id, strings);
        }
        Expr { kind: ExprKind::Data(id), ty: is(address), span }
    }

    /// A value that something reads through: the address of a literal has
    /// met no type, and none comes, so the literal has its default type.
    pub(super) fn decided(&mut self, value: Expr) -> Expr {
        match value.ty {
            Ty::Is(ty) if self.types().is_unlaid(ty) => self.defaulted(value, Taken::Nothing),
            _ => value,
        }
    }

    /// How a message shows the type of a value: of the address of a
    /// literal given no type, the type the literal is written with
    /// (`*int(1)` for `&1`), and so of the literals it holds the address of.
    pub fn shown_type(&self, value: &Expr) -> String {
        self.shown_address(value, false)
    }

    /// The same, for a value that is `in_set`, where no number has a range.
    pub(super) fn shown_address(&self, value: &Expr, in_set: bool) -> String {
        match self.literal_type(value) {
            Some((literal, &Ty::Is(ty))) => {
                let ty = if in_set { self.types().base(ty) } else { ty };
                format!("*{}", self.shown_alone(literal, ty))
            }
            Some((_, ty)) => format!("*{}", self.show_ty(ty)),
            None => self.show_ty(&value.ty),
        }
    }

    /// Of the address of a literal given no type: the literal, and the type
    /// it is written with.
    pub(super) fn literal_type(&self, value: &Expr) -> Option<(&Expr, &Ty)> {
        match &value.kind {
            ExprKind::Data(id) if self.still_unlaid(value) => self.open_literals.get(id).map(|open| (&open.value, &open.value.ty)),
            _ => None,
        }
    }

    /// Whether a value is the address of a literal that is not laid out yet.
    fn still_unlaid(&self, value: &Expr) -> bool {
        matches!(value.ty, Ty::Is(ty) if self.types().is_unlaid(ty))
    }

    /// The literals a value is the address of, as each is read with no type
    /// given: one written after `&`, the one of each branch of an `if`, or
    /// of each element that an index into a literal may pick. None where it
    /// may be anything else, an address that exists already. (A none beside
    /// them is one of whatever they are given for.)
    pub(super) fn open_literals(&self, value: &Expr) -> Option<Vec<Rc<Open>>> {
        // (one that is laid out is an address that exists; a string has its
        // bytes, and fills what it is given for)
        if !matches!(value.kind, ExprKind::Data(_)) && !self.still_unlaid(value) && !self.makes_string(value) {
            return None;
        }
        let mut makers = Vec::new();
        if !self.makers(value, &mut makers) {
            return None;
        }
        let literal = |maker: &Expr| match &maker.kind {
            ExprKind::Data(id) => {
                let open = self.open_literals.get(id)?;
                (self.still_unlaid(maker) || self.strings.contains_key(id)).then(|| open.clone())
            }
            _ => None,
        };
        let all: Option<Vec<_>> = makers.into_iter().filter(|maker| maker.ty != Ty::Is(TyId::NONE)).map(literal).collect();
        all.filter(|all| !all.is_empty())
    }

    /// The expressions that a value is one of: through branches, and
    /// through what is taken of a literal, in turn. False where something
    /// else gives it.
    pub(super) fn makers<'e>(&self, value: &'e Expr, out: &mut Vec<&'e Expr>) -> bool {
        match &value.kind {
            ExprKind::If { branches, otherwise, .. } => {
                let blocks = branches.iter().map(|(_, block)| block).chain(otherwise);
                blocks.filter_map(|block| block.value.as_deref()).all(|value| self.makers(value, out))
            }
            ExprKind::Part { of, index } => {
                let mut wholes = Vec::new();
                self.makers(of, &mut wholes)
                    && wholes.into_iter().all(|whole| match &whole.kind {
                        // (an index may pick any element)
                        ExprKind::Tuple { parts, literal: Some(_), .. } if self.types().is_array(whole.ty()) => {
                            parts.iter().all(|part| self.makers(part, out))
                        }
                        ExprKind::Tuple { parts, literal: Some(_), order, .. } => self.makers(&parts[part_of(order, *index as usize)], out),
                        ExprKind::Repeat(element, ..) => self.makers(element, out),
                        _ => false,
                    })
            }
            _ => {
                out.push(value);
                true
            }
        }
    }

    /// The address in a slice that is one of a literal, whole.
    fn slice_of_literal<'e>(&self, value: &'e Expr) -> Option<&'e Expr> {
        match &value.kind {
            ExprKind::Tuple { parts, literal: None, order: None, .. } if matches!(self.types().held(value.ty()), TyKind::Slice { .. }) => {
                let [ptr, len] = &parts[..] else { return None };
                let written = ptr.span == value.span && len.span == value.span;
                (written && matches!(ptr.kind, ExprKind::Data(_) | ExprKind::Cell { .. })).then_some(ptr)
            }
            _ => None,
        }
    }

    /// The branches of an `if` are each given a type.
    pub(super) fn branches_to(&mut self, mut value: Expr, want: TyId, prefix: &str) -> Expr {
        let span = value.span;
        let mut members = Vec::new();
        branch_values(&value, &mut members);
        self.set_waits(&members, want);
        let ExprKind::If { branches, otherwise, .. } = &mut value.kind else { return self.coerce(value, want, prefix) };
        let (mut refused, mut unsure) = (false, false);
        for value in branches.iter_mut().map(|(_, block)| block).chain(otherwise).filter_map(|block| block.value.as_deref_mut()) {
            let given = std::mem::replace(value, Expr::error(span));
            *value = self.coerce_part(given, want, prefix);
            (refused, unsure) = (refused | value.is_error(), unsure | value.unsure());
        }
        value.ty = is(want);
        if refused {
            Expr::unknown_if(unsure, span)
        } else {
            value
        }
    }

    /// The address of a literal that was read with no type meets one, or
    /// takes the one it has by default: here, and nowhere else, the literal
    /// is laid out, as it is where the type is written there. Err for any
    /// other value, and for a type that no literal is laid out for.
    pub(super) fn laid_out(&mut self, value: Expr, want: TyId, prefix: &str) -> Result<Expr, Expr> {
        if self.open_literals(&value).is_none() {
            return Err(value);
        }
        let span = value.span;
        // (what is no address is said of all the branches together)
        if matches!(value.kind, ExprKind::If { .. }) && self.types().takes_pointer(want) {
            // (they agreed on no type, so what is wrong with one is said of
            // it, and not of where the `if` goes)
            return Ok(self.branches_to(value, want, ""));
        }
        // (a part of a literal: the literal is given the type there)
        if matches!(value.kind, ExprKind::Part { .. }) {
            return self.follow(value, want, prefix);
        }
        let ExprKind::Data(id) = value.kind else { return Err(value) };
        let open = self.open_literals[&id].clone();
        // (what a string fills is `string_given`)
        if self.strings.contains_key(&id) {
            return Err(value);
        }
        let open_ty = self.id_of(&open.value.ty);
        let (to, elements) = match *self.types().held(want) {
            TyKind::Pointer { to, .. } => (to, None),
            TyKind::Slice { of, .. } | TyKind::Many { to: of, .. } => (of, Some(of)),
            _ => return Err(value),
        };
        if self.types().writable(want) {
            self.needs_mut(open.written, want, prefix);
            return Ok(Expr::error(span));
        }
        if elements.is_none() && self.other_layout(open.written, to, want, prefix) {
            return Ok(Expr::error(span));
        }
        let mut literal = open.value.clone();
        let to = match (elements, self.types().kind(open_ty)) {
            (None, _) => {
                literal = self.strings_spread_in(literal, to, prefix);
                to
            }
            (Some(of), TyKind::Array { .. }) => {
                // (an array of as many as are written)
                let any = self.program.types.array(1u32, of);
                literal = self.strings_spread_in(literal, any, prefix);
                let TyKind::Array { len, .. } = self.types().kind(literal.ty()) else { return Err(value) };
                let len = len.clone();
                self.program.types.array(len, of)
            }
            _ => return Err(value),
        };
        // (strings, which are addresses by themselves, laid out as their
        // bytes: that is no literal that waited)
        let addresses = |ty: TyId| matches!(*self.types().kind(ty), TyKind::Array { elem, .. } if self.types().takes_pointer(elem));
        let spread = addresses(open_ty) && !addresses(to);
        let own = self.default_of(value.ty());
        // (a member of a set is of the type that the set is given, and a part
        // of a literal takes the type there from the literal)
        let undecided = self.types().undecided(value.ty());
        let retyped = self.within && (undecided || self.default_with(value.ty(), !self.no_place) != want);
        let mut strings = self.with_cell.remove(&id).unwrap_or_default();
        // (each that is laid out with a cell has its turn there)
        let types = self.types();
        if let TyKind::Array { elem, .. } = *types.kind(to) {
            if matches!(*types.held(elem), TyKind::Pointer { to, .. } if types.takes_pointer(to)) {
                strings.clear();
            }
        }
        // (and one for a pointer to an address is a cell for that, which has
        // its turn where it is read, right after what lies there)
        let waits = !spread && !self.types().takes_pointer(to) && (self.placing > 0 || self.agreeing > 0);
        if !waits {
            strings.iter().for_each(|&string| self.string_met(string));
        }
        let ranged = if own == want {
            let ranged = self.default_of(open_ty);
            (self.types().base(ranged) != ranged).then_some(ranged)
        } else {
            self.laid_ranged
        };
        let around = (self.laid_in.replace(want), std::mem::replace(&mut self.within, true));
        let laid = self.laid_as_elements(literal, to, want, prefix);
        (self.laid_in, self.within) = around;
        // (its own, and not that of a literal in it)
        self.laid_ranged = ranged;
        if laid.is_error() {
            return Ok(Expr::unknown(&[laid], span));
        }
        let cell = self.cell(laid, false, span);
        if let ExprKind::Data(id) | ExprKind::Cell { data: id, .. } = &cell.kind {
            if waits {
                self.waits(&cell);
                self.wait_with(*id, strings);
                if retyped {
                    self.retyped.insert(*id);
                }
            } else {
                self.has_turn(*id);
            }
        }
        if cell.is_error() {
            return Ok(cell);
        }
        // (a brand takes the literal as what it is a brand of)
        let there = self.types().there(want);
        let bare = self.types().unbranded(there);
        // (the address of an array is a slice of it as it stands: that is
        // the literal's own type, and no turn of it)
        let sliced = match self.types().kind(bare) {
            TyKind::Slice { .. } => self.sliced(cell, bare),
            _ => Err(cell),
        };
        let mut value = match sliced {
            Ok(slice) => slice,
            Err(cell) => self.coerce(cell, bare, prefix),
        };
        if !value.is_error() {
            value.ty = is(there);
        }
        Ok(self.coerce(value, want, prefix))
    }

    /// The address of a literal in a set, of the type that the set agrees
    /// on, and so the ones that the literal holds: nothing is laid out for
    /// them yet, and their numbers are still what they may be.
    pub(super) fn still_open(&mut self, value: Expr, want: TyId) -> Expr {
        self.opened(value, want, false)
    }

    /// `still_open`, of what a literal in the set holds where `inner`.
    fn opened(&mut self, mut value: Expr, want: TyId, inner: bool) -> Expr {
        let Ty::Is(have) = value.ty else { return value };
        if !self.types().holds_unlaid(have) {
            return value;
        }
        // (beside an address that exists it is of the type there, and so
        // is what is dropped beside it of the one it has by default)
        if !self.types().literal(want) {
            return self.coerce(value, want, "");
        }
        let span = value.span;
        let give = |checker: &mut Self, part: &mut Expr, want: TyId| {
            let given = std::mem::replace(part, Expr::error(span));
            *part = checker.opened(given, want, inner);
        };
        match &mut value.kind {
            ExprKind::If { branches, otherwise, .. } => {
                let blocks = branches.iter_mut().map(|(_, block)| block).chain(otherwise);
                blocks.filter_map(|block| block.value.as_deref_mut()).for_each(|part| give(self, part, want));
                value.ty = is(want);
            }
            ExprKind::Part { of, index } => {
                let want = match self.types().kind(of.ty()) {
                    TyKind::Array { len, .. } => {
                        let len = len.clone();
                        self.program.types.array(len, want)
                    }
                    TyKind::Tuple(fields) => {
                        let mut fields = fields.clone();
                        fields[*index as usize].ty = want;
                        self.program.types.tuple(fields)
                    }
                    _ => return value,
                };
                give(self, of, want);
            }
            ExprKind::Repeat(element, ..) => {
                if let TyKind::Array { elem, .. } = *self.types().kind(want) {
                    give(self, element, elem);
                }
            }
            ExprKind::Tuple { parts, literal: Some(names), .. } => match self.types().kind(want).clone() {
                TyKind::Array { elem, .. } => parts.iter_mut().for_each(|part| give(self, part, elem)),
                TyKind::Tuple(fields) => {
                    for (i, (part, name)) in parts.iter_mut().zip(names).enumerate() {
                        let field = match name {
                            Some((name, _)) => fields.iter().find(|field| field.name.as_ref() == Some(name)),
                            None => fields.get(i),
                        };
                        if let Some(field) = field {
                            give(self, part, field.ty);
                        }
                    }
                }
                _ => {}
            },
            ExprKind::Data(_) if self.types().is_unlaid(have) && !self.types().is_unlaid(want) => {
                return self.coerce(value, want, "");
            }
            ExprKind::Data(id) if self.types().is_unlaid(have) => {
                let id = *id;
                let open = &self.open_literals[&id];
                // (a slice of the literal is of as many as it has: an
                // element that is decided is given to the whole array)
                let to = match (self.types().kind(want), self.types().kind(open.value.ty())) {
                    (&TyKind::Pointer { to, .. }, _) => to,
                    (&TyKind::Slice { of, .. }, TyKind::Array { len, .. }) => {
                        let len = len.clone();
                        self.program.types.array(len, of)
                    }
                    _ => return value,
                };
                let open = &self.open_literals[&id];
                if inner && have != want {
                    self.retyped.insert(id);
                }
                let literal = self.opened(open.value.clone(), to, true);
                let written = self.open_literals[&id].written;
                self.open_literals.insert(id, Rc::new(Open { id, value: literal, written }));
                value.ty = is(want);
            }
            _ => {}
        }
        value
    }

    /// An array literal in a literal that is laid out, read with no type
    /// given: where an address is wanted it is laid out with it, as it
    /// is where the type is given while it is read (`literal_to`).
    pub(super) fn laid_with(&mut self, value: Expr, want: TyId, prefix: &str) -> Result<Expr, Expr> {
        let written = matches!(value.kind, ExprKind::Tuple { literal: Some(_), .. } | ExprKind::Repeat(..));
        if !written || (self.laying == 0 && self.laid_in.is_none()) || self.types().writable(want) {
            return Err(value);
        }
        let Ty::Is(have) = value.ty else { return Err(value) };
        let TyKind::Array { len, .. } = self.types().kind(have).clone() else { return Err(value) };
        let to = match *self.types().held(want) {
            TyKind::Pointer { to, .. } if self.types().is_array(to) => to,
            TyKind::Slice { of, .. } | TyKind::Many { to: of, .. } => self.program.types.array(len, of),
            _ => return Err(value),
        };
        let span = value.span;
        let literal = self.strings_spread(value, to);
        let laid = self.laid_as_elements(literal, to, want, prefix);
        if laid.is_error() {
            return Ok(Expr::unknown(&[laid], span));
        }
        let cell = self.inner_cell(laid, false, span);
        Ok(if cell.is_error() { cell } else { self.coerce(cell, want, prefix) })
    }

    /// `strings_spread`, where a string among the elements is refused as what
    /// the literal is given to is: `argument 1: `.
    fn strings_spread_in(&mut self, literal: Expr, to: TyId, prefix: &str) -> Expr {
        if prefix.is_empty() {
            return self.strings_spread(literal, to);
        }
        let around = std::mem::replace(&mut self.string_prefix, prefix.to_string());
        let literal = self.strings_spread(literal, to);
        self.string_prefix = around;
        literal
    }

    /// How many elements of a type an array literal is laid out as: a string
    /// among bytes is as many as it has bytes. None for any other value.
    pub(super) fn laid_count(&self, literal: &Expr, elem: TyId) -> Option<Count> {
        let count = |part: &Expr| match self.written_string(part) {
            Some(bytes) if self.one_byte(elem) => bytes.len() as u32,
            _ => 1,
        };
        match &literal.kind {
            ExprKind::Tuple { parts, literal: Some(_), .. } => Some(parts.iter().map(count).sum::<u32>().into()),
            ExprKind::Repeat(part, n, _) => Some(n.times(count(part))),
            _ => None,
        }
    }

    /// An array literal that was read with no type given, laid out as `to`:
    /// the strings among elements of one byte are as many elements as they
    /// have bytes (`spread`, for one that is written there).
    fn strings_spread(&mut self, mut literal: Expr, to: TyId) -> Expr {
        let TyKind::Array { elem, .. } = *self.types().kind(to) else { return literal };
        // (one that is an element: the bytes of it)
        let element = |checker: &mut Self, part: Expr| match checker.written_string(&part) {
            Some(_) if checker.types().is_array(elem) && checker.string_as_values_text(elem).is_some() => {
                let said = checker.string_as_values_text(elem).unwrap_or_default();
                checker.error(part.span.start, said);
                Expr::error(part.span)
            }
            Some(bytes) if checker.types().is_array(elem) && checker.filled(elem).is_some() => {
                checker.string_row(&bytes, elem, part.span, "")
            }
            Some(_) => part,
            None => checker.strings_spread(part, elem),
        };
        let span = literal.span;
        let array = matches!(literal.ty, Ty::Is(ty) if self.types().is_array(ty));
        match &mut literal.kind {
            ExprKind::Tuple { parts, literal: Some(names), .. } if array => {
                let strings = parts.iter().any(|part| self.written_string(part).is_some());
                let mut spread = Vec::with_capacity(parts.len());
                // (among strings each of the others is given its place by
                // itself, as it is where the type is written)
                let alone = strings && !self.is_compound(elem) && !self.types().takes_pointer(elem);
                for part in std::mem::take(parts) {
                    let among = self.written_string(&part).and_then(|bytes| self.string_among(&bytes, elem, part.span));
                    match among {
                        Some(elements) => spread.extend(elements),
                        None if alone => spread.push(self.coerce(part, elem, "")),
                        None => spread.push(element(self, part)),
                    }
                }
                // (strings have a type, and so has what is made of them)
                if strings && !self.types().takes_pointer(elem) {
                    literal.ty = is(self.program.types.array(spread.len() as u32, elem));
                }
                *names = vec![None; spread.len()];
                *parts = spread;
            }
            ExprKind::Repeat(repeated, n, _) => {
                let given = std::mem::replace(&mut **repeated, Expr::error(span));
                match self.written_string(&given).and_then(|bytes| self.string_among(&bytes, elem, given.span)) {
                    Some(parts) => {
                        let len = parts.len() as u32;
                        let row = self.program.types.array(len, elem);
                        let refused = parts.iter().any(Expr::is_error).then(|| Expr::unknown(&parts, span));
                        let kind = ExprKind::Tuple { literal: Some(vec![None; parts.len()]), parts, order: None, constants: false };
                        **repeated = if let Some(refused) = refused { refused } else { Expr { kind, ty: is(row), span } };
                        literal.ty = is(self.program.types.array(n.times(len), elem));
                    }
                    None => {
                        let strings = self.written_string(&given).is_some();
                        **repeated = element(self, given);
                        if strings && !self.types().takes_pointer(elem) {
                            literal.ty = is(self.program.types.array(&*n, elem));
                        }
                    }
                }
            }
            _ => {}
        }
        literal
    }

    // ------------------------------------------------------------------ cells

    /// Whether what a literal lays out has a size: it is a sequence in
    /// memory, of one element where it is no array.
    fn laid_sized(&mut self, ty: TyId, at: u32) -> bool {
        if self.placeless(ty, at) {
            return false;
        }
        let (len, elem) = match *self.types().kind(ty) {
            TyKind::Array { ref len, elem } => (len.clone(), elem),
            _ => (Count::from(1u32), ty),
        };
        if elem.is_error() || self.types().size(elem).any().may() {
            return true;
        }
        let shown = format!("[{len}]{}", self.show(elem));
        self.sequence_check(at, &shown, elem, false);
        false
    }

    /// A value laid out in memory, and its address. Its constant parts are
    /// its bytes; what is known only where the program runs is stored
    /// there each time the address is asked for.
    pub fn cell(&mut self, value: Expr, mutable: bool, span: Span) -> Expr {
        let ty = value.ty();
        // (where the literal is written: what is too large is said there)
        let written = value.span;
        if !self.laid_sized(ty, written.start) {
            return Expr::error(span);
        }
        let promised = self.promised_in(&value);
        let mut stores = Vec::new();
        let Some(bytes) = self.lay_of(value, 0, true, &mut stores) else {
            self.unsupported(span, "this literal in memory");
            return Expr::error(span);
        };
        let own = mutable || !stores.is_empty();
        let data = self.datum(Datum {
            bytes,
            ty,
            viewed: false,
            align: self.types().align(ty) as u8,
            own,
            first: false,
            late: self.cx.test.is_some() || self.names().late,
            at: None,
            name: None,
            span: written,
            order: 0,
        });
        self.program.promised.extend(promised.into_iter().map(|id| (Some(data), id)));
        let pointer = self.program.types.pointer(mutable, ty);
        // (what is known only where the program runs is stored into the
        // cell here, each time: a write of memory as any store is)
        if !stores.is_empty() {
            self.stored();
        }
        let kind = if stores.is_empty() { ExprKind::Data(data) } else { ExprKind::Cell { data, stores } };
        Expr { kind, ty: is(pointer), span }
    }

    pub fn datum(&mut self, datum: Datum) -> DataId {
        // (an expression checked again lays its literal out once. A cell
        // that holds the address of what was laid out where it is written
        // itself is another cell, the next at that place: no data holds
        // its own address, so the data name each other in one direction,
        // the later the earlier, and a walk of them ends)
        let mut key = (datum.span.start, datum.span.end, datum.first, 0);
        let written = datum.span;
        while let Some(&id) = self.notes.cells(written).get(&key) {
            if !datum.bytes.names(id) {
                self.program.data[id.0 as usize] = datum;
                self.takes_turn(id);
                return id;
            }
            key.3 += 1;
        }
        let id = DataId(self.program.data.len() as u32);
        self.program.data.push(datum);
        self.takes_turn(id);
        self.notes.cells(written).insert(key, id);
        id
    }

    /// The value of a data that writes no type, of the type it has by
    /// default. It is given that as a type that is declared, after all of it
    /// is read. An array lays out what its elements hold the address of. In
    /// a tuple with a number of no type in it, the strings that lie as the
    /// elements of an array meet the slices they are given as with the part
    /// that they are in; with none, nothing in it has a type to meet.
    fn given_by_default(&mut self, written: ExprId) -> Expr {
        let value = self.infer(written);
        let Ty::Is(ty) = value.ty else { return self.declared_as(value) };
        let (array, open) = (self.types().is_array(ty), self.types().undecided(ty));
        let turns = self.turns.len();
        self.placing += array as u32;
        let value = self.declared_as(value);
        self.placing -= array as u32;
        if let (true, ExprKind::Tuple { parts, .. }) = (open && !array, &value.kind) {
            let mut given = self.turns.split_off(turns);
            given.extend(self.slices_unmet(&value));
            let parts: Vec<u32> = parts.iter().map(|part| part.span.start).collect();
            given.sort_by_key(|id| parts.partition_point(|&at| at <= self.program.data[id.0 as usize].span.start));
            for id in given {
                if self.strings.contains_key(&id) {
                    self.string_met(id);
                } else if !self.waiting.contains(&id) {
                    self.takes_turn(id);
                }
            }
        }
        value
    }

    /// The strings in a value that it holds as slices, and that wait for the
    /// type which makes them that.
    pub(super) fn slices_unmet(&self, value: &Expr) -> Vec<DataId> {
        let mut strings = Vec::new();
        value.each(&mut |part| {
            if let Some(Expr { kind: ExprKind::Data(id), .. }) = self.slice_of_literal(part) {
                strings.extend((self.strings.contains_key(id) && !self.met.contains(id)).then_some(*id));
            }
        });
        strings
    }

    /// The strings that are parts of a literal, with no type written on
    /// them.
    fn string_elements(&self, value: &Expr) -> Vec<DataId> {
        let ExprKind::Tuple { parts, literal: Some(_), .. } = &value.kind else { return Vec::new() };
        let string = |part: &Expr| match self.slice_of_literal(part).unwrap_or(part).kind {
            ExprKind::Data(id) if self.strings.contains_key(&id) => Some(id),
            _ => None,
        };
        let written = |part: &&Expr| part.span.text(self.source).trim_end_matches([')', ' ', '\n']).ends_with('"');
        parts.iter().filter(written).filter_map(string).collect()
    }

    /// The strings among the parts of a literal that waits have met no type
    /// either (it may still be laid out as bytes), and wait
    /// with it: they are laid out where it is, before it.
    fn wait_with(&mut self, cell: DataId, strings: Vec<DataId>) {
        if strings.is_empty() || !self.waiting.contains(&cell) {
            return;
        }
        for string in &strings {
            self.met.remove(string);
        }
        self.with_cell.insert(cell, strings);
    }

    /// A literal that is read for a type meets it once all of it is read:
    /// what its parts lay out has its turn then, in the order written, after
    /// what a value by itself in it (a call, a constructor) laid out as it
    /// was read.
    pub(super) fn meets<T>(&mut self, read: impl FnOnce(&mut Self) -> T) -> T {
        if self.meeting.is_some() {
            return read(self);
        }
        self.meeting = Some(Vec::new());
        let value = read(self);
        for id in self.meeting.take().unwrap_or_default() {
            if !self.waiting.contains(&id) {
                self.takes_turn(id);
            }
        }
        value
    }

    /// The strings that are elements of an array, given to a place that has
    /// a type, meet it in the order written: also where a branch or a part
    /// that is taken gives one, which had its type before the array. One that
    /// a cell holds there meets its type with that cell.
    pub(super) fn strings_met(&mut self, parts: &[Expr], elem: TyId) {
        let mut given = Vec::new();
        parts.iter().for_each(|part| self.strings_given(part, &mut given));
        if matches!(*self.types().held(elem), TyKind::Pointer { to, .. } if self.types().takes_pointer(to)) {
            for id in given {
                self.met.remove(&id);
            }
            return;
        }
        // (where none has met a type, they all do later)
        if self.placing == 0 && given.iter().any(|id| self.met.contains(id)) {
            self.met.extend(&given);
            self.meeting.iter_mut().for_each(|meeting| meeting.extend(&given));
        }
    }

    /// The strings of a part of a tuple that meets its type lie after what
    /// the parts before it laid out as they met theirs: after `turns`.
    pub(super) fn strings_after(&mut self, part: &Expr, turns: usize) {
        if self.turns.len() == turns || self.agreeing > 0 || self.placing > 0 || self.laid_in.is_some() {
            return;
        }
        let mut given = Vec::new();
        self.strings_given(part, &mut given);
        given.retain(|id| self.met.contains(id));
        given.into_iter().for_each(|id| self.takes_turn(id));
    }

    /// The strings that a part of a literal is, or is one of, and that meet
    /// the part's type with it. (Branches that are not of one type by
    /// themselves met it before: the place decides of those.)
    pub(super) fn strings_given(&self, part: &Expr, out: &mut Vec<DataId>) {
        let part = self.slice_of_literal(part).unwrap_or(part);
        match &part.kind {
            ExprKind::Data(id) if self.strings.contains_key(id) => out.push(*id),
            ExprKind::Tuple { parts, literal: Some(_), .. } => parts.iter().for_each(|part| self.strings_given(part, out)),
            ExprKind::Repeat(element, ..) => self.strings_given(element, out),
            ExprKind::If { .. } | ExprKind::Part { .. } => {
                let mut makers = Vec::new();
                if !self.makers(part, &mut makers) {
                    return;
                }
                let mut len = None;
                let alike = makers.iter().all(|maker| match &self.slice_of_literal(maker).unwrap_or(maker).kind {
                    ExprKind::Data(id) => self.strings.get(id).is_some_and(|string| *len.get_or_insert(string.len()) == string.len()),
                    ExprKind::Tuple { literal: Some(_), .. } => true,
                    _ => false,
                });
                if alike {
                    makers.into_iter().for_each(|maker| self.strings_given(maker, out));
                }
            }
            _ => {}
        }
    }

    /// One of the data takes the next turn among them.
    fn takes_turn(&mut self, id: DataId) {
        for string in self.with_cell.remove(&id).unwrap_or_default() {
            self.string_met(string);
        }
        self.turns.push(id);
        self.program.data[id.0 as usize].order = self.turns.len() as u32;
        if let Some(meeting) = &mut self.meeting {
            meeting.push(id);
        }
    }

    /// An argument that is read before its type is known meets it later,
    /// after the arguments before it: what a value by itself in it (a call,
    /// a constructor) laid out as it was `read` has its turn there again.
    pub(super) fn turns_again(&mut self, read: &[DataId]) {
        for &id in read {
            if !self.waiting.contains(&id) {
                self.takes_turn(id);
            }
        }
    }

    /// The literal that an argument is the address of has met its type, also
    /// where that is the one it has by itself.
    pub(super) fn has_met(&mut self, argument: &Expr) {
        if let ExprKind::Data(id) | ExprKind::Cell { data: id, .. } = self.slice_of_literal(argument).unwrap_or(argument).kind {
            if self.placing == 0 && self.agreeing == 0 && self.waiting.contains(&id) {
                self.has_turn(id);
                self.takes_turn(id);
            }
        }
    }

    /// What is wrong with the parts of a literal, each said between two of
    /// `said`, is said in another order than the one they are checked in.
    fn said_in(&mut self, said: &[usize], order: impl Iterator<Item = usize>) {
        let first = said[0];
        let mut tail: Vec<_> = self.diagnostics.drain(first..).map(Some).collect();
        for part in order {
            self.diagnostics.extend(tail[said[part] - first..said[part + 1] - first].iter_mut().filter_map(Option::take));
        }
    }

    /// The end of a function, of a test, or of the module's declarations:
    /// what was given no type there is laid out after what was. The
    /// addresses of literals first, the last written first, and then the
    /// strings that met no type, in the order written.
    pub fn settle_data(&mut self) {
        // (an outer one before those written in it, which keep their order,
        // but for those that took their type from it: `true` once they have
        // had their turn)
        let fresh = std::mem::take(&mut self.fresh);
        let retyped = std::mem::take(&mut self.retyped);
        self.in_fresh.clear();
        let mut left: HashSet<DataId> = std::mem::take(&mut self.waiting);
        for id in fresh.into_iter().rev() {
            let mut todo = vec![(id, false)];
            while let Some((id, ready)) = todo.pop() {
                if !left.contains(&id) {
                    continue;
                }
                let mut named = Vec::new();
                self.program.data[id.0 as usize].bytes.named(&mut named);
                named.retain(|inner| retyped.contains(inner) != ready);
                if ready {
                    left.remove(&id);
                    self.takes_turn(id);
                } else {
                    todo.push((id, true));
                }
                todo.extend(named.into_iter().rev().map(|inner| (inner, false)));
            }
        }
        for id in std::mem::take(&mut self.unplaced) {
            self.string_met(id);
        }
    }

    /// The address of a literal waits for the end of its function, as one
    /// given no type does: in a function a member of a set, which meets
    /// what the set is given to; a part of a tuple that takes nothing
    /// from its place; and what an element of an array laid out names the
    /// address of, but an array in a struct. A literal that holds its
    /// address lays it out before, where it holds it. (A data's value is
    /// given its type from the declaration down, so a member of a set in
    /// it that is no such array waits as a part of a tuple does. An array
    /// that a zero ends lies before the other data and waits for none.)
    fn waits(&mut self, cell: &Expr) {
        if let ExprKind::Data(id) | ExprKind::Cell { data: id, .. } = &cell.kind {
            if self.program.data[id.0 as usize].first {
                return;
            }
            self.wait(*id);
        }
    }

    /// A literal is laid out where its function ends.
    fn wait(&mut self, id: DataId) {
        if self.waiting.insert(id) && self.in_fresh.insert(id) {
            self.fresh.push(id);
        }
    }

    /// A literal that waited has its turn: it has no place in those that
    /// wait any more.
    fn has_turn(&mut self, id: DataId) {
        self.waiting.remove(&id);
        self.in_fresh.remove(&id);
    }

    /// The literals that a value holds the address of, and the ones that
    /// those hold in turn.
    pub(super) fn literals_in(&self, value: &Expr, out: &mut Vec<Rc<Open>>) {
        let mut next = out.len();
        self.held_literals(value, out);
        while let Some(open) = out.get(next).cloned() {
            self.held_literals(&open.value, out);
            next += 1;
        }
    }

    /// The literals that a literal holds the address of.
    pub(super) fn held_literals(&self, value: &Expr, out: &mut Vec<Rc<Open>>) {
        match &value.kind {
            ExprKind::Tuple { parts, literal: Some(_), .. } => parts.iter().for_each(|part| self.held_literals(part, out)),
            ExprKind::Repeat(element, ..) => self.held_literals(element, out),
            _ => out.extend(self.open_literals(value).unwrap_or_default()),
        }
    }

    /// A string meets the type of its place: it is laid out in that
    /// turn, after what was laid out while it had no place yet.
    pub fn string_met(&mut self, id: DataId) {
        if self.strings.contains_key(&id) && self.met.insert(id) {
            self.takes_turn(id);
        }
    }

    /// The strings that a value is the address of have the type written on
    /// it: each is data that exists, and no literal that a place gives one.
    pub(super) fn strings_typed(&mut self, value: &Expr) {
        let mut makers = Vec::new();
        self.makers(value, &mut makers);
        for maker in makers {
            if let ExprKind::Data(id) = maker.kind {
                self.string_met(id);
                self.strings.remove(&id);
            }
        }
    }

    /// The bytes of a value as it lies in memory, `at` bytes into its
    /// cell. A part that is no constant is zeros, and is given with where
    /// it lies. None for a value that has no bytes of its own.
    fn lay_of(&mut self, value: Expr, at: u32, top: bool, stores: &mut Vec<(Option<u32>, Expr)>) -> Option<Lay> {
        let ty = value.ty();
        let value_span = value.span;
        let size = self.types().laid(ty);
        // (a cast of a struct, an array or an enum is computed where the
        // program runs)
        if size > 0 && self.casts.contains(&value_span) {
            stores.push((Some(at), value));
            return Some(Lay::Zeros(size));
        }
        // An address worked out from other data, and a range of data, are
        // known once the data is laid out
        if let Some((Some(id), more)) = self.static_address(&value) {
            return Some(Lay::Address(id, more));
        }
        // (so is a part of a tuple written out that has registers of its
        // own, where nothing runs for the others: as in a global)
        if let Some(part) = self.field_alone(&value).filter(|part| self.is_initial(part)) {
            return self.lay_of(part.clone(), at, top, stores);
        }
        // (a none is zeros, also one that is the range of data or the
        // address of an element that is not there)
        if self.static_none(&value) {
            return Some(Lay::Zeros(size));
        }
        if matches!(value.kind, ExprKind::Range { .. } | ExprKind::View { .. }) {
            if let Some(((id, more), len)) = self.static_slice(&value) {
                let start = id.map_or_else(|| Lay::Bytes(more.to_le_bytes().to_vec()), |id| Lay::Address(id, more));
                return Some(Lay::Seq(vec![start, Lay::Bytes(len.to_le_bytes().to_vec())]));
            }
        }
        match value.kind {
            // A literal laid out in a cell of its own, with parts of its
            // own to store: its address is a constant of this cell, and
            // its stores run where it is written
            ExprKind::Cell { data, .. } => {
                stores.push((None, value));
                Some(Lay::Address(data, 0))
            }
            ExprKind::Tuple { .. } if value.is_inner_cell(self.types()) => {
                let [address, len] = value.pair(self.types())?;
                let (ExprKind::Cell { data, .. }, Some(len @ (Const::Int(_) | Const::Open(_)))) = (&address.kind, len.constant()) else {
                    return None;
                };
                let lay = Lay::Seq(vec![Lay::Address(*data, 0), Lay::Bytes(self.const_bytes(len, TyId::U32))]);
                stores.push((None, value));
                Some(lay)
            }
            ExprKind::Tuple { parts, order, .. } => {
                // (a slice is one part: both of its registers are stored
                // where one is computed. Of a slice written as the two the
                // other is also its bytes, as a part of a struct is)
                if matches!(self.types().held(ty), TyKind::Slice { .. }) {
                    let (mut out, mut computed) = (Vec::new(), Vec::new());
                    for field in 0..parts.len() {
                        out.push(self.lay_of(parts[part_of(&order, field)].clone(), at, false, &mut computed)?);
                    }
                    if computed.is_empty() {
                        return Some(Lay::Seq(out));
                    }
                    let written = parts.windows(2).any(|two| two[0].span != two[1].span);
                    let kind = ExprKind::Tuple { parts, order, literal: None, constants: false };
                    stores.push((Some(at), Expr { kind, ty: is(ty), span: value_span }));
                    return Some(if written { Lay::Seq(out) } else { Lay::Zeros(size) });
                }
                // Each part where its field lies. The stores run in the
                // order the parts are written.
                let count = parts.len();
                let elements = top && matches!(self.types().kind(ty), TyKind::Array { .. });
                let field_of: Vec<usize> = match &order {
                    None => (0..count).collect(),
                    Some(order) => {
                        let mut field_of = vec![0; count];
                        for (field, &part) in order.iter().enumerate() {
                            field_of[part as usize] = field;
                        }
                        field_of
                    }
                };
                let mut laid: Vec<Option<Lay>> = (0..count).map(|_| None).collect();
                for (part, mut value) in parts.into_iter().enumerate() {
                    let field = field_of[part];
                    let offset = self.types().offset_of(ty, field) as u32;
                    // (a struct made as one that lies otherwise lies here as
                    // the field of this one does)
                    if self.is_compound(value.ty()) {
                        value = self.passed(value, self.types().part(ty, field));
                    }
                    // An element of an array written out is stored whole
                    // where a part of it is computed; a row is its elements
                    let row = matches!(self.types().kind(value.ty()), TyKind::Array { .. });
                    laid[field] = Some(match (elements, row) {
                        (true, false) => self.lay_element(value, at + offset, stores)?,
                        _ => self.lay_of(value, at + offset, elements && row, stores)?,
                    });
                }
                let mut laid: Vec<Lay> = laid.into_iter().map(|l| l.unwrap_or(Lay::Zeros(0))).collect();
                if let Some(padding) = self.types().padding(ty) {
                    laid = laid.into_iter().zip(padding).flat_map(|(field, after)| [field, Lay::Zeros(after)]).collect();
                }
                Some(Lay::Seq(laid))
            }
            // A variant: its tag, its fields as a struct's are laid out, and
            // zeros up to the largest payload. One with a part that is
            // computed is stored whole, its tag too
            ExprKind::Variant { index, ref parts, ref order } => {
                let whole = value.clone();
                let (parts, order) = (parts.clone(), order.clone());
                let mut computed = Vec::new();
                let tag = self.types().tag(ty);
                let whole_at = at;
                let at = at + self.types().laid(tag) as u32;
                let mut out = vec![Lay::Bytes(self.const_bytes(&Const::Int(index.into()), tag))];
                let payload = self.types().variants(ty).and_then(|variants| variants[index as usize].payload);
                let mut rest = size - self.types().laid(tag);
                if let Some(payload) = payload {
                    let fields =
                        Expr { kind: ExprKind::Tuple { parts, order, literal: None, constants: false }, ty: is(payload), span: value_span };
                    out.push(self.lay_of(fields, at, false, &mut computed)?);
                    rest -= self.types().laid(payload);
                }
                out.push(Lay::Zeros(rest));
                if !computed.is_empty() {
                    let whole = self.placed_parts(whole);
                    stores.push((Some(whole_at), whole));
                }
                Some(Lay::Seq(out))
            }
            ExprKind::Repeat(element, n, _) => {
                let n = n.laid();
                let mut inner = Vec::new();
                let element =
                    Box::new(if self.is_compound(element.ty()) { self.passed(*element, self.types().part(ty, 0)) } else { *element });
                let each = self.types().laid(element.ty());
                let row = matches!(self.types().kind(element.ty()), TyKind::Array { .. });
                let one =
                    if top && !row { self.lay_element(*element, at, &mut inner)? } else { self.lay_of(*element, at, top, &mut inner)? };
                if !inner.is_empty() {
                    // Each copy of a part that is computed is stored. More
                    // stores than a function has registers are more than
                    // it may compute: its count says so, and they are not
                    // written out
                    if n * inner.len() as u64 > super::size::MAX_FUNCTION_REGISTERS {
                        self.unstored.push(value_span);
                        return Some(Lay::Zeros(size));
                    }
                    for i in 0..n {
                        for (offset, value) in &inner {
                            stores.push((offset.map(|offset| offset + (i * each) as u32), value.clone()));
                        }
                    }
                }
                // Each copy of a cell that is written through its address is
                // a cell of its own. (One that stores parts of its own is
                // written by this literal alone, and is one cell.)
                let mut stored = HashSet::new();
                for (_, value) in &inner {
                    value.each(&mut |e| {
                        if let ExprKind::Cell { data, .. } = &e.kind {
                            stored.insert(*data);
                        }
                    });
                }
                // (it is counted here and copied where the data is laid out:
                // a repeat costs what its one value does)
                let one = one.with_copies(&|id| self.holds_cells(id, &stored));
                Some(Lay::Repeat(Box::new(one), n))
            }
            // (what is read from memory is of the type it has there)
            ExprKind::Convert(_, inner)
                if self.is_compound(ty) && matches!(inner.kind, ExprKind::Tuple { .. } | ExprKind::Repeat(..) | ExprKind::Convert(..)) =>
            {
                let mut inner = *inner;
                inner.ty = is(ty);
                self.lay_of(inner, at, top, stores)
            }
            _ => {
                let scalar = !self.is_compound(ty) && !matches!(self.types().held(ty), TyKind::Slice { .. });
                if scalar {
                    if let Some(c) = self.constant_value(&value) {
                        // (a function's count shows it with this type)
                        if !self.constant {
                            self.notes.body.laid_types.insert(value_span, ty);
                        }
                        return Some(Lay::Bytes(self.const_bytes(&c, ty)));
                    }
                    if let Some(worked) = self.worked(&value) {
                        return Some(Lay::Worked(Box::new(worked), size));
                    }
                }
                if size == 0 {
                    return Some(Lay::Zeros(0));
                }
                stores.push((Some(at), value));
                Some(Lay::Zeros(size))
            }
        }
    }

    /// The address a value is where the compiler can tell: the address of
    /// one of the data and a constant number of bytes on from it (`&a[1]`,
    /// `a as u32`, `(a as [*]u32) + 1`, `(a as u32) + 12`), or, with no
    /// data, a number that is one (`(8 as [*]u32) + 1`). It is known once
    /// the data is laid out, so a `data` and a global hold it as a constant
    /// (reference 9.0). One function says what is one: the bytes of a
    /// literal and a global's value both ask it.
    pub fn static_address(&self, value: &Expr) -> Option<Fixed> {
        let types = self.types();
        // (an address, or the 32 bits of one)
        let word = |ty: &Ty| match ty {
            Ty::Is(ty) => {
                types.is_address(types.there(*ty)) || (types.int(*ty).is_some_and(|(bits, _)| bits == 32) && types.bound(*ty).is_none())
            }
            Ty::Lit(_) => false,
        };
        let bytes = |e: &Expr| match self.constant_value(e) {
            Some(Const::Int(n)) => n.to_i64().map(|n| n as u32),
            _ => None,
        };
        if !word(&value.ty) {
            return None;
        }
        match &value.kind {
            ExprKind::Data(id) => Some((Some(*id), 0)),
            // (the address of a slice that is known: of data that is one, or
            // of a range of data)
            ExprKind::Part { of, index: 0 } if matches!(of.kind, ExprKind::Range { .. } | ExprKind::View { .. }) => {
                self.static_slice(of).map(|(at, _)| at)
            }
            ExprKind::Part { .. } => self.static_address(self.field_alone(value)?),
            ExprKind::Offset { base, offset } => {
                let (id, more) = self.static_address(base)?;
                Some((id, more.wrapping_add(*offset)))
            }
            ExprKind::Move { base, index, size, back, .. } => {
                let (id, more) = self.static_address(base)?;
                let by = bytes(index)?.wrapping_mul(*size);
                Some((id, if *back { more.wrapping_sub(by) } else { more.wrapping_add(by) }))
            }
            // (a number of more bits, or of fewer, is one of 32 here)
            ExprKind::Convert(_, inner) if word(&inner.ty) => self.static_address(inner),
            // (an element that is there)
            ExprKind::Element { of, index, len, size, loads: false } => {
                let ((id, more), whole) = self.static_elements(of, len.as_ref())?;
                bytes(index).filter(|&index| index < whole).map(|index| (id, more.wrapping_add(index.wrapping_mul(*size))))
            }
            ExprKind::Binary(ast::BinOp::Add, a, b) => match (self.static_address(a)?, self.static_address(b)?) {
                ((id, more), (None, by)) | ((None, by), (id, more)) => Some((id, more.wrapping_add(by))),
                _ => None,
            },
            ExprKind::Binary(ast::BinOp::Sub, a, b) => match (self.static_address(a)?, self.static_address(b)?) {
                ((id, more), (None, by)) => Some((id, more.wrapping_sub(by))),
                _ => None,
            },
            _ => bytes(value).map(|number| (None, number)),
        }
    }

    /// A range whose bounds are constants, of data or at an address that is
    /// a number: where it starts and how many elements it has, known once
    /// the data is laid out.
    pub fn static_slice(&self, value: &Expr) -> Option<(Fixed, u32)> {
        match &value.kind {
            ExprKind::View { of, from, to } => {
                let (at, len) = self.static_slice(of)?;
                Some((at, super::hir::viewed_wrapping(len, from.known()? as u32, to.known()? as u32)))
            }
            // (one of a many-pointer is as long as it is written, and is
            // not tested)
            ExprKind::Range { of, start, end, size, .. } if matches!(self.types().held(of.ty()), TyKind::Many { .. }) => {
                let (id, more) = self.static_address(of)?;
                let start = start.as_ref().map_or(Some(0), |start| self.static_number(start))?;
                let end = self.static_number(end.as_ref()?)?;
                Some(((id, more.wrapping_add(start.wrapping_mul(*size))), end.wrapping_sub(start)))
            }
            ExprKind::Range { size, .. } => {
                let ((id, more), start, end, whole) = self.static_range(value)?;
                (start <= end && end <= whole).then(|| ((id, more.wrapping_add(start.wrapping_mul(*size))), end - start))
            }
            ExprKind::Tuple { .. } => {
                let [address, len] = value.pair(self.types())?;
                Some((self.static_address(address)?, self.static_number(len)?))
            }
            _ => None,
        }
    }

    fn static_number(&self, e: &Expr) -> Option<u32> {
        match self.constant_value(e) {
            Some(Const::Int(n)) => n.to_u32(),
            _ => None,
        }
    }

    /// The elements that an index or a range is of, where they are known:
    /// an array of `len` at an address, or a slice that is known itself.
    fn static_elements(&self, of: &Expr, len: Option<&Count>) -> Option<(Fixed, u32)> {
        match len {
            Some(len) => Some((self.static_address(of)?, len.known()? as u32)),
            None => self.static_slice(of),
        }
    }

    /// Of a range with constant bounds of what has a known length: where
    /// that is, the bounds, and how many elements it has.
    fn static_range(&self, value: &Expr) -> Option<(Fixed, u32, u32, u32)> {
        let ExprKind::Range { of, start, end, len, .. } = &value.kind else { return None };
        let (at, whole) = self.static_elements(of, len.as_ref())?;
        let start = start.as_ref().map_or(Some(0), |start| self.static_number(start))?;
        let end = end.as_ref().map_or(Some(whole), |end| self.static_number(end))?;
        Some((at, start, end, whole))
    }

    /// Where the data is that a range is of whose bounds are constants,
    /// one of them a number that each instance of a generic has otherwise.
    pub(super) fn static_range_of_numbers(&self, value: &Expr) -> Option<Fixed> {
        let ExprKind::Range { of, start, end, len, .. } = &value.kind else { return None };
        let (at, _) = self.static_elements(of, len.as_ref())?;
        let bounds = || start.iter().chain(end.iter());
        let constant = |bound: &Expr| matches!(self.constant_value(bound), Some(Const::Int(_) | Const::Open(_)));
        (bounds().all(|bound| constant(bound)) && bounds().any(|bound| matches!(self.constant_value(bound), Some(Const::Open(_)))))
            .then_some(at)
    }

    /// Whether a value is a none that is known where the program is
    /// compiled: one that is written, and the range of data, or the
    /// address of an element of it, that constants say is not there.
    pub fn static_none(&self, value: &Expr) -> bool {
        match &value.kind {
            ExprKind::None => true,
            ExprKind::Element { of, index, len, loads: false, .. } => {
                match (self.static_elements(of, len.as_ref()), self.constant_value(index)) {
                    (Some((_, whole)), Some(Const::Int(n))) => n.to_u32().is_none_or(|index| index >= whole),
                    _ => false,
                }
            }
            ExprKind::Range { tested: true, .. } => {
                self.static_range(value).is_some_and(|(_, start, end, whole)| start > end || end > whole)
            }
            _ => false,
        }
    }

    /// An element of an array written out as a cell. One of several
    /// registers with a part that is computed is stored whole, each time:
    /// its constant parts too, which are also its bytes.
    fn lay_element(&mut self, value: Expr, at: u32, stores: &mut Vec<(Option<u32>, Expr)>) -> Option<Lay> {
        let ty = value.ty();
        let slice = matches!(self.types().held(ty), TyKind::Slice { .. });
        // A literal laid out in a cell of its own that stores parts of its
        // own is computed too: its address is stored
        if value.is_inner_cell(self.types()) {
            let whole = value.clone();
            let lay = self.lay_of(value, at, false, &mut Vec::new())?;
            stores.push((Some(at), whole));
            return Some(lay);
        }
        if !self.is_compound(ty) && !slice {
            return self.lay_of(value, at, false, stores);
        }
        let whole = value.clone();
        let mut computed = Vec::new();
        let lay = self.lay_of(value, at, false, &mut computed)?;
        // (a range of data with a number for a bound that each instance of
        // a generic has otherwise is a constant in each: the look at the
        // declaration stores nothing, as it lays nothing out)
        let constant_in_each = self.look && self.static_range_of_numbers(&whole).is_some();
        if !computed.is_empty() && !constant_in_each {
            let whole = self.placed_parts(whole);
            stores.push((Some(at), whole));
        }
        Some(lay)
    }

    /// A value that is stored whole into a cell, with each part of it that
    /// is worked out from other data as what is known of it once the data
    /// is laid out: the constants its bytes have there.
    fn placed_parts(&mut self, value: Expr) -> Expr {
        let Expr { kind, ty, span } = value;
        // (as the element of the data that is so many bytes on: one constant)
        let placed = |(id, more): Fixed, ty: Ty| {
            let number = |ty: Ty| Expr { kind: ExprKind::Const(Const::Int(more.into())), ty, span };
            let Some(id) = id else { return number(ty) };
            let base = Box::new(Expr { kind: ExprKind::Data(id), ty: ty.clone(), span });
            let index = Box::new(number(is(TyId::U32)));
            Expr { kind: ExprKind::Move { base, index, size: 1, back: false, picked: true, within: None }, ty, span }
        };
        let value = Expr { kind, ty: ty.clone(), span };
        if value.is_inner_cell(self.types()) {
            return value;
        }
        if let Some(address) = self.static_address(&value) {
            // (a number is one constant as it is)
            return if self.constant_value(&value).is_some() { value } else { placed(address, ty) };
        }
        if self.static_none(&value) {
            return Expr { kind: ExprKind::None, ty, span };
        }
        if let (ExprKind::Range { .. }, Some((address, len))) = (&value.kind, self.static_slice(&value)) {
            let TyKind::Slice { mutable, of } = *self.types().held(value.ty()) else { return value };
            let many = is(self.program.types.many(mutable, of));
            let len = Expr { kind: ExprKind::Const(Const::Int(len.into())), ty: is(TyId::U32), span };
            let parts = vec![placed(address, many), len];
            return Expr { kind: ExprKind::Tuple { parts, order: None, literal: None, constants: false }, ty, span };
        }
        let kind = match value.kind {
            ExprKind::Tuple { parts, order, literal, constants } => {
                let parts = parts.into_iter().map(|part| self.placed_parts(part)).collect();
                ExprKind::Tuple { parts, order, literal, constants }
            }
            ExprKind::Variant { index, parts, order } => {
                let parts = parts.into_iter().map(|part| self.placed_parts(part)).collect();
                ExprKind::Variant { index, parts, order }
            }
            ExprKind::Repeat(element, n, constant) => ExprKind::Repeat(Box::new(self.placed_parts(*element)), n, constant),
            kind => kind,
        };
        Expr { kind, ty, span }
    }

    /// Whether a literal laid out is written through its address, or holds
    /// the address of one that is: each copy of it in a repeat is a
    /// literal of its own. (Data that has a name is itself wherever it is
    /// named, and a cell that stores parts of its own is one cell.)
    fn holds_cells(&self, id: DataId, stored: &HashSet<DataId>) -> bool {
        let datum = &self.program.data[id.0 as usize];
        if datum.name.is_some() {
            return false;
        }
        if datum.own {
            return !stored.contains(&id);
        }
        let mut inner = Vec::new();
        datum.bytes.named(&mut inner);
        datum.bytes.copied(&mut inner);
        inner.into_iter().any(|id| self.holds_cells(id, stored))
    }

    /// A constant of a scalar type as its bytes in memory.
    fn const_bytes(&self, c: &Const, ty: TyId) -> Vec<u8> {
        c.bytes(self.types().laid(ty) as usize)
    }

    /// What a cast says of a number that is known once the data is laid out.
    pub(super) fn look_later(&mut self, promise: Promise) {
        self.promised_at.insert((promise.span.start, self.program.promises.len()));
        self.program.promises.push(promise);
    }

    /// Of a value its number alone is kept, as of `[x].len` in a def or in a
    /// type, and nothing of the program holds the rest: what a cast in it
    /// says is looked at all the same.
    pub(super) fn number_alone(&mut self, value: &Expr) {
        if self.promised_at.is_empty() {
            return;
        }
        let promised = self.promised_in(value);
        self.program.promised.extend(promised.into_iter().map(|id| (None, id)));
    }

    /// A value is put down as the number it comes to, and the rest of it is
    /// gone (`number_alone`).
    pub(super) fn comes_to(&mut self, value: &mut Expr, number: Const) {
        self.number_alone(value);
        value.kind = ExprKind::Const(number);
    }

    /// The data that a cast in a value says something of, wherever in it
    /// that is: what is said is looked at with the address, also where the
    /// value comes to one of its parts and the cast is in another.
    pub(super) fn promised_in(&self, value: &Expr) -> Vec<DataId> {
        let mut named = Vec::new();
        for &(_, promise) in self.promised_at.range((value.span.start, 0)..(value.span.end, 0)) {
            self.program.promises[promise].number.named(&mut named);
        }
        // (one that was looked at and read again since is not in it)
        let mut there = Vec::new();
        if !named.is_empty() {
            value.each(&mut |e| match e.kind {
                ExprKind::Data(id) | ExprKind::Cell { data: id, .. } => there.push(id),
                _ => {}
            });
        }
        // (what is said in a literal that lies in memory is kept with it)
        if named.iter().any(|id| !there.contains(id)) {
            let within = self.program.promised.iter().filter(|(of, _)| of.is_some_and(|of| there.contains(&of)));
            there.extend(within.map(|(_, id)| *id).collect::<Vec<_>>());
        }
        there.retain(|id| named.contains(id));
        there
    }

    /// A string: its bytes laid out, and their address, a `*[N]u8`.
    #[inline(never)]
    pub fn string(&mut self, bytes: &[u8], span: Span) -> Expr {
        let array = self.program.types.array(bytes.len() as u32, TyId::U8);
        let data = self.datum(Datum {
            bytes: Lay::Bytes(bytes.to_vec()),
            ty: array,
            viewed: false,
            align: 1,
            own: false,
            first: false,
            late: self.cx.test.is_some() || self.names().late,
            at: None,
            name: None,
            span,
            order: 0,
        });
        let pointer = self.program.types.pointer(false, array);
        self.strings.insert(data, bytes.to_vec());
        self.unplaced.push(data);
        Expr { kind: ExprKind::Data(data), ty: is(pointer), span }
    }

    /// A string written `mut` in a `data`: a copy of its bytes of its own,
    /// which the program writes, and its address, a `*mut [N]u8`.
    pub(super) fn string_copy(&mut self, bytes: &[u8], span: Span) -> Expr {
        let array = self.program.types.array(bytes.len() as u32, TyId::U8);
        let data = self.datum(Datum {
            bytes: Lay::Bytes(bytes.to_vec()),
            ty: array,
            viewed: false,
            align: 1,
            own: true,
            first: false,
            late: self.cx.test.is_some() || self.names().late,
            at: None,
            name: None,
            span,
            order: 0,
        });
        let pointer = self.program.types.pointer(true, array);
        Expr { kind: ExprKind::Data(data), ty: is(pointer), span }
    }

    /// Whether a string of so many bytes is all the bytes of the array a
    /// pointer it is given to points to, said where it is not: also of
    /// a string whose bytes are no elements of the array at all.
    pub(super) fn string_size(&mut self, bytes: usize, want: TyId, span: Span, prefix: &str) -> bool {
        let size = match *self.types().held(want) {
            TyKind::Pointer { to, .. } if self.types().is_array(to) => self.types().size(to),
            _ => return true,
        };
        if size.is(bytes as u64).no() {
            let (plural, to) = (if bytes == 1 { "" } else { "s" }, self.show(want));
            self.error(span.start, format!("{prefix}cannot assign a string of {bytes} byte{plural} to {to}"));
        }
        size.is(bytes as u64).may()
    }

    /// A string given where the elements are addresses, or the rows of a
    /// slice or a many-pointer, each an element: its bytes are none of them.
    /// (Behind a pointer to an array of rows they are the bytes of all of
    /// it, reference 9.0.)
    fn string_apart(&mut self, want: TyId, span: Span, prefix: &str) -> Option<Expr> {
        let types = self.types();
        let elem = types.element(want)?;
        let rows = types.is_array(elem) && types.pointed_len(want).is_none();
        if !rows && !types.takes_pointer(elem) {
            return None;
        }
        let (to, elements) = (self.show(want), self.show(elem));
        self.error(
            span.start,
            format!("{prefix}cannot assign a string literal to {to} — a string is bytes ([]u8); write the {elements} elements as an array literal"),
        );
        Some(Expr::error(span))
    }

    /// Where what is wrong with a string is said: at the string, also of
    /// one that is written after `&`.
    fn string_span(&self, id: DataId, span: Span) -> Span {
        super::expr::ungrouped_span(self.source, self.open_literals.get(&id).map_or(span, |open| open.value.span))
    }

    /// A string given to a place of another type than its own `*[N]u8`:
    /// its bytes fill integers (reference 2.5). Behind a pointer to an
    /// array they are the bytes of the elements, all of them, rows and
    /// all; a slice and a many-pointer take them where an element is one
    /// byte. Each byte is a number of the element's type. Err for any
    /// other value and any other place.
    pub fn string_given(&mut self, mut value: Expr, want: TyId, prefix: &str) -> Result<Expr, Expr> {
        // (one of several, or a part of a literal: the string in it is given
        // the type there, as the address of any literal is, `laid_out`)
        if let ExprKind::If { .. } | ExprKind::Part { .. } = value.kind {
            return match self.types().takes_pointer(want) && self.makes_string(&value) {
                true if matches!(value.kind, ExprKind::If { .. }) => Ok(self.branches_to(value, want, "")),
                true => self.follow(value, want, prefix),
                false => Err(value),
            };
        }
        let around = self.string_prefix.clone();
        let prefix = if prefix.is_empty() { around.as_str() } else { prefix };
        let ExprKind::Data(id) = value.kind else { return Err(value) };
        // (a string written here: data that has a name is the type it has)
        if self.program.data[id.0 as usize].name.is_some() {
            return Err(value);
        }
        let written = self.open_literals.get(&id).map(|open| open.written);
        let span = self.string_span(id, value.span);
        let Some(bytes) = self.strings.get(&id).cloned() else {
            // (one that has its type written on it, after `&`, is given to
            // what the pointer points to, as any other is)
            let typed = |&e: &ExprId| self.string_bytes(e).is_some() && self.untyped_string(e).is_none();
            return match *self.types().held(want) {
                TyKind::Pointer { to, .. }
                    if written.as_ref().is_some_and(typed) && !self.types().is_array(to) && !self.types().takes_pointer(to) =>
                {
                    let (from, to) = (self.show_ty(&value.ty), self.show(to));
                    let at = self.open_literals.get(&id).map_or(span, |open| open.value.span);
                    self.error(at.start, format!("{prefix}cannot assign {from} to {to}"));
                    Ok(Expr::error(span))
                }
                _ => Err(value),
            };
        };
        // (what it gives is the whole's: with the `&`)
        let at = if written.is_some() { value.span } else { span };
        // (after `&` it is the address of bytes, and no bools by itself)
        let behind = self.types().takes_pointer(want);
        if let Some(refused) = written.filter(|_| behind).and_then(|written| self.string_as_values(written, want, prefix)) {
            return Ok(refused);
        }
        // (the empty string has nothing to write: the empty slice is `[]`)
        if bytes.is_empty() && matches!(self.types().held(want), TyKind::Slice { mutable: true, .. }) {
            let shown = self.show(want);
            self.error(span.start, format!("{prefix}a literal is constant: write `[]` for an empty {shown}"));
            return Ok(Expr::error(span));
        }
        if let Some(refused) = self.string_apart(want, span, prefix) {
            return Ok(refused);
        }
        // (the integers the bytes fill: through the rows of an array)
        let (given, whole) = match *self.types().held(want) {
            TyKind::Pointer { to, .. } if self.types().is_array(to) => (to, Some(self.types().size(to))),
            TyKind::Slice { of, .. } | TyKind::Many { to: of, .. } => (of, None),
            // Written after `&`, it is given to what the pointer points to
            TyKind::Pointer { to, mutable } if written.is_some() => {
                let Some(written) = written else { return Err(value) };
                let held = self.types().takes_pointer(to);
                if mutable {
                    self.needs_mut(written, want, prefix);
                }
                value.span = span;
                let given = match held {
                    true if mutable => Expr::error(span),
                    true => self.string_cell(value, to, prefix),
                    false => self.string_as_number(written, to, prefix).unwrap_or_else(|| self.coerce(value, to, prefix)),
                };
                return Ok(if given.is_error() { given } else { Expr { span: at, ..given } });
            }
            _ => return Err(value),
        };
        if let Some(why) = self.string_as_values_text(given) {
            self.error(span.start, format!("{prefix}{why}"));
            self.string_size(bytes.len(), want, span, prefix);
            return Ok(Expr::error(span));
        }
        let mut filled = given;
        while let TyKind::Array { elem, .. } = *self.types().kind(filled) {
            filled = elem;
        }
        // (a slice is of bytes; a many-pointer takes whole elements)
        let slice = matches!(self.types().held(want), TyKind::Slice { .. });
        let number = self.types().is_number(filled);
        // (a struct that they fill: its numbers, one after the other)
        let fields = matches!(self.types().kind(filled), TyKind::Tuple(_));
        let refused = if fields {
            self.types().no_bytes(filled)
        } else {
            (self.types().is_float(filled) || self.types().takes_pointer(filled)).then_some(filled)
        };
        let bits = match self.types().int(filled) {
            Some((bits, _)) if !slice || bits == 8 => u64::from(bits),
            _ if slice && (number || fields) => {
                let (to, elements) = (self.show(want), self.show(filled));
                let example = if number { " ([1, 2, 3])" } else { "" };
                self.error(
                    span.start,
                    format!("{prefix}cannot assign a string literal to {to} — a string is bytes ([]u8); write the {elements} elements as an array literal{example}"),
                );
                return Ok(Expr::error(span));
            }
            _ if fields && refused.is_none() => self.types().laid(filled).saturating_mul(8),
            _ if refused.is_some() => {
                let shown = self.show(refused.unwrap_or(filled));
                self.error(span.start, format!("{prefix}{}", super::expr::string_as_other_text(&shown)));
                let shown = self.show(filled);
                // (and what is wrong with how many there are)
                let each = self.types().laid(filled).max(1);
                if whole.is_none() && !(bytes.len() as u64).is_multiple_of(each) {
                    let (n, plural, to) = (bytes.len(), if bytes.len() == 1 { "" } else { "s" }, self.show(want));
                    self.error(
                        span.start,
                        format!("{prefix}cannot assign a string of {n} byte{plural} to {to}: it is no whole number of {shown} elements"),
                    );
                }
                self.string_size(bytes.len(), want, span, prefix);
                return Ok(Expr::error(span));
            }
            _ => return Err(value),
        };
        if whole.is_none() && !(bytes.len() as u64).is_multiple_of((bits / 8).max(1)) {
            let (n, plural, to, elements) = (bytes.len(), if bytes.len() == 1 { "" } else { "s" }, self.show(want), self.show(filled));
            self.error(
                span.start,
                format!("{prefix}cannot assign a string of {n} byte{plural} to {to}: it is no whole number of {elements} elements"),
            );
            return Ok(Expr::error(span));
        }
        if !self.string_size(bytes.len(), want, span, prefix) {
            return Ok(Expr::error(span));
        }
        if self.string_over(&bytes, filled, span) {
            return Ok(Expr::error(span));
        }
        // A string is constant: a place that writes through it is told
        // to declare a cell (one written `mut` is a cell)
        let writable = self.types().writable(want);
        if writable && !self.program.data[id.0 as usize].own {
            let text = match self.coerced {
                Some(written) if self.ast.expr(written).span == span => self.written_literal(written),
                _ => span.text(self.source).to_string(),
            };
            let array = self.program.types.array(bytes.len() as u32, TyId::U8);
            let own = self.program.types.pointer(true, array);
            let cell = self.cell_declared(Some(own), &text, Some(want));
            self.needs_mut_at(span.start, &text, Some(cell), want, prefix);
            return Ok(Expr::error(span));
        }
        // (it starts where what its bytes make does, reference 9.0)
        let laid = match whole {
            Some(_) => given,
            None => {
                let len = bytes.len() as u64 / self.types().laid(given).max(1);
                self.program.types.array(len as u32, given)
            }
        };
        let align = self.types().align(filled) as u8;
        let datum = &mut self.program.data[id.0 as usize];
        (datum.ty, datum.align) = (laid, align);
        Ok(match *self.types().held(want) {
            TyKind::Slice { of, .. } => {
                value.ty = is(self.program.types.many(writable, of));
                self.slice_of(value, Count::from(bytes.len() as u64), want, at)
            }
            _ => {
                value.ty = is(want);
                value
            }
        })
    }

    /// A string given to a place that takes an array a zero ends: it is
    /// laid out with the zero after it, before the other data, as every
    /// array that a zero ends is (reference 9.0).
    pub fn terminated_string(&mut self, value: &Expr, want: TyId, prefix: &str) -> Option<Expr> {
        let ExprKind::Data(id) = value.kind else { return None };
        if self.program.data[id.0 as usize].name.is_some() {
            return None;
        }
        let TyKind::Terminated { elem } = *self.types().held(want) else { return None };
        let bytes = self.strings.get(&id)?.clone();
        let span = self.string_span(id, value.span);
        if let Some(refused) = self.string_apart(want, span, prefix) {
            return Some(refused);
        }
        // (its bytes fill integers, and make whole elements)
        let (bits, _) = self.types().int(elem)?;
        let each = (bits as usize / 8).max(1);
        if self.types().bound(elem).is_some() {
            return None;
        }
        if !bytes.len().is_multiple_of(each) {
            let (n, plural, to, elements) = (bytes.len(), if bytes.len() == 1 { "" } else { "s" }, self.show(want), self.show(elem));
            self.error(
                span.start,
                format!("{prefix}cannot assign a string of {n} byte{plural} to {to}: it is no whole number of {elements} elements"),
            );
            return Some(Expr::error(span));
        }
        let mut with_zero = bytes;
        with_zero.extend(std::iter::repeat_n(0, each));
        let array = self.program.types.array((with_zero.len() / each) as u32, elem);
        let data = self.datum(Datum {
            bytes: Lay::Bytes(with_zero),
            ty: array,
            viewed: false,
            align: self.types().align(elem) as u8,
            own: false,
            first: true,
            late: self.cx.test.is_some() || self.names().late,
            at: None,
            name: None,
            span: value.span,
            order: 0,
        });
        Some(Expr { kind: ExprKind::Data(data), ty: is(want), span: value.span })
    }

    // ------------------------------------------------------------------- data

    /// `data name = value`, `data name: T = value`: the value is laid out
    /// when the program is compiled, and the name is its address.
    pub fn data_decl(&mut self, id: usize, d: &'a ast::DataDecl, span: Span) {
        let ast = self.ast;
        // (its name is an address, whatever lies there)
        self.program.uses_memory = true;
        self.addressed = true;
        // `mut` before the value: the cell is written when the program runs
        let whole = self.ungrouped(d.value);
        let (mutable, mut written) = match &ast.expr(whole).kind {
            ast::ExprKind::Unary { op: UnOp::Mut, operand } => (true, *operand),
            _ => (false, d.value),
        };
        // The type written is the name's: a pointer to what is laid out
        let mut declared = d.ty.map(|ty| self.resolve_type(ty));
        if let (Some(there), Some(at)) = (declared.and_then(|ty| self.types().present(ty)), d.ty) {
            if !self.types().is_slice(there) {
                let shown = self.show(there);
                self.error(ast.ty(at).span.start, format!("data is never none: write `{shown}`"));
                declared = Some(there);
            }
        }
        if let (Some(ty), Some(at)) = (declared, d.ty) {
            if !ty.is_error() && !self.types().is_pointer(self.types().there(ty)) {
                let pointer = self.program.types.pointer(mutable, ty);
                let shown = self.show(pointer);
                self.error(
                    ast.ty(at).span.start,
                    format!("the type written on data is the name's, a pointer to what is laid out: write `{shown}`"),
                );
                declared = Some(pointer);
            }
        }
        // One written on the value is the type of what is laid out, and has
        // to convert to the one written on the name (reference 3.2). It is
        // the name's too where there is none, and the elements of a slice
        // written there are laid out as many as they are
        let mut laid_for = None;
        let mut mistaken = None;
        if let (Some((literal, ty)), true) = (self.typed_literal(written), declared != Some(TyId::ERROR)) {
            let at = super::expr::ungrouped(self.source, ast.expr(written).span);
            let given = self.resolve_type(ty);
            let given = match *self.types().kind(given) {
                TyKind::Array { .. } => {
                    let writes = declared.map_or(mutable, |ty| self.types().writable(ty));
                    self.program.types.pointer(writes, given)
                }
                _ => given,
            };
            if given.is_error() || self.types().is_pointer(self.types().there(given)) {
                written = literal;
                match (declared, self.types().present(given)) {
                    (Some(declared), _) => {
                        if !self.types().converts(given, declared) {
                            let (from, to) = self.told_apart(given, declared, self.show(given), self.show(declared));
                            mistaken = Some((at, format!("cannot assign {from} to {to}")));
                        }
                        laid_for = Some(given);
                    }
                    (None, Some(there)) if !self.types().is_slice(there) => {
                        let shown = self.show(there);
                        self.error(at, format!("data is never none: write `{shown}`"));
                        declared = Some(there);
                    }
                    _ => declared = Some(given),
                }
            }
        }
        // (`mut` makes writable what the type written on the value reads)
        if let (None, true, Some(TyKind::Pointer { to, .. })) = (d.ty, mutable, declared.map(|ty| self.types().kind(ty).clone())) {
            declared = Some(self.program.types.pointer(true, to));
        }
        // The name is a `?[]T` where one is written, laid out as the `[]T`
        // it is, and the array that a slice written on the value has
        let slice = declared.is_some_and(|ty| self.types().is_slice(self.types().there(ty)));
        let named = declared.filter(|_| d.ty.is_some() || !slice);
        let declared = laid_for.or(declared).map(|ty| self.types().there(ty));
        let place = d.place.map(|at| (at, self.data_address(at)));
        let literal = self.addressed(written);
        let literal_at = ast.expr(literal).span.start;
        let listed = matches!(ast.expr(literal).kind, ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. });
        let written_string = matches!(ast.expr(literal).kind, ast::ExprKind::Str(_));
        if declared == Some(TyId::ERROR) {
            self.elements_alone(written);
            self.datas[id] = DataState::Refused;
            return;
        }
        // (a brand is made of typed values with `as`, which no data writes)
        if declared.is_some_and(|declared| self.typed_literal_given(written, declared, "").is_some()) {
            self.datas[id] = DataState::Refused;
            return;
        }
        // What the type written asks of the value (reference 9.0). A
        // pointer: one value of what it points to, which is the cell, and
        // where that is no array it is laid out as the one element of an
        // array is. A slice, a many-pointer, an array that a zero ends:
        // the elements, and the name is their address.
        let kind = declared.map(|ty| self.types().kind(ty).clone());
        let one = match kind {
            Some(TyKind::Pointer { to, .. }) => (!self.types().is_array(to)).then_some(to),
            _ => None,
        };
        // (a string is its own address, and the name names it, unless
        // the cell holds its address or its slice)
        let string = written_string && one.is_none();
        // With no pointer written the value is a literal; with one, any
        // constant of what it points to fills the cell
        let form = self.data_form(literal);
        let fills = match kind {
            Some(TyKind::Pointer { mutable: writes, .. }) => one.is_some() && (form || !writes),
            _ => false,
        };
        let said = self.diagnostics.len();
        let was = std::mem::replace(&mut self.in_data, true);
        // (what is inside the value is laid out with it, and written with
        // it where the value is written `mut`)
        self.laying += 1;
        self.covering += mutable as u32;
        let value = match (declared, kind) {
            _ if !listed && !written_string && !form && !fills => {
                let value = self.infer(written);
                let value = self.defaulted(value, Taken::Any);
                // (a def that is refused has said why)
                if self.diagnostics.len() == said && value.ty() != TyId::ERROR {
                    self.error(span.start, "data value must be a literal (array, string, tuple, or scalar)");
                }
                // (`mut` before a call that makes no struct)
                if let (true, ast::ExprKind::Call { callee, .. }) = (mutable, &ast.expr(literal).kind) {
                    if !self.makes_a_struct(*callee) {
                        self.no_literal(literal, ast.expr(literal).span.start);
                    }
                }
                self.laying -= 1;
                self.covering -= mutable as u32;
                self.in_data = was;
                let ty = (!value.is_error()).then(|| value.ty());
                self.datas[id] = self.data_refused(d, named, mutable, ty);
                return;
            }
            (None, _) => {
                let value = self.given_by_default(written);
                // (a pair with the type of a slice written on it)
                let pair = matches!(ast.expr(literal).kind, ast::ExprKind::Tuple(_)) && self.types().is_slice(value.ty());
                if pair && !value.is_error() {
                    self.error(span.start, PAIR_IS_SLICE);
                    Expr::error(span)
                } else {
                    self.unranged(value)
                }
            }
            // A cell of one value: a single-quoted literal is no address
            (Some(declared), Some(TyKind::Pointer { to, .. })) if one.is_some() => match self.codepoint_as_address(written, declared, "") {
                Some(refused) => refused,
                None if self.other_layout(written, to, declared, "") => Expr::error(span),
                None if mutable && self.types().is_address(to) && matches!(ast.expr(literal).kind, ast::ExprKind::Tuple(_)) => {
                    self.struct_for_address(literal, to, "").unwrap_or(Expr::error(span))
                }
                None => {
                    // (`mut` before elements or a string that the cell
                    // holds the address of: they are written too)
                    let apart = mutable && (listed || written_string) && self.types().takes_pointer(to);
                    let around = self.laid_in.replace(declared);
                    let value = self.laid(if apart { whole } else { self.ungrouped(written) }, to, declared);
                    self.laid_in = around;
                    value
                }
            },
            // (elements that are addresses are no bytes)
            (Some(declared), _) if string && self.string_apart(declared, ast.expr(literal).span, "").is_some() => Expr::error(span),
            // (a string is its own address)
            (Some(_), Some(TyKind::Pointer { to, .. })) if string => {
                let pointer = self.program.types.pointer(false, to);
                self.check_to(written, pointer, "")
            }
            // (one value where elements are wanted)
            (Some(declared), Some(kind)) if form && !matches!(kind, TyKind::Pointer { to, .. } if !self.types().is_array(to)) => {
                self.no_elements(written, declared, mutable, span)
            }
            // An array: its elements in place
            (Some(declared), Some(TyKind::Pointer { to, .. })) => self.laid(self.ungrouped(written), to, declared),
            // An array that a zero ends: its elements, and the zero
            (Some(declared), Some(TyKind::Terminated { elem })) if !string => self.laid_elements(written, elem, declared, ""),
            (Some(declared), Some(TyKind::Terminated { .. })) => self.laid(written, declared, declared),
            // A slice, a many-pointer: the elements written, as many as
            // there are; a string where its bytes are the elements
            (Some(declared), Some(TyKind::Slice { of, .. } | TyKind::Many { to: of, .. })) if listed || string => {
                if let Some(refused) = self.string_as_values(written, declared, "") {
                    refused
                } else if string {
                    let value = self.infer(written);
                    let array = value.ty.clone();
                    let constant = self.program.types.unwritable(declared);
                    match self.string_given(value, constant, "") {
                        Ok(mut value) => {
                            // (the name is the string, whatever it is read as)
                            if let ExprKind::Tuple { parts, .. } = value.kind {
                                value = parts.into_iter().next().unwrap_or_else(|| Expr::error(span));
                                value.ty = array;
                            }
                            value
                        }
                        Err(value) if value.is_error() => value,
                        Err(value) => {
                            let (from, to) = (self.show_ty(&value.ty), self.show(declared));
                            self.error(value.span.start, format!("cannot assign {from} to {to}"));
                            Expr::error(span)
                        }
                    }
                } else {
                    self.laid_elements(written, of, declared, "")
                }
            }
            (Some(_), _) => {
                self.infer(written);
                self.unsupported(span, "data of this type");
                Expr::error(span)
            }
        };
        self.laying -= 1;
        self.covering -= mutable as u32;
        self.in_data = was;
        let refused = mistaken.is_some();
        if let Some((at, mistake)) = mistaken {
            self.error(at, mistake);
        }
        if refused || value.is_error() {
            self.datas[id] = self.data_refused(d, named, mutable, None);
            return;
        }
        // A string is laid out as it is, and the name is its address
        if string {
            let ExprKind::Data(data) = value.kind else {
                self.unsupported(span, "this data");
                self.datas[id] = DataState::Refused;
                return;
            };
            self.string_met(data);
            let mut ty = value.ty();
            if let (true, TyKind::Pointer { to, .. }) = (mutable, self.types().kind(ty).clone()) {
                ty = self.program.types.pointer(true, to);
            }
            if !self.data_writes(declared, mutable, written) {
                self.datas[id] = self.data_refused(d, named, mutable, None);
                return;
            }
            let datum = &mut self.program.data[data.0 as usize];
            datum.name = Some(d.name.text.clone());
            datum.own |= mutable;
            self.datas[id] = DataState::Done(named.unwrap_or(ty), data);
            self.place_data(id, place, &d.name.text, TyId::U8);
            return;
        }
        let ty = value.ty();
        let ranged = self.laid_ranged.take().filter(|_| declared.is_none());
        if !self.data_writes(declared, mutable, written) {
            self.datas[id] = self.data_refused(d, named, mutable, Some(ty));
            return;
        }
        if !self.laid_sized(ty, literal_at) {
            self.datas[id] = self.data_refused(d, declared, mutable, Some(ty));
            return;
        }
        let mut stores = Vec::new();
        let promised = self.promised_in(&value);
        let Some(mut bytes) = self.lay_of(value, 0, true, &mut stores) else {
            self.unsupported(span, "this data");
            self.datas[id] = DataState::Refused;
            return;
        };
        let mut laid = ty;
        let terminated = match declared.map(|ty| self.types().kind(ty).clone()) {
            Some(TyKind::Terminated { elem }) => {
                (bytes, laid) = self.with_zero(bytes, elem);
                true
            }
            _ => false,
        };
        if !stores.is_empty() {
            let mut computed = self.computed_parts(stores.iter().map(|(_, part)| part));
            // (a part that is refused has said what is wrong with it)
            computed.retain(|part| !part.refused() && !self.holds_refused(part.span));
            // (and one part may be two registers: it is said once)
            computed.dedup_by(|one, before| one.span == before.span);
            for part in computed {
                let (name, hint) = (&d.name.text, self.unset_hint(part.span));
                self.error(
                    super::expr::ungrouped(self.source, part.span),
                    format!("data '{name}' is laid out at compile time: its values must be constants{hint}"),
                );
            }
            self.datas[id] = self.data_refused(d, named, mutable, Some(ty));
            return;
        }
        let align = self.types().align(ty) as u8;
        let data = self.datum(Datum {
            bytes,
            ty: laid,
            viewed: false,
            align,
            own: mutable,
            first: terminated,
            late: self.cx.test.is_some() || self.names().late,
            at: None,
            name: Some(d.name.text.clone()),
            // (where its literal is written: what is too large is said there)
            span: Span::new(literal_at, literal_at),
            order: 0,
        });
        if let Some(ranged) = ranged {
            self.placed_ranged.insert(Placed::Data(data), ranged);
        }
        self.program.promised.extend(promised.into_iter().map(|id| (Some(data), id)));
        let pointer = named.unwrap_or_else(|| self.program.types.pointer(mutable, ty));
        self.datas[id] = DataState::Done(pointer, data);
        let element = match *self.types().kind(ty) {
            TyKind::Array { elem, .. } => elem,
            _ => ty,
        };
        self.place_data(id, place, &d.name.text, element);
    }

    /// The value of a `data` that is one value, a number or a struct, where
    /// its type is an address of elements: what is wrong with it.
    fn no_elements(&mut self, written: ExprId, declared: TyId, mutable: bool, span: Span) -> Expr {
        let ast = self.ast;
        let at = ast.expr(written).span;
        if let Some(refused) = self.codepoint_as_address(written, declared, "") {
            return refused;
        }
        let slice = matches!(self.types().kind(declared), TyKind::Slice { .. });
        let fields = match &ast.expr(self.addressed(written)).kind {
            ast::ExprKind::Tuple(parts) => parts.len(),
            _ => 0,
        };
        if slice && fields == 2 {
            self.error(span.start, PAIR_IS_SLICE);
            return Expr::error(at);
        }
        let cell = match *self.types().kind(declared) {
            TyKind::Pointer { to, .. } => to,
            TyKind::Many { to: elem, .. } | TyKind::Terminated { elem } | TyKind::Slice { of: elem, .. } => {
                self.program.types.array(1u32, elem)
            }
            _ => TyId::ERROR,
        };
        if !slice && self.other_layout(written, cell, declared, "") {
            return Expr::error(at);
        }
        // (`none` is none of an optional alone)
        let (from, hint) = if self.written_none(written).is_some() {
            ("none".to_string(), NONE_OF_OPTIONALS)
        } else {
            let value = self.infer(written);
            if value.is_error() || value.refused() {
                return Expr::error(at);
            }
            (self.show_ty(&value.ty), "")
        };
        // (of a number, and of what is written `mut`, the elements it is
        // given for are shown)
        let mut shown = self.show(declared);
        if !slice && (fields == 0 || mutable) {
            let elements = self.show(self.types().unwritable(declared));
            shown = elements.strip_prefix('*').unwrap_or(&elements).to_string();
        }
        self.error(at.start, format!("cannot assign {from} to {shown}{hint}"));
        Expr::error(at)
    }

    /// A `data` whose value is refused: the name is declared all the same,
    /// so its uses say nothing more. A slice has as many elements as are
    /// written.
    fn data_refused(&mut self, d: &ast::DataDecl, declared: Option<TyId>, mutable: bool, ty: Option<TyId>) -> DataState {
        self.refused_apart.get_or_insert(d.name.span.start);
        let Some(pointer) = declared.or_else(|| ty.map(|ty| self.program.types.pointer(mutable, ty))) else {
            return DataState::Refused;
        };
        let laid = match *self.types().kind(pointer) {
            TyKind::Pointer { to, .. } => to,
            TyKind::Slice { of, .. } => {
                let count = match &self.ast.expr(self.below_mut(d.value)).kind {
                    ast::ExprKind::Array(elements) => Count::from(elements.len() as u64),
                    ast::ExprKind::Repeat { count, .. } => self.notes.body.repeat_times.get(count).cloned().unwrap_or(Count::from(0u32)),
                    _ => Count::from(0u32),
                };
                self.program.types.array(&count, of)
            }
            _ => TyId::UNIT,
        };
        let size = self.types().laid(laid);
        let at = d.name.span.start;
        let data = self.datum(Datum {
            bytes: Lay::Zeros(size),
            ty: laid,
            viewed: false,
            align: 1,
            own: true,
            first: false,
            late: self.cx.test.is_some() || self.names().late,
            at: None,
            name: Some(d.name.text.clone()),
            span: Span::new(at, at),
            order: 0,
        });
        DataState::Done(pointer, data)
    }

    /// Whether a literal is the empty slice, `[]`, which is one of a
    /// `[]mut T` as of a `[]T`: it has no element to write.
    fn nothing_to_write(&self, literal: ExprId, want: TyId) -> bool {
        let empty = matches!(&self.ast.expr(self.ungrouped(literal)).kind, ast::ExprKind::Array(elements) if elements.is_empty());
        empty && matches!(self.types().held(want), TyKind::Slice { .. })
    }

    /// Whether a value is written `mut` where the type written writes it.
    fn data_writes(&mut self, declared: Option<TyId>, mutable: bool, written: ExprId) -> bool {
        let Some(declared) = declared else { return true };
        if !self.types().writable(declared) || mutable || self.nothing_to_write(written, declared) {
            return true;
        }
        let (text, shown) = (self.written_literal(written), self.show(declared));
        let at = self.ast.expr(written).span.start;
        // (the empty string has nothing to write: the empty slice is `[]`)
        if self.string_bytes(written).is_some_and(<[u8]>::is_empty) && matches!(self.types().kind(declared), TyKind::Slice { .. }) {
            self.error(at, format!("a literal is constant: write `[]` for an empty {shown}"));
        } else {
            self.error(at, format!("a literal is constant: write `mut {text}` for a {shown}"));
        }
        false
    }

    /// The parts of a value laid out in memory that are computed where the
    /// program runs: no constant, and nothing that is known once the data
    /// is laid out.
    fn computed_parts<'e>(&self, of: impl Iterator<Item = &'e Expr>) -> Vec<&'e Expr> {
        let mut computed = Vec::new();
        of.for_each(|part| self.computed_in(part, &mut computed));
        computed.retain(|part| self.casts.contains(&part.span) || !self.is_initial(part));
        computed
    }

    /// Those of one value, and of what it lays out apart. What is written
    /// after `&` is one part, whatever is computed in it.
    fn computed_in<'e>(&self, value: &'e Expr, out: &mut Vec<&'e Expr>) {
        match &value.kind {
            _ if self.casts.contains(&value.span) => out.push(value),
            ExprKind::Const(_) | ExprKind::Data(_) => {}
            ExprKind::Cell { stores, .. } => {
                let first = out.len();
                stores.iter().for_each(|(_, part)| self.computed_in(part, out));
                if out.len() > first && value.span.text(self.source).starts_with('&') {
                    out.truncate(first);
                    out.push(value);
                }
            }
            ExprKind::Tuple { parts, .. } | ExprKind::Variant { parts, .. } => parts.iter().for_each(|part| self.computed_in(part, out)),
            ExprKind::Repeat(of, ..) => self.computed_in(of, out),
            ExprKind::Convert(_, of) if matches!(of.kind, ExprKind::Cell { .. } | ExprKind::Tuple { .. } | ExprKind::Repeat(..)) => {
                self.computed_in(of, out)
            }
            _ => out.push(value),
        }
    }

    /// Whether a call makes a struct, which is a literal: one of a type
    /// does. A variant's makes a value of its enum, which is none
    /// (reference 2.9).
    fn makes_a_struct(&self, callee: ExprId) -> bool {
        match &self.ast.expr(callee).kind {
            ast::ExprKind::TypeName(name) => !matches!(self.visible_symbol(name), Some(Symbol::Variant(..))),
            _ => self.constructs(callee),
        }
    }

    /// Whether the value of a `data` is written as a literal that is one
    /// cell: a number, a number that is cast, a bool, `none`, a tuple or a
    /// type that is called, each with a type written on it or not, or the
    /// name of a def that is one.
    fn data_form(&self, e: ExprId) -> bool {
        let kind = |e: ExprId| &self.ast.expr(self.standing(e)).kind;
        let number = |e: ExprId| matches!(kind(e), ast::ExprKind::Int { .. } | ast::ExprKind::Float(_) | ast::ExprKind::Codepoint(_));
        let typed = |e: ExprId| number(e) || matches!(*kind(e), ast::ExprKind::Annotation { expr, .. } if number(expr));
        let one = |e: ExprId| match *kind(e) {
            ast::ExprKind::Cast { expr, .. } | ast::ExprKind::Annotation { expr, .. } => typed(expr),
            _ => number(e),
        };
        let e = match *kind(e) {
            ast::ExprKind::Annotation { expr, .. } => expr,
            _ => e,
        };
        match kind(e) {
            ast::ExprKind::Bool(_) | ast::ExprKind::None | ast::ExprKind::Unit | ast::ExprKind::Tuple(_) => true,
            ast::ExprKind::Unary { op: UnOp::Neg, operand } => one(*operand),
            ast::ExprKind::Call { callee, .. } => self.makes_a_struct(*callee),
            _ => one(e),
        }
    }

    /// The address written after `@`: a constant integer.
    fn data_address(&mut self, at: ExprId) -> Option<BigInt> {
        let value = self.infer(at);
        if value.is_error() || value.refused() {
            return None;
        }
        let start = self.ast.expr(at).span.start;
        let number = match &value.ty {
            Ty::Lit(set) => set.single(),
            Ty::Is(_) => self.constant_value(&value),
        };
        match number {
            Some(Const::Int(n)) => {
                self.number_alone(&value);
                Some(n)
            }
            Some(_) => {
                let shown = self.show_ty(&value.ty);
                self.error(start, format!("data address must be an integer: it is {shown}"));
                None
            }
            None => {
                self.error(start, "data address must be a compile-time constant");
                None
            }
        }
    }

    /// `data name @ address`: the entry lies in a 4 GiB memory, starts at a
    /// multiple of its alignment and overlaps no other placed entry.
    fn place_data(&mut self, id: usize, place: Option<(ExprId, Option<BigInt>)>, name: &str, element: TyId) {
        let Some((at, Some(address))) = place.filter(|_| !self.looking_below) else { return };
        let DataState::Done(_, data) = self.datas[id] else { return };
        let offset = self.ast.expr(at).span.start;
        let size = self.program.data[data.0 as usize].bytes.size();
        let limit = BigInt::from(1u64 << 32);
        let align = self.types().align(element);
        if address == BigInt::from(0) {
            self.late_errors.push((offset, format!("cannot place {name} at 0: address 0 is null, the none of a ?*T, and holds no data")));
        } else if address < BigInt::from(0) || address >= limit || &address + BigInt::from(size) > limit {
            self.late_errors.push((offset, format!("cannot place {name} at {address}: its {size} bytes do not fit in a 4 GiB memory")));
        } else if &address % BigInt::from(align) != BigInt::from(0) {
            let shown = self.show(element);
            self.late_errors.push((offset, format!("cannot place {name} at {address}: a {shown} is aligned to {align} bytes")));
        } else {
            let start = address.to_u64().unwrap_or(0);
            let end = start + size;
            // (the first declared of those it overlaps: the one that ends
            // after its start, and those that start inside it)
            let before = self.placed.range(..start).next_back().filter(|(_, (to, ..))| *to > start);
            let other = match size {
                0 => None,
                _ => before.into_iter().chain(self.placed.range(start..end)).min_by_key(|(_, (_, turn, ..))| *turn),
            };
            if let Some((at, (to, _, other, written))) = other {
                let file = self.program.in_file(*written, offset);
                let said = format!("cannot place {name} at {address}: it overlaps {other}, at {at} to {to}{file}");
                let errors = if file.is_empty() { &mut self.late_errors } else { &mut self.shared_errors };
                errors.push((offset, said));
            } else {
                if size > 0 {
                    let turn = self.placed.len() as u32;
                    self.placed.insert(start, (end, turn, name.to_string(), offset));
                }
                self.program.data[data.0 as usize].at = Some((start as u32, offset));
            }
        }
    }

    /// A `data`'s name read: its address.
    pub fn data_name(&mut self, id: usize, span: Span) -> Expr {
        match self.datas[id] {
            DataState::Done(ty, data) => match *self.types().kind(ty) {
                // (data that is a slice: its address and how many it has)
                TyKind::Slice { mutable, of } => {
                    let each = self.types().laid(of).max(1);
                    let len = self.program.data[data.0 as usize].bytes.size() / each;
                    let many = self.program.types.many(mutable, of);
                    let ptr = Expr { kind: ExprKind::Data(data), ty: is(many), span };
                    self.slice_of(ptr, Count::from(len), ty, span)
                }
                _ => Expr { kind: ExprKind::Data(data), ty: is(ty), span },
            },
            DataState::Pending => self.data_below(id, span),
            DataState::Looked => Expr::error(span),
            DataState::Refused => {
                // (data that is refused says why; its address is a constant)
                self.notes.body.refused.push(span);
                Expr::error(span)
            }
        }
    }

    /// How much has been told so far of what is laid out and of what is
    /// wrong.
    fn told(&self) -> Told {
        Told { turns: self.turns.len(), fresh: self.fresh.len(), unplaced: self.unplaced.len(), said: self.diagnostics.len() }
    }

    /// The length of data that a type measures before its turn, where it is
    /// written: in the type on its name, or as the elements of its literal
    /// where it has none. That asks for no value and for no element's type,
    /// so the elements may be of the very type that is measured:
    /// `type T = [a.len]u8` with `data a: *[2]T`.
    pub(super) fn length_below(&mut self, of: ExprId, part: &ast::Name) -> Option<Count> {
        // (`a.*.len` is the length of the same array)
        let of = match self.ast.expr(self.ungrouped(of)).kind {
            ast::ExprKind::Deref(address) => address,
            _ => of,
        };
        let ast::ExprKind::Ident(name) = &self.ast.expr(self.ungrouped(of)).kind else { return None };
        let local = self.lookup_local(name).is_some() || self.signature_param(name).is_some();
        if part.text != "len" || local || self.lookup_nested(name).is_some() {
            return None;
        }
        let Some(Symbol::Data(id)) = self.visible_symbol(name) else { return None };
        // (a length that asks for itself is none, which the look says)
        if !matches!(self.datas[id], DataState::Pending | DataState::Looked) || self.measured_below.contains(&id) {
            return None;
        }
        let decl = self.data_decls[id].0;
        let Some(ty) = decl.ty else {
            let whole = self.ungrouped(decl.value);
            let literal = match self.ast.expr(whole).kind {
                ast::ExprKind::Unary { op: UnOp::Mut, operand } => self.ungrouped(operand),
                _ => whole,
            };
            let ast::ExprKind::Array(elements) = &self.ast.expr(literal).kind else { return None };
            return u32::try_from(elements.len()).ok().map(Count::from);
        };
        let TypeKind::Pointer { to, .. } = self.ast.ty(ty).kind else { return None };
        self.measured_below.push(id);
        let len = self.length_written(to);
        self.measured_below.pop();
        len
    }

    /// The length of an array type as it is written, also in one of the
    /// module that is named there. None where it is no number yet, with
    /// nothing said of it.
    fn length_written(&mut self, ty: ast::TypeId) -> Option<Count> {
        let (ast, mut ty) = (self.ast, ty);
        // (types that name each other are no more than the module has)
        for _ in 0..=self.type_decls.len() {
            let written = match &ast.ty(ty).kind {
                TypeKind::Array { len: ast::ArrayLen::Expr(len), .. } => *len,
                TypeKind::Named(name) => {
                    let Some(Symbol::Type(id)) = self.lookup_symbol(name) else { return None };
                    match &self.type_decls[id] {
                        TypeState::Done(ty) => match self.types().kind(*ty) {
                            TyKind::Array { len, .. } => return Some(len.clone()),
                            _ => return None,
                        },
                        TypeState::Pending(TypeSource::Type(t), _) | TypeState::Busy(TypeSource::Type(t), _) if !t.brand => ty = t.ty,
                        _ => return None,
                    }
                    continue;
                }
                // (a generic type says it of what it is given, behind the
                // address that the data is)
                TypeKind::Apply { .. } => {
                    let was = std::mem::replace(&mut self.needs, Need::Behind);
                    let made = self.silently(|checker| checker.resolve_type(ty));
                    self.needs = was;
                    return match self.types().kind(made) {
                        TyKind::Array { len, .. } => Some(len.clone()),
                        _ => None,
                    };
                }
                _ => return None,
            };
            let (said, silent) = (self.diagnostics.len(), self.silent.len());
            let was = (self.unsaid, self.sizeless);
            let value = self.infer(written);
            return match Self::number_of(&value) {
                Some(Const::Int(n)) if self.diagnostics.len() == said => n.to_u32().map(Count::from),
                _ => {
                    self.diagnostics.truncate(said);
                    self.silent.truncate(silent);
                    (self.unsaid, self.sizeless) = was;
                    None
                }
            };
        }
        None
    }

    /// Data that a type measures before its turn (`[table.len]u8` above
    /// `data table`): its value is looked at for its type and how many
    /// elements it has. It is checked and laid out where it is declared,
    /// which says what is wrong with it.
    fn data_below(&mut self, id: usize, span: Span) -> Expr {
        let (decl, at) = self.data_decls[id];
        let told = self.told();
        let was = (self.constant, self.below_seen, self.looking_below);
        (self.constant, self.below_seen, self.looking_below) = (true, true, true);
        // (a value that is refused here is refused there, which says why)
        let (apart, silent) = (self.refused_apart, self.silent.len());
        self.datas[id] = DataState::Looked;
        self.data(id, decl, at);
        let value = match self.datas[id] {
            // (of a type whose own length this is: it has none to give. An
            // array of such a type has the length written in its own)
            DataState::Done(ty, _) if matches!(*self.types().kind(ty), TyKind::Pointer { to, .. } if self.types().open(to) && !self.types().is_array(to)) =>
            {
                self.unsaid = true;
                Expr::error(span)
            }
            DataState::Done(..) => self.data_name(id, span),
            _ => Expr::error(span),
        };
        // (what stands for a value that is refused here takes no memory:
        // where it is declared it may be right)
        if let DataState::Done(_, data) = self.datas[id] {
            let datum = &mut self.program.data[data.0 as usize];
            if datum.span.start == datum.span.end {
                datum.bytes = Lay::Zeros(0);
            }
        }
        self.datas[id] = DataState::Pending;
        (self.constant, self.below_seen, self.looking_below) = was;
        self.refused_apart = apart;
        self.silent.truncate(silent);
        self.turns.truncate(told.turns);
        self.fresh.truncate(told.fresh);
        self.unplaced.truncate(told.unplaced);
        self.diagnostics.truncate(told.said);
        value
    }

    // ---------------------------------------------------------------- indexes

    /// The number an index or a bound is written as: a literal's one
    /// value, or a constant's that nothing runs for (`p.len - 1`, and not
    /// `p.*.len - 1`, which reads through the pointer).
    fn index_number(&self, index: &Expr) -> Option<Const> {
        match &index.ty {
            Ty::Lit(set) => set.single(),
            Ty::Is(_) => index.number(),
        }
    }

    /// An index as it is used: an integer of at most 32 bits.
    fn index_value(&mut self, of: TyId, index: ExprId) -> Option<Expr> {
        self.index_or_bound(of, index, "an index")
    }

    /// `xs[a..b]`: the slice of a part of a sequence in memory, with no
    /// copy (reference 4.8). It is a `[]T` where its bounds are proven to
    /// fit, which `range_proven` says.
    #[inline(never)]
    pub fn range(&mut self, of: ExprId, from: Option<ExprId>, to: Option<ExprId>, span: Span) -> Expr {
        // (what a range is of may be a range, as deep as ranges go: the
        // work on it is a function of its own)
        let value = self.infer(of);
        let mut value = self.decided(value);
        // (a row at an index that was refused is in memory all the same)
        if value.refused() && self.types().is_array(value.ty()) {
            if let Some(ty) = self.refused_place(of, value.ty()) {
                value = Expr { ty: is(ty), ..value };
            }
        }
        self.range_of(value, from, to, span)
    }

    /// A range of a value (`range`).
    #[inline(never)]
    fn range_of(&mut self, value: Expr, from: Option<ExprId>, to: Option<ExprId>, span: Span) -> Expr {
        let value = self.resolved_first(value, span.start, "take a range of");
        let written = {
            let mut shown = Vec::new();
            self.branches_shown(&value, &mut shown);
            shown.pop().unwrap_or_default()
        };
        let value = self.defaulted(value, Taken::Nothing);
        // (the length a slice has where it has just been computed)
        let of_len = self.length_side(&value);
        // A bound is what an index is: each is the sum it is where it is
        // computed
        let ranged = value.ty();
        let start = from.map(|bound| self.index_or_bound(ranged, bound, "a range bound"));
        let of_start = start.iter().flatten().next().map(|bound| self.side_asked(bound));
        let end = to.map(|bound| self.index_or_bound(ranged, bound, "a range bound"));
        let of_end = end.iter().flatten().next().map(|bound| self.side_asked(bound));
        if value.is_error() {
            return Expr::unknown(&[value], span);
        }
        // (a fixed array in memory is ranged where it is there)
        let (value, _) = self.sequence(value);
        let ty = value.ty();
        let (elem, mutable, len) = match *self.types().kind(ty) {
            TyKind::Slice { mutable, of } => (of, mutable, None),
            TyKind::Many { mutable, to: elem } => {
                if to.is_none() {
                    self.error(span.start, "a range on a many-pointer needs an end: it has no length");
                    return Expr::error(span);
                }
                (elem, mutable, None)
            }
            TyKind::Terminated { .. } => {
                let (shown, text) = (self.show(ty), value.span.text(self.source));
                self.error(span.start, format!("cannot take a range of {shown}: make it a slice with cstr({text})"));
                return Expr::error(span);
            }
            TyKind::Pointer { mutable, to } if self.types().is_array(to) => {
                let TyKind::Array { ref len, elem } = *self.types().kind(to) else { unreachable!() };
                (elem, mutable, Some(len.clone()))
            }
            _ => {
                let hint = self
                    .address_hint(&value, None, false)
                    .unwrap_or_else(|| ": use a slice or a pointer to an array of N elements, *[N]T".to_string());
                // (what a name is of is what cannot be ranged)
                let written = match self.types().written(ty) {
                    TyKind::Named { .. } if self.types().variants(ty).is_none() => self.show(self.types().bare(ty)),
                    _ => written,
                };
                self.error(span.start, format!("cannot take a range of {written}{hint}"));
                return Expr::error(span);
            }
        };
        // (a refused bound has its error)
        if matches!(start, Some(None)) || matches!(end, Some(None)) || self.placeless(elem, span.start) {
            return Expr::error(span);
        }
        let (start, end) = (start.flatten(), end.flatten());
        let slice = matches!(self.types().kind(ty), TyKind::Slice { .. });
        let many = matches!(self.types().kind(ty), TyKind::Many { .. });
        // Two constants on a `*[N]T` are in range, or an error
        let zero = Const::Int(BigInt::from(0));
        let number = |this: &Self, bound: &Option<Expr>, unwritten: Option<Const>| match bound {
            Some(bound) => this.index_number(bound),
            None => unwritten,
        };
        if let Some(n) = &len {
            let s = number(self, &start, Some(zero.clone()));
            let e = number(self, &end, Some(n.clone().into()));
            if let (Some(s), Some(e)) = (s, e) {
                let fits = match (s.count(), e.count()) {
                    (Some(s), Some(e)) => s.at_most(&e).may() && e.at_most(n).may(),
                    // (one is below 0)
                    _ => false,
                };
                if !fits {
                    let shown = self.show(ty);
                    self.error(span.start, format!("range {}..{} is out of bounds for {shown}", s.text(), e.text()));
                    // (it is of its elements all the same)
                    return Expr { kind: ExprKind::Error, ty: is(self.program.types.slice(mutable, elem)), span };
                }
            }
        }
        let of_len = if slice { of_len } else { len.clone().map(|len| self.side_of_len(len)) };
        let (proven, for_some) =
            self.proven_by(|checker| many || checker.range_proven(of_start.as_ref(), of_end.as_ref(), of_len.as_ref()));
        // (two constants that do not fit an array are an error, and no none)
        let written = len.as_ref().is_some_and(|len| {
            number(self, &start, Some(zero.clone())).is_some() && number(self, &end, Some(len.clone().into())).is_some()
        });
        let tested = if self.tested == Some(span) {
            // (an assignment writes it, or copies it: `sema/bulk.rs`)
            let bounds = (number(self, &start, Some(zero)), number(self, &end, len.clone().map(Const::from)));
            let known = match bounds {
                (Some(start), Some(end)) => start.count().zip(end.count()).filter(|(s, e)| s.at_most(e).may()).map(|(s, e)| e.less(s)),
                _ => None,
            };
            let zero = Side::of_number(0);
            let end = of_end.or(of_len).unwrap_or_else(|| zero.clone());
            self.ranged = Some(super::bulk::Ranged { proven, many, start: of_start.unwrap_or(zero), end, known });
            false
        } else {
            // (one whose bounds nothing proves is an optional, and none
            // where they do not fit)
            let tested = !(proven && self.without_test(!many, span.start));
            self.range_noted(tested, of_start, of_end, of_len, span.start);
            tested
        };
        let size = self.types().laid(elem) as u32;
        // A part of a brand of a slice is of the brand, and the whole of a
        // table is the table: a part of one starts again at 0, and is a
        // plain slice (reference 2.13)
        let of_brand = slice.then(|| self.types().brand(ty)).flatten();
        let of_brand = of_brand.filter(|&brand| self.types().table_of(brand).is_none() || (from.is_none() && to.is_none()));
        let slice = of_brand.unwrap_or_else(|| self.program.types.slice(mutable, elem));
        let ty = match tested {
            true => self.program.types.optional(slice),
            false if for_some && !written => self.program.types.either(slice),
            false => slice,
        };
        Expr {
            kind: ExprKind::Range { of: Box::new(value), start: start.map(Box::new), end: end.map(Box::new), len, size, tested },
            ty: is(ty),
            span,
        }
    }

    /// The length of data that is a slice, which is known where the
    /// program is compiled: the value is the data's address with it.
    fn data_len(types: &Types, value: &Expr) -> Option<u32> {
        let [_, len] = value.pair(types).filter(|[address, _]| matches!(address.kind, ExprKind::Data(_)))?;
        match len.number()? {
            Const::Int(n) => n.to_u32(),
            _ => None,
        }
    }

    /// An index or a range at `at` is proven: whether it goes without a
    /// test, also where the program writes one (`asked`).
    fn without_test(&mut self, asked: bool, at: u32) -> bool {
        if !asked {
            return true;
        }
        if !self.untested.contains(&at) {
            self.untested.push(at);
        }
        !self.left_tested.contains(&at)
    }

    fn index_or_bound(&mut self, of: TyId, index: ExprId, what: &str) -> Option<Expr> {
        self.by_itself(|checker| checker.index_or_bound_alone(of, index, what))
    }

    fn index_or_bound_alone(&mut self, of: TyId, index: ExprId, what: &str) -> Option<Expr> {
        let at = self.ast.expr(index).span.start;
        let value = self.infer(index);
        // (one refused where it is has its type all the same, and is no
        // index to ask more of)
        if value.is_error() || value.refused() {
            return None;
        }
        let integer = match &value.ty {
            Ty::Lit(set) => set.is_int(),
            Ty::Is(ty) => self.types().int(*ty).is_some_and(|(bits, _)| bits <= 32),
        };
        if !integer {
            let shown = self.show_ty(&value.ty);
            self.error(at, format!("{what} must be an integer of at most 32 bits, not {shown}"));
            return None;
        }
        // (a table is indexed by its brand, and by nothing else)
        if self.brand_index(of, &value, at) {
            return None;
        }
        let value = self.defaulted(value, Taken::Bits32);
        (!value.is_error()).then_some(value)
    }

    /// Whether `??`, `if let` or `&` tests an index where nothing proves it.
    fn is_tested(&self, index: ExprId) -> bool {
        self.testing.iter().any(|(tested, _)| *tested == index)
    }

    /// `p[i]` where `p` is an address or an array that lies in memory.
    /// The value back where it is neither: the caller says what it is.
    pub fn index_memory(&mut self, value: Expr, index: ExprId, span: Span) -> Result<Expr, Expr> {
        let writing = self.writing.contains(&index);
        let tested = self.testing.iter().find(|(tested, _)| *tested == index).map(|(_, loads)| *loads);
        match self.indexed(value, index, span)? {
            Indexed::Element(element) => Ok(element),
            Indexed::Unproven { of, index, len, elem, .. } if tested.is_some() => {
                let loads = tested == Some(true);
                let size = self.types().laid(elem) as u32;
                let ty = if loads {
                    elem
                } else {
                    let mutable = self.types().writable(of.ty());
                    let address = self.program.types.pointer(mutable, elem);
                    self.program.types.optional(address)
                };
                Ok(Expr { kind: ExprKind::Element { of, index, len, size, loads }, ty: is(ty), span })
            }
            Indexed::Unproven { of, index, len, of_len, elem } => {
                self.unproven(&of, &index, len.clone(), of_len, elem, writing);
                // (the element is what it would be: what else is wrong
                // with what is done with it is another fact)
                let size = self.types().laid(elem) as u32;
                let address = match len {
                    Some(_) => *of,
                    None => self.part(*of, 0, span),
                };
                let address = self.moved(address, *index, size, None, elem, span);
                Ok(self.place_at(address, elem, span))
            }
        }
    }

    /// What is said of an index that nothing proves, where it is read or
    /// written with no check (reference 4.7).
    fn unproven(&mut self, of: &Expr, index: &Expr, len: Option<Count>, of_len: Option<Side>, elem: TyId, writing: bool) {
        let at = index.span.start;
        // (as what it is: a name or a brand of a slice has its elements)
        let shown = self.show(self.types().bare(of.ty()));
        let ways = "(as in xs[i] ?? v, or if let x = xs[i] { ... })";
        let ranged = match index.ty {
            // (of elements that are addresses a range is said to be too
            // wide only where one is written)
            Ty::Is(_) if !writing && self.types().takes_pointer(elem) => None,
            // (and where one can be: not of a bound of which nothing is known)
            Ty::Is(ty) => {
                let bound = self.types().bound(ty).filter(|bound| !matches!(bound, Count::Open(n) if n.as_bound().is_none()));
                bound.map(|bound| (self.show(self.types().bare(ty)), bound))
            }
            Ty::Lit(_) => None,
        };
        // (where a constant is asked for, that says what is wrong)
        if self.of_type() || self.global_value.is_some() {
            return;
        }
        let too_wide = len.is_some() && ranged.is_some();
        let message = match (&len, ranged) {
            (None, _) if writing => "writing to an element of a slice needs its index checked: use if let on its address (&s[i]), or compare it with the length first (assert i < s.len)".to_string(),
            (None, _) => match self.index_number(index) {
                Some(Const::Int(n)) => {
                    format!("index {n} on {shown} requires 'if let' or '??': a slice's length is only known at run time {ways}")
                }
                _ => format!("runtime index on {shown} requires 'if let' or '??' {ways}"),
            },
            // (a range that may pass the length was meant to prove it)
            (Some(len), Some((ranged, bound))) => {
                let way = if writing { "if let on its address (&xs[i])" } else { "'??'" };
                // (a number that each instance has otherwise is shown by the
                // types)
                let most = match (bound.known(), len.known()) {
                    (Some(bound), Some(len)) => format!(" (max index {} >= {len})", bound.saturating_sub(1)),
                    _ => String::new(),
                };
                format!("index type {ranged} may exceed {shown} bounds{most} — narrow the index range to fit, or use {way}")
            }
            (Some(_), None) if writing => {
                "writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])".to_string()
            }
            (Some(_), None) => format!("runtime index on {shown} requires 'if let' or '??' {ways}"),
        };
        // What a comparison said of the index before a write since, or
        // why the index has no range that a comparison or a `let` nearly
        // gave it
        let low = self.side_asked(index);
        let high = of_len.or_else(|| len.clone().map(|len| self.side_of_len(len)));
        let ended = high.map_or_else(String::new, |high| self.ended_hint(&low, &high, true, "index"));
        match len {
            _ if !ended.is_empty() => self.error(at, format!("{message}{ended}")),
            // (and no more of a range that is too wide)
            _ if too_wide => self.error(at, message),
            Some(needed) => {
                let why = self.range_hint(index, needed.clone());
                self.error(at, format!("{message}{why}"));
                if !writing {
                    self.range_ended(index, needed);
                }
            }
            None => self.error(at, message),
        }
    }

    /// The element `p[i]` of a sequence in memory, or what an index that
    /// nothing proves would read: `??` checks it, and anything else
    /// refuses it.
    pub fn indexed(&mut self, value: Expr, index: ExprId, span: Span) -> Result<Indexed, Expr> {
        let value = self.decided(value);
        let value = self.resolved_first(value, span.start, "index");
        let ty = value.ty();
        let types = self.types();
        let (elem, len, shown_of) = match *types.kind(ty) {
            // (the value of a `??` is a value, also where it is read from
            // the place the element or the fallback lies in)
            TyKind::Array { .. } if matches!(&value.kind, ExprKind::At { address, .. } if matches!(address.kind, ExprKind::Coalesce { place: true, .. })) => {
                return Err(value)
            }
            TyKind::Array { ref len, elem } if matches!(value.kind, ExprKind::At { .. }) => {
                // (given to `&` it is the pointer to it that it is there)
                let addressed = self.testing.iter().any(|&(tested, loads)| tested == index && !loads);
                let len = len.clone();
                let shown = match &value.kind {
                    ExprKind::At { address, .. } if addressed => {
                        let mutable = types.writable(address.ty());
                        self.program.types.pointer(mutable, ty)
                    }
                    _ => types.bare(ty),
                };
                (elem, Some(len), shown)
            }
            TyKind::Pointer { to, .. } => match *types.kind(to) {
                TyKind::Array { ref len, elem } => (elem, Some(len.clone()), ty),
                // What a pointer points to is its one element
                _ => {
                    let Some(index) = self.index_value(ty, index) else { return Ok(Indexed::Element(Expr::error(span))) };
                    let number = self.index_number(&index).and_then(|n| n.side());
                    if number.is_none_or(|n| Count::from(1u32).has(&n).no()) {
                        let (shown, elem) = (self.show(ty), self.show(to));
                        self.error(
                            index.span.start,
                            format!("cannot index {shown} past its one element: read it with .*, or index a [*]{elem}"),
                        );
                        return Ok(Indexed::Element(Expr::error(span)));
                    }
                    return Ok(Indexed::Element(self.place_at(value, to, span)));
                }
            },
            TyKind::Many { to, .. } => (to, None, ty),
            TyKind::Slice { of, .. } => {
                // (its length where it has just been computed: what the
                // index writes is not in it)
                let len = self.length_side(&value);
                let asked = self.is_tested(index);
                let Some(index) = self.index_value(ty, index) else { return Ok(Indexed::Element(Expr::error(span))) };
                if self.placeless(of, span.start) {
                    return Ok(Indexed::Element(Expr::error(span)));
                }
                if self.types().open(of) {
                    self.unsupported(span, "a type that names itself, read where it is declared");
                    return Ok(Indexed::Element(Expr::error(span)));
                }
                // An index that is known to be below the length is in
                // range: data that is a slice has its length where the
                // program is compiled, and of any other slice a comparison
                // with its length says so
                let (proven, for_some) = self.proven_by(|checker| len.as_ref().is_some_and(|len| checker.index_proven(&index, len)));
                self.proven_for_some = for_some.then_some(span);
                if proven && self.without_test(asked, index.span.start) {
                    let size = self.types().laid(of) as u32;
                    let known = Self::data_len(self.types(), &value).and_then(|len| Some((value.pair(self.types())?[0].clone(), len)));
                    let (address, within) = match known {
                        Some((address, len)) => (address, Within::Length(len)),
                        None => {
                            let at = value.span;
                            (self.part(value, 0, at), Within::Slice)
                        }
                    };
                    let address = within_length(self.moved(address, index, size, None, of, span), within);
                    return Ok(Indexed::Element(self.place_at(address, of, span)));
                }
                return Ok(Indexed::Unproven { of: Box::new(value), index: Box::new(index), len: None, of_len: len, elem: of });
            }
            _ => return Err(value),
        };
        let asked = self.is_tested(index);
        let Some(index) = self.index_value(ty, index) else { return Ok(Indexed::Element(Expr::error(span))) };
        let number = self.index_number(&index);
        if let (Some(len), Some(n)) = (&len, &number) {
            if n.side().is_some_and(|n| len.has(&n).no()) {
                let (n, shown) = (n.text(), self.show(shown_of));
                self.error(index.span.start, format!("index {n} out of bounds for {shown}"));
                return Ok(Indexed::Element(Expr { kind: ExprKind::Error, ty: is(elem), span }));
            }
        }
        if self.types().open(elem) {
            self.unsupported(span, "a type that names itself, read where it is declared");
            return Ok(Indexed::Element(Expr::error(span)));
        }
        if self.placeless(elem, span.start) {
            return Ok(Indexed::Element(Expr::error(span)));
        }
        let size = self.types().laid(elem) as u32;
        // An element of an array in place that a constant picks is where
        // the array is, that many bytes on
        let in_place = matches!(self.types().kind(ty), TyKind::Array { .. });
        if in_place {
            if let Some(Const::Int(n)) = &number {
                return Ok(Indexed::Element(self.part(value, n.to_usize().unwrap_or(0), span)));
            }
        }
        // (any other is reached through the array's address, which is made
        // where the array is named)
        let named = value.span;
        let of = if in_place { self.address_of(value, named) } else { value };
        if let Some(len) = &len {
            let side = self.side_of_len(len.clone());
            let (proven, for_some) = self.proven_by(|checker| checker.index_proven(&index, &side));
            // (a constant that is not below it is an error, and no none)
            self.proven_for_some = (for_some && number.is_none()).then_some(span);
            if !(proven && self.without_test(asked, index.span.start)) {
                return Ok(Indexed::Unproven { of: Box::new(of), index: Box::new(index), len: Some(len.clone()), of_len: None, elem });
            }
        }
        let mut address = self.moved(of, index, size, None, elem, span);
        if let Some(len) = len {
            address = within_length(address, Within::Length(len.laid() as u32));
        }
        Ok(Indexed::Element(self.place_at(address, elem, span)))
    }

    /// The address of a value that lies in memory, as it is written for
    /// it: `&xs[i]` for `xs[i]`, `p` for `p.*`, and `(&a) ?? (&b)` for
    /// `a ?? b`. With the type of the address. None for any other value,
    /// and no text for one that is long.
    pub(super) fn address_written(&mut self, value: &Expr) -> Option<(TyId, Option<String>)> {
        let address = match &value.kind {
            ExprKind::At { .. } => self.address_of(value.clone(), value.span).ty(),
            // (an element that `if let` tests the index of)
            ExprKind::Element { of, loads: true, .. } => {
                let mutable = self.types().writable(of.ty());
                self.program.types.pointer(mutable, value.ty())
            }
            _ => return None,
        };
        fn short(text: &str) -> Option<&str> {
            (text.len() <= 60 && !text.contains('\n')).then_some(text)
        }
        fn ungrouped(text: &str) -> &str {
            let mut text = text.trim();
            while text.starts_with('(') && closes(text, 0) == Some(text.len() - 1) {
                text = text[1..text.len() - 1].trim();
            }
            text
        }
        /// Where the bracket opened at `open` is closed
        fn closes(text: &str, open: usize) -> Option<usize> {
            let mut depth = 0;
            for (i, c) in text.char_indices().skip(open) {
                match c {
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(i);
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        /// Where a `??` stands outside every bracket
        fn coalesce(text: &str) -> Option<usize> {
            let mut depth = 0;
            let bytes = text.as_bytes();
            for (i, c) in bytes.iter().enumerate() {
                match c {
                    b'(' | b'[' | b'{' => depth += 1,
                    b')' | b']' | b'}' => depth -= 1,
                    b'?' if depth == 0 && bytes.get(i + 1) == Some(&b'?') => return Some(i),
                    _ => {}
                }
            }
            None
        }
        fn written(text: &str) -> Option<String> {
            let text = ungrouped(text);
            if let Some(at) = coalesce(text) {
                let (a, b) = (written(&text[..at])?, written(&text[at + 2..])?);
                return Some(format!("({a}) ?? ({b})"));
            }
            match text.strip_suffix(".*") {
                Some(pointer) => short(pointer.trim_end()).map(str::to_string),
                None => short(text).map(|text| format!("&{text}")),
            }
        }
        let text = value.span.text(self.source);
        // (a part of an element or its fallback, `(a ?? b).x`, is of a
        // value that is in one of two places)
        let of_two = matches!(&value.kind, ExprKind::At { address, .. } if matches!(address.kind, ExprKind::Coalesce { place: true, .. }));
        if of_two && coalesce(ungrouped(text)).is_none() {
            return None;
        }
        Some((address, written(text)))
    }

    /// The address that an array has which was read whole, where it lies in
    /// memory: its type.
    pub(super) fn address_of_value(&mut self, value: &Expr) -> Option<TyId> {
        let Ty::Is(ty) = value.ty else { return None };
        if !self.types().is_array(ty) {
            return None;
        }
        if let ExprKind::Local(local, _) = value.kind {
            if let Some(copy) = self.copies.get(&local) {
                return Some(copy.address);
            }
        }
        self.address_written(value).map(|(address, _)| address)
    }

    /// How to have the address of an array that was read whole (a row
    /// `xs[i]`, a field `p.items`, a variable that copied one), after a
    /// message that refuses its value. Nothing where the address would
    /// be refused too, as what `want` takes.
    pub fn address_hint(&mut self, value: &Expr, want: Option<TyId>, receiver: bool) -> Option<String> {
        let takes = |types: &Types, address: TyId| {
            want.is_none_or(|want| {
                types.same(address, want)
                    || types.widens(address, want)
                    || match (types.kind(address), types.written(types.there(want))) {
                        (TyKind::Pointer { mutable: has, to }, TyKind::Slice { mutable, of }) => {
                            (*has || !*mutable) && matches!(types.kind(*to), TyKind::Array { elem, .. } if types.same(*elem, *of))
                        }
                        _ => false,
                    }
            })
        };
        self.address_hint_for(value, takes, receiver)
    }

    /// The same, where `takes` says whether the address would be taken.
    pub(super) fn address_hint_for(&mut self, value: &Expr, takes: impl Fn(&Types, TyId) -> bool, receiver: bool) -> Option<String> {
        let Ty::Is(ty) = value.ty else { return None };
        if !self.types().is_array(ty) {
            return None;
        }
        if let ExprKind::Local(local, _) = value.kind {
            if let Some(copy) = self.copies.get(&local) {
                return if takes(self.types(), copy.address) { self.copy_hint(local) } else { None };
            }
        }
        let (address, text) = self.address_written(value)?;
        let text = text?;
        if !takes(self.types(), address) {
            return None;
        }
        Some(format!(": write {} for its address", if receiver { format!("({text})") } else { text }))
    }

    /// How to have the address of what a variable is a copy of, where it
    /// is of a value in memory.
    pub fn copy_hint(&self, local: LocalId) -> Option<String> {
        let copy = self.copies.get(&local)?;
        let name = &self.locals[local.0 as usize].name;
        Some(format!(": {name} is a copy of {}; for its address, {}", copy.of, copy.write))
    }

    /// What a variable declared with `value` is a copy of: a value in
    /// memory that holds parts, or another copy of one. `word`: what
    /// declares it, `let` or `if let`.
    pub fn copy_of(&mut self, value: &Expr, ty: TyId, name: &str, word: &str) -> Option<super::check::Copied> {
        if !self.types().is_array(ty) && self.types().fields(ty).is_none() {
            return None;
        }
        // A copy of a copy has its address where the first was made
        if let ExprKind::Local(from, _) = value.kind {
            let first = self.copies.get(&from)?;
            let of = self.locals[from.0 as usize].name.clone();
            return Some(super::check::Copied { of, address: first.address, write: first.write.clone() });
        }
        let (address, text) = self.address_written(value)?;
        let of = value.span.text(self.source);
        let of = if of.len() <= 60 && !of.contains('\n') { of.to_string() } else { "a value in memory".to_string() };
        let text = text.unwrap_or_else(|| "&xs[i]".to_string());
        Some(super::check::Copied { of, address, write: format!("write {word} {name} = {text}") })
    }

    /// A fixed array that lies in memory, as the `*[N]T` it is there; any
    /// other value as it is.
    pub(super) fn in_place(&mut self, value: Expr) -> Expr {
        let Ty::Is(ty) = value.ty else { return value };
        // (an element or its fallback, `a ?? b`, is a value: it has two places)
        match (self.types().kind(ty), &value.kind) {
            (TyKind::Array { .. }, ExprKind::At { address, .. }) if !matches!(address.kind, ExprKind::Coalesce { place: true, .. }) => {
                let span = value.span;
                self.address_of(value, span)
            }
            _ => value,
        }
    }

    /// What a loop walks the elements of: a slice, a pointer to an array,
    /// a terminated array, and a fixed array that lies in memory, as the
    /// `*[N]T` it is there. With the element's type, whether the elements
    /// are written through it, and the length a `*[N]T` has.
    pub fn sequence(&mut self, value: Expr) -> (Expr, Option<(TyId, bool, Option<Count>)>) {
        if value.is_error() {
            return (value, None);
        }
        let value = self.in_place(value);
        let elements = match *self.types().kind(value.ty()) {
            // (one that was refused where it is, an element of an array of
            // arrays, has elements all the same)
            TyKind::Array { ref len, elem } if value.refused() => Some((elem, true, Some(len.clone()))),
            TyKind::Slice { mutable, of } => Some((of, mutable, None)),
            TyKind::Terminated { elem } => Some((elem, false, None)),
            TyKind::Pointer { mutable, to } => match *self.types().kind(to) {
                TyKind::Array { ref len, elem } => Some((elem, mutable, Some(len.clone()))),
                _ => None,
            },
            _ => None,
        };
        (value, elements)
    }

    /// `a ?? b`: the element `a` is where its index is in range, and else
    /// `b` (reference 4.7).
    #[inline(never)]
    pub fn coalesce(&mut self, lhs: ExprId, rhs: ExprId, span: Span) -> Expr {
        let pattern = self.fallback_of.take_if(|(fallback, _)| *fallback == rhs).map(|(_, pattern)| pattern);
        self.coalesce_to(lhs, rhs, span, pattern.map(Fallback::Decides))
    }

    /// `want`: the type of the place the value is given to. Where that
    /// is an address or a slice the element converts to, the fallback is
    /// given for it: a constant one will do for a place that writes
    /// nothing, also for a parameter whose type this decides.
    pub fn coalesce_to(&mut self, lhs: ExprId, rhs: ExprId, span: Span, want: Option<Fallback>) -> Expr {
        let ast = self.ast;
        let mut said = self.diagnostics.len();
        let left = self.tested(lhs, "??");
        // (once it is said of another type, `x ?? y` is `x`: what else is
        // wrong with it is said too)
        if !left.is_error() && !self.can_be_tested(lhs, &left) {
            self.error(span.start, "?? requires an optional expression or bounds-checked index");
            said = self.diagnostics.len();
        }
        // (what is wrong with the fallback alone leaves the value its type:
        // what else is wrong with the expression is said too)
        let refused = self.diagnostics.len() != said;
        // The fallback runs only where the left side is not there: what it
        // assigns is assigned on that path
        let before = self.state.clone();
        if left.is_error() {
            // (the type of its numbers is what the left side would have
            // said; a none in a literal is told that nothing gives it one)
            if self.written_none(rhs).is_none() {
                let fallback = self.infer(rhs);
                if matches!(fallback.ty, Ty::Is(ty) if self.holds_none(ty)) {
                    self.nones_alone(&fallback);
                }
            }
            self.state = {
                let here = self.state.clone();
                self.join(before, here)
            };
            return Expr::unknown(&[left], span);
        }
        // The fallback is given for the type without its ranges
        let elem = self.types().there(left.ty());
        let given = self.types().base(elem);
        let given = match want {
            Some(Fallback::For(want)) if self.types().is_pointer(want) && self.types().widens(given, want) => want,
            Some(Fallback::Decides(pattern)) => self.for_reading(given, pattern),
            _ => given,
        };
        let layout = (self.is_compound(given) || self.types().takes_pointer(given)).then_some(given);
        let fallback = if let Some(at) = self.written_none(rhs) {
            self.none_to(at, ast.expr(rhs).span, given, "")
        } else {
            match self.reference_to(rhs, given, "") {
                Some(value) => value,
                None => self.infer_with(rhs, layout),
            }
        };
        let (given, ty) = self.with_fallback(elem, &fallback, given);
        let fallback = self.meet_place(rhs, fallback, given, "");
        self.state = {
            let here = self.state.clone();
            self.join(before, here)
        };
        // (one that is refused gives no bound: it has its error)
        if refused || fallback.is_error() || left.refused() {
            let ty = if self.types().is_pointer(given) { given } else { elem };
            return Expr { kind: ExprKind::Error, ty: is(ty), span };
        }
        // (what is always there needs no fallback)
        let optional = self.types().present(left.ty()).is_some();
        if !optional && !matches!(left.kind, ExprKind::Element { .. }) {
            return Expr { ty: is(ty), span, ..left };
        }
        // An element of several registers that lies in memory either way is
        // read once, from the place it is in (a fallback that was refused
        // is no place)
        let place =
            !optional && self.diagnostics.len() == said && self.types().count(elem) > 1 && matches!(fallback.kind, ExprKind::At { .. });
        if !place {
            let kind = ExprKind::Coalesce { of: Box::new(left), fallback: Box::new(fallback), place };
            return Expr { kind, ty: is(ty), span };
        }
        let address = self.address_of(fallback, span);
        let pointer = address.ty();
        let mut left = left;
        if let ExprKind::Element { loads, .. } = &mut left.kind {
            *loads = false;
            left.ty = is(self.program.types.optional(pointer));
        }
        let value = Expr { kind: ExprKind::Coalesce { of: Box::new(left), fallback: Box::new(address), place }, ty: is(pointer), span };
        self.place_at(value, ty, span)
    }

    /// The type of an address or a slice for a parameter of a generic that
    /// its argument decides, `[]T`: nothing is written through it there.
    fn for_reading(&mut self, given: TyId, pattern: TyId) -> TyId {
        match (self.types().kind(given), self.types().kind(pattern)) {
            (&TyKind::Slice { of, .. }, TyKind::Slice { mutable: false, .. }) => self.program.types.slice(false, of),
            (&TyKind::Pointer { to, .. }, TyKind::Pointer { mutable: false, .. }) => self.program.types.pointer(false, to),
            _ => given,
        }
    }

    /// What the fallback of a `??` is given for, and the type of the value.
    /// `given`: the type of the value on the left without its ranges. The
    /// two sides agree part by part, as the branches of an `if` do, so each
    /// part has the larger of its two bounds (reference 2.2, Values that
    /// join). A named struct has the ranges of its fields: with a fallback
    /// that is past them, the value is the struct that it names.
    fn with_fallback(&mut self, elem: TyId, fallback: &Expr, given: TyId) -> (TyId, TyId) {
        if self.types().is_pointer(given) {
            return (given, given);
        }
        if !self.types().is_number(elem) && !self.is_compound(elem) {
            return (given, elem);
        }
        let own = self.id_of(&fallback.ty);
        let own = self.type_read(own, Some(fallback));
        let own = if Self::open(fallback) { self.pairs_as_slices(own, elem) } else { own };
        let said = self.diagnostics.len();
        let agreed = self.agree_types(&[(elem, None), (own, Some(fallback))], Set::Branches, Some(given));
        self.diagnostics.truncate(said);
        let types = self.types();
        let unranged = |ty: TyId| types.base(types.plain(ty));
        let each =
            |from: TyId, to: TyId| types.parts_given(from, to).iter().all(|&(from, to)| from.is_some_and(|from| types.widens(from, to)));
        let met = |from: TyId, to: TyId| types.widens(from, to) || (Self::open(fallback) && each(from, to));
        match agreed {
            Ok(agreed) if types.same(agreed, elem) => (given, elem),
            Ok(agreed) if types.same(unranged(agreed), unranged(elem)) => (agreed, agreed),
            // (a number of another type is one of the element's, in the range
            // that the two agree on, a `u64#9` beside a `u32#5`, and so is
            // each number of a literal)
            Ok(agreed) if met(agreed, unranged(elem)) => {
                let ty = unranged(elem);
                let ty = self.ranged_as(Some(agreed), ty);
                let ty = if self.types().same(ty, elem) { elem } else { ty };
                (ty, ty)
            }
            // (what follows is refused, where the fallback is given: a
            // part that agrees on more than the type has, or on nothing)
            Ok(_) if self.is_compound(own) && !types.same(unranged(elem), elem) => (unranged(elem), unranged(elem)),
            _ => (given, given),
        }
    }

    /// The type of a literal that is given for one of `want`, where each
    /// pair of an address and a length that stands for a slice there is one:
    /// that is what agrees with the slice beside it.
    fn pairs_as_slices(&mut self, own: TyId, want: TyId) -> TyId {
        let types = self.types();
        match (types.kind(own).clone(), types.held(want)) {
            (TyKind::Tuple(fields), TyKind::Slice { .. }) if fields.len() == 2 => want,
            (TyKind::Tuple(fields), TyKind::Tuple(_)) => {
                let wants: Vec<Option<TyId>> = (0..fields.len()).map(|at| types.field_given(want, own, at)).collect();
                let mut wants = wants.into_iter();
                let fields = fields.with(|field| match wants.next().flatten() {
                    Some(want) => self.pairs_as_slices(field.ty, want),
                    None => field.ty,
                });
                self.program.types.tuple(fields)
            }
            (TyKind::Array { len, elem }, &TyKind::Array { elem: want, .. }) => {
                let elem = self.pairs_as_slices(elem, want);
                self.program.types.array(len, elem)
            }
            _ => own,
        }
    }

    /// An address moved by a number of elements: the address of one of
    /// them. `back` says which way a move that is written goes; an index
    /// gives none.
    fn moved(&mut self, base: Expr, index: Expr, size: u32, back: Option<bool>, elem: TyId, span: Span) -> Expr {
        let mutable = self.types().writable(base.ty());
        let pointer = self.program.types.pointer(mutable, elem);
        let (back, picked) = (back == Some(true), back.is_none());
        let kind = ExprKind::Move { base: Box::new(base), index: Box::new(index), size, back, picked, within: None };
        Expr { kind, ty: is(pointer), span }
    }

    /// The bytes of a string literal, where the value is one written here,
    /// by its address or as a slice.
    pub(super) fn written_string(&self, value: &Expr) -> Option<Vec<u8>> {
        match &self.slice_of_literal(value).unwrap_or(value).kind {
            ExprKind::Data(id) if self.program.data[id.0 as usize].name.is_none() => self.strings.get(id).cloned(),
            _ => None,
        }
    }

    /// Whether a value is a string that is written there, one of several
    /// that are, or a part of a literal that is.
    pub(super) fn makes_string(&self, value: &Expr) -> bool {
        let mut makers = Vec::new();
        self.makers(value, &mut makers) && makers.iter().any(|maker| self.written_string(maker).is_some())
    }

    /// The elements an address is of: their type, and how many where the
    /// type says it. None for the address of one value.
    pub(super) fn row_of(&self, ty: TyId) -> Option<(TyId, Option<Count>)> {
        let types = self.types();
        match *types.held(ty) {
            TyKind::Pointer { to, .. } => match *types.kind(to) {
                TyKind::Array { ref len, elem } => Some((elem, Some(len.clone()))),
                _ => None,
            },
            TyKind::Many { to, .. } => Some((to, None)),
            TyKind::Terminated { elem } => Some((elem, None)),
            TyKind::Slice { of, .. } => Some((of, None)),
            _ => None,
        }
    }

    /// The type that the address of a literal with no type given has beside
    /// the address it is compared with (reference 4.3). Beside a pointer to
    /// one value, or to an array of a known length, it is laid out as a
    /// `let` of that type lays it out. Beside any other its elements agree
    /// with the ones there, and it stays the kind of pointer it is by
    /// itself. None for any other value, and where the two do not agree.
    fn type_beside(&mut self, value: &Expr, peer: &Expr) -> Option<TyId> {
        let (Ty::Is(own), Ty::Is(to)) = (&value.ty, &peer.ty) else { return None };
        // (beside an address that may be none, as beside the address)
        let types = self.types();
        let (own, to) = (types.there(*own), types.there(*to));
        let cells = self.open_literals(value).filter(|_| types.is_pointer(own) && types.is_pointer(to))?;
        let beside = self.open_literals(peer);
        let (row, elements) = (self.row_of(own), self.row_of(to));
        let sized = beside.is_none() && matches!(elements, Some((_, Some(_))));
        if types.is_address(own) && types.is_address(to) && row.is_some() == elements.is_some() && (row.is_none() || sized) {
            let agreed = self.agree_types(&[(own, Some(value)), (to, Some(peer))], Set::Branches, None).ok()?;
            // (a none in both has no type here)
            if self.holds_none(agreed) {
                return None;
            }
            let agreed = self.default_of(agreed);
            return match *self.types().kind(agreed) {
                TyKind::Pointer { to, .. } => Some(self.program.types.pointer(false, to)),
                _ => None,
            };
        }
        let ((_, len), (elem, _)) = (row?, elements?);
        let mut set: Vec<(TyId, Option<&Expr>)> = Vec::new();
        for cell in cells.iter().chain(beside.iter().flatten()) {
            self.literal_elements(&cell.value, &mut set);
        }
        if beside.is_none() {
            set.push((elem, None));
        }
        let agreed = self.agree_types(&set, Set::Part, None).ok().filter(|&agreed| !agreed.is_error())?;
        let agreed = self.default_of(agreed);
        let types = &mut self.program.types;
        let elem = types.base(agreed);
        Some(match len {
            Some(len) => {
                let array = types.array(len, elem);
                types.pointer(false, array)
            }
            None => types.slice(false, elem),
        })
    }

    /// Two addresses that are compared: the address of a literal is laid
    /// out as the other side has it. None where what they agree on is
    /// refused, which is said.
    fn beside(&mut self, a: Expr, b: Expr) -> Option<(Expr, Expr)> {
        let said = self.diagnostics.len();
        let to = self.type_beside(&a, &b);
        if self.diagnostics.len() > said {
            return None;
        }
        let met = to.map(|to| self.coerce(a.clone(), to, ""));
        let to = self.type_beside(&b, &a);
        let b = match to {
            Some(to) => self.coerce(b, to, ""),
            None => b,
        };
        Some((met.unwrap_or(a), b))
    }

    /// An operator with an address among its operands. The operands
    /// back where neither is one.
    pub fn pointer_operands(&mut self, op: ast::BinOp, a: Expr, b: Expr, span: Span) -> Result<Expr, Box<(Expr, Expr)>> {
        let pointer = |ty: &Ty| matches!(ty, Ty::Is(ty) if self.types().takes_pointer(*ty));
        // A string is bytes in memory, never a character: next to a number
        // its value would be its address
        // (one that is cast to an address of its bytes is that address)
        let string = |value: &Expr| {
            let bytes = |ty: TyId| match *self.types().held(ty) {
                TyKind::Pointer { to, .. } => self.types().is_array(to),
                _ => self.types().is_slice(ty),
            };
            self.written_string(value).filter(|_| !matches!(value.ty, Ty::Is(ty) if !bytes(ty)))
        };
        let lone = match (string(&a), string(&b)) {
            (Some(bytes), None) if !pointer(&b.ty) => Some((bytes, true)),
            (None, Some(bytes)) if !pointer(&a.ty) => Some((bytes, false)),
            _ => None,
        };
        // ...and a single-quoted literal is a codepoint, never a string:
        // compared with an address it would be taken for one
        let quoted = |checker: &Self, value: &Expr| -> Option<u32> {
            let text = value.span.text(checker.source).trim_start_matches(['(', ' ']);
            match (text.starts_with('\''), value.number()) {
                (true, Some(Const::Int(n))) => u32::try_from(n).ok(),
                _ => None,
            }
        };
        let codepoint = match (op.is_comparison(), pointer(&a.ty), pointer(&b.ty)) {
            (true, _, true) => quoted(self, &a).map(|codepoint| (codepoint, true)),
            (true, true, _) => quoted(self, &b).map(|codepoint| (codepoint, false)),
            _ => None,
        };
        if let Some((codepoint, left)) = codepoint {
            let (single, double) = (spell_codepoint(codepoint, '\''), spell_codepoint(codepoint, '"'));
            let (shown_a, shown_b) = (self.show_ty(&a.ty), self.show_ty(&b.ty));
            let (shown_a, shown_b) = if left { (single, shown_b) } else { (shown_a, single) };
            self.error(
                span.start,
                format!(
                    "'{}' cannot be applied to {shown_a} and {shown_b} — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ({double})",
                    op.text()
                ),
            );
            return Ok(Expr { kind: ExprKind::Error, ty: is(TyId::BOOL), span });
        }
        if let Some((bytes, left)) = lone {
            let text = if self.compounding.is_some() { format!("{}=", op.text()) } else { op.text().to_string() };
            let (shown_a, shown_b) = (self.show_ty(&a.ty), self.show_ty(&b.ty));
            let (shown_a, shown_b) = if left { ("a string".to_string(), shown_b) } else { (shown_a, "a string".to_string()) };
            let told = not_a_character(&bytes);
            self.error(span.start, format!("'{text}' cannot be applied to {shown_a} and {shown_b} — {told}"));
            let ty = if op.is_comparison() { TyId::BOOL } else { TyId::ERROR };
            return Ok(Expr { kind: ExprKind::Error, ty: is(ty), span });
        }
        if !pointer(&a.ty) && !pointer(&b.ty) {
            return Err(Box::new((a, b)));
        }
        let (a, b) = match op.is_comparison() {
            true => match self.beside(a, b) {
                Some(met) => met,
                None => return Ok(Expr::error(span)),
            },
            false => (a, b),
        };
        let (a, b) = (self.decided(a), self.decided(b));
        if a.is_error() || b.is_error() {
            return Ok(Expr::unknown(&[a, b], span));
        }
        Ok(self.pointer_arithmetic(op, a, b, span))
    }

    /// A cast from or to an address. The value back where neither is one.
    pub fn pointer_cast_of(&mut self, value: Expr, to: TyId, how: ast::Conversion, span: Span) -> Result<Expr, Expr> {
        let from = value.ty();
        if !self.types().is_pointer(from) && !self.types().is_pointer(to) {
            return Err(value);
        }
        self.pointer_cast(value, to, how, span)
    }

    /// `&literal` given to a place of a pointer type: the literal is of
    /// the type the pointer points to. None for any other expression.
    pub fn reference_to(&mut self, e: ExprId, want: TyId, prefix: &str) -> Option<Expr> {
        let ast::ExprKind::Unary { op: UnOp::Ref, operand } = &self.ast.expr(self.ungrouped(e)).kind else { return None };
        // (a cell under a `mut` is laid out as one written `mut` is)
        if self.written_cell(e, want).0 {
            return None;
        }
        if let Some(refused) = self.typed_literal_given(e, want, prefix) {
            return Some(refused);
        }
        let value = self.in_cell(*operand, |checker| checker.reference_given(e, want, prefix));
        // (the address of a literal is one of the brand its place asks for)
        let branded = self.types().brand(self.types().there(want)).is_some();
        value.map(|value| if branded { self.literal_given(value, want, prefix) } else { value })
    }

    fn reference_given(&mut self, e: ExprId, want: TyId, prefix: &str) -> Option<Expr> {
        let ast = self.ast;
        let mut inner = e;
        while let ast::ExprKind::Paren(next) = &ast.expr(inner).kind {
            inner = *next;
        }
        let ast::ExprKind::Unary { op: UnOp::Ref, operand } = &ast.expr(inner).kind else { return None };
        let to = match *self.types().held(want) {
            TyKind::Pointer { to, .. } => to,
            // The address of an array literal, where a slice is wanted, is
            // a slice of as many elements as are written
            TyKind::Slice { of, .. } => {
                let written = self.addressed(*operand);
                if !matches!(ast.expr(written).kind, ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. })
                    || written != self.ungrouped(*operand)
                {
                    return None;
                }
                let span = ast.expr(e).span;
                // A literal is constant: said before what is wrong with its parts
                let writes = self.types().writable(want);
                if writes {
                    self.needs_mut(*operand, want, prefix);
                }
                let value = self.laid_elements(*operand, of, want, prefix);
                if value.is_error() || writes {
                    return Some(Expr::unknown(&[value], span));
                }
                // (written with `&`, it may compute parts of its own, in a
                // literal laid out as well)
                let cell = self.cell(value, false, span);
                if self.placing > 0 || (self.agreeing > 0 && !self.in_data) {
                    self.waits(&cell);
                }
                return Some(cell);
            }
            _ => return None,
        };
        // (a string is its own address, unless the cell holds its address
        // or its slice)
        let string = matches!(ast.expr(self.addressed(*operand)).kind, ast::ExprKind::Str(_));
        if !self.literal_form(*operand) || (string && !self.types().takes_pointer(to)) {
            return None;
        }
        let span = ast.expr(e).span;
        // A literal is constant: said before what is wrong with its parts
        let writes = self.types().writable(want);
        if writes {
            self.needs_mut(*operand, want, prefix);
        }
        let value = self.reference_shown(*operand, span, Some(to), Shown { shown: Some(want), prefix });
        if writes {
            return Some(Expr::error(span));
        }
        Some(value)
    }

    /// Whether `&` before an expression lays it out: a literal, a number
    /// that operators make of numbers written out, a comptime number
    /// parameter, or a type that is called.
    pub(super) fn literal_form(&self, operand: ExprId) -> bool {
        let e = self.addressed(operand);
        match &self.ast.expr(e).kind {
            ast::ExprKind::Int { .. }
            | ast::ExprKind::Float(_)
            | ast::ExprKind::Codepoint(_)
            | ast::ExprKind::Bool(_)
            | ast::ExprKind::Str(_)
            | ast::ExprKind::Unit
            | ast::ExprKind::Tuple(_)
            | ast::ExprKind::Array(_)
            | ast::ExprKind::Repeat { .. } => true,
            ast::ExprKind::Call { callee, .. } => self.makes_a_struct(*callee),
            ast::ExprKind::Ident(_) if self.standing(e) != e => self.literal_form(self.standing(e)),
            ast::ExprKind::Ident(name) if self.names_number(name) => true,
            _ => self.literal_number(e),
        }
    }

    /// A number written out, or one that operators make of numbers written
    /// out: `5`, `-(2 * 3)`, `1 << 40`.
    fn literal_number(&self, e: ExprId) -> bool {
        use ast::BinOp::*;
        match &self.ast.expr(self.standing(e)).kind {
            ast::ExprKind::Int { .. } | ast::ExprKind::Float(_) | ast::ExprKind::Codepoint(_) => true,
            ast::ExprKind::Unary { op: UnOp::Neg | UnOp::Complement, operand } => self.literal_number(*operand),
            ast::ExprKind::Binary { op: Add | Sub | Mul | Div | Rem | Shl | Shr | Rotl | Rotr | BitAnd | BitOr | BitXor, lhs, rhs } => {
                self.literal_number(*lhs) && self.literal_number(*rhs)
            }
            _ => false,
        }
    }

    /// `p + n`, `p - n`: a many-pointer moved by elements.
    fn pointer_arithmetic(&mut self, op: ast::BinOp, a: Expr, b: Expr, span: Span) -> Expr {
        // (as it is written: `+=` where it assigns)
        let (left, right) = (self.show_ty(&a.ty), self.show_ty(&b.ty));
        let (text, left) = match self.compounding {
            Some(ty) => (format!("{}=", op.text()), self.show(ty)),
            None => (op.text().to_string(), left),
        };
        let comparison = op.is_comparison();
        let optional = |ty: &Ty| matches!(ty, Ty::Is(ty) if self.types().present(*ty).is_some());
        if comparison && (optional(&a.ty) || optional(&b.ty)) {
            return self.optionals_compared(op, a, b, span);
        }
        if comparison {
            // A pointer compares with a pointer of its own type alone, by
            // its address: `==` and `!=` for any, and the order of the
            // addresses for a many-pointer. A slice compares for equality
            // only, with a slice of its type (reference 4.4).
            let types = self.types();
            let side = |ty: &Ty| match ty {
                Ty::Is(ty) if types.is_address(*ty) => Some((*ty, false)),
                Ty::Is(ty) if types.is_pointer(*ty) => Some((*ty, true)),
                _ => None,
            };
            let (x, y) = (side(&a.ty), side(&b.ty));
            let no = format!("'{text}' cannot be applied to {left} and {right}");
            let equality = matches!(op, ast::BinOp::Eq | ast::BinOp::Ne);
            let slice = |side: Option<(TyId, bool)>| side.is_some_and(|(_, slice)| slice);
            let many = |side: Option<(TyId, bool)>| side.is_some_and(|(ty, _)| matches!(types.kind(ty), TyKind::Many { .. }));
            let same = match (x, y) {
                (Some((x, _)), Some((y, _))) => types.same(types.unwritable(x), types.unwritable(y)),
                _ => false,
            };
            let message = if slice(x) || slice(y) {
                if !equality {
                    Some(format!("{no}: a slice compares with == and != only"))
                } else if x.is_some() && y.is_some() && slice(x) != slice(y) {
                    Some(format!("{no}: a pointer is no slice: compare p[..] {text} s"))
                } else if same {
                    None
                } else {
                    Some(no)
                }
            } else if x.is_none() || y.is_none() {
                Some(format!("{no}: a pointer compares with a pointer of its type: compare addresses as numbers, (p as u32) {text} n"))
            } else if !equality && !(many(x) && many(y)) {
                Some(format!("{no}: only a many-pointer ([*]T) is ordered: compare addresses as numbers, (p as u32) {text} (q as u32)"))
            } else if same {
                return Expr { kind: ExprKind::Compare(op, Box::new(a), Box::new(b)), ty: is(TyId::BOOL), span };
            } else {
                Some(format!("{no}: pointers of two types compare as numbers, (p as u32) {text} (q as u32)"))
            };
            match message {
                Some(message) => self.error(span.start, message),
                None => return Expr { kind: ExprKind::Compare(op, Box::new(a), Box::new(b)), ty: is(TyId::BOOL), span },
            }
            return Expr::error(span);
        }
        // One that may be none would be moved to an address all the same.
        // What else is told of it is an operand that no pointer moves by
        if optional(&a.ty) || optional(&b.ty) {
            let types = self.types();
            let word = |ty: &Ty| match ty {
                Ty::Lit(set) => set.is_int(),
                Ty::Is(ty) => types.is_address(types.there(*ty)) || types.int(*ty).is_some_and(|(bits, _)| bits <= 32),
            };
            let refused = !word(&a.ty) || !word(&b.ty);
            let what = format!("use '{text}' on");
            self.resolved_first(a, span.start, &what);
            self.resolved_first(b, span.start, &what);
            if refused {
                self.error(span.start, format!("'{text}' cannot be applied to {left} and {right}"));
            }
            return Expr::error(span);
        }
        let a_ty = match a.ty {
            Ty::Is(ty) => ty,
            Ty::Lit(_) => TyId::ERROR,
        };
        if let (TyKind::Many { to, .. }, ast::BinOp::Add | ast::BinOp::Sub) = (self.types().kind(a_ty).clone(), op) {
            let integer = match &b.ty {
                Ty::Lit(set) => set.is_int(),
                Ty::Is(ty) => self.types().int(*ty).is_some_and(|(bits, _)| bits <= 32),
            };
            if integer {
                let b = self.defaulted(b, Taken::Nothing);
                if b.is_error() {
                    return Expr::unknown(&[b], span);
                }
                // It moves by elements, so an element has a size
                if self.types().func_in(to).is_some() {
                    let to = self.show(to);
                    let no = format!("'{text}' cannot be applied to {left} and {right}");
                    self.error(span.start, format!("{no}: a many-pointer to {to}, which has no size, can't be moved"));
                    return Expr::error(span);
                }
                let size = self.types().laid(to) as u32;
                let mut moved = self.moved(a, b, size, Some(op == ast::BinOp::Sub), to, span);
                moved.ty = is(a_ty);
                return moved;
            }
            // (it moves by a number of 32 bits)
            if !matches!(&b.ty, Ty::Is(ty) if self.types().is_address(*ty)) {
                self.error(span.start, format!("'{text}' cannot be applied to {left} and {right}"));
                return Expr::error(span);
            }
        }
        // What else is written with a pointer says why it is refused, in
        // the TypeScript compiler's order (`pointerArithmetic`). The
        // messages name `p`, `q` and `n`, whatever the operands are called.
        let plain = |ty: &Ty| matches!(ty, Ty::Is(ty) if self.types().is_address(*ty));
        let moves = matches!(op, ast::BinOp::Add | ast::BinOp::Sub);
        let why = match (plain(&a.ty), plain(&b.ty)) {
            // (a slice takes no arithmetic)
            (false, false) => Some(String::new()),
            (true, true) if op == ast::BinOp::Sub => {
                Some(": there is no pointer difference: subtract their addresses, (q as u32) - (p as u32)".to_string())
            }
            (true, true) => Some(": a pointer moves by a number of elements".to_string()),
            (false, true) if op == ast::BinOp::Add => Some(": write the pointer first, p + n".to_string()),
            (false, true) => Some(": a pointer moves by + and - alone".to_string()),
            (true, false) if !moves => Some(": a pointer moves by + and - alone".to_string()),
            (true, false) => match *self.types().kind(a_ty) {
                TyKind::Pointer { to, .. } => {
                    let elem = match *self.types().kind(to) {
                        TyKind::Array { elem, .. } => elem,
                        _ => to,
                    };
                    Some(format!(": only a many-pointer moves (cast it, as [*]{})", self.show(elem)))
                }
                TyKind::Terminated { elem } => Some(format!(": only a many-pointer moves (cast it, as [*]{})", self.show(elem))),
                _ => None,
            },
        };
        if let Some(why) = why {
            self.error(span.start, format!("'{text}' cannot be applied to {left} and {right}{why}"));
            return Expr::error(span);
        }
        self.unsupported(span, "this operator on a pointer");
        Expr::error(span)
    }

    // ------------------------------------------------------------------ casts

    /// A cast between an address and a number of its 32 bits, or between
    /// two addresses: the value is the same, and its type another. Any
    /// other cast of an address is the cast of a u32.
    fn pointer_cast(&mut self, value: Expr, to: TyId, how: ast::Conversion, span: Span) -> Result<Expr, Expr> {
        let from = value.ty();
        let types = self.types();
        let word = |ty: TyId| types.int(ty).is_some_and(|(bits, _)| bits == 32) && types.bound(ty).is_none();
        let plain = matches!(how, ast::Conversion::As | ast::Conversion::To);
        let same = plain && ((types.is_address(from) && (types.is_address(to) || word(to))) || (word(from) && types.is_address(to)));
        if !same {
            return Err(value);
        }
        // (the number an address is, is computed where the program runs)
        if !types.is_address(to) {
            return Ok(Expr { kind: ExprKind::Convert(super::hir::Conversion::Widen, Box::new(value)), ty: is(to), span });
        }
        let number = !types.is_address(from);
        let at = self.cast_at(&value);
        self.seen_as(&value);
        let mut value = value;
        value.ty = is(to);
        value.span = span;
        Ok(if number { self.promised(value, from, None, at) } else { value })
    }

    /// The address of a literal is cast, or viewed: what is there is read
    /// as another type from here on, and stays laid out as it is.
    pub(super) fn seen_as(&mut self, address: &Expr) {
        address.each(&mut |e| {
            if let ExprKind::Data(id) | ExprKind::Cell { data: id, .. } = &e.kind {
                self.program.data[id.0 as usize].viewed = true;
            }
        });
    }

    /// The value of a place that takes its type from it: of the plain
    /// type, as a range is a fact about a value and other values will be
    /// written to the place (reference, Ranged Integers). A named struct
    /// is a type that was written, and keeps its ranges.
    pub fn unranged(&mut self, mut value: Expr) -> Expr {
        if let Ty::Is(ty) = value.ty {
            let plain = self.types().base(ty);
            // (the one with the ranges is kept for an error to name)
            self.laid_ranged = (plain != ty).then_some(ty);
            value.ty = is(plain);
        }
        value
    }

    /// Where the `as` or `to` of a cast is written: after its operand and
    /// what closes it.
    pub fn cast_at(&self, operand: &Expr) -> u32 {
        let after = operand.span.end as usize;
        let rest = self.source.as_bytes().get(after..).unwrap_or_default();
        (after + rest.iter().take_while(|b| b.is_ascii_whitespace() || **b == b')').count()) as u32
    }

    /// The value of a cast that says of it what no code of the program
    /// checks: that a number made a plain pointer is not 0 (`below` is
    /// none), or that it is below a bound. A test build checks it where it
    /// runs, and its typed tree alone marks it; a constant is checked here.
    /// An address that is worked out from data is a constant too: what lays
    /// the data out sees whether it is 0 (`Promise`), in every build.
    /// `from`: the type of the number.
    pub fn promised(&mut self, value: Expr, from: TyId, below: Option<u64>, at: u32) -> Expr {
        if value.known().is_some() {
            return value;
        }
        if let Some(number) = below.is_none().then(|| self.worked(&value)).flatten() {
            // (a byte of data is not at 0)
            let within = |id: DataId, more: u32| (more as u64) < self.program.data[id.0 as usize].bytes.size();
            if matches!(number, Worked::Address(id, more) if within(id, more)) {
                return value;
            }
            let span = value.span;
            let text = self.source[span.start as usize..at as usize].trim_end();
            let name = if text.len() <= 40 && !text.contains('\n') { text.to_string() } else { self.show(from) };
            let promise = Promise { written: format!("{name} to {}", self.show(value.ty())), number, claim: Claim::NotZero, span };
            if let Worked::Number(number) = &promise.number {
                if let Some(refused) = promise.refused(number) {
                    self.error(refused.span.start, refused.message);
                    return Expr::error(span);
                }
            } else {
                self.look_later(promise);
            }
            return value;
        }
        if !self.tests {
            return value;
        }
        let (ty, span) = (value.ty.clone(), value.span);
        let claim = below.map_or(Claim::NotZero, Claim::Below);
        Expr { kind: ExprKind::Promised { value: Box::new(value), claim, at }, ty, span }
    }

    /// What to write in place of the address 0, where a plain pointer is
    /// wanted.
    pub fn null_hint(&self, to: TyId) -> String {
        let shown = self.show(to);
        let many = if matches!(self.types().kind(to), TyKind::Many { .. }) { " (an empty slice is &[])" } else { "" };
        format!("a plain pointer is never 0: use ?{shown} with none, or a real address such as a data cell{many}")
    }

    // ----------------------------------------------------------------- stores

    /// An assignment to a place in memory: `p.x = v`, `p[i] += 1`. None
    /// where the left side is no place in memory, and nothing is said.
    pub fn memory_target(&mut self, target: ExprId) -> Option<Expr> {
        // (a name alone is a variable, an address it holds too)
        let named = matches!(self.ast.expr(self.ungrouped(target)).kind, ast::ExprKind::Ident(_));
        if named || !self.reaches_memory(target) {
            return None;
        }
        if let Some(refused) = self.view_assigned(target) {
            return Some(refused);
        }
        // (an element written, or a part of one, is refused another way
        // than one read: the last index on the way to what is written)
        let mut on_the_way = target;
        let mut element = None;
        loop {
            match &self.ast.expr(on_the_way).kind {
                ast::ExprKind::Paren(inner) => on_the_way = *inner,
                ast::ExprKind::Field { expr, .. } | ast::ExprKind::TupleIndex { expr, .. } => {
                    if self.part_type(*expr).is_some_and(|ty| self.types().is_address(self.types().there(ty))) {
                        break;
                    }
                    on_the_way = *expr;
                }
                ast::ExprKind::Index { expr, index } => {
                    self.writing.push(*index);
                    element = Some((*expr, *index));
                    break;
                }
                _ => break,
            }
        }
        let place = self.infer(target);
        self.writing.clear();
        if place.is_error() || place.refused() {
            // (a part that a read-only pointer's target has not would be
            // written through the pointer all the same, and so would an
            // element at an index that is refused, which is of its type)
            self.refused_target = Some(place.ty()).filter(|&ty| !ty.is_error());
            if let Some(through) = self.written_through(target).filter(|&ty| self.types().takes_pointer(ty) && !self.types().writable(ty)) {
                self.constant_through(Some(through), place.span.start);
            }
            return Some(Expr::error(place.span));
        }
        // The length of a fixed array is a constant of its type, and its
        // address is where it lies: neither is stored, so neither is a
        // place (a slice's are its two parts, which are)
        if let ast::ExprKind::Field { expr: of, name } = &self.ast.expr(self.ungrouped(target)).kind {
            let of = self.notes.seen(*of).map(|seen| seen.ty);
            let held = of.map(|of| match *self.types().held(of) {
                TyKind::Pointer { to, .. } => to,
                _ => of,
            });
            let (fixed, many) = match held.map(|held| self.types().held(held)) {
                Some(TyKind::Array { .. }) => (true, false),
                Some(TyKind::Many { .. } | TyKind::Terminated { .. }) => (false, true),
                _ => (false, false),
            };
            let said = match (name.text.as_str(), of) {
                ("len", Some(of)) if fixed => {
                    Some(format!("cannot assign to .len: the length of {} is a constant of its type", self.show(of)))
                }
                ("ptr", Some(of)) if fixed || many => {
                    Some(format!("cannot assign to .ptr: the address of {} is where it lies, and is not stored", self.show(of)))
                }
                _ => None,
            };
            if let Some(said) = said {
                let span = self.ast.expr(target).span;
                self.error(span.start, said);
                return Some(Expr::error(span));
            }
        }
        // (said already: the value is still held to the type of the place)
        if place.refused() {
            return Some(place);
        }
        if !matches!(place.kind, ExprKind::At { .. }) {
            let of = match &self.ast.expr(self.ungrouped(target)).kind {
                ast::ExprKind::Field { expr, .. } | ast::ExprKind::TupleIndex { expr, .. } => Some(self.ungrouped(*expr)),
                _ => None,
            };
            if of.is_some_and(|of| matches!(self.ast.expr(of).kind, ast::ExprKind::Range { .. })) {
                self.error(place.span.start, PART_OF_RANGE);
            } else {
                self.unsupported(place.span, "an assignment to this place");
            }
            return Some(Expr::error(place.span));
        }
        if !self.place_writable(&place) {
            // (an element that no constant picks of a fixed array is reached
            // through the array's address)
            let picked = element.is_some_and(|(of, index)| {
                let constant = self.notes.seen(index).is_some_and(|seen| seen.literal || seen.typed);
                !constant && self.seen_type(of).is_some_and(|of| self.types().is_array(of))
            });
            let through = if picked { None } else { self.written_through(target) };
            self.constant_through(through, place.span.start);
            // (the value is still checked against what the place holds)
            self.refused_target = Some(place.ty());
            return Some(Expr::error(place.span));
        }
        Some(place)
    }

    /// A write through an address or a slice that writes nothing.
    fn constant_through(&mut self, through: Option<TyId>, at: u32) {
        let through = match through.map(|ty| self.types().held(ty)) {
            Some(TyKind::Slice { .. }) => "slice — use []mut",
            _ => "pointer — use *mut",
        };
        self.error(at, format!("cannot write through const {through} for mutable access"));
    }

    /// The address a target is written through, by the types its parts
    /// were seen to have: the pointer a part named is a part of what lies
    /// at, the pointer or the slice that is indexed, the pointer followed.
    /// A target that is refused is written through it all the same.
    fn written_through(&mut self, target: ExprId) -> Option<TyId> {
        let ast = self.ast;
        let mut at = target;
        loop {
            match &ast.expr(at).kind {
                ast::ExprKind::Paren(inner) => at = *inner,
                ast::ExprKind::Deref(of) => return self.seen_type(*of),
                // (an element of a fixed array is a part of what holds the array)
                ast::ExprKind::Index { expr, .. } => match self.seen_type(*expr) {
                    Some(ty) if matches!(self.types().kind(ty), TyKind::Array { .. }) => at = *expr,
                    through => return through,
                },
                ast::ExprKind::Field { expr, .. } | ast::ExprKind::TupleIndex { expr, .. } => match self.seen_type(*expr) {
                    Some(ty) if self.types().is_address(self.types().there(ty)) => return Some(ty),
                    _ => at = *expr,
                },
                _ => return None,
            }
        }
    }

    /// The type an expression was seen to have, or the one its form says.
    pub(super) fn seen_type(&mut self, e: ExprId) -> Option<TyId> {
        match self.notes.seen(e) {
            Some(seen) => Some(seen.ty),
            None => self.part_type(e),
        }
    }

    /// Whether what an assignment's left side names lies in memory, as far
    /// as its form says: it goes through a pointer on its way.
    fn reaches_memory(&mut self, target: ExprId) -> bool {
        let ast = self.ast;
        match &ast.expr(target).kind {
            ast::ExprKind::Paren(inner) => self.reaches_memory(*inner),
            // (a range is of what lies in memory, and so is a view)
            ast::ExprKind::Deref(_) | ast::ExprKind::Range { .. } | ast::ExprKind::Pun { .. } => true,
            ast::ExprKind::Ident(name) => self.name_is_pointer(name),
            // (the address and the length of a slice in registers are two of them)
            ast::ExprKind::Field { expr, name }
                if matches!(name.text.as_str(), "ptr" | "len")
                    && self.part_type(*expr).is_some_and(|ty| matches!(self.types().held(ty), TyKind::Slice { .. })) =>
            {
                false
            }
            ast::ExprKind::Field { expr, .. } | ast::ExprKind::TupleIndex { expr, .. } | ast::ExprKind::Index { expr, .. } => {
                self.reaches_memory(*expr) || self.part_is_pointer(*expr)
            }
            _ => false,
        }
    }

    /// Whether a name is a variable that holds an address.
    fn name_is_pointer(&mut self, name: &ast::Name) -> bool {
        if matches!(self.symbol_named(name), Some(Symbol::Data(_))) {
            return true;
        }
        self.type_of_name(name).is_some_and(|ty| self.types().takes_pointer(ty))
    }

    /// Whether a part of a variable, `a.b.c`, is an address held there.
    fn part_is_pointer(&mut self, e: ExprId) -> bool {
        let Some(ty) = self.part_type(e) else { return false };
        self.types().takes_pointer(ty)
    }

    fn part_type(&mut self, e: ExprId) -> Option<TyId> {
        let ast = self.ast;
        match &ast.expr(e).kind {
            ast::ExprKind::Paren(inner) => self.part_type(*inner),
            ast::ExprKind::Ident(name) => self.type_of_name(name),
            ast::ExprKind::Pun { expr, prim } => {
                let (of, to) = (self.part_type(*expr)?, Types::primitive(&prim.text)?);
                self.view_type(of, to)
            }
            ast::ExprKind::Field { expr, name } => {
                let of = self.part_type(*expr)?;
                // (a slice's address is where its elements are)
                if let (TyKind::Slice { mutable, of }, "ptr") = (self.types().held(of), name.text.as_str()) {
                    return self.types().many_of(*mutable, *of);
                }
                let index = self.types().field_named(of, &name.text)?;
                Some(self.types().fields(of)?[index].ty)
            }
            ast::ExprKind::TupleIndex { expr, index } => {
                let of = self.part_type(*expr)?;
                let index = index.text.parse::<usize>().ok()?;
                self.types().fields(of)?.get(index).map(|f| f.ty)
            }
            ast::ExprKind::Index { expr, .. } => {
                let of = self.part_type(*expr)?;
                match *self.types().kind(of) {
                    TyKind::Array { elem, .. } => Some(elem),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// What a string that meets a number is told: how the character it looks
/// like is written, or its byte as a number.
pub(super) fn not_a_character(bytes: &[u8]) -> String {
    let one = std::str::from_utf8(bytes).ok().and_then(|text| {
        let mut chars = text.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => Some(c),
            _ => None,
        }
    });
    match one {
        Some(c) => {
            let spelled = spell_codepoint(c as u32, '\'');
            format!("a string is bytes in memory, not a character: a character is written in single quotes ({spelled})")
        }
        None if bytes.len() == 1 => format!("a string is bytes in memory, not a character; write its byte as a number ({})", bytes[0]),
        None => "a string is bytes in memory, not a character".to_string(),
    }
}

/// A codepoint as a literal writes it, between the quotes given and
/// escaped where it has to be.
pub(super) fn spell_codepoint(codepoint: u32, quote: char) -> String {
    let mut out = String::from(quote);
    match char::from_u32(codepoint) {
        Some(c) if c == quote || c == '\\' => {
            out.push('\\');
            out.push(c);
        }
        Some('\n') => out.push_str("\\n"),
        Some('\t') => out.push_str("\\t"),
        Some('\r') => out.push_str("\\r"),
        Some(c) if (c as u32) < 0x20 || c as u32 == 0x7f => out.push_str(&format!("\\x{:02x}", c as u32)),
        Some(c) => out.push(c),
        None => {}
    }
    out.push(quote);
    out
}
