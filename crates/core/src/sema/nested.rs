//! Nested functions (reference 3.4): a function declared in a body is a
//! function of the module that takes the variables it uses of the function
//! around it as parameters after its own, and gives back the ones it assigns
//! as results after its own.
//!
//! The function around it is set aside while the nested one is checked
//! (`Outer`), and a name that is a variable there becomes a capture where it
//! is first used. What a call passes and takes back is worked out where the
//! module is written (`lower.rs`), from the captures of the function called.

use std::collections::{HashMap, HashSet};

use super::check::{Assigned, Binding, Checker, Frame, FuncInfo, Named, Scope, Symbol, Takes};
use super::consts::LitSet;
use super::flow::{Flow, Registers};
use super::hints::{Cause, Hints};
use super::hir::{self, FuncId, LocalId, Stmt};
use super::modules::Called;
use super::names::Kind;
use super::numbers::param_name;
use super::sums::Sums;
use super::types::TyId;
use super::writes::{BlockAt, Capturing, Frozen, Part, Setting};
use crate::diag::Diagnostic;
use crate::order::sort_by_key;
use crate::span::Span;
use crate::syntax::ast::{
    self, Ast, Body, Cond, Decl, ExprId, ExprKind, LetPatternElem, LetPatternKind, ParamKind, PatternElem, PatternKind, StmtId, StmtKind,
};
use crate::syntax::parser::is_primitive;

/// A name a function declares itself, wherever in its body: a parameter, a
/// variable or a nested function, with the block it is declared in.
pub struct OwnName {
    pub at: u32,
    pub func: bool,
    pub block: Span,
}

pub type OwnNames = HashMap<String, Vec<OwnName>>;

/// What is known of the function being checked.
#[derive(Default)]
pub struct FuncCx {
    pub id: FuncId,
    /// Its name in the module: `order.bump` for `bump` declared in `order`
    pub path: String,
    pub own: OwnNames,
    /// The variables of the function around it that it uses
    pub captures: Vec<hir::Capture>,
    /// Of a nested function: where its declaration starts
    pub nested: Option<u32>,
    /// Of a test or a group: its name as written
    pub test: Option<String>,
    /// A test that holds tests: its statements are never run
    pub group: bool,
    /// The variables of its named results, `-> (total: u32)`
    pub results: Vec<LocalId>,
    /// Those the body has assigned
    pub results_claimed: Vec<LocalId>,
    /// The variables declared with the name of a named result, each with
    /// the result: a result is asked for a value by its name, so where
    /// such a variable has one the result has
    pub result_names: Vec<(LocalId, LocalId)>,
    pub inline: bool,
    /// Its loop variables, each with where its name is written
    pub loop_vars: Vec<(LocalId, u32)>,
    /// The variables said to be unassigned: each is said once
    pub unassigned: Vec<LocalId>,
    /// Its statements so far (`hir::Func::stmts`)
    pub stmts: Vec<(u32, u32, u32)>,
    /// What its body takes in so far (reference 2.12)
    pub takes: Takes,
}

/// The function around a nested function, as it is where that one is declared.
pub struct Outer<'a> {
    pub locals: Vec<hir::Local>,
    let_values: HashMap<LocalId, (Span, LitSet)>,
    pub scopes: Vec<Scope>,
    frames: Vec<Frame>,
    deferring: Option<usize>,
    pub(super) state: Assigned,
    gone: Flow,
    pub(super) registers: Registers,
    pub(super) sums: Sums,
    hints: Hints,
    cause: Cause,
    blocks: Vec<BlockAt<'a>>,
    settings: Vec<Setting>,
    pub(super) capturing: Option<Capturing>,
    frozen: Option<Frozen>,
    branches: Option<(Assigned, Assigned)>,
    pending: Option<Vec<(LocalId, u32)>>,
    result: TyId,
    pub cx: FuncCx,
}

/// The names a function declares, from its syntax alone. Those of its
/// nested functions' bodies are theirs.
pub fn own_names(ast: &Ast, f: &ast::FuncDecl, span: Span) -> OwnNames {
    let mut names = OwnNames::new();
    for param in &f.sig.params {
        if let ParamKind::Value { name: Some(name), .. } = &param.kind {
            add(&mut names, name, span, false);
        }
    }
    match &f.body {
        Body::Block(block) => stmts_names(ast, &ast.block(*block).stmts, span, &mut names),
        Body::Arrow(value) => expr_names(ast, *value, span, &mut names),
    }
    names
}

/// The same of a test, or of a group of them.
pub fn test_names(ast: &Ast, items: &[StmtId], span: Span) -> OwnNames {
    let mut names = OwnNames::new();
    stmts_names(ast, items, span, &mut names);
    names
}

fn add(names: &mut OwnNames, name: &ast::Name, block: Span, func: bool) {
    names.entry(name.text.clone()).or_default().push(OwnName { at: name.span.start, func, block });
}

fn stmts_names(ast: &Ast, stmts: &[StmtId], block: Span, names: &mut OwnNames) {
    for &id in stmts {
        let expr = |e: ExprId, names: &mut OwnNames| expr_names(ast, e, block, names);
        match &ast.stmt(id).kind {
            StmtKind::Item(decl) => {
                if let ast::DeclKind::Func(ast::FuncDecl { name: Some(name), .. }) = &decl.kind {
                    add(names, name, block, true);
                }
            }
            StmtKind::Let { pattern, value, .. } => {
                pattern_names(pattern, block, names);
                if let Some(value) = value {
                    expr(*value, names);
                }
            }
            StmtKind::While { cond, body } => {
                cond_names(ast, cond, block, names);
                block_names(ast, *body, names);
            }
            StmtKind::For { index, value, iter, body } => {
                for name in index.iter().chain(Some(value)).filter_map(|n| n.name.as_ref()) {
                    add(names, name, block, false);
                }
                expr(*iter, names);
                block_names(ast, *body, names);
            }
            StmtKind::Loop { body, .. } | StmtKind::Do { body, .. } => block_names(ast, *body, names),
            StmtKind::Return { value, when } => {
                for e in value.iter().chain(when) {
                    expr(*e, names);
                }
            }
            StmtKind::Break { when, .. } | StmtKind::Continue { when, .. } => {
                if let Some(when) = when {
                    expr(*when, names);
                }
            }
            StmtKind::Defer(e) | StmtKind::Assert(e) | StmtKind::Expr(e) => expr(*e, names),
            StmtKind::PatternAssign { value, .. } => expr(*value, names),
            StmtKind::Assign { target, value, .. } => {
                expr(*target, names);
                expr(*value, names);
            }
        }
    }
}

fn block_names(ast: &Ast, block: ast::BlockId, names: &mut OwnNames) {
    let block = ast.block(block);
    stmts_names(ast, &block.stmts, block.span, names);
}

fn pattern_names(pattern: &ast::Pattern, block: Span, names: &mut OwnNames) {
    match &pattern.kind {
        PatternKind::Name(name) => add(names, name, block, false),
        PatternKind::Discard => {}
        PatternKind::Tuple(elems) => {
            for elem in elems {
                match elem {
                    PatternElem::Positional(inner) => pattern_names(inner, block, names),
                    PatternElem::Named { binding, .. } => {
                        if let Some(name) = binding {
                            add(names, name, block, false);
                        }
                    }
                }
            }
        }
    }
}

fn cond_names(ast: &Ast, cond: &Cond, block: Span, names: &mut OwnNames) {
    match cond {
        Cond::Expr(e) => expr_names(ast, *e, block, names),
        Cond::Let { pattern, value, .. } => {
            match &pattern.kind {
                LetPatternKind::Binding(Some(name)) => add(names, name, block, false),
                LetPatternKind::Constructor { elems, .. } => {
                    for elem in elems {
                        match elem {
                            LetPatternElem::Named { binding, .. } => {
                                if let Some(name) = binding {
                                    add(names, name, block, false);
                                }
                            }
                            LetPatternElem::Positional(Some(name)) => add(names, name, block, false),
                            LetPatternElem::Positional(None) => {}
                        }
                    }
                }
                LetPatternKind::Binding(None) | LetPatternKind::Variant(_) => {}
            }
            expr_names(ast, *value, block, names);
        }
    }
}

fn expr_names(ast: &Ast, id: ExprId, block: Span, names: &mut OwnNames) {
    let expr = |e: ExprId, names: &mut OwnNames| expr_names(ast, e, block, names);
    match &ast.expr(id).kind {
        ExprKind::Paren(a) | ExprKind::Deref(a) => expr(*a, names),
        ExprKind::Unary { operand: a, .. }
        | ExprKind::Cast { expr: a, .. }
        | ExprKind::Annotation { expr: a, .. }
        | ExprKind::Field { expr: a, .. }
        | ExprKind::TupleIndex { expr: a, .. }
        | ExprKind::Pun { expr: a, .. } => expr(*a, names),
        ExprKind::Tuple(args) => {
            for arg in args {
                if let Some(value) = arg.value {
                    expr(value, names);
                }
            }
        }
        ExprKind::Array(elements) => {
            for e in elements {
                expr(*e, names);
            }
        }
        ExprKind::Repeat { value: a, count: b } | ExprKind::Binary { lhs: a, rhs: b, .. } | ExprKind::Index { expr: a, index: b } => {
            expr(*a, names);
            expr(*b, names);
        }
        ExprKind::Call { callee, args } => {
            expr(*callee, names);
            for arg in args {
                if let Some(value) = arg.value {
                    expr(value, names);
                }
            }
        }
        ExprKind::Range { expr: a, from, to } => {
            expr(*a, names);
            for e in from.iter().chain(to) {
                expr(*e, names);
            }
        }
        ExprKind::If { branches, else_block } => {
            for branch in branches {
                cond_names(ast, &branch.cond, block, names);
                block_names(ast, branch.block, names);
            }
            if let Some(otherwise) = else_block {
                block_names(ast, *otherwise, names);
            }
        }
        _ => {}
    }
}

/// A variable or a nested function that a name is, where it is looked up.
#[derive(Clone, Copy)]
pub struct Found {
    pub local: LocalId,
    pub loop_var: bool,
    pub param: bool,
}

/// What a declaration of a module or of a test is, as a message about
/// another of its name says it.
fn declared_as(symbol: Symbol) -> Option<&'static str> {
    match symbol {
        Symbol::Global(_) => Some("a global"),
        Symbol::Def(_) => Some("a def"),
        Symbol::Func(_) | Symbol::Generic(_) => Some("a function of the module"),
        Symbol::Data(_) => Some("a data block"),
        Symbol::Type(_) | Symbol::TypeFunc(_) | Symbol::Given | Symbol::Number | Symbol::Variant(..) | Symbol::Other => None,
    }
}

impl<'a> Checker<'a> {
    /// Sets the function being checked aside, for one declared in it.
    pub fn enter(&mut self, cx: FuncCx, result: TyId) {
        use std::mem::{replace, take};
        let sums = self.sums.nested();
        let outer = Outer {
            locals: take(&mut self.locals),
            let_values: take(&mut self.let_values),
            scopes: take(&mut self.scopes),
            frames: take(&mut self.frames),
            deferring: self.deferring.take(),
            state: self.state.replace(Flow::default()),
            gone: take(&mut self.gone),
            registers: take(&mut self.registers),
            sums: replace(&mut self.sums, sums),
            hints: take(&mut self.hints),
            cause: self.cause,
            blocks: take(&mut self.blocks),
            settings: take(&mut self.settings),
            capturing: self.capturing.take(),
            frozen: self.frozen.take(),
            branches: self.branches.take(),
            pending: self.pending.take(),
            result: replace(&mut self.result, result),
            cx: replace(&mut self.cx, cx),
        };
        self.outer.push(outer);
        self.scopes.push(Scope::default());
    }

    /// Takes up the function around the nested one again. Gives the nested
    /// function's variables and what is known of it.
    pub fn leave_nested(&mut self) -> (Vec<hir::Local>, FuncCx) {
        use std::mem::replace;
        let outer = self.outer.pop().expect("a function around the nested one");
        let locals = replace(&mut self.locals, outer.locals);
        self.let_values = outer.let_values;
        self.scopes = outer.scopes;
        self.frames = outer.frames;
        self.deferring = outer.deferring;
        self.state = outer.state;
        self.gone = outer.gone;
        self.registers = outer.registers;
        self.sums = outer.sums;
        self.finish_range_hints();
        self.hints = outer.hints;
        self.cause = outer.cause;
        self.blocks = outer.blocks;
        self.settings = outer.settings;
        self.capturing = outer.capturing;
        self.frozen = outer.frozen;
        self.branches = outer.branches;
        self.pending = outer.pending;
        self.result = outer.result;
        let mut cx = replace(&mut self.cx, outer.cx);
        self.funcs[cx.id.0 as usize].takes = std::mem::take(&mut cx.takes);
        (locals, cx)
    }

    /// The variable a name is, at `at`. A variable of the function around a
    /// nested one is captured where it is first named.
    pub fn lookup_local<'n>(&mut self, name: impl Into<Called<'n>>) -> Option<Found> {
        let name = name.into();
        let (Named::Local { local, loop_var, param }, level, _) = self.scoped(name)? else { return None };
        let Called { text: name, at } = name;
        if level == 0 {
            return Some(Found { local, loop_var, param });
        }
        // A variable of a group never has a value
        let around = &self.outer[self.outer.len() - level];
        if around.cx.group {
            let group = around.cx.test.clone().unwrap_or_default();
            let user = if level == 1 && self.cx.nested.is_some() { "a function declared at its top" } else { "a test nested in it" };
            let ty = around.locals[local.0 as usize].ty;
            let said = self.diagnostics.len();
            self.error(
                at,
                format!("'{name}' is a variable of the group \"{group}\", whose statements are never run (12.3): {user} cannot use it"),
            );
            if level == 1 && self.cx.nested.is_some() && self.diagnostics.len() > said {
                self.group_uses.push((local, said));
            }
            let local = self.new_local(name, ty, at);
            self.assign(local);
            return Some(Found { local, loop_var, param });
        }
        if level > 1 {
            return None;
        }
        let local = self.capture(local, at);
        Some(Found { local, loop_var, param })
    }

    /// The type of the variable or global a name is here, with nothing
    /// said of it and nothing captured: what a look ahead asks.
    pub fn type_of_name(&self, name: &ast::Name) -> Option<TyId> {
        if let Some((Named::Local { local, .. }, level, _)) = self.scoped(name) {
            let locals = if level == 0 { &self.locals } else { &self.outer[self.outer.len() - level].locals };
            return locals.get(local.0 as usize).map(|local| local.ty);
        }
        match self.symbol_named(name) {
            Some(Symbol::Global(id)) => Some(self.globals[id.0 as usize].ty),
            _ => None,
        }
    }

    /// The nested function's own variable for a variable of the function
    /// around it, which it takes as a parameter from here on.
    pub(super) fn capture(&mut self, theirs: LocalId, at: u32) -> LocalId {
        if let Some(capture) = self.cx.captures.iter().find(|c| c.outer == theirs) {
            return capture.local;
        }
        let outer = self.outer.last().expect("a function to capture from");
        let variable = &outer.locals[theirs.0 as usize];
        let (name, ty) = (variable.name.clone(), variable.ty);
        let assigned = match &outer.state {
            None => true,
            Some(state) => state.has(theirs),
        };
        // (one that was refused a def's name is still read as the def here)
        let hidden = outer.scopes.iter().flat_map(|scope| &scope.behind).find(|b| b.local == theirs);
        let binding = hidden.or_else(|| outer.scopes.iter().flat_map(|scope| &scope.names).find(|b| b.local == theirs));
        let hidden = hidden.is_some();
        let (declared, loop_var, param) = binding.map_or((0, false, false), |b| (b.at, b.loop_var, b.param));
        let local = self.new_local(&name, ty, declared);
        // (it has its value from the call: nothing writes it here)
        if let Some(state) = &mut self.state {
            state.assign(local);
        }
        self.captured(theirs, local);
        self.cx.captures.push(hir::Capture { outer: theirs, local, written: false });
        let bound = Binding { name: name.clone(), local, at: declared, loop_var, param, own: None, first: None };
        if hidden {
            self.scopes[0].behind.push(bound);
        } else {
            self.scopes[0].bind(bound);
        }
        if !assigned {
            self.flow_error(
                at,
                format!("'{name}' may be unassigned here: a nested function captures it where the function is declared, so assign it before that"),
                true,
            );
            // (said once: the function around it goes on as if it had a value)
            if let Some(state) = self.outer.last_mut().and_then(|outer| outer.state.as_mut()) {
                state.assign(theirs);
            }
        }
        local
    }

    /// A variable is assigned: a captured one is given back.
    pub fn gives_back(&mut self, local: LocalId) {
        if let Some(capture) = self.cx.captures.iter_mut().find(|c| c.local == local) {
            capture.written = true;
        }
    }

    /// The nested function a name is, where it is seen: `Some(None)` for one
    /// that was refused and is known by its name alone.
    pub fn lookup_nested(&self, name: &ast::Name) -> Option<Option<FuncId>> {
        match self.scoped(name)? {
            (Named::Func(id), ..) => Some(id),
            _ => None,
        }
    }

    /// Of a nested function in scope: whether a test declares it, and not a
    /// function.
    pub fn nested_in_test(&self, name: &ast::Name) -> bool {
        match self.scoped(name) {
            Some((_, level, _)) if level > 0 => self.outer[self.outer.len() - level].cx.test.is_some(),
            _ => self.cx.test.is_some(),
        }
    }

    /// Whether a `do` or a `loop` of a function around this one has the
    /// name: a nested function's `break` and `continue` stay in it.
    pub fn names_outside(&self, label: &str) -> bool {
        self.outer.iter().any(|outer| outer.frames.iter().any(|f| f.named(label)))
    }

    /// A call of a nested function passes what it captures and takes back
    /// what it writes: called from another nested function, those are that
    /// one's captures too. A call of itself captures nothing more, and
    /// writes what its body writes: the body is not checked yet, so that
    /// is what its syntax says (`Capturing::own`).
    pub fn nested_call(&mut self, id: FuncId, at: u32) {
        if id == self.cx.id {
            // (of what it takes: its own variables are the call's own)
            self.writes_own();
            return;
        }
        let callee = &self.funcs[id.0 as usize];
        let Some(captures) = callee.captures.clone() else { return };
        // (the registers of a variable that its body was seen to write:
        // the others it gives back as it took them)
        let (writes, kept) = (callee.writes.clone(), callee.kept.clone());
        let registers = |name: &str, count: u32| match &writes {
            Some(writes) => writes.registers(name, count),
            None => vec![Part::whole(count)],
        };
        // Called in the function that declares it, the variables are that
        // one's own; in a function declared beside it, that one's captures
        let depth = self.outer.len();
        if callee.home == depth {
            self.calls_nested(&kept, false);
            // (what it writes holds what it gives back)
            for (theirs, written) in captures {
                if written {
                    let count = self.types().count(self.locals[theirs.0 as usize].ty) as u32;
                    for part in registers(&self.locals[theirs.0 as usize].name, count) {
                        self.write(theirs, part);
                    }
                }
            }
            return;
        }
        if callee.home + 1 != depth {
            return;
        }
        let captures: Vec<(LocalId, bool)> = captures.into_iter().map(|(theirs, written)| (self.capture(theirs, at), written)).collect();
        self.calls_nested(&kept, true);
        for (local, written) in captures {
            if written {
                self.gives_back(local);
                // (what it held, it holds no more)
                let count = self.types().count(self.locals[local.0 as usize].ty) as u32;
                for part in registers(&self.locals[local.0 as usize].name, count) {
                    self.write(local, part);
                }
            }
        }
    }

    /// What a name that nothing is known by is, where the function declares a
    /// nested function of the name, or declares the variable after the nested
    /// function that names it.
    pub fn unseen_name(&self, name: &str, at: u32) -> Option<String> {
        // (a test is not looked past: what the groups around it declare
        // after it is nothing to it)
        let mut functions = std::iter::once(&self.cx).chain(self.outer.iter().rev().map(|outer| &outer.cx));
        let mut past_test = false;
        while let Some(cx) = functions.next().filter(|_| !past_test) {
            past_test = cx.test.is_some();
            let funcs: Vec<&OwnName> = cx.own.get(name).into_iter().flatten().filter(|own| own.func).collect();
            if funcs.is_empty() {
                continue;
            }
            let before = funcs.iter().any(|own| own.at > at && at >= own.block.start && at < own.block.end);
            return Some(if before {
                format!("'{name}' is used before its declaration: a nested function is seen from its declaration to the end of its block, so it calls itself and those declared before it")
            } else {
                format!("'{name}' is seen only in the block it is declared in")
            });
        }
        let declared = self.cx.nested?;
        let around = &self.outer.last()?.cx;
        let later = around.own.get(name).into_iter().flatten().any(|own| !own.func && own.at > declared);
        let own_name = self.cx.path.rsplit('.').next().unwrap_or("");
        later.then(|| format!("'{name}' is declared after '{own_name}': a nested function uses only the variables declared before it"))
    }

    /// Where the function declares a nested function of this name before
    /// `at`: no variable declared at `at` has the name then. Gives the first
    /// declaration of the name in the function.
    pub fn nested_named_before(&self, name: &str, at: u32) -> Option<u32> {
        let own = self.cx.own.get(name)?;
        if !own.iter().any(|own| own.func && own.at < at && !self.notes.body.refused_nested.contains_key(&own.at)) {
            return None;
        }
        own.iter().filter(|own| own.at < at).map(|own| own.at).min()
    }

    /// The function whose body is checked, as a message names it.
    fn shown_function(&self) -> String {
        match &self.cx.test {
            Some(test) => format!("test \"{test}\""),
            None if self.cx.path.is_empty() => "'anonymous'".to_string(),
            None => format!("'{}'", self.cx.path),
        }
    }

    pub fn own_name_error(&self, name: &str, first: u32) -> String {
        let whole = if self.cx.test.is_some() { "test" } else { "function" };
        let (shown, first) = (self.shown_function(), self.line_col(first));
        format!("'{name}' is already declared in {shown}: a nested function's name is its own in the whole {whole} that declares it (first declared at {first})")
    }

    /// What already has a name where a nested function is declared, as a
    /// message names it, and where it is declared.
    pub fn taken<'n>(&self, name: impl Into<Called<'n>>) -> Option<(&'static str, Option<u32>)> {
        let name = name.into();
        match self.scoped(name) {
            // (one whose name was taken: what had it has it first)
            Some((Named::Func(_), _, at)) => {
                let had = self.notes.body.refused_nested.get(&at).copied().flatten();
                return had.or(Some(("a nested function in scope", Some(at))));
            }
            Some((Named::Own(symbol), _, at)) => return declared_as(symbol).map(|kind| (kind, Some(at))),
            // (a group's variable is none that can be used)
            Some((Named::Local { .. }, level, _)) if level > 0 && self.outer[self.outer.len() - level].cx.group => {}
            Some((Named::Local { loop_var, param, .. }, _, at)) => {
                // (of a name declared again: what had it first)
                if let Some(first) = self.first_named(name.text) {
                    return Some(first);
                }
                let kind = if param {
                    "a parameter"
                } else if loop_var {
                    "a loop variable in scope"
                } else {
                    match self.bound_by(name.text) {
                        Some("if let") => "an if let binding in scope",
                        Some(_) => "a while let binding in scope",
                        None => "a variable in scope",
                    }
                };
                return Some((kind, Some(at)));
            }
            None => {}
        }
        if self.given_func(name).is_some() {
            return Some(("a parameter", self.given_at(name)));
        }
        let at = self.module_at(name.at).declared(name.text).map(|declared| declared.at);
        if matches!(self.lookup_symbol(name)?, Symbol::Number) {
            return Some(("a comptime value parameter", self.given_at(name)));
        }
        declared_as(self.lookup_symbol(name)?).map(|kind| (kind, at))
    }

    /// Of a variable an `if let` or a `while let` binds: which of the two.
    fn bound_by(&self, name: &str) -> Option<&'static str> {
        let levels = std::iter::once(&self.scopes).chain(self.outer.iter().rev().map(|outer| &outer.scopes));
        levels.flat_map(|scopes| scopes.iter().rev()).find(|scope| scope.named(name).is_some())?.let_word
    }

    /// What had a variable's name first, where the variable declares it
    /// again.
    fn first_named(&self, name: &str) -> Option<(&'static str, Option<u32>)> {
        let levels = std::iter::once(&self.scopes).chain(self.outer.iter().rev().map(|outer| &outer.scopes));
        levels.flat_map(|scopes| scopes.iter().rev()).find_map(|scope| scope.named(name))?.first
    }

    /// A `func` statement in a body.
    pub fn nested_function(&mut self, decl: &'a Decl, f: &'a ast::FuncDecl) {
        let ast = self.ast;
        let at = decl.span.start;
        let said_before = self.diagnostics.len();
        let in_test = self.cx.test.is_some();
        let inside = if in_test { "a test" } else { "a function" };
        if f.inline {
            self.error(at, format!("an inline function is declared at module level, not inside {inside}"));
        }
        if f.sig.params.iter().any(|p| p.comptime || matches!(p.kind, ParamKind::Type { .. })) {
            self.error(at, format!("a generic function is declared at module level, not inside {inside}"));
            // Known by name all the same, so that its uses say nothing more
            if let Some(name) = &f.name {
                self.bind_func(name, None);
            }
            return;
        }
        let Some(name) = &f.name else {
            let body = if in_test { "a test" } else { "a function body" };
            self.error(at, format!("a function declared in {body} needs a name: func name(x: T) -> R => ..."));
            return;
        };
        let name_at = name.span.start;
        // A nested function declares none of its own
        let deeper = self.cx.nested.is_some();
        if deeper {
            let around = if self.outer.last().is_some_and(|outer| outer.cx.test.is_some()) { "the test" } else { "the function" };
            let own_name = self.cx.path.rsplit('.').next().unwrap_or("").to_string();
            self.error(
                name_at,
                format!("a nested function cannot declare a function: declare '{}' before '{own_name}', in {around} around it", name.text),
            );
        }
        // Its name is new where it is declared, and its own in its function
        let mut bound = true;
        if !deeper {
            let what = if in_test { "a function declared in a test" } else { "a nested function" };
            let taken = self.taken(name);
            let own_first = self.cx.own.get(&name.text).into_iter().flatten().filter(|own| own.at < name_at).map(|own| own.at).min();
            if let Some((kind, first)) = taken {
                let shown = self.kind_declared(kind, first);
                let first = first.map_or(String::new(), |first| format!(" (first declared at {})", self.line_col(first)));
                self.error(name_at, format!("'{}' is already declared: {what} cannot reuse the name of {shown}{first}", name.text));
                self.notes.body.refused_nested.insert(name_at, taken);
                // The name stays what had it, unless that is a function
                bound = kind == "a function of the module";
            } else if let Some(first) = own_first {
                let message = self.own_name_error(&name.text, first);
                self.error(name_at, message);
                self.notes.body.refused_nested.insert(name_at, None);
            } else if is_primitive(&name.text) {
                self.no_primitive(name, name_at);
            } else {
                self.watched.nested.insert(name_at, name.text.clone());
                let place = format!("the body of {}", self.shown_function());
                self.replaces_builtin(&name.text, name_at, &place);
            }
        }
        // Its signature
        self.function_name(f);
        let around = self.signature.replace(&f.sig);
        self.signature_names(f);
        let (params, result) = self.signature_types(&f.sig);
        self.signature = around;
        let several = self.several_results(&f.sig);
        // (what is said of the registers it takes with what it captures,
        // which its body tells, is said here)
        let mut signature_said = self.diagnostics.len();
        let id = FuncId(self.funcs.len() as u32);
        let path = format!("{}.{}", self.cx.path, name.text);
        let home = self.outer.len();
        self.funcs.push(FuncInfo {
            several,
            captures: (!deeper).then(Vec::new),
            home,
            instance: self.instance_checked(),
            ..FuncInfo::new(path.clone(), params.clone(), result)
        });
        // (one in an inline function would be a function of each call's)
        if self.cx.inline {
            self.unsupported(decl.span, "a function declared in an inline function");
        }
        if bound {
            self.bind_func(name, Some(id));
        }
        if deeper {
            // (it is known by its name, so that its calls say nothing more)
            return;
        }
        // A parameter takes no name of a variable it could use
        for param in &f.sig.params {
            let ParamKind::Value { name: Some(param_name), .. } = &param.kind else { continue };
            if let Some((kind, first)) = self.taken(param_name) {
                if kind == "a def" || kind == "a global" || kind == "a function of the module" {
                    continue;
                }
                let first = first.map_or(String::new(), |first| format!(" (first declared at {})", self.line_col(first)));
                self.error(
                    param_name.span.start,
                    format!(
                        "'{}' is already declared: a parameter of a nested function cannot reuse the name of {kind}{first}",
                        param_name.text
                    ),
                );
            }
        }
        // Nor does its named result, which is a local in a block alone
        let results = match &f.body {
            Body::Block(_) => self.result_names(&f.sig),
            Body::Arrow(_) => Vec::new(),
        };
        for field in results {
            let Some(result_name) = &field.name else { continue };
            match self.taken(result_name) {
                Some((kind, first)) if !matches!(kind, "a def" | "a global" | "a function of the module") => {
                    let first = first.map_or(String::new(), |first| format!(" (first declared at {})", self.line_col(first)));
                    self.error(
                        result_name.span.start,
                        format!(
                            "'{}' is already declared: a result of a nested function cannot reuse the name of {kind}{first}",
                            result_name.text
                        ),
                    );
                }
                _ => {}
            }
        }
        // Its body, with the function around it set aside
        let cx = FuncCx {
            id,
            path: path.clone(),
            own: own_names(ast, f, decl.span),
            captures: Vec::new(),
            nested: Some(at),
            test: None,
            group: false,
            results: Vec::new(),
            results_claimed: Vec::new(),
            result_names: Vec::new(),
            inline: false,
            loop_vars: Vec::new(),
            unassigned: Vec::new(),
            stmts: Vec::new(),
            takes: Takes::default(),
        };
        let capturing = self.capturing(&f.body);
        let writes = std::rc::Rc::new(capturing.own().clone());
        self.enter(cx, result);
        self.capturing = Some(capturing);
        let (count, body) = self.signature_and_body(f, &params, result, decl.span);
        let ends = self.reached();
        let owner = format!("function '{}'", name.text);
        self.check_size(&owner, decl.span, self.counted(&f.body), &body, matches!(f.body, Body::Block(_)));
        let kept = self.capturing.take().map(|capturing| capturing.kept()).unwrap_or_default();
        let (locals, cx) = self.leave_nested();
        let mut captures = cx.captures;
        // (one that named a group's variable is taken to capture nothing)
        if self.cx.group {
            captures.clear();
        }
        // What a function at the top of a group uses of the group's
        // variables is said first, variable by variable, before what else
        // is wrong with the function
        let uses = std::mem::take(&mut self.group_uses);
        if !uses.is_empty() {
            let mut order: Vec<LocalId> = Vec::new();
            for (local, _) in &uses {
                if !order.contains(local) {
                    order.push(*local);
                }
            }
            let mut rest: Vec<Option<Diagnostic>> = self.diagnostics.drain(said_before..).map(Some).collect();
            let mut first = Vec::with_capacity(uses.len());
            for local in order {
                for (_, index) in uses.iter().filter(|(of, _)| *of == local) {
                    first.extend(rest[index - said_before].take());
                }
            }
            signature_said += uses.iter().filter(|(_, index)| *index >= signature_said).count();
            self.diagnostics.extend(first);
            self.diagnostics.extend(rest.into_iter().flatten());
        }
        sort_by_key(&mut captures, |c| c.outer);
        // Its wasm function takes its parameters and the registers of what
        // it captures, and gives back its results and those of what it writes
        {
            let count = |mut all: super::values::Registers, of: &mut dyn Iterator<Item = TyId>| {
                of.filter(|ty| !ty.is_error()).for_each(|ty| all.add(self.registers_of(ty)));
                all
            };
            let own = count(Default::default(), &mut params.iter().copied());
            let results = count(Default::default(), &mut std::iter::once(result));
            let taken = count(own, &mut captures.iter().map(|c| self.locals[c.outer.0 as usize].ty));
            let given = count(results, &mut captures.iter().filter(|c| c.written).map(|c| self.locals[c.outer.0 as usize].ty));
            let most = super::values::MAX_REGISTERS;
            let mut said = Vec::new();
            if own.n <= most && taken.n > most {
                said.push(format!(
                    "the parameters are {taken} registers with the variables '{}' captures, more than the {most} a wasm function takes — pass a large value by pointer",
                    name.text
                ));
            }
            if results.n <= most && given.n > most {
                said.push(format!(
                    "the results are {given} registers with the variables '{}' writes, more than the {most} a wasm function gives back — give a large value back through a pointer",
                    name.text
                ));
            }
            for (i, message) in said.into_iter().enumerate() {
                self.diagnostics.insert(signature_said + i, Diagnostic::error(Span::new(name_at, name_at), message));
            }
        }
        self.funcs[id.0 as usize].captures = Some(captures.iter().map(|c| (c.outer, c.written)).collect());
        self.funcs[id.0 as usize].writes = Some(writes);
        self.funcs[id.0 as usize].kept = std::rc::Rc::new(kept);
        self.nested_done.push(hir::Func {
            id,
            inline: false,
            stmts: hir::in_source_order(cx.stmts),
            name: format!("{}{path}", self.names().prefix),
            params: count,
            ty: TyId::ERROR,
            locals,
            result,
            body,
            ends,
            export: None,
            test: None,
            title: None,
            of_test: self.cx.test.is_some(),
            captures,
            nested_in: Some(self.cx.id),
            span: decl.span,
        });
    }

    /// The parameters' names, each of which is one parameter's: `once` is
    /// told of each that is.
    pub(super) fn param_names(&mut self, sig: &'a ast::FuncSig, mut once: impl FnMut(&mut Self, &'a ast::Name)) {
        let mut names = HashSet::new();
        // (a comptime one that has the name of another says so: `generics`)
        let comptime = |name: &str| sig.params.iter().any(|param| param.comptime && param_name(param) == name);
        for param in &sig.params {
            let ParamKind::Value { name: Some(name), ty } = &param.kind else { continue };
            let first = names.insert(name.text.as_str());
            if param.comptime && !matches!(self.ast.ty(*ty).kind, ast::TypeKind::Func { .. }) {
                continue;
            }
            if first {
                once(self, name);
            } else if !comptime(&name.text) {
                self.error(name.span.start, format!("parameter '{}' is declared twice", name.text));
            }
        }
    }

    /// What is wrong with the names of a signature, in the order written: a
    /// parameter's name is one parameter's and no def's, and so is the name
    /// of a block body's result.
    pub fn signature_names(&mut self, f: &'a ast::FuncDecl) {
        let def = |this: &Self, name: &ast::Name| match this.taken(name) {
            Some(("a def", first)) => Some(first.map_or(String::new(), |first| format!(" (first declared at {})", this.line_col(first)))),
            _ => None,
        };
        self.param_names(&f.sig, |this, name| {
            if let Some(first) = def(this, name) {
                this.error(
                    name.span.start,
                    format!("'{}' is already declared: a parameter cannot reuse the name of a def{first}", name.text),
                );
            }
        });
        // (each named result of a block body, in the order written)
        let results = if matches!(f.body, Body::Block(_)) { self.result_names(&f.sig) } else { Vec::new() };
        for field in results {
            let Some(name) = &field.name else { continue };
            let at = name.span.start;
            let named = |p: &ast::Param| matches!(&p.kind, ParamKind::Value { name: Some(n), .. } if n.text == name.text);
            if f.sig.params.iter().any(named) {
                self.error(at, format!("result '{}' is already a parameter", name.text));
            }
            if let Some(first) = def(self, name) {
                self.error(at, format!("'{}' is already declared: a named result cannot reuse the name of a def{first}", name.text));
            }
        }
    }

    /// Declares a parameter or a named result. One that has a def's name
    /// is refused (`signature_names`), and the name stays the def's value
    /// wherever it is read; where it is assigned, it is the variable.
    fn bind_in_body(&mut self, binding: Binding) {
        if matches!(self.taken((binding.name.as_str(), binding.at)), Some(("a def", _))) {
            self.scopes[0].behind.push(binding);
        } else {
            self.scopes[0].bind(binding);
        }
    }

    /// A function's parameters as its first variables, and its body.
    pub fn signature_and_body(&mut self, f: &'a ast::FuncDecl, types: &[TyId], result: TyId, span: Span) -> (usize, Vec<Stmt>) {
        let mut n = 0;
        // (what is given where the program is compiled is no variable)
        for param in f.sig.params.iter().filter(|param| !param.comptime) {
            let ParamKind::Value { name, ty: _ } = &param.kind else { continue };
            let ty = types[n];
            n += 1;
            let local = self.new_local(name.as_ref().map_or("", |n| n.text.as_str()), ty, name.as_ref().map_or(0, |n| n.span.start));
            self.assign(local);
            if let Some(name) = name {
                self.variable_declared(name, Kind::Param, local);
                let binding =
                    Binding { name: name.text.clone(), local, at: name.span.start, loop_var: false, param: true, own: None, first: None };
                self.bind_in_body(binding);
            }
        }
        let params = self.locals.len();
        // A named result is a variable of a block body, with no value yet
        let named = if matches!(f.body, Body::Block(_)) { self.result_names(&f.sig) } else { Vec::new() };
        let several = named.len() > 1;
        for (i, field) in named.iter().enumerate() {
            let Some(name) = &field.name else { continue };
            let at = name.span.start;
            let result = match self.types().fields(result) {
                Some(fields) if several => fields[i].ty,
                _ if several => TyId::ERROR,
                _ => result,
            };
            let local = self.new_local(&name.text, result, at);
            self.variable_declared(name, Kind::Variable, local);
            self.locals[local.0 as usize].result = true;
            self.locals[local.0 as usize].plain_if_one = true;
            // (one refused a parameter's name is the variable of the name
            // from there on, as any name declared again, and is not asked
            // for a value)
            if f.sig.params.iter().any(|p| matches!(&p.kind, ParamKind::Value { name: Some(n), .. } if n.text == name.text)) {
                self.assign(local);
            }
            self.bind_in_body(Binding { name: name.text.clone(), local, at, loop_var: false, param: false, own: None, first: None });
            self.cx.results.push(local);
        }
        self.flow.push(Vec::new());
        let body = match &f.body {
            Body::Block(block) => {
                let mut body = self.block(*block);
                let ends = self.reached();
                let named = !self.cx.results.is_empty();
                // The end of the body gives the named results back
                if named && ends {
                    let state = self.state.take();
                    let end = self.ast.block(*block).span.end.saturating_sub(1);
                    let value = self.read_result(&state, end);
                    body.push(Stmt::Return { value, when: None });
                }
                self.flow_said();
                if !named && !self.types().is_unit(result) && !result.is_error() && ends {
                    self.error(span.start, "a block body returns with 'return x'; for a single expression write '=> x'");
                }
                body
            }
            Body::Arrow(value) => {
                // (an expression with no value is what the function does
                // before it returns, and what it wrote goes back)
                let value = self.returned(*value);
                self.leaves();
                self.flow_said();
                let (at, mut body) = (value.span.start, vec![Stmt::Return { value: Some(value), when: None }]);
                self.places(at, 0, &mut body);
                body
            }
        };
        self.widened_late(&body);
        (params, body)
    }
}
