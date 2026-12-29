//! From a syntax tree to a checked program (`hir`): names, types, constants
//! and the flow of control.

pub mod check;
pub mod consts;
mod expr;
pub mod hir;
mod memory;
mod nested;
mod proof;
mod size;
pub mod types;
mod values;

pub use check::{check, Checked, Options};
