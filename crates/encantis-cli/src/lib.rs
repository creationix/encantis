//! The `encantis` command: the Rust port of `packages/cli/`.
//!
//! - `cli`: the command itself (`cli.ts`)
//! - `wasm`: assembling the compiler's WAT, and measuring a module (`wasm.ts`)
//! - `opt`: optimizing with binaryen (`wasm.ts`), the `opt` feature
//! - `test_host`: the host of a module's inline tests (`test-host.ts`), the
//!   `run` feature
//! - `wasi`: WASI preview1 for `encantis run`, the `run` feature

pub mod cli;
#[cfg(feature = "opt")]
pub mod opt;
#[cfg(feature = "run")]
pub mod test_host;
#[cfg(feature = "run")]
pub mod wasi;
pub mod wasm;

/// The engine, for what runs a module the command wrote
#[cfg(feature = "run")]
pub use wasmtime;
