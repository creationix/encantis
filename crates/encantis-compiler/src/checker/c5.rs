//! checker.ts lines 10390–12703: `infer_match` … `record_reference`. See `checker/mod.rs` for the rules.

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
    // checker.ts:10390
    pub(crate) fn infer_match(&mut self, expr: &P<MatchExpr>) -> Ty {
        todo!("checker.ts:10390 inferMatch")
    }

    // checker.ts:10397
    pub(crate) fn infer_sizeof(&mut self, expr: &P<SizeofExpr>) -> Ty {
        todo!("checker.ts:10397 inferSizeof")
    }

    // checker.ts:10421
    pub(crate) fn collect_generic(&mut self, decl: &P<FuncDecl>) {
        todo!("checker.ts:10421 collectGeneric")
    }

    // checker.ts:10436
    pub(crate) fn names_func_type(&mut self, ty: &Type, seen: &mut IndexSet<Str>) -> bool {
        todo!("checker.ts:10436 namesFuncType")
    }

    // checker.ts:10449
    pub(crate) fn names_integer_type(&mut self, ty: &Type, seen: &mut IndexSet<Str>) -> bool {
        todo!("checker.ts:10449 namesIntegerType")
    }

    // checker.ts:10462
    pub(crate) fn comptime_param_problem(&mut self, p: &P<Field>, others: &[P<Field>]) -> Option<String> {
        todo!("checker.ts:10462 comptimeParamProblem")
    }

    // checker.ts:10482
    pub(crate) fn check_generic_decl(&mut self, decl: &P<FuncDecl>) -> bool {
        todo!("checker.ts:10482 checkGenericDecl")
    }

    // checker.ts:10560
    pub(crate) fn is_type_name(&mut self, name: &str) -> bool {
        todo!("checker.ts:10560 isTypeName")
    }

    // checker.ts:10573
    pub(crate) fn collect_type_func(&mut self, decl: &P<TypeFuncDecl>) {
        todo!("checker.ts:10573 collectTypeFunc")
    }

    // checker.ts:10600
    pub(crate) fn check_type_funcs(&mut self) {
        todo!("checker.ts:10600 checkTypeFuncs")
    }

    // checker.ts:10672
    pub(crate) fn type_func_problem(&mut self, used: &TypeUse) -> Option<String> {
        todo!("checker.ts:10672 typeFuncProblem")
    }

    // checker.ts:10696
    pub(crate) fn type_func_args(&mut self, ty: &P<TypeApply>, params: &[P<Field>], owner: CtxId) -> Option<Vec<TypeFuncArg>> {
        todo!("checker.ts:10696 typeFuncArgs")
    }

    // checker.ts:10722
    pub(crate) fn type_func_value(&mut self, arg: &TypeArg, param: &P<Field>, owner: CtxId, place: &str) -> Option<BigInt> {
        todo!("checker.ts:10722 typeFuncValue")
    }

    // checker.ts:10764
    pub(crate) fn apply_type_func(&mut self, ty: &P<TypeApply>) -> Ty {
        todo!("checker.ts:10764 applyTypeFunc")
    }

    // checker.ts:10913
    pub(crate) fn check_names_of(&mut self, sym: &Sym) {
        todo!("checker.ts:10913 checkNamesOf")
    }

    // checker.ts:10942
    pub(crate) fn application_failed(&mut self, owner: Option<CtxId>) -> Ty {
        todo!("checker.ts:10942 applicationFailed")
    }

    // checker.ts:10951
    pub(crate) fn uses_of(&mut self, at: Offset) -> Vec<UseIn> {
        todo!("checker.ts:10951 usesOf")
    }

    // checker.ts:10965
    pub(crate) fn declaration_error(&mut self, offset: Offset, message: &str) {
        todo!("checker.ts:10965 declarationError")
    }

    // checker.ts:10978
    pub(crate) fn expand_type_apply(&mut self, applied: &P<TypeApply>) -> Option<Type> {
        todo!("checker.ts:10978 expandTypeApply")
    }

    // checker.ts:10995
    pub(crate) fn infer_generic_call(&mut self, expr: &P<CallExpr>, sym: &Sym, name: &str) -> Ty {
        todo!("checker.ts:10995 inferGenericCall")
    }

    // checker.ts:11155
    pub(crate) fn infer_type_args(&mut self, expr: &P<CallExpr>, name: &str, pairs: &[ArgPair], type_params: &[Str], values: &IndexSet<Str>, funcs: &NodeMap<P<Field>, ComptimeValue>, owner: CtxId) -> Option<IndexMap<Str, Ty>> {
        todo!("checker.ts:11155 inferTypeArgs")
    }

    // checker.ts:11259
    pub(crate) fn values_fit(&mut self, expr: &P<CallExpr>, name: &str, bound: &IndexMap<Str, Ty>, values: &IndexSet<Str>, owner: CtxId) -> bool {
        todo!("checker.ts:11259 valuesFit")
    }

    // checker.ts:11277
    pub(crate) fn cannot_infer_value(&mut self, expr: &P<CallExpr>, name: &str, missing: &str, pairs: &[ArgPair], type_params: &[Str], values: &IndexSet<Str>, arg_types: &NodeMap<P<Field>, Ty>, expand: &mut dyn FnMut(&mut Self, &P<TypeApply>) -> Option<Type>) {
        todo!("checker.ts:11277 cannotInferValue")
    }

    // checker.ts:11291
    pub(crate) fn why_not_inferred(&mut self, expr: &P<CallExpr>, name: &str, missing: &str, pairs: &[ArgPair], type_params: &[Str], values: &IndexSet<Str>, arg_types: &NodeMap<P<Field>, Ty>, expand: &mut dyn FnMut(&mut Self, &P<TypeApply>) -> Option<Type>) -> String {
        todo!("checker.ts:11291 whyNotInferred")
    }

    // checker.ts:11342
    pub(crate) fn peek(&mut self, expr: &Expr) -> Ty {
        todo!("checker.ts:11342 peek")
    }

    // checker.ts:11351
    pub(crate) fn untraced<T>(&mut self, expr: Option<&Expr>, look: impl FnOnce(&mut Self) -> T) -> T {
        todo!("checker.ts:11351 untraced")
    }

    // checker.ts:11386
    pub(crate) fn attempt<T>(&mut self, expr: Option<&Expr>, look: impl FnOnce(&mut Self) -> T) -> T {
        todo!("checker.ts:11386 attempt")
    }

    // checker.ts:11401
    pub(crate) fn type_applied(&mut self, expr: &Expr) -> Option<Type> {
        todo!("checker.ts:11401 typeApplied")
    }

    // checker.ts:11405
    pub(crate) fn application_of(&mut self, call: &P<CallExpr>) -> Option<Option<Type>> {
        todo!("checker.ts:11405 applicationOf")
    }

    // checker.ts:11428
    pub(crate) fn eval_comptime_arg(&mut self, callee: &str, param: &P<Field>, arg: &Expr, place: &str, owner: CtxId) -> Option<ComptimeValue> {
        todo!("checker.ts:11428 evalComptimeArg")
    }

    // checker.ts:11547
    pub(crate) fn instantiate(&mut self, sym: &Sym, args: &[ComptimeValue], at: Offset) -> Option<Inst> {
        todo!("checker.ts:11547 instantiate")
    }

    // checker.ts:11666
    pub(crate) fn asked_for(&mut self, inst: &Inst) {
        todo!("checker.ts:11666 askedFor")
    }

    // checker.ts:11683
    pub(crate) fn extern_func(&mut self, from: CtxId, known: &str) -> String {
        todo!("checker.ts:11683 externFunc")
    }

    // checker.ts:11692
    pub(crate) fn extern_name(&mut self, origin: &Origin) -> String {
        todo!("checker.ts:11692 externName")
    }

    // checker.ts:11699
    pub(crate) fn origin_of(&mut self, known: &str) -> Origin {
        todo!("checker.ts:11699 originOf")
    }

    // checker.ts:11710
    pub(crate) fn origin_at(&mut self, origin: &str) -> Option<Origin> {
        todo!("checker.ts:11710 originAt")
    }

    // checker.ts:11728
    pub(crate) fn module_tag(&self) -> String {
        todo!("checker.ts:11728 moduleTag")
    }

    // checker.ts:11738
    pub(crate) fn callee_of(&mut self, inst: &Inst, sym: &Sym, name: &str) -> String {
        todo!("checker.ts:11738 calleeOf")
    }

    // checker.ts:11752
    pub(crate) fn signature_as(&mut self, inst: &Inst, args: &[ComptimeValue]) -> Ty {
        todo!("checker.ts:11752 signatureAs")
    }

    // checker.ts:11766
    pub(crate) fn comptime_param_type(&mut self, param: &P<Field>, bound: &IndexMap<Str, Ty>) -> Option<Ty> {
        todo!("checker.ts:11766 comptimeParamType")
    }

    // checker.ts:11774
    pub(crate) fn resolve_bound(&mut self, ty: &Type, bound: &IndexMap<Str, Ty>) -> Ty {
        todo!("checker.ts:11774 resolveBound")
    }

    // checker.ts:11781
    pub(crate) fn bind_comptime_funcs(&mut self, inst: &Inst, scope: &Scope) {
        todo!("checker.ts:11781 bindComptimeFuncs")
    }

    // checker.ts:11800
    pub(crate) fn bind_comptime_values(&mut self, inst: &Inst, scope: &Scope) {
        todo!("checker.ts:11800 bindComptimeValues")
    }

    // checker.ts:11818
    pub(crate) fn drain_instances(&mut self) {
        todo!("checker.ts:11818 drainInstances")
    }

    // checker.ts:11831
    pub(crate) fn drain_late(&mut self) -> bool {
        todo!("checker.ts:11831 drainLate")
    }

    // checker.ts:11841
    pub(crate) fn skip_generic_body(&mut self, decl: &P<FuncDecl>) {
        todo!("checker.ts:11841 skipGenericBody")
    }

    // checker.ts:11910
    pub(crate) fn place_instance_literals(&mut self) {
        todo!("checker.ts:11910 placeInstanceLiterals")
    }

    // checker.ts:11936
    pub(crate) fn place_again(&mut self) {
        todo!("checker.ts:11936 placeAgain")
    }

    // checker.ts:11942
    pub(crate) fn at_source(&mut self, offset: Offset, message: &str, own: Vec<Note>) -> TypeError {
        todo!("checker.ts:11942 atSource")
    }

    // checker.ts:11986
    pub(crate) fn narrowed_type(&mut self, name: &str) -> Option<Ty> {
        todo!("checker.ts:11986 narrowedType")
    }

    // checker.ts:11997
    pub(crate) fn with_narrowing<T>(&mut self, bounds: &IndexMap<Str, BigInt>, region: &AnyNode, check: impl FnOnce(&mut Self) -> T) -> T {
        todo!("checker.ts:11997 withNarrowing")
    }

    // checker.ts:12020
    pub(crate) fn bounds_from(&mut self, cond: &Expr, truth: bool) -> IndexMap<Str, BigInt> {
        todo!("checker.ts:12020 boundsFrom")
    }

    // checker.ts:12059
    pub(crate) fn bounds_after_all_false(&mut self, conds: &[Expr]) -> IndexMap<Str, BigInt> {
        todo!("checker.ts:12059 boundsAfterAllFalse")
    }

    // checker.ts:12079
    pub(crate) fn in_frame<T>(&mut self, frame: FrameInit, nested_in: bool, check: impl FnOnce(&mut Self) -> T) -> T {
        todo!("checker.ts:12079 inFrame")
    }

    // checker.ts:12092
    pub(crate) fn register_var(&mut self, sym: &Sym, name: &str, at: Offset, same: Option<&Sym>) {
        todo!("checker.ts:12092 registerVar")
    }

    // checker.ts:12104
    pub(crate) fn func_name_at(&mut self, decl: &P<FuncDecl>) -> Offset {
        todo!("checker.ts:12104 funcNameAt")
    }

    // checker.ts:12117
    pub(crate) fn own_names(&mut self, frame: &Rc<FuncFrame>) -> Rc<IndexMap<Str, Vec<OwnName>>> {
        todo!("checker.ts:12117 ownNames")
    }

    // checker.ts:12127
    pub(crate) fn nested_named_before(&mut self, name: &str, at: Offset) -> Option<OwnName> {
        todo!("checker.ts:12127 nestedNamedBefore")
    }

    // checker.ts:12139
    pub(crate) fn own_name_error(&mut self, name: &str, frame: &Rc<FuncFrame>, first: &OwnName) -> String {
        todo!("checker.ts:12139 ownNameError")
    }

    // checker.ts:12147
    pub(crate) fn own_first(&mut self, name: &str, first: &OwnName) -> String {
        todo!("checker.ts:12147 ownFirst")
    }

    // checker.ts:12155
    pub(crate) fn pin_first(&mut self, sym: &Sym, name: &str, first: &OwnName) {
        todo!("checker.ts:12155 pinFirst")
    }

    // checker.ts:12161
    pub(crate) fn declaration_kind(&mut self, sym: &Sym, name: &str) -> Option<String> {
        todo!("checker.ts:12161 declarationKind")
    }

    // checker.ts:12177
    pub(crate) fn capturable_kind(&mut self, sym: &Sym) -> Option<String> {
        todo!("checker.ts:12177 capturableKind")
    }

    // checker.ts:12196
    pub(crate) fn seen_as(&mut self, sym: &Sym) -> Option<Sym> {
        todo!("checker.ts:12196 seenAs")
    }

    // checker.ts:12210
    pub(crate) fn capture_sets(&mut self, decl: &P<FuncDecl>) -> NamedCaptureSets {
        todo!("checker.ts:12210 captureSets")
    }

    // checker.ts:12270
    pub(crate) fn declare_nested(&mut self, decl: &P<FuncDecl>, test_top: bool, sets: Option<NamedCaptureSets>) -> Rc<NestedFunc> {
        todo!("checker.ts:12270 declareNested")
    }

    // checker.ts:12348
    pub(crate) fn check_nested_decl(&mut self, decl: &GenericDecl) {
        todo!("checker.ts:12348 checkNestedDecl")
    }

    // checker.ts:12372
    pub(crate) fn in_block<T>(&mut self, stmts: &[Statement], check: impl FnOnce(&mut Self) -> T) -> T {
        todo!("checker.ts:12372 inBlock")
    }

    // checker.ts:12388
    pub(crate) fn assigns_in(&mut self, region: &AnyNode, name: &str, sym: &Sym) -> bool {
        todo!("checker.ts:12388 assignsIn")
    }

    // checker.ts:12419
    pub(crate) fn unseen_name(&mut self, name: &str, at: Offset) -> Option<String> {
        todo!("checker.ts:12419 unseenName")
    }

    // checker.ts:12443
    pub(crate) fn lookup(&self, name: &str) -> Option<Sym> {
        todo!("checker.ts:12443 lookup")
    }

    // checker.ts:12463
    pub(crate) fn find_similar(&mut self, name: &str, values: bool) -> Option<String> {
        todo!("checker.ts:12463 findSimilar")
    }

    // checker.ts:12496
    pub(crate) fn error(&mut self, offset: Offset, message: &str, notes: Option<Vec<Note>>) {
        todo!("checker.ts:12496 error")
    }

    // checker.ts:12526
    pub(crate) fn error_of(&mut self, inst: &Inst) -> Option<(TypeError, String)> {
        todo!("checker.ts:12526 errorOf")
    }

    // checker.ts:12543
    pub(crate) fn report_to_requesters(&mut self) {
        todo!("checker.ts:12543 reportToRequesters")
    }

    // checker.ts:12570
    pub(crate) fn warn(&mut self, offset: Offset, message: &str, notes: Option<Vec<Note>>) {
        todo!("checker.ts:12570 warn")
    }

    // checker.ts:12579
    pub(crate) fn find_ident_offset(&mut self, decl_start: Offset, keyword: &str) -> Option<Offset> {
        todo!("checker.ts:12579 findIdentOffset")
    }

    // checker.ts:12589
    pub(crate) fn record_declared(&mut self, name: &str, offset: Offset, sym: &Sym) {
        todo!("checker.ts:12589 recordDeclared")
    }

    // checker.ts:12603
    pub(crate) fn record_definition(&mut self, name: &str, offset: Offset, local: Option<&Sym>) {
        todo!("checker.ts:12603 recordDefinition")
    }

    // checker.ts:12628
    pub(crate) fn declared_field(&mut self, f: &P<Field>, ty: &Ty) -> ResolvedField {
        todo!("checker.ts:12628 declaredField")
    }

    // checker.ts:12632
    pub(crate) fn declared_field_at(&mut self, name: &str, ty: &Ty, offset: Offset) -> ResolvedField {
        todo!("checker.ts:12632 declaredFieldAt")
    }

    // checker.ts:12640
    pub(crate) fn used_field(&mut self, f: &ResolvedField, offset: Offset) -> ResolvedField {
        todo!("checker.ts:12640 usedField")
    }

    // checker.ts:12648
    pub(crate) fn field_names(&mut self) -> IndexMap<Offset, Vec<FieldName>> {
        todo!("checker.ts:12648 fieldNames")
    }

    // checker.ts:12669
    pub(crate) fn record_reference(&mut self, name: &str, ref_offset: Offset, scoped: bool, resolved: Option<&Sym>) {
        todo!("checker.ts:12669 recordReference")
    }
}
