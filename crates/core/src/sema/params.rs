//! Type parameters in the body of a generic (reference 8.3), where the body
//! is checked once for every type it may be given. A value of one has the
//! operators of its class, and meets values of the one parameter and
//! constants alone. What only a type decides, whether a constant is a value
//! of it or a cast is one, is asked for each number type of the class, by
//! the rule that type has.

use super::amount::Step;
use super::check::Checker;
use super::consts::{Const, LitSet};
use super::expr::{as_floats, cast_rule, Taken};
use super::hir::{Builtin, Conversion, Expr, ExprKind, Ty};
use super::types::{Class, TyId, TyKind};
use super::values::type_names;
use crate::span::Span;
use crate::syntax::ast::{self, BinOp, ExprId, UnOp};

fn is(ty: TyId) -> Ty {
    Ty::Is(ty)
}

/// What an operation asks of a type parameter: a class, or either of the two
/// that compute.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Needs {
    Class(Class),
    Number,
}

impl Needs {
    fn of(op: BinOp) -> Needs {
        match op {
            BinOp::Eq | BinOp::Ne => Needs::Class(Class::Eq),
            _ if op.is_comparison() => Needs::Class(Class::Ord),
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => Needs::Number,
            _ => Needs::Class(Class::Int),
        }
    }

    fn met(self, class: Option<Class>) -> bool {
        match self {
            Needs::Class(needed) => class.is_some_and(|class| class.includes(needed)),
            Needs::Number => matches!(class, Some(Class::Int | Class::Float)),
        }
    }
}

/// How a type parameter that lacks a class that computes is declared with one.
fn arithmetic_hint(name: &str) -> String {
    format!("declare comptime {name}: int or comptime {name}: float")
}

/// What a type parameter is told where it lacks what an operation needs.
/// `what`: the operation, as `'+'` or `popcnt`.
fn class_needed(what: &str, name: &str, class: Option<Class>, needed: Needs) -> String {
    let own = class.map_or(String::new(), |class| format!(", and {name} is {}", class.name()));
    let Needs::Class(needed) = needed else {
        return format!("{what} needs {name} to be int or float{own}: {}", arithmetic_hint(name));
    };
    let fix = match class.map_or(Some(needed), |class| class.both(needed)) {
        Some(both) => format!("declare comptime {name}: {}", both.name()),
        None => format!("no type is both {} and {}", class.map_or("", Class::name), needed.name()),
    };
    format!("{what} needs {name} to be {}{own}: {fix}", needed.name())
}

fn is_shift(op: BinOp) -> bool {
    matches!(op, BinOp::Shl | BinOp::Shr | BinOp::Rotl | BinOp::Rotr)
}

impl<'a> Checker<'a> {
    /// The type parameter that a value is of, where it is of one: its name
    /// and its class.
    pub(super) fn param_of(&self, ty: &Ty) -> Option<(String, Option<Class>)> {
        let Ty::Is(ty) = ty else { return None };
        self.types().param(*ty).map(|(name, class)| (name.to_string(), class))
    }

    /// Why a constant is no value of a type parameter, which it is where it
    /// is one of each type the parameter may be, and where to say it.
    pub(super) fn constant_of_param(&self, value: &Expr, set: &LitSet, want: TyId, taken: Taken) -> Option<(u32, String)> {
        let (name, class) = self.types().param(want)?;
        let at = self.met_at(value.span);
        let written = value.span.text(self.source);
        let literal = matches!(value.kind, ExprKind::Const(_)) && self.written_literal_at(value.span);
        let number = |text: &str| {
            let digits = text.strip_prefix('-').unwrap_or(text);
            digits.starts_with(|c: char| c.is_ascii_digit()) && digits.chars().all(|c| c.is_alphanumeric() || "_.+-".contains(c))
        };
        let inner = written.trim_matches(|c: char| c == '(' || c == ')' || c.is_whitespace());
        let shown = if literal && number(inner) { inner.to_string() } else { set.show_written() };
        let Some(numbers) = class.and_then(Class::numbers) else {
            let needed = if set.is_int() { Class::Int } else { Class::Float };
            let of = class.map_or(String::new(), |class| format!(": {}", class.name()));
            let fits = needed.numbers().is_some_and(|all| all.iter().all(|&ty| self.in_range(set, ty)));
            let hint = if fits { format!(": declare comptime {name}: {}", needed.name()) } else { String::new() };
            return Some((at, format!("{shown} is not a value of the type parameter {name}{of}, which may be no number{hint}")));
        };
        let held = matches!(set, LitSet::Ints(values) if numbers.iter().all(|&ty| super::expr::floats_hold(self.types(), values, ty)));
        if let (true, Some(Class::Float)) = (held, class) {
            return Some((at, format!("integer literal at the type parameter {name}: {}", as_floats(value))));
        }
        if let Some(&outside) = numbers.iter().find(|&&ty| !self.in_range(set, ty)) {
            let class = class.map_or("", Class::name);
            return Some((at, format!("{shown} is not a value of every type {name}: {class} may be, such as {}", self.show(outside))));
        }
        // (what is computed is each float type's exactly)
        let inexact = numbers.iter().find_map(|&ty| self.literal_problem(value, set, ty, taken))?;
        Some((inexact.0, format!("cannot assign {} to {name}: not exactly representable", set.show())))
    }

    /// Whether each constant of a set is a value of every type that a type
    /// parameter may be.
    pub(super) fn of_param(&self, set: &LitSet, param: TyId) -> bool {
        let numbers = self.types().param(param).and_then(|(_, class)| class.and_then(Class::numbers));
        let kind = |ty: TyId| set.is_int() == self.types().is_int(ty);
        numbers.is_some_and(|all| all.iter().all(|&ty| kind(ty) && self.in_range(set, ty)))
    }

    /// Whether each constant of a set is of the kind of a number type and in
    /// what it holds.
    fn in_range(&self, set: &LitSet, ty: TyId) -> bool {
        let types = self.types();
        match set {
            LitSet::Ints(values) => values.iter().all(|value| super::consts::int_fits(types, value, ty)),
            LitSet::Floats(values) => types.is_float(ty) && values.iter().all(|f| ty != TyId::F32 || f.to_f32().is_finite()),
        }
    }

    /// `-x` and `~x` of a type parameter's value.
    pub(super) fn param_unary(&mut self, op: UnOp, a: Expr, span: Span) -> Expr {
        let Some((name, class)) = self.param_of(&a.ty) else { return Expr::error(span) };
        let (text, needed) = if op == UnOp::Neg { ("'-'", Needs::Number) } else { ("'~'", Needs::Class(Class::Int)) };
        if !needed.met(class) {
            self.error(span.start, class_needed(text, &name, class, needed));
            return Expr::error(span);
        }
        let ty = a.ty.clone();
        let kind = if op == UnOp::Neg { ExprKind::Neg(Box::new(a)) } else { ExprKind::Complement(Box::new(a)) };
        self.folded(Expr { kind, ty, span })
    }

    /// What is computed, as its number where that is known: of constants of
    /// a type parameter it is, as a constant does not wrap.
    fn folded(&mut self, mut value: Expr) -> Expr {
        if self.fold(&mut value) {
            value
        } else {
            Expr::error(value.span)
        }
    }

    /// An operator with a type parameter's value on a side, or on both.
    pub(super) fn param_binary(&mut self, op: BinOp, a: Expr, b: Expr, span: Span) -> Expr {
        let text = op.text();
        if is_shift(op) && self.param_of(&a.ty).is_none() {
            return self.shift_by_param(op, a, b, span);
        }
        let on_left = self.param_of(&a.ty).is_some();
        let (param, other) = if on_left { (&a, &b) } else { (&b, &a) };
        let Some((name, class)) = self.param_of(&param.ty) else { return Expr::error(span) };
        let ty = param.ty();
        let needed = Needs::of(op);
        let comparison = op.is_comparison();
        let result = if comparison { is(TyId::BOOL) } else { is(ty) };
        let refused = Expr { kind: ExprKind::Error, ty: if comparison { is(TyId::BOOL) } else { is(TyId::ERROR) }, span };
        let other_param = self.param_of(&other.ty);
        let literal = match &other.ty {
            Ty::Lit(set) => Some(set.clone()),
            Ty::Is(_) => None,
        };
        // What the class gives first: x + n is no `+` of a T that may be no
        // number
        let one = other_param.is_some() || literal.is_some();
        if !needed.met(class) && one {
            self.error(span.start, class_needed(&format!("'{text}'"), &name, class, needed));
            return refused;
        }
        if is_shift(op) {
            let count = match &other.ty {
                Ty::Lit(set) if !set.is_int() => {
                    let (at, shown) = (other.span.start, set.show());
                    self.error(at, format!("shift count must be an integer, not {shown}"));
                    return refused;
                }
                Ty::Lit(_) => true,
                Ty::Is(count) => self.types().is_whole(*count),
            };
            if count {
                if !needed.met(class) {
                    self.error(span.start, class_needed(&format!("'{text}'"), &name, class, needed));
                    return refused;
                }
                let at = b.span.start;
                return if self.param_count_problem(&b, &name, at, span.start) {
                    refused
                } else {
                    let b = self.defaulted(b, Taken::Nothing);
                    self.folded(Expr { kind: ExprKind::Binary(op, Box::new(a), Box::new(b)), ty: result, span })
                };
            }
        }
        if other_param.is_some() {
            if !self.types().same(ty, other.ty()) {
                let (left, right) = (self.show_ty(&a.ty), self.show_ty(&b.ty));
                self.error(span.start, format!("mismatched operands for '{text}': {left} and {right}"));
                return refused;
            }
        } else if let Some(set) = literal {
            // (said where the operand is written, parentheses and all)
            let around = std::mem::replace(&mut self.part_of_literal, true);
            let problem = self.constant_of_param(other, &set, ty, Taken::Nothing);
            self.part_of_literal = around;
            if let Some((at, message)) = problem {
                self.error(at, message);
                return refused;
            }
            // (a float that an f32 rounds to zero is a zero for some T)
            let narrowest = if class == Some(Class::Float) { TyId::F32 } else { ty };
            if on_left && matches!(op, BinOp::Div | BinOp::Rem) && self.zero_divisor(text, None, other, Some(narrowest)) {
                return refused;
            }
            let (mut a, mut b) = (a, b);
            let literal = if on_left { &mut b } else { &mut a };
            if !self.settle(literal, ty) {
                return refused;
            }
            return self.param_computed(op, a, b, result, span);
        } else {
            let (left, right) = (self.show_ty(&a.ty), self.show_ty(&b.ty));
            let hint = if needed.met(class) { self.untyped_let(other, ty) } else { None }
                .unwrap_or_else(|| format!("a value of the type parameter {name} meets one of {name} or a constant"));
            self.error(span.start, format!("'{text}' cannot be applied to {left} and {right}: {hint}"));
            return refused;
        }
        self.param_computed(op, a, b, result, span)
    }

    fn param_computed(&mut self, op: BinOp, a: Expr, b: Expr, ty: Ty, span: Span) -> Expr {
        self.divided_by(op, &b);
        let (a, b) = (Box::new(a), Box::new(b));
        let kind = if op.is_comparison() { ExprKind::Compare(op, a, b) } else { ExprKind::Binary(op, a, b) };
        self.folded(Expr { kind, ty, span })
    }

    /// A shift by a count of a type parameter has the type of what it shifts,
    /// as any shift does.
    fn shift_by_param(&mut self, op: BinOp, a: Expr, b: Expr, span: Span) -> Expr {
        let text = op.text();
        let Some((name, class)) = self.param_of(&b.ty) else { return Expr::error(span) };
        let a = self.defaulted(a, Taken::Any);
        if a.is_error() {
            return Expr::unknown(&[a], span);
        }
        let needed = Needs::Class(Class::Int);
        if !needed.met(class) {
            self.error(span.start, class_needed(&format!("'{text}'"), &name, class, needed));
            return Expr::error(span);
        }
        if !self.types().is_int(a.ty()) {
            let (left, right) = (self.show_ty(&a.ty), self.show_ty(&b.ty));
            self.error(span.start, format!("'{text}' cannot be applied to {left} and {right}: only an integer is shifted"));
            return Expr::error(span);
        }
        let ty = self.program.types.base(a.ty());
        if self.count_problem(&b, Some(ty), span.start) {
            return Expr::error(span);
        }
        self.folded(Expr { kind: ExprKind::Binary(op, Box::new(a), Box::new(b)), ty: is(ty), span })
    }

    /// Whether the count of a compound shift is of a type parameter that may
    /// be no integer, which is said.
    pub(super) fn count_of_param(&mut self, op: BinOp, count: &Expr) -> bool {
        let Some((name, class)) = self.param_of(&count.ty) else { return false };
        let needed = Needs::Class(Class::Int);
        let lacks = !needed.met(class);
        if lacks {
            self.error(count.span.start, class_needed(&format!("'{}='", op.text()), &name, class, needed));
        }
        lacks
    }

    /// A count known here is at least 0, and below the width of every type
    /// that a value of a type parameter may be of. Says so: at the count, or
    /// at the shift where it is negative.
    fn param_count_problem(&mut self, count: &Expr, name: &str, at: u32, shift: u32) -> bool {
        // (the class has the integers of 8 bits to 64)
        let Some((is, negative)) = self.count_outside(count, Some(8), Some(64)) else { return false };
        if negative {
            self.error(shift, format!("shift count {is} is negative"));
        } else if count.known().is_some_and(|(count, _)| count.is_open()) {
            self.error(at, format!("shift count {is} is not below the width of any type {name}: int may be, 64 bits at most"));
        } else {
            self.error(at, format!("shift count {is} is not below the width of every type {name}: int may be, which is 8 bits at least"));
        }
        true
    }

    /// `x op= e` of a variable of a type parameter: what its operator takes.
    pub(super) fn param_compound(&mut self, op: BinOp, target: Expr, ty: TyId, value: ExprId, span: Span) -> Expr {
        let text = format!("{}=", op.text());
        let Some((name, class)) = self.param_of(&is(ty)) else { return Expr::error(span) };
        let needed = Needs::of(op);
        if !needed.met(class) {
            self.error(span.start, class_needed(&format!("'{text}'"), &name, class, needed));
            self.infer(value);
            return Expr::error(span);
        }
        if let Some(at) = self.written_none(value) {
            return self.none_to(at, span, ty, "");
        }
        let value = self.infer(value);
        if value.is_error() {
            return Expr::unknown(&[value], span);
        }
        if is_shift(op) {
            let count = match &value.ty {
                Ty::Lit(set) => set.is_int(),
                Ty::Is(count) => self.types().is_whole(*count),
            };
            if !count {
                let (left, right) = (self.show(ty), self.show_ty(&value.ty));
                self.error(
                    span.start,
                    format!("'{text}' cannot be applied to {left} and {right}: a value of the type parameter {name} meets one of {name} or a constant"),
                );
                return Expr::error(span);
            }
            if self.param_count_problem(&value, &name, value.span.start, span.start) {
                return Expr::error(span);
            }
            let value = self.defaulted(value, Taken::Nothing);
            return self.param_computed(op, target, value, is(ty), span);
        }
        let written = value.clone();
        let value = self.coerce(value, ty, "");
        let narrowest = if class == Some(Class::Float) { TyId::F32 } else { ty };
        let divides = matches!(op, BinOp::Div | BinOp::Rem);
        if value.is_error() || (divides && self.zero_divisor(op.text(), None, &written, Some(narrowest))) {
            return Expr::error(span);
        }
        self.param_computed(op, target, value, is(ty), span)
    }

    /// A builtin with a type parameter's value among its operands: accepted
    /// where the parameter's class is what the builtin computes with.
    pub(super) fn param_builtin(&mut self, builtin: Builtin, values: Vec<Expr>, span: Span) -> Expr {
        let name = builtin.name();
        let (needed, wanted) = match builtin {
            Builtin::Abs | Builtin::Min | Builtin::Max => (Needs::Number, "a numeric type"),
            Builtin::Clz | Builtin::Ctz | Builtin::Popcnt | Builtin::MulHi => (Needs::Class(Class::Int), "an integer type"),
            Builtin::Sqrt | Builtin::Ceil | Builtin::Floor | Builtin::Trunc | Builtin::Nearest | Builtin::Copysign => {
                (Needs::Class(Class::Float), "a float type")
            }
            Builtin::Cstr | Builtin::CstrLen | Builtin::View => {
                let value = values.into_iter().next().unwrap_or(Expr::error(span));
                return self.scanned(builtin, value, span);
            }
        };
        for value in &values {
            let types = self.types();
            let accepted = match &value.ty {
                Ty::Lit(set) => set.is_int() || needed != Needs::Class(Class::Int),
                Ty::Is(ty) => match types.param(*ty) {
                    Some((_, class)) => needed.met(class),
                    None => match needed {
                        Needs::Number => types.is_number(*ty),
                        Needs::Class(Class::Int) => types.is_int(*ty),
                        Needs::Class(_) => types.is_float(*ty),
                    },
                },
            };
            if accepted {
                continue;
            }
            let message = match self.param_of(&value.ty) {
                Some((param, class)) => class_needed(name, &param, class, needed),
                None => {
                    let shown = self.show_ty(&value.ty);
                    let cast = matches!((needed, &value.ty), (Needs::Class(Class::Float), Ty::Is(ty)) if self.types().is_int(*ty));
                    format!("{name} requires {wanted}, got {shown}{}", if cast { ": write a cast" } else { "" })
                }
            };
            self.error(value.span.start, message);
            return Expr::error(span);
        }
        // The operands are of the one parameter, or constants
        let concrete: Vec<TyId> = values
            .iter()
            .filter_map(|value| match value.ty {
                Ty::Is(ty) => Some(ty),
                Ty::Lit(_) => None,
            })
            .collect();
        let common = if builtin == Builtin::MulHi { TyId::U64 } else { concrete[0] };
        if builtin != Builtin::MulHi && concrete.iter().any(|&ty| !self.types().same(ty, common)) {
            let shown = type_names(concrete.iter().map(|&ty| self.show(ty)).collect());
            self.error(span.start, format!("{name}: mismatched operands: {shown} (cast one side explicitly)"));
            return Expr::error(span);
        }
        let prefix = format!("{name}: ");
        let mut operands = Vec::new();
        for value in values {
            let value = self.coerce(value, common, &prefix);
            if value.is_error() {
                return Expr::unknown(&[value], span);
            }
            operands.push(value);
        }
        let result = if matches!(builtin, Builtin::Clz | Builtin::Ctz | Builtin::Popcnt) { TyId::U8 } else { common };
        self.folded(Expr { kind: ExprKind::Builtin(builtin, operands), ty: is(result), span })
    }

    /// A cast from or to a type parameter: one keyword that works for every
    /// type of its class (reference 8.3).
    pub(super) fn param_cast(&mut self, value: Expr, how: ast::Conversion, to: TyId, span: Span) -> Expr {
        let from = value.ty();
        let types = self.types();
        let class = |ty: TyId| types.param(ty).map(|(_, class)| class.and_then(Class::numbers));
        let (of_from, of_to) = (class(from), class(to));
        let plain = matches!(how, ast::Conversion::As | ast::Conversion::To);
        let shown_as = self.cast_as.unwrap_or(to);
        let cannot = format!("cannot cast {} to {}", self.show(from), self.show(shown_as));
        let numbered = |ty: TyId, numbers: &Option<Option<&'static [TyId]>>| match numbers {
            Some(numbers) => numbers.is_some(),
            None => types.is_number(ty),
        };
        let (from_number, to_number) = (numbered(from, &of_from), numbered(to, &of_to));
        let text = value.span.text(self.source);
        let written = if text.len() <= 40 && !text.contains('\n') { text } else { "" };
        // (an address that may be none is one here: it says so of each number)
        let word = |ty: TyId| types.is_word(types.there(ty));
        let refused = if how == ast::Conversion::To && !to_number && !types.is_address(types.there(to)) {
            Some(format!("the target of 'to' must be a number or pointer type, got {}", self.show(shown_as)))
        } else if plain && types.same(from, to) {
            None
        } else if from_number && of_from.is_some() && types.is_bool(to) {
            let zero = if types.in_class(from, Class::Float) { "0.0" } else { "0" };
            let x = if written.is_empty() { "x" } else { written };
            Some(format!("{cannot}: compare it instead ({} != {zero})", super::expr::as_operand(x)))
        } else if (from_number || types.is_bool(from) || word(from)) && (to_number || word(to)) {
            let each = |ty: TyId, numbers: Option<Option<&'static [TyId]>>| numbers.flatten().map_or(vec![ty], <[TyId]>::to_vec);
            let mut problem = None;
            'types: for a in each(from, of_from) {
                for b in each(to, of_to) {
                    let why = match (types.present(a), types.present(b)) {
                        (None, Some(there)) if !types.is_address(a) => {
                            let x = if written.is_empty() { "x" } else { written };
                            let made = if types.is_int(a) {
                                format!(", and an address is made a plain pointer, {x} to {}", self.show(there))
                            } else {
                                String::new()
                            };
                            format!("none is written none{made}")
                        }
                        (Some(_), _) => "it may be none — resolve it with 'if let' or '??' first".to_string(),
                        // (what a number is saturated to is one type's)
                        _ => match cast_rule(types, a, b, if how == ast::Conversion::Within { b } else { shown_as }, how, written) {
                            Ok(_) => continue,
                            Err(refused) => refused.why,
                        },
                    };
                    let (param, picked) = if of_from.is_some() { (from, a) } else { (to, b) };
                    problem = Some(format!("{cannot} where {} is {}: {why}", self.show(param), self.show(picked)));
                    break 'types;
                }
            }
            problem
        } else {
            let (param, numbers) = if of_from.is_some() { (from, of_from) } else { (to, of_to) };
            let hint = match numbers.flatten() {
                None => format!(": {}", arithmetic_hint(&self.show(param))),
                Some(_) => String::new(),
            };
            Some(format!("{cannot}: a type parameter casts to and from a number where it is int or float{hint}"))
        };
        if let Some(message) = refused {
            self.error(span.start, message);
            return Expr::error(span);
        }
        // A number is known where it is the same for every type it is cast
        // from and to. Else it is another in each instance
        let known = self.constant_value(&value).filter(|number| !matches!(number, Const::Bool(_)));
        let other = known.clone().filter(|_| self.types().in_class(to, Class::Int) || self.types().in_class(to, Class::Float));
        let each = |ty: TyId, numbers: Option<Option<&'static [TyId]>>| numbers.flatten().map_or(vec![ty], <[TyId]>::to_vec);
        let number = known.and_then(|number| {
            let pairs = each(from, of_from).into_iter().flat_map(|a| each(to, of_to).into_iter().map(move |b| (a, b)));
            let mut all = pairs.map(|(a, b)| {
                let conversion = cast_rule(self.types(), a, b, b, how, "").ok().flatten()?;
                self.convert_const(conversion, &number, a, b)
            });
            let first = all.next()??;
            all.all(|other| other.as_ref() == Some(&first)).then_some(first)
        });
        let number = number.or_else(|| {
            let step = Step::Cast(Conversion::Convert, self.types().plain(to));
            match other? {
                number @ Const::Open(_) => Some(Const::stepped(step, &number, None)),
                number => self.in_param(step, &number),
            }
        });
        match number {
            Some(number) => Expr { kind: ExprKind::Const(number), ty: is(to), span },
            // (a float `to` an integer may trap, in the instances that are)
            _ => {
                let float = |ty: TyId| self.types().is_float(ty) || self.types().in_class(ty, Class::Float);
                let whole = how == ast::Conversion::To && float(from) && !float(to);
                let conversion = if whole { Conversion::Whole } else { Conversion::Convert };
                Expr { kind: ExprKind::Convert(conversion, Box::new(value)), ty: is(to), span }
            }
        }
    }

    /// A type parameter that a type holds in memory and that is of no class:
    /// it may be a function, which has no size there. Says what to declare.
    pub(super) fn may_be_function(&self, held: TyId) -> Option<String> {
        let types = self.types();
        let mut todo = vec![held];
        while let Some(ty) = todo.pop() {
            match types.kind(ty) {
                TyKind::Param { name, class: None, .. } => {
                    return Some(format!(
                        "{name} may be a function, which has no size in memory: give it a class, as in comptime {name}: eq"
                    ));
                }
                TyKind::Tuple(fields) => todo.extend(fields.iter().rev().map(|field| field.ty)),
                TyKind::Array { elem, .. } => todo.push(*elem),
                _ => {}
            }
        }
        None
    }

    /// Why a type is no argument for a type parameter of a class.
    pub(super) fn class_problem(&self, callee: &str, param: &str, needed: Class, ty: TyId) -> Option<String> {
        if self.types().in_class(ty, needed) {
            return None;
        }
        let (shown, needs) = (self.show(ty), needed.name());
        let fix = match self.types().param(ty) {
            None => String::new(),
            Some((name, class)) => match class.map_or(Some(needed), |class| class.both(needed)) {
                Some(both) => format!(": declare comptime {name}: {}", both.name()),
                None => format!(": no type is both {} and {needs}", class.map_or("", Class::name)),
            },
        };
        Some(format!("'{callee}' needs {param}: {needs}, and {shown} is not {needs}{fix}"))
    }
}
