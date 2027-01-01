//! Where each name that a text declares is seen, by the syntax alone: for
//! the names that the compiler does not come to beside an error, and for
//! what can be written where nothing is written yet.

use std::borrow::Cow;

use encantis_core::sema::names::Kind;
use encantis_core::span::Span;
use encantis_core::syntax::ast::*;
use encantis_core::syntax::lexer::{lex, Tok};
use encantis_core::syntax::walk::Part;

/// A name and where it is seen: from where it is declared on, to the end of
/// the block that it is declared in.
#[derive(Clone)]
pub struct Seen<'a> {
    pub name: Cow<'a, Name>,
    pub kind: Kind,
    pub within: Span,
    /// Its type is written where it is declared
    pub typed: bool,
}

/// Every name that a tree declares but the fields, the ones around a place
/// before the ones in it.
pub fn scopes(ast: &Ast, end: u32) -> Vec<Seen<'_>> {
    let mut scopes = Scopes { ast, all: Vec::new() };
    let module = Span::new(0, end);
    for decl in &ast.decls {
        scopes.declared(decl, module);
    }
    for decl in &ast.decls {
        scopes.walk(Part::Decl(decl), module);
    }
    scopes.all
}

/// What a name is where it is used, which the innermost declaration says. (A
/// label is only what a `break` goes to.)
pub fn seen<'a>(scopes: &[Seen<'a>], name: &str, at: u32) -> Option<Seen<'a>> {
    let here = |seen: &&Seen| seen.name.text == name && seen.within.start <= at && at < seen.within.end && seen.kind != Kind::Label;
    let found = scopes.iter().rev().find(here)?;
    // (of two of a name in the module, the first has it)
    let first = |other: &&Seen| found.within.start == 0 && other.within == found.within && other.name.text == name;
    scopes.iter().find(first).or(Some(found)).cloned()
}

struct Scopes<'a> {
    ast: &'a Ast,
    all: Vec<Seen<'a>>,
}

impl<'a> Scopes<'a> {
    fn add(&mut self, name: &'a Name, kind: Kind, within: Span) {
        self.typed(name, kind, within, false);
    }

    fn typed(&mut self, name: &'a Name, kind: Kind, within: Span, typed: bool) {
        self.all.push(Seen { name: Cow::Borrowed(name), kind, within, typed });
    }

    /// What a declaration declares for what is around it.
    fn declared(&mut self, decl: &'a Decl, within: Span) {
        match &decl.kind {
            DeclKind::Export { item, .. } => self.declared(item, within),
            DeclKind::Func(func) => func.name.iter().for_each(|name| self.add(name, Kind::Func, within)),
            DeclKind::TypeFunc(func) => self.add(&func.name, Kind::Type, within),
            DeclKind::Type(decl) => self.add(&decl.name, Kind::Type, within),
            DeclKind::Enum(decl) => {
                self.add(&decl.name, Kind::Type, within);
                decl.variants.iter().for_each(|variant| self.add(&variant.name, Kind::Variant, within));
            }
            DeclKind::Data(data) => self.typed(&data.name, Kind::Data, within, data.ty.is_some()),
            DeclKind::Def { name, .. } => self.add(name, Kind::Def, within),
            DeclKind::Global { pattern, ty, .. } => self.pattern(pattern, Kind::Global, within, ty.is_some()),
            DeclKind::Import(import) => import.items.iter().for_each(|item| match &item.kind {
                ImportKind::Func { name: Some(name), .. } => self.add(name, Kind::Func, within),
                // (it is called by the name in its quotes, where that is one)
                ImportKind::Func { name: None, .. } => {
                    let name = item.quoted();
                    if lex(&name.text).first().is_some_and(|token| token.kind == Tok::Ident && token.span.text(&name.text) == name.text) {
                        self.all.push(Seen { name: Cow::Owned(name), kind: Kind::Func, within, typed: false });
                    }
                }
                ImportKind::TypeFunc { name, .. } | ImportKind::Type(TypeDecl { name, .. }) => self.add(name, Kind::Type, within),
                ImportKind::Global { name, .. } => self.typed(name, Kind::Global, within, true),
                ImportKind::Def { name } => self.add(name, Kind::Def, within),
                ImportKind::Name(name) => {
                    let is_type = name.text.starts_with(|c: char| c.is_ascii_uppercase());
                    self.add(name, if is_type { Kind::Type } else { Kind::Func }, within);
                }
            }),
            DeclKind::Memory { .. } | DeclKind::Test(_) => {}
        }
    }

    fn pattern(&mut self, pattern: &'a Pattern, kind: Kind, within: Span, typed: bool) {
        match &pattern.kind {
            PatternKind::Name(name) => self.typed(name, kind, within, typed),
            PatternKind::Discard => {}
            PatternKind::Tuple(elems) => elems.iter().for_each(|elem| match elem {
                PatternElem::Named { binding, .. } => {
                    binding.iter().for_each(|name| self.typed(name, kind, within, typed));
                }
                PatternElem::Positional(inner) => self.pattern(inner, kind, within, typed),
            }),
        }
    }

    fn params(&mut self, params: &'a [Param], within: Span) {
        for name in params.iter().filter_map(Param::name) {
            self.add(name, Kind::Param, within);
        }
    }

    /// What the pattern of a condition binds in the block that it leads to.
    fn condition(&mut self, cond: &'a Cond, block: BlockId) {
        let Cond::Let { pattern, .. } = cond else { return };
        let within = self.ast.block(block).span;
        match &pattern.kind {
            LetPatternKind::Constructor { elems, .. } => elems.iter().for_each(|elem| match elem {
                LetPatternElem::Named { binding: name, .. } | LetPatternElem::Positional(name) => {
                    name.iter().for_each(|name| self.add(name, Kind::Variable, within))
                }
            }),
            LetPatternKind::Binding(name) => name.iter().for_each(|name| self.add(name, Kind::Variable, within)),
            LetPatternKind::Variant(_) => {}
        }
    }

    /// What a part of the tree declares for what is in it, or after it in the
    /// block around it.
    fn walk(&mut self, part: Part<'a>, block: Span) {
        let ast = self.ast;
        let mut block = block;
        match part {
            Part::Decl(decl) => {
                block = decl.span;
                match &decl.kind {
                    // (what a call gives it is seen in its body, and what a
                    // generic is given in all of it)
                    DeclKind::Func(func) => {
                        let body = match func.body {
                            Body::Block(block) => ast.block(block).span,
                            Body::Arrow(value) => ast.expr(value).span,
                        };
                        let signature = func.sig.params.first().map_or(body, |first| first.span);
                        for param in &func.sig.params {
                            let within = if param.comptime { signature.to(body) } else { body };
                            param.name().into_iter().for_each(|name| self.add(name, Kind::Param, within));
                        }
                        // (the names of its results are variables of a block)
                        let results = func.sig.result.filter(|_| matches!(func.body, Body::Block(_)));
                        if let Some(TypeKind::Composite(results)) = results.map(|result| &ast.ty(result).kind) {
                            let names = results.iter().filter_map(|field| field.name.as_ref());
                            names.for_each(|name| self.typed(name, Kind::Variable, body, true));
                        }
                    }
                    DeclKind::TypeFunc(func) => self.params(&func.params, decl.span),
                    _ => {}
                }
            }
            // (and what an import takes only where it is declared)
            Part::Import(item) => {
                let params = match &item.kind {
                    ImportKind::Func { sig, .. } => &sig.params[..],
                    ImportKind::TypeFunc { params, .. } => params,
                    _ => &[],
                };
                for (param, name) in params.iter().filter_map(|param| Some((param, param.name()?))) {
                    self.add(name, Kind::Param, if param.comptime { item.span } else { name.span });
                }
            }
            Part::Block(inner) => block = inner.span,
            Part::Stmt(stmt) => match &stmt.kind {
                StmtKind::Item(decl) => self.declared(decl, Span::new(decl.span.start, block.end)),
                StmtKind::Let { pattern, ty, .. } => {
                    self.pattern(pattern, Kind::Variable, Span::new(stmt.span.end, block.end), ty.is_some());
                }
                StmtKind::While { cond, body } => self.condition(cond, *body),
                StmtKind::For { index, value, body, .. } => {
                    let names = index.iter().chain([value]).filter_map(|name| name.name.as_ref());
                    names.for_each(|name| self.add(name, Kind::Variable, ast.block(*body).span));
                }
                StmtKind::Loop { label: Some(label), body } | StmtKind::Do { label: Some(label), body } => {
                    self.add(label, Kind::Label, ast.block(*body).span);
                }
                _ => {}
            },
            Part::Expr(Expr { kind: ExprKind::If { branches, .. }, .. }) => {
                branches.iter().for_each(|branch| self.condition(&branch.cond, branch.block));
            }
            _ => {}
        }
        ast.inside(part, &mut |inner| self.walk(inner, block));
    }
}
