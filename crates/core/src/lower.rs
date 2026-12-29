//! A checked program to a wasm module (reference 9.3 and 11). The types are
//! decided and the conversions written out already (`sema::hir`); what is
//! decided here is only which instructions say it.
//!
//! An integer narrower than 32 bits lives in an `i32`. A variable holds it
//! as the number it is; within an expression a value may have stale high
//! bits, which are normalized only where they are read. So each lowered
//! expression says whether its value is normalized (`clean`).

use num_traits::ToPrimitive;

use crate::diag::Diagnostic;
use crate::sema::consts::{low_bits, Const};
use crate::sema::hir::{self, Builtin, Conversion, Expr, ExprKind, Place, Program, Stmt};
use crate::sema::types::{TyId, TyKind, ValType};
use crate::syntax::ast::BinOp;
use crate::wasm::{Export, ExportKind, Func, Global, Import, Instr, Memory, Module, Op};

/// The function a false `assert` calls in a test build, with the offset of
/// the assert in its source, before it traps.
pub const ASSERT_FAIL: &str = "__assert_fail";

/// The module of a checked program, or why it cannot be written: a function
/// whose code nests deeper than wasm text tools read (reference 2.12).
pub fn lower(program: &Program, tests: bool) -> Result<Module, Vec<Diagnostic>> {
    let mut module = Module::default();
    let mut errors = Vec::new();
    if let Some(memory) = &program.memory {
        module.memory = Some(Memory { pages: memory.pages, export: memory.export.clone() });
    }
    let asserts = tests && program.funcs.iter().any(|f| has_assert(&f.body));
    if asserts {
        module.imports.push(Import {
            module: "test".into(),
            name: ASSERT_FAIL.into(),
            func: ASSERT_FAIL.into(),
            params: vec![ValType::I32],
            results: vec![],
        });
    }
    let imports = module.imports.len() as u32;
    for global in &program.globals {
        let ty = program.types.val_type(global.ty).expect("a global has a value");
        module.globals.push(Global { name: global.name.clone(), ty, mutable: true, init: constant(program, &global.value, global.ty) });
    }
    for (i, func) in program.funcs.iter().enumerate() {
        let mut lowered = FuncLower::new(program, func, imports, asserts, false).lower();
        // Code nested too deep is written again with each chain of tests in
        // the form that nests less: the depth that counts is the function's
        if depth::control(&lowered.body) > depth::MAX_NESTED_DEPTH || depth::nesting(&lowered.body) > depth::MAX_NESTING {
            lowered = FuncLower::new(program, func, imports, asserts, true).lower();
        }
        let nesting = depth::nesting(&lowered.body);
        if nesting > depth::MAX_NESTING {
            errors.push(Diagnostic::error(
                crate::span::Span::new(func.span.start, func.span.start),
                format!(
                    "{} nests its code {nesting} deep in wasm, more than the {} that wasm text tools read (a block or a loop counts 50 and an if 46, 30 and 28 in the condition of an if, a float constant 1200, any other instruction 30): keep fewer loops, ifs and matches one inside another",
                    func.shown,
                    depth::MAX_NESTING
                ),
            ));
        }
        module.funcs.push(lowered);
        let export = func.export.as_ref().or(func.test.as_ref());
        if let Some(name) = export {
            module.exports.push(Export { name: name.clone(), kind: ExportKind::Func(imports + i as u32) });
        }
    }
    if errors.is_empty() {
        Ok(module)
    } else {
        Err(errors)
    }
}

/// How deep code nests (reference 2.12, 11.3). Text tools read nested code
/// on a stack of their own, so the text this compiler prints has to stay
/// within what they hold, though its own binary has no such limit.
pub mod depth {
    use crate::wasm::Instr;

    /// Tests tried in turn are `if`s each in the `else` of the one before,
    /// up to this many.
    pub const MAX_NESTED_TESTS: usize = 64;
    /// A chain that nested would put what it holds deeper than this is flat,
    /// and so is each chain of a function whose code is deeper.
    pub const MAX_NESTED_DEPTH: u32 = 100;
    /// The deepest a function's code may nest, counted by `nesting`.
    pub const MAX_NESTING: u32 = 7000;

    /// How many `if`s, `block`s and `loop`s are inside one another, at most.
    pub fn control(body: &[Instr]) -> u32 {
        body.iter().map(control_of).max().unwrap_or(0)
    }

    fn control_of(i: &Instr) -> u32 {
        match i {
            Instr::LocalSet(_, a) | Instr::LocalTee(_, a) | Instr::GlobalSet(_, a) | Instr::BrIf(_, a) => control_of(a),
            Instr::Op(_, args) | Instr::Call(_, args) => control(args),
            Instr::Block { body, .. } | Instr::Loop { body, .. } => 1 + control(body),
            Instr::If { cond, then, otherwise, .. } => 1 + control_of(cond).max(control(then)).max(control(otherwise)),
            _ => 0,
        }
    }

    /// How deep the code nests as a text tool's stack counts it: a `block`
    /// or a `loop` 50 and an `if` 46 (30 and 28 where they are the condition
    /// of an `if`), a float constant written in decimals 1200, any other
    /// instruction 30.
    pub fn nesting(body: &[Instr]) -> u32 {
        body.iter().map(|i| nesting_of(i, false)).max().unwrap_or(0)
    }

    fn nesting_of(i: &Instr, condition: bool) -> u32 {
        match i {
            Instr::F32Const(v) if v.is_finite() => 1200,
            Instr::F64Const(v) if v.is_finite() => 1200,
            Instr::LocalSet(_, a) | Instr::LocalTee(_, a) | Instr::GlobalSet(_, a) | Instr::BrIf(_, a) => 30 + nesting_of(a, false),
            Instr::Op(_, args) | Instr::Call(_, args) => 30 + nesting(args),
            Instr::Block { body, .. } | Instr::Loop { body, .. } => (if condition { 30 } else { 50 }) + nesting(body),
            Instr::If { cond, then, otherwise, .. } => {
                (if condition { 28 } else { 46 }) + nesting_of(cond, true).max(nesting(then)).max(nesting(otherwise))
            }
            _ => 30,
        }
    }
}

fn has_assert(body: &[Stmt]) -> bool {
    body.iter().any(|stmt| match stmt {
        Stmt::Assert { .. } => true,
        Stmt::If { branches, otherwise } => branches.iter().any(|(c, b)| expr_has_assert(c) || has_assert(b)) || has_assert(otherwise),
        Stmt::While { body, .. } | Stmt::Loop { body, .. } | Stmt::Do { body, .. } | Stmt::For { body, .. } => has_assert(body),
        Stmt::Set(_, e) | Stmt::Expr(e) => expr_has_assert(e),
        Stmt::Return { value, .. } => value.as_ref().is_some_and(expr_has_assert),
        Stmt::Break { .. } | Stmt::Continue { .. } => false,
    })
}

fn expr_has_assert(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::If { branches, otherwise } => {
            let block = |b: &hir::Block| has_assert(&b.stmts) || b.value.as_ref().is_some_and(|v| expr_has_assert(v));
            branches.iter().any(|(c, b)| expr_has_assert(c) || block(b)) || otherwise.as_ref().is_some_and(block)
        }
        ExprKind::Neg(a) | ExprKind::Complement(a) | ExprKind::Not(a) | ExprKind::Convert(_, a) => expr_has_assert(a),
        ExprKind::Binary(_, a, b) | ExprKind::Compare(_, a, b) | ExprKind::And(a, b) | ExprKind::Or(a, b) => {
            expr_has_assert(a) || expr_has_assert(b)
        }
        ExprKind::Call(_, args) | ExprKind::Builtin(_, args) => args.iter().any(expr_has_assert),
        ExprKind::Error | ExprKind::Const(_) | ExprKind::Local(_) | ExprKind::Global(_) => false,
    }
}

/// A constant of a type as the instruction that gives it.
fn constant(program: &Program, value: &Const, ty: TyId) -> Instr {
    match (value, program.types.val_type(ty)) {
        (Const::Int(v), Some(ValType::I64)) => Instr::I64Const(low_bits(v) as i64),
        (Const::Int(v), _) => Instr::I32Const(low_bits(v) as u32 as i32),
        (Const::Bool(b), _) => Instr::I32Const(*b as i32),
        (Const::Float(f), Some(ValType::F32)) => Instr::F32Const(f.to_f32()),
        (Const::Float(f), _) => Instr::F64Const(f.value),
    }
}

struct Frame {
    break_label: String,
    continue_label: Option<String>,
}

struct FuncLower<'a> {
    program: &'a Program,
    func: &'a hir::Func,
    /// The wasm local of each of the function's locals, where it has one
    locals: Vec<Option<u32>>,
    frames: Vec<Frame>,
    /// Whether each chain of tests takes the form that nests less
    shallow: bool,
    imports: u32,
    /// A test build: a false assert reports where it is.
    asserts: bool,
}

/// Bits and signedness of an integer type narrower than its register.
fn narrow(program: &Program, ty: TyId) -> Option<(u16, bool)> {
    match *program.types.kind(ty) {
        TyKind::Int { bits, signed, bound: None } if bits < 32 => Some((bits, signed)),
        _ => None,
    }
}

impl<'a> FuncLower<'a> {
    fn new(program: &'a Program, func: &'a hir::Func, imports: u32, asserts: bool, shallow: bool) -> FuncLower<'a> {
        // The variables the source declares, then what the compiler added
        let mut locals = vec![None; func.locals.len()];
        let mut next = 0;
        for temp in [false, true] {
            for (i, local) in func.locals.iter().enumerate() {
                if local.temp == temp && program.types.val_type(local.ty).is_some() {
                    locals[i] = Some(next);
                    next += 1;
                }
            }
        }
        FuncLower { program, func, locals, frames: Vec::new(), imports, asserts, shallow }
    }

    fn lower(mut self) -> Func {
        let types = &self.program.types;
        let mut temps = 0;
        let mut named = |i: usize| {
            let local = &self.func.locals[i];
            let name = if local.temp {
                temps += 1;
                format!("__tmp_{}", temps - 1)
            } else {
                local.name.clone()
            };
            (name, types.val_type(local.ty).unwrap())
        };
        let mut order: Vec<usize> = (0..self.func.locals.len()).filter(|&i| self.locals[i].is_some()).collect();
        order.sort_by_key(|&i| self.locals[i]);
        let params: Vec<_> = order.iter().filter(|&&i| i < self.func.params).map(|&i| named(i)).collect();
        let locals: Vec<_> = order.iter().filter(|&&i| i >= self.func.params).map(|&i| named(i)).collect();
        let results: Vec<ValType> = types.val_type(self.func.result).into_iter().collect();
        let mut body = Vec::new();
        let stmts = &self.func.body;
        for (i, stmt) in stmts.iter().enumerate() {
            // A return that ends the body leaves its value where the body ends
            match stmt {
                Stmt::Return { value, when: None } if i + 1 == stmts.len() => {
                    if let Some(value) = value {
                        self.value_or_effect(value, &mut body);
                    }
                }
                _ => self.stmt(stmt, &mut body),
            }
        }
        let returned = matches!(stmts.last(), Some(Stmt::Return { when: None, .. }));
        if !results.is_empty() && !self.func.ends && !returned {
            body.push(Instr::Unreachable);
        }
        Func { name: self.func.name.clone(), params, results, locals, body }
    }

    fn val_type(&self, ty: TyId) -> Option<ValType> {
        self.program.types.val_type(ty)
    }

    /// An expression's value where it has one; where it has none, what
    /// evaluating it does.
    fn value_or_effect(&mut self, e: &Expr, out: &mut Vec<Instr>) {
        if self.val_type(e.ty()).is_some() {
            let value = self.kept(e);
            out.push(value);
        } else {
            let (instr, _) = self.expr(e);
            out.push(instr);
        }
    }

    fn block(&mut self, stmts: &[Stmt]) -> Vec<Instr> {
        let mut out = Vec::new();
        for stmt in stmts {
            self.stmt(stmt, &mut out);
        }
        out
    }

    fn stmt(&mut self, stmt: &Stmt, out: &mut Vec<Instr>) {
        match stmt {
            Stmt::Set(place, value) => {
                if self.val_type(value.ty()).is_none() {
                    let (instr, _) = self.expr(value);
                    out.push(instr);
                    return;
                }
                let value = Box::new(self.kept(value));
                out.push(match place {
                    Place::Local(local) => {
                        Instr::LocalSet(self.locals[local.0 as usize].expect("a variable with a value has a local"), value)
                    }
                    Place::Global(global) => Instr::GlobalSet(global.0, value),
                });
            }
            Stmt::Expr(e) => {
                let (instr, _) = self.expr(e);
                out.push(instr);
                if self.val_type(e.ty()).is_some() {
                    out.push(Instr::Drop);
                }
            }
            Stmt::If { branches, otherwise } => {
                let chain = self.if_chain(branches, otherwise);
                out.extend(chain);
            }
            Stmt::While { cond, body } => {
                self.frames.push(Frame { break_label: "break".into(), continue_label: Some("continue".into()) });
                let mut inner = vec![Instr::BrIf("break".into(), Box::new(Instr::op1(Op::I32Eqz, self.kept(cond))))];
                inner.extend(self.block(body));
                inner.push(Instr::Br("continue".into()));
                self.frames.pop();
                out.push(Instr::Block {
                    label: "break".into(),
                    result: None,
                    body: vec![Instr::Loop { label: "continue".into(), body: inner }],
                });
            }
            Stmt::Loop { label, body } => {
                let (break_label, continue_label) = match label {
                    Some(name) => (format!("{name}.break"), name.clone()),
                    None => ("break".to_string(), "continue".to_string()),
                };
                self.frames.push(Frame { break_label: break_label.clone(), continue_label: Some(continue_label.clone()) });
                let mut inner = self.block(body);
                inner.push(Instr::Br(continue_label.clone()));
                self.frames.pop();
                out.push(Instr::Block { label: break_label, result: None, body: vec![Instr::Loop { label: continue_label, body: inner }] });
            }
            Stmt::Do { label, body } => {
                let label = label.clone().unwrap_or_else(|| "do".to_string());
                self.frames.push(Frame { break_label: label.clone(), continue_label: None });
                let body = self.block(body);
                self.frames.pop();
                out.push(Instr::Block { label, result: None, body });
            }
            Stmt::For { var, count, held, body, breaks } => self.count_loop(*var, count, *held, body, *breaks, out),
            Stmt::Return { value, when } => {
                let mut then = Vec::new();
                if let Some(value) = value {
                    self.value_or_effect(value, &mut then);
                }
                then.push(Instr::Return);
                match when {
                    None => out.extend(then),
                    Some(cond) => {
                        out.push(Instr::If { label: None, result: None, cond: Box::new(self.kept(cond)), then, otherwise: Vec::new() })
                    }
                }
            }
            Stmt::Break { frame, when } => {
                let label = self.frames[self.frames.len() - 1 - *frame as usize].break_label.clone();
                out.push(self.branch(label, when));
            }
            Stmt::Continue { frame, when } => {
                let label = self.frames[self.frames.len() - 1 - *frame as usize].continue_label.clone().expect("continue names a loop");
                out.push(self.branch(label, when));
            }
            Stmt::Assert { cond, offset } => {
                let mut then = Vec::new();
                if self.asserts {
                    then.push(Instr::Call(0, vec![Instr::I32Const(*offset as i32)]));
                }
                then.push(Instr::Unreachable);
                let cond = Instr::op1(Op::I32Eqz, self.kept(cond));
                out.push(Instr::If { label: None, result: None, cond: Box::new(cond), then, otherwise: Vec::new() });
            }
        }
    }

    fn branch(&mut self, label: String, when: &Option<Expr>) -> Instr {
        match when {
            None => Instr::Br(label),
            Some(cond) => Instr::BrIf(label, Box::new(self.kept(cond))),
        }
    }

    /// `if`/`elif`/`else` as statements: an `elif` is an `if` in the `else`.
    fn if_chain(&mut self, branches: &[(Expr, Vec<Stmt>)], otherwise: &[Stmt]) -> Vec<Instr> {
        let tests = branches.iter().map(|(cond, body)| (self.kept(cond), self.block(body))).collect();
        let otherwise = self.block(otherwise);
        self.test_chain(tests, otherwise, None)
    }

    /// Tests tried in turn, the first that holds giving its `then`, and
    /// `otherwise` where none does (reference 11.3): `if`s each in the
    /// `else` of the one before, or, where that is too many or too deep,
    /// flat: one block of `if`s, each `then` leaving it with its value.
    fn test_chain(&mut self, tests: Vec<(Instr, Vec<Instr>)>, otherwise: Vec<Instr>, result: Option<ValType>) -> Vec<Instr> {
        const LABEL: &str = "__tests";
        if tests.is_empty() {
            return otherwise;
        }
        let holds: Vec<u32> =
            tests.iter().map(|(test, then)| depth::control(std::slice::from_ref(test)).max(depth::control(then))).collect();
        let count = tests.len() as u32;
        let nested = holds.iter().enumerate().map(|(k, d)| k as u32 + 1 + d).max().unwrap_or(0).max(count + depth::control(&otherwise));
        // A flat chain that `otherwise` ends with goes in this one's block
        let tail = matches!(otherwise.last(), Some(Instr::Block { label, result: r, .. }) if label == LABEL && *r == result);
        let last = if tail {
            let Some(Instr::Block { body, .. }) = otherwise.last() else { unreachable!() };
            depth::control(&otherwise[..otherwise.len() - 1]).max(depth::control(body))
        } else {
            depth::control(&otherwise)
        };
        let flat = 1 + holds.iter().map(|d| 1 + d).max().unwrap_or(0).max(last);
        let nest = if self.shallow {
            nested <= flat
        } else {
            (tests.len() <= depth::MAX_NESTED_TESTS && nested <= depth::MAX_NESTED_DEPTH) || nested < flat
        };
        if nest {
            return tests.into_iter().rev().fold(otherwise, |rest, (test, then)| {
                vec![Instr::If { label: None, result, cond: Box::new(test), then, otherwise: rest }]
            });
        }
        let mut body: Vec<Instr> = tests
            .into_iter()
            .map(|(test, mut then)| {
                then.push(Instr::Br(LABEL.into()));
                Instr::If { label: None, result: None, cond: Box::new(test), then, otherwise: Vec::new() }
            })
            .collect();
        let mut otherwise = otherwise;
        if tail {
            let Some(Instr::Block { body: inside, .. }) = otherwise.pop() else { unreachable!() };
            body.extend(otherwise);
            body.extend(inside);
        } else {
            body.extend(otherwise);
        }
        vec![Instr::Block { label: LABEL.into(), result, body }]
    }

    fn count_loop(
        &mut self,
        var: hir::LocalId,
        count: &Expr,
        held: Option<hir::LocalId>,
        body: &[Stmt],
        breaks: bool,
        out: &mut Vec<Instr>,
    ) {
        let i = self.locals[var.0 as usize].expect("a loop variable has a local");
        let signed = matches!(self.program.types.int(count.ty()), Some((_, true)));
        let constant = match count.constant() {
            Some(Const::Int(n)) => Some(n.to_i64().unwrap_or(0)),
            _ => None,
        };
        // A constant count of 0 or less is nothing at all
        if matches!(constant, Some(n) if n <= 0) {
            return;
        }
        let n = match held {
            Some(held) => {
                let held = self.locals[held.0 as usize].expect("a held count has a local");
                let value = Box::new(self.kept(count));
                out.push(Instr::LocalSet(held, value));
                Instr::LocalGet(held)
            }
            None => self.kept(count),
        };
        out.push(Instr::LocalSet(i, Box::new(Instr::I32Const(0))));
        self.frames.push(Frame { break_label: "break".into(), continue_label: Some("continue".into()) });
        let body = self.block(body);
        self.frames.pop();
        let step = Instr::LocalTee(i, Box::new(Instr::op2(Op::I32Add, Instr::LocalGet(i), Instr::I32Const(1))));
        let again = Instr::BrIf("__next".into(), Box::new(Instr::op2(Op::I32LtU, step, n.clone())));
        let the_loop =
            Instr::Loop { label: "__next".into(), body: vec![Instr::Block { label: "continue".into(), result: None, body }, again] };
        if constant.is_some() {
            // No guard: the loop alone, in a block where the body breaks
            out.push(if breaks { Instr::Block { label: "break".into(), result: None, body: vec![the_loop] } } else { the_loop });
            return;
        }
        let guard = if signed { Instr::op2(Op::I32GtS, n, Instr::I32Const(0)) } else { n };
        out.push(Instr::If {
            label: Some("break".into()),
            result: None,
            cond: Box::new(guard),
            then: vec![the_loop],
            otherwise: Vec::new(),
        });
    }

    // ------------------------------------------------------------- expressions

    /// A value that is kept or read as the number it is: normalized.
    fn kept(&mut self, e: &Expr) -> Instr {
        let (instr, clean) = self.expr(e);
        if clean {
            instr
        } else {
            self.normalize(instr, e.ty())
        }
    }

    fn normalize(&self, instr: Instr, ty: TyId) -> Instr {
        match narrow(self.program, ty) {
            Some((8, false)) => Instr::op2(Op::I32And, instr, Instr::I32Const(255)),
            Some((16, false)) => Instr::op2(Op::I32And, instr, Instr::I32Const(65535)),
            Some((8, true)) => Instr::op1(Op::I32Extend8S, instr),
            Some((16, true)) => Instr::op1(Op::I32Extend16S, instr),
            _ => instr,
        }
    }

    /// An expression's instruction, and whether its value is normalized.
    fn expr(&mut self, e: &Expr) -> (Instr, bool) {
        let ty = e.ty();
        let vt = self.val_type(ty);
        let is_narrow = narrow(self.program, ty).is_some();
        match &e.kind {
            ExprKind::Error => unreachable!("a program with errors is not lowered"),
            ExprKind::Const(c) => (constant(self.program, c, ty), true),
            ExprKind::Local(local) => (Instr::LocalGet(self.locals[local.0 as usize].expect("a variable read has a local")), true),
            ExprKind::Global(global) => (Instr::GlobalGet(global.0), true),
            ExprKind::Neg(a) => match vt {
                Some(ValType::F32) => (Instr::op1(Op::F32Neg, self.kept(a)), true),
                Some(ValType::F64) => (Instr::op1(Op::F64Neg, self.kept(a)), true),
                Some(ValType::I64) => (Instr::op2(Op::I64Sub, Instr::I64Const(0), self.expr(a).0), true),
                _ => (Instr::op2(Op::I32Sub, Instr::I32Const(0), self.expr(a).0), !is_narrow),
            },
            ExprKind::Complement(a) => match vt {
                Some(ValType::I64) => (Instr::op2(Op::I64Xor, self.expr(a).0, Instr::I64Const(-1)), true),
                _ => (Instr::op2(Op::I32Xor, self.expr(a).0, Instr::I32Const(-1)), !is_narrow),
            },
            ExprKind::Not(a) => (Instr::op1(Op::I32Eqz, self.kept(a)), true),
            ExprKind::Binary(op, a, b) => self.binary(*op, a, b, ty),
            ExprKind::Compare(op, a, b) => {
                let operand = a.ty();
                let op = compare_op(
                    *op,
                    self.val_type(operand).unwrap_or(ValType::I32),
                    matches!(self.program.types.int(operand), Some((_, true))),
                );
                (Instr::op2(op, self.kept(a), self.kept(b)), true)
            }
            ExprKind::And(a, b) => {
                let (a, b) = (self.kept(a), self.kept(b));
                (
                    Instr::If {
                        label: None,
                        result: Some(ValType::I32),
                        cond: Box::new(a),
                        then: vec![b],
                        otherwise: vec![Instr::I32Const(0)],
                    },
                    true,
                )
            }
            ExprKind::Or(a, b) => {
                let (a, b) = (self.kept(a), self.kept(b));
                (
                    Instr::If {
                        label: None,
                        result: Some(ValType::I32),
                        cond: Box::new(a),
                        then: vec![Instr::I32Const(1)],
                        otherwise: vec![b],
                    },
                    true,
                )
            }
            ExprKind::Convert(how, a) => self.convert(*how, a, ty),
            ExprKind::Call(func, args) => {
                let args = args.iter().map(|a| self.kept(a)).collect();
                (Instr::Call(self.imports + func.0, args), true)
            }
            ExprKind::Builtin(builtin, args) => {
                let operand = args[0].ty();
                let wide = self.val_type(operand) == Some(ValType::I64);
                let float32 = self.val_type(operand) == Some(ValType::F32);
                let pick = |f32_op: Op, f64_op: Op| if float32 { f32_op } else { f64_op };
                let op = match builtin {
                    Builtin::Sqrt => pick(Op::F32Sqrt, Op::F64Sqrt),
                    Builtin::Ceil => pick(Op::F32Ceil, Op::F64Ceil),
                    Builtin::Floor => pick(Op::F32Floor, Op::F64Floor),
                    Builtin::Trunc => pick(Op::F32Trunc, Op::F64Trunc),
                    Builtin::Nearest => pick(Op::F32Nearest, Op::F64Nearest),
                    Builtin::Copysign => pick(Op::F32Copysign, Op::F64Copysign),
                    Builtin::Clz => {
                        if wide {
                            Op::I64Clz
                        } else {
                            Op::I32Clz
                        }
                    }
                    Builtin::Ctz => {
                        if wide {
                            Op::I64Ctz
                        } else {
                            Op::I32Ctz
                        }
                    }
                    Builtin::Popcnt => {
                        if wide {
                            Op::I64Popcnt
                        } else {
                            Op::I32Popcnt
                        }
                    }
                    Builtin::Abs | Builtin::Min | Builtin::Max => unreachable!("not checked yet"),
                };
                let args: Vec<Instr> = args.iter().map(|a| self.kept(a)).collect();
                let counted = Instr::Op(op, args);
                let counts = matches!(builtin, Builtin::Clz | Builtin::Ctz | Builtin::Popcnt);
                (if counts && wide { Instr::op1(Op::I32WrapI64, counted) } else { counted }, true)
            }
            ExprKind::If { branches, otherwise } => (self.if_value(branches, otherwise.as_ref(), vt), true),
        }
    }

    fn if_value(&mut self, branches: &[(Expr, hir::Block)], otherwise: Option<&hir::Block>, result: Option<ValType>) -> Instr {
        let tests = branches.iter().map(|(cond, block)| (self.kept(cond), self.value_block(block, result))).collect();
        let otherwise = otherwise.map_or(Vec::new(), |block| self.value_block(block, result));
        let mut chain = self.test_chain(tests, otherwise, result);
        debug_assert!(chain.len() == 1, "a chain with a test is one instruction");
        chain.pop().unwrap()
    }

    fn value_block(&mut self, block: &hir::Block, result: Option<ValType>) -> Vec<Instr> {
        let mut out = self.block(&block.stmts);
        match &block.value {
            Some(value) if result.is_some() => out.push(self.kept(value)),
            Some(value) => self.stmt(&Stmt::Expr((**value).clone()), &mut out),
            // Control does not reach the end of a branch that gives no
            // value where one is due: this never runs, and is for the validator
            None if result.is_some() => out.push(Instr::Unreachable),
            None => {}
        }
        out
    }

    fn binary(&mut self, op: BinOp, a: &Expr, b: &Expr, ty: TyId) -> (Instr, bool) {
        let vt = self.val_type(ty).unwrap_or(ValType::I32);
        let signed = matches!(self.program.types.int(ty), Some((_, true)));
        let is_narrow = narrow(self.program, ty).is_some();
        let float = matches!(vt, ValType::F32 | ValType::F64);
        let wide = vt == ValType::I64;
        let pick = |i32_op: Op, i64_op: Op| if wide { i64_op } else { i32_op };
        if float {
            let op = match (op, vt) {
                (BinOp::Add, ValType::F32) => Op::F32Add,
                (BinOp::Sub, ValType::F32) => Op::F32Sub,
                (BinOp::Mul, ValType::F32) => Op::F32Mul,
                (BinOp::Div, ValType::F32) => Op::F32Div,
                (BinOp::Add, _) => Op::F64Add,
                (BinOp::Sub, _) => Op::F64Sub,
                (BinOp::Mul, _) => Op::F64Mul,
                (BinOp::Div, _) => Op::F64Div,
                _ => unreachable!("no such operator on floats"),
            };
            return (Instr::op2(op, self.kept(a), self.kept(b)), true);
        }
        match op {
            // The low bits of these depend only on their operands' low bits
            BinOp::Add | BinOp::Sub | BinOp::Mul => {
                let op = match op {
                    BinOp::Add => pick(Op::I32Add, Op::I64Add),
                    BinOp::Sub => pick(Op::I32Sub, Op::I64Sub),
                    _ => pick(Op::I32Mul, Op::I64Mul),
                };
                (Instr::op2(op, self.expr(a).0, self.expr(b).0), !is_narrow)
            }
            BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => {
                let op = match op {
                    BinOp::BitAnd => pick(Op::I32And, Op::I64And),
                    BinOp::BitOr => pick(Op::I32Or, Op::I64Or),
                    _ => pick(Op::I32Xor, Op::I64Xor),
                };
                let ((a, clean_a), (b, clean_b)) = (self.expr(a), self.expr(b));
                // Of normalized values they are in range already
                (Instr::op2(op, a, b), !is_narrow || (clean_a && clean_b))
            }
            BinOp::Div => {
                let op = if signed { pick(Op::I32DivS, Op::I64DivS) } else { pick(Op::I32DivU, Op::I64DivU) };
                (Instr::op2(op, self.kept(a), self.kept(b)), !(is_narrow && signed))
            }
            BinOp::Rem => {
                let op = if signed { pick(Op::I32RemS, Op::I64RemS) } else { pick(Op::I32RemU, Op::I64RemU) };
                (Instr::op2(op, self.kept(a), self.kept(b)), true)
            }
            BinOp::Shl => (Instr::op2(pick(Op::I32Shl, Op::I64Shl), self.expr(a).0, self.count(b, wide)), !is_narrow),
            BinOp::Shr => {
                let op = if signed { pick(Op::I32ShrS, Op::I64ShrS) } else { pick(Op::I32ShrU, Op::I64ShrU) };
                (Instr::op2(op, self.kept(a), self.count(b, wide)), true)
            }
            BinOp::Rotl => (Instr::op2(pick(Op::I32Rotl, Op::I64Rotl), self.kept(a), self.count(b, wide)), true),
            BinOp::Rotr => (Instr::op2(pick(Op::I32Rotr, Op::I64Rotr), self.kept(a), self.count(b, wide)), true),
            _ => unreachable!("not an arithmetic operator"),
        }
    }

    /// A shift's count, in the register of the value shifted. The
    /// instruction reads only its low 5 or 6 bits, so it is taken as it is.
    fn count(&mut self, count: &Expr, wide: bool) -> Instr {
        if let Some(Const::Int(n)) = count.constant() {
            return if wide { Instr::I64Const(low_bits(n) as i64) } else { Instr::I32Const(low_bits(n) as u32 as i32) };
        }
        let count_wide = self.val_type(count.ty()) == Some(ValType::I64);
        let signed = matches!(self.program.types.int(count.ty()), Some((_, true)));
        if let (true, Some(counted)) = (wide, self.wide_count(count)) {
            return counted;
        }
        let (instr, _) = self.expr(count);
        match (count_wide, wide) {
            (false, true) => Instr::op1(if signed { Op::I64ExtendI32S } else { Op::I64ExtendI32U }, instr),
            (true, false) => Instr::op1(Op::I32WrapI64, instr),
            _ => instr,
        }
    }

    /// The bit count of a 64-bit value, left in its 64-bit register.
    fn wide_count(&mut self, e: &Expr) -> Option<Instr> {
        let ExprKind::Builtin(builtin @ (Builtin::Clz | Builtin::Ctz | Builtin::Popcnt), args) = &e.kind else { return None };
        if self.val_type(args[0].ty()) != Some(ValType::I64) {
            return None;
        }
        let op = match builtin {
            Builtin::Clz => Op::I64Clz,
            Builtin::Ctz => Op::I64Ctz,
            _ => Op::I64Popcnt,
        };
        Some(Instr::op1(op, self.kept(&args[0])))
    }

    fn convert(&mut self, how: Conversion, a: &Expr, to: TyId) -> (Instr, bool) {
        let types = &self.program.types;
        let from = a.ty();
        // A narrow value converted straight from and to a 64-bit register
        // uses the 64-bit instruction (reference 11.1, 11.2)
        if self.val_type(to) == Some(ValType::I64) && self.val_type(from) == Some(ValType::I32) {
            if let Some(counted) = self.wide_count(a) {
                return (counted, true);
            }
            if let ExprKind::Convert(Conversion::Convert, inner) = &a.kind {
                if self.val_type(inner.ty()) == Some(ValType::I64) {
                    let narrowed = match types.int(from) {
                        Some((8, true)) => Some(Instr::op1(Op::I64Extend8S, self.kept(inner))),
                        Some((16, true)) => Some(Instr::op1(Op::I64Extend16S, self.kept(inner))),
                        Some((32, true)) => Some(Instr::op1(Op::I64Extend32S, self.kept(inner))),
                        Some((8, false)) => Some(Instr::op2(Op::I64And, self.kept(inner), Instr::I64Const(255))),
                        Some((16, false)) => Some(Instr::op2(Op::I64And, self.kept(inner), Instr::I64Const(65535))),
                        _ => None,
                    };
                    if let Some(narrowed) = narrowed {
                        return (narrowed, true);
                    }
                }
            }
        }
        let types = &self.program.types;
        let (from_vt, to_vt) = (self.val_type(from).unwrap_or(ValType::I32), self.val_type(to).unwrap_or(ValType::I32));
        let from_signed = matches!(types.int(from), Some((_, true)));
        let to_signed = matches!(types.int(to), Some((_, true)));
        let to_narrow = narrow(self.program, to);
        let from_bits = types.int(from).map_or(32, |(bits, _)| bits);
        let to_bits = types.int(to).map_or(32, |(bits, _)| bits);
        use ValType::*;
        match how {
            Conversion::Bits => {
                let op = match (from_vt, to_vt) {
                    (F32, _) => Op::I32ReinterpretF32,
                    (F64, _) => Op::I64ReinterpretF64,
                    (I32, _) => Op::F32ReinterpretI32,
                    (I64, _) => Op::F64ReinterpretI64,
                };
                (Instr::op1(op, self.kept(a)), true)
            }
            Conversion::Within => {
                let op = match (from_vt, to_vt, to_signed) {
                    (F32, I32, true) => Op::I32TruncSatF32S,
                    (F32, I32, false) => Op::I32TruncSatF32U,
                    (F64, I32, true) => Op::I32TruncSatF64S,
                    (F64, I32, false) => Op::I32TruncSatF64U,
                    (F32, _, true) => Op::I64TruncSatF32S,
                    (F32, _, false) => Op::I64TruncSatF32U,
                    (_, _, true) => Op::I64TruncSatF64S,
                    (_, _, false) => Op::I64TruncSatF64U,
                };
                (Instr::op1(op, self.kept(a)), true)
            }
            Conversion::Widen | Conversion::Convert => match (from_vt, to_vt) {
                (I32, I32) => {
                    if to_bits < from_bits {
                        // The low bits, of a value taken as it is
                        (self.expr(a).0, to_narrow.is_none())
                    } else {
                        // A wider type reads the number: it is in range unless
                        // a negative one is given an unsigned narrow type
                        let clean = to_narrow.is_none() || how == Conversion::Widen || (from_signed == to_signed && to_bits >= from_bits);
                        (self.kept(a), clean)
                    }
                }
                (I32, I64) => (Instr::op1(if from_signed { Op::I64ExtendI32S } else { Op::I64ExtendI32U }, self.kept(a)), true),
                (I64, I32) => (Instr::op1(Op::I32WrapI64, self.kept(a)), to_narrow.is_none()),
                (I64, I64) | (F32, F32) | (F64, F64) => (self.kept(a), true),
                (F32, F64) => (Instr::op1(Op::F64PromoteF32, self.kept(a)), true),
                (F64, F32) => (Instr::op1(Op::F32DemoteF64, self.kept(a)), true),
                (I32, F32) => (Instr::op1(if from_signed { Op::F32ConvertI32S } else { Op::F32ConvertI32U }, self.kept(a)), true),
                (I32, F64) => (Instr::op1(if from_signed { Op::F64ConvertI32S } else { Op::F64ConvertI32U }, self.kept(a)), true),
                (I64, F32) => (Instr::op1(if from_signed { Op::F32ConvertI64S } else { Op::F32ConvertI64U }, self.kept(a)), true),
                (I64, F64) => (Instr::op1(if from_signed { Op::F64ConvertI64S } else { Op::F64ConvertI64U }, self.kept(a)), true),
                (F32, I32) => (Instr::op1(if to_signed { Op::I32TruncF32S } else { Op::I32TruncF32U }, self.kept(a)), to_narrow.is_none()),
                (F64, I32) => (Instr::op1(if to_signed { Op::I32TruncF64S } else { Op::I32TruncF64U }, self.kept(a)), to_narrow.is_none()),
                (F32, I64) => (Instr::op1(if to_signed { Op::I64TruncF32S } else { Op::I64TruncF32U }, self.kept(a)), true),
                (F64, I64) => (Instr::op1(if to_signed { Op::I64TruncF64S } else { Op::I64TruncF64U }, self.kept(a)), true),
            },
        }
    }
}

fn compare_op(op: BinOp, vt: ValType, signed: bool) -> Op {
    use BinOp::*;
    match (vt, op, signed) {
        (ValType::I32, Eq, _) => Op::I32Eq,
        (ValType::I32, Ne, _) => Op::I32Ne,
        (ValType::I32, Lt, true) => Op::I32LtS,
        (ValType::I32, Lt, false) => Op::I32LtU,
        (ValType::I32, Le, true) => Op::I32LeS,
        (ValType::I32, Le, false) => Op::I32LeU,
        (ValType::I32, Gt, true) => Op::I32GtS,
        (ValType::I32, Gt, false) => Op::I32GtU,
        (ValType::I32, Ge, true) => Op::I32GeS,
        (ValType::I32, Ge, false) => Op::I32GeU,
        (ValType::I64, Eq, _) => Op::I64Eq,
        (ValType::I64, Ne, _) => Op::I64Ne,
        (ValType::I64, Lt, true) => Op::I64LtS,
        (ValType::I64, Lt, false) => Op::I64LtU,
        (ValType::I64, Le, true) => Op::I64LeS,
        (ValType::I64, Le, false) => Op::I64LeU,
        (ValType::I64, Gt, true) => Op::I64GtS,
        (ValType::I64, Gt, false) => Op::I64GtU,
        (ValType::I64, Ge, true) => Op::I64GeS,
        (ValType::I64, Ge, false) => Op::I64GeU,
        (ValType::F32, Eq, _) => Op::F32Eq,
        (ValType::F32, Ne, _) => Op::F32Ne,
        (ValType::F32, Lt, _) => Op::F32Lt,
        (ValType::F32, Le, _) => Op::F32Le,
        (ValType::F32, Gt, _) => Op::F32Gt,
        (ValType::F32, Ge, _) => Op::F32Ge,
        (ValType::F64, Eq, _) => Op::F64Eq,
        (ValType::F64, Ne, _) => Op::F64Ne,
        (ValType::F64, Lt, _) => Op::F64Lt,
        (ValType::F64, Le, _) => Op::F64Le,
        (ValType::F64, Gt, _) => Op::F64Gt,
        (ValType::F64, Ge, _) => Op::F64Ge,
        _ => unreachable!("not a comparison"),
    }
}
