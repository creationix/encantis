//! What `encantis wasm` does after the compiler, on WAT from anywhere (the
//! TypeScript compiler's, for comparing the two commands):
//!
//!   wat_tool <in.wat> <out.wasm> [-O | --release]
//!
//! Prints `unoptimized optimized gzip brotli` (optimized is `-` without a
//! flag), the sizes `encantis wasm --size` prints.

use encantis_cli::wasm::{brotli_size, gzip_size, wat_to_wasm};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, output, flags @ ..] = &args[..] else {
        eprintln!("usage: wat_tool <in.wat> <out.wasm> [-O | --release]");
        std::process::exit(2);
    };
    let unoptimized = wat_to_wasm(&std::fs::read_to_string(input).unwrap()).unwrap_or_else(|e| {
        eprintln!("WAT error: {e}");
        std::process::exit(1);
    });
    let (written, optimized) = optimize(&unoptimized, flags.first().map(String::as_str));
    std::fs::write(output, &written).unwrap();
    println!("{} {optimized} {} {}", unoptimized.len(), gzip_size(&written), brotli_size(&written));
}

/// The module to write, and its size where it was optimized
#[cfg(feature = "opt")]
fn optimize(unoptimized: &[u8], flag: Option<&str>) -> (Vec<u8>, String) {
    use encantis_cli::opt::{optimize_wasm, OptimizeMode};
    let Some(flag) = flag else { return (unoptimized.to_vec(), "-".to_string()) };
    let mode = if flag == "--release" { OptimizeMode::Release } else { OptimizeMode::Optimize };
    let written = optimize_wasm(unoptimized, mode).unwrap_or_else(|e| {
        eprintln!("Error: {e}");
        std::process::exit(1);
    });
    let size = written.len().to_string();
    (written, size)
}

#[cfg(not(feature = "opt"))]
fn optimize(unoptimized: &[u8], _flag: Option<&str>) -> (Vec<u8>, String) {
    (unoptimized.to_vec(), "-".to_string())
}
