//! A checked program: what the checker makes of the syntax tree, and all that
//! lowering reads. Every expression has its type, every conversion the
//! language makes implicitly is written out as a node, every name is the
//! thing it names, and a constant is its number. Nothing here is looked up
//! by a source offset.

use std::collections::{HashMap, HashSet};

use super::consts::{Const, LitSet};
use super::count::Count;
pub use super::flow::When;
use super::types::{TyId, Types};
use super::worked::{Promise, Worked};
use super::writes::Part;
use crate::span::Span;
use crate::syntax::ast::BinOp;

#[derive(Debug, Default)]
pub struct Program {
    pub types: Types,
    pub memory: Option<Memory>,
    /// In the order written, those of the tests after the program's own
    pub imports: Vec<Import>,
    pub globals: Vec<Global>,
    /// In source order, the tests among them where they were asked for.
    pub funcs: Vec<Func>,
    /// What is laid out in memory when the program is compiled, in the
    /// order written: `data`, strings, and the literals `&` lays out
    pub data: Vec<Datum>,
    /// Whether the program declares data: it has a memory then, even
    /// where the data is no bytes
    pub uses_memory: bool,
    /// The casts to a range, and of a number to an address, that are seen to
    /// be right or wrong once the data is laid out
    pub promises: Vec<Promise>,
    /// Data whose address a promise is about, and which its literal does not
    /// hold, as the part with the cast is left out of it (`field_alone`): it
    /// is laid out where the data beside it is. Or always, for a global, and
    /// for a value of which a number alone is kept (`number_alone`)
    pub promised: Vec<(Option<DataId>, DataId)>,
    /// Where an expression starts inside the parentheses that its span
    /// begins and ends with
    pub grouped: HashMap<Span, u32>,
    /// Where each of its files starts, and how a message names it, in the
    /// order of their places
    pub files: Vec<(u32, String)>,
}

impl Program {
    /// The file that a place is in, as a message of another file names it:
    /// nothing in one that is in the same.
    pub fn in_file(&self, at: u32, said_at: u32) -> String {
        let file = |at: u32| self.files.partition_point(|(from, _)| *from <= at).saturating_sub(1);
        match self.files.get(file(at)) {
            Some((_, name)) if file(at) != file(said_at) => format!(", in {name}"),
            _ => String::new(),
        }
    }

    /// Where an expression is written, the parentheses around it left out:
    /// what lowering names the locals it adds for one after.
    pub fn starts(&self, e: &Expr) -> u32 {
        self.grouped.get(&e.span).copied().unwrap_or(e.span.start)
    }
}

impl Program {
    /// Where the first value is that is an error, or has no type: of a
    /// global, a variable, a function's result or an expression.
    pub(super) fn refused(&self) -> Option<u32> {
        let global = |global: &&Global| {
            let values = if global.from_host { 0 } else { self.types.count(global.ty) };
            global.ty.is_error() || global.value.len() as u64 != values
        };
        let globals = self.globals.iter().find(global).map(|global| global.at);
        let func = |func: &Func| func.refused().or_else(|| func.open(&self.types));
        globals.or_else(|| self.funcs.iter().find_map(func)).or_else(|| self.unlaid())
    }

    /// Where the first literal is written that the program reaches and that
    /// is laid out as nothing: its address met no type, and took none by
    /// default.
    fn unlaid(&self) -> Option<u32> {
        let mut todo: Vec<DataId> = Vec::new();
        for func in &self.funcs {
            each_expr(&func.body, &mut |e| match e.kind {
                ExprKind::Data(id) | ExprKind::Cell { data: id, .. } => todo.push(id),
                _ => {}
            });
        }
        todo.extend((0..self.data.len() as u32).map(DataId).filter(|id| self.data[id.0 as usize].name.is_some()));
        let mut seen = vec![false; self.data.len()];
        while let Some(id) = todo.pop() {
            let datum = &self.data[id.0 as usize];
            if self.types.literal(datum.ty) {
                return Some(datum.span.start);
            }
            if !std::mem::replace(&mut seen[id.0 as usize], true) {
                datum.bytes.named(&mut todo);
                datum.bytes.copied(&mut todo);
            }
        }
        None
    }
}

impl Func {
    /// Where the first value in it that is an error is.
    pub fn refused(&self) -> Option<u32> {
        if self.result.is_error() {
            return Some(self.span.start);
        }
        let mut at = self.locals.iter().find(|local| local.ty.is_error()).map(|local| local.at);
        each_expr(&self.body, &mut |e| {
            if at.is_none() && (matches!(e.kind, ExprKind::Error | ExprKind::AtFloat) || e.ty == Ty::Is(TyId::ERROR)) {
                at = Some(e.span.start);
            }
        });
        at
    }

    /// Where the first literal in it is that has met no type and taken none
    /// by default: also one that is dropped, which has no register to be
    /// dropped from. (`None` in every program: each literal is given its
    /// type where the value that it is in arrives.)
    pub fn open(&self, types: &Types) -> Option<u32> {
        let open = |ty: &Ty| match ty {
            Ty::Lit(_) => true,
            Ty::Is(ty) => types.literal(*ty),
        };
        let mut at = None;
        each_expr(&self.body, &mut |e| {
            if at.is_none() && open(&e.ty) {
                at = Some(e.span.start);
            }
        });
        at
    }
}

#[derive(Debug)]
pub struct Memory {
    pub pages: u32,
    /// Whether the declaration writes how many pages: with none written,
    /// it is what the data needs
    pub given: bool,
    pub export: Option<String>,
    /// Where it is declared
    pub at: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FuncId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GlobalId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DataId(pub u32);

/// A literal laid out in memory (reference 9.0): its bytes as they are
/// known when the program is compiled, and what is asked of where it lies.
#[derive(Clone, Debug)]
pub struct Datum {
    pub bytes: Lay,
    /// What the bytes are laid out as. Of a literal that has met no type
    /// yet, and is not laid out, the type of its address (`TyKind::Unlaid`)
    pub ty: TyId,
    /// The program reads it as another type than it is laid out as, by a
    /// cast of its address or a view
    pub viewed: bool,
    /// A multiple of this is where it starts
    pub align: u8,
    /// Its bytes are its own: it is written when the program runs
    /// (`mut`, a part known only then), so it shares them with no other
    pub own: bool,
    /// A terminated array, which is laid out before the rest
    pub first: bool,
    /// Of a test: after all of the program's
    pub late: bool,
    /// Where `@` places it, and where that is written
    pub at: Option<(u32, u32)>,
    /// What a message names it by: the name of the `data`
    pub name: Option<String>,
    /// Where it is written
    pub span: Span,
    /// Its turn among the data: counted where it is made, and for a
    /// string where it meets the type of its place. Data is laid out in
    /// this order.
    pub order: u32,
}

/// Bytes of data, as they are written: a repeat is not written out, and
/// zeros are a count.
#[derive(Clone, Debug)]
pub enum Lay {
    Bytes(Vec<u8>),
    Zeros(u64),
    Seq(Vec<Lay>),
    Repeat(Box<Lay>, u64),
    /// The address of other data, and bytes on from it: 4 bytes
    Address(DataId, u32),
    /// The address of a copy of other data, laid out anew each time this
    /// is written, and bytes on from it: a cell that is written through
    /// its address, in a repeat, is one of its own for each copy
    Copy(DataId, u32),
    /// What is worked out from the address of data, and how many bytes it
    /// takes
    Worked(Box<Worked>, u64),
}

impl Lay {
    /// Whether the bytes hold the address of the data `id`.
    pub fn names(&self, id: DataId) -> bool {
        match self {
            Lay::Bytes(_) | Lay::Zeros(_) => false,
            Lay::Seq(parts) => parts.iter().any(|part| part.names(id)),
            Lay::Repeat(of, _) => of.names(id),
            Lay::Address(named, _) | Lay::Copy(named, _) => *named == id,
            Lay::Worked(of, _) => {
                let mut named = Vec::new();
                of.named(&mut named);
                named.contains(&id)
            }
        }
    }

    pub fn size(&self) -> u64 {
        match self {
            Lay::Bytes(bytes) => bytes.len() as u64,
            Lay::Zeros(n) => *n,
            Lay::Seq(parts) => parts.iter().fold(0u64, |sum, part| sum.saturating_add(part.size())),
            Lay::Repeat(of, n) => of.size().saturating_mul(*n),
            Lay::Address(..) | Lay::Copy(..) => 4,
            Lay::Worked(_, size) => *size,
        }
    }

    /// The bytes up to the last that is not zero: how many there are.
    pub fn used(&self) -> u64 {
        match self {
            Lay::Bytes(bytes) => bytes.iter().rposition(|b| *b != 0).map_or(0, |at| at as u64 + 1),
            Lay::Zeros(_) => 0,
            Lay::Seq(parts) => {
                let (mut at, mut used) = (0u64, 0u64);
                for part in parts {
                    let own = part.used();
                    if own > 0 {
                        used = at.saturating_add(own);
                    }
                    at = at.saturating_add(part.size());
                }
                used
            }
            Lay::Repeat(of, n) => match of.used() {
                0 => 0,
                used => of.size().saturating_mul(n.saturating_sub(1)).saturating_add(used),
            },
            // (an address is never 0)
            Lay::Address(..) | Lay::Copy(..) => 4,
            // (nor is what comes of one known to be)
            Lay::Worked(_, size) => *size,
        }
    }

    /// The data it holds the address of, in the order written. (Not what
    /// it holds the address of a copy of: that data is laid out nowhere
    /// itself.)
    pub fn named(&self, out: &mut Vec<DataId>) {
        match self {
            Lay::Address(id, _) => out.push(*id),
            Lay::Worked(of, _) => of.named(out),
            Lay::Seq(parts) => parts.iter().for_each(|part| part.named(out)),
            Lay::Repeat(of, n) if *n > 0 => of.named(out),
            _ => {}
        }
    }

    /// The data it holds the address of a copy of, in the order written.
    pub fn copied(&self, out: &mut Vec<DataId>) {
        match self {
            Lay::Copy(id, _) => out.push(*id),
            Lay::Seq(parts) => parts.iter().for_each(|part| part.copied(out)),
            Lay::Repeat(of, n) if *n > 0 => of.copied(out),
            _ => {}
        }
    }

    /// The same bytes, with a copy of its own where it holds the address
    /// of data that `apart` says is written through that address.
    pub fn with_copies(self, apart: &dyn Fn(DataId) -> bool) -> Lay {
        match self {
            Lay::Address(id, more) if apart(id) => Lay::Copy(id, more),
            Lay::Seq(parts) => Lay::Seq(parts.into_iter().map(|part| part.with_copies(apart)).collect()),
            Lay::Repeat(of, n) => Lay::Repeat(Box::new(of.with_copies(apart)), n),
            other => other,
        }
    }
}

/// A global's value in one register.
#[derive(Clone, Debug)]
pub enum Init {
    Const(Const),
    /// The address of data, and bytes on from it
    Address(DataId, u32),
    /// What is worked out from one
    Worked(Worked),
}

#[derive(Debug)]
pub struct Global {
    pub name: String,
    pub ty: TyId,
    /// A constant for each register of its type, in their order: of one
    /// that the host gives there are none
    pub value: Vec<Init>,
    /// It is imported, one of `Program::imports`
    pub from_host: bool,
    pub export: Option<String>,
    /// Where it is declared: the exports are in the order they are written
    pub at: u32,
    /// Declared with no value: for each register that is a plain pointer,
    /// how it is told to be set. It is 0 until the program sets it, and a
    /// test build checks each read of it (reference 3.3). Empty for a
    /// global that has a value.
    pub unset: Vec<Option<Unset>>,
}

/// A register of a global that is a plain pointer with no value yet.
#[derive(Clone, Debug)]
pub struct Unset {
    /// How a report names it: `gen`, `heap.items`, `ends[1]`
    pub shown: String,
    /// The registers of the global that are the tags of the enums it lies
    /// in, the outermost first. All zeros are the first variant of each,
    /// and a value of another variant is one the program gave.
    pub tags: Vec<u32>,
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

/// What the program takes from the host (reference 7.1): one import of the
/// module for each register of a global, and one for a function.
#[derive(Debug)]
pub struct Import {
    pub module: String,
    pub name: String,
    pub what: Imported,
}

impl Import {
    pub fn func(&self) -> Option<&HostFunc> {
        match &self.what {
            Imported::Func(func) => Some(func),
            Imported::Global(_) => None,
        }
    }
}

#[derive(Debug)]
pub enum Imported {
    Func(HostFunc),
    /// One of `Program::globals`, `Global::from_host`
    Global(GlobalId),
}

#[derive(Debug)]
pub struct HostFunc {
    /// What a call names it by
    pub id: FuncId,
    pub name: String,
    /// Each by the name it has in the source, or by none
    pub params: Vec<(String, TyId)>,
    pub result: TyId,
    /// Where its import is written
    pub at: u32,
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
    /// And its name as a report shows it, after those of its groups:
    /// `group > name`
    pub title: Option<String>,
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
    /// Of a slice that a `let` gives a range: what the statements after
    /// the `let` read of it. Of any other variable, all.
    pub reads: Reads,
}

/// What is read of a slice variable: nothing, its elements one after
/// another in loops, an element or its length, or the slice itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reads {
    None,
    Loops,
    Elements,
    All,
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
    /// The address and the length of a slice that is made of the two,
    /// whichever of them is written first. None for any other value of two
    /// parts: a struct may have an address and a number too.
    pub fn pair(&self, types: &Types) -> Option<[&Expr; 2]> {
        let Ty::Is(ty) = self.ty else { return None };
        matches!(types.held(ty), super::types::TyKind::Slice { .. }).then(|| self.two())?
    }

    /// `pair`, of what is known to be a slice.
    fn two(&self) -> Option<[&Expr; 2]> {
        let ExprKind::Tuple { parts, order, literal: None, .. } = &self.kind else { return None };
        (parts.len() == 2).then(|| [0, 1].map(|field| &parts[part_of(order, field)]))
    }

    /// Whether it gives no value at all: a call of a function with no
    /// result, or an `if` a branch of which gives none. (`()` written out,
    /// or a variable of its type, is a value.)
    pub fn is_nothing(&self) -> bool {
        let gives = |block: &Block| block.value.as_ref().is_some_and(|value| !value.is_nothing());
        self.ty == Ty::Is(TyId::UNIT)
            && match &self.kind {
                ExprKind::Call(..) | ExprKind::Builtin(..) => true,
                ExprKind::If { branches, otherwise, .. } => {
                    !otherwise.as_ref().is_some_and(gives) || !branches.iter().all(|(_, block)| gives(block))
                }
                _ => false,
            }
    }

    /// Whether this is a literal laid out in a cell of its own, with
    /// parts stored when it is evaluated: its address, or the slice of
    /// it. Among the stores of a cell it is in, it is evaluated for
    /// those stores alone: its address is in the cell already.
    pub fn is_inner_cell(&self, types: &Types) -> bool {
        match &self.kind {
            ExprKind::Cell { stores, .. } => !stores.is_empty(),
            _ => self.pair(types).is_some_and(|[address, len]| {
                matches!(&address.kind, ExprKind::Cell { stores, .. } if !stores.is_empty()) && len.constant().is_some()
            }),
        }
    }

    /// Puts a constant at a place, with all that it is computed from.
    pub fn place(&mut self, at: Span) {
        self.span = at;
        match &mut self.kind {
            ExprKind::Neg(a) | ExprKind::Complement(a) | ExprKind::Convert(_, a) | ExprKind::Known { of: a, .. } => a.place(at),
            ExprKind::Binary(_, a, b) | ExprKind::ShrExact(a, b) | ExprKind::After(a, b) => {
                a.place(at);
                b.place(at);
            }
            ExprKind::Builtin(_, args) => args.iter_mut().for_each(|arg| arg.place(at)),
            _ => {}
        }
    }

    /// The expression and every expression it is computed from, the
    /// values of the blocks of an `if` among them.
    pub fn each<'e>(&'e self, visit: &mut dyn FnMut(&'e Expr)) {
        visit(self);
        match &self.kind {
            ExprKind::Neg(a)
            | ExprKind::Complement(a)
            | ExprKind::Not(a)
            | ExprKind::Convert(_, a)
            | ExprKind::Repeat(a, ..)
            | ExprKind::Tag(a) => a.each(visit),
            ExprKind::Part { of, .. }
            | ExprKind::Payload { of, .. }
            | ExprKind::Known { of, .. }
            | ExprKind::Promised { value: of, .. } => of.each(visit),
            ExprKind::Held { value, then, .. } => {
                value.each(visit);
                then.each(visit);
            }
            ExprKind::At { address, .. } => address.each(visit),
            ExprKind::Offset { base, .. } | ExprKind::View { of: base, .. } => base.each(visit),
            ExprKind::Move { base, index, .. } => {
                base.each(visit);
                index.each(visit);
            }
            ExprKind::Element { of, index, .. } => {
                of.each(visit);
                index.each(visit);
            }
            ExprKind::Coalesce { of, fallback, .. } => {
                of.each(visit);
                fallback.each(visit);
            }
            ExprKind::IsNone { of, .. } | ExprKind::Bind { value: of, .. } => of.each(visit),
            ExprKind::Range { of, start, end, .. } => {
                of.each(visit);
                for bound in start.iter().chain(end.iter()) {
                    bound.each(visit);
                }
            }
            ExprKind::Cell { stores, .. } => stores.iter().for_each(|(_, value)| value.each(visit)),
            ExprKind::Tuple { parts, .. } | ExprKind::Variant { parts, .. } => parts.iter().for_each(|part| part.each(visit)),
            ExprKind::Binary(_, a, b)
            | ExprKind::ShrExact(a, b)
            | ExprKind::Compare(_, a, b)
            | ExprKind::And(a, b)
            | ExprKind::Or(a, b)
            | ExprKind::After(a, b) => {
                a.each(visit);
                b.each(visit);
            }
            ExprKind::Call(_, args) | ExprKind::Builtin(_, args) => args.iter().for_each(|arg| arg.each(visit)),
            ExprKind::If { branches, otherwise, .. } => {
                for (cond, block) in branches {
                    cond.each(visit);
                    if let Some(value) = &block.value {
                        value.each(visit);
                    }
                }
                if let Some(value) = otherwise.as_ref().and_then(|block| block.value.as_ref()) {
                    value.each(visit);
                }
            }
            ExprKind::Error
            | ExprKind::AtFloat
            | ExprKind::Const(_)
            | ExprKind::Local(..)
            | ExprKind::Global(..)
            | ExprKind::Size(_)
            | ExprKind::Data(_)
            | ExprKind::None
            | ExprKind::Stored => {}
        }
    }

    /// The same, to change them: what `visit` says no to is not looked
    /// into.
    pub fn each_mut(&mut self, visit: &mut dyn FnMut(&mut Expr) -> bool) {
        if !visit(self) {
            return;
        }
        match &mut self.kind {
            ExprKind::Neg(a)
            | ExprKind::Complement(a)
            | ExprKind::Not(a)
            | ExprKind::Convert(_, a)
            | ExprKind::Repeat(a, ..)
            | ExprKind::Tag(a) => a.each_mut(visit),
            ExprKind::Part { of, .. }
            | ExprKind::Payload { of, .. }
            | ExprKind::Known { of, .. }
            | ExprKind::Promised { value: of, .. } => of.each_mut(visit),
            ExprKind::Held { value, then, .. } => {
                value.each_mut(visit);
                then.each_mut(visit);
            }
            ExprKind::At { address, .. } => address.each_mut(visit),
            ExprKind::Offset { base, .. } | ExprKind::View { of: base, .. } => base.each_mut(visit),
            ExprKind::Move { base, index, .. } => {
                base.each_mut(visit);
                index.each_mut(visit);
            }
            ExprKind::Element { of, index, .. } => {
                of.each_mut(visit);
                index.each_mut(visit);
            }
            ExprKind::Coalesce { of, fallback, .. } => {
                of.each_mut(visit);
                fallback.each_mut(visit);
            }
            ExprKind::IsNone { of, .. } | ExprKind::Bind { value: of, .. } => of.each_mut(visit),
            ExprKind::Range { of, start, end, .. } => {
                of.each_mut(visit);
                for bound in start.iter_mut().chain(end.iter_mut()) {
                    bound.each_mut(visit);
                }
            }
            ExprKind::Cell { stores, .. } => stores.iter_mut().for_each(|(_, value)| value.each_mut(visit)),
            ExprKind::Tuple { parts, .. } | ExprKind::Variant { parts, .. } => parts.iter_mut().for_each(|part| part.each_mut(visit)),
            ExprKind::Binary(_, a, b)
            | ExprKind::ShrExact(a, b)
            | ExprKind::Compare(_, a, b)
            | ExprKind::And(a, b)
            | ExprKind::Or(a, b)
            | ExprKind::After(a, b) => {
                a.each_mut(visit);
                b.each_mut(visit);
            }
            ExprKind::Call(_, args) | ExprKind::Builtin(_, args) => args.iter_mut().for_each(|arg| arg.each_mut(visit)),
            ExprKind::If { branches, otherwise, .. } => {
                for (cond, block) in branches {
                    cond.each_mut(visit);
                    if let Some(value) = &mut block.value {
                        value.each_mut(visit);
                    }
                }
                if let Some(value) = otherwise.as_mut().and_then(|block| block.value.as_mut()) {
                    value.each_mut(visit);
                }
            }
            ExprKind::Error
            | ExprKind::AtFloat
            | ExprKind::Const(_)
            | ExprKind::Local(..)
            | ExprKind::Global(..)
            | ExprKind::Size(_)
            | ExprKind::Data(_)
            | ExprKind::None
            | ExprKind::Stored => {}
        }
    }

    /// In the value of a store that computes with what its place holds
    /// (`p.x += 1`): the read of the place is what the place holds at the
    /// address the store computed (`ExprKind::Stored`). The checker
    /// computes with the read itself, so that it asks of it what it asks
    /// where `p.x = p.x + 1` reads it, and says here which read it was.
    pub fn reads_stored(&mut self, place: Span) {
        self.each_mut(&mut |e| {
            let read = matches!(e.kind, ExprKind::At { .. }) && e.span == place;
            if read {
                e.kind = ExprKind::Stored;
            }
            !read
        });
    }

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

    /// What is made of values one of which is refused, or is one of which
    /// nothing is known, as the numbers of a generic decide what it is: then
    /// nothing is known of this either. (`error` is for what is wrong here,
    /// and never for what is made of something that is.)
    pub fn unknown(parts: &[Expr], span: Span) -> Expr {
        Expr::unknown_if(parts.iter().any(Expr::unsure), span)
    }

    /// `unknown`, where the parts are no more: whether one was unsure.
    pub fn unknown_if(unsure: bool, span: Span) -> Expr {
        let ty = if unsure { TyId::UNSURE } else { TyId::ERROR };
        Expr { kind: ExprKind::Error, ty: Ty::Is(ty), span }
    }

    pub fn is_error(&self) -> bool {
        matches!(self.ty, Ty::Is(ty) if ty.is_error())
    }

    /// Whether the numbers of a generic decide what type it has.
    pub fn unsure(&self) -> bool {
        self.ty == Ty::Is(TyId::UNSURE)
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
            ExprKind::Size(n) => Some((n.clone().into(), true)),
            ExprKind::Known { number, idle, .. } => Some((number.clone(), *idle)),
            // (the length of what is computed first)
            ExprKind::After(first, second) => second.known().map(|(number, idle)| (number, idle && first.settled())),
            ExprKind::Part { of, index: 1 } => of.known_length(),
            ExprKind::Error
            | ExprKind::AtFloat
            | ExprKind::Local(..)
            | ExprKind::Global(..)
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
            | ExprKind::Held { .. }
            | ExprKind::At { .. }
            | ExprKind::Move { .. }
            | ExprKind::Element { .. }
            | ExprKind::Coalesce { .. }
            | ExprKind::Range { .. }
            | ExprKind::View { .. }
            | ExprKind::Offset { .. }
            | ExprKind::Data(_)
            | ExprKind::Cell { .. }
            | ExprKind::None
            | ExprKind::IsNone { .. }
            | ExprKind::Bind { .. }
            | ExprKind::Stored => None,
            // (a constant of which a cast says something is the constant)
            ExprKind::Promised { value, .. } => value.known(),
        }
    }

    /// The length of a slice, as `known` gives a number.
    fn known_length(&self) -> Option<(Const, bool)> {
        match &self.kind {
            // A range of constant bounds: its end minus its start
            ExprKind::Range { of, start, end, len, .. } => {
                let bound = |bound: &Option<Box<Expr>>, unwritten: Option<Count>| match bound {
                    Some(bound) => bound.number()?.count(),
                    None => unwritten,
                };
                let start = bound(start, Some(Count::from(0u32)))?;
                // (whether something runs for what it is a range of is asked
                // once: its length, where that is asked, says it)
                let (end, idle) = match (end, len) {
                    (None, None) => {
                        let (whole, idle) = of.known_length()?;
                        (whole.count()?, Some(idle))
                    }
                    _ => (bound(end, len.clone())?, None),
                };
                let length = match (start.at_most(&end).may(), start.known(), end.known()) {
                    (true, ..) => end.less(start).into(),
                    // (only one of a many-pointer has no test: its length is
                    // what is written, wrapped)
                    (false, Some(start), Some(end)) => Const::Int((end as u32).wrapping_sub(start as u32).into()),
                    _ => return None,
                };
                Some((length, idle.unwrap_or_else(|| of.settled())))
            }
            // Data that is a slice: the address of the data with its
            // number of elements
            ExprKind::Tuple { .. } => self.two().filter(|[address, _]| matches!(address.kind, ExprKind::Data(_)))?[1].known(),
            ExprKind::View { of, from, to } => {
                let (len, idle) = of.known_length()?;
                Some((viewed_length(&len.count()?, from, to)?.into(), idle))
            }
            _ => None,
        }
    }

    /// The part that is taken of a tuple written out, where nothing has to
    /// run for the others: `(table, 5).1`.
    pub(super) fn part_alone(&self) -> Option<&Expr> {
        let ExprKind::Part { of, index } = &self.kind else { return None };
        let mut of = &**of;
        while let ExprKind::Convert(Conversion::Widen, inner) = &of.kind {
            of = inner;
        }
        let ExprKind::Tuple { parts, order, .. } = &of.kind else { return None };
        let at = part_of(order, *index as usize);
        parts.iter().enumerate().all(|(i, part)| i == at || part.settled()).then(|| &parts[at])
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

/// What comes to the end of an `if`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Arrives {
    /// What a branch gives, also one that gives no value
    Value,
    /// Nothing: a branch traps, with no value, and the others do that or
    /// leave. As a value it is a `()`; as what another branch ends with it
    /// is that branch's trap
    Trap,
    /// Nothing: each branch is left by a `return`, a `break`, a `continue`
    /// or `unreachable`. It takes the type of where it stands
    Nothing,
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    /// Refused: an error was reported for it.
    Error,
    /// An operator refused for an integer at a float: the float is the type
    /// the operand next to it meets, and no place takes it
    AtFloat,
    Const(Const),
    /// A variable, as it was when it was read (`flow::When`). Claimed where
    /// the node's type is a plain pointer or slice and the variable's an
    /// optional one: that the address in it is not 0, as a `!= none` before
    /// told (what an `if let` binds is a variable of the plain type).
    Local(LocalId, When),
    Global(GlobalId, When),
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
        /// What comes to its end
        arrives: Arrives,
    },
    /// A tuple, a struct or an array made of its parts: `(a, b)`,
    /// `(x: 1, y: 2)`, `Point(1, 2)`, `[a, b]`. The parts are in the order
    /// written, which is the order they are computed in.
    Tuple {
        parts: Vec<Expr>,
        /// The part of each field (`part_of`), where names give the fields in
        /// another order than the type has them, and wherever a constructor
        /// is given names. Otherwise the parts lie in the order of the type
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
    Repeat(Box<Expr>, Count, bool),
    /// A part of a compound value: field or element `index` of it (`p.x`,
    /// `t.0`, `a[2]`)
    Part {
        of: Box<Expr>,
        index: u32,
    },
    /// A value of an enum, made of its variant's tag and payload: `Red`,
    /// `Rgb(1, 2, 3)`. The parts are in the order written, as a tuple's
    /// are, and `order` says which part is which field where names give
    /// them in another order. Claims nothing of its own: its parts are
    /// given to the types of the fields.
    Variant {
        index: u32,
        parts: Vec<Expr>,
        order: Option<Vec<u32>>,
    },
    /// The tag of an enum that is a place (a variable, a global, a part of
    /// one). Its type is `u32`, or `bool` for an enum of two variants,
    /// whose tag is tested as one. Claimed: that it is below how many
    /// variants there are, which a store of anything else into the enum's
    /// memory, or a pointer to bytes that hold none, makes wrong. (It is
    /// tested where the enum is read out of memory.)
    Tag(Box<Expr>),
    /// Field `field` of variant `variant`, read out of the slots of an enum
    /// that is a place: what a pattern binds a name to. Claimed: that the
    /// tag is that variant's where it is read. The branch it is read in has
    /// tested so, or is the last one of a chain that names both variants of
    /// an enum of two, which is taken with no test (`Stmt::Known`).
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
    Size(Count),
    /// An operation on numbers that are known, one of them no plain
    /// constant (`sizeof(T) - 1`, `v.len * 2`, `sizeof(T) to f64`), or an
    /// integer made of a float that is computed from constants: the number
    /// it comes to, which the next operation is computed from and has to
    /// fit its type, and the operation as it is written, which is what
    /// runs.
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
    /// The value in memory at `address` plus `offset` bytes, of the node's
    /// type: `p.*`, `p.x`, `p[i]`. It is a place: a part of it is the node
    /// with the part's offset and type, its address is `address` moved by
    /// `offset`, and a store names it (`Stmt::Store`). Read, it is a load
    /// for each register of its type. The type of `address` is a pointer,
    /// and says whether the place is written through it.
    At {
        address: Box<Expr>,
        offset: u32,
        /// How many of those bytes the last step added, where it is a
        /// constant index of an array that lies there: the address of
        /// such an element is the array's, moved (`&p.xs[2]`)
        element: u32,
        /// When it is read, where it is
        when: When,
    },
    /// An address moved: `base` and `index` times `size` bytes more, or
    /// less where it moves `back`. `p + n`, `p - n`, the address of `p[i]`.
    Move {
        base: Box<Expr>,
        index: Box<Expr>,
        size: u32,
        back: bool,
        /// An index picks the element: the first one is where the base
        /// is. A move that is written is one also where it is by 0.
        picked: bool,
        /// Of an index that is proven to be in range: what it is below.
        /// Nothing is written for it: a build that tests its proofs
        /// (`claims`) reads it.
        within: Option<Within>,
    },
    /// The element of `of` at an index that nothing proves, or its address:
    /// one that is there only where the index is below the length. `of` is
    /// a slice, or the address of an array of `len` elements, and an
    /// element is `size` bytes. An address, or an element that is an
    /// optional itself, is of an optional type and is none where the index
    /// is out of range. Any other element stands only where what it is in
    /// tests the index: a `Coalesce` or a `Bind`. Claims nothing: the index
    /// is tested where it runs, with the length as it is there, and the
    /// element is read after. That what is read is of its type is claimed
    /// of the `Coalesce`, or of the variable of the `Bind`.
    Element {
        of: Box<Expr>,
        index: Box<Expr>,
        len: Option<Count>,
        size: u32,
        /// Whether the element is read, or its address taken
        loads: bool,
    },
    /// `xs[a..b]`: the slice of the elements of `of` from `start` (0 where
    /// none is written) up to `end` (the length where none is). `of` is a
    /// slice, the address of an array of `len` elements, or a many-pointer;
    /// an element is `size` bytes.
    Range {
        of: Box<Expr>,
        start: Option<Box<Expr>>,
        end: Option<Box<Expr>>,
        len: Option<Count>,
        size: u32,
        /// Whether its bounds are tested where it runs: it is an optional
        /// then, and none where they do not fit, and it claims nothing.
        /// Else they are claimed to
        tested: bool,
    },
    /// The none of the node's type, an optional: the address 0. Claims
    /// nothing: no value of a plain type is one
    None,
    /// `x == none`, or `x != none` where `there`: a `bool`. `of` is an
    /// optional, or a plain pointer or slice, which is never none: the
    /// answer is written with no test. (An optional that is known to be
    /// there is a plain one: that its address is not 0 is claimed where the
    /// variable is read.)
    IsNone {
        of: Box<Expr>,
        there: bool,
    },
    /// `x ?? y`: `of` where it is there, and else `fallback`, which is
    /// computed only then. `of` is an optional, or an element whose index
    /// is tested here. Of a `place`, `of` is the address of an element and
    /// `fallback` another one, and the value is the one or the other: what
    /// lies there is read once. Claims nothing: `of` is tested here.
    Coalesce {
        of: Box<Expr>,
        fallback: Box<Expr>,
        place: bool,
    },
    /// `if let to = value`, as the condition of its branch: whether the
    /// value is there. The branch begins with the variable set to it (none
    /// for `_`). A plain pointer or slice, and an element whose index is
    /// proven, is always there, and the branch is always taken: the index
    /// is claimed as that of any element, and an optional that is known to
    /// be there where it is read. The value of an optional is tested here,
    /// and claims nothing.
    Bind {
        value: Box<Expr>,
        to: Option<LocalId>,
    },
    /// `s.u32`: the memory that a slice reaches, seen as elements of `to`
    /// bytes where the slice's are of `from`. It is the slice's address,
    /// and as many elements as fit in its bytes.
    View {
        of: Box<Expr>,
        from: Count,
        to: Count,
    },
    /// The address `offset` bytes on from `base`: `&p.x`
    Offset {
        base: Box<Expr>,
        offset: u32,
    },
    /// The address of data: a `data`'s name, a string, a literal `&` lays out
    Data(DataId),
    /// The address of a literal laid out in memory, after the parts of it
    /// known only when the program runs are stored there, in the order
    /// written: each with where it starts in the cell. One with no place
    /// is a literal laid out in a cell of its own, whose address the bytes
    /// have already: it is computed for what it stores itself.
    Cell {
        data: DataId,
        stores: Vec<(Option<u32>, Expr)>,
    },
    /// In the value of a `Stmt::Store` that reads its place (`p.x += 1`):
    /// what the place holds, read at the address the store computed.
    Stored,
    /// `x as *u8`: the value, of which something is said that no code of
    /// the program checks (`Claim`). The program is taken at its word, and
    /// a test build alone checks it, and fails at `at`, where the cast's
    /// `as` or `to` is written (reference 12.5). In a build that tests its
    /// proofs, what the compiler took to be so is said in the same way.
    Promised {
        value: Box<Expr>,
        claim: Claim,
        at: u32,
    },
}

/// What a proven index is below (`ExprKind::Move`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Within {
    /// The length of an array, or of data that is a slice
    Length(u32),
    /// The length of the slice whose address the base of the move is
    Slice,
}

/// What is said of a value that runs (`ExprKind::Promised`). A cast says
/// one of the first two. The others are what the compiler proved, and only
/// a build that tests its proofs has them (`claims`).
#[derive(Clone, Debug, PartialEq)]
pub enum Claim {
    /// A number made a plain pointer is not 0
    NotZero,
    /// A number cast to a ranged type is below its bound
    Below(u64),
    /// Each register of the value holds what the type has there
    Holds(TyId, Blame),
    /// The value is the number the compiler has for it: this one, as the
    /// low 64 bits of it
    Is(u64),
    /// The value is a `Move` whose index is below what `within` says. Its
    /// base is the whole slice where that is the length of one.
    Index,
    /// The value is a `Range` whose start is at most its end, and its end
    /// at most the length
    Range,
    /// The value is an optional that is not none: its address is not 0
    There,
    /// The value is the tag of an enum, and says one of its variants: this
    /// one, or any
    Tag(Option<u32>, Blame),
    /// The value is a `View` of as many elements of `to` bytes as are whole
    /// in the bytes there: as many as the slice has, of `from` bytes each
    Viewed { from: u64, to: u64 },
    /// The value is a `cstr` or a `cstr_len`, which counts up to the first
    /// element that is zero
    Ended,
    /// The data that the value is or holds the address of is laid out as it
    /// is read, and holds what is stored into it. That is seen when the
    /// program is compiled, so where this is claimed it is false.
    Laid(Mislaid),
}

/// Data that is not laid out as it is used: `laid` in so many bytes, and
/// used as a `ty`, which is a pointer to it, or what is `stored` there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mislaid {
    pub ty: TyId,
    pub laid: TyId,
    pub bytes: u64,
    pub stored: bool,
}

/// Whose word a claim is that turns out to be false.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Blame {
    /// The compiler's: it proved what is not so
    Proof,
    /// The program's, or the host's: what lies in memory is not of the
    /// type it is read as. Every value the program stores is tested where
    /// it is stored, so a pointer cast or the host put it there.
    Memory,
    /// The host's: an argument of an exported function
    Host,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Conversion {
    /// Nothing is lost: implicit, or written `as` or `to`
    Widen,
    /// To a number, losing what the target does not hold: `to`, or `as`
    /// within 32 bits
    Convert,
    /// A float `to` an integer: truncated. It traps where the register of
    /// the integer holds no such number, so it is no value that nothing
    /// runs for
    Whole,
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
    /// How many elements an array that a zero ends has, scanned for
    CstrLen,
    /// The slice of them
    Cstr,
    /// (No call of it is in the typed tree: a view is `ExprKind::View`, or
    /// the address it is made of with another type)
    View,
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
            "cstr_len" => Builtin::CstrLen,
            "cstr" => Builtin::Cstr,
            "view" => Builtin::View,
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
            Builtin::CstrLen => "cstr_len",
            Builtin::Cstr => "cstr",
            Builtin::View => "view",
        }
    }

    pub fn arity(self) -> usize {
        match self {
            Builtin::Copysign | Builtin::Min | Builtin::Max | Builtin::MulHi | Builtin::View => 2,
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
    /// Of these it is some, and which each instance has otherwise (`Part`)
    pub picked: bool,
}

impl Target {
    pub fn part(&self) -> Part {
        Part { first: self.first, count: self.count, picked: self.picked }
    }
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

/// Of each function of a program, whether all that it calls is among them.
/// An inline function that nothing takes in is not in the module, and may
/// call an instance that is left out of it.
pub fn calls_among(funcs: &[Func]) -> Vec<bool> {
    let there: HashSet<FuncId> = funcs.iter().map(|func| func.id).collect();
    let whole = |func: &Func| {
        let mut whole = true;
        each_expr(&func.body, &mut |e| {
            if let ExprKind::Call(callee, _) = &e.kind {
                whole &= there.contains(callee);
            }
        });
        whole
    };
    funcs.iter().map(whole).collect()
}

/// Every expression of statements, those of the statements in them and of
/// the blocks of an `if` that is a value too.
pub fn each_expr<'e>(stmts: &'e [Stmt], visit: &mut dyn FnMut(&'e Expr)) {
    fn of<'e>(e: &'e Expr, visit: &mut dyn FnMut(&'e Expr)) {
        let mut blocks: Vec<&'e Block> = Vec::new();
        e.each(&mut |inner| {
            visit(inner);
            if let ExprKind::If { branches, otherwise, .. } = &inner.kind {
                blocks.extend(branches.iter().map(|(_, block)| block).chain(otherwise.iter()));
            }
        });
        for block in blocks {
            each_expr(&block.stmts, visit);
        }
    }
    for stmt in stmts {
        match stmt {
            Stmt::Set(_, value)
            | Stmt::Let(_, value)
            | Stmt::Unpack(_, value)
            | Stmt::Expr(value)
            | Stmt::Defer(value)
            | Stmt::Assert { cond: value, .. } => of(value, visit),
            Stmt::Store(place, value) => {
                of(place, visit);
                of(value, visit);
            }
            Stmt::Bulk(bulk) => {
                of(&bulk.to, visit);
                of(&bulk.value, visit);
            }
            Stmt::If { branches, otherwise } => {
                for (cond, body) in branches {
                    of(cond, visit);
                    each_expr(body, visit);
                }
                each_expr(otherwise, visit);
            }
            Stmt::While { cond, body } => {
                of(cond, visit);
                each_expr(body, visit);
            }
            Stmt::Loop { body, .. } | Stmt::Do { body, .. } => each_expr(body, visit),
            Stmt::For { count: head, body, .. } | Stmt::Each { of: head, body, .. } => {
                of(head, visit);
                each_expr(body, visit);
            }
            Stmt::Return { value, when } => {
                for e in value.iter().chain(when.iter()) {
                    of(e, visit);
                }
            }
            Stmt::Break { when, .. } | Stmt::Continue { when, .. } => {
                for e in when.iter() {
                    of(e, visit);
                }
            }
            Stmt::Known(cond) => of(cond, visit),
            Stmt::Unreachable | Stmt::NoVariant | Stmt::At(_) => {}
        }
    }
}

/// An assignment to a range (reference 4.8, Filling and Copying). The
/// range is evaluated, its address and then its bounds, and then the value;
/// what is not known to hold is tested after both, and traps before
/// anything is written.
#[derive(Clone, Debug)]
pub struct Bulk {
    /// The range that is written, an `ExprKind::Range`, whether or not it
    /// is proven to fit
    pub to: Expr,
    /// The value of each element, of their type; or where `copies`, what
    /// holds the elements: a slice, the address of an array, or an array
    pub value: Expr,
    pub copies: bool,
    pub tests: Tests,
}

/// What has to hold for an assignment to a range, and whether it is tested
/// where it runs.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tests {
    /// That the range written fits what it is taken of
    pub to: Test,
    /// That the range copied from does
    pub from: Test,
    /// That as many elements are copied as the range has
    pub lengths: Test,
    /// That the bytes of the elements are a number of 32 bits
    pub bytes: Test,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Test {
    /// The checker knows that it holds: nothing is written for it
    #[default]
    Known,
    /// It is tested, and the program traps where it does not hold
    Runs,
    /// The checker knows that it holds, and the build tests its proofs
    /// (`claims`)
    Claimed,
}

impl Test {
    pub fn unless(known: bool) -> Test {
        if known {
            Test::Known
        } else {
            Test::Runs
        }
    }
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Set(Target, Expr),
    /// `let x = v`: the first value of a variable, set as an assignment
    /// sets it
    Let(Target, Expr),
    /// A value written to a place in memory, an `ExprKind::At`: its address
    /// is computed once, before the value.
    Store(Expr, Expr),
    /// `xs[a..b] = v`: a value written to each element of a range, or as
    /// many elements copied into it
    Bulk(Box<Bulk>),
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
    /// `for x in xs`, `for i, x in xs`, `for &x in xs`: a pass for each
    /// element of a sequence in memory, first to last. `of` is a slice,
    /// the address of an array, or a terminated array; `var` takes the
    /// element, or its `address`, and is none for `_`. `of` may leave the
    /// loop, or go back to where it starts, as a count may.
    Each {
        var: Option<LocalId>,
        index: Option<LocalId>,
        of: Expr,
        of_breaks: bool,
        of_continues: bool,
        elem: TyId,
        address: bool,
        body: Vec<Stmt>,
        breaks: bool,
        /// Where the statement starts: its locals are named after it
        at: u32,
        /// Where its body starts: they stand there among the function's
        body_at: u32,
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
    /// variant has the tag: a trap, and all there is of that branch. It is
    /// itself the test of what the chain claims. (That of an enum of two
    /// variants has none: its last branch is taken with no test.)
    NoVariant,
    /// What is known to hold where the program comes to this: the test of
    /// a branch that is taken with none, since it is the one left.
    /// Nothing is written for it: a build that tests its proofs (`claims`)
    /// reads it.
    Known(Expr),
    /// Where the statement after it starts in the source. It is here only
    /// where a source map asks for it (`check::check_placed`), is never the
    /// last, and nothing is written for it.
    At(u32),
}

/// The most parts of a value that loads and stores move from one place in
/// memory to another, or store as zeros: from six on it is one
/// `memory.copy` or `memory.fill` (reference 11.4).
pub const MOST_MOVED: u64 = 5;

/// The part of a field, by the number that the field has in its type. Parts
/// lie in the order they are written in, which is not that of the fields where
/// names say so (`ExprKind::Tuple::order`): what goes by a field asks here.
pub fn part_of(order: &Option<Vec<u32>>, field: usize) -> usize {
    order.as_ref().map_or(field, |order| order[field] as usize)
}

/// The byte a literal is made of, where it is constants whose bytes are
/// all the same one (zeros, `[true; 8]`, `0xffff`). The checker asks where
/// it counts a function's registers and lowering where it writes the
/// store, so that a literal the one counts nothing for is one the other
/// never holds.
pub fn literal_byte(types: &Types, value: &Expr) -> Option<u8> {
    use super::types::TyKind;
    let ty = value.ty();
    let slice = matches!(types.held(ty), TyKind::Slice { .. });
    let compound = matches!(types.kind(ty), TyKind::Tuple(_) | TyKind::Array { .. }) || slice;
    match &value.kind {
        ExprKind::Tuple { parts, .. } if !slice => {
            let mut byte = None;
            for part in parts {
                let b = literal_byte(types, part)?;
                if byte.is_some_and(|byte| byte != b) {
                    return None;
                }
                byte = Some(b);
            }
            byte
        }
        ExprKind::Repeat(element, n, _) if n.any().may() => literal_byte(types, element),
        ExprKind::Convert(_, inner) if compound => literal_byte(types, inner),
        ExprKind::Const(c) => {
            let size = types.laid(ty);
            if size == 0 {
                return None;
            }
            match (c, types.kind(ty)) {
                (Const::Bool(b), TyKind::Bool) => Some(*b as u8),
                (Const::Float(f), TyKind::F32 | TyKind::F64) => (f.value == 0.0 && f.value.is_sign_positive()).then_some(0),
                (Const::Int(v), TyKind::Int { .. }) => {
                    let bits = super::consts::low_bits(v);
                    let bits = if size >= 8 { bits } else { bits & ((1u64 << (size * 8)) - 1) };
                    let byte = bits & 0xff;
                    let all = if size >= 8 { u64::MAX / 255 * byte } else { ((1u64 << (size * 8)) - 1) / 255 * byte };
                    (bits == all).then_some(byte as u8)
                }
                _ => None,
            }
        }
        _ => None,
    }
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

/// How many elements of `to` bytes lie in `len` of `from` bytes. None for
/// more than a length holds: a slice of zero-filled memory would have to
/// reach past the end of all memory for it, and there the length wraps
/// (`FuncLower::view_values`).
pub fn viewed_length(len: &Count, from: &Count, to: &Count) -> Option<Count> {
    Some(len.times(from).over(to)).filter(|len| len.at_most(u32::MAX).may())
}

/// The same of a length that a range of a many-pointer states, which may be
/// any number of 32 bits: as the program computes it where it runs
/// (`FuncLower::viewed`), where a product wraps, and is of 64 bits only
/// where neither size is a multiple of the other.
pub fn viewed_wrapping(len: u32, from: u32, to: u32) -> u32 {
    if to == 0 {
        0
    } else if from.is_multiple_of(to) {
        len.wrapping_mul(from / to)
    } else if to.is_multiple_of(from) {
        len / (to / from)
    } else {
        (len as u64 * from as u64 / to as u64) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value that is an error is found wherever it stands, so that none
    /// is given on with nothing said (`check`).
    #[test]
    fn a_value_that_is_an_error_is_found() {
        let source = "\
global g: (u32, u32) = (1, 2)
data d = [1:u32, 2]
func f(c: bool, x: u32) -> u32 {
  let v = if c { x + 1 } else { let y = x  y }
  for i in 3 { h(x) }
  return v
}
func h(x: u32) { }
";
        let checked = || {
            let sources = crate::load::Sources::of("main.ents", source).expect("it reads");
            let checked = crate::sema::check::check(&sources, &crate::sema::check::Options { tests: false, tested: &[] });
            assert!(checked.diagnostics.iter().all(|d| d.severity == crate::diag::Severity::Warning), "{:?}", checked.diagnostics);
            checked.program
        };
        assert_eq!(checked().refused(), None);
        let mut program = checked();
        program.globals[0].value.pop();
        assert_eq!(program.refused(), Some(program.globals[0].at));
        // (each wherever an expression can be: a statement's own, in a
        // branch, in what a branch computes first, in a loop)
        let spoilt: [fn(&mut Func) -> &mut Expr; 4] = [
            |f| match &mut f.body[0] {
                Stmt::Let(_, value) => value,
                other => panic!("{other:?}"),
            },
            |f| match &mut f.body[0] {
                Stmt::Let(_, Expr { kind: ExprKind::If { branches, .. }, .. }) => branches[0].1.value.as_mut().unwrap(),
                other => panic!("{other:?}"),
            },
            |f| match &mut f.body[0] {
                Stmt::Let(_, Expr { kind: ExprKind::If { otherwise: Some(block), .. }, .. }) => match &mut block.stmts[0] {
                    Stmt::Let(_, value) => value,
                    other => panic!("{other:?}"),
                },
                other => panic!("{other:?}"),
            },
            |f| match &mut f.body[1] {
                Stmt::For { body, .. } => match &mut body[0] {
                    Stmt::Expr(value) => value,
                    other => panic!("{other:?}"),
                },
                other => panic!("{other:?}"),
            },
        ];
        for spoil in spoilt {
            let mut program = checked();
            let value = spoil(&mut program.funcs[0]);
            value.kind = ExprKind::Error;
            let at = value.span.start;
            assert_eq!(program.refused(), Some(at));
            let mut program = checked();
            let value = spoil(&mut program.funcs[0]);
            value.ty = Ty::Is(TyId::ERROR);
            let at = value.span.start;
            assert_eq!(program.refused(), Some(at));
        }
        let mut program = checked();
        program.funcs[0].locals[0].ty = TyId::ERROR;
        assert_eq!(program.refused(), Some(program.funcs[0].locals[0].at));
        let mut program = checked();
        program.funcs[0].result = TyId::ERROR;
        assert_eq!(program.refused(), Some(program.funcs[0].span.start));
    }
}
