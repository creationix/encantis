//! From a syntax tree to a checked program (`hir`): names, types, constants
//! and the flow of control.

pub mod amount;
mod applied;
mod brands;
mod bulk;
pub mod check;
pub mod consts;
pub mod count;
mod enums;
mod expr;
mod flow;
mod generics;
mod hints;
pub mod hir;
mod imports;
mod memory;
mod modules;
mod nested;
mod noted;
mod numbers;
mod optionals;
mod params;
mod proof;
mod reads;
mod size;
mod sums;
pub mod types;
mod values;
mod views;
pub mod whole;
pub mod worked;
mod writes;

pub use check::{check, check_placed, Checked, Options, MAX_PUT_IN, MAX_TAKEN_IN, PUT_IN};
pub use values::MAX_REGISTERS;
