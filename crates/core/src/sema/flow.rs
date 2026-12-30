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
//! made from, and two maps are met in the time their difference takes. So
//! a body's cost does not grow with what is known in it.

use std::rc::Rc;

use super::hir::LocalId;

/// The number of a value.
pub type Value = u32;

/// The first of the numbers given to values that a write or a meeting of
/// paths makes. A register that nothing has written holds the value of its
/// own number, below this.
pub const FIRST_MADE: Value = 1 << 30;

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
    most: Trie<u64>,
    /// The least it is known to be, where that is more than 0
    least: Trie<u64>,
    /// That one sum is at most another, by the number of the pair: and
    /// whether it is known to be less
    order: Trie<bool>,
    /// The most a sum is known to be since a fill or a copy of as many
    /// elements ran, which tests that or was proven it: what a proof may
    /// use, and no range of a variable
    filled: Trie<u64>,
    /// The bytes of the elements of a slice that the sum is the length of,
    /// the widest such: as many elements are in memory
    lengths: Trie<u64>,
    /// The number of what memory holds: a store or a call gives it a new one
    memory: Value,
}

impl Facts {
    /// The value a register holds.
    pub fn value(&self, register: u32) -> Value {
        self.values.get(register).copied().unwrap_or(register)
    }

    /// The register is written: it holds the value `made`.
    pub fn write(&mut self, register: u32, made: Value) {
        self.values.set(register, Some(made));
    }

    pub fn most(&self, sum: Value) -> Option<u64> {
        self.most.get(sum).copied()
    }

    pub fn least(&self, sum: Value) -> u64 {
        self.least.get(sum).copied().unwrap_or(0)
    }

    /// The sum is at most `most`: the tighter of that and what was known.
    pub fn at_most(&mut self, sum: Value, most: u64) {
        let most = self.most(sum).map_or(most, |known| known.min(most));
        self.most.set(sum, Some(most));
    }

    /// The sum is at least `least`.
    pub fn at_least(&mut self, sum: Value, least: u64) {
        let least = self.least(sum).max(least);
        if least > 0 {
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

    /// The most the sum is by what comparisons said and what a fill or a
    /// copy of so many elements did.
    pub fn most_proven(&self, sum: Value) -> Option<u64> {
        self.most(sum).into_iter().chain(self.filled.get(sum).copied()).min()
    }

    /// So many elements were filled or copied, at most `most`.
    pub fn filled(&mut self, sum: Value, most: u64) {
        let most = self.filled.get(sum).map_or(most, |known| *known.min(&most));
        self.filled.set(sum, Some(most));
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

    pub fn memory(&self) -> Value {
        self.memory
    }

    /// Memory may have been written: it holds what `made` numbers.
    pub fn memory_written(&mut self, made: Value) {
        self.memory = made;
    }

    /// What comparisons said is what they had said at an earlier place:
    /// the registers hold what they hold here, and memory is what it is.
    /// What was said since is said no more, and neither is what a fill
    /// tested. (A slice's length is one whatever was compared.)
    pub fn known_as(&mut self, earlier: &Facts) {
        self.most = earlier.most.clone();
        self.least = earlier.least.clone();
        self.order = earlier.order.clone();
        self.filled = earlier.filled.clone();
    }

    /// What is known where either of two paths may have been taken: what
    /// both paths know of a sum, as the wider of what they say. `made`
    /// gives the number of the value held where the paths hold two.
    fn meet(&self, other: &Self, made: &impl Fn(Value, Value) -> Value) -> Self {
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
        let mut most = self.most.meet(&other.most, &mut |a, b| Some(*a.max(b)), &mut |_, _, _| None);
        let mut least = self.least.meet(&other.least, &mut |a, b| Some(*a.min(b)), &mut |_, _, _| None);
        let order = self.order.meet(&other.order, &mut |a, b| Some(*a && *b), &mut |_, _, _| None);
        // (what a fill tested on one path, a comparison may have said on
        // the other)
        let mut filled = self.filled.meet(&other.filled, &mut |a, b| Some(*a.max(b)), &mut |sum, most, ours| {
            let there = if ours { other.most(sum) } else { self.most(sum) };
            there.map(|there| there.max(*most))
        });
        let mut lengths = self.lengths.meet(&other.lengths, &mut |a, b| Some(*a.min(b)), &mut |_, _, _| None);
        // And the new value of a register is what both of its values are
        for (value, a, b) in new.into_inner() {
            if let (Some(a), Some(b)) = (self.most(a), other.most(b)) {
                most.set(value, Some(a.max(b)));
            }
            let low = self.least(a).min(other.least(b));
            if low > 0 {
                least.set(value, Some(low));
            }
            if let (Some(a), Some(b)) = (self.most_proven(a), other.most_proven(b)) {
                filled.set(value, Some(a.max(b)));
            }
            let width = self.length_of(a).min(other.length_of(b));
            if width > 0 {
                lengths.set(value, Some(width));
            }
        }
        let memory = if self.memory == other.memory { self.memory } else { made(self.memory, other.memory) };
        Facts { values, most, least, order, filled, lengths, memory }
    }
}

/// Which locals are assigned at a place in a body, and what is known of
/// the values there.
#[derive(Clone, Debug, Default)]
pub struct Flow {
    assigned: Vec<bool>,
    pub facts: Facts,
}

impl Flow {
    /// Every one of so many locals assigned, and nothing known: what is
    /// read where control does not reach.
    pub fn all(locals: usize) -> Flow {
        Flow { assigned: vec![true; locals], facts: Facts::default() }
    }

    pub fn assigned(&self, local: LocalId) -> bool {
        self.assigned.get(local.0 as usize).copied().unwrap_or(false)
    }

    pub fn assign(&mut self, local: LocalId) {
        let i = local.0 as usize;
        if self.assigned.len() <= i {
            self.assigned.resize(i + 1, false);
        }
        self.assigned[i] = true;
    }

    /// What holds where either path may have been taken.
    pub fn meet(self, other: Flow, made: &impl Fn(Value, Value) -> Value) -> Flow {
        let n = self.assigned.len().max(other.assigned.len());
        let assigned =
            (0..n).map(|i| self.assigned.get(i).copied().unwrap_or(false) && other.assigned.get(i).copied().unwrap_or(false)).collect();
        Flow { assigned, facts: self.facts.meet(&other.facts, made) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn two_paths_know_what_both_know() {
        let next = std::cell::Cell::new(FIRST_MADE);
        let made = |_: Value, _: Value| {
            next.set(next.get() + 1);
            next.get()
        };
        let mut before = Facts::default();
        before.at_most(before.value(1), 11);
        before.at_most(before.value(2), 11);
        let (mut a, mut b) = (before.clone(), before.clone());
        // One path knows more, the other writes a register
        a.at_most(a.value(1), 3);
        a.at_most(a.value(3), 7);
        a.at_least(a.value(1), 2);
        a.ordered(9, true);
        b.ordered(9, false);
        b.ordered(8, true);
        b.at_least(b.value(1), 1);
        b.write(2, 77);
        let met = a.meet(&b, &made);
        assert_eq!(met.most(met.value(1)), Some(11));
        assert_eq!(met.least(met.value(1)), 1);
        assert_eq!(met.most(met.value(3)), None);
        assert_eq!((met.order(9), met.order(8)), (Some(false), None));
        assert_ne!(met.value(2), 2);
        assert_ne!(met.value(2), 77);
        assert_eq!(met.most(met.value(2)), None);
        // Two values of one register that are each at most something
        let (mut a, mut b) = (before.clone(), before.clone());
        a.write(5, 80);
        a.at_most(80, 3);
        b.write(5, 81);
        b.at_most(81, 8);
        let met = a.meet(&b, &made);
        assert_eq!(met.most(met.value(5)), Some(8));
        b.write(6, 82);
        b.at_most(82, 2);
        a.at_most(6, 6);
        let met = a.meet(&b, &made);
        assert_eq!(met.most(met.value(6)), Some(6));
        // What was said since an earlier place is said no more
        let mut later = before.clone();
        later.at_most(later.value(1), 3);
        later.write(2, 70);
        later.at_most(70, 1);
        later.known_as(&before);
        assert_eq!((later.most(later.value(1)), later.value(2), later.most(70)), (Some(11), 70, None));
        // What a fill tested is no comparison, and lasts as one does
        let (mut a, mut b) = (before.clone(), before.clone());
        a.filled(40, 100);
        a.is_length(41, 8);
        b.at_most(40, 7);
        b.is_length(41, 4);
        let met = a.meet(&b, &made);
        assert_eq!((met.most(40), met.most_proven(40), met.length_of(41)), (None, Some(100), 4));
        a.known_as(&before);
        assert_eq!((a.most_proven(40), a.length_of(41)), (None, 8));
        // Memory that one path wrote is another memory
        b.memory_written(90);
        assert_ne!(a.meet(&b, &made).memory(), 90);
        assert_eq!(b.clone().meet(&b, &made).memory(), 90);
    }
}
