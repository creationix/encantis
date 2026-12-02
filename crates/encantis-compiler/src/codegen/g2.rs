//! codegen.ts 2095–3946: members, indexes, ranges, `??`, `if` and `if let`,
//! tuples, conversions, array literals, `match`, statements, loops, bodies.
//! See `mod.rs` for the rules.

#![allow(dead_code, unused_variables, unused_imports)]

use super::*;
use crate::ast::{arg_value, part_binding, ArmBody, AssignOp, LiteralValue, MatchPatternElement, MatchPatternKind, MemberAccess, PatternElementKind};
use crate::types::{byte_size, is_float, is_signed, ArrayRT, PrimitiveName, TyId};
use crate::utils::bigint_to_number;
use crate::wide_int::wide_call;

// `sizes?.[0]` where it is a number
fn first_size(a: &ArrayRT) -> Option<f64> {
    a.sizes.as_ref().and_then(|sizes| sizes.first()).and_then(|size| size.fixed())
}

// ` (else body)`, or nothing for an empty body: an if with an empty else
// branch has no `(else)` at all (see mod.rs).
fn else_wat(body: &str) -> String {
    if body.trim().is_empty() {
        String::new()
    } else {
        format!(" (else {body})")
    }
}

// `(local.set $t)` for each of `temps`, the last first
fn sets_reversed(temps: &[String]) -> Vec<String> {
    temps.iter().rev().map(|t| format!("(local.set {t})")).collect()
}

// `Array(n).fill(text).join(sep)`
fn repeated(text: &str, n: usize, sep: &str) -> String {
    vec![text; n].join(sep)
}

fn no_element_size(element: &Ty) -> ! {
    panic!("Cannot determine element size for {}", element.kind())
}

// codegen.ts:2095
/// `Array length must be compile-time known` (2151, 2196) is `refuse`d.
pub(crate) fn member_to_wat(expr: &P<ast::MemberExpr>, ctx: &mut CodegenContext) -> String {
    let member = &expr.member;
    let whole = Expr::Member(expr.clone());
    let is_part = matches!(member, MemberAccess::Field { .. } | MemberAccess::Index { .. });

    if is_part {
        // Struct field access: flatten to local.get with field suffix
        // Supports chained access: r.origin.x → local.get $r_origin_x
        if let Some(regs) = registers_of(&whole, ctx) {
            return registers_to_wat(&regs);
        }
        if let Some(picked) = member_of_stack_value(&whole, ctx) {
            return picked;
        }
    }

    if let MemberAccess::Field { name } = member {
        let name: &str = name;
        // Get the type of the object to check for indexed/pointer-to-indexed
        let obj_type = lookup_expr_type(&expr.object, ctx);

        match obj_type.as_deref() {
            // Handle .ptr, .len on slice types
            Some(ResolvedType::Slice(slice)) => {
                let obj_type = obj_type.as_ref().unwrap();
                if name == "ptr" || name == "len" {
                    let idx = if name == "ptr" { 0 } else { 1 };
                    // A slice in memory: load the one part.
                    if let Some(addr) = lvalue_address_of(&expr.object, ctx) {
                        return format!("(i32.load{} {addr})", at_offset(idx as f64 * 4.0));
                    }
                    let full = expr_to_wat(&expr.object, ctx);
                    if let Some(parts) = try_split_multi_value(&full, 2) {
                        if is_droppable(&parts[1 - idx]) {
                            return parts[idx].clone();
                        }
                    }
                    // A slice that comes off the stack (a call, a ?? fallback), or whose
                    // other part has to run: drop the part we don't want. For .len, ptr
                    // sits under it, so park len first.
                    if idx == 0 {
                        return format!("(block (result i32) {full} (drop))");
                    }
                    let tmp = format!("$__len_{}", scratch_id(expr.span.start));
                    return format!("(block (result i32) {full} (local.set {tmp}) (drop) (local.get {tmp}))");
                }
                if name == "wid" {
                    // Element byte size is always compile-time known
                    let Some(elem_size) = byte_size(&types::table_row(obj_type).unwrap_or_else(|| slice.element.clone())) else {
                        no_element_size(&slice.element)
                    };
                    return format!("(i32.const {})", js_number(elem_size));
                }
            }

            // Handle .ptr, .len, .wid on array types
            Some(ResolvedType::Array(array)) => {
                let obj_type = obj_type.as_ref().unwrap();
                if name == "ptr" {
                    // For array, return the array pointer itself
                    return expr_to_wat(&expr.object, ctx);
                }
                if name == "len" {
                    // For fixed array, length is compile-time constant from sizes
                    if let Some(size) = first_size(array) {
                        return format!("(i32.const {})", js_number(size));
                    }
                    if types::framed_array(obj_type).is_some() {
                        let ptr = expr_to_wat(&expr.object, ctx);
                        return scanned_length(&ptr, obj_type, ctx);
                    }
                    refuse("Array length must be compile-time known");
                    return "(unreachable)".to_string();
                }
                if name == "wid" {
                    let Some(elem_size) = byte_size(&array.element) else { no_element_size(&array.element) };
                    return format!("(i32.const {})", js_number(elem_size));
                }
            }

            Some(ResolvedType::Pointer(pointer)) => match &*pointer.pointee {
                // Handle .ptr, .len, .wid on pointer-to-slice types
                ResolvedType::Slice(slice_type) => {
                    if name == "ptr" {
                        // For pointer-to-slice, .ptr loads the pointer field from memory
                        return format!("(i32.load {})", expr_to_wat(&expr.object, ctx));
                    }
                    if name == "len" {
                        // For pointer-to-slice, .len loads the length field (offset +4)
                        return format!("(i32.load offset=4 {})", expr_to_wat(&expr.object, ctx));
                    }
                    if name == "wid" {
                        let Some(elem_size) = byte_size(&types::table_row(&pointer.pointee).unwrap_or_else(|| slice_type.element.clone())) else {
                            no_element_size(&slice_type.element)
                        };
                        return format!("(i32.const {})", js_number(elem_size));
                    }
                }
                // Handle .ptr, .len, .wid on pointer-to-array types
                ResolvedType::Array(array_type) => {
                    let obj_type = obj_type.as_ref().unwrap();
                    if name == "ptr" {
                        // For pointer-to-array, .ptr is just the pointer value itself
                        return expr_to_wat(&expr.object, ctx);
                    }
                    if name == "len" {
                        // For fixed array, length is compile-time constant
                        if let Some(size) = first_size(array_type) {
                            return format!("(i32.const {})", js_number(size));
                        }
                        if types::framed_array(obj_type).is_some() {
                            let ptr = expr_to_wat(&expr.object, ctx);
                            return scanned_length(&ptr, obj_type, ctx);
                        }
                        refuse("Array length must be compile-time known");
                        return "(unreachable)".to_string();
                    }
                    if name == "wid" {
                        let Some(elem_size) = byte_size(&types::table_row(obj_type).unwrap_or_else(|| array_type.element.clone())) else {
                            no_element_size(&array_type.element)
                        };
                        return format!("(i32.const {})", js_number(elem_size));
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    if is_part {
        // A member of a struct in memory (iovecs[0].len, p.x through a pointer,
        // xs[i].b.c): load it from its offset.
        let addr = lvalue_address_of(&whole, ctx);
        let ty = if addr.is_none() { None } else { lookup_expr_type(&whole, ctx) };
        if let (Some(addr), Some(ty)) = (&addr, &ty) {
            return load_from_memory(ty, addr, ctx);
        }
        return expr_to_wat(&expr.object, ctx);
    }

    if matches!(member, MemberAccess::Deref) {
        // Pointer dereference: .* - load from memory
        let ptr = expr_to_wat(&expr.object, ctx);
        let Some(ty) = lookup_expr_type(&whole, ctx) else { panic!("Missing type for pointer dereference at offset {}", expr.span.start) };
        return load_from_memory(&ty, &ptr, ctx);
    }

    // Type pun: ptr.u64 → reinterprets the pointer, no load
    // The result is a many-pointer [*]T — actual loads happen at index/deref
    expr_to_wat(&expr.object, ctx)
}

// codegen.ts:2236
pub(crate) fn index_offset(object: &Expr, base: &str, index: &str, ctx: &mut CodegenContext) -> IndexOffset {
    let array_type = lookup_expr_type(object, ctx);
    let mut elem_size = 1.0;
    // The elements of a table are its row pointers.
    let row = array_type.as_ref().and_then(types::table_row);
    if let Some(row) = row {
        elem_size = byte_size(&row).unwrap_or(4.0);
    } else if let Some(array_type) = &array_type {
        match &**array_type {
            ResolvedType::Slice(s) => elem_size = byte_size(&s.element).unwrap_or(1.0),
            ResolvedType::Array(a) => elem_size = byte_size(&a.element).unwrap_or(1.0),
            ResolvedType::Pointer(p) => match &*p.pointee {
                // Multi-dim *[N,M]T: stride is the full inner dimension size, not just the element
                ResolvedType::Array(inner_array) => match &inner_array.sizes {
                    Some(sizes) if sizes.len() > 1 => {
                        let inner_total = sizes[1..].iter().fold(1.0, |a, b| a * b.fixed().unwrap_or(1.0));
                        elem_size = byte_size(&inner_array.element).unwrap_or(1.0) * inner_total;
                    }
                    _ => elem_size = byte_size(&inner_array.element).unwrap_or(1.0),
                },
                _ => elem_size = byte_size(&p.pointee).unwrap_or(1.0),
            },
            _ => {}
        }
    }
    let offset = if elem_size == 1.0 { format!("(i32.add {base} {index})") } else { format!("(i32.add {base} (i32.mul {index} (i32.const {})))", js_number(elem_size)) };
    IndexOffset { offset, elem_size }
}

// codegen.ts:2266
pub(crate) fn index_to_wat(expr: &P<ast::IndexExpr>, ctx: &mut CodegenContext) -> String {
    let whole = Expr::Index(expr.clone());
    // Value array [N]T: index with comptime constant → local.get
    if let Some(regs) = registers_of(&whole, ctx) {
        return registers_to_wat(&regs);
    }
    if let Some(picked) = member_of_stack_value(&whole, ctx) {
        return picked;
    }

    // Get result type
    let Some(ty) = lookup_expr_type(&whole, ctx) else { panic!("Missing type for index expression at offset {}", expr.span.start) };
    // Multi-dim indexing returns a pointer — just compute address, don't load
    if is_row_index(expr, ctx) {
        return element_address(expr, ctx);
    }
    if ctx.unproven.contains(&expr.id) {
        return checked_index_to_wat(expr, &ty, ctx);
    }
    let Some(addr) = lvalue_address_of(&whole, ctx) else { panic!("Cannot index this expression at offset {}", expr.span.start) };
    load_from_memory(&ty, &addr, ctx)
}

// codegen.ts:2290
// xs[i] with an index not known to be in range, on a slice or a *[N]T of
// pointers or slices: the element, an optional, is none (0) when i is out of
// range. The container and the index are evaluated once, in that order; parts
// that are locals or constants are used as they are.
pub(crate) fn checked_index_to_wat(expr: &P<ast::IndexExpr>, ty: &Ty, ctx: &mut CodegenContext) -> String {
    let obj_type = lookup_expr_type(&expr.object, ctx);
    let u = obj_type.as_ref().map(unwrap);
    let mut setup: Vec<String> = Vec::new();
    fn keep(wat: &str, setup: &mut Vec<String>, ctx: &mut CodegenContext) -> String {
        if is_simple(wat) {
            return wat.to_string();
        }
        let local = scratch_local(ctx, "i32");
        setup.push(format!("(local.set {local} {wat})"));
        format!("(local.get {local})")
    }
    let obj = expr_to_wat(&expr.object, ctx);
    let base: String;
    let len: String;
    // A *[N]T: its N
    let sized = match u.as_deref() {
        Some(ResolvedType::Pointer(p)) => match &*p.pointee {
            ResolvedType::Array(a) => first_size(a),
            _ => None,
        },
        _ => None,
    };
    if matches!(u.as_deref(), Some(ResolvedType::Slice(_))) {
        if let Some(parts) = try_split_multi_value(&obj, 2) {
            base = keep(&parts[0], &mut setup, ctx);
            len = keep(&parts[1], &mut setup, ctx);
        } else {
            let ptr = scratch_local(ctx, "i32");
            let length = scratch_local(ctx, "i32");
            setup.push(obj);
            setup.push(format!("(local.set {length})"));
            setup.push(format!("(local.set {ptr})"));
            base = format!("(local.get {ptr})");
            len = format!("(local.get {length})");
        }
    } else if let Some(size) = sized {
        base = keep(&obj, &mut setup, ctx);
        len = format!("(i32.const {})", js_number(size));
    } else if let Some(u) = u.as_ref().filter(|u| types::framed_array(u).is_some()) {
        base = keep(&obj, &mut setup, ctx);
        let scanned = scanned_length(&base, u, ctx);
        len = keep(&scanned, &mut setup, ctx);
    } else {
        panic!("Cannot check this index at offset {}", expr.span.start);
    }
    let index_wat = expr_to_wat(&expr.index, ctx);
    let index = keep(&index_wat, &mut setup, ctx);
    let results = type_to_wasm(ty).join(" ");
    let IndexOffset { offset, .. } = index_offset(&expr.object, &base, &index, ctx);
    let none = type_to_wasm(ty).iter().map(|wt| zero_of(wt)).collect::<Vec<_>>().join(" ");
    let value = format!("(if (result {results}) (i32.lt_u {index} {len}) (then {}) (else {none}))", load_from_memory(ty, &offset, ctx));
    if setup.is_empty() {
        value
    } else {
        format!("(block (result {results})\n{}\n{value})", setup.join("\n"))
    }
}

// codegen.ts:2335
// items[start..end]: (ptr + start * stride, end - start). Parts that are
// locals or constants are used directly, so a proven range stays two plain
// values; anything else goes through a scratch local, evaluated once. An
// optional result (?[]T) is (0, 0) unless start <= end <= length.
/// `a range on a many-pointer needs an end` (2377) is `refuse`d.
pub(crate) fn slice_to_wat(expr: &P<ast::SliceExpr>, ctx: &mut CodegenContext) -> String {
    let whole = Expr::Slice(expr.clone());
    let result_type = lookup_expr_type(&whole, ctx);
    let obj_type = lookup_expr_type(&expr.object, ctx);
    let (Some(result_type), Some(obj_type)) = (result_type, obj_type) else { panic!("Missing types for range at offset {}", expr.span.start) };
    let ResolvedType::Slice(result_slice) = &*result_type else { panic!("Missing types for range at offset {}", expr.span.start) };
    let u = unwrap(&obj_type);
    let stride = byte_size(&types::table_row(&result_type).unwrap_or_else(|| result_slice.element.clone())).unwrap_or(1.0);
    let uid = scratch_id(expr.span.start);
    let mut setup: Vec<String> = Vec::new();
    // The object, then the bounds, in order (N16): a part is read where it
    // stands, or through the named scratch local where it is more than a plain
    // read, or where a part after it sets a local it reads.
    let obj = expr_to_wat(&expr.object, ctx);
    let start_wat = expr.start.as_ref().map(|start| expr_to_wat(start, ctx));
    let end_given = expr.end.as_ref().map(|end| expr_to_wat(end, ctx));
    fn later<'w>(wats: &[Option<&'w str>]) -> Vec<&'w str> {
        wats.iter().filter_map(|w| *w).collect()
    }
    fn keep(wat: &str, name: &str, after: &[&str], uid: Offset, setup: &mut Vec<String>) -> String {
        if is_simple(wat) && !after.iter().any(|w| sets_local_of(w, wat)) {
            return wat.to_string();
        }
        setup.push(format!("(local.set $__sl_{name}_{uid} {wat})"));
        format!("(local.get $__sl_{name}_{uid})")
    }

    let ptr: String;
    let len: Option<String>;
    if matches!(&*u, ResolvedType::Slice(_)) {
        if let Some(parts) = try_split_multi_value(&obj, 2) {
            ptr = keep(&parts[0], "p", &later(&[Some(&parts[1]), start_wat.as_deref(), end_given.as_deref()]), uid, &mut setup);
            len = Some(keep(&parts[1], "n", &later(&[start_wat.as_deref(), end_given.as_deref()]), uid, &mut setup));
        } else {
            setup.push(obj);
            setup.push(format!("(local.set $__sl_n_{uid})"));
            setup.push(format!("(local.set $__sl_p_{uid})"));
            ptr = format!("(local.get $__sl_p_{uid})");
            len = Some(format!("(local.get $__sl_n_{uid})"));
        }
    } else {
        ptr = keep(&obj, "p", &later(&[start_wat.as_deref(), end_given.as_deref()]), uid, &mut setup);
        let pointee = match &*u {
            ResolvedType::Pointer(p) => Some(unwrap(&p.pointee)),
            _ => None,
        };
        let size = match pointee.as_deref() {
            Some(ResolvedType::Array(a)) => first_size(a),
            _ => None,
        };
        len = size.map(|size| format!("(i32.const {})", js_number(size)));
    }
    let start = match start_wat.as_deref() {
        Some(start_wat) if !start_wat.is_empty() => keep(start_wat, "a", &later(&[end_given.as_deref()]), uid, &mut setup),
        _ => "(i32.const 0)".to_string(),
    };
    let end_wat = end_given.clone().or_else(|| len.clone());
    let Some(end_wat) = end_wat.filter(|wat| !wat.is_empty()) else {
        refuse("a range on a many-pointer needs an end");
        return "(unreachable)".to_string();
    };
    let end = keep(&end_wat, "b", &[], uid, &mut setup);

    let first = if start == "(i32.const 0)" {
        ptr
    } else if stride == 1.0 {
        format!("(i32.add {ptr} {start})")
    } else {
        format!("(i32.add {ptr} (i32.mul {start} (i32.const {})))", js_number(stride))
    };
    let count = if start == "(i32.const 0)" { end.clone() } else { format!("(i32.sub {end} {start})") };
    let value = if !result_slice.optional {
        format!("{first} {count}")
    } else {
        // `${len}` of no length is "null" in TypeScript
        let fits = format!("(i32.and (i32.le_u {start} {end}) (i32.le_u {end} {}))", len.as_deref().unwrap_or("null"));
        format!("(if (result i32 i32) {fits} (then {first} {count}) (else (i32.const 0) (i32.const 0)))")
    };
    if setup.is_empty() {
        return value;
    }
    format!("(block (result i32 i32)\n{}\n{value})", setup.join("\n"))
}

// The loop of a fill that stores each element (rangeAssignToWat's two)
fn fill_loop(set_dst: &str, set: &str, store: &str, uid: Offset, p: &str, n: &str, stride: f64) -> String {
    format!(
        "{set_dst}\n{set}\n(block $__fill_{uid}\n  (loop $__fill_next_{uid}\n    (br_if $__fill_{uid} (i32.eqz (local.get {n})))\n    {store}\n    (local.set {p} (i32.add (local.get {p}) (i32.const {stride})))\n    (local.set {n} (i32.sub (local.get {n}) (i32.const 1)))\n    (br $__fill_next_{uid})))",
        stride = js_number(stride)
    )
}

// codegen.ts:2397
// dst[a..b] = v (fill) or dst[a..b] = src (copy), as memory.fill/memory.copy.
// The checker has proven the range in bounds and, for a copy, the lengths equal.
pub(crate) fn range_assign_to_wat(target: &P<ast::SliceExpr>, value: &Expr, ctx: &mut CodegenContext) -> String {
    let dst_type = lookup_expr_type(&Expr::Slice(target.clone()), ctx);
    let Some(dst_type) = dst_type.filter(|t| matches!(&**t, ResolvedType::Slice(_))) else { panic!("Missing type for range at offset {}", target.span.start) };
    let ResolvedType::Slice(dst_slice) = &*dst_type else { unreachable!() };
    // An element as it lies in memory: in a table, the pointer to its row.
    let cell = types::table_row(&dst_type).unwrap_or_else(|| dst_slice.element.clone());
    let stride = byte_size(&cell).unwrap_or(1.0);
    let uid = scratch_id(target.span.start);
    let p = format!("$__bulk_p_{uid}");
    let n = format!("$__bulk_n_{uid}");
    let get_p = format!("(local.get {p})");
    let set_dst = format!("{}\n(local.set {n})\n(local.set {p})", slice_to_wat(target, ctx));
    let bytes = if stride == 1.0 { format!("(local.get {n})") } else { format!("(i32.mul (local.get {n}) (i32.const {}))", js_number(stride)) };
    let value_type = lookup_expr_type(value, ctx);
    let vu = value_type.as_ref().map(unwrap);

    if !ctx.fills.contains(&target.id) {
        // Copy: the source pointer is the first part of a slice, or the pointer
        // itself. An array held in registers is stored, element by element.
        let src = expr_to_wat(value, ctx);
        if let Some(vu) = vu.as_ref().filter(|vu| matches!(&***vu, ResolvedType::Array(_))) {
            return format!("{set_dst}\n{}", store_to_memory(vu, &get_p, &src, ctx, None));
        }
        let src_ptr = if matches!(vu.as_deref(), Some(ResolvedType::Slice(_))) { slice_pointer(&src) } else { src };
        return format!("{set_dst}\n(memory.copy (local.get {p}) {src_ptr} {bytes})");
    }

    // An element that holds an enum is never zeros to a memory.fill: a fill
    // would write the padding a store leaves. Each element is stored as an
    // assignment stores it, from what is computed once before the loop: the
    // values of the parts of a value written as variants (its tags are
    // constants), or all the registers of any other value.
    if types::enum_in(&cell).is_some() {
        let fixed = fixed_parts(&cell, value, 0.0, ctx);
        let set: String;
        let store: String;
        if let Some(fixed) = fixed {
            let mut sets: Vec<String> = Vec::new();
            let mut held: Vec<StoredPart> = Vec::with_capacity(fixed.len());
            for part in fixed {
                if CONSTANT.is_match(&part.value) {
                    held.push(part);
                    continue;
                }
                let t = scratch_local(ctx, type_to_wasm_single(&part.ty));
                sets.push(format!("{}\n(local.set {t})", part.value));
                held.push(StoredPart { value: format!("(local.get {t})"), ..part });
            }
            set = sets.join("\n");
            store = store_parts(&held, &get_p, ctx);
        } else {
            let v = expr_to_wat(value, ctx);
            let temps: Vec<String> = type_to_wasm(&cell).iter().map(|wt| scratch_local(ctx, wt)).collect();
            let mut lines = vec![v];
            lines.extend(sets_reversed(&temps));
            set = lines.join("\n");
            let regs: Vec<String> = temps.iter().map(|t| format!("(local.get {t})")).collect();
            let mut cursor = 0;
            store = store_regs_at(&cell, &get_p, 0.0, &regs, &mut cursor, ctx);
        }
        return fill_loop(&set_dst, &set, &store, uid, &p, &n, stride);
    }

    let v = expr_to_wat(value, ctx);
    let wasm = type_to_wasm(&cell);
    // Zeros: every value the element is held in is a constant 0 (a struct, a
    // wide integer or none for an optional slice all of zeros, too).
    let parts = if wasm.len() == 1 { Some(vec![v.clone()]) } else { try_split_multi_value(&v, wasm.len()) };
    let is_zero = parts.is_some_and(|parts| parts.iter().all(|part| js_re!(r"^\((i32|i64|f32|f64)\.const (0|0x0|-?0\.0+|0e0)\)$").is_match(part)));
    if (wasm.len() == 1 && stride == 1.0) || is_zero {
        // Bytes, or zeros of any width: one memory.fill.
        return format!("{set_dst}\n(memory.fill (local.get {p}) {} {bytes})", if is_zero { "(i32.const 0)" } else { &v });
    }
    // Wider elements, and elements of several values (a struct, a slice, a
    // wide integer): the value is computed once, and stored into each one.
    let set: String;
    let held: String;
    if wasm.len() == 1 {
        let t = format!("$__bulk_v_{uid}");
        set = format!("(local.set {t} {v})");
        held = format!("(local.get {t})");
    } else {
        let temps: Vec<String> = wasm.iter().map(|wt| scratch_local(ctx, wt)).collect();
        let mut lines = vec![v];
        lines.extend(sets_reversed(&temps));
        set = lines.join("\n");
        held = temps.iter().map(|t| format!("(local.get {t})")).collect::<Vec<_>>().join(" ");
    }
    let store = store_to_memory(&cell, &get_p, &held, ctx, None);
    fill_loop(&set_dst, &set, &store, uid, &p, &n, stride)
}

// codegen.ts:2497
// &items[i]: the element's address. For an optional result (?*T, when the
// index isn't known to be in range) it's 0 when i is out of range.
/// `&items[i] on a slice expression: ...` (2506) is `refuse`d.
pub(crate) fn address_of_index_to_wat(expr: &P<ast::UnaryExpr>, target: &P<ast::IndexExpr>, ctx: &mut CodegenContext) -> Option<String> {
    let result_type = lookup_expr_type(&Expr::Unary(expr.clone()), ctx);
    let obj_type = lookup_expr_type(&target.object, ctx);
    let (Some(result_type), Some(obj_type)) = (result_type, obj_type) else { return None };
    let ResolvedType::Pointer(result_pointer) = &*result_type else { return None };
    let u = unwrap(&obj_type);
    let is_slice = matches!(&*u, ResolvedType::Slice(_));
    let mut base = expr_to_wat(&target.object, ctx);
    let mut len: String;
    // The array a pointer points to, as it is written
    let pointee_array = match &*u {
        ResolvedType::Pointer(p) => match &*p.pointee {
            ResolvedType::Array(a) => Some(a),
            _ => None,
        },
        _ => None,
    };
    if is_slice {
        let Some(parts) = try_split_multi_value(&base, 2) else {
            refuse("&items[i] on a slice expression: assign the slice to a let first");
            return Some("(unreachable)".to_string());
        };
        base = parts[0].clone();
        len = parts[1].clone();
    } else if let Some(size) = pointee_array.and_then(first_size) {
        len = format!("(i32.const {})", js_number(size));
    } else if pointee_array.is_some_and(|a| a.sizes.is_none()) {
        // A many-pointer's element: its address, unchecked.
        let index = expr_to_wat(&target.index, ctx);
        return Some(index_offset(&target.object, &base, &index, ctx).offset);
    } else {
        return None;
    }
    if !result_pointer.optional {
        // The length isn't used, but still runs if it could trap or has effects.
        if is_slice && !is_droppable(&len) {
            base = format!("(block (result i32) {base} {len} (drop))");
        }
        let index = expr_to_wat(&target.index, ctx);
        return Some(index_offset(&target.object, &base, &index, ctx).offset);
    }
    let uid = scratch_id(expr.span.start);
    let idx = format!("$__addr_idx_{uid}");
    // The object, then the index (N16), where the two orders can differ
    let index_wat = expr_to_wat(&target.index, ctx);
    let obj = if is_slice { format!("{base} {len}") } else { base.clone() };
    let mut setup = String::new();
    if !commutes(&obj, &index_wat) && !commutes(&index_wat, &obj) {
        setup = format!("(local.set $__addr_ptr_{uid} {base}) ");
        base = format!("(local.get $__addr_ptr_{uid})");
        if is_slice {
            setup += &format!("(local.set $__addr_len_{uid} {len}) ");
            len = format!("(local.get $__addr_len_{uid})");
        }
    }
    let IndexOffset { offset, .. } = index_offset(&target.object, &base, &format!("(local.get {idx})"), ctx);
    let check = format!("(if (result i32) (i32.lt_u (local.tee {idx} {index_wat}) {len}) (then {offset}) (else (i32.const 0)))");
    Some(if setup.is_empty() { check } else { format!("(block (result i32) {setup}{check})") })
}

// codegen.ts:2544
// The length of a null-terminated *[!]T (or [!]T): how many elements come
// before the first one whose bytes are all zero, as the data packer ends it.
// Each element is read as one integer of its width (the checker allows 1, 2,
// 4 or 8 bytes); a row of a table is its pointer. `ptr` is evaluated once.
pub(crate) fn scanned_length(ptr: &str, obj_type: &Ty, ctx: &mut CodegenContext) -> String {
    let Some(framed) = types::framed_array(obj_type) else { panic!("no length to scan for in {}", types::type_to_string(obj_type)) };
    let ResolvedType::Array(framed_array) = &*framed else { unreachable!() };
    let width = byte_size(&types::table_row(obj_type).unwrap_or_else(|| framed_array.element.clone()));
    let load = match width {
        Some(1.0) => "i32.load8_u",
        Some(2.0) => "i32.load16_u",
        Some(4.0) => "i32.load",
        Some(8.0) => "i64.load",
        _ => panic!("cannot scan for the end of {}", types::type_to_string(obj_type)),
    };
    let width = width.unwrap_or(0.0);
    let zero = if width == 8.0 { "i64.eqz" } else { "i32.eqz" };
    let at = scratch_local(ctx, "i32");
    let n = scratch_local(ctx, "i32");
    let label = format!("$__scan{}", &at[1..]);
    let element = if width == 1.0 {
        format!("(i32.add (local.get {at}) (local.get {n}))")
    } else {
        format!("(i32.add (local.get {at}) (i32.mul (local.get {n}) (i32.const {})))", js_number(width))
    };
    format!(
        "(block (result i32) (local.set {at} {ptr}) (local.set {n} (i32.const 0)) (block {label} (loop {label}_next (br_if {label} ({zero} ({load} {element}))) (local.set {n} (i32.add (local.get {n}) (i32.const 1))) (br {label}_next))) (local.get {n}))"
    )
}

// codegen.ts:2560
// The value of a constant index or count: a literal as written, or what the
// checker worked out for a constant expression (v[1 + 1], [0; k]).
/// A JavaScript number: `Number(value)` of the constant.
pub(crate) fn eval_comptime_index(expr: &Expr, ctx: &mut CodegenContext) -> Option<f64> {
    if let Expr::Literal(literal) = expr {
        if let LiteralValue::Int { value, .. } = &literal.value {
            return Some(bigint_to_number(value));
        }
    }
    if let Some(ComptimeValue::Int { value }) = ctx.constants.get(&expr.id()) {
        return Some(bigint_to_number(value));
    }
    if let Expr::Annotation(annotation) = expr {
        return eval_comptime_index(&annotation.expr, ctx);
    }
    None
}

// codegen.ts:2571
// How many times a repeat literal repeats its value.
pub(crate) fn repeat_count(expr: &P<ast::RepeatExpr>, ctx: &mut CodegenContext) -> Option<f64> {
    eval_comptime_index(&expr.count, ctx)
}

// codegen.ts:2580
// Whether the elements an index expression reads are optionals themselves
// (in a []?*T): then if let and ?? check the element as well as the index,
// as for any optional, reading it none when the index is out of range. An
// array value ([3]?*T, also a field of a struct in memory) is indexed only by
// a constant in range, so only its element is checked.
pub(crate) fn holds_optionals(expr: &P<ast::IndexExpr>, ctx: &mut CodegenContext) -> bool {
    let obj_type = lookup_expr_type(&expr.object, ctx);
    let u = obj_type.as_ref().map(unwrap);
    let pointee = match u.as_deref() {
        Some(ResolvedType::Pointer(p)) => Some(unwrap(&p.pointee)),
        _ => None,
    };
    let element = match u.as_deref() {
        Some(ResolvedType::Slice(s)) => Some(s.element.clone()),
        Some(ResolvedType::Array(a)) => Some(a.element.clone()),
        _ => match pointee.as_deref() {
            Some(ResolvedType::Array(a)) => Some(a.element.clone()),
            _ => None,
        },
    };
    element.is_some_and(|element| types::is_optional(&unwrap(&element)))
}

// codegen.ts:2588
pub(crate) fn coalesce_to_wat(expr: &P<ast::CoalesceExpr>, ctx: &mut CodegenContext) -> String {
    let Some(elem_type) = ctx.types.get(&type_key(expr.span.start, "CoalesceBinding")).cloned() else { panic!("Missing element type for coalesce") };

    let fallback_val = expr_to_wat(&expr.fallback, ctx);
    let result_types = type_to_wasm(&elem_type);
    let result_str = format!("(result {})", result_types.join(" "));

    // Check if this is a bounds-checked index expression
    if let Expr::Index(index_expr) = &expr.expr {
        if !holds_optionals(index_expr, ctx) {
            return coalesce_index_to_wat(index_expr, &elem_type, &fallback_val, &result_str, scratch_id(expr.span.start), ctx);
        }
    }

    // Generic optional unwrap: check ptr != 0
    let uid = scratch_id(expr.span.start);
    let ptr_local = format!("__coal_ptr_{uid}");
    let left_wat = expr_to_wat(&expr.expr, ctx);

    if result_types.len() == 2 {
        // Slice optional: (ptr, len) — check ptr component
        let len_local = format!("__coal_len_{uid}");
        return format!(
            "{left_wat}\n(local.set ${len_local})\n(local.set ${ptr_local})\n(if {result_str} (local.get ${ptr_local}) (then (local.get ${ptr_local}) (local.get ${len_local})) (else {fallback_val}))"
        );
    }

    // Optional host reference: an externref, none where it is null
    if matches!(&*unwrap(&elem_type), ResolvedType::Host(_)) {
        let ref_local = format!("__coal_ref_{uid}");
        return format!("(local.set ${ref_local} {left_wat})\n(if {result_str} (ref.is_null (local.get ${ref_local})) (then {fallback_val}) (else (local.get ${ref_local})))");
    }

    // Pointer optional: single i32 — check nonzero
    format!("(local.set ${ptr_local} {left_wat})\n(if {result_str} (local.get ${ptr_local}) (then (local.get ${ptr_local})) (else {fallback_val}))")
}

// codegen.ts:2625
pub(crate) fn coalesce_index_to_wat(index_expr: &P<ast::IndexExpr>, elem_type: &Ty, fallback_val: &str, result_str: &str, uid: Offset, ctx: &mut CodegenContext) -> String {
    let idx_local = format!("__coal_idx_{uid}");
    let ptr_local = format!("__coal_ptr_{uid}");
    let len_local = format!("__coal_len_{uid}");

    let obj_type = lookup_expr_type(&index_expr.object, ctx);

    let mut parts: Vec<String> = Vec::new();
    // The object, then the index (N16), where the two orders can differ
    let index_wat = expr_to_wat(&index_expr.index, ctx);
    let obj = expr_to_wat(&index_expr.object, ctx);
    let index_first = commutes(&obj, &index_wat) || commutes(&index_wat, &obj);
    let set_index = format!("(local.set ${idx_local} {index_wat})");
    if index_first {
        parts.push(set_index.clone());
    }

    // The array a pointer points to, as it is written
    let pointee_array = match obj_type.as_deref() {
        Some(ResolvedType::Pointer(p)) => match &*p.pointee {
            ResolvedType::Array(a) => Some(a),
            _ => None,
        },
        _ => None,
    };
    if matches!(obj_type.as_deref(), Some(ResolvedType::Slice(_))) {
        parts.push(format!("{obj}\n(local.set ${len_local})\n(local.set ${ptr_local})"));
    } else if let (Some(array_type), Some(obj_type)) = (pointee_array, &obj_type) {
        parts.push(format!("(local.set ${ptr_local} {obj})"));
        // N, also of a packed *[NxM]T, whose rows are counted the same way
        if let Some(size) = first_size(array_type) {
            parts.push(format!("(local.set ${len_local} (i32.const {}))", js_number(size)));
        } else if types::framed_array(obj_type).is_some() {
            parts.push(format!("(local.set ${len_local} {})", scanned_length(&format!("(local.get ${ptr_local})"), obj_type, ctx)));
        }
    } else if let Some(obj_type) = obj_type.as_ref().filter(|t| types::framed_array(t).is_some()) {
        parts.push(format!("(local.set ${ptr_local} {obj})"));
        parts.push(format!("(local.set ${len_local} {})", scanned_length(&format!("(local.get ${ptr_local})"), obj_type, ctx)));
    }
    if !index_first {
        parts.push(set_index);
    }

    let elem_size = byte_size(elem_type).unwrap_or(1.0);
    let bounds_check = format!("(i32.lt_u (local.get ${idx_local}) (local.get ${len_local}))");
    let offset = if elem_size == 1.0 {
        format!("(i32.add (local.get ${ptr_local}) (local.get ${idx_local}))")
    } else {
        format!("(i32.add (local.get ${ptr_local}) (i32.mul (local.get ${idx_local}) (i32.const {})))", js_number(elem_size))
    };
    let load_val = if is_row_index(index_expr, ctx) {
        index_offset(&index_expr.object, &format!("(local.get ${ptr_local})"), &format!("(local.get ${idx_local})"), ctx).offset
    } else {
        load_from_memory(elem_type, &offset, ctx)
    };

    format!("{}\n(if {result_str} {bounds_check} (then {load_val}) (else {fallback_val}))", parts.join("\n"))
}

// codegen.ts:2673
// An `if let` or `elif let` branch: its value tested for having one, and
// its branch run with the name bound to it, else what `otherwise` gives
// (empty for nothing). `result_str` is the result of the whole if, whose
// value each branch leaves on the stack.
/// `otherwise` compiles what the arm's else is, when it is asked for.
pub(crate) fn if_let_arm_to_wat(arm: &IfArm, ctx: &mut CodegenContext, result_str: &str, otherwise: &mut dyn FnMut(&mut CodegenContext) -> String) -> String {
    let pattern = arm.pattern();
    let condition = arm.condition();
    let then_branch = arm.then_branch();
    let has_result = !result_str.is_empty();
    // A variant pattern: the value's tag is tested, as a match arm's is.
    if let Some(pattern) = pattern.filter(|p| matches!(p.kind(), MatchPatternKind::Variant { .. } | MatchPatternKind::Constructor { .. })) {
        let e = enum_of(lookup_expr_type(condition, ctx).as_ref());
        let (setup, regs) = enum_registers(condition, &e, ctx);
        let mut sets = pattern_bindings_to_wat(pattern, &e, &regs, ctx);
        let then_body = with_pattern_bindings(pattern, ctx, &mut |ctx| body_to_wat(then_branch, ctx, has_result, false, None));
        let else_body = otherwise(ctx);
        sets.push(then_body);
        let test = format!("(if {result_str} {} (then {}){})", variant_test(pattern, &regs[0], ctx), sets.join(" "), else_wat(&else_body));
        return if setup.is_empty() { test } else { format!("{setup}\n{test}") };
    }
    let Some(MatchPatternKind::Binding { name: pattern_name, .. }) = pattern.map(|p| p.kind()) else { panic!("Invalid if-let expression") };

    let Some(elem_type) = ctx.types.get(&type_key(condition.span().start, "IfLetBinding")).cloned() else { panic!("Missing element type for if-let") };

    // The binding is seen in the then-branch only.
    let Some(binding_names) = ctx.bindings.get(&arm.id()).cloned() else { panic!("Missing local for if-let binding '{pattern_name}'") };
    let then_body = with_binding(ctx, pattern_name, Some(&binding_names), &mut |ctx| body_to_wat(then_branch, ctx, has_result, false, None));
    let else_body = otherwise(ctx);
    let make_bind = |load_val: &str| -> String {
        if binding_names.len() == 1 {
            return format!("(local.set ${} {load_val})", binding_names[0]);
        }
        let sets = binding_names.iter().rev().map(|n| format!("(local.set ${n})")).collect::<Vec<_>>().join("\n");
        format!("{load_val}\n{sets}")
    };

    // Index expression: bounds check
    if let Expr::Index(index_expr) = condition {
        if !holds_optionals(index_expr, ctx) {
            let uid = scratch_id(arm.span().start);
            let idx_local = format!("__iflet_idx_{uid}");
            let ptr_local = format!("__iflet_ptr_{uid}");
            let len_local = format!("__iflet_len_{uid}");

            let obj_type = lookup_expr_type(&index_expr.object, ctx);

            let mut parts: Vec<String> = Vec::new();
            // The object, then the index (N16), where the two orders can differ
            let index_wat = expr_to_wat(&index_expr.index, ctx);
            let obj = expr_to_wat(&index_expr.object, ctx);
            let index_first = commutes(&obj, &index_wat) || commutes(&index_wat, &obj);
            let set_index = format!("(local.set ${idx_local} {index_wat})");
            if index_first {
                parts.push(set_index.clone());
            }

            // The array a pointer points to, as it is written
            let pointee_array = match obj_type.as_deref() {
                Some(ResolvedType::Pointer(p)) => match &*p.pointee {
                    ResolvedType::Array(a) => Some(a),
                    _ => None,
                },
                _ => None,
            };
            if matches!(obj_type.as_deref(), Some(ResolvedType::Slice(_))) {
                parts.push(format!("{obj}\n(local.set ${len_local})\n(local.set ${ptr_local})"));
            } else if let (Some(array_type), Some(obj_type)) = (pointee_array, &obj_type) {
                parts.push(format!("(local.set ${ptr_local} {obj})"));
                // N, also of a packed *[NxM]T, whose rows are counted the same way
                if let Some(size) = first_size(array_type) {
                    parts.push(format!("(local.set ${len_local} (i32.const {}))", js_number(size)));
                } else if types::framed_array(obj_type).is_some() {
                    parts.push(format!("(local.set ${len_local} {})", scanned_length(&format!("(local.get ${ptr_local})"), obj_type, ctx)));
                } else {
                    parts.push(format!("(local.set ${len_local} (i32.const 0))"));
                }
            } else if let Some(obj_type) = obj_type.as_ref().filter(|t| types::framed_array(t).is_some()) {
                parts.push(format!("(local.set ${ptr_local} {obj})"));
                parts.push(format!("(local.set ${len_local} {})", scanned_length(&format!("(local.get ${ptr_local})"), obj_type, ctx)));
            } else {
                parts.push(format!("(local.set ${ptr_local} {obj})"));
                parts.push(format!("(local.set ${len_local} (i32.const 0))"));
            }
            if !index_first {
                parts.push(set_index);
            }

            let elem_size = byte_size(&elem_type).unwrap_or(1.0);
            let bounds_check = format!("(i32.lt_u (local.get ${idx_local}) (local.get ${len_local}))");
            let offset = if elem_size == 1.0 {
                format!("(i32.add (local.get ${ptr_local}) (local.get ${idx_local}))")
            } else {
                format!("(i32.add (local.get ${ptr_local}) (i32.mul (local.get ${idx_local}) (i32.const {})))", js_number(elem_size))
            };
            let load_val = if is_row_index(index_expr, ctx) {
                index_offset(&index_expr.object, &format!("(local.get ${ptr_local})"), &format!("(local.get ${idx_local})"), ctx).offset
            } else {
                load_from_memory(&elem_type, &offset, ctx)
            };
            let bind_wat = make_bind(&load_val);

            return format!("{}\n(if {result_str} {bounds_check} (then {bind_wat}\n{then_body}){})", parts.join("\n"), else_wat(&else_body));
        }
    }

    // Generic optional expression: null check (ptr != 0)
    let uid = scratch_id(arm.span().start);
    let ptr_local = format!("__iflet_ptr_{uid}");
    let cond_wat = expr_to_wat(condition, ctx);

    if binding_names.len() >= 2 {
        // Slice optional: (ptr, len) — check ptr, bind both
        let len_local = format!("__iflet_len_{uid}");
        let bind_wat = binding_names
            .iter()
            .enumerate()
            .map(|(i, n)| format!("(local.set ${n} (local.get ${}))", if i == 0 { &ptr_local } else { &len_local }))
            .collect::<Vec<_>>()
            .join("\n");
        return format!(
            "{cond_wat}\n(local.set ${len_local})\n(local.set ${ptr_local})\n(if {result_str} (local.get ${ptr_local}) (then {bind_wat}\n{then_body}){})",
            else_wat(&else_body)
        );
    }

    // Optional host reference: an externref, none where it is null
    if matches!(&*unwrap(&elem_type), ResolvedType::Host(_)) {
        let ref_local = format!("__iflet_ref_{uid}");
        let test = format!("(i32.eqz (ref.is_null (local.get ${ref_local})))");
        let bind_ref = format!("(local.set ${} (local.get ${ref_local}))", binding_names[0]);
        return format!("(local.set ${ref_local} {cond_wat})\n(if {result_str} {test} (then {bind_ref}\n{then_body}){})", else_wat(&else_body));
    }

    // Pointer optional: single i32
    let bind_wat = format!("(local.set ${} (local.get ${ptr_local}))", binding_names[0]);
    format!("(local.set ${ptr_local} {cond_wat})\n(if {result_str} (local.get ${ptr_local}) (then {bind_wat}\n{then_body}){})", else_wat(&else_body))
}

// codegen.ts:2799
pub(crate) fn if_let_to_wat(expr: &P<ast::IfExpr>, ctx: &mut CodegenContext) -> String {
    // As a value, each branch leaves its last expression on the stack.
    let ty = lookup_expr_type(&Expr::If(expr.clone()), ctx);
    let result_types = ty.as_ref().map(type_to_wasm).unwrap_or_default();
    let result_str = if !result_types.is_empty() { format!("(result {})", result_types.join(" ")) } else { String::new() };
    let has_result = !result_types.is_empty();
    if_let_arm_to_wat(&IfArm::If(expr.clone()), ctx, &result_str, &mut |ctx| else_to_wat(expr, ctx, has_result, &result_str))
}

// codegen.ts:2807
pub(crate) fn if_expr_to_wat(expr: &P<ast::IfExpr>, ctx: &mut CodegenContext) -> String {
    if expr.pattern.is_some() {
        return if_let_to_wat(expr, ctx);
    }

    let cond = expr_to_wat(&expr.condition, ctx);

    // Get result type
    let ty = lookup_expr_type(&Expr::If(expr.clone()), ctx);
    let result_types = ty.as_ref().map(type_to_wasm).unwrap_or_default();
    let result_str = if !result_types.is_empty() { format!("(result {})", result_types.join(" ")) } else { String::new() };
    let has_result = !result_types.is_empty();

    let then_body = body_to_wat(&expr.then_branch, ctx, has_result, false, None);
    let else_body = else_to_wat(expr, ctx, has_result, &result_str);

    format!("(if {result_str} {cond} (then {then_body}){})", else_wat(&else_body))
}

// codegen.ts:2832
// What an if or if-let does when its first test fails: the elif branches,
// as nested ifs, then the else branch. Empty when it has neither. An
// `elif let` is tested as an `if let` is.
pub(crate) fn else_to_wat(expr: &P<ast::IfExpr>, ctx: &mut CodegenContext, has_result: bool, result_str: &str) -> String {
    let mut current = match &expr.else_ {
        Some(else_) => body_to_wat(else_, ctx, has_result, false, None),
        None => String::new(),
    };
    for elif in expr.elifs.iter().rev() {
        if elif.pattern.is_some() {
            let rest = current;
            current = if_let_arm_to_wat(&IfArm::Elif(elif.clone()), ctx, result_str, &mut |_| rest.clone());
            continue;
        }
        let elif_cond = expr_to_wat(&elif.condition, ctx);
        let elif_then = body_to_wat(&elif.then_branch, ctx, has_result, false, None);
        // No `(else)` for an empty rest (see mod.rs)
        current = format!("(if {result_str} {elif_cond} (then {elif_then}){})", else_wat(&current));
    }
    current
}

// codegen.ts:2851
// A tuple's values, field after field. Its elements are computed in the order
// they are written; where they give the fields in another order (by name, see
// TypeCheckResult.field_order), each value still goes to its field.
pub(crate) fn tuple_to_wat(expr: &P<ast::TupleExpr>, ctx: &mut CodegenContext) -> String {
    // Flatten tuple elements
    let parts: Vec<String> = expr
        .elements
        .iter()
        .map(|elem| {
            // Shorthand `name:` stands for the variable of that name.
            match arg_value(elem) {
                Some(value) => expr_to_wat(&value, ctx),
                None => String::new(),
            }
        })
        .collect();
    if let Some(order) = ctx.field_order.get(&expr.id) {
        return in_field_order(expr, &parts, order, ctx);
    }
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

// codegen.ts:2871
// The values of a tuple's elements, `parts` as written, put in the order of
// the fields: `order` gives the element of each field. An element that is free
// to move is computed at its field's place: nothing that runs before or after
// it can tell (a constant, a local that no other element sets, arithmetic of
// those that cannot trap). The others are computed in the order written: an
// element that comes after its field's place waits there in scratch locals,
// set before an element written after it runs. An order that needs no wait is
// the same instructions as the elements written in the fields' order.
pub(crate) fn in_field_order(expr: &P<ast::TupleExpr>, parts: &[String], order: &[usize], ctx: &mut CodegenContext) -> String {
    let free: Vec<bool> = parts
        .iter()
        .enumerate()
        .map(|(i, wat)| is_droppable(wat) && !reads_global(wat) && !parts.iter().enumerate().any(|(j, other)| j != i && sets_local_of(other, wat)))
        .collect();
    let mut waiting: HashMap<usize, Vec<String>> = HashMap::default();
    let mut computed: HashSet<usize> = HashSet::default();
    let mut out: Vec<String> = Vec::new();
    for &element in order {
        // The elements written before this one that are not free go first, in
        // the order written, each into scratch locals of its own.
        let mut earlier = 0;
        while earlier < element && !free[element] {
            if free[earlier] || computed.contains(&earlier) {
                earlier += 1;
                continue;
            }
            let value = arg_value(&expr.elements[earlier]);
            let ty = value.as_ref().and_then(|value| value_type(value, ctx));
            let Some(ty) = ty else { panic!("Missing type for element {earlier} of the tuple at offset {}", expr.span.start) };
            let locals: Vec<String> = type_to_wasm(&ty).iter().map(|wasm_type| scratch_local(ctx, wasm_type)).collect();
            out.push(set_locals(&locals, &parts[earlier]));
            waiting.insert(earlier, locals);
            computed.insert(earlier);
            earlier += 1;
        }
        out.push(match waiting.get(&element) {
            Some(locals) => locals.iter().map(|local| format!("(local.get {local})")).collect::<Vec<_>>().join(" "),
            None => parts[element].clone(),
        });
        computed.insert(element);
    }
    out.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

// codegen.ts:2898
// Sets `locals`, one for each wasm value of `wat`, to its values.
/// The locals are named with their `$` (as `scratch_local` gives them).
pub(crate) fn set_locals(locals: &[String], wat: &str) -> String {
    if locals.len() == 1 {
        return format!("(local.set {} {wat})", locals[0]);
    }
    if let Some(values) = try_split_multi_value(wat, locals.len()) {
        return locals.iter().zip(&values).map(|(local, value)| format!("(local.set {local} {value})")).collect::<Vec<_>>().join(" ");
    }
    let mut out = vec![wat.to_string()];
    out.extend(sets_reversed(locals));
    out.join(" ")
}

// codegen.ts:2906
// Whether `wat` is one parenthesized expression, not several side by side.
pub(crate) fn is_single_expr(wat: &str) -> bool {
    let bytes = wat.as_bytes();
    let mut depth = 0i64;
    for (i, c) in bytes.iter().enumerate() {
        if *c == b'(' {
            depth += 1;
        } else if *c == b')' {
            depth -= 1;
            if depth == 0 {
                return i == bytes.len() - 1;
            }
        }
    }
    false
}

// codegen.ts:2918
// An i32 widened to i64. The bit count of an i64 (clz, ctz, popcnt) is computed
// in 64 bits and wrapped to its u8 result: widening it again is the count
// itself, so `x >> ctz(x)` on a u64 stays two instructions.
pub(crate) fn extend_to_i64(wat: &str, signed: bool) -> String {
    if let Some(count) = js_re!(r"^\(i32\.wrap_i64 (\(i64\.(?:clz|ctz|popcnt) [\s\S]*\))\)$").captures(wat) {
        if is_single_expr(&count[1]) {
            return count[1].to_string();
        }
    }
    format!("(i64.extend_i32_{} {wat})", if signed { "s" } else { "u" })
}

// codegen.ts:2924
pub(crate) fn emit_conversion(inner: &str, from_type: &Ty, to_type: &Ty) -> String {
    // A pointer to an array into a slice: the length the array has. The
    // address 0 into an optional slice is none: a length of 0 with it.
    if matches!(&*unwrap(to_type), ResolvedType::Slice(_)) {
        if matches!(&*unwrap(from_type), ResolvedType::Primitive(_)) {
            return format!("{inner} (i32.const 0)");
        }
        return match types::array_length(from_type) {
            None => inner.to_string(),
            Some(len) => format!("{inner} (i32.const {})", js_number(len)),
        };
    }
    let from_wasm = type_to_wasm_single(from_type);
    let to_wasm = type_to_wasm_single(to_type);

    // Wide integers (128 bits and up) are several i64 values, least significant
    // first. Their first wasm type is i64, so handle them before the same-type
    // shortcut below.
    let from_wide = wide_int_parts(from_type);
    let to_wide = wide_int_parts(to_type);
    if (from_wide > 0 || to_wide > 0) && !is_float(from_type) && !is_float(to_type) {
        let from_parts = from_wide.max(1);
        let to_parts = to_wide.max(1);
        let mut wat = if from_wasm == "i32" { extend_to_i64(inner, is_signed(from_type)) } else { inner.to_string() };
        if to_parts < from_parts {
            // Narrowing keeps the low parts: drop the high ones off the top of the stack.
            wat = format!("{wat} {}", repeated("(drop)", from_parts - to_parts, " "));
        } else if to_parts > from_parts {
            // Unsigned: zero high parts. Signed: copies of the sign, which a helper
            // computes so the source is evaluated once.
            wat = if is_signed(from_type) {
                wide_call(from_parts, &format!("sext_{to_parts}"), &[&wat])
            } else {
                format!("{wat} {}", repeated("(i64.const 0)", to_parts - from_parts, " "))
            };
        }
        if to_wasm == "i32" && to_parts == 1 {
            wat = truncate_sub_word(&format!("{wat} (i32.wrap_i64)"), to_type);
        }
        return wat;
    }

    if from_wasm == to_wasm {
        let to_u = unwrap(to_type);
        if let ResolvedType::Primitive(p) = &*to_u {
            match p.name {
                PrimitiveName::U8 => return format!("(i32.and {inner} (i32.const 255))"),
                PrimitiveName::I8 => return format!("(i32.shr_s (i32.shl {inner} (i32.const 24)) (i32.const 24))"),
                PrimitiveName::U16 => return format!("(i32.and {inner} (i32.const 65535))"),
                PrimitiveName::I16 => return format!("(i32.shr_s (i32.shl {inner} (i32.const 16)) (i32.const 16))"),
                _ => {}
            }
        }
        return inner.to_string();
    }

    let from_is_float = is_float(from_type);
    let to_is_float = is_float(to_type);
    let from_signed = is_signed(from_type);
    let to_signed = is_signed(to_type);

    // An 8- or 16-bit result is cut to its width, as it is when it comes from
    // an i32: every such value fills its i32 the same way (zero- or
    // sign-extended), which comparisons and widening rely on.
    if from_is_float && !to_is_float {
        return truncate_sub_word(&format!("({to_wasm}.trunc_{from_wasm}_{} {inner})", if to_signed { "s" } else { "u" }), to_type);
    }
    if !from_is_float && to_is_float {
        return format!("({to_wasm}.convert_{from_wasm}_{} {inner})", if from_signed { "s" } else { "u" });
    }
    if from_is_float && to_is_float {
        if from_wasm == "f32" && to_wasm == "f64" {
            return format!("(f64.promote_f32 {inner})");
        }
        if from_wasm == "f64" && to_wasm == "f32" {
            return format!("(f32.demote_f64 {inner})");
        }
    }
    if from_wasm == "i32" && to_wasm == "i64" {
        return extend_to_i64(inner, from_signed);
    }
    if from_wasm == "i64" && to_wasm == "i32" {
        return truncate_sub_word(&format!("(i32.wrap_i64 {inner})"), to_type);
    }

    inner.to_string()
}

// codegen.ts:3001
pub(crate) fn cast_to_wat(expr: &P<ast::CastExpr>, ctx: &mut CodegenContext) -> String {
    let inner = expr_to_wat(&expr.expr, ctx);
    let from_type = lookup_expr_type(&expr.expr, ctx);
    let to_type = lookup_expr_type(&Expr::Cast(expr.clone()), ctx);
    let (Some(from_type), Some(to_type)) = (from_type, to_type) else { return inner };
    // A cast to a host reference is of 0, the null one, or of one already.
    if matches!(&*unwrap(&to_type), ResolvedType::Host(_)) {
        return if matches!(&*unwrap(&from_type), ResolvedType::Host(_)) { inner } else { "(ref.null extern)".to_string() };
    }
    emit_conversion(&inner, &from_type, &to_type)
}

// codegen.ts:3011
pub(crate) fn array_to_wat(expr: &P<ast::ArrayExpr>, ctx: &mut CodegenContext) -> String {
    let id = expr.data_id.get().unwrap_or(expr.span.start);
    if let Some(reference) = ctx.literal_refs.get(&id).cloned() {
        let ty = lookup_expr_type(&Expr::Array(expr.clone()), ctx);
        // Emit runtime stores for mixed arrays (elements that aren't compile-time literals)
        let stores = emit_runtime_slots(&ArrayOrRepeat::Array(expr.clone()), &reference, ctx);
        if let Some(ty) = ty.as_ref().filter(|ty| matches!(&***ty, ResolvedType::Slice(_))) {
            return format!("{stores}{}", literal_slice_to_wat(&reference, ty));
        }
        return format!("{stores}(i32.const {})", js_number(reference.ptr));
    }
    // Value array literal: emit elements directly as stack values
    expr.elements.iter().map(|e| expr_to_wat(e, ctx)).collect::<Vec<_>>().join(" ")
}

// codegen.ts:3027
pub(crate) fn emit_runtime_slots(expr: &ArrayOrRepeat, reference: &DataRef, ctx: &mut CodegenContext) -> String {
    let Some(ty) = lookup_expr_type(&expr.to_expr(), ctx) else { return String::new() };
    // Get the element type to determine stride
    let elem_type = match &*ty {
        ResolvedType::Slice(s) => Some(s.element.clone()),
        ResolvedType::Pointer(p) if matches!(&*p.pointee, ResolvedType::Array(_)) => Some(packed_row(&p.pointee)),
        _ => None,
    };
    let Some(elem_type) = elem_type else { return String::new() };
    let mut parts: Vec<String> = Vec::new();
    runtime_stores(expr, &elem_type, reference.ptr, ctx, &mut parts);
    if !parts.is_empty() {
        parts.join("\n") + "\n"
    } else {
        String::new()
    }
}

// codegen.ts:3042
// What one element of an array literal is: a row of [NxM]T is a [M]T, which
// lies in place.
/// `t` is an array type.
pub(crate) fn packed_row(t: &Ty) -> Ty {
    let ResolvedType::Array(a) = &**t else { panic!("packed_row of a {}", t.kind()) };
    match &a.sizes {
        Some(sizes) if sizes.len() > 1 && sizes.iter().all(|s| s.fixed().is_some()) => types::array(a.element.clone(), Some(sizes[1..].to_vec())),
        _ => a.element.clone(),
    }
}

// codegen.ts:3051
// The stores of the values of a literal that are only known when the program
// runs, each at its place from `base`. A row written out in place (in a
// [NxM]T) has its own, at their places in the row.
/// `base`: an address, a `DataRef`'s `ptr` and what is added to it.
pub(crate) fn runtime_stores(expr: &ArrayOrRepeat, elem_type: &Ty, base: f64, ctx: &mut CodegenContext, parts: &mut Vec<String>) {
    let elem_size = byte_size(elem_type).unwrap_or(0.0);
    if elem_size == 0.0 {
        return;
    }
    let u = unwrap(elem_type);
    let in_place = |elem: &Expr| -> Option<ArrayOrRepeat> {
        let mut inner = ungroup(elem);
        while let Expr::Annotation(annotation) = &inner {
            inner = ungroup(&annotation.expr);
        }
        let row = match &*u {
            ResolvedType::Array(a) => a.sizes.as_ref().is_some_and(|sizes| sizes.iter().all(|s| s.fixed().is_some())),
            _ => false,
        };
        if row {
            ArrayOrRepeat::of(&inner)
        } else {
            None
        }
    };
    // A repeat literal has its value in every slot, computed once per slot as
    // it is for a repeat that is a value. One with nothing to store has no slot
    // to visit, however many it has.
    if let ArrayOrRepeat::Repeat(repeat) = expr {
        if in_place(&repeat.value).is_none() && !is_runtime_expr(&repeat.value, ctx) {
            return;
        }
    }
    let elements: Vec<Expr> = match expr {
        ArrayOrRepeat::Array(array) => array.elements.clone(),
        ArrayOrRepeat::Repeat(repeat) => vec![repeat.value.clone(); repeat_count(repeat, ctx).unwrap_or(0.0) as usize],
    };
    for (i, elem) in elements.iter().enumerate() {
        let at = base + i as f64 * elem_size;
        let row = in_place(elem);
        if let (Some(row), ResolvedType::Array(_)) = (&row, &*u) {
            runtime_stores(row, &packed_row(&u), at, ctx, parts);
        } else if is_runtime_expr(elem, ctx) {
            let value = expr_to_wat(elem, ctx);
            if matches!(&*u, ResolvedType::Slice(_)) {
                match try_split_multi_value(&value, 2) {
                    Some(val_parts) => {
                        parts.push(format!("(i32.store (i32.const {}) {})", js_number(at), val_parts[0]));
                        parts.push(format!("(i32.store (i32.const {}) {})", js_number(at + 4.0), val_parts[1]));
                    }
                    None => parts.push(format!(
                        "(i32.const {})\n{value}\n(local.set $__slot_len)\n(i32.store)\n(i32.store (i32.const {}) (local.get $__slot_len))",
                        js_number(at),
                        js_number(at + 4.0)
                    )),
                }
            } else {
                parts.push(store_to_memory(elem_type, &format!("(i32.const {})", js_number(at)), &value, ctx, Some(elem)));
            }
        }
    }
}

// codegen.ts:3090
pub(crate) fn is_runtime_expr(expr: &Expr, ctx: &mut CodegenContext) -> bool {
    match expr {
        Expr::Literal(_) => return false,
        // A unit variant is its tag, laid out with the literal
        Expr::Ident(ident) if ctx.variants.contains_key(&ident.id) => return false,
        Expr::Array(_) => return false,
        Expr::Repeat(_) => return false,
        Expr::Annotation(annotation) => return is_runtime_expr(&annotation.expr, ctx),
        _ => {}
    }
    // (x) is x
    let inner = ungroup(expr);
    if inner.id() != expr.id() {
        return is_runtime_expr(&inner, ctx);
    }
    // A value the checker worked out (1 + 1, sizeof(u64), a def, the name of
    // data) is laid out with the literal.
    if ctx.constants.contains_key(&expr.id()) {
        return false;
    }
    // A type that is called, Vec(u32)(p, 0, cap), is the struct of its arguments.
    let built = match expr {
        Expr::Call(call) => ctx.calls.get(&call.id),
        _ => None,
    };
    if let Some(LoweredCall::Tuple(tuple)) = built {
        return is_runtime_expr(&Expr::Tuple(tuple.clone()), ctx);
    }
    // A struct written out from literals, as a tuple or a constructor, is data
    // too; one runtime field makes the whole struct runtime. A type's name is
    // the identifier that starts with a capital letter.
    let fields: Option<&[P<ast::Arg>]> = match expr {
        Expr::Tuple(tuple) => Some(&tuple.elements),
        Expr::Call(call) => match &call.callee {
            Expr::Ident(callee) if callee.name.as_bytes().first().is_some_and(|c| c.is_ascii_uppercase()) => Some(&call.args),
            _ => None,
        },
        _ => None,
    };
    if let Some(fields) = fields {
        return fields.iter().any(|field| match &field.value {
            None => true,
            Some(value) => is_runtime_field(value, ctx),
        });
    }
    true
}

// codegen.ts:3119
// Inside a struct an array literal is a field of its own ([N]T, or a slice
// that points at it): runtime when one of its elements is, or the value it
// repeats.
pub(crate) fn is_runtime_field(expr: &Expr, ctx: &mut CodegenContext) -> bool {
    let mut e = ungroup(expr);
    while let Expr::Annotation(annotation) = &e {
        e = ungroup(&annotation.expr);
    }
    match &e {
        Expr::Array(array) => array.elements.iter().any(|x| is_runtime_field(x, ctx)),
        Expr::Repeat(repeat) => is_runtime_field(&repeat.value, ctx),
        _ => is_runtime_expr(&e, ctx),
    }
}

// codegen.ts:3127
pub(crate) fn repeat_to_wat(expr: &P<ast::RepeatExpr>, ctx: &mut CodegenContext) -> String {
    let id = expr.data_id.get().unwrap_or(expr.span.start);
    if let Some(reference) = ctx.literal_refs.get(&id).cloned() {
        let ty = lookup_expr_type(&Expr::Repeat(expr.clone()), ctx);
        // A value only known when the program runs is stored into every slot.
        let stores = emit_runtime_slots(&ArrayOrRepeat::Repeat(expr.clone()), &reference, ctx);
        if let Some(ty) = ty.as_ref().filter(|ty| matches!(&***ty, ResolvedType::Slice(_))) {
            return format!("{stores}{}", literal_slice_to_wat(&reference, ty));
        }
        return format!("{stores}(i32.const {})", js_number(reference.ptr));
    }
    // Value repeat literal: emit element N times
    if let Some(count_val) = repeat_count(expr, ctx) {
        let elem = expr_to_wat(&expr.value, ctx);
        return repeated(&elem, count_val as usize, " ");
    }
    "(i32.const 0)".to_string()
}

// The body of a match arm, as a value or for what it does
fn arm_body_to_wat(arm: &ast::MatchArm, has_result: bool, ctx: &mut CodegenContext) -> String {
    match &arm.body {
        ArmBody::Body(body) => body_to_wat(body, ctx, has_result, false, None),
        ArmBody::Expr(expr) => {
            if has_result {
                expr_to_wat(expr, ctx)
            } else {
                discarded_expr_to_wat(expr, ctx)
            }
        }
    }
}

// codegen.ts:3148
pub(crate) fn match_to_wat(expr: &P<ast::MatchExpr>, ctx: &mut CodegenContext) -> String {
    let enum_type = lookup_expr_type(&expr.subject, ctx);
    if let Some(enum_type) = enum_type.as_ref().filter(|t| matches!(&*unwrap(t), ResolvedType::Enum(_))) {
        return match_enum_to_wat(expr, &enum_of(Some(enum_type)), ctx);
    }
    let mut subject = expr_to_wat(&expr.subject, ctx);
    let subject_type = lookup_expr_type(&expr.subject, ctx);
    let subject_types: Vec<&'static str> = match &subject_type {
        Some(subject_type) => type_to_wasm(subject_type),
        None => vec!["i32"],
    };
    // Each arm's test reads the subject again. Anything but a plain read (a
    // call, arithmetic) is evaluated once, into a scratch local.
    let mut setup = String::new();
    if subject_types.len() != 1 {
        // A slice, a tuple, nothing at all: only `_` takes a subject that isn't
        // one wasm value, so no arm reads it and it needs no local. It is still
        // evaluated, for what it does, unless all it does is read.
        if !js_re!(r"^(?:\((?:local\.get|global\.get|[if](?:32|64)\.const) [^\s()]+\)\s*)*$").is_match(&subject) {
            let mut lines = vec![subject.clone()];
            lines.extend(subject_types.iter().map(|_| "(drop)".to_string()));
            setup = format!("{}\n", lines.join("\n"));
        }
    } else if !js_re!(r"^\((?:local\.get|global\.get|[if](?:32|64)\.const) [^\s()]+\)$").is_match(&subject) {
        let local = format!("$__match_{}", scratch_id(expr.span.start));
        setup = format!("(local.set {local} {subject})\n");
        subject = format!("(local.get {local})");
    }
    // Patterns are compared in the subject's type.
    let wt = subject_types.first().copied().unwrap_or("i32");
    let ty = lookup_expr_type(&Expr::Match(expr.clone()), ctx);
    let result_types = ty.as_ref().map(type_to_wasm).unwrap_or_default();
    let result_str = if !result_types.is_empty() { format!("(result {})", result_types.join(" ")) } else { String::new() };
    let has_result = !result_types.is_empty();

    // One if for each arm, nested (or, for many, flat: test_chain)
    // Could optimize to br_table for consecutive integers
    let mut otherwise = "(unreachable)".to_string();
    let mut tested: Vec<(String, String)> = Vec::new();

    for arm in expr.arms.iter().rev() {
        // Check if this is a wildcard (default) pattern
        let is_wildcard = arm.patterns.iter().any(|p| matches!(p.kind(), MatchPatternKind::Wildcard));

        let body = arm_body_to_wat(arm, has_result, ctx);

        if is_wildcard {
            // The arms after it are never reached.
            otherwise = body;
            tested = Vec::new();
        } else {
            // Generate condition for patterns
            let conditions: Vec<String> = arm
                .patterns
                .iter()
                .map(|p| {
                    if let MatchPatternKind::Literal { value } = p.kind() {
                        let lit_value = match value {
                            LiteralValue::Int { value, .. } => format!("({wt}.const {value})"),
                            LiteralValue::Float { value, f32 } => format!("({wt}.const {})", float_const_text(wt, *value, *f32)),
                            LiteralValue::Bool { value } => format!("(i32.const {})", if *value { 1 } else { 0 }),
                            _ => "(i32.const 0)".to_string(),
                        };
                        return format!("({wt}.eq {subject} {lit_value})");
                    }
                    "(i32.const 0)".to_string()
                })
                .collect();

            // Combine with OR
            let cond = conditions.into_iter().reduce(|acc, c| format!("(i32.or {acc} {c})")).expect("Reduce of empty array with no initial value");

            tested.insert(0, (cond, body));
        }
    }

    let chain = test_chain(&tested, &otherwise, &result_str, &mut |test, then, rest| format!("(if {result_str} {test} (then {then}){})", else_wat(rest)), ctx);
    setup + &chain
}

// codegen.ts:3227
// A value of an enum as registers that can be read more than once (a
// variable's, a global's, a field of one held by value, as they are; anything
// else, a subject in memory among them, evaluated once into scratch locals,
// last register first), and what sets those
/// `e` is an enum type.
pub(crate) fn enum_registers(value: &Expr, e: &Ty, ctx: &mut CodegenContext) -> (String, Vec<String>) {
    let wat = expr_to_wat(value, ctx);
    let wasm = type_to_wasm(e);
    if let Some(parts) = try_split_multi_value(&wat, wasm.len()) {
        if parts.iter().all(|p| js_re!(r"^\((?:local\.get|global\.get) [^\s()]+\)$").is_match(p)) {
            return (String::new(), parts);
        }
    }
    let temps: Vec<String> = wasm.iter().map(|w| scratch_local(ctx, w)).collect();
    let mut lines = vec![wat];
    lines.extend(sets_reversed(&temps));
    (lines.join("\n"), temps.iter().map(|t| format!("(local.get {t})")).collect())
}

// codegen.ts:3237
// The test that a value is the variant a pattern names
pub(crate) fn variant_test(pattern: &ast::MatchPattern, tag: &str, ctx: &mut CodegenContext) -> String {
    let Some(k) = ctx.pattern_variants.get(pattern) else { panic!("a variant pattern the checker did not resolve") };
    format!("(i32.eq {tag} (i32.const {k}))")
}

// codegen.ts:3244
// The sets of the names a variant pattern binds, each from its slots
/// `e` is an enum type.
pub(crate) fn pattern_bindings_to_wat(pattern: &ast::MatchPattern, e: &Ty, regs: &[String], ctx: &mut CodegenContext) -> Vec<String> {
    let MatchPatternKind::Constructor { elements, .. } = pattern.kind() else { return Vec::new() };
    let Some(&k) = ctx.pattern_variants.get(pattern) else { return Vec::new() };
    let ResolvedType::Enum(e) = &**e else { panic!("the bindings of a pattern of a {}", e.kind()) };
    let fields: &[ResolvedField] = e.variants[k].fields.as_deref().unwrap_or(&[]);
    let slots = enum_slots(e);
    // Where each field's values start among the slots
    let mut starts: Vec<usize> = Vec::new();
    let mut at = 0;
    for f in fields {
        starts.push(at);
        at += type_to_wasm(&f.ty).len();
    }
    let mut sets: Vec<String> = Vec::new();
    let mut bind = |j: usize, offset: Offset| {
        let Some(names) = ctx.pattern_locals.get(&offset) else { panic!("Missing locals for the binding at offset {offset}") };
        let from = type_to_wasm(&fields[j].ty);
        for (i, name) in names.iter().enumerate() {
            let slot = starts[j] + i;
            sets.push(format!("(local.set ${name} {})", to_slot(&regs[1 + slot], from[i], slots[slot], SlotWay::Out)));
        }
    };
    let binding_at = |pattern: &ast::MatchPattern| match pattern.kind() {
        MatchPatternKind::Binding { span, .. } => Some(span.start),
        _ => None,
    };
    // The field a part names: TypeScript reads `fields[-1]` of a name no
    // field has, and throws
    let field_index =
        |field: &Str| fields.iter().position(|f| f.name.as_ref() == Some(field)).unwrap_or_else(|| panic!("Cannot read properties of undefined (reading 'type')"));
    for (position, part) in elements.iter().enumerate() {
        match part {
            MatchPatternElement::Positional { pattern } => {
                if let Some(offset) = binding_at(pattern) {
                    bind(position, offset);
                }
            }
            MatchPatternElement::NamedShort { field, span } => bind(field_index(field), span.start),
            MatchPatternElement::Named { field, pattern, .. } => {
                if let Some(offset) = binding_at(pattern) {
                    bind(field_index(field), offset);
                }
            }
        }
    }
    sets
}

// codegen.ts:3280
// Runs `emit` with the names a pattern binds standing for their locals
pub(crate) fn with_pattern_bindings<'a, T>(pattern: &ast::MatchPattern, ctx: &mut CodegenContext<'a>, emit: &mut dyn FnMut(&mut CodegenContext<'a>) -> T) -> T {
    let mut bound: Vec<(Str, Vec<String>)> = Vec::new();
    if let MatchPatternKind::Constructor { elements, .. } = pattern.kind() {
        for part in elements {
            if let Some((name, at)) = part_binding(part) {
                if let Some(names) = ctx.pattern_locals.get(&at) {
                    bound.push((name, names.clone()));
                }
            }
        }
    }
    fn run<'a, T>(i: usize, bound: &[(Str, Vec<String>)], ctx: &mut CodegenContext<'a>, emit: &mut dyn FnMut(&mut CodegenContext<'a>) -> T) -> T {
        if i >= bound.len() {
            return emit(ctx);
        }
        with_binding(ctx, &bound[i].0, Some(&bound[i].1), &mut |ctx| run(i + 1, bound, ctx, &mut *emit))
    }
    run(0, &bound, ctx, emit)
}

// codegen.ts:3302
// A match on an enum (reference 5.4): the subject is evaluated once; the arms
// are nested ifs (flat for many, test_chain), the first outermost, each
// testing the tag for the variants its patterns name (or-ed for several), its
// then setting its bindings from their slots and then running its body. The
// first arm that lists _ is the else of the arm before it, and the arms after
// it are not compiled; with none, the innermost else is (unreachable): a tag
// no variant has traps.
/// `e` is an enum type.
pub(crate) fn match_enum_to_wat(expr: &P<ast::MatchExpr>, e: &Ty, ctx: &mut CodegenContext) -> String {
    let (setup, regs) = enum_registers(&expr.subject, e, ctx);
    let tag = regs[0].clone();
    let ty = lookup_expr_type(&Expr::Match(expr.clone()), ctx);
    let result_types = ty.as_ref().map(type_to_wasm).unwrap_or_default();
    let result_str = if !result_types.is_empty() { format!("(result {})", result_types.join(" ")) } else { String::new() };
    let has_result = !result_types.is_empty();
    let last = expr.arms.iter().position(|arm| arm.patterns.iter().any(|p| matches!(p.kind(), MatchPatternKind::Wildcard)));
    let arms = match last {
        None => &expr.arms[..],
        Some(last) => &expr.arms[..last + 1],
    };
    let mut otherwise = "(unreachable)".to_string();
    let mut tested: Vec<(String, String)> = Vec::new();
    for (i, arm) in arms.iter().enumerate().rev() {
        if Some(i) == last {
            otherwise = arm_body_to_wat(arm, has_result, ctx);
            continue;
        }
        let tests: Vec<String> = arm.patterns.iter().map(|p| variant_test(p, &tag, ctx)).collect();
        let cond = tests.into_iter().reduce(|acc, c| format!("(i32.or {acc} {c})")).expect("Reduce of empty array with no initial value");
        let only = if arm.patterns.len() == 1 { Some(&arm.patterns[0]) } else { None };
        let mut sets = match only {
            Some(only) => pattern_bindings_to_wat(only, e, &regs, ctx),
            None => Vec::new(),
        };
        let body = match only {
            Some(only) => with_pattern_bindings(only, ctx, &mut |ctx| arm_body_to_wat(arm, has_result, ctx)),
            None => arm_body_to_wat(arm, has_result, ctx),
        };
        sets.push(body);
        tested.insert(0, (cond, sets.join(" ")));
    }
    let result = test_chain(
        &tested,
        &otherwise,
        &result_str,
        &mut |test, then, rest| {
            // No `(else)` for an empty rest (see mod.rs)
            if rest.trim().is_empty() {
                format!("(if {result_str} {test}\n(then {then}))")
            } else {
                format!("(if {result_str} {test}\n(then {then})\n(else {rest}))")
            }
        },
        ctx,
    );
    if setup.is_empty() {
        result
    } else {
        format!("{setup}\n{result}")
    }
}

// codegen.ts:3333
pub(crate) fn sizeof_to_wat(expr: &P<ast::SizeofExpr>, ctx: &mut CodegenContext) -> String {
    // Get the resolved type from the checker
    let ty = lookup_expr_type(&Expr::Sizeof(expr.clone()), ctx);
    if let Some(ResolvedType::ComptimeInt(size)) = ty.as_deref() {
        // The checker already computed the size and stored it as comptime_int
        return format!("(i32.const {})", size.value);
    }
    // The operand as the checker resolved it: only the checker knows what a type
    // parameter was bound to.
    let Some(operand) = ctx.types.get(&type_key(expr.span.start, "SizeofType")) else { panic!("Missing type for sizeof operand at offset {}", expr.span.start) };
    format!("(i32.const {})", js_number(byte_size(operand).unwrap_or(0.0)))
}

// === Statement Codegen ===

// codegen.ts:3349
pub fn stmt_to_wat(stmt: &Statement, ctx: &mut CodegenContext) -> String {
    match stmt {
        // A nested function is a function of the module, emitted after the one
        // that declares it (N20).
        Statement::Func(_) | Statement::TypeFunc(_) => String::new(),
        Statement::Let(stmt) => let_to_wat(stmt, ctx),
        Statement::Set(stmt) => set_to_wat(stmt, ctx),
        Statement::Assignment(stmt) => assign_to_wat(stmt, ctx),
        Statement::Return(stmt) => return_to_wat(stmt, ctx),
        Statement::Expression(stmt) => discarded_expr_to_wat(&stmt.expr, ctx),
        Statement::Defer(stmt) => {
            // Emitted where control leaves the block; see deferred_to_wat.
            if let Some(frame) = ctx.defer_frames.last_mut() {
                frame.defers.push(stmt.expr.clone());
            }
            String::new()
        }
        Statement::While(stmt) => while_to_wat(stmt, ctx),
        Statement::Loop(stmt) => loop_to_wat(stmt, ctx),
        Statement::For(stmt) => for_to_wat(stmt, ctx),
        Statement::Break(stmt) => break_to_wat(stmt, ctx),
        Statement::Continue(stmt) => continue_to_wat(stmt, ctx),
        Statement::Assert(stmt) => {
            if ctx.test_mode {
                return format!("(if (i32.eqz {}) (then (call $__assert_fail (i32.const {})) (unreachable)))", expr_to_wat(&stmt.expr, ctx), stmt.span.start);
            }
            format!("(if (i32.eqz {}) (then (unreachable)))", expr_to_wat(&stmt.expr, ctx))
        }
    }
}

// codegen.ts:3391
// Whether an expression leaves at least one value on the stack.
pub(crate) fn expr_has_value(expr: &Expr, ctx: &mut CodegenContext) -> bool {
    match lookup_expr_type(expr, ctx) {
        Some(t) => !t.is_void() && !type_to_wasm(&t).is_empty(),
        None => false,
    }
}

// codegen.ts:3397
// An expression evaluated for its effect, dropping any result.
pub(crate) fn discarded_expr_to_wat(expr: &Expr, ctx: &mut CodegenContext) -> String {
    // A call that assigns captured variables back, as a statement: no block
    if let Some(nested) = nested_call_of(expr, ctx) {
        if !nested.info.writes.is_empty() {
            let wat = nested_call_to_wat(&nested.call, &nested.info, ctx, true);
            let slots: usize = nested.info.returns.iter().map(|t| type_to_wasm(t).len()).sum();
            return if slots > 0 { format!("{wat}\n{}", repeated("(drop)", slots, "\n")) } else { wat };
        }
    }
    let expr_wat = expr_to_wat(expr, ctx);
    if let Some(expr_type) = lookup_expr_type(expr, ctx) {
        if !expr_type.is_void() {
            let slots = type_to_wasm(&expr_type).len();
            if slots > 0 {
                return expr_wat + "\n" + &repeated("(drop)", slots, "\n");
            }
        }
    }
    expr_wat
}

// codegen.ts:3415
// The deferred expressions of the innermost `count` open blocks, newest first.
pub(crate) fn deferred_to_wat(ctx: &mut CodegenContext, count: usize) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut f = ctx.defer_frames.len() as isize - 1;
    while f >= 0 && f >= ctx.defer_frames.len() as isize - count as isize {
        let mut d = ctx.defer_frames[f as usize].defers.len() as isize - 1;
        while d >= 0 {
            let deferred = ctx.defer_frames[f as usize].defers[d as usize].clone();
            out.push(discarded_expr_to_wat(&deferred, ctx));
            d -= 1;
        }
        f -= 1;
    }
    out.join("\n")
}

// codegen.ts:3425
// How many open blocks a break or continue leaves: up to the nearest loop body.
pub(crate) fn frames_to_loop(ctx: &mut CodegenContext) -> usize {
    let frames = &ctx.defer_frames;
    for f in (0..frames.len()).rev() {
        if frames[f].loop_ {
            return frames.len() - f;
        }
    }
    frames.len()
}

// tuplePatternSets, with `registers` given
fn pattern_sets(
    pattern: &P<ast::TuplePattern>,
    tuple_type: &Ty,
    ctx: &mut CodegenContext,
    registers: &mut dyn FnMut(&mut CodegenContext, &str) -> Option<Registers>,
) -> String {
    let ResolvedType::Tuple(tuple) = &**tuple_type else { panic!("a tuple pattern of a {}", tuple_type.kind()) };
    let mut part_for: HashMap<usize, Pattern> = HashMap::default();
    for (position, elem) in pattern.elements.iter().enumerate() {
        match elem.kind() {
            PatternElementKind::Named { field, binding, .. } => {
                if let Some(index) = tuple.fields.iter().position(|f| f.name.as_ref() == Some(field)) {
                    let name = binding.clone().unwrap_or_else(|| field.clone());
                    part_for.insert(index, Pattern::Ident(Rc::new(ast::IdentPattern { id: ast::fresh_id(), span: pattern.span, name })));
                }
            }
            PatternElementKind::Positional { pattern } => {
                part_for.insert(position, pattern.clone());
            }
        }
    }
    let mut sets: Vec<String> = Vec::new();
    for i in (0..tuple.fields.len()).rev() {
        let field_type = &tuple.fields[i].ty;
        let part = part_for.get(&i);
        let inner = unwrap(field_type);
        if let (Some(Pattern::Tuple(part)), ResolvedType::Tuple(_)) = (part, &*inner) {
            sets.push(pattern_sets(part, &inner, ctx, registers));
            continue;
        }
        let slots = type_to_wasm(field_type).len();
        let regs = match part {
            Some(Pattern::Ident(part)) => registers(ctx, &part.name),
            _ => None,
        };
        for k in (0..slots).rev() {
            sets.push(match regs.as_ref().and_then(|regs| regs.names.get(k).filter(|name| !name.is_empty()).map(|name| (regs.global, name))) {
                Some((global, name)) => format!("({}.set ${name})", if global { "global" } else { "local" }),
                None => "(drop)".to_string(),
            });
        }
    }
    sets.join("\n")
}

// codegen.ts:3438
// The local.set / drop sequence that unpacks a tuple value on the stack into a
// tuple pattern's variables. Elements match fields by name (x:, x: y) or by
// position (a, b); a field no element names is dropped. Values come off the
// stack last field first, and a field that flattens to several wasm values
// fills (or drops) that many. An element that is a tuple pattern itself takes
// its field the same way. `registers` says where a variable is held: a `let`
// declares locals, and a `set` writes the locals or globals that are there.
/// `tuple_type` is a tuple type. `registers` says where a variable is held:
/// `None` for TypeScript's default, `(name) => ({ names:
/// ctx.locals.get(name) ?? [name], global: false })`.
pub(crate) fn tuple_pattern_sets(
    pattern: &P<ast::TuplePattern>,
    tuple_type: &Ty,
    ctx: &mut CodegenContext,
    registers: Option<&mut dyn FnMut(&mut CodegenContext, &str) -> Option<Registers>>,
) -> String {
    match registers {
        Some(registers) => pattern_sets(pattern, tuple_type, ctx, registers),
        None => pattern_sets(pattern, tuple_type, ctx, &mut |ctx, name| {
            Some(Registers { names: ctx.locals.get(name).cloned().unwrap_or_else(|| vec![name.to_string()]), global: false })
        }),
    }
}

// codegen.ts:3475
// From a `let` on, the names it declares stand for its variables, and those
// of a `for` in its body, as the checker has them: a `for` of a name in one
// branch and a `let` of it in another are two variables.
/// `stmt`: the `LetStmt` or `ForStmt`.
pub(crate) fn enter_declared(stmt: NodeId, ctx: &mut CodegenContext) {
    if let Some(declared) = ctx.declared.get(&stmt).cloned() {
        for (name, names) in declared {
            ctx.locals.insert(name, names);
        }
    }
}

// codegen.ts:3479
pub(crate) fn let_to_wat(stmt: &P<ast::LetStmt>, ctx: &mut CodegenContext) -> String {
    let Some(stmt_value) = &stmt.value else {
        enter_declared(stmt.id, ctx);
        // An optional host reference given no value is none, on every pass of
        // a loop too: wasm sets a local to null once per call. (A number given
        // no value is uninitialized, 3.3, and gets nothing.)
        let mut sets: Vec<String> = Vec::new();
        if let Some(declared) = ctx.declared.get(&stmt.id) {
            for (_, names) in declared {
                for n in names {
                    if ctx.claimed.get(n).is_some_and(|claimed| claimed.ends_with(" externref")) {
                        sets.push(format!("(local.set ${n} (ref.null extern))"));
                    }
                }
            }
        }
        return sets.join("\n");
    };
    // The value is computed before the variable is there.
    let value_wat = expr_to_wat(stmt_value, ctx);
    enter_declared(stmt.id, ctx);

    match &stmt.pattern {
        Pattern::Ident(pattern) => {
            let name = &pattern.name;
            let value = value_wat;

            // Get type from pattern offset (where checker stores it) - must be concretized
            if ctx.types.get(&type_key(pattern.span.start, "IdentPattern")).is_none() {
                panic!("Missing type for local '{name}' at offset {}", pattern.span.start);
            }
            // The locals collect_locals gave the variable.
            let Some(names) = ctx.locals.get(&**name).cloned() else { panic!("Missing locals for '{name}' at offset {}", pattern.span.start) };
            if names.len() == 1 {
                return format!("(local.set ${} {value})", names[0]);
            }
            // If value is a single expression producing multiple results (e.g. a function call),
            // emit the call then assign from the stack in reverse order
            // Try to split value into components (works for multi-expression values)
            match try_split_multi_value(&value, names.len()) {
                Some(top_level_parts) => names.iter().zip(&top_level_parts).map(|(n, part)| format!("(local.set ${n} {part})")).collect::<Vec<_>>().join("\n"),
                None => {
                    // Single expression producing multiple stack values (e.g. function call)
                    // Assign from stack in reverse order
                    let assigns = names.iter().rev().map(|n| format!("(local.set ${n})")).collect::<Vec<_>>().join("\n");
                    format!("{value}\n{assigns}")
                }
            }
        }
        Pattern::Tuple(pattern) => {
            // Get tuple type to know field order
            let tuple_type = ctx.types.get(&type_key(pattern.span.start, "TuplePattern")).cloned();
            let Some(tuple_type) = tuple_type.filter(|t| matches!(&**t, ResolvedType::Tuple(_))) else {
                panic!("Missing tuple type for pattern at offset {}", pattern.span.start)
            };

            format!("{value_wat}\n{}", tuple_pattern_sets(pattern, &tuple_type, ctx, None))
        }
    }
}

// The registers of the variable `name`, as an identifier written at `span` names it
fn named_registers(name: &str, span: ast::Span, ctx: &mut CodegenContext) -> Option<Registers> {
    registers_of(&Expr::Ident(Rc::new(ast::IdentExpr { id: ast::fresh_id(), span, name: Str::from(name) })), ctx)
}

// codegen.ts:3535
pub(crate) fn set_to_wat(stmt: &P<ast::SetStmt>, ctx: &mut CodegenContext) -> String {
    let value = expr_to_wat(&stmt.value, ctx);
    // set names variables that are there already: locals or globals.
    let span = stmt.pattern.span();

    match &stmt.pattern {
        Pattern::Ident(pattern) => {
            // set x = v is x = v.
            if let Some(regs) = named_registers(&pattern.name, span, ctx) {
                return set_registers(&regs, &value);
            }
            format!("(local.set ${} {value})", pattern.name)
        }
        Pattern::Tuple(pattern) => {
            // Get tuple type from the value expression
            let value_type = lookup_expr_type(&stmt.value, ctx);
            let tuple_type = value_type.as_ref().map(unwrap);
            let Some(tuple_type) = tuple_type.filter(|t| matches!(&**t, ResolvedType::Tuple(_))) else {
                panic!("Missing tuple type for set pattern at offset {}", pattern.span.start)
            };

            format!("{value}\n{}", tuple_pattern_sets(pattern, &tuple_type, ctx, Some(&mut |ctx, name| named_registers(name, span, ctx))))
        }
    }
}

// codegen.ts:3561
pub(crate) fn coerce_wasm_type(wat: &str, from_wt: &str, to_wt: &str, signed: bool) -> String {
    if from_wt == to_wt {
        return wat.to_string();
    }
    if from_wt == "i32" && to_wt == "i64" {
        return extend_to_i64(wat, signed);
    }
    if from_wt == "i64" && to_wt == "i32" {
        return format!("(i32.wrap_i64 {wat})");
    }
    wat.to_string()
}

// The expression an assignment target is, where it is a place: a variable, a
// member or an element
fn place_of(target: &LValue) -> Option<&Expr> {
    match target {
        LValue::Expr(expr @ (Expr::Ident(_) | Expr::Member(_) | Expr::Index(_))) => Some(expr),
        _ => None,
    }
}

// codegen.ts:3568
pub(crate) fn assign_to_wat(stmt: &P<ast::AssignmentStmt>, ctx: &mut CodegenContext) -> String {
    if let LValue::Expr(Expr::Slice(target)) = &stmt.target {
        return range_assign_to_wat(target, &stmt.value, ctx);
    }
    let value = expr_to_wat(&stmt.value, ctx);
    let place = place_of(&stmt.target);
    let place_type = place.and_then(|place| lookup_expr_type(place, ctx));

    // Handle compound assignment operators
    if stmt.op != AssignOp::Assign {
        let mut current = lvalue_to_wat(&stmt.target, ctx);
        // x op= v reads and writes one place, so its address is evaluated once:
        // one with effects (xs[next()] += 1) goes into a scratch local.
        let addr = match place {
            Some(place) => lvalue_address_of(place, ctx),
            None => None,
        };
        // The scratch local the address is kept in, and the address
        let mut through: Option<(String, String)> = None;
        if let (Some(addr), Some(place_type)) = (&addr, &place_type) {
            if !is_repeatable(addr) {
                let tmp = scratch_local(ctx, "i32");
                current = load_from_memory(place_type, &format!("(local.get {tmp})"), ctx);
                through = Some((tmp, addr.clone()));
            }
        }
        // x op= v is x = x op v in x's type: the checker has widened v to it.
        let Some(ty) = place_type else { panic!("Missing type for assignment at offset {}", stmt.target.span().start) };
        let op_text = stmt.op.as_str();
        let op = &op_text[..op_text.len() - 1];
        let rhs = if SHIFT_OPS.contains(&op) { shift_count_to_wat(&value, value_type(&stmt.value, ctx).as_ref(), &ty) } else { value };
        let nv = wide_int_parts(&ty);
        let result = if nv > 1 { wide_call(nv, &wide_binary_op(op, is_signed(&ty), &ty), &[&current, &rhs]) } else { scalar_binary_to_wat(op, &ty, &current, &rhs) };
        return match through {
            Some((tmp, addr)) => format!("(local.set {tmp} {addr})\n{}", store_to_memory(&ty, &format!("(local.get {tmp})"), &result, ctx, None)),
            None => assign_lvalue(&stmt.target, &result, ctx, None),
        };
    }

    assign_lvalue(&stmt.target, &value, ctx, Some(&stmt.value))
}

// codegen.ts:3603
pub(crate) fn lvalue_to_wat(target: &LValue, ctx: &mut CodegenContext) -> String {
    match target {
        LValue::Expr(Expr::Ident(target)) => ident_to_wat(target, ctx),
        LValue::Expr(Expr::Member(target)) => member_to_wat(target, ctx),
        LValue::Expr(Expr::Index(target)) => index_to_wat(target, ctx),
        _ => String::new(),
    }
}

// codegen.ts:3618
// Assigns a value to a place: the registers of a variable or of a member of
// one, or memory.
pub(crate) fn assign_lvalue(target: &LValue, value: &str, ctx: &mut CodegenContext, value_expr: Option<&Expr>) -> String {
    let Some(target) = place_of(target) else { return String::new() };
    if let Some(regs) = registers_of(target, ctx) {
        return set_registers(&regs, value);
    }
    if let Some(addr) = lvalue_address_of(target, ctx) {
        let Some(ty) = lookup_expr_type(target, ctx) else { panic!("Missing type for store at offset {}", target.span().start) };
        return store_to_memory(&ty, &addr, value, ctx, value_expr);
    }
    if let Expr::Ident(target) = target {
        return format!("(local.set ${} {value})", target.name);
    }
    panic!("Cannot assign to this expression at offset {}", target.span().start)
}

// codegen.ts:3634
pub(crate) fn return_to_wat(stmt: &P<ast::ReturnStmt>, ctx: &mut CodegenContext) -> String {
    let named_push = if !ctx.named_return_locals.is_empty() { ctx.named_return_locals.join(" ") + " " } else { String::new() };
    // The value is computed first and stays on the stack while every open block's
    // deferred expressions run (they leave the stack as they found it).
    let deferred = deferred_to_wat(ctx, ctx.defer_frames.len());
    // The variables a nested function writes go back last, read after its
    // deferred expressions have run (N25, N27).
    let run = format!(
        "{}{}",
        if !deferred.is_empty() { format!("{deferred} ") } else { String::new() },
        if !ctx.writes_back.is_empty() { format!("{} ", ctx.writes_back) } else { String::new() }
    );

    if let Some(when) = &stmt.when {
        let cond = expr_to_wat(when, ctx);
        if let Some(value) = &stmt.value {
            let value = expr_to_wat(value, ctx);
            return format!("(if {cond} (then {value} {run}(return)))");
        }
        return format!("(if {cond} (then {named_push}{run}(return)))");
    }

    if let Some(value) = &stmt.value {
        let value = expr_to_wat(value, ctx);
        return format!("{value} {run}(return)");
    }

    format!("{named_push}{run}(return)")
}

// codegen.ts:3662
pub(crate) fn while_to_wat(stmt: &P<ast::WhileStmt>, ctx: &mut CodegenContext) -> String {
    let cond = expr_to_wat(&stmt.condition, ctx);
    let body = body_to_wat(&stmt.body, ctx, false, true, None);

    format!("(block $break\n    (loop $continue\n      (br_if $break (i32.eqz {cond}))\n      {body}\n      (br $continue)\n    )\n  )")
}

// codegen.ts:3675
pub(crate) fn loop_to_wat(stmt: &P<ast::LoopStmt>, ctx: &mut CodegenContext) -> String {
    let body = body_to_wat(&stmt.body, ctx, false, true, None);

    format!("(block $break\n    (loop $continue\n      {body}\n      (br $continue)\n    )\n  )")
}

// Whether one of the properties `name`, `binding`, `field`, `value` and
// `index` of a node is the text `name` (mayChange's test of them). An
// identifier's own name does not count.
fn holds_name(node: &AnyNode, name: &str) -> bool {
    let is = |text: &Str| &**text == name;
    match node {
        AnyNode::IdentExpr(_) => false,
        AnyNode::ImportItem(n) => is(&n.name),
        AnyNode::ExportDecl(n) => is(&n.name),
        AnyNode::EnumVariant(n) => is(&n.name),
        AnyNode::TestDecl(n) => n.name.as_ref().is_some_and(is),
        AnyNode::Arg(n) => n.name.as_ref().is_some_and(is),
        AnyNode::IdentPattern(n) => is(&n.name),
        AnyNode::PrimitiveType(n) => is(&n.name),
        AnyNode::TypeRef(n) => is(&n.name),
        AnyNode::TypeApply(n) => is(&n.name),
        AnyNode::BoundType(n) => is(&n.name),
        AnyNode::ForBinding(n) => is(&n.value) || n.index.as_ref().is_some_and(is),
        AnyNode::MatchPattern(p) => match p.kind() {
            MatchPatternKind::Binding { name, .. } => is(name),
            _ => false,
        },
        AnyNode::MatchPatternElement(e) => match e {
            MatchPatternElement::Named { field, .. } | MatchPatternElement::NamedShort { field, .. } => is(field),
            MatchPatternElement::Positional { .. } => false,
        },
        AnyNode::PatternElement(e) => match e.kind() {
            PatternElementKind::Named { field, binding, .. } => is(field) || binding.as_ref().is_some_and(is),
            PatternElementKind::Positional { .. } => false,
        },
        AnyNode::MemberAccess(MemberAccess::Field { name }) => is(name),
        _ => false,
    }
}

// mayChange over the resolved type a `BoundType` holds, which TypeScript
// walks as any object: whether a type, a field or a variant in it has the
// name. A type met again holds nothing new (TypeScript does not end on a
// type that refers to itself).
fn type_holds_name(t: &Ty, name: &str, seen: &mut HashSet<TyId>) -> bool {
    if !seen.insert(types::ty_id(t)) {
        return false;
    }
    let fields = |fields: &[ResolvedField], seen: &mut HashSet<TyId>| fields.iter().any(|f| f.name.as_deref() == Some(name) || type_holds_name(&f.ty, name, seen));
    match &**t {
        ResolvedType::Primitive(p) => p.name.as_str() == name,
        ResolvedType::Pointer(p) => type_holds_name(&p.pointee, name, seen),
        ResolvedType::Slice(s) => type_holds_name(&s.element, name, seen),
        ResolvedType::Array(a) => type_holds_name(&a.element, name, seen),
        ResolvedType::Tuple(tuple) => fields(&tuple.fields, seen),
        ResolvedType::Func(f) => fields(&f.params, seen) || fields(&f.returns, seen),
        ResolvedType::Void | ResolvedType::ComptimeInt(_) | ResolvedType::ComptimeFloat(_) => false,
        ResolvedType::ComptimeList(l) => l.elements.iter().any(|e| type_holds_name(e, name, seen)),
        ResolvedType::ComptimeArray(a) => type_holds_name(&a.element, name, seen),
        ResolvedType::Named(n) => &*n.name == name || type_holds_name(&n.ty, name, seen),
        ResolvedType::ForwardRef(r) => &*r.name == name || r.target().is_some_and(|target| type_holds_name(&target, name, seen)),
        ResolvedType::Host(h) => &*h.name == name,
        ResolvedType::Enum(e) => {
            e.name.as_deref() == Some(name) || e.variants.iter().any(|v| &*v.name == name || v.fields.as_deref().is_some_and(|payload| fields(payload, seen)))
        }
    }
}

// codegen.ts:3690
// Whether anything in a subtree may give the variable `name` a new value: an
// assignment to it or to a part of it (p.n = 0 changes the p_n local a count
// p.n is read from), or a declaration of that name, which shares the
// variable's wasm local (a let, a loop or if-let binding, a pattern).
pub(crate) fn may_change(node: &AnyNode, name: &str) -> bool {
    if let AnyNode::List(nodes) = node {
        return nodes.iter().any(|n| may_change(n, name));
    }
    if let AnyNode::AssignmentStmt(n) = node {
        if assigned_root(&n.target).as_deref() == Some(name) {
            return true;
        }
    }
    if holds_name(node, name) {
        return true;
    }
    if let AnyNode::BoundType(n) = node {
        if type_holds_name(&n.ty, name, &mut HashSet::default()) {
            return true;
        }
    }
    node.entries().iter().any(|(_, v)| may_change(v, name))
}

// codegen.ts:3702
// The variable whose registers an assignment target is, or is a field of:
// p for p, p.n, p.a.b. A target with an index or a dereference in it is an
// element (in memory, or of an array, which no count is read from).
pub(crate) fn assigned_root(target: &LValue) -> Option<Str> {
    let LValue::Expr(target) = target else { return None };
    let mut t = target;
    loop {
        t = match t {
            Expr::Member(member) if matches!(member.member, MemberAccess::Field { .. }) => &member.object,
            Expr::Group(group) => &group.expr,
            _ => break,
        };
    }
    match t {
        Expr::Ident(ident) => Some(ident.name.clone()),
        _ => None,
    }
}

// codegen.ts:3714
// Whether a loop count read as one register (a local, or a global) is still
// the count where the loop compares with it: nothing in the body may change
// the variable it is read from (a slice's length is part of the slice), and
// for a global, the body calls nothing that could.
pub(crate) fn steady_read(stmt: &P<ast::ForStmt>, wat: &str, ctx: &mut CodegenContext) -> bool {
    let body = AnyNode::from(&stmt.body);
    let mut root = ungroup(&stmt.iterable);
    loop {
        let object = match &root {
            Expr::Member(member) if matches!(member.member, MemberAccess::Field { .. }) => ungroup(&member.object),
            _ => break,
        };
        root = object;
    }
    let Expr::Ident(root) = &root else { return false };
    if may_change(&body, &root.name) || call_writes(&body, &root.name, ctx) {
        return false;
    }
    // for n in n: the loop variable takes the local the count is read from.
    if stmt.binding.value == root.name || stmt.binding.index.as_ref() == Some(&root.name) {
        return false;
    }
    if js_re!(r"^\(local\.get \$[\w-]+\)$").is_match(wat) {
        return true;
    }
    js_re!(r"^\(global\.get \$[\w-]+\)$").is_match(wat) && !makes_call(&body)
}

// codegen.ts:3727
// Whether a call in some code assigns the variable `name` back: a call of a
// nested function, or of an instance, that writes it (N19)
pub(crate) fn call_writes(node: &AnyNode, name: &str, ctx: &mut CodegenContext) -> bool {
    if let AnyNode::List(nodes) = node {
        return nodes.iter().any(|n| call_writes(n, name, ctx));
    }
    if let AnyNode::CallExpr(call) = node {
        if nested_call_of(&Expr::Call(call.clone()), ctx).is_some_and(|nested| nested.info.writes.iter().any(|v| &*v.name == name)) {
            return true;
        }
    }
    node.entries().iter().any(|(k, v)| *k != "type" && call_writes(v, name, ctx))
}

// codegen.ts:3734
pub(crate) fn makes_call(node: &AnyNode) -> bool {
    if let AnyNode::List(nodes) = node {
        return nodes.iter().any(makes_call);
    }
    if matches!(node, AnyNode::CallExpr(_)) {
        return true;
    }
    node.entries().iter().any(|(_, v)| makes_call(v))
}

// codegen.ts:3744
// The two scratch locals of an element loop: the pointer (`$p` in 11.3), and
// the end address of a *[N]T walk (`$end`) or the elements a slice walk has
// left (`$left`).
pub(crate) fn for_locals(stmt: &P<ast::ForStmt>, ctx: &mut CodegenContext) -> (String, String) {
    let uid = scratch_id(stmt.span.start);
    let ty = lookup_expr_type(&stmt.iterable, ctx);
    let slice = ty.is_some_and(|ty| matches!(&*unwrap(&ty), ResolvedType::Slice(_)));
    (format!("__for_ptr_{uid}"), if slice { format!("__for_left_{uid}") } else { format!("__for_end_{uid}") })
}

// codegen.ts:3751
pub(crate) fn for_to_wat(stmt: &P<ast::ForStmt>, ctx: &mut CodegenContext) -> String {
    // The locals collect_locals gave the loop's variables, which its names stand
    // for in the body only: neither in the iterable nor after the loop.
    let binding_value: &str = &stmt.binding.value;
    let binding_index: Option<&str> = stmt.binding.index.as_deref().filter(|index| !index.is_empty());
    let outside: Vec<(&str, Option<Vec<String>>)> =
        [Some(binding_value).filter(|value| !value.is_empty()), binding_index].into_iter().flatten().map(|n| (n, ctx.locals.get(n).cloned())).collect();
    enter_declared(stmt.id, ctx);
    let value_locals = ctx.locals.get(binding_value).cloned().unwrap_or_else(|| vec![binding_value.to_string()]);
    let value_name = value_locals[0].clone();
    let index_name = binding_index.map(|index| ctx.locals.get(index).cloned().unwrap_or_else(|| vec![index.to_string()])[0].clone());

    let body = body_to_wat(&stmt.body, ctx, false, true, None);

    // Check if iterable is a comptime integer (for i in N)
    let iter_type = lookup_expr_type(&stmt.iterable, ctx);
    for (name, names) in outside {
        match names {
            Some(names) => {
                ctx.locals.insert(name.to_string(), names);
            }
            None => {
                ctx.locals.shift_remove(name);
            }
        }
    }
    let iter_wat = expr_to_wat(&stmt.iterable, ctx);

    if let Some(iter_type) = iter_type.as_ref().filter(|t| matches!(&***t, ResolvedType::Primitive(_) | ResolvedType::ComptimeInt(_))) {
        // Count loop: i = 0, then, if there is a pass, a loop tested at its
        // bottom (11.3):
        //   (local.set $i (i32.const 0))
        //   (if $break GUARD (then
        //     (loop $next
        //       (block $continue BODY)
        //       (br_if $next (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) COUNT)))))
        // `continue` leaves the $continue block for the step, `break` leaves the
        // `if`. The guard is the count itself for an unsigned count (for a
        // constant one binaryen folds it away), and (i32.gt_s COUNT (i32.const 0))
        // for a signed one, so a negative count runs no pass. Past the guard the
        // count is above 0, so the step compares i unsigned, as the u32 it is:
        // whatever value the body assigns i, the next pass runs only while i + 1
        // (wrapping) is below the count.
        // The count is evaluated once, before the loop: a constant, or a variable
        // the body doesn't change, is read where it is used, and anything else is
        // kept in a scratch local.
        let constant: Option<f64> = js_re!(r"^\(i32\.const (-?\d+)\)$").captures(&iter_wat).map(|m| m[1].parse::<f64>().unwrap_or(f64::NAN));
        let steady = constant.is_some() || steady_read(stmt, &iter_wat, ctx);
        let local = if steady { None } else { Some(scratch_local(ctx, "i32")) };
        let count = match &local {
            Some(local) => format!("(local.get {local})"),
            None => iter_wat.clone(),
        };
        let signed = matches!(&**iter_type, ResolvedType::Primitive(_)) && is_signed(iter_type) && !constant.is_some_and(|constant| constant >= 0.0);
        let guard = if signed { format!("(i32.gt_s {count} (i32.const 0))") } else { count.clone() };
        let i = format!("${value_name}");
        let set_count = match &local {
            Some(local) => format!("(local.set {local} {iter_wat})\n"),
            None => String::new(),
        };
        return format!(
            "{set_count}(local.set {i} (i32.const 0))\n(if $break {guard} (then\n  (loop $next\n    (block $continue\n      {body}\n    )\n    (br_if $next (i32.lt_u (local.tee {i} (i32.add (local.get {i}) (i32.const 1))) {count}))\n  )\n))"
        );
    }

    // Element loop over a slice or *[N]T: a pointer walks from the first
    // element by the element's size, and each pass loads the element it is at
    // into the binding, so no element needs a bounds check (11.3). The pointer
    // is never compared with an end address that could wrap: a *[N]T walk is
    // tested after each pass for the pointer being at the end address N
    // elements on (`ne`, not `lt_u`), and a slice walk counts the elements it
    // has left. Each runs its number of passes from any start, whatever the
    // body assigns the index, and a walk that leaves memory traps at the first
    // element past it.
    let u = iter_type.as_ref().map(unwrap);
    let elem_type = ctx.types.get(&type_key(stmt.binding.span.start, "ForBinding")).cloned();
    let (Some(u), Some(elem_type)) = (u, elem_type) else { panic!("for loop over an untyped iterable") };
    let stride = match byte_size(&elem_type) {
        Some(stride) if stride != 0.0 && !stride.is_nan() => stride,
        _ => panic!("for loop over elements of unknown size: {}", types::type_to_string(&elem_type)),
    };
    let (ptr, end) = for_locals(stmt, ctx);
    let (ptr, end) = (format!("${ptr}"), format!("${end}"));
    let load = load_from_memory(&elem_type, &format!("(local.get {ptr})"), ctx);
    let bind = if value_locals.len() == 1 {
        format!("(local.set ${} {load})", value_locals[0])
    } else {
        format!("{load}\n{}", value_locals.iter().rev().map(|n| format!("(local.set ${n})")).collect::<Vec<_>>().join("\n"))
    };
    let index = index_name.filter(|name| !name.is_empty()).map(|name| format!("${name}"));
    // The index is set before the iterable is evaluated, which cannot read it.
    let start_index = match &index {
        Some(index) => format!("(local.set {index} (i32.const 0))\n"),
        None => String::new(),
    };
    let step_index = match &index {
        Some(index) => format!("\n    (local.set {index} (i32.add (local.get {index}) (i32.const 1)))"),
        None => String::new(),
    };
    let step = format!("(i32.add (local.get {ptr}) (i32.const {}))", js_number(stride));

    if matches!(&*u, ResolvedType::Slice(_)) {
        // The iterable leaves (ptr, len) on the stack. Tested before each pass:
        //   S (local.set $left) (local.set $p)
        //   (block $break (loop $next
        //     (br_if $break (i32.eqz (local.get $left)))
        //     BIND (block $continue BODY)
        //     (local.set $p (i32.add (local.get $p) (i32.const SIZE)))
        //     (local.set $left (i32.sub (local.get $left) (i32.const 1)))
        //     (br $next)))
        return format!(
            "{start_index}{iter_wat}\n(local.set {end})\n(local.set {ptr})\n(block $break\n  (loop $next\n    (br_if $break (i32.eqz (local.get {end})))\n    {bind}\n    (block $continue\n      {body}\n    )\n    (local.set {ptr} {step})\n    (local.set {end} (i32.sub (local.get {end}) (i32.const 1))){step_index}\n    (br $next)\n  )\n)"
        );
    }

    let pointee = match &*u {
        ResolvedType::Pointer(p) => Some(unwrap(&p.pointee)),
        _ => None,
    };
    let count = match pointee.as_deref() {
        Some(ResolvedType::Array(a)) => first_size(a),
        _ => None,
    };
    let Some(count) = count else { panic!("cannot iterate over {}", types::type_to_string(&u)) };
    // A *[0]T has no element: the index is set and the pointer evaluated, as
    // in any walk, and there is no pass.
    if count == 0.0 {
        return format!("{start_index}(drop {iter_wat})");
    }
    // Any other *[N]T has a pass, so the walk is tested after each one:
    //   (local.set $p P) (local.set $end (i32.add (local.get $p) (i32.const N*SIZE)))
    //   (block $break (loop $next
    //     BIND (block $continue BODY)
    //     (br_if $next (i32.ne (local.tee $p (i32.add (local.get $p) (i32.const SIZE))) (local.get $end)))))
    format!(
        "{start_index}(local.set {ptr} {iter_wat})\n(local.set {end} (i32.add (local.get {ptr}) (i32.const {})))\n(block $break\n  (loop $next\n    {bind}\n    (block $continue\n      {body}\n    ){step_index}\n    (br_if $next (i32.ne (local.tee {ptr} {step}) (local.get {end})))\n  )\n)",
        js_number(count * stride)
    )
}

// codegen.ts:3881
pub(crate) fn break_to_wat(stmt: &P<ast::BreakStmt>, ctx: &mut CodegenContext) -> String {
    let frames = frames_to_loop(ctx);
    let deferred = deferred_to_wat(ctx, frames);
    if let Some(when) = &stmt.when {
        let cond = expr_to_wat(when, ctx);
        return if !deferred.is_empty() { format!("(if {cond} (then {deferred} (br $break)))") } else { format!("(br_if $break {cond})") };
    }
    if !deferred.is_empty() {
        format!("{deferred} (br $break)")
    } else {
        "(br $break)".to_string()
    }
}

// codegen.ts:3890
pub(crate) fn continue_to_wat(stmt: &P<ast::ContinueStmt>, ctx: &mut CodegenContext) -> String {
    let frames = frames_to_loop(ctx);
    let deferred = deferred_to_wat(ctx, frames);
    if let Some(when) = &stmt.when {
        let cond = expr_to_wat(when, ctx);
        return if !deferred.is_empty() { format!("(if {cond} (then {deferred} (br $continue)))") } else { format!("(br_if $continue {cond})") };
    }
    if !deferred.is_empty() {
        format!("{deferred} (br $continue)")
    } else {
        "(br $continue)".to_string()
    }
}

// === Body/Block Codegen ===

// The lines of a body that are not empty, one after the other
fn joined(lines: Vec<String>) -> String {
    lines.into_iter().filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n")
}

// bodyToWat, inside the frame it opens
fn body_in_frame(body: &FuncBody, ctx: &mut CodegenContext, value_context: bool, tail_locals: Option<&[String]>) -> String {
    let block = match body {
        FuncBody::Arrow(arrow) => return expr_to_wat(&arrow.expr, ctx),
        FuncBody::Block(block) => block,
    };
    let stmts = &block.stmts;
    let tail = if tail_locals.is_some_and(|locals| !locals.is_empty()) { stmts.last() } else { None };
    if let (Some(tail_locals), Some(Statement::Expression(tail))) = (tail_locals, tail) {
        if expr_has_value(&tail.expr, ctx) {
            let mut out: Vec<String> = stmts[..stmts.len() - 1].iter().map(|s| stmt_to_wat(s, ctx)).collect();
            out.push(expr_to_wat(&tail.expr, ctx));
            for local in tail_locals.iter().rev() {
                out.push(format!("(local.set ${local})"));
            }
            out.push(deferred_to_wat(ctx, 1));
            return joined(out);
        }
    }
    if !value_context || stmts.is_empty() {
        let mut out: Vec<String> = stmts.iter().map(|s| stmt_to_wat(s, ctx)).collect();
        // A block that ends in an unconditional exit already ran its defers there.
        let exits = match stmts.last() {
            Some(Statement::Return(last)) => last.when.is_none(),
            Some(Statement::Break(last)) => last.when.is_none(),
            Some(Statement::Continue(last)) => last.when.is_none(),
            _ => false,
        };
        if !exits {
            out.push(deferred_to_wat(ctx, 1));
        }
        return joined(out);
    }
    let mut init: Vec<String> = stmts[..stmts.len() - 1].iter().map(|s| stmt_to_wat(s, ctx)).collect();
    let last = &stmts[stmts.len() - 1];
    if let Statement::Expression(last) = last {
        init.push(expr_to_wat(&last.expr, ctx));
    } else {
        init.push(stmt_to_wat(last, ctx));
    }
    init.push(deferred_to_wat(ctx, 1));
    joined(init)
}

// codegen.ts:3904
// tail_locals: for a function body with named results, a trailing expression
// with a value is stored into these locals (before the defers run) instead of
// being dropped.
/// TypeScript's defaults: `value_context = false`, `loop_ = false`, no
/// `tail_locals`.
pub(crate) fn body_to_wat(body: &FuncBody, ctx: &mut CodegenContext, value_context: bool, loop_: bool, tail_locals: Option<&[String]>) -> String {
    // Each block collects its own deferred expressions and runs them, newest
    // first, when control falls off its end (after a value, which stays on the stack).
    // An arrow body has no defers of its own but still marks a loop body, so
    // break and continue inside it stop there.
    ctx.defer_frames.push(DeferFrame { loop_, defers: Vec::new() });
    let wat = body_in_frame(body, ctx, value_context, tail_locals);
    ctx.defer_frames.pop();
    wat
}
