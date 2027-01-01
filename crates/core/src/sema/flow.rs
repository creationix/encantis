//! What is known at a place in a body: which variables have a value, and
//! what comparisons have said of the values there (`sema/proof.rs` has the
//! rules; this is where what they say is kept).
//!
//! A fact is about values, not about variables. Each register of a
//! variable holds a value, which has a number (`Value`), and a write gives
//! the register a new one, so nothing has to be taken back when a variable
//! is written: what was known is known of a value that no read finds any
//! more. Where two paths meet, a register that holds one value on both
//! holds it still, with what both paths know of it, and one that does not
//! holds a new value, of which is known what is known of both.
//!
//! The maps are persistent: a copy shares everything with the map it is
//! made from, and two maps are met, or compared, in the time their
//! difference takes. So a body's cost does not grow with what is known in
//! it.
//!
//! An expression that reads a register or memory says when it does
//! (`When`): the value it read is what was held there then, whatever has
//! been written since. So what an expression is can be asked at any time,
//! and is never what a register holds by the time it is asked.

use std::collections::HashMap;
use std::rc::Rc;

use super::count::Count;
use super::hir::LocalId;

/// The number of a value.
pub type Value = u32;

/// The first of the numbers given to values that a write or a meeting of
/// paths makes. A register that nothing has written holds the value of its
/// own number, below this.
pub const FIRST_MADE: Value = 1 << 30;

/// What stands for a place that no comparison narrows, a global or a
/// signed variable. It is no value: what is said of it is there for an
/// error to say that the place was compared, and nothing that a proof asks
/// can be asked of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stand(u32);

impl Stand {
    /// The `n`th of a function.
    pub fn nth(n: usize) -> Stand {
        Stand(n as u32)
    }
}

/// A map from numbers to what is known, shared by its copies.
#[derive(Debug)]
pub struct Trie<V> {
    root: Option<Rc<Node<V>>>,
}

#[derive(Debug)]
enum Node<V> {
    /// By the next four bits of the number
    Inner([Option<Rc<Node<V>>>; 16]),
    Leaf(V),
}

/// How many steps of four bits a number is.
const DEPTH: u32 = 8;

impl<V> Clone for Trie<V> {
    fn clone(&self) -> Self {
        Trie { root: self.root.clone() }
    }
}

impl<V> Default for Trie<V> {
    fn default() -> Self {
        Trie { root: None }
    }
}

fn nibble(key: u32, depth: u32) -> usize {
    ((key >> (4 * (DEPTH - 1 - depth))) & 15) as usize
}

impl<V: Clone> Trie<V> {
    pub fn get(&self, key: u32) -> Option<&V> {
        let mut node = self.root.as_ref()?;
        for depth in 0..DEPTH {
            match &**node {
                Node::Inner(children) => node = children[nibble(key, depth)].as_ref()?,
                Node::Leaf(_) => return None,
            }
        }
        match &**node {
            Node::Leaf(value) => Some(value),
            Node::Inner(_) => None,
        }
    }

    /// The map with `key` set, or taken out where `value` is none.
    pub fn set(&mut self, key: u32, value: Option<V>) {
        self.root = Self::with(self.root.as_ref(), key, 0, value);
    }

    fn with(node: Option<&Rc<Node<V>>>, key: u32, depth: u32, value: Option<V>) -> Option<Rc<Node<V>>> {
        if depth == DEPTH {
            return value.map(|value| Rc::new(Node::Leaf(value)));
        }
        let mut children: [Option<Rc<Node<V>>>; 16] = match node.map(|node| &**node) {
            Some(Node::Inner(children)) => children.clone(),
            _ => Default::default(),
        };
        let at = nibble(key, depth);
        children[at] = Self::with(children[at].as_ref(), key, depth + 1, value);
        children.iter().any(Option::is_some).then(|| Rc::new(Node::Inner(children)))
    }

    /// The map with `count` keys from `first` on set, each to what `value`
    /// gives for it.
    pub fn set_run(&mut self, first: u32, count: u32, value: &impl Fn(u32) -> V) {
        if count > 0 {
            let run = (u64::from(first), u64::from(first) + u64::from(count));
            self.root = Some(Self::with_run(self.root.as_ref(), 0, 0, run, value));
        }
    }

    fn with_run(node: Option<&Rc<Node<V>>>, low: u64, depth: u32, run: (u64, u64), value: &impl Fn(u32) -> V) -> Rc<Node<V>> {
        if depth == DEPTH {
            return Rc::new(Node::Leaf(value(low as u32)));
        }
        let mut children: [Option<Rc<Node<V>>>; 16] = match node.map(|node| &**node) {
            Some(Node::Inner(children)) => children.clone(),
            _ => Default::default(),
        };
        let each = 1u64 << (4 * (DEPTH - 1 - depth));
        for (i, child) in children.iter_mut().enumerate() {
            let low = low + i as u64 * each;
            if low < run.1 && low + each > run.0 {
                *child = Some(Self::with_run(child.as_ref(), low, depth + 1, run, value));
            }
        }
        Rc::new(Node::Inner(children))
    }

    /// Whether two maps are one: a copy that nothing was set in since.
    fn is(&self, other: &Self) -> bool {
        match (&self.root, &other.root) {
            (None, None) => true,
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }

    /// The numbers that have something, where they are at most `limit`: none
    /// where they are more, which is seen after as many.
    pub fn keys_within(&self, limit: usize) -> Option<Vec<u32>> {
        fn walk<V>(node: &Node<V>, key: u32, limit: usize, keys: &mut Vec<u32>) -> bool {
            match node {
                Node::Leaf(_) => {
                    keys.push(key);
                    keys.len() <= limit
                }
                Node::Inner(children) => {
                    let mut children = children.iter().enumerate();
                    children.all(|(i, child)| child.as_ref().is_none_or(|child| walk(child, key << 4 | i as u32, limit, keys)))
                }
            }
        }
        let mut keys = Vec::new();
        self.root.as_ref().is_none_or(|root| walk(root, 0, limit, &mut keys)).then_some(keys)
    }

    /// Each number that two maps have something else of, or only one of
    /// them something. What is shared between the two is not looked at.
    pub fn differing(&self, other: &Self, visit: &mut impl FnMut(u32))
    where
        V: PartialEq,
    {
        Self::differ(self.root.as_ref(), other.root.as_ref(), 0, visit);
    }

    fn differ(a: Option<&Rc<Node<V>>>, b: Option<&Rc<Node<V>>>, key: u32, visit: &mut impl FnMut(u32))
    where
        V: PartialEq,
    {
        let children = |node: Option<&Rc<Node<V>>>, i: usize| match node.map(|node| &**node) {
            Some(Node::Inner(children)) => children[i].clone(),
            _ => None,
        };
        match (a, b) {
            (None, None) => {}
            (Some(a), Some(b)) if Rc::ptr_eq(a, b) => {}
            _ => match (a.map(|a| &**a), b.map(|b| &**b)) {
                (Some(Node::Leaf(a)), Some(Node::Leaf(b))) if a == b => {}
                (Some(Node::Leaf(_)), _) | (_, Some(Node::Leaf(_))) => visit(key),
                _ => {
                    for i in 0..16 {
                        Self::differ(children(a, i).as_ref(), children(b, i).as_ref(), key << 4 | i as u32, visit);
                    }
                }
            },
        }
    }

    /// What two maps make where two paths meet: `both` says what is known
    /// of a number that both have something of, and `one` of a number that
    /// only one has (and whether that is this map, with the number). What
    /// is shared between the two is not looked at.
    pub fn meet(&self, other: &Self, both: &mut impl FnMut(&V, &V) -> Option<V>, one: &mut impl FnMut(u32, &V, bool) -> Option<V>) -> Self {
        Trie { root: Self::met(self.root.as_ref(), other.root.as_ref(), 0, both, one) }
    }

    fn met(
        a: Option<&Rc<Node<V>>>,
        b: Option<&Rc<Node<V>>>,
        key: u32,
        both: &mut impl FnMut(&V, &V) -> Option<V>,
        one: &mut impl FnMut(u32, &V, bool) -> Option<V>,
    ) -> Option<Rc<Node<V>>> {
        match (a, b) {
            (None, None) => None,
            (Some(a), Some(b)) if Rc::ptr_eq(a, b) => Some(a.clone()),
            (Some(only), None) | (None, Some(only)) => match &**only {
                Node::Leaf(value) => one(key, value, a.is_some()).map(|value| Rc::new(Node::Leaf(value))),
                Node::Inner(children) => {
                    let children: [Option<Rc<Node<V>>>; 16] = std::array::from_fn(|i| {
                        let child = children[i].as_ref();
                        let (a, b) = if a.is_some() { (child, None) } else { (None, child) };
                        Self::met(a, b, key << 4 | i as u32, both, one)
                    });
                    children.iter().any(Option::is_some).then(|| Rc::new(Node::Inner(children)))
                }
            },
            (Some(a), Some(b)) => match (&**a, &**b) {
                (Node::Leaf(a), Node::Leaf(b)) => both(a, b).map(|value| Rc::new(Node::Leaf(value))),
                (Node::Inner(a), Node::Inner(b)) => {
                    let children: [Option<Rc<Node<V>>>; 16] =
                        std::array::from_fn(|i| Self::met(a[i].as_ref(), b[i].as_ref(), key << 4 | i as u32, both, one));
                    children.iter().any(Option::is_some).then(|| Rc::new(Node::Inner(children)))
                }
                // (every number is as many steps long)
                _ => None,
            },
        }
    }
}

/// What is known of the values at a place in a body: which value each
/// register holds, and what comparisons have said of the values and of
/// the sums of them (`sema/proof.rs` gives a sum its number).
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// The value each register holds that has been written, or met on two
    /// paths with two values: by the register's number
    values: Trie<Value>,
    /// The most a value or a sum is known to be
    most: Trie<Count>,
    /// The least it is known to be, where that is more than 0
    least: Trie<Count>,
    /// That one sum is at most another, by the number of the pair: and
    /// whether it is known to be less
    order: Trie<bool>,
    /// The same of a pair for some number, in the look at a generic's
    /// declaration: what one of two paths that met said, and the other
    /// knows for some number (`x + n < len` on one and `x + 2 < len` on
    /// the other)
    some: Trie<bool>,
    /// The most a sum is known to be since a fill or a copy of as many
    /// elements ran, which tests that or was proven it: what a proof may
    /// use, and no range of a variable
    filled: Trie<Count>,
    /// The most a value is by the width of the unsigned type it was read
    /// with, where a signed variable was given it: no type of its own says
    /// so there (`Checker::most_by_width`)
    wide: Trie<Count>,
    /// The bytes of the elements of a slice that the sum is the length of,
    /// the widest such: as many elements are in memory
    lengths: Trie<u64>,
    /// The most a comparison said that a place is which it does not narrow
    compared: Trie<Count>,
    /// The number of what memory holds: a store or a call gives it a new one
    memory: Value,
    /// The number of what the globals hold: an assignment to one or a call
    /// gives it a new one
    globals: Value,
}

/// What the registers, memory and the globals hold at a place in a body.
#[derive(Clone, Debug)]
pub struct Held {
    values: Trie<Value>,
    memory: Value,
    globals: Value,
}

impl Held {
    pub fn value(&self, register: u32) -> Value {
        self.values.get(register).copied().unwrap_or(register)
    }

    pub fn memory(&self) -> Value {
        self.memory
    }

    pub fn globals(&self) -> Value {
        self.globals
    }

    /// Each register that holds another value at another place.
    pub fn differing(&self, other: &Held, visit: &mut impl FnMut(u32)) {
        self.values.differing(&other.values, &mut |register| {
            // (one that nothing has written holds the value of its number)
            if self.value(register) != other.value(register) {
                visit(register);
            }
        });
    }
}

/// The numbers of the registers of a function's variables. A variable has
/// one for each of its registers, one after another, from the first time
/// that it is read or given something that is known, so that a write of it
/// after that is said of each. Before that nothing is known of it.
///
/// A function and those nested in it have no number twice, as the value of
/// a register that nothing has written is its number.
#[derive(Debug, Default)]
pub struct Registers {
    /// The numbers below this are of other functions
    from: u32,
    /// The number of the first register of each variable that has them,
    /// and how many it has
    first: HashMap<LocalId, (u32, u32)>,
    /// The same, from the lowest number on
    runs: Vec<(u32, LocalId, u32)>,
    /// In a nested function: the registers of a captured variable that are
    /// the ones of the function around it, by the number that each would
    /// have here
    shared: HashMap<u32, u32>,
}

impl Registers {
    /// The number of a register of a variable, where it has one.
    pub fn of(&self, local: LocalId, index: u32) -> Option<u32> {
        let own = self.first.get(&local).filter(|(_, count)| index < *count).map(|(first, _)| first + index)?;
        Some(self.shared.get(&own).copied().unwrap_or(own))
    }

    /// Those of a function nested in the one that has these.
    pub fn nested(&self) -> Registers {
        Registers { from: self.next(), ..Registers::default() }
    }

    /// The next variable here has its numbers after those of a function
    /// nested in this one, or around it.
    pub fn goes_on_after(&mut self, other: &Registers) {
        self.from = other.next();
    }

    /// A register of a captured variable is the one of the function around
    /// this one that has the number there.
    pub fn share(&mut self, local: LocalId, index: u32, theirs: u32) {
        if let Some((first, _)) = self.first.get(&local) {
            self.shared.insert(first + index, theirs);
        }
    }

    fn next(&self) -> u32 {
        self.runs.last().map_or(0, |(first, _, count)| first + count).max(self.from)
    }

    /// The number of the first register of a variable of `count`: none
    /// where there are more than a function has, and it is refused where
    /// they are counted.
    pub fn number(&mut self, local: LocalId, count: u64) -> Option<u32> {
        if let Some(&(first, _)) = self.first.get(&local) {
            return Some(first);
        }
        let next = self.next();
        if count > super::size::MAX_FUNCTION_REGISTERS || u64::from(next) + count > u64::from(FIRST_MADE) {
            return None;
        }
        self.first.insert(local, (next, count as u32));
        self.runs.push((next, local, count as u32));
        Some(next)
    }

    /// The variable that a register is of, and which of its registers.
    pub fn owner(&self, register: u32) -> Option<(LocalId, u32)> {
        let after = self.runs.partition_point(|(first, ..)| *first <= register);
        let &(first, local, count) = self.runs.get(after.checked_sub(1)?)?;
        (register - first < count).then_some((local, register - first))
    }
}

/// When a register, memory or a global is read: a number that `Moments`
/// has what was held then under. The first is none: of what is read where
/// nothing is reached, or is no read of the function's, nothing is known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct When(u32);

/// What was held at each moment something was read, up to the end of the
/// statement that read it: nothing is asked of an expression after that.
/// No number is given twice, so one that is let go of finds nothing.
#[derive(Default)]
pub struct Moments {
    last: u32,
    kept: Vec<(When, Held)>,
}

impl Moments {
    /// The moment that this is.
    pub fn now(&mut self, facts: &Facts) -> When {
        if let Some((when, held)) = self.kept.last() {
            if held.values.is(&facts.values) && held.memory == facts.memory && held.globals == facts.globals {
                return *when;
            }
        }
        self.last += 1;
        let when = When(self.last);
        self.kept.push((when, facts.held()));
        when
    }

    /// What was held at a moment.
    pub fn held(&self, when: When) -> Option<&Held> {
        let at = self.kept.binary_search_by_key(&when, |(when, _)| *when).ok()?;
        Some(&self.kept[at].1)
    }

    /// How many are kept, and only the first so many from here on.
    pub fn kept(&self) -> usize {
        self.kept.len()
    }

    pub fn keep(&mut self, count: usize) {
        self.kept.truncate(count);
    }
}

impl Facts {
    /// The value a register holds.
    pub fn value(&self, register: u32) -> Value {
        self.values.get(register).copied().unwrap_or(register)
    }

    /// What is held here.
    pub fn held(&self) -> Held {
        Held { values: self.values.clone(), memory: self.memory, globals: self.globals }
    }

    /// The register is written: it holds the value `made`.
    pub fn write(&mut self, register: u32, made: Value) {
        self.values.set(register, Some(made));
    }

    /// `count` registers from `first` on are written: they hold the values
    /// from `made` on.
    pub fn write_run(&mut self, first: u32, count: u32, made: Value) {
        self.values.set_run(first, count, &|register| made + (register - first));
    }

    pub fn most(&self, sum: Value) -> Option<Count> {
        self.most.get(sum).cloned()
    }

    /// The values and sums that are known to be at most something, where
    /// they are at most `limit`: none where they are more.
    pub fn most_of_few(&self, limit: usize) -> Option<Vec<Value>> {
        self.most.keys_within(limit)
    }

    /// The least that any value or sum is known to be at most.
    pub fn least_most(&self) -> Option<Count> {
        let mut mosts = Vec::new();
        self.most.differing(&Trie::default(), &mut |sum| mosts.extend(self.most(sum)));
        Count::least_of(mosts)
    }

    pub fn least(&self, sum: Value) -> Count {
        self.least.get(sum).cloned().unwrap_or(Count::from(0u32))
    }

    /// The sum is at most `most`: the tighter of that and what was known.
    pub fn at_most(&mut self, sum: Value, most: Count) {
        let most = self.most(sum).map_or(most.clone(), |known| known.min(most));
        self.most.set(sum, Some(most));
    }

    /// The sum is at least `least`.
    pub fn at_least(&mut self, sum: Value, least: Count) {
        let least = self.least(sum).max(least);
        if least.known() != Some(0) {
            self.least.set(sum, Some(least));
        }
    }

    /// Whether the low sum of a pair is known to be at most the high
    /// one: and whether to be less.
    pub fn order(&self, pair: u32) -> Option<bool> {
        self.order.get(pair).copied()
    }

    pub fn ordered(&mut self, pair: u32, strict: bool) {
        let strict = strict || self.order(pair) == Some(true);
        self.order.set(pair, Some(strict));
    }

    /// The same where it is so for some number alone (`some`).
    pub fn order_for_some(&self, pair: u32) -> Option<bool> {
        self.some.get(pair).copied()
    }

    pub fn ordered_for_some(&mut self, pair: u32, strict: bool) {
        let strict = strict || self.order_for_some(pair) == Some(true);
        self.some.set(pair, Some(strict));
    }

    /// The most the sum is by what comparisons said and what a fill or a
    /// copy of so many elements did.
    pub fn most_proven(&self, sum: Value) -> Option<Count> {
        Count::least_of(self.most(sum).into_iter().chain(self.filled.get(sum).cloned()))
    }

    /// So many elements were filled or copied, at most `most`.
    pub fn filled(&mut self, sum: Value, most: Count) {
        let most = self.filled.get(sum).map_or(most.clone(), |known| known.min(most));
        self.filled.set(sum, Some(most));
    }

    /// The most a value is by the width it was read with.
    pub fn wide(&self, value: Value) -> Option<Count> {
        self.wide.get(value).cloned()
    }

    /// A signed variable was given the value, of a width that holds at
    /// most `most`.
    pub fn read_as_wide(&mut self, value: Value, most: Count) {
        let most = self.wide(value).map_or(most.clone(), |known| known.min(most));
        self.wide.set(value, Some(most));
    }

    /// The bytes of each element of a slice that has so many: 0 where the
    /// sum is no slice's length.
    pub fn length_of(&self, sum: Value) -> u64 {
        self.lengths.get(sum).copied().unwrap_or(0)
    }

    /// The sum is the length of a slice of elements of so many bytes.
    pub fn is_length(&mut self, sum: Value, width: u64) {
        if self.length_of(sum) < width {
            self.lengths.set(sum, Some(width));
        }
    }

    /// A comparison said that a place which it does not narrow is at most
    /// `most`.
    pub fn compared_at_most(&mut self, stand: Stand, most: Count) {
        let most = self.compared(stand).map_or(most.clone(), |known| known.min(most));
        self.compared.set(stand.0, Some(most));
    }

    /// The most that comparisons said of such a place, for an error.
    pub fn compared(&self, stand: Stand) -> Option<Count> {
        self.compared.get(stand.0).cloned()
    }

    pub fn memory(&self) -> Value {
        self.memory
    }

    /// Memory may have been written: it holds what `made` numbers.
    pub fn memory_written(&mut self, made: Value) {
        self.memory = made;
    }

    /// Globals may have been.
    pub fn globals_written(&mut self, made: Value) {
        self.globals = made;
    }

    /// What comparisons said is what they had said at an earlier place:
    /// the registers hold what they hold here, and memory is what it is.
    /// What was said since is said no more, and neither is what a fill
    /// tested. (A slice's length is one whatever was compared, and so is
    /// the width that a value was read with.)
    pub fn known_as(&mut self, earlier: &Facts) {
        self.most = earlier.most.clone();
        self.least = earlier.least.clone();
        self.order = earlier.order.clone();
        self.some = earlier.some.clone();
        self.filled = earlier.filled.clone();
        self.compared = earlier.compared.clone();
    }

    /// What is known where either of two paths may have been taken: what
    /// both paths know of a sum, as the wider of what they say. `made`
    /// gives the number of the value held where the paths hold two.
    /// `one_sided`: the pairs of which only one path knows an order, each
    /// with whether that is known to be less, and whether this path is the
    /// one: the other may know it for some number (`Checker::join`).
    fn meet(&self, other: &Self, made: &impl Fn(Value, Value) -> Value, one_sided: &mut Vec<(u32, bool, bool)>) -> Self {
        // A register that holds one value on one path and another on the
        // other holds a new one: (the new, this path's, the other's)
        let new = std::cell::RefCell::new(Vec::new());
        let differ = |a: Value, b: Value| {
            let value = made(a, b);
            new.borrow_mut().push((value, a, b));
            value
        };
        let values = self.values.meet(
            &other.values,
            &mut |a, b| Some(if a == b { *a } else { differ(*a, *b) }),
            // (where one path has not written it, it holds what it did)
            &mut |register, value, ours| Some(if ours { differ(*value, register) } else { differ(register, *value) }),
        );
        let mut most = self.most.meet(&other.most, &mut |a, b| Some(a.max(b)), &mut |_, _, _| None);
        let mut least = self.least.meet(&other.least, &mut |a, b| Some(a.min(b)), &mut |_, _, _| None);
        let mut one = |pair: u32, strict: &bool, ours: bool| {
            one_sided.push((pair, *strict, ours));
            None
        };
        let order = self.order.meet(&other.order, &mut |a, b| Some(*a && *b), &mut one);
        let some = self.some.meet(&other.some, &mut |a, b| Some(*a && *b), &mut one);
        // (what a fill tested on one path, a comparison may have said on
        // the other)
        let mut filled = self.filled.meet(&other.filled, &mut |a, b| Some(a.max(b)), &mut |sum, most, ours| {
            let there = if ours { other.most(sum) } else { self.most(sum) };
            there.map(|there| there.max(most))
        });
        let mut wide = self.wide.meet(&other.wide, &mut |a, b| Some(a.max(b)), &mut |_, _, _| None);
        let mut lengths = self.lengths.meet(&other.lengths, &mut |a, b| Some(*a.min(b)), &mut |_, _, _| None);
        let compared = self.compared.meet(&other.compared, &mut |a, b| Some(a.max(b)), &mut |_, _, _| None);
        // And the new value of a register is what both of its values are
        for (value, a, b) in new.into_inner() {
            if let (Some(a), Some(b)) = (self.most(a), other.most(b)) {
                most.set(value, Some(a.max(b)));
            }
            let low = self.least(a).min(other.least(b));
            if low.known() != Some(0) {
                least.set(value, Some(low));
            }
            if let (Some(a), Some(b)) = (self.most_proven(a), other.most_proven(b)) {
                filled.set(value, Some(a.max(b)));
            }
            if let (Some(a), Some(b)) = (self.wide(a), other.wide(b)) {
                wide.set(value, Some(a.max(b)));
            }
            let width = self.length_of(a).min(other.length_of(b));
            if width > 0 {
                lengths.set(value, Some(width));
            }
        }
        let memory = if self.memory == other.memory { self.memory } else { made(self.memory, other.memory) };
        let globals = if self.globals == other.globals { self.globals } else { made(self.globals, other.globals) };
        Facts { values, most, least, order, some, filled, wide, lengths, compared, memory, globals }
    }
}

/// Which locals are assigned at a place in a body, and what is known of
/// the values there.
#[derive(Clone, Debug, Default)]
pub struct Flow {
    assigned: Vec<bool>,
    pub facts: Facts,
    /// Something before it traps wherever it runs: an integer divided by a
    /// constant zero, `assert false`, `unreachable`. Nothing runs from
    /// there on, so no variable is asked for a value, a join takes the
    /// other path, and nothing that is assumed of another place is held to
    /// what is here. It is no way out of a block all the same, as a
    /// `return` is: what stands there has its type, and is a branch's
    /// value (reference 4.2).
    pub trapped: bool,
    /// Whether it is past a way out of the block: code that is read as if
    /// what is before it had gone on
    unreached: bool,
}

impl Flow {
    /// Where a nested function starts that is declared here, whenever it is
    /// called: all that is known here of any value is known there, as a
    /// value stays what it is. Memory and the globals may be others by then,
    /// of these numbers; and the places that a comparison does not narrow
    /// have their numbers in one function alone (`Stand`).
    pub fn inside(&self, memory: Value, globals: Value) -> Flow {
        let facts = Facts { compared: Trie::default(), memory, globals, ..self.facts.clone() };
        Flow { facts, ..Flow::default() }
    }

    /// What is read where control does not reach: that is read as if what
    /// is before it had gone on, and no variable is asked for a value.
    pub fn gone(self) -> Flow {
        Flow { unreached: true, ..self }
    }

    /// Whether it is that.
    pub fn unreached(&self) -> bool {
        self.unreached
    }

    /// Whether anything runs here: nothing past a way out of the block or
    /// past a trap does, and what is said there is so of no place that is
    /// reached.
    pub fn reached(&self) -> bool {
        !self.unreached && !self.trapped
    }

    /// Whether a variable has a value wherever this runs.
    pub fn has(&self, local: LocalId) -> bool {
        !self.reached() || self.assigned.get(local.0 as usize).copied().unwrap_or(false)
    }

    pub fn assign(&mut self, local: LocalId) {
        let i = local.0 as usize;
        if self.assigned.len() <= i {
            self.assigned.resize(i + 1, false);
        }
        self.assigned[i] = true;
    }

    /// What holds where either path may have been taken: one on which
    /// nothing runs is none.
    pub fn meet(self, other: Flow, made: &impl Fn(Value, Value) -> Value) -> Flow {
        self.meet_noting(other, made, &mut Vec::new())
    }

    /// The same, with the orders that one path alone knows (`Facts::meet`).
    pub fn meet_noting(self, other: Flow, made: &impl Fn(Value, Value) -> Value, one_sided: &mut Vec<(u32, bool, bool)>) -> Flow {
        if self.reached() != other.reached() {
            return if self.reached() { self } else { other };
        }
        let n = self.assigned.len().max(other.assigned.len());
        let assigned =
            (0..n).map(|i| self.assigned.get(i).copied().unwrap_or(false) && other.assigned.get(i).copied().unwrap_or(false)).collect();
        // (of two on which nothing runs, nothing does either)
        let (trapped, unreached) = (self.trapped || other.trapped, self.unreached || other.unreached);
        Flow { assigned, facts: self.facts.meet(&other.facts, made, one_sided), trapped, unreached }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(n: u32) -> Count {
        n.into()
    }

    #[test]
    fn a_nested_function_has_registers_of_its_own_and_shares_others() {
        let (theirs, ours, more) = (LocalId(0), LocalId(0), LocalId(1));
        let mut outer = Registers::default();
        outer.number(theirs, 2);
        let mut nested = outer.nested();
        nested.number(ours, 2);
        nested.share(ours, 1, 1);
        assert_eq!([0, 1, 2].map(|index| nested.of(ours, index)), [Some(2), Some(1), None]);
        outer.goes_on_after(&nested);
        outer.number(more, 1);
        assert_eq!((outer.of(more, 0), outer.owner(4), outer.owner(3)), (Some(4), Some((more, 0)), None));
    }

    #[test]
    fn a_map_is_shared_by_its_copies() {
        let mut a: Trie<u64> = Trie::default();
        a.set(7, Some(70));
        a.set(FIRST_MADE + 3, Some(30));
        let mut b = a.clone();
        b.set(7, Some(71));
        b.set(9, Some(90));
        assert_eq!((a.get(7), a.get(9), a.get(FIRST_MADE + 3)), (Some(&70), None, Some(&30)));
        assert_eq!((b.get(7), b.get(9), b.get(FIRST_MADE + 3)), (Some(&71), Some(&90), Some(&30)));
        b.set(9, None);
        b.set(7, None);
        b.set(FIRST_MADE + 3, None);
        assert!(b.root.is_none());
    }

    #[test]
    fn a_run_of_numbers_is_set_at_once() {
        let mut a: Trie<u64> = Trie::default();
        a.set(3, Some(1));
        a.set(40, Some(2));
        let before = a.clone();
        a.set_run(14, 20, &|key| u64::from(key) * 10);
        assert_eq!((a.get(13), a.get(14), a.get(33), a.get(34)), (None, Some(&140), Some(&330), None));
        assert_eq!((a.get(3), a.get(40)), (Some(&1), Some(&2)));
        let mut found = Vec::new();
        before.differing(&a, &mut |key| found.push(key));
        assert_eq!(found, (14..34).collect::<Vec<_>>());
        // One that was set again to what it was is no difference
        let mut b = a.clone();
        b.set(14, Some(140));
        b.set(3, None);
        b.set(FIRST_MADE, Some(5));
        let mut found = Vec::new();
        b.differing(&a, &mut |key| found.push(key));
        assert_eq!(found, [3, FIRST_MADE]);
    }

    #[test]
    fn a_register_has_its_variable() {
        let mut registers = Registers::default();
        assert_eq!(registers.of(LocalId(3), 0), None);
        assert_eq!((registers.number(LocalId(3), 2), registers.number(LocalId(9), 0)), (Some(0), Some(2)));
        assert_eq!((registers.number(LocalId(1), 5), registers.number(LocalId(3), 2)), (Some(2), Some(0)));
        assert_eq!(registers.number(LocalId(4), 1 << 40), None);
        assert_eq!((registers.of(LocalId(1), 4), registers.of(LocalId(4), 0)), (Some(6), None));
        assert_eq!((registers.owner(1), registers.owner(2)), (Some((LocalId(3), 1)), Some((LocalId(1), 0))));
        assert_eq!((registers.owner(6), registers.owner(7)), (Some((LocalId(1), 4)), None));
    }

    #[test]
    fn a_moment_has_what_was_held_then() {
        let mut moments = Moments::default();
        let mut facts = Facts::default();
        let first = moments.now(&facts);
        assert_eq!(moments.now(&facts), first);
        facts.write(4, 90);
        facts.memory_written(91);
        let second = moments.now(&facts);
        assert_ne!(first, second);
        let held = |moments: &Moments, when| moments.held(when).map(|held| (held.value(4), held.memory()));
        assert_eq!((held(&moments, first), held(&moments, second)), (Some((4, 0)), Some((90, 91))));
        // One that is let go of is found no more, whatever comes after it
        moments.keep(1);
        facts.write(4, 92);
        let third = moments.now(&facts);
        assert_eq!((held(&moments, second), held(&moments, third)), (None, Some((92, 91))));
        assert_eq!(held(&moments, When::default()), None);
    }

    #[test]
    fn two_paths_know_what_both_know() {
        let next = std::cell::Cell::new(FIRST_MADE);
        let made = |_: Value, _: Value| {
            next.set(next.get() + 1);
            next.get()
        };
        let mut before = Facts::default();
        before.at_most(before.value(1), known(11));
        before.at_most(before.value(2), known(11));
        let (mut a, mut b) = (before.clone(), before.clone());
        // One path knows more, the other writes a register
        a.at_most(a.value(1), known(3));
        a.at_most(a.value(3), known(7));
        a.at_least(a.value(1), known(2));
        a.ordered(9, true);
        b.ordered(9, false);
        b.ordered(8, true);
        b.at_least(b.value(1), known(1));
        b.write(2, 77);
        let mut one_sided = Vec::new();
        let mut met = a.meet(&b, &made, &mut one_sided);
        assert_eq!(met.most(met.value(1)), Some(known(11)));
        assert_eq!(met.least(met.value(1)), known(1));
        assert_eq!(met.most(met.value(3)), None);
        assert_eq!((met.order(9), met.order(8)), (Some(false), None));
        // (what one path alone said is told, with the path: what is kept of
        // it for some number is no order that is known, and is kept by
        // paths that both have it so)
        assert_eq!(one_sided, [(8, true, false)]);
        met.ordered_for_some(8, true);
        assert_eq!((met.order(8), met.order_for_some(8)), (None, Some(true)));
        let again = met.meet(&met.clone(), &made, &mut one_sided);
        assert_eq!((again.order_for_some(8), one_sided.len()), (Some(true), 1));
        assert_eq!(met.meet(&b, &made, &mut one_sided).order_for_some(8), None);
        assert_eq!(one_sided[1..], [(8, true, false), (8, true, true)]);
        assert_ne!(met.value(2), 2);
        assert_ne!(met.value(2), 77);
        assert_eq!(met.most(met.value(2)), None);
        // Two values of one register that are each at most something
        let (mut a, mut b) = (before.clone(), before.clone());
        a.write(5, 80);
        a.at_most(80, known(3));
        b.write(5, 81);
        b.at_most(81, known(8));
        let met = a.meet(&b, &made, &mut Vec::new());
        assert_eq!(met.most(met.value(5)), Some(known(8)));
        b.write(6, 82);
        b.at_most(82, known(2));
        a.at_most(6, known(6));
        let met = a.meet(&b, &made, &mut Vec::new());
        assert_eq!(met.most(met.value(6)), Some(known(6)));
        // What was said since an earlier place is said no more
        let mut later = before.clone();
        later.at_most(later.value(1), known(3));
        later.write(2, 70);
        later.at_most(70, known(1));
        later.known_as(&before);
        assert_eq!((later.most(later.value(1)), later.value(2), later.most(70)), (Some(known(11)), 70, None));
        // What a fill tested is no comparison, and lasts as one does
        let (mut a, mut b) = (before.clone(), before.clone());
        a.filled(40, known(100));
        a.is_length(41, 8);
        b.at_most(40, known(7));
        b.is_length(41, 4);
        let met = a.meet(&b, &made, &mut Vec::new());
        assert_eq!((met.most(40), met.most_proven(40), met.length_of(41)), (None, Some(known(100)), 4));
        a.known_as(&before);
        assert_eq!((a.most_proven(40), a.length_of(41)), (None, 8));
        // Memory that one path wrote is another memory
        b.memory_written(90);
        assert_ne!(a.meet(&b, &made, &mut Vec::new()).memory(), 90);
        assert_eq!(b.clone().meet(&b, &made, &mut Vec::new()).memory(), 90);
    }
}
