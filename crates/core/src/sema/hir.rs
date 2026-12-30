//! A checked program: what the checker makes of the syntax tree, and all that
//! lowering reads. Every expression has its type, every conversion the
//! language makes implicitly is written out as a node, every name is the
//! thing it names, and a constant is its number. Nothing here is looked up
//! by a source offset.

use super::consts::{Const, LitSet};
use super::types::{TyId, Types};
use crate::span::Span;
use crate::syntax::ast::BinOp;

#[derive(Debug, Default)]
pub struct Program {
    pub types: Types,
    pub memory: Option<Memory>,
    pub globals: Vec<Global>,
    /// In source order, the tests among them where they were asked for.
    pub funcs: Vec<Func>,
}

#[derive(Debug)]
pub struct Memory {
    pub pages: u32,
    pub export: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FuncId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GlobalId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalId(pub u32);

#[derive(Debug)]
pub struct Global {
    pub name: String,
    pub ty: TyId,
    /// A constant for each register of its type, in their order
    pub value: Vec<Const>,
    pub export: Option<String>,
    /// Where it is declared: the exports are in the order they are written
    pub at: u32,
}

/// A variable of the function around a nested function that it uses: its
/// own variable `local` for `outer` there, which it takes as a parameter,
/// and gives back where it assigns it.
#[derive(Clone, Copy, Debug)]
pub struct Capture {
    pub outer: LocalId,
    pub local: LocalId,
    pub written: bool,
}

#[derive(Debug)]
pub struct Func {
    /// What a call names it by: functions are written in another order
    /// than they are numbered in
    pub id: FuncId,
    pub name: String,
    /// The first `params` locals are the parameters.
    pub params: usize,
    pub locals: Vec<Local>,
    pub result: TyId,
    pub body: Vec<Stmt>,
    /// Whether control can reach the end of the body.
    pub ends: bool,
    pub export: Option<String>,
    /// `inline func`: its body is put in at each call, and it is a function
    /// of the module only where it is exported
    pub inline: bool,
    /// Its statements, each from where it starts to where it ends, with
    /// where a `let` written there would be declared: after a `let`'s
    /// value, at the start of any other. In the order of the source
    /// (`in_source_order`), a statement before the ones in it.
    pub stmts: Vec<(u32, u32, u32)>,
    /// A `test` block: the name it is exported under in a test build.
    pub test: Option<String>,
    /// A test, or a function declared in one
    pub of_test: bool,
    /// Of a nested function: what it captures, in the order the function
    /// around it declares them
    pub captures: Vec<Capture>,
    /// The function a nested function is declared in
    pub nested_in: Option<FuncId>,
    pub span: Span,
}

#[derive(Debug)]
pub struct Local {
    pub name: String,
    pub ty: TyId,
    /// Where its name is declared. A function's locals are in the order
    /// they are declared in, whatever order they were checked in.
    pub at: u32,
    /// A local the compiler adds, to hold a value it computes once. These
    /// come after the variables the source declares.
    pub temp: bool,
    /// A named result: a local only where the body assigns it, and
    /// declared where it first does
    pub result: bool,
    /// How its registers are named (`lower`): a `let` of one register has
    /// the variable's own name, though it is a struct of one field
    pub plain_if_one: bool,
    /// A variable that shares its registers with no other of its name: a
    /// loop's `_`
    pub alone: bool,
    /// A name an `if let` or a `while let` gives: it shares its registers
    /// with those of its name that are given so too, and with no `let`'s
    pub bound: bool,
}

/// The type an expression has while it is inferred: a concrete type, or the
/// exact values a literal expression may be until it meets one.
#[derive(Clone, Debug, PartialEq)]
pub enum Ty {
    Is(TyId),
    Lit(LitSet),
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub ty: Ty,
    pub span: Span,
}

impl Expr {
    /// The concrete type: every expression has one once its statement is
    /// checked.
    pub fn ty(&self) -> TyId {
        match &self.ty {
            Ty::Is(ty) => *ty,
            Ty::Lit(_) => TyId::ERROR,
        }
    }

    pub fn error(span: Span) -> Expr {
        Expr { kind: ExprKind::Error, ty: Ty::Is(TyId::ERROR), span }
    }

    pub fn is_error(&self) -> bool {
        self.ty == Ty::Is(TyId::ERROR)
    }

    /// Whether it is refused, with what is wrong said: also one that has
    /// the type written on it all the same.
    pub fn refused(&self) -> bool {
        matches!(self.kind, ExprKind::Error | ExprKind::AtFloat)
    }

    /// The number an expression is known to be where the program is
    /// compiled, and whether nothing has to run for it (`ExprKind::Known`).
    /// Each expression has its number at hand: none is computed again
    /// from its operands.
    pub fn known(&self) -> Option<(Const, bool)> {
        match &self.kind {
            ExprKind::Const(c) => Some((c.clone(), true)),
            ExprKind::Size(n) => Some((Const::Int((*n).into()), true)),
            ExprKind::Known { number, idle, .. } => Some((number.clone(), *idle)),
            // (the length of what is computed first)
            ExprKind::After(_, second) => second.known().map(|(number, _)| (number, false)),
            ExprKind::Error
            | ExprKind::AtFloat
            | ExprKind::Local(_)
            | ExprKind::Global(_)
            | ExprKind::Neg(_)
            | ExprKind::Complement(_)
            | ExprKind::Not(_)
            | ExprKind::Binary(..)
            | ExprKind::ShrExact(..)
            | ExprKind::Compare(..)
            | ExprKind::And(..)
            | ExprKind::Or(..)
            | ExprKind::Convert(..)
            | ExprKind::Call(..)
            | ExprKind::Builtin(..)
            | ExprKind::If { .. }
            | ExprKind::Tuple { .. }
            | ExprKind::Repeat(..)
            | ExprKind::Part { .. }
            | ExprKind::Variant { .. }
            | ExprKind::Tag(_)
            | ExprKind::Payload { .. }
            | ExprKind::Held { .. } => None,
        }
    }

    /// Whether the length of a global or of a part is in a known number.
    pub fn placed(&self) -> bool {
        matches!(self.kind, ExprKind::Known { placed: true, .. })
    }

    /// The number of a constant the program is compiled with: one that
    /// nothing runs for.
    pub fn number(&self) -> Option<Const> {
        self.known().and_then(|(number, idle)| idle.then_some(number))
    }

    pub fn constant(&self) -> Option<&Const> {
        match &self.kind {
            ExprKind::Const(c) => Some(c),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    /// Refused: an error was reported for it.
    Error,
    /// An operator refused for an integer at a float: the float is the type
    /// the operand next to it meets, and no place takes it
    AtFloat,
    Const(Const),
    Local(LocalId),
    Global(GlobalId),
    Neg(Box<Expr>),
    Complement(Box<Expr>),
    Not(Box<Expr>),
    /// Arithmetic and bitwise operators: both operands have the node's type.
    /// A shift or rotation: the left operand has it, the count a type of its own.
    Binary(BinOp, Box<Expr>, Box<Expr>),
    /// `>>` of two literal types, where the count may be the width of the
    /// type or more: a shift of literals is exact, whatever the count, and
    /// one wasm instruction reads only the count's low bits.
    ShrExact(Box<Expr>, Box<Expr>),
    /// The operands have one type; the node's is bool.
    Compare(BinOp, Box<Expr>, Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    /// To the node's type. Of a struct, a tuple or an array, which no
    /// conversion changes: a literal given its type, `(1, 2): Pair`, which
    /// is a value from there on, and no destination converts its parts.
    Convert(Conversion, Box<Expr>),
    Call(FuncId, Vec<Expr>),
    Builtin(Builtin, Vec<Expr>),
    /// An `if` that gives a value. With no `else` its type is `()`.
    If {
        branches: Vec<(Expr, Block)>,
        otherwise: Option<Block>,
    },
    /// A tuple, a struct or an array made of its parts: `(a, b)`,
    /// `(x: 1, y: 2)`, `Point(1, 2)`, `[a, b]`. The parts are in the order
    /// written, which is the order they are computed in.
    Tuple {
        parts: Vec<Expr>,
        /// Where names give the fields in another order than the type has
        /// them: the part of each field
        order: Option<Vec<u32>>,
        /// Of a literal: the name each part is written with, and where. A
        /// destination still converts a literal part by part, by those
        /// names. A constructor's value is a value.
        literal: Option<Vec<Option<(String, u32)>>>,
        /// Of a literal: whether it was written of untyped constants
        /// alone. A set it is a member of may since have given its parts
        /// the types of the other members, and a brand takes it as it is
        /// by itself.
        constants: bool,
    },
    /// `[v; N]`: the value written out N times, and whether it was written
    /// of an untyped constant (as `constants` of a `Tuple`)
    Repeat(Box<Expr>, u32, bool),
    /// A part of a compound value: field or element `index` of it (`p.x`,
    /// `t.0`, `a[2]`)
    Part {
        of: Box<Expr>,
        index: u32,
    },
    /// A value of an enum, made of its variant's tag and payload: `Red`,
    /// `Rgb(1, 2, 3)`. The parts are in the order written, as a tuple's
    /// are, and `order` says which part is which field where names give
    /// them in another order.
    Variant {
        index: u32,
        parts: Vec<Expr>,
        order: Option<Vec<u32>>,
    },
    /// The tag of an enum that is a place (a variable, a global, a part of
    /// one). Its type is `u32`, or `bool` for an enum of two variants,
    /// whose tag is tested as one.
    Tag(Box<Expr>),
    /// Field `field` of variant `variant`, read out of the slots of an enum
    /// that is a place: what a pattern binds a name to
    Payload {
        of: Box<Expr>,
        variant: u32,
        field: u32,
    },
    /// `value` computed once into `local`, a local of the compiler's own,
    /// then `then`, which reads it: the value of an `if let` that is no
    /// place, with the test of its tag
    Held {
        local: LocalId,
        value: Box<Expr>,
        then: Box<Expr>,
    },
    /// The second, after the first is computed for what it does and
    /// dropped: `f().len`
    After(Box<Expr>, Box<Expr>),
    /// A number the type gives: `sizeof(T)`, and the `.len` of an array
    /// that is a variable or a part of one. Its number is known
    /// (`Expr::known`), and what is computed with it is left as it is
    /// written: `sizeof(T) + 1` is an addition.
    Size(u32),
    /// An operation on numbers that are known, one of them no plain
    /// constant (`sizeof(T) - 1`, `v.len * 2`, `sizeof(T) to f64`): the
    /// number it comes to, which the next operation is computed from and
    /// has to fit its type, and the operation as it is written, which is
    /// what runs.
    Known {
        number: Const,
        /// Nothing runs to know it. Not so for a length read of a value
        /// that is computed (`h().len`): its number checks what is
        /// computed from it, and is no constant to give a length, an
        /// index or a global.
        idle: bool,
        /// The length of a global or of a part is in it: it is written
        /// out as it stands also where a builtin picks one of constants
        placed: bool,
        of: Box<Expr>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conversion {
    /// Nothing is lost: implicit, or written `as` or `to`
    Widen,
    /// To a number, losing what the target does not hold: `to`, or `as`
    /// within 32 bits
    Convert,
    /// The same bits as the other kind of number
    Bits,
    /// Truncated and saturated
    Within,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    Sqrt,
    Ceil,
    Floor,
    Trunc,
    Nearest,
    Copysign,
    Abs,
    Min,
    Max,
    Clz,
    Ctz,
    Popcnt,
    MulHi,
}

impl Builtin {
    pub fn named(name: &str) -> Option<Builtin> {
        Some(match name {
            "sqrt" => Builtin::Sqrt,
            "ceil" => Builtin::Ceil,
            "floor" => Builtin::Floor,
            "trunc" => Builtin::Trunc,
            "nearest" => Builtin::Nearest,
            "copysign" => Builtin::Copysign,
            "abs" => Builtin::Abs,
            "min" => Builtin::Min,
            "max" => Builtin::Max,
            "clz" => Builtin::Clz,
            "ctz" => Builtin::Ctz,
            "popcnt" => Builtin::Popcnt,
            "mul_hi" => Builtin::MulHi,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Builtin::Sqrt => "sqrt",
            Builtin::Ceil => "ceil",
            Builtin::Floor => "floor",
            Builtin::Trunc => "trunc",
            Builtin::Nearest => "nearest",
            Builtin::Copysign => "copysign",
            Builtin::Abs => "abs",
            Builtin::Min => "min",
            Builtin::Max => "max",
            Builtin::Clz => "clz",
            Builtin::Ctz => "ctz",
            Builtin::Popcnt => "popcnt",
            Builtin::MulHi => "mul_hi",
        }
    }

    pub fn arity(self) -> usize {
        match self {
            Builtin::Copysign | Builtin::Min | Builtin::Max | Builtin::MulHi => 2,
            _ => 1,
        }
    }
}

/// Statements, and the value of the last where the block gives one.
#[derive(Clone, Debug, Default)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub value: Option<Box<Expr>>,
}

/// A variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Local(LocalId),
    Global(GlobalId),
}

/// What is assigned: a variable, or a part of one. A part of a variable is
/// some of its registers, one after another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub root: Place,
    /// The first register of the variable that is assigned
    pub first: u32,
    /// How many are: all of them for the variable itself
    pub count: u32,
}

/// A part of a pattern, for the registers of the value it stands at.
#[derive(Clone, Debug)]
pub struct Taker {
    /// How many registers of the value
    pub count: u32,
    /// Where they go, or nowhere: `_`, or a field no part names
    pub to: Option<Target>,
    /// The type of the value's field and of the variable, where the
    /// variable's is wider: converted as it is assigned
    pub widen: Option<(TyId, TyId)>,
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Set(Target, Expr),
    /// A pattern takes a value apart: `let (a, _, c) = v`, `(q, r) = v`.
    /// The takers are in the order of the value's registers.
    Unpack(Vec<Taker>, Expr),
    /// An expression whose value, if it has one, is dropped
    Expr(Expr),
    If {
        branches: Vec<(Expr, Vec<Stmt>)>,
        otherwise: Vec<Stmt>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    Loop {
        label: Option<String>,
        body: Vec<Stmt>,
    },
    Do {
        label: Option<String>,
        body: Vec<Stmt>,
    },
    /// `for var in count`. `breaks`: the body leaves the loop with a `break`.
    /// The count may leave it too, or go back to where the count starts.
    For {
        var: LocalId,
        count: Expr,
        count_breaks: bool,
        count_continues: bool,
        body: Vec<Stmt>,
        breaks: bool,
    },
    Return {
        value: Option<Expr>,
        when: Option<Expr>,
    },
    /// `frame` counts the loops and `do`s around the statement, 0 the innermost.
    Break {
        frame: u32,
        when: Option<Expr>,
    },
    Continue {
        frame: u32,
        when: Option<Expr>,
    },
    /// A call that runs where its block is left, by any way out of it
    Defer(Expr),
    /// `offset` is where the assert is written, for a test build's report.
    Assert {
        cond: Expr,
        offset: u32,
    },
    /// A trap: the statement `unreachable`. The deferred calls of its block
    /// are still written after it.
    Unreachable,
    /// The `else` of an `if let` chain that names every variant, where no
    /// variant has the tag: a trap, and all there is of that branch.
    NoVariant,
}

/// Whether statements end by leaving their block: with a `return`, a `break`
/// or a `continue` that has no condition. The block's deferred calls are
/// written out where it is left, and not again at its end.
pub fn exits(stmts: &[Stmt]) -> bool {
    matches!(stmts.last(), Some(Stmt::Return { when: None, .. } | Stmt::Break { when: None, .. } | Stmt::Continue { when: None, .. }))
}

/// The statements of a function in the order of the source, each before
/// the ones in it: the checker meets them in the order it checks them,
/// which is another where a `when` is checked before its value.
pub fn in_source_order(mut stmts: Vec<(u32, u32, u32)>) -> Vec<(u32, u32, u32)> {
    stmts.sort_by_key(|&(start, end, _)| (start, std::cmp::Reverse(end)));
    stmts
}
