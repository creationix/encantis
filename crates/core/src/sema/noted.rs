//! What the checker notes of the expressions it checks, each by where it is
//! written, to ask it later: where the literal around one gets its type, and
//! where the registers of a function are counted (`size`).
//!
//! A body has notes of its own, made new for it (`begin_function`): one that
//! is checked again, as the instances of a generic are, finds nothing of the
//! time before. The notes of the constants of a module stay, as a function
//! that names a def, its own module's or another's, counts the def's value.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use num_bigint::BigInt;

use super::check::{Checker, Stored};
use super::count::Count;
use super::hir::DataId;
use super::size::Seen;
use super::types::TyId;
use crate::span::Span;
use crate::syntax::ast::ExprId;

#[derive(Default)]
pub(super) struct Noted {
    /// The type of the variable each `x:` of a literal names, by where it is
    pub shorthand: HashMap<u32, TyId>,
    /// The type each branch of an `if` had before the branches agreed,
    /// by where it is: said where an `if` among the branches of another
    /// does not agree with them
    pub branch_types: HashMap<Span, TyId>,
    /// The values of assignments that are written to memory as bytes
    pub stores: HashMap<ExprId, Stored>,
    /// How many times each `[v; count]` repeats, by its count
    pub repeat_times: HashMap<ExprId, Count>,
    /// The types of the constants of the literals a function lays out in
    /// memory, which are bytes of its data and no part of its typed tree
    pub laid_types: HashMap<Span, TyId>,
    /// The ranged type an array literal gave an element that is a number
    /// with no type, by where the number is
    pub met_first: HashMap<Span, TyId>,
    /// The numbers that the literals given for a type parameter may be,
    /// where they alone decide it, by where each of them is. (The numbers
    /// are kept once for all the literals of one parameter: a table of
    /// many numbers is as many literals.)
    pub given_alone: HashMap<Span, Rc<[BigInt]>>,
    /// The type of its own that a member of a set had, or a part of one,
    /// before it was given the one that the set agreed on, by where it is
    pub own_types: HashMap<Span, TyId>,
    /// The type that each part of a literal had before it was given to its
    /// place in the literal, by where the literal is
    pub part_types: HashMap<(u32, u32), Vec<Option<TyId>>>,
    /// The lengths read of a fill of a constant number, which is not
    /// written: the fill counts for nothing
    pub measured: HashSet<ExprId>,
    /// The literal laid out for each expression, by where it is written
    pub cells: HashMap<(u32, u32, bool, u32), DataId>,
    /// The arrays written `mut` inside the value of a data, each by where
    /// what follows the `mut` is: a cell of its own beside an address
    pub written_mut: HashMap<Span, ExprId>,
    /// The parts of constants that are refused where they are: a value
    /// that holds one is not said to be no constant too
    pub refused: Vec<Span>,
    /// The nested functions refused their names, by where each name is
    /// (what has the name already, and where that is declared)
    pub refused_nested: HashMap<u32, Option<(&'static str, Option<u32>)>>,
}

/// The notes of the constants of modules, among those of the bodies.
const MODULE: u32 = 0;

/// The notes of the body being checked, and those of the constants of the
/// modules checked so far.
pub(super) struct Notes {
    pub body: Noted,
    pub module: Noted,
    /// What each expression was inferred to be, and in which body. (One
    /// table for all of them: there is a note of each expression.)
    seen: Vec<Option<(u32, Seen)>>,
    /// How many bodies were checked, of all modules
    bodies: u32,
    /// The body being checked: its number, and where it is written
    number: u32,
    whole: Span,
}

impl Notes {
    pub fn new(exprs: usize) -> Notes {
        Notes {
            body: Noted::default(),
            module: Noted::default(),
            seen: vec![None; exprs],
            bodies: 0,
            number: MODULE,
            whole: Span::new(0, 0),
        }
    }

    /// The constants of a module are checked next, from the first that a
    /// type or a signature names on: what is noted of them goes with what
    /// was of those of the modules before it.
    pub fn constants_begin(&mut self) {
        self.body = std::mem::take(&mut self.module);
        self.number = MODULE;
    }

    /// The module's constants are checked: what was noted of them stays.
    pub fn constants_end(&mut self) {
        self.module = std::mem::take(&mut self.body);
    }

    /// Another body is checked, which is written at `whole`.
    pub fn begin(&mut self, whole: Span) {
        self.body = Noted::default();
        self.bodies += 1;
        self.number = self.bodies;
        self.whole = whole;
    }

    /// The notes of what is written at a place: in the body being checked,
    /// or in a constant of the module.
    fn of(&mut self, span: Span) -> &mut Noted {
        let inside = self.number == MODULE || self.whole.start <= span.start && span.end <= self.whole.end;
        if inside {
            &mut self.body
        } else {
            &mut self.module
        }
    }

    pub fn cells(&mut self, span: Span) -> &mut HashMap<(u32, u32, bool, u32), DataId> {
        &mut self.of(span).cells
    }

    pub fn see(&mut self, id: ExprId, seen: Seen) {
        if let Some(note) = self.seen.get_mut(id.0 as usize) {
            *note = Some((self.number, seen));
        }
    }

    pub fn seen(&self, id: ExprId) -> Option<Seen> {
        let (body, seen) = (*self.seen.get(id.0 as usize)?)?;
        (body == self.number || body == MODULE).then_some(seen)
    }
}

impl Checker<'_> {
    /// What is noted in the body being checked, or of a constant that it
    /// names.
    pub fn noted<T>(&self, note: impl Fn(&Noted) -> Option<T>) -> Option<T> {
        note(&self.notes.body).or_else(|| note(&self.notes.module))
    }
}
