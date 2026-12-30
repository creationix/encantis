//! What the statements after a `let` read of its variable.
//!
//! A slice variable that a `let` gives a range is two registers, and what
//! the range computes first (its base, a bound kept in a local) is written
//! before them. Where nothing after the `let` reads the variable whole, the
//! two registers are set one by one from what was kept; where something
//! does, the range is one value, taken off the stack. Which it is is read
//! from the syntax of the block, and decides no error: only how the `let`
//! is written out.

use super::check::Checker;
use super::hir::Reads;
use crate::syntax::ast::{self, Ast, Body, Cond, DeclKind, ExprId, ExprKind, PatternElem, PatternKind, StmtId, StmtKind};

impl Checker<'_> {
    /// What the statements after the one being checked, in its block, read
    /// of a variable.
    pub(super) fn reads_after(&self, name: &str) -> Reads {
        let scan = Scan { ast: self.ast, name };
        self.after().iter().map(|&stmt| scan.stmt(stmt)).max().unwrap_or(Reads::None)
    }

    /// What the statements of a block read of a variable: of the name that
    /// an `if let` binds, its branch.
    pub(super) fn reads_in(&self, block: ast::BlockId, name: &str) -> Reads {
        Scan { ast: self.ast, name }.block(block)
    }
}

struct Scan<'a> {
    ast: &'a Ast,
    name: &'a str,
}

impl Scan<'_> {
    fn is(&self, e: ExprId) -> bool {
        match &self.ast.expr(e).kind {
            ExprKind::Paren(inner) => self.is(*inner),
            ExprKind::Ident(name) => name.text == self.name,
            _ => false,
        }
    }

    fn named(&self, name: &ast::Name) -> Reads {
        if name.text == self.name {
            Reads::All
        } else {
            Reads::None
        }
    }

    fn block(&self, block: ast::BlockId) -> Reads {
        self.ast.block(block).stmts.iter().map(|&stmt| self.stmt(stmt)).max().unwrap_or(Reads::None)
    }

    fn all<I: IntoIterator<Item = ExprId>>(&self, exprs: I) -> Reads {
        exprs.into_iter().map(|e| self.expr(e)).max().unwrap_or(Reads::None)
    }

    fn pattern(&self, pattern: &ast::Pattern) -> Reads {
        match &pattern.kind {
            PatternKind::Name(name) => self.named(name),
            PatternKind::Discard => Reads::None,
            PatternKind::Tuple(elems) => elems
                .iter()
                .map(|elem| match elem {
                    PatternElem::Named { field, binding } => self.named(binding.as_ref().unwrap_or(field)),
                    PatternElem::Positional(inner) => self.pattern(inner),
                })
                .max()
                .unwrap_or(Reads::None),
        }
    }

    fn cond(&self, cond: &Cond) -> Reads {
        match cond {
            Cond::Expr(e) | Cond::Let { value: e, .. } => self.expr(*e),
        }
    }

    fn body(&self, body: &Body) -> Reads {
        match body {
            Body::Block(block) => self.block(*block),
            Body::Arrow(value) => self.expr(*value),
        }
    }

    fn stmt(&self, id: StmtId) -> Reads {
        match &self.ast.stmt(id).kind {
            StmtKind::Item(decl) => match &decl.kind {
                DeclKind::Func(f) => self.body(&f.body),
                DeclKind::Def { value, .. } => self.expr(*value),
                DeclKind::Test(test) => test.items.iter().map(|&stmt| self.stmt(stmt)).max().unwrap_or(Reads::None),
                _ => Reads::None,
            },
            StmtKind::Let { pattern, value, .. } => self.pattern(pattern).max(self.all(*value)),
            StmtKind::While { cond, body } => self.cond(cond).max(self.block(*body)),
            StmtKind::For { iter, body, .. } => {
                let over = if self.is(*iter) { Reads::Loops } else { self.expr(*iter) };
                over.max(self.block(*body))
            }
            StmtKind::Loop { body, .. } | StmtKind::Do { body, .. } => self.block(*body),
            StmtKind::Return { value, when } => self.all(value.iter().chain(when.iter()).copied()),
            StmtKind::Break { when, .. } | StmtKind::Continue { when, .. } => self.all(*when),
            StmtKind::Defer(e) | StmtKind::Assert(e) | StmtKind::Expr(e) => self.expr(*e),
            StmtKind::PatternAssign { pattern, value } => self.pattern(pattern).max(self.expr(*value)),
            StmtKind::Assign { target, value, .. } => {
                // (a length that is assigned shows elements past the range's)
                let measured = match &self.ast.expr(*target).kind {
                    ExprKind::Field { expr, name } => name.text == "len" && self.is(*expr),
                    _ => false,
                };
                if measured {
                    Reads::All
                } else {
                    self.expr(*target).max(self.expr(*value))
                }
            }
        }
    }

    fn expr(&self, id: ExprId) -> Reads {
        match &self.ast.expr(id).kind {
            ExprKind::Int { .. }
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Codepoint(_)
            | ExprKind::Bool(_)
            | ExprKind::None
            | ExprKind::TypeName(_)
            | ExprKind::Unit
            | ExprKind::Sizeof(_)
            | ExprKind::Type(_) => Reads::None,
            ExprKind::Ident(name) => self.named(name),
            ExprKind::Paren(inner) | ExprKind::Deref(inner) => self.expr(*inner),
            ExprKind::Tuple(args) => self.args(args),
            ExprKind::Array(elements) => self.all(elements.iter().copied()),
            ExprKind::Repeat { value, count } => self.expr(*value).max(self.expr(*count)),
            ExprKind::Unary { operand: expr, .. }
            | ExprKind::Cast { expr, .. }
            | ExprKind::Annotation { expr, .. }
            | ExprKind::TupleIndex { expr, .. }
            | ExprKind::Pun { expr, .. } => self.expr(*expr),
            ExprKind::Binary { lhs, rhs, .. } => self.expr(*lhs).max(self.expr(*rhs)),
            ExprKind::Call { callee, args } => self.expr(*callee).max(self.args(args)),
            // (its length, and an element of it)
            ExprKind::Field { expr, name } if name.text == "len" && self.is(*expr) => Reads::Elements,
            ExprKind::Field { expr, .. } => self.expr(*expr),
            ExprKind::Index { expr, index } => {
                let of = if self.is(*expr) { Reads::Elements } else { self.expr(*expr) };
                of.max(self.expr(*index))
            }
            ExprKind::Range { expr, from, to } => self.expr(*expr).max(self.all(from.iter().chain(to.iter()).copied())),
            ExprKind::If { branches, else_block } => branches
                .iter()
                .map(|branch| self.cond(&branch.cond).max(self.block(branch.block)))
                .chain(else_block.iter().map(|&block| self.block(block)))
                .max()
                .unwrap_or(Reads::None),
        }
    }

    fn args(&self, args: &[ast::Arg]) -> Reads {
        args.iter()
            .map(|arg| match (arg.value, &arg.name) {
                (Some(value), _) => self.expr(value),
                // (`(xs:)` is the variable)
                (None, Some(name)) => self.named(name),
                (None, None) => Reads::None,
            })
            .max()
            .unwrap_or(Reads::None)
    }
}
