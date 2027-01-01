//! What each name in the source stands for: for an editor, and for what is
//! said of a name that nothing uses (docs/design/rust-compiler.md, "The
//! second part: what a name is"). The checker adds a name where it looks one
//! up or declares it, and never reads the list.

use std::collections::{HashMap, HashSet};

use super::check::{Checker, DefState, Symbol};
use super::consts::{written_f64, Const};
use super::hir::{Builtin, DataId, Expr, ExprKind, LocalId, Ty};
use super::memory::DataState;
use super::types::{Has, TyId, TyKind, Types};
use crate::order::{sort, sort_by_key};
use crate::span::Span;
use crate::syntax::ast;
use crate::syntax::parser::is_primitive;
use crate::syntax::walk::Part;

/// The names of a source text.
#[derive(Clone, Default)]
pub struct Names {
    /// Each name as it stands there, where it is declared too, by its place.
    /// A `x:` that is both a field and the variable of its name is two.
    pub all: Vec<Named>,
    /// The declarations among them, by their places
    pub declared: Vec<Declared>,
    /// The type of each that is a value, by its place: with the range that
    /// is known of it there
    pub types: Vec<(u32, TyId)>,
    /// The value of each `def`, by where its name is declared
    pub values: Vec<(u32, String)>,
    /// What each `data` lays out, by where its name is declared
    pub data: Vec<(u32, DataId)>,
    /// Each instance of a generic as a message names it, `larger(T = u8)`
    pub instances: Vec<String>,
    /// What a name in a generic is in an instance, by its place and the
    /// number of the instance
    pub in_instances: Vec<(u32, u32, TyId)>,
    /// The instance that a call calls, by the place of the name called
    pub calls: Vec<(u32, u32)>,
    /// The comptime parameters that take a function, by where each is
    /// declared: an import's too
    pub functions: Vec<u32>,
    /// Each comptime function parameter with a function that it is in an
    /// instance, by where the two are declared
    pub given: Vec<(u32, u32)>,
}

impl Names {
    /// The names that start here: of a `x:` for a field and a variable two.
    pub fn at(&self, at: u32) -> &[Named] {
        let from = self.all.partition_point(|name| name.at.start < at);
        let many = self.all[from..].partition_point(|name| name.at.start == at);
        &self.all[from..from + many]
    }

    /// What the name that starts here stands for.
    pub fn thing(&self, at: u32) -> Option<Thing> {
        let found = self.all.binary_search_by_key(&(at, false), |name| (name.at.start, name.label)).ok()?;
        Some(self.all[found].thing)
    }

    /// The name that is declared here.
    pub fn declaration(&self, at: u32) -> Option<&Declared> {
        let found = self.declared.binary_search_by_key(&at, |declared| declared.at.start).ok()?;
        Some(&self.declared[found])
    }

    pub fn kind(&self, declared: u32) -> Option<Kind> {
        self.declaration(declared).map(|declared| declared.kind)
    }

    pub fn type_at(&self, at: u32) -> Option<TyId> {
        let found = self.types.binary_search_by_key(&at, |(at, _)| *at).ok()?;
        Some(self.types[found].1)
    }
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
            Symbol::Given | Symbol::Number => Kind::Param,
        }
    }
}

#[derive(Default)]
pub(super) struct Naming {
    all: Vec<Named>,
    declared: Vec<Declared>,
    types: Vec<(u32, TyId)>,
    values: Vec<(u32, String)>,
    data: Vec<(u32, DataId)>,
    in_instances: Vec<(u32, u32, TyId)>,
    calls: Vec<(u32, u32)>,
    /// The type a value has where it met its place, by its span and the
    /// instance: of a literal it is the last that is its type
    met: Vec<(Span, Option<u32>, TyId)>,
    /// The same of the values of the defs, and where those are
    met_in_defs: Vec<(Span, Option<u32>, TyId)>,
    defs: Vec<Span>,
}

impl<'a> Checker<'a> {
    /// A value has this type, and keeps it if it is given no other.
    pub(super) fn met(&mut self, value: &Expr) {
        if let Ty::Is(ty) = value.ty {
            self.met_at(value.span, ty);
        }
    }

    pub(super) fn met_at(&mut self, span: Span, ty: TyId) {
        self.naming.met.push((span, self.instance_checked().map(|instance| instance as u32), ty));
    }

    /// A number that the program is compiled with, a length or a constant
    /// index: the literals it is computed from are of the type it has.
    pub(super) fn number_met(&mut self, number: &Expr, ty: TyId) {
        number.each(&mut |e| {
            if let Ty::Lit(_) = e.ty {
                self.met_at(e.span, ty);
            }
        });
    }

    /// The value of a def has the types it has by itself, and none of what
    /// a use of it meets.
    pub(super) fn def_met(&mut self, value: Span, before: usize) {
        let own = self.naming.met.split_off(before);
        self.naming.met_in_defs.extend(own);
        self.naming.defs.push(value);
    }

    pub(super) fn all_met(&self) -> usize {
        self.naming.met.len()
    }

    /// The range that the members of a set agree on is known of their
    /// numbers, and is no type that one of them is written for.
    pub(super) fn met_in_set(&mut self, before: usize) {
        for (.., ty) in &mut self.naming.met[before..] {
            *ty = self.program.types.base(*ty);
        }
    }

    /// What values that are looked at again met is taken back.
    pub(super) fn met_again(&mut self, before: usize) {
        self.naming.met.truncate(before);
    }

    /// The types of the literals, each by where it starts. The parentheses
    /// around one are in the span of its value.
    fn literals_typed(&mut self) {
        let mut starts: HashMap<Span, u32> = HashMap::new();
        for e in &self.ast.exprs {
            let start = match e.kind {
                ast::ExprKind::Paren(inner) | ast::ExprKind::Unary { op: ast::UnOp::Neg, operand: inner } => {
                    starts.get(&self.ast.expr(inner).span).copied()
                }
                _ => is_literal(&e.kind).then_some(e.span.start),
            };
            starts.extend(start.map(|start| (e.span, start)));
        }
        let mut defs = std::mem::take(&mut self.naming.defs);
        sort_by_key(&mut defs, |def| def.start);
        let in_def = |at: u32| defs[..defs.partition_point(|def| def.start <= at)].last().is_some_and(|def| at < def.end);
        let met = std::mem::take(&mut self.naming.met).into_iter().filter(|(span, ..)| !in_def(span.start));
        for (span, instance, ty) in met.chain(std::mem::take(&mut self.naming.met_in_defs)) {
            let Some(&at) = starts.get(&span).filter(|_| !self.types().literal(ty)) else { continue };
            match instance {
                None => self.naming.types.push((at, ty)),
                Some(instance) => self.naming.in_instances.push((at, instance, ty)),
            }
        }
    }

    /// A name stands here for what it is looked up as. An instance adds
    /// none: its names stand where its generic's do.
    fn name_is(&mut self, at: Span, thing: Thing, label: bool) {
        if self.instance_checked().is_none() {
            self.naming.all.push(Named { at, thing, label });
        }
    }

    /// A name is looked up, as the code being checked sees it.
    pub(super) fn name_used(&mut self, name: &ast::Name) {
        let own = self.scoped(name).map(|(_, _, at)| at).or_else(|| self.given_at(name));
        let of_module = || self.module_at(name.span.start).declared(&name.text).map(|declared| declared.at);
        let thing = match own.or_else(of_module) {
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

    /// The same of a variable, whose type is known by then.
    pub(super) fn variable_declared(&mut self, name: &ast::Name, kind: Kind, local: LocalId) {
        self.name_declared(name, kind);
        self.name_typed(name, self.locals[local.0 as usize].ty);
    }

    /// What is named here is a value of this type.
    pub(super) fn name_typed(&mut self, name: &ast::Name, ty: TyId) {
        self.typed(name.span.start, ty);
    }

    /// What stands at a place has this type.
    pub(super) fn typed(&mut self, at: u32, ty: TyId) {
        match self.instance_checked() {
            None => self.naming.types.push((at, ty)),
            Some(instance) => self.naming.in_instances.push((at, instance as u32, ty)),
        }
    }

    pub(super) fn instance_typed(&mut self, name: &ast::Name, instance: usize, ty: TyId) {
        self.naming.in_instances.push((name.span.start, instance as u32, ty));
    }

    /// The call at `at` is one of this instance.
    pub(super) fn instance_called(&mut self, at: u32, instance: usize) {
        if self.instance_checked().is_none() {
            self.naming.calls.push((at, instance as u32));
        }
    }

    /// The type of what a declaration makes, or the value of a `def`, once
    /// it is checked.
    pub(super) fn symbol_typed(&mut self, at: u32, symbol: Symbol) {
        let ty = match symbol {
            Symbol::Global(id) => self.globals[id.0 as usize].ty,
            Symbol::Data(id) => match self.datas[id] {
                DataState::Done(ty, laid) => {
                    self.naming.data.push((at, laid));
                    ty
                }
                _ => return,
            },
            Symbol::Def(id) => {
                let DefState::Done(Some(value)) = &self.defs[id].state else { return };
                let shown = match (&value.ty, value.known()) {
                    (Ty::Lit(set), _) => Some(set.show_written()),
                    (_, Some((Const::Float(known), _))) => Some(written_f64(known.value)),
                    (_, known) => known.map(|(known, _)| known.text()),
                };
                let ty = value.ty.clone();
                self.naming.values.extend(shown.map(|shown| (at, shown)));
                let Ty::Is(ty) = ty else { return };
                ty
            }
            _ => return,
        };
        self.naming.types.push((at, ty));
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

    /// The names of the program, once all of it is checked. What is looked
    /// at more than once is what the last look found.
    pub(super) fn all_names(&mut self) -> Names {
        let of_modules = self.modules.iter().flat_map(|module| &module.names);
        let of_modules: Vec<(u32, Symbol)> = of_modules.map(|declared| (declared.at, declared.symbol)).collect();
        for (at, symbol) in of_modules {
            self.symbol_typed(at, symbol);
        }
        self.literals_typed();
        let taken = self.types_of_functions_taken();
        self.naming.types.extend(taken);
        let Naming { mut all, declared, mut types, mut values, data, mut in_instances, mut calls, .. } = std::mem::take(&mut self.naming);
        last_of_each(&mut all, |name| (name.at.start, name.label));
        // (a literal that no type is given declares the fields it names)
        let own = all.iter().filter(|name| name.label && name.thing == Thing::Declared(name.at.start));
        let own = own.map(|name| Declared { at: name.at, kind: Kind::Field });
        let mut declared: Vec<Declared> = own.chain(declared).collect();
        last_of_each(&mut declared, |declared| declared.at.start);
        last_of_each(&mut types, |(at, _)| *at);
        // (what is refused has no type that says anything, nor has a part of
        // a literal that no place decides, and what the numbers of a generic
        // decide has one in each instance)
        let (program, mut known) = (self.types(), HashMap::new());
        let mut says = |ty: TyId| *known.entry(ty).or_insert_with(|| !program.literal(ty) && settled(program, ty));
        types.retain(|(_, ty)| says(*ty));
        in_instances.retain(|(.., ty)| says(*ty));
        sort_by_key(&mut values, |(at, _)| *at);
        last_of_each(&mut in_instances, |&(at, instance, _)| (at, instance));
        sort(&mut calls);
        calls.dedup();
        let (instances, given) = (self.instance_labels(), self.functions_given());
        let mut functions = Vec::new();
        self.ast.every(&mut |part| {
            let Part::Param(ast::Param { comptime: true, kind: ast::ParamKind::Value { name: Some(name), ty }, .. }) = part else { return };
            functions.extend(self.leads_to_func(*ty).then_some(name.span.start));
        });
        sort(&mut functions);
        Names { all, declared, types, values, data, instances, in_instances, calls, functions, given }
    }
}

/// Whether a type is one wherever it is looked at: nothing in it was refused,
/// or is decided by the numbers of a generic.
fn settled(types: &Types, ty: TyId) -> bool {
    let (mut todo, mut met) = (vec![ty], HashSet::new());
    while let Some(ty) = todo.pop() {
        if ty.is_error() || types.is_either(ty) {
            return false;
        }
        if met.insert(ty) {
            todo.extend(types.has(ty).into_iter().filter_map(|part| if let Has::Type(ty) = part { Some(ty) } else { None }));
        }
    }
    true
}

/// Whether an expression is written as the value it is.
pub fn is_literal(kind: &ast::ExprKind) -> bool {
    use ast::ExprKind::*;
    matches!(kind, Int { .. } | Float(_) | Str(_) | Codepoint(_) | Bool(_) | None | Unit | Tuple(_) | Array(_) | Repeat { .. })
}

/// Whether an expression reads an element, a part or what a pointer points
/// to. Its type is found at what it ends with, `]` or `*`.
pub fn is_read(kind: &ast::ExprKind) -> bool {
    matches!(kind, ast::ExprKind::Index { .. } | ast::ExprKind::Range { .. } | ast::ExprKind::Deref(_))
}

/// Puts what was found in the order of its places, and keeps the last of
/// those at one place.
fn last_of_each<T, K: Ord>(found: &mut Vec<T>, place: impl Fn(&T) -> K) {
    sort_by_key(found, &place);
    found.dedup_by(|next, kept| {
        let same = place(next) == place(kept);
        if same {
            std::mem::swap(next, kept);
        }
        same
    });
}
