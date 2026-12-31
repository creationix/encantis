//! The outline of a document: its declarations with what is inside of each,
//! as an editor lists them. The type of each is shown as it is written; what
//! has none written shows the one it has, and a def of a literal its value.

use std::collections::HashSet;

use encantis_core::order::sort_by_key;
use encantis_core::sema::names::Kind as Declares;
use encantis_core::sema::types::TyId;
use encantis_core::span::Span;
use encantis_core::syntax::ast::*;
use encantis_core::syntax::format::format;
use encantis_core::syntax::lexer::{lex, Kw, Tok, P};
use encantis_core::syntax::walk::Part;
use serde_json::{json, Value};

use crate::document::Document;
use crate::scope;
use crate::tokens::bound;

/// What a symbol is, by the protocol's numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Module = 2,
    Namespace = 3,
    Field = 8,
    Enum = 10,
    Function = 12,
    Variable = 13,
    Constant = 14,
    Object = 19,
    EnumMember = 22,
    Struct = 23,
    TypeParameter = 26,
}

#[derive(Debug)]
pub struct Symbol {
    pub name: String,
    pub kind: Kind,
    pub detail: String,
    /// All of it, and its name
    pub span: Span,
    pub at: Span,
    pub inside: Vec<Symbol>,
}

pub fn outline(document: &Document) -> Vec<Symbol> {
    let outline = Outline { ast: &document.reading().ast, source: document.source() };
    let mut symbols: Vec<Symbol> = outline.ast.decls.iter().flat_map(|decl| outline.declared(decl)).collect();
    symbols.extend(outline.ast.broken.iter().filter_map(|&span| outline.broken(span)));
    in_order(symbols)
}

impl Symbol {
    /// The symbol as a client is told of it, without what is inside of it.
    pub fn shown(&self, document: &Document) -> Value {
        let mut said = json!({
            "name": self.name,
            "kind": self.kind as u32,
            "range": document.text.range(self.span),
            "selectionRange": document.text.range(self.at),
        });
        if !self.detail.is_empty() {
            said["detail"] = json!(self.detail);
        }
        said
    }
}

pub fn symbols(document: &Document) -> Value {
    fn shown(document: &Document, untyped: &HashSet<u32>, symbols: Vec<Symbol>) -> Value {
        let one = |mut symbol: Symbol| {
            if untyped.contains(&symbol.at.start) {
                symbol.detail = labelled(&[&symbol.detail], known(document, symbol.at.start));
            }
            let mut said = symbol.shown(document);
            if !symbol.inside.is_empty() {
                said["children"] = shown(document, untyped, symbol.inside);
            }
            said
        };
        symbols.into_iter().map(one).collect()
    }
    let scopes = scope::scopes(&document.reading().ast, document.source().len() as u32);
    let untyped = scopes.iter().filter(|seen| !seen.typed && matches!(seen.kind, Declares::Global | Declares::Data | Declares::Def));
    shown(document, &untyped.map(|seen| seen.name.span.start).collect(), outline(document))
}

/// What the checker knows of a name that is declared with no type.
fn known(document: &Document, at: u32) -> String {
    let names = document.names();
    let ty = names.type_at(at).filter(|&ty| ty != TyId::ERROR).map(|ty| document.compiled().program.types.show(ty));
    let value = || names.values.iter().find(|(def, _)| *def == at).map(|(_, value)| value.clone());
    ty.or_else(value).unwrap_or_default()
}

fn in_order(mut symbols: Vec<Symbol>) -> Vec<Symbol> {
    sort_by_key(&mut symbols, |symbol| symbol.span.start);
    symbols
}

pub struct Outline<'a> {
    pub ast: &'a Ast,
    pub source: &'a str,
}

/// What a declaration shows before its type: how it is exported, or that it
/// is inline.
fn labelled(labels: &[&str], ty: String) -> String {
    let parts = labels.iter().copied().chain([ty.as_str()]).filter(|part| !part.is_empty());
    parts.collect::<Vec<_>>().join(" ")
}

fn brand(decl: &TypeDecl) -> &'static str {
    if decl.brand {
        "brand"
    } else {
        ""
    }
}

/// A piece of source on one line, laid out as the formatter has it.
fn on_a_line(source: &str) -> String {
    let mut line = String::new();
    let mut opened = true;
    for token in lex(source) {
        let closes = matches!(token.kind, Tok::P(P::RParen | P::RBracket | P::Comma) | Tok::Eof);
        if !token.joined && !opened && !closes {
            line.push(' ');
        }
        line.push_str(token.span.text(source));
        opened = matches!(token.kind, Tok::P(P::LParen | P::LBracket));
    }
    format(&line).trim_end().to_string()
}

impl Outline<'_> {
    /// What is written there, on one line.
    pub fn text(&self, span: Span) -> String {
        on_a_line(span.text(self.source))
    }

    pub fn ty(&self, ty: TypeId) -> String {
        self.text(self.ast.ty(ty).span)
    }

    pub fn param(&self, param: &Param) -> String {
        // (alone, `a: u32` would be laid out as a value with its type)
        let shown = self.params(std::slice::from_ref(param));
        shown[1..shown.len() - 1].to_string()
    }

    fn params(&self, params: &[Param]) -> String {
        let params: Vec<&str> = params.iter().map(|param| param.span.text(self.source)).collect();
        on_a_line(&format!("({})", params.join(", ")))
    }

    pub fn signature(&self, sig: &FuncSig) -> String {
        format!("{} -> {}", self.params(&sig.params), sig.result.map_or("()".to_string(), |result| self.ty(result)))
    }

    fn fields(&self, ty: TypeId) -> Vec<Symbol> {
        let TypeKind::Composite(fields) = &self.ast.ty(ty).kind else { return Vec::new() };
        let field = |field: &Field| {
            let name = field.name.as_ref()?;
            let span = name.span.to(self.ast.ty(field.ty).span);
            Some(Symbol { name: name.text.clone(), kind: Kind::Field, detail: self.ty(field.ty), span, at: name.span, inside: Vec::new() })
        };
        fields.iter().filter_map(field).collect()
    }

    fn declared(&self, decl: &Decl) -> Vec<Symbol> {
        match &decl.kind {
            DeclKind::Export { name, item } => self.item(item, decl.span, |own| match name {
                Some(name) if name.bytes != own.as_bytes() => format!("export {}", name.span.text(self.source)),
                _ => "export".to_string(),
            }),
            _ => self.item(decl, decl.span, |_| String::new()),
        }
    }

    /// A declaration that stands in `span` and is exported as `exported`
    /// says of its name.
    fn item(&self, decl: &Decl, span: Span, exported: impl Fn(&str) -> String) -> Vec<Symbol> {
        let named = |name: &Name, kind: Kind, labels: &[&str], ty: String, inside: Vec<Symbol>| {
            let detail = labelled(&[&[exported(&name.text).as_str()], labels].concat(), ty);
            Symbol { name: name.text.clone(), kind, detail, span, at: name.span, inside }
        };
        match &decl.kind {
            DeclKind::Export { .. } => self.declared(decl),
            DeclKind::Import(import) => vec![self.import(import, span)],
            DeclKind::Func(func) => {
                let Some(name) = &func.name else { return Vec::new() };
                let mut inside = Vec::new();
                match func.body {
                    Body::Block(body) => self.nested(Part::Block(self.ast.block(body)), &mut inside),
                    Body::Arrow(value) => self.nested(Part::Expr(self.ast.expr(value)), &mut inside),
                }
                let inline = if func.inline { "inline" } else { "" };
                vec![named(name, Kind::Function, &[inline], self.signature(&func.sig), in_order(inside))]
            }
            DeclKind::TypeFunc(func) => {
                let ty = self.text(Span::new(func.name.span.end, decl.span.end));
                vec![named(&func.name, Kind::Struct, &[], ty, self.fields(func.body))]
            }
            DeclKind::Type(decl) => vec![named(&decl.name, self.type_kind(decl), &[brand(decl)], self.ty(decl.ty), self.fields(decl.ty))],
            DeclKind::Enum(decl) => {
                let variants: Vec<String> = decl.variants.iter().map(|variant| self.text(variant.span)).collect();
                let variant = |variant: &EnumVariant| {
                    let fields = self.text(Span::new(variant.name.span.end, variant.span.end));
                    let detail = if fields.is_empty() { decl.name.text.clone() } else { format!("{fields} -> {}", decl.name.text) };
                    Symbol {
                        name: variant.name.text.clone(),
                        kind: Kind::EnumMember,
                        detail,
                        span: variant.span,
                        at: variant.name.span,
                        inside: Vec::new(),
                    }
                };
                let ty = if variants.is_empty() { "enum {}".to_string() } else { format!("enum {{ {} }}", variants.join(", ")) };
                vec![named(&decl.name, Kind::Enum, &[], ty, decl.variants.iter().map(variant).collect())]
            }
            DeclKind::Data(DataDecl { name, ty, .. }) => {
                vec![named(name, Kind::Constant, &[], ty.map_or(String::new(), |ty| self.ty(ty)), Vec::new())]
            }
            DeclKind::Def { name, .. } => vec![named(name, Kind::Constant, &[], String::new(), Vec::new())],
            DeclKind::Global { pattern, ty, .. } => {
                let one = matches!(pattern.kind, PatternKind::Name(_));
                let ty = ty.filter(|_| one).map_or(String::new(), |ty| self.ty(ty));
                let mut names = Vec::new();
                bound(pattern, &mut |name| names.push(named(name, Kind::Variable, &[], ty.clone(), Vec::new())));
                names
            }
            DeclKind::Memory { pages } => {
                let name = Name { text: "memory".to_string(), span: Span::new(decl.span.start, decl.span.start + 6) };
                let pages = pages.map_or(String::new(), |pages| self.text(self.ast.expr(pages).span));
                vec![named(&name, Kind::Object, &[], pages, Vec::new())]
            }
            DeclKind::Test(test) => {
                let mut inside: Vec<Symbol> = test.broken.iter().filter_map(|&span| self.broken(span)).collect();
                for &item in &test.items {
                    self.nested(Part::Stmt(self.ast.stmt(item)), &mut inside);
                }
                let name = format!("test {}", test.name.span.text(self.source));
                vec![Symbol { name, kind: Kind::Namespace, detail: String::new(), span, at: test.name.span, inside: in_order(inside) }]
            }
        }
    }

    /// The declarations in a body or a test: the outermost ones, each with
    /// its own.
    fn nested(&self, part: Part, found: &mut Vec<Symbol>) {
        if let Part::Decl(decl) = part {
            found.extend(self.declared(decl));
            return;
        }
        if let Part::Block(block) = part {
            found.extend(block.broken.iter().filter_map(|&span| self.broken(span)));
        }
        self.ast.inside(part, &mut |inner| self.nested(inner, found));
    }

    fn type_kind(&self, decl: &TypeDecl) -> Kind {
        match self.ast.ty(decl.ty).kind {
            TypeKind::Composite(_) => Kind::Struct,
            _ => Kind::TypeParameter,
        }
    }

    fn import(&self, import: &ImportDecl, span: Span) -> Symbol {
        let item = |item: &ImportItem| {
            let own = |name: &Name, kind: Kind, detail: String| (name.text.clone(), name.span, kind, detail);
            let inside_quotes = Span::new(item.name.span.start + 1, item.name.span.end - 1);
            let (name, at, kind, detail) = match &item.kind {
                ImportKind::Func { name, sig } => {
                    let name =
                        name.clone().unwrap_or_else(|| Name { text: inside_quotes.text(self.source).to_string(), span: inside_quotes });
                    own(&name, Kind::Function, self.signature(sig))
                }
                ImportKind::TypeFunc { name, params } => own(name, Kind::Struct, format!("{} -> type", self.params(params))),
                ImportKind::Global { name, ty } => own(name, Kind::Variable, self.ty(*ty)),
                ImportKind::Def { name } => own(name, Kind::Constant, String::new()),
                ImportKind::Type(decl) => own(&decl.name, self.type_kind(decl), labelled(&[brand(decl)], self.ty(decl.ty))),
                ImportKind::Name(name) => {
                    let kind = if name.text.starts_with(|c: char| c.is_ascii_uppercase()) { Kind::Struct } else { Kind::Function };
                    own(name, kind, String::new())
                }
            };
            Symbol { name, kind, detail, span: item.span, at, inside: Vec::new() }
        };
        Symbol {
            name: format!("import {}", import.module.span.text(self.source)),
            kind: Kind::Module,
            detail: String::new(),
            span,
            at: import.module.span,
            inside: import.items.iter().map(item).collect(),
        }
    }

    /// What does not read and starts as a declaration does is listed by the
    /// words it starts with, so that it stays while it is written.
    fn broken(&self, span: Span) -> Option<Symbol> {
        let text = span.text(self.source);
        let tokens = lex(text);
        let word = |i: usize| tokens.get(i).map(|token| token.span.text(text)).unwrap_or_default();
        let mut i = 0;
        let exported = word(i) == "export";
        if exported {
            i += 1;
            i += usize::from(tokens[i].kind == Tok::Str);
        }
        i += usize::from(tokens[i].kind == Tok::Kw(Kw::Inline));
        let kind = match word(i) {
            "func" => Kind::Function,
            "type" => Kind::Struct,
            "enum" => Kind::Enum,
            "data" | "def" => Kind::Constant,
            "global" => Kind::Variable,
            "memory" => Kind::Object,
            "test" => Kind::Namespace,
            "import" => Kind::Module,
            _ => return None,
        };
        let keyword = word(i);
        let quoted = matches!(kind, Kind::Namespace | Kind::Module);
        let named = |tok: Tok| if quoted { tok == Tok::Str } else { matches!(tok, Tok::Ident | Tok::TypeIdent) };
        let (name, token) = match tokens.get(i + 1).filter(|token| named(token.kind)) {
            _ if kind == Kind::Object => (keyword.to_string(), &tokens[i]),
            Some(name) if quoted => (format!("{keyword} {}", name.span.text(text)), name),
            Some(name) => (name.span.text(text).to_string(), name),
            None => return None,
        };
        let at = Span::new(span.start + token.span.start, span.start + token.span.end);
        Some(Symbol { name, kind, detail: if exported { "export".to_string() } else { String::new() }, span, at, inside: Vec::new() })
    }
}
