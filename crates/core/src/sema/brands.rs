//! Brands (reference 2.13): `type RopeId = brand u32` is a type of its
//! own, which no other type is a value of.
//!
//! A brand is held, laid out and lowered as the type it is of
//! (`types::Types::kind` sees through it), so it costs nothing and the
//! typed tree says nothing new of it. What it changes is what the checker
//! lets through, and each of those places asks here:
//!
//! - A value given to a place (`coerce`): a brand takes its own brand and
//!   an untyped constant, and nothing else (`same_brand`, `brand_takes`).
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

use super::check::{Checker, Symbol, TypeState};
use super::expr::{as_operand, cast_named, cast_rule, shown, Taken};
use super::hir::{Builtin, Expr, ExprKind, Ty};
use super::types::{TyId, TyKind};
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
        self.types().same_brand(a, b)
    }

    /// Two types as a message shows them beside each other, one given where
    /// the other is wanted. Where they read alike for the brands of two
    /// files, each brand is said as this file knows it, with whose it is,
    /// and the brands of a part after the types. Any other two that read
    /// alike are said with what each stands for, `Id (i32)` and `Id (u64)`.
    pub(super) fn told_apart(&self, have: TyId, want: TyId, from: String, to: String) -> (String, String) {
        if from != to || self.types().same(have, want) {
            return (from, to);
        }
        let Some((mine, theirs)) = self.types().brands_alike(have, want) else {
            let stands_for = |ty: TyId, shown: String| match self.show(self.types().bare(ty)) {
                bare if bare == shown => shown,
                bare => format!("{shown} ({bare})"),
            };
            return (stands_for(have, from), stands_for(want, to));
        };
        let ((known, whose), (as_known, of)) = (self.brand_known(mine), self.brand_known(theirs));
        if (mine, theirs) == (have, want) {
            return (format!("{known} ({whose})"), format!("{as_known} ({of})"));
        }
        let shown = self.show(mine);
        let wanted = if as_known == shown { of } else { format!("{as_known} ({of})") };
        let to = format!("{to}: the {shown} here is {whose}, and the one wanted is {wanted}");
        (from, to)
    }

    /// A declared brand by the name that this file has for it, and whose it
    /// is: the file that declares it, with its name there where that is
    /// another.
    fn brand_known(&self, ty: TyId) -> (String, String) {
        let declared = |ty: TyId| self.types().declared_brand(ty);
        let is = declared(ty);
        let here = self.names().names.iter().find(|name| match name.symbol {
            Symbol::Type(id) => matches!(self.type_decls[id], TypeState::Done(ty) if declared(ty) == is),
            _ => false,
        });
        let known = here.map_or_else(|| self.show(ty), |name| name.name.to_string());
        let whose = match is {
            Some((_, name)) if name != known => format!("{} {name}", self.brands_file(ty)),
            _ => self.brands_file(ty),
        };
        (known, whose)
    }

    /// Whose a declared brand is, `ropes.ents's`.
    fn brands_file(&self, ty: TyId) -> String {
        let id = self.types().declared_brand(ty).map_or(0, |(id, _)| id);
        format!("{}'s", self.sources.shown(self.file_of_type(id)))
    }

    /// What is said of a function or a global that an import writes as it
    /// reads where it is exported, with brands that are others: what each is
    /// of, or whose.
    pub(super) fn brands_written(&self, mine: TyId, theirs: TyId) -> String {
        let types = self.types();
        if self.show(mine) != self.show(theirs) {
            return String::new();
        }
        let parts = |ty: TyId| match types.kind(ty) {
            TyKind::Func { params, results } => params.iter().chain(results).map(|part| part.ty).collect(),
            _ => vec![ty],
        };
        let pairs: Vec<(TyId, TyId)> = parts(mine).into_iter().zip(parts(theirs)).collect();
        for &(mine, theirs) in &pairs {
            if let (Some(here), Some(there)) = (self.brand_of_file(mine), self.brand_of_file(theirs)) {
                if !types.same(here, there) {
                    let (mine, here, there) = (self.show(mine), self.show(here), self.show(there));
                    return format!(": {mine} is a brand of {here} here, and of {there} there");
                }
            }
        }
        // (of one type, and of two files: each is its file's own)
        for &(mine, theirs) in &pairs {
            let (Some((a, _)), Some((b, _))) = (types.declared_brand(mine), types.declared_brand(theirs)) else { continue };
            if a != b {
                let (shown, of) = (self.show(mine), self.brand_of_file(theirs).map_or_else(String::new, |of| self.show(of)));
                return format!(
                    ": the {shown} written here is {}, and the one it exports is {}. A brand is its module's own, and another module uses it by importing it, as in \"{shown}\" type {shown} = brand {of}",
                    self.brands_file(mine),
                    self.brands_file(theirs)
                );
            }
        }
        String::new()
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
            name => match self.visible_symbol((name, value.span.start)) {
                Some(Symbol::Def(id)) => {
                    let local = matches!(self.scoped((name, value.span.start)), Some((super::check::Named::Local { .. }, ..)));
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
        let scalar = |ty: TyId| types.is_number(ty) || types.is_bool(ty) || types.is_address(types.bare(ty));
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

    /// Whether a tuple or an array is a value of a brand it is given to, as
    /// of the type the brand is of: one written out of untyped constants
    /// alone. A table written out is its elements, of any value.
    pub fn brand_takes(&self, value: &Expr, have: TyId, want: TyId) -> bool {
        let types = self.types();
        if types.brand(want).is_none() || types.brand(have).is_some() || !self.is_compound(want) {
            return false;
        }
        let table = types.is_array(want) && types.table_of(want).is_some();
        types.untyped(have) || Self::constants_written(value) || (table && Self::written(value))
    }

    /// A literal laid out for a place that is an address: its address is a
    /// value of a brand of one as a tuple written out is of a brand of a
    /// struct.
    pub fn literal_given(&mut self, value: Expr, want: TyId, prefix: &str) -> Expr {
        let there = self.types().there(want);
        if value.is_error() || self.types().brand(there).is_none() {
            return self.coerce(value, want, prefix);
        }
        let of = self.types().unbranded(there);
        let mut made = self.coerce(value, of, prefix);
        if !made.is_error() {
            made.ty = is(want);
        }
        made
    }

    /// A tuple or an array written out, or `&` before one, given to a brand
    /// of an address: it is refused where a part of it has a type of its
    /// own. (A table takes the elements of any literal.)
    pub fn typed_literal_given(&mut self, e: ExprId, want: TyId, prefix: &str) -> Option<Expr> {
        let ast = self.ast;
        let there = self.types().there(want);
        if !self.types().takes_pointer(want) || self.types().brand(there).is_none() || self.types().table_of(there).is_some() {
            return None;
        }
        let mut literal = self.ungrouped(e);
        while let ast::ExprKind::Unary { op: ast::UnOp::Ref | ast::UnOp::Mut, operand } = &ast.expr(literal).kind {
            literal = self.ungrouped(*operand);
        }
        let kind = &ast.expr(literal).kind;
        if !matches!(kind, ast::ExprKind::Tuple(_) | ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. })
            || self.untyped_literal(literal)
        {
            return None;
        }
        // (a literal is constant: said before what is wrong with its parts)
        if let (ast::ExprKind::Unary { op: ast::UnOp::Ref, operand }, true) =
            (&ast.expr(self.ungrouped(e)).kind, self.types().writable(want))
        {
            self.needs_mut(*operand, want, prefix);
        }
        let value = self.infer(literal);
        if !value.is_error() {
            let (from, to) = (self.show_ty(&value.ty), self.show(want));
            let at = ast.expr(literal).span.start;
            self.error(at, format!("{prefix}cannot assign {from} to {to}: a brand is made from typed values with as, (…) as {to}"));
        }
        Some(Expr::error(ast.expr(e).span))
    }

    /// Whether an expression is written of untyped constants alone.
    fn untyped_literal(&mut self, e: ExprId) -> bool {
        let ast = self.ast;
        let e = self.ungrouped(e);
        match &ast.expr(e).kind {
            ast::ExprKind::Tuple(parts) => parts.iter().all(|part| part.value.is_some_and(|value| self.untyped_literal(value))),
            ast::ExprKind::Array(elements) => elements.iter().all(|&element| self.untyped_literal(element)),
            ast::ExprKind::Repeat { value, .. } => self.untyped_literal(*value),
            ast::ExprKind::Int { .. } | ast::ExprKind::Float(_) | ast::ExprKind::Codepoint(_) | ast::ExprKind::Str(_) => true,
            ast::ExprKind::Bool(_) | ast::ExprKind::None => false,
            _ => {
                let said = self.diagnostics.len();
                let value = self.infer(e);
                self.diagnostics.truncate(said);
                match value.ty {
                    Ty::Lit(_) => true,
                    Ty::Is(ty) => self.types().untyped(ty),
                }
            }
        }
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

    /// Whether a value is a tuple or an array written out, of any parts.
    pub(super) fn written(value: &Expr) -> bool {
        matches!(&value.kind, ExprKind::Tuple { literal: Some(_), .. } | ExprKind::Repeat(..))
    }

    /// Whether members of a set are of two brands: such values agree on
    /// nothing, whatever the brands are of, which the set says. Nor do types
    /// that were made with other functions.
    pub fn brands_apart(&self, members: &[(TyId, Option<&Expr>)]) -> bool {
        let types = self.types();
        let mut brands = members.iter().map(|&(ty, _)| ty).filter(|&ty| types.brand(ty).is_some());
        let mut made = members.iter().map(|&(ty, _)| ty).filter(|&ty| types.made_with(ty).is_some());
        brands.next().is_some_and(|first| brands.any(|ty| !types.same(ty, first)))
            || made.next().is_some_and(|first| made.any(|ty| types.made_apart(ty, first)))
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

    /// What is said after `cannot assign A to B` where a tuple or an array
    /// written out with a typed part is given to a brand.
    pub fn brand_literal_hint(&self, value: &Expr, want: TyId) -> String {
        let written = matches!(value.kind, ExprKind::Tuple { literal: Some(_), .. } | ExprKind::Repeat(..));
        if self.types().brand(want).is_some() && written && !self.types().untyped(value.ty()) {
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
                    super::expr::ungrouped_span(self.source, other.span).text(self.source),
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

    /// An index of a value of the type `of`: a table is indexed by the
    /// brand it claims or an untyped constant, and a brand indexes only a
    /// table that claims it. Whether it is another one, and that is said.
    pub fn brand_index(&mut self, of: TyId, index: &Expr, at: u32) -> bool {
        if let Some((table, claimed)) = self.types().table_of(of) {
            let Ty::Is(ty) = index.ty else { return false };
            if self.same_brand(ty, claimed) {
                return false;
            }
            let (table, brand, shown) = (self.show(table), self.show(claimed), self.show(ty));
            let hint = match self.types().brand(ty) {
                Some(_) => String::new(),
                None => format!(": {} as {brand} makes one", self.read_before_as(index.span)),
            };
            self.error(at, format!("{table} is indexed by {brand}, not {shown}{hint}"));
            return true;
        }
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
        let cannot = format!("cannot cast {} to {}", self.show(from), self.show(to));
        if how != ast::Conversion::As {
            let with = match how {
                ast::Conversion::To => "to",
                ast::Conversion::Asbits => "asbits",
                _ => "within",
            };
            self.error(span.start, format!("{cannot} with {with}: a brand is made and read with as"));
            return Ok(Expr::error(span));
        }
        if self.types().same(from, to) {
            let mut value = self.closed(value);
            value.ty = is(to);
            value.span = span;
            return Ok(value);
        }
        // The cast of the types the brands are of, whose error is said of
        // the brands: what is refused is their cast, and why is the same.
        // As any cast to a ranged number it is one to the type without its
        // range, which is asked of the result (`cast_to`)
        let types = self.types();
        let (of_from, of_to) = (types.bare(from), types.bare(to));
        let of_to = if types.bound(of_to).is_some() { types.base(of_to) } else { of_to };
        value.ty = is(of_from);
        let (operand, said) = (value.span, self.diagnostics.len());
        let named = self.cast_as;
        self.cast_as = named.or(Some(to));
        let mut cast = self.cast_value(value, how, of_to, span);
        self.cast_as = named;
        let what = cast_named(shown(operand.text(self.source)), "as", &self.show(to));
        let of_what =
            [format!("cannot cast {} to {}", self.show(of_from), self.show(to)), format!("{what} on {}", self.types().show_a(of_from))];
        for told in &mut self.diagnostics[said..] {
            let Some(rest) = of_what.iter().find_map(|what| told.message.strip_prefix(what.as_str())) else { continue };
            // (what the cast does to the number is no reason a brand has)
            let why = rest.find(": ").map_or("", |at| &rest[at..]);
            told.message = format!("{cannot}{why}");
        }
        // (what is refused as an enum is a value of the enum all the same)
        if cast.is_error() && self.types().variants(to).is_some() {
            return Ok(Expr { kind: ExprKind::Error, ty: is(to), span });
        }
        if !cast.is_error() {
            cast.ty = is(to);
        }
        Ok(cast)
    }

    /// `(a, b) as Pair` of a brand `Pair`: the tuple written out is given
    /// to the type the brand is of, and is a `Pair` from there on.
    pub fn brand_literal_cast(&mut self, operand: ExprId, to: TyId, span: Span) -> Expr {
        let Some(of) = self.types().brand_of(to) else { return Expr::error(span) };
        // (computed where the program runs: no constant of a global)
        self.casts.insert(span);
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
    pub fn brand_constructor(&mut self, name: &str, callee: Span, args: &'a [ast::Arg], span: Span) -> Expr {
        let tuple = Span::new(callee.end, span.end).text(self.source).trim();
        self.error(span.start, format!("{name} is a brand, which has no constructor: it is made with as, {tuple} as {name}"));
        self.infer_args(args);
        Expr::error(span)
    }

    /// `Count(n)` of a name for a number or a `bool`, a brand or not: it
    /// has no constructor, and a conversion is written `as` or `to`.
    pub fn number_constructor(&mut self, name: &str, ty: TyId, args: &'a [ast::Arg], span: Span) -> Expr {
        let how = self.conversion_to(ty, args);
        let shown = self.show(self.types().base(self.types().bare(ty)));
        self.error(span.start, format!("{name} is {shown}, which has no constructor: to convert a number write x {how} {name}"));
        Expr::error(span)
    }

    /// Which cast makes one of the type of the one argument written: `to`
    /// where only that one takes it, as the type it has by itself.
    pub(super) fn conversion_to(&mut self, ty: TyId, args: &'a [ast::Arg]) -> &'static str {
        let values: Vec<Expr> = args.iter().filter_map(|arg| arg.value).map(|value| self.infer(value)).collect();
        let ([_], [value]) = (args, values.as_slice()) else { return "as" };
        let from = match &value.ty {
            Ty::Lit(set) if set.is_int() => TyId::I32,
            Ty::Lit(_) => TyId::F64,
            Ty::Is(from) => self.default_of(*from),
        };
        let types = self.types();
        let (from, to) = (types.bare(from), types.bare(ty));
        let takes = |how| cast_rule(types, from, to, to, how, "").is_ok();
        match !takes(ast::Conversion::As) && takes(ast::Conversion::To) {
            true => "to",
            false => "as",
        }
    }
}
