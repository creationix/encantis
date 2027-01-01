//! Tokens to a syntax tree, by recursive descent. The rules are those of
//! docs/grammar.md, under its names, with their alternatives tried in its
//! order. Where the grammar needs to look ahead without a bound (is this
//! argument a type or an expression?) the parser tries one, and goes back
//! and tries the other; what an expression or a type is at a place is
//! remembered, so going back never parses anything twice.
//!
//! A syntax error stops the file: the first one is reported, at the furthest
//! place any attempt reached, with what could have stood there, or with the
//! sentence `advice` has for the mistake. That place is a character, as it
//! is for a parser that reads characters: the `>` of a `->` that was read as
//! a minus, the `=` of a `+=` after a value that is no place.
//!
//! What reads as the grammar has it and is refused all the same (`12a`, `''`,
//! `[3]mut u8`, `mut x`) is reported once the whole source has been read: a
//! syntax error anywhere in it comes first.
//!
//! An editor asks for what does read of such a text too: `recover`.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use super::advice::{self, Tried};
use super::ast::*;
use super::lexer::{codepoint_value, is_ident_char, lex, string_bytes, Kw, Tok, Token, P};
use crate::span::{LineIndex, Span};

mod recover;

pub use recover::{read, Reading};

/// Brackets and prefixes nest at most this deep (reference 2.12).
pub const MAX_NESTING: u32 = 128;
/// No part of a program is a deeper tree than this, so that a walk over one
/// may recurse (reference 2.12). Brackets and prefixes are bounded by
/// `MAX_NESTING`; this bounds a chain of operators, `a + b + c + ...`, which
/// no real program writes two thousand long, also through the blocks and the
/// types an expression holds: each expression, type, statement and block is
/// one deeper than the deepest part of it.
pub const MAX_DEPTH: u32 = 2000;

#[derive(Clone, Debug)]
pub struct SyntaxError {
    pub span: Span,
    /// One line: what is wrong, or `Expected ...`.
    pub message: String,
}

impl SyntaxError {
    /// The error as the command line prints it: the place, the source lines
    /// around it with a caret, and the message.
    pub fn render(&self, source: &str) -> String {
        let index = LineIndex::new(source);
        let (line, col) = index.line_col(source, self.span.start);
        let width = (line + 1).min(index.lines()).to_string().len();
        let mut out = format!("Line {line}, col {col}:\n");
        let mut show = |n: u32, mark: &str| {
            if let Some(text) = index.line_text(source, n) {
                out.push_str(&format!("{mark} {n:>width$} | {text}\n"));
            }
        };
        if line > 1 {
            show(line - 1, " ");
        }
        show(line, ">");
        out.push_str(&format!("{}^\n", " ".repeat(width + 4 + col as usize)));
        let mut show = |n: u32, mark: &str| {
            if let Some(text) = index.line_text(source, n) {
                out.push_str(&format!("{mark} {n:>width$} | {text}\n"));
            }
        };
        show(line + 1, " ");
        out.push_str(&self.message);
        out
    }
}

/// A rule of the grammar to start from, for the spec's fragments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    Module,
    Expr,
    Type,
    Statement,
    Decl,
}

impl Rule {
    /// The rule a spec fence names, if it is one this parser starts from.
    pub fn named(name: &str) -> Option<Rule> {
        Some(match name {
            "Module" => Rule::Module,
            "Expr" => Rule::Expr,
            "Type" => Rule::Type,
            "Statement" => Rule::Statement,
            "Declaration" | "FuncDecl" | "TypeDecl" | "EnumDecl" | "ImportDecl" | "ExportDecl" | "DataDecl" | "DefDecl" | "GlobalDecl"
            | "MemoryDecl" | "TestDecl" => Rule::Decl,
            _ => return None,
        })
    }
}

pub fn parse(source: &str) -> Result<Ast, SyntaxError> {
    parse_rule(source, Rule::Module)
}

pub fn parse_rule(source: &str, rule: Rule) -> Result<Ast, SyntaxError> {
    if source.len() >= u32::MAX as usize {
        return Err(SyntaxError { span: Span::default(), message: "a source file is less than 4 GiB".into() });
    }
    let source = without_shebang(source);
    let source = &*source;
    // Deeper than the limit is an error before anything is parsed.
    if let Some(at) = advice::too_deep(source) {
        let message = format!("nested more than {MAX_NESTING} deep: {NESTING_LIMIT}");
        return Err(SyntaxError { span: Span::new(at as u32, at as u32), message });
    }
    parse_words(source, rule, &[]).map_err(|failure| failure.error)
}

/// The line of a shebang is no part of the program: it is read as blanks, so
/// that every place after it stays where it is.
fn without_shebang(source: &str) -> Cow<'_, str> {
    if !source.starts_with("#!") {
        return Cow::Borrowed(source);
    }
    let line = source.find('\n').unwrap_or(source.len());
    Cow::Owned(format!("{}{}", " ".repeat(line), &source[line..]))
}

/// A source that does not parse: the error, the place the parser came to,
/// and the word that starts there, if one does.
struct Failure {
    error: SyntaxError,
    at: u32,
    word: Option<Span>,
    /// The source reads whole, and the language refuses something in it
    read: bool,
}

/// Parses a source, and where it fails at a word that starts with a shorter
/// one, says what the grammar says, which reads no tokens: it reads the
/// shorter word where that could stand. A keyword is read and then refused,
/// as a longer name goes on (`defer` where `def` could stand fails after
/// `def`), and the name of a number type is read as that type (`u32as u8`
/// is `u32 as u8`). `cuts` are the places where a word is read as two.
fn parse_words(source: &str, rule: Rule, cuts: &[usize]) -> Result<Ast, Failure> {
    let failure = match parse_once(source, rule, cuts) {
        Ok(ast) => return Ok(ast),
        Err(failure) => failure,
    };
    let Some(word) = failure.word.filter(|_| cuts.len() < 3) else { return Err(failure) };
    let text = word.text(source);
    // (the x of x"..." is a name, and the string comes after it)
    let string = text.starts_with("x\"") || text.starts_with("b\"");
    if !string && !text.bytes().all(is_ident_char) {
        return Err(failure);
    }
    let lengths = if string { 1..2 } else { 1..text.len() };
    for length in lengths.rev() {
        let start = &text[..length];
        let keyword = Kw::of(start).is_some() || CLASSES.contains(&start) || matches!(start, "assert" | "brand");
        // (test is read like the name of a number type: whatever follows it)
        if !keyword && !is_primitive(start) && !string && start != "test" {
            continue;
        }
        let cut = word.start as usize + length;
        let mut apart = cuts.to_vec();
        apart.push(cut);
        if parse_once(source, rule, &apart).is_err_and(|apart| !apart.read && apart.at <= word.start) {
            // (it could not stand there)
            continue;
        }
        if !keyword {
            return parse_words(source, rule, &apart);
        }
        let at = cut as u32;
        let error = match advice::advise(source, cut, &Tried::default()) {
            Some(advice) => SyntaxError { span: Span::new(advice.at as u32, advice.at as u32), message: advice.sentence },
            None => SyntaxError { span: Span::new(at, at), message: "Expected not an identChar".to_string() },
        };
        return Err(Failure { error, at, word: None, read: false });
    }
    Err(failure)
}

fn parse_once(source: &str, rule: Rule, cuts: &[usize]) -> Result<Ast, Failure> {
    let mut p = Parser::new(source);
    for &cut in cuts {
        p.cut(cut);
    }
    let parsed = match rule {
        Rule::Module => p.module(),
        Rule::Expr => p.expr().map(|_| ()),
        Rule::Type => p.ty().map(|_| ()),
        Rule::Statement => p.stmt().map(|_| ()),
        Rule::Decl => p.decl().map(|d| p.ast.decls.push(d)),
    };
    let done = parsed.and_then(|()| if p.kind() == Tok::Eof { Ok(()) } else { p.fail("end of input") });
    match done {
        Ok(()) if p.fatal.is_none() => match p.first_refused() {
            Some(error) => Err(Failure { at: error.span.start, error, word: None, read: true }),
            None => Ok(p.ast),
        },
        _ => {
            let at = p.furthest;
            let starts = |t: &&Token| t.span.start == at && matches!(t.kind, Tok::Ident | Tok::Kw(_) | Tok::Str | Tok::HexStr | Tok::Error);
            let word = if p.fatal.is_some() { None } else { p.tokens.iter().find(starts).map(|t| t.span) };
            Err(Failure { error: p.error(), at, word, read: false })
        }
    }
}

/// A part of the grammar that `advice` asks about: whether a text it would
/// write out reads as one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Expr,
    Pattern,
    Postfix,
    LValue,
}

/// Whether the whole text reads as the part. A literal that is refused
/// later reads here, as the grammar has it.
pub(crate) fn reads(text: &str, part: Part) -> bool {
    if text.len() >= u32::MAX as usize {
        return false;
    }
    let mut p = Parser::new(text);
    let parsed = match part {
        Part::Expr => p.expr().map(|_| ()),
        Part::Pattern => p.pattern().map(|_| ()),
        Part::Postfix => p.signed_postfix().map(|_| ()),
        Part::LValue => p.lvalue().map(|_| ()),
    };
    parsed.is_ok() && p.kind() == Tok::Eof && p.fatal.is_none()
}

/// What is said of a tree deeper than `MAX_DEPTH`.
fn too_deep() -> String {
    format!("nested more than {MAX_DEPTH} deep: operators, calls, and the types and blocks in them nest {MAX_DEPTH} deep at most")
}

const NESTING_LIMIT: &str = "brackets, and prefixes such as -, * and [], nest 128 deep at most";

struct Fail;
type PResult<T> = Result<T, Fail>;

struct Parser<'a> {
    source: &'a str,
    tokens: Vec<Token>,
    pos: usize,
    ast: Ast,
    nesting: u32,
    /// The depth of each expression's tree, by id, and of each type's,
    /// statement's and block's.
    heights: Vec<u32>,
    type_heights: Vec<u32>,
    stmt_heights: Vec<u32>,
    block_heights: Vec<u32>,
    /// The furthest place an attempt failed at, and what could stand there.
    furthest: u32,
    expected: Vec<&'static str>,
    /// An error that no other reading of the source avoids.
    fatal: Option<SyntaxError>,
    /// What the parser read and the language refuses, each with its place in
    /// the order these are found: the first is the one reported.
    refused: Vec<Refusal>,
    /// The places where a word is read as two
    cuts: Vec<usize>,
    /// The names a def may stand behind, each noted once where it is
    /// declared (`known_at`: where those are), however often that is read
    known: Vec<Known>,
    known_at: HashSet<u32>,
    /// Where the strings are that are refused as what they stand for, and
    /// so are not looked at as strings
    unread: HashSet<u32>,
    expr_memo: HashMap<usize, Option<(ExprId, usize, Vec<Refusal>)>>,
    type_memo: HashMap<usize, Option<(TypeId, usize, Vec<Refusal>)>>,
    /// Whether blocks are read as far as they do (`recover`), and for that
    /// how far the line is indented where the declaration or the statement
    /// starts that is being read
    lenient: bool,
    margin: usize,
}

/// What the parser read and the language refuses.
#[derive(Clone, Debug)]
struct Refusal {
    /// Its place in the order these are found: where what is refused
    /// starts, or (`ended`) where it ends, which is before a literal that
    /// starts there
    order: u32,
    ended: bool,
    span: Span,
    message: String,
    /// The name `mut` stands before, which may be a def's, and what is
    /// said where the def is a literal, written there
    def: Option<MutName>,
    literal: Option<String>,
}

/// A name `mut` stands before. Where it is a def's, what the def is decides:
/// a literal is that literal, written there, and one known only once another
/// file is read is left for the checker.
#[derive(Clone, Debug)]
struct MutName {
    name: String,
    at: u32,
    how: MutBefore,
}

#[derive(Clone, Copy, Debug)]
enum MutBefore {
    /// `mut k`, `mut -k`, `mut k:u8`: with a `-` before the name, which
    /// only a number takes, or its type written after it, which a value
    /// that has one does not take
    Named { negated: bool, typed: bool },
    /// `mut k(1, 2)`, a constructor's call unless `k` is a def's value
    Called,
    /// `mut k[0]`, `mut k.len`: refused, as meant for `k` where that is a literal
    Reached,
}

/// A name a def may stand behind, noted where it is declared.
#[derive(Clone, Debug)]
struct Known {
    name: String,
    /// Where it is declared: its name, or the item of an import
    at: u32,
    /// Where its declaration ends: it is known from there on
    from: u32,
    what: KnownAs,
}

#[derive(Clone, Copy, Debug)]
enum KnownAs {
    /// A def, and its value
    Def(ExprId),
    /// A def another file declares, or a name imported alone, which may be one
    Imported,
    /// The data of a body, which takes its name from a def
    Data,
}

/// What a def is where its name is used.
#[derive(Clone, Copy, Debug, Default)]
struct DefIs {
    /// The name stays there: its value names something, or is not known yet
    stays: bool,
    /// What it is, is known once the file that declares it is read
    later: bool,
    /// Its value, put in for the name, is one `mut` can stand before
    literal: bool,
    /// with no type written after it
    plain: bool,
    /// and a number as written, which a sign before the name negates
    number: bool,
}

/// The defs of a source that read whole, to say what a name is at a place.
/// The module is gone through twice, as the TypeScript parser does: a first
/// look at the defs and imports of the module alone, each seeing those above
/// it, and then everything in order. A body sees what the first look found
/// where nothing above it has the name.
struct Defs<'a> {
    ast: &'a Ast,
    /// In the order they are known from
    known: Vec<Known>,
    by_name: HashMap<&'a str, Vec<usize>>,
    /// Which are declarations of the module itself
    top: Vec<bool>,
    /// The tests, and the bodies of the module's functions and tests, in order
    tests: Vec<Span>,
    bodies: Vec<Span>,
    first: Vec<DefIs>,
    then: Vec<DefIs>,
}

/// What is asked of a def's value: of an expression by itself, of each
/// name in it, and what is answered for what is not looked into.
struct Look<'a> {
    whole: &'a dyn Fn(&ExprKind) -> bool,
    ask: &'a dyn Fn(&Name) -> bool,
    unseen: bool,
}

fn holds(span: &Span, at: u32) -> bool {
    span.start <= at && at < span.end
}

impl<'a> Defs<'a> {
    fn new(ast: &'a Ast, known: &'a [Known]) -> Defs<'a> {
        fn item(decl: &Decl) -> &Decl {
            match &decl.kind {
                DeclKind::Export { item, .. } => item,
                _ => decl,
            }
        }
        // (a test in a test is one of its items)
        fn tests_in(ast: &Ast, span: Span, test: &TestDecl, tests: &mut Vec<Span>) {
            tests.push(span);
            for &stmt in &test.items {
                if let StmtKind::Item(decl) = &ast.stmt(stmt).kind {
                    if let DeclKind::Test(inner) = &decl.kind {
                        tests_in(ast, decl.span, inner, tests);
                    }
                }
            }
        }
        let mut order: Vec<&Known> = known.iter().collect();
        order.sort_by_key(|k| (k.from, k.at));
        let mut declared = HashSet::new();
        let (mut tests, mut bodies) = (Vec::new(), Vec::new());
        for decl in &ast.decls {
            let decl = item(decl);
            match &decl.kind {
                DeclKind::Def { name, .. } => {
                    declared.insert(name.span.start);
                }
                DeclKind::Import(import) => declared.extend(import.items.iter().map(|item| item.span.start)),
                DeclKind::Func(f) => bodies.push(match &f.body {
                    Body::Block(block) => ast.block(*block).span,
                    Body::Arrow(value) => ast.expr(*value).span,
                }),
                DeclKind::Test(test) => {
                    bodies.push(decl.span);
                    tests_in(ast, decl.span, test, &mut tests);
                }
                _ => {}
            }
        }
        let mut by_name: HashMap<&str, Vec<usize>> = HashMap::new();
        for (index, k) in order.iter().enumerate() {
            by_name.entry(k.name.as_str()).or_default().push(index);
        }
        let top = order.iter().map(|k| declared.contains(&k.at)).collect();
        let count = order.len();
        let known = order.into_iter().cloned().collect();
        let mut defs =
            Defs { ast, known, by_name, top, tests, bodies, first: vec![DefIs::default(); count], then: vec![DefIs::default(); count] };
        // (each asks only of those before it, and of the first look)
        for index in 0..count {
            if defs.top[index] {
                defs.first[index] = defs.judge(index, true);
            }
        }
        for index in 0..count {
            defs.then[index] = defs.judge(index, false);
        }
        defs
    }

    fn in_body(&self, at: u32) -> bool {
        let after = self.bodies.partition_point(|body| body.start <= at);
        after > 0 && holds(&self.bodies[after - 1], at)
    }

    /// The def a name is at a place, and whether it is as the first look
    /// found it.
    fn find(&self, name: &str, at: u32, first: bool) -> Option<(usize, bool)> {
        let all = self.by_name.get(name)?;
        if first {
            return all.iter().rev().find(|&&i| self.top[i] && self.known[i].from <= at).map(|&i| (i, true));
        }
        let seen = all.iter().rev().find(|&&i| {
            let k = &self.known[i];
            // (what a test declares is the test's, and data takes a name in a body only)
            k.from <= at
                && self.tests.iter().all(|test| !holds(test, k.at) || holds(test, at))
                && (!matches!(k.what, KnownAs::Data) || self.in_body(k.at))
        });
        match seen {
            Some(&i) if matches!(self.known[i].what, KnownAs::Data) => None,
            Some(&i) => Some((i, false)),
            None if self.in_body(at) => all.iter().rev().find(|&&i| self.top[i]).map(|&i| (i, true)),
            None => None,
        }
    }

    fn is(&self, (index, first): (usize, bool)) -> DefIs {
        if first {
            self.first[index]
        } else {
            self.then[index]
        }
    }

    fn judge(&self, index: usize, first: bool) -> DefIs {
        match self.known[index].what {
            KnownAs::Imported => DefIs { stays: true, later: true, ..DefIs::default() },
            KnownAs::Data => DefIs::default(),
            KnownAs::Def(value) => {
                if self.holds_name(value, first) {
                    DefIs { stays: true, later: self.uses_later(value, first), ..DefIs::default() }
                } else {
                    let (literal, plain, number) = self.shape(value, first);
                    DefIs { stays: false, later: false, literal, plain, number }
                }
            }
        }
    }

    /// The expressions an expression is made of, but for those in blocks.
    fn parts(&self, value: ExprId) -> Vec<ExprId> {
        let args = |args: &[Arg]| args.iter().filter_map(|arg| arg.value).collect::<Vec<_>>();
        match &self.ast.expr(value).kind {
            ExprKind::Int { .. }
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Codepoint(_)
            | ExprKind::Bool(_)
            | ExprKind::None
            | ExprKind::Ident(_)
            | ExprKind::TypeName(_)
            | ExprKind::Unit
            | ExprKind::Sizeof(_)
            | ExprKind::Type(_) => Vec::new(),
            ExprKind::Paren(inner) | ExprKind::Deref(inner) => vec![*inner],
            ExprKind::Tuple(parts) => args(parts),
            ExprKind::Array(parts) => parts.clone(),
            ExprKind::Repeat { value, count } => vec![*value, *count],
            ExprKind::Unary { operand, .. } => vec![*operand],
            ExprKind::Binary { lhs, rhs, .. } => vec![*lhs, *rhs],
            ExprKind::Cast { expr, .. }
            | ExprKind::Annotation { expr, .. }
            | ExprKind::Field { expr, .. }
            | ExprKind::TupleIndex { expr, .. }
            | ExprKind::Pun { expr, .. } => vec![*expr],
            ExprKind::Call { callee, args: given } => [vec![*callee], args(given)].concat(),
            ExprKind::Index { expr, index } => vec![*expr, *index],
            ExprKind::Range { expr, from, to } => [Some(*expr), *from, *to].into_iter().flatten().collect(),
            ExprKind::If { branches, .. } => branches
                .iter()
                .map(|branch| match &branch.cond {
                    Cond::Expr(value) | Cond::Let { value, .. } => *value,
                })
                .collect(),
        }
    }

    /// Whether an expression in a value answers `whole` by itself, or a
    /// name in it answers `ask`: the names of its types too, a bound's or
    /// a length's, and those in the blocks of an `if`.
    fn any_in(&self, value: ExprId, look: &Look) -> bool {
        let kind = &self.ast.expr(value).kind;
        if (look.whole)(kind) {
            return true;
        }
        let inside = match kind {
            ExprKind::Ident(name) => return (look.ask)(name),
            ExprKind::Cast { ty, .. } | ExprKind::Annotation { ty, .. } | ExprKind::Sizeof(ty) | ExprKind::Type(ty) => {
                self.any_in_type(*ty, look)
            }
            ExprKind::If { branches, else_block } => {
                branches.iter().map(|branch| branch.block).chain(*else_block).any(|block| self.any_in_block(block, look))
            }
            _ => false,
        };
        inside || self.parts(value).into_iter().any(|part| self.any_in(part, look))
    }

    fn any_in_type(&self, ty: TypeId, look: &Look) -> bool {
        let value = |value: &ExprId| self.any_in(*value, look);
        let of = |ty: &TypeId| self.any_in_type(*ty, look);
        match &self.ast.ty(ty).kind {
            TypeKind::Prim { bound, .. } => match bound {
                Some(Bound::Name(name)) => (look.ask)(name),
                Some(Bound::Number(bound) | Bound::Expr(bound)) => value(bound),
                None => false,
            },
            TypeKind::Named(_) => false,
            TypeKind::Apply { args, .. } => args.iter().any(|arg| match arg {
                TypeArg::Type(ty) => of(ty),
                TypeArg::Value(given) => value(given),
            }),
            TypeKind::Optional(to) | TypeKind::Pointer { to, .. } | TypeKind::ManyPointer { to, .. } => of(to),
            TypeKind::Slice { of: element, .. } => of(element),
            TypeKind::Array { len, of: element, .. } => matches!(len, ArrayLen::Expr(len) if value(len)) || of(element),
            TypeKind::Composite(fields) => fields.iter().any(|field| of(&field.ty)),
            TypeKind::Func { param, result } => of(param) || of(result),
        }
    }

    /// The statements of a block in a value. What a statement binds or a
    /// pattern assigns to is no name of the value; a declaration other
    /// than a function answers `unseen`.
    fn any_in_block(&self, block: BlockId, look: &Look) -> bool {
        let value = |value: &ExprId| self.any_in(*value, look);
        let maybe = |given: &Option<ExprId>| given.as_ref().is_some_and(value);
        let inner = |block: &BlockId| self.any_in_block(*block, look);
        self.ast.block(block).stmts.iter().any(|stmt| match &self.ast.stmt(*stmt).kind {
            StmtKind::Item(decl) => match &decl.kind {
                DeclKind::Func(func) => {
                    let of = |ty: &TypeId| self.any_in_type(*ty, look);
                    let typed = |param: &Param| matches!(&param.kind, ParamKind::Value { ty, .. } if of(ty));
                    func.sig.params.iter().any(typed)
                        || func.sig.result.as_ref().is_some_and(of)
                        || match &func.body {
                            Body::Block(body) => inner(body),
                            Body::Arrow(body) => value(body),
                        }
                }
                _ => look.unseen,
            },
            StmtKind::PatternAssign { value: given, .. } => value(given),
            StmtKind::Let { ty, value: given, .. } => ty.is_some_and(|ty| self.any_in_type(ty, look)) || maybe(given),
            StmtKind::While { cond: Cond::Expr(cond) | Cond::Let { value: cond, .. }, body } => value(cond) || inner(body),
            StmtKind::For { iter, body, .. } => value(iter) || inner(body),
            StmtKind::Loop { body, .. } | StmtKind::Do { body, .. } => inner(body),
            StmtKind::Return { value: given, when } => maybe(given) || maybe(when),
            StmtKind::Break { when, .. } | StmtKind::Continue { when, .. } => maybe(when),
            StmtKind::Defer(given) | StmtKind::Assert(given) | StmtKind::Expr(given) => value(given),
            StmtKind::Assign { target, value: given, .. } => value(target) || value(given),
        })
    }

    /// Whether a def's value names something, or lays out a literal: such a
    /// def stays its name where it is used. A name in it that is a def of
    /// numbers alone is those numbers.
    fn holds_name(&self, value: ExprId, first: bool) -> bool {
        let whole =
            |kind: &ExprKind| matches!(kind, ExprKind::Str(_) | ExprKind::Array(_) | ExprKind::Repeat { .. } | ExprKind::TypeName(_));
        let ask = |name: &Name| self.find(&name.text, name.span.start, first).is_none_or(|found| self.is(found).stays);
        self.any_in(value, &Look { whole: &whole, ask: &ask, unseen: true })
    }

    /// Whether a def's value names a def that is known later.
    fn uses_later(&self, value: ExprId, first: bool) -> bool {
        let ask = |name: &Name| self.find(&name.text, name.span.start, first).is_some_and(|found| self.is(found).later);
        self.any_in(value, &Look { whole: &|_| false, ask: &ask, unseen: false })
    }

    /// Whether a value that names nothing is a literal `mut` can stand
    /// before, whether it is one with no type written after it, and
    /// whether it is a number as written.
    fn shape(&self, value: ExprId, first: bool) -> (bool, bool, bool) {
        let expr = self.ast.expr(value);
        match &expr.kind {
            ExprKind::Int { .. } | ExprKind::Float(_) | ExprKind::Codepoint(_) => (true, true, true),
            ExprKind::Bool(_) | ExprKind::None | ExprKind::Tuple(_) | ExprKind::Paren(_) | ExprKind::Unit => (true, true, false),
            ExprKind::Annotation { expr: inner, .. } => (self.shape(*inner, first).1, false, false),
            // (a mut before a literal is the literal)
            ExprKind::Unary { op: UnOp::Mut, operand } => self.shape(*operand, first),
            ExprKind::Ident(name) => self.find(&name.text, expr.span.start, first).map_or((false, false, false), |found| {
                let is = self.is(found);
                (is.literal, is.plain, is.number)
            }),
            // (a sign before a number is part of the number)
            ExprKind::Unary { op: UnOp::Neg, operand } => {
                let number = self.shape(*operand, first).2;
                (number, number, number)
            }
            _ => (false, false, false),
        }
    }

    /// What is said of a `mut` that was noted, where it stands: a def that
    /// is numbers alone is those numbers, written where its name is, and
    /// one known later is left for the checker.
    fn says(&self, refusal: &Refusal) -> Option<String> {
        let Some(name) = &refusal.def else { return Some(refusal.message.clone()) };
        let is = self.find(&name.name, name.at, false).map(|found| self.is(found));
        let written = is.filter(|is| !is.stays);
        let meant = || refusal.literal.clone().unwrap_or_else(|| refusal.message.clone());
        match name.how {
            MutBefore::Named { negated, typed } => {
                let takes = is.is_some_and(|is| match (is.stays, negated, typed) {
                    (true, ..) => is.later,
                    (false, true, _) => is.number,
                    (false, false, true) => is.plain,
                    (false, false, false) => is.literal,
                });
                (!takes).then(|| refusal.message.clone())
            }
            MutBefore::Called => written.map(|is| if is.plain { meant() } else { refusal.message.clone() }),
            MutBefore::Reached => Some(if written.is_some_and(|is| is.plain) { meant() } else { refusal.message.clone() }),
        }
    }
}

const PRIMITIVES: &[&str] = &["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "u128", "u256", "u512", "f32", "f64", "bool"];
const UNSIGNED: &[&str] = &["u8", "u16", "u32", "u64", "u128", "u256", "u512"];
const CLASSES: &[&str] = &["int", "float", "eq", "ord"];

/// How far a text reads as an integer: hex, binary or decimal digits.
fn int_length(text: &str) -> usize {
    let bytes = text.as_bytes();
    let run = |from: usize, digit: fn(&u8) -> bool| bytes[from.min(bytes.len())..].iter().take_while(|b| digit(b)).count();
    let prefixed = |digit: fn(&u8) -> bool| Some(2 + run(2, digit)).filter(|&length| length > 2);
    let radix = match bytes {
        [b'0', b'x', ..] => prefixed(u8::is_ascii_hexdigit),
        [b'0', b'b', ..] => prefixed(|b| matches!(b, b'0' | b'1')),
        _ => None,
    };
    radix.unwrap_or_else(|| run(0, u8::is_ascii_digit))
}

pub fn is_primitive(name: &str) -> bool {
    PRIMITIVES.contains(&name)
}

impl<'a> Parser<'a> {
    /// Reads the word or the comment that a place is inside of as two: what
    /// stands before the place, and the rest. All from that word on is read
    /// again, each part between two cuts by itself: what starts at a cut may
    /// go on in what follows it, as the x of x".." does.
    fn cut(&mut self, at: usize) {
        // (a source cut that often is wrong anyway, and reading it again costs)
        if self.cuts.contains(&at) || self.cuts.len() >= 64 {
            return;
        }
        let Some(index) = self.tokens.iter().position(|t| at < t.span.end as usize) else { return };
        let whole = self.tokens[index].clone();
        let mut from = whole.span.start as usize;
        if at <= from {
            // (in a comment, from where the word before it ends)
            from = index.checked_sub(1).map_or(0, |before| self.tokens[before].span.end as usize);
        }
        self.cuts.push(at);
        self.cuts.sort_unstable();
        let ends: Vec<usize> = self.cuts.iter().copied().filter(|&cut| cut > from).chain([self.source.len()]).collect();
        self.tokens.truncate(index);
        for to in ends {
            let Some(text) = self.source.get(from..to) else { break };
            let first = self.tokens.len();
            for mut part in lex(text) {
                if part.kind == Tok::Eof && to < self.source.len() {
                    continue;
                }
                part.span = Span::new(part.span.start + from as u32, part.span.end + from as u32);
                part.fails_at += from as u32;
                self.tokens.push(part);
            }
            if let Some(part) = self.tokens.get_mut(first) {
                (part.joined, part.newline_before) = if first == index { (whole.joined, whole.newline_before) } else { (true, false) };
            }
            from = to;
        }
    }

    /// Reads the number `n` tokens ahead only as far as `reads` says one
    /// goes there, and the rest of it as what comes next: a memory's size is
    /// an integer and a bound is digits, whatever follows them.
    fn cut_number(&mut self, n: usize, reads: fn(&str) -> usize) {
        let token = self.tok_at(n);
        if !matches!(token.kind, Tok::Int | Tok::Float) {
            return;
        }
        let length = reads(token.span.text(self.source));
        if length > 0 && length < (token.span.end - token.span.start) as usize {
            let at = token.span.start as usize + length;
            self.cut(at);
            // (what was read of the tokens after it is of other tokens now)
            self.expr_memo.clear();
            self.type_memo.clear();
        }
    }

    fn new(source: &'a str) -> Parser<'a> {
        Parser {
            source,
            tokens: lex(source),
            pos: 0,
            ast: Ast::default(),
            nesting: 0,
            heights: Vec::new(),
            type_heights: Vec::new(),
            stmt_heights: Vec::new(),
            block_heights: Vec::new(),
            furthest: 0,
            expected: Vec::new(),
            fatal: None,
            refused: Vec::new(),
            cuts: Vec::new(),
            known: Vec::new(),
            known_at: HashSet::new(),
            unread: HashSet::new(),
            expr_memo: HashMap::new(),
            type_memo: HashMap::new(),
            lenient: false,
            margin: 0,
        }
    }

    // ------------------------------------------------------------- tokens

    fn tok(&self) -> &Token {
        &self.tokens[self.pos]
    }
    fn kind(&self) -> Tok {
        self.tokens[self.pos].kind
    }
    fn kind_at(&self, n: usize) -> Tok {
        self.tokens[(self.pos + n).min(self.tokens.len() - 1)].kind
    }
    fn tok_at(&self, n: usize) -> &Token {
        &self.tokens[(self.pos + n).min(self.tokens.len() - 1)]
    }
    fn text(&self) -> &'a str {
        self.tok().span.text(self.source)
    }
    fn text_at(&self, n: usize) -> &'a str {
        self.tok_at(n).span.text(self.source)
    }
    fn span(&self) -> Span {
        self.tok().span
    }
    /// The end of the token before this one.
    fn prev_end(&self) -> u32 {
        if self.pos == 0 {
            0
        } else {
            self.tokens[self.pos - 1].span.end
        }
    }
    fn bump(&mut self) -> Span {
        let span = self.span();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        span
    }
    fn at(&self, p: P) -> bool {
        self.kind() == Tok::P(p)
    }
    fn at_kw(&self, kw: Kw) -> bool {
        self.kind() == Tok::Kw(kw)
    }
    /// A name that is a keyword only where it stands: `test`, `assert`, `brand`.
    fn at_word(&self, word: &str) -> bool {
        self.kind() == Tok::Ident && self.text() == word
    }
    fn eat(&mut self, p: P) -> bool {
        if self.at(p) {
            self.bump();
            true
        } else {
            self.miss(p.text_quoted());
            false
        }
    }
    fn eat_kw(&mut self, kw: Kw) -> bool {
        if self.at_kw(kw) {
            self.bump();
            true
        } else {
            false
        }
    }
    fn expect(&mut self, p: P) -> PResult<Span> {
        if self.at(p) {
            Ok(self.bump())
        } else {
            self.fail(p.text_quoted())
        }
    }
    /// The `=` of a declaration or an assignment. The first character of
    /// `==` or `=>` reads as one, so the failure is at the second.
    fn expect_eq(&mut self) -> PResult<Span> {
        if matches!(self.kind(), Tok::P(P::EqEq | P::FatArrow)) {
            self.miss_at(self.span().start + 1, "an expression");
            return Err(Fail);
        }
        self.expect(P::Eq)
    }
    fn expect_kw(&mut self, kw: Kw, shown: &'static str) -> PResult<Span> {
        if self.at_kw(kw) {
            Ok(self.bump())
        } else {
            self.fail(shown)
        }
    }

    /// Where a failure at this token is: its start, or for what is no token
    /// the place where reading it went wrong.
    fn here(&self) -> u32 {
        let token = self.tok();
        if token.kind == Tok::Error {
            token.fails_at
        } else {
            token.span.start
        }
    }
    /// Notes what could have stood at this token, without failing. A string
    /// or a literal in single quotes that does not read is read as far as it
    /// goes only where one could stand: anywhere else its quote is what is
    /// wrong.
    fn miss(&mut self, what: &'static str) {
        let token = self.tok();
        let text = token.span.text(self.source);
        let quoted = token.kind == Tok::Error && token.fails_at > token.span.start;
        let read = match what {
            "an expression" => true,
            "a string" => !text.starts_with('\''),
            _ => false,
        };
        // The b or x a word starts with is the start of a string where one
        // is due: what is wrong comes after that letter
        let letter =
            what == "a string" && matches!(token.kind, Tok::Ident | Tok::Kw(_)) && (text.starts_with('x') || text.starts_with('b'));
        let at = if letter {
            token.span.start + 1
        } else if quoted && !read {
            token.span.start
        } else {
            self.here()
        };
        self.miss_at(at, what);
    }
    /// Notes what could have stood at a place inside this token: after the
    /// part of it that reads as something else.
    fn miss_at(&mut self, at: u32, what: &'static str) {
        if at > self.furthest {
            self.furthest = at;
            self.expected.clear();
        }
        if at == self.furthest && !self.expected.contains(&what) {
            self.expected.push(what);
        }
    }
    fn fail<T>(&mut self, what: &'static str) -> PResult<T> {
        self.miss(what);
        Err(Fail)
    }
    /// Notes what was read and is refused; `order` is its place among the
    /// others, the offset its check comes at as the source is gone through.
    fn refuse(&mut self, order: u32, span: Span, message: String) {
        self.refused.push(Refusal { order, ended: false, span, message, def: None, literal: None });
    }
    /// The first thing the language refuses in a source that reads whole: a
    /// literal that is none, or what the parser noted. The defs and imports
    /// of the module are looked at before the rest, so what is refused in
    /// one comes first.
    fn first_refused(&mut self) -> Option<SyntaxError> {
        let defs = self.refused.iter().any(|r| r.def.is_some()).then(|| Defs::new(&self.ast, &self.known));
        let says = |r: &Refusal| match &defs {
            Some(defs) => defs.says(r),
            None => Some(r.message.clone()),
        };
        let looked: Vec<Span> = self
            .ast
            .decls
            .iter()
            .filter_map(|decl| {
                let item = match &decl.kind {
                    DeclKind::Export { item, .. } => item,
                    _ => decl,
                };
                matches!(item.kind, DeclKind::Def { .. } | DeclKind::Import(_)).then_some(item.span)
            })
            .collect();
        let late = |at: u32| {
            let after = looked.partition_point(|span| span.start <= at);
            !(after > 0 && at <= looked[after - 1].end)
        };
        let read = |t: &&Token| !self.unread.contains(&t.span.start);
        let literals = self.tokens.iter().filter(read).filter_map(|t| Some((t.span.start, 1, t.span, t.refused.clone()?)));
        let noted = self.refused.iter().filter_map(|r| Some((r.order, if r.ended { 0 } else { 2 }, r.span, says(r)?)));
        // (a literal comes before what is noted at its own place, and after what ends there)
        let first = literals.chain(noted).min_by_key(|(order, kind, ..)| (late(*order), *order, *kind));
        first.map(|(_, _, span, message)| SyntaxError { span, message })
    }

    /// Notes a name a def may stand behind, known from where its
    /// declaration ends.
    fn know(&mut self, name: &str, at: u32, what: KnownAs) {
        if self.known_at.insert(at) {
            self.known.push(Known { name: name.to_string(), at, from: self.prev_end(), what });
        }
    }
    fn fatal<T>(&mut self, span: Span, message: String) -> PResult<T> {
        if self.fatal.as_ref().is_none_or(|f| span.start < f.span.start) {
            self.fatal = Some(SyntaxError { span, message });
        }
        Err(Fail)
    }

    fn error(&mut self) -> SyntaxError {
        if let Some(fatal) = self.fatal.take() {
            return fatal;
        }
        let at = self.furthest;
        let tried = |what: &[&str]| self.expected.iter().any(|e| what.contains(e));
        let tried = Tried {
            eq: tried(&["\"=\""]),
            name: tried(&["a name", "an expression", "a bound: a decimal number, a name, or an expression in parentheses"]),
            operand: tried(&["an expression"]),
            brace: tried(&["\"{\""]),
            arrow: tried(&["\"=>\""]),
            close: tried(&["\"}\""]),
        };
        if let Some(advice) = advice::advise(self.source, at as usize, &tried) {
            let at = advice.at as u32;
            return SyntaxError { span: Span::new(at, at), message: advice.sentence };
        }
        let list = match self.expected.as_slice() {
            [] => "something else".to_string(),
            [one] => one.to_string(),
            [a, b] => format!("{a} or {b}"),
            [rest @ .., last] => format!("{}, or {last}", rest.join(", ")),
        };
        SyntaxError { span: Span::new(at, at), message: format!("Expected {list}") }
    }

    fn enter(&mut self) -> PResult<()> {
        self.nesting += 1;
        // The text is counted before it is parsed. What it does not count,
        // a prefix before an if, still nests a call here.
        if self.nesting > 2 * MAX_NESTING {
            return self.fatal(Span::default(), format!("nested too deeply to parse: {NESTING_LIMIT}"));
        }
        Ok(())
    }
    fn leave(&mut self) {
        self.nesting -= 1;
    }
    /// Runs a part that nests one deeper.
    fn nested<T>(&mut self, part: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        self.enter()?;
        let result = part(self);
        self.leave();
        result
    }

    /// Tries a part, and goes back to where it started if it fails.
    fn attempt<T>(&mut self, part: impl FnOnce(&mut Self) -> PResult<T>) -> Option<T> {
        if self.fatal.is_some() {
            return None;
        }
        let (pos, nesting, refused) = (self.pos, self.nesting, self.refused.len());
        match part(self) {
            Ok(value) => Some(value),
            Err(Fail) => {
                self.pos = pos;
                self.nesting = nesting;
                // What was refused in a reading that is given up is not said
                self.refused.truncate(refused);
                None
            }
        }
    }

    // -------------------------------------------------------------- arenas

    fn new_expr(&mut self, kind: ExprKind, span: Span, children: &[ExprId]) -> PResult<ExprId> {
        // (its operands, and the types and blocks it holds)
        let mut inside = children.iter().map(|c| self.heights[c.index()]).max().unwrap_or(0);
        match &kind {
            ExprKind::Cast { ty, .. } | ExprKind::Annotation { ty, .. } | ExprKind::Sizeof(ty) | ExprKind::Type(ty) => {
                inside = inside.max(self.type_heights[ty.index()]);
            }
            ExprKind::If { branches, else_block } => {
                for block in branches.iter().map(|b| b.block).chain(*else_block) {
                    inside = inside.max(self.block_heights[block.index()]);
                }
            }
            _ => {}
        }
        if inside >= MAX_DEPTH {
            return self.fatal(span, too_deep());
        }
        let id = ExprId(self.ast.exprs.len() as u32);
        self.ast.exprs.push(Expr { kind, span });
        self.heights.push(inside + 1);
        Ok(id)
    }
    fn new_type(&mut self, kind: TypeKind, span: Span) -> TypeId {
        let of = |t: &TypeId| self.type_heights[t.index()];
        let value = |e: &ExprId| self.heights[e.index()];
        let inside = match &kind {
            TypeKind::Prim { bound: Some(Bound::Number(e) | Bound::Expr(e)), .. } => value(e),
            TypeKind::Prim { .. } | TypeKind::Named(_) => 0,
            TypeKind::Apply { args, .. } => args
                .iter()
                .map(|arg| match arg {
                    TypeArg::Type(t) => of(t),
                    TypeArg::Value(e) => value(e),
                })
                .max()
                .unwrap_or(0),
            TypeKind::Optional(to) | TypeKind::Pointer { to, .. } | TypeKind::ManyPointer { to, .. } => of(to),
            TypeKind::Slice { of: element, .. } => of(element),
            TypeKind::Array { len, of: element, .. } => match len {
                ArrayLen::Expr(e) => of(element).max(value(e)),
                ArrayLen::NullTerminated => of(element),
            },
            TypeKind::Composite(fields) => fields.iter().map(|f| of(&f.ty)).max().unwrap_or(0),
            TypeKind::Func { param, result } => of(param).max(of(result)),
        };
        let id = TypeId(self.ast.types.len() as u32);
        self.ast.types.push(TypeExpr { kind, span });
        let height = self.deeper(inside, span);
        self.type_heights.push(height);
        id
    }
    fn new_stmt(&mut self, kind: StmtKind, span: Span) -> StmtId {
        let inside = self.stmt_inside(&kind);
        let id = StmtId(self.ast.stmts.len() as u32);
        self.ast.stmts.push(Stmt { kind, span });
        let height = self.deeper(inside, span);
        self.stmt_heights.push(height);
        id
    }
    fn new_block(&mut self, stmts: Vec<StmtId>, broken: Vec<Span>, span: Span) -> BlockId {
        let inside = stmts.iter().map(|s| self.stmt_heights[s.index()]).max().unwrap_or(0);
        let id = BlockId(self.ast.blocks.len() as u32);
        self.ast.blocks.push(Block { stmts, broken, span });
        let height = self.deeper(inside, span);
        self.block_heights.push(height);
        id
    }

    /// One deeper than what is inside. Past the limit the source is
    /// refused, though the rest of it is still read.
    fn deeper(&mut self, inside: u32, span: Span) -> u32 {
        if inside >= MAX_DEPTH {
            let _ = self.fatal::<()>(span, too_deep());
            return MAX_DEPTH;
        }
        inside + 1
    }

    /// How deep the deepest part of a statement is.
    fn stmt_inside(&self, kind: &StmtKind) -> u32 {
        let value = |e: &ExprId| self.heights[e.index()];
        let maybe = |e: &Option<ExprId>| e.as_ref().map_or(0, value);
        let ty = |t: &Option<TypeId>| t.map_or(0, |t| self.type_heights[t.index()]);
        let block = |b: &BlockId| self.block_heights[b.index()];
        let cond = |c: &Cond| match c {
            Cond::Expr(e) | Cond::Let { value: e, .. } => value(e),
        };
        match kind {
            StmtKind::Item(decl) => self.decl_inside(decl),
            StmtKind::Let { ty: of, value, .. } => ty(of).max(maybe(value)),
            StmtKind::While { cond: c, body } => cond(c).max(block(body)),
            StmtKind::For { iter, body, .. } => value(iter).max(block(body)),
            StmtKind::Loop { body, .. } | StmtKind::Do { body, .. } => block(body),
            StmtKind::Return { value, when } => maybe(value).max(maybe(when)),
            StmtKind::Break { when, .. } | StmtKind::Continue { when, .. } => maybe(when),
            StmtKind::Defer(e) | StmtKind::Assert(e) | StmtKind::Expr(e) | StmtKind::PatternAssign { value: e, .. } => value(e),
            StmtKind::Assign { target, value: v, .. } => value(target).max(value(v)),
        }
    }

    /// How deep the deepest part of a declaration in a body is.
    fn decl_inside(&self, decl: &Decl) -> u32 {
        let value = |e: &ExprId| self.heights[e.index()];
        let maybe = |e: &Option<ExprId>| e.as_ref().map_or(0, value);
        let of = |t: &TypeId| self.type_heights[t.index()];
        let ty = |t: &Option<TypeId>| t.as_ref().map_or(0, of);
        let params = |params: &[Param]| {
            let one = |p: &Param| match &p.kind {
                ParamKind::Value { ty, .. } => of(ty),
                ParamKind::Type { .. } => 0,
            };
            params.iter().map(one).max().unwrap_or(0)
        };
        let sig = |sig: &FuncSig| params(&sig.params).max(ty(&sig.result));
        match &decl.kind {
            DeclKind::Import(import) => {
                let item = |item: &ImportItem| match &item.kind {
                    ImportKind::Func { sig: s, .. } => sig(s),
                    ImportKind::TypeFunc { params: p, .. } => params(p),
                    ImportKind::Global { ty, .. } => of(ty),
                    ImportKind::Def { .. } | ImportKind::Name(_) => 0,
                    ImportKind::Type(decl) => of(&decl.ty),
                };
                import.items.iter().map(item).max().unwrap_or(0)
            }
            DeclKind::Export { item, .. } => self.decl_inside(item),
            DeclKind::Func(f) => sig(&f.sig).max(match &f.body {
                Body::Block(b) => self.block_heights[b.index()],
                Body::Arrow(e) => value(e),
            }),
            DeclKind::TypeFunc(f) => params(&f.params).max(of(&f.body)),
            DeclKind::Type(decl) => of(&decl.ty),
            DeclKind::Enum(decl) => decl.variants.iter().flat_map(|v| &v.fields).map(|f| of(&f.ty)).max().unwrap_or(0),
            DeclKind::Data(data) => ty(&data.ty).max(maybe(&data.place)).max(value(&data.value)),
            DeclKind::Def { value: v, .. } => value(v),
            DeclKind::Global { ty: of, value, .. } => ty(of).max(maybe(value)),
            DeclKind::Memory { pages } => maybe(pages),
            DeclKind::Test(test) => test.items.iter().map(|s| self.stmt_heights[s.index()]).max().unwrap_or(0),
        }
    }
    fn since(&self, start: Span) -> Span {
        Span::new(start.start, self.prev_end().max(start.start))
    }

    fn name(&mut self) -> PResult<Name> {
        if self.kind() == Tok::Ident {
            let text = self.text().to_string();
            Ok(Name { text, span: self.bump() })
        } else {
            self.fail("a name")
        }
    }
    fn type_name(&mut self) -> PResult<Name> {
        if self.kind() == Tok::TypeIdent {
            let text = self.text().to_string();
            Ok(Name { text, span: self.bump() })
        } else {
            self.fail("a capitalised name")
        }
    }
    fn string(&mut self) -> PResult<StrLit> {
        if matches!(self.kind(), Tok::Str | Tok::HexStr) {
            let bytes = string_bytes(self.text());
            Ok(StrLit { bytes, span: self.bump() })
        } else {
            self.fail("a string")
        }
    }
    /// Whether `_` stands here alone. Before what a name goes on with
    /// (`_count`) it is no `_`, and the failure is after it.
    fn at_discard(&mut self) -> bool {
        if self.kind() != Tok::Discard {
            return false;
        }
        let next = self.tok_at(1);
        let goes_on = next.joined && self.source.as_bytes().get(next.span.start as usize).is_some_and(|&b| is_ident_char(b));
        if goes_on {
            self.miss_at(next.span.start, "what ends a name");
        }
        !goes_on
    }
    /// A string that names something the module holds as UTF-8 text: a byte
    /// that is no part of a character is refused.
    fn name_string(&mut self, what: &str) -> PResult<StrLit> {
        let name = self.string()?;
        if let Err(e) = std::str::from_utf8(&name.bytes) {
            let bad = name.bytes[e.valid_up_to()];
            self.refuse(name.span.start, name.span, format!("{what} is UTF-8 text: \\x{bad:02x} is no character of it"));
        }
        Ok(name)
    }
    /// A name, or None for `_`.
    fn binding(&mut self) -> PResult<Option<Name>> {
        if self.at_discard() {
            self.bump();
            Ok(None)
        } else {
            self.name().map(Some)
        }
    }

    // -------------------------------------------------------- declarations

    fn module(&mut self) -> PResult<()> {
        while self.kind() != Tok::Eof {
            let decl = self.decl()?;
            self.ast.decls.push(decl);
        }
        Ok(())
    }

    fn decl(&mut self) -> PResult<Decl> {
        let start = self.span();
        let kind = match self.kind() {
            Tok::Kw(Kw::Import) => DeclKind::Import(self.import()?),
            Tok::Kw(Kw::Export) => self.export()?,
            Tok::Kw(Kw::Func | Kw::Inline) => self.func()?,
            Tok::Kw(Kw::Type) => DeclKind::Type(self.type_decl()?),
            Tok::Kw(Kw::Enum) => self.enum_decl()?,
            Tok::Kw(Kw::Data) => self.data()?,
            Tok::Kw(Kw::Def) => self.def()?,
            Tok::Kw(Kw::Global) => self.global()?,
            Tok::Kw(Kw::Memory) => self.memory()?,
            Tok::Ident if self.at_test() => DeclKind::Test(self.test()?),
            _ => return self.fail("a declaration"),
        };
        Ok(Decl { kind, span: self.since(start) })
    }

    /// Whether a test starts here: `test` and its name. Without a name the
    /// failure is where the name is due.
    fn at_test(&mut self) -> bool {
        if !self.at_word("test") {
            return false;
        }
        let named = matches!(self.kind_at(1), Tok::Str | Tok::HexStr);
        if !named {
            // (a string that does not read is read as far as it goes)
            let next = self.tok_at(1);
            let text = next.span.text(self.source);
            let at = if next.kind == Tok::Error && !text.starts_with('\'') {
                next.fails_at
            } else if matches!(next.kind, Tok::Ident | Tok::Kw(_)) && (text.starts_with('x') || text.starts_with('b')) {
                // (the letter a string may start with)
                next.span.start + 1
            } else {
                next.span.start
            };
            self.miss_at(at, "a string");
        }
        named
    }

    fn import(&mut self) -> PResult<ImportDecl> {
        self.bump();
        let module = self.name_string("a module an import names")?;
        let mut items = Vec::new();
        let group = self.at(P::LParen);
        if group {
            self.bump();
            loop {
                items.push(self.import_item(true)?);
                if self.at(P::RParen) {
                    self.bump();
                    break;
                }
            }
            // Only another source file says what a name alone is
            let source = [&b"./"[..], b"../", b"/"].iter().any(|start| module.bytes.starts_with(start));
            let alone = items.iter().find(|item| matches!(item.kind, ImportKind::Name(_)));
            if let (false, Some(alone)) = (source, alone) {
                let message = format!(
                    "{} of the host needs its declaration, as in \"log\" func log(x: i32): only the host knows what it is",
                    alone.span.text(self.source)
                );
                self.refused.push(Refusal { order: self.prev_end(), ended: true, span: alone.span, message, def: None, literal: None });
            }
        } else {
            items.push(self.import_item(false)?);
        }
        for item in &items {
            if let ImportKind::Def { name } | ImportKind::Name(name) = &item.kind {
                let (name, at) = (name.text.clone(), item.span.start);
                self.know(&name, at, KnownAs::Imported);
            }
        }
        Ok(ImportDecl { module, items, group })
    }

    /// One thing an import names. In parentheses (`listed`) it may be a
    /// name alone, which is then what the other file declares it as.
    fn import_item(&mut self, listed: bool) -> PResult<ImportItem> {
        let start = self.span();
        let declared = matches!(self.kind_at(1), Tok::Kw(Kw::Func | Kw::Global | Kw::Def | Kw::Type));
        if listed && !declared && matches!(self.kind(), Tok::Str | Tok::HexStr) {
            let name = self.string()?;
            self.miss("\"func\", \"global\", \"def\" or \"type\"");
            let text = name.span.text(self.source);
            // ("stone", "Vec": a string that is a name as it is written)
            let inner = Span::new(name.span.start + 1, name.span.end - 1);
            let word = text.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')).filter(|word| {
                let named = lex(word);
                named.len() == 2 && matches!(named[0].kind, Tok::Ident | Tok::TypeIdent) && named[0].span.end as usize == word.len()
            });
            let ident = match word {
                Some(word) => Name { text: word.to_string(), span: inner },
                None => {
                    let message = format!("{text} can't be a name here: give it one in its declaration, as in {text} def its_name");
                    self.refuse(name.span.start, name.span, message);
                    self.unread.insert(name.span.start);
                    Name { text: String::new(), span: name.span }
                }
            };
            return Ok(ImportItem { name, at: ident.span.start, kind: ImportKind::Name(ident), span: self.since(start) });
        }
        let name = self.name_string("the name an import gives")?;
        let at = self.span().start;
        let kind = match self.kind() {
            Tok::Kw(Kw::Func) => {
                self.bump();
                let generic = if self.kind() == Tok::TypeIdent {
                    self.attempt(|p| {
                        let name = p.type_name()?;
                        let params = p.param_list()?;
                        p.expect(P::Arrow)?;
                        p.expect_kw(Kw::Type, "\"type\"")?;
                        Ok(ImportKind::TypeFunc { name, params })
                    })
                } else {
                    None
                };
                if let Some(generic) = generic {
                    generic
                } else {
                    let name = if self.kind() == Tok::Ident { Some(self.name()?) } else { None };
                    let sig = self.signature()?;
                    ImportKind::Func { name, sig }
                }
            }
            Tok::Kw(Kw::Global) => {
                self.bump();
                let name = self.name()?;
                self.expect(P::Colon)?;
                ImportKind::Global { name, ty: self.ty()? }
            }
            Tok::Kw(Kw::Def) => {
                self.bump();
                ImportKind::Def { name: self.name()? }
            }
            Tok::Kw(Kw::Type) => ImportKind::Type(self.type_decl()?),
            _ => return self.fail("\"func\", \"global\", \"def\" or \"type\""),
        };
        Ok(ImportItem { name, at, kind, span: self.since(start) })
    }

    fn export(&mut self) -> PResult<DeclKind> {
        self.bump();
        if self.at_kw(Kw::Type) {
            let start = self.span();
            let decl = self.type_decl()?;
            return Ok(DeclKind::Export { name: None, item: Box::new(Decl { kind: DeclKind::Type(decl), span: self.since(start) }) });
        }
        // (an enum is exported by its own name too, with its variants by theirs)
        if self.at_kw(Kw::Enum) {
            let start = self.span();
            let kind = self.enum_decl()?;
            return Ok(DeclKind::Export { name: None, item: Box::new(Decl { kind, span: self.since(start) }) });
        }
        let name = if matches!(self.kind(), Tok::Str | Tok::HexStr) {
            Some(self.name_string("an export's name")?)
        } else {
            self.miss("a string");
            None
        };
        let start = self.span();
        let kind = match self.kind() {
            Tok::Kw(Kw::Func | Kw::Inline) => self.func()?,
            Tok::Kw(Kw::Global) => self.global()?,
            Tok::Kw(Kw::Def) => self.def()?,
            Tok::Kw(Kw::Memory) => self.memory()?,
            // (a type and an enum are exported only by their own names)
            _ if name.is_none() => return self.fail("\"func\", \"global\", \"def\", \"memory\", \"type\" or \"enum\""),
            _ => return self.fail("\"func\", \"global\", \"def\" or \"memory\""),
        };
        Ok(DeclKind::Export { name, item: Box::new(Decl { kind, span: self.since(start) }) })
    }

    fn func(&mut self) -> PResult<DeclKind> {
        let inline = self.eat_kw(Kw::Inline);
        self.expect_kw(Kw::Func, "\"func\"")?;
        if self.kind() == Tok::TypeIdent {
            // A capitalised name and its parameters, or else a function
            // without a name that takes one value of that type
            if let Some(decl) = self.attempt(|p| p.func_upper(inline)) {
                return Ok(decl);
            }
        }
        let name = if self.kind() == Tok::Ident {
            Some(self.name()?)
        } else {
            self.miss("a name");
            None
        };
        let sig = self.signature()?;
        let body = self.body()?;
        Ok(DeclKind::Func(FuncDecl { inline, name, sig, body }))
    }

    /// A generic type, or a function named with a capital, which the
    /// checker says is wrong.
    fn func_upper(&mut self, inline: bool) -> PResult<DeclKind> {
        let name = self.type_name()?;
        let params = self.param_list()?;
        if self.at(P::Arrow) && self.kind_at(1) == Tok::Kw(Kw::Type) {
            self.bump();
            self.bump();
            self.expect(P::FatArrow)?;
            let brand = self.at_word("brand");
            if brand {
                self.bump();
            }
            let body = self.ty()?;
            return Ok(DeclKind::TypeFunc(TypeFuncDecl { name, params, brand, body }));
        }
        let result = if self.at(P::Arrow) {
            self.bump();
            Some(self.ty()?)
        } else {
            None
        };
        let body = self.body()?;
        Ok(DeclKind::Func(FuncDecl { inline, name: Some(name), sig: FuncSig { params, plain: false, result }, body }))
    }

    fn at_next(&self, p: P) -> bool {
        self.kind_at(1) == Tok::P(p)
    }

    fn signature(&mut self) -> PResult<FuncSig> {
        let listed = if self.at(P::LParen) { self.attempt(|p| p.signature_after_params()) } else { None };
        if let Some(sig) = listed {
            return Ok(sig);
        }
        let start = self.span();
        let ty = self.base_type()?;
        let span = self.since(start);
        let result = self.result()?;
        Ok(FuncSig { params: vec![Param { comptime: false, kind: ParamKind::Value { name: None, ty }, span }], plain: true, result })
    }

    fn signature_after_params(&mut self) -> PResult<FuncSig> {
        let params = self.param_list()?;
        let result = self.result()?;
        Ok(FuncSig { params, plain: false, result })
    }

    fn result(&mut self) -> PResult<Option<TypeId>> {
        if self.at(P::Arrow) {
            self.bump();
            Ok(Some(self.ty()?))
        } else {
            Ok(None)
        }
    }

    fn param_list(&mut self) -> PResult<Vec<Param>> {
        self.expect(P::LParen)?;
        self.nested(|p| {
            let mut params = Vec::new();
            if !p.at(P::RParen) {
                loop {
                    params.push(p.param()?);
                    if !p.eat(P::Comma) {
                        break;
                    }
                }
            }
            p.expect(P::RParen)?;
            Ok(params)
        })
    }

    fn at_classes(&self, n: usize) -> bool {
        self.kind_at(n) == Tok::Kw(Kw::Type) || (self.kind_at(n) == Tok::Ident && CLASSES.contains(&self.text_at(n)))
    }

    fn param(&mut self) -> PResult<Param> {
        let start = self.span();
        let comptime = self.eat_kw(Kw::Comptime);
        let named = matches!(self.kind(), Tok::Ident | Tok::TypeIdent) && self.at_next(P::Colon);
        let type_param = named && self.at_classes(2) && (comptime || self.kind() == Tok::TypeIdent);
        if named && !comptime && self.kind() == Tok::TypeIdent && !type_param {
            // `Width: u32` is read as far as a type parameter goes: a class is due
            self.miss_at(self.tok_at(2).span.start, "\"type\" or a class");
        }
        let kind = if type_param {
            let text = self.text().to_string();
            let name = Name { text, span: self.bump() };
            self.bump();
            let mut classes = Vec::new();
            if !self.eat_kw(Kw::Type) {
                loop {
                    classes.push(self.name()?);
                    if self.at(P::PlusEq) {
                        // (the + of += is read, and a class is due at the =)
                        let after = self.span().start + 1;
                        self.miss_at(after, "\"int\", \"float\", \"eq\" or \"ord\"");
                    }
                    if !self.at(P::Plus) {
                        break;
                    }
                    self.bump();
                    if !(self.kind() == Tok::Ident && CLASSES.contains(&self.text())) {
                        return self.fail("\"int\", \"float\", \"eq\" or \"ord\"");
                    }
                }
            }
            ParamKind::Type { name, classes }
        } else if comptime {
            let text = self.text().to_string();
            if !matches!(self.kind(), Tok::Ident | Tok::TypeIdent) {
                return self.fail("a name");
            }
            let name = Name { text, span: self.bump() };
            self.expect(P::Colon)?;
            ParamKind::Value { name: Some(name), ty: self.ty()? }
        } else {
            let field = self.field()?;
            ParamKind::Value { name: field.name, ty: field.ty }
        };
        Ok(Param { comptime, kind, span: self.since(start) })
    }

    fn field(&mut self) -> PResult<Field> {
        if self.kind() == Tok::Ident && self.at_next(P::Colon) {
            let name = self.name()?;
            self.bump();
            return Ok(Field { name: Some(name), ty: self.ty()? });
        }
        if self.kind() == Tok::Ident {
            // A name, as far as it is read, wants its type
            let next = self.tok_at(1).span.start;
            self.miss_at(next, "\":\"");
        } else {
            self.miss("a name");
        }
        Ok(Field { name: None, ty: self.ty()? })
    }

    fn field_list(&mut self) -> PResult<Vec<Field>> {
        let mut fields = vec![self.field()?];
        while self.eat(P::Comma) {
            fields.push(self.field()?);
        }
        Ok(fields)
    }

    fn body(&mut self) -> PResult<Body> {
        if self.at(P::FatArrow) {
            self.bump();
            Ok(Body::Arrow(self.expr()?))
        } else if self.at(P::LBrace) {
            Ok(Body::Block(self.block()?))
        } else {
            self.miss("\"=>\"");
            self.fail("\"{\"")
        }
    }

    fn type_decl(&mut self) -> PResult<TypeDecl> {
        self.expect_kw(Kw::Type, "\"type\"")?;
        let name = self.type_name()?;
        self.expect_eq()?;
        if self.at_kw(Kw::Extern) {
            let start = self.bump();
            self.expect(P::LParen)?;
            let fields = self.nested(|p| {
                let fields = p.field_list()?;
                p.expect(P::RParen)?;
                Ok(fields)
            })?;
            let span = self.since(start);
            let ty = self.new_type(TypeKind::Composite(fields), span);
            return Ok(TypeDecl { name, brand: false, extern_layout: true, ty });
        }
        let brand = self.at_word("brand");
        if brand {
            self.bump();
        }
        Ok(TypeDecl { name, brand, extern_layout: false, ty: self.ty()? })
    }

    fn enum_decl(&mut self) -> PResult<DeclKind> {
        self.bump();
        let name = self.type_name()?;
        self.expect(P::LBrace)?;
        let mut variants = Vec::new();
        while !self.at(P::RBrace) {
            let start = self.span();
            let name = self.type_name()?;
            let mut fields = Vec::new();
            if self.at(P::LParen) {
                self.bump();
                fields = self.nested(|p| {
                    let fields = p.field_list()?;
                    p.expect(P::RParen)?;
                    Ok(fields)
                })?;
            }
            variants.push(EnumVariant { name, fields, span: self.since(start) });
            if self.at(P::Comma) {
                self.bump();
            }
        }
        self.bump();
        Ok(DeclKind::Enum(EnumDecl { name, variants }))
    }

    fn data(&mut self) -> PResult<DeclKind> {
        self.bump();
        let name = self.name()?;
        let ty = if self.at(P::Colon) {
            self.bump();
            Some(self.ty()?)
        } else {
            None
        };
        let place = if self.at(P::At) {
            self.bump();
            Some(self.expr()?)
        } else {
            None
        };
        self.expect_eq()?;
        let value = self.expr()?;
        self.know(&name.text, name.span.start, KnownAs::Data);
        Ok(DeclKind::Data(DataDecl { name, ty, place, value }))
    }

    fn def(&mut self) -> PResult<DeclKind> {
        self.bump();
        let name = self.name()?;
        self.expect_eq()?;
        let value = self.expr()?;
        self.know(&name.text, name.span.start, KnownAs::Def(value));
        Ok(DeclKind::Def { name, value })
    }

    fn global(&mut self) -> PResult<DeclKind> {
        self.bump();
        let pattern = self.pattern()?;
        let ty = self.annotation()?;
        let value = self.assigned()?;
        Ok(DeclKind::Global { pattern, ty, value })
    }

    /// `= value` after a let or a global, if it has one.
    fn assigned(&mut self) -> PResult<Option<ExprId>> {
        if self.at(P::Eq) {
            self.bump();
            return Ok(Some(self.expr()?));
        }
        if matches!(self.kind(), Tok::P(P::EqEq | P::FatArrow)) {
            self.miss_at(self.span().start + 1, "an expression");
        }
        self.miss("\"=\"");
        Ok(None)
    }

    fn memory(&mut self) -> PResult<DeclKind> {
        self.bump();
        let signed = self.at(P::Minus) && self.tok_at(1).joined;
        self.cut_number(usize::from(signed), int_length);
        let negative = self.at(P::Minus) && self.kind_at(1) == Tok::Int && self.tok_at(1).joined;
        if self.at(P::Minus) && !negative {
            // The sign of a size is part of the number
            let end = self.span().end;
            self.miss_at(end, "a digit");
        } else if self.at(P::Arrow) {
            // (and the - of -> is a sign)
            let sign = self.span().start + 1;
            self.miss_at(sign, "a digit");
        }
        let pages = if self.kind() == Tok::Int || negative {
            let start = self.span();
            if negative {
                self.bump();
            }
            let (radix, digits) = int_digits(self.text());
            self.bump();
            let span = self.since(start);
            Some(self.new_expr(ExprKind::Int { negative, radix, digits }, span, &[])?)
        } else {
            None
        };
        Ok(DeclKind::Memory { pages })
    }

    fn test(&mut self) -> PResult<TestDecl> {
        self.bump();
        let name = self.string()?;
        self.expect(P::LBrace)?;
        let (items, broken) = self.nested(|p| p.items(Self::test_item))?;
        Ok(TestDecl { name, items, broken })
    }

    fn test_item(&mut self) -> PResult<StmtId> {
        let start = self.span();
        let nested = if self.at_test() { self.attempt(|p| p.test()) } else { None };
        let kind = match self.kind() {
            _ if nested.is_some() => DeclKind::Test(nested.ok_or(Fail)?),
            Tok::Kw(Kw::Import) => DeclKind::Import(self.import()?),
            Tok::Kw(Kw::Data) => self.data()?,
            Tok::Kw(Kw::Def) => self.def()?,
            _ => return self.stmt(),
        };
        let span = self.since(start);
        Ok(self.new_stmt(StmtKind::Item(Box::new(Decl { kind, span })), span))
    }

    // --------------------------------------------------------------- types

    fn annotation(&mut self) -> PResult<Option<TypeId>> {
        if self.at(P::Colon) {
            self.bump();
            Ok(Some(self.ty()?))
        } else {
            Ok(None)
        }
    }

    fn ty(&mut self) -> PResult<TypeId> {
        let at = self.pos;
        if let Some(known) = self.type_memo.get(&at) {
            return match known {
                Some((id, end, refused)) => {
                    self.pos = *end;
                    self.refused.extend(refused.iter().cloned());
                    Ok(*id)
                }
                None => Err(Fail),
            };
        }
        let refused = self.refused.len();
        let parsed = self.ty_unmemoized();
        let known = parsed.as_ref().ok().map(|&id| (id, self.pos, self.refused[refused.min(self.refused.len())..].to_vec()));
        self.type_memo.insert(at, known);
        parsed
    }

    fn ty_unmemoized(&mut self) -> PResult<TypeId> {
        let start = self.span();
        let base = self.base_type()?;
        if self.at(P::Arrow) {
            self.bump();
            let result = self.nested(|p| p.ty())?;
            return Ok(self.new_type(TypeKind::Func { param: base, result }, self.since(start)));
        }
        Ok(base)
    }

    fn mutable(&mut self) -> bool {
        self.eat_kw(Kw::Mut)
    }

    fn base_type(&mut self) -> PResult<TypeId> {
        let start = self.span();
        match self.kind() {
            Tok::P(P::Question) => {
                self.bump();
                let inner_start = self.span();
                let inner = match self.kind() {
                    Tok::P(P::LBracket) if self.joined_brackets() => self.pointer_like()?,
                    Tok::P(P::Star) => self.pointer_like()?,
                    Tok::TypeIdent => self.named_type()?,
                    Tok::P(P::StarEq) => {
                        // (the * of *= is read, and what it points to is due at the =)
                        self.miss_at(inner_start.start + 1, "a type");
                        return Err(Fail);
                    }
                    _ => return self.fail("\"*\", \"[]\", \"[*]\" or a type's name"),
                };
                let _ = inner_start;
                Ok(self.new_type(TypeKind::Optional(inner), self.since(start)))
            }
            Tok::P(P::LBracket) if self.joined_brackets() => self.pointer_like(),
            Tok::P(P::Star) => self.pointer_like(),
            Tok::P(P::LBracket) => {
                self.bump();
                self.nested(|p| {
                    let len = if p.at(P::Bang) {
                        p.bump();
                        ArrayLen::NullTerminated
                    } else if matches!(p.kind(), Tok::P(P::Star | P::Hash | P::Question)) {
                        return p.fail("an array's length");
                    } else {
                        ArrayLen::Expr(p.expr()?)
                    };
                    p.expect(P::RBracket)?;
                    let mut_at = p.span();
                    let mut_after = p.mutable();
                    let of = p.ty()?;
                    let whole = p.since(start);
                    // [RopeId]mut T is a writable table; any other array is as
                    // writable as the place it is in
                    let table = matches!(len, ArrayLen::Expr(e) if matches!(p.ast.expr(e).kind, ExprKind::TypeName(_)));
                    if mut_after && !table {
                        let array = p.source[start.start as usize..mut_at.start as usize].trim_end();
                        let element = p.source[mut_at.end as usize..whole.end as usize].trim();
                        let message =
                            format!("{} is no type: mut is written after *, [] or [*], as in *mut {array}{element}", whole.text(p.source));
                        p.refuse(start.start, whole, message);
                    }
                    Ok(p.new_type(TypeKind::Array { len, mut_after, of }, whole))
                })
            }
            Tok::P(P::LParen) => {
                self.bump();
                self.nested(|p| {
                    let fields = if p.at(P::RParen) { Vec::new() } else { p.field_list()? };
                    p.expect(P::RParen)?;
                    Ok(p.new_type(TypeKind::Composite(fields), p.since(start)))
                })
            }
            Tok::Ident if is_primitive(self.text()) => {
                let text = self.text().to_string();
                let name = Name { text, span: self.bump() };
                let mut bound = None;
                let ranged = UNSIGNED.contains(&name.text.as_str()) && self.at(P::Hash) && self.tok().joined;
                if ranged && !self.tok_at(1).joined {
                    // The bound is written right after the #
                    let end = self.span().end;
                    self.miss_at(end, "a bound: a decimal number, a name, or an expression in parentheses");
                }
                if ranged && self.tok_at(1).joined {
                    self.cut_number(1, |text| text.bytes().take_while(u8::is_ascii_digit).count());
                    self.bump();
                    bound = Some(match self.kind() {
                        Tok::P(P::LParen) => {
                            self.bump();
                            let e = self.nested(|p| p.expr())?;
                            self.expect(P::RParen)?;
                            Bound::Expr(e)
                        }
                        Tok::Int => {
                            let (radix, digits) = int_digits(self.text());
                            if radix != 10 {
                                return self.fail("a bound: a decimal number, a name, or an expression in parentheses");
                            }
                            let span = self.bump();
                            Bound::Number(self.new_expr(ExprKind::Int { negative: false, radix, digits }, span, &[])?)
                        }
                        Tok::Ident => Bound::Name(self.name()?),
                        _ => return self.fail("a bound: a decimal number, a name, or an expression in parentheses"),
                    });
                }
                Ok(self.new_type(TypeKind::Prim { name, bound }, self.since(start)))
            }
            Tok::TypeIdent => self.named_type(),
            Tok::P(P::Coalesce | P::StarEq) => {
                // (the ? of ?? and the * of *= start a type, which is due after them)
                self.miss_at(start.start + 1, "a type");
                Err(Fail)
            }
            _ => self.fail("a type"),
        }
    }

    /// `[]` or `[*]` written as one piece.
    fn joined_brackets(&self) -> bool {
        (self.kind_at(1) == Tok::P(P::RBracket) && self.tok_at(1).joined)
            || (self.kind_at(1) == Tok::P(P::Star)
                && self.tok_at(1).joined
                && self.kind_at(2) == Tok::P(P::RBracket)
                && self.tok_at(2).joined)
    }

    /// `*T`, `[]T` or `[*]T`, with `mut`.
    fn pointer_like(&mut self) -> PResult<TypeId> {
        let start = self.span();
        let which = if self.at(P::Star) {
            self.bump();
            0
        } else if self.at_next(P::RBracket) {
            self.bump();
            self.bump();
            1
        } else {
            self.bump();
            self.bump();
            self.bump();
            2
        };
        self.nested(|p| {
            let mutable = p.mutable();
            let inner = p.ty()?;
            let kind = match which {
                0 => TypeKind::Pointer { mutable, to: inner },
                1 => TypeKind::Slice { mutable, of: inner },
                _ => TypeKind::ManyPointer { mutable, to: inner },
            };
            Ok(p.new_type(kind, p.since(start)))
        })
    }

    /// `Point`, or `Vec(u32)` with no space before its parenthesis.
    fn named_type(&mut self) -> PResult<TypeId> {
        let start = self.span();
        let name = self.type_name()?;
        if self.at(P::LParen) && self.tok().joined {
            // (what does not read as its arguments is no part of the type)
            let applied = self.attempt(|p| {
                p.bump();
                p.nested(|p| {
                    let mut args = vec![p.type_arg()?];
                    while p.eat(P::Comma) {
                        args.push(p.type_arg()?);
                    }
                    p.expect(P::RParen)?;
                    Ok(args)
                })
            });
            if let Some(args) = applied {
                return Ok(self.new_type(TypeKind::Apply { name, args }, self.since(start)));
            }
        }
        Ok(self.new_type(TypeKind::Named(name), self.since(start)))
    }

    fn type_arg(&mut self) -> PResult<TypeArg> {
        let as_type = self.attempt(|p| {
            let ty = p.ty()?;
            if p.at(P::Comma) || p.at(P::RParen) {
                Ok(ty)
            } else {
                p.fail("\",\" or \")\"")
            }
        });
        match as_type {
            Some(ty) => Ok(TypeArg::Type(ty)),
            None => Ok(TypeArg::Value(self.expr()?)),
        }
    }

    // ---------------------------------------------------------- statements

    fn block(&mut self) -> PResult<BlockId> {
        let start = self.expect(P::LBrace)?;
        self.nested(|p| {
            let (stmts, broken) = p.items(Self::stmt)?;
            let span = p.since(start);
            Ok(p.new_block(stmts, broken, span))
        })
    }

    /// What stands in a block or a test, up to its `}`, and what of it does
    /// not read.
    fn items(&mut self, item: fn(&mut Self) -> PResult<StmtId>) -> PResult<(Vec<StmtId>, Vec<Span>)> {
        if self.lenient {
            return Ok(self.items_that_read(item));
        }
        let mut items = Vec::new();
        while !self.at(P::RBrace) {
            self.miss("\"}\"");
            if self.kind() == Tok::Eof {
                return Err(Fail);
            }
            items.push(item(self)?);
        }
        self.bump();
        Ok((items, Vec::new()))
    }

    fn when(&mut self) -> PResult<Option<ExprId>> {
        if self.at_kw(Kw::When) {
            self.bump();
            Ok(Some(self.expr()?))
        } else {
            Ok(None)
        }
    }

    /// The label of a `break` or a `continue`: a name that ends the
    /// statement on its line.
    fn branch_label(&mut self) -> Option<Name> {
        self.comment_on_line();
        if self.kind() != Tok::Ident || self.tok().newline_before {
            return None;
        }
        let after = self.tok_at(1);
        let ends = after.newline_before || matches!(after.kind, Tok::Eof | Tok::P(P::RBrace) | Tok::Kw(Kw::When));
        let label = self.name().ok();
        self.comment_on_line();
        if ends {
            label
        } else {
            self.pos -= 1;
            None
        }
    }

    /// Between a `break` and its label, and after the label, a comment ends
    /// on its line: one that does not is missed where the line ends.
    fn comment_on_line(&mut self) {
        let Some(before) = self.pos.checked_sub(1).and_then(|index| self.tokens.get(index)) else { return };
        let bytes = self.source.as_bytes();
        let mut at = before.span.end as usize;
        loop {
            while matches!(bytes.get(at), Some(b' ' | b'\t')) {
                at += 1;
            }
            if !bytes[at.min(bytes.len())..].starts_with(b"/*") {
                return;
            }
            let line = bytes[at..].iter().position(|&b| b == b'\n' || b == b'\r').map_or(bytes.len(), |end| at + end);
            match bytes[at + 2..line].windows(2).position(|pair| pair == b"*/") {
                Some(closed) => at += 2 + closed + 2,
                None => {
                    self.miss_at(line as u32, "\"*/\"");
                    return;
                }
            }
        }
    }

    fn stmt(&mut self) -> PResult<StmtId> {
        let start = self.span();
        let kind = match self.kind() {
            Tok::Kw(Kw::Func | Kw::Inline) => {
                let kind = self.func()?;
                let span = self.since(start);
                StmtKind::Item(Box::new(Decl { kind, span }))
            }
            Tok::Kw(Kw::Let) => {
                self.bump();
                let pattern = self.pattern()?;
                let ty = self.annotation()?;
                let value = self.assigned()?;
                StmtKind::Let { pattern, ty, value }
            }
            Tok::Kw(Kw::While) => {
                self.bump();
                let cond = self.cond()?;
                StmtKind::While { cond, body: self.block()? }
            }
            Tok::Kw(Kw::For) => {
                self.bump();
                let first = self.for_name()?;
                // (the index of a loop takes no &)
                let (index, value) = if self.at(P::Comma) && !first.by_ref {
                    self.bump();
                    (Some(first), self.for_name()?)
                } else {
                    (None, first)
                };
                self.expect_kw(Kw::In, "\"in\"")?;
                let iter = self.expr()?;
                StmtKind::For { index, value, iter, body: self.block()? }
            }
            Tok::Kw(Kw::Loop) => {
                self.bump();
                let label = self.label()?;
                StmtKind::Loop { label, body: self.block()? }
            }
            Tok::Kw(Kw::Do) => {
                self.bump();
                let label = self.label()?;
                StmtKind::Do { label, body: self.block()? }
            }
            Tok::Kw(Kw::Return) => {
                self.bump();
                let value = self.attempt(|p| p.expr());
                StmtKind::Return { value, when: self.when()? }
            }
            Tok::Kw(Kw::Break) => {
                self.bump();
                let label = self.branch_label();
                StmtKind::Break { label, when: self.when()? }
            }
            Tok::Kw(Kw::Continue) => {
                self.bump();
                let label = self.branch_label();
                StmtKind::Continue { label, when: self.when()? }
            }
            Tok::Kw(Kw::Defer) => {
                self.bump();
                StmtKind::Defer(self.expr()?)
            }
            _ => self.simple_stmt()?,
        };
        Ok(self.new_stmt(kind, self.since(start)))
    }

    /// An `assert`, an assignment or an expression.
    fn simple_stmt(&mut self) -> PResult<StmtKind> {
        if self.at_word("assert") {
            let asserted = self.attempt(|p| {
                p.bump();
                p.expr()
            });
            if let Some(e) = asserted {
                return Ok(StmtKind::Assert(e));
            }
        }
        if self.at(P::LParen) {
            let assigned = self.attempt(|p| {
                let pattern = p.pattern()?;
                let eq = p.expect_eq()?;
                if matches!(p.kind(), Tok::P(P::Eq | P::EqEq | P::FatArrow)) {
                    // No = comes after this one: as with a | after a |,
                    // what is wrong is said after the first
                    p.miss_at(eq.end, "not \"=\"");
                    return Err(Fail);
                }
                let value = p.expr()?;
                Ok(StmtKind::PatternAssign { pattern, value })
            });
            if let Some(stmt) = assigned {
                return Ok(stmt);
            }
        }
        if self.kind() == Tok::Ident {
            let assigned = self.attempt(|p| {
                let target = p.lvalue()?;
                let op = p.assign_op()?;
                let value = p.expr()?;
                Ok(StmtKind::Assign { target, op, value })
            });
            if let Some(stmt) = assigned {
                return Ok(stmt);
            }
        }
        Ok(StmtKind::Expr(self.expr()?))
    }

    fn assign_op(&mut self) -> PResult<AssignOp> {
        let op = match self.kind() {
            Tok::P(P::Eq) => AssignOp::Set,
            Tok::P(P::PlusEq) => AssignOp::Op(BinOp::Add),
            Tok::P(P::MinusEq) => AssignOp::Op(BinOp::Sub),
            Tok::P(P::StarEq) => AssignOp::Op(BinOp::Mul),
            Tok::P(P::SlashEq) => AssignOp::Op(BinOp::Div),
            Tok::P(P::PercentEq) => AssignOp::Op(BinOp::Rem),
            Tok::P(P::AmpEq) => AssignOp::Op(BinOp::BitAnd),
            Tok::P(P::PipeEq) => AssignOp::Op(BinOp::BitOr),
            Tok::P(P::CaretEq) => AssignOp::Op(BinOp::BitXor),
            Tok::P(P::ShlEq) => AssignOp::Op(BinOp::Shl),
            Tok::P(P::ShrEq) => AssignOp::Op(BinOp::Shr),
            Tok::P(P::RotlEq) => AssignOp::Op(BinOp::Rotl),
            Tok::P(P::RotrEq) => AssignOp::Op(BinOp::Rotr),
            // (the = of == or => reads as an assignment's)
            Tok::P(P::EqEq | P::FatArrow) => {
                self.miss_at(self.span().start + 1, "an expression");
                return Err(Fail);
            }
            _ => return self.fail("\"=\""),
        };
        self.bump();
        Ok(op)
    }

    fn lvalue(&mut self) -> PResult<ExprId> {
        let name = self.name()?;
        let span = name.span;
        let mut e = self.new_expr(ExprKind::Ident(name), span, &[])?;
        while let Some(next) = self.access_suffix(e)? {
            e = next;
        }
        Ok(e)
    }

    fn cond(&mut self) -> PResult<Cond> {
        if self.at_kw(Kw::Let) {
            let at = self.bump().start;
            let pattern = self.let_pattern()?;
            self.expect_eq()?;
            return Ok(Cond::Let { at, pattern, value: self.expr()? });
        }
        Ok(Cond::Expr(self.expr()?))
    }

    fn for_name(&mut self) -> PResult<ForName> {
        let start = self.span();
        let by_ref = self.at(P::Amp);
        if by_ref {
            self.bump();
        } else if matches!(self.kind(), Tok::P(P::AndAnd | P::AmpEq)) {
            // (the & of && is read, and the name is due at what follows it)
            let after = self.span().start + 1;
            self.miss_at(after, "a name");
        }
        let name = self.binding()?;
        Ok(ForName { name, by_ref, span: self.since(start) })
    }

    fn pattern(&mut self) -> PResult<Pattern> {
        let start = self.span();
        let kind = match self.kind() {
            Tok::P(P::LParen) => {
                self.bump();
                self.nested(|p| {
                    let mut elems = vec![p.pattern_elem()?];
                    while p.eat(P::Comma) {
                        elems.push(p.pattern_elem()?);
                    }
                    p.expect(P::RParen)?;
                    Ok(PatternKind::Tuple(elems))
                })?
            }
            Tok::Ident => PatternKind::Name(self.name()?),
            Tok::Discard if self.at_discard() => {
                self.bump();
                PatternKind::Discard
            }
            _ => {
                self.miss("\"(\"");
                self.miss("\"_\"");
                return self.fail("a name");
            }
        };
        Ok(Pattern { kind, span: self.since(start) })
    }

    /// The name of a loop or a do block, if it has one.
    fn label(&mut self) -> PResult<Option<Name>> {
        if self.kind() == Tok::Ident {
            return Ok(Some(self.name()?));
        }
        self.miss("a name");
        Ok(None)
    }

    fn pattern_elem(&mut self) -> PResult<PatternElem> {
        if self.kind() == Tok::Ident && self.at_next(P::Colon) {
            let field = self.name()?;
            self.bump();
            let binding = match self.kind() {
                Tok::Ident => Some(self.name()?),
                Tok::Discard if self.at_discard() => {
                    self.bump();
                    None
                }
                _ => {
                    self.miss("a name");
                    Some(field.clone())
                }
            };
            return Ok(PatternElem::Named { field, binding });
        }
        Ok(PatternElem::Positional(self.pattern()?))
    }

    fn let_pattern(&mut self) -> PResult<LetPattern> {
        let start = self.span();
        let kind = if self.kind() == Tok::TypeIdent {
            let name = self.type_name()?;
            if self.at(P::LParen) {
                self.bump();
                let elems = self.nested(|p| {
                    let mut elems = vec![p.let_pattern_elem()?];
                    while p.eat(P::Comma) {
                        elems.push(p.let_pattern_elem()?);
                    }
                    p.expect(P::RParen)?;
                    Ok(elems)
                })?;
                LetPatternKind::Constructor { name, elems }
            } else {
                LetPatternKind::Variant(name)
            }
        } else {
            LetPatternKind::Binding(self.binding()?)
        };
        Ok(LetPattern { kind, span: self.since(start) })
    }

    fn let_pattern_elem(&mut self) -> PResult<LetPatternElem> {
        if self.kind() == Tok::Ident && self.at_next(P::Colon) {
            let field = self.name()?;
            self.bump();
            let binding = match self.kind() {
                Tok::Ident => Some(self.name()?),
                Tok::Discard if self.at_discard() => {
                    self.bump();
                    None
                }
                _ => {
                    self.miss("a name");
                    Some(field.clone())
                }
            };
            return Ok(LetPatternElem::Named { field, binding });
        }
        Ok(LetPatternElem::Positional(self.binding()?))
    }

    // --------------------------------------------------------- expressions

    fn expr(&mut self) -> PResult<ExprId> {
        let at = self.pos;
        if let Some(known) = self.expr_memo.get(&at) {
            return match known {
                Some((id, end, refused)) => {
                    self.pos = *end;
                    self.refused.extend(refused.iter().cloned());
                    Ok(*id)
                }
                None => Err(Fail),
            };
        }
        let refused = self.refused.len();
        let parsed = self.coalesce();
        let known = parsed.as_ref().ok().map(|&id| (id, self.pos, self.refused[refused.min(self.refused.len())..].to_vec()));
        self.expr_memo.insert(at, known);
        parsed
    }

    fn binary(&mut self, op: BinOp, lhs: ExprId, rhs: ExprId) -> PResult<ExprId> {
        let span = self.ast.expr(lhs).span.to(self.ast.expr(rhs).span);
        self.new_expr(ExprKind::Binary { op, lhs, rhs }, span, &[lhs, rhs])
    }

    /// `a ?? b`: its left side is a postfix expression, and it does not chain.
    fn coalesce(&mut self) -> PResult<ExprId> {
        let start = self.pos;
        let lhs = self.or()?;
        if !self.at(P::Coalesce) {
            self.miss("\"??\"");
            return Ok(lhs);
        }
        // Only what `postfix` alone reads from the same place may stand
        // before ??, and it is what that reads: -1.f() ?? 0 is (-1).f() ?? 0.
        let end = self.pos;
        self.pos = start;
        let postfix = self.attempt(|p| p.signed_postfix()).filter(|_| self.pos == end);
        self.pos = end;
        let Some(lhs) = postfix else { return Ok(lhs) };
        self.bump();
        let rhs = self.or()?;
        self.binary(BinOp::Coalesce, lhs, rhs)
    }

    fn or(&mut self) -> PResult<ExprId> {
        let mut lhs = self.and()?;
        while self.at(P::OrOr) {
            self.bump();
            let rhs = self.and()?;
            lhs = self.binary(BinOp::Or, lhs, rhs)?;
        }
        Ok(lhs)
    }

    fn and(&mut self) -> PResult<ExprId> {
        let mut lhs = self.not()?;
        while self.at(P::AndAnd) {
            self.bump();
            let rhs = self.not()?;
            lhs = self.binary(BinOp::And, lhs, rhs)?;
        }
        Ok(lhs)
    }

    fn not(&mut self) -> PResult<ExprId> {
        if self.at(P::Ne) {
            // (the ! of != is read, and its operand is due at the =)
            let after = self.span().start + 1;
            self.miss_at(after, "an expression");
        }
        if self.at(P::Bang) {
            let start = self.bump();
            let operand = self.nested(|p| p.not())?;
            return self.new_expr(ExprKind::Unary { op: UnOp::Not, operand }, self.since(start), &[operand]);
        }
        self.compare()
    }

    fn compare(&mut self) -> PResult<ExprId> {
        let mut lhs = self.bit_or()?;
        loop {
            let op = match self.kind() {
                Tok::P(P::EqEq) => BinOp::Eq,
                Tok::P(P::Ne) => BinOp::Ne,
                Tok::P(P::Le) => BinOp::Le,
                Tok::P(P::Ge) => BinOp::Ge,
                Tok::P(P::Lt) => BinOp::Lt,
                Tok::P(P::Gt) => BinOp::Gt,
                _ => return Ok(lhs),
            };
            self.bump();
            let rhs = self.bit_or()?;
            lhs = self.binary(op, lhs, rhs)?;
        }
    }

    fn bit_or(&mut self) -> PResult<ExprId> {
        let mut lhs = self.bit_xor()?;
        while self.at(P::Pipe) {
            if matches!(self.kind_at(1), Tok::P(P::Pipe | P::OrOr | P::PipeEq)) {
                // No | comes after a |: the operator is not read, and what
                // is wrong is said after the first
                let end = self.span().end;
                self.miss_at(end, "not \"|\"");
                break;
            }
            self.bump();
            let rhs = self.bit_xor()?;
            lhs = self.binary(BinOp::BitOr, lhs, rhs)?;
        }
        Ok(lhs)
    }

    fn bit_xor(&mut self) -> PResult<ExprId> {
        let mut lhs = self.bit_and()?;
        while self.at(P::Caret) {
            self.bump();
            let rhs = self.bit_and()?;
            lhs = self.binary(BinOp::BitXor, lhs, rhs)?;
        }
        Ok(lhs)
    }

    fn bit_and(&mut self) -> PResult<ExprId> {
        let mut lhs = self.shift()?;
        while self.at(P::Amp) {
            if matches!(self.kind_at(1), Tok::P(P::Amp | P::AndAnd | P::AmpEq)) {
                // (nor an & after an &)
                let end = self.span().end;
                self.miss_at(end, "not \"&\"");
                break;
            }
            self.bump();
            let rhs = self.shift()?;
            lhs = self.binary(BinOp::BitAnd, lhs, rhs)?;
        }
        Ok(lhs)
    }

    fn shift(&mut self) -> PResult<ExprId> {
        let mut lhs = self.add()?;
        loop {
            let op = match self.kind() {
                Tok::P(P::Rotl) => BinOp::Rotl,
                Tok::P(P::Rotr) => BinOp::Rotr,
                Tok::P(P::Shl) => BinOp::Shl,
                Tok::P(P::Shr) => BinOp::Shr,
                _ => return Ok(lhs),
            };
            self.bump();
            let rhs = self.add()?;
            lhs = self.binary(op, lhs, rhs)?;
        }
    }

    fn add(&mut self) -> PResult<ExprId> {
        let mut lhs = self.mul()?;
        loop {
            let op = match self.kind() {
                Tok::P(P::Plus) => BinOp::Add,
                Tok::P(P::Minus) => BinOp::Sub,
                _ => return Ok(lhs),
            };
            self.bump();
            let rhs = self.mul()?;
            lhs = self.binary(op, lhs, rhs)?;
        }
    }

    fn mul(&mut self) -> PResult<ExprId> {
        let mut lhs = self.unary()?;
        loop {
            let op = match self.kind() {
                Tok::P(P::Star) => BinOp::Mul,
                Tok::P(P::Slash) => BinOp::Div,
                Tok::P(P::Percent) => BinOp::Rem,
                _ => {
                    self.after_operand();
                    return Ok(lhs);
                }
            };
            self.bump();
            let rhs = self.unary()?;
            lhs = self.binary(op, lhs, rhs)?;
        }
    }

    /// After an operand, the operator that starts `+=`, `<<=` or `->` reads
    /// as a binary one, and its operand is due at the character after it.
    fn after_operand(&mut self) {
        let span = self.span();
        match self.kind() {
            Tok::P(
                P::PlusEq
                | P::MinusEq
                | P::StarEq
                | P::SlashEq
                | P::PercentEq
                | P::AmpEq
                | P::PipeEq
                | P::CaretEq
                | P::ShlEq
                | P::ShrEq
                | P::RotlEq
                | P::RotrEq,
            ) => self.miss_at(span.end - 1, "an expression"),
            Tok::P(P::Arrow) => self.miss_at(span.start + 1, "an expression"),
            _ => {}
        }
    }

    /// `mut` goes before a literal laid out in memory, or a constructor's
    /// call, with or without its type written: before anything else it is
    /// refused, with the literal it was meant for where that is plain.
    fn check_mut(&mut self, whole: Span, operand: ExprId) {
        self.refused.extend(self.mut_refusal(whole, operand));
        // (another `mut` is no literal, whatever is in it: what is wrong
        // there was noted first)
        let mut inner = operand;
        while let ExprKind::Paren(expr) | ExprKind::Annotation { expr, .. } = self.ast.expr(inner).kind {
            inner = expr;
        }
        if matches!(self.ast.expr(inner).kind, ExprKind::Unary { op: UnOp::Mut, .. }) {
            self.refused.push(self.no_literal(whole, operand));
        }
    }

    /// What is said of a `mut` before what is no literal.
    fn no_literal(&self, whole: Span, operand: ExprId) -> Refusal {
        let text = self.ast.expr(operand).span.text(self.source);
        let message = format!("mut goes before a literal (an array, a string or a tuple), not before {text}");
        Refusal { order: whole.end, ended: true, span: whole, message, def: None, literal: None }
    }

    /// What is said of what the one or more `mut` stand before.
    fn mut_refusal(&self, whole: Span, operand: ExprId) -> Option<Refusal> {
        let literal = |ast: &Ast, e: ExprId| {
            matches!(
                ast.expr(e).kind,
                ExprKind::Int { .. }
                    | ExprKind::Float(_)
                    | ExprKind::Str(_)
                    | ExprKind::Codepoint(_)
                    | ExprKind::Bool(_)
                    | ExprKind::None
                    | ExprKind::Array(_)
                    | ExprKind::Repeat { .. }
                    | ExprKind::Tuple(_)
                    | ExprKind::Paren(_)
                    | ExprKind::Unit
            )
        };
        let unmarked = |ast: &Ast, mut e: ExprId| {
            while let ExprKind::Unary { op: UnOp::Mut, operand } = ast.expr(e).kind {
                e = operand;
            }
            e
        };
        let operand = unmarked(&self.ast, operand);
        let inner = match self.ast.expr(operand).kind {
            ExprKind::Annotation { expr, .. } => unmarked(&self.ast, expr),
            _ => operand,
        };
        let typed = operand != inner;
        if literal(&self.ast, inner) {
            return None;
        }
        let end = self.ast.expr(operand).span.end as usize;
        let source = self.source;
        let on_literal =
            |at: Span| format!("mut goes on the literal itself: write (mut {}){}", at.text(source), &source[at.end as usize..end]);
        let noted = |how: MutBefore, name: &Name, literal: Option<String>| Refusal {
            def: Some(MutName { name: name.text.clone(), at: name.span.start, how }),
            literal,
            ..self.no_literal(whole, operand)
        };
        // A constructor's call, unless what is called is a def's value
        if let ExprKind::Call { callee, .. } = &self.ast.expr(inner).kind {
            let called = self.ast.expr(*callee);
            let refusal = match &called.kind {
                ExprKind::TypeName(_) | ExprKind::Call { .. } => return None,
                ExprKind::Ident(name) => Some(noted(MutBefore::Called, name, (!typed).then(|| on_literal(called.span)))),
                _ => None,
            };
            if refusal.is_some() {
                return refusal;
            }
        }
        // mut "ab".fill() is mut of the call: what the literal is the receiver of
        let mut receiver = operand;
        loop {
            receiver = match &self.ast.expr(receiver).kind {
                ExprKind::Call { callee, .. } => *callee,
                ExprKind::Field { expr, .. }
                | ExprKind::TupleIndex { expr, .. }
                | ExprKind::Pun { expr, .. }
                | ExprKind::Index { expr, .. }
                | ExprKind::Range { expr, .. } => *expr,
                ExprKind::Deref(expr) => *expr,
                _ => break,
            };
        }
        let reached = self.ast.expr(receiver);
        if receiver != operand && literal(&self.ast, receiver) {
            Some(Refusal { message: on_literal(reached.span), ..self.no_literal(whole, operand) })
        } else {
            // (a - before a name negates what the name is, and a mut there is no more than the one)
            let (mut named, mut negated) = (inner, false);
            while let ExprKind::Unary { op: op @ (UnOp::Neg | UnOp::Mut), operand } = self.ast.expr(named).kind {
                (named, negated) = (operand, negated || op == UnOp::Neg);
            }
            Some(match (&self.ast.expr(named).kind, &reached.kind) {
                (ExprKind::Ident(name), _) => noted(MutBefore::Named { negated, typed }, name, None),
                // (a number takes a sign as part of it)
                (ExprKind::Int { .. } | ExprKind::Float(_) | ExprKind::Codepoint(_), _) if negated => return None,
                (_, ExprKind::Ident(name)) if receiver != operand => noted(MutBefore::Reached, name, Some(on_literal(reached.span))),
                _ => self.no_literal(whole, operand),
            })
        }
    }

    fn unary(&mut self) -> PResult<ExprId> {
        let start = self.span();
        let op = match self.kind() {
            Tok::P(P::Minus) => UnOp::Neg,
            Tok::P(P::Tilde) => UnOp::Complement,
            Tok::P(P::Amp) => UnOp::Ref,
            Tok::Kw(Kw::Mut) => UnOp::Mut,
            Tok::P(P::MinusEq | P::AmpEq) => {
                // (the - or & is read, and its operand is due at the =)
                self.miss_at(start.start + 1, "an expression");
                return Err(Fail);
            }
            Tok::P(P::AndAnd) => {
                // `&&x` where an operand starts is two addresses
                self.bump();
                let operand = self.nested(|p| p.unary())?;
                let inner_span = Span::new(start.start + 1, self.prev_end());
                let inner = self.new_expr(ExprKind::Unary { op: UnOp::Ref, operand }, inner_span, &[operand])?;
                return self.new_expr(ExprKind::Unary { op: UnOp::Ref, operand: inner }, self.since(start), &[inner]);
            }
            _ => return self.cast(),
        };
        self.bump();
        let written_number = matches!(self.kind(), Tok::Int | Tok::Float);
        let operand = self.nested(|p| p.unary())?;
        if op == UnOp::Neg {
            // A sign before a written number is part of the number, also
            // before its cast or annotation: -128:i8 is the i8 -128.
            let literal = match &self.ast.expr(operand).kind {
                ExprKind::Cast { expr, .. } | ExprKind::Annotation { expr, .. } if written_number => *expr,
                _ => operand,
            };
            let whole = self.since(start);
            if self.negate(literal, start) {
                self.ast.exprs[operand.index()].span = whole;
                return Ok(operand);
            }
        }
        let whole = self.since(start);
        if op == UnOp::Mut {
            self.check_mut(whole, operand);
        }
        self.new_expr(ExprKind::Unary { op, operand }, whole, &[operand])
    }

    /// Puts the sign that is written at `sign` into a number, if it is one.
    fn negate(&mut self, literal: ExprId, sign: Span) -> bool {
        let lit = &mut self.ast.exprs[literal.index()];
        match &mut lit.kind {
            ExprKind::Int { negative, .. } => *negative = !*negative,
            ExprKind::Float(text) => {
                *text = match text.strip_prefix('-') {
                    Some(rest) => rest.to_string(),
                    None => format!("-{text}"),
                }
            }
            _ => return false,
        }
        lit.span = Span::new(sign.start, lit.span.end);
        true
    }

    fn cast(&mut self) -> PResult<ExprId> {
        let start = self.span();
        let expr = self.postfix()?;
        let how = match self.kind() {
            Tok::Kw(Kw::As) => Some(Conversion::As),
            Tok::Kw(Kw::To) => Some(Conversion::To),
            Tok::Kw(Kw::Asbits) => Some(Conversion::Asbits),
            Tok::Kw(Kw::Within) => Some(Conversion::Within),
            _ => None,
        };
        if let Some(how) = how {
            self.bump();
            let ty = self.ty()?;
            return self.new_expr(ExprKind::Cast { expr, how, ty }, self.since(start), &[expr]);
        }
        if self.at(P::Colon) {
            let annotated = self.attempt(|p| {
                p.bump();
                p.ty()
            });
            if let Some(ty) = annotated {
                return self.new_expr(ExprKind::Annotation { expr, ty }, self.since(start), &[expr]);
            }
        }
        Ok(expr)
    }

    fn postfix(&mut self) -> PResult<ExprId> {
        let start = self.span();
        let of = self.primary()?;
        self.suffixes(start, of)
    }

    /// The same where a number may have its sign, with nothing between them.
    fn signed_postfix(&mut self) -> PResult<ExprId> {
        let sign = self.span();
        if !(self.at(P::Minus) && matches!(self.kind_at(1), Tok::Int | Tok::Float) && self.tok_at(1).joined) {
            return self.postfix();
        }
        self.bump();
        let number = self.primary()?;
        self.negate(number, sign);
        self.suffixes(sign, number)
    }

    /// What comes after the value `e`, which starts at `start`.
    fn suffixes(&mut self, start: Span, mut e: ExprId) -> PResult<ExprId> {
        loop {
            if self.at(P::LParen) {
                // A ( that starts a line starts a statement
                if self.tok().newline_before {
                    return Ok(e);
                }
                // (arguments that do not read are no call: the ( starts
                // what comes next, as the [ of no index does)
                let call = self.attempt(|p| {
                    p.bump();
                    p.nested(|p| {
                        let args = if p.at(P::RParen) { Vec::new() } else { p.arg_list()? };
                        p.expect(P::RParen)?;
                        Ok(args)
                    })
                });
                let Some(args) = call else { return Ok(e) };
                let children: Vec<ExprId> = std::iter::once(e).chain(args.iter().filter_map(|a| a.value)).collect();
                e = self.new_expr(ExprKind::Call { callee: e, args }, self.since(start), &children)?;
            } else if let Some(next) = self.attempt(|p| p.access_suffix(e)).flatten() {
                e = next;
            } else {
                return Ok(e);
            }
        }
    }

    /// `.x`, `.0`, `.*`, `.u32`, `[i]` or `[a..b]` after `e`, if one follows.
    fn access_suffix(&mut self, e: ExprId) -> PResult<Option<ExprId>> {
        let start = self.ast.expr(e).span;
        if self.at(P::Dot) {
            self.bump();
            let kind = match self.kind() {
                Tok::Int => {
                    let text = self.text().to_string();
                    ExprKind::TupleIndex { expr: e, index: Name { text, span: self.bump() } }
                }
                Tok::P(P::Star) => {
                    self.bump();
                    ExprKind::Deref(e)
                }
                Tok::Ident => {
                    let name = self.name()?;
                    if is_primitive(&name.text) {
                        ExprKind::Pun { expr: e, prim: name }
                    } else {
                        ExprKind::Field { expr: e, name }
                    }
                }
                _ => return self.fail("a field's name, a tuple index or \"*\""),
            };
            return Ok(Some(self.new_expr(kind, self.since(start), &[e])?));
        }
        if self.at(P::LBracket) {
            self.bump();
            let kind = self.nested(|p| {
                let from = if p.at(P::DotDot) { None } else { Some(p.expr()?) };
                let kind = if p.at(P::DotDot) {
                    p.bump();
                    let to = if p.at(P::RBracket) { None } else { Some(p.expr()?) };
                    ExprKind::Range { expr: e, from, to }
                } else {
                    match from {
                        Some(index) => ExprKind::Index { expr: e, index },
                        None => return p.fail("an index"),
                    }
                };
                p.expect(P::RBracket)?;
                Ok(kind)
            })?;
            let children: Vec<ExprId> = match &kind {
                ExprKind::Range { from, to, .. } => [Some(e), *from, *to].into_iter().flatten().collect(),
                ExprKind::Index { index, .. } => vec![e, *index],
                _ => vec![e],
            };
            return Ok(Some(self.new_expr(kind, self.since(start), &children)?));
        }
        if self.at(P::DotDot) {
            // (the first dot of .. reads as a member's)
            self.miss_at(self.span().start + 1, "a field's name, a tuple index or \"*\"");
        }
        self.miss("\".\"");
        self.miss("\"[\"");
        Ok(None)
    }

    fn primary(&mut self) -> PResult<ExprId> {
        let start = self.span();
        match self.kind() {
            Tok::Kw(Kw::If) => self.if_expr(),
            Tok::P(P::LBracket) => {
                self.bump();
                self.nested(|p| {
                    // (an array of nothing may have its comma: [,])
                    if p.at(P::RBracket) || p.at(P::Comma) {
                        if p.at(P::Comma) {
                            p.bump();
                        }
                        p.expect(P::RBracket)?;
                        return p.new_expr(ExprKind::Array(Vec::new()), p.since(start), &[]);
                    }
                    let first = p.expr()?;
                    if p.at(P::Semi) {
                        p.bump();
                        let count = p.expr()?;
                        p.expect(P::RBracket)?;
                        return p.new_expr(ExprKind::Repeat { value: first, count }, p.since(start), &[first, count]);
                    }
                    let mut elems = vec![first];
                    while p.eat(P::Comma) {
                        if p.at(P::RBracket) {
                            break;
                        }
                        elems.push(p.expr()?);
                    }
                    p.expect(P::RBracket)?;
                    let span = p.since(start);
                    p.new_expr(ExprKind::Array(elems.clone()), span, &elems)
                })
            }
            Tok::Kw(Kw::Sizeof) => {
                self.bump();
                self.expect(P::LParen)?;
                let ty = self.nested(|p| p.ty())?;
                self.expect(P::RParen)?;
                self.new_expr(ExprKind::Sizeof(ty), self.since(start), &[])
            }
            Tok::P(P::LParen) => {
                self.bump();
                if self.at(P::RParen) {
                    self.bump();
                    return self.new_expr(ExprKind::Unit, self.since(start), &[]);
                }
                let listed = self.attempt(|p| {
                    p.nested(|p| {
                        let args = p.arg_list()?;
                        p.expect(P::RParen)?;
                        let span = p.since(start);
                        // One value in parentheses is that value: there is no tuple of one.
                        if let [Arg { name: None, value: Some(only), .. }] = args.as_slice() {
                            if !matches!(p.ast.expr(*only).kind, ExprKind::Type(_)) {
                                let only = *only;
                                return p.new_expr(ExprKind::Paren(only), span, &[only]);
                            }
                        }
                        let children: Vec<ExprId> = args.iter().filter_map(|a| a.value).collect();
                        p.new_expr(ExprKind::Tuple(args), span, &children)
                    })
                });
                if let Some(listed) = listed {
                    return Ok(listed);
                }
                // What is no list is one value: (x: []u8), a name with a
                // type that is no value, which a list reads as a field
                self.nested(|p| {
                    let only = p.expr()?;
                    p.expect(P::RParen)?;
                    p.new_expr(ExprKind::Paren(only), p.since(start), &[only])
                })
            }
            Tok::TypeIdent => {
                let name = self.type_name()?;
                self.new_expr(ExprKind::TypeName(name), start, &[])
            }
            Tok::Int => {
                let (radix, digits) = int_digits(self.text());
                self.bump();
                self.new_expr(ExprKind::Int { negative: false, radix, digits }, start, &[])
            }
            Tok::Float => {
                let text = self.text().to_string();
                self.bump();
                self.new_expr(ExprKind::Float(text), start, &[])
            }
            Tok::Str | Tok::HexStr => {
                let bytes = string_bytes(self.text());
                self.bump();
                self.new_expr(ExprKind::Str(bytes), start, &[])
            }
            Tok::Codepoint => {
                let value = codepoint_value(self.text());
                self.bump();
                self.new_expr(ExprKind::Codepoint(value), start, &[])
            }
            Tok::Kw(Kw::True) => {
                self.bump();
                self.new_expr(ExprKind::Bool(true), start, &[])
            }
            Tok::Kw(Kw::False) => {
                self.bump();
                self.new_expr(ExprKind::Bool(false), start, &[])
            }
            Tok::Kw(Kw::None) => {
                self.bump();
                self.new_expr(ExprKind::None, start, &[])
            }
            Tok::Ident => {
                let name = self.name()?;
                self.new_expr(ExprKind::Ident(name), start, &[])
            }
            Tok::P(P::Arrow) => {
                // (the - of -> reads as a sign)
                self.miss_at(start.start + 1, "an expression");
                Err(Fail)
            }
            Tok::Kw(Kw::Break) => {
                // (the b of break reads as the start of a b"..." string)
                self.miss_at(start.start + 1, "\"\\\"\"");
                Err(Fail)
            }
            _ => self.fail("an expression"),
        }
    }

    fn arg_list(&mut self) -> PResult<Vec<Arg>> {
        let mut args = vec![self.arg()?];
        while self.eat(P::Comma) {
            args.push(self.arg()?);
        }
        Ok(args)
    }

    fn at_arg_end(&self) -> bool {
        self.at(P::Comma) || self.at(P::RParen)
    }

    fn arg(&mut self) -> PResult<Arg> {
        let start = self.span();
        // name: value, or name: alone
        if self.kind() == Tok::Ident && self.at_next(P::Colon) {
            let name = self.name()?;
            self.bump();
            if self.at_arg_end() {
                return Ok(Arg { name: Some(name), value: None, span: self.since(start) });
            }
            let value = self.attempt(|p| p.expr());
            return Ok(Arg { name: Some(name), value, span: self.since(start) });
        }
        // What can only be a type: ?T, *T, []T, [*]T, [4]T, u8#16
        let type_only = match self.kind() {
            Tok::P(P::Question | P::Star) => true,
            Tok::P(P::LBracket) => {
                self.joined_brackets() || (matches!(self.kind_at(1), Tok::Int | Tok::P(P::Bang)) && self.kind_at(2) == Tok::P(P::RBracket))
            }
            Tok::Ident => UNSIGNED.contains(&self.text()) && self.kind_at(1) == Tok::P(P::Hash) && self.tok_at(1).joined,
            _ => false,
        };
        if type_only {
            let as_type = self.attempt(|p| {
                let ty = p.base_type()?;
                if p.at_arg_end() {
                    Ok(ty)
                } else {
                    p.fail("\",\" or \")\"")
                }
            });
            if let Some(ty) = as_type {
                let span = self.since(start);
                let value = self.new_expr(ExprKind::Type(ty), span, &[])?;
                return Ok(Arg { name: None, value: Some(value), span });
            }
        }
        let positional = self.attempt(|p| {
            let e = p.expr()?;
            if p.at_arg_end() {
                Ok(e)
            } else {
                p.fail("\",\" or \")\"")
            }
        });
        if let Some(value) = positional {
            return Ok(Arg { name: None, value: Some(value), span: self.since(start) });
        }
        let other_type = self.attempt(|p| {
            let ty = p.ty()?;
            if p.at_arg_end() {
                Ok(ty)
            } else {
                p.fail("\",\" or \")\"")
            }
        });
        if let Some(ty) = other_type {
            let span = self.since(start);
            let value = self.new_expr(ExprKind::Type(ty), span, &[])?;
            return Ok(Arg { name: None, value: Some(value), span });
        }
        let value = self.expr()?;
        Ok(Arg { name: None, value: Some(value), span: self.since(start) })
    }

    fn if_expr(&mut self) -> PResult<ExprId> {
        let start = self.bump();
        let mut branches = Vec::new();
        let cond = self.cond()?;
        let block = self.block()?;
        branches.push(IfBranch { at: start.start, cond, block });
        while self.at_kw(Kw::Elif) {
            let at = self.bump().start;
            let cond = self.cond()?;
            let block = self.block()?;
            branches.push(IfBranch { at, cond, block });
        }
        let else_block = if self.at_kw(Kw::Else) {
            self.bump();
            Some(self.block()?)
        } else {
            None
        };
        let children: Vec<ExprId> = branches
            .iter()
            .map(|b| match &b.cond {
                Cond::Expr(e) => *e,
                Cond::Let { value, .. } => *value,
            })
            .collect();
        self.new_expr(ExprKind::If { branches, else_block }, self.since(start), &children)
    }
}

impl P {
    /// The punctuation in quotes, as a message shows it.
    fn text_quoted(self) -> &'static str {
        macro_rules! quoted {
            ($($name:ident $text:literal),* $(,)?) => {
                match self { $(P::$name => concat!("\"", $text, "\""),)* }
            };
        }
        quoted! {
            RotlEq "<<<=", RotrEq ">>>=", Rotl "<<<", Rotr ">>>", ShlEq "<<=", ShrEq ">>=",
            Shl "<<", Shr ">>", Le "<=", Ge ">=", EqEq "==", Ne "!=", Arrow "->", FatArrow "=>",
            DotDot "..", Coalesce "??", OrOr "||", AndAnd "&&",
            PlusEq "+=", MinusEq "-=", StarEq "*=", SlashEq "/=", PercentEq "%=",
            AmpEq "&=", PipeEq "|=", CaretEq "^=",
            LParen "(", RParen ")", LBracket "[", RBracket "]", LBrace "{", RBrace "}",
            Comma ",", Colon ":", Semi ";", Dot ".", Eq "=", Lt "<", Gt ">",
            Plus "+", Minus "-", Star "*", Slash "/", Percent "%",
            Amp "&", Pipe "|", Caret "^", Tilde "~", Bang "!", Question "?", Hash "#", At "@",
        }
    }
}

/// The radix and digits of an integer token.
fn int_digits(text: &str) -> (u32, String) {
    if let Some(hex) = text.strip_prefix("0x") {
        (16, hex.to_string())
    } else if let Some(bin) = text.strip_prefix("0b") {
        (2, bin.to_string())
    } else {
        (10, text.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(source: &str) -> Ast {
        match parse(source) {
            Ok(ast) => ast,
            Err(e) => panic!("{}\n{source}", e.render(source)),
        }
    }

    fn refused(source: &str) -> String {
        match parse(source) {
            Ok(_) => panic!("parsed: {source}"),
            Err(e) => e.render(source),
        }
    }

    #[test]
    fn declarations() {
        let ast = ok(r#"
import "env" "log" func log(msg: []u8)
import "wasi_snapshot_preview1" (
  "fd_write" func fd_write(fd: i32, iovs: [][]u8, nwritten: *mut u32) -> i32
)
export func add(a: i32, b: i32) -> i32 => a + b
export "_start" func main() { }
export memory 8
type Point = (x: f64, y: f64)
type Ciovec = extern (buf: [*]u8, buf_len: u32)
enum Shape { Empty, Circle(r: f64), Rect(w: f64, h: f64) }
def pi = 3.14159:f64
data buf = mut [0:u8; 1024]
data screen @ 0x10000 = mut [0:u8; 4096]
global gen: *mut Rng
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func max(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }
func negate i32 -> i32 => 0
test "parsing" {
  def limit = 10
  test "inner" { assert limit == 10 }
}
"#);
        assert_eq!(ast.decls.len(), 16);
    }

    #[test]
    fn statements_and_expressions() {
        ok(r#"
func f(xs: []mut u8, p: *mut Point, n: u32) -> u32 {
  let (a, b) = (10, 20)
  let (x:, y: py) = p.*
  (a, b) = (b, a)
  xs[0..4] = xs[n..n+4]
  xs[..] = 0
  p.x = 1.0
  p.* = Point(y: 2.0, x: 1.0)
  for i, &q in xs { q.* += 1 }
  loop again {
    continue again when a < b
    break
  }
  do found {
    break found when xs[0] ?? 0 == 3
  }
  while let n = next() { use(n) }
  defer reset(p)
  let s = if let Circle(r) = shape { r } elif n > 3 { 1.0 } else { 0.0 }
  let t = head([]u8, xs) + first(Vec(u32), vs) + pick((name: []u8, at: Point), a, b)
  let u = -128:i8 + (x to f32) asbits u32 >>> 3
  return n when !done && a | b == 3
}
"#);
    }

    #[test]
    fn a_paren_on_the_next_line_starts_a_statement() {
        let ast = ok("func f() {\n  g()\n  (a, b) = v\n}");
        assert_eq!(ast.blocks[0].stmts.len(), 2);
    }

    #[test]
    fn a_sign_is_part_of_a_written_number() {
        let ast = ok("def low = -128:i8");
        let DeclKind::Def { value, .. } = &ast.decls[0].kind else { panic!() };
        let ExprKind::Annotation { expr, .. } = &ast.expr(*value).kind else { panic!("{:?}", ast.expr(*value)) };
        assert!(matches!(&ast.expr(*expr).kind, ExprKind::Int { negative: true, .. }));
    }

    #[test]
    fn errors_say_where() {
        assert!(refused("func f() -> u32 {\n  let x = (1 +\n  return x\n}").starts_with("Line 3, col 3:"));
        assert!(refused("func f() { let mut x = 0 }").contains("there is no 'let mut'"));
        assert!(refused("func f() { let x = 12a }").contains("12a is no number: a number is digits, and a name cannot start with one"));
        let deep = format!("def x = {}1{}", "(".repeat(200), ")".repeat(200));
        assert!(refused(&deep).contains("nested more than 128 deep"));
    }

    #[test]
    fn long_chains_and_deep_failures_end() {
        let chain = format!("def x = 1{}", " + 1".repeat(3000));
        assert!(refused(&chain).contains("nested more than 2000 deep"));
        // Each level could be a tuple, a group or a type: none is read twice
        let open = format!("def x = {}a b", "(".repeat(100));
        refused(&open);
    }
}
