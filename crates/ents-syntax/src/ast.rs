//! Typed views of the syntax tree: one type per kind of node, with
//! accessors for its parts. Later passes read the tree only through these.

use crate::kind::{SyntaxKind, SyntaxKind::*, SyntaxNode, SyntaxToken};

pub trait AstNode: Sized {
    fn can_cast(kind: SyntaxKind) -> bool;
    fn cast(node: SyntaxNode) -> Option<Self>;
    fn syntax(&self) -> &SyntaxNode;
}

macro_rules! nodes {
    ($($name:ident = $kind:ident,)*) => {$(
        #[derive(Clone, Debug, PartialEq, Eq, Hash)]
        pub struct $name(SyntaxNode);
        impl AstNode for $name {
            fn can_cast(kind: SyntaxKind) -> bool { kind == $kind }
            fn cast(node: SyntaxNode) -> Option<Self> {
                (node.kind() == $kind).then(|| $name(node))
            }
            fn syntax(&self) -> &SyntaxNode { &self.0 }
        }
    )*};
}

macro_rules! unions {
    ($($name:ident { $($variant:ident),* $(,)? })*) => {$(
        #[derive(Clone, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($variant($variant)),* }
        impl AstNode for $name {
            fn can_cast(kind: SyntaxKind) -> bool { $($variant::can_cast(kind))||* }
            fn cast(node: SyntaxNode) -> Option<Self> {
                $(if $variant::can_cast(node.kind()) { return $variant::cast(node).map($name::$variant); })*
                None
            }
            fn syntax(&self) -> &SyntaxNode {
                match self { $($name::$variant(n) => n.syntax()),* }
            }
        }
    )*};
}

nodes! {
    SourceFile = SOURCE_FILE,
    ImportDecl = IMPORT_DECL,
    ImportItem = IMPORT_ITEM,
    ExportDecl = EXPORT_DECL,
    FuncDecl = FUNC_DECL,
    TypeFuncDecl = TYPE_FUNC_DECL,
    TypeDecl = TYPE_DECL,
    EnumDecl = ENUM_DECL,
    EnumVariant = ENUM_VARIANT,
    DefDecl = DEF_DECL,
    DataDecl = DATA_DECL,
    GlobalDecl = GLOBAL_DECL,
    MemoryDecl = MEMORY_DECL,
    TestDecl = TEST_DECL,
    TestBody = TEST_BODY,
    Name = NAME,
    ParamList = PARAM_LIST,
    Param = PARAM,
    RetType = RET_TYPE,
    TypeAnnot = TYPE_ANNOT,
    Block = BLOCK,
    ArrowBody = ARROW_BODY,

    PrimitiveType = PRIMITIVE_TYPE,
    NamedType = NAMED_TYPE,
    RangedType = RANGED_TYPE,
    PointerType = POINTER_TYPE,
    ManyPointerType = MANY_POINTER_TYPE,
    SliceType = SLICE_TYPE,
    OptionalType = OPTIONAL_TYPE,
    ArrayType = ARRAY_TYPE,
    ArrayDims = ARRAY_DIMS,
    TupleType = TUPLE_TYPE,
    Field = FIELD,
    FuncType = FUNC_TYPE,
    ComptimeType = COMPTIME_TYPE,
    HostType = HOST_TYPE,
    TypeApply = TYPE_APPLY,
    TypeArg = TYPE_ARG,
    BoundaryType = BOUNDARY_TYPE,

    LetStmt = LET_STMT,
    SetStmt = SET_STMT,
    AssignStmt = ASSIGN_STMT,
    WhileStmt = WHILE_STMT,
    ForStmt = FOR_STMT,
    ForBinding = FOR_BINDING,
    LoopStmt = LOOP_STMT,
    ReturnStmt = RETURN_STMT,
    BreakStmt = BREAK_STMT,
    ContinueStmt = CONTINUE_STMT,
    WhenClause = WHEN_CLAUSE,
    DeferStmt = DEFER_STMT,
    AssertStmt = ASSERT_STMT,
    ExprStmt = EXPR_STMT,

    IdentPat = IDENT_PAT,
    TuplePat = TUPLE_PAT,
    FieldPat = FIELD_PAT,
    MultiPat = MULTI_PAT,
    VariantPat = VARIANT_PAT,
    LiteralPat = LITERAL_PAT,
    WildcardPat = WILDCARD_PAT,

    Literal = LITERAL,
    NameRef = NAME_REF,
    TypeNameRef = TYPE_NAME_REF,
    PrefixExpr = PREFIX_EXPR,
    BinExpr = BIN_EXPR,
    CastExpr = CAST_EXPR,
    AnnotExpr = ANNOT_EXPR,
    CallExpr = CALL_EXPR,
    ArgList = ARG_LIST,
    Arg = ARG,
    MemberExpr = MEMBER_EXPR,
    IndexExpr = INDEX_EXPR,
    RangeIndexExpr = RANGE_INDEX_EXPR,
    ParenExpr = PAREN_EXPR,
    TupleExpr = TUPLE_EXPR,
    ArrayExpr = ARRAY_EXPR,
    RepeatExpr = REPEAT_EXPR,
    IfExpr = IF_EXPR,
    ElifBranch = ELIF_BRANCH,
    ElseBranch = ELSE_BRANCH,
    LetCond = LET_COND,
    MatchExpr = MATCH_EXPR,
    MatchArm = MATCH_ARM,
    SizeofExpr = SIZEOF_EXPR,
    TemplateExpr = TEMPLATE_EXPR,
    TypeExpr = TYPE_EXPR,
}

unions! {
    Decl { ImportDecl, ExportDecl, FuncDecl, TypeFuncDecl, TypeDecl, EnumDecl, DefDecl, DataDecl, GlobalDecl, MemoryDecl, TestDecl }
    Type {
        PrimitiveType, NamedType, RangedType, PointerType, ManyPointerType, SliceType, OptionalType, ArrayType,
        TupleType, FuncType, ComptimeType, HostType, TypeApply, BoundaryType,
    }
    Stmt {
        FuncDecl, LetStmt, SetStmt, AssignStmt, WhileStmt, ForStmt, LoopStmt, ReturnStmt, BreakStmt, ContinueStmt,
        DeferStmt, AssertStmt, ExprStmt,
    }
    Pat { IdentPat, TuplePat, FieldPat, MultiPat, VariantPat, LiteralPat, WildcardPat }
    Expr {
        Literal, NameRef, TypeNameRef, PrefixExpr, BinExpr, CastExpr, AnnotExpr, CallExpr, MemberExpr, IndexExpr,
        RangeIndexExpr, ParenExpr, TupleExpr, ArrayExpr, RepeatExpr, IfExpr, MatchExpr, SizeofExpr, TemplateExpr, TypeExpr,
        FuncType,
    }
    Body { Block, ArrowBody }
    TestItem {
        ImportDecl, DefDecl, DataDecl, FuncDecl, TestDecl, LetStmt, SetStmt, AssignStmt, WhileStmt, ForStmt, LoopStmt,
        ReturnStmt, BreakStmt, ContinueStmt, DeferStmt, AssertStmt, ExprStmt,
    }
    Cond { LetCond, Literal, NameRef, TypeNameRef, PrefixExpr, BinExpr, CastExpr, AnnotExpr, CallExpr, MemberExpr, IndexExpr,
        RangeIndexExpr, ParenExpr, TupleExpr, ArrayExpr, RepeatExpr, IfExpr, MatchExpr, SizeofExpr, TemplateExpr, TypeExpr }
}

fn child<N: AstNode>(parent: &SyntaxNode) -> Option<N> {
    parent.children().find_map(N::cast)
}

fn children<N: AstNode>(parent: &SyntaxNode) -> impl Iterator<Item = N> {
    parent.children().filter_map(N::cast)
}

fn nth_child<N: AstNode>(parent: &SyntaxNode, n: usize) -> Option<N> {
    parent.children().filter_map(N::cast).nth(n)
}

fn token(parent: &SyntaxNode, kind: SyntaxKind) -> Option<SyntaxToken> {
    parent.children_with_tokens().filter_map(|e| e.into_token()).find(|t| t.kind() == kind)
}

/// The first token of the node that is not trivia
fn first_token(parent: &SyntaxNode) -> Option<SyntaxToken> {
    parent.children_with_tokens().filter_map(|e| e.into_token()).find(|t| !t.kind().is_trivia())
}

impl SourceFile {
    pub fn decls(&self) -> impl Iterator<Item = Decl> {
        children(&self.0)
    }
    /// What a file parsed from another rule holds
    pub fn expr(&self) -> Option<Expr> {
        child(&self.0)
    }
    pub fn ty(&self) -> Option<Type> {
        child(&self.0)
    }
}

impl Name {
    pub fn token(&self) -> Option<SyntaxToken> {
        first_token(&self.0)
    }
    pub fn text(&self) -> String {
        self.token().map(|t| t.text().to_string()).unwrap_or_default()
    }
}

impl FuncDecl {
    pub fn name(&self) -> Option<Name> {
        child(&self.0)
    }
    pub fn is_inline(&self) -> bool {
        token(&self.0, INLINE_KW).is_some()
    }
    pub fn params(&self) -> Option<ParamList> {
        child(&self.0)
    }
    pub fn ret_type(&self) -> Option<Type> {
        child::<RetType>(&self.0).and_then(|r| child(&r.0))
    }
    pub fn body(&self) -> Option<Body> {
        child(&self.0)
    }
}

impl ParamList {
    pub fn params(&self) -> impl Iterator<Item = Param> {
        children(&self.0)
    }
}

impl Param {
    pub fn is_comptime(&self) -> bool {
        token(&self.0, COMPTIME_KW).is_some()
    }
    pub fn name(&self) -> Option<Name> {
        child(&self.0)
    }
    pub fn ty(&self) -> Option<Type> {
        child(&self.0)
    }
    /// `T: type`: the parameter is a type
    pub fn is_type_param(&self) -> bool {
        token(&self.0, TYPE_KW).is_some()
    }
}

impl TypeAnnot {
    pub fn ty(&self) -> Option<Type> {
        child(&self.0)
    }
}

impl Block {
    pub fn stmts(&self) -> impl Iterator<Item = Stmt> {
        children(&self.0)
    }
    pub fn r_brace(&self) -> Option<SyntaxToken> {
        token(&self.0, R_BRACE)
    }
}

impl ArrowBody {
    pub fn expr(&self) -> Option<Expr> {
        child(&self.0)
    }
}

impl TestDecl {
    pub fn name_token(&self) -> Option<SyntaxToken> {
        token(&self.0, STRING)
    }
    pub fn body(&self) -> Option<TestBody> {
        child(&self.0)
    }
}

impl TestBody {
    pub fn items(&self) -> impl Iterator<Item = TestItem> {
        children(&self.0)
    }
}

impl DefDecl {
    pub fn name(&self) -> Option<Name> {
        child(&self.0)
    }
    pub fn ty(&self) -> Option<Type> {
        child::<TypeAnnot>(&self.0).and_then(|a| a.ty())
    }
    pub fn value(&self) -> Option<Expr> {
        child(&self.0)
    }
}

impl DataDecl {
    pub fn name(&self) -> Option<Name> {
        child(&self.0)
    }
    pub fn ty(&self) -> Option<Type> {
        child::<TypeAnnot>(&self.0).and_then(|a| a.ty())
    }
    pub fn value(&self) -> Option<Expr> {
        child(&self.0)
    }
}

impl GlobalDecl {
    pub fn pat(&self) -> Option<Pat> {
        child(&self.0)
    }
    pub fn ty(&self) -> Option<Type> {
        child::<TypeAnnot>(&self.0).and_then(|a| a.ty())
    }
    pub fn value(&self) -> Option<Expr> {
        child(&self.0)
    }
}

impl ExportDecl {
    pub fn name_token(&self) -> Option<SyntaxToken> {
        token(&self.0, STRING)
    }
    pub fn func(&self) -> Option<FuncDecl> {
        child(&self.0)
    }
    pub fn global(&self) -> Option<GlobalDecl> {
        child(&self.0)
    }
    pub fn memory(&self) -> Option<MemoryDecl> {
        child(&self.0)
    }
}

impl MemoryDecl {
    pub fn numbers(&self) -> Vec<SyntaxToken> {
        self.0.children_with_tokens().filter_map(|e| e.into_token()).filter(|t| t.kind() == INT_NUMBER).collect()
    }
}

impl TypeDecl {
    pub fn name(&self) -> Option<Name> {
        child(&self.0)
    }
    pub fn ty(&self) -> Option<Type> {
        child(&self.0)
    }
}

impl LetStmt {
    pub fn pat(&self) -> Option<Pat> {
        child(&self.0)
    }
    pub fn ty(&self) -> Option<Type> {
        child::<TypeAnnot>(&self.0).and_then(|a| a.ty())
    }
    pub fn value(&self) -> Option<Expr> {
        child(&self.0)
    }
}

impl SetStmt {
    pub fn pat(&self) -> Option<Pat> {
        child(&self.0)
    }
    pub fn value(&self) -> Option<Expr> {
        child(&self.0)
    }
}

impl MultiPat {
    pub fn names(&self) -> impl Iterator<Item = Name> {
        children(&self.0)
    }
}

impl IdentPat {
    pub fn name(&self) -> Option<Name> {
        child(&self.0)
    }
}

impl TuplePat {
    pub fn pats(&self) -> impl Iterator<Item = Pat> {
        children(&self.0)
    }
}

impl FieldPat {
    pub fn field(&self) -> Option<Name> {
        child(&self.0)
    }
    pub fn pat(&self) -> Option<Pat> {
        child(&self.0)
    }
}

impl AssignStmt {
    pub fn lhs(&self) -> Option<Expr> {
        nth_child(&self.0, 0)
    }
    pub fn rhs(&self) -> Option<Expr> {
        nth_child(&self.0, 1)
    }
    pub fn op(&self) -> Option<SyntaxToken> {
        self.0.children_with_tokens().filter_map(|e| e.into_token()).find(|t| t.kind().is_assign_op())
    }
}

impl WhileStmt {
    pub fn cond(&self) -> Option<Expr> {
        child(&self.0)
    }
    pub fn body(&self) -> Option<Body> {
        child(&self.0)
    }
}

impl ForStmt {
    pub fn binding(&self) -> Option<ForBinding> {
        child(&self.0)
    }
    pub fn iterable(&self) -> Option<Expr> {
        child(&self.0)
    }
    pub fn body(&self) -> Option<Body> {
        child(&self.0)
    }
}

impl ForBinding {
    pub fn names(&self) -> impl Iterator<Item = Name> {
        children(&self.0)
    }
}

impl LoopStmt {
    pub fn body(&self) -> Option<Body> {
        child(&self.0)
    }
}

impl ReturnStmt {
    pub fn value(&self) -> Option<Expr> {
        child(&self.0)
    }
    pub fn when(&self) -> Option<Expr> {
        child::<WhenClause>(&self.0).and_then(|w| child(&w.0))
    }
}

impl BreakStmt {
    pub fn when(&self) -> Option<Expr> {
        child::<WhenClause>(&self.0).and_then(|w| child(&w.0))
    }
}

impl ContinueStmt {
    pub fn when(&self) -> Option<Expr> {
        child::<WhenClause>(&self.0).and_then(|w| child(&w.0))
    }
}

impl DeferStmt {
    pub fn expr(&self) -> Option<Expr> {
        child(&self.0)
    }
}

impl AssertStmt {
    pub fn expr(&self) -> Option<Expr> {
        child(&self.0)
    }
}

impl ExprStmt {
    pub fn expr(&self) -> Option<Expr> {
        child(&self.0)
    }
}

impl Literal {
    pub fn token(&self) -> Option<SyntaxToken> {
        first_token(&self.0)
    }
}

impl NameRef {
    pub fn token(&self) -> Option<SyntaxToken> {
        first_token(&self.0)
    }
    pub fn text(&self) -> String {
        self.token().map(|t| t.text().to_string()).unwrap_or_default()
    }
}

impl TypeNameRef {
    pub fn text(&self) -> String {
        first_token(&self.0).map(|t| t.text().to_string()).unwrap_or_default()
    }
}

impl PrefixExpr {
    pub fn op(&self) -> Option<SyntaxToken> {
        first_token(&self.0)
    }
    pub fn operand(&self) -> Option<Expr> {
        child(&self.0)
    }
}

impl BinExpr {
    pub fn lhs(&self) -> Option<Expr> {
        nth_child(&self.0, 0)
    }
    pub fn rhs(&self) -> Option<Expr> {
        nth_child(&self.0, 1)
    }
    /// The operator: the first token that is not trivia between the operands
    pub fn op(&self) -> Option<SyntaxToken> {
        self.0.children_with_tokens().filter_map(|e| e.into_token()).find(|t| !t.kind().is_trivia())
    }
}

impl CastExpr {
    pub fn expr(&self) -> Option<Expr> {
        child(&self.0)
    }
    pub fn ty(&self) -> Option<Type> {
        child(&self.0)
    }
}

impl AnnotExpr {
    pub fn expr(&self) -> Option<Expr> {
        child(&self.0)
    }
    pub fn ty(&self) -> Option<Type> {
        child(&self.0)
    }
}

impl CallExpr {
    pub fn callee(&self) -> Option<Expr> {
        child(&self.0)
    }
    pub fn args(&self) -> Vec<Arg> {
        child::<ArgList>(&self.0).map(|l| children(&l.0).collect()).unwrap_or_default()
    }
}

impl Arg {
    pub fn name(&self) -> Option<Name> {
        child(&self.0)
    }
    pub fn value(&self) -> Option<Expr> {
        child(&self.0)
    }
}

impl MemberExpr {
    pub fn base(&self) -> Option<Expr> {
        child(&self.0)
    }
    /// The token after the dot: a name, a number or `*`
    pub fn member(&self) -> Option<SyntaxToken> {
        let mut after_dot = false;
        for t in self.0.children_with_tokens().filter_map(|e| e.into_token()) {
            if after_dot && !t.kind().is_trivia() {
                return Some(t);
            }
            after_dot |= t.kind() == DOT;
        }
        None
    }
}

impl IndexExpr {
    pub fn base(&self) -> Option<Expr> {
        nth_child(&self.0, 0)
    }
    pub fn index(&self) -> Option<Expr> {
        nth_child(&self.0, 1)
    }
}

impl ParenExpr {
    pub fn expr(&self) -> Option<Expr> {
        child::<Arg>(&self.0).and_then(|a| a.value())
    }
}

impl TupleExpr {
    pub fn args(&self) -> impl Iterator<Item = Arg> {
        children(&self.0)
    }
}

impl ArrayExpr {
    pub fn elems(&self) -> impl Iterator<Item = Expr> {
        children(&self.0)
    }
}

impl RepeatExpr {
    pub fn value(&self) -> Option<Expr> {
        nth_child(&self.0, 0)
    }
    pub fn count(&self) -> Option<Expr> {
        nth_child(&self.0, 1)
    }
}

impl IfExpr {
    pub fn cond(&self) -> Option<Cond> {
        child(&self.0)
    }
    pub fn body(&self) -> Option<Body> {
        child(&self.0)
    }
    pub fn elifs(&self) -> impl Iterator<Item = ElifBranch> {
        children(&self.0)
    }
    pub fn else_body(&self) -> Option<Body> {
        child::<ElseBranch>(&self.0).and_then(|e| child(&e.0))
    }
}

impl ElifBranch {
    pub fn cond(&self) -> Option<Cond> {
        child(&self.0)
    }
    pub fn body(&self) -> Option<Body> {
        child(&self.0)
    }
}

impl SizeofExpr {
    pub fn ty(&self) -> Option<Type> {
        child(&self.0)
    }
}

impl TypeExpr {
    pub fn ty(&self) -> Option<Type> {
        child(&self.0)
    }
}

impl PrimitiveType {
    pub fn text(&self) -> String {
        first_token(&self.0).map(|t| t.text().to_string()).unwrap_or_default()
    }
}

impl NamedType {
    pub fn text(&self) -> String {
        first_token(&self.0).map(|t| t.text().to_string()).unwrap_or_default()
    }
}

impl TupleType {
    pub fn fields(&self) -> impl Iterator<Item = Field> {
        children(&self.0)
    }
}

impl Field {
    pub fn name(&self) -> Option<Name> {
        child(&self.0)
    }
    pub fn ty(&self) -> Option<Type> {
        child(&self.0)
    }
}

impl FuncType {
    pub fn param(&self) -> Option<SyntaxNode> {
        self.0.children().next()
    }
    pub fn result(&self) -> Option<Type> {
        nth_child(&self.0, 1).or_else(|| nth_child::<Type>(&self.0, 0).filter(|_| self.0.children().count() == 2))
    }
}
