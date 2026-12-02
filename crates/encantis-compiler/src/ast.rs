//! AST types for the Encantis language: the port of `packages/compiler/ast.ts`.
//!
//! Every node has a `span` (byte offsets into the source) and an `id`, unique
//! in the process. The TypeScript checker keys its tables by node identity
//! (`Map<AST.Expr, ...>`); here those tables are keyed by `NodeId`. A node is
//! shared with `Rc`, so the same node met twice (a def's value pasted at each
//! use) is one id, as it is one object in TypeScript; a copy made for an
//! instance of a generic gets ids of its own.

use std::cell::Cell;
use std::rc::Rc;

use num_bigint::BigInt;

use crate::types::Ty;

/// Shared, immutable text: names and messages are cloned freely.
pub type Str = Rc<str>;

/// A shared node.
pub type P<T> = Rc<T>;

/// A source offset. An instance of a generic lies at offsets of its own
/// (`i * INSTANCE_STRIDE + original`), which pass 32 bits.
pub type Offset = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Span {
    pub start: Offset,
    pub end: Offset,
}

impl Span {
    pub fn new(start: Offset, end: Offset) -> Span {
        Span { start, end }
    }
}

/// The identity of a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u32);

thread_local! {
    static NEXT_ID: Cell<u32> = const { Cell::new(1) };
}

/// A new node id.
pub fn fresh_id() -> NodeId {
    NEXT_ID.with(|n| {
        let id = n.get();
        n.set(id + 1);
        NodeId(id)
    })
}

// ============================================================================
// Module (top-level)
// ============================================================================

#[derive(Debug)]
pub struct Module {
    pub id: NodeId,
    pub span: Span,
    pub decls: Vec<Declaration>,
    /// Where a def's name is written in an expression after the def: the
    /// parser puts a copy of the def's value there, and each is a use of the
    /// def. Empty where TypeScript has no `defUses`.
    pub def_uses: Vec<DefUse>,
}

/// The def declared at `decl` (where its declaration starts) is used at `at`
/// (where its name is written).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DefUse {
    pub decl: Offset,
    pub at: Offset,
}

// ============================================================================
// Declarations
// ============================================================================

#[derive(Clone, Debug)]
pub enum Declaration {
    Import(P<ImportDecl>),
    Export(P<ExportDecl>),
    Func(P<FuncDecl>),
    TypeFunc(P<TypeFuncDecl>),
    Type(P<TypeDecl>),
    Enum(P<EnumDecl>),
    Data(P<DataDecl>),
    Def(P<DefDecl>),
    Global(P<GlobalDecl>),
    Memory(P<MemoryDecl>),
    Test(P<TestDecl>),
}

/// `import "module" "name" func ...` or `import "module" ( "name" func ... )`
#[derive(Debug)]
pub struct ImportDecl {
    pub id: NodeId,
    pub span: Span,
    pub module: Str,
    pub items: Vec<P<ImportItem>>,
}

#[derive(Debug)]
pub struct ImportItem {
    pub id: NodeId,
    pub span: Span,
    pub name: Str,
    pub item: ImportItemKind,
}

#[derive(Clone, Debug)]
pub enum ImportItemKind {
    Func(P<ImportFunc>),
    TypeFunc(P<ImportTypeFunc>),
    Global(P<ImportGlobal>),
}

#[derive(Debug)]
pub struct ImportFunc {
    pub id: NodeId,
    pub span: Span,
    pub ident: Option<Str>,
    pub signature: P<FuncSignature>,
}

/// `func Vec(comptime T: type) -> type`: a generic type of another source
/// module, imported as the function it is. Its body stays where it is declared.
#[derive(Debug)]
pub struct ImportTypeFunc {
    pub id: NodeId,
    pub span: Span,
    pub ident: Str,
    pub params: Vec<P<Field>>,
}

#[derive(Debug)]
pub struct ImportGlobal {
    pub id: NodeId,
    pub span: Span,
    pub ident: Str,
    pub ty: Type,
}

/// `export "name" ...`
#[derive(Debug)]
pub struct ExportDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Str,
    pub item: ExportItem,
}

#[derive(Clone, Debug)]
pub enum ExportItem {
    Func(P<FuncDecl>),
    TypeFunc(P<TypeFuncDecl>),
    Global(P<GlobalDecl>),
    Memory(P<MemoryDecl>),
}

/// `func name(params) -> returns { body }`
#[derive(Debug)]
pub struct FuncDecl {
    pub id: NodeId,
    pub span: Span,
    pub inline: bool,
    pub ident: Option<Str>,
    /// Where its name stands, when it has one
    pub ident_span: Option<Span>,
    pub signature: P<FuncSignature>,
    pub body: FuncBody,
}

/// `func Name(comptime T: type) -> type => Type`
/// A generic type: a function from types to a type, applied as `Name(u32)`.
#[derive(Debug)]
pub struct TypeFuncDecl {
    pub id: NodeId,
    pub span: Span,
    pub ident: Str,
    pub params: Vec<P<Field>>,
    pub body: Type,
}

/// Function signature with symmetric input/output design: both can be any
/// `Type` (a `CompositeType` for tuples).
#[derive(Debug)]
pub struct FuncSignature {
    pub id: NodeId,
    pub span: Span,
    /// The input type (tuple, single type, or void)
    pub input: Type,
    /// The output type (void if omitted in source)
    pub output: Type,
}

#[derive(Debug)]
pub struct Field {
    pub id: NodeId,
    pub span: Span,
    pub ident: Option<Str>,
    pub ty: Type,
    /// A parameter given at compile time (`comptime T: type`): bound when the
    /// function is instantiated and absent from the instance's signature.
    /// TypeScript: `comptime?: true`, absent on every other field.
    pub comptime: bool,
    /// Where the name of a comptime parameter stands, a type parameter or a
    /// function parameter: the field begins at the keyword before it. Any
    /// other field begins with its name.
    pub ident_span: Option<Span>,
}

#[derive(Clone, Debug)]
pub enum FuncBody {
    Block(P<Block>),
    Arrow(P<ArrowBody>),
}

#[derive(Debug)]
pub struct Block {
    pub id: NodeId,
    pub span: Span,
    pub stmts: Vec<Statement>,
}

#[derive(Debug)]
pub struct ArrowBody {
    pub id: NodeId,
    pub span: Span,
    pub expr: Expr,
}

/// `type Name = Type` (type alias)
#[derive(Debug)]
pub struct TypeDecl {
    pub id: NodeId,
    pub span: Span,
    pub ident: P<TypeRef>,
    pub ty: Type,
}

/// `enum Name { Variant1, Variant2(payload), ... }`
#[derive(Debug)]
pub struct EnumDecl {
    pub id: NodeId,
    pub span: Span,
    pub ident: Str,
    /// Where its name is written, after `enum`
    pub ident_span: Span,
    pub variants: Vec<P<EnumVariant>>,
}

#[derive(Debug)]
pub struct EnumVariant {
    pub id: NodeId,
    pub span: Span,
    pub name: Str,
    /// `None` for unit variants
    pub fields: Option<Vec<P<Field>>>,
}

/// `def name = expr` or `def name:Type = expr`
#[derive(Debug)]
pub struct DefDecl {
    pub id: NodeId,
    pub span: Span,
    pub ident: Str,
    pub ty: Option<Type>,
    pub value: Expr,
}

/// `data name = expr` or `data name:Type = expr`
#[derive(Debug)]
pub struct DataDecl {
    pub id: NodeId,
    pub span: Span,
    pub ident: Str,
    pub ty: Option<Type>,
    pub value: Expr,
}

/// `global name: type = expr`
#[derive(Debug)]
pub struct GlobalDecl {
    pub id: NodeId,
    pub span: Span,
    pub pattern: Pattern,
    pub ty: Option<Type>,
    pub value: Option<Expr>,
}

/// `memory min [max]`. The numbers are JavaScript's (`Number(digits)`).
#[derive(Debug)]
pub struct MemoryDecl {
    pub id: NodeId,
    pub span: Span,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

/// `test "name" { ... }` or `test { ... }`
#[derive(Debug)]
pub struct TestDecl {
    pub id: NodeId,
    pub span: Span,
    pub name: Option<Str>,
    pub children: Vec<TestItem>,
}

/// What a test holds. A `FuncDecl` or `TypeFuncDecl` of a test is a
/// `Stmt(Statement::Func(..))` / `Stmt(Statement::TypeFunc(..))`.
#[derive(Clone, Debug)]
pub enum TestItem {
    Test(P<TestDecl>),
    Import(P<ImportDecl>),
    Data(P<DataDecl>),
    Def(P<DefDecl>),
    Stmt(Statement),
}

// ============================================================================
// Statements
// ============================================================================

/// A `Func` or `TypeFunc` among a body's statements is a nested function
/// (reference 3.4); the checker refuses the generic forms there.
#[derive(Clone, Debug)]
pub enum Statement {
    Func(P<FuncDecl>),
    TypeFunc(P<TypeFuncDecl>),
    Let(P<LetStmt>),
    Set(P<SetStmt>),
    While(P<WhileStmt>),
    For(P<ForStmt>),
    Loop(P<LoopStmt>),
    Return(P<ReturnStmt>),
    Break(P<BreakStmt>),
    Defer(P<DeferStmt>),
    Continue(P<ContinueStmt>),
    Assert(P<AssertStmt>),
    Assignment(P<AssignmentStmt>),
    Expression(P<ExpressionStmt>),
}

/// `assert expr`
#[derive(Debug)]
pub struct AssertStmt {
    pub id: NodeId,
    pub span: Span,
    pub expr: Expr,
}

/// `let pattern: type = expr`
#[derive(Debug)]
pub struct LetStmt {
    pub id: NodeId,
    pub span: Span,
    pub pattern: Pattern,
    pub ty: Option<Type>,
    pub value: Option<Expr>,
}

/// `set pattern: type = expr`
#[derive(Debug)]
pub struct SetStmt {
    pub id: NodeId,
    pub span: Span,
    pub pattern: Pattern,
    pub ty: Option<Type>,
    pub value: Expr,
}

/// `while expr { ... }`
#[derive(Debug)]
pub struct WhileStmt {
    pub id: NodeId,
    pub span: Span,
    pub condition: Expr,
    pub body: FuncBody,
}

/// `for binding in expr { ... }`
#[derive(Debug)]
pub struct ForStmt {
    pub id: NodeId,
    pub span: Span,
    pub binding: P<ForBinding>,
    pub iterable: Expr,
    pub body: FuncBody,
}

#[derive(Debug)]
pub struct ForBinding {
    pub id: NodeId,
    pub span: Span,
    pub value: Str,
    pub index: Option<Str>,
}

/// `loop { ... }`
#[derive(Debug)]
pub struct LoopStmt {
    pub id: NodeId,
    pub span: Span,
    pub body: FuncBody,
}

/// `return [expr] [when expr]`
#[derive(Debug)]
pub struct ReturnStmt {
    pub id: NodeId,
    pub span: Span,
    pub value: Option<Expr>,
    pub when: Option<Expr>,
}

/// `break [when expr]`
#[derive(Debug)]
pub struct BreakStmt {
    pub id: NodeId,
    pub span: Span,
    pub when: Option<Expr>,
}

/// `defer expr`: runs when the enclosing block exits
#[derive(Debug)]
pub struct DeferStmt {
    pub id: NodeId,
    pub span: Span,
    pub expr: Expr,
}

/// `continue [when expr]`
#[derive(Debug)]
pub struct ContinueStmt {
    pub id: NodeId,
    pub span: Span,
    pub when: Option<Expr>,
}

/// `lvalue op= expr`
#[derive(Debug)]
pub struct AssignmentStmt {
    pub id: NodeId,
    pub span: Span,
    pub target: LValue,
    pub op: AssignOp,
    pub value: Expr,
}

macro_rules! ops {
    ($(#[$m:meta])* $name:ident { $($variant:ident => $text:literal),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($variant),* }
        impl $name {
            /// The operator as written.
            pub fn as_str(self) -> &'static str {
                match self { $($name::$variant => $text),* }
            }
            /// The operator written as `text`, if it is one.
            pub fn parse(text: &str) -> Option<$name> {
                match text { $($text => Some($name::$variant),)* _ => None }
            }
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

ops!(AssignOp {
    Assign => "=",
    Add => "+=",
    Sub => "-=",
    Mul => "*=",
    Div => "/=",
    Rem => "%=",
    And => "&=",
    Or => "|=",
    Xor => "^=",
    Shl => "<<=",
    Shr => ">>=",
    Rotl => "<<<=",
    Rotr => ">>>=",
    AddSat => "+|=",
    SubSat => "-|=",
    MulSat => "*|=",
});

/// Standalone expression
#[derive(Debug)]
pub struct ExpressionStmt {
    pub id: NodeId,
    pub span: Span,
    pub expr: Expr,
}

// ============================================================================
// Expressions
// ============================================================================

#[derive(Clone, Debug)]
pub enum Expr {
    Binary(P<BinaryExpr>),
    Unary(P<UnaryExpr>),
    Cast(P<CastExpr>),
    Annotation(P<AnnotationExpr>),
    Call(P<CallExpr>),
    Member(P<MemberExpr>),
    Index(P<IndexExpr>),
    Slice(P<SliceExpr>),
    Coalesce(P<CoalesceExpr>),
    Ident(P<IdentExpr>),
    Type(P<TypeExpr>),
    Literal(P<LiteralExpr>),
    Array(P<ArrayExpr>),
    Repeat(P<RepeatExpr>),
    If(P<IfExpr>),
    Match(P<MatchExpr>),
    Tuple(P<TupleExpr>),
    Group(P<GroupExpr>),
    Sizeof(P<SizeofExpr>),
    SizeofData(P<SizeofDataExpr>),
}

macro_rules! node_enum {
    ($name:ident { $($variant:ident => $kind:literal),* $(,)? }) => {
        impl $name {
            pub fn id(&self) -> NodeId {
                match self { $($name::$variant(n) => n.id),* }
            }
            pub fn span(&self) -> Span {
                match self { $($name::$variant(n) => n.span),* }
            }
            /// The node's `kind` in TypeScript: `'BinaryExpr'`, ...
            pub fn kind(&self) -> &'static str {
                match self { $($name::$variant(_) => $kind),* }
            }
        }
    };
}

node_enum!(Expr {
    Binary => "BinaryExpr",
    Unary => "UnaryExpr",
    Cast => "CastExpr",
    Annotation => "AnnotationExpr",
    Call => "CallExpr",
    Member => "MemberExpr",
    Index => "IndexExpr",
    Slice => "SliceExpr",
    Coalesce => "CoalesceExpr",
    Ident => "IdentExpr",
    Type => "TypeExpr",
    Literal => "LiteralExpr",
    Array => "ArrayExpr",
    Repeat => "RepeatExpr",
    If => "IfExpr",
    Match => "MatchExpr",
    Tuple => "TupleExpr",
    Group => "GroupExpr",
    Sizeof => "SizeofExpr",
    SizeofData => "SizeofDataExpr",
});

node_enum!(Declaration {
    Import => "ImportDecl",
    Export => "ExportDecl",
    Func => "FuncDecl",
    TypeFunc => "TypeFuncDecl",
    Type => "TypeDecl",
    Enum => "EnumDecl",
    Data => "DataDecl",
    Def => "DefDecl",
    Global => "GlobalDecl",
    Memory => "MemoryDecl",
    Test => "TestDecl",
});

node_enum!(ExportItem {
    Func => "FuncDecl",
    TypeFunc => "TypeFuncDecl",
    Global => "GlobalDecl",
    Memory => "MemoryDecl",
});

node_enum!(ImportItemKind {
    Func => "ImportFunc",
    TypeFunc => "ImportTypeFunc",
    Global => "ImportGlobal",
});

node_enum!(Statement {
    Func => "FuncDecl",
    TypeFunc => "TypeFuncDecl",
    Let => "LetStmt",
    Set => "SetStmt",
    While => "WhileStmt",
    For => "ForStmt",
    Loop => "LoopStmt",
    Return => "ReturnStmt",
    Break => "BreakStmt",
    Defer => "DeferStmt",
    Continue => "ContinueStmt",
    Assert => "AssertStmt",
    Assignment => "AssignmentStmt",
    Expression => "ExpressionStmt",
});

node_enum!(FuncBody {
    Block => "Block",
    Arrow => "ArrowBody",
});

node_enum!(Pattern {
    Ident => "IdentPattern",
    Tuple => "TuplePattern",
});

node_enum!(Type {
    Primitive => "PrimitiveType",
    Pointer => "PointerType",
    Indexed => "IndexedType",
    Composite => "CompositeType",
    ComptimeInt => "ComptimeIntType",
    ComptimeFloat => "ComptimeFloatType",
    Ref => "TypeRef",
    Apply => "TypeApply",
    TypeType => "TypeType",
    Bound => "BoundType",
    Func => "FuncType",
    Host => "HostType",
    Optional => "OptionalType",
});

impl TestItem {
    pub fn id(&self) -> NodeId {
        match self {
            TestItem::Test(n) => n.id,
            TestItem::Import(n) => n.id,
            TestItem::Data(n) => n.id,
            TestItem::Def(n) => n.id,
            TestItem::Stmt(s) => s.id(),
        }
    }
    pub fn span(&self) -> Span {
        match self {
            TestItem::Test(n) => n.span,
            TestItem::Import(n) => n.span,
            TestItem::Data(n) => n.span,
            TestItem::Def(n) => n.span,
            TestItem::Stmt(s) => s.span(),
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            TestItem::Test(_) => "TestDecl",
            TestItem::Import(_) => "ImportDecl",
            TestItem::Data(_) => "DataDecl",
            TestItem::Def(_) => "DefDecl",
            TestItem::Stmt(s) => s.kind(),
        }
    }
}

/// `left op right`
#[derive(Debug)]
pub struct BinaryExpr {
    pub id: NodeId,
    pub span: Span,
    pub op: BinaryOp,
    pub left: Expr,
    pub right: Expr,
}

ops!(BinaryOp {
    LogOr => "||",
    LogAnd => "&&",
    Eq => "==",
    Ne => "!=",
    Lt => "<",
    Gt => ">",
    Le => "<=",
    Ge => ">=",
    Or => "|",
    Xor => "^",
    And => "&",
    Shl => "<<",
    Shr => ">>",
    Rotl => "<<<",
    Rotr => ">>>",
    Add => "+",
    Sub => "-",
    AddSat => "+|",
    SubSat => "-|",
    Mul => "*",
    Div => "/",
    Rem => "%",
    MulSat => "*|",
});

/// `op expr`
#[derive(Debug)]
pub struct UnaryExpr {
    pub id: NodeId,
    pub span: Span,
    pub op: UnaryOp,
    pub operand: Expr,
}

ops!(UnaryOp {
    Neg => "-",
    BitNot => "~",
    Not => "!",
    AddrOf => "&",
});

/// `expr as type` (runtime cast)
#[derive(Debug)]
pub struct CastExpr {
    pub id: NodeId,
    pub span: Span,
    pub expr: Expr,
    pub ty: Type,
}

/// `expr : type` (type annotation)
#[derive(Debug)]
pub struct AnnotationExpr {
    pub id: NodeId,
    pub span: Span,
    pub expr: Expr,
    pub ty: Type,
}

/// `callee(args)`
#[derive(Debug)]
pub struct CallExpr {
    pub id: NodeId,
    pub span: Span,
    pub callee: Expr,
    pub args: Vec<P<Arg>>,
}

/// A type written as a call argument: `f([]u8, xs)`, `f(Point, a, b)`. It is
/// only meaningful where the parameter is `comptime T: type`.
#[derive(Debug)]
pub struct TypeExpr {
    pub id: NodeId,
    pub span: Span,
    pub ty: Type,
}

#[derive(Debug)]
pub struct Arg {
    pub id: NodeId,
    pub span: Span,
    /// `None` for positional
    pub name: Option<Str>,
    /// `None` for shorthand (`name:`)
    pub value: Option<Expr>,
    /// `x:` is shorthand for `x: x`. The identifier it stands for is one node
    /// per argument, so the type the checker records for it is the one
    /// codegen finds. Made on first use by `arg_value`.
    shorthand: std::cell::OnceCell<Expr>,
}

impl Arg {
    pub fn new(span: Span, name: Option<Str>, value: Option<Expr>) -> Arg {
        Arg { id: fresh_id(), span, name, value, shorthand: std::cell::OnceCell::new() }
    }
}

/// The value of an argument: what is written, or for the shorthand `x:` the
/// identifier `x` it stands for (the same node each time it is asked).
pub fn arg_value(arg: &Arg) -> Option<Expr> {
    if let Some(value) = &arg.value {
        return Some(value.clone());
    }
    let name = arg.name.as_ref()?;
    Some(
        arg.shorthand
            .get_or_init(|| Expr::Ident(Rc::new(IdentExpr { id: fresh_id(), span: arg.span, name: name.clone() })))
            .clone(),
    )
}

/// `expr.member` or `expr.0` or `expr.*` or `expr.type`
#[derive(Debug)]
pub struct MemberExpr {
    pub id: NodeId,
    pub span: Span,
    pub object: Expr,
    pub member: MemberAccess,
}

#[derive(Clone, Debug)]
pub enum MemberAccess {
    Field { name: Str },
    /// `value` is JavaScript's `Number(digits)`
    Index { value: f64 },
    Deref,
    Type { ty: Type },
}

/// `items[start..end]`, with either bound left out
#[derive(Debug)]
pub struct SliceExpr {
    pub id: NodeId,
    pub span: Span,
    pub object: Expr,
    pub start: Option<Expr>,
    pub end: Option<Expr>,
}

/// `expr[index]`
#[derive(Debug)]
pub struct IndexExpr {
    pub id: NodeId,
    pub span: Span,
    pub object: Expr,
    pub index: Expr,
}

/// `expr ?? default`: optional unwrap or bounds-checked index with fallback
#[derive(Debug)]
pub struct CoalesceExpr {
    pub id: NodeId,
    pub span: Span,
    pub expr: Expr,
    pub fallback: Expr,
}

/// identifier
#[derive(Debug)]
pub struct IdentExpr {
    pub id: NodeId,
    pub span: Span,
    pub name: Str,
}

/// literal values
#[derive(Debug)]
pub struct LiteralExpr {
    pub id: NodeId,
    pub span: Span,
    pub value: LiteralValue,
    /// Written in single quotes (`'a'`): an int that is a codepoint, never a
    /// string. TypeScript: `quoted?: true`.
    pub quoted: bool,
    /// In an instance of a generic, the number a comptime value parameter of
    /// this name was given, put where the name was read.
    pub param: Option<Str>,
    /// mutable data, skip deduplication in data section (`mut?: boolean`)
    pub mutable: Cell<bool>,
    /// ID for data section lookup (survives def substitution cloning)
    pub data_id: Cell<Option<Offset>>,
}

/// The radix a number was written in. 12 is dozenal.
pub type Radix = u8;

#[derive(Clone, Debug, PartialEq)]
pub enum LiteralValue {
    Int { value: BigInt, radix: Radix },
    /// `f32`: the f32 nearest the decimals written, where it is not the f32
    /// nearest `value` (a decimal just past halfway between two f32s). Kept
    /// as an f64 holding that f32, as TypeScript does.
    Float { value: f64, f32: Option<f64> },
    String { bytes: Rc<[u8]> },
    Bool { value: bool },
}

/// A number literal's value negated: a new value, its f32 too where it has
/// one of its own (utils' decimalF32)
pub fn negated_literal(value: &LiteralValue) -> LiteralValue {
    match value {
        LiteralValue::Float { value, f32 } => LiteralValue::Float { value: -*value, f32: f32.map(|f| -f) },
        LiteralValue::Int { value, radix } => LiteralValue::Int { value: -value.clone(), radix: *radix },
        other => other.clone(),
    }
}

/// `[expr, expr, ...]`
#[derive(Debug)]
pub struct ArrayExpr {
    pub id: NodeId,
    pub span: Span,
    pub elements: Vec<Expr>,
    /// Written as a template literal (`` `a${x}b` ``): its fragments and values.
    pub template: bool,
    pub mutable: Cell<bool>,
    pub data_id: Cell<Option<Offset>>,
}

/// `[expr; count]`: repeat value count times
#[derive(Debug)]
pub struct RepeatExpr {
    pub id: NodeId,
    pub span: Span,
    pub value: Expr,
    pub count: Expr,
    pub mutable: Cell<bool>,
    pub data_id: Cell<Option<Offset>>,
}

/// `if expr { ... } elif ... else ...`
/// `if let pattern = expr { ... } elif let ... else ...`
#[derive(Debug)]
pub struct IfExpr {
    pub id: NodeId,
    pub span: Span,
    /// `Some` for if-let
    pub pattern: Option<MatchPattern>,
    pub condition: Expr,
    pub then_branch: FuncBody,
    pub elifs: Vec<P<ElifBranch>>,
    pub else_: Option<FuncBody>,
}

#[derive(Debug)]
pub struct ElifBranch {
    pub id: NodeId,
    pub span: Span,
    /// `Some` for elif-let
    pub pattern: Option<MatchPattern>,
    pub condition: Expr,
    pub then_branch: FuncBody,
}

/// `match expr { patterns => ... }`
#[derive(Debug)]
pub struct MatchExpr {
    pub id: NodeId,
    pub span: Span,
    pub subject: Expr,
    pub arms: Vec<P<MatchArm>>,
}

#[derive(Debug)]
pub struct MatchArm {
    pub id: NodeId,
    pub span: Span,
    pub patterns: Vec<MatchPattern>,
    pub body: ArmBody,
}

/// TypeScript: `FuncBody | Expr`
#[derive(Clone, Debug)]
pub enum ArmBody {
    Body(FuncBody),
    Expr(Expr),
}

/// A pattern of a match arm or an `if let`. In TypeScript these are plain
/// objects, used as keys by identity (`patternVariants`): each has an id here.
#[derive(Clone, Debug)]
pub struct MatchPattern(pub P<MatchPatternNode>);

#[derive(Debug)]
pub struct MatchPatternNode {
    pub id: NodeId,
    pub kind: MatchPatternKind,
}

impl MatchPattern {
    pub fn new(kind: MatchPatternKind) -> MatchPattern {
        MatchPattern(Rc::new(MatchPatternNode { id: fresh_id(), kind }))
    }
    pub fn id(&self) -> NodeId {
        self.0.id
    }
    pub fn kind(&self) -> &MatchPatternKind {
        &self.0.kind
    }
}

/// `span` of a constructor or variant pattern is where its name is written
#[derive(Debug)]
pub enum MatchPatternKind {
    Constructor { ty: Str, elements: Vec<MatchPatternElement>, span: Span },
    /// `quoted`: TypeScript `quoted?: true`
    Tuple { elements: Vec<MatchPatternElement>, quoted: bool },
    Variant { ty: Str, span: Span },
    /// `span` is where the name stands: an if let defines it there
    Binding { name: Str, span: Span },
    Literal { value: LiteralValue },
    Wildcard,
}

/// `span` of a part by name is where the field's name is written
#[derive(Clone, Debug)]
pub enum MatchPatternElement {
    Named { field: Str, pattern: MatchPattern, span: Span },
    NamedShort { field: Str, span: Span },
    Positional { pattern: MatchPattern },
}

/// The name a part of a variant pattern binds and where it is bound, the
/// offset its binding's type is recorded at: a shorthand `r:` binds its
/// field's name where it is written, `r: x` and `x` bind `x`. `None` for a
/// part that binds nothing (`_`).
pub fn part_binding(part: &MatchPatternElement) -> Option<(Str, Offset)> {
    let pattern = match part {
        MatchPatternElement::NamedShort { field, span } => return Some((field.clone(), span.start)),
        MatchPatternElement::Named { pattern, .. } => pattern,
        MatchPatternElement::Positional { pattern } => pattern,
    };
    match pattern.kind() {
        MatchPatternKind::Binding { name, span } => Some((name.clone(), span.start)),
        _ => None,
    }
}

/// `(expr, expr)` or `(name: expr, name: expr)`
#[derive(Debug)]
pub struct TupleExpr {
    pub id: NodeId,
    pub span: Span,
    pub elements: Vec<P<Arg>>,
    /// Written in single quotes (`'ok'`): a tuple of codepoints, never a string.
    pub quoted: bool,
    pub mutable: Cell<bool>,
}

/// `(expr)`
#[derive(Debug)]
pub struct GroupExpr {
    pub id: NodeId,
    pub span: Span,
    pub expr: Expr,
}

/// `sizeof(Type)`
#[derive(Debug)]
pub struct SizeofExpr {
    pub id: NodeId,
    pub span: Span,
    pub ty: Type,
}

/// `sizeof(data)`: total data section size in bytes
#[derive(Debug)]
pub struct SizeofDataExpr {
    pub id: NodeId,
    pub span: Span,
}

// ============================================================================
// L-Values (assignable expressions)
// ============================================================================

/// TypeScript: `IdentExpr | MemberExpr | IndexExpr | SliceExpr | Pattern`
#[derive(Clone, Debug)]
pub enum LValue {
    /// An `Ident`, `Member`, `Index` or `Slice` expression
    Expr(Expr),
    Pattern(Pattern),
}

impl LValue {
    pub fn id(&self) -> NodeId {
        match self {
            LValue::Expr(e) => e.id(),
            LValue::Pattern(p) => p.id(),
        }
    }
    pub fn span(&self) -> Span {
        match self {
            LValue::Expr(e) => e.span(),
            LValue::Pattern(p) => p.span(),
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            LValue::Expr(e) => e.kind(),
            LValue::Pattern(p) => p.kind(),
        }
    }
}

// ============================================================================
// Patterns
// ============================================================================

#[derive(Clone, Debug)]
pub enum Pattern {
    Ident(P<IdentPattern>),
    Tuple(P<TuplePattern>),
}

/// Single identifier
#[derive(Debug)]
pub struct IdentPattern {
    pub id: NodeId,
    pub span: Span,
    pub name: Str,
}

/// `(a, b)` or `(x:, y:)` or `(x: a, y: b)`
#[derive(Debug)]
pub struct TuplePattern {
    pub id: NodeId,
    pub span: Span,
    pub elements: Vec<PatternElement>,
}

/// An element of a tuple pattern. A plain object in TypeScript, used as a key
/// by identity (the checker's `declared`): it has an id here.
#[derive(Clone, Debug)]
pub struct PatternElement(pub P<PatternElementNode>);

#[derive(Debug)]
pub struct PatternElementNode {
    pub id: NodeId,
    pub kind: PatternElementKind,
}

impl PatternElement {
    pub fn new(kind: PatternElementKind) -> PatternElement {
        PatternElement(Rc::new(PatternElementNode { id: fresh_id(), kind }))
    }
    pub fn id(&self) -> NodeId {
        self.0.id
    }
    pub fn kind(&self) -> &PatternElementKind {
        &self.0.kind
    }
}

#[derive(Debug)]
pub enum PatternElementKind {
    Positional { pattern: Pattern },
    /// `binding`: `None` = shorthand (`x:`). `span` covers the element, the
    /// binding last.
    Named { field: Str, binding: Option<Str>, span: Span },
}

// ============================================================================
// Types
// ============================================================================

#[derive(Clone, Debug)]
pub enum Type {
    Primitive(P<PrimitiveType>),
    Pointer(P<PointerType>),
    Indexed(P<IndexedType>),
    Composite(P<CompositeType>),
    ComptimeInt(P<ComptimeIntType>),
    ComptimeFloat(P<ComptimeFloatType>),
    Ref(P<TypeRef>),
    Apply(P<TypeApply>),
    TypeType(P<TypeType>),
    Bound(P<BoundType>),
    Func(P<FuncType>),
    Host(P<HostType>),
    Optional(P<OptionalType>),
}

/// `name` is one of i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 bool: the parser
/// writes no wider one.
#[derive(Debug)]
pub struct PrimitiveType {
    pub id: NodeId,
    pub span: Span,
    pub name: Str,
    /// A bound written in digits (`u32#16`): JavaScript's `parseInt`.
    pub max: Option<f64>,
    /// A bound written as a name or an expression (`u32#n`, `u32#(n + 1)`),
    /// for the checker to compute.
    pub bound: Option<Expr>,
}

/// `*type` or `*mut type`. The flags are `Option` because TypeScript's are
/// optional properties, absent or written: the AST as JSON shows which.
#[derive(Debug)]
pub struct PointerType {
    pub id: NodeId,
    pub span: Span,
    pub pointee: Type,
    pub mutable: Option<bool>,
    pub optional: Option<bool>,
}

/// Index specifiers: framing markers for serialization.
/// `!` = null-terminated, `?` = LEB128 length prefix
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IndexSpecifier {
    Null,
    Prefix,
}

/// The size of a bracket type.
#[derive(Clone, Debug, PartialEq)]
pub enum IndexedSize {
    /// single dimension `[5]T`
    Number(f64),
    /// multi-dimensional packed `[12,16]T`
    Numbers(Vec<f64>),
    /// inferred from literal `[_]T`
    Inferred,
    /// comptime list `[T]`
    Comptime,
    /// a length written as a constant expression, `[n]T`, `[k * 2]T`, in
    /// `length`, for the checker to compute
    Expr,
    /// unknown/slice `[]T` (TypeScript `null`)
    None,
}

/// Bracket types: `[]T`, `[*]T`, `[5]T`, `[12,16]T`, `[!]T`, `[*5!]T`, etc.
#[derive(Debug)]
pub struct IndexedType {
    pub id: NodeId,
    pub span: Span,
    pub element: Type,
    pub size: IndexedSize,
    pub length: Option<Expr>,
    /// framing: `!` and `?` markers
    pub specifiers: Vec<IndexSpecifier>,
    /// true for `[*]T` (thin pointer), false/absent for `[]T` (fat slice)
    pub many_pointer: Option<bool>,
    /// true for `[]mut T`, `[*]mut T`
    pub mutable: Option<bool>,
    /// true for `?[]T`, `?[*]T`
    pub optional: Option<bool>,
}

/// `()` or `(type, type)` or `(name: type, name: type)`. One type without a
/// name in parentheses, `(u32)`, is that type: see `ungrouped_type`.
#[derive(Debug)]
pub struct CompositeType {
    pub id: NodeId,
    pub span: Span,
    pub fields: Vec<P<Field>>,
}

/// A type in parentheses is the type inside, however many there are: `(u32)`
/// is `u32`, as `(x)` is `x` among expressions. A named field, `(v: f64)`,
/// makes a struct. Only the parentheses after `->` and around parameters are a
/// list as well, and those are read as one before the types in them are.
pub fn ungrouped_type(ty: &Type) -> Type {
    let mut ty = ty.clone();
    loop {
        let inner = match &ty {
            Type::Composite(c) if c.fields.len() == 1 && c.fields[0].ident.is_none() && !c.fields[0].comptime => {
                c.fields[0].ty.clone()
            }
            _ => return ty,
        };
        ty = inner;
    }
}

/// Named type reference (uppercase identifier)
#[derive(Debug)]
pub struct TypeRef {
    pub id: NodeId,
    pub span: Span,
    pub name: Str,
}

/// A generic type applied to its arguments: `Vec(u32)`, `Map(K, Vec(V))`
#[derive(Debug)]
pub struct TypeApply {
    pub id: NodeId,
    pub span: Span,
    pub name: Str,
    pub args: Vec<TypeArg>,
}

/// TypeScript: `Type | ValueArg`
#[derive(Clone, Debug)]
pub enum TypeArg {
    Type(Type),
    Value(P<ValueArg>),
}

impl TypeArg {
    pub fn id(&self) -> NodeId {
        match self {
            TypeArg::Type(t) => t.id(),
            TypeArg::Value(v) => v.id,
        }
    }
    pub fn span(&self) -> Span {
        match self {
            TypeArg::Type(t) => t.span(),
            TypeArg::Value(v) => v.span,
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            TypeArg::Type(t) => t.kind(),
            TypeArg::Value(_) => "ValueArg",
        }
    }
}

/// A number given to a value parameter of a generic type: the 8 of `Ring(8, u32)`
#[derive(Debug)]
pub struct ValueArg {
    pub id: NodeId,
    pub span: Span,
    pub value: Expr,
}

/// The keyword `type`, as the type of a comptime parameter
#[derive(Debug)]
pub struct TypeType {
    pub id: NodeId,
    pub span: Span,
}

/// `host`, the right side of `type Canvas = host`: a reference to a value of
/// the host's, opaque to the module (a wasm externref). Each declaration is a
/// type of its own.
#[derive(Debug)]
pub struct HostType {
    pub id: NodeId,
    pub span: Span,
}

/// `?Canvas`: the host type a name stands for, as one that may be null (none,
/// written 0). A plain host type is never null. Its own node, so that a type
/// parameter put in for the name (`?T`) is still made optional.
#[derive(Debug)]
pub struct OptionalType {
    pub id: NodeId,
    pub span: Span,
    pub ty: Type,
}

/// A type the compiler has already evaluated. Never parsed: instantiating a
/// generic puts one wherever a type parameter was named.
#[derive(Debug)]
pub struct BoundType {
    pub id: NodeId,
    pub span: Span,
    /// the type parameter it replaced
    pub name: Str,
    pub ty: Ty,
}

/// Comptime integer: `int(value)`
#[derive(Debug)]
pub struct ComptimeIntType {
    pub id: NodeId,
    pub span: Span,
    pub value: BigInt,
}

/// Comptime float: `float(value)`
#[derive(Debug)]
pub struct ComptimeFloatType {
    pub id: NodeId,
    pub span: Span,
    pub value: f64,
}

/// Function type: `input -> output`
#[derive(Debug)]
pub struct FuncType {
    pub id: NodeId,
    pub span: Span,
    pub input: Type,
    pub output: Type,
}

// ============================================================================
// AST Visitor Pattern
// ============================================================================

/// Visitor for traversing the AST, depth-first and pre-order. Every method
/// returns whether to walk the node's children (TypeScript: returning `false`
/// skips them); the default walks them.
#[allow(unused_variables)]
pub trait Visitor {
    fn visit_module(&mut self, node: &Module) -> bool { true }
    fn visit_import_decl(&mut self, node: &P<ImportDecl>) -> bool { true }
    fn visit_export_decl(&mut self, node: &P<ExportDecl>) -> bool { true }
    fn visit_func_decl(&mut self, node: &P<FuncDecl>) -> bool { true }
    fn visit_type_func_decl(&mut self, node: &P<TypeFuncDecl>) -> bool { true }
    fn visit_type_decl(&mut self, node: &P<TypeDecl>) -> bool { true }
    fn visit_data_decl(&mut self, node: &P<DataDecl>) -> bool { true }
    fn visit_def_decl(&mut self, node: &P<DefDecl>) -> bool { true }
    fn visit_global_decl(&mut self, node: &P<GlobalDecl>) -> bool { true }
    fn visit_memory_decl(&mut self, node: &P<MemoryDecl>) -> bool { true }
    fn visit_test_decl(&mut self, node: &P<TestDecl>) -> bool { true }

    fn visit_let_stmt(&mut self, node: &P<LetStmt>) -> bool { true }
    fn visit_set_stmt(&mut self, node: &P<SetStmt>) -> bool { true }
    fn visit_while_stmt(&mut self, node: &P<WhileStmt>) -> bool { true }
    fn visit_for_stmt(&mut self, node: &P<ForStmt>) -> bool { true }
    fn visit_loop_stmt(&mut self, node: &P<LoopStmt>) -> bool { true }
    fn visit_return_stmt(&mut self, node: &P<ReturnStmt>) -> bool { true }
    fn visit_break_stmt(&mut self, node: &P<BreakStmt>) -> bool { true }
    fn visit_continue_stmt(&mut self, node: &P<ContinueStmt>) -> bool { true }
    fn visit_assignment_stmt(&mut self, node: &P<AssignmentStmt>) -> bool { true }
    fn visit_expression_stmt(&mut self, node: &P<ExpressionStmt>) -> bool { true }
    fn visit_defer_stmt(&mut self, node: &P<DeferStmt>) -> bool { true }

    fn visit_binary_expr(&mut self, node: &P<BinaryExpr>) -> bool { true }
    fn visit_unary_expr(&mut self, node: &P<UnaryExpr>) -> bool { true }
    fn visit_cast_expr(&mut self, node: &P<CastExpr>) -> bool { true }
    fn visit_annotation_expr(&mut self, node: &P<AnnotationExpr>) -> bool { true }
    fn visit_call_expr(&mut self, node: &P<CallExpr>) -> bool { true }
    fn visit_member_expr(&mut self, node: &P<MemberExpr>) -> bool { true }
    fn visit_index_expr(&mut self, node: &P<IndexExpr>) -> bool { true }
    fn visit_slice_expr(&mut self, node: &P<SliceExpr>) -> bool { true }
    fn visit_coalesce_expr(&mut self, node: &P<CoalesceExpr>) -> bool { true }
    fn visit_ident_expr(&mut self, node: &P<IdentExpr>) -> bool { true }
    fn visit_type_expr(&mut self, node: &P<TypeExpr>) -> bool { true }
    fn visit_literal_expr(&mut self, node: &P<LiteralExpr>) -> bool { true }
    fn visit_array_expr(&mut self, node: &P<ArrayExpr>) -> bool { true }
    fn visit_repeat_expr(&mut self, node: &P<RepeatExpr>) -> bool { true }
    fn visit_if_expr(&mut self, node: &P<IfExpr>) -> bool { true }
    fn visit_match_expr(&mut self, node: &P<MatchExpr>) -> bool { true }
    fn visit_tuple_expr(&mut self, node: &P<TupleExpr>) -> bool { true }
    fn visit_group_expr(&mut self, node: &P<GroupExpr>) -> bool { true }
    fn visit_sizeof_expr(&mut self, node: &P<SizeofExpr>) -> bool { true }

    fn visit_block(&mut self, node: &P<Block>) -> bool { true }
    fn visit_arrow_body(&mut self, node: &P<ArrowBody>) -> bool { true }
}

/// Walk the AST starting from a module, calling visitor methods for each node.
pub fn walk_module(module: &Module, visitor: &mut dyn Visitor) {
    if !visitor.visit_module(module) {
        return;
    }
    for decl in &module.decls {
        walk_declaration(decl, visitor);
    }
}

fn walk_export_item(item: &ExportItem, visitor: &mut dyn Visitor) {
    match item {
        ExportItem::Func(d) => {
            if visitor.visit_func_decl(d) {
                walk_func_body(&d.body, visitor);
            }
        }
        ExportItem::TypeFunc(d) => {
            visitor.visit_type_func_decl(d);
        }
        ExportItem::Global(d) => {
            if visitor.visit_global_decl(d) {
                if let Some(value) = &d.value {
                    walk_expr(value, visitor);
                }
            }
        }
        ExportItem::Memory(d) => {
            visitor.visit_memory_decl(d);
        }
    }
}

pub fn walk_declaration(decl: &Declaration, visitor: &mut dyn Visitor) {
    match decl {
        Declaration::Import(d) => {
            visitor.visit_import_decl(d);
        }
        Declaration::Export(d) => {
            if visitor.visit_export_decl(d) {
                walk_export_item(&d.item, visitor);
            }
        }
        Declaration::Func(d) => {
            if visitor.visit_func_decl(d) {
                walk_func_body(&d.body, visitor);
            }
        }
        Declaration::TypeFunc(d) => {
            visitor.visit_type_func_decl(d);
        }
        Declaration::Type(d) => {
            visitor.visit_type_decl(d);
        }
        // TypeScript's walkDeclaration has no case for an EnumDecl.
        Declaration::Enum(_) => {}
        Declaration::Data(d) => {
            if visitor.visit_data_decl(d) {
                walk_expr(&d.value, visitor);
            }
        }
        Declaration::Def(d) => {
            if visitor.visit_def_decl(d) {
                walk_expr(&d.value, visitor);
            }
        }
        Declaration::Global(d) => {
            if visitor.visit_global_decl(d) {
                if let Some(value) = &d.value {
                    walk_expr(value, visitor);
                }
            }
        }
        Declaration::Memory(d) => {
            visitor.visit_memory_decl(d);
        }
        Declaration::Test(d) => {
            visitor.visit_test_decl(d);
        }
    }
}

pub fn walk_func_body(body: &FuncBody, visitor: &mut dyn Visitor) {
    match body {
        FuncBody::Block(block) => {
            if visitor.visit_block(block) {
                for stmt in &block.stmts {
                    walk_statement(stmt, visitor);
                }
            }
        }
        FuncBody::Arrow(arrow) => {
            if visitor.visit_arrow_body(arrow) {
                walk_expr(&arrow.expr, visitor);
            }
        }
    }
}

pub fn walk_statement(stmt: &Statement, visitor: &mut dyn Visitor) {
    match stmt {
        // A nested function: its body is walked as part of the body around it.
        Statement::Func(s) => {
            if visitor.visit_func_decl(s) {
                walk_func_body(&s.body, visitor);
            }
        }
        Statement::TypeFunc(s) => {
            visitor.visit_type_func_decl(s);
        }
        Statement::Let(s) => {
            if visitor.visit_let_stmt(s) {
                if let Some(value) = &s.value {
                    walk_expr(value, visitor);
                }
            }
        }
        Statement::Set(s) => {
            if visitor.visit_set_stmt(s) {
                walk_expr(&s.value, visitor);
            }
        }
        Statement::While(s) => {
            if visitor.visit_while_stmt(s) {
                walk_expr(&s.condition, visitor);
                walk_func_body(&s.body, visitor);
            }
        }
        Statement::For(s) => {
            if visitor.visit_for_stmt(s) {
                walk_expr(&s.iterable, visitor);
                walk_func_body(&s.body, visitor);
            }
        }
        Statement::Loop(s) => {
            if visitor.visit_loop_stmt(s) {
                walk_func_body(&s.body, visitor);
            }
        }
        Statement::Return(s) => {
            if visitor.visit_return_stmt(s) {
                if let Some(value) = &s.value {
                    walk_expr(value, visitor);
                }
                if let Some(when) = &s.when {
                    walk_expr(when, visitor);
                }
            }
        }
        Statement::Break(s) => {
            if visitor.visit_break_stmt(s) {
                if let Some(when) = &s.when {
                    walk_expr(when, visitor);
                }
            }
        }
        Statement::Continue(s) => {
            if visitor.visit_continue_stmt(s) {
                if let Some(when) = &s.when {
                    walk_expr(when, visitor);
                }
            }
        }
        Statement::Assignment(s) => {
            if visitor.visit_assignment_stmt(s) {
                walk_expr(&s.value, visitor);
            }
        }
        Statement::Expression(s) => {
            if visitor.visit_expression_stmt(s) {
                walk_expr(&s.expr, visitor);
            }
        }
        Statement::Defer(s) => {
            if visitor.visit_defer_stmt(s) {
                walk_expr(&s.expr, visitor);
            }
        }
        // TypeScript's walkStatement has no case for an AssertStmt.
        Statement::Assert(_) => {}
    }
}

pub fn walk_expr(expr: &Expr, visitor: &mut dyn Visitor) {
    match expr {
        Expr::Binary(e) => {
            if visitor.visit_binary_expr(e) {
                walk_expr(&e.left, visitor);
                walk_expr(&e.right, visitor);
            }
        }
        Expr::Unary(e) => {
            if visitor.visit_unary_expr(e) {
                walk_expr(&e.operand, visitor);
            }
        }
        Expr::Cast(e) => {
            if visitor.visit_cast_expr(e) {
                walk_expr(&e.expr, visitor);
            }
        }
        Expr::Annotation(e) => {
            if visitor.visit_annotation_expr(e) {
                walk_expr(&e.expr, visitor);
            }
        }
        Expr::Call(e) => {
            if visitor.visit_call_expr(e) {
                walk_expr(&e.callee, visitor);
                for arg in &e.args {
                    // The written value only: a shorthand has none.
                    if let Some(value) = &arg.value {
                        walk_expr(value, visitor);
                    }
                }
            }
        }
        Expr::Member(e) => {
            if visitor.visit_member_expr(e) {
                walk_expr(&e.object, visitor);
            }
        }
        Expr::Index(e) => {
            if visitor.visit_index_expr(e) {
                walk_expr(&e.object, visitor);
                walk_expr(&e.index, visitor);
            }
        }
        Expr::Slice(e) => {
            if visitor.visit_slice_expr(e) {
                walk_expr(&e.object, visitor);
                if let Some(start) = &e.start {
                    walk_expr(start, visitor);
                }
                if let Some(end) = &e.end {
                    walk_expr(end, visitor);
                }
            }
        }
        Expr::Coalesce(e) => {
            if visitor.visit_coalesce_expr(e) {
                walk_expr(&e.expr, visitor);
                walk_expr(&e.fallback, visitor);
            }
        }
        Expr::Ident(e) => {
            visitor.visit_ident_expr(e);
        }
        Expr::Type(e) => {
            // No children to walk: a type is not an expression
            visitor.visit_type_expr(e);
        }
        Expr::Literal(e) => {
            visitor.visit_literal_expr(e);
        }
        Expr::Array(e) => {
            if visitor.visit_array_expr(e) {
                for elem in &e.elements {
                    walk_expr(elem, visitor);
                }
            }
        }
        Expr::Repeat(e) => {
            if visitor.visit_repeat_expr(e) {
                walk_expr(&e.value, visitor);
                walk_expr(&e.count, visitor);
            }
        }
        Expr::If(e) => {
            if visitor.visit_if_expr(e) {
                walk_expr(&e.condition, visitor);
                walk_func_body(&e.then_branch, visitor);
                for elif in &e.elifs {
                    walk_expr(&elif.condition, visitor);
                    walk_func_body(&elif.then_branch, visitor);
                }
                if let Some(else_) = &e.else_ {
                    walk_func_body(else_, visitor);
                }
            }
        }
        Expr::Match(e) => {
            if visitor.visit_match_expr(e) {
                walk_expr(&e.subject, visitor);
                for arm in &e.arms {
                    match &arm.body {
                        ArmBody::Body(body) => walk_func_body(body, visitor),
                        ArmBody::Expr(expr) => walk_expr(expr, visitor),
                    }
                }
            }
        }
        Expr::Tuple(e) => {
            if visitor.visit_tuple_expr(e) {
                for elem in &e.elements {
                    if let Some(value) = &elem.value {
                        walk_expr(value, visitor);
                    }
                }
            }
        }
        Expr::Group(e) => {
            if visitor.visit_group_expr(e) {
                walk_expr(&e.expr, visitor);
            }
        }
        Expr::Sizeof(e) => {
            // No children to walk: a type is not an expression
            visitor.visit_sizeof_expr(e);
        }
        // TypeScript's walkExpr has no case for a SizeofDataExpr.
        Expr::SizeofData(_) => {}
    }
}
