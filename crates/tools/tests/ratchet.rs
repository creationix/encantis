//! The ratchet: a case of the spec that passes goes on passing. The cases
//! that pass are listed in `passing.txt`, each by its file and a hash of
//! its source; `cargo run -p encantis-tools --bin spec -- --update` rewrites
//! the list when more pass.

use std::collections::{BTreeMap, HashSet};

use encantis_core::load::Sources;
use encantis_tools::run::{run_case, Outcome};
use encantis_tools::spec::{all_cases, passing_path, repo_root};

#[test]
fn what_passed_still_passes() {
    let listed: HashSet<String> = std::fs::read_to_string(passing_path()).expect("passing.txt").lines().map(str::to_string).collect();
    let cases = all_cases(&repo_root()).expect("the spec reads");
    let mut broken = Vec::new();
    // By file: how many cases pass, and how many the list has
    let mut passing: BTreeMap<&str, usize> = BTreeMap::new();
    let mut baseline: BTreeMap<&str, usize> = BTreeMap::new();
    for key in &listed {
        *baseline.entry(key.split(' ').next().unwrap_or("")).or_default() += 1;
    }
    let mut newly = 0;
    // (an example written twice is one case, as it is one key of the list)
    let mut counted: HashSet<String> = HashSet::new();
    for case in &cases {
        let outcome = run_case(case);
        if outcome == Outcome::Pass && counted.insert(case.key()) {
            *passing.entry(case.file.as_str()).or_default() += 1;
        }
        if listed.contains(&case.key()) {
            if outcome != Outcome::Pass {
                broken.push(format!("{}: {outcome:?}", case.id()));
            }
        } else if outcome == Outcome::Pass {
            newly += 1;
        }
    }
    assert!(broken.is_empty(), "cases that passed no longer do:\n{}", broken.join("\n"));
    // A case whose example was edited is a new case, under a new key, and
    // the list no longer names it. It still has to pass: a file never has
    // fewer passing cases than the list has for it. (An example that is
    // taken out, or that now waits on what is not built yet, is a loss to
    // look at: `spec --update`, and the list's diff shows it.)
    let fewer: Vec<String> = baseline
        .iter()
        .filter_map(|(file, &had)| {
            let has = passing.get(file).copied().unwrap_or(0);
            (has < had).then(|| format!("{file}: {has} cases pass, and passing.txt lists {had}"))
        })
        .collect();
    assert!(
        fewer.is_empty(),
        "fewer cases pass than passing.txt lists (a case was edited and no longer passes, or was taken out; \
         if that is meant, run spec --update):\n{}",
        fewer.join("\n")
    );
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
        // The declarations the other way round, as a name may stand before
        // its declaration; and the source cut short, and with a part taken
        // out or doubled
        let mut texts = vec![source.clone()];
        texts.extend(encantis_core::syntax::parse(source).ok().map(|ast| {
            let decls = ast.decls.iter().rev().map(|decl| decl.span.text(source));
            decls.collect::<Vec<_>>().join("\n")
        }));
        for _ in 0..6 {
            let (a, b) = ((next() as usize) % chars.len(), (next() as usize) % chars.len());
            let (a, b) = (a.min(b), a.max(b));
            texts.push(chars[..a].iter().collect());
            texts.push(chars[..a].iter().chain(&chars[b..]).collect());
            texts.push(chars[..b].iter().chain(&chars[a..]).collect());
        }
        for text in texts {
            for tests in [false, true] {
                let options = encantis_core::Options { tests, ..Default::default() };
                let compiled = encantis_core::compile(&text, options);
                if let Some(module) = &compiled.module {
                    // (a build for a source map is checked and lowered once more)
                    encantis_core::compile_placed(&Sources::of("main.ents", &text).expect("it reads"), options);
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
