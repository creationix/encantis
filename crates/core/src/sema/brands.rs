//! Brands (reference 2.13): `type RopeId = brand u32` is a type of its
//! own, which no other type is a value of.
//!
//! A brand is held, laid out and lowered as the type it is of
//! (`types::Types::kind` sees through it), so it costs nothing and the
//! typed tree says nothing new of it. What it changes is what the checker
//! lets through, and each of those places asks here:
//!
//! - A value given to a place (`coerce`): a brand takes its own brand and
//!   an untyped constant, and nothing else (`same_brand`, `brand_made`).
//! - The members of a set (`agree_types`): beside untyped constants a
//!   brand is the type they agree on (`brand_among`), and two brands
//!   agree on none (`brands_apart`).
//! - An operator, a builtin, a condition, a count, an index: a brand is
//!   compared with its own brand or a constant, and never computed with
//!   (`brand_binary`, `brand_unary`, `brand_compound`, `brand_builtin`,
//!   `brand_tested`, `brand_count`).
//! - A cast: `as` goes in and out of a brand, and `to` and `asbits` do not
//!   (`brand_cast`).
//! - A brand has no constructor (`brand_constructor`).
//!
//! Where a brand is compared it is read as its type (`read`), and the
//! comparison is the one its type has.

use super::check::{Checker, Symbol};
use super::expr::{as_operand, cast_rule, Taken};
use super::hir::{Builtin, Expr, ExprKind, Ty};
use super::types::TyId;
use crate::span::Span;
use crate::syntax::ast::{self, BinOp, ExprId};

fn is(ty: TyId) -> Ty {
    Ty::Is(ty)
}

/// What is said of a brand where a number is computed.
const COMPUTED: &str = "a brand is compared, never computed with";
/// What is said of a brand compared with what is no value of it.
const COMPARED: &str = "a brand compares with its own brand or a constant";

impl<'a> Checker<'a> {
    /// The brand a value is of, if it is of one.
    pub fn brand_ty(&self, ty: &Ty) -> Option<TyId> {
        match ty {
            Ty::Is(ty) => self.types().brand(*ty),
            Ty::Lit(_) => None,
        }
    }

    /// Whether two types are of one brand, or neither is of any.
    pub fn same_brand(&self, a: TyId, b: TyId) -> bool {
        let brand = |ty: TyId| self.types().brand(ty).map(|brand| self.types().plain(brand));
        brand(a) == brand(b)
    }

    /// An operand as a hint writes it before ` as T`: a name or a field of
    /// one as it is, without the parentheses around it, and anything else
    /// in one pair of them.
    fn read_before_as(&self, span: Span) -> String {
        as_operand(super::expr::ungrouped_span(self.source, span).text(self.source))
    }

    /// The type a brand is of, as a message shows it.
    fn shown_of(&self, brand: TyId) -> String {
        self.types().brand_of(brand).map_or(String::new(), |of| self.show(of))
    }

    /// A value of a brand as the type the brand is of: what compares it
    /// reads it so.
    fn read(&self, mut value: Expr) -> Expr {
        if let Ty::Is(ty) = value.ty {
            value.ty = is(self.types().unbranded(ty));
        }
        value
    }

    /// Whether a value is `true` or `false` as it is written, or a def of
    /// one: an untyped constant, as a number written is.
    pub fn written_bool(&self, value: &Expr) -> bool {
        if !matches!(value.kind, ExprKind::Const(_)) || value.ty() != TyId::BOOL {
            return false;
        }
        let text = value.span.text(self.source).trim_matches(|c: char| c == '(' || c == ')' || c.is_whitespace());
        match text {
            "true" | "false" => true,
            name => match self.visible_symbol(name) {
                Some(Symbol::Def(id)) => {
                    let local = matches!(self.scoped(name), Some((super::check::Named::Local { .. }, ..)));
                    !local && self.defs[id].written_bool
                }
                _ => false,
            },
        }
    }

    /// How a value of the type `from` is made one of a brand: `as` where
    /// that converts it, `to` and then `as` for a number it does not, and
    /// neither for what is no value of the brand's type at all.
    fn made_by(&self, from: TyId, brand: TyId) -> Option<&'static str> {
        let types = self.types();
        let of = types.bare(brand);
        let scalar = |ty: TyId| types.is_number(ty) || types.is_bool(ty);
        if scalar(from) && scalar(of) {
            return match cast_rule(types, types.bare(from), of, of, ast::Conversion::As, "") {
                Ok(_) => Some("as"),
                Err(_) if types.is_number(from) && types.is_number(of) => Some("to"),
                Err(_) => None,
            };
        }
        (!scalar(from) && !scalar(of) && self.passes(types.bare(from), of)).then_some("as")
    }

    // ------------------------------------------------------------- given

    /// A value given to a place where one of the two types is a brand and
    /// the other is not that brand. An untyped constant is a value of a
    /// brand as of the type it is of: `true` and `false` for a brand of
    /// `bool`, and a tuple or an array written out of untyped constants.
    /// Anything else is refused: `Err` with the value, for the caller to
    /// say so.
    pub fn brand_made(&mut self, mut value: Expr, have: TyId, want: TyId, prefix: &str) -> Result<Expr, Expr> {
        let Some(of) = self.types().brand_of(want) else { return Err(value) };
        if self.types().brand(have).is_some() {
            return Err(value);
        }
        if self.types().is_bool(want) && self.written_bool(&value) {
            value.ty = is(want);
            return Ok(value);
        }
        if (self.types().untyped(have) || Self::constants_written(&value)) && self.is_compound(want) {
            let span = value.span;
            let mut made = self.coerce(value, of, prefix);
            if made.is_error() {
                return Ok(Expr::error(span));
            }
            made.ty = is(want);
            return Ok(made);
        }
        Err(value)
    }

    /// Whether a value is a tuple or an array written out of untyped
    /// constants alone, whatever type the set it is a member of holds it
    /// to: it meets a brand as it does alone.
    fn constants_written(value: &Expr) -> bool {
        match &value.kind {
            ExprKind::Tuple { literal: Some(_), constants, .. } | ExprKind::Repeat(_, _, constants) => *constants,
            _ => false,
        }
    }

    /// Whether members of a set are of two brands: such values agree on
    /// nothing, whatever the brands are of, which the set says.
    pub fn brands_apart(&self, members: &[(TyId, Option<&Expr>)]) -> bool {
        let types = self.types();
        let mut brands = members.iter().map(|&(ty, _)| ty).filter(|&ty| types.brand(ty).is_some());
        brands.next().is_some_and(|first| brands.any(|ty| !types.same(ty, first)))
    }

    /// The brand the members of a set agree on: the one brand that the
    /// typed ones among them are all of. Every other member is written of
    /// untyped constants alone, and such a member is a value of the brand
    /// as of the type the brand is of: it has no type of its own to give
    /// the set, and keeps all its values until it meets a concrete type,
    /// which is the brand. So it is with a number written beside a brand
    /// of a number, and with a tuple or an array written out beside a
    /// brand of a struct or of an array.
    pub fn brand_among(&self, members: &[(TyId, Option<&Expr>)]) -> Option<TyId> {
        let types = self.types();
        let mut typed = members.iter().map(|&(ty, _)| ty).filter(|&ty| ty != TyId::ERROR && !types.untyped(ty));
        let first = typed.next()?;
        types.brand(first)?;
        typed.all(|ty| types.same(ty, first)).then_some(first)
    }

    /// What is said after `cannot assign A to B` where a literal with a
    /// typed part is given to a brand.
    pub fn brand_literal_hint(&self, value: &Expr, want: TyId) -> String {
        if self.types().brand(want).is_some() && Self::open(value) {
            format!(": a brand is made from typed values with as, (…) as {}", self.show(want))
        } else {
            String::new()
        }
    }

    // --------------------------------------------------------- operators

    /// An operator with a brand among its operands. A comparison takes
    /// two values of one brand, or one and a constant of the type the
    /// brand is of, and compares them as that type does. Nothing else
    /// applies to a brand.
    pub fn brand_binary(&mut self, op: BinOp, a: Expr, b: Expr, span: Span) -> Expr {
        let text = op.text();
        let (left, right) = (self.show_ty(&a.ty), self.show_ty(&b.ty));
        let (brand_a, brand_b) = (self.brand_ty(&a.ty), self.brand_ty(&b.ty));
        if !op.is_comparison() {
            let branded = if brand_a.is_some() { &a } else { &b };
            let (written, of, brand) = (self.read_before_as(branded.span), self.shown_of(branded.ty()), self.show(branded.ty()));
            self.error(
                span.start,
                format!(
                    "'{text}' cannot be applied to {left} and {right}: {COMPUTED}; {written} as {of} reads it as a number, and as {brand} makes one"
                ),
            );
            return Expr::error(span);
        }
        let refused = Expr { kind: ExprKind::Error, ty: is(TyId::BOOL), span };
        if brand_a.is_some() && brand_b.is_some() {
            if self.same_brand(a.ty(), b.ty()) {
                let (a, b) = (self.read(a), self.read(b));
                return self.arithmetic(op, a, b, span);
            }
            self.error(span.start, format!("'{text}' cannot be applied to {left} and {right}: {COMPARED}"));
            return refused;
        }
        let (branded, other) = if brand_a.is_some() { (&a, &b) } else { (&b, &a) };
        let brand = branded.ty();
        // A constant is one of the type the brand is of
        if let Ty::Lit(set) = &other.ty {
            // (of the type without its range: `s == 9` compares a `u32#8`)
            let of = self.types().base(self.types().bare(brand));
            if self.literal_problem(other, set, of, Taken::Nothing).is_some() {
                let base = self.types().brand_of(brand).map_or(of, |of| self.types().base(of));
                let message = format!(
                    "'{text}' cannot be applied to {left} and {right}: {} is no {}, which {} is a brand of",
                    set.show_written(),
                    self.show(base),
                    self.show(brand)
                );
                self.error(span.start, message);
                return refused;
            }
        }
        if matches!(other.ty, Ty::Lit(_)) || (self.types().is_bool(brand) && self.written_bool(other)) {
            let (a, b) = (self.read(a), self.read(b));
            return self.arithmetic(op, a, b, span);
        }
        // (`true` and `false` written are constants as a number is, and
        // no value of a brand of anything but `bool`)
        let written = super::expr::ungrouped_span(self.source, other.span).text(self.source);
        if matches!(other.kind, ExprKind::Const(_)) && other.ty() == TyId::BOOL && matches!(written, "true" | "false") {
            let base = self.types().brand_of(brand).map_or(brand, |of| self.types().base(of));
            let message = format!(
                "'{text}' cannot be applied to {left} and {right}: {written} is no {}, which {} is a brand of",
                self.show(base),
                self.show(brand)
            );
            self.error(span.start, message);
            return refused;
        }
        // A typed value of another type: how one of the brand is made of it
        let written = self.read_before_as(other.span);
        let hint = match self.made_by(other.ty(), brand) {
            Some("as") => format!("; {written} as {} makes one", self.show(brand)),
            Some(_) => {
                let of = self.types().brand_of(brand).map_or(brand, |of| self.types().base(of));
                format!("; ({written} to {}) as {} makes one", self.show(of), self.show(brand))
            }
            None => String::new(),
        };
        self.error(span.start, format!("'{text}' cannot be applied to {left} and {right}: {COMPARED}{hint}"));
        refused
    }

    /// `-r`, `~r`, `!g` of a brand: none applies to it.
    pub fn brand_unary(&mut self, op: &str, a: &Expr, span: Span) {
        let shown = self.show_ty(&a.ty);
        self.error(span.start, format!("'{op}' cannot be applied to {shown}: {COMPUTED}"));
    }

    /// `r += e` of a brand `r`: it computes with nothing, and what is
    /// written instead computes with the number and makes a brand again.
    pub fn brand_compound(&mut self, op: BinOp, target: &Expr, value: &Expr, span: Span) {
        let (left, right) = (self.show_ty(&target.ty), self.show_ty(&value.ty));
        let (place, of, brand) = (target.span.text(self.source), self.shown_of(target.ty()), self.show(target.ty()));
        let text = op.text();
        self.error(
            span.start,
            format!("'{text}=' cannot be applied to {left} and {right}: {COMPUTED}; write {place} = ({place} as {of} {text} …) as {brand}"),
        );
    }

    /// `n <<= r` of a brand `r`: a count is computed with.
    pub fn brand_count_of_shift(&mut self, op: BinOp, target: &Expr, value: &Expr, span: Span) {
        let (left, right) = (self.show_ty(&target.ty), self.show_ty(&value.ty));
        let (written, of) = (self.read_before_as(value.span), self.shown_of(value.ty()));
        self.error(
            span.start,
            format!("'{}=' cannot be applied to {left} and {right}: {COMPUTED}; {written} as {of} reads it as a number", op.text()),
        );
    }

    /// What is said after `must be bool, not Flag` of a brand: it is no
    /// condition, a brand of `bool` neither, and a comparison tests it.
    pub fn brand_tested(&self, value: &Expr) -> String {
        match self.brand_ty(&value.ty) {
            Some(_) => format!(": a brand is compared, never tested; {} == true tests it", self.read_before_as(value.span)),
            None => String::new(),
        }
    }

    /// A builtin with a brand among its operands. `min` and `max` compare:
    /// of values of one brand, or of one and constants, they are that
    /// brand. No other builtin takes a brand.
    pub fn brand_builtin(&mut self, builtin: Builtin, values: Vec<Expr>, span: Span) -> Expr {
        let name = builtin.name();
        let first = values.iter().position(|v| self.brand_ty(&v.ty).is_some()).unwrap_or(0);
        let brand = values[first].ty();
        if !matches!(builtin, Builtin::Min | Builtin::Max) {
            let (written, of, shown) = (self.read_before_as(values[first].span), self.shown_of(brand), self.show(brand));
            self.error(
                values[first].span.start,
                format!("{name} cannot be applied to {shown}: {COMPUTED}; {written} as {of} reads it as a number"),
            );
            return Expr::error(span);
        }
        // (what has no least and no most without the brand has none with it)
        if !self.types().is_number(brand) {
            let (shown, of) = (self.show(brand), self.shown_of(brand));
            self.error(values[first].span.start, format!("{name} cannot be applied to {shown}: it is a brand of {of}, which is no number"));
            return Expr::error(span);
        }
        // (a typed value of another type, or of another brand)
        let other = values.iter().find(|v| matches!(v.ty, Ty::Is(ty) if !self.same_brand(ty, brand)));
        if let Some(other) = other {
            let (shown, with) = (self.show(brand), self.show_ty(&other.ty));
            self.error(span.start, format!("{name} cannot be applied to {shown} and {with}: {COMPARED}"));
            return Expr::error(span);
        }
        // Each constant is one of the brand, and the operands are compared
        // as the type the brand is of
        let mut read = Vec::with_capacity(values.len());
        for value in values {
            let value = if matches!(value.ty, Ty::Lit(_)) { self.coerce(value, brand, "") } else { value };
            if value.is_error() {
                return Expr::error(span);
            }
            read.push(self.read(value));
        }
        let mut value = self.numeric_builtin(builtin, read, span);
        if !value.is_error() {
            value.ty = is(brand);
        }
        value
    }

    /// A brand where a count is wanted (`for i in r`): an id is no count.
    /// Whether it was one, and is said.
    pub fn brand_count(&mut self, count: &Expr) -> bool {
        // (a brand of a struct, an array or an enum is no count as they are none)
        let Some(brand) = self.brand_ty(&count.ty) else { return false };
        if !self.types().is_number(brand) && !self.types().is_bool(brand) {
            return false;
        }
        // (the count is said as it is written, with its parentheses)
        let written = count.span.text(self.source).to_string();
        let (shown, of) = (self.show_ty(&count.ty), self.shown_of(count.ty()));
        self.error(
            count.span.start,
            format!("cannot iterate over {shown}: a brand is an id, not a count; {written} as {of} reads it as a number"),
        );
        true
    }

    /// A constant of a brand where a number is wanted, an array's length
    /// or a repeat count (`what`): a value of a brand is no number,
    /// whatever its value. Whether it was one, and is said.
    pub fn brand_number(&mut self, what: &str, value: &Expr, at: u32) -> bool {
        let Some(_) = self.brand_ty(&value.ty) else { return false };
        let (shown, written, of) = (self.show_ty(&value.ty), self.read_before_as(value.span), self.shown_of(value.ty()));
        self.error(at, format!("{what} must be a number, not {shown}: {written} as {of} reads it as one"));
        true
    }

    /// A brand as an index: it indexes only a table that claims it, and
    /// nothing held by value is one. Whether it was one, and is said.
    pub fn brand_index(&mut self, index: &Expr, at: u32) -> bool {
        // (what is no index without the brand is said to be none)
        let Some(brand) = self.brand_ty(&index.ty) else { return false };
        if !matches!(self.types().int(brand), Some((bits, _)) if bits <= 32) {
            return false;
        }
        let (shown, written, of) = (self.show_ty(&index.ty), self.read_before_as(index.span), self.shown_of(index.ty()));
        self.error(at, format!("{shown} indexes only a table that claims it, [{shown}]T: {written} as {of} reads it as a number"));
        true
    }

    // ------------------------------------------------------------- casts

    /// A cast where the value or the type is a brand, each of a number or
    /// a `bool`. `as` makes a brand and reads one: the conversion is the
    /// one between the types they are held as. `to` and `asbits` do
    /// neither. `Err` with the value where neither is a brand.
    pub fn brand_cast(&mut self, mut value: Expr, to: TyId, how: ast::Conversion, span: Span) -> Result<Expr, Expr> {
        let from = value.ty();
        if self.types().brand(from).is_none() && self.types().brand(to).is_none() {
            return Err(value);
        }
        let (shown_from, shown_to) = (self.show(from), self.show(to));
        if how != ast::Conversion::As {
            let with = match how {
                ast::Conversion::To => "to",
                ast::Conversion::Asbits => "asbits",
                _ => "within",
            };
            self.error(span.start, format!("cannot cast {shown_from} to {shown_to} with {with}: a brand is made and read with as"));
            return Ok(Expr::error(span));
        }
        let types = self.types();
        let scalar = |ty: TyId| types.is_number(ty) || types.is_bool(ty);
        if !scalar(from) || !scalar(to) {
            // A struct, an array or an enum passes for the type it is
            // held as, by another name
            if !scalar(from) && !scalar(to) && self.passes(types.bare(from), types.bare(to)) {
                let mut value = self.closed(value);
                value.ty = is(to);
                value.span = span;
                return Ok(value);
            }
            // (an enum is cast to its own type alone, with a brand too)
            let hint = if types.variants(from).is_some() {
                ": an enum is no number; take it apart with if let"
            } else if types.variants(to).is_some() {
                ": an enum value is made by naming its variant"
            } else {
                ""
            };
            // (what is refused as an enum is a value of the enum all the same)
            let an_enum = types.variants(to).is_some();
            self.error(span.start, format!("cannot cast {shown_from} to {shown_to}{hint}"));
            if an_enum {
                return Ok(Expr { kind: ExprKind::Error, ty: is(to), span });
            }
            return Ok(Expr::error(span));
        }
        let (held_from, held_to) = (types.bare(from), types.bare(to));
        // (an operand too long to show is `x`, and its fix is said in words;
        // the operand is looked up where a cast is refused alone: every
        // cast of a module would else walk the module)
        let operand = value.span;
        let long = super::expr::shown(operand.text(self.source)).is_empty();
        Ok(match cast_rule(types, held_from, held_to, held_to, how, "") {
            Ok(Some(_)) if held_from == held_to => {
                value.ty = is(to);
                value.span = span;
                value
            }
            Ok(Some(how)) => {
                value.ty = is(held_from);
                let mut converted = self.convert(how, value, to);
                converted.span = span;
                converted
            }
            Ok(None) => {
                self.unsupported(span, "this conversion");
                Expr::error(span)
            }
            // (a `bool` is no number to convert to: what is said of one)
            Err(_) if self.types().is_bool(to) => {
                let zero = if self.types().is_float(from) { "0.0" } else { "0" };
                let compared = if long { "x".to_string() } else { as_operand(&self.cast_operand(operand)) };
                self.error(span.start, format!("cannot cast {shown_from} to {shown_to}: compare it instead ({compared} != {zero})"));
                Expr::error(span)
            }
            Err(_) => {
                let fix = if long {
                    "write 'to' instead of 'as'".to_string()
                } else {
                    format!("write {} to {shown_to}", self.cast_operand(operand))
                };
                self.error(span.start, format!("cannot cast {shown_from} to {shown_to}: {fix}"));
                Expr::error(span)
            }
        })
    }

    /// `(a, b) as Pair` of a brand `Pair`: the tuple written out is given
    /// to the type the brand is of, and is a `Pair` from there on.
    pub fn brand_literal_cast(&mut self, operand: ExprId, to: TyId, span: Span) -> Expr {
        let Some(of) = self.types().brand_of(to) else { return Expr::error(span) };
        // (computed where the program runs: no constant of a global)
        self.cast_runs = true;
        let made = self.check_to(operand, of, "");
        if made.is_error() {
            return Expr::error(span);
        }
        let mut made = self.closed(made);
        made.ty = is(to);
        made.span = span;
        made
    }

    // ------------------------------------------------------ constructors

    /// `Pair(a, b)` of a brand of a struct: a brand has no constructor,
    /// and `as` makes one of the tuple written out.
    pub fn brand_constructor(&mut self, name: &ast::Name, args: &'a [ast::Arg], span: Span) -> Expr {
        let written = span.text(self.source);
        let tuple = written.get(name.text.len()..).unwrap_or("").trim();
        self.error(span.start, format!("{0} is a brand, which has no constructor: it is made with as, {tuple} as {0}", name.text));
        self.infer_args(args);
        Expr::error(span)
    }

    /// `Count(n)` of a name for a number or a `bool`, a brand or not: it
    /// has no constructor, and a conversion is written `as` or `to`.
    pub fn number_constructor(&mut self, name: &ast::Name, ty: TyId, args: &'a [ast::Arg], span: Span) -> Expr {
        // (which conversion: the one that takes the argument, where there is one)
        let mut how = "as";
        for (i, arg) in args.iter().enumerate() {
            let Some(value) = arg.value else { continue };
            let value = self.infer(value);
            if i == 0 && args.len() == 1 {
                if let Ty::Is(from) = value.ty {
                    let types = self.types();
                    let number = types.is_number(from) || types.is_bool(from);
                    let bare = types.bare(ty);
                    if number && cast_rule(types, types.bare(from), bare, bare, ast::Conversion::As, "").is_err() {
                        how = "to";
                    }
                }
            }
        }
        let shown = self.show(self.types().base(self.types().bare(ty)));
        self.error(span.start, format!("{0} is {shown}, which has no constructor: to convert a number write x {how} {0}", name.text));
        Expr::error(span)
    }
}
