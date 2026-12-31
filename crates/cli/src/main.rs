//! `ents`: the Encantis command line in Rust, while the compiler grows
//! beside the TypeScript one. `ents --help` lists what it does.

use std::process::ExitCode;

fn main() -> ExitCode {
    encantis_cli::with_stack(|| encantis_cli::command::main(std::env::args().skip(1).collect()))
}
