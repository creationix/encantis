//! Builds binaryen's library from its source, at the one version the
//! command line optimizes with, and links it in.
//!
//! The source is `BINARYEN_SRC`, a directory that holds it (a checkout of
//! the tag or its tarball unpacked), or, where that is not set, a clone of
//! the tag made here into the build's own directory. Either has to be the
//! version below: the released compiler optimizes with the npm package of
//! that version, and the two are held to the same bytes.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The version, as `ents --version` and binaryen's CMakeLists.txt say it.
const VERSION: &str = "129";
const TAG: &str = "version_129";
/// The commit the tag names.
const COMMIT: &str = "d0e2be9edd0052e487dde1d8d85d10f1338af584";
const REPOSITORY: &str = "https://github.com/WebAssembly/binaryen.git";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=BINARYEN_SRC");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let source = match std::env::var_os("BINARYEN_SRC") {
        Some(dir) => PathBuf::from(dir),
        None => cloned(&out),
    };
    check_version(&source);

    // What binaryen's own build makes by default, as one static library and
    // without its tools and tests. (Its warnings are no errors here: a
    // newer C++ compiler than the release was made with has new ones.)
    let built = cmake::Config::new(&source)
        .profile("Release")
        .define("BUILD_STATIC_LIB", "ON")
        .define("BUILD_TESTS", "OFF")
        .define("BUILD_TOOLS", "OFF")
        .define("ENABLE_WERROR", "OFF")
        .build_target("binaryen")
        .build();
    let lib = built.join("build").join("lib");
    println!("cargo:rustc-link-search=native={}", lib.display());
    // (where a generator has a directory for each configuration)
    println!("cargo:rustc-link-search=native={}", lib.join("Release").display());
    println!("cargo:rustc-link-lib=static=binaryen");

    // binaryen is C++: its standard library is the system's
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    match (target_os.as_str(), target_env.as_str()) {
        (_, "msvc") => {}
        ("macos" | "ios" | "freebsd" | "openbsd", _) => println!("cargo:rustc-link-lib=dylib=c++"),
        _ => println!("cargo:rustc-link-lib=dylib=stdc++"),
    }
    println!("cargo:version={VERSION}");
}

/// The tag's source, cloned once into the build's directory.
fn cloned(out: &Path) -> PathBuf {
    let dir = out.join(format!("binaryen-{TAG}"));
    if head_of(&dir).as_deref() != Some(COMMIT) {
        let _ = std::fs::remove_dir_all(&dir);
        let status = Command::new("git")
            .args(["clone", "--quiet", "--depth", "1", "--branch", TAG, "-c", "advice.detachedHead=false", REPOSITORY])
            .arg(&dir)
            .status();
        match status {
            Ok(status) if status.success() => {}
            Ok(status) => fail(&format!("git clone of {REPOSITORY} at {TAG} failed ({status})")),
            Err(e) => fail(&format!("git could not be run to fetch binaryen {VERSION}: {e}")),
        }
        match head_of(&dir) {
            Some(head) if head == COMMIT => {}
            head => fail(&format!("the tag {TAG} of {REPOSITORY} is {head:?}, not the commit {COMMIT} this build is pinned to")),
        }
    }
    dir
}

fn head_of(dir: &Path) -> Option<String> {
    let out = Command::new("git").arg("-C").arg(dir).args(["rev-parse", "HEAD"]).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The source says its version where its build is declared.
fn check_version(source: &Path) {
    let lists = source.join("CMakeLists.txt");
    let text = match std::fs::read_to_string(&lists) {
        Ok(text) => text,
        Err(e) => fail(&format!("{} is not binaryen's source: {e}", lists.display())),
    };
    let wanted = format!("VERSION {VERSION})");
    if !text.lines().any(|line| line.starts_with("project(binaryen") && line.ends_with(&wanted)) {
        fail(&format!("{} is not binaryen {VERSION}, the one version this build links", source.display()));
    }
}

fn fail(why: &str) -> ! {
    eprintln!("encantis-binaryen: {why}");
    eprintln!("encantis-binaryen: set BINARYEN_SRC to a directory with binaryen {VERSION}'s source ({REPOSITORY}, tag {TAG})");
    std::process::exit(1);
}
