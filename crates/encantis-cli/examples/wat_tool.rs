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
    let mut written = unoptimized.clone();
    let mut optimized = "-".to_string();
    #[cfg(feature = "opt")]
    if let Some(flag) = flags.first() {
        use encantis_cli::opt::{optimize_wasm, OptimizeMode};
        let mode = if flag == "--release" { OptimizeMode::Release } else { OptimizeMode::Optimize };
        written = optimize_wasm(&unoptimized, mode).unwrap_or_else(|e| {
            eprintln!("Error: {e}");
            std::process::exit(1);
        });
        optimized = written.len().to_string();
    }
    #[cfg(not(feature = "opt"))]
    let _ = flags;
    std::fs::write(output, &written).unwrap();
    println!("{} {optimized} {} {}", unoptimized.len(), gzip_size(&written), brotli_size(&written));
}
