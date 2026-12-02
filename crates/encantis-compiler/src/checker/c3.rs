//! checker.ts lines 5676–7989: `unknown_identifier` … `infer_builtin`. See `checker/mod.rs` for the rules.

#![allow(dead_code, unused_variables, unused_imports, clippy::too_many_arguments)]

use std::cell::Cell;
use crate::hash::HashMap;
use std::rc::Rc;

use crate::hash::{IndexMap, IndexSet};
use num_bigint::BigInt;

use super::free::*;
use super::*;
use crate::ast::*;
use crate::ast_any::{AnyNode, ExprOrType};
use crate::types::*;
use crate::utils::{bigint_to_number, utf16_len};

// `sizes?.includes('_') ?? false`
fn has_inferred_marker(sizes: &Option<Vec<ArraySize>>) -> bool {
    sizes.as_ref().is_some_and(|sizes| sizes.contains(&ArraySize::Inferred))
}

// Fills in inferred sizes with a concrete number
fn fill_inferred_size(sizes: &Option<Vec<ArraySize>>, len: f64) -> Vec<ArraySize> {
    match sizes {
        None => vec![ArraySize::Fixed(len)],
        Some(sizes) => sizes.iter().map(|s| if *s == ArraySize::Inferred { ArraySize::Fixed(len) } else { *s }).collect(),
    }
}

// `Math.min(a * b, Number.MAX_SAFE_INTEGER)`
fn times(a: f64, b: f64) -> f64 {
    (a * b).min(MAX_SAFE_INTEGER)
}

// The values of the arguments that have one: `args.flatMap((a) => (a.value ? [a.value] : []))`
fn written_values(args: &[P<Arg>]) -> Vec<Expr> {
    args.iter().filter_map(|a| a.value.clone()).collect()
}

// The parameters of a function type (`sym.type.params`)
fn params_of(ty: &Ty) -> Vec<ResolvedField> {
    ty.as_func().map(|f| f.params.clone()).unwrap_or_default()
}

// What a call of a function of this type gives: nothing, its one result, or
// the tuple of its results
fn result_of_call(f: &FuncRT) -> Ty {
    match f.returns.len() {
        0 => void(),
        1 => f.returns[0].ty.clone(),
        // Multiple returns become a tuple
        _ => tuple(f.returns.clone()),
    }
}

// `{ ...expr, callee: { ...expr.callee, name } }`: the call of another name,
// a node of its own with the arguments of the first.
fn call_named(expr: &P<CallExpr>, name: &str) -> P<CallExpr> {
    let callee = Expr::Ident(Rc::new(IdentExpr { id: fresh_id(), span: expr.callee.span(), name: Str::from(name) }));
    Rc::new(CallExpr { id: fresh_id(), span: expr.span, callee, args: expr.args.clone() })
}

// `{ kind: 'TupleExpr', elements: expr.args, span: expr.span }`
fn tuple_of_args(expr: &P<CallExpr>) -> P<TupleExpr> {
    Rc::new(TupleExpr { id: fresh_id(), span: expr.span, elements: expr.args.clone(), quoted: false, mutable: Cell::new(false) })
}

// === checkSize: what its closures share ===

// What a use says of itself if the count goes over there (TypeScript
// `shown: () => string | null`, worked out only then)
enum Shown {
    Variable { name: Str, ty: Ty, n: f64 },
    Value { ty: Option<Ty>, n: f64, copies: f64, own: f64 },
    Results { given: f64, n: f64, own: f64 },
}

impl Shown {
    fn text(&self) -> Option<String> {
        match self {
            Shown::Variable { name, ty, n } => (*n > 1.0).then(|| format!("{name}: {} is {}", type_to_string(ty), js_number(*n))),
            Shown::Value { ty, n, copies, own } => match ty {
                Some(ty) if *n > 1.0 || *copies > 1.0 => {
                    let written = if *copies > 1.0 { format!(", written out {} times,", js_number(*copies)) } else { String::new() };
                    Some(format!("{}{written} is {}", type_to_string(ty), js_number(*own)))
                }
                _ => None,
            },
            Shown::Results { given, n, own } => (*given > 1.0 || *n > 1.0).then(|| {
                let written = if *n > 1.0 { format!(", written out {} times,", js_number(*n)) } else { String::new() };
                format!("the named results a return gives back{written} are {}", js_number(*own))
            }),
        }
    }
}

// What adds to the count, where, and what to say of it if it goes over there
// `host`: of those, the registers of host references, which no memory holds;
// `holds_enum`: whether the value holds an enum, which is held whole in
// registers wherever it is used, also where it is copied in memory
struct Use {
    at: Offset,
    n: f64,
    shown: Shown,
    host: Option<f64>,
    holds_enum: bool,
}

struct SizeCount<'a> {
    ctx: &'a mut CheckContext,
    span: Span,
    clean: bool,
    memo: TyMap<f64>,
    // What a type holds of host references and whether it holds an enum:
    // asked of the type of every expression, which are few types
    held: TyMap<(f64, bool)>,
    uses: Vec<Use>,
    // The registers of the named results (`signature.return`)
    signature_return: f64,
    exits_known: HashMap<NodeId, f64>,
    // A def's value is copied where it is used, with its own places in the
    // source: what is counted of it is said at the use (the last expression
    // of the function's own met before it).
    site: Offset,
}

impl SizeCount<'_> {
    fn registers(&mut self, ty: Option<&Ty>) -> f64 {
        match ty {
            Some(ty) => type_registers(ty, Some(&mut self.memo)),
            None => 1.0,
        }
    }

    fn type_of(&self, expr: &Expr) -> Option<Ty> {
        self.ctx.expr_types.get(&expr.id()).cloned()
    }

    // A value of `n` registers, whose code is written out `copies` times
    fn count(&mut self, expr: &Expr, n: f64, copies: f64) {
        let ty = self.type_of(expr);
        let own = times(n, copies);
        let (host, holds_enum) = match &ty {
            Some(ty) => {
                let (host, holds_enum) = match self.held.get(ty) {
                    Some(known) => *known,
                    None => {
                        let found = (host_registers(ty), enum_in(ty).is_some());
                        self.held.insert(ty, found);
                        found
                    }
                };
                (times(host, copies), holds_enum)
            }
            None => (0.0, false),
        };
        self.uses.push(Use { at: self.site, n: own, shown: Shown::Value { ty, n, copies, own }, host: Some(host), holds_enum });
    }

    // A block's value, which a wasm block gives back
    fn block_value(&mut self, expr: &Expr, what: &str) {
        let ty = self.type_of(expr);
        let n = self.registers(ty.as_ref());
        if let Some(ty) = &ty {
            if n > MAX_RESULT_REGISTERS && self.clean {
                let fix = if n - host_registers(ty) <= MAX_RESULT_REGISTERS { HOLD_FEWER } else { "let it give a pointer to the value instead" };
                let message = format!(
                    "{what} that gives {} gives {} registers, more than the {} a wasm block gives back \u{2014} {fix}",
                    type_to_string(ty),
                    js_number(n),
                    js_number(MAX_RESULT_REGISTERS)
                );
                self.ctx.error(expr.span().start, &message, None);
            }
        }
    }

    // Where a value is stored or read in part, the place it names is not
    // computed: of p.*[3] only the element is read, of p.* = v nothing.
    fn is_place(&self, expr: &Expr) -> bool {
        if let Some(inner) = grouped_expr(expr) {
            return self.is_place(&inner);
        }
        let object = match expr {
            Expr::Ident(_) => return true,
            Expr::Annotation(e) => return self.is_place(&e.expr),
            Expr::Member(e) => match &e.member {
                MemberAccess::Deref => return true,
                MemberAccess::Type { .. } => return false,
                _ => &e.object,
            },
            Expr::Index(e) => &e.object,
            _ => return false,
        };
        let u = self.type_of(object).map(|t| unwrap(&t));
        let in_memory = match u.as_deref() {
            Some(ResolvedType::Pointer(_)) | Some(ResolvedType::Slice(_)) => true,
            Some(ResolvedType::Array(a)) => !is_value_array(a),
            _ => false,
        };
        in_memory || self.is_place(object)
    }

    fn repeats(&self, expr: &P<RepeatExpr>) -> f64 {
        let written = ungrouped(&expr.count);
        let literal = match &written {
            Expr::Literal(l) => match &l.value {
                LiteralValue::Int { value, .. } => Some(value.clone()),
                _ => None,
            },
            _ => None,
        };
        let value = literal.or_else(|| match self.ctx.constants.get(&expr.count.id()) {
            Some(ComptimeValue::Int { value }) => Some(value.clone()),
            _ => None,
        });
        if let Some(value) = value {
            let most = BigInt::from(MAX_SAFE_INTEGER as u64);
            return if value > most {
                MAX_SAFE_INTEGER
            } else if value < BigInt::from(0) {
                0.0
            } else {
                bigint_to_number(&value)
            };
        }
        let u = self.ctx.expr_types.get(&expr.id).map(unwrap);
        let array = match u.as_deref() {
            Some(ResolvedType::Pointer(p)) => Some(unwrap(&p.pointee)),
            _ => u.clone(),
        };
        match array.as_deref() {
            Some(ResolvedType::ComptimeArray(a)) => a.count,
            Some(ResolvedType::Array(a)) => match a.sizes.as_ref().and_then(|sizes| sizes.first()) {
                Some(ArraySize::Fixed(n)) => *n,
                _ => 1.0,
            },
            _ => 1.0,
        }
    }

    // An element of a literal laid out in memory: a constant one is data,
    // and only one known when the program runs is stored, by code.
    fn in_memory(&mut self, expr: &Expr, n: f64) {
        let written = ungrouped(match expr {
            Expr::Annotation(a) => &a.expr,
            _ => expr,
        });
        let built = match &written {
            Expr::Call(call) => self.ctx.calls.get(&call.id).cloned(),
            _ => None,
        };
        let e = match built {
            Some(LoweredCall::Tuple(t)) => Expr::Tuple(t),
            _ => written,
        };
        if matches!(e, Expr::Literal(_)) || self.ctx.constants.contains_key(&e.id()) || self.ctx.constants.contains_key(&expr.id()) {
            return;
        }
        match &e {
            Expr::Annotation(a) => self.in_memory(&a.expr, n),
            Expr::Array(a) => {
                for element in &a.elements {
                    self.in_memory(element, n);
                }
            }
            Expr::Repeat(r) => {
                let copies = times(n, self.repeats(r));
                self.in_memory(&r.value, copies);
            }
            Expr::Tuple(t) => {
                for field in &t.elements {
                    if let Some(v) = arg_value(field) {
                        self.in_memory(&v, n);
                    }
                }
            }
            _ => self.value(&e, n, false),
        }
    }

    fn own(&mut self, expr: &Expr, ty: Option<&Ty>, n: f64, part: bool) {
        if !(part && self.is_place(expr)) {
            let registers = self.registers(ty).max(1.0);
            self.count(expr, registers, n);
        }
    }

    // An expression, its code written out `n` times; `part` when only part
    // of it is used (an object of a member or an index, what & takes the
    // address of, where an assignment stores)
    fn value(&mut self, written: &Expr, n: f64, part: bool) {
        // (x) and x: T are x
        let mut expr = ungrouped(written);
        loop {
            let next = match &expr {
                Expr::Annotation(a) => ungrouped(&a.expr),
                _ => break,
            };
            expr = next;
        }
        let start = expr.span().start;
        if start >= self.span.start && start < self.span.end {
            self.site = start;
        }
        let ty = self.type_of(&expr);
        let ty = ty.as_ref();
        match &expr {
            Expr::Binary(e) => {
                self.own(&expr, ty, n, part);
                self.value(&e.left, n, false);
                self.value(&e.right, n, false);
            }
            Expr::Unary(e) => {
                self.own(&expr, ty, n, part);
                self.value(&e.operand, n, e.op == UnaryOp::AddrOf);
            }
            Expr::Cast(e) => {
                self.own(&expr, ty, n, part);
                self.value(&e.expr, n, false);
            }
            Expr::Call(e) => {
                let CompiledCall { call, callee } = self.ctx.compiled_call(e);
                let call = match call {
                    LoweredCall::Tuple(t) => {
                        self.value(&Expr::Tuple(t), n, false);
                        return;
                    }
                    LoweredCall::Call(call) => call,
                };
                self.own(&expr, ty, n, part);
                if !matches!(call.callee, Expr::Ident(_)) {
                    self.value(&call.callee, n, false);
                }
                // A parameter too large to hold has its error where it is declared,
                // and what is passed for it says nothing more.
                let params = match callee.as_deref() {
                    Some(ResolvedType::Func(f)) if f.params.len() == call.args.len() => Some(f.params.clone()),
                    _ => None,
                };
                for (i, arg) in call.args.iter().enumerate() {
                    let Some(v) = arg_value(arg) else { continue };
                    let refused = params.as_ref().is_some_and(|params| is_recovery(&params[i].ty));
                    if !matches!(v, Expr::Type(_)) && !refused {
                        self.value(&v, n, false);
                    }
                }
            }
            Expr::Member(e) => {
                self.own(&expr, ty, n, part);
                self.value(&e.object, n, true);
            }
            Expr::Index(e) => {
                self.own(&expr, ty, n, part);
                self.value(&e.object, n, true);
                self.value(&e.index, n, false);
            }
            Expr::Slice(e) => {
                self.own(&expr, ty, n, part);
                self.value(&e.object, n, true);
                if let Some(start) = &e.start {
                    self.value(start, n, false);
                }
                if let Some(end) = &e.end {
                    self.value(end, n, false);
                }
            }
            Expr::Coalesce(e) => {
                self.own(&expr, ty, n, part);
                self.block_value(&expr, "a ??");
                self.value(&e.expr, n, false);
                self.value(&e.fallback, n, false);
            }
            Expr::Tuple(e) => {
                // A literal is its elements.
                for element in &e.elements {
                    if let Some(v) = arg_value(element) {
                        self.value(&v, n, false);
                    }
                }
            }
            Expr::Array(_) | Expr::Repeat(_) => {
                let u = ty.map(unwrap);
                if matches!(u.as_deref(), Some(ResolvedType::Pointer(_)) | Some(ResolvedType::Slice(_))) {
                    self.own(&expr, ty, n, part);
                    self.in_memory(&expr, n);
                } else if let Expr::Array(e) = &expr {
                    for element in &e.elements {
                        self.value(element, n, false);
                    }
                } else if let Expr::Repeat(e) = &expr {
                    let copies = times(n, self.repeats(e));
                    self.value(&e.value, copies, false);
                }
            }
            Expr::If(e) => {
                self.own(&expr, ty, n, part);
                self.block_value(&expr, if e.pattern.is_some() { "an if let" } else { "an if" });
                self.value(&e.condition, n, false);
                self.block(&e.then_branch, n);
                for elif in &e.elifs {
                    self.value(&elif.condition, n, false);
                    self.block(&elif.then_branch, n);
                }
                if let Some(else_) = &e.else_ {
                    self.block(else_, n);
                }
            }
            Expr::Match(e) => {
                self.own(&expr, ty, n, part);
                self.block_value(&expr, "a match");
                self.value(&e.subject, n, false);
                for arm in &e.arms {
                    match &arm.body {
                        ArmBody::Body(body) => self.block(body, n),
                        ArmBody::Expr(body) => self.value(body, n, false),
                    }
                }
            }
            Expr::Type(_) => {}
            // A name, a literal, sizeof
            _ => self.own(&expr, ty, n, part),
        }
    }

    fn block(&mut self, body: &FuncBody, n: f64) {
        match body {
            FuncBody::Block(block) => self.statements(&block.stmts, n),
            FuncBody::Arrow(arrow) => self.value(&arrow.expr, n, false),
        }
    }

    // Where a value is stored, the place is not computed: what picks it
    // out of memory or a variable is.
    fn target(&mut self, place: &LValue, n: f64) {
        match place {
            LValue::Pattern(_) => {}
            LValue::Expr(place) => self.value(place, n, true),
        }
    }

    // The exits after each statement of a list, counted once for the list
    fn exits_after(&mut self, stmts: &[Statement]) -> Vec<f64> {
        let mut after = vec![0.0; stmts.len()];
        if stmts.len() >= 2 {
            for i in (0..=stmts.len() - 2).rev() {
                after[i] = (after[i + 1] + exits_in(&AnyNode::from(&stmts[i + 1]), &mut self.exits_known)).min(MAX_SAFE_INTEGER);
            }
        }
        after
    }

    fn statements(&mut self, stmts: &[Statement], n: f64) {
        let mut after: Option<Vec<f64>> = None;
        for (i, stmt) in stmts.iter().enumerate() {
            match stmt {
                Statement::Let(stmt) => {
                    if let Some(value) = &stmt.value {
                        self.value(value, n, false);
                    }
                }
                Statement::Set(stmt) => self.value(&stmt.value, n, false),
                Statement::Assignment(stmt) => {
                    self.target(&stmt.target, n);
                    // A variant written into memory is stored as the struct of its
                    // tag and fields: it is never held whole.
                    let written = ungrouped(&stmt.value);
                    let payload = if matches!(written, Expr::Call(_)) && self.ctx.in_memory(&stmt.target) {
                        self.ctx.payloads.get(&written.id()).cloned()
                    } else {
                        None
                    };
                    if let Some(payload) = payload {
                        self.value(&Expr::Tuple(payload), n, false);
                    } else if !(self.ctx.variants.contains_key(&written.id()) && self.ctx.in_memory(&stmt.target)) {
                        self.value(&stmt.value, n, false);
                    }
                }
                Statement::Expression(stmt) => self.value(&stmt.expr, n, false),
                Statement::Assert(stmt) => self.value(&stmt.expr, n, false),
                Statement::Return(stmt) => {
                    if let Some(value) = &stmt.value {
                        self.value(value, n, false);
                    }
                    if let Some(when) = &stmt.when {
                        self.value(when, n, false);
                    }
                    // Without a value it gives back the named results, each of
                    // their registers read again
                    if stmt.value.is_none() && self.signature_return > 0.0 {
                        if stmt.span.start >= self.span.start && stmt.span.start < self.span.end {
                            self.site = stmt.span.start;
                        }
                        let given = self.signature_return;
                        let own = times(given, n);
                        self.uses.push(Use { at: self.site, n: own, shown: Shown::Results { given, n, own }, host: None, holds_enum: false });
                    }
                }
                Statement::Break(stmt) => {
                    if let Some(when) = &stmt.when {
                        self.value(when, n, false);
                    }
                }
                Statement::Continue(stmt) => {
                    if let Some(when) = &stmt.when {
                        self.value(when, n, false);
                    }
                }
                Statement::While(stmt) => {
                    self.value(&stmt.condition, n, false);
                    self.block(&stmt.body, n);
                }
                Statement::For(stmt) => {
                    self.value(&stmt.iterable, n, false);
                    self.block(&stmt.body, n);
                }
                Statement::Loop(stmt) => self.block(&stmt.body, n),
                Statement::Defer(stmt) => {
                    // Written at the end of the block and at each exit after it
                    if after.is_none() {
                        after = Some(self.exits_after(stmts));
                    }
                    let exits = after.as_ref().map_or(0.0, |after| after[i]);
                    self.value(&stmt.expr, times(n, 1.0 + exits), false);
                }
                Statement::Func(_) | Statement::TypeFunc(_) => {}
            }
        }
    }
}

impl CheckContext {
    // The message for a name nothing declares. `n-1` is one name (1.2): where
    // `n` is one, a subtraction was meant.
    // `constant`: the name is in a length, a bound or a value argument, where
    // no type is meant.
    // checker.ts:5676
    pub(crate) fn unknown_identifier(&mut self, name: &str, constant: bool) -> String {
        // /^(.+)-([0-9]+)$/
        if let Some(cut) = name.rfind('-') {
            let (head, digits) = (&name[..cut], &name[cut + 1..]);
            if !head.is_empty() && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                let known = self.lookup(head).is_some() || self.signature_names.as_ref().is_some_and(|names| names.contains_key(head));
                if known {
                    return format!("unknown identifier '{name}': a hyphen joins a name; for subtraction write {head} - {digits}");
                }
            }
        }
        let similar = self.find_similar(name, constant);
        match similar.filter(|s| !s.is_empty()) {
            Some(similar) => format!("unknown identifier '{name}' \u{2014} did you mean '{similar}'?"),
            None => format!("unknown identifier '{name}'"),
        }
    }

    // checker.ts:5685
    pub(crate) fn resolve_signature(&mut self, sig: &P<FuncSignature>) -> Ty {
        self.in_signature(
            sig,
            |c| {
                let params = c.type_to_fields(&sig.input, true, false);
                let returns = c.type_to_fields(&sig.output, true, true);
                c.check_signature_size(&sig.input, &params, &sig.output, &returns);
                func(params, returns)
            },
            &[],
        )
    }

    // Runs `resolve` with the names of a signature's parameters known, for the
    // messages of a length that names one (see typeNumber)
    // checker.ts:5696
    pub(crate) fn in_signature<T>(&mut self, sig: &P<FuncSignature>, resolve: impl FnOnce(&mut Self) -> T, values: &[Str]) -> T {
        let prev = self.signature_names.take();
        let mut names = prev.clone().unwrap_or_default();
        for name in values {
            names.insert(name.clone(), SigName::Value);
        }
        if let Type::Composite(input) = &sig.input {
            for f in &input.fields {
                if let Some(ident) = f.ident.as_ref().filter(|ident| !ident.is_empty()) {
                    if !f.comptime && !names.contains_key(ident) {
                        names.insert(ident.clone(), SigName::Param);
                    }
                }
            }
        }
        self.signature_names = Some(names);
        let result = resolve(self);
        self.signature_names = prev;
        result
    }

    // The parameters of a function, and its results, are those of a wasm
    // function: at most 1000 registers each (MAX_PARAM_REGISTERS,
    // MAX_RESULT_REGISTERS), counted as a value held by value is. Said at the
    // parameter or the result that goes over.
    // checker.ts:5715
    pub(crate) fn check_signature_size(&mut self, input: &Type, params: &[ResolvedField], output: &Type, returns: &[ResolvedField]) {
        let mut memo: TyMap<f64> = TyMap::new();
        self.over_registers(input, params, MAX_PARAM_REGISTERS, &mut memo, |n, fix| {
            format!(
                "the parameters are {} registers, more than the {} a wasm function takes \u{2014} {}",
                js_number(n),
                js_number(MAX_PARAM_REGISTERS),
                fix.unwrap_or("pass a large value by pointer")
            )
        });
        self.over_registers(output, returns, MAX_RESULT_REGISTERS, &mut memo, |n, fix| {
            format!(
                "the results are {} registers, more than the {} a wasm function gives back \u{2014} {}",
                js_number(n),
                js_number(MAX_RESULT_REGISTERS),
                fix.unwrap_or("give a large value back through a pointer")
            )
        });
    }

    // `over` of checkSignatureSize
    fn over_registers(&mut self, written: &Type, fields: &[ResolvedField], limit: f64, memo: &mut TyMap<f64>, message: impl Fn(f64, Option<&str>) -> String) {
        let counts: Vec<f64> = fields.iter().map(|f| if is_recovery(&f.ty) { 0.0 } else { type_registers(&f.ty, Some(&mut *memo)) }).collect();
        let total = counts.iter().fold(0.0_f64, |a, b| (a + b).min(MAX_SAFE_INTEGER));
        if total <= limit {
            return;
        }
        let host = fields.iter().fold(0.0_f64, |a, f| (a + if is_recovery(&f.ty) { 0.0 } else { host_registers(&f.ty) }).min(MAX_SAFE_INTEGER));
        let at = match written {
            Type::Composite(c) if c.fields.len() == fields.len() => Some(&c.fields),
            _ => None,
        };
        // for (let sum = counts[0]; sum <= limit; sum += counts[index]) index++
        let mut index = 0;
        let mut sum = counts.first().copied().unwrap_or(f64::NAN);
        while sum <= limit {
            index += 1;
            sum += counts.get(index).copied().unwrap_or(f64::NAN);
        }
        // What host references alone take over the limit has no pointer to go behind.
        let offset = match at {
            Some(at) if index < at.len() => at[index].span.start,
            _ => written.span().start,
        };
        let text = message(total, if total - host <= limit { Some(HOLD_FEWER) } else { None });
        self.error(offset, &text, None);
    }

    // Convert a Type to a list of fields (for function params/returns)
    // CompositeType with fields -> array of fields
    // Empty CompositeType -> empty array (void)
    // Other types -> single unnamed field
    // `held`: these are the parameters or the results of a function, each held
    // by value (heldByValue). Those of a function type written in a type are
    // counted with that type.
    // `declares`: the names are fields of a struct (results), whose places go
    // with them (declaredField); a parameter is no field, but a name of its
    // function's.
    // checker.ts:5744
    pub(crate) fn type_to_fields(&mut self, ty: &Type, held: bool, declares: bool) -> Vec<ResolvedField> {
        if let Type::Composite(composite) = ty {
            // Empty composite = void, return no fields
            if composite.fields.is_empty() {
                return Vec::new();
            }
            // Composite with fields = tuple/struct
            let mut fields = Vec::with_capacity(composite.fields.len());
            for f in &composite.fields {
                let resolved = if held { self.resolve_held(&f.ty) } else { self.resolve_type(&f.ty) };
                fields.push(if declares { self.declared_field(f, &resolved) } else { field(f.ident.as_deref(), resolved) });
            }
            return fields;
        }
        // Single type without name
        let resolved = if held { self.resolve_held(ty) } else { self.resolve_type(ty) };
        vec![field(None, resolved)]
    }

    // A type written for a value held by value: a parameter, a result, a
    // variable or a global (heldByValue)
    // checker.ts:5760
    pub(crate) fn resolve_held(&mut self, ty: &Type) -> Ty {
        let resolved = self.resolve_type(ty);
        self.held_by_value(&resolved, ty.span().start, |_| type_text(ty))
    }

    // A value held by value (a parameter, a result, a variable, a global) is
    // laid out in registers, an array as each of its elements, and is held to
    // the size a declared type is (MAX_TYPE_PARTS) counted so: [65536]u8 is
    // fine as what a pointer points to, and too large to pass. One error where
    // the type is written, or where the value is held when it is not written;
    // then it is the recovery type, which nothing lays out.
    // checker.ts:5770
    pub(crate) fn held_by_value(&mut self, ty: &Ty, at: Offset, shown: impl FnOnce(&mut Self) -> String) -> Ty {
        if is_recovery(ty) || type_parts_known(ty, None, true, &mut self.table.parts_known.borrow_mut()) <= MAX_TYPE_PARTS {
            return ty.clone();
        }
        let shown = shown(self);
        self.error(at, &too_large(&shown), None);
        recovery()
    }

    // === The size of a function ===

    // `of`: the variable is a parameter or a named result
    // checker.ts:5784
    pub(crate) fn note_variable(&mut self, at: Offset, name: &str, ty: &Ty, of: Option<ParamOrReturn>) {
        if let Some(variables) = self.variables.as_mut() {
            variables.insert(at, Variable { name: Str::from(name), ty: ty.clone(), of });
        }
    }

    // What a module adds to the one wasm module of its program, by the limits
    // of the WebAssembly JS API: a wasm global for each register of each of its
    // globals (at most 1000000 in a module), an import for each function and
    // each register of each global it imports from the host, and, for the
    // entry module, an export for each function and memory and each register
    // of each global it exports (at most 100000 each). Each where it is
    // declared, with what to say of it.
    // checker.ts:5795
    pub(crate) fn module_size_uses(&mut self, module: &Module, entry: bool) -> ModuleSizeUses {
        let mut uses = ModuleSizeUses::default();
        let mut memo: TyMap<f64> = TyMap::new();
        let mut held = |at: Offset, name: &str, ty: Option<Ty>| -> ModuleSizeUse {
            let n = match &ty {
                Some(ty) => type_registers(ty, Some(&mut memo)),
                None => 1.0,
            };
            let shown = match &ty {
                Some(ty) if n > 1.0 => Some(format!("{name}: {} is {}", type_to_string(ty), js_number(n))),
                _ => None,
            };
            let host = match &ty {
                Some(ty) => host_registers(ty),
                None => 0.0,
            };
            ModuleSizeUse { at, n, shown, host: Some(host) }
        };
        for decl in &module.decls {
            // const item = decl.kind === 'ExportDecl' ? decl.item : decl
            let exported = matches!(decl, Declaration::Export(_));
            let global = match decl {
                Declaration::Export(export) => match &export.item {
                    ExportItem::Global(item) => Some(item),
                    _ => None,
                },
                Declaration::Global(item) => Some(item),
                _ => None,
            };
            if let Some(item) = global {
                let name = self.pattern_ident(&item.pattern).unwrap_or_default();
                let ty = self.types.get(&type_key(item.pattern.span().start, item.pattern.kind())).cloned();
                let use_ = held(item.pattern.span().start, &name, ty);
                uses.globals.push(use_.clone());
                if exported && entry {
                    uses.exports.push(use_);
                }
                continue;
            }
            match decl {
                Declaration::Export(export) if entry => {
                    let generic = matches!(&export.item, ExportItem::Func(item) if is_generic_decl(item));
                    if !generic && !matches!(&export.item, ExportItem::TypeFunc(_)) {
                        uses.exports.push(ModuleSizeUse { at: export.span.start, n: 1.0, shown: None, host: None });
                    }
                }
                Declaration::Import(item) if !is_source_import(&item.module) => {
                    for imported in &item.items {
                        match &imported.item {
                            ImportItemKind::Global(global) => {
                                let sym = self.module_scope.get(&global.ident);
                                let ty = match sym.as_deref() {
                                    Some(Symbol::Global { ty, .. }) => Some(ty.get()),
                                    _ => None,
                                };
                                uses.imports.push(held(global.span.start, &global.ident, ty));
                            }
                            ImportItemKind::Func(_) => {
                                uses.imports.push(ModuleSizeUse { at: imported.span.start, n: 1.0, shown: None, host: None });
                            }
                            ImportItemKind::TypeFunc(_) => {}
                        }
                    }
                }
                _ => {}
            }
        }
        uses
    }

    // The call a call is compiled as: a method call's f(x, a), an instance's
    // plain call, a type's struct of its arguments; with the type of the
    // function it calls, where that is known.
    // checker.ts:5828
    pub(crate) fn compiled_call(&mut self, expr: &P<CallExpr>) -> CompiledCall {
        let mut call = LoweredCall::Call(expr.clone());
        let mut callee = self.expr_types.get(&expr.callee.id()).cloned();
        let mut next = self.calls.get(&expr.id).cloned();
        while let Some(found) = next {
            if found.id() == call.id() {
                break;
            }
            call = found.clone();
            next = match &found {
                LoweredCall::Call(found) => {
                    if let Some(ty) = self.expr_types.get(&found.callee.id()) {
                        callee = Some(ty.clone());
                    }
                    self.calls.get(&found.id).cloned()
                }
                LoweredCall::Tuple(_) => None,
            };
        }
        CompiledCall { call, callee }
    }

    // Whether an assignment's target is a place in memory, not registers
    // checker.ts:5839
    pub(crate) fn in_memory(&mut self, target: &LValue) -> bool {
        match target {
            LValue::Pattern(_) => false,
            LValue::Expr(target) => self.expr_in_memory(target),
        }
    }

    fn expr_in_memory(&self, target: &Expr) -> bool {
        let t = ungrouped(target);
        match &t {
            Expr::Slice(_) => true,
            Expr::Member(t) => {
                if matches!(t.member, MemberAccess::Deref) {
                    return true;
                }
                let object = self.expr_types.get(&t.object.id());
                object.is_some_and(|object| unwrap(object).as_pointer().is_some()) || self.expr_in_memory(&t.object)
            }
            Expr::Index(t) => {
                let u = self.expr_types.get(&t.object.id()).map(unwrap);
                matches!(u.as_deref(), Some(ResolvedType::Pointer(_)) | Some(ResolvedType::Slice(_))) || self.expr_in_memory(&t.object)
            }
            _ => false,
        }
    }

    // A function is one wasm function, and an engine takes one of at most
    // 50000 locals and a body of at most 7654321 bytes (MAX_FUNCTION_REGISTERS).
    // What a function holds and computes is counted in registers, the wasm
    // values a value is laid out in: each register of its parameters and
    // variables, and each register of each value its code computes, as often as
    // the code is written out (a fill [x; N] writes x N times, a deferred
    // expression is written at each exit, a return without a value reads the
    // named results again). A value computes as much code as it
    // has registers, so this bounds the body as well; and a value an if, an if
    // let, a match or a ?? gives is a wasm block's results, at most 1000
    // (MAX_RESULT_REGISTERS). One error where the count goes over, at the value
    // or the variable that takes it over, and one for each block that gives
    // too much, where the count is then not said; nothing is said of a function
    // that has errors already, in its signature or its body (`span`), which is
    // not compiled. The errors of an instance are where they are in the
    // generic, which is where its copy is, less its own offset.
    // checker.ts:5872
    pub(crate) fn check_size(&mut self, owner: &str, span: Span, body: StmtsOrExpr<'_>) {
        let from = span.start % INSTANCE_STRIDE;
        let to = from + (span.end - span.start);
        let has_errors = |ctx: &CheckContext| ctx.errors.iter().any(|e| e.offset >= from && e.offset < to);
        let clean = !has_errors(self);
        let mut memo: TyMap<f64> = TyMap::new();
        let mut uses: Vec<Use> = Vec::new();
        // A signature over its own limits has its error (checkSignatureSize).
        let mut signature_param = 0.0_f64;
        let mut signature_return = 0.0_f64;
        if let Some(variables) = &self.variables {
            for (&at, Variable { name, ty, of }) in variables {
                let n = type_registers(ty, Some(&mut memo));
                uses.push(Use {
                    at,
                    n,
                    shown: Shown::Variable { name: name.clone(), ty: ty.clone(), n },
                    host: Some(host_registers(ty)),
                    holds_enum: enum_in(ty).is_some(),
                });
                match of {
                    Some(ParamOrReturn::Param) => signature_param = (signature_param + n).min(MAX_SAFE_INTEGER),
                    Some(ParamOrReturn::Return) => signature_return = (signature_return + n).min(MAX_SAFE_INTEGER),
                    None => {}
                }
            }
        }
        let mut count = SizeCount { ctx: self, span, clean, memo, held: TyMap::new(), uses, signature_return, exits_known: HashMap::default(), site: span.start };
        match body {
            StmtsOrExpr::Stmts(stmts) => count.statements(stmts, 1.0),
            StmtsOrExpr::Expr(expr) => count.value(expr, 1.0, false),
        }
        let mut uses = std::mem::take(&mut count.uses);

        // Over the limit: said once, where it goes over
        if has_errors(self) || signature_param > MAX_PARAM_REGISTERS || signature_return > MAX_RESULT_REGISTERS {
            return;
        }
        // Array.prototype.sort is stable
        uses.sort_by(|a, b| a.at.cmp(&b.at));
        let mut total = 0.0_f64;
        let mut host = 0.0_f64;
        for use_ in &uses {
            total = (total + use_.n).min(MAX_SAFE_INTEGER);
            host = (host + use_.host.unwrap_or(0.0)).min(MAX_SAFE_INTEGER);
            if total <= MAX_FUNCTION_REGISTERS {
                continue;
            }
            let here = match use_.shown.text() {
                Some(shown) if !shown.is_empty() => format!(" (here {shown})"),
                _ => String::new(),
            };
            let fix = if total - host <= MAX_FUNCTION_REGISTERS {
                HOLD_FEWER
            } else if use_.holds_enum {
                ENUM_HELD_WHOLE
            } else {
                "keep large values in memory, behind a pointer: copy one with a range copy (p[..] = q[..]) and fill one with a range fill (p[..] = 0)"
            };
            let message = format!(
                "{owner} needs more than {} registers, the most a wasm function has{here} \u{2014} {fix}",
                js_number(MAX_FUNCTION_REGISTERS)
            );
            self.error(use_.at, &message, None);
            return;
        }
    }

    // === Expression Type Inference ===

    // Infer the type of an expression (bottom-up)
    // checker.ts:6176
    pub(crate) fn infer_expr(&mut self, expr: &Expr) -> Ty {
        let mut ty = self.infer_expr_inner(expr, false);
        // A place reached through its address is that address wherever it is
        // looked at again (the write it is the target of, if let, ??).
        if self.addressed.contains(&expr.id()) {
            if let Some(address) = self.place_address(expr, &ty) {
                ty = address;
            }
        }
        // Record type for ALL expressions - codegen needs this
        // Note: comptime types are stored as-is; concretization happens in a later pass
        self.expr_types.insert(expr.id(), ty.clone());
        ty
    }

    // The pointer or slice that holds a place in memory: a field of the struct
    // a pointer points to (p.x), what a pointer points to (p.*), an element of
    // a pointer or slice (xs[i]), or a part of one of those (p.items[2].x,
    // xs[i].pos). Null for a value held in registers: a variable, a field of
    // one, what a call returns. Reads the types its parts were given.
    // checker.ts:6192
    pub(crate) fn memory_holder(&mut self, expr: &Expr) -> Option<Ty> {
        let e = ungrouped(expr);
        let (object_expr, member) = match &e {
            Expr::Member(m) => match &m.member {
                MemberAccess::Deref => return self.expr_types.get(&m.object.id()).cloned(),
                MemberAccess::Field { .. } | MemberAccess::Index { .. } => (m.object.clone(), true),
                MemberAccess::Type { .. } => return None,
            },
            Expr::Index(i) => (i.object.clone(), false),
            _ => return None,
        };
        let object = self.expr_types.get(&object_expr.id()).cloned()?;
        let u = unwrap(&object);
        if is_optional(&u) {
            return None;
        }
        if member {
            return match &*u {
                ResolvedType::Pointer(p) => {
                    if unwrap(&p.pointee).as_tuple().is_some() {
                        Some(object)
                    } else {
                        None
                    }
                }
                ResolvedType::Tuple(_) => self.memory_holder(&object_expr),
                _ => None,
            };
        }
        // An element of a fixed array is part of whatever holds the array.
        if u.as_array().is_some_and(is_value_array) {
            return self.memory_holder(&object_expr);
        }
        // A row of a table or a packed array is a pointer, not a place.
        if self.row_of(&object).is_some() {
            return None;
        }
        if let ResolvedType::Pointer(p) = &*u {
            if unwrap(&p.pointee).as_array().is_some() {
                let dimensions = pointee_array(&u).and_then(|a| a.as_array().and_then(|a| a.sizes.as_ref().map(Vec::len))).unwrap_or(0);
                if dimensions > 1 {
                    return None;
                }
            }
        }
        if matches!(&*u, ResolvedType::Pointer(_) | ResolvedType::Slice(_)) {
            Some(object)
        } else {
            None
        }
    }

    // The address of a place in memory (see memoryHolder), as a pointer that is
    // mutable where the place can be written. A fixed array there is a
    // *[N]T, and an array of fixed arrays lies there packed, row after row, so
    // it is a *[NxM]T (reference 9.6). Null for a value held in registers.
    // checker.ts:6216
    pub(crate) fn place_address(&mut self, expr: &Expr, ty: &Ty) -> Option<Ty> {
        if unresolved(ty) {
            return None;
        }
        let holder = self.memory_holder(expr)?;
        let h = unwrap(&holder);
        let mutable = match &*h {
            ResolvedType::Pointer(p) => p.mutable,
            ResolvedType::Slice(s) => s.mutable,
            _ => false,
        };
        let u = unwrap(ty);
        if u.as_array().is_none() {
            let held = matches!(&*u, ResolvedType::Tuple(_) | ResolvedType::Primitive(_) | ResolvedType::Pointer(_) | ResolvedType::Slice(_));
            return if held { Some(pointer(ty.clone(), false, mutable, None)) } else { None };
        }
        let mut sizes: Vec<ArraySize> = Vec::new();
        let mut element = ty.clone();
        loop {
            let a = unwrap(&element);
            let Some(array) = a.as_array().filter(|array| is_value_array(array)) else { break };
            sizes.push(array.sizes.as_ref().and_then(|sizes| sizes.first().copied()).unwrap_or(ArraySize::Fixed(0.0)));
            element = array.element.clone();
        }
        if sizes.is_empty() {
            None
        } else {
            Some(pointer(array(element, Some(sizes)), false, mutable, None))
        }
    }

    // Reaches a fixed array that lies in memory through its address, from
    // here on (see TypeCheckResult.addressed). Gives the type the expression
    // now has: the pointer, or the type it had if it is held in registers.
    // checker.ts:6239
    pub(crate) fn reach_in_place(&mut self, expr: &Expr, ty: &Ty) -> Ty {
        let u = unwrap(ty);
        if !u.as_array().is_some_and(is_value_array) {
            return ty.clone();
        }
        let Some(address) = self.place_address(expr, ty) else { return ty.clone() };
        self.addressed.insert(expr.id());
        self.expr_types.insert(expr.id(), address.clone());
        address
    }

    // Check an expression against an expected type (top-down / bidirectional)
    // This allows comptime types to resolve based on context
    // Optional errorContext is prepended to error messages (e.g., "argument 1: ")
    // checker.ts:6252
    pub(crate) fn check_expr(&mut self, expr: &Expr, expected: &Ty, error_context: Option<&str>) -> Ty {
        // (x) is x, and meets the type as x does: it has one element whatever
        // the type of x is, so nothing below may take it for a tuple of x's fields.
        if let Some(grouped) = grouped_expr(expr) {
            self.coercions.shift_remove(&expr.id());
            let ty = self.check_expr(&grouped, expected, error_context);
            let recorded = self.expr_types.get(&grouped.id()).cloned().unwrap_or_else(|| ty.clone());
            self.expr_types.insert(expr.id(), recorded);
            return ty;
        }

        // A name for a pointer, a slice or an array is the type it names: what
        // the value has to be is read off that. (It is still recorded, and said,
        // by the name.)
        let shape = unwrap(expected);
        // And what a pointer points to, under its name as well: *A for A = [3]u16
        let pointee: Option<Ty> = shape.as_pointer().map(|p| unwrap(&p.pointee));
        // `pointee?.kind === 'array'`
        let pointee_array: Option<Ty> = pointee.clone().filter(|p| p.as_array().is_some());

        // Bidirectional: propagate expected type through & (ref) of a literal,
        // which is a cell of the data section of the type pointed to. Any other
        // operand has an address of its own or has none, whatever is expected:
        // it is checked below as it is inferred (an element of an array, slice
        // or many-pointer), and then against the pointer type. `&x` of a
        // variable held in registers is no address, nor is `&list[k]` the
        // element's value.
        if let (Expr::Unary(unary), ResolvedType::Pointer(shape_ptr)) = (expr, &*shape) {
            if unary.op == UnaryOp::AddrOf {
                let operand = addressed_literal(&unary.operand);
                let is_literal = matches!(operand, Expr::Literal(_) | Expr::Array(_) | Expr::Repeat(_) | Expr::Tuple(_));
                if is_literal {
                    if shape_ptr.mutable {
                        mark_mut(&operand);
                    }
                    // An array written out where a pointer to an array is wanted is laid
                    // out in the data section as it is without the `&`, and `&` of it is
                    // that pointer: `&[1, 2]` for a *[2]i32 is `[1, 2]`. The `&` asks for
                    // a cell of the literal's own, writable where the pointer is, as `mut`
                    // does: `&[1, 2]` for a *mut [2]i32 needs no `mut` of its own.
                    if matches!(operand, Expr::Array(_) | Expr::Repeat(_)) && pointee_array.is_some() {
                        if shape_ptr.mutable {
                            self.mut_literals += 1;
                        }
                        let result = self.check_expr(&unary.operand, expected, None);
                        if shape_ptr.mutable {
                            self.mut_literals -= 1;
                        }
                        self.expr_types.insert(expr.id(), result.clone());
                        return result;
                    }
                    self.check_expr(&unary.operand, &shape_ptr.pointee, None);
                    // Give the literal its own cell in the data section, as inferExpr does.
                    let start = operand.span().start;
                    match &operand {
                        Expr::Literal(l) => l.data_id.set(Some(start)),
                        Expr::Array(a) => a.data_id.set(Some(start)),
                        Expr::Repeat(r) => r.data_id.set(Some(start)),
                        _ => {}
                    }
                    self.add_literal(start, &operand, &array(shape_ptr.pointee.clone(), Some(vec![ArraySize::Fixed(1.0)])));
                    let result = pointer(shape_ptr.pointee.clone(), false, shape_ptr.mutable, None);
                    self.expr_types.insert(expr.id(), result.clone());
                    return result;
                }
            }
        }

        // Bidirectional: propagate expected type into if-expression branches,
        // with the binding of an if let or elif let in scope in its own.
        if let Expr::If(if_expr) = expr {
            if if_expr.else_.is_some() {
                let ty = self.check_if_chain(if_expr, Some(expected));
                self.expr_types.insert(expr.id(), ty.clone());
                return ty;
            }
        }

        // Bidirectional: propagate expected type into match-expression arms
        if let Expr::Match(match_expr) = expr {
            let bindings = self.check_match_subject(match_expr);
            for (i, arm) in match_expr.arms.iter().enumerate() {
                self.in_arm(arm, &bindings[i], |c| match &arm.body {
                    ArmBody::Body(body) => c.check_body_against(body, expected),
                    ArmBody::Expr(body) => {
                        c.check_expr(body, expected, None);
                    }
                });
            }
            self.expr_types.insert(expr.id(), expected.clone());
            return expected.clone();
        }

        // a ?? b: the fallback meets what the whole is given for (see inferCoalesce).
        if let Expr::Coalesce(_) = expr {
            self.coalesce_targets.insert(expr.id(), expected.clone());
        }
        let inferred = self.infer_expr_inner(expr, true);
        let prefix = match error_context {
            Some(context) if !context.is_empty() => format!("{context}: "),
            _ => String::new(),
        };
        let prefix = prefix.as_str();

        // A single-quoted literal is codepoints, never a string, nor a constant
        // address. A string is bytes in memory, never a character.
        if let Some(codepoints) = quoted_codepoints(expr) {
            if wants_address(expected) {
                self.literal_mistakes += 1;
                let message = format!(
                    "{prefix}cannot assign {} to {} \u{2014} {}",
                    spell_codepoints(&codepoints, '\''),
                    type_to_string(expected),
                    not_a_string(&codepoints)
                );
                self.error(expr.span().start, &message, None);
                self.expr_types.insert(expr.id(), expected.clone());
                return expected.clone();
            }
        }
        if let Some(bytes) = string_bytes(expr) {
            if is_integer(expected) && (bytes.len() == 1 || one_character(&bytes).is_some()) {
                self.literal_mistakes += 1;
                let message =
                    format!("{prefix}cannot assign {} to {} \u{2014} {}", type_to_string(&inferred), type_to_string(expected), not_a_character(&bytes));
                self.error(expr.span().start, &message, None);
                self.expr_types.insert(expr.id(), expected.clone());
                return expected.clone();
            }
        }

        // Handle comptime_list against array types - propagate element type down
        if let (ResolvedType::ComptimeList(_), ResolvedType::Array(shape_array)) = (&*inferred, &*shape) {
            // If expected has inferred size, fill it in from the literal length
            let mut resolved_expected = shape.clone();
            if let Expr::Array(literal) = expr {
                if has_inferred_marker(&shape_array.sizes) {
                    resolved_expected = array(shape_array.element.clone(), Some(fill_inferred_size(&shape_array.sizes, literal.elements.len() as f64)));
                }
            }
            // Check each element against the inner element type
            if let Expr::Array(literal) = expr {
                // Determine what type to check each element against
                // For stacked sizes like [!,!]u8, peel off one level
                let inner_type = self.peel_array_size(&resolved_expected);
                for elem in &literal.elements {
                    self.check_expr(elem, &inner_type, None);
                }
            }
            // Resolve to concrete array type based on expected
            let resolved = self.resolve_list_to_array(&inferred, &resolved_expected);
            // For LSP, record the comptime_list type (not resolved) so user sees the literal type
            if let Expr::Array(_) = expr {
                self.expr_types.insert(expr.id(), inferred.clone());
            }
            // Collect literal for deferred serialization (concrete types only)
            if !resolved_expected.as_array().is_some_and(|a| has_inferred_marker(&a.sizes)) {
                self.add_literal(expr.span().start, expr, &resolved_expected);
            }
            return resolved;
        }

        // Handle comptime array ([_]T) against concrete array types
        // Must check each element individually to catch overflow (e.g., [1,10,100,1000]:[4]u8)
        if let (ResolvedType::Array(inferred_array), ResolvedType::Array(shape_array)) = (&*inferred, &*shape) {
            if has_inferred_marker(&inferred_array.sizes) && !has_inferred_marker(&shape_array.sizes) {
                // If expected has inferred size, fill it in from the literal length
                // (it has none here, as TypeScript has it too)
                let resolved_expected = shape.clone();
                if let Expr::Array(literal) = expr {
                    // Peel sizes to get the element type for checking
                    let inner_type = self.peel_array_size(&resolved_expected);
                    for elem in &literal.elements {
                        self.check_expr(elem, &inner_type, None);
                    }
                }
                // Record the inferred comptime type
                self.expr_types.insert(expr.id(), inferred.clone());
                // Collect literal for deferred serialization
                self.add_literal(expr.span().start, expr, &resolved_expected);
                // Return concretized type
                return self.concretize_to_target(&inferred, &resolved_expected);
            }
        }

        // Handle pointer-to-array with inferred size: *[_]T
        if let (Some(pointee), ResolvedType::Array(inferred_array), Expr::Array(literal)) = (&pointee_array, &*inferred, expr) {
            let pointee_arr = pointee.as_array().expect("an array");
            if has_inferred_marker(&pointee_arr.sizes) && has_inferred_marker(&inferred_array.sizes) {
                // Fill in the size from the literal
                let resolved_pointee = array(pointee_arr.element.clone(), Some(fill_inferred_size(&pointee_arr.sizes, literal.elements.len() as f64)));
                let resolved_expected = pointer(resolved_pointee.clone(), None, None, None);
                // Check elements
                let inner_type = self.peel_array_size(&resolved_pointee);
                for elem in &literal.elements {
                    self.check_expr(elem, &inner_type, None);
                }
                // Record and return
                self.expr_types.insert(expr.id(), inferred.clone());
                self.add_literal(expr.span().start, expr, &resolved_pointee);
                return resolved_expected;
            }
        }

        // (ptr, len) against a slice is that slice, built from its two parts: a
        // value like any other tuple, with nothing to lay out in the data section.
        // With names among them, its parts are the fields of the struct a slice
        // is, (ptr: [*]T, len: u32), and each is given by name.
        if let (Expr::Tuple(literal), ResolvedType::Slice(shape_slice)) = (expr, &*shape) {
            if literal.elements.len() == 2 {
                // Its parts are checked like any value that meets a type: a pointer to
                // the slice's elements, as writable as the slice, and a length that an
                // i32 holds (an i64 or a float would be the wrong wasm value).
                let parts = self.slice_parts(literal, expected, prefix);
                let ptr = parts.first().cloned().flatten();
                let len = parts.get(1).cloned().flatten();
                if let Some(ptr) = &ptr {
                    if let Some(ptr_type) = self.expr_types.get(&ptr.id()).cloned() {
                        self.coerce(ptr, &ptr_type, &many_pointer(shape_slice.element.clone(), shape_slice.mutable), "slice pointer: ");
                    }
                }
                if let Some(len) = &len {
                    if let Some(len_type) = self.expr_types.get(&len.id()).cloned() {
                        let ty = unwrap(&len_type);
                        if is_comptime_number(&ty) {
                            self.coerce(len, &len_type, &primitive(PrimitiveName::U32, None), "slice length: ");
                        } else if ty.as_primitive().is_none() || !is_integer(&ty) || byte_size(&ty).unwrap_or(8.0) > 4.0 {
                            self.error(len.span().start, &format!("slice length: cannot assign {} to u32", type_to_string(&len_type)), None);
                        }
                    }
                }
                self.expr_types.insert(expr.id(), expected.clone());
                return expected.clone();
            }

            // No other tuple is a slice. One with names is the struct a slice is,
            // given the wrong number of fields.
            let parts = ["ptr", "len"];
            let given: Vec<Option<Str>> =
                literal.elements.iter().enumerate().map(|(i, element)| element.name.clone().or_else(|| parts.get(i).map(|p| Str::from(*p)))).collect();
            let missing: Vec<Str> = parts.iter().filter(|part| !given.iter().any(|g| g.as_deref() == Some(**part))).map(|p| Str::from(*p)).collect();
            let count = format!("{} expects 2 fields, got {}", type_to_string(expected), literal.elements.len());
            let why = if !named_literal(expr) {
                format!("cannot assign {} to {}", type_to_string(&inferred), type_to_string(expected))
            } else if literal.elements.len() < 2 && !missing.is_empty() {
                format!("{count}: no value for {}", spoken(&missing, "and"))
            } else {
                count
            };
            self.error(expr.span().start, &format!("{prefix}{why}"), None);
            self.expr_types.insert(expr.id(), expected.clone());
            return expected.clone();
        }

        // Array/string literals against pointer/slice/framed-array target: allocate in data section
        let is_framed_array = shape.as_array().is_some_and(|a| a.sizes.as_ref().is_some_and(|sizes| sizes.iter().any(|s| is_framing(*s))));
        // A tuple is not an array (2.7): (1, 2, 3) is no *[3]u8 and no [!]u8.
        // (A slice is its (ptr, len), which a tuple for one gives above.)
        if matches!(expr, Expr::Tuple(_)) && (pointee_array.is_some() || is_framed_array) {
            self.error(expr.span().start, &format!("{prefix}cannot assign {} to {}", type_to_string(&inferred), type_to_string(expected)), None);
            self.expr_types.insert(expr.id(), expected.clone());
            return expected.clone();
        }
        if self.is_data_literal_expr(expr) && (pointee_array.is_some() || shape.as_slice().is_some() || is_framed_array) {
            let lit_size = self.get_literal_size(expr);
            let arr_type: Ty = match &*shape {
                ResolvedType::Slice(s) => {
                    let size = match lit_size {
                        LiteralSize::Fixed(n) => n,
                        LiteralSize::Inferred => 0.0,
                    };
                    array(s.element.clone(), Some(vec![ArraySize::Fixed(size)]))
                }
                ResolvedType::Array(_) => shape.clone(),
                _ => pointee.clone().expect("a pointer's pointee"),
            };
            // A literal is constant unless it is written with `mut`, which makes it
            // a copy of its own, shared with no other data.
            let target_mut = match &*shape {
                ResolvedType::Pointer(p) => p.mutable,
                ResolvedType::Slice(s) => s.mutable,
                _ => false,
            };
            let written = written_mut(expr);
            if target_mut {
                mark_mut(expr);
            }
            // Under `mut`, what the literal lays out apart is writable too: the rows
            // of a table, the elements of a slice of slices, a slice field. Where
            // the literal itself lacks it, the one error for it says so for all.
            let covering = target_mut || written;
            let reported = self.errors.len();
            if covering {
                self.mut_literals += 1;
            }
            self.check_data_literal_parts(expr, expected, &arr_type, prefix);
            if covering {
                self.mut_literals -= 1;
            }
            // Once nothing else is wrong with it.
            if target_mut && !written && self.errors.len() == reported {
                self.require_mut_literal(expr, expected, prefix);
            }
            self.expr_types.insert(expr.id(), expected.clone());
            return expected.clone();
        }

        // Handle array with inferred size against array with known size (e.g., RepeatExpr)
        // [_]T with initializer [value; N] should fill in size from N
        if let (ResolvedType::Array(shape_array), ResolvedType::Array(inferred_array)) = (&*shape, &*inferred) {
            if has_inferred_marker(&shape_array.sizes) && is_fixed_sizes(&inferred_array.sizes) {
                // Fill in the inferred size from the value's known size
                if let Some(inferred_total) = total_elements(&inferred_array.sizes) {
                    let resolved = array(shape_array.element.clone(), Some(fill_inferred_size(&shape_array.sizes, inferred_total)));
                    self.expr_types.insert(expr.id(), resolved.clone());
                    return resolved;
                }
            }
        }

        // Propagate expected type into tuple elements for bidirectional inference.
        // A tuple literal with names among its elements gives each field by
        // name, as a constructor's arguments do: (y: 1, x: 2) as an (x, y) has
        // an x of 2. One without names gives them by position.
        let unwrapped_expected = unwrap(expected);
        if let (ResolvedType::Tuple(expected_tuple), ResolvedType::Tuple(inferred_tuple), Expr::Tuple(literal)) = (&*unwrapped_expected, &*inferred, expr) {
            if literal.elements.iter().any(|element| element.name.is_some()) {
                let given = self.check_field_args(&literal.elements, expr.span().start, &unwrapped_expected, &type_to_string(expected), prefix, true);
                self.record_field_order(literal, &given);
                self.expr_types.insert(expr.id(), expected.clone());
                return expected.clone();
            }
            if expected_tuple.fields.len() == inferred_tuple.fields.len() {
                for (i, f) in expected_tuple.fields.iter().enumerate() {
                    if let Some(value) = literal.elements.get(i).and_then(|element| arg_value(element)) {
                        self.check_expr(&value, &f.ty, None);
                    }
                }
                self.expr_types.insert(expr.id(), expected.clone());
                return expected.clone();
            }
        }

        // Record the type for LSP hints
        // When checking against an explicit type annotation, prefer the expected type
        // so hovers show what the user wrote (e.g., []u8 not [13]u8 for string literals)
        // Exception: when expected has 'inferred' size, use the resolved type with actual length
        let is_comptime_literal = match &*inferred {
            ResolvedType::ComptimeInt(_) | ResolvedType::ComptimeFloat(_) => true,
            ResolvedType::Array(a) => has_inferred_marker(&a.sizes) || is_fixed_sizes(&a.sizes),
            _ => false,
        };
        let expected_has_inferred_size = shape.as_array().is_some_and(|a| has_inferred_marker(&a.sizes));
        let compatible = type_assignable(expected, &inferred);
        let by_name = expected.as_named().is_some() && !(shape.as_slice().is_some() && unwrap(&inferred).as_pointer().is_some());
        let record_type = if by_name || (is_comptime_literal && !expected_has_inferred_size && compatible) { expected.clone() } else { inferred.clone() };
        self.expr_types.insert(expr.id(), record_type);

        // For other types, check assignability; a constant takes the expected
        // type and a narrower value is marked to be widened. The value of an
        // expression body with several named results fills them in order: its
        // own field names give way to theirs (see checkFuncBody).
        let in_order = self.results_in_order.as_ref().is_some_and(|results| Rc::ptr_eq(results, expected));
        let filled = if in_order { self.results_filled_by(&inferred) } else { expected.clone() };
        self.coerce(expr, &inferred, &filled, prefix);

        // For return value, concretize based on expected type
        self.concretize_to_target(&inferred, expected)
    }

    // A string literal is bytes, and a slice is counted in elements. So a string
    // can only be a slice, or lie among the elements of one, where an element is
    // one byte: three bytes are not three u32s, nor three quarters of one.
    // `expr` is laid out as a `type`; `counted` is the element type of the slice
    // whose length the bytes of `expr` count towards, if there is one. The array
    // and repeat literals inside a literal are followed from here because they
    // are laid out with it, not checked one by one.
    //
    // What they hold in the end is a value, and it meets the element type as an
    // element of the outermost literal does (`among` says `expr` is one): it
    // widens to it or is an error. So `[true; 3]` is not three u32s, and the
    // i32 of `[n; 3]` is extended before it is stored into i64 slots.
    // checker.ts:6607
    pub(crate) fn check_string_elements(&mut self, expr: &Expr, ty: &Ty, counted: Option<&Ty>, prefix: &str, among: bool) {
        let value = expr;
        let mut expr = expr.clone();
        loop {
            let next = match &expr {
                Expr::Annotation(a) => a.expr.clone(),
                Expr::Group(g) => g.expr.clone(),
                _ => break,
            };
            expr = next;
        }
        let t = unwrap(ty);
        if let Expr::Literal(literal) = &expr {
            if matches!(literal.value, LiteralValue::String { .. }) {
                let element = match &*t {
                    ResolvedType::Slice(s) => Some(s.element.clone()),
                    _ => counted.cloned(),
                };
                let Some(element) = element else { return };
                if byte_size(&element) == Some(1.0) {
                    return;
                }
                let elements = type_to_string(&element);
                let what = if t.as_slice().is_some() {
                    format!("cannot assign a string literal to {}", type_to_string(ty))
                } else {
                    format!("cannot use a string literal among {elements} elements")
                };
                let example = if is_numeric(&element) { " ([1, 2, 3])" } else { "" };
                let message = format!("{prefix}{what} \u{2014} a string is bytes ([]u8); write the {elements} elements as an array literal{example}");
                self.error(expr.span().start, &message, None);
                return;
            }
        }
        if matches!(expr, Expr::Tuple(_) | Expr::Call(_)) {
            // A struct inside a nested literal is checked as any struct value is;
            // (x) around anything else is grouping.
            if t.as_tuple().is_some() {
                self.check_expr(&expr, ty, None);
                return;
            }
            let single = match &expr {
                Expr::Tuple(tuple) if tuple.elements.len() == 1 => tuple.elements[0].value.clone(),
                _ => None,
            };
            if let Some(single) = single {
                self.check_string_elements(&single, ty, counted, prefix, among);
            } else if among {
                self.check_expr(value, ty, None);
            }
            return;
        }
        if !matches!(expr, Expr::Array(_) | Expr::Repeat(_)) {
            if among {
                self.check_expr(value, ty, None);
            }
            return;
        }
        let pointee = pointee_array(&t);
        let inner: Ty = match &*t {
            ResolvedType::Slice(s) => s.element.clone(),
            _ => match &pointee {
                Some(pointee) => self.peel_array_size(pointee),
                None => {
                    if t.as_array().is_some() {
                        self.peel_array_size(&t)
                    } else {
                        ty.clone()
                    }
                }
            },
        };
        let inner_counted: Option<Ty> = match &*t {
            ResolvedType::Slice(_) => counted_element(&inner),
            ResolvedType::Pointer(_) => None,
            _ => counted.cloned(),
        };
        // Only where the literal is laid out as elements is `inner` their type.
        let elements = !Rc::ptr_eq(&inner, ty);
        let parts: Vec<Expr> = match &expr {
            Expr::Array(a) => a.elements.clone(),
            Expr::Repeat(r) => vec![r.value.clone()],
            _ => Vec::new(),
        };
        for elem in &parts {
            self.check_string_elements(elem, &inner, inner_counted.as_ref(), prefix, elements);
        }
    }

    // An array literal laid out for a fixed number of elements has that many:
    // *[3]i32 takes three, and so does each row of a *[2][3]i32, a [][3]i32 or
    // a *[2x3]i32. Fewer would leave the last ones to whatever data follows;
    // more would be bytes nothing reaches. A string is bytes, so it is that
    // many elements only where an element is one byte.
    // checker.ts:6653
    pub(crate) fn check_literal_count(&mut self, expr: &Expr, ty: &Ty, prefix: &str) {
        let e = ungrouped(expr);
        let string: Option<usize> = match &e {
            Expr::Literal(l) => match &l.value {
                LiteralValue::String { bytes } => Some(bytes.len()),
                _ => None,
            },
            _ => None,
        };
        if !matches!(e, Expr::Array(_) | Expr::Repeat(_)) && string.is_none() {
            return;
        }
        // A name, for the type or for what it points to, is the type it names.
        let t = unwrap(ty);
        let pointee = t.as_pointer().map(|p| unwrap(&p.pointee));
        let array_type: Option<Ty> = match pointee {
            Some(pointee) if pointee.as_array().is_some() => Some(pointee),
            _ => t.as_array().map(|_| t.clone()),
        };
        let array_rt = array_type.as_ref().and_then(|a| a.as_array());
        let fixed: Option<Vec<f64>> = array_rt.and_then(|a| match &a.sizes {
            Some(sizes) if !sizes.is_empty() => sizes.iter().map(|s| s.fixed()).collect(),
            _ => None,
        });
        let row: Option<Ty> = match (&*t, array_rt, &fixed) {
            (ResolvedType::Slice(s), _, _) => Some(s.element.clone()),
            (_, Some(a), Some(fixed)) if fixed.len() > 1 => Some(array(a.element.clone(), Some(fixed[1..].iter().map(|n| ArraySize::Fixed(*n)).collect()))),
            (_, Some(a), _) => Some(a.element.clone()),
            _ => None,
        };
        if let (Some(array_type), Some(_), Some(string)) = (&array_type, &fixed, string) {
            // Behind a pointer a string is the bytes of the elements, all of them;
            // but the rows of a table are laid out apart, not as these bytes.
            if let Some(table) = table_row(ty) {
                let elements = table.as_pointer().map(|p| type_to_string(&p.pointee)).unwrap_or_default();
                let message = format!(
                    "{prefix}cannot assign a string literal to {} \u{2014} a string is bytes ([]u8); write the {elements} elements as an array literal",
                    type_to_string(ty)
                );
                self.error(e.span().start, &message, None);
            } else if byte_size(array_type).is_some_and(|bytes| bytes != string as f64) {
                let message = format!("{prefix}cannot assign a string of {string} byte{} to {}", if string == 1 { "" } else { "s" }, type_to_string(ty));
                self.error(e.span().start, &message, None);
            }
            return;
        }
        if let (Some(array_rt), Some(fixed)) = (array_rt, &fixed) {
            // Among the bytes of a *[N]u8 a string is its bytes, so it counts as
            // that many elements (2.5): ["ab", "c"] is three.
            let element = unwrap(&array_rt.element);
            let bytes = fixed.len() == 1 && element.as_primitive().is_some() && byte_size(&element) == Some(1.0);
            let length = |el: &Expr| -> f64 {
                let mut lit = ungrouped(el);
                loop {
                    let next = match &lit {
                        Expr::Annotation(a) => ungrouped(&a.expr),
                        _ => break,
                    };
                    lit = next;
                }
                match &lit {
                    Expr::Literal(l) if bytes => match &l.value {
                        LiteralValue::String { bytes } => bytes.len() as f64,
                        _ => 1.0,
                    },
                    _ => 1.0,
                }
            };
            let n: Option<f64> = match &e {
                Expr::Array(a) => Some(a.elements.iter().fold(0.0, |sum, el| sum + length(el))),
                Expr::Repeat(r) => match self.eval_comptime_expr(&r.count, false) {
                    Some(ComptimeValue::Int { value }) => Some(bigint_to_number(&value)),
                    _ => None,
                },
                _ => None,
            };
            if let Some(n) = n {
                if n != fixed[0] {
                    let message = format!("{prefix}cannot assign {} element{} to {}", js_number(n), if n == 1.0 { "" } else { "s" }, type_to_string(ty));
                    self.error(e.span().start, &message, None);
                    return;
                }
            }
        }
        // The rows: fixed arrays, laid out in place or apart, or the literals an
        // array of pointers points at.
        let parts: Vec<Expr> = match &e {
            Expr::Array(a) => a.elements.clone(),
            Expr::Repeat(r) => vec![r.value.clone()],
            _ => return,
        };
        let Some(r) = row.map(|row| unwrap(&row)) else { return };
        let rows = match &*r {
            ResolvedType::Array(a) => a.sizes.as_ref().is_some_and(|sizes| sizes.iter().all(|s| s.fixed().is_some())),
            ResolvedType::Pointer(p) => unwrap(&p.pointee).as_array().is_some(),
            _ => false,
        };
        if !rows {
            return;
        }
        for element in &parts {
            self.check_literal_count(element, &r, prefix);
        }
    }

    // Peel off one size level from an array type to get the inner element type
    // [N,M]u8 -> [M]u8 (peel first dimension, remaining is M)
    // [N]u8 -> u8 (single dimension, inner type is element)
    // [N][M]u8 -> [M]u8 (element is already an array type)
    // checker.ts:6705
    pub(crate) fn peel_array_size(&mut self, t: &Ty) -> Ty {
        let Some(a) = t.as_array() else { return t.clone() };
        // If element is already an array type (nested brackets), use it directly
        if a.element.as_array().is_some() {
            return a.element.clone();
        }
        // If we have multiple sizes (multi-dimensional), peel one off
        if let Some(sizes) = &a.sizes {
            if sizes.len() > 1 {
                return array(a.element.clone(), Some(sizes[1..].to_vec()));
            }
        }
        // Single dimension or no sizes: inner type is just the element
        a.element.clone()
    }

    // Resolve a comptime_list to a concrete array type based on expected type
    // checker.ts:6719
    pub(crate) fn resolve_list_to_array(&mut self, list: &Ty, expected: &Ty) -> Ty {
        let Some(expected) = expected.as_array() else { return expected.clone() };
        // Size is either expected size or list length
        let length = list.as_comptime_list().map_or(0, |l| l.elements.len());
        let sizes = expected.sizes.clone().unwrap_or_else(|| vec![ArraySize::Fixed(length as f64)]);
        // Element type from expected
        array(expected.element.clone(), Some(sizes))
    }

    // Concretize a comptime type to match expected type
    // checker.ts:6728
    pub(crate) fn concretize_to_target(&mut self, ty: &Ty, expected: &Ty) -> Ty {
        match (&**ty, &**expected) {
            (ResolvedType::ComptimeInt(_), ResolvedType::Primitive(_)) => expected.clone(),
            (ResolvedType::ComptimeFloat(_), ResolvedType::Primitive(_)) => expected.clone(),
            (ResolvedType::ComptimeList(_), ResolvedType::Array(_)) => self.resolve_list_to_array(ty, expected),
            // Handle comptime array type ([_]T) against concrete array type
            (ResolvedType::Array(a), ResolvedType::Array(_)) if has_inferred_marker(&a.sizes) => expected.clone(),
            // Fall back to default concretization
            _ => self.concretize(ty),
        }
    }

    // typedByContext: the expression is about to meet an expected type.
    // checker.ts:6747
    pub(crate) fn infer_expr_inner(&mut self, expr: &Expr, typed_by_context: bool) -> Ty {
        // What a `mut` literal holds is writable with it (see requireMutLiteral).
        if !matches!(expr, Expr::Literal(_)) && written_mut(expr) {
            self.mut_literals += 1;
            let ty = self.infer_expr_of(expr, typed_by_context);
            self.mut_literals -= 1;
            return ty;
        }
        self.infer_expr_of(expr, typed_by_context)
    }

    // checker.ts:6760
    pub(crate) fn infer_expr_of(&mut self, expr: &Expr, typed_by_context: bool) -> Ty {
        // Inferring afresh: whatever context marked it for widening before is gone.
        self.coercions.shift_remove(&expr.id());
        // The value of a refused def, where its name is written, has its error at the def.
        if self.refused_def_use(&ExprOrType::Expr(expr.clone())) {
            return recovery();
        }
        match expr {
            Expr::Literal(e) => self.infer_literal(e, typed_by_context),

            Expr::Ident(e) => self.infer_ident(e),

            Expr::Call(e) => self.infer_call(e),

            Expr::Binary(e) => self.infer_binary(e),

            Expr::Unary(e) => self.infer_unary(e),

            Expr::Member(e) => self.infer_member(e),

            Expr::Index(e) => self.infer_index(e),

            Expr::Slice(e) => self.infer_slice(e),

            Expr::Coalesce(e) => self.infer_coalesce(e),

            Expr::Tuple(e) => self.infer_tuple(e),

            Expr::Type(e) => {
                let shown = match &e.ty {
                    Type::Ref(r) => r.name.to_string(),
                    ty => {
                        let resolved = self.resolve_type(ty);
                        type_to_string(&resolved)
                    }
                };
                self.error(e.span.start, &format!("'{shown}' is a type; a type can only be passed for a comptime parameter"), None);
                recovery()
            }

            Expr::Array(e) => self.infer_array(e, typed_by_context),

            Expr::Repeat(e) => self.infer_repeat(e),

            Expr::Group(e) => self.infer_expr(&e.expr),

            Expr::Sizeof(e) => self.infer_sizeof(e),

            Expr::SizeofData(_) => primitive(PrimitiveName::U32, None),

            Expr::If(e) => self.infer_if(e),

            Expr::Match(e) => self.infer_match(e),

            Expr::Cast(e) => {
                // Explicit cast - always returns the target type (may generate conversion code)
                let from = self.infer_expr(&e.expr);
                let to = self.resolve_type(&e.ty);
                // The cast & is before, `&p[k] as T`, says what was meant.
                if let Some(problem) = self.cast_problem_of(&e.expr, &from, &to) {
                    let precedence = if self.under_address.contains(&e.id) { self.cast_precedence(expr) } else { String::new() };
                    self.error(e.span.start, &format!("{problem}{precedence}"), None);
                }
                to
            }

            Expr::Annotation(e) => {
                // Type annotation - use bidirectional type checking to propagate type down
                // This allows [1,2,3]:[]i8 to know each element should be i8
                let mut annotation_type = self.resolve_type(&e.ty);
                self.check_expr(&e.expr, &annotation_type, None);
                // Fill in inferred size from literal if annotation has inferred size
                let filled = match &*annotation_type {
                    ResolvedType::Array(a) if has_inferred_marker(&a.sizes) => match self.get_literal_size(&e.expr) {
                        LiteralSize::Fixed(literal_size) => Some(array(a.element.clone(), Some(fill_inferred_size(&a.sizes, literal_size)))),
                        LiteralSize::Inferred => None,
                    },
                    _ => None,
                };
                if let Some(filled) = filled {
                    annotation_type = filled;
                }
                let filled = match &*annotation_type {
                    ResolvedType::Pointer(p) => match &*p.pointee {
                        ResolvedType::Array(a) if has_inferred_marker(&a.sizes) => match self.get_literal_size(&e.expr) {
                            LiteralSize::Fixed(literal_size) => {
                                Some(pointer(array(a.element.clone(), Some(fill_inferred_size(&a.sizes, literal_size))), p.boundary, p.mutable, None))
                            }
                            LiteralSize::Inferred => None,
                        },
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(filled) = filled {
                    annotation_type = filled;
                }
                annotation_type
            }
        }
    }

    // checker.ts:6864
    pub(crate) fn infer_literal(&mut self, expr: &P<LiteralExpr>, typed_by_context: bool) -> Ty {
        match &expr.value {
            LiteralValue::Int { value, .. } => comptime_int(value.clone(), false),

            LiteralValue::Float { value, .. } => comptime_float(*value),

            LiteralValue::String { bytes } => {
                // String literals have known length at compile time
                // Default to *[N]u8 - pointer to N-byte array; `mut "ab"` is a
                // writable copy of its own, a *mut [N]u8.
                let len = bytes.len();
                if !typed_by_context && expr.data_id.get().is_none() {
                    self.unplaced.push(expr.clone());
                }
                pointer(array(primitive(PrimitiveName::U8, None), Some(vec![ArraySize::Fixed(len as f64)])), false, expr.mutable.get(), None)
            }

            LiteralValue::Bool { .. } => primitive(PrimitiveName::Bool, None),
        }
    }

    // checker.ts:6886
    pub(crate) fn infer_ident(&mut self, expr: &P<IdentExpr>) -> Ty {
        let name: &str = &expr.name;
        let at = expr.span.start;
        let Some(sym) = self.lookup(name) else {
            if is_primitive_name(name) {
                self.error(at, &format!("'{name}' is a type; a type can only be passed for a comptime parameter"), None);
                return recovery();
            }
            if let Some(unseen) = self.unseen_name(name, at).filter(|unseen| !unseen.is_empty()) {
                self.error(at, &unseen, None);
                return recovery();
            }
            // A variant of an enum left out has the enum's error: its use is a
            // refused value. Where what is around it is seen as if it were a
            // constant (besidesLeftOut), it is the number it stands for.
            if self.left_out_variants.contains(name) {
                return match &self.left_out_value {
                    Some(value) => comptime_int(value.clone(), false),
                    None => recovery(),
                };
            }
            let message = self.unknown_identifier(name, false);
            self.error(at, &message, None);
            // A capitalised name stands for a variant or a type: called, it is
            // no function either.
            return if name.starts_with(|c: char| c.is_ascii_uppercase()) { recovery() } else { primitive(PrimitiveName::I32, None) };
        };

        // Record this as a reference to the symbol
        self.record_reference(name, at, true, None);
        self.read_as.insert(expr.id, sym.clone());

        match &*sym {
            Symbol::Local { ty, .. } | Symbol::Param { ty } | Symbol::Return { ty } => self.narrowed_type(name).unwrap_or_else(|| ty.get()),
            Symbol::Global { ty, .. } | Symbol::Def { ty, .. } => ty.get(),

            Symbol::Func(f) => {
                // A nested function is called, or given at compile time, and never
                // a value (N39).
                if f.nested().is_some() {
                    self.error(at, &format!("'{name}' is a nested function: it can only be called, or given for a comptime function parameter"), None);
                    return recovery();
                }
                if f.alias.as_ref().is_some_and(|alias| !alias.is_empty()) {
                    // It stands for a function chosen at compile time; there is no
                    // value of it to hold or to pass at run time.
                    self.error(
                        at,
                        &format!("'{name}' is a comptime function parameter: it can only be called, or passed on for a comptime function parameter"),
                        None,
                    );
                    return recovery();
                }
                // Of functions that share the name, the arguments of a call say
                // which is meant, and a value has none: it would be the first one
                // declared, whatever was wanted of it.
                if self.shared(name) && self.module_scope.get(name).is_some_and(|own| Rc::ptr_eq(&own, &sym)) {
                    for member in self.overloads.get(name).cloned().unwrap_or_default() {
                        self.record_reference(&member, at, true, None);
                    }
                    self.error(at, &format!("'{name}' is the name of several functions: it can only be called, where the arguments say which one"), None);
                    return recovery();
                }
                f.ty.get()
            }

            Symbol::Variant { ty, index } => {
                // A unit variant is a value of its enum. A payload variant's name
                // alone is not: its payload is to be given.
                let ty = ty.get();
                let e = unwrap(&ty);
                let Some(en) = e.as_enum() else { return ty };
                let variant = &en.variants[*index];
                if variant.fields.is_some() {
                    self.error(at, &format!("{} carries a payload: write {}", variant.name, variant_form(variant)), None);
                    return recovery();
                }
                self.variants.insert(expr.id, *index);
                ty
            }

            Symbol::Type { ty, .. } => {
                let ty = ty.get();
                // An enum's own name is no value, called or not.
                let u = unwrap(&ty);
                if u.as_enum().is_some() {
                    self.error(at, &enum_as_value(name, &u), None);
                    return recovery();
                }
                // A type's name is a value only as the callee of its constructor,
                // Point(1, 2). Anywhere else a value is wanted it is the type.
                if !self.callees.contains(&expr.id) {
                    self.error(at, &format!("'{name}' is a type; a type can only be passed for a comptime parameter"), None);
                    return recovery();
                }
                ty
            }

            Symbol::TypeFunc(t) => {
                if t.valid.get() && !self.contested.contains(name) {
                    self.error(at, &format!("'{name}' is a generic type: write {}", type_func_form(&t.decl)), None);
                }
                recovery()
            }

            Symbol::Generic(_) => {
                // Where another declaration wanted the name, its uses are not the
                // generic's: the declaration already has the error.
                if !self.contested.contains(name) {
                    self.error(at, &format!("generic function '{name}' must be called"), None);
                }
                recovery()
            }
        }
    }

    // A call is looked at before it is checked, by the call it is an argument
    // or the receiver of, and that one by the next: without a memory each level
    // of a chain would walk all the levels below it again. So a look at a call
    // that is known to check gives its type. A look at one whose errors are
    // listed fails as it did, and so does an attempt at one that failed in an
    // attempt, which keeps nothing of a failure but that it was one. Only a
    // look is cut short: what the check records, it records.
    // checker.ts:6995
    pub(crate) fn infer_call(&mut self, expr: &P<CallExpr>) -> Ty {
        if self.looking > 0 {
            if let Some(settled) = self.settled.get(&expr.id) {
                return settled.clone();
            }
            let failed = match self.failed.get(&expr.id) {
                Some(failed) => Some(failed.clone()),
                None => (self.attempting > 0 && self.refused.contains(&expr.id)).then(recovery),
            };
            if let Some(failed) = failed {
                self.errors_reported += 1;
                return failed;
            }
        }
        let reported = self.errors_reported;
        let ty = self.infer_call_inner(expr);
        if self.errors_reported > reported {
            if self.attempting > 0 {
                self.refused.insert(expr.id);
            } else {
                self.failed.insert(expr.id, ty.clone());
            }
        }
        ty
    }

    // Whether a look would be cut short at this call
    // checker.ts:7015
    pub(crate) fn known(&mut self, call: &P<CallExpr>) -> bool {
        self.settled.contains_key(&call.id) || self.failed.contains_key(&call.id) || (self.attempting > 0 && self.refused.contains(&call.id))
    }

    // checker.ts:7019
    pub(crate) fn infer_call_inner(&mut self, expr: &P<CallExpr>) -> Ty {
        // x.f(a) is the call f(x, a) where x has no member f.
        if let Expr::Member(callee) = &expr.callee {
            if let MemberAccess::Field { name } = &callee.member {
                if let Some(result) = self.infer_method_call(expr, &callee.object, name) {
                    return result;
                }
            }
        }
        // A generic comes before the builtins, so that a generic named max or min
        // is the one that is called.
        // `named`: the function the callee stands for, where its name alone does
        // not say which that is.
        let mut named: Option<Sym> = None;
        // `required`: the call is of the one function of its name, from the body
        // of an instance.
        let mut required: Option<Str> = None;
        let written = expr.args.iter().filter(|a| a.value.is_some()).count();
        if let Expr::Ident(callee) = &expr.callee {
            let name: &str = &callee.name;
            let sym = self.lookup(name);
            if let Some(sym) = &sym {
                match &**sym {
                    Symbol::Generic(_) => return self.infer_generic_call(expr, sym, name),
                    Symbol::TypeFunc(_) => return self.type_as_value(expr, sym),
                    Symbol::Variant { .. } => return self.infer_variant_call(expr, sym),
                    Symbol::Type { ty, .. } => {
                        let u = unwrap(&ty.get());
                        if u.as_enum().is_some() {
                            self.record_reference(name, callee.span.start, true, None);
                            self.error(expr.span.start, &enum_as_value(name, &u), None);
                            self.infer_args_of_refused(expr);
                            return recovery();
                        }
                    }
                    _ => {}
                }
            }
            // The symbol where it is a function, and whether it is the module's own of the name
            let func_sym: Option<Sym> = sym.clone().filter(|s| s.as_func().is_some());
            let is_alias = func_sym.as_ref().is_some_and(|s| s.as_func().is_some_and(|f| f.alias.as_ref().is_some_and(|alias| !alias.is_empty())));
            let own = match &sym {
                Some(sym) => self.module_scope.get(name).is_some_and(|own| Rc::ptr_eq(&own, sym)),
                None => false,
            };
            // In an instance a call that the generic's own module has no function
            // for is looked up in the module that started the instance's chain.
            let at_site = if sym.is_none() || (func_sym.is_some() && !is_alias && own) { self.call_at_site(expr, name) } else { None };
            if let Some(at_site) = at_site {
                if at_site.len() > 1 {
                    let Some(member) = self.pick_overload(expr, name, &at_site) else { return recovery() };
                    named = self.module_scope.get(&member);
                    self.calls.insert(expr.id, LoweredCall::Call(call_named(expr, &member)));
                } else {
                    let only = self.module_scope.get(&at_site[0]);
                    let params = only.as_ref().and_then(|only| only.ty()).map_or(0, |ty| params_of(&ty).len());
                    named = only;
                    self.calls.insert(expr.id, LoweredCall::Call(call_named(expr, &at_site[0])));
                    if written == params {
                        required = Some(callee.name.clone());
                    }
                }
            } else if let (Some(sym), true) = (&func_sym, is_alias) {
                // A comptime function parameter, in an instance, is the function it
                // was given: the call compiles as a direct call of that one.
                let f = sym.as_func().expect("a function");
                let alias = f.alias.clone().expect("an alias");
                named = Some(sym.clone());
                let lowered = call_named(expr, &alias);
                self.calls.insert(expr.id, LoweredCall::Call(lowered.clone()));
                self.record_reference(name, callee.span.start, true, None);
                // One that captures takes the variables the instance has for it (N30).
                if let Some(sets) = f.sets().filter(|sets| !sets.captures.is_empty()) {
                    let returns = f.ty.get().as_func().map(|t| t.returns.iter().map(|r| r.ty.clone()).collect()).unwrap_or_default();
                    self.nested_calls.insert(lowered.id, NestedCall { callee: alias, captures: sets.captures.clone(), writes: sets.writes.clone(), returns });
                }
            } else if let Some((sym, nested)) = func_sym.as_ref().and_then(|s| s.nested().map(|nested| (s, nested))) {
                // A nested function: a direct call of its wasm function, which
                // takes the variables it captures after the arguments (N23)
                named = Some(sym.clone());
                self.record_reference(name, callee.span.start, true, None);
                let returns = sym.ty().and_then(|ty| ty.as_func().map(|t| t.returns.iter().map(|r| r.ty.clone()).collect())).unwrap_or_default();
                self.nested_calls.insert(
                    expr.id,
                    NestedCall { callee: nested.path.clone(), captures: nested.captures().to_vec(), writes: nested.writes().to_vec(), returns },
                );
            } else if let (Some(sym), true) = (&func_sym, own) {
                // Of functions that share the name, the arguments say which is
                // meant.
                let members = self.overloads.get(name).cloned().unwrap_or_else(|| vec![callee.name.clone()]);
                if members.len() > 1 {
                    let Some(member) = self.pick_overload(expr, name, &members) else { return recovery() };
                    named = self.module_scope.get(&member);
                    if &*member != name {
                        self.calls.insert(expr.id, LoweredCall::Call(call_named(expr, &member)));
                    }
                    self.record_reference(&member, callee.span.start, true, None);
                } else if self.current_instance.is_some() && written == sym.ty().map_or(0, |ty| params_of(&ty).len()) {
                    // What the body of an instance calls is what it requires of its
                    // type arguments: see below, where the arguments are checked.
                    named = Some(sym.clone());
                    required = Some(callee.name.clone());
                    self.record_reference(name, callee.span.start, true, None);
                }
            }
        }
        // A type that is called constructs a value of it: Vec(u32)(p, 0, cap),
        // T(a, b) in an instance, where T was a type parameter, and (T, T)(a, b).
        let built = match &expr.callee {
            Expr::Type(callee) => Some(callee.ty.clone()),
            Expr::Call(_) | Expr::Tuple(_) => self.type_applied(&expr.callee),
            _ => None,
        };
        if let Some(built) = built {
            return self.infer_constructor(expr, &built);
        }

        // Check for builtin functions first. A function the program declares takes
        // the place of the builtin of the same name.
        if let (Expr::Ident(callee), None) = (&expr.callee, &named) {
            let name: &str = &callee.name;
            let declared = self.lookup(name).is_some_and(|sym| sym.as_func().is_some());
            let builtin_result = if declared { None } else { self.infer_builtin(expr, name) };
            if let Some(builtin_result) = builtin_result {
                return builtin_result;
            }

            // Primitive type cast: u64(x), f32(x), etc.
            if let Some(primitive_name) = PrimitiveName::from_name(name).filter(|_| is_primitive_name(name)) {
                let args = written_values(&expr.args);
                let to = primitive(primitive_name, None);
                if args.len() != 1 {
                    self.error(expr.span.start, &format!("type cast '{name}' expects 1 argument, got {}", args.len()), None);
                } else {
                    let from = self.infer_expr(&args[0]);
                    if let Some(problem) = self.cast_problem_of(&args[0], &from, &to) {
                        self.error(expr.span.start, &problem, None);
                    }
                }
                return to;
            }

            // In an instance, a name that is nothing at all is a function the type
            // arguments were required to bring and did not.
            if self.current_instance.is_some() && self.lookup(name).is_none() {
                let mut types: Vec<String> = Vec::new();
                for value in written_values(&expr.args) {
                    types.push(self.shown_arg(&value, &mut |c, value| c.infer_expr(value)));
                }
                self.requirement(expr.span.start, &format!("no function '{name}' accepts ({})", types.join(", ")));
                return recovery();
            }
        }

        if let Expr::Ident(callee) = &expr.callee {
            self.callees.insert(callee.id);
        }
        let callee_type = match &named {
            Some(named) => {
                let ty = named.ty().expect("a function's type");
                self.expr_types.insert(expr.callee.id(), ty.clone());
                ty
            }
            None => self.infer_expr(&expr.callee),
        };

        if let ResolvedType::Func(callee_func) = &*callee_type {
            // Only a function that is named can be called: the call compiles to
            // a direct call of it. A function held in a variable, a field or a
            // parameter would need an indirect call, which nothing emits.
            let direct = named.is_some()
                || match &expr.callee {
                    Expr::Ident(callee) => self.lookup(&callee.name).is_some_and(|sym| sym.as_func().is_some()),
                    _ => false,
                };
            if !direct {
                let message = format!(
                    "calling a function value is not supported yet: only a function named directly, or a comptime function parameter (comptime f: {}), can be called",
                    signature_text(&callee_type)
                );
                self.error(expr.span.start, &message, None);
            }

            // A function's arguments go to its parameters in order: a name in the
            // call (`f(b: 1)`, `f(b:)`) would say a parameter it does not choose.
            if expr.args.iter().any(|a| a.name.is_some()) {
                let callee_name = match &expr.callee {
                    Expr::Ident(callee) => callee.name.to_string(),
                    _ => "a function".to_string(),
                };
                self.error(expr.span.start, &format!("'{}' takes positional arguments", declared_name(&callee_name)), None);
                for arg in &expr.args {
                    if let Some(value) = arg_value(arg) {
                        if self.type_applied(&value).is_none() {
                            self.infer_expr(&value);
                        }
                    }
                }
                return result_of_call(callee_func);
            }

            // Check argument count
            let arg_count = written;
            if arg_count != callee_func.params.len() {
                let callee_name = match &expr.callee {
                    Expr::Ident(callee) => format!("'{}' ", callee.name),
                    _ => String::new(),
                };
                let counted = self.counted(expr, callee_func.params.len(), arg_count, ", ");
                self.error(expr.span.start, &format!("{callee_name}expected {counted}"), None);
            }

            // Use bidirectional type checking for arguments
            // This allows log("message") to propagate *[!u8] to the string literal
            let listed = self.errors.len();
            let reported = self.errors_reported;
            let mistakes = self.literal_mistakes;
            let mut arg_index = 0;
            for arg in &expr.args {
                if let Some(value) = &arg.value {
                    if arg_index < callee_func.params.len() {
                        let param_type = callee_func.params[arg_index].ty.clone();
                        let place = self.place(expr, arg_index);
                        self.check_expr(value, &param_type, Some(&place));
                        arg_index += 1;
                    }
                }
            }
            if let Some(required) = &required {
                if self.errors_reported > reported && self.literal_mistakes == mistakes && self.not_accepted(expr, required, listed) {
                    return recovery();
                }
            }

            // Return type of function
            let result = result_of_call(callee_func);
            let picked = matches!(self.picked.get(&expr.id), Some(Some(member)) if !member.is_empty());
            if picked && self.errors_reported == reported {
                self.settled.insert(expr.id, result.clone());
            }
            return result;
        }

        // Constructor call (type used as function): each argument is checked against
        // its field, by position or by name (Point(x: 1, y: 2)), so literals and
        // expressions inside it get concrete types.
        // A `type` that names another name for a struct (type IntVec = Vec(u32))
        // constructs what that one does.
        // Only a type constructs: a value of a struct type (p(1, 2)) is not one.
        let type_name: Option<Str> = match &expr.callee {
            Expr::Ident(callee) if self.lookup(&callee.name).is_some_and(|sym| matches!(&*sym, Symbol::Type { .. })) => Some(callee.name.clone()),
            _ => None,
        };
        let struct_ = unwrap(&callee_type);
        if let (Some(type_name), true) = (&type_name, struct_.as_tuple().is_some()) {
            let given = self.check_field_args(&expr.args, expr.span.start, &struct_, type_name, "", false);
            // With names among the arguments, it compiles as the tuple of its
            // arguments, each going to its field, as a generic type's does.
            if expr.args.iter().any(|a| a.name.is_some()) {
                self.construct_as_tuple(expr, &given);
            }
            return callee_type;
        }

        if is_recovery(&callee_type) {
            return recovery();
        }
        // x.f(a) where f is a field of x that cannot be called, and a function f
        // is there: the field won, and the function was likely meant.
        let field_name: Option<Str> = match &expr.callee {
            Expr::Member(callee) => match &callee.member {
                MemberAccess::Field { name } => Some(name.clone()),
                _ => None,
            },
            _ => None,
        };
        if let Some(field_name) = &field_name {
            let hidden = self.lookup(field_name);
            if hidden.is_some_and(|hidden| matches!(&*hidden, Symbol::Func(_) | Symbol::Generic(_))) {
                self.record_reference(field_name, expr.callee.span().end - utf16_len(field_name), true, None);
                let message = format!(
                    "cannot call non-function type: {} ('{field_name}' is a field here, and a field wins over the function '{field_name}': write {field_name}(...))",
                    type_to_string(&callee_type)
                );
                self.error(expr.span.start, &message, None);
                for arg in &expr.args {
                    if let Some(value) = &arg.value {
                        if self.type_applied(value).is_none() {
                            self.infer_expr(value);
                        }
                    }
                }
                return recovery();
            }
        }
        self.error(expr.span.start, &format!("cannot call non-function type: {}", type_to_string(&callee_type)), None);
        primitive(PrimitiveName::I32, None)
    }

    // A variant's constructor, Rgb(1, 2, 3): its payload's fields given as a
    // struct constructor's are, by position or by name. It compiles as the
    // tag, then the tuple of its arguments (TypeCheckResult.payloads), each
    // value going to its field.
    // checker.ts:7233
    pub(crate) fn infer_variant_call(&mut self, expr: &P<CallExpr>, sym: &Sym) -> Ty {
        let name: Str = match &expr.callee {
            Expr::Ident(callee) => callee.name.clone(),
            _ => Str::from(""),
        };
        self.record_reference(&name, expr.callee.span().start, true, None);
        let (ty, index) = match &**sym {
            Symbol::Variant { ty, index } => (ty.get(), *index),
            _ => {
                self.infer_args_of_refused(expr);
                return recovery();
            }
        };
        let e = unwrap(&ty);
        let Some(en) = e.as_enum() else {
            self.infer_args_of_refused(expr);
            return recovery();
        };
        let variant = &en.variants[index];
        let Some(fields) = &variant.fields else {
            self.error(expr.span.start, &format!("{name} is a unit variant: write {name}, without parentheses"), None);
            self.infer_args_of_refused(expr);
            return recovery();
        };
        let payload = tuple(fields.clone());
        let given = self.check_field_args(&expr.args, expr.span.start, &payload, &name, "", false);
        let args = tuple_of_args(expr);
        self.payloads.insert(expr.id, args.clone());
        self.expr_types.insert(args.id, payload);
        if given.iter().all(|a| a.len() == 1) {
            self.record_field_order(&args, &given);
        }
        self.variants.insert(expr.id, index);
        ty
    }

    // The arguments of a call that is refused, inferred for what they name
    // (rename finds them) and for their own errors: a type among them is part
    // of the same mistake.
    // checker.ts:7260
    pub(crate) fn infer_args_of_refused(&mut self, expr: &P<CallExpr>) {
        for arg in &expr.args {
            if let Some(value) = arg_value(arg) {
                if self.type_applied(&value).is_none() {
                    self.infer_expr(&value);
                }
            }
        }
    }

    // The values of a (ptr, len) literal that is a slice, pointer first: by
    // place, or by name where it has names (len: n, ptr: p). Null for a part
    // that is not there; a name a slice has no part of is reported, as is a
    // part given twice.
    // checker.ts:7271
    pub(crate) fn slice_parts(&mut self, expr: &P<TupleExpr>, ty: &Ty, prefix: &str) -> Vec<Option<Expr>> {
        let values: Vec<Option<Expr>> = expr.elements.iter().map(|element| arg_value(element)).collect();
        self.field_order.shift_remove(&expr.id);
        if !named_literal(&Expr::Tuple(expr.clone())) {
            return values;
        }
        let names = ["ptr", "len"];
        // `names.indexOf(element.name)`: None for -1
        let order: Vec<Option<usize>> = expr
            .elements
            .iter()
            .enumerate()
            .map(|(i, element)| match &element.name {
                None => Some(i),
                Some(name) => names.iter().position(|n| **n == **name),
            })
            .collect();
        if let Some(unknown) = order.iter().position(|part| part.is_none()) {
            let element = &expr.elements[unknown];
            let message = format!(
                "{prefix}field '{}' not found in {}: a slice's fields are ptr and len",
                element.name.as_deref().unwrap_or("null"),
                type_to_string(ty)
            );
            self.error(element.span.start, &message, None);
            return vec![None, None];
        }
        let (first, second) = (order.first().copied().flatten(), order.get(1).copied().flatten());
        if first == second {
            if let (Some(element), Some(part)) = (expr.elements.get(1), second) {
                let message = format!("{prefix}{}: field '{}' is given twice", type_to_string(ty), names.get(part).copied().unwrap_or("undefined"));
                self.error(element.span.start, &message, None);
            }
            return vec![None, None];
        }
        if first == Some(1) {
            self.field_order.insert(expr.id, vec![1, 0]);
            return vec![values.get(1).cloned().flatten(), values.first().cloned().flatten()];
        }
        values
    }

    // The arguments of a constructor, or the elements of a tuple literal with
    // names among them, each against the field it is for: an argument with a
    // name is for the field of that name, and one without is for the field at
    // its place. Gives the arguments each field was given, in the order of the
    // fields. `at` is where a count that is not the struct's is reported. A
    // constructor's arguments say which field they are checked for; a
    // literal's elements are checked as they are where the literal is.
    // checker.ts:7300
    pub(crate) fn check_field_args(&mut self, args: &[P<Arg>], at: Offset, struct_: &Ty, shown: &str, prefix: &str, literal: bool) -> Vec<Vec<P<Arg>>> {
        let before = self.errors_reported;
        let fields: Vec<ResolvedField> = struct_.as_tuple().map(|t| t.fields.clone()).unwrap_or_default();
        // The field an argument is for, by its place among the fields
        // (TypeScript keys by the field itself)
        let field_for = |arg: &P<Arg>, i: usize| -> Option<usize> {
            match arg.name.as_ref().filter(|name| !name.is_empty()) {
                Some(name) => fields.iter().position(|f| f.name.as_ref() == Some(name)),
                None => (i < fields.len()).then_some(i),
            }
        };
        let mut given: Vec<Vec<P<Arg>>> = vec![Vec::new(); fields.len()];
        if args.len() != fields.len() {
            // Too few: the fields that no value is for are named.
            let meant: Vec<Option<usize>> = args.iter().enumerate().map(|(i, arg)| field_for(arg, i)).collect();
            let missing: Vec<Option<Str>> = fields.iter().enumerate().filter(|(i, _)| !meant.contains(&Some(*i))).map(|(_, f)| f.name.clone()).collect();
            let unnamed = missing.iter().any(|name| name.is_none());
            let hint = if args.len() < fields.len() && !missing.is_empty() && !unnamed {
                let names: Vec<Str> = missing.iter().flatten().cloned().collect();
                format!(": no value for {}", spoken(&names, "and"))
            } else {
                String::new()
            };
            let message =
                format!("{prefix}{shown} expects {} field{}, got {}{hint}", fields.len(), if fields.len() == 1 { "" } else { "s" }, args.len());
            self.error(at, &message, None);
        }
        for (i, arg) in args.iter().enumerate() {
            // `x:` is shorthand for `x: x`: check the variable it names.
            let Some(value) = arg_value(arg) else { continue };
            let named = arg.name.as_ref().filter(|name| !name.is_empty());
            if let Some(index) = field_for(arg, i) {
                let f = &fields[index];
                if named.is_some() {
                    self.used_field(f, arg.span.start);
                }
                given[index].push(arg.clone());
                let context = if literal {
                    None
                } else {
                    Some(match &f.name {
                        Some(name) => format!("field {name}"),
                        None => format!("field {i}"),
                    })
                };
                self.check_expr(&value, &f.ty, context.as_deref());
            } else {
                // A tuple whose fields have no names takes its values by position.
                // The fields it has are named, or a tuple whose fields have no names
                // takes its values by position.
                let names: Vec<Option<Str>> = fields.iter().map(|f| f.name.clone()).collect();
                let hint = if names.iter().all(|name| name.is_none()) {
                    ", whose fields have no names: give the values by position".to_string()
                } else if names.len() == 1 {
                    format!(", whose only field is {}", names[0].as_deref().unwrap_or("null"))
                } else if names.iter().all(|name| name.is_some()) {
                    let names: Vec<Str> = names.iter().flatten().cloned().collect();
                    format!(", whose fields are {}", spoken(&names, "and"))
                } else {
                    String::new()
                };
                if let Some(name) = named {
                    self.error(arg.span.start, &format!("{prefix}field '{name}' not found in {shown}{hint}"), None);
                }
                self.infer_expr(&value);
            }
        }
        // As many arguments as fields, each for a field there is: then one
        // field has two of them, Pt(1, q: 2), and another none.
        if let Some(twice) = given.iter().position(|args| args.len() > 1) {
            if self.errors_reported == before {
                let name = match &fields[twice].name {
                    Some(name) => name.to_string(),
                    None => twice.to_string(),
                };
                self.error(given[twice][1].span.start, &format!("{prefix}{shown}: field '{name}' is given twice"), None);
            }
        }
        given
    }

    // A constructor compiles as the tuple of its arguments as written, and a
    // tuple literal is that tuple already: where each field is given once,
    // the element that gives it is recorded when it is not the one at its
    // place (fieldOrder). The elements are computed in the order they are
    // written, and each value goes to its field.
    // checker.ts:7350
    pub(crate) fn record_field_order(&mut self, tuple: &P<TupleExpr>, given: &[Vec<P<Arg>>]) {
        let order: Option<Vec<usize>> = if given.iter().all(|args| args.len() == 1) {
            // `tuple.elements.indexOf(arg)`; an argument is always one of them
            Some(given.iter().map(|args| tuple.elements.iter().position(|element| Rc::ptr_eq(element, &args[0])).unwrap_or(usize::MAX)).collect())
        } else {
            None
        };
        // A literal checked again, against another type, is what the last check says.
        match order {
            Some(order) if order.iter().enumerate().any(|(field, element)| *element != field) => {
                self.field_order.insert(tuple.id, order);
            }
            _ => {
                self.field_order.shift_remove(&tuple.id);
            }
        }
    }

    // checker.ts:7357
    pub(crate) fn construct_as_tuple(&mut self, expr: &P<CallExpr>, given: &[Vec<P<Arg>>]) {
        if !given.iter().all(|args| args.len() == 1) {
            return;
        }
        let tuple = tuple_of_args(expr);
        self.calls.insert(expr.id, LoweredCall::Tuple(tuple.clone()));
        self.record_field_order(&tuple, given);
    }

    // `fail` of inferConstructor, typeAsValue and inferBuiltin: the arguments
    // of the refused call. A type among them, T(u8), is part of the same mistake.
    fn fail_call(&mut self, expr: &P<CallExpr>, message: Option<&str>) -> Ty {
        if let Some(message) = message.filter(|m| !m.is_empty()) {
            self.error(expr.span.start, message, None);
        }
        self.infer_args_of_refused(expr);
        recovery()
    }

    // Vec(u32)(p, 0, cap), or T(a, b) in an instance: a value of the type the
    // callee is, built from its fields by position or by name. It compiles as
    // the tuple of its arguments, each going to its field, which is what the
    // same struct written out as a literal compiles as.
    // checker.ts:7368
    pub(crate) fn infer_constructor(&mut self, expr: &P<CallExpr>, built: &Type) -> Ty {
        let before = self.errors_reported;
        let ty = self.resolve_type(built);
        if is_recovery(&ty) || self.errors_reported > before {
            return self.fail_call(expr, None);
        }
        let struct_ = unwrap(&ty);
        if struct_.as_enum().is_some() {
            let message = enum_as_value(&type_to_string(&ty), &struct_);
            return self.fail_call(expr, Some(&message));
        }
        if struct_.as_tuple().is_none() {
            let message = format!("{} is not a struct or tuple type: it has no constructor; to convert a number write x as T", type_to_string(&ty));
            return self.fail_call(expr, Some(&message));
        }
        let given = self.check_field_args(&expr.args, expr.span.start, &struct_, &type_to_string(&ty), "", false);
        self.construct_as_tuple(expr, &given);
        ty
    }

    // A generic type where a value is expected: applied, it is a type like any
    // other; called without its type arguments, it is not yet one.
    // checker.ts:7392
    pub(crate) fn type_as_value(&mut self, expr: &P<CallExpr>, sym: &Sym) -> Ty {
        let name: Str = match &expr.callee {
            Expr::Ident(callee) => callee.name.clone(),
            _ => Str::from(""),
        };
        self.record_reference(&name, expr.callee.span().start, true, None);
        let applied = self.type_applied(&Expr::Call(expr.clone()));
        if let Some(applied) = applied {
            self.error(expr.span.start, &format!("'{}' is a type; a type can only be passed for a comptime parameter", type_text(&applied)), None);
        } else {
            if let Some(t) = sym.as_typefunc() {
                if t.valid.get() && !self.contested.contains(&name) {
                    self.error(expr.span.start, &format!("'{name}' is a generic type: write {}", type_func_form(&t.decl)), None);
                }
            }
            self.infer_args_of_refused(expr);
        }
        recovery()
    }

    // Reports what a call asks for and nothing provides. In an instance that
    // is something its body requires of the type arguments, and it is said
    // once for the instance, however many of its calls ask for it.
    // checker.ts:7413
    pub(crate) fn requirement(&mut self, offset: Offset, message: &str) {
        if self.current_instance.is_some() {
            let said = self.at_source(offset, message, Vec::new()).message;
            if self.errors.iter().any(|e| e.message == said) {
                self.errors_reported += 1;
                return;
            }
        }
        self.error(offset, message, None);
    }

    // An argument as a message about its call lists it: by its type, or, where
    // a type was written for a comptime parameter, by that type.
    // checker.ts:7426
    pub(crate) fn shown_arg(&mut self, arg: &Expr, type_of: &mut dyn FnMut(&mut Self, &Expr) -> Ty) -> String {
        match self.type_applied(arg) {
            Some(written) => type_text(&written),
            None => {
                let ty = type_of(self, arg);
                type_to_string(&ty)
            }
        }
    }

    // What a message calls the argument at `index` of a call: its place as the
    // call was written. Of x.f(a), which is held as f(x, a), x is the receiver
    // and a the first argument.
    // checker.ts:7434
    pub(crate) fn place(&mut self, call: &P<CallExpr>, index: usize) -> String {
        let Some(receiver) = self.receivers.get(&call.id) else { return format!("argument {}", index + 1) };
        let receiver = receiver.id();
        // `findIndex`: -1 where none is, which no index is and every index is past
        let slot = call.args.iter().position(|a| a.value.as_ref().is_some_and(|value| value.id() == receiver));
        match slot {
            Some(slot) if index == slot => "receiver".to_string(),
            Some(slot) if index < slot => format!("argument {}", index + 1),
            _ => format!("argument {index}"),
        }
    }

    // "2 arguments, got 3", counted as the call was written: the receiver of
    // x.f(a) is not one of what stands in the parentheses.
    // checker.ts:7443
    pub(crate) fn counted(&mut self, call: &P<CallExpr>, wanted: usize, got: usize, between: &str) -> String {
        let plural = |n: i64| format!("{n} argument{}", if n == 1 { "" } else { "s" });
        if !self.receivers.contains_key(&call.id) {
            return format!("{}{between}got {got}", plural(wanted as i64));
        }
        // A function that takes nothing has no place for a receiver either.
        if wanted == 0 {
            return format!("{}{between}got {got}: the receiver is one", plural(0));
        }
        format!("{} after the receiver{between}got {}", plural(wanted as i64 - 1), got as i64 - 1)
    }

    // A call of `name` with its type arguments written, as a message shows it:
    // in the form the call has, f(u32, ...) or x.f(u32, ...).
    // checker.ts:7453
    pub(crate) fn written(&mut self, call: &P<CallExpr>, name: &str, type_args: &[Str], values: usize) -> String {
        let receiver = self.receivers.get(&call.id);
        let rest = if values as i64 - i64::from(receiver.is_some()) > 0 { ", ..." } else { "" };
        let before = match receiver {
            None => String::new(),
            Some(Expr::Ident(receiver)) => format!("{}.", receiver.name),
            Some(_) => ".".to_string(),
        };
        format!("{before}{name}({}{rest})", type_args.join(", "))
    }

    // `fail` of pickOverload
    fn fail_pick(&mut self, expr: &P<CallExpr>, members: &[Str], args: &[Expr], message: Option<&str>) -> Option<Str> {
        if self.attempting == 0 {
            self.picked.insert(expr.id, None);
        }
        if let Some(message) = message {
            self.requirement(expr.span.start, message);
        }
        // A call that failed is still a use of what it tried to call.
        for member in members {
            self.record_reference(member, expr.callee.span().start, true, None);
        }
        for arg in args {
            self.infer_expr(arg);
        }
        None
    }

    // Which of the functions that share a name a call means: the one whose
    // parameter types are the types of the arguments that have one, where the
    // others (untyped literals) fit, or else the only one the arguments can be
    // passed to. Null, with the error reported, when there is none or more
    // than one.
    // checker.ts:7465
    pub(crate) fn pick_overload(&mut self, expr: &P<CallExpr>, name: &str, members: &[Str]) -> Option<Str> {
        let args = written_values(&expr.args);
        match self.picked.get(&expr.id).cloned() {
            Some(Some(known)) if !known.is_empty() => return Some(known),
            Some(None) => return self.fail_pick(expr, members, &args, None),
            _ => {}
        }

        // What each argument is by itself. One that is nothing by itself takes
        // no part in the first step: an `if` whose branches are literals of two
        // shapes has a type only where a parameter gives it one.
        let mut alone: Vec<Option<Ty>> = Vec::with_capacity(args.len());
        for arg in &args {
            alone.push(self.alone(arg));
        }
        let types: Vec<Ty> = alone.iter().flatten().cloned().collect();
        let typed = types.len() == args.len();

        let mut candidates: Vec<(Str, Vec<ResolvedField>)> = Vec::new();
        for member in members {
            if let Some(sym) = self.module_scope.get(member) {
                if let Symbol::Func(f) = &*sym {
                    let params = params_of(&f.ty.get());
                    if params.len() == args.len() {
                        candidates.push((member.clone(), params));
                    }
                }
            }
        }
        // An argument without a type of its own (a literal, or one that is
        // nothing by itself) is exact wherever it fits: gt(x, 10) with x a u32
        // is gt(u32, u32), not gt(f64, f64), which would convert x. So is a
        // tuple of typed values and literals where its typed values are exact:
        // f((x, 1)) is f((u32, u32)). Functions that are exact alike are as
        // ambiguous as before.
        let own: Vec<Option<Ty>> = alone.iter().map(|ty| ty.clone().filter(has_own_type)).collect();
        let mut found = self.exact(&candidates, &args, &alone, &own, false, false);
        if found.len() != 1 {
            found = self.exact(&candidates, &args, &alone, &own, true, false);
        }
        // A tuple literal gives a struct's fields by name or by place wherever it
        // stands, inside another literal and behind & too, and with no names at
        // all: s((n: k, at: (y: 1, x: 2))), k(&(y: 1, x: n)) and g((n, 1)) are
        // exact for the function whose fields their typed parts are. Asked only
        // where the steps before found no one function, so no call they settle
        // changes.
        if found.len() != 1 {
            found = self.exact(&candidates, &args, &alone, &own, false, true);
        }
        if found.len() != 1 {
            found = self.exact(&candidates, &args, &alone, &own, true, true);
        }
        if found.len() != 1 {
            let mut fitting = Vec::new();
            for (index, (_, params)) in candidates.iter().enumerate() {
                let mut all = true;
                for (i, arg) in args.iter().enumerate() {
                    if !self.fits(arg, &params[i].ty) {
                        all = false;
                        break;
                    }
                }
                if all {
                    fitting.push(index);
                }
            }
            found = fitting;
        }
        if found.len() != 1 {
            // An argument that is nothing by itself, and that no one function gives
            // a type: what is wrong with it is what there is to say.
            if !typed {
                return self.fail_pick(expr, members, &args, None);
            }
            let mut shown: Vec<String> = Vec::with_capacity(args.len());
            for (i, arg) in args.iter().enumerate() {
                let ty = types[i].clone();
                shown.push(self.shown_arg(arg, &mut |_, _| ty.clone()));
            }
            let shown = shown.join(", ");
            let message = if found.is_empty() { format!("no function '{name}' accepts ({shown})") } else { format!("'{name}' is ambiguous for ({shown})") };
            return self.fail_pick(expr, members, &args, Some(&message));
        }
        let member = candidates[found[0]].0.clone();
        self.picked.insert(expr.id, Some(member.clone()));
        Some(member)
    }

    // `exact` of pickOverload: the candidates whose parameters are the types
    // the arguments have of their own. `ranges_off`: the types are compared
    // without their ranges (`as` is withoutRanges); `deep`: a literal is laid
    // out for the parameter wherever it stands (`lay` is laidLiteral).
    fn exact(&mut self, candidates: &[(Str, Vec<ResolvedField>)], args: &[Expr], alone: &[Option<Ty>], own: &[Option<Ty>], ranges_off: bool, deep: bool) -> Vec<usize> {
        // The type of a value that is only known to lie in a range (a loop
        // counter that is a u32#12) is its type without the range, unless a
        // parameter asks for that very range.
        fn key(ty: &Ty) -> Option<String> {
            // canonicalKey throws for a type that is not concrete, which one
            // with a type of its own is
            has_own_type(ty).then(|| canonical_key(ty).unwrap_or_else(|message| panic!("{message}")))
        }
        fn same(param: &Ty, arg: &Ty) -> bool {
            match key(arg) {
                Some(arg) => key(param).is_some_and(|param| param == arg),
                None => false,
            }
        }
        let as_ = |ty: &Ty| if ranges_off { without_ranges(ty) } else { ty.clone() };
        // A tuple literal with names gives a struct's fields by name, in any
        // order (2.8): (y: 2, x: n) is a (x: u8, y: u8) as (x: n, y: 2) is.
        let lay = |param: &Ty, i: usize, ty: &Ty| -> Ty {
            if deep {
                laid_literal(&args[i], param, ty)
            } else if named_literal(&args[i]) {
                by_field_names(param, ty)
            } else {
                ty.clone()
            }
        };
        let exact_parts = |param: &Ty, arg: Option<Ty>| -> bool {
            let Some(arg) = arg else { return true };
            let filled = literals_as(param, &arg);
            !has_own_type(&filled) || same(param, &as_(&filled))
        };
        let mut found = Vec::new();
        for (index, (_, params)) in candidates.iter().enumerate() {
            let typed = params.iter().enumerate().all(|(i, p)| match &own[i] {
                None => true,
                Some(own) => same(&p.ty, &as_(&lay(&p.ty, i, own))),
            });
            if !typed {
                continue;
            }
            let mut rest = true;
            for (i, p) in params.iter().enumerate() {
                if own[i].is_some() {
                    continue;
                }
                let fits = self.fits(&args[i], &p.ty) && exact_parts(&p.ty, alone[i].as_ref().map(|ty| lay(&p.ty, i, ty)));
                if !fits {
                    rest = false;
                    break;
                }
            }
            if rest {
                found.push(index);
            }
        }
        found
    }

    // `look` of alone
    fn look_alone(&mut self, expr: &Expr) -> Option<Ty> {
        let reported = self.errors_reported;
        let ty = self.infer_expr(expr);
        if self.errors_reported > reported || unresolved(&ty) {
            None
        } else {
            Some(ty)
        }
    }

    // The type an expression has by itself, or null where it has an error of
    // its own, which is not reported: whoever asks goes on to check the
    // expression, against a type that may be the one thing it lacked. A call
    // lacks nothing: it is what it is whatever is expected of it, and its
    // errors are reported here.
    // checker.ts:7545
    pub(crate) fn alone(&mut self, expr: &Expr) -> Option<Ty> {
        let Expr::Call(call) = expr else { return self.attempt(Some(expr), |c| c.look_alone(expr)) };
        if let Some(settled) = self.settled.get(&call.id) {
            return Some(settled.clone());
        }
        if self.failed.contains_key(&call.id) || (self.attempting > 0 && self.refused.contains(&call.id)) {
            return None;
        }
        self.untraced(Some(expr), |c| c.look_alone(expr))
    }

    // In an instance, arguments that the one function of a name does not take
    // are something the body requires of the type arguments and they do not
    // bring: one error, in place of the one each argument was given (those
    // listed from `listed` on). Only where each argument is something by
    // itself: an error of its own stays as it is.
    // checker.ts:7563
    pub(crate) fn not_accepted(&mut self, expr: &P<CallExpr>, name: &str, listed: usize) -> bool {
        let args = written_values(&expr.args);
        let mut types: Vec<Ty> = Vec::new();
        for arg in &args {
            if let Some(ty) = self.alone(arg) {
                types.push(ty);
            }
        }
        if types.len() != args.len() {
            return false;
        }
        self.errors.truncate(listed);
        let mut shown: Vec<String> = Vec::with_capacity(args.len());
        for (i, arg) in args.iter().enumerate() {
            let ty = types[i].clone();
            shown.push(self.shown_arg(arg, &mut |_, _| ty.clone()));
        }
        self.requirement(expr.span.start, &format!("no function '{name}' accepts ({})", shown.join(", ")));
        true
    }

    // Whether an argument can be passed for a parameter of this type: it is
    // checked as the argument of a call is, and nothing of the check stays.
    // checker.ts:7575
    pub(crate) fn fits(&mut self, arg: &Expr, ty: &Ty) -> bool {
        self.attempt(Some(arg), |c| {
            let reported = c.errors_reported;
            c.check_expr(arg, ty, None);
            c.errors_reported == reported
        })
    }

    // `fail` of inferMethodCall
    fn fail_method(&mut self, expr: &P<CallExpr>, receiver: &Expr, at: Offset, message: Option<&str>) -> Ty {
        if self.attempting == 0 {
            self.method_calls.insert(expr.id, MethodCall::Failed);
        }
        if let Some(message) = message {
            self.requirement(at, message);
        }
        self.infer_expr(receiver);
        for arg in &expr.args {
            if let Some(value) = &arg.value {
                if self.type_applied(value).is_none() {
                    self.infer_expr(value);
                }
            }
        }
        recovery()
    }

    // x.f(a, b) where x has no member f is the call f(x, a, b): the receiver is
    // the first argument that is not a comptime one, passed as it is written.
    // Gives the type of that call, or null where f is a member of x and the
    // call is one of that member's value.
    // checker.ts:7587
    pub(crate) fn infer_method_call(&mut self, expr: &P<CallExpr>, receiver: &Expr, name: &str) -> Option<Ty> {
        // What is said of the call is said at the method's name: the calls of a
        // chain all start where the chain does.
        let at = expr.callee.span().end - utf16_len(name);
        let call: P<CallExpr> = match self.method_calls.get(&expr.id).cloned() {
            Some(MethodCall::Member) => return None,
            Some(MethodCall::Failed) => return Some(self.fail_method(expr, receiver, at, None)),
            Some(MethodCall::Call(call)) => call,
            None => {
                // A chain is looked at from where it starts: each of its calls then
                // looks no further down than the call before it.
                let mut below: Vec<Expr> = Vec::new();
                let mut r = receiver.clone();
                loop {
                    let next = match &r {
                        Expr::Call(call) => match &call.callee {
                            Expr::Member(callee) if !self.known(call) => callee.object.clone(),
                            _ => break,
                        },
                        _ => break,
                    };
                    below.push(r);
                    r = next;
                }
                for i in (1..below.len()).rev() {
                    self.alone(&below[i]);
                }
                // Members win, so the receiver's type is needed before anything else.
                // A receiver that is nothing by itself has no members to speak of: it
                // may still be what the function's first parameter takes, as the same
                // expression is when it is written as the first argument.
                let ty = self.alone(receiver);
                if let Some(ty) = &ty {
                    if has_member(ty, name) {
                        self.method_calls.insert(expr.id, MethodCall::Member);
                        return None;
                    }
                }

                // The call is written out with the method's name where it stands, so
                // that what is said about the callee is said there, and so that each
                // call of a chain, which all start where the chain does, has a place
                // of its own.
                let callee = Expr::Ident(Rc::new(IdentExpr { id: fresh_id(), name: Str::from(name), span: Span::new(at, expr.callee.span().end) }));
                let self_arg = Rc::new(Arg::new(receiver.span(), None, Some(receiver.clone())));
                let sym = self.lookup(name);
                let slot = match sym.as_deref() {
                    Some(Symbol::Generic(g)) => receiver_slot(&g.decl, expr.args.len() + 1),
                    _ => 0,
                }
                .min(expr.args.len());
                let mut args: Vec<P<Arg>> = expr.args[..slot].to_vec();
                args.push(self_arg);
                args.extend(expr.args[slot..].iter().cloned());
                let call = Rc::new(CallExpr { id: fresh_id(), callee, args, span: Span::new(at, expr.span.end) });
                self.receivers.insert(call.id, receiver.clone());
                // A builtin is a function too, unless something of the program has
                // its name. In an instance, so is a function of the site's (see
                // callAtSite), which the call finds for itself.
                let inst = self.current_instance.clone();
                let builtin = BUILTIN_NAMES.contains(&name);
                let at_site = match &inst {
                    Some(inst) if sym.is_none() && inst.site != self.id && !builtin && !is_primitive_name(name) => !self.at_site(inst, name).is_empty(),
                    _ => false,
                };
                let callable = matches!(sym.as_deref(), Some(Symbol::Generic(_)) | Some(Symbol::Func(_))) || (sym.is_none() && builtin) || at_site;
                // With nothing that could take it, what is wrong with the receiver is
                // all there is to say. Functions that share the name and a generic
                // find that out for themselves.
                let single: Option<Sym> = match &sym {
                    Some(sym) if sym.as_func().is_some() && !self.shared(name) => Some(sym.clone()),
                    _ => None,
                };
                let first: Option<Ty> = single.as_ref().and_then(|single| single.ty()).and_then(|ty| params_of(&ty).first().map(|p| p.ty.clone()));
                if ty.is_none() {
                    let nothing_takes_it = !callable
                        || match (&single, &first) {
                            (Some(_), Some(first)) => !self.fits(receiver, first),
                            (Some(_), None) => true,
                            (None, _) => false,
                        };
                    if nothing_takes_it {
                        // The function is named all the same, as it is in f(x) with x wrong:
                        // it is used, and the editor finds it there.
                        if single.is_some() {
                            self.record_reference(name, at, true, None);
                        }
                        return Some(self.fail_method(expr, receiver, at, None));
                    }
                }
                if let (false, Some(ty)) = (callable, &ty) {
                    let mut types = vec![type_to_string(ty)];
                    for value in written_values(&expr.args) {
                        types.push(self.shown_arg(&value, &mut |c, value| c.peek(value)));
                    }
                    let message = format!("no field '{name}' on type {}, and no function '{name}' accepts ({})", type_to_string(ty), types.join(", "));
                    return Some(self.fail_method(expr, receiver, at, Some(&message)));
                }
                // A value has no address, and none is taken for it.
                if let (Some(sym), Some(ty)) = (&sym, &ty) {
                    if let Some(pointer) = self.pointer_wanted(sym, name, &expr.args, receiver, ty).filter(|p| !p.is_empty()) {
                        self.record_reference(name, at, true, None);
                        let message = format!(
                            "{name} takes {pointer} first; the receiver is a {}, which is held in registers and has no address",
                            type_to_string(ty)
                        );
                        return Some(self.fail_method(expr, receiver, at, Some(&message)));
                    }
                }
                self.method_calls.insert(expr.id, MethodCall::Call(call.clone()));
                call
            }
        };
        self.calls.insert(expr.id, LoweredCall::Call(call.clone()));
        let reported = self.errors_reported;
        let result = self.infer_expr(&Expr::Call(call));
        // A builtin's value can be a constant, which is more than its type.
        if self.errors_reported == reported && self.lookup(name).is_some() {
            self.settled.insert(expr.id, result.clone());
        }
        Some(result)
    }

    // In an instance whose chain was started by another module's code: where
    // the generic's own module has no function of this name that takes the
    // call's arguments, the site's functions of the name, under the names
    // this module calls them by (hash@main); null where the call is the
    // module's own. A library's functions come first and cannot be replaced
    // from outside, and only the callee of a call is looked up at the site:
    // the types, globals and helpers of a generic's body are always its own
    // module's. The instance is then the site's own (see Instance.usedSite).
    // checker.ts:7681
    pub(crate) fn call_at_site(&mut self, expr: &P<CallExpr>, name: &str) -> Option<Vec<Str>> {
        let inst = self.current_instance.clone()?;
        let site = inst.site;
        if site == self.id {
            return None;
        }
        let own = self.lookup(name);
        // A builtin and a cast are the language's: where the generic's module
        // has no function of the name, they answer, whatever the site declares.
        if own.is_none() && (BUILTIN_NAMES.contains(&name) || is_primitive_name(name)) {
            return None;
        }
        if own.is_some_and(|own| own.as_func().is_some()) {
            let args = written_values(&expr.args);
            let members = self.overloads.get(name).cloned().unwrap_or_else(|| vec![Str::from(name)]);
            for member in &members {
                // `takes`
                let Some(sym) = self.module_scope.get(member) else { continue };
                let Symbol::Func(f) = &*sym else { continue };
                let params = params_of(&f.ty.get());
                if params.len() != args.len() {
                    continue;
                }
                let mut takes = true;
                for (i, arg) in args.iter().enumerate() {
                    if !self.fits(arg, &params[i].ty) {
                        takes = false;
                        break;
                    }
                }
                if takes {
                    return None;
                }
            }
        }
        // What the call is depends on the site from here, also where the site
        // has nothing of the name: another site may have the function.
        let members = self.at_site(&inst, name);
        if members.is_empty() {
            return None;
        }
        let path = self.file_path.clone().unwrap_or_else(|| Str::from(""));
        let offset = expr.callee.span().start % INSTANCE_STRIDE;
        let mut aliases = Vec::with_capacity(members.len());
        for member in &members {
            let sym = self.with_ctx(site, |s| s.module_scope.get(member));
            let alias = self.extern_func(site, member);
            if !self.module_scope.has(&alias) {
                // One of functionsNamed: a function
                if let Some(Symbol::Func(f)) = sym.as_deref() {
                    self.module_scope.set(&alias, Symbol::new_func(f.ty.get(), f.inline));
                }
            }
            let call = InstanceCall { path: path.clone(), offset, label: inst.label.clone() };
            self.with_ctx(site, |s| {
                let calls = s.called_from_instances.entry(member.clone()).or_default();
                if !calls.iter().any(|c| c.path == call.path && c.offset == call.offset) {
                    calls.push(call);
                }
            });
            aliases.push(Str::from(alias));
        }
        Some(aliases)
    }

    // The functions of the name an instance's site has for a call of its body,
    // by their names there. The instance depends on the site from then on, and
    // holds what was found by the names the body calls them (see sharedWith).
    // checker.ts:7716
    pub(crate) fn at_site(&mut self, inst: &Inst, name: &str) -> Vec<Str> {
        let site = inst.site;
        let members = self.with_ctx(site, |s| s.functions_named(name));
        inst.used_site.set(true);
        let mut found: Vec<Str> = Vec::with_capacity(members.len());
        for member in &members {
            let origin = self.with_ctx(site, |s| s.origin_of(member));
            found.push(Str::from(self.extern_name(&origin)));
        }
        inst.looked_up.borrow_mut().insert(Str::from(name), found);
        members
    }

    // Whether an instance made for one site's code is what another site's
    // code would get: each name its body, and the body of each instance it
    // calls, looked up at its site stands for the same functions at this one.
    // A generic's module is a site of its own that looks up nothing.
    // checker.ts:7728
    pub(crate) fn shared_with(&mut self, inst: &Inst, site: CtxId) -> bool {
        let mut seen: RcSet<Instance> = RcSet::new();
        self.alike(inst, site, &mut seen)
    }

    // `alike` of sharedWith
    fn alike(&mut self, one: &Inst, site: CtxId, seen: &mut RcSet<Instance>) -> bool {
        if seen.contains(one) {
            return true;
        }
        seen.insert(one);
        let looked_up: Vec<(Str, Vec<Str>)> = one.looked_up.borrow().iter().map(|(name, found)| (name.clone(), found.clone())).collect();
        for (name, found) in &looked_up {
            let there = if site == one.owner { Vec::new() } else { self.with_ctx(site, |s| s.functions_named(name)) };
            let mut names: Vec<String> = Vec::with_capacity(there.len());
            for member in &there {
                let origin = self.with_ctx(site, |s| s.origin_of(member));
                names.push(self.with_ctx(one.owner, |o| o.extern_name(&origin)));
            }
            if names.len() != found.len() || names.iter().zip(found).any(|(n, f)| **n != **f) {
                return false;
            }
        }
        for request in one.requests() {
            if !self.alike(&request, site, seen) {
                return false;
            }
        }
        true
    }

    // The module's functions of a name that an instance of another module's
    // generic can call, by the names they are known by here: not a comptime
    // function parameter's, and not a test's.
    // checker.ts:7746
    pub(crate) fn functions_named(&mut self, name: &str) -> Vec<Str> {
        let members = self.overloads.get(name).cloned().unwrap_or_else(|| vec![Str::from(name)]);
        members
            .into_iter()
            .filter(|member| {
                let Some(sym) = self.module_scope.get(member) else { return false };
                let plain = matches!(&*sym, Symbol::Func(f) if !f.alias.as_ref().is_some_and(|alias| !alias.is_empty()));
                plain && !self.test_only.contains(member) && !self.test_declared.contains(&sym)
            })
            .collect()
    }

    // Whether several functions of the module share this name
    // checker.ts:7754
    pub(crate) fn shared(&mut self, name: &str) -> bool {
        self.overloads.get(name).map_or(1, Vec::len) > 1
    }

    // `pointsTo` of pointerWanted
    fn points_to(&mut self, ty: &Ty, value: &Expr, receiver: &Ty) -> bool {
        let u = unwrap(ty);
        match &*u {
            ResolvedType::Pointer(p) => type_assignable(&p.pointee, receiver) && !self.fits(value, ty),
            _ => false,
        }
    }

    // `quietly` of pointerWanted: a type that resolves without a word, or
    // null: this only asks.
    fn quietly(&mut self, owner: CtxId, resolve: impl FnOnce(&mut CheckContext) -> Ty) -> Option<Ty> {
        self.with_ctx(owner, |owner| {
            owner.attempt(None, |owner| {
                let reported = owner.errors_reported;
                let ty = resolve(owner);
                if owner.errors_reported == reported {
                    Some(ty)
                } else {
                    None
                }
            })
        })
    }

    // The pointer type a function takes as its first argument, where the
    // receiver of a method call is a value of what that pointer points to.
    // A literal is no such value: passed for a pointer it is data in memory,
    // as it is when it is written as the first argument. An array written out
    // is one even where it can't be laid out (a row of a table known only at
    // run time): what is wrong with it is said as it is of the argument.
    // checker.ts:7764
    pub(crate) fn pointer_wanted(&mut self, sym: &Sym, name: &str, args: &[P<Arg>], value: &Expr, receiver: &Ty) -> Option<String> {
        if unwrap(receiver).as_pointer().is_some() || is_array_literal(value) {
            return None;
        }
        if let Symbol::Func(f) = &**sym {
            // Of functions that share the name, another may take the value.
            let first = if self.shared(name) { None } else { params_of(&f.ty.get()).first().map(|p| p.ty.clone()) };
            return match first {
                Some(first) if self.points_to(&first, value, receiver) => Some(type_to_string(&first)),
                _ => None,
            };
        }
        let Symbol::Generic(g) = &**sym else { return None };
        if !g.valid.get() {
            return None;
        }
        let owner = g.owner;
        let params = generic_params(&g.decl);
        let first = params.iter().find(|p| !p.comptime)?.clone();
        let Type::Pointer(first_pointer) = &first.ty else { return None };
        let type_params: Vec<Str> = params.iter().filter(|p| is_inferable(p)).filter_map(|p| p.ident.clone()).collect();
        let mut bound: IndexMap<Str, Ty> = IndexMap::default();
        if args.len() + 1 == params.len() {
            // The type arguments are written, after the receiver.
            for (i, p) in params.iter().filter(|p| !Rc::ptr_eq(p, &first)).enumerate() {
                let value = args[i].value.clone();
                let ident = p.ident.clone().unwrap_or_else(|| Str::from(""));
                let written = match &value {
                    Some(value) if is_type_param(p) => self.type_applied(value),
                    _ => None,
                };
                let ty = match &written {
                    Some(written) => {
                        let own = self.id;
                        self.quietly(own, |c| c.resolve_type(written))
                    }
                    None => None,
                };
                if let Some(ty) = ty {
                    bound.insert(ident.clone(), ty);
                }
                let number = match &value {
                    Some(value) if is_value_param(p) => self.eval_comptime_expr(value, false),
                    _ => None,
                };
                if let Some(ComptimeValue::Int { value }) = number {
                    bound.insert(ident, comptime_int(value, false));
                }
            }
        } else {
            // The receiver decides them as it would behind the pointer.
            let mut expand = |applied: &P<TypeApply>| self.with_ctx(owner, |o| o.expand_type_apply(applied));
            match_type(&first_pointer.pointee, receiver, &type_params, &mut bound, false, Some(&mut expand), &[]);
        }
        let unbound = {
            let mut expand = |applied: &P<TypeApply>| self.with_ctx(owner, |o| o.expand_type_apply(applied));
            mentions_unbound(&first.ty, &type_params, &bound, Some(&mut expand), &[])
        };
        if unbound {
            return None;
        }
        let wanted = self.quietly(owner, |o| o.resolve_bound(&first.ty, &bound))?;
        if self.points_to(&wanted, value, receiver) {
            Some(type_to_string(&wanted))
        } else {
            None
        }
    }

    // Handle builtin functions: memset, memcpy, zero
    // Returns null if not a builtin, otherwise returns the result type.
    // The BuiltinCall entry each one records is what tells codegen that the call
    // is to the builtin: the name alone could be a function of the program's.
    // checker.ts:7812
    pub(crate) fn infer_builtin(&mut self, expr: &P<CallExpr>, name: &str) -> Option<Ty> {
        if !BUILTIN_NAMES.contains(&name) {
            return None;
        }
        // Its operands are taken in order, as a function's arguments are.
        if expr.args.iter().any(|a| a.name.is_some()) {
            self.error(expr.span.start, &format!("'{name}' takes positional arguments"), None);
            self.infer_args_of_refused(expr);
            return Some(recovery());
        }
        let args = written_values(&expr.args);
        let at = expr.span.start;
        let builtin_call = type_key(at, "BuiltinCall");

        match name {
            "memzero" => {
                // memzero(dest: *[N]T) -> ()
                if args.len() != 1 {
                    self.error(at, &format!("memzero expects 1 argument (dest), got {}", args.len()), None);
                    return Some(void());
                }
                let dest = unwrap(&self.check_mem_op_ptr(&args[0], "memzero dest", false, true));
                // memzero has no length operand: the destination's type gives it.
                let zeroed = pointee_array(&dest);
                if let Some(zeroed) = &zeroed {
                    if zeroed.as_array().is_some_and(|a| a.sizes.is_some()) && byte_size(zeroed).is_none() {
                        self.error(args[0].span().start, &format!("memzero dest: {} has no size known at compile time", type_to_string(&dest)), None);
                    } else if let Some(row) = table_row(&dest) {
                        // A table holds pointers to its rows, not their cells (2.5): zeroing
                        // it would point every row at address 0.
                        let value = ungrouped(&args[0]);
                        let table = match &value {
                            Expr::Ident(value) => value.name.to_string(),
                            _ => "t".to_string(),
                        };
                        let at = args[0].span().start;
                        let advice = if at >= INSTANCE_STRIDE {
                            let row = row.as_pointer().map(|p| p.pointee.clone()).unwrap_or_else(|| zeroed.clone());
                            Some(vec![Note { offset: at, message: rows_advice(&row), path: None }])
                        } else {
                            None
                        };
                        let message = format!(
                            "memzero dest: {} is a table, its elements pointers to rows (reference 2.5): zero each row, {}",
                            type_to_string(&dest),
                            zero_rows(&dest, &table)
                        );
                        self.error(at, &message, advice);
                    }
                }
                self.types.insert(builtin_call, void());
                Some(void())
            }

            "memset" => {
                // memset(dest: *[N]T, value: u8, len: u32) -> ()
                if args.len() != 3 {
                    self.error(at, &format!("memset expects 3 arguments (dest, value, len), got {}", args.len()), None);
                    return Some(void());
                }

                self.check_mem_op_ptr(&args[0], "memset dest", false, true);
                self.check_expr(&args[1], &primitive(PrimitiveName::U8, None), Some("memset value"));
                self.check_expr(&args[2], &primitive(PrimitiveName::U32, None), Some("memset len"));
                self.check_mem_op_bounds(&args[0], &args[2], "memset");

                self.types.insert(builtin_call, void());
                Some(void())
            }

            "memcpy" => {
                // memcpy(dest: *[_]u8, src: *[_]u8, len: u32) -> ()
                if args.len() != 3 {
                    self.error(at, &format!("memcpy expects 3 arguments (dest, src, len), got {}", args.len()), None);
                    return Some(void());
                }

                self.check_mem_op_ptr(&args[0], "memcpy dest", false, true);
                self.check_mem_op_ptr(&args[1], "memcpy src", true, false);
                self.check_expr(&args[2], &primitive(PrimitiveName::U32, None), Some("memcpy len"));
                self.check_mem_op_bounds(&args[0], &args[2], "memcpy");
                self.check_mem_op_bounds(&args[1], &args[2], "memcpy");

                self.types.insert(builtin_call, void());
                Some(void())
            }

            // Float-only: sqrt, ceil, floor, trunc, nearest, copysign
            "sqrt" | "ceil" | "floor" | "trunc" | "nearest" | "copysign" => {
                let arity = if name == "copysign" { 2 } else { 1 };
                if args.len() != arity {
                    self.error(at, &format!("{name} expects {arity} argument{}, got {}", if arity == 1 { "" } else { "s" }, args.len()), None);
                    return Some(primitive(PrimitiveName::F64, None));
                }
                Some(self.builtin_operand_type(expr, name, &args, OperandKind::Float, None))
            }

            // Numeric binary: min, max (works for all numeric types)
            "min" | "max" => {
                if args.len() != 2 {
                    self.error(at, &format!("{name} expects 2 arguments, got {}", args.len()), None);
                    return Some(primitive(PrimitiveName::I32, None));
                }
                Some(self.builtin_operand_type(expr, name, &args, OperandKind::Numeric, None))
            }

            // Numeric unary: abs (works for floats and integers; an unsigned value is its own abs)
            "abs" => {
                if args.len() != 1 {
                    self.error(at, &format!("abs expects 1 argument, got {}", args.len()), None);
                    return Some(primitive(PrimitiveName::I32, None));
                }
                Some(self.builtin_operand_type(expr, name, &args, OperandKind::Numeric, None))
            }

            // Integer-only unary: clz, ctz, popcnt. The count fits a u8 whatever the
            // operand's width, so it widens to any integer type.
            "clz" | "ctz" | "popcnt" => {
                if args.len() != 1 {
                    self.error(at, &format!("{name} expects 1 argument, got {}", args.len()), None);
                    return Some(primitive(PrimitiveName::U8, None));
                }
                let operand_type = self.builtin_operand_type(expr, name, &args, OperandKind::Integer, None);
                // The count is of the operand's own bits, and wasm counts in 32 or 64.
                let width = int_bit_width(&operand_type);
                if width != Some(32) && width != Some(64) {
                    self.error(args[0].span().start, &format!("{name} requires i32, u32, i64 or u64, got {}", type_to_string(&operand_type)), None);
                }
                Some(primitive(PrimitiveName::U8, None))
            }

            // sizeof(T) - returns byte size of a type as comptime u32
            "sizeof" => {
                let zero = || comptime_int(BigInt::from(0), false);
                if args.len() != 1 {
                    self.error(at, &format!("sizeof expects 1 argument (a type), got {}", args.len()), None);
                    return Some(zero());
                }

                // The argument should be a type name (identifier)
                let arg = &args[0];
                let Expr::Ident(ident) = arg else {
                    self.error(arg.span().start, &format!("sizeof expects a type name, got {}", arg.kind()), None);
                    return Some(zero());
                };

                // Look up the type
                let ty = match self.module_scope.get(&ident.name).as_deref() {
                    Some(Symbol::Type { ty, .. }) => ty.get(),
                    _ => {
                        self.error(ident.span.start, &format!("sizeof: unknown type '{}'", ident.name), None);
                        return Some(zero());
                    }
                };

                // Compute byte size
                let Some(size) = byte_size(&ty) else {
                    self.error(ident.span.start, &format!("sizeof: cannot compute size of type '{}' (dynamically sized)", ident.name), None);
                    return Some(zero());
                };

                // Record as builtin call for codegen
                let size = BigInt::from(size as u64);
                self.types.insert(builtin_call, comptime_int(size.clone(), false));
                Some(comptime_int(size, false))
            }

            "mul_hi" => {
                if args.len() != 2 {
                    self.error(at, &format!("mul_hi expects 2 arguments, got {}", args.len()), None);
                    return Some(primitive(PrimitiveName::U64, None));
                }
                // The product is of two u64s, so that is the type the operands meet at.
                self.builtin_operand_type(expr, name, &args, OperandKind::Integer, Some(&primitive(PrimitiveName::U64, None)));
                Some(primitive(PrimitiveName::U64, None))
            }

            // Not a builtin
            _ => None,
        }
    }
}
