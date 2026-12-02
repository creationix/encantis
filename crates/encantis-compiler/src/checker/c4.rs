//! checker.ts lines 7990–10389: `builtin_operand_type` … `in_arm`. See `checker/mod.rs` for the rules.

#![allow(dead_code, unused_variables, unused_imports, clippy::too_many_arguments)]

use std::rc::Rc;

use indexmap::{IndexMap, IndexSet};
use num_bigint::BigInt;

use super::free::*;
use super::*;
use crate::ast::*;
use crate::ast_any::{AnyNode, ExprOrType};
use crate::types::*;

impl CheckContext {
    // checker.ts:7990
    pub(crate) fn builtin_operand_type(&mut self, expr: &P<CallExpr>, name: &str, args: &[Expr], kind: OperandKind, fixed: Option<&Ty>) -> Ty {
        todo!("checker.ts:7990 builtinOperandType")
    }

    // checker.ts:8063
    pub(crate) fn infer_binary(&mut self, expr: &P<BinaryExpr>) -> Ty {
        todo!("checker.ts:8063 inferBinary")
    }

    // checker.ts:8237
    pub(crate) fn operator_range(&mut self, op: &str, base: &Ty, constant: &Expr, constant_on_right: bool) -> Ty {
        todo!("checker.ts:8237 operatorRange")
    }

    // checker.ts:8266
    pub(crate) fn constant_result(&mut self, expr: &P<BinaryExpr>, left: &Ty, right: &Ty) -> Ty {
        todo!("checker.ts:8266 constantResult")
    }

    // checker.ts:8288
    pub(crate) fn check_address_operands(&mut self, expr: &P<BinaryExpr>, left_type: &Ty, right_type: &Ty) {
        todo!("checker.ts:8288 checkAddressOperands")
    }

    // checker.ts:8359
    pub(crate) fn function_named(&mut self, expr: &Expr) -> Option<String> {
        todo!("checker.ts:8359 functionNamed")
    }

    // checker.ts:8374
    pub(crate) fn written_zero(&mut self, expr: &Expr) -> bool {
        todo!("checker.ts:8374 writtenZero")
    }

    // checker.ts:8391
    pub(crate) fn branch_zero(&mut self, body: &ArmBody) -> bool {
        todo!("checker.ts:8391 branchZero")
    }

    // checker.ts:8398
    pub(crate) fn cast_problem_of(&mut self, operand: &Expr, from: &Ty, to: &Ty) -> Option<String> {
        todo!("checker.ts:8398 castProblemOf")
    }

    // checker.ts:8437
    pub(crate) fn check_condition(&mut self, expr: &Expr) {
        todo!("checker.ts:8437 checkCondition")
    }

    // checker.ts:8443
    pub(crate) fn require_bool(&mut self, expr: &Expr, ty: &Ty, what: &str) {
        todo!("checker.ts:8443 requireBool")
    }

    // checker.ts:8453
    pub(crate) fn coerce(&mut self, expr: &Expr, actual: &Ty, expected: &Ty, prefix: &str) {
        todo!("checker.ts:8453 coerce")
    }

    // checker.ts:8550
    pub(crate) fn type_default(&mut self, expr: &Expr, ty: &Ty, actual: &Ty) {
        todo!("checker.ts:8550 typeDefault")
    }

    // checker.ts:8588
    pub(crate) fn type_constant(&mut self, expr: &Expr, ty: &Ty, actual: &Ty, check_literals: bool) {
        todo!("checker.ts:8588 typeConstant")
    }

    // checker.ts:8676
    pub(crate) fn least_branch(&mut self, expr: &Expr) -> Option<BigInt> {
        todo!("checker.ts:8676 leastBranch")
    }

    // checker.ts:8696
    pub(crate) fn infer_unary(&mut self, expr: &P<UnaryExpr>) -> Ty {
        todo!("checker.ts:8696 inferUnary")
    }

    // checker.ts:8847
    pub(crate) fn packed_row(&mut self, expr: &Expr) -> bool {
        todo!("checker.ts:8847 packedRow")
    }

    // checker.ts:8858
    pub(crate) fn already_pointer(&mut self, operand: &Expr, ty: &Ty) -> String {
        todo!("checker.ts:8858 alreadyPointer")
    }

    // checker.ts:8869
    pub(crate) fn cast_precedence(&mut self, operand: &Expr) -> String {
        todo!("checker.ts:8869 castPrecedence")
    }

    // checker.ts:8880
    pub(crate) fn has_address(&mut self, expr: &Expr) -> bool {
        todo!("checker.ts:8880 hasAddress")
    }

    // checker.ts:8895
    pub(crate) fn length_read(&mut self, expr: &P<MemberExpr>, obj_type: &Ty) {
        todo!("checker.ts:8895 lengthRead")
    }

    // checker.ts:8908
    pub(crate) fn resolved_first(&mut self, offset: Offset, ty: &Ty, what: impl FnOnce(&mut Self) -> String) -> Ty {
        todo!("checker.ts:8908 resolvedFirst")
    }

    // checker.ts:8916
    pub(crate) fn infer_member(&mut self, expr: &P<MemberExpr>) -> Ty {
        todo!("checker.ts:8916 inferMember")
    }

    // checker.ts:9112
    pub(crate) fn subtraction_hint(&mut self, object: &Expr, name: &str, ty: &Ty) -> String {
        todo!("checker.ts:9112 subtractionHint")
    }

    // checker.ts:9128
    pub(crate) fn text_of(&mut self, expr: &Expr) -> Option<String> {
        todo!("checker.ts:9128 textOf")
    }

    // checker.ts:9142
    pub(crate) fn infer_slice(&mut self, expr: &P<SliceExpr>) -> Ty {
        todo!("checker.ts:9142 inferSlice")
    }

    // checker.ts:9207
    pub(crate) fn range_length(&mut self, expr: &P<SliceExpr>) -> Option<BigInt> {
        todo!("checker.ts:9207 rangeLength")
    }

    // checker.ts:9229
    pub(crate) fn check_range_assignment(&mut self, target: &P<SliceExpr>, op: &str, value: &Expr) {
        todo!("checker.ts:9229 checkRangeAssignment")
    }

    // checker.ts:9334
    pub(crate) fn settle_literal(&mut self, expr: &Expr, ty: &Ty) {
        todo!("checker.ts:9334 settleLiteral")
    }

    // checker.ts:9353
    pub(crate) fn rows_alike(&mut self, value: &Expr, ty: &Ty) -> bool {
        todo!("checker.ts:9353 rowsAlike")
    }

    // checker.ts:9373
    pub(crate) fn row_of(&mut self, table: &Ty) -> Option<Ty> {
        todo!("checker.ts:9373 rowOf")
    }

    // checker.ts:9382
    pub(crate) fn row_note(&mut self, offset: Offset, actual: &Ty, expected: &Ty) -> Option<Vec<Note>> {
        todo!("checker.ts:9382 rowNote")
    }

    // checker.ts:9405
    pub(crate) fn address_of_index(&mut self, expr: &P<IndexExpr>) -> Option<Ty> {
        todo!("checker.ts:9405 addressOfIndex")
    }

    // checker.ts:9451
    pub(crate) fn index_in_range(&mut self, expr: &P<IndexExpr>, array_size: f64) -> bool {
        todo!("checker.ts:9451 indexInRange")
    }

    // checker.ts:9462
    pub(crate) fn infer_index_value(&mut self, index: &Expr, what: &str) -> Ty {
        todo!("checker.ts:9462 inferIndexValue")
    }

    // checker.ts:9478
    pub(crate) fn unproven_write(&mut self, target: &P<IndexExpr>) {
        todo!("checker.ts:9478 unprovenWrite")
    }

    // checker.ts:9490
    pub(crate) fn framed_index(&mut self, expr: &P<IndexExpr>, obj_type: &Ty, unproven: &mut dyn FnMut(&mut Self, &Ty, &str, Option<&str>) -> Ty) -> Ty {
        todo!("checker.ts:9490 framedIndex")
    }

    // checker.ts:9503
    pub(crate) fn scannable(&mut self, offset: Offset, obj_type: &Ty) {
        todo!("checker.ts:9503 scannable")
    }

    // checker.ts:9512
    pub(crate) fn infer_index(&mut self, expr: &P<IndexExpr>) -> Ty {
        todo!("checker.ts:9512 inferIndex")
    }

    // checker.ts:9685
    pub(crate) fn checks_something(&mut self, expr: &Expr, what: &str) {
        todo!("checker.ts:9685 checksSomething")
    }

    // checker.ts:9697
    pub(crate) fn infer_coalesce(&mut self, expr: &P<CoalesceExpr>) -> Ty {
        todo!("checker.ts:9697 inferCoalesce")
    }

    // checker.ts:9735
    pub(crate) fn infer_tuple(&mut self, expr: &P<TupleExpr>) -> Ty {
        todo!("checker.ts:9735 inferTuple")
    }

    // checker.ts:9752
    pub(crate) fn infer_array(&mut self, expr: &P<ArrayExpr>, typed_by_context: bool) -> Ty {
        todo!("checker.ts:9752 inferArray")
    }

    // checker.ts:9777
    pub(crate) fn settle_mixed(&mut self, elements: &[Expr], types: &[Ty]) -> Ty {
        todo!("checker.ts:9777 settleMixed")
    }

    // checker.ts:9792
    pub(crate) fn unify_elements(&mut self, elements: &[Expr], types: &[Ty]) -> Ty {
        todo!("checker.ts:9792 unifyElements")
    }

    // checker.ts:9819
    pub(crate) fn settle_tuples(&mut self, elements: &[Expr], types: &[Ty]) -> Ty {
        todo!("checker.ts:9819 settleTuples")
    }

    // checker.ts:9830
    pub(crate) fn infer_repeat(&mut self, expr: &P<RepeatExpr>) -> Ty {
        todo!("checker.ts:9830 inferRepeat")
    }

    // checker.ts:9862
    pub(crate) fn infer_if(&mut self, expr: &P<IfExpr>) -> Ty {
        todo!("checker.ts:9862 inferIf")
    }

    // checker.ts:9871
    pub(crate) fn unify_branches(&mut self, branches: &[Branch], value_used: bool) -> Ty {
        todo!("checker.ts:9871 unifyBranches")
    }

    // checker.ts:9919
    pub(crate) fn common_type(&mut self, all: &[Ty]) -> CommonType {
        todo!("checker.ts:9919 commonType")
    }

    // checker.ts:9980
    pub(crate) fn check_if_chain(&mut self, expr: &P<IfExpr>, expected: Option<&Ty>) -> Ty {
        todo!("checker.ts:9980 checkIfChain")
    }

    // checker.ts:10021
    pub(crate) fn if_let_arm(&mut self, arm: &IfArm, branch: impl FnOnce(&mut Self)) -> bool {
        todo!("checker.ts:10021 ifLetArm")
    }

    // checker.ts:10073
    pub(crate) fn if_let_variant(&mut self, arm: &IfArm, pattern: &MatchPattern, branch: impl FnOnce(&mut Self)) -> bool {
        todo!("checker.ts:10073 ifLetVariant")
    }

    // checker.ts:10105
    pub(crate) fn check_body_against(&mut self, body: &FuncBody, expected: &Ty) {
        todo!("checker.ts:10105 checkBodyAgainst")
    }

    // checker.ts:10110
    pub(crate) fn check_block_against(&mut self, body: &P<Block>, expected: &Ty) {
        todo!("checker.ts:10110 checkBlockAgainst")
    }

    // checker.ts:10128
    pub(crate) fn infer_body(&mut self, body: &ArmBody, value_used: bool) -> Ty {
        todo!("checker.ts:10128 inferBody")
    }

    // checker.ts:10153
    pub(crate) fn check_match_subject(&mut self, expr: &P<MatchExpr>) -> Vec<Vec<Binding>> {
        todo!("checker.ts:10153 checkMatchSubject")
    }

    // checker.ts:10267
    pub(crate) fn variant_pattern(&mut self, pattern: &MatchPattern, value_type: &Ty, value: &Expr, context: BindingKind, error: &mut dyn FnMut(&mut Self, &str)) -> VariantPattern {
        todo!("checker.ts:10267 variantPattern")
    }

    // checker.ts:10366
    pub(crate) fn record_variant_use(&mut self, e: &Ty, index: usize, at: Offset) {
        todo!("checker.ts:10366 recordVariantUse")
    }

    // checker.ts:10377
    pub(crate) fn in_arm<T>(&mut self, arm: &P<MatchArm>, bindings: &[Binding], check: impl FnOnce(&mut Self) -> T) -> T {
        todo!("checker.ts:10377 inArm")
    }
}
