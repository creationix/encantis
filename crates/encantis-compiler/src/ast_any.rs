//! Any node of the AST, for the code that TypeScript writes over
//! `node: unknown`: walkers that go through every property of every object
//! (`typeUses`, `fieldNames`, `signatureLengths`, `literalMarks`,
//! `annotationsIn`, `holdsNode`, `unknownNames`, `exitsIn`, `nestedDeclsIn`,
//! `applicationsOutside`, `instanceNodes`, ...) and the copy an instance of a
//! generic is made from (`cloneAst`, checker.ts:13993).
//!
//! `AnyNode::entries()` gives a node's children as TypeScript's
//! `Object.entries(node)` meets them: under the name of the property that
//! holds them (camelCase, as in TypeScript: `"thenBranch"`, `"type"`), in the
//! order the parser makes the properties (`encantis-actions.ts`), the
//! elements of an array one after the other under the array's name. What is
//! no object is left out (a name, a number, an operator), and so is what no
//! walker finds anything in: a `span` or `identSpan`, a literal's `value`,
//! the `{ kind: 'null' }` of a specifier, the resolved type of a `BoundType`.
//!
//! The plain objects of TypeScript that are no nodes of their own here have
//! variants all the same, since the walkers go through them: a member access
//! (`MemberExpr.member`, key `"member"`), a part of a match pattern.

use std::cell::Cell;
use crate::hash::HashSet;
use std::rc::Rc;

use crate::ast::*;

macro_rules! any_node {
    ($($name:ident),* $(,)?) => {
        /// A node of any kind, shared with the tree it is of.
        #[derive(Clone, Debug)]
        pub enum AnyNode {
            /// A TypeScript array of nodes, where one is given as `node: unknown`
            List(Vec<AnyNode>),
            $($name(P<$name>),)*
            /// A pattern of a match arm or an if let: kind `constructor`,
            /// `tuple`, `variant`, `binding`, `literal` or `wildcard`
            MatchPattern(MatchPattern),
            /// A part of one: kind `named`, `namedShort` or `positional`
            MatchPatternElement(MatchPatternElement),
            /// An element of a tuple pattern: kind `positional` or `named`
            PatternElement(PatternElement),
            /// `MemberExpr.member`: kind `field`, `index`, `deref` or `type`
            MemberAccess(MemberAccess),
        }

        impl AnyNode {
            /// The node's `kind` in TypeScript. `"Array"` for a list.
            pub fn kind(&self) -> &'static str {
                match self {
                    AnyNode::List(_) => "Array",
                    $(AnyNode::$name(_) => stringify!($name),)*
                    AnyNode::MatchPattern(p) => match p.kind() {
                        MatchPatternKind::Constructor { .. } => "constructor",
                        MatchPatternKind::Tuple { .. } => "tuple",
                        MatchPatternKind::Variant { .. } => "variant",
                        MatchPatternKind::Binding { .. } => "binding",
                        MatchPatternKind::Literal { .. } => "literal",
                        MatchPatternKind::Wildcard => "wildcard",
                    },
                    AnyNode::MatchPatternElement(e) => match e {
                        MatchPatternElement::Named { .. } => "named",
                        MatchPatternElement::NamedShort { .. } => "namedShort",
                        MatchPatternElement::Positional { .. } => "positional",
                    },
                    AnyNode::PatternElement(e) => match e.kind() {
                        PatternElementKind::Positional { .. } => "positional",
                        PatternElementKind::Named { .. } => "named",
                    },
                    AnyNode::MemberAccess(m) => match m {
                        MemberAccess::Field { .. } => "field",
                        MemberAccess::Index { .. } => "index",
                        MemberAccess::Deref => "deref",
                        MemberAccess::Type { .. } => "type",
                    },
                }
            }

            /// The node's identity. None for a list, a member access and a
            /// part of a match pattern, which have none.
            pub fn id(&self) -> Option<NodeId> {
                match self {
                    $(AnyNode::$name(n) => Some(n.id),)*
                    AnyNode::MatchPattern(p) => Some(p.id()),
                    AnyNode::PatternElement(e) => Some(e.id()),
                    AnyNode::List(_) | AnyNode::MatchPatternElement(_) | AnyNode::MemberAccess(_) => None,
                }
            }

            /// The node's `span`, where TypeScript's object has one.
            pub fn span(&self) -> Option<Span> {
                match self {
                    $(AnyNode::$name(n) => Some(n.span),)*
                    AnyNode::MatchPattern(p) => match p.kind() {
                        MatchPatternKind::Constructor { span, .. } | MatchPatternKind::Variant { span, .. } | MatchPatternKind::Binding { span, .. } => Some(*span),
                        _ => None,
                    },
                    AnyNode::MatchPatternElement(e) => match e {
                        MatchPatternElement::Named { span, .. } | MatchPatternElement::NamedShort { span, .. } => Some(*span),
                        MatchPatternElement::Positional { .. } => None,
                    },
                    AnyNode::PatternElement(e) => match e.kind() {
                        PatternElementKind::Named { span, .. } => Some(*span),
                        PatternElementKind::Positional { .. } => None,
                    },
                    AnyNode::List(_) | AnyNode::MemberAccess(_) => None,
                }
            }
        }

        $(impl From<&P<$name>> for AnyNode {
            fn from(n: &P<$name>) -> AnyNode {
                AnyNode::$name(n.clone())
            }
        })*
    };
}

any_node!(
    // declarations
    ImportDecl, ImportItem, ImportFunc, ImportTypeFunc, ImportGlobal, ExportDecl, FuncDecl, TypeFuncDecl, FuncSignature, Field, Block, ArrowBody,
    TypeDecl, EnumDecl, EnumVariant, DefDecl, DataDecl, GlobalDecl, MemoryDecl, TestDecl,
    // statements
    AssertStmt, LetStmt, SetStmt, WhileStmt, ForStmt, ForBinding, LoopStmt, ReturnStmt, BreakStmt, DeferStmt, ContinueStmt, AssignmentStmt,
    ExpressionStmt,
    // expressions
    BinaryExpr, UnaryExpr, CastExpr, AnnotationExpr, CallExpr, TypeExpr, Arg, MemberExpr, SliceExpr, IndexExpr, CoalesceExpr, IdentExpr,
    LiteralExpr, ArrayExpr, RepeatExpr, IfExpr, ElifBranch, MatchExpr, MatchArm, TupleExpr, GroupExpr, SizeofExpr, SizeofDataExpr,
    // patterns
    IdentPattern, TuplePattern,
    // types
    PrimitiveType, PointerType, IndexedType, CompositeType, TypeRef, TypeApply, ValueArg, TypeType, HostType, OptionalType, BoundType,
    ComptimeIntType, ComptimeFloatType, FuncType,
);

macro_rules! from_enum {
    ($enum:ident { $($variant:ident => $node:ident),* $(,)? }) => {
        impl From<&$enum> for AnyNode {
            fn from(n: &$enum) -> AnyNode {
                match n { $($enum::$variant(n) => AnyNode::$node(n.clone()),)* }
            }
        }
    };
}

from_enum!(Expr {
    Binary => BinaryExpr, Unary => UnaryExpr, Cast => CastExpr, Annotation => AnnotationExpr, Call => CallExpr, Member => MemberExpr,
    Index => IndexExpr, Slice => SliceExpr, Coalesce => CoalesceExpr, Ident => IdentExpr, Type => TypeExpr, Literal => LiteralExpr,
    Array => ArrayExpr, Repeat => RepeatExpr, If => IfExpr, Match => MatchExpr, Tuple => TupleExpr, Group => GroupExpr, Sizeof => SizeofExpr,
    SizeofData => SizeofDataExpr,
});
from_enum!(Type {
    Primitive => PrimitiveType, Pointer => PointerType, Indexed => IndexedType, Composite => CompositeType, ComptimeInt => ComptimeIntType,
    ComptimeFloat => ComptimeFloatType, Ref => TypeRef, Apply => TypeApply, TypeType => TypeType, Bound => BoundType, Func => FuncType,
    Host => HostType, Optional => OptionalType,
});
from_enum!(Statement {
    Func => FuncDecl, TypeFunc => TypeFuncDecl, Let => LetStmt, Set => SetStmt, While => WhileStmt, For => ForStmt, Loop => LoopStmt,
    Return => ReturnStmt, Break => BreakStmt, Defer => DeferStmt, Continue => ContinueStmt, Assert => AssertStmt, Assignment => AssignmentStmt,
    Expression => ExpressionStmt,
});
from_enum!(Declaration {
    Import => ImportDecl, Export => ExportDecl, Func => FuncDecl, TypeFunc => TypeFuncDecl, Type => TypeDecl, Enum => EnumDecl, Data => DataDecl,
    Def => DefDecl, Global => GlobalDecl, Memory => MemoryDecl, Test => TestDecl,
});
from_enum!(ExportItem { Func => FuncDecl, TypeFunc => TypeFuncDecl, Global => GlobalDecl, Memory => MemoryDecl });
from_enum!(ImportItemKind { Func => ImportFunc, TypeFunc => ImportTypeFunc, Global => ImportGlobal });
from_enum!(FuncBody { Block => Block, Arrow => ArrowBody });
from_enum!(Pattern { Ident => IdentPattern, Tuple => TuplePattern });

impl From<&TestItem> for AnyNode {
    fn from(n: &TestItem) -> AnyNode {
        match n {
            TestItem::Test(n) => AnyNode::TestDecl(n.clone()),
            TestItem::Import(n) => AnyNode::ImportDecl(n.clone()),
            TestItem::Data(n) => AnyNode::DataDecl(n.clone()),
            TestItem::Def(n) => AnyNode::DefDecl(n.clone()),
            TestItem::Stmt(s) => s.into(),
        }
    }
}
impl From<&LValue> for AnyNode {
    fn from(n: &LValue) -> AnyNode {
        match n {
            LValue::Expr(e) => e.into(),
            LValue::Pattern(p) => p.into(),
        }
    }
}
impl From<&ArmBody> for AnyNode {
    fn from(n: &ArmBody) -> AnyNode {
        match n {
            ArmBody::Body(b) => b.into(),
            ArmBody::Expr(e) => e.into(),
        }
    }
}
impl From<&TypeArg> for AnyNode {
    fn from(n: &TypeArg) -> AnyNode {
        match n {
            TypeArg::Type(t) => t.into(),
            TypeArg::Value(v) => AnyNode::ValueArg(v.clone()),
        }
    }
}
impl From<&MatchPattern> for AnyNode {
    fn from(n: &MatchPattern) -> AnyNode {
        AnyNode::MatchPattern(n.clone())
    }
}
impl From<&MatchPatternElement> for AnyNode {
    fn from(n: &MatchPatternElement) -> AnyNode {
        AnyNode::MatchPatternElement(n.clone())
    }
}
impl From<&PatternElement> for AnyNode {
    fn from(n: &PatternElement) -> AnyNode {
        AnyNode::PatternElement(n.clone())
    }
}
impl From<&MemberAccess> for AnyNode {
    fn from(n: &MemberAccess) -> AnyNode {
        AnyNode::MemberAccess(n.clone())
    }
}

/// The children of a node under construction: see `AnyNode::entries`
struct Entries(EntryList);

/// What `AnyNode::entries` gives: a node has few children, and the walks ask
/// for those of every node of a function, so the first few cost no allocation.
pub type EntryList = smallvec::SmallVec<[(&'static str, AnyNode); 4]>;

impl Entries {
    fn one<'a, N: 'a>(mut self, key: &'static str, node: &'a N) -> Entries
    where
        AnyNode: From<&'a N>,
    {
        self.0.push((key, AnyNode::from(node)));
        self
    }
    fn opt<'a, N: 'a>(mut self, key: &'static str, node: &'a Option<N>) -> Entries
    where
        AnyNode: From<&'a N>,
    {
        if let Some(node) = node {
            self.0.push((key, AnyNode::from(node)));
        }
        self
    }
    fn all<'a, N: 'a>(mut self, key: &'static str, nodes: &'a [N]) -> Entries
    where
        AnyNode: From<&'a N>,
    {
        self.0.extend(nodes.iter().map(|n| (key, AnyNode::from(n))));
        self
    }
}

impl AnyNode {
    /// A TypeScript array of nodes, as one `node: unknown`
    pub fn list<'a, N: 'a>(nodes: impl IntoIterator<Item = &'a N>) -> AnyNode
    where
        AnyNode: From<&'a N>,
    {
        AnyNode::List(nodes.into_iter().map(AnyNode::from).collect())
    }

    /// The child nodes, each under the name of the TypeScript property that
    /// holds it, in the order of `Object.entries`. See the module docs for
    /// what is left out. A list's elements are under `""`.
    pub fn entries(&self) -> EntryList {
        let e = Entries(EntryList::new());
        let e = match self {
            AnyNode::List(nodes) => Entries(nodes.iter().map(|n| ("", n.clone())).collect()),
            AnyNode::ImportDecl(n) => e.all("items", &n.items),
            AnyNode::ImportItem(n) => e.one("item", &n.item),
            AnyNode::ImportFunc(n) => e.one("signature", &n.signature),
            AnyNode::ImportTypeFunc(n) => e.all("params", &n.params),
            AnyNode::ImportGlobal(n) => e.one("type", &n.ty),
            AnyNode::ExportDecl(n) => e.one("item", &n.item),
            AnyNode::FuncDecl(n) => e.one("signature", &n.signature).one("body", &n.body),
            AnyNode::TypeFuncDecl(n) => e.all("params", &n.params).one("body", &n.body),
            AnyNode::FuncSignature(n) => e.one("input", &n.input).one("output", &n.output),
            AnyNode::Field(n) => e.one("type", &n.ty),
            AnyNode::Block(n) => e.all("stmts", &n.stmts),
            AnyNode::ArrowBody(n) => e.one("expr", &n.expr),
            AnyNode::TypeDecl(n) => e.one("ident", &n.ident).one("type", &n.ty),
            AnyNode::EnumDecl(n) => e.all("variants", &n.variants),
            AnyNode::EnumVariant(n) => e.all("fields", n.fields.as_deref().unwrap_or(&[])),
            AnyNode::DefDecl(n) => e.opt("type", &n.ty).one("value", &n.value),
            AnyNode::DataDecl(n) => e.opt("type", &n.ty).one("value", &n.value),
            AnyNode::GlobalDecl(n) => e.one("pattern", &n.pattern).opt("type", &n.ty).opt("value", &n.value),
            AnyNode::MemoryDecl(_) => e,
            AnyNode::TestDecl(n) => e.all("children", &n.children),
            AnyNode::AssertStmt(n) => e.one("expr", &n.expr),
            AnyNode::LetStmt(n) => e.one("pattern", &n.pattern).opt("type", &n.ty).opt("value", &n.value),
            AnyNode::SetStmt(n) => e.one("pattern", &n.pattern).opt("type", &n.ty).one("value", &n.value),
            AnyNode::WhileStmt(n) => e.one("condition", &n.condition).one("body", &n.body),
            AnyNode::ForStmt(n) => e.one("binding", &n.binding).one("iterable", &n.iterable).one("body", &n.body),
            AnyNode::ForBinding(_) => e,
            AnyNode::LoopStmt(n) => e.one("body", &n.body),
            AnyNode::ReturnStmt(n) => e.opt("value", &n.value).opt("when", &n.when),
            AnyNode::BreakStmt(n) => e.opt("when", &n.when),
            AnyNode::DeferStmt(n) => e.one("expr", &n.expr),
            AnyNode::ContinueStmt(n) => e.opt("when", &n.when),
            AnyNode::AssignmentStmt(n) => e.one("target", &n.target).one("value", &n.value),
            AnyNode::ExpressionStmt(n) => e.one("expr", &n.expr),
            AnyNode::BinaryExpr(n) => e.one("left", &n.left).one("right", &n.right),
            AnyNode::UnaryExpr(n) => e.one("operand", &n.operand),
            AnyNode::CastExpr(n) => e.one("expr", &n.expr).one("type", &n.ty),
            AnyNode::AnnotationExpr(n) => e.one("expr", &n.expr).one("type", &n.ty),
            AnyNode::CallExpr(n) => e.one("callee", &n.callee).all("args", &n.args),
            AnyNode::TypeExpr(n) => e.one("type", &n.ty),
            // The value as written: a shorthand (`x:`) has none
            AnyNode::Arg(n) => e.opt("value", &n.value),
            AnyNode::MemberExpr(n) => e.one("object", &n.object).one("member", &n.member),
            AnyNode::SliceExpr(n) => e.one("object", &n.object).opt("start", &n.start).opt("end", &n.end),
            AnyNode::IndexExpr(n) => e.one("object", &n.object).one("index", &n.index),
            AnyNode::CoalesceExpr(n) => e.one("expr", &n.expr).one("fallback", &n.fallback),
            AnyNode::IdentExpr(_) | AnyNode::LiteralExpr(_) | AnyNode::SizeofDataExpr(_) => e,
            AnyNode::ArrayExpr(n) => e.all("elements", &n.elements),
            AnyNode::RepeatExpr(n) => e.one("value", &n.value).one("count", &n.count),
            AnyNode::IfExpr(n) => {
                e.opt("pattern", &n.pattern).one("condition", &n.condition).one("thenBranch", &n.then_branch).all("elifs", &n.elifs).opt("else_", &n.else_)
            }
            AnyNode::ElifBranch(n) => e.opt("pattern", &n.pattern).one("condition", &n.condition).one("thenBranch", &n.then_branch),
            AnyNode::MatchExpr(n) => e.one("subject", &n.subject).all("arms", &n.arms),
            AnyNode::MatchArm(n) => e.all("patterns", &n.patterns).one("body", &n.body),
            AnyNode::TupleExpr(n) => e.all("elements", &n.elements),
            AnyNode::GroupExpr(n) => e.one("expr", &n.expr),
            AnyNode::SizeofExpr(n) => e.one("type", &n.ty),
            AnyNode::IdentPattern(_) => e,
            AnyNode::TuplePattern(n) => e.all("elements", &n.elements),
            AnyNode::PrimitiveType(n) => e.opt("bound", &n.bound),
            AnyNode::PointerType(n) => e.one("pointee", &n.pointee),
            AnyNode::IndexedType(n) => e.one("element", &n.element).opt("length", &n.length),
            AnyNode::CompositeType(n) => e.all("fields", &n.fields),
            AnyNode::TypeRef(_) | AnyNode::TypeType(_) | AnyNode::HostType(_) | AnyNode::BoundType(_) => e,
            AnyNode::ComptimeIntType(_) | AnyNode::ComptimeFloatType(_) => e,
            AnyNode::TypeApply(n) => e.all("args", &n.args),
            AnyNode::ValueArg(n) => e.one("value", &n.value),
            AnyNode::OptionalType(n) => e.one("type", &n.ty),
            AnyNode::FuncType(n) => e.one("input", &n.input).one("output", &n.output),
            AnyNode::MatchPattern(p) => match p.kind() {
                MatchPatternKind::Constructor { elements, .. } | MatchPatternKind::Tuple { elements, .. } => e.all("elements", elements),
                _ => e,
            },
            AnyNode::MatchPatternElement(el) => match el {
                MatchPatternElement::Named { pattern, .. } | MatchPatternElement::Positional { pattern } => e.one("pattern", pattern),
                MatchPatternElement::NamedShort { .. } => e,
            },
            AnyNode::PatternElement(el) => match el.kind() {
                PatternElementKind::Positional { pattern } => e.one("pattern", pattern),
                PatternElementKind::Named { .. } => e,
            },
            AnyNode::MemberAccess(m) => match m {
                MemberAccess::Type { ty } => e.one("type", ty),
                _ => e,
            },
        };
        e.0
    }

    /// The child nodes in order, without their property names
    pub fn children(&self) -> smallvec::SmallVec<[AnyNode; 4]> {
        self.entries().into_iter().map(|(_, n)| n).collect()
    }

    /// The node as an expression, where it is one
    pub fn as_expr(&self) -> Option<Expr> {
        Some(match self {
            AnyNode::BinaryExpr(n) => Expr::Binary(n.clone()),
            AnyNode::UnaryExpr(n) => Expr::Unary(n.clone()),
            AnyNode::CastExpr(n) => Expr::Cast(n.clone()),
            AnyNode::AnnotationExpr(n) => Expr::Annotation(n.clone()),
            AnyNode::CallExpr(n) => Expr::Call(n.clone()),
            AnyNode::MemberExpr(n) => Expr::Member(n.clone()),
            AnyNode::IndexExpr(n) => Expr::Index(n.clone()),
            AnyNode::SliceExpr(n) => Expr::Slice(n.clone()),
            AnyNode::CoalesceExpr(n) => Expr::Coalesce(n.clone()),
            AnyNode::IdentExpr(n) => Expr::Ident(n.clone()),
            AnyNode::TypeExpr(n) => Expr::Type(n.clone()),
            AnyNode::LiteralExpr(n) => Expr::Literal(n.clone()),
            AnyNode::ArrayExpr(n) => Expr::Array(n.clone()),
            AnyNode::RepeatExpr(n) => Expr::Repeat(n.clone()),
            AnyNode::IfExpr(n) => Expr::If(n.clone()),
            AnyNode::MatchExpr(n) => Expr::Match(n.clone()),
            AnyNode::TupleExpr(n) => Expr::Tuple(n.clone()),
            AnyNode::GroupExpr(n) => Expr::Group(n.clone()),
            AnyNode::SizeofExpr(n) => Expr::Sizeof(n.clone()),
            AnyNode::SizeofDataExpr(n) => Expr::SizeofData(n.clone()),
            _ => return None,
        })
    }

    /// The node as a type, where it is one (TypeScript `isTypeNode`)
    pub fn as_type(&self) -> Option<Type> {
        Some(match self {
            AnyNode::PrimitiveType(n) => Type::Primitive(n.clone()),
            AnyNode::PointerType(n) => Type::Pointer(n.clone()),
            AnyNode::IndexedType(n) => Type::Indexed(n.clone()),
            AnyNode::CompositeType(n) => Type::Composite(n.clone()),
            AnyNode::ComptimeIntType(n) => Type::ComptimeInt(n.clone()),
            AnyNode::ComptimeFloatType(n) => Type::ComptimeFloat(n.clone()),
            AnyNode::TypeRef(n) => Type::Ref(n.clone()),
            AnyNode::TypeApply(n) => Type::Apply(n.clone()),
            AnyNode::TypeType(n) => Type::TypeType(n.clone()),
            AnyNode::BoundType(n) => Type::Bound(n.clone()),
            AnyNode::FuncType(n) => Type::Func(n.clone()),
            AnyNode::HostType(n) => Type::Host(n.clone()),
            AnyNode::OptionalType(n) => Type::Optional(n.clone()),
            _ => return None,
        })
    }

    /// The node as a statement, where it is one. A `FuncDecl` or a
    /// `TypeFuncDecl` is one only where it stands among statements.
    pub fn as_statement(&self) -> Option<Statement> {
        Some(match self {
            AnyNode::FuncDecl(n) => Statement::Func(n.clone()),
            AnyNode::TypeFuncDecl(n) => Statement::TypeFunc(n.clone()),
            AnyNode::LetStmt(n) => Statement::Let(n.clone()),
            AnyNode::SetStmt(n) => Statement::Set(n.clone()),
            AnyNode::WhileStmt(n) => Statement::While(n.clone()),
            AnyNode::ForStmt(n) => Statement::For(n.clone()),
            AnyNode::LoopStmt(n) => Statement::Loop(n.clone()),
            AnyNode::ReturnStmt(n) => Statement::Return(n.clone()),
            AnyNode::BreakStmt(n) => Statement::Break(n.clone()),
            AnyNode::DeferStmt(n) => Statement::Defer(n.clone()),
            AnyNode::ContinueStmt(n) => Statement::Continue(n.clone()),
            AnyNode::AssertStmt(n) => Statement::Assert(n.clone()),
            AnyNode::AssignmentStmt(n) => Statement::Assignment(n.clone()),
            AnyNode::ExpressionStmt(n) => Statement::Expression(n.clone()),
            _ => return None,
        })
    }

    /// Calls `visit` on the node and on every node under it, parents first,
    /// in the order of `entries`. Where `visit` gives false the node's
    /// children are left out.
    pub fn walk(&self, visit: &mut dyn FnMut(&AnyNode) -> bool) {
        if !visit(self) {
            return;
        }
        for (_, child) in self.entries() {
            child.walk(visit);
        }
    }
}

// === cloneAst ===

/// TypeScript `AST.Type | AST.Expr`: what `Subst` gives
#[derive(Clone, Debug)]
pub enum ExprOrType {
    Expr(Expr),
    Type(Type),
}

impl ExprOrType {
    pub fn id(&self) -> NodeId {
        match self {
            ExprOrType::Expr(e) => e.id(),
            ExprOrType::Type(t) => t.id(),
        }
    }
    pub fn span(&self) -> Span {
        match self {
            ExprOrType::Expr(e) => e.span(),
            ExprOrType::Type(t) => t.span(),
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            ExprOrType::Expr(e) => e.kind(),
            ExprOrType::Type(t) => t.kind(),
        }
    }
    /// TypeScript `isTypeNode(node)`
    pub fn is_type_node(&self) -> bool {
        matches!(self, ExprOrType::Type(_))
    }
}

impl From<&ExprOrType> for AnyNode {
    fn from(n: &ExprOrType) -> AnyNode {
        match n {
            ExprOrType::Expr(e) => e.into(),
            ExprOrType::Type(t) => t.into(),
        }
    }
}

/// What cloneAst puts in place of a comptime parameter's name: a type for a
/// type parameter, an expression (the number) for a value parameter.
/// TypeScript: `type Subst = (name: string) => AST.Type | AST.Expr | undefined`
pub type Subst<'a> = dyn FnMut(&str) -> Option<ExprOrType> + 'a;

/// TypeScript `NO_SUBST`
pub fn no_subst(_name: &str) -> Option<ExprOrType> {
    None
}

fn shifted(span: Span, delta: Offset) -> Span {
    Span { start: span.start + delta, end: span.end + delta }
}

/// The type `ty` at another place: TypeScript `{ ...ty, span }`, a new node
/// whose parts are the parts of `ty` themselves.
pub fn type_at(ty: &Type, span: Span) -> Type {
    let id = fresh_id();
    match ty {
        Type::Primitive(t) => Type::Primitive(Rc::new(PrimitiveType { id, span, name: t.name.clone(), max: t.max, bound: t.bound.clone() })),
        Type::Pointer(t) => Type::Pointer(Rc::new(PointerType { id, span, pointee: t.pointee.clone(), mutable: t.mutable, optional: t.optional })),
        Type::Indexed(t) => Type::Indexed(Rc::new(IndexedType {
            id,
            span,
            element: t.element.clone(),
            size: t.size.clone(),
            length: t.length.clone(),
            specifiers: t.specifiers.clone(),
            many_pointer: t.many_pointer,
            mutable: t.mutable,
            optional: t.optional,
        })),
        Type::Composite(t) => Type::Composite(Rc::new(CompositeType { id, span, fields: t.fields.clone() })),
        Type::ComptimeInt(t) => Type::ComptimeInt(Rc::new(ComptimeIntType { id, span, value: t.value.clone() })),
        Type::ComptimeFloat(t) => Type::ComptimeFloat(Rc::new(ComptimeFloatType { id, span, value: t.value })),
        Type::Ref(t) => Type::Ref(Rc::new(TypeRef { id, span, name: t.name.clone() })),
        Type::Apply(t) => Type::Apply(Rc::new(TypeApply { id, span, name: t.name.clone(), args: t.args.clone() })),
        Type::TypeType(_) => Type::TypeType(Rc::new(TypeType { id, span })),
        Type::Bound(t) => Type::Bound(Rc::new(BoundType { id, span, name: t.name.clone(), ty: t.ty.clone() })),
        Type::Func(t) => Type::Func(Rc::new(FuncType { id, span, input: t.input.clone(), output: t.output.clone() })),
        Type::Host(_) => Type::Host(Rc::new(HostType { id, span })),
        Type::Optional(t) => Type::Optional(Rc::new(OptionalType { id, span, ty: t.ty.clone() })),
    }
}

fn literal_with(lit: &LiteralExpr, value: LiteralValue, span: Span) -> LiteralExpr {
    LiteralExpr {
        id: fresh_id(),
        span,
        value,
        quoted: lit.quoted,
        param: lit.param.clone(),
        mutable: Cell::new(lit.mutable.get()),
        data_id: Cell::new(lit.data_id.get()),
    }
}

/// The expression `e` at another place: TypeScript `{ ...e, span }`, a new
/// node whose parts are the parts of `e` themselves.
pub fn expr_at(e: &Expr, span: Span) -> Expr {
    let id = fresh_id();
    match e {
        Expr::Binary(e) => Expr::Binary(Rc::new(BinaryExpr { id, span, op: e.op, left: e.left.clone(), right: e.right.clone() })),
        Expr::Unary(e) => Expr::Unary(Rc::new(UnaryExpr { id, span, op: e.op, operand: e.operand.clone() })),
        Expr::Cast(e) => Expr::Cast(Rc::new(CastExpr { id, span, expr: e.expr.clone(), ty: e.ty.clone() })),
        Expr::Annotation(e) => Expr::Annotation(Rc::new(AnnotationExpr { id, span, expr: e.expr.clone(), ty: e.ty.clone() })),
        Expr::Call(e) => Expr::Call(Rc::new(CallExpr { id, span, callee: e.callee.clone(), args: e.args.clone() })),
        Expr::Member(e) => Expr::Member(Rc::new(MemberExpr { id, span, object: e.object.clone(), member: e.member.clone() })),
        Expr::Index(e) => Expr::Index(Rc::new(IndexExpr { id, span, object: e.object.clone(), index: e.index.clone() })),
        Expr::Slice(e) => Expr::Slice(Rc::new(SliceExpr { id, span, object: e.object.clone(), start: e.start.clone(), end: e.end.clone() })),
        Expr::Coalesce(e) => Expr::Coalesce(Rc::new(CoalesceExpr { id, span, expr: e.expr.clone(), fallback: e.fallback.clone() })),
        Expr::Ident(e) => Expr::Ident(Rc::new(IdentExpr { id, span, name: e.name.clone() })),
        Expr::Type(e) => Expr::Type(Rc::new(TypeExpr { id, span, ty: e.ty.clone() })),
        Expr::Literal(e) => Expr::Literal(Rc::new(literal_with(e, e.value.clone(), span))),
        Expr::Array(e) => Expr::Array(Rc::new(ArrayExpr {
            id,
            span,
            elements: e.elements.clone(),
            template: e.template,
            mutable: Cell::new(e.mutable.get()),
            data_id: Cell::new(e.data_id.get()),
        })),
        Expr::Repeat(e) => Expr::Repeat(Rc::new(RepeatExpr {
            id,
            span,
            value: e.value.clone(),
            count: e.count.clone(),
            mutable: Cell::new(e.mutable.get()),
            data_id: Cell::new(e.data_id.get()),
        })),
        Expr::If(e) => Expr::If(Rc::new(IfExpr {
            id,
            span,
            pattern: e.pattern.clone(),
            condition: e.condition.clone(),
            then_branch: e.then_branch.clone(),
            elifs: e.elifs.clone(),
            else_: e.else_.clone(),
        })),
        Expr::Match(e) => Expr::Match(Rc::new(MatchExpr { id, span, subject: e.subject.clone(), arms: e.arms.clone() })),
        Expr::Tuple(e) => {
            Expr::Tuple(Rc::new(TupleExpr { id, span, elements: e.elements.clone(), quoted: e.quoted, mutable: Cell::new(e.mutable.get()) }))
        }
        Expr::Group(e) => Expr::Group(Rc::new(GroupExpr { id, span, expr: e.expr.clone() })),
        Expr::Sizeof(e) => Expr::Sizeof(Rc::new(SizeofExpr { id, span, ty: e.ty.clone() })),
        Expr::SizeofData(_) => Expr::SizeofData(Rc::new(SizeofDataExpr { id, span })),
    }
}

/// A negation of a number a value parameter was given, as one literal
/// (checker.ts:14037)
pub fn negated_number(expr: &UnaryExpr) -> Option<Expr> {
    let inner = &expr.operand;
    let lit = match inner {
        Expr::Annotation(a) => &a.expr,
        Expr::Cast(c) => &c.expr,
        other => other,
    };
    let Expr::Literal(lit) = lit else { return None };
    if lit.param.is_none() || !matches!(lit.value, LiteralValue::Int { .. } | LiteralValue::Float { .. }) {
        return None;
    }
    let value = negated_literal(&lit.value);
    match inner {
        Expr::Annotation(a) => {
            let negated = Expr::Literal(Rc::new(literal_with(lit, value, Span { start: expr.span.start, end: lit.span.end })));
            Some(Expr::Annotation(Rc::new(AnnotationExpr { id: fresh_id(), span: expr.span, expr: negated, ty: a.ty.clone() })))
        }
        Expr::Cast(c) => {
            let negated = Expr::Literal(Rc::new(literal_with(lit, value, Span { start: expr.span.start, end: lit.span.end })));
            Some(Expr::Cast(Rc::new(CastExpr { id: fresh_id(), span: expr.span, expr: negated, ty: c.ty.clone() })))
        }
        _ => Some(Expr::Literal(Rc::new(literal_with(lit, value, expr.span)))),
    }
}

/// The state of one `cloneAst`: every node met is made again, with an id of
/// its own, its span moved by `delta`, and the names `subst` knows replaced.
/// `put` gets the ids of the nodes put in for a name (TypeScript's
/// `put?: Set<object>`).
///
/// As in TypeScript: only a `span` is moved (an `identSpan` stays where it
/// is); bytes of a string are shared; what is put in for a type's name is
/// `{ ...to, span }`, whose parts are those of `to` themselves, not copies;
/// a number put in for a name is a copy of it at the name's place.
///
/// Not as in TypeScript: the resolved type of a `BoundType` is the same type
/// in the copy (TypeScript copies the object, part by part; see
/// `crates/DIVERGENCES.md`).
pub struct Cloner<'a> {
    pub delta: Offset,
    pub subst: &'a mut Subst<'a>,
    pub put: Option<&'a mut HashSet<NodeId>>,
}

impl<'a> Cloner<'a> {
    pub fn new(delta: Offset, subst: &'a mut Subst<'a>, put: Option<&'a mut HashSet<NodeId>>) -> Cloner<'a> {
        Cloner { delta, subst, put }
    }

    fn span(&self, span: Span) -> Span {
        shifted(span, self.delta)
    }

    fn was_put(&mut self, id: NodeId) {
        if let Some(put) = self.put.as_deref_mut() {
            put.insert(id);
        }
    }

    // cloneAst(to, 0, NO_SUBST) as { ...copy, span }
    fn number_at(&self, to: &Expr, span: Span) -> Expr {
        let mut none = no_subst;
        let copy = Cloner::new(0, &mut none, None).expr(to);
        expr_at(&copy, span)
    }

    fn opt_expr(&mut self, e: &Option<Expr>) -> Option<Expr> {
        e.as_ref().map(|e| self.expr(e))
    }

    fn opt_type(&mut self, t: &Option<Type>) -> Option<Type> {
        t.as_ref().map(|t| self.ty(t))
    }

    pub fn expr(&mut self, e: &Expr) -> Expr {
        let id = fresh_id();
        let span = self.span(e.span());
        match e {
            Expr::Ident(n) => {
                match (self.subst)(&n.name) {
                    Some(ExprOrType::Type(to)) => {
                        let ty = type_at(&to, span);
                        self.was_put(ty.id());
                        // An upper-case name is an expression only as the callee of T(a, b)
                        Expr::Type(Rc::new(TypeExpr { id, span: ty.span(), ty }))
                    }
                    // A value parameter's name read is its number: wherever an
                    // expression stands, in a type's length or bound too.
                    Some(ExprOrType::Expr(to)) => {
                        let value = self.number_at(&to, span);
                        self.was_put(value.id());
                        value
                    }
                    None => Expr::Ident(Rc::new(IdentExpr { id, span, name: n.name.clone() })),
                }
            }
            Expr::Binary(n) => Expr::Binary(Rc::new(BinaryExpr { id, span, op: n.op, left: self.expr(&n.left), right: self.expr(&n.right) })),
            Expr::Unary(n) => {
                let out = UnaryExpr { id, span, op: n.op, operand: self.expr(&n.operand) };
                // -n is the negative number, as the parser makes -8 of it where a
                // def puts 8 for n (UnaryExpr_neg): through an annotation or a cast
                // too, and again for --n.
                if n.op == UnaryOp::Neg {
                    if let Some(negated) = negated_number(&out) {
                        return negated;
                    }
                }
                Expr::Unary(Rc::new(out))
            }
            Expr::Cast(n) => Expr::Cast(Rc::new(CastExpr { id, span, expr: self.expr(&n.expr), ty: self.ty(&n.ty) })),
            Expr::Annotation(n) => Expr::Annotation(Rc::new(AnnotationExpr { id, span, expr: self.expr(&n.expr), ty: self.ty(&n.ty) })),
            Expr::Call(n) => Expr::Call(self.call(n)),
            Expr::Member(n) => {
                let object = self.expr(&n.object);
                let member = match &n.member {
                    MemberAccess::Type { ty } => MemberAccess::Type { ty: self.ty(ty) },
                    other => other.clone(),
                };
                Expr::Member(Rc::new(MemberExpr { id, span, object, member }))
            }
            Expr::Index(n) => Expr::Index(Rc::new(IndexExpr { id, span, object: self.expr(&n.object), index: self.expr(&n.index) })),
            Expr::Slice(n) => {
                Expr::Slice(Rc::new(SliceExpr { id, span, object: self.expr(&n.object), start: self.opt_expr(&n.start), end: self.opt_expr(&n.end) }))
            }
            Expr::Coalesce(n) => Expr::Coalesce(Rc::new(CoalesceExpr { id, span, expr: self.expr(&n.expr), fallback: self.expr(&n.fallback) })),
            Expr::Type(n) => Expr::Type(Rc::new(TypeExpr { id, span, ty: self.ty(&n.ty) })),
            Expr::Literal(n) => Expr::Literal(Rc::new(literal_with(n, n.value.clone(), span))),
            Expr::Array(n) => Expr::Array(Rc::new(ArrayExpr {
                id,
                span,
                elements: n.elements.iter().map(|e| self.expr(e)).collect(),
                template: n.template,
                mutable: Cell::new(n.mutable.get()),
                data_id: Cell::new(n.data_id.get()),
            })),
            Expr::Repeat(n) => Expr::Repeat(Rc::new(RepeatExpr {
                id,
                span,
                value: self.expr(&n.value),
                count: self.expr(&n.count),
                mutable: Cell::new(n.mutable.get()),
                data_id: Cell::new(n.data_id.get()),
            })),
            Expr::If(n) => Expr::If(Rc::new(IfExpr {
                id,
                span,
                pattern: n.pattern.as_ref().map(|p| self.match_pattern(p)),
                condition: self.expr(&n.condition),
                then_branch: self.body(&n.then_branch),
                elifs: n.elifs.iter().map(|b| self.elif(b)).collect(),
                else_: n.else_.as_ref().map(|b| self.body(b)),
            })),
            Expr::Match(n) => {
                Expr::Match(Rc::new(MatchExpr { id, span, subject: self.expr(&n.subject), arms: n.arms.iter().map(|a| self.arm(a)).collect() }))
            }
            Expr::Tuple(n) => Expr::Tuple(self.tuple(n)),
            Expr::Group(n) => Expr::Group(Rc::new(GroupExpr { id, span, expr: self.expr(&n.expr) })),
            Expr::Sizeof(n) => Expr::Sizeof(Rc::new(SizeofExpr { id, span, ty: self.ty(&n.ty) })),
            Expr::SizeofData(_) => Expr::SizeofData(Rc::new(SizeofDataExpr { id, span })),
        }
    }

    pub fn call(&mut self, n: &CallExpr) -> P<CallExpr> {
        Rc::new(CallExpr { id: fresh_id(), span: self.span(n.span), callee: self.expr(&n.callee), args: n.args.iter().map(|a| self.arg(a)).collect() })
    }

    pub fn tuple(&mut self, n: &TupleExpr) -> P<TupleExpr> {
        Rc::new(TupleExpr {
            id: fresh_id(),
            span: self.span(n.span),
            elements: n.elements.iter().map(|a| self.arg(a)).collect(),
            quoted: n.quoted,
            mutable: Cell::new(n.mutable.get()),
        })
    }

    pub fn arg(&mut self, n: &Arg) -> P<Arg> {
        let span = self.span(n.span);
        let mut value = self.opt_expr(&n.value);
        // The shorthand (n:) is (n: n), whose value is the number.
        if let (None, Some(name)) = (&n.value, &n.name) {
            if let Some(ExprOrType::Expr(to)) = (self.subst)(name) {
                value = Some(self.number_at(&to, span));
            }
        }
        Rc::new(Arg::new(span, n.name.clone(), value))
    }

    fn elif(&mut self, n: &ElifBranch) -> P<ElifBranch> {
        Rc::new(ElifBranch {
            id: fresh_id(),
            span: self.span(n.span),
            pattern: n.pattern.as_ref().map(|p| self.match_pattern(p)),
            condition: self.expr(&n.condition),
            then_branch: self.body(&n.then_branch),
        })
    }

    fn arm(&mut self, n: &MatchArm) -> P<MatchArm> {
        Rc::new(MatchArm {
            id: fresh_id(),
            span: self.span(n.span),
            patterns: n.patterns.iter().map(|p| self.match_pattern(p)).collect(),
            body: match &n.body {
                ArmBody::Body(b) => ArmBody::Body(self.body(b)),
                ArmBody::Expr(e) => ArmBody::Expr(self.expr(e)),
            },
        })
    }

    pub fn match_pattern(&mut self, p: &MatchPattern) -> MatchPattern {
        MatchPattern::new(match p.kind() {
            MatchPatternKind::Constructor { ty, elements, span } => MatchPatternKind::Constructor {
                ty: ty.clone(),
                elements: elements.iter().map(|e| self.match_element(e)).collect(),
                span: self.span(*span),
            },
            MatchPatternKind::Tuple { elements, quoted } => {
                MatchPatternKind::Tuple { elements: elements.iter().map(|e| self.match_element(e)).collect(), quoted: *quoted }
            }
            MatchPatternKind::Variant { ty, span } => MatchPatternKind::Variant { ty: ty.clone(), span: self.span(*span) },
            MatchPatternKind::Binding { name, span } => MatchPatternKind::Binding { name: name.clone(), span: self.span(*span) },
            MatchPatternKind::Literal { value } => MatchPatternKind::Literal { value: value.clone() },
            MatchPatternKind::Wildcard => MatchPatternKind::Wildcard,
        })
    }

    fn match_element(&mut self, e: &MatchPatternElement) -> MatchPatternElement {
        match e {
            MatchPatternElement::Named { field, pattern, span } => {
                MatchPatternElement::Named { field: field.clone(), pattern: self.match_pattern(pattern), span: self.span(*span) }
            }
            MatchPatternElement::NamedShort { field, span } => MatchPatternElement::NamedShort { field: field.clone(), span: self.span(*span) },
            MatchPatternElement::Positional { pattern } => MatchPatternElement::Positional { pattern: self.match_pattern(pattern) },
        }
    }

    pub fn pattern(&mut self, p: &Pattern) -> Pattern {
        match p {
            Pattern::Ident(n) => Pattern::Ident(Rc::new(IdentPattern { id: fresh_id(), span: self.span(n.span), name: n.name.clone() })),
            Pattern::Tuple(n) => Pattern::Tuple(Rc::new(TuplePattern {
                id: fresh_id(),
                span: self.span(n.span),
                elements: n
                    .elements
                    .iter()
                    .map(|e| {
                        PatternElement::new(match e.kind() {
                            PatternElementKind::Positional { pattern } => PatternElementKind::Positional { pattern: self.pattern(pattern) },
                            PatternElementKind::Named { field, binding, span } => {
                                PatternElementKind::Named { field: field.clone(), binding: binding.clone(), span: self.span(*span) }
                            }
                        })
                    })
                    .collect(),
            })),
        }
    }

    pub fn ty(&mut self, t: &Type) -> Type {
        let id = fresh_id();
        let span = self.span(t.span());
        match t {
            Type::Ref(n) => {
                if let Some(ExprOrType::Type(to)) = (self.subst)(&n.name) {
                    let ty = type_at(&to, span);
                    self.was_put(ty.id());
                    return ty;
                }
                Type::Ref(Rc::new(TypeRef { id, span, name: n.name.clone() }))
            }
            Type::Primitive(n) => Type::Primitive(Rc::new(PrimitiveType { id, span, name: n.name.clone(), max: n.max, bound: self.opt_expr(&n.bound) })),
            Type::Pointer(n) => Type::Pointer(Rc::new(PointerType { id, span, pointee: self.ty(&n.pointee), mutable: n.mutable, optional: n.optional })),
            Type::Indexed(n) => Type::Indexed(Rc::new(IndexedType {
                id,
                span,
                element: self.ty(&n.element),
                size: n.size.clone(),
                length: self.opt_expr(&n.length),
                specifiers: n.specifiers.clone(),
                many_pointer: n.many_pointer,
                mutable: n.mutable,
                optional: n.optional,
            })),
            Type::Composite(n) => Type::Composite(self.composite(n)),
            Type::ComptimeInt(n) => Type::ComptimeInt(Rc::new(ComptimeIntType { id, span, value: n.value.clone() })),
            Type::ComptimeFloat(n) => Type::ComptimeFloat(Rc::new(ComptimeFloatType { id, span, value: n.value })),
            Type::Apply(n) => Type::Apply(self.type_apply(n)),
            Type::TypeType(_) => Type::TypeType(Rc::new(TypeType { id, span })),
            Type::Bound(n) => Type::Bound(Rc::new(BoundType { id, span, name: n.name.clone(), ty: n.ty.clone() })),
            Type::Func(n) => Type::Func(Rc::new(FuncType { id, span, input: self.ty(&n.input), output: self.ty(&n.output) })),
            Type::Host(_) => Type::Host(Rc::new(HostType { id, span })),
            Type::Optional(n) => Type::Optional(Rc::new(OptionalType { id, span, ty: self.ty(&n.ty) })),
        }
    }

    pub fn composite(&mut self, n: &CompositeType) -> P<CompositeType> {
        Rc::new(CompositeType { id: fresh_id(), span: self.span(n.span), fields: n.fields.iter().map(|f| self.field(f)).collect() })
    }

    pub fn type_apply(&mut self, n: &TypeApply) -> P<TypeApply> {
        Rc::new(TypeApply {
            id: fresh_id(),
            span: self.span(n.span),
            name: n.name.clone(),
            args: n
                .args
                .iter()
                .map(|a| match a {
                    TypeArg::Type(t) => TypeArg::Type(self.ty(t)),
                    TypeArg::Value(v) => TypeArg::Value(Rc::new(ValueArg { id: fresh_id(), span: self.span(v.span), value: self.expr(&v.value) })),
                })
                .collect(),
        })
    }

    pub fn field(&mut self, n: &Field) -> P<Field> {
        Rc::new(Field { id: fresh_id(), span: self.span(n.span), ident: n.ident.clone(), ty: self.ty(&n.ty), comptime: n.comptime, ident_span: n.ident_span })
    }

    pub fn signature(&mut self, n: &FuncSignature) -> P<FuncSignature> {
        Rc::new(FuncSignature { id: fresh_id(), span: self.span(n.span), input: self.ty(&n.input), output: self.ty(&n.output) })
    }

    pub fn body(&mut self, b: &FuncBody) -> FuncBody {
        match b {
            FuncBody::Block(n) => FuncBody::Block(self.block(n)),
            FuncBody::Arrow(n) => FuncBody::Arrow(Rc::new(ArrowBody { id: fresh_id(), span: self.span(n.span), expr: self.expr(&n.expr) })),
        }
    }

    pub fn block(&mut self, n: &Block) -> P<Block> {
        Rc::new(Block { id: fresh_id(), span: self.span(n.span), stmts: n.stmts.iter().map(|s| self.stmt(s)).collect() })
    }

    pub fn func_decl(&mut self, n: &FuncDecl) -> P<FuncDecl> {
        Rc::new(FuncDecl {
            id: fresh_id(),
            span: self.span(n.span),
            inline: n.inline,
            ident: n.ident.clone(),
            ident_span: n.ident_span,
            signature: self.signature(&n.signature),
            body: self.body(&n.body),
        })
    }

    pub fn type_func_decl(&mut self, n: &TypeFuncDecl) -> P<TypeFuncDecl> {
        Rc::new(TypeFuncDecl {
            id: fresh_id(),
            span: self.span(n.span),
            ident: n.ident.clone(),
            params: n.params.iter().map(|f| self.field(f)).collect(),
            body: self.ty(&n.body),
        })
    }

    pub fn stmt(&mut self, s: &Statement) -> Statement {
        let id = fresh_id();
        let span = self.span(s.span());
        match s {
            Statement::Func(n) => Statement::Func(self.func_decl(n)),
            Statement::TypeFunc(n) => Statement::TypeFunc(self.type_func_decl(n)),
            Statement::Let(n) => {
                Statement::Let(Rc::new(LetStmt { id, span, pattern: self.pattern(&n.pattern), ty: self.opt_type(&n.ty), value: self.opt_expr(&n.value) }))
            }
            Statement::Set(n) => {
                Statement::Set(Rc::new(SetStmt { id, span, pattern: self.pattern(&n.pattern), ty: self.opt_type(&n.ty), value: self.expr(&n.value) }))
            }
            Statement::While(n) => Statement::While(Rc::new(WhileStmt { id, span, condition: self.expr(&n.condition), body: self.body(&n.body) })),
            Statement::For(n) => Statement::For(Rc::new(ForStmt {
                id,
                span,
                binding: Rc::new(ForBinding {
                    id: fresh_id(),
                    span: self.span(n.binding.span),
                    value: n.binding.value.clone(),
                    index: n.binding.index.clone(),
                }),
                iterable: self.expr(&n.iterable),
                body: self.body(&n.body),
            })),
            Statement::Loop(n) => Statement::Loop(Rc::new(LoopStmt { id, span, body: self.body(&n.body) })),
            Statement::Return(n) => Statement::Return(Rc::new(ReturnStmt { id, span, value: self.opt_expr(&n.value), when: self.opt_expr(&n.when) })),
            Statement::Break(n) => Statement::Break(Rc::new(BreakStmt { id, span, when: self.opt_expr(&n.when) })),
            Statement::Defer(n) => Statement::Defer(Rc::new(DeferStmt { id, span, expr: self.expr(&n.expr) })),
            Statement::Continue(n) => Statement::Continue(Rc::new(ContinueStmt { id, span, when: self.opt_expr(&n.when) })),
            Statement::Assert(n) => Statement::Assert(Rc::new(AssertStmt { id, span, expr: self.expr(&n.expr) })),
            Statement::Assignment(n) => {
                let target = match &n.target {
                    // The name a value is assigned to stays a name, for the checker
                    // to say it is no variable (8 = 3 would be no statement at all).
                    LValue::Expr(Expr::Ident(name)) => {
                        LValue::Expr(Expr::Ident(Rc::new(IdentExpr { id: fresh_id(), span: self.span(name.span), name: name.name.clone() })))
                    }
                    LValue::Expr(e) => LValue::Expr(self.expr(e)),
                    LValue::Pattern(p) => LValue::Pattern(self.pattern(p)),
                };
                Statement::Assignment(Rc::new(AssignmentStmt { id, span, target, op: n.op, value: self.expr(&n.value) }))
            }
            Statement::Expression(n) => Statement::Expression(Rc::new(ExpressionStmt { id, span, expr: self.expr(&n.expr) })),
        }
    }

    fn import_decl(&mut self, n: &ImportDecl) -> P<ImportDecl> {
        Rc::new(ImportDecl {
            id: fresh_id(),
            span: self.span(n.span),
            module: n.module.clone(),
            items: n
                .items
                .iter()
                .map(|item| {
                    Rc::new(ImportItem {
                        id: fresh_id(),
                        span: self.span(item.span),
                        name: item.name.clone(),
                        item: match &item.item {
                            ImportItemKind::Func(f) => ImportItemKind::Func(self.import_func(f)),
                            ImportItemKind::TypeFunc(f) => ImportItemKind::TypeFunc(self.import_type_func(f)),
                            ImportItemKind::Global(g) => ImportItemKind::Global(self.import_global(g)),
                        },
                    })
                })
                .collect(),
        })
    }

    fn import_func(&mut self, f: &ImportFunc) -> P<ImportFunc> {
        Rc::new(ImportFunc { id: fresh_id(), span: self.span(f.span), ident: f.ident.clone(), signature: self.signature(&f.signature) })
    }

    fn import_type_func(&mut self, f: &ImportTypeFunc) -> P<ImportTypeFunc> {
        Rc::new(ImportTypeFunc { id: fresh_id(), span: self.span(f.span), ident: f.ident.clone(), params: f.params.iter().map(|p| self.field(p)).collect() })
    }

    fn import_global(&mut self, g: &ImportGlobal) -> P<ImportGlobal> {
        Rc::new(ImportGlobal { id: fresh_id(), span: self.span(g.span), ident: g.ident.clone(), ty: self.ty(&g.ty) })
    }

    fn def_decl(&mut self, n: &DefDecl) -> P<DefDecl> {
        Rc::new(DefDecl { id: fresh_id(), span: self.span(n.span), ident: n.ident.clone(), ty: self.opt_type(&n.ty), value: self.expr(&n.value) })
    }

    fn data_decl(&mut self, n: &DataDecl) -> P<DataDecl> {
        Rc::new(DataDecl { id: fresh_id(), span: self.span(n.span), ident: n.ident.clone(), ty: self.opt_type(&n.ty), value: self.expr(&n.value) })
    }

    fn global_decl(&mut self, n: &GlobalDecl) -> P<GlobalDecl> {
        Rc::new(GlobalDecl {
            id: fresh_id(),
            span: self.span(n.span),
            pattern: self.pattern(&n.pattern),
            ty: self.opt_type(&n.ty),
            value: self.opt_expr(&n.value),
        })
    }

    fn memory_decl(&mut self, n: &MemoryDecl) -> P<MemoryDecl> {
        Rc::new(MemoryDecl { id: fresh_id(), span: self.span(n.span), min: n.min, max: n.max })
    }

    fn enum_variant(&mut self, n: &EnumVariant) -> P<EnumVariant> {
        Rc::new(EnumVariant {
            id: fresh_id(),
            span: self.span(n.span),
            name: n.name.clone(),
            fields: n.fields.as_ref().map(|fields| fields.iter().map(|f| self.field(f)).collect()),
        })
    }

    fn test_decl(&mut self, n: &TestDecl) -> P<TestDecl> {
        Rc::new(TestDecl {
            id: fresh_id(),
            span: self.span(n.span),
            name: n.name.clone(),
            children: n
                .children
                .iter()
                .map(|item| match item {
                    TestItem::Test(t) => TestItem::Test(self.test_decl(t)),
                    TestItem::Import(i) => TestItem::Import(self.import_decl(i)),
                    TestItem::Data(d) => TestItem::Data(self.data_decl(d)),
                    TestItem::Def(d) => TestItem::Def(self.def_decl(d)),
                    TestItem::Stmt(s) => TestItem::Stmt(self.stmt(s)),
                })
                .collect(),
        })
    }

    /// The copy of any node. A name that stands where only a name can (the
    /// name of a `TypeDecl`) stays one.
    pub fn any(&mut self, node: &AnyNode) -> AnyNode {
        if let Some(e) = node.as_expr() {
            return AnyNode::from(&self.expr(&e));
        }
        if let Some(t) = node.as_type() {
            return AnyNode::from(&self.ty(&t));
        }
        match node {
            AnyNode::List(nodes) => AnyNode::List(nodes.iter().map(|n| self.any(n)).collect()),
            AnyNode::FuncDecl(n) => AnyNode::FuncDecl(self.func_decl(n)),
            AnyNode::TypeFuncDecl(n) => AnyNode::TypeFuncDecl(self.type_func_decl(n)),
            AnyNode::FuncSignature(n) => AnyNode::FuncSignature(self.signature(n)),
            AnyNode::Field(n) => AnyNode::Field(self.field(n)),
            AnyNode::Block(n) => AnyNode::Block(self.block(n)),
            AnyNode::ArrowBody(n) => AnyNode::from(&self.body(&FuncBody::Arrow(n.clone()))),
            AnyNode::Arg(n) => AnyNode::Arg(self.arg(n)),
            AnyNode::ElifBranch(n) => AnyNode::ElifBranch(self.elif(n)),
            AnyNode::MatchArm(n) => AnyNode::MatchArm(self.arm(n)),
            AnyNode::MatchPattern(p) => AnyNode::MatchPattern(self.match_pattern(p)),
            AnyNode::MatchPatternElement(e) => AnyNode::MatchPatternElement(self.match_element(e)),
            AnyNode::MemberAccess(m) => AnyNode::MemberAccess(match m {
                MemberAccess::Type { ty } => MemberAccess::Type { ty: self.ty(ty) },
                other => other.clone(),
            }),
            AnyNode::IdentPattern(n) => AnyNode::from(&self.pattern(&Pattern::Ident(n.clone()))),
            AnyNode::TuplePattern(n) => AnyNode::from(&self.pattern(&Pattern::Tuple(n.clone()))),
            AnyNode::PatternElement(e) => {
                let Pattern::Tuple(copy) = self.pattern(&Pattern::Tuple(Rc::new(TuplePattern { id: fresh_id(), span: Span::default(), elements: vec![e.clone()] })))
                else {
                    unreachable!()
                };
                AnyNode::PatternElement(copy.elements[0].clone())
            }
            AnyNode::ValueArg(n) => AnyNode::ValueArg(Rc::new(ValueArg { id: fresh_id(), span: self.span(n.span), value: self.expr(&n.value) })),
            AnyNode::ForBinding(n) => {
                AnyNode::ForBinding(Rc::new(ForBinding { id: fresh_id(), span: self.span(n.span), value: n.value.clone(), index: n.index.clone() }))
            }
            AnyNode::ImportDecl(n) => AnyNode::ImportDecl(self.import_decl(n)),
            AnyNode::ImportItem(n) => {
                let decl = self.import_decl(&ImportDecl { id: fresh_id(), span: Span::default(), module: Str::from(""), items: vec![n.clone()] });
                AnyNode::ImportItem(decl.items[0].clone())
            }
            AnyNode::ImportFunc(n) => AnyNode::ImportFunc(self.import_func(n)),
            AnyNode::ImportTypeFunc(n) => AnyNode::ImportTypeFunc(self.import_type_func(n)),
            AnyNode::ImportGlobal(n) => AnyNode::ImportGlobal(self.import_global(n)),
            AnyNode::ExportDecl(n) => AnyNode::ExportDecl(Rc::new(ExportDecl {
                id: fresh_id(),
                span: self.span(n.span),
                name: n.name.clone(),
                item: match &n.item {
                    ExportItem::Func(f) => ExportItem::Func(self.func_decl(f)),
                    ExportItem::TypeFunc(f) => ExportItem::TypeFunc(self.type_func_decl(f)),
                    ExportItem::Global(g) => ExportItem::Global(self.global_decl(g)),
                    ExportItem::Memory(m) => ExportItem::Memory(self.memory_decl(m)),
                },
            })),
            AnyNode::TypeDecl(n) => AnyNode::TypeDecl(Rc::new(TypeDecl {
                id: fresh_id(),
                span: self.span(n.span),
                ident: Rc::new(TypeRef { id: fresh_id(), span: self.span(n.ident.span), name: n.ident.name.clone() }),
                ty: self.ty(&n.ty),
            })),
            AnyNode::EnumDecl(n) => AnyNode::EnumDecl(Rc::new(EnumDecl {
                id: fresh_id(),
                span: self.span(n.span),
                ident: n.ident.clone(),
                ident_span: n.ident_span,
                variants: n.variants.iter().map(|v| self.enum_variant(v)).collect(),
            })),
            AnyNode::EnumVariant(n) => AnyNode::EnumVariant(self.enum_variant(n)),
            AnyNode::DefDecl(n) => AnyNode::DefDecl(self.def_decl(n)),
            AnyNode::DataDecl(n) => AnyNode::DataDecl(self.data_decl(n)),
            AnyNode::GlobalDecl(n) => AnyNode::GlobalDecl(self.global_decl(n)),
            AnyNode::MemoryDecl(n) => AnyNode::MemoryDecl(self.memory_decl(n)),
            AnyNode::TestDecl(n) => AnyNode::TestDecl(self.test_decl(n)),
            // What is left is a statement that is no declaration
            other => match other.as_statement() {
                Some(s) => AnyNode::from(&self.stmt(&s)),
                None => unreachable!("cloneAst: {}", other.kind()),
            },
        }
    }
}

/// TypeScript `cloneAst(node, delta, subst, put)` (checker.ts:13993), for a
/// node of any kind. The typed forms below are what the checker calls.
pub fn clone_ast(node: &AnyNode, delta: Offset, subst: &mut Subst<'_>, put: Option<&mut HashSet<NodeId>>) -> AnyNode {
    // The two lifetimes of `Cloner` are one: borrow both for the call.
    let mut subst = |name: &str| subst(name);
    let mut put = put;
    Cloner::new(delta, &mut subst, put.as_deref_mut()).any(node)
}

/// `cloneAst` of an expression
pub fn clone_expr(e: &Expr, delta: Offset, subst: &mut Subst<'_>, put: Option<&mut HashSet<NodeId>>) -> Expr {
    let mut subst = |name: &str| subst(name);
    let mut put = put;
    Cloner::new(delta, &mut subst, put.as_deref_mut()).expr(e)
}

/// `cloneAst` of a type
pub fn clone_type(t: &Type, delta: Offset, subst: &mut Subst<'_>, put: Option<&mut HashSet<NodeId>>) -> Type {
    let mut subst = |name: &str| subst(name);
    let mut put = put;
    Cloner::new(delta, &mut subst, put.as_deref_mut()).ty(t)
}

/// `cloneAst` of a function's declaration
pub fn clone_func_decl(decl: &FuncDecl, delta: Offset, subst: &mut Subst<'_>, put: Option<&mut HashSet<NodeId>>) -> P<FuncDecl> {
    let mut subst = |name: &str| subst(name);
    let mut put = put;
    Cloner::new(delta, &mut subst, put.as_deref_mut()).func_decl(decl)
}

/// `cloneAst` of a signature
pub fn clone_signature(sig: &FuncSignature, delta: Offset, subst: &mut Subst<'_>, put: Option<&mut HashSet<NodeId>>) -> P<FuncSignature> {
    let mut subst = |name: &str| subst(name);
    let mut put = put;
    Cloner::new(delta, &mut subst, put.as_deref_mut()).signature(sig)
}

#[cfg(test)]
mod tests {
    use super::*;
    use num_bigint::BigInt;

    fn sp(start: Offset, end: Offset) -> Span {
        Span { start, end }
    }
    fn ident(name: &str, start: Offset) -> Expr {
        Expr::Ident(Rc::new(IdentExpr { id: fresh_id(), span: sp(start, start + name.len() as Offset), name: Str::from(name) }))
    }
    fn int(value: i64, param: Option<&str>, span: Span) -> Expr {
        Expr::Literal(Rc::new(LiteralExpr {
            id: fresh_id(),
            span,
            value: LiteralValue::Int { value: BigInt::from(value), radix: 10 },
            quoted: false,
            param: param.map(Str::from),
            mutable: Cell::new(false),
            data_id: Cell::new(None),
        }))
    }
    fn type_ref(name: &str, start: Offset) -> Type {
        Type::Ref(Rc::new(TypeRef { id: fresh_id(), span: sp(start, start + name.len() as Offset), name: Str::from(name) }))
    }
    fn field(name: &str, ty: Type, comptime: bool, start: Offset) -> P<Field> {
        Rc::new(Field { id: fresh_id(), span: sp(start, ty.span().end), ident: Some(Str::from(name)), ty, comptime, ident_span: Some(sp(start, start + 1)) })
    }
    fn composite(fields: Vec<P<Field>>, span: Span) -> Type {
        Type::Composite(Rc::new(CompositeType { id: fresh_id(), span, fields }))
    }

    // func f(comptime T: type, comptime n: u32, a: *T) -> [n]T {
    //   let x: T = a.*
    //   n = 3
    //   g(n:, -n, T(a))
    //   return [x; n]
    // }
    fn sample() -> P<FuncDecl> {
        let type_type = Type::TypeType(Rc::new(TypeType { id: fresh_id(), span: sp(20, 24) }));
        let u32_ = Type::Primitive(Rc::new(PrimitiveType { id: fresh_id(), span: sp(38, 41), name: Str::from("u32"), max: None, bound: None }));
        let ptr = Type::Pointer(Rc::new(PointerType { id: fresh_id(), span: sp(46, 48), pointee: type_ref("T", 47), mutable: None, optional: None }));
        let input = composite(vec![field("T", type_type, true, 16), field("n", u32_, true, 35), field("a", ptr, false, 43)], sp(6, 49));
        let output = Type::Indexed(Rc::new(IndexedType {
            id: fresh_id(),
            span: sp(53, 57),
            element: type_ref("T", 56),
            size: IndexedSize::Expr,
            length: Some(ident("n", 54)),
            specifiers: vec![],
            many_pointer: None,
            mutable: None,
            optional: None,
        }));
        let signature = Rc::new(FuncSignature { id: fresh_id(), span: sp(6, 57), input, output });
        let deref = Expr::Member(Rc::new(MemberExpr { id: fresh_id(), span: sp(73, 76), object: ident("a", 73), member: MemberAccess::Deref }));
        let let_ = Statement::Let(Rc::new(LetStmt {
            id: fresh_id(),
            span: sp(62, 76),
            pattern: Pattern::Ident(Rc::new(IdentPattern { id: fresh_id(), span: sp(66, 67), name: Str::from("x") })),
            ty: Some(type_ref("T", 69)),
            value: Some(deref),
        }));
        let assign = Statement::Assignment(Rc::new(AssignmentStmt {
            id: fresh_id(),
            span: sp(79, 84),
            target: LValue::Expr(ident("n", 79)),
            op: AssignOp::Assign,
            value: int(3, None, sp(83, 84)),
        }));
        let neg = Expr::Unary(Rc::new(UnaryExpr { id: fresh_id(), span: sp(93, 95), op: UnaryOp::Neg, operand: ident("n", 94) }));
        let construct = Expr::Call(Rc::new(CallExpr {
            id: fresh_id(),
            span: sp(97, 101),
            callee: ident("T", 97),
            args: vec![Rc::new(Arg::new(sp(99, 100), None, Some(ident("a", 99))))],
        }));
        let call = Expr::Call(Rc::new(CallExpr {
            id: fresh_id(),
            span: sp(87, 102),
            callee: ident("g", 87),
            args: vec![
                Rc::new(Arg::new(sp(89, 91), Some(Str::from("n")), None)),
                Rc::new(Arg::new(sp(93, 95), None, Some(neg))),
                Rc::new(Arg::new(sp(97, 101), None, Some(construct))),
            ],
        }));
        let call = Statement::Expression(Rc::new(ExpressionStmt { id: fresh_id(), span: sp(87, 102), expr: call }));
        let repeat = Expr::Repeat(Rc::new(RepeatExpr {
            id: fresh_id(),
            span: sp(112, 118),
            value: ident("x", 113),
            count: ident("n", 116),
            mutable: Cell::new(true),
            data_id: Cell::new(Some(112)),
        }));
        let ret = Statement::Return(Rc::new(ReturnStmt { id: fresh_id(), span: sp(105, 118), value: Some(repeat), when: None }));
        let body = FuncBody::Block(Rc::new(Block { id: fresh_id(), span: sp(58, 120), stmts: vec![let_, assign, call, ret] }));
        Rc::new(FuncDecl { id: fresh_id(), span: sp(0, 120), inline: false, ident: Some(Str::from("f")), ident_span: Some(sp(5, 6)), signature, body })
    }

    fn all_ids(node: &AnyNode) -> Vec<NodeId> {
        let mut ids = Vec::new();
        node.walk(&mut |n| {
            ids.extend(n.id());
            true
        });
        ids
    }

    #[test]
    fn entries_follow_the_properties() {
        let decl = sample();
        let node = AnyNode::from(&decl);
        assert_eq!(node.kind(), "FuncDecl");
        let keys: Vec<&str> = node.entries().iter().map(|(k, _)| *k).collect();
        assert_eq!(keys, ["signature", "body"]);
        let sig = &node.entries()[0].1;
        assert_eq!(sig.entries().iter().map(|(k, n)| (*k, n.kind())).collect::<Vec<_>>(), [("input", "CompositeType"), ("output", "IndexedType")]);
        // element before length, as the parser makes them
        let output = &sig.entries()[1].1;
        assert_eq!(output.entries().iter().map(|(k, n)| (*k, n.kind())).collect::<Vec<_>>(), [("element", "TypeRef"), ("length", "IdentExpr")]);
        // every node once, parents first
        let mut kinds = Vec::new();
        node.walk(&mut |n| {
            kinds.push(n.kind());
            true
        });
        assert_eq!(&kinds[..4], ["FuncDecl", "FuncSignature", "CompositeType", "Field"]);
        assert_eq!(kinds.iter().filter(|k| **k == "IdentExpr").count(), 9);
        assert!(kinds.contains(&"deref"));
        assert_eq!(AnyNode::list(&decl.signature.input_fields()).entries().len(), 3);
    }

    impl FuncSignature {
        fn input_fields(&self) -> Vec<P<Field>> {
            match &self.input {
                Type::Composite(c) => c.fields.clone(),
                _ => vec![],
            }
        }
    }

    #[test]
    fn a_plain_copy_is_all_new_and_moved() {
        let decl = sample();
        let before = all_ids(&AnyNode::from(&decl));
        let mut none = no_subst;
        let copy = clone_func_decl(&decl, 1000, &mut none, None);
        let after = all_ids(&AnyNode::from(&copy));
        assert_eq!(before.len(), after.len());
        let old: HashSet<NodeId> = before.iter().copied().collect();
        assert!(after.iter().all(|id| !old.contains(id)));
        assert_eq!(after.iter().collect::<HashSet<_>>().len(), after.len());
        assert_eq!(copy.span, sp(1000, 1120));
        // only a `span` is moved
        assert_eq!(copy.ident_span, Some(sp(5, 6)));
        let mut spans = Vec::new();
        AnyNode::from(&decl).walk(&mut |n| {
            spans.extend(n.span());
            true
        });
        let mut moved = Vec::new();
        AnyNode::from(&copy).walk(&mut |n| {
            moved.extend(n.span());
            true
        });
        assert_eq!(spans.iter().map(|s| sp(s.start + 1000, s.end + 1000)).collect::<Vec<_>>(), moved);
        // the marks of a literal come along
        let FuncBody::Block(block) = &copy.body else { panic!() };
        let Statement::Return(ret) = &block.stmts[3] else { panic!() };
        let Some(Expr::Repeat(repeat)) = &ret.value else { panic!() };
        assert!(repeat.mutable.get());
        assert_eq!(repeat.data_id.get(), Some(112));
    }

    #[test]
    fn names_are_replaced() {
        let decl = sample();
        // T is a type the caller wrote, n the number 8
        let inner = type_ref("Inner", 500);
        let given = Type::Pointer(Rc::new(PointerType { id: fresh_id(), span: sp(499, 505), pointee: inner.clone(), mutable: None, optional: None }));
        let eight = int(8, Some("n"), sp(0, 0));
        let mut subst = |name: &str| match name {
            "T" => Some(ExprOrType::Type(given.clone())),
            "n" => Some(ExprOrType::Expr(eight.clone())),
            _ => None,
        };
        let mut put = HashSet::default();
        let copy = clone_func_decl(&decl, 1000, &mut subst, Some(&mut put));

        // a: *T is a: **Inner, the node new and at T's place, its parts shared
        let Type::Composite(input) = &copy.signature.input else { panic!() };
        assert_eq!(input.fields.len(), 3);
        let Type::Pointer(a) = &input.fields[2].ty else { panic!() };
        let Type::Pointer(put_in) = &a.pointee else { panic!() };
        assert_eq!(put_in.span, sp(1047, 1048));
        assert_ne!(put_in.id, given.id());
        assert!(put.contains(&put_in.id));
        assert_eq!(put_in.pointee.id(), inner.id());

        // [n]T: the length is the number, at n's place, a copy
        let Type::Indexed(output) = &copy.signature.output else { panic!() };
        let Some(Expr::Literal(length)) = &output.length else { panic!() };
        assert_eq!(length.span, sp(1054, 1055));
        assert_eq!(length.param.as_deref(), Some("n"));
        assert_ne!(length.id, eight.id());
        assert!(put.contains(&length.id));
        assert!(put.contains(&output.element.id()));

        let FuncBody::Block(block) = &copy.body else { panic!() };
        // n = 3 keeps its name
        let Statement::Assignment(assign) = &block.stmts[1] else { panic!() };
        let LValue::Expr(Expr::Ident(target)) = &assign.target else { panic!() };
        assert_eq!((&*target.name, target.span), ("n", sp(1079, 1080)));
        // g(n:, -n, T(a))
        let Statement::Expression(stmt) = &block.stmts[2] else { panic!() };
        let Expr::Call(call) = &stmt.expr else { panic!() };
        // the shorthand has the number for a value, at the argument's place
        let Some(Expr::Literal(short)) = &call.args[0].value else { panic!() };
        assert_eq!(short.span, sp(1089, 1091));
        assert_eq!(call.args[0].name.as_deref(), Some("n"));
        // -n is one literal, -8, over the whole of it
        let Some(Expr::Literal(negated)) = &call.args[1].value else { panic!() };
        assert_eq!(negated.value, LiteralValue::Int { value: BigInt::from(-8), radix: 10 });
        assert_eq!(negated.span, sp(1093, 1095));
        // T(a): the callee is the type, as an expression
        let Some(Expr::Call(construct)) = &call.args[2].value else { panic!() };
        let Expr::Type(callee) = &construct.callee else { panic!() };
        assert_eq!(callee.span, sp(1097, 1098));
        assert_eq!(callee.ty.kind(), "PointerType");
        assert!(put.contains(&callee.ty.id()));
        // 4 names of T, and n in the length, the count and -n: not the shorthand's
        assert_eq!(put.len(), 7);

        // the generic itself is as it was
        let Type::Composite(input) = &decl.signature.input else { panic!() };
        let Type::Pointer(a) = &input.fields[2].ty else { panic!() };
        assert_eq!(a.pointee.kind(), "TypeRef");
    }

    #[test]
    fn negations_of_a_given_number() {
        let annotated = |operand: Expr| {
            Expr::Annotation(Rc::new(AnnotationExpr { id: fresh_id(), span: sp(11, 16), expr: operand, ty: type_ref("X", 15) }))
        };
        let neg = |operand: Expr| UnaryExpr { id: fresh_id(), span: sp(10, 16), op: UnaryOp::Neg, operand };
        // a literal that is no parameter's number is left alone
        assert!(negated_number(&neg(int(8, None, sp(11, 12)))).is_none());
        assert!(negated_number(&neg(ident("x", 11))).is_none());
        // -(8: X) is (-8): X
        let Some(Expr::Annotation(a)) = negated_number(&neg(annotated(int(8, Some("n"), sp(11, 12))))) else { panic!() };
        assert_eq!(a.span, sp(10, 16));
        let Expr::Literal(lit) = &a.expr else { panic!() };
        assert_eq!(lit.span, sp(10, 12));
        assert_eq!(lit.value, LiteralValue::Int { value: BigInt::from(-8), radix: 10 });
        // a float's own f32 is negated with it
        let float = Expr::Literal(Rc::new(LiteralExpr {
            id: fresh_id(),
            span: sp(11, 14),
            value: LiteralValue::Float { value: 1.5, f32: Some(1.5) },
            quoted: false,
            param: Some(Str::from("n")),
            mutable: Cell::new(false),
            data_id: Cell::new(None),
        }));
        let Some(Expr::Literal(lit)) = negated_number(&neg(float)) else { panic!() };
        assert_eq!(lit.value, LiteralValue::Float { value: -1.5, f32: Some(-1.5) });
    }

    #[test]
    fn any_node_is_copied() {
        let decl = sample();
        let mut none = no_subst;
        let copy = clone_ast(&AnyNode::from(&decl.signature), 10, &mut none, None);
        assert_eq!(copy.kind(), "FuncSignature");
        assert_eq!(copy.span(), Some(sp(16, 67)));
        let FuncBody::Block(block) = &decl.body else { panic!() };
        let copy = clone_ast(&AnyNode::list(&block.stmts), 10, &mut none, None);
        assert_eq!(copy.entries().iter().map(|(_, n)| n.kind()).collect::<Vec<_>>(), ["LetStmt", "AssignmentStmt", "ExpressionStmt", "ReturnStmt"]);
    }
}
