//! checker.ts lines 1260–3478: `settle_unseen` … `require_mut_literal`. See `checker/mod.rs` for the rules.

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
    // checker.ts:1498
    pub(crate) fn settle_unseen(&mut self) {
        todo!("checker.ts:1498 settleUnseen")
    }

    // checker.ts:1613
    pub(crate) fn never_in_memory(&mut self, ty: &Ty, at: Offset, doing: &str) {
        todo!("checker.ts:1613 neverInMemory")
    }

    // checker.ts:1631
    pub(crate) fn no_enum_in(&mut self, element: &Ty, at: Offset) {
        todo!("checker.ts:1631 noEnumIn")
    }

    // checker.ts:1644
    pub(crate) fn types_declared(&mut self) {
        todo!("checker.ts:1644 typesDeclared")
    }

    // checker.ts:1664
    pub(crate) fn add_literal(&mut self, id: Offset, expr: &Expr, serialization_type: &Ty) {
        todo!("checker.ts:1664 addLiteral")
    }

    // checker.ts:1681
    pub(crate) fn settle_literals(&mut self) {
        todo!("checker.ts:1681 settleLiterals")
    }

    // checker.ts:1700
    pub(crate) fn place_inferred_strings(&mut self) {
        todo!("checker.ts:1700 placeInferredStrings")
    }

    // checker.ts:1717
    pub(crate) fn literal_leaves(&mut self, expr: &Expr, leaves: &mut Vec<Expr>) {
        todo!("checker.ts:1717 literalLeaves")
    }

    // checker.ts:1769
    pub(crate) fn check_module(&mut self, module: &Module) {
        todo!("checker.ts:1769 checkModule")
    }

    // checker.ts:1819
    pub(crate) fn record_def_uses(&mut self, module: &Module) {
        todo!("checker.ts:1819 recordDefUses")
    }

    // checker.ts:1842
    pub(crate) fn settle_guesses(&mut self) {
        todo!("checker.ts:1842 settleGuesses")
    }

    // checker.ts:1855
    pub(crate) fn pre_register_types(&mut self, decl: &Declaration) {
        todo!("checker.ts:1855 preRegisterTypes")
    }

    // checker.ts:1891
    pub(crate) fn collect_declaration(&mut self, decl: &Declaration) {
        todo!("checker.ts:1891 collectDeclaration")
    }

    // checker.ts:1929
    pub(crate) fn collect_memory(&mut self, at: Offset) {
        todo!("checker.ts:1929 collectMemory")
    }

    // checker.ts:1941
    pub(crate) fn declared_first(&mut self, name: &str, found: &Sym) -> String {
        todo!("checker.ts:1941 declaredFirst")
    }

    // checker.ts:1967
    pub(crate) fn shown_file(&mut self, path: &str) -> String {
        todo!("checker.ts:1967 shownFile")
    }

    // checker.ts:1972
    pub(crate) fn first_of(&mut self, sym: &Sym) -> Sym {
        todo!("checker.ts:1972 firstOf")
    }

    // checker.ts:1979
    pub(crate) fn clashed(&mut self, sym: &Sym, existing: Option<&Sym>, refused: bool) {
        todo!("checker.ts:1979 clashed")
    }

    // checker.ts:1991
    pub(crate) fn first_declared(&mut self, offset: Offset, file: Option<&str>) -> String {
        todo!("checker.ts:1991 firstDeclared")
    }

    // checker.ts:1999
    pub(crate) fn collect_import(&mut self, decl: &P<ImportDecl>, in_test: bool) {
        todo!("checker.ts:1999 collectImport")
    }

    // checker.ts:2133
    pub(crate) fn type_names_used_in(&mut self, signature: &P<FuncSignature>) {
        todo!("checker.ts:2133 typeNamesUsedIn")
    }

    // checker.ts:2172
    pub(crate) fn import_generic(&mut self, name: &str, exported: &Sym, offset: Offset) {
        todo!("checker.ts:2172 importGeneric")
    }

    // checker.ts:2187
    pub(crate) fn import_signature(&mut self, name: &str, imported: &P<ImportFunc>) {
        todo!("checker.ts:2187 importSignature")
    }

    // checker.ts:2210
    pub(crate) fn import_type_func(&mut self, decl: &P<ImportDecl>, item: &P<ImportItem>, imported: &P<ImportTypeFunc>, dep_exports: Option<&Rc<IndexMap<Str, Sym>>>) {
        todo!("checker.ts:2210 importTypeFunc")
    }

    // checker.ts:2244
    pub(crate) fn unknown_type_func(&mut self, imported: &P<ImportTypeFunc>, at: Offset) {
        todo!("checker.ts:2244 unknownTypeFunc")
    }

    // checker.ts:2255
    pub(crate) fn exports_of(&mut self, decl: &P<ImportDecl>) -> Option<Rc<IndexMap<Str, Sym>>> {
        todo!("checker.ts:2255 exportsOf")
    }

    // checker.ts:2260
    pub(crate) fn collect_export(&mut self, decl: &P<ExportDecl>) {
        todo!("checker.ts:2260 collectExport")
    }

    // checker.ts:2282
    pub(crate) fn taken_by_generic(&mut self, name: &str, offset: Offset) -> bool {
        todo!("checker.ts:2282 takenByGeneric")
    }

    // checker.ts:2322
    pub(crate) fn local_name_at(&mut self, decl: &P<ImportFunc>) -> Option<Offset> {
        todo!("checker.ts:2322 localNameAt")
    }

    // checker.ts:2328
    pub(crate) fn taken_by_another(&mut self, name: &str, offset: Offset, kind: NameKind, in_test: bool, is_import: bool) -> bool {
        todo!("checker.ts:2328 takenByAnother")
    }

    // checker.ts:2347
    pub(crate) fn collect_func(&mut self, decl: &P<FuncDecl>, in_test: bool) {
        todo!("checker.ts:2347 collectFunc")
    }

    // checker.ts:2375
    pub(crate) fn keep_own(&mut self, decl: &FuncLike, exported: Option<&Sym>) {
        todo!("checker.ts:2375 keepOwn")
    }

    // checker.ts:2410
    pub(crate) fn def_named_fields(&mut self, decl: &P<FuncDecl>) -> Vec<Said> {
        todo!("checker.ts:2410 defNamedFields")
    }

    // checker.ts:2425
    pub(crate) fn def_named_field(&mut self, field: &P<Field>) -> Option<DefNamedField> {
        todo!("checker.ts:2425 defNamedField")
    }

    // checker.ts:2444
    pub(crate) fn declare_func(&mut self, decl: &FuncLike, name: &str, sym: &Sym, in_test: bool, origin: Option<&str>) {
        todo!("checker.ts:2444 declareFunc")
    }

    // checker.ts:2492
    pub(crate) fn replaces_builtin(&mut self, name: &str, offset: Offset) {
        todo!("checker.ts:2492 replacesBuiltin")
    }

    // checker.ts:2501
    pub(crate) fn shared_by_module(&mut self, name: &str, offset: Offset) -> bool {
        todo!("checker.ts:2501 sharedByModule")
    }

    // checker.ts:2512
    pub(crate) fn func_type(&mut self, known: &str) -> Option<Ty> {
        todo!("checker.ts:2512 funcType")
    }

    // checker.ts:2520
    pub(crate) fn check_overloads(&mut self) {
        todo!("checker.ts:2520 checkOverloads")
    }

    // checker.ts:2542
    pub(crate) fn check_export_names(&mut self, module: &Module) {
        todo!("checker.ts:2542 checkExportNames")
    }

    // checker.ts:2581
    pub(crate) fn check_test_names(&mut self, module: &Module) {
        todo!("checker.ts:2581 checkTestNames")
    }

    // checker.ts:2613
    pub(crate) fn check_capitalised_names(&mut self, module: &Module) {
        todo!("checker.ts:2613 checkCapitalisedNames")
    }

    // checker.ts:2653
    pub(crate) fn name_at(&mut self, offset: Offset) -> Offset {
        todo!("checker.ts:2653 nameAt")
    }

    // checker.ts:2662
    pub(crate) fn collect_enum_decl(&mut self, decl: &P<EnumDecl>) {
        todo!("checker.ts:2662 collectEnumDecl")
    }

    // checker.ts:2728
    pub(crate) fn check_payloads(&mut self) {
        todo!("checker.ts:2728 checkPayloads")
    }

    // checker.ts:2744
    pub(crate) fn collect_type_decl(&mut self, decl: &P<TypeDecl>) {
        todo!("checker.ts:2744 collectTypeDecl")
    }

    // checker.ts:2784
    pub(crate) fn recount_grown_types(&mut self) {
        todo!("checker.ts:2784 recountGrownTypes")
    }

    // checker.ts:2795
    pub(crate) fn limit_type_parts(&mut self, names: &[Str]) {
        todo!("checker.ts:2795 limitTypeParts")
    }

    // checker.ts:2819
    pub(crate) fn report_too_large_types(&mut self) {
        todo!("checker.ts:2819 reportTooLargeTypes")
    }

    // checker.ts:2828
    pub(crate) fn resolve_forward_refs(&mut self) {
        todo!("checker.ts:2828 resolveForwardRefs")
    }

    // checker.ts:2849
    pub(crate) fn resolve_forward_refs_in_type(&mut self, t: &Ty, made: &mut TyMap<Ty>) -> Ty {
        todo!("checker.ts:2849 resolveForwardRefsInType")
    }

    // checker.ts:2857
    pub(crate) fn resolve_forward_refs_once(&mut self, t: &Ty, made: &mut TyMap<Ty>) -> Ty {
        todo!("checker.ts:2857 resolveForwardRefsOnce")
    }

    // checker.ts:2899
    pub(crate) fn collect_def(&mut self, decl: &P<DefDecl>) {
        todo!("checker.ts:2899 collectDef")
    }

    // checker.ts:2955
    pub(crate) fn collect_data(&mut self, decl: &P<DataDecl>) {
        todo!("checker.ts:2955 collectData")
    }

    // checker.ts:3110
    pub(crate) fn require_constants(&mut self, name: &str, literal: &Expr) {
        todo!("checker.ts:3110 requireConstants")
    }

    // checker.ts:3122
    pub(crate) fn extract_data_literal(&mut self, expr: &Expr, inferred_type: &Ty, declared_type: Option<&Ty>) -> Option<DataLiteral> {
        todo!("checker.ts:3122 extractDataLiteral")
    }

    // checker.ts:3280
    pub(crate) fn check_mutability(&mut self, target: &LValue, offset: Offset) {
        todo!("checker.ts:3280 checkMutability")
    }

    // checker.ts:3298
    pub(crate) fn find_write_pointer_type(&mut self, target: &LValue) -> Option<Ty> {
        todo!("checker.ts:3298 findWritePointerType")
    }

    // checker.ts:3337
    pub(crate) fn expr_has_mut(&mut self, expr: &Expr) -> bool {
        todo!("checker.ts:3337 exprHasMut")
    }

    // checker.ts:3348
    pub(crate) fn check_data_literal_parts(&mut self, expr: &Expr, expected: &Ty, arr_type: &Ty, prefix: &str) {
        todo!("checker.ts:3348 checkDataLiteralParts")
    }

    // checker.ts:3469
    pub(crate) fn require_mut_literal(&mut self, expr: &Expr, expected: &Ty, prefix: &str) {
        todo!("checker.ts:3469 requireMutLiteral")
    }
}
