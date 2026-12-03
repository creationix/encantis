// =============================================================================
// Encantis Language Server
// Provides diagnostics, hover, definition and references for .ents files.
// Shared by every transport: `Server::handle` takes a JSON-RPC message and
// gives the messages to send. What is not the server's own (the files it is
// not given, the time) is its `Host` (rpc.rs).
// =============================================================================

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use encantis_compiler::ast::{Declaration, ExportItem, ImportDecl, ImportItem, ImportItemKind, Module, Pattern, PatternElementKind, SetStmt, Span, Str, Visitor, P};
use encantis_compiler::checker::{self, field_named_at, generic_declaring, named_part_at, ProgramCheckResult, Symbol, TypecheckOptions, BUILTIN_NAMES};
use encantis_compiler::codegen::checker_modules;
use encantis_compiler::formatter::{format_encantis, format_line};
use encantis_compiler::instances;
use encantis_compiler::loader::{get_source_imports, is_source_import, load_module, resolve_module_path, LoadOptions};
use encantis_compiler::meta::{build_meta, MetaError, MetaHint, MetaKind, MetaOptions, MetaOutput, MetaSymbol};
use encantis_compiler::parser::{parse, ParseOptions, ParseResult};
use encantis_compiler::queries::{self, clashing_variant_at, left_out_name_at, payload_field_named};
use encantis_compiler::types::type_to_string;
use indexmap::{IndexMap, IndexSet};
use serde_json::{json, Map, Value};

use crate::analysis::{Analysis, Checked, RecoveredParts};
use crate::complete::{complete, line_col, signature_help};
use crate::hints::inlay_hints;
use crate::outline::{left_out_symbols, outline, symbol_kind};
use crate::recover::{names_in, recover_parse, untrusted};
use crate::rename::{apply_rename, plan_rename, refused_name, Edit, Planned, RenamePlan, Renamed};
use crate::rpc::{files_answer, text_answer, Answer, FoundFiles, Host, NoHost, Reply, Slot, Task};
use crate::scan::{literal_at, name_after, pieces, PieceKind, Word};
use crate::text::{is_alpha, is_digit, is_name_start, is_space, is_word, range_json, string, units, Position, Text, TextDocument};
use crate::uri::{join, path_for, path_of, same_file_system, uri_for, uri_of};
use crate::words::{builtin_doc, builtin_signature, type_doc};

// Convert symbol kind to display prefix
fn kind_to_prefix(kind: MetaKind) -> &'static str {
    match kind {
        MetaKind::Param => "input",
        MetaKind::Return => "output",
        MetaKind::Local => "let",
        MetaKind::Global => "global",
        MetaKind::Data => "data",
        MetaKind::Def => "def",
        MetaKind::Func => "func",
        MetaKind::Type => "type",
        MetaKind::Typeparam | MetaKind::Comptime => "comptime",
        MetaKind::Variant => "variant",
        _ => "",
    }
}

// Where each name a set statement assigns is written
fn set_targets(module: &Module) -> HashSet<usize> {
    struct Sets(HashSet<usize>);
    impl Sets {
        fn add(&mut self, pattern: &Pattern) {
            match pattern {
                Pattern::Ident(p) => {
                    self.0.insert(p.span.start as usize);
                }
                Pattern::Tuple(p) => {
                    for element in &p.elements {
                        match element.kind() {
                            PatternElementKind::Named { .. } => {
                                self.0.insert(named_part_at(element) as usize);
                            }
                            PatternElementKind::Positional { pattern } => self.add(pattern),
                        }
                    }
                }
            }
        }
    }
    impl Visitor for Sets {
        fn visit_set_stmt(&mut self, node: &P<SetStmt>) -> bool {
            self.add(&node.pattern);
            true
        }
    }
    let mut found = Sets(HashSet::new());
    encantis_compiler::ast::walk_module(module, &mut found);
    found.0
}

// The offset of a position of a text
fn offset_at(text: &Text, line: usize, character: usize) -> usize {
    let mut offset = 0;
    for _ in 0..line {
        match text.index_of("\n", offset) {
            None => return text.len(),
            Some(next) => offset = next + 1,
        }
    }
    offset + character
}

// Format symbol display using proper Encantis syntax
// A parameter or local that is a refused value has no type to show: what it
// is and its name (MetaSymbol.refused)
fn refused_display(symbol: &MetaSymbol) -> String {
    let kind = match symbol.kind {
        MetaKind::Param => "input",
        MetaKind::Return => "output",
        MetaKind::Def => "def",
        MetaKind::Global => "global",
        MetaKind::Data => "data",
        _ => "let",
    };
    format!("{kind} {}", symbol.name)
}

fn format_symbol_display(symbol: &MetaSymbol, value: Option<&str>, type_str: &str) -> String {
    let name = &symbol.name;
    match symbol.kind {
        MetaKind::Global => format!("global {name}: {type_str}"),
        MetaKind::Local => format!("let {name}: {type_str}"),
        MetaKind::Param => format!("input {name}: {type_str}"),
        MetaKind::Return => format!("output {name}: {type_str}"),
        MetaKind::Func => {
            // Format as "func name(params) -> returns" instead of "func name: type"
            // typeStr is like "(y:f64,x:f64)->f64" or "(x:f64)->()" for void return
            let prefix = if symbol.inline { "inline func" } else { "func" };
            match type_str.find("->") {
                Some(arrow) => {
                    let params = &type_str[..arrow];
                    let returns = &type_str[arrow + 2..];
                    // Show "-> returns" only if not void "()"
                    let return_part = if returns == "()" { String::new() } else { format!(" -> {returns}") };
                    format!("{prefix} {name}{params}{return_part}")
                }
                // Fallback if no arrow (shouldn't happen for functions)
                None => format!("{prefix} {name}: {type_str}"),
            }
        }
        MetaKind::Type => format!("type {name} = {type_str}"),
        MetaKind::Unique => format!("type {name}@ = {type_str}"),
        MetaKind::Data => match value.filter(|v| !v.is_empty()) {
            Some(value) => format!("data {name}: {type_str} = {value}"),
            None => format!("data {name}: {type_str}"),
        },
        MetaKind::Def => match value.filter(|v| !v.is_empty()) {
            Some(value) => format!("def {name}: {type_str} = {value}"),
            None => format!("def {name}: {type_str}"),
        },
        // A generic's comptime parameters, as they are declared
        MetaKind::Typeparam | MetaKind::Comptime => format!("comptime {name}: {type_str}"),
        // A variant, with its tag
        MetaKind::Variant => match value {
            Some(value) => format!("variant {name}: {type_str} = {value}"),
            None => format!("variant {name}: {type_str}"),
        },
    }
}

// A type as hover shows it, formatted, but for the name a function of another
// module given for a comptime parameter starts with, which names its file as
// it is (g (x/lib.ents)(x: u32) -> u32): formatted, it would read as a call
fn format_shown(text: &str) -> String {
    // /^([^\s()]+ \([^()]*\.ents\))(\(.*)$/s
    let named = (|| {
        let head = text.find(|c: char| c == '(' || c == ')' || is_space_char(c))?;
        if head == 0 || !text[head..].starts_with(" (") {
            return None;
        }
        let inner = head + 2;
        let close = inner + text[inner..].find(['(', ')'])?;
        if !text[close..].starts_with(')') || !text[inner..close].ends_with(".ents") || !text[close + 1..].starts_with('(') {
            return None;
        }
        Some(close + 1)
    })();
    match named {
        Some(cut) => format!("{}{}", &text[..cut], format_line(&text[cut..])),
        None => format_line(text),
    }
}

fn is_space_char(c: char) -> bool {
    let mut buf = [0u16; 2];
    let u = c.encode_utf16(&mut buf);
    u.len() == 1 && is_space(u[0])
}

// What a hint says beyond its type, below it: for x.f(a) the call it is, the
// function a call calls (an instance of a generic), and what the name is in
// each instance (each application, for a generic type).
// The labels and types it names hold test names, which may hold backticks:
// each is a code span of its own (codeSpan).
fn hint_details(hint: &MetaHint, meta: &MetaOutput) -> String {
    let mut parts: Vec<String> = Vec::new();
    let call = hint.as_.as_ref().map(|as_| format!("the call {}", code_span(as_)));
    match (&hint.calls, call) {
        (Some(calls), Some(call)) => parts.push(format!("{call}, which calls {}", code_span(calls))),
        (Some(calls), None) => parts.push(format!("calls {}", code_span(calls))),
        (None, Some(call)) => parts.push(call),
        (None, None) => {}
    }
    let mut listed: Vec<String> = hint
        .instances
        .iter()
        .flatten()
        .map(|i| {
            let ty = format_shown(meta.types.get(i.ty).map_or("unknown", |t| t.ty.as_str()));
            format!("- in {}: {}", i.in_.iter().map(|n| code_span(n)).collect::<Vec<_>>().join(", "), code_span(&ty))
        })
        .collect();
    if let Some(more) = hint.more {
        listed.push(format!("- and {more} more instance{}", if more == 1 { "" } else { "s" }));
    }
    if !listed.is_empty() {
        parts.push(listed.join("\n"));
    }
    parts.iter().map(|p| format!("\n\n{p}")).collect()
}

// What hover says of a nested function, where it is declared, called or
// given, and of a variable one captures, as `encantis hover` does (reference
// 3.4): nested in `by_distance`; captures center, compared (writes compared)
fn nested_details(analysis: &Analysis, offset: usize) -> String {
    let found = queries::hover(&analysis.text.str, &analysis.module, analysis.check(), offset as u64);
    let mut parts: Vec<String> = Vec::new();
    let mut listed: Vec<String> = Vec::new();
    if let Some(found) = &found {
        if let Some(nested_in) = &found.nested_in {
            parts.push(format!("nested in {}", code_span(nested_in)));
        }
        if let Some(captures) = &found.captures {
            parts.push(format!("captures {captures}"));
        }
        if let Some(captured_from) = &found.captured_from {
            parts.push(format!("captured from {}", code_span(captured_from)));
        }
        // One in a generic's body: its signature, as code, and what it captures
        // in each instance
        for i in found.captures_in.iter().flatten() {
            let signature = match i.signature.as_ref().filter(|s| !s.is_empty()) {
                Some(signature) => format!("{}, ", code_span(signature)),
                None => String::new(),
            };
            listed.push(format!("- in {}: {signature}captures {}", i.in_.iter().map(|n| code_span(n)).collect::<Vec<_>>().join(", "), i.ty));
        }
    }
    format!("{}{}", if parts.is_empty() { String::new() } else { format!("\n\n{}", parts.join("; ")) }, if listed.is_empty() { String::new() } else { format!("\n\n{}", listed.join("\n")) })
}

// Markdown code of `text`, which may hold backticks (a test's name is any
// string): delimited by a run of backticks longer than any in it, and set
// apart by a space where it starts or ends with one (CommonMark)
fn code_span(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat(longest + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') { " " } else { "" };
    format!("{fence}{pad}{text}{pad}{fence}")
}

// The source import an offset of a module's text is in, and the item of it
fn import_item_at(module: &Module, offset: usize) -> Option<(P<ImportDecl>, P<ImportItem>)> {
    for decl in get_source_imports(module, true) {
        if let Some(item) = decl.items.iter().find(|i| offset as u64 >= i.span.start && (offset as u64) < i.span.end) {
            return Some((decl.clone(), item.clone()));
        }
    }
    None
}

// Where a module's export of a name declares its name: the offset and the
// name, or the export's start for one with no name of its own (a memory).
fn exported_at(module: &Module, text: &Text, name: &str) -> Option<(usize, usize)> {
    let decl = module.decls.iter().find_map(|d| match d {
        Declaration::Export(e) if &*e.name == name => Some(e),
        _ => None,
    })?;
    let ident: Option<&str> = match &decl.item {
        ExportItem::Func(f) => f.ident.as_deref(),
        ExportItem::TypeFunc(t) => Some(&t.ident),
        ExportItem::Global(g) => match &g.pattern {
            Pattern::Ident(p) => Some(&p.name),
            _ => None,
        },
        _ => None,
    };
    let ident = ident.filter(|i| !i.is_empty());
    let offset = ident.and_then(|ident| name_after(text, ident, decl.item.span().start as usize));
    Some(match (offset, ident) {
        (Some(offset), Some(ident)) => (offset, units(ident).len()),
        _ => (decl.span.start as usize, "export".len()),
    })
}

// -----------------------------------------------------------------------------
// Semantic Tokens
// -----------------------------------------------------------------------------

// Standard LSP token types
const TOKEN_TYPES: &[&str] = &[
    "type",      // 0 - type names
    "function",  // 1 - function names
    "parameter", // 2 - input parameters
    "variable",  // 3 - locals, returns/outputs
    "property",  // 4 - struct field access
    "string",    // 5 - string literals
    "number",    // 6 - numeric literals
    "macro",     // 7 - def constants (compile-time)
];

// Standard LSP token modifiers (bit flags)
const TOKEN_MODIFIERS: &[&str] = &[
    "declaration",    // 1 << 0 = 1 - symbol declaration/definition
    "readonly",       // 1 << 1 = 2 - for def constants
    "static",         // 1 << 2 = 4 - for globals
    "defaultLibrary", // 1 << 3 = 8 - (unused, standard LSP modifier)
    "input",          // 1 << 4 = 16 - for input parameters
    "output",         // 1 << 5 = 32 - for output/return parameters
];

// Map symbol kinds to token type index
fn symbol_kind_to_token_type(kind: MetaKind) -> u32 {
    match kind {
        MetaKind::Type | MetaKind::Unique | MetaKind::Typeparam => 0, // type
        MetaKind::Func | MetaKind::Comptime => 1,                     // function (a comptime function parameter stands for one)
        MetaKind::Param => 2,                                         // parameter (input)
        MetaKind::Return => 3,                                        // variable (output - distinguishes from input params)
        MetaKind::Local => 3,                                         // variable
        MetaKind::Global => 3,                                        // variable (with static modifier)
        MetaKind::Data => 7,                                          // macro (data section allocation)
        MetaKind::Def | MetaKind::Variant => 7,                       // macro (compile-time constant; a variant is a constant of its enum)
    }
}

// Get modifiers for a symbol
fn symbol_kind_to_modifiers(kind: MetaKind, is_def: bool, is_input: bool) -> u32 {
    let mut modifiers = 0;
    if is_def {
        modifiers |= 1; // declaration
    }
    if kind == MetaKind::Def || kind == MetaKind::Data {
        modifiers |= 2; // readonly
    }
    if kind == MetaKind::Global {
        modifiers |= 4; // static
    }
    if is_input {
        modifiers |= 16; // input
    }
    if kind == MetaKind::Return {
        modifiers |= 32; // output
    }
    modifiers
}

// -----------------------------------------------------------------------------
// Connection Setup
// -----------------------------------------------------------------------------

// The source files a text that does not parse imports, as far as an import
// of one can be read in it: a module's path in double quotes after `import`,
// with nothing but space and comments between. An import in a comment is
// none. (Part of a module that recovery left out, where nothing else says
// what it imports.)
fn imported_in(text: &[u16]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    // The code before the next piece, its comments left out
    let mut code: Vec<u16> = Vec::new();
    let mut at = 0;
    pieces(text, text.len(), |piece| {
        code.extend_from_slice(&text[at.min(piece.start)..piece.start]);
        at = piece.end;
        if piece.kind == PieceKind::Comment {
            return;
        }
        if piece.kind == PieceKind::Quoted && !piece.open && text[piece.start] == b'"' as u16 {
            // /(?<![A-Za-z0-9_])import\s*$/
            let written = crate::text::trim_end(&code);
            let import = units("import");
            if written.ends_with(&import) && !written[..written.len() - import.len()].last().is_some_and(|c| is_word(*c)) {
                let spec = string(&text[piece.start + 1..piece.end - 1]);
                if is_source_import(&spec) {
                    found.push(spec);
                }
            }
        }
        code.clear();
    });
    found
}

// An error message with the places it says (`first declared at 1:15`, `at
// lib.ents:2:3`) left out: a rename moves them, and the error is the same.
fn without_places(message: &str) -> String {
    // /\b\d+:\d+\b/g
    let u = units(message);
    let word = is_word;
    let mut out: Vec<u16> = Vec::new();
    let mut i = 0;
    while i < u.len() {
        if is_digit(u[i]) && (i == 0 || !word(u[i - 1])) {
            let mut colon = i;
            while colon < u.len() && is_digit(u[colon]) {
                colon += 1;
            }
            let mut end = colon + 1;
            while end < u.len() && is_digit(u[end]) {
                end += 1;
            }
            if u.get(colon) == Some(&(b':' as u16)) && end > colon + 1 && !u.get(end).is_some_and(|c| word(*c)) {
                out.extend(units("L:C"));
                i = end;
                continue;
            }
        }
        out.push(u[i]);
        i += 1;
    }
    string(&out)
}

// A message with each whole `name` in it written as `other`:
// message.replace(/(?<!\w)name(?!\w)/g, other)
fn renamed_in(message: &str, name: &str, other: &str) -> String {
    let (u, name) = (units(message), units(name));
    if name.is_empty() {
        return message.to_string();
    }
    let mut out: Vec<u16> = Vec::new();
    let mut i = 0;
    while i < u.len() {
        let end = i + name.len();
        if end <= u.len() && u[i..end] == name[..] && (i == 0 || !is_word(u[i - 1])) && !u.get(end).is_some_and(|c| is_word(*c)) {
            out.extend(other.encode_utf16());
            i = end;
        } else {
            out.push(u[i]);
            i += 1;
        }
    }
    string(&out)
}

// A place in a text that edits made, in the text they were made to: one in
// what an edit wrote is in what it replaced, or, for a shorthand written out
// (`x: z`, `w: x`), where the shorthand starts (`from`). The edits are in
// order.
fn offset_before_edits(edits: &[Edit], offset: usize) -> usize {
    let mut shift: i64 = 0;
    for edit in edits {
        let written = units(&edit.new_text).len() as i64;
        let start = edit.start as i64 + shift;
        if (offset as i64) < start {
            break;
        }
        if (offset as i64) < start + written {
            return edit.from.unwrap_or(edit.start + ((offset as i64 - start) as usize).min(edit.end - edit.start));
        }
        shift += written - (edit.end - edit.start) as i64;
    }
    (offset as i64 - shift).max(0) as usize
}

fn offset_to_position(text: &Text, offset: usize) -> Position {
    let mut line = 0;
    let mut after_newline = 0;
    for (i, c) in text.u.iter().enumerate().take(offset) {
        if *c == b'\n' as u16 {
            line += 1;
            after_newline = i + 1;
        }
    }
    Position { line, character: offset - after_newline }
}

fn offset_to_range(text: &Text, start: usize, end: usize) -> Value {
    range_json(offset_to_position(text, start), offset_to_position(text, end))
}

fn range_at(text: &Text, offset: usize, length: usize) -> Value {
    offset_to_range(text, offset, offset + length)
}

fn is_word_char(c: u16) -> bool {
    is_word(c)
}

fn get_word_at_offset(text: &Text, offset: usize) -> Option<Word> {
    // A literal (a string, one in single quotes, a piece of a template's
    // text) is one word, on as many lines as it goes on for.
    if let Some(literal) = literal_at(&text.u, offset) {
        return Some(literal);
    }

    // Handle brackets as single-character "words" for hover hints
    let ch = text.at(offset);
    if offset < text.len() && (ch == b'[' as u16 || ch == b']' as u16) {
        return Some(Word { word: vec![ch], start: offset, end: offset + 1 });
    }
    // Handle .* dereference - treat * as hoverable when preceded by dot
    if ch == b'*' as u16 && offset > 0 && text.at(offset - 1) == b'.' as u16 {
        return Some(Word { word: vec![ch], start: offset, end: offset + 1 });
    }

    let mut start = offset.min(text.len());
    let mut end = start;
    while start > 0 && is_word_char(text.at(start - 1)) {
        start -= 1;
    }
    while end < text.len() && is_word_char(text.at(end)) {
        end += 1;
    }
    // A name starts with a letter: a minus before it negates it (-k).
    while text.at(start) == b'-' as u16 && is_name_start(text.at(start + 1)) && start + 1 < text.len() {
        start += 1;
    }
    // Past the minus of a negated name the word is empty, and starts at the
    // name (`text.slice(start, end)` of a start past its end): what is asked
    // there is asked of the name.
    if start == end {
        return None;
    }
    let word = if start < end { text.units(start, end).to_vec() } else { Vec::new() };
    Some(Word { word, start, end })
}

/// A request the server refuses: a JSON-RPC error
struct Refusal {
    code: i64,
    message: String,
}

// LSPErrorCodes.RequestFailed
fn refuse(message: impl Into<String>) -> Refusal {
    Refusal { code: -32803, message: message.into() }
}

type Doc = Rc<RefCell<TextDocument>>;

/// A document's program, as it was loaded and checked (`programOf`)
struct Program {
    module: Rc<Module>,
    program: Rc<ProgramCheckResult>,
    entry: Str,
    sources: Rc<IndexMap<String, Rc<str>>>,
}

#[derive(Default)]
struct State {
    documents: IndexMap<String, Doc>,
    // The last analysis of each document
    analysis_cache: HashMap<String, Rc<Analysis>>,
    // The last analysis of each document's text where all of it parsed: what
    // completion knows of the declarations of a function being written, which
    // the analysis of the text as it is leaves out (see recoverParse)
    last_parsed: HashMap<String, Rc<Analysis>>,
    // The workspace's folders, as the client names them when it starts
    folders: Vec<String>,
    // Whether the client takes an edit of a document at a version of it, which
    // it does not apply to another (see onRenameRequest)
    versioned_edits: bool,
    // The files each open document's program was read from, by the document's
    // URI: what the document's check says depends on them too.
    program_files: HashMap<String, IndexSet<String>>,
    // Go to Symbol in Workspace: the declarations of the workspace's .ents
    // files (as the editor finds them) and of the open documents, with what
    // each is declared in. A file's are kept while its text is the same.
    declared_in: HashMap<String, (Text, Rc<Vec<Value>>)>,
    // The files found last, kept for a few seconds: the editor asks again as
    // each letter of a query is written.
    listed: Option<(f64, Vec<String>)>,
    shutdown: bool,
    exit: Option<i32>,
}

struct Inner {
    host: Box<dyn Host>,
    state: RefCell<State>,
    // The messages to send
    out: RefCell<Vec<Value>>,
    // The requests the client has not answered yet, by id
    waiting: RefCell<HashMap<u64, Slot>>,
    next_request: Cell<u64>,
    // What a handler started and does not wait for (a document's check)
    spawned: RefCell<Vec<Task>>,
}

/// The language server, on no transport: `handle` is given each message of
/// the client and gives the messages to send it.
pub struct Server {
    inner: Rc<Inner>,
    tasks: Vec<Task>,
}

impl Default for Server {
    fn default() -> Server {
        Server::new(Box::new(NoHost))
    }
}

impl Server {
    pub fn new(host: Box<dyn Host>) -> Server {
        let inner = Inner { host, state: RefCell::new(State::default()), out: RefCell::new(Vec::new()), waiting: RefCell::new(HashMap::new()), next_request: Cell::new(0), spawned: RefCell::new(Vec::new()) };
        Server { inner: Rc::new(inner), tasks: Vec::new() }
    }

    /// Takes a message of the client (a request, a notification, or its
    /// answer to a request of the server's) and gives the messages to send
    /// it, in order: answers, notifications and requests of the server's
    /// own (`encantis/readFile`, `encantis/findFiles`, where the host asks
    /// the client). A request whose handler waits for the client is answered
    /// by a later call, the one given what it waits for.
    pub fn handle(&mut self, message: Value) -> Vec<Value> {
        if message.get("method").is_some_and(Value::is_string) {
            self.tasks.push(Box::pin(self.inner.clone().dispatch(message)));
        } else if let Some(id) = message.get("id").and_then(Value::as_u64) {
            if let Some(slot) = self.inner.waiting.borrow_mut().remove(&id) {
                *slot.borrow_mut() = Some(match message.get("error") {
                    Some(error) if !error.is_null() => Err(error.clone()),
                    _ => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
                });
            }
        }
        self.pump();
        std::mem::take(&mut *self.inner.out.borrow_mut())
    }

    /// As `handle`, for a message as text; what is no JSON is not answered.
    pub fn handle_text(&mut self, message: &str) -> Vec<String> {
        match serde_json::from_str::<Value>(message) {
            Ok(message) => self.handle(message).iter().map(Value::to_string).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Once the client has sent `exit`: the code to end with, 0 after a
    /// `shutdown` request and 1 without one.
    pub fn exited(&self) -> Option<i32> {
        self.inner.state.borrow().exit
    }

    /// Whether the client has asked to shut down: what to end with where
    /// its messages end without an `exit` (0 if so, else 1).
    pub fn shutdown_received(&self) -> bool {
        self.inner.state.borrow().shutdown
    }

    // Polls what is started until each task is done or waits for the client
    fn pump(&mut self) {
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            self.tasks.append(&mut self.inner.spawned.borrow_mut());
            let mut progressed = false;
            let mut i = 0;
            while i < self.tasks.len() {
                match self.tasks[i].as_mut().poll(&mut cx) {
                    Poll::Ready(()) => {
                        drop(self.tasks.remove(i));
                        progressed = true;
                    }
                    Poll::Pending => i += 1,
                }
                let mut spawned = self.inner.spawned.borrow_mut();
                if !spawned.is_empty() {
                    progressed = true;
                    self.tasks.append(&mut spawned);
                }
            }
            if !progressed {
                break;
            }
        }
    }
}

fn param_uri(params: &Value) -> &str {
    params.get("textDocument").and_then(|d| d.get("uri")).and_then(Value::as_str).unwrap_or("")
}

fn position_key(position: Position) -> String {
    format!("{}:{}", position.line, position.character)
}

impl Inner {
    fn send(&self, message: Value) {
        self.out.borrow_mut().push(message);
    }

    fn spawn(self: &Rc<Self>, task: impl std::future::Future<Output = ()> + 'static) {
        self.spawned.borrow_mut().push(Box::pin(task));
    }

    // connection.sendRequest
    fn ask(&self, method: &str, params: Option<Value>) -> Reply {
        let id = self.next_request.get();
        self.next_request.set(id + 1);
        let mut request = Map::new();
        request.insert("jsonrpc".into(), json!("2.0"));
        request.insert("id".into(), json!(id));
        request.insert("method".into(), json!(method));
        if let Some(params) = params {
            request.insert("params".into(), params);
        }
        self.send(Value::Object(request));
        let slot: Slot = Rc::new(RefCell::new(None));
        self.waiting.borrow_mut().insert(id, slot.clone());
        Reply(slot)
    }

    async fn dispatch(self: Rc<Self>, message: Value) {
        let method = message.get("method").and_then(Value::as_str).unwrap_or("").to_string();
        let params = message.get("params").cloned();
        match message.get("id").filter(|id| !id.is_null()).cloned() {
            Some(id) => {
                let mut answer = Map::new();
                answer.insert("jsonrpc".into(), json!("2.0"));
                answer.insert("id".into(), id);
                match self.request(&method, params).await {
                    Ok(result) => answer.insert("result".into(), result),
                    Err(refusal) => answer.insert("error".into(), json!({ "code": refusal.code, "message": refusal.message })),
                };
                self.send(Value::Object(answer));
            }
            None => {
                if let Err(message) = self.notification(&method, params.unwrap_or(Value::Null)) {
                    self.send(json!({ "jsonrpc": "2.0", "method": "window/logMessage", "params": { "type": 1, "message": format!("Notification handler '{method}' failed with message: {message}") } }));
                }
            }
        }
    }

    async fn request(self: &Rc<Self>, method: &str, params: Option<Value>) -> Result<Value, Refusal> {
        const TAKING_PARAMS: &[&str] = &[
            "initialize",
            "textDocument/hover",
            "textDocument/definition",
            "textDocument/references",
            "textDocument/documentHighlight",
            "textDocument/documentSymbol",
            "workspace/symbol",
            "textDocument/completion",
            "textDocument/signatureHelp",
            "textDocument/prepareRename",
            "textDocument/rename",
            "textDocument/documentLink",
            "textDocument/formatting",
            "textDocument/semanticTokens/full",
            "textDocument/inlayHint",
            "textDocument/willSaveWaitUntil",
        ];
        if method == "shutdown" {
            self.state.borrow_mut().shutdown = true;
            return Ok(Value::Null);
        }
        if !TAKING_PARAMS.contains(&method) {
            return Err(Refusal { code: -32601, message: format!("Unhandled method {method}") });
        }
        let Some(params) = params else {
            return Err(Refusal { code: -32602, message: format!("Request {method} defines 1 params but received none.") });
        };
        let params = &params;
        let or_null = |value: Option<Value>| value.unwrap_or(Value::Null);
        Ok(match method {
            "initialize" => self.on_initialize(params),
            "textDocument/hover" => or_null(self.on_hover(params)),
            "textDocument/definition" => or_null(self.on_definition(params)),
            "textDocument/references" => or_null(self.on_references(params)),
            "textDocument/documentHighlight" => or_null(self.on_document_highlight(params)),
            "textDocument/documentSymbol" => self.on_document_symbol(params),
            "workspace/symbol" => self.on_workspace_symbol(params).await,
            "textDocument/completion" => self.on_completion(params),
            "textDocument/signatureHelp" => or_null(self.on_signature_help(params)),
            "textDocument/prepareRename" => or_null(self.on_prepare_rename(params)?),
            "textDocument/rename" => or_null(self.on_rename_request(params).await?),
            "textDocument/documentLink" => self.on_document_links(params),
            "textDocument/formatting" => self.on_document_formatting(params),
            "textDocument/semanticTokens/full" => self.on_semantic_tokens(params),
            "textDocument/inlayHint" => self.on_inlay_hint(params),
            // TextDocuments answers it, with no edits
            _ => json!([]),
        })
    }

    // TextDocuments.listen, and what the connection does itself
    fn notification(self: &Rc<Self>, method: &str, params: Value) -> Result<(), String> {
        match method {
            "textDocument/didOpen" => {
                let td = params.get("textDocument").cloned().unwrap_or(Value::Null);
                let uri = td.get("uri").and_then(Value::as_str).unwrap_or("").to_string();
                let document = Rc::new(RefCell::new(TextDocument::new(&uri, td.get("version").cloned().unwrap_or(Value::Null), td.get("text").and_then(Value::as_str).unwrap_or(""))));
                self.state.borrow_mut().documents.insert(uri.clone(), document.clone());
                self.did_change_content(&document);
            }
            "textDocument/didChange" => {
                let td = params.get("textDocument").cloned().unwrap_or(Value::Null);
                let uri = td.get("uri").and_then(Value::as_str).unwrap_or("").to_string();
                let changes = params.get("contentChanges").and_then(Value::as_array).cloned().unwrap_or_default();
                if changes.is_empty() {
                    return Ok(());
                }
                let version = td.get("version").cloned().unwrap_or(Value::Null);
                if version.is_null() {
                    return Err(format!("Received document change event for {uri} without valid version identifier"));
                }
                let document = self.state.borrow().documents.get(&uri).cloned();
                if let Some(document) = document {
                    document.borrow_mut().update(&changes, version)?;
                    self.did_change_content(&document);
                }
            }
            "textDocument/didClose" => {
                let uri = param_uri(&params).to_string();
                let closed = self.state.borrow_mut().documents.shift_remove(&uri);
                if closed.is_some() {
                    {
                        let mut state = self.state.borrow_mut();
                        state.analysis_cache.remove(&uri);
                        state.last_parsed.remove(&uri);
                    }
                    self.send_diagnostics(&uri, Vec::new());
                    // Closed, the file is read where it is saved, which can differ.
                    self.state.borrow_mut().program_files.remove(&uri);
                    self.revalidate_importers(&uri);
                }
            }
            "exit" => {
                let mut state = self.state.borrow_mut();
                state.exit = Some(if state.shutdown { 0 } else { 1 });
            }
            _ => {}
        }
        Ok(())
    }

    // -----------------------------------------------------------------------------
    // Documents
    // -----------------------------------------------------------------------------

    fn document(&self, uri: &str) -> Option<Doc> {
        self.state.borrow().documents.get(uri).cloned()
    }

    fn all_documents(&self) -> Vec<Doc> {
        self.state.borrow().documents.values().cloned().collect()
    }

    // The analysis of a document's text as it is now, or none: an analysis of
    // older text, where the name at a place was another one or meant
    // something else, answers nothing.
    fn analysis_of(&self, uri: &str, text: &Text) -> Option<Rc<Analysis>> {
        self.state.borrow().analysis_cache.get(uri).filter(|cached| cached.text == *text).cloned()
    }

    // The open document of a file, found by its path: a URI made again from
    // the path need not be the one the editor gave the document (VS Code
    // encodes a drive's colon, parentheses and more).
    fn document_at(&self, path: &str, near: &str) -> Option<Doc> {
        self.state.borrow().documents.values().find(|document| {
            let uri = &document.borrow().uri;
            path_for(uri).as_deref() == Some(path) && same_file_system(uri, near)
        }).cloned()
    }

    async fn host_read_file(&self, path: &str) -> Result<Option<String>, String> {
        match self.host.read_file(path) {
            Answer::Unset => Ok(None),
            Answer::Ready(answer) => answer,
            Answer::Ask { method, params } => text_answer(self.ask(&method, params).await),
        }
    }

    // options.readUri(uri).catch(() => null)
    async fn host_read_uri(&self, uri: &str) -> Option<String> {
        match self.host.read_uri(uri) {
            Answer::Unset => None,
            Answer::Ready(answer) => answer.ok().flatten(),
            Answer::Ask { method, params } => text_answer(self.ask(&method, params).await).ok().flatten(),
        }
    }

    // A document that imports other source files is checked as part of its
    // program, so that what it imports is known: its generics are
    // instantiated and checked, and the instances' errors that concern this
    // document reach it. The files are the open documents where they are
    // open, and else what the server can read. Where one cannot be read the
    // document is checked on its own, by the signatures its imports write.
    // `instead`: the texts of other files, by path, to check the program with
    // in place of theirs
    //
    // The loader reads a file when it comes to it, and what the client has to
    // be asked for cannot be waited for inside it: the load is started again
    // once the answer is in, with every file read so far as it was read.
    async fn program_of(&self, uri: &str, text: &Text, instead: &HashMap<String, Text>) -> Option<Program> {
        let path = path_for(uri)?;
        let mut read: HashMap<String, Option<Rc<str>>> = HashMap::new();
        read.insert(path.clone(), Some(text.str.clone()));
        let load = loop {
            // The first file the client has to be asked for
            let wanted: RefCell<Option<(String, Answer<Option<String>>)>> = RefCell::new(None);
            let failed = Cell::new(false);
            let known = RefCell::new(&mut read);
            let reader = |file: &str| -> Option<String> {
                if let Some(text) = known.borrow().get(file) {
                    return text.as_ref().map(|t| t.to_string());
                }
                if wanted.borrow().is_some() || failed.get() {
                    return None;
                }
                let answer: Option<String> = if let Some(given) = instead.get(file) {
                    Some(given.str.to_string())
                } else if let Some(open) = self.document_at(file, uri) {
                    Some(open.borrow().text.str.to_string())
                } else {
                    let (asked, lenient) = if uri.starts_with("file:") { (self.host.read_file(file), false) } else { (uri_for(file, uri).map_or(Answer::Unset, |uri| self.host.read_uri(&uri)), true) };
                    match asked {
                        Answer::Unset => None,
                        Answer::Ready(Ok(text)) => text,
                        Answer::Ready(Err(_)) => {
                            // A file that cannot be read is none where the
                            // editor reads it; where the server does, the
                            // program does not load.
                            failed.set(!lenient);
                            None
                        }
                        ask => {
                            *wanted.borrow_mut() = Some((file.to_string(), ask));
                            return None;
                        }
                    }
                };
                known.borrow_mut().insert(file.to_string(), answer.as_deref().map(Rc::from));
                answer
            };
            let load = load_module(&path, LoadOptions { include_tests: true }, &reader);
            if failed.get() {
                return None;
            }
            match wanted.into_inner() {
                None => break load,
                Some((file, Answer::Ask { method, params })) => {
                    let answer = text_answer(self.ask(&method, params).await);
                    let text = match answer {
                        Ok(text) => text,
                        Err(_) if !uri.starts_with("file:") => None,
                        Err(_) => return None,
                    };
                    read.insert(file, text.as_deref().map(Rc::from));
                }
                Some(_) => return None,
            }
        };
        if !load.errors.is_empty() {
            return None;
        }
        let options = TypecheckOptions { include_tests: Some(true), ..Default::default() };
        let check = checker::typecheck_program(&checker_modules(&load.modules), &load.entry.path, Some(&options));
        if !check.results.contains_key(load.entry.path.as_str()) {
            return None;
        }
        // The checker's tables are keyed by the nodes of the module it checked.
        let sources: IndexMap<String, Rc<str>> = load.modules.iter().map(|(file, loaded)| (file.clone(), loaded.source.clone())).collect();
        Some(Program { module: load.entry.module.clone(), program: Rc::new(check), entry: load.entry.path.as_str().into(), sources: Rc::new(sources) })
    }

    // -----------------------------------------------------------------------------
    // Initialization
    // -----------------------------------------------------------------------------

    fn on_initialize(&self, params: &Value) -> Value {
        let mut state = self.state.borrow_mut();
        state.versioned_edits = params.pointer("/capabilities/workspace/workspaceEdit/documentChanges") == Some(&Value::Bool(true));
        let folders: Vec<String> = params.get("workspaceFolders").and_then(Value::as_array).map(|folders| folders.iter().map(|f| f.get("uri").and_then(Value::as_str).unwrap_or("").to_string()).collect()).unwrap_or_default();
        if !folders.is_empty() {
            state.folders = folders;
        } else if let Some(root) = params.get("rootUri").and_then(Value::as_str).filter(|r| !r.is_empty()) {
            state.folders = vec![root.to_string()];
        } else if let Some(root) = params.get("rootPath").and_then(Value::as_str).filter(|r| !r.is_empty()) {
            state.folders = vec![uri_of(root)];
        }
        json!({
            "capabilities": {
                "textDocumentSync": 2,
                "hoverProvider": true,
                "definitionProvider": true,
                "documentLinkProvider": { "resolveProvider": false },
                "documentSymbolProvider": true,
                "workspaceSymbolProvider": true,
                "documentHighlightProvider": true,
                "inlayHintProvider": true,
                "renameProvider": { "prepareProvider": true },
                "completionProvider": { "triggerCharacters": ["."] },
                "signatureHelpProvider": { "triggerCharacters": ["(", ","], "retriggerCharacters": [","] },
                "referencesProvider": true,
                "documentFormattingProvider": true,
                "semanticTokensProvider": {
                    "legend": { "tokenTypes": TOKEN_TYPES, "tokenModifiers": TOKEN_MODIFIERS },
                    "full": true,
                },
            },
        })
    }

    // -----------------------------------------------------------------------------
    // Document Change Handling
    // -----------------------------------------------------------------------------

    fn did_change_content(self: &Rc<Self>, document: &Doc) {
        self.spawn(self.clone().validate_text_document(document.clone()));
        let uri = document.borrow().uri.clone();
        self.revalidate_importers(&uri);
    }

    // The open documents whose programs have the file of this URI are checked
    // again: what it exports, and the instances it makes for them, may differ.
    fn revalidate_importers(self: &Rc<Self>, uri: &str) {
        let Some(path) = path_for(uri) else { return };
        for document in self.all_documents() {
            let other = document.borrow().uri.clone();
            let has = self.state.borrow().program_files.get(&other).is_some_and(|files| files.contains(&path));
            if other != uri && same_file_system(&other, uri) && has {
                self.spawn(self.clone().validate_text_document(document));
            }
        }
    }

    fn send_diagnostics(&self, uri: &str, diagnostics: Vec<Value>) {
        self.send(json!({ "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": { "uri": uri, "diagnostics": diagnostics } }));
    }

    fn typecheck_alone(module: &Rc<Module>, text: &Text) -> Checked {
        let options = TypecheckOptions { source: Some(text.str.clone()), ..Default::default() };
        Checked::Alone(Rc::new(checker::typecheck(module, Some(&options))))
    }

    // The meta of a module's check, and the tables the editor's questions of
    // that check make, which the analysis keeps
    fn meta_of(module: &Rc<Module>, text: &Text, uri: &str, check: &Checked, sources: Option<&IndexMap<String, Rc<str>>>) -> (Result<MetaOutput, String>, Rc<instances::Cache>) {
        let cache = Rc::new(instances::Cache::default());
        let options = MetaOptions { src_path: Some(uri), check_result: Some(check.get()), sources };
        let meta = instances::cached_with(&cache, module, check.get(), || build_meta(module, &text.str, Some(&options)));
        (meta, cache)
    }

    async fn validate_text_document(self: Rc<Self>, text_document: Doc) {
        let (uri, text) = {
            let document = text_document.borrow();
            (document.uri.clone(), document.text.clone())
        };
        let mut diagnostics: Vec<Value> = Vec::new();
        let parse_text = |text: &str| -> ParseResult { parse(text, &ParseOptions::default()) };

        let mut parse_result = parse_text(&text.str);
        // Changed while its program was read: the newer text is checked.
        let changed = |this: &Inner| this.document(&uri).is_some_and(|latest| !Rc::ptr_eq(&latest, &text_document) && latest.borrow().version != text_document.borrow().version);

        // Handle parse errors
        let Some(parsed) = parse_result.module.take() else {
            for error in &parse_result.errors {
                diagnostics.push(json!({
                    "severity": 1,
                    "range": offset_to_range(&text, error.span.start as usize, error.span.end as usize),
                    "message": if error.short_message.is_empty() { &error.message } else { &error.short_message },
                    "source": "encantis",
                }));
            }
            self.send_diagnostics(&uri, diagnostics);
            // The queries answer from an analysis of the text as it is now, with
            // what is broken left out (the declarations the parser stopped in, see
            // recoverParse), but for the names written there. Its errors are not
            // shown: what is left out can be what they miss.
            let Some(recovered) = recover_parse(&text, &parse_text, Some(parse_result)) else { return };
            let program = if get_source_imports(&recovered.module, true).is_empty() { None } else { self.program_of(&uri, &recovered.text, &HashMap::new()).await };
            if changed(&self) {
                return;
            }
            self.state.borrow_mut().program_files.insert(uri.clone(), program.as_ref().map(|p| p.sources.keys().cloned().collect()).unwrap_or_default());
            let (module, check, sources) = match program {
                Some(program) => (program.module, Checked::Program(program.program, program.entry), Some(program.sources)),
                None => {
                    let check = Self::typecheck_alone(&recovered.module, &recovered.text);
                    (recovered.module.clone(), check, None)
                }
            };
            let (meta, cache) = Self::meta_of(&module, &recovered.text, &uri, &check, sources.as_deref());
            // Nothing to answer from
            let Ok(meta) = meta else { return };
            // Checked on its own, a module that imports generic types lists no
            // errors (see TypeCheckResult.partial): nothing would say what depends on what
            // was left out.
            if meta.warnings.iter().flatten().any(|warning| warning.message.starts_with("imported generic types are resolved only")) {
                return;
            }
            // Where the checker found errors here, and the calls here that asked
            // for an instance in which it found one
            let offset_of = |pos: &str| {
                let (line, character) = line_col(pos);
                text_document.borrow().offset_of(Position { line, character })
            };
            let errors: Vec<usize> = meta
                .errors
                .iter()
                .flatten()
                .flat_map(|error| std::iter::once(error.pos.as_str()).chain(error.notes.iter().flatten().filter(|note| note.path.as_ref().is_none_or(|p| p.is_empty())).map(|note| note.pos.as_str())))
                .map(offset_of)
                .collect();
            let Some(distrusted) = untrusted(&module, &text, &recovered.left_out, &errors, BUILTIN_NAMES) else { return };
            let spans: Vec<Span> = recovered.left_out.iter().chain(distrusted.iter()).copied().collect();
            let unseen_names = names_in(&text, &spans);
            let analysis = Analysis { text, meta, module, check, sources, recovered: Some(RecoveredParts { left_out: recovered.left_out, untrusted: distrusted, unseen_names }), cache };
            self.state.borrow_mut().analysis_cache.insert(uri, Rc::new(analysis));
            return;
        };

        // Build meta info (includes type checking)
        let parsed = Rc::new(parsed);
        // A document with no source import is checked at once, as it always was.
        let program = if get_source_imports(&parsed, true).is_empty() { None } else { self.program_of(&uri, &text, &HashMap::new()).await };
        // Changed while its program was read: the newer text is checked.
        if changed(&self) {
            return;
        }
        self.state.borrow_mut().program_files.insert(uri.clone(), program.as_ref().map(|p| p.sources.keys().cloned().collect()).unwrap_or_default());
        let (module, check, sources) = match program {
            Some(program) => (program.module, Checked::Program(program.program, program.entry), Some(program.sources)),
            None => {
                let check = Self::typecheck_alone(&parsed, &text);
                (parsed, check, None)
            }
        };
        let (meta, cache) = Self::meta_of(&module, &text, &uri, &check, sources.as_deref());
        let meta = match meta {
            Ok(meta) => meta,
            Err(message) => {
                // Never crash on partially written code — show the error as a diagnostic
                diagnostics.push(json!({
                    "severity": 1,
                    "range": { "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 1 } },
                    "message": format!("Internal compiler error: {message}"),
                    "source": "encantis",
                }));
                self.send_diagnostics(&uri, diagnostics);
                return;
            }
        };

        let analysis = Rc::new(Analysis { text: text.clone(), meta, module, check, sources, recovered: None, cache });
        {
            let mut state = self.state.borrow_mut();
            state.analysis_cache.insert(uri.clone(), analysis.clone());
            state.last_parsed.insert(uri.clone(), analysis.clone());
        }
        let meta = &analysis.meta;

        // Convert meta errors and warnings to diagnostics
        let lines: Vec<&[u16]> = text.u.split(|c| *c == b'\n' as u16).collect();
        let token_len = |line: usize, col: usize| -> usize {
            let Some(line) = lines.get(line) else { return 1 };
            let rest = &line[col.min(line.len())..];
            // /^[a-zA-Z_][a-zA-Z0-9_]*/
            if rest.first().is_some_and(|c| is_alpha(*c) || *c == b'_' as u16) {
                return rest.iter().take_while(|c| is_word(**c)).count();
            }
            rest.iter().take_while(|c| !is_space(**c)).count().max(1)
        };

        // A place in another file, whose text is not at hand here
        let range_in = |pos: &str| {
            let (line, col) = line_col(pos);
            json!({ "start": { "line": line, "character": col }, "end": { "line": line, "character": col + 1 } })
        };
        let range_at = |pos: &str| {
            let (line, col) = line_col(pos);
            json!({ "start": { "line": line, "character": col }, "end": { "line": line, "character": col + token_len(line, col) } })
        };
        // An error inside an instance of a generic is shown with the calls that
        // asked for the instance.
        let related = |diagnostic: &mut Value, error: &MetaError| {
            let Some(notes) = error.notes.as_ref().filter(|notes| !notes.is_empty()) else { return };
            let information: Vec<Value> = notes
                .iter()
                .map(|note| {
                    let location = match note.path.as_ref().filter(|p| !p.is_empty()) {
                        Some(path) => json!({ "uri": uri_for(path, &uri), "range": range_in(&note.pos) }),
                        None => json!({ "uri": uri, "range": range_at(&note.pos) }),
                    };
                    json!({ "location": location, "message": note.message })
                })
                .collect();
            diagnostic["relatedInformation"] = Value::Array(information);
        };

        for error in meta.errors.iter().flatten() {
            let mut diagnostic = json!({ "severity": 1, "range": range_at(&error.pos), "message": error.message, "source": "encantis" });
            related(&mut diagnostic, error);
            diagnostics.push(diagnostic);
        }
        for warning in meta.warnings.iter().flatten() {
            let is_unused = warning.message.contains("is never used");
            let mut diagnostic = json!({ "severity": 2, "range": range_at(&warning.pos), "message": warning.message, "source": "encantis" });
            if is_unused {
                // DiagnosticTag.Unnecessary
                diagnostic["tags"] = json!([1]);
            }
            related(&mut diagnostic, warning);
            diagnostics.push(diagnostic);
        }

        self.send_diagnostics(&uri, diagnostics);
    }

    // Whether an analysis answers for what is at an offset: one of the text
    // as it parses does; one with what is broken left out outside of that,
    // where the declaration the offset is in is as it will be once that is
    // written again.
    fn answers_at(analysis: &Analysis, offset: usize) -> bool {
        let within = |span: &Span| offset as u64 >= span.start && (offset as u64) < span.end;
        match &analysis.recovered {
            None => true,
            Some(recovered) => !recovered.left_out.iter().any(within) && !recovered.untrusted.iter().any(within),
        }
    }

    // What a hint or a symbol shows as its value. Where what was left out of
    // the text can hold data, the address of data is not known: the data of
    // the rest is laid out after less.
    fn shown_value<'a>(analysis: &Analysis, value: Option<&'a String>) -> Option<&'a str> {
        value.map(String::as_str).filter(|value| !(analysis.recovered.is_some() && value.starts_with("0x")))
    }

    // Whether it answers for a symbol: also where it is defined
    fn answers_for(analysis: &Analysis, document: &TextDocument, symbol: &MetaSymbol) -> bool {
        let (line, character) = line_col(&symbol.def);
        Self::answers_at(analysis, document.offset_of(Position { line, character }))
    }

    // -----------------------------------------------------------------------------
    // Hover Provider
    // -----------------------------------------------------------------------------

    fn on_hover(&self, params: &Value) -> Option<Value> {
        let document = self.document(param_uri(params))?;
        let document = document.borrow();
        let text = &document.text;
        let word_info = get_word_at_offset(text, document.offset_at(params.get("position").unwrap_or(&Value::Null)))?;
        let word = string(&word_info.word);

        // Check if this is a type punning context (preceded by a dot)
        let is_type_pun_context = word_info.start > 0 && text.at(word_info.start - 1) == b'.' as u16;

        // A literal that goes on over lines ends where its word does
        let multiline = word_info.word.contains(&(b'\n' as u16));
        // Helper to create hover range - uses exprStart if available for full expression highlight
        let make_hover_range = |start_pos: Position, len: usize, expr_start: Option<usize>| {
            let end = if multiline { offset_to_position(text, word_info.end) } else { Position { line: start_pos.line, character: start_pos.character + len } };
            range_json(Position { line: start_pos.line, character: expr_start.unwrap_or(start_pos.character) }, end)
        };
        let markdown = |value: String, range: Value| Some(json!({ "contents": { "kind": "markdown", "value": value }, "range": range }));

        // Look up hint from meta FIRST (handles type punning and other resolved
        // types), in an analysis of the text as it is now that sees this name
        let cached = self.analysis_of(param_uri(params), text);
        // A name that is none where it is used (a function only a test declares,
        // given outside the test) is nothing there, whatever has the name
        if cached.as_ref().is_some_and(|cached| cached.check().unseen.contains(&(word_info.start as u64))) {
            return None;
        }
        let known = cached.as_ref().is_some_and(|cached| Self::answers_at(cached, word_info.start));
        if let Some(cached) = cached.as_ref().filter(|_| known) {
            let found = cached.scoped(|| -> Option<Option<Value>> {
                let meta = &cached.meta;
                // Meta uses "line:col" keys (0-indexed) - use word start position, not hover position
                let word_start_pos = offset_to_position(text, word_info.start);
                let key = position_key(word_start_pos);

                if let Some(hint) = meta.hints.get(&key) {
                    let type_str = meta.types.get(hint.ty).map_or("unknown", |t| t.ty.as_str());
                    let symbol = hint.symbol.and_then(|symbol| meta.symbols.get(symbol));
                    let range = make_hover_range(word_start_pos, hint.len, hint.expr_start);

                    if let Some(symbol) = symbol {
                        if !Self::answers_for(cached, &document, symbol) {
                            return Some(None);
                        }
                        // A refused value (a name of a refused pattern, a variable given a
                        // refused operator's result) has no type to show: its name alone.
                        let display = if symbol.refused { refused_display(symbol) } else { format_line(&format_symbol_display(symbol, Self::shown_value(cached, symbol.value.as_ref()), type_str)) };
                        let mut value = format!("```encantis\n{display}\n```");
                        value += &hint_details(hint, meta);
                        value += &nested_details(cached, word_info.start);
                        if let Some(doc) = symbol.doc.as_ref().filter(|d| !d.is_empty()) {
                            value += &format!("\n\n{doc}");
                        }
                        return Some(markdown(value, range));
                    }

                    // Check for builtin functions: a call of one has a function's type.
                    // A field or a member named like one (`min: T`, `r.max`) is not it.
                    if let Some(builtin_sig) = builtin_signature(&word) {
                        if type_str.contains("->") && hint.expr.is_none() {
                            return Some(markdown(format!("```encantis\n{builtin_sig}\n```"), range));
                        }
                    }

                    // Just type, no symbol - use expr if available for full context.
                    // A literal's line breaks are shown as the escapes they stand for.
                    let mut display_name = match &hint.expr {
                        Some(expr) => expr.clone(),
                        None if multiline => word.replace('\r', "\\r").replace('\n', "\\n"),
                        None => word.clone(),
                    };
                    // Wrap unquoted string values (template literal segments) in quotes
                    // /^\[?]?u8$|^\*\[\d+]u8$/
                    let bytes = matches!(type_str, "u8" | "[u8" | "]u8" | "[]u8")
                        || type_str.strip_prefix("*[").and_then(|rest| rest.strip_suffix("]u8")).is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()));
                    if bytes && !display_name.starts_with(['"', '\'', '`', '[']) {
                        display_name = format!("\"{display_name}\"");
                    }
                    // Truncate long string literals (over 40 chars) for readability
                    let shown_units = units(&display_name);
                    if display_name.starts_with('"') && shown_units.len() > 40 {
                        display_name = format!("{}...\"", string(&shown_units[..37]));
                    }
                    // Add parent kind prefix for member access (e.g., "input c.y" vs just "c.y")
                    let kind_prefix = match hint.parent_kind {
                        Some(kind) => format!("{} ", kind_to_prefix(kind)),
                        None => String::new(),
                    };
                    let raw = match Self::shown_value(cached, hint.value.as_ref()).filter(|v| !v.is_empty()) {
                        Some(shown) => format!("{kind_prefix}{display_name}: {type_str} = {shown}"),
                        None => format!("{kind_prefix}{display_name}: {type_str}"),
                    };
                    return Some(markdown(format!("```encantis\n{}\n```{}{}", format_line(&raw), hint_details(hint, meta), nested_details(cached, word_info.start)), range));
                }

                // A name a generic function declares for itself (a parameter, a type
                // parameter, a local) has no hint: what it is depends on the instance.
                // It is that name all the same, before anything else spelled like it:
                // by name it would be shown as a global, a type or a builtin.
                if generic_declaring(&cached.module, word_info.start as u64, &word).is_some() {
                    return Some(None);
                }

                // A field of an enum's payload, where it is declared or named (a named
                // argument of a constructor, a part of a pattern by name), is shown
                // with its type.
                if let Some(payload) = self.payload_field_at(params) {
                    let value = format!("```encantis\n{}\n```", format_line(&format!("{word}: {}", type_to_string(&payload.field.as_ref().expect("a payload's field").ty))));
                    return Some(markdown(value, make_hover_range(word_start_pos, word_info.word.len(), None)));
                }

                // A field's name (`type Pt = (x: i32)`, `Pt(x: 1)`) is no name of the
                // module either, and by name it would be shown as a global spelled
                // like it. After a point it has a hint of its own.
                if field_named_at(&cached.module, word_info.start as u64) {
                    return Some(None);
                }

                // A name of an enum left out declares nothing, and a variant whose
                // name an earlier declaration has is its own enum's, not the earlier
                // one's that has the name (see clashingVariantAt).
                if left_out_name_at(&cached.module, cached.check(), word_info.start as u64) {
                    return Some(None);
                }
                if clashing_variant_at(&cached.module, cached.check(), word_info.start as u64).is_some() {
                    if let Some(clash) = queries::hover(&text.str, &cached.module, cached.check(), word_info.start as u64) {
                        let value = format!("```encantis\n{}\n```", format_line(&format!("variant {}: {} = {}", clash.name, clash.ty, clash.value.as_deref().unwrap_or("undefined"))));
                        return Some(markdown(value, make_hover_range(word_start_pos, word_info.word.len(), None)));
                    }
                }

                // Fallback: look up by name in symbols. Only a name of the module is
                // found that way: a parameter or local is what the hint at its own
                // position says, and where there is none (in the body of a generic
                // function) a name alone would find some other function's. So is a
                // generic's type parameter or comptime parameter.
                // A name given for a comptime function parameter is a use of the
                // function it names, which lists it (apply(g, 1), g nested in a body).
                const OWN: &[MetaKind] = &[MetaKind::Param, MetaKind::Local, MetaKind::Return, MetaKind::Typeparam, MetaKind::Comptime];
                let symbol = meta.symbols.iter().find(|s| s.name == word && s.refs.contains(&key)).or_else(|| meta.symbols.iter().find(|s| s.name == word && !OWN.contains(&s.kind)));
                if let Some(symbol) = symbol.filter(|symbol| Self::answers_for(cached, &document, symbol)) {
                    let type_str = meta.types.get(symbol.ty).map_or("unknown", |t| t.ty.as_str());
                    let display = format_line(&format_symbol_display(symbol, Self::shown_value(cached, symbol.value.as_ref()), type_str));
                    let mut value = format!("```encantis\n{display}\n```");
                    value += &nested_details(cached, word_info.start);
                    if let Some(doc) = symbol.doc.as_ref().filter(|d| !d.is_empty()) {
                        value += &format!("\n\n{doc}");
                    }
                    // Use word bounds for symbol lookup fallback
                    return Some(markdown(value, make_hover_range(word_start_pos, word_info.word.len(), None)));
                }
                None
            });
            if let Some(answer) = found {
                return answer;
            }
        }

        // Fallback to builtin/type docs (but NOT for type punning - those need meta hints)
        if !is_type_pun_context {
            let word_start_pos = offset_to_position(text, word_info.start);
            let range = make_hover_range(word_start_pos, word_info.word.len(), None);

            // Check for builtin function signature first: only where an analysis
            // of the text as it is now has no other thing of the name (a function
            // or a local can take a builtin's name).
            if let Some(builtin_sig) = builtin_signature(&word).filter(|_| known) {
                let value = match builtin_doc(&word) {
                    Some(doc) => format!("```encantis\n{builtin_sig}\n```\n\n{doc}"),
                    None => format!("```encantis\n{builtin_sig}\n```"),
                };
                return markdown(value, range);
            }

            if let Some(doc) = type_doc(&word) {
                return markdown(doc.to_string(), range);
            }
        }

        None
    }

    // -----------------------------------------------------------------------------
    // Definition and References
    // -----------------------------------------------------------------------------

    // The symbol a name at a position is, as its hint says: where it is defined
    // and where it is used, as the checker recorded them. A call in a
    // generic's body is a use of the functions its instances call. Only an
    // analysis of the text as it is now answers (while the text does not
    // parse, with what is broken left out, where it can: see answersAt).
    fn symbol_at(&self, params: &Value) -> Option<(usize, Rc<Analysis>)> {
        let uri = param_uri(params);
        let document = self.document(uri)?;
        let document = document.borrow();
        let text = &document.text;
        let cached = self.analysis_of(uri, text)?;
        let word = get_word_at_offset(text, document.offset_at(params.get("position").unwrap_or(&Value::Null)))?;
        if !Self::answers_at(&cached, word.start) {
            return None;
        }
        let key = position_key(offset_to_position(text, word.start));
        let hint = cached.meta.hints.get(&key);
        // A name given for a comptime function parameter has no hint of its
        // own: it is a use of the function it names (apply(g, 1)).
        let symbol = match hint {
            Some(hint) => hint.symbol.filter(|symbol| *symbol < cached.meta.symbols.len()),
            None => {
                let name = string(&word.word);
                cached.meta.symbols.iter().position(|s| s.name == name && s.refs.contains(&key))
            }
        }?;
        if !Self::answers_for(&cached, &document, &cached.meta.symbols[symbol]) {
            return None;
        }
        Some((symbol, cached))
    }

    fn location_of(uri: &str, symbol: &MetaSymbol, key: &str) -> (Position, Position, Value) {
        let (line, character) = line_col(key);
        let (start, end) = (Position { line, character }, Position { line, character: character + units(&symbol.name).len() });
        (start, end, json!({ "uri": uri, "range": range_json(start, end) }))
    }

    // On an import of another source file, at the name it is exported by or
    // the name it is given here: where the other file declares what it
    // exports. (A use of the name is defined at its import, the first step.)
    fn export_at(&self, params: &Value) -> Option<Value> {
        let uri = param_uri(params);
        let document = self.document(uri)?;
        let path = path_for(uri)?;
        let document = document.borrow();
        let text = &document.text;
        let analysis = self.analysis_of(uri, text)?;
        let word = get_word_at_offset(text, document.offset_at(params.get("position").unwrap_or(&Value::Null)))?;
        if !Self::answers_at(&analysis, word.start) {
            return None;
        }
        let (decl, item) = import_item_at(&analysis.module, word.start)?;
        let local: Option<&str> = match &item.item {
            ImportItemKind::Func(f) => f.ident.as_deref(),
            ImportItemKind::TypeFunc(t) => Some(&t.ident),
            ImportItemKind::Global(g) => Some(&g.ident),
        };
        let on_name = word.start as u64 == item.span.start;
        let on_local = local.is_some_and(|local| Some(word.start) == name_after(text, local, item.item.span().start as usize));
        if !on_name && !on_local {
            return None;
        }
        let target = resolve_module_path(&decl.module, &path);
        let open = self.document_at(&target, uri);
        let source: Text = match &open {
            Some(open) => open.borrow().text.clone(),
            None => Text::new(analysis.sources.as_ref()?.get(&target)?),
        };
        let module = parse(&source.str, &ParseOptions { file_path: Some(target.clone()), ..Default::default() }).module?;
        let (offset, length) = exported_at(&module, &source, &item.name)?;
        let start = offset_to_position(&source, offset);
        let target_uri = match &open {
            Some(open) => open.borrow().uri.clone(),
            None => uri_for(&target, uri)?,
        };
        Some(json!({ "uri": target_uri, "range": range_json(start, Position { line: start.line, character: start.character + length }) }))
    }

    // The field of an enum's payload a name at a position declares or names,
    // where it is declared and where it is named (see payloadFieldNamed). It
    // is no symbol of the module: a struct's fields, which have no such
    // answer, are not either.
    fn payload_field_at(&self, params: &Value) -> Option<Named> {
        let (cached, word) = self.answering_word(params)?;
        let found = payload_field_named(&cached.module, cached.check(), word.start as u64)?;
        if !Self::answers_at(&cached, found.declared as usize) {
            return None;
        }
        Some(Named { declared: found.declared as usize, uses: found.uses.iter().map(|u| *u as usize).collect(), length: word.end - word.start, analysis: cached, field: Some(found.field) })
    }

    // A variant of the document's own enum whose name an earlier declaration
    // has, at its declaration or a pattern that names it (see
    // clashingVariantAt): no symbol of the module, as its name is the earlier
    // one's, but a variant of its enum all the same.
    fn clash_at(&self, params: &Value) -> Option<Named> {
        let (cached, word) = self.answering_word(params)?;
        let found = clashing_variant_at(&cached.module, cached.check(), word.start as u64)?;
        if !Self::answers_at(&cached, found.declared as usize) {
            return None;
        }
        let uses = std::iter::once(found.declared as usize).chain(found.uses.iter().map(|u| *u as usize)).collect();
        Some(Named { declared: found.declared as usize, uses, length: word.end - word.start, analysis: cached, field: None })
    }

    // The word at a position of a document, where an analysis of the
    // document's text as it is answers for it
    fn answering_word(&self, params: &Value) -> Option<(Rc<Analysis>, Word)> {
        let uri = param_uri(params);
        let document = self.document(uri)?;
        let document = document.borrow();
        let text = &document.text;
        let cached = self.analysis_of(uri, text);
        let word = get_word_at_offset(text, document.offset_at(params.get("position").unwrap_or(&Value::Null)));
        let (cached, word) = (cached?, word?);
        if !Self::answers_at(&cached, word.start) {
            return None;
        }
        Some((cached, word))
    }

    fn on_definition(&self, params: &Value) -> Option<Value> {
        if let Some(exported) = self.export_at(params) {
            return Some(exported);
        }
        let uri = param_uri(params);
        if let Some((symbol, analysis)) = self.symbol_at(params) {
            let symbol = &analysis.meta.symbols[symbol];
            return Some(Self::location_of(uri, symbol, &symbol.def).2);
        }
        let field = self.payload_field_at(params).or_else(|| self.clash_at(params))?;
        Some(json!({ "uri": uri, "range": range_at(&field.analysis.text, field.declared, field.length) }))
    }

    // ---------------------------------------------------------------------------
    // Completion and signature help
    // ---------------------------------------------------------------------------

    fn on_completion(&self, params: &Value) -> Value {
        let uri = param_uri(params);
        let Some(document) = self.document(uri) else { return json!([]) };
        let document = document.borrow();
        let text = &document.text;
        // The analyses to complete from: of the text as it is, where there is one,
        // and of the text when it last parsed
        let current = self.analysis_of(uri, text);
        let parsed = self.state.borrow().last_parsed.get(uri).cloned();
        let answers = |offset: usize| current.as_ref().is_some_and(|current| Self::answers_at(current, offset));
        Value::Array(complete(text, document.offset_at(params.get("position").unwrap_or(&Value::Null)), current.as_ref(), parsed.as_ref(), &answers))
    }

    fn on_signature_help(&self, params: &Value) -> Option<Value> {
        let uri = param_uri(params);
        let document = self.document(uri)?;
        let document = document.borrow();
        let text = &document.text;
        let current = self.analysis_of(uri, text);
        let parsed = self.state.borrow().last_parsed.get(uri).cloned();
        let answers = |offset: usize| current.as_ref().is_some_and(|current| Self::answers_at(current, offset));
        signature_help(text, document.offset_at(params.get("position").unwrap_or(&Value::Null)), current.as_ref(), parsed.as_ref(), &answers)
    }

    // ---------------------------------------------------------------------------
    // Rename
    // ---------------------------------------------------------------------------

    // What renaming the name at a place renames, in an analysis of the text as
    // it is now, or null where no name of the module's is there to rename
    fn rename_plan(&self, params: &Value) -> Result<Option<(RenamePlan, Rc<Analysis>, Doc, usize)>, Refusal> {
        let uri = param_uri(params);
        let Some(doc) = self.document(uri) else { return Ok(None) };
        let document = doc.borrow();
        let text = &document.text;
        let Some(word) = get_word_at_offset(text, document.offset_at(params.get("position").unwrap_or(&Value::Null))) else { return Ok(None) };
        if !word.word.first().is_some_and(|c| is_name_start(*c)) {
            return Ok(None);
        }
        let Some(analysis) = self.analysis_of(uri, text) else { return Err(refuse("The file is still being checked: try again in a moment")) };
        if !Self::answers_at(&analysis, word.start) {
            return Err(refuse(format!("'{}' is in a declaration that does not parse yet", string(&word.word))));
        }
        let planned = analysis.scoped(|| plan_rename(text, &analysis.module, analysis.check(), word.start));
        let plan = match planned {
            None => return Ok(None),
            Some(Planned::Refused(refused)) => return Err(refuse(refused)),
            Some(Planned::Plan(plan)) => plan,
        };
        if analysis.recovered.as_ref().is_some_and(|recovered| recovered.unseen_names.contains(&plan.name)) {
            return Err(refuse(format!("'{}' is also written where the text does not parse yet", plan.name)));
        }
        drop(document);
        Ok(Some((plan, analysis, doc, word.start)))
    }

    // Why the renamed text would not mean what the text does, or null: it adds
    // an error, or the new name is not, at each place, what the old one was
    // (another name of that spelling is seen there instead, or hides it).
    async fn rename_problem(&self, uri: &str, analysis: &Analysis, renamed: &Renamed, name: &str, old_name: &str) -> Option<String> {
        let parse_text = |text: &str| -> ParseResult { parse(text, &ParseOptions::default()) };
        let mut parsed = parse_text(&renamed.text.str);
        let whole = parsed.module.take().map(Rc::new);
        let module = match &whole {
            Some(module) => Some(module.clone()),
            None => recover_parse(&renamed.text, &parse_text, Some(parsed)).map(|recovered| recovered.module),
        };
        let Some(mut module) = module else { return Some("the renamed text does not parse".to_string()) };
        let program = if whole.is_some() && !get_source_imports(&module, true).is_empty() { self.program_of(uri, &renamed.text, &HashMap::new()).await } else { None };
        let check = match program {
            Some(program) => {
                module = program.module;
                Checked::Program(program.program, program.entry)
            }
            None => Self::typecheck_alone(&module, &renamed.text),
        };
        let check = check.get();
        // An error the program has already may say where something is (`first
        // declared at 1:15`), which the rename moves, or name what is renamed:
        // it is the same error where it is said at the same place, the rename's
        // edits taken back. One said at another place is new, though its message
        // with the old name is one the program has (`'total' is already
        // declared` at another declaration, for the one renamed to `total`).
        // The names are put back either way: the new name may be another's in
        // the message as well (`argument 1 of 'n' ...: n is a comptime value
        // parameter`, for `idf` renamed to its parameter's name).
        let said = |offset: usize, message: &str| format!("{offset} {}", without_places(message));
        let had = &analysis.check().errors;
        let before: HashSet<String> = had.iter().flat_map(|e| [said(e.offset as usize, &e.message), said(e.offset as usize, &renamed_in(&e.message, old_name, name))]).collect();
        let added: Vec<&checker::TypeError> = check
            .errors
            .iter()
            .filter(|e| {
                let at = offset_before_edits(&renamed.edits, e.offset as usize);
                !before.contains(&said(at, &e.message)) && !before.contains(&said(at, &renamed_in(&e.message, name, old_name)))
            })
            .collect();
        if check.errors.len() > had.len() || !added.is_empty() {
            let message = added.first().map(|e| e.message.as_str()).or(check.errors.first().map(|e| e.message.as_str())).unwrap_or("undefined");
            return Some(format!("renamed to '{name}', the program would not check: {message}"));
        }
        let found = renamed.places.first().and_then(|place| queries::rename(&renamed.text.str, &module, check, *place as u64));
        let mut places: Vec<usize> = found.map(|found| found.locations.iter().map(|l| l.offset as usize).collect()).unwrap_or_default();
        places.sort();
        if places != renamed.places {
            return Some(format!("'{name}' is a name here already: renamed to it, some of its uses would mean another thing"));
        }
        None
    }

    // Why the renamed text of a document would break another module of the
    // workspace, or null: a program that holds the document, checked with the
    // renamed text in its place, has an error it does not have now. A field is
    // named by the modules that import its struct or the function whose results
    // it is, also where none of them writes its name: a value of the struct given
    // to another struct of those fields needs them all. A module that may hold
    // the document and cannot be checked is a reason too: one that cannot be
    // read, one that does not parse and imports it (as far as it parses), one
    // that imports it whose program does not load. The files are listed afresh;
    // where they cannot all be, that is said, as nothing could be checked.
    // `Err`: what is thrown, the reason the files could not all be listed.
    async fn dependent_problem(&self, uri: &str, renamed: &Text, name: &str) -> Result<Option<String>, String> {
        let Some(own) = path_for(uri) else { return Ok(None) };
        let file = |path: &str| path.rsplit(['\\', '/']).next().unwrap_or(path).to_string();
        let own_file = file(&own);
        let own_name = own_file.strip_suffix(".ents").unwrap_or(&own_file).to_string();
        let mut others: IndexSet<String> = self.all_documents().iter().map(|d| d.borrow().uri.clone()).collect();
        others.extend(self.workspace_files(true).await?);
        let parse_text = |text: &str| -> ParseResult { parse(text, &ParseOptions::default()) };
        for other in &others {
            let Some(path) = path_for(other) else { continue };
            if path == own || !same_file_system(other, uri) {
                continue;
            }
            let Some(text) = self.text_of(other).await? else {
                return Ok(Some(format!("{path} could not be read, so whether it uses this module could not be checked")));
            };
            // The module as far as it parses: its source imports, a test's
            // included, say whether it can hold this one
            let mut parsed = parse_text(&text.str);
            let whole = parsed.module.take().map(Rc::new);
            let recovered = if whole.is_some() { None } else { recover_parse(&text, &parse_text, Some(parsed)) };
            let Some(module) = whole.or(recovered.as_ref().map(|r| r.module.clone())) else {
                // Nothing of it parses: whether it imports this module is not known
                if names_module(&text, &own_name) {
                    return Ok(Some(format!("{} may use this module and does not parse, so it could not be checked", file(&path))));
                }
                continue;
            };
            let imports = get_source_imports(&module, true);
            let direct = imports.iter().any(|decl| resolve_module_path(&decl.module, &path) == own);
            if let Some(recovered) = recovered {
                // What recovery left out may import it too: a test whose brace is not
                // closed yet, an import being written. Its imports are read from the
                // text left out, and a module one of them names holds it where that
                // module's program does.
                let omitted: Vec<String> = recovered.left_out.iter().flat_map(|span| imported_in(text.units(span.start as usize, span.end as usize))).map(|spec| resolve_module_path(&spec, &path)).collect();
                let mut holds = direct || omitted.contains(&own);
                if !holds && !imports.is_empty() {
                    holds = self.program_of(other, &recovered.text, &HashMap::new()).await.is_some_and(|p| p.sources.contains_key(&own));
                }
                for dep in &omitted {
                    if holds {
                        break;
                    }
                    let dep_uri = uri_for(dep, other).ok_or("Invalid URL")?;
                    holds = match self.text_of(&dep_uri).await? {
                        Some(dep_text) => self.program_of(&dep_uri, &dep_text, &HashMap::new()).await.is_some_and(|p| p.sources.contains_key(&own)),
                        None => false,
                    };
                }
                if holds {
                    return Ok(Some(format!("{}, which uses this module, does not parse yet, so it could not be checked", file(&path))));
                }
                continue;
            }
            if imports.is_empty() {
                continue;
            }
            let Some(now) = self.program_of(other, &text, &HashMap::new()).await else {
                if direct {
                    return Ok(Some(format!("{}, which imports this module, could not be checked: its program does not load", file(&path))));
                }
                continue;
            };
            if !now.sources.contains_key(&own) {
                continue;
            }
            let then = self.program_of(other, &text, &HashMap::from([(own.clone(), renamed.clone())])).await;
            let errors = |program: &ProgramCheckResult| -> Vec<String> { program.results.values().flat_map(|r| r.errors.iter().map(|e| e.message.clone())).collect() };
            let before: Vec<String> = errors(&now.program).iter().map(|m| without_places(m)).collect();
            let after = match &then {
                Some(then) => errors(&then.program),
                None => vec!["the renamed program does not load".to_string()],
            };
            let added: Vec<&String> = after.iter().filter(|message| !before.contains(&without_places(message))).collect();
            if after.len() > before.len() || !added.is_empty() {
                let message = added.first().map(|m| m.as_str()).or(after.first().map(String::as_str)).unwrap_or("undefined");
                return Ok(Some(format!("renamed to '{name}', {}, which uses this module, would not check: {message}", file(&path))));
            }
        }
        Ok(None)
    }

    fn on_prepare_rename(&self, params: &Value) -> Result<Option<Value>, Refusal> {
        let Some((plan, _, document, start)) = self.rename_plan(params)? else { return Ok(None) };
        let document = document.borrow();
        Ok(Some(json!({ "range": range_json(document.position_at(start), document.position_at(start + units(&plan.name).len())), "placeholder": plan.name })))
    }

    // The edits are made of the text the plan was made of, at its version: the
    // document can change while the rename is checked, which awaits other
    // files. An edit of a document that changed meanwhile is refused, and a
    // client that can be told the version is.
    async fn on_rename_request(&self, params: &Value) -> Result<Option<Value>, Refusal> {
        let Some((plan, analysis, document, start)) = self.rename_plan(params)? else { return Ok(None) };
        let uri = param_uri(params);
        let version = document.borrow().version.clone();
        let new_name = params.get("newName").and_then(Value::as_str).unwrap_or("");
        if let Some(why) = refused_name(&plan.name, new_name) {
            return Err(refuse(why));
        }
        if new_name == plan.name {
            return Ok(Some(json!({ "changes": {} })));
        }
        let renamed = apply_rename(&analysis.text, &plan, new_name);
        let at = |offset: usize| offset_to_position(&analysis.text, offset);
        let edits: Vec<Value> = renamed.edits.iter().map(|e| json!({ "range": range_json(at(e.start), at(e.end)), "newText": e.new_text })).collect();
        if let Some(problem) = self.rename_problem(uri, &analysis, &renamed, new_name, &plan.name).await {
            return Err(refuse(problem));
        }
        // A field is named by other modules, which rename does not edit, and so
        // is a variant, by a pattern on a value of its enum that another module
        // takes apart: also one whose name an earlier declaration has, which is
        // no symbol of the module (clashingVariantAt)
        let variant = matches!(analysis.check().symbols.get(plan.name.as_str()).map(|s| &**s), Some(Symbol::Variant { .. })) || clashing_variant_at(&analysis.module, analysis.check(), start as u64).is_some();
        if plan.field.is_some() || variant {
            match self.dependent_problem(uri, &renamed.text, new_name).await {
                Err(e) => return Err(refuse(format!("the workspace's files could not all be listed, so the modules that use this one could not be checked: {e}"))),
                Ok(Some(elsewhere)) => return Err(refuse(elsewhere)),
                Ok(None) => {}
            }
        }
        if self.document(uri).map(|d| d.borrow().version.clone()) != Some(version.clone()) {
            return Err(refuse("The file changed while the rename was checked: try again"));
        }
        Ok(Some(if self.state.borrow().versioned_edits { json!({ "documentChanges": [{ "textDocument": { "uri": uri, "version": version }, "edits": edits }] }) } else { json!({ "changes": { uri: edits } }) }))
    }

    // The declarations of the document, for the outline, the breadcrumbs and
    // Go to Symbol. While a declaration does not parse, it is listed by its
    // name, which is read from the words it starts with.
    // The declarations of a text, with the types an analysis of it gives
    fn declarations_of(text: &Text, analysis: Option<&Rc<Analysis>>, position_at: &dyn Fn(usize) -> Position) -> Vec<Value> {
        // With no analysis of the text as it is, what of it parses
        let parse_text = |text: &str| -> ParseResult { parse(text, &ParseOptions::default()) };
        let mut recovered = None;
        let module: Rc<Module> = match analysis {
            Some(analysis) => analysis.module.clone(),
            None => {
                let mut parsed = parse_text(&text.str);
                match parsed.module.take() {
                    Some(module) => Rc::new(module),
                    None => {
                        recovered = recover_parse(text, &parse_text, Some(parsed));
                        match &recovered {
                            Some(recovered) => recovered.module.clone(),
                            None => return Vec::new(),
                        }
                    }
                }
            }
        };
        let detail_of = |offset: usize| -> Option<String> {
            let analysis = analysis.filter(|analysis| Self::answers_at(analysis, offset))?;
            let hint = analysis.meta.hints.get(&position_key(offset_to_position(text, offset)))?;
            // A refused value has no type to show (MetaSymbol.refused), as its
            // hover shows none
            if hint.symbol.and_then(|symbol| analysis.meta.symbols.get(symbol)).is_some_and(|symbol| symbol.refused) {
                return None;
            }
            let ty = analysis.meta.types.get(hint.ty).map(|t| t.ty.as_str()).filter(|t| !t.is_empty())?;
            Some(format_line(ty))
        };
        let mut symbols = outline(&module, text, position_at, &detail_of);
        let left_out: &[Span] = match (analysis.and_then(|a| a.recovered.as_ref()), &recovered) {
            (Some(parts), _) => &parts.left_out,
            (None, Some(recovered)) => &recovered.left_out,
            (None, None) => &[],
        };
        symbols.extend(left_out_symbols(text, left_out, position_at));
        let line = |s: &Value| s.pointer("/range/start/line").and_then(Value::as_u64).unwrap_or(0);
        symbols.sort_by_key(line);
        symbols
    }

    fn on_document_symbol(&self, params: &Value) -> Value {
        let uri = param_uri(params);
        let Some(document) = self.document(uri) else { return json!([]) };
        let document = document.borrow();
        let text = &document.text;
        let analysis = self.analysis_of(uri, text);
        Value::Array(Self::declarations_of(text, analysis.as_ref(), &|offset| document.position_at(offset)))
    }

    // `fresh`: listed now, and a listing that failed or is not all of the
    // files is thrown, with why (rename depends on what is there; a search
    // shows what it finds)
    async fn workspace_files(&self, fresh: bool) -> Result<Vec<String>, String> {
        let folders = self.state.borrow().folders.clone();
        let list = async {
            match self.host.find_files(&folders) {
                Answer::Unset => None,
                Answer::Ready(found) => Some(found),
                Answer::Ask { method, params } => Some(files_answer(self.ask(&method, params).await)),
            }
        };
        if fresh {
            let Some(found) = list.await else { return Ok(Vec::new()) };
            let found: FoundFiles = found?;
            self.state.borrow_mut().listed = Some((self.host.now(), found.uris.clone()));
            if let Some(incomplete) = found.incomplete {
                return Err(incomplete);
            }
            return Ok(found.uris);
        }
        let stale = match &self.state.borrow().listed {
            None => true,
            Some((at, _)) => self.host.now() - at > 5000.0,
        };
        if stale {
            let at = self.host.now();
            let Some(found) = list.await else { return Ok(Vec::new()) };
            self.state.borrow_mut().listed = Some((at, found.map(|found| found.uris).unwrap_or_default()));
        }
        Ok(self.state.borrow().listed.as_ref().map(|(_, uris)| uris.clone()).unwrap_or_default())
    }

    // `Err`: reading the file threw (the file system's own error)
    async fn text_of(&self, uri: &str) -> Result<Option<Text>, String> {
        if let Some(open) = self.document(uri) {
            return Ok(Some(open.borrow().text.clone()));
        }
        if uri.starts_with("file:") {
            return Ok(match path_of(uri) {
                Some(path) => self.host_read_file(&path).await?.map(|text| Text::new(&text)),
                None => None,
            });
        }
        Ok(self.host_read_uri(uri).await.map(|text| Text::new(&text)))
    }

    fn symbols_of_file(&self, uri: &str, text: &Text) -> Rc<Vec<Value>> {
        if let Some((known, symbols)) = self.state.borrow().declared_in.get(uri) {
            if known == text {
                return symbols.clone();
            }
        }
        let document = TextDocument::new(uri, json!(0), &text.str);
        let mut symbols: Vec<Value> = Vec::new();
        fn flatten(list: &[Value], container: Option<&str>, uri: &str, symbols: &mut Vec<Value>) {
            for symbol in list {
                // An import's items are the other file's declarations.
                if symbol["kind"] == json!(symbol_kind::MODULE) {
                    continue;
                }
                let mut flat = Map::new();
                flat.insert("name".into(), symbol["name"].clone());
                flat.insert("kind".into(), symbol["kind"].clone());
                flat.insert("location".into(), json!({ "uri": uri, "range": symbol["selectionRange"] }));
                if let Some(container) = container.filter(|c| !c.is_empty()) {
                    flat.insert("containerName".into(), json!(container));
                }
                symbols.push(Value::Object(flat));
                if let Some(children) = symbol.get("children").and_then(Value::as_array) {
                    flatten(children, symbol["name"].as_str(), uri, symbols);
                }
            }
        }
        let analysis = self.analysis_of(uri, text);
        flatten(&Self::declarations_of(text, analysis.as_ref(), &|offset| document.position_at(offset)), None, uri, &mut symbols);
        let symbols = Rc::new(symbols);
        self.state.borrow_mut().declared_in.insert(uri.to_string(), (text.clone(), symbols.clone()));
        symbols
    }

    async fn on_workspace_symbol(&self, params: &Value) -> Value {
        // An open document is read as it is open, also where the files found
        // write its URI another way
        let open: Vec<String> = self.all_documents().iter().map(|d| d.borrow().uri.clone()).collect();
        let key = |uri: &str| path_for(uri).unwrap_or_else(|| uri.to_string());
        let opened: HashSet<String> = open.iter().map(|uri| key(uri)).collect();
        let found = self.workspace_files(false).await.unwrap_or_default();
        let uris: Vec<String> = open.into_iter().chain(found.into_iter().filter(|uri| !opened.contains(&key(uri)))).collect();
        // The letters of the query, in order, in the name (as the editor matches)
        let query = units(&params.get("query").and_then(Value::as_str).unwrap_or("").to_lowercase());
        let matches = |name: &str| {
            let mut at = 0;
            let mut buf = [0u16; 2];
            for ch in name.to_lowercase().chars() {
                let ch = ch.encode_utf16(&mut buf);
                if ch.len() == 1 && query.get(at) == Some(&ch[0]) {
                    at += 1;
                }
            }
            at == query.len()
        };
        let mut results: Vec<Value> = Vec::new();
        for uri in &uris {
            let Ok(Some(text)) = self.text_of(uri).await else { continue };
            for symbol in self.symbols_of_file(uri, &text).iter() {
                if matches(symbol["name"].as_str().unwrap_or("")) {
                    results.push(symbol.clone());
                }
            }
            if results.len() >= 1000 {
                break;
            }
        }
        Value::Array(results)
    }

    // What the compiler inferred, in the lines asked for: the types of names
    // bound with none written, the parameters of literal arguments. Only from
    // an analysis of the text as it is now, where it answers.
    fn on_inlay_hint(&self, params: &Value) -> Value {
        let uri = param_uri(params);
        let Some(document) = self.document(uri) else { return json!([]) };
        let document = document.borrow();
        let Some(analysis) = self.analysis_of(uri, &document.text) else { return json!([]) };
        let from = document.offset_at(params.pointer("/range/start").unwrap_or(&Value::Null));
        let to = document.offset_at(params.pointer("/range/end").unwrap_or(&Value::Null));
        Value::Array(analysis.scoped(|| inlay_hints(&analysis, from, to, &|offset| document.position_at(offset), &|offset| Self::answers_at(&analysis, offset))))
    }

    // The places of the symbol at a position, for the editor to highlight: where
    // it is declared and where it is assigned are writes, the other uses reads.
    // Answered as references are (see onReferences).
    fn on_document_highlight(&self, params: &Value) -> Option<Value> {
        // DocumentHighlightKind
        const READ: u32 = 2;
        const WRITE: u32 = 3;
        let uri = param_uri(params);
        let Some((symbol, analysis)) = self.symbol_at(params) else {
            let field = self.payload_field_at(params).or_else(|| self.clash_at(params))?;
            return Some(Value::Array(field.uses.iter().map(|at| json!({ "range": range_at(&field.analysis.text, *at, field.length), "kind": if *at == field.declared { WRITE } else { READ } })).collect()));
        };
        let symbol = &analysis.meta.symbols[symbol];
        if analysis.recovered.as_ref().is_some_and(|recovered| recovered.unseen_names.contains(&symbol.name)) {
            return None;
        }
        // An assignment's =, not == or a match arm's =>, and each name a set
        // assigns. Only a variable is assigned: a type's name before an = is in
        // an annotation (let p: Point = ...).
        // /^\s*(?:[-+*/%&|^]\|?|<<<?|>>>?)?=(?![=>])/
        let assigned = |after: &[u16]| {
            let at = |i: usize| after.get(i).copied().unwrap_or(0);
            let s = after.iter().take_while(|c| is_space(**c)).count();
            let mut candidates = vec![s];
            if s < after.len() && "-+*/%&|^".encode_utf16().any(|c| c == after[s]) {
                candidates.push(s + 1);
                if at(s + 1) == b'|' as u16 {
                    candidates.push(s + 2);
                }
            }
            for angle in [b'<' as u16, b'>' as u16] {
                if at(s) == angle && at(s + 1) == angle {
                    candidates.push(s + 2);
                    if at(s + 2) == angle {
                        candidates.push(s + 3);
                    }
                }
            }
            candidates.iter().any(|p| *p < after.len() && after[*p] == b'=' as u16 && at(p + 1) != b'=' as u16 && at(p + 1) != b'>' as u16)
        };
        let variable = matches!(symbol.kind, MetaKind::Local | MetaKind::Param | MetaKind::Return | MetaKind::Global);
        let set = if variable { set_targets(&analysis.module) } else { HashSet::new() };
        let lines: Vec<&[u16]> = analysis.text.u.split(|c| *c == b'\n' as u16).collect();
        let highlights = std::iter::once(&symbol.def)
            .chain(symbol.refs.iter())
            .enumerate()
            .map(|(i, key)| {
                let (start, end, location) = Self::location_of(uri, symbol, key);
                let after: &[u16] = lines.get(end.line).map_or(&[], |line| &line[end.character.min(line.len())..]);
                let write = i == 0 || (variable && (assigned(after) || set.contains(&offset_at(&analysis.text, start.line, start.character))));
                json!({ "range": location["range"], "kind": if write { WRITE } else { READ } })
            })
            .collect();
        Some(Value::Array(highlights))
    }

    // The path of each import of another source file opens that file.
    fn on_document_links(&self, params: &Value) -> Value {
        let uri = param_uri(params);
        let Some(document) = self.document(uri) else { return json!([]) };
        let document = document.borrow();
        let text = &document.text;
        let module: Rc<Module> = match self.analysis_of(uri, text) {
            Some(analysis) => analysis.module.clone(),
            None => match parse(&text.str, &ParseOptions::default()).module {
                Some(module) => Rc::new(module),
                None => return json!([]),
            },
        };
        let mut links: Vec<Value> = Vec::new();
        for decl in get_source_imports(&module, true) {
            let Some(open) = text.index_of("\"", decl.span.start as usize) else { continue };
            let Some(close) = text.index_of("\"", open + 1) else { continue };
            if text.slice(open + 1, close) != *decl.module {
                continue;
            }
            let written = if decl.module.ends_with(".ents") { decl.module.to_string() } else { format!("{}.ents", decl.module) };
            let Some(target) = join(uri, &written) else { continue };
            links.push(json!({ "range": range_json(document.position_at(open + 1), document.position_at(close)), "target": target }));
        }
        Value::Array(links)
    }

    fn on_references(&self, params: &Value) -> Option<Value> {
        let uri = param_uri(params);
        let include_declaration = params.pointer("/context/includeDeclaration").is_some_and(|v| v.as_bool().unwrap_or(!v.is_null()));
        let Some((symbol, analysis)) = self.symbol_at(params) else {
            let field = self.payload_field_at(params).or_else(|| self.clash_at(params))?;
            let keys = field.uses.iter().filter(|at| include_declaration || **at != field.declared);
            return Some(Value::Array(keys.map(|at| json!({ "uri": uri, "range": range_at(&field.analysis.text, *at, field.length) })).collect()));
        };
        let symbol = &analysis.meta.symbols[symbol];
        // A use in what was left out, or in a declaration that can differ once
        // that is written again, may not be listed.
        if analysis.recovered.as_ref().is_some_and(|recovered| recovered.unseen_names.contains(&symbol.name)) {
            return None;
        }
        let keys = include_declaration.then_some(&symbol.def).into_iter().chain(symbol.refs.iter());
        Some(Value::Array(keys.map(|key| Self::location_of(uri, symbol, key).2).collect()))
    }

    // -----------------------------------------------------------------------------
    // Semantic Tokens Handler
    // -----------------------------------------------------------------------------

    fn on_semantic_tokens(&self, params: &Value) -> Value {
        let uri = param_uri(params);
        if self.document(uri).is_none() {
            return json!({ "data": [] });
        }
        let Some(cached) = self.state.borrow().analysis_cache.get(uri).cloned() else { return json!({ "data": [] }) };
        let meta = &cached.meta;

        // Collect all tokens first, then sort by position (required by SemanticTokensBuilder)
        struct Token {
            line: usize,
            col: usize,
            len: usize,
            ty: u32,
            modifiers: u32,
        }
        let mut tokens: Vec<Token> = Vec::new();

        // Process all hints from meta - these give us positions and types
        for (key, hint) in &meta.hints {
            let (line, col) = line_col(key);

            // Determine token type and modifiers
            let (token_type, modifiers) = if let Some(symbol) = hint.symbol {
                let Some(symbol) = meta.symbols.get(symbol) else { continue };
                let is_def = symbol.def == *key;
                // Handle parameter-like symbols (param and return) specially
                if symbol.kind == MetaKind::Param || symbol.kind == MetaKind::Return {
                    // 'param' symbols get 'input' modifier, 'return' symbols get 'output' modifier
                    (2, symbol_kind_to_modifiers(symbol.kind, is_def, symbol.kind == MetaKind::Param))
                } else if symbol.kind == MetaKind::Comptime && !meta.types.get(symbol.ty).is_some_and(|t| t.ty.contains("->")) {
                    // A comptime value parameter (comptime n: u32) is a parameter; a
                    // comptime function parameter stands for a function
                    (2, symbol_kind_to_modifiers(MetaKind::Param, is_def, true))
                } else {
                    (symbol_kind_to_token_type(symbol.kind), symbol_kind_to_modifiers(symbol.kind, is_def, false))
                }
            } else if hint.parent_kind == Some(MetaKind::Variant) {
                // A variant of an enum the module does not declare, which has no
                // symbol here, is a variant all the same
                (symbol_kind_to_token_type(MetaKind::Variant), symbol_kind_to_modifiers(MetaKind::Variant, hint.declares, false))
            } else {
                // No symbol - check the type to determine token type
                let type_str = meta.types.get(hint.ty).map_or("", |t| t.ty.as_str());
                if type_str.starts_with('(') && type_str.contains("->") {
                    (1, 0) // function
                } else {
                    // Skip hints without symbols that don't map to a semantic token
                    continue;
                }
            };

            tokens.push(Token { line, col, len: hint.len, ty: token_type, modifiers });
        }

        // Sort by line, then by column
        tokens.sort_by(|a, b| a.line.cmp(&b.line).then(a.col.cmp(&b.col)));

        // SemanticTokensBuilder: each token by how far it is from the one before
        let mut data: Vec<i64> = Vec::with_capacity(tokens.len() * 5);
        let (mut prev_line, mut prev_char) = (0i64, 0i64);
        for token in &tokens {
            let (line, char) = (token.line as i64, token.col as i64);
            let mut push_line = line;
            let mut push_char = char;
            if !data.is_empty() {
                push_line -= prev_line;
                if push_line == 0 {
                    push_char -= prev_char;
                }
            }
            data.extend([push_line, push_char, token.len as i64, token.ty as i64, token.modifiers as i64]);
            prev_line = line;
            prev_char = char;
        }
        // The builder's id: when it was made
        json!({ "resultId": format!("{}", self.host.now() as i64), "data": data })
    }

    // -----------------------------------------------------------------------------
    // Formatting
    // -----------------------------------------------------------------------------

    fn on_document_formatting(&self, params: &Value) -> Value {
        let Some(doc) = self.document(param_uri(params)) else { return json!([]) };
        let doc = doc.borrow();
        let formatted = format_encantis(&doc.text.str);
        if formatted == *doc.text.str {
            return json!([]);
        }
        json!([{ "range": range_json(Position { line: 0, character: 0 }, doc.position_at(doc.text.len())), "newText": formatted }])
    }
}

/// A name that is no symbol of the module, where it is declared and where it
/// is named: a field of an enum's payload, a variant whose name an earlier
/// declaration has
struct Named {
    declared: usize,
    uses: Vec<usize>,
    length: usize,
    analysis: Rc<Analysis>,
    field: Option<encantis_compiler::types::ResolvedField>,
}

// Whether a text names a module in a string: /"[^"]*\bNAME(?:\.ents)?"/
fn names_module(text: &Text, name: &str) -> bool {
    let u = &text.u[..];
    let name = units(name);
    let quote = b'"' as u16;
    let word = is_word;
    let mut open = 0;
    while let Some(q) = u[open..].iter().position(|c| *c == quote).map(|i| i + open) {
        open = q + 1;
        let Some(close) = u[open..].iter().position(|c| *c == quote).map(|i| i + open) else { break };
        let content = &u[open..close];
        for written in [&name[..], &[&name[..], &units(".ents")[..]].concat()[..]] {
            if written.is_empty() || !content.ends_with(written) {
                continue;
            }
            let start = open + content.len() - written.len();
            // \b: one of the two around it is a word character, and not both
            let before = word(u[start - 1]);
            let first = name.first().is_some_and(|c| word(*c));
            if before != first {
                return true;
            }
        }
    }
    false
}

impl Analysis {
    /// Runs what asks the editor's questions of this analysis with its
    /// tables kept (see `instances::cached_with`)
    pub fn scoped<R>(&self, run: impl FnOnce() -> R) -> R {
        instances::cached_with(&self.cache, &self.module, self.check(), run)
    }
}
