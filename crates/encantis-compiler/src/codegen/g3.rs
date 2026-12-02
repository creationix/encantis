//! codegen.ts 3948–5764: functions, host entries, locals, modules, test
//! builds, imports, globals, exports, programs. See `mod.rs` for the rules.
//! Ported in `mod.rs` and not here: `func_to_wat`, `memory_holds`,
//! `MUL_HI_WAT`, `program_to_wat_with_tests`, and the public `module_to_wat`
//! and `program_to_wat`, which run `module_wat` and `program_wat` below.
//!
//! The functions that return a `Result` are the ones a `NestingLimitError`
//! passes through, or that refuse a module as a whole (see `mod.rs`).

#![allow(dead_code, unused_variables, unused_imports)]

use super::*;

// === Function Codegen ===

// codegen.ts:3971
/// `name_map`: `None` for a new, empty one. `extra_symbols` may be the
/// module's own table (`Rc::ptr_eq` with `check.symbols`): then there is
/// nothing to copy.
pub(crate) fn func_to_wat_once(
    decl: &P<ast::FuncDecl>,
    check: &ModuleCheck,
    literal_refs: &LiteralRefs,
    name_map: Option<&NameMap>,
    wat_name: Option<&str>,
    extra_symbols: Option<&SymbolTable>,
    data_section_size: Option<u64>,
    exported: bool,
    shallow: bool,
) -> String {
    todo!("codegen.ts:3971 funcToWatOnce")
}

// codegen.ts:4111
// The nested functions a function or a test declares, in the order they are
// declared, each followed by its own (N20): after the function that
// declares them.
pub(crate) fn nested_to_wat(
    owner: &FrameOwner,
    check: &ModuleCheck,
    literal_refs: &LiteralRefs,
    name_map: Option<&NameMap>,
    data_section_size: Option<u64>,
    extra_symbols: Option<&SymbolTable>,
) -> Result<Vec<String>, CodegenError> {
    todo!("codegen.ts:4111 nestedToWat")
}

// codegen.ts:4139
/// `unchecked` writes the function without its entry checks, when asked.
pub(crate) fn host_entry<'e>(
    decl: &P<ast::FuncDecl>,
    check: &ModuleCheck,
    wat_name: &str,
    at: usize,
    unchecked: Box<dyn FnMut() -> Result<String, CodegenError> + 'e>,
) -> Option<HostEntry<'e>> {
    todo!("codegen.ts:4139 hostEntry")
}

// codegen.ts:4158
// Gives each exported function the module also calls its wrapper (see
// host_entry), once every function that could call it is in `parts`.
pub(crate) fn route_host_entries(parts: &mut Vec<String>, entries: &mut [HostEntry]) -> Result<(), CodegenError> {
    todo!("codegen.ts:4158 routeHostEntries")
}

// codegen.ts:4173
// The functions a module exports to the host, whose parameters come in from
// outside
/// By `FuncDecl`.
pub(crate) fn host_exports(module: &ast::Module) -> HashSet<NodeId> {
    todo!("codegen.ts:4173 hostExports")
}

// codegen.ts:4190
// With `test_names`, the WAT names of what the tests import (by
// `ImportItem`), the globals the tests import are checked too.
pub(crate) fn host_global_checks(module: &ast::Module, ctx: &mut CodegenContext, test_names: Option<&HashMap<NodeId, String>>) -> Vec<HostGlobalCheck> {
    todo!("codegen.ts:4190 hostGlobalChecks")
}

// codegen.ts:4216
pub(crate) fn host_globals_start(checks: &[HostGlobalCheck]) -> Vec<String> {
    todo!("codegen.ts:4216 hostGlobalsStart")
}

// codegen.ts:4242
/// `claimed`: TypeScript takes `ctx: Pick<CodegenContext, 'claimed'>`, which
/// is `&mut ctx.claimed`, or a map of its own (`importItemToWat`).
/// `locals`: `None` for `null`. TypeScript's defaults: `plain_if_one =
/// false`, `kind = ''`.
pub(crate) fn claim_locals(claimed: &mut HashMap<String, String>, name: &str, ty: &Ty, locals: Option<&mut Vec<LocalDecl>>, plain_if_one: bool, kind: &str) -> Vec<String> {
    todo!("codegen.ts:4242 claimLocals")
}

// codegen.ts:4276
// Gives each of `names` that an earlier one has already the first name
// `candidate(i, k)` offers, for k from n + 1 on, that is free: that none of
// `names` has, and that the candidate does not refuse (None).
pub(crate) fn apart(names: &mut [String], n: usize, candidate: &mut dyn FnMut(usize, usize) -> Option<String>) {
    todo!("codegen.ts:4276 apart")
}

// codegen.ts:4296
// Compiles `emit` with `name` standing for the locals of a binding that only
// a branch sees, and the name as it was outside.
pub(crate) fn with_binding<'a, T>(ctx: &mut CodegenContext<'a>, name: &str, names: Option<&[String]>, emit: &mut dyn FnMut(&mut CodegenContext<'a>) -> T) -> T {
    todo!("codegen.ts:4296 withBinding")
}

// codegen.ts:4310
// Local declarations, leaving out compiler scratch locals (named __...) that
// the code never uses.
pub(crate) fn declare_used_locals(locals: &[LocalDecl], code: &str, sep: &str) -> String {
    todo!("codegen.ts:4310 declareUsedLocals")
}

// codegen.ts:4323
pub(crate) fn collect_locals(body: &FuncBody, ctx: &mut CodegenContext, check: &ModuleCheck) -> Vec<LocalDecl> {
    todo!("codegen.ts:4323 collectLocals")
}

// === Module Codegen ===

// codegen.ts:4625
pub(crate) fn label_data_entries(module: &ast::Module, check: &ModuleCheck, data_builder: &mut DataSectionBuilder, literal_refs: &IndexMap<Offset, DataRef>) {
    todo!("codegen.ts:4625 labelDataEntries")
}

// codegen.ts:4664
/// The body of `moduleToWat`: `mod.rs`'s `module_to_wat` runs it. Makes the
/// module's `ModuleCheck`, once. Its two `throw`s, `memory_holds` and a
/// literal that cannot be laid out are `Err(CodegenError::Other(..))`.
pub(crate) fn module_wat(module: &Rc<ast::Module>, check_result: &TypeCheckResult) -> Result<String, CodegenError> {
    todo!("codegen.ts:4664 moduleToWat")
}

// codegen.ts:4773
/// `left`: the instances left out of the build (see untested_instances);
/// `None` for TypeScript's default, none.
pub(crate) fn funcs_in_order(decls: &[ast::Declaration], check: &ModuleCheck, left: Option<&IndexSet<Str>>) -> Vec<P<ast::FuncDecl>> {
    todo!("codegen.ts:4773 funcsInOrder")
}

// codegen.ts:4802
/// By path, the names of the instances left out. TypeScript's default:
/// `without_tests = false`. A set of instances is by `InstanceInfo::key()`.
pub(crate) fn untested_instances(check_results: &ProgramChecks, tested: &IndexSet<Str>, without_tests: bool) -> IndexMap<Str, Rc<IndexSet<Str>>> {
    todo!("codegen.ts:4802 untestedInstances")
}

// codegen.ts:4826
// What becomes of each literal of a module in a build, by its id.
pub(crate) fn literal_fates<'a>(
    module: Option<&Rc<ast::Module>>,
    result: &ModuleCheck<'a>,
    left: Option<Rc<IndexSet<Str>>>,
    tested: bool,
    test_build: bool,
    check_results: &ProgramChecks<'a>,
) -> Box<dyn Fn(Offset) -> LiteralFate + 'a> {
    todo!("codegen.ts:4826 literalFates")
}

// codegen.ts:4853
// The instances of a module that a build without tests leaves out: those
// only tests, and modules only tests import, ask for
/// Kept in `check_results.without_tests` (TypeScript's `withoutTestsCache`),
/// by `result.result as *const TypeCheckResult`.
pub(crate) fn untested_instance_set(check_results: &ProgramChecks, result: &ModuleCheck) -> Rc<IndexSet<Str>> {
    todo!("codegen.ts:4853 untestedInstanceSet")
}

// codegen.ts:4866
pub(crate) fn is_generic_export(decl: &P<ast::ExportDecl>) -> bool {
    todo!("codegen.ts:4866 isGenericExport")
}

// codegen.ts:4870
pub(crate) fn tidy_raw_wat(wat: &str) -> String {
    todo!("codegen.ts:4870 tidyRawWat")
}

// codegen.ts:4885
pub(crate) fn uses_memory(check: &ModuleCheck) -> bool {
    todo!("codegen.ts:4885 usesMemory")
}

// codegen.ts:4924
/// `source_import_names(decl, path)`: what each item of an import from
/// another source module is in the WAT, in the order of the items it found
/// (TypeScript's `Map<AST.ImportItem, string>`, which is only walked).
/// `globals` is the program's (`ProgramChecks::globals`), which it adds to.
pub(crate) fn test_build_names(
    tested: &IndexSet<Str>,
    modules: &IndexMap<String, LoadedModule>,
    check_results: &ProgramChecks,
    source_import_names: &mut dyn FnMut(&P<ast::ImportDecl>, &str) -> Vec<(P<ast::ImportItem>, String)>,
    globals: &GlobalNames,
    prefix: &mut dyn FnMut(&str) -> String,
) -> TestBuildNames {
    todo!("codegen.ts:4924 testBuildNames")
}

// codegen.ts:4967
// The name a test knows what an import imports by
pub(crate) fn imported_as(item: &P<ast::ImportItem>) -> Option<Str> {
    todo!("codegen.ts:4967 importedAs")
}

// codegen.ts:4974
// A test's function and what it declares, named as test_build_names says.
pub(crate) fn emit_test_decl(
    decl: &P<ast::TestDecl>,
    ctx: &mut CodegenContext,
    check: &ModuleCheck,
    literal_refs: &LiteralRefs,
    names: &TestBuildNames,
    parts: &mut Vec<String>,
) -> Result<(), CodegenError> {
    todo!("codegen.ts:4974 emitTestDecl")
}

// codegen.ts:5087
pub(crate) fn collect_test_locals(stmts: &[Statement], ctx: &mut CodegenContext, check: &ModuleCheck) -> Vec<LocalDecl> {
    todo!("codegen.ts:5087 collectTestLocals")
}

// codegen.ts:5096
pub(crate) fn has_memory_decl(module: &ast::Module) -> bool {
    todo!("codegen.ts:5096 hasMemoryDecl")
}

// codegen.ts:5104
pub(crate) fn get_memory_decl(module: &ast::Module) -> Option<MemoryDeclInfo> {
    todo!("codegen.ts:5104 getMemoryDecl")
}

// codegen.ts:5118
// `wat_name`: the name in the WAT, where it is not the name the module knows
// the import by (an import a test declares).
pub(crate) fn import_item_to_wat(module_name: &str, item: &P<ast::ImportItem>, ctx: &mut CodegenContext, wat_name: Option<&str>) -> String {
    todo!("codegen.ts:5118 importItemToWat")
}

// codegen.ts:5193
// A global is one wasm global per wasm value of its type: a slice, struct or
// wide integer global is several, each with its part of the initializer.
pub(crate) fn global_to_wat(decl: &P<ast::GlobalDecl>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:5193 globalToWat")
}

// codegen.ts:5213
// A constant's value as an instruction of a type held in one wasm value, or
// as the i64 parts of a wide integer, least significant first.
pub(crate) fn constant_to_wat(value: &ComptimeValue, ty: &Ty) -> Option<String> {
    todo!("codegen.ts:5213 constantToWat")
}

// codegen.ts:5234
pub(crate) fn export_to_wat(decl: &P<ast::ExportDecl>, ctx: &mut CodegenContext) -> String {
    todo!("codegen.ts:5234 exportToWat")
}

// codegen.ts:5262
/// `global destructuring is not supported yet` is `refuse`d (see `mod.rs`):
/// give back an empty name.
pub(crate) fn pattern_ident(pattern: &Pattern) -> String {
    todo!("codegen.ts:5262 patternIdent")
}

// codegen.ts:5268
// Helper to convert AST type to resolved type (simplified)
pub(crate) fn resolve_ast_type(ty: &Type) -> Ty {
    todo!("codegen.ts:5268 resolveAstType")
}

// codegen.ts:5330
pub(crate) fn type_to_fields(t: &Ty) -> Vec<ResolvedField> {
    todo!("codegen.ts:5330 typeToFields")
}

// === Multi-module Codegen ===

// codegen.ts:5340
/// `basename(filePath, '.ents')`, with what is no letter, digit or `_` as `_`
pub(crate) fn module_prefix(file_path: &str) -> String {
    todo!("codegen.ts:5340 modulePrefix")
}

// codegen.ts:5347
// A name an import or an export gives, as a WAT string: printable ASCII as it
// is, and a quote, a backslash and each byte of anything else as \hh
pub(crate) fn wat_string(text: &str) -> String {
    todo!("codegen.ts:5347 watString")
}

// codegen.ts:5362
pub(crate) fn unnamed_import_wat(known: &str) -> String {
    todo!("codegen.ts:5362 unnamedImportWat")
}

// codegen.ts:5373
pub(crate) fn unnamed_import_name(item: &P<ast::ImportItem>, func_names: Option<&NodeMap<FuncLike, Str>>, prefix: &str) -> Option<String> {
    todo!("codegen.ts:5373 unnamedImportName")
}

// codegen.ts:5385
/// The body of `programToWat`: `mod.rs`'s `program_to_wat` runs it. Makes
/// the program's `ProgramChecks`, once (`ProgramChecks::new`), and reads
/// every `checkResults.get(path)` from it. "Multiple memory declarations",
/// `memory_holds` and a literal that cannot be laid out are
/// `Err(CodegenError::Other(..))`.
pub(crate) fn program_wat(
    modules: &IndexMap<String, LoadedModule>,
    check_results: &IndexMap<Str, TypeCheckResult>,
    entry_path: &str,
    options: &mut ProgramOptions,
) -> Result<String, CodegenError> {
    todo!("codegen.ts:5385 programToWat")
}
