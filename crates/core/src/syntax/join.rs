//! The trees of several files as one. Each file is parsed by itself, so its
//! places and its ids are counted from the start of its own text; here its
//! tree is put after those of the files before it, with each place and each
//! id moved by what stands before.

use super::ast::*;
use crate::span::Span;

/// How far a tree is moved: what stands before it.
struct By {
    place: u32,
    exprs: u32,
    types: u32,
    stmts: u32,
    blocks: u32,
}

impl Ast {
    /// Puts the tree of another file after this one: its text lies `place`
    /// bytes into the text of all of them.
    pub fn append(&mut self, mut other: Ast, place: u32) {
        let by = By {
            place,
            exprs: self.exprs.len() as u32,
            types: self.types.len() as u32,
            stmts: self.stmts.len() as u32,
            blocks: self.blocks.len() as u32,
        };
        other.moves(&by);
        self.decls.append(&mut other.decls);
        self.broken.append(&mut other.broken);
        self.exprs.append(&mut other.exprs);
        self.types.append(&mut other.types);
        self.stmts.append(&mut other.stmts);
        self.blocks.append(&mut other.blocks);
    }
}

trait Moves {
    fn moves(&mut self, by: &By);
}

/// (a number in the tree is a place, but for the ones that `moves!` leaves
/// out)
impl Moves for u32 {
    fn moves(&mut self, by: &By) {
        *self += by.place;
    }
}

impl Moves for Span {
    fn moves(&mut self, by: &By) {
        self.start.moves(by);
        self.end.moves(by);
    }
}

impl Moves for ExprId {
    fn moves(&mut self, by: &By) {
        self.0 += by.exprs;
    }
}

impl Moves for TypeId {
    fn moves(&mut self, by: &By) {
        self.0 += by.types;
    }
}

impl Moves for StmtId {
    fn moves(&mut self, by: &By) {
        self.0 += by.stmts;
    }
}

impl Moves for BlockId {
    fn moves(&mut self, by: &By) {
        self.0 += by.blocks;
    }
}

impl<T: Moves> Moves for Option<T> {
    fn moves(&mut self, by: &By) {
        self.iter_mut().for_each(|part| part.moves(by));
    }
}

impl<T: Moves> Moves for Vec<T> {
    fn moves(&mut self, by: &By) {
        self.iter_mut().for_each(|part| part.moves(by));
    }
}

impl<T: Moves> Moves for Box<T> {
    fn moves(&mut self, by: &By) {
        (**self).moves(by);
    }
}

/// The parts of each node that move: the places, the ids and the nodes in
/// it. Each pattern has all fields of its node, and one with a `_` says that
/// the field is none of these, so a new field does not build until it is
/// said here what it is.
macro_rules! moves {
    ($($node:ident { $($whole:pat => $($part:ident)*;)* })*) => {$(
        impl Moves for $node {
            fn moves(&mut self, by: &By) {
                match self {
                    $($whole => { $($part.moves(by);)* })*
                }
            }
        }
    )*};
}

/// A node that holds nothing but one word of the language.
macro_rules! stays {
    ($($node:ident)*) => {$(
        impl Moves for $node {
            fn moves(&mut self, _: &By) {}
        }
    )*};
}

stays! { AssignOp BinOp UnOp Conversion }

moves! {
    Ast { Ast { decls, broken, exprs, types, stmts, blocks } => decls broken exprs types stmts blocks; }
    Name { Name { text: _, span } => span; }
    StrLit { StrLit { bytes: _, span } => span; }

    Decl { Decl { kind, span } => kind span; }
    DeclKind {
        DeclKind::Import(import) => import;
        DeclKind::Export { name, item } => name item;
        DeclKind::Func(func) => func;
        DeclKind::TypeFunc(func) => func;
        DeclKind::Type(decl) => decl;
        DeclKind::Enum(decl) => decl;
        DeclKind::Data(decl) => decl;
        DeclKind::Def { name, value } => name value;
        DeclKind::Global { pattern, ty, value } => pattern ty value;
        DeclKind::Memory { pages } => pages;
        DeclKind::Test(test) => test;
    }
    ImportDecl { ImportDecl { module, items, group: _ } => module items; }
    ImportItem { ImportItem { at, name, kind, span } => at name kind span; }
    ImportKind {
        ImportKind::Func { name, sig } => name sig;
        ImportKind::TypeFunc { name, params } => name params;
        ImportKind::Global { name, ty } => name ty;
        ImportKind::Def { name } => name;
        ImportKind::Type(decl) => decl;
        ImportKind::Name(name) => name;
    }
    FuncSig { FuncSig { params, plain: _, result } => params result; }
    FuncDecl { FuncDecl { inline: _, name, sig, body } => name sig body; }
    TypeFuncDecl { TypeFuncDecl { name, params, brand: _, body } => name params body; }
    Body { Body::Block(block) => block; Body::Arrow(value) => value; }
    Param { Param { comptime: _, kind, span } => kind span; }
    ParamKind {
        ParamKind::Value { name, ty } => name ty;
        ParamKind::Type { name, classes } => name classes;
    }
    TypeDecl { TypeDecl { name, brand: _, extern_layout: _, ty } => name ty; }
    EnumDecl { EnumDecl { name, variants } => name variants; }
    EnumVariant { EnumVariant { name, fields, span } => name fields span; }
    DataDecl { DataDecl { name, ty, place, value } => name ty place value; }
    TestDecl { TestDecl { name, items, broken } => name items broken; }

    TypeExpr { TypeExpr { kind, span } => kind span; }
    TypeKind {
        TypeKind::Prim { name, bound } => name bound;
        TypeKind::Named(name) => name;
        TypeKind::Apply { name, args } => name args;
        TypeKind::Optional(of) => of;
        TypeKind::Pointer { mutable: _, to } => to;
        TypeKind::ManyPointer { mutable: _, to } => to;
        TypeKind::Slice { mutable: _, of } => of;
        TypeKind::Array { len, mut_after: _, of } => len of;
        TypeKind::Composite(fields) => fields;
        TypeKind::Func { param, result } => param result;
    }
    Bound { Bound::Number(value) => value; Bound::Name(name) => name; Bound::Expr(value) => value; }
    ArrayLen { ArrayLen::Expr(value) => value; ArrayLen::NullTerminated => ; }
    TypeArg { TypeArg::Type(ty) => ty; TypeArg::Value(value) => value; }
    Field { Field { name, ty } => name ty; }

    Block { Block { stmts, broken, span } => stmts broken span; }
    Stmt { Stmt { kind, span } => kind span; }
    StmtKind {
        StmtKind::Item(decl) => decl;
        StmtKind::Let { pattern, ty, value } => pattern ty value;
        StmtKind::While { cond, body } => cond body;
        StmtKind::For { index, value, iter, body } => index value iter body;
        StmtKind::Loop { label, body } => label body;
        StmtKind::Do { label, body } => label body;
        StmtKind::Return { value, when } => value when;
        StmtKind::Break { label, when } => label when;
        StmtKind::Continue { label, when } => label when;
        StmtKind::Defer(value) => value;
        StmtKind::Assert(value) => value;
        StmtKind::PatternAssign { pattern, value } => pattern value;
        StmtKind::Assign { target, op, value } => target op value;
        StmtKind::Expr(value) => value;
    }
    ForName { ForName { name, by_ref: _, span } => name span; }
    Cond {
        Cond::Expr(value) => value;
        Cond::Let { at, pattern, value } => at pattern value;
    }
    Pattern { Pattern { kind, span } => kind span; }
    PatternKind { PatternKind::Name(name) => name; PatternKind::Discard => ; PatternKind::Tuple(elems) => elems; }
    PatternElem {
        PatternElem::Named { field, binding } => field binding;
        PatternElem::Positional(pattern) => pattern;
    }
    LetPattern { LetPattern { kind, span } => kind span; }
    LetPatternKind {
        LetPatternKind::Constructor { name, elems } => name elems;
        LetPatternKind::Variant(name) => name;
        LetPatternKind::Binding(name) => name;
    }
    LetPatternElem {
        LetPatternElem::Named { field, binding } => field binding;
        LetPatternElem::Positional(name) => name;
    }

    Expr { Expr { kind, span } => kind span; }
    ExprKind {
        ExprKind::Int { negative: _, radix: _, digits: _ } => ;
        ExprKind::Float(_) | ExprKind::Str(_) | ExprKind::Codepoint(_) | ExprKind::Bool(_) => ;
        ExprKind::None | ExprKind::Unit => ;
        ExprKind::Ident(name) => name;
        ExprKind::TypeName(name) => name;
        ExprKind::Paren(value) => value;
        ExprKind::Tuple(args) => args;
        ExprKind::Array(elements) => elements;
        ExprKind::Repeat { value, count } => value count;
        ExprKind::Sizeof(ty) => ty;
        ExprKind::Type(ty) => ty;
        ExprKind::Unary { op, operand } => op operand;
        ExprKind::Binary { op, lhs, rhs } => op lhs rhs;
        ExprKind::Cast { expr, how, ty } => expr how ty;
        ExprKind::Annotation { expr, ty } => expr ty;
        ExprKind::Call { callee, args } => callee args;
        ExprKind::Field { expr, name } => expr name;
        ExprKind::TupleIndex { expr, index } => expr index;
        ExprKind::Deref(expr) => expr;
        ExprKind::Pun { expr, prim } => expr prim;
        ExprKind::Index { expr, index } => expr index;
        ExprKind::Range { expr, from, to } => expr from to;
        ExprKind::If { branches, else_block } => branches else_block;
    }
    IfBranch { IfBranch { at, cond, block } => at cond block; }
    Arg { Arg { name, value, span } => name value span; }
}
