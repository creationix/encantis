//! A property that every program of the repository has to have: what goes
//! through them all, or through a part of them, and lists where one has it not
//! (`spec --comments`, `--edited`, `--fixes`).

use std::sync::atomic::{AtomicUsize, Ordering};

use encantis_core::STACK;

const WORKERS: usize = 3;

/// What is found with each of these, in order.
pub(crate) fn all<T: Sync>(of: &[T], found: impl Fn(&T) -> Vec<String> + Sync) -> Vec<String> {
    let next = AtomicUsize::new(0);
    let work = || {
        let mut out = Vec::new();
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(one) = of.get(at) else { return out };
            out.extend(found(one).into_iter().map(|found| (at, found)));
        }
    };
    let mut out: Vec<(usize, String)> = std::thread::scope(|scope| {
        let start = |_| std::thread::Builder::new().stack_size(STACK).spawn_scoped(scope, work).expect("a thread");
        let workers: Vec<_> = (0..WORKERS).map(start).collect();
        workers.into_iter().flat_map(|worker| worker.join().expect("no program panics")).collect()
    });
    out.sort();
    out.into_iter().map(|(_, found)| found).collect()
}

/// The number after a flag.
pub(crate) fn number(args: &[String], flag: &str) -> Option<usize> {
    let at = args.iter().position(|arg| arg == flag)?;
    args.get(at + 1)?.parse().ok()
}

/// Lists what is found, says how much that is, and fails where it is any.
pub(crate) fn report(found: &[String], said: String) {
    found.iter().for_each(|one| println!("{one}"));
    println!("{said}");
    if !found.is_empty() {
        std::process::exit(1);
    }
}
