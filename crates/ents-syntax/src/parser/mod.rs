//! The parser: recursive descent for declarations, statements, types and
//! patterns, and precedence climbing for expressions. It builds a lossless
//! rowan tree, every token of the file in it, and recovers from a syntax
//! error by skipping to where a declaration or a statement can start.
//!
//! Its recursion is bounded: brackets and prefixes nest at most 128 deep
//! (reference 2.12), and chains (binary operators, suffixes, `elif`, arms)
//! are loops.

mod hints;
mod exprs;
mod items;
mod patterns;
mod stmts;
mod types;

use rowan::{Checkpoint, GreenNode, GreenNodeBuilder, TextRange, TextSize};

use crate::kind::{SyntaxKind, SyntaxKind::*};
use crate::lexer::{lex, Token};

/// How deep brackets and prefixes may nest (reference 2.12)
pub const MAX_NESTING: u32 = 128;

/// A syntax error: where, and what is wrong
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SyntaxError {
    pub range: TextRange,
    pub message: String,
}

/// The rule a text is parsed from: a whole file, or one construct (the
/// spec's `ents Expr` blocks)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    Module,
    Expr,
    Type,
    Statement,
    FuncDecl,
    EnumDecl,
    TypeDecl,
}

impl Rule {
    pub fn from_name(name: &str) -> Option<Rule> {
        Some(match name {
            "Module" => Rule::Module,
            "Expr" => Rule::Expr,
            "Type" => Rule::Type,
            "Statement" => Rule::Statement,
            "FuncDecl" => Rule::FuncDecl,
            "EnumDecl" => Rule::EnumDecl,
            "TypeDecl" => Rule::TypeDecl,
            _ => return None,
        })
    }
}

/// What parsing gives: the tree, and the syntax errors in the order found
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Parse {
    pub green: GreenNode,
    pub errors: Vec<SyntaxError>,
}

impl Parse {
    pub fn syntax(&self) -> crate::SyntaxNode {
        crate::SyntaxNode::new_root(self.green.clone())
    }
}

/// rowan frees a tree by recursion, one frame per level: a chain of a
/// hundred thousand operators would overflow the stack. A large tree is
/// freed parent first instead, each node held until its parent is gone, so
/// no free reaches further than one level.
impl Drop for Parse {
    fn drop(&mut self) {
        if u32::from(self.green.text_len()) < 16 * 1024 {
            return;
        }
        let root = std::mem::replace(&mut self.green, GreenNode::new(SOURCE_FILE.into(), []));
        let mut held: Vec<GreenNode> = Vec::new();
        let mut stack = vec![root.clone()];
        while let Some(n) = stack.pop() {
            for child in n.children() {
                if let rowan::NodeOrToken::Node(c) = child {
                    stack.push(c.to_owned());
                }
            }
            held.push(n);
        }
        drop(root);
        // Parents come before their children in `held`, and a Vec drops its
        // elements first to last
        drop(held);
    }
}

pub fn parse(text: &str, rule: Rule) -> Parse {
    let lexed = lex(text);
    let mut p = Parser::new(text, lexed.tokens);
    for e in lexed.errors {
        p.errors.push(SyntaxError { range: TextRange::empty(TextSize::from(e.offset)), message: e.message });
    }
    p.builder.start_node(SOURCE_FILE.into());
    match rule {
        Rule::Module => items::module(&mut p),
        Rule::Expr => p.expr(),
        Rule::Type => p.ty(),
        Rule::Statement => stmts::statement(&mut p),
        Rule::FuncDecl => items::func_decl(&mut p),
        Rule::EnumDecl => items::enum_decl(&mut p),
        Rule::TypeDecl => items::type_decl(&mut p),
    }
    p.finish_rest();
    p.builder.finish_node();
    // Errors in the order of their places, the lexer's among the parser's
    p.errors.sort_by_key(|e| e.range.start());
    if let Some(first) = p.errors.first_mut() {
        if let Some((at, message)) = hints::first_error(text, &p.tokens, first.range.start().into()) {
            *first = SyntaxError { range: TextRange::empty(TextSize::from(at)), message };
            p.errors.sort_by_key(|e| e.range.start());
        }
    }
    Parse { green: p.builder.finish(), errors: p.errors }
}

pub(crate) struct Parser<'t> {
    text: &'t str,
    tokens: Vec<Token>,
    /// The byte offset each token starts at, and the end of the text last
    starts: Vec<u32>,
    /// The next token to put in the tree, trivia included
    pos: usize,
    builder: GreenNodeBuilder<'static>,
    errors: Vec<SyntaxError>,
    /// Brackets and prefixes open around the current token
    nesting: u32,
    /// Constructs entered, any kind: a net under the nesting limit for chains
    /// that nest without brackets (`else => if ... else => if ...`)
    depth: u32,
    /// Nesting passed its limit: the rest of the input is not parsed
    stopped: bool,
}

/// Constructs nested deeper than this (whatever nests them) stop the parse
const MAX_DEPTH: u32 = 1024;

impl<'t> Parser<'t> {
    fn new(text: &'t str, tokens: Vec<Token>) -> Self {
        let mut starts = Vec::with_capacity(tokens.len() + 1);
        let mut at = 0u32;
        for t in &tokens {
            starts.push(at);
            at += t.len;
        }
        starts.push(at);
        Parser { text, tokens, starts, pos: 0, builder: GreenNodeBuilder::new(), errors: Vec::new(), nesting: 0, depth: 0, stopped: false }
    }

    /// The index of the n-th token from `pos` that is not trivia
    fn nth_index(&self, n: usize) -> usize {
        let mut seen = 0;
        let mut i = self.pos;
        while i < self.tokens.len() {
            if !self.tokens[i].kind.is_trivia() {
                if seen == n {
                    return i;
                }
                seen += 1;
            }
            i += 1;
        }
        self.tokens.len()
    }

    pub(crate) fn nth(&self, n: usize) -> SyntaxKind {
        if self.stopped {
            return EOF;
        }
        self.tokens.get(self.nth_index(n)).map_or(EOF, |t| t.kind)
    }

    pub(crate) fn current(&self) -> SyntaxKind {
        self.nth(0)
    }

    pub(crate) fn at(&self, kind: SyntaxKind) -> bool {
        self.current() == kind
    }

    pub(crate) fn nth_at(&self, n: usize, kind: SyntaxKind) -> bool {
        self.nth(n) == kind
    }

    pub(crate) fn nth_text(&self, n: usize) -> &'t str {
        if self.stopped {
            return "";
        }
        let i = self.nth_index(n);
        match self.tokens.get(i) {
            Some(t) => &self.text[self.starts[i] as usize..(self.starts[i] + t.len) as usize],
            None => "",
        }
    }

    pub(crate) fn current_text(&self) -> &'t str {
        self.nth_text(0)
    }

    /// Whether the current token is the name `word` (a contextual keyword:
    /// `test`, `assert`, `host`)
    pub(crate) fn at_word(&self, word: &str) -> bool {
        self.at(IDENT) && self.current_text() == word
    }

    /// Whether the n-th token follows the one before it with nothing between
    pub(crate) fn nth_adjacent(&self, n: usize) -> bool {
        if n == 0 || self.stopped {
            return false;
        }
        let i = self.nth_index(n);
        let before = self.nth_index(n - 1);
        i == before + 1 && i < self.tokens.len()
    }

    /// Whether the current token follows the last one taken with nothing
    /// between them
    pub(crate) fn follows_directly(&self) -> bool {
        self.tokens.get(self.pos).is_some_and(|t| !t.kind.is_trivia())
    }

    /// The byte offset where the current token starts
    pub(crate) fn offset(&self) -> u32 {
        self.starts[self.nth_index(0).min(self.tokens.len())]
    }

    /// Records a syntax error at a byte offset
    pub(crate) fn error_at(&mut self, offset: u32, message: impl Into<String>) {
        if self.stopped {
            return;
        }
        self.errors.push(SyntaxError { range: TextRange::empty(TextSize::from(offset)), message: message.into() });
    }

    /// The source text from the current token on
    pub(crate) fn rest_text(&self) -> &'t str {
        &self.text[self.offset() as usize..]
    }

    fn current_range(&self) -> TextRange {
        let i = self.nth_index(0);
        let start = self.starts[i.min(self.tokens.len())];
        let len = self.tokens.get(i).map_or(0, |t| t.len);
        TextRange::at(TextSize::from(start), TextSize::from(len))
    }

    /// Puts the trivia before the current token in the tree
    fn flush_trivia(&mut self) {
        while let Some(t) = self.tokens.get(self.pos) {
            if !t.kind.is_trivia() {
                break;
            }
            self.emit_token(self.pos);
            self.pos += 1;
        }
    }

    fn emit_token(&mut self, i: usize) {
        let t = self.tokens[i];
        let text = &self.text[self.starts[i] as usize..(self.starts[i] + t.len) as usize];
        self.builder.token(t.kind.into(), text);
    }

    /// Puts the current token in the tree, with the trivia before it
    pub(crate) fn bump(&mut self) {
        if self.stopped {
            return;
        }
        self.flush_trivia();
        if self.pos < self.tokens.len() {
            self.emit_token(self.pos);
            self.pos += 1;
        }
    }

    /// Puts the current token in the tree as a token of another kind
    /// (`test` as a keyword is the name `test`, kept as it is)
    pub(crate) fn bump_any(&mut self) {
        self.bump()
    }

    pub(crate) fn eat(&mut self, kind: SyntaxKind) -> bool {
        if self.at(kind) {
            self.bump();
            true
        } else {
            false
        }
    }

    /// Takes a token of this kind, or says it is missing
    pub(crate) fn expect(&mut self, kind: SyntaxKind, what_for: &str) -> bool {
        if self.eat(kind) {
            return true;
        }
        let found = self.found();
        let suffix = if what_for.is_empty() { String::new() } else { format!(" {what_for}") };
        // A token expected is quoted as the reference quotes it: `"=>"`
        let d = kind.describe();
        let d = match d.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')) {
            Some(inner) => format!("\"{inner}\""),
            None => d.to_string(),
        };
        self.error(format!("expected {d}{suffix}, found {found}"));
        false
    }

    /// How the current token is named in a message
    pub(crate) fn found(&self) -> String {
        match self.current() {
            EOF => "the end of the file".to_string(),
            IDENT | TYPE_IDENT => format!("'{}'", self.current_text()),
            INT_NUMBER | FLOAT_NUMBER => format!("the number {}", self.current_text()),
            k => k.describe().to_string(),
        }
    }

    pub(crate) fn start(&mut self, kind: SyntaxKind) {
        self.flush_trivia();
        self.builder.start_node(kind.into());
    }

    pub(crate) fn checkpoint(&mut self) -> Checkpoint {
        self.flush_trivia();
        self.builder.checkpoint()
    }

    pub(crate) fn start_at(&mut self, cp: Checkpoint, kind: SyntaxKind) {
        self.builder.start_node_at(cp, kind.into());
    }

    pub(crate) fn finish(&mut self) {
        self.builder.finish_node();
    }

    /// Records a syntax error at the current token
    pub(crate) fn error(&mut self, message: impl Into<String>) {
        if self.stopped {
            return;
        }
        let range = self.current_range();
        self.errors.push(SyntaxError { range, message: message.into() });
    }

    /// Records an error and skips the current token
    pub(crate) fn error_and_bump(&mut self, message: impl Into<String>) {
        self.error(message);
        if !self.at(EOF) {
            self.start(ERROR);
            self.bump();
            self.finish();
        }
    }

    /// Opens a bracket or a prefix: false (and the rest of the input is not
    /// parsed) where that nests deeper than the limit
    pub(crate) fn enter(&mut self) -> bool {
        if self.stopped {
            return false;
        }
        self.nesting += 1;
        if self.nesting > MAX_NESTING {
            self.error(format!("nested more than {MAX_NESTING} deep"));
            self.stopped = true;
            return false;
        }
        true
    }

    pub(crate) fn leave(&mut self) {
        self.nesting = self.nesting.saturating_sub(1);
    }

    /// Enters any construct that can nest: false where nesting goes past the
    /// net of MAX_DEPTH
    pub(crate) fn descend(&mut self) -> bool {
        if self.stopped {
            return false;
        }
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            self.error(format!("nested more than {MAX_DEPTH} deep"));
            self.stopped = true;
            return false;
        }
        true
    }

    pub(crate) fn ascend(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    /// The tokens nothing took: after a construct parsed by itself, or all
    /// that follows where nesting went too deep
    fn finish_rest(&mut self) {
        let stopped = self.stopped;
        self.stopped = false;
        self.flush_trivia();
        if self.pos < self.tokens.len() {
            if !stopped {
                self.error(format!("expected the end of the input, found {}", self.found()));
            }
            self.builder.start_node(ERROR.into());
            while self.pos < self.tokens.len() {
                self.emit_token(self.pos);
                self.pos += 1;
            }
            self.builder.finish_node();
        }
    }
}

/// Whether the text after a `[` is a list of array framings followed by `]`
/// (`2x3]`, `!]`, `_]`, `5x!]`): the lexical rule `arrayFramings`. Its length
/// in bytes, the `]` not included; or where it stops matching.
pub(crate) fn array_framings(text: &str) -> Result<usize, usize> {
    let bytes = text.as_bytes();
    let mut i = 0;
    loop {
        match bytes.get(i) {
            Some(b'_' | b'!' | b'?') => i += 1,
            Some(b'0'..=b'9') => {
                if bytes[i] == b'0' && matches!(bytes.get(i + 1), Some(b'x' | b'o' | b'b' | b'd')) {
                    return Err(i);
                }
                while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
            }
            _ => return Err(i),
        }
        match bytes.get(i) {
            Some(b'x') => i += 1,
            Some(b']') => return Ok(i),
            _ => return Err(i),
        }
    }
}
