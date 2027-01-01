//! What each name of a program stands for (`encantis_core::sema::names`)
//! beside the places that the released library takes for one name, in every
//! program of the repository (`spec --names ORACLE.jsonl`). And where each
//! program is taken at its word (`check --unchecked`), which has to be the
//! released list.

use std::collections::{BTreeMap, BTreeSet};

use encantis_core::diag::Severity;
use encantis_core::load::Sources;
use encantis_core::sema::names::Thing;
use encantis_core::sema::{check, Options};
use encantis_core::span::LineIndex;
use encantis_core::syntax::ast::{Ast, Decl, DeclKind, Expr, ExprKind, TypeKind};
use encantis_core::syntax::parse;
use serde_json::Value;

/// By each place of a name, all the places of that name.
type Places = BTreeMap<u32, BTreeSet<u32>>;

/// Where a program is taken at its word, and what for.
type Unchecked = Vec<(u32, String)>;

/// What the checker says, of a program that has no error and imports
/// nothing.
fn ours(source: &str) -> Option<(Places, Unchecked)> {
    let sources = Sources::of("main.ents", source).ok()?;
    if sources.ast.decls.iter().any(|decl| matches!(decl.kind, DeclKind::Import(_))) {
        return None;
    }
    let checked = |tests: bool| check(&sources, &Options { tests, tested: &[], asked: None });
    let unchecked = checked(false).unchecked.iter().map(|(at, what)| (*at, what.text().to_string())).collect();
    let checked = checked(true);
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
    // Of each name the released library knows the places here, or leaves out
    // that it takes for none
    let fewer = theirs.iter().all(|(at, all)| {
        ours.get(at).is_some_and(|more| all.is_subset(more) && more.difference(all).all(|left_out| !theirs.contains_key(left_out)))
    });
    let generic = source.contains("(comptime ");
    if fewer && generic {
        return Some("a name in the parameters of a generic, or a field of a generic type that nothing applies, is left out there (#972)");
    }
    // (`[(len: n, ptr: p), (len: 2, ptr: p)]`)
    let of_a_slice = |at: u32| source[at as usize..].starts_with("len:") || source[at as usize..].starts_with("ptr:");
    let alone = |(at, all): (&u32, &BTreeSet<u32>)| theirs.get(at) == Some(all) || of_a_slice(*at) && all.len() == 1;
    if ours.len() == theirs.len() && ours.iter().all(alone) {
        return Some("the parts of a slice that is written out are named by it alone");
    }
    source.contains("(comptime make: () -> Pair)").then_some("what a comptime function parameter gives is what its type says")
}

/// Why the released list has a place where nothing is taken at its word here,
/// where that is known: a cast whose word, `as` or `to`, is there.
fn sure(source: &str, at: u32) -> Option<&'static str> {
    let ast = parse(source).ok()?;
    let (operand, to) = ast.exprs.iter().find_map(|expr| match expr.kind {
        ExprKind::Cast { expr, ty, .. } if ast.expr(expr).span.end <= at && at < ast.ty(ty).span.start => {
            Some((ast.expr(expr), ast.ty(ty)))
        }
        _ => None,
    })?;
    if laid_out(&ast, operand) == Some(true) {
        return Some("a number that is known once the data is laid out is held to its range then (#947)");
    }
    let to = to.span.text(source);
    let of = ast.decls.iter().find_map(|decl| match &decl.kind {
        DeclKind::Type(decl) if decl.brand && decl.name.text == to => ast.ty(decl.ty).span.text(source).strip_prefix('*'),
        _ => None,
    })?;
    let made = ungrouped(&ast, operand).span.text(source).strip_prefix('&')?.strip_prefix(of)?;
    made.starts_with('(').then_some("an address is made a brand of that same address (#834)")
}

fn ungrouped<'a>(ast: &'a Ast, expr: &'a Expr) -> &'a Expr {
    match expr.kind {
        ExprKind::Paren(inner) => ungrouped(ast, ast.expr(inner)),
        _ => expr,
    }
}

/// Of a value that is computed from numbers and the addresses of data alone,
/// whether there is an address in it.
fn laid_out(ast: &Ast, expr: &Expr) -> Option<bool> {
    let laid_out = |id| laid_out(ast, ast.expr(id));
    match &expr.kind {
        ExprKind::Int { .. } => Some(false),
        ExprKind::Ident(name) => {
            let data = |decl: &Decl| matches!(&decl.kind, DeclKind::Data(data) if data.name.text == name.text);
            ast.decls.iter().any(data).then_some(true)
        }
        ExprKind::Paren(inner) => laid_out(*inner),
        ExprKind::Cast { expr, ty, .. } => Some(laid_out(*expr)? || matches!(ast.ty(*ty).kind, TypeKind::Pointer { .. })),
        ExprKind::Binary { lhs, rhs, .. } => Some(laid_out(*lhs)? | laid_out(*rhs)?),
        _ => None,
    }
}

/// Every program whose names are not the same, and why where it is known
/// (`--known` lists those too).
pub fn main(args: &[String]) {
    let rows = std::fs::read_to_string(&args[0]).unwrap_or_else(|e| panic!("{}: {e}", args[0]));
    let (mut compared, mut same, mut other) = (0, 0, 0);
    let (mut unchecked, mut unlike) = (0, 0);
    let mut reasons: BTreeMap<&str, usize> = BTreeMap::new();
    let mut unlisted: BTreeMap<&str, usize> = BTreeMap::new();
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
        let mut their: Unchecked = serde_json::from_value(row["unchecked"].clone()).expect("the places of a row");
        unchecked += their.len();
        their.retain(|one| {
            let why = sure(source, one.0).filter(|_| !taken.contains(one));
            why.is_none_or(|why| {
                *unlisted.entry(why).or_default() += 1;
                false
            })
        });
        if taken != their {
            unlike += 1;
            let shown = |list: &Unchecked| list.iter().map(|(at, what)| format!("{} {what}", place(*at))).collect::<Vec<_>>().join(", ");
            println!("{id} UNCHECKED\n    - {}\n    + {}", shown(&their), shown(&taken));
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
    for (why, count) in &unlisted {
        println!("{count} known of the places that are unchecked: {why}");
    }
    println!("unchecked: {unchecked} places, {} known, and {unlike} programs with others", unlisted.values().sum::<usize>());
    println!("names: {compared} programs, {same} the same, {} known, {other} other", reasons.values().sum::<usize>());
    if other > 0 || unlike > 0 || compared == 0 {
        std::process::exit(1);
    }
}
