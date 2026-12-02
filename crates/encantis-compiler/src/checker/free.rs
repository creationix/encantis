//! checker.ts lines 12704–15510: the free functions and constants after
//! the class, in its order. See `checker/mod.rs` for the rules.
//!
//! A function with a body here is ported; the others are stubs.

#![allow(dead_code, unused_variables, unused_imports, clippy::too_many_arguments)]

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use indexmap::{IndexMap, IndexSet};
use num_bigint::BigInt;

use super::*;
use crate::ast::*;
use crate::ast_any::{AnyNode, ExprOrType};
use crate::types::*;

// checker.ts:12704
/// The names of the builtin functions
pub const BUILTIN_NAMES: &[&str] = &[
    "memzero", "memset", "memcpy",
    "sqrt", "ceil", "floor", "trunc", "nearest", "copysign",
    "min", "max", "abs",
    "clz", "ctz", "popcnt",
    "sizeof", "mul_hi",
];

// checker.ts:12716
pub(crate) fn type_of_symbol(sym: Option<&Sym>) -> Option<Ty> {
    sym.and_then(|sym| sym.ty())
}

// checker.ts:12722
pub(crate) fn is_generic_signature(signature: &P<FuncSignature>) -> bool {
    match &signature.input {
        Type::Composite(input) => input.fields.iter().any(|f| f.comptime || matches!(f.ty, Type::TypeType(_))),
        _ => false,
    }
}

// checker.ts:12727
pub fn is_generic_decl(decl: &P<FuncDecl>) -> bool {
    is_generic_signature(&decl.signature)
}

// checker.ts:12731
pub(crate) fn generic_params(decl: &P<FuncDecl>) -> Vec<P<Field>> {
    match &decl.signature.input {
        Type::Composite(input) => input.fields.clone(),
        _ => Vec::new(),
    }
}

// checker.ts:12735
pub(crate) fn is_type_param(param: &P<Field>) -> bool {
    param.comptime && matches!(param.ty, Type::TypeType(_))
}

// checker.ts:12741
thread_local! {
    // The comptime parameters of an integer type, `comptime n: u32`, as the
    // checker found them where their generic is declared (comptimeParamProblem).
    // TypeScript: a WeakSet<AST.Field>; here the ids of the fields, kept for
    // the life of the thread (an id is never given twice).
    static VALUE_PARAMS: RefCell<HashSet<NodeId>> = RefCell::new(HashSet::new());
}

/// TypeScript `VALUE_PARAMS.add(param)`
pub(crate) fn mark_value_param(param: &P<Field>) {
    VALUE_PARAMS.with(|v| v.borrow_mut().insert(param.id));
}

// checker.ts:12743
pub(crate) fn is_value_param(param: &P<Field>) -> bool {
    param.comptime && VALUE_PARAMS.with(|v| v.borrow().contains(&param.id))
}

// checker.ts:12750
pub(crate) fn is_inferable(param: &P<Field>) -> bool {
    is_type_param(param) || is_value_param(param)
}

// checker.ts:12754
pub(crate) const INTEGER_NAMES: &[&str] = &["i8", "i16", "i32", "i64", "i128", "i256", "i512", "u8", "u16", "u32", "u64", "u128", "u256", "u512"];

// checker.ts:12758
pub(crate) fn comptime_args_text(types: usize, values: usize, det: &str) -> String {
    todo!("checker.ts:12758 comptimeArgsText")
}

// checker.ts:12767
pub(crate) struct LengthUse {
    pub alone: bool,
    pub length: Option<Expr>,
    pub applied: Option<P<TypeApply>>,
}

// checker.ts:12768
pub(crate) fn length_uses(ty: &Type, name: &str, expand: Option<&mut ExpandTypeApply<'_>>, applied: Option<&P<TypeApply>>, expanding: &[Str]) -> Vec<LengthUse> {
    todo!("checker.ts:12768 lengthUses")
}

// checker.ts:12796
pub(crate) fn literal_count(expr: &Expr, evaluate: &mut dyn FnMut(&Expr) -> Option<ComptimeValue>) -> Option<BigInt> {
    todo!("checker.ts:12796 literalCount")
}

// checker.ts:12805
pub(crate) fn has_no_length(ty: &Ty) -> bool {
    todo!("checker.ts:12805 hasNoLength")
}

// checker.ts:12812
pub(crate) fn lower_first(name: &str) -> String {
    todo!("checker.ts:12812 lowerFirst")
}

// checker.ts:12821
pub(crate) fn receiver_slot(decl: &P<FuncDecl>, arg_count: usize) -> usize {
    let params = generic_params(decl);
    let written: Vec<&P<Field>> = if arg_count == params.len() { params.iter().collect() } else { params.iter().filter(|p| !is_inferable(p)).collect() };
    written.iter().position(|p| !p.comptime).unwrap_or(0)
}

// checker.ts:12830
pub(crate) fn has_member(ty: &Ty, name: &str) -> bool {
    todo!("checker.ts:12830 hasMember")
}

// checker.ts:12849
pub(crate) fn cast_text(e: &Expr) -> Option<String> {
    todo!("checker.ts:12849 castText")
}

// checker.ts:12860
pub(crate) fn expr_text(expr: &Expr) -> Option<String> {
    todo!("checker.ts:12860 exprText")
}

// checker.ts:12892
/// TypeScript `(call: AST.CallExpr) => AST.Type | null | undefined`:
/// `None` for undefined, `Some(None)` for null
pub(crate) type ApplyOf<'a> = dyn FnMut(&P<CallExpr>) -> Option<Option<Type>> + 'a;

// checker.ts:12895
pub(crate) fn length_text(expr: &Expr) -> String {
    todo!("checker.ts:12895 lengthText")
}

// checker.ts:12921
pub(crate) fn type_of_arg(expr: &Expr, apply: Option<&mut ApplyOf<'_>>, is_variant: Option<&mut dyn FnMut(&str) -> bool>) -> Option<Type> {
    todo!("checker.ts:12921 typeOfArg")
}

// checker.ts:12974
pub(crate) fn type_uses(node: &AnyNode, found: &mut Vec<TypeUse>) {
    todo!("checker.ts:12974 typeUses")
}

// checker.ts:12986
pub(crate) fn type_applications(node: &AnyNode) -> Vec<P<TypeApply>> {
    todo!("checker.ts:12986 typeApplications")
}

// checker.ts:12991
pub(crate) fn type_func_form(decl: &P<TypeFuncDecl>) -> String {
    todo!("checker.ts:12991 typeFuncForm")
}

// checker.ts:12996
pub fn type_text(ty: &Type) -> String {
    todo!("checker.ts:12996 typeText")
}

// checker.ts:13039
pub fn shown_type_text(ty: &Type) -> String {
    todo!("checker.ts:13039 shownTypeText")
}

// checker.ts:13072
pub(crate) fn signature_text(ty: &Ty) -> String {
    todo!("checker.ts:13072 signatureText")
}

// checker.ts:13085
pub(crate) fn same_signature(wanted: &Ty, given: &Ty) -> bool {
    todo!("checker.ts:13085 sameSignature")
}

// checker.ts:13100
pub(crate) fn by_field_names(param: &Ty, arg: &Ty) -> Ty {
    todo!("checker.ts:13100 byFieldNames")
}

// checker.ts:13115
pub(crate) fn laid_literal(expr: &Expr, param: &Ty, ty: &Ty) -> Ty {
    todo!("checker.ts:13115 laidLiteral")
}

// checker.ts:13144
pub(crate) fn literals_as(param: &Ty, arg: &Ty) -> Ty {
    todo!("checker.ts:13144 literalsAs")
}

// checker.ts:13159
pub(crate) fn unresolved(ty: &Ty) -> bool {
    todo!("checker.ts:13159 unresolved")
}

// checker.ts:13170
pub(crate) fn unresolved_kind(ty: &Ty) -> bool {
    todo!("checker.ts:13170 unresolvedKind")
}

// checker.ts:13183
pub(crate) fn fill_refused(from: &Ty, to: &Ty) -> Ty {
    todo!("checker.ts:13183 fillRefused")
}

// checker.ts:13216
pub(crate) fn refused_shape(types: &[Ty]) -> Option<Ty> {
    todo!("checker.ts:13216 refusedShape")
}

// checker.ts:13235
pub(crate) fn is_f32(ty: Option<&Ty>) -> bool {
    todo!("checker.ts:13235 isF32")
}

// checker.ts:13242
pub(crate) fn points_to_refused(ty: &Ty) -> bool {
    todo!("checker.ts:13242 pointsToRefused")
}

// checker.ts:13250
pub(crate) fn holds_refused(ty: &Ty) -> bool {
    todo!("checker.ts:13250 holdsRefused")
}

// checker.ts:13259
pub(crate) fn only_constants(ty: &Ty) -> bool {
    todo!("checker.ts:13259 onlyConstants")
}

// checker.ts:13268
pub(crate) fn has_own_type(ty: &Ty) -> bool {
    todo!("checker.ts:13268 hasOwnType")
}

// checker.ts:13293
pub(crate) fn is_unit(ty: &Ty) -> bool {
    todo!("checker.ts:13293 isUnit")
}

// checker.ts:13302
pub(crate) fn plain(ty: &Ty) -> Ty {
    todo!("checker.ts:13302 plain")
}

// checker.ts:13335
pub(crate) fn without_ranges(ty: &Ty) -> Ty {
    todo!("checker.ts:13335 withoutRanges")
}

// checker.ts:13344
pub(crate) fn too_large(name: &str) -> String {
    todo!("checker.ts:13344 tooLarge")
}

// checker.ts:13349
pub(crate) fn type_names_in(ty: &Ty, found: &mut Vec<Str>) {
    todo!("checker.ts:13349 typeNamesIn")
}

// checker.ts:13375
pub(crate) fn contains_by_value(ty: &Ty, refs: &[Ty], seen: &mut TySet) -> bool {
    todo!("checker.ts:13375 containsByValue")
}

// checker.ts:13398
pub(crate) fn unresolved_name(ty: &Ty, inside: &[Str]) -> Option<String> {
    todo!("checker.ts:13398 unresolvedName")
}

// checker.ts:13427
pub(crate) fn mentions_unbound(ty: &Type, type_params: &[Str], bound: &IndexMap<Str, Ty>, expand: Option<&mut ExpandTypeApply<'_>>, expanding: &[Str]) -> bool {
    todo!("checker.ts:13427 mentionsUnbound")
}

// checker.ts:13467
pub(crate) fn signature_lengths(node: &AnyNode, found: &mut Vec<Expr>) {
    todo!("checker.ts:13467 signatureLengths")
}

// checker.ts:13482
pub(crate) fn length_name(ty: &P<IndexedType>) -> Option<String> {
    todo!("checker.ts:13482 lengthName")
}

// checker.ts:13490
/// TypeScript `(applied: AST.TypeApply) => AST.Type | null`
pub(crate) type ExpandTypeApply<'a> = dyn FnMut(&P<TypeApply>) -> Option<Type> + 'a;

// checker.ts:13496
pub(crate) fn match_type(pattern: &Type, actual: &Ty, type_params: &[Str], bound: &mut IndexMap<Str, Ty>, value: bool, expand: Option<&mut ExpandTypeApply<'_>>, expanding: &[Str]) {
    todo!("checker.ts:13496 matchType")
}

// checker.ts:13591
pub(crate) fn bind_types(of: &P<FuncDecl>, params: &[P<Field>], values: &[ComptimeValue], delta: Offset, signature_only: bool) -> P<FuncDecl> {
    let mut bound: IndexMap<Str, Ty> = IndexMap::new();
    for (p, value) in params.iter().zip(values) {
        let ident = p.ident.clone().unwrap_or_else(|| Str::from(""));
        match value {
            ComptimeValue::Type { ty } => {
                bound.insert(ident, ty.clone());
            }
            ComptimeValue::Int { value } => {
                bound.insert(ident, comptime_int(value.clone(), false));
            }
            _ => {}
        }
    }
    let mut subst = bound_subst(&bound);
    // part: { ...of, signature: cloneAst(of.signature, delta, subst) }, the
    // generic's own body and span
    let decl = if signature_only {
        Rc::new(FuncDecl {
            id: fresh_id(),
            span: of.span,
            inline: of.inline,
            ident: of.ident.clone(),
            ident_span: of.ident_span,
            signature: clone_signature(&of.signature, delta, &mut subst, None),
            body: of.body.clone(),
        })
    } else {
        clone_func_decl(of, delta, &mut subst, None)
    };
    // input.fields = input.fields.filter((f) => !f.comptime): the copy's
    // parameter list is made again without them, the node it is
    let Type::Composite(input) = &decl.signature.input else { return decl };
    let input = Type::Composite(Rc::new(CompositeType {
        id: input.id,
        span: input.span,
        fields: input.fields.iter().filter(|f| !f.comptime).cloned().collect(),
    }));
    let signature = Rc::new(FuncSignature { id: decl.signature.id, span: decl.signature.span, input, output: decl.signature.output.clone() });
    Rc::new(FuncDecl { id: decl.id, span: decl.span, inline: decl.inline, ident: decl.ident.clone(), ident_span: decl.ident_span, signature, body: decl.body.clone() })
}

/// The declaration under another name: TypeScript `decl.ident = name`, which
/// instantiate does to the copy bindTypes made. The node it was (its id).
pub(crate) fn with_ident(decl: &P<FuncDecl>, ident: &str) -> P<FuncDecl> {
    Rc::new(FuncDecl {
        id: decl.id,
        span: decl.span,
        inline: decl.inline,
        ident: Some(Str::from(ident)),
        ident_span: decl.ident_span,
        signature: decl.signature.clone(),
        body: decl.body.clone(),
    })
}

// checker.ts:13607
/// The marks of a literal: TypeScript `{ mut?: boolean; dataId?: number }`.
/// A tuple has no `data_id`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LiteralMarks {
    pub mutable: bool,
    pub data_id: Option<Offset>,
}

// checker.ts:13608
pub(crate) fn literal_marks(node: &AnyNode, skip: &mut dyn FnMut(&P<CallExpr>) -> bool, found: &mut Vec<(Expr, LiteralMarks)>) {
    todo!("checker.ts:13608 literalMarks")
}

// checker.ts:13627
pub const TEST_EXPORT_PREFIX: &str = "test:";

/// An entry of `tests_to_run`
pub struct TestToRun {
    pub decl: P<TestDecl>,
    pub export_name: String,
    pub title: String,
}

// checker.ts:13636
pub fn tests_to_run(items: &[Declaration]) -> Vec<TestToRun> {
    fn visit(decl: &P<TestDecl>, path: &str, title: &str, found: &mut Vec<TestToRun>) {
        let own = match &decl.name {
            Some(name) if !name.is_empty() => {
                let joined = if path.is_empty() { name.to_string() } else { format!("{path}__{name}") };
                joined.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect()
            }
            _ => path.to_string(),
        };
        let own_title = match &decl.name {
            Some(name) if !name.is_empty() => {
                if title.is_empty() {
                    name.to_string()
                } else {
                    format!("{title} > {name}")
                }
            }
            _ => title.to_string(),
        };
        let mut nested = 0;
        for child in &decl.children {
            if let TestItem::Test(child) = child {
                nested += 1;
                visit(child, &own, &own_title, found);
            }
        }
        if nested == 0 && decl.name.as_ref().is_some_and(|n| !n.is_empty()) {
            found.push(TestToRun { decl: decl.clone(), export_name: format!("{TEST_EXPORT_PREFIX}{own}"), title: own_title });
        }
    }
    let mut found = Vec::new();
    for item in items {
        if let Declaration::Test(decl) = item {
            visit(decl, "", "", &mut found);
        }
    }
    found
}

// checker.ts:13652
pub(crate) fn shortened(text: &str, max: usize) -> String {
    todo!("checker.ts:13652 shortened")
}

// checker.ts:13670
pub fn test_ids(items: &[Declaration]) -> NodeMap<P<TestDecl>, Str> {
    fn visit(decl: &P<TestDecl>, ids: &mut NodeMap<P<TestDecl>, Str>) {
        let id = format!("__test{}", ids.len() + 1);
        ids.insert(decl, Str::from(id));
        for child in &decl.children {
            if let TestItem::Test(child) = child {
                visit(child, ids);
            }
        }
    }
    let mut ids = NodeMap::new();
    for item in items {
        if let Declaration::Test(decl) = item {
            visit(decl, &mut ids);
        }
    }
    ids
}

// checker.ts:13683
pub(crate) fn instance_name(generic: &str, key: &str, site: Option<&str>, taken: &mut dyn FnMut(&str) -> bool) -> String {
    let suffix = match site {
        None => ">".to_string(),
        Some(site) => format!(">@{site}"),
    };
    keyed_name(&format!("{generic}<"), key, &suffix, taken)
}

// checker.ts:13691
pub(crate) fn keyed_name(prefix: &str, key: &str, suffix: &str, taken: &mut dyn FnMut(&str) -> bool) -> String {
    todo!("checker.ts:13691 keyedName")
}

// checker.ts:13710
pub(crate) fn params_key(ty: &Ty) -> String {
    todo!("checker.ts:13710 paramsKey")
}

// checker.ts:13714
pub(crate) fn params_text(ty: &Ty) -> String {
    todo!("checker.ts:13714 paramsText")
}

// checker.ts:13720
pub fn declared_name(name: &str) -> String {
    // An import that cannot be called is known with a % first (callableName)
    let written = name.strip_prefix('%').unwrap_or(name);
    match written.find(':') {
        Some(cut) => written[..cut].to_string(),
        None => written.to_string(),
    }
}

// checker.ts:13731
pub(crate) fn spelled_alike(module: &str) -> String {
    todo!("checker.ts:13731 spelledAlike")
}

// checker.ts:13739
pub fn is_callable_name(name: &str) -> bool {
    todo!("checker.ts:13739 isCallableName")
}

// checker.ts:13747
pub fn callable_name(item: &P<ImportItem>) -> String {
    todo!("checker.ts:13747 callableName")
}

// checker.ts:13753
pub(crate) fn literal_text(grouped: &Expr) -> Option<String> {
    todo!("checker.ts:13753 literalText")
}

// checker.ts:13766
thread_local! {
    // TypeScript: a WeakMap<AST.FuncDecl | AST.TypeFuncDecl, Set<string>>, a
    // cache; here by the declaration's id, kept for the life of the thread.
    static DECLARED_NAMES: RefCell<HashMap<NodeId, Rc<IndexSet<Str>>>> = RefCell::new(HashMap::new());
}

// checker.ts:13767
pub fn local_names(decl: &P<FuncDecl>) -> Rc<IndexSet<Str>> {
    todo!("checker.ts:13767 localNames")
}

// checker.ts:13781
pub fn generic_declaring(module: &Module, offset: Offset, name: &str) -> Option<GenericDecl> {
    todo!("checker.ts:13781 genericDeclaring")
}

// checker.ts:13803
pub fn read_as_module_name(check: &TypeCheckResult, offset: Offset) -> bool {
    todo!("checker.ts:13803 readAsModuleName")
}

// checker.ts:13818
pub fn field_named_at(module: &Module, offset: Offset) -> bool {
    todo!("checker.ts:13818 fieldNamedAt")
}

// checker.ts:13860
pub(crate) fn arrays_of_other_lengths_as_slices(types: &[Ty]) -> Vec<Ty> {
    todo!("checker.ts:13860 arraysOfOtherLengthsAsSlices")
}

/// An entry of `for_names`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForName {
    pub name: Str,
    pub offset: Offset,
    pub index: bool,
}

// checker.ts:13893
pub fn for_names(binding: &P<ForBinding>) -> Vec<ForName> {
    let (span, value) = (binding.span, &binding.value);
    match &binding.index {
        None => vec![ForName { name: value.clone(), offset: span.start, index: false }],
        Some(index) => vec![
            ForName { name: value.clone(), offset: span.end - crate::utils::utf16_len(value), index: false },
            ForName { name: index.clone(), offset: span.start, index: true },
        ],
    }
}

// checker.ts:13901
pub fn named_part_at(element: &PatternElement) -> Offset {
    match element.kind() {
        PatternElementKind::Named { binding: None, span, .. } => span.start,
        PatternElementKind::Named { binding: Some(binding), span, .. } => span.end - crate::utils::utf16_len(binding),
        PatternElementKind::Positional { .. } => unreachable!("namedPartAt: a positional element"),
    }
}

// checker.ts:13906
pub fn generic_around(module: &Module, offset: Offset) -> Option<P<FuncDecl>> {
    todo!("checker.ts:13906 genericAround")
}

// checker.ts:13916
pub(crate) fn field_names(node: &AnyNode, found: &mut IndexSet<Str>) {
    todo!("checker.ts:13916 fieldNames")
}

/// TypeScript `{ name: string; offset: number; called: boolean }`
pub(crate) struct NameUse {
    pub name: Str,
    pub offset: Offset,
    pub called: bool,
}

pub(crate) struct NamesIn {
    pub names: Vec<NameUse>,
    pub locals: IndexSet<Str>,
}

// checker.ts:13930
pub(crate) fn names_in(decl: &P<FuncDecl>) -> NamesIn {
    todo!("checker.ts:13930 namesIn")
}

// checker.ts:14048
// cloneAst (13993), negatedNumber (14037), Subst and NO_SUBST (14048),
// TYPE_KINDS and isTypeNode (14051) are in `crate::ast_any`: `clone_ast` and
// its typed forms `clone_expr`, `clone_type`, `clone_func_decl`,
// `clone_signature`; `negated_number`; `Subst`, `no_subst`;
// `ExprOrType::is_type_node` / `AnyNode::as_type`.
pub(crate) use crate::ast_any::{clone_ast, clone_expr, clone_func_decl, clone_signature, clone_type, negated_number, no_subst, Subst};

// checker.ts:14061
pub(crate) fn value_literal(name: &str, value: &BigInt) -> P<LiteralExpr> {
    Rc::new(LiteralExpr {
        id: fresh_id(),
        span: Span { start: 0, end: 0 },
        value: LiteralValue::Int { value: value.clone(), radix: 10 },
        quoted: false,
        param: Some(Str::from(name)),
        mutable: Cell::new(false),
        data_id: Cell::new(None),
    })
}

// checker.ts:14068
pub(crate) fn bound_subst(bound: &IndexMap<Str, Ty>) -> impl FnMut(&str) -> Option<ExprOrType> + '_ {
    move |name: &str| {
        let to = bound.get(name)?;
        if let ResolvedType::ComptimeInt(n) = &**to {
            return Some(ExprOrType::Expr(Expr::Literal(value_literal(name, &n.value))));
        }
        Some(ExprOrType::Type(Type::Bound(Rc::new(BoundType { id: fresh_id(), span: Span { start: 0, end: 0 }, name: Str::from(name), ty: to.clone() }))))
    }
}

// checker.ts:14081
// expandedIn (14081) is `ContextTable::expanded_in`.

// checker.ts:14084
pub(crate) fn applications_outside(node: &AnyNode, skip: &HashSet<NodeId>, found: &mut Vec<P<TypeApply>>) {
    todo!("checker.ts:14084 applicationsOutside")
}

// checker.ts:14100
pub fn instance_nodes(of: &P<FuncDecl>, decl: &P<FuncDecl>) -> IndexMap<NodeId, AnyNode> {
    todo!("checker.ts:14100 instanceNodes")
}

// checker.ts:14120
pub(crate) fn edit_distance(a: &str, b: &str) -> usize {
    todo!("checker.ts:14120 editDistance")
}

// checker.ts:14136
pub(crate) const COMPARISON_OPS: &[&str] = &["==", "!=", "<", ">", "<=", ">="];

// checker.ts:14137
pub(crate) const SHIFT_OPS: &[&str] = &["<<", ">>", "<<<", ">>>"];

// checker.ts:14138
pub(crate) const BITWISE_OPS: &[&str] = &["&", "|", "^"];

// checker.ts:14139
pub(crate) const SATURATING_OPS: &[&str] = &["+|", "-|", "*|"];

// checker.ts:14141
pub(crate) fn is_comptime_number(t: &Ty) -> bool {
    todo!("checker.ts:14141 isComptimeNumber")
}

// checker.ts:14147
pub(crate) fn is_scalar(t: &Ty) -> bool {
    todo!("checker.ts:14147 isScalar")
}

// checker.ts:14153
pub(crate) const MAX_ARRAY_BYTES: f64 = 4294967295.0;

// checker.ts:14156
pub(crate) fn length_problem(length: &BigInt) -> Option<String> {
    todo!("checker.ts:14156 lengthProblem")
}

// checker.ts:14164
pub(crate) fn bound_problem(name: &str, bound: &BigInt) -> Option<String> {
    todo!("checker.ts:14164 boundProblem")
}

// checker.ts:14172
pub(crate) fn array_bytes(t: &Ty) -> Option<f64> {
    todo!("checker.ts:14172 arrayBytes")
}

// checker.ts:14177
pub(crate) fn array_too_large(t: &Ty, bytes: f64) -> String {
    todo!("checker.ts:14177 arrayTooLarge")
}

// checker.ts:14182
pub(crate) fn without_hint(message: &str) -> String {
    todo!("checker.ts:14182 withoutHint")
}

// checker.ts:14188
pub(crate) fn annotations_in(expr: &AnyNode, found: &mut Vec<P<AnnotationExpr>>) {
    todo!("checker.ts:14188 annotationsIn")
}

// checker.ts:14205
pub(crate) fn holds_node(expr: &AnyNode, is: &mut dyn FnMut(&AnyNode) -> bool) -> bool {
    todo!("checker.ts:14205 holdsNode")
}

// checker.ts:14213
pub(crate) fn unknown_names(expr: &AnyNode, found: &mut Vec<P<IdentExpr>>, skip: Option<&mut dyn FnMut(&AnyNode) -> bool>) {
    todo!("checker.ts:14213 unknownNames")
}

// checker.ts:14227
pub(crate) fn strip_max(t: &Ty) -> Ty {
    todo!("checker.ts:14227 stripMax")
}

// checker.ts:14235
pub(crate) fn no_operator(op: &str, left: &Ty, right: &Ty) -> String {
    todo!("checker.ts:14235 noOperator")
}

// checker.ts:14248
pub(crate) fn unresolved_optional(from: &Ty, to: &Ty) -> Option<String> {
    todo!("checker.ts:14248 unresolvedOptional")
}

// checker.ts:14254
pub(crate) fn article(name: &str) -> String {
    todo!("checker.ts:14254 article")
}

// checker.ts:14260
pub(crate) fn none_is_written(host: &Ty) -> String {
    todo!("checker.ts:14260 noneIsWritten")
}

// checker.ts:14267
pub(crate) fn null_question(ty: &Ty) -> String {
    todo!("checker.ts:14267 nullQuestion")
}

// checker.ts:14278
pub(crate) fn never_null(host: &Ty) -> String {
    todo!("checker.ts:14278 neverNull")
}

// checker.ts:14284
pub(crate) fn no_default(ty: &Ty) -> Option<String> {
    todo!("checker.ts:14284 noDefault")
}

// checker.ts:14296
pub(crate) fn no_constant(ty: &Ty) -> String {
    todo!("checker.ts:14296 noConstant")
}

// checker.ts:14303
pub(crate) fn operand_problem(op: &str, ty: &Ty) -> Option<String> {
    todo!("checker.ts:14303 operandProblem")
}

// checker.ts:14323
pub(crate) fn cast_problem(from: &Ty, to: &Ty) -> Option<String> {
    todo!("checker.ts:14323 castProblem")
}

// checker.ts:14352
pub(crate) fn cast_operand(expr: &Expr) -> Option<Expr> {
    todo!("checker.ts:14352 castOperand")
}

// checker.ts:14361
pub(crate) fn constant_in(value: &ComptimeValue, ty: &Ty) -> ComptimeValue {
    todo!("checker.ts:14361 constantIn")
}

// checker.ts:14376
pub(crate) fn nearest_f32(n: &BigInt) -> f64 {
    todo!("checker.ts:14376 nearestF32")
}

// checker.ts:14387
pub(crate) fn cast_constant(value: &ComptimeValue, to: &Ty) -> Option<ComptimeValue> {
    todo!("checker.ts:14387 castConstant")
}

// checker.ts:14411
pub(crate) fn shift_width(ty: Option<&Ty>) -> Option<u32> {
    todo!("checker.ts:14411 shiftWidth")
}

// checker.ts:14418
pub(crate) fn holds_address(ty: Option<&Ty>) -> bool {
    todo!("checker.ts:14418 holdsAddress")
}

// checker.ts:14426
pub(crate) fn counted_element(element: &Ty) -> Option<Ty> {
    todo!("checker.ts:14426 countedElement")
}

// checker.ts:14433
pub(crate) fn address_type(constant: &Ty) -> Ty {
    todo!("checker.ts:14433 addressType")
}

// checker.ts:14439
pub(crate) fn representation(t: &Ty) -> String {
    todo!("checker.ts:14439 representation")
}

// checker.ts:14447
pub(crate) fn same_representation(from: &Ty, to: &Ty) -> bool {
    todo!("checker.ts:14447 sameRepresentation")
}

// checker.ts:14460
pub(crate) fn is_unsigned_name(name: &str) -> bool {
    todo!("checker.ts:14460 isUnsignedName")
}

// checker.ts:14466
pub(crate) fn unsigned_limit(t: &Ty) -> Option<BigInt> {
    todo!("checker.ts:14466 unsignedLimit")
}

// checker.ts:14473
#[derive(Clone)]
pub struct Branch {
    pub body: ArmBody,
    pub ty: Ty,
}

// checker.ts:14476
/// A name a pattern binds: its type, and where it is written
#[derive(Clone)]
pub struct Binding {
    pub name: Str,
    pub ty: Ty,
    pub at: Offset,
}

/// What `once_each` reads of a binding: TypeScript `B extends { name: string; type: ResolvedType }`
pub trait HasName {
    fn name(&self) -> &Str;
}

impl HasName for Binding {
    fn name(&self) -> &Str {
        &self.name
    }
}

// checker.ts:14481
/// The matches on an enum that handle every variant, or have a _ arm: no
/// value falls through one (exprTerminates). A check keeps its own
/// (CheckContext.exhaustive). TypeScript `{ has(match: AST.MatchExpr): boolean }`:
/// the ids of the matches.
pub type Exhaustive = HashSet<NodeId>;

// checker.ts:14485
pub(crate) fn laid_out_literal(value: &Expr, own: &Ty, ty: &Ty) -> bool {
    todo!("checker.ts:14485 laidOutLiteral")
}

// checker.ts:14496
pub(crate) fn zero_rows(table: &Ty, name: &str) -> String {
    todo!("checker.ts:14496 zeroRows")
}

// checker.ts:14509
pub(crate) fn rows_advice(row: &Ty) -> String {
    todo!("checker.ts:14509 rowsAdvice")
}

// checker.ts:14517
pub(crate) fn settles(expr: &Expr, ty: &Ty) -> bool {
    todo!("checker.ts:14517 settles")
}

// checker.ts:14522
pub(crate) fn writes_rows(expr: &Expr) -> bool {
    todo!("checker.ts:14522 writesRows")
}

// checker.ts:14534
pub(crate) fn holds_slice(t: &Ty, seen: &mut TySet) -> bool {
    todo!("checker.ts:14534 holdsSlice")
}

// checker.ts:14550
pub(crate) const NOT_CODE: &[&str] = &["span", "type", "signature", "pattern", "patterns", "binding"];

// checker.ts:14555
pub(crate) fn nested_decls_in(body: &AnyNode) -> Vec<P<FuncDecl>> {
    todo!("checker.ts:14555 nestedDeclsIn")
}

// checker.ts:14574
pub(crate) fn code_entries(node: &AnyNode) -> Vec<AnyNode> {
    todo!("checker.ts:14574 codeEntries")
}

// checker.ts:14581
pub(crate) fn target_root(target: &LValue) -> Option<P<IdentExpr>> {
    todo!("checker.ts:14581 targetRoot")
}

// checker.ts:14595
pub(crate) fn assigns_its_root(target: &LValue, root_type: &Ty) -> bool {
    todo!("checker.ts:14595 assignsItsRoot")
}

// checker.ts:14624
pub(crate) fn set_pattern_names(pattern: &Pattern, found: &mut Vec<NameAt>) {
    todo!("checker.ts:14624 setPatternNames")
}

// checker.ts:14640
pub(crate) struct BodyNames {
    pub values: IndexMap<Str, Vec<Offset>>,
    pub methods: IndexSet<Str>,
    pub targets: Vec<BodyTarget>,
}

pub(crate) struct BodyTarget {
    pub root: Str,
    pub target: Option<LValue>,
}

/// TypeScript `{ name: string; at: number }`
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NameAt {
    pub name: Str,
    pub at: Offset,
}

// checker.ts:14646
pub(crate) fn names_in_body(body: &FuncBody) -> BodyNames {
    todo!("checker.ts:14646 namesInBody")
}

// checker.ts:14714
pub(crate) fn free_names_of(decl: &P<FuncDecl>) -> IndexMap<Str, Vec<Offset>> {
    todo!("checker.ts:14714 freeNamesOf")
}

// checker.ts:14840
pub(crate) fn first_own_before(own: &[OwnName], at: Offset) -> Option<OwnName> {
    todo!("checker.ts:14840 firstOwnBefore")
}

// checker.ts:14851
pub(crate) fn own_names_of(signature: Option<&P<FuncSignature>>, body: &FrameBody, span: Span, name_at: &mut dyn FnMut(&P<FuncDecl>) -> Offset) -> IndexMap<Str, Vec<OwnName>> {
    todo!("checker.ts:14851 ownNamesOf")
}

// checker.ts:14928
pub(crate) const STATEMENT_KINDS: &[&str] = &[
    "LetStmt", "SetStmt", "WhileStmt", "ForStmt", "LoopStmt", "ReturnStmt", "BreakStmt",
    "DeferStmt", "ContinueStmt", "AssertStmt", "AssignmentStmt", "ExpressionStmt",
];

// checker.ts:14939
pub(crate) fn exits_in(node: &AnyNode, known: &mut HashMap<NodeId, f64>) -> f64 {
    todo!("checker.ts:14939 exitsIn")
}

// checker.ts:14959
pub(crate) fn grouped_expr(expr: &Expr) -> Option<Expr> {
    todo!("checker.ts:14959 groupedExpr")
}

// checker.ts:14968
pub(crate) fn taken_name(sym: &Sym) -> Option<String> {
    todo!("checker.ts:14968 takenName")
}

// checker.ts:14995
pub(crate) fn hidden_captures(args: &[ComptimeValue]) -> CaptureSets {
    todo!("checker.ts:14995 hiddenCaptures")
}

// checker.ts:15009
pub(crate) fn bound_twice(pattern: &MatchPattern, kind: BindingKind, clashes: &mut IndexSet<Str>, error: &mut dyn FnMut(&str), where_: &mut dyn FnMut(Offset) -> String) -> Vec<Str> {
    todo!("checker.ts:15009 boundTwice")
}

// checker.ts:15028
pub(crate) fn once_each<B: HasName + Clone>(bindings: &[B], twice: &[Str]) -> Vec<B> {
    todo!("checker.ts:15028 onceEach")
}

// checker.ts:15040
pub(crate) fn pattern_text(pattern: &MatchPattern) -> String {
    todo!("checker.ts:15040 patternText")
}

// checker.ts:15059
pub(crate) fn struct_pattern_hint(pattern: &MatchPattern) -> String {
    todo!("checker.ts:15059 structPatternHint")
}

// checker.ts:15066
pub(crate) fn pattern_bindings(pattern: &MatchPattern, at: Offset) -> Vec<NameAt> {
    todo!("checker.ts:15066 patternBindings")
}

// checker.ts:15079
pub(crate) const READ_ONLY_IMPORT: &str = "a global imported from the host is read-only (its value is the host's, given once)";

// checker.ts:15082
pub(crate) fn not_a_variable(sym: &Sym) -> String {
    todo!("checker.ts:15082 notAVariable")
}

// checker.ts:15087
pub(crate) fn is_variable(sym: &Sym) -> bool {
    matches!(&**sym, Symbol::Local { .. } | Symbol::Param { .. } | Symbol::Return { .. } | Symbol::Global { .. })
}

// checker.ts:15092
pub(crate) fn ungrouped(expr: &Expr) -> Expr {
    todo!("checker.ts:15092 ungrouped")
}

// checker.ts:15099
pub(crate) fn is_number_literal(expr: &Expr) -> bool {
    todo!("checker.ts:15099 isNumberLiteral")
}

// checker.ts:15107
pub(crate) fn reordered(from: &Ty, to: &Ty, shown: &str) -> String {
    todo!("checker.ts:15107 reordered")
}

// checker.ts:15117
pub(crate) fn spoken(names: &[Str], last: &str) -> String {
    todo!("checker.ts:15117 spoken")
}

// checker.ts:15123
pub(crate) fn enum_as_value(name: &str, e: &Ty) -> String {
    todo!("checker.ts:15123 enumAsValue")
}

// checker.ts:15129
pub(crate) fn variant_form(v: &EnumVariantRT) -> String {
    todo!("checker.ts:15129 variantForm")
}

// checker.ts:15135
pub(crate) fn named_literal(expr: &Expr) -> bool {
    todo!("checker.ts:15135 namedLiteral")
}

// checker.ts:15142
pub(crate) fn gives_named_literal(expr: &Expr) -> bool {
    todo!("checker.ts:15142 givesNamedLiteral")
}

// checker.ts:15155
pub(crate) fn body_gives_named_literal(body: &FuncBody) -> bool {
    todo!("checker.ts:15155 bodyGivesNamedLiteral")
}

// checker.ts:15163
pub fn addressed_literal(operand: &Expr) -> Expr {
    todo!("checker.ts:15163 addressedLiteral")
}

// checker.ts:15170
pub(crate) fn quoted_codepoints(expr: &Expr) -> Option<Vec<u32>> {
    todo!("checker.ts:15170 quotedCodepoints")
}

// checker.ts:15182
pub(crate) fn string_bytes(expr: &Expr) -> Option<Rc<[u8]>> {
    todo!("checker.ts:15182 stringBytes")
}

// checker.ts:15190
pub(crate) fn one_character(bytes: &[u8]) -> Option<u32> {
    todo!("checker.ts:15190 oneCharacter")
}

// checker.ts:15203
pub fn spell_string(text: &str) -> String {
    todo!("checker.ts:15203 spellString")
}

// checker.ts:15208
pub(crate) fn spell_codepoints(codepoints: &[u32], quote: char) -> String {
    todo!("checker.ts:15208 spellCodepoints")
}

// checker.ts:15224
pub(crate) fn written_literal(expr: &Expr, type_of: &mut dyn FnMut(&Expr) -> Option<Ty>) -> String {
    todo!("checker.ts:15224 writtenLiteral")
}

// checker.ts:15272
pub(crate) fn spell_template(e: &P<ArrayExpr>, text: &mut dyn FnMut(&Expr) -> String) -> String {
    todo!("checker.ts:15272 spellTemplate")
}

// checker.ts:15294
pub(crate) fn not_a_string(codepoints: &[u32]) -> String {
    todo!("checker.ts:15294 notAString")
}

// checker.ts:15300
pub(crate) fn not_a_character(bytes: &[u8]) -> String {
    todo!("checker.ts:15300 notACharacter")
}

// checker.ts:15308
pub(crate) fn const_of(ty: &Ty, target: &Ty) -> bool {
    todo!("checker.ts:15308 constOf")
}

// checker.ts:15316
pub(crate) fn wants_address(ty: &Ty) -> bool {
    todo!("checker.ts:15316 wantsAddress")
}

// checker.ts:15324
pub(crate) fn is_array_literal(expr: &Expr) -> bool {
    todo!("checker.ts:15324 isArrayLiteral")
}

// checker.ts:15330
pub(crate) fn magnitude(t: &Ty) -> BigInt {
    todo!("checker.ts:15330 magnitude")
}

// checker.ts:15338
pub(crate) fn stands_in_for(a: &Ty, b: &Ty) -> bool {
    todo!("checker.ts:15338 standsInFor")
}

// checker.ts:15345
pub(crate) fn stand_in(constants: &[Ty]) -> Ty {
    todo!("checker.ts:15345 standIn")
}

// checker.ts:15355
pub(crate) fn holds_constant(t: &Ty) -> bool {
    todo!("checker.ts:15355 holdsConstant")
}

// checker.ts:15361
pub(crate) fn has_bits_for(ty: &Ty, value: &BigInt) -> bool {
    todo!("checker.ts:15361 hasBitsFor")
}

// checker.ts:15369
pub(crate) fn body_value(body: &ArmBody) -> Option<Expr> {
    todo!("checker.ts:15369 bodyValue")
}

// checker.ts:15377
pub(crate) fn body_exits(body: &ArmBody, exhaustive: &Exhaustive) -> bool {
    todo!("checker.ts:15377 bodyExits")
}

// checker.ts:15382
pub(crate) fn always_exits(body: &FuncBody) -> bool {
    todo!("checker.ts:15382 alwaysExits")
}

// checker.ts:15390
pub(crate) fn literal_parts(expr: &Expr, parts: &mut IndexSet<NodeId>) {
    todo!("checker.ts:15390 literalParts")
}

// checker.ts:15405
thread_local! {
    // The literals the checker flagged as mutable, which were not written so.
    // TypeScript: a WeakSet<AST.Expr>; here the ids of the expressions.
    static IMPLIED_MUT: RefCell<HashSet<NodeId>> = RefCell::new(HashSet::new());
}

// checker.ts:15408
pub(crate) fn mark_mut(expr: &Expr) {
    let mutable = match expr {
        Expr::Literal(e) => &e.mutable,
        Expr::Array(e) => &e.mutable,
        Expr::Repeat(e) => &e.mutable,
        Expr::Tuple(e) => &e.mutable,
        _ => return,
    };
    if !mutable.get() {
        IMPLIED_MUT.with(|m| m.borrow_mut().insert(expr.id()));
    }
    mutable.set(true);
}

// checker.ts:15416
pub(crate) fn written_mut(expr: &Expr) -> bool {
    let mutable = match expr {
        Expr::Annotation(e) => return written_mut(&e.expr),
        Expr::Literal(e) => e.mutable.get(),
        Expr::Array(e) => e.mutable.get(),
        Expr::Repeat(e) => e.mutable.get(),
        Expr::Tuple(e) => e.mutable.get(),
        _ => return false,
    };
    mutable && !IMPLIED_MUT.with(|m| m.borrow().contains(&expr.id()))
}

// checker.ts:15429
pub fn block_terminates(stmts: &[Statement], exhaustive: &Exhaustive) -> bool {
    todo!("checker.ts:15429 blockTerminates")
}

// checker.ts:15444
pub(crate) fn body_terminates(body: &ArmBody, exhaustive: &Exhaustive) -> bool {
    todo!("checker.ts:15444 bodyTerminates")
}

// checker.ts:15450
pub(crate) fn expr_terminates(expr: &Expr, exhaustive: &Exhaustive) -> bool {
    todo!("checker.ts:15450 exprTerminates")
}

// checker.ts:15466
pub(crate) fn breaks_out(body: &FuncBody) -> bool {
    todo!("checker.ts:15466 breaksOut")
}
