//! `ents` beside the released command, on the same files: the same
//! standard output, the same standard error and the same status, and for
//! `lib` the same files with the same contents. What differs on purpose is
//! in docs/design/rust-compiler.md ("Commands") and is not run here, but
//! for the command's name and version, which are put in.
//!
//! It needs `bun`, the repository's packages installed and wabt's `wasm2c`,
//! so it runs only where `ENTS_PARITY` is set, as CI sets it.

use std::path::{Path, PathBuf};
use std::process::Command;

const AREA: &str = r#"export func add(a: i32, b: i32) -> i32 => a + b

export func fact(n: u32) -> u32 {
  let r: u32 = 1
  for i in n {
    r = r * (i + 1)
  }
  return r
}

func half(n: i32, d: i32) -> i32 => n / d

test "adds" {
  assert add(1, 2) == 3
}

test "group" {
  test "fact" {
    assert fact(5) == 120
  }
  test "wrong" {
    assert fact(3) == 7
  }
}

test "traps" {
  assert half(1, 0) == 0
}
"#;

/// What a test build checks and says the place of (reference 12.5), and an
/// export with something to check of what the host gives.
const TRUSTED: &str = r#"export func low(n: u8) -> u8 => n

global here: *mut [2]u8

func at(x: u32) -> *u8 => x as *u8

func small(x: u32) -> u32#4 => x as u32#4

test "not set" { assert here[0] == 0 }

test "null" { assert (at(0) as u32) == 0 }

test "out of range" {
  let n: u32 = small(9)
  assert n == 9
}
"#;

/// Two functions alike but for a number, which binaryen makes one of.
#[cfg(feature = "binaryen")]
const ALIKE: &str = r#"export memory 1

func mixed(p: *mut [64]u32, n: u32) {
  for i in 64 {
    let x = p[i]
    p[i] = (x ^ (x >> 13)) * 1540483477 + n / (x | 1)
    if x % 7 == 3 { p[i] += n * x }
    if x % 11 == 5 { p[i] ^= n + x }
  }
}
func blended(p: *mut [64]u32, n: u32) {
  for i in 64 {
    let x = p[i]
    p[i] = (x ^ (x >> 13)) * 1640531527 + n / (x | 1)
    if x % 7 == 3 { p[i] += n * x }
    if x % 11 == 5 { p[i] ^= n + x }
  }
}
export func first(a: u32, n: u32) {
  let p = a as *mut [64]u32
  mixed(p, n)
  mixed(p, n + 1)
  mixed(p, n + 2)
}
export func second(a: u32, n: u32) {
  let p = a as *mut [64]u32
  blended(p, n)
  blended(p, n + 1)
  blended(p, n + 3)
}
"#;

/// A program of several files (reference 7.1), under `several`: its entry,
/// and what is wrong with others there.
const SEVERAL: &[(&str, &str)] = &[
    (
        "main.ents",
        "import \"./lib/counter\" (\"bump\" \"count\" \"Step\")\nimport \"env\" (\"note\" func note(n: u32))\n\n\
         export func go(by: Step) -> u32 {\n  note(bump(by))\n  return count\n}\n\n\
         test \"counts\" {\n  assert bump(Step(by: 2)) == 2\n  assert count == 3\n}\n\n\
         test \"traps\" {\n  bump(Step(by: 0))\n}\n",
    ),
    (
        "lib/counter.ents",
        "import \"../lib/least\" (\"least\")\n\nexport global count: u32 = 0\nexport type Step = (by: u32)\n\n\
         export func bump(s: Step) -> u32 {\n  assert s.by >= least\n  count += s.by\n  return count\n}\n\n\
         test \"its own\" { assert bump(Step(1)) == 1 }\n",
    ),
    ("lib/least.ents", "export def least = 1\n"),
    ("wrong.ents", "import \"./lib/bad\" (\"f\")\n\nfunc g() -> bool => f()\n"),
    ("lib/bad.ents", "export func f() -> u32 => 1.5\n"),
    ("lost.ents", "import \"./lib/nowhere\" (\"f\")\n\nfunc g() -> bool => f()\n"),
    ("round.ents", "import \"./back\" (\"b\")\nexport def a = 1\n"),
    ("back.ents", "import \"./round\" (\"a\")\nexport def b = 2\n"),
    ("lib/many.ents", "func many(comptime T: type, x: T) -> T => [x; 40000][1]\nfunc twice(comptime T: type, x: T) -> T => many(x)\nexport func pair(p: (u32, u32)) -> u32 => twice(p).0\n"),
    ("asks.ents", "import \"./lib/many\" (\"pair\")\nfunc many(comptime T: type, x: T) -> T => [x; 30000][1]\nexport func go(p: (u32, u32)) -> u32 => pair(p) + many(p).1\n"),
];

/// The command lines both commands answer alike.
const LINES: &[&[&str]] = &[
    &["check"],
    &["nope"],
    &["check", "missing.ents"],
    &["check", "a.ents"],
    &["check", "a.ents", "--json"],
    &["check", "a.ents", "--frob"],
    &["check", "a.ents", "--chekcs"],
    &["check", "a.ents", "--size"],
    &["check", "err.ents"],
    &["check", "err.ents", "--json"],
    &["compile", "err.ents"],
    &["compile", "a.ents", "--only", "x"],
    &["wasm", "a.ents"],
    &["wasm", "a.ents", "-o"],
    &["wasm", "a.ents", "-o", "--size"],
    &["wasm", "a.ents", "--size"],
    &["wasm", "a.ents", "--size", "--json"],
    &["wasm", "a.ents", "--size", "--json", "-o", "b.wasm"],
    &["wasm", "none.ents", "-o", "sub/n.wasm"],
    &["wasm", "a.ents", "--debug"],
    &["wasm", "err.ents"],
    &["lib", "a.ents", "--debug", "-O"],
    &["lib", "a.ents", "--checks", "foo"],
    &["lib", "a.ents", "--checks"],
    &["lib", "a.ents", "--wasm2c", "/nope"],
    &["lib", "a.ents", "--debug"],
    &["lib", "a.ents", "--debug", "--checks", "guard", "-o", "guard"],
    &["lib", "a.ents", "--debug", "--checks", "bounds", "-o", "./bounds/"],
    &["lib", "a.ents", "--debug", "--checks", "none", "-o", "none"],
    &["lib", "none.ents", "--debug", "--name", "9x-y", "-o", "named"],
    &["lib", "err.ents", "--debug"],
    &["test", "a.ents"],
    &["test", "a.ents", "--only", "group"],
    &["test", "a.ents", "--only", "group > fact", "--only", "adds"],
    &["test", "a.ents", "--only", "grup"],
    &["test", "a.ents", "--only", "zzzzzz"],
    &["test", "a.ents", "--only", "grup", "--only", "adds"],
    &["test", "a.ents", "--only"],
    &["test", "missing.ents"],
    &["test", "err.ents", "a.ents"],
    &["test", "none.ents"],
    &["test", "none.ents", "--json"],
    &["test", "trusted.ents"],
    &["test", "trusted.ents", "--json"],
    &["test", "--check-host", "trusted.ents", "--only", "null"],
    &["wasm", "trusted.ents", "--check-host"],
    &["lib", "a.ents", "--debug", "--check-host", "-o", "host"],
    &["test", "sub"],
    &["test", "sub", "--only", "adds"],
    &["wasm", "a.ents", "-o", "new/a.wasm"],
    &["run", "a.ents"],
    &["run", "missing.ents"],
    &["run", "missing.wasm"],
    &["run", "b.wasm"],
    &["run", "--check-host", "b.wasm"],
    &["run", "--check-host", "a.ents"],
    &["fmt"],
    &["fmt", "missing.ents"],
    &["fmt", "a.ents", "--frob"],
    &["fmt", "a.ents"],
    &["fmt", "--check", "a.ents"],
    &["fmt", "--check", "loose.ents", "a.ents", "typed.ents"],
    &["fmt", "--check", "loose.ents", "missing.ents"],
    &["fmt", "loose.ents", "-o", "-"],
    &["fmt", "loose.ents", "-o", "tidy.ents"],
    &["fmt", "a.ents", "-o", "-"],
    &["fmt", "loose.ents", "-o", "new/deep/tidy.ents"],
    &["fmt", "loose.ents", "-o"],
    &["fmt", "loose.ents", "a.ents", "-o", "-"],
    &["fmt", "loose.ents", "-o", "-", "--check"],
    &["fmt", "typed.ents", "missing.ents", "loose.ents"],
    &["fmt", "loose.ents", "a.ents", "typed.ents"],
    &["fmt", "--check", "loose.ents", "typed.ents", "tidy.ents"],
    &["check", "several/main.ents"],
    &["check", "several/main.ents", "--json"],
    &["check", "several/wrong.ents"],
    &["check", "several/lost.ents"],
    &["check", "several/asks.ents"],
    &["check", "several/asks.ents", "--json"],
    &["check", "several/round.ents", "--json"],
    &["wasm", "several/main.ents", "-o", "several.wasm", "--size"],
    &["wasm", "several/wrong.ents"],
    &["wasm", "several/lost.ents"],
    &["lib", "several/main.ents", "--debug", "-o", "several-lib"],
    &["lib", "several/lost.ents", "--debug"],
    &["test", "several/main.ents"],
    &["test", "several/main.ents", "--only", "traps", "--json"],
    &["test", "several/main.ents", "--only", "counts"],
    &["test", "several/main.ents", "--only", "its own"],
    &["test", "several/lib/counter.ents"],
    &["test", "several/lost.ents", "several/wrong.ents"],
    &["run", "several/main.ents"],
    &["run", "several/lost.ents"],
    &["wasm", "a.ents", "--functions"],
    &["wasm", "a.ents", "--functions", "--json"],
    &["wasm", "a.ents", "--functions", "--size", "-o", "f.wasm"],
    &["wasm", "a.ents", "--functions", "--size", "--json"],
    &["wasm", "several/main.ents", "--functions"],
    &["wasm", "trusted.ents", "--check-host", "--functions"],
    &["wasm", "a.ents", "--compare", "f.wasm"],
    &["wasm", "a.ents", "--compare", "several.wasm"],
    &["wasm", "a.ents", "--compare", "several.wasm", "--json"],
    &["wasm", "several/main.ents", "--compare", "f.wasm", "--functions", "--size"],
    &["wasm", "several/main.ents", "--compare", "f.wasm", "--functions", "--size", "--json"],
    &["wasm", "a.ents", "--expect", "f.wasm"],
    &["wasm", "a.ents", "--expect", "f.wasm", "--json"],
    &["wasm", "a.ents", "--expect", "several.wasm"],
    &["wasm", "a.ents", "--expect", "several.wasm", "--json"],
    &["wasm", "a.ents", "--expect", "several.wasm", "-o", "expected.wasm"],
    &["wasm", "a.ents", "--expect", "missing.wasm"],
    &["wasm", "a.ents", "--compare", "a.ents"],
    &["wasm", "a.ents", "--compare"],
    &["wasm", "a.ents", "--compare", "f.wasm", "--expect", "f.wasm"],
    &["wasm", "a.ents", "--compare", "f.wasm", "--compare", "f.wasm"],
    &["wasm", "a.ents", "--function"],
    &["compile", "a.ents", "--functions"],
    &["check", "a.ents", "--compare", "f.wasm"],
    &["test", "a.ents", "--expect", "f.wasm"],
    &["wasm", "err.ents", "--expect", "f.wasm"],
    &["wasm", "a.ents", "--source-map"],
    &["wasm", "a.ents", "--source-map", "-o", "new/map %.wasm"],
    &["wasm", "several/main.ents", "--source-map", "-o", "maps/several.wasm"],
    &["wasm", "trusted.ents", "--source-map", "--check-host", "-o", "maps/host.wasm", "--size", "--json"],
    &["wasm", "a.ents", "--source-map", "-o", "maps/a.wasm", "--functions", "--size"],
    &["wasm", "a.ents", "--source-map", "-o", "maps/a.wasm", "--functions", "--compare", "f.wasm", "--json"],
    &["wasm", "several/main.ents", "--compare", "maps/a.wasm"],
    &["wasm", "several/main.ents", "--source-map", "-o", "maps/b.wasm", "--compare", "maps/a.wasm"],
    &["wasm", "a.ents", "--source-map", "-o", "-"],
    &["wasm", "a.ents", "--source-map", "--size"],
    &["wasm", "a.ents", "--source-map", "--functions"],
    &["wasm", "marked.ents", "--source-map", "-o", "maps/marked.wasm"],
    &["check", "marked-err.ents"],
    &["check", "marked-err.ents", "--json"],
    &["wasm", "a.ents", "--source-map", "--expect", "f.wasm"],
    &["compile", "a.ents", "--source-map"],
    &["lib", "a.ents", "--source-map"],
    &["wasm", "err.ents", "--source-map"],
];

/// With binaryen in this build: the optimized builds, and the library of
/// each.
#[cfg(feature = "binaryen")]
const OPTIMIZED: &[&[&str]] = &[
    &["wasm", "a.ents", "-O", "-o", "o.wasm"],
    &["wasm", "a.ents", "--release", "-o", "r.wasm", "--size"],
    &["wasm", "a.ents", "--strict-opt", "--size", "--json"],
    &["lib", "a.ents", "-o", "release"],
    &["lib", "a.ents", "-O", "--checks", "bounds", "-o", "oz"],
    &["wasm", "a.ents", "-O", "--functions", "--size"],
    &["wasm", "several/main.ents", "--release", "--functions", "--json", "-o", "f.wasm"],
    &["wasm", "a.ents", "--release", "--compare", "r.wasm"],
    &["wasm", "a.ents", "--release", "--expect", "r.wasm"],
    &["wasm", "a.ents", "--release", "--expect", "o.wasm"],
    &["wasm", "several/main.ents", "--release", "--compare", "r.wasm"],
    &["wasm", "several/main.ents", "--release", "--compare", "r.wasm", "--json"],
    &["wasm", "a.ents", "-O", "--source-map", "-o", "maps/o.wasm"],
    &["wasm", "a.ents", "--release", "--source-map", "-o", "maps/r.wasm", "--functions", "--size"],
    &["wasm", "several/main.ents", "-O", "--source-map", "-o", "maps/so.wasm"],
    &["wasm", "several/main.ents", "--release", "--source-map", "-o", "maps/sr.wasm", "--compare", "maps/r.wasm"],
    &["wasm", "alike.ents", "--release", "--functions"],
    &["wasm", "alike.ents", "-O", "--source-map", "-o", "maps/alike.wasm", "--functions", "--json"],
    &["wasm", "trusted.ents", "--strict-opt", "--source-map", "--check-host", "-o", "maps/host.wasm", "--functions", "--json"],
];
#[cfg(not(feature = "binaryen"))]
const OPTIMIZED: &[&[&str]] = &[];

fn files(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir.join("sub/deep")).unwrap();
    std::fs::create_dir_all(dir.join("several/lib")).unwrap();
    for (name, text) in SEVERAL {
        std::fs::write(dir.join("several").join(name), text).unwrap();
    }
    std::fs::write(dir.join("a.ents"), AREA).unwrap();
    std::fs::write(dir.join("trusted.ents"), TRUSTED).unwrap();
    // (with a byte order mark)
    std::fs::write(dir.join("marked.ents"), "\u{feff}export func f(a: u32, b: u32) -> u32 => a / b\n").unwrap();
    std::fs::write(dir.join("marked-err.ents"), "\u{feff}func f(a: u32) -> u32 => a / c\n").unwrap();
    #[cfg(feature = "binaryen")]
    std::fs::write(dir.join("alike.ents"), ALIKE).unwrap();
    std::fs::write(dir.join("err.ents"), "func f(a: i32) -> i64 => a + nope\n\nfunc g() -> i32 => 1.5\n").unwrap();
    std::fs::write(dir.join("none.ents"), "export func g(a: i32) -> i32 => a\n").unwrap();
    // Two to format, one that ends where it is being typed
    std::fs::write(dir.join("loose.ents"), "\n\nfunc f(a:i32)->i32{\nlet b=a *2   // twice\n\n\n\treturn b}").unwrap();
    std::fs::write(dir.join("typed.ents"), "func f(a:i32)->i32{\nlet b=\"one").unwrap();
    std::fs::write(dir.join("sub/one.ents"), AREA).unwrap();
    std::fs::write(dir.join("sub/deep/two.ents"), "export func g(a: i32) -> i32 => a\n").unwrap();
    std::fs::write(dir.join("sub/deep/three.ents"), AREA).unwrap();
}

/// Every file under a directory, by its path from there, with its bytes.
fn tree(dir: &Path, from: &Path, out: &mut Vec<(String, Vec<u8>)>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            tree(&path, from, out);
        } else {
            out.push((path.strip_prefix(from).unwrap().display().to_string(), std::fs::read(&path).unwrap()));
        }
    }
}

/// What the released command says with its own name and version, in this
/// command's.
fn named(text: &[u8], dir: &Path) -> String {
    String::from_utf8_lossy(text)
        .replace(&dir.canonicalize().unwrap().display().to_string(), "<dir>")
        .replace("encantis dev", &format!("encantis {}", env!("CARGO_PKG_VERSION")))
        .replace("encantis lib", "ents lib")
        .replace("encantis wasm", "ents wasm")
        .replace("encantis --help", "ents --help")
}

/// How many bytes the compressed size of one of these small modules may
/// differ by: the two commands have other encoders, and the released one's
/// are bun's, which change with its version (crates/cli/src/sizes.rs).
const ENCODERS: u32 = 12;

/// What a command says, with the sizes after `gzip` and `brotli` taken out.
fn without_compressed(text: &str) -> (String, Vec<u32>) {
    let (mut left, mut sizes, mut rest) = (String::new(), Vec::new(), text);
    while let Some(at) = ["gzip", "brotli"].iter().filter_map(|name| Some(rest.find(name)? + name.len())).min() {
        let from = at + rest[at..].find(|c: char| !matches!(c, ' ' | '"' | ':')).unwrap_or(rest.len() - at);
        let to = from + rest[from..].find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len() - from);
        sizes.extend(rest[from..to].parse::<u32>());
        left.push_str(&rest[..from]);
        rest = &rest[to..];
    }
    (left + rest, sizes)
}

fn said_alike(a: &str, b: &str) -> bool {
    let ((a, sizes), (b, others)) = (without_compressed(a), without_compressed(b));
    a == b && sizes.len() == others.len() && sizes.iter().zip(&others).all(|(a, b)| a.abs_diff(*b) <= ENCODERS)
}

#[test]
fn a_compressed_size_may_be_another_encoders() {
    let said = |gzip: u32, rest: &str| format!("gzip         {gzip}\nbrotli       89\n{rest}{{\"gzip\":{gzip},\"brotli\":89}}");
    assert!(said_alike(&said(111, "a 1"), &said(113, "a 1")));
    assert!(!said_alike(&said(111, "a 1"), &said(111 + ENCODERS + 1, "a 1")));
    assert!(!said_alike(&said(111, "a 1"), &said(111, "a 2")));
    assert!(!said_alike("gzip 1", "gzip"));
}

#[test]
fn the_released_command_and_this_one_answer_alike() {
    if std::env::var_os("ENTS_PARITY").is_none() {
        eprintln!("not run: set ENTS_PARITY where bun, the packages and wasm2c are installed");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let (theirs, ours) = (tmp.join("parity-released"), tmp.join("parity-ents"));
    files(&theirs);
    files(&ours);
    let mut differ = Vec::new();
    for line in LINES.iter().chain(OPTIMIZED) {
        let released = Command::new("bun")
            .arg(root.join("packages/cli/src/cli.ts"))
            .args(*line)
            .current_dir(&theirs)
            .output()
            .expect("bun runs the released command");
        let here = Command::new(env!("CARGO_BIN_EXE_ents")).args(*line).current_dir(&ours).output().unwrap();
        let mut said = |what: &str, a: String, b: String| {
            if !said_alike(&a, &b) {
                differ.push(format!("{line:?} {what}\n--- released\n{a}\n--- ents\n{b}"));
            }
        };
        said("status", format!("{:?}", released.status.code()), format!("{:?}", here.status.code()));
        // (the usage lists what each command has)
        if !matches!(line, [_]) {
            said("standard output", named(&released.stdout, &theirs), named(&here.stdout, &ours));
        }
        said("standard error", named(&released.stderr, &theirs), named(&here.stderr, &ours));
        // What each wrote: the same files, with the same contents
        let (mut a, mut b) = (Vec::new(), Vec::new());
        tree(&theirs, &theirs, &mut a);
        tree(&ours, &ours, &mut b);
        said(
            "files",
            format!("{:?}", a.iter().map(|(name, _)| name).collect::<Vec<_>>()),
            format!("{:?}", b.iter().map(|(name, _)| name).collect::<Vec<_>>()),
        );
        for ((name, a), (_, b)) in a.iter().zip(&b) {
            let text = name.ends_with(".c") || name.ends_with(".h") || name.ends_with(".md") || name.ends_with(".inc");
            let same = if text { named(a, &theirs) == named(b, &ours) } else { a == b };
            if !same {
                differ.push(format!("{line:?} wrote another {name}"));
            }
        }
    }
    assert!(differ.is_empty(), "{} of {} command lines differ:\n{}", differ.len(), LINES.len() + OPTIMIZED.len(), differ.join("\n\n"));
}
