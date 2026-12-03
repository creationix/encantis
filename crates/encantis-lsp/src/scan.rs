// The scanner is the compiler's, which the compiler's queries share.
pub use encantis_compiler::scan::*;

use crate::text::{units, Text};

// Where a name is first written as a whole name in a text, from an offset on
pub fn name_after(text: &Text, name: &str, from: usize) -> Option<usize> {
    encantis_compiler::scan::name_after(&text.u, &units(name), from)
}
