//! The matcher that runs the grammar (`grammar.rs`): a port of the part of
//! ohm-js 17.3.0 the TypeScript parser uses (`MatchState.js`,
//! `pexprs-eval.js`, `PosInfo.js`, `Failure.js`, `MatchResult.js`, the line
//! and column message of `util.js`).
//!
//! It is a port and not a parser written anew so that the language accepted,
//! the tree, the place a syntax error is reported at and the list of what was
//! expected there are Ohm's: a PEG with ordered choice, memoized rule
//! applications, left recursion by growing a seed, whitespace skipped before
//! each token of a syntactic (capitalised) rule, and failures recorded at the
//! rightmost position in a second pass.
//!
//! Positions are UTF-16 code unit offsets, as JavaScript string indices are.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::rc::Rc;

use super::grammar::{Rule, APPLY_SPACES, START};

// ============================================================================
// Grammar data
// ============================================================================

/// A parsing expression. `Iter` is `expr`, the least and the most number of
/// matches, its arity, and its operator (`*`, `+`, `?`).
#[derive(Debug)]
pub enum PExpr {
    Any,
    End,
    Terminal(&'static str),
    Range(&'static str, &'static str),
    Alt(&'static [PExpr]),
    Seq(&'static [PExpr]),
    Iter(&'static PExpr, usize, usize, usize, char),
    Not(&'static PExpr),
    Lookahead(&'static PExpr),
    Lex(&'static PExpr),
    Apply(Rule),
    UnicodeChar(&'static str),
    /// `caseInsensitive<"e">`, its terminal put in
    CaseInsensitive(&'static str),
}

#[derive(Debug)]
pub struct RuleInfo {
    /// The name Ohm memoizes an application by: `ident`, `ListOf<Param,",">`
    pub key: &'static str,
    /// The rule's name, without arguments: a node's `ctorName`
    pub name: &'static str,
    pub description: Option<&'static str>,
    /// Whether `encantis-actions.ts` has an action of this rule's name
    pub action: bool,
    pub arity: usize,
    pub body: PExpr,
}

impl RuleInfo {
    /// A rule whose name starts with a capital skips whitespace between its tokens.
    pub fn is_syntactic(&self) -> bool {
        self.name.as_bytes().first().is_some_and(|c| c.is_ascii_uppercase())
    }
}

impl PExpr {
    fn get_arity(&self) -> usize {
        match self {
            PExpr::Alt(terms) => terms.first().map_or(0, |t| t.get_arity()),
            PExpr::Seq(factors) => factors.iter().map(|f| f.get_arity()).sum(),
            PExpr::Iter(_, _, _, arity, _) => *arity,
            PExpr::Not(_) => 0,
            PExpr::Lookahead(e) | PExpr::Lex(e) => e.get_arity(),
            _ => 1,
        }
    }

    pub(super) fn allows_skipping_preceding_space(&self) -> bool {
        matches!(
            self,
            PExpr::Any
                | PExpr::End
                | PExpr::Apply(_)
                | PExpr::Terminal(_)
                | PExpr::Range(..)
                | PExpr::UnicodeChar(_)
                | PExpr::CaseInsensitive(_)
        )
    }

    fn to_failure(&self) -> Failure {
        use FailureType::*;
        match self {
            PExpr::Any => Failure::new("any object".into(), Description),
            PExpr::End => Failure::new("end of input".into(), Description),
            PExpr::Terminal(obj) => Failure::new((*obj).into(), String),
            PExpr::Range(from, to) => Failure::new(format!("{}..{}", json_string(from), json_string(to)), Code),
            // Ohm's `this.expr === pexprs.any` is never so here: `any` in a
            // grammar is an application of the rule of that name.
            PExpr::Not(expr) => Failure::new(format!("not {}", expr.to_failure()), Description),
            PExpr::Lookahead(expr) | PExpr::Lex(expr) => expr.to_failure(),
            PExpr::Apply(rule) => {
                let info = rule.info();
                let description = match info.description {
                    Some(d) => d.to_string(),
                    None => {
                        let article = if info.name.starts_with(['a', 'e', 'i', 'o', 'u', 'A', 'E', 'I', 'O', 'U']) { "an" } else { "a" };
                        format!("{article} {}", info.name)
                    }
                };
                Failure::new(description, Description)
            }
            PExpr::UnicodeChar(category) => Failure::new(format!("a Unicode [{category}] character"), Description),
            PExpr::Alt(terms) => {
                let fs: Vec<_> = terms.iter().map(|t| t.to_failure().to_string()).collect();
                Failure::new(format!("({})", fs.join(" or ")), Description)
            }
            PExpr::Seq(factors) => {
                let fs: Vec<_> = factors.iter().map(|t| t.to_failure().to_string()).collect();
                Failure::new(format!("({})", fs.join(" ")), Description)
            }
            PExpr::Iter(expr, _, _, _, operator) => Failure::new(format!("({}{operator})", expr.to_failure()), Description),
            PExpr::CaseInsensitive(obj) => Failure::new(format!("{} (case-insensitive)", json_string(obj)), Description),
        }
    }
}

/// JavaScript's `JSON.stringify` of a string
pub fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

// ============================================================================
// The tree a match gives
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ctor {
    Rule(Rule),
    Terminal,
    Iter,
}

/// A node of the concrete syntax tree: an application of a rule with the
/// nodes of its body, a terminal, or the matches of one column of an
/// iteration (`x*`, `x+`, `x?`). `start..end` is its text.
#[derive(Debug)]
pub struct Cst {
    pub ctor: Ctor,
    pub start: usize,
    pub end: usize,
    pub children: Vec<Rc<Cst>>,
}

impl Cst {
    pub fn rule(&self) -> Option<Rule> {
        match self.ctor {
            Ctor::Rule(rule) => Some(rule),
            _ => None,
        }
    }

    /// Ohm's `ctorName`
    pub fn ctor_name(&self) -> &'static str {
        match self.ctor {
            Ctor::Rule(rule) => rule.info().name,
            Ctor::Terminal => "_terminal",
            Ctor::Iter => "_iter",
        }
    }
}

// ============================================================================
// Failures
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureType {
    Description,
    String,
    Code,
}

/// An expression that was not matched, for the list of what was expected.
#[derive(Clone, Debug)]
pub struct Failure {
    text: String,
    ty: FailureType,
    fluffy: bool,
}

impl Failure {
    fn new(text: String, ty: FailureType) -> Failure {
        Failure { text, ty, fluffy: false }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.ty == FailureType::String {
            f.write_str(&json_string(&self.text))
        } else {
            f.write_str(&self.text)
        }
    }
}

/// Ohm's `recordedFailures`: an object keyed by `failure.toKey()`, which is
/// the text and the type, in the order the keys were added.
type Failures = Vec<Failure>;

fn record_failure(into: &mut Failures, failure: Failure) {
    match into.iter_mut().find(|f| f.ty == failure.ty && f.text == failure.text) {
        None => into.push(failure),
        Some(existing) => {
            if existing.fluffy && !failure.fluffy {
                existing.fluffy = false;
            }
        }
    }
}

// ============================================================================
// The memo table
// ============================================================================

#[derive(Default)]
struct RuleHasher(u64);

impl Hasher for RuleHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 << 8) | b as u64;
        }
    }
    fn write_u16(&mut self, n: u16) {
        self.0 = (n as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    fn write_isize(&mut self, n: isize) {
        self.0 = (n as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

type MemoRef = Rc<RefCell<MemoRec>>;

struct MemoRec {
    match_length: usize,
    value: Option<Rc<Cst>>,
    /// From where the application starts; -1 when nothing failed in it
    rightmost_failure_offset: isize,
    failures_at_rightmost_position: Option<Failures>,
    left_recursion: Option<LeftRecursion>,
}

struct LeftRecursion {
    head_application: Rule,
    next_left_recursion: Option<MemoRef>,
    index_of_first_involved_rule: usize,
    involved_application_memo_keys: Vec<Rule>,
}

impl MemoRec {
    fn is_involved(&self, rule: Rule) -> bool {
        self.left_recursion.as_ref().is_some_and(|lr| lr.involved_application_memo_keys.contains(&rule))
    }
}

#[derive(Default)]
struct PosInfo {
    /// active applications at this position
    application_memo_key_stack: Vec<Rule>,
    memo: HashMap<Rule, MemoRef, BuildHasherDefault<RuleHasher>>,
    current_left_recursion: Option<MemoRef>,
}

impl PosInfo {
    fn start_left_recursion(&mut self, head_application: Rule, memo_rec: &MemoRef) {
        let index_of_first_involved_rule =
            self.application_memo_key_stack.iter().position(|r| *r == head_application).map_or(0, |i| i + 1);
        memo_rec.borrow_mut().left_recursion = Some(LeftRecursion {
            head_application,
            next_left_recursion: self.current_left_recursion.take(),
            index_of_first_involved_rule,
            involved_application_memo_keys: self.application_memo_key_stack[index_of_first_involved_rule..].to_vec(),
        });
        self.current_left_recursion = Some(memo_rec.clone());
    }

    fn update_involved_application_memo_keys(&self, memo_rec: &MemoRef) {
        let mut rec = memo_rec.borrow_mut();
        let Some(lr) = rec.left_recursion.as_mut() else { return };
        for key in &self.application_memo_key_stack[lr.index_of_first_involved_rule.min(self.application_memo_key_stack.len())..] {
            if !lr.involved_application_memo_keys.contains(key) {
                lr.involved_application_memo_keys.push(*key);
            }
        }
    }

    fn end_left_recursion(&mut self) {
        let next = self
            .current_left_recursion
            .as_ref()
            .and_then(|lr| lr.borrow().left_recursion.as_ref().and_then(|l| l.next_left_recursion.clone()));
        self.current_left_recursion = next;
    }

    // Note: this method doesn't get called for the "head" of a left recursion -- for LR heads,
    // the memoized result (which starts out being a failure) is always used.
    fn should_use_memoized_result(&self, memo_rec: &MemoRec) -> bool {
        if memo_rec.left_recursion.is_none() {
            return true;
        }
        !self.application_memo_key_stack.iter().any(|key| memo_rec.is_involved(*key))
    }
}

/// What is kept between the two passes of a match: Ohm's `matcher._memoTable`.
pub struct MemoTable {
    table: Vec<Option<Box<PosInfo>>>,
}

impl MemoTable {
    pub fn new(input: &[u16]) -> MemoTable {
        let mut table = Vec::new();
        table.resize_with(input.len() + 2, || None);
        MemoTable { table }
    }
}

// ============================================================================
// MatchState
// ============================================================================

pub struct MatchState<'a> {
    input: &'a [u16],
    pos: usize,
    memo_table: &'a mut MemoTable,
    start: Rule,

    bindings: Vec<Rc<Cst>>,
    application_stack: Vec<Rule>,
    pos_stack: Vec<usize>,
    in_lexified_context_stack: Vec<bool>,

    rightmost_failure_position: isize,
    rightmost_failure_position_stack: Vec<isize>,
    recorded_failures_stack: Vec<Option<Failures>>,

    position_to_record_failures: isize,
    recorded_failures: Option<Failures>,
}

/// What a match gives: the tree, or where it failed.
pub struct MatchResult {
    pub cst: Option<Rc<Cst>>,
    pub rightmost_failure_position: isize,
    pub rightmost_failures: Option<Vec<Failure>>,
}

impl<'a> MatchState<'a> {
    pub fn new(input: &'a [u16], memo_table: &'a mut MemoTable, start: Rule, position_to_record_failures: Option<isize>) -> Self {
        MatchState {
            input,
            pos: 0,
            memo_table,
            start,
            bindings: Vec::new(),
            application_stack: Vec::new(),
            pos_stack: vec![0],
            in_lexified_context_stack: vec![false],
            rightmost_failure_position: -1,
            rightmost_failure_position_stack: Vec::new(),
            recorded_failures_stack: Vec::new(),
            position_to_record_failures: position_to_record_failures.unwrap_or(-2),
            recorded_failures: position_to_record_failures.map(|_| Vec::new()),
        }
    }

    fn pos_to_offset(&self, pos: isize) -> isize {
        pos - *self.pos_stack.last().unwrap() as isize
    }

    fn pos_info(&mut self, pos: usize) -> &mut PosInfo {
        self.memo_table.table[pos].get_or_insert_with(Default::default)
    }

    fn enter_application(&mut self, pos: usize, app: Rule) {
        self.pos_stack.push(self.pos);
        self.application_stack.push(app);
        self.in_lexified_context_stack.push(false);
        self.pos_info(pos).application_memo_key_stack.push(app);
        self.rightmost_failure_position_stack.push(self.rightmost_failure_position);
        self.rightmost_failure_position = -1;
    }

    fn exit_application(&mut self, pos: usize, node: Option<Rc<Cst>>) {
        self.pos_stack.pop();
        self.application_stack.pop();
        self.in_lexified_context_stack.pop();
        self.pos_info(pos).application_memo_key_stack.pop();

        let outer = self.rightmost_failure_position_stack.pop().unwrap();
        self.rightmost_failure_position = self.rightmost_failure_position.max(outer);

        if let Some(node) = node {
            self.bindings.push(node);
        }
    }

    fn in_syntactic_context(&self) -> bool {
        match self.application_stack.last() {
            Some(app) => app.info().is_syntactic() && !*self.in_lexified_context_stack.last().unwrap(),
            // The top-level context is syntactic if the start application is.
            None => self.start.info().is_syntactic(),
        }
    }

    fn skip_spaces(&mut self) {
        self.push_failures_info();
        self.eval(&APPLY_SPACES);
        self.bindings.pop();
        self.pop_failures_info();
    }

    fn maybe_skip_spaces_before(&mut self, expr: &'static PExpr) {
        if expr.allows_skipping_preceding_space() && !std::ptr::eq(expr, &APPLY_SPACES) && self.in_syntactic_context() {
            self.skip_spaces();
        }
    }

    fn process_failure(&mut self, pos: usize, expr: &'static PExpr) {
        self.rightmost_failure_position = self.rightmost_failure_position.max(pos as isize);
        if pos as isize == self.position_to_record_failures {
            if let Some(recorded) = self.recorded_failures.as_mut() {
                record_failure(recorded, expr.to_failure());
            }
        }
    }

    fn get_rightmost_failure_offset(&self) -> isize {
        if self.rightmost_failure_position >= 0 {
            self.pos_to_offset(self.rightmost_failure_position)
        } else {
            -1
        }
    }

    fn has_necessary_info(&self, memo_rec: &MemoRec) -> bool {
        if self.recorded_failures.is_some()
            && self.pos as isize + memo_rec.rightmost_failure_offset == self.position_to_record_failures
        {
            return memo_rec.failures_at_rightmost_position.is_some();
        }
        true
    }

    fn use_memoized_result(&mut self, memo_rec: &MemoRef) -> bool {
        let memo_rec = memo_rec.borrow();
        let memo_rec_rightmost_failure_position = self.pos as isize + memo_rec.rightmost_failure_offset;
        self.rightmost_failure_position = self.rightmost_failure_position.max(memo_rec_rightmost_failure_position);
        if self.position_to_record_failures == memo_rec_rightmost_failure_position {
            if let (Some(recorded), Some(failures)) =
                (self.recorded_failures.as_mut(), memo_rec.failures_at_rightmost_position.as_ref())
            {
                for failure in failures {
                    record_failure(recorded, failure.clone());
                }
            }
        }
        match &memo_rec.value {
            Some(value) => {
                self.pos += memo_rec.match_length;
                self.bindings.push(value.clone());
                true
            }
            None => false,
        }
    }

    /// Evaluate `expr` and return `true` if it succeeded, `false` otherwise. On success, `bindings`
    /// will have `expr.get_arity()` more elements than before, and the input stream's position may
    /// have increased. On failure, `bindings` and position will be unchanged.
    fn eval(&mut self, expr: &'static PExpr) -> bool {
        let orig_num_bindings = self.bindings.len();

        let recording = self.recorded_failures.is_some();
        let orig_recorded_failures = if recording { self.recorded_failures.replace(Vec::new()) } else { None };

        let orig_pos = self.pos;
        self.maybe_skip_spaces_before(expr);

        // Do the actual evaluation.
        let ans = self.eval_expr(expr);

        if ans {
            if self.pos as isize == self.position_to_record_failures {
                if let Some(recorded) = self.recorded_failures.as_mut() {
                    for failure in recorded {
                        failure.fluffy = true;
                    }
                }
            }
        } else {
            // Reset the position and the bindings.
            self.pos = orig_pos;
            self.bindings.truncate(orig_num_bindings);
        }

        if recording {
            let recorded = self.recorded_failures.get_or_insert_with(Vec::new);
            for failure in orig_recorded_failures.unwrap_or_default() {
                record_failure(recorded, failure);
            }
        }

        ans
    }

    pub fn get_match_result(mut self) -> MatchResult {
        self.eval(&START[self.start as usize]);
        MatchResult {
            cst: self.bindings.first().cloned(),
            rightmost_failure_position: self.rightmost_failure_position,
            rightmost_failures: self.recorded_failures.take(),
        }
    }

    fn push_failures_info(&mut self) {
        self.rightmost_failure_position_stack.push(self.rightmost_failure_position);
        self.recorded_failures_stack.push(self.recorded_failures.clone());
    }

    fn pop_failures_info(&mut self) {
        self.rightmost_failure_position = self.rightmost_failure_position_stack.pop().unwrap();
        self.recorded_failures = self.recorded_failures_stack.pop().unwrap();
    }

    // ------------------------------------------------------------------
    // The input stream
    // ------------------------------------------------------------------

    fn next(&mut self) -> Option<u16> {
        let ans = self.input.get(self.pos).copied();
        self.pos += 1;
        ans
    }

    fn next_code_point(&mut self) -> Option<u32> {
        let first = self.input.get(self.pos).copied();
        self.pos += 1;
        let first = first? as u32;
        if (0xd800..0xdc00).contains(&first) {
            if let Some(&second) = self.input.get(self.pos) {
                if (0xdc00..0xe000).contains(&second) {
                    // The code point is beyond plane 0: it takes up two characters.
                    self.pos += 1;
                    return Some(0x10000 + ((first - 0xd800) << 10) + (second as u32 - 0xdc00));
                }
            }
        }
        Some(first)
    }

    fn match_string(&mut self, s: &str, ignore_case: bool) -> bool {
        for expected in s.encode_utf16() {
            let Some(actual) = self.next() else { return false };
            if ignore_case {
                if to_upper(actual) != to_upper(expected) {
                    return false;
                }
            } else if actual != expected {
                return false;
            }
        }
        true
    }

    fn terminal_node(&mut self, start: usize, length: usize) {
        self.bindings.push(Rc::new(Cst { ctor: Ctor::Terminal, start, end: start + length, children: Vec::new() }));
    }

    // ------------------------------------------------------------------
    // pexprs-eval.js
    // ------------------------------------------------------------------

    fn eval_expr(&mut self, expr: &'static PExpr) -> bool {
        match expr {
            PExpr::Any => {
                let orig_pos = self.pos;
                match self.next_code_point() {
                    Some(cp) => {
                        self.terminal_node(orig_pos, if cp > 0xffff { 2 } else { 1 });
                        true
                    }
                    None => {
                        self.process_failure(orig_pos, expr);
                        false
                    }
                }
            }
            PExpr::End => {
                let orig_pos = self.pos;
                if self.pos >= self.input.len() {
                    self.terminal_node(orig_pos, 0);
                    true
                } else {
                    self.process_failure(orig_pos, expr);
                    false
                }
            }
            PExpr::Terminal(obj) => {
                let orig_pos = self.pos;
                if !self.match_string(obj, false) {
                    self.process_failure(orig_pos, expr);
                    false
                } else {
                    self.terminal_node(orig_pos, self.pos - orig_pos);
                    true
                }
            }
            PExpr::CaseInsensitive(obj) => {
                let orig_pos = self.pos;
                if !self.match_string(obj, true) {
                    self.process_failure(orig_pos, expr);
                    false
                } else {
                    self.terminal_node(orig_pos, self.pos - orig_pos);
                    true
                }
            }
            PExpr::Range(from, to) => {
                let orig_pos = self.pos;
                // A range of single characters matches one 16-bit code unit.
                let cp = self.next().map(|c| c as u32);
                let from = from.chars().next().map_or(0, |c| c as u32);
                let to = to.chars().next().map_or(0, |c| c as u32);
                match cp {
                    Some(cp) if from <= cp && cp <= to => {
                        self.terminal_node(orig_pos, 1);
                        true
                    }
                    _ => {
                        self.process_failure(orig_pos, expr);
                        false
                    }
                }
            }
            PExpr::Lex(inner) => {
                self.in_lexified_context_stack.push(true);
                let ans = self.eval(inner);
                self.in_lexified_context_stack.pop();
                ans
            }
            PExpr::Alt(terms) => terms.iter().any(|term| self.eval(term)),
            PExpr::Seq(factors) => factors.iter().all(|factor| self.eval(factor)),
            PExpr::Iter(inner, min_num_matches, max_num_matches, arity, _) => {
                let orig_pos = self.pos;
                let arity = *arity;
                let mut cols: Vec<Vec<Rc<Cst>>> = (0..arity).map(|_| Vec::new()).collect();
                let mut num_matches = 0;
                let mut prev_pos = orig_pos;
                while num_matches < *max_num_matches && self.eval(inner) {
                    if self.pos == prev_pos {
                        // Ohm's kleeneExprHasNullableOperand, which it also refuses when the
                        // grammar is read: no rule repeats an expression that can match nothing.
                        unreachable!("nullable expression is not allowed here");
                    }
                    prev_pos = self.pos;
                    num_matches += 1;
                    let row = self.bindings.split_off(self.bindings.len() - arity);
                    for (col, node) in cols.iter_mut().zip(row) {
                        col.push(node);
                    }
                }
                if num_matches < *min_num_matches {
                    return false;
                }
                let mut start = orig_pos;
                let mut end = orig_pos;
                if num_matches > 0 {
                    start = cols[0][0].start;
                    end = cols[arity - 1].last().unwrap().end;
                }
                for children in cols {
                    self.bindings.push(Rc::new(Cst { ctor: Ctor::Iter, start, end, children }));
                }
                true
            }
            PExpr::Not(inner) => {
                // Right now we're just throwing away all of the failures that happen inside a
                // `not`, and recording `this` as a failed expression.
                let orig_pos = self.pos;
                self.push_failures_info();
                let ans = self.eval(inner);
                self.pop_failures_info();
                if ans {
                    self.process_failure(orig_pos, expr);
                    return false;
                }
                self.pos = orig_pos;
                true
            }
            PExpr::Lookahead(inner) => {
                let orig_pos = self.pos;
                if self.eval(inner) {
                    self.pos = orig_pos;
                    true
                } else {
                    false
                }
            }
            PExpr::Apply(rule) => self.eval_apply(*rule, expr),
            PExpr::UnicodeChar(category) => {
                let orig_pos = self.pos;
                if let Some(c) = self.next_code_point().and_then(char::from_u32) {
                    if unicode_char(category, c) {
                        self.terminal_node(orig_pos, c.len_utf16());
                        return true;
                    }
                }
                self.process_failure(orig_pos, expr);
                false
            }
        }
    }

    fn eval_apply(&mut self, app: Rule, expr: &'static PExpr) -> bool {
        let pos = self.pos;
        let pos_info = self.pos_info(pos);
        if pos_info.application_memo_key_stack.contains(&app) {
            // This rule is already active at this position, i.e., it is left-recursive.
            return self.handle_cycle(app);
        }

        if let Some(memo_rec) = pos_info.memo.get(&app).cloned() {
            if pos_info.should_use_memoized_result(&memo_rec.borrow()) {
                if self.has_necessary_info(&memo_rec.borrow()) {
                    return self.use_memoized_result(&memo_rec);
                }
                self.pos_info(pos).memo.remove(&app);
            }
        }
        self.really_eval(app, expr)
    }

    fn handle_cycle(&mut self, app: Rule) -> bool {
        let pos = self.pos;
        let pos_info = self.pos_info(pos);
        let mut memo_rec = pos_info.memo.get(&app).cloned();

        let known = pos_info
            .current_left_recursion
            .as_ref()
            .is_some_and(|lr| lr.borrow().left_recursion.as_ref().is_some_and(|l| l.head_application == app));
        if known {
            // We already know about this left recursion, but it's possible there are "involved
            // applications" that we don't already know about, so...
            if let Some(memo_rec) = &memo_rec {
                pos_info.update_involved_application_memo_keys(memo_rec);
            }
        } else if memo_rec.is_none() {
            // New left recursion detected! Memoize a failure to try to get a seed parse.
            let rec = Rc::new(RefCell::new(MemoRec {
                match_length: 0,
                value: None,
                rightmost_failure_offset: -1,
                failures_at_rightmost_position: None,
                left_recursion: None,
            }));
            pos_info.memo.insert(app, rec.clone());
            pos_info.start_left_recursion(app, &rec);
            memo_rec = Some(rec);
        }
        match memo_rec {
            Some(memo_rec) => self.use_memoized_result(&memo_rec),
            None => false,
        }
    }

    fn really_eval(&mut self, app: Rule, expr: &'static PExpr) -> bool {
        let orig_pos = self.pos;
        let info = app.info();

        self.enter_application(orig_pos, app);

        if info.description.is_some() {
            self.push_failures_info();
        }

        let mut value = self.eval_once(app, &info.body);
        let current_lr = self.pos_info(orig_pos).current_left_recursion.clone();
        let is_head_of_left_recursion = current_lr
            .as_ref()
            .is_some_and(|lr| lr.borrow().left_recursion.as_ref().is_some_and(|l| l.head_application == app));
        let mut memo_rec: Option<MemoRef> = None;

        if is_head_of_left_recursion {
            let current_lr = current_lr.unwrap();
            value = self.grow_seed_result(app, &info.body, orig_pos, &current_lr, value);
            self.pos_info(orig_pos).end_left_recursion();
            current_lr.borrow_mut().rightmost_failure_offset = self.get_rightmost_failure_offset();
            self.pos_info(orig_pos).memo.insert(app, current_lr.clone());
            memo_rec = Some(current_lr);
        } else if !current_lr.as_ref().is_some_and(|lr| lr.borrow().is_involved(app)) {
            // This application is not involved in left recursion, so it's ok to memoize it.
            let rec = Rc::new(RefCell::new(MemoRec {
                match_length: self.pos - orig_pos,
                value: value.clone(),
                failures_at_rightmost_position: self.recorded_failures.clone(),
                rightmost_failure_offset: self.get_rightmost_failure_offset(),
                left_recursion: None,
            }));
            self.pos_info(orig_pos).memo.insert(app, rec.clone());
            memo_rec = Some(rec);
        }
        let succeeded = value.is_some();

        if info.description.is_some() {
            self.pop_failures_info();
            if !succeeded {
                self.process_failure(orig_pos, expr);
            }
            if let Some(memo_rec) = &memo_rec {
                memo_rec.borrow_mut().failures_at_rightmost_position = self.recorded_failures.clone();
            }
        }

        self.exit_application(orig_pos, value);

        succeeded
    }

    fn eval_once(&mut self, app: Rule, body: &'static PExpr) -> Option<Rc<Cst>> {
        let orig_pos = self.pos;
        if self.eval(body) {
            let arity = body.get_arity();
            let children = self.bindings.split_off(self.bindings.len() - arity);
            Some(Rc::new(Cst { ctor: Ctor::Rule(app), start: orig_pos, end: self.pos, children }))
        } else {
            None
        }
    }

    fn grow_seed_result(
        &mut self,
        app: Rule,
        body: &'static PExpr,
        orig_pos: usize,
        lr_memo_rec: &MemoRef,
        mut new_value: Option<Rc<Cst>>,
    ) -> Option<Rc<Cst>> {
        new_value.as_ref()?;

        loop {
            {
                let mut rec = lr_memo_rec.borrow_mut();
                rec.match_length = self.pos - orig_pos;
                rec.value = new_value.take();
                rec.failures_at_rightmost_position = self.recorded_failures.clone();
            }
            self.pos = orig_pos;
            new_value = self.eval_once(app, body);
            if self.pos - orig_pos <= lr_memo_rec.borrow().match_length {
                break;
            }
        }
        let rec = lr_memo_rec.borrow();
        self.pos = orig_pos + rec.match_length;
        rec.value.clone()
    }
}

/// JavaScript's `toUpperCase` of one UTF-16 code unit, for the characters a
/// case-insensitive terminal of this grammar can meet
pub(super) fn to_upper(unit: u16) -> u16 {
    match char::from_u32(unit as u32) {
        Some(c) => {
            let mut upper = c.to_uppercase();
            match (upper.next(), upper.next()) {
                (Some(u), None) if (u as u32) <= 0xffff => u as u16,
                _ => unit,
            }
        }
        None => unit,
    }
}

/// `\p{Ll}`, `\p{Lu}`, and Ohm's `Ltmo`: `\p{Lt}|\p{Lm}|\p{Lo}`
pub(super) fn unicode_char(category: &str, c: char) -> bool {
    use unicode_general_category::{get_general_category, GeneralCategory::*};
    let actual = get_general_category(c);
    match category {
        "Ll" => actual == LowercaseLetter,
        "Lu" => actual == UppercaseLetter,
        "Ltmo" => matches!(actual, TitlecaseLetter | ModifierLetter | OtherLetter),
        _ => false,
    }
}

// ============================================================================
// Matching, and the message of a failed match
// ============================================================================

/// A failed match: where, and what was expected there.
pub struct MatchFailure {
    pub rightmost_failure_position: usize,
    pub expected_text: String,
    /// `Line L, col C:`, the lines around the place with a caret under it,
    /// and `Expected ...`
    pub message: String,
    pub short_message: String,
}

/// `grammar.match(input, startRule)`
pub fn match_input(input: &[u16], start: Rule) -> Result<Rc<Cst>, MatchFailure> {
    let mut memo_table = MemoTable::new(input);
    let result = MatchState::new(input, &mut memo_table, start, None).get_match_result();
    if let Some(cst) = result.cst {
        return Ok(cst);
    }
    // The failures at the rightmost position are recorded in a second pass
    // over the same memo table.
    let pos = result.rightmost_failure_position;
    let with_failures = MatchState::new(input, &mut memo_table, start, Some(pos)).get_match_result();
    let failures: Vec<Failure> =
        with_failures.rightmost_failures.unwrap_or_default().into_iter().filter(|f| !f.fluffy).collect();

    let mut expected_text = String::new();
    for (idx, failure) in failures.iter().enumerate() {
        if idx > 0 {
            if idx == failures.len() - 1 {
                expected_text.push_str(if failures.len() > 2 { ", or " } else { " or " });
            } else {
                expected_text.push_str(", ");
            }
        }
        expected_text.push_str(&failure.to_string());
    }

    let pos = pos.max(0) as usize;
    let info = get_line_and_column(input, pos);
    Err(MatchFailure {
        rightmost_failure_position: pos,
        message: format!("{}Expected {expected_text}", info.to_message()),
        short_message: format!("Line {}, col {}: expected {expected_text}", info.line_num, info.col_num),
        expected_text,
    })
}

pub struct LineAndColumn {
    pub line_num: usize,
    pub col_num: usize,
    pub line: String,
    pub prev_line: Option<String>,
    pub next_line: Option<String>,
}

fn index_of(input: &[u16], unit: u16, from: usize) -> Option<usize> {
    if from >= input.len() {
        return None;
    }
    input[from..].iter().position(|u| *u == unit).map(|i| i + from)
}

fn text(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

/// The line and column information for the given offset in `input`
pub fn get_line_and_column(input: &[u16], offset: usize) -> LineAndColumn {
    const NL: u16 = b'\n' as u16;
    const CR: u16 = b'\r' as u16;
    let mut line_num = 1;
    let mut col_num = 1;

    let mut curr_offset = 0;
    let mut line_start_offset = 0;

    let mut next_line = None;
    let mut prev_line = None;
    let mut prev_line_start_offset: Option<usize> = None;

    while curr_offset < offset {
        let c = input.get(curr_offset).copied();
        curr_offset += 1;
        if c == Some(NL) {
            line_num += 1;
            col_num = 1;
            prev_line_start_offset = Some(line_start_offset);
            line_start_offset = curr_offset;
        } else if c != Some(CR) {
            col_num += 1;
        }
    }

    let strip_cr_end = |units: &[u16]| -> String {
        let units = if units.last() == Some(&CR) { &units[..units.len() - 1] } else { units };
        text(units)
    };

    // Find the end of the target line.
    let line_start_offset = line_start_offset.min(input.len());
    let line_end_offset = match index_of(input, NL, line_start_offset) {
        None => input.len(),
        Some(line_end_offset) => {
            // Get the next line.
            let next = match index_of(input, NL, line_end_offset + 1) {
                None => &input[line_end_offset..],
                Some(next_line_end_offset) => &input[line_end_offset..next_line_end_offset],
            };
            // Strip leading and trailing EOL char(s).
            let next = if next.first() == Some(&NL) {
                &next[1..]
            } else if next.len() >= 2 && next[0] == CR && next[1] == NL {
                &next[2..]
            } else {
                next
            };
            next_line = Some(strip_cr_end(next));
            line_end_offset
        }
    };

    // Get the previous line.
    if let Some(prev_line_start_offset) = prev_line_start_offset {
        // Strip trailing EOL char(s).
        let mut prev = &input[prev_line_start_offset..line_start_offset];
        if prev.last() == Some(&NL) {
            prev = &prev[..prev.len() - 1];
            if prev.last() == Some(&CR) {
                prev = &prev[..prev.len() - 1];
            }
        }
        prev_line = Some(text(prev));
    }

    // Get the target line, stripping a trailing carriage return if necessary.
    let line = strip_cr_end(&input[line_start_offset..line_end_offset]);

    LineAndColumn { line_num, col_num, line, prev_line, next_line }
}

impl LineAndColumn {
    /// The formatted message: `Line 1, col 5:`, the lines, and the caret
    pub fn to_message(&self) -> String {
        let mut sb = format!("Line {}, col {}:\n", self.line_num, self.col_num);

        // The previous, current, and next line numbers as strings of equal length.
        let numbers = [
            if self.prev_line.is_none() { 0 } else { self.line_num - 1 },
            self.line_num,
            if self.next_line.is_none() { 0 } else { self.line_num + 1 },
        ];
        let strings: Vec<String> = numbers.iter().map(|n| n.to_string()).collect();
        let max_len = strings.iter().map(|s| s.len()).max().unwrap_or(0);
        let line_numbers: Vec<String> = strings.iter().map(|s| format!("{s:>max_len$}")).collect();

        // Include the previous line for context if possible.
        if let Some(prev_line) = &self.prev_line {
            sb.push_str(&format!("  {} | {prev_line}\n", line_numbers[0]));
        }
        // Line that the error occurred on.
        sb.push_str(&format!("> {} | {}\n", line_numbers[1], self.line));

        // The line that points to the offset: blank, with a `^` copied onto it.
        let line_len = self.line.encode_utf16().count();
        let mut indication_line: Vec<char> = vec![' '; line_len + 1];
        if self.col_num - 1 < indication_line.len() {
            indication_line[self.col_num - 1] = '^';
        }
        let gutter_width = 2 + line_numbers[1].len() + 3;
        sb.push_str(&" ".repeat(gutter_width));
        let indication_line: String = indication_line.into_iter().collect();
        sb.push_str(indication_line.trim_end_matches(' '));
        sb.push('\n');

        // Include the next line for context if possible.
        if let Some(next_line) = &self.next_line {
            sb.push_str(&format!("  {} | {next_line}\n", line_numbers[2]));
        }
        sb
    }
}
