//! The program as analysis sees it: a module's items, and a body of
//! expressions and statements for each function, test, `def` and global
//! (docs/compiler-design.md, 5.1).
//!
//! A body holds no source position: ids index its arenas, and its source map,
//! kept beside it, has the ranges. So a body is equal before and after an
//! edit elsewhere in its file.

use std::sync::Arc;

use ents_syntax::TextRange;
use num_bigint::BigInt;

use crate::konst::FloatConst;

/// A name as written
pub type Name = Arc<str>;

macro_rules! ids {
    ($($name:ident),*) => {$(
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub u32);
        impl $name {
            pub fn index(self) -> usize { self.0 as usize }
        }
    )*};
}

ids!(ExprId, StmtId, LocalId, TypeRefId, FuncId, GlobalId, DefId, TestId);

/// A type as written, before it is resolved
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TypeRef {
    Missing,
    /// `u8`, `i32`, `f64`, `bool`
    Primitive(Name),
    /// `Point`
    Named(Name),
    /// `(T, U)`, `(x: T, y: U)`, `()`
    Tuple(Vec<(Option<Name>, TypeRef)>),
    /// A form the new compiler does not have yet, by its name
    Unsupported(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnaryOp {
    Neg,
    Not,
    Complement,
    Ref,
    Mut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    SatAdd,
    SatSub,
    SatMul,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Rotl,
    Rotr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    LogicAnd,
    LogicOr,
    Coalesce,
}

impl BinOp {
    pub fn text(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Rem => "%",
            BinOp::SatAdd => "+|",
            BinOp::SatSub => "-|",
            BinOp::SatMul => "*|",
            BinOp::And => "&",
            BinOp::Or => "|",
            BinOp::Xor => "^",
            BinOp::Shl => "<<",
            BinOp::Shr => ">>",
            BinOp::Rotl => "<<<",
            BinOp::Rotr => ">>>",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::LogicAnd => "&&",
            BinOp::LogicOr => "||",
            BinOp::Coalesce => "??",
        }
    }

    pub fn is_comparison(self) -> bool {
        matches!(self, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge)
    }

    pub fn is_arithmetic(self) -> bool {
        matches!(self, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem | BinOp::SatAdd | BinOp::SatSub | BinOp::SatMul)
    }

    pub fn is_bitwise(self) -> bool {
        matches!(self, BinOp::And | BinOp::Or | BinOp::Xor)
    }

    pub fn is_shift(self) -> bool {
        matches!(self, BinOp::Shl | BinOp::Shr | BinOp::Rotl | BinOp::Rotr)
    }
}

/// An argument, or an element of a tuple literal
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Arg {
    pub name: Option<Name>,
    pub value: ExprId,
}

/// A block: its statements; its value is that of its last statement where
/// that is an expression
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Block {
    pub stmts: Vec<StmtId>,
}

/// The body of a branch or a loop: a block, or `=> expression`
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Branch {
    Block(Block),
    Expr(ExprId),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Expr {
    /// What could not be read: the parser has said why
    Missing,
    Int(BigInt),
    Float(FloatConst),
    Bool(bool),
    /// `'a'`, `'ok'`: one codepoint is an integer constant, several a tuple
    Codepoints(Vec<u32>),
    Local(LocalId),
    /// A name that is no local: one of the module's, a builtin, or unknown
    Name(Name),
    /// A capitalised name: a type or a variant
    TypeName(Name),
    Unary { op: UnaryOp, expr: ExprId },
    Binary { op: BinOp, lhs: ExprId, rhs: ExprId },
    Cast { expr: ExprId, ty: TypeRefId },
    Annot { expr: ExprId, ty: TypeRefId },
    Call { callee: ExprId, args: Vec<Arg> },
    Paren(ExprId),
    Tuple(Vec<Arg>),
    If { arms: Vec<(ExprId, Branch)>, else_branch: Option<Branch> },
    Block(Block),
    /// A form the new compiler does not have yet, by its name
    Unsupported(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Stmt {
    /// `let x: T = v`: the variables it declares, in order
    Let { locals: Vec<LocalId>, ty: Option<TypeRefId>, value: Option<ExprId> },
    /// `set a, b = v`
    Set { targets: Vec<ExprId>, value: ExprId },
    /// `x = v`, `x += v`
    Assign { target: ExprId, op: Option<BinOp>, value: ExprId },
    Expr(ExprId),
    While { cond: ExprId, body: Branch },
    Loop { body: Branch },
    Return { value: Option<ExprId>, when: Option<ExprId> },
    Break { when: Option<ExprId> },
    Continue { when: Option<ExprId> },
    Assert(ExprId),
    Defer(ExprId),
    Unsupported(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LocalKind {
    Param,
    /// A named result
    Result,
    Let,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Local {
    pub name: Name,
    pub kind: LocalKind,
    /// The type it is declared with, where one is written
    pub ty: Option<TypeRefId>,
}

/// What a body's code is: a block, an expression (an arrow body, a `def`'s
/// value) or nothing
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Root {
    None,
    Block(Block),
    Expr(ExprId),
}

/// A problem found while reading a body: a name declared twice
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Problem {
    pub site: Site,
    pub message: String,
    /// Where the name was first declared, to be said as `(first declared at
    /// L:C)`
    pub first: Option<Site>,
}

/// A place in a body, made a range by its source map
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Site {
    Expr(ExprId),
    Stmt(StmtId),
    /// The name a local is declared with
    Local(LocalId),
    TypeRef(TypeRefId),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Body {
    pub exprs: Vec<Expr>,
    pub stmts: Vec<Stmt>,
    pub locals: Vec<Local>,
    pub types: Vec<TypeRef>,
    pub params: Vec<LocalId>,
    pub results: Vec<LocalId>,
    pub root: Option<Root>,
    pub problems: Vec<Problem>,
}

impl Body {
    pub fn expr(&self, id: ExprId) -> &Expr {
        &self.exprs[id.index()]
    }
    pub fn stmt(&self, id: StmtId) -> &Stmt {
        &self.stmts[id.index()]
    }
    pub fn local(&self, id: LocalId) -> &Local {
        &self.locals[id.index()]
    }
    pub fn type_ref(&self, id: TypeRefId) -> &TypeRef {
        &self.types[id.index()]
    }
}

/// The ranges of a body's parts
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BodySourceMap {
    pub exprs: Vec<TextRange>,
    pub stmts: Vec<TextRange>,
    pub locals: Vec<TextRange>,
    pub types: Vec<TextRange>,
}

impl BodySourceMap {
    pub fn range(&self, site: Site) -> TextRange {
        let r = match site {
            Site::Expr(e) => self.exprs.get(e.index()),
            Site::Stmt(s) => self.stmts.get(s.index()),
            Site::Local(l) => self.locals.get(l.index()),
            Site::TypeRef(t) => self.types.get(t.index()),
        };
        r.copied().unwrap_or_default()
    }
}

/// A type written in a signature, with where it is written
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typed {
    pub ty: TypeRef,
    pub range: TextRange,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Param {
    pub name: Option<Name>,
    pub comptime: bool,
    pub ty: Typed,
    pub range: TextRange,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Results {
    None,
    /// `-> T`
    One(Typed),
    /// `-> (q: T, r: U)`: named results, each a variable of the body
    Named(Vec<(Name, Typed)>),
    /// `-> (T, U)`: several values by position
    Several(Vec<Typed>),
}

/// Where a declaration is seen: the module, or a test and the tests nested
/// in it
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    Module,
    Test(TestId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuncItem {
    pub name: Option<Name>,
    pub name_range: TextRange,
    pub range: TextRange,
    /// The name it is exported as, and where that is written
    pub export: Option<(Name, TextRange)>,
    pub params: Vec<Param>,
    pub results: Results,
    pub body: Body,
    pub map: BodySourceMap,
    pub scope: Scope,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalItem {
    pub name: Option<Name>,
    pub name_range: TextRange,
    pub range: TextRange,
    pub export: Option<(Name, TextRange)>,
    pub ty: Option<Typed>,
    /// The initializer, as a body whose root is the expression
    pub value: Option<(Body, BodySourceMap)>,
    pub destructures: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefItem {
    pub name: Name,
    pub name_range: TextRange,
    pub ty: Option<Typed>,
    pub value: Body,
    pub map: BodySourceMap,
    pub scope: Scope,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestItem {
    /// The name as written, unquoted; none for `test { ... }`
    pub name: Option<String>,
    pub name_range: TextRange,
    pub range: TextRange,
    pub parent: Option<TestId>,
    pub children: Vec<TestId>,
    /// Its statements, as the body of a function with no parameters
    pub body: Body,
    pub map: BodySourceMap,
    pub has_statements: bool,
    /// Its line, for the report of a failed assert
    pub path: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryItem {
    pub min: Option<u64>,
    pub max: Option<u64>,
    pub export: Option<(Name, TextRange)>,
    pub range: TextRange,
}

/// A declaration the new compiler does not handle yet
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsupported {
    pub what: &'static str,
    pub range: TextRange,
}

/// A module's items, in the order they are declared
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModuleItems {
    pub funcs: Vec<FuncItem>,
    pub globals: Vec<GlobalItem>,
    pub defs: Vec<DefItem>,
    pub tests: Vec<TestItem>,
    /// The memory declarations: a second is an error
    pub memory: Vec<MemoryItem>,
    pub unsupported: Vec<Unsupported>,
}
