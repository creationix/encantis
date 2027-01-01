//! A number that each instance of a generic has otherwise (reference 8.7):
//! what a comptime number parameter is given, the size of a type parameter,
//! and what is computed from them. The check of the declaration, which is
//! made for no number in particular, has an `Amount` where an instance has
//! the number: as a length, a bound or a size of a type (`Count`), and as a
//! constant (`Const`).
//!
//! An amount is itself alone (`==`), and each is found again by what it is of,
//! so that nothing that is asked twice is two: a parameter and the size of a
//! type have one, one step on the same amounts gives one (`Amount::computed`),
//! and one of which nothing is known is that of something (`Unknown`). So
//! `[n * 2]u8` is one type wherever it is written, and a generic type applied
//! to `n + 1` in two places is one.
//!
//! What is known of one is the least and the most it may be (`ends`), and,
//! for what is computed from parameters alone, the sum it is (`Form`), in
//! which two are compared by their difference (`least_more`): `n + 1` is 1
//! more than `n`, whatever `n` is. Each end errs on the side of more numbers,
//! so that what is said of an amount is so in every instance.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::hash::{Hash, Hasher};
use std::rc::{Rc, Weak};

use num_bigint::BigInt;
use num_traits::{One, Signed, ToPrimitive, Zero};

use super::count::{Answer, Count};
use super::hir::Conversion;
use super::types::TyId;
use crate::syntax::ast::BinOp;

#[derive(Clone)]
pub struct Amount(Rc<Node>);

struct Node {
    /// It, written in the parameters of the generic, as it stands in a
    /// longer one: `n`, `(n + 1)`. None where that is long
    shown: Option<String>,
    /// It as the first type that has it writes it
    written: OnceCell<String>,
    what: What,
    /// The least and the most that it may be by itself: `ends` knows more
    own: RefCell<Ends>,
    /// For a step: how often a parameter was narrowed when `own` was worked
    /// out, and what it was last asked to be at most
    asked: Cell<u32>,
    limited: RefCell<Option<BigInt>>,
    /// What was computed from it. (What is computed holds the operands that
    /// it is found again by, so none of them holds it, or another that it
    /// was computed with.)
    computed: RefCell<HashMap<Computed, Weak<Node>>>,
}

/// A step on two numbers.
type Computed = (Step, [Operand; 2]);

/// A side of a step that was made: an amount by its place in memory, which no
/// other has while this stands for it.
#[derive(PartialEq, Eq, Hash)]
enum Operand {
    Known(BigInt),
    Real(u64, u32),
    Open(Place),
    None,
}

struct Place(Weak<Node>);

impl PartialEq for Place {
    fn eq(&self, other: &Place) -> bool {
        self.0.ptr_eq(&other.0)
    }
}

impl Eq for Place {}

impl Hash for Place {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.as_ptr().hash(state);
    }
}

impl From<&Side> for Operand {
    fn from(side: &Side) -> Operand {
        match side {
            Side::Known(n) => Operand::Known(n.clone()),
            Side::Real(bits, as_f32) => Operand::Real(*bits, *as_f32),
            Side::Open(amount) => Operand::Open(Place(Rc::downgrade(&amount.0))),
            Side::None => Operand::None,
        }
    }
}

enum What {
    /// What a number parameter is given
    Given,
    /// The size of a type, with the sizes it is made of, and whether it is
    /// one number: that of a `T` of no number class is any `u32`, and
    /// another where it is asked again (reference 8.7)
    Size(Vec<Amount>, bool),
    /// Any number between its ends. It may stand for more than one, so it is
    /// not known to be the number that it is itself
    Any,
    /// The sum that a step gives, which is held by what it was added from:
    /// `a + b + c` is the same one again only while `a + b` is
    Sum { form: Form, step: Step, sides: [Side; 2] },
    /// What another step gives, which is a number of its own. `whole`: the
    /// one number it is, as all it is computed from is
    Step { step: Step, sides: [Side; 2], whole: bool },
    /// An amount that is refused where it is not between these ends
    Within(Amount),
}

/// The sum of a constant and of amounts, each so many times. (One of more
/// terms is an amount of its own in another.)
#[derive(Clone, PartialEq)]
struct Form {
    terms: Vec<(Amount, BigInt)>,
    constant: BigInt,
}

const MAX_TERMS: usize = 8;

/// The least and the most that a number may be, each where one is known.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ends {
    pub least: Option<BigInt>,
    pub most: Option<BigInt>,
}

/// What a number is computed by. It has the type it is computed in where
/// another would give another number: `~n` is one in a `u8` and one in a `u16`.
/// On whole numbers the others have none, as they are computed exactly in every
/// type: a constant does not wrap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    Op(BinOp),
    Neg,
    Complement(TyId),
    Abs,
    Min,
    Max,
    /// A step on floats: the same one on the same floats gives the same float,
    /// and nothing else is known of that. `x - x` is no 0 for a NaN, and no
    /// sum is another in another order
    Float(FloatStep, TyId),
    /// A cast that gives another number: of the low bits, or of a float
    Cast(Conversion, TyId),
    /// What is left where a type holds no other (`Amount::fitting`): between
    /// its two sides
    Within,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FloatStep {
    Op(BinOp),
    Neg,
    Abs,
    Min,
    Max,
    Copysign,
}

/// A number that something is computed from.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Known(BigInt),
    /// A float constant, by its bits as an `f64` and as an `f32`: 0.0 and -0.0
    /// are two
    Real(u64, u32),
    Open(Amount),
    /// There is none: the step has one operand
    None,
}

/// Numbers of which nothing is known, each by what it is the number of. (One
/// that is made where it is asked for would be another each time, and so would
/// be each type that has it.)
#[derive(Debug)]
pub struct Unknown<K>(RefCell<HashMap<K, Amount>>);

impl<K> Default for Unknown<K> {
    fn default() -> Unknown<K> {
        Unknown(RefCell::default())
    }
}

impl<K: Eq + Hash> Unknown<K> {
    pub fn of(&self, what: K) -> Amount {
        self.0.borrow_mut().entry(what).or_insert_with(|| Amount::new(None, What::Any, Ends::default())).clone()
    }
}

/// How many characters an amount is shown in at most
const SHOWN: usize = 24;
/// And one that a type writes, in what is computed from it: `n + n` of the
/// `n + n` of another is twice as long at each
const WRITTEN: usize = 120;
/// Past every number that a type can have in it: an end this far out is none
const FAR: u64 = 1024;

thread_local! {
    /// How often a parameter was narrowed: the ends worked out before may be
    /// wider than they are by now
    static NARROWED: Cell<u32> = const { Cell::new(0) };
}

impl Amount {
    fn new(shown: Option<String>, what: What, own: Ends) -> Amount {
        Amount(Rc::new(Node {
            shown,
            written: OnceCell::new(),
            what,
            own: RefCell::new(own),
            asked: Cell::new(NARROWED.get()),
            limited: RefCell::default(),
            computed: RefCell::default(),
        }))
    }

    /// What the number parameter of this name is given, of which nothing
    /// more is known yet (`between`).
    pub fn given(name: impl Into<String>) -> Amount {
        Amount::new(Some(name.into()), What::Given, Ends::default())
    }

    /// The size of a type, by how it is written or by the sizes it is made
    /// of: from `least` on, a `u32`. Where that is not known, as of a `T` of
    /// no number class, it may be any number (reference 8.7), which is any
    /// that a `u32` holds, as a size is one.
    pub fn size(written: Option<String>, of: Vec<Amount>, least: Option<BigInt>) -> Amount {
        let one = least.is_some();
        Amount::new(written, What::Size(of, one), Ends { least: Some(least.unwrap_or_default()), most: Some(u32::MAX.into()) })
    }

    /// Whether it is one number, the same wherever it is asked.
    pub fn is_one(&self) -> bool {
        self.form().is_some()
    }

    /// Takes a parameter to be given a number of these alone.
    pub fn between(&self, ends: Ends) {
        *self.0.own.borrow_mut() = ends;
        NARROWED.set(NARROWED.get() + 1);
    }

    /// What a step gives, one of whose sides is an amount.
    pub fn computed(step: Step, sides: [Side; 2]) -> Side {
        let [a, b] = &sides;
        if let Some(same) = step.same(a, b) {
            return same;
        }
        let ((Side::Open(of), _) | (_, Side::Open(of))) = (a, b) else { unreachable!("a step on numbers that are known gives one") };
        let of = of.clone();
        let sum = a.form().zip(b.form()).map(|(a, b)| step.sum(&a, &b));
        // (what cancels leaves the constant)
        if let Some(Some(sum)) = &sum {
            if sum.terms.is_empty() {
                return Side::Known(sum.constant.clone());
            }
        }
        let shown = step.shown(a, b);
        Side::Open(of.once(step, sides, |sides| {
            let own = step.ends(&sides[0].ends(), &sides[1].ends());
            let what = match sum {
                Some(Some(form)) => What::Sum { form, step, sides },
                // (what a cast gives may be any number, reference 8.7)
                sum => What::Step { step, sides, whole: sum.is_some() && !matches!(step, Step::Cast(..) | Step::Float(..)) },
            };
            Amount::new(shown, what, own)
        }))
    }

    /// It where a type holds the numbers between these ends and no others. An
    /// end that is not known stays so: what may be any number may be any
    /// after each step on it.
    pub fn fitting(&self, holds: &Ends) -> Amount {
        let ends = self.ends();
        let holds = Ends { least: ends.least.as_ref().and(holds.least.clone()), most: ends.most.as_ref().and(holds.most.clone()) };
        if ends.inside(&holds) {
            return self.clone();
        }
        let sides = [&holds.least, &holds.most].map(|end| end.clone().map_or(Side::None, Side::Known));
        self.once(Step::Within, sides, |_| Amount::new(self.0.shown.clone(), What::Within(self.clone()), holds))
    }

    /// It and a number more, or less: `n + 3` and 2 more is `n + 5`, and 3
    /// less is `n`.
    pub fn moved(&self, by: &BigInt) -> Amount {
        let (of, by) = match &self.0.what {
            What::Sum { step: Step::Op(BinOp::Add), sides: [Side::Open(of), Side::Known(before)], .. } => (of, before + by),
            What::Sum { step: Step::Op(BinOp::Sub), sides: [Side::Open(of), Side::Known(before)], .. } => (of, by - before),
            _ => (self, by.clone()),
        };
        let (op, by) = if by.is_negative() { (BinOp::Sub, -by) } else { (BinOp::Add, by) };
        match Amount::computed(Step::Op(op), [Side::Open(of.clone()), Side::Known(by)]) {
            Side::Open(amount) => amount,
            _ => unreachable!("an amount and a number are no number"),
        }
    }

    /// Whether it is a parameter by itself, where a type holds it or not.
    pub fn is_given(&self, parameter: &Amount) -> bool {
        match &self.0.what {
            What::Within(of) => of.is_given(parameter),
            _ => self == parameter,
        }
    }

    /// The one amount that is computed from this one so.
    fn once(&self, step: Step, sides: [Side; 2], make: impl FnOnce([Side; 2]) -> Amount) -> Amount {
        let by = (step, sides.each_ref().map(Operand::from));
        if let Some(made) = self.0.computed.borrow().get(&by).and_then(Weak::upgrade) {
            return Amount(made);
        }
        let made = make(sides);
        self.0.computed.borrow_mut().insert(by, Rc::downgrade(&made.0));
        made
    }

    /// The least and the most it may be, by what is known by now.
    pub fn ends(&self) -> Ends {
        let own = || self.0.own.borrow().clone();
        match &self.0.what {
            What::Given | What::Size(..) | What::Any => own(),
            What::Sum { form, .. } => own().and(form.ends()),
            What::Within(of) => own().and(of.ends()),
            What::Step { step, sides, .. } => {
                let now = NARROWED.get();
                if self.0.asked.replace(now) != now {
                    let ends = step.ends(&sides[0].ends(), &sides[1].ends());
                    *self.0.own.borrow_mut() = ends;
                }
                own()
            }
        }
    }

    /// It as a sum of amounts, where all it is computed from is one number.
    fn form(&self) -> Option<Form> {
        match &self.0.what {
            What::Size(_, false) => None,
            What::Given | What::Size(..) | What::Step { whole: true, .. } => {
                Some(Form { terms: vec![(self.clone(), BigInt::one())], constant: BigInt::zero() })
            }
            What::Sum { form, .. } => Some(form.clone()),
            What::Within(of) => of.form(),
            What::Any | What::Step { .. } => None,
        }
    }

    /// Leaves out the numbers that would make it more than this: an instance
    /// that has one is refused for that.
    pub fn limit(&self, most: &BigInt) {
        match &self.0.what {
            What::Given => {
                let mut own = self.0.own.borrow_mut();
                // (where none is left, that is the error)
                let some = own.least.as_ref().is_none_or(|least| least <= most);
                if some && own.most.as_ref().is_none_or(|own| own > most) {
                    own.most = Some(most.clone());
                    NARROWED.set(NARROWED.get() + 1);
                }
            }
            What::Within(of) => of.limit(most),
            What::Sum { form, .. } => {
                for (at, (of, times)) in form.terms.iter().enumerate().filter(|(_, (_, times))| times.is_positive()) {
                    let mut rest = form.clone();
                    rest.terms.remove(at);
                    if let Some(rest) = rest.ends().least {
                        of.limit(&floor(&(most - rest), times));
                    }
                }
            }
            What::Step { step: Step::Op(BinOp::Mul), sides, .. } => {
                let mut limited = self.0.limited.borrow_mut();
                if limited.as_ref().is_some_and(|before| before <= most) {
                    return;
                }
                *limited = Some(most.clone());
                drop(limited);
                for (of, by) in [(&sides[0], &sides[1]), (&sides[1], &sides[0])] {
                    if let (Side::Open(of), Some(by)) = (of, by.ends().least.filter(|by| by.is_positive())) {
                        of.limit(&floor(most, &by));
                    }
                }
            }
            What::Size(..) | What::Any | What::Step { .. } => {}
        }
    }

    /// Whether it is another, or was computed from it.
    pub fn has(&self, other: &Amount) -> bool {
        self.made_of().contains(other)
    }

    /// It and all it was computed from, each once, as they stand in it.
    fn made_of(&self) -> Vec<Amount> {
        let mut all = Vec::new();
        let mut met = HashSet::new();
        let mut todo = vec![self.clone()];
        while let Some(amount) = todo.pop() {
            if !met.insert(Rc::as_ptr(&amount.0)) {
                continue;
            }
            let before = todo.len();
            match &amount.0.what {
                What::Given | What::Any => {}
                What::Size(of, _) => todo.extend(of.iter().cloned()),
                What::Sum { form, .. } => todo.extend(form.terms.iter().map(|(of, _)| of.clone())),
                What::Within(of) => todo.push(of.clone()),
                What::Step { sides, .. } => {
                    todo.extend(sides.iter().filter_map(|side| if let Side::Open(of) = side { Some(of.clone()) } else { None }))
                }
            }
            todo[before..].reverse();
            all.push(amount);
        }
        all
    }

    /// `_`, which an error shows for one that is long and written nowhere,
    /// with what it depends on, for `depends`.
    fn unnamed(&self) -> String {
        let mut names = String::new();
        for of in self.made_of() {
            if let (What::Given | What::Size(..), Some(name)) = (&of.0.what, of.text()) {
                names.push(NAMES);
                names.push_str(name);
            }
        }
        format!("_{names}{END}")
    }

    /// It as an error shows it by itself, where it is short: `n + 1`
    pub fn text(&self) -> Option<&str> {
        self.0.shown.as_deref().map(bare)
    }

    /// Takes the text of the type that has it for how it is written there: of
    /// a parameter its name.
    pub fn write(&self, text: impl FnOnce() -> String) {
        let mut of = self;
        while let What::Within(inner) = &of.0.what {
            of = inner;
        }
        if !matches!(of.0.what, What::Given) {
            self.0.written.get_or_init(text);
        }
    }

    /// It after the `#` of a range: `n`, `(n + 1)`, `min(n, m)`. None where
    /// nothing is known of it, not even what it depends on: the range says
    /// nothing.
    pub fn as_bound(&self) -> Option<String> {
        match (self.0.written.get().filter(|written| written.len() <= WRITTEN), &self.0.shown) {
            (Some(written), _) => Some(format!("({})", bare(written))),
            (None, Some(shown)) => Some(shown.clone()),
            (None, None) => self.made_of().iter().any(|of| matches!(of.0.what, What::Given | What::Size(..))).then(|| self.unnamed()),
        }
    }

    /// It as an error shows it by itself: as it is computed, also where a
    /// type writes it.
    pub fn alone(&self) -> String {
        self.text().map_or_else(|| self.unnamed(), str::to_string)
    }
}

// (what stands before each name after a `_`, and after the last: no source
// has them)
const NAMES: char = '\u{1}';
const END: char = '\u{2}';

/// An error's message, with what each `_` in it depends on said after it:
/// `cannot assign u32#_ to T (_ depends on n or sizeof(T))`.
pub fn depends(message: String) -> String {
    if !message.contains(END) {
        return message;
    }
    let mut parts = message.split(END);
    let mut text = String::new();
    let mut names: Vec<&str> = Vec::new();
    let last = parts.next_back().unwrap_or_default();
    for part in parts {
        let mut after = part.split(NAMES);
        text.push_str(after.next().unwrap_or_default());
        for name in after {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    text.push_str(last);
    if !names.is_empty() {
        text.push_str(&format!(" (_ depends on {})", names.join(" or ")));
    }
    text
}

/// How many whole times a number above 0 goes into another.
fn floor(of: &BigInt, by: &BigInt) -> BigInt {
    if (of % by).is_negative() {
        of / by - 1
    } else {
        of / by
    }
}

/// Without the parentheses around it, if they are.
fn bare(text: &str) -> &str {
    let Some(inner) = text.strip_prefix('(').and_then(|text| text.strip_suffix(')')) else { return text };
    // (`(a) + (b)` is in no pair of its own)
    let mut depth = 0i32;
    let closes = inner.chars().any(|c| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        depth < 0
    });
    if closes {
        text
    } else {
        inner
    }
}

/// The least that `a` is more than `b` by, whatever they are: more than 0
/// where it is more in every instance. None where no such number is known.
pub fn least_more(a: &Side, b: &Side) -> Option<BigInt> {
    let apart = a.ends().least.zip(b.ends().most).map(|(a, b)| a - b);
    let form = a.form().zip(b.form()).and_then(|(a, b)| a.plus(&b, &BigInt::from(-1)));
    // (None is less than each)
    apart.max(form.and_then(|form| form.ends().least))
}

impl Form {
    fn known(constant: BigInt) -> Form {
        Form { terms: Vec::new(), constant }
    }

    /// It and so many of another. None where that is too long.
    fn plus(&self, other: &Form, times: &BigInt) -> Option<Form> {
        let mut sum = self.clone();
        sum.constant += &other.constant * times;
        for (of, n) in &other.terms {
            match sum.terms.iter().position(|(term, _)| term == of) {
                Some(at) => {
                    sum.terms[at].1 += n * times;
                    if sum.terms[at].1.is_zero() {
                        sum.terms.remove(at);
                    }
                }
                None if times.is_zero() => {}
                None => sum.terms.push((of.clone(), n * times)),
            }
        }
        (sum.terms.len() <= MAX_TERMS).then_some(sum)
    }

    fn ends(&self) -> Ends {
        let mut sum = Ends::from(self.constant.clone());
        for (of, times) in &self.terms {
            sum = Step::Op(BinOp::Add).ends(&sum, &of.ends().times(times));
        }
        sum
    }
}

impl From<BigInt> for Ends {
    fn from(n: BigInt) -> Ends {
        Ends { least: Some(n.clone()), most: Some(n) }
    }
}

impl Ends {
    /// What is between the ends of both.
    fn and(self, other: Ends) -> Ends {
        let most = match (self.most, other.most) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        Ends { least: self.least.max(other.least), most }
    }

    fn times(self, by: &BigInt) -> Ends {
        let [least, most] = [self.least, self.most].map(|end| end.map(|end| end * by));
        if by.is_negative() {
            Ends { least: most, most: least }
        } else {
            Ends { least, most }
        }
    }

    /// (An end that is too far out is none.)
    fn near(self) -> Ends {
        let [least, most] = [self.least, self.most].map(|end| end.filter(|end| end.bits() <= FAR));
        Ends { least, most }
    }

    /// Whether each number between these ends is between the others.
    pub fn inside(&self, others: &Ends) -> bool {
        self.clone().and(others.clone()) == *self
    }

    /// Where no number between these ends is between the others: how far
    /// each is, as an error says it.
    pub fn outside(&self, others: &Ends) -> Option<String> {
        let below = |a: &Option<BigInt>, b: &Option<BigInt>| a.as_ref().zip(b.as_ref()).is_some_and(|(a, b)| a < b);
        match self {
            Ends { most: Some(most), .. } if below(&self.most, &others.least) => Some(format!("at most {most}")),
            Ends { least: Some(least), .. } if below(&others.most, &self.least) => Some(format!("at least {least}")),
            _ => None,
        }
    }

    fn positive(&self) -> bool {
        self.least.as_ref().is_some_and(|least| !least.is_negative())
    }
}

impl Side {
    /// Whether it is less than another.
    pub fn below(&self, other: &Side) -> Answer {
        if least_more(other, self).is_some_and(|more| more.is_positive()) {
            Answer::Yes
        } else if least_more(self, other).is_some_and(|more| !more.is_negative()) {
            Answer::No
        } else {
            Answer::Some
        }
    }

    /// It where a type holds the numbers between these ends and no others.
    pub fn fitting(self, holds: &Ends) -> Side {
        match self {
            Side::Open(amount) => Side::Open(amount.fitting(holds)),
            number => number,
        }
    }

    /// It as a number of a type: none for one that no type has.
    pub fn count(self) -> Option<Count> {
        match self {
            Side::Known(n) => n.to_u128().map(Count::from),
            Side::Open(amount) => Some(Count::Open(amount)),
            Side::Real(..) | Side::None => None,
        }
    }

    pub fn ends(&self) -> Ends {
        match self {
            Side::Known(n) => Ends::from(n.clone()),
            Side::Open(amount) => amount.ends(),
            Side::Real(..) | Side::None => Ends::default(),
        }
    }

    fn form(&self) -> Option<Form> {
        match self {
            Side::Known(n) => Some(Form::known(n.clone())),
            Side::Open(amount) => amount.form(),
            Side::Real(..) => None,
            Side::None => Some(Form::known(BigInt::zero())),
        }
    }
}

impl Step {
    /// What the step gives where that is one of its sides, or 0 whatever
    /// the other is.
    fn same(self, a: &Side, b: &Side) -> Option<Side> {
        let is = |side: &Side, n: u32| matches!(side, Side::Known(known) if *known == BigInt::from(n));
        let more = |a: &Side, b: &Side| least_more(a, b).is_some_and(|by| !by.is_negative());
        match self {
            Step::Op(BinOp::Add | BinOp::Sub | BinOp::Shl | BinOp::Shr) if is(b, 0) => Some(a.clone()),
            Step::Op(BinOp::Add) if is(a, 0) => Some(b.clone()),
            Step::Op(BinOp::Mul | BinOp::Div) if is(b, 1) => Some(a.clone()),
            Step::Op(BinOp::Mul) if is(a, 1) => Some(b.clone()),
            Step::Op(BinOp::Mul) if is(a, 0) => Some(a.clone()),
            Step::Op(BinOp::Mul) if is(b, 0) => Some(b.clone()),
            // (the one that is less, or more, whatever they are)
            Step::Min if more(b, a) => Some(a.clone()),
            Step::Min if more(a, b) => Some(b.clone()),
            Step::Max if more(a, b) => Some(a.clone()),
            Step::Max if more(b, a) => Some(b.clone()),
            _ => None,
        }
    }

    /// What it gives as a sum: a sum, a difference, and a product with a
    /// constant.
    fn sum(self, a: &Form, b: &Form) -> Option<Form> {
        let nothing = Form::known(BigInt::zero());
        match self {
            Step::Op(BinOp::Add) => a.plus(b, &BigInt::one()),
            Step::Op(BinOp::Sub) => a.plus(b, &BigInt::from(-1)),
            Step::Neg => nothing.plus(a, &BigInt::from(-1)),
            Step::Op(BinOp::Mul) if b.terms.is_empty() => nothing.plus(a, &b.constant),
            Step::Op(BinOp::Mul) if a.terms.is_empty() => nothing.plus(b, &a.constant),
            _ => None,
        }
    }

    /// The least and the most it gives for two numbers between these ends.
    fn ends(self, a: &Ends, b: &Ends) -> Ends {
        let both = |x: &Option<BigInt>, y: &Option<BigInt>, give: fn(&BigInt, &BigInt) -> BigInt| Some(give(x.as_ref()?, y.as_ref()?));
        let positive = a.positive() && b.positive();
        // Of what is any number between the ends, by the four of them
        let of_ends = |give: fn(&BigInt, &BigInt) -> BigInt| {
            let all = [
                both(&a.least, &b.least, give),
                both(&a.least, &b.most, give),
                both(&a.most, &b.least, give),
                both(&a.most, &b.most, give),
            ];
            let all: Option<Vec<BigInt>> = all.into_iter().collect();
            all.map_or(Ends::default(), |all| Ends { least: all.iter().min().cloned(), most: all.into_iter().max() })
        };
        // (a shift past every number is not worked out)
        let few = |by: &BigInt| by.to_u64().filter(|&by| by <= 4 * FAR);
        let shifted =
            |of: &Option<BigInt>, by: &Option<BigInt>, give: fn(&BigInt, u64) -> BigInt| Some(give(of.as_ref()?, few(by.as_ref()?)?));
        let zero = || Some(BigInt::zero());
        let ends = match self {
            Step::Op(BinOp::Add) => Ends { least: both(&a.least, &b.least, |a, b| a + b), most: both(&a.most, &b.most, |a, b| a + b) },
            Step::Op(BinOp::Sub) => Ends { least: both(&a.least, &b.most, |a, b| a - b), most: both(&a.most, &b.least, |a, b| a - b) },
            Step::Neg => a.clone().times(&BigInt::from(-1)),
            Step::Abs if a.positive() => a.clone(),
            Step::Abs => Ends { least: zero(), most: both(&a.least, &a.most, |least, most| most.clone().max(-least)) },
            Step::Op(BinOp::Mul) if positive => {
                Ends { least: both(&a.least, &b.least, |a, b| a * b), most: both(&a.most, &b.most, |a, b| a * b) }
            }
            Step::Op(BinOp::Mul) => of_ends(|a, b| a * b),
            // (what is divided by 0 traps, and gives no number)
            Step::Op(BinOp::Div | BinOp::Rem)
                if b.least.as_ref().is_some_and(Zero::is_zero) && b.most.as_ref().is_none_or(|b| !b.is_zero()) =>
            {
                return self.ends(a, &Ends { least: Some(BigInt::one()), most: b.most.clone() });
            }
            Step::Op(BinOp::Div) if b.least.as_ref().is_none_or(|least| !least.is_positive()) => Ends::default(),
            Step::Op(BinOp::Div) if positive => {
                Ends { least: both(&a.least, &b.most, |a, b| a / b).or(zero()), most: both(&a.most, &b.least, |a, b| a / b) }
            }
            Step::Op(BinOp::Div) => of_ends(|a, b| a / b),
            Step::Op(BinOp::Rem) if positive && b.least.as_ref().is_some_and(Signed::is_positive) => {
                let below = b.most.as_ref().map(|most| most - 1);
                Ends { least: zero(), most: a.clone().and(Ends { least: None, most: below }).most }
            }
            Step::Op(BinOp::Shl) if positive => {
                let least = shifted(&a.least, &b.least, |a, by| a << by).or(a.least.clone());
                Ends { least, most: shifted(&a.most, &b.most, |a, by| a << by) }
            }
            Step::Op(BinOp::Shr) if positive => {
                let least = shifted(&a.least, &b.most, |a, by| a >> by).or(zero());
                let most =
                    if b.least.as_ref().is_some_and(|by| few(by).is_none()) { zero() } else { shifted(&a.most, &b.least, |a, by| a >> by) };
                Ends { least, most }
            }
            Step::Op(BinOp::BitAnd) if positive => Ends { least: zero(), most: a.clone().and(b.clone()).most },
            // (as many bits as the longer of the two has)
            Step::Op(BinOp::BitOr | BinOp::BitXor) if positive => {
                Ends { least: zero(), most: both(&a.most, &b.most, |a, b| (BigInt::one() << a.bits().max(b.bits())) - 1) }
            }
            Step::Min => Ends { least: both(&a.least, &b.least, |a, b| a.min(b).clone()), most: a.clone().and(b.clone()).most },
            Step::Max => Ends { least: a.least.clone().max(b.least.clone()), most: both(&a.most, &b.most, |a, b| a.max(b).clone()) },
            Step::Op(_) | Step::Complement(_) | Step::Float(..) | Step::Cast(..) | Step::Within => Ends::default(),
        };
        ends.near()
    }

    fn shown(self, a: &Side, b: &Side) -> Option<String> {
        let shown = |side: &Side| match side {
            Side::Known(n) if n.is_negative() => Some(format!("({n})")),
            Side::Known(n) => Some(n.to_string()),
            Side::Open(amount) => amount.0.shown.clone(),
            Side::Real(..) => None,
            Side::None => Some(String::new()),
        };
        let (a, b) = (shown(a)?, shown(b)?);
        let text = match self {
            Step::Op(op) => format!("({a} {} {b})", op.text()),
            Step::Neg => format!("(-{a})"),
            Step::Abs => format!("abs({a})"),
            Step::Min => format!("min({a}, {b})"),
            Step::Max => format!("max({a}, {b})"),
            Step::Complement(_) | Step::Float(..) | Step::Cast(..) | Step::Within => return None,
        };
        (text.len() <= SHOWN).then_some(text)
    }
}

impl From<&Count> for Side {
    fn from(count: &Count) -> Side {
        match count {
            Count::Known(n) => Side::Known(BigInt::from(n.get())),
            Count::Open(amount) => Side::Open(amount.clone()),
        }
    }
}

// (one amount is one place in memory: what is computed is found again at what
// it was computed from, for as long as something holds it)

impl PartialEq for Amount {
    fn eq(&self, other: &Amount) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Amount {}

impl Hash for Amount {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Rc::as_ptr(&self.0).hash(state);
    }
}

/// As the source writes it, where a type has it, and `_` for a long one that
/// is written nowhere.
impl fmt::Display for Amount {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.0.written.get() {
            Some(written) => f.write_str(written),
            None => f.write_str(&self.alone()),
        }
    }
}

impl fmt::Debug for Amount {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{self}")
    }
}

#[cfg(test)]
mod tests {
    use super::super::types::{Class, TyKind, Types};
    use super::*;

    fn step(op: BinOp, a: &Amount, by: impl Into<Side>) -> Amount {
        match Amount::computed(Step::Op(op), [Side::Open(a.clone()), by.into()]) {
            Side::Open(amount) => amount,
            side => panic!("{side:?} is known"),
        }
    }

    impl From<i64> for Side {
        fn from(n: i64) -> Side {
            Side::Known(n.into())
        }
    }

    impl From<&Amount> for Side {
        fn from(of: &Amount) -> Side {
            Side::Open(of.clone())
        }
    }

    fn below(name: &str, most: i64) -> Amount {
        let amount = Amount::given(name);
        amount.between(ends(0, most));
        amount
    }

    fn ends(least: i64, most: i64) -> Ends {
        Ends { least: Some(least.into()), most: Some(most.into()) }
    }

    fn more(a: impl Into<Side>, b: impl Into<Side>) -> Option<i64> {
        least_more(&a.into(), &b.into()).map(|by| by.to_i64().expect("a small number"))
    }

    #[test]
    fn one_operation_on_one_amount_is_one_amount() {
        let (n, m) = (Amount::given("n"), Amount::given("n"));
        assert!(n != m);
        let more = step(BinOp::Add, &n, 1);
        assert_eq!(more, step(BinOp::Add, &n, 1));
        assert!(more != step(BinOp::Add, &m, 1) && more != step(BinOp::Add, &n, 2) && more != step(BinOp::Sub, &n, 1));
        assert_eq!(step(BinOp::Mul, &more, 2), step(BinOp::Mul, &more, 2));
        assert_eq!(more.fitting(&ends(0, 9)), more.fitting(&ends(0, 9)));
        // (nothing else holds `n + m`)
        let of_three = || step(BinOp::Add, &step(BinOp::Add, &n, &m), &Amount::size(None, Vec::new(), None));
        let three = |k: &Amount| step(BinOp::Add, &step(BinOp::Add, &n, &m), k);
        let once = three(&more);
        let _others: Vec<Amount> = (0..100).map(|_| of_three()).collect();
        assert_eq!(three(&more), once);
        let shown = step(BinOp::Mul, &more, -2);
        assert_eq!((shown.to_string().as_str(), shown.as_bound().as_deref()), ("(n + 1) * (-2)", Some("((n + 1) * (-2))")));
        // (one that is long is not written out, but where a type writes it)
        let long = (0..5).fold(n, |of, _| step(BinOp::Add, &of, 1000));
        assert_eq!((long.text(), long.to_string(), long.as_bound()), (None, long.unnamed(), Some(long.unnamed())));
        let both = step(BinOp::Sub, &long, &Amount::given("m"));
        assert_eq!(depends(format!("{long} to {}", both.as_bound().unwrap())), "_ to _ (_ depends on n or m)");
        long.write(|| "n + size".to_string());
        assert_eq!((long.to_string().as_str(), long.as_bound().as_deref(), long.text()), ("n + size", Some("(n + size)"), None));
    }

    /// Every step there is, each in the types that make it another. (One that
    /// is left out is an error of the matches.)
    fn steps() -> Vec<Step> {
        const TYPES: [TyId; 6] = [TyId::U8, TyId::I8, TyId::U16, TyId::F32, TyId::F64, TyId::NONE];
        use BinOp::*;
        let ops = [Add, Sub, Mul, Div, Rem, BitAnd, BitOr, BitXor, Shl, Shr, Rotl, Rotr, Eq, Ne, Lt, Le, Gt, Ge, And, Or, Coalesce];
        let hows = [Conversion::Widen, Conversion::Convert, Conversion::Whole, Conversion::Bits, Conversion::Within];
        let floats = [FloatStep::Neg, FloatStep::Abs, FloatStep::Min, FloatStep::Max, FloatStep::Copysign];
        let _all = |step: Step| match step {
            Step::Neg | Step::Abs | Step::Min | Step::Max | Step::Complement(_) | Step::Within => {}
            Step::Cast(Conversion::Widen | Conversion::Convert | Conversion::Whole | Conversion::Bits | Conversion::Within, _) => {}
            Step::Float(FloatStep::Neg | FloatStep::Abs | FloatStep::Min | FloatStep::Max | FloatStep::Copysign, _) => {}
            Step::Op(op) | Step::Float(FloatStep::Op(op), _) => match op {
                Add | Sub | Mul | Div | Rem | BitAnd | BitOr | BitXor | Shl | Shr | Rotl | Rotr => {}
                Eq | Ne | Lt | Le | Gt | Ge | And | Or | Coalesce => {}
            },
        };
        let mut all = vec![Step::Neg, Step::Abs, Step::Min, Step::Max, Step::Within];
        all.extend(ops.map(Step::Op));
        for ty in TYPES {
            all.push(Step::Complement(ty));
            all.extend(hows.map(|how| Step::Cast(how, ty)));
            all.extend(floats.into_iter().chain(ops.map(FloatStep::Op)).map(|step| Step::Float(step, ty)));
        }
        all
    }

    /// Each that is computed is found again by what it is computed from, and
    /// by nothing else: a step in another type is another number, and so is
    /// one on another constant, 0.0 and -0.0 among them.
    #[test]
    fn what_is_asked_twice_is_one_amount() {
        let (n, m) = (below("n", 9), below("m", 9));
        let real = |value: f64| Side::Real(value.to_bits(), (value as f32).to_bits());
        let others = [Side::None, 3.into(), (-3).into(), real(0.0), real(-0.0), real(f64::NAN), (&m).into(), (&n).into()];
        // (by its place in memory, and the amount, which is there for so long)
        let mut met = HashMap::new();
        for step in steps() {
            for other in &others {
                for sides in [[Side::from(&n), other.clone()], [other.clone(), Side::from(&n)]] {
                    let once = Amount::computed(step, sides.clone());
                    assert_eq!(once, Amount::computed(step, sides.clone()), "{step:?} {sides:?}");
                    let Side::Open(once) = once else { continue };
                    if once == n || once == m {
                        continue;
                    }
                    let place = Rc::as_ptr(&once.0);
                    if let Some((_, before)) = met.insert(place, (once, (step, sides.clone()))) {
                        // (`n + n` has one way to be written, with n on either side)
                        assert_eq!(before, (step, sides));
                    }
                }
            }
        }
        assert!(met.len() > 2000, "{}", met.len());
    }

    /// Every kind of amount is found again by who asks for it again: that of a
    /// parameter in what its name stands for, a size with its type, one of
    /// which nothing is known in an `Unknown`, and each that is computed in
    /// what it is computed from. (One that is left out is an error of the
    /// match.)
    #[test]
    fn each_kind_of_amount_is_found_again() {
        let mut types = Types::default();
        let [t, u] = ["T", "U"].map(|name| types.intern(TyKind::Param { name: name.into(), class: Some(Class::Int), of: 0 }));
        let size = |ty: TyId| match types.size(ty) {
            Count::Open(size) => size,
            Count::Known(size) => panic!("{size:?}"),
        };
        let (n, unknown) = (below("n", 9), Unknown::default());
        let kinds: [&dyn Fn() -> Amount; 6] =
            [&|| n.clone(), &|| size(t), &|| unknown.of(t), &|| step(BinOp::Add, &size(t), &n), &|| step(BinOp::Rem, &size(t), 2), &|| {
                size(t).fitting(&ends(0, 5))
            }];
        for (kind, asked) in kinds.into_iter().enumerate() {
            let (once, again) = (asked(), asked());
            assert_eq!(once, again);
            let of = match &once.0.what {
                What::Given => 0,
                What::Size(..) => 1,
                What::Any => 2,
                What::Sum { .. } => 3,
                What::Step { .. } => 4,
                What::Within(_) => 5,
            };
            assert_eq!(of, kind);
        }
        assert!(size(t) != size(u) && unknown.of(t) != unknown.of(u));
        // (a cast to either type is in that type, and not in one of its size)
        let cast = |ty: TyId| Amount::computed(Step::Cast(Conversion::Convert, ty), [300.into(), (&size(t)).into()]);
        assert!(cast(t) == cast(t) && cast(t) != cast(u));
    }

    /// What is computed of floats is one amount, and nothing is worked out of
    /// it: what it is less itself is no 0 for a NaN, and no sum is another in
    /// another order.
    #[test]
    fn nothing_cancels_in_what_is_computed_of_floats() {
        let (n, m) = (below("n", 9), below("m", 9));
        for step in steps().into_iter().filter(|step| matches!(step, Step::Float(..))) {
            let Side::Open(x) = Amount::computed(step, [(&n).into(), (&m).into()]) else { panic!("{step:?}") };
            assert_eq!((more(&x, &x), x.ends()), (None, Ends::default()), "{step:?}");
            let less = Amount::computed(Step::Float(FloatStep::Op(BinOp::Sub), TyId::F64), [(&x).into(), (&x).into()]);
            assert!(matches!(less, Side::Open(_)));
        }
        let plus = |a: &Amount, b: &Amount| match Amount::computed(Step::Float(FloatStep::Op(BinOp::Add), TyId::F32), [a.into(), b.into()])
        {
            Side::Open(sum) => sum,
            side => panic!("{side:?}"),
        };
        assert!(plus(&plus(&n, &m), &n) != plus(&n, &plus(&m, &n)) && plus(&n, &m) != plus(&m, &n));
    }

    #[test]
    fn two_amounts_are_compared_by_their_difference() {
        let (n, m) = (below("n", 255), below("m", 255));
        assert_eq!((more(&step(BinOp::Add, &n, 1), &n), more(&n, &step(BinOp::Add, &n, 1))), (Some(1), Some(-1)));
        assert_eq!((more(&step(BinOp::Add, &n, &m), &step(BinOp::Add, &m, &n)), more(&n, &m)), (Some(0), Some(-255)));
        let twice = step(BinOp::Add, &n, &n);
        assert_eq!(more(&step(BinOp::Mul, &n, 2), &twice), Some(0));
        assert_eq!(Amount::computed(Step::Op(BinOp::Sub), [(&twice).into(), (&twice).into()]), Side::from(0));
        let once = step(BinOp::Add, &n, 1);
        assert_eq!((once.moved(&(-1).into()), once.moved(&2.into()), n.moved(&1.into())), (n.clone(), step(BinOp::Add, &n, 3), once));
        // What is no sum is a number of its own, the same wherever it is
        let half = step(BinOp::Div, &n, 2);
        assert_eq!((half.ends(), more(&step(BinOp::Add, &half, 1), &half), more(&half, &n)), (ends(0, 127), Some(1), Some(-255)));
        // The size of a type is one number, and what nothing is known of may
        // stand for more than one
        let (size, other) = (Amount::size(None, Vec::new(), Some(1.into())), Unknown::default().of("x"));
        assert_eq!((more(&size, &size), more(&size, 0), more(&other, &other)), (Some(0), Some(1), None));
        // The less of two, where one is whatever they are
        let less = |a: &Amount, b: &Amount| Amount::computed(Step::Min, [a.into(), b.into()]);
        assert_eq!(less(&step(BinOp::Add, &n, 1), &n), Side::from(&n));
        assert_eq!(less(&n, &m), less(&n, &m));
        assert!(less(&n, &m) != Side::from(&n));
    }

    #[test]
    fn amounts_computed_from_each_other_hold_no_ring() {
        let (n, m) = (below("n", 255), below("m", 10));
        let made = [step(BinOp::Mul, &n, &m), step(BinOp::Mul, &m, &n), step(BinOp::Mul, &n, &n), n.fitting(&ends(0, 5))];
        assert_eq!(made[0], step(BinOp::Mul, &n, &m));
        let places = [&n, &m].map(|amount| Rc::downgrade(&amount.0));
        drop((n, m, made));
        assert!(places.iter().all(|place| place.upgrade().is_none()));
    }

    #[test]
    fn the_ends_of_what_is_computed() {
        let (n, m) = (below("n", 255), below("m", 10));
        let more = step(BinOp::Add, &m, 1);
        for (op, by, least, most) in [
            (BinOp::Add, Side::from(&m), 0, 265),
            (BinOp::Sub, Side::from(&m), -10, 255),
            (BinOp::Mul, Side::from(&m), 0, 2550),
            (BinOp::Mul, Side::from(-2), -510, 0),
            (BinOp::Div, Side::from(&more), 0, 255),
            (BinOp::Rem, Side::from(&more), 0, 10),
            (BinOp::Shl, Side::from(&m), 0, 255 << 10),
            (BinOp::Shr, Side::from(4), 0, 15),
            (BinOp::BitAnd, Side::from(&m), 0, 10),
        ] {
            assert_eq!(step(op, &n, by.clone()).ends(), ends(least, most), "{op:?} {by:?}");
        }
        assert_eq!(step(BinOp::Div, &n, &m).ends(), ends(0, 255));
        assert_eq!(step(BinOp::Div, &n, &below("zero", 0)).ends(), Ends::default());
        let less = step(BinOp::Sub, &n, 300);
        assert_eq!(less.fitting(&ends(-100, 5)).ends(), ends(-100, -45));
        assert_eq!(less.ends().outside(&ends(0, 5)).as_deref(), Some("at most -45"));
        assert_eq!((more.ends().outside(&ends(-9, 0)).as_deref(), more.ends().outside(&ends(11, 12))), (Some("at least 1"), None));
    }

    #[test]
    fn an_end_that_is_too_far_out_is_none() {
        let mut amount = below("n", 255);
        let mut bits = Vec::new();
        for _ in 0..12 {
            bits.push(amount.ends().most.map(|most| most.bits()));
            amount = step(BinOp::Mul, &amount, &amount);
        }
        let known = [8, 16, 32, 64, 128, 256, 512, 1024].map(Some);
        assert_eq!((&bits[..8], &bits[8..]), (&known[..], &[None; 4][..]));
    }

    #[test]
    fn what_no_memory_holds_leaves_numbers_out() {
        let (n, m) = (below("n", 255), below("m", 255));
        let half = step(BinOp::Div, &n, 2);
        step(BinOp::Add, &step(BinOp::Mul, &n, 4), 8).limit(&48.into());
        assert_eq!((n.ends(), half.ends()), (ends(0, 10), ends(0, 5)));
        let product = step(BinOp::Mul, &step(BinOp::Add, &n, 2), &m);
        product.limit(&100.into());
        assert_eq!(m.ends(), ends(0, 50));
        // (where none is left it is an error, which is another's to say)
        m.limit(&(-1).into());
        assert_eq!(m.ends(), ends(0, 50));
    }
}
