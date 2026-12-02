//! checker.ts lines 3479–5675: `validate_data_literal_range` … `collect_defs_in`. See `checker/mod.rs` for the rules.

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
    // checker.ts:3479
    pub(crate) fn validate_data_literal_range(&mut self, expr: &Expr, inner_type: &Ty) {
        todo!("checker.ts:3479 validateDataLiteralRange")
    }

    // checker.ts:3501
    pub(crate) fn is_data_literal_expr(&mut self, expr: &Expr) -> bool {
        todo!("checker.ts:3501 isDataLiteralExpr")
    }

    // checker.ts:3509
    pub(crate) fn get_literal_size(&mut self, expr: &Expr) -> LiteralSize {
        todo!("checker.ts:3509 getLiteralSize")
    }

    // checker.ts:3532
    pub(crate) fn eval_comptime_expr(&mut self, expr: &Expr, typed: bool) -> Option<ComptimeValue> {
        todo!("checker.ts:3532 evalComptimeExpr")
    }

    // checker.ts:3545
    pub(crate) fn constant_in_type(&mut self, expr: &Expr) -> Option<ComptimeValue> {
        todo!("checker.ts:3545 constantInType")
    }

    // checker.ts:3551
    pub(crate) fn comptime_value(&mut self, expr: &Expr, typed: bool) -> Option<ComptimeValue> {
        todo!("checker.ts:3551 comptimeValue")
    }

    // checker.ts:3718
    pub(crate) fn collect_global(&mut self, decl: &P<GlobalDecl>) {
        todo!("checker.ts:3718 collectGlobal")
    }

    // checker.ts:3773
    pub(crate) fn refused_value(&mut self, expr: &Expr) -> bool {
        todo!("checker.ts:3773 refusedValue")
    }

    // checker.ts:3791
    pub(crate) fn reads_run_time(&mut self, expr: &Expr) -> bool {
        todo!("checker.ts:3791 readsRunTime")
    }

    // checker.ts:3810
    pub(crate) fn names_left_out(&mut self, expr: &ExprOrType) -> bool {
        todo!("checker.ts:3810 namesLeftOut")
    }

    // checker.ts:3816
    pub(crate) fn is_left_out(&mut self, name: &str) -> bool {
        todo!("checker.ts:3816 isLeftOut")
    }

    // checker.ts:3824
    pub(crate) fn constant_besides_left_out(&mut self, expr: &Expr) -> bool {
        todo!("checker.ts:3824 constantBesidesLeftOut")
    }

    // checker.ts:3845
    pub(crate) fn besides_left_out<T>(&mut self, expr: &Expr, work: impl FnOnce(&mut Self) -> T) -> T {
        todo!("checker.ts:3845 besidesLeftOut")
    }

    // checker.ts:3860
    pub(crate) fn refused_def_use(&mut self, expr: &ExprOrType) -> bool {
        todo!("checker.ts:3860 refusedDefUse")
    }

    // checker.ts:3872
    pub(crate) fn is_constant_initializer(&mut self, expr: &Expr) -> bool {
        todo!("checker.ts:3872 isConstantInitializer")
    }

    // checker.ts:3927
    pub(crate) fn check_declaration(&mut self, decl: &Declaration) {
        todo!("checker.ts:3927 checkDeclaration")
    }

    // checker.ts:3951
    pub(crate) fn check_test_decl(&mut self, decl: &P<TestDecl>, group: Option<&TestGroup>) {
        todo!("checker.ts:3951 checkTestDecl")
    }

    // checker.ts:3994
    pub(crate) fn check_test_items(&mut self, decl: &P<TestDecl>, test_scope: &Scope, id: &str, shown: &str, is_group: bool) {
        todo!("checker.ts:3994 checkTestItems")
    }

    // checker.ts:4155
    pub(crate) fn group_shown(&mut self, decl: &P<TestDecl>) -> String {
        todo!("checker.ts:4155 groupShown")
    }

    // checker.ts:4165
    pub(crate) fn declared_by_test(&mut self, sym: &Sym, name: &str, test: &P<TestDecl>, before: Option<&Sym>, before_at: Option<Offset>) {
        todo!("checker.ts:4165 declaredByTest")
    }

    // checker.ts:4175
    pub(crate) fn check_mem_op_ptr(&mut self, expr: &Expr, context: &str, allow_many_pointer: bool, written: bool) -> Ty {
        todo!("checker.ts:4175 checkMemOpPtr")
    }

    // checker.ts:4204
    pub(crate) fn check_mem_op_bounds(&mut self, ptr_expr: &Expr, len_expr: &Expr, op: &str) {
        todo!("checker.ts:4204 checkMemOpBounds")
    }

    // checker.ts:4245
    pub(crate) fn is_many_pointer(&mut self, t: &Ty) -> bool {
        todo!("checker.ts:4245 isManyPointer")
    }

    // checker.ts:4249
    pub(crate) fn warn_many_pointer_params(&mut self, decl: &P<FuncDecl>) {
        todo!("checker.ts:4249 warnManyPointerParams")
    }

    // checker.ts:4268
    pub(crate) fn check_func_body(&mut self, decl: &P<FuncDecl>, nested: Option<&Rc<NestedFunc>>, path: Option<&str>) {
        todo!("checker.ts:4268 checkFuncBody")
    }

    // checker.ts:4311
    pub(crate) fn check_func_body_in(&mut self, decl: &P<FuncDecl>, inst: Option<&Inst>, nested: bool) {
        todo!("checker.ts:4311 checkFuncBodyIn")
    }

    // checker.ts:4394
    pub(crate) fn return_value_type(&mut self) -> Ty {
        todo!("checker.ts:4394 returnValueType")
    }

    // checker.ts:4402
    pub(crate) fn results_filled_by(&mut self, value_type: &Ty) -> Ty {
        todo!("checker.ts:4402 resultsFilledBy")
    }

    // checker.ts:4409
    pub(crate) fn bind_fields(&mut self, ty: &Type, scope: &Scope, kind: ParamOrReturn) {
        todo!("checker.ts:4409 bindFields")
    }

    // checker.ts:4455
    pub(crate) fn record_in_out(&mut self, param: &Sym, result: &Sym) {
        todo!("checker.ts:4455 recordInOut")
    }

    // checker.ts:4465
    pub(crate) fn check_body(&mut self, body: &FuncBody, tail_value_used: bool) {
        todo!("checker.ts:4465 checkBody")
    }

    // checker.ts:4474
    pub(crate) fn check_stmt(&mut self, stmt: &Statement, value_used: bool) {
        todo!("checker.ts:4474 checkStmt")
    }

    // checker.ts:4680
    pub(crate) fn check_compound_assignment(&mut self, stmt: &P<AssignmentStmt>, target_type: &Ty) {
        todo!("checker.ts:4680 checkCompoundAssignment")
    }

    // checker.ts:4721
    pub(crate) fn check_result_in_range(&mut self, stmt: &P<AssignmentStmt>, op: &str, target_type: &Ty) {
        todo!("checker.ts:4721 checkResultInRange")
    }

    // checker.ts:4732
    pub(crate) fn check_stmts(&mut self, stmts: &[Statement], tail_value_used: bool) {
        todo!("checker.ts:4732 checkStmts")
    }

    // checker.ts:4751
    pub(crate) fn check_loop_body(&mut self, body: &FuncBody) {
        todo!("checker.ts:4751 checkLoopBody")
    }

    // checker.ts:4760
    pub(crate) fn check_let_stmt(&mut self, stmt: &P<LetStmt>) {
        todo!("checker.ts:4760 checkLetStmt")
    }

    // checker.ts:4810
    pub(crate) fn host_global_written(&mut self, target: &Expr) -> Option<String> {
        todo!("checker.ts:4810 hostGlobalWritten")
    }

    // checker.ts:4825
    pub(crate) fn check_set_stmt(&mut self, stmt: &P<SetStmt>) {
        todo!("checker.ts:4825 checkSetStmt")
    }

    // checker.ts:4855
    pub(crate) fn set_target(&mut self, pattern: &Pattern, value: Option<&Expr>) -> Option<Ty> {
        todo!("checker.ts:4855 setTarget")
    }

    // checker.ts:4888
    pub(crate) fn validate_pattern_bindings_exist(&mut self, pattern: &Pattern, ty: &Ty) {
        todo!("checker.ts:4888 validatePatternBindingsExist")
    }

    // checker.ts:4949
    pub(crate) fn declare(&mut self, node: NodeId) {
        todo!("checker.ts:4949 declare")
    }

    // checker.ts:4957
    pub(crate) fn let_scope(&mut self) -> Scope {
        todo!("checker.ts:4957 letScope")
    }

    // checker.ts:4973
    pub(crate) fn seen_in_its_block(&mut self, body: BodyOrStmts<'_>) {
        todo!("checker.ts:4973 seenInItsBlock")
    }

    // checker.ts:5020
    pub(crate) fn bind_name(&mut self, scope: &Scope, name: &str, ty: Option<&Ty>, at: Offset, kind: BindingKind, node: NodeId, def_at: Offset) {
        todo!("checker.ts:5020 bindName")
    }

    // checker.ts:5056
    pub(crate) fn bind_pattern(&mut self, pattern: &Pattern, ty: &Ty) {
        todo!("checker.ts:5056 bindPattern")
    }

    // checker.ts:5127
    pub(crate) fn bind_named_part(&mut self, pattern: &Pattern, element: &PatternElement, ty: &Ty) {
        todo!("checker.ts:5127 bindNamedPart")
    }

    // checker.ts:5153
    pub(crate) fn pattern_ident(&mut self, pattern: &Pattern) -> Option<String> {
        todo!("checker.ts:5153 patternIdent")
    }

    // checker.ts:5159
    pub(crate) fn concretize(&mut self, ty: &Ty) -> Ty {
        todo!("checker.ts:5159 concretize")
    }

    // checker.ts:5225
    pub(crate) fn has_inferred_size(&mut self, ty: &Ty) -> bool {
        todo!("checker.ts:5225 hasInferredSize")
    }

    // checker.ts:5242
    pub(crate) fn has_concrete_size(&mut self, ty: &Ty) -> bool {
        todo!("checker.ts:5242 hasConcreteSize")
    }

    // checker.ts:5258
    pub(crate) fn has_concrete_size_or_no_inferred(&mut self, ty: &Ty) -> bool {
        todo!("checker.ts:5258 hasConcreteSizeOrNoInferred")
    }

    // checker.ts:5275
    pub(crate) fn unify_types(&mut self, types: &[Ty]) -> Ty {
        todo!("checker.ts:5275 unifyTypes")
    }

    // checker.ts:5350
    pub(crate) fn resolve_type(&mut self, ty: &Type) -> Ty {
        todo!("checker.ts:5350 resolveType")
    }

    // checker.ts:5371
    pub(crate) fn resolve_type_parts(&mut self, ty: &Type) -> Ty {
        todo!("checker.ts:5371 resolveTypeParts")
    }

    // checker.ts:5569
    pub(crate) fn host_declared(&mut self, ty: &Type, seen: &mut IndexSet<Str>) -> Option<Ty> {
        todo!("checker.ts:5569 hostDeclared")
    }

    // checker.ts:5581
    pub(crate) fn type_number(&mut self, expr: &Expr, what: &str) -> Option<BigInt> {
        todo!("checker.ts:5581 typeNumber")
    }

    // checker.ts:5628
    pub(crate) fn infer_float_annotations(&mut self, expr: &Expr) {
        todo!("checker.ts:5628 inferFloatAnnotations")
    }

    // checker.ts:5639
    pub(crate) fn divides_by_zero(&mut self, expr: &AnyNode) -> bool {
        todo!("checker.ts:5639 dividesByZero")
    }

    // checker.ts:5653
    pub(crate) fn collect_defs_in(&mut self, expr: &Expr) {
        todo!("checker.ts:5653 collectDefsIn")
    }
}
