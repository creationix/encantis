//! The matcher a parse runs first: the same grammar table (`grammar.rs`), the
//! same tree, and nothing about failures.
//!
//! `ohm.rs` is the port of Ohm's matcher, and what a syntax error says is
//! its second pass. A text that parses needs none of that, so `parse` matches
//! with this one first and goes to `ohm.rs` only when it fails (to fail there
//! again, with Ohm's message). What this matcher must get right is therefore
//! one thing: for a text Ohm matches, the tree Ohm gives; for any other, to
//! fail.
//!
//! It is the same PEG, read from the same table, with what the table allows
//! worked out once (`Program`):
//!
//! - **What an expression can start with** (`may`): the characters an
//!   expression can succeed on, by the character at the position or, where
//!   the expression skips whitespace before its tokens, the one after the
//!   whitespace. An alternative, a rule or an iteration that cannot succeed
//!   on the character there is not tried. Only a failure is skipped, and a
//!   failure leaves nothing behind here.
//! - **Whitespace** (`skip`) is skipped by a loop written for the grammar's
//!   `space` rule (blanks, `//` and `/* */`), with no tree for it: nothing
//!   reads the tree of the whitespace before a token. `spaces_as_expected`
//!   checks that the grammar's rule is the one the loop is written for.
//! - **Left recursion.** Every left-recursive rule of the grammar has the
//!   shape `X = X op Y -- case | Y`. Ohm matches `Y`, then grows the seed by
//!   matching the case with the seed as its `X` for as long as that gets
//!   longer; that is a loop, and the nodes are the same: `X(Y)`, then
//!   `X(X_case(X(Y), op, Y))`, and so on. `find_left_assoc` checks the shape
//!   and what the equivalence needs; a grammar with any other left recursion
//!   is not matched here at all (`supported`). Without Ohm's left recursion a
//!   rule's match at a position is a function of the position, so which
//!   matches are remembered is free to choose.
//! - **The memo table** (`Memo`) is a cache of fixed size, keyed by position
//!   and rule, kept from one parse to the next (`Scratch`): a match that
//!   falls out of it is matched again, which gives the same. What is asked for twice is nearly always asked for again soon (an
//!   alternative that failed, and the next one starting the same way); a text
//!   made so that it is not costs more matching, and past a bound (`budget`)
//!   this matcher gives up and leaves the text to `ohm.rs`. Small lexical
//!   rules (a keyword, a character class) are not remembered at all.
//! - **The tree** is two vectors (`Tree`): nodes, and the ids of their
//!   children. A node costs no allocation.
//! - **Nodes no action reads** are left out (`ELIDE`): a rule that has no
//!   action is its only child, to the actions, so where that child is a
//!   rule's node with the same text the child stands for it. `a` is a
//!   `PostfixExpr` node in the tree, not fifteen nodes down to one. Only the
//!   stack of names in the message of an error inside the actions could tell,
//!   and `parse` finds such an error again with `ohm.rs`.
//! - **Rules nothing reads the inside of** (`OPAQUE`: an identifier, a
//!   keyword, the digits of a number) are matched without building their
//!   children (`eval_quiet`), and so is what follows a `~`. There a character
//!   class (`yes1`: the ASCII characters an expression matches as exactly one
//!   character, whatever follows) is one lookup.
//!
//! Positions are UTF-16 code unit offsets, as in `ohm.rs`.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::OnceLock;

use super::grammar::{Rule, RULES, START};
use super::ohm::{self, Ctor, PExpr};

// ============================================================================
// The tree
// ============================================================================

#[derive(Clone, Copy)]
struct NodeData {
    start: u32,
    end: u32,
    /// Where its children's ids start in `Tree::kids`, and how many
    kids: u32,
    len: u32,
    ctor: Ctor,
}

/// The concrete syntax tree of a match: Ohm's nodes, in two vectors.
pub struct Tree {
    nodes: Vec<NodeData>,
    kids: Vec<u32>,
    root: u32,
}

/// A node of the tree: an application of a rule with the nodes of its body,
/// a terminal, or the matches of one column of an iteration (`x*`, `x+`,
/// `x?`). `start..end` is its text.
#[derive(Clone, Copy)]
pub struct Cst<'a> {
    tree: &'a Tree,
    id: u32,
    pub ctor: Ctor,
    pub start: usize,
    pub end: usize,
}

/// The children of a node
#[derive(Clone, Copy)]
pub struct Kids<'a> {
    tree: &'a Tree,
    ids: &'a [u32],
}

impl Tree {
    fn new() -> Tree {
        Tree { nodes: Vec::new(), kids: Vec::new(), root: 0 }
    }

    fn push(&mut self, ctor: Ctor, start: usize, end: usize, kids: &[u32]) -> u32 {
        let id = self.nodes.len() as u32;
        self.nodes.push(NodeData { start: start as u32, end: end as u32, kids: self.kids.len() as u32, len: kids.len() as u32, ctor });
        self.kids.extend_from_slice(kids);
        id
    }

    fn node(&self, id: u32) -> Cst<'_> {
        let data = &self.nodes[id as usize];
        Cst { tree: self, id, ctor: data.ctor, start: data.start as usize, end: data.end as usize }
    }

    pub fn root(&self) -> Cst<'_> {
        self.node(self.root)
    }

    /// Ohm gives the root node all of the input from where it starts: the
    /// whitespace and comments after it too.
    pub fn end_root_at(&mut self, end: usize) {
        self.nodes[self.root as usize].end = end as u32;
    }

    /// The tree of `ohm.rs`'s nodes
    pub fn from_cst(cst: &Rc<ohm::Cst>) -> Tree {
        fn copy(tree: &mut Tree, cst: &ohm::Cst) -> u32 {
            let kids: Vec<u32> = cst.children.iter().map(|c| copy(tree, c)).collect();
            tree.push(cst.ctor, cst.start, cst.end, &kids)
        }
        let mut tree = Tree::new();
        tree.root = copy(&mut tree, cst);
        tree
    }
}

impl<'a> Cst<'a> {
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

    pub fn children(&self) -> Kids<'a> {
        let data = &self.tree.nodes[self.id as usize];
        Kids { tree: self.tree, ids: &self.tree.kids[data.kids as usize..(data.kids + data.len) as usize] }
    }

    pub fn child(&self, i: usize) -> Cst<'a> {
        self.children().at(i)
    }
}

impl<'a> Kids<'a> {
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn at(&self, i: usize) -> Cst<'a> {
        self.tree.node(self.ids[i])
    }

    pub fn first(&self) -> Option<Cst<'a>> {
        self.ids.first().map(|id| self.tree.node(*id))
    }

    pub fn last(&self) -> Option<Cst<'a>> {
        self.ids.last().map(|id| self.tree.node(*id))
    }

    pub fn iter(&self) -> KidsIter<'a> {
        KidsIter { tree: self.tree, ids: self.ids.iter() }
    }
}

pub struct KidsIter<'a> {
    tree: &'a Tree,
    ids: std::slice::Iter<'a, u32>,
}

impl<'a> Iterator for KidsIter<'a> {
    type Item = Cst<'a>;
    fn next(&mut self) -> Option<Cst<'a>> {
        self.ids.next().map(|id| self.tree.node(*id))
    }
}

impl<'a> IntoIterator for Kids<'a> {
    type Item = Cst<'a>;
    type IntoIter = KidsIter<'a>;
    fn into_iter(self) -> KidsIter<'a> {
        self.iter()
    }
}

// ============================================================================
// Sets of characters
// ============================================================================

/// A set of the characters a position can hold: an ASCII character by its
/// code, any other code unit (`NON_ASCII`), and the end of the input (`EOF`).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Set([u64; 3]);

const NON_ASCII: usize = 128;
const EOF: usize = 129;
const CLASSES: usize = 130;
const NO_DISPATCH: u32 = u32::MAX;
const ALL_ASCII: u128 = u128::MAX;

impl Set {
    const EMPTY: Set = Set([0; 3]);
    const ALL: Set = Set([!0, !0, 3]);

    fn has(&self, class: usize) -> bool {
        (self.0[class >> 6] >> (class & 63)) & 1 != 0
    }

    fn with(mut self, class: usize) -> Set {
        self.0[class >> 6] |= 1 << (class & 63);
        self
    }

    fn union(self, other: Set) -> Set {
        Set([self.0[0] | other.0[0], self.0[1] | other.0[1], self.0[2] | other.0[2]])
    }

    fn inter(self, other: Set) -> Set {
        Set([self.0[0] & other.0[0], self.0[1] & other.0[1], self.0[2] & other.0[2]])
    }

    fn ascii(&self) -> u128 {
        self.0[0] as u128 | (self.0[1] as u128) << 64
    }
}

// ============================================================================
// The grammar, worked out
// ============================================================================

#[derive(Clone, Copy)]
enum Op {
    Any,
    End,
    /// Its text: `units[at..at + len]`
    Terminal { at: u32, len: u32 },
    CaseInsensitive { at: u32, len: u32 },
    Range(u32, u32),
    UnicodeChar(&'static str),
    /// Its terms: `lists[at..at + len]`; and, where it has several, which
    /// of them can succeed on each character: `dispatch[by * CLASSES + class]`
    Alt { at: u32, len: u32, by: u32 },
    Seq { at: u32, len: u32 },
    Iter { inner: u32, min: u32, max: u32, arity: u32 },
    Not(u32),
    Lookahead(u32),
    Lex(u32),
    Apply(Rule),
}

struct Expr {
    op: Op,
    /// Whitespace is skipped before it: a token or an application, between
    /// the tokens of a syntactic rule
    skip: bool,
    /// Whether `may` is about the character after the whitespace at the
    /// position (it is part of a syntactic rule, outside `#(...)`), or about
    /// the character at the position
    syn_frame: bool,
    /// Whether `may` is looked at before the expression is tried
    check: bool,
    /// It cannot succeed on a character that is not in this set.
    may: Set,
    /// The ASCII characters it matches as exactly that one character,
    /// whatever follows. Only of an expression that skips no whitespace.
    yes1: [u64; 2],
}

/// Whether a set of ASCII characters has the code unit
#[inline]
fn has_ascii(set: &[u64; 2], unit: u16) -> bool {
    unit < 128 && (set[(unit >> 6) as usize] >> (unit & 63)) & 1 != 0
}

/// `X = X op Y -- case | Y`
struct LeftAssoc {
    case: Rule,
    /// The application of Y, in X's body
    operand: u32,
    /// What follows X in the case: `lists[at..at + len]`
    rest_at: u32,
    rest_len: u32,
}

struct RuleProg {
    body: u32,
    memo: bool,
    opaque: bool,
    elide: bool,
    left: Option<LeftAssoc>,
    /// A parse cannot start here: the case of a left-recursive rule, which
    /// is matched as part of its rule only.
    no_start: bool,
}

struct Program {
    exprs: Vec<Expr>,
    lists: Vec<u32>,
    units: Vec<u16>,
    rules: Vec<RuleProg>,
    /// For an alternation with a table, and for each character, where in
    /// `lists` the terms that can succeed on it are, and how many
    dispatch: Vec<(u32, u32)>,
    /// `START[rule]`, for each rule
    starts: Vec<u32>,
    /// How many of `exprs` are of the bodies of rules: the starts come after.
    body_exprs: usize,
    supported: bool,
}

/// The rules whose children no action reads: the action of the rule, or of
/// the rule it is part of, takes its text or only asks whether it is there.
/// Each is lexical and applies lexical rules only (`Program::new` checks).
const OPAQUE: &[Rule] = &[
    Rule::ident,
    Rule::typeIdent,
    Rule::decimalLiteral,
    Rule::hexLiteral,
    Rule::binaryLiteral,
    Rule::octalLiteral,
    Rule::dozenalLiteral,
    Rule::floatLiteral,
    Rule::r#if,
    Rule::elif,
    Rule::r#else,
    Rule::r#while,
    Rule::r#for,
    Rule::r#in,
    Rule::r#loop,
    Rule::r#match,
    Rule::r#break,
    Rule::r#continue,
    Rule::r#return,
    Rule::when,
    Rule::defer,
    Rule::func,
    Rule::r#let,
    Rule::set,
    Rule::global,
    Rule::data,
    Rule::def,
    Rule::r#type,
    Rule::r#enum,
    Rule::import,
    Rule::export,
    Rule::memory,
    Rule::inline,
    Rule::r#mut,
    Rule::r#as,
    Rule::r#true,
    Rule::r#false,
    Rule::int,
    Rule::float,
    Rule::sizeof,
    Rule::comptime,
    Rule::host,
    Rule::assert,
];

/// The rules that have no action and are their only child, to the actions
/// (the last arm of `Actions::to_ast`), and that no action looks at as a
/// child but to ask for its AST or its text: where such a rule's node would
/// have one child, a rule's node with the same text, the tree has the child
/// in its place.
const ELIDE: &[Rule] = &[
    Rule::Declaration,
    Rule::ImportDecl,
    Rule::ImportItem,
    Rule::ExportDecl,
    Rule::Exportable,
    Rule::FuncDecl,
    Rule::FuncSignature,
    Rule::Param_plain,
    Rule::Param,
    Rule::Field,
    Rule::Body_block,
    Rule::Body,
    Rule::DefDecl,
    Rule::DataDecl,
    Rule::MemoryDecl,
    Rule::TestDecl,
    Rule::TestItem,
    Rule::Type_base,
    Rule::Type,
    Rule::BaseType_comptimeScalar,
    Rule::BaseType_rangedPrimitive,
    Rule::BaseType_primitive,
    Rule::BaseType_named,
    Rule::BaseType,
    Rule::TypeArg,
    Rule::ComptimeType,
    Rule::Statement,
    Rule::LetStmt,
    Rule::SetStmt,
    Rule::ForBinding,
    Rule::AccessSuffix,
    Rule::Pattern,
    Rule::PatternElem,
    Rule::Expr,
    Rule::CoalesceExpr,
    Rule::OrExpr,
    Rule::AndExpr,
    Rule::NotExpr,
    Rule::CompareExpr,
    Rule::BitOrExpr,
    Rule::BitXorExpr,
    Rule::BitAndExpr,
    Rule::ShiftExpr,
    Rule::AddExpr,
    Rule::MulExpr,
    Rule::UnaryExpr,
    Rule::CastExpr,
    Rule::PostfixOp,
    Rule::TemplateLiteral,
    Rule::ArrayLiteral,
    Rule::IfExpr,
    Rule::ElifBranch,
    Rule::MatchPattern,
    Rule::MatchPatternElem,
    Rule::Arg,
    Rule::literal,
    Rule::numberLiteral,
    Rule::stringLiteral,
];

#[derive(Clone, Copy, PartialEq)]
struct Info {
    /// It can succeed having taken nothing but whitespace.
    nullable: bool,
    /// What it can start with where it succeeds having taken more
    first_ne: Set,
    may: Set,
}

/// For each rule, the rules it applies
type Applied = Vec<Vec<u16>>;

/// Whether each rule comes back to itself through the rules it applies:
/// Tarjan's strongly connected components, of which a rule is in one with
/// another rule, or applies itself.
fn cyclic(applied: &Applied) -> Vec<bool> {
    struct State<'a> {
        applied: &'a Applied,
        index: Vec<u32>,
        low: Vec<u32>,
        on_stack: Vec<bool>,
        stack: Vec<u16>,
        next: u32,
        cyclic: Vec<bool>,
    }
    fn connect(s: &mut State, v: usize) {
        s.index[v] = s.next;
        s.low[v] = s.next;
        s.next += 1;
        s.stack.push(v as u16);
        s.on_stack[v] = true;
        for i in 0..s.applied[v].len() {
            let w = s.applied[v][i] as usize;
            if s.index[w] == 0 {
                connect(s, w);
                s.low[v] = s.low[v].min(s.low[w]);
            } else if s.on_stack[w] {
                s.low[v] = s.low[v].min(s.index[w]);
            }
        }
        if s.low[v] == s.index[v] {
            let alone = s.stack.last() == Some(&(v as u16));
            while let Some(w) = s.stack.pop() {
                s.on_stack[w as usize] = false;
                s.cyclic[w as usize] = !alone || s.applied[w as usize].contains(&w);
                if w as usize == v {
                    break;
                }
            }
        }
    }
    let count = applied.len();
    let mut state = State {
        applied,
        index: vec![0; count],
        low: vec![0; count],
        on_stack: vec![false; count],
        stack: Vec::new(),
        next: 1,
        cyclic: vec![false; count],
    };
    for v in 0..count {
        if state.index[v] == 0 {
            connect(&mut state, v);
        }
    }
    state.cyclic
}

/// Whether `from` reaches `to` through the rules it applies
fn reaches(applied: &Applied, from: usize, to: usize) -> bool {
    let mut seen = vec![false; applied.len()];
    let mut todo = vec![from];
    while let Some(rule) = todo.pop() {
        for next in &applied[rule] {
            let next = *next as usize;
            if next == to {
                return true;
            }
            if !std::mem::replace(&mut seen[next], true) {
                todo.push(next);
            }
        }
    }
    false
}

/// Spreads a mark from the rules that have it to the rules that apply them.
fn spread(applied: &Applied, marks: &mut [bool]) {
    loop {
        let mut changed = false;
        for (rule, applies) in applied.iter().enumerate() {
            if !marks[rule] && applies.iter().any(|r| marks[*r as usize]) {
                marks[rule] = true;
                changed = true;
            }
        }
        if !changed {
            return;
        }
    }
}

fn syntactic(rule: Rule) -> bool {
    rule.info().is_syntactic()
}

/// The rule of each index: `START[i]` is `Seq(&[Apply(rule), End])`.
fn rule_at(i: usize) -> Rule {
    match &START[i] {
        PExpr::Seq([PExpr::Apply(rule), _]) => *rule,
        _ => unreachable!("the start of a rule"),
    }
}

/// Whether whitespace is what `skip` is written for:
///
/// ```text
/// spaces = space*
/// space := " " | "\t" | "\n" | "\r" | comment
/// comment = lineComment | blockComment
/// lineComment = "//" (~"\n" any)*
/// blockComment = "/*" (~"*/" any)* "*/"
/// ```
fn spaces_as_expected() -> bool {
    use PExpr::*;
    fn term(e: &PExpr, s: &str) -> bool {
        matches!(e, Terminal(t) if *t == s)
    }
    fn applies(e: &PExpr, rule: Rule) -> bool {
        matches!(e, Apply(r) if *r == rule)
    }
    fn any_but(e: &PExpr, stop: &str) -> bool {
        matches!(e, Iter(Seq([Not(n), a]), 0, usize::MAX, 1, '*') if term(n, stop) && applies(a, Rule::any))
    }
    matches!(&Rule::spaces.info().body, Iter(a, 0, usize::MAX, 1, '*') if applies(a, Rule::space))
        && matches!(&Rule::space.info().body, Alt([a, b, c, d, e])
            if term(a, " ") && term(b, "\t") && term(c, "\n") && term(d, "\r") && applies(e, Rule::comment))
        && matches!(&Rule::comment.info().body, Alt([a, b]) if applies(a, Rule::lineComment) && applies(b, Rule::blockComment))
        && matches!(&Rule::lineComment.info().body, Seq([a, b]) if term(a, "//") && any_but(b, "\n"))
        && matches!(&Rule::blockComment.info().body, Seq([a, b, c]) if term(a, "/*") && any_but(b, "*/") && term(c, "*/"))
        && matches!(&Rule::any.info().body, Any)
}

struct Builder {
    exprs: Vec<Expr>,
    lists: Vec<u32>,
    units: Vec<u16>,
    bodies: Vec<u32>,
    seen: Vec<bool>,
}

impl Builder {
    // A rule is put in after the rules it applies, where it can be: one pass
    // over the expressions then works out nearly all there is to know.
    fn rule(&mut self, rule: Rule) {
        let i = rule as usize;
        if self.seen[i] {
            return;
        }
        self.seen[i] = true;
        let info = rule.info();
        self.bodies[i] = self.expr(&info.body, info.is_syntactic(), false);
    }

    fn list(&mut self, terms: &'static [PExpr], syn: bool, lexified: bool) -> (u32, u32) {
        let ids: Vec<u32> = terms.iter().map(|t| self.expr(t, syn, lexified)).collect();
        let at = self.lists.len() as u32;
        self.lists.extend_from_slice(&ids);
        (at, ids.len() as u32)
    }

    fn text(&mut self, s: &str) -> (u32, u32) {
        let at = self.units.len() as u32;
        self.units.extend(s.encode_utf16());
        (at, self.units.len() as u32 - at)
    }

    fn expr(&mut self, e: &'static PExpr, syn: bool, lexified: bool) -> u32 {
        let first = |s: &str| s.chars().next().map_or(0, |c| c as u32);
        let op = match e {
            PExpr::Any => Op::Any,
            PExpr::End => Op::End,
            PExpr::Terminal(s) => {
                let (at, len) = self.text(s);
                Op::Terminal { at, len }
            }
            PExpr::CaseInsensitive(s) => {
                let (at, len) = self.text(s);
                Op::CaseInsensitive { at, len }
            }
            PExpr::Range(from, to) => Op::Range(first(from), first(to)),
            PExpr::UnicodeChar(category) => Op::UnicodeChar(category),
            PExpr::Alt(terms) => {
                let (at, len) = self.list(terms, syn, lexified);
                Op::Alt { at, len, by: NO_DISPATCH }
            }
            PExpr::Seq(factors) => {
                let (at, len) = self.list(factors, syn, lexified);
                Op::Seq { at, len }
            }
            PExpr::Iter(inner, min, max, arity, _) => Op::Iter {
                inner: self.expr(inner, syn, lexified),
                min: *min as u32,
                max: (*max).min(u32::MAX as usize) as u32,
                arity: *arity as u32,
            },
            PExpr::Not(inner) => Op::Not(self.expr(inner, syn, lexified)),
            PExpr::Lookahead(inner) => Op::Lookahead(self.expr(inner, syn, lexified)),
            PExpr::Lex(inner) => Op::Lex(self.expr(inner, syn, true)),
            PExpr::Apply(rule) => {
                self.rule(*rule);
                Op::Apply(*rule)
            }
        };
        let syn_frame = syn && !lexified;
        self.exprs.push(Expr {
            op,
            skip: syn_frame && e.allows_skipping_preceding_space(),
            syn_frame,
            check: false,
            may: Set::ALL,
            yes1: [0; 2],
        });
        self.exprs.len() as u32 - 1
    }
}

impl Program {
    fn list(&self, at: u32, len: u32) -> &[u32] {
        &self.lists[at as usize..(at + len) as usize]
    }

    fn new() -> Program {
        let count = RULES.len();
        let mut b = Builder { exprs: Vec::new(), lists: Vec::new(), units: Vec::new(), bodies: vec![0; count], seen: vec![false; count] };
        for i in 0..count {
            b.rule(rule_at(i));
        }
        let body_exprs = b.exprs.len();
        let starts: Vec<u32> = (0..count).map(|i| b.expr(&START[i], syntactic(rule_at(i)), false)).collect();
        let rules = b.bodies.iter().map(|body| RuleProg { body: *body, memo: true, opaque: false, elide: false, left: None, no_start: false }).collect();
        let mut program = Program { exprs: b.exprs, lists: b.lists, units: b.units, dispatch: Vec::new(), rules, starts, body_exprs, supported: false };

        let infos = program.infos();
        let supported = count <= 512 && spaces_as_expected() && program.find_left_assoc(&infos);
        program.supported = supported;
        if !supported {
            return program;
        }
        let yes1 = program.yes1(&infos);
        for (i, expr) in program.exprs.iter_mut().enumerate() {
            expr.may = infos[i].may;
            expr.yes1 = [yes1[i] as u64, (yes1[i] >> 64) as u64];
            expr.check = expr.may != Set::ALL
                && matches!(expr.op, Op::Alt { .. } | Op::Seq { .. } | Op::Iter { .. } | Op::Apply(_) | Op::Lookahead(_) | Op::Lex(_));
        }
        program.choose_memo_and_opaque();
        program.dispatch_alternations();
        program
    }

    // An alternation of several terms looks its character up once, and
    // tries the terms that can succeed on it.
    fn dispatch_alternations(&mut self) {
        let mut terms: Vec<u32> = Vec::new();
        for id in 0..self.exprs.len() {
            let Op::Alt { at, len, .. } = self.exprs[id].op else { continue };
            if len < 3 {
                continue;
            }
            let by = (self.dispatch.len() / CLASSES) as u32;
            for class in 0..CLASSES {
                terms.clear();
                terms.extend(self.list(at, len).iter().copied().filter(|t| self.exprs[*t as usize].may.has(class)));
                // Most characters start the same terms as the one before.
                let entry = match self.dispatch.last() {
                    Some(&(at, len)) if class > 0 && self.list(at, len) == &terms[..] => (at, len),
                    _ => {
                        self.lists.extend_from_slice(&terms);
                        ((self.lists.len() - terms.len()) as u32, terms.len() as u32)
                    }
                };
                self.dispatch.push(entry);
            }
            self.exprs[id].op = Op::Alt { at, len, by };
            // The table says what `may` does.
            self.exprs[id].check = false;
        }
    }

    fn info(&self, id: usize, infos: &[Info]) -> Info {
        let x = &self.exprs[id];
        let one = |set: Set| Info { nullable: false, first_ne: set, may: set };
        match x.op {
            Op::Any => one(Set([!0, !0, 1])),
            Op::End => Info { nullable: true, first_ne: Set::EMPTY, may: Set::EMPTY.with(EOF) },
            Op::Terminal { at, len } => {
                if len == 0 {
                    Info { nullable: true, first_ne: Set::EMPTY, may: Set::ALL }
                } else {
                    one(Set::EMPTY.with(class(self.units[at as usize])))
                }
            }
            Op::CaseInsensitive { at, len } => {
                if len == 0 {
                    Info { nullable: true, first_ne: Set::EMPTY, may: Set::ALL }
                } else {
                    let upper = ohm::to_upper(self.units[at as usize]);
                    let mut set = Set::EMPTY.with(NON_ASCII);
                    for c in 0..128u16 {
                        if ohm::to_upper(c) == upper {
                            set = set.with(c as usize);
                        }
                    }
                    one(set)
                }
            }
            Op::Range(from, to) => {
                let mut set = Set::EMPTY;
                for c in from..=to.min(127) {
                    set = set.with(c as usize);
                }
                if to >= 128 {
                    set = set.with(NON_ASCII);
                }
                one(set)
            }
            Op::UnicodeChar(category) => {
                let mut set = Set::EMPTY.with(NON_ASCII);
                for c in 0..128u8 {
                    if ohm::unicode_char(category, c as char) {
                        set = set.with(c as usize);
                    }
                }
                one(set)
            }
            Op::Not(_) => Info { nullable: true, first_ne: Set::EMPTY, may: Set::ALL },
            Op::Lookahead(inner) => Info { nullable: true, first_ne: Set::EMPTY, may: infos[inner as usize].may },
            Op::Lex(inner) => {
                let inner = infos[inner as usize];
                // What is in #(...) starts at the position, whitespace or not.
                if x.syn_frame {
                    Info { nullable: inner.nullable, first_ne: Set::ALL, may: Set::ALL }
                } else {
                    inner
                }
            }
            Op::Iter { inner, min, .. } => {
                let inner = infos[inner as usize];
                Info { nullable: min == 0 || inner.nullable, first_ne: inner.first_ne, may: if min == 0 { Set::ALL } else { inner.may } }
            }
            Op::Alt { at, len, .. } => {
                let mut all = Info { nullable: false, first_ne: Set::EMPTY, may: Set::EMPTY };
                for term in self.list(at, len) {
                    let term = infos[*term as usize];
                    all = Info { nullable: all.nullable || term.nullable, first_ne: all.first_ne.union(term.first_ne), may: all.may.union(term.may) };
                }
                all
            }
            Op::Seq { at, len } => {
                // A factor that takes nothing leaves the next one the same
                // character to start with.
                let mut rest = Info { nullable: true, first_ne: Set::EMPTY, may: Set::ALL };
                for factor in self.list(at, len).iter().rev() {
                    let f = infos[*factor as usize];
                    rest = Info {
                        nullable: f.nullable && rest.nullable,
                        first_ne: if f.nullable { f.first_ne.union(f.may.inter(rest.first_ne)) } else { f.first_ne },
                        may: if f.nullable { f.may.inter(f.first_ne.union(rest.may)) } else { f.may },
                    };
                }
                rest
            }
            Op::Apply(rule) => {
                let body = infos[self.rules[rule as usize].body as usize];
                // A syntactic rule applied where whitespace is not skipped
                // skips it itself.
                if !x.syn_frame && syntactic(rule) {
                    Info { nullable: body.nullable, first_ne: Set::ALL, may: Set::ALL }
                } else {
                    body
                }
            }
        }
    }

    // The least sets the rules of `info` hold for: what is in one is there
    // because of a match that can happen.
    fn infos(&self) -> Vec<Info> {
        let mut infos = vec![Info { nullable: false, first_ne: Set::EMPTY, may: Set::EMPTY }; self.exprs.len()];
        loop {
            let mut changed = false;
            for id in 0..self.exprs.len() {
                let info = self.info(id, &infos);
                if info != infos[id] {
                    infos[id] = info;
                    changed = true;
                }
            }
            if !changed {
                return infos;
            }
        }
    }

    fn yes1(&self, infos: &[Info]) -> Vec<u128> {
        let mut yes = vec![0u128; self.exprs.len()];
        loop {
            let mut changed = false;
            for id in 0..self.exprs.len() {
                let x = &self.exprs[id];
                if x.syn_frame {
                    continue;
                }
                let now = match x.op {
                    Op::Any => ALL_ASCII,
                    Op::Terminal { at, len: 1 } if self.units[at as usize] < 128 => 1 << self.units[at as usize],
                    Op::Range(..) | Op::UnicodeChar(_) => infos[id].may.ascii(),
                    Op::Alt { at, len, .. } => {
                        let mut all = 0;
                        let mut none_before = ALL_ASCII;
                        for term in self.list(at, len) {
                            all |= none_before & yes[*term as usize];
                            none_before &= !infos[*term as usize].may.ascii();
                        }
                        all
                    }
                    Op::Seq { at, len } => match self.list(at, len).split_last() {
                        None => 0,
                        Some((last, before)) => {
                            let mut all = yes[*last as usize];
                            for factor in before {
                                match self.exprs[*factor as usize].op {
                                    Op::Not(inner) => all &= !infos[inner as usize].may.ascii(),
                                    _ => all = 0,
                                }
                            }
                            all
                        }
                    },
                    Op::Lex(inner) => yes[inner as usize],
                    Op::Apply(rule) if !syntactic(rule) => yes[self.rules[rule as usize].body as usize],
                    _ => 0,
                };
                if now != yes[id] {
                    yes[id] = now;
                    changed = true;
                }
            }
            if !changed {
                return yes;
            }
        }
    }

    /// The rules an expression applies: all of them, or those it can apply
    /// at the position it starts at (`leftmost`).
    fn applied(&self, id: u32, leftmost: bool, infos: &[Info], into: &mut Vec<u16>) {
        match self.exprs[id as usize].op {
            Op::Apply(rule) => into.push(rule as u16),
            Op::Alt { at, len, .. } => {
                for term in self.list(at, len) {
                    self.applied(*term, leftmost, infos, into);
                }
            }
            Op::Seq { at, len } => {
                for factor in self.list(at, len) {
                    self.applied(*factor, leftmost, infos, into);
                    if leftmost && !infos[*factor as usize].nullable {
                        break;
                    }
                }
            }
            Op::Iter { inner, .. } | Op::Not(inner) | Op::Lookahead(inner) | Op::Lex(inner) => self.applied(inner, leftmost, infos, into),
            _ => {}
        }
    }

    fn applied_by_rules(&self, leftmost: bool, infos: &[Info]) -> Applied {
        self.rules
            .iter()
            .map(|rule| {
                let mut rules = Vec::new();
                self.applied(rule.body, leftmost, infos, &mut rules);
                rules
            })
            .collect()
    }

    /// Finds the left-recursive rules, which must all be `X = X op Y -- case | Y`,
    /// and says whether they are. The loop `left_assoc` runs for one gives
    /// Ohm's tree because:
    ///
    /// - the case is applied in X's body only, so it is only ever tried with
    ///   X in progress at the same position, and a parse does not start at
    ///   it (`no_start`);
    /// - Y takes at least a character and does not come back to X or the case
    ///   at the position it starts at, and what follows X in the case takes at
    ///   least a character: nothing asks for X at the position while it grows
    ///   but the case;
    /// - whitespace is skipped before X wherever it is applied, so the case
    ///   and the X in it start where X does;
    /// - nothing else in the grammar is left-recursive.
    fn find_left_assoc(&mut self, infos: &[Info]) -> bool {
        let count = self.rules.len();
        // What each rule applies at the position it starts at
        let mut leftmost = self.applied_by_rules(true, infos);
        let left_recursive = cyclic(&leftmost);
        // How many times each rule is applied in the bodies of rules, and
        // whether it is applied somewhere whitespace is not skipped
        let mut applications = vec![0usize; count];
        let mut unskipped = vec![false; count];
        for (id, expr) in self.exprs.iter().enumerate() {
            if let Op::Apply(rule) = expr.op {
                if id < self.body_exprs {
                    applications[rule as usize] += 1;
                }
                unskipped[rule as usize] |= !expr.skip;
            }
        }
        for x in 0..count {
            if !left_recursive[x] {
                continue;
            }
            let rule = rule_at(x);
            let Op::Alt { at, len: 2, .. } = self.exprs[self.rules[x].body as usize].op else { continue };
            let operand = self.lists[at as usize + 1];
            let (Op::Apply(case), Op::Apply(y)) = (self.exprs[self.lists[at as usize] as usize].op, self.exprs[operand as usize].op) else {
                continue;
            };
            let Op::Seq { at, len } = self.exprs[self.rules[case as usize].body as usize].op else { continue };
            if len < 2 || !matches!(self.exprs[self.lists[at as usize] as usize].op, Op::Apply(r) if r == rule) {
                continue;
            }
            let rest = self.list(at + 1, len - 1);
            let fine = case != rule
                && y != rule
                && y != case
                && syntactic(rule)
                && syntactic(case)
                && applications[case as usize] == 1
                && !unskipped[x]
                && !infos[operand as usize].nullable
                && rest.iter().any(|f| !infos[*f as usize].nullable)
                && !reaches(&leftmost, y as usize, x)
                && !reaches(&leftmost, y as usize, case as usize);
            if !fine {
                continue;
            }
            self.rules[x].left = Some(LeftAssoc { case, operand, rest_at: at + 1, rest_len: len - 1 });
            self.rules[case as usize].no_start = true;
            // X no longer comes back to itself through its case.
            leftmost[x] = vec![y as u16];
        }
        // The cases are out of reach now; anything still left-recursive is
        // something this matcher does not do as Ohm does.
        !cyclic(&leftmost).contains(&true)
    }

    fn choose_memo_and_opaque(&mut self) {
        let count = self.rules.len();
        let applied = self.applied_by_rules(false, &[]);
        // The rules that are syntactic or apply one, however far down
        let mut not_lexical: Vec<bool> = (0..count).map(|i| syntactic(rule_at(i))).collect();
        spread(&applied, &mut not_lexical);
        // The rules that can take any number of characters: an iteration, or
        // a rule that comes back to itself, however far down
        fn iterates(program: &Program, id: u32) -> bool {
            match program.exprs[id as usize].op {
                Op::Iter { .. } => true,
                Op::Alt { at, len, .. } | Op::Seq { at, len } => program.list(at, len).iter().any(|e| iterates(program, *e)),
                Op::Not(inner) | Op::Lookahead(inner) | Op::Lex(inner) => iterates(program, inner),
                _ => false,
            }
        }
        let mut unbounded = cyclic(&applied);
        for (i, rule) in self.rules.iter().enumerate() {
            unbounded[i] |= iterates(self, rule.body);
        }
        spread(&applied, &mut unbounded);
        for i in 0..count {
            // A lexical rule that takes a bounded number of characters is
            // matched again rather than remembered.
            self.rules[i].memo = not_lexical[i] || unbounded[i];
        }
        for rule in OPAQUE {
            let i = *rule as usize;
            self.rules[i].opaque = !not_lexical[i];
        }
        for rule in ELIDE {
            self.rules[*rule as usize].elide = true;
        }
    }
}

fn program() -> &'static Program {
    static PROGRAM: OnceLock<Program> = OnceLock::new();
    PROGRAM.get_or_init(Program::new)
}

// ============================================================================
// The memo table
// ============================================================================

const FAILED: u32 = u32::MAX;

/// What has matched where, for as long as it stays in: a slot for each hash
/// of a position and a rule, which the next match with the same hash takes.
struct Memo {
    /// The parse, the position and the rule; 0 for an empty slot
    keys: Vec<u64>,
    /// Where the match ends, or `FAILED`, and its node
    values: Vec<(u32, u32)>,
}

const MEMO_BITS: u32 = 16;
/// A position is under 2^31 and a rule under 2^9: the parse comes above them.
const PARSE_SHIFT: u32 = 40;

impl Memo {
    #[inline]
    fn slot(key: u64) -> usize {
        (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (64 - MEMO_BITS)) as usize
    }

    #[inline]
    fn get(&self, key: u64) -> Option<(u32, u32)> {
        let i = Memo::slot(key);
        (self.keys[i] == key).then(|| self.values[i])
    }

    #[inline]
    fn put(&mut self, key: u64, end: u32, node: u32) {
        let i = Memo::slot(key);
        self.keys[i] = key;
        self.values[i] = (end, node);
    }
}

/// What a parse leaves for the next one on its thread: the memory, and
/// caches whose keys say which parse an entry is of, so that none is cleared.
struct Scratch {
    /// The number of the parse: from 1, and under 2^24
    parse: u64,
    memo: Memo,
    /// For a position whitespace starts at (with the parse, as a memo key
    /// has it), where it ends
    skip_keys: Vec<u64>,
    skip_ends: Vec<u32>,
    bindings: Vec<u32>,
}

const SKIP_BITS: u32 = 10;

impl Scratch {
    fn new() -> Scratch {
        Scratch {
            parse: 0,
            memo: Memo { keys: vec![0; 1 << MEMO_BITS], values: vec![(0, 0); 1 << MEMO_BITS] },
            skip_keys: vec![0; 1 << SKIP_BITS],
            skip_ends: vec![0; 1 << SKIP_BITS],
            bindings: Vec::new(),
        }
    }

    fn next_parse(&mut self) {
        self.parse += 1;
        if self.parse >> (64 - PARSE_SHIFT) != 0 {
            self.memo.keys.fill(0);
            self.skip_keys.fill(0);
            self.parse = 1;
        }
        self.bindings.clear();
    }
}

thread_local! {
    static SCRATCH: Cell<Option<Box<Scratch>>> = const { Cell::new(None) };
}

// ============================================================================
// Matching
// ============================================================================

fn class(unit: u16) -> usize {
    if unit < 128 {
        unit as usize
    } else {
        NON_ASCII
    }
}

struct Matcher<'a> {
    p: &'static Program,
    input: &'a [u16],
    pos: usize,
    tree: Tree,
    /// The nodes of what has matched and is not part of a node yet
    bindings: Vec<u32>,
    scratch: Box<Scratch>,
    /// The parse, where a key has it
    parse: u64,
    /// How many more rules may be applied before this matcher gives up
    budget: u64,
}

impl Matcher<'_> {
    #[inline]
    fn class_at(&self, pos: usize) -> usize {
        match self.input.get(pos) {
            Some(unit) => class(*unit),
            None => EOF,
        }
    }

    /// Where the whitespace at `pos` ends: `spaces`
    #[inline]
    fn skip(&mut self, pos: usize) -> usize {
        match self.input.get(pos) {
            Some(0x20 | 0x09 | 0x0a | 0x0d | 0x2f) => self.skip_some(pos),
            _ => pos,
        }
    }

    fn skip_some(&mut self, pos: usize) -> usize {
        let input = self.input;
        // One blank before a token is most of what there is to skip.
        if input[pos] == 0x20 && !matches!(input.get(pos + 1), Some(0x20 | 0x09 | 0x0a | 0x0d | 0x2f)) {
            return pos + 1;
        }
        let key = self.parse | pos as u64;
        let slot = (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (64 - SKIP_BITS)) as usize;
        if self.scratch.skip_keys[slot] == key {
            return self.scratch.skip_ends[slot] as usize;
        }
        let mut i = pos;
        while let Some(unit) = input.get(i) {
            match unit {
                0x20 | 0x09 | 0x0a | 0x0d => i += 1,
                0x2f => match input.get(i + 1) {
                    // "//" (~"\n" any)*
                    Some(0x2f) => {
                        i += 2;
                        while input.get(i).is_some_and(|u| *u != 0x0a) {
                            i += 1;
                        }
                    }
                    // "/*" (~"*/" any)* "*/"
                    Some(0x2a) => {
                        let mut j = i + 2;
                        while j < input.len() && !(input[j] == 0x2a && input.get(j + 1) == Some(&0x2f)) {
                            j += 1;
                        }
                        if j >= input.len() {
                            break;
                        }
                        i = j + 2;
                    }
                    _ => break,
                },
                _ => break,
            }
        }
        self.scratch.skip_keys[slot] = key;
        self.scratch.skip_ends[slot] = i as u32;
        i
    }

    /// The character an expression starts with here: the one at the
    /// position, or after the whitespace there
    #[inline]
    fn class_ahead(&mut self, syn_frame: bool) -> usize {
        let at = if syn_frame { self.skip(self.pos) } else { self.pos };
        self.class_at(at)
    }

    /// Whether `x` cannot succeed here, by the character it would start with
    #[inline]
    fn cannot(&mut self, x: &Expr) -> bool {
        let class = self.class_ahead(x.syn_frame);
        !x.may.has(class)
    }

    #[inline]
    fn node(&mut self, ctor: Ctor, start: usize, end: usize, base: usize) -> u32 {
        let id = self.tree.push(ctor, start, end, &self.bindings[base..]);
        self.bindings.truncate(base);
        id
    }

    #[inline]
    fn terminal(&mut self, start: usize, end: usize) {
        let id = self.tree.push(Ctor::Terminal, start, end, &[]);
        self.bindings.push(id);
    }

    #[inline]
    fn matches_text(&self, at: u32, len: u32, ignore_case: bool) -> bool {
        let text = &self.p.units[at as usize..(at + len) as usize];
        let Some(here) = self.input.get(self.pos..self.pos + text.len()) else { return false };
        if ignore_case {
            here.iter().zip(text).all(|(a, b)| ohm::to_upper(*a) == ohm::to_upper(*b))
        } else {
            // A terminal is a few characters: no call to compare them.
            here.iter().zip(text).all(|(a, b)| a == b)
        }
    }

    /// The length of the character at the position, if `op` (which takes
    /// one character) matches it
    fn character(&self, op: Op) -> Option<usize> {
        let first = *self.input.get(self.pos)? as u32;
        // A code point beyond plane 0 takes up two code units.
        let mut code_point = first;
        if (0xd800..0xdc00).contains(&first) {
            if let Some(&second) = self.input.get(self.pos + 1) {
                if (0xdc00..0xe000).contains(&second) {
                    code_point = 0x10000 + ((first - 0xd800) << 10) + (second as u32 - 0xdc00);
                }
            }
        }
        let length = if code_point > 0xffff { 2 } else { 1 };
        match op {
            Op::Any => Some(length),
            // A range of single characters matches one 16-bit code unit.
            Op::Range(from, to) => (from <= first && first <= to).then_some(1),
            Op::UnicodeChar(category) => char::from_u32(code_point).filter(|c| ohm::unicode_char(category, *c)).map(|_| length),
            _ => unreachable!("an expression that takes one character"),
        }
    }

    /// Evaluates the expression. Where it succeeds, the position is after
    /// what it took and `bindings` has its nodes (as many as its arity);
    /// where it fails, both are as they were.
    fn eval(&mut self, e: u32) -> bool {
        let p = self.p;
        let x = &p.exprs[e as usize];
        match x.op {
            // A token: nothing to put back where it is not there.
            Op::Terminal { at, len } => {
                let orig_pos = self.pos;
                if x.skip {
                    self.pos = self.skip(orig_pos);
                }
                if self.matches_text(at, len, false) {
                    self.terminal(self.pos, self.pos + len as usize);
                    self.pos += len as usize;
                    true
                } else {
                    self.pos = orig_pos;
                    false
                }
            }
            Op::Apply(rule) => {
                if x.check && self.cannot(x) {
                    return false;
                }
                let orig_pos = self.pos;
                if x.skip {
                    self.pos = self.skip(orig_pos);
                }
                // A rule that fails leaves the nodes as they were.
                let ans = self.apply(rule);
                if !ans {
                    self.pos = orig_pos;
                }
                ans
            }
            _ => self.eval_other(x),
        }
    }

    fn eval_other(&mut self, x: &'static Expr) -> bool {
        let p = self.p;
        if x.check && self.cannot(x) {
            return false;
        }
        let orig_pos = self.pos;
        let orig_bindings = self.bindings.len();
        if x.skip {
            self.pos = self.skip(orig_pos);
        }
        let ans = match x.op {
            Op::Any | Op::Range(..) | Op::UnicodeChar(_) => match self.character(x.op) {
                Some(length) => {
                    self.terminal(self.pos, self.pos + length);
                    self.pos += length;
                    true
                }
                None => false,
            },
            Op::End => {
                let at_end = self.pos >= self.input.len();
                if at_end {
                    self.terminal(self.pos, self.pos);
                }
                at_end
            }
            Op::Terminal { at, len } | Op::CaseInsensitive { at, len } => {
                let matches = self.matches_text(at, len, matches!(x.op, Op::CaseInsensitive { .. }));
                if matches {
                    self.terminal(self.pos, self.pos + len as usize);
                    self.pos += len as usize;
                }
                matches
            }
            Op::Lex(inner) => self.eval(inner),
            Op::Alt { at, len, by } => {
                let (at, len) = if by == NO_DISPATCH { (at, len) } else { p.dispatch[by as usize * CLASSES + self.class_ahead(x.syn_frame)] };
                p.list(at, len).iter().any(|term| self.eval(*term))
            }
            Op::Seq { at, len } => p.list(at, len).iter().all(|factor| self.eval(*factor)),
            Op::Iter { inner, min, max, arity } => self.iter(inner, min, max, arity as usize, orig_bindings),
            Op::Not(inner) => {
                let matched = self.eval_quiet(inner);
                self.pos = orig_pos;
                return !matched;
            }
            Op::Lookahead(inner) => {
                let matched = self.eval(inner);
                self.pos = orig_pos;
                matched
            }
            Op::Apply(rule) => self.apply(rule),
        };
        if !ans {
            self.pos = orig_pos;
            self.bindings.truncate(orig_bindings);
        }
        ans
    }

    /// `inner*`, `inner+` or `inner?` at the position, which skips nothing
    /// itself: its nodes go after `base`.
    fn iter(&mut self, inner: u32, min: u32, max: u32, arity: usize, base: usize) -> bool {
        let iter_pos = self.pos;
        let mut num_matches = 0;
        let mut prev_pos = self.pos;
        while num_matches < max && self.eval(inner) {
            if self.pos == prev_pos {
                // As in ohm.rs: no rule repeats an expression that can match nothing.
                unreachable!("nullable expression is not allowed here");
            }
            prev_pos = self.pos;
            num_matches += 1;
        }
        if num_matches < min {
            return false;
        }
        // A node for each column, of the matches of that column
        let rows = &self.bindings[base..];
        let (start, end) = match (rows.first(), rows.last()) {
            (Some(first), Some(last)) => (self.tree.nodes[*first as usize].start as usize, self.tree.nodes[*last as usize].end as usize),
            _ => (iter_pos, iter_pos),
        };
        if arity == 1 {
            let id = self.node(Ctor::Iter, start, end, base);
            self.bindings.push(id);
        } else {
            let rows: Vec<u32> = self.bindings.split_off(base);
            for column in 0..arity {
                let kids: Vec<u32> = rows.iter().skip(column).step_by(arity).copied().collect();
                let id = self.tree.push(Ctor::Iter, start, end, &kids);
                self.bindings.push(id);
            }
        }
        true
    }

    /// Applies a rule at the position, which is after the whitespace before
    /// it. Where it fails, the position and the nodes are as they were.
    fn apply(&mut self, rule: Rule) -> bool {
        let r = &self.p.rules[rule as usize];
        let start = self.pos;
        let key = self.parse | ((start as u64) << 9) | rule as u64;
        if r.memo {
            if let Some((end, node)) = self.scratch.memo.get(key) {
                if end == FAILED {
                    return false;
                }
                self.pos = end as usize;
                self.bindings.push(node);
                return true;
            }
        }
        if self.budget == 0 {
            return false;
        }
        self.budget -= 1;
        let base = self.bindings.len();
        let node = if let Some(left) = &r.left {
            self.left_assoc(rule, left, r.elide)
        } else if r.opaque {
            self.eval_quiet(r.body).then(|| self.tree.push(Ctor::Rule(rule), start, self.pos, &[]))
        } else if !self.eval(r.body) {
            None
        } else if r.elide && self.stands_for(base, start) {
            self.bindings.pop()
        } else {
            Some(self.node(Ctor::Rule(rule), start, self.pos, base))
        };
        if r.memo {
            self.scratch.memo.put(key, if node.is_some() { self.pos as u32 } else { FAILED }, node.unwrap_or(0));
        }
        match node {
            Some(node) => {
                self.bindings.push(node);
                true
            }
            None => false,
        }
    }

    /// Whether what a rule's body gave, from `start` to the position, is one
    /// node of a rule with that same text: the node that stands for the
    /// rule's own, where the rule is one of `ELIDE`.
    #[inline]
    fn stands_for(&self, base: usize, start: usize) -> bool {
        match self.bindings[base..] {
            [only] => {
                let only = &self.tree.nodes[only as usize];
                matches!(only.ctor, Ctor::Rule(_)) && only.start as usize == start && only.end as usize == self.pos
            }
            _ => false,
        }
    }

    /// `X = X op Y -- case | Y` at the position: Y, and then the rest of the
    /// case for as long as it is there, each time around what there is so far.
    fn left_assoc(&mut self, rule: Rule, left: &LeftAssoc, elide: bool) -> Option<u32> {
        let p = self.p;
        let start = self.pos;
        let base = self.bindings.len();
        if !self.eval(left.operand) {
            return None;
        }
        let mut so_far = if elide && self.stands_for(base, start) {
            self.bindings.pop().unwrap()
        } else {
            self.node(Ctor::Rule(rule), start, self.pos, base)
        };
        let rest = p.list(left.rest_at, left.rest_len);
        let first = &p.exprs[rest[0] as usize];
        loop {
            // Most often no operator follows.
            if first.check && self.cannot(first) {
                return Some(so_far);
            }
            let end = self.pos;
            self.bindings.push(so_far);
            let longer = rest.iter().all(|factor| self.eval(*factor)) && self.pos > end;
            if !longer {
                self.pos = end;
                self.bindings.truncate(base);
                return Some(so_far);
            }
            // The case's node starts where the rule's does and ends where it
            // does: it stands for the rule's.
            let case = self.node(Ctor::Rule(left.case), start, self.pos, base);
            so_far = if elide { case } else { self.tree.push(Ctor::Rule(rule), start, self.pos, &[case]) };
        }
    }

    /// `eval` without the nodes: where the expression succeeds the position
    /// is after what it took, and where it fails it is as it was. Nothing is
    /// remembered of what is matched this way, since it has no nodes to give
    /// a later match that wants them.
    fn eval_quiet(&mut self, e: u32) -> bool {
        let p = self.p;
        let x = &p.exprs[e as usize];
        if let Op::Terminal { at, len } = x.op {
            let orig_pos = self.pos;
            if x.skip {
                self.pos = self.skip(orig_pos);
            }
            let matches = self.matches_text(at, len, false);
            self.pos = if matches { self.pos + len as usize } else { orig_pos };
            return matches;
        }
        if let Some(unit) = self.input.get(self.pos) {
            if has_ascii(&x.yes1, *unit) {
                self.pos += 1;
                return true;
            }
        }
        if x.check && self.cannot(x) {
            return false;
        }
        let orig_pos = self.pos;
        if x.skip {
            self.pos = self.skip(orig_pos);
        }
        let ans = match x.op {
            Op::Any | Op::Range(..) | Op::UnicodeChar(_) => match self.character(x.op) {
                Some(length) => {
                    self.pos += length;
                    true
                }
                None => false,
            },
            Op::End => self.pos >= self.input.len(),
            Op::Terminal { at, len } | Op::CaseInsensitive { at, len } => {
                let matches = self.matches_text(at, len, matches!(x.op, Op::CaseInsensitive { .. }));
                if matches {
                    self.pos += len as usize;
                }
                matches
            }
            Op::Lex(inner) => self.eval_quiet(inner),
            Op::Alt { at, len, by } => {
                let (at, len) = if by == NO_DISPATCH { (at, len) } else { p.dispatch[by as usize * CLASSES + self.class_ahead(x.syn_frame)] };
                p.list(at, len).iter().any(|term| self.eval_quiet(*term))
            }
            Op::Seq { at, len } => p.list(at, len).iter().all(|factor| self.eval_quiet(*factor)),
            Op::Iter { inner, min, max, .. } => {
                let yes1 = &p.exprs[inner as usize].yes1;
                let unbounded = max == u32::MAX;
                let mut num_matches: u64 = 0;
                while unbounded || num_matches < max as u64 {
                    if unbounded {
                        // A run of the characters the expression takes one at a time
                        let run = self.input[self.pos..].iter().take_while(|u| has_ascii(yes1, **u)).count();
                        self.pos += run;
                        num_matches += run as u64;
                    }
                    let prev_pos = self.pos;
                    if !self.eval_quiet(inner) {
                        break;
                    }
                    if self.pos == prev_pos {
                        unreachable!("nullable expression is not allowed here");
                    }
                    num_matches += 1;
                }
                num_matches >= min as u64
            }
            Op::Not(inner) => {
                let matched = self.eval_quiet(inner);
                self.pos = orig_pos;
                return !matched;
            }
            Op::Lookahead(inner) => {
                let matched = self.eval_quiet(inner);
                self.pos = orig_pos;
                matched
            }
            Op::Apply(rule) => self.apply_quiet(rule),
        };
        if !ans {
            self.pos = orig_pos;
        }
        ans
    }

    fn apply_quiet(&mut self, rule: Rule) -> bool {
        let p = self.p;
        let r = &p.rules[rule as usize];
        if r.memo {
            let key = self.parse | ((self.pos as u64) << 9) | rule as u64;
            if let Some((end, _)) = self.scratch.memo.get(key) {
                if end == FAILED {
                    return false;
                }
                self.pos = end as usize;
                return true;
            }
        }
        if self.budget == 0 {
            return false;
        }
        self.budget -= 1;
        let Some(left) = &r.left else { return self.eval_quiet(r.body) };
        if !self.eval_quiet(left.operand) {
            return false;
        }
        loop {
            let end = self.pos;
            let longer = p.list(left.rest_at, left.rest_len).iter().all(|factor| self.eval_quiet(*factor)) && self.pos > end;
            if !longer {
                self.pos = end;
                return true;
            }
        }
    }
}

/// `grammar.match(input, startRule)`, where it succeeds and this matcher
/// does the grammar; `None` is no verdict, and `ohm.rs` gives it.
pub fn match_input(input: &[u16], start: Rule) -> Option<Tree> {
    let p = program();
    if !p.supported || p.rules[start as usize].no_start || input.len() >= (u32::MAX / 2) as usize {
        return None;
    }
    let mut scratch = SCRATCH.take().unwrap_or_else(|| Box::new(Scratch::new()));
    scratch.next_parse();
    let mut matcher = Matcher {
        p,
        input,
        pos: 0,
        tree: Tree::new(),
        bindings: std::mem::take(&mut scratch.bindings),
        parse: scratch.parse << PARSE_SHIFT,
        scratch,
        // Some two rules are applied for each character of a program.
        budget: 100 * input.len() as u64 + 10_000,
    };
    // About a node for every three characters
    matcher.tree.nodes.reserve(input.len() / 2);
    matcher.tree.kids.reserve(input.len() / 2);
    let matched = matcher.eval(p.starts[start as usize]);
    let Matcher { mut tree, bindings, mut scratch, .. } = matcher;
    let root = bindings.first().copied();
    scratch.bindings = bindings;
    SCRATCH.set(Some(scratch));
    if !matched {
        return None;
    }
    let root = root?;
    // The root is the start rule's own node, which gets all of the input
    // (`end_root_at`), also where another node stands for it.
    let data = tree.nodes[root as usize];
    tree.root =
        if data.ctor == Ctor::Rule(start) { root } else { tree.push(Ctor::Rule(start), data.start as usize, data.end as usize, &[root]) };
    Some(tree)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grammar_is_one_this_matcher_does() {
        let p = program();
        assert!(spaces_as_expected());
        assert!(p.supported);
        // The nine binary operators' rules
        assert_eq!(p.rules.iter().filter(|r| r.left.is_some()).count(), 9);
        for rule in OPAQUE {
            assert!(p.rules[*rule as usize].opaque, "{rule:?}");
        }
    }
}
