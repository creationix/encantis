//! The ratchet: every case listed in `passing.txt` passes. A case that
//! passed and fails now is a regression, and fails this test. A case that
//! passes and is not listed is said, not refused, so that a change to the
//! spec made for the TypeScript implementation does not fail here; record it
//! with `UPDATE_PASSING=1 cargo test -p ents-spec --test passing`.

use std::collections::BTreeMap;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn listed_cases_pass() {
    #[cfg(feature = "run")]
    let runner = ents_spec::host_runner();
    #[cfg(feature = "run")]
    let report = ents_spec::run_all(&root(), Some(runner.as_ref()));
    #[cfg(not(feature = "run"))]
    let report = ents_spec::run_all(&root(), None);
    assert!(report.file_errors.is_empty(), "{}", report.file_errors.join("\n"));

    // id -> (name, the failure if it fails)
    let mut now: BTreeMap<String, (String, Option<String>)> = BTreeMap::new();
    for (file, case, outcome) in &report.results {
        now.insert(case.id(file), (case.name(file), outcome.as_ref().err().cloned()));
    }
    let list_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("passing.txt");

    if std::env::var_os("UPDATE_PASSING").is_some() {
        let mut out = String::from("# The spec's cases the new compiler passes (crates/ents-spec/tests/passing.rs).\n# Written by UPDATE_PASSING=1 cargo test -p ents-spec --test passing\n");
        for (id, (name, failure)) in &now {
            if failure.is_none() {
                out.push_str(&format!("{id}\t{name}\n"));
            }
        }
        std::fs::write(&list_path, out).expect("passing.txt is written");
        return;
    }

    let listed = std::fs::read_to_string(&list_path).unwrap_or_default();
    let listed: Vec<&str> = listed.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).map(|l| l.split('\t').next().unwrap_or("")).collect();
    let mut regressions = Vec::new();
    let mut gone = 0;
    for id in &listed {
        match now.get(*id) {
            Some((name, Some(failure))) => regressions.push(format!("{name}\n  {}", failure.replace('\n', "\n  "))),
            Some((_, None)) => {}
            None => gone += 1,
        }
    }
    let unlisted: Vec<&String> = now.iter().filter(|(id, (_, f))| f.is_none() && !listed.contains(&id.as_str())).map(|(_, (n, _))| n).collect();
    if !unlisted.is_empty() || gone > 0 {
        eprintln!(
            "{} cases pass and are not in passing.txt, and {gone} listed cases are no longer in the spec: run UPDATE_PASSING=1 cargo test -p ents-spec --test passing",
            unlisted.len()
        );
        for n in unlisted.iter().take(20) {
            eprintln!("  {n}");
        }
    }
    assert!(regressions.is_empty(), "{} cases listed in passing.txt fail:\n\n{}", regressions.len(), regressions.join("\n\n"));
}
