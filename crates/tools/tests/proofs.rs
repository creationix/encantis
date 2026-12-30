//! Every proof of the spec's programs, tested where they run
//! (`encantis_core::claims`): a claim that is false is a wrong proof, though
//! no result of a program shows it. And the programs that wrong proofs were
//! found with, `proof-probes.txt`, none of which may come back.

use encantis_tools::proofs::{edges, spec, test};
use encantis_tools::spec::{all_cases, repo_root};

/// The programs of `proof-probes.txt` whose wrong proof is not mended yet. One
/// that has none any more is taken off this list, and stays in the file.
const NOT_MENDED: [&str; 14] = [
    "a break of a do around the branch leaves only the do",
    "a labelled continue in a loop of a branch that leaves",
    "a break in the count of an inner loop leaves only that loop",
    "a continue in a count computes the count again",
    "a pattern reads a part before a later part writes it",
    "the left operand of a difference is read before the right one runs",
    "the start of a range writes the slice it is of",
    "a deferred builtin writes a part of a variable",
    "the address of a literal is not what its last element is",
    "nor below what that element was compared with",
    "a variable named unreachable ends no path",
    "the elements of a literal in memory run in the order written",
    "the element of a repeat in memory runs once for each",
    "the element of a repeat of none does not run",
];

#[test]
fn what_the_spec_proves_is_so() {
    let tally = spec(&all_cases(&repo_root()).expect("the spec reads"));
    let found: Vec<String> = [tally.wrong, tally.changed, tally.broken].concat();
    assert!(found.is_empty(), "with each proof tested where the program runs:\n{}", found.join("\n"));
    assert!(tally.tests > 500 && tally.called > 3000, "{} cases with tests, {} functions called", tally.tests, tally.called);
}

/// Small functions whose numbers are near what a proof needs, right or
/// wrong by one (`fuzz --edges` writes more of them).
#[test]
fn what_is_proven_at_the_edges_is_so() {
    let edges = edges(1, 5000);
    let found: Vec<String> = edges.wrong.iter().map(|(kind, (count, source))| format!("{kind} ({count} programs)\n{source}")).collect();
    assert!(found.is_empty(), "{}", found.join("\n"));
    assert!(edges.taken > 500, "{} functions taken, {} refused", edges.taken, edges.refused);
}

#[test]
fn the_wrong_proofs_that_were_found() {
    let text = std::fs::read_to_string(repo_root().join("crates/tools/proof-probes.txt")).expect("proof-probes.txt");
    let mut left: Vec<&str> = NOT_MENDED.to_vec();
    let mut said = Vec::new();
    for probe in text.split("--- ").skip(1) {
        let (name, source) = probe.split_once('\n').expect("a name, and a program");
        let known = left.iter().position(|listed| *listed == name).map(|at| left.remove(at));
        // (one that is refused proves nothing wrong)
        let wrong = test(source, false).map_or(Vec::new(), |proofs| proofs.wrong);
        match (known, wrong.first()) {
            (None, Some(wrong)) => said.push(format!("{name}: {wrong}")),
            (Some(_), None) => said.push(format!("{name}: no claim of it is false any more: take it off the list")),
            _ => {}
        }
    }
    said.extend(left.iter().map(|name| format!("{name}: no such program in proof-probes.txt")));
    assert!(said.is_empty(), "{}", said.join("\n"));
}
