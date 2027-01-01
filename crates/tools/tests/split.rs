//! Every program of the spec, written as a program of two files, is the same
//! program: the same errors, and the same module but for names and order.
//! `SPLITS=20` splits each in 20 ways. A right one is written in other ways
//! too: one name for two things, a third file, imports of the tests' own.

use std::collections::{BTreeMap, BTreeSet};

use encantis_tools::fuzz::rng::Rng;
use encantis_tools::spec::{all_cases, repo_root};
use encantis_tools::split::{split, Held};

#[test]
fn a_program_of_two_files_is_the_program_of_one() {
    encantis_cli::with_stack(|| {
        let ways = std::env::var("SPLITS").ok().and_then(|n| n.parse().ok()).unwrap_or(2);
        let cases = all_cases(&repo_root()).expect("the spec reads");
        let mut held: BTreeMap<Held, usize> = BTreeMap::new();
        // How many have a generic in the file that is imported, and in both
        let (mut generic, mut generic_twice) = (0, 0);
        let mut others: BTreeMap<&str, usize> = BTreeMap::new();
        // (the few that are the same with something more said of them)
        let mut seen = BTreeSet::new();
        let mut wrong = Vec::new();
        for (i, case) in cases.iter().enumerate().filter(|(_, case)| case.rule() == "Module" && case.files.is_empty()) {
            for way in 0..ways {
                let Some(split) = split(&case.block.content, &mut Rng::of(way, i as u64)) else { continue };
                match split.check() {
                    Ok(how) => {
                        *held.entry(how).or_default() += 1;
                        if matches!(how, Held::Far | Held::Worked) {
                            seen.insert((how, case.id()));
                        }
                        let right = !matches!(how, Held::Errors | Held::Unsupported);
                        for other in split.others().filter(|_| right) {
                            *others.entry(other).or_default() += 1;
                        }
                        let in_lib = right && split.lib.contains("(comptime ");
                        generic += usize::from(in_lib);
                        generic_twice += usize::from(in_lib && split.main.contains("(comptime "));
                    }
                    Err(why) => wrong.push(format!("{}: {why}\n// main.ents\n{}// lib.ents\n{}", case.id(), split.main, split.lib)),
                }
            }
        }
        eprintln!("{held:?}, {generic} with a generic in the library, {generic_twice} in both, {others:?}");
        eprintln!("{seen:?}");
        assert!(wrong.is_empty(), "{} programs are not the same in two files:\n{}", wrong.len(), wrong.join("\n---\n"));
        assert!(
            held.iter().filter(|(how, _)| **how < Held::Worked).map(|(_, n)| n).sum::<usize>() > 1000 && generic_twice > 10 * ways as usize,
            "{held:?}, {generic}, {generic_twice}"
        );
        assert!(others.len() == 3 && others.values().all(|&n| n > 30 * ways as usize), "{others:?}");
    });
}
