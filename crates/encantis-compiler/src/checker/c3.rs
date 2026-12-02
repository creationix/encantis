//! checker.ts lines 5676–7989: `unknown_identifier` … `infer_builtin`. See `checker/mod.rs` for the rules.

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
    // checker.ts:5676
    pub(crate) fn unknown_identifier(&mut self, name: &str, constant: bool) -> String {
        todo!("checker.ts:5676 unknownIdentifier")
    }

    // checker.ts:5685
    pub(crate) fn resolve_signature(&mut self, sig: &P<FuncSignature>) -> Ty {
        todo!("checker.ts:5685 resolveSignature")
    }

    // checker.ts:5696
    pub(crate) fn in_signature<T>(&mut self, sig: &P<FuncSignature>, resolve: impl FnOnce(&mut Self) -> T, values: &[Str]) -> T {
        todo!("checker.ts:5696 inSignature")
    }

    // checker.ts:5715
    pub(crate) fn check_signature_size(&mut self, input: &Type, params: &[ResolvedField], output: &Type, returns: &[ResolvedField]) {
        todo!("checker.ts:5715 checkSignatureSize")
    }

    // checker.ts:5744
    pub(crate) fn type_to_fields(&mut self, ty: &Type, held: bool, declares: bool) -> Vec<ResolvedField> {
        todo!("checker.ts:5744 typeToFields")
    }

    // checker.ts:5760
    pub(crate) fn resolve_held(&mut self, ty: &Type) -> Ty {
        todo!("checker.ts:5760 resolveHeld")
    }

    // checker.ts:5770
    pub(crate) fn held_by_value(&mut self, ty: &Ty, at: Offset, shown: impl FnOnce(&mut Self) -> String) -> Ty {
        todo!("checker.ts:5770 heldByValue")
    }

    // checker.ts:5784
    pub(crate) fn note_variable(&mut self, at: Offset, name: &str, ty: &Ty, of: Option<ParamOrReturn>) {
        todo!("checker.ts:5784 noteVariable")
    }

    // checker.ts:5795
    pub(crate) fn module_size_uses(&mut self, module: &Module, entry: bool) -> ModuleSizeUses {
        todo!("checker.ts:5795 moduleSizeUses")
    }

    // checker.ts:5828
    pub(crate) fn compiled_call(&mut self, expr: &P<CallExpr>) -> CompiledCall {
        todo!("checker.ts:5828 compiledCall")
    }

    // checker.ts:5839
    pub(crate) fn in_memory(&mut self, target: &LValue) -> bool {
        todo!("checker.ts:5839 inMemory")
    }

    // checker.ts:5872
    pub(crate) fn check_size(&mut self, owner: &str, span: Span, body: StmtsOrExpr<'_>) {
        todo!("checker.ts:5872 checkSize")
    }

    // checker.ts:6176
    pub(crate) fn infer_expr(&mut self, expr: &Expr) -> Ty {
        todo!("checker.ts:6176 inferExpr")
    }

    // checker.ts:6192
    pub(crate) fn memory_holder(&mut self, expr: &Expr) -> Option<Ty> {
        todo!("checker.ts:6192 memoryHolder")
    }

    // checker.ts:6216
    pub(crate) fn place_address(&mut self, expr: &Expr, ty: &Ty) -> Option<Ty> {
        todo!("checker.ts:6216 placeAddress")
    }

    // checker.ts:6239
    pub(crate) fn reach_in_place(&mut self, expr: &Expr, ty: &Ty) -> Ty {
        todo!("checker.ts:6239 reachInPlace")
    }

    // checker.ts:6252
    pub(crate) fn check_expr(&mut self, expr: &Expr, expected: &Ty, error_context: Option<&str>) -> Ty {
        todo!("checker.ts:6252 checkExpr")
    }

    // checker.ts:6607
    pub(crate) fn check_string_elements(&mut self, expr: &Expr, ty: &Ty, counted: Option<&Ty>, prefix: &str, among: bool) {
        todo!("checker.ts:6607 checkStringElements")
    }

    // checker.ts:6653
    pub(crate) fn check_literal_count(&mut self, expr: &Expr, ty: &Ty, prefix: &str) {
        todo!("checker.ts:6653 checkLiteralCount")
    }

    // checker.ts:6705
    pub(crate) fn peel_array_size(&mut self, t: &Ty) -> Ty {
        todo!("checker.ts:6705 peelArraySize")
    }

    // checker.ts:6719
    pub(crate) fn resolve_list_to_array(&mut self, list: &Ty, expected: &Ty) -> Ty {
        todo!("checker.ts:6719 resolveListToArray")
    }

    // checker.ts:6728
    pub(crate) fn concretize_to_target(&mut self, ty: &Ty, expected: &Ty) -> Ty {
        todo!("checker.ts:6728 concretizeToTarget")
    }

    // checker.ts:6747
    pub(crate) fn infer_expr_inner(&mut self, expr: &Expr, typed_by_context: bool) -> Ty {
        todo!("checker.ts:6747 inferExprInner")
    }

    // checker.ts:6760
    pub(crate) fn infer_expr_of(&mut self, expr: &Expr, typed_by_context: bool) -> Ty {
        todo!("checker.ts:6760 inferExprOf")
    }

    // checker.ts:6864
    pub(crate) fn infer_literal(&mut self, expr: &P<LiteralExpr>, typed_by_context: bool) -> Ty {
        todo!("checker.ts:6864 inferLiteral")
    }

    // checker.ts:6886
    pub(crate) fn infer_ident(&mut self, expr: &P<IdentExpr>) -> Ty {
        todo!("checker.ts:6886 inferIdent")
    }

    // checker.ts:6995
    pub(crate) fn infer_call(&mut self, expr: &P<CallExpr>) -> Ty {
        todo!("checker.ts:6995 inferCall")
    }

    // checker.ts:7015
    pub(crate) fn known(&mut self, call: &P<CallExpr>) -> bool {
        todo!("checker.ts:7015 known")
    }

    // checker.ts:7019
    pub(crate) fn infer_call_inner(&mut self, expr: &P<CallExpr>) -> Ty {
        todo!("checker.ts:7019 inferCallInner")
    }

    // checker.ts:7233
    pub(crate) fn infer_variant_call(&mut self, expr: &P<CallExpr>, sym: &Sym) -> Ty {
        todo!("checker.ts:7233 inferVariantCall")
    }

    // checker.ts:7260
    pub(crate) fn infer_args_of_refused(&mut self, expr: &P<CallExpr>) {
        todo!("checker.ts:7260 inferArgsOfRefused")
    }

    // checker.ts:7271
    pub(crate) fn slice_parts(&mut self, expr: &P<TupleExpr>, ty: &Ty, prefix: &str) -> Vec<Option<Expr>> {
        todo!("checker.ts:7271 sliceParts")
    }

    // checker.ts:7300
    pub(crate) fn check_field_args(&mut self, args: &[P<Arg>], at: Offset, struct_: &Ty, shown: &str, prefix: &str, literal: bool) -> Vec<Vec<P<Arg>>> {
        todo!("checker.ts:7300 checkFieldArgs")
    }

    // checker.ts:7350
    pub(crate) fn record_field_order(&mut self, tuple: &P<TupleExpr>, given: &[Vec<P<Arg>>]) {
        todo!("checker.ts:7350 recordFieldOrder")
    }

    // checker.ts:7357
    pub(crate) fn construct_as_tuple(&mut self, expr: &P<CallExpr>, given: &[Vec<P<Arg>>]) {
        todo!("checker.ts:7357 constructAsTuple")
    }

    // checker.ts:7368
    pub(crate) fn infer_constructor(&mut self, expr: &P<CallExpr>, built: &Type) -> Ty {
        todo!("checker.ts:7368 inferConstructor")
    }

    // checker.ts:7392
    pub(crate) fn type_as_value(&mut self, expr: &P<CallExpr>, sym: &Sym) -> Ty {
        todo!("checker.ts:7392 typeAsValue")
    }

    // checker.ts:7413
    pub(crate) fn requirement(&mut self, offset: Offset, message: &str) {
        todo!("checker.ts:7413 requirement")
    }

    // checker.ts:7426
    pub(crate) fn shown_arg(&mut self, arg: &Expr, type_of: &mut dyn FnMut(&mut Self, &Expr) -> Ty) -> String {
        todo!("checker.ts:7426 shownArg")
    }

    // checker.ts:7434
    pub(crate) fn place(&mut self, call: &P<CallExpr>, index: usize) -> String {
        todo!("checker.ts:7434 place")
    }

    // checker.ts:7443
    pub(crate) fn counted(&mut self, call: &P<CallExpr>, wanted: usize, got: usize, between: &str) -> String {
        todo!("checker.ts:7443 counted")
    }

    // checker.ts:7453
    pub(crate) fn written(&mut self, call: &P<CallExpr>, name: &str, type_args: &[Str], values: usize) -> String {
        todo!("checker.ts:7453 written")
    }

    // checker.ts:7465
    pub(crate) fn pick_overload(&mut self, expr: &P<CallExpr>, name: &str, members: &[Str]) -> Option<Str> {
        todo!("checker.ts:7465 pickOverload")
    }

    // checker.ts:7545
    pub(crate) fn alone(&mut self, expr: &Expr) -> Option<Ty> {
        todo!("checker.ts:7545 alone")
    }

    // checker.ts:7563
    pub(crate) fn not_accepted(&mut self, expr: &P<CallExpr>, name: &str, listed: usize) -> bool {
        todo!("checker.ts:7563 notAccepted")
    }

    // checker.ts:7575
    pub(crate) fn fits(&mut self, arg: &Expr, ty: &Ty) -> bool {
        todo!("checker.ts:7575 fits")
    }

    // checker.ts:7587
    pub(crate) fn infer_method_call(&mut self, expr: &P<CallExpr>, receiver: &Expr, name: &str) -> Option<Ty> {
        todo!("checker.ts:7587 inferMethodCall")
    }

    // checker.ts:7681
    pub(crate) fn call_at_site(&mut self, expr: &P<CallExpr>, name: &str) -> Option<Vec<Str>> {
        todo!("checker.ts:7681 callAtSite")
    }

    // checker.ts:7716
    pub(crate) fn at_site(&mut self, inst: &Inst, name: &str) -> Vec<Str> {
        todo!("checker.ts:7716 atSite")
    }

    // checker.ts:7728
    pub(crate) fn shared_with(&mut self, inst: &Inst, site: CtxId) -> bool {
        todo!("checker.ts:7728 sharedWith")
    }

    // checker.ts:7746
    pub(crate) fn functions_named(&mut self, name: &str) -> Vec<Str> {
        todo!("checker.ts:7746 functionsNamed")
    }

    // checker.ts:7754
    pub(crate) fn shared(&mut self, name: &str) -> bool {
        todo!("checker.ts:7754 shared")
    }

    // checker.ts:7764
    pub(crate) fn pointer_wanted(&mut self, sym: &Sym, name: &str, args: &[P<Arg>], value: &Expr, receiver: &Ty) -> Option<String> {
        todo!("checker.ts:7764 pointerWanted")
    }

    // checker.ts:7812
    pub(crate) fn infer_builtin(&mut self, expr: &P<CallExpr>, name: &str) -> Option<Ty> {
        todo!("checker.ts:7812 inferBuiltin")
    }
}
