//! The `ents` command as a library: its commands, and the host its tests
//! run on.

#[cfg(feature = "run")]
pub mod test_host;
#[cfg(feature = "run")]
pub use wasmtime;

pub mod cli;
