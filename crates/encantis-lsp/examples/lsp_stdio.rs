//! The language server on stdin and stdout, as `encantis lsp` is to be:
//! what `bun crates/tools/lsp-stdio.ts` compares with the TypeScript command.

fn main() {
    std::process::exit(encantis_lsp::serve_stdio());
}
