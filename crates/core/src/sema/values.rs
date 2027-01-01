//! Compound values: tuples, structs and fixed arrays held by value
//! (reference 2.4, 2.7, 2.8, 2.11), and the types that name them.
//!
//! A compound value is its parts, one after another (`types::Types::count`
//! says how many registers). What the checker adds for them:
//!
//! - A literal's type lists the type of each part, literal types among them
//!   (`(1, x)` is an `(int(1), u8)`), and the literal stays open: where it
//!   meets a type it is converted part by part, by position or by name
//!   (`follow`). A value that is no literal has its type for good.
//! - The members of a set agree part by part (`agree`).
//! - A part of a variable is read and assigned where it is (`hir::Part`,
//!   `hir::Target`).

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use num_bigint::BigInt;
use num_traits::{One, Signed, ToPrimitive};

use super::amount::{Ends, Side};
use super::applied::{no_constructor, Lead};
use super::check::{Checker, Symbol, TypeSource, TypeState};
use super::consts::{Const, LitSet};
use super::count::{Answer, Count};
use super::expr::{edit_distance, Taken};
use super::hir::{part_of, Arrives, Block, Conversion, Expr, ExprKind, Init, Place, Stmt, Taker, Target, Ty};
use super::memory::{Fallback, Open};
use super::modules::Declared;
use super::types::{Field, Fields, Itself, TyId, TyKind, Variant, MAX_PARTS};
use super::worked::Worked;
use super::writes::Again;
use crate::span::Span;
use crate::syntax::ast::{self, ExprId, PatternElem, PatternKind, TypeKind};

/// A function takes, and gives back, at most this many registers, and so
/// does a block (reference 2.12).
pub const MAX_REGISTERS: u64 = 1000;

/// So many registers, or at least so many.
#[derive(Clone, Copy, Default)]
pub(super) struct Registers {
    pub n: u64,
    more: bool,
}

impl Registers {
    pub fn add(&mut self, other: Registers) {
        (self.n, self.more) = (self.n.saturating_add(other.n), self.more || other.more);
    }
}

impl std::fmt::Display for Registers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", if self.more { "at least " } else { "" }, self.n)
    }
}

/// What is said of more of them than that.
fn taken_over(n: &str) -> String {
    format!("the parameters are {n} registers, more than the {MAX_REGISTERS} a wasm function takes — pass a large value by pointer")
}
pub(super) fn given_over(n: &str) -> String {
    format!("the results are {n} registers, more than the {MAX_REGISTERS} a wasm function gives back — give a large value back through a pointer")
}

/// Which set the members that agree are: it words what is said of them,
/// and says whether arrays of different lengths may be slices.
#[derive(Clone, Copy, PartialEq)]
pub enum Set {
    Branches,
    Elements,
    /// What is inside the elements, part by part
    InElements,
    /// What is inside the literals of any other set, part by part
    Part,
}

impl Set {
    /// The set that the parts of its members are
    fn within(self) -> Set {
        match self {
            Set::Elements | Set::InElements => Set::InElements,
            Set::Branches | Set::Part => Set::Part,
        }
    }
}

/// An empty array that is given no type.
pub(super) const EMPTY_ARRAY: &str = "cannot infer element type of empty array literal";

/// Whether a part of a tuple written out is the one that `.taken` names.
fn part_is(index: usize, part: &ast::Arg, taken: &str) -> bool {
    part.name.as_ref().is_some_and(|name| name.text == taken) || index.to_string() == taken
}

/// A member of a set, or a part of one: its type, and the expression that
/// makes it where there is one to follow.
pub(super) type Member<'e> = (TyId, Option<&'e Expr>);

/// The element that a constant picks of an array held by value.
enum Picked {
    At(usize),
    /// Which, each instance has otherwise
    Any,
}

/// What a constructor or a literal with names gives a field.
pub struct Given<'a> {
    pub name: Option<String>,
    /// Where the argument starts
    pub at: u32,
    pub value: GivenValue<'a>,
}

pub enum GivenValue<'a> {
    /// An argument as written: `None` is the shorthand `x:`
    Written(Option<ExprId>, Option<&'a ast::Name>),
    /// A part of a literal, inferred already
    Part(Box<Expr>),
}

/// Whether two addresses are of different lengths, as far as is known, or
/// only one of them has one.
fn other_len(a: &Option<Count>, b: &Option<Count>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.is(b).no(),
        (a, b) => a.is_some() != b.is_some(),
    }
}

fn is(ty: TyId) -> Ty {
    Ty::Is(ty)
}

/// The type a value has, where it is no literal that has none yet.
fn own_type(value: &Expr) -> Option<TyId> {
    match value.ty {
        Ty::Is(ty) => Some(ty),
        Ty::Lit(_) => None,
    }
}

/// Names as a list is said: `x`, `x and y`, `x, y and z`.
pub(super) fn spoken(names: &[String]) -> String {
    spoken_with(names, "and")
}

/// The same with another word before the last: `x, y or z`.
pub(super) fn spoken_with(names: &[String], word: &str) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} {word} {last}", first.join(", ")),
    }
}

/// The types of a set that does not agree, each once, in order.
/// The values an `if` may give: those of its branches, the `if`s among
/// them taken apart in turn.
pub(super) fn branch_values<'e>(value: &'e Expr, out: &mut Vec<&'e Expr>) {
    match &value.kind {
        ExprKind::If { branches, otherwise, .. } => {
            for block in branches.iter().map(|(_, block)| block).chain(otherwise) {
                if let Some(value) = &block.value {
                    branch_values(value, out);
                }
            }
        }
        _ => out.push(value),
    }
}

/// The parts of a tuple or an array written out.
fn literal_parts(value: &Expr) -> Option<&Vec<Expr>> {
    match &value.kind {
        ExprKind::Tuple { parts, literal: Some(_), .. } => Some(parts),
        _ => None,
    }
}

pub(super) fn type_names(mut names: Vec<String>) -> String {
    names.sort();
    names.dedup();
    spoken(&names)
}

const NO_SIZE: &str = "sizeof: cannot compute size of dynamically sized type";

/// What a type needs another for that it names, the more the later.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Need {
    /// It is behind an address: that it is a type is enough
    Behind,
    /// A length or a bound asks for its size
    Size,
    /// A value of it is a part of each value
    Whole,
}

impl Need {
    /// What one needs that needs another so, which needs this one `inner`.
    /// (A length is computed wherever it is written.)
    pub fn of(self, inner: Need) -> Need {
        if inner == Need::Size {
            inner
        } else {
            self.min(inner)
        }
    }
}

/// What the type `id` needs `other` for, through those that `named` says
/// each names: a value of it where only values are on a way, else a size.
/// None where it needs it for nothing, or only behind an address.
pub(super) fn need_between(id: usize, other: usize, named: impl Fn(usize) -> Vec<(usize, Need)>) -> Option<Need> {
    let reached = |least: Need| {
        let (mut todo, mut met) = (vec![id], HashSet::from([id]));
        while let Some(id) = todo.pop() {
            if id == other {
                return true;
            }
            todo.extend(named(id).into_iter().filter(|&(id, need)| need >= least && met.insert(id)).map(|(id, _)| id));
        }
        false
    };
    [Need::Whole, Need::Size].into_iter().find(|&least| reached(least))
}

/// What an array is at most.
const LONGEST: &str = "an array has at most 4294967295 elements";

/// A place that a type or a literal is made with a number at: what a message
/// calls it, the numbers it holds, and why one below and one above them is
/// refused.
pub(super) struct Numbered<'s> {
    pub what: &'s str,
    pub holds: Ends,
    pub below: &'s str,
    pub above: &'s str,
}

impl Numbered<'static> {
    /// As many elements as an array has.
    fn elements(what: &'static str) -> Self {
        let holds = Ends { least: Some(BigInt::ZERO), most: Some(u32::MAX.into()) };
        Numbered { what, holds, below: "cannot be negative", above: "is too large: an array has at most 4294967295 elements" }
    }
}

/// As many elements as a number that was counted for an array is.
fn elements(n: Side) -> Count {
    match n {
        Side::Open(n) => Count::Open(n),
        Side::Known(n) => n.to_u32().expect("an array has at most 4294967295 elements").into(),
        Side::Real(..) | Side::None => unreachable!("what is counted is a whole number"),
    }
}

/// Why a number is not one that a type or a literal is made with.
pub(super) enum Miss {
    /// For what is said of it already
    Said,
    /// It is refused: what is wrong in it is said where that is
    Refused,
    NoConstant,
    NoInteger,
    /// It is known, and less than the place holds, or more
    Below(BigInt),
    Above(BigInt),
}

impl<'a> Checker<'a> {
    // ------------------------------------------------------------------ types

    /// A literal's type as a type of the table.
    pub fn id_of(&mut self, ty: &Ty) -> TyId {
        match ty {
            Ty::Is(ty) => *ty,
            Ty::Lit(set) => self.program.types.lit(set.clone()),
        }
    }

    /// The type of an expression that is a part of type `ty`.
    pub fn ty_of(&self, ty: TyId) -> Ty {
        match self.types().written(ty) {
            TyKind::Lit(set) => Ty::Lit(set.clone()),
            _ => Ty::Is(ty),
        }
    }

    pub fn is_compound(&self, ty: TyId) -> bool {
        matches!(self.types().kind(ty), TyKind::Tuple(_) | TyKind::Array { .. })
    }

    /// The type with each literal type in it replaced by its default. (A
    /// type with a literal in it is a literal's, which nests as the
    /// expression does.)
    pub fn default_of(&mut self, ty: TyId) -> TyId {
        self.default_with(ty, false)
    }

    /// `default_of`, where the numbers that a literal after `&` holds keep
    /// the ranges they have by themselves.
    pub(super) fn default_with(&mut self, ty: TyId, ranges: bool) -> TyId {
        if !self.types().literal(ty) {
            return ty;
        }
        if let TyKind::Lit(set) = self.types().written(ty) {
            return if set.is_int() { TyId::I32 } else { TyId::F64 };
        }
        match self.types().written(ty).clone() {
            TyKind::Tuple(fields) => {
                let fields = fields.with(|f| self.default_with(f.ty, ranges));
                self.program.types.tuple(fields)
            }
            TyKind::Array { len, elem } => {
                let elem = self.default_with(elem, ranges);
                self.program.types.array(len, elem)
            }
            // (what an address points to has no range)
            TyKind::Unlaid(of) => match *self.types().kind(of) {
                TyKind::Slice { of, .. } => {
                    let elem = self.default_with(of, ranges);
                    let elem = if ranges { elem } else { self.types().base(elem) };
                    self.program.types.slice(false, elem)
                }
                TyKind::Pointer { to, .. } => {
                    let to = self.default_with(to, ranges);
                    let to = if ranges { to } else { self.types().base(to) };
                    self.program.types.pointer(false, to)
                }
                _ => of,
            },
            _ => ty,
        }
    }

    /// What a value of the type is with nothing in it, as it is written:
    /// `(0, 0.0)`, `[false; 3]`.
    pub fn empty_text(&self, ty: TyId) -> Option<String> {
        Some(match self.types().kind(ty) {
            TyKind::Optional(_) => "none".to_string(),
            TyKind::Tuple(fields) => match (self.empty_parts(fields)?, &fields[..]) {
                // ((0) is a 0 in parentheses: a struct of one field names it)
                (part, [Field { name: Some(name), .. }]) => format!("({name}: {part})"),
                (parts, _) => format!("({parts})"),
            },
            TyKind::Array { len, .. } if len.any().no() => "[]".to_string(),
            TyKind::Array { len, elem } => format!("[{}; {len}]", self.empty_text(*elem)?),
            // (a unit variant where there is one, else the first variant
            // that can be written without an address)
            TyKind::Enum(variants) => match (
                variants.iter().find(|v| v.payload.is_none()),
                variants.iter().find(|v| v.payload.is_some_and(|payload| !self.types().needs_address(payload))),
            ) {
                (Some(unit), _) => unit.name.clone(),
                (None, Some(Variant { name, payload: Some(payload) })) => {
                    format!("{name}({})", self.types().fields(*payload).map_or(Some(String::new()), |fields| self.empty_parts(fields))?)
                }
                _ => return None,
            },
            TyKind::Func { .. } => return None,
            TyKind::Slice { .. } => "&[]".to_string(),
            _ if self.types().is_float(ty) => "0.0".to_string(),
            _ if self.types().is_bool(ty) => "false".to_string(),
            _ => "0".to_string(),
        })
    }

    /// The same of each field, as they stand between parentheses.
    fn empty_parts(&self, fields: &[Field]) -> Option<String> {
        let parts: Option<Vec<String>> = fields.iter().map(|field| self.empty_text(field.ty)).collect();
        Some(parts?.join(", "))
    }

    /// Whether a literal's type has an array of no elements in it, whose
    /// element type nothing says: of its own, or also `behind` the address
    /// of a literal.
    pub fn empty_array_in(&self, ty: TyId, behind: bool) -> bool {
        match *self.types().written(ty) {
            TyKind::Tuple(ref fields) => fields.iter().any(|f| self.empty_array_in(f.ty, behind)),
            TyKind::Array { ref len, elem } => {
                (len.any().no() && matches!(self.types().written(elem), TyKind::Lit(LitSet::Ints(values)) if values.is_empty()))
                    || self.empty_array_in(elem, behind)
            }
            TyKind::Unlaid(of) if behind => match *self.types().kind(of) {
                TyKind::Pointer { to, .. } => self.empty_array_in(to, behind),
                TyKind::Slice { of, .. } => self.empty_array_in(of, behind),
                _ => false,
            },
            _ => false,
        }
    }

    /// The type a `type` or `enum` declaration names. One that names
    /// itself, through others too, is said once, where it is declared.
    pub fn type_decl(&mut self, id: usize) -> TyId {
        // The declarations still to resolve: one is resolved once those it
        // names are, so that none is resolved inside another
        let (mut todo, mut put_first) = (vec![id], HashSet::new());
        while let Some(&top) = todo.last() {
            let (decl, span) = match &self.type_decls[top] {
                TypeState::Done(_) => {
                    todo.pop();
                    continue;
                }
                TypeState::Pending(decl, span) | TypeState::Busy(decl, span) => (*decl, *span),
            };
            if matches!(self.type_decls[top], TypeState::Pending(..)) {
                self.type_decls[top] = TypeState::Busy(decl, span);
                let mut waits = false;
                for (other, need) in self.types_named(decl) {
                    let TypeState::Busy(decl, span) = self.type_decls[other] else {
                        if let TypeState::Pending(..) = self.type_decls[other] {
                            todo.push(other);
                            waits = true;
                        }
                        continue;
                    };
                    match (need, self.need_between(other, top)) {
                        // (behind a pointer it is named, and stands in for itself)
                        (Need::Behind, _) => {}
                        // This one is inside the one it names, which is
                        // being resolved for it: it contains itself
                        (Need::Whole, Some(Need::Whole)) => self.contains_itself(top),
                        // (a length of its own asks for its size, which is
                        // said where the length is: once, in the first that
                        // is written of those that ask each other)
                        (Need::Size, Some(Need::Whole)) => {}
                        (Need::Size, Some(_)) if other > top || !put_first.insert(other) => {}
                        // That one names this one behind a pointer alone,
                        // where this one stands in for itself, or in a
                        // length, which says so: it is first
                        _ => {
                            self.type_decls[other] = TypeState::Pending(decl, span);
                            todo.push(other);
                            waits = true;
                        }
                    }
                }
                if waits {
                    continue;
                }
            }
            todo.pop();
            if matches!(self.type_decls[top], TypeState::Done(_)) {
                continue;
            }
            let said = self.diagnostics.len();
            // (it is written in the module: what names it says nothing of it)
            let ty = self.declared_alone(|checker| match decl {
                TypeSource::Type(decl) => match &checker.ast.ty(decl.ty).kind {
                    TypeKind::Composite(fields) if decl.extern_layout => checker.extern_type(fields, checker.ast.ty(decl.ty).span),
                    _ => checker.type_part(decl.ty),
                },
                TypeSource::Enum(decl) => checker.enum_type(decl),
            });
            // (said while its type was resolved: it names itself)
            if !matches!(self.type_decls[top], TypeState::Done(_)) {
                let ty = self.declared_type(top, decl, ty, span.start);
                self.type_decls[top] = TypeState::Done(ty);
            }
            self.said_by_type(span.start, said);
        }
        match self.type_decls[id] {
            TypeState::Done(ty) => ty,
            _ => TyId::ERROR,
        }
    }

    /// The type of a declaration, by the type it writes.
    fn declared_type(&mut self, id: usize, decl: TypeSource<'a>, of: TyId, at: u32) -> TyId {
        let name = &decl.name().text;
        if of.is_error() || self.too_large(of, name, at) {
            return TyId::ERROR;
        }
        let brand = matches!(decl, TypeSource::Type(decl) if decl.brand);
        let named = if brand { self.program.types.branded(name, of, id as u32) } else { self.program.types.named(name, of) };
        // (one of another module that is written out is that module's)
        let is = if self.imported_types.contains_key(&id) { self.imported_type(id, named) } else { named };
        // What stood in for it while it was resolved is it from here on
        if let Some(rec) = self.recs.get(&id).copied() {
            self.program.types.close(rec, if is == TyId::ERROR { named } else { is });
        }
        is
    }

    /// for.
    fn types_named(&self, decl: TypeSource<'a>) -> Vec<(usize, Need)> {
        let mut named = Vec::new();
        match decl {
            TypeSource::Type(decl) => self.names_in_type(decl.ty, &mut named),
            TypeSource::Enum(decl) => {
                for field in decl.variants.iter().flat_map(|v| &v.fields) {
                    self.names_in_type(field.ty, &mut named);
                }
            }
        }
        let declared = |(name, need): (&ast::Name, Need)| match self.module_symbol(name) {
            Some(Symbol::Type(id)) => Some((id, need)),
            _ => None,
        };
        named.into_iter().filter_map(declared).collect()
    }

    /// What a declared type needs another for, through others too, by what
    /// the declarations that are not resolved yet say. None where it can be
    /// resolved without it.
    fn need_between(&self, id: usize, other: usize) -> Option<Need> {
        need_between(id, other, |id| match &self.type_decls[id] {
            TypeState::Pending(decl, _) | TypeState::Busy(decl, _) => self.types_named(*decl),
            TypeState::Done(_) => Vec::new(),
        })
    }

    fn contains_itself(&mut self, id: usize) {
        if let TypeState::Busy(decl, span) = &self.type_decls[id] {
            let message =
                format!("type '{}' contains itself: a type can only refer to itself through a pointer or a slice", decl.name().text);
            let at = span.start;
            self.type_decls[id] = TypeState::Done(TyId::ERROR);
            let said = self.diagnostics.len();
            self.error(at, message);
            self.said_by_type(at, said);
        }
    }

    /// The names of types that a type expression holds, also in the bodies of
    /// the generic types it applies, and what each is needed for.
    fn names_in_type(&self, ty: ast::TypeId, out: &mut Vec<(&'a ast::Name, Need)>) {
        // (what the parameters of a body are named is no type of the module)
        let (mut met, mut todo, mut applied) = (HashSet::new(), vec![(ty, Need::Whole)], Vec::new());
        while let Some((ty, need)) = todo.pop() {
            self.type_names_written(ty, need, out, &mut applied);
            for (generic, need) in applied.drain(..) {
                if met.insert((generic, need)) {
                    todo.extend(self.types_written_in(generic).map(|(ty, inner)| (ty, need.of(inner))));
                }
            }
        }
    }

    /// The names that a type expression writes, and the generic types that it
    /// applies.
    pub(super) fn type_names_written(
        &self,
        ty: ast::TypeId,
        need: Need,
        out: &mut Vec<(&'a ast::Name, Need)>,
        applied: &mut Vec<(usize, Need)>,
    ) {
        let ast = self.ast;
        // (as deep as the type is written, which the parser bounds)
        let mut todo = vec![(ty, need)];
        while let Some((ty, need)) = todo.pop() {
            match &ast.ty(ty).kind {
                TypeKind::Named(name) => out.push((name, need)),
                TypeKind::Composite(fields) => todo.extend(fields.iter().rev().map(|field| (field.ty, need))),
                TypeKind::Array { len, of, .. } => {
                    let table = match len {
                        ast::ArrayLen::Expr(len) => match &ast.expr(*len).kind {
                            ast::ExprKind::TypeName(name) => Some(name),
                            _ => {
                                self.sizes_in(*len, &mut todo);
                                None
                            }
                        },
                        _ => None,
                    };
                    // (a table is of the brand it names, which is resolved
                    // before it, and one of a plain `u32` is a slice)
                    out.extend(table.map(|name| (name, Need::Behind)));
                    let slice = table.is_some_and(|name| self.names_a_slice(name));
                    todo.push((*of, if slice { Need::Behind } else { need }));
                }
                TypeKind::Prim { bound: Some(ast::Bound::Expr(bound)), .. } => self.sizes_in(*bound, &mut todo),
                TypeKind::Prim { .. } => {}
                // (an optional of what is no address is no type, and says so)
                TypeKind::Optional(of) => match &ast.ty(*of).kind {
                    TypeKind::Named(name) if self.names_an_address(name) == Some(false) => {}
                    _ => todo.push((*of, need)),
                },
                TypeKind::Pointer { to, .. } | TypeKind::ManyPointer { to, .. } => todo.push((*to, Need::Behind)),
                TypeKind::Slice { of, .. } => todo.push((*of, Need::Behind)),
                TypeKind::Func { param, result } => todo.extend([(*result, Need::Behind), (*param, Need::Behind)]),
                TypeKind::Apply { name, args } => {
                    let generic = self.type_func_of(name);
                    applied.extend(generic.map(|generic| (generic, need)));
                    for (i, arg) in args.iter().enumerate().rev() {
                        if let ast::TypeArg::Type(ty) = arg {
                            todo.push((*ty, need.of(generic.map_or(Need::Behind, |generic| self.need_of_param(generic, i)))));
                        }
                    }
                }
            }
        }
    }

    /// Whether a table of a declared brand is a slice: the brand is of
    /// `u32`, which no range bounds.
    pub(super) fn names_a_slice(&self, brand: &ast::Name) -> bool {
        let Some(Symbol::Type(id)) = self.lookup_symbol(brand) else { return false };
        let lead = match &self.type_decls[id] {
            TypeState::Done(ty) => Lead::Known(*ty),
            TypeState::Pending(TypeSource::Type(decl), _) | TypeState::Busy(TypeSource::Type(decl), _) => self.led_by(decl.ty),
            _ => Lead::Nothing,
        };
        match lead {
            Lead::Known(ty) => self.types().bound(ty).is_none(),
            Lead::Written(ty) => matches!(&self.ast.ty(ty).kind, TypeKind::Prim { name, bound: None } if name.text == "u32"),
            Lead::Nothing => false,
        }
    }

    /// The type of a name where a type is written.
    pub fn named_type(&mut self, name: &ast::Name) -> TyId {
        let began = self.said_so_far();
        let ty = self.written_name(name);
        if self.said_so_far() == began {
            self.refused_there(ty);
        }
        ty
    }

    fn written_name(&mut self, name: &ast::Name) -> TyId {
        // (in a generic, a type parameter is what the check is made for)
        if let Some(given) = self.given_type(name) {
            return given;
        }
        match self.module_symbol(name) {
            Some(Symbol::Type(id)) => match self.type_decls[id] {
                TypeState::Done(ty) => ty,
                TypeState::Pending(..) => self.type_decl(id),
                // (in a `sizeof` it is its size that is asked for, which says
                // that it has none yet)
                TypeState::Busy(..) if self.need_of_declared() != Need::Whole => {
                    let rec = self.program.types.rec(&name.text, Itself::Declared(id as u32));
                    self.recs.insert(id, rec);
                    rec
                }
                TypeState::Busy(..) => {
                    // (in a length it is its size that is asked, which
                    // the length says)
                    if self.of_type() {
                        self.sizeless = true;
                    } else {
                        self.contains_itself(id);
                    }
                    TyId::ERROR
                }
            },
            Some(Symbol::Other) => TyId::ERROR,
            Some(Symbol::TypeFunc(id)) => {
                self.type_func_alone(id, name.span.start);
                TyId::ERROR
            }
            Some(Symbol::Variant(of, _)) => {
                let of = self.type_names[of];
                self.error(name.span.start, format!("'{}' is a variant of {of}, not a type: write {of}", name.text));
                TyId::ERROR
            }
            // (one that a body declares, and is refused there)
            _ if self.lookup_nested(name).is_some() => TyId::ERROR,
            _ => {
                let message = self.unknown_type(name);
                self.error(name.span.start, message);
                TyId::ERROR
            }
        }
    }

    /// The message for a type's name that nothing declares.
    pub(super) fn unknown_type(&self, name: &ast::Name) -> String {
        // (a number of a declaration's type is read before a type has a name to offer)
        let similar = self.similar_type(name).filter(|_| !(self.declaring && self.of_type()));
        let hint = similar.map_or(String::new(), |similar| format!(" — did you mean '{similar}'?"));
        format!("unknown type '{}'{hint}", name.text)
    }

    /// The type of the module whose name is nearest to one that none has.
    pub(super) fn similar_type(&self, name: &ast::Name) -> Option<&str> {
        let mut best: Option<&str> = None;
        let mut best_distance = 3;
        for Declared { name: candidate, symbol, .. } in &self.module_at(name.span.start).names {
            if !matches!(symbol, Symbol::Type(_) | Symbol::TypeFunc(_) | Symbol::Other) {
                continue;
            }
            let distance = edit_distance(&name.text, candidate);
            if distance < best_distance {
                best_distance = distance;
                best = Some(candidate);
            }
        }
        best
    }

    /// `(A, B)`, `(x: A, y: B)`: a tuple or a struct type.
    pub fn composite_type(&mut self, fields: &[ast::Field], span: Span) -> TyId {
        let fields: Vec<_> = fields.iter().map(|field| (field.name.as_ref(), self.type_part(field.ty))).collect();
        self.struct_of(&fields, span)
    }

    /// `[Name]T`, a table (reference 2.13): the slice of a brand of `u32`,
    /// or the array of N of a brand of `u32#N`. It is a brand of what it is
    /// that only the brand it names, or an untyped constant, indexes.
    fn table_type(&mut self, name: &ast::Name, mutable: bool, of: ast::TypeId, span: Span) -> TyId {
        // (a type that is being declared is no brand yet: what it is of
        // may not name a table of it)
        let declaring = match self.lookup_symbol(name) {
            Some(Symbol::Type(id)) => matches!(self.type_decls[id], TypeState::Busy(..)),
            // (nor is one that a generic is given)
            Some(Symbol::Given) => {
                self.error(name.span.start, format!("'{}' is a type; a type can only be passed for a comptime parameter", name.text));
                return TyId::ERROR;
            }
            _ => false,
        };
        let index = if declaring { TyId::U32 } else { self.named_type(name) };
        // (the elements of a slice are behind its address)
        let slice = self.types().brand(index).is_some() && self.types().bound(index).is_none();
        let elem = if slice { self.pointee(of) } else { self.type_part(of) };
        if index.is_error() || elem.is_error() {
            return TyId::ERROR;
        }
        let shown = |this: &Self, name: &str| format!("[{name}]{}{}", if mutable { "mut " } else { "" }, this.show(elem));
        let written = shown(self, &name.text);
        let types = self.types();
        let Some(brand) = types.brand(index) else {
            self.error(
                span.start,
                format!("{written} is no type: {0} is no brand: a table is indexed by one, type {0} = brand u32", name.text),
            );
            return TyId::ERROR;
        };
        if types.int(brand) != Some((32, false)) {
            let of = types.brand_of(brand).map_or(String::new(), |of| self.show(of));
            self.error(
                span.start,
                format!("{written} is no type: {} is a brand of {of}: only a brand of u32 or u32#N indexes a table", name.text),
            );
            return TyId::ERROR;
        }
        let bound = types.bound(brand);
        if let (Some(bound), true) = (&bound, mutable) {
            let array = format!("[{}]{}", name.text, self.show(elem));
            self.error(
                span.start,
                format!("{written} is no type: {array} is an array of {bound} elements, and mut is written after *, [] or [*], as in *mut {array}"),
            );
            return TyId::ERROR;
        }
        let of = match bound {
            None => self.program.types.slice(mutable, elem),
            Some(bound) if bound.at_most(u32::MAX).may() => {
                let array = self.program.types.array(bound, elem);
                self.sized(array, span)
            }
            Some(_) => TyId::ERROR,
        };
        if of.is_error() {
            return TyId::ERROR;
        }
        self.program.types.table(of, index)
    }

    /// Reads a number of a type: a length, a bound, what a generic type is
    /// given. A type sees what is declared below it as well as above, also
    /// where a constant writes it: a global's type, a `sizeof`. (A def
    /// there is its number; a global or a function is no constant)
    pub(super) fn number_of_type(&mut self, at: u32, what: &str, read: impl FnOnce(&mut Self) -> Expr) -> Expr {
        let within = self.of_type();
        let around = self.number_at.replace(super::numbers::NumberAt { at, what: what.into(), of_type: true });
        let below = std::mem::replace(&mut self.below_seen, true);
        let value = read(self);
        self.below_seen = below;
        self.number_at = around;
        // A type that a number of its own asks for the size of has none:
        // said once, of the number that was looked at first
        if self.sizeless {
            if !within {
                self.sizeless = false;
                self.error(at, NO_SIZE);
            }
            return Expr::error(value.span);
        }
        value
    }

    /// Whether a number of a type is being read.
    pub(super) fn of_type(&self) -> bool {
        self.number_at.as_ref().is_some_and(|number| number.of_type)
    }

    /// `[N]T`: the length is a constant.
    pub fn array_type(&mut self, len: &ast::ArrayLen, mutable: bool, of: ast::TypeId, span: Span) -> TyId {
        let ast::ArrayLen::Expr(len) = len else {
            return self.terminated_type(of, span);
        };
        let written = *len;
        let at = self.ast.expr(written).span.start;
        // A type between the brackets indexes a table, where it is a brand
        let table = match &self.ast.expr(written).kind {
            ast::ExprKind::TypeName(name)
                if matches!(self.lookup_symbol(name), Some(Symbol::Type(_) | Symbol::TypeFunc(_) | Symbol::Given)) =>
            {
                Some(name)
            }
            _ => None,
        };
        if let Some(name) = table {
            return self.table_type(name, mutable, of, span);
        }
        let elem = self.type_part(of);
        let value = self.number_of_type(at, "array length", |checker| checker.infer(written));
        let of = Numbered::elements("array length");
        let len = match self.numbered(&of, &value, at) {
            Ok(n) => {
                if let Side::Open(n) = &n {
                    n.write(|| self.number_text(written));
                }
                elements(n)
            }
            Err(miss) => {
                let hint = |checker: &mut Self| checker.parameter_hint(written);
                // (a length written in digits is a part of the type, and any
                // other an expression in it)
                let digits = matches!(self.ast.expr(written).kind, ast::ExprKind::Int { negative: false, radix: 10, .. });
                let above = |n| (if digits { span.start } else { at }, format!("array length {n} is too large: {LONGEST}"));
                self.miscounted(&of, miss, &value, at, hint, |n| (at, format!("array length cannot be negative: it is {n}")), above);
                return TyId::ERROR;
            }
        };
        if elem.is_error() {
            return TyId::ERROR;
        }
        let ty = self.program.types.array(len, elem);
        self.sized(ty, span)
    }

    /// `u32#N`: the bound is a constant, a number, a name or an expression
    /// in parentheses, of at least 1 and at most the values the type has.
    pub fn ranged_type(&mut self, prim: TyId, name: &str, bound: &ast::Bound, span: Span) -> TyId {
        let Some((bits, false)) = self.types().int(prim) else {
            self.unsupported(span, "this ranged integer");
            return TyId::ERROR;
        };
        // (a number is said of the type, and what is computed where it is
        // written)
        let (at, named) = match bound {
            ast::Bound::Number(_) => (span.start, None),
            ast::Bound::Name(named) => (named.span.start, Some(named)),
            ast::Bound::Expr(e) => match &self.ast.expr(*e).kind {
                ast::ExprKind::Ident(named) => (named.span.start, Some(named)),
                _ => (self.ast.expr(*e).span.start, None),
            },
        };
        let value = self.number_of_type(at, "range bound", |checker| match bound {
            ast::Bound::Number(e) | ast::Bound::Expr(e) => checker.infer(*e),
            ast::Bound::Name(named) => checker.name(named),
        });
        let all = BigInt::from(1u128 << bits);
        let above = format!("is too large for {name}, which has {all} values");
        let of = Numbered {
            what: "range bound",
            holds: Ends { least: Some(1.into()), most: Some(all.clone()) },
            below: "must be at least 1",
            above: &above,
        };
        let bound = match self.numbered(&of, &value, at) {
            Ok(Side::Open(n)) => {
                n.limit(&all);
                let n = n.fitting(&of.holds);
                if let ast::Bound::Expr(e) = bound {
                    n.write(|| self.number_text(*e));
                }
                return self.program.types.ranged(prim, Count::Open(n));
            }
            Ok(Side::Known(n)) => n,
            Ok(Side::Real(..) | Side::None) => unreachable!("a bound is a whole number"),
            Err(miss) => {
                let hint = |checker: &mut Self| named.map_or(String::new(), |named| checker.parameter_named_hint(named));
                let below = |n| (at, format!("range bound must be at least 1: {name}#{n} has no values"));
                self.miscounted(&of, miss, &value, at, hint, below, |n| (at, format!("range bound {n} {above}")));
                return TyId::ERROR;
            }
        };
        // (with all of its values it is the type)
        match bound.to_u64() {
            Some(bound) if BigInt::from(bound) < all => self.program.types.ranged(prim, bound),
            _ => prim,
        }
    }

    /// `x:`, the value of the name `x`. What it is refused for is said where
    /// it is declared, as of a name that is an expression (`reason_given`).
    fn shorthand(&mut self, name: &ast::Name) -> Expr {
        let value = self.name(name);
        self.heard.1 += value.is_error() as u32;
        value
    }

    /// The number a length, a count or an index is written as: a literal's
    /// one value, or a constant's that nothing runs for. (The branches of an
    /// `if` that all give 1 are a literal of one value, and no constant.)
    pub(super) fn number_of(value: &Expr) -> Option<Const> {
        match &value.ty {
            Ty::Lit(set) => set.single().filter(|_| super::expr::literals_alone(value)),
            Ty::Is(_) => value.number(),
        }
    }

    /// The number that a type or a literal is made with: a length, a bound,
    /// the count of a repeat. It is a constant and a whole number, and one
    /// that the place holds: of a number that a generic is given, for some
    /// number it can be given. Each such place asks here, so that none takes
    /// what no number makes right.
    pub(super) fn numbered(&mut self, of: &Numbered, value: &Expr, at: u32) -> Result<Side, Miss> {
        // (a constant of a brand is no number: reference 2.13)
        if !value.is_error() && self.brand_number(of.what, value, at) {
            return Err(Miss::Said);
        }
        if value.is_error() || value.refused() || self.holds_refused(value.span) {
            return Err(Miss::Refused);
        }
        let number = match Self::number_of(value) {
            None => return Err(Miss::NoConstant),
            Some(Const::Open(_)) if !self.types().is_whole(value.ty()) => return Err(Miss::NoInteger),
            Some(number) => number.side().ok_or(Miss::NoInteger)?,
        };
        let less = |a: &Option<BigInt>, b: &Option<BigInt>| a.as_ref().zip(b.as_ref()).is_some_and(|(a, b)| a < b);
        match number {
            Side::Known(n) if less(&Some(n.clone()), &of.holds.least) => Err(Miss::Below(n)),
            Side::Known(n) if less(&of.holds.most, &Some(n.clone())) => Err(Miss::Above(n)),
            Side::Open(n) => {
                let ends = n.ends();
                let Some(is) = ends.outside(&of.holds) else { return Ok(Side::Open(n)) };
                let why = if less(&ends.most, &of.holds.least) { of.below } else { of.above };
                self.error(at, format!("{} {why}: it is {is} for every number it can be given", of.what));
                Err(Miss::Said)
            }
            number => {
                self.number_alone(value);
                Ok(number)
            }
        }
    }

    /// Says why a number is not what a type is made with, as the place
    /// says it: `hint` for a parameter that it names, and `below` and `above`
    /// for a number that is known, each with where it is said.
    #[allow(clippy::too_many_arguments)]
    fn miscounted(
        &mut self,
        of: &Numbered,
        miss: Miss,
        value: &Expr,
        at: u32,
        hint: impl FnOnce(&mut Self) -> String,
        below: impl FnOnce(BigInt) -> (u32, String),
        above: impl FnOnce(BigInt) -> (u32, String),
    ) {
        let what = of.what;
        let (at, message) = match miss {
            Miss::Said => return,
            // (what is wrong in it is said already, but for a parameter it
            // names)
            Miss::Refused if !std::mem::take(&mut self.unsaid) => return,
            Miss::Refused => (at, format!("{what} must be a compile-time constant{}", hint(self))),
            Miss::NoConstant => {
                let constant = format!("a compile-time constant{}", hint(self));
                (at, self.no_constant(what, value, &constant))
            }
            Miss::NoInteger => (at, format!("{what} must be an integer: it is {}", self.no_integer(value))),
            Miss::Below(n) => below(n),
            Miss::Above(n) => above(n),
        };
        self.error(at, message);
    }

    /// The parameter of the signature being resolved that has a name.
    pub fn signature_param(&self, name: &ast::Name) -> Option<&'a ast::Param> {
        self.signature?.params.iter().find(|p| matches!(&p.kind, ast::ParamKind::Value { name: Some(n), .. } if n.text == name.text))
    }

    /// For a length that is a parameter's name alone: how the parameter is
    /// given where the program is compiled.
    fn parameter_hint(&mut self, len: ExprId) -> String {
        let ast::ExprKind::Ident(name) = &self.ast.expr(len).kind else { return String::new() };
        self.parameter_named_hint(name)
    }

    fn parameter_named_hint(&mut self, name: &ast::Name) -> String {
        let ty = match self.signature_param(name).map(|param| &param.kind) {
            Some(ast::ParamKind::Value { ty, .. }) => self.ast.ty(*ty).span.text(self.source).to_string(),
            _ => match self.lookup_local(name) {
                Some(found) if found.param => self.show(self.locals[found.local.0 as usize].ty),
                _ => return String::new(),
            },
        };
        format!(": '{0}' is a parameter; to give it at compile time, write comptime {0}: {ty}", name.text)
    }

    /// A type in memory is at most 4294967295 bytes.
    pub(super) fn sized(&mut self, ty: TyId, span: Span) -> TyId {
        // (one that holds a type being resolved is looked at once that is)
        if self.types().open(ty) {
            self.sized_checks.push((ty, span));
            return ty;
        }
        let bytes = self.types().size(ty);
        if bytes.at_most(u32::MAX).may() {
            self.types().limit(ty, &u32::MAX.into());
            return ty;
        }
        let shown = self.show(ty);
        let what = if matches!(self.types().kind(ty), TyKind::Array { .. }) { "array" } else { "type" };
        self.error(span.start, format!("{what} {shown} is too large: {bytes} bytes, more than the 4294967295 a 32-bit memory addresses"));
        TyId::ERROR
    }

    /// Whether a declared type has more parts than one may have.
    fn too_large(&mut self, of: TyId, name: &str, at: u32) -> bool {
        let large = self.types().parts(of, false) > MAX_PARTS;
        if large {
            self.error(at, format!("type '{name}' is too large: written out in full it has more than {MAX_PARTS} parts"));
        }
        large
    }

    /// What a constant is that is no integer where one is wanted: a float
    /// by its number.
    fn no_integer(&self, value: &Expr) -> String {
        match Self::number_of(value) {
            Some(Const::Float(f)) => format!("float({})", super::consts::show_f64(f.value)),
            _ => self.show_ty(&value.ty),
        }
    }

    /// The type of a value held by value: a parameter, a result, a variable
    /// or a global. There an array counts each of its elements.
    pub fn held(&mut self, ty: TyId, at: u32) -> TyId {
        self.held_to_parts(ty, true, at)
    }

    /// A type written out in full has at most 65536 parts (reference 2.12),
    /// `held` by value or as it stands.
    pub(super) fn held_to_parts(&mut self, ty: TyId, held: bool, at: u32) -> TyId {
        // (held by value an array counts its elements, the least it may have)
        let parts = if held { self.types().least_parts(ty) } else { self.types().parts(ty, false) };
        if parts <= MAX_PARTS {
            return ty;
        }
        let shown = self.show(ty);
        self.error(at, format!("type '{shown}' is too large: written out in full it has more than {MAX_PARTS} parts"));
        TyId::ERROR
    }

    /// A function's parameters are at most 1000 registers.
    pub fn registers_of_params(&mut self, params: &[TyId], sig: &ast::FuncSig) {
        let values = sig.params.iter().filter_map(|param| match &param.kind {
            ast::ParamKind::Value { name, ty } if !param.comptime => Some(self.begins(name.as_ref(), *ty)),
            _ => None,
        });
        let parts: Vec<(TyId, u32)> = params.iter().copied().zip(values).collect();
        self.registers_within(&parts, taken_over);
    }

    /// Where a parameter or a result is written: at its name, or its type.
    pub(super) fn begins(&self, name: Option<&ast::Name>, ty: ast::TypeId) -> u32 {
        name.map_or(self.ast.ty(ty).span.start, |name| name.span.start)
    }

    /// Whether what a function takes, or what it gives back, is no more
    /// than 1000 registers, by the type of each part and where it is
    /// written: said at the one that goes over.
    pub(super) fn registers_within(&mut self, parts: &[(TyId, u32)], message: impl Fn(&str) -> String) -> bool {
        let mut total = Registers::default();
        let mut over = None;
        for &(ty, at) in parts {
            total.add(self.registers_of(ty));
            if total.n > MAX_REGISTERS {
                over.get_or_insert(at);
            }
        }
        if let Some(at) = over {
            self.error(at, message(&total.to_string()));
        }
        over.is_none()
    }

    /// The registers a value of a type is held in: the fewest that they may
    /// be in the check of a generic's declaration, which refuses what no
    /// instance can have (reference 8.7).
    pub(super) fn registers_of(&self, ty: TyId) -> Registers {
        let (n, more) = if self.look { self.types().fewest(ty) } else { (self.types().count(ty), false) };
        Registers { n, more }
    }

    /// `(A, b: B) -> R`: the type of a function. What it takes and gives is
    /// no part of a value of the type, as what a pointer points to is not.
    pub(super) fn func_type(&mut self, params: ast::TypeId, results: ast::TypeId) -> TyId {
        let ast = self.ast;
        let [params, results] = [params, results].map(|written| {
            let mut parts = Vec::new();
            match &ast.ty(written).kind {
                ast::TypeKind::Composite(fields) => {
                    for field in fields {
                        let name = field.name.as_ref().map(|name| name.text.clone());
                        parts.push((Field { name, ty: self.pointee(field.ty) }, self.begins(field.name.as_ref(), field.ty)));
                    }
                }
                _ => parts.push((Field { name: None, ty: self.pointee(written) }, ast.ty(written).span.start)),
            }
            parts
        });
        if params.iter().chain(&results).any(|(part, _)| part.ty.is_error()) {
            return TyId::ERROR;
        }
        let fields = |parts: &[(Field, u32)]| Fields::packed(parts.iter().map(|(part, _)| part.clone()).collect());
        let ty = self.program.types.func(fields(&params), fields(&results));
        // (one too large to write out is refused where it is used)
        if self.types().parts(ty, true) <= MAX_PARTS {
            let counted = |parts: Vec<(Field, u32)>| parts.into_iter().map(|(part, at)| (part.ty, at)).collect::<Vec<_>>();
            self.registers_within(&counted(params), taken_over);
            self.registers_within(&counted(results), given_over);
        }
        ty
    }

    /// Whether a signature writes several results: `-> (u32, u32)`.
    pub fn several_results(&self, sig: &ast::FuncSig) -> bool {
        match sig.result.map(|ty| &self.ast.ty(ty).kind) {
            Some(TypeKind::Composite(fields)) => fields.len() > 1,
            _ => false,
        }
    }

    // --------------------------------------------------------------- literals

    /// An expression that a written type may give its layout: the order of
    /// a struct's fields, for the literals of a set that agree on it.
    pub fn infer_with(&mut self, id: ExprId, layout: Option<TyId>) -> Expr {
        let Some(layout) = layout else { return self.infer(id) };
        // (a part of a float type is given to a place of that type)
        let float = self.types().is_float(layout).then_some(layout);
        let float_to = std::mem::replace(&mut self.float_to, float);
        let value = self.meets(|checker| checker.infer_laid_out(id, layout));
        self.float_to = float_to;
        value
    }

    fn infer_laid_out(&mut self, id: ExprId, layout: TyId) -> Expr {
        let ast = self.ast;
        let e = ast.expr(id);
        // (a part of a literal that is laid out: an array literal for an
        // address or a slice is laid out with it, and takes its turn
        // there; in a `data`, a part written `mut` is a cell. It may
        // compute parts of its own, as the literal around it does.)
        if self.types().takes_pointer(layout) && !(self.alone_first && self.laying > 0) {
            if let Some(cell) = self.cell_outside(id, Some((layout, ""))) {
                return cell;
            }
            let around = self.laid_in.take();
            let laid = self.literal_to(id, layout, "");
            self.laid_in = around;
            if let Some(value) = laid {
                self.saw(id, &value);
                return value;
            }
        }
        // (a fallback given for the type of the place, the literal that `&`
        // lays out for a part that is an address, and an array written out
        // of which an element is taken, are given the layout too)
        let given = match &e.kind {
            ast::ExprKind::Binary { op: ast::BinOp::Coalesce, .. } => self.types().takes_pointer(layout),
            ast::ExprKind::Unary { op: ast::UnOp::Ref, .. } => {
                matches!(self.types().held(layout), TyKind::Pointer { .. } | TyKind::Slice { .. })
            }
            ast::ExprKind::Index { expr, .. } => self.written_set(*expr),
            // (`mut` in a `data` before a part that is held by value, as the
            // array in `(a: mut [mut 7])` for an `a: [1]*mut u8`, says
            // nothing: the part lies in what is around it)
            ast::ExprKind::Unary { op: ast::UnOp::Mut, operand } => {
                self.in_data && !self.types().takes_pointer(layout) && self.literal_form(*operand)
            }
            // (and so is a part taken of a tuple written out)
            ast::ExprKind::Field { expr, .. } | ast::ExprKind::TupleIndex { expr, .. } => self.tuple_behind(*expr).is_some(),
            _ => false,
        };
        if !given
            && !matches!(
                e.kind,
                ast::ExprKind::Paren(_)
                    | ast::ExprKind::If { .. }
                    | ast::ExprKind::Tuple(_)
                    | ast::ExprKind::Array(_)
                    | ast::ExprKind::Repeat { .. }
            )
        {
            return self.infer(id);
        }
        // (one level, as any expression is: `infer`)
        self.deeper(1);
        let value = match &e.kind {
            ast::ExprKind::Paren(inner) => {
                let mut value = self.infer_with(*inner, Some(layout));
                value.span = e.span;
                self.branches = None;
                value
            }
            ast::ExprKind::If { branches, else_block } => {
                let value = self.if_value(branches, *else_block, e.span, Some(layout));
                self.branches = None;
                value
            }
            ast::ExprKind::Tuple(args) => {
                let value = self.tuple_literal(args, e.span, Some(layout));
                self.branches = None;
                value
            }
            ast::ExprKind::Array(elements) => {
                let value = self.array_literal(elements, e.span, Some(layout));
                self.branches = None;
                value
            }
            ast::ExprKind::Repeat { value, count } => {
                let value = self.repeat(*value, *count, e.span, Some(layout));
                self.branches = None;
                value
            }
            // (a fallback is given for the type of the place)
            ast::ExprKind::Binary { op: ast::BinOp::Coalesce, lhs, rhs } => {
                self.coalesce_to(*lhs, *rhs, e.span, Some(Fallback::For(layout)))
            }
            // (an element of an array written out: the array's elements agree
            // by themselves, or on the type that the one is given)
            ast::ExprKind::Index { expr, index } => {
                let around = (std::mem::replace(&mut self.alone_first, true), self.met_layout);
                let mut of = self.set_of(layout);
                // (or of one that is written as its address, which is laid
                // out for that type, where it is one of addresses)
                let address = |kind: &ast::ExprKind| matches!(kind, ast::ExprKind::Unary { op: ast::UnOp::Ref, .. });
                let behind = self.types().holds_address(layout) && self.written_behind(*expr, &address).is_some();
                if behind {
                    of = self.program.types.pointer(false, of);
                }
                let mut array = self.infer_with(*expr, Some(of));
                if behind {
                    array = self.elements_as(array, layout);
                }
                self.alone_first = around.0;
                self.met_layout = around.1 || (around.0 && self.met_layout);
                self.index(array, *index, e.span)
            }
            // (so do the parts of a tuple written out: the one that is taken
            // is given the type, and the others are given none)
            ast::ExprKind::Field { expr, name: part } | ast::ExprKind::TupleIndex { expr, index: part } => {
                let around = (std::mem::replace(&mut self.alone_first, true), self.met_layout);
                let of = self.whole_of(*expr, &part.text, layout);
                let whole = self.infer_with(*expr, of);
                self.alone_first = around.0;
                self.met_layout = around.1 || (around.0 && self.met_layout);
                match &e.kind {
                    ast::ExprKind::Field { .. } => self.field(whole, part, e.span),
                    _ => self.tuple_index(whole, part, e.span),
                }
            }
            ast::ExprKind::Unary { op: ast::UnOp::Mut, operand } => self.infer_with(*operand, Some(layout)),
            // (a literal after `&` is read by itself, and its sets that are
            // nothing alone have the type: it is laid out where it meets
            // that. In the value of a `data` it is given its type from the
            // declaration down, as a `mut` in it is a cell of that)
            ast::ExprKind::Unary { op: ast::UnOp::Ref, .. } if self.alone_first || !self.in_data || self.laying == 0 => {
                self.pointed = Some(layout);
                let met_layout = self.met_layout;
                self.shallower(1);
                let value = self.infer(id);
                self.deeper(1);
                self.pointed = None;
                self.met_layout = met_layout || (self.alone_first && self.met_layout);
                value
            }
            ast::ExprKind::Unary { op: ast::UnOp::Ref, .. } => match self.reference_to(id, layout, "") {
                Some(value) => value,
                None => {
                    self.shallower(1);
                    let value = self.infer(id);
                    self.deeper(1);
                    value
                }
            },
            _ => unreachable!("a literal, an if, parentheses, or what is given its place's type"),
        };
        self.shallower(1);
        self.saw(id, &value);
        value
    }

    /// `(a, b)`, `(x: 1, y: 2)`, `(x:, y:)`: its parts in the order written.
    #[inline(never)]
    pub fn tuple_literal(&mut self, args: &'a [ast::Arg], span: Span, layout: Option<TyId>) -> Expr {
        self.tuple_written(args, span, layout)
    }

    fn tuple_written(&mut self, args: &'a [ast::Arg], span: Span, layout: Option<TyId>) -> Expr {
        let wanted: Option<Fields> = layout.and_then(|ty| self.types().fields(ty).cloned());
        let given = wanted.as_ref().is_some_and(|fields| fields.iter().all(|field| field.ty != TyId::ERROR));
        let mut parts = Vec::with_capacity(args.len());
        let mut fields = Vec::with_capacity(args.len());
        let mut refused = false;
        let mut twice = None;
        let mut names: HashSet<&str> = HashSet::new();
        let mut met = Vec::with_capacity(args.len());
        let wanted_named = wanted.as_deref().map(first_of_name);
        let positional = args.iter().all(|arg| arg.name.is_none());
        let mut types = Vec::with_capacity(args.len());
        for (i, arg) in args.iter().enumerate() {
            // The field of the layout it is for, by name or by its place
            let layout = wanted.as_ref().and_then(|fields| match &arg.name {
                Some(name) => wanted_named.as_ref().and_then(|named| named.get(name.text.as_str())).map(|&at| &fields[at]),
                None => fields.get(i),
            });
            // (of a tuple that a part is taken of, only that one has any,
            // and only it is for the place that the message names)
            let dropped = layout.is_some_and(|f| f.ty == TyId::ERROR);
            let layout = layout.map(|f| f.ty).filter(|_| !dropped);
            let given_as = dropped.then(|| std::mem::take(&mut self.given_as));
            met.push(layout);
            let value = match (arg.value, &arg.name) {
                (Some(value), _) => {
                    self.part_at = Some(self.ast.expr(self.ungrouped(value)).span.start);
                    let value = self.part_with(value, layout);
                    // (in a `data`, which is given its type from the
                    // declaration down, a string meets its part's there, as
                    // a literal beside it does; and one that is taken of its
                    // tuple meets there what it is taken for, but for the
                    // type it has by itself)
                    if let (ExprKind::Data(id), Some(layout), 0) = (&value.kind, layout, self.placing) {
                        let meets = if given { self.in_data } else { value.ty != is(layout) };
                        if meets {
                            self.string_met(*id);
                        }
                    }
                    value
                }
                // `x:` is the variable of that name
                (None, Some(name)) => {
                    let mut value = self.shorthand(name);
                    if let Ty::Is(ty) = value.ty {
                        self.notes.body.shorthand.insert(arg.span.start, ty);
                    }
                    // (it is written `x:`)
                    value.span = arg.span;
                    value
                }
                (None, None) => Expr::error(arg.span),
            };
            if let Some(given_as) = given_as {
                self.given_as = given_as;
            }
            if let Some(name) = &arg.name {
                if !names.insert(name.text.as_str()) && twice.is_none() {
                    twice = Some((arg.span.start, name.text.as_str()));
                }
            }
            refused |= value.is_error();
            self.part_computed();
            types.push(own_type(&value));
            let ty = self.id_of(&value.ty);
            // (a literal by position has the names of the fields it is for)
            let name = match (&arg.name, &wanted) {
                (Some(name), _) => Some(name.text.clone()),
                (None, Some(wanted)) if positional && wanted.len() == args.len() => wanted[i].name.clone(),
                _ => None,
            };
            fields.push(Field { name, ty });
            parts.push(value);
        }
        self.parts_of(span, types);
        if refused {
            // A part that is refused is one mistake: each other part is
            // still held to the field it is for, and the names that are
            // written to those of the struct
            let whole = Expr::unknown(&parts, span);
            match layout.filter(|_| given && !positional) {
                Some(layout) => self.names_alone(args, parts, layout, span),
                None => self.parts_alone(parts, met),
            }
            return whole;
        }
        let ty = self.program.types.tuple(Fields::packed(fields));
        // (a struct type that takes the literal says so, after what it
        // says of the number of fields and of each of them)
        if let Some((at, name)) = twice.filter(|_| !given) {
            // What gives it a type is what has the field. With none, it
            // is a struct of its own with two fields of the name, which
            // numbers alone still say; the TypeScript compiler takes one
            // of anything else
            let own = self.types().written(ty).clone();
            let numbers = matches!(&own, TyKind::Tuple(fields) if fields.iter().all(|f| matches!(self.types().written(f.ty), TyKind::Lit(LitSet::Ints(_)))));
            let layout = layout.filter(|_| wanted.is_none());
            let shown = match layout {
                Some(layout) => self.show(layout),
                None if numbers => {
                    let default = self.default_of(ty);
                    self.show(default)
                }
                None => {
                    self.unsupported(span, "a struct literal with two fields of one name");
                    return Expr::error(span);
                }
            };
            let prefix = if layout.is_some() { self.given_as.clone() } else { String::new() };
            self.error(at, format!("{prefix}{shown}: field '{name}' is given twice"));
            return Expr::error(span);
        }
        let names = args.iter().map(|arg| arg.name.as_ref().map(|name| (name.text.clone(), arg.span.start))).collect();
        let constants = self.types().untyped(ty);
        Expr { kind: ExprKind::Tuple { parts, order: None, literal: Some(names), constants }, ty: is(ty), span }
    }

    /// The most a constant value is, at least 0: a constant's number, the
    /// largest value of a literal, the most of the branches of an `if`.
    fn most_of(&self, value: &Expr) -> Option<BigInt> {
        let least_zero = |n: BigInt| (!n.is_negative()).then_some(n);
        if let Ty::Lit(LitSet::Ints(values)) = &value.ty {
            return values.iter().all(|n| !n.is_negative()).then(|| values.iter().max().cloned()).flatten();
        }
        match &value.kind {
            ExprKind::If { branches, otherwise, .. } => {
                let blocks = branches.iter().map(|(_, block)| block).chain(otherwise.iter());
                let mut most: Option<BigInt> = None;
                for block in blocks {
                    let of = self.most_of(block.value.as_ref()?)?;
                    most = Some(most.map_or(of.clone(), |so_far| so_far.max(of)));
                }
                most
            }
            _ => match value.known() {
                Some((Const::Int(n), _)) => least_zero(n),
                _ => None,
            },
        }
    }

    /// The type of the members of a set that are not refused: one that is
    /// has said why, and has no say, so the set is refused as what the
    /// others are, which the place may refuse too. (Constants, also behind
    /// an address, are nothing yet: what they are is said where every
    /// member is known.)
    pub(super) fn others_agree(&mut self, mut members: Vec<&mut Expr>, set: Set, layout: Option<TyId>) -> Option<TyId> {
        if members.iter().any(|member| member.unsure()) {
            return Some(TyId::UNSURE);
        }
        members.retain(|member| !member.is_error());
        if members.iter().all(|member| member.ty == is(TyId::NONE)) {
            members.iter().for_each(|member| _ = self.nones_alone(member));
            return None;
        }
        match self.agree(&mut members, set, layout)? {
            Ty::Is(ty) if !self.types().literal(ty) => Some(ty),
            _ => None,
        }
    }

    /// The parts of a literal one of whose parts is refused: each of the
    /// others says what is wrong in it for the type it is to meet.
    fn parts_alone(&mut self, parts: Vec<Expr>, met: Vec<Option<TyId>>) {
        for (part, ty) in parts.into_iter().zip(met) {
            if let (false, Some(ty)) = (part.is_error(), ty) {
                let prefix = self.given_as.clone();
                self.coerce_part(part, ty, &prefix);
            }
        }
    }

    /// The same of a literal with names among its parts, for a struct: also
    /// how many there are, and that each is for a field, is said whatever
    /// the refused part is, as of a constructor.
    fn names_alone(&mut self, args: &'a [ast::Arg], parts: Vec<Expr>, want: TyId, span: Span) {
        let given = args
            .iter()
            .zip(parts)
            .map(|(arg, part)| {
                let name = arg.name.as_ref().map(|name| name.text.clone());
                Given { name, at: arg.span.start, value: GivenValue::Part(Box::new(part)) }
            })
            .collect();
        let prefix = self.given_as.clone();
        self.give_fields(given, span.start, want, None, &prefix, span);
    }

    /// `[a, b, c]`: its elements agree on a type.
    #[inline(never)]
    pub fn array_literal(&mut self, elements: &[ExprId], span: Span, layout: Option<TyId>) -> Expr {
        self.array_written(elements, span, layout)
    }

    /// The elements of an array literal, each read by `each`: in the order
    /// they are written, which is the one they are computed in.
    pub(super) fn each_element<T>(&mut self, elements: &[ExprId], mut each: impl FnMut(&mut Self, ExprId) -> T) -> Vec<T> {
        let mut parts = Vec::with_capacity(elements.len());
        for &element in elements {
            parts.push(each(self, element));
            self.part_computed();
        }
        parts
    }

    /// The element of a repeat, read by `each`: it is computed for each of
    /// them, so it is a loop of its own. Gives the element and how many
    /// there are, as `count` does.
    pub(super) fn repeated<T>(
        &mut self,
        value: ExprId,
        count: impl FnOnce(&mut Self) -> Option<Count>,
        each: impl FnOnce(&mut Self) -> T,
    ) -> (T, Option<Count>) {
        let start = self.starts(Again::Element(value));
        let unrun = self.state.clone();
        let before = self.uses_so_far();
        let found = self.unassigned_so_far();
        let element = each(self);
        self.part_computed();
        self.confirms_start(&start);
        let after = self.uses_so_far();
        let n = count(self);
        // An array of no elements computes none: its element is checked
        // as code that is written, and what it would compare, assign or
        // leave by is not so after it (where a number says how many there
        // are, more is known after one: of what it writes nothing is known
        // in either case but what it wrote)
        if n.as_ref().is_some_and(|n| n.any().no()) {
            self.state = unrun;
        }
        // (and one that has none reads nothing)
        if n.as_ref().is_some_and(|n| n.any() != Answer::Yes) {
            self.unassigned_until(found);
        }
        // (the element is written out for each of them, with the inline
        // bodies it takes in)
        if let Some(n) = &n {
            self.written_times(before..after, n.laid() as u32);
        }
        (element, n)
    }

    fn array_written(&mut self, elements: &[ExprId], span: Span, layout: Option<TyId>) -> Expr {
        let layout = layout.and_then(|ty| match self.types().kind(ty) {
            TyKind::Array { elem, .. } => Some(*elem),
            _ => None,
        });
        // (the members of a set: what one lays out waits for what the set
        // is given to, also where the place decides what they agree on)
        self.agreeing += 1;
        let lie = std::mem::take(&mut self.strings_lie);
        let mut parts = self.each_element(elements, |checker, element| {
            checker.strings_lie = lie && checker.array_written_at(element);
            let part = checker.part_with(element, layout);
            checker.strings_lie = false;
            part
        });
        if let Some(elem) = layout.filter(|_| lie && !parts.iter().any(Expr::is_error)) {
            parts = self.strings_among(parts, elem, span);
        }
        self.parts_of(span, parts.iter().map(own_type).collect());
        let len = parts.len() as u32;
        if parts.iter().any(Expr::is_error) {
            // (one that is refused has no say, as among branches: the
            // array is refused as one of what the others are. Of one that
            // is laid out nothing more is said)
            let place = layout.is_some() || self.laying > 0;
            let elem = if place { None } else { self.others_agree(parts.iter_mut().collect(), Set::Elements, None) };
            let whole = Expr::unknown(&parts, span);
            let met = vec![layout; parts.len()];
            self.parts_alone(parts, met);
            self.agreeing -= 1;
            return match elem {
                Some(elem) => Expr { ty: is(self.array_of(len, elem)), ..whole },
                None => whole,
            };
        }
        let elem = if parts.is_empty() {
            Some(self.program.types.lit(LitSet::Ints(Vec::new())))
        } else {
            let untyped: Vec<bool> = parts.iter().map(|part| matches!(part.ty, Ty::Lit(_))).collect();
            let mut members: Vec<&mut Expr> = parts.iter_mut().collect();
            let elem = self.agree(&mut members, Set::Elements, layout).map(|ty| self.id_of(&ty));
            // (a number with no type is of the element's type, with the
            // range the literal has: what names it later names that, and a
            // variable given the array holds one of them)
            if let Some(elem) = elem.filter(|&elem| self.types().bound(elem).is_some()) {
                for (part, _) in parts.iter().zip(untyped).filter(|(part, untyped)| *untyped && part.constant().is_some()) {
                    self.notes.body.met_first.entry(part.span).or_insert(elem);
                }
            }
            if let Some(elem) = elem {
                self.parts_meet(span, elem);
            }
            elem
        };
        if let Some(layout) = layout {
            self.strings_met(&parts, layout);
        }
        self.agreeing -= 1;
        let Some(mut elem) = elem else {
            // (an array that is refused has its error: a global asks
            // nothing more of what it holds)
            self.casts.retain(|cast| cast.start < span.start || span.end < cast.end);
            return Expr::error(span);
        };
        let constants = self.types().untyped(elem);
        // (one element agrees with nothing, and has its own range)
        if let [one] = &parts[..] {
            if one.known().is_some() {
                elem = self.own_bound(elem, elem, one);
            }
        }
        let ty = self.array_of(len, elem);
        Expr { kind: ExprKind::Tuple { literal: Some(vec![None; parts.len()]), parts, order: None, constants }, ty: is(ty), span }
    }

    /// The type of an array literal: not known where its elements' is not.
    fn array_of(&mut self, len: u32, elem: TyId) -> TyId {
        if elem.is_error() {
            elem
        } else {
            self.program.types.array(len, elem)
        }
    }

    /// `[v; N]`: the value N times, each computed.
    #[inline(never)]
    pub fn repeat(&mut self, value: ExprId, count: ExprId, span: Span, layout: Option<TyId>) -> Expr {
        self.repeat_written(value, count, span, layout)
    }

    fn repeat_written(&mut self, value: ExprId, count: ExprId, span: Span, layout: Option<TyId>) -> Expr {
        let layout = layout.and_then(|ty| match self.types().kind(ty) {
            TyKind::Array { elem, .. } => Some(*elem),
            _ => None,
        });
        let lie = std::mem::take(&mut self.strings_lie);
        let (mut element, n) = self.repeated(
            value,
            |checker| checker.repeat_count(count),
            |checker| {
                checker.agreeing += 1;
                checker.strings_lie = lie && checker.array_written_at(value);
                let element = checker.part_with(value, layout);
                checker.strings_lie = false;
                checker.agreeing -= 1;
                element
            },
        );
        let at = self.ast.expr(count).span.start;
        let Some(n) = n else { return Expr::error(span) };
        if element.is_error() {
            return Expr::unknown(&[element], span);
        }
        let elem = {
            let mut members: Vec<&mut Expr> = vec![&mut element];
            self.agreeing += 1;
            let agreed = self.agree(&mut members, Set::Elements, layout);
            self.agreeing -= 1;
            match agreed {
                Some(ty) => self.id_of(&ty),
                None => return Expr::error(span),
            }
        };
        let constants = self.types().untyped(elem);
        let ty = self.program.types.array(&n, elem);
        if self.sized(ty, Span::new(at, at)).is_error() {
            return Expr::error(span);
        }
        let elem = if element.known().is_some() { self.own_bound(elem, elem, &element) } else { elem };
        let ty = self.program.types.array(&n, elem);
        Expr { kind: ExprKind::Repeat(Box::new(element), n, constants), ty: is(ty), span }
    }

    /// The count of a repeat: a constant that is a length.
    pub fn repeat_count(&mut self, count: ExprId) -> Option<Count> {
        let at = self.ast.expr(count).span.start;
        let said = self.diagnostics.len();
        let counted = self.infer(count);
        let of = Numbered::elements("repeat count");
        let n = match self.numbered(&of, &counted, at) {
            Ok(n) => elements(n),
            // (a count that is refused has its error, where it is written
            // or where the def it names is)
            Err(Miss::Refused | Miss::NoConstant | Miss::NoInteger) => {
                if self.diagnostics.len() == said && !counted.is_error() {
                    self.error(at, self.no_constant("repeat count", &counted, "a compile-time integer"));
                }
                return None;
            }
            Err(miss) => {
                let above = |n| (at, format!("array length {n} is too large: {LONGEST}"));
                let below = |_| (at, "repeat count cannot be negative".to_string());
                self.miscounted(&of, miss, &counted, at, |_| String::new(), below, above);
                return None;
            }
        };
        // (a function's count writes the value out as many times)
        self.notes.body.repeat_times.insert(count, n.clone());
        Some(n)
    }

    /// `sizeof(T)`: the bytes of the type in memory, a `u32` constant.
    #[inline(never)]
    pub fn sizeof(&mut self, ty: ast::TypeId, span: Span) -> Expr {
        let around = std::mem::replace(&mut self.needs, Need::Size);
        let ty = self.resolve_type(ty);
        self.needs = around;
        if ty.is_error() {
            return Expr::error(span);
        }
        // (a type that is being resolved has no size yet: in a length that
        // is said of the length)
        if self.types().open(ty) {
            if self.of_type() {
                self.sizeless = true;
                self.heard.1 += 1;
            } else {
                self.error(span.start, NO_SIZE);
            }
            return Expr::error(span);
        }
        // (none is asked of a size either: a function has none)
        if let Some(why) = self.holds_function(ty) {
            self.error(span.start, format!("cannot take sizeof of {}: {why}", self.show(ty)));
            return Expr::error(span);
        }
        Expr { kind: ExprKind::Size(self.types().size(ty)), ty: is(TyId::U32), span }
    }

    /// The field of a name, of a struct or of a slice: `ptr` and `len`.
    pub fn slice_part(&self, ty: TyId, name: &str) -> Option<usize> {
        match (self.types().kind(ty), name) {
            (TyKind::Slice { .. }, "ptr") => Some(0),
            (TyKind::Slice { .. }, "len") => Some(1),
            (TyKind::Slice { .. }, _) => None,
            _ => self.types().field_named(ty, name),
        }
    }

    /// Field `index` of a compound value.
    pub fn part(&mut self, of: Expr, index: usize, span: Span) -> Expr {
        let ty = match self.types().kind(of.ty()) {
            TyKind::Tuple(fields) => fields[index].ty,
            TyKind::Array { elem, .. } => *elem,
            // (a slice is its address and its length)
            TyKind::Slice { of: elem, mutable } if index == 0 => {
                let (elem, mutable) = (*elem, *mutable);
                self.program.types.many(mutable, elem)
            }
            TyKind::Slice { .. } => TyId::U32,
            _ => TyId::ERROR,
        };
        // (a part of what was refused is refused, and of its type)
        if of.refused() {
            return Expr { kind: ExprKind::Error, ty: is(ty), span };
        }
        if self.dropped_alone(&of, index) {
            return Expr::error(span);
        }
        // A part of a place in memory is the place of the part
        let whole = of.ty();
        let slice = match *self.types().kind(whole) {
            TyKind::Slice { of, .. } if index == 1 => Some(of),
            _ => None,
        };
        if let ExprKind::At { address, offset, when, .. } = of.kind {
            let more = self.types().offset_of(whole, index) as u32;
            let element = if matches!(self.types().kind(whole), TyKind::Array { .. }) { more } else { 0 };
            let part = self.narrowed(Expr { kind: ExprKind::At { address, offset: offset + more, element, when }, ty: is(ty), span });
            if let Some(of) = slice {
                self.length_read(&part, of);
            }
            return part;
        }
        // A part of a tuple literal that is constants alone is that part,
        // as the number it comes to: the others do nothing. (Each of them is
        // a number of its default type all the same, which has to hold it)
        if matches!(self.types().kind(of.ty()), TyKind::Tuple(_)) && self.numbers_alone(&of) {
            let ExprKind::Tuple { parts, order, .. } = &of.kind else { unreachable!("a tuple literal") };
            let at = part_of(order, index);
            let others = || parts.iter().enumerate().filter(|&(i, _)| i != at).map(|(_, part)| part);
            if others().all(|part| !matches!(part.ty, Ty::Is(ty) if self.types().literal(ty))) {
                self.number_alone(&of);
                let mut others: Vec<Expr> = others().cloned().collect();
                let mut picked = parts[at].clone();
                picked.span = span;
                let refused = others.iter_mut().map(|part| !self.settle_default(part)).filter(|refused| *refused).count();
                if refused > 0 {
                    return Expr::error(span);
                }
                // (one with no type yet is computed in the type it takes)
                if let Some(number) = self.constant_value(&picked).filter(|_| matches!(picked.ty, Ty::Is(_))) {
                    picked.kind = ExprKind::Const(number);
                }
                return picked;
            }
        }
        // A part that has its type of a literal that has not: the other
        // parts are computed too, as their defaults
        let of = if self.types().literal(of.ty()) && !self.types().literal(ty) {
            let of = self.defaulted(of, Taken::Nothing);
            if of.is_error() {
                return Expr::unknown(&[of], span);
            }
            // (a part that is written there as a tuple or an array is still
            // that literal, for the type it is given to, and one that is the
            // address of a literal given no type, or a string, may still be
            // laid out as another)
            let mut site = Vec::new();
            self.field_sites(Some(&of), index, None, &mut site);
            if self.is_compound(ty) || site.into_iter().flatten().any(|part| self.open_literals(part).is_some() || self.makes_string(part))
            {
                of
            } else {
                self.closed(of)
            }
        } else {
            of
        };
        let part = Expr { kind: ExprKind::Part { of: Box::new(of), index: index as u32 }, ty: self.ty_of(ty), span };
        if let Some(of) = slice {
            self.length_read(&part, of);
        }
        self.narrowed(part)
    }

    /// The parts of a literal other than the one that is taken meet no type
    /// any more: a none among them has none then, nor has an empty array.
    /// True where that is so, and said.
    fn dropped_alone(&mut self, of: &Expr, taken: usize) -> bool {
        let TyKind::Tuple(fields) = self.types().kind(of.ty()) else { return false };
        let untyped = |ty: TyId| self.holds_none(ty) || self.empty_array_in(ty, true);
        if !fields.iter().enumerate().any(|(i, field)| i != taken && untyped(field.ty)) {
            return false;
        }
        let mut wholes = Vec::new();
        self.makers(of, &mut wholes);
        let mut dropped = Vec::new();
        for whole in wholes {
            if let ExprKind::Tuple { parts, order, literal: Some(_), .. } = &whole.kind {
                let taken = part_of(order, taken);
                dropped.extend(parts.iter().enumerate().filter(|&(i, _)| i != taken).map(|(_, part)| part.clone()));
            }
        }
        let said = self.diagnostics.len();
        for part in &dropped {
            match part.ty {
                Ty::Is(ty) if self.holds_none(ty) => {
                    self.nones_alone(part);
                }
                Ty::Is(ty) if self.empty_array_in(ty, true) => self.error(part.span.start, EMPTY_ARRAY),
                _ => {}
            }
        }
        self.diagnostics.len() > said
    }

    /// Whether a value is a tuple literal of constant numbers, and of
    /// such literals: nothing runs for it.
    fn numbers_alone(&self, value: &Expr) -> bool {
        match &value.kind {
            ExprKind::Tuple { parts, literal: Some(_), .. } if matches!(self.types().kind(value.ty()), TyKind::Tuple(_)) => {
                parts.iter().all(|part| self.constant_value(part).is_some() || self.numbers_alone(part))
            }
            _ => false,
        }
    }

    /// What a member of is read is no optional.
    fn no_optional(&mut self, value: Expr, member: &str, span: Span) -> Expr {
        match value.ty {
            Ty::Is(ty) if self.types().present(ty).is_some() => self.resolved_first(value, span.start, &format!("use .{member} on")),
            _ => value,
        }
    }

    /// `value.name`: a field of a struct, or what an array has.
    #[inline(never)]
    pub fn field(&mut self, value: Expr, name: &ast::Name, span: Span) -> Expr {
        let value = self.decided(value);
        if value.is_error() {
            return Expr::unknown(&[value], span);
        }
        let value = self.no_optional(value, &name.text, span);
        if let Ty::Is(ty) = value.ty {
            // (the field is found in the type's table, and the type is not
            // copied to look at: a struct of many fields is read often)
            if let Some(index) = self.slice_part(ty, &name.text) {
                return self.part(value, index, span);
            }
            // A field of what a pointer points to is read through it
            if let TyKind::Pointer { to, .. } = *self.types().kind(ty) {
                // (an optional slice there is resolved first, as one that a
                // variable holds)
                if let Some(index) = self.slice_part(self.types().there(to), &name.text) {
                    let place = self.place_at(value, to, span);
                    let place = self.no_optional(place, &name.text, span);
                    return self.part(place, index, span);
                }
                if let (TyKind::Array { len, .. }, "len") = (self.types().kind(to), name.text.as_str()) {
                    let len = len.clone();
                    return self.length(value, len, span);
                }
                // The address of an array is the address of its elements
                if let (TyKind::Array { elem, .. }, "ptr") = (self.types().kind(to), name.text.as_str()) {
                    let (elem, mutable) = (*elem, self.types().writable(ty));
                    let mut value = value;
                    value.ty = is(self.program.types.many(mutable, elem));
                    value.span = span;
                    return value;
                }
            }
            match *self.types().kind(ty) {
                // The address of elements whose number nothing says is
                // their address already
                // (and no type says how many there are)
                TyKind::Terminated { .. } if name.text == "len" => {
                    let (shown, text) = (self.show(ty), value.span.text(self.source));
                    self.error(span.start, format!("{shown} has no .len: its length is found by a scan for its zero, cstr_len({text})"));
                    return Expr::error(span);
                }
                TyKind::Many { to, .. } if name.text == "len" => {
                    // (said of the elements it points at, writable or not)
                    let unbounded = self.program.types.many(false, to);
                    let shown = self.show(unbounded);
                    self.error(span.start, format!("cannot get .len on unbounded array {shown} - length is unknown"));
                    return Expr::error(span);
                }
                TyKind::Many { to, .. } | TyKind::Terminated { elem: to } if name.text == "ptr" => {
                    let mut value = value;
                    let mutable = self.types().writable(ty);
                    value.ty = is(self.program.types.many(mutable, to));
                    value.span = span;
                    return value;
                }
                TyKind::Array { ref len, .. } if name.text == "len" => {
                    let len = len.clone();
                    return self.length(value, len, span);
                }
                TyKind::Array { .. } if name.text == "ptr" => {
                    let shown = self.show_ty(&value.ty);
                    let place = match value.kind {
                        ExprKind::At { .. } => {
                            format!(" (where it lies in memory, (&{}).ptr is its address)", value.span.text(self.source))
                        }
                        _ => self.address_hint(&value, None, false).unwrap_or_default(),
                    };
                    self.error(span.start, format!("cannot take .ptr of {shown}: a fixed array held by value has no address{place}"));
                    return Expr::error(span);
                }
                _ => {}
            }
        }
        let shown = self.show_ty(&value.ty);
        // (an enum has no members: a value of it is read by `if let`)
        let hint = match value.ty {
            Ty::Is(ty) if self.types().variants(ty).is_some() => ": take a variant apart with if let",
            _ => "",
        };
        self.error(span.start, format!("no field '{}' on type {shown}{hint}", name.text));
        Expr::error(span)
    }

    /// The length that the type of a value gives, of an array or of a
    /// pointer to one: only the type is asked for. A variable, or a part
    /// of one, is not read for it, and neither is a place in memory, whose
    /// address is computed for what that does; anything else is computed
    /// first (reference 2.4).
    fn length(&mut self, value: Expr, len: Count, span: Span) -> Expr {
        // Of a place it is a constant wherever one is asked for; of a
        // global and of a part, in registers or in memory, it is written
        // out as it stands where none is (the bytes of the TypeScript
        // compiler, which takes it for no constant there: issues 875, 884)
        let (number, measured) = (Const::from(len.clone()), len.clone());
        // (and what a cast in it says of an address is looked at, whether or
        // not the value is kept to be computed)
        self.number_alone(&value);
        let len = Expr { kind: ExprKind::Size(len), ty: is(TyId::U32), span };
        if in_variable(&value) {
            return len;
        }
        // (no constant of the module names a global, its length either: in
        // a global's value, a def or a type of the module it is known and
        // no constant)
        // (the address of data is one, and so is the length of what lies
        // there)
        let module = self.constant || self.declaring;
        let placed = |len: Expr, of_global: bool| Expr {
            kind: ExprKind::Known { number, idle: !(module && of_global), placed: true, of: Box::new(len) },
            ty: is(TyId::U32),
            span,
        };
        if is_place(&value) {
            return placed(len, true);
        }
        let global = from_global(&value);
        let placed = |len: Expr| placed(len, global);
        let value = match value.kind {
            // (a place in memory whose address nothing runs for)
            ExprKind::At { address, .. } if stands(&address) => return placed(len),
            ExprKind::At { address, .. } => *address,
            // (and an address that stands, of the array it points to)
            ExprKind::Offset { .. } | ExprKind::Move { .. } if stands(&value) => return placed(len),
            _ => self.defaulted(value, Taken::Nothing),
        };
        if value.is_error() {
            return Expr::unknown(&[value], span);
        }
        // A fill of a constant number that is only measured is not
        // written, and counts for nothing (`size.rs`): its length is a
        // plain constant, which what is computed with it folds (issue 869)
        if self.measuring && matches!(&value.kind, ExprKind::Repeat(element, ..) if element.number().is_some()) {
            return Expr { kind: ExprKind::Const(measured.into()), ty: is(TyId::U32), span };
        }
        // (a literal of numbers alone does nothing)
        let numbers = match &value.kind {
            ExprKind::Tuple { parts, literal: Some(_), .. } => parts.iter().all(|part| part.number().is_some()),
            ExprKind::Repeat(element, ..) => element.number().is_some(),
            _ => false,
        };
        if numbers {
            return len;
        }
        Expr { kind: ExprKind::After(Box::new(value), Box::new(len)), ty: is(TyId::U32), span }
    }

    /// `value.0`: a part of a tuple or a struct, by its position.
    #[inline(never)]
    pub fn tuple_index(&mut self, value: Expr, index: &ast::Name, span: Span) -> Expr {
        let value = self.decided(value);
        if value.is_error() {
            return Expr::unknown(&[value], span);
        }
        let mut value = self.no_optional(value, &index.text, span);
        // (a part of what a pointer points to is read through it)
        if let Ty::Is(ty) = value.ty {
            if let TyKind::Pointer { to, .. } = *self.types().kind(ty) {
                if self.types().fields(to).is_some() {
                    value = self.place_at(value, to, span);
                }
            }
        }
        let count = match value.ty {
            Ty::Is(ty) => self.types().fields(ty).map(|fields| fields.len()),
            _ => None,
        };
        match (count, index.text.parse::<usize>()) {
            (Some(count), Ok(index)) if index < count => self.part(value, index, span),
            _ => {
                self.error(span.start, "invalid tuple index");
                Expr::error(span)
            }
        }
    }

    /// An element of an array held by value that a number picks which each
    /// instance has otherwise: a variable of its own, and what is asked of it
    /// is so for some number (`any_value`). Of an array written out whose
    /// elements have no type yet it is one of them, as what an `if` gives is
    /// one of its branches: it is the type it meets that they take.
    fn any_element(&mut self, value: &Expr, array: TyId, span: Span) -> Expr {
        let TyKind::Array { elem, .. } = *self.types().kind(array) else { return Expr::error(span) };
        let mut sites = Vec::new();
        self.element_sites(Some(value), &mut sites);
        let elements: Option<Vec<Expr>> = sites.into_iter().map(|site| site.cloned()).collect();
        let Some((last, others)) = elements.as_deref().and_then(|elements| elements.split_last()) else {
            return self.any_value_among(elem, span, Some(value));
        };
        let ty = self.ty_of(elem);
        let block = |element: &Expr| Block { stmts: Vec::new(), value: Some(Box::new(element.clone())) };
        let otherwise = Some(block(last));
        let branches = others.iter().map(|element| (self.any_value(TyId::BOOL, span), block(element))).collect();
        Expr { kind: ExprKind::If { branches, otherwise, arrives: Arrives::Value }, ty, span }
    }

    /// A value of a type which each instance has otherwise.
    pub(super) fn any_value(&mut self, ty: TyId, span: Span) -> Expr {
        self.any_value_among(ty, span, None)
    }

    /// The same. `among`: the array it is an element of, which says what it
    /// may be where that is a variable of few registers: one of what they
    /// hold, and no other value. So what is known of it, its type's range
    /// too, is known of no variable beside the array (`Sums::alike`).
    fn any_value_among(&mut self, ty: TyId, span: Span, among: Option<&Expr>) -> Expr {
        const FEW: u32 = 64;
        let held: Option<Vec<super::sums::Sum>> = among.and_then(|array| {
            let ExprKind::Local(of, _) = array.kind else { return None };
            let registers = self.types().count(array.ty()) as u32;
            if registers > FEW {
                return None;
            }
            (0..registers)
                .map(|index| {
                    let register = self.register(of, index)?;
                    Some(super::sums::Sum::value(self.state.as_ref()?.facts.value(register)))
                })
                .collect()
        });
        let local = self.new_local("_", ty, span.start);
        self.assign(local);
        let count = self.types().count(ty) as u32;
        self.holds_either(local, 0, count);
        if let Some(held) = &held {
            let held: Vec<&super::sums::Sum> = held.iter().collect();
            for index in 0..count {
                let value = self.register(local, index).and_then(|register| Some(self.state.as_ref()?.facts.value(register)));
                if let Some(value) = value {
                    self.sums.is_open_of(value, &held);
                }
            }
        }
        let when = self.now();
        self.narrowed(Expr { kind: ExprKind::Local(local, when), ty: is(ty), span })
    }

    /// What is made of `parts`, which are refused or unsure, where it has a
    /// type all the same: the bool of a test, the type of a cast. Made of
    /// one of which nothing is known it is any value of that type.
    pub(super) fn typed_unknown(&mut self, parts: &[Expr], ty: TyId, span: Span) -> Expr {
        if parts.iter().any(Expr::unsure) {
            return self.any_value(ty, span);
        }
        Expr { kind: ExprKind::Error, ty: is(ty), span }
    }

    /// The constant an index of an array held by value is, or what is
    /// wrong with it, said here: an index that is no element's (`true`),
    /// or what is no index of numbers at all.
    ///
    /// `hint`: how to have the address of what is indexed, where it is a
    /// copy of what lies in memory.
    fn constant_index(&mut self, of: TyId, index: ExprId, hint: Option<String>) -> Result<Picked, bool> {
        let TyKind::Array { len, .. } = self.types().kind(of) else { return Err(false) };
        let len = len.clone();
        let at = self.ast.expr(index).span.start;
        let value = self.infer(index);
        if value.is_error() || self.brand_index(of, &value, at) {
            return Err(false);
        }
        let integer = match &value.ty {
            Ty::Lit(set) => set.is_int(),
            Ty::Is(ty) => self.types().int(*ty).is_some_and(|(bits, _)| bits <= 32),
        };
        if !integer {
            let shown = self.show_ty(&value.ty);
            self.error(at, format!("an index must be an integer of at most 32 bits, not {shown}"));
            return Err(false);
        }
        // (an index of literals is an `i32`, as that of an array in memory
        // is, `index_or_bound_alone`: each of them has to fit one)
        let value = self.defaulted(value, Taken::Bits32);
        if value.is_error() {
            return Err(false);
        }
        self.number_alone(&value);
        let shown = self.show(self.types().bare(of));
        match Self::number_of(&value) {
            Some(n) if n.side().is_some_and(|n| len.has(&n).no()) => {
                self.error(at, format!("index {} out of bounds for {shown}", n.text()));
                Err(true)
            }
            // (an array of so many as each instance has is laid out here with
            // one element, `Count::laid`: another is any)
            Some(Const::Int(n)) => Ok(n.to_usize().filter(|&n| (n as u64) < len.laid()).map_or(Picked::Any, Picked::At)),
            Some(Const::Open(_)) => Ok(Picked::Any),
            _ => {
                let hint = hint.unwrap_or_else(|| " — use a pointer or slice for dynamic access".to_string());
                self.error(at, format!("dynamic index on value type {shown}{hint}"));
                Err(true)
            }
        }
    }

    /// A part of a function is assigned: a function has none, and says so
    /// as where it is read.
    fn part_of_function(&mut self, of: ExprId) -> bool {
        let ast::ExprKind::Ident(name) = &self.ast.expr(of).kind else { return false };
        if !matches!(self.symbol_named(name), Some(Symbol::Func(_))) {
            return false;
        }
        self.infer(of);
        true
    }

    /// What a name stands for in a message that writes an expression out:
    /// the value of a def, which is put in where the def is named.
    pub(super) fn def_written(&self, e: ExprId) -> Option<ExprId> {
        let ast::ExprKind::Ident(name) = &self.ast.expr(e).kind else { return None };
        match self.symbol_named(name) {
            Some(Symbol::Def(id)) => self.def_exprs.get(id).copied(),
            _ => None,
        }
    }

    /// An expression as a message writes it: names, whole numbers, typed
    /// ones, fields, indexes and calls of them. None for anything else.
    /// `defs`: how many defs' values it is inside of, which has an end.
    pub(super) fn expr_text(&self, e: ExprId, defs: u32) -> Option<String> {
        if let Some(value) = self.def_written(e) {
            return if defs < 32 { self.expr_text(value, defs + 1) } else { None };
        }
        let text = |e: ExprId| self.expr_text(e, defs);
        Some(match &self.ast.expr(e).kind {
            ast::ExprKind::Ident(name) | ast::ExprKind::TypeName(name) => name.text.clone(),
            ast::ExprKind::Int { negative, radix: 10, digits } => {
                let digits = digits.trim_start_matches('0');
                format!("{}{}", if *negative { "-" } else { "" }, if digits.is_empty() { "0" } else { digits })
            }
            ast::ExprKind::Codepoint(code) => code.to_string(),
            ast::ExprKind::Annotation { expr, ty } => format!("{}:{}", text(*expr)?, self.ast.ty(*ty).span.text(self.source)),
            ast::ExprKind::Paren(inner) => format!("({})", text(*inner)?),
            ast::ExprKind::Index { expr, index } => format!("{}[{}]", text(*expr)?, text(*index)?),
            ast::ExprKind::Field { expr, name } => format!("{}.{}", text(*expr)?, name.text),
            ast::ExprKind::TupleIndex { expr, index } => format!("{}.{}", text(*expr)?, index.text),
            ast::ExprKind::Call { callee, args } => {
                let mut written = Vec::with_capacity(args.len());
                for arg in args {
                    written.push(match (&arg.name, arg.value) {
                        (Some(name), None) => format!("{}:", name.text),
                        (Some(name), Some(value)) => format!("{}: {}", name.text, text(value)?),
                        (None, Some(value)) => text(value)?,
                        (None, None) => return None,
                    });
                }
                format!("{}({})", text(*callee)?, written.join(", "))
            }
            _ => return None,
        })
    }

    /// The index of what has no elements: what is wrong with it is said
    /// first, and where it is no index at all, nothing else is. Whether
    /// to say what is indexed.
    fn index_alone(&mut self, index: ExprId) -> bool {
        let at = self.ast.expr(index).span.start;
        let value = self.infer(index);
        if value.is_error() || self.brand_index(TyId::ERROR, &value, at) {
            return false;
        }
        let integer = match &value.ty {
            Ty::Lit(set) => set.is_int(),
            Ty::Is(ty) => self.types().int(*ty).is_some_and(|(bits, _)| bits <= 32),
        };
        if !integer {
            let shown = self.show_ty(&value.ty);
            self.error(at, format!("an index must be an integer of at most 32 bits, not {shown}"));
            return false;
        }
        self.defaulted(value, Taken::Bits32);
        true
    }

    /// `value[k]`: an element of an array held by value, by a constant.
    #[inline(never)]
    pub fn index(&mut self, value: Expr, index: ExprId, span: Span) -> Expr {
        let value = self.decided(value);
        if value.is_error() {
            self.index_alone(index);
            return Expr::unknown(&[value], span);
        }
        let value = match value.ty {
            Ty::Is(_) => match self.index_memory(value, index, span) {
                Ok(element) => return element,
                Err(value) => value,
            },
            Ty::Lit(_) => value,
        };
        let ty = match value.ty {
            Ty::Is(ty) if matches!(self.types().kind(ty), TyKind::Array { .. }) => ty,
            _ => {
                if self.index_alone(index) {
                    let shown = self.show_ty(&value.ty);
                    // (an array that a zero ends is looped over, or scanned)
                    if matches!(value.ty, Ty::Is(ty) if matches!(self.types().kind(ty), TyKind::Terminated { .. })) {
                        let text = value.span.text(self.source);
                        self.error(
                            span.start,
                            format!("cannot index {shown}: loop over it (for x in {text}), or make it a slice with cstr({text})"),
                        );
                    } else {
                        self.error(span.start, format!("cannot index type {shown} — indexing requires an array, slice, or pointer type"));
                    }
                }
                return Expr::error(span);
            }
        };
        let hint = self.address_hint(&value, None, false);
        match self.constant_index(ty, index, hint) {
            Ok(Picked::At(index)) => self.part(value, index, span),
            Ok(Picked::Any) => self.any_element(&value, ty, span),
            // (the element has its type, whichever it is, but in an array
            // written out: a struct written there is of no type yet)
            Err(typed) => match *self.types().kind(ty) {
                TyKind::Array { elem, .. } if typed && !self.types().literal(elem) && !(self.is_compound(elem) && Self::open(&value)) => {
                    Expr { kind: ExprKind::Error, ty: is(elem), span }
                }
                _ => Expr::error(span),
            },
        }
    }

    /// `Point(1, 2)`, `Point(y: 2, x: 1)`: a value of a struct type, each
    /// argument for its field. `callee`: where the type is written, and
    /// `name`: how a message writes it.
    pub fn constructor(&mut self, name: &str, callee: Span, ty: TyId, args: &'a [ast::Arg], span: Span) -> Expr {
        // An enum's own name is no value, called or not
        if let Some(message) = self.enum_as_value(ty) {
            self.error(span.start, message);
            // (a type's name among the arguments is one more of the same
            // mistake: it says nothing)
            for value in args.iter().filter_map(|arg| arg.value) {
                if !matches!(self.ast.expr(value).kind, ast::ExprKind::TypeName(_)) {
                    self.infer(value);
                }
            }
            return Expr::error(span);
        }
        // A brand has no constructor, and neither has a name for a number
        if self.types().brand(ty).is_some() && matches!(self.types().kind(ty), TyKind::Tuple(_)) {
            return self.brand_constructor(name, callee, args, span);
        }
        if self.types().is_number(ty) || self.types().is_bool(ty) {
            return self.number_constructor(name, ty, args, span);
        }
        // (nor is an array made by calling its name)
        if matches!(self.types().kind(ty), TyKind::Array { .. }) {
            self.infer_args(args);
            let shown = self.show(self.types().plain(ty));
            self.error(span.start, format!("cannot call non-function type: {shown}"));
            return Expr::error(span);
        }
        if !matches!(self.types().kind(ty), TyKind::Tuple(_)) {
            for arg in args {
                if let Some(value) = arg.value {
                    self.infer(value);
                }
            }
            if self.types().param(ty).is_some() {
                self.error(span.start, no_constructor(name));
            } else if !ty.is_error() {
                self.unsupported(span, "a call of a type that is no struct");
            }
            return Expr::error(span);
        }
        let given = args
            .iter()
            .map(|arg| Given {
                name: arg.name.as_ref().map(|n| n.text.clone()),
                at: arg.span.start,
                value: GivenValue::Written(arg.value, arg.name.as_ref()),
            })
            .collect();
        let mut value = self.give_fields(given, span.start, ty, Some(name), "", span);
        // (given by names, also in the order of the type, it is a value that
        // is computed whole: lowering asks the order)
        if let (ExprKind::Tuple { parts, order: order @ None, .. }, true) = (&mut value.kind, args.iter().any(|arg| arg.name.is_some())) {
            *order = Some((0..parts.len() as u32).collect());
        }
        // (refused, it is still a value of its type)
        if value.is_error() {
            value.ty = is(ty);
        }
        value
    }

    /// The arguments of a constructor, or the parts of a literal with names
    /// among them, each for the field it is for: one with a name for the
    /// field of that name, one without for the field at its place. A
    /// constructor's arguments say which field they are checked for.
    /// `named`: what an error calls the struct, or else the type as it is
    /// written out, which is written only for an error: a literal of many
    /// elements is given its fields once for each.
    pub(super) fn give_fields(
        &mut self,
        given: Vec<Given<'a>>,
        at: u32,
        want: TyId,
        named: Option<&str>,
        prefix: &str,
        span: Span,
    ) -> Expr {
        let shown = |checker: &Self| named.map_or_else(|| checker.show(want), str::to_string);
        let fields: Vec<Field> = self.types().fields(want).map(|fields| fields.to_vec()).unwrap_or_default();
        let before = self.diagnostics.len();
        // (a field is found by its name in a table: a struct of many fields
        // is given as many values)
        let by_name = first_of_name(&fields);
        let field_of = |arg: &Given, i: usize| match &arg.name {
            Some(name) => by_name.get(name.as_str()).copied(),
            None => (i < fields.len()).then_some(i),
        };
        if given.len() != fields.len() {
            // Too few: the fields that no value is for are named
            let mut meant = vec![false; fields.len()];
            for field in given.iter().enumerate().filter_map(|(i, arg)| field_of(arg, i)) {
                meant[field] = true;
            }
            let missing: Vec<&Field> = fields.iter().enumerate().filter(|(i, _)| !meant[*i]).map(|(_, f)| f).collect();
            let named: Option<Vec<String>> = missing.iter().map(|f| f.name.clone()).collect();
            let hint = match named {
                Some(names) if given.len() < fields.len() && !names.is_empty() => format!(": no value for {}", spoken(&names)),
                _ => String::new(),
            };
            let plural = if fields.len() == 1 { "" } else { "s" };
            let shown = shown(self);
            self.error(at, format!("{prefix}{shown} expects {} field{plural}, got {}{hint}", fields.len(), given.len()));
        }
        let count = given.len();
        let mut of_field: Vec<Vec<usize>> = vec![Vec::new(); fields.len()];
        let mut parts = Vec::with_capacity(count);
        let mut starts = Vec::with_capacity(count);
        let mut types = Vec::with_capacity(count);
        for (i, arg) in given.into_iter().enumerate() {
            let field = field_of(&arg, i);
            starts.push(arg.at);
            let value = match (field, arg.value) {
                (Some(field), GivenValue::Part(value)) => {
                    of_field[field].push(i);
                    self.coerce_part(*value, fields[field].ty, "")
                }
                (Some(field), GivenValue::Written(value, name)) => {
                    of_field[field].push(i);
                    let to = fields[field].ty;
                    let place = format!("field {}: ", fields[field].name.clone().unwrap_or_else(|| field.to_string()));
                    let (value, had) = match (value, name) {
                        (Some(value), _) => self.check_given(value, to, &place),
                        (None, Some(name)) => {
                            let value = self.shorthand(name);
                            let had = own_type(&value);
                            if let Some(ty) = had {
                                self.notes.body.shorthand.insert(arg.at, ty);
                            }
                            (self.coerce(value, to, &place), had)
                        }
                        (None, None) => (Expr::error(span), None),
                    };
                    self.part_computed();
                    types.push(had);
                    value
                }
                (None, value) => {
                    if let Some(name) = &arg.name {
                        let names: Option<Vec<String>> = fields.iter().map(|f| f.name.clone()).collect();
                        let hint = match names {
                            _ if fields.iter().all(|f| f.name.is_none()) => {
                                ", whose fields have no names: give the values by position".to_string()
                            }
                            Some(names) if names.len() == 1 => format!(", whose only field is {}", names[0]),
                            Some(names) => format!(", whose fields are {}", spoken(&names)),
                            None => String::new(),
                        };
                        let shown = shown(self);
                        self.error(arg.at, format!("{prefix}field '{name}' not found in {shown}{hint}"));
                    }
                    if let GivenValue::Written(Some(value), _) = value {
                        self.infer(value);
                    }
                    Expr::error(span)
                }
            };
            parts.push(value);
        }
        if !types.is_empty() {
            self.parts_of(span, types);
        }
        // As many arguments as fields, each for a field there is: then one
        // field has two of them, and another none
        let said = self.diagnostics[before..].iter().any(|d| d.severity == crate::diag::Severity::Error);
        if !said {
            if let Some(twice) = of_field.iter().position(|args| args.len() > 1) {
                let name = fields[twice].name.clone().unwrap_or_else(|| twice.to_string());
                let shown = shown(self);
                self.error(starts[of_field[twice][1]], format!("{prefix}{shown}: field '{name}' is given twice"));
                return Expr::error(span);
            }
        }
        if parts.iter().any(Expr::is_error) || of_field.iter().any(|args| args.len() != 1) {
            return Expr::unknown(&parts, span);
        }
        let order: Vec<u32> = of_field.iter().map(|args| args[0] as u32).collect();
        let in_place = order.iter().enumerate().all(|(field, &part)| field as u32 == part);
        Expr { kind: ExprKind::Tuple { parts, order: (!in_place).then_some(order), literal: None, constants: false }, ty: is(want), span }
    }

    /// The numbers of a compound value of constants, one for each register,
    /// in their order. False where it is no constant.
    pub fn initial_values(&self, e: &Expr, out: &mut Vec<Init>) -> bool {
        self.initial(e, Some(out))
    }

    /// Whether it is one, with no number made: of a repeat its element is
    /// looked at once, however often the value has it.
    pub fn is_initial(&self, e: &Expr) -> bool {
        self.initial(e, None)
    }

    fn initial(&self, e: &Expr, mut out: Option<&mut Vec<Init>>) -> bool {
        let number = |n: u32| Init::Const(Const::Int(n.into()));
        match &e.kind {
            ExprKind::Tuple { parts, order, .. } => {
                (0..parts.len()).all(|field| self.initial(&parts[part_of(order, field)], out.as_deref_mut()))
            }
            ExprKind::Repeat(element, n, _) => {
                let Some(out) = out else { return self.is_initial(element) };
                let mut one = Vec::new();
                let constant = self.initial_values(element, &mut one);
                (0..if constant { n.laid() } else { 0 }).for_each(|_| out.extend(one.iter().cloned()));
                constant
            }
            // (a literal given its type is the literal)
            ExprKind::Convert(_, inner) if matches!(e.ty, Ty::Is(ty) if self.is_compound(ty)) => self.initial(inner, out),
            // A value of an enum: its tag, and its payload in its slots
            ExprKind::Variant { index, parts, order } => {
                let mut payload = out.is_some().then(Vec::new);
                let constant = (0..parts.len()).all(|field| self.initial(&parts[part_of(order, field)], payload.as_mut()));
                if let (true, Some(payload), Some(out)) = (constant, payload, out) {
                    self.variant_values(e.ty(), *index, payload, out);
                }
                constant
            }
            // (a none is zeros, written or of data)
            _ if self.static_none(e) => {
                if let Some(out) = out {
                    out.extend((0..self.types().count(e.ty())).map(|_| number(0)));
                }
                true
            }
            // (a part of a tuple written out that has registers of its own,
            // where nothing runs for the others)
            ExprKind::Part { .. } if matches!(e.ty, Ty::Is(ty) if self.is_compound(ty) || self.types().is_slice(self.types().there(ty))) => {
                self.field_alone(e).is_some_and(|part| self.initial(part, out))
            }
            _ => {
                let values = match &e.kind {
                    // The address of data, and what is worked out from one, is
                    // known once the data is laid out
                    _ if matches!(self.static_address(e), Some((Some(_), _))) => {
                        self.static_address(e).and_then(|(id, more)| Some(vec![Init::Address(id?, more)]))
                    }
                    // (and so is a range of data)
                    ExprKind::Range { .. } | ExprKind::View { .. } => {
                        // (in the look at a generic's declaration a bound may be a
                        // number that each instance has otherwise: it is a
                        // constant in each, and a look lays nothing out)
                        let of_numbers = || if self.look { self.static_range_of_numbers(e).map(|at| (at, 0)) } else { None };
                        self.static_slice(e)
                            .or_else(of_numbers)
                            .map(|((id, more), len)| vec![id.map_or_else(|| number(more), |id| Init::Address(id, more)), number(len)])
                    }
                    _ => self.worked(e).map(|worked| match worked {
                        Worked::Number(c) => vec![Init::Const(c)],
                        worked => vec![Init::Worked(worked)],
                    }),
                };
                match (values, out) {
                    (Some(values), Some(out)) => out.extend(values),
                    (None, _) => return false,
                    _ => {}
                }
                true
            }
        }
    }

    /// Whether each number of a value is a constant (`constant_values`,
    /// with none written out: the value may have no type that holds it yet).
    pub fn constants_alone(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Tuple { parts, .. } => parts.iter().all(|part| self.constants_alone(part)),
            ExprKind::Repeat(element, ..) => self.constants_alone(element),
            ExprKind::Variant { parts, .. } => parts.iter().all(|part| self.constants_alone(part)),
            ExprKind::Convert(_, inner) if matches!(e.ty, Ty::Is(ty) if self.is_compound(ty)) => self.constants_alone(inner),
            _ => self.constant_value(e).is_some(),
        }
    }

    /// The type of a member of a set that does not agree: of the address of
    /// a literal, the type it is written with (in a set it has no range).
    pub(super) fn shown_member(&self, value: &Expr, ty: TyId) -> String {
        match self.types().is_pointer(ty) {
            // (in a set it has no range)
            true => self.shown_address(value, true),
            false => self.shown_alone(value, ty),
        }
    }

    /// The type of a member of a set that does not agree, as the member
    /// is by itself: a literal has the names written in it, and not those
    /// of the fields a type around it lays it out for.
    pub(super) fn shown_alone(&self, value: &Expr, ty: TyId) -> String {
        match (&value.kind, self.types().kind(ty)) {
            (ExprKind::Tuple { parts, literal: Some(names), order: None, .. }, TyKind::Tuple(fields)) if parts.len() == fields.len() => {
                let parts: Vec<String> = parts
                    .iter()
                    .zip(fields)
                    .zip(names)
                    .map(|((part, field), name)| {
                        let shown = match self.literal_type(part) {
                            Some(_) => self.shown_address(part, true),
                            None => self.shown_alone(part, field.ty),
                        };
                        match name {
                            Some((name, _)) => format!("{name}: {shown}"),
                            None => shown,
                        }
                    })
                    .collect();
                format!("({})", parts.join(", "))
            }
            // (an array written out of literals alone has its own numbers)
            (ExprKind::Tuple { parts, literal: Some(_), .. }, TyKind::Array { len, .. }) if !parts.is_empty() => {
                // (or their addresses do)
                let address = parts.iter().all(|part| self.literal_type(part).is_some());
                if let ([one], true) = (&parts[..], address) {
                    return format!("[1]{}", self.shown_address(one, true));
                }
                let mut all: Option<LitSet> = None;
                for part in parts {
                    let own = if address { self.literal_type(part).map(|(_, ty)| ty) } else { Some(&part.ty) };
                    let Some(Ty::Lit(set)) = own else { return self.show(ty) };
                    all = match all {
                        None => Some(set.clone()),
                        Some(sofar) => match sofar.union(set) {
                            Some(both) => Some(both),
                            None => return self.show(ty),
                        },
                    };
                }
                match all {
                    Some(set) => format!("[{len}]{}{}", if address { "*" } else { "" }, set.show()),
                    None => self.show(ty),
                }
            }
            // (a constant written in a member of a set has its own numbers,
            // and not those of the other members)
            _ => match &value.ty {
                Ty::Lit(set) if self.types().literal(ty) => set.show(),
                _ => self.show(ty),
            },
        }
    }

    // ------------------------------------------------------------ conversions

    /// Whether a literal with names among its parts is the value.
    fn named_literal(&self, value: &Expr) -> bool {
        matches!(&value.kind, ExprKind::Tuple { literal: Some(names), .. } if names.iter().any(Option::is_some))
    }

    /// Whether a value of a struct or tuple type passes for another with
    /// its names dropped: the same parts, and names only where it has them.
    /// A range is no width: each part is of the type there but for its
    /// range, which fits, or all of them are of types of the same values, a
    /// u16 for a u32#65536.
    pub fn passes(&self, have: TyId, want: TyId) -> bool {
        let types = self.types();
        let (mut ranged, mut alike) = (true, true);
        let mut pairs = vec![(have, want)];
        while let Some((have, want)) = pairs.pop() {
            if types.same(have, want) {
                continue;
            }
            // (a brand is the type it is of only with `as`, written of it)
            if !self.same_brand(have, want) {
                return false;
            }
            match (types.kind(have), types.kind(want)) {
                (TyKind::Int { .. }, TyKind::Int { .. }) if types.widens(have, want) => {
                    ranged &= types.same(types.base(have), types.base(want));
                    let held = types.count(have) == types.count(want) && types.val_type(have) == types.val_type(want);
                    alike &= held && types.widens(want, have);
                    if !ranged && !alike {
                        return false;
                    }
                }
                (TyKind::Tuple(from), TyKind::Tuple(to)) if from.len() == to.len() => {
                    let unnamed = to.iter().all(|t| t.name.is_none());
                    for (f, t) in from.iter().zip(to) {
                        if !unnamed && t.name != f.name {
                            return false;
                        }
                        pairs.push((f.ty, t.ty));
                    }
                }
                (TyKind::Array { len: a, elem: from }, TyKind::Array { len: b, elem: to }) if a.is(b).may() => pairs.push((*from, *to)),
                _ => return false,
            }
        }
        true
    }

    /// A value that passes for one of the type, as one of it. The two are
    /// the same registers, but may lie apart in memory (an extern struct and
    /// the packed one of its fields): what is read from there is read as it
    /// lies, and is a value of the type from there on.
    pub(super) fn passed(&self, mut value: Expr, want: TyId) -> Expr {
        let made = matches!(value.kind, ExprKind::Tuple { .. } | ExprKind::Repeat(..) | ExprKind::Call(..) | ExprKind::Convert(..));
        let alike = matches!(value.ty, Ty::Is(have) if self.types().lies_as(have, want));
        if alike || made || in_variable(&value) {
            value.ty = is(want);
            return value;
        }
        Expr { span: value.span, ty: is(want), kind: ExprKind::Convert(Conversion::Widen, Box::new(value)) }
    }

    /// Whether a value would be of the type if its parts were widened: the
    /// same names, each part of the same type or one that widens to it.
    pub(super) fn widens_by_parts(&self, have: TyId, want: TyId) -> bool {
        let mut pairs = vec![(have, want)];
        while let Some((have, want)) = pairs.pop() {
            if self.types().same(have, want) {
                continue;
            }
            match (self.types().kind(have), self.types().kind(want)) {
                (TyKind::Tuple(from), TyKind::Tuple(to)) if from.len() == to.len() => {
                    for (f, t) in from.iter().zip(to) {
                        if t.name != f.name {
                            return false;
                        }
                        pairs.push((f.ty, t.ty));
                    }
                }
                (TyKind::Array { len: a, elem: from }, TyKind::Array { len: b, elem: to }) if a.is(b).may() => pairs.push((*from, *to)),
                (TyKind::Tuple(_) | TyKind::Array { .. }, _) | (_, TyKind::Tuple(_) | TyKind::Array { .. }) => return false,
                // (a pointer to an array is a slice of its length)
                (TyKind::Pointer { mutable: writes, to }, TyKind::Slice { mutable, of }) => match self.types().kind(*to) {
                    TyKind::Array { elem, .. } if self.types().same(*elem, *of) && (*writes || !*mutable) => {}
                    _ => return false,
                },
                (TyKind::Lit(LitSet::Ints(values)), _) if self.types().is_int(want) => {
                    if !values.iter().all(|value| super::consts::int_fits(self.types(), value, want)) {
                        return false;
                    }
                }
                (TyKind::Lit(LitSet::Floats(_)), _) if self.types().is_float(want) => {}
                _ => {
                    if !self.types().widens(have, want) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Rule 3 for a compound value: a literal is converted part by part; a
    /// value that is one already has its type, and passes for the tuple of
    /// its parts with the names dropped.
    pub fn coerce_compound(&mut self, mut value: Expr, have: TyId, want: TyId, prefix: &str) -> Expr {
        let span = value.span;
        // A brand takes its own brand, and a literal of untyped constants
        let other = !self.same_brand(have, want);
        let branded = other && !self.brand_takes(&value, have, want);
        // Whether the two have the same parts, met one by one
        let by_parts = match (self.types().kind(have), self.types().kind(want)) {
            (TyKind::Array { len: a, .. }, TyKind::Array { len: b, .. }) => a.is(b).may(),
            (TyKind::Tuple(from), TyKind::Tuple(to)) => from.len() == to.len() || self.named_literal(&value),
            _ => false,
        };
        if by_parts && !branded {
            value = match self.follow(value, want, prefix) {
                Ok(followed) => return followed,
                Err(value) => value,
            };
        }
        if !other && (self.types().same(have, want) || (!self.types().literal(have) && self.passes(have, want))) {
            return self.passed(value, want);
        }
        // So does each branch of an `if`, a brand's too: that is refused
        // where the branch gives its value, and any other where it starts.
        if by_parts && (!self.types().literal(have) || branded) {
            if let ExprKind::If { branches, otherwise, .. } = &mut value.kind {
                let said = self.diagnostics.len();
                let (mut refused, mut unsure) = (false, false);
                for block in branches.iter_mut().map(|(_, block)| block).chain(otherwise.iter_mut()) {
                    if let Some(part) = block.value.take() {
                        // (said where the branch's value starts, as of a
                        // part of a literal)
                        let part = self.coerce_part(*part, want, prefix);
                        (refused, unsure) = (refused | part.is_error(), unsure | part.unsure());
                        block.value = Some(Box::new(part));
                    }
                }
                if self.diagnostics.len() > said || refused {
                    return Expr::unknown_if(unsure, span);
                }
                // (one with no `else`, or with a branch that is such an
                // `if`, gives nothing, whatever its other branches are)
                if branded && !self.types().is_unit(have) {
                    value.ty = is(want);
                    return value;
                }
            }
        }
        // (a literal is shown as it is by itself, whatever it was held to,
        // and the address of a literal given no type as the literal is written)
        let from = match &value.kind {
            ExprKind::Data(_) | ExprKind::Cell { .. } => self.shown_type(&value),
            _ => self.shown_alone(&value, have),
        };
        let to = self.show(want);
        if !branded && self.widens_by_parts(have, want) {
            // (a set refused with a member of it says nothing here: a
            // literal among the others is converted by its fields)
            let set = |e: ExprId| {
                use ast::ExprKind::*;
                matches!(self.ast.expr(self.ungrouped(e)).kind, If { .. } | Array(_) | Repeat { .. } | Tuple(_))
            };
            if value.refused() && self.coerced.is_some_and(set) {
                return Expr::error(span);
            }
            let at = self.met_at(span);
            self.error(at, format!("{prefix}cannot convert {from} to {to} implicitly: convert its fields"));
        } else {
            let hint = match self.address_hint(&value, Some(want), prefix.starts_with("receiver")) {
                Some(hint) => hint,
                None if branded => self.brand_literal_hint(&value, want),
                None => self.reordered(have, want, &to),
            };
            let (from, to) = self.told_apart(have, want, from, to);
            // (for a type that is no number, inside the parentheses around
            // it, where it is no part of a literal; a tuple written out
            // starts at its own)
            // (of an address it is said inside them wherever it is)
            let at = if (self.part_of_literal && !self.types().takes_pointer(want)) || self.types().is_number(want) {
                span.start
            } else {
                let inside = super::expr::ungrouped(self.source, span);
                let own = matches!(value.kind, ExprKind::Tuple { literal: Some(_), .. }) && self.types().fields(have).is_some();
                match self.source[span.start as usize..inside as usize].rfind('(') {
                    Some(paren) if own => span.start + paren as u32,
                    _ => inside,
                }
            };
            self.error(at, format!("{prefix}cannot assign {from} to {to}{hint}"));
        }
        // (a none in it met nothing either)
        self.nones_alone(&value)
    }

    /// What to say of a struct value whose fields are those of the struct
    /// wanted, in another order: only a literal gives fields by name.
    fn reordered(&self, have: TyId, want: TyId, shown: &str) -> String {
        let (Some(from), Some(to)) = (self.types().fields(have), self.types().fields(want)) else { return String::new() };
        if from.len() != to.len() || from.iter().any(|f| f.name.is_none()) || from.iter().zip(to).all(|(f, t)| f.name == t.name) {
            return String::new();
        }
        let wanted: HashSet<&Option<String>> = to.iter().map(|t| &t.name).collect();
        let known = from.iter().all(|f| wanted.contains(&f.name));
        let mut seen: HashSet<&Option<String>> = HashSet::new();
        let once = from.iter().all(|f| seen.insert(&f.name));
        if !known || !once {
            return String::new();
        }
        format!(": its fields have the names of {shown}'s in another order, and only a literal gives fields by name; give the value the type {shown} where it is made")
    }

    /// Whether a value is a literal, or gives one: a destination converts
    /// its parts.
    pub fn open(value: &Expr) -> bool {
        match &value.kind {
            ExprKind::Tuple { literal, .. } => literal.is_some(),
            ExprKind::Repeat(..) => true,
            ExprKind::If { branches, otherwise, .. } => branches
                .iter()
                .map(|(_, block)| block)
                .chain(otherwise.iter())
                .any(|block| block.value.as_ref().is_some_and(|v| Self::open(v))),
            ExprKind::Part { of, .. } => Self::open(of),
            ExprKind::After(_, second) => Self::open(second),
            _ => false,
        }
    }

    /// A value given its type, `v: T`: a literal is a value of the type
    /// from there on, which no destination converts part by part.
    pub fn closed(&self, value: Expr) -> Expr {
        match value.ty {
            Ty::Is(ty) if self.is_compound(ty) && Self::open(&value) => {
                Expr { span: value.span, ty: is(ty), kind: ExprKind::Convert(Conversion::Widen, Box::new(value)) }
            }
            _ => value,
        }
    }

    /// Where a value that is no number meets its type: inside the
    /// parentheses around it, but for a part of a literal.
    pub(super) fn met_at(&self, span: Span) -> u32 {
        if self.part_of_literal {
            span.start
        } else {
            super::expr::ungrouped(self.source, span)
        }
    }

    /// A part of a literal or a branch met by its type: what is wrong with
    /// it is said where it is written, parentheses and all.
    pub(super) fn coerce_part(&mut self, part: Expr, ty: TyId, prefix: &str) -> Expr {
        let around = std::mem::replace(&mut self.part_of_literal, true);
        let part = self.coerce_inner(part, ty, prefix);
        self.part_of_literal = around;
        part
    }

    /// A value inside another, a part of a literal or a branch, meets its
    /// type. The address of a literal that has that type by itself has
    /// nothing to meet: the literal waits for the end of the function, as
    /// one that no type is given.
    pub(super) fn coerce_inner(&mut self, value: Expr, ty: TyId, prefix: &str) -> Expr {
        let agreed = matches!(value.kind, ExprKind::Data(id) if self.agreed.remove(&id));
        let waits = match value.ty {
            _ if agreed => 1,
            Ty::Is(have) if self.types().is_unlaid(have) && !self.types().undecided(have) && !matches!(value.kind, ExprKind::If { .. }) => {
                (self.default_with(have, !self.no_place) == ty) as u32
            }
            _ => 0,
        };
        self.agreeing += waits;
        let value = self.coerce(value, ty, prefix);
        self.agreeing -= waits;
        value
    }

    /// A value that a set gave the type it agreed on, met by another type:
    /// as the value it was before. The set may be given on to a narrower
    /// type than it agreed on, and a struct is never widened, by a set
    /// either: a member that has a type of its own meets that as what it
    /// is, and the one refused is the one that does not fit. (A number that
    /// does not fit is of the type agreed on in a branch and in an array
    /// that is laid out, and of its own as an element of one given by value.)
    pub(super) fn as_it_was(&self, value: Expr, want: TyId) -> Expr {
        let element = self.part_of_literal && self.laid_in.is_none();
        match self.notes.body.own_types.get(&value.span) {
            Some(&own) if element || self.is_compound(own) || self.types().widens(own, want) => self.with_own(value, own),
            _ => value,
        }
    }

    /// A value that a set gave its type, of the type that it had before.
    fn with_own(&self, mut value: Expr, own: TyId) -> Expr {
        let span = value.span;
        let types = self.types();
        if value.ty == is(own) {
            return value;
        }
        let widened =
            |e: &Expr| matches!(&e.kind, ExprKind::Convert(Conversion::Widen, inner) if inner.span == span && inner.ty == is(own));
        // (a constant is the same number, the registers of a type are those
        // of the type with a range, and a struct is not converted)
        let held = matches!(value.ty, Ty::Is(ty) if self.is_compound(own) || types.same(types.base(ty), types.base(own)));
        match value.kind {
            ExprKind::Convert(_, inner) if inner.span == span && inner.ty == is(own) => *inner,
            ExprKind::Known { of, .. } if widened(&of) => match of.kind {
                ExprKind::Convert(_, inner) => *inner,
                _ => unreachable!(),
            },
            ExprKind::Const(_) => {
                value.ty = is(own);
                value
            }
            _ if held => {
                value.ty = is(own);
                value
            }
            _ => value,
        }
    }

    /// Notes the type of its own that a value has, which a set is about to
    /// give the type it agreed on (`as_it_was`). A literal has none: each of
    /// its parts has.
    pub(super) fn note_own(&mut self, value: &Expr, own: TyId, want: TyId) {
        if self.types().is_number(own) || (self.is_compound(own) && !Self::open(value)) {
            self.notes.body.own_types.entry(value.span).or_insert(own);
            self.noted_other |= !self.types().same(self.types().base(own), self.types().base(want));
        }
    }

    /// The same for the parts of a literal that has the type of its place
    /// already, so that none of them is given to a place of its own.
    pub(super) fn note_parts(&mut self, value: &Expr) {
        match (&value.kind, &value.ty) {
            (ExprKind::Tuple { parts, literal: Some(_), .. }, _) => parts.iter().for_each(|part| self.note_parts(part)),
            (ExprKind::Repeat(element, ..), _) => self.note_parts(element),
            (ExprKind::If { branches, otherwise, .. }, _) if Self::open(value) => {
                let blocks = branches.iter().map(|(_, block)| block).chain(otherwise);
                blocks.filter_map(|block| block.value.as_ref()).for_each(|value| self.note_parts(value));
            }
            (_, &Ty::Is(own)) => self.note_own(value, own, own),
            _ => {}
        }
    }

    /// An element of a literal laid out in memory, which was given to its
    /// place, as it was written: each part of it that had a type of its own
    /// has that again, and a number written with none has none.
    fn as_written(&mut self, value: &Expr) -> Expr {
        let span = value.span;
        let own = self.notes.body.own_types.get(&span).copied();
        let Ty::Is(ty) = value.ty else { return value.clone() };
        match (&value.kind, own) {
            // (the bytes of a string have the type of their place, and so
            // has an array of no elements)
            (ExprKind::Tuple { parts, .. }, _) if parts.first().is_none_or(|part| part.span == span) => value.clone(),
            (ExprKind::Tuple { parts, order, literal: Some(names), constants }, _) if self.is_compound(ty) => {
                let parts: Vec<Expr> = parts.iter().map(|part| self.as_written(part)).collect();
                let types: Vec<TyId> = parts.iter().map(|part| self.id_of(&part.ty)).collect();
                let ty = match self.types().fields(ty).cloned() {
                    // (its fields in the order they are written)
                    Some(fields) => {
                        let named = names.iter().any(Option::is_some);
                        let name = |i: usize| if named { names[i].as_ref().map(|(name, _)| name.clone()) } else { fields[i].name.clone() };
                        let own = types.into_iter().enumerate().map(|(i, ty)| Field { name: name(i), ty }).collect();
                        self.program.types.tuple(fields.of(own))
                    }
                    None => {
                        let place = match *self.types().kind(ty) {
                            TyKind::Array { elem, .. } => Some(elem),
                            _ => None,
                        };
                        let elem = self.agreed_already(&parts, &types, place);
                        self.program.types.array(parts.len() as u32, elem)
                    }
                };
                let order = order.clone().filter(|_| names.iter().all(Option::is_none));
                let kind = ExprKind::Tuple { parts, order, literal: Some(names.clone()), constants: *constants };
                Expr { kind, ty: is(ty), span }
            }
            (ExprKind::Repeat(element, n, constants), _) => {
                let element = self.as_written(element);
                let elem = self.id_of(&element.ty);
                Expr { ty: is(self.program.types.array(n, elem)), kind: ExprKind::Repeat(Box::new(element), n.clone(), *constants), span }
            }
            // (one whose branches are all numbers with no type is another)
            (ExprKind::If { .. }, _) if Self::open(value) || own.is_none() && self.types().is_number(ty) => {
                let mut value = value.clone();
                let ExprKind::If { branches, otherwise, .. } = &mut value.kind else { unreachable!() };
                let (mut values, mut types) = (Vec::new(), Vec::new());
                for block in branches.iter_mut().map(|(_, block)| block).chain(otherwise.iter_mut()) {
                    if let Some(given) = &mut block.value {
                        **given = self.as_written(given);
                        types.push(self.id_of(&given.ty));
                        values.push((**given).clone());
                    }
                }
                let agreed = self.agreed_already(&values, &types, Some(ty));
                value.ty = self.ty_of(agreed);
                value
            }
            (_, Some(own)) => self.with_own(value.clone(), own),
            (ExprKind::Const(Const::Int(n)), None) if self.types().is_number(ty) => {
                Expr { ty: Ty::Lit(LitSet::int(n.clone())), ..value.clone() }
            }
            (ExprKind::Const(Const::Float(n)), None) if self.types().is_number(ty) => {
                Expr { ty: Ty::Lit(LitSet::float(n.clone())), ..value.clone() }
            }
            _ => value.clone(),
        }
    }

    /// The type of members that were found to agree, given to a place of
    /// the type `place`, which names their fields.
    fn agreed_already(&mut self, members: &[Expr], types: &[TyId], place: Option<TyId>) -> TyId {
        let column: Vec<Member> = types.iter().copied().zip(members.iter().map(Some)).collect();
        self.agree_types(&column, Set::Elements, place).unwrap_or(TyId::ERROR)
    }

    /// Whether the elements of an array that is laid out in memory agree on
    /// a type, which they do before each is given to its place, as those of
    /// any array do (reference, Implicit Widening). What they do not agree
    /// on is said here. A float literal that agrees with an `f32` is one,
    /// also in the place of an `f64`: its number is the nearest `f32`.
    pub(super) fn elements_agree(&mut self, parts: &mut [Expr], elem: TyId) -> bool {
        let mut written: Vec<Expr> = parts.iter().map(|part| self.as_written(part)).collect();
        let mut members: Vec<&mut Expr> = written.iter_mut().collect();
        if self.agree(&mut members, Set::Elements, Some(elem)).is_none() {
            return false;
        }
        parts.iter_mut().zip(&written).for_each(|(part, agreed)| self.as_agreed(part, agreed));
        true
    }

    /// Gives the numbers of a value that was given to its place what they
    /// are in the same value as it agreed with others.
    fn as_agreed(&mut self, value: &mut Expr, agreed: &Expr) {
        let (Ty::Is(place), Ty::Is(own)) = (&value.ty, &agreed.ty) else { return };
        let (place, own) = (*place, *own);
        match (&mut value.kind, &agreed.kind) {
            (ExprKind::Const(Const::Float(number)), ExprKind::Const(Const::Float(_))) if own == TyId::F32 => {
                *number = super::consts::Float::exact(super::consts::widen_f32(number.to_f32()));
            }
            // (one with no type of its own agreed on one: it is chosen in
            // that, and widened)
            (ExprKind::If { .. }, ExprKind::If { .. }) if self.types().is_number(place) => {
                if !self.types().same(self.types().base(own), self.types().base(place)) {
                    *value = self.coerce(agreed.clone(), place, "");
                }
            }
            (ExprKind::If { branches, otherwise, .. }, ExprKind::If { branches: others, otherwise: other, .. }) => {
                let blocks = branches.iter_mut().map(|(_, block)| block).chain(otherwise.iter_mut());
                for (block, other) in blocks.zip(others.iter().map(|(_, block)| block).chain(other.iter())) {
                    if let (Some(given), Some(agreed)) = (&mut block.value, &other.value) {
                        self.as_agreed(given, agreed);
                    }
                }
            }
            (ExprKind::Tuple { parts, .. }, ExprKind::Tuple { parts: others, .. }) => {
                // (their parts are in one order or in two, but each is of
                // one place in the source)
                for (i, part) in parts.iter_mut().enumerate() {
                    let at_place = others.get(i).filter(|other| other.span == part.span);
                    if let Some(agreed) = at_place.or_else(|| others.iter().find(|other| other.span == part.span)) {
                        self.as_agreed(part, agreed);
                    }
                }
            }
            (ExprKind::Repeat(element, ..), ExprKind::Repeat(other, ..)) => self.as_agreed(element, other),
            _ => {}
        }
    }

    /// A literal met by a type, down to its parts: each is converted to the
    /// part of the type it is for. Gives the value back where it is no
    /// literal to follow: a variable, a call's result.
    pub fn follow(&mut self, value: Expr, want: TyId, prefix: &str) -> Result<Expr, Expr> {
        if !Self::open(&value) {
            return Err(value);
        }
        let span = value.span;
        let Expr { kind, ty, .. } = value;
        let have = match &ty {
            Ty::Is(have) => *have,
            Ty::Lit(_) => TyId::ERROR,
        };
        let done = |kind: ExprKind, refused: Option<Expr>| Ok(refused.unwrap_or(Expr { kind, ty: is(want), span }));
        let refused = |parts: &[Expr]| parts.iter().any(Expr::is_error).then(|| Expr::unknown(parts, span));
        match kind {
            ExprKind::Tuple { parts, order, literal: Some(names), constants } => {
                match (self.types().kind(have).clone(), self.types().kind(want).clone()) {
                    (TyKind::Tuple(_), TyKind::Tuple(fields)) => {
                        if names.iter().any(Option::is_some) {
                            // By name, as a constructor's arguments are
                            let given = parts
                                .into_iter()
                                .zip(&names)
                                .map(|(part, name)| Given {
                                    name: name.as_ref().map(|(name, _)| name.clone()),
                                    at: name.as_ref().map_or(part.span.start, |(_, at)| *at),
                                    value: GivenValue::Part(Box::new(part)),
                                })
                                .collect();
                            // (the literal is what is wrong, and not the
                            // parentheses around it)
                            let inside = super::expr::ungrouped(self.source, span) as usize;
                            let at = self.source[..inside].rfind('(').map_or(span.start, |at| at as u32);
                            let mut made = self.give_fields(given, at, want, None, prefix, span);
                            if let ExprKind::Tuple { literal, constants: made_of, .. } = &mut made.kind {
                                *literal = Some(names);
                                *made_of = constants;
                            }
                            return Ok(made);
                        }
                        if parts.len() != fields.len() {
                            return Err(Expr { kind: ExprKind::Tuple { parts, order, literal: Some(names), constants }, ty, span });
                        }
                        let turns = self.turns.len();
                        let parts: Vec<Expr> = parts
                            .into_iter()
                            .zip(&fields)
                            .map(|(part, field)| {
                                let part = self.coerce_part(part, field.ty, prefix);
                                self.strings_after(&part, turns);
                                part
                            })
                            .collect();
                        let refused = refused(&parts);
                        done(ExprKind::Tuple { parts, order, literal: Some(names), constants }, refused)
                    }
                    (TyKind::Array { .. }, TyKind::Array { elem, .. }) => {
                        let mut out = Vec::with_capacity(parts.len());
                        let mut stop = false;
                        self.set_waits(&parts.iter().collect::<Vec<_>>(), elem);
                        for part in parts {
                            // (one element that is refused says it for all,
                            // but in a row of an array that is laid out)
                            if stop && self.placing == 0 {
                                out.push(Expr::error(part.span));
                                continue;
                            }
                            let part = self.coerce_part(part, elem, prefix);
                            stop |= part.is_error();
                            out.push(part);
                        }
                        let refused = refused(&out);
                        done(ExprKind::Tuple { parts: out, order, literal: Some(names), constants }, refused)
                    }
                    _ => Err(Expr { kind: ExprKind::Tuple { parts, order, literal: Some(names), constants }, ty, span }),
                }
            }
            ExprKind::Repeat(element, n, constants) => match *self.types().kind(want) {
                TyKind::Array { elem, .. } => {
                    let element = self.coerce_part(*element, elem, prefix);
                    let refused = refused(std::slice::from_ref(&element));
                    done(ExprKind::Repeat(Box::new(element), n, constants), refused)
                }
                _ => Err(Expr { kind: ExprKind::Repeat(element, n, constants), ty, span }),
            },
            ExprKind::If { branches, otherwise, arrives } => {
                if !self.choice_fits(&branches, &otherwise, have, want, span.start, prefix) {
                    return Ok(Expr::error(span));
                }
                Ok(self.branches_to(Expr { kind: ExprKind::If { branches, otherwise, arrives }, ty, span }, want, prefix))
            }
            ExprKind::Part { of, index } => {
                // The part takes the type, and the other parts their defaults
                let whole = of.ty();
                let to = match self.types().kind(whole).clone() {
                    TyKind::Tuple(fields) => {
                        let mut fields = fields.with(|f| self.default_of(f.ty));
                        fields[index as usize].ty = want;
                        self.program.types.tuple(fields)
                    }
                    TyKind::Array { len, .. } => self.program.types.array(len, want),
                    _ => TyId::ERROR,
                };
                // (which are given to no place)
                let no_place = std::mem::replace(&mut self.no_place, true);
                let followed = self.follow(*of, to, prefix);
                self.no_place = no_place;
                match followed {
                    Ok(of) => {
                        let refused = refused(std::slice::from_ref(&of));
                        done(ExprKind::Part { of: Box::new(of), index }, refused)
                    }
                    Err(of) => Err(Expr { kind: ExprKind::Part { of: Box::new(of), index }, ty, span }),
                }
            }
            ExprKind::After(first, second) => match self.follow(*second, want, prefix) {
                Ok(second) => {
                    let refused = refused(std::slice::from_ref(&second));
                    done(ExprKind::After(first, Box::new(second)), refused)
                }
                Err(second) => Err(Expr { kind: ExprKind::After(first, second.into()), ty, span }),
            },
            kind => Err(Expr { kind, ty, span }),
        }
    }

    /// Whether a choice of literals fits a type, which is said where it does
    /// not. It has one set of values for each part, and those are looked at
    /// before each branch is.
    fn choice_fits(
        &mut self,
        branches: &[(Expr, Block)],
        otherwise: &Option<Block>,
        have: TyId,
        want: TyId,
        at: u32,
        prefix: &str,
    ) -> bool {
        if !self.types().literal(have) {
            return true;
        }
        let blocks = branches.iter().map(|(_, block)| block).chain(otherwise);
        let sites: Vec<&Expr> = blocks.filter_map(|block| block.value.as_deref()).collect();
        let mut large = None;
        let fits = self.literal_sets_fit(have, want, at, prefix, &sites, &mut large);
        // (of the literals too large for an i32, the first written)
        if let (true, Some((at, message))) = (fits, large) {
            self.error(at, message);
            return false;
        }
        fits
    }

    /// Whether the values each part of a choice of literals may be fit the
    /// part of the type that takes it; said at the choice where not.
    /// `sites`: what is written for the part, in each branch that writes it.
    /// `large`: the first literal too large for the `i32` it is by default.
    fn literal_sets_fit(
        &mut self,
        have: TyId,
        want: TyId,
        at: u32,
        prefix: &str,
        sites: &[&Expr],
        large: &mut Option<(u32, String)>,
    ) -> bool {
        match (self.types().written(have).clone(), self.types().kind(want).clone()) {
            (TyKind::Lit(set), _) => {
                if !self.types().is_number(want) {
                    return true;
                }
                // (an i32 is what a literal is by default: the first
                // literal too large for it is named, where it is written)
                if let (TyId::I32, LitSet::Ints(values)) = (want, &set) {
                    let types = self.types();
                    if values.iter().all(|v| super::consts::int_fits(types, v, TyId::I64)) {
                        if let Some((n, leaf, part)) = sites.iter().find_map(|site| super::expr::large_leaf(types, site, true)) {
                            let write = self.type_for_large(&n, values, part, self.taking);
                            let leaf = super::expr::ungrouped(self.source, leaf);
                            if large.as_ref().is_none_or(|&(first, _)| leaf < first) {
                                *large = Some((leaf, format!("{prefix}{n} doesn't fit i32{write}")));
                            }
                            return true;
                        }
                    }
                }
                let probe = Expr { kind: ExprKind::Error, ty: Ty::Lit(set.clone()), span: Span::new(at, at) };
                match self.literal_problem(&probe, &set, want, Taken::Nothing) {
                    Some((_, message)) => {
                        self.error(at, format!("{prefix}{message}"));
                        false
                    }
                    None => true,
                }
            }
            (TyKind::Tuple(from), TyKind::Tuple(to)) if from.len() == to.len() => {
                let named = first_of_name(&to);
                for (i, f) in from.iter().enumerate() {
                    // (a field with a name is for the field of that name)
                    let field = f.name.as_ref().and_then(|name| named.get(name.as_str())).map_or(&to[i], |&at| &to[at]);
                    let mut parts = Vec::new();
                    for site in sites {
                        self.field_sites(Some(site), i, f.name.as_deref(), &mut parts);
                    }
                    let parts: Vec<&Expr> = parts.into_iter().flatten().collect();
                    if !self.literal_sets_fit(f.ty, field.ty, at, prefix, &parts, large) {
                        return false;
                    }
                }
                true
            }
            (TyKind::Array { len: a, elem: from }, TyKind::Array { len: b, elem: to }) if a.is(&b).may() => {
                let mut elements = Vec::new();
                for site in sites {
                    self.element_sites(Some(site), &mut elements);
                }
                let elements: Vec<&Expr> = elements.into_iter().flatten().collect();
                self.literal_sets_fit(from, to, at, prefix, &elements, large)
            }
            _ => true,
        }
    }

    // -------------------------------------------------------------- agreement

    /// The values that a member of a set is one of: through branches, and
    /// through what is taken of a literal. What something else gives is
    /// one by itself.
    fn one_of<'e>(&self, site: &'e Expr, out: &mut Vec<&'e Expr>) {
        match &site.kind {
            ExprKind::If { branches, otherwise, .. } => {
                let blocks = branches.iter().map(|(_, block)| block).chain(otherwise.iter());
                blocks.filter_map(|block| block.value.as_deref()).for_each(|value| self.one_of(value, out));
            }
            ExprKind::Part { .. } => {
                let mut makers = Vec::new();
                match self.makers(site, &mut makers) {
                    true => out.extend(makers),
                    false => out.push(site),
                }
            }
            _ => out.push(site),
        }
    }

    /// The expressions that make a field of a member, where it is a literal
    /// or one of several: the part written with the field's name, or the
    /// part in its place, `index`.
    pub(super) fn field_sites<'e>(&self, site: Option<&'e Expr>, index: usize, name: Option<&str>, out: &mut Vec<Option<&'e Expr>>) {
        let Some(site) = site else { return out.push(None) };
        let mut leaves = Vec::new();
        self.one_of(site, &mut leaves);
        out.extend(leaves.into_iter().map(|leaf| {
            let ExprKind::Tuple { parts, order, literal: Some(names), .. } = &leaf.kind else { return None };
            let named = names.iter().position(|written| matches!((written, name), (Some((written, _)), Some(name)) if written == name));
            // (in its place, where names gave the parts another order)
            let part = named.or_else(|| order.as_ref().map_or(Some(index), |order| order.get(index).map(|&part| part as usize)));
            part.and_then(|part| parts.get(part))
        }));
    }

    /// The expressions that make the elements of a member.
    pub(super) fn element_sites<'e>(&self, site: Option<&'e Expr>, out: &mut Vec<Option<&'e Expr>>) {
        let Some(site) = site else { return out.push(None) };
        let mut leaves = Vec::new();
        self.one_of(site, &mut leaves);
        for leaf in leaves {
            match &leaf.kind {
                ExprKind::Tuple { parts, literal: Some(_), .. } => out.extend(parts.iter().map(Some)),
                ExprKind::Repeat(element, ..) => out.push(Some(element)),
                _ => out.push(None),
            }
        }
    }

    /// Whether a member is a tuple literal, or one of several; and whether
    /// each such literal has names.
    fn tuple_literals(&self, site: Option<&Expr>) -> Option<bool> {
        let mut leaves = Vec::new();
        self.one_of(site?, &mut leaves);
        let mut named = leaves.into_iter().map(|leaf| match &leaf.kind {
            ExprKind::Tuple { literal: Some(_), .. } => Some(self.named_literal(leaf)),
            _ => None,
        });
        let first = named.next()??;
        named.try_fold(first, |all, named| Some(all & named?))
    }

    /// The types of the values an `if` gives, branch by branch, and of
    /// any other value its own.
    pub(super) fn branches_shown(&self, value: &Expr, shown: &mut Vec<String>) {
        match &value.kind {
            // (one with no value is a `()`)
            ExprKind::If { branches, otherwise, .. } if value.ty != is(TyId::UNIT) => {
                let blocks = branches.iter().map(|(_, block)| block).chain(otherwise.iter());
                for value in blocks.filter_map(|block| block.value.as_deref()) {
                    self.branches_shown(value, shown);
                }
            }
            // (an array of literals alone is shown with its own)
            ExprKind::Tuple { parts, literal: Some(_), .. } if !parts.is_empty() => {
                let own = parts.iter().try_fold(None::<LitSet>, |all, part| match (&part.ty, all) {
                    (Ty::Lit(set), None) => Some(Some(set.clone())),
                    (Ty::Lit(set), Some(all)) => all.union(set).map(Some),
                    _ => None,
                });
                let array = matches!(value.ty, Ty::Is(ty) if matches!(self.types().kind(ty), TyKind::Array { .. }));
                match own.flatten() {
                    Some(set) if array => shown.push(format!("[{}]{}", parts.len(), set.show())),
                    _ => shown.push(self.show_ty(&value.ty)),
                }
            }
            _ => shown.push(self.show_ty(&value.ty)),
        }
    }

    /// Rule 2 for the members of a set: the type they agree on. `Err`: they
    /// do not agree, which the set says. A type that is `ERROR`: what is
    /// wrong was said here.
    ///
    /// Values of two brands agree on nothing (`brands_apart`). The others
    /// agree part by part, and on the brand where the typed ones among
    /// them are of one (`brand_among`).
    pub(super) fn agree_types(&mut self, members: &[Member], set: Set, layout: Option<TyId>) -> Result<TyId, ()> {
        if self.brands_apart(members) {
            return Err(());
        }
        let agreed = self.agree_parts(members, set, layout)?;
        Ok(if agreed.is_error() { agreed } else { self.brand_among(members).unwrap_or(agreed) })
    }

    /// The members of a set part by part. Where the place asks for an
    /// address, and addresses of several types, and arrays among them, agree
    /// on nothing that it takes, each is given to the place: what does not
    /// fit it is said of the member.
    fn agree_parts(&mut self, members: &[Member], set: Set, layout: Option<TyId>) -> Result<TyId, ()> {
        let agreed = self.agree_shapes(members, set, layout);
        let types = &self.program.types;
        let Some(want) = layout.filter(|&want| types.takes_pointer(want)) else { return agreed };
        let in_memory = |&(ty, _): &Member| ty == TyId::NONE || types.takes_pointer(ty) || types.is_array(ty);
        let taken = match agreed {
            Ok(ty) if types.undecided(ty) || ty.is_error() || !types.takes_pointer(ty) => true,
            Ok(ty) => types.same(ty, want) || types.widens(ty, want) || types.slices(ty, want).is_some(),
            Err(()) => false,
        };
        let several = members.iter().any(|&(ty, _)| !types.same(ty, members[0].0));
        if !taken && several && members.iter().all(in_memory) {
            return Ok(want);
        }
        agreed
    }

    /// What members agree on: arrays by their elements, tuples and structs
    /// by their fields, and numbers whole. A brand is read as the type it
    /// is of.
    fn agree_shapes(&mut self, members: &[Member], set: Set, layout: Option<TyId>) -> Result<TyId, ()> {
        let empty = |checker: &Self, ty: TyId| matches!(checker.types().written(ty), TyKind::Lit(set) if set.len() == 0);
        if members.iter().any(|&(ty, _)| ty == TyId::UNSURE) {
            return Ok(TyId::UNSURE);
        }
        let known = members.iter().filter(|&&(ty, _)| !ty.is_error());
        let members: Vec<Member> = known.map(|&(ty, site)| (self.type_read(ty, site), site)).collect();
        if members.is_empty() {
            return Ok(TyId::ERROR);
        }
        // (a none has no say: it takes the type the others agree on)
        if members.iter().all(|&(ty, _)| ty == TyId::NONE) {
            return Ok(TyId::NONE);
        }
        let members: Vec<Member> = members.into_iter().filter(|&(ty, _)| ty != TyId::NONE).collect();
        if members.iter().all(|&(ty, _)| empty(self, ty)) {
            return Ok(members[0].0);
        }
        let members: Vec<Member> = members.into_iter().filter(|&(ty, _)| !empty(self, ty)).collect();
        // The addresses of literals with no type given agree by what the
        // literals are, and memory that exists says how those beside it are
        // laid out
        let types = &self.program.types;
        let open: Vec<Option<Vec<Rc<Open>>>> =
            members.iter().map(|&(ty, site)| site.filter(|_| types.takes_pointer(ty)).and_then(|site| self.open_literals(site))).collect();
        // Literals alone: the values of all of them
        let sets: Option<Vec<&LitSet>> = members
            .iter()
            .map(|&(ty, _)| match types.written(ty) {
                TyKind::Lit(set) => Some(set),
                _ => None,
            })
            .collect();
        if let Some(sets) = sets {
            if let Some(all) = LitSet::of_all(&sets) {
                return Ok(self.program.types.lit(all));
            }
            let int = members.iter().zip(&sets).find(|(_, set)| set.is_int());
            let (at, fix) = match int {
                Some(((_, Some(site)), _)) => (site.span.start, super::expr::as_floats(site)),
                _ => (0, "write the literals it is made of as floats".to_string()),
            };
            self.error(at, format!("integer and float literals do not mix: {fix}"));
            return Ok(TyId::ERROR);
        }
        // (there is one `()`, whatever brand it is of)
        if members.iter().all(|&(ty, _)| types.is_unit(ty)) {
            return Ok(TyId::UNIT);
        }
        // (what is an address for some numbers of a generic, and an optional
        // one for others, is so beside another)
        if let Some(&(either, _)) = members.iter().find(|&&(ty, _)| types.is_either(ty)) {
            if members.iter().all(|&(ty, _)| types.same(ty, either)) {
                return Ok(either);
            }
        }
        // Rows whose lengths are one for some numbers alone are addresses
        // there and slices elsewhere, and neither accepts all that the other
        // does: what they are is the place's to say, and with none it is
        // not known here
        if set != Set::Branches && self.rows_may_differ(&members, &open) {
            let given = layout.filter(|&want| types.takes_pointer(want));
            self.unsure |= given.is_none();
            return Ok(given.unwrap_or(TyId::UNSURE));
        }
        // In a literal that is laid out, an array that is written where an
        // address is wanted is laid out with it, whatever is beside it
        if let Some(want) = layout.filter(|&want| types.takes_pointer(want) && self.laying > 0) {
            let array = |&(ty, site): &Member| types.is_array(ty) && site.is_some_and(Self::open);
            if members.iter().any(array) && members.iter().all(|member| types.takes_pointer(member.0) || array(member)) {
                return Ok(want);
            }
        }
        // One type has nothing to agree on. Not so where a literal is among
        // its members and the type has no name: its fields are still held
        // to the names a layout gives them, part by part. (Two that are one
        // for some numbers alone are refused for the others, as what is held
        // converts to nothing. Only a range widens, and what they agree on
        // has no less of one than the first has.)
        let first = members[0].0;
        let undecided = members.iter().any(|&(ty, _)| types.undecided(ty));
        if !undecided && members.iter().all(|&(ty, _)| types.same(ty, first)) {
            let named = matches!(types.written(first), TyKind::Named { .. });
            let in_place = members.iter().any(|&(_, site)| site.is_some_and(Self::open));
            if named || !in_place || !self.is_compound(first) {
                // (numbers that are known have a bound; the one of a repeat
                // is given its own where the array has its type,
                // `repeat_written`)
                let known = members.len() > 1 && members.iter().all(|&(_, site)| site.is_some_and(|site| site.known().is_some()));
                return Ok(if known { self.with_bounds(first, members.iter().copied()) } else { first });
            }
        }
        // An array written `mut` in a data's value is a cell of its own
        // beside addresses that exist, laid out as they are
        let cell = |&(ty, site): &Member| {
            matches!(types.kind(ty), TyKind::Array { .. }) && site.is_some_and(|site| self.notes.body.written_mut.contains_key(&site.span))
        };
        if members.iter().any(cell) && members.iter().all(|member| types.takes_pointer(member.0) || cell(member)) {
            let addresses = members.iter().zip(&open).filter(|(member, open)| open.is_none() && !cell(member));
            let addresses: Vec<Member> = addresses.map(|(&member, _)| member).collect();
            if !addresses.is_empty() {
                return self.agree_types(&addresses, set, None);
            }
        }
        if open.iter().any(Option::is_some) {
            return self.agree_addresses(&members, &open, set, layout);
        }
        // Pointers to arrays of different lengths are slices of their own
        // lengths among the parts of a literal. Any other addresses agree on
        // the type of one of them, which the others convert to
        if members.iter().all(|&(ty, _)| types.takes_pointer(ty)) {
            let rows: Option<Vec<(bool, TyId, Count)>> = members
                .iter()
                .map(|&(ty, _)| match *types.held(ty) {
                    TyKind::Pointer { mutable, to } => match *types.kind(to) {
                        TyKind::Array { elem, ref len } => Some((mutable, elem, len.clone())),
                        _ => None,
                    },
                    _ => None,
                })
                .collect();
            if let Some(rows) = rows.filter(|rows| set != Set::Branches && rows.iter().any(|row| row.2.is(&rows[0].2).no())) {
                let elem = rows[0].1;
                if rows.iter().all(|&(_, other, _)| types.same(other, elem)) {
                    let mutable = rows.iter().all(|&(mutable, ..)| mutable);
                    return Ok(self.program.types.slice(mutable, elem));
                }
                return Err(());
            }
            let takes = |to: TyId, from: TyId| types.same(from, to) || types.widens(from, to) || types.slices(from, to).is_some();
            let all = |to: TyId| members.iter().all(|&(from, _)| takes(to, from));
            return members.iter().map(|&(ty, _)| ty).find(|&ty| all(ty)).ok_or(());
        }
        // Arrays of one length agree element by element
        let rows: Option<Vec<(Count, TyId)>> = members
            .iter()
            .map(|&(ty, _)| match *types.kind(ty) {
                TyKind::Array { ref len, elem } => Some((len.clone(), elem)),
                _ => None,
            })
            .collect();
        if let Some(rows) = rows {
            if rows.iter().any(|(len, _)| len.is(&rows[0].0).no()) {
                return Err(());
            }
            let mut column: Vec<Member> = Vec::new();
            for (&(_, elem), &(_, site)) in rows.iter().zip(&members) {
                let mut sites = Vec::new();
                self.element_sites(site, &mut sites);
                // (a literal of no elements has its element type all the
                // same, which is none: it agrees with whatever the others do)
                if sites.is_empty() {
                    sites.push(None);
                }
                column.extend(sites.into_iter().map(|site| (elem, site)));
            }
            let layout = layout.and_then(|ty| match self.types().kind(ty) {
                TyKind::Array { elem, .. } => Some(*elem),
                _ => None,
            });
            let inner = self.agree_types(&column, set.within(), layout)?;
            if inner.is_error() {
                return Ok(inner);
            }
            return Ok(self.program.types.array(&rows[0].0, inner));
        }
        let shapes: Option<Vec<Fields>> = members.iter().map(|&(ty, _)| types.fields(ty).cloned()).collect();
        if let Some(shapes) = shapes {
            return self.agree_fields(&members, shapes, set, layout);
        }
        self.agree_numbers(&members, set)
    }

    /// Whether the members are pointers to arrays that have one length for
    /// some numbers and more for others.
    ///
    /// Members of one type are of one length, also where no more is known of
    /// it (the size of a `T` is another number wherever it is asked). And
    /// rows in memory with elements of two types are neither for any number.
    /// (Those of a literal written there, `open`, may still be of the type
    /// beside it.)
    ///
    /// (An element of an array that is held converts to no slice, so a row
    /// among such is of the one length.)
    fn rows_may_differ(&self, members: &[Member], open: &[Option<Vec<Rc<Open>>>]) -> bool {
        let types = self.types();
        if members.iter().any(|(_, site)| site.is_none()) || members.iter().all(|&(ty, _)| types.alike(ty, members[0].0)) {
            return false;
        }
        let rows: Option<Vec<(TyId, Count)>> =
            members.iter().map(|&(ty, _)| self.row_of(ty).and_then(|(of, len)| Some((of, len?)))).collect();
        let Some(rows) = rows else { return false };
        let mut exist = rows.iter().zip(open).filter(|(_, open)| open.is_none()).map(|(row, _)| types.base(row.0));
        if exist.next().is_some_and(|first| exist.any(|of| !types.same(of, first))) {
            return false;
        }
        let same = rows.iter().fold(Answer::Yes, |all, row| all.and(row.1.is(&rows[0].1)));
        same == Answer::Some
    }

    /// Addresses agree, some of them (`open`) of literals that are given no
    /// type. Those of literals alone point to what the literals agree on,
    /// and one beside memory that exists is of the type there. Rows of
    /// different lengths among the elements of a literal are slices, and so
    /// is a row beside a slice.
    fn agree_addresses(&mut self, members: &[Member], open: &[Option<Vec<Rc<Open>>>], set: Set, layout: Option<TyId>) -> Result<TyId, ()> {
        let types = self.types();
        if let Some(want) = layout.filter(|&want| types.takes_pointer(want)) {
            if members.iter().all(|&(ty, _)| types.takes_pointer(ty) || types.is_array(ty)) {
                return Ok(want);
            }
        }
        if !members.iter().all(|&(ty, _)| types.takes_pointer(ty)) {
            return Err(());
        }
        let is_slice = |ty: TyId| types.is_slice(types.there(ty));
        let exists: Vec<Member> = members.iter().zip(open).filter(|(_, open)| open.is_none()).map(|(&member, _)| member).collect();
        let rows: Option<Vec<(TyId, Option<Count>)>> = members.iter().map(|&(ty, _)| self.row_of(ty)).collect();
        if let Some(rows) = rows {
            let sliced = members.iter().any(|&(ty, _)| is_slice(ty));
            let plain = exists.iter().all(|&(ty, _)| types.present(ty).is_none());
            let beside = exists.is_empty() || (plain && exists.iter().any(|&(ty, _)| !is_slice(ty)));
            let apart = if sliced { beside } else { set != Set::Branches && rows.iter().any(|row| other_len(&row.1, &rows[0].1)) };
            if apart {
                let fixed: Vec<TyId> = rows.iter().zip(open).filter(|(_, open)| open.is_none()).map(|(row, _)| row.0).collect();
                let elem = match fixed.first() {
                    Some(&first) if fixed.iter().all(|&elem| types.same(elem, first)) => first,
                    Some(_) => return Err(()),
                    None => {
                        let mut column: Vec<Member> = Vec::new();
                        for (row, open) in rows.iter().zip(open) {
                            for literal in open.iter().flatten() {
                                let from = column.len();
                                self.literal_elements(&literal.value, &mut column);
                                column[from..].iter_mut().for_each(|element| element.0 = row.0);
                            }
                        }
                        let agreed = self.agree_behind(&column, set.within())?;
                        if agreed.is_error() {
                            return Ok(agreed);
                        }
                        self.types().base(agreed)
                    }
                };
                let mutable = members.iter().all(|&(ty, _)| self.types().writable(ty));
                let slice = self.program.types.slice(mutable, elem);
                return Ok(if exists.is_empty() { self.program.types.unlaid(slice) } else { slice });
            }
        }
        if !exists.is_empty() {
            return self.agree_types(&exists, set, None);
        }
        let mut column: Vec<Member> = Vec::new();
        // (a set in this one has agreed already: each of its literals is of
        // the type it has there. And what an address in a set points to has
        // no range)
        for (&(ty, _), open) in members.iter().zip(open) {
            let there = match *self.types().held(ty) {
                TyKind::Pointer { to, .. } if self.types().is_unlaid(ty) => Some(to),
                _ => None,
            };
            for literal in open.iter().flatten() {
                let ty = there.unwrap_or_else(|| self.id_of(&literal.value.ty));
                column.push((self.types().base(ty), Some(&literal.value)));
            }
        }
        let within = if set == Set::Elements { set.within() } else { set };
        let agreed = self.agree_behind(&column, within)?;
        if agreed.is_error() {
            return Ok(agreed);
        }
        // (the numbers in them are still what they may be: they take a type
        // where the set does)
        let to = self.types().base(agreed);
        let pointer = self.program.types.pointer(false, to);
        Ok(self.program.types.unlaid(pointer))
    }

    /// What the literals behind the addresses of a set agree on.
    fn agree_behind(&mut self, members: &[Member], set: Set) -> Result<TyId, ()> {
        self.agree_types(members, set, None)
    }

    /// The elements of an array literal, each with their type.
    pub(super) fn literal_elements<'e>(&self, literal: &'e Expr, out: &mut Vec<Member<'e>>) {
        let Ty::Is(array) = literal.ty else { return };
        let TyKind::Array { elem, .. } = *self.types().kind(array) else { return };
        let mut sites = Vec::new();
        self.element_sites(Some(literal), &mut sites);
        if sites.is_empty() {
            sites.push(None);
        }
        out.extend(sites.into_iter().map(|site| (elem, site)));
    }

    /// Tuples and structs agree field by field. A written struct type or a
    /// member that is a struct value gives the order of the fields, and a
    /// literal gives them by position or by name; with no such layout the
    /// names agree at each place.
    fn agree_fields(&mut self, members: &[Member], mut shapes: Vec<Fields>, set: Set, layout: Option<TyId>) -> Result<TyId, ()> {
        let literals: Vec<Option<bool>> = members.iter().map(|&(_, site)| self.tuple_literals(site)).collect();
        let by_name: Vec<bool> = literals.iter().map(|l| *l == Some(true)).collect();
        let concrete: Vec<bool> = members.iter().map(|&(ty, _)| !self.types().undecided(ty)).collect();
        let given: Option<Fields> = layout.and_then(|ty| self.types().fields(ty).cloned());
        let written = given.clone();
        let has_names = |fields: &[Field]| fields.iter().any(|f| f.name.is_some());
        // (where one field of it is taken, the layout is of that one alone,
        // and says nothing of their order)
        let written = written.filter(|fields| fields.iter().all(|field| field.ty != TyId::ERROR));
        let written_struct = written.as_ref().filter(|fields| has_names(fields));
        // Names drop where a struct meets a value of the tuple of its parts
        // with no names. A literal is no such value: it takes the struct's
        // fields by position.
        if written_struct.is_none()
            && (0..shapes.len()).any(|i| concrete[i] && !shapes[i].is_empty() && !has_names(&shapes[i]) && literals[i].is_none())
        {
            for shape in &mut shapes {
                for field in shape.iter_mut() {
                    field.name = None;
                }
            }
        }
        let structs: Vec<usize> = (0..shapes.len()).filter(|&i| concrete[i] && has_names(&shapes[i]) && !by_name[i]).collect();
        let inline: Vec<usize> = (0..shapes.len()).filter(|&i| concrete[i] && has_names(&shapes[i])).collect();
        let providers = if structs.is_empty() { inline } else { structs };
        let fixed: Option<Fields> =
            written_struct.cloned().or_else(|| providers.first().map(|&i| shapes[i].clone())).or_else(|| written.clone());
        if let (Some(fixed), None) = (&fixed, written_struct) {
            let differs = |shape: &[Field]| shape.iter().enumerate().any(|(i, f)| Some(&f.name) != fixed.get(i).map(|f| &f.name));
            if providers.iter().any(|&i| differs(&shapes[i])) {
                return Err(());
            }
        }
        let order = fixed.clone().unwrap_or_else(|| shapes[0].clone());
        if shapes.iter().any(|shape| shape.len() != order.len()) {
            return Err(());
        }
        let mut fields = Vec::with_capacity(order.len());
        let mut refused = None;
        let named: Vec<HashMap<&str, usize>> = shapes.iter().map(|shape| first_of_name(shape)).collect();
        let written_named = given.as_deref().map(first_of_name);
        for (i, f) in order.iter().enumerate() {
            let mut column: Vec<Member> = Vec::new();
            for (j, shape) in shapes.iter().enumerate() {
                let at_place = (shape[i].name == f.name).then_some(i);
                let index = if fixed.is_none() || f.name.is_none() {
                    at_place
                } else if !by_name[j] && (written.is_some() || literals[j].is_some()) {
                    Some(i)
                } else if by_name[j] || !concrete[j] {
                    // (a literal gives its first fields by position and the
                    // rest by name: a part without a name is the field at
                    // its place)
                    let place = (literals[j].is_some() && shape[i].name.is_none()).then_some(i);
                    f.name.as_deref().and_then(|name| named[j].get(name).copied()).or(place)
                } else {
                    at_place
                };
                let Some(index) = index else { return Err(()) };
                let mut sites = Vec::new();
                self.field_sites(members[j].1, index, shape[index].name.as_deref(), &mut sites);
                column.extend(sites.into_iter().map(|site| (shape[index].ty, site)));
            }
            let inner = given.as_ref().and_then(|fields| match &f.name {
                Some(name) => written_named.as_ref().and_then(|named| named.get(name.as_str())).map(|&at| &fields[at]),
                None => fields.get(i),
            });
            let ty = self.agree_types(&column, set.within(), inner.map(|field| field.ty).filter(|&ty| ty != TyId::ERROR))?;
            // (each field that does not agree says so)
            if ty.is_error() {
                refused = Some(ty);
                continue;
            }
            // (a number that is known has its bound in a literal that has no
            // type yet, also where it is alone at its place)
            let alone = matches!(column[..], [(_, Some(site))] if site.known().is_some());
            let ty = if alone { self.with_bounds(ty, column.iter().copied()) } else { ty };
            fields.push(Field { name: f.name.clone(), ty });
        }
        if let Some(refused) = refused {
            return Ok(refused);
        }
        Ok(self.program.types.tuple(order.of(fields)))
    }

    /// Numbers agree on the type of one of them that the others widen to,
    /// and that holds the literals among them.
    fn agree_numbers(&mut self, members: &[Member], set: Set) -> Result<TyId, ()> {
        let types = &self.program.types;
        let literal = |ty: TyId| match types.written(ty) {
            TyKind::Lit(set) => Some(set),
            _ => None,
        };
        // (the elements of a table have one type, which is asked once)
        let mut met = HashSet::new();
        let apart: Vec<TyId> = members.iter().map(|&(ty, _)| ty).filter(|&ty| met.insert(ty)).collect();
        let concrete: Vec<TyId> = apart.iter().copied().filter(|&ty| literal(ty).is_none()).collect();
        // (values of a type parameter, which each constant meets by itself)
        if let Some(param) = concrete.iter().copied().find(|&ty| types.param(ty).is_some()) {
            return if concrete.iter().all(|&ty| types.same(ty, param)) { Ok(param) } else { Err(()) };
        }
        let literals: Vec<&LitSet> = apart.iter().filter_map(|&ty| literal(ty)).collect();
        if !literals.is_empty() && !concrete.iter().all(|&ty| types.is_number(ty)) {
            return Err(());
        }
        // An integer among floats says how it is written as one
        let float = concrete.iter().copied().find(|&ty| types.is_float(ty));
        let float_literal = literals.iter().find(|set| !set.is_int());
        let integer = members.iter().find(|&&(ty, _)| types.is_int(ty));
        if let (Some(&(int_ty, Some(site))), true) = (integer, float.is_some() || float_literal.is_some()) {
            let written = self.cast_operand(site.span);
            let message = match (float, float_literal) {
                (Some(float), _) => format!("an integer never becomes a float implicitly: write {written} to {}", types.show(float)),
                (None, Some(set)) => format!("float literal {} meets {}: write {written} to f64", set.show_written(), types.show(int_ty)),
                (None, None) => unreachable!(),
            };
            self.error(site.span.start, message);
            return Ok(TyId::ERROR);
        }
        let bases: Vec<TyId> = concrete.iter().map(|&ty| types.base(ty)).collect();
        let holds_all = |candidate: TyId| bases.iter().all(|&ty| types.converts(ty, candidate));
        let fits = |candidate: TyId| {
            literals.iter().all(|set| match set {
                LitSet::Ints(values) => !types.is_int(candidate) || values.iter().all(|v| super::consts::int_fits(types, v, candidate)),
                LitSet::Floats(_) => true,
            })
        };
        let agreed =
            bases.iter().copied().find(|&ty| holds_all(ty) && fits(ty)).or_else(|| bases.iter().copied().find(|&ty| holds_all(ty)));
        match agreed {
            // (with the largest of the members' bounds)
            Some(agreed) => Ok(self.with_bounds(agreed, members.iter().copied())),
            None if matches!(set, Set::Elements | Set::InElements)
                && members.iter().all(|&(ty, _)| types.is_number(ty) || literal(ty).is_some()) =>
            {
                let shown = type_names(members.iter().map(|&(ty, _)| types.show(ty)).collect());
                // (a part of an element is said inside its parentheses)
                let at = members[0].1.map_or(self.set_at, |site| match set {
                    Set::InElements => super::expr::ungrouped(self.source, site.span),
                    _ => site.span.start,
                });
                self.error(at, format!("elements have different types: {shown} (write a cast, as in x as T)"));
                Ok(TyId::ERROR)
            }
            None => Err(()),
        }
    }

    /// Rule 2 for a set: its members agree on a type, part by part, and
    /// each meets it. None where they do not, which is said here.
    pub fn agree(&mut self, members: &mut [&mut Expr], set: Set, layout: Option<TyId>) -> Option<Ty> {
        if !self.alone_first || layout.is_none() {
            return self.agree_under(members, set, layout);
        }
        // In a receiver: by themselves first, and what is said of that is
        // said only where the layout makes nothing of them either
        let written: Vec<Expr> = members.iter().map(|member| (**member).clone()).collect();
        let mut literals = Vec::new();
        written.iter().for_each(|member| self.literals_in(member, &mut literals));
        let said = self.diagnostics.len();
        let alone = self.agree_under(members, set, None);
        // (nothing gives a none its type where they are by themselves)
        let nones = matches!(alone, Some(Ty::Is(ty)) if self.holds_none(ty));
        let alone = alone.filter(|_| !nones);
        // (literals of no type yet meet the parameter as they do where the
        // set is written as the argument: each is laid out there, and is
        // what an error names)
        let types = self.types();
        let untyped = |member: &Expr| matches!(member.ty, Ty::Is(ty) if types.holds_unlaid(ty) && types.undecided(ty));
        let open = layout.is_some_and(|ty| types.holds_address(ty)) && written.iter().any(untyped);
        if alone.is_some() && !open {
            return alone;
        }
        let nothing = alone.is_none();
        let alone = self.diagnostics.split_off(said);
        // (as they were read: also the literals that they are addresses of)
        for (member, written) in members.iter_mut().zip(&written) {
            **member = written.clone();
        }
        self.open_literals.extend(literals.into_iter().map(|open| (open.id, open)));
        let agreed = self.agree_under(members, set, layout);
        match agreed {
            // (what is something alone has its own members)
            Some(_) => self.met_layout |= nothing,
            None if !nothing => {}
            None => {
                let apart = if set == Set::Elements { self.elements_refused(written, layout) } else { Vec::new() };
                if !nones || !apart.is_empty() {
                    self.diagnostics.truncate(said);
                }
                self.diagnostics.extend(if apart.is_empty() { alone } else { apart });
            }
        }
        agreed
    }

    /// What is wrong with each element of a literal for the address it is
    /// laid out for, where they agree on nothing. Numbers are told that
    /// they don't agree, so there is nothing of those.
    fn elements_refused(&mut self, elements: Vec<Expr>, want: Option<TyId>) -> Vec<crate::diag::Diagnostic> {
        let types = self.types();
        let number = |element: &Expr| match element.ty {
            Ty::Is(ty) => types.is_number(ty),
            Ty::Lit(_) => true,
        };
        let (Some(want), true) = (want, self.laid_in.is_some() && !elements.iter().all(number)) else { return Vec::new() };
        let said = self.diagnostics.len();
        for element in elements {
            self.coerce(element, want, "");
        }
        self.diagnostics.split_off(said)
    }

    /// The layout of an array written out whose elements are given one: how
    /// many there are is what the literal says, and is asked of no layout.
    pub(super) fn set_of(&mut self, elem: TyId) -> TyId {
        self.program.types.array(1u32, elem)
    }

    /// The layout of a tuple written out of which the part `taken` is taken
    /// and is given a layout: no other part is given one (`TyId::ERROR`).
    /// None for what is no such tuple.
    fn whole_of(&mut self, e: ExprId, taken: &str, layout: TyId) -> Option<TyId> {
        let field = |(i, arg): (usize, &ast::Arg)| {
            let name = arg.name.as_ref().map(|name| name.text.clone());
            Field { ty: if part_is(i, arg, taken) { layout } else { TyId::ERROR }, name }
        };
        let fields = self.tuple_behind(e)?.iter().enumerate().map(field).collect();
        Some(self.program.types.tuple(Fields::packed(fields)))
    }

    /// The address of an array written out, of which an element is taken
    /// for a place of a type: the array is laid out as one of that type.
    fn elements_as(&mut self, array: Expr, elem: TyId) -> Expr {
        if self.open_literals(&array).is_none() {
            return array;
        }
        let TyKind::Unlaid(of) = *self.types().written(array.ty()) else { return array };
        let TyKind::Array { len, .. } = self.types().written(of).clone() else { return array };
        let want = self.program.types.array(len, elem);
        let want = self.program.types.pointer(false, want);
        self.coerce(array, want, "")
    }

    /// The parts of the tuple written out that gives an expression its
    /// value, the first where one of several does.
    fn tuple_behind(&self, e: ExprId) -> Option<&'a [ast::Arg]> {
        let ast = self.ast;
        let tuple = self.written_behind(e, &|kind| matches!(kind, ast::ExprKind::Tuple(_)))?;
        match &ast.expr(tuple).kind {
            ast::ExprKind::Tuple(args) => Some(args),
            _ => None,
        }
    }

    /// The value written for the part that `.taken` takes of it.
    pub(super) fn part_written(&self, tuple: ExprId, taken: &str) -> Option<ExprId> {
        let args = self.tuple_behind(tuple)?;
        args.iter().enumerate().find(|(i, arg)| part_is(*i, arg, taken))?.1.value
    }

    /// The array written out that gives an expression its value, the first
    /// where one of several does.
    pub(super) fn array_behind(&self, e: ExprId) -> Option<ExprId> {
        self.written_behind(e, &|kind| matches!(kind, ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. }))
    }

    /// The first expression of a kind that a value may come from as it is
    /// written: through parentheses, branches, and what is taken of a tuple
    /// or an array written out.
    fn written_behind(&self, e: ExprId, is: &dyn Fn(&ast::ExprKind) -> bool) -> Option<ExprId> {
        let ast = self.ast;
        let e = self.ungrouped(e);
        match &ast.expr(e).kind {
            kind if is(kind) => Some(e),
            ast::ExprKind::Field { expr, name: part } | ast::ExprKind::TupleIndex { expr, index: part } => {
                self.written_behind(self.part_written(*expr, &part.text)?, is)
            }
            ast::ExprKind::If { branches, else_block } => {
                let mut blocks = branches.iter().map(|branch| branch.block).chain(*else_block);
                blocks.find_map(|block| match ast.stmt(*ast.block(block).stmts.last()?).kind {
                    ast::StmtKind::Expr(value) => self.written_behind(value, is),
                    _ => None,
                })
            }
            ast::ExprKind::Index { expr, .. } => match &ast.expr(self.array_behind(*expr)?).kind {
                ast::ExprKind::Array(elements) => elements.iter().find_map(|&element| self.written_behind(element, is)),
                ast::ExprKind::Repeat { value, .. } => self.written_behind(*value, is),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether an expression is written as a set, in parentheses or not:
    /// an array written out or an `if`, its address, an element or a part of
    /// it, or a tuple written out that holds one.
    pub fn written_set(&self, e: ExprId) -> bool {
        match &self.ast.expr(e).kind {
            ast::ExprKind::Paren(inner) => self.written_set(*inner),
            ast::ExprKind::Unary { op: ast::UnOp::Ref, operand } => self.written_set(*operand),
            ast::ExprKind::Index { expr, .. } | ast::ExprKind::Field { expr, .. } | ast::ExprKind::TupleIndex { expr, .. } => {
                self.written_set(*expr)
            }
            ast::ExprKind::Tuple(args) => args.iter().any(|arg| arg.value.is_some_and(|value| self.written_set(value))),
            // (what is repeated is one member, which may hold a set)
            ast::ExprKind::Repeat { value, .. } => self.written_set(*value),
            ast::ExprKind::Array(_) | ast::ExprKind::If { .. } => true,
            _ => false,
        }
    }

    /// Whether the members of a set have one type by themselves, with no
    /// number in it that has none yet. (The address of a literal that has
    /// met what a set agreed on has the type it is written of.)
    fn agree_alone<'e>(&self, mut members: impl Iterator<Item = &'e Expr>) -> bool {
        let written = |member: &Expr| {
            let mut held = Vec::new();
            self.held_literals(member, &mut held);
            // (a string is of the same type after `&`)
            held.retain(|open| !self.strings.contains_key(&open.id));
            let of: Vec<Ty> = held.iter().map(|open| open.value.ty.clone()).collect();
            (member.ty.clone(), of)
        };
        let decided = |ty: &Ty| matches!(ty, &Ty::Is(ty) if !self.types().undecided(ty));
        let Some(first) = members.next().map(written) else { return true };
        decided(&first.0) && first.1.iter().all(decided) && members.all(|member| written(member) == first)
    }

    /// The type that a value has where it is read for a place of the type
    /// `want`. The members of a set that are not of one type by themselves
    /// are given the place's as they are read.
    fn read_as(&mut self, value: &Expr, want: TyId) -> TyId {
        let have = self.id_of(&value.ty);
        match (&value.kind, self.types().kind(have).clone(), self.types().held(want).clone()) {
            (ExprKind::Data(id), ..) if self.open_literals.contains_key(id) && !self.strings.contains_key(id) => {
                let open = self.open_literals[id].clone();
                self.address_read_as(&open, want)
            }
            (ExprKind::If { .. }, ..) => {
                let mut members = Vec::new();
                branch_values(value, &mut members);
                self.set_read_as(&members, have, want)
            }
            (ExprKind::Repeat(element, ..), TyKind::Array { len, .. }, TyKind::Array { elem, .. }) => {
                let elem = self.read_as(element, elem);
                self.program.types.array(len, elem)
            }
            _ if literal_parts(value).is_some() && !self.types().takes_pointer(want) => self.set_read_as(&[value], have, want),
            _ => have,
        }
    }

    fn address_read_as(&mut self, open: &Open, want: TyId) -> TyId {
        let to = match *self.types().held(want) {
            TyKind::Pointer { to, .. } => to,
            TyKind::Slice { of, .. } | TyKind::Many { to: of, .. } => self.program.types.array(1u32, of),
            _ => want,
        };
        let to = self.read_as(&open.value, to);
        self.program.types.pointer(false, to)
    }

    /// `read_as`, of members that agree on the type `have`: addresses as
    /// one, and tuples and arrays part by part.
    fn set_read_as(&mut self, members: &[&Expr], have: TyId, want: TyId) -> TyId {
        if members.is_empty() || !(self.types().holds_unlaid(have) || self.holds_none(have)) {
            return have;
        }
        if self.types().takes_pointer(want) {
            return if self.agree_alone(members.iter().copied()) { self.read_as(members[0], want) } else { want };
        }
        let parts: Option<Vec<&Vec<Expr>>> = members.iter().map(|member| literal_parts(member)).collect();
        match (parts, self.types().kind(have).clone(), self.types().held(want).clone()) {
            (Some(parts), TyKind::Array { len, elem }, TyKind::Array { elem: want, .. }) => {
                let elements: Vec<&Expr> = parts.into_iter().flatten().collect();
                let elem = self.set_read_as(&elements, elem, want);
                self.program.types.array(len, elem)
            }
            (Some(parts), TyKind::Tuple(mut fields), TyKind::Tuple(wants))
                if fields.len() == wants.len() && parts.iter().all(|parts| parts.len() == fields.len()) =>
            {
                for (i, field) in fields.iter_mut().enumerate() {
                    let column: Vec<&Expr> = parts.iter().map(|parts| &parts[i]).collect();
                    field.ty = self.set_read_as(&column, field.ty, wants[i].ty);
                }
                self.program.types.tuple(fields)
            }
            _ => have,
        }
    }

    /// Whether what the members of a set lay out waits for the end of the
    /// function, where the set is given a type that holds an address: they
    /// agree on that type, and then have nothing to meet. Members of one
    /// type by themselves meet the place's each, and so does each where the
    /// set takes the type it has by default.
    ///
    /// The parts of tuples agree each with the same part of the others, so
    /// each literal after `&` waits by itself (`Checker::agreed`).
    pub(super) fn set_waits(&mut self, members: &[&Expr], want: TyId) {
        if self.no_place || !self.types().holds_address(want) {
            return;
        }
        let tuples: Option<Vec<&Vec<Expr>>> = members.iter().map(|member| literal_parts(member)).collect();
        let fields = self.types().fields(want).cloned();
        if let (Some(tuples), Some(fields)) = (tuples, fields) {
            if tuples.iter().all(|parts| parts.len() == fields.len()) {
                for (i, field) in fields.iter().enumerate() {
                    let column: Vec<&Expr> = tuples.iter().map(|parts| &parts[i]).collect();
                    // (beside a none the others are of the type that it is
                    // a none of)
                    if column.iter().any(|part| part.ty == is(TyId::NONE)) {
                        let mut held = Vec::new();
                        column.iter().for_each(|part| self.held_literals(part, &mut held));
                        self.agreed.extend(held.iter().map(|open| open.id));
                    } else {
                        self.set_waits(&column, field.ty);
                    }
                }
                return;
            }
        }
        // (of arrays each element is given to the place's)
        let mut want = want;
        while let TyKind::Array { elem, .. } = *self.types().kind(want) {
            want = elem;
        }
        let mut held = Vec::new();
        members.iter().for_each(|member| self.held_literals(member, &mut held));
        let read: Vec<TyId> = held.iter().map(|open| self.address_read_as(open, want)).collect();
        let alone = read.iter().all(|&ty| ty == read[0] && ty != want && !self.types().undecided(ty));
        if !alone {
            self.agreed.extend(held.iter().map(|open| open.id));
        }
    }

    fn agree_under(&mut self, members: &mut [&mut Expr], set: Set, layout: Option<TyId>) -> Option<Ty> {
        // A none among them takes the type that the others agree on
        let none = |member: &Expr| member.ty == is(TyId::NONE);
        let nones = members.iter().filter(|member| none(member)).count();
        if nones == members.len() {
            return Some(is(TyId::NONE));
        }
        if nones > 0 {
            let mut others: Vec<&mut Expr> = members.iter_mut().map(|member| &mut **member).filter(|member| !none(member)).collect();
            let agreed = self.agree_under(&mut others, set, layout);
            // (where the others do not, it meets what the place asks for)
            let ty = match (&agreed, layout) {
                (Some(agreed), _) => self.id_of(agreed),
                (None, Some(want)) if self.types().takes_pointer(want) => want,
                (None, _) => return None,
            };
            // (a branch that is a number written out has no type yet, and
            // gives none; beside a literal behind an address one stays a
            // none until that meets a type; what else holds numbers has the
            // type it would have by itself)
            let number = set == Set::Branches && matches!(self.types().written(ty), TyKind::Lit(_));
            // (or the type of the place that the set is for)
            let place = layout.filter(|&want| self.is_compound(want) && self.is_compound(ty) && self.types().literal(ty));
            let prefix = if place.is_some() { self.given_as.clone() } else { String::new() };
            let ty = match place {
                Some(place) => place,
                None if self.types().is_unlaid(ty) => ty,
                None => self.default_of(ty),
            };
            let mut refused = false;
            for member in members.iter_mut().filter(|member| none(member)) {
                let span = member.span;
                let value = std::mem::replace(&mut **member, Expr::error(span));
                let value = if number { self.nones_alone(&value) } else { self.coerce(value, ty, &prefix) };
                refused |= value.is_error();
                **member = value;
            }
            return agreed.filter(|_| !refused || set == Set::Elements);
        }
        // Branches given the type of an address are each checked against
        // it, where all of them are addresses, or none is
        if let (Set::Branches, Some(want)) = (set, layout) {
            let addresses = members.iter().filter(|member| matches!(member.ty, Ty::Is(ty) if self.types().takes_pointer(ty))).count();
            if self.types().takes_pointer(want) && (addresses == 0 || addresses == members.len()) {
                let alone = self.agree_alone(members.iter().map(|member| &**member));
                self.set_waits(&members.iter().map(|member| &**member).collect::<Vec<_>>(), want);
                // (what is wrong with one branch is said of it, and with what
                // they agree on of the place that the `if` is given to)
                let prefix = if alone { self.given_as.clone() } else { String::new() };
                let mut refused = false;
                for member in members.iter_mut() {
                    let span = member.span;
                    let value = std::mem::replace(&mut **member, Expr::error(span));
                    let value = self.coerce_inner(value, want, &prefix);
                    if value.is_error() {
                        refused = true;
                        continue;
                    }
                    **member = value;
                }
                if refused {
                    return None;
                }
                return Some(is(want));
            }
        }
        let compound = members.iter().any(|m| matches!(m.ty, Ty::Is(ty) if self.is_compound(ty) || self.types().is_unit(ty)));
        let addresses = members.iter().any(|m| matches!(m.ty, Ty::Is(ty) if self.types().takes_pointer(ty)));
        if set == Set::Branches && !compound && !addresses {
            return self.agree_set(members);
        }
        let types: Vec<TyId> = members
            .iter()
            .map(|m| {
                let ty = self.id_of(&m.ty);
                self.type_read(ty, Some(m))
            })
            .collect();
        self.set_at = members[0].span.start;
        let agreed = {
            let column: Vec<Member> = types.iter().zip(members.iter()).map(|(&ty, m)| (ty, Some(&**m))).collect();
            self.agree_types(&column, set, layout)
        };
        let agreed = match agreed {
            Ok(TyId::ERROR) => return None,
            Ok(TyId::UNSURE) => return Some(is(TyId::UNSURE)),
            Ok(agreed) => {
                if set == Set::Branches {
                    for (&ty, member) in types.iter().zip(members.iter()) {
                        if !matches!(member.kind, ExprKind::If { .. }) {
                            self.notes.body.branch_types.insert(member.span, ty);
                        }
                    }
                }
                agreed
            }
            Err(()) => {
                let shown: Vec<String> = types.iter().zip(members.iter()).map(|(&ty, member)| self.shown_member(member, ty)).collect();
                let numbers = types.iter().all(|&ty| self.types().is_number_or_literal(ty));
                let at = members[0].span.start;
                match set {
                    Set::Branches => {
                        // The branches of an `if` among them are branches
                        // too: each is said as it is written
                        let mut leaves = Vec::new();
                        for member in members.iter() {
                            branch_values(member, &mut leaves);
                        }
                        // (the address of a literal has its type by
                        // default where the fix is to write one)
                        let cast = !types.iter().any(|&ty| self.uncast(ty));
                        let mut shown = Vec::new();
                        for leaf in &leaves {
                            shown.push(match (self.notes.body.branch_types.get(&leaf.span).copied(), &leaf.ty) {
                                (None, Ty::Is(ty)) if cast && self.types().is_pointer(*ty) => self.shown_type(leaf),
                                (Some(ty), _) | (None, &Ty::Is(ty)) => {
                                    let mut ty = self.type_read(ty, Some(leaf));
                                    if !cast && self.types().is_unlaid(ty) {
                                        ty = self.default_of(ty);
                                    }
                                    self.shown_alone(leaf, ty)
                                }
                                (None, ty) => self.show_ty(ty),
                            });
                        }
                        let at = leaves.first().map_or(at, |leaf| leaf.span.start);
                        self.branches_differ(at, &types, shown);
                    }
                    Set::Elements | Set::InElements | Set::Part => {
                        let lengths: Option<Vec<Count>> = types
                            .iter()
                            .map(|&ty| match self.types().kind(ty) {
                                TyKind::Array { len, .. } => Some(len.clone()),
                                _ => None,
                            })
                            .collect();
                        let tuples = types.iter().zip(members.iter()).all(|(&ty, m)| self.types().fields(ty).is_some() && !m.is_nothing());
                        match lengths.as_ref().and_then(|lengths| lengths.iter().position(|n| n.is(&lengths[0]).no()).map(|i| (i, lengths)))
                        {
                            Some((i, lengths)) => {
                                // (what they are as the elements of a data)
                                let elem = match self.types().kind(types[0]) {
                                    TyKind::Array { elem, .. } => self.default_of(*elem),
                                    _ => TyId::ERROR,
                                };
                                let data = if self.types().is_number(elem) || matches!(self.types().kind(elem), TyKind::Bool) {
                                    format!(", data rows: *[{}][]{} = ...", types.len(), self.show(elem))
                                } else {
                                    " with data".to_string()
                                };
                                let (own, first) = (&lengths[i], &lengths[0]);
                                self.error(
                                    members[i].span.start,
                                    format!("rows of different lengths: this one has {own} elements and the first {first}; give the rows one length, or lay them out as slices{data}"),
                                );
                            }
                            None => {
                                let fix = if numbers {
                                    "write a cast, as in x as T"
                                } else if lengths.is_some() || tuples {
                                    "give the array its type"
                                } else {
                                    "cast one explicitly"
                                };
                                self.error(at, format!("elements have different types: {} ({fix})", type_names(shown)));
                            }
                        }
                    }
                }
                return None;
            }
        };
        // A place of a brand takes no such set, as a member with a type of
        // its own is no value of it: once they have agreed, each is refused
        // there as it is by itself, with its own type
        let refused_there = layout.is_some_and(|want| self.types().brand(want).is_some() && self.is_compound(want))
            && self.types().brand(agreed).is_none()
            && !self.types().untyped(agreed);
        let alone: Option<Vec<Expr>> = refused_there.then(|| members.iter().map(|member| (**member).clone()).collect());
        // Each member meets the type where it stands. Literals alone are
        // still literals: they meet what the set does.
        if !matches!(self.types().written(agreed), TyKind::Lit(_)) {
            let peer = if set == Set::Elements && self.types().is_int(agreed) {
                members.iter().find(|m| matches!(m.ty, Ty::Is(ty) if self.types().same(self.types().base(ty), agreed) || ty == agreed))
            } else {
                None
            };
            let peer = peer.map(|peer| peer.span);
            // (what a member lays out waits for what the set is given to)
            let waits = (set == Set::Branches && types.iter().any(|&ty| self.types().holds_address(ty))) as u32;
            self.agreeing += waits;
            let mut hint: Option<String> = None;
            let mut refused = false;
            // The TypeScript compiler gives no hint where the elements'
            // type has a range that is less than its type: an unsigned
            // type whose elements are all constants, the largest below the
            // type's most. (That is how it finds the element to name: by a
            // type with no range.)
            let most = self.types().int(agreed).filter(|(_, signed)| !signed).map(|(bits, _)| (BigInt::one() << bits) - BigInt::one());
            let ranged = match (&most, peer) {
                (Some(most), Some(_)) => members.iter().all(|member| self.most_of(member).is_some_and(|largest| largest < *most)),
                _ => false,
            };
            for member in members.iter_mut() {
                // (an address of the type agreed on meets nothing yet, but
                // for the place that said the type)
                if member.ty == is(agreed) && self.types().is_pointer(agreed) && layout.is_none() {
                    continue;
                }
                let span = member.span;
                let value = std::mem::replace(&mut **member, Expr::error(span));
                // (the hint names the element that decided the type, where
                // a literal does not fit it)
                let prefix = match (peer, &value.ty) {
                    (Some(peer), Ty::Lit(set @ LitSet::Ints(_))) if !ranged => {
                        let hint = hint.get_or_insert_with(|| {
                            let written =
                                self.ast.exprs.iter().position(|e| e.span == peer).and_then(|e| self.expr_text(ExprId(e as u32), 0));
                            let widen = written.unwrap_or_else(|| "the other element".to_string());
                            format!("array elements must agree (widen {widen} or give this element a type): ")
                        });
                        hint.clone()
                    }
                    _ => String::new(),
                };
                let prefix = prefix.as_str();
                // In what a function gives back, the results are filled in
                // order, whatever a branch's own fields are called. (A
                // brand is a type of its own, which no fields fill.)
                let in_order = set == Set::Branches && layout.is_some() && self.results_in_order && self.types().brand(agreed).is_none();
                let filled = match (&value.ty, in_order) {
                    (Ty::Is(own), true) if !self.named_literal(&value) => match (self.types().fields(*own), self.types().fields(agreed)) {
                        (Some(own), Some(fields)) if own.len() == fields.len() => {
                            Some(fields.of(fields.iter().zip(own).map(|(f, own)| Field { name: own.name.clone(), ty: f.ty }).collect()))
                        }
                        _ => None,
                    },
                    _ => None,
                };
                let to = match filled {
                    Some(fields) => self.program.types.tuple(fields),
                    None => agreed,
                };
                // (each element keeps its own bound in the type agreed on,
                // which is what is said of one that does not fit)
                let own = match (&value.ty, set) {
                    (Ty::Is(ty), Set::Elements) if self.width(agreed).is_some() => Some(self.own_bound(agreed, *ty, &value)),
                    _ => None,
                };
                let around = (std::mem::replace(&mut self.noting_own, true), std::mem::replace(&mut self.no_place, layout.is_none()));
                // (in a data of no written type, a string that is an element
                // waits for the type that the data is given, or for the one
                // of the elements that its array is among)
                let element = self.in_data && set == Set::Elements && layout.is_none();
                let string = (element && matches!(value.kind, ExprKind::Data(_))) as u32;
                if element && string == 0 {
                    self.slices_unmet(&value).into_iter().for_each(|id| self.string_met(id));
                }
                self.placing += string;
                // (said where the member starts, as of a part of a literal)
                let mut value = self.coerce_part(value, to, prefix);
                self.placing -= string;
                (self.noting_own, self.no_place) = around;
                // (each member that does not fit says so)
                if value.is_error() {
                    refused = true;
                    continue;
                }
                if to != agreed {
                    value.ty = is(agreed);
                    self.notes.body.own_types.remove(&span);
                }
                if let (Some(own), None) = (own, value.known()) {
                    value.ty = is(own);
                }
                **member = value;
            }
            self.agreeing -= waits;
            if refused {
                return None;
            }
        }
        for (member, own) in members.iter_mut().zip(alone.into_iter().flatten()) {
            **member = own;
        }
        Some(self.ty_of(agreed))
    }

    // ------------------------------------------------------------- statements

    /// All of a variable, as what an assignment sets.
    pub fn whole(&self, place: Place, ty: TyId) -> Target {
        Target { root: place, first: 0, count: self.types().count(ty) as u32, picked: false }
    }

    /// What an assignment's left side names: a variable, or a part of one,
    /// with its type. `whole` says whether it is the variable itself.
    pub fn target(&mut self, e: ExprId) -> Option<(Target, TyId)> {
        let ast = self.ast;
        let expr = ast.expr(e);
        let at = expr.span.start;
        match &expr.kind {
            ast::ExprKind::Paren(inner) => self.target(*inner),
            ast::ExprKind::Ident(name) => {
                let (place, ty) = self.place(name)?;
                Some((self.whole(place, ty), ty))
            }
            ast::ExprKind::Field { expr: of, name } => {
                if self.part_of_function(*of) {
                    return None;
                }
                let (target, ty) = self.target_or_type(*of)?;
                let ty = self.target_there(target, ty, at, &format!("use .{} on", name.text));
                // (the length of a fixed array is a constant of its type:
                // nothing stores it, so it is no place. Its address is
                // refused as where it is read.)
                if matches!(self.types().kind(ty), TyKind::Array { .. }) {
                    match name.text.as_str() {
                        "len" => {
                            let shown = self.show(ty);
                            self.error(at, format!("cannot assign to .len: the length of {shown} is a constant of its type"));
                            return None;
                        }
                        "ptr" => {
                            self.infer(e);
                            return None;
                        }
                        _ => {}
                    }
                }
                let index = self.slice_part(ty, &name.text);
                match index {
                    Some(index) => self.part_target(target, ty, index),
                    // The length of a fixed array is a constant of its
                    // type, and no place: nothing stores it (issue 865)
                    None if name.text == "len" && matches!(self.types().kind(ty), TyKind::Array { .. }) => {
                        let shown = self.show(ty);
                        self.error(at, format!("cannot assign to .len: the length of {shown} is a constant of its type"));
                        None
                    }
                    None => {
                        let shown = self.show(ty);
                        self.error(at, format!("no field '{}' on type {shown}", name.text));
                        None
                    }
                }
            }
            ast::ExprKind::TupleIndex { expr: of, index } => {
                if self.part_of_function(*of) {
                    return None;
                }
                let (target, ty) = self.target_or_type(*of)?;
                let count = self.types().fields(ty).map(|fields| fields.len());
                match (count, index.text.parse::<usize>()) {
                    (Some(count), Ok(index)) if index < count => self.part_target(target, ty, index),
                    _ => {
                        self.error(at, "invalid tuple index");
                        None
                    }
                }
            }
            ast::ExprKind::Index { expr: of, index } => {
                if self.part_of_function(*of) {
                    return None;
                }
                // (the index is something by itself, whatever is indexed)
                let Some((target, ty)) = self.target_or_type(*of) else {
                    self.index_alone(*index);
                    return None;
                };
                // (what has elements in memory has no type here yet)
                let TyKind::Array { elem, .. } = *self.types().kind(ty) else {
                    if self.index_alone(*index) {
                        let shown = self.show(ty);
                        self.error(at, format!("cannot index type {shown} — indexing requires an array, slice, or pointer type"));
                    }
                    return None;
                };
                let hint = match &self.ast.expr(self.ungrouped(*of)).kind {
                    ast::ExprKind::Ident(name) => match self.scoped(name) {
                        Some((super::check::Named::Local { local, .. }, 0, _)) => self.copy_hint(local),
                        _ => None,
                    },
                    _ => None,
                };
                let Ok(index) = self.constant_index(ty, *index, hint) else {
                    // (the element has its type, whichever it is)
                    self.refused_target = Some(elem);
                    return None;
                };
                match index {
                    Picked::At(index) => self.part_target(target, ty, index),
                    // (any of them is written, or a part of it)
                    Picked::Any => target.map(|target| (Target { picked: true, ..target }, elem)),
                }
            }
            _ => {
                self.unsupported(expr.span, "an assignment to memory");
                None
            }
        }
    }

    /// The target a part is picked of, and its type. A target that was
    /// refused may have its type all the same (`refused_target`): its
    /// parts are still looked at, for what is wrong in them.
    fn target_or_type(&mut self, of: ExprId) -> Option<(Option<Target>, TyId)> {
        let (target, ty) = match self.target(of) {
            Some((target, ty)) => (Some(target), ty),
            None => (None, self.refused_target.take()?),
        };
        (!ty.is_error()).then_some((target, ty))
    }

    /// The part at an index of a target, or only its type where the target
    /// was refused.
    fn part_target(&mut self, target: Option<Target>, ty: TyId, index: usize) -> Option<(Target, TyId)> {
        match target {
            Some(target) => Some(self.sub_target(target, ty, index)),
            None => {
                self.refused_target = Some(match self.types().kind(ty) {
                    TyKind::Tuple(fields) => fields[index].ty,
                    TyKind::Array { elem, .. } => *elem,
                    _ => TyId::ERROR,
                });
                None
            }
        }
    }

    fn sub_target(&self, target: Target, ty: TyId, index: usize) -> (Target, TyId) {
        let (first, count) = self.types().field_registers(ty, index);
        let field = match self.types().kind(ty) {
            TyKind::Tuple(fields) => fields[index].ty,
            TyKind::Array { elem, .. } => *elem,
            TyKind::Slice { .. } if index == 1 => TyId::U32,
            TyKind::Slice { mutable, of } => self.types().many_of(*mutable, *of).unwrap_or(TyId::ERROR),
            _ => TyId::ERROR,
        };
        // (a part of any element is one of what the element is of)
        match target.picked {
            true => (target, field),
            false => (Target { first: target.first + first, count, ..target }, field),
        }
    }

    /// The parts of a pattern, each with the field of the value it takes:
    /// one by name the field of that name, one by position the field at
    /// its place. Says what is wrong with the pattern as a whole.
    fn pattern_fields(&mut self, elems: &[PatternElem], fields: &[Field], shown: &str, at: u32) -> Vec<Option<usize>> {
        let by_position = elems.iter().all(|e| matches!(e, PatternElem::Positional(_)));
        let parts = elems.len();
        let by_name = first_of_name(fields);
        let index_of = |elem: &PatternElem, i: usize| match elem {
            PatternElem::Named { field, .. } => by_name.get(field.text.as_str()).copied(),
            PatternElem::Positional(_) => (i < fields.len()).then_some(i),
        };
        let indexes: Vec<Option<usize>> = elems.iter().enumerate().map(|(i, elem)| index_of(elem, i)).collect();
        if (by_position && parts != fields.len()) || parts > fields.len() {
            let skip = if parts < fields.len() { ": a pattern by position has a part for each field, _ for one it skips" } else { "" };
            self.error(at, format!("tuple has {} fields, but pattern has {parts}{skip}", fields.len()));
            return indexes;
        }
        let mut taken = vec![false; fields.len()];
        for index in indexes.iter().flatten() {
            if std::mem::replace(&mut taken[*index], true) {
                let name = match &fields[*index].name {
                    Some(name) => format!("field '{name}'"),
                    None => format!("field {index}"),
                };
                self.error(at, format!("{name} of {shown} is taken by two parts of the pattern"));
                break;
            }
        }
        indexes
    }

    /// `let (a, b) = v`, `let (x:, y: py) = v`: a variable for each part.
    /// Gives what takes each register of the value, in their order.
    /// `nothing`: the value is none at all, as that of a function with no
    /// result, and has no parts as a `()` has none.
    pub fn let_pattern(&mut self, pattern: &'a ast::Pattern, ty: TyId, nothing: bool, takers: &mut Vec<Taker>) {
        let PatternKind::Tuple(elems) = &pattern.kind else { return };
        let at = pattern.span.start;
        let fields: Option<Fields> = self.types().fields(ty).filter(|_| !nothing).cloned();
        let Some(fields) = fields else {
            if !ty.is_error() {
                let shown = self.show(ty);
                self.error(at, format!("cannot destructure non-tuple type: {shown}"));
            }
            self.refused_pattern(pattern, ty == TyId::UNSURE);
            return;
        };
        let shown = self.show(ty);
        let indexes = self.pattern_fields(elems, &fields, &shown, at);
        // The variables, in the order the pattern names them
        let mut of_field: Vec<Option<Taker>> = fields.iter().map(|_| None).collect();
        let mut nested: Vec<Option<Vec<Taker>>> = fields.iter().map(|_| None).collect();
        for (elem, index) in elems.iter().zip(&indexes) {
            let field = index.map(|i| fields[i].ty);
            match elem {
                PatternElem::Named { field: name, binding } => {
                    if field.is_none() {
                        self.error(at, format!("field '{}' not found in {shown}", name.text));
                    }
                    // (`f: _` takes the field and binds nothing)
                    // (what is wrong with a variable of a pattern by name is said where the pattern starts)
                    self.bind_at = Some(at);
                    let taker = binding.as_ref().and_then(|variable| self.bind_part(variable, field.unwrap_or(TyId::ERROR)));
                    self.bind_at = None;
                    if let (Some(i), Some(taker)) = (*index, taker) {
                        of_field[i].get_or_insert(taker);
                    }
                }
                PatternElem::Positional(inner) => match &inner.kind {
                    PatternKind::Name(name) => {
                        let taker = self.bind_part(name, field.unwrap_or(TyId::ERROR));
                        if let (Some(i), Some(taker)) = (*index, taker) {
                            of_field[i].get_or_insert(taker);
                        }
                    }
                    PatternKind::Discard => {}
                    PatternKind::Tuple(_) => {
                        let mut inside = Vec::new();
                        self.let_pattern(inner, field.unwrap_or(TyId::ERROR), false, &mut inside);
                        if let Some(i) = *index {
                            nested[i].get_or_insert(inside);
                        }
                    }
                },
            }
        }
        for (i, field) in fields.iter().enumerate() {
            match (nested[i].take(), of_field[i].take()) {
                (Some(inside), _) if self.types().fields(field.ty).is_some() => takers.extend(inside),
                (_, Some(taker)) => takers.push(taker),
                _ => takers.push(Taker { count: self.types().count(field.ty) as u32, to: None, widen: None }),
            }
        }
    }

    /// The variables of a pattern whose value is refused, or is one of which
    /// nothing is known (`unsure`): each is known, so that its uses say
    /// nothing more.
    pub fn refused_pattern(&mut self, pattern: &'a ast::Pattern, unsure: bool) {
        let ty = if unsure { TyId::UNSURE } else { TyId::ERROR };
        match &pattern.kind {
            PatternKind::Name(name) => {
                self.bind_part(name, ty);
            }
            PatternKind::Discard => {}
            PatternKind::Tuple(elems) => {
                for elem in elems {
                    match elem {
                        PatternElem::Named { binding, .. } => {
                            if let Some(variable) = binding {
                                self.bind_at = Some(pattern.span.start);
                                self.bind_part(variable, ty);
                                self.bind_at = None;
                            }
                        }
                        PatternElem::Positional(inner) => self.refused_pattern(inner, unsure),
                    }
                }
            }
        }
    }

    /// The variable a part of a `let`'s pattern declares, of its field's type.
    fn bind_part(&mut self, name: &ast::Name, ty: TyId) -> Option<Taker> {
        if name.text == "_" {
            return None;
        }
        let ty = self.program.types.base(ty);
        let local = self.new_local(&name.text, ty, name.span.start);
        self.bind(name, local, false);
        self.assign(local);
        let count = self.types().count(ty) as u32;
        Some(Taker { count, to: Some(Target { root: Place::Local(local), first: 0, count, picked: false }), widen: None })
    }

    /// What a name that a pattern without `let` assigns is, looked up with
    /// nothing said of it.
    fn set_target(&self, name: &ast::Name) -> Option<Target> {
        if let Some(local) = self.variable_named(name) {
            return Some(self.whole(Place::Local(local), self.locals[local.0 as usize].ty));
        }
        match self.lookup_symbol(name)? {
            super::check::Symbol::Global(global) => Some(self.whole(Place::Global(global), self.globals[global.0 as usize].ty)),
            _ => None,
        }
    }

    /// The names a pattern without `let` assigns, with where each is written.
    fn set_names<'p>(pattern: &'p ast::Pattern, out: &mut Vec<&'p ast::Name>) {
        match &pattern.kind {
            PatternKind::Name(name) => out.push(name),
            PatternKind::Discard => {}
            PatternKind::Tuple(elems) => {
                for elem in elems {
                    match elem {
                        PatternElem::Named { binding, .. } => out.extend(binding),
                        PatternElem::Positional(inner) => Self::set_names(inner, out),
                    }
                }
            }
        }
    }

    /// The type a pattern without `let` gives the value it takes apart:
    /// each variable's for the part it takes, where what makes that part
    /// (`sites`) is a literal, whose parts are still to be given their
    /// types. A part that is a value already has its type, and what takes
    /// it apart widens its fields.
    /// The type of a part for a variable that was refused where it was
    /// declared: of that part nothing more is said, so a whole number
    /// takes the first type that holds it.
    fn any_default(&mut self, own: TyId) -> TyId {
        if let TyKind::Lit(LitSet::Ints(values)) = self.types().written(own) {
            let types = self.types();
            let holds = |ty: TyId| values.iter().all(|v| super::consts::int_fits(types, v, ty));
            if let Some(ty) = [TyId::I32, TyId::I64, TyId::U64].into_iter().find(|&ty| holds(ty)) {
                return ty;
            }
        }
        self.default_of(own)
    }

    fn set_type(&mut self, pattern: &ast::Pattern, own: TyId, sites: &[Option<&Expr>]) -> TyId {
        let variable = |checker: &mut Self, name: &ast::Name| -> Option<TyId> {
            if name.text == "_" {
                return None;
            }
            if let Some(found) = checker.lookup_local(name) {
                return Some(checker.locals[found.local.0 as usize].ty);
            }
            match checker.lookup_symbol(name) {
                Some(Symbol::Global(id)) => Some(checker.globals[id.0 as usize].ty),
                _ => None,
            }
        };
        match &pattern.kind {
            PatternKind::Name(name) => match variable(self, name) {
                Some(TyId::ERROR) => self.any_default(own),
                Some(ty) => ty,
                None => self.default_of(own),
            },
            PatternKind::Discard => self.default_of(own),
            PatternKind::Tuple(elems) => {
                let fields: Option<Fields> = self.types().fields(own).cloned();
                let literal = !sites.is_empty() && sites.iter().all(|site| self.tuple_literals(*site).is_some());
                let Some(fields) = fields.filter(|_| literal) else { return self.default_of(own) };
                let mut out = Vec::with_capacity(fields.len());
                let mut by_name: HashMap<&str, &PatternElem> = HashMap::new();
                for elem in elems {
                    if let PatternElem::Named { field, .. } = elem {
                        by_name.entry(field.text.as_str()).or_insert(elem);
                    }
                }
                for (i, f) in fields.iter().enumerate() {
                    let named = f.name.as_ref().and_then(|name| by_name.get(name.as_str()).copied());
                    let part = named.or_else(|| elems.get(i).filter(|e| matches!(e, PatternElem::Positional(_))));
                    let ty = match part {
                        None => self.default_of(f.ty),
                        Some(PatternElem::Named { binding, .. }) => match binding.as_ref().and_then(|name| variable(self, name)) {
                            Some(TyId::ERROR) => self.any_default(f.ty),
                            Some(ty) => ty,
                            None => self.default_of(f.ty),
                        },
                        Some(PatternElem::Positional(inner)) => {
                            let mut parts = Vec::new();
                            for site in sites {
                                self.field_sites(*site, i, f.name.as_deref(), &mut parts);
                            }
                            self.set_type(inner, f.ty, &parts)
                        }
                    };
                    out.push(Field { name: f.name.clone(), ty });
                }
                self.program.types.tuple(fields.of(out))
            }
        }
    }

    /// `(q, r) = v`: each variable is assigned the part it takes.
    pub fn pattern_assign(&mut self, pattern: &'a ast::Pattern, value: ExprId, at: u32, out: &mut Vec<Stmt>) {
        // Each variable is assigned by one part: of two, one would be lost
        let mut names = Vec::new();
        Self::set_names(pattern, &mut names);
        let mut assigned: HashSet<&str> = HashSet::new();
        for name in &names {
            if name.text != "_" && !assigned.insert(name.text.as_str()) {
                self.error(name.span.start, format!("'{}' is assigned by two parts of the pattern", name.text));
            }
        }
        let before = self.diagnostics.len();
        let targets = names.iter().filter_map(|name| self.set_target(name)).collect();
        self.setting_starts(at, targets, false);
        let mut value = self.infer(value);
        self.setting_ends();
        if let Ty::Is(own) = value.ty {
            if self.types().fields(own).is_some() {
                let want = self.set_type(pattern, own, &[Some(&value)]);
                value = match self.follow(value, want, "") {
                    Ok(value) => value,
                    Err(value) => self.defaulted(value, Taken::Nothing),
                };
            }
        }
        let value = self.defaulted(value, Taken::Nothing);
        let refused = self.diagnostics[before..].iter().any(|d| d.severity == crate::diag::Severity::Error) || value.is_error();
        let ty = if refused { TyId::ERROR } else { value.ty() };
        let mut takers = Vec::new();
        self.set_pattern(pattern, ty, value.is_nothing(), &mut takers);
        if !value.is_error() {
            out.push(Stmt::Unpack(takers, value));
        }
    }

    /// What a pattern takes apart where its value is refused: a literal
    /// written by position has as many parts as are written, so a pattern
    /// by position is still held to their number. `value`: what it is.
    pub fn refused_shape(&mut self, value: &Expr, written: ExprId, pattern: &ast::Pattern) -> TyId {
        let ty = value.ty();
        let PatternKind::Tuple(elems) = &pattern.kind else { return ty };
        match super::check::ungrouped(self.ast, written) {
            ast::ExprKind::Tuple(args)
                if args.iter().all(|arg| arg.name.is_none()) && elems.iter().all(|e| matches!(e, PatternElem::Positional(_))) =>
            {
                let fields = args.iter().map(|_| Field { name: None, ty }).collect();
                self.program.types.tuple(Fields::packed(fields))
            }
            _ => ty,
        }
    }

    /// The variable a part of a pattern without `let` assigns, which is
    /// there already, as what takes a field of type `field`.
    fn set_part(&mut self, name: &ast::Name, field: Option<TyId>, pattern_at: u32, named: bool) -> Option<Taker> {
        if name.text == "_" {
            return None;
        }
        let known = self.lookup_local(name).is_some() || self.lookup_symbol(name).is_some();
        if !known {
            let fix = if named { "" } else { " (use 'let' to create a new binding)" };
            let at = if named { pattern_at } else { name.span.start };
            self.error(at, format!("cannot assign to '{}': not defined{fix}", name.text));
            return None;
        }
        let (place, ty) = self.place(name)?;
        let to = self.whole(place, ty);
        match place {
            Place::Local(local) => {
                self.assign(local);
                self.part_assigned(local, to.first, to.count, name.span, None);
            }
            Place::Global(_) => self.sets(&to),
        }
        let field = field?;
        if field.is_error() || ty.is_error() {
            return None;
        }
        let (count, to) = (to.count, Some(to));
        if self.types().same(field, ty) || (!self.is_compound(field) && self.passes(field, ty)) {
            return Some(Taker { count, to, widen: None });
        }
        if !self.is_compound(field) && !self.is_compound(ty) && self.types().widens(field, ty) {
            return Some(Taker { count, to, widen: Some((field, ty)) });
        }
        // (a pointer to an array is a slice of its length)
        if matches!(self.types().kind(ty), TyKind::Slice { .. }) && self.widens_by_parts(field, ty) {
            return Some(Taker { count: 1, to, widen: Some((field, ty)) });
        }
        if self.is_compound(field) && self.passes(field, ty) {
            return Some(Taker { count, to, widen: None });
        }
        let (shown, from) = (self.show(ty), self.show(field));
        self.error(pattern_at, format!("cannot assign to '{}' ({shown}) from a field of type {from}", name.text));
        None
    }

    fn set_pattern(&mut self, pattern: &'a ast::Pattern, ty: TyId, nothing: bool, takers: &mut Vec<Taker>) {
        let at = pattern.span.start;
        let PatternKind::Tuple(elems) = &pattern.kind else { return };
        let fields: Option<Fields> = self.types().fields(ty).filter(|_| !nothing).cloned();
        let Some(fields) = fields else {
            if !ty.is_error() {
                let shown = self.show(ty);
                self.error(at, format!("cannot take apart a value of a type that is no tuple or struct: {shown}"));
            }
            // Only the names the pattern sets are looked at
            for elem in elems {
                match elem {
                    PatternElem::Named { binding, .. } => {
                        if let Some(variable) = binding {
                            self.set_part(variable, None, at, true);
                        }
                    }
                    PatternElem::Positional(inner) => match &inner.kind {
                        PatternKind::Name(name) => {
                            self.set_part(name, None, at, false);
                        }
                        PatternKind::Discard => {}
                        PatternKind::Tuple(_) => self.set_pattern(inner, TyId::ERROR, false, &mut Vec::new()),
                    },
                }
            }
            return;
        };
        let shown = self.show(ty);
        let indexes = self.pattern_fields(elems, &fields, &shown, at);
        let mut of_field: Vec<Option<Taker>> = fields.iter().map(|_| None).collect();
        let mut nested: Vec<Option<Vec<Taker>>> = fields.iter().map(|_| None).collect();
        for (elem, index) in elems.iter().zip(&indexes) {
            let field = index.map(|i| fields[i].ty);
            match elem {
                PatternElem::Named { field: name, binding } => {
                    let taker = binding.as_ref().and_then(|variable| self.set_part(variable, field, at, true));
                    if field.is_none() {
                        self.error(at, format!("field '{}' not found in {shown}", name.text));
                    }
                    if let (Some(i), Some(taker)) = (*index, taker) {
                        of_field[i].get_or_insert(taker);
                    }
                }
                PatternElem::Positional(inner) => match &inner.kind {
                    PatternKind::Name(name) => {
                        let taker = self.set_part(name, field, at, false);
                        if let (Some(i), Some(taker)) = (*index, taker) {
                            of_field[i].get_or_insert(taker);
                        }
                    }
                    PatternKind::Discard => {}
                    PatternKind::Tuple(_) => {
                        let mut inside = Vec::new();
                        self.set_pattern(inner, field.unwrap_or(TyId::ERROR), false, &mut inside);
                        if let Some(i) = *index {
                            nested[i].get_or_insert(inside);
                        }
                    }
                },
            }
        }
        for (i, field) in fields.iter().enumerate() {
            match (nested[i].take(), of_field[i].take()) {
                (Some(inside), _) if self.types().fields(field.ty).is_some() => takers.extend(inside),
                (_, Some(taker)) => takers.push(taker),
                _ => takers.push(Taker { count: self.types().count(field.ty) as u32, to: None, widen: None }),
            }
        }
    }

    /// The value a function gives back. Several results are filled by
    /// position, whatever the value's own fields are called; a literal
    /// with names gives them by name.
    pub fn returned(&mut self, value: ExprId) -> Expr {
        let result = self.result;
        let several = self.funcs.get(self.cx.id.0 as usize).is_some_and(|f| f.several);
        // (a `none` takes the type of the results, as it does of one)
        if !several || result.is_error() || self.written_none(value).is_some() {
            return self.check_to(value, result, "");
        }
        let before = std::mem::replace(&mut self.results_in_order, true);
        let value = self.infer_with(value, Some(result));
        self.results_in_order = before;
        self.give_back(value, result)
    }

    fn give_back(&mut self, mut value: Expr, result: TyId) -> Expr {
        if value.is_error() {
            return value;
        }
        let span = value.span;
        // A choice gives each of its branches back
        if let (ExprKind::If { .. }, &Ty::Is(have)) = (&value.kind, &value.ty) {
            if self.types().fields(have).is_some_and(|f| Some(f.len()) == self.types().fields(result).map(|fields| fields.len())) {
                let ExprKind::If { mut branches, mut otherwise, arrives } = value.kind else { unreachable!() };
                if !self.choice_fits(&branches, &otherwise, have, result, span.start, "") {
                    return Expr::error(span);
                }
                let (mut refused, mut unsure) = (false, false);
                for block in branches.iter_mut().map(|(_, block)| block).chain(otherwise.iter_mut()) {
                    if let Some(value) = block.value.take() {
                        // (said where the branch's value starts, as of a
                        // part of a literal)
                        let around = std::mem::replace(&mut self.part_of_literal, true);
                        let value = self.give_back(*value, result);
                        self.part_of_literal = around;
                        (refused, unsure) = (refused | value.is_error(), unsure | value.unsure());
                        block.value = Some(Box::new(value));
                    }
                }
                if refused {
                    return Expr::unknown_if(unsure, span);
                }
                return Expr { kind: ExprKind::If { branches, otherwise, arrives }, ty: is(result), span };
            }
        }
        if self.named_literal(&value) {
            return self.coerce(value, result, "");
        }
        // By position: the value's fields fill the results in order,
        // whatever they are called
        let Some(fields) = self.types().fields(result).cloned() else { return self.coerce(value, result, "") };
        let own: Option<Vec<Field>> = match &value.ty {
            Ty::Is(have) => self.types().fields(*have).filter(|own| own.len() == fields.len()).map(|fields| fields.to_vec()),
            Ty::Lit(_) => None,
        };
        let Some(own) = own else { return self.coerce(value, result, "") };
        let filled = fields.of(fields.iter().zip(own).map(|(f, own)| Field { name: own.name, ty: f.ty }).collect());
        let filled = self.program.types.tuple(filled);
        value = self.coerce(value, filled, "");
        if !value.is_error() {
            value.ty = is(result);
        }
        value
    }
}

/// Whether a value is a variable or a part of one.
fn in_variable(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Local(..) => true,
        ExprKind::Part { of, .. } => in_variable(of),
        _ => false,
    }
}

/// Whether an address is one that nothing runs for: a variable, data, a
/// field's offset from one, or a constant element's from data.
fn stands(address: &Expr) -> bool {
    /// An address in data that is a constant of the module
    fn fixed(address: &Expr) -> bool {
        match &address.kind {
            ExprKind::Data(_) => true,
            ExprKind::Offset { base, .. } => fixed(base),
            ExprKind::Move { base, index, .. } => index.number().is_some() && fixed(base),
            _ => false,
        }
    }
    match &address.kind {
        ExprKind::Local(..) | ExprKind::Global(..) | ExprKind::Data(_) => true,
        ExprKind::Part { of, .. } | ExprKind::Offset { base: of, .. } => stands(of),
        ExprKind::Move { .. } => fixed(address),
        _ => false,
    }
}

/// Whether what is reached starts at a global: its value, a part of it, or
/// what an address it holds points to.
fn from_global(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Global(..) => true,
        ExprKind::Part { of, .. }
        | ExprKind::Offset { base: of, .. }
        | ExprKind::Move { base: of, .. }
        | ExprKind::At { address: of, .. } => from_global(of),
        _ => false,
    }
}

/// Whether an expression is a variable or a part of one: nothing is
/// computed to reach it.
pub(super) fn is_place(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Local(..) | ExprKind::Global(..) => true,
        ExprKind::Part { of, .. } => is_place(of),
        _ => false,
    }
}

/// Where the first field of each name is among the fields.
fn first_of_name(fields: &[Field]) -> HashMap<&str, usize> {
    let mut by_name = HashMap::with_capacity(fields.len());
    for (i, field) in fields.iter().enumerate() {
        if let Some(name) = &field.name {
            by_name.entry(name.as_str()).or_insert(i);
        }
    }
    by_name
}
