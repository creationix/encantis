//! From a syntax tree to a checked program (`hir`): names, types, constants
//! and the flow of control.

mod brands;
pub mod check;
pub mod consts;
mod enums;
mod expr;
pub mod hir;
mod nested;
mod optionals;
mod size;
pub mod types;
mod values;

pub use check::{check, Checked, Options, MAX_PUT_IN, MAX_TAKEN_IN, PUT_IN};
