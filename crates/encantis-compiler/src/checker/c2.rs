//! checker.ts lines 3479–5675: `validate_data_literal_range` … `collect_defs_in`. See `checker/mod.rs` for the rules.

#![allow(dead_code, unused_variables, unused_imports, clippy::too_many_arguments)]

use std::rc::Rc;

use crate::hash::{IndexMap, IndexSet};
use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive, Zero};

use super::free::*;
use super::*;
use crate::ast::*;
use crate::ast_any::{AnyNode, ExprOrType};
use crate::types::*;
use crate::utils::bigint_to_number;

/// A name that is there and not empty: what `if (name)` asks of a string
fn truthy(name: &Option<Str>) -> Option<&Str> {
    name.as_ref().filter(|n| !n.is_empty())
}

/// What `if (text)` asks of a `string | null`
fn said(text: Option<String>) -> Option<String> {
    text.filter(|t| !t.is_empty())
}

/// JavaScript's `BigInt(n)` of a number: a whole one, or it throws
fn number_to_bigint(n: f64) -> BigInt {
    <BigInt as num_traits::FromPrimitive>::from_f64(n)
        .filter(|_| n.fract() == 0.0)
        .unwrap_or_else(|| panic!("The number {} cannot be converted to a BigInt because it is not an integer", js_number(n)))
}

/// `type.kind !== 'void' && !(type.kind === 'tuple' && type.fields.length === 0)`
fn has_value(ty: &Ty) -> bool {
    match &**ty {
        ResolvedType::Void => false,
        ResolvedType::Tuple(t) => !t.fields.is_empty(),
        _ => true,
    }
}

/// `unknownNames(expr)`
fn unknown_names_of(expr: &Expr) -> Vec<P<IdentExpr>> {
    let mut found = Vec::new();
    unknown_names(&AnyNode::from(expr), &mut found, None);
    found
}

/// `annotationsIn(expr)`
fn annotations_of(expr: &Expr) -> Vec<P<AnnotationExpr>> {
    let mut found = Vec::new();
    annotations_in(&AnyNode::from(expr), &mut found);
    found
}

// What seenInItsBlock gathers of a body: its blocks and the names read in it
struct BlocksAndReads {
    blocks: Vec<P<Block>>,
    reads: Vec<P<IdentExpr>>,
}

impl Visitor for BlocksAndReads {
    fn visit_block(&mut self, node: &P<Block>) -> bool {
        self.blocks.push(node.clone());
        true
    }
    fn visit_ident_expr(&mut self, node: &P<IdentExpr>) -> bool {
        self.reads.push(node.clone());
        true
    }
}

impl CheckContext {
    // Validate data literal byte values against a ranged element type
    // For string/hex literals in data contexts where the element has a max bound
    // checker.ts:3479
    pub(crate) fn validate_data_literal_range(&mut self, expr: &Expr, inner_type: &Ty) {
        // Unwrap array to get the element type (e.g., [16]u8#16 → u8#16)
        let mut elem_type = inner_type.clone();
        loop {
            let next = match &*elem_type {
                ResolvedType::Array(a) => a.element.clone(),
                _ => break,
            };
            elem_type = next;
        }
        let ResolvedType::Primitive(p) = &*elem_type else { return };
        let Some(max) = p.max else { return };
        if let Expr::Literal(lit) = expr {
            if let LiteralValue::String { bytes } = &lit.value {
                for (i, &byte) in bytes.iter().enumerate() {
                    if f64::from(byte) >= max {
                        let message = format!("byte {i} value 0x{byte:x} exceeds {} range", type_to_string(&elem_type));
                        self.error(expr.span().start, &message, None);
                        return;
                    }
                }
            }
        }
        if let Expr::Array(arr) = expr {
            for elem in &arr.elements {
                self.validate_data_literal_range(elem, inner_type);
            }
        }
    }

    // Check if an expression is a data literal (array, repeat, string, tuple)
    // checker.ts:3501
    pub(crate) fn is_data_literal_expr(&mut self, expr: &Expr) -> bool {
        match expr {
            Expr::Array(_) | Expr::Repeat(_) | Expr::Tuple(_) => true,
            Expr::Literal(lit) => matches!(lit.value, LiteralValue::String { .. }),
            _ => false,
        }
    }

    // Get the size of a literal expression (for inferring array/pointer sizes)
    // checker.ts:3509
    pub(crate) fn get_literal_size(&mut self, expr: &Expr) -> LiteralSize {
        match expr {
            Expr::Repeat(repeat) => {
                // [value; count] - get count from the literal
                if let Expr::Literal(count) = &repeat.count {
                    if let LiteralValue::Int { value, .. } = &count.value {
                        return LiteralSize::Fixed(bigint_to_number(value));
                    }
                }
            }
            // [a, b, c] - count elements
            Expr::Array(arr) => return LiteralSize::Fixed(arr.elements.len() as f64),
            Expr::Literal(lit) => {
                // String literal - length of bytes
                if let LiteralValue::String { bytes } = &lit.value {
                    return LiteralSize::Fixed(bytes.len() as f64);
                }
            }
            _ => {}
        }
        LiteralSize::Inferred
    }

    // Evaluate a compile-time constant expression. `typed` is for a global's
    // initializer, which has to start as the value its expression has at run
    // time: each value is held in the type the checker gave its expression, so
    // arithmetic wraps, divides and shifts as that type does (`7 / 2` is 3.5
    // as an f64), and a cast of a constant is a constant too.
    // checker.ts:3532
    pub(crate) fn eval_comptime_expr(&mut self, expr: &Expr, typed: bool) -> Option<ComptimeValue> {
        let value = self.comptime_value(expr, typed);
        let ty = if typed { self.expr_types.get(&expr.id()).cloned() } else { None };
        let (Some(found), Some(ty)) = (&value, &ty) else { return value };
        let held = constant_in(found, ty);
        // A quotient that doesn't fit is the least value by -1, which traps.
        let overflows = matches!((&held, found), (ComptimeValue::Int { value: h }, ComptimeValue::Int { value: v }) if h != v);
        if overflows && matches!(expr, Expr::Binary(b) if b.op == BinaryOp::Div) {
            None
        } else {
            Some(held)
        }
    }

    // The value a constant has in the type it has been given: the one the
    // program computes. The bare value of a bit pattern (~0 as a u32) is
    // negative, and would pass for small where a length or a bound is checked.
    // checker.ts:3545
    pub(crate) fn constant_in_type(&mut self, expr: &Expr) -> Option<ComptimeValue> {
        let value = self.eval_comptime_expr(expr, false);
        let ty = self.expr_types.get(&expr.id()).cloned();
        match (&value, &ty) {
            (Some(v @ ComptimeValue::Int { .. }), Some(ty)) => Some(constant_in(v, ty)),
            _ => value,
        }
    }

    // comptimeValue's `held`: an operand as its type holds it, once it has one
    fn held_operand(&self, operand: &Expr, value: &BigInt) -> BigInt {
        let constant = self.expr_types.get(&operand.id()).map(|ty| constant_in(&ComptimeValue::Int { value: value.clone() }, ty));
        match constant {
            Some(ComptimeValue::Int { value }) => value,
            _ => value.clone(),
        }
    }

    // checker.ts:3551
    pub(crate) fn comptime_value(&mut self, expr: &Expr, typed: bool) -> Option<ComptimeValue> {
        // Handle annotation expression (e.g., 42:u32). An integer it has been
        // checked as is the value that type holds: ~0:u8 is 255.
        if let Expr::Annotation(annotation) = expr {
            let value = self.eval_comptime_expr(&annotation.expr, typed);
            let ty = self.expr_types.get(&expr.id()).cloned();
            return match (&value, &ty) {
                (Some(v @ ComptimeValue::Int { .. }), Some(ty)) if !typed && is_integer(&unwrap(ty)) => Some(constant_in(v, ty)),
                _ => value,
            };
        }

        // Handle literal expression
        if let Expr::Literal(literal) = expr {
            match &literal.value {
                LiteralValue::Int { value, .. } => return Some(ComptimeValue::Int { value: value.clone() }),
                LiteralValue::Float { value, f32 } => return Some(ComptimeValue::Float { value: *value, f32: *f32 }),
                LiteralValue::Bool { value } => return Some(ComptimeValue::Bool { value: *value }),
                LiteralValue::String { .. } => {}
            }
        }

        // Handle group expression
        if let Some(grouped) = grouped_expr(expr) {
            return self.eval_comptime_expr(&grouped, typed);
        }

        if let Expr::Unary(unary) = expr {
            // Handle unary negation
            if unary.op == UnaryOp::Neg {
                let operand = self.eval_comptime_expr(&unary.operand, typed);
                // A float that holds an integer is negated as a float: -(0:f32) is -0
                let negated = self.expr_types.get(&expr.id()).cloned();
                match &operand {
                    Some(ComptimeValue::Int { value }) => {
                        if value.is_zero() && negated.as_ref().is_some_and(|n| n.kind() != "comptime_int" && is_float(&unwrap(n))) {
                            return Some(ComptimeValue::Float { value: -0.0, f32: None });
                        }
                        return Some(ComptimeValue::Int { value: -value });
                    }
                    Some(ComptimeValue::Float { value, f32 }) => return Some(ComptimeValue::Float { value: -*value, f32: f32.map(|f| -f) }),
                    _ => {}
                }
            }

            // Handle bitwise complement
            if unary.op == UnaryOp::BitNot {
                let operand = self.eval_comptime_expr(&unary.operand, typed);
                if let Some(ComptimeValue::Int { value }) = &operand {
                    // The bits of a typed constant are its type's: ~0:u8 is 255.
                    let inner = ungrouped(&unary.operand);
                    let ty = if !typed && matches!(inner, Expr::Annotation(_)) { self.expr_types.get(&inner.id()).cloned() } else { None };
                    let value = ComptimeValue::Int { value: !value };
                    return Some(match &ty {
                        Some(ty) if is_integer(&unwrap(ty)) => constant_in(&value, ty),
                        _ => value,
                    });
                }
            }
        }

        // Handle binary operations on comptime values
        if let Expr::Binary(binary) = expr {
            let left = self.eval_comptime_expr(&binary.left, typed);
            let right = self.eval_comptime_expr(&binary.right, typed);
            // Two integers divided as floats, where the quotient is a float
            // (1:f32 / 0, 7 / 2 as an f64): infinity or NaN by zero, as when it
            // runs (3.1).
            let quotient = self.expr_types.get(&expr.id()).cloned();
            let float_quotient = binary.op == BinaryOp::Div && quotient.as_ref().is_some_and(|q| q.kind() != "comptime_float" && is_float(&unwrap(q)));
            if let (Some(ComptimeValue::Int { value: l }), Some(ComptimeValue::Int { value: r }), false) = (&left, &right, float_quotient) {
                // A sum or a product comes out the same whether its operands have
                // wrapped or not; a quotient, a remainder or a right shift doesn't.
                // They take each operand as its type holds it, once it has one:
                // (0 - 1) / 4 as a u32 divides 4294967295, as the program will.
                let divisor = self.held_operand(&binary.right, r);
                let int = |value: BigInt| Some(ComptimeValue::Int { value });
                match binary.op {
                    BinaryOp::Add => return int(l + r),
                    BinaryOp::Sub => return int(l - r),
                    BinaryOp::Mul => return int(l * r),
                    // A bigint's `/` truncates and its `%` takes the dividend's sign, as num-bigint's do
                    BinaryOp::Div => return if !divisor.is_zero() { int(self.held_operand(&binary.left, l) / divisor) } else { None },
                    BinaryOp::Rem => return if !divisor.is_zero() { int(self.held_operand(&binary.left, l) % divisor) } else { None },
                    BinaryOp::And => return int(l & r),
                    BinaryOp::Or => return int(l | r),
                    BinaryOp::Xor => return int(l ^ r),
                    // A wider shift than any integer type isn't a value worth computing.
                    // Once the shift has a type, the count is the one its instruction
                    // takes: only the low bits (4.2), so `x >> 32` as a u32 is `x >> 0`.
                    // What is proved from the value (a range, an index in bounds) has
                    // to hold for the value the program computes.
                    BinaryOp::Shl | BinaryOp::Shr => {
                        let width = shift_width(quotient.as_ref()).filter(|w| *w != 0);
                        let count = match width {
                            Some(width) => r & BigInt::from(width - 1),
                            None => r.clone(),
                        };
                        if count.is_negative() || count > BigInt::from(512) {
                            return None;
                        }
                        let count = count.to_usize().unwrap_or(0);
                        // A bigint's `>>` floors, as num-bigint's does
                        return int(if binary.op == BinaryOp::Shl { l << count } else { self.held_operand(&binary.left, l) >> count });
                    }
                    _ => {}
                }
            }
            let number = |v: &Option<ComptimeValue>| match v {
                Some(ComptimeValue::Int { value }) => Some(bigint_to_number(value)),
                Some(ComptimeValue::Float { value, .. }) => Some(*value),
                _ => None,
            };
            let is_float_value = |v: &Option<ComptimeValue>| matches!(v, Some(ComptimeValue::Float { .. }));
            if let (Some(l), Some(r)) = (number(&left), number(&right)) {
                if is_float_value(&left) || is_float_value(&right) || float_quotient {
                    let float = |value: f64| Some(ComptimeValue::Float { value, f32: None });
                    match binary.op {
                        BinaryOp::Add => return float(l + r),
                        BinaryOp::Sub => return float(l - r),
                        BinaryOp::Mul => return float(l * r),
                        BinaryOp::Div => return float(l / r),
                        _ => {}
                    }
                }
            }
        }

        // Handle identifier references to other defs, unless the name is read
        // as a parameter or a binding that has the def's name
        if let Expr::Ident(ident) = expr {
            let sym = self.read_as.get(&ident.id).cloned().or_else(|| self.lookup(&ident.name));
            if let Some(Symbol::Def { value, .. }) = sym.as_deref() {
                return Some(value.clone());
            }
            // A variant of an enum left out, taken for a number to see whether
            // what is around it is a constant (constantBesidesLeftOut)
            if let Some(stand) = self.left_out_value.clone() {
                if self.is_left_out(&ident.name) {
                    return Some(ComptimeValue::Int { value: stand });
                }
            }
        }

        // Handle member access: .len and .wid on pointer-to-array types
        if let Expr::Member(member) = expr {
            if let MemberAccess::Field { name } = &member.member {
                let obj_type = self.expr_types.get(&member.object.id()).cloned().or_else(|| match &member.object {
                    Expr::Ident(object) => type_of_symbol(self.lookup(&object.name).as_ref()),
                    _ => None,
                });
                if let Some(obj_type) = obj_type {
                    let own = unwrap(&obj_type);
                    let arr_type = pointee_array(&own).or_else(|| own.as_array().map(|_| own.clone()));
                    if let Some(arr) = arr_type.as_deref().and_then(ResolvedType::as_array) {
                        if arr.sizes.is_some() {
                            if &**name == "len" {
                                if let Some(length) = arr.value_length() {
                                    return Some(ComptimeValue::Int { value: number_to_bigint(length) });
                                }
                            }
                            if &**name == "wid" {
                                let elem_size = byte_size(&table_row(&obj_type).unwrap_or_else(|| arr.element.clone()));
                                if let Some(elem_size) = elem_size {
                                    return Some(ComptimeValue::Int { value: number_to_bigint(elem_size) });
                                }
                            }
                        }
                    }
                }
            }
        }

        // Handle sizeof expression
        if let Expr::Sizeof(sizeof) = expr {
            let resolved_type = self.resolve_type(&sizeof.ty);
            if let Some(size) = byte_size(&resolved_type) {
                return Some(ComptimeValue::Int { value: number_to_bigint(size) });
            }
        }

        // A cast (`x as T`, `T(x)`): the operand's value, converted as the cast
        // converts it at run time.
        let castee = if typed { cast_operand(expr) } else { None };
        if let Some(castee) = castee {
            let value = self.eval_comptime_expr(&castee, true);
            let to = self.expr_types.get(&expr.id()).cloned();
            return match (value, to) {
                (Some(value), Some(to)) => cast_constant(&value, &to),
                _ => None,
            };
        }

        None
    }

    // checker.ts:3718
    pub(crate) fn collect_global(&mut self, decl: &P<GlobalDecl>) {
        let Some(name) = self.pattern_ident(&decl.pattern).filter(|n| !n.is_empty()) else {
            self.error(decl.pattern.span().start, "global destructuring is not supported yet", None);
            return;
        };
        if self.taken_by_generic(&name, decl.span.start) {
            return;
        }
        if self.taken_by_another(&name, decl.span.start, NameKind::Value, false, false) {
            return;
        }

        let mut ty: Ty;
        if let Some(written) = &decl.ty {
            ty = self.resolve_type(written);
            if let Some(value) = &decl.value {
                // As in checkLetStmt: check the value against the annotation, and take
                // the checked type only when it fills in an inferred size. Otherwise the
                // annotation stands, so `global p: [*]mut i32 = 0` is a pointer, not
                // the literal's i32.
                let resolved = self.check_expr(value, &ty, None);
                if self.has_inferred_size(&ty) && self.has_concrete_size(&resolved) {
                    ty = resolved;
                }
            }
        } else if let Some(value) = &decl.value {
            // As in checkLetStmt: a constant takes its default type, down to its
            // literals, so `global g = 2147483648` is an i64 that can be assigned;
            // a literal that holds slices holds each as a slice of its length.
            let value_type = self.infer_expr(value);
            ty = self.concretize(&value_type);
            self.settle_literal(value, &ty);
            self.type_default(value, &ty, &value_type);
        } else {
            self.error(decl.span.start, "global needs type annotation or initializer", None);
            ty = primitive(PrimitiveName::I32, None);
        }

        // A global's value is a constant, and no constant is a plain host
        // reference: a global that holds one is imported from the host.
        let missing = if decl.ty.is_some() && decl.value.is_none() { said(no_default(&ty)) } else { None };
        if let Some(missing) = missing {
            let message = format!("global '{name}' needs a value: {missing}, {}", no_constant(&ty));
            self.error(decl.span.start, &message, None);
        }
        if let Some(value) = &decl.value {
            if !self.is_constant_initializer(value) {
                let why = if said(no_default(&ty)).is_some() { format!(", {}", no_constant(&ty)) } else { String::new() };
                self.error(value.span().start, &format!("global initializer must be a compile-time constant{why}"), None);
            }
        }
        let written = decl.ty.clone();
        let held = ty.clone();
        let at = written.as_ref().map_or(decl.pattern.span().start, |w| w.span().start);
        ty = self.held_by_value(&ty, at, |_| match &written {
            Some(written) => type_text(written),
            None => type_to_string(&held),
        });
        self.module_scope.set(&name, Symbol::new_global(ty.clone(), false));
        self.types.insert(type_key(decl.pattern.span().start, decl.pattern.kind()), ty);
        self.record_definition(&name, decl.pattern.span().start, None);
    }

    // Whether an expression is a refused value, which a declaration that
    // wants a constant says nothing more of: one inferred to have its error
    // already (a type's name where a value is wanted, 'Point' is a type or
    // 'u32' is a type; a refused operator, -true; a use of a def of one), or a
    // type's name not inferred yet.
    // checker.ts:3773
    pub(crate) fn refused_value(&mut self, expr: &Expr) -> bool {
        let mut e = ungrouped(expr);
        loop {
            let next = match &e {
                Expr::Annotation(annotation) => ungrouped(&annotation.expr),
                _ => break,
            };
            e = next;
        }
        // A value read when the program runs (a global, a parameter, a
        // variable) is no constant whatever its type: that is its own error.
        if (self.expr_types.get(&e.id()).is_some_and(is_recovery) && !self.reads_run_time(&e)) || self.refused_def_use(&ExprOrType::Expr(e.clone())) {
            return true;
        }
        let Expr::Ident(ident) = &e else { return false };
        if self.variants.contains_key(&ident.id) {
            return false;
        }
        match self.lookup(&ident.name) {
            Some(sym) => matches!(&*sym, Symbol::Type { .. } | Symbol::TypeFunc(_)),
            None => is_primitive_name(&ident.name),
        }
    }

    // Whether an expression is no constant whatever its type: it reads a value
    // known only when the program runs (a global, a parameter or a variable,
    // whether or not its type resolved), or holds an if or a match, which are
    // never constants (3.1). The .len or .wid of one that is no slice reads
    // nothing of it: an array's length is known when it is compiled (`p.len`
    // for p: *[N]T, 1.5), and where the array's type did not resolve, that
    // length is refused with it.
    // checker.ts:3791
    pub(crate) fn reads_run_time(&mut self, expr: &Expr) -> bool {
        let node = AnyNode::from(expr);
        if holds_node(&node, &mut |node| matches!(node.kind(), "IfExpr" | "MatchExpr")) {
            return true;
        }
        let mut names = Vec::new();
        {
            let expr_types = &self.expr_types;
            let mut length_only = |node: &AnyNode| {
                let AnyNode::MemberExpr(member) = node else { return false };
                match &member.member {
                    MemberAccess::Field { name } if &**name == "len" || &**name == "wid" => {}
                    _ => return false,
                }
                match expr_types.get(&member.object.id()) {
                    Some(object) => unwrap(object).kind() != "slice",
                    None => true,
                }
            };
            unknown_names(&node, &mut names, Some(&mut length_only));
        }
        names.iter().any(|name| self.lookup(&name.name).is_some_and(|sym| matches!(&*sym, Symbol::Global { .. } | Symbol::Local { .. } | Symbol::Param { .. })))
    }

    // Whether an expression names a variant of an enum left out (declared
    // second under a name another declaration has) that names nothing else:
    // a refused value, the clash its one error (2.9), also where a constant is
    // wanted (an array length, a comptime argument).
    // checker.ts:3810
    pub(crate) fn names_left_out(&mut self, expr: &ExprOrType) -> bool {
        let names: Vec<Str> = match expr {
            ExprOrType::Type(Type::Ref(named)) => vec![named.name.clone()],
            _ => {
                let mut found = Vec::new();
                unknown_names(&AnyNode::from(expr), &mut found, None);
                found.iter().map(|n| n.name.clone()).collect()
            }
        };
        names.iter().any(|name| self.is_left_out(name))
    }

    // Whether a name is a variant of an enum left out, and names nothing else
    // checker.ts:3816
    pub(crate) fn is_left_out(&mut self, name: &str) -> bool {
        self.left_out_variants.contains(name) && self.lookup(name).is_none()
    }

    // Whether an expression that names a variant of an enum left out is a
    // constant whatever number the variant stands for: then the variant is its
    // one error; otherwise what else is wrong with it is said as it would be
    // (`B + nofunc()`, `B + x` for a parameter x).
    // checker.ts:3824
    pub(crate) fn constant_besides_left_out(&mut self, expr: &Expr) -> bool {
        let outer = self.left_out_value.take();
        let mut constant = false;
        for stand in [1, 2] {
            self.left_out_value = Some(BigInt::from(stand));
            if self.eval_comptime_expr(expr, false).is_some() {
                constant = true;
                break;
            }
        }
        self.left_out_value = outer;
        constant
    }

    // What else is wrong with a value that names a variant of an enum left
    // out, worked out as it is for a constant in its place: its inference says
    // the errors of the rest (`B + true`, as `1 + true`), and dividesByZero sees
    // `B / 0`. The variant itself keeps the refused type.
    // checker.ts:3845
    pub(crate) fn besides_left_out<T>(&mut self, expr: &Expr, work: impl FnOnce(&mut Self) -> T) -> T {
        if !self.names_left_out(&ExprOrType::Expr(expr.clone())) {
            return work(self);
        }
        let outer = self.left_out_value.replace(BigInt::from(1));
        let result = work(self);
        self.left_out_value = outer;
        for name in unknown_names_of(expr) {
            if self.is_left_out(&name.name) && self.expr_types.contains_key(&name.id) {
                self.expr_types.insert(name.id, recovery());
            }
        }
        result
    }

    // Whether an expression is the value of a refused def, put in by the
    // parser where the def's name is written: a refused value, its error said
    // at the def (`def unit: u32 = Point`), and nothing said where it is used.
    // checker.ts:3860
    pub(crate) fn refused_def_use(&mut self, expr: &ExprOrType) -> bool {
        let span = expr.span();
        let at = span.start % INSTANCE_STRIDE;
        match self.def_use_at.get(&at) {
            Some(decl) => self.refused_defs.get(decl) == Some(&(span.end - span.start)),
            None => false,
        }
    }

    // A wasm global starts as a constant, so its initializer has to be one: a
    // number or bool the compiler can work out, the address of data or of a
    // function, or a tuple, struct or array of those, which is one wasm global
    // for each. Each value goes to codegen, which emits it where the
    // expression as written would need an instruction (1 + 1, a literal that
    // widens, a cast that narrows).
    // checker.ts:3872
    pub(crate) fn is_constant_initializer(&mut self, expr: &Expr) -> bool {
        // Parentheses are their value, which widens either inside them
        // (`(sizeof(u32))` for a u64) or as a whole (`(sizeof(u32) + 1)`): it is
        // recorded on both, and codegen takes the first that is constants.
        let inner = grouped_expr(expr);
        if let Some(inner) = &inner {
            if !self.is_constant_initializer(inner) {
                return false;
            }
        }
        // A refused value has its error
        if inner.is_none() && self.refused_value(expr) {
            return true;
        }
        if let Some(value) = self.eval_comptime_expr(expr, true) {
            self.constants.insert(expr.id(), value);
            return true;
        }
        if inner.is_some() {
            return true;
        }
        // An address cast to another pointer type or to a 32-bit integer is the
        // same i32, so the same constant.
        if let Some(castee) = cast_operand(expr) {
            return holds_address(self.expr_types.get(&expr.id())) && holds_address(self.expr_types.get(&castee.id())) && self.is_constant_initializer(&castee);
        }
        match expr {
            Expr::Annotation(e) => self.is_constant_initializer(&e.expr),
            Expr::Group(e) => self.is_constant_initializer(&e.expr),
            Expr::Tuple(e) => e.elements.iter().all(|el| el.value.as_ref().is_some_and(|v| self.is_constant_initializer(v))),
            Expr::Call(call) => {
                // A variant's constructor of constants: each of its values, as codegen
                // puts each in its slot (a payload of one value is no value of its own)
                if let Some(payload) = self.payloads.get(&call.id).cloned() {
                    return payload.elements.iter().all(|el| el.value.as_ref().is_some_and(|v| self.is_constant_initializer(v)));
                }
                // A struct constructor of constants.
                if let Some(LoweredCall::Tuple(built)) = self.calls.get(&call.id).cloned() {
                    return self.is_constant_initializer(&Expr::Tuple(built));
                }
                matches!(&call.callee, Expr::Ident(callee) if self.lookup(&callee.name).is_some_and(|sym| matches!(&*sym, Symbol::Type { .. })))
                    && call.args.iter().all(|a| a.value.as_ref().is_some_and(|v| self.is_constant_initializer(v)))
            }
            // A function's index, or a unit variant
            Expr::Ident(ident) => self.lookup(&ident.name).is_some_and(|sym| matches!(&*sym, Symbol::Func(_))) || self.variants.contains_key(&ident.id),
            // An array behind a pointer or a slice lives in the data section,
            // like a string. One held in registers is its elements.
            Expr::Array(arr) => arr.data_id.get().is_some() || arr.elements.iter().all(|e| self.is_constant_initializer(e)),
            Expr::Repeat(repeat) => repeat.data_id.get().is_some() || self.is_constant_initializer(&repeat.value),
            // A string lives in the data section.
            _ => self.is_data_literal_expr(expr),
        }
    }

    // === Second Pass: Check Declarations ===

    // checker.ts:3927
    pub(crate) fn check_declaration(&mut self, decl: &Declaration) {
        match decl {
            Declaration::Export(decl) => {
                if let ExportItem::Func(item) = &decl.item {
                    if is_generic_decl(item) {
                        self.skip_generic_body(item);
                        return;
                    }
                    self.warn_many_pointer_params(item);
                    self.check_func_body(item, None, None);
                }
            }
            Declaration::Func(decl) => {
                if is_generic_decl(decl) {
                    self.skip_generic_body(decl);
                } else {
                    self.check_func_body(decl, None, None);
                }
            }
            Declaration::Test(decl) => {
                if self.options.include_tests != Some(false) {
                    self.check_test_decl(decl, None);
                }
            }
            _ => {}
        }
    }

    // checker.ts:3951
    pub(crate) fn check_test_decl(&mut self, decl: &P<TestDecl>, group: Option<&TestGroup>) {
        // A test nested in a group sees what the group declares, and not its
        // variables: the group's statements are never run (12.3, N36).
        let around: Scope = match group {
            Some(group) => {
                let around = ScopeData::new_cut(group.scope.parent.as_ref(), ScopeCut { group: group.name.clone(), names: group.vars.clone() });
                for (name, sym) in group.scope.entries() {
                    if !group.vars.contains(&name) {
                        around.set(&name, sym);
                    }
                }
                around
            }
            None => self.current_scope.clone(),
        };
        let test_scope = ScopeData::new(Some(&around));
        let prev_scope = std::mem::replace(&mut self.current_scope, test_scope.clone());
        let prev_variables = self.variables.replace(IndexMap::default());
        // The test's function is named in the output by its place among the
        // module's tests, __test<n>, and what it declares under that name
        // (testIds, emitTestDecl)
        let id: Str = self.test_id_of.get(decl).cloned().unwrap_or_else(|| Str::from("__test"));
        let is_group = decl.children.iter().any(|item| matches!(item, TestItem::Test(_)));
        // Messages, hover and an instance's label name what it declares under
        // the test as the test runner names it, its groups' names and its own,
        // written as a string is: test "t".helper, test "g > t".helper, and
        // `test` alone for one without a name (12.5), not by __test<n>. An
        // empty name is a name, written `test ""` (refused, 12.6).
        let names: Vec<&str> = self.open_tests.iter().chain(std::iter::once(decl)).filter_map(|t| t.name.as_deref()).collect();
        let shown = if names.is_empty() { "test".to_string() } else { format!("test {}", spell_string(&names.join(" > "))) };
        let frame = FrameInit {
            kind: FrameKind::Test,
            shown: Str::from(shown.as_str()),
            path: id.clone(),
            shown_path: Str::from(shown.as_str()),
            owner: FrameOwner::Test(decl.clone()),
            signature: None,
            body: FrameBody::Items(Rc::from(decl.children.clone())),
            nested: None,
            instance: None,
            in_test: Some(true),
        };
        self.open_tests.push(decl.clone());
        self.in_frame(frame, false, |c| c.check_test_items(decl, &test_scope, &id, &shown, is_group));
        self.open_tests.pop();
        self.current_scope = prev_scope;
        self.settle_literals();
        // A test of statements is a function of its own (nested tests and the
        // functions it declares are theirs).
        let stmts: Vec<Statement> = decl
            .children
            .iter()
            .filter_map(|item| match item {
                TestItem::Stmt(stmt) if STATEMENT_KINDS.contains(&stmt.kind()) => Some(stmt.clone()),
                _ => None,
            })
            .collect();
        self.seen_in_its_block(BodyOrStmts::Stmts(&stmts));
        self.check_size(&format!("test \"{}\"", decl.name.as_deref().unwrap_or("")), decl.span, StmtsOrExpr::Stmts(&stmts));
        self.variables = prev_variables;
    }

    // checkTestItems' `once`: a test gives a name to one function or import
    fn test_name_once(&mut self, named: &mut IndexSet<Str>, name: Option<&str>, offset: Offset, from: usize) {
        let Some(name) = name else { return };
        if self.errors.get(from..).unwrap_or(&[]).iter().any(|e| e.offset == offset) {
            return;
        }
        if named.contains(name) {
            self.error(offset, &format!("'{name}' is already declared in this test"), None);
        }
        named.insert(Str::from(name));
    }

    // checker.ts:3994
    pub(crate) fn check_test_items(&mut self, decl: &P<TestDecl>, test_scope: &Scope, id: &str, shown: &str, is_group: bool) {
        // A test gives a name to one function or import: the test build names
        // each under the test (reference 12.6), and two would be one name. One
        // the module's names refused already (takenByAnother) takes none.
        let mut named: IndexSet<Str> = IndexSet::default();
        // What took each of those names first, where it is an import: what a
        // refused second import of the name is told (below)
        let mut first_imported: IndexMap<Str, Sym> = IndexMap::default();
        for item in &decl.children {
            match item {
                TestItem::Test(item) => {
                    let name = Str::from(self.group_shown(decl));
                    // The variables of a group, which its nested tests cannot use
                    let mut vars: IndexSet<Str> = IndexSet::default();
                    for (name, sym) in test_scope.entries() {
                        if self.var_info.contains_key(&sym) {
                            vars.insert(name);
                        }
                    }
                    self.check_test_decl(item, Some(&TestGroup { name, scope: test_scope.clone(), vars }));
                }
                TestItem::Import(item) => {
                    let from = self.errors.len();
                    let known: IndexMap<Str, Sym> = self.module_scope.symbols.borrow().clone();
                    let known_at = self.symbol_def_offsets.clone();
                    self.collect_import(item, true);
                    for (name, sym) in self.module_scope.entries() {
                        if !known.contains_key(&name) {
                            self.test_only.insert(name.clone());
                        }
                        if known.get(&name).is_some_and(|k| Rc::ptr_eq(k, &sym)) {
                            continue;
                        }
                        self.declared_by_test(&sym, &name, decl, known.get(&name), known_at.get(&name).copied());
                        // A function imported from the host is named under the test as
                        // one the test declares is: what an instance given it calls
                        // (N37), which the test build maps to the import (programToWat).
                        // One from another module is that module's (testOrigins).
                        if matches!(&*sym, Symbol::Func(f) if f.host) {
                            self.test_func_names.insert(&sym, TestFuncName { name: Str::from(format!("{id}.{name}")), shown: Str::from(format!("{shown}.{name}")) });
                        }
                    }
                    for imported in &item.items {
                        let name: Str = match &imported.item {
                            ImportItemKind::Func(func) => func.ident.clone().unwrap_or_else(|| imported.name.clone()),
                            ImportItemKind::Global(global) => global.ident.clone(),
                            ImportItemKind::TypeFunc(_) => continue,
                        };
                        let refusals = self.errors.len();
                        let first_of_name = !named.contains(&name);
                        self.test_name_once(&mut named, Some(&name), imported.span.start, from);
                        // What this item declared, which a later item of the group can
                        // have replaced in module scope since: known by where it is
                        let own: Option<Sym> = match &imported.item {
                            ImportItemKind::Func(func) => self.func_syms.get_id(func.id).cloned(),
                            ImportItemKind::Global(global) => self.imported_global_at.get(&global.id).cloned(),
                            ImportItemKind::TypeFunc(_) => None,
                        };
                        if let Some(own) = &own {
                            if !self.declared_at.contains_key(own) {
                                self.declared_at.insert(own, imported.item.span().start);
                            }
                            if first_of_name && named.contains(&name) {
                                first_imported.insert(name.clone(), own.clone());
                            }
                        }
                        let key: Str = match &imported.item {
                            ImportItemKind::Func(_) => Str::from(callable_name(imported)),
                            _ => name.clone(),
                        };
                        // One a later item replaced is the test's all the same: outside
                        // the test it is what the name was before the import (seenAs)
                        if let Some(own) = &own {
                            if !self.declared_in_test.contains_key(own) {
                                self.declared_in_test.insert(own, decl.clone());
                                self.replaced_by_test.insert(own, known.get(&key).cloned());
                            }
                        }
                        // Refused as a second of the test's names, it is the name all
                        // the same, as a function is (below): the first of the test's,
                        // an earlier item of this import's or a declaration above it
                        let first = first_imported.get(&name).cloned().or_else(|| known.get(&key).cloned());
                        let after = own.clone().or_else(|| self.module_scope.get(&key));
                        if self.errors.len() > refusals {
                            if let (Some(first), Some(after)) = (&first, &after) {
                                if !Rc::ptr_eq(after, first) {
                                    self.clashed(after, Some(first), true);
                                }
                            }
                        }
                    }
                }
                TestItem::Stmt(Statement::Func(item)) => self.check_test_func(decl, item, id, shown, is_group, &mut named),
                TestItem::Stmt(Statement::TypeFunc(item)) => {
                    // The signatures of the module are resolved before any test is
                    // come to, and a type they could not name would be no type of theirs.
                    self.error(item.span.start, "a generic type is declared at module level, not inside a test", None);
                    // Known by name all the same, so that its uses say nothing more.
                    if !self.module_scope.has(&item.ident) {
                        let stub: Sym = Rc::new(Symbol::TypeFunc(TypeFuncSym::new(item.clone(), self.id, false)));
                        self.module_scope.set(&item.ident, stub.clone());
                        self.declared_in_test.insert(&stub, decl.clone());
                    }
                }
                TestItem::Data(item) => self.collect_data(item),
                TestItem::Def(item) => self.collect_def(item),
                TestItem::Stmt(item) => self.check_stmt(item, false),
            }
        }
    }

    // checkTestItems, for a function a test declares (case 'FuncDecl')
    fn check_test_func(&mut self, decl: &P<TestDecl>, item: &P<FuncDecl>, id: &str, shown: &str, is_group: bool, named: &mut IndexSet<Str>) {
        // A function declared in a test is registered in module scope, so
        // two tests declaring one generic would be two functions of one name.
        if is_generic_decl(item) {
            self.error(item.span.start, "a generic function is declared at module level, not inside a test", None);
            // Known by name all the same, so that its calls say nothing more.
            if let Some(ident) = truthy(&item.ident) {
                if !self.module_scope.has(ident) {
                    let stub: Sym = Rc::new(Symbol::Generic(GenericSym::new(item.clone(), self.id, false)));
                    self.module_scope.set(ident, stub.clone());
                    self.declared_in_test.insert(&stub, decl.clone());
                }
            }
            return;
        }
        let ident = truthy(&item.ident);
        // What it is is decided where it is declared, from what it
        // captures (N36): one that uses the test's variables is a nested
        // function of the test's function, in a test that holds no tests;
        // at the top of a group it cannot use them, since the group's
        // statements never run; one that captures nothing is a function of
        // the test, as it always was (12.4).
        if let Some(ident) = ident {
            let sets = self.capture_sets(item);
            if !sets.captures.is_empty() && !is_group {
                let frame = self.frame().expect("a test's function is checked in the test's frame");
                let from = self.errors.len();
                let nested = self.declare_nested(item, true, Some(sets));
                let names = self.own_names(&frame);
                let own = names.get(ident).cloned().unwrap_or_default();
                if !own.iter().any(|e| e.func.as_ref().is_some_and(|f| Rc::ptr_eq(f, item))) {
                    // this.ownNames(frame).set(..): the frame's names, made by then
                    let mut names = (*names).clone();
                    let mut own = own;
                    own.push(OwnName { at: nested.name_at, func: Some(item.clone()), block: decl.span });
                    names.insert(ident.clone(), own);
                    *frame.own_names.borrow_mut() = Some(Rc::new(names));
                }
                // It is one of the test's names all the same, $__test<n>.<name>
                // in the output as a function of the test is, unless its name
                // was refused, which leaves the name with what had it (N7).
                let already = format!("'{ident}' is already declared");
                let refused = self.errors.get(from..).unwrap_or(&[]).iter().any(|e| e.offset == nested.name_at && e.message.starts_with(&already));
                if !refused {
                    self.test_name_once(named, Some(ident), item.span.start, from);
                }
                self.check_func_body(item, Some(&nested), None);
                return;
            }
            if !sets.captures.is_empty() {
                for v in &sets.captures {
                    for at in sets.named.get(&v.id).cloned().unwrap_or_default() {
                        let group = self.group_shown(decl);
                        let message = format!(
                            "'{}' is a variable of {group}, whose statements are never run (12.3): a function declared at its top cannot use it",
                            v.name
                        );
                        self.error(at, &message, None);
                    }
                }
            }
        }
        if let Some(ident) = ident {
            if !self.module_scope.has(ident) {
                self.test_only.insert(ident.clone());
            }
        }
        {
            let from = self.errors.len();
            let before = ident.and_then(|ident| self.module_scope.get(ident));
            let before_at = ident.and_then(|ident| self.symbol_def_offsets.get(ident).copied());
            self.collect_func(item, true);
            let after = ident.and_then(|ident| self.module_scope.get(ident));
            let replaced = match (&after, &before) {
                (Some(after), Some(before)) => !Rc::ptr_eq(after, before),
                (Some(_), None) => true,
                (None, _) => false,
            };
            // Not one that was refused the name: what had it keeps it.
            if let (Some(ident), Some(after), true) = (ident, &after, replaced) {
                self.declared_by_test(after, ident, decl, before.as_ref(), before_at);
                if matches!(&**after, Symbol::Func(_)) {
                    self.test_declared.insert(after);
                    self.test_func_names.insert(after, TestFuncName { name: Str::from(format!("{id}.{ident}")), shown: Str::from(format!("{shown}.{ident}")) });
                }
            }
            let twice = ident.is_some_and(|ident| named.contains(ident));
            self.test_name_once(named, item.ident.as_deref(), item.span.start, from);
            // Refused as a second of the test's names, it is the name all
            // the same, so that its calls say nothing more, and a later
            // clash with the name is told the first (see firstOf)
            if twice && replaced {
                if let (Some(before), Some(after)) = (&before, &after) {
                    self.clashed(after, Some(before), true);
                }
            }
        }
        let path = format!("{id}.{}", item.ident.as_deref().unwrap_or("anon"));
        self.check_func_body(item, None, Some(&path));
    }

    // A group as messages name it, being checked (the last of openTests): by
    // its groups' names and its own, as the test runner names a test and
    // written as a string is, `the group "shapes > rectangles"`, or as a group
    // without a name, in the groups around it
    // checker.ts:4155
    pub(crate) fn group_shown(&mut self, decl: &P<TestDecl>) -> String {
        let names: Vec<&str> = self.open_tests.iter().filter_map(|t| t.name.as_deref()).collect();
        if decl.name.is_some() {
            return format!("the group {}", spell_string(&names.join(" > ")));
        }
        if names.is_empty() {
            "a group without a name".to_string()
        } else {
            format!("a group without a name in {}", spell_string(&names.join(" > ")))
        }
    }

    // A symbol a test put in module scope under `name`, in place of `before`
    // (see seenAs), declared at `before`'s place before. Where each of the two
    // is declared is kept: a later clash with the name, where it is seen and
    // no longer in module scope, is told that place.
    // checker.ts:4165
    pub(crate) fn declared_by_test(&mut self, sym: &Sym, name: &str, test: &P<TestDecl>, before: Option<&Sym>, before_at: Option<Offset>) {
        self.declared_in_test.insert(sym, test.clone());
        self.replaced_by_test.insert(sym, before.cloned());
        if let Some(at) = self.symbol_def_offsets.get(name).copied() {
            if !self.declared_at.contains_key(sym) {
                self.declared_at.insert(sym, at);
            }
        }
        if let (Some(before), Some(before_at)) = (before, before_at) {
            if !self.declared_at.contains_key(before) {
                self.declared_at.insert(before, before_at);
            }
            if matches!(&**before, Symbol::Func(_)) && !self.taken_over.contains_key(&before_at) {
                self.taken_over.insert(before_at, before.clone());
            }
        }
    }

    // A many-pointer is refused where it's written through; memcpy may read from one.
    // checker.ts:4175
    pub(crate) fn check_mem_op_ptr(&mut self, expr: &Expr, context: &str, allow_many_pointer: bool, written: bool) -> Ty {
        let ty = self.infer_expr(expr);
        // A refused value has its error, and so has a pointer to a type that
        // did not resolve, which may or may not be an array. A pointer to an
        // array of one, or a slice of one, is still checked as a pointer: its
        // bounds and whether it is mutable do not depend on what it holds.
        if is_recovery(&ty) || points_to_refused(&ty) {
            return ty;
        }
        let u = unwrap(&ty);
        if let Some(arr) = pointee_array(&u) {
            if arr.as_array().is_some_and(|a| a.sizes.is_none()) && !allow_many_pointer {
                self.error(expr.span().start, &format!("{context}: many-pointer has no bounds — use a sized pointer for safe memory operations"), None);
            }
            // The destination is written, as through an index: it has to be *mut.
            if written && !u.as_pointer().is_some_and(|p| p.mutable) {
                let message = format!("{context}: cannot write through const pointer {} — use *mut for mutable access", type_to_string(&ty));
                self.error(expr.span().start, &message, None);
            }
            // A string literal gets its bytes in the data section when it's checked
            // against the type it's used at, as the argument of a function is. So
            // does one in an arm of an `if` or a `match`. Parentheses around the
            // operand change nothing.
            let value = ungrouped(expr);
            if matches!(value, Expr::Literal(_) | Expr::If(_) | Expr::Match(_)) {
                self.check_expr(&value, &ty, None);
            }
            return ty;
        }
        let message = format!("{context}: expected *[N]T, got {}", type_to_string(&ty));
        self.error(expr.span().start, &message, None);
        ty
    }

    // checker.ts:4204
    pub(crate) fn check_mem_op_bounds(&mut self, ptr_expr: &Expr, len_expr: &Expr, op: &str) {
        // Find buffer size from the dest pointer type
        let mut src_expr = ptr_expr.clone();
        if let Expr::Cast(cast) = &src_expr {
            let inner = cast.expr.clone();
            src_expr = inner;
        }
        if let Expr::Member(member) = &src_expr {
            if matches!(member.member, MemberAccess::Type { .. }) {
                let object = member.object.clone();
                src_expr = object;
            }
        }

        // Elements of a type that did not resolve have no size.
        let Some(src_type) = self.expr_types.get(&src_expr.id()).cloned() else { return };
        if unresolved(&src_type) {
            return;
        }

        let Some(arr_type) = pointee_array(&src_type) else { return };
        let Some(arr) = arr_type.as_array() else { return };
        if !is_fixed_sizes(&arr.sizes) {
            return;
        }

        let Some(total_count) = total_elements(&arr.sizes) else { return };
        // A table's elements are its row pointers (2.5): those are its bytes.
        let row = table_row(&src_type);
        let Some(elem_size) = byte_size(row.as_ref().unwrap_or(&arr.element)) else { return };
        let buffer_size = total_count * elem_size;

        // A length counted in rows (n * sizeof(T) for a T that is a fixed array)
        // is past a table's bytes: the note says why, and what to write instead.
        let advice = if ptr_expr.span().start >= INSTANCE_STRIDE {
            let pointee = row.as_ref().and_then(|r| r.as_pointer().map(|p| p.pointee.clone())).unwrap_or_else(|| arr_type.clone());
            rows_advice(&pointee)
        } else {
            format!("{} the rows one by one, as the arrays they are", if op == "memset" { "set" } else { "copy" })
        };
        let notes = row.as_ref().map(|_| {
            vec![Note {
                offset: ptr_expr.span().start,
                message: format!(
                    "a {} is a table of {} pointers to rows, which lie apart (reference 2.5): {advice}",
                    type_to_string(&src_type),
                    js_number(total_count)
                ),
                path: None,
            }]
        });

        // Length must be a comptime constant to verify bounds
        let len = match self.constant_in_type(len_expr) {
            Some(ComptimeValue::Int { value }) => value,
            _ => {
                let message = format!("{op} length is not a compile-time constant — cannot verify bounds (buffer is {} bytes)", js_number(buffer_size));
                self.warn(len_expr.span().start, &message, notes);
                return;
            }
        };

        if bigint_to_number(&len) > buffer_size {
            let message = format!("{op} length {len} exceeds buffer size {} bytes", js_number(buffer_size));
            self.error(len_expr.span().start, &message, notes);
        }
    }

    // checker.ts:4245
    pub(crate) fn is_many_pointer(&mut self, t: &Ty) -> bool {
        matches!(&**t, ResolvedType::Pointer(p) if matches!(&*p.pointee, ResolvedType::Array(a) if a.sizes.is_none()))
    }

    // checker.ts:4249
    pub(crate) fn warn_many_pointer_params(&mut self, decl: &P<FuncDecl>) {
        let Type::Composite(input) = &decl.signature.input else { return };
        for field in &input.fields {
            let Some(ident) = truthy(&field.ident) else { continue };
            // As the signature resolves it: a length there that names a parameter
            // is the error it is there, and nothing more here
            let ty = self.in_signature(&decl.signature, |c| c.resolve_type(&field.ty), &[]);
            if self.is_many_pointer(&ty) {
                let Some(inner) = ty.as_pointer() else { continue };
                let mutable = if inner.mutable { "mut " } else { "" };
                let elem = type_to_string(match &*inner.pointee {
                    ResolvedType::Array(a) => &a.element,
                    _ => &inner.pointee,
                });
                let message = format!("exported function parameter '{ident}' uses [*] many-pointer — consider []{mutable}{elem} slice for a safe API");
                self.warn(field.span.start, &message, None);
            }
        }
    }

    // `nested`: a function declared in a body, checked where it stands with
    // the scope there around it (N1, N10). `path`: the name the output gives a
    // function of a test (see FuncFrame.path).
    // checker.ts:4268
    pub(crate) fn check_func_body(&mut self, decl: &P<FuncDecl>, nested: Option<&Rc<NestedFunc>>, path: Option<&str>) {
        let inst: Option<Inst> = if nested.is_none() { self.current_instance.clone().filter(|inst| Rc::ptr_eq(&inst.decl, decl)) } else { None };
        let shown_name: Option<Str> = match &inst {
            Some(inst) => inst.of.ident.clone(),
            None => decl.ident.clone(),
        };
        let shown_or_anonymous = shown_name.as_deref().unwrap_or("anonymous");
        let current = self.frame();
        let frame_path: Str = match (nested, path, &inst) {
            (Some(nested), _, _) => nested.path.clone(),
            (None, Some(path), _) => Str::from(path),
            (None, None, Some(inst)) => inst.name.clone(),
            (None, None, None) => self.func_names.get_id(decl.id).cloned().or_else(|| decl.ident.clone()).unwrap_or_else(|| Str::from("anonymous")),
        };
        // A function of a test is shown under it, as what it declares is
        // (test "t".helper.inner), and an instance by its label, as messages
        // name it (apply(f = test "t".plus))
        let shown_path: Str = match (nested, &inst) {
            (Some(nested), _) => nested.shown.clone(),
            (None, Some(inst)) => inst.label.clone(),
            (None, None) => match (path, &current) {
                (Some(_), Some(current)) => Str::from(format!("{}.{shown_or_anonymous}", current.shown_path)),
                _ => Str::from(shown_or_anonymous),
            },
        };
        let frame = FrameInit {
            kind: if nested.is_some() { FrameKind::Nested } else { FrameKind::Func },
            shown: Str::from(format!("'{shown_or_anonymous}'")),
            path: frame_path,
            shown_path,
            owner: FrameOwner::Func(decl.clone()),
            signature: Some(decl.signature.clone()),
            body: FrameBody::Body(decl.body.clone()),
            nested: nested.cloned(),
            instance: inst.clone(),
            // A function a test declares is "inside a test" in what it is told
            in_test: Some(current.as_ref().is_some_and(|f| f.in_test)),
        };
        // A nested function is a function of its own: what is open around it
        // is not open in it (N25, N26). The narrowings stay (N18).
        let prev_loop = self.loop_depth;
        let prev_defer = self.defer_loop_depth;
        let prev_results = self.results_in_order.clone();
        let prev_tail = self.named_tail.clone();
        let prev_if_let = self.inside_if_let_condition;
        let prev_writing = self.writing_to.clone();
        if nested.is_some() {
            self.loop_depth = 0;
            self.defer_loop_depth = None;
            self.results_in_order = None;
            self.named_tail = None;
            self.inside_if_let_condition = false;
            self.writing_to = None;
        }
        let is_nested = nested.is_some();
        self.in_frame(frame, is_nested, |c| c.check_func_body_in(decl, inst.as_ref(), is_nested));
        self.loop_depth = prev_loop;
        self.defer_loop_depth = prev_defer;
        self.results_in_order = prev_results;
        self.named_tail = prev_tail;
        self.inside_if_let_condition = prev_if_let;
        self.writing_to = prev_writing;
    }

    // checker.ts:4311
    pub(crate) fn check_func_body_in(&mut self, decl: &P<FuncDecl>, inst: Option<&Inst>, nested: bool) {
        let prev_variables = self.variables.replace(IndexMap::default());
        // Create function scope with params and named returns
        let func_scope = ScopeData::new(Some(&self.current_scope));

        // Add parameters and named returns to scope
        let values: Vec<Str> = match inst {
            Some(inst) => generic_params(&inst.of).iter().filter(|p| is_value_param(p)).map(|p| p.ident.clone().unwrap_or_else(|| Str::from(""))).collect(),
            None => Vec::new(),
        };
        self.in_signature(
            &decl.signature,
            |c| {
                c.bind_fields(&decl.signature.input, &func_scope, ParamOrReturn::Param);
                c.bind_fields(&decl.signature.output, &func_scope, ParamOrReturn::Return);
            },
            &values,
        );
        if let Some(inst) = inst {
            self.bind_comptime_funcs(inst, &func_scope);
            self.bind_comptime_values(inst, &func_scope);
        }

        // Check body
        let prev_scope = std::mem::replace(&mut self.current_scope, func_scope);
        let prev_return_type = self.current_return_type.clone();
        // `-> (u32)` lists one result, as `-> (q: i32, r: i32)` lists two.
        let output = &decl.signature.output;
        let results = match output {
            Type::Composite(_) => tuple(self.type_to_fields(output, true, true)),
            _ => self.resolve_held(output),
        };
        // What follows `->` is a list of results only where it is written in
        // parentheses. An instance's `-> T` is one result, also when T is bound
        // to a tuple or a struct: it is held as the list of that one, so that
        // its fields are not taken for the function's results below.
        let one_tuple = matches!(output, Type::Bound(_)) && results.kind() == "tuple";
        self.current_return_type = Some(if one_tuple { tuple(vec![field(None, results)]) } else { results });
        let name: Option<Str> = match inst {
            Some(inst) => inst.of.ident.clone(),
            None => decl.ident.clone(),
        };
        let name = name.as_deref().unwrap_or("anonymous");
        match &decl.body {
            FuncBody::Block(block) => {
                let named = matches!(output, Type::Composite(c) if c.fields.iter().any(|f| truthy(&f.ident).is_some()));
                // With named results, a trailing expression with a value supplies them.
                let tail: Option<&Expr> = match block.stmts.last() {
                    Some(Statement::Expression(stmt)) if named => Some(&stmt.expr),
                    _ => None,
                };
                // A tuple literal with names among its elements fills the results of
                // those names, as it gives a struct its fields, also where it is the
                // value of a branch of an if or a match. Such a value is checked
                // against the results where it stands, as an expression body is, and
                // a branch whose value is no such literal fills them in order.
                let results = unwrap(&self.return_value_type());
                let by_name: Option<NamedTail> = match (tail, results.as_tuple()) {
                    (Some(tail), Some(results)) if gives_named_literal(tail) => Some(NamedTail { expr: tail.clone(), results: tuple(results.fields.clone()) }),
                    _ => None,
                };
                let was_by_name = by_name.is_some();
                let prev_tail = std::mem::replace(&mut self.named_tail, by_name);
                self.check_body(&decl.body, named);
                self.named_tail = prev_tail;
                let tail_type = tail.and_then(|tail| self.expr_types.get(&tail.id()).cloned());
                if let (false, Some(tail), Some(tail_type)) = (was_by_name, tail, &tail_type) {
                    if has_value(tail_type) {
                        let filled = self.results_filled_by(tail_type);
                        self.coerce(tail, tail_type, &filled, "");
                    }
                }
                // A block body with unnamed results has to return on every path: there
                // are no named locals to return when it falls off the end.
                let has_result = self.current_return_type.as_ref().is_some_and(has_value);
                if !named && has_result && !block_terminates(&block.stmts, &self.exhaustive) {
                    // The name the user wrote, not max<u32>: the message is followed by
                    // the instance anyway.
                    self.error(decl.span.start, &format!("function '{name}' can reach its end without returning a value"), None);
                }
            }
            FuncBody::Arrow(arrow) => {
                // An expression body supplies the results as a trailing value does:
                // several named ones are filled in order, whatever the value's own
                // fields are called. checkExpr knows the value by this copy of them.
                let results = self.return_value_type();
                let in_order = match results.as_tuple() {
                    Some(t) if t.fields.iter().any(|f| truthy(&f.name).is_some()) => Some(tuple(t.fields.clone())),
                    _ => None,
                };
                let expected = in_order.clone().unwrap_or(results);
                let prev_results = std::mem::replace(&mut self.results_in_order, in_order);
                self.check_expr(&arrow.expr, &expected, None);
                self.results_in_order = prev_results;
            }
        }
        self.current_scope = prev_scope;
        self.current_return_type = prev_return_type;
        // The literals of a nested function are the outermost function's to
        // settle, at its end (they are in its body).
        if !nested {
            self.settle_literals();
        }
        self.seen_in_its_block(BodyOrStmts::Body(&decl.body));
        let owner = format!("function '{name}'");
        match &decl.body {
            FuncBody::Block(block) => self.check_size(&owner, decl.span, StmtsOrExpr::Stmts(&block.stmts)),
            FuncBody::Arrow(arrow) => self.check_size(&owner, decl.span, StmtsOrExpr::Expr(&arrow.expr)),
        }
        self.variables = prev_variables;
    }

    // The type a returned value is checked against: for a single named result
    // like (ptr: u32), the type inside.
    // checker.ts:4394
    pub(crate) fn return_value_type(&mut self) -> Ty {
        let ty = self.current_return_type.clone().unwrap_or_else(void);
        match &*ty {
            ResolvedType::Tuple(t) if t.fields.len() == 1 => t.fields[0].ty.clone(),
            _ => ty.clone(),
        }
    }

    // The type a trailing value has to have to supply the named results. It
    // fills them in order, as `let a, b = f()` binds by position, so the names
    // of its own fields don't matter: the expected type takes them over.
    // checker.ts:4402
    pub(crate) fn results_filled_by(&mut self, value_type: &Ty) -> Ty {
        let results = self.return_value_type();
        let value = unwrap(value_type);
        match (results.as_tuple(), value.as_tuple()) {
            (Some(r), Some(v)) if v.fields.len() == r.fields.len() => tuple(r.fields.iter().zip(&v.fields).map(|(f, own)| own.with_type(f.ty.clone())).collect()),
            _ => results.clone(),
        }
    }

    // checker.ts:4409
    pub(crate) fn bind_fields(&mut self, ty: &Type, scope: &Scope, kind: ParamOrReturn) {
        // Only CompositeType can have named fields
        let Type::Composite(composite) = ty else { return };
        for field in &composite.fields {
            let Some(ident) = truthy(&field.ident) else { continue };
            let resolved_type = self.resolve_held(&field.ty);
            let sym = match kind {
                ParamOrReturn::Param => Symbol::new_param(resolved_type.clone()),
                ParamOrReturn::Return => Symbol::new_return(resolved_type.clone()),
            };
            // `param?.kind === 'param'` is all that is asked of it
            let param: Option<Sym> = if kind == ParamOrReturn::Return { scope.get(ident).filter(|p| matches!(&**p, Symbol::Param { .. })) } else { None };
            // A result named like a parameter is that parameter, so it has the
            // parameter's type: with another one it could hold neither.
            if let Some(param_type) = param.as_ref().and_then(|p| p.ty()) {
                if !type_equals(&unwrap(&param_type), &unwrap(&resolved_type)) {
                    let message = format!(
                        "result '{ident}' is the parameter '{ident}', so it has its type: {}, not {}",
                        type_to_string(&param_type),
                        type_to_string(&resolved_type)
                    );
                    self.error(field.span.start, &message, None);
                }
            }
            // A named result starts with a default, which a plain host
            // reference has none of.
            let missing = if kind == ParamOrReturn::Return && param.is_none() { said(no_default(&resolved_type)) } else { None };
            if let Some(missing) = missing {
                self.error(field.span.start, &format!("result '{ident}' cannot start with a default: {missing}; return the value instead"), None);
            }
            // Refused a def's name (defNamedFields), it is what the def is for a
            // later clash with the name, which is told the def's place (3.3)
            let def = if param.is_some() { None } else { self.def_named_field(field) };
            if let Some(def) = &def {
                match &def.sym {
                    Some(def_sym) => self.clashed(&sym, Some(def_sym), true),
                    None => {
                        self.first_text.insert(&sym, def.where_.clone());
                    }
                }
            }
            // A nested function's own names hide nothing it could use (N9):
            // what is looked up here is what is seen where it is declared. One
            // refused a def's name, there or in a function around it, is told
            // that once.
            if self.frame().is_some_and(|f| f.kind == FrameKind::Nested) && param.is_none() && def.is_none() {
                if let Some(outer) = self.lookup(ident) {
                    if let Some(taken) = said(self.capturable_kind(&outer)) {
                        if taken != "a def" {
                            let what = if kind == ParamOrReturn::Param { "parameter" } else { "result" };
                            let first = self.declared_first(ident, &outer);
                            let message = format!("'{ident}' is already declared: a {what} of a nested function cannot reuse the name of {taken}{first}");
                            self.error(field.span.start, &message, None);
                        }
                    }
                }
            }
            scope.set(ident, sym.clone());
            self.register_var(&sym, ident, field.span.start, param.as_ref());
            self.types.insert(type_key(field.span.start, "Field"), resolved_type.clone());
            self.record_definition(ident, field.span.start, Some(&sym));
            match &param {
                None => self.note_variable(field.span.start, ident, &resolved_type, Some(kind)),
                Some(param) => self.record_in_out(param, &sym),
            }
        }
    }

    // A result named like a parameter is that parameter, `acc` in
    // `func round(acc: u64, v: u64) -> (acc: u64)`: one local, holding the
    // argument and then the result. For the editor it is one name, defined
    // where the result is (as meta shows it), and the parameter's name is a use
    // of it: a rename from either one renames both and every use.
    // checker.ts:4455
    pub(crate) fn record_in_out(&mut self, param: &Sym, result: &Sym) {
        let (Some(at), Some(def)) = (self.local_defs.get(param).copied(), self.local_defs.get(result).copied()) else { return };
        self.local_defs.remove(param);
        self.references.shift_remove(&at);
        if let Some(refs) = self.references.get_mut(&def) {
            refs.push(at);
        }
        self.symbol_refs.insert(at, def);
    }

    // checker.ts:4465
    pub(crate) fn check_body(&mut self, body: &FuncBody, tail_value_used: bool) {
        match body {
            FuncBody::Block(block) => self.in_block(&block.stmts, |c| c.check_stmts(&block.stmts, tail_value_used)),
            FuncBody::Arrow(arrow) => {
                self.infer_expr(&arrow.expr);
            }
        }
    }

    // valueUsed: the statement is the last of a block whose value something takes.
    // checker.ts:4474
    pub(crate) fn check_stmt(&mut self, stmt: &Statement, value_used: bool) {
        match stmt {
            Statement::Func(decl) => self.check_nested_decl(&GenericDecl::Func(decl.clone())),
            Statement::TypeFunc(decl) => self.check_nested_decl(&GenericDecl::TypeFunc(decl.clone())),
            Statement::Let(stmt) => self.check_let_stmt(stmt),
            Statement::Set(stmt) => self.check_set_stmt(stmt),
            Statement::Expression(stmt) => {
                if value_used {
                    self.statement_exprs.shift_remove(&stmt.expr.id());
                } else {
                    self.statement_exprs.insert(stmt.expr.id());
                }
                let by_name = if value_used { self.named_tail.clone().filter(|tail| tail.expr.id() == stmt.expr.id()) } else { None };
                match by_name {
                    Some(tail) => {
                        // The trailing value of a body that gives the named results by
                        // name: checked against them (see checkFuncBody).
                        let prev_results = self.results_in_order.replace(tail.results.clone());
                        self.check_expr(&stmt.expr, &tail.results, None);
                        self.results_in_order = prev_results;
                    }
                    None => {
                        self.infer_expr(&stmt.expr);
                    }
                }
            }
            Statement::Defer(stmt) => {
                let prev = self.defer_loop_depth;
                self.defer_loop_depth = Some(self.loop_depth);
                self.statement_exprs.insert(stmt.expr.id());
                self.infer_expr(&stmt.expr);
                self.defer_loop_depth = prev;
            }
            Statement::Return(stmt) => {
                if self.defer_loop_depth.is_some() {
                    self.error(stmt.span.start, "cannot return from inside a deferred expression", None);
                }
                match &stmt.value {
                    Some(value) => {
                        let check_type = if self.current_return_type.is_some() { Some(self.return_value_type()) } else { None };
                        match check_type {
                            Some(check_type) if check_type.kind() != "void" => {
                                self.check_expr(value, &check_type, None);
                            }
                            _ => {
                                self.infer_expr(value);
                            }
                        }
                    }
                    None => {
                        // A bare return hands back the named results as they are set. With
                        // an unnamed result there is nothing for it to return.
                        if let Some(ty) = self.current_return_type.clone() {
                            let named = ty.as_tuple().is_some_and(|t| t.fields.iter().any(|f| truthy(&f.name).is_some()));
                            if has_value(&ty) && !named {
                                self.error(stmt.span.start, &format!("return needs a value: the function returns {}", type_to_string(&ty)), None);
                            }
                        }
                    }
                }
                if let Some(when) = &stmt.when {
                    self.check_condition(when);
                }
            }
            Statement::Assignment(stmt) => self.check_assignment(stmt),
            Statement::While(stmt) => {
                self.check_condition(&stmt.condition);
                self.check_loop_body(&stmt.body);
            }
            Statement::Loop(stmt) => self.check_loop_body(&stmt.body),
            Statement::For(stmt) => self.check_for(stmt),
            Statement::Assert(stmt) => self.check_condition(&stmt.expr),
            Statement::Break(_) | Statement::Continue(_) => {
                let (what, span, when) = match stmt {
                    Statement::Break(stmt) => ("break", stmt.span, &stmt.when),
                    Statement::Continue(stmt) => ("continue", stmt.span, &stmt.when),
                    _ => unreachable!(),
                };
                // A nested function's loops are its own (N26).
                if self.loop_depth == 0 && self.frame().is_some_and(|f| f.kind == FrameKind::Nested) {
                    self.error(span.start, &format!("cannot {what} out of a nested function"), None);
                } else if self.defer_loop_depth.is_some_and(|depth| self.loop_depth <= depth) {
                    self.error(span.start, &format!("cannot {what} out of a deferred expression"), None);
                }
                if let Some(when) = when {
                    self.check_condition(when);
                }
            }
        }
    }

    // checkStmt, case 'AssignmentStmt'
    fn check_assignment(&mut self, stmt: &P<AssignmentStmt>) {
        // A pattern is no target the cases below know
        let target: Option<&Expr> = match &stmt.target {
            LValue::Expr(target) => Some(target),
            LValue::Pattern(_) => None,
        };
        if let Some(Expr::Slice(target)) = target {
            self.check_range_assignment(target, stmt.op.as_str(), &stmt.value);
            return;
        }
        // Only a variable holds a value that can be replaced: a def or a
        // data block is a constant, and a function is code.
        if let Some(Expr::Ident(ident)) = target {
            if let Some(named) = self.lookup(&ident.name) {
                if !is_variable(&named) {
                    let message = format!("cannot assign to '{}': {}", declared_name(&ident.name), not_a_variable(&named));
                    self.error(ident.span.start, &message, None);
                    self.infer_expr(&stmt.value);
                    return;
                }
            }
        }
        let mut target_type: Option<Ty> = None;
        if let Some(target @ (Expr::Ident(_) | Expr::Member(_) | Expr::Index(_))) = target {
            // The element written to, also where a field of it is (s[i].x = v).
            let mut written = target.clone();
            loop {
                let object = match &written {
                    Expr::Member(member) if matches!(member.member, MemberAccess::Field { .. }) => member.object.clone(),
                    _ => break,
                };
                written = object;
            }
            self.writing_to = match &written {
                Expr::Index(index) => Some(index.clone()),
                _ => None,
            };
            target_type = Some(self.infer_expr(target));
            // A global the host gives is read-only, and so is each part of it
            // held in registers (a field, an element).
            if let Some(imported) = self.host_global_written(target).filter(|name| !name.is_empty()) {
                self.error(target.span().start, &format!("cannot assign to '{imported}': {READ_ONLY_IMPORT}"), None);
                self.writing_to = None;
                self.infer_expr(&stmt.value);
                return;
            }
        }
        // p.u32 is p itself, seen as a pointer to u32 values: it loads nothing,
        // so there is no place behind it to store to. The place is p.u32[0].
        if let Some(Expr::Member(member)) = target {
            if let MemberAccess::Type { ty } = &member.member {
                let resolved = self.resolve_type(ty);
                let pun = type_to_string(&resolved);
                // A pointer to a type that did not resolve is a pointer all the
                // same: the pun is it as a many-pointer, as on any other.
                let of = self.expr_types.get(&member.object.id()).map(unwrap);
                let shown: Option<String> = match &target_type {
                    Some(target_type) if unwrap(target_type).kind() == "pointer" => Some(type_to_string(target_type)),
                    _ => match of.as_deref() {
                        Some(ResolvedType::Pointer(p)) if of.as_ref().is_some_and(unresolved) => Some(format!("[*]{}{pun}", if p.mutable { "mut " } else { "" })),
                        _ => None,
                    },
                };
                let message = match said(shown) {
                    Some(shown) => format!("cannot assign to .{pun}: it is the pointer as {shown}, not the {pun} it points at — write .{pun}[0] = value to store one"),
                    None => format!("cannot assign to .{pun}: a type pun is not a place a value can be stored to"),
                };
                self.error(stmt.span.start, &message, None);
                self.writing_to = None;
                self.infer_expr(&stmt.value);
                return;
            }
        }
        // An element is written only where its index is known to be in range
        // (4.7): one that isn't is read as an optional, which is no place to
        // store to. Its address is the element written through a check.
        if let Some(Expr::Index(index)) = target {
            if self.unproven.contains(&index.id) {
                self.unproven_write(index);
                if let Some(ty) = &target_type {
                    target_type = Some(unwrap_optional(&unwrap(ty)));
                }
            }
        }
        // (checkMutability looks at the target again: still the write.)
        self.check_mutability(&stmt.target, stmt.span.start);
        self.writing_to = None;
        match &target_type {
            Some(target_type) if stmt.op == AssignOp::Assign => {
                self.check_expr(&stmt.value, target_type, None);
            }
            Some(target_type) => self.check_compound_assignment(stmt, target_type),
            None => {
                self.infer_expr(&stmt.value);
            }
        }
    }

    // checkStmt, case 'ForStmt'
    fn check_for(&mut self, stmt: &P<ForStmt>) {
        // A fixed array in memory is looped over where it is there, as a
        // *[N]T: one in registers is no loop's.
        let inferred = self.infer_expr(&stmt.iterable);
        let iterated = self.reach_in_place(&stmt.iterable, &inferred);
        let iterable_type = unwrap(&self.resolved_first(stmt.iterable.span().start, &iterated, |_| "iterate over".to_string()));
        // Determine element type from iterable
        let mut elem_type = primitive(PrimitiveName::U32, None); // default: unsigned index
        let pointee = iterable_type.as_pointer().map(|p| unwrap(&p.pointee));
        let pointee_element = pointee.as_ref().and_then(|p| p.as_array()).filter(|a| a.value_length().is_some()).map(|a| a.element.clone());
        if let ResolvedType::ComptimeInt(count) = &*iterable_type {
            let range_max = bigint_to_number(&count.value);
            elem_type = primitive(PrimitiveName::U32, if range_max > 0.0 { Some(range_max) } else { None });
            // The variable counts up to the count as a u32, so a constant count
            // is one, not a constant of its default type: 3000000000 is no i64
            // here, and 5000000000 is no count.
            if !count.value.is_negative() {
                self.coerce(&stmt.iterable, &iterable_type, &primitive(PrimitiveName::U32, None), "");
            }
        } else if let ResolvedType::Slice(slice) = &*iterable_type {
            elem_type = self.row_of(&iterable_type).unwrap_or_else(|| slice.element.clone());
        } else if let Some(element) = pointee_element {
            elem_type = self.row_of(&iterable_type).unwrap_or(element);
        } else if iterable_type.kind() != "primitive" {
            // An array held in registers, in a variable or written out where it
            // is looped over; its variable is of its element type all the same,
            // so the body says nothing more of it.
            let element = match &*iterable_type {
                ResolvedType::Array(a) => Some(a.element.clone()),
                ResolvedType::ComptimeArray(a) => Some(a.element.clone()),
                _ => None,
            };
            let host_element = element.filter(|e| host_in(e).is_some());
            let message = if host_element.is_some() {
                format!(
                    "cannot iterate over {}: an array held in registers is not looped over, and a host reference is never in memory: reach each element by a constant index",
                    type_to_string(&iterable_type)
                )
            } else {
                format!(
                    "cannot iterate over {}: use a count, a slice, or a pointer to a fixed-size array",
                    type_to_string(if iterable_type.kind() == "enum" { &iterated } else { &iterable_type })
                )
            };
            self.error(stmt.iterable.span().start, &message, None);
            elem_type = host_element.unwrap_or_else(recovery);
        } else if !is_integer(&iterable_type) || byte_size(&iterable_type).unwrap_or(8.0) > 4.0 {
            // The loop variable is a u32 compared with the count.
            let message = format!("a loop count must be an integer of at most 32 bits, not {}", type_to_string(&iterable_type));
            self.error(stmt.iterable.span().start, &message, None);
        }
        // The value of each element is held by value in the variable
        let element = elem_type;
        let elem_type = self.held_by_value(&element, stmt.binding.span.start, |_| type_to_string(&element));
        // The loop's variables are seen in its body only: after the loop
        // their names are free again. Each name is defined where it stands:
        // in `for i, v in xs` the index comes first and the value last.
        self.types.insert(type_key(stmt.binding.span.start, "ForBinding"), elem_type.clone());
        let scope = self.current_scope.clone();
        let loop_scope = ScopeData::new_bindings(Some(&scope));
        let binding = &stmt.binding;
        for ForName { name, offset, index } in for_names(binding).into_iter().rev() {
            let ty = if index { primitive(PrimitiveName::U32, None) } else { elem_type.clone() };
            self.bind_name(&loop_scope, &name, Some(&ty), offset, BindingKind::Loop, binding.id, offset);
        }
        self.declare(binding.id);
        self.current_scope = loop_scope;
        self.check_loop_body(&stmt.body);
        self.current_scope = scope;
    }

    // x op= v is x = x op v with the result stored back in x: the operator has
    // to apply to x's type, and v has to widen to it (x can't widen to v's).
    // checker.ts:4680
    pub(crate) fn check_compound_assignment(&mut self, stmt: &P<AssignmentStmt>, target_type: &Ty) {
        let assign_op = stmt.op.as_str();
        let op = &assign_op[..assign_op.len() - 1];
        let target = unwrap(&self.resolved_first(stmt.span.start, target_type, |_| format!("use '{assign_op}' on")));
        if target.kind() != "primitive" {
            // p += n moves a pointer: n is an integer that fits an address.
            let value_type = self.infer_expr(&stmt.value);
            let value = unwrap(&value_type);
            let moves = target.kind() == "pointer";
            if moves && value.kind() == "comptime_int" {
                self.coerce(&stmt.value, &value_type, &address_type(&value), "");
            } else if !moves || !is_integer(&value) || byte_size(&value).unwrap_or(8.0) > 4.0 {
                self.error(stmt.span.start, &no_operator(assign_op, target_type, &value_type), None);
            }
            return;
        }
        if let Some(problem) = said(operand_problem(op, target_type)) {
            self.error(stmt.span.start, &problem, None);
            self.infer_expr(&stmt.value);
            return;
        }
        if SHIFT_OPS.contains(&op) {
            // A count is any integer; a constant one takes x's type.
            let value_type = self.infer_expr(&stmt.value);
            let value = unwrap(&value_type);
            if value.kind() == "comptime_int" {
                self.coerce(&stmt.value, &value_type, &strip_max(target_type), "");
            } else if !is_integer(&value) {
                let message = format!("'{assign_op}' needs an integer count, not {}", type_to_string(&value_type));
                self.error(stmt.value.span().start, &message, None);
                return;
            }
            self.check_result_in_range(stmt, op, target_type);
            return;
        }
        let reported = self.errors_reported;
        self.check_expr(&stmt.value, target_type, None);
        if self.errors_reported == reported {
            self.check_result_in_range(stmt, op, target_type);
        }
    }

    // x op= v stores x op v back in x, so the result has to fit x's range, as
    // in the plain x = x op v: with i: u32#16, i += 1 can make 16, which an
    // index proven by the range would then pass. Only a constant v keeps a
    // range (i &= 7, i >>= 1, i %= 4); any other value drops it.
    // checker.ts:4721
    pub(crate) fn check_result_in_range(&mut self, stmt: &P<AssignmentStmt>, op: &str, target_type: &Ty) {
        let target = unwrap(target_type);
        let Some(target_max) = target.as_primitive().and_then(|p| p.max) else { return };
        let constant = self.eval_comptime_expr(&stmt.value, false);
        let result = if matches!(constant, Some(ComptimeValue::Int { .. })) { self.operator_range(op, &target, &stmt.value, true) } else { strip_max(&target) };
        if result.as_primitive().and_then(|p| p.max).is_some_and(|max| max <= target_max) {
            return;
        }
        let message = format!("cannot assign {} to {} (the result of '{}')", type_to_string(&result), type_to_string(target_type), stmt.op);
        self.error(stmt.span.start, &message, None);
    }

    // Check statements in order. After `return/break/continue when c`, or an
    // `if c { ... }` whose branch always exits, c is false for the rest.
    // checker.ts:4732
    pub(crate) fn check_stmts(&mut self, stmts: &[Statement], tail_value_used: bool) {
        for (i, stmt) in stmts.iter().enumerate() {
            self.check_stmt(stmt, tail_value_used && i == stmts.len() - 1);
            let exit_cond: Option<Expr> = match stmt {
                Statement::Return(stmt) => stmt.when.clone(),
                Statement::Break(stmt) => stmt.when.clone(),
                Statement::Continue(stmt) => stmt.when.clone(),
                Statement::Expression(stmt) => match &stmt.expr {
                    Expr::If(branch) if branch.pattern.is_none() && branch.elifs.is_empty() && branch.else_.is_none() && always_exits(&branch.then_branch) => {
                        Some(branch.condition.clone())
                    }
                    _ => None,
                },
                _ => None,
            };
            if let Some(exit_cond) = exit_cond {
                let rest = &stmts[i + 1..];
                let bounds = self.bounds_from(&exit_cond, false);
                let region = AnyNode::List(vec![AnyNode::from(&exit_cond), AnyNode::list(rest)]);
                self.with_narrowing(&bounds, &region, |c| c.check_stmts(rest, tail_value_used));
                return;
            }
        }
    }

    // checker.ts:4751
    pub(crate) fn check_loop_body(&mut self, body: &FuncBody) {
        self.loop_depth += 1;
        self.check_body(body, false);
        self.loop_depth -= 1;
    }

    // checker.ts:4760
    pub(crate) fn check_let_stmt(&mut self, stmt: &P<LetStmt>) {
        let mut ty: Ty;
        if let Some(written) = &stmt.ty {
            ty = self.resolve_type(written);
            if let Some(value) = &stmt.value {
                // Use bidirectional type checking - propagate expected type down
                // checkExpr validates compatibility and may fill in 'inferred' sizes
                let resolved = self.check_expr(value, &ty, None);
                // Only update type if annotation had inferred sizes that got filled in
                // with concrete numbers (not null, 'inferred', or 'comptime')
                if self.has_inferred_size(&ty) && self.has_concrete_size(&resolved) {
                    ty = resolved;
                }
                // Otherwise keep the annotation type (even if there's a type error)
            }
        } else if let Some(value) = &stmt.value {
            let value_type = self.infer_expr(value);
            // Check for empty comptime_list - needs type annotation
            if value_type.as_comptime_list().is_some_and(|list| list.elements.is_empty()) {
                self.error(value.span().start, "cannot infer element type of empty array literal", None);
            }
            // Concretize comptime types for variables
            ty = self.concretize(&value_type);
            self.settle_literal(value, &ty);
            // A constant initializer takes the variable's type, down to its literals.
            self.type_default(value, &ty, &value_type);
        } else {
            self.error(stmt.span.start, "let needs type annotation or initializer", None);
            ty = primitive(PrimitiveName::I32, None);
        }
        // A variable of a plain host type gets its value where it is declared.
        let missing = if stmt.ty.is_some() && stmt.value.is_none() { said(no_default(&ty)) } else { None };
        if let Some(missing) = missing {
            let named = match &stmt.pattern {
                Pattern::Ident(pattern) => format!("'{}'", pattern.name),
                Pattern::Tuple(_) => "this let".to_string(),
            };
            self.error(stmt.span.start, &format!("{named} needs a value where it is declared: {missing}"), None);
        }
        // The variable is held by value: said where its type is written, or else
        // at the variable
        let written = stmt.ty.clone();
        let held = ty.clone();
        let at = written.as_ref().map_or(stmt.pattern.span().start, |w| w.span().start);
        let ty = self.held_by_value(&ty, at, |_| match &written {
            Some(written) => type_text(written),
            None => type_to_string(&held),
        });

        // Add bindings from pattern and record types
        self.bind_pattern(&stmt.pattern, &ty);
    }

    // The global imported from the host that an assignment's target is, or a
    // part of held in registers (a field, an element of a fixed array), by
    // name; null for any other target. What a pointer in it points to is
    // memory, which is written as any memory is.
    // checker.ts:4810
    pub(crate) fn host_global_written(&mut self, target: &Expr) -> Option<String> {
        let mut at = ungrouped(target);
        loop {
            let object = match &at {
                Expr::Member(member) if matches!(member.member, MemberAccess::Field { .. }) => member.object.clone(),
                Expr::Index(index) => index.object.clone(),
                _ => break,
            };
            let held = self.expr_types.get(&object.id())?;
            let u = unwrap(held);
            match &*u {
                ResolvedType::Pointer(_) | ResolvedType::Slice(_) => return None,
                ResolvedType::Array(a) if !is_value_array(a) => return None,
                _ => {}
            }
            at = ungrouped(&object);
        }
        let Expr::Ident(ident) = &at else { return None };
        let sym = self.lookup(&ident.name)?;
        match &*sym {
            Symbol::Global { from_host: true, .. } => Some(ident.name.to_string()),
            _ => None,
        }
    }

    // checker.ts:4825
    pub(crate) fn check_set_stmt(&mut self, stmt: &P<SetStmt>) {
        // set x = v assigns like x = v: the value is checked against x's type.
        // set (a, b) = (1, x) checks a tuple literal, or the branches of an if
        // or match, against the types of a and b, as `let (a, b): (A, B) = ...`
        // does: each constant takes its variable's type, and each value widens
        // to it. Any other value is already on the stack, as it is.
        let target = self.set_target(&stmt.pattern, Some(&stmt.value));
        let value = ungrouped(&stmt.value);
        let literal = matches!(stmt.pattern, Pattern::Ident(_))
            || match &value {
                Expr::Tuple(_) | Expr::Match(_) => true,
                Expr::If(branch) => branch.else_.is_some(),
                _ => false,
            };
        if let (Some(target), true) = (&target, literal) {
            // Codegen reads the type of a variable set by name, as it does the
            // place of an assignment.
            if let Pattern::Ident(pattern) = &stmt.pattern {
                self.types.insert(type_key(pattern.span.start, "IdentPattern"), target.clone());
            }
            let checked = self.check_expr(&stmt.value, target, None);
            self.validate_pattern_bindings_exist(&stmt.pattern, &checked);
            return;
        }
        // A constant left in the value takes its default type, which is then
        // the type of the field it gives a variable.
        let value_type = self.infer_expr(&stmt.value);
        let ty = self.concretize(&value_type);
        self.type_default(&stmt.value, &ty, &value_type);
        self.validate_pattern_bindings_exist(&stmt.pattern, &ty);
    }

    // setTarget, for a variable by its name
    fn set_target_named(&mut self, name: &str) -> Option<Ty> {
        let sym = self.lookup(name)?;
        if !is_variable(&sym) {
            return None;
        }
        sym.ty()
    }

    // The type `set` assigns to through a pattern: the variable's, or the
    // tuple of the variables' in a tuple pattern. A part that picks a field by
    // name places it where a tuple literal `value` has a field of that name.
    // Null where a part names no variable, or where only the value's type says
    // which field a name picks.
    // checker.ts:4855
    pub(crate) fn set_target(&mut self, pattern: &Pattern, value: Option<&Expr>) -> Option<Ty> {
        let pattern = match pattern {
            Pattern::Ident(pattern) => return self.set_target_named(&pattern.name),
            Pattern::Tuple(pattern) => pattern,
        };
        let literal = value.map(ungrouped);
        let given: Option<&[P<Arg>]> = match &literal {
            Some(Expr::Tuple(tuple)) if tuple.elements.len() == pattern.elements.len() => Some(&tuple.elements),
            _ => None,
        };
        let mut fields: Vec<ResolvedField> = Vec::new();
        for (i, element) in pattern.elements.iter().enumerate() {
            match element.kind() {
                PatternElementKind::Named { .. } => {
                    given?;
                    break;
                }
                PatternElementKind::Positional { pattern: part } => {
                    let part_value = given.and_then(|given| arg_value(&given[i]));
                    let ty = self.set_target(part, part_value.as_ref())?;
                    fields.push(field(None, ty));
                }
            }
        }
        if fields.len() == pattern.elements.len() {
            return Some(tuple(fields));
        }
        // (x: a, y: b) = (y: 2, x: 1): in the literal's order, by its names.
        fields.clear();
        for (i, element) in given.unwrap_or(&[]).iter().enumerate() {
            let name = truthy(&element.name);
            let part = match name {
                Some(name) => pattern.elements.iter().find(|e| matches!(e.kind(), PatternElementKind::Named { field, .. } if field == name)),
                None => pattern.elements.get(i),
            }?;
            let ty = match part.kind() {
                PatternElementKind::Named { field, binding, .. } => {
                    if name.is_none() {
                        return None;
                    }
                    // TypeScript makes an IdentPattern of the name to ask with
                    self.set_target_named(binding.as_ref().unwrap_or(field))
                }
                PatternElementKind::Positional { pattern: part } => self.set_target(part, arg_value(element).as_ref()),
            }?;
            fields.push(field(element.name.as_deref(), ty));
        }
        Some(tuple(fields))
    }

    // validatePatternBindingsExist's `fits`: a field goes from the stack
    // straight into its variable, so it has to be held the way the variable
    // is: nothing widens it on the way.
    fn set_fits(&mut self, at: Offset, var_name: &str, field_type: Option<&Ty>) {
        let (Some(sym), Some(field_type)) = (self.lookup(var_name), field_type) else { return };
        if !is_variable(&sym) {
            return;
        }
        let Some(var_type) = sym.ty() else { return };
        if !type_assignable(&var_type, field_type) || !same_representation(field_type, &var_type) {
            let message = format!("cannot set '{var_name}' ({}) from a field of type {}", type_to_string(&var_type), type_to_string(field_type));
            self.error(at, &message, None);
        }
    }

    // checker.ts:4888
    pub(crate) fn validate_pattern_bindings_exist(&mut self, pattern: &Pattern, ty: &Ty) {
        match pattern {
            Pattern::Ident(pattern) => {
                match self.lookup(&pattern.name) {
                    None => {
                        let message = format!("cannot set '{}': not defined (use 'let' to create a new binding)", pattern.name);
                        self.error(pattern.span.start, &message, None);
                    }
                    Some(sym) if !is_variable(&sym) => {
                        let message = format!("cannot set '{}': {}", declared_name(&pattern.name), not_a_variable(&sym));
                        self.error(pattern.span.start, &message, None);
                    }
                    Some(sym) if matches!(&*sym, Symbol::Global { from_host: true, .. }) => {
                        self.error(pattern.span.start, &format!("cannot set '{}': {READ_ONLY_IMPORT}", pattern.name), None);
                    }
                    Some(_) => {}
                }
                // The variable set is used here, as an assignment's target is
                self.record_reference(&pattern.name, pattern.span.start, true, None);
            }
            Pattern::Tuple(pattern) => {
                let unwrapped_type = unwrap(ty);
                let Some(tuple_type) = unwrapped_type.as_tuple() else {
                    self.error(pattern.span.start, &format!("cannot destructure non-tuple type in set: {}", type_to_string(ty)), None);
                    return;
                };
                for (index, element) in pattern.elements.iter().enumerate() {
                    match element.kind() {
                        PatternElementKind::Named { field: field_name, binding, span } => {
                            let var_name = binding.as_ref().unwrap_or(field_name);
                            match self.lookup(var_name) {
                                None => self.error(pattern.span.start, &format!("cannot set '{var_name}': not defined"), None),
                                Some(sym) if !is_variable(&sym) => {
                                    let message = format!("cannot set '{}': {}", declared_name(var_name), not_a_variable(&sym));
                                    self.error(pattern.span.start, &message, None);
                                }
                                Some(sym) if matches!(&*sym, Symbol::Global { from_host: true, .. }) => {
                                    self.error(pattern.span.start, &format!("cannot set '{var_name}': {READ_ONLY_IMPORT}"), None);
                                }
                                Some(_) => {}
                            }
                            self.record_reference(var_name, named_part_at(element), true, None);
                            // As in a let: a part names a field the value has, or nothing
                            // would be assigned to its variable
                            let found = tuple_type.fields.iter().find(|f| f.name.as_ref() == Some(field_name));
                            match found {
                                None => self.error(pattern.span.start, &format!("field '{field_name}' not found in {}", type_to_string(ty)), None),
                                Some(found) => {
                                    self.used_field(found, span.start);
                                }
                            }
                            self.set_fits(pattern.span.start, var_name, found.map(|f| &f.ty));
                        }
                        PatternElementKind::Positional { pattern: part } => {
                            let field_type = tuple_type.fields.get(index).map(|f| &f.ty);
                            self.validate_pattern_bindings_exist(part, field_type.unwrap_or(ty));
                            if let Pattern::Ident(part) = part {
                                self.set_fits(pattern.span.start, &part.name, field_type);
                            }
                        }
                    }
                }
            }
        }
    }

    // Marks a declaration as made: checked again, it is the same one (see
    // declared). One that a look makes is taken out when the look ends.
    // checker.ts:4949
    pub(crate) fn declare(&mut self, node: NodeId) {
        if self.declared.contains(&node) {
            return;
        }
        self.declared.insert(node);
        if self.looking > 0 {
            self.look_declared.push(node);
        }
    }

    // Where a `let` declares its variables: the scope it is in, past the
    // variables of a `for` around it, which only the loop's body sees.
    // checker.ts:4957
    pub(crate) fn let_scope(&mut self) -> Scope {
        let mut scope = self.current_scope.clone();
        while scope.bindings {
            let Some(parent) = scope.parent.clone() else { break };
            scope = parent;
        }
        scope
    }

    // A let is seen to the end of its function, also after the block it is in
    // has ended (3.3). A variable of a type that has no default (noDefault: it
    // holds a plain host reference, and so will a plain function value) gets
    // its value where it is declared, so after a block that may not have run
    // (a branch, a loop's body, a match arm) it may have none. Such a variable
    // is seen in the block it is declared in alone. Checked once the body is,
    // from the variable each name was read as.
    // checker.ts:4973
    pub(crate) fn seen_in_its_block(&mut self, body: BodyOrStmts<'_>) {
        let mut found = BlocksAndReads { blocks: Vec::new(), reads: Vec::new() };
        match body {
            BodyOrStmts::Body(body) => walk_func_body(body, &mut found),
            BodyOrStmts::Stmts(stmts) => {
                for stmt in stmts {
                    walk_statement(stmt, &mut found);
                }
            }
        }
        // The body itself always runs.
        let own = match body {
            BodyOrStmts::Body(body) => Some(body.id()),
            BodyOrStmts::Stmts(_) => None,
        };
        let inner: Vec<P<Block>> = found.blocks.into_iter().filter(|block| Some(block.id) != own).collect();
        if inner.is_empty() {
            return;
        }
        let innermost = |at: Offset| -> Option<&P<Block>> {
            let mut found: Option<&P<Block>> = None;
            for block in &inner {
                if at < block.span.start || at >= block.span.end {
                    continue;
                }
                if found.is_none_or(|f| block.span.start >= f.span.start) {
                    found = Some(block);
                }
            }
            found
        };
        for read in &found.reads {
            let Some(sym) = self.read_as.get(&read.id).cloned() else { continue };
            let Some(at) = self.let_at.get(&sym).copied() else { continue };
            let Symbol::Local { ty, .. } = &*sym else { continue };
            let Some(why) = said(no_default(&ty.get())) else { continue };
            let Some(block) = innermost(at) else { continue };
            if read.span.start >= block.span.start && read.span.start < block.span.end {
                continue;
            }
            let message = format!(
                "'{}' is seen only in the block it is declared in: that block may not have run here, and {why}; declare it before the block, with its value",
                read.name
            );
            self.error(read.span.start, &message, None);
        }
    }

    // Declares a variable that a `for`, an `if let` or a match arm binds, in
    // `scope`, the scope its body is checked in. It never has the name of a
    // variable the body would see without it: a parameter, a named result, a
    // variable declared before it (a `let` is seen in the rest of its
    // function), the variable of a `for`, `if let` or match arm around it, or
    // a global, whose name a `let` cannot have either. Nor does it have the
    // name of a `def` or a `data` block, which stand for a value wherever
    // they are written (a def's is put in by the parser, and a deferred
    // expression run inside the body would read the binding). A function of
    // the module has no value, and its name is hidden in the body.
    // `node` is the binding's: checked again, it is the same declaration (see
    // declared). An error is reported at `at`, the definition recorded at `defAt`.
    // checker.ts:5020
    pub(crate) fn bind_name(&mut self, scope: &Scope, name: &str, ty: Option<&Ty>, at: Offset, kind: BindingKind, node: NodeId, def_at: Offset) {
        let outer = std::mem::replace(&mut self.current_scope, scope.clone());
        let existing = self.lookup(name);
        self.current_scope = outer;
        // A variable whose declaration was refused is what the first of its
        // name is: a binding may hide a function a refused let took the name of.
        let taken: Option<String> = match &existing {
            Some(existing) => {
                let first = self.first_of(existing);
                said(taken_name(&first))
            }
            None => None,
        };
        let nested_first = self.nested_named_before(name, def_at);
        match (&nested_first, self.frame()) {
            (Some(nested_first), Some(frame)) => {
                if !self.declared.contains(&node) {
                    let message = self.own_name_error(name, &frame, nested_first);
                    self.error(at, &message, None);
                }
            }
            _ => {
                if let (Some(taken), Some(existing)) = (&taken, &existing) {
                    if !self.declared.contains(&node) {
                        let what = match kind {
                            BindingKind::Loop => "a loop variable",
                            BindingKind::IfLet => "an if let binding",
                            BindingKind::Match => "a match binding",
                        };
                        let first = self.declared_first(name, existing);
                        self.error(at, &format!("'{name}' is already declared: {what} cannot reuse the name of {taken}{first}"), None);
                    }
                }
            }
        }
        let Some(ty) = ty else {
            // Nothing is bound (a match arm's name): refused, it is still no first
            // of the name for a later clash, which is told what had the name
            if let (Some(_), Some(existing)) = (&taken, existing) {
                self.var_at.insert(def_at, existing);
            }
            return;
        };
        let sym = Symbol::new_local(ty.clone(), Some(kind));
        // Its body's scope is new each time it is checked: what it is refused
        // for is the same each time.
        if taken.is_some() {
            self.clashed(&sym, existing.as_ref(), true);
        }
        if let Some(nested_first) = &nested_first {
            self.pin_first(&sym, name, nested_first);
        }
        scope.set(name, sym.clone());
        self.register_var(&sym, name, def_at, None);
        self.types.insert(type_key(def_at, "Binding"), ty.clone());
        self.record_definition(name, def_at, Some(&sym));
        self.note_variable(def_at, name, ty, None);
    }

    // What a let declares under one name, in a plain let (`node` its pattern,
    // the error at `at`, the type recorded as `kind`) and in a named part of
    // one: bindPattern's 'IdentPattern' case and bindNamedPart, which are
    // alike but for where they say and record things.
    fn bind_let_name(&mut self, name: &str, node: NodeId, error_at: Offset, at: Offset, kind: &str, ty: &Ty) {
        let existing = self.lookup(name);
        let refused = existing.is_some() && !self.declared.contains(&node);
        let nested_first = self.nested_named_before(name, at);
        match (&nested_first, self.frame()) {
            (Some(nested_first), Some(frame)) => {
                if !self.declared.contains(&node) {
                    let message = self.own_name_error(name, &frame, nested_first);
                    self.error(error_at, &message, None);
                }
            }
            _ => {
                if let (true, Some(existing)) = (refused, &existing) {
                    let first = self.declared_first(name, existing);
                    self.error(error_at, &format!("'{name}' is already declared in this scope{first}"), None);
                }
            }
        }
        self.declare(node);
        let sym = Symbol::new_local(ty.clone(), None);
        self.clashed(&sym, existing.as_ref(), refused);
        if let Some(nested_first) = &nested_first {
            self.pin_first(&sym, name, nested_first);
        }
        self.let_scope().set(name, sym.clone());
        self.register_var(&sym, name, at, None);
        self.let_at.insert(&sym, at);
        self.types.insert(type_key(at, kind), ty.clone());
        self.record_definition(name, at, Some(&sym));
        self.note_variable(at, name, ty, None);
    }

    // checker.ts:5056
    pub(crate) fn bind_pattern(&mut self, pattern: &Pattern, ty: &Ty) {
        match pattern {
            Pattern::Ident(ident) => self.bind_let_name(&ident.name, ident.id, ident.span.start, ident.span.start, "IdentPattern", ty),
            Pattern::Tuple(tuple_pattern) => {
                // A value whose type has an error of its own (one too large to hold,
                // heldByValue) has no parts to tell apart: each name is the recovery
                // type, and there is nothing more to say.
                if is_recovery(ty) {
                    for element in &tuple_pattern.elements {
                        match element.kind() {
                            PatternElementKind::Positional { pattern: part } => self.bind_pattern(part, &recovery()),
                            PatternElementKind::Named { .. } => self.bind_named_part(pattern, element, &recovery()),
                        }
                    }
                    return;
                }
                // Unwrap named types to get the underlying tuple
                let unwrapped_type = unwrap(ty);
                let Some(tuple_type) = unwrapped_type.as_tuple() else {
                    self.error(tuple_pattern.span.start, &format!("cannot destructure non-tuple type: {}", type_to_string(ty)), None);
                    return;
                };
                // Codegen reads the whole tuple's type here, for positional and named
                // elements alike.
                self.types.insert(type_key(tuple_pattern.span.start, "TuplePattern"), unwrapped_type.clone());

                for (index, element) in tuple_pattern.elements.iter().enumerate() {
                    match element.kind() {
                        PatternElementKind::Named { field: field_name, span, .. } => {
                            // Named pattern: (x: a, y: b) or shorthand (x:, y:)
                            let Some(tuple_field) = tuple_type.fields.iter().find(|f| f.name.as_ref() == Some(field_name)) else {
                                self.error(tuple_pattern.span.start, &format!("field '{field_name}' not found in {}", type_to_string(ty)), None);
                                continue;
                            };
                            self.used_field(tuple_field, span.start);
                            self.bind_named_part(pattern, element, &tuple_field.ty);
                        }
                        PatternElementKind::Positional { pattern: part } => {
                            // Positional pattern: (a, b) - match by index
                            let Some(tuple_field) = tuple_type.fields.get(index) else {
                                let message = format!("tuple has {} fields, but pattern has {}", tuple_type.fields.len(), tuple_pattern.elements.len());
                                self.error(tuple_pattern.span.start, &message, None);
                                continue;
                            };
                            self.bind_pattern(part, &tuple_field.ty);
                        }
                    }
                }
            }
        }
    }

    // The variable of a named part of a let's pattern, (x: a) or (x:)
    // checker.ts:5127
    pub(crate) fn bind_named_part(&mut self, pattern: &Pattern, element: &PatternElement, ty: &Ty) {
        let PatternElementKind::Named { field, binding, .. } = element.kind() else { unreachable!("bindNamedPart: a positional element") };
        // binding is null for shorthand (x:) - use field name as variable name
        let var_name = binding.as_ref().unwrap_or(field);
        // Its name is its own, as a plain let's is: taking a variable's
        // would change that variable (a loop's counter, say).
        let at = named_part_at(element);
        self.bind_let_name(var_name, element.id(), pattern.span().start, at, "Binding", ty);
    }

    // checker.ts:5153
    pub(crate) fn pattern_ident(&mut self, pattern: &Pattern) -> Option<String> {
        match pattern {
            Pattern::Ident(pattern) => Some(pattern.name.to_string()),
            Pattern::Tuple(_) => None,
        }
    }

    // Convert comptime types to concrete defaults for storage
    // checker.ts:5159
    pub(crate) fn concretize(&mut self, ty: &Ty) -> Ty {
        let inferred = || Some(vec![ArraySize::Inferred]);
        match &**ty {
            ResolvedType::ComptimeInt(constant) => {
                // Default: i32 if it fits, otherwise i64
                if comptime_int_fits(&constant.value, &PrimitiveRT { name: PrimitiveName::I32, max: None }) {
                    primitive(PrimitiveName::I32, None)
                } else {
                    primitive(PrimitiveName::I64, None)
                }
            }
            // Default: f64
            ResolvedType::ComptimeFloat(_) => primitive(PrimitiveName::F64, None),
            ResolvedType::ComptimeList(list) => {
                // Default to *[_]T (pointer to inferred length array)
                if list.elements.is_empty() {
                    // Empty list defaults to *[_]i32
                    return pointer(array(primitive(PrimitiveName::I32, None), inferred()), None, None, None);
                }
                let unified = self.unify_types(&list.elements);
                let elem_type = self.concretize(&unified);
                pointer(array(elem_type, inferred()), None, None, None)
            }
            ResolvedType::ComptimeArray(literal) => {
                let elem_type = self.concretize(&literal.element);
                array(elem_type, Some(vec![ArraySize::Fixed(literal.count)]))
            }
            ResolvedType::Array(arr) => {
                // Handle comptime array ([_]T) - default to *[_]T (pointer to inferred length array)
                if arr.has_size(ArraySize::Inferred) {
                    let elem_type = self.concretize(&arr.element);
                    return pointer(array(elem_type, arr.sizes.clone()), None, None, None);
                }
                // Always concretize element type (e.g., [100]comptime_int -> [100]i32)
                let elem_type = self.concretize(&arr.element);
                if !Rc::ptr_eq(&elem_type, &arr.element) {
                    return array(elem_type, arr.sizes.clone());
                }
                ty.clone()
            }
            ResolvedType::Slice(s) => {
                // Concretize element type
                let elem_type = self.concretize(&s.element);
                if !Rc::ptr_eq(&elem_type, &s.element) {
                    return slice(elem_type, None, None);
                }
                ty.clone()
            }
            ResolvedType::Tuple(t) => {
                let mut changed = false;
                let mut fields = Vec::with_capacity(t.fields.len());
                for f in &t.fields {
                    let ct = self.concretize(&f.ty);
                    if !Rc::ptr_eq(&ct, &f.ty) {
                        changed = true;
                    }
                    fields.push(f.with_type(ct));
                }
                if changed {
                    tuple(fields)
                } else {
                    ty.clone()
                }
            }
            ResolvedType::Pointer(p) => {
                let ct = self.concretize(&p.pointee);
                if !Rc::ptr_eq(&ct, &p.pointee) {
                    pointer(ct, p.boundary, p.mutable, None)
                } else {
                    ty.clone()
                }
            }
            _ => ty.clone(),
        }
    }

    // Check if a type contains any 'inferred' sizes that need to be filled in
    // checker.ts:5225
    pub(crate) fn has_inferred_size(&mut self, ty: &Ty) -> bool {
        match &**ty {
            ResolvedType::Array(a) => a.has_size(ArraySize::Inferred) || self.has_inferred_size(&a.element),
            ResolvedType::Slice(s) => self.has_inferred_size(&s.element),
            ResolvedType::Pointer(p) => self.has_inferred_size(&p.pointee),
            ResolvedType::Tuple(t) => t.fields.iter().any(|f| self.has_inferred_size(&f.ty)),
            _ => false,
        }
    }

    // Check if a type has concrete (numeric) sizes where annotation had 'inferred'
    // This means the inferred sizes were successfully filled in
    // checker.ts:5242
    pub(crate) fn has_concrete_size(&mut self, ty: &Ty) -> bool {
        match &**ty {
            ResolvedType::Array(a) => is_fixed_sizes(&a.sizes) && self.has_concrete_size_or_no_inferred(&a.element),
            ResolvedType::Slice(s) => self.has_concrete_size_or_no_inferred(&s.element),
            ResolvedType::Pointer(p) => self.has_concrete_size(&p.pointee),
            ResolvedType::Tuple(t) => t.fields.iter().all(|f| self.has_concrete_size_or_no_inferred(&f.ty)),
            // Non-array types are "concrete" by default
            _ => true,
        }
    }

    // Helper: type has either concrete size or no inferred sizes at all
    // checker.ts:5258
    pub(crate) fn has_concrete_size_or_no_inferred(&mut self, ty: &Ty) -> bool {
        match &**ty {
            ResolvedType::Array(a) => !a.has_size(ArraySize::Inferred) && self.has_concrete_size_or_no_inferred(&a.element),
            ResolvedType::Slice(s) => self.has_concrete_size_or_no_inferred(&s.element),
            ResolvedType::Pointer(p) => self.has_concrete_size_or_no_inferred(&p.pointee),
            ResolvedType::Tuple(t) => t.fields.iter().all(|f| self.has_concrete_size_or_no_inferred(&f.ty)),
            _ => true,
        }
    }

    // Find a common type that all given types can be assigned to
    // checker.ts:5275
    pub(crate) fn unify_types(&mut self, types: &[Ty]) -> Ty {
        if types.is_empty() {
            return primitive(PrimitiveName::I32, None);
        }

        // Check if all are comptime_int - default to i32, widen if needed
        if types.iter().all(|t| t.kind() == "comptime_int") {
            // Default to i32 for integer literals (standard default)
            let i32_type = PrimitiveRT { name: PrimitiveName::I32, max: None };
            if types.iter().all(|t| t.as_comptime_int().is_some_and(|c| comptime_int_fits(&c.value, &i32_type))) {
                return primitive(PrimitiveName::I32, None);
            }
            // Widen to i64 if values don't fit in i32
            return primitive(PrimitiveName::I64, None);
        }

        // Check if all are comptime_list - recursively unify
        if types.iter().all(|t| t.kind() == "comptime_list") {
            let lists: Vec<&ComptimeListRT> = types.iter().filter_map(|t| t.as_comptime_list()).collect();
            // Unify all elements from all lists
            let all_elements: Vec<Ty> = lists.iter().flat_map(|l| l.elements.iter().cloned()).collect();
            if all_elements.is_empty() {
                return slice(primitive(PrimitiveName::I32, None), None, None);
            }
            let inner_type = self.unify_types(&all_elements);
            // All lists should have same length for fixed array, otherwise slice
            let first_length = lists[0].elements.len();
            if lists.iter().all(|l| l.elements.len() == first_length) {
                return array(inner_type, Some(vec![ArraySize::Fixed(first_length as f64)]));
            }
            return slice(inner_type, None, None);
        }

        // Check if all are pointers to fixed arrays with the same element type
        // e.g., *[8]u8, *[5]u8, *[3]u8 → unify to []u8 if sizes differ, keep *[N]u8 if same
        // (a name for the array, *A for A = [3]u8, is the array).
        let arrays: Vec<Option<Ty>> = types.iter().map(pointee_array).collect();
        let fixed: Option<Vec<(Ty, f64)>> = arrays
            .iter()
            .map(|a| {
                let arr = a.as_ref()?.as_array()?;
                Some((arr.element.clone(), arr.value_length()?))
            })
            .collect();
        if let Some(fixed) = fixed {
            let elem_type = fixed[0].0.clone();
            if fixed.iter().all(|(element, _)| type_equals(element, &elem_type)) {
                let first_size = fixed[0].1;
                if fixed.iter().all(|(_, size)| *size == first_size) {
                    return self.concretize(&types[0]);
                }
                return slice(elem_type, None, None);
            }
        }

        // Array literals of one length are an array of what their elements are
        // together: [[three], [four]] holds two slices, as [three, four] does.
        if types.iter().all(|t| t.kind() == "comptime_array") {
            let rows: Vec<&ComptimeArrayRT> = types.iter().filter_map(|t| t.as_comptime_array()).collect();
            let count = rows[0].count;
            if rows.iter().all(|r| r.count == count) {
                let elements: Vec<Ty> = rows.iter().map(|r| r.element.clone()).collect();
                let unified = self.unify_types(&elements);
                return array(self.concretize(&unified), Some(vec![ArraySize::Fixed(count)]));
            }
        }

        // Tuples with the same fields that hold pointers to arrays of different
        // lengths hold them as slices: [(three, 1), (four, 2)] is a [2]([]i32, i32).
        let tuples: Vec<Ty> = types.iter().map(unwrap).collect();
        if let Some(first) = tuples[0].as_tuple() {
            let alike = tuples.iter().all(|t| {
                t.as_tuple().is_some_and(|t| t.fields.len() == first.fields.len() && t.fields.iter().zip(&first.fields).all(|(f, of_first)| f.name == of_first.name))
            });
            if alike {
                let mut fields: Vec<ResolvedField> = Vec::with_capacity(first.fields.len());
                for (i, f) in first.fields.iter().enumerate() {
                    let parts: Vec<Ty> = tuples.iter().filter_map(|t| t.as_tuple().map(|t| t.fields[i].ty.clone())).collect();
                    let unified = self.unify_types(&parts);
                    fields.push(f.with_type(self.concretize(&unified)));
                }
                let mut as_slices = false;
                for (i, f) in fields.iter().enumerate() {
                    if !holds_slice(&f.ty, &mut TySet::new()) {
                        continue;
                    }
                    let own = self.concretize(&first.fields[i].ty);
                    if !holds_slice(&own, &mut TySet::new()) {
                        as_slices = true;
                        break;
                    }
                }
                if as_slices {
                    return tuple(fields);
                }
            }
        }

        // Mixed or other types - concretize first element as fallback
        self.concretize(&types[0])
    }

    // === Type Resolution ===

    // checker.ts:5350
    pub(crate) fn resolve_type(&mut self, ty: &Type) -> Ty {
        // A type written in place, in a signature, a cast or after a colon, is
        // held to the size a declared type is (MAX_TYPE_PARTS), as a whole. The
        // body of a `type` is counted where it is declared, and a generic type
        // where it is applied: each with what it is made of resolved.
        if self.resolving_type || self.declaring_type || self.apply_depth > 0 {
            return self.resolve_type_parts(ty);
        }
        self.resolving_type = true;
        let resolved = self.resolve_type_parts(ty);
        self.resolving_type = false;
        if !is_recovery(&resolved) && type_parts_known(&resolved, None, false, &mut self.table.parts_known.borrow_mut()) > MAX_TYPE_PARTS {
            self.error(ty.span().start, &too_large(&type_text(ty)), None);
            return recovery();
        }
        resolved
    }

    // resolveType, for each part of a type written in place
    // checker.ts:5371
    pub(crate) fn resolve_type_parts(&mut self, ty: &Type) -> Ty {
        match ty {
            Type::Primitive(t) => {
                // A bound written as a name or an expression is computed here: u32#n
                // in an instance is u32#8.
                let bound: Option<BigInt> = match &t.bound {
                    Some(written) => match self.type_number(written, "range bound") {
                        Some(bound) => Some(bound),
                        None => return recovery(),
                    },
                    None => t.max.map(number_to_bigint),
                };
                // The parser writes no name that is no primitive's
                let name = PrimitiveName::from_name(&t.name).unwrap_or_else(|| panic!("unknown primitive type '{}'", t.name));
                let Some(bound) = bound else { return primitive(name, None) };
                if let Some(problem) = said(bound_problem(&t.name, &bound)) {
                    let at = t.bound.as_ref().map_or(t.span.start, |b| b.span().start);
                    self.error(at, &problem, None);
                    return recovery();
                }
                primitive(name, Some(bigint_to_number(&bound)))
            }

            Type::Pointer(t) => {
                let outer = self.pointee.replace(t.pointee.clone());
                let pointee = self.resolve_type(&t.pointee);
                self.never_in_memory(&pointee, t.span.start, "point to");
                self.pointee = outer;
                pointer(pointee, false, t.mutable, t.optional)
            }

            Type::Indexed(t) => {
                let element = self.resolve_type(&t.element);

                // Many-pointer [*]T or [*]mut T
                if t.many_pointer == Some(true) {
                    self.never_in_memory(&element, t.span.start, "point to");
                    // manyPointer(element, type.mutable), optional where it is written so
                    return pointer(array(element, None), false, t.mutable, t.optional == Some(true));
                }

                // Slice []T or []mut T
                if t.size == IndexedSize::None && t.specifiers.is_empty() {
                    self.never_in_memory(&element, t.span.start, "make a slice of");
                    return slice(element, t.mutable, t.optional);
                }

                // Build sizes array from size and specifiers
                let mut sizes: Vec<ArraySize> = Vec::new();

                match &t.size {
                    // A length written as a constant expression ([n]T, [k * 2]T) is
                    // computed here, exactly: in an instance [n * 2]u8 is [8]u8.
                    IndexedSize::Expr => {
                        let written = t.length.as_ref().expect("a length written as an expression has one");
                        let Some(length) = self.type_number(written, "array length") else { return recovery() };
                        if let Some(problem) = said(length_problem(&length)) {
                            self.error(written.span().start, &problem, None);
                            return recovery();
                        }
                        sizes.push(ArraySize::Fixed(bigint_to_number(&length)));
                    }
                    IndexedSize::Number(_) | IndexedSize::Numbers(_) => {
                        let written: Vec<f64> = match &t.size {
                            IndexedSize::Numbers(written) => written.clone(),
                            IndexedSize::Number(n) => vec![*n],
                            _ => unreachable!(),
                        };
                        let problem = written.iter().map(|n| length_problem(&number_to_bigint(*n))).collect::<Vec<_>>().into_iter().find_map(said);
                        if let Some(problem) = problem {
                            self.error(t.span.start, &problem, None);
                            return recovery();
                        }
                        sizes.extend(written.into_iter().map(ArraySize::Fixed));
                    }
                    // Both 'inferred' and 'comptime' map to '_' (compile-time known)
                    IndexedSize::Inferred | IndexedSize::Comptime => sizes.push(ArraySize::Inferred),
                    IndexedSize::None => {}
                }

                // Add framing specifiers (! for null-terminated, ? for LEB prefix)
                for spec in &t.specifiers {
                    sizes.push(if *spec == IndexSpecifier::Null { ArraySize::Null } else { ArraySize::Prefix });
                }

                // A null-terminated array ends at its first element whose bytes are
                // all zero, and a value that holds an enum can be its zero without
                // its bytes being zero (an enum's padding is never written).
                if sizes.contains(&ArraySize::Null) {
                    self.no_enum_in(&element, t.span.start);
                }

                // If only specifiers and no size, that's valid: [!]T, [?]T
                let result = array(element.clone(), if sizes.is_empty() { None } else { Some(sizes.clone()) });
                // An array of one length is held in registers; any other is held
                // as a pointer to its elements.
                if !result.as_array().is_some_and(is_value_array) && !sizes.contains(&ArraySize::Inferred) {
                    self.never_in_memory(&element, t.span.start, "point to");
                }
                // An array has at most 4294967295 bytes, wherever it is: its size is
                // a u32 (sizeof), and so is the byte offset of every element a proven
                // index reaches. Behind a pointer, an array of fixed arrays is a
                // table, n row pointers (Nesting), each row an array of its own.
                let rows = match (self.pointee.as_ref().is_some_and(|p| p.id() == t.id), sizes.as_slice()) {
                    (true, [ArraySize::Fixed(rows)]) if is_row_array(&unwrap(&element)) => Some(*rows),
                    _ => None,
                };
                let bytes = match rows {
                    Some(rows) => Some(rows * 4.0),
                    None => array_bytes(&result),
                };
                if let Some(bytes) = bytes {
                    if bytes > MAX_ARRAY_BYTES {
                        self.error(t.span.start, &array_too_large(&result, bytes), None);
                        return recovery();
                    }
                }
                result
            }

            Type::Composite(t) => {
                // (u32) is u32: parentheses around one type only group it.
                let inner = ungrouped_type(ty);
                if inner.id() != ty.id() {
                    return self.resolve_type(&inner);
                }
                let mut fields = Vec::with_capacity(t.fields.len());
                for f in &t.fields {
                    let resolved = self.resolve_type(&f.ty);
                    fields.push(self.declared_field(f, &resolved));
                }
                tuple(fields)
            }

            Type::ComptimeInt(t) => comptime_int(t.value.clone(), false),

            Type::ComptimeFloat(t) => comptime_float(t.value),

            Type::Ref(t) => {
                // Record reference to type: the module's, whatever is in scope
                self.record_reference(&t.name, t.span.start, false, None);

                let sym = self.module_scope.get(&t.name);
                match sym.as_deref() {
                    Some(Symbol::Type { ty, .. }) => {
                        // Wrap with named to preserve the alias/unique name
                        return named(&t.name, ty.get());
                    }
                    Some(Symbol::TypeFunc(_)) => {
                        // Where its declaration has an error, or a type wanted the name,
                        // that one error is all there is to say.
                        if let Some(problem) = said(self.type_func_problem(&TypeUse::Ref(t.clone()))) {
                            self.error(t.span.start, &problem, None);
                        }
                        return recovery();
                    }
                    _ => {}
                }
                // A variant is a value of its enum, which is the type
                let variant_of: Option<String> = match sym.as_deref() {
                    Some(Symbol::Variant { ty, .. }) => Some(type_to_string(&ty.get())),
                    _ => self.variant_names.get(&t.name).map(|of| of.to_string()),
                };
                if let Some(variant_of) = variant_of {
                    self.error(t.span.start, &format!("'{}' is a variant of {variant_of}, not a type: write {variant_of}", t.name), None);
                    return recovery();
                }
                // Check if this is a forward reference to a type being defined
                if self.pending_type_names.contains(&t.name) {
                    let reference = forward_ref(&t.name);
                    self.forward_refs.entry(t.name.clone()).or_default().push(reference.clone());
                    return reference;
                }
                let hint = match said(self.find_similar(&t.name, false)) {
                    Some(similar) => format!(" — did you mean '{similar}'?"),
                    None => String::new(),
                };
                // A refused type: what its values are used for says nothing more
                self.error(t.span.start, &format!("unknown type '{}'{hint}", t.name), None);
                recovery()
            }

            Type::Func(t) => {
                // Function type: input -> output
                let params = self.type_to_fields(&t.input, false, false);
                let returns = self.type_to_fields(&t.output, false, true);
                let made = func(params.clone(), returns.clone());
                // One too large to write out has that error (resolveType).
                if type_parts_known(&made, None, false, &mut self.table.parts_known.borrow_mut()) <= MAX_TYPE_PARTS {
                    self.check_signature_size(&t.input, &params, &t.output, &returns);
                }
                made
            }

            Type::Apply(t) => {
                self.recount_grown_types();
                self.apply_type_func(t)
            }

            // Not wrapped in named(): messages then print the argument (f64), not
            // the parameter (T).
            Type::Bound(t) => t.ty.clone(),

            Type::TypeType(t) => {
                self.error(t.span.start, "a parameter of type 'type' must be comptime: write 'comptime T: type'", None);
                recovery()
            }

            Type::Host(t) => {
                self.error(t.span.start, "'host' declares a host reference type: write 'type Canvas = host' and use Canvas", None);
                recovery()
            }

            Type::Optional(t) => {
                // ?Canvas is the host type the name stands for, as one that may be
                // null. A name declared further down is known by its declaration.
                // ?P for a name of a pointer or a slice is that pointer or slice made
                // optional, as ?*T and ?[]T are where they are written, and so is ?T
                // for a type parameter given one.
                let inner = self.resolve_type(&t.ty);
                if is_recovery(&inner) {
                    return recovery();
                }
                let u = unwrap(&inner);
                let host = if u.kind() == "host" { Some(u.clone()) } else { self.host_declared(&t.ty, &mut IndexSet::default()) };
                if let Some(host) = host.as_deref().and_then(ResolvedType::as_host) {
                    return host_ref(&host.name, true);
                }
                if matches!(&*u, ResolvedType::Pointer(_) | ResolvedType::Slice(_)) {
                    return optional_of(&inner);
                }
                let shown = if u.kind() == "forward_ref" { type_text(&t.ty) } else { type_to_string(&inner) };
                self.error(t.span.start, &format!("cannot make {shown} optional: only a pointer, a slice or a host reference has a none"), None);
                recovery()
            }
        }
    }

    // The host type a type as written names, through the module's type
    // declarations as written, or null: what a name declared further down
    // stands for, before it is resolved.
    // checker.ts:5569
    pub(crate) fn host_declared(&mut self, ty: &Type, seen: &mut IndexSet<Str>) -> Option<Ty> {
        let t = ungrouped_type(ty);
        let Type::Ref(named) = &t else { return None };
        if seen.contains(&named.name) {
            return None;
        }
        seen.insert(named.name.clone());
        let body = self.type_bodies.get(&named.name)?.clone();
        if matches!(ungrouped_type(&body), Type::Host(_)) {
            Some(host_ref(&named.name, false))
        } else {
            self.host_declared(&body, seen)
        }
    }

    // The number a length or a bound is written as: any compile-time constant,
    // computed exactly, as no type (a u32's `/` and `>>` would take wrapped
    // operands). Null, with the error reported, for anything else.
    // checker.ts:5581
    pub(crate) fn type_number(&mut self, expr: &Expr, what: &str) -> Option<BigInt> {
        // The value of a refused def has its error at the def.
        if self.refused_def_use(&ExprOrType::Expr(ungrouped(expr))) {
            return None;
        }
        self.collect_defs_in(expr);
        // A typed constant is what it is in any expression: 300:u8 is an error,
        // and ~0:u8 is 255 (see comptimeValue).
        let before = self.errors_reported;
        self.infer_float_annotations(expr);
        for annotated in annotations_of(expr) {
            let annotated = Expr::Annotation(annotated);
            if self.eval_comptime_expr(&annotated, false).is_some() {
                self.infer_expr(&annotated);
            }
        }
        if self.errors_reported > before {
            return None;
        }
        match self.eval_comptime_expr(expr, false) {
            Some(ComptimeValue::Int { value }) => return Some(value),
            Some(ComptimeValue::Float { value, .. }) => {
                self.error(expr.span().start, &format!("{what} must be an integer: it is float({})", js_number(value)), None);
                return None;
            }
            Some(ComptimeValue::Bool { .. }) => {
                self.error(expr.span().start, &format!("{what} must be an integer: it is bool"), None);
                return None;
            }
            _ => {}
        }
        // A name nothing declares is the error of any expression, said once: a
        // signature is resolved where it is collected and again where its
        // function is checked.
        // A name the module declares further down is no unknown one. A variant
        // of an enum left out is a refused value: the clash is its one error,
        // and what else is wrong is said.
        if self.names_left_out(&ExprOrType::Expr(expr.clone())) && self.constant_besides_left_out(expr) {
            return None;
        }
        let mut unknown: Option<P<IdentExpr>> = None;
        for name in unknown_names_of(expr) {
            if self.lookup(&name.name).is_none()
                && !self.is_left_out(&name.name)
                && !self.signature_names.as_ref().is_some_and(|names| names.contains_key(&name.name))
                && !self.value_names.contains(&name.name)
            {
                unknown = Some(name);
                break;
            }
        }
        if let Some(unknown) = unknown {
            if !self.unknown_in_types.contains(&unknown.span.start) {
                let message = self.unknown_identifier(&unknown.name, true);
                self.error(unknown.span.start, &message, None);
            }
            self.unknown_in_types.insert(unknown.span.start);
            return None;
        }
        if self.besides_left_out(expr, |c| c.divides_by_zero(&AnyNode::from(expr))) {
            self.error(expr.span().start, &format!("{what} divides by zero"), None);
            return None;
        }
        let name = ungrouped(expr);
        let hint = match &name {
            Expr::Ident(ident)
                if self.signature_names.as_ref().and_then(|names| names.get(&ident.name)) == Some(&SigName::Param)
                    || self.lookup(&ident.name).is_some_and(|sym| matches!(&*sym, Symbol::Param { .. })) =>
            {
                format!(": '{0}' is a parameter; to give it at compile time, write comptime {0}: u32", ident.name)
            }
            _ => String::new(),
        };
        self.error(expr.span().start, &format!("{what} must be a compile-time constant{hint}"), None);
        None
    }

    // A number written with a float type that is no integer constant (a def's
    // value put in where its name is written, `(1 / 0):f64` for `def m: f64 =
    // 1 / 0`) is its value in that type, as at the def (collectDef): it is
    // inferred, so that it is evaluated as that float (infinity).
    // checker.ts:5628
    pub(crate) fn infer_float_annotations(&mut self, expr: &Expr) {
        for annotated in annotations_of(expr) {
            let whole = Expr::Annotation(annotated.clone());
            if self.expr_types.contains_key(&annotated.id) || self.eval_comptime_expr(&whole, false).is_some() {
                continue;
            }
            if self.attempt(None, |c| is_float(&unwrap(&c.resolve_type(&annotated.ty)))) {
                self.attempt(None, |c| c.infer_expr(&whole));
            }
        }
    }

    // Whether a constant is none because it divides by zero: 64 / n with n = 0
    // checker.ts:5639
    pub(crate) fn divides_by_zero(&mut self, expr: &AnyNode) -> bool {
        match expr {
            AnyNode::List(items) => return items.iter().any(|e| self.divides_by_zero(e)),
            AnyNode::SizeofExpr(_) => return false,
            AnyNode::BinaryExpr(n) if n.op == BinaryOp::Div || n.op == BinaryOp::Rem => {
                let divisor = self.eval_comptime_expr(&n.right, false);
                if matches!(&divisor, Some(ComptimeValue::Int { value }) if value.is_zero()) && self.eval_comptime_expr(&n.left, false).is_some() {
                    return true;
                }
            }
            _ => {}
        }
        expr.entries().into_iter().any(|(_, value)| self.divides_by_zero(&value))
    }

    // A def can size a type wherever it is declared: one a type names before
    // its declaration is collected there, ahead of its turn.
    // checker.ts:5653
    pub(crate) fn collect_defs_in(&mut self, expr: &Expr) {
        if !Rc::ptr_eq(&self.current_scope, &self.module_scope) && self.signature_names.is_none() {
            return;
        }
        for name in unknown_names_of(expr) {
            let Some(decl) = self.def_decls.get(&name.name).cloned() else { continue };
            if self.collected_defs.contains(&decl.id) || self.lookup(&name.name).is_some() {
                continue;
            }
            let scope = std::mem::replace(&mut self.current_scope, self.module_scope.clone());
            self.collect_def(&decl);
            self.current_scope = scope;
        }
    }
}
