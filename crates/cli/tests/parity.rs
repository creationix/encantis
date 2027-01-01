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

/// What crosses to the host with a range or a brand, in each way. (The slices
/// are of bytes: of wider elements the released compiler checks more, #946.)
const TOLD: &str = r##"export memory
type Size = (w: u32#100, h: u32#100)
type RopeId = brand u32
type Small = brand u32#9
type Flag = brand bool
type Wrap = (id: RopeId)
type Node = (v: u8#4, next: ?*Node, prev: ?*Node)
enum Shape { Dot, Circle(r: u8#16), Box(s: Size) }
export "q\"x" func area(s: Size) -> u32 => s.w * s.h
export "é" func first(xs: []u8#6) -> u32 => xs[0] ?? 0
export func radius(s: Shape) -> u32 => if let Circle(r) = s { r } else { 0 }
export func clamp(i: u32) -> u32#6 => if i < 6 { i as u32#6 } else { 5 }
export func split(n: u32#36) -> (u32#6, u32#6) => ((n / 6) as u32#6, (n % 6) as u32#6)
export global level: u32#4 = 0
export global size: Size = (1, 2)
export func plain(i: u32) -> u32 => i
export "a-b" func f1(i: u32#3) -> u32 => i
export func rope(id: RopeId, s: Small, f: Flag) -> RopeId => id
export func wrap(w: Wrap) -> Wrap => w
export func named() -> (id: RopeId) => 3 as RopeId
export func ranged() -> (n: u32#6) => 3
export func sized() -> Size => (1, 2)
export func size_named() -> (s: Size) => (1, 2)
export func bare u32#9 -> u32 => 0
export func elems(k: [2]u8#3, p: [2]*u8#5) -> u32 => k[0] + p[1].*
export func many(p: [*]u8#3, q: *[!]u8, r: *[4]u32#6, n: *Node, m: *Node, o: ?[]u8#7) -> u32 => 0
export "a|b`c" func tick(x: u64#3) -> u32 => 1
export func opt(x: ?*Size) -> u32 => 1
"##;

/// The same of what the program takes of the host.
const TAKEN: &str = r##"type Size = (w: u32#100, h: u32#100)
type Id = brand u32#7
import "env" (
  "put" func put(i: u32#6, s: Size, p: *mut [4]u32#9) -> u32#3
  "a|b" func two(u32) -> (n: u8#5, id: Id)
  "one" func one() -> (n: u32#6)
  "limit" global limit: u32#8
  "size" global size: Size
  "none" func none(x: u32) -> u32
)
import "`m`" "é" func other(xs: []u8#6) -> (u32#6, bool)
memory 1
export func f(i: u32#4) -> u32 {
  let (n, _) = two(put(i, size, 16 as *mut [4]u32#9))
  return n + limit + one() + none(1) + other([1, 2]).0
}
"##;

/// Imports that nothing calls, which an optimized build leaves out.
const UNUSED: &str = r#"type Id = brand u32
import "env" (
  "log" func log(level: u32#4, at: Id)
  "now" func now(at: u32#9) -> u32
)
export func plain(a: u32) -> u32 => a
export func ranged(i: u32#7) -> u32 => i
export func branded(id: Id) -> u32 => id as u32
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
    (
        "brands.ents",
        "import \"./lib/ropes\" \"RopeId\" type Rope = brand u32\nimport \"./lib/cells\" (\"CellId\" \"RopeId\" type CellRope = brand u32)\n\
         export func keep(r: Rope, c: CellId, i: u32#6) -> Rope => r\nexport func cell(r: CellRope) -> CellRope => r\n",
    ),
    ("lib/ropes.ents", "export type RopeId = brand u32\n"),
    ("lib/cells.ents", "export type RopeId = brand u32\nexport type CellId = brand u32\n"),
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
    &["check", "a.ents", "--unchecked"],
    &["check", "word.ents", "--unchecked"],
    &["check", "./sub/../word.ents", "--unchecked"],
    &["check", "word.ents", "--unchecked", "--json"],
    &["check", "err.ents", "--unchecked"],
    &["wasm", "word.ents", "--unchecked"],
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
    &["lib", "told.ents", "--debug", "-o", "told"],
    &["lib", "told.ents", "--debug", "--check-host", "-o", "told-host"],
    &["lib", "taken.ents", "--debug", "-o", "taken"],
    &["lib", "taken.ents", "--debug", "--check-host", "-o", "taken-host"],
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
    &["lib", "several/brands.ents", "--debug", "-o", "several-brands"],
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
    &["lib", "unused.ents", "-o", "unused"],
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
    std::fs::write(dir.join("told.ents"), TOLD).unwrap();
    std::fs::write(dir.join("taken.ents"), TAKEN).unwrap();
    std::fs::write(dir.join("unused.ents"), UNUSED).unwrap();
    let word = "export memory\nexport func at(p: [*]u32, i: u32) -> u32 {\n  return p[i]\n}\nexport func cell(n: u32) -> *u8 => n as *u8\n";
    std::fs::write(dir.join("word.ents"), word).unwrap();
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

/// What a run of tests says with its results sorted, each with the lines
/// below it that say what failed.
fn in_any_order(said: String) -> String {
    let mut results: Vec<String> = Vec::new();
    for line in said.split_inclusive('\n') {
        match results.last_mut() {
            Some(result) if line.starts_with("     ") => result.push_str(line),
            _ => results.push(line.to_string()),
        }
    }
    results.sort();
    results.concat()
}

#[test]
fn the_released_command_and_this_one_answer_alike() {
    if std::env::var_os("ENTS_PARITY").is_none() {
        eprintln!("not run: set ENTS_PARITY where bun, the packages and wasm2c are installed");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    // (a folder of this run's own, which is there after it only where it fails)
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("parity-{}", std::process::id()));
    let (theirs, ours) = (tmp.join("released"), tmp.join("ents"));
    files(&theirs);
    files(&ours);
    let mut differ = Vec::new();
    // (a file is there for each line after the one that wrote it)
    let mut unlike = std::collections::HashSet::new();
    for line in LINES.iter().chain(OPTIMIZED) {
        let released = Command::new("bun")
            .arg(root.join("packages/cli/src/cli.ts"))
            .args(*line)
            .current_dir(&theirs)
            .output()
            .expect("bun runs the released command");
        let here = Command::new(env!("CARGO_BIN_EXE_ents")).args(*line).current_dir(&ours).output().unwrap();
        // (the released command runs the files of a directory in an order that
        // varies, #1002)
        let varies = line[0] == "test" && line.iter().any(|arg| theirs.join(arg).is_dir());
        let mut said = |what: &str, a: String, b: String| {
            let [a, b] = [a, b].map(|said| if varies { in_any_order(said) } else { said });
            if a != b {
                let shown = |said: &str| if said.is_empty() { "(nothing)".to_string() } else { said.to_string() };
                differ.push(format!("{line:?} {what}\n--- released\n{}\n--- ents\n{}", shown(&a), shown(&b)));
            }
        };
        // (which names the signal, where one ended the command)
        said("status", released.status.to_string(), here.status.to_string());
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
            if !same && unlike.insert(name.clone()) {
                differ.push(format!("{line:?} wrote another {name}"));
            }
        }
    }
    let lines = LINES.len() + OPTIMIZED.len();
    assert!(
        differ.is_empty(),
        "{} differences in {lines} command lines, whose files are in {}:\n{}",
        differ.len(),
        tmp.display(),
        differ.join("\n\n")
    );
    std::fs::remove_dir_all(&tmp).unwrap();
}
