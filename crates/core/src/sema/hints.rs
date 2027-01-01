//! What an error adds where the source nearly says what it asks for: why a
//! proof that was made is no more, and what to write (reference, Ranged
//! Integers: Narrowing, How long it lasts).
//!
//! Nothing here proves anything. A proof asks the facts of the values that
//! the registers hold now (`proof.rs`); a hint asks the same facts of the
//! values they held before. For that each value made by a write remembers
//! the value it took the place of and where the write is (`Made`), and
//! each fact which comparison said it (`Fact`). Where a proof fails, and
//! holds with an earlier value in the place of a present one, the error
//! says what was compared and what was written since.
//!
//! A place that no comparison narrows (a signed variable, a global, a place
//! in memory read where a range is wanted) has no fact that a proof may
//! use. A comparison of one is kept as a fact about a value that stands
//! for it and that no proof reads, so that the error can say why the
//! comparison did not help.

use std::collections::{HashMap, HashSet, VecDeque};

use super::check::Checker;
use super::count::Count;
use super::expr::ungrouped_span;
use super::flow::{Facts, Flow, Stand, Value};
use super::hir::{Capture, DataId, Expr, ExprKind, GlobalId, LocalId, Ty};
use super::sums::{Compares, Side, Sum};
use super::types::{TyId, TyKind};
use crate::span::Span;
use crate::syntax::ast::{self, ExprId, StmtKind};

/// How a value came to be where another was.
#[derive(Clone, Copy, Debug)]
pub enum Made {
    /// A write: what was held before, the register written (none: memory),
    /// and what writes it
    Written { before: Value, place: Option<(LocalId, u32)>, by: Cause },
    /// Two paths met, each with its own value
    Joined(Value, Value),
}

/// What makes the writes that are being said, for an error to say.
#[derive(Clone, Copy, Debug)]
pub enum Cause {
    /// No statement of the function: what was before is forgotten
    Nothing,
    /// A part of a literal, stored into its cell: no error puts what it
    /// finds down to that
    Part,
    /// The statement that starts there
    Stmt(u32),
    /// The loop that starts there, in a later pass
    Loop(u32),
}

/// What a comparison said, by what it is kept under in the facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fact {
    Most(Value),
    Least(Value),
    Order(u32),
    /// The count of a fill or a copy that ran, shown as its range
    Filled(Value),
}

/// One side of a comparison as an error shows it: its text, or the length
/// of what the text is.
#[derive(Clone, Copy, Debug)]
pub struct Shown {
    pub span: Span,
    pub len: bool,
}

impl Shown {
    pub fn of(span: Span) -> Shown {
        Shown { span, len: false }
    }
}

/// A comparison of what is narrowed.
struct Compared {
    /// What it said that the value is at most, or at least
    number: Count,
    low: Shown,
    high: Shown,
    /// The last value made before its first side was read
    since: Value,
}

/// A comparison of a place that it does not narrow.
struct Place {
    comparison: ExprId,
    /// Whether a `let` before its statement can hold the place: none where
    /// the statement has no such place; else whether the comparison is the
    /// first thing the statement runs
    stated: Option<bool>,
    /// How many calls were checked before it
    calls: u32,
}

/// A write of a variable that a `let` gave ranges, or of a part of it.
struct PartWrite {
    first: u32,
    count: u32,
    text: Span,
    /// The type of the value written, where it has one
    ty: Option<TyId>,
}

/// The ranges that a `let` with no type gave the registers of its variable.
struct Initial {
    most: Vec<Option<Count>>,
    writes: Vec<PartWrite>,
}

/// An error that a range of a `let` would have lifted: what ended the
/// range is said when all the variable's writes are known.
struct Pending {
    error: usize,
    said: usize,
    local: LocalId,
    register: u32,
    text: Span,
}

/// A place of the module that takes its type from its value.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Placed {
    Global(GlobalId),
    Data(DataId),
}

/// What the hints of one function keep.
#[derive(Default)]
pub struct Hints {
    /// The comparisons that said a fact, in the order checked
    compared: HashMap<Fact, Vec<Compared>>,
    /// What stands for a signed place, by the value it holds
    signed: HashMap<Value, Stand>,
    /// And for a global or a part of one, by its text
    globals: HashMap<(GlobalId, String), Stand>,
    /// How many places have something that stands for them
    stands: usize,
    places: HashMap<String, Vec<Place>>,
    /// The comparisons of the statement being checked that a `let` before
    /// it can hold a side of
    stated: HashMap<ExprId, bool>,
    /// The comparison being checked
    comparison: Option<ExprId>,
    /// The last value made before its first side was read
    pub since: Value,
    calls: u32,
    /// What memory became by a call, which may write it
    by_call: HashSet<Value>,
    initial: HashMap<LocalId, Initial>,
    pending: Vec<Pending>,
    /// The type with its ranges of the literal that a `let` with no type
    /// holds the address of
    ranged: HashMap<LocalId, TyId>,
    /// The values that an assignment gave a register, each with the
    /// values that its writes made: what the register held before is in
    /// the history of those
    gave: HashMap<Value, Vec<Value>>,
    /// Of a range that may be none, by where it starts: what ended the
    /// comparison that proved it
    ranges: HashMap<u32, String>,
    /// The variables whose type is that of what their `let` gives them
    pub placed: HashSet<LocalId>,
    /// How many assignments to a place in memory were checked
    pub stores: u32,
}

impl Hints {
    /// A comparison said a fact, with the number it said of a value.
    pub fn said(&mut self, fact: Fact, number: Count, low: Shown, high: Shown) {
        self.compared.entry(fact).or_default().push(Compared { number, low, high, since: self.since });
    }

    /// The comparison for an error to name that a fact ended with a write:
    /// one before the write (a later one is of another variable, which
    /// holds the same value still) that said enough and is known where the
    /// error is, and of several the one that said most.
    fn ended_by(&self, fact: Fact, write: Value, enough: impl Fn(&Count) -> bool) -> Option<&Compared> {
        let said = self.compared.get(&fact)?.iter().filter(|said| said.since < write && enough(&said.number));
        match fact {
            Fact::Most(_) => said.rev().min_by_key(|said| said.number.known()),
            Fact::Least(_) => said.rev().min_by_key(|said| std::cmp::Reverse(said.number.known())),
            Fact::Order(_) | Fact::Filled(_) => said.last(),
        }
    }

    /// An assignment gave a register the value `holds`, in the place of
    /// the value that its write had made.
    pub fn gave(&mut self, holds: Value, made: Value) {
        self.gave.entry(holds).or_default().push(made);
    }

    /// The comparison being checked.
    pub fn comparing(&mut self, comparison: ExprId) {
        self.comparison = Some(comparison);
    }

    /// A call was checked, after which memory is `memory`.
    pub fn called(&mut self, memory: Option<Value>) {
        self.calls += 1;
        self.by_call.extend(memory);
    }

    /// A global is assigned: what was compared of it is no more.
    pub fn global_written(&mut self, global: GlobalId) {
        self.globals.retain(|(id, _), _| *id != global);
    }

    pub fn holds_ranged(&mut self, local: LocalId, ranged: TyId) {
        self.ranged.insert(local, ranged);
    }

    /// A `let` with no type gave its variable these ranges.
    pub fn let_ranges(&mut self, local: LocalId, most: Vec<Option<Count>>) {
        if most.iter().any(Option::is_some) {
            self.initial.insert(local, Initial { most, writes: Vec::new() });
        }
    }

    /// Registers of a variable are assigned a value of a type.
    pub fn assigned(&mut self, local: LocalId, first: u32, count: u32, text: Span, ty: Option<TyId>) {
        if let Some(initial) = self.initial.get_mut(&local) {
            initial.writes.push(PartWrite { first, count, text, ty });
        }
    }
}

/// Whether a text is one operand as it is: a name, or a path of names.
fn is_path(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
}

/// Whether a text is a name: a part of a tuple has a number and none.
fn is_name(text: &str) -> bool {
    is_path(text) && !text.starts_with(|c: char| c.is_ascii_digit())
}

/// A text as an operand: in parentheses where it is more than a path.
pub fn as_operand(text: &str) -> String {
    if is_path(text) {
        return text.to_string();
    }
    if text.starts_with('(') && text.ends_with(')') {
        let mut depth = 0;
        for (i, c) in text.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 && i < text.len() - 1 {
                        return format!("({text})");
                    }
                }
                _ => {}
            }
        }
        return text.to_string();
    }
    format!("({text})")
}

impl<'a> Checker<'a> {
    // ------------------------------------------------------- what was made

    /// A register or memory holds a new value in the place of another.
    pub(super) fn made_by_write(&self, made: Value, before: Value, place: Option<(LocalId, u32)>) {
        if !matches!(self.cause, Cause::Nothing) {
            self.history.borrow_mut().insert(made, Made::Written { before, place, by: self.cause });
        }
    }

    /// The value held where two paths meet that hold two.
    pub(super) fn joined_value(&self, a: Value, b: Value) -> Value {
        let made = self.make();
        self.history.borrow_mut().insert(made, Made::Joined(a, b));
        made
    }

    /// What a value was before the writes since, the nearest first, each
    /// with the write that came first after it where that is known.
    fn earlier(&self, value: Value) -> Vec<(Value, Option<Value>)> {
        const MOST: usize = 24;
        let history = self.history.borrow();
        let mut out: Vec<(Value, Option<Value>)> = Vec::new();
        let mut queue = VecDeque::from([value]);
        let mut seen = HashSet::new();
        while let Some(value) = queue.pop_front() {
            if out.len() >= MOST {
                break;
            }
            if !seen.insert(value) {
                continue;
            }
            match history.get(&value) {
                Some(Made::Written { before, by, .. }) => {
                    out.push((*before, (!matches!(by, Cause::Part)).then_some(value)));
                    queue.push_back(*before);
                }
                Some(Made::Joined(a, b)) => {
                    for held in [*a, *b] {
                        out.push((held, None));
                        queue.push_back(held);
                    }
                }
                None => {}
            }
            // (a value that an assignment gave a register: what the
            // register held before the assignment)
            for made in self.hints.gave.get(&value).into_iter().flatten() {
                if let Some(Made::Written { before, .. }) = history.get(made) {
                    out.push((*before, Some(*made)));
                    queue.push_back(*before);
                }
            }
        }
        // (a value that came through a join unwritten was written on the
        // other path: the first write after it is the one known of it)
        // (and one that was given back to its register by an assignment
        // was written first by that one)
        for i in 0..out.len() {
            out[i].1 = out.iter().filter(|(held, _)| *held == out[i].0).filter_map(|(_, write)| *write).min();
        }
        out
    }

    /// The same of a value read from memory: what was read there when
    /// memory was what it was before, or where its address was what it
    /// was before.
    fn earlier_read(&self, value: Value) -> Vec<(Value, Option<Value>)> {
        let Some((address, memory)) = self.sums.read_from(value) else { return Vec::new() };
        let mut memories = vec![(memory, None)];
        memories.extend(self.earlier(memory));
        let mut addresses = vec![(address, None)];
        if let Ok(id) = address {
            let sum = self.value_sum(id);
            for held in sum.values() {
                for (before, write) in self.earlier(held) {
                    if let Some(id) = sum.replaced(held, before).and_then(|sum| self.sums.id(&sum)) {
                        addresses.push((Ok(id), write));
                    }
                }
            }
        }
        let mut out = Vec::new();
        for (i, &(address, moved)) in addresses.iter().enumerate() {
            for (j, &(memory, written)) in memories.iter().enumerate() {
                if i + j > 0 {
                    if let Some(read) = self.sums.read_as(value, address, memory) {
                        out.push((read, moved.into_iter().chain(written).min()));
                    }
                }
            }
        }
        out
    }

    /// The same of the length of a view: what it was when the length it is
    /// worked out from was what that was before.
    fn earlier_view(&self, value: Value) -> Vec<(Value, Option<Value>)> {
        let Some((len, from, to)) = self.sums.viewed(value) else { return Vec::new() };
        let sum = self.value_sum(len);
        let mut out = Vec::new();
        for held in sum.values() {
            for (before, write) in self.earlier(held).into_iter().chain(self.earlier_read(held)) {
                let len = sum.replaced(held, before).and_then(|sum| self.sums.id(&sum));
                if let Some(view) = len.and_then(|len| self.sums.view_as(len, from.clone(), to.clone())) {
                    out.push((view, write));
                }
            }
        }
        out
    }

    // ---------------------------------------------- a proof that was made

    /// The fact that says, as it is, that `low` is at most `high`, or less
    /// where `strict`.
    fn said_of(&self, facts: &Facts, low: &Side, high: &Side, strict: bool) -> Option<Fact> {
        match (low.id, high.id) {
            (Some(a), Some(b)) => {
                let pair = self.sums.pair(a, b)?;
                facts.order(pair).filter(|less| *less || !strict).map(|_| Fact::Order(pair))
            }
            (Some(a), None) => {
                let n = high.number.as_ref()?;
                let below = |most: Option<Count>| most.is_some_and(|most| most.ordered(n, strict).may());
                if below(facts.most(a)) {
                    return Some(Fact::Most(a));
                }
                below(facts.most_proven(a)).then_some(Fact::Filled(a))
            }
            (None, Some(b)) => {
                let (least, n) = (facts.least(b), low.number.as_ref()?);
                (n.ordered(&least, strict).may() && least.any().may()).then_some(Fact::Least(b))
            }
            (None, None) => None,
        }
    }

    /// What an error adds where `low` is not known to be at most `high`
    /// (below it where `strict`) and a comparison said so of what they
    /// were before a write: what was compared, and what was written since.
    /// `used`: what the proof is for, an index or a range.
    pub(super) fn ended_hint(&self, low: &Side, high: &Side, strict: bool, used: &str) -> String {
        let hint = self.ended_hint_as(low, high, strict, used);
        if !hint.is_empty() {
            return hint;
        }
        // (a sum that an assignment gave a register: what the register
        // held before the assignment, in the place of the whole sum)
        let before = |side: &Side| {
            let history = self.history.borrow();
            let gave = self.hints.gave.get(&side.id?)?;
            let held = gave.iter().find_map(|made| match history.get(made) {
                Some(Made::Written { before, .. }) => Some(*before),
                _ => None,
            })?;
            Some(Side { number: None, sum: Sum::value(held), id: Some(held), typed: None })
        };
        if let Some(low) = before(low) {
            let hint = self.ended_hint_as(&low, high, strict, used);
            if !hint.is_empty() {
                return hint;
            }
        }
        match before(high) {
            Some(high) => self.ended_hint_as(low, &high, strict, used),
            None => String::new(),
        }
    }

    /// A range starts at `at`: where nothing proves it (`tested`), what
    /// ended a comparison that did is kept, for an error that a value
    /// which may be none is no value of a place to say (`none_hint`).
    pub(super) fn range_noted(&mut self, tested: bool, start: Option<Side>, end: Option<Side>, len: Option<Side>, at: u32) {
        self.hints.ranges.remove(&at);
        if !tested {
            return;
        }
        let sides = [start.or_else(|| Some(Side::of_number(0))), end, len];
        let sides: Vec<Side> = sides.into_iter().flatten().collect();
        let ended = sides.windows(2).map(|pair| self.ended_hint(&pair[0], &pair[1], false, "range")).find(|hint| !hint.is_empty());
        if let Some(hint) = ended {
            self.hints.ranges.insert(at, hint);
        }
    }

    /// What an error adds where a value that is read at `at` may be none:
    /// what ended the comparison that would prove a range, or why one with
    /// `none` said nothing of it.
    pub(super) fn none_hint(&self, at: u32) -> String {
        self.hints.ranges.get(&at).cloned().unwrap_or_else(|| self.asked_hint(at))
    }

    fn ended_hint_as(&self, low: &Side, high: &Side, strict: bool, used: &str) -> String {
        let Some(state) = &self.state else { return String::new() };
        let mut values: Vec<Value> = low.sum.values().chain(high.sum.values()).collect();
        values.sort_unstable();
        values.dedup();
        if values.is_empty() || values.len() > 3 {
            return String::new();
        }
        // What each value may stand for: itself, or what it was before
        let was: Vec<Vec<(Value, Option<Value>)>> = values
            .iter()
            .map(|&value| {
                let mut was = vec![(value, None)];
                was.extend(self.earlier(value));
                was.extend(self.earlier_read(value));
                was.extend(self.earlier_view(value));
                was
            })
            .collect();
        let mut choice = vec![0usize; values.len()];
        loop {
            // (the next choice: the nearest first)
            let mut at = 0;
            loop {
                if at == choice.len() {
                    return String::new();
                }
                choice[at] += 1;
                if choice[at] < was[at].len() {
                    break;
                }
                choice[at] = 0;
                at += 1;
            }
            let (mut low, mut high) = (low.sum.clone(), high.sum.clone());
            let mut writes = Vec::new();
            let mut whole = true;
            for (i, &value) in values.iter().enumerate() {
                let (before, write) = was[i][choice[i]];
                if choice[i] == 0 {
                    continue;
                }
                match (low.replaced(value, before), high.replaced(value, before)) {
                    (Some(a), Some(b)) => (low, high) = (a, b),
                    _ => whole = false,
                }
                writes.extend(write);
            }
            if !whole {
                continue;
            }
            let (low, high) = (self.side_of(low), self.side_of(high));
            let Some(fact) = self.said_of(&state.facts, &low, &high, strict) else { continue };
            let Some(&write) = writes.iter().min() else { continue };
            // (what is said by a comparison in a branch is not known after it)
            let less = u64::from(strict);
            let enough = |number: &Count| match fact {
                Fact::Most(a) => {
                    state.facts.most(a).is_some_and(|most| most.at_most(number).may())
                        && high.number.as_ref().is_some_and(|n| number.plus(less).at_most(n).may())
                }
                Fact::Least(b) => {
                    number.at_most(state.facts.least(b)).may() && low.number.as_ref().is_some_and(|n| n.plus(less).at_most(number).may())
                }
                Fact::Order(_) | Fact::Filled(_) => true,
            };
            let Some(&Compared { low: a, high: b, .. }) = self.hints.ended_by(fact, write, enough) else { continue };
            let Some(how) = self.write_shown(write) else { continue };
            let shown = |shown: &Shown| format!("{}{}", shown.span.text(self.source), if shown.len { ".len" } else { "" });
            if matches!(fact, Fact::Filled(_)) {
                let what = if used == "index" { "the index" } else { "the bounds" };
                return format!(". The fill or copy of '{}' limited its count, but {how}: compare {what} before this {used}", shown(&a));
            }
            return format!(". '{}' and '{}' were compared, but {how}: compare them again before this {used}", shown(&a), shown(&b));
        }
    }

    /// The write that made a value, as an error says it.
    fn write_shown(&self, made: Value) -> Option<String> {
        let Some(Made::Written { place, by, .. }) = self.history.borrow().get(&made).copied() else { return None };
        let (at, looped) = match by {
            Cause::Stmt(at) => (at, false),
            Cause::Loop(at) => (at, true),
            Cause::Nothing | Cause::Part => return None,
        };
        let (line, _) = self.sources.line_col(at);
        Some(match (place, looped) {
            (None, true) => format!("the loop on line {line} may write what is in memory"),
            (None, false) => format!("what is on line {line} may write what is in memory"),
            (Some((local, register)), true) => format!("the loop on line {line} assigns '{}'", self.register_path(local, register)),
            (Some((local, register)), false) => {
                let mut path = self.register_path(local, register);
                // (the address of a slice, assigned by itself)
                if self.source[at as usize..].strip_prefix(&path).is_some_and(|rest| rest.starts_with(".ptr")) {
                    path.push_str(".ptr");
                }
                format!("'{path}' is assigned on line {line}")
            }
        })
    }

    /// The first write since a register held `before`, where it holds
    /// `now`: none where that is not known.
    pub(super) fn written_since(&self, now: Value, before: Value) -> Option<String> {
        let earlier = self.earlier(now);
        let (_, write) = earlier.iter().find(|(held, _)| *held == before)?;
        self.write_shown((*write)?)
    }

    /// A register of a variable as it is written: `t.0`, `s.len`, `c.at`.
    fn register_path(&self, local: LocalId, register: u32) -> String {
        let local = &self.locals[local.0 as usize];
        let mut path = local.name.clone();
        let (mut ty, mut register) = (local.ty, register);
        loop {
            match self.types().held(ty) {
                // (the address of a slice is the slice, as it is said)
                TyKind::Slice { .. } => {
                    if register != 0 {
                        path.push_str(".len");
                    }
                    return path;
                }
                TyKind::Tuple(fields) => {
                    let Some(index) = (0..fields.len()).find(|&i| {
                        let (first, count) = self.types().field_registers(ty, i);
                        first <= register && register < first + count
                    }) else {
                        return path;
                    };
                    match &fields[index].name {
                        Some(name) => path.push_str(&format!(".{name}")),
                        None => path.push_str(&format!(".{index}")),
                    }
                    register -= self.types().field_registers(ty, index).0;
                    ty = fields[index].ty;
                }
                TyKind::Array { elem, .. } => {
                    let each = (self.types().count(*elem) as u32).max(1);
                    path.push_str(&format!("[{}]", register / each));
                    register %= each;
                    ty = *elem;
                }
                _ => return path,
            }
        }
    }

    // ------------------------------------- a place that nothing narrows

    /// The root of a read of a global or of a part of one.
    pub(super) fn global_read(value: &Expr) -> Option<GlobalId> {
        match &value.kind {
            ExprKind::Global(id, _) => Some(*id),
            ExprKind::Part { of, .. } => Self::global_read(of),
            _ => None,
        }
    }

    /// A place as it is written, without the parentheses around it.
    fn place_text(&self, span: Span) -> String {
        ungrouped_span(self.source, span).text(self.source).to_string()
    }

    /// What stands for a place that a comparison does not narrow: a signed
    /// one, or a global. None for any other value.
    fn stand_in(&mut self, value: &Expr) -> Option<Stand> {
        let Ty::Is(ty) = value.ty else { return None };
        let (_, signed) = self.types().int(ty)?;
        let next = Stand::nth(self.hints.stands);
        let stand = if let Some(global) = Self::global_read(value) {
            let text = self.place_text(value.span);
            *self.hints.globals.entry((global, text)).or_insert(next)
        } else if signed {
            let held = self.signed_read(value)?;
            *self.hints.signed.entry(held).or_insert(next)
        } else {
            return None;
        };
        self.hints.stands += usize::from(stand == next);
        Some(stand)
    }

    /// The value read from a signed place: a variable, a part of one, or
    /// a place in memory.
    fn signed_read(&mut self, value: &Expr) -> Option<Value> {
        match value.kind {
            ExprKind::At { .. } => self.sum(value)?.one_value().map(|(held, _)| held),
            _ => self.value_read(value),
        }
    }

    /// A side of a comparison: the sum it is, or a place that the
    /// comparison does not narrow.
    pub(super) fn compared_side(&mut self, value: &Expr) -> Option<Compares> {
        match self.stand_in(value) {
            Some(stand) => {
                let (typed, signed) = match value.ty {
                    Ty::Is(ty) => (self.most_of_type(ty), self.width(ty).is_none()),
                    Ty::Lit(_) => (None, true),
                };
                Some(Compares::Place { stand, typed, signed })
            }
            None => self.side(value).map(Compares::Value),
        }
    }

    /// A comparison said that one side is at most the other, or less where
    /// `strict`, and one of them is a place that it does not narrow. Of
    /// that place nothing is known but what its type promises: what was
    /// said of it before may be so no more, as a call may have set it. So a
    /// value below one is below what the type lets it be, one above it is
    /// above the least that is, and what is said of the place is for an
    /// error to say.
    pub(super) fn learn_place(&mut self, flow: &mut Flow, low: &Compares, high: &Compares, strict: bool, shown: (Shown, Shown)) {
        let less = u64::from(strict);
        // (what is above a number that is not below 0 is above 0)
        if let (Compares::Place { signed: false, .. }, Compares::Value(Side { id: Some(high), .. })) = (low, high) {
            flow.facts.at_least(*high, Count::from(less));
        }
        let most = match high {
            Compares::Value(high) => self.most(high),
            Compares::Place { typed, .. } => typed.clone(),
        };
        let Some(most) = most else { return };
        match low {
            Compares::Value(low) => {
                if let Some(id) = low.id {
                    flow.facts.at_most(id, most.less(less));
                }
            }
            Compares::Place { stand, .. } => {
                flow.facts.compared_at_most(*stand, most.less(less));
                // (nothing is below 0)
                if Count::from(less).at_most(most).may() {
                    self.place_bounded(shown.0);
                }
            }
        }
    }

    /// A value that a comparison bounds from above is read from memory,
    /// which the comparison does not narrow.
    pub(super) fn read_bounded(&mut self, side: &Side, shown: Shown) {
        if side.id.is_some_and(|id| self.sums.read_from(id).is_some()) {
            self.place_bounded(shown);
        }
    }

    /// A comparison bounds a place from above that it does not narrow: it
    /// is one of those the function makes of the place.
    fn place_bounded(&mut self, shown: Shown) {
        let Some(comparison) = self.hints.comparison else { return };
        let text = self.place_text(shown.span);
        let stated = self.hints.stated.get(&comparison).copied();
        let calls = self.hints.calls;
        let places = self.hints.places.entry(text).or_default();
        if !places.iter().any(|place| place.comparison == comparison) {
            places.push(Place { comparison, stated, calls });
        }
    }

    /// A statement begins: the comparisons of its `assert`, its `when` or
    /// its `if` that a `let` before it can hold a side of are those up to
    /// its first call or `if`, with whether each is the first thing the
    /// statement runs.
    pub(super) fn statement_states(&mut self, kind: &StmtKind) {
        self.hints.stated.clear();
        let ast = self.ast;
        let first_condition = |value: ExprId| match &ast.expr(self.ungrouped(value)).kind {
            ast::ExprKind::If { branches, .. } => match branches.first().map(|branch| &branch.cond) {
                Some(ast::Cond::Expr(cond)) => Some(*cond),
                _ => None,
            },
            _ => None,
        };
        let start = match kind {
            StmtKind::Assert(cond) => Some(*cond),
            StmtKind::Return { when: Some(when), .. }
            | StmtKind::Break { when: Some(when), .. }
            | StmtKind::Continue { when: Some(when), .. } => Some(*when),
            StmtKind::Expr(value) | StmtKind::Let { value: Some(value), .. } | StmtKind::Return { value: Some(value), when: None } => {
                first_condition(*value)
            }
            _ => None,
        };
        if let Some(start) = start {
            let mut found = Vec::new();
            self.stated_in(start, &mut found);
            self.hints.stated = found.into_iter().enumerate().map(|(i, comparison)| (comparison, i == 0)).collect();
        }
    }

    /// Gathers the comparisons of a condition; false from the first that
    /// runs a call or an `if` on.
    fn stated_in(&self, cond: ExprId, found: &mut Vec<ExprId>) -> bool {
        let id = self.ungrouped(cond);
        match &self.ast.expr(id).kind {
            ast::ExprKind::Unary { op: ast::UnOp::Not, operand } => self.stated_in(*operand, found),
            ast::ExprKind::Binary { op: ast::BinOp::And | ast::BinOp::Or, lhs, rhs } => {
                self.stated_in(*lhs, found) && self.stated_in(*rhs, found)
            }
            _ => {
                found.push(id);
                let text = self.ast.expr(id).span.text(self.source);
                // (a call or an `if` in it: by its text, which has `(`
                // after a name, or the word)
                !runs(text)
            }
        }
    }

    /// Why a comparison before it did not make a value one below `needed`:
    /// it is a place that no comparison narrows. Empty where there was no
    /// such comparison, or the place may have been written since.
    fn compared_hint(&mut self, value: &Expr, needed: Count) -> String {
        let Ty::Is(ty) = value.ty else { return String::new() };
        let Some((bits, signed)) = self.types().int(ty) else { return String::new() };
        let text = self.place_text(value.span);
        let global = Self::global_read(value);
        // (a place that was compared by another name is not named)
        if !self.hints.places.contains_key(&text) {
            return String::new();
        }
        let said = if matches!(value.kind, ExprKind::At { .. }) {
            let id = if signed { self.signed_read(value) } else { self.side(value).and_then(|side| side.id) };
            let signed_most = |facts: &Facts, read| facts.compared(*self.hints.signed.get(&read)?);
            id.and_then(|id| if signed { self.most_read(id, signed_most) } else { self.most_read(id, Facts::most) })
        } else if global.is_some() || signed {
            let stand = self.stand_in(value);
            stand.and_then(|stand| self.state.as_ref()?.facts.compared(stand))
        } else {
            None
        };
        if !said.is_some_and(|most| most.below(needed).may()) {
            return String::new();
        }
        let named = is_path(&text) && !text.contains('.');
        let shown = if named { format!("'{text}'") } else { text.clone() };
        if signed {
            let to = format!("u{bits}");
            let copy =
                self.copy_of_place(value, &text, &format!("{text} as {to}"), matches!(value.kind, ExprKind::At { .. }) || global.is_some());
            let of = self.show(ty);
            return format!(
                ": a comparison doesn't narrow {shown}, of type {of}: only an unsigned number has a range: cast it to a {to} before the comparison{copy}, and compare that with a {to}"
            );
        }
        let why = if global.is_some() && named {
            format!("{shown}, a global, since a call could change it")
        } else if global.is_some() {
            format!("{shown}, part of a global, since a call could change it")
        } else {
            let what = if text.ends_with(']') { "an element" } else { "a field" };
            format!("{shown}, {what} in memory, since a call or a write through a pointer could change it")
        };
        let copy = self.copy_of_place(value, &text, &text, true);
        format!(": a comparison doesn't narrow {why}: copy it to a local before the comparison{copy}, and compare that")
    }

    /// What a comparison said that a value read from memory is at most, or
    /// what was read there before the calls since: that a call could change
    /// it is what the error says.
    fn most_read(&self, read: Value, most: impl Fn(&Facts, Value) -> Option<Count>) -> Option<Count> {
        let facts = &self.state.as_ref()?.facts;
        if let Some(most) = most(facts, read) {
            return Some(most);
        }
        let (address, memory) = self.sums.read_from(read)?;
        let history = self.history.borrow();
        let mut seen = HashSet::from([memory]);
        let mut todo = vec![memory];
        while let Some(memory) = todo.pop() {
            if let Some(most) = self.sums.read_as(read, address, memory).and_then(|read| most(facts, read)) {
                return Some(most);
            }
            match history.get(&memory) {
                Some(Made::Written { before, .. }) if self.hints.by_call.contains(&memory) => {
                    todo.extend(seen.insert(*before).then_some(*before))
                }
                Some(Made::Joined(a, b)) => todo.extend([*a, *b].into_iter().filter(|held| seen.insert(*held))),
                _ => {}
            }
        }
        None
    }

    /// The `let` to write before the comparison of a place, in
    /// parentheses. Empty where it may not fit: the function compares the
    /// place elsewhere too, a call since may have changed it, or a `let`
    /// has no place before the comparison. Its name is one the function
    /// has nowhere.
    fn copy_of_place(&self, value: &Expr, key: &str, written: &str, called: bool) -> String {
        let Some([place]) = self.hints.places.get(key).map(Vec::as_slice) else { return String::new() };
        let fits = match place.stated {
            Some(first) => first || !written.contains('['),
            None => false,
        };
        if !fits || written.contains('\n') || (called && place.calls != self.hints.calls) {
            return String::new();
        }
        let names = self.names_written();
        let free = |name: &str| {
            !names.contains(name)
                && self.scoped(self.here(name)).is_none()
                && self.lookup_symbol(self.here(name)).is_none()
                && !is_builtin(name)
        };
        let field = match &value.kind {
            ExprKind::At { .. } | ExprKind::Part { .. } => key.rsplit_once('.').map(|(_, field)| field).filter(|field| is_name(field)),
            _ => None,
        };
        let mut local =
            field.into_iter().chain(["i", "at", "copy"]).find(|name| free(name)).map_or_else(|| "copy2".to_string(), str::to_string);
        let mut n = 3;
        while !free(&local) {
            local = format!("copy{n}");
            n += 1;
        }
        format!(" (let {local} = {written})")
    }

    /// Every name the function being checked writes, with those of the
    /// functions around it and in it: what a new variable may not be
    /// called. The name of a field after its `.` is none of them.
    fn names_written(&self) -> HashSet<&'a str> {
        let text = self.whole.text(self.source);
        let bytes = text.as_bytes();
        let mut names = HashSet::new();
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if b.is_ascii_alphabetic() || b == b'_' {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                if start == 0 || bytes[start - 1] != b'.' {
                    names.insert(&text[start..i]);
                }
            } else {
                i += 1;
            }
        }
        names
    }

    // ---------------------------------------- a place of the plain type

    /// The place that an expression reads a part of, a `let`, a global or a
    /// data that wrote no type, with the type its value had, its ranges and
    /// all, and that part's.
    fn ranged_part<'e>(&self, value: &'e Expr) -> Option<(&'e Expr, TyId, TyId)> {
        let whole = |ranged: Option<&TyId>| ranged.map(|&ty| (value, ty, ty));
        match &value.kind {
            ExprKind::Local(local, _) => whole(self.hints.ranged.get(local)),
            ExprKind::Global(global, _) => whole(self.placed_ranged.get(&Placed::Global(*global))),
            ExprKind::Data(data) => whole(self.placed_ranged.get(&Placed::Data(*data))),
            ExprKind::At { address, offset, .. } => {
                let (place, ranged, ty) = self.ranged_part(address)?;
                let leaves = self.types().layout(ty);
                let leaf = leaves.iter().find(|(at, _)| *at == u64::from(*offset))?;
                Some((place, ranged, leaf.1))
            }
            // (an element of the literal, whichever the index picks)
            ExprKind::Move { base, .. } => {
                let (place, ranged, ty) = self.ranged_part(base)?;
                match self.types().kind(ty) {
                    TyKind::Array { elem, .. } => Some((place, ranged, *elem)),
                    _ => Some((place, ranged, ty)),
                }
            }
            ExprKind::Part { of, index } => {
                let (place, ranged, ty) = self.ranged_part(of)?;
                match self.types().kind(ty) {
                    TyKind::Tuple(fields) => Some((place, ranged, fields.get(*index as usize)?.ty)),
                    TyKind::Array { elem, .. } => Some((place, ranged, *elem)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// A place whose value had the range, and whose type was not written.
    fn place_hint(&mut self, value: &Expr, needed: Count) -> String {
        let Some((place, ranged, part)) = self.ranged_part(value) else { return String::new() };
        if !self.types().bound(part).is_some_and(|bound| bound.at_most(needed).may()) {
            return String::new();
        }
        let written = match *self.types().kind(place.ty()) {
            TyKind::Pointer { mutable, .. } => self.program.types.pointer(mutable, ranged),
            _ => ranged,
        };
        let name = place.span.text(self.source);
        format!(": '{name}' has the plain type of its value; to keep the range, write its type, {name}: {}", self.show(written))
    }

    /// Why a value isn't known to be below `needed`, where the source
    /// nearly says it is, and what to write instead.
    pub(super) fn range_hint(&mut self, value: &Expr, needed: Count) -> String {
        let compared = self.compared_hint(value, needed.clone());
        if compared.is_empty() {
            self.place_hint(value, needed)
        } else {
            compared
        }
    }

    // --------------------------------------------- the range of a `let`

    /// Registers of a variable are assigned a value of a type, for the
    /// function that declares it: a nested one writes what it captured.
    pub(super) fn part_assigned(&mut self, local: LocalId, first: u32, count: u32, text: Span, ty: Option<TyId>) {
        let captured = |captures: &[Capture], local| captures.iter().find(|c| c.local == local).map(|c| c.outer);
        let Some(mut local) = captured(&self.cx.captures, local) else {
            return self.hints.assigned(local, first, count, text, ty);
        };
        for outer in self.outer.iter_mut().rev() {
            match captured(&outer.cx.captures, local) {
                Some(theirs) => local = theirs,
                None => return outer.hints.assigned(local, first, count, text, ty),
            }
        }
    }

    /// An error was reported, the last, that a value below `needed` would
    /// not have had: where the value is a variable that its `let` gave
    /// such a range, what ended the range is said once every write of the
    /// variable is known.
    pub(super) fn range_ended(&mut self, value: &Expr, needed: Count) {
        let Some((local, register)) = self.register_read(value) else { return };
        let Some(initial) = self.hints.initial.get(&local) else { return };
        let Some(Some(most)) = initial.most.get(register as usize) else { return };
        let Some(error) = self.diagnostics.len().checked_sub(1) else { return };
        if most.below(needed).may() {
            let said = self.diagnostics[error].message.len();
            self.hints.pending.push(Pending { error, said, local, register, text: value.span });
        }
    }

    /// The type of a variable with one of its registers given a range.
    fn with_range(&mut self, ty: TyId, register: u32, bound: Count) -> Option<TyId> {
        match self.types().kind(ty).clone() {
            TyKind::Tuple(mut fields) => {
                let index = (0..fields.len()).find(|&i| {
                    let (first, count) = self.types().field_registers(ty, i);
                    first <= register && register < first + count
                })?;
                let (first, _) = self.types().field_registers(ty, index);
                fields[index].ty = self.with_range(fields[index].ty, register - first, bound)?;
                Some(self.program.types.tuple(fields))
            }
            TyKind::Array { len, elem } => {
                let each = (self.types().count(elem) as u32).max(1);
                let elem = self.with_range(elem, register % each, bound)?;
                Some(self.program.types.array(len, elem))
            }
            _ => {
                self.width(ty)?;
                let base = self.types().base(ty);
                Some(self.program.types.ranged(base, bound))
            }
        }
    }

    /// The type of the registers `first..first + count` of a type.
    fn registers_type(&self, ty: TyId, first: u32, count: u32) -> Option<TyId> {
        if first == 0 && count == self.types().count(ty) as u32 {
            return Some(ty);
        }
        match self.types().kind(ty) {
            TyKind::Tuple(fields) => (0..fields.len()).find_map(|i| {
                let (at, of) = self.types().field_registers(ty, i);
                (at <= first && first + count <= at + of).then(|| self.registers_type(fields[i].ty, first - at, count)).flatten()
            }),
            TyKind::Array { elem, .. } => {
                let each = (self.types().count(*elem) as u32).max(1);
                (first % each + count <= each).then(|| self.registers_type(*elem, first % each, count)).flatten()
            }
            _ => None,
        }
    }

    /// The type of the number that one register of a type holds.
    fn register_type(&self, ty: TyId, register: u32) -> Option<TyId> {
        match self.types().kind(ty) {
            TyKind::Tuple(fields) => (0..fields.len()).find_map(|i| {
                let (at, of) = self.types().field_registers(ty, i);
                (at <= register && register < at + of).then(|| self.register_type(fields[i].ty, register - at)).flatten()
            }),
            TyKind::Array { elem, .. } => self.register_type(*elem, register % (self.types().count(*elem) as u32).max(1)),
            _ => Some(ty),
        }
    }

    /// Whether a value of one type is a value of another, register by
    /// register: each is at most what the other takes.
    fn fits_registers(&self, from: TyId, to: TyId) -> bool {
        let (mut have, mut want) = (Vec::new(), Vec::new());
        self.register_mosts(from, &mut have);
        self.register_mosts(to, &mut want);
        have.len() == want.len()
            && have.iter().zip(&want).all(|(have, want)| match (have, want) {
                (_, None) => true,
                (Some(have), Some(want)) => have.at_most(want).may(),
                (None, Some(_)) => false,
            })
    }

    /// The most each register of a value of a type can be, where its type
    /// says so.
    fn register_mosts(&self, ty: TyId, out: &mut Vec<Option<Count>>) {
        match self.types().kind(ty) {
            TyKind::Tuple(fields) => {
                for field in fields {
                    self.register_mosts(field.ty, out);
                }
            }
            TyKind::Array { len, elem } => {
                for _ in 0..len.laid() {
                    self.register_mosts(*elem, out);
                }
            }
            _ => {
                let count = self.types().count(ty) as usize;
                let most = if count == 1 { self.most_of_type(ty).filter(|_| self.types().bound(ty).is_some()) } else { None };
                out.resize(out.len() + count, most);
            }
        }
    }

    /// The function is checked: says which assignment ended the range a
    /// part of a variable started with. Where every value the variable is
    /// given fits its type with that range, that type is what to write.
    pub(super) fn finish_range_hints(&mut self) {
        let pending = std::mem::take(&mut self.hints.pending);
        for Pending { error, said, local, register, text } in pending {
            // (an error that a look took back is no more)
            if self.diagnostics.get(error).is_none_or(|d| d.message.len() != said) {
                continue;
            }
            let Some(initial) = self.hints.initial.get(&local) else { continue };
            let Some(Some(most)) = initial.most.get(register as usize).cloned() else { continue };
            let writes: Vec<(u32, u32, Span, Option<TyId>)> = initial.writes.iter().map(|w| (w.first, w.count, w.text, w.ty)).collect();
            let declared = self.locals[local.0 as usize].ty;
            let name = self.locals[local.0 as usize].name.clone();
            let Some(ranged) = self.with_range(declared, register, most.plus(1u64)) else { continue };
            let fits = writes.iter().all(|&(first, count, _, ty)| {
                let part = self.registers_type(ranged, first, count);
                matches!((part, ty), (Some(part), Some(ty)) if self.fits_registers(ty, part))
            });
            let ended =
                writes.iter().find(|&&(first, count, ..)| first <= register && register < first + count).map_or(text, |write| write.2);
            let ended = ended.text(self.source);
            let hint = if fits {
                format!(": assigning '{ended}' ends its initial range: write let {name}: {} = ... to keep it", self.show(ranged))
            } else {
                let Some(part) = self.register_type(ranged, register) else { continue };
                format!(
                    ": assigning '{ended}' ends its initial range, {}: a let with that range in its type keeps it, and is assigned only values in it",
                    self.show(part)
                )
            };
            self.diagnostics[error].message.push_str(&hint);
        }
    }

    // ------------------------------------------------- what to write instead

    /// A shift of a literal by a count known only at run time, given to an
    /// integer type that holds the literal: the literal takes its default
    /// type, and writing its type says the one meant.
    pub(super) fn shift_hint(&self, written: ExprId, have: TyId, want: TyId) -> Option<String> {
        if self.types().int(have).is_none() || self.types().int(want).is_none() || self.types().bound(want).is_some() {
            return None;
        }
        let ast::ExprKind::Binary { op: op @ (ast::BinOp::Shl | ast::BinOp::Shr), lhs, rhs } = &self.ast.expr(self.ungrouped(written)).kind
        else {
            return None;
        };
        let left = self.ast.expr(self.ungrouped(*lhs));
        let ast::ExprKind::Int { negative, radix, digits } = &left.kind else { return None };
        let number = num_bigint::BigInt::parse_bytes(digits.as_bytes(), *radix)?;
        let number = if *negative { -number } else { number };
        let (least, most) = self.types().int_range(want)?;
        if number < num_bigint::BigInt::from(least) || number > num_bigint::BigInt::from(most) {
            return None;
        }
        let value = left.span.text(self.source);
        let right = self.ast.expr(*rhs).span.text(self.source);
        let starts = value.strip_prefix('-').unwrap_or(value).starts_with(|c: char| c.is_ascii_digit());
        starts.then(|| format!(": type the literal, ({value}:{}) {} {right}", self.show(want), op.text()))
    }

    /// `(K1 + x) - K2` that would fit as `(K1 - K2) + x`: a range bounds a
    /// value from above only, so the subtraction drops it, and the
    /// constant part written first keeps it.
    pub(super) fn constant_first_hint(&mut self, value: &Expr, want: TyId) -> Option<String> {
        // (the numbers it works out are known ones)
        let limit = self.most_of_type(want).map_or_else(|| self.width(want).map(|width| (width - 1) as u64), |most| most.known())?;
        let ExprKind::Binary(ast::BinOp::Sub, sum, taken) = &value.kind else { return None };
        let k2 = self.side_number(taken)?;
        let ExprKind::Binary(ast::BinOp::Add, a, b) = &sum.kind else { return None };
        for (constant, operand) in [(a, b), (b, a)] {
            let Some(k1) = self.side_number(constant) else { continue };
            let Ty::Is(ty) = operand.ty else { continue };
            // (the range of the other operand: its type's, or what is
            // known of the value it reads)
            let known = self.side(operand).and_then(|side| self.most(&side)).map(|most| most.plus(1u64));
            let Some(bound) = Count::least_of(self.types().bound(ty).into_iter().chain(known)).and_then(|bound| bound.known()) else {
                continue;
            };
            if u128::from(bound) >= self.width(ty).unwrap_or(0) {
                continue;
            }
            if k1 < k2 {
                continue;
            }
            // (the sum written has to fit what it is for, its range too)
            let k = k1 - k2;
            if k + bound - 1 > limit {
                return None;
            }
            let text = operand.span.text(self.source);
            let hex = constant.span.text(self.source).to_ascii_lowercase().starts_with("0x");
            let shown = if hex { format!("0x{k:x}") } else { k.to_string() };
            let rest = if text.len() <= 40 && !text.contains('\n') { as_operand(text) } else { "the rest".to_string() };
            return Some(format!(
                ": a range bounds a value from above only, so '-' drops it; write the constant part first, {shown} + {rest}"
            ));
        }
        None
    }

    /// The number a constant operand is.
    fn side_number(&self, value: &Expr) -> Option<u64> {
        use num_traits::ToPrimitive;
        match value.known() {
            Some((super::consts::Const::Int(n), _)) => n.to_u64(),
            _ => match &value.ty {
                Ty::Lit(set) => match set.single() {
                    Some(super::consts::Const::Int(n)) => n.to_u64(),
                    _ => None,
                },
                Ty::Is(_) => None,
            },
        }
    }
}

/// Whether a text runs a call or an `if`: a name before `(`, or the word.
fn runs(text: &str) -> bool {
    let bytes = text.as_bytes();
    let word = |i: usize| bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_';
    for i in 0..bytes.len() {
        if bytes[i] == b'(' && i > 0 && word(i - 1) {
            return true;
        }
        if bytes[i..].starts_with(b"if") && (i == 0 || !word(i - 1)) && (i + 2 == bytes.len() || !word(i + 2)) {
            return true;
        }
    }
    false
}

/// The names of the functions the language has.
fn is_builtin(name: &str) -> bool {
    name == "sizeof" || super::hir::Builtin::named(name).is_some_and(|builtin| builtin != super::hir::Builtin::View)
}
