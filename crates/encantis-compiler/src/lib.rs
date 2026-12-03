//! The Encantis compiler: the Rust port of `packages/compiler/`.
//! See `crates/PORTING.md` for how the port is laid out.

pub mod ast;
pub mod ast_any;
pub mod checker;
pub mod codegen;
pub mod data_pack;
pub mod types;
pub mod ast_json;
pub mod comments;
pub mod scan;
pub mod parser;
pub mod position;
pub mod prof;
pub mod utils;
pub mod wide_int;
pub mod loader;
pub mod formatter;
pub mod hash;
pub mod instances;
pub mod queries;
pub mod meta;
pub mod program;
