//! The AST as JSON: what `encantis ast` prints, and what the spec's
//! `json ast` blocks hold.
//!
//! The first is TypeScript's `JSON.stringify(module, bigintReplacer)`: every
//! property the parser's actions write, in the order they write them, a
//! bigint as a string, the bytes of a string as an object of its indices
//! (which is what `JSON.stringify` makes of a `Uint8Array`). The second is
//! `stripSpans` of `spec/spec.test.ts`: the same without `span` and
//! `identSpan`, and the bytes of a string as its text where they are UTF-8
//! and as `x"hex"` where they are not.

use crate::hash::HashMap;

use serde_json::{Map, Value};

use crate::ast::*;
use crate::parser::{Node, PostfixOp};

/// The module as `encantis ast` prints it, source positions included.
pub fn module_to_json(module: &Module) -> Value {
    Json::new(true).with_defs(module).module(module)
}

/// The module as a `json ast` block of the spec has it, without source positions.
pub fn module_to_spec_json(module: &Module) -> Value {
    Json::new(false).with_defs(module).module(module)
}

/// What a parse from another rule than `Module` gave, as `encantis ast` prints it.
pub fn node_to_json(node: &Node) -> Value {
    Json::new(true).node(node)
}

/// What a parse from another rule than `Module` gave, as a `json ast` block has it.
pub fn node_to_spec_json(node: &Node) -> Value {
    Json::new(false).node(node)
}

/// A number as `JSON.stringify` writes it: no fraction where there is none
/// (and so no sign on a zero), `null` for what is not finite.
fn num(n: f64) -> Value {
    if !n.is_finite() {
        return Value::Null;
    }
    if n.fract() == 0.0 && n.abs() < 9.0e15 {
        return Value::from(n as i64);
    }
    serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)
}

fn opt_str(s: &Option<Str>) -> Value {
    match s {
        Some(s) => Value::from(&**s),
        None => Value::Null,
    }
}

struct Json {
    spans: bool,
    /// Where a def's value was put in for its name: the offset of the name,
    /// and of the def's declaration
    uses: HashMap<Offset, Offset>,
    /// For the literal of each def's value, by the offset of the def's
    /// declaration: whether it is `mut`, and whether its `dataId` was
    /// written before its `mut`. A use of the def is a copy of it, with its
    /// properties in the order the def's are.
    defs: HashMap<Offset, (bool, bool)>,
}

struct Obj<'a> {
    json: &'a Json,
    map: Map<String, Value>,
}

impl Obj<'_> {
    fn put(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.map.insert(key.to_string(), value.into());
        self
    }

    fn put_if(self, condition: bool, key: &str, value: impl Into<Value>) -> Self {
        if condition {
            self.put(key, value)
        } else {
            self
        }
    }

    fn opt(self, key: &str, value: Option<Value>) -> Self {
        match value {
            Some(value) => self.put(key, value),
            None => self,
        }
    }

    fn at(self, key: &str, span: Span) -> Self {
        if !self.json.spans {
            return self;
        }
        let mut map = Map::new();
        map.insert("start".into(), Value::from(span.start));
        map.insert("end".into(), Value::from(span.end));
        self.put(key, Value::Object(map))
    }

    fn span(self, span: Span) -> Self {
        self.at("span", span)
    }

    /// `mut` and `dataId`, which are written onto a literal after its span
    fn marks(self, mutable: bool, data_id: Option<Offset>, span: Span) -> Self {
        let data_id_first = mutable && data_id.is_some() && self.json.data_id_first(span);
        let data_id = data_id.map(Value::from);
        if data_id_first {
            self.opt("dataId", data_id).put("mut", true)
        } else {
            self.put_if(mutable, "mut", true).opt("dataId", data_id)
        }
    }

    fn done(self) -> Value {
        Value::Object(self.map)
    }
}

impl Json {
    fn new(spans: bool) -> Json {
        Json { spans, uses: HashMap::default(), defs: HashMap::default() }
    }

    /// Whether a `mut` literal at `span` has its `dataId` before its `mut`:
    /// a copy of a def's literal that `mut` was written before, where the
    /// def's own is not `mut`, and a copy of a def's literal that is so.
    fn data_id_first(&self, span: Span) -> bool {
        match self.uses.get(&span.start).and_then(|decl| self.defs.get(decl)) {
            Some((true, data_id_first)) => *data_id_first,
            Some((false, _)) => true,
            None => false,
        }
    }

    fn with_defs(mut self, module: &Module) -> Json {
        self.uses = module.def_uses.iter().map(|u| (u.at, u.decl)).collect();
        for decl in &module.decls {
            match decl {
                Declaration::Def(d) => self.def(d),
                Declaration::Test(t) => self.test_defs(t),
                _ => {}
            }
        }
        self
    }

    fn test_defs(&mut self, test: &TestDecl) {
        for item in &test.children {
            match item {
                TestItem::Def(d) => self.def(d),
                TestItem::Test(t) => self.test_defs(t),
                _ => {}
            }
        }
    }

    fn def(&mut self, def: &DefDecl) {
        let mut value = &def.value;
        while let Expr::Annotation(a) = value {
            value = &a.expr;
        }
        let mutable = match value {
            Expr::Literal(e) => e.mutable.get(),
            Expr::Array(e) => e.mutable.get(),
            Expr::Repeat(e) => e.mutable.get(),
            _ => return,
        };
        // The defs are met in the order they are declared, so what this
        // one's value is a copy of is known.
        let data_id_first = mutable && self.data_id_first(value.span());
        self.defs.insert(def.span.start, (mutable, data_id_first));
    }

    fn obj(&self, kind: &str) -> Obj<'_> {
        Obj { json: self, map: Map::new() }.put("kind", kind)
    }

    fn bare(&self) -> Obj<'_> {
        Obj { json: self, map: Map::new() }
    }

    fn list<T>(&self, items: &[T], f: impl Fn(&Self, &T) -> Value) -> Value {
        Value::Array(items.iter().map(|item| f(self, item)).collect())
    }

    fn opt<T>(&self, item: &Option<T>, f: impl Fn(&Self, &T) -> Value) -> Value {
        match item {
            Some(item) => f(self, item),
            None => Value::Null,
        }
    }

    fn bytes(&self, bytes: &[u8]) -> Value {
        if self.spans {
            // JSON.stringify of a Uint8Array
            let mut map = Map::new();
            for (i, b) in bytes.iter().enumerate() {
                map.insert(i.to_string(), Value::from(*b));
            }
            return Value::Object(map);
        }
        match std::str::from_utf8(bytes) {
            Ok(text) => Value::from(text.strip_prefix('\u{feff}').unwrap_or(text)),
            Err(_) => Value::from(format!("x\"{}\"", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>())),
        }
    }

    // ------------------------------------------------------------------
    // Module and declarations
    // ------------------------------------------------------------------

    fn module(&self, m: &Module) -> Value {
        let o = self.obj("Module").put("decls", self.list(&m.decls, Self::declaration)).span(m.span);
        if m.def_uses.is_empty() {
            return o.done();
        }
        let uses = m.def_uses.iter().map(|u| self.bare().put("decl", u.decl).put("at", u.at).done()).collect::<Vec<_>>();
        o.put("defUses", uses).done()
    }

    fn declaration(&self, d: &Declaration) -> Value {
        match d {
            Declaration::Import(d) => self.import_decl(d),
            Declaration::Export(d) => self
                .obj("ExportDecl")
                .put("name", &*d.name)
                .put(
                    "item",
                    match &d.item {
                        ExportItem::Func(f) => self.func_decl(f),
                        ExportItem::TypeFunc(f) => self.type_func_decl(f),
                        ExportItem::Global(g) => self.global_decl(g),
                        ExportItem::Memory(m) => self.memory_decl(m),
                    },
                )
                .span(d.span)
                .done(),
            Declaration::Func(d) => self.func_decl(d),
            Declaration::TypeFunc(d) => self.type_func_decl(d),
            Declaration::Type(d) => self.obj("TypeDecl").put("ident", self.type_ref(&d.ident)).put("type", self.ty(&d.ty)).span(d.span).done(),
            Declaration::Enum(d) => self
                .obj("EnumDecl")
                .put("ident", &*d.ident)
                .at("identSpan", d.ident_span)
                .put("variants", self.list(&d.variants, |j, v| j.enum_variant(v)))
                .span(d.span)
                .done(),
            Declaration::Data(d) => self
                .obj("DataDecl")
                .put("ident", &*d.ident)
                .opt("type", d.ty.as_ref().map(|t| self.ty(t)))
                .put("value", self.expr(&d.value))
                .span(d.span)
                .done(),
            Declaration::Def(d) => self.def_decl(d),
            Declaration::Global(d) => self.global_decl(d),
            Declaration::Memory(d) => self.memory_decl(d),
            Declaration::Test(d) => self.test_decl(d),
        }
    }

    fn def_decl(&self, d: &DefDecl) -> Value {
        self.obj("DefDecl")
            .put("ident", &*d.ident)
            .opt("type", d.ty.as_ref().map(|t| self.ty(t)))
            .put("value", self.expr(&d.value))
            .span(d.span)
            .done()
    }

    fn import_decl(&self, d: &ImportDecl) -> Value {
        self.obj("ImportDecl").put("module", &*d.module).put("items", self.list(&d.items, |j, i| j.import_item(i))).span(d.span).done()
    }

    fn import_item(&self, i: &ImportItem) -> Value {
        self.obj("ImportItem").put("name", &*i.name).put("item", self.import_item_kind(&i.item)).span(i.span).done()
    }

    fn import_item_kind(&self, item: &ImportItemKind) -> Value {
        match item {
            ImportItemKind::Func(f) => {
                self.obj("ImportFunc").put("ident", opt_str(&f.ident)).put("signature", self.signature(&f.signature)).span(f.span).done()
            }
            ImportItemKind::TypeFunc(f) => {
                self.obj("ImportTypeFunc").put("ident", &*f.ident).put("params", self.list(&f.params, |j, p| j.field(p))).span(f.span).done()
            }
            ImportItemKind::Global(g) => self.obj("ImportGlobal").put("ident", &*g.ident).put("type", self.ty(&g.ty)).span(g.span).done(),
        }
    }

    fn func_decl(&self, d: &FuncDecl) -> Value {
        let o = self.obj("FuncDecl").put("inline", d.inline).put("ident", opt_str(&d.ident));
        let o = match d.ident_span {
            Some(span) => o.at("identSpan", span),
            None => o,
        };
        o.put("signature", self.signature(&d.signature)).put("body", self.func_body(&d.body)).span(d.span).done()
    }

    fn type_func_decl(&self, d: &TypeFuncDecl) -> Value {
        self.obj("TypeFuncDecl")
            .put("ident", &*d.ident)
            .put("params", self.list(&d.params, |j, p| j.field(p)))
            .put("body", self.ty(&d.body))
            .span(d.span)
            .done()
    }

    fn signature(&self, s: &FuncSignature) -> Value {
        self.obj("FuncSignature").put("input", self.ty(&s.input)).put("output", self.ty(&s.output)).span(s.span).done()
    }

    fn field(&self, f: &Field) -> Value {
        let o = self.obj("Field");
        let o = if f.comptime {
            let o = o.put("comptime", true).put("ident", opt_str(&f.ident));
            match f.ident_span {
                Some(span) => o.at("identSpan", span),
                None => o,
            }
        } else {
            o.put("ident", opt_str(&f.ident))
        };
        o.put("type", self.ty(&f.ty)).span(f.span).done()
    }

    fn func_body(&self, b: &FuncBody) -> Value {
        match b {
            FuncBody::Block(b) => self.obj("Block").put("stmts", self.list(&b.stmts, Self::statement)).span(b.span).done(),
            FuncBody::Arrow(b) => self.obj("ArrowBody").put("expr", self.expr(&b.expr)).span(b.span).done(),
        }
    }

    fn enum_variant(&self, v: &EnumVariant) -> Value {
        self.obj("EnumVariant")
            .put("name", &*v.name)
            .put("fields", self.opt(&v.fields, |j, fields| j.list(fields, |j, f| j.field(f))))
            .span(v.span)
            .done()
    }

    fn global_decl(&self, d: &GlobalDecl) -> Value {
        self.obj("GlobalDecl")
            .put("pattern", self.pattern(&d.pattern))
            .put("type", self.opt(&d.ty, Self::ty))
            .put("value", self.opt(&d.value, Self::expr))
            .span(d.span)
            .done()
    }

    fn memory_decl(&self, d: &MemoryDecl) -> Value {
        self.obj("MemoryDecl").put("min", d.min.map_or(Value::Null, num)).put("max", d.max.map_or(Value::Null, num)).span(d.span).done()
    }

    fn test_decl(&self, d: &TestDecl) -> Value {
        self.obj("TestDecl").put("name", opt_str(&d.name)).put("children", self.list(&d.children, Self::test_item)).span(d.span).done()
    }

    fn test_item(&self, item: &TestItem) -> Value {
        match item {
            TestItem::Test(d) => self.test_decl(d),
            TestItem::Import(d) => self.import_decl(d),
            TestItem::Data(d) => self.declaration(&Declaration::Data(d.clone())),
            TestItem::Def(d) => self.def_decl(d),
            TestItem::Stmt(s) => self.statement(s),
        }
    }

    // ------------------------------------------------------------------
    // Statements
    // ------------------------------------------------------------------

    fn statement(&self, s: &Statement) -> Value {
        match s {
            Statement::Func(s) => self.func_decl(s),
            Statement::TypeFunc(s) => self.type_func_decl(s),
            Statement::Let(s) => self
                .obj("LetStmt")
                .put("pattern", self.pattern(&s.pattern))
                .put("type", self.opt(&s.ty, Self::ty))
                .put("value", self.opt(&s.value, Self::expr))
                .span(s.span)
                .done(),
            Statement::Set(s) => self
                .obj("SetStmt")
                .put("pattern", self.pattern(&s.pattern))
                .put("type", self.opt(&s.ty, Self::ty))
                .put("value", self.expr(&s.value))
                .span(s.span)
                .done(),
            Statement::While(s) => {
                self.obj("WhileStmt").put("condition", self.expr(&s.condition)).put("body", self.func_body(&s.body)).span(s.span).done()
            }
            Statement::For(s) => self
                .obj("ForStmt")
                .put("binding", self.for_binding(&s.binding))
                .put("iterable", self.expr(&s.iterable))
                .put("body", self.func_body(&s.body))
                .span(s.span)
                .done(),
            Statement::Loop(s) => self.obj("LoopStmt").put("body", self.func_body(&s.body)).span(s.span).done(),
            Statement::Return(s) => self
                .obj("ReturnStmt")
                .put("value", self.opt(&s.value, Self::expr))
                .put("when", self.opt(&s.when, Self::expr))
                .span(s.span)
                .done(),
            Statement::Break(s) => self.obj("BreakStmt").put("when", self.opt(&s.when, Self::expr)).span(s.span).done(),
            Statement::Defer(s) => self.obj("DeferStmt").put("expr", self.expr(&s.expr)).span(s.span).done(),
            Statement::Continue(s) => self.obj("ContinueStmt").put("when", self.opt(&s.when, Self::expr)).span(s.span).done(),
            Statement::Assert(s) => self.obj("AssertStmt").put("expr", self.expr(&s.expr)).span(s.span).done(),
            Statement::Assignment(s) => self
                .obj("AssignmentStmt")
                .put(
                    "target",
                    match &s.target {
                        LValue::Expr(e) => self.expr(e),
                        LValue::Pattern(p) => self.pattern(p),
                    },
                )
                .put("op", s.op.as_str())
                .put("value", self.expr(&s.value))
                .span(s.span)
                .done(),
            Statement::Expression(s) => self.obj("ExpressionStmt").put("expr", self.expr(&s.expr)).span(s.span).done(),
        }
    }

    fn for_binding(&self, b: &ForBinding) -> Value {
        self.obj("ForBinding").put("value", &*b.value).put("index", opt_str(&b.index)).span(b.span).done()
    }

    fn pattern(&self, p: &Pattern) -> Value {
        match p {
            Pattern::Ident(p) => self.obj("IdentPattern").put("name", &*p.name).span(p.span).done(),
            Pattern::Tuple(p) => self.obj("TuplePattern").put("elements", self.list(&p.elements, Self::pattern_element)).span(p.span).done(),
        }
    }

    fn pattern_element(&self, e: &PatternElement) -> Value {
        match e.kind() {
            PatternElementKind::Positional { pattern } => self.obj("positional").put("pattern", self.pattern(pattern)).done(),
            PatternElementKind::Named { field, binding, span } => {
                self.obj("named").put("field", &**field).put("binding", opt_str(binding)).span(*span).done()
            }
        }
    }

    // ------------------------------------------------------------------
    // Expressions
    // ------------------------------------------------------------------

    fn expr(&self, e: &Expr) -> Value {
        match e {
            Expr::Binary(e) => self
                .obj("BinaryExpr")
                .put("op", e.op.as_str())
                .put("left", self.expr(&e.left))
                .put("right", self.expr(&e.right))
                .span(e.span)
                .done(),
            Expr::Unary(e) => self.obj("UnaryExpr").put("op", e.op.as_str()).put("operand", self.expr(&e.operand)).span(e.span).done(),
            Expr::Cast(e) => self.obj("CastExpr").put("expr", self.expr(&e.expr)).put("type", self.ty(&e.ty)).span(e.span).done(),
            Expr::Annotation(e) => {
                self.obj("AnnotationExpr").put("expr", self.expr(&e.expr)).put("type", self.ty(&e.ty)).span(e.span).done()
            }
            Expr::Call(e) => {
                self.obj("CallExpr").put("callee", self.expr(&e.callee)).put("args", self.list(&e.args, |j, a| j.arg(a))).span(e.span).done()
            }
            Expr::Member(e) => self
                .obj("MemberExpr")
                .put("object", self.expr(&e.object))
                .put(
                    "member",
                    match &e.member {
                        MemberAccess::Field { name } => self.obj("field").put("name", &**name).done(),
                        MemberAccess::Index { value } => self.obj("index").put("value", num(*value)).done(),
                        MemberAccess::Deref => self.obj("deref").done(),
                        MemberAccess::Type { ty } => self.obj("type").put("type", self.ty(ty)).done(),
                    },
                )
                .span(e.span)
                .done(),
            Expr::Index(e) => self.obj("IndexExpr").put("object", self.expr(&e.object)).put("index", self.expr(&e.index)).span(e.span).done(),
            Expr::Slice(e) => self
                .obj("SliceExpr")
                .put("object", self.expr(&e.object))
                .put("start", self.opt(&e.start, Self::expr))
                .put("end", self.opt(&e.end, Self::expr))
                .span(e.span)
                .done(),
            Expr::Coalesce(e) => {
                self.obj("CoalesceExpr").put("expr", self.expr(&e.expr)).put("fallback", self.expr(&e.fallback)).span(e.span).done()
            }
            Expr::Ident(e) => self.obj("IdentExpr").put("name", &*e.name).span(e.span).done(),
            Expr::Type(e) => self.obj("TypeExpr").put("type", self.ty(&e.ty)).span(e.span).done(),
            Expr::Literal(e) => self
                .obj("LiteralExpr")
                .put("value", self.literal_value(&e.value))
                .put_if(e.quoted, "quoted", true)
                .opt("param", e.param.as_ref().map(|p| Value::from(&**p)))
                .span(e.span)
                .marks(e.mutable.get(), e.data_id.get(), e.span)
                .done(),
            Expr::Array(e) => self
                .obj("ArrayExpr")
                .put("elements", self.list(&e.elements, Self::expr))
                .put_if(e.template, "template", true)
                .span(e.span)
                .marks(e.mutable.get(), e.data_id.get(), e.span)
                .done(),
            Expr::Repeat(e) => self
                .obj("RepeatExpr")
                .put("value", self.expr(&e.value))
                .put("count", self.expr(&e.count))
                .span(e.span)
                .marks(e.mutable.get(), e.data_id.get(), e.span)
                .done(),
            Expr::If(e) => self
                .obj("IfExpr")
                .put("pattern", self.opt(&e.pattern, Self::match_pattern))
                .put("condition", self.expr(&e.condition))
                .put("thenBranch", self.func_body(&e.then_branch))
                .put("elifs", self.list(&e.elifs, |j, elif| j.elif(elif)))
                .put("else_", self.opt(&e.else_, Self::func_body))
                .span(e.span)
                .done(),
            Expr::Match(e) => self
                .obj("MatchExpr")
                .put("subject", self.expr(&e.subject))
                .put("arms", self.list(&e.arms, |j, arm| j.match_arm(arm)))
                .span(e.span)
                .done(),
            Expr::Tuple(e) => self
                .obj("TupleExpr")
                .put("elements", self.list(&e.elements, |j, a| j.arg(a)))
                .put_if(e.quoted, "quoted", true)
                .span(e.span)
                .put_if(e.mutable.get(), "mut", true)
                .done(),
            Expr::Group(e) => self.obj("GroupExpr").put("expr", self.expr(&e.expr)).span(e.span).done(),
            Expr::Sizeof(e) => self.obj("SizeofExpr").put("type", self.ty(&e.ty)).span(e.span).done(),
            Expr::SizeofData(e) => self.obj("SizeofDataExpr").span(e.span).done(),
        }
    }

    fn literal_value(&self, v: &LiteralValue) -> Value {
        match v {
            LiteralValue::Int { value, radix } => self.obj("int").put("value", value.to_string()).put("radix", *radix).done(),
            LiteralValue::Float { value, f32 } => self.obj("float").put("value", num(*value)).opt("f32", f32.map(num)).done(),
            LiteralValue::String { bytes } => self.obj("string").put("bytes", self.bytes(bytes)).done(),
            LiteralValue::Bool { value } => self.obj("bool").put("value", *value).done(),
        }
    }

    fn arg(&self, a: &Arg) -> Value {
        self.obj("Arg").put("name", opt_str(&a.name)).put("value", self.opt(&a.value, Self::expr)).span(a.span).done()
    }

    fn elif(&self, e: &ElifBranch) -> Value {
        self.obj("ElifBranch")
            .put("pattern", self.opt(&e.pattern, Self::match_pattern))
            .put("condition", self.expr(&e.condition))
            .put("thenBranch", self.func_body(&e.then_branch))
            .span(e.span)
            .done()
    }

    fn match_arm(&self, arm: &MatchArm) -> Value {
        self.obj("MatchArm")
            .put("patterns", self.list(&arm.patterns, Self::match_pattern))
            .put(
                "body",
                match &arm.body {
                    ArmBody::Body(body) => self.func_body(body),
                    ArmBody::Expr(expr) => self.expr(expr),
                },
            )
            .span(arm.span)
            .done()
    }

    fn match_pattern(&self, p: &MatchPattern) -> Value {
        match p.kind() {
            MatchPatternKind::Constructor { ty, elements, span } => self
                .obj("constructor")
                .put("type", &**ty)
                .put("elements", self.list(elements, Self::match_pattern_element))
                .span(*span)
                .done(),
            MatchPatternKind::Tuple { elements, quoted } => {
                self.obj("tuple").put("elements", self.list(elements, Self::match_pattern_element)).put_if(*quoted, "quoted", true).done()
            }
            MatchPatternKind::Variant { ty, span } => self.obj("variant").put("type", &**ty).span(*span).done(),
            MatchPatternKind::Binding { name, span } => self.obj("binding").put("name", &**name).span(*span).done(),
            MatchPatternKind::Literal { value } => self.obj("literal").put("value", self.literal_value(value)).done(),
            MatchPatternKind::Wildcard => self.obj("wildcard").done(),
        }
    }

    fn match_pattern_element(&self, e: &MatchPatternElement) -> Value {
        match e {
            MatchPatternElement::Named { field, pattern, span } => {
                self.obj("named").put("field", &**field).span(*span).put("pattern", self.match_pattern(pattern)).done()
            }
            MatchPatternElement::NamedShort { field, span } => self.obj("namedShort").put("field", &**field).span(*span).done(),
            MatchPatternElement::Positional { pattern } => self.obj("positional").put("pattern", self.match_pattern(pattern)).done(),
        }
    }

    // ------------------------------------------------------------------
    // Types
    // ------------------------------------------------------------------

    fn type_ref(&self, r: &TypeRef) -> Value {
        self.obj("TypeRef").put("name", &*r.name).span(r.span).done()
    }

    fn ty(&self, t: &Type) -> Value {
        match t {
            Type::Primitive(t) => self
                .obj("PrimitiveType")
                .put("name", &*t.name)
                .opt("max", t.max.map(num))
                .opt("bound", t.bound.as_ref().map(|b| self.expr(b)))
                .span(t.span)
                .done(),
            Type::Pointer(t) => self
                .obj("PointerType")
                .put("pointee", self.ty(&t.pointee))
                .opt("mutable", t.mutable.map(Value::from))
                .opt("optional", t.optional.map(Value::from))
                .span(t.span)
                .done(),
            Type::Indexed(t) => self
                .obj("IndexedType")
                .put("element", self.ty(&t.element))
                .put("size", indexed_size(&t.size))
                .opt("length", t.length.as_ref().map(|l| self.expr(l)))
                .put("specifiers", self.list(&t.specifiers, Self::specifier))
                .opt("mutable", t.mutable.map(Value::from))
                .opt("optional", t.optional.map(Value::from))
                .span(t.span)
                .opt("manyPointer", t.many_pointer.map(Value::from))
                .done(),
            Type::Composite(t) => self.obj("CompositeType").put("fields", self.list(&t.fields, |j, f| j.field(f))).span(t.span).done(),
            Type::ComptimeInt(t) => self.obj("ComptimeIntType").put("value", t.value.to_string()).span(t.span).done(),
            Type::ComptimeFloat(t) => self.obj("ComptimeFloatType").put("value", num(t.value)).span(t.span).done(),
            Type::Ref(t) => self.type_ref(t),
            Type::Apply(t) => self
                .obj("TypeApply")
                .put("name", &*t.name)
                .put(
                    "args",
                    self.list(&t.args, |j, a| match a {
                        TypeArg::Type(t) => j.ty(t),
                        TypeArg::Value(v) => j.value_arg(v),
                    }),
                )
                .span(t.span)
                .done(),
            Type::TypeType(t) => self.obj("TypeType").span(t.span).done(),
            // Never parsed: the resolved type it holds is the checker's
            Type::Bound(t) => self.obj("BoundType").put("name", &*t.name).span(t.span).done(),
            Type::Func(t) => self.obj("FuncType").put("input", self.ty(&t.input)).put("output", self.ty(&t.output)).span(t.span).done(),
            Type::Host(t) => self.obj("HostType").span(t.span).done(),
            Type::Optional(t) => self.obj("OptionalType").put("type", self.ty(&t.ty)).span(t.span).done(),
        }
    }

    fn value_arg(&self, v: &ValueArg) -> Value {
        self.obj("ValueArg").put("value", self.expr(&v.value)).span(v.span).done()
    }

    fn specifier(&self, s: &IndexSpecifier) -> Value {
        self.obj(match s {
            IndexSpecifier::Null => "null",
            IndexSpecifier::Prefix => "prefix",
        })
        .done()
    }

    // ------------------------------------------------------------------
    // What the other rules give
    // ------------------------------------------------------------------

    fn node(&self, node: &Node) -> Value {
        match node {
            Node::Null => Value::Null,
            Node::Str(s) => Value::from(s.as_str()),
            Node::Num(n) => num(*n),
            Node::Byte(b) => self.bare().put("byte", *b).done(),
            Node::List(list) => self.list(list, Self::node),
            Node::Module(m) => Json::new(self.spans).with_defs(m).module(m),
            Node::Decl(d) => match d {
                Declaration::Test(t) => {
                    let mut json = Json::new(self.spans);
                    json.test_defs(t);
                    json.declaration(d)
                }
                _ => self.declaration(d),
            },
            Node::Stmt(s) => self.statement(s),
            Node::Expr(e) => self.expr(e),
            Node::Type(t) => self.ty(t),
            Node::Body(b) => self.func_body(b),
            Node::Pattern(p) => self.pattern(p),
            Node::PatternWithType(p) => self
                .obj("PatternWithType")
                .put("pattern", self.pattern(&p.pattern))
                .put("type", self.opt(&p.ty, Self::ty))
                .span(p.span)
                .done(),
            Node::PatternElem(e) => self.pattern_element(e),
            Node::MatchPattern(p) => self.match_pattern(p),
            Node::MatchPatternElem(e) => self.match_pattern_element(e),
            Node::MatchArm(arm) => self.match_arm(arm),
            Node::Elif(e) => self.elif(e),
            Node::ForBinding(b) => self.for_binding(b),
            Node::Arg(a) => self.arg(a),
            Node::Field(f) => self.field(f),
            Node::EnumVariant(v) => self.enum_variant(v),
            Node::ImportItem(i) => self.import_item(i),
            Node::Import(i) => self.import_item_kind(i),
            Node::Signature(s) => self.signature(s),
            Node::ValueArg(v) => self.value_arg(v),
            Node::Suffix(op) => match op {
                PostfixOp::Field { name } => self.obj("field").put("name", &**name).done(),
                PostfixOp::TupleIndex { value } => self.obj("tupleIndex").put("value", num(*value)).done(),
                PostfixOp::Deref => self.obj("deref").done(),
                PostfixOp::TypePun { ty } => self.obj("typePun").put("type", self.ty(ty)).done(),
                PostfixOp::Index { expr } => self.obj("index").put("expr", self.expr(expr)).done(),
                PostfixOp::Slice { start, end } => {
                    self.obj("slice").put("start", self.opt(start, Self::expr)).put("end", self.opt(end, Self::expr)).done()
                }
                PostfixOp::Call { args } => self.obj("call").put("args", self.list(args, |j, a| j.arg(a))).done(),
            },
            Node::Framings(f) => {
                self.bare().put("size", indexed_size(&f.size)).put("specifiers", self.list(&f.specifiers, Self::specifier)).done()
            }
            Node::Specifier(s) => self.specifier(s),
        }
    }
}

fn indexed_size(size: &IndexedSize) -> Value {
    match size {
        IndexedSize::Number(n) => num(*n),
        IndexedSize::Numbers(ns) => Value::Array(ns.iter().map(|n| num(*n)).collect()),
        IndexedSize::Inferred => Value::from("inferred"),
        IndexedSize::Comptime => Value::from("comptime"),
        IndexedSize::Expr => Value::from("expr"),
        IndexedSize::None => Value::Null,
    }
}
