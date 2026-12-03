//! Encantis semantic analysis (docs/compiler-design.md, section 5): a
//! module's items and bodies (`hir`, `lower`), its declarations resolved
//! (`env`), every body checked (`check`), and the compile-time values they
//! compute (`konst`, `eval`).

pub mod check;
pub mod diag;
pub mod env;
pub mod eval;
pub mod hir;
pub mod konst;
pub mod lower;
pub mod ty;

pub use diag::{Diagnostic, Pass, Severity};
pub use ty::{TypeData, TypeId, Types};
