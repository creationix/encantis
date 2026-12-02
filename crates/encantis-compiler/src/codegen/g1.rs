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

use super::*;

// === Expression Codegen ===

// codegen.ts:286
pub fn expr_to_wat(expr: &Expr, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:286 exprToWat")
}

// codegen.ts:305
// Every implicit widening happens here: the checker says which expressions
// meet a wider type (as an operand, an argument, an initializer, a branch).
// Gives what takes an expression's value from its own type to that one.
pub(crate) fn widening_of(expr: &Expr, ctx: &mut CodegenContext) -> Box<dyn Fn(&str) -> String> {
    todo!("codegen.ts:305 wideningOf")
}

// codegen.ts:314
pub(crate) fn expr_value_to_wat(expr: &Expr, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:314 exprValueToWat")
}

// codegen.ts:374
pub(crate) fn literal_to_wat(expr: &P<ast::LiteralExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:374 literalToWat")
}

// codegen.ts:438
// A float constant of a wasm type as WAT writes it.
/// `value` and `f32` are those of a float literal's value or of a float
/// constant (`utils::f32_of`).
pub(crate) fn float_const_text(wt: &str, value: f64, f32: Option<f64>) -> String {
    todo!("codegen.ts:438 floatConstText")
}

// codegen.ts:443
// A literal that lies in the data section, as the slice over all of it.
/// `ty` is a slice.
pub(crate) fn literal_slice_to_wat(reference: &DataRef, ty: &Ty) -> String {
    todo!("codegen.ts:443 literalSliceToWat")
}

// === Enums in registers ===

// codegen.ts:450
// The enum a value of an enum type is
/// Gives the enum type itself (unwrapped): take it apart with `as_enum()`.
pub(crate) fn enum_of(ty: Option<&Ty>) -> Ty {
    todo!("codegen.ts:450 enumOf")
}

// codegen.ts:460
pub(crate) fn to_slot(wat: &str, from: &str, to: &str, way: SlotWay) -> String {
    todo!("codegen.ts:460 toSlot")
}

// codegen.ts:470
// A constant instruction with the conversions applied, or None where `wat`
// is no constant
pub(crate) fn fold_conversion(wat: &str, ops: &[&str]) -> Option<String> {
    todo!("codegen.ts:470 foldConversion")
}

// codegen.ts:526
pub(crate) fn into_slots(wat: &str, from: &[&str], to: &[&str], ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:526 intoSlots")
}

// codegen.ts:542
pub(crate) fn variant_to_wat(expr: &Expr, k: usize, payload: Option<&P<ast::TupleExpr>>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:542 variantToWat")
}

// codegen.ts:570
pub(crate) fn ident_to_wat(expr: &P<ast::IdentExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:570 identToWat")
}

// codegen.ts:629
pub(crate) fn truncate_sub_word(wat: &str, ty: &Ty) -> String {
    todo!("codegen.ts:629 truncateSubWord")
}

// codegen.ts:640
pub(crate) fn wide_int_parts(t: &Ty) -> usize {
    todo!("codegen.ts:640 wideIntParts")
}

// codegen.ts:667
// The wide-integer helper for a binary operator.
/// A `WideBinaryOp`, as `wide_int::wide_call` takes it. An operator with no
/// helper is `refuse`d (see `mod.rs`): give back `"add"`.
pub(crate) fn wide_binary_op(op: &str, signed: bool, ty: &Ty) -> String {
    todo!("codegen.ts:667 wideBinaryOp")
}

// codegen.ts:812
// Where the last instruction of some WAT starts, at its top level, when the
// WAT ends with it; None (-1) when it ends with no instruction of its own.
/// A byte offset in `wat`.
pub(crate) fn last_instruction_at(wat: &str) -> Option<usize> {
    todo!("codegen.ts:812 lastInstructionAt")
}

/// What `flat_tail` gives
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FlatTail {
    pub before: String,
    pub inside: String,
}

// codegen.ts:838
pub(crate) fn flat_tail(otherwise: &str, result_str: &str) -> Option<FlatTail> {
    todo!("codegen.ts:838 flatTail")
}

// codegen.ts:856
/// `tests`: each `[test, then]`. `nested(test, then, rest)` writes one if
/// with the rest of the chain in its else.
pub(crate) fn test_chain(tests: &[(String, String)], otherwise: &str, result_str: &str, nested: &mut dyn FnMut(&str, &str, &str) -> String, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:856 testChain")
}

// codegen.ts:927
pub(crate) fn load_op(ty: &Ty) -> String {
    todo!("codegen.ts:927 loadOp")
}

// codegen.ts:938
pub(crate) fn store_op(ty: &Ty) -> String {
    todo!("codegen.ts:938 storeOp")
}

// codegen.ts:952
pub(crate) fn aggregate_parts(ty: &Ty) -> Option<Vec<types::MemoryPart>> {
    todo!("codegen.ts:952 aggregateParts")
}

// codegen.ts:969
pub(crate) fn load_from_memory(ty: &Ty, ptr: &str, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:969 loadFromMemory")
}

// codegen.ts:1018
pub(crate) fn store_to_memory(ty: &Ty, ptr: &str, value: &str, ctx: &mut CodegenContext, value_expr: Option<&Expr>) -> String {
    todo!("codegen.ts:1018 storeToMemory")
}

// === Enums in memory ===

// codegen.ts:1071
// An address that is used several times: a local's read or a constant as
// it is, anything else evaluated once, into a scratch local at its first use
// (the first one evaluated, where the uses are written in the order they run).
pub(crate) fn address_once(ptr: &str, ctx: &mut CodegenContext) -> Box<dyn FnMut() -> String> {
    todo!("codegen.ts:1071 addressOnce")
}

// codegen.ts:1085
pub(crate) fn load_holding(ty: &Ty, ptr: &str, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:1085 loadHolding")
}

// codegen.ts:1089
pub(crate) fn load_at(ty: &Ty, addr: &mut dyn FnMut() -> String, offset: f64, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:1089 loadAt")
}

// codegen.ts:1114
/// `e` is an enum type.
pub(crate) fn load_enum_at(e: &Ty, addr: &mut dyn FnMut() -> String, offset: f64, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:1114 loadEnumAt")
}

// codegen.ts:1155
pub(crate) fn store_holding(ty: &Ty, ptr: &str, value: &str, value_expr: Option<&Expr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:1155 storeHolding")
}

// codegen.ts:1173
// The registers of a value, each as an expression that can be read more than
// once. Gives what sets them, and them.
pub(crate) fn registers_held(value: &str, wasm: &[&str], ctx: &mut CodegenContext) -> (String, Vec<String>) {
    todo!("codegen.ts:1173 registersHeld")
}

// codegen.ts:1182
// Stores registers `regs` (from `cursor` on) of a value of `type` at
// `base` + `offset`, part by part in field order
/// `cursor`: TypeScript's `cursor.next`.
pub(crate) fn store_regs_at(ty: &Ty, base: &str, offset: f64, regs: &[String], cursor: &mut usize, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:1182 storeRegsAt")
}

// codegen.ts:1234
pub(crate) fn fixed_parts(ty: &Ty, expr: &Expr, offset: f64, ctx: &mut CodegenContext) -> Option<Vec<StoredPart>> {
    todo!("codegen.ts:1234 fixedParts")
}

// codegen.ts:1291
pub(crate) fn store_parts(parts: &[StoredPart], ptr: &str, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:1291 storeParts")
}

// codegen.ts:1340
pub(crate) fn widen_to_wide(wat: &str, from_type: Option<&Ty>, to_parts: usize) -> String {
    todo!("codegen.ts:1340 widenToWide")
}

// codegen.ts:1365
// The wasm instruction for a binary operator on operands of one type, each a
// single wasm value. Saturating operators wrap for now (TODO: saturation).
pub(crate) fn binary_instruction(op: &str, ty: &Ty) -> String {
    todo!("codegen.ts:1365 binaryInstruction")
}

// codegen.ts:1394
pub(crate) fn scalar_binary_to_wat(op: &str, ty: &Ty, left: &str, right: &str) -> String {
    todo!("codegen.ts:1394 scalarBinaryToWat")
}

// codegen.ts:1407
pub(crate) fn shift_count_to_wat(count: &str, count_type: Option<&Ty>, ty: &Ty) -> String {
    todo!("codegen.ts:1407 shiftCountToWat")
}

// codegen.ts:1417
pub(crate) fn binary_to_wat(expr: &P<ast::BinaryExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:1417 binaryToWat")
}

// codegen.ts:1469
pub(crate) fn unary_to_wat(expr: &P<ast::UnaryExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:1469 unaryToWat")
}

// codegen.ts:1541
// The type a numeric builtin computes in, as the checker settled it from all
// of the operands.
pub(crate) fn builtin_operand_type(expr: &P<ast::CallExpr>, ctx: &mut CodegenContext) -> Ty {
    todo!("codegen.ts:1541 builtinOperandType")
}

// codegen.ts:1549
// The scratch local a builtin keeps operand `index` in when it needs the
// value twice.
pub(crate) fn builtin_scratch_local(name: &str, index: usize, expr: &P<ast::CallExpr>) -> String {
    todo!("codegen.ts:1549 builtinScratchLocal")
}

// codegen.ts:1560
// An operand's code for its first use and for its second, each in the type
// `widen` gives it.
pub(crate) fn use_twice(wat: &str, widen: &dyn Fn(&str) -> String, scratch: &str, between: &str) -> (String, String) {
    todo!("codegen.ts:1560 useTwice")
}

// codegen.ts:1575
// Handle builtin functions
// Returns None if not a builtin
pub(crate) fn builtin_to_wat(name: &str, expr: &P<ast::CallExpr>, ctx: &mut CodegenContext) -> Option<String> {
    todo!("codegen.ts:1575 builtinToWat")
}

// codegen.ts:1693
pub(crate) fn call_to_wat(expr: &P<ast::CallExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:1693 callToWat")
}

// codegen.ts:1778
// The registers a captured variable has in the function being emitted: the
// capture parameters it takes for it, or its own locals there (N21).
pub(crate) fn capture_regs_of(v: &Var, ctx: &mut CodegenContext) -> Vec<String> {
    todo!("codegen.ts:1778 captureRegsOf")
}

// codegen.ts:1789
pub(crate) fn nested_call_to_wat(expr: &P<ast::CallExpr>, info: &NestedCall, ctx: &mut CodegenContext, statement: bool) -> String {
    todo!("codegen.ts:1789 nestedCallToWat")
}

// codegen.ts:1808
// The call an expression is, where that is a call that passes captured
// variables, through what the checker compiles it as
pub(crate) fn nested_call_of(expr: &Expr, ctx: &mut CodegenContext) -> Option<NestedCallOf> {
    todo!("codegen.ts:1808 nestedCallOf")
}

// === Places ===

// codegen.ts:1826
// Parentheses around one expression parse as a group or a one-element tuple.
pub(crate) fn ungroup(expr: &Expr) -> Expr {
    todo!("codegen.ts:1826 ungroup")
}

// codegen.ts:1841
pub(crate) fn member_of(expr: &Expr, ctx: &mut CodegenContext) -> Option<MemberOf> {
    todo!("codegen.ts:1841 memberOf")
}

// codegen.ts:1876
// How the wasm values of a multi-value type are told apart in names: a
// variable s of type []u8 is s_ptr and s_len.
pub(crate) fn flat_suffixes(ty: &Ty) -> Vec<String> {
    todo!("codegen.ts:1876 flatSuffixes")
}

// codegen.ts:1886
/// `wat_name`: `None` for TypeScript's default, `ctx.nameMap.get(name) ?? name`.
pub(crate) fn global_names(name: &str, ty: &Ty, ctx: &mut CodegenContext, wat_name: Option<&str>) -> Vec<String> {
    todo!("codegen.ts:1886 globalNames")
}

// codegen.ts:1901
/// `symbols`, `name_map` and `into` are the tables as they are borrowed by
/// the caller (`check.symbols.borrow()`, `globals.borrow_mut()`).
pub(crate) fn claim_globals(module: &ast::Module, symbols: &IndexMap<Str, Sym>, name_map: &IndexMap<String, String>, into: &mut IndexMap<String, Vec<String>>) {
    todo!("codegen.ts:1901 claimGlobals")
}

// codegen.ts:1921
// The names of the wasm globals of a global `name` of this type, none of
// them one that `claimed` holds, which then holds them too.
pub(crate) fn claim_global_names(name: &str, ty: &Ty, claimed: &mut HashSet<String>) -> Vec<String> {
    todo!("codegen.ts:1921 claimGlobalNames")
}

// codegen.ts:1939
pub(crate) fn registers_of(expr: &Expr, ctx: &mut CodegenContext) -> Option<Registers> {
    todo!("codegen.ts:1939 registersOf")
}

// codegen.ts:1957
pub(crate) fn registers_to_wat(regs: &Registers) -> String {
    todo!("codegen.ts:1957 registersToWat")
}

// codegen.ts:1966
pub(crate) fn set_registers(regs: &Registers, value: &str) -> String {
    todo!("codegen.ts:1966 setRegisters")
}

// codegen.ts:1981
pub(crate) fn slice_pointer(slice: &str) -> String {
    todo!("codegen.ts:1981 slicePointer")
}

// codegen.ts:1988
pub(crate) fn is_row_index(expr: &P<ast::IndexExpr>, ctx: &mut CodegenContext) -> bool {
    todo!("codegen.ts:1988 isRowIndex")
}

// codegen.ts:1996
pub(crate) fn element_address(expr: &P<ast::IndexExpr>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:1996 elementAddress")
}

// codegen.ts:2014
pub(crate) fn memory_place(expr: &Expr, ctx: &mut CodegenContext) -> Option<MemoryPlace> {
    todo!("codegen.ts:2014 memoryPlace")
}

// codegen.ts:2048
pub(crate) fn lvalue_address_of(expr: &Expr, ctx: &mut CodegenContext) -> Option<String> {
    todo!("codegen.ts:2048 lvalueAddressOf")
}

// codegen.ts:2059
// Keeps `count` of the values an expression leaves on the stack, from `start`.
pub(crate) fn select_values(wat: &str, types: &[&str], start: usize, count: usize, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:2059 selectValues")
}

// codegen.ts:2078
pub(crate) fn member_of_stack_value(expr: &Expr, ctx: &mut CodegenContext) -> Option<String> {
    todo!("codegen.ts:2078 memberOfStackValue")
}
