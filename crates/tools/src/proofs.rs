//! Runs a program with each of its proofs tested where it runs
//! (`encantis_core::claims`): its tests, and its exports that take nothing.
//! A claim that is false there is a wrong proof, whether or not a result
//! of the program shows it.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use encantis_core::diag::Severity;
use encantis_core::load::Sources;
use encantis_core::sema::consts::limbs_of;
use encantis_core::sema::hir::{calls_among, each_expr, Blame, ExprKind, Program, Stmt, Ty};
use encantis_core::sema::types::{TyId, TyKind, Types};
use encantis_core::wasm::{emit::emit, ExportKind, Fault, Module, ValType};
use encantis_core::{claims, compile, compile_sources, lower, sema, Options};
use serde_json::{json, Value};

use crate::execute::{run, try_out, Claimed, Made, Ran, Which};
use crate::fuzz::{plain, rng::Rng};
use crate::spec::{passing_path, Case};
use crate::split::sources_in;

/// How many programs are run at a time.
const THREADS: usize = 5;

/// What a run of a program found.
#[derive(Default)]
pub struct Proofs {
    pub ran: Ran,
    /// How many functions were called with arguments made up for them
    pub tried: usize,
    /// The claims of the compiler that are false: where, and what is wrong
    pub wrong: Vec<String>,
    /// What the program promised, or memory or the host held, that is not
    /// so: its own fault
    pub broken: Vec<String>,
    /// A function that does something else with its proofs tested than
    /// without: one of the two builds is wrong
    pub changed: Option<String>,
}

/// Builds and runs a program that has a module. The error is why it cannot
/// be: no module, or one that no engine takes.
pub fn test(source: &str, check_host: bool) -> Result<Proofs, String> {
    test_program(&Sources::of("main.ents", source).map_err(|e| format!("no module: {}", e.message))?, check_host)
}

/// The same of the files of a program.
pub fn test_program(sources: &Sources, check_host: bool) -> Result<Proofs, String> {
    let compiled = compile_sources(sources, Options { test_proofs: true, check_host, ..Options::default() });
    let Some(module) = &compiled.module else {
        return Err(format!("no module: {}", compiled.diagnostics.first().map_or("", |d| d.message.as_str())));
    };
    let bytes = emit(module);
    encantis_cli::validate(&bytes).map_err(|e| format!("invalid wasm: {e}"))?;
    let mut proofs = Proofs::default();
    if module.exports.iter().any(|export| matches!(export.kind, ExportKind::Func(_))) {
        proofs.ran = run(&bytes, Which::All)?;
    }
    for (name, claimed) in &proofs.ran.said {
        let (whose, said) = shown(sources, module, name, *claimed);
        if whose == Some(Blame::Proof) {
            proofs.wrong.push(said)
        } else {
            proofs.broken.push(said)
        }
    }
    try_functions(sources, &mut proofs)?;
    Ok(proofs)
}

/// A place of a module's list that failed, and whose word it was where it
/// is a claim.
fn shown(sources: &Sources, module: &Module, name: &str, (at, with): Claimed) -> (Option<Blame>, String) {
    let site = &module.report.sites[(-(at as i64) - 1) as usize];
    let line = sources.line_col(site.offset).0;
    let file = match sources.file_at(site.offset) {
        0 => String::new(),
        file => format!(" of {}", sources.shown(file)),
    };
    let said = format!("{} in {name}, at line {line}{file}: {}", site.fault.said(with), sources.line_text(site.offset).trim());
    let whose = if let Fault::Claim { blame, .. } = site.fault { Some(blame) } else { None };
    (whose, said)
}

/// Calls each function of the module, whether it is exported or not, with
/// arguments made up for it: numbers its types hold, and addresses of
/// zeros. A proof holds for every argument of the types, so none of this
/// makes one false. What a program is trusted with may be, as it asks for
/// more of an address than its type says: that is not listed. The same calls
/// do the same with no proof tested, and leave the same in memory, but
/// where an assignment is left halfway.
fn try_functions(sources: &Sources, proofs: &mut Proofs) -> Result<(), String> {
    const MEMORY: &str = "proof:memory";
    let source = sources.text.as_str();
    let checked = || sema::check(sources, &sema::Options { tests: true, tested: &[] }).program;
    let mut program = checked();
    let half = half_assigned(&program);
    let mut funcs = Vec::new();
    let whole = calls_among(&program.funcs);
    for (i, func) in program.funcs.iter_mut().enumerate() {
        let of_module = func.test.is_none() && !func.of_test && func.nested_in.is_none() && whole[i];
        let made: Option<Vec<Made>> = func.locals[..func.params]
            .iter()
            .map(|param| made_for(&program.types, param.ty))
            .collect::<Option<Vec<_>>>()
            .map(|made| made.concat());
        if let (true, Some(made)) = (of_module, made) {
            funcs.push((i, format!("proof:{i}:{}", func.name), made));
        }
    }
    if funcs.is_empty() {
        return Ok(());
    }
    let exported = |mut program: Program, tested: bool| {
        for (i, name, _) in &funcs {
            program.funcs[*i].export = Some(name.clone());
        }
        if let Some(memory) = &mut program.memory {
            memory.export = Some(MEMORY.into());
        }
        if tested {
            claims::claim(&mut program);
        }
        let mut module = lower::lower(&program, &lower::Build { tests: true, proofs: tested, ..Default::default() })
            .map_err(|_| "no module where its functions are exported".to_string())?;
        // (a memory that no declaration wrote is exported by its place)
        if let (Some(memory), None) = (&mut module.memory, &program.memory) {
            memory.export = Some(MEMORY.into());
        }
        Ok::<Module, String>(module)
    };
    let module = exported(program, true)?;
    // (a function of 25000 stores takes the engine a minute to compile)
    const MOST_BYTES: usize = 32_000;
    let bytes = emit(&module);
    if bytes.len() > MOST_BYTES {
        return Ok(());
    }
    proofs.tried = funcs.len();
    let plain = emit(&exported(checked(), false)?);
    let funcs: Vec<(String, Vec<Made>)> = funcs.into_iter().map(|(_, name, made)| (name, made)).collect();
    let near = numbers_near(source);
    let (tested, plain) = (try_out(&bytes, source, MEMORY, &near, &funcs)?, try_out(&plain, source, MEMORY, &near, &funcs)?);
    if let Some((tested, plain)) = tested.calls.iter().zip(&plain.calls).find(|(tested, plain)| tested != plain).filter(|_| !half) {
        proofs.changed = Some(if tested.gave == plain.gave {
            format!("{} leaves something else in memory where its proofs are tested", tested.call)
        } else {
            format!("{} gives {} where its proofs are tested, and {} where they are not", tested.call, tested.gave, plain.gave)
        });
    }
    for (name, claimed) in tested.said {
        let (whose, said) = shown(sources, &module, &name, claimed);
        if whose == Some(Blame::Proof) {
            proofs.wrong.push(said);
        }
    }
    Ok(())
}

/// Whether an assignment of several registers may be left halfway: a part of
/// its value leaves the statement. The parts before it are assigned then or
/// not, as the compiler finds cheaper, and a program counts on neither
/// (reference 4.5), so two builds of it may differ.
fn half_assigned(program: &Program) -> bool {
    // Whether statements leave, by themselves or in a statement of theirs
    fn leave(stmts: &[Stmt]) -> bool {
        stmts.iter().any(|stmt| match stmt {
            Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => true,
            _ => inner(stmt).into_iter().any(leave),
        })
    }
    fn inner(stmt: &Stmt) -> Vec<&[Stmt]> {
        match stmt {
            Stmt::If { branches, otherwise } => branches.iter().map(|(_, body)| &body[..]).chain([&otherwise[..]]).collect(),
            Stmt::While { body, .. } | Stmt::Loop { body, .. } | Stmt::Do { body, .. } => vec![body],
            Stmt::For { body, .. } | Stmt::Each { body, .. } => vec![body],
            _ => Vec::new(),
        }
    }
    // The statements of the blocks of each `if` that is a value
    fn blocks(stmts: &[Stmt]) -> Vec<&[Stmt]> {
        let mut found = Vec::new();
        each_expr(stmts, &mut |e| {
            if let ExprKind::If { branches, otherwise, .. } = &e.kind {
                found.extend(branches.iter().map(|(_, block)| &block.stmts[..]).chain(otherwise.iter().map(|block| &block.stmts[..])));
            }
        });
        found
    }
    program.funcs.iter().any(|func| {
        let mut todo = blocks(&func.body);
        todo.push(&func.body);
        while let Some(stmts) = todo.pop() {
            for stmt in stmts {
                todo.extend(inner(stmt));
                // (the elements written to a range are as many again)
                let several = match stmt {
                    Stmt::Set(_, value) | Stmt::Store(_, value) | Stmt::Unpack(_, value) => {
                        matches!(value.ty, Ty::Is(ty) if program.types.set_by_parts(ty))
                    }
                    Stmt::Bulk(_) => true,
                    _ => false,
                };
                if several && blocks(std::slice::from_ref(stmt)).into_iter().any(leave) {
                    return true;
                }
            }
        }
        false
    })
}

/// The numbers a program is written with, and those beside them.
fn numbers_near(source: &str) -> Vec<i128> {
    let written = source.split(|c: char| !c.is_ascii_alphanumeric()).filter_map(|word| word.parse::<u32>().ok());
    let mut near: Vec<i128> = written.map(i128::from).flat_map(|n| [n - 1, n, n + 1]).collect();
    near.sort_unstable();
    near.dedup();
    near
}

/// What the registers of a parameter take: none for a type that a value is
/// not made up of.
fn made_for(types: &Types, ty: TyId) -> Option<Vec<Made>> {
    let mut made = Vec::new();
    match types.kind(ty) {
        // (first the one that is none, which an address of 0 says)
        &TyKind::Optional(of) => {
            let none = vec![Made::Number(0, 0); types.count(ty) as usize];
            made.push(Made::OneOf(vec![none, made_for(types, of)?]));
        }
        TyKind::Enum(variants) => {
            let mut ways = Vec::new();
            for (tag, variant) in variants.iter().enumerate() {
                let mut held = match variant.payload {
                    Some(payload) => made_for(types, payload)?,
                    None => Vec::new(),
                };
                let mut own = variant.payload.map_or_else(Vec::new, |payload| types.val_types(payload));
                // (what the variant leaves is not read)
                let slots = types.slots(ty).len();
                held.resize(held.len() + slots - own.len(), Made::Number(0, 0));
                own.resize(slots, ValType::I32);
                ways.push(vec![Made::Number(tag as i128, tag as i128), Made::Slots(held, own)]);
            }
            made.push(Made::OneOf(ways));
        }
        TyKind::Tuple(fields) => {
            for field in fields {
                made.extend(made_for(types, field.ty)?);
            }
        }
        TyKind::Array { len, elem } => {
            let of = made_for(types, *elem)?;
            (0..len.number()).for_each(|_| made.extend(of.iter().cloned()));
        }
        TyKind::Slice { .. } => made.extend([Made::Address, Made::Length]),
        TyKind::Pointer { .. } | TyKind::Many { .. } | TyKind::Terminated { .. } => made.push(Made::Address),
        TyKind::F32 | TyKind::F64 => made.push(Made::Float),
        TyKind::Bool | TyKind::Int { .. } => {
            let (least, most) = claims::range(types, ty)?;
            // (a type of no value has none to give)
            (least <= most).then_some(())?;
            match types.limbs(ty) {
                Some(limbs) => made.push(wide(&limbs_of(&most, limbs))),
                None => made.push(Made::Number(i128::try_from(least).ok()?, i128::try_from(most).ok()?)),
            }
        }
        _ => return None,
    }
    Some(made)
}

/// The limbs of a number of at most so much, the lowest first: as much, or
/// one with a limb that is less, the ones above it as they are there and the
/// ones below it any.
fn wide(most: &[u64]) -> Made {
    let any = |limb: &u64| Made::Number(0, (*limb).into());
    let same = |limb: &u64| Made::Number((*limb).into(), (*limb).into());
    let less = (0..most.len()).rev().filter(|&at| most[at] > 0);
    let less = less.map(|at| {
        let below = most[..at].iter().map(|_| any(&u64::MAX));
        below.chain([any(&(most[at] - 1))]).chain(most[at + 1..].iter().map(same)).collect()
    });
    Made::OneOf(less.chain([most.iter().map(same).collect()]).collect())
}

/// What the fuzzer is told: the wrong proofs, or that there is no run.
pub fn report(source: &str) -> Value {
    // (its tests are built with it, so what they import is too)
    let tested = sources_in(source, true).map_err(|e| e.message).and_then(|sources| test_program(&sources, false));
    match tested {
        Ok(proofs) => {
            json!({ "calls": proofs.ran.calls, "wrong": proofs.wrong, "broken": proofs.broken, "changed": proofs.changed, "endless": proofs.ran.endless })
        }
        Err(why) => json!({ "failed": why }),
    }
}

/// What the cases of the spec that pass do with their proofs tested.
#[derive(Default)]
pub struct Tally {
    /// How many cases have a module, and how many of them ran a test or an
    /// export of their own
    pub cases: usize,
    pub tests: usize,
    /// How many functions of them were called with arguments made up
    pub called: usize,
    /// The claims that are false, each with its case
    pub wrong: Vec<String>,
    /// The cases that pass, and fail here for another reason: a mistake of
    /// the tests of the proofs
    pub changed: Vec<String>,
    /// What a case promises that is not so
    pub broken: Vec<String>,
}

/// Does so many things on some threads, each of which adds to a tally of
/// its own.
pub(crate) fn in_threads<T: Default + Send>(count: usize, threads: usize, work: impl Fn(&mut T, usize) + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let work = || {
            let mut tally = T::default();
            loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                if index >= count {
                    return tally;
                }
                work(&mut tally, index);
            }
        };
        let threads: Vec<_> = (0..threads.max(1))
            .map(|_| std::thread::Builder::new().stack_size(encantis_core::STACK).spawn_scoped(scope, work).expect("a thread"))
            .collect();
        threads.into_iter().map(|thread| thread.join().expect("the work ends")).collect()
    })
}

/// Tests the proofs of each case of a compile region that passes, as
/// `passing.txt` lists them, on a few threads.
pub fn spec(cases: &[Case]) -> Tally {
    let listed = std::fs::read_to_string(passing_path()).expect("passing.txt");
    let passing: HashSet<&str> = listed.lines().collect();
    let compiled = |case: &&Case| case.block.compile && case.rule() == "Module" && case.errors().is_none();
    let cases: Vec<&Case> = cases.iter().filter(compiled).filter(|case| passing.contains(case.key().as_str())).collect();
    let tallies = in_threads(cases.len(), THREADS, |tally: &mut Tally, index| tally.add(cases[index]));
    let mut all = Tally::default();
    for tally in tallies {
        all.cases += tally.cases;
        all.tests += tally.tests;
        all.called += tally.called;
        all.wrong.extend(tally.wrong);
        all.changed.extend(tally.changed);
        all.broken.extend(tally.broken);
    }
    for list in [&mut all.wrong, &mut all.changed, &mut all.broken] {
        list.sort();
    }
    all
}

impl Tally {
    fn add(&mut self, case: &Case) {
        self.cases += 1;
        let of_case = |said: String| format!("{}: {said}", case.id());
        let sources = case.sources(&case.block.content, true).map_err(|errors| errors[0].message.clone());
        let proofs = match sources.and_then(|sources| test_program(&sources, case.block.check_host)) {
            Ok(proofs) => proofs,
            Err(why) => return self.changed.push(of_case(why)),
        };
        self.tests += usize::from(!proofs.ran.calls.is_empty());
        self.called += proofs.tried;
        // (its tests pass, and so they do here, or it is said why not. An
        // export may trap by itself.)
        let explained = |name: &String| proofs.ran.said.iter().any(|(said, _)| said == name);
        for (name, gave) in &proofs.ran.calls {
            if gave == "trap" && name.starts_with("test:") && !explained(name) {
                self.changed.push(of_case(format!("{name} fails where its proofs are tested")));
            }
        }
        self.changed.extend(proofs.changed.into_iter().map(of_case));
        self.wrong.extend(proofs.wrong.into_iter().map(of_case));
        self.broken.extend(proofs.broken.into_iter().map(of_case));
    }
}

/// A program with each statement `p op= e` of it written `p = p op (e)`,
/// where it has one: a statement that is a line of its own, of a place that
/// calls nothing, so that reading it twice does what reading it once does.
pub fn read_then_written(source: &str) -> Option<String> {
    const OPS: [&str; 10] = ["+", "-", "*", "/", "%", "&", "|", "^", "<<", ">>"];
    let mut found = false;
    let lines: Vec<String> = source
        .lines()
        .map(|line| {
            let statement = line.trim_start();
            let written = OPS.iter().find_map(|op| {
                let (place, value) = statement.split_once(&format!(" {op}= "))?;
                // (names, fields and indexes: a space is inside an index)
                let names = place.chars().all(|c| c.is_ascii_alphanumeric() || "_.[] &".contains(c));
                let mut depth = 0;
                let one = place.chars().all(|c| {
                    depth += i32::from(c == '[') - i32::from(c == ']');
                    c != ' ' || depth > 0
                });
                let is_place = names && one && place.starts_with(|c: char| c.is_ascii_lowercase());
                (is_place && !value.contains(['{', '}'])).then(|| format!("{place} = {place} {op} ({value})"))
            });
            match written {
                Some(written) => {
                    found = true;
                    format!("{}{written}", &line[..line.len() - statement.len()])
                }
                None => line.to_string(),
            }
        })
        .collect();
    found.then(|| lines.join("\n") + "\n")
}

/// Where a program with `p op= e` and the same with `p = p op (e)` are not
/// taken alike: the place computed with in one statement is the place read
/// and then written, so what the operator gives fits the place in both or
/// in neither. (The value of `p op= e` meets the type of `p` first, a range
/// too, and may be refused for that alone.)
fn apart(one: &[String], two: &[String]) -> Option<String> {
    let result = one.iter().find(|said| said.contains("(the result of '"));
    match (result, one.first(), two.first()) {
        (Some(result), _, None) => Some(format!("in one statement it is refused, {result}, and read and then written it is taken")),
        (_, None, Some(refused)) => Some(format!("in one statement it is taken, and read and then written it is refused, {refused}")),
        _ => None,
    }
}

/// What the functions at the edges of the proofs (`edgegen`) did.
#[derive(Default)]
pub struct Edges {
    pub taken: usize,
    pub refused: usize,
    /// What was said first of the ones refused, and how often
    pub errors: BTreeMap<String, usize>,
    /// A claim that is false, a crash: its program, by the kind of it, the
    /// smallest that shows it
    pub wrong: BTreeMap<String, (usize, String)>,
}

/// Writes `count` programs from a seed, and calls each function of those
/// that the compiler takes with its proofs tested, on so many threads.
pub fn edges(write: fn(&mut Rng) -> String, seed: u64, count: u64, workers: usize) -> Edges {
    let mut all = Edges::default();
    for tally in in_threads(count as usize, workers, |edges: &mut Edges, index| edges.add(&write(&mut Rng::of(seed, index as u64)))) {
        all.taken += tally.taken;
        all.refused += tally.refused;
        for (error, count) in tally.errors {
            *all.errors.entry(error).or_default() += count;
        }
        for (kind, (count, source)) in tally.wrong {
            all.found(kind, count, source);
        }
    }
    all
}

impl Edges {
    fn add(&mut self, source: &str) {
        let errors = |source: &str| -> Vec<String> {
            let compiled = compile(source, Options { tests: true, ..Options::default() });
            compiled.diagnostics.iter().filter(|d| d.severity != Severity::Warning).map(|refused| refused.message.clone()).collect()
        };
        let checked = std::panic::catch_unwind(|| {
            let said = errors(source);
            let apart = read_then_written(source).and_then(|plain| apart(&said, &errors(&plain)));
            match said.into_iter().next() {
                Some(refused) => (Err(refused), apart),
                None => (Ok(test(source, false)), apart),
            }
        });
        if let Ok((_, Some(apart))) = &checked {
            self.found("`p op= e` is not taken as `p = p op e` is".into(), 1, format!("{source}// {apart}\n"));
        }
        match checked.map(|(checked, _)| checked) {
            Ok(Err(refused)) => {
                self.refused += 1;
                *self.errors.entry(plain(&refused)).or_default() += 1;
            }
            Ok(Ok(Ok(proofs))) => {
                self.taken += 1;
                if let Some(wrong) = proofs.wrong.first() {
                    self.found(plain(wrong.split(" in proof:").next().unwrap_or(wrong)), 1, format!("{source}// {wrong}\n"));
                } else if let Some(changed) = &proofs.changed {
                    self.found("another result".into(), 1, format!("{source}// {changed}\n"));
                }
            }
            Ok(Ok(Err(why))) => self.found(plain(&why), 1, source.to_string()),
            Err(_) => self.found("a crash".into(), 1, source.to_string()),
        }
    }

    fn found(&mut self, kind: String, count: usize, source: String) {
        let found = self.wrong.entry(kind).or_insert((0, source.clone()));
        found.0 += count;
        if source.len() < found.1.len() {
            found.1 = source;
        }
    }
}
