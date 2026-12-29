//! Tokens to a syntax tree, by recursive descent. The rules are those of
//! docs/grammar.md, under its names, with their alternatives tried in its
//! order. Where the grammar needs to look ahead without a bound (is this
//! argument a type or an expression?) the parser tries one, and goes back
//! and tries the other; what an expression or a type is at a place is
//! remembered, so going back never parses anything twice.
//!
//! A syntax error stops the file: the first one is reported, at the furthest
//! place any attempt reached, with what could have stood there.

use std::collections::HashMap;

use super::ast::*;
use super::lexer::{codepoint_value, lex, string_bytes, Kw, Tok, Token, P};
use crate::span::{LineIndex, Span};

/// Brackets and prefixes nest at most this deep (reference 2.12).
pub const MAX_NESTING: u32 = 128;
/// No expression or type is a deeper tree than this, so that a walk over one
/// may recurse. Brackets and prefixes are bounded by `MAX_NESTING`; this
/// bounds a chain of operators, `a + b + c + ...`, which no real program
/// writes two thousand long.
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
    let mut p = Parser::new(source);
    let parsed = match rule {
        Rule::Module => p.module(),
        Rule::Expr => p.expr().map(|_| ()),
        Rule::Type => p.ty().map(|_| ()),
        Rule::Statement => p.stmt().map(|_| ()),
        Rule::Decl => p.decl().map(|d| p.ast.decls.push(d)),
    };
    let done = parsed.and_then(|()| if p.kind() == Tok::Eof { Ok(()) } else { p.fail("end of input") });
    match done {
        Ok(()) if p.fatal.is_none() => Ok(p.ast),
        _ => Err(p.error()),
    }
}

struct Fail;
type PResult<T> = Result<T, Fail>;

struct Parser<'a> {
    source: &'a str,
    tokens: Vec<Token>,
    pos: usize,
    ast: Ast,
    nesting: u32,
    /// The depth of each expression's tree, by id.
    heights: Vec<u32>,
    /// The furthest token an attempt failed at, and what could stand there.
    furthest: usize,
    expected: Vec<&'static str>,
    /// A sentence for the furthest failure, in place of the list.
    said: Option<(usize, String)>,
    /// An error that no other reading of the source avoids.
    fatal: Option<SyntaxError>,
    expr_memo: HashMap<usize, Option<(ExprId, usize)>>,
    type_memo: HashMap<usize, Option<(TypeId, usize)>>,
}

const PRIMITIVES: &[&str] = &["i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "u128", "u256", "u512", "f32", "f64", "bool"];
const UNSIGNED: &[&str] = &["u8", "u16", "u32", "u64", "u128", "u256", "u512"];
const CLASSES: &[&str] = &["int", "float", "eq", "ord"];

pub fn is_primitive(name: &str) -> bool {
    PRIMITIVES.contains(&name)
}

impl<'a> Parser<'a> {
    fn new(source: &'a str) -> Parser<'a> {
        Parser {
            source,
            tokens: lex(source),
            pos: 0,
            ast: Ast::default(),
            nesting: 0,
            heights: Vec::new(),
            furthest: 0,
            expected: Vec::new(),
            said: None,
            fatal: None,
            expr_memo: HashMap::new(),
            type_memo: HashMap::new(),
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
    fn expect_kw(&mut self, kw: Kw, shown: &'static str) -> PResult<Span> {
        if self.at_kw(kw) {
            Ok(self.bump())
        } else {
            self.fail(shown)
        }
    }

    /// Notes what could have stood at this token, without failing.
    fn miss(&mut self, what: &'static str) {
        if self.pos > self.furthest {
            self.furthest = self.pos;
            self.expected.clear();
        }
        if self.pos == self.furthest && !self.expected.contains(&what) {
            self.expected.push(what);
        }
    }
    fn fail<T>(&mut self, what: &'static str) -> PResult<T> {
        self.miss(what);
        Err(Fail)
    }
    /// Fails with a sentence that says what to write instead.
    fn fail_saying<T>(&mut self, message: String) -> PResult<T> {
        if self.pos >= self.furthest {
            if self.pos > self.furthest {
                self.furthest = self.pos;
                self.expected.clear();
            }
            self.said = Some((self.pos, message));
        }
        Err(Fail)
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
        let token = &self.tokens[self.furthest];
        if let Some(message) = &token.error {
            return SyntaxError { span: token.span, message: message.clone() };
        }
        if let Some((at, message)) = &self.said {
            if *at == self.furthest {
                return SyntaxError { span: token.span, message: message.clone() };
            }
        }
        let list = match self.expected.as_slice() {
            [] => "something else".to_string(),
            [one] => one.to_string(),
            [a, b] => format!("{a} or {b}"),
            [rest @ .., last] => format!("{}, or {last}", rest.join(", ")),
        };
        SyntaxError { span: token.span, message: format!("Expected {list}") }
    }

    fn enter(&mut self) -> PResult<()> {
        self.nesting += 1;
        if self.nesting > MAX_NESTING {
            let span = self.span();
            return self.fatal(span, format!("nested more than {MAX_NESTING} deep"));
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
        let (pos, nesting) = (self.pos, self.nesting);
        match part(self) {
            Ok(value) => Some(value),
            Err(Fail) => {
                self.pos = pos;
                self.nesting = nesting;
                None
            }
        }
    }

    // -------------------------------------------------------------- arenas

    fn new_expr(&mut self, kind: ExprKind, span: Span, children: &[ExprId]) -> PResult<ExprId> {
        let height = 1 + children.iter().map(|c| self.heights[c.index()]).max().unwrap_or(0);
        if height > MAX_DEPTH {
            return self.fatal(span, format!("an expression nested more than {MAX_DEPTH} deep"));
        }
        let id = ExprId(self.ast.exprs.len() as u32);
        self.ast.exprs.push(Expr { kind, span });
        self.heights.push(height);
        Ok(id)
    }
    fn new_type(&mut self, kind: TypeKind, span: Span) -> TypeId {
        let id = TypeId(self.ast.types.len() as u32);
        self.ast.types.push(TypeExpr { kind, span });
        id
    }
    fn new_stmt(&mut self, kind: StmtKind, span: Span) -> StmtId {
        let id = StmtId(self.ast.stmts.len() as u32);
        self.ast.stmts.push(Stmt { kind, span });
        id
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
    /// A name, or None for `_`.
    fn binding(&mut self) -> PResult<Option<Name>> {
        if self.kind() == Tok::Discard {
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
            Tok::Ident if self.text() == "test" && matches!(self.kind_at(1), Tok::Str | Tok::HexStr) => DeclKind::Test(self.test()?),
            _ => return self.fail("a declaration"),
        };
        Ok(Decl { kind, span: self.since(start) })
    }

    fn import(&mut self) -> PResult<ImportDecl> {
        self.bump();
        let module = self.string()?;
        let mut items = Vec::new();
        let group = self.at(P::LParen);
        if group {
            self.bump();
            loop {
                items.push(self.import_item()?);
                if self.at(P::RParen) {
                    self.bump();
                    break;
                }
            }
        } else {
            items.push(self.import_item()?);
        }
        Ok(ImportDecl { module, items, group })
    }

    fn import_item(&mut self) -> PResult<ImportItem> {
        let start = self.span();
        let name = self.string()?;
        let kind = match self.kind() {
            Tok::Kw(Kw::Func) => {
                self.bump();
                if self.kind() == Tok::TypeIdent {
                    let name = self.type_name()?;
                    let params = self.param_list()?;
                    self.expect(P::Arrow)?;
                    self.expect_kw(Kw::Type, "\"type\"")?;
                    ImportKind::TypeFunc { name, params }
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
        Ok(ImportItem { name, kind, span: self.since(start) })
    }

    fn export(&mut self) -> PResult<DeclKind> {
        self.bump();
        if self.at_kw(Kw::Type) {
            let start = self.span();
            let decl = self.type_decl()?;
            return Ok(DeclKind::Export { name: None, item: Box::new(Decl { kind: DeclKind::Type(decl), span: self.since(start) }) });
        }
        let name = if matches!(self.kind(), Tok::Str | Tok::HexStr) { Some(self.string()?) } else { None };
        let start = self.span();
        let kind = match self.kind() {
            Tok::Kw(Kw::Func | Kw::Inline) => self.func()?,
            Tok::Kw(Kw::Global) => self.global()?,
            Tok::Kw(Kw::Def) => self.def()?,
            Tok::Kw(Kw::Memory) => self.memory()?,
            _ => return self.fail("\"func\", \"global\", \"def\" or \"memory\""),
        };
        Ok(DeclKind::Export { name, item: Box::new(Decl { kind, span: self.since(start) }) })
    }

    fn func(&mut self) -> PResult<DeclKind> {
        let inline = self.eat_kw(Kw::Inline);
        self.expect_kw(Kw::Func, "\"func\"")?;
        if self.kind() == Tok::TypeIdent {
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
            // A function named with a capital: the checker says what is wrong.
            let result = if self.at(P::Arrow) {
                self.bump();
                Some(self.ty()?)
            } else {
                None
            };
            let body = self.body()?;
            return Ok(DeclKind::Func(FuncDecl { inline, name: Some(name), sig: FuncSig { params, plain: false, result }, body }));
        }
        let name = if self.kind() == Tok::Ident { Some(self.name()?) } else { None };
        let sig = self.signature()?;
        let body = self.body()?;
        Ok(DeclKind::Func(FuncDecl { inline, name, sig, body }))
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
        let result = self.result()?;
        Ok(FuncSig {
            params: vec![Param { comptime: false, kind: ParamKind::Value { name: None, ty }, span: self.since(start) }],
            plain: true,
            result,
        })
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
        let kind = if type_param {
            let text = self.text().to_string();
            let name = Name { text, span: self.bump() };
            self.bump();
            let mut classes = Vec::new();
            if !self.eat_kw(Kw::Type) {
                loop {
                    classes.push(self.name()?);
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
        self.expect(P::Eq)?;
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
        self.expect(P::Eq)?;
        let value = self.expr()?;
        Ok(DeclKind::Data(DataDecl { name, ty, place, value }))
    }

    fn def(&mut self) -> PResult<DeclKind> {
        self.bump();
        let name = self.name()?;
        self.expect(P::Eq)?;
        Ok(DeclKind::Def { name, value: self.expr()? })
    }

    fn global(&mut self) -> PResult<DeclKind> {
        self.bump();
        let pattern = self.pattern()?;
        let ty = self.annotation()?;
        let value = if self.at(P::Eq) {
            self.bump();
            Some(self.expr()?)
        } else {
            None
        };
        Ok(DeclKind::Global { pattern, ty, value })
    }

    fn memory(&mut self) -> PResult<DeclKind> {
        self.bump();
        let negative = self.at(P::Minus) && self.kind_at(1) == Tok::Int;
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
        let items = self.nested(|p| {
            let mut items = Vec::new();
            while !p.at(P::RBrace) {
                if p.kind() == Tok::Eof {
                    return p.fail("\"}\"");
                }
                items.push(p.test_item()?);
            }
            p.bump();
            Ok(items)
        })?;
        Ok(TestDecl { name, items })
    }

    fn test_item(&mut self) -> PResult<StmtId> {
        let start = self.span();
        let kind = match self.kind() {
            Tok::Ident if self.text() == "test" && matches!(self.kind_at(1), Tok::Str | Tok::HexStr) => DeclKind::Test(self.test()?),
            Tok::Kw(Kw::Import) => DeclKind::Import(self.import()?),
            Tok::Kw(Kw::Data) => self.data()?,
            Tok::Kw(Kw::Def) => self.def()?,
            Tok::Kw(Kw::Export) => return self.fail_saying("an export is declared at module level, not inside a test".into()),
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
            return match *known {
                Some((id, end)) => {
                    self.pos = end;
                    Ok(id)
                }
                None => Err(Fail),
            };
        }
        let parsed = self.ty_unmemoized();
        self.type_memo.insert(at, parsed.as_ref().ok().map(|&id| (id, self.pos)));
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
                    let mut_after = p.mutable();
                    let of = p.ty()?;
                    Ok(p.new_type(TypeKind::Array { len, mut_after, of }, p.since(start)))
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
                if UNSIGNED.contains(&name.text.as_str()) && self.at(P::Hash) && self.tok().joined && self.tok_at(1).joined {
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
            self.bump();
            return self.nested(|p| {
                let mut args = vec![p.type_arg()?];
                while p.eat(P::Comma) {
                    args.push(p.type_arg()?);
                }
                p.expect(P::RParen)?;
                Ok(p.new_type(TypeKind::Apply { name, args }, p.since(start)))
            });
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
            let mut stmts = Vec::new();
            while !p.at(P::RBrace) {
                if p.kind() == Tok::Eof {
                    return p.fail("\"}\"");
                }
                stmts.push(p.stmt()?);
            }
            p.bump();
            let id = BlockId(p.ast.blocks.len() as u32);
            p.ast.blocks.push(Block { stmts, span: p.since(start) });
            Ok(id)
        })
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
        if self.kind() != Tok::Ident || self.tok().newline_before {
            return None;
        }
        let after = self.tok_at(1);
        let ends = after.newline_before || matches!(after.kind, Tok::Eof | Tok::P(P::RBrace) | Tok::Kw(Kw::When));
        if ends {
            self.name().ok()
        } else {
            None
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
                if self.at_kw(Kw::Mut) {
                    return self.fail_saying("there is no 'let mut': every let can be assigned; remove 'mut'".into());
                }
                let pattern = self.pattern()?;
                if self.at(P::Comma) {
                    return self.fail_saying("a let takes several names in parentheses: let (a, b) = v".into());
                }
                let ty = self.annotation()?;
                let value = if self.at(P::Eq) {
                    self.bump();
                    Some(self.expr()?)
                } else {
                    self.miss("\"=\"");
                    None
                };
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
                let (index, value) = if self.at(P::Comma) {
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
                let label = if self.kind() == Tok::Ident { Some(self.name()?) } else { None };
                StmtKind::Loop { label, body: self.block()? }
            }
            Tok::Kw(Kw::Do) => {
                self.bump();
                let label = if self.kind() == Tok::Ident { Some(self.name()?) } else { None };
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
            Tok::Kw(Kw::Set) => return self.fail_saying("there is no 'set': assign through the pattern, (a, b) = v".into()),
            Tok::Kw(Kw::Match) => {
                return self.fail_saying("there is no 'match': write an if chain, if let A(x) = v { ... } elif let B = v { ... }".into())
            }
            Tok::Kw(Kw::Export) => return self.fail_saying("an export is declared at module level, not inside a function".into()),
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
                p.expect(P::Eq)?;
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
            _ => return self.fail("an assignment operator"),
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
            self.bump();
            let pattern = self.let_pattern()?;
            self.expect(P::Eq)?;
            return Ok(Cond::Let { pattern, value: self.expr()? });
        }
        Ok(Cond::Expr(self.expr()?))
    }

    fn for_name(&mut self) -> PResult<ForName> {
        let start = self.span();
        if self.at_kw(Kw::Mut) {
            return self.fail_saying(
                "a loop variable is read-only and takes no 'mut': remove it, and copy the variable into a let to change it".into(),
            );
        }
        let by_ref = self.at(P::Amp);
        if by_ref {
            self.bump();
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
            Tok::Discard => {
                self.bump();
                PatternKind::Discard
            }
            Tok::Kw(Kw::Mut) => {
                return self.fail_saying("there is no 'mut' before a name: every variable can be assigned; remove 'mut'".into())
            }
            _ => return self.fail("a name, \"_\" or \"(\""),
        };
        Ok(Pattern { kind, span: self.since(start) })
    }

    fn pattern_elem(&mut self) -> PResult<PatternElem> {
        if self.kind() == Tok::Ident && self.at_next(P::Colon) {
            let field = self.name()?;
            self.bump();
            let binding = match self.kind() {
                Tok::Ident => Some(self.name()?),
                Tok::Discard => {
                    self.bump();
                    None
                }
                _ => Some(field.clone()),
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
                Tok::Discard => {
                    self.bump();
                    None
                }
                _ => Some(field.clone()),
            };
            return Ok(LetPatternElem::Named { field, binding });
        }
        Ok(LetPatternElem::Positional(self.binding()?))
    }

    // --------------------------------------------------------- expressions

    fn expr(&mut self) -> PResult<ExprId> {
        let at = self.pos;
        if let Some(known) = self.expr_memo.get(&at) {
            return match *known {
                Some((id, end)) => {
                    self.pos = end;
                    Ok(id)
                }
                None => Err(Fail),
            };
        }
        let parsed = self.coalesce();
        self.expr_memo.insert(at, parsed.as_ref().ok().map(|&id| (id, self.pos)));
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
        // Only what `postfix` alone reads from the same place may stand before ??.
        let end = self.pos;
        self.pos = start;
        let is_postfix = self.attempt(|p| p.postfix()).is_some() && self.pos == end;
        self.pos = end;
        if !is_postfix {
            return Ok(lhs);
        }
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
                _ => return Ok(lhs),
            };
            self.bump();
            let rhs = self.unary()?;
            lhs = self.binary(op, lhs, rhs)?;
        }
    }

    fn unary(&mut self) -> PResult<ExprId> {
        let start = self.span();
        let op = match self.kind() {
            Tok::P(P::Minus) => UnOp::Neg,
            Tok::P(P::Tilde) => UnOp::Complement,
            Tok::P(P::Amp) => UnOp::Ref,
            Tok::Kw(Kw::Mut) => UnOp::Mut,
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
            let lit = &mut self.ast.exprs[literal.index()];
            let negated = match &mut lit.kind {
                ExprKind::Int { negative, .. } => {
                    *negative = !*negative;
                    true
                }
                ExprKind::Float(text) => {
                    *text = match text.strip_prefix('-') {
                        Some(rest) => rest.to_string(),
                        None => format!("-{text}"),
                    };
                    true
                }
                _ => false,
            };
            if negated {
                lit.span = Span::new(start.start, lit.span.end);
                self.ast.exprs[operand.index()].span = whole;
                return Ok(operand);
            }
        }
        self.new_expr(ExprKind::Unary { op, operand }, self.since(start), &[operand])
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
        let mut e = self.primary()?;
        loop {
            if self.at(P::LParen) {
                // A ( that starts a line starts a statement
                if self.tok().newline_before {
                    return Ok(e);
                }
                self.bump();
                let args = self.nested(|p| {
                    let args = if p.at(P::RParen) { Vec::new() } else { p.arg_list()? };
                    p.expect(P::RParen)?;
                    Ok(args)
                })?;
                let children: Vec<ExprId> = std::iter::once(e).chain(args.iter().filter_map(|a| a.value)).collect();
                e = self.new_expr(ExprKind::Call { callee: e, args }, self.since(start), &children)?;
            } else if let Some(next) = self.access_suffix(e)? {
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
                    if p.at(P::RBracket) {
                        p.bump();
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
                self.nested(|p| {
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
            Tok::Kw(Kw::Func) => self.fail_saying(
                "a function is declared, not written as a value: declare it with a name, func name(x: T) -> R => ..., and give the name"
                    .into(),
            ),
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
        branches.push(IfBranch { cond, block });
        while self.at_kw(Kw::Elif) {
            self.bump();
            let cond = self.cond()?;
            let block = self.block()?;
            branches.push(IfBranch { cond, block });
        }
        let else_block = if self.at_kw(Kw::Else) {
            self.bump();
            if self.at_kw(Kw::If) {
                return self.fail_saying("there is no 'else if': write elif".into());
            }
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
        assert!(refused("func f() { let x = 12a }").contains("12a is not a number"));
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
