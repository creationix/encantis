//! Builds binaryen's library from its source, at the one version the
//! command line optimizes with, and links it in.
//!
//! The source is `BINARYEN_SRC`, a directory that holds it (a checkout of
//! the tag or its tarball unpacked), or, where that is not set, a clone of
//! the tag made here into the build's own directory. Either has to be the
//! version below: the released compiler optimizes with the npm package of
//! that version, and the two are held to the same bytes.
//!
//! `BINARYEN_KEEP` names a directory to keep the built library in. A later
//! build finds it there, with the commit and the target it was built for,
//! and links it without building: CI keeps it from run to run.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The version, as `ents --version` and binaryen's CMakeLists.txt say it.
const VERSION: &str = "129";
const TAG: &str = "version_129";
/// The commit the tag names.
const COMMIT: &str = "d0e2be9edd0052e487dde1d8d85d10f1338af584";
const REPOSITORY: &str = "https://github.com/WebAssembly/binaryen.git";
/// The file that says what a kept library was built from.
const STAMP: &str = "binaryen.built";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=BINARYEN_SRC");
    println!("cargo:rerun-if-env-changed=BINARYEN_KEEP");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let target = std::env::var("TARGET").expect("cargo sets TARGET");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc");

    // With Microsoft's compiler binaryen's build links the static C runtime
    // (`/MT`, its CMakeLists.txt says why), and a program has one runtime:
    // the command is built with it too. The workspace's .cargo/config.toml
    // asks for that.
    let features = std::env::var("CARGO_CFG_TARGET_FEATURE").unwrap_or_default();
    if msvc && !features.split(',').any(|feature| feature == "crt-static") {
        stop(
            "binaryen links the static C runtime on Windows, and this build links the other: \
             build with RUSTFLAGS=-Ctarget-feature=+crt-static, as the workspace's .cargo/config.toml does",
        );
    }

    // A library kept from an earlier build of the same commit for the same
    // target is linked as it is, with no source and no C++ compiler.
    let name = if msvc { "binaryen.lib" } else { "libbinaryen.a" };
    let stamp = format!("binaryen {VERSION} at {COMMIT} for {target}\n");
    let keep = std::env::var_os("BINARYEN_KEEP").map(PathBuf::from);
    let kept =
        keep.as_ref().filter(|keep| keep.join(name).is_file() && std::fs::read_to_string(keep.join(STAMP)).is_ok_and(|s| s == stamp));
    let lib = match kept {
        Some(keep) => keep.clone(),
        None => {
            let (built, pinned) = build(&out, name);
            match keep {
                // (a source that is given is kept only where it says it is the commit)
                Some(keep) if pinned => {
                    let copied = std::fs::create_dir_all(&keep)
                        .and_then(|()| std::fs::copy(built.join(name), keep.join(name)))
                        .and_then(|_| std::fs::write(keep.join(STAMP), &stamp));
                    match copied {
                        Ok(()) => keep,
                        Err(e) => stop(&format!("the library could not be kept in {}: {e}", keep.display())),
                    }
                }
                _ => built,
            }
        }
    };
    println!("cargo:rustc-link-search=native={}", lib.display());
    println!("cargo:rustc-link-lib=static=binaryen");

    // binaryen is C++: its standard library is the system's
    match (target_os.as_str(), msvc) {
        (_, true) => {}
        ("macos" | "ios" | "freebsd" | "openbsd", _) => println!("cargo:rustc-link-lib=dylib=c++"),
        _ => println!("cargo:rustc-link-lib=dylib=stdc++"),
    }
    println!("cargo:version={VERSION}");
}

/// The library built from the source: the directory it is in, and whether
/// the source is known to be the commit.
fn build(out: &Path, name: &str) -> (PathBuf, bool) {
    let (source, pinned) = match std::env::var_os("BINARYEN_SRC") {
        Some(dir) => {
            let dir = PathBuf::from(dir);
            let pinned = dir.join(".git").exists() && head_of(&dir).as_deref() == Some(COMMIT);
            (dir, pinned)
        }
        None => (cloned(out), true),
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
    // binaryen's build puts its libraries in lib/, whatever makes them; a
    // generator with a directory for each configuration may add one.
    let lib = built.join("build").join("lib");
    match [lib.clone(), lib.join("Release")].into_iter().find(|dir| dir.join(name).is_file()) {
        Some(dir) => (dir, pinned),
        None => stop(&format!("binaryen's build left no {name} in {}", lib.display())),
    }
}

/// The tag's source, cloned once into the build's directory.
fn cloned(out: &Path) -> PathBuf {
    let dir = out.join(format!("binaryen-{TAG}"));
    if head_of(&dir).as_deref() != Some(COMMIT) {
        let _ = std::fs::remove_dir_all(&dir);
        let status = Command::new("git")
            // (the files as the tag has them, on every system, whatever the lengths of their paths)
            .args(["-c", "core.longpaths=true", "-c", "core.autocrlf=false", "-c", "advice.detachedHead=false"])
            .args(["clone", "--quiet", "--depth", "1", "--branch", TAG, REPOSITORY])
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

/// The source could not be had, or is not the version.
fn fail(why: &str) -> ! {
    eprintln!("encantis-binaryen: {why}");
    stop(&format!("set BINARYEN_SRC to a directory with binaryen {VERSION}'s source ({REPOSITORY}, tag {TAG})"));
}

fn stop(why: &str) -> ! {
    eprintln!("encantis-binaryen: {why}");
    std::process::exit(1);
}
