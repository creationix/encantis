//! checker.ts lines 7990–10389: `builtin_operand_type` … `in_arm`. See `checker/mod.rs` for the rules.

#![allow(dead_code, unused_variables, unused_imports, clippy::too_many_arguments)]

use std::cell::RefCell;
use crate::hash::HashSet;
use std::rc::Rc;

use crate::hash::{IndexMap, IndexSet};
use num_bigint::BigInt;
use num_traits::{FromPrimitive, One, Signed, ToPrimitive, Zero};

use super::free::*;
use super::*;
use crate::ast::*;
use crate::ast_any::{AnyNode, ExprOrType};
use crate::types::*;
use crate::utils::{bigint_to_number, byte_offset, js_number, utf16_len};

// JavaScript's `BigInt(n)` of a whole number
fn big(n: f64) -> BigInt {
    BigInt::from_f64(n).unwrap_or_default()
}

fn bool_type() -> Ty {
    primitive(PrimitiveName::Bool, None)
}

fn body_of(body: &FuncBody) -> ArmBody {
    ArmBody::Body(body.clone())
}

// `body.span.start` of `AST.FuncBody | AST.Expr`
fn arm_body_start(body: &ArmBody) -> Offset {
    match body {
        ArmBody::Body(b) => b.span().start,
        ArmBody::Expr(e) => e.span().start,
    }
}

// `t.kind === 'comptime_int' && t.value === 0n` of the type a name is for
fn is_zero_constant(ty: &Ty) -> bool {
    matches!(&*unwrap(ty), ResolvedType::ComptimeInt(c) if c.value.is_zero())
}

// The string literal an operand is, through parentheses and annotations (inferBinary)
fn string_operand(operand: &Expr) -> Option<P<LiteralExpr>> {
    let mut e = ungrouped(operand);
    loop {
        let next = match &e {
            Expr::Annotation(a) => ungrouped(&a.expr),
            _ => break,
        };
        e = next;
    }
    match &e {
        Expr::Literal(l) if matches!(l.value, LiteralValue::String { .. }) => Some(l.clone()),
        _ => None,
    }
}

// `[e.thenBranch, ...e.elifs.map((elif) => elif.thenBranch), e.else_]`
fn if_bodies(e: &P<IfExpr>) -> Vec<Option<ArmBody>> {
    let mut bodies = vec![Some(body_of(&e.then_branch))];
    bodies.extend(e.elifs.iter().map(|elif| Some(body_of(&elif.then_branch))));
    bodies.push(e.else_.as_ref().map(body_of));
    bodies
}

// What variantPattern gives for a refused pattern
fn no_variant(index: Option<usize>, unknown: bool) -> VariantPattern {
    VariantPattern { index, bindings: None, unknown }
}

// `sizes?.[0]`
fn first_size(sizes: &Option<Vec<ArraySize>>) -> Option<ArraySize> {
    sizes.as_ref().and_then(|sizes| sizes.first().copied())
}

impl CheckContext {
    // Types the operands of a numeric builtin together, the way a binary operator
    // types its own: typed operands meet at the wider type, and a literal takes
    // that type wherever it stands, so max(1.0, x) is max(x, 1.0). With only
    // literals it's their default type. A builtin that computes in one type
    // only (mul_hi) gives it as `fixed`: every operand has to widen to it.
    // A narrower operand is marked to be widened like any other value (coerce).
    // Records the type the builtin computes in for codegen and returns the type
    // of its result, for a builtin that returns one of its operands.
    // checker.ts:7990
    pub(crate) fn builtin_operand_type(&mut self, expr: &P<CallExpr>, name: &str, args: &[Expr], kind: OperandKind, fixed: Option<&Ty>) -> Ty {
        let accepts: fn(&Ty) -> bool = match kind {
            OperandKind::Float => is_float,
            OperandKind::Integer => is_integer,
            OperandKind::Numeric => is_numeric,
        };
        let wanted = match kind {
            OperandKind::Float => "a float type",
            OperandKind::Integer => "an integer type",
            OperandKind::Numeric => "a numeric type",
        };
        // What checking goes on with after an operand of the wrong kind: a refused
        // value, which what the call is used for says nothing more of
        let fallback = recovery();
        let types: Vec<Ty> = args.iter().map(|arg| self.infer_expr(arg)).collect();
        // Inference types an `if` or a `match` from all of its arms, and leaves it
        // without a type when one of them has no value. Checking it against the
        // type of the other operands is what says which arm that is.
        let branching: Vec<bool> = args.iter().map(|arg| matches!(arg, Expr::If(_) | Expr::Match(_))).collect();
        // An operand that takes its type from the others: a constant, and a
        // branching one that inference left without a type.
        let has_typed = fixed.is_some() || types.iter().any(|t| !is_comptime(t) && accepts(t));
        let from_others: Vec<bool> = types.iter().enumerate().map(|(i, t)| is_comptime(t) || (has_typed && branching[i] && t.is_void())).collect();

        let mut common: Option<Ty> = fixed.cloned();
        for (i, ty) in types.iter().enumerate() {
            if from_others[i] {
                continue;
            }
            if !accepts(ty) {
                self.error(args[i].span().start, &format!("{name} requires {wanted}, got {}", type_to_string(ty)), None);
                return fallback;
            }
            let plain = strip_max(ty);
            let replace = match &common {
                None => true,
                Some(c) => fixed.is_none() && !type_assignable(c, &plain) && type_assignable(&plain, c),
            };
            if replace {
                common = Some(plain);
            } else if let Some(c) = &common {
                if !type_assignable(c, &plain) {
                    self.error(args[i].span().start, &format!("{name}: cannot assign {} to {}", type_to_string(ty), type_to_string(c)), None);
                    return c.clone();
                }
            }
        }
        let common = match common {
            Some(common) => common,
            None => {
                let float_literal = types.iter().find(|t| matches!(&***t, ResolvedType::ComptimeFloat(_))).cloned();
                if let (Some(float_literal), OperandKind::Integer) = (&float_literal, kind) {
                    self.error(args[0].span().start, &format!("{name} requires {wanted}, got {}", type_to_string(float_literal)), None);
                    return fallback;
                }
                // The default type is the configured one (TypecheckOptions). Integers
                // too big for an i32 are an i64 whichever that is.
                let sized = self.unify_types(&types);
                if float_literal.is_some() || kind == OperandKind::Float {
                    concretize_type(&comptime_float(0.0), &self.options)
                } else if type_equals(&sized, &primitive(PrimitiveName::I32, None)) {
                    concretize_type(&comptime_int(BigInt::zero(), false), &self.options)
                } else {
                    sized
                }
            }
        };
        for (i, ty) in types.iter().enumerate() {
            if from_others[i] {
                self.check_expr(&args[i], &common, Some(name));
            } else {
                self.coerce(&args[i], ty, &common, &format!("{name}: "));
            }
        }
        self.types.insert(type_key(expr.span.start, "BuiltinCall"), common.clone());

        // A result that is one of the operands is in a range when they all are: the
        // widest of their ranges. A literal only has to fit the type to be an
        // operand, but has to be inside that range for the result to be. Only a
        // constant whose value is known counts as one, and a branching operand
        // never does: no one arm's value or range speaks for the others.
        let ranges: Vec<f64> = types.iter().filter_map(|t| t.as_primitive().and_then(|p| p.max)).collect();
        let ResolvedType::Primitive(common_primitive) = &*common else { return common };
        if ranges.is_empty() {
            return common;
        }
        let widest = ranges.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let mut in_range = true;
        for (i, t) in types.iter().enumerate() {
            let ok = if branching[i] {
                false
            } else if let ResolvedType::Primitive(p) = &**t {
                p.max.is_some()
            } else {
                let constant = if is_comptime(t) { self.eval_comptime_expr(&args[i], false) } else { None };
                matches!(&constant, Some(ComptimeValue::Int { value }) if !value.is_negative() && *value < big(widest))
            };
            if !ok {
                in_range = false;
                break;
            }
        }
        if in_range {
            primitive(common_primitive.name, Some(widest))
        } else {
            common.clone()
        }
    }

    // checker.ts:8063
    pub(crate) fn infer_binary(&mut self, expr: &P<BinaryExpr>) -> Ty {
        let left_type = self.infer_expr(&expr.left);
        let right_type = self.infer_expr(&expr.right);
        let op = expr.op.as_str();
        if is_recovery(&left_type) || is_recovery(&right_type) {
            // The other operand of && or || is still a condition of its own.
            if op == "&&" || op == "||" {
                if !is_recovery(&left_type) {
                    self.require_bool(&expr.left, &left_type, &format!("operand of '{op}'"));
                }
                if !is_recovery(&right_type) {
                    self.require_bool(&expr.right, &right_type, &format!("operand of '{op}'"));
                }
            }
            return if ["==", "!=", "<", ">", "<=", ">=", "&&", "||"].contains(&op) { bool_type() } else { recovery() };
        }

        if op == "&&" || op == "||" {
            self.require_bool(&expr.left, &left_type, &format!("operand of '{op}'"));
            self.require_bool(&expr.right, &right_type, &format!("operand of '{op}'"));
            return bool_type();
        }

        let left = unwrap(&left_type);
        let right = unwrap(&right_type);
        let comparison = COMPARISON_OPS.contains(&op);
        // The type the expression keeps when its operands are rejected: the wider
        // operand's, which is the likeliest to let checking go on without a
        // second error.
        let wider = (is_float(&right) && !is_float(&left)) || byte_size(&right).unwrap_or(0.0) > byte_size(&left).unwrap_or(0.0);
        let fallback = if comparison { bool_type() } else { strip_max(if wider { &right_type } else { &left_type }) };

        // A string is bytes in memory, never a character: next to a number its
        // value would be its address. A character is written in single quotes.
        let is_address = |t: &Ty| matches!(&**t, ResolvedType::Pointer(_) | ResolvedType::Func(_) | ResolvedType::Slice(_));
        let left_string = string_operand(&expr.left);
        let right_string = string_operand(&expr.right);
        let lone = if left_string.is_some() && right_string.is_none() && !is_address(&right) {
            left_string.clone()
        } else if right_string.is_some() && left_string.is_none() && !is_address(&left) {
            right_string.clone()
        } else {
            None
        };
        if let Some(lone) = &lone {
            if let LiteralValue::String { bytes } = &lone.value {
                let shown = |operand: &Option<P<LiteralExpr>>, ty: &Ty| {
                    if operand.as_ref().is_some_and(|s| s.id == lone.id) {
                        "a string".to_string()
                    } else {
                        type_to_string(ty)
                    }
                };
                let message = format!(
                    "'{op}' cannot be applied to {} and {} — {}",
                    shown(&left_string, &left_type),
                    shown(&right_string, &right_type),
                    not_a_character(bytes)
                );
                self.error(expr.span.start, &message, None);
                return if comparison { bool_type() } else { recovery() };
            }
        }
        // ...and a single-quoted literal is codepoints, never a string: compared
        // with an address it would be taken for one.
        let quoted = if comparison && is_address(&right) {
            quoted_codepoints(&expr.left)
        } else if comparison && is_address(&left) {
            quoted_codepoints(&expr.right)
        } else {
            None
        };
        if let Some(quoted) = &quoted {
            let shown = |operand: &Expr, ty: &Ty| if quoted_codepoints(operand).is_some() { spell_codepoints(quoted, '\'') } else { type_to_string(ty) };
            let message = format!(
                "'{op}' cannot be applied to {} and {} — {}",
                shown(&expr.left, &left_type),
                shown(&expr.right, &right_type),
                not_a_string(quoted)
            );
            self.error(expr.span.start, &message, None);
            return bool_type();
        }

        // Two values of one enum whose every variant is a unit variant are
        // compared by their tags, for equality only.
        if op == "==" || op == "!=" {
            if let (ResolvedType::Enum(l), ResolvedType::Enum(_)) = (&*left, &*right) {
                if type_equals(&left, &right) {
                    if l.variants.iter().all(|v| v.fields.is_none()) {
                        return bool_type();
                    }
                    self.error(
                        expr.span.start,
                        &format!("{}: an enum with a payload is compared with match or if let", no_operator(op, &left_type, &right_type)),
                        None,
                    );
                    return bool_type();
                }
            }
        }

        if !is_scalar(&left) || !is_scalar(&right) {
            // An operator refused on a struct, an enum or an address is a refused
            // value: what it is used for says nothing more. A comparison is a bool.
            let before = self.errors_reported;
            self.check_address_operands(expr, &left_type, &right_type);
            return if self.errors_reported > before && !comparison { recovery() } else { fallback };
        }

        // An arithmetic, bitwise or shift operator refused on a bool or a float
        // is a refused value too; a comparison is a bool whatever it compares.
        let problem = operand_problem(op, &left_type).or_else(|| operand_problem(op, &right_type));
        if let Some(problem) = problem {
            self.error(expr.span.start, &problem, None);
            return if comparison { fallback } else { recovery() };
        }

        // Arithmetic with a comptime constant propagates ranges:
        //   u32#4 + 4 → u32#8    (max value: 3+4=7, so <8)
        // For +: u32#N + K → u32#(N+K)      max val is (N-1)+K, so < N+K
        // For *: u32#N * K → u32#((N-1)*K+1) max val is (N-1)*K, so < (N-1)*K+1
        // For an unsigned value and a constant K >= 0:
        //   x & K  → max value K          x % K → max value K-1 (K > 0)
        //   x >> K → max value (max >> K), where max is the range or the type's width
        // The bound comes from the constant's own value. An if or match of
        // constants has a constant type but no one value: no range from that.
        // (computeRange is operator_range with this expression's operator.)

        // Two constants: the operands take the result's type, so that 1.0 + 2 is
        // a float addition and 5000000000 + 1 a 64-bit one, whatever type the
        // context then gives the whole expression.
        if is_comptime_number(&left) && is_comptime_number(&right) {
            if comparison {
                let ty = if matches!(&*left, ResolvedType::ComptimeFloat(_)) || matches!(&*right, ResolvedType::ComptimeFloat(_)) {
                    self.concretize(&comptime_float(0.0))
                } else {
                    self.unify_types(&[left.clone(), right.clone()])
                };
                self.coerce(&expr.left, &left_type, &ty, "");
                self.coerce(&expr.right, &right_type, &ty, "");
                return bool_type();
            }
            let result = self.constant_result(expr, &left, &right);
            self.type_constant(&expr.left, &result, &left_type, true);
            self.type_constant(&expr.right, &result, &right_type, true);
            return result;
        }

        if SHIFT_OPS.contains(&op) {
            // 1 << n has n's type.
            if matches!(&*left, ResolvedType::ComptimeInt(_)) {
                let ty = strip_max(&right_type);
                self.coerce(&expr.left, &left_type, &ty, "");
                return ty;
            }
            if matches!(&*right, ResolvedType::ComptimeInt(_)) {
                self.coerce(&expr.right, &right_type, &strip_max(&left_type), "");
                return self.operator_range(op, &left_type, &expr.right, true);
            }
            // The count keeps its own type: only its low bits matter. The value is
            // shifted in its own type too, unless the count is wider: then in the
            // count's width, with the value's sign (u8 << u32 is a 32-bit shift).
            // A rotation is always within the value's own width.
            let width = byte_size(&right).unwrap_or(0.0);
            let rotation = op == "<<<" || op == ">>>";
            if rotation || width <= byte_size(&left).unwrap_or(0.0) {
                return strip_max(&left_type);
            }
            let name = format!("{}{}", if is_signed(&left) { 'i' } else { 'u' }, js_number(width * 8.0));
            let ty = primitive(PrimitiveName::from_name(&name).expect("the width of an integer type"), None);
            self.coerce(&expr.left, &left_type, &ty, "");
            return ty;
        }

        // A constant takes the other operand's plain type: comparing a u32#8 with
        // a literal, or x % 12, shouldn't need the literal to be below the range.
        if is_comptime_number(&left) || is_comptime_number(&right) {
            let constant_on_right = is_comptime_number(&right);
            let constant = if constant_on_right { right.clone() } else { left.clone() };
            let (constant_expr, other_expr) = if constant_on_right { (&expr.right, &expr.left) } else { (&expr.left, &expr.right) };
            let other_type = if constant_on_right { left_type.clone() } else { right_type.clone() };
            // A float constant next to an integer is a float operation, when the
            // integer widens to the default float: n * 1.5 with an i32 n is an f64.
            let float = self.concretize(&comptime_float(0.0));
            if matches!(&*constant, ResolvedType::ComptimeFloat(_)) && is_integer(&other_type) && type_assignable(&float, &strip_max(&other_type)) {
                self.coerce(constant_expr, &constant, &float, "");
                self.coerce(other_expr, &other_type, &float, "");
                return if comparison { bool_type() } else { float };
            }
            self.coerce(constant_expr, &constant, &strip_max(&other_type), "");
            if comparison {
                return bool_type();
            }
            return if matches!(&*constant, ResolvedType::ComptimeInt(_)) {
                self.operator_range(op, &other_type, constant_expr, constant_on_right)
            } else {
                strip_max(&other_type)
            };
        }

        // Two values: the narrower one widens to the other's type. Types neither
        // of which holds the other (i32 and u32, i32 and f32) need a cast.
        let plain_left = strip_max(&left_type);
        let plain_right = strip_max(&right_type);
        let ty = if type_equals(&unwrap(&plain_left), &unwrap(&plain_right)) || type_assignable(&plain_left, &plain_right) {
            plain_left
        } else if type_assignable(&plain_right, &plain_left) {
            plain_right
        } else {
            self.error(
                expr.span.start,
                &format!("mismatched operands for '{op}': {} and {} (cast one side explicitly)", type_to_string(&left_type), type_to_string(&right_type)),
                None,
            );
            return fallback;
        };
        self.coerce(&expr.left, &left_type, &ty, "");
        self.coerce(&expr.right, &right_type, &ty, "");
        if comparison {
            bool_type()
        } else {
            ty
        }
    }

    // The range of `base op constant` (or `constant op base`) for an unsigned
    // base and a constant K >= 0, as described in inferBinary; the plain type
    // when there is none.
    // checker.ts:8237
    pub(crate) fn operator_range(&mut self, op: &str, base: &Ty, constant: &Expr, constant_on_right: bool) -> Ty {
        let value = self.eval_comptime_expr(constant, false);
        let (ResolvedType::Primitive(p), Some(ComptimeValue::Int { value: operand })) = (&**base, &value) else { return strip_max(base) };
        if operand.is_negative() {
            return strip_max(base);
        }
        let limit = |bound: BigInt| -> Ty {
            let current = match p.max {
                Some(max) => Some(big(max)),
                None => unsigned_limit(base),
            };
            let next = match current {
                Some(current) if current < bound => current,
                _ => bound,
            };
            if next <= big(MAX_SAFE_INTEGER) {
                primitive(p.name, Some(bigint_to_number(&next)))
            } else {
                strip_max(base)
            }
        };
        if is_unsigned_name(p.name.as_str()) {
            if op == "&" {
                return limit(operand + BigInt::one());
            }
            if op == "%" && constant_on_right && operand.is_positive() {
                return limit(operand.clone());
            }
            if op == ">>" && constant_on_right {
                // The count as the shift takes it: modulo the width it's done in.
                let max = match p.max {
                    Some(max) => Some(big(max)),
                    None => unsigned_limit(base),
                };
                let width = shift_width(Some(base));
                if let (Some(max), Some(width)) = (max, width) {
                    if width != 0 {
                        let count = (operand & BigInt::from(width - 1)).to_u32().unwrap_or(0);
                        return limit(((max - BigInt::one()) >> count) + BigInt::one());
                    }
                }
            }
        }
        let Some(max) = p.max else { return strip_max(base) };
        if op == "+" {
            return primitive(p.name, Some(max + bigint_to_number(operand)));
        }
        if op == "*" && operand.is_positive() {
            return primitive(p.name, Some((max - 1.0) * bigint_to_number(operand) + 1.0));
        }
        strip_max(base)
    }

    // The type of a constant operator expression: its value when that can be
    // computed, so that the context can check it fits. An operand further from
    // zero stands in for it, so that the type the expression defaults to holds
    // its operands too: 5000000000 - 4999999999 is an i64 subtraction.
    // checker.ts:8266
    pub(crate) fn constant_result(&mut self, expr: &P<BinaryExpr>, left: &Ty, right: &Ty) -> Ty {
        let op = expr.op.as_str();
        if let (ResolvedType::ComptimeInt(l), ResolvedType::ComptimeInt(r)) = (&**left, &**right) {
            let value = self.eval_comptime_expr(&Expr::Binary(expr.clone()), false);
            // Bitwise operators and shifts keep a bit pattern one: ~0 << 4, ~3 | 1.
            let bits = (l.bits || r.bits) && (BITWISE_OPS.contains(&op) || SHIFT_OPS.contains(&op));
            let result = match value {
                Some(ComptimeValue::Int { value }) => comptime_int(value, bits),
                _ => left.clone(),
            };
            return [left, right].into_iter().fold(result, |widest, t| if magnitude(t) > magnitude(&widest) { t.clone() } else { widest });
        }
        let number = |t: &Ty| match &**t {
            ResolvedType::ComptimeInt(c) => bigint_to_number(&c.value),
            ResolvedType::ComptimeFloat(c) => c.value,
            _ => 0.0,
        };
        let l = number(left);
        let r = number(right);
        match op {
            "+" => comptime_float(l + r),
            "-" => comptime_float(l - r),
            "*" => comptime_float(l * r),
            "/" => comptime_float(l / r),
            _ => comptime_float(l),
        }
    }

    // An operator with a pointer operand works on addresses, which are 32 bits:
    // the other operand is a pointer too, or an integer no wider than that.
    // checker.ts:8288
    pub(crate) fn check_address_operands(&mut self, expr: &P<BinaryExpr>, left_type: &Ty, right_type: &Ty) {
        let op = expr.op.as_str();
        // A function value held in a variable is a number of its own to compare
        // (f == g); a function's name has none.
        let named = match self.function_named(&expr.left) {
            Some(named) => Some(named),
            None => self.function_named(&expr.right),
        };
        if let Some(named) = named {
            self.error(
                expr.span.start,
                &format!("{}: '{named}' is a function, which has no run-time value yet", no_operator(op, left_type, right_type)),
                None,
            );
            return;
        }
        // An optional host reference may be none, written 0: it is compared
        // with 0, and only for equality, as an optional pointer is, and with
        // nothing else. A plain one is never null.
        let host = |ty: &Ty| matches!(&*unwrap(ty), ResolvedType::Host(_));
        // A constant met by an optional one asks the null question, and is
        // answered only for the literal 0 (0 + 0 and 1 - 1 are no none).
        let constant = |ty: &Ty| matches!(&*unwrap(ty), ResolvedType::ComptimeInt(_));
        let optional = |ty: &Ty| matches!(&*unwrap(ty), ResolvedType::Host(h) if h.optional);
        let asked = (optional(left_type) && constant(right_type))
            || (constant(left_type) && optional(right_type))
            || (host(left_type) && is_zero_constant(right_type))
            || (is_zero_constant(left_type) && host(right_type));
        if asked && (op == "==" || op == "!=") {
            let reference = unwrap(if host(left_type) { left_type } else { right_type });
            let zero = if host(left_type) { &expr.right } else { &expr.left };
            let said = format!("'{op}' cannot be applied to {} and {}", type_to_string(left_type), type_to_string(right_type));
            if !reference.as_host().is_some_and(|h| h.optional) {
                self.error(expr.span.start, &format!("{said}: {}", never_null(&reference)), None);
            } else if !self.written_zero(zero) {
                self.error(expr.span.start, &format!("{said}: {}", none_is_written(&reference)), None);
            }
            return;
        }
        // An optional slice is none where its pointer is 0: it is compared with
        // 0, and only for equality, as an optional pointer is.
        let optional_slice = |ty: &Ty| matches!(&*unwrap(ty), ResolvedType::Slice(s) if s.optional);
        let none = if optional_slice(left_type) && is_zero_constant(right_type) {
            Some((&expr.right, right_type))
        } else if is_zero_constant(left_type) && optional_slice(right_type) {
            Some((&expr.left, left_type))
        } else {
            None
        };
        if let Some((none, none_type)) = none {
            if op == "==" || op == "!=" {
                self.coerce(none, none_type, &primitive(PrimitiveName::U32, None), "");
                return;
            }
        }
        // Optional pointers compare (with 0 too), but moving one would make a
        // pointer of none.
        let moved = !COMPARISON_OPS.contains(&op);
        let left = if moved { self.resolved_first(expr.span.start, left_type, |_| format!("use '{op}' on")) } else { left_type.clone() };
        let right = if moved { self.resolved_first(expr.span.start, right_type, |_| format!("use '{op}' on")) } else { right_type.clone() };
        let left_ok = self.address_operand(&expr.left, &left);
        let right_ok = self.address_operand(&expr.right, &right);
        if !left_ok || !right_ok {
            let notes = self.row_note(expr.span.start, left_type, right_type);
            self.error(expr.span.start, &no_operator(op, left_type, right_type), notes);
        }
    }

    // `check` of checkAddressOperands: whether an operand is one an address
    // operator takes, a constant taking the type of an address
    fn address_operand(&mut self, operand: &Expr, ty: &Ty) -> bool {
        let t = unwrap(ty);
        match &*t {
            ResolvedType::Pointer(_) | ResolvedType::Func(_) => true,
            ResolvedType::ComptimeInt(_) => {
                self.coerce(operand, ty, &address_type(&t), "");
                true
            }
            _ => is_integer(&t) && byte_size(&t).unwrap_or(8.0) <= 4.0,
        }
    }

    // The name of the function `expr` is, where a function is named in place
    // of a value. A function has no run-time value yet (3.4): what it compiles
    // to is a wasm funcref, which is no number and no address.
    // checker.ts:8359
    pub(crate) fn function_named(&mut self, expr: &Expr) -> Option<String> {
        let named = ungrouped(expr);
        let Expr::Ident(named) = &named else { return None };
        let sym = self.lookup(&named.name)?;
        // A nested function written as a value was refused already (N39)
        match &*sym {
            Symbol::Func(f) if f.alias.is_none() && f.nested().is_none() => Some(declared_name(&named.name)),
            _ => None,
        }
    }

    // Whether a constant is none as it is written: the literal 0 (-0 is one,
    // written with its sign), also in parentheses, or as each value of an if
    // (an if let and an elif let among its branches too) or a match. Nothing
    // computed is (0 + 0, -(0), "".len), whatever its value. A def's name is
    // its value written there, and a value parameter's is the
    // number its call gave (8.7), before this is asked: `def z = 0` and a
    // parameter given 0 are the literal 0 here, `def z = 0 + 0` is 0 + 0.
    // checker.ts:8374
    pub(crate) fn written_zero(&mut self, expr: &Expr) -> bool {
        let e = ungrouped(expr);
        match &e {
            Expr::Literal(l) => matches!(&l.value, LiteralValue::Int { value, .. } if value.is_zero()),
            Expr::If(i) => {
                if i.else_.is_none() {
                    return false;
                }
                let bodies: Vec<ArmBody> = if_bodies(i).into_iter().flatten().collect();
                for body in &bodies {
                    if !(body_exits(body, &self.exhaustive) || self.branch_zero(body)) {
                        return false;
                    }
                }
                true
            }
            Expr::Match(m) => {
                for arm in &m.arms {
                    if !(body_exits(&arm.body, &self.exhaustive) || self.branch_zero(&arm.body)) {
                        return false;
                    }
                }
                true
            }
            _ => false,
        }
    }

    // checker.ts:8391
    pub(crate) fn branch_zero(&mut self, body: &ArmBody) -> bool {
        match body_value(body) {
            Some(value) => self.written_zero(&value),
            None => false,
        }
    }

    // What is wrong with a cast, if anything. A function's name cast to a
    // number or an address (f as u32) has no value to cast.
    // checker.ts:8398
    pub(crate) fn cast_problem_of(&mut self, operand: &Expr, from: &Ty, to: &Ty) -> Option<String> {
        // A refused value, or a type that did not resolve, has its error.
        if is_recovery(from) || is_recovery(to) {
            return None;
        }
        // A host reference is no number and no address: nothing converts to or
        // from one, and one host type is not another. 0 is an optional one's
        // none, and a plain one widens to its optional.
        let from_host = unwrap(from);
        let to_host = unwrap(to);
        let host = if from_host.as_host().is_some() {
            Some(from_host.clone())
        } else if to_host.as_host().is_some() {
            Some(to_host.clone())
        } else {
            None
        };
        let fits = to_host.as_host().is_some() && type_assignable(to, from);
        let from_constant = matches!(&*from_host, ResolvedType::ComptimeInt(_));
        if host.is_some() && to_host.as_host().is_some_and(|h| h.optional) && from_constant && !self.written_zero(operand) {
            return Some(format!("cannot cast {} to {}: {}", type_to_string(from), type_to_string(to), none_is_written(&to_host)));
        }
        if let Some(host) = &host {
            if !type_equals(from, to) && !fits {
                let zero = matches!(&*from_host, ResolvedType::ComptimeInt(c) if c.value.is_zero());
                if zero && to_host.as_host().is_some() {
                    return Some(format!("cannot cast {} to {}: {}", type_to_string(from), type_to_string(to), never_null(&to_host)));
                }
                if let Some(none) = unresolved_optional(from, to) {
                    return Some(format!("cannot cast {} to {}: {none}", type_to_string(from), type_to_string(to)));
                }
                let (shown_from, shown_to) = shown_apart(from, to);
                if from_host.as_host().is_some() && to_host.as_host().is_some() {
                    return Some(format!("cannot cast {shown_from} to {shown_to}: they are two host types, and neither is the other"));
                }
                let name = host.as_host().map(|h| h.name.clone()).unwrap_or_else(|| Str::from(""));
                return Some(format!("cannot cast {shown_from} to {shown_to}: {name} is a host reference, which is no number and no address"));
            }
        }
        let named = self.function_named(operand);
        if let Some(named) = named {
            if !matches!(&*unwrap(to), ResolvedType::Func(_)) {
                return Some(format!(
                    "cannot cast {} to {}: '{named}' is a function, which has no run-time value yet",
                    type_to_string(from),
                    type_to_string(to)
                ));
            }
        }
        // A pointer, a slice or an array of a type that did not resolve is one
        // all the same: what is wrong whatever it holds is said (a pointer is no
        // struct, a slice no number, a slice is not cast to a pointer), and what
        // depends on what it holds is not. Its refused parts are taken to be what
        // the other side has there (fillRefused).
        let filled = fill_refused(from, to);
        let found = cast_problem(&filled, &fill_refused(to, &filled));
        // Said of the types as they are
        let problem = found.map(|found| cast_problem(from, to).unwrap_or(found))?;
        let none = if !problem.contains(": ") { unresolved_optional(from, to) } else { None };
        match none {
            Some(none) => Some(format!("{problem}: {none}")),
            None => Some(problem),
        }
    }

    // checker.ts:8437
    pub(crate) fn check_condition(&mut self, expr: &Expr) {
        let ty = self.infer_expr(expr);
        self.require_bool(expr, &ty, "condition");
    }

    // Report a condition or logical operand that isn't a bool: there is no
    // implicit truthiness.
    // checker.ts:8443
    pub(crate) fn require_bool(&mut self, expr: &Expr, ty: &Ty, what: &str) {
        if !is_recovery(ty) && !is_bool(ty) {
            self.error(expr.span().start, &format!("{what} must be bool, not {}{}", type_to_string(ty), null_question(ty)), None);
        }
    }

    // Make an expression, already inferred as `actual`, give a value of type
    // `expected`. A constant takes the type itself, down to its literals. A
    // narrower value keeps its type and is marked to be widened where it's
    // used. Anything else is an error.
    // checker.ts:8453
    pub(crate) fn coerce(&mut self, expr: &Expr, actual: &Ty, expected: &Ty, prefix: &str) {
        // Its error is already reported: what it is used for says nothing more.
        // Nor does what is assigned to something of a type that did not resolve.
        if is_recovery(actual) || unresolved(expected) {
            return;
        }
        // A value that holds a refused part fits where the rest of it does.
        let fitting = fill_refused(actual, expected);
        let from = unwrap(actual);
        let to = unwrap(expected);
        // An array literal's own type is a guess from its elements ([0.5, x] an
        // f64 one). With the right number of them, what counts is that each fits
        // its place, which is checked below.
        let literal = matches!(expr, Expr::Array(_) | Expr::Repeat(_));
        let elementwise = literal
            && match (&*from, &*to) {
                (ResolvedType::ComptimeArray(f), ResolvedType::Array(t)) => matches!(t.sizes.as_deref(), Some([ArraySize::Fixed(n)]) if *n == f.count),
                _ => false,
            };
        let from_int = from.as_comptime_int();
        // None of an optional host reference is written 0, the literal: nothing
        // computed is one, whatever its value.
        if to.as_host().is_some_and(|h| h.optional) && from_int.is_some() && !self.written_zero(expr) {
            self.error(
                expr.span().start,
                &format!("{prefix}cannot assign {} to {}: {}", type_to_string(actual), type_to_string(expected), none_is_written(&to)),
                None,
            );
            return;
        }
        if !elementwise && !type_assignable(expected, &fitting) {
            // 0 is none of a plain host reference, which is never null.
            let why = if to.as_host().is_some_and(|h| !h.optional) && from_int.is_some_and(|c| c.value.is_zero()) {
                format!(": {}", never_null(&to))
            } else if let Some(none) = unresolved_optional(actual, expected) {
                format!(": {none}")
            } else {
                reordered(&from, &to, &type_to_string(expected))
            };
            let (shown_actual, shown_expected) = shown_apart(actual, expected);
            let notes = self.row_note(expr.span().start, actual, expected);
            self.error(expr.span().start, &format!("{prefix}cannot assign {shown_actual} to {shown_expected}{why}"), notes);
            return;
        }
        let grouped = grouped_expr(expr);
        match (&*to, &*from) {
            (ResolvedType::Primitive(_), _) if is_comptime_number(&from) => self.type_constant(expr, expected, actual, true),
            (ResolvedType::Pointer(_), ResolvedType::ComptimeInt(_)) => {
                // A constant address is a 32-bit value, whatever it's computed from.
                self.coerce(expr, actual, &address_type(&from), prefix);
                self.expr_types.insert(expr.id(), expected.clone());
            }
            (ResolvedType::Host(_), ResolvedType::ComptimeInt(_)) => {
                // 0 for an optional host reference, none: the type goes down to the
                // literal, through parentheses and the branches of an if or a match.
                self.type_constant(expr, expected, actual, true);
            }
            (ResolvedType::Slice(_), ResolvedType::ComptimeInt(_)) => {
                // 0 for an optional slice: the address 0, and a length of 0.
                self.coerce(expr, actual, &address_type(&from), prefix);
                self.coercions.insert(expr.id(), expected.clone());
            }
            (ResolvedType::Primitive(t), ResolvedType::Primitive(f)) => {
                if f.name != t.name {
                    self.expr_types.insert(expr.id(), actual.clone());
                    self.coercions.insert(expr.id(), expected.clone());
                }
            }
            (ResolvedType::Slice(_), _) if array_length(&from).is_some() => {
                // A pointer to an array is a slice of its length, wherever it meets
                // one: an argument, an initializer, a returned value, a branch, a field.
                self.coercions.insert(expr.id(), expected.clone());
            }
            (ResolvedType::Tuple(_), ResolvedType::Tuple(_)) if grouped.is_some() => {
                // (e) is e: a tuple in parentheses is converted as it is without them.
                if let Some(grouped) = &grouped {
                    self.coerce(grouped, actual, expected, prefix);
                }
            }
            (ResolvedType::Tuple(t), ResolvedType::Tuple(f)) if matches!(expr, Expr::Tuple(_)) => {
                // A tuple literal is converted element by element.
                let Expr::Tuple(tuple_expr) = expr else { return };
                for (i, element) in tuple_expr.elements.iter().enumerate() {
                    if let Some(value) = arg_value(element) {
                        if let (Some(from_field), Some(to_field)) = (f.fields.get(i), t.fields.get(i)) {
                            self.coerce(&value, &from_field.ty, &to_field.ty, prefix);
                        }
                    }
                }
            }
            (ResolvedType::Array(_), ResolvedType::ComptimeArray(_)) if literal => {
                // So is an array literal held in registers. (One that goes to the data
                // section has had its elements checked against the element type.)
                // A tuple literal among them meets a struct element as it meets any
                // struct: field by field, by name where it has names.
                // So is an array literal among them where the element is an array:
                // its own elements meet the inner element type as they would alone.
                let element_type = self.peel_array_size(&to);
                let structs = matches!(&*unwrap(&element_type), ResolvedType::Tuple(_));
                let rows = matches!(&*unwrap(&element_type), ResolvedType::Array(_));
                let elements: Vec<Expr> = match expr {
                    Expr::Array(a) => a.elements.clone(),
                    Expr::Repeat(r) => vec![r.value.clone()],
                    _ => Vec::new(),
                };
                for element in &elements {
                    let ty = self.expr_types.get(&element.id()).cloned();
                    let inner = ungrouped(element);
                    if (structs && matches!(inner, Expr::Tuple(_))) || (rows && matches!(inner, Expr::Array(_) | Expr::Repeat(_))) {
                        // prefix.slice(0, -2)
                        let context: Option<String> = if prefix.is_empty() {
                            None
                        } else {
                            let count = prefix.chars().count();
                            Some(prefix.chars().take(count.saturating_sub(2)).collect())
                        };
                        self.check_expr(element, &element_type, context.as_deref());
                    } else if let Some(ty) = ty {
                        // An element already converted to this type, a 0 met by an
                        // optional slice among the others of an untyped literal
                        // (settleMixed), is that already.
                        let done = self.coercions.get(&element.id()).cloned();
                        if !done.is_some_and(|done| type_equals(&done, &element_type)) {
                            self.coerce(element, &ty, &element_type, prefix);
                        }
                    }
                }
            }
            _ => {
                if !same_representation(&unwrap(&fitting), &to) {
                    // Any other struct or tuple value is several wasm values already on
                    // the stack: its fields can't be widened in place.
                    self.error(
                        expr.span().start,
                        &format!("{prefix}cannot convert {} to {} implicitly: convert its fields", type_to_string(actual), type_to_string(expected)),
                        None,
                    );
                }
            }
        }
    }

    // A variable's initializer with nothing to type it but the variable's
    // default type (`type`, from concretize): a constant takes it down to its
    // literals, and so does each element of a tuple literal, so
    // (3000000000, 1) is an (i64, i32) literal by literal as it is as a value.
    // checker.ts:8550
    pub(crate) fn type_default(&mut self, expr: &Expr, ty: &Ty, actual: &Ty) {
        if is_comptime_number(actual) {
            self.type_constant(expr, ty, actual, false);
            return;
        }
        if let Some(inner) = grouped_expr(expr) {
            let own = self.expr_types.get(&inner.id()).cloned().unwrap_or_else(|| actual.clone());
            self.type_default(&inner, ty, &own);
            return;
        }
        let to = unwrap(ty);
        let from = unwrap(actual);
        // An array of tuples with no type of its own: each element meets the
        // element type as it would any struct, a tuple written out field by
        // field, by name where it has names (see settleTuples).
        if let (Expr::Array(array_expr), ResolvedType::Array(_), ResolvedType::ComptimeArray(_)) = (expr, &*to, &*from) {
            let element = self.peel_array_size(&to);
            if !matches!(&*unwrap(&element), ResolvedType::Tuple(_)) {
                return;
            }
            for value in &array_expr.elements {
                let own = self.expr_types.get(&value.id()).cloned();
                if matches!(ungrouped(value), Expr::Tuple(_)) {
                    self.check_expr(value, &element, None);
                } else if let Some(own) = own {
                    self.coerce(value, &own, &element, "");
                }
            }
            return;
        }
        let (Expr::Tuple(tuple_expr), ResolvedType::Tuple(to_tuple), ResolvedType::Tuple(from_tuple)) = (expr, &*to, &*from) else { return };
        if to_tuple.fields.len() != tuple_expr.elements.len() {
            return;
        }
        for (i, element) in tuple_expr.elements.iter().enumerate() {
            let Some(value) = arg_value(element) else { continue };
            let Some(own) = self.expr_types.get(&value.id()).cloned() else { continue };
            if from_tuple.fields.get(i).is_some() {
                self.type_default(&value, &to_tuple.fields[i].ty, &own);
            }
        }
    }

    // Give a constant expression the type it's used as. Its operands are
    // constants too, so the type goes down to the literals: 1.0 / 3 as an f32
    // is an f32 division of two f32 constants. `type` is a concrete type, or
    // the comptime type of an enclosing constant expression; `actual` is the
    // comptime type the expression was inferred as.
    // checker.ts:8588
    pub(crate) fn type_constant(&mut self, expr: &Expr, ty: &Ty, actual: &Ty, check_literals: bool) {
        // A branch is one of the values the expression can have, so it has to be
        // a value of the type by itself, not only literal by literal: -1 is no
        // branch of a u32. A default type is chosen to hold its integers; as a
        // float it has to hold them exactly.
        // With a negative branch the default is a signed type, and the other
        // branches have to be values of it too, not only bits it has: no 64-bit
        // type holds both -1 and 18446744073709551615.
        let least = if check_literals { None } else { self.least_branch(expr) };
        match expr {
            Expr::Literal(literal) => {
                // Each literal has to fit by its own value: 1.0 + 16777217 isn't an f32.
                // One that isn't checked that way (the operand of a negation, a
                // constant with no type but its default) still has to be a number
                // the type has the bits for: 18446744073709551616 is no i64.const.
                let own = self.infer_literal(literal, false);
                let fits = if check_literals {
                    type_assignable(ty, &own)
                } else {
                    match &*own {
                        ResolvedType::ComptimeInt(c) => has_bits_for(ty, &c.value),
                        _ => true,
                    }
                };
                if !is_comptime_number(ty) && !fits {
                    self.error(expr.span().start, &format!("cannot assign {} to {}", type_to_string(&own), type_to_string(ty)), None);
                }
            }
            Expr::Group(_) | Expr::Tuple(_) => {
                if let Some(inner) = grouped_expr(expr) {
                    self.type_constant_again(&inner, ty, check_literals);
                }
            }
            Expr::Unary(unary) => {
                if unary.op == UnaryOp::BitNot && (is_float(ty) || matches!(&**ty, ResolvedType::ComptimeFloat(_))) {
                    self.error(expr.span().start, &format!("'~' needs an integer, not {}", type_to_string(ty)), None);
                }
                // The operand of a negation is only in range once negated: -(128) is an i8.
                self.type_constant_again(&unary.operand, ty, false);
            }
            Expr::Binary(binary) => {
                // 7 % 2 can't be computed as a float, nor 1 / 3 as an i128 yet.
                if let Some(problem) = operand_problem(binary.op.as_str(), ty) {
                    self.error(expr.span().start, &problem, None);
                }
                self.type_constant_again(&binary.left, ty, check_literals);
                self.type_constant_again(&binary.right, ty, check_literals);
            }
            Expr::If(if_expr) => {
                for body in if_bodies(if_expr).into_iter().flatten() {
                    self.type_constant_tail(&body, ty, check_literals, &least);
                }
            }
            Expr::Match(match_expr) => {
                for arm in &match_expr.arms {
                    self.type_constant_tail(&arm.body, ty, check_literals, &least);
                }
            }
            _ => {
                // A constant with a fixed form (items.len, sizeof(T)) is emitted in its
                // default type and converted like any other value.
                if is_comptime_number(&unwrap(ty)) {
                    return;
                }
                let own = self.concretize(actual);
                self.expr_types.insert(expr.id(), own.clone());
                let from = unwrap(&own);
                let to = unwrap(ty);
                if let (ResolvedType::Primitive(f), ResolvedType::Primitive(t)) = (&*from, &*to) {
                    if f.name != t.name {
                        self.coercions.insert(expr.id(), ty.clone());
                    }
                }
                return;
            }
        }
        self.expr_types.insert(expr.id(), ty.clone());
    }

    // `again` of typeConstant: the type goes on down to an operand
    fn type_constant_again(&mut self, inner: &Expr, ty: &Ty, check: bool) {
        let Some(inner_type) = self.expr_types.get(&inner.id()).cloned() else { return };
        if is_comptime_number(&unwrap(&inner_type)) {
            self.type_constant(inner, ty, &inner_type, check);
        } else if !is_comptime_number(&unwrap(ty)) {
            self.coerce(inner, &inner_type, ty, "");
        }
    }

    // `tail` of typeConstant: the type goes on down to the value of a branch
    fn type_constant_tail(&mut self, body: &ArmBody, ty: &Ty, check_literals: bool, least: &Option<BigInt>) {
        let Some(value) = body_value(body) else { return };
        let own = self.branch_constants.get(&value.id()).cloned();
        let checked = check_literals || is_float(ty) || least.as_ref().is_some_and(|least| least.is_negative());
        match own {
            Some(own) if checked && !is_comptime_number(&unwrap(ty)) && !type_assignable(ty, &own) => {
                self.error(value.span().start, &format!("cannot assign {} to {}", type_to_string(&own), type_to_string(ty)), None);
                self.type_constant_again(&value, ty, false);
            }
            _ => self.type_constant_again(&value, ty, check_literals),
        }
    }

    // The least constant an if or match of constants can be, through branches
    // that are ifs or matches themselves. Null for any other expression. A
    // complement doesn't count: ~0 is a bit pattern, not a negative value.
    // checker.ts:8676
    pub(crate) fn least_branch(&mut self, expr: &Expr) -> Option<BigInt> {
        let bodies: Vec<Option<ArmBody>> = match expr {
            Expr::If(e) => if_bodies(e),
            Expr::Match(e) => e.arms.iter().map(|arm| Some(arm.body.clone())).collect(),
            _ => return None,
        };
        let mut least: Option<BigInt> = None;
        for body in &bodies {
            let Some(value) = body.as_ref().and_then(body_value) else { continue };
            let Some(own) = self.branch_constants.get(&value.id()).cloned() else { continue };
            if matches!(&*own, ResolvedType::ComptimeInt(c) if c.bits) {
                continue;
            }
            let inner = grouped_expr(&value).unwrap_or_else(|| value.clone());
            let constant = self.eval_comptime_expr(&inner, false);
            let low = if matches!(inner, Expr::If(_) | Expr::Match(_)) {
                self.least_branch(&inner)
            } else if let Some(ComptimeValue::Int { value }) = constant {
                Some(value)
            } else {
                None
            };
            if let Some(low) = low {
                if least.as_ref().is_none_or(|least| low < *least) {
                    least = Some(low);
                }
            }
        }
        least
    }

    // checker.ts:8696
    pub(crate) fn infer_unary(&mut self, expr: &P<UnaryExpr>) -> Ty {
        // &items[i] is checked as an address, without the bounds rules for reading.
        if expr.op == UnaryOp::AddrOf {
            if let Expr::Index(indexed) = &expr.operand {
                if let Some(addr) = self.address_of_index(indexed) {
                    return addr;
                }
                // An element of a *[!]T would be checked against the length its scan
                // finds: no address is given for one, which a slice of it has.
                let object = self.expr_types.get(&indexed.object.id()).cloned();
                let framed = object.as_ref().and_then(pointee_array);
                if let (Some(object), Some(framed)) = (&object, &framed) {
                    if let Some(framed_array) = framed.as_array() {
                        if matches!(framed_array.sizes.as_deref(), Some([ArraySize::Null])) {
                            let text = match self.text_of(&indexed.object) {
                                Some(text) => text,
                                None => expr_text(&indexed.object).unwrap_or_else(|| "z".to_string()),
                            };
                            self.error(
                                expr.span.start,
                                &format!(
                                    "cannot take the address of an element of {}: make a slice of it first, ({text}.ptr, {text}.len), and take the address of the slice's element",
                                    type_to_string(object)
                                ),
                                None,
                            );
                            self.infer_index_value(&indexed.index, "an index");
                            let u = unwrap(object);
                            let mutable = u.as_pointer().is_some_and(|p| p.mutable);
                            return pointer(framed_array.element.clone(), false, mutable, true);
                        }
                    }
                }
            }
        }
        let said = self.errors_reported;
        if expr.op == UnaryOp::AddrOf {
            if let Expr::Cast(cast) = &expr.operand {
                self.under_address.insert(cast.id);
            }
        }
        let operand_type = self.infer_expr(&expr.operand);
        let operand = unwrap(&operand_type);

        match expr.op {
            UnaryOp::Not => {
                self.require_bool(&expr.operand, &operand_type, "operand of '!'");
                bool_type()
            }
            UnaryOp::Neg => {
                if let ResolvedType::ComptimeInt(c) = &*operand {
                    return comptime_int(-c.value.clone(), false);
                }
                if let ResolvedType::ComptimeFloat(c) = &*operand {
                    return comptime_float(-c.value);
                }
                if !is_numeric(&operand) {
                    // A refused value: what it is used for says nothing more
                    self.error(expr.span.start, &format!("'-' needs a number, not {}", type_to_string(&operand_type)), None);
                    return recovery();
                }
                // The operand's range doesn't survive: -x of a u32#8 isn't below 8.
                strip_max(&operand_type)
            }
            UnaryOp::BitNot => {
                // A bit pattern: ~3 is -4, and in a u32 it's 0xfffffffc.
                if let ResolvedType::ComptimeInt(c) = &*operand {
                    return comptime_int(!c.value.clone(), true);
                }
                if !is_integer(&operand) {
                    self.error(expr.span.start, &format!("'~' needs an integer, not {}", type_to_string(&operand_type)), None);
                    return recovery();
                }
                strip_max(&operand_type)
            }
            UnaryOp::AddrOf => {
                // A nested function written as a value was refused already (N39)
                let named = ungrouped(&expr.operand);
                if let Expr::Ident(ident) = &named {
                    if self.lookup(&ident.name).is_some_and(|sym| sym.nested().is_some()) {
                        return recovery();
                    }
                }
                if let Expr::Index(indexed) = &expr.operand {
                    if let Some(addr) = self.address_of_index(indexed) {
                        return addr;
                    }
                }
                // Inferred again (the argument of a call of a shared name, of a
                // generic, a method's receiver), a place & gave the address of has
                // that address as its type already: it is not taken twice.
                if self.addressed.contains(&expr.operand.id()) {
                    return operand_type;
                }
                // A refused value (a type's name) has no address to say anything of
                if is_recovery(&operand_type) {
                    return recovery();
                }
                // `&x as T` is `&(x as T)`: where the cast was refused and its
                // message said what was meant (see castPrecedence), the & is taken
                // as meant, its value the cast's type, and nothing more is said.
                if matches!(expr.operand, Expr::Cast(_)) && self.errors_reported != said && !self.cast_precedence(&expr.operand).is_empty() {
                    return operand_type;
                }
                // A value that lies in memory (a field of a struct a pointer points
                // to, and what is in it, a pointer or a slice too): where it is, as
                // a pointer as mutable as the place.
                if let Some(place) = self.place_address(&expr.operand, &operand_type) {
                    self.addressed.insert(expr.operand.id());
                    self.expr_types.insert(expr.operand.id(), place.clone());
                    return place;
                }
                // Address-of on a value: anonymous data section allocation
                let inner_expr = &expr.operand;
                let lit_expr = addressed_literal(inner_expr);
                let literal = matches!(lit_expr, Expr::Literal(_) | Expr::Array(_) | Expr::Repeat(_) | Expr::Tuple(_));
                // A number written as a pointer, (4096:*u32) or (0:?*u32), is no
                // literal laid out in a cell: it is the address itself.
                let numeral = matches!(&lit_expr, Expr::Literal(l) if !matches!(l.value, LiteralValue::String { .. }));
                // A string literal is its own address, as it is without the &.
                if literal && !numeral && matches!(&*operand_type, ResolvedType::Pointer(_) | ResolvedType::Slice(_)) {
                    return operand_type;
                }
                // A row of a packed array, *[NxM]T, is a place, and the *[M]T it is
                // read as is its address: &m.tiles[0], &p[1].
                if self.packed_row(&expr.operand) {
                    return operand_type;
                }
                // A pointer, a slice or a many-pointer that has no place in memory
                // (a variable, a call's result, a cast, a number) has no address to
                // give, and it is no cell's: & before one is refused, not read as
                // the pointer.
                let pointer_like = unwrap(&operand_type);
                if (!literal || numeral) && matches!(&*pointer_like, ResolvedType::Pointer(_) | ResolvedType::Slice(_)) {
                    if !unresolved(&operand_type) && self.errors_reported == said {
                        let message = self.already_pointer(&expr.operand, &operand_type);
                        self.error(expr.span.start, &message, None);
                    }
                    return operand_type;
                }
                if literal {
                    let data_id = lit_expr.span().start;
                    match &lit_expr {
                        Expr::Literal(l) => l.data_id.set(Some(data_id)),
                        Expr::Array(a) => a.data_id.set(Some(data_id)),
                        Expr::Repeat(r) => r.data_id.set(Some(data_id)),
                        _ => {}
                    }
                    // An array literal with no type written is laid out as the type a
                    // let of it holds ([a, b] of i32s is a [2]i32, ["ab", "cde"] two
                    // slices), as it is where a pointer to that type is wanted: its
                    // elements meet that type, and the ones known only when the
                    // program runs are stored into its cell.
                    // (One that is wrong already, or holds a host reference, is
                    // refused as it is.)
                    let settled = self.errors_reported == said && host_in(&operand_type).is_none();
                    if settled && matches!(lit_expr, Expr::Array(_) | Expr::Repeat(_)) && matches!(&*operand_type, ResolvedType::ComptimeArray(_)) {
                        let cell = self.concretize(&operand_type);
                        if matches!(&*unwrap(&cell), ResolvedType::Array(_)) {
                            let wanted = pointer(cell, false, true, false);
                            // try/finally: nothing is thrown through here
                            self.mut_literals += 1;
                            let checked = self.check_expr(&Expr::Unary(expr.clone()), &wanted, None);
                            self.mut_literals -= 1;
                            return checked;
                        }
                    }
                    let arr_type = array(operand_type.clone(), Some(vec![ArraySize::Fixed(1.0)]));
                    // &literal is a writable cell of its own: never share its bytes.
                    mark_mut(&lit_expr);
                    self.add_literal(data_id, &lit_expr, &arr_type);
                    return pointer(operand_type, false, true, false);
                }
                // A variable is held in registers (9.2), and so is a field of one.
                let held = ungrouped(inner_expr);
                let mut root = held.clone();
                loop {
                    let next = match &root {
                        Expr::Member(m) if matches!(m.member, MemberAccess::Field { .. } | MemberAccess::Index { .. }) => ungrouped(&m.object),
                        _ => break,
                    };
                    root = next;
                }
                let variable = if let Expr::Ident(ident) = &root { self.lookup(&ident.name) } else { None };
                let name: Str = if let Expr::Ident(ident) = &root { ident.name.clone() } else { Str::from("") };
                let is_held = variable
                    .as_ref()
                    .is_some_and(|v| matches!(&**v, Symbol::Local { .. } | Symbol::Param { .. } | Symbol::Return { .. } | Symbol::Global { .. }));
                if is_held {
                    let message = if root.id() == held.id() {
                        format!("'{name}' has no address: a variable is held in registers")
                    } else {
                        format!(
                            "'{}' has no address: it is part of '{name}', a variable held in registers",
                            expr_text(&held).unwrap_or_else(|| name.to_string())
                        )
                    };
                    self.error(expr.span.start, &message, None);
                } else {
                    // `&p[1] as u32` is `&(p[1] as u32)`: where that is said (see
                    // castPrecedence), the & is taken as meant, its value the cast's.
                    let hint = self.cast_precedence(inner_expr);
                    self.error(
                        expr.span.start,
                        &format!("& requires a literal, a value in memory, or an element of an array, slice or many-pointer{hint}"),
                        None,
                    );
                    if !hint.is_empty() {
                        return operand_type;
                    }
                }
                pointer(operand_type, false, true, false)
            }
        }
    }

    // Whether an expression is a row of a packed array (*[NxM]T, in place or
    // not): it lies in memory, and its value is the *[M]T where it is.
    // checker.ts:8847
    pub(crate) fn packed_row(&mut self, expr: &Expr) -> bool {
        let e = ungrouped(expr);
        let Expr::Index(indexed) = &e else { return false };
        let Some(object) = self.expr_types.get(&indexed.object.id()).cloned() else { return false };
        let u = unwrap(&object);
        if u.as_pointer().is_none() {
            return false;
        }
        pointee_array(&u).and_then(|a| a.as_array().and_then(|a| a.sizes.as_ref().map(Vec::len))).unwrap_or(0) > 1
    }

    // What & before a pointer, slice or many-pointer that has no place in
    // memory is told, with what was meant where it is a cast's (see
    // castPrecedence).
    // checker.ts:8858
    pub(crate) fn already_pointer(&mut self, operand: &Expr, ty: &Ty) -> String {
        let text = match self.text_of(operand) {
            Some(text) => Some(text),
            None => cast_text(operand),
        };
        let what = match text {
            None => "this value".to_string(),
            Some(text) => format!("'{text}'"),
        };
        format!("{what} is already a pointer ({}): drop the &{}", type_to_string(ty), self.cast_precedence(operand))
    }

    // A cast binds tighter than &, so `&p[1] as [*]u8` is `&(p[1] as [*]u8)`,
    // the & of the cast. Where it is written so (not in parentheses) and what
    // is cast has an address, what that means is said after the message that
    // refuses the & or the cast: ` (a cast binds tighter than &: for the
    // address of p[1], write (&p[1]) as [*]u8)`. Nothing for anything else.
    // checker.ts:8869
    pub(crate) fn cast_precedence(&mut self, operand: &Expr) -> String {
        let Expr::Cast(cast) = operand else { return String::new() };
        if !self.has_address(&cast.expr) {
            return String::new();
        }
        let text = match self.text_of(operand) {
            Some(text) => Some(text),
            None => cast_text(operand),
        };
        let inner_text = match self.text_of(&cast.expr) {
            Some(text) => Some(text),
            None => expr_text(&cast.expr),
        };
        let (Some(text), Some(inner_text)) = (text, inner_text) else { return String::new() };
        if !text.starts_with(&inner_text) {
            return String::new();
        }
        format!(
            " (a cast binds tighter than &: for the address of {inner_text}, write (&{inner_text}) {})",
            text[inner_text.len()..].trim()
        )
    }

    // Whether & gives an address for an expression already inferred, said
    // without checking it again: an element of a slice, an array pointer or a
    // many-pointer, a row of a packed array, or a value that lies in memory.
    // checker.ts:8880
    pub(crate) fn has_address(&mut self, expr: &Expr) -> bool {
        let e = ungrouped(expr);
        if !matches!(e, Expr::Index(_) | Expr::Member(_)) {
            return false;
        }
        if self.packed_row(&e) {
            return true;
        }
        if let Expr::Index(indexed) = &e {
            let object = self.expr_types.get(&indexed.object.id()).cloned();
            let framed = object.as_ref().and_then(pointee_array);
            if framed.as_ref().and_then(|f| f.as_array()).is_some_and(|f| matches!(f.sizes.as_deref(), Some([ArraySize::Null]))) {
                return false;
            }
        }
        match self.expr_types.get(&e.id()).cloned() {
            Some(ty) => self.place_address(&e, &ty).is_some(),
            None => false,
        }
    }

    // .len of a *[!]T is found by a scan; a *[?]T's length prefix is not read
    // yet.
    // checker.ts:8895
    pub(crate) fn length_read(&mut self, expr: &P<MemberExpr>, obj_type: &Ty) {
        self.scannable(expr.span.start, obj_type);
        let u = unwrap(obj_type);
        let array = match &*u {
            ResolvedType::Pointer(p) => unwrap(&p.pointee),
            _ => u.clone(),
        };
        if let ResolvedType::Array(a) = &*array {
            if first_size(&a.sizes) == Some(ArraySize::Prefix) {
                self.error(
                    expr.span.start,
                    &format!(".len of {} is not supported yet: its length prefix is not read", type_to_string(obj_type)),
                    None,
                );
            }
        }
    }

    // An optional pointer or slice may be none: it is resolved with if let or
    // ?? before it is indexed, dereferenced or read through (reference 2.5,
    // Optional Types). Reports what was done with it, and gives the type it
    // has once resolved, so that checking goes on as if it were.
    // checker.ts:8908
    pub(crate) fn resolved_first(&mut self, offset: Offset, ty: &Ty, what: impl FnOnce(&mut Self) -> String) -> Ty {
        let u = unwrap(ty);
        if !is_optional(&u) {
            return ty.clone();
        }
        let done = what(self);
        self.error(
            offset,
            &format!("cannot {done} {}: it may be none — resolve it with 'if let' or '??' first", type_to_string(ty)),
            None,
        );
        unwrap_optional(&u)
    }

    // checker.ts:8916
    pub(crate) fn infer_member(&mut self, expr: &P<MemberExpr>) -> Ty {
        let member = &expr.member;
        let read = self.infer_expr(&expr.object);
        if unresolved(&read) {
            return recovery();
        }
        let obj_type = self.resolved_first(expr.span.start, &read, |c| match member {
            MemberAccess::Deref => "dereference".to_string(),
            MemberAccess::Field { name } => format!("use .{name} on"),
            MemberAccess::Index { value } => format!("use .{} on", js_number(*value)),
            MemberAccess::Type { ty } => format!("use .{} on", type_to_string(&c.resolve_type(ty))),
        });

        // Unwrap named types to access underlying structure
        let unwrapped_type = unwrap(&obj_type);

        match member {
            MemberAccess::Field { name: field_name } => {
                let field_name: &str = field_name;
                // Look up field in tuple/struct
                let name_at = expr.span.end - utf16_len(field_name);
                if let ResolvedType::Tuple(t) = &*unwrapped_type {
                    if let Some(f) = t.fields.iter().find(|f| f.name.as_deref() == Some(field_name)) {
                        return self.used_field(f, name_at).ty;
                    }
                }
                // Auto-deref: pointer to tuple allows field access (loads from memory)
                if let ResolvedType::Pointer(p) = &*unwrapped_type {
                    let pointee_type = unwrap(&p.pointee);
                    if let ResolvedType::Tuple(t) = &*pointee_type {
                        if let Some(f) = t.fields.iter().find(|f| f.name.as_deref() == Some(field_name)) {
                            return self.used_field(f, name_at).ty;
                        }
                    }
                }
                // Slice built-in fields: .ptr, .len, and .wid, the width of an
                // element (a row pointer's in a table), known at compile time. A name
                // for a slice, a pointer or an array is the type it names: seen
                // through here, as anywhere.
                let width = |slice_type: &Ty, element: &Ty| -> Ty {
                    match byte_size(&table_row(slice_type).unwrap_or_else(|| element.clone())) {
                        Some(ws) => comptime_int(big(ws), false),
                        None => primitive(PrimitiveName::U32, None),
                    }
                };
                let slice_type = match &*unwrapped_type {
                    ResolvedType::Pointer(p) => unwrap(&p.pointee),
                    _ => unwrapped_type.clone(),
                };
                if let ResolvedType::Slice(s) = &*unwrapped_type {
                    if field_name == "ptr" {
                        return many_pointer(s.element.clone(), s.mutable);
                    }
                    if field_name == "len" {
                        return primitive(PrimitiveName::U32, None);
                    }
                    if field_name == "wid" {
                        return width(&unwrapped_type, &s.element);
                    }
                }
                // Auto-deref: pointer to slice allows .ptr/.len access
                if let (ResolvedType::Pointer(_), ResolvedType::Slice(s)) = (&*unwrapped_type, &*slice_type) {
                    if field_name == "ptr" {
                        return many_pointer(s.element.clone(), false);
                    }
                    if field_name == "len" {
                        return primitive(PrimitiveName::U32, None);
                    }
                    if field_name == "wid" {
                        return width(&slice_type, &s.element);
                    }
                }
                // Array type built-in fields: .ptr, .len, .wid
                if let ResolvedType::Array(a) = &*unwrapped_type {
                    if field_name == "ptr" {
                        // A fixed array held by value is its elements, in registers or
                        // read out of memory: there is no address to give. One that lies
                        // in memory has the address of the place, given with &.
                        if is_value_array(a) {
                            let text = expr_text(&expr.object);
                            let place = match &text {
                                Some(text) if !text.is_empty() && self.place_address(&expr.object, &obj_type).is_some() => {
                                    format!(" (where it lies in memory, (&{text}).ptr is its address)")
                                }
                                _ => String::new(),
                            };
                            self.error(
                                expr.span.start,
                                &format!("cannot take .ptr of {}: a fixed array held by value has no address{place}", type_to_string(&obj_type)),
                                None,
                            );
                            return recovery();
                        }
                        self.never_in_memory(&a.element, expr.span.start, "point to");
                        return many_pointer(a.element.clone(), false);
                    }
                    if field_name == "len" {
                        let Some(sizes) = &a.sizes else {
                            self.error(
                                expr.span.start,
                                &format!("cannot get .len on unbounded array {} - length is unknown", type_to_string(&obj_type)),
                                None,
                            );
                            return primitive(PrimitiveName::U32, None);
                        };
                        self.length_read(expr, &obj_type);
                        // N, also of a packed [NxM]T: the number of its rows
                        return match sizes.first() {
                            Some(ArraySize::Fixed(n)) => comptime_int(big(*n), false),
                            _ => primitive(PrimitiveName::U32, None),
                        };
                    }
                    if field_name == "wid" {
                        // The width of an element is its size in memory, which a host
                        // reference has none of (as sizeof).
                        if host_in(&a.element).is_some() {
                            self.never_in_memory(&a.element, expr.span.start, "take the width of");
                            return primitive(PrimitiveName::U32, None);
                        }
                        if let Some(ws) = byte_size(&a.element) {
                            return comptime_int(big(ws), false);
                        }
                        return primitive(PrimitiveName::U32, None);
                    }
                }
                // Pointer-to-array type built-in fields: .ptr, .len, .wid
                if let (ResolvedType::Pointer(_), ResolvedType::Array(array_type)) = (&*unwrapped_type, &*slice_type) {
                    if field_name == "ptr" {
                        return many_pointer(array_type.element.clone(), false);
                    }
                    if field_name == "len" {
                        let Some(sizes) = &array_type.sizes else {
                            self.error(
                                expr.span.start,
                                &format!("cannot get .len on unbounded array {} - length is unknown", type_to_string(&slice_type)),
                                None,
                            );
                            return primitive(PrimitiveName::U32, None);
                        };
                        self.length_read(expr, &obj_type);
                        // N, also of a packed *[NxM]T: the number of its rows (2.5)
                        return match sizes.first() {
                            Some(ArraySize::Fixed(n)) => comptime_int(big(*n), false),
                            _ => primitive(PrimitiveName::U32, None),
                        };
                    }
                    if field_name == "wid" {
                        if let Some(ws) = byte_size(&table_row(&obj_type).unwrap_or_else(|| array_type.element.clone())) {
                            return comptime_int(big(ws), false);
                        }
                        return primitive(PrimitiveName::U32, None);
                    }
                }
                if matches!(&*unwrapped_type, ResolvedType::Enum(_)) {
                    self.error(
                        expr.span.start,
                        &format!("no field '{field_name}' on type {}: take a variant apart with match or if let", type_to_string(&obj_type)),
                        None,
                    );
                    return recovery();
                }
                let hint = self.subtraction_hint(&expr.object, field_name, &obj_type);
                self.error(expr.span.start, &format!("no field '{field_name}' on type {}{hint}", type_to_string(&obj_type)), None);
                primitive(PrimitiveName::I32, None)
            }

            MemberAccess::Index { value } => {
                let idx = *value;
                // Tuple index access: t.0, t.1
                if let ResolvedType::Tuple(t) = &*unwrapped_type {
                    if idx >= 0.0 && idx < t.fields.len() as f64 {
                        if let Some(f) = t.fields.get(idx as usize) {
                            return f.ty.clone();
                        }
                    }
                }
                // Auto-deref: pointer to tuple allows index access
                if let ResolvedType::Pointer(p) = &*unwrapped_type {
                    let pointee_type = unwrap(&p.pointee);
                    if let ResolvedType::Tuple(t) = &*pointee_type {
                        if idx >= 0.0 && idx < t.fields.len() as f64 {
                            if let Some(f) = t.fields.get(idx as usize) {
                                return f.ty.clone();
                            }
                        }
                    }
                }
                self.error(expr.span.start, "invalid tuple index", None);
                primitive(PrimitiveName::I32, None)
            }

            MemberAccess::Deref => {
                // Pointer dereference: p.* - only valid for basic pointers *T
                // Many-pointers [*]T and slices []T should use [0] syntax instead
                match &*unwrapped_type {
                    ResolvedType::Pointer(p) => {
                        // A table is row pointers, not the rows: there is no [N][M]T in
                        // memory to load or store whole.
                        if table_row(&unwrapped_type).is_some() {
                            self.error(
                                expr.span.start,
                                &format!(
                                    "cannot use .* on {}: a table holds pointers to rows that lie apart — load one row with [i].*",
                                    type_to_string(&obj_type)
                                ),
                                None,
                            );
                        }
                        p.pointee.clone()
                    }
                    ResolvedType::Array(ArrayRT { element, .. }) | ResolvedType::Slice(SliceRT { element, .. }) => {
                        self.error(
                            expr.span.start,
                            &format!("cannot use .* on {} - use [0] to access the first element", type_to_string(&obj_type)),
                            None,
                        );
                        element.clone()
                    }
                    _ => {
                        self.error(expr.span.start, &format!("cannot dereference non-pointer type {}", type_to_string(&obj_type)), None);
                        primitive(PrimitiveName::I32, None)
                    }
                }
            }

            MemberAccess::Type { ty } => {
                // Type pun: ptr.u32, array.u64, etc.
                // Returns a many-pointer to the punned type, preserving mutability
                let pun_type = self.resolve_type(ty);
                match &*unwrapped_type {
                    // For slice types: []u8.u32 → [*]u32 (preserves slice mutability)
                    ResolvedType::Slice(s) => many_pointer(pun_type, s.mutable),
                    // For array or comptime_array: [N]u8.u32 → [*]u32
                    ResolvedType::Array(_) | ResolvedType::ComptimeArray(_) => many_pointer(pun_type, false),
                    // For pointer types: preserve mutability through type pun
                    ResolvedType::Pointer(p) => many_pointer(pun_type, p.mutable),
                    // Default: just return the punned type
                    _ => pun_type,
                }
            }
        }
    }

    // A member's name is a whole identifier, hyphens included, so `p.u32-1`
    // asks for a member called u32-1. Where a part of the name before a hyphen
    // is a member (a field, .len, or a type pun), a subtraction was likely
    // meant, and the hint shows it written with spaces.
    // checker.ts:9112
    pub(crate) fn subtraction_hint(&mut self, object: &Expr, name: &str, ty: &Ty) -> String {
        let mut at = name.rfind('-');
        while let Some(a) = at {
            if a == 0 {
                break;
            }
            let head = &name[..a];
            let rest = &name[a + 1..];
            if !(rest.is_empty() || !(is_primitive_name(head) || has_member(ty, head))) {
                return match self.text_of(object) {
                    None => format!(": for a subtraction write the - with spaces, as in `{head} - {rest}`"),
                    Some(text) => format!(": for a subtraction write `{text}.{head} - {rest}`"),
                };
            }
            at = name[..a].rfind('-');
        }
        String::new()
    }

    // The source of an expression as written, where the checker has the source
    // (an instance's offsets are the generic's plus a multiple of the stride);
    // otherwise what the syntax tree says of the usual forms (names, members,
    // indexing, calls, parentheses), or null.
    // checker.ts:9128
    pub(crate) fn text_of(&mut self, expr: &Expr) -> Option<String> {
        if let Some(source) = &self.source {
            let span = expr.span();
            let start = span.start % INSTANCE_STRIDE;
            let end = span.end - (span.start - start);
            let from = self.source_byte(source, start);
            let to = self.source_byte(source, end);
            return Some(if to > from { source[from..to].to_string() } else { String::new() });
        }
        expr_text(expr)
    }

    // items[start..end] is a []T over the same memory. On a *[N]T, constant
    // bounds, or ranged ones that fit, are checked at compile time and give a
    // []T. On a many-pointer the range is unchecked, like its indexing, and needs
    // an end. Otherwise the result is ?[]T: none unless start <= end <= length,
    // checked at runtime.
    // checker.ts:9142
    pub(crate) fn infer_slice(&mut self, expr: &P<SliceExpr>) -> Ty {
        // A fixed array in memory is ranged where it is there, as a *[N]T.
        let object_type = self.infer_expr(&expr.object);
        let ranged = self.reach_in_place(&expr.object, &object_type);
        let obj_type = unwrap(&self.resolved_first(expr.span.start, &ranged, |_| "take a range of".to_string()));
        // A bound is what an index is: an integer of at most 32 bits, signed or
        // not. A negative one is, as an unsigned number, past any length.
        let start = self.range_bound(expr.start.as_ref());
        let end = self.range_bound(expr.end.as_ref());
        // A refused value has its error: it has no range to say anything of.
        // Nor has a pointer to a type that did not resolve, which may or may not
        // be an array; a pointer to an array of one, or a slice of one, has.
        if is_recovery(&ranged) || points_to_refused(&ranged) {
            return recovery();
        }

        let elem: Ty;
        let mutable: bool;
        let mut proven: bool;
        let pointee = match &*obj_type {
            ResolvedType::Pointer(p) => Some((unwrap(&p.pointee), p.mutable)),
            _ => None,
        };
        let pointee_array_type = pointee.as_ref().and_then(|(pointee, mutable)| pointee.as_array().map(|a| (a, *mutable)));
        if let ResolvedType::Slice(s) = &*obj_type {
            elem = s.element.clone();
            mutable = s.mutable;
            // Only the whole slice is known to fit.
            proven = (expr.start.is_none() || start.value.as_ref().is_some_and(Zero::is_zero)) && expr.end.is_none();
        } else if let Some((a, pointer_mutable)) = pointee_array_type.filter(|(a, _)| a.sizes.is_none()) {
            elem = a.element.clone();
            mutable = pointer_mutable;
            if expr.end.is_none() {
                self.error(expr.span.start, "a range on a many-pointer needs an end: it has no length", None);
            }
            proven = true;
        } else if let Some((a, pointer_mutable, length)) = pointee_array_type.and_then(|(a, m)| a.value_length().map(|n| (a, m, n))) {
            elem = a.element.clone();
            mutable = pointer_mutable;
            let n = big(length);
            let s = if expr.start.is_some() { start.clone() } else { RangeBound { value: Some(BigInt::zero()), max: Some(BigInt::one()) } };
            let e = if expr.end.is_some() { end.clone() } else { RangeBound { value: Some(n.clone()), max: Some(&n + BigInt::one()) } };
            // Proven when the end can't pass n and the start can't pass the end.
            let end_fits = e.max.as_ref().is_some_and(|max| *max <= &n + BigInt::one());
            let start_fits = s.value.as_ref().is_some_and(Zero::is_zero)
                || match (&e.value, &s.max) {
                    (Some(end_value), Some(start_max)) => *start_max <= end_value + BigInt::one(),
                    _ => false,
                };
            proven = end_fits && start_fits;
            if let (Some(sv), Some(ev)) = (&s.value, &e.value) {
                if sv.is_negative() || sv > ev || *ev > n {
                    self.error(expr.span.start, &format!("range {sv}..{ev} is out of bounds for *[{n}]{}", type_to_string(&elem)), None);
                    proven = true; // already reported; don't add a second error
                }
            }
        } else {
            // An array of host references has no range: it is held in registers,
            // and none is ever in memory for a slice to reach.
            let element = match &*obj_type {
                ResolvedType::Array(a) => Some(a.element.clone()),
                ResolvedType::ComptimeArray(a) => Some(a.element.clone()),
                _ => None,
            };
            let message = if element.as_ref().is_some_and(|element| host_in(element).is_some()) {
                format!(
                    "cannot take a range of {}: an array held in registers has no range, and a host reference is never in memory: reach each element by a constant index",
                    type_to_string(&obj_type)
                )
            } else {
                format!("cannot take a range of {}: use a slice or a pointer to an array", type_to_string(&obj_type))
            };
            self.error(expr.span.start, &message, None);
            return recovery();
        }
        // A refused bound (a type's name) has its error: whether the range fits
        // is not asked as well.
        if [&expr.start, &expr.end].into_iter().any(|e| e.as_ref().is_some_and(|e| self.expr_types.get(&e.id()).is_some_and(is_recovery))) {
            return recovery();
        }
        slice(elem, mutable, !proven)
    }

    // `bound` of inferSlice: the value of a bound where it is a constant, and
    // one past the largest it can be
    fn range_bound(&mut self, e: Option<&Expr>) -> RangeBound {
        let Some(e) = e else { return RangeBound { value: None, max: None } };
        let t = unwrap(&self.infer_index_value(e, "a range bound"));
        let c = self.constant_in_type(e);
        if let Some(ComptimeValue::Int { value }) = c {
            let max = &value + BigInt::one();
            return RangeBound { value: Some(value), max: Some(max) };
        }
        let limit = match &*t {
            ResolvedType::Primitive(p) => match p.max {
                Some(max) => Some(big(max)),
                None => unsigned_limit(&t),
            },
            _ => None,
        };
        RangeBound { value: None, max: limit }
    }

    // The number of elements in a range, when it's known at compile time.
    // checker.ts:9207
    pub(crate) fn range_length(&mut self, expr: &P<SliceExpr>) -> Option<BigInt> {
        let object_type = match self.expr_types.get(&expr.object.id()).cloned() {
            Some(ty) => ty,
            None => self.infer_expr(&expr.object),
        };
        let obj_type = unwrap(&object_type);
        let pointee = match &*obj_type {
            ResolvedType::Pointer(p) => Some(unwrap(&p.pointee)),
            _ => None,
        };
        let size = pointee.as_ref().and_then(|p| p.as_array()).and_then(|a| a.value_length()).map(big);
        let start = self.range_value(expr.start.as_ref(), Some(BigInt::zero()));
        let end = self.range_value(expr.end.as_ref(), size);
        match (start, end) {
            (Some(start), Some(end)) if end >= start => Some(end - start),
            _ => None,
        }
    }

    // `value` of rangeLength
    fn range_value(&mut self, e: Option<&Expr>, fallback: Option<BigInt>) -> Option<BigInt> {
        let Some(e) = e else { return fallback };
        match self.constant_in_type(e) {
            Some(ComptimeValue::Int { value }) => Some(value),
            _ => None,
        }
    }

    // dst[a..b] = v fills the range with v, a value of its element type (a
    // number, a struct, a slice, a pointer: anything an element can be
    // assigned); dst[a..b] = src copies the elements of src into it, a slice
    // or an array of that element type that is no element itself. The range is
    // written, so it must be in bounds without a runtime check, like an indexed
    // write. A copy also needs both lengths known at compile time and equal;
    // memcpy is the explicit form for a runtime length.
    // checker.ts:9229
    pub(crate) fn check_range_assignment(&mut self, target: &P<SliceExpr>, op: &str, value: &Expr) {
        if op != "=" {
            self.error(target.span.start, "a range can only be assigned with =", None);
            return;
        }
        let dst = self.infer_slice(target);
        self.expr_types.insert(target.id, dst.clone());
        let ResolvedType::Slice(dst_slice) = &*dst else { return };
        if dst_slice.optional {
            self.error(
                target.span.start,
                "writing to a range needs bounds known to fit: use constant or ranged bounds (on a slice, only s[..])",
                None,
            );
        }
        if !dst_slice.mutable {
            self.error(target.span.start, "cannot write through a const range — use *mut or []mut for mutable access", None);
        }
        let elem = dst_slice.element.clone();
        // An element as it lies in memory: in a table, the pointer to its row.
        let dst_row = table_row(&dst);
        let cell = dst_row.clone().unwrap_or_else(|| elem.clone());
        let dst_len = self.range_length(target);
        let value_type = unwrap(&self.infer_expr(value));
        let is_scalar = matches!(&*value_type, ResolvedType::Primitive(_) | ResolvedType::ComptimeInt(_) | ResolvedType::ComptimeFloat(_));
        if is_scalar {
            self.fill_range(target, value, &cell);
            return;
        }
        // An array literal that is no element is the elements to copy, laid out
        // as the range's are: `buf[0..2] = [1, 2]`. Rows copied into a mutable
        // table are rows of its own, `mut` like any rows of a *mut table.
        if let ResolvedType::ComptimeArray(literal) = &*value_type {
            if !self.fits(value, &cell) {
                let wanted = pointer(array(elem.clone(), Some(vec![ArraySize::Fixed(literal.count)])), false, dst_row.is_some() && dst_slice.mutable, false);
                self.check_expr(value, &wanted, None);
                self.copy_lengths(target, &dst_len, Some(big(literal.count)));
                return;
            }
        }
        // A value that can be assigned to an element fills, even where it is an
        // array of elements as well (a Node of `type Node = *[2]Node`). Anything
        // else is a copy: the source is a slice or pointer to an array of the
        // same elements.
        let src_elem: Option<Ty> = match &*value_type {
            ResolvedType::Slice(s) => Some(s.element.clone()),
            ResolvedType::Pointer(p) => unwrap(&p.pointee).as_array().map(|a| a.element.clone()),
            ResolvedType::Array(a) => Some(a.element.clone()),
            _ => None,
        };
        // (Its type says it where it is an array of elements: looking at it as
        // an element would leave its type taken for one.) Elements whose type
        // did not resolve are taken for the range's: a copy of them is checked
        // as a copy (its lengths), and says nothing of what they are.
        let elements = src_elem.as_ref().is_some_and(|src| unresolved(src) || type_equals(&unwrap(src), &unwrap(&elem)));
        let fills = src_elem.is_none() || if elements { type_assignable(&cell, &value_type) } else { self.fits(value, &cell) };
        if fills {
            // A value that is no array is said to be no element.
            self.fill_range(target, value, &cell);
            return;
        }
        if !elements {
            // Neither. A value of the element type as it is written, or a row a
            // table's rows can't be (a const one in a mutable table), was meant
            // to fill: the fill says why it can't, as `m[i] = r` would.
            let row = table_row(&dst);
            let row_fits = || {
                row.as_ref().and_then(|row| row.as_pointer()).is_some_and(|row| type_assignable(&pointer(row.pointee.clone(), false, false, false), &value_type))
            };
            if type_assignable(&elem, &value_type) || row_fits() {
                self.fill_range(target, value, &cell);
                return;
            }
            self.error(
                value.span().start,
                &format!("cannot copy {} into a range of {}", type_to_string(&value_type), type_to_string(&elem)),
                None,
            );
            return;
        }
        if matches!(&*value_type, ResolvedType::Slice(s) if s.optional) {
            self.error(value.span().start, "the source range may be out of bounds: resolve it with ?? or if let first", None);
            return;
        }
        // A table's elements are pointers to its rows: the rows of a const table
        // are not to be written through a mutable one (as m[i] = r is refused).
        if let Some(rows) = table_row(&value_type) {
            if !type_assignable(&cell, &rows) {
                self.error(
                    value.span().start,
                    &format!(
                        "cannot copy {} into a range of {}: its rows are {}",
                        type_to_string(&value_type),
                        type_to_string(&cell),
                        type_to_string(&rows)
                    ),
                    None,
                );
                return;
            }
        }
        // An array held in registers is stored element by element; its rows are
        // values, which no row pointer can point to.
        if matches!(&*value_type, ResolvedType::Array(_)) && !Rc::ptr_eq(&cell, &elem) {
            self.error(
                value.span().start,
                &format!("cannot copy {} into a range of {}: its rows are held in registers", type_to_string(&value_type), type_to_string(&cell)),
                None,
            );
            return;
        }
        let src_len: Option<BigInt> = if let Expr::Slice(source) = value {
            self.range_length(source)
        } else {
            let arr = match &*value_type {
                ResolvedType::Pointer(p) => unwrap(&p.pointee),
                _ => value_type.clone(),
            };
            arr.as_array().and_then(|a| a.value_length()).map(big)
        };
        self.copy_lengths(target, &dst_len, src_len);
    }

    // `fill` of checkRangeAssignment
    fn fill_range(&mut self, target: &P<SliceExpr>, value: &Expr, cell: &Ty) {
        self.check_expr(value, cell, Some("fill value"));
        self.fills.insert(target.id);
    }

    // `lengths` of checkRangeAssignment
    fn copy_lengths(&mut self, target: &P<SliceExpr>, dst_len: &Option<BigInt>, src_len: Option<BigInt>) {
        match (dst_len, &src_len) {
            (Some(dst_len), Some(src_len)) => {
                if dst_len != src_len {
                    self.error(target.span.start, &format!("cannot copy {src_len} elements into a range of {dst_len}"), None);
                }
            }
            _ => self.error(
                target.span.start,
                "copying into a range needs both lengths known at compile time; use memcpy for a runtime length",
                None,
            ),
        }
    }

    // A value with no type written takes the type of what it is made of
    // (concretize). A literal that holds slices, [three, four] for pointers to
    // arrays of different lengths, holds each as a slice of its length (9.5),
    // and the rows of one written out are each that type: the literals it is
    // made of, written out or as the branches of an if or a match, are
    // converted to it, element by element.
    // checker.ts:9334
    pub(crate) fn settle_literal(&mut self, expr: &Expr, ty: &Ty) {
        let value = ungrouped(expr);
        if matches!(value, Expr::Array(_) | Expr::Repeat(_) | Expr::Tuple(_)) {
            let own = self.expr_types.get(&value.id()).cloned();
            if let Some(own) = own {
                if settles(&value, ty) && self.rows_alike(&value, ty) {
                    self.coerce(&value, &own, ty, "");
                }
            }
            return;
        }
        let bodies: Vec<Option<ArmBody>> = match &value {
            Expr::If(e) => if_bodies(e),
            Expr::Match(e) => e.arms.iter().map(|arm| Some(arm.body.clone())).collect(),
            _ => Vec::new(),
        };
        for body in &bodies {
            if let Some(tail) = body.as_ref().and_then(body_value) {
                self.settle_literal(&tail, ty);
            }
        }
    }

    // Rows written out with no type are of the first one's type: one of
    // another length is no row of it, and has no type with it in registers.
    // Data lays them out apart, as slices of their own lengths.
    // checker.ts:9353
    pub(crate) fn rows_alike(&mut self, value: &Expr, ty: &Ty) -> bool {
        let t = unwrap(ty);
        let (Expr::Array(value), ResolvedType::Array(_)) = (value, &*t) else { return true };
        let row = unwrap(&self.peel_array_size(&t));
        let Some(row_array) = row.as_array() else { return true };
        let Some(length) = row_array.value_length() else { return true };
        for element in &value.elements {
            let own = self.expr_types.get(&element.id()).cloned();
            let Some(ResolvedType::ComptimeArray(own)) = own.as_deref() else { continue };
            if own.count == length {
                continue;
            }
            let cell = unwrap(&row_array.element);
            let data = if matches!(&*cell, ResolvedType::Primitive(_)) {
                format!(", data rows: *[{}][]{} = ...", value.elements.len(), type_to_string(&cell))
            } else {
                " with data".to_string()
            };
            self.error(
                element.span().start,
                &format!(
                    "rows of different lengths: this one has {} elements and the first {}; give the rows one length, or lay them out as slices{data}",
                    js_number(own.count),
                    js_number(length)
                ),
                None,
            );
            return false;
        }
        true
    }

    // The row pointer an element of a table is (tableRow), remembered with the
    // table it is an element of, for the note an error about it gets.
    // checker.ts:9373
    pub(crate) fn row_of(&mut self, table: &Ty) -> Option<Ty> {
        let row = table_row(table);
        if let Some(row) = &row {
            self.rows_of.insert(row, table.clone());
        }
        row
    }

    // In an instance, a type parameter that is a fixed array makes [*]T, []T
    // and *[N]T tables (2.5): an element is a pointer to its row, where the
    // generic's code wants a T. The note says so and how to have rows instead.
    // checker.ts:9382
    pub(crate) fn row_note(&mut self, offset: Offset, actual: &Ty, expected: &Ty) -> Option<Vec<Note>> {
        if offset < INSTANCE_STRIDE {
            return None;
        }
        // (table, pointee)
        let table_of = |row: &Ty, value: &Ty| -> Option<(Ty, Ty)> {
            let table = self.rows_of.get(row)?.clone();
            let pointee = pointee_array(row)?;
            if type_equals(&pointee, value) {
                Some((table, pointee))
            } else {
                None
            }
        };
        // &s[i] of a table is where the row pointer is, a **[M]T where a *T
        // is wanted (4.7).
        let address_of = |address: &Ty, wanted: &Ty| -> Option<(Ty, Ty)> {
            let a = unwrap(address);
            let w = unwrap(wanted);
            match (&*a, &*w) {
                (ResolvedType::Pointer(a), ResolvedType::Pointer(w)) => table_of(&a.pointee, &unwrap(&w.pointee)),
                _ => None,
            }
        };
        let (table, pointee) = table_of(actual, expected)
            .or_else(|| table_of(expected, actual))
            .or_else(|| address_of(actual, expected))
            .or_else(|| address_of(expected, actual))?;
        let message = format!("in a {} each element is a pointer to its row (reference 2.5): {}", type_to_string(&table), rows_advice(&pointee));
        Some(vec![Note { offset, message, path: None }])
    }

    // The type of &items[i] for a slice or *[N]T: *T when the index is known to
    // be in range, otherwise ?*T (none when out of range, checked at runtime).
    // Returns null for other containers, which keep the usual rules.
    // checker.ts:9405
    pub(crate) fn address_of_index(&mut self, expr: &P<IndexExpr>) -> Option<Ty> {
        // The element of a fixed array in memory is where it is there.
        let indexed = self.infer_expr(&expr.object);
        let reached = self.reach_in_place(&expr.object, &indexed);
        let obj_type = unwrap(&self.resolved_first(expr.span.start, &reached, |_| "index".to_string()));
        let elem: Ty;
        let mutable: bool;
        let size: Option<f64>;
        let arr = pointee_array(&obj_type);
        let arr_array = arr.as_ref().and_then(|a| a.as_array());
        match (&*obj_type, arr_array) {
            (ResolvedType::Slice(s), _) => {
                elem = s.element.clone();
                mutable = s.mutable;
                size = None;
            }
            (ResolvedType::Pointer(p), Some(a)) if a.value_length().is_some() => {
                elem = a.element.clone();
                mutable = p.mutable;
                size = a.value_length();
            }
            (ResolvedType::Pointer(p), Some(a)) if a.sizes.is_none() => {
                // A many-pointer has no length: its element's address is never
                // checked, as reading the element is not (4.7). In a table ([*][M]T)
                // the element is the row pointer, so &p[i] is a **[M]T.
                let element = self.row_of(&obj_type).unwrap_or_else(|| a.element.clone());
                self.infer_index_value(&expr.index, "an index");
                self.expr_types.insert(expr.id, element.clone());
                return Some(pointer(element, false, p.mutable, false));
            }
            _ => return None,
        }
        // The element of a table is its row pointer: &m[i] is where that is.
        let elem = self.row_of(&obj_type).unwrap_or(elem);
        self.infer_index_value(&expr.index, "an index");
        self.expr_types.insert(expr.id, elem.clone());
        let idx = self.constant_in_type(&expr.index);
        let mut proven = false;
        if let Some(size) = size {
            if let Some(ComptimeValue::Int { value }) = &idx {
                if value.is_negative() || *value >= big(size) {
                    self.error(
                        expr.index.span().start,
                        &format!("index {value} out of bounds for *[{}]{}", js_number(size), type_to_string(&elem)),
                        None,
                    );
                }
                proven = true;
            } else {
                proven = self.index_in_range(expr, size);
            }
        }
        Some(pointer(elem, false, mutable, !proven))
    }

    // checker.ts:9451
    pub(crate) fn index_in_range(&mut self, expr: &P<IndexExpr>, array_size: f64) -> bool {
        let Some(idx_type) = self.expr_types.get(&expr.index.id()).cloned() else { return false };
        let ResolvedType::Primitive(p) = &*idx_type else { return false };
        if let Some(max) = p.max {
            return max <= array_size;
        }
        // A u8 or u16 can't exceed its width: a u8 always indexes a *[256]T.
        match unsigned_limit(&idx_type) {
            Some(limit) => limit <= BigInt::from(65536) && limit <= big(array_size),
            None => false,
        }
    }

    // An index is an offset in 32-bit memory: an integer no wider than that.
    // A range's bounds are the same.
    // checker.ts:9462
    pub(crate) fn infer_index_value(&mut self, index: &Expr, what: &str) -> Ty {
        let ty = self.infer_expr(index);
        let t = unwrap(&ty);
        match &*t {
            ResolvedType::ComptimeInt(c) if c.bits => {
                // A bit pattern is the u32 it stands for: ~4294967280 is 15.
                self.check_expr(index, &primitive(PrimitiveName::U32, None), None);
            }
            ResolvedType::ComptimeInt(_) => self.coerce(index, &ty, &address_type(&t), ""),
            _ => {
                if !is_integer(&t) || byte_size(&t).unwrap_or(8.0) > 4.0 {
                    self.error(
                        index.span().start,
                        &format!("{what} must be an integer of at most 32 bits, not {}", type_to_string(&ty)),
                        None,
                    );
                }
            }
        }
        ty
    }

    // A write to an element whose index isn't known to be in range, whatever
    // the element is (4.7): the element is written through its address.
    // checker.ts:9478
    pub(crate) fn unproven_write(&mut self, target: &P<IndexExpr>) {
        let container = self.expr_types.get(&target.object.id()).cloned();
        let message = match &container {
            Some(container) if matches!(&*unwrap(container), ResolvedType::Slice(_)) => {
                "writing to an element of a slice needs its index checked: use if let on its address (&s[i])".to_string()
            }
            Some(container) if framed_array(container).is_some() => format!(
                "writing to an element of {} needs its index checked: its length is only found at run time, by a scan",
                type_to_string(container)
            ),
            _ => "writing to an element needs an index known to be in range: use a constant or ranged index, or if let on its address (&xs[i])".to_string(),
        };
        self.error(target.index.span().start, &message, None);
    }

    // An index into a null-terminated *[!]T (or [!]T): its length is only
    // found at run time, by a scan for the zero element at its end, so no index
    // is known to be in range, a constant one either, as on a slice.
    // checker.ts:9490
    pub(crate) fn framed_index(&mut self, expr: &P<IndexExpr>, obj_type: &Ty, unproven: &mut dyn FnMut(&mut Self, &Ty, &str, Option<&str>) -> Ty) -> Ty {
        // `framedArray(objType) as ArrayRT`: the callers have asked
        let Some(framed) = framed_array(obj_type) else { return recovery() };
        let Some(element) = framed.as_array().map(|a| a.element.clone()) else { return recovery() };
        self.scannable(expr.span.start, obj_type);
        let shown = type_to_string(&pointer(framed.clone(), false, false, false));
        let idx = self.eval_comptime_expr(&expr.index, false);
        match idx {
            Some(ComptimeValue::Int { value }) => {
                unproven(self, &element, &format!("index {value} on {shown}"), Some(": its length is only found at run time, by a scan"))
            }
            _ => unproven(self, &element, &format!("runtime index on {shown}"), None),
        }
    }

    // The length of a *[!]T is the number of elements before the first one
    // whose bytes are all zero: a scan reads each element as one integer, so
    // it has to be 1, 2, 4 or 8 bytes wide.
    // checker.ts:9503
    pub(crate) fn scannable(&mut self, offset: Offset, obj_type: &Ty) {
        let Some(framed) = framed_array(obj_type) else { return };
        let Some(framed_element) = framed.as_array().map(|a| a.element.clone()) else { return };
        let element = table_row(obj_type).unwrap_or(framed_element);
        let width = byte_size(&element);
        if matches!(width, Some(w) if w == 1.0 || w == 2.0 || w == 4.0 || w == 8.0) {
            return;
        }
        self.error(
            offset,
            &format!(
                "cannot find the length of {}: the scan for its zero end needs elements of 1, 2, 4 or 8 bytes",
                type_to_string(&pointer(framed.clone(), false, false, false))
            ),
            None,
        );
    }

    // checker.ts:9512
    pub(crate) fn infer_index(&mut self, expr: &P<IndexExpr>) -> Ty {
        // if let and ?? resolve the index they are given, not one it is taken
        // from: in m[i][j] ?? 0 the row m[i] still has to be in range.
        let resolvable = self.inside_if_let_condition;
        self.inside_if_let_condition = false;
        let mut indexed = self.infer_expr(&expr.object);
        self.inside_if_let_condition = resolvable;
        let index = self.infer_index_value(&expr.index, "an index");
        // An index whose type has the error says nothing more, nor does one of
        // a value whose kind did not resolve. An array, or a pointer to one, of
        // elements whose type did not resolve is checked as an array: its length
        // and how it is held are known.
        if unresolved_kind(&indexed) || unresolved(&index) {
            return recovery();
        }
        // A fixed array that lies in memory is indexed at run time through its
        // address, as the *[N]T it is there. A constant index picks the element
        // where it is, as in an array held in registers.
        if !matches!(self.eval_comptime_expr(&expr.index, false), Some(ComptimeValue::Int { .. })) {
            indexed = self.reach_in_place(&expr.object, &indexed);
        }
        // A name for a slice, an array or a pointer is the type it names
        let obj_type = unwrap(&self.resolved_first(expr.span.start, &indexed, |_| "index".to_string()));

        // An element of a table is its row pointer. A row has no optional type:
        // like a value element, an index not known to be in range is resolved
        // where it is taken, with if let or ??.
        let row = self.row_of(&indexed);
        // (noOptional and unproven are unproven_index.)

        if let ResolvedType::Slice(s) = &*obj_type {
            // A slice's length is a run-time value, so no index is known to be in
            // range, a constant one either.
            let elem = s.element.clone();
            let idx = self.eval_comptime_expr(&expr.index, false);
            let shown = format!("[]{}", type_to_string(&elem));
            return match idx {
                Some(ComptimeValue::Int { value }) => {
                    self.unproven_index(expr, &row, &elem, &format!("index {value} on {shown}"), ": a slice's length is only known at run time")
                }
                _ => self.unproven_index(expr, &row, &elem, &format!("runtime index on {shown}"), ""),
            };
        }

        // An array literal indexed where it is written ([a, b][1]) is its
        // elements, held in registers as a value array's are: one is picked by
        // a constant index, and nothing is read from memory.
        if let ResolvedType::ComptimeArray(literal) = &*obj_type {
            // Its elements are written out as the type they settle on, as for a
            // let: ["ab", "cde"] holds two slices, not the pointers it is made of.
            let settled = self.concretize(&obj_type);
            self.settle_literal(&expr.object, &settled);
            let idx = self.eval_comptime_expr(&expr.index, false);
            match &idx {
                Some(ComptimeValue::Int { value }) => {
                    if value.is_negative() || *value >= big(literal.count) {
                        self.error(
                            expr.index.span().start,
                            &format!("index {value} out of bounds for [{}]{}", js_number(literal.count), type_to_string(&literal.element)),
                            None,
                        );
                    } else if !matches!(expr.index, Expr::Literal(_)) {
                        // Codegen picks the element by the index's value, which only a
                        // literal shows: [x, y][0 + 1] and [x, y][(1)] have theirs recorded.
                        self.constants.insert(expr.index.id(), idx.clone().expect("a constant"));
                    }
                }
                _ => {
                    let message = if host_in(&literal.element).is_some() {
                        format!(
                            "dynamic index on an array literal of {} — an element of an array held in registers is reached by a constant index only, and a host reference is never in memory",
                            type_to_string(&literal.element)
                        )
                    } else {
                        "dynamic index on an array literal — its elements are held in registers and picked by a constant index: lay it out in memory with & to index it at run time".to_string()
                    };
                    self.error(expr.index.span().start, &message, None);
                }
            }
            return literal.element.clone();
        }

        if let ResolvedType::Array(a) = &*obj_type {
            // A [!]T is held as its pointer, and indexed as a *[!]T is.
            if framed_array(&obj_type).is_some() {
                return self.framed_index(expr, &obj_type, &mut |c: &mut Self, elem: &Ty, problem: &str, why: Option<&str>| {
                    c.unproven_index(expr, &row, elem, problem, why.unwrap_or(""))
                });
            }
            if first_size(&a.sizes) == Some(ArraySize::Prefix) {
                self.error(
                    expr.span.start,
                    &format!("indexing {} is not supported yet: its length prefix is not read", type_to_string(&obj_type)),
                    None,
                );
                return a.element.clone();
            }
            // Multi-dimensional: [N,M]T indexed once returns *[M]T
            if let Some(sizes) = &a.sizes {
                if sizes.len() > 1 {
                    let remaining_dims = sizes[1..].to_vec();
                    return pointer(array(a.element.clone(), Some(remaining_dims)), false, false, false);
                }
            }
            // Value array [N]T: require compile-time constant index
            if let Some(n) = a.value_length() {
                let idx = self.eval_comptime_expr(&expr.index, false);
                match &idx {
                    Some(ComptimeValue::Int { value }) => {
                        if value.is_negative() || *value >= big(n) {
                            self.error(
                                expr.index.span().start,
                                &format!("index {value} out of bounds for [{}]{}", js_number(n), type_to_string(&a.element)),
                                None,
                            );
                        } else if !matches!(expr.index, Expr::Literal(_)) {
                            // Codegen picks the element by the index's value, which only a
                            // literal shows: v[1 + 1], v[(2)] and v[k] with a def the checker
                            // resolves have theirs recorded.
                            self.constants.insert(expr.index.id(), idx.clone().expect("a constant"));
                        }
                    }
                    _ => {
                        // A host reference is never in memory: no pointer or slice reaches
                        // one, so the only way to an element is a constant index.
                        let message = if host_in(&a.element).is_some() {
                            format!(
                                "dynamic index on value type [{}]{} — an element of an array held in registers is reached by a constant index only, and a host reference is never in memory",
                                js_number(n),
                                type_to_string(&a.element)
                            )
                        } else {
                            format!(
                                "dynamic index on value type [{}]{} — use a pointer or slice for dynamic access",
                                js_number(n),
                                type_to_string(&a.element)
                            )
                        };
                        self.error(expr.index.span().start, &message, None);
                    }
                }
            }
            return a.element.clone();
        }

        if let ResolvedType::Pointer(p) = &*obj_type {
            // If pointing to an array type (e.g., *[12]u32 or *[12,16]u32)
            let pointee = unwrap(&p.pointee);
            if let ResolvedType::Array(array_type) = &*pointee {
                let sizes = &array_type.sizes;
                // A packed *[NxM]T indexed once is the address of a row, a *[M]T:
                // nothing is loaded, but the row index is checked against N as any
                // other, and like a row of a table it has no optional type.
                let packed = sizes.as_ref().is_some_and(|sizes| sizes.len() > 1);
                let elem = match sizes {
                    Some(sizes) if packed => pointer(array(array_type.element.clone(), Some(sizes[1..].to_vec())), false, p.mutable, false),
                    _ => array_type.element.clone(),
                };
                let shown = if packed {
                    type_to_string(&pointer(pointee.clone(), false, false, false))
                } else {
                    // `*[${sizes?.[0]}]…`
                    format!("*[{}]{}", first_size(sizes).map_or_else(|| "undefined".to_string(), ArraySize::text), type_to_string(&elem))
                };
                // Fixed-size pointer array *[N]T: check bounds
                if let Some(ArraySize::Fixed(n)) = first_size(sizes) {
                    let idx = self.constant_in_type(&expr.index);
                    match &idx {
                        Some(ComptimeValue::Int { value }) => {
                            if value.is_negative() || *value >= big(n) {
                                self.error(expr.index.span().start, &format!("index {value} out of bounds for {shown}"), None);
                            }
                        }
                        _ => {
                            // Ranged index: statically safe if max <= array size
                            if !self.index_in_range(expr, n) {
                                let idx_type = self.expr_types.get(&expr.index.id()).cloned();
                                // A range that may pass N proves nothing, so the index is
                                // checked as one with no range is: an optional element, or
                                // one resolved by if let or ??. Elsewhere the range is what
                                // was meant to prove it, and is reported.
                                let can_be_optional = !packed && row.is_none() && matches!(&*unwrap(&elem), ResolvedType::Pointer(_) | ResolvedType::Slice(_));
                                let ranged = idx_type.as_ref().and_then(|t| t.as_primitive().and_then(|p| p.max.map(|max| (t.clone(), max))));
                                match ranged {
                                    Some((idx_type, max)) if !can_be_optional && !self.inside_if_let_condition => {
                                        self.error(
                                            expr.index.span().start,
                                            &format!(
                                                "index type {} may exceed {shown} bounds (max index {} >= {}) — narrow the index range to fit",
                                                type_to_string(&idx_type),
                                                js_number(max - 1.0),
                                                js_number(n)
                                            ),
                                            None,
                                        );
                                    }
                                    _ => {
                                        let problem = format!("runtime index on {shown}");
                                        if packed {
                                            // notOptional
                                            if !self.inside_if_let_condition && self.run_time_argument == 0 {
                                                self.error(
                                                    expr.index.span().start,
                                                    &format!("{problem} requires 'if let' or '??' (rows are not optional)"),
                                                    None,
                                                );
                                            }
                                            return elem;
                                        }
                                        return self.unproven_index(expr, &row, &elem, &problem, "");
                                    }
                                }
                            }
                        }
                    }
                } else if framed_array(&obj_type).is_some() {
                    return self.framed_index(expr, &obj_type, &mut |c: &mut Self, elem: &Ty, problem: &str, why: Option<&str>| {
                        c.unproven_index(expr, &row, elem, problem, why.unwrap_or(""))
                    });
                } else if first_size(sizes) == Some(ArraySize::Prefix) {
                    self.error(
                        expr.span.start,
                        &format!("indexing {} is not supported yet: its length prefix is not read", type_to_string(&obj_type)),
                        None,
                    );
                }
                return if packed { elem } else { row.unwrap_or(elem) };
            }
            // A *T points to one T: index 0 is that T, as .* is, and any other
            // index is past it, unchecked. A [*]T is the way to index past one.
            let one = self.eval_comptime_expr(&expr.index, false);
            if !matches!(&one, Some(ComptimeValue::Int { value }) if value.is_zero()) {
                self.error(
                    expr.index.span().start,
                    &format!(
                        "cannot index {} past its one element: read it with .*, or index a [*]{}",
                        type_to_string(&obj_type),
                        type_to_string(&p.pointee)
                    ),
                    None,
                );
            }
            return p.pointee.clone();
        }

        self.error(
            expr.span.start,
            &format!("cannot index type {} — indexing requires an array, slice, or pointer type", type_to_string(&indexed)),
            None,
        );
        primitive(PrimitiveName::I32, None)
    }

    // `unproven` of inferIndex. An index that isn't known to be in range: the
    // element is an optional when it can be one, checked when it is read;
    // otherwise if let or ?? has to resolve the index where it is taken.
    fn unproven_index(&mut self, expr: &P<IndexExpr>, row: &Option<Ty>, elem: &Ty, problem: &str, why: &str) -> Ty {
        let writing = self.writing_to.as_ref().is_some_and(|w| w.id == expr.id);
        // An element whose own type did not resolve may be one that has an
        // optional (a pointer): read, it is refused, and says nothing more. A
        // pointer or a slice to such a type is one, whatever that type is.
        if row.is_none() && is_recovery(&unwrap(elem)) && !writing {
            return recovery();
        }
        if row.is_none() && matches!(&*unwrap(elem), ResolvedType::Pointer(_) | ResolvedType::Slice(_)) {
            if self.looking > 0 && !self.unproven.contains(&expr.id) {
                self.look_unproven.push(expr.id);
            }
            self.unproven.insert(expr.id);
            return optional_of(elem);
        }
        if writing {
            self.unproven_write(expr);
        } else if !self.inside_if_let_condition && self.run_time_argument == 0 {
            let no_optional = if row.is_some() { "rows are not optional".to_string() } else { format!("no optional type for {}", type_to_string(elem)) };
            self.error(expr.index.span().start, &format!("{problem} requires 'if let' or '??'{why} ({no_optional})"), None);
        }
        row.clone().unwrap_or_else(|| elem.clone())
    }

    // if let and ?? on an index check it against a length: a many-pointer
    // ([*]T) and a pointer to one T have none, and their index is never
    // checked. The element itself may still be an optional, which is checked.
    // checker.ts:9685
    pub(crate) fn checks_something(&mut self, expr: &Expr, what: &str) {
        let Expr::Index(indexed) = expr else { return };
        let Some(obj_type) = self.expr_types.get(&indexed.object.id()).cloned() else { return };
        let u = unwrap(&obj_type);
        let ResolvedType::Pointer(p) = &*u else { return };
        if p.optional {
            return;
        }
        let pointee = unwrap(&p.pointee);
        let element = match &*pointee {
            ResolvedType::Array(a) => {
                if a.sizes.is_some() {
                    return;
                }
                a.element.clone()
            }
            _ => pointee.clone(),
        };
        if is_optional(&unwrap(&element)) {
            return;
        }
        self.error(
            expr.span().start,
            &format!("{what} has nothing to check here: {} has no length, so its index is never checked — index it directly", type_to_string(&u)),
            None,
        );
    }

    // checker.ts:9697
    pub(crate) fn infer_coalesce(&mut self, expr: &P<CoalesceExpr>) -> Ty {
        // Infer the left expression — allow runtime indexing for primitive elements
        self.inside_if_let_condition = true;
        let left_type = self.infer_expr(&expr.expr);
        self.inside_if_let_condition = false;

        self.checks_something(&expr.expr, "??");
        // Determine the unwrapped type
        let elem_type = if is_optional(&left_type) {
            unwrap_optional(&left_type)
        } else if matches!(expr.expr, Expr::Index(_)) {
            // Primitive element: leftType is already the unwrapped element type
            left_type.clone()
        } else {
            self.error(
                expr.span.start,
                &format!("?? requires an optional expression or bounds-checked index{}", null_question(&left_type)),
                None,
            );
            left_type.clone()
        };

        // Check fallback type is compatible (checkExpr handles coercion). Given
        // for the const pointer or slice the left side's value is the mutable one
        // of, the fallback is given for that too: in println(rest ?? "") nothing
        // is written through it, so "" needs no mut.
        let target = self.coalesce_targets.remove(&expr.id);
        match &target {
            Some(target) if const_of(&elem_type, target) => {
                self.check_expr(&expr.fallback, target, None);
            }
            // A look (the type of an argument that decides a type parameter) knows
            // nothing yet of what the whole is given for: what is wrong with the
            // fallback is for the check of it that follows to say.
            None if self.looking > 0 => {
                self.attempt(Some(&expr.fallback), |c| c.check_expr(&expr.fallback, &elem_type, None));
            }
            _ => {
                self.check_expr(&expr.fallback, &elem_type, None);
            }
        }

        // Record element type for codegen
        self.types.insert(type_key(expr.span.start, "CoalesceBinding"), elem_type.clone());

        elem_type
    }

    // checker.ts:9735
    pub(crate) fn infer_tuple(&mut self, expr: &P<TupleExpr>) -> Ty {
        let mut fields: Vec<ResolvedField> = Vec::new();
        for arg in &expr.elements {
            // Shorthand: (x:) means use variable x
            let value = arg_value(arg);
            let arg_type = match &value {
                Some(value) => self.infer_expr(value),
                None => void(),
            };
            // A literal not given for a struct makes its own: a name it gives is
            // the field's declaration.
            fields.push(match &arg.name {
                Some(name) if !name.is_empty() => self.declared_field_at(name, &arg_type, arg.span.start),
                _ => field(None, arg_type),
            });
        }
        // (x) is grouping, not a 1-element tuple
        if fields.len() == 1 && fields[0].name.as_deref().is_none_or(str::is_empty) {
            return fields[0].ty.clone();
        }
        tuple(fields)
    }

    // typedByContext: the elements are about to be checked against a declared
    // element type, one by one, so they aren't settled on a type here.
    // checker.ts:9752
    pub(crate) fn infer_array(&mut self, expr: &P<ArrayExpr>, typed_by_context: bool) -> Ty {
        if expr.elements.is_empty() {
            // Empty array - needs context to determine element type
            // For now, return comptime list with no elements
            return comptime_list(Vec::new());
        }

        // Infer element types and unify
        let elem_types: Vec<Ty> = expr.elements.iter().map(|e| self.infer_expr(e)).collect();
        let numbers = elem_types.iter().all(|t| is_scalar(&unwrap(t)));
        let tuples = elem_types.iter().all(|t| matches!(&*unwrap(t), ResolvedType::Tuple(_)));
        let element_type = if typed_by_context {
            self.unify_types(&elem_types)
        } else if numbers {
            self.unify_elements(&expr.elements, &elem_types)
        } else if tuples {
            self.settle_tuples(&expr.elements, &elem_types)
        } else {
            self.settle_mixed(&expr.elements, &elem_types)
        };

        // Return comptime array literal - can coerce to []T, *[N]T, [N]T
        comptime_array_literal(element_type, expr.elements.len() as f64)
    }

    // Elements of more than one kind: what unifyTypes settles on when each
    // value among them is of that type (literal rows are checked where the
    // array gets its type), else the one type they all widen to, as for
    // numbers. A constant among them meets the others' type: [0, c] is a
    // [2]?Canvas for c: ?Canvas, and [0, s] no [2]i32 holding a slice.
    // checker.ts:9777
    pub(crate) fn settle_mixed(&mut self, elements: &[Expr], types: &[Ty]) -> Ty {
        // A refused value fits whatever the others are.
        let own: Vec<Ty> = types.iter().filter(|t| !holds_refused(t)).cloned().collect();
        let ty = self.unify_types(if !own.is_empty() { own.as_slice() } else { types });
        let literal = |t: &Ty| matches!(&**t, ResolvedType::ComptimeArray(_) | ResolvedType::ComptimeList(_));
        if !types.iter().any(|t| is_comptime_number(&unwrap(t))) && types.iter().all(|t| literal(&unwrap(t)) || type_assignable(&ty, t)) {
            return ty;
        }
        // Elements with no one type are that one error, and nothing more is
        // said of them.
        let settled = self.unify_elements(elements, types);
        if self.common_type(types).odd.is_some() {
            recovery()
        } else {
            settled
        }
    }

    // The element type of an array literal of numbers with no declared type:
    // the one type they all widen to, like the branches of an if. Each element
    // is converted to it.
    // checker.ts:9792
    pub(crate) fn unify_elements(&mut self, elements: &[Expr], types: &[Ty]) -> Ty {
        if types.iter().all(is_comptime_number) {
            // All constants: the default type that holds them all.
            let ty = if types.iter().any(|t| matches!(&**t, ResolvedType::ComptimeFloat(_))) {
                self.concretize(&comptime_float(0.0))
            } else {
                self.unify_types(types)
            };
            for (i, element) in elements.iter().enumerate() {
                self.type_constant(element, &ty, &types[i], true);
            }
            return ty;
        }
        let CommonType { ty, odd } = self.common_type(types);
        if let Some(odd) = odd {
            let at = types.iter().position(|t| Rc::ptr_eq(t, &odd)).and_then(|i| elements.get(i)).unwrap_or(&elements[0]);
            self.error(
                at.span().start,
                &format!("elements have different types: {} and {} (cast one explicitly)", type_to_string(&odd), type_to_string(&ty)),
                None,
            );
            return ty;
        }
        for (i, element) in elements.iter().enumerate() {
            if !unresolved(&types[i]) {
                self.coerce(element, &types[i], &ty, "");
            }
        }
        ty
    }

    // The element type of an array literal of tuples with no declared type.
    // Tuples that agree field by field, as the branches of an if do, are of
    // the type they agree on, each converted where it stands: (1, 2) and
    // (3, 5000000000) are an (i32, i64). Ones that don't agree are of the
    // first one's type, which each tuple written out meets as it would any
    // struct where the array gets its type (see typeDefault). A field that is
    // a string, or a pointer to a fixed array, of other lengths in each tuple
    // is a slice of them, as such values are as the elements of an array by
    // themselves: ["a", "bc"] is a [2][]u8, and [("a", 1), ("bc", 2)] a
    // [2]([]u8, i32).
    // checker.ts:9819
    pub(crate) fn settle_tuples(&mut self, elements: &[Expr], types: &[Ty]) -> Ty {
        let settled = arrays_of_other_lengths_as_slices(types);
        let CommonType { ty, odd } = self.common_type(&settled);
        // The tuples met are the first one's that holds no refused value: one
        // that does fits wherever it is used, and says nothing of the others.
        let own: Vec<Ty> = settled.iter().filter(|t| !holds_refused(t)).cloned().collect();
        if odd.is_some() {
            return self.unify_types(if !own.is_empty() { &own } else { &settled });
        }
        for (i, element) in elements.iter().enumerate() {
            if !unresolved(&types[i]) {
                self.coerce(element, &types[i], &ty, "");
            }
        }
        ty
    }

    // checker.ts:9830
    pub(crate) fn infer_repeat(&mut self, expr: &P<RepeatExpr>) -> Ty {
        // [value; count] - repeat value count times
        let value_type = self.infer_expr(&expr.value);
        let count_type = self.infer_expr(&expr.count); // Type check the count expression

        // Count should be a compile-time integer; a refused one has its error
        let count_value = self.eval_comptime_expr(&expr.count, false);
        let Some(ComptimeValue::Int { value: count_int }) = &count_value else {
            if !is_recovery(&count_type) || !self.refused_value(&expr.count) {
                self.error(expr.count.span().start, "repeat count must be a compile-time integer", None);
            }
            return comptime_array(value_type);
        };

        let count = bigint_to_number(count_int);
        if count < 0.0 {
            self.error(expr.count.span().start, "repeat count cannot be negative", None);
            return comptime_array_literal(value_type, 0.0);
        }
        // As many elements and bytes as any array has, at most
        let too_long = length_problem(count_int);
        let sized = || array(value_type.clone(), Some(vec![ArraySize::Fixed(count)]));
        let bytes = if too_long.is_none() && has_own_type(&value_type) { byte_size(&sized()) } else { None };
        if too_long.is_some() || bytes.is_some_and(|bytes| bytes > MAX_ARRAY_BYTES) {
            let message = match too_long {
                Some(too_long) => too_long,
                None => array_too_large(&sized(), bytes.unwrap_or(0.0)),
            };
            self.error(expr.count.span().start, &message, None);
            return recovery();
        }
        // A count written as a constant expression ([0; k], [0; 2 * 8]) is laid
        // out and compiled as its value.
        if !matches!(expr.count, Expr::Literal(_)) {
            self.constants.insert(expr.count.id(), ComptimeValue::Int { value: count_int.clone() });
        }

        // Return comptime array literal - can coerce to []T, *[N]T, [N]T
        comptime_array_literal(value_type, count)
    }

    // checker.ts:9862
    pub(crate) fn infer_if(&mut self, expr: &P<IfExpr>) -> Ty {
        self.check_if_chain(expr, None)
    }

    // The type of an if or match with no expected type: the one type every
    // branch's value widens to. A branch that always exits has no say, and if
    // any other branch has no value, neither has the expression. Branches that
    // don't agree are an error where the value is used; in a statement they
    // just leave the expression without one.
    // checker.ts:9871
    pub(crate) fn unify_branches(&mut self, branches: &[Branch], value_used: bool) -> Ty {
        let valued: Vec<&Branch> = branches.iter().filter(|b| !body_exits(&b.body, &self.exhaustive)).collect();
        if valued.is_empty() || valued.iter().any(|b| b.ty.is_void()) {
            return void();
        }
        if valued.iter().all(|b| is_comptime_number(&b.ty)) {
            // All constants: the expression is one too, typed by where it's used.
            // Every branch takes the type that holds them all, so they agree on a
            // default when nothing else types them: -2147483648 and 2147483648
            // are an i64 together, whichever comes first.
            let constants: Vec<Ty> = valued.iter().map(|b| b.ty.clone()).collect();
            let ty = stand_in(&constants);
            for b in &valued {
                let Some(value) = body_value(&b.body) else { continue };
                self.branch_constants.insert(value.id(), b.ty.clone());
                self.type_constant(&value, &ty, &b.ty, true);
            }
            return ty;
        }
        let types: Vec<Ty> = valued.iter().map(|b| b.ty.clone()).collect();
        let common = self.common_type(&types);
        let ty = common.ty;
        let odd = common.odd.as_ref().and_then(|odd| valued.iter().find(|b| Rc::ptr_eq(&b.ty, odd)));
        if let Some(odd) = odd {
            if !value_used {
                return void();
            }
            let at = match body_value(&odd.body) {
                Some(value) => value.span().start,
                None => arm_body_start(&odd.body),
            };
            // A struct or tuple can't be cast: the fix is to say what it is.
            let fix = if matches!(&*unwrap(&odd.ty), ResolvedType::Tuple(_)) && matches!(&*unwrap(&ty), ResolvedType::Tuple(_)) {
                ": give the value its type, as in let v: T = ..., and each branch is checked against T"
            } else {
                " (cast one explicitly)"
            };
            self.error(at, &format!("branches have different types: {} and {}{fix}", type_to_string(&odd.ty), type_to_string(&ty)), None);
            return ty;
        }
        for b in &valued {
            let Some(value) = body_value(&b.body) else { continue };
            // A refused value fits wherever it is used (coerce takes its refused
            // parts to be what the type has there).
            if unresolved(&b.ty) {
                continue;
            }
            // An array literal next to a pointer or a slice is laid out as one, as
            // it is wherever it meets that type: `if c { xs } else { [] }`.
            if laid_out_literal(&value, &b.ty, &ty) {
                self.check_expr(&value, &ty, None);
            } else {
                self.coerce(&value, &b.ty, &ty, "");
            }
        }
        ty
    }

    // The one type several values, not all of them constants, widen to: the
    // widest of them. `odd` is one that doesn't widen to it, when they have no
    // such type.
    // checker.ts:9919
    pub(crate) fn common_type(&mut self, all: &[Ty]) -> CommonType {
        // A refused value fits wherever it is used: the others say what the
        // type is, and it is never the odd one. Constants alone say nothing of
        // it (they have no type of their own): with them the whole is refused,
        // or a tuple or array of refused parts where they are one (refusedShape).
        // A tuple or array literal that holds one meets the others where its
        // other parts are: its arity, its names, and the type of each other part.
        let types: Vec<Ty> = all.iter().filter(|t| !unresolved(t)).cloned().collect();
        if types.is_empty() {
            return CommonType { ty: all.first().cloned().unwrap_or_else(recovery), odd: None };
        }
        if types.len() < all.len() && types.iter().all(only_constants) {
            if let Some(shape) = refused_shape(&types) {
                return CommonType { ty: shape, odd: None };
            }
        }
        let fits = |to: &Ty, t: &Ty| type_assignable(to, &fill_refused(t, to));
        // Tuples with constants in them agree field by field, as their fields
        // would as values by themselves: (1, 0) and (0, n) are an (i32, i32).
        // A field that is a constant in each takes the default that holds them.
        // So do tuples that hold a refused value: (-true, 1) and (a, 2) are
        // whatever a is, and an i32.
        let tuples: Vec<&Ty> = types.iter().filter(|t| matches!(&***t, ResolvedType::Tuple(_))).collect();
        if tuples.len() == types.len() {
            let fields_of = |t: &Ty| -> Vec<ResolvedField> { t.as_tuple().map(|t| t.fields.clone()).unwrap_or_default() };
            let first = fields_of(tuples[0]);
            let alike = tuples.iter().all(|t| {
                let fields = fields_of(t);
                fields.len() == first.len() && fields.iter().zip(&first).all(|(f, g)| f.name == g.name)
            });
            if alike && tuples.iter().any(|t| holds_constant(t) || holds_refused(t)) {
                let mut fields: Vec<ResolvedField> = Vec::new();
                for (i, f) in first.iter().enumerate() {
                    let of: Vec<Ty> = tuples.iter().map(|t| fields_of(t)[i].ty.clone()).collect();
                    let field_type = if of.iter().all(is_comptime_number) { self.concretize(&stand_in(&of)) } else { self.common_type(&of).ty };
                    fields.push(f.with_type(field_type));
                }
                let tuple_type = tuple(fields);
                let odd = types.iter().find(|t| !fits(&tuple_type, t)).cloned();
                return CommonType { ty: tuple_type, odd };
            }
        }
        // A tuple that holds a refused value next to one of another shape is
        // the odd one, whichever comes first.
        let whole: Vec<Ty> = types.iter().filter(|t| !holds_refused(t)).cloned().collect();
        if !whole.is_empty() && whole.len() < types.len() {
            let CommonType { ty, odd } = self.common_type(&whole);
            let odd = odd.or_else(|| types.iter().find(|t| !fits(&ty, t)).cloned());
            return CommonType { ty, odd };
        }
        let mut ty = types[0].clone();
        for t in &types {
            let constant = is_comptime_number(&unwrap(t));
            if is_comptime_number(&unwrap(&ty)) || (!constant && type_assignable(t, &ty)) {
                ty = t.clone();
            }
        }
        // One value's range says nothing about the others'.
        ty = strip_max(&ty);
        // A constant too big for that type widens it, if its own default type
        // holds the rest: n and 5000000000 are an i64.
        for t in &types {
            let own = self.concretize(t);
            if is_comptime_number(t) && !type_assignable(&ty, t) && type_assignable(&own, &ty) {
                ty = own;
            }
        }
        let odd = types.iter().find(|t| !type_assignable(&ty, t)).cloned();
        CommonType { ty, odd }
    }

    // An if, its elif branches and its else: the branches are tried in order,
    // each by a condition or, in an `if let` or `elif let`, by a value that
    // may have none (ifLetArm). A condition narrows in its own branch, and in
    // the later branches where it is false (Ranged Integers); the value of an
    // `if let` or `elif let` is no condition, and narrows nothing.
    // expected: the type the value is used as, when the context gives one.
    // Each branch is then checked against it; without one the branches settle
    // on a type between them, all of them together.
    // checker.ts:9980
    pub(crate) fn check_if_chain(&mut self, expr: &P<IfExpr>, expected: Option<&Ty>) -> Ty {
        let value_used = !self.statement_exprs.contains(&expr.id);
        let mut branches: Vec<Branch> = Vec::new();
        let mut bound = true;
        // The conditions before a branch, false where it runs, and what of the
        // branches before it has run by then: their conditions, and the bindings
        // and values of an `if let` or `elif let`. A narrowing holds in a branch
        // where nothing that runs from its condition on assigns the variable: a
        // write in the branch, or a call of a nested function that writes it in
        // the branch, in its condition or binding, or in a condition or value
        // before it (N18).
        let mut seen: Vec<Expr> = Vec::new();
        let mut ran: Vec<AnyNode> = Vec::new();
        let mut arms: Vec<IfArm> = vec![IfArm::If(expr.clone())];
        arms.extend(expr.elifs.iter().map(|elif| IfArm::Elif(elif.clone())));
        for arm in &arms {
            // An `undefined` pattern is nothing a walk of the region goes into
            let mut region = ran.clone();
            region.extend(arm.pattern().map(AnyNode::from));
            region.push(AnyNode::from(arm.condition()));
            region.push(AnyNode::from(arm.then_branch()));
            let region = AnyNode::List(region);
            let bounds = self.bounds_after_all_false(&seen);
            self.with_narrowing(&bounds, &region, |c| {
                if arm.pattern().is_some() {
                    let branches = &mut branches;
                    let held = c.if_let_arm(arm, |c| c.chain_branch(arm.then_branch(), expected, value_used, branches));
                    bound = held && bound;
                    return;
                }
                c.check_condition(arm.condition());
                let narrowed = c.bounds_from(arm.condition(), true);
                c.with_narrowing(&narrowed, &region, |c| c.chain_branch(arm.then_branch(), expected, value_used, &mut branches));
            });
            if arm.pattern().is_none() {
                seen.push(arm.condition().clone());
            }
            ran.extend(arm.pattern().map(AnyNode::from));
            ran.push(AnyNode::from(arm.condition()));
        }
        if let Some(else_) = &expr.else_ {
            let mut region = ran.clone();
            region.push(AnyNode::from(else_));
            let region = AnyNode::List(region);
            let bounds = self.bounds_after_all_false(&seen);
            self.with_narrowing(&bounds, &region, |c| c.chain_branch(else_, expected, value_used, &mut branches));
        }
        // Without an else branch, the expression can't produce a value
        if expr.else_.is_none() || !bound {
            return void();
        }
        match expected {
            Some(expected) => expected.clone(),
            None => self.unify_branches(&branches, value_used),
        }
    }

    // `branch` of checkIfChain
    fn chain_branch(&mut self, body: &FuncBody, expected: Option<&Ty>, value_used: bool, branches: &mut Vec<Branch>) {
        match expected {
            Some(expected) => self.check_body_against(body, expected),
            None => {
                let body = body_of(body);
                let ty = self.infer_body(&body, value_used);
                branches.push(Branch { body, ty });
            }
        }
    }

    // An `if let` or `elif let` branch: its value is checked for having one
    // (an optional that is not none, an index or range in range), and the
    // branch runs with the name bound to it. False, with neither checked,
    // when the pattern is not one name.
    // checker.ts:10021
    pub(crate) fn if_let_arm(&mut self, arm: &IfArm, branch: impl FnOnce(&mut Self)) -> bool {
        let pattern = arm.pattern();
        if let Some(pattern) = pattern {
            if matches!(pattern.kind(), MatchPatternKind::Variant { .. } | MatchPatternKind::Constructor { .. }) {
                return self.if_let_variant(arm, pattern, branch);
            }
        }
        let arm_start = arm.span().start;
        let Some(MatchPatternKind::Binding { name, span: pattern_span }) = pattern.map(|p| p.kind()) else {
            self.error(arm_start, "if let takes a name, or a variant pattern of an enum", None);
            return false;
        };
        let condition = arm.condition();
        // Infer the value — allow runtime indexing for primitive elements
        self.inside_if_let_condition = true;
        let cond_type = self.infer_expr(condition);
        self.inside_if_let_condition = false;

        self.checks_something(condition, "if let");
        // Determine the unwrapped type
        let elem_type = if is_optional(&cond_type) {
            unwrap_optional(&cond_type)
        } else if matches!(condition, Expr::Index(_)) {
            // Primitive element: condType is already the unwrapped element type
            cond_type.clone()
        } else {
            // An enum is taken apart by its variants: a name alone binds no one.
            let hint = match &*unwrap(&cond_type) {
                ResolvedType::Enum(e) => format!(
                    ": {} is an enum, taken apart with a variant pattern, if let {} = {}",
                    type_to_string(&cond_type),
                    e.variants.first().map_or("undefined", |v| &*v.name),
                    if let Expr::Ident(ident) = condition { &*ident.name } else { "..." }
                ),
                _ => null_question(&cond_type),
            };
            self.error(arm_start, &format!("if let requires an optional expression or bounds-checked index{hint}"), None);
            cond_type.clone()
        };
        let unwrapped = elem_type;
        let elem_type = self.held_by_value(&unwrapped, pattern_span.start, |_| type_to_string(&unwrapped));

        // The binding is seen in the branch only, which is a scope of its own:
        // a `let` there is seen in that branch only too.
        let prev_scope = self.current_scope.clone();
        let then = ScopeData::new(Some(&prev_scope));
        // The binding is defined at its name, not at the value it is taken from
        self.bind_name(&then, name, Some(&elem_type), arm_start, BindingKind::IfLet, arm.id(), pattern_span.start);
        self.declare(arm.id());
        self.types.insert(type_key(condition.span().start, "IfLetBinding"), elem_type);
        self.current_scope = then;
        // try/finally: nothing is thrown through here
        branch(self);
        self.current_scope = prev_scope;
        true
    }

    // `if let Grey(b) = c` or `elif let Red = c`: the branch runs where the
    // value, an enum, is that variant, with the names bound to its fields.
    // The value is a value like any other: an index into it is checked as
    // any index is, and a variant pattern tests one thing, its variant.
    // checker.ts:10073
    pub(crate) fn if_let_variant(&mut self, arm: &IfArm, pattern: &MatchPattern, branch: impl FnOnce(&mut Self)) -> bool {
        let arm_start = arm.span().start;
        let value_type = self.infer_expr(arm.condition());
        let said = self.declared.contains(&arm.id());
        let mut error = move |c: &mut Self, message: &str| {
            if !said {
                c.error(arm_start, message, None);
            } else {
                c.errors_reported += 1;
            }
        };
        // The clash of a name with one in scope is said first, and the name is
        // still declared, as a name an if let binds is: its uses in the branch
        // are its own, and say nothing more.
        let prev_scope = self.current_scope.clone();
        let then = ScopeData::new(Some(&prev_scope));
        let mut clashes: IndexSet<Str> = IndexSet::default();
        for NameAt { name, at } in pattern_bindings(pattern, arm_start) {
            let reported = self.errors_reported;
            self.bind_name(&then, &name, None, arm_start, BindingKind::IfLet, arm.id(), at);
            if self.errors_reported > reported {
                clashes.insert(name);
            }
        }
        let found = self.variant_pattern(pattern, &value_type, arm.condition(), BindingKind::IfLet, &mut error);
        let twice = if found.bindings.is_some() { self.bound_twice_in(pattern, BindingKind::IfLet, &mut clashes, said, arm_start) } else { Vec::new() };
        self.declare(arm.id());
        let all: Vec<Binding> = match found.bindings {
            Some(bindings) => bindings,
            None => pattern_bindings(pattern, arm_start).into_iter().map(|b| Binding { name: b.name, ty: recovery(), at: b.at }).collect(),
        };
        let bindings = once_each(&all, &twice);
        for b in &bindings {
            self.bind_name(&then, &b.name, Some(&b.ty), arm_start, BindingKind::IfLet, arm.id(), b.at);
        }
        self.current_scope = then;
        // try/finally: nothing is thrown through here
        branch(self);
        self.current_scope = prev_scope;
        true
    }

    // boundTwice, with the `error` of an arm (said once for a declaration) and
    // `(at) => this.firstDeclared(at)`: the two callbacks both reach the
    // context, one after the other.
    fn bound_twice_in(&mut self, pattern: &MatchPattern, kind: BindingKind, clashes: &mut IndexSet<Str>, said: bool, arm_start: Offset) -> Vec<Str> {
        let context = RefCell::new(self);
        let mut error = |message: &str| {
            let mut c = context.borrow_mut();
            if !said {
                c.error(arm_start, message, None);
            } else {
                c.errors_reported += 1;
            }
        };
        let mut where_ = |at: Offset| context.borrow_mut().first_declared(at, None);
        bound_twice(pattern, kind, clashes, &mut error, &mut where_)
    }

    // checker.ts:10105
    pub(crate) fn check_body_against(&mut self, body: &FuncBody, expected: &Ty) {
        match body {
            FuncBody::Block(block) => self.in_block(&block.stmts, |c| c.check_block_against(block, expected)),
            FuncBody::Arrow(arrow) => {
                self.check_expr(&arrow.expr, expected, None);
            }
        }
    }

    // checker.ts:10110
    pub(crate) fn check_block_against(&mut self, body: &P<Block>, expected: &Ty) {
        for stmt in body.stmts.iter().take(body.stmts.len().saturating_sub(1)) {
            self.check_stmt(stmt, false);
        }
        let last = body.stmts.last();
        if let Some(Statement::Expression(last)) = last {
            self.statement_exprs.shift_remove(&last.expr.id());
            self.check_expr(&last.expr, expected, None);
            return;
        }
        if let Some(last) = last {
            self.check_stmt(last, false);
        }
        let wanted = !expected.is_void() && !matches!(&**expected, ResolvedType::Tuple(t) if t.fields.is_empty());
        if wanted && !body_exits(&ArmBody::Body(FuncBody::Block(body.clone())), &self.exhaustive) {
            let at = last.map_or(body.span.start, |last| last.span().start);
            self.error(at, &format!("this branch has no value: expected {}", type_to_string(expected)), None);
        }
    }

    // valueUsed: whether something takes the value of the body's last expression.
    // checker.ts:10128
    pub(crate) fn infer_body(&mut self, body: &ArmBody, value_used: bool) -> Ty {
        let expr = match body {
            ArmBody::Body(FuncBody::Block(block)) => {
                return self.in_block(&block.stmts, |c| {
                    let count = block.stmts.len();
                    for (i, stmt) in block.stmts.iter().enumerate() {
                        c.check_stmt(stmt, value_used && i == count - 1);
                    }
                    // Block's type is the last expression statement, if any
                    match block.stmts.last() {
                        Some(Statement::Expression(last)) => c.expr_types.get(&last.expr.id()).cloned().unwrap_or_else(void),
                        _ => void(),
                    }
                });
            }
            ArmBody::Body(FuncBody::Arrow(arrow)) => &arrow.expr,
            ArmBody::Expr(expr) => expr,
        };
        if value_used {
            self.statement_exprs.shift_remove(&expr.id());
        } else {
            self.statement_exprs.insert(expr.id());
        }
        self.infer_expr(expr)
    }

    // A literal pattern is compared with the subject, so it has to be a value
    // of the subject's type; a variant pattern names a variant of the
    // subject's enum, and takes its payload apart. The names a pattern binds
    // are its arm's own, and no more free to take than those of a `for`.
    // Gives each arm's bindings, which its body is checked with (inArm).
    // checker.ts:10153
    pub(crate) fn check_match_subject(&mut self, expr: &P<MatchExpr>) -> Vec<Vec<Binding>> {
        let mut subject_type = self.infer_expr(&expr.subject);
        // A constant subject (1, a def, a fixed array's len) has no type for the
        // patterns to be compared in: it takes its default one, as the
        // initializer of a let without a type does.
        if is_comptime_number(&subject_type) {
            let ty = self.concretize(&subject_type);
            self.type_constant(&expr.subject, &ty, &subject_type, false);
            subject_type = ty;
        }
        let subject = unwrap(&strip_max(&subject_type));
        let mut covered: IndexSet<usize> = IndexSet::default();
        let mut catch_all = false;
        // An unknown variant or a name as the whole pattern leaves what the
        // arms cover unknown: no coverage error is added to it.
        let mut unknown_cover = false;
        let mut arm_bindings: Vec<Vec<Binding>> = Vec::new();
        for arm in &expr.arms {
            let arm_start = arm.span.start;
            let mut bindings: Vec<Binding> = Vec::new();
            // A name that clashes is that one error, and is still declared: its
            // uses in the arm are its own, and say nothing more. Each name is
            // defined where it stands, as ownNamesOf has it: a later clash is told
            // what that one could not take (see ownFirst)
            let mut clashes: IndexSet<Str> = IndexSet::default();
            let before = self.errors_reported;
            let names: Vec<NameAt> = arm.patterns.iter().flat_map(|p| pattern_bindings(p, arm_start)).collect();
            for NameAt { name, at } in &names {
                let reported = self.errors_reported;
                let scope = self.current_scope.clone();
                self.bind_name(&scope, name, None, arm_start, BindingKind::Match, arm.id, *at);
                if self.errors_reported > reported {
                    clashes.insert(name.clone());
                }
            }
            // A name an accepted pattern binds twice
            let mut twice: Vec<Str> = Vec::new();
            let clashed = self.errors_reported > before;
            let said = self.declared.contains(&arm.id);
            self.declare(arm.id);
            let mut error = move |c: &mut Self, message: &str| {
                if !said {
                    c.error(arm_start, message, None);
                } else {
                    c.errors_reported += 1;
                }
            };
            let mut refused = false;
            for pattern in &arm.patterns {
                let value = match pattern.kind() {
                    MatchPatternKind::Wildcard => {
                        catch_all = true;
                        continue;
                    }
                    // Only a number, a bool or _ is compared: a tuple pattern would
                    // never match.
                    MatchPatternKind::Tuple { elements, quoted } => {
                        let what = if *quoted {
                            let codepoints: Vec<u32> = elements
                                .iter()
                                .map(|e| match e {
                                    MatchPatternElement::Positional { pattern } => match pattern.kind() {
                                        MatchPatternKind::Literal { value: LiteralValue::Int { value, .. } } => value.to_u32().unwrap_or(0),
                                        _ => 0,
                                    },
                                    _ => 0,
                                })
                                .collect();
                            format!("{} is a tuple of codepoints, and ", spell_codepoints(&codepoints, '\''))
                        } else {
                            String::new()
                        };
                        error(self, &format!("{what}match cannot compare a tuple pattern yet: compare one field at a time"));
                        refused = true;
                        continue;
                    }
                    MatchPatternKind::Binding { .. } => {
                        // Said where the name does not clash: a clash is the one error.
                        if !clashed {
                            error(self, "a name as the whole pattern is not implemented: write _ and use the subject");
                        }
                        refused = true;
                        unknown_cover = true;
                        continue;
                    }
                    MatchPatternKind::Variant { .. } | MatchPatternKind::Constructor { .. } => {
                        let found = self.variant_pattern(pattern, &subject_type, &expr.subject, BindingKind::Match, &mut error);
                        if found.unknown {
                            unknown_cover = true;
                        }
                        if let Some(index) = found.index {
                            covered.insert(index);
                        }
                        match found.bindings {
                            None => refused = true,
                            Some(found_bindings) => {
                                twice.extend(self.bound_twice_in(pattern, BindingKind::Match, &mut clashes, said, arm_start));
                                bindings.extend(found_bindings);
                            }
                        }
                        continue;
                    }
                    MatchPatternKind::Literal { value } => value,
                };
                let ty = match value {
                    LiteralValue::Int { value, .. } => Some(comptime_int(value.clone(), false)),
                    LiteralValue::Float { value, .. } => Some(comptime_float(*value)),
                    LiteralValue::Bool { .. } => Some(bool_type()),
                    LiteralValue::String { .. } => None,
                };
                let comparable = matches!(&*subject, ResolvedType::Primitive(_)) && byte_size(&subject).unwrap_or(16.0) <= 8.0;
                if !ty.as_ref().is_some_and(|ty| comparable && type_assignable(&subject, ty)) {
                    let shown = ty.as_ref().map_or_else(|| "a string".to_string(), type_to_string);
                    let hint = match value {
                        LiteralValue::String { bytes } if is_integer(&subject) => format!(" — {}", not_a_character(bytes)),
                        _ => String::new(),
                    };
                    error(
                        self,
                        &format!("cannot match {} against {shown}{hint}{}", type_to_string(&subject_type), null_question(&subject_type)),
                    );
                }
            }
            // An arm of several patterns matches where any of them does, and
            // binds nothing: which pattern matched is not known in its body.
            if arm.patterns.len() > 1 && !bindings.is_empty() && !refused {
                let binding = arm.patterns.iter().find(|p| !pattern_bindings(p, arm_start).is_empty());
                let shown = binding.map_or_else(|| "it".to_string(), pattern_text);
                error(self, &format!("an arm of several patterns binds no names: give {shown} an arm of its own"));
                refused = true;
            }
            // A refused pattern still declares the names it would bind, as refused
            // values: their uses say nothing more.
            if refused {
                let all: Vec<Binding> = arm
                    .patterns
                    .iter()
                    .flat_map(|p| pattern_bindings(p, arm_start))
                    .map(|b| Binding { name: b.name, ty: recovery(), at: b.at })
                    .collect();
                arm_bindings.push(once_each(&all, &twice));
            } else {
                arm_bindings.push(once_each(&bindings, &twice));
            }
        }
        // A match on an enum handles every variant, or has a _ arm.
        if let ResolvedType::Enum(subject_enum) = &*subject {
            let missing: Vec<Str> = subject_enum.variants.iter().enumerate().filter(|(k, _)| !covered.contains(k)).map(|(_, v)| v.name.clone()).collect();
            if catch_all || missing.is_empty() {
                self.exhaustive.insert(expr.id);
            } else if !unknown_cover && !self.declared.contains(&expr.id) {
                self.error(
                    expr.span.start,
                    &format!(
                        "match on {} does not handle {}: add an arm for each, or a _ arm",
                        type_to_string(&subject_type),
                        spoken(&missing, "and")
                    ),
                    None,
                );
            }
            self.declare(expr.id);
        }
        arm_bindings
    }

    // A variant pattern, Red or Rgb(r, g, b), on a value of `valueType`: the
    // variant it names, by its tag, and the names it binds with their fields'
    // types, null where the pattern is refused (said through `error`).
    // `unknown`: it names no variant of the enum.
    // checker.ts:10267
    pub(crate) fn variant_pattern(&mut self, pattern: &MatchPattern, value_type: &Ty, value: &Expr, context: BindingKind, error: &mut dyn FnMut(&mut Self, &str)) -> VariantPattern {
        let e = unwrap(&strip_max(value_type));
        if is_recovery(value_type) {
            return no_variant(None, false);
        }
        // `pattern.type`, where it is written, and a constructor's parts
        let (pattern_type, pattern_span, parts): (&Str, Span, Option<&Vec<MatchPatternElement>>) = match pattern.kind() {
            MatchPatternKind::Variant { ty, span } => (ty, *span, None),
            MatchPatternKind::Constructor { ty, elements, span } => (ty, *span, Some(elements)),
            // `AST.MatchPattern & { kind: 'variant' | 'constructor' }`
            _ => return no_variant(None, false),
        };
        let ResolvedType::Enum(enum_type) = &*e else {
            // A type whose name is declared twice (a type and an enum) has that
            // error: which one the pattern meant is not known.
            if let ResolvedType::Named(named) = &**value_type {
                if self.contested.contains(&named.name) {
                    return no_variant(None, true);
                }
            }
            // A struct's constructor pattern compares fields, which nothing does yet.
            let sym = self.lookup(pattern_type);
            let names_struct = sym.as_ref().is_some_and(|sym| match &**sym {
                Symbol::Type { ty, .. } => matches!(&*unwrap(&ty.get()), ResolvedType::Tuple(_)),
                _ => false,
            });
            if parts.is_some() && names_struct {
                self.record_reference(pattern_type, pattern_span.start, true, None);
                let message = if context == BindingKind::Match {
                    "match cannot compare a struct pattern yet: compare one field at a time".to_string()
                } else {
                    format!(
                        "if let cannot compare a struct pattern yet: take it apart with let {} = {}",
                        struct_pattern_hint(pattern),
                        expr_text(value).unwrap_or_else(|| "...".to_string())
                    )
                };
                error(self, &message);
                return no_variant(None, false);
            }
            let pointee = match &*e {
                ResolvedType::Pointer(p) => Some(unwrap(&p.pointee)),
                _ => None,
            };
            if pointee.is_some_and(|pointee| matches!(&*pointee, ResolvedType::Enum(_))) {
                error(
                    self,
                    &format!(
                        "cannot match {} against the variant pattern {pattern_type}: match what it points to, {}.*",
                        type_to_string(value_type),
                        expr_text(value).unwrap_or_else(|| "...".to_string())
                    ),
                );
                return no_variant(None, false);
            }
            error(
                self,
                &format!("cannot match {} against the variant pattern {pattern_type}: only an enum has variants", type_to_string(value_type)),
            );
            return no_variant(None, false);
        };
        let index = enum_type.variants.iter().position(|v| v.name == *pattern_type);
        // An enum whose name is declared twice is the first declaration: a
        // variant of the one left out has that error.
        let Some(index) = index else {
            if enum_type.name.as_ref().is_some_and(|name| self.contested.contains(name)) && self.left_out_variants.contains(pattern_type) {
                return no_variant(None, true);
            }
            let names: Vec<Str> = enum_type.variants.iter().map(|v| v.name.clone()).collect();
            error(
                self,
                &format!("{} has no variant '{pattern_type}': its variants are {}", type_to_string(value_type), spoken(&names, "and")),
            );
            return no_variant(None, true);
        };
        self.pattern_variants.insert(pattern, index);
        self.pattern_enums.insert(pattern_span.start, strip_max(value_type));
        self.record_variant_use(&e, index, pattern_span.start);
        let variant = &enum_type.variants[index];
        let Some(parts) = parts else { return VariantPattern { index: Some(index), bindings: Some(Vec::new()), unknown: false } };
        let Some(fields) = &variant.fields else {
            error(self, &format!("{0} is a unit variant: its pattern is {0}, without parentheses", variant.name));
            return no_variant(Some(index), false);
        };
        // A part is a name or _, nothing else.
        let inner = |part: &MatchPatternElement| -> Option<MatchPattern> {
            match part {
                MatchPatternElement::NamedShort { .. } => None,
                MatchPatternElement::Named { pattern, .. } | MatchPatternElement::Positional { pattern } => Some(pattern.clone()),
            }
        };
        if parts
            .iter()
            .any(|part| inner(part).is_some_and(|p| !matches!(p.kind(), MatchPatternKind::Binding { .. } | MatchPatternKind::Wildcard)))
        {
            error(self, "a part of a variant pattern is a name or _: compare the value in the arm");
            return no_variant(Some(index), false);
        }
        let by_name = parts.iter().filter(|part| !matches!(part, MatchPatternElement::Positional { .. })).count();
        if by_name > 0 && by_name < parts.len() {
            error(self, "a variant pattern takes its parts all by position or all by name");
            return no_variant(Some(index), false);
        }
        let mut bindings: Vec<Binding> = Vec::new();
        if by_name == 0 {
            if parts.len() != fields.len() {
                error(
                    self,
                    &format!(
                        "{} has {} field{}, but the pattern has {}: give each a name or _",
                        variant.name,
                        fields.len(),
                        if fields.len() == 1 { "" } else { "s" },
                        parts.len()
                    ),
                );
                return no_variant(Some(index), false);
            }
            for (j, part) in parts.iter().enumerate() {
                if let Some(p) = inner(part) {
                    if let MatchPatternKind::Binding { name, span } = p.kind() {
                        bindings.push(Binding { name: name.clone(), ty: fields[j].ty.clone(), at: span.start });
                    }
                }
            }
            return VariantPattern { index: Some(index), bindings: Some(bindings), unknown: false };
        }
        let mut taken: HashSet<usize> = HashSet::default();
        for part in parts {
            let (part_field, part_span) = match part {
                MatchPatternElement::Positional { .. } => continue,
                MatchPatternElement::Named { field, span, .. } | MatchPatternElement::NamedShort { field, span } => (field, *span),
            };
            let Some(j) = fields.iter().position(|f| f.name.as_ref() == Some(part_field)) else {
                let names: Vec<Option<Str>> = fields.iter().map(|f| f.name.clone()).collect();
                let hint = if names.iter().all(Option::is_none) {
                    ", whose fields have no names: give the parts by position".to_string()
                } else if names.len() == 1 {
                    format!(", whose only field is {}", names[0].as_deref().unwrap_or("null"))
                } else {
                    let shown: Vec<Str> = names.iter().map(|n| n.clone().unwrap_or_else(|| Str::from("_"))).collect();
                    format!(", whose fields are {}", spoken(&shown, "and"))
                };
                error(self, &format!("field '{part_field}' not found in {}{hint}", variant.name));
                return no_variant(Some(index), false);
            };
            if taken.contains(&j) {
                error(self, &format!("{}: field '{part_field}' is given twice", variant.name));
                return no_variant(Some(index), false);
            }
            taken.insert(j);
            self.used_field(&fields[j], part_span.start);
            if matches!(part, MatchPatternElement::NamedShort { .. }) {
                bindings.push(Binding { name: part_field.clone(), ty: fields[j].ty.clone(), at: part_span.start });
            } else if let Some(p) = inner(part) {
                if let MatchPatternKind::Binding { name, span } = p.kind() {
                    bindings.push(Binding { name: name.clone(), ty: fields[j].ty.clone(), at: span.start });
                }
            }
        }
        VariantPattern { index: Some(index), bindings: Some(bindings), unknown: false }
    }

    // A use of a variant in a pattern: of the module's variant where the
    // subject's enum is the module's own (rename and references find it).
    // checker.ts:10366
    pub(crate) fn record_variant_use(&mut self, e: &Ty, index: usize, at: Offset) {
        let Some(name) = e.as_enum().and_then(|en| en.variants.get(index)).map(|v| v.name.clone()) else { return };
        let Some(sym) = self.module_scope.get(&name) else { return };
        // The module's enum, or one alike (a module restates an enum it takes
        // from another, which is the same type: identity is structural)
        let same = match &*sym {
            Symbol::Variant { ty, index: own } => *own == index && type_equals(&unwrap(&ty.get()), e),
            _ => false,
        };
        if same {
            self.record_reference(&name, at, true, None);
        }
    }

    // Runs `check` with an arm's bindings in a scope of its own, which its
    // body alone sees. A `let` in the body is declared around it, as a let in
    // the body of a `for` is (letScope).
    // checker.ts:10377
    pub(crate) fn in_arm<T>(&mut self, arm: &P<MatchArm>, bindings: &[Binding], check: impl FnOnce(&mut Self) -> T) -> T {
        if bindings.is_empty() {
            return check(self);
        }
        let prev_scope = self.current_scope.clone();
        let scope = ScopeData::new_bindings(Some(&prev_scope));
        for b in bindings {
            self.bind_name(&scope, &b.name, Some(&b.ty), arm.span.start, BindingKind::Match, arm.id, b.at);
        }
        self.current_scope = scope;
        // try/finally: nothing is thrown through here
        let checked = check(self);
        self.current_scope = prev_scope;
        checked
    }
}

// What `bound` of inferSlice gives: `{ value: bigint | null; max: bigint | null }`
#[derive(Clone)]
struct RangeBound {
    value: Option<BigInt>,
    max: Option<BigInt>,
}
