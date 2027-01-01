//! Expressions: inferred from the operands up (reference 3.3).
//!
//! `infer` gives an expression its type, which is concrete or a literal
//! type: the exact values it may be. Three rules decide the rest, each in
//! one place:
//!
//! 1. A literal type takes the concrete type it meets, of its own kind, and
//!    every value has to fit (`settle`).
//! 2. Concrete operands, and the members of a set, must agree: one type
//!    takes the others by widening (`agree_set`, `arithmetic`).
//! 3. A destination receives the value and can widen it (`coerce`).
//!
//! An operation on constants alone is computed exactly and has to fit its
//! type (`fold`).

use num_bigint::BigInt;
use num_traits::{FromPrimitive, One, Signed, ToPrimitive, Zero};

use super::amount::{Ends, FloatStep, Side, Step};
use super::check::{Assigned, Checker, Symbol, Take};
use super::consts::{self, Const, Float, LitSet, Refused, MAX_VALUES};
use super::count::{Answer, Count};
use super::generics::Receiver;
use super::hir::{self, Arrives, Builtin, Claim, Conversion, Expr, ExprKind, Place, Stmt, Ty};
use super::types::{Class, TyId, TyKind, Types};
use super::values::Set;
use super::worked::{Promise, Worked};
use crate::span::Span;
use crate::syntax::ast::{self, BinOp, ExprId, UnOp};
use crate::syntax::parser::is_primitive;

fn is(ty: TyId) -> Ty {
    Ty::Is(ty)
}

/// What takes a literal that gets its default type, for the message of one
/// that does not fit an `i32`: it says which type to write.
#[derive(Clone, Copy)]
pub enum Taken {
    /// Nothing that a written type would change
    Nothing,
    /// A place that takes any type: a `let` or a global with no type
    Any,
    /// A place of 32 bits: a loop's count
    Bits32,
    /// A cast, of the literal itself (`direct`) or of what it is part of
    Cast { how: ast::Conversion, to: TyId, direct: bool },
}

impl<'a> Checker<'a> {
    /// Whether a value is a `bool` to test: a brand of `bool` is none.
    pub(super) fn is_bool(&self, ty: &Ty) -> bool {
        matches!(ty, Ty::Is(ty) if self.types().is_bool(*ty) && self.types().brand(*ty).is_none())
    }

    // ---------------------------------------------------------------- the rules

    /// Rule 3: an expression given to a place of a type. `prefix` says which
    /// place, where the message needs it (`argument 1: `).
    pub fn check_to(&mut self, e: ExprId, want: TyId, prefix: &str) -> Expr {
        self.check_given(e, want, prefix).0
    }

    /// The same, with the type the value had before it was given to its
    /// place, where it had one: the range in it is what a `let` with a
    /// type written, or a field, holds.
    pub(super) fn check_given(&mut self, e: ExprId, want: TyId, prefix: &str) -> (Expr, Option<TyId>) {
        let began = self.said_so_far();
        self.refused_there(want);
        let value = match self.read_for(e, want, prefix) {
            Ok(value) => value,
            Err(given) => {
                self.reason_given(e, &given, began);
                return (given, None);
            }
        };
        let had = match value.ty {
            Ty::Is(ty) => Some(ty),
            Ty::Lit(_) => None,
        };
        let value = self.meet_place(e, value, want, prefix);
        self.reason_given(e, &value, began);
        let had = had.filter(|_| !value.is_error());
        (value, had)
    }

    /// The value of an expression that is for a place of a type, which it
    /// is yet to meet (`meet_place`). `Err`: a literal that met it already.
    pub(super) fn read_for(&mut self, e: ExprId, want: TyId, prefix: &str) -> Result<Expr, Expr> {
        if let Some(cell) = self.cell_outside(e, Some((want, prefix))) {
            return Err(cell);
        }
        if let Some(value) = self.laid_or_refused(e, want, prefix) {
            return Err(value);
        }
        // (a struct type written gives the literals of a set their layout,
        // and the type of an address the branches of an `if` theirs)
        let layout = (self.is_compound(want) || self.types().takes_pointer(want)).then_some(want);
        let given_as = std::mem::replace(&mut self.given_as, prefix.to_string());
        let float = self.types().is_float(want).then_some(want);
        let float_to = std::mem::replace(&mut self.float_to, float);
        let value = self.infer_with(e, layout);
        self.given_as = given_as;
        self.float_to = float_to;
        Ok(value)
    }

    /// The value that was read for a place meets its type.
    pub(super) fn meet_place(&mut self, e: ExprId, value: Expr, want: TyId, prefix: &str) -> Expr {
        // (a literal refused is written out again with how to lay it out)
        let around = self.coerced.replace(e);
        let value = self.coerce(value, want, prefix);
        self.coerced = around;
        value
    }

    /// A struct's literal where its address is wanted: the error says how
    /// to lay it out, or which cell to declare (`written`: the literal,
    /// where it is what was given).
    #[allow(clippy::too_many_arguments)]
    fn laid_nowhere(
        &mut self,
        written: Option<ExprId>,
        text: &str,
        have: TyId,
        want: TyId,
        mutable: bool,
        prefix: &str,
        span: Span,
    ) -> Expr {
        let how = if mutable && !self.in_data {
            match written.and_then(|literal| self.declared_cell(literal, text, Some(want))) {
                Some(cell) => format!("a writable cell is declared, `{cell}`, and used by its name"),
                None => "a writable cell is a `data` cell the values are stored into, used by its name".to_string(),
            }
        } else {
            format!("write `{}{text}` to lay it out in memory", if mutable { "mut " } else { "&" })
        };
        let (from, to) = (self.show(have), self.show(want));
        self.error(span.start, format!("{prefix}cannot assign {from} to {to}: {how}"));
        Expr::error(span)
    }

    /// A literal given to a place that takes none such, which is refused,
    /// or one that is laid out for its place. None for anything else.
    fn laid_or_refused(&mut self, e: ExprId, want: TyId, prefix: &str) -> Option<Expr> {
        // (a `none` has no type of its own: it takes the place's)
        if let Some(at) = self.written_none(e) {
            return Some(self.none_to(at, self.ast.expr(e).span, want, prefix));
        }
        // A string's bytes are no bools: a bool is 0 or 1
        if let Some(refused) = self.string_as_values(e, want, prefix) {
            return Some(refused);
        }
        // A string is bytes in memory: no character, and no number
        if let Some(refused) = self.string_as_number(e, want, prefix) {
            return Some(refused);
        }
        // A single-quoted literal is a codepoint: no string, and no address
        if let Some(refused) = self.codepoint_as_address(e, want, prefix) {
            return Some(refused);
        }
        // A brand is made of typed values with `as`
        if let Some(refused) = self.typed_literal_given(e, want, prefix) {
            return Some(refused);
        }
        // A literal laid out for a pointer is of the type it points to
        if let Some(value) = self.reference_to(e, want, prefix) {
            return Some(self.coerce(value, want, prefix));
        }
        // An array literal where an address or a slice is wanted is laid
        // out with the literal it is in, and nowhere else: `&` says so. In
        // a `data`, a part written `mut` for a pointer is a cell.
        self.literal_to(e, want, prefix)
    }

    /// The value of an argument that was read before its type was found
    /// (`generics`) meets it.
    pub(super) fn meet_found(&mut self, e: ExprId, value: Expr, want: TyId, prefix: &str) -> Expr {
        let refused = self
            .string_as_values(e, want, prefix)
            .or_else(|| self.string_as_number(e, want, prefix))
            .or_else(|| self.codepoint_as_address(e, want, prefix));
        if let Some(met) = refused.or_else(|| self.literal_to(e, want, prefix)) {
            return met;
        }
        self.meet_read(e, value, want, prefix)
    }

    /// A value that was read with no type given, as an argument of a generic
    /// and a receiver are, meets its parameter's.
    fn meet_read(&mut self, e: ExprId, value: Expr, want: TyId, prefix: &str) -> Expr {
        // (each branch of an `if` that is an address is held to it)
        let branches = matches!(value.kind, ExprKind::If { .. }) && self.types().takes_pointer(want);
        match branches {
            true => self.branches_to(value, want, prefix),
            false => self.meet_place(e, value, want, prefix),
        }
    }

    /// The empty slice: no elements, at the first address its elements
    /// could be at.
    pub fn empty_slice(&mut self, want: TyId, span: Span) -> Expr {
        let TyKind::Slice { mutable, of } = *self.types().held(want) else { return Expr::error(span) };
        let many = self.program.types.many(mutable, of);
        let align = self.types().align(of).max(1);
        let start = BigInt::from(crate::data::DATA_START.div_ceil(align) * align);
        let ptr = Expr { kind: ExprKind::Const(Const::Int(start)), ty: is(many), span };
        self.slice_of(ptr, Count::from(0u32), want, span)
    }

    /// A string of one character, or of one byte, given to an integer: it
    /// is bytes in memory, and the message says how the character it
    /// looks like is written.
    pub(super) fn string_as_number(&mut self, e: ExprId, want: TyId, prefix: &str) -> Option<Expr> {
        self.types().int(want)?;
        let bytes = self.string_bytes(e)?;
        let one = std::str::from_utf8(bytes).is_ok_and(|text| text.chars().count() == 1);
        if bytes.len() != 1 && !one {
            return None;
        }
        let span = self.ast.expr(e).span;
        let value = self.infer(e);
        let (have, to, told) = (self.show_ty(&value.ty), self.show(want), super::memory::not_a_character(bytes));
        self.literal_mistake(span.start, format!("{prefix}cannot assign {have} to {to} — {told}"));
        Some(Expr { kind: ExprKind::Error, ty: is(want), span })
    }

    /// A single-quoted literal given where an address or a slice is
    /// wanted: it is a codepoint, and the error says how a string is
    /// written.
    pub(super) fn codepoint_as_address(&mut self, e: ExprId, want: TyId, prefix: &str) -> Option<Expr> {
        let ast = self.ast;
        if !self.types().takes_pointer(want) {
            return None;
        }
        let mut inner = self.ungrouped(e);
        while let ast::ExprKind::Annotation { expr, .. } = &ast.expr(inner).kind {
            inner = self.ungrouped(*expr);
        }
        let ast::ExprKind::Codepoint(codepoint) = &ast.expr(inner).kind else { return None };
        let spelled = |quote: char| super::memory::spell_codepoint(*codepoint, quote);
        let span = ast.expr(e).span;
        let (single, double, to) = (spelled('\''), spelled('"'), self.show(want));
        self.literal_mistake(
            ungrouped(self.source, span),
            format!("{prefix}cannot assign {single} to {to} — a single-quoted literal is a codepoint, not a string: a string is written with double quotes ({double})"),
        );
        Some(Expr::error(span))
    }

    /// A string given where its bytes would be bools or enums, or lie among
    /// them: a byte is any byte, and a bool is 0 or 1 and an enum's tag
    /// names a variant. Refused, once for the string.
    pub(super) fn string_as_values(&mut self, e: ExprId, want: TyId, prefix: &str) -> Option<Expr> {
        let around = self.string_prefix.clone();
        let prefix = if prefix.is_empty() { around.as_str() } else { prefix };
        // (one that has its type written on it is refused as of that type)
        let written = self.untyped_string(e)?;
        let bytes = match *self.types().held(want) {
            TyKind::Slice { of, .. } | TyKind::Many { to: of, .. } => of,
            TyKind::Pointer { to, .. } if matches!(self.types().kind(to), TyKind::Array { .. }) => to,
            TyKind::Array { .. } | TyKind::Bool if self.laid_in.is_some() => want,
            _ => return None,
        };
        let why = self.string_as_values_text(bytes)?;
        let span = self.ast.expr(e).span;
        self.error(ungrouped(self.source, span), format!("{prefix}{why}"));
        self.string_size(written.len(), want, span, prefix);
        Some(Expr::error(span))
    }

    /// What is said of a string whose bytes would be bools or enums of a
    /// type, or lie among them. None for a type that has neither.
    pub(super) fn string_as_values_text(&self, ty: TyId) -> Option<String> {
        if self.types().holds_bool(ty) {
            return Some(string_as_bools_text());
        }
        let of = self.types().enum_in(ty)?;
        let variants = self.types().variants(of).unwrap_or_default().iter().take(2);
        let written: Vec<String> =
            variants.map(|v| if v.payload.is_some() { format!("{}(...)", v.name) } else { v.name.clone() }).collect();
        Some(format!(
            "cannot use a string literal as {} values — an enum's tag names a variant, and a string's bytes are any byte; write the variants as an array literal ([{}])",
            self.show(of),
            written.join(", ")
        ))
    }

    /// The float a float literal that meets an integer proposes to cast
    /// the integer to: the one the value is given to, else `f64`.
    fn float_shown(&self) -> String {
        self.show(self.float_to.unwrap_or(TyId::F64))
    }

    /// Rule 3: a value meets the type of the place it is given to.
    pub fn coerce(&mut self, mut value: Expr, want: TyId, prefix: &str) -> Expr {
        // (what is made of a value whose type the numbers of a generic
        // decide has the type that is wanted, and is any there)
        if value.unsure() && !want.is_error() && !self.types().literal(want) {
            return self.any_value(want, value.span);
        }
        if value.is_error() || want.is_error() || matches!(value.kind, ExprKind::AtFloat) {
            return Expr::unknown_if(value.unsure() || want == TyId::UNSURE, value.span);
        }
        let span = value.span;
        // (a literal that meets a literal type is still one, and so is the
        // address of one)
        match self.types().written(want) {
            TyKind::Lit(_) => return value,
            TyKind::Unlaid(_) => return self.still_open(value, want),
            _ => {}
        }
        // (a `none` beside other values takes what they agree on, and what
        // those meet where they are of no type yet)
        let open = |ty: TyId| matches!(value.kind, ExprKind::None) && self.types().present(want).is_some() && self.holds_none(ty);
        if matches!(value.ty, Ty::Is(ty) if ty == TyId::NONE || open(ty)) {
            return self.nones_to(value, want, prefix);
        }
        // (there is one `()`, whatever brand its place is of)
        if value.ty == is(TyId::UNIT) && self.types().is_unit(want) {
            return Expr { ty: is(want), ..value };
        }
        // What an optional takes is what it is of, or another optional
        let there = self.types().there(want);
        // (a string in an element of an array laid out waits for the array,
        // and the type it has by itself is no place)
        if let (ExprKind::Data(id), 0) = (&value.kind, self.placing) {
            if !(self.no_place && value.ty == is(want)) {
                self.string_met(*id);
            }
        }
        if !self.notes.body.own_types.is_empty() {
            value = self.as_it_was(value, want);
        }
        // The empty literal, given for a slice, is the empty slice
        if let (TyKind::Slice { .. }, ExprKind::Tuple { parts, literal: Some(_), .. }) = (self.types().kind(there), &value.kind) {
            let empty = match value.ty {
                Ty::Is(have) => {
                    matches!(self.types().kind(have), TyKind::Array { len, .. } if len.any().no()) && self.types().literal(have)
                }
                Ty::Lit(_) => false,
            };
            if parts.is_empty() && empty {
                return self.empty_slice(want, span);
            }
        }
        match value.ty.clone() {
            Ty::Lit(set) => {
                // A number is no address, and no none
                if there != want && set.is_int() {
                    return self.number_as_optional(&set, span, want, prefix);
                }
                if self.types().is_address(want) && set.is_int() {
                    // (each value of an `if` is told where it is)
                    if let ExprKind::If { branches, otherwise, .. } = value.kind {
                        let blocks = branches.into_iter().map(|(_, block)| block).chain(otherwise);
                        for value in blocks.filter_map(|block| block.value) {
                            self.coerce(*value, want, prefix);
                        }
                        return Expr::error(span);
                    }
                    let (shown, to) = (set.show(), self.show(want));
                    // (the number as it is written, parentheses aside,
                    // and in parentheses where it is more than a literal)
                    let inner = ungrouped_span(self.source, span);
                    let (at, written) = (inner.start, inner.text(self.source));
                    let written = if self.written_literal_at(span) { written.to_string() } else { format!("({written})") };
                    let refused = format!("{prefix}cannot assign {shown} to {to}");
                    if matches!(set.single(), Some(Const::Int(n)) if n == BigInt::from(0)) {
                        if self.global_value.is_some() {
                            self.nulls.push((self.diagnostics.len(), span, want, refused.clone()));
                        }
                        let hint = self.null_hint(want);
                        self.error(at, format!("{refused}: {hint}"));
                    } else {
                        self.error(at, format!("{refused}: an address needs an explicit cast ({written} as {to})"));
                    }
                    return Expr::error(span);
                }
                if let Some((at, message)) = self.literal_problem(&value, &set, want, self.taking) {
                    self.error(at, format!("{prefix}{message}"));
                    return Expr::error(span);
                }
                if !self.settle_as(&mut value, want, false, prefix) {
                    return Expr::error(span);
                }
                self.took += 1;
                value
            }
            Ty::Is(have) => {
                if self.noting_own {
                    self.note_own(&value, have, want);
                }
                // The address of a literal that is not laid out yet: it is,
                // as what is wanted here
                if self.types().is_unlaid(have) {
                    self.took += 1;
                    value = match self.laid_out(value, want, prefix) {
                        Ok(laid) => return laid,
                        Err(value) => value,
                    };
                }
                if have == want {
                    if self.noting_own {
                        self.note_parts(&value);
                    }
                    return value;
                }
                self.took += 1;
                // (no value of it arrives anywhere: each branch leaves)
                if let ExprKind::If { arrives: Arrives::Nothing, .. } = value.kind {
                    value.ty = is(want);
                    return value;
                }
                let have = self.type_read(have, Some(&value));
                value.ty = is(have);
                // A string's bytes fill the integers of another type
                value = match self.string_given(value, want, prefix) {
                    Ok(filled) => return filled,
                    Err(value) => value,
                };
                // A pointer to an array is a slice of its length where one
                // is wanted, and so is a pair of an address and a length
                if matches!(self.types().kind(there), TyKind::Slice { .. }) {
                    value = match self.sliced(value, want) {
                        Ok(slice) => return slice,
                        Err(value) => value,
                    };
                    value = match self.pair_slice(value, want, prefix) {
                        Ok(slice) => return slice,
                        Err(value) => value,
                    };
                }
                // A tuple where a pointer to its struct is wanted is
                // laid out only where the source says so
                if let (ExprKind::Tuple { literal: Some(_), parts, .. }, TyKind::Pointer { mutable, to: pointee }) =
                    (&value.kind, self.types().kind(there).clone())
                {
                    // (an array written out is laid out as no struct)
                    let tuple = matches!(self.types().kind(have), TyKind::Tuple(_));
                    if tuple && self.types().fields(pointee).is_some_and(|fields| fields.len() == parts.len()) {
                        let written = self.coerced.filter(|&written| self.ast.expr(written).span == span);
                        let text = match written {
                            Some(written) => self.written_literal(written),
                            None => span.text(self.source).to_string(),
                        };
                        return self.laid_nowhere(written, &text, have, want, mutable, prefix, span);
                    }
                }
                // (and so is a struct made by its type's name)
                if let (ExprKind::Tuple { literal: None, .. }, TyKind::Pointer { mutable, to: pointee }) =
                    (&value.kind, self.types().kind(there).clone())
                {
                    let text = span.text(self.source);
                    if self.passes(have, pointee) && text.starts_with(|c: char| c.is_ascii_uppercase()) && text.ends_with(')') {
                        let written = self.coerced.filter(|&written| self.ast.expr(written).span == span);
                        return self.laid_nowhere(written, text, have, want, mutable, prefix, span);
                    }
                }
                // (a literal written `mut` that was read with no type given:
                // one that has an address of its own is that value)
                if let Some(&cell) = self.notes.body.written_mut.get(&span).filter(|_| self.types().takes_pointer(want)) {
                    if !self.types().takes_pointer(have) && self.lays_cell(cell, want) {
                        return self.laid_for(cell, want, want, prefix);
                    }
                }
                value = match self.laid_with(value, want, prefix) {
                    Ok(laid) => return laid,
                    Err(value) => value,
                };
                if self.is_compound(have) || self.is_compound(want) {
                    return self.coerce_compound(value, have, want, prefix);
                }
                // (a name is the type it names)
                if self.types().same(have, want) {
                    value.ty = is(want);
                    return value;
                }
                // A brand takes its own brand, and `true` or `false` written
                let branded = !self.same_brand(have, want);
                if branded && self.types().brand(have).is_none() && self.types().is_bool(want) && self.written_bool(&value) {
                    value.ty = is(want);
                    return value;
                }
                if self.types().takes_pointer(have) || self.types().is_pointer(there) {
                    // An address is the same number as a pointer that
                    // writes less, or to the elements of its array
                    if self.types().widens(have, want) {
                        value.ty = is(want);
                        return value;
                    }
                    if let Some(string) = self.terminated_string(&value, want, prefix) {
                        return string;
                    }
                    let (from, to) = self.told_apart(have, want, self.shown_type(&value), self.show(want));
                    // A string of another length than the bytes asked for
                    if let (ExprKind::Data(_), TyKind::Pointer { to: array, .. }) = (&value.kind, self.types().kind(there).clone()) {
                        if let (Some(bytes), TyKind::Array { elem, .. }) = (self.written_string(&value), self.types().kind(array).clone()) {
                            if self.types().same(elem, TyId::U8) {
                                let (n, plural) = (bytes.len(), if bytes.len() == 1 { "" } else { "s" });
                                self.error(span.start, format!("{prefix}cannot assign a string of {n} byte{plural} to {to}"));
                                return Expr::error(span);
                            }
                        }
                    }
                    let first = self.first_of(&value).span;
                    let spans = self.coerced.map(|written| (self.ast.expr(written).span, self.ast.expr(self.ungrouped(written)).span));
                    let at = match spans {
                        Some((whole, inside)) if whole == first || inside == first => self.meets_at(whole, want),
                        // (the address of a slice written as a pair is said
                        // where it is written, parentheses and all)
                        _ if prefix.ends_with("slice pointer: ") => first.start,
                        _ => self.meets_at(first, want),
                    };
                    // (a number known to be 0 is no plain pointer)
                    let zero = self.types().is_address(want)
                        && self.types().is_int(have)
                        && matches!(value.known(), Some((Const::Int(n), _)) if n == BigInt::from(0));
                    let hint =
                        if zero { format!(": {}", self.null_hint(want)) } else { self.unresolved(have, want, at).unwrap_or_default() };
                    let refused = format!("{prefix}cannot assign {from} to {to}");
                    if zero && self.global_value.is_some() {
                        self.nulls.push((self.diagnostics.len(), value.span, want, refused.clone()));
                    }
                    self.error(at, format!("{refused}{hint}"));
                    return self.nones_alone(&value);
                }
                if self.types().widens(have, want) {
                    return self.convert(Conversion::Widen, value, want);
                }
                // A constant of an unsigned type is its number: it is given
                // to every integer type that holds it (a typed one is a
                // value of no brand but its own: reference 2.13)
                let number = value.known().and_then(|(number, _)| number.side());
                if let (false, Some(number), Some(_), true) = (branded, number, self.width(have), self.types().is_int(want)) {
                    if self.types().takes(want, &number).may() {
                        // (every value it can be is a value of the type:
                        // nothing is lost, and nothing is masked)
                        let base = self.program.types.base(want);
                        let mut value = self.convert(Conversion::Widen, value, base);
                        value.ty = is(want);
                        return value;
                    }
                    let (from, to) = (self.shown_by_itself(&value, have), self.show(want));
                    let n = Const::from(number).text();
                    self.error(span.start, format!("{prefix}cannot assign {from} to {to}: {n} does not fit"));
                    return Expr::error(span);
                }
                let (from, to) = self.told_apart(have, want, self.shown_by_itself(&value, have), self.show(want));
                let types = self.types();
                if types.is_int(have) && types.is_float(want) {
                    let written = self.cast_operand(span);
                    self.error(span.start, format!("{prefix}an integer never becomes a float implicitly: write {written} to {to}"));
                } else {
                    // What to write instead, where the source nearly says it
                    let written = self.coerced.filter(|&written| self.ast.expr(written).span == span);
                    let hint = match written.and_then(|written| self.shift_hint(written, have, want)) {
                        // (a value of another brand is no value of this one,
                        // whatever a `let` writes and whatever is proven of it)
                        _ if branded => String::new(),
                        Some(hint) => hint,
                        None => match self.constant_first_hint(&value, want) {
                            Some(hint) => hint,
                            None => self.untyped_let_hint(&value, want),
                        },
                    };
                    let message = format!("{prefix}cannot assign {from} to {to}{hint}");
                    // (a plain number where a range is wanted: why it has
                    // none, where a comparison or a `let` nearly gave one)
                    match (self.types().bound(want), self.types().int(have).is_some() && self.types().bound(have).is_none()) {
                        (Some(needed), true) if !branded => {
                            let why = self.range_hint(&value, needed.clone());
                            self.error(span.start, format!("{message}{why}"));
                            self.range_ended(&value, needed);
                        }
                        _ => {
                            // (of an address it is said inside the
                            // parentheses, wherever it is)
                            let whole = self.part_of_literal && !self.types().takes_pointer(want);
                            let at = if whole { span.start } else { self.meets_at(span, want) };
                            self.error(at, message);
                        }
                    }
                }
                Expr::error(span)
            }
        }
    }

    /// Where a value meets a type: inside the parentheses around it, and
    /// for a number where these are.
    fn meets_at(&self, span: Span, want: TyId) -> u32 {
        if self.types().is_number(want) {
            span.start
        } else {
            ungrouped(self.source, span)
        }
    }

    /// A number given to an optional: no number is none, and none an address.
    fn number_as_optional(&mut self, set: &LitSet, span: Span, want: TyId, prefix: &str) -> Expr {
        let inner = ungrouped_span(self.source, span);
        let there = self.types().there(want);
        let zero = matches!(set.single(), Some(Const::Int(n)) if n == BigInt::from(0));
        // (of a slice a 0 that is written, and of a pointer any)
        let hint = if zero && (self.types().is_address(there) || self.written_literal_at(span)) {
            ": none is written none, and 0 is a number".to_string()
        } else if self.types().is_address(there) {
            let written = inner.text(self.source);
            let written = if self.written_literal_at(span) { written.to_string() } else { format!("({written})") };
            format!(": an address needs an explicit cast ({written} as {})", self.show(there))
        } else {
            String::new()
        };
        self.error(inner.start, format!("{prefix}cannot assign {} to {}{hint}", set.show(), self.show(want)));
        Expr::error(span)
    }

    /// For a variable whose `let` wrote no type, given to another type: the
    /// type is the one its value had, and the `let` can write the other.
    fn untyped_let_hint(&self, value: &Expr, want: TyId) -> String {
        let types = self.types();
        if !types.is_number(want) || !types.is_number(value.ty()) {
            return String::new();
        }
        // The variable itself, or an operand that gave the operator its
        // type: a shift has its left operand's
        fn operands<'e>(value: &'e Expr, ty: TyId, out: &mut Vec<&'e Expr>) {
            match &value.kind {
                ExprKind::Binary(BinOp::Shl | BinOp::Shr | BinOp::Rotl | BinOp::Rotr, a, _) | ExprKind::ShrExact(a, _) => {
                    operands(a, ty, out)
                }
                ExprKind::Binary(_, a, b) => {
                    operands(a, ty, out);
                    operands(b, ty, out);
                }
                _ if value.ty() == ty => out.push(value),
                _ => {}
            }
        }
        let mut found = Vec::new();
        operands(value, value.ty(), &mut found);
        found.into_iter().find_map(|operand| self.untyped_let(operand, want)).map_or(String::new(), |said| format!(": {said}"))
    }

    /// What is said of an operand that is a variable whose `let` wrote no
    /// type and gave it a constant, where a value of the type `wanted` is:
    /// the `let` to write, if the constant is a value of that type.
    pub(super) fn untyped_let(&self, operand: &Expr, wanted: TyId) -> Option<String> {
        let ExprKind::Local(local, _) = operand.kind else { return None };
        let (written, constant) = self.let_values.get(&local)?;
        let types = self.types();
        // (a range is not what arithmetic with the variable gives)
        if types.bound(wanted).is_some() {
            return None;
        }
        let fits = match constant {
            _ if types.param(wanted).is_some() => self.of_param(constant, wanted),
            LitSet::Ints(values) => types.is_int(wanted) && values.iter().all(|v| consts::int_fits(types, v, wanted)),
            LitSet::Floats(values) => types.is_float(wanted) && values.iter().all(|v| consts::float_fits(types, v, wanted)),
        };
        if !fits {
            return None;
        }
        let local = &self.locals[local.0 as usize];
        let value = written.text(self.source);
        let value = if value.chars().count() <= 40 && !value.contains('\n') { value } else { "..." };
        Some(format!(
            "'{}' is {}, as its let writes no type: write let {}: {} = {value}",
            local.name,
            types.show_a(local.ty),
            local.name,
            types.show(wanted)
        ))
    }

    /// An operand as a message writes it before ` to f64`: in parentheses
    /// where the cast would bind tighter than what it is, and in words
    /// where it is long.
    pub(super) fn cast_operand(&self, span: Span) -> String {
        let text = span.text(self.source);
        if text.is_empty() || text.chars().count() > 40 || text.contains('\n') {
            return "a cast, as in x".to_string();
        }
        // (a def's name is its value written out: what the value is decides)
        let mut written = self.ast.exprs.iter().find(|e| e.span == span).map(|e| &e.kind);
        if let Some(ast::ExprKind::Ident(name)) = written {
            // (a number parameter is a literal with its type)
            if self.names_number(name) {
                return format!("({text})");
            }
            if let Some(Symbol::Def(id)) = self.symbol_named(name) {
                if !self.def_named.get(&id).copied().unwrap_or(true) {
                    written = self.def_exprs.get(id).map(|&value| &self.ast.expr(value).kind);
                }
            }
        }
        match written {
            // (in parentheses a bare name before a colon would name a field)
            Some(ast::ExprKind::Annotation { .. }) => {
                let name = text.len() - text.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_').len();
                let named = text.starts_with(|c: char| c.is_ascii_lowercase() || c == '_') && text[name..].trim_start().starts_with(':');
                if named {
                    format!("(({}){})", &text[..name], &text[name..])
                } else {
                    format!("({text})")
                }
            }
            Some(ast::ExprKind::Binary { .. } | ast::ExprKind::Unary { .. } | ast::ExprKind::Cast { .. } | ast::ExprKind::If { .. }) => {
                format!("({text})")
            }
            _ => text.to_string(),
        }
    }

    /// Why an operator takes no operand of a type, if it takes none: a
    /// float where integers are computed, a bool where numbers are.
    fn operand_problem(&self, op: BinOp, ty: &Ty) -> Option<String> {
        let text = op.text();
        let (boolean, float) = match ty {
            Ty::Is(ty) => (self.types().is_bool(*ty), self.types().is_float(*ty)),
            Ty::Lit(set) => (false, !set.is_int()),
        };
        let bitwise = matches!(op, BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor);
        let shift = matches!(op, BinOp::Shl | BinOp::Shr | BinOp::Rotl | BinOp::Rotr);
        if float && (op == BinOp::Rem || bitwise || shift) {
            return Some(format!("'{text}' needs integer operands, not {}", self.show_ty(ty)));
        }
        if boolean && !(matches!(op, BinOp::Eq | BinOp::Ne) || bitwise) {
            return Some(format!("'{text}' cannot be applied to bool: cast it to an integer first"));
        }
        None
    }

    /// Why a literal type cannot take a type, if it can't, and where to say it.
    pub(super) fn literal_problem(&self, value: &Expr, set: &LitSet, want: TyId, taken: Taken) -> Option<(u32, String)> {
        let types = self.types();
        if types.param(want).is_some() {
            return self.constant_of_param(value, set, want, taken);
        }
        let to = types.show(want);
        let at = value.span.start;
        let cannot = || Some((at, format!("cannot assign {} to {to}", set.show())));
        match set {
            LitSet::Ints(values) if types.is_int(want) => {
                if values.iter().all(|v| consts::int_fits(types, v, want)) {
                    return None;
                }
                if want != TyId::I32 {
                    return cannot();
                }
                // An i32 is what a literal is by default: the message names
                // the literal to give a type, wherever in the expression it is
                let fits_i64 = values.iter().all(|v| consts::int_fits(types, v, TyId::I64));
                match large_leaf(types, value, true) {
                    Some((n, leaf, part)) if fits_i64 => {
                        // (an argument is of the type that all the literals
                        // given for it decide)
                        let (values, taken): (&[BigInt], _) = match self.notes.body.given_alone.get(&value.span) {
                            Some(all) => (all, Taken::Any),
                            None => (values, taken),
                        };
                        // (named inside the parentheses around it)
                        let leaf_at = ungrouped(self.source, leaf);
                        // (one that an operation is computed from is no
                        // part of the value: the type is written on it)
                        let part = part && !self.exact;
                        Some((leaf_at, format!("{n} doesn't fit i32{}", self.type_for_large(&n, values, part, taken))))
                    }
                    _ => Some((at, format!("cannot assign {} to {to}: write a type", set.show()))),
                }
            }
            LitSet::Floats(values) if types.is_float(want) => {
                // What is computed is the f32 exactly, and so is each
                // literal it is computed from; a literal by itself is
                // rounded, and the branches of an if say what is wrong
                // with each of them
                let operation = matches!(value.kind, ExprKind::Binary(..) | ExprKind::Neg(_) | ExprKind::Builtin(..));
                let branches = matches!(value.kind, ExprKind::If { .. });
                let fits = |f: &Float| {
                    if *types.kind(want) != TyKind::F32 || !f.value.is_finite() {
                        true
                    } else if self.exact || (!branches && (operation || f.text.is_none())) {
                        consts::float_fits(types, &Float::exact(f.value), want)
                    } else if f.text.is_some() {
                        f.to_f32().is_finite()
                    } else {
                        (f.value as f32).is_finite()
                    }
                };
                if let Some(inexact) = values.iter().find(|v| !fits(v)) {
                    let why = if (inexact.value as f32).is_finite() { ": not exactly representable" } else { "" };
                    // (one that the type is too small for is said where the
                    // value is, and one it has not exactly at the
                    // expression, inside the parentheses around it; but for
                    // a literal written in them)
                    let inside = !why.is_empty() && !(inexact.text.is_some() && self.exact);
                    let at = if inside { ungrouped(self.source, value.span) } else { at };
                    return Some((at, format!("cannot assign {} to {to}{why}", set.show())));
                }
                None
            }
            LitSet::Ints(values) if types.is_float(want) => {
                let fix =
                    if floats_hold(types, values, want) { as_floats(value) } else { "the type holds no number that large".to_string() };
                Some((at, format!("integer literal at {to}: {fix}")))
            }
            // (for a type that is no number, it is said inside the parentheses around it)
            _ if !types.is_number(want) && !self.part_of_literal => {
                Some((ungrouped(self.source, value.span), format!("cannot assign {} to {to}", set.show())))
            }
            _ => cannot(),
        }
    }

    /// What to write for a literal too large for the `i32` it gets by
    /// default: it with a type that holds every value of the constant, and
    /// that its place takes. Nothing where no type is sure to do.
    pub(super) fn type_for_large(&self, n: &BigInt, values: &[BigInt], part: bool, taken: Taken) -> String {
        if matches!(taken, Taken::Nothing) {
            return String::new();
        }
        if !part {
            return ": write a type on the literals it is computed from".to_string();
        }
        let types = self.types();
        let fits = |ty: TyId| values.iter().chain(&self.beside).all(|v| consts::int_fits(types, v, ty));
        let candidates: Vec<TyId> = [TyId::U32, TyId::I64, TyId::U64].into_iter().filter(|&ty| fits(ty)).collect();
        let typed = |ty: TyId| format!("{n}:{}", types.show(ty));
        match taken {
            Taken::Nothing => String::new(),
            Taken::Bits32 => match candidates.first() {
                Some(&ty) if ty == TyId::U32 => format!(": write {}", typed(ty)),
                _ => String::new(),
            },
            Taken::Any => match candidates.as_slice() {
                [] => String::new(),
                [one] => format!(": write {}", typed(*one)),
                [first, second, ..] => format!(": write the type it is used as, {} or {}", typed(*first), typed(*second)),
            },
            Taken::Cast { how, to, direct } => {
                // (a cast to a struct or an array converts no number: the
                // literal is a part of what is cast, and no type is proposed)
                // (an address is cast from a number)
                // (one to a type parameter converts to each type it may be)
                let each = types.param(to).and_then(|(_, class)| class.and_then(Class::numbers));
                if !(types.is_number(to) || types.is_bool(to) || types.is_address(to) || each.is_some()) {
                    return String::new();
                }
                if how != ast::Conversion::Asbits && types.is_int(to) && types.bound(to).is_none() && fits(to) {
                    return format!(": write {}{}", typed(to), if direct { ", with no cast" } else { "" });
                }
                // A float is computed from an integer by `to`
                let op = if types.is_float(to) && how == ast::Conversion::As { ast::Conversion::To } else { how };
                let single = [to];
                let targets = each.unwrap_or(&single);
                let casts = |from: TyId| targets.iter().all(|&to| cast_rule(types, from, to, to, op, "").is_ok());
                let from = candidates.iter().copied().find(|&from| casts(from));
                match from {
                    Some(from) if op == how || direct => {
                        if direct {
                            format!(": write ({}) {} {}", typed(from), op.text(), types.show(to))
                        } else {
                            format!(": write {}", typed(from))
                        }
                    }
                    _ => String::new(),
                }
            }
        }
    }

    /// Rule 1: a literal expression takes a concrete type, down to the
    /// literals it is made of. Each step has to fit the type, as the whole
    /// does. False where one does not, which is said here.
    pub fn settle(&mut self, value: &mut Expr, ty: TyId) -> bool {
        self.settle_as(value, ty, false, "")
    }

    /// `exact`: the literal is one an operation is computed from, which a
    /// float literal is exactly. `prefix`: what the place says first of
    /// what is wrong with a value given to it.
    fn settle_as(&mut self, value: &mut Expr, ty: TyId, exact: bool, prefix: &str) -> bool {
        let Ty::Lit(set) = value.ty.clone() else { return true };
        self.exact = exact;
        // (what a literal that gets its default type is computed from is
        // taken by what takes the literal, `defaulted`)
        let taken = if exact { self.taking } else { Taken::Nothing };
        let problem = self.literal_problem(value, &set, ty, taken);
        self.exact = false;
        if let Some((at, message)) = problem {
            self.error(at, format!("{prefix}{message}"));
            return false;
        }
        // The operands of an operator take the plain type: only what it
        // gives has to be in a range
        let base = self.program.types.base(ty);
        let ok = match &mut value.kind {
            ExprKind::Const(c) => {
                if let (Const::Float(f), TyKind::F32) = (&*c, self.types().kind(ty)) {
                    *c = Const::Float(Float::exact(consts::widen_f32(f.to_f32())));
                }
                true
            }
            // A part of a literal: the literal takes the type there
            ExprKind::Part { .. } | ExprKind::After(..) => {
                let span = value.span;
                let part = std::mem::replace(value, Expr::error(span));
                *value = match self.follow(part, ty, prefix) {
                    Ok(part) | Err(part) => part,
                };
                return !value.is_error();
            }
            ExprKind::Neg(a) | ExprKind::Complement(a) => self.settle_as(a, base, true, prefix),
            ExprKind::Binary(op, a, b) => {
                // Each operand says what is wrong with it
                let left = self.settle_as(a, base, true, prefix);
                let shift = matches!(op, BinOp::Shl | BinOp::Shr);
                let right = if shift { self.settle_count(b) } else { self.settle_as(b, base, true, prefix) };
                left && right
            }
            ExprKind::ShrExact(a, b) => {
                let left = self.settle_as(a, base, false, prefix);
                let right = self.settle_count(b);
                // (the count is kept in an i32 while both shifts read it)
                if right && self.types().int(b.ty()).is_some_and(|(bits, _)| bits > 32) {
                    self.unsupported(b.span, "a shift of literals by a count that is no i32");
                    return false;
                }
                left && right
            }
            ExprKind::Builtin(_, operands) => {
                let mut ok = true;
                for operand in operands.iter_mut() {
                    ok &= self.settle_as(operand, base, true, prefix);
                }
                ok
            }
            ExprKind::If { branches, otherwise, .. } => {
                let mut ok = true;
                for (_, block) in branches.iter_mut() {
                    if let Some(v) = &mut block.value {
                        ok &= self.settle_as(v, ty, exact, prefix);
                    }
                }
                if let Some(v) = otherwise.as_mut().and_then(|b| b.value.as_mut()) {
                    ok &= self.settle_as(v, ty, exact, prefix);
                }
                ok
            }
            // None of these is a number with no type: a compound literal
            // is converted part by part, and a size has its type
            ExprKind::Tuple { .. } | ExprKind::Repeat(..) | ExprKind::Size(_) | ExprKind::Known { .. } => true,
            // (nor is a value of an enum, its tag or a field read out of it)
            ExprKind::Variant { .. } | ExprKind::Tag(_) | ExprKind::Payload { .. } | ExprKind::Held { .. } => true,
            ExprKind::Error | ExprKind::AtFloat | ExprKind::Local(..) | ExprKind::Global(..) | ExprKind::Not(_) => true,
            ExprKind::Compare(..) | ExprKind::And(..) | ExprKind::Or(..) | ExprKind::Convert(..) | ExprKind::Call(..) => true,
            // (what is read of memory, and an address, has its type)
            ExprKind::At { .. } | ExprKind::Move { .. } | ExprKind::Element { .. } | ExprKind::Range { .. } | ExprKind::View { .. } => true,
            ExprKind::Coalesce { .. } | ExprKind::None | ExprKind::IsNone { .. } | ExprKind::Bind { .. } => true,
            ExprKind::Offset { .. } | ExprKind::Data(_) | ExprKind::Cell { .. } | ExprKind::Stored | ExprKind::Promised { .. } => true,
        };
        value.ty = is(ty);
        if !ok {
            return false;
        }
        // Float literals are computed exactly as literals are, and what they
        // come to is the constant (reference 3.3): nothing is left to round
        // where the program runs
        if let (LitSet::Floats(_), Some(single)) = (&set, set.single()) {
            if !matches!(value.kind, ExprKind::Const(_)) && literals_alone(value) {
                self.comes_to(value, single);
                return true;
            }
        }
        self.fold(value)
    }

    /// The count of a shift of literals, which is an `i32` of its own: what
    /// takes the literal takes what is shifted, and not the count.
    fn settle_count(&mut self, count: &mut Expr) -> bool {
        let around = std::mem::replace(&mut self.taking, Taken::Nothing);
        let settled = self.settle_default(count);
        self.taking = around;
        settled
    }

    /// A literal's own type where nothing concrete decides: `i32` for
    /// integers, `f64` for floats.
    pub(super) fn settle_default(&mut self, value: &mut Expr) -> bool {
        match &value.ty {
            Ty::Lit(LitSet::Ints(_)) => self.settle(value, TyId::I32),
            Ty::Lit(LitSet::Floats(_)) => self.settle(value, TyId::F64),
            Ty::Is(_) => true,
        }
    }

    /// The value of a declaration that writes no type: what the name is
    /// from there on. The elements of an empty literal have no type then,
    /// also where the value is its address.
    pub(super) fn declared_as(&mut self, value: Expr) -> Expr {
        if matches!(value.ty, Ty::Is(ty) if self.empty_array_in(ty, true)) {
            self.error(value.span.start, super::values::EMPTY_ARRAY);
            return Expr::error(value.span);
        }
        self.defaulted(value, Taken::Any)
    }

    /// The type of a value, for a message. A constant in a set, which gave
    /// it the range of its numbers, is of the type it has by itself.
    fn shown_by_itself(&self, value: &Expr, have: TyId) -> String {
        let types = self.types();
        let own = self.notes.body.own_types.get(&value.span).filter(|_| value.constant().is_some());
        self.show(own.copied().filter(|&own| types.same(types.base(own), types.base(have))).unwrap_or(have))
    }

    /// An expression whose type nothing else decides: a literal takes its
    /// default.
    pub fn defaulted(&mut self, mut value: Expr, taken: Taken) -> Expr {
        // (branches that are none alone, and what a literal holds)
        if matches!(value.ty, Ty::Is(ty) if self.holds_none(ty)) {
            return self.nones_alone(&value);
        }
        let span = value.span;
        let set = match value.ty.clone() {
            Ty::Lit(set) => set,
            // A compound literal: each literal in it takes its default
            Ty::Is(ty) if self.types().literal(ty) => {
                if self.empty_array_in(ty, false) {
                    self.error(span.start, super::values::EMPTY_ARRAY);
                    return Expr::error(span);
                }
                let to = self.default_of(ty);
                // (only a none in it has no type)
                if to == ty {
                    return value;
                }
                // (what is refused has no parts, and is of a type all the same)
                if value.refused() {
                    value.ty = is(to);
                    return value;
                }
                // (each literal in it says which type to write, as one alone
                // does: one that holds the elements beside it too)
                let mut beside = Vec::new();
                self.elements_in(ty, false, &mut beside);
                let beside = std::mem::replace(&mut self.beside, beside);
                let around = (std::mem::replace(&mut self.taking, taken), std::mem::replace(&mut self.no_place, true));
                let followed = match self.is_compound(ty) {
                    true => self.follow(value, to, ""),
                    false => Ok(self.coerce_inner(value, to, "")),
                };
                (self.taking, self.no_place) = around;
                self.beside = beside;
                return match followed {
                    Ok(value) => value,
                    Err(value) => {
                        self.unsupported(value.span, "this literal");
                        Expr::error(span)
                    }
                };
            }
            Ty::Is(_) => return value,
        };
        if set.is_int() {
            if let Some((at, message)) = self.literal_problem(&value, &set, TyId::I32, taken) {
                self.error(at, message);
                return Expr::error(span);
            }
        }
        // (each literal it is computed from has to fit the default too, and
        // says to write a type as the whole does)
        let around = std::mem::replace(&mut self.taking, taken);
        let settled = self.settle_default(&mut value);
        self.taking = around;
        if settled {
            value
        } else {
            Expr::error(span)
        }
    }

    /// The numbers that the arrays of a literal's type have as elements.
    fn elements_in(&self, ty: TyId, element: bool, out: &mut Vec<BigInt>) {
        match self.types().written(ty) {
            TyKind::Lit(LitSet::Ints(values)) if element => out.extend(values.iter().cloned()),
            TyKind::Tuple(fields) => fields.iter().for_each(|field| self.elements_in(field.ty, element, out)),
            TyKind::Array { elem, .. } | TyKind::Slice { of: elem, .. } => self.elements_in(*elem, true, out),
            TyKind::Unlaid(to) | TyKind::Pointer { to, .. } => self.elements_in(*to, element, out),
            _ => {}
        }
    }

    /// A conversion to a type, computed where its operand is a constant.
    pub(super) fn convert(&mut self, how: Conversion, mut value: Expr, ty: TyId) -> Expr {
        let span = value.span;
        // (what is refused is refused still, of the type it is converted to)
        if matches!(value.kind, ExprKind::Error) {
            return Expr { kind: ExprKind::Error, ty: is(ty), span };
        }
        // A value widened where it stands, as a member of a set is to the
        // type the set agrees on, and widened again by what the set is
        // given to, is widened once, from its own type: a u8 beside an
        // i16 is extended to an i64 as a u8 is, and one given to the type
        // it had is given as it was: no bits are added to be taken off
        // again. (A cast that is written is longer than its operand, and
        // stays.)
        if how == Conversion::Widen {
            if let ExprKind::Convert(Conversion::Widen, inner) = &value.kind {
                let types = self.types();
                let had = |own: TyId| types.same(types.base(own), types.base(ty)) || types.widens(own, ty);
                if inner.span == span && matches!(inner.ty, Ty::Is(own) if !own.is_error() && had(own)) {
                    let ExprKind::Convert(_, inner) = value.kind else { unreachable!() };
                    value = *inner;
                }
            }
        }
        // (a name is the type it names: nothing is converted)
        // (and a range is a fact of a value: one with another range, or
        // with none, is the same registers)
        let alike = |types: &super::types::Types| types.same(value.ty(), ty) || types.same(types.base(value.ty()), types.base(ty));
        if how == Conversion::Widen && value.ty() != ty && alike(self.types()) {
            value.ty = is(ty);
            return value;
        }
        // A known number converted is known: a constant is the constant
        // of the other type, and a size or what is computed with one is
        // converted where the program runs, as it is written
        // An integer made of a float that is computed from constants is a
        // constant too, though the arithmetic is left to run
        let number = value.known().or_else(|| {
            let of_floats = self.types().is_int(ty) && self.types().is_float(value.ty());
            Some((self.constant_value(&value).filter(|_| of_floats)?, true))
        });
        // (but for the bits of a NaN, which WebAssembly leaves open of one
        // that is computed: they are written as the number they are, so
        // that it is the one that runs. Where something has to run for
        // them, no number is known)
        let any = how == Conversion::Bits && matches!(&number, Some((Const::Float(f), _)) if f.value.is_nan());
        let converted = number.and_then(|(number, idle)| Some((self.convert_const(how, &number, value.ty(), ty)?, idle)));
        match converted {
            Some((number, idle)) if matches!(value.kind, ExprKind::Const(_)) || any && idle => {
                self.number_alone(&value);
                Expr { kind: ExprKind::Const(number), ty: is(ty), span }
            }
            Some((number, idle)) if !any => {
                let placed = value.placed();
                let of = Expr { kind: ExprKind::Convert(how, Box::new(value)), ty: is(ty), span };
                Expr { kind: ExprKind::Known { number, idle, placed, of: Box::new(of) }, ty: is(ty), span }
            }
            _ => Expr { kind: ExprKind::Convert(how, Box::new(value)), ty: is(ty), span },
        }
    }

    /// Whether what is written at a span is a number as a literal writes
    /// it, with its type or without, in parentheses or not, or the name of
    /// a `def` whose value is one.
    pub(super) fn written_literal_at(&self, span: Span) -> bool {
        let mut text = span.text(self.source).trim();
        while let Some(inside) = text.strip_prefix('(').and_then(|rest| rest.strip_suffix(')')) {
            text = inside.trim();
        }
        let number = |text: &str| {
            let digits = text.split(':').next().unwrap_or("").trim();
            let digits = digits.strip_prefix('-').unwrap_or(digits);
            // (a sign inside is an exponent's: `1e-3`, and not `1-3`)
            let signs = digits.match_indices(['+', '-']).all(|(i, _)| digits[..i].ends_with(['e', 'E', 'p', 'P']));
            digits.starts_with(|c: char| c.is_ascii_digit())
                && signs
                && digits.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
        };
        if number(text) {
            return true;
        }
        let name = text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !text.is_empty();
        match (name, self.visible_symbol((text, span.start))) {
            (true, Some(Symbol::Def(id))) => {
                self.def_exprs.get(id).is_some_and(|&value| self.written_literal_at(self.ast.expr(value).span))
            }
            (true, Some(Symbol::Number)) => true,
            _ => false,
        }
    }

    /// Whether an expression is a number as it is written, or the name of a
    /// def of one.
    fn written_number(&self, e: ExprId) -> bool {
        match &self.ast.expr(e).kind {
            ast::ExprKind::Int { .. } | ast::ExprKind::Float(_) | ast::ExprKind::Codepoint(_) => true,
            ast::ExprKind::Unary { op: UnOp::Neg, operand } => self.written_number(*operand),
            _ => self.def_written(e).is_some_and(|value| self.written_number(value)),
        }
    }

    /// Whether an expression is a constant, as the value of a `def` is
    /// (reference 3.1): literals and what is computed from them alone, and
    /// no `if`, comparison or call among them.
    pub fn is_constant(&self, value: &Expr) -> bool {
        match value.ty {
            Ty::Lit(_) => literals_alone(value),
            Ty::Is(_) => self.constant_value(value).is_some(),
        }
    }

    /// The number of an expression of constants (`consts::constant_value`).
    pub fn constant_value(&self, value: &Expr) -> Option<Const> {
        consts::constant_value(value, self.types(), &|how, c, from, to| self.convert_const(how, c, from, to))
    }

    /// What a step on a number gives in the type parameter that the step has
    /// (`Const::stepped_in`).
    pub(super) fn in_param(&self, step: Step, number: &Const) -> Option<Const> {
        let (Step::Cast(_, ty) | Step::Complement(ty)) = step else { return None };
        match self.types().size(ty) {
            Count::Open(size) => Some(Const::stepped_in(step, number, &size)),
            Count::Known(_) => None,
        }
    }

    /// What a constant is as another type. None where the conversion is
    /// left to run.
    pub(super) fn convert_const(&self, how: Conversion, c: &Const, from: TyId, to: TyId) -> Option<Const> {
        let types = self.types();
        // (an address is computed where the program runs)
        if types.is_address(from) || types.is_address(to) {
            return None;
        }
        // (what a function type holds is the number it was made of)
        let number = |ty: TyId| if types.signature(ty).is_some() { TyId::U32 } else { ty };
        let (from, to) = (number(from), number(to));
        let single = |ty: TyId| matches!(types.kind(ty), TyKind::F32);
        match (how, c) {
            // (a cast to a range is tested where it is written)
            (Conversion::Convert | Conversion::Whole | Conversion::Within, Const::Open(_)) if types.bound(to).is_some() => None,
            // (what a type is given it holds)
            (Conversion::Widen, Const::Open(n)) if types.is_int(to) => Some(Const::Open(n.fitting(&types.ends(to)))),
            (Conversion::Widen, Const::Open(_)) => Some(c.clone()),
            (_, Const::Open(_)) => Some(Const::stepped(Step::Cast(how, types.plain(to)), c, None)),
            (Conversion::Widen | Conversion::Convert, Const::Int(v)) if types.is_int(to) => {
                let (bits, signed) = types.int(to)?;
                // (what is widened to a range is in it, and a cast to one is
                // tested where it is written)
                (how == Conversion::Widen || types.bound(to).is_none()).then(|| Const::Int(wrap(v, bits, signed)))
            }
            (Conversion::Widen | Conversion::Convert, Const::Bool(b)) if types.is_int(to) => Some(Const::Int(BigInt::from(*b as u8))),
            // (a bool is 0 or 1 as a float too)
            (Conversion::Convert, Const::Bool(b)) if types.is_float(to) => Some(Const::Float(Float::computed(*b as u8 as f64))),
            (Conversion::Widen | Conversion::Convert, Const::Float(f)) if types.is_float(to) => {
                // (what is an f64 already is rounded from that, not from
                // the decimal it was written with)
                Some(Const::Float(match (single(to), single(from)) {
                    (true, true) => Float::exact(consts::widen_f32(f.to_f32())),
                    (true, false) => Float::computed(consts::widen_f32(consts::narrow_f64(f.value))),
                    (false, true) => Float::computed(f.value),
                    (false, false) => Float::exact(f.value),
                }))
            }
            (Conversion::Bits, Const::Float(f)) => Some(Const::Int(if types.int(to).is_some_and(|(bits, _)| bits == 32) {
                let bits = f.to_f32().to_bits();
                if types.int(to).is_some_and(|(_, signed)| signed) {
                    BigInt::from(bits as i32)
                } else {
                    BigInt::from(bits)
                }
            } else {
                let bits = f.value.to_bits();
                if types.int(to).is_some_and(|(_, signed)| signed) {
                    BigInt::from(bits as i64)
                } else {
                    BigInt::from(bits)
                }
            })),
            (Conversion::Bits, Const::Int(v)) => {
                let bits = consts::low_bits(v);
                let value = if single(to) { consts::widen_f32(f32::from_bits(bits as u32)) } else { f64::from_bits(bits) };
                Some(Const::Float(Float::exact(value)))
            }
            // A float to an integer: truncated, in the register of the
            // type, and a narrow one keeps its low bits. What that register
            // cannot hold traps, and is left to
            (Conversion::Whole, Const::Float(f)) if types.is_int(to) => {
                let (bits, signed) = types.int(to)?;
                let truncated = BigInt::from_f64(f.value.trunc())?;
                let register = bits.max(32);
                let (least, most) = if signed {
                    (-(BigInt::one() << (register - 1)), (BigInt::one() << (register - 1)) - 1)
                } else {
                    (BigInt::zero(), (BigInt::one() << register) - 1)
                };
                (types.bound(to).is_none() && least <= truncated && truncated <= most).then(|| Const::Int(wrap(&truncated, bits, signed)))
            }
            // Saturated: the nearest value of the type, and 0 for no number
            (Conversion::Within, Const::Float(f)) if types.is_int(to) => {
                let (least, most) = types.int_range(to)?;
                let (least, most) = (BigInt::from(least), BigInt::from(most));
                let value = if f.value.is_nan() {
                    BigInt::zero()
                } else if f.value.is_infinite() {
                    if f.value < 0.0 {
                        least
                    } else {
                        most
                    }
                } else {
                    BigInt::from_f64(f.value.trunc())?.clamp(least, most)
                };
                types.bound(to).is_none().then_some(Const::Int(value))
            }
            (Conversion::Convert, Const::Int(v)) if types.is_float(to) => {
                let (_, signed) = types.int(from)?;
                let value = match (single(to), signed) {
                    (true, true) => v.to_i64()? as f32 as f64,
                    (true, false) => v.to_u64()? as f32 as f64,
                    (false, true) => v.to_i64()? as f64,
                    (false, false) => v.to_u64()? as f64,
                };
                Some(Const::Float(Float::computed(value)))
            }
            _ => None,
        }
    }

    /// An operation whose operands are all known numbers is its number,
    /// which has to be a value of its type. False where it is not, said
    /// here. Of constants alone it is the constant; with a size or a
    /// length among them the operation stays as it is written, with its
    /// number (`ExprKind::Known`), but `min`, `max` and `abs`, which pick
    /// a number and compute none.
    pub(super) fn fold(&mut self, value: &mut Expr) -> bool {
        let ty = value.ty();
        let types = self.types();
        let operands: Vec<&Expr> = match &value.kind {
            ExprKind::Neg(a) | ExprKind::Complement(a) => vec![a],
            ExprKind::ShrExact(a, b) | ExprKind::Binary(_, a, b) => vec![a, b],
            ExprKind::Builtin(Builtin::Min | Builtin::Max | Builtin::Abs | Builtin::Copysign, operands) => operands.iter().collect(),
            // Nothing else is computed here: a comparison, a logical
            // operator and an `if` run, and the other calls are no
            // operations on numbers
            ExprKind::Error | ExprKind::AtFloat | ExprKind::Const(_) | ExprKind::Local(..) | ExprKind::Global(..) | ExprKind::Not(_) => {
                return true
            }
            ExprKind::Compare(..) | ExprKind::And(..) | ExprKind::Or(..) | ExprKind::Convert(..) | ExprKind::Call(..) => return true,
            ExprKind::Builtin(..) | ExprKind::If { .. } | ExprKind::Tuple { .. } | ExprKind::Repeat(..) | ExprKind::Part { .. } => {
                return true
            }
            ExprKind::After(..) | ExprKind::Size(_) | ExprKind::Known { .. } => return true,
            ExprKind::Variant { .. } | ExprKind::Tag(_) | ExprKind::Payload { .. } | ExprKind::Held { .. } => return true,
            // (what is read of memory, and an address, is known where the
            // program runs)
            ExprKind::At { .. } | ExprKind::Move { .. } | ExprKind::Element { .. } | ExprKind::Range { .. } | ExprKind::View { .. } => {
                return true
            }
            ExprKind::Coalesce { .. } | ExprKind::None | ExprKind::IsNone { .. } | ExprKind::Bind { .. } => return true,
            ExprKind::Offset { .. } | ExprKind::Data(_) | ExprKind::Cell { .. } | ExprKind::Stored | ExprKind::Promised { .. } => {
                return true
            }
        };
        let Some(numbers) = operands.iter().map(|e| e.known()).collect::<Option<Vec<(Const, bool)>>>() else {
            // (one that picks an operand, or its sign, of floats that are
            // computed from constants is that constant)
            if let ExprKind::Builtin(..) = &value.kind {
                if let Some(picked) = self.constant_value(value) {
                    self.comes_to(value, picked);
                }
            }
            return true;
        };
        // (constants alone, and whether nothing runs for any of them)
        let plain = operands.iter().all(|e| matches!(e.kind, ExprKind::Const(_)));
        let idle = numbers.iter().all(|(_, idle)| *idle);
        let placed = operands.iter().any(|e| e.placed());
        let first = &numbers[0].0;
        let second = numbers.get(1).map(|(number, _)| number);
        let mut picks = false;
        // (what is computed from a number that each instance has otherwise
        // is another of those, where an instance computes it here)
        let open = numbers.iter().any(|(number, _)| number.is_open());
        let stepped = |step: Step| open.then(|| Ok(Const::stepped(types.step_in(step, ty), first, second)));
        // The number, or the exact one that does not fit and the operator
        let folded: Option<Result<Const, (BigInt, &str)>> = match &value.kind {
            ExprKind::Neg(_) => match first {
                Const::Int(v) => Some(self.int_result(-v, ty, "-")),
                // (a float's negation is exact: its sign alone changes)
                Const::Float(f) => Some(Ok(Const::Float(negated(f)))),
                Const::Open(_) => stepped(Step::Neg),
                Const::Bool(_) => None,
            },
            ExprKind::Complement(_) => match (first, types.int(ty)) {
                (Const::Int(v), Some((bits, signed))) => Some(Ok(Const::Int(wrap(&(-v - BigInt::one()), bits, signed)))),
                // (the bits of a type parameter's are of its instance's type)
                (Const::Int(_), None) => self.in_param(Step::Complement(types.plain(ty)), first).map(Ok),
                _ => stepped(Step::Complement(types.plain(ty))),
            },
            ExprKind::ShrExact(..) => match (first, second) {
                (Const::Int(x), Some(Const::Int(y))) => consts::int_op(BinOp::Shr, x, y).ok().map(|v| self.int_result(v, ty, ">>")),
                _ => stepped(Step::Op(BinOp::Shr)),
            },
            ExprKind::Binary(op, ..) => match (first, second) {
                // Two bools are one, as two integers are; what compares
                // them is computed where the program runs
                (Const::Bool(x), Some(Const::Bool(y))) => match op {
                    BinOp::BitAnd => Some(Ok(Const::Bool(x & y))),
                    BinOp::BitOr => Some(Ok(Const::Bool(x | y))),
                    BinOp::BitXor => Some(Ok(Const::Bool(x ^ y))),
                    _ => None,
                },
                (Const::Int(x), Some(Const::Int(y))) => match op {
                    // A division by a constant zero is left to trap
                    BinOp::Div | BinOp::Rem if y.is_zero() => None,
                    BinOp::Rotl | BinOp::Rotr => None,
                    _ => consts::int_op(*op, x, y).ok().map(|v| self.int_result(v, ty, op.text())),
                },
                (_, Some(Const::Int(y))) if y.is_zero() && matches!(op, BinOp::Div | BinOp::Rem) => None,
                _ if types.is_whole(ty) && !matches!(op, BinOp::Rotl | BinOp::Rotr) => stepped(Step::Op(*op)),
                // Float arithmetic rounds as it does when the program runs,
                // and is left to: only `constant_value` computes it
                _ => None,
            },
            // (these pick one of their operands, or its sign: nothing is rounded)
            ExprKind::Builtin(builtin @ (Builtin::Min | Builtin::Max), _) => {
                picks = true;
                match (first, second) {
                    (Const::Int(x), Some(Const::Int(y))) => {
                        Some(Ok(Const::Int(if (*builtin == Builtin::Min) == (x < y) { x.clone() } else { y.clone() })))
                    }
                    (Const::Float(x), Some(Const::Float(y))) => {
                        Some(Ok(Const::Float(Float::computed(consts::float_min_max(*builtin == Builtin::Min, x.value, y.value)))))
                    }
                    _ => stepped(if *builtin == Builtin::Min { Step::Min } else { Step::Max }),
                }
            }
            ExprKind::Builtin(Builtin::Abs, _) => {
                picks = true;
                match first {
                    Const::Int(x) => Some(self.int_result(x.abs(), ty, "abs")),
                    Const::Float(x) => Some(Ok(Const::Float(Float::exact(x.value.abs())))),
                    Const::Open(_) => stepped(Step::Abs),
                    Const::Bool(_) => None,
                }
            }
            ExprKind::Builtin(Builtin::Copysign, _) => {
                picks = true;
                match (first, second) {
                    (Const::Float(x), Some(Const::Float(y))) => Some(Ok(Const::Float(Float::exact(x.value.copysign(y.value))))),
                    _ => stepped(Step::Float(FloatStep::Copysign, ty)),
                }
            }
            _ => None,
        };
        // (the sign of a NaN is no engine's to give, as its other bits are
        // not: see `convert`)
        let any =
            matches!(value.kind, ExprKind::Builtin(Builtin::Copysign, _)) && matches!(second, Some(Const::Float(f)) if f.value.is_nan());
        match folded {
            None => true,
            Some(Ok(_)) if any && !idle => true,
            Some(Ok(c)) => {
                let c = match if open { self.fitting(c, ty) } else { Ok(c) } {
                    Ok(c) => c,
                    Err(is) => {
                        let shown = self.show(ty);
                        self.error(value.span.start, format!("this is {is} for every number it can be given, which does not fit {shown}"));
                        self.notes.body.refused.push(value.span);
                        return false;
                    }
                };
                if plain || (picks && idle && (any || !placed)) {
                    self.comes_to(value, c);
                } else {
                    let span = value.span;
                    let of = std::mem::replace(value, Expr::error(span));
                    *value = Expr { kind: ExprKind::Known { number: c, idle, placed, of: Box::new(of) }, ty: is(ty), span };
                }
                true
            }
            Some(Err((number, op))) => {
                let wrapping = if idle { self.wrapping(value, &number, op, ty) } else { String::new() };
                let shown = self.show(ty);
                self.error(value.span.start, format!("{number} does not fit {shown}: a constant does not wrap{wrapping}"));
                self.notes.body.refused.push(value.span);
                false
            }
        }
    }

    /// A number that each instance has otherwise, as one of the type of its
    /// step: only the numbers that fit it are any instance's. Where none
    /// does, how far each is.
    fn fitting(&self, number: Const, ty: TyId) -> Result<Const, String> {
        let holds = self.types().ends(ty);
        let ends = match &number {
            Const::Int(n) => Ends::from(n.clone()),
            Const::Open(n) if self.types().is_int(ty) => n.ends(),
            _ => return Ok(number),
        };
        match (ends.outside(&holds), number) {
            (Some(is), _) => Err(is),
            (None, Const::Open(n)) => Ok(Const::Open(n.fitting(&holds))),
            (None, number) => Ok(number),
        }
    }

    /// How a constant that is meant to wrap is written, where its step gives
    /// a number that is none of its type: as the number it wraps to, or in a
    /// generic, where each instance has another, as what computes it in every
    /// one. Nothing where the type may be another there too, where no type is
    /// wide enough, and for the least of a signed type divided by -1.
    fn wrapping(&self, step: &Expr, number: &BigInt, op: &str, ty: TyId) -> String {
        let shown = self.show(ty);
        let (bits, signed) = self.types().int(ty).unwrap_or((32, true));
        let generic = self.given_types();
        let shift = match &step.kind {
            ExprKind::Binary(BinOp::Shl, value, by) => Some([value, by].map(|side| {
                let text = side.span.text(self.source);
                let word = text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.'));
                if word {
                    text.to_string()
                } else {
                    format!("({text})")
                }
            })),
            _ => None,
        };
        match (generic, shift) {
            _ if op == "/" => String::new(),
            (None, Some(_)) if !signed => format!(". To drop the bits past it, write 0x{:x}:{shown}", wrap(number, bits, signed)),
            (None, _) => format!(". To wrap, write {}:{shown}", wrap(number, bits, signed)),
            (Some(true), _) => String::new(),
            (Some(false), Some([value, by])) => {
                let kept = |value: &str| format!("({value} & (~0:u{bits} >> {by})) << {by}");
                let kept = if signed { format!("({}) as {shown}", kept(&format!("({value} as u{bits})"))) } else { kept(&value) };
                format!(". To drop the bits past it, write {kept}")
            }
            (Some(false), None) => {
                let up = !signed && op != "-";
                let wide = match bits {
                    0..=32 if up => "u64",
                    0..=32 => "i64",
                    64 if up => "u128",
                    _ => return String::new(),
                };
                format!(". To wrap, compute it in {wide} and write to {shown} after it")
            }
        }
    }

    /// An exact result as a constant of a type, or the number that does not
    /// fit. Of a type parameter it is the number, as a constant does not
    /// wrap: an instance whose type does not hold it says so.
    fn int_result<'o>(&self, value: BigInt, ty: TyId, op: &'o str) -> Result<Const, (BigInt, &'o str)> {
        if self.types().param(ty).is_some() || consts::int_fits(self.types(), &value, ty) {
            Ok(Const::Int(value))
        } else {
            Err((value, op))
        }
    }

    // ------------------------------------------------------------- expressions

    /// An expression's type, from its operands up. After it, `self.branches`
    /// says what is assigned where a condition is true and where it is
    /// false, if the two differ (`&&`, `||`, `!`).
    pub fn infer(&mut self, id: ExprId) -> Expr {
        // (what is inferred by itself takes nothing from a place)
        let took = self.took;
        self.deeper(1);
        // (what is given no layout gives none of a receiver's on)
        let alone_first = std::mem::take(&mut self.alone_first);
        // (parentheses around an operand are around the operand still)
        let operand = std::mem::take(&mut self.operand);
        self.operand = operand && matches!(self.ast.expr(id).kind, ast::ExprKind::Paren(_));
        let began = self.said_so_far();
        let mut value = self.infer_unseen(id);
        self.reason_given(id, &value, began);
        self.operand = false;
        // Only the next operand of an operator is held to the float of a
        // refused meeting: anywhere else it is refused, and no more
        if !operand && matches!(value.kind, ExprKind::AtFloat) {
            value = Expr::error(value.span);
        }
        self.alone_first = alone_first;
        self.shallower(1);
        self.took = took;
        if !self.notes.body.own_types.is_empty() {
            // (looked at again, it has the type it is found to have now)
            self.notes.body.own_types.remove(&value.span);
        }
        self.saw(id, &value);
        if let Ty::Is(ty) = value.ty {
            self.addressed |= self.types().holds_address(ty);
        }
        // (what a global's value is asked, once it is all checked)
        if self.global_value.is_some() {
            self.saw_zero(id, &value);
        }
        value
    }

    /// How much was said so far, and how many values were of something that
    /// is refused where it is declared.
    pub(super) fn said_so_far(&self) -> (usize, u32) {
        (self.diagnostics.len(), self.heard.1)
    }

    /// Whether a type is refused, in which case what it is refused for is
    /// said where it is declared.
    pub(super) fn refused_there(&mut self, ty: TyId) -> bool {
        self.heard.1 += ty.is_error() as u32;
        ty.is_error()
    }

    /// A value that is refused has its reason said since it `began`, in it
    /// or by what it is a part of. Where neither is so by the end, that is
    /// said, as a mistake of the compiler's: whoever mends the other errors
    /// of the program would only then meet this one.
    pub(super) fn reason_given(&mut self, id: ExprId, value: &Expr, began: (usize, u32)) {
        // (an `if` whose type the one around it decides is not refused, and
        // neither is what the numbers of a generic decide)
        if !(value.is_error() || value.refused()) || value.unsure() || unsettled(value) || self.said_so_far() != began {
            return;
        }
        // (what a name is refused for is said where it is declared)
        if matches!(self.ast.expr(id).kind, ast::ExprKind::Ident(_)) {
            self.heard.1 += 1;
        } else {
            self.silent.push(super::check::Silent { at: self.ast.expr(id).span.start, within: self.heard.0, began: began.0 });
        }
    }

    /// In a global's value: whether what was inferred is zero, in its low
    /// 32 bits or exactly.
    #[inline(never)]
    fn saw_zero(&mut self, id: ExprId, value: &Expr) {
        let known = match &value.ty {
            Ty::Lit(set) => set.single(),
            Ty::Is(_) => value.known().map(|(known, _)| known),
        };
        let zero = match known {
            Some(Const::Int(n)) => (consts::low_bits(&n) as u32 == 0).then(|| n == BigInt::from(0)),
            Some(Const::Bool(b)) => (!b).then_some(true),
            Some(Const::Float(f)) => (f.value.trunc() == 0.0).then(|| f.value == 0.0 && f.value.is_sign_positive()),
            Some(Const::Open(_)) | None => None,
        };
        if let Some(exact) = zero {
            self.zeros.insert(id.0, exact);
        }
    }

    /// (This and `infer` are on the stack once for each level an expression
    /// nests, 2000 deep at most, so they keep nothing there: what an arm
    /// computes is computed in a function of its own that is not put in
    /// here, `#[inline(never)]`. docs/design/rust-compiler.md, "The stack".)
    fn infer_unseen(&mut self, id: ExprId) -> Expr {
        let ast = self.ast;
        let e = ast.expr(id);
        let span = e.span;
        match &e.kind {
            ast::ExprKind::Paren(inner) => return self.infer_paren(*inner, span),
            ast::ExprKind::Binary { op, lhs, rhs } if self.function_named(*lhs).or(self.function_named(*rhs)).is_some() => {
                return self.function_operand(*op, *lhs, *rhs, span);
            }
            ast::ExprKind::Binary { op: op @ (BinOp::And | BinOp::Or), lhs, rhs } => return self.infer_logic(*op, *lhs, *rhs, span),
            ast::ExprKind::Unary { op: UnOp::Not, operand } => return self.infer_not(*operand, span),
            _ => {}
        }
        self.said = None;
        let value = self.infer_plain(id);
        self.said_branches(matches!(value.kind, ExprKind::Compare(..) | ExprKind::IsNone { .. }));
        value
    }

    /// A comparison says something of its operands where it holds, and
    /// where it does not: the two paths after it. Nothing else does.
    #[inline(never)]
    fn said_branches(&mut self, comparison: bool) {
        self.branches = None;
        if comparison {
            std::mem::swap(&mut self.branches, &mut self.said);
        }
        self.said = None;
    }

    #[inline(never)]
    fn infer_tuple_index(&mut self, expr: ExprId, index: &ast::Name, span: Span) -> Expr {
        let value = self.infer(expr);
        self.tuple_index(value, index, span)
    }

    #[inline(never)]
    fn infer_index(&mut self, expr: ExprId, index: ExprId, span: Span) -> Expr {
        let value = self.infer(expr);
        self.index(value, index, span)
    }

    /// What is written where a value is and has no type of its own, or is
    /// a capitalised name.
    #[inline(never)]
    fn no_value(&mut self, id: ExprId) -> Expr {
        let ast = self.ast;
        let e = ast.expr(id);
        let span = e.span;
        let what = match &e.kind {
            ast::ExprKind::TypeName(name) => return self.capitalised(name, span),
            ast::ExprKind::None => return self.none_alone(span.start, span),
            ast::ExprKind::Type(_) => "a type as an argument",
            _ => "this expression",
        };
        self.unsupported(span, what);
        Expr::error(span)
    }

    #[inline(never)]
    fn infer_paren(&mut self, inner: ExprId, span: Span) -> Expr {
        let mut value = self.infer(inner);
        if !matches!(value.kind, ExprKind::Const(_) | ExprKind::Local(..)) {
            let start = self.program.starts(&value);
            self.program.grouped.insert(span, start);
        }
        if self.casts.contains(&value.span) {
            self.casts.insert(span);
        }
        value.span = span;
        value
    }

    /// A capitalised name where a value is written: a variant of an enum
    /// is a value, and a type is none.
    fn capitalised(&mut self, name: &ast::Name, span: Span) -> Expr {
        match self.visible_symbol(name) {
            Some(Symbol::Type(_) | Symbol::Given) => return self.type_as_value(name, span),
            Some(Symbol::TypeFunc(id)) => {
                self.type_func_alone(id, span.start);
                return Expr::error(span);
            }
            Some(Symbol::Variant(of, index)) => return self.variant_value(of, index, span),
            // (what is wrong with it is said where it is imported)
            Some(Symbol::Other) => {
                self.heard.1 += 1;
                return Expr::error(span);
            }
            _ => {}
        }
        if self.lookup_symbol(name).is_none() {
            // (a variant of an enum that is left out: that is its one error)
            if self.module_at(name.span.start).left_out.contains(name.text.as_str()) {
                self.heard.1 += 1;
                return Expr::error(span);
            }
            if self.lookup_nested(name).is_none() {
                let message = self.unknown_identifier(&name.text, span.start);
                self.error(span.start, message);
                return Expr::error(span);
            }
        }
        self.unsupported(span, "a capitalised name as a value");
        Expr::error(span)
    }

    /// A type's name where a value is written: no value, and an enum's
    /// says what its values are, also where the enum is refused.
    fn type_as_value(&mut self, name: &ast::Name, span: Span) -> Expr {
        let ty = self.named_type(name);
        let message = match self.enum_as_value(ty).or_else(|| self.refused_enum_as_value(name)) {
            Some(message) => message,
            None => format!("'{}' is a type; a type can only be passed for a comptime parameter", name.text),
        };
        self.error(span.start, message);
        Expr::error(span)
    }

    #[inline(never)]
    fn infer_not(&mut self, operand: ExprId, span: Span) -> Expr {
        let value = self.unary(UnOp::Not, operand, span);
        // (unary has inferred the operand, whose branches these are)
        if let Some((when_true, when_false)) = self.branches.take() {
            self.branches = Some((when_false, when_true));
        }
        value
    }

    /// `a && b`, `a || b`. The right side runs only where the left is true
    /// (`&&`) or false (`||`): what it assigns is assigned on that path.
    #[inline(never)]
    fn infer_logic(&mut self, op: BinOp, lhs: ExprId, rhs: ExprId, span: Span) -> Expr {
        // (a chain of `&&` is as deep as it is long: this holds the two
        // operands and what the left one decided, and the meeting of the
        // paths is `logic_meets`)
        let before = self.state.as_ref().map(|state| state.facts.clone());
        let a = self.infer(lhs);
        let decided = self.logic_right(op);
        let b = self.infer(rhs);
        self.logic_meets(op, decided, &before);
        self.binary(op, a, b, span)
    }

    /// After the left side of `&&` or `||`: the path on which the right
    /// side runs begins, and the one on which the left side decided is
    /// given.
    #[inline(never)]
    fn logic_right(&mut self, op: BinOp) -> super::check::Assigned {
        let (a_true, a_false) = self.take_branches();
        let (runs, decided) = if op == BinOp::And { (a_true, a_false) } else { (a_false, a_true) };
        self.state = runs;
        decided
    }

    /// After the right side: where the whole is true and where it is false.
    #[inline(never)]
    fn logic_meets(&mut self, op: BinOp, decided: super::check::Assigned, before: &Option<super::flow::Facts>) {
        let (b_true, b_false) = self.take_branches();
        let (when_true, when_false) = if op == BinOp::And {
            (b_true, self.either(decided, b_false, before))
        } else {
            (self.either(decided, b_true, before), b_false)
        };
        self.state = self.join(when_true.clone(), when_false.clone());
        self.branches = Some((when_true, when_false));
    }

    /// What is assigned where the condition just inferred is true, and where
    /// it is false.
    pub fn take_branches(&mut self) -> (super::check::Assigned, super::check::Assigned) {
        self.branches.take().unwrap_or_else(|| (self.state.clone(), self.state.clone()))
    }

    /// A number as it is written: every value its kind may be.
    #[inline(never)]
    fn number_literal(&mut self, id: ExprId) -> Expr {
        let e = self.ast.expr(id);
        let span = e.span;
        let literal = |c: Const, set: LitSet| Expr { kind: ExprKind::Const(c), ty: Ty::Lit(set), span };
        match &e.kind {
            ast::ExprKind::Int { negative, radix, digits } => {
                let value = consts::parse_int(*negative, *radix, digits);
                if !consts::in_literal_range(&value) {
                    self.error(span.start, consts::OUT_OF_RANGE);
                    return Expr::error(span);
                }
                literal(Const::Int(value.clone()), LitSet::int(value))
            }
            ast::ExprKind::Codepoint(c) => {
                let value = BigInt::from(*c);
                literal(Const::Int(value.clone()), LitSet::int(value))
            }
            ast::ExprKind::Float(text) => {
                let clean: String = text.chars().filter(|&c| c != '_').collect();
                let Ok(value) = clean.parse::<f64>() else {
                    self.unsupported(span, "this float literal");
                    return Expr::error(span);
                };
                let float = Float { value, text: Some(clean) };
                literal(Const::Float(float.clone()), LitSet::float(float))
            }
            _ => unreachable!("a number"),
        }
    }

    /// An operator on two operands, each inferred in its turn.
    #[inline(never)]
    fn infer_binary(&mut self, id: ExprId, op: BinOp, lhs: ExprId, rhs: ExprId, span: Span) -> Expr {
        if op.is_comparison() {
            return self.infer_comparison(id, op, lhs, rhs, span);
        }
        // (a chain of operators is as deep as it is long: this holds the
        // two operands and no more)
        self.operand = true;
        let a = self.infer(lhs);
        self.operand = true;
        let b = self.infer(rhs);
        self.comparing = None;
        self.hints.comparing(id);
        self.binary(op, a, b, span)
    }

    /// A comparison. Each side is the sum it is where it is computed: what
    /// the other side writes is not in it.
    #[inline(never)]
    fn infer_comparison(&mut self, id: ExprId, op: BinOp, lhs: ExprId, rhs: ExprId, span: Span) -> Expr {
        self.operand = true;
        let mut a = self.infer(lhs);
        let mut of_a = self.compared_side(&a);
        let since = self.made.get();
        self.operand = true;
        let mut b = self.infer(rhs);
        let mut of_b = self.compared_side(&b);
        // (a value whose type the numbers of a generic decide may be any
        // where it is compared: what it is compared with has a range there)
        let types = (a.ty(), b.ty());
        for (side, of_side, other) in [(&mut a, &mut of_a, types.1), (&mut b, &mut of_b, types.0)] {
            if side.unsure() && self.types().is_int(other) {
                *side = self.any_value(other, side.span);
                *of_side = self.compared_side(side);
            }
        }
        self.comparing = of_a.zip(of_b);
        self.hints.since = since;
        self.hints.comparing(id);
        self.binary(op, a, b, span)
    }

    /// `value: T`: the value, held to the type written on it.
    #[inline(never)]
    fn annotated(&mut self, expr: ExprId, ty: ast::TypeId, span: Span) -> Expr {
        let ty = self.resolve_type(ty);
        let value = self.check_to(expr, ty, "");
        self.strings_typed(&value);
        let mut value = self.closed(value);
        value.span = span;
        // A value refused the type written on it is of that type
        // all the same, and a part refused where it is
        if value.is_error() && !ty.is_error() {
            self.notes.body.refused.push(span);
            return Expr { kind: ExprKind::Error, ty: is(ty), span };
        }
        // (and so is one refused before the type was written on it)
        if value.refused() {
            self.notes.body.refused.push(span);
        }
        value
    }

    #[inline(never)]
    fn infer_call(&mut self, callee: ExprId, args: &'a [ast::Arg], span: Span) -> Expr {
        let value = self.call(callee, args, span);
        // (a call may store: only what computes a value alone does not, a
        // builtin, a type and a variant of an enum)
        let alone = matches!(
            value.kind,
            ExprKind::Builtin(..) | ExprKind::Tuple { .. } | ExprKind::Variant { .. } | ExprKind::Const(_) | ExprKind::Known { .. }
        );
        if !alone && !self.calls_view(callee) {
            self.stored();
            self.hints.called(self.state.as_ref().map(|state| state.facts.memory()));
        }
        value
    }

    /// Whether a call is `view(T, p)`, whose value is `p` or a part of it:
    /// no function of the program has the name.
    fn calls_view(&self, callee: ExprId) -> bool {
        let ast::ExprKind::Ident(name) = &self.ast.expr(callee).kind else { return false };
        Builtin::named(&name.text) == Some(Builtin::View)
            && self.lookup_nested(name).is_none()
            && !matches!(self.visible_symbol(name), Some(Symbol::Func(_) | Symbol::Generic(_) | Symbol::Other))
    }

    /// `value.name`.
    #[inline(never)]
    fn infer_field(&mut self, id: ExprId, expr: ExprId, name: &ast::Name, span: Span) -> Expr {
        if let Some(len) = self.length_below(expr, name) {
            return Expr { kind: ExprKind::Const(Const::from(len)), ty: is(TyId::U32), span };
        }
        let value = self.infer(expr);
        // A fill of a constant number that is only measured has
        // nothing to run: it is not written, and its length is one
        // constant (any other literal is computed, then dropped)
        let fill = name.text == "len" && matches!(self.ast.expr(self.ungrouped(expr)).kind, ast::ExprKind::Repeat { .. });
        let around = std::mem::replace(&mut self.measuring, fill);
        let value = self.field(value, name, span);
        self.measuring = around;
        if fill && matches!(value.kind, ExprKind::Const(_)) {
            self.notes.body.measured.insert(id);
        }
        value
    }

    fn infer_plain(&mut self, id: ExprId) -> Expr {
        let ast = self.ast;
        let e = ast.expr(id);
        let span = e.span;
        match &e.kind {
            ast::ExprKind::Int { .. } | ast::ExprKind::Codepoint(_) | ast::ExprKind::Float(_) => self.number_literal(id),
            ast::ExprKind::Bool(b) => Expr { kind: ExprKind::Const(Const::Bool(*b)), ty: is(TyId::BOOL), span },
            ast::ExprKind::Ident(name) => self.name(name),
            ast::ExprKind::Paren(inner) => self.infer_paren(*inner, span),
            ast::ExprKind::Unary { op: UnOp::Ref, operand } => self.reference(*operand, span, None),
            ast::ExprKind::Unary { op: UnOp::Mut, operand } => self.mut_literal(id, *operand),
            ast::ExprKind::Unary { op, operand } => self.unary(*op, *operand, span),
            ast::ExprKind::Str(bytes) => self.string(bytes, span),
            ast::ExprKind::Deref(operand) => self.deref(*operand, span),
            ast::ExprKind::Binary { op: BinOp::Coalesce, lhs, rhs } => self.coalesce(*lhs, *rhs, span),
            ast::ExprKind::Binary { op: op @ (BinOp::Eq | BinOp::Ne), lhs, rhs }
                if self.written_none(*lhs).or(self.written_none(*rhs)).is_some() =>
            {
                self.none_compared(*op, *lhs, *rhs, span)
            }
            ast::ExprKind::Binary { op, lhs, rhs } => self.infer_binary(id, *op, *lhs, *rhs, span),
            ast::ExprKind::Cast { expr, how, ty } => self.cast(*expr, *how, *ty, span),
            ast::ExprKind::Annotation { expr, ty } => self.annotated(*expr, *ty, span),
            ast::ExprKind::Call { callee, args } => self.infer_call(*callee, args, span),
            ast::ExprKind::Field { expr, name } => self.infer_field(id, *expr, name, span),
            ast::ExprKind::TupleIndex { expr, index } => self.infer_tuple_index(*expr, index, span),
            ast::ExprKind::Pun { expr, prim } => self.type_view(*expr, prim, span),
            ast::ExprKind::Index { expr, index } => self.infer_index(*expr, *index, span),
            ast::ExprKind::Range { expr, from, to } => self.range(*expr, *from, *to, span),
            ast::ExprKind::Tuple(args) => self.tuple_literal(args, span, None),
            ast::ExprKind::Array(elements) => self.array_literal(elements, span, None),
            ast::ExprKind::Repeat { value, count } => self.repeat(*value, *count, span, None),
            ast::ExprKind::Sizeof(ty) => self.sizeof(*ty, span),
            ast::ExprKind::If { branches, else_block } => self.if_value(branches, *else_block, span, None),
            // `()`: the one value of its type, which is no register (a
            // tuple literal of no parts, each of them a constant)
            ast::ExprKind::Unit => {
                let kind = ExprKind::Tuple { parts: Vec::new(), order: None, literal: Some(Vec::new()), constants: true };
                Expr { kind, ty: is(TyId::UNIT), span }
            }
            _ => self.no_value(id),
        }
    }

    /// The function of the module an expression names, in parentheses or
    /// not. It has no value: an operator and a cast say so of it.
    fn function_named(&self, e: ExprId) -> Option<hir::FuncId> {
        let mut e = self.ast.expr(e);
        while let ast::ExprKind::Paren(inner) = &e.kind {
            e = self.ast.expr(*inner);
        }
        let ast::ExprKind::Ident(name) = &e.kind else { return None };
        // (nor has a comptime function parameter, which says so where it is read)
        match self.symbol_named(name) {
            Some(Symbol::Func(id)) if self.given_func(name).is_none() => Some(id),
            _ => None,
        }
    }

    /// Whether an argument is what a generic is given for a comptime
    /// parameter: a type, or a function's name.
    pub(super) fn names_no_value(&self, e: ExprId) -> bool {
        self.reads_as_type(e) || self.function_named(e).is_some()
    }

    /// The arguments that are values: a generic is also given types and
    /// functions, which are none.
    fn values_given(&self, args: &[ast::Arg], generic: bool) -> Vec<ExprId> {
        args.iter().filter_map(|arg| arg.value).filter(|&arg| !generic || !self.names_no_value(arg)).collect()
    }

    /// The same of a call that is refused before it is checked, but for the
    /// comptime arguments that were read for it (`receiver_type`): what
    /// they are refused for is said, and none is read again.
    fn values_unread(&mut self, args: &[ast::Arg], generic: bool, comptime: Option<super::generics::Written>) -> Vec<ExprId> {
        let read = self.read_for_call(comptime);
        self.values_given(args, generic).into_iter().filter(|arg| !read.contains(arg)).collect()
    }

    /// An operator with a function's name for an operand.
    #[inline(never)]
    fn function_operand(&mut self, op: BinOp, lhs: ExprId, rhs: ExprId, span: Span) -> Expr {
        let text = op.text();
        let mut shown = Vec::new();
        let mut name = None;
        let mut refused = false;
        for side in [lhs, rhs] {
            let at = self.ast.expr(side).span.start;
            let ty = match self.function_named(side) {
                Some(id) => {
                    let func = &self.funcs[id.0 as usize];
                    name.get_or_insert(func.name.clone());
                    self.show(func.ty)
                }
                None => {
                    let value = self.infer(side);
                    self.take_branches();
                    if value.is_error() {
                        refused = true;
                        continue;
                    }
                    if self.is_bool(&value.ty) && matches!(op, BinOp::And | BinOp::Or) {
                        continue;
                    }
                    self.show_ty(&value.ty)
                }
            };
            if matches!(op, BinOp::And | BinOp::Or) {
                self.error(at, format!("operand of '{text}' must be bool, not {ty}"));
            }
            shown.push(ty);
        }
        if let ([left, right], false, Some(name), false) = (shown.as_slice(), refused, name, matches!(op, BinOp::And | BinOp::Or)) {
            self.error(
                span.start,
                format!("'{text}' cannot be applied to {left} and {right}: '{name}' is a function, which has no run-time value yet"),
            );
        }
        refused_operator(op, span)
    }

    #[inline(never)]
    pub(super) fn name(&mut self, name: &ast::Name) -> Expr {
        let span = name.span;
        if self.lookup_nested(name).is_some() && !self.bound_here(name) {
            self.error(span.start, format!("'{}' is a nested function: it can only be called", name.text));
            return Expr::error(span);
        }
        // In a signature, a parameter of it has no value to read: what
        // names one is no constant, which the type that reads it says
        // (but for a comptime one, which is what it is given)
        if self.given_number(name).is_none() && self.signature_param(name).is_some() {
            self.unsaid = true;
            return Expr::error(span);
        }
        if let Some((_, local)) = self.assigned_root.filter(|(at, _)| *at == span.start) {
            let ty = self.locals[local.0 as usize].ty;
            return self.read_place(Place::Local(local), ty, span);
        }
        if let Some(binding) = self.lookup_local(name) {
            let local = binding.local;
            let ty = self.locals[local.0 as usize].ty;
            return self.read_place(Place::Local(local), ty, span);
        }
        // A def whose value names something is not written out where it
        // is used: it stays its name, and a variable that was refused the
        // name is what the name reads
        if let Some(Symbol::Def(id)) = self.visible_symbol(name) {
            if self.def_named.get(&id).copied().unwrap_or(true) {
                if let Some((local, _)) = self.behind(name) {
                    // (a def whose value is refused is refused where it is
                    // named, as its value put in would be)
                    self.def_value(id);
                    if self.def_refused.contains(&id) {
                        return Expr::error(span);
                    }
                    let ty = self.locals[local.0 as usize].ty;
                    return self.read_place(Place::Local(local), ty, span);
                }
            }
        }
        match self.visible_symbol(name) {
            // A type's number is a constant, which neither a global nor a
            // function is: the type that reads it says so. (In a body a
            // global has its type, and the length of an array it holds is
            // a constant: `[g.len]u8`.)
            Some(Symbol::Global(_)) if self.of_type() && (self.declaring || self.constant) => {
                self.unsaid = true;
                Expr::error(span)
            }
            Some(Symbol::Func(_) | Symbol::Generic(_)) if self.of_type() => {
                self.unsaid = true;
                Expr::error(span)
            }
            Some(Symbol::Global(id)) => {
                let ty = self.globals[id.0 as usize].ty;
                self.read_place(Place::Global(id), ty, span)
            }
            Some(Symbol::Def(id)) => {
                // Its value is put in here, unless the body takes in too
                // much with it
                if !self.take(Take::Def(id), span.start) {
                    return Expr::error(span);
                }
                match self.def_value(id) {
                    Some(mut value) => {
                        // (nothing is wrong with another module where its
                        // number does not do here: it is said here)
                        if self.is_here(self.ast.expr(self.def_exprs[id]).span.start) {
                            value.span = span;
                        } else {
                            value.place(span);
                        }
                        value
                    }
                    None => Expr::error(span),
                }
            }
            Some(Symbol::Number) => self.number_named(name, span).unwrap_or_else(|| Expr::error(span)),
            Some(Symbol::Func(_)) => {
                let message = match self.given_func(name) {
                    None => {
                        "a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter"
                    }
                    Some(_) => "a comptime function parameter: it can only be called, or passed on for a comptime function parameter",
                };
                self.error(span.start, format!("'{}' is {message}", name.text));
                Expr::error(span)
            }
            Some(Symbol::Generic(generic)) => {
                if !self.generics[generic].contested {
                    self.error(span.start, format!("generic function '{}' must be called", name.text));
                }
                Expr::error(span)
            }
            Some(Symbol::Type(_) | Symbol::Given) => self.type_as_value(name, span),
            Some(Symbol::TypeFunc(id)) => {
                self.type_func_alone(id, span.start);
                Expr::error(span)
            }
            Some(Symbol::Variant(of, index)) => self.variant_value(of, index, span),
            Some(Symbol::Data(id)) => self.data_name(id, span),
            Some(Symbol::Other) => Expr::error(span),
            None if is_primitive(&name.text) => {
                self.error(span.start, format!("'{}' is a type; a type can only be passed for a comptime parameter", name.text));
                Expr::error(span)
            }
            None => {
                // (a global that a constant does not see is unknown there,
                // and no other name is meant)
                let message = match self.lookup_symbol(name) {
                    Some(Symbol::Global(_)) => format!("unknown identifier '{}'", name.text),
                    _ => self.unknown_identifier(&name.text, span.start),
                };
                self.error(span.start, message);
                Expr::error(span)
            }
        }
    }

    /// A call of a name that is a value: no value is a function.
    fn call_of_value(&mut self, name: &ast::Name, args: &[ast::Arg], span: Span) -> Expr {
        let value = self.name(name);
        if let Some(call) = self.call_of_func_value(&value.ty, Some(&name.text), args, span) {
            return call;
        }
        if !value.is_error() {
            let shown = self.show_ty(&value.ty);
            self.error(name.span.start, format!("cannot call non-function type: {shown}"));
        } else {
            self.heard.1 += 1;
            // (a call is no constant, whatever is called)
            self.unsaid |= self.of_type();
        }
        Expr::error(span)
    }

    /// A call of a value of a function type, which nothing compiles
    /// (reference, Function Types and Pointers). What it takes and gives is
    /// known all the same. None for what is no such value.
    fn call_of_func_value(&mut self, ty: &Ty, name: Option<&str>, args: &[ast::Arg], span: Span) -> Option<Expr> {
        let Ty::Is(ty) = *ty else { return None };
        let (params, results) = self.types().signature(ty)?;
        let (params, results) = (params.clone(), results.clone());
        let shown = self.types().show_signature(&params, &results);
        self.error(
            span.start,
            format!("calling a function value is not supported yet: only a function named directly, or a comptime function parameter (comptime f: {shown}), can be called"),
        );
        let refused = Expr { kind: ExprKind::Error, ty: is(self.result_of(&results)), span };
        if !args.iter().all(|a| a.name.is_none() && a.value.is_some()) {
            self.error(span.start, format!("'{}' takes positional arguments", name.unwrap_or("a function")));
            self.arguments_alone(args);
            return Some(refused);
        }
        if params.len() != args.len() {
            let name = name.map_or(String::new(), |name| format!("'{name}' "));
            let s = if params.len() == 1 { "" } else { "s" };
            self.error(span.start, format!("{name}expected {} argument{s}, got {}", params.len(), args.len()));
        }
        for (i, (arg, param)) in args.iter().zip(&params).enumerate() {
            self.check_to(arg.value.unwrap(), param.ty, &format!("argument {}: ", i + 1));
        }
        Some(refused)
    }

    /// A variable read. A local has to have a value on every path to here,
    /// which is said once, at its first such read.
    pub fn read_place(&mut self, place: Place, ty: TyId, span: Span) -> Expr {
        match place {
            Place::Local(local) => {
                self.reads(local);
                if !self.assigned(local) {
                    match &mut self.pending {
                        // (a deferred call reads it where its block is left)
                        Some(pending) => pending.push((local, span.start)),
                        None => {
                            self.unassigned(local, span.start, "reading it");
                            self.assign(local);
                        }
                    }
                }
                // (the registers have their numbers from here on, so that
                // each write after this is said of them)
                self.register(local, 0);
                let when = self.now();
                self.narrowed(Expr { kind: ExprKind::Local(local, when), ty: is(ty), span })
            }
            Place::Global(global) => {
                let when = self.now();
                Expr { kind: ExprKind::Global(global, when), ty: is(ty), span }
            }
        }
    }

    /// The message for a name nothing declares: a variable of a block that
    /// has ended, or the nearest name there is.
    pub fn unknown_identifier(&self, name: &str, at: u32) -> String {
        // (a type is read before anything has a name to offer, and a
        // signature is offered what is declared above its function)
        let declaring = self.declaring && self.of_type();
        if declaring && self.applied.typing {
            return format!("unknown identifier '{name}'");
        }
        if let Some(unseen) = self.unseen_name(name, at) {
            return unseen;
        }
        for scope in self.scopes.iter().rev() {
            if let Some((_, at)) = scope.ended.iter().find(|(n, _)| n == name) {
                let (line, col) = self.sources.line_col(*at);
                return format!("unknown identifier '{name}': the let at {line}:{col} is seen to the end of its block only");
            }
        }
        if let Some(of) = self.variant_not_imported(name, at).filter(|_| self.number_at.is_none()) {
            return format!("unknown identifier '{name}': {of}");
        }
        let capital = |n: &str| n.starts_with(|c: char| c.is_ascii_uppercase());
        let mut best: Option<&str> = None;
        let mut best_distance = 3;
        // What a body sees, from the block it is in outwards and through
        // the functions around a nested one: each block's functions, then
        // its variables, in the order declared, a name once
        let mut locals: Vec<&str> = Vec::new();
        let levels = std::iter::once(&self.scopes).chain(self.outer.iter().rev().map(|outer| &outer.scopes));
        for scopes in levels {
            for scope in scopes.iter().rev() {
                // (a block's functions are declared before its statements are read)
                let mut declared: Vec<(u32, &str)> = scope.funcs.iter().map(|f| (f.at, f.name.as_str())).collect();
                // (a variable refused a def's name is declared all the same)
                let mut behind = scope.behind.iter().map(|b| (b.at, b.name.as_str())).peekable();
                for binding in &scope.names {
                    while let Some(hidden) = behind.next_if(|hidden| hidden.0 < binding.at) {
                        declared.push(hidden);
                    }
                    declared.push((binding.at, binding.name.as_str()));
                }
                declared.extend(behind);
                // (a name has the place it was first given)
                for (_, name) in declared {
                    if !locals.contains(&name) {
                        locals.push(name);
                    }
                }
            }
        }
        // (and what a generic is given has a name as its other parameters do)
        let locals = locals.into_iter().chain(self.given_values()).filter(|_| !declaring);
        // (a constant sees what is declared above it, a function too, and
        // the value of a data the data that has one)
        let seen = |symbol: &Symbol, declared: u32| match symbol {
            _ if declaring => declared < self.signing,
            Symbol::Func(_) | Symbol::Generic(_) => !self.constant || declared < at,
            Symbol::Data(id) => !matches!(self.datas[*id], super::memory::DataState::Pending),
            _ => true,
        };
        let module = self
            .module_at(at)
            .names
            .iter()
            .filter(|n| self.offered_symbol((n.name.as_str(), at)).is_some() && seen(&n.symbol, n.at))
            .map(|n| n.name.as_str());
        for candidate in locals.chain(module) {
            // (an import that has no name of its own is called by none, and
            // is named as the import writes it)
            let candidate = candidate.strip_prefix('%').unwrap_or(candidate);
            if capital(candidate) != capital(name) {
                continue;
            }
            let distance = edit_distance(name, candidate);
            if distance < best_distance {
                best_distance = distance;
                best = Some(candidate);
            }
        }
        match best {
            Some(similar) => format!("unknown identifier '{name}' — did you mean '{similar}'?"),
            None => format!("unknown identifier '{name}'"),
        }
    }

    /// `mut literal` with no type asked for. In the value of a `data` it is
    /// the literal: a string is a copy of its own, and an array is laid out
    /// apart where the set it is in has the type of an address.
    #[inline(never)]
    fn mut_literal(&mut self, id: ExprId, operand: ExprId) -> Expr {
        if let Some(cell) = self.cell_outside(id, None) {
            return cell;
        }
        let ast = self.ast;
        let literal = ast.expr(self.ungrouped(operand));
        if let ast::ExprKind::Str(bytes) = &literal.kind {
            return self.string_copy(bytes, literal.span);
        }
        if matches!(ast.expr(self.addressed(operand)).kind, ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. }) {
            self.notes.body.written_mut.insert(ast.expr(operand).span, id);
        }
        // (also where its type is written on it, a `*mut [2]u8`)
        self.covering += 1;
        let value = self.infer(operand);
        self.covering -= 1;
        value
    }

    #[inline(never)]
    fn unary(&mut self, op: UnOp, operand: ExprId, span: Span) -> Expr {
        let a = self.infer(operand);
        if a.is_error() {
            return Expr::unknown(&[a], span);
        }
        // (a brand is compared, never computed with)
        if self.brand_ty(&a.ty).is_some() {
            let text = match op {
                UnOp::Not => "!",
                UnOp::Neg => "-",
                _ => "~",
            };
            self.brand_unary(text, &a, span);
            return if op == UnOp::Not { Expr { kind: ExprKind::Error, ty: is(TyId::BOOL), span } } else { Expr::error(span) };
        }
        if op != UnOp::Not && self.param_of(&a.ty).is_some() {
            return self.param_unary(op, a, span);
        }
        let shown = self.shown_type(&a);
        match op {
            UnOp::Not => {
                if !self.is_bool(&a.ty) {
                    self.error(a.span.start, format!("operand of '!' must be bool, not {shown}"));
                    // (refused, it is a bool all the same)
                    return Expr { kind: ExprKind::Error, ty: is(TyId::BOOL), span };
                }
                Expr { kind: ExprKind::Not(Box::new(a)), ty: is(TyId::BOOL), span }
            }
            UnOp::Neg | UnOp::Complement => {
                let negate = op == UnOp::Neg;
                let ty = match &a.ty {
                    Ty::Lit(LitSet::Ints(values)) => {
                        let values = dedup(values.iter().map(|v| if negate { -v } else { -v - BigInt::one() }));
                        if !values.iter().all(consts::in_literal_range) {
                            self.error(span.start, consts::OUT_OF_RANGE);
                            return Expr::error(span);
                        }
                        Ty::Lit(LitSet::Ints(values))
                    }
                    Ty::Lit(LitSet::Floats(values)) if negate => Ty::Lit(LitSet::Floats(dedup(values.iter().map(negated)))),
                    Ty::Is(ty) if self.types().is_int(*ty) || (negate && self.types().is_float(*ty)) => is(self.program.types.base(*ty)),
                    _ => {
                        let message =
                            if negate { format!("'-' needs a number, not {shown}") } else { format!("'~' needs an integer, not {shown}") };
                        self.error(span.start, message);
                        return Expr::error(span);
                    }
                };
                // The negation of a written number is the number of the
                // other sign, also of one that a def names (of one in
                // parentheses, or computed, it is computed)
                if let (true, Ty::Lit(_), ExprKind::Const(number)) = (negate, &ty, &a.kind) {
                    let written = self.written_number(operand);
                    match number {
                        Const::Float(f) => {
                            let float = if written { negated(f) } else { Float::exact(-f.value) };
                            let ty = Ty::Lit(LitSet::Floats(vec![float.clone()]));
                            return Expr { kind: ExprKind::Const(Const::Float(float)), ty, span };
                        }
                        Const::Int(n) if written => return Expr { kind: ExprKind::Const(Const::Int(-n)), ty, span },
                        _ => {}
                    }
                }
                let kind = if negate { ExprKind::Neg(Box::new(a)) } else { ExprKind::Complement(Box::new(a)) };
                let mut value = Expr { kind, ty, span };
                if matches!(value.ty, Ty::Is(_)) && !self.fold(&mut value) {
                    return Expr::error(span);
                }
                value
            }
            UnOp::Ref | UnOp::Mut => unreachable!(),
        }
    }

    /// `x op= e`: the right side meets the type of `x`, and a shift's count
    /// keeps its own.
    pub fn compound(&mut self, op: BinOp, target: Expr, ty: TyId, value: ExprId, span: Span) -> Expr {
        // (it reads the variable before it writes it)
        let written = ty;
        let optional = self.types().present(ty).is_some();
        let target = if optional { self.resolved_first(target, span.start, &format!("use '{}=' on", op.text())) } else { target };
        let ty = self.types().there(ty);
        // (a brand computes with nothing)
        if self.brand_ty(&is(ty)).is_some() && self.written_none(value).is_none() {
            let value = self.infer(value);
            if !value.is_error() {
                self.brand_compound(op, &target, &value, span);
            }
            return Expr::error(span);
        }
        if self.types().param(ty).is_some() {
            return self.param_compound(op, target, ty, value, span);
        }
        // What the operator does not take is said of the variable, before
        // its value is looked at (an address says what moves it)
        if !self.types().is_pointer(ty) {
            if let Some(problem) = self.operand_problem(op, &is(ty)) {
                self.error(span.start, problem);
                self.infer(value);
                return Expr::error(span);
            }
        }
        if let Some(at) = self.written_none(value) {
            return self.none_to(at, span, ty, "");
        }
        // (the value is given to the variable's type, as in `x = x op e`)
        if !matches!(op, BinOp::Shl | BinOp::Shr | BinOp::Rotl | BinOp::Rotr) && self.string_as_number(value, ty, "").is_some() {
            return Expr::error(span);
        }
        let float = self.types().is_float(ty).then_some(ty);
        let float_to = std::mem::replace(&mut self.float_to, float);
        let value = self.infer(value);
        self.float_to = float_to;
        // (nor is a brand computed with on the right: a count says so, and
        // any other value is given to the variable's type, as in `x = x op e`)
        if self.brand_ty(&value.ty).is_some() {
            if matches!(op, BinOp::Shl | BinOp::Shr | BinOp::Rotl | BinOp::Rotr) {
                self.brand_count_of_shift(op, &target, &value, span);
            } else {
                self.coerce(value, ty, "");
            }
            return Expr::error(span);
        }
        // A struct, a tuple or an array has no operators, and neither has a
        // function type. (One on the right of a number's is a value that does
        // not meet the number's type.)
        let whole = self.is_compound(ty) || self.types().variants(ty).is_some() || self.types().signature(ty).is_some();
        if !value.is_error() && whole {
            let (left, right) = (self.show_ty(&target.ty), self.show_ty(&value.ty));
            self.error(span.start, format!("'{}=' cannot be applied to {left} and {right}", op.text()));
            return Expr::error(span);
        }
        let value = match op {
            BinOp::Shl | BinOp::Shr | BinOp::Rotl | BinOp::Rotr => {
                if self.count_of_param(op, &value) {
                    return Expr::error(span);
                }
                let integer = match &value.ty {
                    Ty::Is(count) => count.is_error() || self.types().is_int(*count) || self.types().param(*count).is_some(),
                    Ty::Lit(set) => set.is_int(),
                };
                if !integer {
                    let shown = self.show_ty(&value.ty);
                    self.error(value.span.start, format!("'{}=' needs an integer count, not {shown}", op.text()));
                    return Expr::error(span);
                }
                value
            }
            _ if self.types().is_number(ty) || self.types().is_bool(ty) => {
                // The value is the variable's, and then a divisor: no zero
                let written = value.clone();
                let value = self.coerce(value, ty, "");
                let divides = matches!(op, BinOp::Div | BinOp::Rem);
                if divides && !value.is_error() && self.zero_divisor(&format!("{}=", op.text()), None, &written, Some(ty)) {
                    return Expr::error(span);
                }
                // (the operator is given the range it has by itself, as in
                // the plain form: that of the variable's type may be more)
                match self.operand(&written).range {
                    Some(own) if !value.is_error() => Expr { ty: is(self.below(ty, Some(own))), ..value },
                    _ => value,
                }
            }
            _ => value,
        };
        if target.is_error() {
            // The variable was refused: a count is still one, and where
            // the variable's type is not known, it is no negative one
            if matches!(op, BinOp::Shl | BinOp::Shr | BinOp::Rotl | BinOp::Rotr) && !value.is_error() {
                let of = (!ty.is_error()).then(|| self.program.types.base(ty)).filter(|ty| self.types().is_int(*ty));
                self.count_problem(&value, of, span.start);
            }
            return Expr::error(span);
        }
        let around = self.compounding.replace(written);
        let result = self.binary(op, target, value, span);
        self.compounding = around;
        // The result has to fit a range the place's type carries, as in
        // the plain `x = x op v`
        if let (Ty::Is(given), true) = (&result.ty, self.types().bound(ty).is_some()) {
            if !result.is_error() && self.types().is_int(*given) && !self.types().widens(*given, ty) {
                let (from, to) = (self.show(*given), self.show(ty));
                self.error(span.start, format!("cannot assign {from} to {to} (the result of '{}=')", op.text()));
                return Expr::error(span);
            }
        }
        self.coerce(result, ty, "")
    }

    /// A count known here, typed or not, is at least 0 and below the width
    /// of the type that is shifted, where that is known: a constant, or a
    /// length that something runs for. Says so.
    pub(super) fn count_problem(&mut self, count: &Expr, of: Option<TyId>, at: u32) -> bool {
        let bits = of.and_then(|ty| self.types().int(ty)).map(|(bits, _)| bits);
        let Some((count, negative)) = self.count_outside(count, bits, bits) else { return false };
        let message = match (negative, of, bits) {
            (false, Some(ty), Some(bits)) => format!("shift count {count} is not below the width of {}, {bits} bits", self.show(ty)),
            _ => format!("shift count {count} is negative"),
        };
        self.error(at, message);
        true
    }

    /// A count known here that is negative, or not below a number of bits:
    /// as an error says it, and whether it is negative. Where each instance
    /// has another, one that none has right, for the most bits that may be
    /// shifted.
    pub(super) fn count_outside(&self, count: &Expr, bits: Option<u16>, most: Option<u16>) -> Option<(String, bool)> {
        let counts: Vec<BigInt> = match (&count.ty, count.known()) {
            (Ty::Lit(LitSet::Ints(counts)), _) => counts.clone(),
            (_, Some((Const::Int(count), _))) => vec![count],
            (_, Some((Const::Open(count), _))) => {
                let ends = count.ends();
                let is = ends.outside(&Ends { least: Some(BigInt::zero()), most: most.map(|bits| BigInt::from(bits - 1)) })?;
                let negative = ends.most.is_some_and(|most| most.is_negative());
                return Some((format!("is {is} for every number it can be given, which"), negative));
            }
            _ => Vec::new(),
        };
        let past = |count: &&BigInt| count.is_negative() || bits.is_some_and(|bits| **count >= BigInt::from(bits));
        counts.iter().find(past).map(|count| (count.to_string(), count.is_negative()))
    }

    /// An operator on two operands. One of them that is a refused meeting
    /// of a float and an integer is held to the float's type, and what is
    /// computed from it is refused as it is.
    #[inline(never)]
    pub fn binary(&mut self, op: BinOp, a: Expr, b: Expr, span: Span) -> Expr {
        let held = matches!(a.kind, ExprKind::AtFloat) || matches!(b.kind, ExprKind::AtFloat);
        let value = self.binary_of(op, a, b, span);
        match value.ty {
            Ty::Is(ty) if held && !value.refused() && !ty.is_error() => {
                let kind = if ty == TyId::BOOL { ExprKind::Error } else { ExprKind::AtFloat };
                Expr { kind, ty: is(ty), span }
            }
            _ => value,
        }
    }

    fn binary_of(&mut self, op: BinOp, a: Expr, b: Expr, span: Span) -> Expr {
        let value = self.binary_operator(op, a, b, span);
        if value.is_error() && op.is_test() {
            return self.typed_unknown(&[value], TyId::BOOL, span);
        }
        value
    }

    fn binary_operator(&mut self, op: BinOp, a: Expr, b: Expr, span: Span) -> Expr {
        if matches!(op, BinOp::And | BinOp::Or) {
            // Each operand is a bool, which is said of each that is not;
            // the whole is one whatever they are
            let mut refused = false;
            for side in [&a, &b] {
                if side.is_error() {
                    refused = true;
                } else if !self.is_bool(&side.ty) {
                    let (shown, tested) = (self.show_ty(&side.ty), self.brand_tested(side));
                    self.error(side.span.start, format!("operand of '{}' must be bool, not {shown}{tested}", op.text()));
                    refused = true;
                }
            }
            if refused {
                return Expr::unknown(&[a, b], span);
            }
            let kind = if op == BinOp::And { ExprKind::And(Box::new(a), Box::new(b)) } else { ExprKind::Or(Box::new(a), Box::new(b)) };
            return Expr { kind, ty: is(TyId::BOOL), span };
        }
        let (a, b) = (self.no_none(a), self.no_none(b));
        if a.is_error() || b.is_error() {
            return Expr::unknown(&[a, b], span);
        }
        // (a brand is compared, never computed with)
        if self.brand_ty(&a.ty).or(self.brand_ty(&b.ty)).is_some() {
            return self.brand_binary(op, a, b, span);
        }
        if self.param_of(&a.ty).or(self.param_of(&b.ty)).is_some() {
            return self.param_binary(op, a, b, span);
        }
        // (what a function type holds is no operand: it neither compares nor
        // is computed with)
        let has = |test: &dyn Fn(TyId) -> bool| [&a, &b].iter().any(|side| matches!(side.ty, Ty::Is(ty) if test(ty)));
        if has(&|ty| self.types().signature(ty).is_some()) && !has(&|ty| self.types().is_address(ty)) {
            let (left, right) = (self.show_ty(&a.ty), self.show_ty(&b.ty));
            self.error(span.start, format!("'{}' cannot be applied to {left} and {right}", op.text()));
            return Expr::error(span);
        }
        match op {
            BinOp::And | BinOp::Or => unreachable!("taken above"),
            BinOp::Coalesce => unreachable!("taken where it is written"),
            BinOp::Shl | BinOp::Shr | BinOp::Rotl | BinOp::Rotr => self.shift(op, a, b, span),
            _ => self.arithmetic(op, a, b, span),
        }
    }

    /// Arithmetic, bitwise operators and comparisons: the operands agree on
    /// a type, which an arithmetic or bitwise operator computes in.
    pub(super) fn arithmetic(&mut self, op: BinOp, a: Expr, b: Expr, span: Span) -> Expr {
        let text = op.text();
        let comparison = op.is_comparison();
        // Two bools are compared for being equal, and take `&`, `|` and `^`
        let on_bools = matches!(op, BinOp::Eq | BinOp::Ne | BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor);
        // (what is written with a pointer, a slice or a string says more)
        let (a, b) = match self.pointer_operands(op, a, b, span) {
            Ok(value) => return value,
            Err(operands) => *operands,
        };
        // Two values of one enum whose every variant is a unit variant are
        // compared by their tags, for being equal. An enum has no other
        // operator, and a comparison is a bool whatever it compares.
        let is_enum = |side: &Expr| matches!(side.ty, Ty::Is(ty) if self.types().variants(ty).is_some());
        if is_enum(&a) || is_enum(&b) {
            let one_enum = is_enum(&a) && is_enum(&b) && self.types().same(a.ty(), b.ty());
            if one_enum && matches!(op, BinOp::Eq | BinOp::Ne) && self.types().unit_variants(a.ty()) {
                return Expr { kind: ExprKind::Compare(op, Box::new(a), Box::new(b)), ty: is(TyId::BOOL), span };
            }
            let (left, right) = (self.show_ty(&a.ty), self.show_ty(&b.ty));
            let hint =
                if one_enum && matches!(op, BinOp::Eq | BinOp::Ne) { ": an enum with a payload is compared with if let" } else { "" };
            self.error(span.start, format!("'{text}' cannot be applied to {left} and {right}{hint}"));
            return Expr::error(span);
        }
        // A struct, a tuple or an array has no operators
        if [&a, &b].iter().any(|side| matches!(side.ty, Ty::Is(ty) if self.is_compound(ty))) {
            let (left, right) = (self.show_ty(&a.ty), self.show_ty(&b.ty));
            self.error(span.start, format!("'{text}' cannot be applied to {left} and {right}"));
            return Expr::error(span);
        }
        if self.is_bool(&a.ty) && self.is_bool(&b.ty) && on_bools {
            if comparison {
                return Expr { kind: ExprKind::Compare(op, Box::new(a), Box::new(b)), ty: is(TyId::BOOL), span };
            }
            let mut value = Expr { kind: ExprKind::Binary(op, Box::new(a), Box::new(b)), ty: is(TyId::BOOL), span };
            self.fold(&mut value);
            return value;
        }
        // What an operand may be
        for side in [&a, &b] {
            if let Ty::Is(ty) = &side.ty {
                if *ty == TyId::UNIT {
                    let (left, right) = (self.show_ty(&a.ty), self.show_ty(&b.ty));
                    self.error(span.start, format!("'{text}' cannot be applied to {left} and {right}"));
                    return Expr::error(span);
                }
                if !self.types().is_number(*ty) && !self.types().is_bool(*ty) {
                    self.unsupported(side.span, "an operator on this type");
                    return Expr::error(span);
                }
            }
        }
        if let Some(problem) = self.operand_problem(op, &a.ty).or_else(|| self.operand_problem(op, &b.ty)) {
            self.error(span.start, problem);
            return Expr::error(span);
        }
        // A bool agrees with a bool alone
        if self.is_bool(&a.ty) || self.is_bool(&b.ty) {
            let mut shown = [self.show_ty(&a.ty), self.show_ty(&b.ty)];
            shown.sort();
            self.error(span.start, format!("mismatched operands for '{text}': {} and {} (cast one side explicitly)", shown[0], shown[1]));
            return Expr::error(span);
        }
        // A literal divisor is tested for zero
        if matches!(op, BinOp::Div | BinOp::Rem) && self.zero_divisor(text, Some(&a), &b, None) {
            return Expr::error(span);
        }
        match (a.ty.clone(), b.ty.clone()) {
            (Ty::Lit(x), Ty::Lit(y)) => {
                if x.is_int() != y.is_int() {
                    let int = if x.is_int() { &a } else { &b };
                    self.error(int.span.start, format!("integer and float literals do not mix: {}", as_floats(int)));
                    return Expr::error(span);
                }
                if comparison {
                    // Two literal types default before they are compared
                    let (a, b) = (self.defaulted(a, Taken::Nothing), self.defaulted(b, Taken::Nothing));
                    if a.is_error() || b.is_error() {
                        return Expr::unknown(&[a, b], span);
                    }
                    return Expr { kind: ExprKind::Compare(op, Box::new(a), Box::new(b)), ty: is(TyId::BOOL), span };
                }
                let Some(set) = self.lift(op, &x, &y, span) else { return Expr::error(span) };
                Expr { kind: ExprKind::Binary(op, Box::new(a), Box::new(b)), ty: Ty::Lit(set), span }
            }
            (Ty::Is(ta), Ty::Is(tb)) => {
                let (ba, bb) = (self.program.types.base(ta), self.program.types.base(tb));
                // (of two names for one type, the left one's)
                let ty = if self.types().same(ba, bb) {
                    ba
                } else if self.types().widens(ba, bb) {
                    bb
                } else if self.types().widens(bb, ba) {
                    ba
                } else {
                    let types = self.types();
                    if types.is_int(ba) != types.is_int(bb) {
                        let (int, float) = if types.is_int(ba) { (&a, bb) } else { (&b, ba) };
                        let message = format!(
                            "an integer never becomes a float implicitly: write {} to {}",
                            self.cast_operand(int.span),
                            types.show(float)
                        );
                        self.error(int.span.start, message);
                        // The float's type is what the operator computes in
                        // all the same: the next operand is held to it
                        return if comparison { Expr::error(span) } else { Expr { kind: ExprKind::AtFloat, ty: is(float), span } };
                    }
                    let mut shown = [self.show(ta), self.show(tb)];
                    shown.sort();
                    let fix =
                        self.untyped_let(&a, bb).or_else(|| self.untyped_let(&b, ba)).unwrap_or("write a cast, as in x as T".to_string());
                    self.error(span.start, format!("mismatched operands for '{text}': {} and {} ({fix})", shown[0], shown[1]));
                    return Expr::error(span);
                };
                let operands = (self.operand(&a), self.operand(&b));
                let (a, b) = (self.agreed(a, ty), self.agreed(b, ty));
                let value = self.operator(op, a, b, ty, span);
                self.ranged(op, value, &operands.0, &operands.1)
            }
            (Ty::Is(concrete), Ty::Lit(set)) | (Ty::Lit(set), Ty::Is(concrete)) => {
                let literal_first = matches!(a.ty, Ty::Lit(_));
                let (mut literal, other) = if literal_first { (a, b) } else { (b, a) };
                let ty = self.program.types.base(concrete);
                if self.types().is_int(ty) && !set.is_int() {
                    let message = format!(
                        "float literal {} meets {}: write {} to {}",
                        set.show_written(),
                        self.show(ty),
                        self.cast_operand(other.span),
                        self.float_shown()
                    );
                    // (said at the integer, whichever side it is written on)
                    self.error(other.span.start, message);
                    return Expr::error(span);
                }
                // A literal that is no value of the type is refused, and
                // the operator computes in the type all the same
                let typed = |span: Span| Expr { kind: ExprKind::Error, ty: if comparison { is(TyId::BOOL) } else { is(ty) }, span };
                if let Some((at, message)) = self.literal_problem(&literal, &set, ty, Taken::Nothing) {
                    self.error(at, message);
                    // (of constants alone, it is a constant refused: that
                    // it is none is not said too)
                    if self.is_constant(&other) {
                        self.notes.body.refused.push(span);
                    }
                    return typed(span);
                }
                // (and for zero as the number it is in the type the operator
                // computes in)
                if matches!(op, BinOp::Div | BinOp::Rem) && !literal_first && self.zero_divisor(text, Some(&other), &literal, Some(ty)) {
                    return Expr::error(span);
                }
                if !self.settle(&mut literal, ty) {
                    // (a part of it refused: of constants alone, the same)
                    if self.is_constant(&other) {
                        self.notes.body.refused.push(span);
                    }
                    return typed(span);
                }
                let (of_literal, of_other) = (self.operand(&literal), self.operand(&other));
                let other = self.agreed(other, ty);
                let (a, b) = if literal_first { (literal, other) } else { (other, literal) };
                let value = self.operator(op, a, b, ty, span);
                let (of_a, of_b) = if literal_first { (of_literal, of_other) } else { (of_other, of_literal) };
                self.ranged(op, value, &of_a, &of_b)
            }
        }
    }

    /// A divisor of literal type excludes zero (reference 4.1): said where
    /// it does not. `computed_in`: the type the division is computed in,
    /// where the other operand has one; an `f32` rounds a literal to zero
    /// that an `f64` holds.
    pub(super) fn zero_divisor(&mut self, text: &str, divided: Option<&Expr>, divisor: &Expr, computed_in: Option<TyId>) -> bool {
        let message = match &divisor.ty {
            Ty::Lit(LitSet::Ints(values)) if values.iter().all(Zero::is_zero) => {
                // (a constant is computed where the program is compiled:
                // nothing is there to trap. What a variable is divided in
                // is none, which is said of it)
                if let Some(super::numbers::NumberAt { at, what, .. }) = self.number_at.clone() {
                    if divided.is_some_and(|divided| self.is_constant(divided)) {
                        self.error(at, format!("{what} divides by zero"));
                    } else {
                        self.unsaid = true;
                    }
                    return true;
                }
                format!("integer '{text}' by zero: it always traps")
            }
            Ty::Lit(LitSet::Ints(values)) if values.iter().any(Zero::is_zero) => format!("divisor of '{text}' may be zero"),
            Ty::Lit(LitSet::Floats(values)) => {
                let single = computed_in == Some(TyId::F32);
                let zero = |v: &Float| if single { v.to_f32() == 0.0 } else { v.value == 0.0 };
                if !values.iter().any(zero) {
                    return false;
                }
                format!("divisor of '{text}' may be zero")
            }
            _ => return false,
        };
        self.error(divisor.span.start, message);
        true
    }

    /// An operand as the type the operands agreed on.
    fn agreed(&mut self, mut value: Expr, ty: TyId) -> Expr {
        if value.ty() == ty {
            value
        } else if self.types().same(value.ty(), ty) {
            value.ty = is(ty);
            value
        } else {
            self.convert(Conversion::Widen, value, ty)
        }
    }

    /// An integer divided by a zero of its type traps where it runs, whatever
    /// it is computed from. (A length of 0 that something runs for is no
    /// constant.)
    pub(super) fn divided_by(&mut self, op: BinOp, divisor: &Expr) {
        let zero = match divisor.number() {
            Some(Const::Int(n)) => n.is_zero(),
            Some(Const::Open(n)) => self.types().is_whole(divisor.ty()) && Count::Open(n).is(0u32).may(),
            _ => false,
        };
        if zero && matches!(op, BinOp::Div | BinOp::Rem) {
            self.traps();
        }
    }

    /// An operator on two operands of one concrete type.
    fn operator(&mut self, op: BinOp, a: Expr, b: Expr, ty: TyId, span: Span) -> Expr {
        self.divided_by(op, &b);
        if op.is_comparison() {
            return Expr { kind: ExprKind::Compare(op, Box::new(a), Box::new(b)), ty: is(TyId::BOOL), span };
        }
        let mut value = Expr { kind: ExprKind::Binary(op, Box::new(a), Box::new(b)), ty: is(ty), span };
        if self.fold(&mut value) {
            value
        } else {
            Expr::error(span)
        }
    }

    /// An operator on two literal types: every result there may be.
    fn lift(&mut self, op: BinOp, x: &LitSet, y: &LitSet, span: Span) -> Option<LitSet> {
        if x.len() > MAX_VALUES || y.len() > MAX_VALUES {
            self.error(span.start, "too many values: write a type");
            return None;
        }
        let set = match (x, y) {
            (LitSet::Ints(xs), LitSet::Ints(ys)) => {
                let mut out = Vec::new();
                for x in xs {
                    for y in ys {
                        match consts::int_op(op, x, y) {
                            Ok(v) if consts::in_literal_range(&v) => {
                                if !out.contains(&v) {
                                    out.push(v);
                                }
                            }
                            Ok(_) | Err(Refused::OutOfRange) => {
                                self.error(span.start, consts::OUT_OF_RANGE);
                                return None;
                            }
                            Err(Refused::DivisionByZero) => {
                                match self.number_at.clone() {
                                    Some(super::numbers::NumberAt { at, what, .. }) => self.error(at, format!("{what} divides by zero")),
                                    None => self.error(span.start, format!("integer '{}' by zero: it always traps", op.text())),
                                }
                                return None;
                            }
                            Err(Refused::ShiftCount) => {
                                self.error(span.start, format!("shift count {y} is negative"));
                                return None;
                            }
                            Err(Refused::NotDefined) => {
                                self.unsupported(span, "this operator on literals");
                                return None;
                            }
                        }
                    }
                }
                LitSet::Ints(out)
            }
            (LitSet::Floats(xs), LitSet::Floats(ys)) => {
                let mut out: Vec<Float> = Vec::new();
                for x in xs {
                    for y in ys {
                        let Ok(v) = consts::float_op(op, x.value, y.value) else {
                            self.unsupported(span, "this operator on literals");
                            return None;
                        };
                        let v = Float::computed(v);
                        if !out.contains(&v) {
                            out.push(v);
                        }
                    }
                }
                LitSet::Floats(out)
            }
            _ => return None,
        };
        if set.len() > MAX_VALUES {
            self.error(span.start, "too many values: write a type");
            return None;
        }
        Some(set)
    }

    /// A shift or a rotation: the left operand's type is the result's, and
    /// the count has a type of its own.
    fn shift(&mut self, op: BinOp, a: Expr, b: Expr, span: Span) -> Expr {
        // A literal left operand with a count that is no literal, and the
        // operands of a rotation, default first, where any type would do
        let rotation = matches!(op, BinOp::Rotl | BinOp::Rotr);
        let literal = matches!(a.ty, Ty::Lit(_)) && (rotation || !matches!(b.ty, Ty::Lit(_)));
        let a = if literal { self.defaulted(a, Taken::Any) } else { a };
        if a.is_error() {
            return Expr::unknown(&[a], span);
        }
        // (an address is shifted as little as it is multiplied)
        let (a, b) = match self.pointer_operands(op, a, b, span) {
            Ok(refused) => return refused,
            Err(both) => *both,
        };
        let text = op.text();
        // A struct, a tuple, an array or an enum has no operators
        if [&a, &b].iter().any(|side| matches!(side.ty, Ty::Is(ty) if self.is_compound(ty) || self.types().variants(ty).is_some())) {
            let (left, right) = (self.show_ty(&a.ty), self.show_ty(&b.ty));
            self.error(span.start, format!("'{text}' cannot be applied to {left} and {right}"));
            return Expr::error(span);
        }
        if let Some(problem) = self.operand_problem(op, &a.ty).or_else(|| self.operand_problem(op, &b.ty)) {
            self.error(span.start, problem);
            return Expr::error(span);
        }
        for side in [&a, &b] {
            let int = match &side.ty {
                Ty::Is(ty) => self.types().is_int(*ty),
                Ty::Lit(set) => set.is_int(),
            };
            if !int {
                self.unsupported(side.span, "an operator on this type");
                return Expr::error(span);
            }
        }
        if let (Ty::Lit(x), Ty::Lit(y), false) = (&a.ty, &b.ty, rotation) {
            // (a count is an i32, as a literal with no type to meet is)
            if let LitSet::Ints(counts) = y {
                if let Some(count) = counts.iter().find(|c| !c.is_negative() && !consts::int_fits(self.types(), c, TyId::I32)) {
                    self.error(b.span.start, format!("{count} doesn't fit i32"));
                    return Expr::error(span);
                }
            }
            let Some(set) = self.lift(op, x, y, span) else { return Expr::error(span) };
            // A literal shifted by a literal is exact, whatever the count
            // (reference 2.9); one instruction is not, from 32 up
            let past = op == BinOp::Shr && matches!(y, LitSet::Ints(counts) if counts.iter().any(|n| *n >= BigInt::from(32)));
            let (a, b) = (Box::new(a), Box::new(b));
            let kind = if past { ExprKind::ShrExact(a, b) } else { ExprKind::Binary(op, a, b) };
            return Expr { kind, ty: Ty::Lit(set), span };
        }
        let ty = self.program.types.base(a.ty());
        if self.count_problem(&b, Some(ty), span.start) {
            return Expr::error(span);
        }
        let b = self.defaulted(b, Taken::Nothing);
        if b.is_error() {
            return Expr::unknown(&[b], span);
        }
        let operands = (self.operand(&a), self.operand(&b));
        let a = self.agreed(a, ty);
        let mut value = Expr { kind: ExprKind::Binary(op, Box::new(a), Box::new(b)), ty: is(ty), span };
        if !rotation && !self.fold(&mut value) {
            return Expr::error(span);
        }
        self.ranged(op, value, &operands.0, &operands.1)
    }

    #[inline(never)]
    fn cast(&mut self, operand: ExprId, how: ast::Conversion, ty: ast::TypeId, span: Span) -> Expr {
        // Not even as its own type: a function is no value to convert
        if let Some(id) = self.function_named(operand) {
            let to = self.resolve_type(ty);
            if to.is_error() {
                return Expr::error(span);
            }
            let message = format!(
                "cannot cast {} to {}: '{}' is a function, which has no run-time value yet",
                self.show(self.funcs[id.0 as usize].ty),
                self.show(to),
                self.funcs[id.0 as usize].name
            );
            self.error(span.start, message);
            return Expr { kind: ExprKind::Error, ty: is(to), span };
        }
        // `none as T` gives the none its type, and a none has no number
        // for `to`, `within` or `asbits` to convert
        if let Some(at) = self.written_none(operand) {
            let to = self.resolve_type(ty);
            if !to.is_error() && how != ast::Conversion::As {
                self.error(span.start, format!("none has no numeric value for '{}'", how.text()));
                return Expr::error(span);
            }
            return self.none_to(at, span, to, "");
        }
        // What is wrong in the operand is said before what is wrong in the
        // type. (A tuple cast `as` a type is made one of it: the type first.)
        let made = how == ast::Conversion::As && matches!(super::check::ungrouped(self.ast, operand), ast::ExprKind::Tuple(..));
        let early = made.then(|| self.resolve_type(ty));
        // (a tuple written out `as` a brand is given to the type the brand is of)
        if let Some(to) = early {
            if self.types().brand(to).is_some() && self.types().fields(to).is_some() {
                return self.brand_literal_cast(operand, to, span);
            }
        }
        self.cast_as(operand, how, early, ty, span)
    }

    /// A cast of an operand to a type, which is resolved already where a
    /// tuple is made one of it.
    fn cast_as(&mut self, operand: ExprId, how: ast::Conversion, early: Option<TyId>, ty: ast::TypeId, span: Span) -> Expr {
        // (what is cast is given to no place of a float type)
        let float_to = self.float_to.take();
        let value = self.infer(operand);
        self.float_to = float_to;
        let to = early.unwrap_or_else(|| self.resolve_type(ty));
        // (a place in memory, also one whose index was refused)
        let place = matches!(value.kind, ExprKind::At { .. })
            || (value.refused()
                && match &self.ast.expr(self.ungrouped(operand)).kind {
                    ast::ExprKind::Index { expr, .. } => self.seen_type(*expr).is_some_and(|of| self.types().takes_pointer(of)),
                    _ => false,
                });
        if place {
            self.cast_place = Some(span.start);
        }
        // Every value of a float literal type, truncated, is a value of
        // the integer type it is cast to (reference 2.10): what would trap
        // where it runs is known here
        let mut outside = None;
        if let (Ty::Lit(LitSet::Floats(values)), ast::Conversion::To) = (&value.ty, how) {
            // (a type parameter may be any number of its class)
            let numbers = self.types().param(to).map(|(_, class)| class.and_then(Class::numbers).unwrap_or_default());
            let out = numbers.unwrap_or(std::slice::from_ref(&to)).iter().find_map(|&to| {
                self.types().int_range(to)?;
                let fits = |f: &Float| BigInt::from_f64(f.value.trunc()).is_some_and(|n| consts::int_fits(self.types(), &n, to));
                values.iter().find(|f| !fits(f)).map(|out| (out.value, to))
            });
            outside = out.map(|(out, to)| {
                let (shown, whole) = (consts::show_f64(out), out.trunc());
                match self.types().bound(to) {
                    // (one that fits the plain type is said as a cast to
                    // the range is)
                    Some(bound) if consts::int_fits(self.types(), &BigInt::from_f64(whole).unwrap_or_default(), self.types().base(to)) => {
                        format!("cannot cast {shown} to {}: it is {}, not below {bound}", self.show(to), consts::show_f64(whole))
                    }
                    _ => format!("{shown} is out of the range of {}", self.show(to)),
                }
            });
        }
        // A literal takes its default first, and must fit it
        let direct = matches!(value.kind, ExprKind::Const(_));
        let constant = self.is_constant(&value);
        let value = self.defaulted(value, Taken::Cast { how, to, direct });
        if to.is_error() {
            return Expr::error(span);
        }
        // A cast to a struct, an array or an enum is computed where the
        // program runs, so it is no constant of a global. One that is
        // refused itself has its error, and nothing more is asked of it.
        let runs = self.is_compound(to) || self.types().variants(to).is_some();
        if value.is_error() {
            if runs {
                self.casts.insert(span);
            }
            if self.unresolved_address(operand).is_some() {
                self.unsupported(span, "a cast of an address of what did not resolve");
            }
            // (a cast of what is refused is of its type all the same,
            // unless a constant in it is refused: that is no number)
            if self.holds_refused(self.ast.expr(operand).span) {
                return Expr::error(span);
            }
            if constant {
                self.notes.body.refused.push(span);
            }
            return self.typed_unknown(&[value], to, span);
        }
        let said = self.diagnostics.len();
        let cast = self.cast_to(value, to, (operand, how, ty), span);
        // (the cast is still one: where it runs, it traps)
        if let Some(outside) = outside.filter(|_| !self.errors_since(said)) {
            self.error(span.start, outside);
        }
        // (written right after &, of a place: the & was meant first. A
        // message that takes the address has said so)
        if self.under_address == Some(span.start) && self.cast_place == Some(span.start) {
            let meant = self.cast_meant(span, self.ast.expr(operand).span.text(self.source));
            if let Some(refused) = self.diagnostics[said..].last_mut().filter(|refused| !refused.message.contains("address first")) {
                refused.message.push_str(&meant);
            }
        }
        if runs && !cast.refused() {
            self.casts.insert(span);
        }
        cast
    }

    /// A value cast to a type: what a range or an address asks of the
    /// value, and the conversion (`cast_value`). `written`: the operand,
    /// the conversion and the type as the cast writes them.
    fn cast_to(&mut self, value: Expr, to: TyId, (operand, how, ty): (ExprId, ast::Conversion, ast::TypeId), span: Span) -> Expr {
        let from = value.ty();
        // A cast to a ranged type takes what a cast to its plain type
        // takes and gives the same value, which it says is in the range
        if let Some(below) = self.types().bound(to) {
            let name = Some(value.span.text(self.source)).filter(|text| text.len() <= 40 && !text.contains('\n')).map(str::to_string);
            let (name, operand_end) = (name.unwrap_or_else(|| self.show(value.ty())), value.span.end);
            let base = self.program.types.base(to);
            // No instruction saturates to a range: the type with none, then
            // `min`, whose value has the range
            if how == ast::Conversion::Within && self.types().is_float(from) {
                let (written, target) = (value.span.text(self.source), self.ast.ty(ty).span.text(self.source));
                let (shown, a_from) = (self.show(to), self.types().show_a(from));
                let bits = self.types().int(base).map_or(32, |(bits, _)| bits);
                let wide = if bits == 64 { "u64" } else { "u32" };
                // (a bound that is a name or in parentheses is written again)
                let bound =
                    target.split_once('#').map(|(_, bound)| bound).filter(|b| b.starts_with(|c: char| c == '(' || c.is_ascii_lowercase()));
                let most = bound.map_or_else(|| below.less(1u64).to_string(), |bound| format!("{bound} - 1"));
                let narrow = if bits < 32 { format!(" as {target}") } else { String::new() };
                let message = format!(
                    "{written} within {shown} on {a_from} has no wasm instruction: saturate to {wide}, then to {shown}'s range, min({written} within {wide}, {most}){narrow}"
                );
                self.error(span.start, message);
                return Expr::error(span);
            }
            self.cast_as = Some(to);
            let cast = self.cast_value(value, how, base, span);
            self.cast_as = None;
            if cast.is_error() {
                return cast;
            }
            // (a constant is known here, in every build, and so is what
            // is worked out from an address of data, once it is laid out)
            let known = match cast.known() {
                Some((number, _)) => Some(Worked::Number(number)),
                None => self.worked(&cast),
            };
            // (one that is not below every bound may be below this one)
            if let (Some(number), Some(below)) = (known, below.known()) {
                let promise = Promise { written: format!("{name} to {}", self.show(to)), number, claim: Claim::Below(below), span };
                match &promise.number {
                    Worked::Number(number) => {
                        if let Some(refused) = promise.refused(number) {
                            self.error(refused.span.start, refused.message);
                            return Expr::error(span);
                        }
                    }
                    _ => self.look_later(promise),
                }
            }
            // (nor is one right that no number of a generic makes so)
            let number = cast.known().and_then(|(number, _)| number.side());
            if number.is_some_and(|number| below.has(&number).no()) {
                let to = self.show(to);
                self.error(span.start, format!("cannot cast {name} to {to}: no value it may have is in the range"));
                return Expr::error(span);
            }
            // (the check of a test build fails where `as` or `to` is written)
            let after = &self.source[operand_end as usize..span.end as usize];
            let at = span.end - after.trim_start().len() as u32;
            let mut cast = cast;
            cast.ty = is(to);
            return self.promised(cast, from, Some(below.laid()), at);
        }
        // A plain pointer is never 0: a cast of a constant that gives the
        // address 0 is refused, whatever the constant's type, where the
        // cast is one at all (and a float is no address either way)
        let null = self.types().is_address(to)
            && match value.known() {
                Some((Const::Int(n), _)) => consts::low_bits(&n) as u32 == 0,
                Some((Const::Bool(b), _)) => !b,
                Some((Const::Float(f), _)) => f.value.trunc() == 0.0,
                // (0 for every number of a generic: `n % 1`)
                Some((Const::Open(n), _)) => n.ends() == Ends::from(BigInt::zero()),
                None => false,
            };
        let nulled = |checker: &mut Self| {
            // (an operand too long to show is not named)
            let text = checker.ast.expr(operand).span.text(checker.source);
            let name = if text.len() <= 40 && !text.contains('\n') { text.to_string() } else { checker.show(from) };
            let hint = checker.null_hint(to);
            let refused = format!("cannot cast {name} to {}", checker.show(to));
            if checker.global_value.is_some() {
                checker.nulls.push((checker.diagnostics.len(), span, to, refused.clone()));
            }
            checker.error(span.start, format!("{refused}: {hint}"));
            Expr::error(span)
        };
        if null && self.types().is_float(from) {
            return nulled(self);
        }
        let cast = self.cast_value(value, how, to, span);
        if null && !cast.is_error() {
            return nulled(self);
        }
        // (a cast that is refused is of the type it casts to all the
        // same, and a part refused where it is)
        if cast.is_error() {
            self.notes.body.refused.push(span);
            return Expr { kind: ExprKind::Error, ty: is(to), span };
        }
        cast
    }

    /// A value cast to a type that is known to hold it.
    pub(super) fn cast_value(&mut self, value: Expr, how: ast::Conversion, to: TyId, span: Span) -> Expr {
        let from = value.ty();
        let read = self.type_read(from, Some(&value));
        // (a brand is made and read with `as`)
        let value = match self.brand_cast(value, to, how, span) {
            Ok(cast) => return cast,
            Err(value) => value,
        };
        if self.types().param(from).or(self.types().param(to)).is_some() {
            return self.param_cast(value, how, to, span);
        }
        if matches!(self.types().held(to), TyKind::Slice { .. }) && how == ast::Conversion::As {
            match self.sliced(value, to) {
                Ok(mut slice) => {
                    slice.span = span;
                    return slice;
                }
                Err(value) => {
                    let (from, shown) = (self.show(value.ty()), self.show(self.cast_as.unwrap_or(to)));
                    let hint = self.cast_hint(&value, to, how);
                    self.error(span.start, format!("cannot cast {from} to {shown}{hint}"));
                    return Expr::error(span);
                }
            }
        }
        let value = match self.optional_cast(value, to, how, span) {
            Ok(cast) => return cast,
            Err(value) => value,
        };
        let value = match self.pointer_cast_of(value, to, how, span) {
            Ok(cast) => return cast,
            Err(value) => value,
        };
        // (an address is cast as the u32 it is, and so is what a function
        // type holds, which `to` makes of no number)
        let scalar = |ty: TyId| self.types().is_number(ty) || self.types().is_bool(ty) || self.types().is_word(ty);
        let func = |ty: TyId| self.types().signature(ty).is_some();
        let plain = matches!(how, ast::Conversion::As | ast::Conversion::To);
        let no_func = !plain && (func(from) || func(to)) || how == ast::Conversion::To && func(to);
        if !scalar(from) || !scalar(to) || no_func {
            let (shown_from, shown_to) = (self.show(from), self.show(self.cast_as.unwrap_or(to)));
            if how == ast::Conversion::To && !self.types().is_number(to) && !self.types().is_address(self.types().there(to)) {
                self.error(span.start, format!("the target of 'to' must be a number or pointer type, got {shown_to}"));
            } else if how == ast::Conversion::Asbits {
                self.error(
                    span.start,
                    format!("cannot cast {shown_from} to {shown_to} with asbits: asbits needs a float and an integer of the same width"),
                );
            } else if how == ast::Conversion::Within {
                let what = cast_named(shown(value.span.text(self.source)), "within", &shown_to);
                let a_from = self.types().show_a(from);
                self.error(span.start, format!("{what} on {a_from} is invalid: within takes a float to i32, u32, i64 or u64"));
            } else if !scalar(from) && !scalar(to) && self.passes(read, to) {
                // A value passes for the type it is already, by another
                // name, with the ranges that its parts were read with
                let mut value = self.passed(self.closed(value), to);
                value.span = span;
                return value;
            } else {
                let hint = self.cast_hint(&value, to, how);
                // (a 0 is said as it is written: it is no none)
                let zero = matches!(value.known(), Some((Const::Int(n), _)) if n.is_zero());
                let shown_from = match value.span.text(self.source) {
                    text if zero && self.types().present(to).is_some() && text.len() <= 40 && !text.contains('\n') => text.to_string(),
                    _ => shown_from,
                };
                self.error(span.start, format!("cannot cast {shown_from} to {shown_to}{hint}"));
            }
            return Expr::error(span);
        }
        // A float known here that, truncated, is no value of the 32 or 64
        // bits the integer type is computed in traps where the cast runs
        // (reference 2.10): nothing is reached past it
        if how == ast::Conversion::To && self.types().is_float(from) {
            if let (Some((bits, signed)), Some(number)) = (self.types().int(to), self.constant_value(&value)) {
                let computed = match (bits > 32, signed) {
                    (true, true) => TyId::I64,
                    (true, false) => TyId::U64,
                    (false, true) => TyId::I32,
                    (false, false) => TyId::U32,
                };
                let number = match number {
                    Const::Open(n) => Some(Side::Open(n)),
                    Const::Float(f) => BigInt::from_f64(f.value.trunc()).map(Side::Known),
                    _ => None,
                };
                if number.map_or(Answer::No, |number| self.types().takes(computed, &number)) != Answer::Yes {
                    self.traps();
                }
            }
        }
        let written = shown(value.span.text(self.source)).to_string();
        match cast_rule(self.types(), from, to, self.cast_as.unwrap_or(to), how, &written) {
            // (a cast to the type a value has is the value as it is)
            Ok(Some(_)) if from == to && (self.types().int(to).is_some() || self.types().is_bool(to)) => {
                let mut value = value;
                value.span = span;
                value
            }
            Ok(Some(how)) => {
                let at = self.cast_at(&value);
                let mut converted = self.convert(how, value, to);
                converted.span = span;
                // (of a number that is known, the cast that runs)
                if let ExprKind::Known { of, .. } = &mut converted.kind {
                    of.span = span;
                }
                if self.types().is_address(to) && !self.types().is_address(from) {
                    return self.promised(converted, from, None, at);
                }
                converted
            }
            Ok(None) => {
                self.unsupported(span, "this conversion");
                Expr::error(span)
            }
            Err(refused) => {
                self.error(span.start, refused.message());
                Expr::error(span)
            }
        }
    }

    /// Why a cast that is refused is, and what to write instead, where one
    /// of its types is an enum, an optional or an array.
    fn cast_hint(&mut self, value: &Expr, to: TyId, how: ast::Conversion) -> String {
        let from = value.ty();
        // An enum is cast to its own type alone
        if self.types().variants(from).is_some() {
            return ": an enum is no number; take it apart with if let".to_string();
        }
        if self.types().variants(to).is_some() {
            return ": an enum value is made by naming its variant".to_string();
        }
        let why = self.optional_cast_hint(value, to).unwrap_or_default();
        // An array that lies in memory has an address to cast
        if !self.types().is_array(from) {
            return why;
        }
        let casts = |types: &Types, address: TyId| match types.kind(types.there(to)) {
            TyKind::Slice { .. } => types.slices(address, to).is_some(),
            _ if !types.is_number(to) => types.is_address(types.there(to)),
            _ => matches!(cast_rule(types, address, to, to, how, ""), Ok(Some(_))),
        };
        let shown_to = self.show(self.cast_as.unwrap_or(to));
        match self.address_written(value) {
            Some((address, Some(text))) if casts(self.types(), address) => {
                format!("{why}: take the array's address first, ({text}) as {shown_to}")
            }
            _ => why + &self.address_hint_for(value, casts, false).unwrap_or_default(),
        }
    }

    #[inline(never)]
    fn call(&mut self, callee: ExprId, args: &'a [ast::Arg], span: Span) -> Expr {
        // (a struct or a variant made by its name is a literal: its
        // arguments are parts of the one around it, but for the turns of
        // what they lay out)
        if matches!(self.ast.expr(callee).kind, ast::ExprKind::TypeName(_)) || self.constructs(callee) {
            use std::mem::take;
            let around = (take(&mut self.meeting), take(&mut self.placing), take(&mut self.agreeing));
            let value = self.called(callee, args, span);
            (self.meeting, self.placing, self.agreeing) = around;
            return value;
        }
        self.by_itself(|checker| checker.called(callee, args, span))
    }

    /// Checks what stands inside a value and is no part of it: the
    /// arguments of a call, an index, a condition, a statement. What a
    /// literal is a member of, and is given to, says nothing of those: what
    /// they lay out is a value of its own, and has its turn where it is
    /// written. (It is laid out with the literal all the same: an array
    /// literal needs no `&` there, `laying`.)
    pub(super) fn by_itself<T>(&mut self, check: impl FnOnce(&mut Self) -> T) -> T {
        use std::mem::take;
        let place = (take(&mut self.laid_in), take(&mut self.meeting), take(&mut self.alone_first));
        let set = (take(&mut self.agreeing), take(&mut self.placing), take(&mut self.noting_own), take(&mut self.noted_other));
        let value = check(self);
        (self.laid_in, self.meeting, self.alone_first) = place;
        (self.agreeing, self.placing, self.noting_own, self.noted_other) = set;
        value
    }

    #[inline(never)]
    fn called(&mut self, callee: ExprId, args: &'a [ast::Arg], span: Span) -> Expr {
        let ast = self.ast;
        let name = match &ast.expr(callee).kind {
            ast::ExprKind::Ident(name) => name,
            ast::ExprKind::TypeName(name) => {
                // (a nested function refused a type's name: nothing more is said of its calls)
                if self.lookup_nested(name).is_some() {
                    self.heard.1 += 1;
                    return Expr::error(span);
                }
                if let Some(Symbol::Variant(of, index)) = self.lookup_symbol(name) {
                    return self.variant_call(name, of, index, args, span);
                }
                if let Some(Symbol::TypeFunc(id)) = self.lookup_symbol(name) {
                    return self.type_func_called(name, id, args, span);
                }
                if !matches!(self.lookup_symbol(name), Some(Symbol::Type(_) | Symbol::Given)) {
                    // (a variant of an enum that is left out, or a name whose
                    // import is refused: that is its one error)
                    let refused = match self.lookup_symbol(name) {
                        None => self.module_at(name.span.start).left_out.contains(name.text.as_str()),
                        Some(symbol) => matches!(symbol, Symbol::Other),
                    };
                    if refused {
                        self.infer_args(args);
                        self.heard.1 += 1;
                        return Expr::error(span);
                    }
                    if self.lookup_symbol(name).is_none() && !is_primitive(&name.text) {
                        let message = self.unknown_identifier(&name.text, name.span.start);
                        self.error(name.span.start, message);
                    } else {
                        self.unsupported(span, "a call of a capitalised name that is no type of the module");
                    }
                    return Expr::error(span);
                }
                let ty = self.named_type(name);
                return self.constructor(&name.text, name.span, ty, args, span);
            }
            ast::ExprKind::Field { expr, name } => return self.method_call(*expr, name, args, span),
            _ => {
                if let Some(value) = self.written_constructor(callee, args, span) {
                    return value;
                }
                let value = self.infer(callee);
                if let Some(call) = self.call_of_func_value(&value.ty, None, args, span) {
                    return call;
                }
                if !value.is_error() {
                    let shown = self.shown_type(&value);
                    self.error(span.start, format!("cannot call non-function type: {shown}"));
                }
                return Expr::error(span);
            }
        };
        match self.lookup_nested(name) {
            Some(Some(id)) => return self.call_func(id, name, None, args, span),
            // (one refused where it is declared: nothing more is said of its calls)
            Some(None) => {
                self.heard.1 += 1;
                return Expr::error(span);
            }
            None => {}
        }
        let positional = args.iter().all(|a| a.name.is_none() && a.value.is_some());
        if self.lookup_local(name).is_some() {
            // A variable hides a function of its name, and no builtin
            match Builtin::named(&name.text) {
                Some(builtin) if positional => return self.builtin(builtin, None, args, span),
                _ => return self.call_of_value(name, args, span),
            }
        }
        match self.visible_symbol(name) {
            // (no function has its signature yet: the call is no constant,
            // which the length says)
            Some(Symbol::Func(_) | Symbol::Generic(_)) if self.declaring && self.of_type() => {
                self.unsaid = true;
                Expr::error(span)
            }
            Some(Symbol::Func(id)) => self.call_func(id, name, None, args, span),
            Some(Symbol::Generic(generic)) => self.generic_call(generic, None, args, span, None),
            Some(Symbol::Type(_) | Symbol::Given) => {
                let ty = self.named_type(name);
                self.constructor(&name.text, name.span, ty, args, span)
            }
            Some(Symbol::TypeFunc(id)) => self.type_func_called(name, id, args, span),
            Some(Symbol::Variant(of, index)) => self.variant_call(name, of, index, args, span),
            Some(Symbol::Other) => {
                self.heard.1 += 1;
                Expr::error(span)
            }
            // (nor does a global or data: only a function takes the place
            // of a builtin. A def's value is written out where its name is)
            Some(Symbol::Global(_) | Symbol::Data(_)) => match Builtin::named(&name.text) {
                Some(builtin) if positional => self.builtin(builtin, None, args, span),
                _ => self.call_of_value(name, args, span),
            },
            Some(Symbol::Def(_) | Symbol::Number) => self.call_of_value(name, args, span),
            None if is_primitive(&name.text) => {
                // (a primitive that is no type yet converts nothing)
                let how = self.conversion_to(Types::primitive(&name.text).unwrap_or(TyId::ERROR), args);
                self.error(
                    span.start,
                    format!("{0} is a primitive type, which has no constructor: to convert a value write x {how} {0}", name.text),
                );
                Expr::error(span)
            }
            None => match Builtin::named(&name.text) {
                Some(builtin) => {
                    if !positional {
                        self.error(span.start, format!("'{}' takes positional arguments", name.text));
                        self.arguments_alone(args);
                        return Expr::error(span);
                    }
                    self.builtin(builtin, None, args, span)
                }
                // (nothing is asked of the arguments of what is unknown)
                None => {
                    let message = self.unknown_identifier(&name.text, name.span.start);
                    self.error(name.span.start, message);
                    Expr::error(span)
                }
            },
        }
    }

    /// The receiver of a method call is a value, and the function takes the
    /// address of one: a value has none, and none is taken for it. True
    /// where that is so, and said.
    fn receiver_in_registers(&mut self, receiver: &Expr, param: TyId, name: &ast::Name) -> bool {
        let TyKind::Pointer { to, .. } = *self.types().kind(param) else { return false };
        let passes = match &receiver.ty {
            // (an array written out is data in memory, once it is laid out)
            Ty::Is(have) if self.types().is_array(*have) && matches!(&receiver.kind, ExprKind::Tuple { literal: Some(_), .. }) => false,
            Ty::Is(have) => !self.types().is_pointer(*have) && self.passes(*have, to),
            Ty::Lit(_) => self.types().is_number(to),
        };
        if !passes {
            return false;
        }
        let hint = self.address_hint(receiver, Some(param), true);
        let hint = hint.unwrap_or_else(|| ", which is held in registers and has no address".to_string());
        let (param, shown) = (self.show(param), self.show_ty(&receiver.ty));
        self.error(name.span.start, format!("{} takes {param} first; the receiver is a {shown}{hint}", name.text));
        true
    }

    /// The arguments of a call that is refused for how they are written:
    /// each is still something by itself, and says what is wrong in it.
    pub(super) fn arguments_alone(&mut self, args: &[ast::Arg]) {
        for arg in args {
            // (but for one that is written as a type)
            if let Some(value) = arg.value.filter(|&value| !self.reads_as_type(value)) {
                self.infer(value);
            }
        }
    }

    /// Whether an expression is written as a type is: a type's name, or
    /// types in parentheses.
    pub(super) fn reads_as_type(&self, e: ExprId) -> bool {
        match &self.ast.expr(e).kind {
            ast::ExprKind::Type(_) => true,
            ast::ExprKind::TypeName(name) => !matches!(self.lookup_symbol(name), Some(Symbol::Variant(..))),
            ast::ExprKind::Ident(name) => name.text.starts_with(|c: char| c.is_ascii_uppercase()) || is_primitive(&name.text),
            // (`(at: Pt)`, the struct of that one field)
            ast::ExprKind::Paren(inner) => match &self.ast.expr(*inner).kind {
                ast::ExprKind::Annotation { expr, .. } => matches!(self.ast.expr(*expr).kind, ast::ExprKind::Ident(_)),
                _ => self.reads_as_type(*inner),
            },
            ast::ExprKind::Call { .. } => self.application(e).is_some(),
            ast::ExprKind::Tuple(args) => {
                !args.is_empty() && args.iter().all(|arg| arg.value.is_some_and(|value| self.reads_as_type(value)))
            }
            _ => false,
        }
    }

    /// Whether a call of this makes a value of a type: of one that is named,
    /// or written out.
    pub(super) fn constructs(&self, callee: ExprId) -> bool {
        match &self.ast.expr(callee).kind {
            ast::ExprKind::Ident(name) | ast::ExprKind::TypeName(name) => {
                matches!(self.lookup_symbol(name), Some(Symbol::Type(_) | Symbol::Given))
            }
            _ => self.reads_as_type(callee),
        }
    }

    /// A call of the one function of a name. `receiver`: the call is
    /// written `x.f(a)`, and `x`, which is its first argument, is checked.
    fn call_func(&mut self, id: hir::FuncId, name: &ast::Name, receiver: Option<(ExprId, Expr)>, args: &[ast::Arg], span: Span) -> Expr {
        // (a method call is where its receiver starts)
        let starts = receiver.as_ref().map_or(span.start, |(_, receiver)| receiver.span.start);
        if !args.iter().all(|a| a.name.is_none() && a.value.is_some()) {
            self.error(span.start, format!("'{}' takes positional arguments", name.text));
            self.arguments_alone(args);
            return Expr::error(span);
        }
        let info = &self.funcs[id.0 as usize];
        // (one that is given for a parameter whose type is refused)
        if info.ty.is_error() && self.given_func(name) == Some(id) {
            self.heard.1 += 1;
            self.arguments_alone(args);
            return Expr::error(span);
        }
        let (params, result) = (info.params.clone(), info.result);
        params.iter().chain([&result]).for_each(|&ty| {
            self.refused_there(ty);
        });
        let got = args.len() + receiver.is_some() as usize;
        if params.len() != got {
            let counted = |n: usize| format!("{n} argument{}", if n == 1 { "" } else { "s" });
            // (the receiver is not one of what stands in the parentheses)
            let message = match &receiver {
                None => format!("'{}' expected {}, got {got}", name.text, counted(params.len())),
                Some(_) if params.is_empty() => format!("'{}' expected 0 arguments, got {got}: the receiver is one", name.text),
                Some(_) => format!("'{}' expected {} after the receiver, got {}", name.text, counted(params.len() - 1), got - 1),
            };
            self.error(span.start, message);
        }
        // What a generic calls is something it requires of the types it is
        // given, where that is a function of the module
        let own = self.funcs[id.0 as usize].captures.is_none() && self.given_func(name).is_none();
        let required = params.len() == got && self.in_generic() && own;
        let (from, mistakes) = (self.diagnostics.len(), self.literal_mistakes);
        let first = receiver.as_ref().map(|(_, receiver)| self.show_ty(&receiver.ty));
        // Each argument that has a parameter is checked against it, also
        // where their number is wrong; the call has its result's type then too
        let mut values = Vec::new();
        let mut rest = params.iter();
        if let Some((written, receiver)) = receiver {
            if let Some(&param) = rest.next() {
                if self.receiver_in_registers(&receiver, param, name) {
                    self.arguments_alone(args);
                    return Expr::error(span);
                }
                values.push(self.meet_read(written, receiver, param, "receiver: "));
            }
        }
        for (i, (arg, &param)) in args.iter().zip(rest).enumerate() {
            values.push(self.check_to(arg.value.unwrap(), param, &format!("argument {}: ", i + 1)));
        }
        if required && self.literal_mistakes == mistakes && self.not_accepted(&name.text, first, args, span.start, from) {
            return Expr::error(span);
        }
        // (a nested function is passed what it captures, after the arguments)
        self.nested_call(id, span.start);
        // (a call in a constant is refused, and puts in nothing)
        if self.funcs[id.0 as usize].inline && !self.constant {
            self.take(Take::Inline(id), starts);
        }
        if params.len() != got || values.iter().any(Expr::is_error) || result.is_error() {
            return Expr { kind: ExprKind::Error, ty: is(result), span };
        }
        // (a none that is given for an address is one)
        self.addressed |= values.iter().any(|value| self.types().holds_address(value.ty()));
        Expr { kind: ExprKind::Call(id, values), ty: is(result), span }
    }

    /// `x.f(a)`: the call `f(x, a)`, as `x` has no member `f` (reference
    /// 4.9). What is said of the call is said at the method's name.
    fn method_call(&mut self, receiver: ExprId, name: &ast::Name, args: &'a [ast::Arg], span: Span) -> Expr {
        let at = name.span.start;
        // The function, or what has its name in its place: a variable hides
        // a function, and nothing hides a builtin
        let nested = self.lookup_nested(name);
        let local = if nested.is_some() { None } else { self.lookup_local(name).map(|b| (b.local, b.param)) };
        let symbol = match nested {
            Some(Some(id)) => Some(Symbol::Func(id)),
            Some(None) => Some(Symbol::Other),
            None if local.is_some() => None,
            None => self.visible_symbol(name),
        };
        // (no function has its signature yet: the call is no constant,
        // which the length says)
        if self.declaring && self.of_type() && matches!(symbol, Some(Symbol::Func(_) | Symbol::Generic(_))) {
            self.unsaid = true;
            return Expr::error(span);
        }
        // A type is no value, and has no members, and neither is a function:
        // it is what a generic is given for a comptime parameter (and one
        // refused says no more)
        if let Some(Symbol::Generic(generic)) = symbol {
            if self.given_by_name(generic, receiver) {
                let call = self.generic_call(generic, Some(Receiver::Name(receiver)), args, Span::new(at, span.end), None);
                return Expr { span, ..call };
            }
        }
        // A member wins, so the receiver is first what it is by itself. A
        // set that is nothing by itself (an array written out, the
        // branches of an `if`) may still be what the function's first
        // parameter takes, as it is where it is written as the argument
        let none = self.written_none(receiver);
        // (an array has a member of its own, whatever takes it)
        let array = matches!(self.ast.expr(self.ungrouped(receiver)).kind, ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. });
        let set = self.written_set(receiver) && !(array && name.text == "len");
        // (the comptime arguments of a generic, once they are read)
        let mut comptime = None;
        let (param, place) = match symbol {
            Some(Symbol::Func(id)) if !is_primitive(&name.text) => (self.funcs[id.0 as usize].params.first().copied(), "argument 1: "),
            // (a generic's is known where its types are written, or name none)
            Some(Symbol::Generic(generic)) if set || none.is_some() => {
                (self.receiver_type(generic, None, args, at, &mut comptime), "receiver: ")
            }
            _ => (None, ""),
        };
        let first = param.filter(|_| set);
        // (the receiver is in the name after the dot, which is in the call)
        self.deeper(1);
        let around = (std::mem::replace(&mut self.alone_first, first.is_some()), std::mem::replace(&mut self.met_layout, false));
        let said = self.diagnostics.len();
        let value = match (none, param) {
            // (a `none` is the call's first argument, and is refused as
            // that argument is)
            (Some(none), Some(param)) => self.none_to(none, self.ast.expr(receiver).span, param, place),
            // (of a generic whose types it does not say, it is one of
            // what the others give)
            (Some(_), None) if matches!(symbol, Some(Symbol::Generic(_))) => self.part_with(receiver, None),
            _ => match param.and_then(|param| self.literal_to(receiver, param, "receiver: ")) {
                Some(literal) => literal,
                None => self.infer_with(receiver, first),
            },
        };
        let met_layout = std::mem::replace(&mut self.met_layout, around.1);
        self.alone_first = around.0;
        self.shallower(1);
        let wrong = self.errors_since(said);
        let hidden = match (local, symbol) {
            (Some((local, param)), _) => Some((if param { "parameter" } else { "variable" }, self.show(self.locals[local.0 as usize].ty))),
            (None, Some(Symbol::Global(id))) => Some(("global", self.show(self.globals[id.0 as usize].ty))),
            (None, Some(Symbol::Def(id))) => self.def_value(id).map(|value| ("def", self.show_ty(&value.ty))),
            _ => None,
        };
        let builtin = match symbol {
            Some(Symbol::Func(_) | Symbol::Generic(_) | Symbol::Other) => None,
            _ => Builtin::named(&name.text),
        };
        let generic = match symbol {
            Some(Symbol::Generic(generic)) => Some(generic),
            _ => None,
        };
        let func = match symbol {
            Some(Symbol::Func(id)) => Some(id),
            _ => None,
        };
        // A member wins: a field that is called is still the field (of a
        // receiver that is refused nothing more is said)
        let member = !met_layout
            && !value.refused()
            && match value.ty {
                // (a literal by position has the names of the first
                // parameter's fields, which are not its own)
                Ty::Is(_) if first.is_some() => self.owns_field(&value, &name.text),
                Ty::Is(ty) => self.types().has_member(ty, &name.text),
                Ty::Lit(_) => false,
            };
        if member {
            // (of a struct in memory too: that none holds a function is what
            // the call says already)
            let types = self.types();
            let there = match value.ty {
                Ty::Is(ty) => match *types.held(ty) {
                    TyKind::Pointer { to, .. } => types.field_named(to, &name.text).and_then(|i| Some(types.fields(to)?[i].ty)),
                    _ => None,
                },
                Ty::Lit(_) => None,
            };
            if let Some(call) = there.and_then(|ty| self.call_of_func_value(&is(ty), None, args, span)) {
                return call;
            }
            let field = self.field(value, name, Span::new(span.start, name.span.end));
            if let Some(call) = self.call_of_func_value(&field.ty, None, args, span) {
                return call;
            }
            if !field.is_error() {
                let shown = self.show_ty(&field.ty);
                if (func.is_some() || generic.is_some()) && local.is_none() {
                    self.error(
                        span.start,
                        format!(
                            "cannot call non-function type: {shown} ('{0}' is a field here, and a field wins over the function '{0}': write {0}(...))",
                            name.text
                        ),
                    );
                    for arg in self.values_unread(args, generic.is_some(), comptime) {
                        self.infer(arg);
                    }
                } else {
                    self.error(span.start, format!("cannot call non-function type: {shown}"));
                }
            }
            return Expr::error(span);
        }
        // (of a receiver that is refused nothing more is said, though it has
        // a type, but where the function takes it all the same)
        let taken = match (func.filter(|_| wrong), &value.ty) {
            (Some(id), Ty::Is(have)) => self.funcs[id.0 as usize]
                .params
                .first()
                .is_some_and(|&first| self.types().same(*have, first) || self.types().converts(*have, first)),
            _ => false,
        };
        // (one whose type the numbers of a generic decide is any value of the
        // type that the function takes)
        let first = func.and_then(|id| self.funcs[id.0 as usize].params.first().copied());
        let value = match first.filter(|_| value.unsure()) {
            Some(first) => self.any_value(first, value.span),
            None => value,
        };
        let refused = value.is_error() || value.refused() || self.holds_refused(value.span) || (wrong && !taken);
        if refused || matches!(symbol, Some(Symbol::Other)) || (func.is_none() && generic.is_none() && builtin.is_none()) {
            self.heard.1 += matches!(symbol, Some(Symbol::Other)) as u32;
            let mut shown = vec![self.show_ty(&value.ty)];
            for arg in self.values_unread(args, generic.is_some(), comptime) {
                let arg = self.infer(arg);
                shown.push(self.show_ty(&arg.ty));
            }
            if !refused && !matches!(symbol, Some(Symbol::Other)) {
                let on = &shown[0];
                let message = match hidden {
                    Some((what, ty)) => {
                        format!("no field '{0}' on type {on}, and '{0}' here is the {what} {0}: {ty}, which is no function", name.text)
                    }
                    None => format!("no field '{0}' on type {on}, and no function '{0}' accepts ({1})", name.text, shown.join(", ")),
                };
                self.requirement(at, message);
            }
            return Expr::unknown(&[value], span);
        }
        // A value has no address, and none is taken for it
        let first = match (func, generic) {
            (Some(id), _) => self.funcs[id.0 as usize].params.first().copied(),
            (_, Some(generic)) => self.receiver_type(generic, Some(&value), args, at, &mut comptime),
            _ => None,
        };
        if let Some(message) = first.and_then(|first| self.receiver_by_value(&name.text, &value, first)) {
            self.requirement(at, message);
            for arg in self.values_unread(args, false, comptime) {
                if !self.reads_as_type(arg) {
                    self.infer(arg);
                }
            }
            return Expr::error(span);
        }
        // The call has a place of its own, where the method's name is: the
        // calls of a chain all start where the chain does
        let written = Span::new(at, span.end);
        let mut call = match (func, generic) {
            (Some(id), _) => self.call_func(id, name, Some((receiver, value)), args, written),
            (_, Some(generic)) => self.generic_call(generic, Some(Receiver::Value(receiver, value)), args, written, comptime),
            _ => {
                if !args.iter().all(|a| a.name.is_none() && a.value.is_some()) {
                    self.error(at, format!("'{}' takes positional arguments", name.text));
                    self.arguments_alone(args);
                    return Expr::error(span);
                }
                self.builtin(builtin.expect("a builtin where there is no function"), Some(value), args, written)
            }
        };
        call.span = span;
        call
    }

    /// What is wrong with a receiver that is a value where the function
    /// takes the address of such a one.
    fn receiver_by_value(&mut self, name: &str, receiver: &Expr, first: TyId) -> Option<String> {
        let types = self.types();
        let TyKind::Pointer { to, .. } = *types.kind(types.there(first)) else { return None };
        let taken = match &receiver.ty {
            Ty::Is(have) if types.is_pointer(types.there(*have)) => false,
            // (an array written out is laid out where an `&` says so)
            Ty::Is(have) if types.is_array(*have) && Self::written(receiver) => false,
            Ty::Is(have) => self.same_brand(*have, to) && (self.passes(*have, to) || self.widens_by_parts(*have, to)),
            Ty::Lit(set) => self.literal_problem(receiver, set, to, Taken::Nothing).is_none(),
        };
        if !taken {
            return None;
        }
        let hint = self.address_hint(receiver, Some(first), true);
        let hint = hint.unwrap_or(", which is held in registers and has no address".to_string());
        let (first, shown) = (self.show(first), self.show_ty(&receiver.ty));
        Some(format!("{name} takes {first} first; the receiver is a {shown}{hint}"))
    }

    /// The value that a refused one is said at: of an element of an array
    /// written out, the first, as all of them are of its type.
    fn first_of<'e>(&self, value: &'e Expr) -> &'e Expr {
        match &value.kind {
            ExprKind::Part { of, .. } => match &of.kind {
                ExprKind::Tuple { parts, literal: Some(_), .. } if self.types().is_array(of.ty()) => self.first_of(&parts[0]),
                _ => value,
            },
            _ => value,
        }
    }

    /// Whether a value has a field of a name by itself: one written in a
    /// literal, or one of the type of anything else. The branches of an
    /// `if` agree, and so do the elements of an array one is taken of: the
    /// ones that have names give them to the others.
    fn owns_field(&self, value: &Expr, name: &str) -> bool {
        match &value.kind {
            ExprKind::Tuple { literal: Some(names), .. } if matches!(value.ty, Ty::Is(ty) if self.types().fields(ty).is_some()) => {
                names.iter().any(|written| matches!(written, Some((written, _)) if written == name))
            }
            ExprKind::If { branches, otherwise, .. } => branches
                .iter()
                .map(|(_, block)| block)
                .chain(otherwise.iter())
                .filter_map(|block| block.value.as_deref())
                .any(|v| self.owns_field(v, name)),
            ExprKind::Part { of, .. } if matches!(&of.kind, ExprKind::Tuple { literal: Some(_), .. }) && self.types().is_array(of.ty()) => {
                let ExprKind::Tuple { parts, .. } = &of.kind else { unreachable!() };
                parts.iter().any(|part| self.owns_field(part, name))
            }
            ExprKind::Data(id) | ExprKind::Cell { data: id, .. } if self.open_literals.contains_key(id) => {
                self.owns_field(&self.open_literals[id].value, name)
            }
            _ => matches!(value.ty, Ty::Is(ty) if self.types().has_member(ty, name)),
        }
    }

    fn builtin(&mut self, builtin: Builtin, receiver: Option<Expr>, args: &'a [ast::Arg], span: Span) -> Expr {
        let name = builtin.name();
        let got = args.len() + receiver.is_some() as usize;
        if got != builtin.arity() {
            let plural = if builtin.arity() == 1 { "" } else { "s" };
            let which = if builtin == Builtin::View { ", a type and a pointer or slice" } else { "" };
            self.error(span.start, format!("{name} expects {} argument{plural}{which}, got {got}", builtin.arity()));
            return Expr::error(span);
        }
        if builtin == Builtin::View {
            return self.view(receiver, args, span);
        }
        let mut values: Vec<Expr> = receiver.into_iter().collect();
        for arg in args {
            values.push(self.infer(arg.value.unwrap()));
        }
        if values.iter().any(Expr::is_error) {
            return Expr::unknown(&values, span);
        }
        // (a brand is compared, never computed with: `min` and `max` compare)
        if values.iter().any(|v| self.brand_ty(&v.ty).is_some()) {
            return self.brand_builtin(builtin, values, span);
        }
        if values.iter().any(|v| self.param_of(&v.ty).is_some()) {
            return self.param_builtin(builtin, values, span);
        }
        match builtin {
            Builtin::Sqrt | Builtin::Ceil | Builtin::Floor | Builtin::Trunc | Builtin::Nearest | Builtin::Copysign => {
                // Floats: the operands meet at the wider type, and a literal
                // takes it, or is an f64 among literals
                let mut ty = None;
                for value in &values {
                    let Ty::Is(own) = value.ty else { continue };
                    if !self.types().is_float(own) {
                        let shown = self.show(own);
                        let cast = if self.types().is_int(own) { ": write a cast" } else { "" };
                        self.error(value.span.start, format!("{name} requires a float type, got {shown}{cast}"));
                        return Expr::error(span);
                    }
                    ty = Some(if ty == Some(TyId::F64) { TyId::F64 } else { own });
                }
                let ty = ty.unwrap_or(TyId::F64);
                let values: Vec<Expr> = values.into_iter().map(|v| self.coerce(v, ty, &format!("{name}: "))).collect();
                if values.iter().any(Expr::is_error) {
                    return Expr::unknown(&values, span);
                }
                let mut value = Expr { kind: ExprKind::Builtin(builtin, values), ty: is(ty), span };
                if !self.fold(&mut value) {
                    return Expr::error(span);
                }
                value
            }
            Builtin::Clz | Builtin::Ctz | Builtin::Popcnt => {
                let value = values.remove(0);
                let written = self.show_ty(&value.ty);
                let literal = matches!(value.ty, Ty::Lit(_));
                let value = self.defaulted(value, Taken::Nothing);
                if value.is_error() {
                    return Expr::unknown(&[value], span);
                }
                let ty = value.ty();
                match self.types().int(ty) {
                    Some((bits, _)) if bits <= 64 => {}
                    _ => {
                        let shown = if literal { written } else { self.show(ty) };
                        self.error(value.span.start, format!("{name} requires an integer type, got {shown}"));
                        return Expr::error(span);
                    }
                }
                Expr { kind: ExprKind::Builtin(builtin, vec![value]), ty: is(TyId::U8), span }
            }
            Builtin::Abs | Builtin::Min | Builtin::Max => self.numeric_builtin(builtin, values, span),
            Builtin::Cstr | Builtin::CstrLen => self.scanned(builtin, values.remove(0), span),
            Builtin::View => unreachable!("its first argument is a type"),
            Builtin::MulHi => {
                // The product is of two u64s: that is the type the operands meet at
                let mut ok = true;
                let mut operands = Vec::new();
                for value in values {
                    let integer = match &value.ty {
                        Ty::Is(ty) => self.types().is_int(*ty),
                        Ty::Lit(set) => set.is_int(),
                    };
                    if !integer {
                        let shown = self.show_ty(&value.ty);
                        self.error(value.span.start, format!("{name} requires an integer type, got {shown}"));
                        ok = false;
                        break;
                    }
                    let value = self.coerce(value, TyId::U64, "mul_hi: ");
                    if value.is_error() {
                        ok = false;
                        break;
                    }
                    operands.push(value);
                }
                let kind = if ok { ExprKind::Builtin(builtin, operands) } else { ExprKind::Error };
                Expr { kind, ty: is(TyId::U64), span }
            }
        }
    }

    /// `min`, `max` and `abs`: the operands agree on a type as an operator's
    /// do, and literals alone are a literal type.
    pub(super) fn numeric_builtin(&mut self, builtin: Builtin, mut values: Vec<Expr>, span: Span) -> Expr {
        let name = builtin.name();
        if values.iter().all(|v| matches!(v.ty, Ty::Lit(_))) {
            let ints = values.iter().filter(|v| matches!(&v.ty, Ty::Lit(set) if set.is_int())).count();
            if ints != 0 && ints != values.len() {
                let int = values.iter().find(|v| matches!(&v.ty, Ty::Lit(set) if set.is_int())).unwrap();
                self.error(int.span.start, format!("integer and float literals do not mix: {}", as_floats(int)));
                return Expr::error(span);
            }
            let sets: Vec<LitSet> = values
                .iter()
                .map(|v| match &v.ty {
                    Ty::Lit(set) => set.clone(),
                    Ty::Is(_) => unreachable!(),
                })
                .collect();
            let Some(set) = self.lift_builtin(builtin, &sets, span) else { return Expr::error(span) };
            return Expr { kind: ExprKind::Builtin(builtin, values), ty: Ty::Lit(set), span };
        }
        let concrete: Vec<(TyId, Span)> = values
            .iter()
            .filter_map(|v| match v.ty {
                Ty::Is(ty) => Some((ty, v.span)),
                Ty::Lit(_) => None,
            })
            .collect();
        for &(ty, at) in &concrete {
            if !self.types().is_number(ty) {
                let shown = self.show(ty);
                self.error(at.start, format!("{name} requires a numeric type, got {shown}"));
                return Expr::error(span);
            }
        }
        // One of the types takes the others by widening
        let bases: Vec<TyId> = concrete.iter().map(|&(ty, _)| self.program.types.base(ty)).collect();
        let common = bases.iter().copied().find(|&candidate| bases.iter().all(|&ty| self.types().widens(ty, candidate)));
        let Some(common) = common else {
            let types = self.types();
            if let Some(float) = bases.iter().copied().find(|&ty| types.is_float(ty)) {
                if let Some(&(_, int)) = concrete.iter().find(|&&(ty, _)| types.is_int(ty)) {
                    let message =
                        format!("an integer never becomes a float implicitly: write {} to {}", self.cast_operand(int), types.show(float));
                    self.error(int.start, message);
                    return Expr::error(span);
                }
            }
            let mut shown: Vec<String> = concrete.iter().map(|&(ty, _)| self.show(ty)).collect();
            shown.sort();
            shown.dedup();
            self.error(span.start, format!("{name}: mismatched operands: {} (write a cast, as in x as T)", shown.join(" and ")));
            return Expr::error(span);
        };
        if self.types().is_int(common) {
            if let Some(float) = values.iter().find_map(|v| match &v.ty {
                Ty::Lit(set) if !set.is_int() => Some(set.clone()),
                _ => None,
            }) {
                let (ty, at) = concrete[0];
                let message = format!(
                    "float literal {} meets {}: write {} to {}",
                    float.show_written(),
                    self.show(ty),
                    self.cast_operand(at),
                    self.float_shown()
                );
                self.error(at.start, message);
                return Expr::error(span);
            }
        }
        // What a `min` is at most: the least of what its operands are
        let mut least: Option<Count> = None;
        for value in &values {
            let bound = match (&value.ty, value.known()) {
                (_, Some((number, _))) if number.count().is_some() => number.count().map(|n| n.plus(1u32)),
                (Ty::Is(ty), _) => self.types().bound(*ty),
                (Ty::Lit(LitSet::Ints(all)), _) => {
                    all.iter().max().filter(|n| !n.is_negative()).and_then(|n| Const::Int(n + BigInt::one()).count())
                }
                _ => None,
            };
            least = Count::least_of(least.into_iter().chain(bound));
        }
        // What a `max` is at most: the most of what its operands are. So is
        // the `abs` of a number that has no sign, which is the number
        let widest = match builtin {
            Builtin::Max | Builtin::Abs => {
                let types: Vec<TyId> = values.iter().map(|v| self.id_of(&v.ty)).collect();
                Some(self.with_bounds(common, types.into_iter().zip(values.iter().map(Some))))
            }
            _ => None,
        };
        let prefix = format!("{name}: ");
        let mut operands = Vec::new();
        for value in values.drain(..) {
            let value = self.coerce(value, common, &prefix);
            if value.is_error() {
                return Expr::unknown(&[value], span);
            }
            operands.push(value);
        }
        let mut value = Expr { kind: ExprKind::Builtin(builtin, operands), ty: is(common), span };
        if !self.fold(&mut value) {
            return Expr::error(span);
        }
        if builtin == Builtin::Min && matches!(self.types().int(common), Some((_, false))) {
            if let Some(bound) = least {
                value.ty = is(self.program.types.ranged(common, bound));
            }
        }
        if let Some(widest) = widest {
            value.ty = is(widest);
        }
        value
    }

    /// `min`, `max` or `abs` of literal types: every result there may be.
    fn lift_builtin(&mut self, builtin: Builtin, sets: &[LitSet], span: Span) -> Option<LitSet> {
        if sets.iter().any(|set| set.len() > MAX_VALUES) {
            self.error(span.start, "too many values: write a type");
            return None;
        }
        let set = match sets {
            [LitSet::Ints(xs)] => LitSet::Ints(dedup(xs.iter().map(|x| x.abs()))),
            [LitSet::Floats(xs)] => LitSet::Floats(dedup(xs.iter().map(|x| Float::exact(x.value.abs())))),
            [LitSet::Ints(xs), LitSet::Ints(ys)] => {
                let pick = |x: &BigInt, y: &BigInt| if (builtin == Builtin::Min) == (x < y) { x.clone() } else { y.clone() };
                LitSet::Ints(dedup(xs.iter().flat_map(|x| ys.iter().map(move |y| pick(x, y)))))
            }
            [LitSet::Floats(xs), LitSet::Floats(ys)] => {
                let min = builtin == Builtin::Min;
                LitSet::Floats(dedup(
                    xs.iter().flat_map(|x| ys.iter().map(move |y| Float::computed(consts::float_min_max(min, x.value, y.value)))),
                ))
            }
            _ => return None,
        };
        if set.len() > MAX_VALUES {
            self.error(span.start, "too many values: write a type");
            return None;
        }
        Some(set)
    }

    /// An `if` whose value is used. Its branches that reach their end are a
    /// set (rule 2): their values agree on a type, or are literals together.
    #[inline(never)]
    pub(super) fn if_value(
        &mut self,
        branches: &[ast::IfBranch],
        else_block: Option<ast::BlockId>,
        span: Span,
        layout: Option<TyId>,
    ) -> Expr {
        // An `if` that is the value of a branch of another is no set of
        // its own: its branches are branches of the other, and all of them
        // are held to one type where the outermost ends
        let inner = self.branch_if.take() == Some(span);
        let from = self.branch_ifs.len();
        let value = self.if_branches(branches, else_block, span, layout, inner);
        if !unsettled(&value) {
            let ids = self.branch_ifs.split_off(from.min(self.branch_ifs.len()));
            if !value.is_error() {
                for id in ids {
                    self.saw_type(id, &value.ty);
                }
            }
        }
        value
    }

    fn if_branches(
        &mut self,
        branches: &[ast::IfBranch],
        else_block: Option<ast::BlockId>,
        span: Span,
        layout: Option<TyId>,
        inner: bool,
    ) -> Expr {
        // (a branch that ends gives its value, reached or not)
        self.goes_on();
        // Branches that take every variant of one variable apart are a set
        // as those of an `if` with an `else` are: one of them runs
        let chain = self.variant_chain(branches);
        let valued = else_block.is_some() || chain.is_some();
        let mut out: Vec<(Expr, hir::Block, Arrives)> = Vec::new();
        let mut after: Assigned = None;
        let mut unknown = false;
        for branch in branches {
            let arm = self.arm(&branch.cond, branch.at, "if let", branch.block);
            unknown |= arm.unknown;
            self.state = arm.when_true;
            let mut block = self.value_block(branch.block, valued, layout);
            self.end_arm(arm.binds, &mut block.stmts);
            let ends = self.ends(&block);
            after = self.path_joins(after);
            self.state = arm.when_false;
            out.push((arm.cond, block, ends));
        }
        self.taken_again(&chain);
        let nothing = || hir::Block { stmts: vec![Stmt::NoVariant], value: None };
        let gives = out.iter().any(|(_, block, ends)| *ends == Arrives::Value && block.value.as_ref().is_some_and(|v| !v.is_nothing()));
        let (otherwise, else_ends) = match (else_block, &chain) {
            (Some(else_block), _) => {
                let otherwise = self.value_block(else_block, true, layout);
                let ends = self.ends(&otherwise);
                self.state = self.path_joins(after);
                (otherwise, ends)
            }
            (None, Some(chain)) if chain.missing.is_empty() => {
                // Nothing is reached where none runs. Of an enum of two
                // variants the last branch is the one left, with no test.
                self.state = after;
                match out.pop() {
                    Some((cond, mut block, ends)) if chain.two => {
                        block.stmts.insert(0, Stmt::Known(cond));
                        (block, ends)
                    }
                    Some(last) => {
                        out.push(last);
                        (nothing(), Arrives::Nothing)
                    }
                    None => (nothing(), Arrives::Nothing),
                }
            }
            (None, Some(chain)) if gives => {
                // Used as a value, it has none where none of its branches
                // runs: said once, and it has the type its branches give
                let missing: Vec<String> = chain.missing.iter().map(|name| format!("'{name}'")).collect();
                let each = if missing.len() == 1 { "it" } else { "each" };
                self.error(
                    span.start,
                    format!(
                        "this if has a value only where one of its branches runs, and it takes no {}: add an elif let for {each}, or an else",
                        missing.join(", ")
                    ),
                );
                self.state = self.path_joins(after);
                (nothing(), Arrives::Nothing)
            }
            (None, _) => {
                // With no else there is no value: the type is ()
                self.state = self.path_joins(after);
                // (unless a value taken apart is refused: whether its
                // branches name every variant is not known, and what is
                // wrong was said of the value)
                if unknown {
                    return Expr::error(span);
                }
                let mut branches = Vec::with_capacity(out.len());
                for (cond, mut block, _) in out {
                    if let Some(value) = block.value.take() {
                        let value = self.dropped(*value);
                        self.last_runs(value, &mut block.stmts);
                    }
                    branches.push((cond, block));
                }
                return Expr { kind: ExprKind::If { branches, otherwise: None, arrives: Arrives::Value }, ty: is(TyId::UNIT), span };
            }
        };
        out.push((Expr::error(span), otherwise, else_ends));

        // A branch that reaches its end with no value: the `if` has none,
        // and what the others give is dropped
        // (a value of no type is none: an `if` with no else)
        let any = |what: Arrives| out.iter().any(|(.., ends)| *ends == what);
        let arrives = [Arrives::Value, Arrives::Trap].into_iter().find(|&what| any(what)).unwrap_or(Arrives::Nothing);
        // (`()` written out is a value, which has to agree with the others)
        let written = |value: &Expr| matches!(&value.kind, ExprKind::Tuple { parts, .. } if parts.is_empty());
        let none = |value: &Expr| value.is_nothing() && !written(value);
        let unit = out.iter().any(|(_, block, ends)| *ends == Arrives::Value && block.value.as_deref().is_none_or(none));
        let ty = if unit {
            // (where a condition is refused that is what is wrong with it)
            if out[..out.len() - 1].iter().any(|(cond, ..)| cond.is_error()) {
                return Expr::unknown_if(out.iter().any(|(cond, ..)| cond.unsure()), span);
            }
            for (_, block, _) in out.iter_mut() {
                if let Some(value) = block.value.take() {
                    let value = self.dropped(*value);
                    self.last_runs(value, &mut block.stmts);
                }
            }
            is(TyId::UNIT)
        } else {
            // What follows a way out of a branch is never its value: it is
            // a statement there, which control does not reach, and it takes
            // no type from what the others give. An `if` that traps is the
            // value of its branch, with none to give
            for (_, block, ends) in out.iter_mut() {
                let none = match ends {
                    Arrives::Value => false,
                    Arrives::Nothing => true,
                    Arrives::Trap => arrives == Arrives::Trap && !inner,
                };
                if *ends != Arrives::Value {
                    if let Some(value) = block.value.take_if(|value| none || !unsettled(value)) {
                        let value = self.dropped(*value);
                        self.last_runs(value, &mut block.stmts);
                    }
                }
            }
            // The set: the values of the branches control reaches the end
            // of, and for one that is an `if` the values of its branches
            let mut members: Vec<&mut Expr> = Vec::new();
            for (_, block, ends) in out.iter_mut() {
                if let (Arrives::Value, Some(value)) = (*ends, block.value.as_deref_mut()) {
                    branch_members(value, &mut members);
                }
            }
            if members.iter().any(|m| m.is_error()) {
                let ty = self.others_agree(members, Set::Branches, layout).unwrap_or(TyId::ERROR);
                return Expr { kind: ExprKind::Error, ty: is(ty), span };
            }
            if inner && arrives != Arrives::Nothing {
                // (the `if` this one is a branch of holds them to a type)
                is(TyId::ERROR)
            } else if members.is_empty() {
                is(TyId::UNIT)
            } else {
                match self.agree(&mut members, Set::Branches, layout) {
                    Some(ty) => {
                        for (_, block, _) in out.iter_mut() {
                            if let Some(value) = block.value.as_deref_mut() {
                                settle_branches(value, &ty);
                            }
                        }
                        ty
                    }
                    None => return Expr::error(span),
                }
            }
        };
        let (_, otherwise, _) = out.pop().unwrap();
        let branches = out.into_iter().map(|(cond, block, _)| (cond, block)).collect();
        Expr { kind: ExprKind::If { branches, otherwise: Some(otherwise), arrives }, ty, span }
    }

    /// What comes to the end of a branch that was just checked, as its
    /// value is asked for there. One that traps gives its value all the
    /// same, and where it has none, or one that is an `if` none of whose
    /// branches gives one, the trap stands in for it.
    fn ends(&self, block: &hir::Block) -> Arrives {
        let gives = |value: &Expr| !matches!(value.kind, ExprKind::If { arrives: Arrives::Trap | Arrives::Nothing, .. });
        match &self.state {
            None => Arrives::Nothing,
            Some(state) if state.trapped && !block.value.as_deref().is_some_and(gives) => Arrives::Trap,
            Some(_) => Arrives::Value,
        }
    }

    /// A branch's value that is no value after all, as a statement. Of an
    /// `if` whose branches were left to the `if` around it, each branch's.
    fn dropped(&mut self, mut value: Expr) -> Expr {
        if !unsettled(&value) {
            return self.defaulted(value, Taken::Nothing);
        }
        if let ExprKind::If { branches, otherwise, .. } = &mut value.kind {
            for block in branches.iter_mut().map(|(_, block)| block).chain(otherwise.iter_mut()) {
                if let Some(member) = block.value.take() {
                    let member = self.dropped(*member);
                    self.last_runs(member, &mut block.stmts);
                }
            }
        }
        value.ty = is(TyId::UNIT);
        value
    }

    /// A value as the last statement of a block.
    fn last_runs(&self, value: Expr, out: &mut Vec<Stmt>) {
        let (at, last) = (value.span.start, out.len());
        out.push(Stmt::Expr(value));
        self.places(at, last, out);
    }

    /// A block whose last statement, where it is an expression, is its value.
    /// `wanted`: the value is used; else it is dropped as any statement's.
    fn value_block(&mut self, block: ast::BlockId, wanted: bool, layout: Option<TyId>) -> hir::Block {
        let ast = self.ast;
        let stmts = &ast.block(block).stmts;
        self.deeper(1);
        self.scopes.push(Default::default());
        self.block_begins();
        let mut tail = match stmts.last().map(|&s| &ast.stmt(s).kind) {
            Some(ast::StmtKind::Expr(e)) if wanted || self.leaves_variants(*e) => Some(*e),
            _ => None,
        };
        let count = stmts.len() - usize::from(tail.is_some());
        let mut stmts = self.statements_before(stmts, count);
        // (the trap `unreachable` is a statement, and no value: asked past
        // the statements that may declare the name)
        let last = stmts.len();
        if let Some(e) = tail.take_if(|e| self.is_unreachable(*e)) {
            stmts.push(Stmt::Unreachable);
            self.places(ast.expr(e).span.start, last, &mut stmts);
            self.leaves();
        }
        // (the value is the expression of a statement, where a `let`
        // written in it would be declared)
        if let (Some(_), Some(&last)) = (tail, ast.block(block).stmts.last()) {
            let span = ast.stmt(last).span;
            self.cx.stmts.push((span.start, span.end, span.start));
        }
        // (the value is the expression of a statement)
        self.deeper(1);
        // (a value that is an `if`, in parentheses or not, is its branches)
        let mut around = Vec::new();
        if let Some(mut id) = tail {
            around.push(id);
            while let ast::ExprKind::Paren(inside) = &ast.expr(id).kind {
                id = *inside;
                around.push(id);
            }
            // (so is one that takes every variant of a variable apart)
            if let ast::ExprKind::If { branches, else_block } = &ast.expr(id).kind {
                if else_block.is_some() || self.variant_chain(branches).is_some_and(|chain| chain.missing.is_empty()) {
                    self.branch_if = Some(ast.expr(id).span);
                }
            }
        }
        if tail.is_some() {
            self.goes_on();
        }
        let mut value = tail.map(|e| Box::new(self.part_with(e, layout)));
        self.branch_if = None;
        if value.as_deref().is_some_and(unsettled) {
            self.branch_ifs.extend(around);
        }
        self.shallower(1);
        if !wanted {
            // (a value that is not used is a statement after all)
            if let Some(value) = value.take() {
                let value = self.dropped(*value);
                self.last_runs(value, &mut stmts);
            }
        }
        // (the deferred calls run after the value)
        if value.is_some() {
            self.falls_off(&[]);
        } else {
            self.falls_off(&stmts);
        }
        self.shallower(1);
        self.block_ends();
        self.end_scope();
        hir::Block { stmts, value }
    }

    /// Whether an expression at the end of a branch is `if let`s that take
    /// one name's variants apart and leave some out: where its branches
    /// give values that is said, also where the value is not used.
    fn leaves_variants(&mut self, e: ExprId) -> bool {
        match &self.ast.expr(e).kind {
            ast::ExprKind::If { branches, else_block: None } => self.variant_chain(branches).is_some_and(|chain| !chain.missing.is_empty()),
            _ => false,
        }
    }

    /// Whether a value is an `if` that gives one: the values of its
    /// branches. (An `if` with a type written on it is one value.)
    pub(super) fn is_choice(&self, value: &Expr) -> bool {
        matches!(value.kind, ExprKind::If { otherwise: Some(_), .. })
            && value.span.text(self.source).trim_end_matches([')', ' ', '\n']).ends_with('}')
    }
    /// A member of a set as the type the set agreed on. A member that is an
    /// `if` is the values of its branches: each of them takes the type.
    pub(super) fn joined(&mut self, mut value: Expr, ty: TyId) -> Expr {
        let other = matches!(value.ty, Ty::Is(have) if have != ty && !have.is_error());
        if !other || !self.is_choice(&value) {
            // (what is wrong is said at the member, parentheses and all)
            let around = std::mem::replace(&mut self.part_of_literal, true);
            let value = self.coerce(value, ty, "");
            self.part_of_literal = around;
            return value;
        }
        let ExprKind::If { branches, otherwise: Some(otherwise), .. } = &mut value.kind else { unreachable!() };
        let (mut refused, mut unsure) = (false, false);
        for block in branches.iter_mut().map(|(_, block)| block).chain(std::iter::once(otherwise)) {
            if let Some(member) = block.value.take() {
                let member = self.joined(*member, ty);
                (refused, unsure) = (refused | member.is_error(), unsure | member.unsure());
                block.value = Some(Box::new(member));
            }
        }
        if refused {
            return Expr::unknown_if(unsure, value.span);
        }
        value.ty = is(ty);
        value
    }

    /// Whether a value of the type cannot be cast: a struct, an array, a
    /// slice or the address of an array.
    pub(super) fn uncast(&self, ty: TyId) -> bool {
        let types = self.types();
        let row = matches!(types.held(ty), TyKind::Tuple(_) | TyKind::Array { .. } | TyKind::Many { .. } | TyKind::Terminated { .. });
        row || types.is_unit(ty) || types.holds_slice(ty) || types.pointed_len(ty).is_some()
    }

    /// The branches of an `if` that agree on no type, and how to make them.
    /// (Every branch is named, a literal too, where the first is.)
    pub(super) fn branches_differ(&mut self, at: u32, types: &[TyId], shown: Vec<String>) {
        let bases: Vec<TyId> = types.iter().map(|&ty| self.program.types.base(ty)).collect();
        let what = if types.iter().any(|&ty| self.uncast(ty)) {
            let shown = super::values::type_names(shown);
            format!("{shown}: give the value its type, as in let v: T = ..., and each branch is checked against T")
        } else if bases.iter().all(|&ty| self.types().is_number_or_literal(ty)) {
            format!("{} (write a cast, as in x as T)", listed(shown))
        } else {
            format!("{} (cast one explicitly)", listed(shown))
        };
        self.error(at, format!("branches have different types: {what}"));
    }

    /// The branches of a set agree on no type.
    fn members_differ(&mut self, members: &[&mut Expr]) {
        let types: Vec<TyId> = members.iter().map(|m| self.id_of(&m.ty)).collect();
        let shown = members.iter().map(|m| self.show_ty(&m.ty)).collect();
        self.branches_differ(members.first().map_or(0, |m| m.span.start), &types, shown);
    }

    /// Rule 2 for a set: the concrete members agree on one type, which the
    /// literal members take; a set of literals alone is a literal type.
    pub(super) fn agree_set(&mut self, members: &mut [&mut Expr]) -> Option<Ty> {
        let concrete: Vec<TyId> = members
            .iter()
            .filter_map(|m| match m.ty {
                Ty::Is(ty) => Some(ty),
                Ty::Lit(_) => None,
            })
            .collect();
        if concrete.is_empty() {
            let mut all: Option<LitSet> = None;
            for member in members.iter() {
                let Ty::Lit(set) = &member.ty else { unreachable!() };
                all = match &all {
                    None => Some(set.clone()),
                    Some(sofar) => match sofar.union(set) {
                        Some(both) => Some(both),
                        None => {
                            let int = members.iter().find(|m| matches!(&m.ty, Ty::Lit(s) if s.is_int())).unwrap();
                            self.error(int.span.start, format!("integer and float literals do not mix: {}", as_floats(int)));
                            return None;
                        }
                    },
                };
            }
            return all.map(Ty::Lit);
        }
        // (each literal meets a type parameter by itself: what is wrong with
        // one is said of it)
        let types = self.types();
        let param = concrete[0];
        if types.param(param).is_some() && concrete.iter().all(|&ty| types.same(ty, param)) {
            // (each says what is wrong with it)
            let mut settled = true;
            for member in members.iter_mut() {
                settled &= self.settle(member, param);
            }
            return settled.then_some(is(param));
        }
        // A literal among what is no number agrees with none of it
        if members.iter().any(|m| matches!(m.ty, Ty::Lit(_))) && !concrete.iter().all(|&ty| types.is_number(ty)) {
            self.members_differ(members);
            return None;
        }
        // An integer among floats is said at the integer, as an operand is
        let types = self.types();
        let integer = members.iter().find(|m| matches!(m.ty, Ty::Is(ty) if types.is_int(ty)));
        let float = concrete.iter().copied().find(|&ty| types.is_float(ty));
        // (an integer and a float, whatever else is among them)
        if let (Some(integer), true) = (integer, float.is_some() || concrete.iter().all(|&ty| types.is_number(ty))) {
            let literal = members.iter().find_map(|m| match &m.ty {
                Ty::Lit(set) if !set.is_int() => Some(set),
                _ => None,
            });
            // (the operand as it is written is looked for only where it is said)
            let message = match (float, literal) {
                (Some(float), _) => {
                    let operand = self.cast_operand(integer.span);
                    Some(format!("an integer never becomes a float implicitly: write {operand} to {}", types.show(float)))
                }
                (None, Some(set)) => {
                    let (operand, to) = (self.cast_operand(integer.span), self.float_shown());
                    Some(format!("float literal {} meets {}: write {operand} to {to}", set.show_written(), types.show(integer.ty())))
                }
                (None, None) => None,
            };
            if let Some(message) = message {
                let at = integer.span.start;
                self.error(at, message);
                return None;
            }
        }
        // One of the types takes all the others by widening
        let bases: Vec<TyId> = concrete.iter().map(|&ty| self.program.types.base(ty)).collect();
        let agreed = bases.iter().copied().find(|&candidate| bases.iter().all(|&ty| self.types().widens(ty, candidate)));
        let Some(agreed) = agreed else {
            self.members_differ(members);
            return None;
        };
        // The value keeps the largest of the members' bounds
        let types: Vec<TyId> = members.iter().map(|m| self.id_of(&m.ty)).collect();
        let joined = self.with_bounds(agreed, types.iter().copied().zip(members.iter().map(|m| Some(&**m))));
        // (each member keeps its own bound in the type agreed on: where
        // the set is given to a narrower type, the member that does not
        // fit is the one that is refused)
        let own: Vec<TyId> = types.iter().zip(members.iter()).map(|(&ty, m)| self.own_bound(agreed, ty, m)).collect();
        // (each member that does not fit says so)
        let mut refused = false;
        for (member, own) in members.iter_mut().zip(own) {
            let span = member.span;
            let value = std::mem::replace(&mut **member, Expr::error(span));
            let mut value = self.joined(value, agreed);
            refused |= value.is_error();
            if !value.is_error() && value.known().is_none() && !matches!(value.kind, ExprKind::If { .. }) {
                value.ty = is(own);
            }
            **member = value;
        }
        if refused {
            return None;
        }
        Some(is(joined))
    }
}

/// Whether a value is an `if` whose branches are not held to a type yet:
/// the `if` it is a branch of does that.
fn unsettled(value: &Expr) -> bool {
    matches!(value.kind, ExprKind::If { otherwise: Some(_), .. }) && value.ty == is(TyId::ERROR)
}

/// The values of a set of branches: a value, or for an `if` left to the
/// set the values of its branches.
fn branch_members<'e>(value: &'e mut Expr, out: &mut Vec<&'e mut Expr>) {
    if !unsettled(value) {
        out.push(value);
        return;
    }
    if let ExprKind::If { branches, otherwise, .. } = &mut value.kind {
        for block in branches.iter_mut().map(|(_, block)| block).chain(otherwise.iter_mut()) {
            if let Some(member) = block.value.as_deref_mut() {
                branch_members(member, out);
            }
        }
    }
}

/// The type its set agreed on, for each `if` that was left to the set, but
/// for one of nones alone. Whether the value is a none that has met no type.
fn settle_branches(value: &mut Expr, ty: &Ty) -> bool {
    if !unsettled(value) {
        return value.ty == is(TyId::NONE);
    }
    let (mut none, mut any) = (true, false);
    if let ExprKind::If { branches, otherwise, .. } = &mut value.kind {
        for block in branches.iter_mut().map(|(_, block)| block).chain(otherwise.iter_mut()) {
            if let Some(member) = block.value.as_deref_mut() {
                (none, any) = (settle_branches(member, ty) && none, true);
            }
        }
    }
    none &= any;
    value.ty = if none { is(TyId::NONE) } else { ty.clone() };
    none
}

/// Where an expression starts inside the parentheses around the whole of
/// it: `((a + b))` starts at `a`, and `(a) + b` where it is written.
pub(super) fn ungrouped_span(source: &str, span: Span) -> Span {
    let bytes = source.as_bytes();
    let (mut start, mut end) = (span.start as usize, (span.end as usize).min(bytes.len()));
    loop {
        if end <= start || bytes[start] != b'(' || bytes[end - 1] != b')' {
            return Span { start: start as u32, end: end as u32 };
        }
        // The first parenthesis closes at the last one, and not before
        let mut depth = 0usize;
        let closes_at = bytes[start..end].iter().position(|b| {
            depth = match b {
                b'(' => depth + 1,
                b')' => depth - 1,
                _ => depth,
            };
            depth == 0
        });
        if closes_at != Some(end - start - 1) {
            return Span { start: start as u32, end: end as u32 };
        }
        start += 1;
        end -= 1;
        while start < end && bytes[start].is_ascii_whitespace() {
            start += 1;
        }
        while end > start && bytes[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
    }
}

/// Where that is.
pub(super) fn ungrouped(source: &str, span: Span) -> u32 {
    ungrouped_span(source, span).start
}

/// An operator that is refused. One that gives a bool gives one all the
/// same: what is wrong with its operands says nothing of the place it is
/// given to.
fn refused_operator(op: BinOp, span: Span) -> Expr {
    let ty = if op.is_test() { TyId::BOOL } else { TyId::ERROR };
    Expr { kind: ExprKind::Error, ty: is(ty), span }
}

/// Whether an expression is literals and operations on them alone: nothing
/// in it runs.
pub(super) fn literals_alone(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Const(_) => true,
        ExprKind::Neg(a) | ExprKind::Complement(a) => literals_alone(a),
        ExprKind::Binary(_, a, b) | ExprKind::ShrExact(a, b) => literals_alone(a) && literals_alone(b),
        ExprKind::Builtin(_, operands) => operands.iter().all(literals_alone),
        // (a part of a literal of numbers alone is its number already;
        // any other part computes what it is a part of)
        ExprKind::Part { .. } | ExprKind::After(..) | ExprKind::Tuple { .. } | ExprKind::Repeat(..) => false,
        ExprKind::Size(_) | ExprKind::Known { .. } => false,
        ExprKind::Variant { .. } | ExprKind::Tag(_) | ExprKind::Payload { .. } | ExprKind::Held { .. } => false,
        ExprKind::Error | ExprKind::AtFloat | ExprKind::Local(..) | ExprKind::Global(..) | ExprKind::Not(_) | ExprKind::Convert(..) => {
            false
        }
        ExprKind::Compare(..) | ExprKind::And(..) | ExprKind::Or(..) | ExprKind::Call(..) | ExprKind::If { .. } => false,
        // (memory is read where the program runs)
        ExprKind::At { .. } | ExprKind::Move { .. } | ExprKind::Element { .. } | ExprKind::Range { .. } | ExprKind::View { .. } => false,
        ExprKind::Coalesce { .. } | ExprKind::None | ExprKind::IsNone { .. } | ExprKind::Bind { .. } => false,
        ExprKind::Offset { .. } | ExprKind::Data(_) | ExprKind::Cell { .. } | ExprKind::Stored | ExprKind::Promised { .. } => false,
    }
}

/// Whether a float type holds integers written as floats.
pub(super) fn floats_hold(types: &Types, values: &[BigInt], ty: TyId) -> bool {
    values.iter().all(|v| v.to_f64().is_some_and(|v| if *types.kind(ty) == TyKind::F32 { (v as f32).is_finite() } else { v.is_finite() }))
}

/// How an integer literal among floats is written as one.
pub(super) fn as_floats(int: &Expr) -> String {
    if let (ExprKind::Const(_), Ty::Lit(set)) = (&int.kind, &int.ty) {
        return format!("write {}.0", set.show_values());
    }
    let mut operators = Vec::new();
    operators_of(int, &mut operators);
    if let Some(integers) = operators.iter().find(|op| !matches!(**op, "+" | "-" | "*" | "/")) {
        return format!("floats have no '{integers}', so write the value as a float");
    }
    let fraction = if operators.contains(&"/") { ", whose '/' keeps the fraction" } else { "" };
    format!("write the literals it is made of as floats{fraction}")
}

/// The operators a constant is computed with, through its branches.
fn operators_of(e: &Expr, out: &mut Vec<&'static str>) {
    match &e.kind {
        ExprKind::Binary(op, a, b) | ExprKind::Compare(op, a, b) => {
            out.push(op.text());
            operators_of(a, out);
            operators_of(b, out);
        }
        ExprKind::ShrExact(a, b) => {
            out.push(">>");
            operators_of(a, out);
            operators_of(b, out);
        }
        ExprKind::And(a, b) | ExprKind::Or(a, b) => {
            out.push(if matches!(e.kind, ExprKind::And(..)) { "&&" } else { "||" });
            operators_of(a, out);
            operators_of(b, out);
        }
        ExprKind::Neg(a) | ExprKind::Complement(a) | ExprKind::Not(a) => {
            out.push(match e.kind {
                ExprKind::Neg(_) => "-",
                ExprKind::Complement(_) => "~",
                _ => "!",
            });
            operators_of(a, out);
        }
        ExprKind::If { branches, otherwise, .. } => {
            for block in branches.iter().map(|(_, block)| block).chain(otherwise.iter()) {
                if let Some(value) = &block.value {
                    operators_of(value, out);
                }
            }
        }
        // (no operator of the value's own)
        ExprKind::Part { .. } | ExprKind::After(..) | ExprKind::Tuple { .. } | ExprKind::Repeat(..) => {}
        ExprKind::Size(_) | ExprKind::Known { .. } => {}
        ExprKind::Variant { .. } | ExprKind::Tag(_) | ExprKind::Payload { .. } | ExprKind::Held { .. } => {}
        ExprKind::Error | ExprKind::AtFloat | ExprKind::Const(_) | ExprKind::Local(..) | ExprKind::Global(..) => {}
        ExprKind::Convert(..) | ExprKind::Call(..) | ExprKind::Builtin(..) => {}
        ExprKind::At { .. } | ExprKind::Move { .. } | ExprKind::Element { .. } | ExprKind::Range { .. } | ExprKind::View { .. } => {}
        ExprKind::Coalesce { .. } | ExprKind::None | ExprKind::IsNone { .. } | ExprKind::Bind { .. } => {}
        ExprKind::Offset { .. } | ExprKind::Data(_) | ExprKind::Cell { .. } | ExprKind::Stored | ExprKind::Promised { .. } => {}
    }
}

/// The first literal of an expression that an `i32` cannot hold and an
/// `i64` can, where it is, and whether it is a part of the value (not an
/// operand it is computed from).
pub(super) fn large_leaf(types: &Types, value: &Expr, part: bool) -> Option<(BigInt, Span, bool)> {
    if !matches!(value.ty, Ty::Lit(_)) {
        return None;
    }
    match &value.kind {
        ExprKind::Const(Const::Int(n)) => {
            (!consts::int_fits(types, n, TyId::I32) && consts::int_fits(types, n, TyId::I64)).then(|| (n.clone(), value.span, part))
        }
        ExprKind::Neg(a) | ExprKind::Complement(a) => large_leaf(types, a, false),
        ExprKind::Binary(_, a, b) | ExprKind::ShrExact(a, b) => large_leaf(types, a, false).or_else(|| large_leaf(types, b, false)),
        ExprKind::If { branches, otherwise, .. } => branches
            .iter()
            .map(|(_, block)| block)
            .chain(otherwise.iter())
            .find_map(|block| block.value.as_ref().and_then(|v| large_leaf(types, v, part))),
        // (a literal that runs first is the number after it)
        ExprKind::After(_, second) => large_leaf(types, second, part),
        // (an element of a literal is one of all that it holds)
        ExprKind::Part { of, .. } => match &of.kind {
            ExprKind::Tuple { parts, .. } => parts.iter().find_map(|part| large_leaf(types, part, false)),
            ExprKind::Repeat(element, ..) => large_leaf(types, element, false),
            _ => None,
        },
        ExprKind::Tuple { .. } | ExprKind::Repeat(..) | ExprKind::Size(_) | ExprKind::Known { .. } => None,
        ExprKind::Error | ExprKind::AtFloat | ExprKind::Const(_) | ExprKind::Local(..) | ExprKind::Global(..) | ExprKind::Not(_) => None,
        ExprKind::Compare(..) | ExprKind::And(..) | ExprKind::Or(..) | ExprKind::Convert(..) => None,
        // (a builtin of literals is a literal: the one to give a type is
        // among what it is computed from)
        ExprKind::Builtin(_, args) => args.iter().find_map(|arg| large_leaf(types, arg, false)),
        ExprKind::Call(..) => None,
        ExprKind::Variant { .. } | ExprKind::Tag(_) | ExprKind::Payload { .. } | ExprKind::Held { .. } => None,
        // (what is read of memory has its type)
        ExprKind::At { .. } | ExprKind::Move { .. } | ExprKind::Element { .. } | ExprKind::Range { .. } | ExprKind::View { .. } => None,
        ExprKind::Coalesce { .. } | ExprKind::None | ExprKind::IsNone { .. } | ExprKind::Bind { .. } => None,
        ExprKind::Offset { .. } | ExprKind::Data(_) | ExprKind::Cell { .. } | ExprKind::Stored | ExprKind::Promised { .. } => None,
    }
}

/// An operand as it is written next to an operator: a name, a number or
/// what is in parentheses as it is, anything else in parentheses.
pub(super) fn as_operand(text: &str) -> String {
    if !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.') {
        return text.to_string();
    }
    if text.starts_with('(') && text.ends_with(')') {
        let mut depth = 0;
        for (i, c) in text.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 && i < text.len() - 1 {
                        return format!("({text})");
                    }
                }
                _ => {}
            }
        }
        return text.to_string();
    }
    format!("({text})")
}

/// What a cast does, or why it is refused. `Ok(None)`: not done yet.
/// An operand as a message of a conversion shows it: one of more than 40
/// characters, or of more than a line, is not shown, and is the empty
/// text.
pub(super) fn shown(written: &str) -> &str {
    if written.chars().count() <= 40 && !written.contains('\n') {
        written
    } else {
        ""
    }
}

/// The conversion a message is about: the operand with it, or the
/// keyword and the type alone where the operand is not shown.
pub(super) fn cast_named(written: &str, how: &str, to: &str) -> String {
    if written.is_empty() {
        format!("'{how} {to}'")
    } else {
        format!("{written} {how} {to}")
    }
}

/// Why a cast is refused: what is said, and the reason or what to write.
pub struct NoCast {
    pub said: String,
    pub why: String,
}

impl NoCast {
    fn new(said: String, why: impl Into<String>) -> NoCast {
        NoCast { said, why: why.into() }
    }

    pub fn message(self) -> String {
        if self.why.is_empty() {
            self.said
        } else {
            format!("{}: {}", self.said, self.why)
        }
    }
}

/// `written`: the operand's text, or the empty text where it is not shown.
/// A fix is then said in words, and an example stands for it with `x`.
/// `shown`: the type as a message names it.
pub fn cast_rule(
    types: &Types,
    from: TyId,
    to: TyId,
    shown: TyId,
    how: ast::Conversion,
    written: &str,
) -> Result<Option<Conversion>, NoCast> {
    let (shown_from, shown_to, a_from) = (types.show(from), types.show(shown), types.show_a(from));
    let x = if written.is_empty() { "x" } else { written };
    let what = |how: &str| cast_named(written, how, &shown_to);
    let fix = if written.is_empty() { "write 'to' instead of 'as'".to_string() } else { format!("write {written} to {shown_to}") };
    // An address is cast, with `as` and `to`, as the u32 it is, and is no
    // float and no bool. Its bits are no float's, and no float saturates
    // to one: `asbits` and `within` take numbers alone. (A value of a
    // function type is as much of a number)
    let plain = matches!(how, ast::Conversion::As | ast::Conversion::To);
    let cannot = format!("cannot cast {shown_from} to {shown_to}");
    let (from_word, to_word) = (plain && types.is_word(from), plain && types.is_word(to));
    let to_func = types.signature(to).is_some();
    if plain {
        let is = |ty: TyId| if types.is_address(ty) { "an address is" } else { "a function type's value is" };
        if from_word && types.is_float(to) {
            let why = format!("{} no float — cast through u32, ({x} as u32) to {shown_to}", is(from));
            return Err(NoCast::new(cannot, why));
        }
        if to_word && types.is_float(from) {
            let why = format!("{} no float — cast through u32, ({x} to u32) as {shown_to}", is(to));
            return Err(NoCast::new(cannot, why));
        }
        if from_word && types.is_bool(to) && how == ast::Conversion::As {
            return Err(NoCast::new(cannot, format!("compare its address instead (({x} as u32) != 0)")));
        }
    }
    let (from, to) = (if from_word { TyId::U32 } else { from }, if to_word { TyId::U32 } else { to });
    let (from_int, to_int) = (types.int(from), types.int(to));
    let (from_float, to_float) = (types.is_float(from), types.is_float(to));
    let from_bool = types.is_bool(from);
    match how {
        ast::Conversion::As => {
            if from == to || types.widens(from, to) {
                Ok(Some(Conversion::Widen))
            } else if types.is_bool(to) {
                let zero = if from_float { "0.0" } else { "0" };
                Err(NoCast::new(cannot, format!("compare it instead ({} != {zero})", as_operand(x))))
            } else if (from_int.is_some() || from_bool) && to_float || from_float && to_int.is_some() {
                Err(NoCast::new(format!("{} on {a_from} changes the kind of number", what("as")), fix))
            } else if from_float && to_float {
                Err(NoCast::new(format!("{} on {a_from} rounds to {shown_to}", what("as")), fix))
            } else {
                let from_bits = from_int.map_or(32, |(bits, _)| bits);
                let (to_bits, _) = to_int.unwrap();
                if from_bits > 32 && to_bits <= 32 {
                    // (`to` makes no value of a function type)
                    let fix = match (to_func, written) {
                        (false, _) => fix,
                        (true, "") => format!("{fix}, to u32, then as the function type"),
                        (true, _) => format!("write ({written} to u32) as {shown_to}"),
                    };
                    Err(NoCast::new(format!("{} on {a_from} drops its high 32 bits", what("as")), fix))
                } else {
                    Ok(Some(Conversion::Convert))
                }
            }
        }
        ast::Conversion::To => {
            if types.is_bool(to) {
                Err(NoCast::new(format!("the target of 'to' must be a number or pointer type, got {shown_to}"), ""))
            } else if from == to || types.widens(from, to) {
                Ok(Some(Conversion::Widen))
            } else if from_float && to_int.is_some() {
                Ok(Some(Conversion::Whole))
            } else {
                Ok(Some(Conversion::Convert))
            }
        }
        ast::Conversion::Asbits => {
            let width = |ty: TyId| match types.kind(ty) {
                TyKind::F32 => Some((32, true)),
                TyKind::F64 => Some((64, true)),
                TyKind::Int { bits, .. } => Some((*bits, false)),
                _ => None,
            };
            match (width(from), width(to)) {
                (Some((a, fa)), Some((b, fb))) if a == b && fa != fb => Ok(Some(Conversion::Bits)),
                _ => Err(NoCast::new(format!("{cannot} with asbits"), "asbits needs a float and an integer of the same width")),
            }
        }
        ast::Conversion::Within => match (from_float, to_int) {
            (true, Some((bits, _))) if bits >= 32 => Ok(Some(Conversion::Within)),
            (true, Some((_, signed))) if types.bound(to).is_none() => {
                let (least, most) = types.int_range(to).unwrap();
                let clamp = if signed {
                    format!("saturate to 32 bits, then to {shown_to}'s range, max(min({x} within i32, {most}), {least}) as {shown_to}")
                } else {
                    format!("saturate to 32 bits, then to {shown_to}'s range, min({x} within u32, {most}) as {shown_to}")
                };
                Err(NoCast::new(format!("{} on {a_from} has no wasm instruction", what("within")), clamp))
            }
            _ => Err(NoCast::new(format!("{} on {a_from} is invalid", what("within")), "within takes a float to i32, u32, i64 or u64")),
        },
    }
}

/// The distinct values, in their order. It stops one past `MAX_VALUES`:
/// that many are too many already, whatever follows.
fn dedup<T: PartialEq>(values: impl Iterator<Item = T>) -> Vec<T> {
    let mut out = Vec::new();
    for v in values {
        if !out.contains(&v) {
            out.push(v);
            if out.len() > MAX_VALUES {
                break;
            }
        }
    }
    out
}

fn negated(f: &Float) -> Float {
    let text = f.text.as_ref().map(|t| match t.strip_prefix('-') {
        Some(positive) => positive.to_string(),
        None => format!("-{t}"),
    });
    Float { value: -f.value, text }
}

/// An integer as a type of so many bits holds it: wrapped.
pub(super) fn wrap(value: &BigInt, bits: u16, signed: bool) -> BigInt {
    let modulus = BigInt::one() << bits;
    let low: BigInt = ((value % &modulus) + &modulus) % &modulus;
    if signed && low >= (BigInt::one() << (bits - 1)) {
        low - modulus
    } else {
        low
    }
}

pub fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut diagonal = row[0];
        row[0] = i;
        for j in 1..=b.len() {
            let above = row[j];
            row[j] = if a[i - 1] == b[j - 1] { diagonal } else { 1 + diagonal.min(above).min(row[j - 1]) };
            diagonal = above;
        }
    }
    row[b.len()]
}

/// The types of a disagreement, which belongs to the whole set whatever
/// order it was written in: each once, sorted, `a, b and c`.
fn listed(mut names: Vec<String>) -> String {
    names.sort();
    names.dedup();
    let last = names.pop().unwrap_or_default();
    if names.is_empty() {
        last
    } else {
        format!("{} and {last}", names.join(", "))
    }
}

/// A string where its bytes would be bools.
pub(super) fn string_as_bools_text() -> String {
    "cannot use a string literal as bools — a bool is 0 or 1, and a string's bytes are any byte; write the bools as an array literal ([true, false])".to_string()
}

/// A string where its bytes would be what they fill nothing of.
pub(super) fn string_as_other_text(shown: &str) -> String {
    format!("cannot use a string literal as {shown} — a string's bytes fill integers, and numbers in structs, not addresses or the padding of an extern struct; write it as a literal")
}
