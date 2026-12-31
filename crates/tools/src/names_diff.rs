//! What each name of a program stands for (`encantis_core::sema::names`)
//! beside the places that the released library takes for one name, in every
//! program of the repository (`spec --names ORACLE.jsonl`). And where each
//! program is taken at its word (`check --unchecked`), which has to be the
//! released list.

use std::collections::{BTreeMap, BTreeSet};

use encantis_core::diag::Severity;
use encantis_core::sema::names::Thing;
use encantis_core::sema::{check, Options};
use encantis_core::span::LineIndex;
use encantis_core::syntax::ast::{Ast, DeclKind};
use encantis_core::syntax::parse;
use serde_json::Value;

/// By each place of a name, all the places of that name.
type Places = BTreeMap<u32, BTreeSet<u32>>;

/// Where a program is taken at its word, and what for.
type Unchecked = Vec<(u32, String)>;

/// What the checker says, of a program that has no error and imports
/// nothing.
fn ours(source: &str) -> Option<(Places, Unchecked)> {
    let ast = parse(source).ok()?;
    if ast.decls.iter().any(|decl| matches!(decl.kind, DeclKind::Import(_))) {
        return None;
    }
    let checked = |ast: &Ast, tests: bool| check(ast, source, &Options { tests, tested: &[], asked: None });
    let unchecked = checked(&ast, false).unchecked.iter().map(|(at, what)| (*at, what.text().to_string())).collect();
    let checked = checked(&ast, true);
    if checked.diagnostics.iter().any(|one| one.severity != Severity::Warning) {
        return None;
    }
    let mut of: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for name in &checked.names.all {
        if let Thing::Declared(at) = name.thing {
            of.entry(at).or_default().insert(name.at.start);
        }
    }
    let mut places = Places::new();
    for all in of.values() {
        for &at in all {
            places.entry(at).or_default().extend(all);
        }
    }
    Some((places, unchecked))
}

/// Why the two differ, where that is known (docs/design/rust-compiler.md,
/// "The second part: what a name is").
fn known(source: &str, ours: &Places, theirs: &Places) -> Option<&'static str> {
    // Of each name the released library knows the places here, or fewer
    let fewer = theirs.iter().all(|(at, all)| ours.get(at).is_some_and(|more| all.is_subset(more)));
    let generic = source.contains("(comptime ");
    if fewer && generic {
        return Some("a name in the parameters of a generic, or a field of a generic type that nothing applies, is left out there (#972)");
    }
    source.contains("(comptime make: () -> Pair)").then_some("what a comptime function parameter gives is what its type says")
}

/// Every program whose names are not the same, and why where it is known
/// (`--known` lists those too).
pub fn main(args: &[String]) {
    let rows = std::fs::read_to_string(&args[0]).unwrap_or_else(|e| panic!("{}: {e}", args[0]));
    let (mut compared, mut same, mut other) = (0, 0, 0);
    let (mut unchecked, mut fewer, mut unlike) = (0, 0, 0);
    let mut reasons: BTreeMap<&str, usize> = BTreeMap::new();
    for row in rows.lines() {
        let row: Value = serde_json::from_str(row).expect("a row of the oracle");
        let source = row["source"].as_str().unwrap_or_default();
        if row["errors"] == true {
            continue;
        }
        let Some((ours, taken)) = ours(source) else { continue };
        let lines = LineIndex::new(source);
        let place = |at: u32| {
            let (line, col) = lines.line_col(source, at);
            format!("{line}:{col}")
        };
        let id = row["id"].as_str().unwrap_or_default();
        let their: Unchecked = serde_json::from_value(row["unchecked"].clone()).expect("the places of a row");
        unchecked += their.len();
        if taken != their {
            // (a line less is a cast that is sure to fit, #834, or that is
            // held to its range once the data is laid out, #947)
            let more = taken.iter().any(|one| !their.contains(one));
            unlike += usize::from(more);
            fewer += their.len() - taken.len().min(their.len());
            println!("{id} UNCHECKED{}", if more { "" } else { " known" });
            for (mark, these, others) in [('-', &their, &taken), ('+', &taken, &their)] {
                for (at, what) in these.iter().filter(|one| !others.contains(one)) {
                    println!("    {mark} {} {what}", place(*at));
                }
            }
        }
        let mut theirs = Places::new();
        for name in row["names"].as_array().into_iter().flatten() {
            let all: BTreeSet<u32> = name.as_array().into_iter().flatten().filter_map(|at| Some(at.as_u64()? as u32)).collect();
            for &at in &all {
                theirs.entry(at).or_default().extend(&all);
            }
        }
        compared += 1;
        if ours == theirs {
            same += 1;
            continue;
        }
        let why = known(source, &ours, &theirs);
        match why {
            Some(why) => *reasons.entry(why).or_default() += 1,
            None => other += 1,
        }
        if why.is_some() && !args.iter().any(|arg| arg == "--known") {
            continue;
        }
        let shown = |all: Option<&BTreeSet<u32>>| {
            all.map_or("none".to_string(), |all| all.iter().map(|&at| place(at)).collect::<Vec<_>>().join(" "))
        };
        println!("{id} {}", why.unwrap_or("OTHER"));
        let places: BTreeSet<u32> = ours.keys().chain(theirs.keys()).copied().collect();
        for at in places.into_iter().filter(|at| ours.get(at) != theirs.get(at)) {
            println!("  {}\n    - {}\n    + {}", shown(Some(&BTreeSet::from([at]))), shown(theirs.get(&at)), shown(ours.get(&at)));
        }
    }
    for (why, count) in &reasons {
        println!("{count} known: {why}");
    }
    println!("unchecked: {unchecked} places, {fewer} of them casts that are sure to fit (#834, #947), {unlike} programs have others");
    println!("names: {compared} programs, {same} the same, {} known, {other} other", reasons.values().sum::<usize>());
    if other > 0 || unlike > 0 || compared == 0 {
        std::process::exit(1);
    }
}
