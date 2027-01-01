//! Comptime number parameters (reference 8.7), `comptime n: u32`: the order
//! in which they are found, the constant that is given for one, and what its
//! name is.
//!
//! In an instance the name is the number, a constant of the type that the
//! parameter declares: `8:u32`. In the check of the declaration it is an
//! amount (`amount`), as each instance has another. The type may name other
//! comptime parameters, `comptime i: u32#n`, so it is found once they are.

use super::amount::Side;
use super::applied::Used;
use super::check::{Checker, Symbol};
use super::consts::Const;
use super::count::Count;
use super::generics::{shortened, Given, GivenName, SHOWN_TYPE};
use super::hir::{Expr, ExprKind, Ty};
use super::modules::{Called, Wrong};
use super::types::TyId;
use crate::diag::Severity;
use crate::span::Span;
use crate::syntax::ast::{self, BinOp, ExprId, ParamKind, TypeKind};
use std::collections::HashSet;
use std::rc::Rc;

/// An argument for a number parameter, for what is said of it.
pub(super) struct ForNumber<'n> {
    /// The generic, and the parameter
    pub callee: &'n str,
    pub param: &'n str,
    /// `argument 1`
    pub place: &'n str,
    /// What stands before what is said of any argument: `argument 1: `
    pub prefix: &'n str,
    /// Whether the generic is a type
    pub of_type: bool,
}

/// A number that is being read, which has to be a constant.
#[derive(Clone)]
pub struct NumberAt {
    /// Where it is written: what is wrong with all of it is said there
    pub at: u32,
    /// What it is: `array length`
    pub what: Rc<str>,
    /// Whether it is a number of a type
    pub of_type: bool,
}

/// The names that more than one of these parameters has, the type parameters
/// left out: each is looked at once.
pub(super) fn named_twice(params: &[ast::Param]) -> HashSet<&str> {
    let (mut met, mut twice) = (HashSet::new(), HashSet::new());
    for param in params {
        if let ParamKind::Value { name: Some(name), .. } = &param.kind {
            if !met.insert(name.text.as_str()) {
                twice.insert(name.text.as_str());
            }
        }
    }
    twice
}

/// The name of a parameter.
pub(super) fn param_name(param: &ast::Param) -> &str {
    match &param.kind {
        ParamKind::Type { name, .. } | ParamKind::Value { name: Some(name), .. } => &name.text,
        ParamKind::Value { name: None, .. } => "",
    }
}

impl<'a> Checker<'a> {
    /// The comptime ones among some parameters, in an order in which the type
    /// of each names only ones before it: `comptime i: u32#n` has its type
    /// once `n` is known. One whose type needs its own number is not among
    /// them.
    pub(super) fn in_type_order(&self, params: &'a [ast::Param]) -> Vec<usize> {
        let named = self.named_by_params(params);
        // (how many each still waits for, and which wait for each)
        let mut waits: Vec<usize> = named.iter().map(Vec::len).collect();
        let mut waited = vec![Vec::new(); params.len()];
        for (i, named) in named.iter().enumerate().filter(|&(i, _)| params[i].comptime) {
            named.iter().for_each(|&of| waited[of].push(i));
        }
        let mut next: Vec<usize> = (0..params.len()).filter(|&i| params[i].comptime && waits[i] == 0).collect();
        let mut order = Vec::with_capacity(params.len());
        while !next.is_empty() {
            let known = std::mem::take(&mut next);
            for &of in &known {
                for &i in &waited[of] {
                    waits[i] -= 1;
                    if waits[i] == 0 {
                        next.push(i);
                    }
                }
            }
            next.sort_unstable();
            order.extend(known);
        }
        order
    }

    /// What is wrong with a number parameter as it is declared. `twice`: the
    /// names that more than one of the parameters has (`named_twice`).
    /// `ordered`: its type does without its own number.
    pub(super) fn number_param_problem(&self, param: &ast::Param, twice: &HashSet<&str>, ordered: bool) -> Option<String> {
        let ParamKind::Value { name: Some(name), ty } = &param.kind else { return None };
        if name.text.starts_with(|c: char| c.is_ascii_uppercase()) {
            return Some(self.lower_case("value", name, *ty));
        }
        if twice.contains(name.text.as_str()) {
            return Some(format!("parameter '{}' is declared twice", name.text));
        }
        if matches!(self.module_symbol(name), Some(Symbol::Def(_))) {
            return Some(format!("comptime parameter '{}' has the name of a def declared in this module", name.text));
        }
        (!ordered).then(|| format!("the type of comptime parameter '{}' needs its own number", name.text))
    }

    /// A comptime parameter that is no type has a capital letter.
    pub(super) fn lower_case(&self, what: &str, name: &ast::Name, ty: ast::TypeId) -> String {
        let mut letters = name.text.chars();
        let lower: String = letters.next().map(|c| c.to_ascii_lowercase()).into_iter().chain(letters).collect();
        let text = self.ast.ty(ty).span.text(self.source);
        format!("a {what} parameter's name starts with a lower-case letter: write 'comptime {lower}: {text}'")
    }

    /// The type that a number parameter declares, with what the others are
    /// given. An error in it names those that it names, and is required from
    /// the use of the generic at `at`: where that is in another module, it is
    /// told that the generic cannot be `made`.
    pub(super) fn number_type(&mut self, callee: &str, made: &str, ty: ast::TypeId, given: Vec<GivenName>, at: u32) -> TyId {
        let named = given.iter().filter(|given| self.type_names(ty, &given.name));
        let shown: Vec<String> = named.map(|named| format!("{} = {}", named.name, self.given_shown(&named.given))).collect();
        let (since, place) = (self.so_far(), self.ast.ty(ty).span.start);
        let around = std::mem::replace(&mut self.given, given.into());
        let of = self.in_file(place, |checker| checker.in_module(None, |checker| checker.resolve_type(ty)));
        self.given = around;
        if shown.is_empty() {
            return of;
        }
        let shown = format!("{callee}({})", shown.join(", "));
        let wrong = self.diagnostics[since.said..].iter().find(|d| d.severity == Severity::Error).map(Wrong::of);
        let wrong = wrong.or_else(|| self.refused_for(since)).filter(|_| !self.is_here(place));
        let mut uses = vec![at];
        uses.extend(self.asked_for(self.instance_checked()));
        for diagnostic in &mut self.diagnostics[since.said..] {
            if diagnostic.severity == Severity::Error && !diagnostic.whole {
                diagnostic.of(&shown);
                diagnostic.required_from.clone_from(&uses);
                diagnostic.whole = true;
            }
        }
        if let Some(wrong) = wrong {
            let (message, place) = self.said_elsewhere(&wrong);
            self.refused_here(since, at, format!("{shown} cannot be {made}: {message} {place}"));
        }
        of
    }

    /// What is given for a comptime parameter, as the name of an instance
    /// shows it.
    pub(super) fn given_shown(&self, given: &Given) -> String {
        match given {
            Given::Type(ty) => shortened(self.show(*ty), SHOWN_TYPE),
            Given::Func(id) => self.funcs[id.0 as usize].name.clone(),
            Given::Number(number, _) => Const::from(number.clone()).text(),
        }
    }

    /// The same in a type that is written with it: a type whole, and a number
    /// with the type it is of.
    pub(super) fn given_written(&self, given: &Given) -> String {
        match given {
            Given::Type(ty) => self.show(*ty),
            Given::Number(Side::Open(_), _) | Given::Func(_) => self.given_shown(given),
            Given::Number(_, ty) => format!("{}:{}", self.given_shown(given), self.show(*ty)),
        }
    }

    /// The number that is written for a number parameter: a constant where it
    /// is written, which the type of the parameter takes as it takes any
    /// argument, and which is held as the type holds it (`~0` for a `u8` is
    /// 255). None where it is refused, which is said.
    pub(super) fn number_written(&mut self, of: ForNumber, written: ExprId, declared: impl FnOnce(&mut Self) -> TyId) -> Option<Given> {
        let (said, span) = (self.diagnostics.len(), self.ast.expr(written).span);
        // (a name that nothing declares says that, also one with a capital)
        let unknown = match &self.ast.expr(self.ungrouped(written)).kind {
            ast::ExprKind::TypeName(name) | ast::ExprKind::Ident(name) => self.names_nothing(name),
            _ => false,
        };
        let value = (!self.reads_as_type(written) || unknown).then(|| {
            let what = format!("{} of '{}'", of.place, of.callee);
            if of.of_type {
                return self.number_of_type(span.start, &what, |checker| checker.infer(written));
            }
            let around = self.number_at.replace(NumberAt { at: span.start, what: what.into(), of_type: false });
            let value = self.infer(written);
            self.number_at = around;
            value
        });
        let not_known = std::mem::take(&mut self.unsaid);
        if value.as_ref().is_some_and(Expr::is_error) && !not_known || self.errors_since(said) {
            return None;
        }
        self.number_read(of, value.filter(|value| !value.is_error()), span, declared)
    }

    /// `number_written`, of an argument that has been read: none where it is
    /// no value.
    pub(super) fn number_read(
        &mut self,
        of: ForNumber,
        value: Option<Expr>,
        span: Span,
        declared: impl FnOnce(&mut Self) -> TyId,
    ) -> Option<Given> {
        if let Some(none) = value.as_ref().filter(|value| value.ty == Ty::Is(TyId::NONE)) {
            self.nones_alone(none);
            return None;
        }
        let ForNumber { callee, param, place, .. } = of;
        let (what, constant) =
            (format!("{place} of '{callee}'"), format!("a compile-time constant: {param} is a comptime value parameter"));
        let unknown = value.as_ref().map(|value| self.no_constant(&what, value, &constant));
        let Some(value) = value.filter(|value| Self::number_of(value).is_some()) else {
            self.error(span.start, unknown.unwrap_or_else(|| format!("{what} must be {constant}")));
            return None;
        };
        let ty = declared(self);
        if ty.is_error() {
            return None;
        }
        let value = self.coerce(value, ty, of.prefix);
        if value.is_error() {
            return None;
        }
        // (a number is a constant, `number_of`: nothing is refused in silence)
        let Some(number) = self.constant_value(&value).and_then(|number| number.side()) else {
            self.error(span.start, format!("{what} must be {constant}"));
            return None;
        };
        Some(Given::Number(number.fitting(&self.types().ends(ty)), ty))
    }

    /// A number of a type as it is written, with the numbers of a generic
    /// type as they are given: `n + 1` for the `k + 1` of a `W(n)`.
    pub(super) fn number_text(&self, e: ExprId) -> String {
        let e = self.ungrouped(e);
        let span = self.ast.expr(e).span;
        let mut names = Vec::new();
        self.names_in_value(e, &mut names);
        self.text_given(span, &names, |given| match given {
            Given::Number(Side::Open(given), _) => Some(given.as_bound().unwrap_or("_".into())),
            _ => None,
        })
    }

    /// What is written there, with what `shown` has for each name in it that
    /// is given something there, and as it is written where that is none.
    pub(super) fn text_given(&self, span: Span, names: &[Used], shown: impl Fn(&Given) -> Option<String>) -> String {
        let mut text = String::new();
        let mut at = span.start;
        for name in names {
            let (Used::Type(name) | Used::Value(name)) = name else { continue };
            let Some(given) = self.given(*name).and_then(&shown) else { continue };
            text.extend([&self.source[at as usize..name.span.start as usize], &given]);
            at = name.span.end;
        }
        text + &self.source[at as usize..span.end as usize]
    }

    /// How many elements an array literal has, where an expression is one that
    /// has been read.
    pub(super) fn literal_count(&self, e: ExprId) -> Option<Count> {
        match &self.ast.expr(self.ungrouped(e)).kind {
            ast::ExprKind::Array(elements) => Some(Count::from(elements.len() as u64)),
            ast::ExprKind::Repeat { count, .. } => self.notes.body.repeat_times.get(count).cloned(),
            _ => None,
        }
    }

    /// What in a written type uses a number parameter: the first length that
    /// does, where it is more than the name, and the first generic type that
    /// is given it.
    pub(super) fn length_naming(&self, ty: ast::TypeId, name: &str) -> (Option<ExprId>, Option<Span>) {
        let either = |a: (Option<ExprId>, Option<Span>), b: (Option<ExprId>, Option<Span>)| (a.0.or(b.0), a.1.or(b.1));
        let written = self.ast.ty(ty);
        match &written.kind {
            TypeKind::Array { len, of, .. } => {
                let own = match len {
                    ast::ArrayLen::Expr(len) if self.value_names(*len, name) => {
                        let alone = matches!(&self.ast.expr(self.ungrouped(*len)).kind, ast::ExprKind::Ident(_));
                        (!alone).then_some(*len)
                    }
                    _ => None,
                };
                either((own, None), self.length_naming(*of, name))
            }
            TypeKind::Pointer { to: of, .. }
            | TypeKind::ManyPointer { to: of, .. }
            | TypeKind::Slice { of, .. }
            | TypeKind::Optional(of) => self.length_naming(*of, name),
            TypeKind::Composite(fields) => {
                fields.iter().fold((None, None), |found, field| either(found, self.length_naming(field.ty, name)))
            }
            TypeKind::Func { param, result } => either(self.length_naming(*param, name), self.length_naming(*result, name)),
            TypeKind::Apply { .. } => (None, self.type_names(ty, name).then_some(written.span)),
            _ => (None, None),
        }
    }

    /// Whether a name is one that nothing declares.
    pub(super) fn names_nothing(&self, name: &ast::Name) -> bool {
        self.lookup_symbol(name).is_none() && self.scoped(name).is_none() && !crate::syntax::parser::is_primitive(&name.text)
    }

    /// In a generic: the number that the parameter of this name is given.
    pub(super) fn given_number<'n>(&self, name: impl Into<Called<'n>>) -> Option<Const> {
        match self.given(name)? {
            Given::Number(number, _) => Some(number.clone().into()),
            _ => None,
        }
    }

    /// Whether an expression's name is that of a number parameter: a literal
    /// of its type, wherever a literal is asked for.
    pub(super) fn names_number<'n>(&self, name: impl Into<Called<'n>>) -> bool {
        let name = name.into();
        self.scoped(name).is_none() && self.given_number(name).is_some()
    }

    /// The value that the name of a number parameter is: its number, as a
    /// constant of the type that it declares.
    pub(super) fn number_named<'n>(&self, name: impl Into<Called<'n>>, span: Span) -> Option<Expr> {
        match self.given(name)? {
            Given::Number(number, ty) => Some(Expr { kind: ExprKind::Const(number.clone().into()), ty: Ty::Is(*ty), span }),
            _ => None,
        }
    }

    /// What is said where a number is asked for and a value has none: it is
    /// divided by a zero of its type on the way, or is no `constant`.
    pub(super) fn no_constant(&self, what: &str, value: &Expr, constant: &str) -> String {
        match self.zero_divides(value) {
            true => format!("{what} divides by zero"),
            false => format!("{what} must be {constant}"),
        }
    }

    fn zero_divides(&self, value: &Expr) -> bool {
        let mut found = false;
        value.each(&mut |part| {
            if let ExprKind::Binary(BinOp::Div | BinOp::Rem, _, divisor) = &part.kind {
                found |= matches!(divisor.number(), Some(Const::Int(zero)) if zero == 0.into());
            }
        });
        found
    }
}
