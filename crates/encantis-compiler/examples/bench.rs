//! Times a build, phase by phase: a program is read, parsed, checked and
//! (with `--wat`) compiled to WAT N times in one process.
//!
//!   bench [-n N] [--wat] [--tests] [--modules] [--edit] <entry.ents>
//!
//! Prints, per phase, the time of the first pass (a cold process: the grammar
//! is worked out, the allocator is empty), the best and the mean of the
//! others, and how many allocations a pass makes. `--modules` lists the
//! check of each module (best pass). `--tests` checks and builds with the
//! tests, as the editor checks. `--edit` times what the language server does
//! after an edit of the entry file: parse that file again, check the whole
//! program again (the other files' trees are kept).
//!
//! This is the CLI's `check` and `wasm` without the process start and without
//! assembling the WAT.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use encantis_compiler::checker::{self, TypecheckOptions};
use encantis_compiler::loader::{self, LoadOptions};
use encantis_compiler::parser::{parse, ParseOptions};
use encantis_compiler::{codegen, prof};

struct Counting;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static ALLOCATED: AtomicU64 = AtomicU64::new(0);

// The one `unsafe` of the crate, and only of this example: counting needs a
// global allocator, a trait that is unsafe to implement. It only forwards.
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        ALLOCATED.fetch_add(layout.size() as u64, Ordering::Relaxed);
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        ALLOCATED.fetch_add(new_size as u64, Ordering::Relaxed);
        System.realloc(ptr, layout, new_size)
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

#[derive(Default)]
struct Marks {
    open: Vec<(&'static str, String, Instant)>,
    // phase -> seconds of this pass
    phases: HashMap<&'static str, f64>,
    // (phase, of) -> seconds of this pass
    of: Vec<(&'static str, String, f64)>,
}

thread_local! {
    static MARKS: RefCell<Marks> = RefCell::new(Marks::default());
}

fn mark(phase: &'static str, of: &str, enter: bool) {
    MARKS.with(|m| {
        let mut m = m.borrow_mut();
        if enter {
            m.open.push((phase, of.to_string(), Instant::now()));
        } else if let Some((phase, of, since)) = m.open.pop() {
            let took = since.elapsed().as_secs_f64();
            *m.phases.entry(phase).or_default() += took;
            m.of.push((phase, of, took));
        }
    });
}

const PHASES: [&str; 8] = ["read", "parse", "check", "instances", "finalize", "check total", "codegen", "total"];

#[derive(Default, Clone)]
struct Pass {
    phases: HashMap<&'static str, f64>,
    of: Vec<(&'static str, String, f64)>,
    allocations: u64,
    allocated: u64,
    errors: usize,
    wat: usize,
}

fn run() {
    let mut n = 20;
    let (mut wat, mut tests, mut list, mut edit) = (false, false, false, false);
    let mut entry = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-n" => n = args.next().and_then(|s| s.parse().ok()).unwrap_or(n),
            "--wat" => wat = true,
            "--tests" => tests = true,
            "--modules" => list = true,
            "--edit" => edit = true,
            _ => entry = Some(arg),
        }
    }
    let Some(entry) = entry else {
        eprintln!("bench [-n N] [--wat] [--tests] [--modules] [--edit] <entry.ents>");
        std::process::exit(2);
    };
    let entry = std::fs::canonicalize(&entry).expect("the entry file").to_string_lossy().to_string();
    prof::set_hook(Some(mark));

    // What an edit keeps: the files as read and the trees of the other files
    let mut kept: Option<loader::LoadResult> = None;
    let mut passes: Vec<Pass> = Vec::new();
    for _ in 0..n.max(1) {
        MARKS.with(|m| *m.borrow_mut() = Marks::default());
        let (allocations, allocated) = (ALLOCATIONS.load(Ordering::Relaxed), ALLOCATED.load(Ordering::Relaxed));
        let start = Instant::now();
        let mut pass = Pass::default();

        let load = match kept.take().filter(|_| edit) {
            Some(mut load) => {
                // The entry file again, the others as they are
                let since = Instant::now();
                let source = load.modules[&entry].source.clone();
                let parsed = parse(&source, &ParseOptions { file_path: Some(entry.clone()), ..Default::default() });
                load.modules.get_mut(&entry).unwrap().module = Rc::new(parsed.module.expect("parses"));
                pass.phases.insert("parse", since.elapsed().as_secs_f64());
                load
            }
            None => {
                // Read, then parse what was read: the loader reads as it goes
                let since = Instant::now();
                let files: RefCell<HashMap<String, Option<String>>> = RefCell::new(HashMap::new());
                let read_time = RefCell::new(0.0);
                let read = |path: &str| {
                    let since = Instant::now();
                    let text = files.borrow_mut().entry(path.to_string()).or_insert_with(|| std::fs::read_to_string(path).ok()).clone();
                    *read_time.borrow_mut() += since.elapsed().as_secs_f64();
                    text
                };
                let load = loader::load_module(&entry, LoadOptions { include_tests: tests }, &read);
                let read_time = *read_time.borrow();
                pass.phases.insert("read", read_time);
                pass.phases.insert("parse", since.elapsed().as_secs_f64() - read_time);
                load
            }
        };
        if !load.errors.is_empty() {
            for e in &load.errors {
                eprintln!("{}: {}", e.file_path, e.message);
            }
            std::process::exit(1);
        }

        let since = Instant::now();
        let modules = codegen::checker_modules(&load.modules);
        let options = TypecheckOptions { include_tests: Some(tests), ..Default::default() };
        let result = checker::typecheck_program(&modules, &entry, Some(&options));
        pass.phases.insert("check total", since.elapsed().as_secs_f64());
        pass.errors = result.errors.len();

        if wat && result.errors.is_empty() {
            let since = Instant::now();
            let text = if tests {
                codegen::program_to_wat_with_tests(&load.modules, &result.results, &entry, None).map(|t| t.wat)
            } else {
                codegen::program_to_wat(&load.modules, &result.results, &entry, None)
            };
            pass.phases.insert("codegen", since.elapsed().as_secs_f64());
            pass.wat = text.map(|t| t.len()).unwrap_or_else(|e| panic!("codegen: {e:?}"));
        }
        pass.phases.insert("total", start.elapsed().as_secs_f64());
        pass.allocations = ALLOCATIONS.load(Ordering::Relaxed) - allocations;
        pass.allocated = ALLOCATED.load(Ordering::Relaxed) - allocated;
        MARKS.with(|m| {
            let m = m.borrow();
            for (phase, took) in &m.phases {
                pass.phases.insert(phase, *took);
            }
            pass.of = m.of.clone();
        });
        if passes.is_empty() {
            let lines: usize = load.modules.values().map(|m| m.source.lines().count()).sum();
            println!("{entry}: {} modules, {lines} lines, {} errors{}", load.modules.len(), pass.errors, if wat { format!(", {} bytes of WAT", pass.wat) } else { String::new() });
        }
        passes.push(pass);
        // Dropping the trees and the results is part of no phase
        if edit {
            kept = Some(load);
        }
    }

    let ms = |s: f64| format!("{:9.2}", s * 1e3);
    let rest = if passes.len() > 1 { &passes[1..] } else { &passes[..] };
    println!("{:<12} {:>9} {:>9} {:>9}   (ms; {} passes)", "phase", "first", "best", "mean", passes.len());
    for phase in PHASES {
        if !passes.iter().any(|p| p.phases.contains_key(phase)) {
            continue;
        }
        let of = |p: &Pass| p.phases.get(phase).copied().unwrap_or(0.0);
        let best = rest.iter().map(of).fold(f64::INFINITY, f64::min);
        let mean = rest.iter().map(of).sum::<f64>() / rest.len() as f64;
        println!("{phase:<12} {} {} {}", ms(of(&passes[0])), ms(best), ms(mean));
    }
    let last = passes.last().unwrap();
    println!("allocations  {} a pass, {:.1} MB", last.allocations, last.allocated as f64 / 1e6);
    if list {
        let best = rest.iter().min_by(|a, b| a.phases["total"].total_cmp(&b.phases["total"])).unwrap();
        let mut rows: Vec<&(&'static str, String, f64)> = best.of.iter().filter(|(_, _, took)| *took >= 0.0002).collect();
        rows.sort_by(|a, b| b.2.total_cmp(&a.2));
        for (phase, of, took) in rows {
            println!("  {} {phase:<10} {}", ms(*took), of.rsplit('/').next().unwrap_or(of));
        }
    }
}

fn main() {
    // The compiler recurses as deep as the source nests.
    std::thread::Builder::new().stack_size(1 << 30).spawn(run).unwrap().join().unwrap();
}
