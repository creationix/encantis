//! The formatter: the port of `packages/compiler/formatter.ts`.
//!
//! The source is gone through character by character (TypeScript: by UTF-16
//! code unit). The two differ only for a character outside the basic plane
//! that stands in code, outside a string and a comment, which no source that
//! parses has: TypeScript takes its two halves for two operators and puts a
//! space between them (`crates/DIVERGENCES.md`). What is measured in code
//! units in TypeScript and decides an answer, the size of a grammar probe and
//! the offsets the grammar gives, is measured in code units here too.

use crate::hash::{HashMap, HashSet};
use crate::parser::grammar::Rule;
use crate::parser::ohm::{self, Cst};
use crate::parser::{nesting, MAX_NESTING};

// formatter.ts:4 (`collectAssertions`): where the keyword of each AssertStmt
// starts, the ones nested in its expression too
fn collect_assertions(node: &Cst, offsets: &mut HashSet<usize>) {
    if node.rule() == Some(Rule::AssertStmt) {
        // AssertStmt(keyword, expr)
        let mut children = node.children.iter();
        if let Some(keyword) = children.next() {
            offsets.insert(keyword.start);
        }
        for expr in children {
            collect_assertions(expr, offsets);
        }
        return;
    }
    // _nonterminal, _iter
    for child in &node.children {
        collect_assertions(child, offsets);
    }
}

// Formatting is synchronous in the language server. Bound both the size of
// a grammar probe and the total work across unrelated or broken blocks.
const MAX_ASSERTION_PROBE_CHARS: usize = 2048;
const ASSERTION_PROBE_BUDGET: usize = 4096;

// formatter.ts:23. The offsets are characters of `text`. TypeScript catches
// the RangeError of a stack that ran out; here the nesting limit is what
// keeps the match within the stack, as it is for the parser.
fn block_assertion_starts(text: &[char]) -> Option<HashSet<usize>> {
    let written: String = text.iter().collect();
    if nesting(&written, Some(MAX_NESTING)).over.is_some() {
        return None;
    }
    let units: Vec<u16> = written.encode_utf16().collect();
    // grammar.match(text, 'TestBlock'): a failed match is all that is asked,
    // not what was expected where it failed (ohm::match_input's second pass)
    let mut memo_table = ohm::MemoTable::new(&units);
    let cst = ohm::MatchState::new(&units, &mut memo_table, Rule::TestBlock, None).get_match_result().cst?;
    let mut offsets = HashSet::default();
    collect_assertions(&cst, &mut offsets);
    if units.len() == text.len() {
        return Some(offsets);
    }
    // The grammar's offsets are UTF-16 code units: the character each starts
    let mut char_at: Vec<usize> = Vec::with_capacity(units.len() + 1);
    for (index, c) in text.iter().enumerate() {
        for _ in 0..c.len_utf16() {
            char_at.push(index);
        }
    }
    char_at.push(text.len());
    Some(offsets.into_iter().filter_map(|unit| char_at.get(unit).copied()).collect())
}

// What JavaScript's trim() takes off, and what \s matches: its white space and
// line terminators
fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

// What the . of a regular expression does not match
fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn trim_start(s: &[char]) -> &[char] {
    let from = s.iter().position(|c| !is_js_space(*c)).unwrap_or(s.len());
    &s[from..]
}

fn trim_end(s: &[char]) -> &[char] {
    let to = s.iter().rposition(|c| !is_js_space(*c)).map_or(0, |i| i + 1);
    &s[..to]
}

fn trim(s: &[char]) -> &[char] {
    trim_end(trim_start(s))
}

// `s[i]`, where a place past the end is undefined
fn at(s: &[char], i: usize) -> Option<char> {
    s.get(i).copied()
}

fn text(s: &[char]) -> String {
    s.iter().collect()
}

// s.startsWith(word, i)
fn starts_with_at(s: &[char], i: usize, word: &str) -> bool {
    (i..).zip(word.chars()).all(|(j, c)| at(s, j) == Some(c))
}

// s.indexOf(word, from)
fn index_of(s: &[char], word: &str, from: usize) -> Option<usize> {
    (from..s.len()).find(|&i| starts_with_at(s, i, word))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TokKind {
    Word,
    Num,
    Str,
    Op,
    Open,
    Close,
    Comma,
    Colon,
    Semi,
    Dot,
    Comment,
}

#[derive(Clone, Debug)]
struct Tok {
    kind: TokKind,
    text: String,
    // For a comment after code, the spaces written before it
    gap: Option<usize>,
    // For the word `assert`, where it is in the source
    assert_position: Option<usize>,
    // For an operator of one character, where it is in the line
    operator_index: Option<usize>,
}

fn tok(kind: TokKind, text: impl Into<String>) -> Tok {
    Tok { kind, text: text.into(), gap: None, assert_position: None, operator_index: None }
}

const KEYWORDS: &[&str] = &[
    "if", "elif", "else", "while", "for", "in", "loop", "match",
    "break", "continue", "return", "when",
    "func", "let", "set", "global", "data", "def", "type", "enum",
    "import", "export", "memory", "inline", "mut",
    "as", "true", "false", "int", "float", "sizeof", "comptime",
];

const FOUR_OPS: &[&str] = &["<<<=", ">>>="];
const THREE_OPS: &[&str] = &["<<<", ">>>", "<<=", ">>="];
const TWO_OPS: &[&str] = &["==", "!=", "<=", ">=", "+=", "-=", "*=", "/=", "%=", "^=", "|=", "&=", "<<", ">>", "->", "=>", "??", "||", "&&", ".*"];

fn is_keyword(word: &str) -> bool {
    KEYWORDS.contains(&word)
}

// TWO_OPS.has(L.text + R.text[0])
fn joins_into_two_op(l: &str, r: &str) -> bool {
    let mut both = l.to_string();
    both.extend(r.chars().next());
    TWO_OPS.contains(&both.as_str())
}

// [a-zA-Z_]
fn word_start(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
}

// [a-zA-Z0-9_]
fn word_part(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

// [0-9]
fn digit(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_digit())
}

// /^([0-9?!_]+(?:x[0-9?!_]+)*|\*)\]/ on what follows a `[`: the length of
// what the group matched
fn sizes_then_close(rest: &[char]) -> Option<usize> {
    let size = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit() || c == '?' || c == '!' || c == '_');
    let mut j = 0;
    while size(at(rest, j)) {
        j += 1;
    }
    if j > 0 {
        while at(rest, j) == Some('x') && size(at(rest, j + 1)) {
            j += 1;
            while size(at(rest, j)) {
                j += 1;
            }
        }
        if at(rest, j) == Some(']') {
            return Some(j);
        }
        return None;
    }
    if at(rest, 0) == Some('*') && at(rest, 1) == Some(']') {
        return Some(1);
    }
    None
}

// formatter.ts:362. `line_start` is where the line starts in the source.
fn tokenize_line(line: &[char], line_start: usize, resume_block_comments: bool) -> Vec<Tok> {
    let mut tokens: Vec<Tok> = Vec::new();
    let mut j = 0;

    fn scan_string(line: &[char], j: &mut usize, tokens: &mut Vec<Tok>, q: char) {
        let start = *j;
        *j += 1;
        while *j < line.len() && line[*j] != q {
            if line[*j] == '\\' {
                *j += 1;
            }
            *j += 1;
        }
        if *j < line.len() {
            *j += 1;
        }
        tokens.push(tok(TokKind::Str, text(&line[start..(*j).min(line.len())])));
    }

    while j < line.len() {
        if line[j] == ' ' || line[j] == '\t' {
            j += 1;
            continue;
        }

        if line[j] == '/' && at(line, j + 1) == Some('/') {
            let gap = j - trim_end(&line[..j]).len();
            tokens.push(Tok { gap: Some(gap), ..tok(TokKind::Comment, text(&line[j..])) });
            break;
        }
        if line[j] == '/' && at(line, j + 1) == Some('*') {
            let end = index_of(line, "*/", j + 2);
            if let (Some(end), true) = (end, resume_block_comments) {
                tokens.push(tok(TokKind::Comment, text(&line[j..end + 2])));
                j = end + 2;
                continue;
            }
            tokens.push(tok(TokKind::Comment, text(&line[j..])));
            break;
        }
        if line[j] == '"' || line[j] == '\'' {
            let q = line[j];
            scan_string(line, &mut j, &mut tokens, q);
            continue;
        }
        // x"48 65" (hex bytes) and b"SGk=" (base64): the prefix is part of the string
        if (line[j] == 'x' || line[j] == 'b') && at(line, j + 1) == Some('"') {
            let start = j;
            j += 2;
            while j < line.len() && line[j] != '"' {
                j += 1;
            }
            if j < line.len() {
                j += 1;
            }
            tokens.push(tok(TokKind::Str, text(&line[start..j])));
            continue;
        }
        if line[j] == '`' {
            let start = j;
            j += 1;
            while j < line.len() && line[j] != '`' {
                if line[j] == '\\' {
                    j += 2;
                    continue;
                }
                if line[j] == '$' && at(line, j + 1) == Some('{') {
                    j += 2;
                    let mut braces = 1;
                    while j < line.len() && braces > 0 {
                        if line[j] == '"' || line[j] == '\'' {
                            let q = line[j];
                            j += 1;
                            while j < line.len() && line[j] != q {
                                if line[j] == '\\' {
                                    j += 1;
                                }
                                j += 1;
                            }
                            if j < line.len() {
                                j += 1;
                            }
                            continue;
                        }
                        if line[j] == '{' {
                            braces += 1;
                        } else if line[j] == '}' {
                            braces -= 1;
                        }
                        if braces > 0 {
                            j += 1;
                        }
                    }
                    if j < line.len() {
                        j += 1;
                    }
                    continue;
                }
                j += 1;
            }
            if j < line.len() {
                j += 1;
            }
            tokens.push(tok(TokKind::Str, text(&line[start..j.min(line.len())])));
            continue;
        }

        if line[j] == '(' {
            tokens.push(tok(TokKind::Open, "("));
            j += 1;
            continue;
        }
        if line[j] == '[' {
            let rest = &line[j + 1..];
            if let Some(len) = sizes_then_close(rest) {
                tokens.push(tok(TokKind::Open, "["));
                tokens.push(tok(TokKind::Num, text(&rest[..len])));
                tokens.push(tok(TokKind::Close, "]"));
                j += 1 + len + 1;
                continue;
            }
            tokens.push(tok(TokKind::Open, "["));
            j += 1;
            continue;
        }
        if line[j] == '{' {
            tokens.push(tok(TokKind::Open, "{"));
            j += 1;
            continue;
        }
        if line[j] == ')' || line[j] == ']' {
            tokens.push(tok(TokKind::Close, line[j]));
            j += 1;
            continue;
        }
        if line[j] == '}' {
            tokens.push(tok(TokKind::Close, "}"));
            j += 1;
            continue;
        }

        if line[j] == ',' {
            tokens.push(tok(TokKind::Comma, ","));
            j += 1;
            continue;
        }
        if line[j] == ';' {
            tokens.push(tok(TokKind::Semi, ";"));
            j += 1;
            continue;
        }
        if line[j] == ':' {
            tokens.push(tok(TokKind::Colon, ":"));
            j += 1;
            continue;
        }
        if line[j] == '.' && at(line, j + 1) != Some('*') {
            tokens.push(tok(TokKind::Dot, "."));
            j += 1;
            continue;
        }

        if word_start(at(line, j)) {
            let start = j;
            while j < line.len() && word_part(at(line, j)) {
                j += 1;
            }
            // A ranged type is one word: u32#16, u32#n, and u32# before the
            // parenthesis of u32#(n + 1).
            let unsigned = matches!(text(&line[start..j]).as_str(), "u8" | "u16" | "u32" | "u64" | "u128" | "u256" | "u512");
            let bound = at(line, j + 1).is_some_and(|c| c.is_ascii_digit() || c.is_ascii_lowercase() || c == '(');
            if at(line, j) == Some('#') && unsigned && bound {
                j += 1;
                if digit(at(line, j)) {
                    while j < line.len() && digit(at(line, j)) {
                        j += 1;
                    }
                } else if at(line, j) != Some('(') {
                    while j < line.len() && word_part(at(line, j)) {
                        j += 1;
                    }
                }
            }
            let word = text(&line[start..j]);
            let assert_position = (word == "assert").then_some(line_start + start);
            tokens.push(Tok { assert_position, ..tok(TokKind::Word, word) });
            continue;
        }
        // A number is a run of letters and digits: 0x1F, 0b101, 0o17, 0d1B, 42,
        // and the 2x3 of an array's dimensions. A decimal one goes on past a
        // point only to the digits of a fraction (3.14, 1.0e-12): `0..0x1F`
        // is 0, the two points of a range, and 0x1F, and `t.0.len` a member.
        if digit(at(line, j)) {
            let start = j;
            let run = |j: &mut usize| {
                while *j < line.len() && (line[*j].is_ascii_alphanumeric() || line[*j] == '_') {
                    *j += 1;
                }
            };
            run(&mut j);
            if at(line, j) == Some('.') && digit(at(line, j + 1)) && line[start..j].iter().all(|c| c.is_ascii_digit() || *c == '_') {
                j += 1;
                run(&mut j);
                if matches!(line[j - 1], 'e' | 'E') && matches!(at(line, j), Some('+') | Some('-')) && digit(at(line, j + 1)) {
                    j += 1;
                    run(&mut j);
                }
            }
            tokens.push(tok(TokKind::Num, text(&line[start..j])));
            continue;
        }

        let c4 = text(&line[j..(j + 4).min(line.len())]);
        if FOUR_OPS.contains(&c4.as_str()) {
            tokens.push(tok(TokKind::Op, c4));
            j += 4;
            continue;
        }
        let c3 = text(&line[j..(j + 3).min(line.len())]);
        if THREE_OPS.contains(&c3.as_str()) {
            tokens.push(tok(TokKind::Op, c3));
            j += 3;
            continue;
        }
        let c2 = text(&line[j..(j + 2).min(line.len())]);
        if TWO_OPS.contains(&c2.as_str()) {
            tokens.push(tok(TokKind::Op, c2));
            j += 2;
            continue;
        }

        tokens.push(Tok { operator_index: Some(j), ..tok(TokKind::Op, line[j]) });
        j += 1;
    }
    tokens
}

// A point comes before an operator only as the end of `..`, where a value
// begins: `p[0..-1]`.
fn is_unary_position(prev: Option<&Tok>) -> bool {
    let Some(prev) = prev else { return true };
    matches!(prev.kind, TokKind::Open | TokKind::Comma | TokKind::Colon | TokKind::Semi | TokKind::Op | TokKind::Dot) || (prev.kind == TokKind::Word && is_keyword(&prev.text))
}

// Whether the ] at k ends a type's brackets ([]u8, [*]T, [4]T) rather than
// an index (a[i]): its [ does not follow a value. formatter.ts:506, whose
// call of itself for a ] before the [ is the last thing it does: here, the
// next turn of the loop.
fn closes_type_brackets(tokens: &[Tok], k: usize) -> bool {
    let mut k = k;
    'brackets: loop {
        let mut depth: usize = 0;
        for i in (0..=k).rev() {
            let t = &tokens[i];
            if t.kind == TokKind::Close {
                depth += 1;
            } else if t.kind == TokKind::Open {
                depth = depth.saturating_sub(1);
                if depth != 0 {
                    continue;
                }
                if t.text != "[" {
                    return false;
                }
                let Some(before) = i.checked_sub(1).map(|b| &tokens[b]) else { return true };
                if before.kind == TokKind::Num || before.kind == TokKind::Str {
                    return false;
                }
                if before.kind == TokKind::Close {
                    k = i - 1;
                    continue 'brackets;
                }
                return !(before.kind == TokKind::Word && !is_keyword(&before.text));
            }
        }
        return false;
    }
}

// formatter.ts:522: the token at `index`, or before it, that is not a comment
fn previous_code_token(tokens: &[Tok], index: usize) -> Option<&Tok> {
    tokens.get(..=index)?.iter().rev().find(|t| t.kind != TokKind::Comment)
}

// A line that starts with a binary operator goes on with the expression of
// the line before, one level in: `| (p[4]:u64 << 24)`, `&& ok`, `?? 0`.
// (A prefix -, !, ~, & or * starts a value, not a continuation.)
// formatter.ts:627, CONTINUES:
//   /^(\|\|?|&&|\^|\+|\/(?![/*])|%|<<|>>>?|==|!=|<=?|>=?|\?\?|=>|->|\.(?![.*]))(\s|$)/
// An operator followed by \s or the end is the whole first word of the line.
fn continues(trimmed: &[char]) -> bool {
    let first = trimmed.iter().position(|c| is_js_space(*c)).unwrap_or(trimmed.len());
    matches!(
        text(&trimmed[..first]).as_str(),
        "||" | "|" | "&&" | "^" | "+" | "/" | "%" | "<<" | ">>>" | ">>" | "==" | "!=" | "<=" | "<" | ">=" | ">" | "??" | "=>" | "->" | "."
    )
}

// So does a line after one that ends with an arrow or a binary operator
// (func f() -> u32 =>, a +), at the same depth as that line.
// formatter.ts:630, ENDS_OPEN:
//   /(^|\s)(=>|\|\|?|&&|\^|\+|-|\*|\/|%|<<|>>>?|==|!=|<=?|>=?|\?\?|=)$/
// The operator is the whole last word of the line.
fn ends_open(before: &[char]) -> bool {
    let last = before.iter().rposition(|c| is_js_space(*c)).map_or(0, |i| i + 1);
    matches!(
        text(&before[last..]).as_str(),
        "=>" | "||" | "|" | "&&" | "^" | "+" | "-" | "*" | "/" | "%" | "<<" | ">>>" | ">>" | "==" | "!=" | "<=" | "<" | ">=" | ">" | "??" | "="
    )
}

// /\.\s*\*$/: the line ends with p.*, a dereference, not a product
fn ends_with_dereference(before: &[char]) -> bool {
    let Some((&'*', rest)) = before.split_last() else { return false };
    let rest = &rest[..rest.iter().rposition(|c| !is_js_space(*c)).map_or(0, |i| i + 1)];
    rest.last() == Some(&'.')
}

// formatter.ts:631, codeOf: line.replace(/\s*\/\/.*$/, '').trim(). The first
// // that only characters other than line terminators follow, and the white
// space before it, are taken off.
fn code_of(line: &[char]) -> &[char] {
    let from = line.iter().rposition(|c| is_line_terminator(*c)).map_or(0, |i| i + 1);
    let Some(comment) = index_of(line, "//", from) else { return trim(line) };
    let mut start = comment;
    while start > 0 && is_js_space(line[start - 1]) {
        start -= 1;
    }
    trim(&line[..start])
}

struct Comment {
    start: usize,
    end: usize,
    // The characters taken out of the source for the probes up to its end
    removed: usize,
}

// What the first pass over the source finds
struct Scan<'a> {
    source: &'a [char],
    i: usize,
    in_block_comment: Vec<bool>,
    bracket_positions: Vec<usize>,
    bracket_chars: Vec<char>,
    // For each `assert`, `data` and the * of `.*`, the last character of code
    // before it (TypeScript's -1 for none is None)
    previous_code_at: HashMap<usize, Option<usize>>,
    comments: Vec<Comment>,
    // The line breaks inside a string or a template, each with where the text
    // it is in starts: the lines they begin are part of the literal, and are
    // left as they are written.
    breaks_in_literal: HashMap<usize, usize>,
    previous_code: Option<usize>,
    removed: usize,
}

impl Scan<'_> {
    fn mark(&mut self, i: usize) {
        if let Some(slot) = self.in_block_comment.get_mut(i) {
            *slot = true;
        }
    }

    fn record_comment(&mut self, start: usize) {
        self.removed += (self.i - start).saturating_sub(1);
        self.comments.push(Comment { start, end: self.i, removed: self.removed });
    }

    fn skip_string(&mut self, q: char) {
        let source = self.source;
        let start = self.i;
        self.i += 1;
        while self.i < source.len() && source[self.i] != q {
            if source[self.i] == '\\' {
                self.i += 1;
            }
            if at(source, self.i) == Some('\n') {
                self.breaks_in_literal.insert(self.i, start);
            }
            self.i += 1;
        }
        if self.i < source.len() {
            self.i += 1;
        }
    }

    fn scan_template_content(&mut self) -> bool {
        let source = self.source;
        let start = self.i;
        while self.i < source.len() {
            if source[self.i] == '\\' {
                if at(source, self.i + 1) == Some('\n') {
                    self.breaks_in_literal.insert(self.i + 1, start);
                }
                self.i += 2;
                continue;
            }
            if source[self.i] == '\n' {
                self.breaks_in_literal.insert(self.i, start);
            }
            if source[self.i] == '`' {
                self.i += 1;
                return false;
            }
            if source[self.i] == '$' && self.i + 1 < source.len() && source[self.i + 1] == '{' {
                self.i += 1;
                self.bracket_positions.push(self.i);
                self.bracket_chars.push('{');
                self.i += 1;
                return true;
            }
            self.i += 1;
        }
        false
    }
}

// A block the grammar parsed: where it starts in the probe source, where its
// } is in the source, and where its assertions start in the probe source
// from its start
struct ParsedBlock {
    start: usize,
    end: usize,
    assertions: HashSet<usize>,
}

// What formatEncantis's functions share
struct Formatter<'a> {
    source: &'a [char],
    lines: Vec<&'a [char]>,
    line_depths: Vec<usize>,
    bracket_positions: Vec<usize>,
    bracket_chars: Vec<char>,
    match_map: HashMap<usize, usize>,
    previous_code_at: HashMap<usize, Option<usize>>,
    comments: Vec<Comment>,
    // For each line, the last line before it with code (codeOf not empty), and
    // the code of each line
    previous_code_line: Vec<Option<usize>>,
    code: Vec<&'a [char]>,

    // `assert` is also an identifier. A successful probe covers all the
    // assertions in its block, including nested statements. The formatter
    // visits them in source order.
    next_bracket: usize,
    open_brackets: Vec<usize>,
    failed_probes: HashSet<usize>,
    probe_budget: usize,
    parsed_block: Option<ParsedBlock>,

    // Comments are whitespace in the grammar. Replace them with one space
    // for probes, so a long comment cannot hide an otherwise tiny block.
    probe_source: Option<Vec<char>>,
    // The UTF-16 code units of the probe source before each of its
    // characters: TypeScript measures a probe in them
    probe_units: Vec<usize>,
}

impl Formatter<'_> {
    fn probe_offset(&self, position: usize) -> usize {
        let lo = self.comments.partition_point(|c| c.end <= position);
        position.saturating_sub(if lo > 0 { self.comments[lo - 1].removed } else { 0 })
    }

    fn source_for_probe(&mut self) -> &[char] {
        if self.probe_source.is_none() {
            let mut last_end = 0;
            let mut probe: Vec<char> = Vec::with_capacity(self.source.len());
            for comment in &self.comments {
                probe.extend_from_slice(&self.source[last_end..comment.start]);
                probe.push(' ');
                last_end = comment.end;
            }
            probe.extend_from_slice(&self.source[last_end..]);
            let mut units = Vec::with_capacity(probe.len() + 1);
            let mut total = 0;
            units.push(0);
            for c in &probe {
                total += c.len_utf16();
                units.push(total);
            }
            self.probe_units = units;
            self.probe_source = Some(probe);
        }
        self.probe_source.as_deref().unwrap_or_default()
    }

    // The length of the probe source from `start` to `end`, as TypeScript
    // measures it
    fn probe_length(&mut self, start: usize, end: usize) -> usize {
        self.source_for_probe();
        let unit = |i: usize| self.probe_units.get(i).or(self.probe_units.last()).copied().unwrap_or(0);
        unit(end).saturating_sub(unit(start))
    }

    // formatter.ts:265
    fn assertion_from_context(&self, position: usize) -> Option<bool> {
        let source = self.source;
        // At statement depth a finished expression cannot take a juxtaposed
        // identifier. An operand after an infix operator or a keyword such as
        // return can still use `assert` as an ordinary name.
        let mut previous = self.previous_code_at.get(&position).copied().flatten();
        let mut after_assert = false;
        while let Some(p) = previous {
            let ch = source[p];
            if "{)}]\"'`".contains(ch) || (ch == '*' && self.previous_code_at.contains_key(&p)) {
                return Some(!after_assert);
            }
            if ".=+-*/%<>!~&|^,:#".contains(ch) || (ch == '?' && p > 0 && source[p - 1] == '?') {
                return Some(after_assert);
            }
            if !word_part(Some(ch)) {
                return None;
            }
            let mut start = p;
            while start > 0 && word_part(at(source, start - 1)) {
                start -= 1;
            }
            let word = text(&source[start..=p]);
            if word == "assert" {
                // Adjacent `assert`s alternate between a keyword and its operand,
                // starting with the role the first one takes in this context.
                after_assert = !after_assert;
                previous = self.previous_code_at.get(&start).copied().flatten();
                continue;
            }
            if word == "data" {
                // `sizeof data` is a completed expression even though `data` by
                // itself can introduce a declaration in a test.
                let prefix = self.previous_code_at.get(&start).copied().flatten();
                if let Some(prefix) = prefix {
                    if prefix >= 5 && text(&source[prefix - 5..=prefix]) == "sizeof" && !(prefix >= 6 && word_part(at(source, prefix - 6))) {
                        return Some(!after_assert);
                    }
                }
                return None;
            }
            if matches!(word.as_str(), "break" | "continue" | "true" | "false") {
                return Some(!after_assert);
            }
            if is_keyword(&word) || word == "defer" {
                return Some(after_assert);
            }
            // /^[a-zA-Z0-9_]/
            if word_part(word.chars().next()) {
                return Some(!after_assert);
            }
            return None;
        }
        None
    }

    // formatter.ts:301: whether the `assert` at `position` is the keyword of
    // an assertion, or undefined where that cannot be told
    fn is_assertion_at(&mut self, position: usize) -> Option<bool> {
        let source = self.source;
        let previous = self.previous_code_at.get(&position).copied().flatten();
        // The right of a match or body arrow expects an expression (or a
        // block), even though an enclosing match arm list is not a TestBlock.
        if previous.is_some_and(|p| source[p] == '>' && p > 0 && source[p - 1] == '=') {
            return Some(false);
        }
        let probe_position = self.probe_offset(position);
        if let Some(block) = &self.parsed_block {
            if position < block.end {
                return Some(probe_position.checked_sub(block.start).is_some_and(|offset| block.assertions.contains(&offset)));
            }
        }
        while self.next_bracket < self.bracket_positions.len() && self.bracket_positions[self.next_bracket] < position {
            let bracket = self.bracket_chars[self.next_bracket];
            let bracket_position = self.bracket_positions[self.next_bracket];
            if bracket == '{' || bracket == '(' || bracket == '[' {
                self.open_brackets.push(bracket_position);
            } else if self.match_map.get(&bracket_position).copied() == self.open_brackets.last().copied() {
                self.open_brackets.pop();
            }
            self.next_bracket += 1;
        }
        let Some(&start) = self.open_brackets.last() else { return Some(false) };
        let end = *self.match_map.get(&start)?;
        if self.failed_probes.contains(&start) {
            return None;
        }
        if source[start] != '{' || (start > 0 && source[start - 1] == '$') {
            return Some(false);
        }

        // At statement depth neither the opening brace nor a complete
        // parenthesized expression can take an identifier as a continuation.
        if previous == Some(start)
            || previous.is_some_and(|p| matches!(source[p], ')' | '}') && self.match_map.get(&p).is_some_and(|opener| *opener > start))
        {
            return Some(true);
        }

        let (probe_start, probe_end) = (self.probe_offset(start), self.probe_offset(end) + 1);
        let length = self.probe_length(probe_start, probe_end);
        if length > MAX_ASSERTION_PROBE_CHARS || length > self.probe_budget {
            return self.assertion_from_context(position);
        }
        for opener in self.open_brackets.clone() {
            if source[opener] != '{' || (opener > 0 && source[opener - 1] == '$') || self.failed_probes.contains(&opener) {
                continue;
            }
            let Some(&closer) = self.match_map.get(&opener) else { continue };
            let probe_start = self.probe_offset(opener);
            let probe_end = self.probe_offset(closer) + 1;
            let size = self.probe_length(probe_start, probe_end);
            if size > MAX_ASSERTION_PROBE_CHARS || size > self.probe_budget {
                continue;
            }
            self.probe_budget -= size;
            let probe = self.source_for_probe();
            let assertions = block_assertion_starts(&probe[probe_start.min(probe.len())..probe_end.min(probe.len())]);
            if let Some(assertions) = assertions {
                let found = probe_position.checked_sub(probe_start).is_some_and(|offset| assertions.contains(&offset));
                self.parsed_block = Some(ParsedBlock { start: probe_start, end: closer, assertions });
                return Some(found);
            }
            self.failed_probes.insert(opener);
        }
        None
    }

    // formatter.ts:527: the line, and whether it has an assertion's prefix
    // operator, and one that could not be told from a binary one
    fn format_tokens(&mut self, tokens: &[Tok], line: &[char], resume_block_comments: bool, check_assertions: bool) -> (String, bool, bool) {
        let mut result = tokens.first().map(|t| t.text.clone()).unwrap_or_default();
        let mut has_assertion = false;
        let mut unknown_assertion = false;
        // A * that is part of a type ([]*T): nothing follows it with a space
        let mut type_stars: HashSet<usize> = HashSet::default();
        for k in 1..tokens.len() {
            let (l, r) = (&tokens[k - 1], &tokens[k]);

            // A comment after code keeps the spaces written before it (its column)
            if let (TokKind::Comment, Some(gap)) = (r.kind, r.gap) {
                result += &" ".repeat(gap.max(1));
                result += &r.text;
                continue;
            }
            // After a type's brackets, * is a pointer type ([]*[!]u8), not a product
            if r.kind == TokKind::Op && r.text == "*" && l.kind == TokKind::Close && l.text == "]" && closes_type_brackets(tokens, k - 1) {
                type_stars.insert(k);
                result += &r.text;
                continue;
            }
            if type_stars.contains(&(k - 1)) {
                result += &r.text;
                continue;
            }

            // Never space before
            if r.kind == TokKind::Comma || r.kind == TokKind::Semi {
                result += &r.text;
                continue;
            }
            if r.kind == TokKind::Close && r.text != "}" {
                result += &r.text;
                continue;
            }
            if r.kind == TokKind::Dot {
                result += &r.text;
                continue;
            }
            if r.kind == TokKind::Colon {
                result += &r.text;
                continue;
            }
            if r.kind == TokKind::Op && r.text == ".*" {
                result += &r.text;
                continue;
            }

            // Never space after
            if l.kind == TokKind::Open && l.text != "{" && l.text != "${" {
                result += &r.text;
                continue;
            }
            if l.kind == TokKind::Dot {
                result += &r.text;
                continue;
            }
            // Never space after colon
            if l.kind == TokKind::Colon {
                result += &r.text;
                continue;
            }

            // {} pair — no space inside empty braces
            if r.kind == TokKind::Close && r.text == "}" && l.kind == TokKind::Open && (l.text == "{" || l.text == "${") {
                result += &r.text;
                continue;
            }

            // ] followed by word/[/* — no space (type prefix: []u8, [][]u8, [*]u8,
            // []mut u8), but a keyword after an index is spaced (a[i] as u8, p[..i] when)
            if l.kind == TokKind::Close && l.text == "]" && (r.kind == TokKind::Word || (r.kind == TokKind::Open && r.text == "[")) {
                if r.kind == TokKind::Word && is_keyword(&r.text) && r.text != "mut" {
                    result += " ";
                    result += &r.text;
                    continue;
                }
                result += &r.text;
                continue;
            }

            // word( — no space for function calls, space for keywords
            if r.kind == TokKind::Open && r.text == "(" && l.kind == TokKind::Word {
                // sizeof(T) is written as a call
                if is_keyword(&l.text) && l.text != "sizeof" {
                    result += " ";
                    result += &r.text;
                    continue;
                }
                result += &r.text;
                continue;
            }
            // )( or close[ — no space (chained calls/indexing)
            if r.kind == TokKind::Open && (r.text == "(" || r.text == "[") && l.kind == TokKind::Close {
                result += &r.text;
                continue;
            }
            // word[ — no space (indexing)
            if r.kind == TokKind::Open && r.text == "[" && l.kind == TokKind::Word && !is_keyword(&l.text) {
                result += &r.text;
                continue;
            }
            // num[ — no space
            if r.kind == TokKind::Open && r.text == "[" && l.kind == TokKind::Num {
                result += &r.text;
                continue;
            }
            // str[ — no space (for string indexing if it exists)
            if r.kind == TokKind::Open && r.text == "[" && l.kind == TokKind::Str {
                result += &r.text;
                continue;
            }

            // A lone ? starts an optional type (?[]u8): nothing follows it with a
            // space, and in a type prefix it follows its ] directly ([]?[]u8)
            if l.kind == TokKind::Op && l.text == "?" {
                result += &r.text;
                continue;
            }
            if r.kind == TokKind::Op && r.text == "?" && l.kind == TokKind::Close && l.text == "]" {
                result += &r.text;
                continue;
            }

            // Unary operators: no space after
            if l.kind == TokKind::Op && "&*-!~?".contains(l.text.as_str()) {
                let previous = k.checked_sub(2).and_then(|index| previous_code_token(tokens, index));
                let position = previous.and_then(|p| p.assert_position);
                if let (true, Some(position)) = (check_assertions && r.kind != TokKind::Comment && "&-!~".contains(l.text.as_str()), position) {
                    // ! and ~ have no infix form. A grammar probe is only needed for
                    // them when it determines whether to resume after a block comment.
                    let assertion = if !resume_block_comments && (l.text == "!" || l.text == "~") { Some(true) } else { self.is_assertion_at(position) };
                    has_assertion |= assertion == Some(true);
                    let Some(assertion) = assertion else {
                        unknown_assertion = true;
                        // The spaces written after the operator are kept
                        let start = l.operator_index.map_or(line.len(), |index| index + 1).min(line.len());
                        let mut end = start;
                        while matches!(at(line, end), Some(' ') | Some('\t')) {
                            end += 1;
                        }
                        result += &text(&line[start..end]);
                        result += &r.text;
                        continue;
                    };
                    if assertion && !joins_into_two_op(&l.text, &r.text) {
                        result += &r.text;
                        continue;
                    }
                }
                if is_unary_position(previous) && !joins_into_two_op(&l.text, &r.text) {
                    result += &r.text;
                    continue;
                }
            }

            // Default: space
            result += " ";
            result += &r.text;
        }
        (result, has_assertion, unknown_assertion)
    }

    // formatter.ts:615. None where a line that starts with a block comment is
    // to be left as it is.
    fn format_line_tokens(&mut self, line: &[char], start: usize, leading_block_comment: bool) -> Option<String> {
        let resume_block_comments = index_of(line, "/*", 0).is_some() && index_of(line, "assert", 0).is_some();
        let (formatted, has_assertion, unknown_assertion) =
            self.format_tokens(&tokenize_line(line, start, resume_block_comments), line, resume_block_comments, true);
        if !resume_block_comments || has_assertion {
            return Some(formatted);
        }
        if unknown_assertion {
            return Some(text(line));
        }
        // Keep the usual handling of comments on lines without an assertion.
        if !leading_block_comment {
            return Some(self.format_tokens(&tokenize_line(line, start, false), line, false, false).0);
        }
        None
    }

    // formatter.ts:632
    fn indent_of(&self, line_idx: usize, trimmed: &[char]) -> String {
        let prev = self.previous_code_line[line_idx];
        // (p.* is a dereference, not a product)
        let after = prev.is_some_and(|prev| {
            let before = self.code[prev];
            self.line_depths[prev] == self.line_depths[line_idx] && ends_open(before) && !ends_with_dereference(before)
        });
        "  ".repeat(self.line_depths[line_idx] + usize::from(after || continues(trimmed)))
    }
}

pub fn format_encantis(source: &str) -> String {
    let source: Vec<char> = source.chars().collect();
    let source = &source[..];
    let mut scan = Scan {
        source,
        i: 0,
        in_block_comment: vec![false; source.len()],
        bracket_positions: Vec::new(),
        bracket_chars: Vec::new(),
        previous_code_at: HashMap::default(),
        comments: Vec::new(),
        breaks_in_literal: HashMap::default(),
        previous_code: None,
        removed: 0,
    };
    let mut template_stack: Vec<usize> = Vec::new();

    while scan.i < source.len() {
        let i = scan.i;
        let ch = source[i];
        if ch == '/' && at(source, i + 1) == Some('/') {
            let start = scan.i;
            while scan.i < source.len() && source[scan.i] != '\n' {
                scan.i += 1;
            }
            scan.record_comment(start);
            continue;
        }
        if ch == '/' && at(source, i + 1) == Some('*') {
            let start = scan.i;
            scan.mark(scan.i);
            scan.i += 1;
            scan.mark(scan.i);
            scan.i += 1;
            while scan.i < source.len() && !(source[scan.i] == '*' && at(source, scan.i + 1) == Some('/')) {
                scan.mark(scan.i);
                scan.i += 1;
            }
            if scan.i < source.len() {
                scan.mark(scan.i);
                scan.i += 1;
                scan.mark(scan.i);
                scan.i += 1;
                scan.record_comment(start);
            }
            continue;
        }
        if (ch == 'a' && starts_with_at(source, i, "assert"))
            || (ch == 'd' && starts_with_at(source, i, "data"))
            || (ch == '*' && scan.previous_code.is_some_and(|p| source[p] == '.'))
        {
            scan.previous_code_at.insert(i, scan.previous_code);
        }
        if ch != ' ' && ch != '\t' && ch != '\n' && ch != '\r' {
            scan.previous_code = Some(i);
        }
        if ch == '"' || ch == '\'' {
            scan.skip_string(ch);
            scan.previous_code = Some(scan.i - 1);
            continue;
        }
        if (ch == 'x' || ch == 'b') && at(source, i + 1) == Some('"') {
            scan.i += 1;
            scan.skip_string('"');
            scan.previous_code = Some(scan.i - 1);
            continue;
        }
        if ch == '`' {
            scan.i += 1;
            if scan.scan_template_content() {
                template_stack.push(1);
            }
            scan.previous_code = Some(scan.i - 1);
            continue;
        }
        if ch == '{' || ch == '(' || ch == '[' {
            scan.bracket_positions.push(i);
            scan.bracket_chars.push(ch);
            if ch == '{' {
                if let Some(top) = template_stack.last_mut() {
                    *top += 1;
                }
            }
            scan.i += 1;
            continue;
        }
        if ch == '}' || ch == ')' || ch == ']' {
            scan.bracket_positions.push(i);
            scan.bracket_chars.push(ch);
            if ch == '}' && !template_stack.is_empty() {
                let top = template_stack.len() - 1;
                template_stack[top] -= 1;
                if template_stack[top] == 0 {
                    template_stack.pop();
                    scan.i += 1;
                    if scan.scan_template_content() {
                        template_stack.push(1);
                    }
                    scan.previous_code = Some(scan.i - 1);
                    continue;
                }
            }
            scan.i += 1;
            continue;
        }
        scan.i += 1;
    }
    let Scan { in_block_comment, bracket_positions, bracket_chars, previous_code_at, comments, breaks_in_literal, .. } = scan;

    let lines: Vec<&[char]> = source.split(|c| *c == '\n').collect();
    let mut line_starts: Vec<usize> = vec![0];
    for (j, c) in source.iter().enumerate() {
        if *c == '\n' {
            line_starts.push(j + 1);
        }
    }
    let pos_to_line = |pos: usize| -> usize {
        let (mut lo, mut hi) = (0, line_starts.len() - 1);
        while lo < hi {
            let mid = (lo + hi + 1) >> 1;
            if line_starts[mid] <= pos {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        lo
    };

    let opener_of = |ch: char| match ch {
        '}' => '{',
        ')' => '(',
        _ => '[',
    };
    let stack_of = |ch: char| match ch {
        '{' => 0,
        '(' => 1,
        _ => 2,
    };
    let mut match_map: HashMap<usize, usize> = HashMap::default();
    let mut stacks: [Vec<usize>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for (j, &pos) in bracket_positions.iter().enumerate() {
        let ch = bracket_chars[j];
        if ch == '{' || ch == '(' || ch == '[' {
            stacks[stack_of(ch)].push(pos);
        } else if let Some(opener_pos) = stacks[stack_of(opener_of(ch))].pop() {
            match_map.insert(opener_pos, pos);
            match_map.insert(pos, opener_pos);
        }
    }

    let mut brackets_by_line: HashMap<usize, Vec<(usize, char)>> = HashMap::default();
    for (j, &pos) in bracket_positions.iter().enumerate() {
        brackets_by_line.entry(pos_to_line(pos)).or_default().push((pos, bracket_chars[j]));
    }

    let mut line_depths: Vec<usize> = vec![0; lines.len()];
    let mut depth: usize = 0;

    #[allow(clippy::needless_range_loop)]
    for line_idx in 0..lines.len() {
        if let Some(lb) = brackets_by_line.get(&line_idx) {
            let mut closer_origins: HashSet<i64> = HashSet::default();
            for &(pos, ch) in lb {
                if ch == '}' || ch == ')' || ch == ']' {
                    match match_map.get(&pos) {
                        Some(&opener_pos) => {
                            let opener_line = pos_to_line(opener_pos);
                            if opener_line != line_idx {
                                closer_origins.insert(opener_line as i64);
                            }
                        }
                        None => {
                            closer_origins.insert(-(pos as i64 + 1));
                        }
                    }
                }
            }
            depth = depth.saturating_sub(closer_origins.len());
            line_depths[line_idx] = depth;

            let mut opener_targets: HashSet<i64> = HashSet::default();
            for &(pos, ch) in lb {
                if ch == '{' || ch == '(' || ch == '[' {
                    match match_map.get(&pos) {
                        Some(&closer_pos) => {
                            let closer_line = pos_to_line(closer_pos);
                            if closer_line != line_idx {
                                opener_targets.insert(closer_line as i64);
                            }
                        }
                        None => {
                            opener_targets.insert(-(pos as i64 + 1));
                        }
                    }
                }
            }
            depth += opener_targets.len();
        } else {
            line_depths[line_idx] = depth;
        }
    }

    // indentOf walks back over the lines without code (formatter.ts:633):
    // where it stops is worked out once for every line
    let code: Vec<&[char]> = lines.iter().map(|line| code_of(line)).collect();
    let mut previous_code_line: Vec<Option<usize>> = Vec::with_capacity(lines.len());
    let mut last_with_code = None;
    for (line_idx, line_code) in code.iter().enumerate() {
        previous_code_line.push(last_with_code);
        if !line_code.is_empty() {
            last_with_code = Some(line_idx);
        }
    }

    let mut f = Formatter {
        source,
        lines,
        line_depths,
        bracket_positions,
        bracket_chars,
        match_map,
        previous_code_at,
        comments,
        previous_code_line,
        code,
        next_bracket: 0,
        open_brackets: Vec::new(),
        failed_probes: HashSet::default(),
        probe_budget: ASSERTION_PROBE_BUDGET,
        parsed_block: None,
        probe_source: None,
        probe_units: Vec::new(),
    };

    let mut out: Vec<String> = Vec::new();
    let mut prev_blank = false;
    let mut offset: usize = 0;

    for line_idx in 0..f.lines.len() {
        let raw = f.lines[line_idx];
        // A line a string or a template goes on into is its text, spaces and
        // blank lines too.
        if offset > 0 && breaks_in_literal.contains_key(&(offset - 1)) {
            out.push(text(raw));
            prev_blank = false;
            offset += raw.len() + 1;
            continue;
        }
        // One whose end a literal goes on past is formatted up to the literal,
        // which keeps the spaces it ends with; where that cannot be (the text
        // after the end of a template's ${...}), the line is left as it is.
        let literal = breaks_in_literal.get(&(offset + raw.len())).copied();
        let trimmed = if literal.is_some() { trim_start(raw) } else { trim(raw) };
        if let Some(literal) = literal {
            let start = offset + raw.len() - trimmed.len();
            let formatted = if in_block_comment.get(start).copied().unwrap_or(false) { None } else { f.format_line_tokens(trimmed, start, false) };
            let line = match formatted {
                None => text(raw),
                Some(formatted) => f.indent_of(line_idx, trimmed) + &formatted,
            };
            let kept = text(&source[literal.min(offset + raw.len())..offset + raw.len()]);
            out.push(if line.ends_with(&kept) { line } else { text(raw) });
            prev_blank = false;
            offset += raw.len() + 1;
            continue;
        }
        if trimmed.is_empty() {
            if !prev_blank && !out.is_empty() {
                out.push(String::new());
            }
            prev_blank = true;
            offset += raw.len() + 1;
            continue;
        }
        prev_blank = false;

        // raw.indexOf(trimmed): what trim() took off the start
        let first_char_offset = offset + (raw.len() - trim_start(raw).len());
        let leading_comment_end = if starts_with_at(trimmed, 0, "/*") { index_of(trimmed, "*/", 2) } else { None };
        let assertion_after_comment = leading_comment_end.is_some_and(|end| index_of(trimmed, "assert", end + 2).is_some());
        if in_block_comment.get(first_char_offset).copied().unwrap_or(false) {
            let formatted = if assertion_after_comment { f.format_line_tokens(trimmed, first_char_offset, true) } else { None };
            out.push(match formatted {
                None => text(trim_end(raw)),
                Some(formatted) => "  ".repeat(f.line_depths[line_idx]) + &formatted,
            });
        } else if trimmed.starts_with(&['#', '!']) {
            out.push(text(trimmed));
        } else {
            // (a line without a leading block comment is always formatted)
            let formatted = f.format_line_tokens(trimmed, first_char_offset, false).unwrap_or_else(|| text(trimmed));
            out.push(f.indent_of(line_idx, trimmed) + &formatted);
        }
        offset += raw.len() + 1;
    }

    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out.push(String::new());
    out.join("\n")
}

pub fn format_line(line: &str) -> String {
    let formatted = format_encantis(&format!("{line}\n"));
    formatted.trim_end_matches(is_js_space).to_string()
}
