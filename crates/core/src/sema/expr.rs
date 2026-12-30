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

use super::check::{Checker, Symbol, Take};
use super::consts::{self, Const, Float, LitSet, Refused, MAX_VALUES};
use super::hir::{self, Builtin, Conversion, Expr, ExprKind, Place, Stmt, Ty};
use super::types::{TyId, TyKind, Types};
use super::values::Set;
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
        // (a `none` has no type of its own: it takes the place's)
        if let Some(at) = self.written_none(e) {
            return self.none_to(at, self.ast.expr(e).span, want, prefix);
        }
        // (a struct type written gives the literals of a set their layout)
        let layout = self.is_compound(want).then_some(want);
        let around = std::mem::replace(&mut self.given_as, prefix.to_string());
        let float = self.types().is_float(want).then_some(want);
        let float_to = std::mem::replace(&mut self.float_to, float);
        let value = self.infer_with(e, layout);
        self.given_as = around;
        self.float_to = float_to;
        self.coerce(value, want, prefix)
    }

    /// The float a float literal that meets an integer proposes to cast
    /// the integer to: the one the value is given to, else `f64`.
    fn float_shown(&self) -> String {
        self.show(self.float_to.unwrap_or(TyId::F64))
    }

    pub fn coerce(&mut self, mut value: Expr, want: TyId, prefix: &str) -> Expr {
        if value.is_error() || want == TyId::ERROR || matches!(value.kind, ExprKind::AtFloat) {
            return Expr::error(value.span);
        }
        let span = value.span;
        // (a literal that meets a literal type is still one)
        if matches!(self.types().written(want), TyKind::Lit(_)) {
            return value;
        }
        match value.ty.clone() {
            Ty::Lit(set) => {
                if let Some((at, message)) = self.literal_problem(&value, &set, want, self.taking) {
                    self.error(at, format!("{prefix}{message}"));
                    return Expr::error(span);
                }
                if !self.settle_as(&mut value, want, false, prefix) {
                    return Expr::error(span);
                }
                value
            }
            Ty::Is(have) => {
                if have == want {
                    return value;
                }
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
                if branded {
                    value = match self.brand_made(value, have, want, prefix) {
                        Ok(made) => return made,
                        Err(value) => value,
                    };
                }
                if self.types().widens(have, want) {
                    return self.convert(Conversion::Widen, value, want);
                }
                let (from, to) = (self.show(have), self.show(want));
                let types = self.types();
                if types.is_int(have) && types.is_float(want) {
                    let written = self.cast_operand(span);
                    self.error(span.start, format!("{prefix}an integer never becomes a float implicitly: write {written} to {to}"));
                } else {
                    // (a value of another brand is no value of this one,
                    // whatever a `let` writes and whatever is proven of it)
                    let hint = if branded { String::new() } else { self.untyped_let_hint(&value, want) };
                    let message = format!("{prefix}cannot assign {from} to {to}{hint}");
                    if !branded && self.types().is_int(have) && self.types().is_int(want) {
                        self.range_error(span.start, message);
                    } else {
                        // (for a type that is no number, it is said inside
                        // the parentheses around the value)
                        let inside = !self.types().is_number(want) && !self.part_of_literal;
                        self.error(if inside { ungrouped(self.source, span) } else { span.start }, message);
                    }
                }
                Expr::error(span)
            }
        }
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
    fn untyped_let(&self, operand: &Expr, wanted: TyId) -> Option<String> {
        let ExprKind::Local(local) = operand.kind else { return None };
        let (written, constant) = self.let_values.get(&local)?;
        let types = self.types();
        // (a range is not what arithmetic with the variable gives)
        if types.bound(wanted).is_some() {
            return None;
        }
        let fits = match constant {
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
            let local = matches!(self.scoped(&name.text), Some((super::check::Named::Local { .. }, ..)));
            if let (false, Some(Symbol::Def(id))) = (local, self.visible_symbol(&name.text)) {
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
                    Some((n, leaf_at, part)) if fits_i64 => {
                        // (a number that is cast is named inside the
                        // parentheses around it)
                        let leaf_at = match taken {
                            Taken::Cast { .. } if leaf_at == at => ungrouped(self.source, value.span),
                            _ => leaf_at,
                        };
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
                        consts::float_fits(types, &Float::computed(f.value), want)
                    } else if f.text.is_some() {
                        f.to_f32().is_finite()
                    } else {
                        (f.value as f32).is_finite()
                    }
                };
                if let Some(inexact) = values.iter().find(|v| !fits(v)) {
                    let why = if (inexact.value as f32).is_finite() { ": not exactly representable" } else { "" };
                    // (said at the expression, inside the parentheses around
                    // it; a literal written in them is said where they are)
                    let at = if inexact.text.is_some() && self.exact { value.span.start } else { ungrouped(self.source, value.span) };
                    return Some((at, format!("cannot assign {} to {to}{why}", set.show())));
                }
                None
            }
            LitSet::Ints(_) if types.is_float(want) => Some((at, format!("integer literal at {to}: {}", as_floats(value)))),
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
        let fits = |ty: TyId| values.iter().all(|v| consts::int_fits(types, v, ty));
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
                if !(types.is_number(to) || types.is_bool(to)) {
                    return String::new();
                }
                if how != ast::Conversion::Asbits && types.is_int(to) && types.bound(to).is_none() && fits(to) {
                    return format!(": write {}{}", typed(to), if direct { ", with no cast" } else { "" });
                }
                // A float is computed from an integer by `to`
                let op = if types.is_float(to) && how == ast::Conversion::As { ast::Conversion::To } else { how };
                let from = candidates.iter().copied().find(|&from| cast_rule(types, from, to, op, "").is_ok());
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
        let problem = self.literal_problem(value, &set, ty, Taken::Nothing);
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
                    *c = Const::Float(Float::computed(consts::widen_f32(f.to_f32())));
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
                let right = if shift { self.settle_default(b) } else { self.settle_as(b, base, true, prefix) };
                left && right
            }
            ExprKind::ShrExact(a, b) => {
                let left = self.settle(a, base);
                let right = self.settle_default(b);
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
            ExprKind::If { branches, otherwise } => {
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
            ExprKind::Error | ExprKind::AtFloat | ExprKind::Local(_) | ExprKind::Global(_) | ExprKind::Not(_) => true,
            ExprKind::Compare(..) | ExprKind::And(..) | ExprKind::Or(..) | ExprKind::Convert(..) | ExprKind::Call(..) => true,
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
                value.kind = ExprKind::Const(single);
                return true;
            }
        }
        self.fold(value)
    }

    /// A literal's own type where nothing concrete decides: `i32` for
    /// integers, `f64` for floats.
    fn settle_default(&mut self, value: &mut Expr) -> bool {
        match &value.ty {
            Ty::Lit(LitSet::Ints(_)) => self.settle(value, TyId::I32),
            Ty::Lit(LitSet::Floats(_)) => self.settle(value, TyId::F64),
            Ty::Is(_) => true,
        }
    }

    /// An expression whose type nothing else decides: a literal takes its
    /// default.
    pub fn defaulted(&mut self, mut value: Expr, taken: Taken) -> Expr {
        let span = value.span;
        let set = match value.ty.clone() {
            Ty::Lit(set) => set,
            // A compound literal: each literal in it takes its default
            Ty::Is(ty) if self.types().literal(ty) => {
                if self.empty_array_in(ty) {
                    self.error(span.start, "cannot infer element type of empty array literal");
                    return Expr::error(span);
                }
                let to = self.default_of(ty);
                // (each literal in it says which type to write, as one alone does)
                let around = std::mem::replace(&mut self.taking, taken);
                let followed = self.follow(value, to, "");
                self.taking = around;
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
        if self.settle_default(&mut value) {
            value
        } else {
            Expr::error(span)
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
        // i16 is extended to an i64 as a u8 is. (A cast that is written
        // is longer than its operand, and stays.)
        if how == Conversion::Widen {
            if let ExprKind::Convert(Conversion::Widen, inner) = &value.kind {
                if inner.span == span && matches!(inner.ty, Ty::Is(own) if self.types().is_number(own) && self.types().widens(own, ty)) {
                    let ExprKind::Convert(_, inner) = value.kind else { unreachable!() };
                    value = *inner;
                }
            }
        }
        // (a name is the type it names: nothing is converted)
        if how == Conversion::Widen && value.ty() != ty && self.types().same(value.ty(), ty) {
            value.ty = is(ty);
            return value;
        }
        // A known number converted is known: a constant is the constant
        // of the other type, and a size or what is computed with one is
        // converted where the program runs, as it is written
        let converted = value.known().and_then(|(number, idle)| Some((self.convert_const(how, &number, value.ty(), ty)?, idle)));
        match converted {
            Some((number, _)) if matches!(value.kind, ExprKind::Const(_)) => Expr { kind: ExprKind::Const(number), ty: is(ty), span },
            Some((number, idle)) => {
                let placed = value.placed();
                let of = Expr { kind: ExprKind::Convert(how, Box::new(value)), ty: is(ty), span };
                Expr { kind: ExprKind::Known { number, idle, placed, of: Box::new(of) }, ty: is(ty), span }
            }
            None => Expr { kind: ExprKind::Convert(how, Box::new(value)), ty: is(ty), span },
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
        consts::constant_value(value, &|how, c, from, to| self.convert_const(how, c, from, to))
    }

    /// What a constant is as another type. None where the conversion is
    /// left to run.
    fn convert_const(&self, how: Conversion, c: &Const, from: TyId, to: TyId) -> Option<Const> {
        let types = self.types();
        let single = |ty: TyId| matches!(types.kind(ty), TyKind::F32);
        match (how, c) {
            (Conversion::Widen | Conversion::Convert, Const::Int(v)) if types.is_int(to) => {
                let (bits, signed) = types.int(to)?;
                types.bound(to).is_none().then(|| Const::Int(wrap(v, bits, signed)))
            }
            (Conversion::Widen | Conversion::Convert, Const::Bool(b)) if types.is_int(to) => Some(Const::Int(BigInt::from(*b as u8))),
            // (a bool is 0 or 1 as a float too)
            (Conversion::Convert, Const::Bool(b)) if types.is_float(to) => Some(Const::Float(Float::computed(*b as u8 as f64))),
            (Conversion::Widen | Conversion::Convert, Const::Float(f)) if types.is_float(to) => {
                let value = if single(to) { consts::widen_f32(f.to_f32()) } else { f.value };
                Some(Const::Float(Float::computed(value)))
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
                Some(Const::Float(Float::computed(value)))
            }
            // A float to an integer: truncated, in the register of the
            // type, and a narrow one keeps its low bits. What that register
            // cannot hold traps, and is left to
            (Conversion::Convert, Const::Float(f)) if types.is_int(to) => {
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
    fn fold(&mut self, value: &mut Expr) -> bool {
        let ty = value.ty();
        let types = self.types();
        let operands: Vec<&Expr> = match &value.kind {
            ExprKind::Neg(a) | ExprKind::Complement(a) => vec![a],
            ExprKind::ShrExact(a, b) | ExprKind::Binary(_, a, b) => vec![a, b],
            ExprKind::Builtin(Builtin::Min | Builtin::Max | Builtin::Abs | Builtin::Copysign, operands) => operands.iter().collect(),
            // Nothing else is computed here: a comparison, a logical
            // operator and an `if` run, and the other calls are no
            // operations on numbers
            ExprKind::Error | ExprKind::AtFloat | ExprKind::Const(_) | ExprKind::Local(_) | ExprKind::Global(_) | ExprKind::Not(_) => {
                return true
            }
            ExprKind::Compare(..) | ExprKind::And(..) | ExprKind::Or(..) | ExprKind::Convert(..) | ExprKind::Call(..) => return true,
            ExprKind::Builtin(..) | ExprKind::If { .. } | ExprKind::Tuple { .. } | ExprKind::Repeat(..) | ExprKind::Part { .. } => {
                return true
            }
            ExprKind::After(..) | ExprKind::Size(_) | ExprKind::Known { .. } => return true,
            ExprKind::Variant { .. } | ExprKind::Tag(_) | ExprKind::Payload { .. } | ExprKind::Held { .. } => return true,
        };
        let Some(numbers) = operands.iter().map(|e| e.known()).collect::<Option<Vec<(Const, bool)>>>() else {
            return self.fold_computed(value);
        };
        // (constants alone, and whether nothing runs for any of them)
        let plain = operands.iter().all(|e| matches!(e.kind, ExprKind::Const(_)));
        let idle = numbers.iter().all(|(_, idle)| *idle);
        let placed = operands.iter().any(|e| e.placed());
        let first = &numbers[0].0;
        let second = numbers.get(1).map(|(number, _)| number);
        let mut picks = false;
        // The number, or the exact one that does not fit and the operator
        let folded: Option<Result<Const, (BigInt, &str)>> = match &value.kind {
            ExprKind::Neg(_) => match first {
                Const::Int(v) => Some(self.int_result(-v, ty, "-")),
                // (a float's negation is exact: its sign alone changes)
                Const::Float(f) => Some(Ok(Const::Float(negated(f)))),
                Const::Bool(_) => None,
            },
            ExprKind::Complement(_) => match (first, types.int(ty)) {
                (Const::Int(v), Some((bits, signed))) => Some(Ok(Const::Int(wrap(&(-v - BigInt::one()), bits, signed)))),
                _ => None,
            },
            ExprKind::ShrExact(..) => match (first, second) {
                (Const::Int(x), Some(Const::Int(y))) => consts::int_op(BinOp::Shr, x, y).ok().map(|v| self.int_result(v, ty, ">>")),
                _ => None,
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
                    _ => None,
                }
            }
            ExprKind::Builtin(Builtin::Abs, _) => {
                picks = true;
                match first {
                    Const::Int(x) => Some(self.int_result(x.abs(), ty, "abs")),
                    Const::Float(x) => Some(Ok(Const::Float(Float::computed(x.value.abs())))),
                    Const::Bool(_) => None,
                }
            }
            ExprKind::Builtin(Builtin::Copysign, _) => {
                picks = true;
                match (first, second) {
                    (Const::Float(x), Some(Const::Float(y))) => Some(Ok(Const::Float(Float::computed(x.value.copysign(y.value))))),
                    _ => None,
                }
            }
            _ => None,
        };
        match folded {
            None => true,
            Some(Ok(c)) => {
                if plain || (picks && idle && !placed) {
                    value.kind = ExprKind::Const(c);
                } else {
                    let span = value.span;
                    let of = std::mem::replace(value, Expr::error(span));
                    *value = Expr { kind: ExprKind::Known { number: c, idle, placed, of: Box::new(of) }, ty: is(ty), span };
                }
                true
            }
            Some(Err((number, op))) => {
                self.does_not_fit(value.span.start, number, op, ty, idle);
                false
            }
        }
    }

    /// An operation with an operand that is computed from constants where
    /// the program runs (a cast of float arithmetic): its number is known
    /// here all the same. A builtin that picks one of its operands is that
    /// constant; a step on integers has to fit, and is left to run.
    fn fold_computed(&mut self, value: &mut Expr) -> bool {
        let ty = value.ty();
        let int = |e: &Expr| match self.constant_value(e) {
            Some(Const::Int(v)) => Some(v),
            _ => None,
        };
        let computed: Option<Result<Const, (BigInt, &str)>> = match &value.kind {
            ExprKind::Builtin(Builtin::Min | Builtin::Max | Builtin::Abs | Builtin::Copysign, _) => match self.constant_value(value) {
                Some(Const::Int(v)) => Some(self.int_result(v, ty, "abs")),
                Some(c) => Some(Ok(c)),
                None => None,
            },
            ExprKind::Neg(a) if self.types().is_int(ty) => int(a).and_then(|v| self.int_result(-v, ty, "-").err()).map(Err),
            ExprKind::Binary(op, a, b) if self.types().is_int(ty) && !matches!(op, BinOp::Rotl | BinOp::Rotr) => match (int(a), int(b)) {
                (Some(x), Some(y)) if !(matches!(op, BinOp::Div | BinOp::Rem) && y.is_zero()) => {
                    consts::int_op(*op, &x, &y).ok().and_then(|v| self.int_result(v, ty, op.text()).err()).map(Err)
                }
                _ => None,
            },
            _ => None,
        };
        match computed {
            None => true,
            Some(Ok(c)) => {
                value.kind = ExprKind::Const(c);
                true
            }
            Some(Err((number, op))) => {
                self.does_not_fit(value.span.start, number, op, ty, true);
                false
            }
        }
    }

    /// An exact number that is no value of the type of its step. `idle`:
    /// nothing runs for it, so the constant that wraps can be written.
    fn does_not_fit(&mut self, at: u32, number: BigInt, op: &str, ty: TyId, idle: bool) {
        let shown = self.show(ty);
        let (bits, signed) = self.types().int(ty).unwrap_or((32, true));
        let held = wrap(&number, bits, signed);
        let wrapping = match op {
            _ if !idle => String::new(),
            "/" => String::new(),
            "<<" if !signed => format!(". To drop the bits past it, write 0x{held:x}:{shown}"),
            _ => format!(". To wrap, write {held}:{shown}"),
        };
        self.error(at, format!("{number} does not fit {shown}: a constant does not wrap{wrapping}"));
    }

    /// An exact result as a constant of a type, or the number that does not fit.
    fn int_result<'o>(&self, value: BigInt, ty: TyId, op: &'o str) -> Result<Const, (BigInt, &'o str)> {
        if consts::int_fits(self.types(), &value, ty) {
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
        self.deeper(1);
        // (what is given no layout gives none of a receiver's on)
        let alone_first = std::mem::take(&mut self.alone_first);
        // (parentheses around an operand are around the operand still)
        let operand = std::mem::take(&mut self.operand);
        self.operand = operand && matches!(self.ast.expr(id).kind, ast::ExprKind::Paren(_));
        let mut value = self.infer_unseen(id);
        self.operand = false;
        // Only the next operand of an operator is held to the float of a
        // refused meeting: anywhere else it is refused, and no more
        if !operand && matches!(value.kind, ExprKind::AtFloat) {
            value = Expr::error(value.span);
        }
        self.alone_first = alone_first;
        self.shallower(1);
        self.saw(id, &value);
        value
    }

    fn infer_unseen(&mut self, id: ExprId) -> Expr {
        let ast = self.ast;
        let e = ast.expr(id);
        let span = e.span;
        match &e.kind {
            ast::ExprKind::Paren(inner) => {
                let mut value = self.infer(*inner);
                value.span = span;
                return value;
            }
            ast::ExprKind::Binary { op, lhs, rhs } if self.function_named(*lhs).or(self.function_named(*rhs)).is_some() => {
                return self.function_operand(*op, *lhs, *rhs, span);
            }
            ast::ExprKind::Binary { op: op @ (BinOp::And | BinOp::Or), lhs, rhs } => {
                // The right side runs only where the left is true (`&&`) or
                // false (`||`): what it assigns is assigned on that path
                let a = self.infer(*lhs);
                let (a_true, a_false) = self.take_branches();
                self.state = if *op == BinOp::And { a_true.clone() } else { a_false.clone() };
                // (and a trap in it is not one the whole always runs into)
                let trapped = self.trapped;
                let b = self.infer(*rhs);
                self.trapped = trapped;
                let (b_true, b_false) = self.take_branches();
                let (when_true, when_false) =
                    if *op == BinOp::And { (b_true, Self::join(a_false, b_false)) } else { (Self::join(a_true, b_true), b_false) };
                self.state = Self::join(when_true.clone(), when_false.clone());
                self.branches = Some((when_true, when_false));
                return self.binary(*op, a, b, span);
            }
            ast::ExprKind::Unary { op: UnOp::Not, operand } => {
                let value = self.unary(UnOp::Not, *operand, span);
                // (unary has inferred the operand, whose branches these are)
                if let Some((when_true, when_false)) = self.branches.take() {
                    self.branches = Some((when_false, when_true));
                }
                return value;
            }
            _ => {}
        }
        let value = self.infer_plain(id);
        self.branches = None;
        value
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

    /// What is assigned where the condition just inferred is true, and where
    /// it is false.
    pub fn take_branches(&mut self) -> (super::check::Assigned, super::check::Assigned) {
        self.branches.take().unwrap_or_else(|| (self.state.clone(), self.state.clone()))
    }

    fn infer_plain(&mut self, id: ExprId) -> Expr {
        let ast = self.ast;
        let e = ast.expr(id);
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
            ast::ExprKind::Bool(b) => Expr { kind: ExprKind::Const(Const::Bool(*b)), ty: is(TyId::BOOL), span },
            ast::ExprKind::Ident(name) => self.name(name),
            ast::ExprKind::Paren(inner) => {
                let mut value = self.infer(*inner);
                value.span = span;
                value
            }
            ast::ExprKind::Unary { op, operand } => self.unary(*op, *operand, span),
            ast::ExprKind::Binary { op: op @ (BinOp::Eq | BinOp::Ne), lhs, rhs }
                if self.written_none(*lhs).or(self.written_none(*rhs)).is_some() =>
            {
                self.none_compared(*op, *lhs, *rhs, span)
            }
            ast::ExprKind::Binary { op: BinOp::Coalesce, lhs, rhs } => self.coalesce(*lhs, *rhs, span),
            ast::ExprKind::Binary { op, lhs, rhs } => {
                self.operand = true;
                let a = self.infer(*lhs);
                self.operand = true;
                let b = self.infer(*rhs);
                self.binary(*op, a, b, span)
            }
            ast::ExprKind::Cast { expr, how, ty } => self.cast(*expr, *how, *ty, span),
            ast::ExprKind::Annotation { expr, ty } => {
                let ty = self.resolve_type(*ty);
                let value = self.check_to(*expr, ty, "");
                let mut value = self.closed(value);
                value.span = span;
                // A value refused the type written on it is of that type
                // all the same, and a part refused where it is
                if value.is_error() && ty != TyId::ERROR {
                    self.refused_parts.push(span);
                    return Expr { kind: ExprKind::Error, ty: is(ty), span };
                }
                // (and so is one refused before the type was written on it)
                if value.refused() {
                    self.refused_parts.push(span);
                }
                value
            }
            ast::ExprKind::Call { callee, args } => self.call(*callee, args, span),
            ast::ExprKind::Field { expr, name } => {
                let value = self.infer(*expr);
                if is_primitive(&name.text) {
                    self.unsupported(span, "a view of memory as a type");
                    return Expr::error(span);
                }
                self.field(value, name, span)
            }
            ast::ExprKind::TupleIndex { expr, index } => {
                let value = self.infer(*expr);
                self.tuple_index(value, index, span)
            }
            ast::ExprKind::Index { expr, index } => {
                let value = self.infer(*expr);
                self.index(value, *index, span)
            }
            ast::ExprKind::Tuple(args) => self.tuple_literal(args, span, None),
            ast::ExprKind::Array(elements) => self.array_literal(elements, span, None),
            ast::ExprKind::Repeat { value, count } => self.repeat(*value, *count, span, None),
            ast::ExprKind::Sizeof(ty) => self.sizeof(*ty, span),
            ast::ExprKind::If { branches, else_block } => self.if_value(branches, *else_block, span, None),
            ast::ExprKind::TypeName(name) if matches!(self.visible_symbol(&name.text), Some(Symbol::Type(_))) => {
                self.type_as_value(name, span)
            }
            ast::ExprKind::TypeName(name) if matches!(self.visible_symbol(&name.text), Some(Symbol::Variant(..))) => {
                match self.visible_symbol(&name.text) {
                    Some(Symbol::Variant(of, index)) => self.variant_value(of, index, span),
                    _ => Expr::error(span),
                }
            }
            // (a variant of an enum that is left out: that is its one error)
            ast::ExprKind::TypeName(name) if self.lookup_symbol(&name.text).is_none() && self.left_out.contains(name.text.as_str()) => {
                Expr::error(span)
            }
            ast::ExprKind::TypeName(name) if self.lookup_symbol(&name.text).is_none() && self.lookup_nested(&name.text).is_none() => {
                let message = self.unknown_identifier(&name.text, span.start);
                self.error(span.start, message);
                Expr::error(span)
            }
            ast::ExprKind::None => self.none_alone(span),
            other => {
                let what = match other {
                    ast::ExprKind::Str(_) => "a string",
                    ast::ExprKind::TypeName(_) => "a capitalised name as a value",
                    ast::ExprKind::Unit => "() as a value",
                    ast::ExprKind::Type(_) => "a type as an argument",
                    ast::ExprKind::Deref(_) | ast::ExprKind::Pun { .. } => "memory",
                    ast::ExprKind::Range { .. } => "an index",
                    _ => "this expression",
                };
                self.unsupported(span, what);
                Expr::error(span)
            }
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
        // (a variable or a nested function of the name is what it names)
        if self.scoped(&name.text).is_some() {
            return None;
        }
        match self.visible_symbol(&name.text) {
            Some(Symbol::Func(id)) => Some(id),
            _ => None,
        }
    }

    /// An operator with a function's name for an operand.
    fn function_operand(&mut self, op: BinOp, lhs: ExprId, rhs: ExprId, span: Span) -> Expr {
        let text = op.text();
        let mut shown = Vec::new();
        let mut name = None;
        let mut refused = false;
        for side in [lhs, rhs] {
            let at = self.ast.expr(side).span.start;
            let ty = match self.function_named(side) {
                Some(id) => {
                    name.get_or_insert(self.funcs[id.0 as usize].name.clone());
                    self.func_shown.get(&id.0).cloned().unwrap_or_default()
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
        if matches!(op, BinOp::And | BinOp::Or) {
            return Expr { kind: ExprKind::Error, ty: is(TyId::BOOL), span };
        }
        if let ([left, right], false, Some(name)) = (shown.as_slice(), refused, name) {
            self.error(
                span.start,
                format!("'{text}' cannot be applied to {left} and {right}: '{name}' is a function, which has no run-time value yet"),
            );
        }
        Expr::error(span)
    }

    pub(super) fn name(&mut self, name: &ast::Name) -> Expr {
        let span = name.span;
        if self.lookup_nested(&name.text).is_some() && !self.bound_here(&name.text) {
            self.error(span.start, format!("'{}' is a nested function: it can only be called", name.text));
            return Expr::error(span);
        }
        // In a signature, a parameter of it has no value to read: what
        // names one is no constant, which the type that reads it says
        if self.signature_param(&name.text).is_some() {
            self.unsaid = true;
            return Expr::error(span);
        }
        if let Some((_, local)) = self.assigned_root.filter(|(at, _)| *at == span.start) {
            let ty = self.locals[local.0 as usize].ty;
            return self.read_place(Place::Local(local), ty, span);
        }
        if let Some(binding) = self.lookup_local(&name.text, span.start) {
            let local = binding.local;
            let ty = self.locals[local.0 as usize].ty;
            return self.read_place(Place::Local(local), ty, span);
        }
        // A def whose value names something is not written out where it
        // is used: it stays its name, and a variable that was refused the
        // name is what the name reads
        if let Some(Symbol::Def(id)) = self.visible_symbol(&name.text) {
            if self.def_named.get(&id).copied().unwrap_or(true) {
                if let Some((local, _)) = self.behind(&name.text, span.start) {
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
        match self.visible_symbol(&name.text) {
            // A length is a constant, which neither a global nor a
            // function is: the type that reads it says so. (In a body a
            // global has its type, and the length of an array it holds is
            // a constant: `[g.len]u8`.)
            Some(Symbol::Global(_)) if self.length_at.is_some() && (self.declaring || self.constant) => {
                self.unsaid = true;
                Expr::error(span)
            }
            Some(Symbol::Func(_)) if self.length_at.is_some() => {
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
                        value.span = span;
                        value
                    }
                    None => Expr::error(span),
                }
            }
            Some(Symbol::Func(_)) => {
                self.error(
                    span.start,
                    format!("'{}' is a function, which has no run-time value yet: it can only be called, or given for a comptime function parameter", name.text),
                );
                Expr::error(span)
            }
            Some(Symbol::Type(_)) => self.type_as_value(name, span),
            Some(Symbol::Variant(of, index)) => self.variant_value(of, index, span),
            Some(Symbol::Other) => Expr::error(span),
            None if is_primitive(&name.text) => {
                self.error(span.start, format!("'{}' is a type; a type can only be passed for a comptime parameter", name.text));
                Expr::error(span)
            }
            None => {
                // (a global that a constant does not see is unknown there,
                // and no other name is meant)
                let message = match self.lookup_symbol(&name.text) {
                    Some(Symbol::Global(_)) => format!("unknown identifier '{}'", name.text),
                    _ => self.unknown_identifier(&name.text, span.start),
                };
                self.error(span.start, message);
                Expr::error(span)
            }
        }
    }

    /// A call of a name that is a value: no value is a function.
    fn call_of_value(&mut self, name: &ast::Name, span: Span) -> Expr {
        let value = self.name(name);
        if !value.is_error() {
            let shown = self.show_ty(&value.ty);
            self.error(name.span.start, format!("cannot call non-function type: {shown}"));
        } else if self.length_at.is_some() {
            // (a call is no constant, whatever is called)
            self.unsaid = true;
        }
        Expr::error(span)
    }

    /// A variable read. A local has to have a value on every path to here,
    /// which is said once, at its first such read.
    pub fn read_place(&mut self, place: Place, ty: TyId, span: Span) -> Expr {
        match place {
            Place::Local(local) => {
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
                Expr { kind: ExprKind::Local(local), ty: is(ty), span }
            }
            Place::Global(global) => Expr { kind: ExprKind::Global(global), ty: is(ty), span },
        }
    }

    /// The message for a name nothing declares: a variable of a block that
    /// has ended, or the nearest name there is.
    pub fn unknown_identifier(&self, name: &str, at: u32) -> String {
        // (a length of a declaration is read before anything has a name to offer)
        if self.declaring && self.length_at.is_some() {
            return format!("unknown identifier '{name}'");
        }
        if let Some(unseen) = self.unseen_name(name, at) {
            return unseen;
        }
        for scope in self.scopes.iter().rev() {
            if let Some((_, at)) = scope.ended.iter().find(|(n, _)| n == name) {
                let (line, col) = self.lines.line_col(self.source, *at);
                return format!("unknown identifier '{name}': the let at {line}:{col} is seen to the end of its block only");
            }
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
        let locals = locals.into_iter();
        // (a constant sees what is declared above it, a function too)
        let seen = |symbol: &Symbol, declared: u32| !self.constant || !matches!(symbol, Symbol::Func(_)) || declared < at;
        let module = self
            .symbols
            .iter()
            .filter(|(n, symbol, declared)| self.offered_symbol(n).is_some() && seen(symbol, *declared))
            .map(|(n, _, _)| n.as_str());
        for candidate in locals.chain(module) {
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

    fn unary(&mut self, op: UnOp, operand: ExprId, span: Span) -> Expr {
        if matches!(op, UnOp::Ref | UnOp::Mut) {
            self.unsupported(span, "an address");
            return Expr::error(span);
        }
        let a = self.infer(operand);
        if a.is_error() {
            return Expr::error(span);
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
        let shown = self.show_ty(&a.ty);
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
                // The negation of a float literal is the literal of the other sign
                if let (true, ExprKind::Const(Const::Float(f))) = (negate, &a.kind) {
                    if matches!(ty, Ty::Lit(_)) {
                        // (of one in parentheses, it is computed)
                        let written = self.source.as_bytes().get(a.span.start as usize) != Some(&b'(');
                        let float = if written { negated(f) } else { Float::computed(-f.value) };
                        return Expr { kind: ExprKind::Const(Const::Float(float.clone())), ty: Ty::Lit(LitSet::Floats(vec![float])), span };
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
    pub fn compound(&mut self, op: BinOp, target: Expr, value: ExprId, span: Span) -> Expr {
        let ty = target.ty();
        // (a brand computes with nothing)
        if self.brand_ty(&target.ty).is_some() && self.written_none(value).is_none() {
            let value = self.infer(value);
            if !value.is_error() {
                self.brand_compound(op, &target, &value, span);
            }
            return Expr::error(span);
        }
        // What the operator does not take is said of the variable, before
        // its value is looked at
        if let Some(problem) = self.operand_problem(op, &target.ty) {
            self.error(span.start, problem);
            self.infer(value);
            return Expr::error(span);
        }
        if let Some(at) = self.written_none(value) {
            return self.none_to(at, span, ty, "");
        }
        // (the value is given to the variable's type, as in `x = x op e`)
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
        // A struct, a tuple or an array has no operators. (One on the right
        // of a number's is a value that does not meet the number's type.)
        if !value.is_error() && (self.is_compound(ty) || self.types().variants(ty).is_some()) {
            let (left, right) = (self.show_ty(&target.ty), self.show_ty(&value.ty));
            self.error(span.start, format!("'{}=' cannot be applied to {left} and {right}", op.text()));
            return Expr::error(span);
        }
        let value = match op {
            BinOp::Shl | BinOp::Shr | BinOp::Rotl | BinOp::Rotr => {
                let integer = match &value.ty {
                    Ty::Is(count) => *count == TyId::ERROR || self.types().is_int(*count),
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
                if divides && !value.is_error() && self.zero_divisor(&format!("{}=", op.text()), &written, Some(ty)) {
                    return Expr::error(span);
                }
                value
            }
            _ => value,
        };
        if target.is_error() {
            // The variable was refused: a count is still one, and where
            // the variable's type is not known, it is no negative one
            if matches!(op, BinOp::Shl | BinOp::Shr | BinOp::Rotl | BinOp::Rotr) && !value.is_error() {
                let of = (ty != TyId::ERROR).then(|| self.program.types.base(ty)).filter(|ty| self.types().is_int(*ty));
                self.count_problem(&value, of, span.start);
            }
            return Expr::error(span);
        }
        let result = self.binary(op, target, value, span);
        self.coerce(result, ty, "")
    }

    /// A constant count, typed or not, is at least 0 and below the width
    /// of the type that is shifted, where that is known. Says so.
    fn count_problem(&mut self, count: &Expr, of: Option<TyId>, at: u32) -> bool {
        let counts: Vec<BigInt> = match (&count.ty, count.known()) {
            (Ty::Lit(LitSet::Ints(counts)), _) => counts.clone(),
            (_, Some((Const::Int(count), _))) => vec![count],
            _ => Vec::new(),
        };
        let bits = of.and_then(|ty| self.types().int(ty)).map(|(bits, _)| bits);
        let Some(count) = counts.iter().find(|c| c.is_negative() || bits.is_some_and(|bits| **c >= BigInt::from(bits))) else {
            return false;
        };
        let message = match (count.is_negative(), of, bits) {
            (false, Some(ty), Some(bits)) => format!("shift count {count} is not below the width of {}, {bits} bits", self.show(ty)),
            _ => format!("shift count {count} is negative"),
        };
        self.error(at, message);
        true
    }

    /// An operator on two operands. One of them that is a refused meeting
    /// of a float and an integer is held to the float's type, and what is
    /// computed from it is refused as it is.
    pub fn binary(&mut self, op: BinOp, a: Expr, b: Expr, span: Span) -> Expr {
        let held = matches!(a.kind, ExprKind::AtFloat) || matches!(b.kind, ExprKind::AtFloat);
        let value = self.binary_of(op, a, b, span);
        match value.ty {
            Ty::Is(ty) if held && !value.refused() && ty != TyId::ERROR => {
                let kind = if ty == TyId::BOOL { ExprKind::Error } else { ExprKind::AtFloat };
                Expr { kind, ty: is(ty), span }
            }
            _ => value,
        }
    }

    fn binary_of(&mut self, op: BinOp, a: Expr, b: Expr, span: Span) -> Expr {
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
                return Expr { kind: ExprKind::Error, ty: is(TyId::BOOL), span };
            }
            let kind = if op == BinOp::And { ExprKind::And(Box::new(a), Box::new(b)) } else { ExprKind::Or(Box::new(a), Box::new(b)) };
            return Expr { kind, ty: is(TyId::BOOL), span };
        }
        if a.is_error() || b.is_error() {
            return Expr::error(span);
        }
        // (a brand is compared, never computed with)
        if self.brand_ty(&a.ty).or(self.brand_ty(&b.ty)).is_some() {
            return self.brand_binary(op, a, b, span);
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
            return if comparison { Expr { kind: ExprKind::Error, ty: is(TyId::BOOL), span } } else { Expr::error(span) };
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
        // A comparison is a bool whatever it compares: refused, it is one still
        let refused = |span: Span| if comparison { Expr { kind: ExprKind::Error, ty: is(TyId::BOOL), span } } else { Expr::error(span) };
        // What an operand may be
        for side in [&a, &b] {
            if let Ty::Is(ty) = &side.ty {
                if !self.types().is_number(*ty) && !self.types().is_bool(*ty) {
                    self.unsupported(side.span, "an operator on this type");
                    return Expr::error(span);
                }
            }
        }
        if let Some(problem) = self.operand_problem(op, &a.ty).or_else(|| self.operand_problem(op, &b.ty)) {
            self.error(span.start, problem);
            return refused(span);
        }
        // A bool agrees with a bool alone
        if self.is_bool(&a.ty) || self.is_bool(&b.ty) {
            let mut shown = [self.show_ty(&a.ty), self.show_ty(&b.ty)];
            shown.sort();
            self.error(span.start, format!("mismatched operands for '{text}': {} and {} (cast one side explicitly)", shown[0], shown[1]));
            return refused(span);
        }
        // A literal divisor is tested for zero
        if matches!(op, BinOp::Div | BinOp::Rem) && self.zero_divisor(text, &b, None) {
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
                        return refused(span);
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
                        return if comparison { refused(span) } else { Expr { kind: ExprKind::AtFloat, ty: is(float), span } };
                    }
                    let mut shown = [self.show(ta), self.show(tb)];
                    shown.sort();
                    let fix =
                        self.untyped_let(&a, bb).or_else(|| self.untyped_let(&b, ba)).unwrap_or("write a cast, as in x as T".to_string());
                    self.error(span.start, format!("mismatched operands for '{text}': {} and {} ({fix})", shown[0], shown[1]));
                    return refused(span);
                };
                let (a, b) = (self.agreed(a, ty), self.agreed(b, ty));
                self.operator(op, a, b, ty, span)
            }
            (Ty::Is(concrete), Ty::Lit(set)) | (Ty::Lit(set), Ty::Is(concrete)) => {
                let literal_first = matches!(a.ty, Ty::Lit(_));
                let (mut literal, other) = if literal_first { (a, b) } else { (b, a) };
                let ty = self.program.types.base(concrete);
                if self.types().is_int(ty) && !set.is_int() {
                    let message = format!(
                        "float literal {} meets {}: write {} to {}",
                        set.show_written(),
                        self.show(concrete),
                        self.cast_operand(other.span),
                        self.float_shown()
                    );
                    // (said at the integer, whichever side it is written on)
                    self.error(other.span.start, message);
                    return if comparison { refused(span) } else { Expr::error(span) };
                }
                // A literal that is no value of the type is refused, and
                // the operator computes in the type all the same
                let typed = |span: Span| Expr { kind: ExprKind::Error, ty: if comparison { is(TyId::BOOL) } else { is(ty) }, span };
                if let Some((at, message)) = self.literal_problem(&literal, &set, ty, Taken::Nothing) {
                    self.error(at, message);
                    // (of constants alone, it is a constant refused: that
                    // it is none is not said too)
                    if self.is_constant(&other) {
                        self.refused_parts.push(span);
                    }
                    return typed(span);
                }
                // (and for zero as the number it is in the type the operator
                // computes in)
                if matches!(op, BinOp::Div | BinOp::Rem) && !literal_first && self.zero_divisor(text, &literal, Some(ty)) {
                    return Expr::error(span);
                }
                if !self.settle(&mut literal, ty) {
                    // (a part of it refused: of constants alone, the same)
                    if self.is_constant(&other) {
                        self.refused_parts.push(span);
                    }
                    return typed(span);
                }
                let other = self.agreed(other, ty);
                let (a, b) = if literal_first { (literal, other) } else { (other, literal) };
                self.operator(op, a, b, ty, span)
            }
        }
    }

    /// A divisor of literal type excludes zero (reference 4.1): said where
    /// it does not. `computed_in`: the type the division is computed in,
    /// where the other operand has one; an `f32` rounds a literal to zero
    /// that an `f64` holds.
    fn zero_divisor(&mut self, text: &str, divisor: &Expr, computed_in: Option<TyId>) -> bool {
        let message = match &divisor.ty {
            Ty::Lit(LitSet::Ints(values)) if values.iter().all(Zero::is_zero) => {
                // (a length is computed where the program is compiled:
                // nothing is there to trap)
                if let Some(at) = self.length_at {
                    self.error(at, "array length divides by zero");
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

    /// An operator on two operands of one concrete type.
    fn operator(&mut self, op: BinOp, a: Expr, b: Expr, ty: TyId, span: Span) -> Expr {
        // (an integer divided by a zero of its type traps where it runs)
        if matches!(op, BinOp::Div | BinOp::Rem) && matches!(&b.kind, ExprKind::Const(Const::Int(zero)) if zero.is_zero()) {
            self.trapped = true;
        }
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
                                match self.length_at {
                                    Some(at) => self.error(at, "array length divides by zero"),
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
        let text = op.text();
        let rotation = matches!(op, BinOp::Rotl | BinOp::Rotr);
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
        // A literal left operand with a count that is no literal, and the
        // operands of a rotation, default first, where any type would do
        let a = self.defaulted(a, Taken::Any);
        if a.is_error() {
            return Expr::error(span);
        }
        let ty = self.program.types.base(a.ty());
        let (bits, _) = self.types().int(ty).unwrap();
        if self.count_problem(&b, Some(ty), span.start) {
            return Expr::error(span);
        }
        let b = self.defaulted(b, Taken::Nothing);
        if b.is_error() {
            return Expr::error(span);
        }
        if rotation && bits < 32 {
            self.unsupported(span, "a rotation of an integer narrower than 32 bits");
            return Expr::error(span);
        }
        let a = self.agreed(a, ty);
        let mut value = Expr { kind: ExprKind::Binary(op, Box::new(a), Box::new(b)), ty: is(ty), span };
        if !rotation && !self.fold(&mut value) {
            return Expr::error(span);
        }
        value
    }

    fn cast(&mut self, operand: ExprId, how: ast::Conversion, ty: ast::TypeId, span: Span) -> Expr {
        // Not even as its own type: a function is no value to convert
        if let Some(id) = self.function_named(operand) {
            let to = self.resolve_type(ty);
            if to == TyId::ERROR {
                return Expr::error(span);
            }
            let message = format!(
                "cannot cast {} to {}: '{}' is a function, which has no run-time value yet",
                self.func_shown.get(&id.0).cloned().unwrap_or_default(),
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
            if to != TyId::ERROR && how != ast::Conversion::As {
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
        // Every value of a float literal type, truncated, is a value of
        // the integer type it is cast to (reference 2.10): what would trap
        // where it runs is known here
        if let (Ty::Lit(LitSet::Floats(values)), ast::Conversion::To, Some((least, most))) = (&value.ty, how, self.types().int_range(to)) {
            let (least, most) = (BigInt::from(least), BigInt::from(most));
            let out = values.iter().find(|f| !BigInt::from_f64(f.value.trunc()).is_some_and(|n| least <= n && n <= most));
            if let Some(out) = out {
                // (the cast is still one: where it runs, it traps)
                let message = format!("{} is out of the range of {}", consts::show_f64(out.value), self.show(to));
                self.error(span.start, message);
            }
        }
        // A literal takes its default first, and must fit it
        let direct = matches!(value.kind, ExprKind::Const(_));
        let value = self.defaulted(value, Taken::Cast { how, to, direct });
        if to == TyId::ERROR {
            return Expr::error(span);
        }
        // A cast to what is no number and no bool is computed where the
        // program runs, so it is no constant of a global. One that is
        // refused itself has its error, and nothing more is asked of it.
        let runs = !self.types().is_number(to) && !self.types().is_bool(to);
        if value.is_error() {
            self.cast_runs |= runs;
            // (a cast of what is refused is of its type all the same,
            // unless a constant in it is refused: that is no number)
            if self.holds_refused(self.ast.expr(operand).span) {
                return Expr::error(span);
            }
            return Expr { kind: ExprKind::Error, ty: is(to), span };
        }
        let cast = self.cast_value(value, to, how, span);
        self.cast_runs |= runs && !cast.refused();
        cast
    }

    /// A value cast to a type.
    fn cast_value(&mut self, value: Expr, to: TyId, how: ast::Conversion, span: Span) -> Expr {
        let from = value.ty();
        if self.types().bound(to).is_some() {
            self.unsupported(span, "a cast to a ranged integer");
            return Expr::error(span);
        }
        // (a brand is made and read with `as`)
        let value = match self.brand_cast(value, to, how, span) {
            Ok(cast) => return cast,
            Err(value) => value,
        };
        let scalar = |ty: TyId| self.types().is_number(ty) || self.types().is_bool(ty);
        if !scalar(from) || !scalar(to) {
            let (shown_from, shown_to) = (self.show(from), self.show(to));
            if how == ast::Conversion::To && !self.types().is_number(to) {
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
            } else if !scalar(from) && !scalar(to) && self.passes(self.types().base(from), to) {
                // A value passes for the type it is already, by another
                // name; a range is nothing in a register
                let mut value = self.closed(value);
                value.ty = is(to);
                value.span = span;
                return value;
            } else {
                // (an enum is cast to its own type alone)
                let hint = if self.types().variants(from).is_some() {
                    ": an enum is no number; take it apart with if let"
                } else if self.types().variants(to).is_some() {
                    ": an enum value is made by naming its variant"
                } else {
                    ""
                };
                self.error(span.start, format!("cannot cast {shown_from} to {shown_to}{hint}"));
                // (what is refused as an enum is a value of the enum all
                // the same, as a variant that is refused is)
                if self.types().variants(to).is_some() {
                    return Expr { kind: ExprKind::Error, ty: is(to), span };
                }
            }
            return Expr::error(span);
        }
        // A float known here that, truncated, is no value of the 32 or 64
        // bits the integer type is computed in traps where the cast runs
        // (reference 2.10): nothing is reached past it
        if how == ast::Conversion::To && self.types().is_float(from) {
            if let (Some((bits, signed)), Some(Const::Float(f))) = (self.types().int(to), self.constant_value(&value)) {
                let width = if bits > 32 { 64 } else { 32 };
                let half: BigInt = BigInt::one() << (width - 1);
                let (least, most): (BigInt, BigInt) = if signed { (-half.clone(), half - 1) } else { (BigInt::zero(), half * 2 - 1) };
                if !BigInt::from_f64(f.value.trunc()).is_some_and(|n| least <= n && n <= most) {
                    self.trapped = true;
                }
            }
        }
        let written = shown(value.span.text(self.source)).to_string();
        match cast_rule(self.types(), from, to, how, &written) {
            // (a cast to the type a value has is the value as it is)
            Ok(Some(_)) if from == to && self.types().int(to).is_some() => {
                let mut value = value;
                value.span = span;
                value
            }
            Ok(Some(how)) => {
                let mut converted = self.convert(how, value, to);
                converted.span = span;
                converted
            }
            Ok(None) => {
                self.unsupported(span, "this conversion");
                Expr::error(span)
            }
            Err(message) => {
                self.error(span.start, message);
                Expr::error(span)
            }
        }
    }

    fn call(&mut self, callee: ExprId, args: &'a [ast::Arg], span: Span) -> Expr {
        let ast = self.ast;
        let name = match &ast.expr(callee).kind {
            ast::ExprKind::Ident(name) => name,
            ast::ExprKind::TypeName(name) => {
                // (a nested function refused a type's name: nothing more is said of its calls)
                if self.lookup_nested(&name.text).is_some() {
                    return Expr::error(span);
                }
                if let Some(Symbol::Variant(of, index)) = self.lookup_symbol(&name.text) {
                    return self.variant_call(name, of, index, args, span);
                }
                if !matches!(self.lookup_symbol(&name.text), Some(Symbol::Type(_))) {
                    // (a variant of an enum that is left out: that is its one error)
                    if self.lookup_symbol(&name.text).is_none() && self.left_out.contains(name.text.as_str()) {
                        self.infer_args(args);
                        return Expr::error(span);
                    }
                    if self.lookup_symbol(&name.text).is_none() && !is_primitive(&name.text) {
                        let message = self.unknown_identifier(&name.text, name.span.start);
                        self.error(name.span.start, message);
                    } else {
                        self.unsupported(span, "a call of a capitalised name that is no type of the module");
                    }
                    return Expr::error(span);
                }
                let ty = self.named_type(name);
                return self.constructor(name, ty, args, span);
            }
            ast::ExprKind::Field { expr, name } => return self.method_call(*expr, name, args, span),
            _ => {
                self.unsupported(span, "this call");
                return Expr::error(span);
            }
        };
        match self.lookup_nested(&name.text) {
            Some(Some(id)) => return self.call_func(id, name, None, args, span),
            // (one refused where it is declared: nothing more is said of its calls)
            Some(None) => return Expr::error(span),
            None => {}
        }
        let positional = args.iter().all(|a| a.name.is_none() && a.value.is_some());
        if self.lookup_local(&name.text, name.span.start).is_some() {
            // A variable hides a function of its name, and no builtin
            match Builtin::named(&name.text) {
                Some(builtin) if positional => return self.builtin(builtin, None, args, span),
                _ => return self.call_of_value(name, span),
            }
        }
        let positional = args.iter().all(|a| a.name.is_none() && a.value.is_some());
        match self.visible_symbol(&name.text) {
            // (no function has its signature yet: the call is no constant,
            // which the length says)
            Some(Symbol::Func(_)) if self.declaring && self.length_at.is_some() => {
                self.unsaid = true;
                Expr::error(span)
            }
            Some(Symbol::Func(id)) => self.call_func(id, name, None, args, span),
            Some(Symbol::Type(_)) => {
                let ty = self.named_type(name);
                self.constructor(name, ty, args, span)
            }
            Some(Symbol::Variant(of, index)) => self.variant_call(name, of, index, args, span),
            Some(Symbol::Other) => Expr::error(span),
            Some(Symbol::Global(_) | Symbol::Def(_)) => self.call_of_value(name, span),
            None if is_primitive(&name.text) => {
                self.error(
                    span.start,
                    format!("{0} is a primitive type, which has no constructor: to convert a value write x to {0}", name.text),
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
                None if matches!(name.text.as_str(), "view" | "cstr" | "cstr_len") => {
                    self.unsupported(span, &name.text);
                    Expr::error(span)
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

    /// The arguments of a call that is refused for how they are written:
    /// each is still something by itself, and says what is wrong in it.
    fn arguments_alone(&mut self, args: &[ast::Arg]) {
        for arg in args {
            // (but for one that is written as a type)
            if let Some(value) = arg.value.filter(|&value| !self.reads_as_type(value)) {
                self.infer(value);
            }
        }
    }

    /// Whether an expression is written as a type is: a type's name, or
    /// types in parentheses.
    fn reads_as_type(&self, e: ExprId) -> bool {
        match &self.ast.expr(e).kind {
            ast::ExprKind::TypeName(_) => true,
            ast::ExprKind::Ident(name) => name.text.starts_with(|c: char| c.is_ascii_uppercase()) || is_primitive(&name.text),
            ast::ExprKind::Paren(inner) => self.reads_as_type(*inner),
            ast::ExprKind::Tuple(args) => {
                !args.is_empty() && args.iter().all(|arg| arg.value.is_some_and(|value| self.reads_as_type(value)))
            }
            _ => false,
        }
    }

    /// A call of the one function of a name. `receiver`: the call is
    /// written `x.f(a)`, and `x`, which is its first argument, is checked.
    fn call_func(&mut self, id: hir::FuncId, name: &ast::Name, receiver: Option<Expr>, args: &[ast::Arg], span: Span) -> Expr {
        // (a method call is where its receiver starts)
        let starts = receiver.as_ref().map_or(span.start, |receiver| receiver.span.start);
        if !args.iter().all(|a| a.name.is_none() && a.value.is_some()) {
            self.error(span.start, format!("'{}' takes positional arguments", name.text));
            self.arguments_alone(args);
            return Expr::error(span);
        }
        let info = &self.funcs[id.0 as usize];
        let (params, result) = (info.params.clone(), info.result);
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
        // Each argument that has a parameter is checked against it, also
        // where their number is wrong; the call has its result's type then too
        let mut values = Vec::new();
        let mut rest = params.iter();
        if let Some(receiver) = receiver {
            if let Some(&param) = rest.next() {
                values.push(self.coerce(receiver, param, "receiver: "));
            }
        }
        for (i, (arg, &param)) in args.iter().zip(rest).enumerate() {
            values.push(self.check_to(arg.value.unwrap(), param, &format!("argument {}: ", i + 1)));
        }
        // (a nested function is passed what it captures, after the arguments)
        self.nested_call(id, span.start);
        // (a call in a constant is refused, and puts in nothing)
        if self.funcs[id.0 as usize].inline && !self.constant {
            self.take(Take::Inline(id), starts);
        }
        if params.len() != got || values.iter().any(Expr::is_error) || result == TyId::ERROR {
            return Expr { kind: ExprKind::Error, ty: is(result), span };
        }
        Expr { kind: ExprKind::Call(id, values), ty: is(result), span }
    }

    /// `x.f(a)`: the call `f(x, a)`, as `x` has no member `f` (reference
    /// 4.9). What is said of the call is said at the method's name.
    fn method_call(&mut self, receiver: ExprId, name: &ast::Name, args: &[ast::Arg], span: Span) -> Expr {
        let at = name.span.start;
        // The function, or what has its name in its place: a variable hides
        // a function, and nothing hides a builtin
        let nested = self.lookup_nested(&name.text);
        let local = if nested.is_some() { None } else { self.lookup_local(&name.text, at).map(|b| (b.local, b.param)) };
        let symbol = match nested {
            Some(Some(id)) => Some(Symbol::Func(id)),
            Some(None) => Some(Symbol::Other),
            None if local.is_some() => None,
            None => self.visible_symbol(&name.text),
        };
        // A member wins, so the receiver is first what it is by itself. A
        // set that is nothing by itself (an array written out, the
        // branches of an `if`) may still be what the function's first
        // parameter takes, as it is where it is written as the argument
        let param = match symbol {
            Some(Symbol::Func(id)) if !is_primitive(&name.text) => self.funcs[id.0 as usize].params.first().copied(),
            _ => None,
        };
        let first = param.filter(|_| self.written_set(receiver));
        // (the receiver is in the name after the dot, which is in the call)
        self.deeper(1);
        let around = (std::mem::replace(&mut self.alone_first, first.is_some()), std::mem::replace(&mut self.met_layout, false));
        let value = match (self.written_none(receiver), param, first) {
            // (a `none` is the call's first argument, and is refused as
            // that argument is)
            (Some(none), Some(param), _) => self.none_to(none, self.ast.expr(receiver).span, param, "argument 1: "),
            (_, _, Some(first)) => self.infer_with(receiver, Some(first)),
            _ => self.infer(receiver),
        };
        let met_layout = std::mem::replace(&mut self.met_layout, around.1);
        self.alone_first = around.0;
        self.shallower(1);
        if is_primitive(&name.text) {
            self.unsupported(span, "a view of memory as a type");
            return Expr::error(span);
        }
        let hidden = match (local, symbol) {
            (Some((local, param)), _) => Some((if param { "parameter" } else { "variable" }, self.show(self.locals[local.0 as usize].ty))),
            (None, Some(Symbol::Global(id))) => Some(("global", self.show(self.globals[id.0 as usize].ty))),
            (None, Some(Symbol::Def(id))) => self.def_value(id).map(|value| ("def", self.show_ty(&value.ty))),
            _ => None,
        };
        let builtin = if matches!(symbol, Some(Symbol::Func(_) | Symbol::Other)) { None } else { Builtin::named(&name.text) };
        let func = match symbol {
            Some(Symbol::Func(id)) => Some(id),
            _ => None,
        };
        // A member wins: a field that is called is still the field (of a
        // receiver that is refused nothing more is said)
        let member = !met_layout
            && !value.refused()
            && match value.ty {
                Ty::Is(ty) => match self.types().kind(ty) {
                    // (a literal by position has the names of the first
                    // parameter's fields, which are not its own)
                    TyKind::Tuple(_) if first.is_some() => self.owns_field(&value, &name.text),
                    TyKind::Tuple(fields) => fields.iter().any(|f| f.name.as_deref() == Some(&name.text)),
                    TyKind::Array { .. } => name.text == "len" || name.text == "ptr",
                    _ => false,
                },
                Ty::Lit(_) => false,
            };
        if member {
            let field = self.field(value, name, Span::new(span.start, name.span.end));
            if !field.is_error() {
                let shown = self.show_ty(&field.ty);
                if func.is_some() && local.is_none() {
                    self.error(
                        span.start,
                        format!(
                            "cannot call non-function type: {shown} ('{0}' is a field here, and a field wins over the function '{0}': write {0}(...))",
                            name.text
                        ),
                    );
                    for arg in args {
                        if let Some(arg) = arg.value {
                            self.infer(arg);
                        }
                    }
                } else {
                    self.error(span.start, format!("cannot call non-function type: {shown}"));
                }
            }
            return Expr::error(span);
        }
        // (of a receiver that is refused nothing more is said, though it has a type)
        let refused = value.is_error() || value.refused() || self.holds_refused(value.span);
        if refused || matches!(symbol, Some(Symbol::Other)) || (func.is_none() && builtin.is_none()) {
            let mut shown = vec![self.show_ty(&value.ty)];
            for arg in args {
                if let Some(arg) = arg.value {
                    let arg = self.infer(arg);
                    shown.push(self.show_ty(&arg.ty));
                }
            }
            if !refused && !matches!(symbol, Some(Symbol::Other)) {
                let on = &shown[0];
                let message = match hidden {
                    Some((what, ty)) => {
                        format!("no field '{0}' on type {on}, and '{0}' here is the {what} {0}: {ty}, which is no function", name.text)
                    }
                    None => format!("no field '{0}' on type {on}, and no function '{0}' accepts ({1})", name.text, shown.join(", ")),
                };
                self.error(at, message);
            }
            return Expr::error(span);
        }
        // The call has a place of its own, where the method's name is: the
        // calls of a chain all start where the chain does
        let written = Span::new(at, span.end);
        let mut call = match func {
            Some(id) => self.call_func(id, name, Some(value), args, written),
            None => {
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

    /// Whether a value has a field of a name by itself: one written in a
    /// literal, in every branch of an `if`, or one of the type of anything
    /// else.
    fn owns_field(&self, value: &Expr, name: &str) -> bool {
        match &value.kind {
            ExprKind::Tuple { literal: Some(names), .. } => {
                names.iter().any(|written| matches!(written, Some((written, _)) if written == name))
            }
            ExprKind::If { branches, otherwise } => branches
                .iter()
                .map(|(_, block)| block)
                .chain(otherwise.iter())
                .filter_map(|block| block.value.as_deref())
                .all(|v| self.owns_field(v, name)),
            _ => match value.ty {
                Ty::Is(ty) => self.types().fields(ty).is_some_and(|fields| fields.iter().any(|f| f.name.as_deref() == Some(name))),
                Ty::Lit(_) => false,
            },
        }
    }

    fn builtin(&mut self, builtin: Builtin, receiver: Option<Expr>, args: &[ast::Arg], span: Span) -> Expr {
        let name = builtin.name();
        let got = args.len() + receiver.is_some() as usize;
        if got != builtin.arity() {
            let plural = if builtin.arity() == 1 { "" } else { "s" };
            self.error(span.start, format!("{name} expects {} argument{plural}, got {got}", builtin.arity()));
            return Expr::error(span);
        }
        let mut values: Vec<Expr> = receiver.into_iter().collect();
        for arg in args {
            values.push(self.infer(arg.value.unwrap()));
        }
        if values.iter().any(Expr::is_error) {
            return Expr::error(span);
        }
        // (a brand is compared, never computed with: `min` and `max` compare)
        if values.iter().any(|v| self.brand_ty(&v.ty).is_some()) {
            return self.brand_builtin(builtin, values, span);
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
                    return Expr::error(span);
                }
                let mut value = Expr { kind: ExprKind::Builtin(builtin, values), ty: is(ty), span };
                if !self.fold(&mut value) {
                    return Expr::error(span);
                }
                value
            }
            Builtin::Clz | Builtin::Ctz | Builtin::Popcnt => {
                let value = self.defaulted(values.remove(0), Taken::Nothing);
                if value.is_error() {
                    return Expr::error(span);
                }
                let ty = value.ty();
                match self.types().int(ty) {
                    Some((bits, _)) if bits <= 64 => {}
                    _ => {
                        let shown = self.show(ty);
                        self.error(value.span.start, format!("{name} requires an integer type, got {shown}"));
                        return Expr::error(span);
                    }
                }
                Expr { kind: ExprKind::Builtin(builtin, vec![value]), ty: is(TyId::U8), span }
            }
            Builtin::Abs | Builtin::Min | Builtin::Max => self.numeric_builtin(builtin, values, span),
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
        let mut least: Option<BigInt> = None;
        for value in &values {
            let bound = match (&value.ty, value.known()) {
                (_, Some((Const::Int(n), _))) if !n.is_negative() => Some(n + BigInt::one()),
                (Ty::Is(ty), _) => self.types().bound(*ty).map(BigInt::from),
                (Ty::Lit(LitSet::Ints(all)), _) => all.iter().max().filter(|n| !n.is_negative()).map(|n| n + BigInt::one()),
                _ => None,
            };
            if let Some(bound) = bound {
                least = Some(match least {
                    Some(sofar) if sofar < bound => sofar,
                    _ => bound,
                });
            }
        }
        let prefix = format!("{name}: ");
        let mut operands = Vec::new();
        for value in values.drain(..) {
            let value = self.coerce(value, common, &prefix);
            if value.is_error() {
                return Expr::error(span);
            }
            operands.push(value);
        }
        let mut value = Expr { kind: ExprKind::Builtin(builtin, operands), ty: is(common), span };
        if !self.fold(&mut value) {
            return Expr::error(span);
        }
        if builtin == Builtin::Min && matches!(self.types().int(common), Some((_, false))) {
            if let Some(bound) = least.and_then(|n| n.to_u64()) {
                value.ty = is(self.program.types.ranged(common, bound));
            }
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
            [LitSet::Floats(xs)] => LitSet::Floats(dedup(xs.iter().map(|x| Float::computed(x.value.abs())))),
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
        // Where nothing is reached the branches are read as where
        // something is: one that ends gives its value, with no variable
        // asked for one
        if self.state.is_none() {
            self.state = Some(vec![true; self.locals.len()]);
            let value = self.if_branches(branches, else_block, span, layout, inner);
            self.state = None;
            return value;
        }
        // Branches that take every variant of one variable apart are a set
        // as those of an `if` with an `else` are: one of them runs
        let chain = self.variant_chain(branches);
        let valued = else_block.is_some() || chain.is_some();
        let mut out: Vec<(Expr, hir::Block, bool)> = Vec::new();
        let mut after: Option<Vec<bool>> = None;
        let mut unknown = false;
        for branch in branches {
            let arm = self.arm(&branch.cond, branch.at, "if let");
            unknown |= arm.unknown;
            self.state = arm.when_true;
            let mut block = self.value_block(branch.block, valued, layout);
            self.end_arm(arm.binds, &mut block.stmts);
            let completes = self.state.is_some();
            after = Self::join(after, self.state.take());
            self.state = arm.when_false;
            out.push((arm.cond, block, completes));
        }
        self.taken_again(&chain);
        let nothing = || hir::Block { stmts: vec![Stmt::NoVariant], value: None };
        let gives = out.iter().any(|(_, block, completes)| *completes && block.value.as_ref().is_some_and(|v| v.ty != is(TyId::UNIT)));
        let (otherwise, else_completes) = match (else_block, &chain) {
            (Some(else_block), _) => {
                let otherwise = self.value_block(else_block, true, layout);
                let completes = self.state.is_some();
                self.state = Self::join(after, self.state.take());
                (otherwise, completes)
            }
            (None, Some(chain)) if chain.missing.is_empty() => {
                // Nothing is reached where none runs. Of an enum of two
                // variants the last branch is the one left, with no test.
                self.state = after;
                match out.pop() {
                    Some((_, block, completes)) if chain.two => (block, completes),
                    Some(last) => {
                        out.push(last);
                        (nothing(), false)
                    }
                    None => (nothing(), false),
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
                self.state = Self::join(after, self.state.take());
                (nothing(), false)
            }
            (None, _) => {
                // With no else there is no value: the type is ()
                self.state = Self::join(after, self.state.take());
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
                        block.stmts.push(Stmt::Expr(value));
                    }
                    branches.push((cond, block));
                }
                return Expr { kind: ExprKind::If { branches, otherwise: None }, ty: is(TyId::UNIT), span };
            }
        };
        out.push((Expr::error(span), otherwise, else_completes));

        // A branch that reaches its end with no value: the `if` has none,
        // and what the others give is dropped
        // (a value of no type is none: an `if` with no else)
        let unit = out.iter().any(|(_, block, completes)| *completes && block.value.as_ref().is_none_or(|v| v.ty == is(TyId::UNIT)));
        let ty = if unit {
            for (_, block, _) in out.iter_mut() {
                if let Some(value) = block.value.take() {
                    let value = self.dropped(*value);
                    block.stmts.push(Stmt::Expr(value));
                }
            }
            is(TyId::UNIT)
        } else {
            // What follows a way out of a branch is never its value: it is
            // a statement there, which control does not reach
            for (_, block, completes) in out.iter_mut() {
                if !*completes {
                    if let Some(value) = block.value.take() {
                        let value = self.dropped(*value);
                        block.stmts.push(Stmt::Expr(value));
                    }
                }
            }
            // The set: the values of the branches control reaches the end
            // of, and for one that is an `if` the values of its branches
            let mut members: Vec<&mut Expr> = Vec::new();
            for (_, block, completes) in out.iter_mut() {
                if let (true, Some(value)) = (*completes, block.value.as_deref_mut()) {
                    branch_members(value, &mut members);
                }
            }
            if members.iter().any(|m| m.is_error()) {
                return Expr::error(span);
            }
            if members.is_empty() {
                is(TyId::UNIT)
            } else if inner {
                // (the `if` this one is a branch of holds them to a type)
                is(TyId::ERROR)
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
        Expr { kind: ExprKind::If { branches, otherwise: Some(otherwise) }, ty, span }
    }

    /// A branch's value that is no value after all, as a statement. Of an
    /// `if` whose branches were left to the `if` around it, each branch's.
    fn dropped(&mut self, mut value: Expr) -> Expr {
        if !unsettled(&value) {
            return self.defaulted(value, Taken::Nothing);
        }
        if let ExprKind::If { branches, otherwise } = &mut value.kind {
            for block in branches.iter_mut().map(|(_, block)| block).chain(otherwise.iter_mut()) {
                if let Some(member) = block.value.take() {
                    let member = self.dropped(*member);
                    block.stmts.push(Stmt::Expr(member));
                }
            }
        }
        value.ty = is(TyId::UNIT);
        value
    }

    /// A block whose last statement, where it is an expression, is its value.
    /// `wanted`: the value is used; else it is dropped as any statement's.
    fn value_block(&mut self, block: ast::BlockId, wanted: bool, layout: Option<TyId>) -> hir::Block {
        let ast = self.ast;
        let stmts = &ast.block(block).stmts;
        self.deeper(1);
        self.scopes.push(Default::default());
        let tail = match stmts.last().map(|&s| &ast.stmt(s).kind) {
            // (the trap `unreachable` is a statement, and no value)
            Some(ast::StmtKind::Expr(e)) if (wanted || self.leaves_variants(*e)) && !self.is_unreachable(*e) => Some(*e),
            _ => None,
        };
        let body = match tail {
            Some(_) => &stmts[..stmts.len() - 1],
            None => &stmts[..],
        };
        let stmts = self.statements(body);
        // (the value is the expression of a statement, where a `let`
        // written in it would be declared)
        if let (Some(_), Some(&last)) = (tail, ast.block(block).stmts.last()) {
            let span = ast.stmt(last).span;
            self.cx.stmts.push((span.start, span.end, span.start));
        }
        // (a trap in the value of a block is one of its branch alone)
        let trapped = self.trapped;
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
        let mut value = tail.map(|e| Box::new(self.part_with(e, layout)));
        self.branch_if = None;
        if value.as_deref().is_some_and(unsettled) {
            self.branch_ifs.extend(around);
        }
        self.shallower(1);
        let mut stmts = stmts;
        if !wanted {
            // (a value that is not used is a statement after all)
            if let Some(value) = value.take() {
                let value = self.dropped(*value);
                stmts.push(Stmt::Expr(value));
            }
        }
        // (the deferred calls run after the value)
        if value.is_some() {
            self.falls_off(&[]);
        } else {
            self.falls_off(&stmts);
        }
        self.shallower(1);
        self.trapped = trapped;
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

    /// A member of a set as the type the set agreed on. A member that is an
    /// `if` is the values of its branches: each of them takes the type.
    fn joined(&mut self, mut value: Expr, ty: TyId) -> Expr {
        let other = matches!(value.ty, Ty::Is(have) if have != ty && have != TyId::ERROR);
        // (an `if` with a type written on it is one value)
        let plain = value.span.text(self.source).trim_end_matches([')', ' ', '\n']).ends_with('}');
        let ExprKind::If { branches, otherwise: Some(otherwise) } = &mut value.kind else { return self.coerce(value, ty, "") };
        if !other || !plain {
            return self.coerce(value, ty, "");
        }
        let mut refused = false;
        for block in branches.iter_mut().map(|(_, block)| block).chain(std::iter::once(otherwise)) {
            if let Some(member) = block.value.take() {
                let member = self.joined(*member, ty);
                refused |= member.is_error();
                block.value = Some(Box::new(member));
            }
        }
        if refused {
            return Expr::error(value.span);
        }
        value.ty = is(ty);
        value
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
        // A literal among what is no number agrees with none of it
        let types = self.types();
        if members.iter().any(|m| matches!(m.ty, Ty::Lit(_))) && !concrete.iter().all(|&ty| types.is_number(ty)) {
            let shown: Vec<String> = members.iter().map(|m| self.show_ty(&m.ty)).collect();
            let at = members.first().map_or(0, |m| m.span.start);
            self.error(at, format!("branches have different types: {} (cast one explicitly)", listed(shown)));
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
            // (every branch is named, a literal too, where the first is)
            let shown: Vec<String> = members.iter().map(|m| self.show_ty(&m.ty)).collect();
            let at = members.first().map_or(0, |m| m.span.start);
            let numbers = bases.iter().all(|&ty| self.types().is_number(ty));
            let fix = if numbers { "write a cast, as in x as T" } else { "cast one explicitly" };
            self.error(at, format!("branches have different types: {} ({fix})", listed(shown)));
            return None;
        };
        // (each member that does not fit says so)
        let mut refused = false;
        for member in members.iter_mut() {
            let span = member.span;
            let value = std::mem::replace(&mut **member, Expr::error(span));
            let value = self.joined(value, agreed);
            refused |= value.is_error();
            **member = value;
        }
        if refused {
            return None;
        }
        Some(is(agreed))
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
    if let ExprKind::If { branches, otherwise } = &mut value.kind {
        for block in branches.iter_mut().map(|(_, block)| block).chain(otherwise.iter_mut()) {
            if let Some(member) = block.value.as_deref_mut() {
                branch_members(member, out);
            }
        }
    }
}

/// The type its set agreed on, for each `if` that was left to the set.
fn settle_branches(value: &mut Expr, ty: &Ty) {
    if !unsettled(value) {
        return;
    }
    value.ty = ty.clone();
    if let ExprKind::If { branches, otherwise } = &mut value.kind {
        for block in branches.iter_mut().map(|(_, block)| block).chain(otherwise.iter_mut()) {
            if let Some(member) = block.value.as_deref_mut() {
                settle_branches(member, ty);
            }
        }
    }
}

/// Where an expression starts inside the parentheses around the whole of
/// it: `((a + b))` starts at `a`, and `(a) + b` where it is written.
pub(super) fn ungrouped(source: &str, span: Span) -> u32 {
    ungrouped_span(source, span).start
}

/// An expression inside the parentheses around the whole of it.
pub(super) fn ungrouped_span(source: &str, span: Span) -> Span {
    let bytes = source.as_bytes();
    let (mut start, mut end) = (span.start as usize, (span.end as usize).min(bytes.len()));
    loop {
        if end <= start || bytes[start] != b'(' || bytes[end - 1] != b')' {
            return Span::new(start as u32, end as u32);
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
            return Span::new(start as u32, end as u32);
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

/// Whether an expression is literals and operations on them alone: nothing
/// in it runs.
fn literals_alone(value: &Expr) -> bool {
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
        ExprKind::Error | ExprKind::AtFloat | ExprKind::Local(_) | ExprKind::Global(_) | ExprKind::Not(_) | ExprKind::Convert(..) => false,
        ExprKind::Compare(..) | ExprKind::And(..) | ExprKind::Or(..) | ExprKind::Call(..) | ExprKind::If { .. } => false,
    }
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
        ExprKind::If { branches, otherwise } => {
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
        ExprKind::Error | ExprKind::AtFloat | ExprKind::Const(_) | ExprKind::Local(_) | ExprKind::Global(_) => {}
        ExprKind::Convert(..) | ExprKind::Call(..) | ExprKind::Builtin(..) => {}
    }
}

/// The first literal of an expression that an `i32` cannot hold and an
/// `i64` can, where it is, and whether it is a part of the value (not an
/// operand it is computed from).
pub(super) fn large_leaf(types: &Types, value: &Expr, part: bool) -> Option<(BigInt, u32, bool)> {
    if !matches!(value.ty, Ty::Lit(_)) {
        return None;
    }
    match &value.kind {
        ExprKind::Const(Const::Int(n)) => {
            (!consts::int_fits(types, n, TyId::I32) && consts::int_fits(types, n, TyId::I64)).then(|| (n.clone(), value.span.start, part))
        }
        ExprKind::Neg(a) | ExprKind::Complement(a) => large_leaf(types, a, false),
        ExprKind::Binary(_, a, b) | ExprKind::ShrExact(a, b) => large_leaf(types, a, false).or_else(|| large_leaf(types, b, false)),
        ExprKind::If { branches, otherwise } => branches
            .iter()
            .map(|(_, block)| block)
            .chain(otherwise.iter())
            .find_map(|block| block.value.as_ref().and_then(|v| large_leaf(types, v, part))),
        // (a literal that runs first is the number after it)
        ExprKind::After(_, second) => large_leaf(types, second, part),
        ExprKind::Part { .. } | ExprKind::Tuple { .. } | ExprKind::Repeat(..) | ExprKind::Size(_) | ExprKind::Known { .. } => None,
        ExprKind::Error | ExprKind::AtFloat | ExprKind::Const(_) | ExprKind::Local(_) | ExprKind::Global(_) | ExprKind::Not(_) => None,
        ExprKind::Compare(..) | ExprKind::And(..) | ExprKind::Or(..) | ExprKind::Convert(..) => None,
        // (a builtin of literals is a literal: the one to give a type is
        // among what it is computed from)
        ExprKind::Builtin(_, args) => args.iter().find_map(|arg| large_leaf(types, arg, false)),
        ExprKind::Call(..) => None,
        ExprKind::Variant { .. } | ExprKind::Tag(_) | ExprKind::Payload { .. } | ExprKind::Held { .. } => None,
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
fn cast_named(written: &str, how: &str, to: &str) -> String {
    if written.is_empty() {
        format!("'{how} {to}'")
    } else {
        format!("{written} {how} {to}")
    }
}

/// `written`: the operand's text, or the empty text where it is not shown.
/// A fix is then said in words, and an example stands for it with `x`.
pub fn cast_rule(types: &Types, from: TyId, to: TyId, how: ast::Conversion, written: &str) -> Result<Option<Conversion>, String> {
    let (shown_from, shown_to, a_from) = (types.show(from), types.show(to), types.show_a(from));
    let x = if written.is_empty() { "x" } else { written };
    let what = |how: &str| cast_named(written, how, &shown_to);
    let fix = if written.is_empty() { "write 'to' instead of 'as'".to_string() } else { format!("write {written} to {shown_to}") };
    let (from_int, to_int) = (types.int(from), types.int(to));
    let (from_float, to_float) = (types.is_float(from), types.is_float(to));
    let from_bool = types.is_bool(from);
    match how {
        ast::Conversion::As => {
            if from == to || types.widens(from, to) {
                Ok(Some(Conversion::Widen))
            } else if types.is_bool(to) {
                let zero = if from_float { "0.0" } else { "0" };
                Err(format!("cannot cast {shown_from} to bool: compare it instead ({} != {zero})", as_operand(x)))
            } else if (from_int.is_some() || from_bool) && to_float || from_float && to_int.is_some() {
                Err(format!("{} on {a_from} changes the kind of number: {fix}", what("as")))
            } else if from_float && to_float {
                Err(format!("{} on {a_from} rounds to {shown_to}: {fix}", what("as")))
            } else {
                let from_bits = from_int.map_or(32, |(bits, _)| bits);
                let (to_bits, _) = to_int.unwrap();
                if from_bits > 32 && to_bits <= 32 {
                    Err(format!("{} on {a_from} drops its high 32 bits: {fix}", what("as")))
                } else {
                    Ok(Some(Conversion::Convert))
                }
            }
        }
        ast::Conversion::To => {
            if types.is_bool(to) {
                Err(format!("the target of 'to' must be a number or pointer type, got {shown_to}"))
            } else if from == to || types.widens(from, to) {
                Ok(Some(Conversion::Widen))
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
                _ => Err(format!(
                    "cannot cast {shown_from} to {shown_to} with asbits: asbits needs a float and an integer of the same width"
                )),
            }
        }
        ast::Conversion::Within => match (from_float, to_int) {
            (true, Some((bits, _))) if bits >= 32 => Ok(Some(Conversion::Within)),
            (true, Some((_, signed))) => {
                let (least, most) = types.int_range(to).unwrap();
                let clamp = if signed {
                    format!("saturate to 32 bits, then to {shown_to}'s range, max(min({x} within i32, {most}), {least}) as {shown_to}")
                } else {
                    format!("saturate to 32 bits, then to {shown_to}'s range, min({x} within u32, {most}) as {shown_to}")
                };
                Err(format!("{} on {a_from} has no wasm instruction: {clamp}", what("within")))
            }
            _ => Ok(None),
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
fn wrap(value: &BigInt, bits: u16, signed: bool) -> BigInt {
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
