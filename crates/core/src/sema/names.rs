//! What each name in the source stands for: for an editor, and for what is
//! said of a name that nothing uses (docs/design/rust-compiler.md, "The
//! second part: what a name is"). The checker adds a name where it looks one
//! up or declares it, and never reads the list.

use super::check::{Checker, Symbol};
use super::hir::{Builtin, Expr, ExprKind, Ty};
use super::types::{TyId, TyKind};
use crate::span::Span;
use crate::syntax::ast;
use crate::syntax::parser::is_primitive;

/// The names of a source text.
pub struct Names {
    /// Each name as it stands there, where it is declared too, by its place.
    /// A `x:` that is both a field and the variable of its name is two.
    pub all: Vec<Named>,
    /// The declarations among them, by their places
    pub declared: Vec<Declared>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Named {
    pub at: Span,
    pub thing: Thing,
    /// It is written `x:`, a field of what it is in
    pub label: bool,
}

/// What a name stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Thing {
    /// By where its name is declared. A field is declared where its type is
    /// written, and one of a literal's own struct by the literal.
    Declared(u32),
    /// A function or a type of the language, or a member that an array, a
    /// slice or a pointer has
    Builtin,
    /// Nothing
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declared {
    pub at: Span,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Func,
    Global,
    Def,
    Data,
    Type,
    Variant,
    Field,
    /// `comptime T: type`, `comptime f: (T) -> T`, or a parameter
    Param,
    /// A variable of a body, a named result too
    Variable,
    /// Of a `do` or a `loop`
    Label,
}

impl Thing {
    /// A part of a type, by where it is declared (`types::Field::at`).
    pub(super) fn declared(at: u32) -> Thing {
        if at == 0 {
            Thing::Unknown
        } else {
            Thing::Declared(at)
        }
    }
}

impl Kind {
    pub(super) fn of(symbol: Symbol) -> Kind {
        match symbol {
            Symbol::Func(_) | Symbol::Generic(_) => Kind::Func,
            Symbol::Global(_) => Kind::Global,
            Symbol::Def(_) => Kind::Def,
            Symbol::Data(_) => Kind::Data,
            Symbol::Type(_) | Symbol::TypeFunc(_) | Symbol::Other => Kind::Type,
            Symbol::Variant(..) => Kind::Variant,
            Symbol::Given => Kind::Param,
        }
    }
}

#[derive(Default)]
pub(super) struct Naming {
    all: Vec<Named>,
    declared: Vec<Declared>,
}

impl<'a> Checker<'a> {
    /// A name stands here for what it is looked up as. An instance adds
    /// none: its names stand where its generic's do.
    fn name_is(&mut self, at: Span, thing: Thing, label: bool) {
        if self.instance_checked().is_none() {
            self.naming.all.push(Named { at, thing, label });
        }
    }

    /// A name is looked up, as the code being checked sees it.
    pub(super) fn name_used(&mut self, name: &ast::Name) {
        let declared = self.scoped(&name.text).map(|(_, _, at)| at).or_else(|| self.given_at(&name.text));
        let thing = match declared.or_else(|| self.by_name.get(&name.text).map(|&i| self.symbols[i].2)) {
            Some(at) => Thing::Declared(at),
            None if is_primitive(&name.text) || Builtin::named(&name.text).is_some() => Thing::Builtin,
            None => Thing::Unknown,
        };
        self.name_is(name.span, thing, false);
    }

    /// The same of one that nothing hides: a builtin, or what is unknown.
    pub(super) fn name_of(&mut self, name: &ast::Name, thing: Thing) {
        self.name_is(name.span, thing, false);
    }

    /// A name is declared here.
    pub(super) fn name_declared(&mut self, name: &ast::Name, kind: Kind) {
        if self.instance_checked().is_none() {
            self.naming.declared.push(Declared { at: name.span, kind });
            self.name_is(name.span, Thing::Declared(name.span.start), false);
        }
    }

    /// `x:` in a literal, in a constructor's arguments or in a pattern: the
    /// field of the type that it is for, where there is one.
    pub(super) fn label_used(&mut self, name: &ast::Name, ty: TyId) {
        let thing = self.field_declared(ty, &name.text).unwrap_or(Thing::Unknown);
        self.name_is(name.span, thing, true);
    }

    /// The address of a literal that was read by itself is given for a
    /// type: the fields that the literal names are those of the type there.
    pub(super) fn address_named(&mut self, value: &Expr, want: TyId) {
        let (ExprKind::Data(id) | ExprKind::Cell { data: id, .. }) = &value.kind else { return };
        let Some(open) = self.open_literals.get(id).cloned() else { return };
        match (self.types().held(want), &open.value.kind) {
            (&TyKind::Pointer { to, .. }, _) => self.literal_named(&open.value, to),
            (&TyKind::Many { to, .. } | &TyKind::Slice { of: to, .. }, ExprKind::Tuple { parts, .. }) => {
                parts.iter().for_each(|element| self.literal_named(element, to));
            }
            _ => {}
        }
    }

    fn literal_named(&mut self, value: &Expr, ty: TyId) {
        let ExprKind::Tuple { parts, literal: Some(names), .. } = &value.kind else { return };
        for (i, (part, name)) in parts.iter().zip(names).enumerate() {
            let mut field = i;
            if let Some((name, at)) = name {
                self.label_used(&ast::Name { text: name.clone(), span: Span::new(*at, at + name.len() as u32) }, ty);
                field = self.types().field_named(ty, name).unwrap_or(i);
            }
            let of = match self.types().kind(ty) {
                TyKind::Tuple(fields) => fields.get(field).map(|field| field.ty),
                TyKind::Array { elem, .. } => Some(*elem),
                _ => None,
            };
            if let Some(of) = of {
                self.literal_named(part, of);
            }
        }
    }

    /// `x.name`, of an `x` of this type.
    pub(super) fn member_used(&mut self, ty: &Ty, name: &ast::Name) {
        let Ty::Is(ty) = *ty else { return self.name_of(name, Thing::Unknown) };
        let held = match *self.types().kind(ty) {
            TyKind::Pointer { to, .. } => self.types().there(to),
            _ => ty,
        };
        let member = self.types().has_member(ty, &name.text).then_some(Thing::Builtin);
        self.name_of(name, self.field_declared(held, &name.text).or(member).unwrap_or(Thing::Unknown));
    }

    fn field_declared(&self, ty: TyId, name: &str) -> Option<Thing> {
        let types = self.types();
        types.field_named(ty, name).map(|field| Thing::declared(types.fields(ty).unwrap_or_default()[field].at))
    }

    /// The comptime parameters of a generic: the others are variables of
    /// its body.
    pub(super) fn params_declared(&mut self, params: &[ast::Param]) {
        for name in params.iter().filter(|param| param.comptime).filter_map(ast::Param::name) {
            self.name_declared(name, Kind::Param);
        }
    }

    /// A struct that is written declares its fields.
    pub(super) fn fields_declared(&mut self, written: &[ast::Field]) {
        for name in written.iter().filter_map(|field| field.name.as_ref()) {
            self.name_declared(name, Kind::Field);
        }
    }

    /// The names of the module, once all of it is checked. What is looked
    /// at more than once is what the last look found.
    pub(super) fn names(&mut self) -> Names {
        let Naming { mut all, mut declared } = std::mem::take(&mut self.naming);
        all.reverse();
        all.sort_by_key(|name| (name.at.start, name.label));
        all.dedup_by_key(|name| (name.at.start, name.label));
        // (a literal that no type is given declares the fields it names)
        let own = all.iter().filter(|name| name.label && name.thing == Thing::Declared(name.at.start));
        let own = own.map(|name| Declared { at: name.at, kind: Kind::Field });
        declared.reverse();
        declared.extend(own);
        declared.sort_by_key(|declared| declared.at.start);
        declared.dedup_by_key(|declared| declared.at.start);
        Names { all, declared }
    }
}
