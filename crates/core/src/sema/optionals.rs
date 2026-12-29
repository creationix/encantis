//! Optionals (reference 2.5, Optional Types): `?*T`, `?[]T`, `none`, `??`
//! and `if let name = value`.
//!
//! An optional is of a pointer or a slice, and those lie in memory, which
//! this compiler has not yet. So no type here has a `none`, and what is
//! built is what the reference says of a program that writes one all the
//! same: each function below is the place where the rule with pointers
//! goes (docs/design/rust-compiler.md, Optionals).
//!
//! - `optional_type`: `?Name` is the optional of the pointer or slice the
//!   name names, and of anything else an error.
//! - `none_to`: a `none` takes its type from the place it is given to,
//!   which has to be an optional.
//! - `none_alone`: a `none` that is given to nothing has no type.
//! - `none_compared`: `x == none` asks whether an optional is none.
//! - `coalesce`: `x ?? y` is `x`, or `y` where `x` is none.
//!
//! A `none` is looked for where it is written (`written_none`), before the
//! expression is inferred: it has no type of its own to infer.

use super::check::{Checker, Symbol, TypeState};
use super::expr::Taken;
use super::hir::{Expr, ExprKind, Ty};
use super::types::TyId;
use crate::span::Span;
use crate::syntax::ast::{self, BinOp, ExprId};

impl<'a> Checker<'a> {
    /// Where an expression is the literal `none`, in parentheses or not.
    pub fn written_none(&self, mut e: ExprId) -> Option<u32> {
        loop {
            match &self.ast.expr(e).kind {
                ast::ExprKind::Paren(inner) => e = *inner,
                ast::ExprKind::None => return Some(self.ast.expr(e).span.start),
                _ => return None,
            }
        }
    }

    /// `?T`: only a pointer or a slice has a none, and `?` is written
    /// before one or before a name. A name of anything else says so.
    pub fn optional_type(&mut self, of: ast::TypeId, span: Span) -> TyId {
        let written = self.ast.ty(of);
        match &written.kind {
            ast::TypeKind::Named(name) => {
                // (the type that is being declared is no pointer, whatever it is)
                let symbol = self.by_name.get(&name.text).map(|&i| self.symbols[i].1);
                let own = matches!(symbol, Some(Symbol::Type(id)) if matches!(self.type_decls[id], TypeState::Busy(..)));
                // (a name that names no type says that, and no more)
                if own || self.named_type(name) != TyId::ERROR {
                    self.error(span.start, format!("cannot make {} optional: only a pointer or a slice has a none", name.text));
                }
            }
            ast::TypeKind::Slice { .. } => self.unsupported(span, "an optional slice"),
            ast::TypeKind::Apply { .. } => self.unsupported(span, "an optional generic type"),
            _ => self.unsupported(span, "an optional pointer"),
        }
        TyId::ERROR
    }

    /// `none` given to a place of a type: only an optional has a none.
    /// `at`: where the `none` is written.
    pub fn none_to(&mut self, at: u32, span: Span, want: TyId, prefix: &str) -> Expr {
        // (a place of a refused type has said what is wrong with it)
        if want != TyId::ERROR {
            let to = self.show(want);
            self.error(at, format!("{prefix}cannot assign none to {to}: only an optional (?*T, ?[]T) has a none"));
        }
        Expr::error(span)
    }

    /// `none` where nothing gives it a type: an operand, a condition, the
    /// value of a `let` that writes no type.
    pub fn none_alone(&mut self, span: Span) -> Expr {
        self.error(span.start, "none takes its type from where it is used: give it one, as in let p: ?*u8 = none");
        Expr::error(span)
    }

    /// A part of a literal, or the value of a branch. A `none` there takes
    /// the type the other values settle on, and has no say in it: that
    /// type is an optional where the program is right, so it waits for one.
    pub fn part_with(&mut self, e: ExprId, layout: Option<TyId>) -> Expr {
        if self.written_none(e).is_some() {
            let span = self.ast.expr(e).span;
            self.unsupported(span, "none beside other values");
            return Expr::error(span);
        }
        self.infer_with(e, layout)
    }

    /// `x == none`, `none != x`: whether an optional is none. What is no
    /// optional is never none, and two nones compare nothing.
    pub fn none_compared(&mut self, op: BinOp, lhs: ExprId, rhs: ExprId, span: Span) -> Expr {
        let refused = Expr { kind: ExprKind::Error, ty: Ty::Is(TyId::BOOL), span };
        let (left, right) = (self.written_none(lhs), self.written_none(rhs));
        if left.is_some() && right.is_some() {
            self.error(span.start, "none == none compares nothing: compare an optional with none");
            return refused;
        }
        let other = self.infer(if left.is_some() { rhs } else { lhs });
        if other.is_error() {
            return refused;
        }
        let shown = self.show_ty(&other.ty);
        let (a, b) = if left.is_some() { ("none", shown.as_str()) } else { (shown.as_str(), "none") };
        self.error(span.start, format!("'{}' cannot be applied to {a} and {b}: {shown} is no optional, and is never none", op.text()));
        refused
    }

    /// `x ?? y`: the value of an optional, or `y` where it is none. `y` is
    /// held to the type of `x`. Of an `x` that is no optional it is `x`,
    /// once that is said.
    pub fn coalesce(&mut self, lhs: ExprId, rhs: ExprId, span: Span) -> Expr {
        // (an index that is checked where it runs is one into memory)
        if matches!(super::check::ungrouped(self.ast, lhs), ast::ExprKind::Index { .. }) {
            self.unsupported(span, "?? on an index");
            return Expr::error(span);
        }
        let value = self.infer(lhs);
        if value.is_error() {
            self.infer(rhs);
            return Expr::error(span);
        }
        self.error(span.start, "?? requires an optional expression or bounds-checked index");
        let mut value = self.defaulted(value, Taken::Nothing);
        if !value.is_error() {
            let fallback = self.check_to(rhs, value.ty(), "");
            if fallback.is_error() {
                return Expr::error(span);
            }
        }
        value.span = span;
        value
    }
}
