//! From the syntax tree to items and bodies (`hir`): names of variables
//! resolved, a `-` before a number literal made part of it, and every
//! construct the new compiler does not have yet marked as such.
//!
//! A chain of binary operators is a left spine as long as the source makes
//! it; it is walked with a loop, so no recursion here is deeper than the
//! nesting of brackets and blocks (at most 128).

use std::sync::Arc;

use ents_syntax::ast::{self, AstNode};
use ents_syntax::kind::SyntaxKind::{self, *};
use ents_syntax::{SyntaxNode, TextRange};
use rustc_hash::FxHashMap;

use crate::hir::*;
use crate::konst::{self, FloatConst};

/// The items of a module, and the problems found reading them
pub fn module_items(file: &ast::SourceFile) -> ModuleItems {
    let mut items = ModuleItems::default();
    for decl in file.decls() {
        item(&mut items, decl, Scope::Module, None);
    }
    items
}

fn name_of(n: Option<ast::Name>) -> (Option<Name>, TextRange) {
    match n {
        Some(n) => {
            let text = n.text();
            let range = n.token().map(|t| t.text_range()).unwrap_or_else(|| n.syntax().text_range());
            ((!text.is_empty()).then(|| Arc::from(text.as_str())), range)
        }
        None => (None, TextRange::default()),
    }
}

/// The text of a string literal token, unquoted
fn unquote(token: &ents_syntax::SyntaxToken) -> String {
    String::from_utf8_lossy(&konst::parse_string(token.text())).into_owned()
}

fn item(items: &mut ModuleItems, decl: ast::Decl, scope: Scope, export: Option<(Option<Name>, TextRange)>) {
    match decl {
        ast::Decl::FuncDecl(f) => {
            let func = func_item(&f, scope, export);
            items.funcs.push(func);
        }
        ast::Decl::ExportDecl(e) => {
            let given = e.name_token().map(|t| (Some(Arc::from(unquote(&t).as_str())), t.text_range()));
            let range = e.syntax().text_range();
            let export = Some(given.unwrap_or((None, range)));
            if let Some(f) = e.func() {
                item(items, ast::Decl::FuncDecl(f), scope, export);
            } else if let Some(g) = e.global() {
                item(items, ast::Decl::GlobalDecl(g), scope, export);
            } else if let Some(m) = e.memory() {
                item(items, ast::Decl::MemoryDecl(m), scope, export);
            }
        }
        ast::Decl::GlobalDecl(g) => {
            let range = g.syntax().text_range();
            let (name, name_range, destructures) = match g.pat() {
                Some(ast::Pat::IdentPat(p)) => {
                    let (n, r) = name_of(p.name());
                    (n, r, false)
                }
                Some(p) => (None, p.syntax().text_range(), true),
                None => (None, range, false),
            };
            let export = export.map(|(n, r)| (n.or_else(|| name.clone()).unwrap_or_else(|| Arc::from("")), r));
            let ty = g.ty().map(|t| typed(&t));
            let value = g.value().map(|v| {
                let mut b = BodyLower::new();
                let root = b.expr(&v);
                b.body.root = Some(Root::Expr(root));
                (b.body, b.map)
            });
            items.globals.push(GlobalItem { name, name_range, range, export, ty, value, destructures });
        }
        ast::Decl::DefDecl(d) => {
            let (name, name_range) = name_of(d.name());
            let Some(name) = name else { return };
            let ty = d.ty().map(|t| typed(&t));
            let mut b = BodyLower::new();
            match d.value() {
                Some(v) => {
                    let root = b.expr(&v);
                    b.body.root = Some(Root::Expr(root));
                }
                None => {
                    let root = b.alloc(Expr::Missing, d.syntax().text_range());
                    b.body.root = Some(Root::Expr(root));
                }
            }
            items.defs.push(DefItem { name, name_range, ty, value: b.body, map: b.map, scope });
        }
        ast::Decl::MemoryDecl(m) => {
            let numbers: Vec<Option<u64>> = m.numbers().iter().map(|t| konst::parse_int(t.text()).and_then(|v| u64::try_from(v).ok())).collect();
            let export = export.map(|(n, r)| (n.unwrap_or_else(|| Arc::from("memory")), r));
            items.memory = Some(MemoryItem {
                min: numbers.first().copied().flatten(),
                max: numbers.get(1).copied().flatten(),
                export,
                range: m.syntax().text_range(),
            });
        }
        ast::Decl::TestDecl(t) => test_item(items, &t, None),
        ast::Decl::ImportDecl(d) => unsupported(items, "an import", d.syntax()),
        ast::Decl::TypeFuncDecl(d) => unsupported(items, "a generic type", d.syntax()),
        ast::Decl::TypeDecl(d) => unsupported(items, "a type declaration", d.syntax()),
        ast::Decl::EnumDecl(d) => unsupported(items, "an enum", d.syntax()),
        ast::Decl::DataDecl(d) => unsupported(items, "data", d.syntax()),
    }
}

fn unsupported(items: &mut ModuleItems, what: &'static str, node: &SyntaxNode) {
    items.unsupported.push(Unsupported { what, range: node.text_range() });
}

fn test_item(items: &mut ModuleItems, t: &ast::TestDecl, parent: Option<TestId>) {
    let id = TestId(items.tests.len() as u32);
    let (name, name_range) = match t.name_token() {
        Some(tok) => (Some(unquote(&tok)), tok.text_range()),
        None => (None, t.syntax().text_range()),
    };
    let mut path = parent.map(|p| items.tests[p.index()].path.clone()).unwrap_or_default();
    path.push(name.clone().unwrap_or_default());
    items.tests.push(TestItem {
        name,
        name_range,
        range: t.syntax().text_range(),
        parent,
        children: Vec::new(),
        body: Body::default(),
        map: BodySourceMap::default(),
        has_statements: false,
        path,
    });
    if let Some(p) = parent {
        items.tests[p.index()].children.push(id);
    }
    let mut b = BodyLower::new();
    let mut block = Block::default();
    let mut has_statements = false;
    if let Some(body) = t.body() {
        for it in body.items() {
            match it {
                ast::TestItem::FuncDecl(f) => item(items, ast::Decl::FuncDecl(f), Scope::Test(id), None),
                ast::TestItem::DefDecl(d) => item(items, ast::Decl::DefDecl(d), Scope::Test(id), None),
                ast::TestItem::TestDecl(t) => test_item(items, &t, Some(id)),
                ast::TestItem::ImportDecl(d) => unsupported(items, "an import in a test", d.syntax()),
                ast::TestItem::DataDecl(d) => unsupported(items, "data in a test", d.syntax()),
                other => {
                    has_statements = true;
                    if let Some(s) = ast::Stmt::cast(other.syntax().clone()) {
                        b.stmts_into(&mut block, std::iter::once(s));
                    }
                }
            }
        }
    }
    b.body.root = Some(Root::Block(block));
    let test = &mut items.tests[id.index()];
    test.body = b.body;
    test.map = b.map;
    test.has_statements = has_statements;
}

fn func_item(f: &ast::FuncDecl, scope: Scope, export: Option<(Option<Name>, TextRange)>) -> FuncItem {
    let (name, name_range) = name_of(f.name());
    let range = f.syntax().text_range();
    let export = export.map(|(n, r)| (n.or_else(|| name.clone()).unwrap_or_else(|| Arc::from("")), r));
    let mut b = BodyLower::new();
    let mut params = Vec::new();
    if let Some(list) = f.params() {
        for p in list.params() {
            let (pname, prange) = name_of(p.name());
            let ty = match p.ty() {
                Some(t) => typed(&t),
                None if p.is_type_param() => Typed { ty: TypeRef::Unsupported("a type parameter"), range: p.syntax().text_range() },
                None => Typed { ty: TypeRef::Missing, range: p.syntax().text_range() },
            };
            let local = b.declare(pname.clone().unwrap_or_else(|| Arc::from("")), LocalKind::Param, None, prange, pname.is_some());
            b.body.params.push(local);
            params.push(Param { name: pname, comptime: p.is_comptime(), ty, range: p.syntax().text_range() });
        }
    } else if let Some(t) = f.syntax().children().find_map(ast::Type::cast) {
        // `func ignore i32 -> i32`: one parameter without a name
        let local = b.declare(Arc::from(""), LocalKind::Param, None, t.syntax().text_range(), false);
        b.body.params.push(local);
        params.push(Param { name: None, comptime: false, ty: typed(&t), range: t.syntax().text_range() });
    }
    let results = match f.ret_type() {
        None => Results::None,
        Some(ast::Type::TupleType(t)) => {
            let fields: Vec<ast::Field> = t.fields().collect();
            if fields.is_empty() {
                Results::None
            } else if fields.len() == 1 && fields[0].name().is_none() {
                match fields[0].ty() {
                    Some(inner) => Results::One(typed(&inner)),
                    None => Results::One(Typed { ty: TypeRef::Missing, range: t.syntax().text_range() }),
                }
            } else if fields.iter().all(|f| f.name().is_some()) {
                let mut named = Vec::new();
                for field in &fields {
                    let (n, r) = name_of(field.name());
                    let ty = field.ty().map(|t| typed(&t)).unwrap_or(Typed { ty: TypeRef::Missing, range: r });
                    let n = n.unwrap_or_else(|| Arc::from(""));
                    // A result named like a parameter is that parameter
                    let local = match b.scope.get(&n) {
                        Some(&l) if b.body.local(l).kind == LocalKind::Param => l,
                        _ => b.declare(n.clone(), LocalKind::Result, None, r, true),
                    };
                    b.body.results.push(local);
                    named.push((n, ty));
                }
                Results::Named(named)
            } else {
                Results::Several(fields.iter().map(|f| f.ty().map(|t| typed(&t)).unwrap_or(Typed { ty: TypeRef::Missing, range: f.syntax().text_range() })).collect())
            }
        }
        Some(t) => Results::One(typed(&t)),
    };
    match f.body() {
        Some(ast::Body::Block(block)) => {
            let block = b.block(&block);
            b.body.root = Some(Root::Block(block));
        }
        Some(ast::Body::ArrowBody(arrow)) => {
            let e = b.opt_expr(arrow.expr(), arrow.syntax().text_range());
            b.body.root = Some(Root::Expr(e));
        }
        None => b.body.root = Some(Root::None),
    }
    FuncItem { name, name_range, range, export, params, results, body: b.body, map: b.map, scope }
}

/// A type as written
pub fn type_ref(t: &ast::Type) -> TypeRef {
    match t {
        ast::Type::PrimitiveType(p) => TypeRef::Primitive(Arc::from(p.text().as_str())),
        ast::Type::NamedType(n) => TypeRef::Named(Arc::from(n.text().as_str())),
        ast::Type::TupleType(t) => TypeRef::Tuple(
            t.fields()
                .map(|f| {
                    let name = f.name().map(|n| Arc::from(n.text().as_str()));
                    (name, f.ty().map(|t| type_ref(&t)).unwrap_or(TypeRef::Missing))
                })
                .collect(),
        ),
        ast::Type::RangedType(_) => TypeRef::Unsupported("a ranged integer type"),
        ast::Type::PointerType(_) => TypeRef::Unsupported("a pointer type"),
        ast::Type::ManyPointerType(_) => TypeRef::Unsupported("a many-pointer type"),
        ast::Type::SliceType(_) => TypeRef::Unsupported("a slice type"),
        ast::Type::OptionalType(_) => TypeRef::Unsupported("an optional type"),
        ast::Type::ArrayType(_) => TypeRef::Unsupported("an array type"),
        ast::Type::FuncType(_) => TypeRef::Unsupported("a function type"),
        ast::Type::ComptimeType(_) => TypeRef::Unsupported("a comptime type"),
        ast::Type::HostType(_) => TypeRef::Unsupported("a host type"),
        ast::Type::TypeApply(_) => TypeRef::Unsupported("a generic type"),
        ast::Type::BoundaryType(_) => TypeRef::Unsupported("a boundary type"),
    }
}

fn typed(t: &ast::Type) -> Typed {
    Typed { ty: type_ref(t), range: t.syntax().text_range() }
}

fn bin_op(kind: SyntaxKind) -> Option<BinOp> {
    Some(match kind {
        PLUS => BinOp::Add,
        MINUS => BinOp::Sub,
        STAR => BinOp::Mul,
        SLASH => BinOp::Div,
        PERCENT => BinOp::Rem,
        PLUS_PIPE => BinOp::SatAdd,
        MINUS_PIPE => BinOp::SatSub,
        STAR_PIPE => BinOp::SatMul,
        AMP => BinOp::And,
        PIPE => BinOp::Or,
        CARET => BinOp::Xor,
        SHL => BinOp::Shl,
        SHR => BinOp::Shr,
        ROTL => BinOp::Rotl,
        ROTR => BinOp::Rotr,
        EQ2 => BinOp::Eq,
        NEQ => BinOp::Ne,
        LT => BinOp::Lt,
        LTEQ => BinOp::Le,
        GT => BinOp::Gt,
        GTEQ => BinOp::Ge,
        AMP2 => BinOp::LogicAnd,
        PIPE2 => BinOp::LogicOr,
        QUESTION2 => BinOp::Coalesce,
        _ => return None,
    })
}

struct BodyLower {
    body: Body,
    map: BodySourceMap,
    /// The variables seen, by name: a `let` is seen to its function's end
    scope: FxHashMap<Name, LocalId>,
}

impl BodyLower {
    fn new() -> BodyLower {
        BodyLower { body: Body::default(), map: BodySourceMap::default(), scope: FxHashMap::default() }
    }

    fn alloc(&mut self, e: Expr, range: TextRange) -> ExprId {
        let id = ExprId(self.body.exprs.len() as u32);
        self.body.exprs.push(e);
        self.map.exprs.push(range);
        id
    }

    fn alloc_stmt(&mut self, s: Stmt, range: TextRange) -> StmtId {
        let id = StmtId(self.body.stmts.len() as u32);
        self.body.stmts.push(s);
        self.map.stmts.push(range);
        id
    }

    fn alloc_type(&mut self, t: &ast::Type) -> TypeRefId {
        let id = TypeRefId(self.body.types.len() as u32);
        self.body.types.push(type_ref(t));
        self.map.types.push(t.syntax().text_range());
        id
    }

    fn opt_type(&mut self, t: Option<ast::Type>, at: TextRange) -> TypeRefId {
        match t {
            Some(t) => self.alloc_type(&t),
            None => {
                let id = TypeRefId(self.body.types.len() as u32);
                self.body.types.push(TypeRef::Missing);
                self.map.types.push(at);
                id
            }
        }
    }

    /// A variable declared: seen by its name from here on, unless the name
    /// is taken, which is a problem said at the name
    fn declare(&mut self, name: Name, kind: LocalKind, ty: Option<TypeRefId>, range: TextRange, seen: bool) -> LocalId {
        let id = LocalId(self.body.locals.len() as u32);
        self.body.locals.push(Local { name: name.clone(), kind, ty });
        self.map.locals.push(range);
        if seen {
            match self.scope.get(&name) {
                Some(&first) => self.body.problems.push(Problem {
                    site: Site::Local(id),
                    message: format!("'{name}' is already declared in this scope"),
                    first: Some(Site::Local(first)),
                }),
                None => {
                    self.scope.insert(name, id);
                }
            }
        }
        id
    }

    fn block(&mut self, b: &ast::Block) -> Block {
        let mut block = Block::default();
        self.stmts_into(&mut block, b.stmts());
        block
    }

    fn branch(&mut self, b: Option<ast::Body>, _at: TextRange) -> Branch {
        match b {
            Some(ast::Body::Block(block)) => Branch::Block(self.block(&block)),
            Some(ast::Body::ArrowBody(arrow)) => Branch::Expr(self.opt_expr(arrow.expr(), arrow.syntax().text_range())),
            None => Branch::Block(Block::default()),
        }
    }

    fn stmts_into(&mut self, block: &mut Block, stmts: impl Iterator<Item = ast::Stmt>) {
        for s in stmts {
            let id = self.stmt(&s);
            block.stmts.push(id);
        }
    }

    fn stmt(&mut self, s: &ast::Stmt) -> StmtId {
        let range = s.syntax().text_range();
        let stmt = match s {
            ast::Stmt::LetStmt(l) => {
                let ty = l.ty().map(|t| self.alloc_type(&t));
                // The value is read before the names it declares are seen
                let value = l.value().map(|v| self.expr(&v));
                let mut locals = Vec::new();
                match l.pat() {
                    Some(ast::Pat::IdentPat(p)) => {
                        let (n, r) = name_of(p.name());
                        if let Some(n) = n {
                            locals.push(self.declare(n, LocalKind::Let, ty, r, true));
                        }
                    }
                    Some(ast::Pat::MultiPat(m)) => {
                        for name in m.names() {
                            let (n, r) = name_of(Some(name));
                            if let Some(n) = n {
                                locals.push(self.declare(n, LocalKind::Let, None, r, true));
                            }
                        }
                    }
                    Some(_) => return self.alloc_stmt(Stmt::Unsupported("a let that destructures"), range),
                    None => {}
                }
                Stmt::Let { locals, ty, value }
            }
            ast::Stmt::SetStmt(set) => {
                let value = self.opt_expr(set.value(), range);
                let mut targets = Vec::new();
                match set.pat() {
                    Some(ast::Pat::MultiPat(m)) => {
                        for name in m.names() {
                            let r = name.syntax().text_range();
                            targets.push(self.name_ref(&name.text(), r));
                        }
                    }
                    Some(ast::Pat::IdentPat(p)) => {
                        if let Some(name) = p.name() {
                            let r = name.syntax().text_range();
                            targets.push(self.name_ref(&name.text(), r));
                        }
                    }
                    _ => return self.alloc_stmt(Stmt::Unsupported("a set that destructures"), range),
                }
                Stmt::Set { targets, value }
            }
            ast::Stmt::AssignStmt(a) => {
                let target = self.opt_expr(a.lhs(), range);
                let value = self.opt_expr(a.rhs(), range);
                let op = a.op().and_then(|t| t.kind().compound_op()).and_then(bin_op);
                Stmt::Assign { target, op, value }
            }
            ast::Stmt::ExprStmt(e) => Stmt::Expr(self.opt_expr(e.expr(), range)),
            ast::Stmt::WhileStmt(w) => {
                let cond = self.opt_expr(w.cond(), range);
                let body = self.branch(w.body(), range);
                Stmt::While { cond, body }
            }
            ast::Stmt::LoopStmt(l) => Stmt::Loop { body: self.branch(l.body(), range) },
            ast::Stmt::ReturnStmt(r) => {
                let value = r.value().map(|v| self.expr(&v));
                let when = r.when().map(|w| self.expr(&w));
                Stmt::Return { value, when }
            }
            ast::Stmt::BreakStmt(b) => Stmt::Break { when: b.when().map(|w| self.expr(&w)) },
            ast::Stmt::ContinueStmt(c) => Stmt::Continue { when: c.when().map(|w| self.expr(&w)) },
            ast::Stmt::AssertStmt(a) => Stmt::Assert(self.opt_expr(a.expr(), range)),
            ast::Stmt::DeferStmt(_) => Stmt::Unsupported("defer"),
            ast::Stmt::ForStmt(_) => Stmt::Unsupported("a for loop"),
            ast::Stmt::FuncDecl(_) => Stmt::Unsupported("a nested function"),
        };
        self.alloc_stmt(stmt, range)
    }

    fn name_ref(&mut self, name: &str, range: TextRange) -> ExprId {
        let e = match self.scope.get(name) {
            Some(&l) => Expr::Local(l),
            None => Expr::Name(Arc::from(name)),
        };
        self.alloc(e, range)
    }

    fn opt_expr(&mut self, e: Option<ast::Expr>, at: TextRange) -> ExprId {
        match e {
            Some(e) => self.expr(&e),
            None => self.alloc(Expr::Missing, at),
        }
    }

    fn expr(&mut self, e: &ast::Expr) -> ExprId {
        // A chain of binary operators: its left spine by a loop
        if let ast::Expr::BinExpr(_) = e {
            let mut spine = Vec::new();
            let mut cur = e.clone();
            while let ast::Expr::BinExpr(b) = &cur {
                spine.push(b.clone());
                match b.lhs() {
                    Some(l) => cur = l,
                    None => break,
                }
            }
            let leftmost = spine.last().and_then(|b| b.lhs());
            let at = spine.last().map(|b| b.syntax().text_range()).unwrap_or_default();
            let mut acc = self.opt_expr(leftmost, at);
            for b in spine.iter().rev() {
                let range = b.syntax().text_range();
                let rhs = self.opt_expr(b.rhs(), range);
                let expr = match b.op().and_then(|t| bin_op(t.kind())) {
                    Some(op) => Expr::Binary { op, lhs: acc, rhs },
                    None => Expr::Missing,
                };
                acc = self.alloc(expr, range);
            }
            return acc;
        }
        let range = e.syntax().text_range();
        let expr = match e {
            ast::Expr::Literal(l) => literal(l),
            ast::Expr::NameRef(n) => return self.name_ref(&n.text(), range),
            ast::Expr::TypeNameRef(t) => Expr::TypeName(Arc::from(t.text().as_str())),
            ast::Expr::PrefixExpr(p) => {
                let operand = self.opt_expr(p.operand(), range);
                match p.op().map(|t| t.kind()) {
                    Some(MINUS) => {
                        // A `-` before a number literal is part of it
                        let target = match &self.body.exprs[operand.index()] {
                            Expr::Annot { expr, .. } => *expr,
                            _ => operand,
                        };
                        if let Some(negated) = negate(&self.body.exprs[target.index()]) {
                            self.body.exprs[target.index()] = negated;
                            self.map.exprs[target.index()] = TextRange::new(range.start(), self.map.exprs[target.index()].end());
                            if target == operand {
                                self.map.exprs[operand.index()] = range;
                            }
                            return operand;
                        }
                        Expr::Unary { op: UnaryOp::Neg, expr: operand }
                    }
                    Some(TILDE) => Expr::Unary { op: UnaryOp::Complement, expr: operand },
                    Some(BANG) => Expr::Unary { op: UnaryOp::Not, expr: operand },
                    Some(AMP) | Some(AMP2) => Expr::Unsupported("an address"),
                    Some(MUT_KW) => Expr::Unsupported("a mutable literal"),
                    _ => Expr::Missing,
                }
            }
            ast::Expr::CastExpr(c) => {
                let expr = self.opt_expr(c.expr(), range);
                let ty = self.opt_type(c.ty(), range);
                Expr::Cast { expr, ty }
            }
            ast::Expr::AnnotExpr(a) => {
                let expr = self.opt_expr(a.expr(), range);
                let ty = self.opt_type(a.ty(), range);
                Expr::Annot { expr, ty }
            }
            ast::Expr::CallExpr(c) => {
                let callee = match c.callee() {
                    Some(ast::Expr::NameRef(n)) => {
                        let r = n.syntax().text_range();
                        self.name_ref(&n.text(), r)
                    }
                    Some(ast::Expr::TypeNameRef(t)) => {
                        let r = t.syntax().text_range();
                        self.alloc(Expr::TypeName(Arc::from(t.text().as_str())), r)
                    }
                    Some(other) => {
                        let r = other.syntax().text_range();
                        self.alloc(Expr::Unsupported("a call of a computed function"), r)
                    }
                    None => self.alloc(Expr::Missing, range),
                };
                let args = c.args().iter().map(|a| self.arg(a)).collect();
                Expr::Call { callee, args }
            }
            ast::Expr::ParenExpr(p) => Expr::Paren(self.opt_expr(p.expr(), range)),
            ast::Expr::TupleExpr(t) => {
                let args: Vec<ast::Arg> = t.args().collect();
                Expr::Tuple(args.iter().map(|a| self.arg(a)).collect())
            }
            ast::Expr::IfExpr(i) => self.if_expr(i),
            ast::Expr::MemberExpr(_) => Expr::Unsupported("a field or member"),
            ast::Expr::IndexExpr(_) => Expr::Unsupported("an index"),
            ast::Expr::RangeIndexExpr(_) => Expr::Unsupported("a range of elements"),
            ast::Expr::ArrayExpr(_) | ast::Expr::RepeatExpr(_) => Expr::Unsupported("an array literal"),
            ast::Expr::MatchExpr(_) => Expr::Unsupported("match"),
            ast::Expr::SizeofExpr(_) => Expr::Unsupported("sizeof"),
            ast::Expr::TemplateExpr(_) => Expr::Unsupported("a template literal"),
            ast::Expr::TypeExpr(_) | ast::Expr::FuncType(_) => Expr::Unsupported("a type as a value"),
            ast::Expr::BinExpr(_) => unreachable!("handled above"),
        };
        self.alloc(expr, range)
    }

    fn arg(&mut self, a: &ast::Arg) -> Arg {
        let name = a.name().map(|n| Arc::from(n.text().as_str()));
        let value = match a.value() {
            Some(v) => self.expr(&v),
            // `name:` alone stands for `name: name`
            None => match &name {
                Some(n) => {
                    let n: Name = Arc::clone(n);
                    self.name_ref(&n, a.syntax().text_range())
                }
                None => self.alloc(Expr::Missing, a.syntax().text_range()),
            },
        };
        Arg { name, value }
    }

    fn cond(&mut self, c: Option<ast::Cond>, at: TextRange) -> ExprId {
        match c {
            Some(ast::Cond::LetCond(l)) => self.alloc(Expr::Unsupported("if let"), l.syntax().text_range()),
            Some(c) => match ast::Expr::cast(c.syntax().clone()) {
                Some(e) => self.expr(&e),
                None => self.alloc(Expr::Missing, at),
            },
            None => self.alloc(Expr::Missing, at),
        }
    }

    fn if_expr(&mut self, i: &ast::IfExpr) -> Expr {
        let range = i.syntax().text_range();
        let mut arms = Vec::new();
        let cond = self.cond(i.cond(), range);
        let body = self.branch(i.body(), range);
        arms.push((cond, body));
        for elif in i.elifs() {
            let r = elif.syntax().text_range();
            let cond = self.cond(elif.cond(), r);
            let body = self.branch(elif.body(), r);
            arms.push((cond, body));
        }
        let else_branch = i.syntax().children().find(|n| n.kind() == ELSE_BRANCH).map(|_| self.branch(i.else_body(), range));
        Expr::If { arms, else_branch }
    }
}

fn literal(l: &ast::Literal) -> Expr {
    let Some(tok) = l.token() else { return Expr::Missing };
    let text = tok.text();
    match tok.kind() {
        INT_NUMBER => match konst::parse_int(text) {
            Some(v) => Expr::Int(v),
            None => Expr::Missing,
        },
        FLOAT_NUMBER => Expr::Float(FloatConst::from_text(text)),
        TRUE_KW => Expr::Bool(true),
        FALSE_KW => Expr::Bool(false),
        CODEPOINT => match konst::parse_codepoints(text) {
            Ok(cps) => Expr::Codepoints(cps),
            Err(_) => Expr::Missing,
        },
        STRING | HEX_STRING | BASE64_STRING => Expr::Unsupported("a string literal"),
        _ => Expr::Missing,
    }
}

/// A number literal with a `-` before it
fn negate(e: &Expr) -> Option<Expr> {
    match e {
        Expr::Int(v) => Some(Expr::Int(-v)),
        Expr::Float(f) => {
            let text = f.text();
            let negated = match text.strip_prefix('-') {
                Some(rest) => rest.to_string(),
                None => format!("-{text}"),
            };
            Some(Expr::Float(FloatConst::from_text(&negated)))
        }
        _ => None,
    }
}
