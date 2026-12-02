//! codegen.ts 286–2094: expressions, enums in registers and in memory,
//! loads and stores, binary and unary operators, builtins, calls, places.
//! See `mod.rs` for the rules. Ported in `mod.rs` and not here: the regexes
//! and constants of this range, `number_text`, `float_text`, `limbs`,
//! `inline_wide_op`, `try_split_multi_value`, `split_multi_value`,
//! `is_statement`, `scratch_local`, `control_depth`, `nesting_of`,
//! `decimal_float`, `check_nesting`, `in_module`, `is_simple` …
//! `writes_memory`, `sets_local_of`, `commutes`, `at_offset`,
//! `lookup_expr_type`, `value_type`.

#![allow(dead_code, unused_variables, unused_imports)]

use std::cell::Cell;

use super::*;
use crate::loader::is_source_import;
use crate::types::PrimitiveName;
use crate::utils::{bigint_low_u64, bigint_to_number, f32_of};
use crate::wide_int::{wide_call, wide_helper_name};

// === JavaScript text ===

// What JavaScript's `\s` and `trim` take for white space
pub(crate) fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

// `s.trimEnd()` and `s.trim()`
fn js_trim_end(s: &str) -> &str {
    s.trim_end_matches(is_js_space)
}
fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

// `Number(text)` of a token of WAT (no white space in it)
fn js_number_of(text: &str) -> f64 {
    let body = text.strip_prefix(['+', '-']).unwrap_or(text);
    if body == "Infinity" {
        return if text.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    if body.len() == text.len() {
        for (prefixes, radix) in [(["0x", "0X"], 16), (["0o", "0O"], 8), (["0b", "0B"], 2)] {
            if let Some(digits) = prefixes.iter().find_map(|p| text.strip_prefix(p)) {
                return match BigInt::parse_bytes(digits.as_bytes(), radix) {
                    Some(n) if !digits.is_empty() && !digits.starts_with(['+', '-']) && !digits.contains('_') => bigint_to_number(&n),
                    _ => f64::NAN,
                };
            }
        }
    }
    if js_re!(r"^(?:\d+\.?\d*(?:[eE][+-]?\d+)?|\.\d+(?:[eE][+-]?\d+)?)$").is_match(body) {
        return text.parse::<f64>().unwrap_or(f64::NAN);
    }
    f64::NAN
}

// `BigInt(text)` of a token of WAT. Panics where JavaScript throws.
fn js_bigint_of(text: &str) -> BigInt {
    let parsed = if let Some(digits) = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        if digits.is_empty() || digits.starts_with(['+', '-']) || digits.contains('_') {
            None
        } else {
            BigInt::parse_bytes(digits.as_bytes(), 16)
        }
    } else if js_re!(r"^[+-]?\d+$").is_match(text) {
        BigInt::parse_bytes(text.as_bytes(), 10)
    } else {
        None
    };
    match parsed {
        Some(n) => n,
        None => panic!("Cannot convert {text} to a BigInt"),
    }
}

// `(expr as any).dataId ?? expr.span.start`
fn data_id_of(expr: &Expr) -> Offset {
    let id = match expr {
        Expr::Literal(e) => e.data_id.get(),
        Expr::Array(e) => e.data_id.get(),
        Expr::Repeat(e) => e.data_id.get(),
        _ => None,
    };
    id.unwrap_or(expr.span().start)
}

// `{ kind: 'IdentExpr', name, span }`: a node made up on the spot, in no table
fn made_ident(name: &Str, span: ast::Span) -> P<ast::IdentExpr> {
    Rc::new(ast::IdentExpr { id: ast::fresh_id(), span, name: name.clone() })
}

// `array.slice(from, to)`, which takes what there is
fn slice_of<T>(items: &[T], from: usize, to: usize) -> &[T] {
    let to = to.min(items.len());
    &items[from.min(to)..to]
}

// Whether a type is a fixed array that is a value: [N]T
fn is_value_array_type(u: &ResolvedType) -> bool {
    u.as_array().is_some_and(types::is_value_array)
}

// `${type} has no fixed size in memory`
fn no_fixed_size(ty: &Ty) -> ! {
    panic!("{} has no fixed size in memory", types::type_to_string(ty))
}

// === Expression Codegen ===

// codegen.ts:286
pub fn expr_to_wat(expr: &Expr, ctx: &mut CodegenContext) -> String {
    let widen = widening_of(expr, ctx);
    let wat = widen(&expr_value_to_wat(expr, ctx));
    // A constant in a global's initializer has to be constant instructions.
    // Where it isn't as written (1 + 1, an integer widened to a float), the
    // checker has worked out its value. Parentheses have the value of what is
    // inside them, which gives it already where that is where it widens.
    let constants = ctx.constants;
    if let Some(constant) = constants.get(&expr.id()) {
        if !CONSTANTS.is_match(&wat) {
            if let Some(ty) = value_type(expr, ctx) {
                if let Some(text) = constant_to_wat(constant, &ty) {
                    if !text.is_empty() {
                        return text;
                    }
                }
            }
        }
    }
    wat
}

// codegen.ts:305
// Every implicit widening happens here: the checker says which expressions
// meet a wider type (as an operand, an argument, an initializer, a branch).
// Gives what takes an expression's value from its own type to that one.
pub(crate) fn widening_of(expr: &Expr, ctx: &mut CodegenContext) -> Box<dyn Fn(&str) -> String> {
    let to = ctx.coercions.get(&expr.id()).cloned();
    let from = if to.is_some() { lookup_expr_type(expr, ctx) } else { None };
    // An integer up to 32 bits already fills its i32: widening one within that
    // costs nothing.
    match (to, from) {
        (Some(to), Some(from)) if type_to_wasm(&from).join(",") != type_to_wasm(&to).join(",") => Box::new(move |wat| emit_conversion(wat, &from, &to)),
        _ => Box::new(|wat| wat.to_string()),
    }
}

// codegen.ts:314
pub(crate) fn expr_value_to_wat(expr: &Expr, ctx: &mut CodegenContext) -> String {
    // A place in memory reached through its address (p.items[i], &p.pos) is
    // that address: nothing is loaded.
    if ctx.addressed.contains(&expr.id()) {
        return match lvalue_address_of(expr, ctx) {
            Some(address) => address,
            None => panic!("Cannot find the address of this place at offset {}", expr.span().start),
        };
    }
    match expr {
        Expr::Literal(e) => literal_to_wat(e, ctx),
        Expr::Ident(e) => ident_to_wat(e, ctx),
        Expr::Binary(e) => binary_to_wat(e, ctx),
        Expr::Unary(e) => unary_to_wat(e, ctx),
        Expr::Call(e) => call_to_wat(e, ctx),
        Expr::Member(e) => member_to_wat(e, ctx),
        Expr::Index(e) => index_to_wat(e, ctx),
        Expr::Slice(e) => slice_to_wat(e, ctx),
        Expr::Coalesce(e) => coalesce_to_wat(e, ctx),
        Expr::If(e) => if_expr_to_wat(e, ctx),
        Expr::Tuple(e) => tuple_to_wat(e, ctx),
        Expr::Group(e) => expr_to_wat(&e.expr, ctx),
        Expr::Cast(e) => cast_to_wat(e, ctx),
        Expr::Annotation(e) => {
            let ann_type = lookup_expr_type(expr, ctx);
            if let Some(ann_type) = ann_type.filter(|t| matches!(&**t, ResolvedType::Slice(_))) {
                let id = data_id_of(&e.expr);
                if let Some(reference) = ctx.literal_refs.get(&id).copied() {
                    return literal_slice_to_wat(&reference, &ann_type);
                }
            }
            expr_to_wat(&e.expr, ctx)
        }
        Expr::Array(e) => array_to_wat(e, ctx),
        Expr::Repeat(e) => repeat_to_wat(e, ctx),
        Expr::Match(e) => match_to_wat(e, ctx),
        Expr::Sizeof(e) => sizeof_to_wat(e, ctx),
        Expr::SizeofData(_) => format!("(i32.const {})", ctx.data_section_size.unwrap_or(0)),
        Expr::Type(_) => panic!("Unhandled expression kind: {}", expr.kind()),
    }
}

// codegen.ts:374
pub(crate) fn literal_to_wat(expr: &P<ast::LiteralExpr>, ctx: &mut CodegenContext) -> String {
    let as_expr = Expr::Literal(expr.clone());
    match &expr.value {
        ast::LiteralValue::Int { value, .. } => {
            // Type must be concretized before codegen
            let Some(ty) = lookup_expr_type(&as_expr, ctx) else {
                panic!("Missing type for integer literal at offset {}", expr.span.start);
            };
            // 0 where a host reference is wanted is the null one.
            if matches!(&*unwrap(&ty), ResolvedType::Host(_)) {
                return "(ref.null extern)".to_string();
            }
            let wt = type_to_wasm_single(&ty);
            let np = wide_int_parts(&ty);
            if np > 0 {
                // BigInt.asIntN(64, (val >> BigInt(i * 64)) & 0xFFFFFFFFFFFFFFFFn)
                let parts: Vec<String> = (0..np).map(|i| format!("(i64.const {})", bigint_low_u64(&(value >> (i * 64))) as i64)).collect();
                return parts.join(" ");
            }
            format!("({wt}.const {value})")
        }

        ast::LiteralValue::Float { value, f32 } => {
            let Some(ty) = lookup_expr_type(&as_expr, ctx) else {
                panic!("Missing type for float literal at offset {}", expr.span.start);
            };
            let wt = type_to_wasm_single(&ty);
            format!("({wt}.const {})", float_const_text(wt, *value, *f32))
        }

        ast::LiteralValue::Bool { value } => format!("(i32.const {})", if *value { 1 } else { 0 }),

        ast::LiteralValue::String { .. } => {
            let id = data_id_of(&as_expr);
            if let Some(reference) = ctx.literal_refs.get(&id).copied() {
                if let Some(ty) = lookup_expr_type(&as_expr, ctx).filter(|t| matches!(&**t, ResolvedType::Slice(_))) {
                    return literal_slice_to_wat(&reference, &ty);
                }
                return format!("(i32.const {})", js_number(reference.ptr));
            }
            "(i32.const 0)".to_string()
        }
    }
}

// codegen.ts:438
// A float constant of a wasm type as WAT writes it. An f32 is the f32 the
// compiler holds, as data lays it out (the f32 nearest the decimals written,
// ties to even), in text that reads back as exactly that f32: an f64's
// shortest text may lie on the other side of the midpoint of two f32s, and
// wabt would round it to the other (1.000000059604644775390625, halfway
// between 1 and the next f32, is 1, and the f64's text 1.0000000596046448
// would be the next).
/// `value` and `f32` are those of a float literal's value or of a float
/// constant (`utils::f32_of`).
pub(crate) fn float_const_text(wt: &str, value: f64, f32: Option<f64>) -> String {
    number_text(if wt == "f32" { f32_of(value, f32) } else { value })
}

// codegen.ts:443
// A literal that lies in the data section, as the slice over all of it.
/// `ty` is a slice.
pub(crate) fn literal_slice_to_wat(reference: &DataRef, ty: &Ty) -> String {
    let Some(slice) = ty.as_slice() else { panic!("not a slice: {}", types::type_to_string(ty)) };
    format!("(i32.const {}) (i32.const {})", js_number(reference.ptr), js_number(crate::data_pack::literal_length(reference, &slice.element)))
}

// === Enums in registers ===

// codegen.ts:450
// The enum a value of an enum type is
/// Gives the enum type itself (unwrapped): take it apart with `as_enum()`.
pub(crate) fn enum_of(ty: Option<&Ty>) -> Ty {
    match ty.map(unwrap) {
        Some(e) if e.as_enum().is_some() => e,
        _ => panic!("not an enum: {}", ty.map_or_else(|| "no type".to_string(), types::type_to_string)),
    }
}

// codegen.ts:460
// A value of wasm type `from` put into a slot of type `to` (into) or taken
// out of it (out), bit for bit (reference 2.9). A constant is converted when
// the program is compiled, to the bits the conversion gives at run time: a
// global's initializer is a constant instruction.
pub(crate) fn to_slot(wat: &str, from: &str, to: &str, way: SlotWay) -> String {
    let conversion = types::slot_conversion(from, to);
    let ops = match way {
        SlotWay::Into => conversion.into,
        SlotWay::Out => conversion.out,
    };
    if ops.is_empty() {
        return wat.to_string();
    }
    if let Some(folded) = fold_conversion(wat, &ops) {
        return folded;
    }
    ops.iter().fold(wat.to_string(), |inner, op| format!("({op} {inner})"))
}

// codegen.ts:470
// A constant instruction with the conversions applied, or None where `wat`
// is no constant
pub(crate) fn fold_conversion(wat: &str, ops: &[&str]) -> Option<String> {
    let m = js_re!(r"^\(([if](?:32|64))\.const ([^\s()]+)\)$").captures(wat)?;
    let mut ty = m[1].to_string();
    // The bits, as the DataView holds them: never more than 64
    let mut bits: u64;
    if ty == "i32" || ty == "i64" {
        bits = bigint_low_u64(&js_bigint_of(&m[2]));
        if ty == "i32" {
            bits &= 0xFFFF_FFFF;
        }
    } else {
        let text = &m[2];
        let v = match text {
            "nan" => f64::NAN,
            "inf" => f64::INFINITY,
            "-inf" => f64::NEG_INFINITY,
            _ => js_number_of(text),
        };
        if ty == "f32" {
            bits = (v as f32).to_bits() as u64;
        } else {
            bits = v.to_bits();
        }
    }
    for op in ops {
        match *op {
            "i64.extend_i32_u" => ty = "i64".to_string(),
            "i32.wrap_i64" => {
                bits &= 0xFFFF_FFFF;
                ty = "i32".to_string();
            }
            "i64.reinterpret_f64" | "i32.reinterpret_f32" => ty = op[0..3].to_string(),
            "f64.reinterpret_i64" | "f32.reinterpret_i32" => ty = op[0..3].to_string(),
            _ => return None,
        }
    }
    Some(match ty.as_str() {
        "i32" => format!("(i32.const {})", bits as u32 as i32),
        "i64" => format!("(i64.const {})", bits as i64),
        "f32" => format!("(f32.const {})", float_text(f32::from_bits(bits as u32) as f64)),
        _ => format!("(f64.const {})", float_text(f64::from_bits(bits))),
    })
}

// codegen.ts:526
// Values on the stack in wasm types `from`, put each into its slot `to`
// (3.4 of the reference): where the value is written so that its parts are
// separate expressions, each part with its conversion; where it is one whole
// (a call, an if, a load), as it is if no part needs converting, and else
// through scratch locals, one per value, last value first.
pub(crate) fn into_slots(wat: &str, from: &[&str], to: &[&str], ctx: &mut CodegenContext) -> String {
    if from.len() == 1 {
        return to_slot(wat, from[0], to[0], SlotWay::Into);
    }
    if let Some(parts) = try_split_multi_value(wat, from.len()) {
        return parts.iter().enumerate().map(|(i, part)| to_slot(part, from[i], to[i], SlotWay::Into)).collect::<Vec<_>>().join(" ");
    }
    if from.iter().enumerate().all(|(i, w)| to.get(i) == Some(w)) {
        return wat.to_string();
    }
    let temps: Vec<String> = from.iter().map(|w| scratch_local(ctx, w)).collect();
    let mut out = vec![wat.to_string()];
    out.extend(temps.iter().rev().map(|t| format!("(local.set {t})")));
    out.push(temps.iter().enumerate().map(|(i, t)| to_slot(&format!("(local.get {t})"), from[i], to[i], SlotWay::Into)).collect::<Vec<_>>().join(" "));
    out.join("\n")
}

// codegen.ts:542
// A variant as a value in registers: its tag constant, then its payload's
// values, in the order written, each put in its slot, then a zero for each
// slot its payload does not reach.
pub(crate) fn variant_to_wat(expr: &Expr, k: usize, payload: Option<&P<ast::TupleExpr>>, ctx: &mut CodegenContext) -> String {
    let enum_type = enum_of(lookup_expr_type(expr, ctx).as_ref());
    let e = enum_type.as_enum().expect("enum_of gives an enum");
    let slots: Vec<&'static str> = enum_slots(e).to_vec();
    let mut out = vec![format!("(i32.const {k})")];
    let mut at = 0usize;
    let fields: &[ResolvedField] = e.variants[k].fields.as_deref().unwrap_or(&[]);
    if let Some(payload) = payload.filter(|_| !fields.is_empty()) {
        if ctx.field_order.contains_key(&payload.id) {
            // Given by name in another order: computed as written, each value then
            // going to its field (the tuple of the payload), as one whole.
            let from: Vec<&'static str> = fields.iter().flat_map(|f| type_to_wasm(&f.ty)).collect();
            let value = tuple_to_wat(payload, ctx);
            out.push(into_slots(&value, &from, slice_of(&slots, 0, from.len()), ctx));
            at = from.len();
        } else {
            for (j, f) in fields.iter().enumerate() {
                let Some(value) = ast::arg_value(&payload.elements[j]) else {
                    panic!("Missing value for field {} of {}", j, e.variants[k].name);
                };
                let from = type_to_wasm(&f.ty);
                if from.is_empty() {
                    continue;
                }
                let wat = expr_to_wat(&value, ctx);
                out.push(into_slots(&wat, &from, slice_of(&slots, at, at + from.len()), ctx));
                at += from.len();
            }
        }
    }
    for slot in slice_of(&slots, at, slots.len()) {
        out.push(zero_of(slot));
    }
    out.join(" ")
}

// codegen.ts:570
pub(crate) fn ident_to_wat(expr: &P<ast::IdentExpr>, ctx: &mut CodegenContext) -> String {
    let name = &expr.name;

    // A unit variant: its tag, and a zero for each slot
    if let Some(variant) = ctx.variants.get(&expr.id).copied() {
        return variant_to_wat(&Expr::Ident(expr.clone()), variant, None, ctx);
    }

    // Check locals first (includes params)
    if let Some(local_names) = ctx.registers(name) {
        if local_names.len() == 1 {
            return format!("(local.get ${})", local_names[0]);
        }
        // Multiple values (flattened struct) - return all
        return local_names.iter().map(|n| format!("(local.get ${n})")).collect::<Vec<_>>().join(" ");
    }

    // Check module symbols
    if let Some(sym) = ctx.symbol(name) {
        match &*sym {
            Symbol::Func(_) => {
                let wat_name = ctx.wat_name(name);
                return format!("(ref.func ${wat_name})");
            }
            Symbol::Global { ty, .. } => {
                return global_names(name, &ty.get(), ctx, None).iter().map(|n| format!("(global.get ${n})")).collect::<Vec<_>>().join(" ");
            }
            Symbol::Def { ty, value, .. } => {
                // Compile-time constant - inline the value
                let ty = ty.get();
                match value {
                    ComptimeValue::Int { value } => {
                        let wt = type_to_wasm_single(&ty);
                        return format!("({wt}.const {value})");
                    }
                    ComptimeValue::Float { value, f32 } => {
                        let wt = type_to_wasm_single(&ty);
                        return format!("({wt}.const {})", float_const_text(wt, *value, *f32));
                    }
                    ComptimeValue::Bool { value } => {
                        return format!("(i32.const {})", if *value { 1 } else { 0 });
                    }
                    ComptimeValue::DataPtr { id } => {
                        if let Some(reference) = ctx.literal_refs.get(id).copied() {
                            if matches!(&*ty, ResolvedType::Slice(_)) {
                                return literal_slice_to_wat(&reference, &ty);
                            }
                            return format!("(i32.const {})", js_number(reference.ptr));
                        }
                        return "(i32.const 0)".to_string();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    // The checker refuses a name it does not know, so nothing that is compiled
    // comes here. Emitting a zero instead would hide the day something does.
    panic!("Unknown identifier '{}' at offset {}", name, expr.span.start)
}

// codegen.ts:629
pub(crate) fn truncate_sub_word(wat: &str, ty: &Ty) -> String {
    let u = unwrap(ty);
    let Some(p) = u.as_primitive() else { return wat.to_string() };
    match p.name {
        PrimitiveName::U8 => format!("(i32.and {wat} (i32.const 255))"),
        PrimitiveName::I8 => format!("(i32.shr_s (i32.shl {wat} (i32.const 24)) (i32.const 24))"),
        PrimitiveName::U16 => format!("(i32.and {wat} (i32.const 65535))"),
        PrimitiveName::I16 => format!("(i32.shr_s (i32.shl {wat} (i32.const 16)) (i32.const 16))"),
        _ => wat.to_string(),
    }
}

// codegen.ts:640
pub(crate) fn wide_int_parts(t: &Ty) -> usize {
    let u = unwrap(t);
    if u.as_primitive().is_none() {
        return 0;
    }
    match types::primitive_byte_size(&u) {
        Some(size) if size >= 16 => (size / 8) as usize,
        _ => 0,
    }
}

// codegen.ts:667
// The wide-integer helper for a binary operator.
/// A `WideBinaryOp`, as `wide_int::wide_call` takes it. An operator with no
/// helper is `refuse`d (see `mod.rs`): give back `"add"`.
pub(crate) fn wide_binary_op(op: &str, signed: bool, ty: &Ty) -> String {
    let s = if signed { "s" } else { "u" };
    match op {
        "+" => "add".to_string(),
        "-" => "sub".to_string(),
        "*" => "mul".to_string(),
        "&" => "and".to_string(),
        "|" => "or".to_string(),
        "^" => "xor".to_string(),
        "<<" => "shl".to_string(),
        ">>" => if signed { "shr_s" } else { "shr_u" }.to_string(),
        ">>>" => "rotr".to_string(),
        "<<<" => "rotl".to_string(),
        "==" => "eq".to_string(),
        "!=" => "ne".to_string(),
        "<" => format!("lt_{s}"),
        ">" => format!("gt_{s}"),
        "<=" => format!("le_{s}"),
        ">=" => format!("ge_{s}"),
        _ => {
            refuse(format!("operator '{}' on {} is not supported yet", op, types::type_to_string(ty)));
            "add".to_string()
        }
    }
}

// codegen.ts:812
// Where the last instruction of some WAT starts, at its top level, when the
// WAT ends with it; None (-1) when it ends with no instruction of its own.
/// A byte offset in `wat`.
pub(crate) fn last_instruction_at(wat: &str) -> Option<usize> {
    let bytes = wat.as_bytes();
    let mut depth: i64 = 0;
    let mut start: Option<usize> = None;
    let mut end: Option<usize> = None;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'"' {
            i = skip_string(bytes, i);
        } else if c == b';' && bytes.get(i + 1) == Some(&b';') {
            i = skip_comment(bytes, i);
        } else if c == b'(' {
            if depth == 0 {
                start = Some(i);
            }
            depth += 1;
        } else if c == b')' {
            depth -= 1;
            if depth == 0 {
                end = Some(i);
            }
        } else if depth == 0 {
            // !/\s/.test(c), of the character that starts here
            match wat.get(i..).and_then(|rest| rest.chars().next()) {
                Some(ch) if is_js_space(ch) => i += ch.len_utf8() - 1,
                _ => return None,
            }
        }
        i += 1;
    }
    // end === wat.trimEnd().length - 1
    let trimmed = js_trim_end(wat).len();
    let ends = match end {
        Some(end) => end + 1 == trimmed,
        None => trimmed == 0,
    };
    if depth == 0 && ends {
        start
    } else {
        None
    }
}

/// What `flat_tail` gives
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FlatTail {
    pub before: String,
    pub inside: String,
}

// codegen.ts:838
// A flat chain that is the last thing `otherwise` does, as a match in the `_`
// arm of a match is: its block's instructions, which can go in the block of
// the chain it is the otherwise of, after what comes before it. Its ifs then
// leave that block, with the same values, at the same place, so a match in
// the `_` arm of a match in the `_` arm of another is no deeper than one.
pub(crate) fn flat_tail(otherwise: &str, result_str: &str) -> Option<FlatTail> {
    let at = last_instruction_at(otherwise)?;
    let head = format!("(block $__tests {result_str}\n");
    if !otherwise[at..].starts_with(&head) {
        return None;
    }
    // otherwise.trimEnd().slice(at + head.length, -1)
    let trimmed = js_trim_end(otherwise);
    let from = at + head.len();
    let to = trimmed.len().saturating_sub(1);
    let inside = if from < to { &trimmed[from..to] } else { "" };
    Some(FlatTail { before: js_trim(&otherwise[..at]).to_string(), inside: inside.to_string() })
}

// codegen.ts:856
// Tests tried in turn, each `[test, then]` in order, the first that holds
// giving its `then`, and `otherwise` where none does; `nested` writes the
// chain as ifs each in the else of the one before. More than
// MAX_NESTED_TESTS, or a chain that nested would hold code deeper than
// MAX_NESTED_DEPTH, are flat where that nests less: a block of ifs, each
// `then` followed by a br out of it with its value, then `otherwise` (the
// instructions of a flat chain it ends with put in the block itself). A
// label inside a `then` is its own block's (a label shadows the one outside
// it). In a function written again to nest less (ctx.shallow), each chain is
// in the form that nests less.
/// `tests`: each `[test, then]`. `nested(test, then, rest)` writes one if
/// with the rest of the chain in its else.
pub(crate) fn test_chain(tests: &[(String, String)], otherwise: &str, result_str: &str, nested: &mut dyn FnMut(&str, &str, &str) -> String, ctx: &mut CodegenContext) -> String {
    if tests.is_empty() {
        return otherwise.to_string();
    }
    let holds: Vec<usize> = tests.iter().map(|(test, then)| control_depth(test).max(control_depth(then))).collect();
    let as_nested = holds.iter().enumerate().map(|(k, d)| k + 1 + d).fold(tests.len() + control_depth(otherwise), usize::max);
    let tail = flat_tail(otherwise, result_str);
    let last = match &tail {
        Some(tail) => control_depth(&tail.before).max(control_depth(&tail.inside)),
        None => control_depth(otherwise),
    };
    let as_flat = 1 + holds.iter().map(|d| 1 + d).fold(last, usize::max);
    let nest = if ctx.shallow { as_nested <= as_flat } else { (tests.len() <= MAX_NESTED_TESTS && as_nested <= MAX_NESTED_DEPTH) || as_nested < as_flat };
    if nest {
        return tests.iter().rev().fold(otherwise.to_string(), |rest, (test, then)| nested(test, then, &rest));
    }
    let mut lines: Vec<String> = tests.iter().map(|(test, then)| format!("(if {test} (then {then} (br $__tests)))")).collect();
    match tail {
        Some(tail) => {
            lines.push(tail.before);
            lines.push(tail.inside);
        }
        None => lines.push(otherwise.to_string()),
    }
    lines.retain(|x| !x.is_empty());
    format!("(block $__tests {result_str}\n{})", lines.join("\n"))
}

// codegen.ts:927
// The load and store instructions for one scalar. Integers narrower than a
// word, and bool (one byte), take their own width in memory and an i32 on the
// stack.
pub(crate) fn load_op(ty: &Ty) -> String {
    let u = unwrap(ty);
    if let Some(p) = u.as_primitive() {
        match p.name {
            PrimitiveName::U8 | PrimitiveName::Bool => return "i32.load8_u".to_string(),
            PrimitiveName::I8 => return "i32.load8_s".to_string(),
            PrimitiveName::U16 => return "i32.load16_u".to_string(),
            PrimitiveName::I16 => return "i32.load16_s".to_string(),
            _ => {}
        }
    }
    format!("{}.load", type_to_wasm_single(ty))
}

// codegen.ts:938
pub(crate) fn store_op(ty: &Ty) -> String {
    let u = unwrap(ty);
    if let Some(p) = u.as_primitive() {
        match p.name {
            PrimitiveName::U8 | PrimitiveName::I8 | PrimitiveName::Bool => return "i32.store8".to_string(),
            PrimitiveName::U16 | PrimitiveName::I16 => return "i32.store16".to_string(),
            _ => {}
        }
    }
    format!("{}.store", type_to_wasm_single(ty))
}

// codegen.ts:952
// The scalars a struct, tuple or fixed array is made of in memory, or None for
// a type that is one scalar (or a slice or wide integer, which keep their own
// forms below).
pub(crate) fn aggregate_parts(ty: &Ty) -> Option<Vec<types::MemoryPart>> {
    let u = unwrap(ty);
    if u.as_tuple().is_none() && !is_value_array_type(&u) {
        return None;
    }
    match types::memory_parts(&u) {
        Some(parts) => Some(parts),
        None => no_fixed_size(ty),
    }
}

// codegen.ts:969
// Reads a value of any type from memory at `ptr`, leaving its wasm values on
// the stack in order. A value of several parts (a slice, a wide integer, a
// struct, tuple or fixed array, nested as deep as they go) is one load per
// part, at the part's offset.
//
// The address is evaluated once. A slice or wide integer repeats an address
// that has no effects, as their loads always have. A struct can have many
// parts, so an address that is more than a local or a constant goes into a
// scratch local with the first load.
pub(crate) fn load_from_memory(ty: &Ty, ptr: &str, ctx: &mut CodegenContext) -> String {
    // What holds an enum has no one list of parts: which bytes it has
    // depends on its variant.
    if types::enum_in(ty).is_some() {
        return load_holding(ty, ptr, ctx);
    }
    let nw = wide_int_parts(ty);
    let u = unwrap(ty);
    if nw > 0 || u.as_slice().is_some() {
        let loads = |p: &str| {
            if nw > 0 {
                (0..nw).map(|i| format!("(i64.load offset={} {p})", i * 8)).collect::<Vec<_>>().join(" ")
            } else {
                // Slice: load ptr + len (two i32s) — same layout as tuple (ptr, len)
                format!("(i32.load {p}) (i32.load offset=4 {p})")
            }
        };
        if is_repeatable(ptr) {
            return loads(ptr);
        }
        let tmp = scratch_local(ctx, "i32");
        return format!("(block (result {}) (local.set {tmp} {ptr}) {})", type_to_wasm(ty).join(" "), loads(&format!("(local.get {tmp})")));
    }
    let Some(parts) = aggregate_parts(ty) else {
        return format!("({} {ptr})", load_op(ty));
    };
    let mut first = ptr.to_string();
    let mut rest = ptr.to_string();
    if parts.len() > 1 && !is_simple(ptr) {
        let tmp = scratch_local(ctx, "i32");
        first = format!("(local.tee {tmp} {ptr})");
        rest = format!("(local.get {tmp})");
    }
    parts.iter().enumerate().map(|(i, p)| format!("({}{} {})", load_op(&p.ty), at_offset(p.offset), if i == 0 { &first } else { &rest })).collect::<Vec<_>>().join(" ")
}

// codegen.ts:1018
// Writes a value of any type to memory at `ptr`: one store per part, as
// load_from_memory reads them.
//
// An assignment reads its whole value before it writes any of it. When the
// value is given part by part and a part after the first reads memory, an
// earlier store could change what it reads: the same place rebuilt from its
// own fields (p.* = (p.b, p.a)), or a copy from a place that overlaps this one.
// So then all the parts go on the stack, each above its address, before the
// stores run. A value that arrives on the stack in one piece (a call's result)
// waits in scratch locals; a wide integer has a helper for that. A wide
// integer is also the exception to the rule: it is one scalar, stored limb by
// limb in order, so a copy over a place that partly overlaps it is not whole.
//
// What a later part writes counts as much as what it reads: a store it makes
// on its way (p.* = Point(1, if c { p.x = 9 ... })) belongs to the value, so it
// comes before every store of the assignment, not between two of them.
//
// The address is evaluated once, as for loads, and before the value: it is the
// place the target named when the assignment began. A local or a constant is
// repeated instead, and a slice or wide integer repeats an address that reads
// no memory, has no effects, and reads no global while the value has effects;
// but only when the value sets no local the address reads.
pub(crate) fn store_to_memory(ty: &Ty, ptr: &str, value: &str, ctx: &mut CodegenContext, value_expr: Option<&Expr>) -> String {
    if types::enum_in(ty).is_some() {
        return store_holding(ty, ptr, value, value_expr, ctx);
    }
    let nw = wide_int_parts(ty);
    let u = unwrap(ty);
    let is_slice = u.as_slice().is_some();
    let parts = if nw > 0 || is_slice { types::memory_parts(&u) } else { aggregate_parts(ty) };
    let Some(parts) = parts else {
        return format!("({} {ptr} {value})", store_op(ty));
    };
    if parts.is_empty() {
        return value.to_string();
    }
    if parts.len() == 1 {
        return format!("({} {ptr} {value})", store_op(&parts[0].ty));
    }

    let values = try_split_multi_value(value, parts.len());
    if nw > 0 && values.is_none() {
        return format!("(call {} {ptr} {value})", wide_helper_name(nw, "store"));
    }

    let repeat = (is_simple(ptr) || ((nw > 0 || is_slice) && is_repeatable(ptr) && !loads_memory(ptr) && !(reads_global(ptr) && !is_repeatable(value)))) && !sets_local_of(value, ptr);
    let mut first = ptr.to_string();
    let mut rest = ptr.to_string();
    if !repeat {
        let tmp = scratch_local(ctx, "i32");
        first = format!("(local.tee {tmp} {ptr})");
        rest = format!("(local.get {tmp})");
    }
    let at = |i: usize| if i == 0 { first.as_str() } else { rest.as_str() };
    // Wide integers have always spelled out the first limb's offset.
    let offset = |i: usize| if nw > 0 { format!(" offset={}", js_number(parts[i].offset)) } else { at_offset(parts[i].offset) };
    let store = |i: usize, operands: &str| format!("({}{}{})", store_op(&parts[i].ty), offset(i), operands);

    if let Some(values) = values {
        if nw > 0 || !values.iter().skip(1).any(|v| reads_memory(v) || writes_memory(v)) {
            return (0..parts.len()).map(|i| store(i, &format!(" {} {}", at(i), values[i]))).collect::<Vec<_>>().join("\n");
        }
        let mut out: Vec<String> = (0..parts.len()).map(|i| format!("{} {}", at(i), values[i])).collect();
        out.extend((0..parts.len()).rev().map(|i| store(i, "")));
        return out.join("\n");
    }
    // The first part can be stored straight off the stack once the others are
    // out of its way.
    let temps: Vec<String> = parts.iter().skip(1).map(|p| scratch_local(ctx, type_to_wasm_single(&p.ty))).collect();
    let mut out = vec![first.clone(), value.to_string()];
    out.extend(temps.iter().rev().map(|t| format!("(local.set {t})")));
    out.push(store(0, ""));
    out.extend(temps.iter().enumerate().map(|(i, t)| store(i + 1, &format!(" {rest} (local.get {t})"))));
    out.join("\n")
}

// === Enums in memory ===

// codegen.ts:1071
// An address that is used several times: a local's read or a constant as
// it is, anything else evaluated once, into a scratch local at its first use
// (the first one evaluated, where the uses are written in the order they run).
pub(crate) fn address_once(ptr: &str, ctx: &mut CodegenContext) -> Box<dyn FnMut() -> String> {
    let ptr = ptr.to_string();
    if is_simple(&ptr) {
        return Box::new(move || ptr.clone());
    }
    let tmp = scratch_local(ctx, "i32");
    let mut used = false;
    Box::new(move || {
        if used {
            return format!("(local.get {tmp})");
        }
        used = true;
        format!("(local.tee {tmp} {ptr})")
    })
}

// codegen.ts:1085
// Reads a value that holds an enum, at any depth, from memory (reference
// 2.9): part by part, in field order, an enum part by its tag and then the
// fields of the variant the tag names. The address is evaluated once.
pub(crate) fn load_holding(ty: &Ty, ptr: &str, ctx: &mut CodegenContext) -> String {
    let mut addr = address_once(ptr, ctx);
    load_at(ty, &mut *addr, 0.0, ctx)
}

// codegen.ts:1089
pub(crate) fn load_at(ty: &Ty, addr: &mut dyn FnMut() -> String, offset: f64, ctx: &mut CodegenContext) -> String {
    let u = unwrap(ty);
    match &*u {
        ResolvedType::Enum(_) => return load_enum_at(&u, addr, offset, ctx),
        ResolvedType::Tuple(tuple) => {
            let mut at = offset;
            let mut out: Vec<String> = Vec::with_capacity(tuple.fields.len());
            for f in &tuple.fields {
                out.push(load_at(&f.ty, addr, at, ctx));
                at += types::byte_size(&f.ty).unwrap_or(0.0);
            }
            return out.join(" ");
        }
        ResolvedType::Array(array) if types::is_value_array(array) => {
            let stride = types::byte_size(&array.element).unwrap_or(0.0);
            let length = array.value_length().unwrap_or(0.0) as usize;
            let mut out: Vec<String> = Vec::with_capacity(length);
            for i in 0..length {
                out.push(load_at(&array.element, addr, offset + i as f64 * stride, ctx));
            }
            return out.join(" ");
        }
        _ => {}
    }
    let Some(parts) = types::memory_parts(&u) else { no_fixed_size(ty) };
    let mut out: Vec<String> = Vec::with_capacity(parts.len());
    for p in &parts {
        out.push(format!("({}{} {})", load_op(&p.ty), at_offset(offset + p.offset), addr()));
    }
    out.join(" ")
}

// codegen.ts:1114
// An enum in memory: its tag's load, then one if for each payload variant in
// declaration order, each nested in the else of the one before (flat for
// many, test_chain), whose result is the slots: that variant's fields, each
// put in its slot, then zeros. The innermost else, for a unit variant or a
// tag no variant has, gives zeros.
/// `e` is an enum type.
pub(crate) fn load_enum_at(e: &Ty, addr: &mut dyn FnMut() -> String, offset: f64, ctx: &mut CodegenContext) -> String {
    let unwrapped = unwrap(e);
    let Some(en) = unwrapped.as_enum() else { panic!("not an enum: {}", types::type_to_string(e)) };
    let Some(layout) = types::enum_layout(en) else { no_fixed_size(e) };
    let tag_load = format!("({}{} {})", load_op(&layout.tag), at_offset(offset), addr());
    let slots: Vec<&'static str> = enum_slots(en).to_vec();
    if slots.is_empty() {
        return tag_load;
    }
    let tag = scratch_local(ctx, "i32");
    let result = format!("(result {})", slots.join(" "));
    let mut branches: Vec<(usize, String)> = Vec::new();
    for (k, v) in en.variants.iter().enumerate() {
        let Some(fields) = v.fields.as_ref().filter(|fields| !fields.is_empty()) else { continue };
        let mut values: Vec<String> = Vec::new();
        let mut at = 0usize;
        let mut field_offset = offset + layout.tag_bytes as f64;
        for f in fields {
            let from = type_to_wasm(&f.ty);
            if !from.is_empty() {
                let loaded = load_at(&f.ty, addr, field_offset, ctx);
                values.push(into_slots(&loaded, &from, slice_of(&slots, at, at + from.len()), ctx));
            }
            at += from.len();
            field_offset += types::byte_size(&f.ty).unwrap_or(0.0);
        }
        for slot in slice_of(&slots, at, slots.len()) {
            values.push(zero_of(slot));
        }
        branches.push((k, values.join(" ")));
    }
    let tests: Vec<(String, String)> = branches.into_iter().map(|(k, values)| (format!("(i32.eq (local.get {tag}) (i32.const {k}))"), values)).collect();
    let zeros = slots.iter().map(|slot| zero_of(slot)).collect::<Vec<_>>().join(" ");
    let chain = test_chain(&tests, &zeros, &result, &mut |test, then, rest| format!("(if {result} {test}\n(then {then})\n(else {rest}))"), ctx);
    format!("(local.tee {tag} {tag_load})\n{chain}")
}

// codegen.ts:1155
// A value that holds an enum, written into memory (reference 2.9). A value
// written there as variants (Grey(k), Pixel(Grey(k), 9), (Red, 0)) is a struct
// of fixed parts, its tags constants among them, and is stored as such a
// struct is. Any other value is computed whole, its registers kept in scratch
// locals unless they are a variable's (or constants), and its parts stored
// in field order, an enum part by its tag and then one if for each payload
// variant (nested, or flat for many: test_chain), which stores that variant's
// fields from its slots. The padding of an enum is never written. The
// address is computed first.
pub(crate) fn store_holding(ty: &Ty, ptr: &str, value: &str, value_expr: Option<&Expr>, ctx: &mut CodegenContext) -> String {
    let fixed = match value_expr {
        Some(value_expr) => fixed_parts(ty, value_expr, 0.0, ctx),
        None => None,
    };
    if let Some(fixed) = fixed {
        return store_parts(&fixed, ptr, ctx);
    }
    let wasm = type_to_wasm(ty);
    let (setup, regs) = registers_held(value, &wasm, ctx);
    let mut pre = String::new();
    let mut base = ptr.to_string();
    if !is_simple(ptr) || sets_local_of(value, ptr) {
        let tmp = scratch_local(ctx, "i32");
        pre = format!("(local.set {tmp} {ptr})");
        base = format!("(local.get {tmp})");
    }
    let mut cursor = 0usize;
    let stores = store_regs_at(ty, &base, 0.0, &regs, &mut cursor, ctx);
    [pre, setup, stores].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n")
}

// codegen.ts:1173
// The registers of a value, each as an expression that can be read more than
// once: a variable's reads or constants as they are, anything else into
// scratch locals, last register first. Gives what sets them, and them.
pub(crate) fn registers_held(value: &str, wasm: &[&str], ctx: &mut CodegenContext) -> (String, Vec<String>) {
    if let Some(parts) = try_split_multi_value(value, wasm.len()) {
        if parts.iter().all(|p| js_re!(r"^\((?:local\.get|global\.get|[if](?:32|64)\.const) [^\s()]+\)$").is_match(p)) {
            return (String::new(), parts);
        }
    }
    let temps: Vec<String> = wasm.iter().map(|w| scratch_local(ctx, w)).collect();
    let mut setup = vec![value.to_string()];
    setup.extend(temps.iter().rev().map(|t| format!("(local.set {t})")));
    (setup.join("\n"), temps.iter().map(|t| format!("(local.get {t})")).collect())
}

// codegen.ts:1182
// Stores registers `regs` (from `cursor` on) of a value of `type` at
// `base` + `offset`, part by part in field order
/// `cursor`: TypeScript's `cursor.next`.
pub(crate) fn store_regs_at(ty: &Ty, base: &str, offset: f64, regs: &[String], cursor: &mut usize, ctx: &mut CodegenContext) -> String {
    let u = unwrap(ty);
    match &*u {
        ResolvedType::Enum(e) => {
            let Some(layout) = types::enum_layout(e) else { no_fixed_size(ty) };
            let slots: Vec<&'static str> = enum_slots(e).to_vec();
            let tag = regs[*cursor].clone();
            *cursor += 1;
            let slot_regs = slice_of(regs, *cursor, *cursor + slots.len());
            *cursor += slots.len();
            // A tag is stored in its width.
            let mut out = vec![format!("({}{} {base} {tag})", store_op(&layout.tag), at_offset(offset))];
            let mut branches: Vec<(usize, String)> = Vec::new();
            for (k, v) in e.variants.iter().enumerate() {
                let Some(fields) = v.fields.as_ref().filter(|fields| !fields.is_empty()) else { continue };
                let mut stores: Vec<String> = Vec::new();
                let mut at = 0usize;
                let mut field_offset = offset + layout.tag_bytes as f64;
                for f in fields {
                    let from = type_to_wasm(&f.ty);
                    let values: Vec<String> = from.iter().enumerate().map(|(i, w)| to_slot(&slot_regs[at + i], w, slots[at + i], SlotWay::Out)).collect();
                    let mut next = 0usize;
                    stores.push(store_regs_at(&f.ty, base, field_offset, &values, &mut next, ctx));
                    at += from.len();
                    field_offset += types::byte_size(&f.ty).unwrap_or(0.0);
                }
                stores.retain(|x| !x.is_empty());
                branches.push((k, stores.join(" ")));
            }
            let tests: Vec<(String, String)> = branches.into_iter().map(|(k, stores)| (format!("(i32.eq {tag} (i32.const {k}))"), stores)).collect();
            let chain = test_chain(
                &tests,
                "",
                "",
                &mut |test, then, rest| {
                    if rest.is_empty() {
                        format!("(if {test}\n(then {then}))")
                    } else {
                        format!("(if {test}\n(then {then})\n(else {rest}))")
                    }
                },
                ctx,
            );
            if !chain.is_empty() {
                out.push(chain);
            }
            return out.join("\n");
        }
        ResolvedType::Tuple(tuple) => {
            let mut at = offset;
            let mut out: Vec<String> = Vec::new();
            for f in &tuple.fields {
                let wat = store_regs_at(&f.ty, base, at, regs, cursor, ctx);
                at += types::byte_size(&f.ty).unwrap_or(0.0);
                if !wat.is_empty() {
                    out.push(wat);
                }
            }
            return out.join("\n");
        }
        ResolvedType::Array(array) if types::is_value_array(array) => {
            let stride = types::byte_size(&array.element).unwrap_or(0.0);
            let length = array.value_length().unwrap_or(0.0) as usize;
            let mut out: Vec<String> = Vec::new();
            for i in 0..length {
                let wat = store_regs_at(&array.element, base, offset + i as f64 * stride, regs, cursor, ctx);
                if !wat.is_empty() {
                    out.push(wat);
                }
            }
            return out.join("\n");
        }
        _ => {}
    }
    let Some(parts) = types::memory_parts(&u) else { no_fixed_size(ty) };
    let mut out: Vec<String> = Vec::with_capacity(parts.len());
    for p in &parts {
        let reg = &regs[*cursor];
        *cursor += 1;
        out.push(format!("({}{} {base} {reg})", store_op(&p.ty), at_offset(offset + p.offset)));
    }
    out.join(" ")
}

// codegen.ts:1234
// The parts a value written as variants is stored as, at `offset`: the tag
// constant and the fields of each variant written there, and the parts of
// every other field. None where an enum part of it is no variant written
// there, or where a part's value is not written as its parts.
pub(crate) fn fixed_parts(ty: &Ty, expr: &Expr, offset: f64, ctx: &mut CodegenContext) -> Option<Vec<StoredPart>> {
    let value = ungroup(expr);
    let u = unwrap(ty);
    if types::enum_in(&u).is_none() {
        let parts = types::memory_parts(&u)?;
        let wat = expr_to_wat(&value, ctx);
        let values = if parts.len() == 1 { vec![wat] } else { try_split_multi_value(&wat, parts.len())? };
        return Some(parts.iter().zip(values).map(|(p, value)| StoredPart { offset: offset + p.offset, ty: p.ty.clone(), value }).collect());
    }
    match &*u {
        ResolvedType::Enum(e) => {
            let k = *ctx.variants.get(&value.id())?;
            let layout = types::enum_layout(e)?;
            let mut parts = vec![StoredPart { offset, ty: layout.tag.clone(), value: format!("(i32.const {k})") }];
            let fields: &[ResolvedField] = e.variants[k].fields.as_deref().unwrap_or(&[]);
            let payload = match &value {
                Expr::Call(call) => ctx.payloads.get(&call.id).cloned(),
                _ => None,
            };
            if !fields.is_empty() {
                let payload = payload?;
                if ctx.field_order.contains_key(&payload.id) {
                    return None;
                }
                let mut at = offset + layout.tag_bytes as f64;
                for (j, f) in fields.iter().enumerate() {
                    let v = ast::arg_value(&payload.elements[j])?;
                    let inner = fixed_parts(&f.ty, &v, at, ctx)?;
                    parts.extend(inner);
                    at += types::byte_size(&f.ty).unwrap_or(0.0);
                }
            }
            Some(parts)
        }
        ResolvedType::Tuple(t) => {
            // A tuple literal, or a struct's constructor: the tuple of its arguments
            let call = match &value {
                Expr::Call(call) => Some(call),
                _ => None,
            };
            let lowered = call.and_then(|call| ctx.calls.get(&call.id).cloned());
            let constructed = match call {
                Some(call) if lowered.is_none() => match &call.callee {
                    Expr::Ident(callee) if ctx.symbol(&callee.name).is_some_and(|sym| matches!(&*sym, Symbol::Type { .. })) => {
                        Some(Rc::new(ast::TupleExpr { id: ast::fresh_id(), span: call.span, elements: call.args.clone(), quoted: false, mutable: Cell::new(false) }))
                    }
                    _ => None,
                },
                _ => None,
            };
            let tuple = match (&value, &lowered) {
                (Expr::Tuple(tuple), _) => Some(tuple.clone()),
                (_, Some(LoweredCall::Tuple(tuple))) => Some(tuple.clone()),
                _ => constructed,
            };
            let tuple = tuple?;
            if ctx.field_order.contains_key(&tuple.id) || tuple.elements.len() != t.fields.len() || tuple.elements.iter().any(|e| e.name.is_some()) {
                return None;
            }
            let mut parts: Vec<StoredPart> = Vec::new();
            let mut at = offset;
            for (j, f) in t.fields.iter().enumerate() {
                let v = ast::arg_value(&tuple.elements[j])?;
                let inner = fixed_parts(&f.ty, &v, at, ctx)?;
                parts.extend(inner);
                at += types::byte_size(&f.ty).unwrap_or(0.0);
            }
            Some(parts)
        }
        _ => None,
    }
}

// codegen.ts:1291
// Stores parts of fixed offsets, as a struct's are stored: one after
// another, or, where a part after the first reads or writes memory, all of
// them on the stack, each above its address, before the stores run.
pub(crate) fn store_parts(parts: &[StoredPart], ptr: &str, ctx: &mut CodegenContext) -> String {
    let repeat = is_simple(ptr) && !parts.iter().any(|p| sets_local_of(&p.value, ptr));
    let mut first = ptr.to_string();
    let mut rest = ptr.to_string();
    if !repeat {
        let tmp = scratch_local(ctx, "i32");
        first = format!("(local.tee {tmp} {ptr})");
        rest = format!("(local.get {tmp})");
    }
    let at = |i: usize| if i == 0 { first.as_str() } else { rest.as_str() };
    let store = |i: usize, operands: &str| format!("({}{}{})", store_op(&parts[i].ty), at_offset(parts[i].offset), operands);
    if !parts.iter().skip(1).any(|p| reads_memory(&p.value) || writes_memory(&p.value)) {
        return parts.iter().enumerate().map(|(i, p)| store(i, &format!(" {} {}", at(i), p.value))).collect::<Vec<_>>().join("\n");
    }
    let mut out: Vec<String> = parts.iter().enumerate().map(|(i, p)| format!("{} {}", at(i), p.value)).collect();
    out.extend((0..parts.len()).rev().map(|i| store(i, "")));
    out.join("\n")
}

// codegen.ts:1340
pub(crate) fn widen_to_wide(wat: &str, from_type: Option<&Ty>, to_parts: usize) -> String {
    let from_parts = from_type.map_or(0, wide_int_parts);
    if from_parts >= to_parts {
        return wat.to_string();
    }
    if from_parts == 0 {
        let from_wt = from_type.map_or("i32", type_to_wasm_single);
        let first = if from_wt == "i64" { wat.to_string() } else { format!("(i64.extend_i32_u {wat})") };
        let zeros = vec!["(i64.const 0)"; to_parts - 1].join(" ");
        return format!("{first} {zeros}");
    }
    let mut parts = split_multi_value(wat, from_parts);
    while parts.len() < to_parts {
        parts.push("(i64.const 0)".to_string());
    }
    parts.join(" ")
}

// codegen.ts:1365
// The wasm instruction for a binary operator on operands of one type, each a
// single wasm value. Saturating operators wrap for now (TODO: saturation).
pub(crate) fn binary_instruction(op: &str, ty: &Ty) -> String {
    let wt = type_to_wasm_single(ty);
    let float = types::is_float(ty);
    let sign = if types::is_signed(ty) { "s" } else { "u" };
    match op {
        "+" | "+|" => format!("{wt}.add"),
        "-" | "-|" => format!("{wt}.sub"),
        "*" | "*|" => format!("{wt}.mul"),
        "/" => {
            if float {
                format!("{wt}.div")
            } else {
                format!("{wt}.div_{sign}")
            }
        }
        "%" => format!("{wt}.rem_{sign}"),
        "==" => format!("{wt}.eq"),
        "!=" => format!("{wt}.ne"),
        "<" => {
            if float {
                format!("{wt}.lt")
            } else {
                format!("{wt}.lt_{sign}")
            }
        }
        ">" => {
            if float {
                format!("{wt}.gt")
            } else {
                format!("{wt}.gt_{sign}")
            }
        }
        "<=" => {
            if float {
                format!("{wt}.le")
            } else {
                format!("{wt}.le_{sign}")
            }
        }
        ">=" => {
            if float {
                format!("{wt}.ge")
            } else {
                format!("{wt}.ge_{sign}")
            }
        }
        "&" => format!("{wt}.and"),
        "|" => format!("{wt}.or"),
        "^" => format!("{wt}.xor"),
        "<<" => format!("{wt}.shl"),
        ">>" => format!("{wt}.shr_{sign}"),
        "<<<" => format!("{wt}.rotl"),
        ">>>" => format!("{wt}.rotr"),
        _ => panic!("Unknown binary operator: {op}"),
    }
}

// codegen.ts:1394
// `left op right` on operands of one type that is a single wasm value. The
// result of an 8- or 16-bit operation is cut back to its width.
pub(crate) fn scalar_binary_to_wat(op: &str, ty: &Ty, left: &str, right: &str) -> String {
    let bits = types::primitive_byte_size(ty).unwrap_or(4) * 8;
    let mut left = left.to_string();
    if bits < 32 && (op == "<<<" || op == ">>>") {
        // An i32 rotation would take a u8 or u16 through the unused high bits.
        // Repeated across the word, each copy rotates in place.
        let value = if types::is_signed(ty) { format!("(i32.and {left} (i32.const {}))", if bits == 8 { 255 } else { 65535 }) } else { left };
        left = format!("(i32.mul {value} (i32.const {}))", if bits == 8 { 0x01010101 } else { 0x00010001 });
    }
    truncate_sub_word(&format!("({} {left} {right})", binary_instruction(op, ty)), ty)
}

// codegen.ts:1407
// A shift or rotate count can be any integer type; wasm wants it in the
// value's. Only the count's low bits matter, so widening or wrapping is exact.
pub(crate) fn shift_count_to_wat(count: &str, count_type: Option<&Ty>, ty: &Ty) -> String {
    let Some(count_type) = count_type else { return count.to_string() };
    let parts = wide_int_parts(ty);
    let count_parts = wide_int_parts(count_type);
    if parts > 0 {
        return if count_parts > parts { emit_conversion(count, count_type, ty) } else { widen_to_wide(count, Some(count_type), parts) };
    }
    let wt = type_to_wasm_single(ty);
    if count_parts > 0 {
        return emit_conversion(count, count_type, &types::primitive(if wt == "i64" { PrimitiveName::U64 } else { PrimitiveName::U32 }, None));
    }
    coerce_wasm_type(count, type_to_wasm_single(count_type), wt, types::is_signed(count_type))
}

// The kind of an operand's value, `unwrap(valueType(expr, ctx) ?? RT.VOID).kind`
fn value_kind(expr: &Expr, ctx: &CodegenContext) -> &'static str {
    value_type(expr, ctx).map_or("void", |t| unwrap(&t).kind())
}

// codegen.ts:1417
pub(crate) fn binary_to_wat(expr: &P<ast::BinaryExpr>, ctx: &mut CodegenContext) -> String {
    let left = expr_to_wat(&expr.left, ctx);
    let mut right = expr_to_wat(&expr.right, ctx);
    let op = expr.op.as_str();

    // Logical (short-circuit)
    if op == "&&" {
        return format!("(if (result i32) {left} (then {right}) (else (i32.const 0)))");
    }
    if op == "||" {
        return format!("(if (result i32) {left} (then (i32.const 1)) (else {right}))");
    }

    // A host reference compared with 0: whether it is null.
    let left_host = value_kind(&expr.left, ctx) == "host";
    if (op == "==" || op == "!=") && (left_host || value_kind(&expr.right, ctx) == "host") {
        let is_null = format!("(ref.is_null {})", if left_host { &left } else { &right });
        return if op == "==" { is_null } else { format!("(i32.eqz {is_null})") };
    }

    // An optional slice compared with 0 (none): its pointer is.
    let left_slice = value_kind(&expr.left, ctx) == "slice";
    if (op == "==" || op == "!=") && (left_slice || value_kind(&expr.right, ctx) == "slice") {
        let ptr = slice_pointer(if left_slice { &left } else { &right });
        return if op == "==" { format!("(i32.eqz {ptr})") } else { format!("(i32.ne {ptr} (i32.const 0))") };
    }

    // Get result type from checker
    let Some(result_type) = lookup_expr_type(&Expr::Binary(expr.clone()), ctx) else {
        panic!("Missing type for binary expression at offset {}", expr.span.start);
    };

    // The checker brought both operands to one type, the one the operation is
    // done in: the result's, or for a comparison (whose result is bool) the
    // operands'. A shift's count is the exception.
    let mut operand_type = if COMPARISON_OPS.contains(&op) { value_type(&expr.left, ctx).unwrap_or(result_type) } else { result_type };
    // Unwrap 1-element tuple from parenthesized expressions
    let single = match &*operand_type {
        ResolvedType::Tuple(tuple) if tuple.fields.len() == 1 => Some(tuple.fields[0].ty.clone()),
        _ => None,
    };
    if let Some(single) = single {
        operand_type = single;
    }
    if SHIFT_OPS.contains(&op) {
        right = shift_count_to_wat(&right, value_type(&expr.right, ctx).as_ref(), &operand_type);
    }

    let n_wide = wide_int_parts(&operand_type);
    if n_wide > 1 {
        // Bitwise ops and equality need no carries: do them inline, limb by limb,
        // when both operands split into parts (the hot path in crypto code).
        if let Some(limbwise) = inline_wide_op(op) {
            if let Some(lp) = try_split_multi_value(&left, n_wide) {
                if let Some(rp) = try_split_multi_value(&right, n_wide) {
                    return limbwise(&lp, &rp);
                }
            }
        }
        return wide_call(n_wide, &wide_binary_op(op, types::is_signed(&operand_type), &operand_type), &[&left, &right]);
    }
    scalar_binary_to_wat(op, &operand_type, &left, &right)
}

// codegen.ts:1469
pub(crate) fn unary_to_wat(expr: &P<ast::UnaryExpr>, ctx: &mut CodegenContext) -> String {
    let operand = expr_to_wat(&expr.operand, ctx);

    // Get type from checker - must be recorded
    let Some(ty) = lookup_expr_type(&Expr::Unary(expr.clone()), ctx) else {
        panic!("Missing type for unary expression at offset {}", expr.span.start);
    };
    let wt = type_to_wasm_single(&ty);

    match expr.op {
        ast::UnaryOp::Neg => {
            // Negate: 0 - x for integers, neg for floats
            if types::is_float(&ty) {
                return format!("({wt}.neg {operand})");
            }
            let nw = wide_int_parts(&ty);
            if nw > 1 {
                return wide_call(nw, "neg", &[&operand]);
            }
            truncate_sub_word(&format!("({wt}.sub ({wt}.const 0) {operand})"), &ty)
        }

        ast::UnaryOp::BitNot => {
            // Bitwise NOT
            let nw = wide_int_parts(&ty);
            if nw > 1 {
                return match try_split_multi_value(&operand, nw) {
                    Some(parts) => parts.iter().map(|p| format!("(i64.xor {p} (i64.const -1))")).collect::<Vec<_>>().join(" "),
                    None => wide_call(nw, "not", &[&operand]),
                };
            }
            truncate_sub_word(&format!("({wt}.xor {operand} ({wt}.const -1))"), &ty)
        }

        // Logical NOT: x == 0
        ast::UnaryOp::Not => format!("(i32.eqz {operand})"),

        ast::UnaryOp::AddrOf => {
            if let Expr::Index(target) = &expr.operand {
                if let Some(addr) = address_of_index_to_wat(expr, target, ctx) {
                    if !addr.is_empty() {
                        return addr;
                    }
                }
            }
            // A place in memory is its address (the operand is addressed, so its
            // code is that address), and a string literal is its own: the checker
            // refuses & before any other pointer.
            let inner_type = lookup_expr_type(&expr.operand, ctx);
            if inner_type.is_some_and(|t| matches!(&*t, ResolvedType::Pointer(_) | ResolvedType::Slice(_))) {
                return operand;
            }
            // Anonymous data allocation: look up data section ref
            let inner_expr = checker::addressed_literal(&expr.operand);
            let data_id = data_id_of(&inner_expr);
            let reference = ctx.literal_refs.get(&data_id).copied();
            // A tuple with a value only known when the program runs: its cell is
            // given its values there, computed in the order they are written (an
            // array's are stored by array_to_wat).
            let cell = lookup_expr_type(&Expr::Unary(expr.clone()), ctx);
            if let (Some(reference), Some(cell)) = (&reference, &cell) {
                if let ResolvedType::Pointer(pointer) = &**cell {
                    if !matches!(inner_expr, Expr::Array(_) | Expr::Repeat(_)) && is_runtime_expr(&inner_expr, ctx) {
                        let at = format!("(i32.const {})", js_number(reference.ptr));
                        return format!("{}\n{at}", store_to_memory(&pointer.pointee, &at, &operand, ctx, None));
                    }
                }
            }
            if let Some(reference) = reference {
                return format!("(i32.const {})", js_number(reference.ptr));
            }
            operand
        }
    }
}

// codegen.ts:1541
// The type a numeric builtin computes in, as the checker settled it from all
// of the operands.
pub(crate) fn builtin_operand_type(expr: &P<ast::CallExpr>, ctx: &mut CodegenContext) -> Ty {
    match ctx.types.get(&type_key(expr.span.start, "BuiltinCall")) {
        Some(ty) => ty.clone(),
        None => panic!("Missing operand type for builtin call at offset {}", expr.span.start),
    }
}

// codegen.ts:1549
// The scratch local a builtin keeps operand `index` in when it needs the
// value twice.
pub(crate) fn builtin_scratch_local(name: &str, index: usize, expr: &P<ast::CallExpr>) -> String {
    format!("__{}_{}_{}", name, index, scratch_id(expr.span.start))
}

// codegen.ts:1560
// An operand's code for its first use and for its second, each in the type
// `widen` gives it. A plain read is repeated, unless `between` (what runs
// between the two uses) can change what it reads; anything else is evaluated
// once, into the scratch local.
pub(crate) fn use_twice(wat: &str, widen: &dyn Fn(&str) -> String, scratch: &str, between: &str) -> (String, String) {
    if let Some(read) = PLAIN_READ.captures(wat) {
        let scope = read.get(1).map(|m| m.as_str());
        let name = read.get(2).map_or("", |m| m.as_str());
        // /\((?:local\.set|local\.tee) name[\s)]/, /\(global\.set name[\s)]/
        let writes = |op: &str| op_on(between, op, name);
        // A local changes only where this function sets it; a global, in any call too.
        let changed = match scope {
            Some("local") => writes("local.set") || writes("local.tee"),
            Some("global") => writes("global.set") || between.contains("(call ") || between.contains("(call_indirect "),
            _ => false,
        };
        if !changed {
            return (widen(wat), widen(wat));
        }
    }
    (format!("(local.tee ${scratch} {})", widen(wat)), format!("(local.get ${scratch})"))
}

// codegen.ts:1575
// Handle builtin functions
// Returns None if not a builtin
pub(crate) fn builtin_to_wat(name: &str, expr: &P<ast::CallExpr>, ctx: &mut CodegenContext) -> Option<String> {
    let args: Vec<Expr> = expr.args.iter().filter_map(|a| a.value.clone()).collect();

    match name {
        "memzero" => {
            // memzero(dest) -> memory.fill with 0, size from type
            if args.len() != 1 {
                return None;
            }
            let dest = expr_to_wat(&args[0], ctx);
            let dest_type = lookup_expr_type(&args[0], ctx);
            let size = dest_type.and_then(|t| match &*t {
                ResolvedType::Pointer(pointer) => types::byte_size(&pointer.pointee),
                _ => types::byte_size(&t),
            })?;
            Some(format!("(memory.fill {dest} (i32.const 0) (i32.const {}))", js_number(size)))
        }

        "memset" => {
            // memset(dest, value, len) -> memory.fill
            if args.len() != 3 {
                return None;
            }
            let dest = expr_to_wat(&args[0], ctx);
            let value = expr_to_wat(&args[1], ctx);
            let len = expr_to_wat(&args[2], ctx);
            Some(format!("(memory.fill {dest} {value} {len})"))
        }

        "memcpy" => {
            // memcpy(dest, src, len) -> memory.copy
            if args.len() != 3 {
                return None;
            }
            let dest = expr_to_wat(&args[0], ctx);
            let src = expr_to_wat(&args[1], ctx);
            let len = expr_to_wat(&args[2], ctx);
            Some(format!("(memory.copy {dest} {src} {len})"))
        }

        // Float-only unary: sqrt, ceil, floor, trunc, nearest
        "sqrt" | "ceil" | "floor" | "trunc" | "nearest" => {
            if args.len() != 1 {
                return None;
            }
            let ty = builtin_operand_type(expr, ctx);
            let wt = type_to_wasm_single(&ty);
            Some(format!("({wt}.{name} {})", expr_to_wat(&args[0], ctx)))
        }

        // Float-only binary: copysign
        "copysign" => {
            if args.len() != 2 {
                return None;
            }
            let ty = builtin_operand_type(expr, ctx);
            let a = expr_to_wat(&args[0], ctx);
            let b = expr_to_wat(&args[1], ctx);
            Some(format!("({}.copysign {a} {b})", type_to_wasm_single(&ty)))
        }

        // min/max: native for floats, select for integers
        "min" | "max" => {
            if args.len() != 2 {
                return None;
            }
            let ty = builtin_operand_type(expr, ctx);
            let wt = type_to_wasm_single(&ty);
            // Each operand's own value, and the widening that takes a narrower one
            // to the type computed in: a plain read is cheaper widened twice than kept.
            let a = expr_value_to_wat(&args[0], ctx);
            let b = expr_value_to_wat(&args[1], ctx);
            let widen_a = widening_of(&args[0], ctx);
            let widen_b = widening_of(&args[1], ctx);
            if types::is_float(&ty) {
                return Some(format!("({wt}.{name} {} {})", widen_a(&a), widen_b(&b)));
            }

            let sign = if types::is_signed(&ty) { "s" } else { "u" };
            let n_wide = wide_int_parts(&ty);
            if n_wide > 1 {
                return Some(wide_call(n_wide, &format!("{name}_{sign}"), &[&widen_a(&a), &widen_b(&b)]));
            }
            // select takes both values and the comparison takes them again: a b (a < b).
            // b runs between the two uses of a; nothing runs between the two of b.
            let (a1, a2) = use_twice(&a, &*widen_a, &builtin_scratch_local(name, 0, expr), &b);
            let (b1, b2) = use_twice(&b, &*widen_b, &builtin_scratch_local(name, 1, expr), "");
            Some(format!("(select {a1} {b1} ({wt}.{}_{sign} {a2} {b2}))", if name == "min" { "lt" } else { "gt" }))
        }

        // abs: native for floats, conditional negate for signed integers
        "abs" => {
            if args.len() != 1 {
                return None;
            }
            let ty = builtin_operand_type(expr, ctx);
            let wt = type_to_wasm_single(&ty);
            let arg = expr_to_wat(&args[0], ctx);
            if types::is_float(&ty) {
                return Some(format!("({wt}.abs {arg})"));
            }
            // Unsigned integer: abs is identity
            if !types::is_signed(&ty) {
                return Some(arg);
            }

            let n_wide = wide_int_parts(&ty);
            if n_wide > 1 {
                return Some(wide_call(n_wide, "abs", &[&arg]));
            }
            // select(x, -x, x >= 0). The most negative value has no positive in its
            // type: -x wraps back to it, as negation does.
            let (x, again) = use_twice(&arg, &|wat: &str| wat.to_string(), &builtin_scratch_local(name, 0, expr), "");
            let negated = truncate_sub_word(&format!("({wt}.sub ({wt}.const 0) {again})"), &ty);
            Some(format!("(select {x} {negated} ({wt}.ge_s {again} ({wt}.const 0)))"))
        }

        // Integer-only unary: clz, ctz, popcnt
        "clz" | "ctz" | "popcnt" => {
            if args.len() != 1 {
                return None;
            }
            let ty = builtin_operand_type(expr, ctx);
            let wt = type_to_wasm_single(&ty);
            let count = format!("({wt}.{name} {})", expr_to_wat(&args[0], ctx));
            // The result is a u8, an i32 on the stack, whatever the operand's width.
            Some(if wt == "i64" { format!("(i32.wrap_i64 {count})") } else { count })
        }

        "mul_hi" => {
            if args.len() != 2 {
                return None;
            }
            let a = expr_to_wat(&args[0], ctx);
            let b = expr_to_wat(&args[1], ctx);
            ctx.needs_mul_hi = true;
            Some(format!("(call $__mul_hi {a} {b})"))
        }

        _ => None,
    }
}

// The arguments of a call, each converted to its parameter's type where the
// checker says: `x:` is the variable of that name
fn args_to_wat(expr: &P<ast::CallExpr>, ctx: &mut CodegenContext) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    for arg in &expr.args {
        let wat = if let Some(value) = &arg.value {
            expr_to_wat(value, ctx)
        } else if let Some(name) = arg.name.as_ref().filter(|name| !name.is_empty()) {
            ident_to_wat(&made_ident(name, arg.span), ctx)
        } else {
            String::new()
        };
        // .filter(Boolean)
        if !wat.is_empty() {
            args.push(wat);
        }
    }
    args
}

// codegen.ts:1693
pub(crate) fn call_to_wat(expr: &P<ast::CallExpr>, ctx: &mut CodegenContext) -> String {
    // A variant's constructor: its tag, then its payload in its slots
    if let Some(variant) = ctx.variants.get(&expr.id).copied() {
        let payload = ctx.payloads.get(&expr.id).cloned();
        return variant_to_wat(&Expr::Call(expr.clone()), variant, payload.as_ref(), ctx);
    }

    // A call of a generic compiles as the plain call of its instance that the
    // checker recorded: nothing of the comptime arguments is left. This comes
    // before the builtins, so a generic named max is reachable. A type that is
    // called, Vec(u32)(p, 0, cap), compiles as the struct of its arguments.
    if let Some(lowered) = ctx.calls.get(&expr.id).cloned() {
        return match &lowered {
            LoweredCall::Call(call) => call_to_wat(call, ctx),
            LoweredCall::Tuple(tuple) => tuple_to_wat(tuple, ctx),
        };
    }
    // A call of a nested function, or of an instance that takes captures
    if let Some(nested) = ctx.nested_calls.get(&expr.id).cloned() {
        return nested_call_to_wat(expr, &nested, ctx, false);
    }

    // Get function name
    let func_name: Str = match &expr.callee {
        Expr::Ident(callee) => callee.name.clone(),
        // The checker refuses the call of a function value, and a method call
        // comes here as the call it stands for.
        _ => panic!("Cannot call this expression at offset {}: only a named function is called", expr.span.start),
    };

    // Handle builtin functions. The checker decides which calls are to one (a
    // function the program declares takes the builtin's name, unless a variable
    // in scope hides that function), and marks them.
    let is_builtin = ctx.types.contains_key(&type_key(expr.span.start, "BuiltinCall"));
    let builtin = if is_builtin { builtin_to_wat(&func_name, expr, ctx) } else { None };
    if let Some(builtin) = builtin {
        return builtin;
    }

    // Primitive type cast: u64(x), f32(x), etc.
    if types::is_primitive_name(&func_name) {
        if let Some(value) = expr.args.iter().find_map(|a| a.value.clone()) {
            let inner = expr_to_wat(&value, ctx);
            let from_type = lookup_expr_type(&value, ctx);
            let to_type = lookup_expr_type(&Expr::Call(expr.clone()), ctx);
            return match (from_type, to_type) {
                (Some(from_type), Some(to_type)) => emit_conversion(&inner, &from_type, &to_type),
                _ => inner,
            };
        }
    }

    // Struct constructor: a type used as a function. Structs are register-flattened,
    // so constructing one pushes its fields' values in declaration order. One
    // with names among its arguments (Point(y: 2, x: 1)) the checker recorded
    // above as the tuple of its fields in order; here each argument is the
    // field at its place.
    if let Some(type_sym) = ctx.symbol(&func_name) {
        if let Symbol::Type { ty, .. } = &*type_sym {
            if unwrap(&ty.get()).as_tuple().is_some() {
                let mut values: Vec<String> = Vec::with_capacity(expr.args.len());
                for arg in &expr.args {
                    values.push(match &arg.value {
                        Some(value) => expr_to_wat(value, ctx),
                        None => String::new(),
                    });
                }
                return values.join(" ");
            }
        }
    }

    // The arguments, each converted to its parameter's type where the checker
    // says (a pointer to an array to a slice, a widening)
    let args = args_to_wat(expr, ctx).join(" ");

    let wat_name = ctx.wat_name(&func_name);
    let call = format!("(call ${wat_name}{})", if args.is_empty() { String::new() } else { format!(" {args}") });
    // A plain host reference the host gives back is checked as it comes in.
    // The function called is the one the checker found for the call, which
    // by name could be a test's of the name (#74).
    let callee_start = expr.callee.span().start;
    let def = if callee_start < INSTANCE_STRIDE { ctx.symbol_refs.get(&callee_start).copied() } else { None };
    let sym = def.and_then(|def| ctx.func_at.get(&def).cloned()).or_else(|| ctx.symbol(&func_name));
    let func_type = match sym.as_deref() {
        Some(Symbol::Func(func)) if func.host => func.ty.get(),
        _ => return call,
    };
    let Some(func) = func_type.as_func() else { return call };
    let checked: Vec<bool> = func.returns.iter().flat_map(|r| non_null_slots(&r.ty)).collect();
    if !checked.contains(&true) {
        return call;
    }
    let types: Vec<&'static str> = func.returns.iter().flat_map(|r| type_to_wasm(&r.ty)).collect();
    let held: Vec<String> = types.iter().map(|t| scratch_local(ctx, t)).collect();
    let sets = held.iter().rev().map(|l| format!("(local.set {l})")).collect::<Vec<_>>().join(" ");
    let traps = held.iter().enumerate().filter(|(i, _)| checked.get(*i) == Some(&true)).map(|(_, l)| null_trap(&format!("(local.get {l})"))).collect::<Vec<_>>().join(" ");
    let gets = held.iter().map(|l| format!("(local.get {l})")).collect::<Vec<_>>().join(" ");
    format!("(block (result {}) {call} {sets} {traps} {gets})", types.join(" "))
}

// codegen.ts:1778
// The registers a captured variable has in the function being emitted: the
// capture parameters it takes for it, or its own locals there (N21).
pub(crate) fn capture_regs_of(v: &Var, ctx: &mut CodegenContext) -> Vec<String> {
    match ctx.capture_regs.get(&v.id).cloned().or_else(|| ctx.registers(&v.name)) {
        Some(regs) => regs,
        None => panic!("no registers for the captured variable '{}'", v.name),
    }
}

// codegen.ts:1789
// A call of a function that takes captured variables (N23): its arguments,
// then the registers of what it captures, the call, and the registers of
// what it writes assigned back from its last results, last first. In the
// middle of an expression that is a block whose value is the call's own
// results; as a statement (`statement`) it is the instructions as they are.
pub(crate) fn nested_call_to_wat(expr: &P<ast::CallExpr>, info: &NestedCall, ctx: &mut CodegenContext, statement: bool) -> String {
    let args = args_to_wat(expr, ctx);
    let mut gets: Vec<String> = Vec::new();
    for v in &info.captures {
        gets.extend(capture_regs_of(v, ctx).iter().map(|n| format!("(local.get ${n})")));
    }
    let wat_name = ctx.wat_name(&info.callee);
    let operands: Vec<String> = args.into_iter().chain(gets).collect();
    let call = format!("(call ${wat_name}{})", if operands.is_empty() { String::new() } else { format!(" {}", operands.join(" ")) });
    if info.writes.is_empty() {
        return call;
    }
    let mut written: Vec<String> = Vec::new();
    for v in &info.writes {
        written.extend(capture_regs_of(v, ctx));
    }
    let sets = written.iter().rev().map(|n| format!("(local.set ${n})")).collect::<Vec<_>>().join(" ");
    if statement {
        return format!("{call} {sets}");
    }
    let own: Vec<&'static str> = info.returns.iter().flat_map(type_to_wasm).collect();
    format!("(block{} {call} {sets})", if own.is_empty() { String::new() } else { format!(" (result {})", own.join(" ")) })
}

// codegen.ts:1808
// The call an expression is, where that is a call that passes captured
// variables, through what the checker compiles it as
pub(crate) fn nested_call_of(expr: &Expr, ctx: &mut CodegenContext) -> Option<NestedCallOf> {
    let mut e = match ungroup(expr) {
        Expr::Call(call) => call,
        _ => return None,
    };
    loop {
        if let Some(info) = ctx.nested_calls.get(&e.id) {
            return Some(NestedCallOf { call: e, info: info.clone() });
        }
        match ctx.calls.get(&e.id) {
            Some(LoweredCall::Call(call)) => e = call.clone(),
            _ => return None,
        }
    }
}

// === Places ===
//
// An expression that names a variable, or part of one, is a place: it can be
// read without evaluating anything else, and it can be assigned. A place is
// either registers (wasm locals, or wasm globals for a module global) or an
// address in linear memory. Any other expression is a value on the stack.

// codegen.ts:1826
// Parentheses around one expression parse as a group or a one-element tuple.
pub(crate) fn ungroup(expr: &Expr) -> Expr {
    match expr {
        Expr::Group(group) => ungroup(&group.expr),
        Expr::Tuple(tuple) if tuple.elements.len() == 1 && tuple.elements[0].name.as_deref().is_none_or(str::is_empty) => match &tuple.elements[0].value {
            Some(value) => ungroup(value),
            None => expr.clone(),
        },
        _ => expr.clone(),
    }
}

// codegen.ts:1841
// Which of a value's wasm values one member of it covers: a field of a struct
// or tuple (p.y, t.1), the ptr or len of a slice, or an element of a fixed
// array at a constant index (v[2]). None for anything else, such as a field
// reached through a pointer. The values are worked out only when asked for,
// once the object is known to be held: it may be a value in memory, never
// laid out (p.a[1] in p.a[1][0] for a p: *S), and only a value that is held
// is within MAX_TYPE_PARTS counted by value.
pub(crate) fn member_of(expr: &Expr, ctx: &mut CodegenContext) -> Option<MemberOf> {
    let object = match expr {
        Expr::Member(member) => ungroup(&member.object),
        Expr::Index(index) => ungroup(&index.object),
        _ => return None,
    };
    let obj_type = lookup_expr_type(&object, ctx)?;
    let u = unwrap(&obj_type);
    fn width(t: &Ty) -> usize {
        type_to_wasm(t).len()
    }
    let member = match expr {
        Expr::Index(index_expr) => {
            let index = eval_comptime_index(&index_expr.index, ctx);
            // An array literal indexed where it is written ([a, b][1]) is its
            // elements on the stack, as a value array is: no memory is read.
            let element = match &*u {
                ResolvedType::Array(array) if types::is_value_array(array) => Some(array.element.clone()),
                ResolvedType::ComptimeArray(array) => Some(array.element.clone()),
                _ => None,
            };
            let element = element?;
            let index = index?;
            return Some(MemberOf { object, values: Box::new(move || MemberValues { start: (index * width(&element) as f64) as usize, count: width(&element) }) });
        }
        Expr::Member(member) => &member.member,
        _ => return None,
    };
    if u.as_slice().is_some() {
        if let ast::MemberAccess::Field { name } = member {
            if &**name == "ptr" || &**name == "len" {
                let start = if &**name == "ptr" { 0 } else { 1 };
                return Some(MemberOf { object, values: Box::new(move || MemberValues { start, count: 1 }) });
            }
        }
    }
    let tuple = u.as_tuple()?;
    let index: usize = match member {
        ast::MemberAccess::Index { value } => {
            if *value < 0.0 || *value >= tuple.fields.len() as f64 {
                return None;
            }
            *value as usize
        }
        ast::MemberAccess::Field { name } => tuple.fields.iter().position(|f| f.name.as_ref() == Some(name))?,
        _ => return None,
    };
    let u = u.clone();
    Some(MemberOf {
        object,
        values: Box::new(move || {
            let fields = &u.as_tuple().expect("a tuple").fields;
            MemberValues { start: fields[..index].iter().fold(0, |n, f| n + width(&f.ty)), count: width(&fields[index].ty) }
        }),
    })
}

// codegen.ts:1876
// How the wasm values of a multi-value type are told apart in names: a
// variable s of type []u8 is s_ptr and s_len.
pub(crate) fn flat_suffixes(ty: &Ty) -> Vec<String> {
    let flat = flatten_type(ty);
    if flat.len() == 1 {
        return vec![String::new()];
    }
    flat.iter().enumerate().map(|(i, f)| if f.suffix.is_empty() { format!("_{i}") } else { format!("_{}", f.suffix) }).collect()
}

// codegen.ts:1886
// The wasm globals that hold a module global: one per wasm value, so a slice
// or struct global is several, named like a local's parts (see claim_globals).
// `wat_name` is the global's name in the WAT, where the module's names do
// not give it (a global a test imports).
/// `wat_name`: `None` for TypeScript's default, `ctx.nameMap.get(name) ?? name`.
pub(crate) fn global_names(name: &str, ty: &Ty, ctx: &mut CodegenContext, wat_name: Option<&str>) -> Vec<String> {
    let wat_name = match wat_name {
        Some(wat_name) => wat_name.to_string(),
        None => ctx.wat_name(name),
    };
    if let Some(names) = ctx.program_globals.borrow().get(&wat_name) {
        return names.clone();
    }
    flat_suffixes(ty).iter().map(|suffix| format!("{wat_name}{suffix}")).collect()
}

// codegen.ts:1901
// Names the wasm globals of the globals a module declares or imports from
// the host, into `into`. As with locals (claim_locals), the parts of a global
// `g` of a struct with a field `x` would be named like a global `g_x`; a
// name goes to the first global that asks for it, in the order of the
// module, and a later one gets all its names with a prefix, `_1_`, `_2_`.
// Two modules' globals never meet: a module's names carry its prefix.
/// `symbols`, `name_map` and `into` are the tables as they are borrowed by
/// the caller (`check.symbols.borrow()`, `globals.borrow_mut()`).
pub(crate) fn claim_globals(module: &ast::Module, symbols: &IndexMap<Str, Sym>, name_map: &IndexMap<String, String>, into: &mut IndexMap<String, Vec<String>>) {
    let mut claimed: HashSet<String> = HashSet::default();
    let mut claim = |name: &str| {
        let Some(sym) = symbols.get(name) else { return };
        let Symbol::Global { ty, .. } = &**sym else { return };
        let wat_name = name_map.get(name).cloned().unwrap_or_else(|| name.to_string());
        // watName.slice(0, watName.length - name.length), in UTF-16 units
        let units: Vec<u16> = wat_name.encode_utf16().collect();
        let mut end = units.len() as i64 - name.encode_utf16().count() as i64;
        if end < 0 {
            end = (units.len() as i64 + end).max(0);
        }
        let module_prefix = String::from_utf16_lossy(&units[..end as usize]);
        let names = claim_global_names(name, &ty.get(), &mut claimed).iter().map(|w| format!("{module_prefix}{w}")).collect();
        into.insert(wat_name, names);
    };
    for decl in &module.decls {
        let global = match decl {
            ast::Declaration::Global(global) => Some(global),
            ast::Declaration::Export(export) => match &export.item {
                ast::ExportItem::Global(global) => Some(global),
                _ => None,
            },
            _ => None,
        };
        if let Some(global) = global {
            if let Pattern::Ident(pattern) = &global.pattern {
                claim(&pattern.name);
            }
        }
        if let ast::Declaration::Import(import) = decl {
            if !is_source_import(&import.module) {
                for imported in &import.items {
                    if let ast::ImportItemKind::Global(global) = &imported.item {
                        claim(&global.ident);
                    }
                }
            }
        }
    }
}

// codegen.ts:1921
// The names of the wasm globals of a global `name` of this type, none of
// them one that `claimed` holds, which then holds them too.
pub(crate) fn claim_global_names(name: &str, ty: &Ty, claimed: &mut HashSet<String>) -> Vec<String> {
    let suffixes = flat_suffixes(ty);
    let mut n = 0usize;
    loop {
        let mut names: Vec<String> = suffixes.iter().map(|suffix| format!("{}{name}{suffix}", if n == 0 { String::new() } else { format!("_{n}_") })).collect();
        // Two parts of one global named alike take names apart, as a local's do.
        apart(&mut names, n, &mut |i, k| {
            let w = format!("_{k}_{name}{}", suffixes[i]);
            if claimed.contains(&w) {
                None
            } else {
                Some(w)
            }
        });
        if names.iter().any(|w| claimed.contains(w)) {
            n += 1;
            continue;
        }
        for w in &names {
            claimed.insert(w.clone());
        }
        return names;
    }
}

// codegen.ts:1939
// The registers that hold an expression's value, in order, when it names a
// variable or a member of one: point.x is $point_x, rect.origin is
// $rect_origin_x and $rect_origin_y.
pub(crate) fn registers_of(expr: &Expr, ctx: &mut CodegenContext) -> Option<Registers> {
    let expr = ungroup(expr);
    if let Expr::Ident(ident) = &expr {
        if let Some(names) = ctx.registers(&ident.name) {
            return Some(Registers { names, global: false });
        }
        let sym = ctx.symbol(&ident.name)?;
        return match &*sym {
            Symbol::Global { ty, .. } => Some(Registers { names: global_names(&ident.name, &ty.get(), ctx, None), global: true }),
            _ => None,
        };
    }
    // The variable first: only then is the value in registers to be counted
    let of = member_of(&expr, ctx)?;
    let object = registers_of(&of.object, ctx)?;
    let member = (of.values)();
    if member.start + member.count > object.names.len() {
        return None;
    }
    Some(Registers { names: object.names[member.start..member.start + member.count].to_vec(), global: object.global })
}

// codegen.ts:1957
pub(crate) fn registers_to_wat(regs: &Registers) -> String {
    let scope = if regs.global { "global" } else { "local" };
    regs.names.iter().map(|n| format!("({scope}.get ${n})")).collect::<Vec<_>>().join(" ")
}

// codegen.ts:1966
// Assigns a value to registers. A value of several parts is set part by part
// when it is written out that way. If a later part reads a register that an
// earlier part sets (p = Point(p.y, p.x)) it would see the new value, so then,
// as for a value that arrives in one piece, the whole value goes on the stack
// first.
pub(crate) fn set_registers(regs: &Registers, value: &str) -> String {
    let names = &regs.names;
    let set = if regs.global { "global.set" } else { "local.set" };
    if names.len() == 1 {
        return format!("({set} ${} {value})", names[0]);
    }
    let parts = try_split_multi_value(value, names.len());
    let reads = |part: &str, name: &str| {
        // !/^[\w.+$-]/.test(after)
        part.split(&format!("${name}")).skip(1).any(|after| !after.as_bytes().first().is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'$' | b'-')))
            || (regs.global && js_re!(r"\((?:call|call_indirect)\b").is_match(part))
    };
    if let Some(parts) = &parts {
        if !parts.iter().enumerate().any(|(i, part)| slice_of(names, 0, i).iter().any(|name| reads(part, name))) {
            return names.iter().enumerate().map(|(i, n)| format!("({set} ${n} {})", parts[i])).collect::<Vec<_>>().join("\n");
        }
    }
    let mut out = vec![value.to_string()];
    out.extend(names.iter().rev().map(|n| format!("({set} ${n})")));
    out.join("\n")
}

// codegen.ts:1981
// A slice's pointer, from the (ptr, len) pair. The length is still computed
// if it could trap or has effects.
pub(crate) fn slice_pointer(slice: &str) -> String {
    match try_split_multi_value(slice, 2) {
        Some(parts) if is_droppable(&parts[1]) => parts[0].clone(),
        _ => format!("(block (result i32) {slice} (drop))"),
    }
}

// codegen.ts:1988
// Indexing a packed *[N,M]T once gives the address of a row, a *[M]T, and
// not a value.
pub(crate) fn is_row_index(expr: &P<ast::IndexExpr>, ctx: &mut CodegenContext) -> bool {
    let Some(obj_type) = lookup_expr_type(&expr.object, ctx) else { return false };
    let u = unwrap(&obj_type);
    let array = match &*u {
        ResolvedType::Pointer(pointer) => unwrap(&pointer.pointee),
        _ => u.clone(),
    };
    array.as_array().is_some_and(|array| array.sizes.as_ref().is_some_and(|sizes| sizes.len() > 1))
}

// codegen.ts:1996
// The address of the element an index expression names: base + index * stride.
pub(crate) fn element_address(expr: &P<ast::IndexExpr>, ctx: &mut CodegenContext) -> String {
    let obj_type = lookup_expr_type(&expr.object, ctx);
    let mut base = expr_to_wat(&expr.object, ctx);
    let index = expr_to_wat(&expr.index, ctx);
    // For slice objects, extract just the pointer (first component)
    if obj_type.is_some_and(|t| matches!(&*t, ResolvedType::Slice(_))) {
        base = slice_pointer(&base);
    }
    index_offset(&expr.object, &base, &index, ctx).offset
}

// codegen.ts:2014
pub(crate) fn memory_place(expr: &Expr, ctx: &mut CodegenContext) -> Option<MemoryPlace> {
    let expr = ungroup(expr);
    let object = match &expr {
        Expr::Member(member) => ungroup(&member.object),
        Expr::Index(index) => ungroup(&index.object),
        _ => return None,
    };
    let obj_type = lookup_expr_type(&object, ctx)?;
    let u = unwrap(&obj_type);

    let member = match &expr {
        Expr::Index(index_expr) => {
            if let ResolvedType::Array(array) = &*u {
                if types::is_value_array(array) {
                    // An element of a fixed array is in memory when the array is.
                    let index = eval_comptime_index(&index_expr.index, ctx);
                    let stride = types::byte_size(&array.element);
                    let place = memory_place(&object, ctx);
                    return match (index, stride, place) {
                        (Some(index), Some(stride), Some(place)) => Some(MemoryPlace { base: place.base, offset: place.offset + index * stride }),
                        _ => None,
                    };
                }
            }
            if is_row_index(index_expr, ctx) {
                return None;
            }
            let index_expr = index_expr.clone();
            return Some(MemoryPlace { base: Rc::new(move |ctx: &mut CodegenContext| element_address(&index_expr, ctx)), offset: 0.0 });
        }
        Expr::Member(member) => &member.member,
        _ => return None,
    };

    let field = match member {
        ast::MemberAccess::Deref => {
            return Some(MemoryPlace { base: Rc::new(move |ctx: &mut CodegenContext| expr_to_wat(&object, ctx)), offset: 0.0 });
        }
        ast::MemberAccess::Field { name } => types::FieldKey::Name(name),
        ast::MemberAccess::Index { value } => types::FieldKey::Index(*value as usize),
        _ => return None,
    };
    if let ResolvedType::Pointer(pointer) = &*u {
        let offset = types::field_byte_offset(&pointer.pointee, field)?;
        return Some(MemoryPlace { base: Rc::new(move |ctx: &mut CodegenContext| expr_to_wat(&object, ctx)), offset });
    }
    let offset = types::field_byte_offset(&u, field)?;
    let place = memory_place(&object, ctx)?;
    Some(MemoryPlace { base: place.base, offset: place.offset + offset })
}

// codegen.ts:2048
pub(crate) fn lvalue_address_of(expr: &Expr, ctx: &mut CodegenContext) -> Option<String> {
    let place = memory_place(expr, ctx)?;
    let base = (place.base)(ctx);
    Some(if place.offset == 0.0 { base } else { format!("(i32.add {base} (i32.const {}))", js_number(place.offset)) })
}

// codegen.ts:2059
// Keeps `count` of the values an expression leaves on the stack, from `start`.
// When the expression is written out value by value, none has effects and the
// others cannot trap (Point(7, 1 / n).x still divides), the others are just
// left out. Otherwise it is evaluated whole and the others are dropped; the
// kept values wait in scratch locals while the ones under them go.
pub(crate) fn select_values(wat: &str, types: &[&str], start: usize, count: usize, ctx: &mut CodegenContext) -> String {
    let kept = |i: usize| i >= start && i < start + count;
    if let Some(parts) = try_split_multi_value(wat, types.len()) {
        if parts.iter().enumerate().all(|(i, part)| if kept(i) { is_repeatable(part) } else { is_droppable(part) }) {
            return slice_of(&parts, start, start + count).join(" ");
        }
    }
    let results = slice_of(types, start, start + count);
    let mut code = vec![wat.to_string()];
    code.extend(vec!["(drop)".to_string(); types.len().saturating_sub(start + count)]);
    if start > 0 {
        let temps: Vec<String> = results.iter().map(|t| scratch_local(ctx, t)).collect();
        code.extend(temps.iter().rev().map(|t| format!("(local.set {t})")));
        code.extend(vec!["(drop)".to_string(); start]);
        code.extend(temps.iter().map(|t| format!("(local.get {t})")));
    }
    format!("(block{} {})", if results.is_empty() { String::new() } else { format!(" (result {})", results.join(" ")) }, code.join(" "))
}

// codegen.ts:2078
// A member of a struct that is neither in a variable nor in memory but on the
// stack, such as a call's result: f().size.x. Follows the members down to that
// value and keeps the wasm values the last one covers. None when there is no
// such struct; a slice on the stack (f().len) has its own form in member_to_wat.
pub(crate) fn member_of_stack_value(expr: &Expr, ctx: &mut CodegenContext) -> Option<String> {
    // Down to the value the members are of, and only then, where it is on the
    // stack, which of its values they cover (see member_of)
    let mut members: Vec<Box<dyn Fn() -> MemberValues>> = Vec::new();
    let mut object = ungroup(expr);
    while let Some(member) = member_of(&object, ctx) {
        members.push(member.values);
        object = member.object;
    }
    if members.is_empty() {
        return None;
    }
    let ty = lookup_expr_type(&object, ctx)?;
    if unwrap(&ty).as_slice().is_some() || registers_of(&object, ctx).is_some() || memory_place(&object, ctx).is_some() {
        return None;
    }
    let covered: Vec<MemberValues> = members.iter().map(|values| values()).collect();
    let start = covered.iter().fold(0, |n, m| n + m.start);
    let wat = expr_to_wat(&object, ctx);
    Some(select_values(&wat, &type_to_wasm(&ty), start, covered[0].count, ctx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions_fold() {
        assert_eq!(fold_conversion("(i32.const -1)", &["i64.extend_i32_u"]), Some("(i64.const 4294967295)".to_string()));
        assert_eq!(fold_conversion("(i64.const 4294967297)", &["i32.wrap_i64"]), Some("(i32.const 1)".to_string()));
        assert_eq!(fold_conversion("(f32.const 1.5)", &["i32.reinterpret_f32", "i64.extend_i32_u"]), Some("(i64.const 1069547520)".to_string()));
        assert_eq!(fold_conversion("(f64.const -0)", &["i64.reinterpret_f64"]), Some("(i64.const -9223372036854775808)".to_string()));
        assert_eq!(fold_conversion("(i64.const 4609434218613702656)", &["f64.reinterpret_i64"]), Some("(f64.const 1.5)".to_string()));
        assert_eq!(fold_conversion("(f32.const nan)", &["i32.reinterpret_f32"]), Some("(i32.const 2143289344)".to_string()));
        assert_eq!(fold_conversion("(local.get $x)", &["i32.wrap_i64"]), None);
        assert_eq!(to_slot("(local.get $x)", "f32", "i64", SlotWay::Into), "(i64.extend_i32_u (i32.reinterpret_f32 (local.get $x)))");
        assert_eq!(to_slot("(local.get $x)", "f32", "i64", SlotWay::Out), "(f32.reinterpret_i32 (i32.wrap_i64 (local.get $x)))");
    }

    #[test]
    fn tails_and_registers() {
        assert_eq!(last_instruction_at("(a) (b (c)) \n"), Some(4));
        assert_eq!(last_instruction_at("(a) x"), None);
        assert_eq!(last_instruction_at(""), None);
        assert_eq!(last_instruction_at("(a \")\")"), Some(0));
        let tail = flat_tail("(local.set $t (x))\n(block $__tests (result i32)\n(if (a) (then (b) (br $__tests)))\n(c))", "(result i32)").unwrap();
        assert_eq!(tail.before, "(local.set $t (x))");
        assert_eq!(tail.inside, "(if (a) (then (b) (br $__tests)))\n(c)");
        let regs = Registers { names: vec!["p_x".to_string(), "p_y".to_string()], global: false };
        assert_eq!(set_registers(&regs, "(local.get $p_y) (local.get $p_x)"), "(local.get $p_y) (local.get $p_x)\n(local.set $p_y)\n(local.set $p_x)");
        assert_eq!(set_registers(&regs, "(i32.const 1) (local.get $p_x_z)"), "(local.set $p_x (i32.const 1))\n(local.set $p_y (local.get $p_x_z))");
        assert_eq!(slice_pointer("(local.get $s_ptr) (local.get $s_len)"), "(local.get $s_ptr)");
        assert_eq!(slice_pointer("(call $f)"), "(block (result i32) (call $f) (drop))");
        let same = |wat: &str| wat.to_string();
        assert_eq!(use_twice("(local.get $a)", &same, "t", "(local.set $b (i32.const 1))"), ("(local.get $a)".to_string(), "(local.get $a)".to_string()));
        assert_eq!(use_twice("(local.get $a)", &same, "t", "(local.tee $a (i32.const 1))"), ("(local.tee $t (local.get $a))".to_string(), "(local.get $t)".to_string()));
        assert_eq!(use_twice("(global.get $g.x)", &same, "t", "(call $f)"), ("(local.tee $t (global.get $g.x))".to_string(), "(local.get $t)".to_string()));
        assert_eq!(js_number_of("1e+21"), 1e21);
        assert!(js_number_of("0x1p3").is_nan());
    }
}
