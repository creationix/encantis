//! The ratchet: a case of the spec that passes goes on passing. The cases
//! that pass are listed in `passing.txt`, each by its file and a hash of
//! its source; `cargo run -p encantis-tools --bin spec -- --update` rewrites
//! the list when more pass.

use std::collections::HashSet;

use encantis_tools::run::{run_case, Outcome};
use encantis_tools::spec::{all_cases, passing_path, repo_root};

#[test]
fn what_passed_still_passes() {
    let listed: HashSet<String> = std::fs::read_to_string(passing_path()).expect("passing.txt").lines().map(str::to_string).collect();
    let cases = all_cases(&repo_root()).expect("the spec reads");
    let mut broken = Vec::new();
    let mut newly = 0;
    let mut found = 0;
    for case in &cases {
        let outcome = run_case(case);
        if listed.contains(&case.key()) {
            found += 1;
            if outcome != Outcome::Pass {
                broken.push(format!("{}: {outcome:?}", case.id()));
            }
        } else if outcome == Outcome::Pass {
            newly += 1;
        }
    }
    assert!(broken.is_empty(), "cases that passed no longer do:\n{}", broken.join("\n"));
    // A case whose example was edited is a new case: the list is then stale
    assert!(found > 0, "passing.txt lists no case of the spec: run spec --update");
    if newly > 0 {
        eprintln!("{newly} more cases pass than passing.txt lists: run spec --update");
    }
}

/// The compiler ends with an answer for any text: an error, never a panic.
#[test]
fn no_text_panics() {
    let cases = all_cases(&repo_root()).expect("the spec reads");
    let mut seed: u64 = 0x9e3779b97f4a7c15;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for case in &cases {
        let source = &case.block.content;
        let chars: Vec<char> = source.chars().collect();
        if chars.is_empty() {
            continue;
        }
        // The source cut short, and with a part taken out or doubled
        let mut texts = vec![source.clone()];
        for _ in 0..6 {
            let (a, b) = ((next() as usize) % chars.len(), (next() as usize) % chars.len());
            let (a, b) = (a.min(b), a.max(b));
            texts.push(chars[..a].iter().collect());
            texts.push(chars[..a].iter().chain(&chars[b..]).collect());
            texts.push(chars[..b].iter().chain(&chars[a..]).collect());
        }
        for text in texts {
            for tests in [false, true] {
                let compiled = encantis_core::compile(&text, encantis_core::Options { tests });
                if let Some(module) = &compiled.module {
                    encantis_core::wasm::emit::emit(module);
                    encantis_core::wasm::wat::print(module);
                }
            }
        }
    }
    // Nesting past what any stack holds
    for (open, close) in [("(", ")"), ("[", "]"), ("{", "}"), ("-", ""), ("!", ""), ("if a { ", " }")] {
        let deep = format!("func f() -> i32 => {}1{}", open.repeat(100_000), close.repeat(100_000));
        encantis_core::compile(&deep, encantis_core::Options::default());
    }
    let long = format!("func f() -> i32 => 1{}", " + 1".repeat(200_000));
    encantis_core::compile(&long, encantis_core::Options::default());
}
