//! The parser: the port of `packages/compiler/parser.ts`, with the grammar
//! (`encantis-grammar.ohm`, here `grammar.rs`) and the semantic actions
//! (`encantis-actions.ts`, here `actions.rs`).
//!
//! The grammar is run by two matchers. `ohm.rs` is the port of Ohm's, and
//! says what a syntax error says. `fast.rs` matches a text that parses, some
//! fifty times faster, into the tree the actions read; it is tried first, and
//! `ohm.rs` only where it gives nothing. `examples/parse_bench.rs` times the
//! parser alone, and `crates/tools/parser-oracle.ts` compares its results
//! with the TypeScript parser's.
//!
//! Offsets are UTF-16 code unit offsets into the source, as in TypeScript.

mod actions;
mod fast;
pub mod grammar;
pub mod ohm;
mod regex;

use crate::ast::{Module, Span};

pub use actions::{Framings, Node, PatternWithType, PostfixOp};
use actions::Thrown;
use grammar::Rule;
use regex::Regex;

#[derive(Clone, Debug, Default)]
pub struct ParseOptions {
    pub file_path: Option<String>,
    /// Grammar rule to start parsing from (default: `Module`)
    pub start_rule: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParseError {
    pub message: String,
    pub short_message: String,
    pub span: Span,
    pub expected: Vec<String>,
}

/// `module` is the module, when the start rule is `Module` (the default);
/// `node` is what any other start rule gives. TypeScript has both in `module`.
#[derive(Debug, Default)]
pub struct ParseResult {
    pub module: Option<Module>,
    pub node: Option<Node>,
    pub errors: Vec<ParseError>,
}

impl ParseResult {
    fn failed(error: ParseError) -> ParseResult {
        ParseResult { module: None, node: None, errors: vec![error] }
    }
}

fn units(s: &str) -> Vec<u16> {
    // Nearly every source is ASCII, where a code unit is a byte.
    if s.is_ascii() {
        return s.bytes().map(u16::from).collect();
    }
    s.encode_utf16().collect()
}

fn text(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

fn index_of(source: &[u16], unit: u8, from: usize) -> Option<usize> {
    if from >= source.len() {
        return None;
    }
    source[from..].iter().position(|u| *u == unit as u16).map(|i| i + from)
}

fn starts_with(source: &[u16], at: usize, s: &str) -> bool {
    s.encode_utf16().enumerate().all(|(i, unit)| source.get(at + i) == Some(&unit))
}

fn is(source: &[u16], at: usize, c: u8) -> bool {
    source.get(at) == Some(&(c as u16))
}

/// Parse Encantis source code into an AST.
///
/// Returns the module (if successful) and any errors.
pub fn parse(source: &str, options: &ParseOptions) -> ParseResult {
    parse_with(source, options, true)
}

// `fast` is whether fast.rs is tried before ohm.rs: the result is the same.
fn parse_with(source: &str, options: &ParseOptions, fast: bool) -> ParseResult {
    // The text the actions read names and numbers from, where its bytes are
    // the code units the matcher reads (ASCII, and no line blanked out)
    let written = (source.is_ascii() && !source.starts_with("#!")).then_some(source);
    let mut source = units(source);

    // Blank out shebang line to preserve byte offsets
    if starts_with(&source, 0, "#!") {
        let newline = index_of(&source, b'\n', 0).unwrap_or(source.len());
        for unit in &mut source[..newline] {
            *unit = b' ' as u16;
        }
    }
    let source = &source[..];

    // The parser nests a call for each level, and the stack it has is not
    // without end: deeper than the limit is an error before it is parsed.
    if let Some(deep) = too_deep(source) {
        return ParseResult::failed(nesting_error(source, Some(deep)));
    }

    let start_rule = options.start_rule.as_deref().unwrap_or("Module");
    let Some(start) = Rule::named(start_rule) else {
        // Ohm throws this, and parse() lets it through.
        let message = format!("Rule {start_rule} is not declared in grammar Encantis");
        return ParseResult::failed(ParseError {
            message: message.clone(),
            short_message: message,
            span: Span::new(0, 0),
            expected: Vec::new(),
        });
    };

    // A text that parses is matched by fast.rs, which gives the tree Ohm's
    // matcher gives and nothing where that one fails: what a syntax error
    // says is Ohm's own two passes (ohm.rs). An error of the actions
    // themselves names the nodes it was met under, and fast.rs leaves some
    // out of its tree, so that one is found again in the tree of ohm.rs.
    let ast = match fast.then(|| fast::match_input(source, start)).flatten() {
        Some(mut tree) => match actions::to_ast(source, written, &mut tree) {
            Err(Thrown::Error(_)) => None,
            ast => Some(ast),
        },
        None => None,
    };
    let ast = match ast {
        Some(ast) => ast,
        None => match ohm::match_input(source, start) {
            // Parse successful - convert to AST
            Ok(cst) => actions::to_ast(source, written, &mut fast::Tree::from_cst(&cst)),
            // Extract error information from the failed match
            Err(failure) => return ParseResult::failed(extract_error(&failure, source)),
        },
    };

    match ast {
        Ok(Node::Module(module)) => ParseResult { module: Some(*module), node: None, errors: Vec::new() },
        Ok(node) => ParseResult { module: None, node: Some(node), errors: Vec::new() },
        // A literal the grammar accepts but the language does not ('').
        Err(Thrown::Literal { message, span }) => {
            let (line, col) = line_and_column(source, span.start as usize);
            ParseResult::failed(ParseError {
                message: format!("Line {line}, col {col}: {message}"),
                short_message: message,
                span,
                expected: Vec::new(),
            })
        }
        // Semantic action error (shouldn't happen with correct grammar)
        Err(Thrown::Error(message)) => ParseResult::failed(ParseError {
            message: format!("Internal parser error: {message}"),
            short_message: "Internal error".into(),
            span: Span::new(0, 0),
            expected: Vec::new(),
        }),
    }
}

/// How deep brackets and prefixes may nest: ((( and [[[, and also *[]?*u8 or
/// - - x, which parse as deep as brackets do though nothing closes them.
pub const MAX_NESTING: usize = 128;

// With no offset it is TypeScript's error for a stack that ran out while
// parsing (a RangeError), which nothing here raises: see MAX_NESTING.
fn nesting_error(source: &[u16], offset: Option<usize>) -> ParseError {
    let at = offset.unwrap_or(0);
    let (line, col) = line_and_column(source, at);
    let what = match offset {
        None => "nested too deeply to parse".to_string(),
        Some(_) => format!("nested more than {MAX_NESTING} deep"),
    };
    ParseError {
        message: format!(
            "Line {line}, col {col}: {what}: brackets, and prefixes such as -, * and [], nest {MAX_NESTING} deep at most"
        ),
        short_message: what,
        span: Span::new(at as u64, at as u64 + 1),
        expected: Vec::new(),
    }
}

/// Where the source first nests more than MAX_NESTING deep, if it does.
fn too_deep(source: &[u16]) -> Option<usize> {
    nesting_of(source, Some(MAX_NESTING)).over
}

pub struct Nesting {
    pub deepest: usize,
    pub over: Option<usize>,
}

/// How deep the source nests, as the parser nests calls: a level for each open
/// bracket, and for each prefix before an operand that is still to come (`-`,
/// `*`, `?`, `&`, `mut`, and `[]`, `[*]`, `[4]` where no value stands before
/// it). A run of prefixes ends at its operand; one before a bracket lasts as
/// long as the bracket does. `over` is where it first goes deeper than `limit`.
pub fn nesting(source: &str, limit: Option<usize>) -> Nesting {
    nesting_of(&units(source), limit)
}

struct NestingState<'a> {
    source: &'a [u16],
    limit: Option<usize>,
    // For each open bracket: the levels outside it, and whether it is the ${ of
    // a template literal, whose } goes back to the template's text.
    open: Vec<(usize, bool)>,
    levels: usize,
    run: usize,
    after_operand: bool,
    deepest: usize,
    over: Option<usize>,
}

impl NestingState<'_> {
    fn reach(&mut self, depth: usize, at: usize) {
        self.deepest = self.deepest.max(depth);
        if self.limit.is_some_and(|limit| depth > limit) && self.over.is_none() {
            self.over = Some(at);
        }
    }
    fn operand(&mut self) {
        self.run = 0;
        self.after_operand = true;
    }
    fn prefix(&mut self, at: usize) {
        self.run += 1;
        self.after_operand = false;
        self.reach(self.levels + self.run, at);
    }
    fn open_bracket(&mut self, at: usize, template: bool) {
        self.open.push((self.levels, template));
        self.levels += self.run + 1;
        self.run = 0;
        self.after_operand = false;
        self.reach(self.levels, at);
    }
    // The text of a template literal from `i`: to its end, or into a ${
    fn template_text(&mut self, from: usize) -> usize {
        let source = self.source;
        let mut i = from;
        while i < source.len() {
            if is(source, i, b'\\') {
                i += 2;
            } else if is(source, i, b'`') {
                self.operand();
                return i + 1;
            } else if is(source, i, b'$') && is(source, i + 1, b'{') {
                self.open_bracket(i, true);
                return i + 2;
            } else {
                i += 1;
            }
        }
        i
    }
}

fn ascii(unit: u16) -> Option<u8> {
    if unit < 128 {
        Some(unit as u8)
    } else {
        None
    }
}

// /^\[(\*|[0-9x_!?]*)\]/ at `i`, within the 64 units after it
fn bracket_prefix(source: &[u16], i: usize) -> bool {
    let slice = &source[i..source.len().min(i + 64)];
    if slice.first() != Some(&(b'[' as u16)) {
        return false;
    }
    if slice.get(1) == Some(&(b'*' as u16)) && slice.get(2) == Some(&(b']' as u16)) {
        return true;
    }
    let mut j = 1;
    while slice.get(j).is_some_and(|u| ascii(*u).is_some_and(|c| c.is_ascii_digit() || matches!(c, b'x' | b'_' | b'!' | b'?'))) {
        j += 1;
    }
    slice.get(j) == Some(&(b']' as u16))
}

fn nesting_of(source: &[u16], limit: Option<usize>) -> Nesting {
    let mut s = NestingState { source, limit, open: Vec::new(), levels: 0, run: 0, after_operand: false, deepest: 0, over: None };
    let mut i = 0;
    while i < source.len() && s.over.is_none() {
        let unit = source[i];
        let c = ascii(unit).unwrap_or(0);
        if c == b'/' && is(source, i + 1, b'/') {
            while i < source.len() && !is(source, i, b'\n') {
                i += 1;
            }
        } else if c == b'/' && is(source, i + 1, b'*') {
            i = match find(source, "*/", i + 2) {
                None => source.len(),
                Some(end) => end + 2,
            };
        } else if c == b'"' || c == b'\'' {
            i += 1;
            while i < source.len() && source[i] != unit {
                i += if is(source, i, b'\\') { 2 } else { 1 };
            }
            i += 1;
            s.operand();
        } else if c == b'`' {
            i = s.template_text(i + 1);
        } else if c.is_ascii_alphanumeric() || c == b'_' {
            let mut j = i + 1;
            while j < source.len() && ascii(source[j]).is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-') {
                j += 1;
            }
            if j - i == 3 && starts_with(source, i, "mut") {
                s.prefix(i);
            } else {
                s.operand();
            }
            i = j;
        } else if c == b'[' && !s.after_operand && bracket_prefix(source, i) {
            s.prefix(i);
            // source.indexOf(']', i) + 1
            i = index_of(source, b']', i).map_or(0, |end| end + 1);
        } else if c == b'(' || c == b'{' || c == b'[' {
            s.open_bracket(i, false);
            i += 1;
        } else if c == b')' || c == b']' || c == b'}' {
            let was = s.open.pop();
            s.levels = was.map_or(0, |(levels, _)| levels);
            s.operand();
            i = if was.is_some_and(|(_, template)| template) { s.template_text(i + 1) } else { i + 1 };
        } else if !s.after_operand && matches!(c, b'-' | b'~' | b'!' | b'&' | b'*' | b'?' | b'^') {
            s.prefix(i);
            i += 1;
        } else {
            if !regex::is_space(unit) {
                s.run = 0;
                s.after_operand = false;
            }
            i += 1;
        }
    }
    Nesting { deepest: s.deepest, over: s.over }
}

// source.indexOf(needle, from)
fn find(source: &[u16], needle: &str, from: usize) -> Option<usize> {
    let needle = units(needle);
    if from > source.len() {
        return None;
    }
    (from..=source.len().saturating_sub(needle.len())).find(|&i| source[i..].starts_with(&needle))
}

/// Extract error information from a failed match.
fn extract_error(failure: &ohm::MatchFailure, source: &[u16]) -> ParseError {
    let pos = failure.rightmost_failure_position;
    let expected_text = &failure.expected_text;
    let expected: Vec<String> =
        expected_text.split('\n').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();

    // A body left open, which takes in the functions after it as nested ones,
    // is reported where the first of them is, as a missing }.
    if let Some((at, opened)) = unclosed_body(source, pos) {
        let sentence = format!("Expected \"}}\": the body that starts at line {opened} does not end before this declaration");
        let (line, col) = line_and_column(source, at);
        return ParseError {
            message: format!("Line {line}, col {col}:\n{}\n{sentence}", excerpt(source, at)),
            short_message: sentence,
            span: Span::new(at as u64, at as u64 + 1),
            expected: vec!["\"}\"".to_string()],
        };
    }

    // Function syntax Encantis does not have gets a sentence saying what is
    // written instead, in place of the list of what was expected.
    if let Some(sentence) = unsupported_function_syntax(source, pos, expected_text) {
        let mut lines: Vec<&str> = failure.message.split('\n').collect();
        match lines.iter().rposition(|line| line.starts_with("Expected")) {
            Some(last) => {
                lines.truncate(last);
                lines.push(sentence);
            }
            None => lines.push(sentence),
        }
        return ParseError {
            message: lines.join("\n"),
            short_message: sentence.to_string(),
            span: Span::new(pos as u64, pos as u64 + 1),
            expected,
        };
    }

    ParseError {
        message: failure.message.clone(),
        short_message: failure.short_message.clone(),
        span: Span::new(pos as u64, pos as u64 + 1),
        expected,
    }
}

pub const NO_LAMBDAS: &str = "there are no lambdas: declare a nested function, func name(x: T) -> R => ..., before this statement, and call it or pass its name";
pub const FN_IS_FUNC: &str = "a function is declared with func: func name(x: T) -> R { ... }";
pub const FUNC_NOT_A_VALUE: &str = "a function is not a value: declare it as a statement, func name(x: T) -> R => ..., and call it or pass its name";
pub const EXPORT_IN_BODY: &str = "export is written at module level: a function declared in a body cannot be exported";

// A lambda's parameter list: |x|, |a, b|, |x: u32| (P1 of the reference's
// list of syntax errors for function syntax)
const BAR_PARAMS: &str = r"^\|\s*[a-z_]\w*(\s*:\s*[^|,\n]+)?(\s*,\s*[a-z_]\w*(\s*:\s*[^|,\n]+)?)*\s*\|";
// `fn` as the first token of a statement or an item, or after ( or ,
// followed by a parameter list or a name and one (P4)
const FN_DECL: &str = r"(^|[{;(,])\s*\bfn(\(|\s+[A-Za-z_][\w-]*\()";
// A function named fn, which P4 leaves alone
const DECLARES_FN: &str = r"(^|[^\w-])func\s+fn\s*\(";
// `export` before a function, with or without its name (P6)
const EXPORT_FUNC: &str = r#"^export(\s+"(?:[^"\\\n]|\\.)*")?\s+(inline\s+)?func(?![\w-])"#;
// A keyword that starts a declaration, which the missing-} rule looks for at
// the start of the line where the error is
const DECLARATION_START: &str = r"^(func|inline|export|import|global|type|def|data|memory|enum|test)(?![\w-])";
// What a line inside an open body starts with, at its first character, that
// the missing-} rule takes as a function of the module
const FUNCTION_START: &str = r"^(func|inline|export)(?![\w-])";

// Where a syntax error at `pos` comes from a body that is not closed (the
// reference's rule 0 of the syntax errors for function syntax): `pos` is at
// the end of the input, or at the first character of a line that starts
// with a declaration keyword, and a line at or before it starts, at its
// first character, with func, inline or export inside a { not closed before
// it. Braces are counted outside comments, strings and the text of template
// literals. Gives the first such line's offset and the line of the
// outermost { open there.
fn unclosed_body(source: &[u16], pos: usize) -> Option<(usize, usize)> {
    let rest = &source[pos.min(source.len())..];
    let at_line_start = pos == 0 || is(source, pos - 1, b'\n');
    if !rest.iter().all(|u| regex::is_space(*u)) && !(at_line_start && Regex::new(DECLARATION_START).test(rest)) {
        return None;
    }
    let function_start = Regex::new(FUNCTION_START);
    let mut open: Vec<(usize, bool)> = Vec::new();
    let mut i = 0;
    // The text of a template literal from `i`, to its end or into a ${
    fn template_text(source: &[u16], open: &mut Vec<(usize, bool)>, from: usize) -> usize {
        let mut k = from;
        while k < source.len() {
            if is(source, k, b'\\') {
                k += 2;
            } else if is(source, k, b'`') {
                return k + 1;
            } else if is(source, k, b'$') && is(source, k + 1, b'{') {
                open.push((k, true));
                return k + 2;
            } else {
                k += 1;
            }
        }
        k
    }
    let line_of = |at: usize| source[..at].iter().filter(|u| **u == b'\n' as u16).count() + 1;
    while i <= pos && i < source.len() {
        if (i == 0 || is(source, i - 1, b'\n'))
            && open.iter().any(|(_, template)| !template)
            && function_start.test(&source[i..source.len().min(i + 8)])
        {
            let outer = open.iter().find(|(_, template)| !template).unwrap();
            return Some((i, line_of(outer.0)));
        }
        let unit = source[i];
        let c = ascii(unit).unwrap_or(0);
        if c == b'/' && is(source, i + 1, b'/') {
            while i < source.len() && !is(source, i, b'\n') {
                i += 1;
            }
        } else if c == b'/' && is(source, i + 1, b'*') {
            i = match find(source, "*/", i + 2) {
                None => source.len(),
                Some(end) => end + 2,
            };
        } else if c == b'"' || c == b'\'' {
            i += 1;
            while i < source.len() && source[i] != unit && !is(source, i, b'\n') {
                i += if is(source, i, b'\\') { 2 } else { 1 };
            }
            i += 1;
        } else if c == b'`' {
            i = template_text(source, &mut open, i + 1);
        } else if c == b'{' {
            open.push((i, false));
            i += 1;
        } else if c == b'}' {
            let was = open.pop();
            i = if was.is_some_and(|(_, template)| template) { template_text(source, &mut open, i + 1) } else { i + 1 };
        } else {
            i += 1;
        }
    }
    None
}

// The line and column (from 1) of an offset
fn line_and_column(source: &[u16], at: usize) -> (usize, usize) {
    let before = &source[..at.min(source.len())];
    let line = before.iter().filter(|u| **u == b'\n' as u16).count() + 1;
    let line_start = before.iter().rposition(|u| *u == b'\n' as u16).map_or(0, |i| i + 1);
    (line, at - line_start + 1)
}

// The lines around an offset, with a caret under it, as the parser shows them
fn excerpt(source: &[u16], at: usize) -> String {
    let lines: Vec<&[u16]> = source.split(|u| *u == b'\n' as u16).collect();
    let (line, col) = line_and_column(source, at);
    let shown: Vec<usize> = [line.wrapping_sub(1), line, line + 1].into_iter().filter(|n| *n >= 1 && *n <= lines.len()).collect();
    let width = shown.iter().max().map_or(0, |n| n.to_string().len());
    let mut out: Vec<String> = Vec::new();
    for n in shown {
        out.push(format!("{}{n:>width$} | {}", if n == line { "> " } else { "  " }, text(lines[n - 1])));
        if n == line {
            out.push(format!("{}^", " ".repeat(2 + width + 3 + col - 1)));
        }
    }
    out.join("\n")
}

// The sentence for a syntax error at `pos` that is function syntax Encantis
// does not have, tried in the order P4, P1, P2, P3, P5, P6; None for any
// other syntax error, which keeps the parser's list. Each rule is on the
// tokens at or before `pos`, so a program that parses never reaches one.
fn unsupported_function_syntax(source: &[u16], pos: usize, expected: &str) -> Option<&'static str> {
    // source.lastIndexOf('\n', pos - 1) + 1: a negative position is 0
    let line_start = if pos == 0 {
        if is(source, 0, b'\n') { 1 } else { 0 }
    } else {
        source[..pos.min(source.len())].iter().rposition(|u| *u == b'\n' as u16).map_or(0, |i| i + 1)
    };
    let line_end = index_of(source, b'\n', pos).unwrap_or(source.len());
    let line = if line_start <= line_end { &source[line_start..line_end] } else { &source[0..0] };
    // P4: fn twice(x: u32) ..., xs.any(fn(x) { ... }). At module level the
    // parser fails at the `fn` itself. Not in a file that declares a function
    // named fn, where fn(x) is a call of it.
    if !Regex::new(DECLARES_FN).test(source) {
        for m in Regex::new(FN_DECL).match_all(line) {
            // m[0].indexOf('fn', m[1].length)
            let from = m.start + m.groups[0].map_or(0, |(start, end)| end - start);
            let Some(fn_in_line) = find(&line[..m.end], "fn", from) else { continue };
            let fn_at = line_start + fn_in_line;
            if fn_at <= pos {
                return Some(FN_IS_FUNC);
            }
        }
    }
    let here = &source[pos.min(source.len())..];
    let arrow_expected = expected.contains("\"=>\"");
    // P1: |x| x > n, || true
    if !arrow_expected && (starts_with(here, 0, "||") || Regex::new(BAR_PARAMS).test(here)) {
        return Some(NO_LAMBDAS);
    }
    // P2: (x) => ..., x => ...
    if starts_with(here, 0, "=>") {
        let mut end = pos.min(source.len());
        while end > 0 && regex::is_space(source[end - 1]) {
            end -= 1;
        }
        let before = &source[..end];
        if Regex::new(r"(\)|[A-Za-z_][\w-]*)$").test(before) && !Regex::new(r"(^|[^\w-])\d[\w-]*$").test(before) {
            return Some(NO_LAMBDAS);
        }
    }
    // P3: the > of -> where a - was read as a minus: (x: u32) -> u32 => ...
    if is(source, pos, b'>') && pos > 0 && is(source, pos - 1, b'-') {
        return Some(NO_LAMBDAS);
    }
    // P5: func where an expression is wanted
    if Regex::new(r"^func(?![\w-])").test(here) {
        return Some(FUNC_NOT_A_VALUE);
    }
    // P6: export of a function inside a body or a test, where a } is expected
    if Regex::new(EXPORT_FUNC).test(here) && expected.contains("\"}\"") {
        return Some(EXPORT_IN_BODY);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast_json::{module_to_json, node_to_json};
    use std::path::Path;

    fn sources(dir: &Path, into: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, into);
            } else if path.extension().is_some_and(|e| e == "ents") {
                into.extend(std::fs::read_to_string(&path));
            }
        }
    }

    fn same(source: &str, options: &ParseOptions) {
        let (fast, slow) = (parse_with(source, options, true), parse_with(source, options, false));
        assert_eq!(fast.errors, slow.errors, "{source}");
        assert_eq!(fast.module.as_ref().map(module_to_json), slow.module.as_ref().map(module_to_json), "{source}");
        assert_eq!(fast.node.as_ref().map(node_to_json), slow.node.as_ref().map(node_to_json), "{source}");
    }

    // fast.rs and ohm.rs give the actions the same to read: every example,
    // whole and cut short where it stops parsing, is the same module or the
    // same error either way.
    #[test]
    fn both_matchers_give_the_same() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut all = Vec::new();
        sources(&root.join("examples"), &mut all);
        sources(&root.join("lib"), &mut all);
        assert!(!all.is_empty());
        let options = ParseOptions::default();
        for source in &all {
            same(source, &options);
            let cut = source.char_indices().map(|(i, _)| i).nth(source.chars().count() * 2 / 3).unwrap_or(0);
            same(&source[..cut], &options);
        }
        // From other rules, where the root is a rule fast.rs leaves out of
        // its tree, or one whose node it does not build the inside of
        for (rule, source) in [("Expr", " 1 + 2 * f(x)[3].y "), ("Statement", "let a = 1 "), ("Type", "*mut [4]u8"), ("keyword", "if"), ("ident", "abc"), ("OrExpr_or", "a || b"), ("hexByte", "ab")] {
            same(source, &ParseOptions { file_path: None, start_rule: Some(rule.to_string()) });
        }
    }
}
