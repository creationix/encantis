//! What checks the Rust compiler: the spec's cases (`spec`), running them
//! (`run`), and the comparison with the TypeScript compiler (`diff`).

pub mod diff;
pub mod run;
pub mod spec;
pub mod syntax_diff;
