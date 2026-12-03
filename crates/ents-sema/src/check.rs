//! Checking bodies (docs/compiler-design.md, 5.5): the type of every
//! expression, the conversion each value takes where it meets a type, what
//! each name means, and the errors. Checking reads its inputs only, and what
//! it produces is a value, `BodyTypes`.
//!
//! A constant with no type of its own (`int(300)`, `float(1.5)`) keeps its
//! exact value while it meets nothing; where it meets a type it is computed
//! in it (`settle`), and the number the reference says must fit (its
//! witness, `ConstInfo`) is checked.

use num_bigint::BigInt;
use num_traits::{Signed, Zero};
use rustc_hash::FxHashSet;

use ents_syntax::{TextRange, TextSize};

use crate::diag::{self, Diagnostic, Pass};
use crate::env::{self, DefValue, ModuleEnv, Ref};
use crate::eval::{self, EvalCtx, EvalError};
use crate::hir::*;
use crate::konst::{self, Const, FloatConst};
use crate::ty::{Conversion, FloatTy, IntTy, TypeData, TypeId, Types};

/// What happens to an expression's value where it is used
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Coerce {
    None,
    /// An implicit conversion, to the type given
    Convert(Conversion, TypeId),
    /// A constant with no type met this one: its value in it
    Settle(TypeId, Const),
}

/// What the check knows of a constant with no type of its own
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ConstInfo {
    /// A float literal is in it: its steps are float steps
    pub float: bool,
    /// Its value is a bit pattern (made by `~`, kept by bitwise steps)
    pub pattern: bool,
    /// The number that has to be a value of the type it meets: the one
    /// furthest from zero among its literals, defs and steps
    pub witness: BigInt,
    pub witness_pattern: bool,
    /// The integer literal furthest from zero in it, defs included: what has
    /// to be exact where a float constant meets a float type
    pub max_lit: BigInt,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BodyTypes {
    pub exprs: Vec<TypeId>,
    pub locals: Vec<TypeId>,
    pub coerce: Vec<Coerce>,
    pub consts: Vec<Option<ConstInfo>>,
    /// What a name, or a call's callee, refers to
    pub refs: Vec<Option<Ref>>,
    /// The expression whose value ends the body and fills its named results
    pub tail_value: Option<ExprId>,
    pub diagnostics: Vec<Diagnostic>,
}

/// A module checked
#[derive(Clone, Debug, Default)]
pub struct CheckedModule {
    pub env: ModuleEnv,
    pub funcs: Vec<BodyTypes>,
    pub tests: Vec<BodyTypes>,
    pub globals: Vec<Option<BodyTypes>>,
    pub global_values: Vec<Option<Const>>,
    /// Every diagnostic of the module, in the reference's order
    pub diagnostics: Vec<Diagnostic>,
}

impl CheckedModule {
    pub fn has_errors(&self) -> bool {
        !self.diagnostics.is_empty()
    }
}

/// What a body belongs to
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    Func(FuncId),
    Test,
    Global,
    Def,
}

pub fn check_module(items: &ModuleItems, types: &mut Types) -> CheckedModule {
    let mut env = env::declare(items, types);
    let mut diags = std::mem::take(&mut env.diagnostics);

    // Defs and globals' initializers, in the order they are declared: a
    // value worked out when the program is compiled sees what is declared
    // above it (reference 3, "Order")
    let mut order: Vec<(TextSize, bool, usize)> = Vec::new();
    for (i, d) in items.defs.iter().enumerate() {
        order.push((d.name_range.start(), true, i));
    }
    for (i, g) in items.globals.iter().enumerate() {
        order.push((g.range.start(), false, i));
    }
    order.sort();
    let mut globals: Vec<Option<BodyTypes>> = vec![None; items.globals.len()];
    let mut global_values: Vec<Option<Const>> = vec![None; items.globals.len()];
    for (start, is_def, i) in order {
        if is_def {
            let item = &items.defs[i];
            let value = {
                let mut c = Checker::new(items, &env, types, &item.value, &item.map, item.scope, Owner::Def, Pass::Declarations);
                c.const_context = Some("def value must be a compile-time constant");
                c.visible_before = Some(start);
                c.check_def(item)
            };
            diags.extend(value.types.diagnostics.iter().cloned());
            env.defs[i] = Some(value);
            continue;
        }
        let g = &items.globals[i];
        match &g.value {
            Some((body, map)) => {
                let declared = g.ty.as_ref().map(|_| env.globals[i].ty);
                let (bt, ty, value) = {
                    let mut c = Checker::new(items, &env, types, body, map, Scope::Module, Owner::Global, Pass::Declarations);
                    c.const_context = Some("global initializer must be a compile-time constant");
                    c.visible_before = Some(start);
                    c.check_global(declared, map)
                };
                if g.ty.is_none() {
                    env.globals[i].ty = ty;
                }
                diags.extend(bt.diagnostics.iter().cloned());
                globals[i] = Some(bt);
                global_values[i] = value;
            }
            None => {
                if g.ty.is_none() {
                    diags.push(Diagnostic::error(Pass::Declarations, g.range, "a global needs a type or a value"));
                }
            }
        }
    }

    // Exports
    let mut exported: rustc_hash::FxHashMap<Name, TextRange> = rustc_hash::FxHashMap::default();
    if let [first, rest @ ..] = items.memory.as_slice() {
        for m in rest {
            diags.push(Diagnostic::error(Pass::Declarations, m.range, "memory is already declared: a program has one memory declaration at most").first_declared(first.range));
        }
    }
    let exports = items.funcs.iter().filter_map(|f| f.export.as_ref()).chain(items.globals.iter().filter_map(|g| g.export.as_ref())).chain(items.memory.iter().filter_map(|m| m.export.as_ref()));
    let mut exports: Vec<&(Name, TextRange)> = exports.collect();
    exports.sort_by_key(|e| e.1.start());
    for (name, range) in exports {
        if name.starts_with("test:") {
            diags.push(Diagnostic::error(Pass::Exports, *range, format!("export name '{name}' begins with 'test:', which the test build gives its tests: give it another name")));
            continue;
        }
        if exported.insert(name.clone(), *range).is_some() {
            diags.push(Diagnostic::error(Pass::Exports, *range, format!("export name '{name}' is used twice: give one an explicit name, as in export \"{name}_2\" func {name}(...)")));
        }
    }

    // Test names: each test that runs is exported by its own name
    let mut seen_tests: rustc_hash::FxHashMap<String, String> = rustc_hash::FxHashMap::default();
    for t in &items.tests {
        if t.name.as_deref() == Some("") {
            diags.push(Diagnostic::error(Pass::Tests, t.name_range, "a test's name is empty: give it one"));
            continue;
        }
        if !t.runs() || t.path.iter().any(|p| p.is_empty()) {
            continue;
        }
        let export = test_export_name(&t.path);
        let title = t.path.join(" > ");
        match seen_tests.get(&export) {
            Some(first) => diags.push(Diagnostic::error(
                Pass::Tests,
                t.name_range,
                format!("tests \"{first}\" and \"{title}\" are both exported as '{export}' in the test build: give each test a name of its own"),
            )),
            None => {
                seen_tests.insert(export, title);
            }
        }
    }

    // Bodies
    let mut funcs = Vec::new();
    for (i, f) in items.funcs.iter().enumerate() {
        let bt = Checker::new(items, &env, types, &f.body, &f.map, f.scope, Owner::Func(FuncId(i as u32)), Pass::Bodies).check_func(f);
        diags.extend(bt.diagnostics.iter().cloned());
        funcs.push(bt);
    }
    let mut tests = Vec::new();
    for (i, t) in items.tests.iter().enumerate() {
        let bt = Checker::new(items, &env, types, &t.body, &t.map, Scope::Test(TestId(i as u32)), Owner::Test, Pass::Bodies).check_test();
        diags.extend(bt.diagnostics.iter().cloned());
        tests.push(bt);
    }

    diag::sort(&mut diags);
    CheckedModule { env, funcs, tests, globals, global_values, diagnostics: diags }
}

/// The builtin functions (reference 10)
const BUILTINS: [&str; 16] = ["sqrt", "ceil", "floor", "trunc", "nearest", "copysign", "abs", "min", "max", "clz", "ctz", "popcnt", "mul_hi", "memcpy", "memset", "memzero"];

/// How an `if` is used
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IfUse {
    /// Its value is dropped, or it has none
    Statement,
    /// Its value is used, meeting the type given if one is
    Value(Option<TypeId>),
}

/// What a branch gives
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BranchValue {
    Value(ExprId),
    /// It always leaves: `return`, `break`, `continue`
    Leaves,
    NoValue,
}

struct Checker<'a> {
    items: &'a ModuleItems,
    env: &'a ModuleEnv,
    types: &'a mut Types,
    body: &'a Body,
    map: &'a BodySourceMap,
    scope: Scope,
    owner: Owner,
    pass: Pass,
    out: BodyTypes,
    ret: TypeId,
    named_results: bool,
    loops: u32,
    /// In a `def` or a global's initializer: the error of a value that is
    /// no constant
    const_context: Option<&'static str>,
    /// In a `def` or a global's initializer: where it is declared, as it sees
    /// only the defs declared above it
    visible_before: Option<TextSize>,
    /// A name was not found: a value that needs to be constant is not
    saw_unknown: bool,
}

fn abs_gt(a: &BigInt, b: &BigInt) -> bool {
    a.abs() > b.abs()
}

/// The number furthest from zero; between two as far, the earlier
fn pick(cands: &[(&BigInt, bool)]) -> (BigInt, bool) {
    let mut best = (cands[0].0.clone(), cands[0].1);
    for &(v, p) in &cands[1..] {
        if abs_gt(v, &best.0) {
            best = (v.clone(), p);
        }
    }
    best
}

impl<'a> Checker<'a> {
    #[allow(clippy::too_many_arguments)]
    fn new(items: &'a ModuleItems, env: &'a ModuleEnv, types: &'a mut Types, body: &'a Body, map: &'a BodySourceMap, scope: Scope, owner: Owner, pass: Pass) -> Checker<'a> {
        let n = body.exprs.len();
        let out = BodyTypes {
            exprs: vec![Types::ERROR; n],
            locals: vec![Types::ERROR; body.locals.len()],
            coerce: vec![Coerce::None; n],
            consts: vec![None; n],
            refs: vec![None; n],
            tail_value: None,
            diagnostics: Vec::new(),
        };
        Checker { items, env, types, body, map, scope, owner, pass, out, ret: Types::UNIT, named_results: false, loops: 0, const_context: None, visible_before: None, saw_unknown: false }
    }

    fn range(&self, site: Site) -> TextRange {
        self.map.range(site)
    }

    fn error(&mut self, site: Site, message: impl Into<String>) {
        let range = self.range(site);
        self.out.diagnostics.push(Diagnostic::error(self.pass, range, message));
    }

    fn error_at(&mut self, range: TextRange, message: impl Into<String>) {
        self.out.diagnostics.push(Diagnostic::error(self.pass, range, message));
    }

    fn display(&self, t: TypeId) -> String {
        self.types.display(t)
    }

    fn resolve(&mut self, t: TypeRefId) -> TypeId {
        let range = self.range(Site::TypeRef(t));
        env::resolve_type(self.types, self.body.type_ref(t), range, &mut self.out.diagnostics, self.pass)
    }

    fn problems(&mut self) {
        for p in &self.body.problems {
            let range = self.map.range(p.site);
            let mut d = Diagnostic::error(self.pass, range, p.message.clone());
            if let Some(first) = p.first {
                d = d.first_declared(self.map.range(first));
            }
            self.out.diagnostics.push(d);
        }
    }

    fn set(&mut self, e: ExprId, t: TypeId) -> TypeId {
        self.out.exprs[e.index()] = t;
        t
    }

    fn ctx(&self) -> EvalCtx<'_> {
        EvalCtx { items: self.items, env: self.env, types: self.types }
    }

    // ----- Owners -----

    fn check_def(mut self, item: &DefItem) -> DefValue {
        self.problems();
        let Some(Root::Expr(root)) = item.value.root else {
            return DefValue { ty: Types::ERROR, types: self.out, value: None };
        };
        if matches!(self.body.expr(root), Expr::Tuple(_) | Expr::Unsupported("an array literal") | Expr::Unsupported("a string literal")) {
            let range = self.range(Site::Expr(root));
            self.error_at(range, format!("def cannot contain array/string literals — use 'data {} = ...' instead", item.name));
            self.error_at(range, "def value must be a compile-time constant");
            return DefValue { ty: Types::ERROR, types: self.out, value: None };
        }
        let declared = item.ty.as_ref().map(|t| {
            let mut diags = Vec::new();
            let ty = env::resolve_type(self.types, &t.ty, t.range, &mut diags, self.pass);
            self.out.diagnostics.extend(diags);
            ty
        });
        let ty = match declared {
            Some(t) => self.check(root, t),
            None => self.synth(root),
        };
        if self.types.is_error(ty) {
            if self.saw_unknown {
                self.error(Site::Expr(root), "def value must be a compile-time constant");
            }
            return DefValue { ty, types: self.out, value: None };
        }
        if self.types.is_untyped(ty) {
            return DefValue { ty, types: self.out, value: None };
        }
        let value = eval::eval_typed(&self.ctx(), self.body, &self.out, root);
        let value = match value {
            Ok(v) => Some(v),
            Err(EvalError::Message(m)) => {
                self.error(Site::Expr(root), m);
                None
            }
            Err(EvalError::NotConstant) => {
                self.error(Site::Expr(root), "def value must be a compile-time constant");
                None
            }
        };
        let ty = eval::after(&self.out, root);
        DefValue { ty, types: self.out, value }
    }

    fn check_global(mut self, declared: Option<TypeId>, _map: &BodySourceMap) -> (BodyTypes, TypeId, Option<Const>) {
        self.problems();
        let Some(Root::Expr(root)) = self.body.root else { return (self.out, Types::ERROR, None) };
        let ty = match declared {
            Some(t) => self.check(root, t),
            None => self.value(root),
        };
        if self.types.is_error(ty) {
            if self.saw_unknown {
                self.error(Site::Expr(root), "global initializer must be a compile-time constant");
            }
            return (self.out, ty, None);
        }
        let value = match eval::eval_typed(&self.ctx(), self.body, &self.out, root) {
            Ok(v) => Some(v),
            Err(EvalError::Message(m)) => {
                self.error(Site::Expr(root), m);
                None
            }
            Err(EvalError::NotConstant) => {
                self.error(Site::Expr(root), "global initializer must be a compile-time constant");
                None
            }
        };
        (self.out, ty, value)
    }

    fn check_test(mut self) -> BodyTypes {
        self.problems();
        self.ret = Types::UNIT;
        if let Some(Root::Block(b)) = &self.body.root {
            self.stmts(b);
        }
        self.out
    }

    fn check_func(mut self, f: &FuncItem) -> BodyTypes {
        let Owner::Func(id) = self.owner else { return self.out };
        let sig = &self.env.funcs[id.index()];
        self.ret = sig.ret;
        self.named_results = sig.named_results;
        self.problems();
        for (i, &l) in self.body.params.iter().enumerate() {
            self.out.locals[l.index()] = sig.params.get(i).copied().unwrap_or(Types::ERROR);
            let name = &self.body.local(l).name;
            if !name.is_empty() {
                if let Some((Ref::Def(_), first)) = self.env.lookup(self.items, self.scope, name) {
                    let range = self.range(Site::Local(l));
                    self.out.diagnostics.push(Diagnostic::error(self.pass, range, format!("'{name}' is already declared: a parameter cannot reuse the name of a def")).first_declared(first));
                }
            }
        }
        for (i, &l) in self.body.results.iter().enumerate() {
            let result_ty = sig.results.get(i).copied().unwrap_or(Types::ERROR);
            let local = self.body.local(l);
            if local.kind == LocalKind::Param {
                let param_ty = self.out.locals[l.index()];
                if param_ty != result_ty && !self.types.is_error(param_ty) && !self.types.is_error(result_ty) {
                    let range = f.results_range(i);
                    let message = format!("result '{}' is the parameter '{}', so it has its type: {}, not {}", local.name, local.name, self.display(param_ty), self.display(result_ty));
                    self.error_at(range, message);
                }
                continue;
            }
            self.out.locals[l.index()] = result_ty;
            let name = &local.name;
            if let Some((Ref::Def(_), first)) = self.env.lookup(self.items, self.scope, name) {
                let range = self.range(Site::Local(l));
                self.out.diagnostics.push(Diagnostic::error(self.pass, range, format!("'{name}' is already declared: a named result cannot reuse the name of a def")).first_declared(first));
            }
        }
        let name = f.name.as_deref().unwrap_or("").to_string();
        match &self.body.root {
            Some(Root::Expr(e)) => {
                let e = *e;
                let ret = self.ret;
                if ret == Types::UNIT {
                    if let Expr::If { .. } = self.body.expr(e) {
                        self.check_if(e, IfUse::Value(Some(Types::UNIT)));
                    } else {
                        self.check(e, ret);
                    }
                } else {
                    self.check(e, ret);
                }
                self.out.tail_value = Some(e);
            }
            Some(Root::Block(b)) => {
                if self.named_results {
                    if let Some((&last, rest)) = b.stmts.split_last() {
                        for &s in rest {
                            self.stmt(s);
                        }
                        match self.body.stmt(last) {
                            Stmt::Expr(e) if self.gives_value(*e) => {
                                let e = *e;
                                let ret = self.ret;
                                self.check(e, ret);
                                self.out.tail_value = Some(e);
                            }
                            _ => self.stmt(last),
                        }
                    }
                } else {
                    self.stmts(b);
                    if self.ret != Types::UNIT && !self.types.is_error(self.ret) && !self.always_returns(b) {
                        self.error_at(f.name_range, format!("function '{name}' can reach its end without returning a value"));
                    }
                }
            }
            _ => {}
        }
        self.out
    }

    /// Whether an expression that ends a body with named results is its value
    /// (and not a statement, as a call with no result is)
    fn gives_value(&self, e: ExprId) -> bool {
        match self.body.expr(e) {
            Expr::Call { callee, .. } => match self.body.expr(*callee) {
                Expr::Name(n) => match self.env.lookup(self.items, self.scope, n) {
                    Some((Ref::Func(f), _)) => self.env.funcs[f.index()].ret != Types::UNIT,
                    _ => true,
                },
                _ => true,
            },
            Expr::If { arms, else_branch } => {
                let Some(else_branch) = else_branch else { return false };
                arms.iter().map(|(_, b)| b).chain(std::iter::once(else_branch)).all(|b| match b {
                    Branch::Expr(e) => self.gives_value(*e),
                    Branch::Block(block) => match block.stmts.last().map(|&s| self.body.stmt(s)) {
                        Some(Stmt::Expr(e)) => self.gives_value(*e),
                        Some(Stmt::Return { when: None, .. }) | Some(Stmt::Break { when: None }) | Some(Stmt::Continue { when: None }) => true,
                        _ => false,
                    },
                })
            }
            _ => true,
        }
    }

    /// The reference's rule for a block body with a result: its last
    /// statement always returns
    fn always_returns(&self, b: &Block) -> bool {
        let Some(&last) = b.stmts.last() else { return false };
        match self.body.stmt(last) {
            Stmt::Return { when: None, .. } => true,
            Stmt::Loop { body } => !self.breaks_out(body),
            Stmt::Expr(e) => match self.body.expr(*e) {
                Expr::If { arms, else_branch: Some(else_branch) } => arms.iter().map(|(_, b)| b).chain(std::iter::once(else_branch)).all(|b| match b {
                    Branch::Block(block) => self.always_returns(block),
                    Branch::Expr(_) => false,
                }),
                _ => false,
            },
            _ => false,
        }
    }

    /// Whether a loop's body has a `break` that leaves it (one in a loop
    /// nested inside leaves that loop only)
    fn breaks_out(&self, body: &Branch) -> bool {
        let mut blocks: Vec<&Block> = Vec::new();
        let mut exprs: Vec<ExprId> = Vec::new();
        match body {
            Branch::Block(b) => blocks.push(b),
            Branch::Expr(e) => exprs.push(*e),
        }
        loop {
            if let Some(b) = blocks.pop() {
                for &s in &b.stmts {
                    match self.body.stmt(s) {
                        Stmt::Break { .. } => return true,
                        Stmt::Expr(e) => exprs.push(*e),
                        _ => {}
                    }
                }
            } else if let Some(e) = exprs.pop() {
                if let Expr::If { arms, else_branch } = self.body.expr(e) {
                    for b in arms.iter().map(|(_, b)| b).chain(else_branch.iter()) {
                        match b {
                            Branch::Block(block) => blocks.push(block),
                            Branch::Expr(x) => exprs.push(*x),
                        }
                    }
                }
            } else {
                return false;
            }
        }
    }

    // ----- Statements -----

    fn stmts(&mut self, b: &Block) {
        for &s in &b.stmts {
            self.stmt(s);
        }
    }

    fn branch_stmts(&mut self, b: &Branch) {
        match b {
            Branch::Block(block) => self.stmts(block),
            Branch::Expr(e) => self.expr_stmt(*e),
        }
    }

    fn expr_stmt(&mut self, e: ExprId) {
        match self.body.expr(e) {
            Expr::If { .. } => {
                self.check_if(e, IfUse::Statement);
            }
            _ => {
                self.value(e);
            }
        }
    }

    fn stmt(&mut self, s: StmtId) {
        let body = self.body;
        match body.stmt(s) {
            Stmt::Let { locals, ty, value } => self.let_stmt(locals, *ty, *value),
            Stmt::Set { targets, value } => {
                let vt = self.value(*value);
                let parts = self.parts(vt, targets.len());
                for (i, &t) in targets.iter().enumerate() {
                    let tt = self.target(t);
                    if let Some(&p) = parts.as_ref().and_then(|p| p.get(i)) {
                        if self.types.convert(p, tt).is_none() {
                            let m = format!("cannot assign {} to {}", self.display(p), self.display(tt));
                            self.error(Site::Expr(t), m);
                        }
                    }
                }
                if parts.is_none() && !self.types.is_error(vt) {
                    let m = format!("cannot assign {} to {} variables", self.display(vt), targets.len());
                    self.error(Site::Expr(*value), m);
                }
            }
            Stmt::Assign { target, op, value } => {
                let tt = self.target(*target);
                match op {
                    None => {
                        self.check(*value, tt);
                    }
                    Some(op) => {
                        self.synth(*value);
                        let result = if op.is_shift() { self.shift_types(*op, *value, *target, *value, true) } else { self.op_types(*op, *value, *target, *value) };
                        if !self.types.is_error(result) && !self.types.is_error(tt) && self.types.convert(result, tt).is_none() {
                            let m = format!("cannot assign {} to {}", self.display(result), self.display(tt));
                            self.error(Site::Expr(*value), m);
                        }
                    }
                }
            }
            Stmt::Expr(e) => self.expr_stmt(*e),
            Stmt::While { cond, body } => {
                self.cond(*cond);
                self.loops += 1;
                self.branch_stmts(body);
                self.loops -= 1;
            }
            Stmt::Loop { body } => {
                self.loops += 1;
                self.branch_stmts(body);
                self.loops -= 1;
            }
            Stmt::Return { value, when } => {
                if let Some(w) = when {
                    self.cond(*w);
                }
                let ret = self.ret;
                match value {
                    Some(v) => {
                        self.check(*v, ret);
                    }
                    None => {
                        if ret != Types::UNIT && !self.named_results && !self.types.is_error(ret) {
                            let m = format!("return needs a value: the function returns {}", self.display(ret));
                            self.error(Site::Stmt(s), m);
                        }
                    }
                }
            }
            Stmt::Break { when } | Stmt::Continue { when } => {
                if let Some(w) = when {
                    self.cond(*w);
                }
                if self.loops == 0 {
                    let word = if matches!(body.stmt(s), Stmt::Break { .. }) { "break" } else { "continue" };
                    self.error(Site::Stmt(s), format!("'{word}' is outside a loop"));
                }
            }
            Stmt::Assert(e) => {
                self.cond(*e);
            }
            Stmt::Defer(_) => self.error(Site::Stmt(s), "defer is not supported by the new compiler yet"),
            Stmt::Unsupported(what) => self.error(Site::Stmt(s), format!("{what} is not supported by the new compiler yet")),
        }
    }

    /// The parts of a value given to `n` variables: itself for one, the
    /// elements of a tuple of `n` for several
    fn parts(&self, t: TypeId, n: usize) -> Option<Vec<TypeId>> {
        if self.types.is_error(t) {
            return Some(vec![Types::ERROR; n]);
        }
        if n == 1 {
            return Some(vec![t]);
        }
        match self.types.get(t) {
            TypeData::Tuple(parts) if parts.len() == n => Some(parts.to_vec()),
            _ => None,
        }
    }

    fn let_stmt(&mut self, locals: &[LocalId], ty: Option<TypeRefId>, value: Option<ExprId>) {
        let declared = ty.map(|t| self.resolve(t));
        let vt = match (declared, value) {
            (Some(t), Some(v)) => {
                if locals.len() == 1 {
                    self.check(v, t)
                } else {
                    self.value(v)
                }
            }
            (None, Some(v)) => self.value(v),
            (Some(t), None) => t,
            (None, None) => Types::ERROR,
        };
        if locals.len() == 1 {
            let t = declared.unwrap_or(vt);
            self.out.locals[locals[0].index()] = t;
        } else {
            match self.parts(vt, locals.len()) {
                Some(parts) => {
                    for (l, p) in locals.iter().zip(parts) {
                        self.out.locals[l.index()] = p;
                    }
                }
                None => {
                    if let Some(v) = value {
                        let m = format!("cannot assign {} to {} variables", self.display(vt), locals.len());
                        self.error(Site::Expr(v), m);
                    }
                }
            }
        }
        // A variable's name is its own: no name the module declares
        for &l in locals {
            let name = self.body.local(l).name.clone();
            if let Some((_, first)) = self.env.lookup(self.items, self.scope, &name) {
                let range = self.range(Site::Local(l));
                self.out.diagnostics.push(Diagnostic::error(self.pass, range, format!("'{name}' is already declared in this scope")).first_declared(first));
            }
        }
    }

    /// The type of what an assignment writes, or `Error` where it can't
    fn target(&mut self, t: ExprId) -> TypeId {
        let body = self.body;
        let ty = match body.expr(t) {
            Expr::Local(l) => self.out.locals[l.index()],
            Expr::Name(n) => match self.env.lookup(self.items, self.scope, n) {
                Some((Ref::Global(g), _)) => {
                    self.out.refs[t.index()] = Some(Ref::Global(g));
                    self.env.globals[g.index()].ty
                }
                Some(_) => {
                    self.error(Site::Expr(t), format!("cannot assign to '{n}': it is not a variable"));
                    Types::ERROR
                }
                None => {
                    self.unknown(t, n);
                    Types::ERROR
                }
            },
            Expr::Missing => Types::ERROR,
            Expr::Unsupported(what) => {
                self.error(Site::Expr(t), format!("{what} is not supported by the new compiler yet"));
                Types::ERROR
            }
            _ => {
                self.error(Site::Expr(t), "this cannot be assigned: write a variable");
                Types::ERROR
            }
        };
        self.set(t, ty)
    }

    fn unknown(&mut self, e: ExprId, name: &str) {
        self.saw_unknown = true;
        // A function of a test that reads the test's variables
        if let (Scope::Test(t), Owner::Func(_)) = (self.scope, self.owner) {
            let mut test = Some(t);
            while let Some(t) = test {
                let item = &self.items.tests[t.index()];
                if item.body.locals.iter().any(|l| &*l.name == name) {
                    self.error(Site::Expr(e), format!("a function that uses its test's variables ('{name}') is not supported by the new compiler yet"));
                    return;
                }
                test = item.parent;
            }
        }
        if BUILTINS.contains(&name) {
            self.error(Site::Expr(e), format!("the builtin '{name}' is not supported by the new compiler yet"));
        } else if ents_syntax::kind::is_primitive_type_name(name) {
            self.error(Site::Expr(e), format!("'{name}' is a type; a type can only be passed for a comptime parameter"));
        } else if name.contains('-') && !name.starts_with('-') {
            let spaced = name.replace('-', " - ");
            self.error(Site::Expr(e), format!("unknown identifier '{name}': a hyphen joins a name; for subtraction write {spaced}"));
        } else {
            self.error(Site::Expr(e), format!("unknown identifier '{name}'"));
        }
    }

    // ----- Expressions -----

    /// A condition: a bool
    fn cond(&mut self, e: ExprId) {
        let t = self.synth(e);
        if t == Types::BOOL || self.types.is_error(t) {
            return;
        }
        let m = format!("condition must be bool, not {}", self.display(t));
        self.error(Site::Expr(e), m);
    }

    /// An expression whose value is used where nothing gives it a type: a
    /// constant takes its default
    fn value(&mut self, e: ExprId) -> TypeId {
        let t = self.synth(e);
        if self.types.is_untyped(t) {
            return self.settle_default(e);
        }
        t
    }

    /// An expression checked against the type it meets
    fn check(&mut self, e: ExprId, to: TypeId) -> TypeId {
        let t = match self.body.expr(e) {
            Expr::If { .. } => self.check_if(e, IfUse::Value(Some(to))),
            Expr::Paren(x) => {
                let x = *x;
                let t = self.check(x, to);
                self.set(e, t)
            }
            Expr::Tuple(args) if matches!(self.types.get(to), TypeData::Tuple(p) if p.len() == args.len()) => {
                let TypeData::Tuple(parts) = self.types.get(to).clone() else { unreachable!() };
                let args = args.clone();
                for (a, p) in args.iter().zip(parts.iter()) {
                    self.check(a.value, *p);
                }
                self.set(e, to)
            }
            _ => self.synth(e),
        };
        if t == to {
            return to;
        }
        self.coerce(e, to);
        if self.types.is_error(t) {
            return Types::ERROR;
        }
        to
    }

    /// A value meets a type: a constant is computed in it, a value converts
    fn coerce(&mut self, e: ExprId, to: TypeId) -> bool {
        let from = self.out.exprs[e.index()];
        if from == to || self.types.is_error(from) || self.types.is_error(to) {
            return true;
        }
        if self.types.is_untyped(from) {
            return self.settle(e, to, true);
        }
        match self.types.convert(from, to) {
            Some(c) => {
                self.out.coerce[e.index()] = Coerce::Convert(c, to);
                true
            }
            None => {
                let fields = match (self.types.get(from), self.types.get(to)) {
                    (TypeData::Tuple(a), TypeData::Tuple(b)) => a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| self.types.convert(*x, *y).is_some()),
                    _ => false,
                };
                let m = if fields {
                    format!("cannot convert {} to {} implicitly: convert its fields", self.display(from), self.display(to))
                } else {
                    format!("cannot assign {} to {}", self.display(from), self.display(to))
                };
                self.error(Site::Expr(e), m);
                false
            }
        }
    }

    /// Whether the number a constant must have fits a type
    fn witness_fits(&self, info: &ConstInfo, to: TypeId) -> bool {
        match self.types.get(to) {
            TypeData::Int(it) => {
                if info.witness_pattern && !it.signed && info.witness.is_negative() {
                    konst::int_fits(&(-&info.witness - 1), *it)
                } else {
                    konst::int_fits(&info.witness, *it)
                }
            }
            TypeData::Float(f) => {
                if info.float {
                    konst::int_fits_float(&info.max_lit, *f)
                } else {
                    konst::int_fits_float(&info.witness, *f)
                }
            }
            _ => false,
        }
    }

    /// A constant with no type meets `to`. With `checked`, the number the
    /// reference names must fit; without (a cast), the value wraps.
    fn settle(&mut self, e: ExprId, to: TypeId, checked: bool) -> bool {
        let from = self.out.exprs[e.index()];
        let Some(info) = self.out.consts[e.index()].clone() else {
            return true;
        };
        let numeric = self.types.is_numeric(to);
        if !numeric {
            let m = format!("cannot assign {} to {}", self.display(from), self.display(to));
            self.error(Site::Expr(e), m);
            return false;
        }
        if info.float && self.types.as_int(to).is_some() {
            let m = format!("cannot assign {} to {}", self.display(from), self.display(to));
            self.error(Site::Expr(e), m);
            return false;
        }
        if checked && !self.witness_fits(&info, to) {
            let n = if info.float { &info.max_lit } else { &info.witness };
            let m = format!("cannot assign int({}) to {}", n, self.display(to));
            self.error(Site::Expr(e), m);
            return false;
        }
        match eval::eval_in(&self.ctx(), self.body, &self.out, e, to) {
            Ok(v) => {
                self.out.coerce[e.index()] = Coerce::Settle(to, v);
                true
            }
            Err(EvalError::Message(m)) => {
                self.error(Site::Expr(e), m);
                false
            }
            Err(EvalError::NotConstant) => self.retype(e, to),
        }
    }

    /// The type a constant takes where nothing gives it one: an `i32`, an
    /// `i64` where it does not fit one, an `f64` for a float
    fn default_of(&self, infos: &[&ConstInfo]) -> Result<TypeId, BigInt> {
        if infos.iter().any(|i| i.float) {
            return Ok(Types::F64);
        }
        let i32t = IntTy { bits: 32, signed: true };
        let i64t = IntTy { bits: 64, signed: true };
        if infos.iter().all(|i| konst::int_fits(&i.witness, i32t)) {
            return Ok(Types::I32);
        }
        if let Some(i) = infos.iter().find(|i| !konst::int_fits(&i.witness, i64t)) {
            return Err(i.witness.clone());
        }
        Ok(Types::I64)
    }

    fn settle_default(&mut self, e: ExprId) -> TypeId {
        let Some(info) = self.out.consts[e.index()].clone() else { return self.out.exprs[e.index()] };
        match self.default_of(&[&info]) {
            Ok(t) => {
                if self.settle(e, t, true) {
                    t
                } else {
                    Types::ERROR
                }
            }
            Err(w) => {
                self.error(Site::Expr(e), format!("cannot assign int({w}) to i64"));
                Types::ERROR
            }
        }
    }

    fn untyped_int(&mut self, e: ExprId, value: BigInt, info: ConstInfo) -> TypeId {
        if value.bits() > eval::MAX_BITS {
            self.error(Site::Expr(e), format!("this constant is too large: more than {} bits", eval::MAX_BITS));
            return self.set(e, Types::ERROR);
        }
        let t = self.types.intern(TypeData::IntConst(value));
        self.out.consts[e.index()] = Some(info);
        self.set(e, t)
    }

    /// A constant with no type whose value is known only when it runs
    fn unknown_const(&mut self, e: ExprId, info: ConstInfo) -> TypeId {
        let t = self.types.intern(TypeData::Untyped { float: info.float });
        self.out.consts[e.index()] = Some(info);
        self.set(e, t)
    }

    fn untyped_float(&mut self, e: ExprId, value: f64, max_lit: BigInt) -> TypeId {
        let t = self.types.intern(TypeData::FloatConst(FloatConst::from_f64(value)));
        self.out.consts[e.index()] = Some(ConstInfo { float: true, pattern: false, witness: BigInt::zero(), witness_pattern: false, max_lit });
        self.set(e, t)
    }

    /// An expression's type, with nothing expected of it
    fn synth(&mut self, e: ExprId) -> TypeId {
        let body = self.body;
        match body.expr(e) {
            Expr::Missing => self.set(e, Types::ERROR),
            Expr::Int(v) => {
                let info = ConstInfo { float: false, pattern: false, witness: v.clone(), witness_pattern: false, max_lit: v.clone() };
                self.untyped_int(e, v.clone(), info)
            }
            Expr::Float(f) => {
                let t = self.types.intern(TypeData::FloatConst(f.clone()));
                self.out.consts[e.index()] = Some(ConstInfo { float: true, pattern: false, witness: BigInt::zero(), witness_pattern: false, max_lit: BigInt::zero() });
                self.set(e, t)
            }
            Expr::Bool(_) => self.set(e, Types::BOOL),
            Expr::Codepoints(cps) => {
                if cps.len() == 1 {
                    let v = BigInt::from(cps[0]);
                    let info = ConstInfo { float: false, pattern: false, witness: v.clone(), witness_pattern: false, max_lit: v.clone() };
                    self.untyped_int(e, v, info)
                } else {
                    self.error(Site::Expr(e), "a tuple of codepoints is not supported by the new compiler yet");
                    self.set(e, Types::ERROR)
                }
            }
            Expr::Local(l) => {
                let t = self.out.locals[l.index()];
                self.set(e, t)
            }
            Expr::Name(n) => self.name(e, n),
            Expr::TypeName(n) => {
                self.error(Site::Expr(e), format!("unknown identifier '{n}'"));
                self.set(e, Types::ERROR)
            }
            Expr::Unary { op, expr } => self.unary(e, *op, *expr),
            Expr::Binary { .. } => self.binary_chain(e),
            Expr::Cast { expr, ty } => {
                let to = self.resolve(*ty);
                self.cast(e, *expr, to)
            }
            Expr::Annot { expr, ty } => {
                let to = self.resolve(*ty);
                let t = self.check(*expr, to);
                self.set(e, t)
            }
            Expr::Call { callee, args } => self.call(e, *callee, args),
            Expr::Paren(x) => {
                let t = self.synth(*x);
                self.out.consts[e.index()] = self.out.consts[x.index()].clone();
                self.set(e, t)
            }
            Expr::Tuple(args) => {
                if args.is_empty() {
                    return self.set(e, Types::UNIT);
                }
                let parts: Vec<TypeId> = args.iter().map(|a| self.value(a.value)).collect();
                if parts.iter().any(|&p| self.types.is_error(p)) {
                    return self.set(e, Types::ERROR);
                }
                let t = self.types.intern(TypeData::Tuple(parts.into()));
                self.set(e, t)
            }
            Expr::If { .. } => self.check_if(e, IfUse::Value(None)),
            Expr::Block(_) => {
                self.error(Site::Expr(e), "a block as a value is not supported by the new compiler yet");
                self.set(e, Types::ERROR)
            }
            Expr::Unsupported(what) => {
                self.error(Site::Expr(e), format!("{what} is not supported by the new compiler yet"));
                self.set(e, Types::ERROR)
            }
        }
    }

    fn name(&mut self, e: ExprId, n: &Name) -> TypeId {
        let here = self.range(Site::Expr(e)).start();
        let (items, env, visible_before) = (self.items, self.env, self.visible_before);
        let seen = |r: Ref| match r {
            Ref::Def(d) => {
                let item = &items.defs[d.index()];
                let above = match visible_before {
                    Some(at) => item.name_range.start() < at,
                    // A test's def is seen from its declaration on
                    None => item.scope == Scope::Module || item.name_range.start() < here,
                };
                above && env.defs[d.index()].is_some()
            }
            _ => true,
        };
        match self.env.lookup_where(self.items, self.scope, n, seen) {
            Some((r @ Ref::Global(g), _)) => {
                if matches!(self.owner, Owner::Global | Owner::Def) {
                    self.out.refs[e.index()] = Some(r);
                    let m = self.const_context.unwrap_or("not a constant");
                    self.error(Site::Expr(e), m);
                    return self.set(e, Types::ERROR);
                }
                self.out.refs[e.index()] = Some(r);
                let t = self.env.globals[g.index()].ty;
                self.set(e, t)
            }
            Some((r @ Ref::Def(d), _)) => {
                self.out.refs[e.index()] = Some(r);
                match &self.env.defs[d.index()] {
                    Some(dv) => {
                        let t = dv.ty;
                        if self.types.is_untyped(t) {
                            let item = &self.items.defs[d.index()];
                            if let Some(Root::Expr(root)) = item.value.root {
                                self.out.consts[e.index()] = dv.types.consts[root.index()].clone();
                            }
                        }
                        self.set(e, t)
                    }
                    None => self.set(e, Types::ERROR),
                }
            }
            Some((Ref::Func(_), _)) => {
                self.error(Site::Expr(e), format!("a function as a value is not supported by the new compiler yet: call '{n}'"));
                self.set(e, Types::ERROR)
            }
            None => {
                self.unknown(e, n);
                self.set(e, Types::ERROR)
            }
        }
    }

    fn unary(&mut self, e: ExprId, op: UnaryOp, x: ExprId) -> TypeId {
        let t = self.synth(x);
        if self.types.is_error(t) {
            return self.set(e, Types::ERROR);
        }
        if let Some(info) = self.out.consts[x.index()].clone() {
            // A constant with no type stays one
            match op {
                UnaryOp::Neg => {
                    if info.float {
                        let v = match self.types.get(t) {
                            TypeData::FloatConst(f) => -f.value(),
                            _ => return self.unknown_const(e, info),
                        };
                        return self.untyped_float(e, v, info.max_lit);
                    }
                    let TypeData::IntConst(v) = self.types.get(t).clone() else {
                        return self.unknown_const(e, ConstInfo { witness: -&info.witness, ..info });
                    };
                    let value = -v;
                    let (witness, wp) = pick(&[(&value, false), (&info.witness, info.witness_pattern)]);
                    let max_lit = info.max_lit.clone();
                    return self.untyped_int(e, value, ConstInfo { float: false, pattern: false, witness, witness_pattern: wp, max_lit });
                }
                UnaryOp::Complement => {
                    if info.float {
                        let m = format!("'~' needs an integer, not {}", self.display(t));
                        self.error(Site::Expr(e), m);
                        return self.set(e, Types::ERROR);
                    }
                    let TypeData::IntConst(v) = self.types.get(t).clone() else {
                        return self.unknown_const(e, ConstInfo { witness: -&info.witness - 1, pattern: true, witness_pattern: true, ..info });
                    };
                    let value = -v - 1;
                    let (witness, wp) = pick(&[(&value, true), (&info.witness, info.witness_pattern)]);
                    let max_lit = info.max_lit.clone();
                    return self.untyped_int(e, value, ConstInfo { float: false, pattern: true, witness, witness_pattern: wp, max_lit });
                }
                _ => {}
            }
        }
        match op {
            UnaryOp::Neg => {
                if self.types.is_numeric(t) {
                    self.set(e, t)
                } else {
                    let m = format!("'-' needs a number, not {}", self.display(t));
                    self.error(Site::Expr(e), m);
                    self.set(e, Types::ERROR)
                }
            }
            UnaryOp::Complement => {
                if self.types.as_int(t).is_some() {
                    self.set(e, t)
                } else {
                    let m = format!("'~' needs an integer, not {}", self.display(t));
                    self.error(Site::Expr(e), m);
                    self.set(e, Types::ERROR)
                }
            }
            UnaryOp::Not => {
                if t == Types::BOOL {
                    self.set(e, t)
                } else {
                    let m = format!("operand of '!' must be bool, not {}", self.display(t));
                    self.error(Site::Expr(e), m);
                    self.set(e, Types::ERROR)
                }
            }
            UnaryOp::Ref | UnaryOp::Mut => {
                self.error(Site::Expr(e), "an address is not supported by the new compiler yet");
                self.set(e, Types::ERROR)
            }
        }
    }

    /// A chain of binary operators, from its leftmost operand up, by a loop
    fn binary_chain(&mut self, e: ExprId) -> TypeId {
        let body = self.body;
        let mut spine = vec![e];
        let mut cur = e;
        while let Expr::Binary { lhs, .. } = body.expr(cur) {
            if !matches!(body.expr(*lhs), Expr::Binary { .. }) {
                break;
            }
            cur = *lhs;
            spine.push(cur);
        }
        let Expr::Binary { lhs: leftmost, .. } = body.expr(cur) else { return Types::ERROR };
        self.synth(*leftmost);
        let mut t = Types::ERROR;
        for &node in spine.iter().rev() {
            let Expr::Binary { op, lhs, rhs } = body.expr(node) else { continue };
            self.synth(*rhs);
            t = self.binary(node, *op, *lhs, *rhs);
        }
        t
    }

    /// One binary operator, its operands checked
    fn binary(&mut self, e: ExprId, op: BinOp, lhs: ExprId, rhs: ExprId) -> TypeId {
        let lt = self.out.exprs[lhs.index()];
        let rt = self.out.exprs[rhs.index()];
        if self.types.is_error(lt) || self.types.is_error(rt) {
            return self.set(e, Types::ERROR);
        }
        if op == BinOp::Coalesce {
            self.error(Site::Expr(e), "'??' is not supported by the new compiler yet");
            return self.set(e, Types::ERROR);
        }
        // Two constants with no type: one, computed exactly
        if let (Some(li), Some(ri)) = (self.out.consts[lhs.index()].clone(), self.out.consts[rhs.index()].clone()) {
            if !op.is_comparison() && !matches!(op, BinOp::LogicAnd | BinOp::LogicOr) {
                if let Some(t) = self.const_binary(e, op, lhs, rhs, &li, &ri) {
                    return t;
                }
            }
        }
        let t = if op.is_shift() { self.shift_types(op, e, lhs, rhs, false) } else { self.op_types(op, e, lhs, rhs) };
        self.set(e, t)
    }

    /// Two constants with no type, one operator: a constant again, or `None`
    /// where it is computed at run time (a division by zero in a function)
    fn const_binary(&mut self, e: ExprId, op: BinOp, lhs: ExprId, rhs: ExprId, li: &ConstInfo, ri: &ConstInfo) -> Option<TypeId> {
        let lt = self.out.exprs[lhs.index()];
        let rt = self.out.exprs[rhs.index()];
        let unknown = |t: &TypeData| matches!(t, TypeData::Untyped { .. });
        let max_lit = if abs_gt(&ri.max_lit, &li.max_lit) { ri.max_lit.clone() } else { li.max_lit.clone() };
        if li.float || ri.float {
            if op == BinOp::Rem || op.is_bitwise() || op.is_shift() {
                let m = format!("'{}' needs integer operands, not f64", op.text());
                self.error(Site::Expr(e), m);
                return Some(self.set(e, Types::ERROR));
            }
            if unknown(self.types.get(lt)) || unknown(self.types.get(rt)) {
                return Some(self.unknown_const(e, ConstInfo { float: true, pattern: false, witness: BigInt::zero(), witness_pattern: false, max_lit }));
            }
            let f = |t: &TypeData| match t {
                TypeData::FloatConst(f) => f.value(),
                TypeData::IntConst(v) => konst::int_to_f64(v),
                _ => 0.0,
            };
            let (x, y) = (f(self.types.get(lt)), f(self.types.get(rt)));
            let v = match op {
                BinOp::Add | BinOp::SatAdd => x + y,
                BinOp::Sub | BinOp::SatSub => x - y,
                BinOp::Mul | BinOp::SatMul => x * y,
                _ => x / y,
            };
            return Some(self.untyped_float(e, v, max_lit));
        }
        let pattern = (op.is_bitwise() || op.is_shift()) && (li.pattern || ri.pattern);
        if unknown(self.types.get(lt)) || unknown(self.types.get(rt)) {
            // Known when it runs: the number it must hold is the one its
            // furthest operands give
            let guess = eval::exact_binary(op, &li.witness, &ri.witness).ok().flatten().unwrap_or_else(|| if abs_gt(&ri.witness, &li.witness) { ri.witness.clone() } else { li.witness.clone() });
            let (witness, wp) = pick(&[(&guess, pattern), (&li.witness, li.witness_pattern), (&ri.witness, ri.witness_pattern)]);
            return Some(self.unknown_const(e, ConstInfo { float: false, pattern, witness, witness_pattern: wp, max_lit }));
        }
        let (TypeData::IntConst(a), TypeData::IntConst(b)) = (self.types.get(lt).clone(), self.types.get(rt).clone()) else { return None };
        let value = match eval::exact_binary(op, &a, &b) {
            Ok(Some(v)) => v,
            Ok(None) => return None,
            Err(m) => {
                if m == "division by zero" && self.const_context.is_none() {
                    return None;
                }
                let m = self.const_context.map(str::to_string).unwrap_or(m);
                self.error(Site::Expr(e), m);
                return Some(self.set(e, Types::ERROR));
            }
        };
        let (witness, wp) = pick(&[(&value, pattern), (&li.witness, li.witness_pattern), (&ri.witness, ri.witness_pattern)]);
        Some(self.untyped_int(e, value, ConstInfo { float: false, pattern, witness, witness_pattern: wp, max_lit }))
    }

    fn bool_message(&mut self, e: ExprId, op: BinOp) -> TypeId {
        let m = format!("'{}' cannot be applied to bool: cast it to an integer first", op.text());
        self.error(Site::Expr(e), m);
        Types::ERROR
    }

    /// The type two operands meet at, with each converted to it; `Error`
    /// with a message where they meet at none
    fn meet(&mut self, op: BinOp, at: ExprId, lhs: ExprId, rhs: ExprId) -> TypeId {
        let lt = self.out.exprs[lhs.index()];
        let rt = self.out.exprs[rhs.index()];
        let lu = self.out.consts[lhs.index()].clone();
        let ru = self.out.consts[rhs.index()].clone();
        match (lu, ru) {
            (Some(li), Some(ri)) => {
                // Constants that meet each other are one constant expression
                match self.default_of(&[&li, &ri]) {
                    Ok(t) => {
                        let a = self.settle(lhs, t, true);
                        let b = self.settle(rhs, t, true);
                        if a && b {
                            t
                        } else {
                            Types::ERROR
                        }
                    }
                    Err(w) => {
                        self.error(Site::Expr(at), format!("cannot assign int({w}) to i64"));
                        Types::ERROR
                    }
                }
            }
            (Some(ci), None) | (None, Some(ci)) => {
                let (c, other, ot) = if self.out.consts[lhs.index()].is_some() { (lhs, rhs, rt) } else { (rhs, lhs, lt) };
                // A float literal beside an integer value: an f64 operation
                // if the integer widens to f64
                if ci.float && self.types.as_int(ot).is_some() {
                    if let Some(conv) = self.types.convert(ot, Types::F64) {
                        self.out.coerce[other.index()] = Coerce::Convert(conv, Types::F64);
                        return if self.settle(c, Types::F64, true) { Types::F64 } else { Types::ERROR };
                    }
                }
                if ot == Types::BOOL && !matches!(op, BinOp::Eq | BinOp::Ne) {
                    return self.bool_message(at, op);
                }
                if self.settle(c, ot, true) {
                    ot
                } else {
                    Types::ERROR
                }
            }
            (None, None) => {
                if lt == rt {
                    return lt;
                }
                match self.types.join(lt, rt) {
                    Some(j) => {
                        for (x, xt) in [(lhs, lt), (rhs, rt)] {
                            if let Some(c) = self.types.convert(xt, j) {
                                self.out.coerce[x.index()] = Coerce::Convert(c, j);
                            }
                        }
                        j
                    }
                    None => {
                        if (lt == Types::BOOL || rt == Types::BOOL) && !op.is_comparison() {
                            return self.bool_message(at, op);
                        }
                        let m = format!("mismatched operands for '{}': {} and {} (cast one side explicitly)", op.text(), self.display(lt), self.display(rt));
                        self.error(Site::Expr(at), m);
                        Types::ERROR
                    }
                }
            }
        }
    }

    /// The type of an operator other than a shift; `node` is where its
    /// errors are said (the right operand of a compound assignment)
    fn op_types(&mut self, op: BinOp, node: ExprId, lhs: ExprId, rhs: ExprId) -> TypeId {
        let lt = self.out.exprs[lhs.index()];
        let rt = self.out.exprs[rhs.index()];
        if self.types.is_error(lt) || self.types.is_error(rt) {
            return Types::ERROR;
        }
        if matches!(op, BinOp::LogicAnd | BinOp::LogicOr) {
            let a = self.coerce(lhs, Types::BOOL);
            let b = self.coerce(rhs, Types::BOOL);
            return if a && b { Types::BOOL } else { Types::ERROR };
        }
        let is_bool = |t: TypeId| t == Types::BOOL;
        if op.is_arithmetic() && (is_bool(lt) || is_bool(rt)) {
            return self.bool_message(node, op);
        }
        if op.is_comparison() && !matches!(op, BinOp::Eq | BinOp::Ne) && (is_bool(lt) || is_bool(rt)) {
            return self.bool_message(node, op);
        }
        let t = self.meet(op, node, lhs, rhs);
        if self.types.is_error(t) {
            return t;
        }
        if op.is_comparison() {
            if !self.types.is_numeric(t) && t != Types::BOOL {
                let m = format!("'{}' cannot be applied to {} and {}", op.text(), self.display(lt), self.display(rt));
                self.error(Site::Expr(node), m);
                return Types::ERROR;
            }
            return Types::BOOL;
        }
        if t == Types::BOOL {
            if op.is_bitwise() {
                return Types::BOOL;
            }
            return self.bool_message(node, op);
        }
        if (op == BinOp::Rem || op.is_bitwise()) && self.types.as_float(t).is_some() {
            let m = format!("'{}' needs integer operands, not {}", op.text(), self.display(t));
            self.error(Site::Expr(node), m);
            return Types::ERROR;
        }
        if !self.types.is_numeric(t) {
            let m = format!("'{}' cannot be applied to {} and {}", op.text(), self.display(lt), self.display(rt));
            self.error(Site::Expr(node), m);
            return Types::ERROR;
        }
        t
    }

    /// A shift or rotation (reference 4.2): done in the value's type, or the
    /// count's where it is wider or the value is a constant
    fn shift_types(&mut self, op: BinOp, node: ExprId, lhs: ExprId, rhs: ExprId, compound: bool) -> TypeId {
        let lt = self.out.exprs[lhs.index()];
        let rt = self.out.exprs[rhs.index()];
        if self.types.is_error(lt) || self.types.is_error(rt) {
            return Types::ERROR;
        }
        for t in [lt, rt] {
            if t == Types::BOOL {
                return self.bool_message(node, op);
            }
            let float = self.types.as_float(t).is_some() || self.out.consts.get(if t == lt { lhs.index() } else { rhs.index() }).cloned().flatten().is_some_and(|i| i.float);
            if float {
                let m = format!("'{}' needs integer operands, not {}", op.text(), self.display(if self.types.as_float(t).is_some() { t } else { Types::F64 }));
                self.error(Site::Expr(node), m);
                return Types::ERROR;
            }
        }
        let lu = self.out.consts[lhs.index()].is_some();
        let ru = self.out.consts[rhs.index()].is_some();
        match (lu, ru) {
            (true, true) => {
                // Shifts of two constants that are not computed exactly: in
                // the default type
                self.meet(op, node, lhs, rhs)
            }
            (false, true) => {
                if self.settle(rhs, lt, true) {
                    lt
                } else {
                    Types::ERROR
                }
            }
            (true, false) => {
                if self.settle(lhs, rt, true) {
                    rt
                } else {
                    Types::ERROR
                }
            }
            (false, false) => {
                let (Some(v), Some(c)) = (self.types.as_int(lt), self.types.as_int(rt)) else {
                    let m = format!("'{}' cannot be applied to {} and {}", op.text(), self.display(lt), self.display(rt));
                    self.error(Site::Expr(node), m);
                    return Types::ERROR;
                };
                let rotation = matches!(op, BinOp::Rotl | BinOp::Rotr);
                if c.bits <= v.bits || rotation || compound {
                    // The count is brought to the value's width
                    let held = |b: u16| if b <= 32 { 32 } else { b };
                    let target = self.types.int(held(v.bits), false);
                    match (held(c.bits), held(v.bits)) {
                        (32, 64) => self.out.coerce[rhs.index()] = Coerce::Convert(Conversion::ExtendI32 { signed: false }, target),
                        (64, 32) => self.out.coerce[rhs.index()] = Coerce::Convert(Conversion::WrapI64, target),
                        _ => {}
                    }
                    lt
                } else {
                    let w = self.types.int(c.bits, v.signed);
                    if let Some(conv) = self.types.convert(lt, w) {
                        self.out.coerce[lhs.index()] = Coerce::Convert(conv, w);
                    }
                    w
                }
            }
        }
    }

    fn cast(&mut self, e: ExprId, x: ExprId, to: TypeId) -> TypeId {
        let from = self.synth(x);
        if self.types.is_error(from) || self.types.is_error(to) {
            return self.set(e, Types::ERROR);
        }
        if let Some(info) = self.out.consts[x.index()].clone() {
            // A constant is computed in the target where it is a number of
            // the same kind, in its default type otherwise
            let target = if (info.float && self.types.as_float(to).is_some()) || (!info.float && self.types.is_numeric(to)) {
                to
            } else {
                match self.default_of(&[&info]) {
                    Ok(t) => t,
                    Err(w) => {
                        self.error(Site::Expr(x), format!("cannot assign int({w}) to i64"));
                        return self.set(e, Types::ERROR);
                    }
                }
            };
            if !self.settle(x, target, target != to) {
                return self.set(e, Types::ERROR);
            }
            if target == to {
                return self.set(e, to);
            }
            return self.cast_types(e, target, to);
        }
        self.cast_types(e, from, to)
    }

    fn cast_types(&mut self, e: ExprId, from: TypeId, to: TypeId) -> TypeId {
        let ok = from == to
            || (self.types.is_numeric(from) && self.types.is_numeric(to))
            || (from == Types::BOOL && self.types.is_numeric(to))
            || self.types.convert(from, to).is_some();
        if ok {
            self.set(e, to)
        } else if to == Types::BOOL && self.types.is_numeric(from) {
            let m = format!("cannot cast {} to bool: compare it instead (x != 0)", self.display(from));
            self.error(Site::Expr(e), m);
            self.set(e, Types::ERROR)
        } else {
            let m = format!("cannot cast {} to {}", self.display(from), self.display(to));
            self.error(Site::Expr(e), m);
            self.set(e, Types::ERROR)
        }
    }

    fn call(&mut self, e: ExprId, callee: ExprId, args: &[Arg]) -> TypeId {
        let body = self.body;
        let name = match body.expr(callee) {
            Expr::Name(n) => n.clone(),
            Expr::Local(l) => {
                let n = body.local(*l).name.clone();
                if BUILTINS.contains(&&*n) {
                    // A variable hides the program's function of the name,
                    // and the name is the builtin's again (reference 10)
                    self.error(Site::Expr(callee), format!("the builtin '{n}' is not supported by the new compiler yet"));
                } else {
                    self.error(Site::Expr(callee), format!("'{n}' is a variable, not a function"));
                }
                for a in args {
                    self.value(a.value);
                }
                return self.set(e, Types::ERROR);
            }
            Expr::TypeName(n) => {
                let n = n.clone();
                self.error(Site::Expr(callee), format!("a constructor ({n}) is not supported by the new compiler yet"));
                for a in args {
                    self.value(a.value);
                }
                return self.set(e, Types::ERROR);
            }
            _ => {
                self.synth(callee);
                for a in args {
                    self.value(a.value);
                }
                return self.set(e, Types::ERROR);
            }
        };
        match self.env.lookup(self.items, self.scope, &name) {
            Some((Ref::Func(f), _)) => {
                self.out.refs[callee.index()] = Some(Ref::Func(f));
                let sig = &self.env.funcs[f.index()];
                let params = sig.params.clone();
                let ret = sig.ret;
                if args.len() != params.len() {
                    let s = if params.len() == 1 { "" } else { "s" };
                    self.error(Site::Expr(callee), format!("'{name}' expected {} argument{s}, got {}", params.len(), args.len()));
                    for a in args {
                        self.value(a.value);
                    }
                    return self.set(e, ret);
                }
                for (i, (a, &p)) in args.iter().zip(params.iter()).enumerate() {
                    if a.name.is_some() {
                        self.error(Site::Expr(a.value), format!("'{name}' takes positional arguments"));
                    }
                    let before = self.out.diagnostics.len();
                    self.check(a.value, p);
                    // An argument's error says which argument it is
                    for d in &mut self.out.diagnostics[before..] {
                        if d.message.starts_with("cannot assign") {
                            d.message = format!("argument {}: {}", i + 1, d.message);
                        }
                    }
                }
                self.set(e, ret)
            }
            Some(_) => {
                self.error(Site::Expr(callee), format!("'{name}' is not a function"));
                for a in args {
                    self.value(a.value);
                }
                self.set(e, Types::ERROR)
            }
            None => {
                if let Some(prim) = self.types.primitive(&name) {
                    if ents_syntax::kind::is_primitive_type_name(&name) {
                        if args.len() != 1 {
                            self.error(Site::Expr(callee), format!("type cast '{name}' expects 1 argument, got {}", args.len()));
                            for a in args {
                                self.value(a.value);
                            }
                            return self.set(e, Types::ERROR);
                        }
                        if self.types.as_int(prim).is_some_and(|i| i.bits > 64) {
                            self.error(Site::Expr(callee), format!("{name} is not supported by the new compiler yet"));
                            return self.set(e, Types::ERROR);
                        }
                        return self.cast(e, args[0].value, prim);
                    }
                }
                self.unknown(callee, &name);
                for a in args {
                    self.value(a.value);
                }
                self.set(e, Types::ERROR)
            }
        }
    }

    // ----- if -----

    fn branch_value(&mut self, b: &Branch, expected: Option<TypeId>) -> BranchValue {
        let tail = match b {
            Branch::Expr(e) => Some(*e),
            Branch::Block(block) => {
                let Some((&last, rest)) = block.stmts.split_last() else { return BranchValue::NoValue };
                for &s in rest {
                    self.stmt(s);
                }
                match self.body.stmt(last) {
                    Stmt::Expr(e) => Some(*e),
                    Stmt::Return { when: None, .. } | Stmt::Break { when: None } | Stmt::Continue { when: None } => {
                        self.stmt(last);
                        return BranchValue::Leaves;
                    }
                    _ => {
                        self.stmt(last);
                        return BranchValue::NoValue;
                    }
                }
            }
        };
        let Some(e) = tail else { return BranchValue::NoValue };
        let t = match expected {
            Some(t) => self.check(e, t),
            None => self.synth(e),
        };
        if t == Types::UNIT {
            return BranchValue::NoValue;
        }
        BranchValue::Value(e)
    }

    fn check_if(&mut self, e: ExprId, how: IfUse) -> TypeId {
        let Expr::If { arms, else_branch } = self.body.expr(e).clone() else { return Types::ERROR };
        for (c, _) in &arms {
            self.cond(*c);
        }
        let branches: Vec<&Branch> = arms.iter().map(|(_, b)| b).chain(else_branch.iter()).collect();
        let expected = match how {
            IfUse::Statement | IfUse::Value(Some(Types::UNIT)) => None,
            IfUse::Value(x) => x,
        };
        let as_statement = how == IfUse::Statement || how == IfUse::Value(Some(Types::UNIT)) || else_branch.is_none();
        if as_statement {
            for b in &branches {
                match b {
                    Branch::Block(block) => self.stmts(block),
                    Branch::Expr(x) => self.expr_stmt(*x),
                }
            }
            if let (IfUse::Value(Some(t)), None) = (how, &else_branch) {
                if t != Types::UNIT && !self.types.is_error(t) {
                    let m = format!("an if without an else has no value: expected {}", self.display(t));
                    self.error(Site::Expr(e), m);
                    return self.set(e, Types::ERROR);
                }
            }
            return self.set(e, Types::UNIT);
        }
        let values: Vec<BranchValue> = branches.iter().map(|b| self.branch_value(b, expected)).collect();
        if let Some(t) = expected {
            for (b, v) in branches.iter().zip(&values) {
                if *v == BranchValue::NoValue && !self.types.is_error(t) {
                    let m = format!("this branch has no value: expected {}", self.display(t));
                    let range = self.branch_range(b);
                    self.error_at(range, m);
                }
            }
            return self.set(e, t);
        }
        if values.contains(&BranchValue::NoValue) {
            // Its value is (): the values of the other branches are dropped
            for v in &values {
                if let BranchValue::Value(x) = v {
                    if self.out.consts[x.index()].is_some() {
                        self.settle_default(*x);
                    }
                }
            }
            return self.set(e, Types::UNIT);
        }
        let tails: Vec<ExprId> = values.iter().filter_map(|v| if let BranchValue::Value(x) = v { Some(*x) } else { None }).collect();
        if tails.is_empty() {
            return self.set(e, Types::UNIT);
        }
        // The typed branches meet at one type (reference 5.1, "As a value")
        let mut joined: Option<TypeId> = None;
        for &x in &tails {
            let t = self.out.exprs[x.index()];
            if self.out.consts[x.index()].is_some() {
                continue;
            }
            if self.types.is_error(t) {
                return self.set(e, Types::ERROR);
            }
            joined = match joined {
                None => Some(t),
                Some(j) => match self.types.join(j, t) {
                    Some(k) => Some(k),
                    None => {
                        let m = format!("branches have different types: {} and {} (cast one explicitly)", self.display(t), self.display(j));
                        self.error(Site::Expr(x), m);
                        return self.set(e, Types::ERROR);
                    }
                },
            };
        }
        let Some(mut t) = joined else {
            // Every branch a constant: the `if` is one, of a value known
            // when it runs
            let infos: Vec<ConstInfo> = tails.iter().filter_map(|x| self.out.consts[x.index()].clone()).collect();
            let float = infos.iter().any(|i| i.float);
            let mut witness = BigInt::zero();
            let mut wp = false;
            let mut max_lit = BigInt::zero();
            for i in &infos {
                if abs_gt(&i.witness, &witness) {
                    witness = i.witness.clone();
                    wp = i.witness_pattern;
                }
                if abs_gt(&i.max_lit, &max_lit) {
                    max_lit = i.max_lit.clone();
                }
            }
            let pattern = infos.iter().any(|i| i.pattern);
            let ty = self.types.intern(TypeData::Untyped { float });
            self.out.consts[e.index()] = Some(ConstInfo { float, pattern, witness, witness_pattern: wp, max_lit });
            return self.set(e, ty);
        };
        // A constant takes the type of the others where it holds it, its own
        // default otherwise, which the others widen to
        for &x in &tails {
            let Some(info) = self.out.consts[x.index()].clone() else { continue };
            if self.witness_fits(&info, t) && !(info.float && self.types.as_int(t).is_some()) {
                continue;
            }
            let d = match self.default_of(&[&info]) {
                Ok(d) => d,
                Err(w) => {
                    self.error(Site::Expr(x), format!("cannot assign int({w}) to i64"));
                    return self.set(e, Types::ERROR);
                }
            };
            if self.types.convert(t, d).is_some() {
                t = d;
            } else {
                let m = format!("branches have different types: {} and {} (cast one explicitly)", self.display(self.out.exprs[x.index()]), self.display(t));
                self.error(Site::Expr(x), m);
                return self.set(e, Types::ERROR);
            }
        }
        for &x in &tails {
            self.coerce(x, t);
        }
        self.set(e, t)
    }

    /// The tails of an `if`'s branches that give a value
    fn if_tails(&self, e: ExprId) -> Vec<ExprId> {
        let Expr::If { arms, else_branch } = self.body.expr(e) else { return Vec::new() };
        arms.iter()
            .map(|(_, b)| b)
            .chain(else_branch.iter())
            .filter_map(|b| match b {
                Branch::Expr(x) => Some(*x),
                Branch::Block(block) => match block.stmts.last().map(|&s| self.body.stmt(s)) {
                    Some(Stmt::Expr(x)) => Some(*x),
                    _ => None,
                },
            })
            .collect()
    }

    /// A constant whose value is known only when it runs (an `if` of
    /// constants) takes a type: each part that is known is computed in it,
    /// the rest is done in it. Iterative, by a work list.
    fn retype(&mut self, e: ExprId, to: TypeId) -> bool {
        let mut work = vec![e];
        let mut ok = true;
        while let Some(x) = work.pop() {
            if self.out.consts[x.index()].is_none() {
                continue;
            }
            match eval::eval_in(&self.ctx(), self.body, &self.out, x, to) {
                Ok(v) => {
                    self.out.coerce[x.index()] = Coerce::Settle(to, v);
                    continue;
                }
                Err(EvalError::Message(m)) => {
                    self.error(Site::Expr(x), m);
                    ok = false;
                    continue;
                }
                Err(EvalError::NotConstant) => {}
            }
            self.out.consts[x.index()] = None;
            self.out.exprs[x.index()] = to;
            match self.body.expr(x) {
                Expr::Paren(y) | Expr::Unary { expr: y, .. } => work.push(*y),
                Expr::Binary { lhs, rhs, .. } => {
                    work.push(*rhs);
                    work.push(*lhs);
                }
                Expr::If { .. } => work.extend(self.if_tails(x)),
                _ => {
                    self.error(Site::Expr(x), "this constant cannot be computed");
                    ok = false;
                }
            }
        }
        ok
    }

    fn branch_range(&self, b: &Branch) -> TextRange {
        match b {
            Branch::Expr(e) => self.range(Site::Expr(*e)),
            Branch::Block(block) => match (block.stmts.first(), block.stmts.last()) {
                (Some(&f), Some(&l)) => self.range(Site::Stmt(f)).cover(self.range(Site::Stmt(l))),
                _ => TextRange::default(),
            },
        }
    }
}

impl FuncItem {
    /// Where the `i`th result is written
    pub fn results_range(&self, i: usize) -> TextRange {
        match &self.results {
            Results::Named(fields) => fields.get(i).map(|f| f.1.range).unwrap_or(self.name_range),
            Results::One(t) => t.range,
            Results::Several(ts) => ts.get(i).map(|t| t.range).unwrap_or(self.name_range),
            Results::None => self.name_range,
        }
    }
}

/// Every name a body's expressions read, for tools
pub fn names_read(body: &Body) -> FxHashSet<Name> {
    body.exprs.iter().filter_map(|e| if let Expr::Name(n) = e { Some(n.clone()) } else { None }).collect()
}

#[allow(dead_code)]
fn float_ty(t: &Types, id: TypeId) -> Option<FloatTy> {
    t.as_float(id)
}

/// The export name of a test: `test:` and its path, names joined by `__`,
/// every character that is not a letter, digit or `_` made `_`
pub fn test_export_name(path: &[String]) -> String {
    let joined: Vec<String> = path.iter().map(|p| p.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect()).collect();
    format!("test:{}", joined.join("__"))
}

impl TestItem {
    /// Whether the test runs: a group's statements never do, its tests do
    pub fn runs(&self) -> bool {
        self.children.is_empty()
    }
}
