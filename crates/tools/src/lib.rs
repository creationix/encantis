//! What checks the Rust compiler: the spec's cases (`spec`), running them
//! (`run`), with each proof tested too (`proofs`), the comparison with the
//! TypeScript compiler (`diff`) and of the formatter with the released one
//! (`format_diff`, on programs that `disturb` makes), and the fuzzer that compares the two on
//! programs of its own (`fuzz`).

pub mod ask_diff;
pub mod comments;
pub mod diff;
pub mod disturb;
pub mod edited;
pub mod execute;
pub mod format_diff;
pub mod fuzz;
pub mod lsp_diff;
pub mod made_calls;
pub mod made_generic;
pub mod names_diff;
mod net;
pub mod proofs;
pub mod run;
pub mod spec;
pub mod syntax_diff;
