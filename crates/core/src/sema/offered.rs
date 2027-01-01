//! What could stand after a dot, for an editor that completes the name
//! there: the members of the value before it, and the functions that take
//! it first, as `x.f(a)` is `f(x, a)` (reference 4.9). Each is tried, so
//! what is offered is what the check takes.

use super::check::{Checker, Named, Symbol};
use super::hir::{Expr, Ty};
use super::types::{TyId, TyKind};
use crate::order::sort;
use crate::syntax::ast::{self, ExprId};
use crate::syntax::parser::PRIMITIVES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// A field of a struct, and the address and the length of what has them
    Field,
    /// `.*`, what a pointer points to
    Whole,
    /// `.u32`, the memory seen as numbers
    View,
}

#[derive(Debug, Default)]
pub struct Offered {
    pub parts: Vec<(String, Part, TyId)>,
    /// The functions, by where the name of each is declared
    pub methods: Vec<u32>,
}

impl Checker<'_> {
    /// Answers what is asked, where it is asked of this name. `of` is what
    /// is before the dot.
    pub(super) fn offer(&mut self, value: &Expr, of: ExprId, name: &ast::Name) {
        if self.asked != Some(name.span.start) {
            return;
        }
        let Ty::Is(ty) = value.ty else { return };
        self.asked = None;
        let mut offered = Offered::default();
        let mut offer = |name: &str, part: Part, ty: TyId| offered.parts.push((name.to_string(), part, ty));
        let held = match *self.types().kind(ty) {
            TyKind::Pointer { to, .. } => to,
            _ => ty,
        };
        // (nothing is read of what may be none)
        if self.types().present(ty).is_none() {
            for (i, field) in self.types().fields(held).into_iter().flat_map(|fields| fields.iter()).enumerate() {
                offer(field.name.as_deref().unwrap_or(&i.to_string()), Part::Field, field.ty);
            }
            if held != ty && !matches!(self.types().kind(held), TyKind::Terminated { .. }) {
                offer("*", Part::Whole, held);
            }
            for text in ["len", "ptr"] {
                if !self.types().has_member(ty, text) {
                    continue;
                }
                let member = ast::Name { text: text.to_string(), span: name.span };
                if let Some(ty) = self.tried(|checker| checker.field(value.clone(), &member, name.span)) {
                    offer(text, Part::Field, ty);
                }
            }
            for view in PRIMITIVES {
                if let Some(ty) = self.tried(|checker| checker.view_of(value.clone(), of, view, name.span)) {
                    offer(view, Part::View, ty);
                }
            }
        }
        for (called, symbol, at) in self.called_here() {
            let taken = match symbol {
                Symbol::Func(id) => self.funcs[id.0 as usize].params.first().copied(),
                Symbol::Generic(g) => self.method_type(g, ty),
                _ => None,
            };
            let Some(taken) = taken.filter(|&taken| taken != TyId::ERROR && !self.types().has_member(ty, &called)) else { continue };
            let by_value = self.receiver_by_value(&called, value, taken).is_some();
            if !by_value && self.tried(|checker| checker.coerce(value.clone(), taken, "")).is_some() {
                offered.methods.push(at);
            }
        }
        self.offered = Some(offered);
    }

    /// The names that are seen here, the innermost of each, and where they are
    /// declared: a variable or a function in a function hides the module's.
    fn called_here(&self) -> Vec<(String, Symbol, u32)> {
        let scopes = self.scopes.iter().chain(self.outer.iter().flat_map(|outer| &outer.scopes));
        let nested = scopes.flat_map(|scope| &scope.funcs).map(|func| func.name.as_str());
        let of_module = self.names().names.iter().map(|declared| declared.name.as_str());
        let mut names: Vec<&str> = of_module.chain(self.given_functions()).chain(nested).collect();
        sort(&mut names);
        names.dedup();
        let seen = |name: &str| match self.scoped(self.here(name)) {
            Some((Named::Func(id), _, at)) => Some((Symbol::Func(id?), at)),
            Some((Named::Own(symbol), _, at)) => Some((symbol, at)),
            Some((Named::Local { .. }, ..)) => None,
            None => {
                let of_module = || self.names().declared(name).map(|declared| declared.at);
                let at = self.given_at(self.here(name)).or_else(of_module)?;
                Some((self.visible_symbol(self.here(name))?, at))
            }
        };
        names.into_iter().filter_map(|name| seen(name).map(|(symbol, at)| (name.to_string(), symbol, at))).collect()
    }

    /// The type of what `check` gives, where it refuses nothing.
    fn tried(&mut self, check: impl FnOnce(&mut Self) -> Expr) -> Option<TyId> {
        self.silently(|checker| {
            let said = checker.diagnostics.len();
            let value = check(checker);
            match value.ty {
                Ty::Is(ty) if !value.is_error() && checker.diagnostics.len() == said => Some(ty),
                _ => None,
            }
        })
    }
}
