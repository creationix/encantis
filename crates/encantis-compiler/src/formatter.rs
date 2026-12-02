//! The formatter: the port of `packages/compiler/formatter.ts`.
//!
//! The source is gone through character by character (TypeScript: by UTF-16
//! code unit). The two differ only for a character outside the basic plane
//! that stands in code, outside a string and a comment, which no source that
//! parses has: TypeScript takes its two halves for two operators and puts a
//! space between them (`crates/DIVERGENCES.md`).

use crate::hash::{HashMap, HashSet};

// What JavaScript's trim() takes off: its white space and line terminators
fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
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
}

fn tok(kind: TokKind, text: impl Into<String>) -> Tok {
    Tok { kind, text: text.into() }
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

// [a-zA-Z_]
fn word_start(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
}

// [a-zA-Z0-9_-]
fn word_part(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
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

fn tokenize_line(line: &[char]) -> Vec<Tok> {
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
            tokens.push(tok(TokKind::Comment, text(&line[j..])));
            break;
        }
        if line[j] == '/' && at(line, j + 1) == Some('*') {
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
            tokens.push(tok(TokKind::Word, text(&line[start..j])));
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

        tokens.push(tok(TokKind::Op, line[j]));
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

fn format_tokens(tokens: &[Tok]) -> String {
    if tokens.is_empty() {
        return String::new();
    }
    let mut result = tokens[0].text.clone();
    for k in 1..tokens.len() {
        let (l, r) = (&tokens[k - 1], &tokens[k]);
        let ll = if k >= 2 { Some(&tokens[k - 2]) } else { None };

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

        // ] followed by word/[/* — no space (type prefix: []u8, [][]u8, [*]u8)
        if l.kind == TokKind::Close && l.text == "]" && (r.kind == TokKind::Word || (r.kind == TokKind::Open && r.text == "[")) {
            result += &r.text;
            continue;
        }

        // word( — no space for function calls, space for keywords
        if r.kind == TokKind::Open && r.text == "(" && l.kind == TokKind::Word {
            if is_keyword(&l.text) {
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

        // Unary operators: no space after
        if l.kind == TokKind::Op && "&*-!~?".contains(l.text.as_str()) && is_unary_position(ll) {
            result += &r.text;
            continue;
        }

        // Default: space
        result += " ";
        result += &r.text;
    }
    result
}

// What the first pass over the source finds
struct Scan<'a> {
    source: &'a [char],
    i: usize,
    in_block_comment: Vec<bool>,
    bracket_positions: Vec<usize>,
    bracket_chars: Vec<char>,
    // The line breaks inside a string or a template, each with where the text
    // it is in starts: the lines they begin are part of the literal, and are
    // left as they are written.
    breaks_in_literal: HashMap<usize, usize>,
}

impl Scan<'_> {
    fn mark(&mut self, i: usize) {
        if let Some(slot) = self.in_block_comment.get_mut(i) {
            *slot = true;
        }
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

pub fn format_encantis(source: &str) -> String {
    let source: Vec<char> = source.chars().collect();
    let source = &source[..];
    let mut scan = Scan {
        source,
        i: 0,
        in_block_comment: vec![false; source.len()],
        bracket_positions: Vec::new(),
        bracket_chars: Vec::new(),
        breaks_in_literal: HashMap::default(),
    };
    let mut template_stack: Vec<usize> = Vec::new();

    while scan.i < source.len() {
        let i = scan.i;
        let ch = source[i];
        if ch == '/' && at(source, i + 1) == Some('/') {
            while scan.i < source.len() && source[scan.i] != '\n' {
                scan.i += 1;
            }
            continue;
        }
        if ch == '/' && at(source, i + 1) == Some('*') {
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
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            scan.skip_string(ch);
            continue;
        }
        if (ch == 'x' || ch == 'b') && at(source, i + 1) == Some('"') {
            scan.i += 1;
            scan.skip_string('"');
            continue;
        }
        if ch == '`' {
            scan.i += 1;
            if scan.scan_template_content() {
                template_stack.push(1);
            }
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
                    continue;
                }
            }
            scan.i += 1;
            continue;
        }
        scan.i += 1;
    }
    let Scan { in_block_comment, bracket_positions, bracket_chars, breaks_in_literal, .. } = scan;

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

    let mut out: Vec<String> = Vec::new();
    let mut prev_blank = false;
    let mut offset: usize = 0;

    for (line_idx, &raw) in lines.iter().enumerate() {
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
            let line = "  ".repeat(line_depths[line_idx]) + &format_tokens(&tokenize_line(trimmed));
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
        if in_block_comment.get(first_char_offset).copied().unwrap_or(false) {
            out.push(text(trim_end(raw)));
        } else if trimmed.starts_with(&['#', '!']) {
            out.push(text(trimmed));
        } else {
            out.push("  ".repeat(line_depths[line_idx]) + &format_tokens(&tokenize_line(trimmed)));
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
