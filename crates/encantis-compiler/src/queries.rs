//! Query layer for Encantis — pure functions over parsed/checked programs:
//! the port of `packages/compiler/queries.ts`.
//! Used by both the LSP server and the CLI.
//!
//! A result is a struct; `to_json` gives what TypeScript's object is under
//! `JSON.stringify`, its keys in the order JavaScript lists them.
//!
//! Each query makes the tables it asks the check by offset (`instances`).
//! Who asks many of one module and check opens `instances::cached(module,
//! check, || ..)` around them, and the tables are made once.

use std::rc::Rc;

use crate::hash::{IndexMap, IndexSet};
use serde_json::{json, Map, Value};

use crate::ast::{self, fresh_id, Declaration, ExportItem, FuncDecl, FuncSignature, ImportItemKind, MatchPatternElement, MatchPatternKind, Module, Offset, TestDecl, Type, P};
use crate::ast_any::AnyNode;
use crate::checker::{
    declared_name, field_named_at, foreign_variant_at, generic_around, generic_declaring, is_refused_type, read_as_module_name, refused_binding_at, shown_type_text, spell_string, typecheck,
    ComptimeValue, FuncLike, LoweredCall, NestedFunc, Sym, Symbol, TypeCheckResult, INSTANCE_STRIDE,
};
use crate::comments::in_comment_or_quote;
use crate::codegen::type_to_wasm;
use crate::instances::{
    applications_listed, binding_type_at, cached, call_of, file_name, ident_type_at, instances_listed, js_slice, last_call, member_in, member_type_at, own_name, write_plain, GenericInfo, PerInstance, Src,
};
use crate::loader::ReadFile;
use crate::parser::{parse, ParseOptions};
use crate::types::{byte_size, enum_text, is_value_array, type_equals, type_to_string, unwrap, variant_signature, ArraySize, ResolvedField, ResolvedType, Ty, TypeTextOpts};
use crate::utils::{js_number, utf16_len};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Location {
    pub offset: Offset,
    pub length: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefinitionResult {
    pub name: String,
    pub location: Location,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HoverResult {
    pub name: String,
    pub ty: String,
    pub kind: String,
    pub value: Option<String>,
    // The function a call at this name calls, where the name alone does not
    // say it: an instance of a generic (index_of(T = u32)), or the function a
    // comptime function parameter stands for
    pub calls: Option<String>,
    // For a method call x.f(a), the call it is: f(x, a)
    /// TypeScript `as`
    pub as_: Option<String>,
    // What the name is in each instance there is: in a generic's body, of the
    // generic it is in; for a generic, its own instances; for a generic type
    // and its own names, its applications. Instances in which it is the same
    // are listed together, and `more` counts those past the ones listed.
    pub instances: Option<Vec<PerInstance>>,
    pub more: Option<usize>,
    // A nested function: the function whose body declares it, and what it
    // captures, with what of that it writes (reference 3.4)
    pub nested_in: Option<String>,
    pub captures: Option<String>,
    // A nested function in a generic's body, which is nested in each of its
    // instances, is nested in the generic, its type written in the generic's
    // terms, and has in each instance that one's signature and captures what
    // that one's functions capture: listed per instance, those alike together
    // (the instance labels, what they capture, and their signature where it
    // is not the one the generic writes)
    pub captures_in: Option<Vec<CapturesIn>>,
    // A variable a nested function uses, where it is used there: the function
    // that declares it
    pub captured_from: Option<String>,
    /// Whether `as` comes before `calls` among the object's keys (a call in
    /// a generic's body, see `GenericInfo::as_first`)
    pub as_first: bool,
}

/// An entry of `HoverResult::captures_in`:
/// TypeScript `PerInstance & { signature?: string }`
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturesIn {
    pub in_: Vec<String>,
    pub ty: String,
    pub signature: Option<String>,
}

fn per_instance_json(i: &PerInstance) -> Value {
    json!({ "in": i.in_, "type": i.ty })
}

impl HoverResult {
    fn new(name: &str, ty: impl Into<String>, kind: &str) -> HoverResult {
        HoverResult { name: name.to_string(), ty: ty.into(), kind: kind.to_string(), ..HoverResult::default() }
    }

    // `{ name, type, kind, ...info }`, for what is left of `info`
    fn with(mut self, info: Option<GenericInfo>) -> HoverResult {
        if let Some(info) = info {
            self.calls = info.calls;
            self.as_ = info.as_;
            self.instances = info.instances;
            self.more = info.more;
            self.as_first = info.as_first;
        }
        self
    }

    /// The object `JSON.stringify` writes
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("name".into(), json!(self.name));
        o.insert("type".into(), json!(self.ty));
        o.insert("kind".into(), json!(self.kind));
        if let Some(v) = &self.nested_in {
            o.insert("nestedIn".into(), json!(v));
        }
        if let Some(v) = &self.captures {
            o.insert("captures".into(), json!(v));
        }
        if let Some(list) = &self.captures_in {
            let list: Vec<Value> = list
                .iter()
                .map(|i| {
                    let mut o = Map::new();
                    o.insert("in".into(), json!(i.in_));
                    o.insert("type".into(), json!(i.ty));
                    if let Some(signature) = &i.signature {
                        o.insert("signature".into(), json!(signature));
                    }
                    Value::Object(o)
                })
                .collect();
            o.insert("capturesIn".into(), Value::Array(list));
        }
        if let Some(v) = &self.captured_from {
            o.insert("capturedFrom".into(), json!(v));
        }
        if self.as_first {
            if let Some(v) = &self.as_ {
                o.insert("as".into(), json!(v));
            }
        }
        if let Some(v) = &self.calls {
            o.insert("calls".into(), json!(v));
        }
        if !self.as_first {
            if let Some(v) = &self.as_ {
                o.insert("as".into(), json!(v));
            }
        }
        if let Some(list) = &self.instances {
            o.insert("instances".into(), Value::Array(list.iter().map(per_instance_json).collect()));
        }
        if let Some(v) = self.more {
            o.insert("more".into(), json!(v));
        }
        if let Some(v) = &self.value {
            o.insert("value".into(), json!(v));
        }
        Value::Object(o)
    }
}

// A use of a node of the module's top level, or of a test: an exported one
// is what is exported (`item.kind === 'ExportDecl' ? item.item : item`)
fn unexported(decl: &Declaration) -> AnyNode {
    match decl {
        Declaration::Export(e) => AnyNode::from(&e.item),
        decl => AnyNode::from(decl),
    }
}

fn top_items(module: &Module) -> Vec<AnyNode> {
    module.decls.iter().map(unexported).collect()
}

fn test_items(test: &TestDecl) -> Vec<AnyNode> {
    test.children.iter().map(AnyNode::from).collect()
}

// `f.ident !== null && (f.identSpan?.start ?? f.span.start) === at`
fn field_named(f: &ast::Field, at: Offset) -> bool {
    f.ident.is_some() && f.ident_span.map_or(f.span.start, |s| s.start) == at
}

/// What `payload_field_named` finds
#[derive(Clone, Debug)]
pub struct PayloadField {
    pub field: ResolvedField,
    pub declared: Offset,
    pub uses: Vec<Offset>,
}

// The field of an enum's payload declared or named at `start` (a named
// argument of a constructor, a part of a pattern by name), where this module
// declares it: the field, the offset of its declaration, and every place the
// module names it, the declaration among them, in order. The checker records
// the uses of fields (TypeCheckResult.field_names). None where `start` names no
// such field, or names fields of more than one (in a generic's body).
pub fn payload_field_named(module: &Module, check_result: &TypeCheckResult, start: Offset) -> Option<PayloadField> {
    let declared_at = |at: Offset| -> Option<ResolvedField> {
        for decl in &module.decls {
            // An enum left out declares no fields: its name is the first one's
            let Declaration::Enum(decl) = decl else { continue };
            if check_result.left_out.contains(&decl.id) {
                continue;
            }
            for (k, v) in decl.variants.iter().enumerate() {
                let Some(j) = v.fields.as_deref().unwrap_or(&[]).iter().position(|f| field_named(f, at)) else { continue };
                let e = match check_result.symbols.get(&decl.ident).map(|s| &**s) {
                    Some(Symbol::Type { ty, .. }) => unwrap(&ty.get()),
                    _ => return None,
                };
                return match &*e {
                    ResolvedType::Enum(e) => e.variants.get(k).and_then(|v| v.fields.as_ref()).and_then(|fields| fields.get(j)).cloned(),
                    _ => None,
                };
            }
        }
        None
    };
    let named: IndexSet<Offset> = check_result.field_names.get(&start).map(|places| places.iter().filter(|place| place.file.is_none()).map(|place| place.offset).collect()).unwrap_or_default();
    let declared = if declared_at(start).is_some() {
        start
    } else if named.len() == 1 {
        named[0]
    } else {
        return None;
    };
    let field = declared_at(declared)?;
    let uses = field_uses(check_result, declared);
    let uses = if uses.contains(&declared) {
        uses
    } else {
        let mut all = vec![declared];
        all.extend(uses);
        all.sort();
        all
    };
    Some(PayloadField { field, declared, uses })
}

// What JavaScript's \s matches
fn is_js_space(c: u16) -> bool {
    matches!(c, 9..=13 | 0x20 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff)
}

// Whether the name written at `start` is a shorthand, `r:` in Rgb(r:, ...):
// the field of its name given the variable of its name, which is what it
// reads.
fn shorthand_at(source: &Src, start: Offset, name: &str) -> bool {
    // /^:\s*[,)]/.test(source.slice(start + name.length))
    let mut i = start as i64 + utf16_len(name) as i64;
    if !source.is(i, ':') {
        return false;
    }
    i += 1;
    while source.at(i).is_some_and(is_js_space) {
        i += 1;
    }
    source.is(i, ',') || source.is(i, ')')
}

// Whether `start` is where an enum left out, or a variant or a payload
// field of one, is named: one declared second to a declaration of its name,
// which declares nothing (2.9); or where a type left out so is. The editor
// answers nothing there, whatever else of the module is spelled like it.
pub fn left_out_name_at(module: &Module, check_result: &TypeCheckResult, start: Offset) -> bool {
    for decl in top_items(module) {
        match &decl {
            // A type declared second under a name another declaration has declares
            // nothing either: its name is no use of the first's
            AnyNode::TypeDecl(decl) => {
                if check_result.left_out.contains(&decl.id) && decl.ident.span.start == start {
                    return true;
                }
            }
            // So does a generic type: its name is all it has between `func` and `(`
            AnyNode::TypeFuncDecl(decl) => {
                if check_result.left_out.contains(&decl.id) && start > decl.span.start && start < decl.params.first().map_or(decl.body.span().start, |p| p.span.start) {
                    return true;
                }
            }
            AnyNode::EnumDecl(decl) => {
                if !check_result.left_out.contains(&decl.id) || start < decl.span.start || start >= decl.span.end {
                    continue;
                }
                return decl.ident_span.start == start || decl.variants.iter().any(|v| v.span.start == start || v.fields.as_deref().unwrap_or(&[]).iter().any(|f| field_named(f, start)));
            }
            _ => {}
        }
    }
    false
}

/// What `clashing_variant_at` finds
#[derive(Clone, Debug)]
pub struct ClashingVariant {
    pub declared: Offset,
    pub uses: Vec<Offset>,
    pub enum_type: Ty,
    pub index: usize,
}

// A variant of an enum the module declares, whose name an earlier
// declaration has (B's Red, where A's Red is declared first): the enum keeps
// it, and a pattern on a value of the enum finds it (2.9), while the name as
// a value is the earlier declaration's. Where it is declared, the patterns
// that name it, the enum and its place there; None where `start` is neither.
pub fn clashing_variant_at(module: &Module, check_result: &TypeCheckResult, start: Offset) -> Option<ClashingVariant> {
    for decl in top_items(module) {
        let AnyNode::EnumDecl(decl) = &decl else { continue };
        if check_result.left_out.contains(&decl.id) {
            continue;
        }
        let sym_type = match check_result.symbols.get(&decl.ident).map(|s| &**s) {
            Some(Symbol::Type { ty, .. }) => ty.get(),
            _ => continue,
        };
        if unwrap(&sym_type).as_enum().is_none() {
            continue;
        }
        for (index, v) in decl.variants.iter().enumerate() {
            if !check_result.left_out.contains(&v.id) {
                continue;
            }
            let mut uses: Vec<Offset> = Vec::new();
            for (p, k) in check_result.pattern_variants.iter() {
                let span = match p.kind() {
                    MatchPatternKind::Variant { span, .. } | MatchPatternKind::Constructor { span, .. } if *k == index => *span,
                    _ => continue,
                };
                if let Some(of) = check_result.pattern_enums.get(&span.start) {
                    if foreign_variant_at(check_result, span.start).is_some() && type_equals(&unwrap(of), &unwrap(&sym_type)) {
                        uses.push(span.start);
                    }
                }
            }
            uses.sort();
            if v.span.start == start || uses.contains(&start) {
                return Some(ClashingVariant { declared: v.span.start, uses, enum_type: sym_type, index });
            }
        }
    }
    None
}

// A hover as one line of text, as the CLI prints it:
// local x: T — in index_of(T = u32): u32; in index_of(T = f64): f64
// A refused value has no type to show (type ''): its kind and name alone.
pub fn hover_text(r: &HoverResult) -> String {
    let head = format!(
        "{} {}{}{}",
        r.kind,
        r.name,
        if r.ty.is_empty() { String::new() } else { format!(": {}", r.ty) },
        match &r.value {
            Some(value) => format!(" = {value}"),
            None => String::new(),
        }
    );
    let mut parts: Vec<String> = Vec::new();
    if let Some(v) = &r.nested_in {
        parts.push(format!("nested in {v}"));
    }
    if let Some(v) = &r.captures {
        parts.push(format!("captures {v}"));
    }
    for i in r.captures_in.as_deref().unwrap_or(&[]) {
        let signature = match &i.signature {
            Some(s) if !s.is_empty() => format!("{s}, "),
            _ => String::new(),
        };
        parts.push(format!("in {}: {signature}captures {}", i.in_.join(", "), i.ty));
    }
    if let Some(v) = &r.captured_from {
        parts.push(format!("captured from {v}"));
    }
    if let Some(v) = &r.as_ {
        parts.push(v.clone());
    }
    if let Some(v) = &r.calls {
        parts.push(format!("calls {v}"));
    }
    for i in r.instances.as_deref().unwrap_or(&[]) {
        parts.push(format!("in {}: {}", i.in_.join(", "), i.ty));
    }
    if let Some(more) = r.more {
        parts.push(format!("and {more} more instance{}", if more == 1 { "" } else { "s" }));
    }
    if parts.is_empty() {
        head
    } else {
        format!("{head} — {}", parts.join("; "))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolInfo {
    pub name: String,
    pub kind: String,
    pub ty: String,
    pub offset: Offset,
    pub length: usize,
    pub exported: bool,
    pub file_path: Option<String>,
}

impl SymbolInfo {
    /// The object `JSON.stringify` writes
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("name".into(), json!(self.name));
        o.insert("kind".into(), json!(self.kind));
        o.insert("type".into(), json!(self.ty));
        o.insert("offset".into(), json!(self.offset));
        o.insert("length".into(), json!(self.length));
        o.insert("exported".into(), json!(self.exported));
        if let Some(path) = &self.file_path {
            o.insert("filePath".into(), json!(path));
        }
        Value::Object(o)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReferenceResult {
    pub definition: Location,
    pub references: Vec<Location>,
    // Calls in instances of other modules' generics that find the function
    // by its name at this module (see 8.7), in those modules' sources; only
    // where there are any
    pub elsewhere: Option<Vec<ExternalLocation>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalLocation {
    pub path: String,
    pub offset: Offset,
    pub length: usize,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureParam {
    pub name: String,
    pub ty: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureInfo {
    pub name: String,
    pub params: Vec<SignatureParam>,
    pub return_type: String,
}

impl SignatureInfo {
    /// The object `JSON.stringify` writes
    pub fn to_json(&self) -> Value {
        let params: Vec<Value> = self.params.iter().map(|p| json!({ "name": p.name, "type": p.ty })).collect();
        json!({ "name": self.name, "params": params, "returnType": self.return_type })
    }
}

// [a-zA-Z_]
fn ident_first(c: Option<u16>) -> bool {
    c.is_some_and(|c| matches!(c, 0x41..=0x5a | 0x61..=0x7a | 0x5f))
}

// [a-zA-Z0-9_]
fn ident_part(c: Option<u16>) -> bool {
    ident_first(c) || c.is_some_and(|c| matches!(c, 0x30..=0x39))
}

// [a-zA-Z_]
fn letter(c: Option<u16>) -> bool {
    c.is_some_and(|c| matches!(c, 0x41..=0x5a | 0x61..=0x7a | 0x5f))
}

// Find the identifier name at a byte offset by scanning the source
fn ident_at_offset(source: &Src, offset: Offset) -> Option<String> {
    let offset = offset as i64;
    if offset < 0 || offset >= source.len() {
        return None;
    }
    // A word of a comment or a string is text, not a name
    if in_comment_or_quote(&source.units(), offset as usize) {
        return None;
    }
    if !ident_first(source.at(offset)) {
        return None;
    }
    let start = word_start(source, offset as Offset) as i64;
    let mut end = offset;
    while end < source.len() && ident_part(source.at(end)) {
        end += 1;
    }
    if start >= end {
        return None;
    }
    let word = source.slice(start, end);
    // A keyword is no name. A declaration's first one is where the checker
    // records the declaration (func, inline, export): by its place it would be
    // taken for the name declared after it.
    if DECLARATION_KEYWORDS.contains(&word.as_str()) {
        None
    } else {
        Some(word)
    }
}

// The keywords a declaration starts with (grammar `keyword`)
const DECLARATION_KEYWORDS: &[&str] = &["func", "inline", "export", "data", "def", "global", "memory", "import", "type", "enum"];

// The offset at which the identifier around `offset` begins. A name starts
// with a letter: a minus before it negates it (-k).
fn word_start(source: &Src, offset: Offset) -> Offset {
    let mut start = offset as i64;
    while start > 0 && ident_part(source.at(start - 1)) {
        start -= 1;
    }
    while source.is(start, '-') && letter(source.at(start + 1)) {
        start += 1;
    }
    start as Offset
}

// The name a function is known by where its own name is written at `offset`
// in its declaration (a function, or an import of one, also inside a test).
// Functions that share a name are each known by a name of their own, and by
// the shared name alone every one of them would be the first.
fn declared_at(module: &Module, check_result: &TypeCheckResult, offset: Offset, name: &str) -> Option<String> {
    let decl = func_declared_at(module, check_result, offset, name)?;
    Some(match check_result.func_names.get_id(decl.id()) {
        Some(known) => known.to_string(),
        None => name.to_string(),
    })
}

// The function or imported function whose name is written at `offset`
fn func_declared_at(module: &Module, check_result: &TypeCheckResult, offset: Offset, name: &str) -> Option<FuncLike> {
    fn find(items: &[AnyNode], check_result: &TypeCheckResult, offset: Offset, name: &str) -> Option<FuncLike> {
        for decl in items {
            match decl {
                AnyNode::TestDecl(decl) => {
                    if let Some(found) = find(&test_items(decl), check_result, offset, name) {
                        return Some(found);
                    }
                }
                AnyNode::FuncDecl(decl) => {
                    // One at the top of a test that uses the test's variables is a
                    // nested function, found where its name is recorded
                    if check_result.nested.contains_key(&decl.id) {
                        continue;
                    }
                    if decl.ident.as_deref() == Some(name) && offset >= decl.span.start && offset < decl.signature.span.start {
                        return Some(FuncLike::Func(decl.clone()));
                    }
                }
                AnyNode::ImportDecl(decl) => {
                    for item in &decl.items {
                        if let ImportItemKind::Func(imported) = &item.item {
                            if imported.ident.as_deref() == Some(name) && offset >= imported.span.start && offset < imported.signature.span.start {
                                return Some(FuncLike::Import(imported.clone()));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }
    find(&top_items(module), check_result, offset, name)
}

// Where the def or data whose name is written at `offset` is recorded: where
// its declaration starts. Also one a test declares, which by name would be
// the last of its name in the module (each test may declare its own).
fn value_declared_at(module: &Module, offset: Offset, name: &str) -> Option<Offset> {
    fn find(items: &[AnyNode], offset: Offset, name: &str) -> Option<Offset> {
        for decl in items {
            let (ident, span, before) = match decl {
                AnyNode::TestDecl(decl) => {
                    if let Some(found) = find(&test_items(decl), offset, name) {
                        return Some(found);
                    }
                    continue;
                }
                AnyNode::DataDecl(decl) => (&decl.ident, decl.span, decl.ty.as_ref().map_or(decl.value.span(), |t| t.span())),
                AnyNode::DefDecl(decl) => (&decl.ident, decl.span, decl.ty.as_ref().map_or(decl.value.span(), |t| t.span())),
                _ => continue,
            };
            if &**ident == name && offset > span.start && offset < before.start {
                return Some(span.start);
            }
        }
        None
    }
    find(&top_items(module), offset, name)
}

// The name by which the function called at `offset` is known: of functions
// that share the name `name`, the one that call means. None for
// anything but a call of a function of the module.
fn called_at(module: &Module, check_result: &TypeCheckResult, offset: Offset, name: &str) -> Option<String> {
    let is_func = matches!(check_result.symbols.get(name).map(|s| &**s), Some(Symbol::Func(_)));
    if !is_func || ident_expr_type(module, check_result, offset).is_none_or(|t| t.as_func().is_none()) {
        return None;
    }
    for first in check_result.calls.values() {
        let LoweredCall::Call(first) = first else { continue };
        match &first.callee {
            ast::Expr::Ident(callee) if callee.span.start == offset => {}
            _ => continue,
        }
        // x.f(a) stands for f(x, a), which in turn stands for the one it means.
        let compiled = last_call(check_result, first);
        if let ast::Expr::Ident(callee) = &compiled.callee {
            if declared_name(&callee.name) == name {
                return Some(callee.name.to_string());
            }
        }
    }
    // Nothing is recorded for a call of the first one declared: the name is
    // the name it is known by.
    Some(name.to_string())
}

// Whether a parameter, local, loop variable or if-let binding is defined at
// `offset`: the checker recorded a definition there that is none of the
// module's names. Those are found by name, and a function's, a def's or a
// data's is recorded where its declaration starts, at a keyword.
fn local_defined_at(check_result: &TypeCheckResult, offset: Offset) -> bool {
    check_result.references.contains_key(&offset) && !check_result.symbol_def_offsets.values().any(|at| *at == offset)
}

// Where the name at `offset` is defined: exactly, when the checker recorded
// this position as a use or as a definition; by name otherwise, which finds
// the names of the module. A generic's own parameters and locals are never
// looked up by name: they are in no table of names, so the name would be some
// other function's, and a rename from it would edit that function. Nor is a
// field's name: fields are not followed, and by name a field would be the
// global or the parameter spelled like it.
fn definition_of(source: &Src, module: &Module, check_result: &TypeCheckResult, offset: Offset, name: &str) -> Option<Offset> {
    let start = word_start(source, offset);
    // A name that is none where it is used (a function only a test declares,
    // given outside the test) is defined nowhere
    if check_result.unseen.contains(&start) {
        return None;
    }
    // A variant whose name an earlier declaration has is declared where its
    // enum declares it, and a pattern on the enum names it.
    if let Some(clash) = clashing_variant_at(module, check_result, start) {
        return Some(clash.declared);
    }
    // A variant pattern's name that is a variant of an enum the module does
    // not declare is not declared here, whatever of the module is spelled like
    // it; nor is a variant of an enum left out.
    if foreign_variant_at(check_result, start).is_some() || left_out_name_at(module, check_result, start) {
        return None;
    }
    if let Some(decl) = func_declared_at(module, check_result, start, name) {
        // The same function imported again: its local name is one more place of
        // the first import's (the checker recorded it there)
        if let Some(again) = check_result.symbol_refs.get(&start) {
            return Some(*again);
        }
        // A function a test declared under a module function's name (#74), or
        // under another test's, holds the name in the module's table: the
        // declaration written here is still its own, with its own uses.
        let known = check_result.func_names.get_id(decl.id()).map_or(name, |k| &**k);
        let def = check_result.symbol_def_offsets.get(known).copied();
        let at = decl.span().start;
        return if def != Some(at) && check_result.references.contains_key(&at) { Some(at) } else { def };
    }
    // A field of an enum's payload named before its value, `b: v` (a named
    // argument, a part of a pattern by name), is the field, whatever of the
    // module is spelled like it; a shorthand `b:` reads the variable b.
    if !shorthand_at(source, start, name) && payload_field_named(module, check_result, start).is_some() {
        return None;
    }
    if let Some(value) = value_declared_at(module, start, name) {
        if check_result.references.contains_key(&value) {
            return Some(value);
        }
    }
    let exact = check_result.symbol_refs.get(&offset).or_else(|| check_result.symbol_refs.get(&start)).copied();
    // A nested function of a generic's body is the body's own, whatever the
    // module or a test declares of the name, as hover has it
    if let Some(exact) = exact {
        if nested_defined_at(check_result, exact).is_some() {
            return Some(exact);
        }
    }
    // A call in a generic's body means, of functions that share a name, one
    // function per instance, and is recorded as a use of each: it goes to the
    // one the first instance calls, which is the one hover shows there.
    let generic = generic_around(module, start);
    let shift = generic.as_ref().and_then(|g| first_instance_shift(check_result, g));
    let called = match shift {
        Some(shift) if shift != 0 => called_at(module, check_result, start.wrapping_add(shift), name),
        _ => None,
    };
    if let Some(called) = called {
        return check_result.symbol_def_offsets.get(&*called).copied();
    }
    if exact.is_some() {
        return exact;
    }
    if generic_declaring(module, start, name).is_some() {
        return if check_result.references.contains_key(&start) { Some(start) } else { None };
    }
    if local_defined_at(check_result, start) {
        return Some(start);
    }
    if field_named_at(module, start) {
        return None;
    }
    check_result.symbol_def_offsets.get(name).copied()
}

// The functions that share a name with the one defined at `def_offset`: where
// each is defined, itself included. Empty for anything that has its name to
// itself.
fn sharing(check_result: &TypeCheckResult, def_offset: Offset) -> Vec<Offset> {
    let known: IndexSet<&ast::Str> = check_result.func_names.values().collect();
    let names = |name: &str| -> Vec<String> {
        let mut all = vec![name.to_string()];
        all.extend(known.iter().filter(|k| ****k != *name && declared_name(k) == name).map(|k| k.to_string()));
        all
    };
    for (name, offset) in &check_result.symbol_def_offsets {
        if *offset != def_offset || !matches!(check_result.symbols.get(name).map(|s| &**s), Some(Symbol::Func(_))) {
            continue;
        }
        let members = names(&declared_name(name));
        if members.len() < 2 || !members.iter().any(|m| m == &**name) {
            continue;
        }
        return members.iter().filter_map(|member| check_result.symbol_def_offsets.get(member.as_str()).copied()).collect();
    }
    Vec::new()
}

pub fn goto_definition(source: &str, module: &Module, check_result: &TypeCheckResult, offset: Offset) -> Option<DefinitionResult> {
    cached(module, check_result, || {
        let source = &Src::new(source);
        let name = ident_at_offset(source, offset)?;

        let def_offset = definition_of(source, module, check_result, offset, &name).or_else(|| payload_field_named(module, check_result, word_start(source, offset)).map(|f| f.declared))?;

        Some(DefinitionResult { location: Location { offset: def_offset, length: utf16_len(&name) as usize }, name })
    })
}

// The type of the identifier used (not declared) at an offset.
fn ident_expr_type(module: &Module, check_result: &TypeCheckResult, offset: Offset) -> Option<Ty> {
    ident_type_at(module, check_result, offset)
}

// What a parameter, a local or a use of one at an offset is: by the binding
// declared there (by a let, a for, an if let or a function's signature), or
// by the identifier used there.
fn local_type(module: &Module, check_result: &TypeCheckResult, offset: Offset) -> Option<Ty> {
    binding_type_at(module, check_result, offset)
}

// The type of the field named at an offset after a point (`p.x`), as the
// checker typed the member.
fn member_type(module: &Module, check_result: &TypeCheckResult, offset: Offset) -> Option<Ty> {
    member_type_at(module, check_result, offset)
}

// How far the offsets of a generic's first instance lie from the generic's
// own. What a name in a generic's body is depends on the instance; the first
// one is the one that is shown. None while nothing has called it.
fn first_instance_shift(check_result: &TypeCheckResult, generic: &P<FuncDecl>) -> Option<Offset> {
    let first = check_result.instances.iter().find(|inst| inst.of().id == generic.id)?;
    Some(first.decl().span.start.wrapping_sub(generic.span.start))
}

// The function a call at this name means, as the checker typed its callee:
// the instance of a generic, the one meant of functions that share a name,
// and for x.f(a) the function f. In a generic's body, as its first instance
// has it: the body's own nodes are never checked.
fn called_type(module: &Module, check_result: &TypeCheckResult, offset: Offset) -> Option<Ty> {
    let generic = generic_around(module, offset);
    let shift = generic.as_ref().and_then(|g| first_instance_shift(check_result, g));
    let ty = ident_expr_type(module, check_result, offset).or_else(|| match shift {
        Some(shift) if shift != 0 => ident_expr_type(module, check_result, offset.wrapping_add(shift)),
        _ => None,
    })?;
    if ty.as_func().is_some() {
        Some(ty)
    } else {
        None
    }
}

// The nested function defined where its name is written at `defined`. In a
// generic's body, the first instance's stands for the generic's, as its
// names do in the editor.
fn nested_defined_at(check_result: &TypeCheckResult, defined: Offset) -> Option<Rc<NestedFunc>> {
    check_result.nested.values().find(|nested| nested.name_at % INSTANCE_STRIDE == defined).cloned()
}

// What hover says of a nested function where it is declared, called or given:
// its type, the function it is nested in, and what it captures. One in a
// generic's body is one in each instance: its type as the generic writes it,
// nested in the generic (its path with the generic's name for the
// instance's label), and its signature and what it captures in each, those
// alike listed together.
fn nested_hover(name: &str, module: &Module, check_result: &TypeCheckResult, defined: Offset, nested: &Rc<NestedFunc>) -> HoverResult {
    let copies: Vec<&Rc<NestedFunc>> = check_result.nested.values().filter(|n| n.name_at >= INSTANCE_STRIDE && n.name_at % INSTANCE_STRIDE == defined).collect();
    let generic = generic_around(module, defined);
    let generic_ident = generic.as_ref().and_then(|g| g.ident.clone()).filter(|ident| !ident.is_empty());
    let (Some(generic), Some(generic_ident)) = (generic.filter(|_| copies.len() >= 2), generic_ident) else {
        let mut result = HoverResult::new(name, type_to_string(&nested.ty.get()), "func");
        result.nested_in = Some(nested_parent(nested));
        result.captures = captures_text(nested).filter(|c| !c.is_empty());
        return result;
    };
    let label_of = |n: &NestedFunc| -> String {
        let index = (n.name_at / INSTANCE_STRIDE) as usize;
        match index.checked_sub(1).and_then(|i| check_result.instances.get(i)) {
            Some(inst) => inst.label().to_string(),
            None => String::new(),
        }
    };
    let label = label_of(nested);
    let parent = nested_parent(nested);
    let nested_in = match parent.strip_prefix(label.as_str()) {
        Some(rest) if !label.is_empty() => format!("{generic_ident}{rest}"),
        _ => parent,
    };
    // Where the instances' signatures differ (one written in terms of T), the
    // signature the generic writes, as a type is shown, from its own
    // declaration (an instance's copy has T replaced), and each instance's;
    // otherwise the one they all have
    let written = decl_starting_at(&AnyNode::from(&generic.body), nested.decl.span.start % INSTANCE_STRIDE).unwrap_or_else(|| nested.decl.clone());
    let FuncSignature { input, output, span, .. } = &*written.signature;
    let signed = copies.iter().map(|n| type_to_string(&n.ty.get())).collect::<IndexSet<_>>().len() > 1;
    let ty = if signed {
        shown_type_text(&Type::Func(Rc::new(ast::FuncType { id: fresh_id(), span: *span, input: input.clone(), output: output.clone() })))
    } else {
        type_to_string(&nested.ty.get())
    };
    let mut groups: IndexMap<String, CapturesIn> = IndexMap::default();
    for n in copies {
        let captures = captures_text(n).unwrap_or_else(|| "nothing".to_string());
        let signature = if signed { Some(type_to_string(&n.ty.get())) } else { None };
        let key = format!("{}\n{captures}", signature.as_deref().unwrap_or(""));
        let group = groups.entry(key).or_insert_with(|| CapturesIn { in_: Vec::new(), ty: captures, signature: signature.filter(|s| !s.is_empty()) });
        group.in_.push(label_of(n));
    }
    let mut result = HoverResult::new(name, ty, "func");
    result.nested_in = Some(nested_in);
    result.captures_in = Some(groups.into_values().collect());
    result
}

// The function declared in `node` (a generic's body) that starts at `start`
fn decl_starting_at(node: &AnyNode, start: Offset) -> Option<P<FuncDecl>> {
    if let AnyNode::List(nodes) = node {
        return nodes.iter().find_map(|n| decl_starting_at(n, start));
    }
    let span = node.span();
    if let AnyNode::FuncDecl(decl) = node {
        if decl.span.start == start {
            return Some(decl.clone());
        }
    }
    if let Some(span) = span {
        if start < span.start || start >= span.end {
            return None;
        }
    }
    node.children().iter().find_map(|value| decl_starting_at(value, start))
}

// The innermost nested function whose declaration holds `offset`, of those
// outside a generic's body
fn nested_around(check_result: &TypeCheckResult, offset: Offset) -> Option<Rc<NestedFunc>> {
    let mut found: Option<&Rc<NestedFunc>> = None;
    for nested in check_result.nested.values() {
        let ast::Span { start, end } = nested.decl.span;
        if offset < start || offset >= end || start >= INSTANCE_STRIDE {
            continue;
        }
        if found.is_none_or(|f| start >= f.decl.span.start) {
            found = Some(nested);
        }
    }
    found.cloned()
}

// The function a nested function is declared in, as its path names it, or
// the test, as messages name it (test "t")
fn nested_parent(nested: &NestedFunc) -> String {
    js_slice(&nested.shown, 0, utf16_len(&nested.shown) as i64 - utf16_len(&nested.name) as i64 - 1)
}

// What a nested function captures, as hover shows it: `center, compared
// (writes compared)`
fn captures_text(nested: &NestedFunc) -> Option<String> {
    if nested.captures().is_empty() {
        return None;
    }
    let names = nested.captures().iter().map(|v| &*v.name).collect::<Vec<_>>().join(", ");
    Some(if nested.writes().is_empty() { names } else { format!("{names} (writes {})", nested.writes().iter().map(|v| &*v.name).collect::<Vec<_>>().join(", ")) })
}

// The function or test whose code holds `offset`, where the checker has not
// said which declares a variable there (var_frames)
fn function_around(module: &Module, check_result: &TypeCheckResult, offset: Offset) -> Option<String> {
    if let Some(nested) = nested_around(check_result, offset) {
        return Some(nested.shown.to_string());
    }
    fn find(items: &[AnyNode], offset: Offset) -> Option<String> {
        for decl in items {
            let Some(span) = decl.span() else { continue };
            if offset < span.start || offset >= span.end {
                continue;
            }
            match decl {
                AnyNode::FuncDecl(decl) => return decl.ident.as_ref().map(|i| i.to_string()),
                AnyNode::TestDecl(decl) => {
                    return Some(find(&test_items(decl), offset).unwrap_or_else(|| match &decl.name {
                        Some(name) => format!("test {}", spell_string(name)),
                        None => "test".to_string(),
                    }))
                }
                _ => {}
            }
        }
        None
    }
    find(&top_items(module), offset)
}

// `[...type.params, ...type.returns].some((f) => isRefusedType(f.type))`
pub(crate) fn refused_signature(ty: &Ty) -> bool {
    match &**ty {
        ResolvedType::Func(f) => f.params.iter().chain(&f.returns).any(|f| is_refused_type(Some(&f.ty))),
        _ => false,
    }
}

pub fn hover(source: &str, module: &Module, check_result: &TypeCheckResult, offset: Offset) -> Option<HoverResult> {
    cached(module, check_result, || hover_in(source, module, check_result, offset))
}

fn hover_in(text: &str, module: &Module, check_result: &TypeCheckResult, offset: Offset) -> Option<HoverResult> {
    let source = &Src::new(text);
    let name = &ident_at_offset(source, offset)?;

    // A generic's own names come before the module's. What one of them is
    // depends on the instance: it is shown with the type it is declared with,
    // in terms of the type parameters, and with what it is in each instance (in
    // each application, for a generic type's).
    let start = word_start(source, offset);
    // A name that is none where it is used is nothing (see definition_of)
    if check_result.unseen.contains(&start) {
        return None;
    }
    // A name of an enum left out declares nothing
    if left_out_name_at(module, check_result, start) {
        return None;
    }
    // A variant whose name an earlier declaration has, as its enum has it
    if let Some(clash) = clashing_variant_at(module, check_result, start) {
        let e = unwrap(&clash.enum_type);
        let variant = &e.as_enum().expect("an enum").variants[clash.index];
        let mut result = HoverResult::new(name, variant_signature(variant, &type_to_string(&clash.enum_type)), "variant");
        result.value = Some(clash.index.to_string());
        return Some(result);
    }
    // A variant of an enum the module does not declare, as that enum has it
    if let Some(foreign) = foreign_variant_at(check_result, start) {
        let mut result = HoverResult::new(name, variant_signature(&foreign.variant, &type_to_string(&foreign.enum_type)), "variant");
        result.value = Some(foreign.index.to_string());
        return Some(result);
    }
    // A field after a point in a generic's body is a member in each instance.
    if let Some(member) = member_in(module, check_result, start, &shown, &write_plain) {
        if let (Some(ty), Some(kind)) = (member.ty.clone().filter(|t| !t.is_empty()), member.kind.clone().filter(|k| !k.is_empty())) {
            return Some(HoverResult::new(name, ty, &kind).with(Some(member)));
        }
    }
    if let Some(generic) = generic_declaring(module, start, name) {
        if !read_as_module_name(check_result, start) {
            let own = own_name(text, module, check_result, &generic, start, name, &shown, &write_plain)?;
            let (Some(ty), Some(kind)) = (own.ty.clone().filter(|t| !t.is_empty()), own.kind.clone().filter(|k| !k.is_empty())) else { return None };
            return Some(HoverResult::new(name, ty, &kind).with(Some(own)));
        }
    }

    // A parameter or a local, where it is defined or used, is what the checker
    // recorded there, or else what it was defined as (where `set` assigns it),
    // and never a name of the module spelled the same (a global the parameter
    // is named like).
    let defined = check_result.symbol_refs.get(&start).copied().or(if check_result.references.contains_key(&start) { Some(start) } else { None });
    // A nested function, where it is declared, called or given
    if let Some(defined) = defined {
        if let Some(nested) = nested_defined_at(check_result, defined) {
            return Some(nested_hover(name, module, check_result, defined, &nested));
        }
    }
    // A function whose name a test took over (#74), where it is the one
    // meant: a comptime argument outside the test
    if let Some(replaced) = defined.and_then(|d| check_result.taken_over.get(&d)) {
        return Some(HoverResult::new(name, symbol_type_string(replaced, source, Some(name), None), replaced.kind()));
    }
    // A def or a data block a test declares, where it is declared or used: the
    // test's own, which the checker keeps under its name and place (name$offset)
    let declared_here = defined.or_else(|| value_declared_at(module, start, name));
    let test_own = declared_here.and_then(|at| check_result.symbols.get(format!("{name}${at}").as_str()).cloned());
    if let (None, Some(defined)) = (&test_own, defined) {
        if local_defined_at(check_result, defined) {
            // A name of a refused pattern is a refused value, and so is a variable
            // given one or of a type that did not resolve: it has no type to show
            let ty = local_type(module, check_result, start).or_else(|| local_type(module, check_result, defined));
            if refused_binding_at(check_result, defined) || is_refused_type(ty.as_ref()) {
                return Some(HoverResult::new(name, "", "local"));
            }
            // Used in a nested function that does not declare it: captured
            let user = nested_around(check_result, start);
            let from = match user {
                Some(user) if defined < user.decl.span.start || defined >= user.decl.span.end => {
                    check_result.var_frames.get(&defined).map(|f| f.to_string()).or_else(|| function_around(module, check_result, defined))
                }
                _ => None,
            };
            let ty = ty?;
            let mut result = HoverResult::new(name, type_to_string(&ty) + &type_cost_annotation(&ty), "local");
            result.captured_from = from.filter(|f| !f.is_empty());
            return Some(result);
        }
    }

    // A field of an enum's payload, where it is declared or named (a named
    // argument of a constructor, a part of a pattern by name)
    // A shorthand `r:` of an argument reads the variable r, which it is shown
    // as where there is one (a def, a global)
    let payload_field = if shorthand_at(source, start, name) && check_result.symbols.contains_key(name.as_str()) { None } else { payload_field_named(module, check_result, start).map(|f| f.field) };
    if let Some(payload_field) = payload_field {
        return Some(HoverResult::new(name, type_to_string(&payload_field.ty), "field"));
    }

    // A field is not the module's name spelled like it: it is shown after a
    // point as the member's type, and not at all where a type declares it.
    if defined.is_none() && field_named_at(module, start) {
        let ty = member_type(module, check_result, start)?;
        return Some(HoverResult::new(name, type_to_string(&ty) + &type_cost_annotation(&ty), "field"));
    }

    // Check module-scope symbols first. A function that shares its name is, at
    // its own declaration, the one declared there, and so is one whose name a
    // test took over, and a test's function refused its name, which has a
    // type of its own all the same (refused_own).
    let declaration = func_declared_at(module, check_result, start, name);
    let known = declared_at(module, check_result, start, name).unwrap_or_else(|| name.clone());
    let sym: Option<Sym> = test_own
        .or_else(|| {
            let declaration = declaration.as_ref()?;
            check_result
                .taken_over
                .get(&declaration.span().start)
                .or_else(|| check_result.func_syms.get_id(declaration.id()))
                .or_else(|| check_result.refused_own.get_id(declaration.id()))
                .cloned()
        })
        .or_else(|| check_result.symbols.get(known.as_str()).cloned());
    // A function with a parameter or result of a type that did not resolve
    // has no type to show for it: its signature is shown as it is written.
    if let Some(Symbol::Func(f)) = sym.as_deref() {
        if refused_signature(&f.ty.get()) {
            let decl = declaration.as_ref().and_then(|d| d.as_func().cloned()).or_else(|| {
                top_items(module).into_iter().find_map(|d| match d {
                    AnyNode::FuncDecl(d) if check_result.func_names.get_id(d.id).or(d.ident.as_ref()).is_some_and(|n| **n == *known) => Some(d),
                    _ => None,
                })
            });
            if let Some(decl) = decl {
                return Some(HoverResult::new(name, one_space(&source.slice(decl.signature.span.start as i64, decl.signature.span.end as i64)), "func"));
            }
        }
    }
    if let Some(sym) = &sym {
        // A generic has a signature per instance. At a call the checker recorded
        // the one that call uses, as the type of the callee. It did the same for
        // the function that a call of a shared name means. With it go the
        // function called (the instance), for x.f(a) the call f(x, a), and in a
        // generic's body what each instance calls.
        if matches!(&**sym, Symbol::Generic(_) | Symbol::Func(_)) {
            if let Some(called) = called_type(module, check_result, start) {
                return Some(HoverResult::new(name, type_to_string(&called), sym.kind()).with(call_of(text, module, check_result, start, name)));
            }
        }
        // A def, a global or data of a refused value has no type or value to
        // show (data is a def whose value is its address)
        match &**sym {
            Symbol::Def { ty, value, .. } if is_refused_type(Some(&ty.get())) => {
                return Some(HoverResult::new(name, "", if matches!(value, ComptimeValue::DataPtr { .. }) { "data" } else { "def" }));
            }
            Symbol::Global { ty, .. } if is_refused_type(Some(&ty.get())) => return Some(HoverResult::new(name, "", "global")),
            _ => {}
        }
        let kind = if matches!(&**sym, Symbol::Def { value: ComptimeValue::DataPtr { .. }, .. }) { "data" } else { sym.kind() };
        let mut result = HoverResult::new(name, symbol_type_string(sym, source, Some(name), None), kind);
        // A generic is shown with its instances, a generic type with its
        // applications.
        match &**sym {
            Symbol::Generic(g) => result = result.with(Some(instances_listed(module, check_result, &g.decl))),
            Symbol::TypeFunc(t) => result = result.with(Some(applications_listed(check_result, &t.decl, &shown))),
            // A variant's value is its tag
            Symbol::Variant { index, .. } => result.value = Some(index.to_string()),
            Symbol::Def { value, .. } => match value {
                ComptimeValue::Int { value } => result.value = Some(value.to_string()),
                ComptimeValue::Float { value, .. } => result.value = Some(js_number(*value)),
                ComptimeValue::Bool { value } => result.value = Some(value.to_string()),
                _ => {}
            },
            _ => {}
        }
        return Some(result);
    }

    // Check type map for the identifier at this offset (params, locals, let bindings)
    if let Some(ty) = local_type(module, check_result, offset) {
        return Some(HoverResult::new(name, type_to_string(&ty) + &type_cost_annotation(&ty), "local"));
    }

    // Check if this offset references a known symbol via symbol_refs
    if let Some(def_offset) = check_result.symbol_refs.get(&offset) {
        for (sym_name, sym_offset) in &check_result.symbol_def_offsets {
            if sym_offset == def_offset {
                if let Some(ref_sym) = check_result.symbols.get(sym_name) {
                    return Some(HoverResult::new(&declared_name(sym_name), symbol_type_string(ref_sym, source, None, None), ref_sym.kind()));
                }
            }
        }
    }

    None
}

// `.replace(/\s+/g, ' ')`
fn one_space(text: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for c in text.chars() {
        if (c as u32) < 0x10000 && is_js_space(c as u16) {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

pub fn find_references(source: &str, module: &Module, check_result: &TypeCheckResult, offset: Offset) -> Option<ReferenceResult> {
    cached(module, check_result, || {
        let source = &Src::new(source);
        let name = &ident_at_offset(source, offset)?;
        let length = utf16_len(name) as usize;
        let at = |offset: Offset| Location { offset, length };

        // A name of an enum or a type left out declares nothing
        if left_out_name_at(module, check_result, word_start(source, offset)) {
            return None;
        }
        // A variant whose name an earlier declaration has: the patterns that name it
        if let Some(clash) = clashing_variant_at(module, check_result, word_start(source, offset)) {
            return Some(ReferenceResult { definition: at(clash.declared), references: clash.uses.iter().map(|r| at(*r)).collect(), elsewhere: None });
        }

        let Some(def_offset) = definition_of(source, module, check_result, offset, name) else {
            // A field: its declaration, and every place the module names it
            let field = payload_field_named(module, check_result, word_start(source, offset))?;
            return Some(ReferenceResult { definition: at(field.declared), references: field.uses.iter().filter(|u| **u != field.declared).map(|r| at(*r)).collect(), elsewhere: None });
        };

        let refs = check_result.references.get(&def_offset).map(|r| &r[..]).unwrap_or(&[]);
        let elsewhere = called_from_elsewhere(check_result, &[def_offset], name);
        Some(ReferenceResult { definition: at(def_offset), references: refs.iter().map(|r| at(*r)).collect(), elsewhere: if elsewhere.is_empty() { None } else { Some(elsewhere) } })
    })
}

// The calls of other modules' instances that find the functions declared
// at these offsets by their name
fn called_from_elsewhere(check_result: &TypeCheckResult, defs: &[Offset], name: &str) -> Vec<ExternalLocation> {
    let mut found: Vec<ExternalLocation> = Vec::new();
    for (known, offset) in &check_result.symbol_def_offsets {
        if !defs.contains(offset) {
            continue;
        }
        for call in check_result.called_from_instances.get(known).map(|c| &c[..]).unwrap_or(&[]) {
            if !found.iter().any(|f| *f.path == *call.path && f.offset == call.offset) {
                found.push(ExternalLocation { path: call.path.to_string(), offset: call.offset, label: call.label.to_string(), length: utf16_len(name) as usize });
            }
        }
    }
    found
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RenameResult {
    pub old_name: String,
    pub locations: Vec<RenameLocation>,
    // Why the name cannot be renamed here, where it cannot
    pub refused: Option<String>,
    // Where the name renamed is a field's (a struct's, a named result's): the
    // offset of its declaration, which other modules may name it by too
    pub field: Option<Offset>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenameLocation {
    pub offset: Offset,
    pub length: usize,
    // Where the name is a field's (a struct's, or a named result's where the
    // result is taken apart): there a shorthand `count:` keeps the variable it
    // stands for, `total: count`.
    pub field: bool,
}

fn refusal(name: &str, refused: String) -> RenameResult {
    RenameResult { old_name: name.to_string(), locations: Vec::new(), refused: Some(refused), field: None }
}

pub fn rename(source: &str, module: &Module, check_result: &TypeCheckResult, offset: Offset) -> Option<RenameResult> {
    cached(module, check_result, || rename_in(&Src::new(source), module, check_result, offset))
}

fn rename_in(source: &Src, module: &Module, check_result: &TypeCheckResult, offset: Offset) -> Option<RenameResult> {
    let name = &ident_at_offset(source, offset)?;
    let length = utf16_len(name) as usize;

    // A variant whose name an earlier declaration has is renamed where its
    // enum declares it and in the patterns that name it: its name as a value
    // is the earlier one's, which keeps it.
    if let Some(clash) = clashing_variant_at(module, check_result, word_start(source, offset)) {
        let locations = std::iter::once(clash.declared).chain(clash.uses.iter().copied()).map(|at| RenameLocation { offset: at, length, field: false }).collect();
        return Some(RenameResult { old_name: name.clone(), locations, refused: None, field: None });
    }
    if let Some(foreign) = foreign_variant_at(check_result, word_start(source, offset)) {
        return Some(refusal(name, format!("'{name}' here is a variant of {} that this module does not declare: rename it where it is declared", type_to_string(&foreign.enum_type))));
    }
    let Some(def_offset) = definition_of(source, module, check_result, offset, name) else {
        return rename_field(source, module, check_result, word_start(source, offset), name);
    };

    // A call spells the name and not which of the functions that share it is
    // meant, and a call in a generic's body means one or another by instance:
    // the name is renamed for all of them, or the program no longer checks.
    let shared = sharing(check_result, def_offset);
    let defs = if shared.is_empty() { vec![def_offset] } else { shared };
    // A generic's body in another module calls the function by its name,
    // which that module's own functions of the name share: renamed here, the
    // instance would no longer find it, and there it would no longer be the
    // generic's.
    let elsewhere = called_from_elsewhere(check_result, &defs, name);
    if !elsewhere.is_empty() {
        let by = elsewhere.iter().map(|e| format!("{} in {}", e.label, file_name(&e.path))).collect::<IndexSet<_>>().into_iter().collect::<Vec<_>>().join(", ");
        return Some(refusal(name, format!("'{name}' is called by its name from instances of other modules' generics ({by}): renamed, they would no longer find it")));
    }
    let mut refs: Vec<Offset> = defs.iter().flat_map(|def| check_result.references.get(def).map(|r| &r[..]).unwrap_or(&[])).copied().collect::<IndexSet<_>>().into_iter().collect();
    refs.sort();
    let mut locations: Vec<RenameLocation> = defs.iter().map(|def| RenameLocation { offset: name_from(source, name, *def), length, field: false }).collect();
    locations.extend(refs.iter().map(|r| RenameLocation { offset: *r, length, field: false }));
    // A named result is also a field of what its function gives back, named
    // where the result is taken apart (`pair(n).count`, `let (count:) =
    // pair(n)`): renamed with it.
    let named: IndexSet<Offset> = locations.iter().map(|l| l.offset).collect();
    let fields: Vec<Offset> = defs.iter().flat_map(|def| field_uses(check_result, *def)).filter(|at| !named.contains(at)).collect();
    locations.extend(fields.iter().map(|at| RenameLocation { offset: *at, length, field: true }));
    let field = defs.iter().find(|def| !field_uses(check_result, **def).is_empty()).copied();

    Some(RenameResult { old_name: name.clone(), locations, refused: None, field })
}

// The places that name the field this module declares where its name is
// written at `declared`, the declaration among them, in order
fn field_uses(check_result: &TypeCheckResult, declared: Offset) -> Vec<Offset> {
    let mut uses: Vec<Offset> = check_result.field_names.iter().filter(|(_, fields)| fields.iter().any(|f| f.file.is_none() && f.offset == declared)).map(|(at, _)| *at).collect();
    uses.sort();
    uses
}

// Renaming the field named at `start`: where its struct declares it and
// everywhere the module names it. The field of a named result is renamed as
// the result is. Refused where the struct is another module's, which names it
// in its own source, or where the name is in a generic's body and is a field
// of a struct of each instance's own.
fn rename_field(source: &Src, module: &Module, check_result: &TypeCheckResult, start: Offset, name: &str) -> Option<RenameResult> {
    let fields = check_result.field_names.get(&start)?;
    if fields.is_empty() {
        return None;
    }
    if fields.len() > 1 {
        return Some(refusal(name, format!("'{name}' here is a field of a different struct in each instance of the generic: rename it where each struct is declared")));
    }
    let field = &fields[0];
    if let Some(file) = &field.file {
        // A part of a variant pattern names a field of an enum's payload
        let of_enum = check_result.pattern_variants.keys().any(|p| match p.kind() {
            MatchPatternKind::Constructor { elements, .. } => elements.iter().any(|part| match part {
                MatchPatternElement::Named { span, .. } | MatchPatternElement::NamedShort { span, .. } => span.start == start,
                MatchPatternElement::Positional { .. } => false,
            }),
            _ => false,
        });
        return Some(refusal(name, format!("'{name}' is a field of {} that {} declares: rename it there", if of_enum { "an enum" } else { "a struct" }, file_name(file))));
    }
    // A named result's field is declared where the result is, a name of its
    // function's
    if check_result.references.contains_key(&field.offset) {
        return rename_in(source, module, check_result, field.offset);
    }
    let length = utf16_len(name) as usize;
    let locations = field_uses(check_result, field.offset).into_iter().map(|at| RenameLocation { offset: at, length, field: true }).collect();
    Some(RenameResult { old_name: name.to_string(), locations, refused: None, field: Some(field.offset) })
}

// Where a name is written at a definition: a function's is recorded where its
// declaration starts (at `func`), an import's where its item does (at the
// name it is exported by, in quotes), and what is renamed is the name. The
// first time the name is written as a whole name from there, and not in
// quotes, or the offset itself.
fn name_from(source: &Src, name: &str, from: Offset) -> Offset {
    // (?<![A-Za-z0-9_"-])name(?![A-Za-z0-9_"-])
    let part = |c: Option<u16>| ident_part(c) || c == Some('"' as u16);
    let units: Vec<u16> = name.encode_utf16().collect();
    let mut i = from as i64;
    while i + units.len() as i64 <= source.len() {
        if units.iter().enumerate().all(|(k, u)| source.at(i + k as i64) == Some(*u)) && !part(source.at(i - 1)) && !part(source.at(i + units.len() as i64)) {
            return i as Offset;
        }
        i += 1;
    }
    from
}

// The nested functions a function's body declares, each followed by its own
// (pre-order), named by their path. Found by syntax, so that a generic's
// are listed too, with the type of its first instance's where it has one.
fn nested_symbols(source: &Src, check_result: &TypeCheckResult, decl: &P<FuncDecl>, path: &str) -> Vec<SymbolInfo> {
    let mut found: Vec<SymbolInfo> = Vec::new();
    let mut typed: IndexMap<Offset, &Rc<NestedFunc>> = IndexMap::default();
    for nested in check_result.nested.values() {
        typed.entry(nested.decl.span.start % INSTANCE_STRIDE).or_insert(nested);
    }
    fn walk(node: &AnyNode, within: &str, source: &Src, typed: &IndexMap<Offset, &Rc<NestedFunc>>, found: &mut Vec<SymbolInfo>) {
        if let AnyNode::FuncDecl(inner) = node {
            let Some(ident) = inner.ident.as_ref().filter(|i| !i.is_empty()) else { return };
            let nested = typed.get(&inner.span.start);
            let at = match inner.ident_span {
                Some(span) => span.start,
                // /^(?:inline\s+)?func\s+/ on the 200 units from where it starts
                None => inner.span.start + keyword_length(&source.slice(inner.span.start as i64, inner.span.start as i64 + 200)),
            };
            let name = format!("{within}.{ident}");
            found.push(SymbolInfo {
                name: name.clone(),
                kind: "func".to_string(),
                ty: nested.map_or(String::new(), |n| type_to_string(&n.ty.get())),
                offset: at,
                length: utf16_len(ident) as usize,
                exported: false,
                file_path: None,
            });
            walk(&AnyNode::from(&inner.body), &name, source, typed, found);
            return;
        }
        for (k, v) in node.entries() {
            if k != "type" && k != "signature" {
                walk(&v, within, source, typed, found);
            }
        }
    }
    walk(&AnyNode::from(&decl.body), path, source, &typed, &mut found);
    found
}

// The length of what /^(?:inline\s+)?func\s+/ matches at the start of `text`
// (in UTF-16 code units, all of them ASCII or white space), or 0
fn keyword_length(text: &str) -> Offset {
    let units: Vec<u16> = text.encode_utf16().collect();
    let word = |at: usize, word: &str| word.encode_utf16().enumerate().all(|(k, u)| units.get(at + k) == Some(&u));
    let spaces = |mut at: usize| -> Option<usize> {
        let from = at;
        while units.get(at).is_some_and(|u| is_js_space(*u)) {
            at += 1;
        }
        if at > from {
            Some(at)
        } else {
            None
        }
    };
    let mut at = 0;
    if word(0, "inline") {
        if let Some(after) = spaces(6) {
            if word(after, "func") {
                at = after;
            }
        }
    }
    if !word(at, "func") {
        return 0;
    }
    spaces(at + 4).map_or(0, |end| end as Offset)
}

pub fn document_symbols(source: &str, module: &Module, check_result: &TypeCheckResult) -> Vec<SymbolInfo> {
    let source = &Src::new(source);
    let mut symbols: Vec<SymbolInfo> = Vec::new();
    let info = |name: &str, kind: &str, ty: String, offset: Offset, exported: bool| SymbolInfo { name: name.to_string(), kind: kind.to_string(), ty, offset, length: utf16_len(name) as usize, exported, file_path: None };
    let func_sym = |decl: &P<FuncDecl>, ident: &str| check_result.symbols.get(check_result.func_names.get_id(decl.id).map_or(ident, |k| &**k));

    for decl in &module.decls {
        match decl {
            Declaration::Func(decl) => {
                if let Some(ident) = decl.ident.as_ref().filter(|i| !i.is_empty()) {
                    let sym = func_sym(decl, ident);
                    symbols.push(info(ident, "func", sym.map_or(String::new(), |sym| symbol_type_string(sym, source, None, Some(&decl.signature))), decl.span.start, false));
                    symbols.extend(nested_symbols(source, check_result, decl, ident));
                }
            }
            Declaration::Type(decl) => symbols.push(info(&decl.ident.name, "type", String::new(), decl.span.start, false)),
            Declaration::Enum(decl) => {
                // An enum, then its variants. One left out (declared second under a
                // name another declaration has) is not the type of that name.
                let sym = if check_result.left_out.contains(&decl.id) { None } else { check_result.symbols.get(&decl.ident) };
                symbols.push(info(&decl.ident, "type", sym.map_or(String::new(), |sym| symbol_type_string(sym, source, Some(&decl.ident), None)), decl.ident_span.start, false));
                for v in &decl.variants {
                    let variant = check_result.symbols.get(&v.name).filter(|s| matches!(&***s, Symbol::Variant { .. }));
                    symbols.push(info(&v.name, "variant", variant.map_or(String::new(), |variant| symbol_type_string(variant, source, Some(&v.name), None)), v.span.start, false));
                }
            }
            Declaration::TypeFunc(decl) => {
                let sym = if check_result.left_out.contains(&decl.id) { None } else { check_result.symbols.get(&decl.ident) };
                symbols.push(info(&decl.ident, "type", sym.map_or(String::new(), |sym| symbol_type_string(sym, source, None, None)), decl.span.start, false));
            }
            Declaration::Data(decl) => {
                let sym = check_result.symbols.get(&decl.ident);
                symbols.push(info(&decl.ident, "data", sym.map_or(String::new(), |sym| symbol_type_string(sym, source, None, None)), decl.span.start, false));
            }
            Declaration::Def(decl) => {
                let sym = check_result.symbols.get(&decl.ident);
                symbols.push(info(&decl.ident, "def", sym.map_or(String::new(), |sym| symbol_type_string(sym, source, None, None)), decl.span.start, false));
            }
            Declaration::Global(decl) => {
                if let ast::Pattern::Ident(pattern) = &decl.pattern {
                    let sym = check_result.symbols.get(&pattern.name);
                    symbols.push(info(&pattern.name, "global", sym.map_or(String::new(), |sym| symbol_type_string(sym, source, None, None)), decl.span.start, false));
                }
            }
            Declaration::Export(decl) => match &decl.item {
                ExportItem::Func(item) => {
                    if let Some(ident) = item.ident.as_ref().filter(|i| !i.is_empty()) {
                        let sym = func_sym(item, ident);
                        symbols.push(info(ident, "func", sym.map_or(String::new(), |sym| symbol_type_string(sym, source, None, Some(&item.signature))), item.span.start, true));
                        symbols.extend(nested_symbols(source, check_result, item, ident));
                    }
                }
                ExportItem::TypeFunc(item) => {
                    let sym = if check_result.left_out.contains(&item.id) { None } else { check_result.symbols.get(&item.ident) };
                    symbols.push(info(&item.ident, "type", sym.map_or(String::new(), |sym| symbol_type_string(sym, source, None, None)), item.span.start, true));
                }
                ExportItem::Global(item) => {
                    if let ast::Pattern::Ident(pattern) = &item.pattern {
                        let sym = check_result.symbols.get(&pattern.name);
                        symbols.push(info(&pattern.name, "global", sym.map_or(String::new(), |sym| symbol_type_string(sym, source, None, None)), item.span.start, true));
                    }
                }
                ExportItem::Memory(_) => {}
            },
            Declaration::Test(decl) => {
                // The nested functions of a test, of its nested tests and of the
                // functions it declares, named as messages name them (test "t".plus)
                let mut in_test: Vec<&Rc<NestedFunc>> = check_result.nested.values().filter(|n| n.decl.span.start >= decl.span.start && n.decl.span.end <= decl.span.end).collect();
                in_test.sort_by_key(|n| n.name_at);
                for nested in in_test {
                    symbols.push(SymbolInfo {
                        name: nested.shown.to_string(),
                        kind: "func".to_string(),
                        ty: type_to_string(&nested.ty.get()),
                        offset: nested.name_at,
                        length: utf16_len(&nested.name) as usize,
                        exported: false,
                        file_path: None,
                    });
                }
            }
            Declaration::Import(_) | Declaration::Memory(_) => {}
        }
    }

    symbols
}

pub fn signature_help(source: &str, module: &Module, check_result: &TypeCheckResult, offset: Offset) -> Option<SignatureInfo> {
    cached(module, check_result, || {
        let source = &Src::new(source);
        let name = &ident_at_offset(source, offset)?;

        let sym = check_result.symbols.get(name.as_str());
        // A generic has the signature of the instance this call uses, which the
        // checker recorded as the type of the callee; of functions that share a
        // name, the call uses the one recorded there.
        let called = match sym.map(|s| &**s) {
            Some(Symbol::Generic(_) | Symbol::Func(_)) => called_type(module, check_result, word_start(source, offset)),
            _ => None,
        };
        let ft = called.clone().or_else(|| match sym.map(|s| &**s) {
            Some(Symbol::Func(f)) => Some(f.ty.get()),
            _ => None,
        })?;
        let ResolvedType::Func(func) = &*ft else { return None };

        // A parameter or a result of a type that did not resolve is shown as its
        // type is written (p: Nope), as the function hovers: at its name, and at a
        // call of it, as the function the call means declares it (a test's own
        // function, one of several of a name, the generic of an instance)
        let refused = refused_signature(&ft);
        let decl: Option<P<FuncSignature>> = if !refused {
            None
        } else if called.is_some() {
            called_decl(module, check_result, word_start(source, offset)).map(|d| d.signature().clone())
        } else {
            func_decl_named(module, name).map(|d| d.signature.clone())
        };
        let decl = decl.as_ref();
        Some(SignatureInfo {
            name: name.clone(),
            params: func.params.iter().enumerate().map(|(i, p)| SignatureParam { name: p.name.as_ref().map_or(String::new(), |n| n.to_string()), ty: written_param_in(source, decl, p, i) }).collect(),
            return_type: if func.returns.is_empty() {
                "()".to_string()
            } else {
                func.returns
                    .iter()
                    .enumerate()
                    .map(|(i, r)| match r.name.as_ref().filter(|n| !n.is_empty()) {
                        Some(name) => format!("{name}: {}", written_result_in(source, decl, i, &r.ty)),
                        None => written_result_in(source, decl, i, &r.ty),
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            },
        })
    })
}

// A parameter's type as its declaration writes it, where it did not resolve:
// the parameter of its name (an instance has no comptime parameters), or the
// one at its place
pub fn written_param(source: &str, decl: Option<&P<FuncSignature>>, param: &ResolvedField, i: usize) -> String {
    written_param_in(&Src::new(source), decl, param, i)
}

fn written_param_in(source: &Src, decl: Option<&P<FuncSignature>>, param: &ResolvedField, i: usize) -> String {
    let fields: &[P<ast::Field>] = match decl.map(|d| &d.input) {
        Some(Type::Composite(input)) => &input.fields,
        _ => &[],
    };
    let named = param.name.as_ref().filter(|n| !n.is_empty());
    let field = fields.iter().find(|f| named.is_some() && f.ident.as_ref() == named).or_else(|| if fields.iter().any(|f| f.comptime) { None } else { fields.get(i) });
    match field {
        Some(field) if is_refused_type(Some(&param.ty)) => source.slice(field.ty.span().start as i64, field.ty.span().end as i64),
        _ => type_to_string(&param.ty),
    }
}

// A result's type as its declaration writes it, where it did not resolve
pub fn written_result(source: &str, decl: Option<&P<FuncSignature>>, i: usize, ty: &Ty) -> String {
    written_result_in(&Src::new(source), decl, i, ty)
}

fn written_result_in(source: &Src, decl: Option<&P<FuncSignature>>, i: usize, ty: &Ty) -> String {
    let at = match decl.map(|d| &d.output) {
        Some(Type::Composite(list)) => list.fields.get(i).map(|field| field.ty.span()),
        Some(list) if i == 0 => Some(list.span()),
        _ => None,
    };
    match at {
        Some(at) if is_refused_type(Some(ty)) => source.slice(at.start as i64, at.end as i64),
        _ => type_to_string(ty),
    }
}

// The function a call at `offset` means, as the checker resolved its name:
// its declaration (or import), also one a test declares
pub fn called_decl(module: &Module, check_result: &TypeCheckResult, offset: Offset) -> Option<FuncLike> {
    let def = *check_result.symbol_refs.get(&offset)?;
    fn find(items: &[AnyNode], def: Offset) -> Option<FuncLike> {
        for decl in items {
            match decl {
                AnyNode::TestDecl(decl) => {
                    if let Some(found) = find(&test_items(decl), def) {
                        return Some(found);
                    }
                }
                AnyNode::FuncDecl(decl) if decl.span.start == def => return Some(FuncLike::Func(decl.clone())),
                AnyNode::ImportDecl(decl) => {
                    for item in &decl.items {
                        if let ImportItemKind::Func(imported) = &item.item {
                            if imported.span.start == def {
                                return Some(FuncLike::Import(imported.clone()));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }
    find(&top_items(module), def)
}

// The function a module declares under a name, exported or not
fn func_decl_named(module: &Module, name: &str) -> Option<P<FuncDecl>> {
    top_items(module).into_iter().find_map(|item| match item {
        AnyNode::FuncDecl(item) if item.ident.as_deref() == Some(name) => Some(item),
        _ => None,
    })
}

/// Lists the files under a directory, at any depth, each by its absolute
/// path: what TypeScript asks of `readdir(dir, { recursive: true })`. The
/// core reads no file system itself (it builds for wasm32-unknown-unknown).
pub trait ListFiles {
    fn list_files(&self, dir: &str) -> Vec<String>;
}

impl<F: Fn(&str) -> Vec<String>> ListFiles for F {
    fn list_files(&self, dir: &str) -> Vec<String> {
        self(dir)
    }
}

/// The symbols of every `.ents` file under `root_dir` that parses, those
/// whose name holds `query` where one is given. `list` finds the files and
/// `files` reads them (TypeScript: `readdir` and `Bun.file`).
pub fn workspace_symbols(root_dir: &str, query: Option<&str>, list: &dyn ListFiles, files: &dyn ReadFile) -> Vec<SymbolInfo> {
    let found = find_ents_files(root_dir, list);
    let mut all_symbols: Vec<SymbolInfo> = Vec::new();

    for file_path in found {
        let Some(source) = files.read_file(&file_path) else { continue };
        let result = parse(&source, &ParseOptions { file_path: Some(file_path.clone()), ..ParseOptions::default() });
        let Some(module) = result.module.filter(|_| result.errors.is_empty()) else { continue };
        let module = Rc::new(module);
        let check = typecheck(&module, None);
        let syms = document_symbols(&source, &module, &check);
        for s in syms {
            all_symbols.push(SymbolInfo { file_path: Some(file_path.clone()), ..s });
        }
    }

    if let Some(query) = query.filter(|q| !q.is_empty()) {
        let q = query.to_lowercase();
        return all_symbols.into_iter().filter(|s| s.name.to_lowercase().contains(&q)).collect();
    }
    all_symbols
}

fn find_ents_files(dir: &str, list: &dyn ListFiles) -> Vec<String> {
    let mut files: Vec<String> = list.list_files(dir).into_iter().filter(|path| path.ends_with(".ents")).collect();
    // As JavaScript sorts strings: by UTF-16 code unit
    files.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    files
}

// A type as hover shows it, with what a value of it costs
fn shown(ty: &Ty) -> String {
    type_to_string(ty) + &type_cost_annotation(ty)
}

fn type_cost_annotation(ty: &Ty) -> String {
    let u = unwrap(ty);
    match &*u {
        ResolvedType::Array(array) if array.sizes.is_some() && !array.has_size(ArraySize::Inferred) => {
            if let Some(size) = byte_size(&u) {
                return format!(" ({} bytes)", js_number(size));
            }
            // An array with no bytes (of host references) is its registers, as a
            // tuple is.
            if is_value_array(array) {
                let slots = type_to_wasm(&u).len();
                if slots > 1 {
                    return format!(" ({slots} slots)");
                }
            }
        }
        ResolvedType::Tuple(tuple) => {
            let has_array = tuple.fields.iter().any(|f| unwrap(&f.ty).as_array().is_some());
            if has_array {
                if let Some(size) = byte_size(&u) {
                    return format!(" ({} bytes)", js_number(size));
                }
            }
            let slots = type_to_wasm(&u).len();
            if slots > 1 {
                return format!(" ({slots} slots)");
            }
        }
        _ => {}
    }
    String::new()
}

// A signature as it is written: (p: Nope) -> (r: Nope)
fn written_signature(source: &Src, signature: &FuncSignature) -> String {
    // On one line, as a hover shows it, however many it is written over: a
    // line comment in it, which would run on over the rest, is left out
    let text = |from: Offset, to: Offset| -> String {
        // .replace(/(\/\*[\s\S]*?\*\/)|\/\/[^\n]*/g, (_, block) => block ?? '')
        let chars: Vec<char> = source.slice(from as i64, to as i64).chars().collect();
        let mut kept = String::new();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                if let Some(end) = (i + 2..chars.len().saturating_sub(1)).find(|j| chars[*j] == '*' && chars[*j + 1] == '/') {
                    kept.extend(&chars[i..end + 2]);
                    i = end + 2;
                    continue;
                }
            }
            if chars[i] == '/' && chars.get(i + 1) == Some(&'/') {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            kept.push(chars[i]);
            i += 1;
        }
        one_space(&kept).replace("( ", "(").replace(" )", ")").replace(",)", ")")
    };
    let FuncSignature { input, output, .. } = signature;
    let returns = match output {
        Type::Composite(output) if output.fields.is_empty() => String::new(),
        _ => format!(" -> {}", text(output.span().start, output.span().end)),
    };
    format!("{}{returns}", text(input.span().start, input.span().end))
}

fn symbol_type_string(sym: &Sym, source: &Src, name: Option<&str>, signature: Option<&P<FuncSignature>>) -> String {
    let ty = match &**sym {
        // A generic has a signature per instance, not one of its own: what there is
        // to show is the one it was written with.
        Symbol::Generic(g) => {
            let ast::Span { start, end } = g.decl.signature.span;
            return if source.len() > 0 { format!("generic func{}", source.slice(start as i64, end as i64)) } else { "generic func".to_string() };
        }
        // A generic type is a type once it is applied: until then, its declaration.
        Symbol::TypeFunc(t) => {
            let ast::Span { start, end } = t.decl.span;
            let params = if source.len() > 0 { source.index_of('(', start as i64) } else { None };
            return match params {
                Some(params) if params < end as i64 => format!("generic type{}", source.slice(params, end as i64)),
                _ => "generic type".to_string(),
            };
        }
        _ => sym.ty().expect("a symbol with a type"),
    };
    let base = type_to_string(&ty);
    match &**sym {
        Symbol::Func(_) => {
            // A parameter or a result of a type that did not resolve has no type to
            // show: the signature is as it is written, as it hovers
            return match signature {
                Some(signature) if refused_signature(&ty) && source.len() > 0 => format!("func{}", written_signature(source, signature)),
                _ => base,
            };
        }
        // A refused value (a def or a global given one) has no type to show
        Symbol::Def { .. } | Symbol::Global { .. } if is_refused_type(Some(&ty)) => return String::new(),
        // A variant: what it is constructed from, and its enum
        Symbol::Variant { index, .. } => {
            return match &*unwrap(&ty) {
                ResolvedType::Enum(e) => variant_signature(&e.variants[*index], &base),
                _ => base,
            };
        }
        // A host type is named for itself: what it is, is a host reference. A
        // name for it (type Screen = Canvas) is that type.
        Symbol::Type { .. } => {
            return match &*unwrap(&ty) {
                // An enum is written out
                ResolvedType::Enum(e) => enum_text(e, TypeTextOpts::default()),
                ResolvedType::Host(u) if !u.optional && name.is_none_or(|name| &*u.name == name) => "host".to_string(),
                _ => base,
            };
        }
        _ => {}
    }
    base + &type_cost_annotation(&ty)
}
