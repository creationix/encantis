//! Every proof of the spec's programs, tested where they run
//! (`encantis_core::claims`): a claim that is false is a wrong proof, though
//! no result of a program shows it. And the programs that wrong proofs were
//! found with, `proof-probes.txt`, none of which may come back.

use encantis_tools::fuzz::{edgegen, pathgen, proofgen};
use encantis_tools::proofs::{edges, report, spec, test};
use encantis_tools::spec::{all_cases, repo_root};

/// The programs of `proof-probes.txt` whose wrong proof is not mended yet. One
/// that has none any more is taken off this list, and stays in the file.
const NOT_MENDED: [&str; 0] = [];

/// The tests of the reference that read a tag no variant has from memory
/// they wrote it to: what is broken there is the program's own word.
const NO_VARIANT: [&str; 2] = ["test:an_else_takes_a_tag_no_variant_has", "test:an_enum_of_two_variants_tests_its_tag_as_a_bool"];

#[test]
fn what_the_spec_proves_is_so() {
    let mut tally = spec(&all_cases(&repo_root()).expect("the spec reads"));
    for name in NO_VARIANT {
        let said = tally.broken.len();
        tally.broken.retain(|line| !(line.contains("is no variant of") && line.contains(name)));
        assert_eq!(said - tally.broken.len(), 1, "{name} reads a tag that no variant has");
    }
    let found: Vec<String> = [tally.wrong, tally.changed, tally.broken].concat();
    assert!(found.is_empty(), "with each proof tested where the program runs:\n{}", found.join("\n"));
    assert!(tally.tests > 500 && tally.called > 3000, "{} cases with tests, {} functions called", tally.tests, tally.called);
}

/// What the fuzzer asks for a program is built with its tests, and so with
/// what they import.
#[test]
fn a_program_is_tested_with_what_its_tests_import() {
    let report = report("export func f(x: u32) -> u32 => x\ntest \"t\" {\n  import \"./lib\" (\"g\")\n  assert f(1) == g()\n}\n//// lib.ents\nexport func g() -> u32 => 1\n");
    assert!(report["failed"].is_null() && report["calls"][0][0] == "test:t", "{report}");
}

/// Small functions whose numbers are near what a proof needs, right or
/// wrong by one (`fuzz --edges` writes more of them).
#[test]
fn what_is_proven_at_the_edges_is_so() {
    of_generator(edgegen::program, 500);
}

/// The same for the programs of a proof and the ways to it, and for those of
/// what is read and written in one pass (`fuzz --edges --of paths|proofs`).
#[test]
fn what_is_proven_past_a_way_out_is_so() {
    of_generator(pathgen::program, 500);
    of_generator(proofgen::program, 500);
}

fn of_generator(program: fn(&mut encantis_tools::fuzz::rng::Rng) -> String, least: usize) {
    let edges = edges(program, 1, 5000, 5);
    let found: Vec<String> = edges.wrong.iter().map(|(kind, (count, source))| format!("{kind} ({count} programs)\n{source}")).collect();
    assert!(found.is_empty(), "{}", found.join("\n"));
    assert!(edges.taken > least, "{} functions taken, {} refused", edges.taken, edges.refused);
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
