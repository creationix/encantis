//! The Encantis compiler's core: source text in, diagnostics and a wasm
//! module out. It reads no file, starts no thread and asks no clock, so it
//! builds for wasm32-unknown-unknown and runs in an editor as it does in the
//! command. docs/design/rust-compiler.md says how it is laid out.

pub mod claims;
pub mod crosses;
pub mod data;
pub mod diag;
pub mod host;
pub mod load;
pub mod lower;
pub mod order;
pub mod places;
pub mod sema;
pub mod span;
pub mod syntax;
pub mod wasm;

use diag::{Diagnostic, Severity};
use load::Sources;
use syntax::ast::Ast;

/// The stack a compile needs, in bytes. The compiler walks a program as
/// deep as it nests, which the parser bounds (`syntax::parser::MAX_DEPTH`,
/// reference 2.12): a program at that bound takes under a tenth of this
/// where the compiler is built optimized, and under half where it is not.
/// The core starts no thread, so what runs it gives it a thread of this
/// size, or a wasm stack of it.
pub const STACK: usize = 64 << 20;

/// What compiling one module's source gives.
#[derive(Default)]
pub struct Compiled {
    /// Errors, warnings and what is not supported yet, in the order found.
    pub diagnostics: Vec<Diagnostic>,
    /// The module, where the source has no error and uses nothing that is
    /// not supported yet.
    pub module: Option<wasm::Module>,
    /// Where the source tests an index or a range that is known to fit,
    /// and is not tested where the program runs (`compile_testing`).
    pub untested: Vec<u32>,
    /// Where the program is taken at its word (`check --unchecked`)
    pub unchecked: Vec<(u32, sema::unchecked::Unchecked)>,
    /// What each name in the source is, for an editor
    pub names: sema::names::Names,
    /// What could stand at the place that `Options::asked` names
    pub offered: Option<sema::offered::Offered>,
    /// The program as it is checked, as far as it is
    pub program: sema::hir::Program,
}

impl Compiled {
    pub fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics.iter().filter(|d| d.severity == Severity::Error)
    }
    pub fn unsupported(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics.iter().filter(|d| d.severity == Severity::Unsupported)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// A test build: each `test` block is a function, exported as
    /// `test:<name>`, and a false `assert` reports where it is.
    pub tests: bool,
    /// Every value an exported function is given is checked to be of its
    /// type where it comes in (`--check-host`)
    pub check_host: bool,
    /// A test build that also tests what the compiler proved, and wrote no
    /// check for, with the values the program has where it runs (`claims`):
    /// for finding a wrong proof, never what is shipped
    pub test_proofs: bool,
    /// What the TypeScript compiler writes, where this one writes less on
    /// purpose: a slice that lies in memory is loaded whole where only its
    /// address is used, and a view is computed whole where one part of it is
    /// (issue 952); the bytes of a slice from the host are compared with
    /// 4 GiB too (issue 946); and the length of one that goes out is
    /// compared with 0 to be a condition. For telling these differences
    /// from any other, never what is shipped
    pub as_released: bool,
    /// Where a name stands after a dot, for an editor that completes it
    /// (`Compiled::offered`)
    pub asked: Option<u32>,
}

/// Compiles one module that imports no other source.
pub fn compile(source: &str, options: Options) -> Compiled {
    match Sources::of(ENTRY, source) {
        Ok(sources) => compile_sources(&sources, options),
        Err(e) => Compiled { diagnostics: vec![Diagnostic::error(e.span, e.message)], ..Compiled::default() },
    }
}

/// The same of a text that is parsed already, or of what of it reads.
pub fn compile_tree(ast: Ast, source: &str, options: Options) -> Compiled {
    compile_sources(&Sources::of_tree(ENTRY, source, ast), options)
}

/// The path of a source text that no path was given for.
const ENTRY: &str = "main.ents";

/// Compiles the files of a program (`load`). The places of what is said are
/// in their one text: `Sources::file_at` and `Sources::line_col` say where.
pub fn compile_sources(sources: &Sources, options: Options) -> Compiled {
    compile_testing(sources, options, &[])
}

/// As `compile_sources`, and an index or a range that the program tests at
/// one of the places `tested` (of `Compiled::untested`) is tested where the
/// program runs, though it is known to fit. For a comparison with a
/// compiler that proves less: where its module is this one, the two differ
/// in those tests and in nothing else.
pub fn compile_testing(sources: &Sources, options: Options, tested: &[u32]) -> Compiled {
    built(sources, options, tested, sema::check)
}

/// As `compile_sources`, and beside the module, which is the same one, its
/// functions with where each of their instructions comes from in the source.
pub fn compile_placed(sources: &Sources, options: Options) -> (Compiled, Vec<places::Code>) {
    let compiled = built(sources, options, &[], sema::check_placed);
    let marked = compiled.module.as_ref().and_then(|_| lower::lower(&compiled.program, &build(options, true)).ok());
    let places = compiled.module.as_ref().zip(marked).map_or(Vec::new(), |(module, marked)| places::places(module, marked, sources));
    (compiled, places)
}

fn build(options: Options, places: bool) -> lower::Build {
    let Options { tests, test_proofs: proofs, check_host, as_released, .. } = options;
    lower::Build { tests: tests || proofs, proofs, check_host, as_released, places }
}

fn built(sources: &Sources, options: Options, tested: &[u32], check: fn(&Sources, &sema::Options) -> sema::Checked) -> Compiled {
    let tests = options.tests || options.test_proofs;
    let mut checked = check(sources, &sema::Options { tests, tested, asked: options.asked });
    let mut diagnostics = checked.diagnostics;
    let stop = diagnostics.iter().any(|d| d.severity != Severity::Warning);
    let module = if stop {
        None
    } else {
        if options.test_proofs {
            claims::claim(&mut checked.program);
        }
        match lower::lower(&checked.program, &build(options, false)) {
            Ok(module) => Some(module),
            Err(errors) => {
                diagnostics.extend(errors);
                None
            }
        }
    };
    Compiled {
        diagnostics,
        module,
        untested: checked.untested,
        unchecked: checked.unchecked,
        names: checked.names,
        offered: checked.offered,
        program: checked.program,
    }
}
