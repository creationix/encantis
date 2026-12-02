//! The semantic actions: the port of `packages/compiler/encantis-actions.ts`.
//! Each rule of the grammar has the action of its name there (`ImportDecl_group`
//! is `import_decl_group`), which makes the AST node of a node of the tree
//! the matcher gives. A rule with no action and one child is its child.
//!
//! The actions run after the whole text has matched, in the order the
//! TypeScript ones do: that order is what decides which literal error is the
//! first, and the order of a module's `def_uses`.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use num_bigint::BigInt;
use num_traits::{ToPrimitive, Zero};

use super::grammar::Rule;
use super::ohm::{Cst, Ctor};
use super::regex::is_space;
use crate::ast::*;

/// What an action throws.
pub(super) enum Thrown {
    /// A literal the grammar accepts but the language does not: '' or an
    /// escape that names no character. parse() reports it where it is written.
    Literal { message: String, span: Span },
    /// Any other error
    Error(String),
}

type R<T> = Result<T, Thrown>;

fn literal_error<T>(message: String, span: Span) -> R<T> {
    Err(Thrown::Literal { message, span })
}

/// What a rule gives when a parse starts from it: TypeScript's `toAST()` of
/// its node, which is an AST node for most rules and for the others a name,
/// a list, or one of the records the actions pass among themselves.
#[derive(Debug)]
pub enum Node {
    Null,
    Str(String),
    Num(f64),
    /// The byte a `\xHH` escape names
    Byte(u8),
    List(Vec<Node>),
    Module(Box<Module>),
    Decl(Declaration),
    Stmt(Statement),
    Expr(Expr),
    Type(Type),
    Body(FuncBody),
    Pattern(Pattern),
    PatternWithType(PatternWithType),
    PatternElem(PatternElement),
    MatchPattern(MatchPattern),
    MatchPatternElem(MatchPatternElement),
    MatchArm(P<MatchArm>),
    Elif(P<ElifBranch>),
    ForBinding(P<ForBinding>),
    Arg(P<Arg>),
    Field(P<Field>),
    EnumVariant(P<EnumVariant>),
    ImportItem(P<ImportItem>),
    Import(ImportItemKind),
    Signature(P<FuncSignature>),
    ValueArg(P<ValueArg>),
    Suffix(PostfixOp),
    Framings(Framings),
    Specifier(IndexSpecifier),
}

#[derive(Debug)]
pub struct PatternWithType {
    pub pattern: Pattern,
    pub ty: Option<Type>,
    pub span: Span,
}

/// An access suffix, or a call: what follows a primary expression
#[derive(Debug)]
pub enum PostfixOp {
    Field { name: Str },
    TupleIndex { value: f64 },
    Deref,
    TypePun { ty: Type },
    Index { expr: Expr },
    Slice { start: Option<Expr>, end: Option<Expr> },
    Call { args: Vec<P<Arg>> },
}

/// The dimensions and framing markers between the brackets of an array type
#[derive(Debug)]
pub struct Framings {
    pub size: IndexedSize,
    pub specifiers: Vec<IndexSpecifier>,
}

/// A character of a quoted literal: text, or the byte a \xHH escape names.
pub enum Piece {
    Text(String),
    Byte(u8),
}

// Per-parse defs map used to inline def values during parsing
// Stores both the value and optional type annotation for wrapping inlined
// expressions, and where the def's declaration starts
#[derive(Clone)]
struct Def {
    value: Expr,
    ty: Option<Type>,
    decl: Offset,
}

struct Actions<'a> {
    source: &'a [u16],
    current_defs: HashMap<String, Def>,
    // Where each def was inlined: the uses of the defs (Module.def_uses)
    current_def_uses: Vec<DefUse>,
    // The actions that are running, as Ohm names them when one is missing:
    // a node's name, and whether it has no action of its own
    action_stack: Vec<(&'static str, bool)>,
}

/// `semantics(matchResult).toAST()`
pub(super) fn to_ast(source: &[u16], cst: &Cst) -> R<Node> {
    let mut actions = Actions { source, current_defs: HashMap::new(), current_def_uses: Vec::new(), action_stack: Vec::new() };
    // Ohm gives the root node all of the input from where it starts: the
    // whitespace and comments after it too.
    let root = Cst { ctor: cst.ctor, start: cst.start, end: source.len(), children: cst.children.clone() };
    actions.to_ast(&root)
}

// ============================================================================
// Helpers
// ============================================================================

// Helper to create span from a node's source interval
fn span(node: &Cst) -> Span {
    Span::new(node.start as Offset, node.end as Offset)
}

fn rc(s: &str) -> Str {
    Rc::from(s)
}

fn new_literal(value: LiteralValue, span: Span) -> LiteralExpr {
    LiteralExpr { id: fresh_id(), span, value, quoted: false, param: None, mutable: Cell::new(false), data_id: Cell::new(None) }
}

fn string_literal(bytes: Vec<u8>, span: Span) -> Expr {
    Expr::Literal(Rc::new(new_literal(LiteralValue::String { bytes: Rc::from(bytes) }, span)))
}

fn ident_expr(name: &str, span: Span) -> Expr {
    Expr::Ident(Rc::new(IdentExpr { id: fresh_id(), span, name: rc(name) }))
}

/// The elements of a `ListOf`, `NonemptyListOf` or `EmptyListOf` node: Ohm's `asIteration()`
fn as_iteration(node: &Cst) -> Vec<&Rc<Cst>> {
    match node.ctor_name() {
        "ListOf" => as_iteration(&node.children[0]),
        "NonemptyListOf" => {
            let mut out = vec![&node.children[0]];
            out.extend(node.children[2].children.iter());
            out
        }
        _ => Vec::new(),
    }
}

/// JavaScript's `Number(text)` of the text of an integer literal or of digits
fn js_number(text: &str) -> f64 {
    let radix = match text.get(..2) {
        Some("0x") => 16,
        Some("0b") => 2,
        Some("0o") => 8,
        _ => return text.parse::<f64>().unwrap_or(f64::NAN),
    };
    BigInt::parse_bytes(&text.as_bytes()[2..], radix).and_then(|n| n.to_f64()).unwrap_or(f64::NAN)
}

/// JavaScript's `BigInt(text)` of `0x1f`, `0b101`, `0o17` or digits
fn js_bigint(text: &str) -> BigInt {
    let (digits, radix) = match text.get(..2) {
        Some("0x") => (&text[2..], 16),
        Some("0b") => (&text[2..], 2),
        Some("0o") => (&text[2..], 8),
        _ => (text, 10),
    };
    BigInt::parse_bytes(digits.as_bytes(), radix).unwrap_or_default()
}

// The bytes of a string: its text in UTF-8, and each \xHH escape as that byte.
fn pieces_to_bytes(pieces: Vec<Piece>) -> Vec<u8> {
    let mut out = Vec::new();
    for piece in pieces {
        match piece {
            Piece::Text(text) => out.extend_from_slice(text.as_bytes()),
            Piece::Byte(byte) => out.push(byte),
        }
    }
    out
}

/// `new TextDecoder('utf-8', { fatal: true }).decode(bytes)`, which also
/// leaves out a byte order mark the bytes start with
fn decode_utf8_fatal(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    Some(text.strip_prefix('\u{feff}').unwrap_or(text).to_string())
}

// The text of a string an import or an export names something by: the
// module holds such names as UTF-8 text (7.1, 7.2), and a byte that is no
// part of a character ("a\x80") is in none.
fn name_text(literal: &Expr, what: &str) -> R<Str> {
    let Expr::Literal(lit) = literal else { unreachable!("a string literal") };
    let LiteralValue::String { bytes } = &lit.value else { unreachable!("a string literal") };
    if let Some(text) = decode_utf8_fatal(bytes) {
        return Ok(rc(&text));
    }
    // The first byte that starts no character: each character, its length
    // read off its first byte, is decoded on its own
    let mut bad = 0;
    let mut i = 0;
    while i < bytes.len() {
        let first = bytes[i];
        let length = if first < 0x80 {
            1
        } else if first >= 0xf0 {
            4
        } else if first >= 0xe0 {
            3
        } else {
            2
        };
        if std::str::from_utf8(&bytes[i..bytes.len().min(i + length)]).is_err() {
            break;
        }
        i += length;
        bad = i;
    }
    let Some(byte) = bytes.get(bad) else {
        return Err(Thrown::Error("undefined is not an object (evaluating 'bytes[bad].toString')".into()));
    };
    literal_error(format!("{what} is UTF-8 text: \\x{byte:02x} is no character of it"), lit.span)
}

// What `mut` can be written before: a literal laid out in memory.
fn is_mut_literal(expr: &Expr) -> bool {
    matches!(expr, Expr::Literal(_) | Expr::Array(_) | Expr::Repeat(_) | Expr::Tuple(_))
}

// `expr.mut = true` on what is_mut_literal accepts
fn set_mut(expr: &Expr) {
    match expr {
        Expr::Literal(e) => e.mutable.set(true),
        Expr::Array(e) => e.mutable.set(true),
        Expr::Repeat(e) => e.mutable.set(true),
        Expr::Tuple(e) => e.mutable.set(true),
        _ => {}
    }
}

// One codepoint of a single-quoted literal: exactly the int literal of that
// value, as if it were written there as a number.
fn codepoint(value: u32, at: Span) -> LiteralExpr {
    let mut literal = new_literal(LiteralValue::Int { value: BigInt::from(value), radix: 10 }, at);
    literal.quoted = true;
    literal
}

// Set data_id on literal expressions within a def value
// This allows the literal's ID to survive cloning during def substitution
fn set_data_id_on_literal(expr: &Expr) {
    match expr {
        // Handle AnnotationExpr: [0;12]:[*_]u32 -> set data_id on inner literal
        Expr::Annotation(a) => set_data_id_on_literal(&a.expr),
        // Set data_id on literal types using their span.start as the stable ID
        Expr::Array(e) => e.data_id.set(Some(e.span.start)),
        Expr::Repeat(e) => e.data_id.set(Some(e.span.start)),
        Expr::Literal(e) => e.data_id.set(Some(e.span.start)),
        _ => {}
    }
}

fn copy_literal(e: &LiteralExpr, id: NodeId, value: LiteralValue, span: Span) -> LiteralExpr {
    LiteralExpr {
        id,
        span,
        value,
        quoted: e.quoted,
        param: e.param.clone(),
        mutable: Cell::new(e.mutable.get()),
        data_id: Cell::new(e.data_id.get()),
    }
}

// Deep-clone an expression, overriding the top-level span
fn clone_expr_with_span(expr: &Expr, new_span: Span) -> Expr {
    let again = |e: &Expr| clone_expr_with_span(e, e.span());
    let args = |args: &[P<Arg>]| -> Vec<P<Arg>> {
        args.iter().map(|a| Rc::new(Arg::new(a.span, a.name.clone(), a.value.as_ref().map(again)))).collect()
    };
    let id = fresh_id();
    let span = new_span;
    match expr {
        Expr::Literal(e) => Expr::Literal(Rc::new(copy_literal(e, id, e.value.clone(), span))),
        Expr::Ident(e) => Expr::Ident(Rc::new(IdentExpr { id, span, name: e.name.clone() })),
        Expr::Binary(e) => Expr::Binary(Rc::new(BinaryExpr { id, span, op: e.op, left: again(&e.left), right: again(&e.right) })),
        Expr::Unary(e) => Expr::Unary(Rc::new(UnaryExpr { id, span, op: e.op, operand: again(&e.operand) })),
        Expr::Call(e) => Expr::Call(Rc::new(CallExpr { id, span, callee: again(&e.callee), args: args(&e.args) })),
        Expr::Member(e) => Expr::Member(Rc::new(MemberExpr { id, span, object: again(&e.object), member: e.member.clone() })),
        Expr::Index(e) => Expr::Index(Rc::new(IndexExpr { id, span, object: again(&e.object), index: again(&e.index) })),
        Expr::Slice(e) => Expr::Slice(Rc::new(SliceExpr {
            id,
            span,
            object: again(&e.object),
            start: e.start.as_ref().map(again),
            end: e.end.as_ref().map(again),
        })),
        Expr::If(e) => Expr::If(Rc::new(IfExpr {
            id,
            span,
            pattern: e.pattern.clone(),
            condition: again(&e.condition),
            then_branch: clone_func_body_with_span(&e.then_branch),
            elifs: e
                .elifs
                .iter()
                .map(|elif| {
                    Rc::new(ElifBranch {
                        id: fresh_id(),
                        span: elif.span,
                        pattern: elif.pattern.clone(),
                        condition: again(&elif.condition),
                        then_branch: clone_func_body_with_span(&elif.then_branch),
                    })
                })
                .collect(),
            else_: e.else_.as_ref().map(clone_func_body_with_span),
        })),
        Expr::Tuple(e) => Expr::Tuple(Rc::new(TupleExpr {
            id,
            span,
            elements: args(&e.elements),
            quoted: e.quoted,
            mutable: Cell::new(e.mutable.get()),
        })),
        Expr::Group(e) => Expr::Group(Rc::new(GroupExpr { id, span, expr: again(&e.expr) })),
        Expr::Cast(e) => Expr::Cast(Rc::new(CastExpr { id, span, expr: again(&e.expr), ty: e.ty.clone() })),
        Expr::Annotation(e) => Expr::Annotation(Rc::new(AnnotationExpr { id, span, expr: again(&e.expr), ty: e.ty.clone() })),
        Expr::Array(e) => Expr::Array(Rc::new(ArrayExpr {
            id,
            span,
            elements: e.elements.iter().map(again).collect(),
            template: e.template,
            mutable: Cell::new(e.mutable.get()),
            data_id: Cell::new(e.data_id.get()),
        })),
        Expr::Repeat(e) => Expr::Repeat(Rc::new(RepeatExpr {
            id,
            span,
            value: again(&e.value),
            count: again(&e.count),
            mutable: Cell::new(e.mutable.get()),
            data_id: Cell::new(e.data_id.get()),
        })),
        Expr::Match(e) => Expr::Match(Rc::new(MatchExpr {
            id,
            span,
            subject: again(&e.subject),
            arms: e
                .arms
                .iter()
                .map(|arm| {
                    Rc::new(MatchArm {
                        id: fresh_id(),
                        span: arm.span,
                        patterns: arm.patterns.clone(),
                        body: clone_match_body_with_span(&arm.body),
                    })
                })
                .collect(),
        })),
        // default: a copy of the node itself, with what it holds shared
        Expr::Coalesce(e) => Expr::Coalesce(Rc::new(CoalesceExpr { id, span, expr: e.expr.clone(), fallback: e.fallback.clone() })),
        Expr::Type(e) => Expr::Type(Rc::new(TypeExpr { id, span, ty: e.ty.clone() })),
        Expr::Sizeof(e) => Expr::Sizeof(Rc::new(SizeofExpr { id, span, ty: e.ty.clone() })),
        Expr::SizeofData(_) => Expr::SizeofData(Rc::new(SizeofDataExpr { id, span })),
    }
}

fn clone_func_body_with_span(body: &FuncBody) -> FuncBody {
    match body {
        FuncBody::Arrow(b) => {
            FuncBody::Arrow(Rc::new(ArrowBody { id: fresh_id(), span: b.span, expr: clone_expr_with_span(&b.expr, b.expr.span()) }))
        }
        FuncBody::Block(b) => {
            FuncBody::Block(Rc::new(Block { id: fresh_id(), span: b.span, stmts: b.stmts.iter().map(clone_stmt_with_span).collect() }))
        }
    }
}

fn clone_stmt_with_span(stmt: &Statement) -> Statement {
    let again = |e: &Expr| clone_expr_with_span(e, e.span());
    let id = fresh_id();
    match stmt {
        Statement::Let(s) => Statement::Let(Rc::new(LetStmt {
            id,
            span: s.span,
            pattern: s.pattern.clone(),
            ty: s.ty.clone(),
            value: s.value.as_ref().map(again),
        })),
        Statement::Set(s) => {
            Statement::Set(Rc::new(SetStmt { id, span: s.span, pattern: s.pattern.clone(), ty: s.ty.clone(), value: again(&s.value) }))
        }
        Statement::Assignment(s) => Statement::Assignment(Rc::new(AssignmentStmt {
            id,
            span: s.span,
            target: match &s.target {
                LValue::Expr(e) => LValue::Expr(again(e)),
                LValue::Pattern(p) => LValue::Pattern(p.clone()),
            },
            op: s.op,
            value: again(&s.value),
        })),
        Statement::Return(s) => {
            Statement::Return(Rc::new(ReturnStmt { id, span: s.span, value: s.value.as_ref().map(again), when: s.when.clone() }))
        }
        Statement::While(s) => Statement::While(Rc::new(WhileStmt {
            id,
            span: s.span,
            condition: again(&s.condition),
            body: clone_func_body_with_span(&s.body),
        })),
        // default: a copy of the statement itself, with what it holds shared
        Statement::Func(s) => Statement::Func(Rc::new(FuncDecl {
            id,
            span: s.span,
            inline: s.inline,
            ident: s.ident.clone(),
            ident_span: s.ident_span,
            signature: s.signature.clone(),
            body: s.body.clone(),
        })),
        Statement::TypeFunc(s) => Statement::TypeFunc(Rc::new(TypeFuncDecl {
            id,
            span: s.span,
            ident: s.ident.clone(),
            params: s.params.clone(),
            body: s.body.clone(),
        })),
        Statement::For(s) => Statement::For(Rc::new(ForStmt {
            id,
            span: s.span,
            binding: s.binding.clone(),
            iterable: s.iterable.clone(),
            body: s.body.clone(),
        })),
        Statement::Loop(s) => Statement::Loop(Rc::new(LoopStmt { id, span: s.span, body: s.body.clone() })),
        Statement::Break(s) => Statement::Break(Rc::new(BreakStmt { id, span: s.span, when: s.when.clone() })),
        Statement::Defer(s) => Statement::Defer(Rc::new(DeferStmt { id, span: s.span, expr: s.expr.clone() })),
        Statement::Continue(s) => Statement::Continue(Rc::new(ContinueStmt { id, span: s.span, when: s.when.clone() })),
        Statement::Assert(s) => Statement::Assert(Rc::new(AssertStmt { id, span: s.span, expr: s.expr.clone() })),
        Statement::Expression(s) => Statement::Expression(Rc::new(ExpressionStmt { id, span: s.span, expr: s.expr.clone() })),
    }
}

fn clone_match_body_with_span(body: &ArmBody) -> ArmBody {
    match body {
        ArmBody::Body(body) => ArmBody::Body(clone_func_body_with_span(body)),
        ArmBody::Expr(expr) => ArmBody::Expr(clone_expr_with_span(expr, expr.span())),
    }
}

// The f32 nearest a decimal float literal (`1.25`, `-3.0e-5`), where it is
// not the f32 nearest the f64 its text is read as: utils' decimalF32, a
// private copy until the port of utils.ts has one. None where `as f32` of
// the f64 is the f32 nearest the decimal.
fn decimal_f32(text: &str) -> Option<f64> {
    let (negative, unsigned) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
        Some(at) => (&unsigned[..at], Some(&unsigned[at + 1..])),
        None => (unsigned, None),
    };
    let (whole, fraction) = mantissa.split_once('.')?;
    let x = text.parse::<f64>().ok()?.abs();
    let near = x as f32 as f64;
    if !x.is_finite() || near == x {
        return None;
    }
    // The f32s on either side of x, and the midpoint between them (2^128
    // stands for the one past the largest f32)
    let bits = (near as f32).to_bits();
    let step = |by: i32| f32::from_bits(bits.wrapping_add(by as u32)) as f64;
    let (lo, hi) = if near < x { (near, step(1)) } else { (step(-1), near) };
    let mid = (lo + if hi.is_finite() { hi } else { 2f64.powi(128) }) / 2.0;
    if mid != x {
        return None;
    }
    // The decimal, n * 10^e, against the midpoint, the f64 x: k * 2^p
    let n = BigInt::parse_bytes(format!("{whole}{fraction}").as_bytes(), 10)?;
    let e = exponent.map_or(Some(0), |e| e.parse::<i64>().ok())? - fraction.len() as i64;
    let raw = x.to_bits();
    let biased = (raw >> 52) as i64;
    let k = BigInt::from((raw & ((1u64 << 52) - 1)) | if biased == 0 { 0 } else { 1u64 << 52 });
    let p = (if biased == 0 { 1 } else { biased }) - 1075;
    let pow = |base: u32, exp: i64| num_traits::pow(BigInt::from(base), exp.max(0) as usize);
    let decimal = n * pow(10, e) * pow(2, -p);
    let binary = k * pow(2, p) * pow(10, -e);
    let nearest = match decimal.cmp(&binary) {
        std::cmp::Ordering::Greater => hi,
        std::cmp::Ordering::Less => lo,
        std::cmp::Ordering::Equal => near,
    };
    if nearest == near {
        return None;
    }
    Some(if negative { -nearest } else { nearest })
}

/// utils' hexToBytes, of text that may hold more than hex digits (a comment
/// between the quotes): the bytes of its pairs, an odd character left over
fn hex_to_bytes(hex: &[u16]) -> Vec<u8> {
    let nibble = |c: u16| -> u32 {
        match c {
            0x30..=0x39 => c as u32 - 0x30,
            0x41..=0x46 => c as u32 - 55,
            0x61..=0x66 => c as u32 - 87,
            0..=127 => 255,
            _ => 0,
        }
    };
    hex.chunks_exact(2).map(|pair| ((nibble(pair[0]) << 4) | nibble(pair[1])) as u8).collect()
}

/// JavaScript's `atob`
fn atob(text: &[u16]) -> R<Vec<u8>> {
    let invalid = || Thrown::Error("The string contains invalid characters.".into());
    let mut data = text;
    if data.len() & 3 == 0 {
        for _ in 0..2 {
            if data.last() == Some(&(b'=' as u16)) {
                data = &data[..data.len() - 1];
            }
        }
    }
    if data.len() & 3 == 1 {
        return Err(invalid());
    }
    let mut out = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for &unit in data {
        let value = match unit {
            0x41..=0x5a => unit - 0x41,
            0x61..=0x7a => unit - 0x61 + 26,
            0x30..=0x39 => unit - 0x30 + 52,
            0x2b => 62,
            0x2f => 63,
            _ => return Err(invalid()),
        };
        buffer = (buffer << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

// JavaScript's string.slice(start, end) of UTF-16 text
fn js_slice(text: &[u16], start: i64, end: i64) -> &[u16] {
    let len = text.len() as i64;
    let clamp = |i: i64| if i < 0 { (len + i).max(0) } else { i.min(len) } as usize;
    let (start, end) = (clamp(start), clamp(end));
    if start >= end {
        &[]
    } else {
        &text[start..end]
    }
}

// ============================================================================
// Helper: Apply suffix to build AST node
// ============================================================================

fn apply_postfix_op(base: Expr, op: PostfixOp, op_span: Span) -> Expr {
    let id = fresh_id();
    let span = Span::new(base.span().start, op_span.end);
    let member = |object: Expr, member: MemberAccess| Expr::Member(Rc::new(MemberExpr { id, span, object, member }));
    match op {
        PostfixOp::Call { args } => Expr::Call(Rc::new(CallExpr { id, span, callee: base, args })),
        PostfixOp::Field { name } => member(base, MemberAccess::Field { name }),
        PostfixOp::TupleIndex { value } => member(base, MemberAccess::Index { value }),
        PostfixOp::Deref => member(base, MemberAccess::Deref),
        PostfixOp::TypePun { ty } => member(base, MemberAccess::Type { ty }),
        PostfixOp::Index { expr } => Expr::Index(Rc::new(IndexExpr { id, span, object: base, index: expr })),
        PostfixOp::Slice { start, end } => Expr::Slice(Rc::new(SliceExpr { id, span, object: base, start, end })),
    }
}

fn indexed(span: Span, element: Type, size: IndexedSize) -> IndexedType {
    IndexedType {
        id: fresh_id(),
        span,
        element,
        size,
        length: None,
        specifiers: Vec::new(),
        many_pointer: None,
        mutable: None,
        optional: None,
    }
}

// ============================================================================
// The actions
// ============================================================================

impl Actions<'_> {
    fn source_string(&self, node: &Cst) -> String {
        String::from_utf16_lossy(&self.source[node.start..node.end])
    }

    /// `node.toAST()`
    #[allow(clippy::wrong_self_convention)]
    fn to_ast(&mut self, node: &Cst) -> R<Node> {
        let rule = match node.ctor {
            // _terminal
            Ctor::Terminal => return Ok(Node::Str(self.source_string(node))),
            // _iter
            Ctor::Iter => {
                self.action_stack.push(("_iter", false));
                let list = node.children.iter().map(|c| self.to_ast(c)).collect::<R<Vec<_>>>()?;
                self.action_stack.pop();
                return Ok(Node::List(list));
            }
            Ctor::Rule(rule) => rule,
        };
        self.action_stack.push((rule.info().name, !rule.info().action));
        use Rule::*;
        let result = match rule {
            Module => self.module(node),
            ImportDecl_group => self.import_decl_group(node),
            ImportDecl_single => self.import_decl_single(node),
            ImportGroupItem => self.import_group_item(node),
            ImportItem_typeFunc => self.import_item_type_func(node),
            ImportItem_func => self.import_item_func(node),
            ImportItem_global => self.import_item_global(node),
            ExportDecl_named => self.export_decl_named(node),
            ExportDecl_unnamed => self.export_decl_unnamed(node),
            FuncDecl_typeFunc => self.func_decl_type_func(node),
            FuncDecl_func => self.func_decl_func(node),
            FuncSignature_params | FuncSignature_plain => self.func_signature(node),
            ParamList => self.param_list(node),
            Param_comptimeType | Param_comptimeTypeLower => self.param_comptime_type(node),
            Param_comptimeValue | Param_comptimeValueUpper => self.param_comptime_value(node),
            Param_typeNoComptime => self.param_type_no_comptime(node),
            FieldList | PatternList | MatchPatterns | MatchPatternList | ArgList => self.list(node),
            Field_named => self.field_named(node),
            Field_anonymous => self.field_anonymous(node),
            TypeAnnotation | Assign | WhenClause | ElseBranch => self.to_ast(&node.children[1]),
            PatternWithType => self.pattern_with_type(node),
            Body_arrow => self.body_arrow(node),
            Block => self.block(node),
            TypeDecl => self.type_decl(node),
            EnumDecl => self.enum_decl(node),
            EnumVariant => self.enum_variant(node),
            DefDecl_typed | DefDecl_bare => self.def_decl(node),
            DataDecl_typed | DataDecl_bare => self.data_decl(node),
            GlobalDecl => self.global_decl(node),
            MemoryDecl_sized | MemoryDecl_bare => self.memory_decl(node),
            TestDecl_named | TestDecl_anonymous => self.test_decl(node),
            TestBlock => self.test_block(node),
            AssertStmt => self.assert_stmt(node),

            Type_func => self.type_func(node),
            BaseType_optManyPointerMut
            | BaseType_optManyPointer
            | BaseType_optSliceMut
            | BaseType_optSlice
            | BaseType_sliceMut
            | BaseType_slice
            | BaseType_manyPointerMut
            | BaseType_manyPointer => self.base_type_slice(node, rule),
            BaseType_optPointerMut | BaseType_optPointer | BaseType_pointerMut | BaseType_pointer => self.base_type_pointer(node, rule),
            BaseType_optNamed => self.base_type_opt_named(node),
            BaseType_arrayMut | BaseType_array => self.base_type_array(node, rule),
            BaseType_lengthMut | BaseType_length | BaseType_lengthUpperMut | BaseType_lengthUpper => self.base_type_length(node, rule),
            arrayFramings => self.array_framings(node),
            arrayFraming_inferred => Ok(Node::Str("inferred".into())),
            arrayFraming_explicit => Ok(Node::Num(js_number(&self.source_string(node)))),
            arrayFraming_nullTerminated => Ok(Node::Specifier(IndexSpecifier::Null)),
            arrayFraming_leb128Prefixed => Ok(Node::Specifier(IndexSpecifier::Prefix)),
            BaseType_composite => self.base_type_composite(node),
            rangedUnsigned => self.ranged_unsigned(node),
            BaseType_rangedComputed => self.base_type_ranged_computed(node),
            rangedHead | typeApplyHead => Ok(Node::Str(self.source_string(&node.children[0]))),
            BaseType_host => self.base_type_host(node),
            BaseType_apply => self.base_type_apply(node),
            TypeArg_type => self.to_ast(&node.children[0]),
            TypeArg_value => self.type_arg_value(node),
            ComptimeType_int => self.comptime_type_int(node),
            ComptimeType_float => self.comptime_type_float(node),
            PrimitiveType => self.primitive_type(node),
            typeIdent => self.type_ident(node),

            LetStmt_multi | LetStmt_single => self.let_stmt(node, rule),
            SetStmt_multi | SetStmt_single => self.set_stmt(node, rule),
            MultiPattern => self.multi_pattern(node),
            WhileStmt => self.while_stmt(node),
            ForStmt => self.for_stmt(node),
            ForBinding_withIndex | ForBinding_valueOnly => self.for_binding(node, rule),
            LoopStmt => self.loop_stmt(node),
            ReturnStmt => self.return_stmt(node),
            DeferStmt => self.defer_stmt(node),
            BreakStmt => self.break_stmt(node),
            ContinueStmt => self.continue_stmt(node),
            AssignmentStmt => self.assignment_stmt(node),
            ExpressionStmt => self.expression_stmt(node),
            LValue => self.lvalue(node),

            AccessSuffix_field | AccessSuffix_tupleIndex | AccessSuffix_deref | AccessSuffix_typePun | AccessSuffix_index
            | AccessSuffix_slice => self.access_suffix(node, rule),

            Pattern_tuple => self.pattern_tuple(node),
            Pattern_ident => self.pattern_ident(node),
            PatternElem_namedExplicit | PatternElem_namedShort | PatternElem_positional => self.pattern_elem(node, rule),

            CoalesceExpr_coalesce => self.coalesce_expr_coalesce(node),
            OrExpr_or | AndExpr_and | CompareExpr_compare | BitOrExpr_or | BitXorExpr_xor | BitAndExpr_and | ShiftExpr_shift
            | AddExpr_add | MulExpr_mul => self.binary_expr(node, rule),
            NotExpr_not | UnaryExpr_complement | UnaryExpr_ref => self.unary_expr(node, rule),
            UnaryExpr_neg => self.unary_expr_neg(node),
            UnaryExpr_mut => self.unary_expr_mut(node),
            CastExpr_cast => self.cast_expr_cast(node),
            CastExpr_annotation => self.cast_expr_annotation(node),
            PostfixExpr => self.postfix_expr(node),
            PostfixOp_call => self.postfix_op_call(node),
            PrimaryExpr => self.primary_expr(node),
            PrimaryExpr_tupleOrStruct => self.primary_expr_tuple_or_struct(node),
            PrimaryExpr_group => self.primary_expr_group(node),
            PrimaryExpr_unit => self.primary_expr_unit(node),
            PrimaryExpr_sizeofData => self.primary_expr_sizeof_data(node),
            PrimaryExpr_sizeof => self.primary_expr_sizeof(node),
            // Red, a unit variant: a name, as the callee of a constructor is
            PrimaryExpr_variant => {
                let type_name = &node.children[0];
                Ok(Node::Expr(ident_expr(&self.source_string(type_name), span(type_name))))
            }
            PrimaryExpr_constructor => self.primary_expr_constructor(node),

            IfExpr_ifLet | IfExpr_if => self.if_expr(node, rule),
            ElifBranch_elifLet | ElifBranch_elif => self.elif_branch(node, rule),
            MatchExpr => self.match_expr(node),
            MatchArm => self.match_arm(node),
            MatchPattern_constructor
            | MatchPattern_tuple
            | MatchPattern_variant
            | MatchPattern_binding
            | MatchPattern_literal
            | MatchPattern_wildcard => self.match_pattern(node, rule),
            MatchPatternElem_named | MatchPatternElem_namedShort | MatchPatternElem_positional => self.match_pattern_elem(node, rule),

            Arg_named | Arg_shorthand => self.arg_named(node, rule),
            Arg_type | Arg_otherType => self.arg_type(node),
            Arg_positional | Arg_unfinished => self.arg_positional(node),
            TypeLit => self.to_ast(&node.children[1]),

            TemplateLiteral_plain => self.template_literal_plain(node),
            TemplateLiteral_interpolated => self.template_literal_interpolated(node),
            templateChar_escapeTick => Ok(Node::Str("`".into())),
            templateChar_escapeDollar => Ok(Node::Str("${".into())),
            ArrayLiteral_repeat => self.array_literal_repeat(node),
            ArrayLiteral_list => self.array_literal_list(node),
            intLiteral => self.int_literal(node),
            decimalLiteral | hexLiteral | binaryLiteral | octalLiteral => self.radix_literal(node, rule),
            dozenalLiteral => self.dozenal_literal(node),
            floatLiteral => self.float_literal(node),
            utf8String => self.utf8_string(node),
            codepointLiteral => self.codepoint_literal(node),
            hexString => self.hex_string(node),
            base64String => self.base64_string(node),
            escapeSeq_hex => self.escape_seq_hex(node),
            escapeSeq_unicode => self.escape_seq_unicode(node),
            escapeSeq_simple => Ok(Node::Str(
                match self.source_string(&node.children[1]).as_str() {
                    "n" => "\n",
                    "t" => "\t",
                    "r" => "\r",
                    "\\" => "\\",
                    "\"" => "\"",
                    "'" => "'",
                    _ => unreachable!("an escape character"),
                }
                .into(),
            )),
            boolLiteral => self.bool_literal(node),
            ident => Ok(Node::Str(self.source_string(node))),

            // A rule without an action is its only child.
            _ if node.children.len() == 1 => self.to_ast(&node.children[0]),
            _ => Err(self.missing_semantic_action(node.ctor_name())),
        };
        self.action_stack.pop();
        result
    }

    // Ohm's error for a node with more than one child and no action
    fn missing_semantic_action(&self, ctor_name: &str) -> Thrown {
        let mut stack_trace: Vec<String> = self.action_stack[..self.action_stack.len() - 1]
            .iter()
            .map(|(name, default)| if *default { format!("  toAST > default action for '{name}'") } else { format!("  toAST > {name}") })
            .collect();
        stack_trace.push(format!("  toAST > {ctor_name}"));
        Thrown::Error(format!(
            "Missing semantic action for '{ctor_name}' in operation 'toAST'.\nAction stack (most recent call last):\n{}",
            stack_trace.join("\n")
        ))
    }

    // ------------------------------------------------------------------
    // Typed toAST
    // ------------------------------------------------------------------

    fn expr(&mut self, node: &Cst) -> R<Expr> {
        match self.to_ast(node)? {
            Node::Expr(e) => Ok(e),
            other => unreachable!("an expression, not {other:?}"),
        }
    }

    fn ty(&mut self, node: &Cst) -> R<Type> {
        match self.to_ast(node)? {
            Node::Type(t) => Ok(t),
            other => unreachable!("a type, not {other:?}"),
        }
    }

    fn body(&mut self, node: &Cst) -> R<FuncBody> {
        match self.to_ast(node)? {
            Node::Body(b) => Ok(b),
            other => unreachable!("a body, not {other:?}"),
        }
    }

    fn pattern(&mut self, node: &Cst) -> R<Pattern> {
        match self.to_ast(node)? {
            Node::Pattern(p) => Ok(p),
            other => unreachable!("a pattern, not {other:?}"),
        }
    }

    fn pwt(&mut self, node: &Cst) -> R<PatternWithType> {
        match self.to_ast(node)? {
            Node::PatternWithType(p) => Ok(p),
            other => unreachable!("a pattern with its type, not {other:?}"),
        }
    }

    fn match_pattern_of(&mut self, node: &Cst) -> R<MatchPattern> {
        match self.to_ast(node)? {
            Node::MatchPattern(p) => Ok(p),
            other => unreachable!("a match pattern, not {other:?}"),
        }
    }

    fn statement(&mut self, node: &Cst) -> R<Statement> {
        match self.to_ast(node)? {
            Node::Stmt(s) => Ok(s),
            Node::Decl(Declaration::Func(f)) => Ok(Statement::Func(f)),
            Node::Decl(Declaration::TypeFunc(f)) => Ok(Statement::TypeFunc(f)),
            other => unreachable!("a statement, not {other:?}"),
        }
    }

    fn fields(&mut self, node: &Cst) -> R<Vec<P<Field>>> {
        match self.to_ast(node)? {
            Node::List(list) => Ok(list
                .into_iter()
                .map(|f| match f {
                    Node::Field(f) => f,
                    other => unreachable!("a field, not {other:?}"),
                })
                .collect()),
            Node::Type(Type::Composite(c)) => Ok(c.fields.clone()),
            other => unreachable!("fields, not {other:?}"),
        }
    }

    fn args(&mut self, node: &Cst) -> R<Vec<P<Arg>>> {
        match self.to_ast(node)? {
            Node::List(list) => Ok(list
                .into_iter()
                .map(|a| match a {
                    Node::Arg(a) => a,
                    other => unreachable!("an argument, not {other:?}"),
                })
                .collect()),
            other => unreachable!("arguments, not {other:?}"),
        }
    }

    // Helper to get first child if present
    fn first_expr(&mut self, iter: &Cst) -> R<Option<Expr>> {
        match iter.children.first() {
            Some(child) => Ok(Some(self.expr(child)?)),
            None => Ok(None),
        }
    }

    // FieldList, PatternList, MatchPatterns, MatchPatternList, ArgList
    fn list(&mut self, node: &Cst) -> R<Node> {
        let items = as_iteration(&node.children[0]);
        Ok(Node::List(items.into_iter().map(|f| self.to_ast(f)).collect::<R<Vec<_>>>()?))
    }

    // A name read as a value: a def declared before it is its value, put in at
    // the name's place; anything else is the name, for the checker.
    fn ident_or_def(&mut self, name: &str, at: Span) -> Expr {
        let Some(def) = self.current_defs.get(name) else { return ident_expr(name, at) };
        // Inline the def value, retargeting the span to the identifier's span, and
        // record the place as a use of the def (Module.def_uses)
        let cloned_value = clone_expr_with_span(&def.value, at);
        self.current_def_uses.push(DefUse { decl: def.decl, at: at.start });
        // If def has a type annotation, wrap in AnnotationExpr so type propagates
        if let Some(ty) = &def.ty {
            return Expr::Annotation(Rc::new(AnnotationExpr { id: fresh_id(), span: at, expr: cloned_value, ty: ty.clone() }));
        }
        cloned_value
    }

    // ------------------------------------------------------------------
    // Module
    // ------------------------------------------------------------------

    fn module(&mut self, node: &Cst) -> R<Node> {
        // Reset defs for this module parse
        self.current_defs = HashMap::new();
        self.current_def_uses = Vec::new();
        let mut decls = Vec::new();
        for d in &node.children[0].children {
            match self.to_ast(d)? {
                Node::Decl(decl) => decls.push(decl),
                other => unreachable!("a declaration, not {other:?}"),
            }
        }
        Ok(Node::Module(Box::new(Module {
            id: fresh_id(),
            span: span(node),
            decls,
            def_uses: std::mem::take(&mut self.current_def_uses),
        })))
    }

    fn import_items(&mut self, nodes: &[Rc<Cst>]) -> R<Vec<P<ImportItem>>> {
        let mut items = Vec::new();
        for i in nodes {
            match self.to_ast(i)? {
                Node::ImportItem(item) => items.push(item),
                other => unreachable!("an import item, not {other:?}"),
            }
        }
        Ok(items)
    }

    fn import_decl_group(&mut self, node: &Cst) -> R<Node> {
        let module = self.expr(&node.children[1])?;
        let module_name = name_text(&module, "a module an import names")?;
        let items = self.import_items(&node.children[3].children)?;
        Ok(Node::Decl(Declaration::Import(Rc::new(ImportDecl { id: fresh_id(), span: span(node), module: module_name, items }))))
    }

    fn import_decl_single(&mut self, node: &Cst) -> R<Node> {
        let module = self.expr(&node.children[1])?;
        let module_name = name_text(&module, "a module an import names")?;
        let items = self.import_items(&node.children[2..3])?;
        Ok(Node::Decl(Declaration::Import(Rc::new(ImportDecl { id: fresh_id(), span: span(node), module: module_name, items }))))
    }

    fn import_group_item(&mut self, node: &Cst) -> R<Node> {
        let name = self.expr(&node.children[0])?;
        let item_name = name_text(&name, "the name an import gives")?;
        let item = match self.to_ast(&node.children[1])? {
            Node::Import(item) => item,
            other => unreachable!("what an import item names, not {other:?}"),
        };
        Ok(Node::ImportItem(Rc::new(ImportItem { id: fresh_id(), span: span(node), name: item_name, item })))
    }

    fn import_item_type_func(&mut self, node: &Cst) -> R<Node> {
        Ok(Node::Import(ImportItemKind::TypeFunc(Rc::new(ImportTypeFunc {
            id: fresh_id(),
            span: span(node),
            ident: rc(&self.source_string(&node.children[1])),
            params: self.fields(&node.children[2])?,
        }))))
    }

    fn import_item_func(&mut self, node: &Cst) -> R<Node> {
        let ident = node.children[1].children.first().map(|n| rc(&self.source_string(n)));
        let signature = self.signature(&node.children[2])?;
        Ok(Node::Import(ImportItemKind::Func(Rc::new(ImportFunc { id: fresh_id(), span: span(node), ident, signature }))))
    }

    fn import_item_global(&mut self, node: &Cst) -> R<Node> {
        Ok(Node::Import(ImportItemKind::Global(Rc::new(ImportGlobal {
            id: fresh_id(),
            span: span(node),
            ident: rc(&self.source_string(&node.children[1])),
            ty: self.ty(&node.children[2])?,
        }))))
    }

    fn exportable(&mut self, node: &Cst) -> R<ExportItem> {
        Ok(match self.to_ast(node)? {
            Node::Decl(Declaration::Func(d)) => ExportItem::Func(d),
            Node::Decl(Declaration::TypeFunc(d)) => ExportItem::TypeFunc(d),
            Node::Decl(Declaration::Global(d)) => ExportItem::Global(d),
            Node::Decl(Declaration::Memory(d)) => ExportItem::Memory(d),
            other => unreachable!("what can be exported, not {other:?}"),
        })
    }

    fn export_decl_named(&mut self, node: &Cst) -> R<Node> {
        let name = self.expr(&node.children[1])?;
        let export_name = name_text(&name, "an export's name")?;
        let item = self.exportable(&node.children[2])?;
        Ok(Node::Decl(Declaration::Export(Rc::new(ExportDecl { id: fresh_id(), span: span(node), name: export_name, item }))))
    }

    fn export_decl_unnamed(&mut self, node: &Cst) -> R<Node> {
        let decl = self.exportable(&node.children[1])?;
        let export_name = match &decl {
            ExportItem::TypeFunc(d) => d.ident.clone(),
            ExportItem::Func(d) => match &d.ident {
                Some(ident) => ident.clone(),
                None => return Err(Thrown::Error("Cannot export anonymous function without explicit name".into())),
            },
            ExportItem::Global(d) => match &d.pattern {
                Pattern::Ident(p) => p.name.clone(),
                _ => return Err(Thrown::Error("Cannot export destructured global without explicit name".into())),
            },
            ExportItem::Memory(_) => rc("memory"),
        };
        Ok(Node::Decl(Declaration::Export(Rc::new(ExportDecl { id: fresh_id(), span: span(node), name: export_name, item: decl }))))
    }

    fn func_decl_type_func(&mut self, node: &Cst) -> R<Node> {
        Ok(Node::Decl(Declaration::TypeFunc(Rc::new(TypeFuncDecl {
            id: fresh_id(),
            span: span(node),
            ident: rc(&self.source_string(&node.children[1])),
            params: self.fields(&node.children[2])?,
            body: self.ty(&node.children[6])?,
        }))))
    }

    fn func_decl_func(&mut self, node: &Cst) -> R<Node> {
        let ident_node = node.children[2].children.first();
        Ok(Node::Decl(Declaration::Func(Rc::new(FuncDecl {
            id: fresh_id(),
            span: span(node),
            inline: node.children[0].start != node.children[0].end,
            ident: ident_node.map(|n| rc(&self.source_string(n))),
            ident_span: ident_node.map(|n| span(n)),
            signature: self.signature(&node.children[3])?,
            body: self.body(&node.children[4])?,
        }))))
    }

    fn signature(&mut self, node: &Cst) -> R<P<FuncSignature>> {
        match self.to_ast(node)? {
            Node::Signature(s) => Ok(s),
            other => unreachable!("a signature, not {other:?}"),
        }
    }

    // FuncSignature = ParamList ("->" Type)? | BaseType ("->" Type)?
    // Uses symmetric input/output design
    fn func_signature(&mut self, node: &Cst) -> R<Node> {
        let at = span(node);
        let input = self.ty(&node.children[0])?;
        // If return is omitted, default to void (empty composite type)
        let output = match node.children[2].children.first() {
            Some(output) => self.ty(output)?,
            None => Type::Composite(Rc::new(CompositeType { id: fresh_id(), span: at, fields: Vec::new() })),
        };
        Ok(Node::Signature(Rc::new(FuncSignature { id: fresh_id(), span: at, input, output })))
    }

    // The node BaseType_composite produces for the same text, so a parameter
    // list reads as the input type it always was.
    fn param_list(&mut self, node: &Cst) -> R<Node> {
        let mut fields = Vec::new();
        for p in as_iteration(&node.children[1]) {
            match self.to_ast(p)? {
                Node::Field(f) => fields.push(f),
                other => unreachable!("a parameter, not {other:?}"),
            }
        }
        Ok(Node::Type(Type::Composite(Rc::new(CompositeType { id: fresh_id(), span: span(node), fields }))))
    }

    // comptime T: type
    fn param_comptime_type(&mut self, node: &Cst) -> R<Node> {
        let (name, type_kw) = (&node.children[1], &node.children[3]);
        Ok(Node::Field(Rc::new(Field {
            id: fresh_id(),
            span: span(node),
            ident: Some(rc(&self.source_string(name))),
            ty: Type::TypeType(Rc::new(TypeType { id: fresh_id(), span: span(type_kw) })),
            comptime: true,
            ident_span: Some(span(name)),
        })))
    }

    // comptime n: u32, and comptime N: u32: parsed so that the checker can say to write n
    fn param_comptime_value(&mut self, node: &Cst) -> R<Node> {
        let name = &node.children[1];
        Ok(Node::Field(Rc::new(Field {
            id: fresh_id(),
            span: span(node),
            ident: Some(rc(&self.source_string(name))),
            ty: self.ty(&node.children[2])?,
            comptime: true,
            ident_span: Some(span(name)),
        })))
    }

    fn param_type_no_comptime(&mut self, node: &Cst) -> R<Node> {
        Ok(Node::Field(Rc::new(Field {
            id: fresh_id(),
            span: span(node),
            ident: Some(rc(&self.source_string(&node.children[0]))),
            ty: Type::TypeType(Rc::new(TypeType { id: fresh_id(), span: span(&node.children[2]) })),
            comptime: false,
            ident_span: None,
        })))
    }

    fn field_named(&mut self, node: &Cst) -> R<Node> {
        Ok(Node::Field(Rc::new(Field {
            id: fresh_id(),
            span: span(node),
            ident: Some(rc(&self.source_string(&node.children[0]))),
            ty: self.ty(&node.children[1])?,
            comptime: false,
            ident_span: None,
        })))
    }

    fn field_anonymous(&mut self, node: &Cst) -> R<Node> {
        Ok(Node::Field(Rc::new(Field {
            id: fresh_id(),
            span: span(node),
            ident: None,
            ty: self.ty(&node.children[0])?,
            comptime: false,
            ident_span: None,
        })))
    }

    fn pattern_with_type(&mut self, node: &Cst) -> R<Node> {
        let pattern = self.pattern(&node.children[0])?;
        let ty = match node.children[1].children.first() {
            Some(t) => Some(self.ty(t)?),
            None => None,
        };
        Ok(Node::PatternWithType(PatternWithType { pattern, ty, span: span(node) }))
    }

    fn body_arrow(&mut self, node: &Cst) -> R<Node> {
        let expr = self.expr(&node.children[1])?;
        Ok(Node::Body(FuncBody::Arrow(Rc::new(ArrowBody { id: fresh_id(), span: span(node), expr }))))
    }

    fn block(&mut self, node: &Cst) -> R<Node> {
        let mut stmts = Vec::new();
        for s in &node.children[1].children {
            stmts.push(self.statement(s)?);
        }
        Ok(Node::Body(FuncBody::Block(Rc::new(Block { id: fresh_id(), span: span(node), stmts }))))
    }

    fn type_decl(&mut self, node: &Cst) -> R<Node> {
        let ident = match self.ty(&node.children[1])? {
            Type::Ref(r) => r,
            other => unreachable!("a type's name, not {other:?}"),
        };
        let ty = self.ty(&node.children[3])?;
        Ok(Node::Decl(Declaration::Type(Rc::new(TypeDecl { id: fresh_id(), span: span(node), ident, ty }))))
    }

    fn enum_decl(&mut self, node: &Cst) -> R<Node> {
        let ident = &node.children[1];
        let mut variants = Vec::new();
        for v in &node.children[3].children {
            match self.to_ast(v)? {
                Node::EnumVariant(v) => variants.push(v),
                other => unreachable!("a variant, not {other:?}"),
            }
        }
        Ok(Node::Decl(Declaration::Enum(Rc::new(EnumDecl {
            id: fresh_id(),
            span: span(node),
            ident: rc(&self.source_string(ident)),
            ident_span: span(ident),
            variants,
        }))))
    }

    // EnumVariant = typeIdent ("(" FieldList ")")? ","?
    fn enum_variant(&mut self, node: &Cst) -> R<Node> {
        let fields = match node.children[2].children.first() {
            Some(list) => Some(self.fields(list)?),
            None => None,
        };
        Ok(Node::EnumVariant(Rc::new(EnumVariant {
            id: fresh_id(),
            span: span(node),
            name: rc(&self.source_string(&node.children[0])),
            fields,
        })))
    }

    // def name: Type = value (typed), def name = value (bare)
    fn def_decl(&mut self, node: &Cst) -> R<Node> {
        let c = &node.children;
        let typed = c.len() == 5;
        // The value before the type, as the TypeScript action reads them
        let value = self.expr(&c[c.len() - 1])?;
        let ty = if typed { Some(self.ty(&c[3])?) } else { None };
        set_data_id_on_literal(&value);
        let ident = self.source_string(&c[1]);
        self.current_defs.insert(ident.clone(), Def { value: value.clone(), ty: ty.clone(), decl: node.start as Offset });
        Ok(Node::Decl(Declaration::Def(Rc::new(DefDecl { id: fresh_id(), span: span(node), ident: rc(&ident), ty, value }))))
    }

    fn data_decl(&mut self, node: &Cst) -> R<Node> {
        let c = &node.children;
        let typed = c.len() == 5;
        let value = self.expr(&c[c.len() - 1])?;
        let ty = if typed { Some(self.ty(&c[3])?) } else { None };
        set_data_id_on_literal(&value);
        let ident = rc(&self.source_string(&c[1]));
        Ok(Node::Decl(Declaration::Data(Rc::new(DataDecl { id: fresh_id(), span: span(node), ident, ty, value }))))
    }

    fn global_decl(&mut self, node: &Cst) -> R<Node> {
        let pwt = self.pwt(&node.children[1])?;
        let value = self.first_expr(&node.children[2])?;
        Ok(Node::Decl(Declaration::Global(Rc::new(GlobalDecl {
            id: fresh_id(),
            span: span(node),
            pattern: pwt.pattern,
            ty: pwt.ty,
            value,
        }))))
    }

    fn memory_decl(&mut self, node: &Cst) -> R<Node> {
        let c = &node.children;
        let (min, max) = if c.len() == 3 {
            (Some(js_number(&self.source_string(&c[1]))), c[2].children.first().map(|m| js_number(&self.source_string(m))))
        } else {
            (None, None)
        };
        Ok(Node::Decl(Declaration::Memory(Rc::new(MemoryDecl { id: fresh_id(), span: span(node), min, max }))))
    }

    fn test_decl(&mut self, node: &Cst) -> R<Node> {
        let c = &node.children;
        let name = if c.len() == 3 {
            let Expr::Literal(lit) = self.expr(&c[1])? else { unreachable!("a string literal") };
            let LiteralValue::String { bytes } = &lit.value else { unreachable!("a string literal") };
            // new TextDecoder().decode(bytes)
            let text = String::from_utf8_lossy(bytes);
            Some(rc(text.strip_prefix('\u{feff}').unwrap_or(&text)))
        } else {
            None
        };
        let children = match self.to_ast(&c[c.len() - 1])? {
            Node::List(items) => items
                .into_iter()
                .map(|item| match item {
                    Node::Decl(Declaration::Test(d)) => TestItem::Test(d),
                    Node::Decl(Declaration::Import(d)) => TestItem::Import(d),
                    Node::Decl(Declaration::Data(d)) => TestItem::Data(d),
                    Node::Decl(Declaration::Def(d)) => TestItem::Def(d),
                    Node::Decl(Declaration::Func(d)) => TestItem::Stmt(Statement::Func(d)),
                    Node::Decl(Declaration::TypeFunc(d)) => TestItem::Stmt(Statement::TypeFunc(d)),
                    Node::Stmt(s) => TestItem::Stmt(s),
                    other => unreachable!("an item of a test, not {other:?}"),
                })
                .collect(),
            other => unreachable!("the items of a test, not {other:?}"),
        };
        Ok(Node::Decl(Declaration::Test(Rc::new(TestDecl { id: fresh_id(), span: span(node), name, children }))))
    }

    fn test_block(&mut self, node: &Cst) -> R<Node> {
        // A def inside a test is the test's (the checker declares it in the
        // test's scope): put in for its name there, and nowhere after the test.
        let outer = self.current_defs.clone();
        let items = node.children[1].children.iter().map(|i| self.to_ast(i)).collect::<R<Vec<_>>>();
        self.current_defs = outer;
        Ok(Node::List(items?))
    }

    fn assert_stmt(&mut self, node: &Cst) -> R<Node> {
        let expr = self.expr(&node.children[1])?;
        Ok(Node::Stmt(Statement::Assert(Rc::new(AssertStmt { id: fresh_id(), span: span(node), expr }))))
    }

    // ------------------------------------------------------------------
    // Types
    // ------------------------------------------------------------------

    // Type = BaseType "->" Type   -- func
    fn type_func(&mut self, node: &Cst) -> R<Node> {
        let input = self.ty(&node.children[0])?;
        let output = self.ty(&node.children[2])?;
        Ok(Node::Type(Type::Func(Rc::new(FuncType { id: fresh_id(), span: span(node), input, output }))))
    }

    // []T, []mut T, [*]T, [*]mut T, and each after a ?
    fn base_type_slice(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        let name = rule.info().name;
        let element = self.ty(node.children.last().unwrap())?;
        let mut result = indexed(span(node), element, IndexedSize::None);
        if name.ends_with("Mut") {
            result.mutable = Some(true);
        }
        if name.starts_with("BaseType_opt") {
            result.optional = Some(true);
        }
        if name.contains("anyPointer") {
            result.many_pointer = Some(true);
        }
        Ok(Node::Type(Type::Indexed(Rc::new(result))))
    }

    fn base_type_pointer(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        let pointee = self.ty(node.children.last().unwrap())?;
        Ok(Node::Type(Type::Pointer(Rc::new(PointerType {
            id: fresh_id(),
            span: span(node),
            pointee,
            mutable: matches!(rule, Rule::BaseType_optPointerMut | Rule::BaseType_pointerMut).then_some(true),
            optional: matches!(rule, Rule::BaseType_optPointerMut | Rule::BaseType_optPointer).then_some(true),
        }))))
    }

    // ?Canvas: a host type that may be null, its none written 0
    fn base_type_opt_named(&mut self, node: &Cst) -> R<Node> {
        let ty = self.ty(&node.children[1])?;
        Ok(Node::Type(Type::Optional(Rc::new(OptionalType { id: fresh_id(), span: span(node), ty }))))
    }

    // [framings]T - array with size/framing, and [framings]mut T
    // [5]T, [12x16]T, [!]T, [5x!]T, etc
    fn base_type_array(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        let Node::Framings(framings) = self.to_ast(&node.children[1])? else { unreachable!("framings") };
        let element = self.ty(node.children.last().unwrap())?;
        let mut result = indexed(span(node), element, framings.size);
        result.specifiers = framings.specifiers;
        if rule == Rule::BaseType_arrayMut {
            result.mutable = Some(true);
        }
        Ok(Node::Type(Type::Indexed(Rc::new(result))))
    }

    // [n]T, [k + 1]T, [0x10]T: a length that is a constant expression, and
    // [N]T: a near miss of [n]T, read as the name
    fn base_type_length(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        // The element before the length, as the TypeScript action reads them
        let element = self.ty(node.children.last().unwrap())?;
        let length = &node.children[1];
        let length = if matches!(rule, Rule::BaseType_lengthUpperMut | Rule::BaseType_lengthUpper) {
            ident_expr(&self.source_string(length), span(length))
        } else {
            self.expr(length)?
        };
        let mut result = indexed(span(node), element, IndexedSize::Expr);
        result.length = Some(length);
        if matches!(rule, Rule::BaseType_lengthMut | Rule::BaseType_lengthUpperMut) {
            result.mutable = Some(true);
        }
        Ok(Node::Type(Type::Indexed(Rc::new(result))))
    }

    // x-separated framings: dimensions and/or specifiers
    // [5] -> size=5, [5x16] -> size=[5,16], [!] -> specifier, [5x!] -> size=5 + specifier
    fn array_framings(&mut self, node: &Cst) -> R<Node> {
        let mut all = vec![self.to_ast(&node.children[0])?];
        for f in &node.children[2].children {
            all.push(self.to_ast(f)?);
        }

        // Separate size items (numbers, 'inferred') from specifiers
        let mut size_items: Vec<Option<f64>> = Vec::new();
        let mut specifiers = Vec::new();
        for item in all {
            match item {
                Node::Num(n) => size_items.push(Some(n)),
                Node::Str(_) => size_items.push(None),
                Node::Specifier(s) => specifiers.push(s),
                other => unreachable!("a framing, not {other:?}"),
            }
        }

        // Determine size
        let size = if size_items.contains(&None) {
            IndexedSize::Inferred
        } else if size_items.len() == 1 {
            IndexedSize::Number(size_items[0].unwrap())
        } else if size_items.len() > 1 {
            IndexedSize::Numbers(size_items.into_iter().flatten().collect())
        } else {
            IndexedSize::None
        };
        Ok(Node::Framings(Framings { size, specifiers }))
    }

    fn base_type_composite(&mut self, node: &Cst) -> R<Node> {
        let fields = match node.children[1].children.first() {
            Some(list) => self.fields(list)?,
            None => Vec::new(),
        };
        Ok(Node::Type(Type::Composite(Rc::new(CompositeType { id: fresh_id(), span: span(node), fields }))))
    }

    // u32#16, or u32#n with a name for the bound: a def the parser knows is
    // put in as it is in an expression, anything else is left for the checker.
    fn ranged_unsigned(&mut self, node: &Cst) -> R<Node> {
        let name = rc(&self.source_string(&node.children[0]));
        let bound = &node.children[2];
        let text = self.source_string(bound);
        let (max, bound) = if text.starts_with(|c: char| c.is_ascii_digit()) {
            (Some(text.parse::<f64>().unwrap_or(f64::NAN)), None)
        } else {
            (None, Some(self.ident_or_def(&text, span(bound))))
        };
        Ok(Node::Type(Type::Primitive(Rc::new(PrimitiveType { id: fresh_id(), span: span(node), name, max, bound }))))
    }

    // u32#(n + 1)
    fn base_type_ranged_computed(&mut self, node: &Cst) -> R<Node> {
        let name = rc(&self.source_string(&node.children[0].children[0]));
        let bound = self.expr(&node.children[1])?;
        Ok(Node::Type(Type::Primitive(Rc::new(PrimitiveType {
            id: fresh_id(),
            span: span(node),
            name,
            max: None,
            bound: Some(bound),
        }))))
    }

    fn base_type_apply(&mut self, node: &Cst) -> R<Node> {
        let name = rc(&self.source_string(&node.children[0].children[0]));
        let mut args = Vec::new();
        for a in as_iteration(&node.children[1]) {
            args.push(match self.to_ast(a)? {
                Node::Type(t) => TypeArg::Type(t),
                Node::ValueArg(v) => TypeArg::Value(v),
                other => unreachable!("an argument of a type, not {other:?}"),
            });
        }
        Ok(Node::Type(Type::Apply(Rc::new(TypeApply { id: fresh_id(), span: span(node), name, args }))))
    }

    // The 8 of Ring(8, u32)
    fn type_arg_value(&mut self, node: &Cst) -> R<Node> {
        let value = self.expr(&node.children[0])?;
        Ok(Node::ValueArg(Rc::new(ValueArg { id: fresh_id(), span: span(node), value })))
    }

    fn comptime_type_int(&mut self, node: &Cst) -> R<Node> {
        let value = match self.expr(&node.children[2])? {
            Expr::Literal(lit) => match &lit.value {
                LiteralValue::Int { value, .. } => value.clone(),
                _ => BigInt::zero(),
            },
            _ => BigInt::zero(),
        };
        Ok(Node::Type(Type::ComptimeInt(Rc::new(ComptimeIntType { id: fresh_id(), span: span(node), value }))))
    }

    fn comptime_type_float(&mut self, node: &Cst) -> R<Node> {
        let value = match self.expr(&node.children[2])? {
            Expr::Literal(lit) => match &lit.value {
                LiteralValue::Float { value, .. } => *value,
                _ => 0.0,
            },
            _ => 0.0,
        };
        Ok(Node::Type(Type::ComptimeFloat(Rc::new(ComptimeFloatType { id: fresh_id(), span: span(node), value }))))
    }

    // ------------------------------------------------------------------
    // Statements
    // ------------------------------------------------------------------

    fn let_stmt(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        let (pattern, ty, value) = if rule == Rule::LetStmt_multi {
            (self.pattern(&node.children[1])?, None, Some(self.expr(&node.children[2])?))
        } else {
            let pwt = self.pwt(&node.children[1])?;
            (pwt.pattern, pwt.ty, self.first_expr(&node.children[2])?)
        };
        Ok(Node::Stmt(Statement::Let(Rc::new(LetStmt { id: fresh_id(), span: span(node), pattern, ty, value }))))
    }

    fn set_stmt(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        let (pattern, ty) = if rule == Rule::SetStmt_multi {
            (self.pattern(&node.children[1])?, None)
        } else {
            let pwt = self.pwt(&node.children[1])?;
            (pwt.pattern, pwt.ty)
        };
        let value = self.expr(&node.children[2])?;
        Ok(Node::Stmt(Statement::Set(Rc::new(SetStmt { id: fresh_id(), span: span(node), pattern, ty, value }))))
    }

    // a, b, c: a positional tuple pattern, as if written (a, b, c).
    fn multi_pattern(&mut self, node: &Cst) -> R<Node> {
        let mut names = vec![&node.children[0]];
        names.extend(as_iteration(&node.children[2]));
        let elements = names
            .into_iter()
            .map(|n| {
                PatternElement::new(PatternElementKind::Positional {
                    pattern: Pattern::Ident(Rc::new(IdentPattern { id: fresh_id(), span: span(n), name: rc(&self.source_string(n)) })),
                })
            })
            .collect();
        Ok(Node::Pattern(Pattern::Tuple(Rc::new(TuplePattern { id: fresh_id(), span: span(node), elements }))))
    }

    fn while_stmt(&mut self, node: &Cst) -> R<Node> {
        let condition = self.expr(&node.children[1])?;
        let body = self.body(&node.children[2])?;
        Ok(Node::Stmt(Statement::While(Rc::new(WhileStmt { id: fresh_id(), span: span(node), condition, body }))))
    }

    fn for_stmt(&mut self, node: &Cst) -> R<Node> {
        let Node::ForBinding(binding) = self.to_ast(&node.children[1])? else { unreachable!("a for binding") };
        let iterable = self.expr(&node.children[3])?;
        let body = self.body(&node.children[4])?;
        Ok(Node::Stmt(Statement::For(Rc::new(ForStmt { id: fresh_id(), span: span(node), binding, iterable, body }))))
    }

    // for i, value in items: the index comes first.
    fn for_binding(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        let c = &node.children;
        let (value, index) = if rule == Rule::ForBinding_withIndex {
            (rc(&self.source_string(&c[2])), Some(rc(&self.source_string(&c[0]))))
        } else {
            (rc(&self.source_string(&c[0])), None)
        };
        Ok(Node::ForBinding(Rc::new(ForBinding { id: fresh_id(), span: span(node), value, index })))
    }

    fn loop_stmt(&mut self, node: &Cst) -> R<Node> {
        let body = self.body(&node.children[1])?;
        Ok(Node::Stmt(Statement::Loop(Rc::new(LoopStmt { id: fresh_id(), span: span(node), body }))))
    }

    fn return_stmt(&mut self, node: &Cst) -> R<Node> {
        let value = self.first_expr(&node.children[1])?;
        let when = self.first_expr(&node.children[2])?;
        Ok(Node::Stmt(Statement::Return(Rc::new(ReturnStmt { id: fresh_id(), span: span(node), value, when }))))
    }

    fn defer_stmt(&mut self, node: &Cst) -> R<Node> {
        let expr = self.expr(&node.children[1])?;
        Ok(Node::Stmt(Statement::Defer(Rc::new(DeferStmt { id: fresh_id(), span: span(node), expr }))))
    }

    fn break_stmt(&mut self, node: &Cst) -> R<Node> {
        let when = self.first_expr(&node.children[1])?;
        Ok(Node::Stmt(Statement::Break(Rc::new(BreakStmt { id: fresh_id(), span: span(node), when }))))
    }

    fn continue_stmt(&mut self, node: &Cst) -> R<Node> {
        let when = self.first_expr(&node.children[1])?;
        Ok(Node::Stmt(Statement::Continue(Rc::new(ContinueStmt { id: fresh_id(), span: span(node), when }))))
    }

    fn assignment_stmt(&mut self, node: &Cst) -> R<Node> {
        let target = LValue::Expr(self.expr(&node.children[0])?);
        let op = AssignOp::parse(&self.source_string(&node.children[1])).expect("an assignment operator");
        let value = self.expr(&node.children[2])?;
        Ok(Node::Stmt(Statement::Assignment(Rc::new(AssignmentStmt {
            id: fresh_id(),
            span: span(node),
            target,
            op,
            value,
        }))))
    }

    fn expression_stmt(&mut self, node: &Cst) -> R<Node> {
        let expr = self.expr(&node.children[0])?;
        Ok(Node::Stmt(Statement::Expression(Rc::new(ExpressionStmt { id: fresh_id(), span: span(node), expr }))))
    }

    // L-Values: ident AccessSuffix*
    fn lvalue(&mut self, node: &Cst) -> R<Node> {
        let ident = &node.children[0];
        let mut result = ident_expr(&self.source_string(ident), span(ident));
        for suffix in &node.children[1].children {
            let Node::Suffix(op) = self.to_ast(suffix)? else { unreachable!("an access suffix") };
            result = apply_postfix_op(result, op, span(suffix));
        }
        Ok(Node::Expr(result))
    }

    // Access Suffixes (shared by LValue and PostfixExpr)
    fn access_suffix(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        let c = &node.children;
        Ok(Node::Suffix(match rule {
            Rule::AccessSuffix_field => PostfixOp::Field { name: rc(&self.source_string(&c[1])) },
            Rule::AccessSuffix_tupleIndex => PostfixOp::TupleIndex { value: js_number(&self.source_string(&c[1])) },
            Rule::AccessSuffix_deref => PostfixOp::Deref,
            Rule::AccessSuffix_typePun => PostfixOp::TypePun { ty: self.ty(&c[1])? },
            Rule::AccessSuffix_index => PostfixOp::Index { expr: self.expr(&c[1])? },
            _ => {
                let start = self.first_expr(&c[1])?;
                let end = self.first_expr(&c[3])?;
                PostfixOp::Slice { start, end }
            }
        }))
    }

    fn primary_expr_unit(&mut self, node: &Cst) -> R<Node> {
        Ok(Node::Expr(Expr::Tuple(Rc::new(TupleExpr {
            id: fresh_id(),
            span: span(node),
            elements: Vec::new(),
            quoted: false,
            mutable: Cell::new(false),
        }))))
    }

    fn primary_expr_sizeof_data(&mut self, node: &Cst) -> R<Node> {
        Ok(Node::Expr(Expr::SizeofData(Rc::new(SizeofDataExpr { id: fresh_id(), span: span(node) }))))
    }

    fn bool_literal(&mut self, node: &Cst) -> R<Node> {
        let value = LiteralValue::Bool { value: self.source_string(node) == "true" };
        Ok(Node::Expr(Expr::Literal(Rc::new(new_literal(value, span(node))))))
    }

    fn base_type_host(&mut self, node: &Cst) -> R<Node> {
        Ok(Node::Type(Type::Host(Rc::new(HostType { id: fresh_id(), span: span(node) }))))
    }

    fn primitive_type(&mut self, node: &Cst) -> R<Node> {
        Ok(Node::Type(Type::Primitive(Rc::new(PrimitiveType {
            id: fresh_id(),
            span: span(node),
            name: rc(&self.source_string(node)),
            max: None,
            bound: None,
        }))))
    }

    // typeIdent = upperStart identChar*
    fn type_ident(&mut self, node: &Cst) -> R<Node> {
        Ok(Node::Type(Type::Ref(Rc::new(TypeRef { id: fresh_id(), span: span(node), name: rc(&self.source_string(node)) }))))
    }

    // ------------------------------------------------------------------
    // Patterns
    // ------------------------------------------------------------------

    fn pattern_tuple(&mut self, node: &Cst) -> R<Node> {
        let Node::List(list) = self.to_ast(&node.children[1])? else { unreachable!("a pattern list") };
        let elements = list
            .into_iter()
            .map(|e| match e {
                Node::PatternElem(e) => e,
                other => unreachable!("an element of a pattern, not {other:?}"),
            })
            .collect();
        Ok(Node::Pattern(Pattern::Tuple(Rc::new(TuplePattern { id: fresh_id(), span: span(node), elements }))))
    }

    fn pattern_ident(&mut self, node: &Cst) -> R<Node> {
        Ok(Node::Pattern(Pattern::Ident(Rc::new(IdentPattern {
            id: fresh_id(),
            span: span(node),
            name: rc(&self.source_string(&node.children[0])),
        }))))
    }

    fn pattern_elem(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        let c = &node.children;
        Ok(Node::PatternElem(PatternElement::new(match rule {
            Rule::PatternElem_namedExplicit => PatternElementKind::Named {
                field: rc(&self.source_string(&c[0])),
                binding: Some(rc(&self.source_string(&c[2]))),
                span: span(node),
            },
            Rule::PatternElem_namedShort => {
                PatternElementKind::Named { field: rc(&self.source_string(&c[0])), binding: None, span: span(node) }
            }
            _ => PatternElementKind::Positional { pattern: self.pattern(&c[0])? },
        })))
    }

    // ------------------------------------------------------------------
    // Expressions
    // ------------------------------------------------------------------

    fn coalesce_expr_coalesce(&mut self, node: &Cst) -> R<Node> {
        let expr = self.expr(&node.children[0])?;
        let fallback = self.expr(&node.children[2])?;
        Ok(Node::Expr(Expr::Coalesce(Rc::new(CoalesceExpr { id: fresh_id(), span: span(node), expr, fallback }))))
    }

    // OrExpr_or, AndExpr_and, CompareExpr_compare, BitOrExpr_or, BitXorExpr_xor,
    // BitAndExpr_and, ShiftExpr_shift, AddExpr_add, MulExpr_mul
    fn binary_expr(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        let c = &node.children;
        // `"|" ~"|"` and `"&" ~"&"` have nothing after the operator but the operand
        let op = BinaryOp::parse(&self.source_string(&c[1])).expect("a binary operator");
        let _ = rule;
        let left = self.expr(&c[0])?;
        let right = self.expr(&c[2])?;
        Ok(Node::Expr(Expr::Binary(Rc::new(BinaryExpr { id: fresh_id(), span: span(node), op, left, right }))))
    }

    // NotExpr_not, UnaryExpr_complement, UnaryExpr_ref
    fn unary_expr(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        let op = match rule {
            Rule::NotExpr_not => UnaryOp::Not,
            Rule::UnaryExpr_complement => UnaryOp::BitNot,
            _ => UnaryOp::AddrOf,
        };
        let operand = self.expr(&node.children[1])?;
        Ok(Node::Expr(Expr::Unary(Rc::new(UnaryExpr { id: fresh_id(), span: span(node), op, operand }))))
    }

    fn unary_expr_neg(&mut self, node: &Cst) -> R<Node> {
        let inner = self.expr(&node.children[1])?;
        let s = span(node);
        // Fold negation into numeric literals, including through annotation/cast wrappers
        let (lit, typed) = match &inner {
            Expr::Annotation(a) => (a.expr.clone(), Some(a.ty.clone())),
            Expr::Cast(c) => (c.expr.clone(), Some(c.ty.clone())),
            _ => (inner.clone(), None),
        };
        // The integer 0 written as a float (`def z: f32 = 0`, whose use is
        // (0:f32)) is no negative integer: negated, it is the float -0, as -t
        // is for a variable t that holds 0, so it is negated as a float is. So
        // may it be where the type is a name (`def zf: F = 0` for `type F =
        // f32`), which the checker sees through.
        let may_be_float = match &typed {
            Some(Type::Ref(_)) => true,
            Some(Type::Primitive(p)) => &*p.name == "f32" || &*p.name == "f64",
            _ => false,
        };
        if let Expr::Literal(l) = &lit {
            let float_zero = may_be_float && matches!(&l.value, LiteralValue::Int { value, .. } if value.is_zero());
            if !float_zero && matches!(l.value, LiteralValue::Int { .. } | LiteralValue::Float { .. }) {
                // A new value, not a change to this one: every use of a def shares the
                // value of the def's literal.
                let value = negated_literal(&l.value);
                let folded = match &inner {
                    Expr::Annotation(a) => {
                        let lit = Expr::Literal(Rc::new(copy_literal(l, l.id, value, Span::new(s.start, l.span.end))));
                        Expr::Annotation(Rc::new(AnnotationExpr { id: a.id, span: s, expr: lit, ty: a.ty.clone() }))
                    }
                    Expr::Cast(c) => {
                        let lit = Expr::Literal(Rc::new(copy_literal(l, l.id, value, Span::new(s.start, l.span.end))));
                        Expr::Cast(Rc::new(CastExpr { id: c.id, span: s, expr: lit, ty: c.ty.clone() }))
                    }
                    _ => Expr::Literal(Rc::new(copy_literal(l, l.id, value, s))),
                };
                return Ok(Node::Expr(folded));
            }
        }
        Ok(Node::Expr(Expr::Unary(Rc::new(UnaryExpr { id: fresh_id(), span: s, op: UnaryOp::Neg, operand: inner }))))
    }

    fn unary_expr_mut(&mut self, node: &Cst) -> R<Node> {
        let operand = &node.children[1];
        let expr = self.expr(operand)?;
        // Set mut flag on the literal (or on the inner literal if wrapped in AnnotationExpr)
        if is_mut_literal(&expr) {
            set_mut(&expr);
            return Ok(Node::Expr(expr));
        }
        if let Expr::Annotation(a) = &expr {
            if is_mut_literal(&a.expr) {
                set_mut(&a.expr);
                return Ok(Node::Expr(expr));
            }
        }
        // mut "ab".fill() is mut of the call: the literal it is meant for is
        // written in parentheses with it.
        let mut receiver = expr.clone();
        loop {
            receiver = match &receiver {
                Expr::Call(e) => e.callee.clone(),
                Expr::Member(e) => e.object.clone(),
                Expr::Index(e) => e.object.clone(),
                Expr::Slice(e) => e.object.clone(),
                _ => break,
            };
        }
        let units = &self.source[operand.start..operand.end];
        let text = String::from_utf16_lossy(units);
        let at = operand.start as i64;
        if receiver.id() != expr.id() && is_mut_literal(&receiver) {
            let r = receiver.span();
            let literal = String::from_utf16_lossy(js_slice(units, r.start as i64 - at, r.end as i64 - at));
            let rest = String::from_utf16_lossy(js_slice(units, r.end as i64 - at, units.len() as i64));
            return literal_error(format!("mut goes on the literal itself: write (mut {literal}){rest}"), span(node));
        }
        literal_error(format!("mut goes before a literal (an array, a string or a tuple), not before {text}"), span(node))
    }

    fn cast_expr_cast(&mut self, node: &Cst) -> R<Node> {
        let expr = self.expr(&node.children[0])?;
        let ty = self.ty(&node.children[2])?;
        Ok(Node::Expr(Expr::Cast(Rc::new(CastExpr { id: fresh_id(), span: span(node), expr, ty }))))
    }

    fn cast_expr_annotation(&mut self, node: &Cst) -> R<Node> {
        let expr = self.expr(&node.children[0])?;
        let ty = self.ty(&node.children[1])?;
        Ok(Node::Expr(Expr::Annotation(Rc::new(AnnotationExpr { id: fresh_id(), span: span(node), expr, ty }))))
    }

    // Postfix: PrimaryExpr PostfixOp*
    fn postfix_expr(&mut self, node: &Cst) -> R<Node> {
        let mut result = self.expr(&node.children[0])?;
        for op in &node.children[1].children {
            let Node::Suffix(suffix) = self.to_ast(op)? else { unreachable!("a postfix operation") };
            result = apply_postfix_op(result, suffix, span(op));
        }
        Ok(Node::Expr(result))
    }

    fn postfix_op_call(&mut self, node: &Cst) -> R<Node> {
        let args = match node.children[1].children.first() {
            Some(list) => self.args(list)?,
            None => Vec::new(),
        };
        Ok(Node::Suffix(PostfixOp::Call { args }))
    }

    fn primary_expr(&mut self, node: &Cst) -> R<Node> {
        let expr = &node.children[0];
        // Handle ident specially - it returns a string but needs to be IdentExpr here
        if expr.rule() == Some(Rule::ident) {
            let name = self.source_string(expr);
            return Ok(Node::Expr(self.ident_or_def(&name, span(expr))));
        }
        self.to_ast(expr)
    }

    fn primary_expr_tuple_or_struct(&mut self, node: &Cst) -> R<Node> {
        let elements = self.args(&node.children[1])?;
        Ok(Node::Expr(Expr::Tuple(Rc::new(TupleExpr {
            id: fresh_id(),
            span: span(node),
            elements,
            quoted: false,
            mutable: Cell::new(false),
        }))))
    }

    fn primary_expr_group(&mut self, node: &Cst) -> R<Node> {
        let expr = self.expr(&node.children[1])?;
        Ok(Node::Expr(Expr::Group(Rc::new(GroupExpr { id: fresh_id(), span: span(node), expr }))))
    }

    fn primary_expr_sizeof(&mut self, node: &Cst) -> R<Node> {
        let ty = self.ty(&node.children[2])?;
        Ok(Node::Expr(Expr::Sizeof(Rc::new(SizeofExpr { id: fresh_id(), span: span(node), ty }))))
    }

    fn primary_expr_constructor(&mut self, node: &Cst) -> R<Node> {
        let type_name = &node.children[0];
        let callee = ident_expr(&self.source_string(type_name), span(type_name));
        let args = match node.children[2].children.first() {
            Some(list) => self.args(list)?,
            None => Vec::new(),
        };
        Ok(Node::Expr(Expr::Call(Rc::new(CallExpr { id: fresh_id(), span: span(node), callee, args }))))
    }

    // ------------------------------------------------------------------
    // If Expression
    // ------------------------------------------------------------------

    fn if_expr(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        let c = &node.children;
        // if let pattern = condition ..., or if condition ...
        let (pattern, at) = if rule == Rule::IfExpr_ifLet { (Some(self.match_pattern_of(&c[2])?), 4) } else { (None, 1) };
        let condition = self.expr(&c[at])?;
        let then_branch = self.body(&c[at + 1])?;
        let mut elifs = Vec::new();
        for e in &c[at + 2].children {
            let Node::Elif(elif) = self.to_ast(e)? else { unreachable!("an elif branch") };
            elifs.push(elif);
        }
        let else_ = match c[at + 3].children.first() {
            Some(e) => Some(self.body(e)?),
            None => None,
        };
        Ok(Node::Expr(Expr::If(Rc::new(IfExpr { id: fresh_id(), span: span(node), pattern, condition, then_branch, elifs, else_ }))))
    }

    fn elif_branch(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        let c = &node.children;
        let (pattern, at) = if rule == Rule::ElifBranch_elifLet { (Some(self.match_pattern_of(&c[2])?), 4) } else { (None, 1) };
        let condition = self.expr(&c[at])?;
        let then_branch = self.body(&c[at + 1])?;
        Ok(Node::Elif(Rc::new(ElifBranch { id: fresh_id(), span: span(node), pattern, condition, then_branch })))
    }

    // ------------------------------------------------------------------
    // Match Expression
    // ------------------------------------------------------------------

    fn match_expr(&mut self, node: &Cst) -> R<Node> {
        let subject = self.expr(&node.children[1])?;
        let mut arms = Vec::new();
        for a in &node.children[3].children {
            let Node::MatchArm(arm) = self.to_ast(a)? else { unreachable!("a match arm") };
            arms.push(arm);
        }
        Ok(Node::Expr(Expr::Match(Rc::new(MatchExpr { id: fresh_id(), span: span(node), subject, arms }))))
    }

    fn match_arm(&mut self, node: &Cst) -> R<Node> {
        let Node::List(list) = self.to_ast(&node.children[0])? else { unreachable!("match patterns") };
        let patterns = list
            .into_iter()
            .map(|p| match p {
                Node::MatchPattern(p) => p,
                other => unreachable!("a match pattern, not {other:?}"),
            })
            .collect();
        let body = match self.to_ast(&node.children[2])? {
            Node::Body(body) => ArmBody::Body(body),
            Node::Expr(expr) => ArmBody::Expr(expr),
            other => unreachable!("the body of a match arm, not {other:?}"),
        };
        Ok(Node::MatchArm(Rc::new(MatchArm { id: fresh_id(), span: span(node), patterns, body })))
    }

    fn match_pattern_elements(&mut self, node: &Cst) -> R<Vec<MatchPatternElement>> {
        let Node::List(list) = self.to_ast(node)? else { unreachable!("a match pattern list") };
        Ok(list
            .into_iter()
            .map(|e| match e {
                Node::MatchPatternElem(e) => e,
                other => unreachable!("an element of a match pattern, not {other:?}"),
            })
            .collect())
    }

    fn match_pattern(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        let c = &node.children;
        let kind = match rule {
            Rule::MatchPattern_constructor => MatchPatternKind::Constructor {
                ty: rc(&self.source_string(&c[0])),
                elements: self.match_pattern_elements(&c[2])?,
                span: span(&c[0]),
            },
            Rule::MatchPattern_tuple => MatchPatternKind::Tuple { elements: self.match_pattern_elements(&c[1])?, quoted: false },
            Rule::MatchPattern_variant => MatchPatternKind::Variant { ty: rc(&self.source_string(&c[0])), span: span(&c[0]) },
            Rule::MatchPattern_binding => MatchPatternKind::Binding { name: rc(&self.source_string(&c[0])), span: span(node) },
            Rule::MatchPattern_literal => match self.expr(&c[0])? {
                // 'ok' matches as the tuple of its codepoints, (111, 107).
                Expr::Tuple(value) => MatchPatternKind::Tuple {
                    elements: value
                        .elements
                        .iter()
                        .map(|e| {
                            let Some(Expr::Literal(lit)) = &e.value else { unreachable!("a codepoint") };
                            MatchPatternElement::Positional {
                                pattern: MatchPattern::new(MatchPatternKind::Literal { value: lit.value.clone() }),
                            }
                        })
                        .collect(),
                    quoted: true,
                },
                Expr::Literal(value) => MatchPatternKind::Literal { value: value.value.clone() },
                other => unreachable!("a literal, not {other:?}"),
            },
            _ => MatchPatternKind::Wildcard,
        };
        Ok(Node::MatchPattern(MatchPattern::new(kind)))
    }

    fn match_pattern_elem(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        let c = &node.children;
        Ok(Node::MatchPatternElem(match rule {
            Rule::MatchPatternElem_named => MatchPatternElement::Named {
                field: rc(&self.source_string(&c[0])),
                span: span(&c[0]),
                pattern: self.match_pattern_of(&c[2])?,
            },
            Rule::MatchPatternElem_namedShort => {
                MatchPatternElement::NamedShort { field: rc(&self.source_string(&c[0])), span: span(&c[0]) }
            }
            _ => MatchPatternElement::Positional { pattern: self.match_pattern_of(&c[0])? },
        }))
    }

    // ------------------------------------------------------------------
    // Arguments
    // ------------------------------------------------------------------

    fn arg_named(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        let name = Some(rc(&self.source_string(&node.children[0])));
        let value = if rule == Rule::Arg_named { Some(self.expr(&node.children[2])?) } else { None };
        Ok(Node::Arg(Rc::new(Arg::new(span(node), name, value))))
    }

    // A type written as a call argument
    fn arg_type(&mut self, node: &Cst) -> R<Node> {
        let ty = &node.children[0];
        let value = Expr::Type(Rc::new(TypeExpr { id: fresh_id(), span: span(ty), ty: self.ty(ty)? }));
        Ok(Node::Arg(Rc::new(Arg::new(span(ty), None, Some(value)))))
    }

    fn arg_positional(&mut self, node: &Cst) -> R<Node> {
        let expr = &node.children[0];
        let value = self.expr(expr)?;
        Ok(Node::Arg(Rc::new(Arg::new(span(expr), None, Some(value)))))
    }

    // ------------------------------------------------------------------
    // Literals
    // ------------------------------------------------------------------

    fn piece(&mut self, node: &Cst) -> R<Piece> {
        match self.to_ast(node)? {
            Node::Str(text) => Ok(Piece::Text(text)),
            Node::Byte(byte) => Ok(Piece::Byte(byte)),
            other => unreachable!("a character, not {other:?}"),
        }
    }

    // The bytes of a template token (head/middle/tail/noSub)
    // The token has delimiters at start/end and templateChar* in between
    fn template_token_bytes(&mut self, node: &Cst) -> R<Vec<u8>> {
        // The second child is always the templateChar* iteration
        let mut pieces = Vec::new();
        for c in &node.children[1].children {
            pieces.push(self.piece(c)?);
        }
        Ok(pieces_to_bytes(pieces))
    }

    fn template(&self, node: &Cst, elements: Vec<Expr>) -> Node {
        Node::Expr(Expr::Array(Rc::new(ArrayExpr {
            id: fresh_id(),
            span: span(node),
            elements,
            template: true,
            mutable: Cell::new(false),
            data_id: Cell::new(None),
        })))
    }

    fn template_literal_plain(&mut self, node: &Cst) -> R<Node> {
        let bytes = self.template_token_bytes(&node.children[0])?;
        if bytes.is_empty() {
            return Ok(self.template(node, Vec::new()));
        }
        Ok(self.template(node, vec![string_literal(bytes, span(node))]))
    }

    fn template_literal_interpolated(&mut self, node: &Cst) -> R<Node> {
        let c = &node.children;
        let mut elements: Vec<Expr> = Vec::new();
        let push_segment = |elements: &mut Vec<Expr>, bytes: Vec<u8>, node: &Cst, trim_start: u64, trim_end: u64| {
            if !bytes.is_empty() {
                let s = span(node);
                elements.push(string_literal(bytes, Span::new(s.start + trim_start, s.end - trim_end)));
            }
        };
        // head: `text${ — skip 1 (`) at start, 2 (${) at end
        let bytes = self.template_token_bytes(&c[0])?;
        push_segment(&mut elements, bytes, &c[0], 1, 2);
        elements.push(self.expr(&c[1])?);
        let mids = &c[2].children;
        let rests = &c[3].children;
        for i in 0..mids.len() {
            // middle: }text${ — skip 1 (}) at start, 2 (${) at end
            let bytes = self.template_token_bytes(&mids[i])?;
            push_segment(&mut elements, bytes, &mids[i], 1, 2);
            elements.push(self.expr(&rests[i])?);
        }
        // tail: }text` — skip 1 (}) at start, 1 (`) at end
        let bytes = self.template_token_bytes(&c[4])?;
        push_segment(&mut elements, bytes, &c[4], 1, 1);
        Ok(self.template(node, elements))
    }

    fn array_literal_repeat(&mut self, node: &Cst) -> R<Node> {
        let value = self.expr(&node.children[1])?;
        let count = self.expr(&node.children[3])?;
        Ok(Node::Expr(Expr::Repeat(Rc::new(RepeatExpr {
            id: fresh_id(),
            span: span(node),
            value,
            count,
            mutable: Cell::new(false),
            data_id: Cell::new(None),
        }))))
    }

    fn array_literal_list(&mut self, node: &Cst) -> R<Node> {
        let mut elements = Vec::new();
        for e in as_iteration(&node.children[1]) {
            elements.push(self.expr(e)?);
        }
        Ok(Node::Expr(Expr::Array(Rc::new(ArrayExpr {
            id: fresh_id(),
            span: span(node),
            elements,
            template: false,
            mutable: Cell::new(false),
            data_id: Cell::new(None),
        }))))
    }

    fn int_literal(&mut self, node: &Cst) -> R<Node> {
        let is_neg = self.source_string(&node.children[0]) == "-";
        let ast = self.expr(&node.children[1])?;
        if is_neg {
            if let Expr::Literal(lit) = &ast {
                if let LiteralValue::Int { value, radix } = &lit.value {
                    let value = LiteralValue::Int { value: -value.clone(), radix: *radix };
                    return Ok(Node::Expr(Expr::Literal(Rc::new(copy_literal(lit, lit.id, value, lit.span)))));
                }
            }
        }
        Ok(Node::Expr(ast))
    }

    // decimalLiteral, hexLiteral, binaryLiteral, octalLiteral
    fn radix_literal(&mut self, node: &Cst, rule: Rule) -> R<Node> {
        let radix = match rule {
            Rule::hexLiteral => 16,
            Rule::binaryLiteral => 2,
            Rule::octalLiteral => 8,
            _ => 10,
        };
        let value = js_bigint(&self.source_string(node));
        Ok(Node::Expr(Expr::Literal(Rc::new(new_literal(LiteralValue::Int { value, radix }, span(node))))))
    }

    fn dozenal_literal(&mut self, node: &Cst) -> R<Node> {
        let text = self.source_string(node);
        let mut value = BigInt::zero();
        for c in text[2..].chars() {
            value *= 12;
            match c {
                '0'..='9' => value += c as u32 - 48,
                'a' | 'A' => value += 10,
                'b' | 'B' => value += 11,
                _ => {}
            }
        }
        Ok(Node::Expr(Expr::Literal(Rc::new(new_literal(LiteralValue::Int { value, radix: 12 }, span(node))))))
    }

    fn float_literal(&mut self, node: &Cst) -> R<Node> {
        let text = self.source_string(node);
        // Its f32, where rounding the f64 it is read as would land on another
        // (decimal_f32)
        let f32 = decimal_f32(&text);
        let value = text.parse::<f64>().unwrap_or(f64::NAN);
        Ok(Node::Expr(Expr::Literal(Rc::new(new_literal(LiteralValue::Float { value, f32 }, span(node))))))
    }

    fn utf8_string(&mut self, node: &Cst) -> R<Node> {
        let mut pieces = Vec::new();
        for c in &node.children[1].children {
            pieces.push(self.piece(c)?);
        }
        Ok(Node::Expr(string_literal(pieces_to_bytes(pieces), span(node))))
    }

    // 'a' is the int 97, and 'ok' the tuple (111, 107): a codepoint for each
    // character or escape, never a byte of its UTF-8 encoding. One codepoint is
    // the value itself, as a parenthesised value is.
    fn codepoint_literal(&mut self, node: &Cst) -> R<Node> {
        let mut parts = Vec::new();
        for c in &node.children[1].children {
            let value = match self.piece(c)? {
                Piece::Text(text) => text.chars().next().map_or(0, |c| c as u32),
                Piece::Byte(byte) => byte as u32,
            };
            parts.push(codepoint(value, span(c)));
        }
        if parts.is_empty() {
            return literal_error(
                "'' holds no character: write one or more between single quotes, or \"\" for an empty string".into(),
                span(node),
            );
        }
        if parts.len() == 1 {
            let mut only = parts.pop().unwrap();
            only.span = span(node);
            return Ok(Node::Expr(Expr::Literal(Rc::new(only))));
        }
        let elements = parts
            .into_iter()
            .map(|value| {
                let at = value.span;
                Rc::new(Arg::new(at, None, Some(Expr::Literal(Rc::new(value)))))
            })
            .collect();
        Ok(Node::Expr(Expr::Tuple(Rc::new(TupleExpr {
            id: fresh_id(),
            span: span(node),
            elements,
            quoted: true,
            mutable: Cell::new(false),
        }))))
    }

    // The text between the quotes of x"..." or b"...", without its whitespace
    fn packed(&self, chars: &Cst) -> Vec<u16> {
        self.source[chars.start..chars.end].iter().copied().filter(|u| !is_space(*u)).collect()
    }

    fn hex_string(&mut self, node: &Cst) -> R<Node> {
        let hex = self.packed(&node.children[1]);
        let bytes = hex_to_bytes(&hex);
        Ok(Node::Expr(string_literal(bytes, span(node))))
    }

    fn base64_string(&mut self, node: &Cst) -> R<Node> {
        let b64 = self.packed(&node.children[1]);
        // Decode base64 to bytes
        let bytes = atob(&b64)?;
        Ok(Node::Expr(string_literal(bytes, span(node))))
    }

    // \xHH is the byte HH in a string, and the codepoint HH in single quotes.
    fn escape_seq_hex(&mut self, node: &Cst) -> R<Node> {
        let digits = format!("{}{}", self.source_string(&node.children[2]), self.source_string(&node.children[3]));
        Ok(Node::Byte(u8::from_str_radix(&digits, 16).unwrap_or(0)))
    }

    // \u{H..} is a character by its codepoint: in a string, its UTF-8 bytes.
    fn escape_seq_unicode(&mut self, node: &Cst) -> R<Node> {
        let hex = self.source_string(&node.children[3]);
        let significant = hex.trim_start_matches('0');
        // /^0*[0-9a-fA-F]{1,6}$/.test(hex) ? parseInt(hex, 16) : Infinity
        let value = if significant.len() <= 6 { u32::from_str_radix(significant, 16).ok().or(Some(0)) } else { None };
        match value {
            Some(value) if value <= 0x10ffff => match char::from_u32(value) {
                Some(c) => Ok(Node::Str(c.to_string())),
                None => literal_error(
                    format!("\\u{{{hex}}} is not a character: D800 to DFFF are UTF-16 surrogates, not codepoints"),
                    span(node),
                ),
            },
            _ => literal_error(format!("\\u{{{hex}}} is not a character: the last codepoint is \\u{{10FFFF}}"), span(node)),
        }
    }
}
