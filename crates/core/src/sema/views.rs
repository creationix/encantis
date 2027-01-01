//! Views: the memory that a pointer or a slice reaches, seen as elements
//! of another type. `p.u32` names a number type (reference 4.6, Type
//! Views), and `view(T, p)` any type whose every bit pattern is a value
//! (reference 10.5). And the elements of an array that a zero ends, which
//! are found by a scan: `cstr(z)`, `cstr_len(z)` (reference 2.5).
//!
//! A view is the address it is made of, as mutable, and keeps its extent.
//! Of an address the extent is in the type, so the view is the same value
//! with another type and nothing is computed. Of a slice it is a length,
//! which is counted in the view's elements where the program runs
//! (`ExprKind::View`).

use super::check::Checker;
use super::expr::cast_rule;
use super::hir::{Builtin, Expr, ExprKind, Ty};
use super::names::{Kind, Thing};
use super::types::{Field, Fields, TyId, TyKind, Types};
use crate::span::Span;
use crate::syntax::ast::{self, ExprId};
use crate::syntax::parser::is_primitive;

fn is(ty: TyId) -> Ty {
    Ty::Is(ty)
}

impl<'a> Checker<'a> {
    /// Whether every bit pattern is a value of a type: a number with no
    /// range, or what is made of such alone. A type parameter is one where
    /// its class has only numbers.
    fn viewable(&self, ty: TyId) -> bool {
        let types = self.types();
        match types.kind(ty) {
            TyKind::Tuple(fields) => fields.iter().all(|field| self.viewable(field.ty)),
            TyKind::Array { elem, .. } => self.viewable(*elem),
            TyKind::Param { class, .. } => class.is_some_and(|class| class.numbers().is_some()),
            _ => types.is_number(ty) && types.bound(ty).is_none(),
        }
    }

    /// The type of a view of what a value of type `ty` reaches, as
    /// elements of `to`. It writes only where what it is made of is
    /// viewable too: bytes written into a `bool` would make it none. None
    /// where there is no memory to view.
    pub(super) fn view_type(&mut self, ty: TyId, to: TyId) -> Option<TyId> {
        let (mutable, held) = match *self.types().kind(ty) {
            TyKind::Slice { mutable, of } => (mutable, of),
            TyKind::Many { mutable, to } | TyKind::Pointer { mutable, to } => (mutable, to),
            _ => return None,
        };
        // (a function has no size)
        if self.types().func_in(held).is_some() {
            return None;
        }
        let mutable = mutable && self.viewable(held);
        let (from, width) = (self.types().size(held), self.types().size(to));
        let types = &mut self.program.types;
        Some(match types.kind(ty) {
            TyKind::Pointer { .. } => {
                let array = types.array(from.over(width), to);
                types.pointer(mutable, array)
            }
            // (elements with no size have no addresses)
            _ if from.any().no() => return None,
            TyKind::Many { .. } => types.many(mutable, to),
            _ => types.slice(mutable, to),
        })
    }

    /// What `value` reaches, seen as elements of `to`. Err: there is no
    /// memory to view.
    fn viewed(&mut self, value: Expr, to: TyId, span: Span) -> Result<Expr, Expr> {
        let mut value = self.decided(value);
        let held = match *self.types().kind(value.ty()) {
            TyKind::Slice { of: held, .. } | TyKind::Many { to: held, .. } | TyKind::Pointer { to: held, .. } => held,
            _ => return Err(value),
        };
        if self.types().holds_refused(held) {
            self.heard.1 += 1;
            return Ok(Expr::error(span));
        }
        if self.types().open(held) {
            self.unsupported(span, "a type that names itself, read where it is declared");
            return Ok(Expr::error(span));
        }
        if self.look.is_some() && (self.types().size(held).known().is_none() || self.types().size(to).known().is_none()) {
            // (one that may be a function has none)
            if self.may_be_function(held).is_some() {
                return Err(value);
            }
            self.size_unknown();
            if matches!(self.types().kind(value.ty()), TyKind::Pointer { .. }) {
                self.unsupported(span, "a view of as many elements as the size of a type parameter gives");
                return Ok(Expr::error(span));
            }
        }
        let Some(ty) = self.view_type(value.ty(), to) else { return Err(value) };
        self.seen_as(&value);
        if matches!(self.types().kind(ty), TyKind::Slice { .. }) {
            let (from, to) = (self.types().laid(held) as u32, self.types().laid(to) as u32);
            return Ok(Expr { kind: ExprKind::View { of: Box::new(value), from, to }, ty: is(ty), span });
        }
        self.watched.typed.insert(span);
        value.ty = is(ty);
        value.span = span;
        Ok(value)
    }

    /// An assignment to `p.u32`, which is memory seen as numbers and no
    /// place of one, or to a part of a view, which is worked out and not
    /// stored. None for any other. (What is assigned starts with a name,
    /// so `view(T, p)` is no part of it.)
    pub(super) fn view_assigned(&mut self, target: ExprId) -> Option<Expr> {
        let ast = self.ast;
        let span = ast.expr(target).span;
        match &ast.expr(self.ungrouped(target)).kind {
            ast::ExprKind::Pun { prim, .. } => {
                let view = self.infer(target);
                if !view.is_error() {
                    let (view, prim) = (self.show_ty(&view.ty), &prim.text);
                    self.error(
                        span.start,
                        format!("cannot assign to .{prim}: it is the memory seen as {view}, not the {prim} at its start — write .{prim}[0] = value to store one"),
                    );
                }
            }
            ast::ExprKind::Field { expr, .. } if matches!(ast.expr(self.ungrouped(*expr)).kind, ast::ExprKind::Pun { .. }) => {
                self.infer(target);
                self.error(span.start, "cannot assign to a part of a type view: it is worked out from its source, not stored — write to its elements, or to the source");
            }
            _ => return None,
        }
        Some(Expr::error(span))
    }

    /// `p.u32`.
    #[inline(never)]
    pub(super) fn type_view(&mut self, of: ExprId, name: &ast::Name, span: Span) -> Expr {
        let value = self.infer(of);
        self.view_of(value, of, &name.text, span)
    }

    /// The same of a value that is checked: `of` is where it is written.
    pub(super) fn view_of(&mut self, value: Expr, of: ExprId, view: &str, span: Span) -> Expr {
        if value.is_error() {
            return Expr::error(span);
        }
        let Some(to) = Types::primitive(view) else {
            self.unsupported(span, &format!("the type {view}"));
            return Expr::error(span);
        };
        // (`view(u32, ids)` names the type that brands are read as, as `as`
        // does: reference 2.13)
        let types = self.types();
        let held = match *types.kind(value.ty()) {
            TyKind::Slice { of: held, .. } | TyKind::Many { to: held, .. } | TyKind::Terminated { elem: held } => Some(held),
            TyKind::Pointer { to, .. } => match *types.kind(to) {
                TyKind::Array { elem, .. } => Some(elem),
                _ => Some(to),
            },
            _ => None,
        };
        if let Some(held) = held.filter(|&held| types.holds_brand(held)) {
            let (shown, held) = (self.show(value.ty()), self.show(held));
            let text = self.ast.expr(self.ungrouped(of)).span.text(self.source);
            self.error(
                span.start,
                format!(".{view} of {shown} is no view: it reads {held} as numbers, naming neither; view({view}, {text}) names them"),
            );
            return Expr::error(span);
        }
        if !self.viewable(to) {
            self.error(
                span.start,
                format!(".{view} is no view: a {view} has bit patterns that are no {view}; read the bytes, .u8, and compare them (b != 0)"),
            );
            return Expr::error(span);
        }
        let value = self.in_place(value);
        let shown = self.shown_type(&value);
        let value = match self.viewed(value, to, span) {
            Ok(value) => return value,
            Err(value) => value,
        };
        let types = self.types();
        let ty = value.ty();
        let message = match types.kind(ty) {
            TyKind::Terminated { .. } => {
                format!("cannot view {shown}: a terminated array has no length to view; make it a slice first, cstr(z)")
            }
            TyKind::Slice { of: held, .. } | TyKind::Many { to: held, .. } | TyKind::Pointer { to: held, .. } => {
                let why = self.may_be_function(*held);
                format!("cannot view {shown}: {}", why.unwrap_or_else(|| "its elements have no size in memory".to_string()))
            }
            kind => {
                let text = self.expr_text(of, 0).unwrap_or_else(|| "it".to_string());
                let held = if matches!(kind, TyKind::Array { .. }) { "held by value" } else { "held in a register" };
                let convert = if types.is_number(ty) {
                    let bits = cast_rule(types, ty, to, to, ast::Conversion::As, &text).is_ok();
                    format!(" (write {text} {} {view} to convert it)", if bits { "as" } else { "to" })
                } else {
                    String::new()
                };
                let hint = self.address_hint(&value, None, false).unwrap_or_default();
                format!(".{view} views memory through a pointer: '{text}' is a {shown} {held}{convert}{hint}")
            }
        };
        self.error(span.start, message);
        Expr::error(span)
    }

    /// `view(T, p)`.
    #[inline(never)]
    pub(super) fn view(&mut self, receiver: Option<Expr>, args: &'a [ast::Arg], span: Span) -> Expr {
        let mut values = args.iter().filter_map(|arg| arg.value);
        let first = if receiver.is_none() { values.next() } else { None };
        let Some(of) = values.next() else { return Expr::error(span) };
        let to = first.and_then(|first| self.type_given(first));
        let (Some(first), Some(to)) = (first, to) else {
            let at =
                first.map_or_else(|| receiver.map_or(span.start, |receiver| receiver.span.start), |first| self.ast.expr(first).span.start);
            self.error(at, "view expects a type first, view(T, bytes)".to_string());
            self.infer(of);
            return Expr::error(span);
        };
        let value = self.infer(of);
        if self.types().holds_refused(to) || value.is_error() {
            self.heard.1 += 1;
            return Expr::error(span);
        }
        let value = self.in_place(value);
        let seen = self.show(to);
        if !self.viewable(to) || self.types().size(to).any().no() {
            let at = self.ast.expr(first).span.start;
            self.error(
                at,
                format!(
                    "cannot view memory as {seen}: only numbers, and structs, tuples and arrays of them, have a byte for every bit pattern"
                ),
            );
            return Expr::error(span);
        }
        let shown = self.shown_type(&value);
        let value = match self.viewed(value, to, span) {
            Ok(value) => return value,
            Err(value) => value,
        };
        let why = match self.types().kind(value.ty()) {
            TyKind::Terminated { .. } => ": a terminated array has no length to view; make it a slice first, cstr(z)".to_string(),
            TyKind::Slice { of: held, .. } | TyKind::Many { to: held, .. } | TyKind::Pointer { to: held, .. } => {
                self.may_be_function(*held).map_or(String::new(), |why| format!(": {why}"))
            }
            _ => ": view reads memory through a pointer or a slice".to_string(),
        };
        let at = self.ast.expr(of).span.start;
        self.error(at, format!("cannot view {shown} as {seen}{why}"));
        Expr::error(span)
    }

    /// `cstr_len(z)`: how many elements an array that a zero ends has
    /// before it. `cstr(z)`: the slice of them.
    pub(super) fn scanned(&mut self, builtin: Builtin, value: Expr, span: Span) -> Expr {
        let elem = match *self.types().kind(value.ty()) {
            TyKind::Terminated { elem } => elem,
            _ => {
                let shown = self.shown_type(&value);
                self.error(value.span.start, format!("{} takes a terminated array (*[!]T), got {shown}", builtin.name()));
                return Expr::error(span);
            }
        };
        let ty = if builtin == Builtin::Cstr { self.program.types.slice(false, elem) } else { TyId::U32 };
        Expr { kind: ExprKind::Builtin(builtin, vec![value]), ty: is(ty), span }
    }

    /// An argument that is written as a type is, as the type. None for a
    /// value.
    pub(super) fn type_given(&mut self, e: ExprId) -> Option<TyId> {
        let ast = self.ast;
        let written = ast.expr(e);
        match &written.kind {
            ast::ExprKind::Type(ty) => Some(self.resolve_type(*ty)),
            ast::ExprKind::TypeName(name) => Some(self.named_type(name)),
            ast::ExprKind::Ident(name) if is_primitive(&name.text) => {
                self.name_of(name, Thing::Builtin);
                Some(Types::primitive(&name.text).unwrap_or_else(|| {
                    self.unsupported(written.span, &format!("the type {}", name.text));
                    TyId::ERROR
                }))
            }
            ast::ExprKind::Paren(inner) => match &ast.expr(*inner).kind {
                // (`(at: Pt)`, the struct of that one field)
                ast::ExprKind::Annotation { expr, ty } => {
                    let ast::ExprKind::Ident(name) = &ast.expr(*expr).kind else { return None };
                    let ty = self.resolve_type(*ty);
                    Some(self.struct_of(&[(Some(name), ty)], written.span))
                }
                _ => self.type_given(*inner),
            },
            // (`(*T)`, a type in parentheses)
            ast::ExprKind::Tuple(args) if matches!(args.as_slice(), [ast::Arg { name: None, .. }]) => {
                args[0].value.and_then(|only| self.type_given(only))
            }
            ast::ExprKind::Tuple(args) if self.reads_as_type(e) => {
                let mut fields = Vec::with_capacity(args.len());
                for arg in args {
                    fields.push((arg.name.as_ref(), arg.value.and_then(|value| self.type_given(value))?));
                }
                Some(self.struct_of(&fields, written.span))
            }
            ast::ExprKind::Call { .. } => {
                let (name, args) = self.application(e)?;
                Some(self.applied_type(name, &args, written.span))
            }
            _ => None,
        }
    }

    /// The type a struct or a tuple of fields is, their types looked at.
    pub(super) fn struct_of(&mut self, fields: &[(Option<&ast::Name>, TyId)], span: Span) -> TyId {
        match self.struct_fields(fields) {
            Some(fields) => {
                let ty = self.program.types.tuple(Fields::packed(fields));
                self.sized(ty, span)
            }
            None => TyId::ERROR,
        }
    }

    /// `extern (a: A, b: B)`, the body of a `type`: a struct that lies in
    /// memory as C lays it out (reference 9.6), so each field is of a type
    /// that C has a layout for. (One of a single field with no name is a
    /// struct all the same.)
    pub(super) fn extern_type(&mut self, written: &[ast::Field], span: Span) -> TyId {
        let fields: Vec<_> = written.iter().map(|field| (field.name.as_ref(), self.type_part(field.ty))).collect();
        let made = self.struct_fields(&fields);
        for (i, (field, &(name, ty))) in written.iter().zip(&fields).enumerate() {
            let at = name.map_or(self.ast.ty(field.ty).span.start, |name| name.span.start);
            let name = name.map_or_else(|| i.to_string(), |name| name.text.clone());
            match &mut self.extern_fields {
                Some(waiting) => waiting.push((name, ty, at)),
                None => self.extern_field(&name, ty, at),
            }
        }
        match made {
            Some(fields) => {
                let ty = self.program.types.tuple(Fields::aligned(fields));
                self.sized(ty, span)
            }
            None => TyId::ERROR,
        }
    }

    pub(super) fn extern_field(&mut self, name: &str, ty: TyId, at: u32) {
        if ty != TyId::ERROR && !self.types().has_c_layout(ty) {
            let shown = self.show(ty);
            self.error(
                at,
                format!(
                    "field {name}: {shown} has no C layout: an extern struct holds numbers up to 64 bits, bools, pointers, slices, \
                     extern structs and fixed arrays of them"
                ),
            );
        }
    }

    /// The fields of a struct that is written, or None where a name is
    /// refused. (One whose type is refused is a field all the same: what is
    /// written of the others is checked.)
    fn struct_fields(&mut self, fields: &[(Option<&ast::Name>, TyId)]) -> Option<Vec<Field>> {
        let mut refused = false;
        // Each name once, as in a literal: nothing would name the second
        // field (issue 866). Said after what is wrong in the fields' types
        let mut names = std::collections::HashSet::new();
        for name in fields.iter().filter_map(|(name, _)| *name) {
            self.name_declared(name, Kind::Field);
            if !names.insert(name.text.as_str()) {
                self.error(name.span.start, format!("field '{}' is declared twice", name.text));
                refused = true;
            }
        }
        if refused {
            return None;
        }
        Some(fields.iter().map(|(name, ty)| Field::new(*name, *ty)).collect())
    }
}
