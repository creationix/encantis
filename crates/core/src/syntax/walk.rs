//! A walk over the syntax tree, for who asks one thing of all of it: every
//! name that declares, every import, the functions in a body. What each kind
//! of node is made of is said here once.

use super::ast::*;

/// A node of the tree.
#[derive(Clone, Copy, Debug)]
pub enum Part<'a> {
    Decl(&'a Decl),
    Import(&'a ImportItem),
    Param(&'a Param),
    Variant(&'a EnumVariant),
    Field(&'a Field),
    Type(&'a TypeExpr),
    Block(&'a Block),
    Stmt(&'a Stmt),
    Pattern(&'a Pattern),
    LetPattern(&'a LetPattern),
    Expr(&'a Expr),
}

impl Ast {
    /// Every node of the tree, each before what it is made of.
    pub fn every<'a>(&'a self, each: &mut dyn FnMut(Part<'a>)) {
        for decl in &self.decls {
            self.all_of(Part::Decl(decl), each);
        }
    }

    /// A node, and every node in it.
    pub fn all_of<'a>(&'a self, part: Part<'a>, each: &mut dyn FnMut(Part<'a>)) {
        each(part);
        self.inside(part, &mut |inner| self.all_of(inner, each));
    }

    /// The nodes a node is made of, in the order they are written.
    pub fn inside<'a>(&'a self, part: Part<'a>, each: &mut dyn FnMut(Part<'a>)) {
        let ty = |id: &TypeId| Part::Type(self.ty(*id));
        let expr = |id: &ExprId| Part::Expr(self.expr(*id));
        let block = |id: &BlockId| Part::Block(self.block(*id));
        let stmt = |id: &StmtId| Part::Stmt(self.stmt(*id));
        match part {
            Part::Decl(decl) => match &decl.kind {
                DeclKind::Import(import) => import.items.iter().map(Part::Import).for_each(each),
                DeclKind::Export { item, .. } => each(Part::Decl(item)),
                DeclKind::Func(func) => {
                    self.signature(&func.sig, each);
                    match &func.body {
                        Body::Block(body) => each(block(body)),
                        Body::Arrow(value) => each(expr(value)),
                    }
                }
                DeclKind::TypeFunc(func) => {
                    func.params.iter().map(Part::Param).for_each(&mut *each);
                    each(ty(&func.body));
                }
                DeclKind::Type(decl) => each(ty(&decl.ty)),
                DeclKind::Enum(decl) => decl.variants.iter().map(Part::Variant).for_each(each),
                DeclKind::Data(data) => {
                    data.ty.iter().map(ty).chain(data.place.iter().chain([&data.value]).map(expr)).for_each(each);
                }
                DeclKind::Def { value, .. } => each(expr(value)),
                DeclKind::Global { pattern, ty: of, value } => {
                    each(Part::Pattern(pattern));
                    of.iter().map(ty).chain(value.iter().map(expr)).for_each(each);
                }
                DeclKind::Memory { pages } => pages.iter().map(expr).for_each(each),
                DeclKind::Test(test) => test.items.iter().map(stmt).for_each(each),
            },
            Part::Import(item) => match &item.kind {
                ImportKind::Func { sig, .. } => self.signature(sig, each),
                ImportKind::TypeFunc { params, .. } => params.iter().map(Part::Param).for_each(each),
                ImportKind::Global { ty: of, .. } => each(ty(of)),
                ImportKind::Type(decl) => each(ty(&decl.ty)),
                ImportKind::Def { .. } | ImportKind::Name(_) => {}
            },
            Part::Param(param) => {
                if let ParamKind::Value { ty: of, .. } = &param.kind {
                    each(ty(of));
                }
            }
            Part::Variant(variant) => variant.fields.iter().map(Part::Field).for_each(each),
            Part::Field(field) => each(ty(&field.ty)),
            Part::Type(of) => match &of.kind {
                TypeKind::Prim { bound: Some(Bound::Number(bound) | Bound::Expr(bound)), .. } => each(expr(bound)),
                TypeKind::Prim { .. } | TypeKind::Named(_) => {}
                TypeKind::Apply { args, .. } => args.iter().for_each(|arg| match arg {
                    TypeArg::Type(arg) => each(ty(arg)),
                    TypeArg::Value(arg) => each(expr(arg)),
                }),
                TypeKind::Optional(to) | TypeKind::Pointer { to, .. } | TypeKind::ManyPointer { to, .. } => each(ty(to)),
                TypeKind::Slice { of, .. } => each(ty(of)),
                TypeKind::Array { len, of, .. } => {
                    if let ArrayLen::Expr(len) = len {
                        each(expr(len));
                    }
                    each(ty(of));
                }
                TypeKind::Composite(fields) => fields.iter().map(Part::Field).for_each(each),
                TypeKind::Func { param, result } => [param, result].into_iter().map(ty).for_each(each),
            },
            Part::Block(block) => block.stmts.iter().map(stmt).for_each(each),
            Part::Stmt(of) => match &of.kind {
                StmtKind::Item(decl) => each(Part::Decl(decl)),
                StmtKind::Let { pattern, ty: of, value } => {
                    each(Part::Pattern(pattern));
                    of.iter().map(ty).chain(value.iter().map(expr)).for_each(each);
                }
                StmtKind::While { cond, body } => {
                    self.condition(cond, each);
                    each(block(body));
                }
                StmtKind::For { iter, body, .. } => {
                    each(expr(iter));
                    each(block(body));
                }
                StmtKind::Loop { body, .. } | StmtKind::Do { body, .. } => each(block(body)),
                StmtKind::Return { value, when } => value.iter().chain(when).map(expr).for_each(each),
                StmtKind::Break { when, .. } | StmtKind::Continue { when, .. } => when.iter().map(expr).for_each(each),
                StmtKind::Defer(value) | StmtKind::Assert(value) | StmtKind::Expr(value) => each(expr(value)),
                StmtKind::PatternAssign { pattern, value } => {
                    each(Part::Pattern(pattern));
                    each(expr(value));
                }
                StmtKind::Assign { target, value, .. } => [target, value].into_iter().map(expr).for_each(each),
            },
            Part::Pattern(pattern) => {
                if let PatternKind::Tuple(elems) = &pattern.kind {
                    for elem in elems {
                        if let PatternElem::Positional(inner) = elem {
                            each(Part::Pattern(inner));
                        }
                    }
                }
            }
            Part::LetPattern(_) => {}
            Part::Expr(of) => match &of.kind {
                ExprKind::Int { .. }
                | ExprKind::Float(_)
                | ExprKind::Str(_)
                | ExprKind::Codepoint(_)
                | ExprKind::Bool(_)
                | ExprKind::None
                | ExprKind::Ident(_)
                | ExprKind::TypeName(_)
                | ExprKind::Unit => {}
                ExprKind::Paren(inner) | ExprKind::Deref(inner) => each(expr(inner)),
                ExprKind::Tuple(args) => args.iter().filter_map(|arg| arg.value.as_ref()).map(expr).for_each(each),
                ExprKind::Array(parts) => parts.iter().map(expr).for_each(each),
                ExprKind::Repeat { value, count } => [value, count].into_iter().map(expr).for_each(each),
                ExprKind::Sizeof(of) | ExprKind::Type(of) => each(ty(of)),
                ExprKind::Unary { operand, .. } => each(expr(operand)),
                ExprKind::Binary { lhs, rhs, .. } => [lhs, rhs].into_iter().map(expr).for_each(each),
                ExprKind::Cast { expr: value, ty: to, .. } | ExprKind::Annotation { expr: value, ty: to } => {
                    each(expr(value));
                    each(ty(to));
                }
                ExprKind::Call { callee, args } => {
                    each(expr(callee));
                    args.iter().filter_map(|arg| arg.value.as_ref()).map(expr).for_each(each);
                }
                ExprKind::Field { expr: value, .. } | ExprKind::TupleIndex { expr: value, .. } | ExprKind::Pun { expr: value, .. } => {
                    each(expr(value));
                }
                ExprKind::Index { expr: value, index } => [value, index].into_iter().map(expr).for_each(each),
                ExprKind::Range { expr: value, from, to } => [value].into_iter().chain(from).chain(to).map(expr).for_each(each),
                ExprKind::If { branches, else_block } => {
                    for branch in branches {
                        self.condition(&branch.cond, each);
                        each(block(&branch.block));
                    }
                    else_block.iter().map(block).for_each(each);
                }
            },
        }
    }

    fn signature<'a>(&'a self, sig: &'a FuncSig, each: &mut dyn FnMut(Part<'a>)) {
        sig.params.iter().map(Part::Param).for_each(&mut *each);
        sig.result.iter().map(|result| Part::Type(self.ty(*result))).for_each(each);
    }

    fn condition<'a>(&'a self, cond: &'a Cond, each: &mut dyn FnMut(Part<'a>)) {
        match cond {
            Cond::Expr(value) => each(Part::Expr(self.expr(*value))),
            Cond::Let { pattern, value, .. } => {
                each(Part::LetPattern(pattern));
                each(Part::Expr(self.expr(*value)));
            }
        }
    }
}
