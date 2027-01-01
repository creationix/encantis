//! Every program of the spec, written as a program of two files, is the same
//! program: the same errors, and the same module but for names and order.
//! `SPLITS=20` splits each in 20 ways. A right one is written in other ways
//! too: one name for two things, another name for what is imported, a third
//! file, imports of the tests' own.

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
        // How many have a generic in the file that is imported, and in both,
        // and how many import one: a function, one that is given a function,
        // a type
        let (mut generic, mut generic_twice, mut given) = (0, 0, [0; 3]);
        let mut others: BTreeMap<&str, usize> = BTreeMap::new();
        // (the few that are the same with something more said of them, and
        // those that the compiler does not build yet)
        let mut seen = BTreeSet::new();
        let mut wrong = Vec::new();
        for (i, case) in cases.iter().enumerate().filter(|(_, case)| case.rule() == "Module" && case.files.is_empty()) {
            for way in 0..ways {
                let Some(split) = split(&case.block.content, &mut Rng::of(way, i as u64)) else { continue };
                match split.check() {
                    Ok(how) => {
                        *held.entry(how).or_default() += 1;
                        if matches!(how, Held::Far | Held::Close | Held::Worked | Held::Unsupported) {
                            seen.insert((how, case.id()));
                        }
                        let right = !matches!(how, Held::Errors | Held::Unsupported);
                        for other in split.others().filter(|_| right) {
                            *others.entry(other).or_default() += 1;
                        }
                        let in_lib = right && split.lib.contains("(comptime ");
                        generic += usize::from(in_lib);
                        let declares = |line: &str| line.starts_with("func ") && line.contains("(comptime ");
                        generic_twice += usize::from(in_lib && split.main.lines().any(declares));
                        for line in split.lib.lines().filter(|line| right && line.starts_with("export ") && line.contains("(comptime ")) {
                            let is_type = line.contains(" -> type =>");
                            given[0] += usize::from(!is_type);
                            given[1] += usize::from(!is_type && line.contains(": ("));
                            given[2] += usize::from(is_type);
                        }
                    }
                    Err(why) => wrong.push(format!("{}: {why}\n// main.ents\n{}// lib.ents\n{}", case.id(), split.main, split.lib)),
                }
            }
        }
        eprintln!("{held:?}, {generic} with a generic in the library, {generic_twice} in both, {given:?} given, {others:?}");
        eprintln!("{seen:?}");
        assert!(wrong.is_empty(), "{} programs are not the same in two files:\n{}", wrong.len(), wrong.join("\n---\n"));
        assert!(
            held.iter().filter(|(how, _)| **how < Held::Worked).map(|(_, n)| n).sum::<usize>() > 1000 && generic_twice > 10 * ways as usize,
            "{held:?}, {generic}, {generic_twice}"
        );
        assert!(given.iter().all(|&n| n > 10 * ways as usize), "{given:?}");
        assert!(others.len() == 4 && others.values().all(|&n| n > 30 * ways as usize), "{others:?}");
    });
}
