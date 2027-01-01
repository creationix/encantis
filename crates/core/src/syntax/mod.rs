//! Source text to a syntax tree: the lexer, the tree and the parser. And to
//! the same text laid out one way: the formatter.

pub mod advice;
pub mod ast;
pub mod format;
mod join;
pub mod lexer;
pub mod parser;
pub mod walk;

pub use parser::{parse, parse_rule, read, Reading, Rule, SyntaxError};
