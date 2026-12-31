//! From a syntax tree to a checked program (`hir`): names, types, constants
//! and the flow of control.

mod brands;
mod bulk;
pub mod check;
pub mod consts;
mod enums;
mod expr;
mod flow;
mod hints;
pub mod hir;
mod imports;
mod memory;
mod modules;
mod nested;
mod optionals;
mod proof;
mod reads;
mod size;
mod sums;
pub mod types;
mod values;
mod views;
pub mod worked;
mod writes;

pub use check::{check, Checked, Options, MAX_PUT_IN, MAX_TAKEN_IN, PUT_IN};
pub use values::MAX_REGISTERS;
