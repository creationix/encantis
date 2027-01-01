//! What checks the Rust compiler: the spec's cases (`spec`), running them
//! (`run`), with each proof tested too (`proofs`), the comparison with the
//! TypeScript compiler (`diff`), of the formatter with the released one
//! (`format_diff`, on programs that `disturb` makes) and of the language
//! server with its (`lsp_diff`, `ask_diff`, `names_diff`), the source maps
//! (`maps`), what every program has to have (`comments`, `edited`,
//! `fixes`), a program of one file beside the same one of two (`split`),
//! and the fuzzer that compares the two compilers on programs of its own
//! (`fuzz`).

pub mod ask_diff;
pub mod comments;
pub mod diff;
pub mod disturb;
pub mod edited;
pub mod execute;
pub mod fixes;
pub mod format_diff;
pub mod fuzz;
pub mod lsp_diff;
pub mod made_calls;
pub mod made_generic;
pub mod maps;
pub mod names_diff;
mod net;
pub mod proofs;
pub mod run;
pub mod spec;
pub mod split;
pub mod syntax_diff;
