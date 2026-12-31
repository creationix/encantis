//! What checks the Rust compiler: the spec's cases (`spec`), running them
//! (`run`), with each proof tested too (`proofs`), the comparison with the
//! TypeScript compiler (`diff`), and the fuzzer that compares the two on
//! programs of its own (`fuzz`).

pub mod diff;
pub mod execute;
pub mod fuzz;
pub mod made_calls;
pub mod made_generic;
pub mod proofs;
pub mod run;
pub mod spec;
pub mod syntax_diff;
