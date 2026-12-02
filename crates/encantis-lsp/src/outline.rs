// =============================================================================
// A module's outline: what VS Code shows in the Outline view, in the
// breadcrumbs and in Go to Symbol (Ctrl+Shift+O)
// =============================================================================

use encantis_compiler::ast::{ExportItem, ImportItemKind, Module, Pattern, PatternElementKind, Span, Type};
use encantis_compiler::ast_any::AnyNode;
use encantis_compiler::checker::spell_string;
use encantis_compiler::utils::js_number;
use serde_json::{json, Map, Value};

use crate::scan::name_after;
use crate::text::{is_name_start, is_space, is_word, range_json, string, trim_end, units, Position, Text};

/// LSP's `SymbolKind`
pub mod symbol_kind {
    pub const MODULE: u32 = 2;
    pub const NAMESPACE: u32 = 3;
    pub const FIELD: u32 = 8;
    pub const ENUM: u32 = 10;
    pub const INTERFACE: u32 = 11;
    pub const FUNCTION: u32 = 12;
    pub const VARIABLE: u32 = 13;
    pub const CONSTANT: u32 = 14;
    pub const OBJECT: u32 = 19;
    pub const ENUM_MEMBER: u32 = 22;
    pub const STRUCT: u32 = 23;
    pub const TYPE_PARAMETER: u32 = 26;
}
use symbol_kind::*;

struct Outline<'a> {
    text: &'a Text,
    position_at: &'a dyn Fn(usize) -> Position,
    // The type of what is named at an offset, as hover shows it, if known
    detail_of: &'a dyn Fn(usize) -> Option<String>,
}

fn children_entry(symbol: &mut Map<String, Value>, children: Vec<Value>) {
    if !children.is_empty() {
        symbol.insert("children".into(), Value::Array(children));
    }
}

impl Outline<'_> {
    fn range(&self, start: usize, end: usize) -> Value {
        range_json((self.position_at)(start), (self.position_at)(end))
    }

    fn span(&self, span: Span) -> Value {
        self.range(span.start as usize, span.end as usize)
    }

    // A symbol named where `name` is first written in its declaration, or at
    // the declaration's start where it is not found there
    fn named(&self, name: &str, kind: u32, span: Span, name_from: Option<u64>, detail: Option<String>, children: Vec<Value>) -> Value {
        let length = units(name).len();
        let (from, to) = (span.start as usize, span.end as usize);
        let at = name_after(self.text, name, name_from.unwrap_or(span.start) as usize);
        let start = match at {
            Some(at) if at >= from && at + length <= to => at,
            _ => from,
        };
        let end = if Some(start) == at { start + length } else { to.min(start + 1) };
        let mut symbol = Map::new();
        symbol.insert("name".into(), json!(name));
        symbol.insert("kind".into(), json!(kind));
        symbol.insert("range".into(), self.span(span));
        symbol.insert("selectionRange".into(), self.range(start, end));
        let shown = match detail {
            Some(detail) => Some(detail),
            None if Some(start) == at => (self.detail_of)(start),
            None => None,
        };
        if let Some(shown) = shown.filter(|d| !d.is_empty()) {
            symbol.insert("detail".into(), json!(shown));
        }
        children_entry(&mut symbol, children);
        Value::Object(symbol)
    }

    // The named fields of a struct type, in the type's declaration
    fn fields(&self, ty: &Type) -> Vec<Value> {
        let Type::Composite(ty) = ty else { return Vec::new() };
        ty.fields.iter().filter_map(|f| f.ident.as_ref().map(|ident| self.named(ident, FIELD, f.span, None, None, Vec::new()))).collect()
    }

    fn imported(&self, decl: &encantis_compiler::ast::ImportDecl) -> Value {
        let items: Vec<Value> = decl
            .items
            .iter()
            .map(|item| {
                let (ident, kind): (Option<&str>, u32) = match &item.item {
                    ImportItemKind::Func(f) => (f.ident.as_deref(), FUNCTION),
                    ImportItemKind::TypeFunc(t) => (Some(&t.ident), STRUCT),
                    ImportItemKind::Global(g) => (Some(&g.ident), VARIABLE),
                };
                self.named(ident.unwrap_or(&item.name), kind, item.span, Some(item.item.span().start), None, Vec::new())
            })
            .collect();
        let name = format!("import \"{}\"", decl.module);
        let (from, to) = (decl.span.start as usize, decl.span.end as usize);
        let quote = self.text.index_of("\"", from);
        // text.indexOf('"', quote + 1) + 1: 0 where there is none
        let end = quote.map_or(0, |quote| self.text.index_of("\"", quote + 1).map_or(0, |close| close + 1));
        let selection = match quote {
            Some(quote) if end > quote && end <= to => self.range(quote, end),
            _ => self.range(from, from + "import".len()),
        };
        let mut symbol = Map::new();
        symbol.insert("name".into(), json!(name));
        symbol.insert("kind".into(), json!(MODULE));
        symbol.insert("range".into(), self.span(decl.span));
        symbol.insert("selectionRange".into(), selection);
        children_entry(&mut symbol, items);
        Value::Object(symbol)
    }

    // The functions declared in a body, each with its own (reference 3.4)
    fn nested(&self, node: &AnyNode) -> Vec<Value> {
        if let AnyNode::FuncDecl(_) = node {
            return self.symbols_of(node, None);
        }
        node.entries().iter().filter(|(key, _)| *key != "type" && *key != "signature").flat_map(|(_, child)| self.nested(child)).collect()
    }

    fn symbols_of(&self, decl: &AnyNode, exported: Option<(&str, Span)>) -> Vec<Value> {
        let outer = |own: Span| exported.map_or(own, |(_, span)| span);
        match decl {
            AnyNode::FuncDecl(decl) => {
                let Some(ident) = &decl.ident else { return Vec::new() };
                let symbol = self.named(ident, FUNCTION, outer(decl.span), Some(decl.span.start), None, self.nested(&AnyNode::from(&decl.body)));
                vec![label(symbol, exported, ident, decl.inline.then_some("inline"))]
            }
            AnyNode::TypeFuncDecl(decl) => {
                let symbol = self.named(&decl.ident, STRUCT, outer(decl.span), Some(decl.span.start), None, self.fields(&decl.body));
                vec![label(symbol, exported, &decl.ident, None)]
            }
            AnyNode::TypeDecl(decl) => {
                let kind = match &decl.ty {
                    Type::Composite(_) => STRUCT,
                    Type::Host(_) => INTERFACE,
                    _ => TYPE_PARAMETER,
                };
                vec![self.named(&decl.ident.name, kind, decl.span, Some(decl.ident.span.start), None, self.fields(&decl.ty))]
            }
            AnyNode::EnumDecl(decl) => {
                let variants = decl.variants.iter().map(|v| self.named(&v.name, ENUM_MEMBER, v.span, None, None, Vec::new())).collect();
                vec![self.named(&decl.ident, ENUM, decl.span, Some(decl.span.start), None, variants)]
            }
            AnyNode::DataDecl(decl) => vec![self.named(&decl.ident, CONSTANT, decl.span, None, None, Vec::new())],
            AnyNode::DefDecl(decl) => vec![self.named(&decl.ident, CONSTANT, decl.span, None, None, Vec::new())],
            AnyNode::GlobalDecl(decl) => {
                let span = outer(decl.span);
                pattern_names(&decl.pattern).iter().map(|name| label(self.named(name, VARIABLE, span, Some(decl.span.start), None, Vec::new()), exported, name, None)).collect()
            }
            AnyNode::MemoryDecl(decl) => {
                let pages: Vec<String> = [decl.min, decl.max].iter().flatten().map(|n| js_number(*n)).collect();
                let symbol = self.named("memory", OBJECT, outer(decl.span), Some(decl.span.start), Some(pages.join(" ")), Vec::new());
                vec![label(symbol, exported, "memory", None)]
            }
            AnyNode::ExportDecl(decl) => {
                let item = match &decl.item {
                    ExportItem::Func(f) => AnyNode::FuncDecl(f.clone()),
                    ExportItem::TypeFunc(t) => AnyNode::TypeFuncDecl(t.clone()),
                    ExportItem::Global(g) => AnyNode::GlobalDecl(g.clone()),
                    ExportItem::Memory(m) => AnyNode::MemoryDecl(m.clone()),
                };
                self.symbols_of(&item, Some((&decl.name, decl.span)))
            }
            AnyNode::ImportDecl(decl) => vec![self.imported(decl)],
            AnyNode::TestDecl(decl) => {
                let children: Vec<Value> = decl.children.iter().flat_map(|child| self.symbols_of(&AnyNode::from(child), None)).collect();
                let name = match &decl.name {
                    None => "test".to_string(),
                    Some(name) => format!("test {}", spell_string(name)),
                };
                let (from, to) = (decl.span.start as usize, decl.span.end as usize);
                let quote = if decl.name.is_none() { None } else { self.text.index_of("\"", from) };
                let close = quote.and_then(|quote| quoted_end(self.text, quote));
                let selection = match (quote, close) {
                    (Some(quote), Some(close)) if close > quote && close <= to => self.range(quote, close),
                    _ => self.range(from, from + "test".len()),
                };
                let mut symbol = Map::new();
                symbol.insert("name".into(), json!(name));
                symbol.insert("kind".into(), json!(NAMESPACE));
                symbol.insert("range".into(), self.span(decl.span));
                symbol.insert("selectionRange".into(), selection);
                children_entry(&mut symbol, children);
                vec![Value::Object(symbol)]
            }
            // A statement of a test: the functions declared in its blocks
            other => self.nested(other),
        }
    }
}

pub fn outline(module: &Module, text: &Text, position_at: &dyn Fn(usize) -> Position, detail_of: &dyn Fn(usize) -> Option<String>) -> Vec<Value> {
    let outline = Outline { text, position_at, detail_of };
    module.decls.iter().flat_map(|decl| outline.symbols_of(&AnyNode::from(decl), None)).collect()
}

// An exported symbol says so in its detail, with the name it is exported by
// where that is not its own.
fn label(symbol: Value, exported: Option<(&str, Span)>, own: &str, more: Option<&str>) -> Value {
    let Value::Object(mut symbol) = symbol else { return symbol };
    let export = exported.map(|(name, _)| if name == own { "export".to_string() } else { format!("export \"{name}\"") });
    let detail = symbol.get("detail").and_then(Value::as_str).map(str::to_string);
    let parts: Vec<String> = [export, more.map(str::to_string), detail].into_iter().flatten().filter(|p| !p.is_empty()).collect();
    if !parts.is_empty() {
        symbol.insert("detail".into(), json!(parts.join(" ")));
    }
    Value::Object(symbol)
}

// The names a global's pattern binds: (a, b), (x:, y: b)
fn pattern_names(pattern: &Pattern) -> Vec<String> {
    match pattern {
        Pattern::Ident(p) => vec![p.name.to_string()],
        Pattern::Tuple(p) => p
            .elements
            .iter()
            .flat_map(|e| match e.kind() {
                PatternElementKind::Positional { pattern } => pattern_names(pattern),
                PatternElementKind::Named { field, binding, .. } => vec![binding.as_ref().unwrap_or(field).to_string()],
            })
            .collect(),
    }
}

// Where the string that starts at the quote at `quote` ends, after its
// closing quote: an escaped quote (\") is part of it. -1 where it is not
// closed on its line.
fn quoted_end(text: &Text, quote: usize) -> Option<usize> {
    let mut i = quote + 1;
    while i < text.len() && text.at(i) != b'\n' as u16 {
        if text.at(i) == b'\\' as u16 {
            i += 1;
        } else if text.at(i) == b'"' as u16 {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

// The text that the characters between a string's quotes stand for, as the
// parser reads them: \xHH a byte, \u{H..} a codepoint, \n, \t and \r, and
// any other character after a backslash itself
fn quoted_text(written: &str) -> String {
    let chars: Vec<char> = written.chars().collect();
    let mut bytes: Vec<u8> = Vec::new();
    let add = |bytes: &mut Vec<u8>, s: &str| bytes.extend_from_slice(s.as_bytes());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '\\' {
            let mut plain = String::new();
            while i < chars.len() && chars[i] != '\\' {
                plain.push(chars[i]);
                i += 1;
            }
            add(&mut bytes, &plain);
            continue;
        }
        // A backslash the text ends with stands for nothing
        let Some(&next) = chars.get(i + 1) else { break };
        let hex = |c: Option<&char>| c.is_some_and(|c| c.is_ascii_hexdigit());
        if next == 'x' && hex(chars.get(i + 2)) && hex(chars.get(i + 3)) {
            let digits: String = chars[i + 2..i + 4].iter().collect();
            bytes.push(u8::from_str_radix(&digits, 16).unwrap_or(0));
            i += 4;
            continue;
        }
        if next == 'u' && chars.get(i + 2) == Some(&'{') {
            let mut end = i + 3;
            while hex(chars.get(end)) {
                end += 1;
            }
            if end > i + 3 && chars.get(end) == Some(&'}') {
                let digits: String = chars[i + 3..end].iter().collect();
                let escaped: String = chars[i + 1..=end].iter().collect();
                let cp = u32::from_str_radix(&digits, 16).ok().and_then(char::from_u32);
                match cp {
                    Some(c) => add(&mut bytes, &c.to_string()),
                    None => add(&mut bytes, &escaped),
                }
                i = end + 1;
                continue;
            }
        }
        match next {
            'n' => bytes.push(b'\n'),
            't' => bytes.push(b'\t'),
            'r' => bytes.push(b'\r'),
            other => add(&mut bytes, &other.to_string()),
        }
        i += 2;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

// What a declaration left out of the analysis declares (it does not parse
// yet, see recoverParse), read from the words it starts with, so that the
// outline keeps it while it is written. A test is named as one that parses
// is, its name written as a string is.
// /^(export\s+(?:"[^"\n]*"\s+)?)?(?:inline\s+)?(func|type|enum|data|def|global|test|import|memory)\b\s*(?:"((?:[^"\\\n]|\\.)*)"|([A-Za-z_][A-Za-z0-9_-]*))?/
struct Head {
    // The length of all that matched
    length: usize,
    exported: bool,
    keyword: &'static str,
    quoted: Option<Vec<u16>>,
    ident: Option<Vec<u16>>,
}

const HEAD_KIND: &[(&str, u32)] = &[
    ("func", FUNCTION),
    ("type", STRUCT),
    ("enum", ENUM),
    ("data", CONSTANT),
    ("def", CONSTANT),
    ("global", VARIABLE),
    ("test", NAMESPACE),
    ("import", MODULE),
    ("memory", OBJECT),
];

fn head(text: &[u16]) -> Option<Head> {
    let at = |i: usize| text.get(i).copied().unwrap_or(0);
    let word = |i: usize, w: &str| {
        let w = units(w);
        text.len() >= i + w.len() && text[i..i + w.len()] == w[..]
    };
    let spaces = |mut i: usize| {
        while i < text.len() && is_space(text[i]) {
            i += 1;
        }
        i
    };
    let mut i = 0;
    let mut exported = false;
    if word(0, "export") && spaces(6) > 6 {
        exported = true;
        i = spaces(6);
        if at(i) == b'"' as u16 {
            let mut close = i + 1;
            while close < text.len() && text[close] != b'"' as u16 && text[close] != b'\n' as u16 {
                close += 1;
            }
            if at(close) == b'"' as u16 && spaces(close + 1) > close + 1 {
                i = spaces(close + 1);
            }
        }
    }
    let keyword_at = |i: usize| {
        let i = if word(i, "inline") && spaces(i + 6) > i + 6 { spaces(i + 6) } else { i };
        HEAD_KIND.iter().map(|(keyword, _)| *keyword).find(|keyword| word(i, keyword)).map(|keyword| (i, keyword))
    };
    // Where the string after `export` is not followed by a declaration, it
    // is no part of the export: nothing else can follow `export` either.
    let (at_keyword, keyword) = keyword_at(i)?;
    i = at_keyword + keyword.len();
    // \b: the keyword ends there
    if is_word(at(i)) && at(i) != b'-' as u16 {
        return None;
    }
    i = spaces(i);
    let mut quoted = None;
    let mut ident = None;
    if at(i) == b'"' as u16 {
        let mut close = i + 1;
        loop {
            let c = at(close);
            if close >= text.len() || c == b'"' as u16 || c == b'\n' as u16 {
                break;
            }
            if c == b'\\' as u16 {
                // \\. : any character but a line terminator
                let next = at(close + 1);
                if close + 1 >= text.len() || matches!(next, 10 | 13 | 0x2028 | 0x2029) {
                    break;
                }
                close += 2;
            } else {
                close += 1;
            }
        }
        if close < text.len() && at(close) == b'"' as u16 {
            quoted = Some(text[i + 1..close].to_vec());
            i = close + 1;
        }
    } else if is_name_start(at(i)) {
        let start = i;
        while i < text.len() && is_word(text[i]) {
            i += 1;
        }
        ident = Some(text[start..i].to_vec());
    }
    Some(Head { length: i, exported, keyword, quoted, ident })
}

pub fn left_out_symbols(text: &Text, spans: &[Span], position_at: &dyn Fn(usize) -> Position) -> Vec<Value> {
    let mut symbols = Vec::new();
    for span in spans {
        let (from, to) = (span.start as usize, (span.end as usize).min(text.len()));
        // Each declaration starts a line, at its first column (see recoverParse)
        let mut heads: Vec<(usize, Head)> = Vec::new();
        let mut line = from;
        while line < to {
            if let Some(m) = head(text.units(line, to)) {
                heads.push((line, m));
            }
            // text.indexOf('\n', line) + 1 || span.end
            line = text.index_of("\n", line).map_or(span.end as usize, |at| at + 1);
        }
        for (i, (start, m)) in heads.iter().enumerate() {
            let start = *start;
            let end = heads.get(i + 1).map_or(span.end as usize, |(at, _)| *at);
            let name = match m.keyword {
                "test" => match &m.quoted {
                    Some(quoted) => format!("test {}", spell_string(&quoted_text(&string(quoted)))),
                    None => "test".to_string(),
                },
                "import" => format!("import \"{}\"", m.quoted.as_ref().map(|q| string(q)).unwrap_or_default()),
                "memory" => "memory".to_string(),
                _ => match &m.ident {
                    Some(ident) => string(ident),
                    None => continue,
                },
            };
            let (at, length) = match &m.ident {
                Some(ident) => (start + m.length - ident.len(), ident.len()),
                None => (start, trim_end(text.units(start, start + m.length)).len()),
            };
            let last = trim_end(text.units(start, end)).len() + start;
            let mut symbol = Map::new();
            symbol.insert("name".into(), json!(name));
            symbol.insert("kind".into(), json!(HEAD_KIND.iter().find(|(keyword, _)| *keyword == m.keyword).map(|(_, kind)| *kind)));
            if m.exported {
                symbol.insert("detail".into(), json!("export"));
            }
            symbol.insert("range".into(), range_json(position_at(start), position_at(last.max(at + length))));
            symbol.insert("selectionRange".into(), range_json(position_at(at), position_at(at + length)));
            symbols.push(Value::Object(symbol));
        }
    }
    symbols
}
