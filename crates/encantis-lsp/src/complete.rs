// =============================================================================
// Completion and signature help
//
// Asked while a line is being written, when the text seldom parses: the
// analysis of the text as it is leaves out the declaration being written
// (see recoverParse), and what that declaration has declared so far is known
// from the last analysis of the text when all of it parsed. A name is looked
// up as the text names it, from the place asked at, not by a hint there.
// =============================================================================

use std::cell::RefCell;
use std::rc::Rc;

use encantis_compiler::ast::{Declaration, ExportItem, Field, FuncDecl, Module, Span, Statement, TestItem, Type, TypeArg, P};
use encantis_compiler::ast_any::AnyNode;
use encantis_compiler::checker::{declared_name, is_refused_type, type_text, Symbol, TypeCheckResult, BUILTIN_NAMES};
use encantis_compiler::formatter::format_line;
use encantis_compiler::instances::binding_type_at;
use encantis_compiler::meta::{MetaKind, MetaSymbol};
use encantis_compiler::types::{is_value_array, primitive, type_to_string, unwrap, void, NamedRT, PointerRT, PrimitiveName, ResolvedField, ResolvedType, TupleRT, Ty, PRIMITIVE_NAMES};
use indexmap::IndexMap;
use serde_json::{json, Map, Value};

use crate::analysis::Analysis;
use crate::scan::{piece_at, PieceKind};
use crate::text::{is_digit, is_name_start, is_space, is_word, last_index_of, string, trim, units, Text};
use crate::words::{builtin_doc, builtin_signature, type_doc, KEYWORDS};

// An analysis to look names up in: its text, module, checker result and meta
pub type Source = Rc<Analysis>;

const MODULE_KINDS: &[MetaKind] = &[MetaKind::Func, MetaKind::Type, MetaKind::Unique, MetaKind::Global, MetaKind::Data, MetaKind::Def, MetaKind::Variant];
const OWN_KINDS: &[MetaKind] = &[MetaKind::Param, MetaKind::Local, MetaKind::Return, MetaKind::Typeparam, MetaKind::Comptime];

/// LSP's `CompletionItemKind`
mod item_kind {
    pub const METHOD: u32 = 2;
    pub const FUNCTION: u32 = 3;
    pub const FIELD: u32 = 5;
    pub const VARIABLE: u32 = 6;
    pub const ENUM: u32 = 13;
    pub const KEYWORD: u32 = 14;
    pub const ENUM_MEMBER: u32 = 20;
    pub const CONSTANT: u32 = 21;
    pub const STRUCT: u32 = 22;
    pub const OPERATOR: u32 = 24;
    pub const TYPE_PARAMETER: u32 = 25;
}
use item_kind::*;

fn item_kind_of(kind: MetaKind) -> u32 {
    match kind {
        MetaKind::Func => FUNCTION,
        MetaKind::Type => STRUCT,
        MetaKind::Unique => STRUCT,
        MetaKind::Global => VARIABLE,
        MetaKind::Local => VARIABLE,
        MetaKind::Param => VARIABLE,
        MetaKind::Return => VARIABLE,
        MetaKind::Data => CONSTANT,
        MetaKind::Def => CONSTANT,
        MetaKind::Typeparam => TYPE_PARAMETER,
        MetaKind::Comptime => FUNCTION,
        MetaKind::Variant => ENUM_MEMBER,
    }
}

/// `pos.split(':').map(Number)`: the line and character of a "line:col"
pub fn line_col(pos: &str) -> (usize, usize) {
    let mut parts = pos.split(':').map(|p| p.parse::<usize>().unwrap_or(0));
    (parts.next().unwrap_or(0), parts.next().unwrap_or(0))
}

pub fn offset_of(text: &Text, pos: &str) -> usize {
    let (line, character) = line_col(pos);
    let mut at = 0;
    for _ in 0..line {
        match text.index_of("\n", at) {
            None => return text.len(),
            Some(next) => at = next + 1,
        }
    }
    at + character
}

// Whether a place is in a comment or a literal, where nothing is completed
pub fn in_comment_or_literal(text: &Text, offset: usize) -> bool {
    if offset == 0 {
        return false;
    }
    let Some(piece) = piece_at(&text.u, offset - 1) else { return false };
    if piece.kind == PieceKind::Comment && text.starts_with("//", piece.start) {
        return offset <= piece.end;
    }
    offset < piece.end || piece.open
}

// The function an offset of a source is in, also an exported one and one a
// test declares
fn function_at(module: &Module, offset: usize, slack: usize) -> Option<P<FuncDecl>> {
    let mut found: Option<P<FuncDecl>> = None;
    let mut consider = |func: &P<FuncDecl>| {
        if offset as u64 > func.span.start && offset as u64 <= func.span.end + slack as u64 {
            found = Some(func.clone());
        }
    };
    fn of_test(children: &[TestItem], consider: &mut dyn FnMut(&P<FuncDecl>)) {
        for child in children {
            match child {
                TestItem::Stmt(Statement::Func(func)) => consider(func),
                TestItem::Test(test) => of_test(&test.children, consider),
                _ => {}
            }
        }
    }
    for decl in &module.decls {
        match decl {
            Declaration::Func(func) => consider(func),
            Declaration::Export(export) => {
                if let ExportItem::Func(func) = &export.item {
                    consider(func);
                }
            }
            Declaration::Test(test) => of_test(&test.children, &mut consider),
            _ => {}
        }
    }
    found
}

// The source that knows the declarations around an offset of the text: the
// analysis of the text as it is, where it answers there, or the last one of
// the text when it parsed, where the text up to the function asked in is as
// it was then. `slack` is how much longer the text has grown since: what ends
// after the place asked at in that analysis can end that much later now.
struct Found {
    source: Source,
    func: Option<P<FuncDecl>>,
    slack: usize,
}

fn source_for(text: &Text, offset: usize, current: Option<&Source>, parsed: Option<&Source>, answers: &dyn Fn(usize) -> bool) -> Option<Found> {
    if let Some(current) = current {
        if answers(offset) {
            return Some(Found { source: current.clone(), func: function_at(&current.module, offset, 0), slack: 0 });
        }
    }
    if let Some(parsed) = parsed {
        let slack = text.len().saturating_sub(parsed.text.len());
        let func = function_at(&parsed.module, offset, slack);
        let same = match &func {
            None => true,
            Some(func) => text.units(0, func.span.start as usize) == parsed.text.units(0, func.span.start as usize),
        };
        if same {
            return Some(Found { source: parsed.clone(), func, slack });
        }
    }
    current.map(|current| Found { source: current.clone(), func: None, slack: 0 })
}

// What a local is seen in, from where it is declared to the end of the
// innermost block, for, if or match arm it is declared in. The name an if let
// binds, in the branch's head, is seen in its branch alone: not in an elif or
// else after it.
const SCOPES: &[&str] = &["Block", "ForStmt", "IfExpr", "MatchArm"];

fn scope_of(func: &FuncDecl, at: usize) -> (usize, usize) {
    let mut scope = (at, func.span.end as usize);
    fn visit(node: &AnyNode, at: usize, scope: &mut (usize, usize)) {
        let span = node.span();
        if let Some(span) = span {
            if (at as u64) < span.start || at as u64 >= span.end {
                return;
            }
        }
        let branch: Option<Span> = match node {
            AnyNode::IfExpr(n) if n.pattern.is_some() => Some(n.then_branch.span()),
            AnyNode::ElifBranch(n) if n.pattern.is_some() => Some(n.then_branch.span()),
            _ => None,
        };
        if let Some(branch) = branch {
            if (at as u64) < branch.start {
                *scope = (branch.start as usize, branch.end as usize);
                return;
            }
        }
        if let Some(span) = span {
            if SCOPES.contains(&node.kind()) && (span.end as usize) < scope.1 {
                scope.1 = span.end as usize;
            }
        }
        for (_, child) in node.entries() {
            visit(&child, at, scope);
        }
    }
    visit(&AnyNode::from(&func.body), at, &mut scope);
    scope
}

// The parameters and locals declared in a function before an offset and
// seen there, the latest of each name: what a name there means
fn own_names<'a>(source: &'a Analysis, func: Option<&FuncDecl>, offset: usize, slack: usize) -> IndexMap<&'a str, (&'a MetaSymbol, usize)> {
    let mut names: IndexMap<&str, (&MetaSymbol, usize)> = IndexMap::new();
    let Some(func) = func else { return names };
    for symbol in &source.meta.symbols {
        if !OWN_KINDS.contains(&symbol.kind) {
            continue;
        }
        let at = offset_of(&source.text, &symbol.def);
        if (at as u64) < func.span.start || at >= offset {
            continue;
        }
        if symbol.kind == MetaKind::Local {
            let scope = scope_of(func, at);
            if offset < scope.0 || scope.1 + slack <= offset {
                continue;
            }
        }
        match names.get(symbol.name.as_str()) {
            Some(known) if known.1 >= at => {}
            _ => {
                names.insert(&symbol.name, (symbol, at));
            }
        }
    }
    names
}

fn module_names<'a>(sources: &[Option<&'a Source>]) -> IndexMap<&'a str, (&'a MetaSymbol, &'a Source)> {
    let mut names: IndexMap<&str, (&MetaSymbol, &Source)> = IndexMap::new();
    for source in sources.iter().flatten() {
        for symbol in &source.meta.symbols {
            if MODULE_KINDS.contains(&symbol.kind) && !names.contains_key(symbol.name.as_str()) {
                names.insert(&symbol.name, (symbol, source));
            }
        }
    }
    names
}

fn type_of(source: &Analysis, symbol: &MetaSymbol) -> String {
    // A refused value has no type to show
    if symbol.refused {
        return String::new();
    }
    match source.meta.types.get(symbol.ty) {
        Some(ty) if !ty.ty.is_empty() => format_line(&ty.ty),
        _ => String::new(),
    }
}

// A type is an enum where its name is one, as the outline has it
fn kind_of(symbol: &MetaSymbol, source: &Analysis) -> u32 {
    if symbol.kind == MetaKind::Type {
        if let Some(Symbol::Type { ty, .. }) = source.check().symbols.get(symbol.name.as_str()).map(|s| &**s) {
            if unwrap(&ty.get()).kind() == "enum" {
                return ENUM;
            }
        }
    }
    item_kind_of(symbol.kind)
}

fn item(symbol: &MetaSymbol, source: &Analysis, sort: &str) -> Value {
    let detail = type_of(source, symbol);
    let mut item = Map::new();
    item.insert("label".into(), json!(symbol.name));
    item.insert("kind".into(), json!(kind_of(symbol, source)));
    if !detail.is_empty() {
        item.insert("detail".into(), json!(detail));
    }
    if let Some(doc) = symbol.doc.as_ref().filter(|d| !d.is_empty()) {
        item.insert("documentation".into(), json!({ "kind": "markdown", "value": doc }));
    }
    item.insert("sortText".into(), json!(format!("{sort}{}", symbol.name)));
    Value::Object(item)
}

// What to complete at an offset of the text: after a point, the members of
// what is before it; elsewhere, the names seen there, the builtins, the
// primitive types and the keywords.
pub fn complete(text: &Text, offset: usize, current: Option<&Source>, parsed: Option<&Source>, answers: &dyn Fn(usize) -> bool) -> Vec<Value> {
    if in_comment_or_literal(text, offset) {
        return Vec::new();
    }
    let mut start = offset;
    while start > 0 && is_word(text.at(start - 1)) {
        start -= 1;
    }
    // After a number's digits, a point starts its fraction.
    if start < offset && is_digit(text.at(start)) {
        return Vec::new();
    }
    if text.before(start) == b'.' as u16 {
        return members(text, start - 1, current, parsed, answers);
    }

    let found = source_for(text, start, current, parsed, answers);
    let mut items: Vec<Value> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut add = |label: &str, entry: Value| {
        if seen.insert(label.to_string()) {
            items.push(entry);
        }
    };
    if let Some(found) = &found {
        for (name, (symbol, _)) in own_names(&found.source, found.func.as_deref(), start, found.slack) {
            add(name, item(symbol, &found.source, "0"));
        }
    }
    for (name, (symbol, source)) in module_names(&[found.as_ref().map(|f| &f.source), current, parsed]) {
        add(name, item(symbol, source, "1"));
    }
    for name in BUILTIN_NAMES {
        let mut entry = Map::new();
        entry.insert("label".into(), json!(name));
        entry.insert("kind".into(), json!(FUNCTION));
        entry.insert("detail".into(), json!(builtin_signature(name).unwrap_or("builtin")));
        if let Some(doc) = builtin_doc(name) {
            entry.insert("documentation".into(), json!(doc));
        }
        entry.insert("sortText".into(), json!(format!("2{name}")));
        add(name, Value::Object(entry));
    }
    for name in PRIMITIVE_NAMES {
        add(name, json!({ "label": name, "kind": KEYWORD, "detail": type_doc(name).unwrap_or("type"), "sortText": format!("3{name}") }));
    }
    for name in KEYWORDS {
        add(name, json!({ "label": name, "kind": KEYWORD, "sortText": format!("4{name}") }));
    }
    items
}

// A generic's parameters as written, but for its comptime ones
fn runtime_params(decl: &FuncDecl) -> Vec<P<Field>> {
    match &decl.signature.input {
        Type::Composite(input) => input.fields.iter().filter(|f| !f.comptime && !matches!(f.ty, Type::TypeType(_))).cloned().collect(),
        _ => Vec::new(),
    }
}

// The function a module declares under a name, exported or not
fn func_named(module: &Module, name: &str) -> Option<P<FuncDecl>> {
    for decl in &module.decls {
        let func = match decl {
            Declaration::Func(func) => func,
            Declaration::Export(export) => match &export.item {
                ExportItem::Func(func) => func,
                _ => continue,
            },
            _ => continue,
        };
        if func.ident.as_deref() == Some(name) {
            return Some(func.clone());
        }
    }
    None
}

// A generic's result as written, or '' for none
fn output_text(decl: &FuncDecl) -> String {
    let output = &decl.signature.output;
    if let Type::Composite(output) = output {
        if output.fields.is_empty() {
            return String::new();
        }
    }
    type_text(output)
}

fn param_text(p: &Field) -> String {
    match p.ident.as_ref().filter(|i| !i.is_empty()) {
        Some(ident) => format!("{ident}: {}", type_text(&p.ty)),
        None => type_text(&p.ty),
    }
}

// A generic's signature as written, but for its comptime parameters
fn generic_signature(decl: &FuncDecl) -> String {
    let params: Vec<String> = runtime_params(decl).iter().map(|p| param_text(p)).collect();
    let output = output_text(decl);
    format!("({}){}", params.join(", "), if output.is_empty() { String::new() } else { format!(" -> {output}") })
}

// The steps from a name to the point before what is completed:
// `a.b[i].` is a, then .b, then an index
enum Step {
    Field(String),
    Index,
    Deref,
}

struct Chain {
    head: String,
    at: usize,
    steps: Vec<Step>,
}

fn chain_before(text: &Text, dot: usize) -> Option<Chain> {
    let mut steps: Vec<Step> = Vec::new();
    let mut i = dot;
    loop {
        if text.before(i) == b']' as u16 {
            // An index, its brackets balanced
            let mut depth = 0;
            let mut j = i as i64 - 1;
            while j >= 0 {
                let c = text.at(j as usize);
                if c == b']' as u16 {
                    depth += 1;
                } else if c == b'[' as u16 {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                j -= 1;
            }
            if j < 0 {
                return None;
            }
            steps.insert(0, Step::Index);
            i = j as usize;
            continue;
        }
        if i >= 2 && text.at(i - 1) == b'*' as u16 && text.at(i - 2) == b'.' as u16 {
            steps.insert(0, Step::Deref);
            i -= 2;
            continue;
        }
        let mut s = i;
        while s > 0 && is_word(text.at(s - 1)) {
            s -= 1;
        }
        if !(s < i && is_name_start(text.at(s))) {
            return None;
        }
        let word = text.slice(s, i);
        if text.before(s) == b'.' as u16 {
            steps.insert(0, Step::Field(word));
            i = s - 1;
            continue;
        }
        return Some(Chain { head: word, at: s, steps });
    }
}

fn step(ty: &Ty, by: &Step) -> Option<Ty> {
    let t = unwrap(ty);
    match by {
        Step::Deref => match &*t {
            ResolvedType::Pointer(p) => Some(p.pointee.clone()),
            _ => None,
        },
        Step::Index => {
            let of = match &*t {
                ResolvedType::Pointer(p) => unwrap(&p.pointee),
                _ => t.clone(),
            };
            match &*of {
                ResolvedType::Array(a) => return Some(a.element.clone()),
                ResolvedType::Slice(s) => return Some(s.element.clone()),
                _ => {}
            }
            match &*t {
                ResolvedType::Pointer(p) => Some(p.pointee.clone()),
                _ => None,
            }
        }
        Step::Field(field) => {
            let inner = match &*t {
                ResolvedType::Pointer(p) => unwrap(&p.pointee),
                _ => t.clone(),
            };
            match &*inner {
                ResolvedType::Tuple(tuple) => tuple.fields.iter().find(|f| f.name.as_deref() == Some(field.as_str())).map(|f| f.ty.clone()),
                _ => None,
            }
        }
    }
}

// The type a name has at an offset of the text: a parameter or local
// declared before it in its function, also one declared on a line of the text
// no analysis has seen yet, or else a name of the module
fn name_type(text: &Text, source: &Analysis, func: Option<&FuncDecl>, name: &str, offset: usize, depth: usize, slack: usize) -> Option<Ty> {
    let own = own_names(source, func, offset, slack).get(name).map(|(_, at)| *at);
    let written = if depth < 4 { written_let(text, func, name, offset) } else { None };
    if let Some(written) = &written {
        if own.is_none_or(|own| written.at > own) {
            if let Some(ty) = written_type(text, source, func, written, depth) {
                return Some(ty);
            }
        }
    }
    if let Some(own) = own {
        return binding_type_at(&source.module, source.check(), own as u64);
    }
    source.check().symbols.get(name).and_then(|symbol| symbol.ty())
}

struct Written {
    at: usize,
    ty: Option<String>,
    value: Option<String>,
}

// /\blet\s+NAME(?![A-Za-z0-9_-])\s*(?::\s*([^=\n]+?))?\s*=\s*([^\n;]+)/ at
// `i`: where the match ends, and its two groups
fn let_at(u: &[u16], name: &[u16], i: usize) -> Option<(usize, Option<(usize, usize)>, (usize, usize))> {
    let at = |i: usize| u.get(i).copied().unwrap_or(0);
    let spaces = |mut i: usize| {
        while i < u.len() && is_space(u[i]) {
            i += 1;
        }
        i
    };
    let word_char = |c: u16| is_word(c) && c != b'-' as u16;
    if i > 0 && word_char(u[i - 1]) {
        return None;
    }
    let l = units("let");
    if u.len() < i + 3 || u[i..i + 3] != l[..] {
        return None;
    }
    let p = spaces(i + 3);
    if p == i + 3 || u.len() < p + name.len() || u[p..p + name.len()] != name[..] {
        return None;
    }
    let p = p + name.len();
    if p < u.len() && is_word(u[p]) {
        return None;
    }
    let s1 = spaces(p);
    let in_group = |c: u16| c != b'=' as u16 && c != 10;
    // The type written, and where the `=` after it is
    let mut ty: Option<(usize, usize)> = None;
    let mut eq: Option<usize> = None;
    if at(s1) == b':' as u16 && s1 < u.len() {
        let q = s1 + 1;
        let mut g = spaces(q);
        loop {
            // The shortest group from `g` that an `=` follows, past spaces
            let mut e = g;
            while e < u.len() && in_group(u[e]) {
                e += 1;
                let after = spaces(e);
                if after < u.len() && u[after] == b'=' as u16 {
                    ty = Some((g, e));
                    eq = Some(after);
                    break;
                }
            }
            if eq.is_some() || g == q {
                break;
            }
            g -= 1;
        }
    } else if s1 < u.len() && u[s1] == b'=' as u16 {
        eq = Some(s1);
    }
    let eq = eq?;
    let in_value = |c: u16| c != 10 && c != b';' as u16;
    let mut v = spaces(eq + 1);
    loop {
        if v < u.len() && in_value(u[v]) {
            break;
        }
        if v == eq + 1 {
            return None;
        }
        v -= 1;
    }
    let mut end = v;
    while end < u.len() && in_value(u[end]) {
        end += 1;
    }
    Some((end, ty, (v, end)))
}

// The last `let name` written before an offset, in the function it is in:
// where it is, and its type or value as written
fn written_let(text: &Text, func: Option<&FuncDecl>, name: &str, offset: usize) -> Option<Written> {
    let u = &text.u[..];
    let from = match func {
        Some(func) => func.span.start as usize,
        None => last_index_of(u, &units("\nfunc"), offset).unwrap_or(0).max(last_index_of(u, &units("\nexport"), offset).unwrap_or(0)),
    };
    let name = units(name);
    let mut found: Option<Written> = None;
    let mut i = from;
    while i < u.len() {
        match let_at(u, &name, i) {
            Some((end, ty, value)) => {
                if i >= offset {
                    break;
                }
                found = Some(Written { at: i, ty: ty.map(|(a, b)| string(trim(&u[a..b]))), value: Some(string(trim(&u[value.0..value.1]))) });
                i = end.max(i + 1);
            }
            None => i += 1,
        }
    }
    found
}

fn is_name(text: &[u16], first: impl Fn(u16) -> bool) -> bool {
    text.first().is_some_and(|c| first(*c)) && text.iter().all(|c| is_word(*c))
}

fn lower(c: u16) -> bool {
    c >= b'a' as u16 && c <= b'z' as u16
}

fn upper(c: u16) -> bool {
    c >= b'A' as u16 && c <= b'Z' as u16
}

fn written_type(text: &Text, source: &Analysis, func: Option<&FuncDecl>, written: &Written, depth: usize) -> Option<Ty> {
    let check = source.check();
    // A type written as a name: a type of the module
    if let Some(ty) = written.ty.as_ref().filter(|t| !t.is_empty()) {
        if !is_name(&units(ty), upper) {
            return None;
        }
        return match check.symbols.get(ty.as_str()).map(|s| &**s) {
            Some(Symbol::Type { ty, .. }) => Some(ty.get()),
            _ => None,
        };
    }
    let value = units(written.value.as_deref().unwrap_or(""));
    // A call: what the function returns, and a generic's result as its
    // declaration writes it, with the comptime arguments written here
    // /^([a-z][A-Za-z0-9_-]*)\((.*)\)\s*$/
    let name_end = value.iter().take_while(|c| is_word(**c)).count();
    let no_break = |part: &[u16]| !part.iter().any(|c| matches!(*c, 10 | 13 | 0x2028 | 0x2029));
    if name_end > 0 && lower(value[0]) && value.get(name_end) == Some(&(b'(' as u16)) {
        let close = trim(&value).len();
        if close > name_end + 1 && value[close - 1] == b')' as u16 && no_break(&value[name_end + 1..close - 1]) {
            let name = string(&value[..name_end]);
            return match check.symbols.get(name.as_str()).map(|s| &**s) {
                Some(Symbol::Func(f)) => {
                    let ty = f.ty.get();
                    let returns = &ty.as_func()?.returns;
                    if returns.len() == 1 { Some(returns[0].ty.clone()) } else { None }
                }
                Some(Symbol::Generic(g)) => generic_result(&g.decl, &split_arguments(&value[name_end + 1..close - 1]), check),
                _ => None,
            };
        }
    }
    // A name and its fields: what the last field is
    // /^([a-z][A-Za-z0-9_-]*)((?:\.[a-z][A-Za-z0-9_-]*)*)\s*$/
    let body = crate::text::trim_end(&value);
    let mut parts = body.split(|c| *c == b'.' as u16);
    let head = parts.next()?;
    let fields: Vec<&[u16]> = parts.collect();
    if !is_name(head, lower) || !fields.iter().all(|f| is_name(f, lower)) {
        return None;
    }
    let mut ty = name_type(text, source, func, &string(head), written.at, depth + 1, 0);
    for field in fields {
        ty = ty.and_then(|ty| step(&ty, &Step::Field(string(field))));
    }
    ty
}

// What a receiver is matched with a function's first parameter by, past
// pointers: a struct by the names of its fields (a generic type's
// application is its body, Vec(u32) a (ptr, len, cap)), anything else by
// how it is written
// The fields' types count, but for a generic's parameter (writtenKey), whose
// fields' types are written with its type parameters.
fn receiver_key(ty: &Ty, typed: bool) -> String {
    let mut t = unwrap(ty);
    while let ResolvedType::Pointer(p) = &*t {
        let next = unwrap(&p.pointee);
        t = next;
    }
    if let ResolvedType::Tuple(tuple) = &*t {
        if !tuple.fields.is_empty() && tuple.fields.iter().all(|f| f.name.as_ref().is_some_and(|n| !n.is_empty())) {
            let fields: Vec<String> = tuple
                .fields
                .iter()
                .map(|f| {
                    let name = f.name.as_deref().unwrap_or("");
                    if typed { format!("{name}:{}", type_to_string(&f.ty)) } else { name.to_string() }
                })
                .collect();
            return format!("fields:{}", fields.join(","));
        }
    }
    shape(&type_to_string(&t))
}

// The same for a generic's parameter as written, where its type is not
// resolved: a generic type applied (Vec(T)) is the fields of its body. A
// type parameter (T) takes anything, and matches no receiver in particular.
fn written_key(ty: &Type, check: &TypeCheckResult) -> Option<String> {
    let mut t = ty.clone();
    loop {
        let next = match &t {
            Type::Pointer(p) => p.pointee.clone(),
            Type::Optional(o) => o.ty.clone(),
            _ => break,
        };
        t = next;
    }
    match &t {
        Type::Apply(apply) => {
            if let Some(Symbol::TypeFunc(f)) = check.symbols.get(&apply.name).map(|s| &**s) {
                if let Type::Composite(body) = &f.decl.body {
                    let names: Vec<&str> = body.fields.iter().map(|f| f.ident.as_deref().unwrap_or("")).collect();
                    if !names.is_empty() && names.iter().all(|n| !n.is_empty()) {
                        return Some(format!("fields:{}", names.join(",")));
                    }
                }
            }
            Some(apply.name.to_string())
        }
        Type::Ref(r) => match check.symbols.get(&r.name).map(|s| &**s) {
            Some(Symbol::Type { ty, .. }) => Some(receiver_key(&ty.get(), false)),
            _ => None,
        },
        other => Some(shape(&type_text(other))),
    }
}

// The arguments of a call as written, split at its own commas
fn split_arguments(written: &[u16]) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let mut depth = 0i64;
    let mut from = 0;
    for (i, &ch) in written.iter().enumerate() {
        if ch == b'(' as u16 || ch == b'[' as u16 || ch == b'{' as u16 {
            depth += 1;
        } else if ch == b')' as u16 || ch == b']' as u16 || ch == b'}' as u16 {
            depth -= 1;
        } else if ch == b',' as u16 && depth == 0 {
            args.push(string(trim(&written[from..i])));
            from = i + 1;
        }
    }
    if !trim(written).is_empty() {
        args.push(string(trim(&written[from..])));
    }
    args
}

// Each whole name in a type as written replaced by what it is given
fn substituted(written: &str, given: &IndexMap<String, String>) -> String {
    let u = units(written);
    let mut out = String::new();
    let mut i = 0;
    while i < u.len() {
        if is_name_start(u[i]) {
            let start = i;
            while i < u.len() && is_word(u[i]) {
                i += 1;
            }
            let name = string(&u[start..i]);
            out.push_str(given.get(&name).unwrap_or(&name));
        } else {
            let start = i;
            while i < u.len() && !is_name_start(u[i]) {
                i += 1;
            }
            out.push_str(&string(&u[start..i]));
        }
    }
    out
}

// What a generic returns as its declaration writes it, with these arguments
// given for its comptime parameters: enough of a type to list its fields and
// to find its methods (a generic type's body, its fields' types written out)
fn generic_result(decl: &FuncDecl, args: &[String], check: &TypeCheckResult) -> Option<Ty> {
    let mut given: IndexMap<String, String> = IndexMap::new();
    if let Type::Composite(input) = &decl.signature.input {
        for (i, param) in input.fields.iter().enumerate() {
            if let (true, Some(ident), Some(arg)) = (param.comptime, param.ident.as_ref().filter(|i| !i.is_empty()), args.get(i)) {
                given.insert(ident.to_string(), arg.clone());
            }
        }
    }
    written_as_type(&decl.signature.output, &given, check)
}

fn written_as_type(ty: &Type, given: &IndexMap<String, String>, check: &TypeCheckResult) -> Option<Ty> {
    match ty {
        Type::Pointer(pointer) => {
            let pointee = written_as_type(&pointer.pointee, given, check)?;
            Some(Rc::new(ResolvedType::Pointer(PointerRT { pointee, boundary: false, mutable: pointer.mutable == Some(true), optional: false })))
        }
        Type::Ref(r) => {
            let name = given.get(&*r.name).map(String::as_str).unwrap_or(&r.name);
            if let Some(p) = PrimitiveName::from_name(name) {
                return Some(primitive(p, None));
            }
            match check.symbols.get(name).map(|s| &**s) {
                Some(Symbol::Type { ty, .. }) => Some(ty.get()),
                _ => None,
            }
        }
        Type::Apply(apply) => {
            let Some(Symbol::TypeFunc(f)) = check.symbols.get(&apply.name).map(|s| &**s) else { return None };
            let Type::Composite(body) = &f.decl.body else { return None };
            let mut own: IndexMap<String, String> = IndexMap::new();
            for (i, param) in f.decl.params.iter().enumerate() {
                if let (Some(ident), Some(TypeArg::Type(arg))) = (param.ident.as_ref().filter(|i| !i.is_empty()), apply.args.get(i)) {
                    own.insert(ident.to_string(), substituted(&type_text(arg), given));
                }
            }
            let fields = body
                .fields
                .iter()
                .map(|field| ResolvedField {
                    name: field.ident.clone(),
                    ty: Rc::new(ResolvedType::Named(NamedRT { name: substituted(&type_text(&field.ty), &own).into(), ty: void() })),
                    at: None,
                })
                .collect();
            Some(Rc::new(ResolvedType::Tuple(TupleRT { fields })))
        }
        _ => None,
    }
}

// A type as written, past pointers and optionals
fn shape(written: &str) -> String {
    // /^(?:\?|\*mut\s+|\*)+/
    let u = units(written);
    let mut i = 0;
    loop {
        if u.get(i) == Some(&(b'?' as u16)) {
            i += 1;
            continue;
        }
        if u.get(i) == Some(&(b'*' as u16)) {
            let m = units("mut");
            if u.len() >= i + 4 && u[i + 1..i + 4] == m[..] && u.get(i + 4).is_some_and(|c| is_space(*c)) {
                i += 4;
                while i < u.len() && is_space(u[i]) {
                    i += 1;
                }
            } else {
                i += 1;
            }
            continue;
        }
        break;
    }
    string(&u[i..])
}

fn members(text: &Text, dot: usize, current: Option<&Source>, parsed: Option<&Source>, answers: &dyn Fn(usize) -> bool) -> Vec<Value> {
    let Some(chain) = chain_before(text, dot) else { return Vec::new() };
    let Some(found) = source_for(text, chain.at, current, parsed, answers) else { return Vec::new() };
    let (source, func, slack) = (&found.source, found.func.as_deref(), found.slack);
    let mut ty = name_type(text, source, func, &chain.head, chain.at, 0, slack);
    for by in &chain.steps {
        ty = ty.and_then(|ty| step(&ty, by));
    }
    let Some(ty) = ty else { return Vec::new() };

    let items: RefCell<Vec<Value>> = RefCell::new(Vec::new());
    let labels: RefCell<Vec<String>> = RefCell::new(Vec::new());
    let push = |label: &str, kind: u32, detail: String, sort: &str| {
        labels.borrow_mut().push(label.to_string());
        items.borrow_mut().push(json!({ "label": label, "kind": kind, "detail": detail, "sortText": format!("{sort}{label}") }));
    };
    let t = unwrap(&ty);
    let inner = match &*t {
        ResolvedType::Pointer(p) => unwrap(&p.pointee),
        _ => t.clone(),
    };
    if let ResolvedType::Tuple(tuple) = &*inner {
        for (i, f) in tuple.fields.iter().enumerate() {
            let label = f.name.as_ref().map_or_else(|| i.to_string(), |n| n.to_string());
            push(&label, FIELD, type_to_string(&f.ty), "0");
        }
    }
    // .* on a pointer to one value (a many-pointer is indexed instead), and
    // the memory of a pointer, a slice or an array read as another type
    if let ResolvedType::Pointer(p) = &*t {
        if !matches!(&*inner, ResolvedType::Array(a) if a.sizes.is_none()) {
            push("*", OPERATOR, type_to_string(&p.pointee), "1");
        }
    }
    if matches!(&*t, ResolvedType::Pointer(_) | ResolvedType::Slice(_) | ResolvedType::Array(_)) {
        for name in PRIMITIVE_NAMES {
            if *name != "bool" {
                push(name, TYPE_PARAMETER, format!("[*]{name}: the memory read as {name}"), "3");
            }
        }
    }
    let element = match &*inner {
        ResolvedType::Slice(s) => Some((&s.element, true, false)),
        ResolvedType::Array(a) => Some((&a.element, a.sizes.is_some(), !is_value_array(a))),
        _ => None,
    };
    if let Some((element, len, not_value)) = element {
        let slice = matches!(&*inner, ResolvedType::Slice(_));
        if len {
            push("len", FIELD, "u32".to_string(), "1");
        }
        if slice || matches!(&*t, ResolvedType::Pointer(_)) || not_value {
            push("ptr", FIELD, format!("[*]{}", type_to_string(element)), "1");
        }
        push("wid", FIELD, "u32: the width of an element".to_string(), "1");
    }

    // Functions called as methods: x.f(a) is f(x, a), for an f whose first
    // parameter (past its comptime ones) takes what x is
    let receiver = receiver_key(&ty, true);
    let by_names = receiver_key(&ty, false);
    let check = source.check();
    for (key, symbol) in &check.symbols {
        let name = declared_name(key);
        // An instance of a generic (second<u32>) is no name to write.
        if labels.borrow().contains(&name) || name.contains('<') {
            continue;
        }
        let (matches, signature) = match &**symbol {
            Symbol::Func(f) if f.alias.is_none() => {
                let ty = f.ty.get();
                let param = ty.as_func().and_then(|func| func.params.first());
                let signature = type_to_string(&ty);
                (param.is_some_and(|param| receiver_key(&param.ty, true) == receiver), signature.strip_prefix("func").unwrap_or(&signature).to_string())
            }
            Symbol::Generic(g) => {
                let params = runtime_params(&g.decl);
                (params.first().is_some_and(|param| written_key(&param.ty, check).as_deref() == Some(by_names.as_str())), generic_signature(&g.decl))
            }
            _ => (false, String::new()),
        };
        if !matches {
            continue;
        }
        push(&name, METHOD, signature, "2");
    }
    items.into_inner()
}

// The call an offset is in the arguments of: the name called, where it is,
// whether it is called as a method, and which argument the offset is in
struct Call {
    name: String,
    at: usize,
    method: bool,
    argument: usize,
}

// /^\s*(?:export\s+|inline\s+)*(?:func|type|global|data|def|test|import)\b/
fn starts_declaration(window: &[u16]) -> bool {
    let word = |i: usize, w: &str| {
        let w = units(w);
        window.len() >= i + w.len() && window[i..i + w.len()] == w[..]
    };
    let spaces = |mut i: usize| {
        while i < window.len() && is_space(window[i]) {
            i += 1;
        }
        i
    };
    let mut i = spaces(0);
    loop {
        let modifier = ["export", "inline"].iter().find(|m| word(i, m) && spaces(i + 6) > i + 6);
        match modifier {
            Some(_) => i = spaces(i + 6),
            None => break,
        }
    }
    ["func", "type", "global", "data", "def", "test", "import"].iter().any(|keyword| {
        let end = i + keyword.len();
        word(i, keyword) && !window.get(end).is_some_and(|c| is_word(*c) && *c != b'-' as u16)
    })
}

fn call_around(text: &Text, offset: usize) -> Option<Call> {
    let mut depth = 0;
    let mut commas = 0;
    let mut i = offset.min(text.len());
    while i > 0 {
        i -= 1;
        let ch = text.at(i);
        if ch == b')' as u16 || ch == b']' as u16 || ch == b'}' as u16 {
            depth += 1;
        } else if ch == b'[' as u16 || ch == b'{' as u16 {
            if depth == 0 {
                return None;
            }
            depth -= 1;
        } else if ch == b'(' as u16 {
            if depth > 0 {
                depth -= 1;
                continue;
            }
            let mut s = i;
            while s > 0 && is_word(text.at(s - 1)) {
                s -= 1;
            }
            if !(s < i && is_name_start(text.at(s))) {
                return None;
            }
            return Some(Call { name: text.slice(s, i), at: s, method: text.before(s) == b'.' as u16, argument: commas });
        } else if ch == b',' as u16 && depth == 0 {
            commas += 1;
        } else if ch == b'\n' as u16 && starts_declaration(text.units(i + 1, i + 40)) {
            return None;
        }
    }
    None
}

fn field_text(f: &ResolvedField) -> String {
    match f.name.as_ref().filter(|n| !n.is_empty()) {
        Some(name) => format!("{name}: {}", type_to_string(&f.ty)),
        None => type_to_string(&f.ty),
    }
}

// The signature of the function whose arguments an offset is in, with the
// parameter the offset is at
pub fn signature_help(text: &Text, offset: usize, current: Option<&Source>, parsed: Option<&Source>, answers: &dyn Fn(usize) -> bool) -> Option<Value> {
    if in_comment_or_literal(text, offset) {
        return None;
    }
    let call = call_around(text, offset)?;
    let found = source_for(text, call.at, current, parsed, answers)?;
    let source = &found.source;
    let symbol = source.check().symbols.get(call.name.as_str()).map(|s| &**s);
    let params: Vec<String>;
    let returns: String;
    // A function with a parameter or a result of a type that did not resolve
    // shows its signature as written, as it hovers
    let func = match symbol {
        Some(Symbol::Func(f)) => Some(f.ty.get()),
        _ => None,
    };
    let refused = func.as_ref().and_then(|ty| ty.as_func()).is_some_and(|f| f.params.iter().chain(f.returns.iter()).any(|f| is_refused_type(Some(&f.ty))));
    let written = if refused { func_named(&source.module, &call.name) } else { None };
    if let Some(written) = written {
        params = runtime_params(&written).iter().map(|p| param_text(p)).collect();
        returns = output_text(&written);
    } else if let Some(func) = func.as_ref().and_then(|ty| ty.as_func()) {
        params = func.params.iter().map(field_text).collect();
        returns = func.returns.iter().map(field_text).collect::<Vec<_>>().join(", ");
    } else if let Some(Symbol::Generic(g)) = symbol {
        params = runtime_params(&g.decl).iter().map(|p| param_text(p)).collect();
        returns = output_text(&g.decl);
    } else if let (Some(signature), None) = (builtin_signature(&call.name), symbol) {
        let written = signature.strip_prefix("builtin ").unwrap_or(signature);
        let open = written.find('(').map_or(0, |i| i + 1);
        let close = written.rfind(')').unwrap_or(0);
        let inner = if open <= close { &written[open..close] } else { "" };
        // inner.split(/,\s*/)
        params = if inner.is_empty() { Vec::new() } else { inner.split(',').enumerate().map(|(i, p)| if i == 0 { p.to_string() } else { p.trim_start().to_string() }).collect() };
        returns = written.split("->").nth(1).map(|r| r.trim().to_string()).unwrap_or_default();
    } else {
        return None;
    }
    let label = format!("{}({}){}", call.name, params.join(", "), if returns.is_empty() { String::new() } else { format!(" -> {returns}") });
    let mut from = units(&call.name).len() + 1;
    let parameters: Vec<Value> = params
        .iter()
        .map(|p| {
            let length = units(p).len();
            let range = json!([from, from + length]);
            from += length + 2;
            json!({ "label": range })
        })
        .collect();
    // Called as a method, the receiver is the first argument.
    let active = call.argument + usize::from(call.method);
    let active = active.min(parameters.len().saturating_sub(1));
    Some(json!({ "signatures": [{ "label": label, "parameters": parameters }], "activeSignature": 0, "activeParameter": active }))
}
