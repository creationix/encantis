//! What checks the Rust compiler: the spec's cases (`spec`), running them
//! (`run`), with each proof tested too (`proofs`), the comparison with the
//! TypeScript compiler (`diff`) and of the formatter with the released one
//! (`format_diff`, on programs that `disturb` makes), the source maps
//! (`maps`), a program of one file beside the same one of two (`split`), and
//! the fuzzer that compares the two compilers on programs of its own
//! (`fuzz`), and that on the programs which the TypeScript compiler's own
//! tests hold (`texts`).

pub mod diff;
pub mod disturb;
pub mod execute;
pub mod format_diff;
pub mod fuzz;
pub mod lsp_diff;
pub mod made_calls;
pub mod made_generic;
pub mod maps;
pub mod proofs;
pub mod run;
pub mod spec;
pub mod split;
pub mod syntax_diff;
pub mod texts;
