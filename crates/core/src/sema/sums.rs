//! A number as a sum: values with constant factors and one constant, in
//! the 32-bit arithmetic of wasm, which wraps (reference, Ranged Integers:
//! Two values). `n - 1 - 1` and `n + 1 - 3` are one sum, `n` less 2.
//!
//! A value is what a register holds (`sema/flow.rs` numbers them), or what
//! is read from a place in memory as memory is then: a store or a call
//! makes memory another, so what is read after it is another value. A sum
//! of more than one value has a number of its own, by which facts know it;
//! a sum that is one value is that value. So a variable that a `let` gives
//! a sum holds that sum, and what is known of either is known of both.
//!
//! Each read of an expression says when it is (`When`), and its value is
//! what was there then. So the sum of an expression is the same one
//! whenever it is asked for, also after a later part of the expression
//! has written what an earlier one read.
//!
//! Two sums of the same values and constant are equal whatever the values
//! are, wrapped or not. That one is less than another is never told from
//! the sums alone: `sema/proof.rs` has those rules.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use num_traits::ToPrimitive;

use super::amount::{Amount, Ends, Side as Number, Step, Unknown};
use super::check::Checker;
use super::consts::Const;
use super::count::Count;
use super::flow::{Stand, Value, When};
use super::hir::{Conversion, DataId, Expr, ExprKind, GlobalId, Ty};
use super::types::{TyId, TyKind};
use crate::syntax::ast::BinOp;

/// The most values a sum is of. A variable given a sum of others given
/// sums could otherwise read ever more of them (`Checker::sum_of_two`).
const MOST_VALUES: usize = 32;

/// Values, each with its factor.
type Terms = Vec<(Value, u32)>;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Sum {
    /// Each value with its factor, which is not 0: by the value's number
    terms: Terms,
    constant: u32,
}

impl Sum {
    pub fn number(n: u32) -> Sum {
        Sum { terms: Vec::new(), constant: n }
    }

    pub fn value(value: Value) -> Sum {
        Sum { terms: vec![(value, 1)], constant: 0 }
    }

    /// The number it is, where it has no values.
    pub fn as_number(&self) -> Option<u32> {
        self.terms.is_empty().then_some(self.constant)
    }

    /// The one value it is, where it is that.
    fn as_value(&self) -> Option<Value> {
        match self.terms[..] {
            [(value, 1)] if self.constant == 0 => Some(value),
            _ => None,
        }
    }

    /// The one value it is, more by a constant: `v + 3` is `v` and 3.
    pub fn one_value(&self) -> Option<(Value, u32)> {
        match self.terms[..] {
            [(value, 1)] => Some((value, self.constant)),
            _ => None,
        }
    }

    /// Each value with how many times it is counted, and the constant.
    pub fn parts(&self) -> (&[(Value, u32)], u32) {
        (&self.terms, self.constant)
    }

    /// Its values.
    pub fn values(&self) -> impl Iterator<Item = Value> + '_ {
        self.terms.iter().map(|&(value, _)| value)
    }

    /// The sum with a number in the place of a value.
    pub fn with_number(&self, value: Value, n: u32) -> Option<Sum> {
        match self.terms.iter().find(|(held, _)| *held == value) {
            Some(&(_, factor)) => self.add(&Sum::number(n), factor)?.add(&Sum::value(value), factor.wrapping_neg()),
            None => Some(self.clone()),
        }
    }

    /// The sum with one value in the place of another.
    pub fn replaced(&self, value: Value, with: Value) -> Option<Sum> {
        match self.terms.iter().find(|(held, _)| *held == value) {
            Some(&(_, factor)) => self.add(&Sum::value(with), factor)?.add(&Sum::value(value), factor.wrapping_neg()),
            None => Some(self.clone()),
        }
    }

    /// `self + other * factor`. None where it is of too many values.
    pub fn add(&self, other: &Sum, factor: u32) -> Option<Sum> {
        let mut terms = Vec::with_capacity(self.terms.len() + other.terms.len());
        let (mut a, mut b) = (self.terms.iter().peekable(), other.terms.iter().peekable());
        loop {
            let next = match (a.peek(), b.peek()) {
                (Some(&&(x, n)), Some(&&(y, m))) if x == y => {
                    a.next();
                    b.next();
                    (x, n.wrapping_add(m.wrapping_mul(factor)))
                }
                (Some(&&(x, n)), Some(&&(y, _))) if x < y => {
                    a.next();
                    (x, n)
                }
                (Some(&&(x, n)), None) => {
                    a.next();
                    (x, n)
                }
                (_, Some(&&(y, m))) => {
                    b.next();
                    (y, m.wrapping_mul(factor))
                }
                (None, None) => break,
            };
            if next.1 != 0 {
                terms.push(next);
            }
        }
        (terms.len() <= MOST_VALUES).then(|| Sum { terms, constant: self.constant.wrapping_add(other.constant.wrapping_mul(factor)) })
    }
}

/// A place in memory that a value is read from, as memory is then.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Read {
    /// The address, as a sum's number or a number
    address: Result<Value, u32>,
    /// What is read there: a type says how many bytes
    ty: TyId,
    memory: Value,
}

/// The values that an open value is computed from, where it may be no
/// others.
type Computed = Option<Rc<HashSet<Value>>>;

/// Where `Sums::alike` looks.
enum Near<'s> {
    /// Every sum
    Any,
    /// Those that have a value which each instance has otherwise
    Moving,
    /// These
    Of(Vec<&'s [Value]>),
}

/// The sums of a function and of those nested in it, and what their values
/// are by their types. A value has one number in all of them, so what is said
/// here of one is so wherever it is held.
#[derive(Default)]
pub struct Sums {
    /// The number of each sum of more than one value
    ids: HashMap<Sum, Value>,
    of: HashMap<Value, Sum>,
    reads: HashMap<Read, Value>,
    read_of: HashMap<Value, Read>,
    /// The value of a register of a global while nothing assigns one and
    /// nothing is called, which may: by what the globals and memory were
    globals: HashMap<(GlobalId, u32, Value, Value), Value>,
    data: HashMap<DataId, Value>,
    /// The length of a view: by the number of the length it is worked out
    /// from, and the sizes of the elements there and here
    views: HashMap<(Value, Count, Count), Value>,
    view_of: HashMap<Value, (Value, Count, Count)>,
    /// The number of each pair of sums that a comparison was of
    pairs: HashMap<(Value, Value), u32>,
    /// (the sums of each pair, by its number)
    pair_of: Vec<(Value, Value)>,
    /// The same by the lower one, and by the higher one
    above: HashMap<Value, Vec<(Value, u32)>>,
    below: HashMap<Value, Vec<(Value, u32)>>,
    /// The number that a value is which was made for one: the value a
    /// variable holds that a `let` or an assignment gave a constant, and
    /// the length of a slice so given that is a number. A proof reads it
    /// (`at_most`), and no type does
    given: HashMap<Value, Count>,
    amounts: Amounts,
    /// The values that are another in each instance and of which nothing is
    /// known, `v[n]` or the length of a view of elements of a type
    /// parameter: a question about one is answered `Some`. Each with the
    /// values it is computed from, where it may be no others, `x * n`. (Of
    /// those the open ones and the numbers that each instance has otherwise
    /// are left out: each says for itself that it is one.)
    open: HashMap<Value, Computed>,
    /// The product of two sums one of which is open, by their numbers, and
    /// what two come to that are of too many values: the one and the other
    /// so many times
    products: HashMap<[Value; 2], Value>,
    large: HashMap<(Value, Value, u32), Value>,
    /// The number that a value is, and the most that it is for some number,
    /// where no more is known of it than that there is one
    numbers: Unknown<(Value, Asked)>,
    /// The registers that a `let` or an assignment gave a value, each with
    /// that value: a register that holds another holds one that a write of
    /// it made. It says which, and nothing of the number
    gave: HashSet<(u32, Value)>,
    /// What each value is part of: the sums with a number that have it, by
    /// how many times they do, and the values that are read at the address
    /// it is
    within: BTreeMap<(Value, u32), Vec<Value>>,
    /// The sums with a number that are of the same values, each by its
    /// constant
    apart: HashMap<Terms, Vec<(u32, Value)>>,
    read_at: HashMap<Value, Vec<Value>>,
    /// The sums with a number that have a value which each instance has
    /// otherwise, and the values read at the address that such a sum is. Two
    /// sums may be one for some number only where one of them has such a
    /// value (`near`), so a sum that has none is asked of these alone: what
    /// a plain variable is read for does not grow with the function
    moving: BTreeSet<Value>,
    moving_reads: BTreeSet<Value>,
    /// What stands for an optional's being there, by the optional
    pub(super) present: super::optionals::Presence,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Asked {
    Number,
    /// The most, which is this at least
    Most(Count),
}

/// In the check of a generic's declaration: the value that stands in a sum
/// for each number that each instance has otherwise.
#[derive(Default)]
struct Amounts {
    values: HashMap<Amount, Value>,
    of: HashMap<Value, Amount>,
}

impl Amounts {
    fn value(&self, amount: &Amount) -> Option<Value> {
        self.values.get(amount).copied()
    }

    fn of(&self, value: Value) -> Option<Amount> {
        self.of.get(&value).cloned()
    }

    fn has(&self, value: Value) -> bool {
        self.of.contains_key(&value)
    }

    fn is_empty(&self) -> bool {
        self.of.is_empty()
    }

    fn add(&mut self, amount: &Amount, value: Value) {
        self.values.insert(amount.clone(), value);
        self.of.insert(value, amount.clone());
    }
}

impl Sums {
    /// The number of a pair of sums, low then high: none where no
    /// comparison was of it.
    pub fn pair(&self, low: Value, high: Value) -> Option<u32> {
        self.pairs.get(&(low, high)).copied()
    }

    /// The sums of a pair, low then high.
    pub fn pair_of(&self, pair: u32) -> Option<(Value, Value)> {
        self.pair_of.get(pair as usize).copied()
    }

    /// Whether a value is another in each instance, or a number is: only
    /// then is anything so for some number alone.
    pub fn has_open(&self) -> bool {
        !(self.amounts.is_empty() && self.open.is_empty())
    }

    pub fn pair_made(&mut self, low: Value, high: Value) -> u32 {
        let next = self.pairs.len() as u32;
        let pair = *self.pairs.entry((low, high)).or_insert(next);
        if pair == next {
            self.pair_of.push((low, high));
            self.above.entry(low).or_default().push((high, pair));
            self.below.entry(high).or_default().push((low, pair));
        }
        pair
    }

    /// The number of a sum that has values, where it has one: a sum of
    /// more than one value that nothing has asked of has none.
    pub fn id(&self, sum: &Sum) -> Option<Value> {
        match sum.as_value() {
            Some(value) => Some(value),
            None => self.ids.get(sum).copied(),
        }
    }

    /// Where a value was read from memory, as a sum's number or a number,
    /// and what memory was then: none for a value that was not read from
    /// memory.
    pub fn read_from(&self, value: Value) -> Option<(Result<Value, u32>, Value)> {
        self.read_of.get(&value).map(|read| (read.address, read.memory))
    }

    /// What was read as a value was, at another address or when memory
    /// was another.
    pub fn read_as(&self, value: Value, address: Result<Value, u32>, memory: Value) -> Option<Value> {
        let read = self.read_of.get(&value)?;
        self.reads.get(&Read { address, ty: read.ty, memory }).copied()
    }

    /// A value is a number: one that was made for it, which a variable
    /// given a constant holds.
    pub fn is_number(&mut self, value: Value, n: Count) {
        self.given.insert(value, n);
    }

    /// A sum of more than one value has this number from here on.
    pub fn is_sum(&mut self, id: Value, sum: &Sum) {
        self.ids.insert(sum.clone(), id);
        self.of.insert(id, sum.clone());
        for &term in &sum.terms {
            self.within.entry(term).or_default().push(id);
        }
        self.apart.entry(sum.terms.clone()).or_default().push((sum.constant, id));
        if self.moves(sum) {
            self.moving.insert(id);
        }
    }

    /// A value is what is read as a type at an address while memory is what
    /// it is.
    fn is_read(&mut self, value: Value, read: Read) {
        if let Ok(address) = read.address {
            self.read_at.entry(address).or_default().push(value);
            if self.moves(&self.sum_of(address)) {
                self.moving_reads.insert(value);
            }
        }
        self.read_of.insert(value, read.clone());
        self.reads.insert(read, value);
    }

    /// Whether a sum has a value that each instance has otherwise.
    fn moves(&self, sum: &Sum) -> bool {
        sum.values().any(|value| self.amounts.has(value) || self.open.contains_key(&value))
    }

    /// A value is one that each instance has otherwise from here on, and so
    /// is what it is part of. (One is said to be where it is made, before
    /// anything is: this keeps `moving` right where that is not so.)
    fn moves_now(&mut self, value: Value) {
        let sums: Vec<Value> = self.sums_with(value).flatten().copied().collect();
        for address in sums.iter().chain([&value]) {
            self.moving_reads.extend(self.read_at.get(address).into_iter().flatten());
        }
        self.moving.extend(sums);
    }

    /// The sums with a number that have a value, however often.
    fn sums_with(&self, value: Value) -> impl Iterator<Item = &[Value]> {
        self.within.range((value, 0)..=(value, u32::MAX)).map(|(_, sums)| sums.as_slice())
    }

    /// Those that have it as often as a term has.
    fn sums_of(&self, term: (Value, u32)) -> &[Value] {
        self.within.get(&term).map_or(&[], Vec::as_slice)
    }

    /// A value stands for a number that each instance has otherwise.
    fn stands_for(&mut self, amount: &Amount, value: Value) {
        self.amounts.add(amount, value);
        self.moves_now(value);
    }

    /// A value is another in each instance, and nothing is known of it.
    pub fn is_open(&mut self, value: Value) {
        self.open.insert(value, None);
        self.moves_now(value);
    }

    /// The same of what is computed from these sums alone.
    pub fn is_open_of(&mut self, value: Value, sums: &[&Sum]) {
        // (most of a chain is computed from the same values: it has one set)
        let mut of: Rc<HashSet<Value>> = Rc::default();
        for of_sum in sums.iter().flat_map(|sum| sum.values()) {
            match self.open.get(&of_sum) {
                Some(None) => return self.is_open(value),
                Some(Some(own)) if of.is_empty() => of = own.clone(),
                Some(Some(own)) => {
                    let more: Vec<Value> = own.difference(&of).copied().collect();
                    if !more.is_empty() {
                        Rc::make_mut(&mut of).extend(more);
                    }
                }
                None if of.contains(&of_sum) || self.amounts.has(of_sum) => {}
                None => {
                    Rc::make_mut(&mut of).insert(of_sum);
                }
            }
        }
        self.open.insert(value, Some(of));
        self.moves_now(value);
    }

    /// A number that nothing is known of but what it is of.
    pub fn unknown(&self, value: Value, asked: Asked) -> Count {
        Count::Open(self.numbers.of((value, asked)))
    }

    /// The number a sum is, where it is one: also one that each instance
    /// has otherwise, if it is one of 32 bits in all of them, or may be any.
    pub fn number_of(&self, sum: &Sum) -> Option<Count> {
        if let Some(n) = sum.as_number() {
            return Some(n.into());
        }
        let number = self.computed(sum)?;
        let Ends { least, most } = number.ends();
        let words = !least.is_some_and(|least| least < 0.into()) && !most.is_some_and(|most| most > u32::MAX.into());
        words.then(|| number.count()).flatten()
    }

    /// What a sum of nothing but numbers comes to, before it wraps.
    fn computed(&self, sum: &Sum) -> Option<Number> {
        let step = |op, a, b| Amount::computed(Step::Op(op), [a, b]);
        let signed = |n: u32| Number::Known((n as i32).into());
        let (terms, constant) = sum.parts();
        let mut number = signed(constant);
        for (value, times) in terms {
            let of = Number::Open(self.amounts.of(*value)?);
            number = step(BinOp::Add, step(BinOp::Mul, of, signed(*times)), number);
        }
        Some(number)
    }

    /// The sums that a sum may be for some number, of those that something
    /// may be known of: `x + n` is `x` where `n` is 0, and `x + 2` where it
    /// is 2, and `p[n]` is `p[2]`. A value that each instance has otherwise
    /// may be any.
    ///
    /// Each is held against few of the sums of the function (`near`).
    pub fn alike(&self, sum: &Sum) -> Vec<Sum> {
        self.alike_among(sum, None)
    }

    /// How many sums `alike` holds a sum against, at most.
    pub fn asked_of(&self, sum: &Sum) -> usize {
        self.count(&self.near(sum)) + self.asked_of_any()
    }

    /// How many it holds any sum against, at least: the open values.
    pub fn asked_of_any(&self) -> usize {
        self.open.len()
    }

    /// Among which sums those are that a sum may be for some number: the
    /// fewest that are told without a look at each.
    ///
    /// What is between two sums that may be one is of values that each
    /// instance has otherwise. So one of the two has such a value, and a
    /// value that is the same in all instances is in both, as often in the
    /// one as in the other, or is one that an open value of either is
    /// computed from.
    fn near(&self, sum: &Sum) -> Near<'_> {
        let of: Vec<&Computed> = sum.values().filter_map(|value| self.open.get(&value)).collect();
        let has = |of: &Computed, value: Value| of.as_ref().is_none_or(|of| of.contains(&value));
        let moves = |value: Value| self.amounts.has(value) || self.open.contains_key(&value);
        let own = |&(value, _): &(Value, u32)| !moves(value) && !of.iter().any(|of| has(of, value));
        let fewest = sum.terms.iter().copied().filter(own).min_by_key(|&term| self.sums_of(term).len());
        let with = fewest.map(|term| {
            let open = self.open.iter().filter(|(_, of)| has(of, term.0));
            Near::Of(open.flat_map(|(&open, _)| self.sums_with(open)).chain([self.sums_of(term)]).collect())
        });
        let moving = !self.moves(sum) || sum.values().all(|value| self.amounts.has(value));
        let all = if moving { Near::Moving } else { Near::Any };
        with.into_iter().chain([all]).min_by_key(|near| self.count(near)).expect("one is there")
    }

    /// The numbers of those sums.
    fn those(&self, near: Near<'_>) -> Vec<Value> {
        match near {
            Near::Any => self.of.keys().copied().collect(),
            Near::Moving => self.moving.iter().copied().collect(),
            Near::Of(sums) => sums.into_iter().flatten().copied().collect(),
        }
    }

    fn count(&self, near: &Near) -> usize {
        match near {
            Near::Any => self.of.len(),
            Near::Moving => self.moving.len(),
            Near::Of(sums) => sums.iter().map(|sums| sums.len()).sum(),
        }
    }

    /// The same among those of these numbers alone, and what the sum has
    /// beside a number: for a question that only something known of a sum
    /// answers, where fewer are known of than could be alike.
    pub fn alike_among(&self, sum: &Sum, among: Option<&[Value]>) -> Vec<Sum> {
        if (self.amounts.is_empty() && self.open.is_empty()) || sum.as_number().is_some() {
            return Vec::new();
        }
        let mut all: Vec<Sum> = vec![sum.clone()];
        for value in sum.values() {
            let Some(read) = self.read_of.get(&value) else { continue };
            let there = |read: &Read| read.address.map_or_else(Sum::number, |id| self.sum_of(id));
            let at = there(read);
            let same = |other: &Value| {
                let other = &self.read_of[other];
                other.ty == read.ty && other.memory == read.memory && self.may_be_one(&there(other), &at)
            };
            let reads: Box<dyn Iterator<Item = &Value>> =
                if self.moves(&at) { Box::new(self.read_of.keys()) } else { Box::new(self.moving_reads.iter()) };
            all.extend(reads.filter(|other| same(other)).filter_map(|&other| sum.replaced(value, other)));
        }
        let own = self.without_number(sum);
        let known: Box<dyn Iterator<Item = Sum>> = match among {
            Some(among) => {
                let open = |id: &Value| self.open.contains_key(id).then(|| Sum::value(*id));
                Box::new(among.iter().filter_map(move |id| self.of.get(id).cloned().or_else(|| open(id))))
            }
            None => {
                let mut sums: Vec<Value> = all.iter().flat_map(|sum| self.those(self.near(sum))).collect();
                sums.sort_unstable();
                sums.dedup();
                let open = self.open.keys().map(|&value| Sum::value(value));
                Box::new(sums.into_iter().map(|id| self.of[&id].clone()).chain(open))
            }
        };
        let moved: Vec<Sum> = known.chain(own).filter(|other| all.iter().any(|sum| self.may_be_one(other, sum))).collect();
        all.into_iter().skip(1).chain(moved).collect()
    }

    /// The values that a sum has beside a number which each instance has
    /// otherwise: `x` of `x + n` and of `x - n - 1`. None where it is no more
    /// than such a number.
    fn own(&self, sum: &Sum) -> Option<Terms> {
        let own: Terms = sum.terms.iter().copied().filter(|(value, _)| !self.amounts.has(*value)).collect();
        (!own.is_empty()).then_some(own)
    }

    /// The sum of those, where the sum has such a number.
    fn without_number(&self, sum: &Sum) -> Option<Sum> {
        self.own(sum).filter(|own| own.len() < sum.terms.len()).map(|terms| Sum { terms, constant: 0 })
    }

    /// The sums with a number that a sum is apart from by a number which each
    /// instance has otherwise: `x` and `x + n + 2` of `x + n`, and `x + n` of
    /// `x`.
    pub fn beside(&self, sum: &Sum) -> Vec<Value> {
        let Some(own) = self.own(sum).filter(|_| !self.amounts.is_empty()) else { return Vec::new() };
        let value = Sum { terms: own.clone(), constant: 0 }.as_value();
        let others = self.those(self.near(sum)).into_iter().chain(value);
        let apart = |other: &Sum| other.terms != sum.terms && self.own(other).as_ref() == Some(&own);
        others.filter(|&other| apart(&self.sum_of(other))).collect()
    }

    /// Whether two sums that are not one may be for some number: what is
    /// between them is a number that may be 0 in 32 bits.
    fn may_be_one(&self, a: &Sum, b: &Sum) -> bool {
        let Some(apart) = a.add(b, u32::MAX).filter(|apart| apart.as_number().is_none()) else { return false };
        match self.computed(&apart).map(|apart| apart.ends()) {
            Some(Ends { least: Some(least), most: Some(most) }) => (most >> 32u32) << 32u32 >= least,
            Some(_) => true,
            None => {
                let open: Vec<&Computed> = apart.values().filter_map(|value| self.open.get(&value)).collect();
                let of = |value: Value| open.iter().any(|of| of.as_ref().is_none_or(|of| of.contains(&value)));
                apart.values().all(|value| self.open.contains_key(&value) || self.amounts.has(value) || of(value))
            }
        }
    }

    /// Whether nothing is known here of a sum that each instance knows more
    /// of: it has a value that is another in each, or is a number that
    /// wraps for some.
    pub fn open(&self, sum: &Sum) -> bool {
        let numbers = || !self.amounts.is_empty() && sum.values().all(|value| self.amounts.has(value));
        sum.values().any(|value| self.open.contains_key(&value)) || (numbers() && self.number_of(sum).is_none())
    }

    /// The same of a value, which may stand for a sum.
    pub fn open_value(&self, value: Value) -> bool {
        self.open(&Sum::value(value)) || self.open(&self.sum_of(value))
    }

    /// What the length of a view is worked out from: the number of that
    /// length, and the sizes of the elements there and in the view.
    pub fn viewed(&self, view: Value) -> Option<(Value, Count, Count)> {
        self.view_of.get(&view).cloned()
    }

    /// The length of a view of that length, where one was asked of.
    pub fn view_as(&self, len: Value, from: Count, to: Count) -> Option<Value> {
        self.views.get(&(len, from, to)).copied()
    }

    /// The number a value is, where it was made for one.
    pub fn given(&self, value: Value) -> Option<&Count> {
        self.given.get(&value)
    }

    /// A sum with the number in the place of each value that was made for
    /// one: none where it has no such value.
    pub fn with_given(&self, sum: &Sum) -> Option<Sum> {
        let mut given = sum.clone();
        let mut any = false;
        for value in sum.values() {
            given = match self.given.get(&value) {
                Some(Count::Known(n)) => given.with_number(value, u32::try_from(n.get()).ok()?)?,
                Some(Count::Open(amount)) => given.replaced(value, self.amounts.value(amount)?)?,
                None => continue,
            };
            any = true;
        }
        any.then_some(given)
    }

    /// The values that a value was compared with as the lower one, each
    /// with the number of the pair.
    pub fn above(&self, low: Value) -> &[(Value, u32)] {
        self.above.get(&low).map_or(&[], |above| above.as_slice())
    }

    /// And as the higher one.
    pub fn below(&self, high: Value) -> &[(Value, u32)] {
        self.below.get(&high).map_or(&[], |below| below.as_slice())
    }

    /// The sums with a number that a sum is apart from by a constant alone,
    /// each with what is added to it for this one.
    pub fn apart_from(&self, sum: &Sum) -> impl Iterator<Item = (Value, u32)> + use<'_> {
        let value = match sum.terms[..] {
            [(value, 1)] => Some((0, value)),
            _ => None,
        };
        let others = self.apart.get(&sum.terms).into_iter().flatten().copied().chain(value);
        let constant = sum.constant;
        others.filter(move |(other, _)| *other != constant).map(move |(other, id)| (id, constant.wrapping_sub(other)))
    }

    /// The sum that a value is: itself, where it is the number of none.
    pub fn sum_of(&self, value: Value) -> Sum {
        self.of.get(&value).cloned().unwrap_or_else(|| Sum::value(value))
    }

    /// A `let` or an assignment gave a register this value.
    pub fn gave(&mut self, register: u32, value: Value) {
        self.gave.insert((register, value));
    }

    /// Whether the value a register holds is one it was given, and not
    /// one made where it was written.
    pub fn was_given(&self, register: u32, value: Value) -> bool {
        self.gave.contains(&(register, value))
    }
}

/// One side of a question about two numbers.
#[derive(Clone, Debug)]
pub struct Side {
    /// The number it is, where it is one
    pub number: Option<Count>,
    pub sum: Sum,
    /// The number of the sum: none for a number
    pub id: Option<Value>,
    /// What it is at most by the type it has where it is read
    pub typed: Option<Count>,
}

/// One side of a comparison that the source writes.
#[derive(Clone, Debug)]
pub enum Compares {
    Value(Side),
    /// A place that no comparison narrows, and the most its type lets it be
    Place(Stand, Option<Count>),
}

impl Side {
    pub fn of_number(n: u64) -> Side {
        Side { number: Some(Count::from(n)), sum: Sum::number(n as u32), id: None, typed: None }
    }
}

impl<'a> Checker<'a> {
    /// Whether a value of the type is one register of at most 32 bits
    /// that a sum can be of: an integer, or an address. A sum is of the
    /// bits of a register, whichever sign its type reads in them; what is
    /// more than another is asked of them as unsigned numbers.
    pub(super) fn word(&self, ty: TyId) -> bool {
        match self.types().int(ty) {
            Some((bits, _)) => bits <= 32,
            None => self.types().is_address(ty),
        }
    }

    /// Whether a conversion of a word leaves the register what it is: a
    /// number is the same one in every type that holds it, and between two
    /// types of 32 bits the bits are the same.
    pub(super) fn same_bits(&self, how: Conversion, from: TyId, to: TyId) -> bool {
        let whole = |ty| self.types().int(ty).is_some_and(|(bits, _)| bits == 32);
        how == Conversion::Widen || (how == Conversion::Convert && whole(from) && whole(to))
    }

    /// The number of a sum that has values, made where it has none yet.
    pub(super) fn sum_id(&mut self, sum: &Sum) -> Value {
        if let Some(id) = self.sums.id(sum) {
            return id;
        }
        let id = self.make();
        self.sums.is_sum(id, sum);
        id
    }

    /// The sum a value is: a number as the sum of its values, or itself.
    pub(super) fn value_sum(&self, value: Value) -> Sum {
        self.sums.of.get(&value).cloned().unwrap_or_else(|| Sum::value(value))
    }

    /// The type a register that is read was declared with.
    pub(super) fn declared(&self, read: &Expr) -> Option<TyId> {
        match &read.kind {
            ExprKind::Local(local, _) => Some(self.locals[local.0 as usize].ty),
            ExprKind::Part { of, index } => match self.types().held(self.declared(of)?) {
                TyKind::Tuple(fields) => fields.get(*index as usize).map(|field| field.ty),
                TyKind::Array { elem, .. } => Some(*elem),
                TyKind::Slice { .. } if *index == 1 => Some(TyId::U32),
                _ => None,
            },
            _ => None,
        }
    }

    /// What a type says a value of it is at most: its range, or all that
    /// a type narrower than 32 bits holds.
    pub(super) fn most_of_type(&self, ty: TyId) -> Option<Count> {
        let width = self.width(ty)?;
        match self.types().bound(ty) {
            Some(bound) => Some(bound.less(1u64)),
            None => (width < 1 << 32).then(|| Count::from(width - 1)),
        }
    }

    /// The most a value of an unsigned type is by the range the type
    /// writes: none for a plain type, however narrow.
    pub(super) fn most_written(&self, ty: TyId) -> Option<Count> {
        self.width(ty)?;
        self.types().bound(ty).map(|bound| bound.less(1u64))
    }

    /// A value is at most `most` on the path being checked, by the type
    /// of the place it was just read from: no comparison said so.
    pub(super) fn holds_at_most(&mut self, value: Value, most: Count) {
        let Some(state) = &mut self.state else { return };
        if state.facts.most(value).is_none_or(|known| most.below(known).may()) {
            state.facts.at_most(value, most);
        }
    }

    /// The value of a global, or of a part of one, that an expression
    /// read in an assignment to a range: two reads are of one value while
    /// nothing between them assigns or calls. Anywhere else a read of a
    /// global is a value of its own, as a call may write it.
    fn global_value_read(&mut self, read: &Expr) -> Option<Value> {
        fn root(checker: &Checker, read: &Expr) -> Option<(GlobalId, u32, When)> {
            match &read.kind {
                ExprKind::Global(global, when) => Some((*global, 0, *when)),
                ExprKind::Part { of, index } => {
                    let (global, first, when) = root(checker, of)?;
                    Some((global, first + checker.types().field_registers(of.ty(), *index as usize).0, when))
                }
                _ => None,
            }
        }
        if !self.global_sums {
            return None;
        }
        let (global, register, when) = root(self, read)?;
        let held = self.moments.held(when)?;
        // (a call that may write it is one that may write memory)
        let read = (global, register, held.globals(), held.memory());
        if let Some(&value) = self.sums.globals.get(&read) {
            return Some(value);
        }
        let value = self.make();
        self.sums.globals.insert(read, value);
        Some(value)
    }

    /// The length of a slice was read: so many elements are in memory, as
    /// whoever made the slice says (reference 9.4), which the count of a
    /// fill or a copy may be told by.
    pub(super) fn length_read(&mut self, len: &Expr, elem: TyId) {
        if self.state.is_none() || self.types().open(elem) {
            return;
        }
        let Some(width) = self.types().size(elem).known().filter(|&width| width > 1) else { return };
        let Some(sum) = self.sum(len).filter(|sum| self.sums.number_of(sum).is_none()) else { return };
        let id = self.sum_id(&sum);
        if let Some(state) = &mut self.state {
            state.facts.is_length(id, width);
        }
    }

    /// The sum an expression is, where it is one: what `+`, `-` and a
    /// product with a constant make of values and numbers, computed in 32
    /// bits. Its values are what its operands read when they did.
    pub(super) fn sum(&mut self, e: &Expr) -> Option<Sum> {
        let Ty::Is(ty) = e.ty else { return None };
        // (a number that is known is that number, of whatever type: one
        // that something runs for, the length of a receiver that is
        // computed, is a value of which nothing is known)
        match (e.known(), &e.kind) {
            // (one below 0 is the bits it is)
            (Some((Const::Int(n), true)), _) => return n.to_u32().or_else(|| n.to_i32().map(|n| n as u32)).map(Sum::number),
            (Some((Const::Open(n), true)), _) => return Some(self.amount_sum(&n)),
            (Some(_), ExprKind::After(..)) => return None,
            (Some(_), ExprKind::Known { of, .. }) => return self.sum(of),
            _ => {}
        }
        if !self.word(ty) {
            return None;
        }
        if let Some(value) = self.value_read(e) {
            return Some(self.value_sum(value));
        }
        if let Some(value) = self.global_value_read(e) {
            return Some(Sum::value(value));
        }
        let base = self.types().base(ty);
        // (narrower arithmetic wraps at its own width)
        let whole = self.types().int(ty).is_some_and(|(bits, _)| bits == 32);
        match &e.kind {
            ExprKind::Convert(how, inner) if self.same_bits(*how, inner.ty(), ty) => self.sum(inner),
            ExprKind::Promised { value, .. } => self.sum(value),
            ExprKind::Neg(a) if whole => Sum::default().add(&self.sum(a)?, u32::MAX),
            ExprKind::Binary(op @ (BinOp::Add | BinOp::Sub), a, b) if whole => {
                let (a, b) = (self.sum(a)?, self.sum(b)?);
                Some(self.sum_of_two(&a, &b, if *op == BinOp::Add { 1 } else { u32::MAX }))
            }
            ExprKind::Binary(BinOp::Mul, a, b) if whole => {
                let (a, b) = (self.sum(a)?, self.sum(b)?);
                match (self.sums.number_of(&a), self.sums.number_of(&b)) {
                    (_, Some(Count::Known(by))) => Sum::default().add(&a, by.get() as u32),
                    (Some(Count::Known(by)), _) => Sum::default().add(&b, by.get() as u32),
                    // (an instance has as many times the other)
                    (None, None) if !self.sums.open(&a) && !self.sums.open(&b) => None,
                    // (one for the same two: a register that is written
                    // holds another value, and so does a place in memory)
                    _ => {
                        let mut of = [self.sum_id(&a), self.sum_id(&b)];
                        of.sort_unstable();
                        let value = match self.sums.products.get(&of) {
                            Some(&value) => value,
                            None => {
                                let value = self.make();
                                self.sums.is_open_of(value, &[&a, &b]);
                                self.sums.products.insert(of, value);
                                value
                            }
                        };
                        Some(Sum::value(value))
                    }
                }
            }
            ExprKind::At { address, offset, when, .. } => {
                let memory = self.moments.held(*when)?.memory();
                let address = self.sum(address)?.add(&Sum::number(*offset), 1)?;
                Some(Sum::value(self.read_at(&address, base, memory)))
            }
            ExprKind::Offset { base, offset } => self.sum(base)?.add(&Sum::number(*offset), 1),
            ExprKind::Move { base, index, size, back, .. } => {
                let (base, index) = (self.sum(base)?, self.sum(index)?);
                Some(self.sum_of_two(&base, &index, if *back { size.wrapping_neg() } else { *size }))
            }
            ExprKind::Data(data) => {
                let value = match self.sums.data.get(data) {
                    Some(&value) => value,
                    None => {
                        let value = self.make();
                        self.sums.data.insert(*data, value);
                        value
                    }
                };
                Some(Sum::value(value))
            }
            // (the length of a range)
            ExprKind::Part { of, index: 1 } if matches!(of.kind, ExprKind::Range { .. } | ExprKind::View { .. }) => self.length_sum(of),
            // (a narrower signed number that is known, as the unsigned one
            // it is)
            ExprKind::Convert(_, inner) if base == TyId::U32 && self.width(inner.ty()).is_none() => {
                self.signed_number(inner).map(|n| Sum::number(n as u32))
            }
            _ => None,
        }
    }

    /// `a + b * times`. Where that is of too many values, the one that is of
    /// more is one value in it, its own number, as a variable that holds it
    /// is one value: so the sum is the same one each time it is written so.
    pub(super) fn sum_of_two(&mut self, a: &Sum, b: &Sum, times: u32) -> Sum {
        if let Some(sum) = a.add(b, times) {
            return sum;
        }
        // (a number that each instance has otherwise does not stand in its
        // place there: an instance has one value fewer, and knows more)
        if self.sums.moves(a) || self.sums.moves(b) {
            let of = (self.sum_id(a), self.sum_id(b), times);
            if let Some(&value) = self.sums.large.get(&of) {
                return Sum::value(value);
            }
            let value = self.make();
            self.sums.is_open_of(value, &[a, b]);
            self.sums.large.insert(of, value);
            return Sum::value(value);
        }
        let mut one = |sum: &Sum| {
            let values = Sum { terms: sum.terms.clone(), constant: 0 };
            Sum { terms: vec![(self.sum_id(&values), 1)], constant: sum.constant }
        };
        let sum = match a.terms.len().cmp(&b.terms.len()) {
            Ordering::Less => a.add(&one(b), times),
            Ordering::Equal => one(a).add(&one(b), times),
            Ordering::Greater => one(a).add(b, times),
        };
        sum.expect("one value and fewer than the most are no more than it")
    }

    /// The value that is read as a type at an address while memory is what
    /// it is: the same one each time.
    pub(super) fn read_at(&mut self, address: &Sum, ty: TyId, memory: Value) -> Value {
        let address = match address.as_number() {
            Some(n) => Err(n),
            None => Ok(self.sum_id(address)),
        };
        let read = Read { address, ty, memory };
        if let Some(&value) = self.sums.reads.get(&read) {
            return value;
        }
        let value = self.make();
        self.sums.is_read(value, read);
        value
    }

    /// The number that an expression of an integer type of 32 bits or
    /// fewer is known to be where it is computed: a constant, a variable
    /// that was given a number (`Sums::given`, which has the bits of one
    /// below 0), and what `+`, `-` and `*` make of them in 32 bits, which
    /// wrap. Nothing else is known of a signed number: none makes a fact.
    pub(super) fn signed_number(&mut self, e: &Expr) -> Option<i64> {
        let Ty::Is(ty) = e.ty else { return None };
        let (bits, signed) = self.types().int(ty)?;
        if bits > 32 {
            return None;
        }
        // (the number that 32 bits are in the type)
        let of_bits = |n: i64| if signed { i64::from(n as i32) } else { i64::from(n as u32) };
        if let Some((Const::Int(n), true)) = e.known() {
            return n.to_i64().filter(|n| i64::from(i32::MIN) <= *n && *n <= i64::from(u32::MAX));
        }
        if let Some(value) = self.value_read(e) {
            let given = self.sums.given(value).and_then(Count::known)?;
            return i64::try_from(given).ok().map(of_bits);
        }
        match &e.kind {
            // (the same number in a type that holds it, or as 32 bits)
            ExprKind::Convert(_, inner) => {
                let n = self.signed_number(inner)?;
                let holds = if signed { -(1i64 << (bits - 1))..1i64 << (bits - 1) } else { 0..1i64 << bits };
                (bits == 32 || holds.contains(&n)).then(|| of_bits(n))
            }
            ExprKind::Binary(op @ (BinOp::Add | BinOp::Sub | BinOp::Mul), a, b) if bits == 32 => {
                let (a, b) = (self.signed_number(a)?, self.signed_number(b)?);
                Some(of_bits(match op {
                    BinOp::Add => a.wrapping_add(b),
                    BinOp::Sub => a.wrapping_sub(b),
                    _ => a.wrapping_mul(b),
                }))
            }
            _ => None,
        }
    }

    /// The sum that the length of a slice is. The slice is looked at where
    /// it stands: no copy of it is made to ask, so a range of a range of a
    /// range costs its depth, and not its size at every level.
    pub(super) fn length_sum(&mut self, slice: &Expr) -> Option<Sum> {
        let span = slice.span;
        match &slice.kind {
            // (data that is a slice: its address and its length)
            ExprKind::Tuple { .. } => self.sum(slice.pair(self.types())?[1]),
            // The length of a range is its end less its start, which it
            // is proven to be at most (one that is tested is an optional,
            // and has no length to ask for)
            ExprKind::Range { of, start, end, .. } => {
                let end = match end {
                    Some(end) => self.sum(end)?,
                    None => match self.types().pointed_len(of.ty()) {
                        Some(len) => self.side_of_len(len).sum,
                        None => self.length_sum(of)?,
                    },
                };
                match start {
                    Some(start) => {
                        let start = self.sum(start)?;
                        Some(self.sum_of_two(&end, &start, u32::MAX))
                    }
                    None => Some(end),
                }
            }
            // The length of a view is that many bytes over the size of its
            // elements, rounded down: of a number it is one, and of any
            // other a value of its own, the same for the same length
            ExprKind::View { of, from, to } => {
                let len = self.length_sum(of)?;
                let viewed = |len: Count| super::hir::viewed_length(&len, from, to);
                match self.sums.number_of(&len).and_then(viewed) {
                    Some(Count::Known(len)) => return Some(Sum::number(len.get() as u32)),
                    Some(Count::Open(len)) => return Some(self.amount_sum(&len)),
                    None => {}
                }
                let id = self.sum_id(&len);
                let key = (id, from.clone(), to.clone());
                let value = match self.sums.views.get(&key) {
                    Some(&value) => value,
                    None => {
                        let value = self.make();
                        self.sums.views.insert(key.clone(), value);
                        self.sums.view_of.insert(value, key);
                        // (of a length that a variable was given as a
                        // number, it is one for the same uses)
                        match self.number_given(id).and_then(viewed) {
                            // (the length of what each instance has
                            // otherwise is another in each, whatever it is
                            // counted in)
                            _ if self.sums.open(&len) => self.sums.is_open(value),
                            Some(len) => self.holds_number(value, len),
                            // (a length of which nothing is known, counted
                            // in elements of a size that is not known)
                            None if from.known().is_none() || to.known().is_none() => self.sums.is_open(value),
                            None => {}
                        }
                        value
                    }
                };
                Some(Sum::value(value))
            }
            // (a slice in memory: its length lies after its address)
            ExprKind::At { address, offset, element, when } => {
                let len = Expr {
                    kind: ExprKind::At { address: address.clone(), offset: offset + 4, element: *element, when: *when },
                    ty: Ty::Is(TyId::U32),
                    span,
                };
                self.sum(&len)
            }
            // (a variable or a part of one: its second register)
            _ if self.register_read(slice).is_some() || self.global_sums => {
                let len = Expr { kind: ExprKind::Part { of: Box::new(slice.clone()), index: 1 }, ty: Ty::Is(TyId::U32), span };
                self.sum(&len)
            }
            _ => None,
        }
    }

    /// An expression as one side of a question about two numbers: none
    /// for what is no unsigned number. What is no sum is a value of its
    /// own, of which its type says the most.
    pub(super) fn side(&mut self, e: &Expr) -> Option<Side> {
        let ty = match &e.ty {
            Ty::Lit(set) => {
                return match set.single() {
                    Some(Const::Int(n)) => n.to_u64().map(Side::of_number),
                    _ => None,
                };
            }
            Ty::Is(ty) => *ty,
        };
        // (a number that is known is that number, of whatever type)
        match e.number() {
            Some(Const::Int(n)) => return n.to_u64().map(Side::of_number),
            Some(Const::Open(n)) => return Some(self.side_of_len(Count::Open(n))),
            _ => {}
        }
        let Some(width) = self.width(ty) else {
            // (a signed variable that was given a number holds it. What
            // else is known of a signed one is for an index to ask
            // (`side_asked`): no comparison of signed numbers says any)
            // (one below 0 is no side of a question of unsigned ones)
            if self.number_open(e) {
                let value = self.value_read(e).unwrap_or_else(|| self.make());
                let number = self.sums.unknown(value, Asked::Number);
                return Some(self.side_of_len(number));
            }
            let n = self.signed_number(e).and_then(|n| u64::try_from(n).ok())?;
            return Some(match self.value_read(e) {
                Some(value) => Side { number: None, sum: Sum::value(value), id: Some(value), typed: None },
                None => Side::of_number(n),
            });
        };
        let sum = match self.sum(e) {
            Some(sum) => sum,
            // (a number of 64 bits is a value, and no sum is made of it)
            None => match self.value_read(e).filter(|_| width > 1 << 32) {
                Some(value) => Sum::value(value),
                None => Sum::value(self.make()),
            },
        };
        let mut side = self.sum_side(sum);
        side.typed = side.id.and_then(|_| self.most_of_type(ty));
        Some(side)
    }

    /// The length of an array as a side.
    pub(super) fn side_of_len(&mut self, len: Count) -> Side {
        match len {
            Count::Known(_) => Side::of_number(len.number()),
            Count::Open(ref amount) => {
                let sum = self.amount_sum(amount);
                Side { number: Some(len), sum, id: None, typed: None }
            }
        }
    }

    /// The sum that a number is which each instance has otherwise: the
    /// value that stands for it.
    fn amount_sum(&mut self, amount: &Amount) -> Sum {
        if let Some(value) = self.sums.amounts.value(amount) {
            return Sum::value(value);
        }
        let value = self.make();
        self.sums.stands_for(amount, value);
        Sum::value(value)
    }

    /// A value was made for a number (`Sums::is_number`).
    pub(super) fn holds_number(&mut self, value: Value, n: Count) {
        if let Count::Open(amount) = &n {
            self.amount_sum(amount);
        }
        self.sums.is_number(value, n);
    }

    /// Whether an expression is a number that each instance has otherwise,
    /// where it is one in an instance (`signed_number`).
    pub(super) fn number_open(&mut self, e: &Expr) -> bool {
        if !self.look {
            return false;
        }
        if let Some((number, true)) = e.known() {
            return number.is_open();
        }
        if let Some(value) = self.value_read(e) {
            let given = self.sums.given(value).is_some_and(|given| given.known().is_none());
            return given || self.sums.open_value(value);
        }
        match &e.kind {
            ExprKind::Convert(_, inner) => self.number_open(inner),
            ExprKind::Binary(BinOp::Add | BinOp::Sub | BinOp::Mul, a, b) => {
                let (open_a, open_b) = (self.number_open(a), self.number_open(b));
                (open_a || open_b) && (open_a || self.signed_number(a).is_some()) && (open_b || self.signed_number(b).is_some())
            }
            _ => false,
        }
    }

    /// A sum as a side, with the number it has: none where nothing has
    /// asked of it.
    pub(super) fn side_of(&self, sum: Sum) -> Side {
        let number = self.sums.number_of(&sum);
        let id = if number.is_some() { None } else { self.sums.id(&sum) };
        Side { number, id, sum, typed: None }
    }

    /// The same, where something asks of it.
    pub(super) fn sum_side(&mut self, sum: Sum) -> Side {
        if self.sums.number_of(&sum).is_none() {
            self.sum_id(&sum);
        }
        self.side_of(sum)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sum_is_its_values_and_one_constant() {
        let (n, m) = (Sum::value(7), Sum::value(9));
        let one = Sum::number(1);
        // n - 1 - 1 and n + 1 - 3
        let a = n.add(&one, u32::MAX).unwrap().add(&one, u32::MAX).unwrap();
        let b = n.add(&one, 1).unwrap().add(&Sum::number(3), u32::MAX).unwrap();
        assert_eq!(a, b);
        // at + n - at is n
        assert_eq!(n.add(&m, 1).unwrap().add(&n, u32::MAX).unwrap(), m);
        assert_eq!(n.add(&n, u32::MAX).unwrap().as_number(), Some(0));
        // A product with a constant
        let twice = Sum::default().add(&n.add(&one, 1).unwrap(), 2).unwrap();
        assert_eq!(twice, n.add(&n, 1).unwrap().add(&Sum::number(2), 1).unwrap());
    }

    /// The sums that one is apart from by a constant: the value that it has
    /// alone, and those with a number.
    #[test]
    fn a_sum_is_apart_from_others_by_a_constant() {
        let mut sums = Sums::default();
        let plus = |sum: &Sum, n: u32| sum.add(&Sum::number(n), 1).unwrap();
        let apart = |sums: &Sums, sum: &Sum| sums.apart_from(sum).collect::<Vec<_>>();
        let (n, m) = (Sum::value(7), Sum::value(9));
        let less = |n: u32| n.wrapping_neg();
        assert_eq!(apart(&sums, &n), []);
        assert_eq!(apart(&sums, &plus(&n, less(2))), [(7, less(2))]);
        sums.is_sum(20, &plus(&n, 1));
        sums.is_sum(21, &plus(&n, 5));
        assert_eq!(apart(&sums, &n), [(20, less(1)), (21, less(5))]);
        assert_eq!(apart(&sums, &plus(&n, 1)), [(21, less(4)), (7, 1)]);
        // n - m - 1 is n - m less 1, and nothing of n
        let difference = n.add(&m, u32::MAX).unwrap();
        assert_eq!(apart(&sums, &plus(&difference, less(1))), []);
        sums.is_sum(22, &difference);
        assert_eq!(apart(&sums, &plus(&difference, less(1))), [(22, less(1))]);
        assert_eq!(apart(&sums, &n.add(&n, 1).unwrap()), []);
    }

    /// What an open value is computed from is kept once, however often it is
    /// used on the way, and what is open itself is not kept: `b * b` of
    /// `b = a * a` of `a = x * n` is computed from `x`.
    #[test]
    fn a_chain_of_open_values_keeps_what_they_run_on_once() {
        let mut sums = Sums::default();
        let (x, y) = (1, 2);
        sums.is_open_of(10, &[&Sum::value(x)]);
        for value in 11..60 {
            sums.is_open_of(value, &[&Sum::value(value - 1), &Sum::value(value - 1)]);
        }
        let of = |sums: &Sums, value: Value| sums.open[&value].clone().expect("what it is computed from");
        assert_eq!(*of(&sums, 59), HashSet::from([x]));
        assert!(Rc::ptr_eq(&of(&sums, 59), &of(&sums, 10)));
        sums.is_open_of(60, &[&Sum::value(59), &Sum::value(y)]);
        assert_eq!((*of(&sums, 60)).clone(), HashSet::from([x, y]));
        assert_eq!(*of(&sums, 59), HashSet::from([x]));
        // (one that may be computed from anything is no better for a step)
        sums.is_open(70);
        sums.is_open_of(71, &[&Sum::value(60), &Sum::value(70)]);
        assert_eq!(sums.open[&71], None);
    }

    /// What may be one with a sum is the same whether it is held against the
    /// sums that have a value which each instance has otherwise, or against
    /// every sum: also where a value is said to be such a one after the sums
    /// that have it were made.
    #[test]
    fn a_sum_is_alike_what_it_is_among_all() {
        let among_all = |sums: &Sums, sum: &Sum| -> Vec<Sum> {
            let known = sums.of.values().cloned().chain(sums.without_number(sum)).chain(sums.open.keys().map(|&value| Sum::value(value)));
            known.filter(|other| sums.may_be_one(other, sum)).collect()
        };
        let sorted = |mut all: Vec<Sum>| {
            all.sort_by_key(|sum| (sum.terms.clone(), sum.constant));
            all
        };
        let mut sums = Sums::default();
        // (1 to 4 are plain, 5 is a number of each instance, 6 and 7 are open,
        // 7 computed from 2 alone; 8 is said to be open last)
        sums.stands_for(&Amount::given("n"), 5);
        sums.is_open(6);
        sums.is_open_of(7, &[&Sum::value(2)]);
        let mut next = 100;
        let mut made = Vec::new();
        for first in 1..=8u32 {
            for second in first..=8 {
                for constant in [0, 1, u32::MAX] {
                    let sum = Sum::value(first).add(&Sum::value(second), 1).unwrap().add(&Sum::number(constant), 1).unwrap();
                    if sum.as_value().is_none() && sums.id(&sum).is_none() {
                        sums.is_sum(next, &sum);
                        next += 1;
                    }
                    made.push(sum);
                }
            }
        }
        // (5 is the one number of each instance)
        let beside_among_all = |sums: &Sums, sum: &Sum| -> Vec<Value> {
            let times = |sum: &Sum| sum.terms.iter().find(|term| term.0 == 5).map_or(0, |term| term.1);
            let has_others = sum.values().any(|value| value != 5);
            let only_it = |apart: Sum| apart.values().all(|value| value == 5);
            let by_it = |other: &Sum| has_others && times(other) != times(sum) && other.add(sum, u32::MAX).is_some_and(only_it);
            let all = sums.of.keys().copied().chain(1..=8);
            all.filter(|&id| by_it(&sums.sum_of(id))).collect::<BTreeSet<_>>().into_iter().collect()
        };
        let check = |sums: &Sums| {
            for sum in made.iter().chain(&(1..=8).map(Sum::value).collect::<Vec<_>>()) {
                assert_eq!(sorted(sums.alike(sum)), sorted(among_all(sums, sum)), "{sum:?}");
                let beside: BTreeSet<Value> = sums.beside(sum).into_iter().collect();
                assert_eq!(beside.into_iter().collect::<Vec<_>>(), beside_among_all(sums, sum), "{sum:?}");
            }
        };
        check(&sums);
        // (a plain sum is held against few)
        assert!(sums.moving.len() < sums.of.len());
        assert!(sums.asked_of(&Sum::value(1)) < sums.asked_of(&Sum::value(5)));
        sums.is_open(8);
        check(&sums);
        // (and among some of them it is alike those of them that it is
        // alike at all, and what it has beside a number)
        let among: Vec<Value> = (1..next).filter(|id| id % 3 == 0).collect();
        for sum in &made {
            let asked =
                |other: &Sum| sums.id(other).is_some_and(|id| among.contains(&id)) || Some(other) == sums.without_number(sum).as_ref();
            let of_all: Vec<Sum> = sums.alike(sum).into_iter().filter(asked).collect();
            let mut found = sorted(sums.alike_among(sum, Some(&among)));
            found.dedup();
            let mut wanted = sorted(of_all);
            wanted.dedup();
            assert_eq!(found, wanted, "{sum:?}");
        }
    }

    #[test]
    fn a_sum_is_of_few_values() {
        let mut sum = Sum::default();
        for value in 0..MOST_VALUES as u32 {
            sum = sum.add(&Sum::value(value), 1).unwrap();
        }
        assert_eq!(sum.add(&Sum::value(99), 1), None);
        assert!(sum.add(&Sum::value(3), 1).is_some());
    }

    /// A sum of more values than that is the same one each time it is
    /// written of the same variables: what was compared is known of it, and
    /// of nothing beside it. So it is with a number of each instance.
    #[test]
    fn a_sum_of_too_many_values_is_one_value() {
        let most = MOST_VALUES as u32;
        for count in [2, most - 1, most, most + 1, 2 * most, 3 * most] {
            let values: Vec<String> = (0..count).map(|i| format!("v[{i}]")).collect();
            let (first, rest) = values.split_at(values.len() / 2);
            for (head, number) in [("export func f(", "0"), ("func f(comptime n: u32#9, ", "n")] {
                let refused = |index: &str| {
                    let source = format!(
                        "export memory\n{head}s: []u8, v: [{count}]u32, i: u32, j: u32) -> u8 {{\n  let (one, two) = ({}, {})\n  \
                         let offset = one + two + {number}\n  func at() -> u8 => if offset + i < s.len {{ s[{index}] }} else {{ 0 }}\n  \
                         let end = offset + 3\n  return 0 when end < 3 || end > s.len\n  return at() + s[end - 1] + s[offset + 2]\n}}\n",
                        first.join(" + "),
                        rest.join(" + ")
                    );
                    let said = crate::compile(&source, crate::Options::default()).diagnostics;
                    said.into_iter().map(|d| d.message).collect::<Vec<_>>()
                };
                assert_eq!(refused("i + offset"), Vec::<String>::new(), "{count} {head}");
                assert!(matches!(&refused("j + offset")[..], [said] if said.starts_with("runtime index on []u8")), "{count} {head}");
            }
        }
    }
}
