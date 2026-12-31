//! One sort for the compiler. The standard one is written out again for each
//! type it sorts, 4.6 KB each, and nothing here sorts enough for the speed it
//! has to matter. This one orders places alone, and is written once.

use std::cmp::Ordering;

/// The places of `n` things in the order that `compare` gives them. Those it
/// calls equal stay in the order they have.
fn order(n: usize, compare: &mut dyn FnMut(usize, usize) -> Ordering) -> Vec<usize> {
    let mut order: Vec<usize> = (0..n).collect();
    // Where each run starts that is in order already (most lists are one),
    // and two that stand side by side are merged until one is left
    let mut runs: Vec<usize> = (0..n).filter(|&i| i == 0 || compare(i - 1, i) == Ordering::Greater).collect();
    while runs.len() > 1 {
        let mut merged = Vec::with_capacity(n);
        for run in (0..runs.len()).step_by(2) {
            let start = |run: usize| runs.get(run).copied().unwrap_or(n);
            let (mut left, mid, end) = (start(run), start(run + 1), start(run + 2));
            let mut right = mid;
            while left < mid || right < end {
                let first = right == end || left < mid && compare(order[left], order[right]) != Ordering::Greater;
                let next = if first { &mut left } else { &mut right };
                merged.push(order[*next]);
                *next += 1;
            }
        }
        order = merged;
        runs = runs.into_iter().step_by(2).collect();
    }
    order
}

/// Sorts by what `compare` says of two items. Equal ones keep their order.
pub fn sort_by<T>(items: &mut [T], mut compare: impl FnMut(&T, &T) -> Ordering) {
    let mut order = order(items.len(), &mut |a, b| compare(&items[a], &items[b]));
    // Each item goes to its place, round by round: the one that is in its
    // place next, until the round is at its start again
    for start in 0..items.len() {
        let mut at = start;
        loop {
            let from = std::mem::replace(&mut order[at], at);
            if from == start {
                break;
            }
            items.swap(at, from);
            at = from;
        }
    }
}

/// Sorts by what `key` gives of each item.
pub fn sort_by_key<T, K: Ord>(items: &mut [T], key: impl Fn(&T) -> K) {
    sort_by(items, |a, b| key(a).cmp(&key(b)));
}

pub fn sort<T: Ord>(items: &mut [T]) {
    sort_by(items, T::cmp);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the standard one sorts, equal items too, whatever the length.
    #[test]
    fn it_sorts_as_the_standard_one() {
        let mut seed = 1u32;
        for n in (0..40).chain([255, 256, 257, 1000]) {
            for keys in [2, 7, 1000] {
                let items: Vec<(u32, usize)> = (0..n)
                    .map(|i| {
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        ((seed >> 16) % keys, i)
                    })
                    .collect();
                let (mut ours, mut theirs) = (items.clone(), items);
                sort_by_key(&mut ours, |item| item.0);
                theirs.sort_by_key(|item| item.0);
                assert_eq!(ours, theirs, "{n} items of {keys} keys");
            }
        }
    }
}
