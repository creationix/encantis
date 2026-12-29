//! From a syntax tree to a checked program (`hir`): names, types, constants
//! and the flow of control.

pub mod check;
pub mod consts;
mod expr;
pub mod hir;
mod nested;
pub mod types;

pub use check::{check, Checked, Options, MAX_PUT_IN, MAX_TAKEN_IN, PUT_IN};
