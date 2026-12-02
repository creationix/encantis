//! codegen.ts 2095–3946: members, indexes, ranges, `??`, `if` and `if let`,
//! tuples, conversions, array literals, `match`, statements, loops, bodies.
//! See `mod.rs` for the rules.

#![allow(dead_code, unused_variables, unused_imports)]

use super::*;

// codegen.ts:2095
pub(crate) fn member_to_wat(expr: &P<ast::MemberExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:2095 memberToWat")
}

// codegen.ts:2236
pub(crate) fn index_offset(object: &Expr, base: &str, index: &str, ctx: &mut CodegenContext) -> IndexOffset {
    todo!("codegen.ts:2236 indexOffset")
}

// codegen.ts:2266
pub(crate) fn index_to_wat(expr: &P<ast::IndexExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:2266 indexToWat")
}

// codegen.ts:2290
pub(crate) fn checked_index_to_wat(expr: &P<ast::IndexExpr>, ty: &Ty, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:2290 checkedIndexToWat")
}

// codegen.ts:2335
/// `a range on a many-pointer needs an end` (2377) is `refuse`d.
pub(crate) fn slice_to_wat(expr: &P<ast::SliceExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:2335 sliceToWat")
}

// codegen.ts:2397
pub(crate) fn range_assign_to_wat(target: &P<ast::SliceExpr>, value: &Expr, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:2397 rangeAssignToWat")
}

// codegen.ts:2497
/// `&items[i] on a slice expression: ...` (2506) is `refuse`d.
pub(crate) fn address_of_index_to_wat(expr: &P<ast::UnaryExpr>, target: &P<ast::IndexExpr>, ctx: &mut CodegenContext) -> Option<String> {
    todo!("codegen.ts:2497 addressOfIndexToWat")
}

// codegen.ts:2544
pub(crate) fn scanned_length(ptr: &str, obj_type: &Ty, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:2544 scannedLength")
}

// codegen.ts:2560
/// A JavaScript number: `Number(value)` of the constant.
pub(crate) fn eval_comptime_index(expr: &Expr, ctx: &mut CodegenContext) -> Option<f64> {
    todo!("codegen.ts:2560 evalComptimeIndex")
}

// codegen.ts:2571
// How many times a repeat literal repeats its value.
pub(crate) fn repeat_count(expr: &P<ast::RepeatExpr>, ctx: &mut CodegenContext) -> Option<f64> {
    todo!("codegen.ts:2571 repeatCount")
}

// codegen.ts:2580
pub(crate) fn holds_optionals(expr: &P<ast::IndexExpr>, ctx: &mut CodegenContext) -> bool {
    todo!("codegen.ts:2580 holdsOptionals")
}

// codegen.ts:2588
pub(crate) fn coalesce_to_wat(expr: &P<ast::CoalesceExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:2588 coalesceToWat")
}

// codegen.ts:2625
pub(crate) fn coalesce_index_to_wat(index_expr: &P<ast::IndexExpr>, elem_type: &Ty, fallback_val: &str, result_str: &str, uid: Offset, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:2625 coalesceIndexToWat")
}

// codegen.ts:2673
/// `otherwise` compiles what the arm's else is, when it is asked for.
pub(crate) fn if_let_arm_to_wat(arm: &IfArm, ctx: &mut CodegenContext, result_str: &str, otherwise: &mut dyn FnMut(&mut CodegenContext) -> String) -> String {
    todo!("codegen.ts:2673 ifLetArmToWat")
}

// codegen.ts:2799
pub(crate) fn if_let_to_wat(expr: &P<ast::IfExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:2799 ifLetToWat")
}

// codegen.ts:2807
pub(crate) fn if_expr_to_wat(expr: &P<ast::IfExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:2807 ifExprToWat")
}

// codegen.ts:2832
// What an if or if-let does when its first test fails: the elif branches,
// as nested ifs, then the else branch. Empty when it has neither.
pub(crate) fn else_to_wat(expr: &P<ast::IfExpr>, ctx: &mut CodegenContext, has_result: bool, result_str: &str) -> String {
    todo!("codegen.ts:2832 elseToWat")
}

// codegen.ts:2851
pub(crate) fn tuple_to_wat(expr: &P<ast::TupleExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:2851 tupleToWat")
}

// codegen.ts:2871
pub(crate) fn in_field_order(expr: &P<ast::TupleExpr>, parts: &[String], order: &[usize], ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:2871 inFieldOrder")
}

// codegen.ts:2898
// Sets `locals`, one for each wasm value of `wat`, to its values.
/// The locals are named with their `$` (as `scratch_local` gives them).
pub(crate) fn set_locals(locals: &[String], wat: &str) -> String {
    todo!("codegen.ts:2898 setLocals")
}

// codegen.ts:2906
// Whether `wat` is one parenthesized expression, not several side by side.
pub(crate) fn is_single_expr(wat: &str) -> bool {
    todo!("codegen.ts:2906 isSingleExpr")
}

// codegen.ts:2918
pub(crate) fn extend_to_i64(wat: &str, signed: bool) -> String {
    todo!("codegen.ts:2918 extendToI64")
}

// codegen.ts:2924
pub(crate) fn emit_conversion(inner: &str, from_type: &Ty, to_type: &Ty) -> String {
    todo!("codegen.ts:2924 emitConversion")
}

// codegen.ts:3001
pub(crate) fn cast_to_wat(expr: &P<ast::CastExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3001 castToWat")
}

// codegen.ts:3011
pub(crate) fn array_to_wat(expr: &P<ast::ArrayExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3011 arrayToWat")
}

// codegen.ts:3027
pub(crate) fn emit_runtime_slots(expr: &ArrayOrRepeat, reference: &DataRef, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3027 emitRuntimeSlots")
}

// codegen.ts:3042
// What one element of an array literal is: a row of [NxM]T is a [M]T, which
// lies in place.
/// `t` is an array type.
pub(crate) fn packed_row(t: &Ty) -> Ty {
    todo!("codegen.ts:3042 packedRow")
}

// codegen.ts:3051
/// `base`: an address, a `DataRef`'s `ptr` and what is added to it.
pub(crate) fn runtime_stores(expr: &ArrayOrRepeat, elem_type: &Ty, base: f64, ctx: &mut CodegenContext, parts: &mut Vec<String>) {
    todo!("codegen.ts:3051 runtimeStores")
}

// codegen.ts:3090
pub(crate) fn is_runtime_expr(expr: &Expr, ctx: &mut CodegenContext) -> bool {
    todo!("codegen.ts:3090 isRuntimeExpr")
}

// codegen.ts:3119
pub(crate) fn is_runtime_field(expr: &Expr, ctx: &mut CodegenContext) -> bool {
    todo!("codegen.ts:3119 isRuntimeField")
}

// codegen.ts:3127
pub(crate) fn repeat_to_wat(expr: &P<ast::RepeatExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3127 repeatToWat")
}

// codegen.ts:3148
pub(crate) fn match_to_wat(expr: &P<ast::MatchExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3148 matchToWat")
}

// codegen.ts:3227
// The registers of an enum value: what sets them, and them.
/// `e` is an enum type.
pub(crate) fn enum_registers(value: &Expr, e: &Ty, ctx: &mut CodegenContext) -> (String, Vec<String>) {
    todo!("codegen.ts:3227 enumRegisters")
}

// codegen.ts:3237
// The test that a value is the variant a pattern names
pub(crate) fn variant_test(pattern: &ast::MatchPattern, tag: &str, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3237 variantTest")
}

// codegen.ts:3244
// The sets of the names a variant pattern binds, each from its slots
/// `e` is an enum type.
pub(crate) fn pattern_bindings_to_wat(pattern: &ast::MatchPattern, e: &Ty, regs: &[String], ctx: &mut CodegenContext) -> Vec<String> {
    todo!("codegen.ts:3244 patternBindingsToWat")
}

// codegen.ts:3280
// Runs `emit` with the names a pattern binds standing for their locals
pub(crate) fn with_pattern_bindings<'a, T>(pattern: &ast::MatchPattern, ctx: &mut CodegenContext<'a>, emit: &mut dyn FnMut(&mut CodegenContext<'a>) -> T) -> T {
    todo!("codegen.ts:3280 withPatternBindings")
}

// codegen.ts:3302
/// `e` is an enum type.
pub(crate) fn match_enum_to_wat(expr: &P<ast::MatchExpr>, e: &Ty, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3302 matchEnumToWat")
}

// codegen.ts:3333
pub(crate) fn sizeof_to_wat(expr: &P<ast::SizeofExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3333 sizeofToWat")
}

// === Statement Codegen ===

// codegen.ts:3349
pub fn stmt_to_wat(stmt: &Statement, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3349 stmtToWat")
}

// codegen.ts:3391
pub(crate) fn expr_has_value(expr: &Expr, ctx: &mut CodegenContext) -> bool {
    todo!("codegen.ts:3391 exprHasValue")
}

// codegen.ts:3397
// An expression evaluated for its effect, dropping any result.
pub(crate) fn discarded_expr_to_wat(expr: &Expr, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3397 discardedExprToWat")
}

// codegen.ts:3415
// The deferred expressions of the innermost `count` open blocks, newest first.
pub(crate) fn deferred_to_wat(ctx: &mut CodegenContext, count: usize) -> String {
    todo!("codegen.ts:3415 deferredToWat")
}

// codegen.ts:3425
// How many open blocks a break or continue leaves: up to the nearest loop body.
pub(crate) fn frames_to_loop(ctx: &mut CodegenContext) -> usize {
    todo!("codegen.ts:3425 framesToLoop")
}

// codegen.ts:3438
/// `tuple_type` is a tuple type. `registers` says where a variable is held:
/// `None` for TypeScript's default, `(name) => ({ names:
/// ctx.locals.get(name) ?? [name], global: false })`.
pub(crate) fn tuple_pattern_sets(
    pattern: &P<ast::TuplePattern>,
    tuple_type: &Ty,
    ctx: &mut CodegenContext,
    registers: Option<&mut dyn FnMut(&mut CodegenContext, &str) -> Option<Registers>>,
) -> String {
    todo!("codegen.ts:3438 tuplePatternSets")
}

// codegen.ts:3475
// From a `let` on, the names it declares stand for its variables, and those
// of a `for` in its body, as the checker has them.
/// `stmt`: the `LetStmt` or `ForStmt`.
pub(crate) fn enter_declared(stmt: NodeId, ctx: &mut CodegenContext) {
    todo!("codegen.ts:3475 enterDeclared")
}

// codegen.ts:3479
pub(crate) fn let_to_wat(stmt: &P<ast::LetStmt>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3479 letToWat")
}

// codegen.ts:3535
pub(crate) fn set_to_wat(stmt: &P<ast::SetStmt>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3535 setToWat")
}

// codegen.ts:3561
pub(crate) fn coerce_wasm_type(wat: &str, from_wt: &str, to_wt: &str, signed: bool) -> String {
    todo!("codegen.ts:3561 coerceWasmType")
}

// codegen.ts:3568
pub(crate) fn assign_to_wat(stmt: &P<ast::AssignmentStmt>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3568 assignToWat")
}

// codegen.ts:3603
pub(crate) fn lvalue_to_wat(target: &LValue, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3603 lvalueToWat")
}

// codegen.ts:3618
// Assigns a value to a place: the registers of a variable or of a member of
// one, or memory.
pub(crate) fn assign_lvalue(target: &LValue, value: &str, ctx: &mut CodegenContext, value_expr: Option<&Expr>) -> String {
    todo!("codegen.ts:3618 assignLvalue")
}

// codegen.ts:3634
pub(crate) fn return_to_wat(stmt: &P<ast::ReturnStmt>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3634 returnToWat")
}

// codegen.ts:3662
pub(crate) fn while_to_wat(stmt: &P<ast::WhileStmt>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3662 whileToWat")
}

// codegen.ts:3675
pub(crate) fn loop_to_wat(stmt: &P<ast::LoopStmt>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3675 loopToWat")
}

// codegen.ts:3690
// Whether anything in a subtree may give the variable `name` a new value.
pub(crate) fn may_change(node: &AnyNode, name: &str) -> bool {
    todo!("codegen.ts:3690 mayChange")
}

// codegen.ts:3702
// The variable whose registers an assignment target is, or is a field of.
pub(crate) fn assigned_root(target: &LValue) -> Option<Str> {
    todo!("codegen.ts:3702 assignedRoot")
}

// codegen.ts:3714
pub(crate) fn steady_read(stmt: &P<ast::ForStmt>, wat: &str, ctx: &mut CodegenContext) -> bool {
    todo!("codegen.ts:3714 steadyRead")
}

// codegen.ts:3727
// Whether a call in some code assigns the variable `name` back: a call of a
// nested function, or of an instance, that writes it (N19)
pub(crate) fn call_writes(node: &AnyNode, name: &str, ctx: &mut CodegenContext) -> bool {
    todo!("codegen.ts:3727 callWrites")
}

// codegen.ts:3734
pub(crate) fn makes_call(node: &AnyNode) -> bool {
    todo!("codegen.ts:3734 makesCall")
}

// codegen.ts:3744
// The two scratch locals of an element loop: the pointer, and the end
// address of a *[N]T walk or the elements a slice walk has left.
pub(crate) fn for_locals(stmt: &P<ast::ForStmt>, ctx: &mut CodegenContext) -> (String, String) {
    todo!("codegen.ts:3744 forLocals")
}

// codegen.ts:3751
pub(crate) fn for_to_wat(stmt: &P<ast::ForStmt>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3751 forToWat")
}

// codegen.ts:3881
pub(crate) fn break_to_wat(stmt: &P<ast::BreakStmt>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3881 breakToWat")
}

// codegen.ts:3890
pub(crate) fn continue_to_wat(stmt: &P<ast::ContinueStmt>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:3890 continueToWat")
}

// codegen.ts:3904
// tail_locals: for a function body with named results, a trailing expression
// with a value is stored into these locals (before the defers run) instead of
// being dropped.
/// TypeScript's defaults: `value_context = false`, `loop_ = false`, no
/// `tail_locals`.
pub(crate) fn body_to_wat(body: &FuncBody, ctx: &mut CodegenContext, value_context: bool, loop_: bool, tail_locals: Option<&[String]>) -> String {
    todo!("codegen.ts:3904 bodyToWat")
}
