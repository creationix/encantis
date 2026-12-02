// The stack of the WebAssembly module. The compiler recurses as deep as the
// source nests (the native command gives it a thread with a stack of 1 GiB);
// the linker's default for wasm is 1 MiB. See the README for what was
// measured.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        println!("cargo:rustc-link-arg=-zstack-size={}", 64 * 1024 * 1024);
    }
    println!("cargo:rerun-if-changed=build.rs");
}
