//! The syntax tree. Expressions, types, statements and blocks live in arenas
//! of one `Ast` and are named by typed ids, so later stages key what they
//! learn by id and no tree is ever copied. The parser bounds the tree's depth
//! (`MAX_DEPTH`), so every walk over it may recurse.

use crate::span::Span;

macro_rules! id {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub u32);
        impl $name {
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }
    };
}

id!(ExprId);
id!(TypeId);
id!(StmtId);
id!(BlockId);

#[derive(Clone, Default, Debug)]
pub struct Ast {
    pub decls: Vec<Decl>,
    /// What stands among the declarations and does not read, as in `Block`
    pub broken: Vec<Span>,
    pub exprs: Vec<Expr>,
    pub types: Vec<TypeExpr>,
    pub stmts: Vec<Stmt>,
    pub blocks: Vec<Block>,
}

impl Ast {
    pub fn expr(&self, id: ExprId) -> &Expr {
        &self.exprs[id.index()]
    }
    pub fn ty(&self, id: TypeId) -> &TypeExpr {
        &self.types[id.index()]
    }
    pub fn stmt(&self, id: StmtId) -> &Stmt {
        &self.stmts[id.index()]
    }
    pub fn block(&self, id: BlockId) -> &Block {
        &self.blocks[id.index()]
    }

    /// Whether a call of a generic that writes no types leaves this parameter
    /// out too, which is found in its arguments then: a type and a number
    /// are, and a function that is of the type of another parameter.
    pub fn left_out(&self, sig: &FuncSig, param: &Param) -> bool {
        let found = match param.kind {
            ParamKind::Type { .. } => true,
            ParamKind::Value { ty, .. } => self.func_type(ty).is_none() || self.of_type(sig, param),
        };
        param.comptime && found
    }

    /// Whether a generic type of another parameter is given this one, a
    /// function: `t: Tally(K, hash)`.
    pub fn of_type(&self, sig: &FuncSig, param: &Param) -> bool {
        let given = |name: &Name, other: &Param| match &other.kind {
            ParamKind::Value { ty, .. } if !other.comptime => self.application_given(*ty, &name.text).is_some(),
            _ => false,
        };
        param.name().is_some_and(|name| sig.params.iter().any(|other| given(name, other)))
    }

    /// What the functions of a type take and give, where it is a function's,
    /// written out or by its name.
    pub fn func_type(&self, ty: TypeId) -> Option<(TypeId, TypeId)> {
        let mut declared = self.decls.iter().filter_map(|decl| match &decl.kind {
            DeclKind::Type(of) => Some(of),
            DeclKind::Export { item, .. } => match &item.kind {
                DeclKind::Type(of) => Some(of),
                _ => None,
            },
            _ => None,
        });
        let ty = match &self.ty(ty).kind {
            TypeKind::Named(name) => declared.find(|of| of.name.text == name.text)?.ty,
            _ => ty,
        };
        match self.ty(ty).kind {
            TypeKind::Func { param, result } => Some((param, result)),
            _ => None,
        }
    }

    /// The application in a parameter's type that is given a comptime
    /// function parameter of the same function.
    pub fn application_given(&self, ty: TypeId, func: &str) -> Option<TypeId> {
        match &self.ty(ty).kind {
            TypeKind::Apply { args, .. } => args.iter().any(|arg| self.names_ident(arg, func)).then_some(ty),
            TypeKind::Pointer { to, .. } | TypeKind::ManyPointer { to, .. } => self.application_given(*to, func),
            TypeKind::Optional(of) | TypeKind::Slice { of, .. } | TypeKind::Array { of, .. } => self.application_given(*of, func),
            TypeKind::Composite(fields) => fields.iter().find_map(|field| self.application_given(field.ty, func)),
            _ => None,
        }
    }

    pub fn names_ident(&self, arg: &TypeArg, func: &str) -> bool {
        matches!(arg, TypeArg::Value(e) if matches!(&self.expr(*e).kind, ExprKind::Ident(name) if name.text == func))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    pub text: String,
    pub span: Span,
}

/// A string literal's bytes and where it is written.
#[derive(Clone, Debug)]
pub struct StrLit {
    pub bytes: Vec<u8>,
    pub span: Span,
}

// ---------------------------------------------------------------- declarations

#[derive(Clone, Debug)]
pub struct Decl {
    pub kind: DeclKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum DeclKind {
    Import(ImportDecl),
    /// `export "name"? item`
    Export {
        name: Option<StrLit>,
        item: Box<Decl>,
    },
    Func(FuncDecl),
    /// `func Vec(comptime T: type) -> type => body`
    TypeFunc(TypeFuncDecl),
    Type(TypeDecl),
    Enum(EnumDecl),
    Data(DataDecl),
    Def {
        name: Name,
        value: ExprId,
    },
    Global {
        pattern: Pattern,
        ty: Option<TypeId>,
        value: Option<ExprId>,
    },
    Memory {
        pages: Option<ExprId>,
    },
    Test(TestDecl),
}

#[derive(Clone, Debug)]
pub struct ImportDecl {
    pub module: StrLit,
    pub items: Vec<ImportItem>,
    /// Written with parentheses around its items.
    pub group: bool,
}

#[derive(Clone, Debug)]
pub struct ImportItem {
    /// Where its declaration starts, after the name
    pub at: u32,
    pub name: StrLit,
    pub kind: ImportKind,
    pub span: Span,
}

impl ImportItem {
    /// What is in its quotes, as a name.
    pub fn quoted(&self) -> Name {
        let (text, span) = (String::from_utf8_lossy(&self.name.bytes).into_owned(), self.name.span);
        Name { text, span: Span::new(span.start + 1, span.end - 1) }
    }

    /// The name of a function, which may have none of its own.
    pub fn called(&self, own: &Option<Name>) -> Name {
        own.clone().unwrap_or_else(|| self.quoted())
    }
}

#[derive(Clone, Debug)]
pub enum ImportKind {
    Func {
        name: Option<Name>,
        sig: FuncSig,
    },
    TypeFunc {
        name: Name,
        params: Vec<Param>,
    },
    Global {
        name: Name,
        ty: TypeId,
    },
    Def {
        name: Name,
    },
    Type(TypeDecl),
    /// `"stone"` alone, in parentheses: what the other file exports under
    /// the name, as it declares it
    Name(Name),
}

#[derive(Clone, Debug)]
pub struct FuncSig {
    pub params: Vec<Param>,
    /// `func negate i32 -> i32`: one unnamed input written without parentheses.
    pub plain: bool,
    pub result: Option<TypeId>,
}

#[derive(Clone, Debug)]
pub struct FuncDecl {
    pub inline: bool,
    pub name: Option<Name>,
    pub sig: FuncSig,
    pub body: Body,
}

#[derive(Clone, Debug)]
pub struct TypeFuncDecl {
    pub name: Name,
    pub params: Vec<Param>,
    pub brand: bool,
    pub body: TypeId,
}

#[derive(Clone, Debug)]
pub enum Body {
    Block(BlockId),
    Arrow(ExprId),
}

#[derive(Clone, Debug)]
pub struct Param {
    pub comptime: bool,
    pub kind: ParamKind,
    pub span: Span,
}

impl Param {
    pub fn name(&self) -> Option<&Name> {
        match &self.kind {
            ParamKind::Value { name, .. } => name.as_ref(),
            ParamKind::Type { name, .. } => Some(name),
        }
    }
}

#[derive(Clone, Debug)]
pub enum ParamKind {
    /// `x: T`, or a type alone
    Value { name: Option<Name>, ty: TypeId },
    /// `comptime T: type` or `comptime T: int`; `classes` is empty for `type`.
    /// Near misses (`comptime t: type`, `T: type`) parse to this too, and the
    /// checker says what to write.
    Type { name: Name, classes: Vec<Name> },
}

#[derive(Clone, Debug)]
pub struct TypeDecl {
    pub name: Name,
    pub brand: bool,
    pub extern_layout: bool,
    pub ty: TypeId,
}

#[derive(Clone, Debug)]
pub struct EnumDecl {
    pub name: Name,
    pub variants: Vec<EnumVariant>,
}

#[derive(Clone, Debug)]
pub struct EnumVariant {
    pub name: Name,
    pub fields: Vec<Field>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct DataDecl {
    pub name: Name,
    pub ty: Option<TypeId>,
    pub place: Option<ExprId>,
    pub value: ExprId,
}

#[derive(Clone, Debug)]
pub struct TestDecl {
    pub name: StrLit,
    pub items: Vec<StmtId>,
    /// As in `Block`
    pub broken: Vec<Span>,
}

// ----------------------------------------------------------------------- types

#[derive(Clone, Debug)]
pub struct TypeExpr {
    pub kind: TypeKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum TypeKind {
    /// `u32`, `bool`, `f64`, also `u32#6`
    Prim {
        name: Name,
        bound: Option<Bound>,
    },
    Named(Name),
    /// `Vec(u32)`, `Ring(8, u32)`
    Apply {
        name: Name,
        args: Vec<TypeArg>,
    },
    Optional(TypeId),
    Pointer {
        mutable: bool,
        to: TypeId,
    },
    ManyPointer {
        mutable: bool,
        to: TypeId,
    },
    Slice {
        mutable: bool,
        of: TypeId,
    },
    /// `[N]T`, `[!]T`. `mut_after` is the near miss `[N]mut T`.
    Array {
        len: ArrayLen,
        mut_after: bool,
        of: TypeId,
    },
    /// `(...)`: a struct, a tuple, no value, or one type in parentheses
    Composite(Vec<Field>),
    Func {
        param: TypeId,
        result: TypeId,
    },
}

#[derive(Clone, Debug)]
pub enum Bound {
    Number(ExprId),
    Name(Name),
    Expr(ExprId),
}

#[derive(Clone, Debug)]
pub enum ArrayLen {
    Expr(ExprId),
    NullTerminated,
}

#[derive(Clone, Debug)]
pub enum TypeArg {
    Type(TypeId),
    Value(ExprId),
}

#[derive(Clone, Debug)]
pub struct Field {
    pub name: Option<Name>,
    pub ty: TypeId,
}

// ------------------------------------------------------------------ statements

#[derive(Clone, Debug)]
pub struct Block {
    pub stmts: Vec<StmtId>,
    /// What stands among the statements and does not read: only in the tree
    /// an editor asks for of a text with a syntax error (`parser::read`)
    pub broken: Vec<Span>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    /// A function in a body, or a declaration of a test
    Item(Box<Decl>),
    Let {
        pattern: Pattern,
        ty: Option<TypeId>,
        value: Option<ExprId>,
    },
    While {
        cond: Cond,
        body: BlockId,
    },
    For {
        index: Option<ForName>,
        value: ForName,
        iter: ExprId,
        body: BlockId,
    },
    Loop {
        label: Option<Name>,
        body: BlockId,
    },
    Do {
        label: Option<Name>,
        body: BlockId,
    },
    Return {
        value: Option<ExprId>,
        when: Option<ExprId>,
    },
    Break {
        label: Option<Name>,
        when: Option<ExprId>,
    },
    Continue {
        label: Option<Name>,
        when: Option<ExprId>,
    },
    Defer(ExprId),
    Assert(ExprId),
    /// `(a, b) = v`
    PatternAssign {
        pattern: Pattern,
        value: ExprId,
    },
    Assign {
        target: ExprId,
        op: AssignOp,
        value: ExprId,
    },
    Expr(ExprId),
}

#[derive(Clone, Debug)]
pub struct ForName {
    /// None for `_`
    pub name: Option<Name>,
    pub by_ref: bool,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssignOp {
    Set,
    Op(BinOp),
}

/// A condition of an `if`, an `elif` or a `while`.
#[derive(Clone, Debug)]
pub enum Cond {
    Expr(ExprId),
    /// `at`: where its `let` is written
    Let {
        at: u32,
        pattern: LetPattern,
        value: ExprId,
    },
}

#[derive(Clone, Debug)]
pub struct Pattern {
    pub kind: PatternKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum PatternKind {
    Name(Name),
    Discard,
    Tuple(Vec<PatternElem>),
}

#[derive(Clone, Debug)]
pub enum PatternElem {
    /// `x:` binds `x`; `x: px` binds `px`; `x: _` binds nothing
    Named {
        field: Name,
        binding: Option<Name>,
    },
    Positional(Pattern),
}

#[derive(Clone, Debug)]
pub struct LetPattern {
    pub kind: LetPatternKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum LetPatternKind {
    Constructor {
        name: Name,
        elems: Vec<LetPatternElem>,
    },
    Variant(Name),
    /// A name, or None for `_`
    Binding(Option<Name>),
}

#[derive(Clone, Debug)]
pub enum LetPatternElem {
    Named { field: Name, binding: Option<Name> },
    Positional(Option<Name>),
}

// ----------------------------------------------------------------- expressions

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    /// An integer as written: its digits without sign or radix prefix.
    Int {
        negative: bool,
        radix: u32,
        digits: String,
    },
    /// A float as written, sign included.
    Float(String),
    Str(Vec<u8>),
    Codepoint(u32),
    Bool(bool),
    None,
    Ident(Name),
    /// A capitalised name alone: a unit variant, or a type read by its place
    TypeName(Name),
    Unit,
    Paren(ExprId),
    /// `(a, b)`, `(x: 1, y: 2)`, `(x:, y:)`
    Tuple(Vec<Arg>),
    Array(Vec<ExprId>),
    Repeat {
        value: ExprId,
        count: ExprId,
    },
    Sizeof(TypeId),
    /// A type where an argument stands: `head([]u8, xs)`
    Type(TypeId),
    Unary {
        op: UnOp,
        operand: ExprId,
    },
    Binary {
        op: BinOp,
        lhs: ExprId,
        rhs: ExprId,
    },
    Cast {
        expr: ExprId,
        how: Conversion,
        ty: TypeId,
    },
    /// `42:i64`
    Annotation {
        expr: ExprId,
        ty: TypeId,
    },
    Call {
        callee: ExprId,
        args: Vec<Arg>,
    },
    Field {
        expr: ExprId,
        name: Name,
    },
    TupleIndex {
        expr: ExprId,
        index: Name,
    },
    Deref(ExprId),
    /// `bytes.u32`
    Pun {
        expr: ExprId,
        prim: Name,
    },
    Index {
        expr: ExprId,
        index: ExprId,
    },
    Range {
        expr: ExprId,
        from: Option<ExprId>,
        to: Option<ExprId>,
    },
    If {
        branches: Vec<IfBranch>,
        else_block: Option<BlockId>,
    },
}

#[derive(Clone, Debug)]
pub struct IfBranch {
    /// Where its `if` or `elif` is written
    pub at: u32,
    pub cond: Cond,
    pub block: BlockId,
}

#[derive(Clone, Debug)]
pub struct Arg {
    pub name: Option<Name>,
    /// None for the shorthand `x:`
    pub value: Option<ExprId>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Complement,
    Not,
    Ref,
    Mut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conversion {
    As,
    To,
    Asbits,
    Within,
}

impl Conversion {
    pub fn text(self) -> &'static str {
        match self {
            Conversion::As => "as",
            Conversion::To => "to",
            Conversion::Asbits => "asbits",
            Conversion::Within => "within",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    BitAnd,
    BitOr,
    BitXor,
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
    And,
    Or,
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
            BinOp::BitAnd => "&",
            BinOp::BitOr => "|",
            BinOp::BitXor => "^",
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
            BinOp::And => "&&",
            BinOp::Or => "||",
            BinOp::Coalesce => "??",
        }
    }

    pub fn is_comparison(self) -> bool {
        matches!(self, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge)
    }

    /// Whether what it gives is a bool, whatever it is of.
    pub fn is_test(self) -> bool {
        self.is_comparison() || matches!(self, BinOp::And | BinOp::Or)
    }
}
