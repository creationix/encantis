//! Meta.json builder for Encantis: the port of `packages/compiler/meta.ts`.
//! Produces LSP-compatible metadata: types, symbols, hints
//!
//! `MetaOutput::to_json` is the object TypeScript builds, its keys in the
//! order JavaScript lists them, and `to_json_string` what
//! `JSON.stringify(meta, bigintReplacer, 2)` writes of it.

use std::cell::RefCell;
use crate::hash::HashMap;
use std::rc::Rc;

use crate::hash::{IndexMap, IndexSet};
use serde_json::{json, Map, Value};

use crate::ast::{
    self, arg_value, part_binding, Arg, Block, DataDecl, Declaration, DefDecl, EnumDecl, ExportDecl, ExportItem, Expr, ForBinding, FuncDecl, FuncSignature, GlobalDecl, IdentExpr, ImportDecl, ImportItem,
    ImportItemKind, LValue, MatchPattern, MatchPatternKind, MemberAccess, Module, NodeId, Offset, Pattern, PatternElementKind, Span, Statement, Str, TestDecl, TestItem, Type, TypeArg, TypeDecl, TypeFuncDecl, P,
};
use crate::ast_any::AnyNode;
use crate::checker::{
    for_names, foreign_variant_at, generic_declaring, instance_nodes, is_generic_decl, is_refused_type, named_part_at, read_as_module_name, type_key, typecheck, ComptimeValue, FuncLike, GenericDecl,
    LoweredCall, Symbol, TypeCheckResult, TypeError, TypecheckOptions,
};
use crate::comments::{extract_comments, find_doc_comment, Comment};
use crate::data_pack::{build_data_section, DataRef, DataSectionOptions};
use crate::instances::{applications_listed, cached, call_of, generic_around, instances_listed, last_call, member_in, own_name, GenericInfo, Src};
use crate::position::LineMap;
use crate::queries::{called_decl, refused_signature, written_param, written_result};
use crate::types::{array, byte_size, enum_text, field, func, pointer, primitive, table_row, type_to_string_with, unwrap, variant_signature, ArraySize, PrimitiveName, ResolvedType, Ty, TypeTextOpts};
use crate::utils::{js_number, utf16_len};

// === Builtin Function Signatures ===
// Note: Many builtins are polymorphic. These signatures are for LSP display.
// Actual type checking happens in the checker's infer_builtin.

fn builtin_signature(name: &str) -> Option<Ty> {
    let prim = |name: PrimitiveName| primitive(name, None);
    let bytes = || pointer(array(prim(PrimitiveName::U8), Some(vec![ArraySize::Inferred])), None, None, None);
    let f64 = || prim(PrimitiveName::F64);
    let i32 = || prim(PrimitiveName::I32);
    Some(match name {
        // Memory operations
        "memzero" => func(vec![field(Some("dest"), bytes())], vec![]),
        "memset" => func(vec![field(Some("dest"), bytes()), field(Some("value"), prim(PrimitiveName::U8)), field(Some("len"), prim(PrimitiveName::U32))], vec![]),
        "memcpy" => func(vec![field(Some("dest"), bytes()), field(Some("src"), bytes()), field(Some("len"), prim(PrimitiveName::U32))], vec![]),

        // Float math (f32/f64) - shown as f64, actual type inferred from argument
        "sqrt" | "abs" | "ceil" | "floor" | "trunc" | "nearest" => func(vec![field(Some("x"), f64())], vec![field(None, f64())]),
        "copysign" => func(vec![field(Some("x"), f64()), field(Some("y"), f64())], vec![field(None, f64())]),

        // Min/max (all numeric types)
        "min" | "max" => func(vec![field(Some("a"), i32()), field(Some("b"), i32())], vec![field(None, i32())]),

        // Integer bit operations (i32/i64/u32/u64): the count is a u8
        "clz" | "ctz" | "popcnt" => func(vec![field(Some("x"), i32())], vec![field(None, prim(PrimitiveName::U8))]),
        _ => return None,
    })
}

// Build a simplified expression string for hover hints
// Uses source text directly to handle def-substituted expressions correctly
fn simplify_expr(expr: &Expr, source: &Src) -> String {
    // For most expressions, just use the source text directly
    // This handles def-substituted expressions correctly (AST has literal, source has identifier)
    let source_text = source.slice(expr.span().start as i64, expr.span().end as i64);

    // Truncate very long expressions
    if utf16_len(&source_text) > 60 {
        return format!("{}...", crate::instances::js_slice(&source_text, 0, 57));
    }

    source_text
}

// === Meta Output Types ===

#[derive(Clone, Debug, PartialEq)]
pub struct MetaOutput {
    /// TypeScript `$schema`
    pub schema: Option<String>,
    pub src: String,
    pub types: Vec<MetaType>,
    pub symbols: Vec<MetaSymbol>,
    pub hints: IndexMap<String, MetaHint>,
    pub errors: Option<Vec<MetaError>>,
    pub warnings: Option<Vec<MetaError>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaType {
    pub ty: String,
    pub symbol: Option<usize>, // Index into symbols array if this type is named
}

/// TypeScript `MetaSymbol['kind']`
// typeparam: a generic's `comptime T: type`; comptime: a generic
// function's comptime function parameter, `comptime before: (T, T) -> bool`
// variant: a variant of an enum, whose value is its tag
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MetaKind {
    Func,
    Type,
    Unique,
    Global,
    Local,
    Param,
    Return,
    Data,
    Def,
    Typeparam,
    Comptime,
    Variant,
}

impl MetaKind {
    pub fn as_str(self) -> &'static str {
        match self {
            MetaKind::Func => "func",
            MetaKind::Type => "type",
            MetaKind::Unique => "unique",
            MetaKind::Global => "global",
            MetaKind::Local => "local",
            MetaKind::Param => "param",
            MetaKind::Return => "return",
            MetaKind::Data => "data",
            MetaKind::Def => "def",
            MetaKind::Typeparam => "typeparam",
            MetaKind::Comptime => "comptime",
            MetaKind::Variant => "variant",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaSymbol {
    pub name: String,
    pub kind: MetaKind,
    pub ty: usize,         // Index into types array
    pub def: String,       // "line:col" (0-indexed)
    pub refs: Vec<String>, // ["line:col", ...]
    pub doc: Option<String>,
    pub value: Option<String>, // For def constants: the literal value
    pub inline: bool,          // For functions: whether it's an inline function
    // A parameter or local that is a refused value (a name of a refused
    // pattern, a variable given a refused operator's result, one of a type
    // that did not resolve): it has no type to show
    pub refused: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MetaHint {
    pub len: usize,
    pub ty: usize,                      // Index into types array
    pub symbol: Option<usize>,          // Index into symbols array
    pub value: Option<String>,          // For compile-time constant expressions
    pub expr: Option<String>,           // Full expression path (e.g., "hash_state.u64[0]")
    pub expr_start: Option<usize>,      // Column where full expression starts (for highlight range)
    pub parent_kind: Option<MetaKind>,  // For member access: kind of the base object's symbol
    pub input_param: bool,              // True if this hint is for a function input parameter position
    // A declaration that has no symbol of the module: the name of a variant
    // whose name an earlier declaration has, where its enum declares it
    pub declares: bool,
    // The function a call at this name calls, where the name alone does not
    // say it: an instance of a generic (index_of(T = u32)), the function a
    // comptime function parameter stands for
    pub calls: Option<String>,
    // For a method call x.f(a), the call it is: f(x, a)
    /// TypeScript `as`
    pub as_: Option<String>,
    // What the name is in each instance there is (queries.rs HoverResult): in
    // a generic's body, in each instance of that generic; for a generic, its
    // instances; for a generic type and its own names, its applications.
    // `ty` indexes the types array; `more` counts the instances not listed.
    pub instances: Option<Vec<MetaHintInstance>>,
    pub more: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaHintInstance {
    /// TypeScript `in`
    pub in_: Vec<String>,
    pub ty: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaError {
    pub pos: String, // "line:col"
    pub message: String,
    // For an error inside an instance of a generic: the calls that asked for
    // the instance, innermost first. A call in another module of the program
    // has that module's path, and its position is in that module's source.
    pub notes: Option<Vec<MetaNote>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaNote {
    pub pos: String,
    pub message: String,
    pub path: Option<String>,
}

impl MetaError {
    fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("pos".into(), json!(self.pos));
        o.insert("message".into(), json!(self.message));
        if let Some(notes) = &self.notes {
            let notes: Vec<Value> = notes
                .iter()
                .map(|n| {
                    let mut o = Map::new();
                    o.insert("pos".into(), json!(n.pos));
                    o.insert("message".into(), json!(n.message));
                    if let Some(path) = &n.path {
                        o.insert("path".into(), json!(path));
                    }
                    Value::Object(o)
                })
                .collect();
            o.insert("notes".into(), Value::Array(notes));
        }
        Value::Object(o)
    }
}

impl MetaSymbol {
    fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("name".into(), json!(self.name));
        o.insert("kind".into(), json!(self.kind.as_str()));
        o.insert("type".into(), json!(self.ty));
        o.insert("def".into(), json!(self.def));
        o.insert("refs".into(), json!(self.refs));
        if let Some(doc) = &self.doc {
            o.insert("doc".into(), json!(doc));
        }
        if let Some(value) = &self.value {
            o.insert("value".into(), json!(value));
        }
        if self.inline {
            o.insert("inline".into(), json!(true));
        }
        if self.refused {
            o.insert("refused".into(), json!(true));
        }
        Value::Object(o)
    }
}

impl MetaHint {
    fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("len".into(), json!(self.len));
        o.insert("type".into(), json!(self.ty));
        if let Some(symbol) = self.symbol {
            o.insert("symbol".into(), json!(symbol));
        }
        if let Some(value) = &self.value {
            o.insert("value".into(), json!(value));
        }
        if let Some(expr) = &self.expr {
            o.insert("expr".into(), json!(expr));
        }
        if let Some(expr_start) = self.expr_start {
            o.insert("exprStart".into(), json!(expr_start));
        }
        if let Some(parent_kind) = self.parent_kind {
            o.insert("parentKind".into(), json!(parent_kind.as_str()));
        }
        if self.input_param {
            o.insert("inputParam".into(), json!(true));
        }
        if self.declares {
            o.insert("declares".into(), json!(true));
        }
        if let Some(calls) = &self.calls {
            o.insert("calls".into(), json!(calls));
        }
        if let Some(as_) = &self.as_ {
            o.insert("as".into(), json!(as_));
        }
        if let Some(instances) = &self.instances {
            o.insert("instances".into(), Value::Array(instances.iter().map(|i| json!({ "in": i.in_, "type": i.ty })).collect()));
        }
        if let Some(more) = self.more {
            o.insert("more".into(), json!(more));
        }
        Value::Object(o)
    }
}

impl MetaOutput {
    /// The object TypeScript's `buildMeta` gives
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        if let Some(schema) = &self.schema {
            o.insert("$schema".into(), json!(schema));
        }
        o.insert("src".into(), json!(self.src));
        let types: Vec<Value> = self
            .types
            .iter()
            .map(|t| {
                let mut o = Map::new();
                o.insert("type".into(), json!(t.ty));
                if let Some(symbol) = t.symbol {
                    o.insert("symbol".into(), json!(symbol));
                }
                Value::Object(o)
            })
            .collect();
        o.insert("types".into(), Value::Array(types));
        o.insert("symbols".into(), Value::Array(self.symbols.iter().map(MetaSymbol::to_json).collect()));
        o.insert("hints".into(), Value::Object(self.hints.iter().map(|(k, h)| (k.clone(), h.to_json())).collect()));
        if let Some(errors) = &self.errors {
            o.insert("errors".into(), Value::Array(errors.iter().map(MetaError::to_json).collect()));
        }
        if let Some(warnings) = &self.warnings {
            o.insert("warnings".into(), Value::Array(warnings.iter().map(MetaError::to_json).collect()));
        }
        Value::Object(o)
    }

    /// `JSON.stringify(meta, bigintReplacer, 2)`
    pub fn to_json_string(&self) -> String {
        serde_json::to_string_pretty(&self.to_json()).expect("meta is JSON")
    }
}

// === Main Entry Point ===

#[derive(Clone, Copy, Default)]
pub struct MetaOptions<'a> {
    pub src_path: Option<&'a str>,
    // The module's result where it was checked as part of its program (see
    // typecheck_program): it is then not checked again on its own.
    pub check_result: Option<&'a TypeCheckResult>,
    // The sources of the program's other modules by path, for the notes of
    // its errors that are in them
    pub sources: Option<&'a indexmap::IndexMap<String, Rc<str>>>,
}

/// `Err`: what TypeScript's `buildMeta` throws, the message of a literal
/// that cannot be laid out in a module that checks.
pub fn build_meta(module: &Rc<Module>, source: &str, options: Option<&MetaOptions>) -> Result<MetaOutput, String> {
    let line_map = LineMap::new(source);
    let comments = extract_comments(source);
    let own;
    let check_result = match options.and_then(|o| o.check_result) {
        Some(check_result) => check_result,
        None => {
            own = typecheck(module, Some(&TypecheckOptions { source: Some(Rc::from(source)), ..TypecheckOptions::default() }));
            &own
        }
    };

    cached(module, check_result, || {
        let builder = MetaBuilder::new(module, source, line_map, comments, check_result, options.and_then(|o| o.sources));
        builder.build(options.and_then(|o| o.src_path).unwrap_or("file://./source.ents"))
    })
}

// === Meta Builder ===

/// TypeScript `ResolvedType | string`: what a symbol is listed with
enum Shown {
    Type(Ty),
    Text(String),
}

impl From<Ty> for Shown {
    fn from(ty: Ty) -> Shown {
        Shown::Type(ty)
    }
}
impl From<String> for Shown {
    fn from(text: String) -> Shown {
        Shown::Text(text)
    }
}

type Copies = Rc<RefCell<IndexMap<NodeId, AnyNode>>>;

struct Body {
    copies: Option<Copies>,
    shift: Offset,
}

fn compact(ty: &Ty) -> String {
    type_to_string_with(ty, TypeTextOpts { compact: true })
}

struct MetaBuilder<'a> {
    type_registry: TypeRegistry,
    symbols: Vec<MetaSymbol>,
    // The module's names, by the name the checker knows each by
    symbol_index_by_name: HashMap<String, usize>,
    // The names each test declares (a data, a def, a function). A name of the
    // module is the module's in symbol_index_by_name whatever a test declares
    // after it, and a test's own is its own while the test's hints are made:
    // the bodies' hints are made once every declaration is collected.
    test_names: IndexMap<NodeId, (P<TestDecl>, IndexMap<String, usize>)>,
    module_names: IndexSet<String>,
    in_test: Option<P<TestDecl>>,
    // Every symbol by where the checker recorded its definition. A parameter
    // or local is found only this way: by name it would be the last one of
    // that name, in another function or in another block of this one, and a
    // global would be taken for a parameter spelled like it.
    symbol_index_by_def: HashMap<Offset, usize>,
    // The symbol listed for a test's function or import with a type of its
    // own (func_syms, refused_own), by its declaration. One refused its name is
    // recorded nowhere, and by name it would be another declaration of the
    // name in its test, listed after it (a function and an import of a name
    // several functions of the module share).
    test_symbols: HashMap<NodeId, usize>,
    hints: IndexMap<String, MetaHint>,
    literal_map: IndexMap<Offset, DataRef>,
    // While the body of a generic is gone through: the copies of its nodes in
    // its first instance, and how far that instance's offsets lie from the
    // generic's. What a name in the body is depends on the instance, and the
    // first one is the one that is shown.
    copies: Option<Copies>,
    shift: Offset,
    // The functions whose bodies have hints to come, with the copies to read a
    // generic's body by
    bodies: HashMap<NodeId, Body>,
    // Where each hint is, by its key
    hint_offsets: HashMap<String, Offset>,
    // While a function's body is gone through: its span. A def's value is
    // pasted at each use with its own offsets, and is typed there as that use
    // needs; its hints are the def's own, from where it is declared.
    within: Option<Span>,
    // The symbols of generic functions and types, with their declarations
    generic_symbols: HashMap<usize, GenericDecl>,

    module: &'a Rc<Module>,
    text: &'a str,
    source: Src<'a>,
    line_map: LineMap,
    comments: Vec<Comment>,
    check_result: &'a TypeCheckResult,
    sources: Option<&'a indexmap::IndexMap<String, Rc<str>>>,
}

/// What `addHint` takes after the type: TypeScript's optional parameters
#[derive(Default)]
struct HintMore {
    symbol: Option<usize>,
    value: Option<String>,
    expr: Option<String>,
    parent_kind: Option<MetaKind>,
    input_param: bool,
    expr_start: Option<usize>,
}

fn with_symbol(symbol: Option<usize>) -> HintMore {
    HintMore { symbol, ..HintMore::default() }
}

/// What `addSymbol` takes after the offset: TypeScript's optional parameters
#[derive(Default)]
struct SymbolMore<'s> {
    value: Option<String>,
    inline: bool,
    // `known`: the name the checker knows the symbol by, where a function
    // shares its name with another (see TypeCheckResult.func_names)
    known: Option<&'s str>,
    // Where the checker recorded the definition, where that is not found by
    // the name: a def or data a test declares (each test may declare its own)
    recorded: Option<Offset>,
}

// What JavaScript's \s matches
fn is_js_space(c: u16) -> bool {
    matches!(c, 9..=13 | 0x20 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff)
}

fn len16(text: &str) -> usize {
    utf16_len(text) as usize
}

// `text.indexOf(needle)`, in UTF-16 code units
fn index_of(text: &str, needle: &str) -> Option<Offset> {
    text.find(needle).map(|at| utf16_len(&text[..at]))
}

// `text.lastIndexOf(needle)`, in UTF-16 code units
fn last_index_of(text: &str, needle: &str) -> Option<Offset> {
    text.rfind(needle).map(|at| utf16_len(&text[..at]))
}

impl<'a> MetaBuilder<'a> {
    fn new(module: &'a Rc<Module>, text: &'a str, line_map: LineMap, comments: Vec<Comment>, check_result: &'a TypeCheckResult, sources: Option<&'a indexmap::IndexMap<String, Rc<str>>>) -> MetaBuilder<'a> {
        MetaBuilder {
            type_registry: TypeRegistry::default(),
            symbols: Vec::new(),
            symbol_index_by_name: HashMap::default(),
            test_names: IndexMap::default(),
            module_names: IndexSet::default(),
            in_test: None,
            symbol_index_by_def: HashMap::default(),
            test_symbols: HashMap::default(),
            hints: IndexMap::default(),
            literal_map: IndexMap::default(),
            copies: None,
            shift: 0,
            bodies: HashMap::default(),
            hint_offsets: HashMap::default(),
            within: None,
            generic_symbols: HashMap::default(),
            module,
            text,
            source: Src::new(text),
            line_map,
            comments,
            check_result,
            sources,
        }
    }

    // `this.source.slice(start, end)`
    fn slice(&self, start: Offset, end: Offset) -> String {
        self.source.slice(start as i64, end as i64)
    }

    fn span_text(&self, span: Span) -> String {
        self.slice(span.start, span.end)
    }

    fn build(mut self, src_path: &str) -> Result<MetaOutput, String> {
        // Build data section to get literal addresses for hover hints
        // Use the checker's pending literals which include all def data (arrays, strings, repeats)
        // A module with errors still gets its metadata: a literal the checker
        // rejected may have no layout, and then has no address to show. So does
        // one whose errors are known only in its program (see partial).
        let check_result = self.check_result;
        let options = DataSectionOptions {
            tolerant: !check_result.errors.is_empty() || check_result.partial,
            calls: Some(&check_result.calls),
            constants: Some(&check_result.constants),
            field_order: Some(&check_result.field_order),
            ..DataSectionOptions::default()
        };
        self.literal_map = build_data_section(&check_result.literals, &check_result.types, options)?.literal_refs;

        // Pass 1: Collect symbols (populates type_registry)
        self.collect_symbols();

        // Pass 2: Generate hints
        self.generate_hints();

        // Pass 3: a generic's comptime parameters, and what the names of
        // generics are in each of their instances
        self.add_generic_names();
        self.annotate_instances();

        // Build output
        let report = |e: &TypeError| -> MetaError {
            MetaError {
                pos: self.line_map.position_key(e.offset),
                message: e.message.clone(),
                notes: e.notes.as_ref().map(|notes| {
                    notes
                        .iter()
                        .map(|n| {
                            let elsewhere = n.path.as_ref().and_then(|path| self.sources.and_then(|sources| sources.get(&**path)));
                            match (&n.path, elsewhere) {
                                (Some(path), Some(elsewhere)) => MetaNote { pos: LineMap::new(elsewhere).position_key(n.offset), message: n.message.clone(), path: Some(path.to_string()) },
                                _ => MetaNote { pos: self.line_map.position_key(n.offset), message: n.message.clone(), path: None },
                            }
                        })
                        .collect()
                }),
            }
        };
        let errors = if check_result.errors.is_empty() { None } else { Some(check_result.errors.iter().map(report).collect()) };
        let warnings = if check_result.warnings.is_empty() { None } else { Some(check_result.warnings.iter().map(report).collect()) };

        Ok(MetaOutput { schema: None, src: src_path.to_string(), types: self.type_registry.types, symbols: self.symbols, hints: self.hints, errors, warnings })
    }

    // === Symbol Collection ===

    fn collect_symbols(&mut self) {
        let module = self.module;
        for decl in &module.decls {
            self.collect_declaration(decl);
        }
    }

    fn collect_declaration(&mut self, decl: &Declaration) {
        match decl {
            Declaration::Import(decl) => self.collect_import(decl),
            Declaration::Export(decl) => self.collect_export(decl),
            Declaration::Func(decl) => self.collect_func(decl),
            Declaration::TypeFunc(decl) => self.collect_type_func(decl),
            Declaration::Type(decl) => self.collect_type_decl(decl),
            Declaration::Enum(decl) => self.collect_enum_decl(decl),
            Declaration::Data(decl) => self.collect_data(decl),
            Declaration::Def(decl) => self.collect_def(decl),
            Declaration::Global(decl) => self.collect_global(decl),
            // Memory declarations just specify size, no symbols to collect
            Declaration::Memory(_) => {}
            Declaration::Test(decl) => self.collect_test_decl(decl),
        }
    }

    fn collect_test_decl(&mut self, decl: &P<TestDecl>) {
        let outer = self.in_test.replace(decl.clone());
        self.collect_test_items(decl);
        self.in_test = outer;
    }

    fn collect_test_items(&mut self, decl: &P<TestDecl>) {
        for item in &decl.children {
            match item {
                TestItem::Test(item) => self.collect_test_decl(item),
                TestItem::Stmt(Statement::Func(item)) => self.collect_func(item),
                TestItem::Data(item) => self.collect_data(item),
                TestItem::Def(item) => self.collect_def(item),
                TestItem::Import(item) => self.collect_import(item),
                TestItem::Stmt(Statement::Let(item)) => self.collect_local(&item.pattern),
                TestItem::Stmt(_) => {}
            }
        }
    }

    fn collect_import(&mut self, decl: &P<ImportDecl>) {
        let check = self.check_result;
        // `later.item.ident ?? later.name`, of an item that is no generic type's
        let local_name = |item: &ImportItem| -> Option<Str> {
            match &item.item {
                ImportItemKind::Func(f) => Some(f.ident.clone().unwrap_or_else(|| item.name.clone())),
                ImportItemKind::Global(g) => Some(g.ident.clone()),
                ImportItemKind::TypeFunc(_) => None,
            }
        };
        for item in &decl.items {
            match &item.item {
                ImportItemKind::Func(imported) => {
                    let name = imported.ident.clone().unwrap_or_else(|| item.name.clone());
                    let known = check.func_names.get_id(imported.id).cloned().unwrap_or_else(|| name.clone());
                    // One whose name a test took over has its own type and uses, as a
                    // function does (see collect_func), and so does a test's import. One
                    // refused its name is listed as the name it was refused is (a
                    // function of the module), with the type of its own (refused_own).
                    // One whose name the last item of its import of the name took, a
                    // global (the test's second name, refused), is not the name: by its
                    // name it would be found where the global is. It is listed as what
                    // the name is, or not at all.
                    let last = decl.items.iter().rev().find(|later| local_name(later).is_some_and(|n| n == name));
                    let replaced = last.is_some_and(|last| !Rc::ptr_eq(last, item) && matches!(last.item, ImportItemKind::Global(_)));
                    let own = check.taken_over.get(&imported.span.start).or_else(|| if replaced { None } else { check.func_syms.get_id(imported.id) }).cloned();
                    let sym = own.clone().or_else(|| check.symbols.get(&known).cloned());
                    let refused = check.refused_own.get_id(imported.id).cloned();
                    // The same function imported again is the first import's, found at
                    // its local name as one more place of it (generate_hints_for_import)
                    if check.symbol_refs.contains_key(&self.find_import_func_offset(item, &name)) {
                        continue;
                    }
                    match sym.as_deref() {
                        Some(Symbol::Func(f)) => {
                            // Find the position of the function name in the import
                            let offset = self.find_import_func_offset(item, &name);
                            let recorded = if check.references.contains_key(&imported.span.start) { Some(imported.span.start) } else { None };
                            let ty = match refused.as_deref() {
                                Some(Symbol::Func(refused)) => refused.ty.get(),
                                _ => f.ty.get(),
                            };
                            let index = self.add_symbol(&name, MetaKind::Func, ty.into(), offset, SymbolMore { known: Some(&known), recorded, ..SymbolMore::default() });
                            if self.in_test.is_some() && (own.is_some() || refused.is_some()) {
                                self.test_symbols.insert(imported.id, index);
                            }
                        }
                        Some(Symbol::Generic(_)) => {
                            // Another module's generic is listed as one of this module's is,
                            // with the signature written here: the editor then finds its name
                            // at the import and at its calls.
                            let offset = self.find_import_func_offset(item, &name);
                            let index = self.add_symbol(&name, MetaKind::Func, self.written_signature(&imported.signature).into(), offset, SymbolMore::default());
                            if self.in_test.is_some() {
                                self.test_symbols.insert(imported.id, index);
                            }
                        }
                        _ => {}
                    }
                }
                ImportItemKind::TypeFunc(imported) => {
                    let name = &imported.ident;
                    if !matches!(check.symbols.get(name).map(|s| &**s), Some(Symbol::TypeFunc(_))) {
                        continue;
                    }
                    let offset = self.find_import_func_offset(item, name);
                    let shown = self.slice(offset + utf16_len(name), imported.span.end);
                    self.add_symbol(name, MetaKind::Type, shown.into(), offset, SymbolMore::default());
                }
                ImportItemKind::Global(_) => {}
            }
        }
    }

    fn find_import_func_offset(&self, item: &ImportItem, _name: &str) -> Offset {
        // If ident is specified, use its position in the item
        // Otherwise, the name comes from item.name
        let (ident, span) = match &item.item {
            ImportItemKind::Global(g) => (None, g.span),
            ImportItemKind::Func(f) => (f.ident.clone(), f.span),
            ImportItemKind::TypeFunc(t) => (Some(t.ident.clone()), t.span),
        };
        if let Some(ident) = ident.filter(|i| !i.is_empty()) {
            // Search for the ident after "func" keyword
            let func_start = span.start;
            let search_text = self.slice(func_start, span.end);
            if let Some(func_idx) = index_of(&search_text, "func") {
                let after_func = func_start + func_idx + 4;
                if let Some(ident_idx) = self.source.find(&ident, after_func as i64) {
                    return ident_idx as Offset;
                }
            }
        }
        // Fallback to item span start
        item.span.start
    }

    fn collect_export(&mut self, decl: &P<ExportDecl>) {
        // The exported item will be collected when we process it
        match &decl.item {
            ExportItem::Func(item) => self.collect_func(item),
            ExportItem::TypeFunc(item) => self.collect_type_func(item),
            ExportItem::Global(item) => self.collect_global(item),
            // Memory declarations just specify size, no symbols to collect
            ExportItem::Memory(_) => {}
        }
    }

    // A generic type is a type only once it is applied. It is listed as a type
    // with the declaration it was written with, so that its name is found at
    // its declaration and wherever it is applied.
    fn collect_type_func(&mut self, decl: &P<TypeFuncDecl>) {
        if !matches!(self.check_result.symbols.get(&decl.ident).map(|s| &**s), Some(Symbol::TypeFunc(_))) || self.check_result.left_out.contains(&decl.id) {
            return;
        }
        let offset = self.type_func_ident_offset(decl);
        let shown = self.slice(offset + utf16_len(&decl.ident), decl.span.end);
        let symbol_index = self.add_symbol(&decl.ident, MetaKind::Type, shown.into(), offset, SymbolMore::default());
        self.generic_symbols.insert(symbol_index, GenericDecl::TypeFunc(decl.clone()));
    }

    fn type_func_ident_offset(&self, decl: &TypeFuncDecl) -> Offset {
        self.find_keyword_ident_offset(decl.span.start, decl.body.span().start, "func")
    }

    // A generic's signature as it is written, comptime parameters included
    fn written_signature(&self, signature: &FuncSignature) -> String {
        let FuncSignature { input, output, .. } = signature;
        let returns = match output {
            Type::Composite(output) if output.fields.is_empty() => "()".to_string(),
            _ => self.span_text(output.span()),
        };
        format!("{}->{returns}", self.span_text(input.span()))
    }

    fn collect_func(&mut self, decl: &P<FuncDecl>) {
        let check = self.check_result;
        // A function at the top of a test that uses its variables is a nested
        // function of the test's function (reference 3.4)
        if check.nested.contains_key(&self.checked_func(decl).id) {
            self.collect_nested(decl);
            return;
        }
        if let Some(ident) = decl.ident.as_ref().filter(|i| !i.is_empty()) {
            let known = check.func_names.get_id(decl.id).cloned().unwrap_or_else(|| ident.clone());
            let sym = check.symbols.get(&known).cloned();
            if let Some(Symbol::Generic(generic)) = sym.as_deref() {
                // A generic has no type of its own. It is listed with the signature it
                // was written with, so that its name is found where a function's is:
                // at its declaration and at its calls, where the hint carries the
                // signature of the instance.
                let symbol_index = self.add_symbol(ident, MetaKind::Func, self.written_signature(&decl.signature).into(), self.find_func_ident_offset(decl), SymbolMore::default());
                let own = generic.decl.id == decl.id;
                if own {
                    self.generic_symbols.insert(symbol_index, GenericDecl::Func(decl.clone()));
                } else if self.in_test.is_some() {
                    self.test_symbols.insert(self.checked_func(decl).id, symbol_index);
                }
                // What its parameters and the names in its body are depends on the
                // instance: their hints are made from the first one, and then say
                // what they are in each (see annotate_instances). A generic nothing
                // has called yet has none, and only its written types to show (see
                // add_generic_names).
                let first = check.instances.iter().find(|inst| inst.of().id == decl.id);
                let Some(first) = first.filter(|_| own) else { return };
                self.copies = Some(Rc::new(RefCell::new(instance_nodes(decl, first.decl()))));
                self.shift = first.decl().span.start.wrapping_sub(decl.span.start);
                // The generic's own names are found where they are defined, as any
                // function's are: a global spelled like one of its parameters is
                // still the global.
                self.collect_func_body(decl, symbol_index as i64);
                self.bodies.insert(decl.id, Body { copies: self.copies.clone(), shift: self.shift });
                self.copies = None;
                self.shift = 0;
                return;
            }
            let Some(Symbol::Func(func)) = sym.as_deref() else { return };

            // Find the function name offset (after "func" keyword)
            let offset = self.find_func_ident_offset(decl);
            // A function a test declared under a module function's name (#74), or
            // under another test's, holds the name: each declaration has its own
            // uses, recorded where it is (see recorded_at)
            // with its own type, which the name no longer has
            let checked = self.checked_func(decl);
            let recorded = if check.references.contains_key(&checked.span.start) { Some(checked.span.start) } else { None };
            // (or one refused its name, which has a type of its own all the same)
            let own = check.taken_over.get(&checked.span.start).or_else(|| check.func_syms.get_id(checked.id)).or_else(|| check.refused_own.get_id(checked.id));
            let ty = match own.map(|s| &**s) {
                Some(Symbol::Func(own)) => own.ty.get(),
                _ => func.ty.get(),
            };
            // A parameter or result of a type that did not resolve has no type to
            // show: the signature is shown as it is written.
            let refused = refused_signature(&ty);
            let shown: Shown = if refused { self.written_signature(&decl.signature).into() } else { ty.into() };
            let symbol_index = self.add_symbol(ident, MetaKind::Func, shown, offset, SymbolMore { inline: decl.inline, known: Some(&known), recorded, ..SymbolMore::default() });
            if self.in_test.is_some() && (check.func_syms.contains_id(checked.id) || check.refused_own.contains_id(checked.id)) {
                self.test_symbols.insert(checked.id, symbol_index);
            }

            // Collect params and locals (also adds hints for params/returns)
            self.collect_func_body(decl, symbol_index as i64);
        } else {
            // Anonymous function - still collect locals from body
            self.collect_func_body(decl, -1);
        }
        // Hints for the body come once every function is a symbol: a call of one
        // declared further down is that one.
        self.bodies.insert(decl.id, Body { copies: None, shift: 0 });
    }

    // The hints of a function's body, in the second pass
    fn generate_hints_for_body(&mut self, decl: &P<FuncDecl>) {
        let Some(body) = self.bodies.get(&decl.id) else { return };
        self.copies = body.copies.clone();
        self.shift = body.shift;
        self.within = Some(decl.span);
        match &decl.body {
            ast::FuncBody::Block(body) => self.generate_hints_for_block(body),
            ast::FuncBody::Arrow(body) => self.generate_hints_for_expr(&body.expr),
        }
        self.copies = None;
        self.shift = 0;
        self.within = None;
    }

    fn find_func_ident_offset(&self, decl: &FuncDecl) -> Offset {
        if decl.ident.as_ref().is_none_or(|i| i.is_empty()) {
            return decl.span.start;
        }
        self.find_keyword_ident_offset(decl.span.start, decl.signature.span.start, "func")
    }

    /// Find identifier offset after a keyword (e.g., 'func', 'def', 'global')
    fn find_keyword_ident_offset(&self, start: Offset, end: Offset, keyword: &str) -> Offset {
        let search_text = self.slice(start, end);
        if let Some(keyword_idx) = index_of(&search_text, keyword) {
            let mut i = (start + keyword_idx + utf16_len(keyword)) as i64;
            while i < self.source.len() && self.source.at(i).is_some_and(is_js_space) {
                i += 1;
            }
            return i as Offset;
        }
        start
    }

    fn collect_func_body(&mut self, decl: &P<FuncDecl>, _func_symbol_index: i64) {
        // Build set of return names to check for input/output aliasing
        let mut return_names: IndexSet<Str> = IndexSet::default();
        let output: &[P<ast::Field>] = match &decl.signature.output {
            Type::Composite(output) => &output.fields,
            _ => &[],
        };
        for ret in output {
            if let Some(ident) = ret.ident.as_ref().filter(|i| !i.is_empty()) {
                return_names.insert(ident.clone());
            }
        }

        // Collect named returns first (only CompositeType has named fields)
        // This creates the symbol that in/out params will reference
        for ret in output {
            if let Some(ident) = ret.ident.as_ref().filter(|i| !i.is_empty()) {
                if let Some(ty) = self.binding_type(ret.span.start, "Field") {
                    let symbol_index = self.add_symbol(ident, MetaKind::Return, ty.clone().into(), ret.span.start, SymbolMore::default());
                    let type_index = self.type_registry.register(&ty);
                    self.add_hint(ret.span.start, len16(ident), type_index, with_symbol(Some(symbol_index)));
                }
            }
        }

        // Collect parameters (only CompositeType has named fields)
        // Params that also appear in output are tagged as 'return' (in/out params)
        if let Type::Composite(input) = &decl.signature.input {
            for param in &input.fields {
                let Some(ident) = param.ident.as_ref().filter(|i| !i.is_empty()) else { continue };
                let is_in_out = return_names.contains(ident);
                let Some(ty) = self.binding_type(param.span.start, "Field") else { continue };
                let symbol_index = if is_in_out {
                    // In/out param - reuse the return symbol, just add a hint for this location
                    let ret = output.iter().find(|f| f.ident.as_ref() == Some(ident));
                    ret.and_then(|ret| self.symbol_index_by_def.get(&ret.span.start).copied())
                } else {
                    // Pure input param - create new symbol
                    Some(self.add_symbol(ident, MetaKind::Param, ty.clone().into(), param.span.start, SymbolMore::default()))
                };
                if let Some(symbol_index) = symbol_index {
                    let type_index = self.type_registry.register(&ty);
                    // Mark pure input params (not in/out) for semantic token highlighting
                    let input_param_flag = !is_in_out;
                    self.add_hint(param.span.start, len16(ident), type_index, HintMore { symbol: Some(symbol_index), input_param: input_param_flag, ..HintMore::default() });
                }
            }
        }

        // Collect locals from body, an arrow body's blocks too
        match &decl.body {
            ast::FuncBody::Block(body) => self.collect_locals_from_block(body),
            ast::FuncBody::Arrow(body) => self.collect_locals_in(&AnyNode::from(&body.expr)),
        }
    }

    // A nested function: a symbol of its own, defined at its name, with its
    // parameters, results and locals (reference 3.4). Its body's hints come
    // with the body around it (generate_hints_for_nested).
    fn collect_nested(&mut self, decl: &P<FuncDecl>) {
        let Some(nested) = self.check_result.nested.get(&self.checked_func(decl).id).cloned() else { return };
        let Some(ident) = decl.ident.as_ref().filter(|i| !i.is_empty()) else { return };
        let offset = self.find_func_ident_offset(decl);
        let index = self.add_symbol(ident, MetaKind::Func, nested.ty.get().into(), offset, SymbolMore { inline: decl.inline, known: Some(&nested.path), recorded: Some(offset), ..SymbolMore::default() });
        self.collect_func_body(decl, index as i64);
    }

    fn generate_hints_for_nested(&mut self, decl: &P<FuncDecl>) {
        let Some(ident) = decl.ident.as_ref().filter(|i| !i.is_empty()) else { return };
        if !self.check_result.nested.contains_key(&self.checked_func(decl).id) {
            return;
        }
        let offset = self.find_func_ident_offset(decl);
        if let Some(index) = self.symbol_index_by_def.get(&offset).copied() {
            self.add_hint(offset, len16(ident), self.symbols[index].ty, with_symbol(Some(index)));
        }
        self.generate_hints_for_type_expr(&decl.signature.input);
        self.generate_hints_for_type_expr(&decl.signature.output);
        match &decl.body {
            ast::FuncBody::Block(body) => self.generate_hints_for_block(body),
            ast::FuncBody::Arrow(body) => self.generate_hints_for_expr(&body.expr),
        }
    }

    fn collect_locals_from_block(&mut self, block: &P<Block>) {
        for stmt in &block.stmts {
            if let Statement::Func(stmt) = stmt {
                self.collect_nested(stmt);
                continue;
            }
            self.collect_locals_of_stmt(stmt);
        }
    }

    // The variables and nested functions a statement declares, in it and in
    // every block it holds: a loop's body, and the blocks of an if or a match
    // wherever the statement has one, as its value (an ExpressionStmt), a
    // let's or a set's value, a returned value, an assert's operand or an
    // argument (reference, Nested Functions: a nested function is declared in
    // any block)
    fn collect_locals_of_stmt(&mut self, stmt: &Statement) {
        if let Statement::Let(stmt) = stmt {
            self.collect_local(&stmt.pattern);
        }
        if let Statement::For(stmt) = stmt {
            self.collect_for_binding(&stmt.binding);
        }
        self.collect_locals_in(&AnyNode::from(stmt));
    }

    // collect_locals_from_block for each block a node of the syntax holds, at any
    // depth outside other blocks (which hold their own)
    fn collect_locals_in(&mut self, node: &AnyNode) {
        if let AnyNode::List(nodes) = node {
            for n in nodes {
                self.collect_locals_in(n);
            }
            return;
        }
        for (_, value) in node.entries() {
            match &value {
                AnyNode::Block(block) => self.collect_locals_from_block(block),
                value => self.collect_locals_in(value),
            }
        }
    }

    // Each name of a for, where it stands
    fn collect_for_binding(&mut self, binding: &P<ForBinding>) {
        for named in for_names(binding) {
            if let Some(ty) = self.binding_type(named.offset, "Binding") {
                self.add_symbol(&named.name, MetaKind::Local, ty.into(), named.offset, SymbolMore::default());
            }
        }
    }

    fn collect_local(&mut self, pattern: &Pattern) {
        match pattern {
            Pattern::Ident(pattern) => {
                if let Some(ty) = self.binding_type(pattern.span.start, "IdentPattern") {
                    self.add_symbol(&pattern.name, MetaKind::Local, ty.into(), pattern.span.start, SymbolMore::default());
                }
            }
            Pattern::Tuple(pattern) => {
                // Get the tuple type for the whole pattern and unwrap named types
                let Some(raw_type) = self.binding_type(pattern.span.start, "TuplePattern") else { return };
                let tuple_type = unwrap(&raw_type);
                let ResolvedType::Tuple(tuple_type) = &*tuple_type else { return };

                for element in &pattern.elements {
                    match element.kind() {
                        PatternElementKind::Named { field, binding, .. } => {
                            // Find the field in the tuple type
                            let Some(tuple_field) = tuple_type.fields.iter().find(|f| f.name.as_ref() == Some(field)) else { continue };

                            // The variable name is either the binding or the field name (for shorthand)
                            let var_name = binding.as_ref().unwrap_or(field);
                            self.add_symbol(var_name, MetaKind::Local, tuple_field.ty.clone().into(), named_part_at(element), SymbolMore::default());
                        }
                        // For positional, recurse into the nested pattern
                        PatternElementKind::Positional { pattern } => self.collect_local(pattern),
                    }
                }
            }
        }
    }

    fn collect_type_decl(&mut self, decl: &P<TypeDecl>) {
        // One declared second is left out: the name is the first one's (2.9)
        if self.check_result.left_out.contains(&decl.id) {
            return;
        }
        let Some(Symbol::Type { ty, .. }) = self.check_result.symbols.get(&decl.ident.name).map(|s| &**s) else { return };
        let sym_type = ty.get();

        // A host type is shown as what it is declared as (type Canvas = host),
        // not as its own name; a name for one is that type.
        let u = unwrap(&sym_type);
        let declared: Shown = match &*u {
            ResolvedType::Host(u) if !u.optional && u.name == decl.ident.name => "host".to_string().into(),
            _ => sym_type.clone().into(),
        };
        let symbol_index = self.add_symbol(&decl.ident.name, MetaKind::Type, declared, decl.ident.span.start, SymbolMore::default());
        self.type_registry.register_with_symbol(&sym_type, symbol_index);
    }

    // An enum is a type; each of its variants a name of the module, a value
    // of the enum whose value is its tag
    fn collect_enum_decl(&mut self, decl: &P<EnumDecl>) {
        let check = self.check_result;
        // One declared second is left out, its variants too: the name is the
        // first one's, and its variants declare nothing (2.9)
        if check.left_out.contains(&decl.id) {
            return;
        }
        let Some(Symbol::Type { ty, .. }) = check.symbols.get(&decl.ident).map(|s| &**s) else { return };
        let sym_type = ty.get();
        // Shown written out: enum { Red, Rgb(r: u8, g: u8, b: u8) }
        let e = unwrap(&sym_type);
        let shown: Shown = match &*e {
            ResolvedType::Enum(e) => enum_text(e, TypeTextOpts::default()).into(),
            _ => sym_type.clone().into(),
        };
        let symbol_index = self.add_symbol(&decl.ident, MetaKind::Type, shown, decl.ident_span.start, SymbolMore::default());
        self.type_registry.register_with_symbol(&sym_type, symbol_index);
        for (index, v) in decl.variants.iter().enumerate() {
            let variant = check.symbols.get(&v.name);
            // One whose name an earlier declaration has is its enum's all the same
            // (queries' clashing_variant_at), and no symbol of the module: its
            // declaration is shown as its enum's variant, as its patterns are
            if check.left_out.contains(&v.id) {
                if let Some(declared) = e.as_enum().and_then(|e| e.variants.get(index)) {
                    let shown = variant_signature(declared, &decl.ident);
                    let type_index = self.type_registry.register_text(&shown);
                    self.add_hint(v.span.start, len16(&v.name), type_index, HintMore { value: Some(index.to_string()), parent_kind: Some(MetaKind::Variant), ..HintMore::default() });
                    if let Some(hint) = self.hints.get_mut(&self.line_map.position_key(v.span.start)) {
                        hint.declares = true;
                    }
                    continue;
                }
            }
            let Some(Symbol::Variant { ty: variant_type, index: variant_index }) = variant.map(|s| &**s) else { continue };
            if check.symbol_def_offsets.get(&v.name) != Some(&v.span.start) {
                continue;
            }
            // A payload variant as what it is constructed from: (r: u8) -> Color
            let declared = e.as_enum().and_then(|e| e.variants.get(*variant_index));
            let shown: Shown = match declared {
                Some(declared) if declared.fields.is_some() => variant_signature(declared, &decl.ident).into(),
                _ => variant_type.get().into(),
            };
            self.add_symbol(&v.name, MetaKind::Variant, shown, v.span.start, SymbolMore { value: Some(variant_index.to_string()), ..SymbolMore::default() });
        }
    }

    fn collect_def(&mut self, decl: &P<DefDecl>) {
        // A test's own is under its name and place: the module's of the name,
        // where there is one, is another
        let mangled_key = format!("{}${}", decl.ident, decl.span.start);
        let Some(sym) = self.check_result.symbols.get(mangled_key.as_str()).or_else(|| self.check_result.symbols.get(&decl.ident)).cloned() else { return };
        let Symbol::Def { ty, value, .. } = &*sym else { return };

        // Find the def name offset (after "def" keyword)
        let offset = self.find_def_ident_offset(decl);

        // Format the comptime value for display
        let value_str = match value {
            ComptimeValue::Int { value } => Some(value.to_string()),
            ComptimeValue::Float { value, .. } => Some(js_number(*value)),
            ComptimeValue::Bool { value } => Some(if *value { "true" } else { "false" }.to_string()),
            ComptimeValue::DataPtr { id } => self.literal_map.get(id).map(|entry| self.format_data_ref(entry, &ty.get())),
            _ => None,
        };

        let recorded = self.recorded_at(decl.span);
        self.add_symbol(&decl.ident, MetaKind::Def, ty.get().into(), offset, SymbolMore { value: value_str, known: Some(&decl.ident), recorded, ..SymbolMore::default() });
    }

    // Where the checker recorded a def or a data: where its declaration starts
    fn recorded_at(&self, span: Span) -> Option<Offset> {
        if self.check_result.references.contains_key(&span.start) {
            Some(span.start)
        } else {
            None
        }
    }

    fn collect_data(&mut self, decl: &P<DataDecl>) {
        // A test's own first, as for a def (see collect_def)
        let mangled_key = format!("{}${}", decl.ident, decl.span.start);
        let Some(sym) = self.check_result.symbols.get(mangled_key.as_str()).or_else(|| self.check_result.symbols.get(&decl.ident)).cloned() else { return };
        let Symbol::Def { ty, value, .. } = &*sym else { return };

        let offset = self.find_data_ident_offset(decl);

        let value_str = match value {
            ComptimeValue::DataPtr { id } => self.literal_map.get(id).map(|entry| self.format_data_ref(entry, &ty.get())),
            _ => None,
        };

        let recorded = self.recorded_at(decl.span);
        self.add_symbol(&decl.ident, MetaKind::Data, ty.get().into(), offset, SymbolMore { value: value_str, known: Some(&decl.ident), recorded, ..SymbolMore::default() });
    }

    fn find_data_info_for_expr(&self, expr: &Expr, ty: &Ty) -> Option<String> {
        // Try the expression itself
        if let Some(entry) = self.literal_id(expr).and_then(|id| self.literal_map.get(&id)) {
            let direct = self.format_data_ref(entry, ty);
            if !direct.is_empty() {
                return Some(direct);
            }
        }
        match expr {
            // Unwrap UnaryExpr (& or mut)
            Expr::Unary(expr) => self.find_data_info_for_expr(&expr.operand, ty),
            // Unwrap AnnotationExpr
            Expr::Annotation(expr) => self.find_data_info_for_expr(&expr.expr, ty),
            _ => None,
        }
    }

    fn format_data_ref(&self, reference: &DataRef, ty: &Ty) -> String {
        let u = unwrap(ty);
        let hex = format!("{:x}", reference.ptr as u64);
        if let ResolvedType::Pointer(u) = &*u {
            if u.pointee.as_array().is_some() {
                return format!("0x{hex}");
            }
        }
        format!("0x{hex} ({} bytes)", js_number(reference.len))
    }

    fn find_def_ident_offset(&self, decl: &DefDecl) -> Offset {
        self.find_keyword_ident_offset(decl.span.start, decl.span.end, "def")
    }

    fn find_data_ident_offset(&self, decl: &DataDecl) -> Offset {
        self.find_keyword_ident_offset(decl.span.start, decl.span.end, "data")
    }

    fn collect_global(&mut self, decl: &P<GlobalDecl>) {
        let Some(name) = self.pattern_ident(&decl.pattern) else { return };

        let Some(Symbol::Global { ty, .. }) = self.check_result.symbols.get(&name).map(|s| &**s) else { return };

        let offset = self.find_global_ident_offset(decl);
        self.add_symbol(&name, MetaKind::Global, ty.get().into(), offset, SymbolMore::default());
    }

    fn find_global_ident_offset(&self, decl: &GlobalDecl) -> Offset {
        decl.pattern.span().start
    }

    // The type the checker recorded for a binding (a parameter, a let, a loop
    // variable); in a generic's body, for its copy in the first instance.
    fn binding_type(&self, offset: Offset, kind: &str) -> Option<Ty> {
        self.check_result.types.get(&type_key(offset, kind)).or_else(|| if self.copies.is_some() { self.check_result.types.get(&type_key(offset.wrapping_add(self.shift), kind)) } else { None }).cloned()
    }

    // The node the checker's tables hold: in a generic's body, its copy.
    fn checked(&self, id: NodeId) -> Option<AnyNode> {
        self.copies.as_ref().and_then(|copies| copies.borrow().get(&id).cloned())
    }

    fn checked_func(&self, node: &P<FuncDecl>) -> P<FuncDecl> {
        match self.checked(node.id) {
            Some(AnyNode::FuncDecl(copy)) => copy,
            _ => node.clone(),
        }
    }

    fn checked_expr(&self, node: &Expr) -> Expr {
        self.checked(node.id()).and_then(|copy| copy.as_expr()).unwrap_or_else(|| node.clone())
    }

    fn expr_type(&self, expr: &Expr) -> Option<Ty> {
        self.check_result.expr_types.get(&self.checked_expr(expr).id()).cloned()
    }

    // Where the data of a literal is listed
    fn literal_id(&self, expr: &Expr) -> Option<Offset> {
        let literal = self.checked_expr(expr);
        let data_id = match &literal {
            Expr::Literal(e) => e.data_id.get(),
            Expr::Array(e) => e.data_id.get(),
            Expr::Repeat(e) => e.data_id.get(),
            _ => None,
        };
        Some(data_id.unwrap_or(literal.span().start))
    }

    fn add_symbol(&mut self, name: &str, kind: MetaKind, ty: Shown, offset: Offset, more: SymbolMore) -> usize {
        let SymbolMore { value, inline, known, recorded } = more;
        let known = known.unwrap_or(name);
        let type_index = match &ty {
            Shown::Text(text) => self.type_registry.register_text(text),
            Shown::Type(ty) => self.type_registry.register(ty),
        };
        let def_pos = self.line_map.position_key(offset);

        // Get doc comment - only for module-level declarations
        let mut doc: Option<String> = None;
        if matches!(kind, MetaKind::Func | MetaKind::Type | MetaKind::Unique | MetaKind::Global | MetaKind::Data | MetaKind::Def | MetaKind::Variant) {
            let decl_line = self.line_map.offset_to_position(offset).line;
            doc = find_doc_comment(&self.comments, decl_line);
        }

        // Get references - use checker's recorded definition offset, not the display offset
        // A name a generic declares is no name of the module: the checker holds
        // its uses by where it is declared.
        // A parameter or local is defined where it is displayed. A generic's
        // comptime parameters are its own names too, and are found by where
        // they are defined, never by name.
        let local = matches!(kind, MetaKind::Local | MetaKind::Param | MetaKind::Return | MetaKind::Typeparam | MetaKind::Comptime);
        let by_name = recorded.is_none() && self.copies.is_none() && !local;
        let named = recorded.or_else(|| if self.copies.is_some() || local { Some(offset) } else { self.check_result.symbol_def_offsets.get(known).copied() });
        // A declaration the checker recorded nowhere (one it refused, in a test,
        // or the same function imported again) is not the one listed at the
        // place the name has: that place, and its uses, are another's.
        let checker_def_offset = match named {
            Some(named) if by_name && self.symbol_index_by_def.contains_key(&named) => None,
            named => named,
        };
        let refs: &[Offset] = checker_def_offset.and_then(|at| self.check_result.references.get(&at)).map(|r| &r[..]).unwrap_or(&[]);
        let ref_positions: Vec<String> = refs.iter().map(|r| self.line_map.position_key(*r)).collect();

        let refused = (local || matches!(kind, MetaKind::Def | MetaKind::Global | MetaKind::Data)) && matches!(&ty, Shown::Type(ty) if is_refused_type(Some(ty)));
        let symbol = MetaSymbol {
            name: name.to_string(),
            kind,
            ty: type_index,
            def: def_pos,
            refs: ref_positions,
            doc: doc.filter(|d| !d.is_empty()),
            value: value.filter(|v| !v.is_empty()),
            inline,
            refused,
        };

        let index = self.symbols.len();
        self.symbols.push(symbol);
        if !local {
            if let Some(test) = self.in_test.clone() {
                let own = self.test_names.entry(test.id).or_insert_with(|| (test.clone(), IndexMap::default()));
                own.1.insert(known.to_string(), index);
                if !self.module_names.contains(known) {
                    self.symbol_index_by_name.insert(known.to_string(), index);
                }
            } else {
                self.symbol_index_by_name.insert(known.to_string(), index);
                self.module_names.insert(known.to_string());
            }
        }
        if let Some(at) = checker_def_offset {
            self.symbol_index_by_def.insert(at, index);
        }

        index
    }

    // === Generics ===

    // Each generic function and generic type of the module, also one a test
    // declares
    fn generics(&self) -> Vec<GenericDecl> {
        fn of(node: &AnyNode, found: &mut Vec<GenericDecl>) {
            match node {
                AnyNode::TestDecl(decl) => {
                    for item in &decl.children {
                        of(&AnyNode::from(item), found);
                    }
                }
                AnyNode::TypeFuncDecl(decl) => found.push(GenericDecl::TypeFunc(decl.clone())),
                AnyNode::FuncDecl(decl) if is_generic_decl(decl) => found.push(GenericDecl::Func(decl.clone())),
                _ => {}
            }
        }
        let mut found = Vec::new();
        for item in &self.module.decls {
            match item {
                Declaration::Export(e) => of(&AnyNode::from(&e.item), &mut found),
                item => of(&AnyNode::from(item), &mut found),
            }
        }
        found
    }

    // A generic's comptime parameters are its own names, defined where they
    // are declared and used in its body: symbols of their own, with a hint at
    // each place, which no instance has (an instance has its arguments in
    // their place). A generic type's fields are shown where they are declared.
    // A generic nothing has called has no instance to show its other names by:
    // its parameters, its results and the locals whose type is written are
    // shown with that type where they are declared.
    fn add_generic_names(&mut self) {
        let check = self.check_result;
        for decl in self.generics() {
            let own: Vec<P<ast::Field>> = match &decl {
                GenericDecl::TypeFunc(decl) => decl.params.clone(),
                GenericDecl::Func(decl) => match &decl.signature.input {
                    Type::Composite(input) => input.fields.clone(),
                    _ => Vec::new(),
                },
            };
            for param in &own {
                let Some(ident) = param.ident.as_ref().filter(|i| param.comptime && !i.is_empty()) else { continue };
                let at = param.ident_span.map_or(param.span.start, |s| s.start);
                let kind = if matches!(param.ty, Type::TypeType(_)) { MetaKind::Typeparam } else { MetaKind::Comptime };
                let symbol = self.add_symbol(ident, kind, self.span_text(param.ty.span()).into(), at, SymbolMore { known: Some(ident), recorded: Some(at), ..SymbolMore::default() });
                let places: Vec<Offset> = std::iter::once(at).chain(check.references.get(&at).into_iter().flatten().copied()).collect();
                for offset in places {
                    self.add_hint(offset, len16(ident), self.symbols[symbol].ty, with_symbol(Some(symbol)));
                }
            }
            let decl = match &decl {
                GenericDecl::TypeFunc(decl) => {
                    for field in fields_under(&AnyNode::from(&decl.body)) {
                        let type_index = self.type_registry.register_text(&self.span_text(field.ty.span()));
                        self.add_hint(field.span.start, len16(field.ident.as_deref().unwrap_or("")), type_index, HintMore::default());
                    }
                    continue;
                }
                GenericDecl::Func(decl) => decl,
            };
            if check.instances.iter().any(|inst| inst.of().id == decl.id) {
                continue;
            }
            let output: Vec<P<ast::Field>> = match &decl.signature.output {
                Type::Composite(output) => output.fields.clone(),
                _ => Vec::new(),
            };
            let results: IndexSet<Str> = output.iter().filter_map(|f| f.ident.clone().filter(|i| !i.is_empty())).collect();
            for field in output.iter().chain(own.iter().filter(|f| !f.comptime)) {
                let Some(ident) = field.ident.as_ref().filter(|i| !i.is_empty()) else { continue };
                if self.hints.contains_key(&self.line_map.position_key(field.span.start)) {
                    continue;
                }
                let kind = if results.contains(ident) { MetaKind::Return } else { MetaKind::Param };
                let symbol = self.add_symbol(ident, kind, self.span_text(field.ty.span()).into(), field.span.start, SymbolMore::default());
                self.add_hint(field.span.start, len16(ident), self.symbols[symbol].ty, HintMore { symbol: Some(symbol), input_param: kind == MetaKind::Param, ..HintMore::default() });
            }
            for stmt in written_lets(&AnyNode::from(&decl.body)) {
                let (Pattern::Ident(pattern), Some(ty)) = (&stmt.pattern, &stmt.ty) else { continue };
                let symbol = self.add_symbol(&pattern.name, MetaKind::Local, self.span_text(ty.span()).into(), pattern.span.start, SymbolMore::default());
                self.add_hint(pattern.span.start, len16(&pattern.name), self.symbols[symbol].ty, with_symbol(Some(symbol)));
            }
        }
    }

    // What the names of generics are in each instance: a generic's own names
    // are shown with the type they are declared with (written, or what it is in
    // terms of the type parameters), and with their type in each instance; a
    // call with the function it calls; a generic with its instances, a generic
    // type with its applications.
    fn annotate_instances(&mut self) {
        let keys: Vec<String> = self.hints.keys().cloned().collect();
        for key in keys {
            let Some(offset) = self.hint_offsets.get(&key).copied() else { continue };
            let hint = self.hints[&key].clone();
            // /^[a-zA-Z_][a-zA-Z0-9_-]*/ on the hint's text
            let text = self.slice(offset, offset + hint.len as Offset);
            let name: String = text.chars().enumerate().take_while(|(i, c)| c.is_ascii_alphabetic() || *c == '_' || (*i > 0 && (c.is_ascii_digit() || *c == '-'))).map(|(_, c)| c).collect();
            if name.is_empty() || name.len() != hint.len {
                continue;
            }
            let Some(info) = self.generic_info(offset, &name, &hint) else { continue };
            let mut hint = hint;
            if let Some(ty) = &info.ty {
                hint.ty = self.type_registry.register_text(ty);
            }
            if let Some(calls) = &info.calls {
                hint.calls = Some(calls.clone());
            }
            if let Some(as_) = &info.as_ {
                hint.as_ = Some(as_.clone());
            }
            if let Some(instances) = &info.instances {
                hint.instances = Some(instances.iter().map(|i| MetaHintInstance { in_: i.in_.clone(), ty: self.type_registry.register_text(&i.ty) }).collect());
            }
            if let Some(more) = info.more {
                hint.more = Some(more);
            }
            // A generic's own name is declared as it shows it at its declaration.
            if let Some(symbol) = hint.symbol.and_then(|index| self.symbols.get_mut(index)) {
                if info.ty.is_some() && symbol.def == key && symbol.kind != MetaKind::Func {
                    symbol.ty = hint.ty;
                }
            }
            self.hints[&key] = hint;
        }
    }

    fn generic_info(&self, offset: Offset, name: &str, hint: &MetaHint) -> Option<GenericInfo> {
        let (module, check) = (self.module, self.check_result);
        // A field after a point: in a generic's body, what it is in each instance
        if hint.expr.is_some() {
            return member_in(module, check, offset, &compact, &compact);
        }
        // Only what lies in a generic can be one of its own names.
        let generic = generic_around(module, check, offset).and_then(|_| generic_declaring(module, offset, name));
        if let Some(generic) = generic {
            if !read_as_module_name(check, offset) {
                return own_name(self.text, module, check, &generic, offset, name, &compact, &compact);
            }
        }
        if let Some(call) = call_of(self.text, module, check, offset, name) {
            return Some(call);
        }
        match hint.symbol.and_then(|symbol| self.generic_symbols.get(&symbol)) {
            Some(GenericDecl::Func(decl)) => Some(instances_listed(module, check, decl)),
            Some(GenericDecl::TypeFunc(decl)) => Some(applications_listed(check, decl, &compact)),
            None => None,
        }
    }

    // === Hints Generation ===

    fn generate_hints(&mut self) {
        let module = self.module;
        for decl in &module.decls {
            self.generate_hints_for_decl(decl);
        }
    }

    fn generate_hints_for_decl(&mut self, decl: &Declaration) {
        match decl {
            Declaration::Import(decl) => self.generate_hints_for_import(decl),
            Declaration::Export(decl) => match &decl.item {
                ExportItem::Func(item) => self.generate_hints_for_func(item),
                ExportItem::TypeFunc(item) => self.generate_hints_for_type_func(item),
                // MemoryDecl just specifies size, no hints needed
                _ => {}
            },
            Declaration::Func(decl) => self.generate_hints_for_func(decl),
            Declaration::TypeFunc(decl) => self.generate_hints_for_type_func(decl),
            Declaration::Type(decl) => self.generate_hints_for_type_decl(decl),
            Declaration::Enum(decl) => self.generate_hints_for_enum_decl(decl),
            Declaration::Data(decl) => self.generate_hints_for_data(decl),
            Declaration::Def(decl) => self.generate_hints_for_def(decl),
            Declaration::Global(decl) => self.generate_hints_for_global(decl),
            // Memory declarations just specify size, no hints needed
            Declaration::Memory(_) => {}
            Declaration::Test(decl) => self.generate_hints_for_test_decl(decl),
        }
    }

    fn generate_hints_for_test_decl(&mut self, decl: &P<TestDecl>) {
        // In the test, the names it declares are its own.
        let mut hidden: Vec<(String, Option<usize>)> = Vec::new();
        let own: Vec<(String, usize)> = self.test_names.get(&decl.id).map(|(_, own)| own.iter().map(|(k, v)| (k.clone(), *v)).collect()).unwrap_or_default();
        for (name, index) in own {
            hidden.push((name.clone(), self.symbol_index_by_name.get(&name).copied()));
            self.symbol_index_by_name.insert(name, index);
        }
        self.generate_hints_for_test_items(decl);
        for (name, index) in hidden.into_iter().rev() {
            match index {
                None => {
                    self.symbol_index_by_name.remove(&name);
                }
                Some(index) => {
                    self.symbol_index_by_name.insert(name, index);
                }
            }
        }
    }

    fn generate_hints_for_test_items(&mut self, decl: &P<TestDecl>) {
        // Collect locals from test body statements
        // The blocks of a loop, an if or a match, as in a function's body
        for item in &decl.children {
            // What a test holds besides its statements: TestDecl, ImportDecl,
            // DataDecl, DefDecl, FuncDecl, TypeFuncDecl
            match item {
                TestItem::Stmt(Statement::Func(_) | Statement::TypeFunc(_)) => {}
                TestItem::Stmt(stmt) => self.collect_locals_of_stmt(stmt),
                _ => {}
            }
        }
        for item in &decl.children {
            match item {
                TestItem::Test(item) => self.generate_hints_for_test_decl(item),
                TestItem::Stmt(Statement::Func(item)) => {
                    if self.check_result.nested.contains_key(&item.id) {
                        self.generate_hints_for_nested(item)
                    } else {
                        self.generate_hints_for_func(item)
                    }
                }
                TestItem::Data(item) => self.generate_hints_for_data(item),
                TestItem::Def(item) => self.generate_hints_for_def(item),
                TestItem::Import(item) => self.generate_hints_for_import(item),
                TestItem::Stmt(Statement::TypeFunc(_)) => {}
                TestItem::Stmt(item) => self.generate_hints_for_stmt(item),
            }
        }
    }

    // The symbol listed for the declaration the checker recorded at an offset,
    // of a kind: the one a declaration's own name is, where another one of the
    // name is listed after it (a test's function and its import of the name,
    // the second refused)
    // `at`: where the declaration's name is, which the symbol's own is
    fn own_symbol_at(&self, offset: Offset, kind: MetaKind, at: Offset) -> Option<usize> {
        let index = if self.check_result.references.contains_key(&offset) { self.symbol_index_by_def.get(&offset).copied() } else { None }?;
        let symbol = self.symbols.get(index)?;
        if symbol.kind == kind && symbol.def == self.line_map.position_key(at) {
            Some(index)
        } else {
            None
        }
    }

    fn generate_hints_for_import(&mut self, decl: &P<ImportDecl>) {
        let check = self.check_result;
        for item in &decl.items {
            match &item.item {
                ImportItemKind::Func(imported) => {
                    let name = imported.ident.clone().unwrap_or_else(|| item.name.clone());
                    let offset = self.find_import_func_offset(item, &name);
                    // (another module's generic is recorded where the item starts)
                    let symbol_index = match check.symbol_refs.get(&offset) {
                        Some(again) => self.symbol_index_by_def.get(again).copied(),
                        None => self
                            .own_symbol_at(imported.span.start, MetaKind::Func, offset)
                            .or_else(|| self.own_symbol_at(item.span.start, MetaKind::Func, offset))
                            .or_else(|| self.test_symbols.get(&imported.id).copied())
                            .or_else(|| self.symbol_index_by_name.get(&**check.func_names.get_id(imported.id).unwrap_or(&name)).copied()),
                    };
                    if let Some(symbol_index) = symbol_index {
                        self.add_hint(offset, len16(&name), self.symbols[symbol_index].ty, with_symbol(Some(symbol_index)));
                    }
                }
                ImportItemKind::TypeFunc(imported) => {
                    let name = &imported.ident;
                    if let Some(symbol_index) = self.symbol_index_by_name.get(&**name).copied() {
                        if matches!(check.symbols.get(name).map(|s| &**s), Some(Symbol::TypeFunc(_))) {
                            self.add_hint(self.find_import_func_offset(item, name), len16(name), self.symbols[symbol_index].ty, with_symbol(Some(symbol_index)));
                        }
                    }
                }
                ImportItemKind::Global(_) => {}
            }
        }
    }

    fn generate_hints_for_func(&mut self, decl: &P<FuncDecl>) {
        // Handle named functions: by its declaration, where the checker recorded
        // it there, and by its name otherwise (another declaration of the name
        // in its test, refused, is listed after it, see own_symbol_at)
        if let Some(ident) = decl.ident.as_ref().filter(|i| !i.is_empty()) {
            let offset = self.find_func_ident_offset(decl);
            let checked = self.checked_func(decl);
            let symbol_index = self
                .own_symbol_at(checked.span.start, MetaKind::Func, offset)
                .or_else(|| self.test_symbols.get(&checked.id).copied())
                .or_else(|| self.symbol_index_by_name.get(&**self.check_result.func_names.get_id(decl.id).unwrap_or(ident)).copied());
            if let Some(symbol_index) = symbol_index {
                // Hint for function name
                self.add_hint(offset, len16(ident), self.symbols[symbol_index].ty, with_symbol(Some(symbol_index)));
            }
            // Note: Hints for params/returns are added during collect_func
        }
        // The types its signature names: a generic type there has its applications
        self.generate_hints_for_type_expr(&decl.signature.input);
        self.generate_hints_for_type_expr(&decl.signature.output);
        self.generate_hints_for_body(decl);
    }

    fn generate_hints_for_type_func(&mut self, decl: &P<TypeFuncDecl>) {
        let Some(symbol_index) = self.symbol_index_by_name.get(&*decl.ident).copied() else { return };
        // One declared second declares nothing (2.9): its name is no use of the
        // first's either
        if !matches!(self.check_result.symbols.get(&decl.ident).map(|s| &**s), Some(Symbol::TypeFunc(_))) || self.check_result.left_out.contains(&decl.id) {
            return;
        }
        self.add_hint(self.type_func_ident_offset(decl), len16(&decl.ident), self.symbols[symbol_index].ty, with_symbol(Some(symbol_index)));
    }

    fn generate_hints_for_block(&mut self, block: &P<Block>) {
        for stmt in &block.stmts {
            self.generate_hints_for_stmt(stmt);
        }
    }

    fn generate_hints_for_body_of(&mut self, body: &ast::FuncBody) {
        if let ast::FuncBody::Block(body) = body {
            self.generate_hints_for_block(body);
        }
    }

    fn generate_hints_for_stmt(&mut self, stmt: &Statement) {
        match stmt {
            Statement::Func(stmt) => self.generate_hints_for_nested(stmt),
            Statement::Let(stmt) => {
                self.generate_hints_for_let_pattern(&stmt.pattern, stmt.value.as_ref());
                if let Some(ty) = &stmt.ty {
                    self.generate_hints_for_type_expr(ty);
                }
                if let Some(value) = &stmt.value {
                    self.generate_hints_for_expr(value);
                }
            }
            Statement::Set(stmt) => {
                self.generate_hints_for_set_pattern(&stmt.pattern);
                if let Some(ty) = &stmt.ty {
                    self.generate_hints_for_type_expr(ty);
                }
                self.generate_hints_for_expr(&stmt.value);
            }
            Statement::Expression(stmt) => self.generate_hints_for_expr(&stmt.expr),
            Statement::Return(stmt) => {
                if let Some(value) = &stmt.value {
                    self.generate_hints_for_expr(value);
                }
                if let Some(when) = &stmt.when {
                    self.generate_hints_for_expr(when);
                }
            }
            Statement::Assignment(stmt) => {
                // LValue can be IdentExpr, MemberExpr, IndexExpr, SliceExpr (a range filled or copied into), or Pattern
                if let LValue::Expr(target @ (Expr::Ident(_) | Expr::Member(_) | Expr::Index(_) | Expr::Slice(_))) = &stmt.target {
                    self.generate_hints_for_expr(target);
                }
                self.generate_hints_for_expr(&stmt.value);
            }
            Statement::While(stmt) => {
                self.generate_hints_for_expr(&stmt.condition);
                self.generate_hints_for_body_of(&stmt.body);
            }
            Statement::Loop(stmt) => self.generate_hints_for_body_of(&stmt.body),
            Statement::For(stmt) => {
                // Generate hints for the binding variables, in the order they are written
                let mut names = for_names(&stmt.binding);
                names.sort_by_key(|n| n.offset);
                for named in names {
                    if let Some(symbol_index) = self.symbol_index_by_def.get(&named.offset).copied() {
                        self.add_hint(named.offset, len16(&named.name), self.symbols[symbol_index].ty, with_symbol(Some(symbol_index)));
                    }
                }
                self.generate_hints_for_expr(&stmt.iterable);
                self.generate_hints_for_body_of(&stmt.body);
            }
            Statement::Assert(stmt) => self.generate_hints_for_expr(&stmt.expr),
            Statement::Defer(stmt) => self.generate_hints_for_expr(&stmt.expr),
            Statement::Break(stmt) => {
                if let Some(when) = &stmt.when {
                    self.generate_hints_for_expr(when);
                }
            }
            Statement::Continue(stmt) => {
                if let Some(when) = &stmt.when {
                    self.generate_hints_for_expr(when);
                }
            }
            Statement::TypeFunc(_) => {}
        }
    }

    fn generate_hints_for_let_pattern(&mut self, pattern: &Pattern, value: Option<&Expr>) {
        if let Pattern::Ident(ident) = pattern {
            if let Some(ty) = self.binding_type(ident.span.start, "IdentPattern") {
                let type_index = self.type_registry.register(&ty);
                let symbol_index = self.symbol_index_by_def.get(&ident.span.start).copied();
                let data_info = value.and_then(|value| self.find_data_info_for_expr(value, &ty));
                self.add_hint(ident.span.start, len16(&ident.name), type_index, HintMore { symbol: symbol_index, value: data_info, ..HintMore::default() });
            }
        } else {
            self.generate_hints_for_pattern(pattern);
        }
    }

    // The names a set assigns are uses of the variables they name
    fn generate_hints_for_set_pattern(&mut self, pattern: &Pattern) {
        let pattern = match pattern {
            Pattern::Ident(pattern) => {
                self.set_named(&pattern.name, pattern.span.start);
                return;
            }
            Pattern::Tuple(pattern) => pattern,
        };
        for element in &pattern.elements {
            match element.kind() {
                PatternElementKind::Named { field, binding, .. } => self.set_named(binding.as_ref().unwrap_or(field), named_part_at(element)),
                PatternElementKind::Positional { pattern } => self.generate_hints_for_set_pattern(pattern),
            }
        }
    }

    // `named` of generate_hints_for_set_pattern
    fn set_named(&mut self, name: &str, offset: Offset) {
        let symbol_index = self.check_result.symbol_refs.get(&offset).and_then(|def| self.symbol_index_by_def.get(def)).copied();
        if let Some(symbol_index) = symbol_index {
            self.add_hint(offset, len16(name), self.symbols[symbol_index].ty, with_symbol(Some(symbol_index)));
        }
    }

    fn generate_hints_for_pattern(&mut self, pattern: &Pattern) {
        match pattern {
            Pattern::Ident(pattern) => {
                if let Some(ty) = self.binding_type(pattern.span.start, "IdentPattern") {
                    let type_index = self.type_registry.register(&ty);
                    let symbol_index = self.symbol_index_by_def.get(&pattern.span.start).copied();
                    self.add_hint(pattern.span.start, len16(&pattern.name), type_index, with_symbol(symbol_index));
                }
            }
            Pattern::Tuple(pattern) => {
                for element in &pattern.elements {
                    match element.kind() {
                        PatternElementKind::Named { field, binding, .. } => {
                            // The hint is on the variable's name: the binding, or the field's
                            // name in the shorthand
                            let offset = named_part_at(element);
                            let Some(symbol_index) = self.symbol_index_by_def.get(&offset).copied() else { continue };
                            self.add_hint(offset, len16(binding.as_ref().unwrap_or(field)), self.symbols[symbol_index].ty, with_symbol(Some(symbol_index)));
                        }
                        // For positional, recurse into the nested pattern
                        PatternElementKind::Positional { pattern } => self.generate_hints_for_pattern(pattern),
                    }
                }
            }
        }
    }

    // A variant pattern names its variant, and each name it binds is a local,
    // defined where it is written, of its field's type
    fn generate_hints_for_variant_pattern(&mut self, pattern: &MatchPattern) {
        let (ty, span, elements) = match pattern.kind() {
            MatchPatternKind::Variant { ty, span } => (ty, *span, None),
            MatchPatternKind::Constructor { ty, span, elements } => (ty, *span, Some(elements)),
            _ => return,
        };
        let variant = self.used_symbol(ty, span.start);
        match variant {
            Some(variant) if self.check_result.symbol_refs.contains_key(&span.start) => {
                self.add_hint(span.start, len16(ty), self.symbols[variant].ty, with_symbol(Some(variant)));
            }
            _ => {
                // A variant of an enum the module does not declare (another module's)
                // is shown as that enum's, and is no symbol of the module, whatever of
                // the module is spelled like it.
                if let Some(foreign) = foreign_variant_at(self.check_result, span.start) {
                    let shown = variant_signature(&foreign.variant, &crate::types::type_to_string(&foreign.enum_type));
                    let type_index = self.type_registry.register_text(&shown);
                    self.add_hint(span.start, len16(ty), type_index, HintMore { value: Some(foreign.index.to_string()), parent_kind: Some(MetaKind::Variant), ..HintMore::default() });
                }
            }
        }
        let Some(elements) = elements else { return };
        for part in elements {
            let Some((name, at)) = part_binding(part) else { continue };
            // A name of a refused pattern is a refused value: its symbol has no
            // type to show (MetaSymbol.refused)
            let Some(ty) = self.binding_type(at, "Binding") else { continue };
            let symbol_index = match self.symbol_index_by_def.get(&at).copied() {
                Some(index) => index,
                None => self.add_symbol(&name, MetaKind::Local, ty.clone().into(), at, SymbolMore::default()),
            };
            let type_index = self.type_registry.register(&ty);
            self.add_hint(at, len16(&name), type_index, with_symbol(Some(symbol_index)));
        }
    }

    // The binding of an if let or elif let is a local, defined where its name stands
    fn generate_hints_for_if_let_binding(&mut self, pattern: Option<&MatchPattern>) {
        let Some(pattern) = pattern else { return };
        self.generate_hints_for_variant_pattern(pattern);
        let MatchPatternKind::Binding { name, span } = pattern.kind() else { return };
        let at = span.start;
        let Some(ty) = self.binding_type(at, "Binding") else { return };
        let symbol_index = match self.symbol_index_by_def.get(&at).copied() {
            Some(index) => index,
            None => self.add_symbol(name, MetaKind::Local, ty.clone().into(), at, SymbolMore::default()),
        };
        let type_index = self.type_registry.register(&ty);
        self.add_hint(at, len16(name), type_index, with_symbol(Some(symbol_index)));
    }

    // A literal's hint: its type, and where its data lies
    fn literal_hint(&mut self, expr: &Expr, ty: &Ty) {
        let type_index = self.type_registry.register(ty);
        let len = self.line_map.span_length(expr.span().start, expr.span().end);
        let data_info = self.literal_id(expr).and_then(|id| self.literal_map.get(&id)).map(|entry| self.format_data_ref(entry, ty));
        self.add_hint(expr.span().start, len, type_index, HintMore { value: data_info, ..HintMore::default() });
    }

    fn generate_hints_for_expr(&mut self, expr: &Expr) {
        let ty = self.expr_type(expr);

        // Where a def's name is written its value was put, which is the def
        // there, typed as that place needs. What the value holds is the def's
        // own, at the def's declaration.
        if let Some((index, at)) = self.def_used_at(expr) {
            let type_index = match &ty {
                Some(ty) => self.type_registry.register(ty),
                None => self.symbols[index].ty,
            };
            self.add_hint(at, len16(&self.symbols[index].name), type_index, with_symbol(Some(index)));
            return;
        }

        match expr {
            // sizeof(Shape) uses the type it measures
            Expr::Sizeof(expr) => self.generate_hints_for_type_expr(&expr.ty),

            Expr::Ident(expr) => self.generate_hints_for_ident(expr, ty),

            Expr::Literal(literal) => {
                let Some(ty) = ty else { return };
                // A single-quoted literal shows the codepoint it is.
                if let (true, ast::LiteralValue::Int { value, .. }) = (literal.quoted && self.source.is(literal.span.start as i64, '\''), &literal.value) {
                    let len = self.line_map.span_length(literal.span.start, literal.span.end);
                    let type_index = self.type_registry.register(&ty);
                    self.add_hint(literal.span.start, len, type_index, HintMore { value: Some(value.to_string()), ..HintMore::default() });
                    return;
                }
                self.literal_hint(expr, &ty);
            }

            Expr::Call(call) => {
                if !self.generate_hints_for_callee(call) {
                    self.generate_hints_for_expr(&call.callee);
                }
                // A shorthand `r:` stands for the variable r, which it is shown as:
                // the field it gives has its name after a point or before a value.
                for arg in &call.args {
                    let Some(value) = arg_value(arg) else { continue };
                    // In a generic's body a shorthand's variable is its copy's in the
                    // instance, which the checker typed
                    let copy: Option<P<Arg>> = if arg.value.is_some() {
                        None
                    } else {
                        match self.checked(arg.id) {
                            Some(AnyNode::Arg(copy)) => Some(copy),
                            _ => None,
                        }
                    };
                    if let Some(own) = copy.and_then(|copy| arg_value(&copy)) {
                        if let Some(copies) = &self.copies {
                            copies.borrow_mut().insert(value.id(), AnyNode::from(&own));
                        }
                    }
                    self.generate_hints_for_expr(&value);
                }
            }

            Expr::Binary(expr) => {
                self.generate_hints_for_expr(&expr.left);
                self.generate_hints_for_expr(&expr.right);
            }

            Expr::Unary(expr) => self.generate_hints_for_expr(&expr.operand),

            Expr::Member(member) => {
                self.generate_hints_for_expr(&member.object);
                let Some(ty) = ty else { return };
                if matches!(member.member, MemberAccess::Index { .. }) {
                    return;
                }
                let type_index = self.type_registry.register(&ty);
                let expr_text = self.span_text(member.span);
                match &member.member {
                    // Add hint for the member access itself
                    MemberAccess::Field { name } => {
                        // Find member name position by searching for ".name" in the expression span
                        if let Some(dot_idx) = last_index_of(&expr_text, &format!(".{name}")) {
                            let member_offset = member.span.start + dot_idx + 1; // +1 to skip the dot
                            // Compute compile-time value for .len and .wid on indexed types
                            let mut comptime_value: Option<String> = None;
                            if let Some(obj_type) = self.expr_type(&member.object) {
                                // Get the array/slice type (either directly or through pointer)
                                let array_type: Option<Ty> = match &*obj_type {
                                    ResolvedType::Array(_) | ResolvedType::Slice(_) => Some(obj_type.clone()),
                                    ResolvedType::Pointer(p) if matches!(&*p.pointee, ResolvedType::Array(_) | ResolvedType::Slice(_)) => Some(p.pointee.clone()),
                                    _ => None,
                                };
                                if let Some(array_type) = array_type {
                                    if &**name == "len" {
                                        // For arrays, get length from sizes[0]
                                        if let Some(ArraySize::Fixed(n)) = array_type.as_array().and_then(|a| a.sizes.as_ref()).and_then(|sizes| sizes.first()) {
                                            comptime_value = Some(js_number(*n));
                                        }
                                        // Slices have runtime length, no comptime value
                                    } else if &**name == "wid" {
                                        let element = match &*array_type {
                                            ResolvedType::Array(a) => a.element.clone(),
                                            ResolvedType::Slice(s) => s.element.clone(),
                                            _ => unreachable!("an array or a slice"),
                                        };
                                        if let Some(elem_size) = byte_size(&table_row(&obj_type).unwrap_or(element)) {
                                            comptime_value = Some(js_number(elem_size));
                                        }
                                    }
                                }
                            }
                            // Find the root identifier's symbol kind for display (e.g., "input c.y" vs just "c.y")
                            let root_ident = find_root_ident(expr);
                            let parent_kind = root_ident.and_then(|root| self.used_symbol(&root.name, root.span.start)).and_then(|index| self.symbols.get(index)).map(|s| s.kind);
                            // Use simplified expression for cleaner hover display
                            let simplified_expr = simplify_expr(expr, &self.source);
                            // Include expression start column for full-expression highlighting
                            let expr_start_col = self.line_map.offset_to_position(member.span.start).col;
                            self.add_hint(
                                member_offset,
                                len16(name),
                                type_index,
                                HintMore { value: comptime_value, expr: Some(simplified_expr), parent_kind, expr_start: Some(expr_start_col), ..HintMore::default() },
                            );
                        }
                    }
                    // Handle deref: .* - show full expression context
                    MemberAccess::Deref => {
                        if let Some(dot_star_idx) = last_index_of(&expr_text, ".*") {
                            let member_offset = member.span.start + dot_star_idx + 1; // position of *
                            let simplified_expr = simplify_expr(expr, &self.source);
                            let expr_start_col = self.line_map.offset_to_position(member.span.start).col;
                            self.add_hint(member_offset, 1, type_index, HintMore { expr: Some(simplified_expr), expr_start: Some(expr_start_col), ..HintMore::default() });
                        }
                    }
                    // Handle type punning: .u8, .u32, etc. - show the resolved type after punning
                    MemberAccess::Type { .. } => {
                        if let Some(dot_idx) = last_index_of(&expr_text, ".") {
                            let member_offset = member.span.start + dot_idx + 1; // +1 to skip the dot
                            let type_name_len = len16(&expr_text) - dot_idx as usize - 1;
                            let simplified_expr = simplify_expr(expr, &self.source);
                            let expr_start_col = self.line_map.offset_to_position(member.span.start).col;
                            self.add_hint(member_offset, type_name_len, type_index, HintMore { expr: Some(simplified_expr), expr_start: Some(expr_start_col), ..HintMore::default() });
                        }
                    }
                    MemberAccess::Index { .. } => {}
                }
            }

            Expr::Index(index) => {
                self.generate_hints_for_expr(&index.object);
                self.generate_hints_for_expr(&index.index);
                // Add hints for the brackets showing the element type (result of indexing)
                if let Some(ty) = ty {
                    let type_index = self.type_registry.register(&ty);
                    let expr_text = self.span_text(index.span);
                    let open_bracket_idx = index_of(&expr_text, "[");
                    let close_bracket_idx = last_index_of(&expr_text, "]");
                    // Use simplified expression for cleaner hover display
                    let simplified_expr = simplify_expr(expr, &self.source);
                    if let Some(at) = open_bracket_idx {
                        self.add_hint(index.span.start + at, 1, type_index, HintMore { expr: Some(simplified_expr.clone()), ..HintMore::default() });
                    }
                    if let Some(at) = close_bracket_idx {
                        self.add_hint(index.span.start + at, 1, type_index, HintMore { expr: Some(simplified_expr), ..HintMore::default() });
                    }
                }
            }

            // A range: what it is of and its bounds are code like any other
            Expr::Slice(expr) => {
                self.generate_hints_for_expr(&expr.object);
                if let Some(start) = &expr.start {
                    self.generate_hints_for_expr(start);
                }
                if let Some(end) = &expr.end {
                    self.generate_hints_for_expr(end);
                }
            }

            Expr::Tuple(tuple) => {
                // 'ok' shows the codepoints it is, (111, 107).
                if let (Some(ty), true) = (&ty, tuple.quoted) {
                    let codepoints: Vec<String> = tuple
                        .elements
                        .iter()
                        .map(|e| match &e.value {
                            Some(Expr::Literal(literal)) => match &literal.value {
                                ast::LiteralValue::Int { value, .. } => value.to_string(),
                                _ => "?".to_string(),
                            },
                            _ => "?".to_string(),
                        })
                        .collect();
                    let len = self.line_map.span_length(tuple.span.start, tuple.span.end);
                    let type_index = self.type_registry.register(ty);
                    self.add_hint(tuple.span.start, len, type_index, HintMore { value: Some(format!("({})", codepoints.join(", "))), ..HintMore::default() });
                }
                for elem in &tuple.elements {
                    if let Some(value) = &elem.value {
                        self.generate_hints_for_expr(value);
                    } else if let Some(name) = elem.name.as_ref().filter(|n| !n.is_empty()) {
                        // Shorthand syntax: (d:, a:) - generate hint for implicit variable reference
                        if let Some(symbol_index) = self.used_symbol(name, elem.span.start) {
                            self.add_hint(elem.span.start, len16(name), self.symbols[symbol_index].ty, with_symbol(Some(symbol_index)));
                        }
                    }
                }
            }

            Expr::Array(array) => {
                // Record hint for the array literal itself (comptime_list type)
                if let Some(ty) = &ty {
                    self.literal_hint(expr, ty);
                }
                for elem in &array.elements {
                    self.generate_hints_for_expr(elem);
                }
            }

            Expr::Repeat(repeat) => {
                // Add hint for repeat literal with data section info
                if let Some(ty) = &ty {
                    self.literal_hint(expr, ty);
                }
                // Recurse into value expression (e.g., 0:u8)
                self.generate_hints_for_expr(&repeat.value);
                // Generate hint for the count (e.g., 1024), or the def whose name
                // is written there
                let count_type = self.expr_type(&repeat.count);
                if self.def_used_at(&repeat.count).is_some() {
                    self.generate_hints_for_expr(&repeat.count);
                } else if let Some(count_type) = count_type {
                    let type_index = self.type_registry.register(&count_type);
                    let span = repeat.count.span();
                    let len = self.line_map.span_length(span.start, span.end);
                    self.add_hint(span.start, len, type_index, HintMore::default());
                }
            }

            Expr::Group(expr) => self.generate_hints_for_expr(&expr.expr),

            Expr::If(expr) => {
                self.generate_hints_for_if_let_binding(expr.pattern.as_ref());
                self.generate_hints_for_expr(&expr.condition);
                self.generate_hints_for_body_of(&expr.then_branch);
                for elif in &expr.elifs {
                    self.generate_hints_for_if_let_binding(elif.pattern.as_ref());
                    self.generate_hints_for_expr(&elif.condition);
                    self.generate_hints_for_body_of(&elif.then_branch);
                }
                if let Some(else_) = &expr.else_ {
                    self.generate_hints_for_body_of(else_);
                }
            }

            Expr::Coalesce(expr) => {
                self.generate_hints_for_expr(&expr.expr);
                self.generate_hints_for_expr(&expr.fallback);
            }

            Expr::Match(expr) => {
                self.generate_hints_for_expr(&expr.subject);
                for arm in &expr.arms {
                    for pattern in &arm.patterns {
                        self.generate_hints_for_variant_pattern(pattern);
                    }
                    match &arm.body {
                        ast::ArmBody::Body(ast::FuncBody::Block(body)) => self.generate_hints_for_block(body),
                        ast::ArmBody::Body(ast::FuncBody::Arrow(body)) => self.generate_hints_for_expr(&body.expr),
                        ast::ArmBody::Expr(body) => self.generate_hints_for_expr(body),
                    }
                }
            }

            Expr::Cast(expr) => {
                self.generate_hints_for_expr(&expr.expr);
                self.generate_hints_for_type_expr(&expr.ty);
            }

            Expr::Annotation(expr) => {
                self.generate_hints_for_expr(&expr.expr);
                self.generate_hints_for_type_expr(&expr.ty);
            }

            Expr::Type(_) | Expr::SizeofData(_) => {}
        }
    }

    // generate_hints_for_expr, for an identifier
    fn generate_hints_for_ident(&mut self, expr: &P<IdentExpr>, ty: Option<Ty>) {
        let (start, len) = (expr.span.start, len16(&expr.name));
        // A name that is none where it is used (a function only a test
        // declares, given outside the test) has nothing to show
        if self.check_result.unseen.contains(&start) {
            return;
        }
        let symbol_index = self.used_symbol(&expr.name, start);
        // A refused value has no type to show: the use of a refused local is
        // that local (MetaSymbol.refused), a type's name where a value is
        // wanted (a type argument, a method call's receiver) is the type,
        // and anything else has no hint.
        if is_refused_type(ty.as_ref()) {
            if let Some(symbol) = symbol_index.and_then(|index| self.symbols.get(index)) {
                self.add_hint(start, len, symbol.ty, with_symbol(symbol_index));
            }
            return;
        }
        // A variant is its own enum's, whatever its place expects (where that
        // is another enum, the error says so).
        if let Some(index) = symbol_index.filter(|index| self.symbols[*index].kind == MetaKind::Variant) {
            self.add_hint(start, len, self.symbols[index].ty, with_symbol(Some(index)));
            return;
        }
        // A function with a parameter or a result of a type that did not
        // resolve is shown as it is written, at a call as at its name
        if let Some(written) = self.written_call(start, ty.as_ref()) {
            self.add_hint(start, len, written, with_symbol(symbol_index));
            return;
        }
        if let (Some(index), Some(ty)) = (symbol_index, &ty) {
            if self.symbols[index].kind == MetaKind::Func && refused_signature(ty) {
                self.add_hint(start, len, self.symbols[index].ty, with_symbol(Some(index)));
                return;
            }
        }
        // Check for builtin functions when no symbol is found
        let effective_type = ty.or_else(|| builtin_signature(&expr.name));
        if let Some(effective_type) = effective_type {
            let type_index = self.type_registry.register(&effective_type);
            self.add_hint(start, len, type_index, with_symbol(symbol_index));
        } else if let Some(index) = symbol_index.filter(|index| matches!(self.symbols[*index].kind, MetaKind::Type | MetaKind::Unique)) {
            // A type's name given for a comptime type parameter, size-of(Point),
            // has no type of its own: it is the type, shown as its symbol is.
            self.add_hint(start, len, self.symbols[index].ty, with_symbol(Some(index)));
        }
    }

    // The hint for the function a call names, where the checker found the call
    // to mean another than the one written: x.f(a), which is the call f(x, a),
    // and a call of a function that shares its name. The hint is at the name
    // and carries the function that is called. False where the call is as
    // written.
    fn generate_hints_for_callee(&mut self, expr: &P<ast::CallExpr>) -> bool {
        let check = self.check_result;
        let callee = &expr.callee;
        let checked_call = self.checked(expr.id).map_or(expr.id, |copy| copy.id().unwrap_or(expr.id));
        let Some(LoweredCall::Call(meant)) = check.calls.get(&checked_call) else { return false };
        let Expr::Ident(meant_callee) = &meant.callee else { return false };
        let method: Option<Str> = match callee {
            Expr::Member(callee) => match &callee.member {
                MemberAccess::Field { name } => Some(name.clone()),
                _ => None,
            },
            _ => None,
        };
        let name: Str = match (&method, callee) {
            (Some(method), _) => method.clone(),
            (None, Expr::Ident(callee)) => callee.name.clone(),
            _ => return false,
        };
        // The function of the module that ends up called: f(x, a) may itself
        // stand for one of several functions f. An instance is no symbol; its
        // generic is.
        let last = last_call(check, meant);
        let called: Str = match &last.callee {
            Expr::Ident(callee) => callee.name.clone(),
            _ => name.clone(),
        };
        // Where the checker recorded which declaration the name is (a generic's
        // call, also where a second generic of the name was refused, a generic's
        // nested function), that one: for x.f(a), at the call f(x, a) it built,
        // which starts at the method's name. In a generic's body it is recorded
        // at the generic's own offset, for the first instance (these hints').
        let at = if method.is_none() { self.checked_expr(callee).span().start } else { meant_callee.span.start };
        let recorded = check.symbol_refs.get(&at.wrapping_sub(self.shift));
        let symbol_index = recorded.and_then(|recorded| self.symbol_index_by_def.get(recorded)).or_else(|| self.symbol_index_by_name.get(&*called)).or_else(|| self.symbol_index_by_name.get(&*name)).copied();
        if let (Some(_), Expr::Member(callee)) = (&method, callee) {
            self.generate_hints_for_expr(&callee.object);
        }
        // The checker typed the callee it resolved: f of f(x, a), or the name as written.
        let typed = if method.is_some() { meant_callee.id } else { self.checked_expr(callee).id() };
        let ty = check.expr_types.get(&typed).cloned().or_else(|| builtin_signature(&name));
        if let Some(ty) = ty {
            let offset = if method.is_some() { callee.span().end - utf16_len(&name) } else { callee.span().start };
            let type_index = match self.written_call(offset, Some(&ty)) {
                Some(written) => written,
                None => self.type_registry.register(&ty),
            };
            self.add_hint(offset, len16(&name), type_index, with_symbol(symbol_index));
        }
        true
    }

    // The type a call of a function with a parameter or a result of a type
    // that did not resolve is shown with: each such part as the function the
    // call means writes it, the rest as the call has it (`(x:u32,y:Nope)->u32`
    // for gen(z, 1), of `gen(comptime T: type, x: T, y: Nope) -> T`). None for
    // any other call.
    fn written_call(&mut self, offset: Offset, ty: Option<&Ty>) -> Option<usize> {
        let ty = ty.filter(|ty| refused_signature(ty))?;
        let func = ty.as_func()?;
        let decl: FuncLike = called_decl(self.module, self.check_result, offset)?;
        let signature = Some(decl.signature());
        let part = |name: &Option<Str>, text: String| match name.as_ref().filter(|n| !n.is_empty()) {
            Some(name) => format!("{name}:{text}"),
            None => text,
        };
        let params = func.params.iter().enumerate().map(|(i, p)| part(&p.name, written_param(self.text, signature, p, i))).collect::<Vec<_>>().join(",");
        let results: Vec<String> = func.returns.iter().enumerate().map(|(i, r)| part(&r.name, written_result(self.text, signature, i, &r.ty))).collect();
        let returns = if results.is_empty() {
            "()".to_string()
        } else if results.len() == 1 && func.returns[0].name.as_ref().is_none_or(|n| n.is_empty()) {
            results[0].clone()
        } else {
            format!("({})", results.join(","))
        };
        Some(self.type_registry.register_text(&format!("({params})->{returns}")))
    }

    fn generate_hints_for_type_expr(&mut self, ty: &Type) {
        match ty {
            Type::Ref(ty) => {
                if let Some(symbol_index) = self.symbol_index_by_name.get(&*ty.name).copied() {
                    self.add_hint(ty.span.start, len16(&ty.name), self.symbols[symbol_index].ty, with_symbol(Some(symbol_index)));
                }
            }
            // A generic type applied: its name is the generic type's, and its
            // arguments are types of their own.
            Type::Apply(ty) => {
                if let Some(symbol_index) = self.symbol_index_by_name.get(&*ty.name).copied() {
                    if matches!(self.check_result.symbols.get(&ty.name).map(|s| &**s), Some(Symbol::TypeFunc(_))) {
                        self.add_hint(ty.span.start, len16(&ty.name), self.symbols[symbol_index].ty, with_symbol(Some(symbol_index)));
                    }
                }
                for arg in &ty.args {
                    if let TypeArg::Type(arg) = arg {
                        self.generate_hints_for_type_expr(arg);
                    }
                }
            }
            // Recurse into compound types
            Type::Optional(ty) => self.generate_hints_for_type_expr(&ty.ty),
            Type::Pointer(ty) => self.generate_hints_for_type_expr(&ty.pointee),
            Type::Indexed(ty) => self.generate_hints_for_type_expr(&ty.element),
            Type::Composite(ty) => {
                for field in &ty.fields {
                    self.generate_hints_for_type_expr(&field.ty);
                }
            }
            _ => {}
        }
    }

    fn generate_hints_for_type_decl(&mut self, decl: &P<TypeDecl>) {
        let symbol_index = self.symbol_index_by_name.get(&*decl.ident.name).copied();
        // One declared second declares nothing (2.9): its name is no use of the
        // first's either
        if let Some(symbol_index) = symbol_index.filter(|_| !self.check_result.left_out.contains(&decl.id)) {
            self.add_hint(decl.ident.span.start, len16(&decl.ident.name), self.symbols[symbol_index].ty, with_symbol(Some(symbol_index)));
        }
        // A name for a type (type Hue = Color) uses the type it names. (A
        // struct's fields name theirs, which are found where they are written.)
        if matches!(decl.ty, Type::Ref(_) | Type::Apply(_)) {
            self.generate_hints_for_type_expr(&decl.ty);
        }
    }

    // An enum's name and each of its variants' are where they are declared,
    // and the types its payloads name are uses of those types. A name refused
    // by the check of capitalised names is the first one's, which has its hint
    // there: nothing is added for it.
    fn generate_hints_for_enum_decl(&mut self, decl: &P<EnumDecl>) {
        let check = self.check_result;
        let own = |name: &str, at: Offset| check.symbol_def_offsets.get(name) == Some(&at);
        if let Some(enum_index) = self.symbol_index_by_name.get(&*decl.ident).copied() {
            if own(&decl.ident, decl.ident_span.start) {
                self.add_hint(decl.ident_span.start, len16(&decl.ident), self.symbols[enum_index].ty, with_symbol(Some(enum_index)));
            }
        }
        for v in &decl.variants {
            if let Some(variant_index) = self.symbol_index_by_name.get(&*v.name).copied() {
                if own(&v.name, v.span.start) {
                    self.add_hint(v.span.start, len16(&v.name), self.symbols[variant_index].ty, with_symbol(Some(variant_index)));
                }
            }
            for field in v.fields.as_deref().unwrap_or(&[]) {
                self.generate_hints_for_type_expr(&field.ty);
            }
        }
    }

    fn generate_hints_for_def(&mut self, decl: &P<DefDecl>) {
        // Its own symbol: a test may declare one of a name another test declares
        let symbol_index = self.symbol_index_by_def.get(&decl.span.start).or_else(|| self.symbol_index_by_name.get(&*decl.ident)).copied();
        if let Some(symbol_index) = symbol_index {
            let (ty, value) = (self.symbols[symbol_index].ty, self.symbols[symbol_index].value.clone());
            let offset = self.find_def_ident_offset(decl);
            self.add_hint(offset, len16(&decl.ident), ty, HintMore { symbol: Some(symbol_index), value, ..HintMore::default() });
        }
        self.generate_hints_for_expr(&decl.value);
    }

    fn generate_hints_for_data(&mut self, decl: &P<DataDecl>) {
        // Its own symbol: a test may declare one of a name another test declares
        let symbol_index = self.symbol_index_by_def.get(&decl.span.start).or_else(|| self.symbol_index_by_name.get(&*decl.ident)).copied();
        if let Some(symbol_index) = symbol_index {
            let (ty, value) = (self.symbols[symbol_index].ty, self.symbols[symbol_index].value.clone());
            let offset = self.find_data_ident_offset(decl);
            self.add_hint(offset, len16(&decl.ident), ty, HintMore { symbol: Some(symbol_index), value, ..HintMore::default() });
        }
        // The types its type names are uses of them
        if let Some(ty) = &decl.ty {
            self.generate_hints_for_type_expr(ty);
        }
        self.generate_hints_for_expr(&decl.value);
    }

    fn generate_hints_for_global(&mut self, decl: &P<GlobalDecl>) {
        if let Some(name) = self.pattern_ident(&decl.pattern) {
            if let Some(symbol_index) = self.symbol_index_by_name.get(&*name).copied() {
                let offset = self.find_global_ident_offset(decl);
                self.add_hint(offset, len16(&name), self.symbols[symbol_index].ty, with_symbol(Some(symbol_index)));
            }
        }
        if let Some(ty) = &decl.ty {
            self.generate_hints_for_type_expr(ty);
        }
        if let Some(value) = &decl.value {
            self.generate_hints_for_expr(value);
        }
    }

    fn pattern_ident(&self, pattern: &Pattern) -> Option<Str> {
        match pattern {
            Pattern::Ident(pattern) if !pattern.name.is_empty() => Some(pattern.name.clone()),
            _ => None,
        }
    }

    // The def whose name is written where this expression is, and where its
    // name is: the copy of its value the parser put there (Module.def_uses),
    // which the checker recorded as a use of it, also one the parser negated
    // (-k, a literal from the minus on). Not what the copy holds, nor an
    // expression that only starts there.
    fn def_used_at(&self, expr: &Expr) -> Option<(usize, Offset)> {
        if matches!(expr, Expr::Ident(_)) {
            return None;
        }
        let mut at = expr.span().start as i64;
        if self.source.is(at, '-') {
            at += 1;
            while self.source.at(at).is_some_and(is_js_space) {
                at += 1;
            }
        }
        let at = at as Offset;
        let declared = self.check_result.symbol_refs.get(&at)?;
        let index = *self.symbol_index_by_def.get(declared)?;
        let symbol = self.symbols.get(index)?;
        if symbol.kind != MetaKind::Def || expr.span().end as i64 - at as i64 != utf16_len(&symbol.name) as i64 {
            return None;
        }
        Some((index, at))
    }

    // The symbol a name used at an expression is: the one defined where the
    // checker found it defined, or else, for a name the checker recorded no
    // use of, the module's name.
    fn used_symbol(&self, name: &str, start: Offset) -> Option<usize> {
        if let Some(def) = self.check_result.symbol_refs.get(&start) {
            return self.symbol_index_by_def.get(def).copied();
        }
        // A name the checker found nothing for is, by its name, no test's own
        // outside that test: module code that names a test's data or def is
        // told the name is unknown, and the editor finds nothing there either
        let index = self.symbol_index_by_name.get(name).copied()?;
        match self.test_of_symbol(index) {
            Some(test) if start < test.span.start || start >= test.span.end => None,
            _ => Some(index),
        }
    }

    // The test that declares a symbol, where one does (test_names)
    fn test_of_symbol(&self, index: usize) -> Option<&P<TestDecl>> {
        self.test_names.values().find(|(_, own)| own.values().any(|i| *i == index)).map(|(test, _)| test)
    }

    fn add_hint(&mut self, offset: Offset, len: usize, type_index: usize, more: HintMore) {
        if let Some(within) = self.within {
            if offset < within.start || offset >= within.end {
                return;
            }
        }
        let key = self.line_map.position_key(offset);
        self.hint_offsets.insert(key.clone(), offset);
        let HintMore { symbol, value, expr, parent_kind, input_param, expr_start } = more;
        let hint = MetaHint { len, ty: type_index, symbol, value, expr, expr_start, parent_kind, input_param, ..MetaHint::default() };
        self.hints.insert(key, hint);
    }
}

// Find the root identifier of a member expression chain (e.g., "c" for "c.x.y")
fn find_root_ident(expr: &Expr) -> Option<&P<IdentExpr>> {
    match expr {
        Expr::Ident(expr) => Some(expr),
        Expr::Member(expr) => find_root_ident(&expr.object),
        Expr::Index(expr) => find_root_ident(&expr.object),
        _ => None,
    }
}

// === Type Registry ===

#[derive(Default)]
struct TypeRegistry {
    types: Vec<MetaType>,
    type_index: HashMap<String, usize>,
}

impl TypeRegistry {
    fn register(&mut self, ty: &Ty) -> usize {
        // For named types (type aliases), register the underlying type
        // which already has the symbol reference from collect_type_decl
        if let ResolvedType::Named(named) = &**ty {
            return self.register(&named.ty);
        }

        self.register_text(&compact(ty))
    }

    // A type that exists only as text: the signature of a generic function
    fn register_text(&mut self, key: &str) -> usize {
        if let Some(existing) = self.type_index.get(key) {
            return *existing;
        }
        let index = self.types.len();
        self.types.push(MetaType { ty: key.to_string(), symbol: None });
        self.type_index.insert(key.to_string(), index);
        index
    }

    fn register_with_symbol(&mut self, ty: &Ty, symbol_index: usize) -> usize {
        let key = compact(ty);
        if let Some(existing) = self.type_index.get(&key).copied() {
            // Update existing entry with symbol reference
            self.types[existing].symbol = Some(symbol_index);
            return existing;
        }

        let index = self.types.len();
        self.types.push(MetaType { ty: key.clone(), symbol: Some(symbol_index) });
        self.type_index.insert(key, index);
        index
    }
}

// The named fields written under a type, at any depth: the fields of a
// generic type's body, each where its name stands
fn fields_under(ty: &AnyNode) -> Vec<P<ast::Field>> {
    let mut found = Vec::new();
    ty.walk(&mut |node| {
        if let AnyNode::Field(n) = node {
            if n.ident.is_some() {
                found.push(n.clone());
            }
        }
        true
    });
    found
}

// The lets of a body that write the type of the one name they declare
fn written_lets(node: &AnyNode) -> Vec<P<ast::LetStmt>> {
    let mut found = Vec::new();
    node.walk(&mut |node| {
        if let AnyNode::LetStmt(n) = node {
            if n.ty.is_some() && matches!(n.pattern, Pattern::Ident(_)) {
                found.push(n.clone());
            }
        }
        true
    });
    found
}
