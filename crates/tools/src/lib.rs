//! What checks the Rust compiler: the spec's cases (`spec`), running them
//! (`run`), the comparison with the TypeScript compiler (`diff`), and the
//! fuzzer that compares the two on programs of its own (`fuzz`).

pub mod diff;
pub mod disturb;
pub mod format_diff;
pub mod fuzz;
pub mod lsp_diff;
pub mod run;
pub mod spec;
pub mod syntax_diff;
