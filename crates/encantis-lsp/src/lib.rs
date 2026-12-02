//! The Encantis language server: the Rust port of `packages/lsp/src/`.
//!
//! `Server` is the server on no transport and no file system (serve.ts's
//! `startServer(connection, options)`): it is given each JSON-RPC message of
//! the client and gives the messages to send, and what it needs of the world
//! is its `Host`. It builds for `wasm32-unknown-unknown`.
//!
//! `serve_stdio` (the `stdio` feature, on by default) is `encantis lsp`: the
//! server over stdin and stdout, reading the disk.

pub mod analysis;
pub mod complete;
pub mod hints;
pub mod outline;
pub mod recover;
pub mod rename;
pub mod rpc;
pub mod scan;
pub mod serve;
#[cfg(feature = "stdio")]
pub mod stdio;
pub mod text;
pub mod uri;
pub mod words;

pub use rpc::{Answer, ClientHost, FoundFiles, Host, NoHost};
pub use serve::Server;
#[cfg(feature = "stdio")]
pub use stdio::serve_stdio;
