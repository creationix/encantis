//! A checked body lowered to wasm instructions.
//!
//! Each Encantis variable is the wasm locals its type is held in. A value
//! that met a type is converted where the check said (`Coerce`); a constant
//! with no type of its own is the value the check computed in the type it
//! met. Integers narrower than 32 bits live in an `i32` and are brought back
//! to their width after each operation that can leave it.

use ents_sema::check::{BodyTypes, CheckedModule, Coerce};
use ents_sema::env::Ref;
use ents_sema::eval;
use ents_sema::hir::*;
use ents_sema::konst::{self, Const};
use ents_sema::ty::{Conversion, FloatTy, IntTy, TypeData, TypeId, Types};
use ents_syntax::TextRange;
use wasm_encoder::{BlockType, ConstExpr, Function, Instruction as I, ValType};

use crate::wasm_types;

/// Why a module could not be made
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LowerError {
    /// A construct the new compiler checks and cannot compile yet
    Unsupported { range: TextRange, what: String },
    /// A bug of the compiler: the check let through what lowering can't take
    Internal(String),
}

impl LowerError {
    pub fn unsupported(range: TextRange, what: impl Into<String>) -> LowerError {
        LowerError::Unsupported { range, what: what.into() }
    }

    pub fn message(&self) -> String {
        match self {
            LowerError::Unsupported { what, .. } => format!("{what} is not supported by the new compiler yet"),
            LowerError::Internal(m) => format!("internal error: {m}"),
        }
    }
}

pub struct Ctx<'a> {
    pub items: &'a ModuleItems,
    pub checked: &'a CheckedModule,
    pub types: &'a Types,
    /// Each function's wasm index
    pub func_index: &'a [u32],
    /// In the test build, the index of `test.__assert_fail`
    pub assert_fail: Option<u32>,
}

pub fn const_expr(types: &Types, ty: TypeId, v: &Const) -> ConstExpr {
    match (types.get(ty), v) {
        (TypeData::Int(i), Const::Int(n)) if i.bits > 32 => ConstExpr::i64_const(konst::low_i64(n)),
        (TypeData::Int(_), Const::Int(n)) => ConstExpr::i32_const(konst::low_i32(n)),
        (TypeData::Float(FloatTy::F32), Const::Float(f)) => ConstExpr::f32_const((f.value() as f32).into()),
        (TypeData::Float(FloatTy::F64), Const::Float(f)) => ConstExpr::f64_const(f.value().into()),
        (_, Const::Bool(b)) => ConstExpr::i32_const(i32::from(*b)),
        _ => ConstExpr::i32_const(0),
    }
}

pub fn zero_expr(vt: ValType) -> ConstExpr {
    match vt {
        ValType::I64 => ConstExpr::i64_const(0),
        ValType::F32 => ConstExpr::f32_const(0.0f32.into()),
        ValType::F64 => ConstExpr::f64_const(0.0f64.into()),
        _ => ConstExpr::i32_const(0),
    }
}

pub fn function(ctx: &Ctx, i: usize) -> Result<Function, LowerError> {
    let f = &ctx.items.funcs[i];
    let bt = &ctx.checked.funcs[i];
    let sig = &ctx.checked.env.funcs[i];
    let mut l = FnLower::new(ctx, &f.body, &f.map, bt, f.range)?;
    l.named = sig.named_results;
    for &r in &sig.results {
        l.results.extend(wasm_types(ctx.types, r).unwrap_or_default());
    }
    match &f.body.root {
        Some(Root::Expr(e)) => {
            let e = *e;
            if eval::after(bt, e) == Types::UNIT || sig.ret == Types::UNIT {
                l.expr_stmt(e)?;
            } else {
                l.expr(e)?;
            }
        }
        Some(Root::Block(b)) => {
            if sig.named_results {
                if let Some((&last, rest)) = b.stmts.split_last() {
                    for &s in rest {
                        l.stmt(s)?;
                    }
                    match (f.body.stmt(last), bt.tail_value) {
                        (Stmt::Expr(e), Some(t)) if *e == t => l.expr(t)?,
                        _ => {
                            l.stmt(last)?;
                            l.result_locals();
                        }
                    }
                } else {
                    l.result_locals();
                }
            } else {
                l.stmts(b)?;
                // The checker saw that every path returns: the end is never
                // reached, but wasm validates it, so it is marked so
                if sig.ret != Types::UNIT && !matches!(l.code.last(), Some(I::Return | I::Unreachable)) {
                    l.emit(I::Unreachable);
                }
            }
        }
        _ => {}
    }
    Ok(l.finish())
}

pub fn test(ctx: &Ctx, i: usize) -> Result<Function, LowerError> {
    let t = &ctx.items.tests[i];
    let bt = &ctx.checked.tests[i];
    let mut l = FnLower::new(ctx, &t.body, &t.map, bt, t.range)?;
    if let Some(Root::Block(b)) = &t.body.root {
        l.stmts(b)?;
    }
    Ok(l.finish())
}

struct FnLower<'a> {
    ctx: &'a Ctx<'a>,
    types: &'a Types,
    body: &'a Body,
    map: &'a BodySourceMap,
    bt: &'a BodyTypes,
    range: TextRange,
    /// Each variable's wasm locals
    locals: Vec<Vec<u32>>,
    /// The locals declared after the parameters
    declared: Vec<ValType>,
    next_local: u32,
    code: Vec<I<'static>>,
    /// How many blocks are open
    depth: u32,
    /// For each loop open: the depth of its `block` (break) and its `loop`
    /// (continue)
    loops: Vec<(u32, u32)>,
    named: bool,
    results: Vec<ValType>,
}

fn narrow_bits(it: IntTy) -> bool {
    it.bits < 32
}

impl<'a> FnLower<'a> {
    fn new(ctx: &'a Ctx<'a>, body: &'a Body, map: &'a BodySourceMap, bt: &'a BodyTypes, range: TextRange) -> Result<FnLower<'a>, LowerError> {
        let mut l = FnLower {
            ctx,
            types: ctx.types,
            body,
            map,
            bt,
            range,
            locals: vec![Vec::new(); body.locals.len()],
            declared: Vec::new(),
            next_local: 0,
            code: Vec::new(),
            depth: 0,
            loops: Vec::new(),
            named: false,
            results: Vec::new(),
        };
        // Parameters first, in order; then every other variable
        for &p in &body.params {
            let vts = l.local_types(p)?;
            let idx: Vec<u32> = (0..vts.len() as u32).map(|k| l.next_local + k).collect();
            l.next_local += vts.len() as u32;
            l.locals[p.index()] = idx;
        }
        for i in 0..body.locals.len() {
            if body.params.contains(&LocalId(i as u32)) {
                continue;
            }
            let vts = l.local_types(LocalId(i as u32))?;
            let mut idx = Vec::new();
            for vt in vts {
                idx.push(l.next_local);
                l.next_local += 1;
                l.declared.push(vt);
            }
            l.locals[i] = idx;
        }
        Ok(l)
    }

    fn local_types(&self, l: LocalId) -> Result<Vec<ValType>, LowerError> {
        let t = self.bt.locals[l.index()];
        wasm_types(self.types, t).ok_or_else(|| LowerError::unsupported(self.map.range(Site::Local(l)), format!("a variable of type {}", self.types.display(t))))
    }

    fn finish(self) -> Function {
        let mut f = Function::new_with_locals_types(self.declared);
        for i in &self.code {
            f.instruction(i);
        }
        f.instruction(&I::End);
        f
    }

    fn emit(&mut self, i: I<'static>) {
        self.code.push(i);
    }

    fn scratch(&mut self, vt: ValType) -> u32 {
        self.declared.push(vt);
        self.next_local += 1;
        self.next_local - 1
    }

    fn range(&self, site: Site) -> TextRange {
        self.map.range(site)
    }

    fn result_locals(&mut self) {
        for &r in &self.body.results {
            for &idx in &self.locals[r.index()] {
                self.code.push(I::LocalGet(idx));
            }
        }
    }

    // ----- Statements -----

    fn stmts(&mut self, b: &Block) -> Result<(), LowerError> {
        for &s in &b.stmts {
            self.stmt(s)?;
        }
        Ok(())
    }

    fn branch_stmts(&mut self, b: &Branch) -> Result<(), LowerError> {
        match b {
            Branch::Block(block) => self.stmts(block),
            Branch::Expr(e) => self.expr_stmt(*e),
        }
    }

    /// An expression whose value is dropped
    fn expr_stmt(&mut self, e: ExprId) -> Result<(), LowerError> {
        if let Expr::If { .. } = self.body.expr(e) {
            if self.bt.exprs[e.index()] == Types::UNIT {
                return self.if_expr(e, None);
            }
        }
        self.expr(e)?;
        let t = eval::after(self.bt, e);
        let n = wasm_types(self.types, t).map(|v| v.len()).unwrap_or(0);
        for _ in 0..n {
            self.emit(I::Drop);
        }
        Ok(())
    }

    fn set_local(&mut self, l: LocalId) {
        for &idx in self.locals[l.index()].clone().iter().rev() {
            self.emit(I::LocalSet(idx));
        }
    }

    fn set_target(&mut self, t: ExprId) -> Result<(), LowerError> {
        match self.body.expr(t) {
            Expr::Local(l) => {
                self.set_local(*l);
                Ok(())
            }
            Expr::Name(_) => match self.bt.refs[t.index()] {
                Some(Ref::Global(g)) => {
                    self.emit(I::GlobalSet(g.0));
                    Ok(())
                }
                _ => Err(LowerError::Internal("an assignment to what is no variable".into())),
            },
            _ => Err(LowerError::unsupported(self.range(Site::Expr(t)), "this assignment")),
        }
    }

    fn cond(&mut self, e: ExprId) -> Result<(), LowerError> {
        self.expr(e)
    }

    fn label(&self, target_depth: u32) -> u32 {
        self.depth - target_depth - 1
    }

    fn stmt(&mut self, s: StmtId) -> Result<(), LowerError> {
        let body = self.body;
        match body.stmt(s) {
            Stmt::Let { locals, value, .. } => {
                if let Some(v) = value {
                    self.expr(*v)?;
                    for &l in locals.iter().rev() {
                        self.set_local(l);
                    }
                }
            }
            Stmt::Set { targets, value } => {
                self.expr(*value)?;
                for &t in targets.iter().rev() {
                    self.set_target(t)?;
                }
            }
            Stmt::Assign { target, op, value } => match op {
                None => {
                    self.expr(*value)?;
                    self.set_target(*target)?;
                }
                Some(op) => {
                    self.expr(*target)?;
                    self.expr(*value)?;
                    let lt = eval::after(self.bt, *target);
                    let rt = eval::after(self.bt, *value);
                    self.op(*op, lt, rt, *value)?;
                    self.set_target(*target)?;
                }
            },
            Stmt::Expr(e) => self.expr_stmt(*e)?,
            Stmt::While { cond, body: b } => {
                let outer = self.depth;
                self.emit(I::Block(BlockType::Empty));
                self.depth += 1;
                self.emit(I::Loop(BlockType::Empty));
                self.depth += 1;
                self.cond(*cond)?;
                self.emit(I::I32Eqz);
                self.emit(I::BrIf(1));
                self.loops.push((outer, outer + 1));
                self.branch_stmts(b)?;
                self.loops.pop();
                self.emit(I::Br(0));
                self.emit(I::End);
                self.emit(I::End);
                self.depth -= 2;
            }
            Stmt::Loop { body: b } => {
                let outer = self.depth;
                self.emit(I::Block(BlockType::Empty));
                self.emit(I::Loop(BlockType::Empty));
                self.depth += 2;
                self.loops.push((outer, outer + 1));
                self.branch_stmts(b)?;
                self.loops.pop();
                self.emit(I::Br(0));
                self.emit(I::End);
                self.emit(I::End);
                self.depth -= 2;
            }
            Stmt::Return { value, when } => {
                if let Some(w) = when {
                    self.cond(*w)?;
                    self.emit(I::If(BlockType::Empty));
                    self.depth += 1;
                }
                match value {
                    Some(v) => self.expr(*v)?,
                    None if self.named => self.result_locals(),
                    None => {}
                }
                self.emit(I::Return);
                if when.is_some() {
                    self.emit(I::End);
                    self.depth -= 1;
                }
            }
            Stmt::Break { when } | Stmt::Continue { when } => {
                let is_break = matches!(body.stmt(s), Stmt::Break { .. });
                let Some(&(b, c)) = self.loops.last() else { return Err(LowerError::Internal("break outside a loop".into())) };
                let target = self.label(if is_break { b } else { c });
                match when {
                    Some(w) => {
                        self.cond(*w)?;
                        self.emit(I::BrIf(target));
                    }
                    None => self.emit(I::Br(target)),
                }
            }
            Stmt::Assert(e) => {
                self.cond(*e)?;
                self.emit(I::I32Eqz);
                self.emit(I::If(BlockType::Empty));
                if let Some(fail) = self.ctx.assert_fail {
                    let offset: u32 = self.range(Site::Stmt(s)).start().into();
                    self.emit(I::I32Const(offset as i32));
                    self.emit(I::Call(fail));
                }
                self.emit(I::Unreachable);
                self.emit(I::End);
            }
            Stmt::Defer(_) | Stmt::Unsupported(_) => return Err(LowerError::unsupported(self.range(Site::Stmt(s)), "this statement")),
        }
        Ok(())
    }

    // ----- Expressions -----

    fn konst(&mut self, ty: TypeId, v: &Const) -> Result<(), LowerError> {
        let i = match (self.types.get(ty), v) {
            (TypeData::Int(it), Const::Int(n)) if it.bits > 32 => I::I64Const(konst::low_i64(n)),
            (TypeData::Int(_), Const::Int(n)) => I::I32Const(konst::low_i32(n)),
            (TypeData::Float(FloatTy::F32), Const::Float(f)) => I::F32Const((f.value() as f32).into()),
            (TypeData::Float(FloatTy::F64), Const::Float(f)) => I::F64Const(f.value().into()),
            (TypeData::Bool, Const::Bool(b)) => I::I32Const(i32::from(*b)),
            _ => return Err(LowerError::Internal(format!("a constant {v:?} of type {}", self.types.display(ty)))),
        };
        self.emit(i);
        Ok(())
    }

    /// An expression's value, converted as the check said
    fn expr(&mut self, e: ExprId) -> Result<(), LowerError> {
        if let Coerce::Settle(t, v) = &self.bt.coerce[e.index()] {
            return self.konst(*t, v);
        }
        self.expr_inner(e)?;
        self.convert(e);
        Ok(())
    }

    fn convert(&mut self, e: ExprId) {
        if let Coerce::Convert(c, _) = &self.bt.coerce[e.index()] {
            let from = self.bt.exprs[e.index()];
            match c {
                Conversion::Nothing => {}
                Conversion::ExtendI32 { signed: true } => self.emit(I::I64ExtendI32S),
                Conversion::ExtendI32 { signed: false } => self.emit(I::I64ExtendI32U),
                Conversion::PromoteF32 => self.emit(I::F64PromoteF32),
                Conversion::WrapI64 => self.emit(I::I32WrapI64),
                Conversion::IntToFloat { from: it, to } => {
                    let _ = from;
                    self.emit(int_to_float(*it, *to));
                }
            }
        }
    }

    fn expr_inner(&mut self, e: ExprId) -> Result<(), LowerError> {
        let body = self.body;
        let ty = self.bt.exprs[e.index()];
        match body.expr(e) {
            Expr::Bool(b) => self.emit(I::I32Const(i32::from(*b))),
            Expr::Int(_) | Expr::Float(_) | Expr::Codepoints(_) => {
                return Err(LowerError::Internal("a constant that met no type".into()));
            }
            Expr::Local(l) => {
                for &idx in self.locals[l.index()].clone().iter() {
                    self.emit(I::LocalGet(idx));
                }
            }
            Expr::Name(_) => match self.bt.refs[e.index()] {
                Some(Ref::Global(g)) => self.emit(I::GlobalGet(g.0)),
                Some(Ref::Def(d)) => {
                    let Some(v) = self.ctx.checked.env.defs[d.index()].as_ref().and_then(|dv| dv.value.clone()) else {
                        return Err(LowerError::Internal("a def with no value".into()));
                    };
                    self.konst(ty, &v)?;
                }
                _ => return Err(LowerError::Internal("a name that means nothing".into())),
            },
            Expr::Paren(x) | Expr::Annot { expr: x, .. } => self.expr(*x)?,
            Expr::Unary { op, expr } => self.unary(*op, *expr, ty)?,
            Expr::Binary { .. } => self.binary_chain(e)?,
            Expr::Cast { expr, .. } => {
                self.expr(*expr)?;
                let from = eval::after(self.bt, *expr);
                self.cast(from, ty, e)?;
            }
            Expr::Call { callee, args } => {
                match self.bt.refs[callee.index()] {
                    Some(Ref::Func(f)) => {
                        for a in args {
                            self.expr(a.value)?;
                        }
                        let idx = self.ctx.func_index[f.index()];
                        self.emit(I::Call(idx));
                    }
                    // A primitive type's own name: a cast
                    _ => {
                        let x = args.first().map(|a| a.value).ok_or_else(|| LowerError::Internal("a cast of nothing".into()))?;
                        self.expr(x)?;
                        let from = eval::after(self.bt, x);
                        self.cast(from, ty, e)?;
                    }
                }
            }
            Expr::Tuple(args) => {
                for a in args {
                    self.expr(a.value)?;
                }
            }
            Expr::If { .. } => {
                if ty == Types::UNIT {
                    self.if_expr(e, None)?;
                } else {
                    self.if_expr(e, Some(ty))?;
                }
            }
            _ => return Err(LowerError::unsupported(self.range(Site::Expr(e)), "this expression")),
        }
        Ok(())
    }

    fn unary(&mut self, op: UnaryOp, x: ExprId, ty: TypeId) -> Result<(), LowerError> {
        match (op, self.types.get(ty).clone()) {
            (UnaryOp::Neg, TypeData::Int(it)) => {
                self.emit(if it.bits > 32 { I::I64Const(0) } else { I::I32Const(0) });
                self.expr(x)?;
                self.emit(if it.bits > 32 { I::I64Sub } else { I::I32Sub });
                self.narrow(it);
            }
            (UnaryOp::Neg, TypeData::Float(f)) => {
                self.expr(x)?;
                self.emit(if f == FloatTy::F32 { I::F32Neg } else { I::F64Neg });
            }
            (UnaryOp::Complement, TypeData::Int(it)) => {
                self.expr(x)?;
                self.emit(if it.bits > 32 { I::I64Const(-1) } else { I::I32Const(-1) });
                self.emit(if it.bits > 32 { I::I64Xor } else { I::I32Xor });
                self.narrow(it);
            }
            (UnaryOp::Not, TypeData::Bool) => {
                self.expr(x)?;
                self.emit(I::I32Eqz);
            }
            _ => return Err(LowerError::Internal(format!("{op:?} of {}", self.types.display(ty)))),
        }
        Ok(())
    }

    /// An integer narrower than 32 bits brought back to its width
    fn narrow(&mut self, it: IntTy) {
        if !narrow_bits(it) {
            return;
        }
        match (it.bits, it.signed) {
            (8, true) => self.emit(I::I32Extend8S),
            (16, true) => self.emit(I::I32Extend16S),
            (bits, _) => {
                self.emit(I::I32Const(((1u32 << bits) - 1) as i32));
                self.emit(I::I32And);
            }
        }
    }

    /// A chain of binary operators: the leftmost operand, then each operator
    /// with its right operand, by a loop
    fn binary_chain(&mut self, e: ExprId) -> Result<(), LowerError> {
        let body = self.body;
        let mut spine = vec![e];
        let mut cur = e;
        while let Expr::Binary { lhs, .. } = body.expr(cur) {
            let settled = matches!(self.bt.coerce[lhs.index()], Coerce::Settle(..));
            if !matches!(body.expr(*lhs), Expr::Binary { .. }) || settled {
                break;
            }
            cur = *lhs;
            spine.push(cur);
        }
        let Expr::Binary { lhs: leftmost, .. } = body.expr(cur) else { return Err(LowerError::Internal("no operator".into())) };
        self.expr(*leftmost)?;
        for &node in spine.iter().rev() {
            let Expr::Binary { op, lhs, rhs } = body.expr(node) else { continue };
            match op {
                BinOp::LogicAnd => {
                    self.emit(I::If(BlockType::Result(ValType::I32)));
                    self.depth += 1;
                    self.expr(*rhs)?;
                    self.emit(I::Else);
                    self.emit(I::I32Const(0));
                    self.emit(I::End);
                    self.depth -= 1;
                }
                BinOp::LogicOr => {
                    self.emit(I::If(BlockType::Result(ValType::I32)));
                    self.depth += 1;
                    self.emit(I::I32Const(1));
                    self.emit(I::Else);
                    self.expr(*rhs)?;
                    self.emit(I::End);
                    self.depth -= 1;
                }
                _ => {
                    self.expr(*rhs)?;
                    let lt = eval::after(self.bt, *lhs);
                    let rt = eval::after(self.bt, *rhs);
                    self.op(*op, lt, rt, node)?;
                }
            }
            if node != e {
                self.convert(node);
            }
        }
        Ok(())
    }

    /// One operator on the two values on the stack, of the types given
    fn op(&mut self, op: BinOp, lt: TypeId, rt: TypeId, at: ExprId) -> Result<(), LowerError> {
        let _ = rt;
        match self.types.get(lt).clone() {
            TypeData::Int(it) => self.int_op(op, it),
            TypeData::Float(f) => {
                let i = float_op(op, f).ok_or_else(|| LowerError::Internal(format!("{} on a float", op.text())))?;
                self.emit(i);
                Ok(())
            }
            TypeData::Bool => {
                let i = match op {
                    BinOp::And => I::I32And,
                    BinOp::Or => I::I32Or,
                    BinOp::Xor | BinOp::Ne => I::I32Xor,
                    BinOp::Eq => I::I32Eq,
                    _ => return Err(LowerError::Internal(format!("{} on bools", op.text()))),
                };
                self.emit(i);
                Ok(())
            }
            _ => Err(LowerError::unsupported(self.range(Site::Expr(at)), format!("'{}' on {}", op.text(), self.types.display(lt)))),
        }
    }

    fn int_op(&mut self, op: BinOp, it: IntTy) -> Result<(), LowerError> {
        let w = it.bits > 32;
        let s = it.signed;
        macro_rules! pick {
            ($a:ident, $b:ident) => {
                if w {
                    I::$b
                } else {
                    I::$a
                }
            };
        }
        let (i, narrows) = match op {
            BinOp::Add | BinOp::SatAdd => (pick!(I32Add, I64Add), true),
            BinOp::Sub | BinOp::SatSub => (pick!(I32Sub, I64Sub), true),
            BinOp::Mul | BinOp::SatMul => (pick!(I32Mul, I64Mul), true),
            BinOp::Div => (if s { pick!(I32DivS, I64DivS) } else { pick!(I32DivU, I64DivU) }, true),
            BinOp::Rem => (if s { pick!(I32RemS, I64RemS) } else { pick!(I32RemU, I64RemU) }, false),
            BinOp::And => (pick!(I32And, I64And), false),
            BinOp::Or => (pick!(I32Or, I64Or), false),
            BinOp::Xor => (pick!(I32Xor, I64Xor), false),
            BinOp::Shl => (pick!(I32Shl, I64Shl), true),
            BinOp::Shr => (if s { pick!(I32ShrS, I64ShrS) } else { pick!(I32ShrU, I64ShrU) }, false),
            BinOp::Rotl | BinOp::Rotr if narrow_bits(it) => return self.small_rotate(op, it),
            BinOp::Rotl => (pick!(I32Rotl, I64Rotl), false),
            BinOp::Rotr => (pick!(I32Rotr, I64Rotr), false),
            BinOp::Eq => (pick!(I32Eq, I64Eq), false),
            BinOp::Ne => (pick!(I32Ne, I64Ne), false),
            BinOp::Lt => (if s { pick!(I32LtS, I64LtS) } else { pick!(I32LtU, I64LtU) }, false),
            BinOp::Le => (if s { pick!(I32LeS, I64LeS) } else { pick!(I32LeU, I64LeU) }, false),
            BinOp::Gt => (if s { pick!(I32GtS, I64GtS) } else { pick!(I32GtU, I64GtU) }, false),
            BinOp::Ge => (if s { pick!(I32GeS, I64GeS) } else { pick!(I32GeU, I64GeU) }, false),
            BinOp::LogicAnd | BinOp::LogicOr | BinOp::Coalesce => return Err(LowerError::Internal(format!("{} on integers", op.text()))),
        };
        self.emit(i);
        if narrows {
            self.narrow(it);
        }
        Ok(())
    }

    /// A rotation of an integer narrower than 32 bits, within its own width
    fn small_rotate(&mut self, op: BinOp, it: IntTy) -> Result<(), LowerError> {
        let bits = i32::from(it.bits);
        let mask = (1i32 << bits) - 1;
        let n = self.scratch(ValType::I32);
        let x = self.scratch(ValType::I32);
        if op == BinOp::Rotr {
            // rotr by n is rotl by -n
            self.emit(I::LocalSet(n));
            self.emit(I::I32Const(0));
            self.emit(I::LocalGet(n));
            self.emit(I::I32Sub);
        }
        self.emit(I::I32Const(bits - 1));
        self.emit(I::I32And);
        self.emit(I::LocalSet(n));
        self.emit(I::I32Const(mask));
        self.emit(I::I32And);
        self.emit(I::LocalTee(x));
        self.emit(I::LocalGet(n));
        self.emit(I::I32Shl);
        self.emit(I::LocalGet(x));
        self.emit(I::I32Const(bits));
        self.emit(I::LocalGet(n));
        self.emit(I::I32Sub);
        self.emit(I::I32ShrU);
        self.emit(I::I32Or);
        self.narrow(it);
        Ok(())
    }

    /// `x as T` of the value on the stack (reference 2.10, "Explicit Casts")
    fn cast(&mut self, from: TypeId, to: TypeId, at: ExprId) -> Result<(), LowerError> {
        if from == to {
            return Ok(());
        }
        let (f, t) = (self.types.get(from).clone(), self.types.get(to).clone());
        match (f, t) {
            (TypeData::Int(a), TypeData::Int(b)) => {
                match (a.bits > 32, b.bits > 32) {
                    (true, false) => self.emit(I::I32WrapI64),
                    (false, true) => self.emit(if a.signed { I::I64ExtendI32S } else { I::I64ExtendI32U }),
                    _ => {}
                }
                self.narrow(b);
            }
            (TypeData::Int(a), TypeData::Float(b)) => self.emit(int_to_float(a, b)),
            (TypeData::Float(a), TypeData::Int(b)) => {
                let held_signed = b.signed;
                let i = match (a, b.bits > 32, held_signed) {
                    (FloatTy::F32, false, true) => I::I32TruncF32S,
                    (FloatTy::F32, false, false) => I::I32TruncF32U,
                    (FloatTy::F64, false, true) => I::I32TruncF64S,
                    (FloatTy::F64, false, false) => I::I32TruncF64U,
                    (FloatTy::F32, true, true) => I::I64TruncF32S,
                    (FloatTy::F32, true, false) => I::I64TruncF32U,
                    (FloatTy::F64, true, true) => I::I64TruncF64S,
                    (FloatTy::F64, true, false) => I::I64TruncF64U,
                };
                self.emit(i);
                self.narrow(b);
            }
            (TypeData::Float(FloatTy::F64), TypeData::Float(FloatTy::F32)) => self.emit(I::F32DemoteF64),
            (TypeData::Float(FloatTy::F32), TypeData::Float(FloatTy::F64)) => self.emit(I::F64PromoteF32),
            (TypeData::Bool, TypeData::Int(b)) => {
                if b.bits > 32 {
                    self.emit(I::I64ExtendI32U);
                }
            }
            (TypeData::Bool, TypeData::Float(b)) => self.emit(int_to_float(IntTy { bits: 32, signed: false }, b)),
            _ => return Err(LowerError::unsupported(self.range(Site::Expr(at)), format!("a cast of {} to {}", self.types.display(from), self.types.display(to)))),
        }
        Ok(())
    }

    // ----- if -----

    /// An `if`: with the type of its value, or none where its value is
    /// dropped. Its `elif`s are `if`s in the `else` of the one before, by a
    /// loop.
    fn if_expr(&mut self, e: ExprId, value: Option<TypeId>) -> Result<(), LowerError> {
        let Expr::If { arms, else_branch } = self.body.expr(e) else { return Err(LowerError::Internal("no if".into())) };
        let block_type = match value {
            None => BlockType::Empty,
            Some(t) => match wasm_types(self.types, t).as_deref() {
                Some([vt]) => BlockType::Result(*vt),
                Some([]) => BlockType::Empty,
                _ => return Err(LowerError::unsupported(self.range(Site::Expr(e)), format!("an if whose value is {}", self.types.display(t)))),
            },
        };
        let value = value.filter(|_| !matches!(block_type, BlockType::Empty));
        for (k, (cond, branch)) in arms.iter().enumerate() {
            self.cond(*cond)?;
            self.emit(I::If(block_type));
            self.depth += 1;
            self.branch(branch, value.is_some())?;
            if k + 1 < arms.len() || else_branch.is_some() {
                self.emit(I::Else);
            }
        }
        if let Some(b) = else_branch {
            self.branch(b, value.is_some())?;
        }
        for _ in arms {
            self.emit(I::End);
            self.depth -= 1;
        }
        Ok(())
    }

    fn branch(&mut self, b: &Branch, value: bool) -> Result<(), LowerError> {
        if !value {
            return self.branch_stmts(b);
        }
        match b {
            Branch::Expr(x) => self.expr(*x),
            Branch::Block(block) => {
                let Some((&last, rest)) = block.stmts.split_last() else { return Ok(()) };
                for &s in rest {
                    self.stmt(s)?;
                }
                match self.body.stmt(last) {
                    Stmt::Expr(x) => self.expr(*x),
                    _ => self.stmt(last),
                }
            }
        }
    }

    #[allow(dead_code)]
    fn whole(&self) -> TextRange {
        self.range
    }
}

fn int_to_float(it: IntTy, f: FloatTy) -> I<'static> {
    match (it.bits > 32, it.signed, f) {
        (false, true, FloatTy::F32) => I::F32ConvertI32S,
        (false, false, FloatTy::F32) => I::F32ConvertI32U,
        (true, true, FloatTy::F32) => I::F32ConvertI64S,
        (true, false, FloatTy::F32) => I::F32ConvertI64U,
        (false, true, FloatTy::F64) => I::F64ConvertI32S,
        (false, false, FloatTy::F64) => I::F64ConvertI32U,
        (true, true, FloatTy::F64) => I::F64ConvertI64S,
        (true, false, FloatTy::F64) => I::F64ConvertI64U,
    }
}

fn float_op(op: BinOp, f: FloatTy) -> Option<I<'static>> {
    let s = f == FloatTy::F32;
    macro_rules! pick {
        ($a:ident, $b:ident) => {
            if s {
                I::$a
            } else {
                I::$b
            }
        };
    }
    Some(match op {
        BinOp::Add | BinOp::SatAdd => pick!(F32Add, F64Add),
        BinOp::Sub | BinOp::SatSub => pick!(F32Sub, F64Sub),
        BinOp::Mul | BinOp::SatMul => pick!(F32Mul, F64Mul),
        BinOp::Div => pick!(F32Div, F64Div),
        BinOp::Eq => pick!(F32Eq, F64Eq),
        BinOp::Ne => pick!(F32Ne, F64Ne),
        BinOp::Lt => pick!(F32Lt, F64Lt),
        BinOp::Le => pick!(F32Le, F64Le),
        BinOp::Gt => pick!(F32Gt, F64Gt),
        BinOp::Ge => pick!(F32Ge, F64Ge),
        _ => return None,
    })
}
