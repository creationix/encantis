//! The Encantis compiler's core: source text in, diagnostics and a wasm
//! module out. It reads no file, starts no thread and asks no clock, so it
//! builds for wasm32-unknown-unknown and runs in an editor as it does in the
//! command. docs/design/rust-compiler.md says how it is laid out.

pub mod diag;
pub mod lower;
pub mod sema;
pub mod span;
pub mod syntax;
pub mod wasm;

use diag::{Diagnostic, Severity};

/// The stack a compile needs, in bytes. The compiler walks a program as
/// deep as it nests, which the parser bounds (`syntax::parser::MAX_DEPTH`,
/// reference 2.12): a program at that bound takes under a tenth of this
/// where the compiler is built optimized, and under half where it is not.
/// The core starts no thread, so what runs it gives it a thread of this
/// size, or a wasm stack of it.
pub const STACK: usize = 64 << 20;

/// What compiling one module's source gives.
pub struct Compiled {
    /// Errors, warnings and what is not supported yet, in the order found.
    pub diagnostics: Vec<Diagnostic>,
    /// The module, where the source has no error and uses nothing that is
    /// not supported yet.
    pub module: Option<wasm::Module>,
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
}

/// Compiles one module that imports no other source.
pub fn compile(source: &str, options: Options) -> Compiled {
    match syntax::parse(source) {
        Ok(ast) => compile_tree(&ast, source, options),
        Err(e) => Compiled { diagnostics: vec![Diagnostic::error(e.span, e.message)], module: None },
    }
}

/// Compiles a source text that is parsed already.
pub fn compile_tree(ast: &syntax::ast::Ast, source: &str, options: Options) -> Compiled {
    let checked = sema::check(ast, source, &sema::Options { tests: options.tests });
    let stop = checked.diagnostics.iter().any(|d| d.severity != Severity::Warning);
    let mut diagnostics = checked.diagnostics;
    let module = if stop {
        None
    } else {
        match lower::lower(&checked.program, options.tests) {
            Ok(module) => Some(module),
            Err(errors) => {
                diagnostics.extend(errors);
                None
            }
        }
    };
    Compiled { diagnostics, module }
}
