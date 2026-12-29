//! Source text to a syntax tree: the lexer, the tree and the parser.

pub mod advice;
pub mod ast;
pub mod lexer;
pub mod parser;

pub use parser::{parse, parse_rule, Rule, SyntaxError};
