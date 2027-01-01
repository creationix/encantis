//! The command, run as a person runs it: what it prints, where, and how it
//! ends. The texts are the released command's, which `parity.rs` holds
//! them to where that command is at hand.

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

struct Ran {
    code: i32,
    out: String,
    err: String,
}

/// A directory of this test's own, empty.
fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("commands-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ents_in(dir: &Path, args: &[&str], input: &[u8]) -> Ran {
    use std::io::Write;
    let mut child = Command::new(env!("CARGO_BIN_EXE_ents"))
        .args(args)
        .current_dir(dir)
        .env_remove("WASM2C")
        .env_remove("WASM2C_RUNTIME")
        .env("ENTS_TEST_VAR", "here")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let done = child.wait_with_output().unwrap();
    Ran { code: done.status.code().unwrap(), out: String::from_utf8(done.stdout).unwrap(), err: String::from_utf8(done.stderr).unwrap() }
}

fn ents(dir: &Path, args: &[&str]) -> Ran {
    ents_in(dir, args, b"")
}

/// A file of a directory by its whole path, as the command names it.
fn whole(dir: &Path, file: &[&str]) -> String {
    // (the directory a process is in is the one it was started in, links followed where the system follows them)
    let mut path = if cfg!(windows) { dir.to_path_buf() } else { dir.canonicalize().unwrap() };
    path.extend(file);
    path.display().to_string()
}

/// What a command ended with and what it said on standard error, where it
/// said nothing on standard output.
fn failed(dir: &Path, args: &[&str]) -> (i32, String) {
    let ran = ents(dir, args);
    assert_eq!(ran.out, "", "{args:?}");
    (ran.code, ran.err)
}

#[test]
fn help_and_the_version() {
    let dir = dir("help");
    let help = ents(&dir, &["--help"]);
    assert_eq!((help.code, help.err.as_str()), (0, ""));
    assert!(help.out.starts_with("Encantis Compiler\n\nUsage: ents <command> [options]\n\nCommands:\n  check <file> "));
    assert!(help.out.ends_with("--unchecked, -s\n\n"));
    for args in [&[][..], &["wasm", "a.ents", "--help"], &["--help", "--json"]] {
        let ran = ents(&dir, args);
        assert_eq!((ran.code, ran.out.as_str(), ran.err.as_str()), (0, help.out.as_str(), ""), "{args:?}");
    }
    let binaryen = if cfg!(feature = "binaryen") { "binaryen 129" } else { "built without binaryen" };
    for args in [["--version"], ["version"]] {
        let ran = ents(&dir, &args);
        assert_eq!((ran.code, ran.out, ran.err.as_str()), (0, format!("ents {} ({binaryen})\n", env!("CARGO_PKG_VERSION")), ""));
    }
}

#[test]
fn what_is_wrong_with_the_arguments() {
    let dir = dir("arguments");
    std::fs::write(dir.join("a.ents"), AREA).unwrap();
    let said = |args: &[&str]| failed(&dir, args);
    assert_eq!(said(&["check", "a.ents", "--frob"]), (1, "Error: there is no flag --frob: ents --help lists them\n".to_string()));
    assert_eq!(said(&["check", "a.ents", "--chekcs"]), (1, "Error: there is no flag --chekcs: did you mean --checks?\n".to_string()));
    assert_eq!(said(&["wasm", "a.ents", "-o"]), (1, "Error: -o requires an output file\n".to_string()));
    assert_eq!(
        said(&["lib", "a.ents", "--checks", "foo"]),
        (1, "Error: --checks is one of auto, guard, bounds, none, not foo\n".to_string())
    );
    assert_eq!(said(&["compile", "a.ents", "--only", "x"]), (1, "Error: --only is for test\n".to_string()));
    assert_eq!(
        said(&["wasm", "a.ents", "--debug"]),
        (1, "Error: --debug is for lib (the other commands do not optimize unless asked)\n".to_string())
    );
    assert_eq!(
        said(&["lib", "a.ents", "--debug", "-O"]),
        (1, "Error: --debug translates the unoptimized module: it does not go with -O, --release or --strict-opt\n".to_string())
    );
    assert_eq!(said(&["check", "missing.ents"]), (1, "Error: File not found: missing.ents\n".to_string()));
    assert_eq!(said(&["run", "missing.wasm"]), (1, "Error: File not found: missing.wasm\n".to_string()));
    // What the released command has and this one waits for is said so
    assert_eq!(said(&["ast", "a.ents"]), (1, "Error: ast is not supported by the new compiler yet\n".to_string()));
    assert_eq!(said(&["check", "a.ents", "--unchecked"]), (1, "Error: --unchecked is not supported by the new compiler yet\n".to_string()));
    // The usage goes to standard output, the error to standard error
    let help = ents(&dir, &["--help"]).out;
    let none = ents(&dir, &["check"]);
    assert_eq!((none.code, none.out.as_str(), none.err.as_str()), (1, help.as_str(), "Error: Missing file argument\n"));
    let unknown = ents(&dir, &["nope", "a.ents"]);
    assert_eq!((unknown.code, unknown.out.as_str(), unknown.err.as_str()), (1, help.as_str(), "Error: Unknown command: nope\n"));
}

#[test]
fn fmt_formats_files_in_place_or_says_which_need_it() {
    let dir = dir("fmt");
    const TIDY: &str = "func f(a: i32) -> i32 {\n  return a * 2\n}\n";
    std::fs::write(dir.join("a.ents"), AREA).unwrap();
    std::fs::write(dir.join("loose.ents"), "func f(a:i32)->i32{\nreturn a*2\n}").unwrap();
    std::fs::write(dir.join("marked.ents"), format!("\u{feff}{TIDY}")).unwrap();
    let read = |file: &str| std::fs::read(dir.join(file)).unwrap();
    let answer = |args: &[&str]| {
        let ran = ents(&dir, args);
        (ran.code, ran.out, ran.err)
    };
    let said = |code: i32, out: &str, err: &str| (code, out.to_string(), err.to_string());
    assert_eq!(answer(&["fmt", "--check", "a.ents", "loose.ents"]), said(1, "needs formatting: loose.ents\n", ""));
    assert_eq!(answer(&["fmt", "loose.ents", "-o", "-"]), said(0, TIDY, ""));
    assert_eq!(answer(&["fmt", "loose.ents", "-o", "tidy.ents"]), said(0, "", ""));
    assert_eq!(read("tidy.ents"), TIDY.as_bytes());
    assert_eq!(read("loose.ents"), b"func f(a:i32)->i32{\nreturn a*2\n}");
    assert_eq!(answer(&["fmt", "a.ents", "loose.ents"]), said(0, "formatted: loose.ents\n", ""));
    assert_eq!(read("loose.ents"), TIDY.as_bytes());
    assert_eq!(read("a.ents"), AREA.as_bytes());
    assert_eq!(answer(&["fmt", "--check", "a.ents", "loose.ents"]), said(0, "", ""));
    // A byte order mark is no reason to write a file
    assert_eq!(answer(&["fmt", "marked.ents"]), said(0, "", ""));
    assert_eq!(read("marked.ents")[..3], [0xef, 0xbb, 0xbf]);
    // What cannot be asked, or read, ends with nothing written
    assert_eq!(answer(&["fmt", "a.ents", "loose.ents", "-o", "-"]), said(2, "", "Error: fmt -o formats one file\n"));
    assert_eq!(answer(&["fmt", "missing.ents"]), said(2, "", "Error: File not found: missing.ents\n"));
    std::fs::write(dir.join("latin.ents"), b"// caf\xe9\ndef a=1").unwrap();
    assert_eq!(answer(&["fmt", "latin.ents"]), said(1, "", "Error: latin.ents is not UTF-8 text\n"));
    assert_eq!(read("latin.ents"), b"// caf\xe9\ndef a=1");
}

#[test]
fn check_says_what_is_wrong_at_its_place() {
    let dir = dir("check");
    let path = |file: &str| whole(&dir, &[file]);
    std::fs::write(dir.join("a.ents"), AREA).unwrap();
    std::fs::write(dir.join("err.ents"), "func f(a: i32) -> i64 => a + nope\n\nfunc g() -> i32 => 1.5\n").unwrap();
    std::fs::write(dir.join("bad.ents"), "export func f(a: i32) -> i32 {\n  return a +\n}\n").unwrap();
    let ok = ents(&dir, &["check", "a.ents"]);
    assert_eq!((ok.code, ok.out.as_str(), ok.err.as_str()), (0, "OK: 6 declarations across 1 module\n", ""));
    let ok = ents(&dir, &["check", "a.ents", "--json"]);
    assert_eq!((ok.code, ok.out.as_str(), ok.err.as_str()), (0, "{\"ok\":true,\"modules\":1,\"declarations\":6,\"warnings\":[]}\n", ""));
    let (code, err) = failed(&dir, &["check", "err.ents"]);
    let file = path("err.ents");
    assert_eq!(code, 1);
    assert!(err.starts_with(&format!("{file}:1:30: ")), "{err}");
    assert_eq!(err.lines().count(), 2);
    let json = ents(&dir, &["check", "err.ents", "--json"]);
    assert_eq!((json.code, json.err.as_str()), (1, ""));
    let said: serde_json::Value = serde_json::from_str(&json.out).unwrap();
    assert_eq!(said[0]["file"], file.as_str());
    assert_eq!((said[0]["line"].as_u64(), said[0]["col"].as_u64(), said[1]["line"].as_u64()), (Some(1), Some(30), Some(3)));
    // A syntax error is the first one only, with its place and its line
    let (code, err) = failed(&dir, &["check", "bad.ents"]);
    assert_eq!(code, 1);
    assert!(err.starts_with(&format!("{}: Line 3, col 1:\n  2 |   return a +\n> 3 | }}\n      ^\n", path("bad.ents"))), "{err}");
    // Every command that builds says the same errors, and writes nothing
    for command in ["compile", "wasm", "run"] {
        assert_eq!(failed(&dir, &[command, "err.ents"]), failed(&dir, &["check", "err.ents"]));
    }
    assert!(!dir.join("err.wasm").exists());
}

/// The names in the text of a module, which its bytes do not have: a name of
/// another file has that file before it, also one of the host, and the
/// second file of one name has a number.
#[test]
fn compile_names_what_is_of_another_file_by_its_file() {
    let dir = dir("names");
    for folder in ["left", "right"] {
        std::fs::create_dir(dir.join(folder)).unwrap();
        let text = "import \"other\" (\"f\" func f(x: u32) -> u32  \"g\" global g: u32)\n\
                    global n: u32 = 1\n\
                    export func next(x: u32) -> u32 => f(x) + g + n\n";
        std::fs::write(dir.join(folder).join("side.ents"), text).unwrap();
    }
    let main = "import \"env\" (\"f\" func f(x: u32) -> u32  \"g\" global g: u32)\n\
                import \"./left/side\" (\"next\")\n\
                import \"./right/side\" (\"next\" func other(x: u32) -> u32)\n\
                func twice(comptime T: type, comptime h: (T) -> T, x: T) -> T => h(h(x))\n\
                export func e(x: u32) -> u32 => twice(u32, other, x) + twice(u32, next, x) + f(x) + g\n";
    std::fs::write(dir.join("main.ents"), main).unwrap();
    let text = ents(&dir, &["compile", "main.ents"]).out;
    let named = |line: &str| {
        let from = line.find("(func $").or_else(|| line.find("(global $"))?;
        let name = &line[line[from..].find('$')? + from..];
        Some(name[..name.find([' ', ')'])?].to_string())
    };
    let names: Vec<String> = text.lines().filter(|line| !line.contains("(export")).filter_map(named).collect();
    assert_eq!(
        names.join(" "),
        "$f $g $side$f $side$g $side~2$f $side~2$g $twice<u32|next@side> $twice<u32|next@side~2> $e $side$next $side~2$next $side$n $side~2$n"
    );
}

/// The entry is the file that the system finds by its path: a `..` after a
/// link is above what the link leads to.
#[cfg(unix)]
#[test]
fn a_path_through_a_link_is_the_systems() {
    let dir = dir("links");
    std::fs::create_dir_all(dir.join("a/b")).unwrap();
    std::os::unix::fs::symlink("a/b", dir.join("link")).unwrap();
    std::fs::write(dir.join("a/lib.ents"), "export def n = 7\n").unwrap();
    let main = "import \"./lib\" (\"n\")\nexport func f() -> u32 => n\n";
    std::fs::write(dir.join("a/main.ents"), main).unwrap();
    let inner = ents(&dir, &["compile", "link/../main.ents"]);
    assert!(inner.out.contains("(i32.const 7)"), "{}{}", inner.out, inner.err);
    // (also where the text of the path names a file)
    std::fs::write(dir.join("main.ents"), "export func f() -> u32 => no\n").unwrap();
    assert_eq!(ents(&dir, &["compile", "link/../main.ents"]).out, inner.out);
    std::fs::write(dir.join("a/main.ents"), "export func f() -> u32 => wrong\n").unwrap();
    let said = |file: &[&str]| format!("{}:1:27: unknown identifier 'wrong'\n", whole(&dir, file));
    assert_eq!(failed(&dir, &["check", "link/../main.ents"]), (1, said(&["a", "main.ents"])));
    // (and a path with no link before a `..` is named as it is written)
    std::fs::write(dir.join("a/b/main.ents"), "export func f() -> u32 => wrong\n").unwrap();
    assert_eq!(failed(&dir, &["check", "a/../link/main.ents"]), (1, said(&["link", "main.ents"])));
}

#[test]
fn wasm_writes_the_module_beside_the_source_and_measures_it() {
    let dir = dir("wasm");
    std::fs::write(dir.join("a.ents"), AREA).unwrap();
    std::fs::write(dir.join("plain"), AREA).unwrap();
    assert_eq!(failed(&dir, &["wasm", "a.ents"]), (0, "Wrote 111 bytes to a.wasm\n".to_string()));
    let module = std::fs::read(dir.join("a.wasm")).unwrap();
    assert_eq!((module.len(), &module[..4]), (111, &b"\0asm"[..]));
    // (a file is no directory)
    let unwritten = failed(&dir, &["wasm", "a.ents", "-o", "plain/b.wasm"]);
    assert!(unwritten.0 == 1 && unwritten.1.starts_with("Error: couldn't write plain/b.wasm: "), "{}", unwritten.1);
    assert_eq!(failed(&dir, &["wasm", "a.ents", "-o", "new/deep/b.wasm"]), (0, "Wrote 111 bytes to new/deep/b.wasm\n".to_string()));
    assert_eq!(std::fs::read(dir.join("new/deep/b.wasm")).unwrap(), module);
    assert_eq!(failed(&dir, &["wasm", "-o", "b.wasm", "a.ents"]), (0, "Wrote 111 bytes to b.wasm\n".to_string()));
    assert_eq!(std::fs::read(dir.join("b.wasm")).unwrap(), module);
    // (a source of another name is never what is written)
    assert_eq!(failed(&dir, &["wasm", "plain"]), (0, "Wrote 111 bytes to plain.wasm\n".to_string()));
    assert_eq!(std::fs::read_to_string(dir.join("plain")).unwrap(), AREA);
    // --size without -o only measures
    std::fs::remove_file(dir.join("a.wasm")).unwrap();
    let size = ents(&dir, &["wasm", "a.ents", "--size"]);
    assert_eq!((size.code, size.out.as_str(), size.err.as_str()), (0, "unoptimized  111\ngzip         111\nbrotli       89\n", ""));
    assert!(!dir.join("a.wasm").exists());
    let size = ents(&dir, &["wasm", "a.ents", "--size", "--json", "-o", "c.wasm"]);
    assert_eq!(
        (size.code, size.out.as_str(), size.err.as_str()),
        (0, "{\"file\":\"c.wasm\",\"unoptimized\":111,\"optimized\":null,\"gzip\":111,\"brotli\":89}\n", "Wrote 111 bytes to c.wasm\n")
    );
    let text = ents(&dir, &["compile", "a.ents"]);
    assert!(
        text.out.starts_with("(module\n  (func $add (param $a i32) (param $b i32) (result i32)\n") && text.out.ends_with(")\n\n"),
        "{}",
        text.out
    );
    assert_eq!(failed(&dir, &["compile", "a.ents", "-o", "a.wat"]), (0, String::new()));
    assert_eq!(format!("{}\n", std::fs::read_to_string(dir.join("a.wat")).unwrap()), text.out);
}

#[cfg(not(feature = "binaryen"))]
#[test]
fn without_binaryen_an_optimized_build_says_so() {
    let dir = dir("unoptimized");
    std::fs::write(dir.join("a.ents"), AREA).unwrap();
    let why = "this ents was built without binaryen, which optimizes: build it with --features binaryen";
    // -O falls back to the module as it is, and says so
    assert_eq!(
        failed(&dir, &["wasm", "a.ents", "-O"]),
        (0, format!("Warning: {why}; writing the unoptimized module (--strict-opt makes this an error)\nWrote 111 bytes to a.wasm\n"))
    );
    let size = ents(&dir, &["wasm", "a.ents", "-O", "--size"]);
    assert!(size.err.starts_with(&format!("Warning: {why}; measuring the unoptimized module")), "{}", size.err);
    assert!(size.out.starts_with("unoptimized  111\ngzip "), "{}", size.out);
    // --release and --strict-opt do not
    std::fs::remove_file(dir.join("a.wasm")).unwrap();
    assert_eq!(
        failed(&dir, &["wasm", "a.ents", "--release"]),
        (1, format!("Error: {why}\nNothing written: --release does not fall back to the unoptimized module\n"))
    );
    assert_eq!(
        failed(&dir, &["wasm", "a.ents", "--strict-opt"]),
        (1, format!("Error: {why}\nNothing written: --strict-opt does not fall back to the unoptimized module\n"))
    );
    assert!(!dir.join("a.wasm").exists());
}

#[cfg(feature = "binaryen")]
#[test]
fn an_optimized_build_is_binaryens() {
    let dir = dir("optimized");
    std::fs::write(dir.join("a.ents"), AREA).unwrap();
    assert_eq!(failed(&dir, &["wasm", "a.ents", "-O"]), (0, "Optimized: 111 → 92 bytes (-17.1%)\nWrote 92 bytes to a.wasm\n".to_string()));
    assert_eq!(
        failed(&dir, &["wasm", "a.ents", "--release", "-o", "r.wasm"]),
        (0, "Optimized for release: 111 → 92 bytes (-17.1%)\nWrote 92 bytes to r.wasm\n".to_string())
    );
    assert_eq!(
        failed(&dir, &["wasm", "a.ents", "--strict-opt", "-o", "s.wasm"]).1,
        "Optimized: 111 → 92 bytes (-17.1%)\nWrote 92 bytes to s.wasm\n"
    );
    let size = ents(&dir, &["wasm", "a.ents", "--release", "--size", "--json"]);
    assert!(size.out.starts_with("{\"unoptimized\":111,\"optimized\":92,\"gzip\":"), "{}", size.out);
    let size = ents(&dir, &["wasm", "a.ents", "-O", "--size"]);
    assert!(size.out.starts_with("unoptimized  111\noptimized    92  -17.1%\ngzip "), "{}", size.out);
    encantis_cli::validate(&std::fs::read(dir.join("r.wasm")).unwrap()).unwrap();
}

#[test]
fn test_reports_each_test_and_how_many_passed() {
    let dir = dir("test");
    std::fs::write(dir.join("a.ents"), AREA).unwrap();
    std::fs::write(dir.join("none.ents"), "export func g(a: i32) -> i32 => a\n").unwrap();
    std::fs::write(dir.join("err.ents"), "func g() -> i32 => 1.5\n").unwrap();
    std::fs::create_dir_all(dir.join("sub/deep")).unwrap();
    std::fs::write(dir.join("sub/one.ents"), "test \"one\" { assert true }\n").unwrap();
    std::fs::write(dir.join("sub/deep/two.ents"), "test \"two\" { assert 1 == 2 }\n").unwrap();
    let report = "  pass: adds\n  pass: group > fact\n  FAIL: group > wrong\n         a.ents:22: assert fact(3) == 7\n  FAIL: traps\n         RuntimeError: Division by zero\n\n2 passed, 2 failed\n";
    let all = ents(&dir, &["test", "a.ents"]);
    assert_eq!((all.code, all.out.as_str(), all.err.as_str()), (1, report, ""));
    let json = ents(&dir, &["test", "a.ents", "--json"]);
    let results = "{\"passed\":2,\"failed\":2,\"results\":[{\"file\":\"a.ents\",\"name\":\"adds\",\"pass\":true},{\"file\":\"a.ents\",\"name\":\"group > fact\",\"pass\":true},{\"file\":\"a.ents\",\"name\":\"group > wrong\",\"pass\":false,\"error\":\"Unreachable code should not be executed\"},{\"file\":\"a.ents\",\"name\":\"traps\",\"pass\":false,\"error\":\"RuntimeError: Division by zero\"}]}\n";
    assert_eq!((json.code, json.out, json.err.as_str()), (1, format!("{report}{results}"), ""));
    // One test alone, or a group's
    let group = ents(&dir, &["test", "a.ents", "--only", "group"]);
    assert_eq!(
        (group.code, group.out.as_str()),
        (1, "  pass: group > fact\n  FAIL: group > wrong\n         a.ents:22: assert fact(3) == 7\n\n1 passed, 1 failed\n")
    );
    let two = ents(&dir, &["test", "a.ents", "--only", "group > fact", "--only", "adds"]);
    assert_eq!((two.code, two.out.as_str(), two.err.as_str()), (0, "  pass: adds\n  pass: group > fact\n\n2 passed, 0 failed\n", ""));
    assert_eq!(failed(&dir, &["test", "a.ents", "--only", "grup"]), (1, "Error: no test is named 'grup'. Near it:\n  group\n".to_string()));
    assert_eq!(
        failed(&dir, &["test", "a.ents", "--only", "zzzzzz"]),
        (1, "Error: no test is named 'zzzzzz': without --only, every test is run and listed\n".to_string())
    );
    let some = ents(&dir, &["test", "a.ents", "--only", "grup", "--only", "adds"]);
    assert_eq!((some.code, some.out.as_str()), (1, "  pass: adds\n\n1 passed, 0 failed\n"));
    // A file with no tests is skipped, one that does not check is one failure
    let none = ents(&dir, &["test", "none.ents"]);
    assert_eq!((none.code, none.out.as_str(), none.err.as_str()), (0, "No tests found\n", ""));
    let err = ents(&dir, &["test", "err.ents", "missing.ents"]);
    assert_eq!((err.code, err.out.as_str()), (1, "\n0 passed, 2 failed\n"));
    assert!(err.err.starts_with(&format!("{}:1:20: ", whole(&dir, &["err.ents"]))), "{}", err.err);
    assert!(err.err.ends_with(&format!("{0}: Module not found: {0}\n", whole(&dir, &["missing.ents"]))), "{}", err.err);
    // A directory is every .ents file under it, each by its whole path
    let under = ents(&dir, &["test", "sub"]);
    let two = whole(&dir, &["sub", "deep", "two.ents"]);
    assert_eq!(
        (under.code, under.out),
        (1, format!("  pass: one\n  FAIL: two\n         {two}:1: test \"two\" {{ assert 1 == 2 }}\n\n1 passed, 1 failed\n"))
    );
}

/// A program for a WASI host, as text.
fn wasi_program(body: &str) -> Vec<u8> {
    let text = format!(
        r#"(module
  (import "wasi_snapshot_preview1" "fd_write" (func $fd_write (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_read" (func $fd_read (param i32 i32 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "args_sizes_get" (func $args_sizes_get (param i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "args_get" (func $args_get (param i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "environ_sizes_get" (func $environ_sizes_get (param i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "path_open" (func $path_open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "proc_exit" (func $proc_exit (param i32)))
  (memory (export "memory") 1)
  (data (i32.const 8) "hello\n")
  ;; Writes the bytes at an address to a stream
  (func $write (param $fd i32) (param $at i32) (param $len i32)
    (i32.store (i32.const 0) (local.get $at))
    (i32.store (i32.const 4) (local.get $len))
    (drop (call $fd_write (local.get $fd) (i32.const 0) (i32.const 1) (i32.const 100))))
  (func (export "_start") {body})
)"#
    );
    wat::parse_str(text).unwrap()
}

#[test]
fn run_gives_a_program_wasi() {
    let dir = dir("run");
    std::fs::write(dir.join("a.ents"), AREA).unwrap();
    // Standard output and error, and the status of proc_exit
    std::fs::write(
        dir.join("hello.wasm"),
        wasi_program("(call $write (i32.const 1) (i32.const 8) (i32.const 6)) (call $write (i32.const 2) (i32.const 8) (i32.const 3)) (call $proc_exit (i32.const 7))"),
    )
    .unwrap();
    let hello = ents(&dir, &["run", "hello.wasm"]);
    assert_eq!((hello.code, hello.out.as_str(), hello.err.as_str()), (7, "hello\n", "hel"));
    // Its arguments are its name and what follows it, each ended by a 0
    std::fs::write(
        dir.join("args.wasm"),
        wasi_program(
            "(drop (call $args_sizes_get (i32.const 200) (i32.const 204))) (drop (call $args_get (i32.const 300) (i32.const 400)))
             (call $write (i32.const 1) (i32.const 400) (i32.load (i32.const 204)))
             (if (i32.ne (i32.load (i32.const 200)) (i32.const 4)) (then (unreachable)))
             (if (i32.ne (i32.load (i32.const 304)) (i32.const 410)) (then (unreachable)))",
        ),
    )
    .unwrap();
    let args = ents(&dir, &["run", "args.wasm", "--help", "-o", "x y"]);
    assert_eq!((args.code, args.out.as_str(), args.err.as_str()), (0, "args.wasm\0--help\0-o\0x y\0", ""));
    // Standard input, to its end; the environment; and no file
    std::fs::write(
        dir.join("cat.wasm"),
        wasi_program(
            "(local $n i32)
             (drop (call $environ_sizes_get (i32.const 200) (i32.const 204)))
             (if (i32.eqz (i32.load (i32.const 200))) (then (unreachable)))
             (if (i32.ne (call $path_open (i32.const 3) (i32.const 0) (i32.const 8) (i32.const 1) (i32.const 0) (i64.const 0) (i64.const 0) (i32.const 0) (i32.const 200)) (i32.const 52)) (then (unreachable)))
             (if (i32.ne (call $fd_read (i32.const 5) (i32.const 0) (i32.const 1) (i32.const 100)) (i32.const 8)) (then (unreachable)))
             (loop $more
               (i32.store (i32.const 0) (i32.const 1000)) (i32.store (i32.const 4) (i32.const 4))
               (drop (call $fd_read (i32.const 0) (i32.const 0) (i32.const 1) (i32.const 100)))
               (local.set $n (i32.load (i32.const 100)))
               (call $write (i32.const 1) (i32.const 1000) (local.get $n))
               (br_if $more (local.get $n)))",
        ),
    )
    .unwrap();
    let cat = ents_in(&dir, &["run", "cat.wasm"], b"one two\nthree\n");
    assert_eq!((cat.code, cat.out.as_str(), cat.err.as_str()), (0, "one two\nthree\n", ""));
    // What stops a program before it starts, and a trap
    std::fs::write(dir.join("trap.wasm"), wasi_program("(drop (i32.div_u (i32.const 1) (i32.load (i32.const 2000))))")).unwrap();
    assert_eq!(failed(&dir, &["run", "trap.wasm"]), (1, "Error: trap.wasm trapped: RuntimeError: Division by zero\n".to_string()));
    assert_eq!(
        failed(&dir, &["run", "a.ents"]),
        (1, "Error: a.ents exports no _start function to run: write export \"_start\" func main()\n".to_string())
    );
    std::fs::write(dir.join("nomem.wasm"), wat::parse_str("(module (func (export \"_start\")))").unwrap()).unwrap();
    assert_eq!(
        failed(&dir, &["run", "nomem.wasm"]),
        (1, "Error: nomem.wasm does not export its memory as \"memory\", which WASI reads: write export memory\n".to_string())
    );
    let other = "(module (import \"env\" \"f\" (func)) (memory (export \"memory\") 1) (func (export \"_start\")))";
    std::fs::write(dir.join("other.wasm"), wat::parse_str(other).unwrap()).unwrap();
    assert_eq!(
        failed(&dir, &["run", "other.wasm"]),
        (1, "Error: other.wasm did not start: env.f is no function of WASI, and run gives a module no other import\n".to_string())
    );
}

#[test]
fn the_tests_host_stands_in_for_the_programs() {
    // WASI writes where a test writes, an import of another module fails
    // the test that calls it, and an imported global is 0
    let module = r#"(module
      (import "wasi_snapshot_preview1" "fd_write" (func $fd_write (param i32 i32 i32 i32) (result i32)))
      (import "wasi_snapshot_preview1" "fd_read" (func $fd_read (param i32 i32 i32 i32) (result i32)))
      (import "wasi_snapshot_preview1" "clock_time_get" (func $clock (param i32 i64 i32) (result i32)))
      (import "wasi_snapshot_preview1" "proc_exit" (func $proc_exit (param i32)))
      (import "env" "draw" (func $draw (param i32)))
      (import "env" "level" (global $level i32))
      (memory (export "mem") 1)
      (data (i32.const 8) "out\n")
      (func (export "test:writes")
        (i32.store (i32.const 0) (i32.const 8)) (i32.store (i32.const 4) (i32.const 4))
        (if (call $fd_write (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 100)) (then (unreachable)))
        (if (i32.ne (i32.load (i32.const 100)) (i32.const 4)) (then (unreachable)))
        (if (i32.ne (call $fd_write (i32.const 3) (i32.const 0) (i32.const 1) (i32.const 100)) (i32.const 8)) (then (unreachable)))
        (if (call $fd_read (i32.const 0) (i32.const 0) (i32.const 1) (i32.const 100)) (then (unreachable)))
        (if (i32.load (i32.const 100)) (then (unreachable)))
        (if (i32.ne (call $clock (i32.const 0) (i64.const 0) (i32.const 100)) (i32.const 52)) (then (unreachable)))
        (if (global.get $level) (then (unreachable))))
      (func (export "test:draws") (call $draw (i32.const 1)))
      (func (export "test:exits") (call $proc_exit (i32.const 3)))
      (func (export "test:after"))
    )"#;
    let mut said = Vec::new();
    encantis_cli::run_tests_each(&wat::parse_str(module).unwrap(), None, &mut |_| true, &mut |name, failure| {
        said.push(format!("{name}: {}", failure.map_or("passes".to_string(), |f| f.trap)));
    })
    .unwrap();
    assert_eq!(
        said,
        [
            "test:writes: passes",
            "test:draws: Error: host import env.draw isn't available in tests",
            "test:exits: Error: proc_exit(3) during a test",
            "test:after: passes"
        ]
    );
    // A module that does not start runs none of its tests
    let stops = "(module (func $start (unreachable)) (start $start) (func (export \"test:never\")))";
    let ran = encantis_cli::run_tests_each(&wat::parse_str(stops).unwrap(), None, &mut |_| true, &mut |_, _| panic!("a test ran"));
    assert!(ran.is_err());
}

#[test]
fn a_test_takes_as_long_as_it_takes() {
    // 600 million passes, which end: more than the bound that the compiler's
    // own checks give a test, and no reason for `ents test` to fail it
    let long = wat::parse_str(
        "(module (func (export \"test:long\") (local $i i32)
          (loop $next (br_if $next (i32.ne (local.tee $i (i32.add (local.get $i) (i32.const 1))) (i32.const 600000000))))))",
    )
    .unwrap();
    let mut said = Vec::new();
    encantis_cli::run_tests_each(&long, None, &mut |_| true, &mut |_, failure| said.push(failure.map(|f| f.trap))).unwrap();
    assert_eq!(said, [None]);
    let (_, failed) = encantis_cli::run_tests(&long).unwrap();
    assert_eq!(failed.len(), 1);
    assert!(failed[0].trap.contains("it ran longer than a test may"), "{}", failed[0].trap);
}

const PROGRAM: &str = "export func add(a: u64, b: u64) -> u64 => a + b
export func sum(n: u32) -> u64 {
  let total: u64 = 0
  for i in n {
    total = add(total, i as u64)
  }
  return total
}
";

#[test]
fn a_source_map_is_written_beside_the_module() {
    let dir = dir("map");
    std::fs::write(dir.join("a.ents"), PROGRAM).unwrap();
    let plain = ents(&dir, &["wasm", "a.ents", "-o", "plain.wasm"]);
    assert_eq!(plain.code, 0, "{}", plain.err);
    let plain = std::fs::read(dir.join("plain.wasm")).unwrap();
    let ran = ents(&dir, &["wasm", "a.ents", "--source-map", "-o", "a %b.wasm"]);
    assert_eq!((ran.code, ran.out.as_str()), (0, ""));
    let (wasm, map) = (std::fs::read(dir.join("a %b.wasm")).unwrap(), std::fs::read_to_string(dir.join("a %b.wasm.map")).unwrap());
    let size = wasm.len() - plain.len();
    assert_eq!(
        ran.err,
        format!(
            "Wrote {} bytes to a %b.wasm ({size} of them function names and the map's address), and its source map to a %b.wasm.map\n",
            wasm.len()
        )
    );
    // The code is the one without a map, and the map's address comes last
    assert!(wasm.starts_with(&plain));
    assert!(wasm.ends_with(b"a%20%25b.wasm.map"));
    assert!(map.starts_with("{\"version\":3,\"file\":\"a %b.wasm\",\"sources\":[\"a.ents\"],"), "{map}");
    // No folder of the machine is in either
    let here = whole(&dir, &[]);
    assert!(!map.contains(&here) && !String::from_utf8_lossy(&wasm).contains(&here));
    // A byte order mark is no part of the text, here or in what an error says
    std::fs::write(dir.join("a.ents"), format!("\u{feff}{PROGRAM}")).unwrap();
    assert_eq!(ents(&dir, &["wasm", "a.ents", "--source-map", "-o", "a %b.wasm"]).code, 0);
    assert_eq!(std::fs::read_to_string(dir.join("a %b.wasm.map")).unwrap(), map);
    std::fs::write(dir.join("wrong.ents"), "\u{feff}func f() -> u32 => c\n").unwrap();
    let wrong = ents(&dir, &["check", "wrong.ents"]);
    assert!(wrong.err.contains("wrong.ents:1:20: "), "{}", wrong.err);

    let failed = |args: &[&str]| failed(&dir, args);
    let why = failed(&["wasm", "a.ents", "--source-map", "-o", "-"]);
    assert!(why.0 == 1 && why.1.contains("give -o a file, not stdout"), "{why:?}");
    for flag in ["--size", "--functions"] {
        let why = failed(&["wasm", "a.ents", "--source-map", flag]);
        assert_eq!(why, (1, format!("Error: {flag} without -o writes no module for --source-map to map: give -o a file\n")));
    }
    assert_eq!(
        failed(&["compile", "a.ents", "--source-map"]),
        (1, "Error: compile writes no .wasm file: --source-map is for wasm\n".to_string())
    );
}

// The module is the build's in any case: a map that can't be written is no
// reason to have none
#[test]
fn a_map_that_can_not_be_written_leaves_the_module_as_it_is() {
    let dir = dir("no-map");
    std::fs::write(dir.join("a.ents"), PROGRAM).unwrap();
    assert_eq!(ents(&dir, &["wasm", "a.ents", "-o", "plain.wasm"]).code, 0);
    let plain = std::fs::read(dir.join("plain.wasm")).unwrap();
    // A folder where the map would be
    std::fs::create_dir(dir.join("b.wasm.map")).unwrap();
    let blocked = ents(&dir, &["wasm", "a.ents", "--source-map", "-o", "b.wasm"]);
    assert_eq!(blocked.code, 0, "{}", blocked.err);
    assert!(blocked.err.starts_with("Warning: couldn't write the source map, and the module is written without one: "), "{}", blocked.err);
    assert!(blocked.err.ends_with(&format!("\nWrote {} bytes to b.wasm\n", plain.len())), "{}", blocked.err);
    assert!(std::fs::read(dir.join("b.wasm")).unwrap() == plain);
    // An older build's map that can't be written over does not stay beside
    // a module that it isn't of
    #[cfg(unix)]
    {
        let old = dir.join("d.wasm.map");
        std::os::unix::fs::symlink("no-folder/map", &old).unwrap();
        let blocked = ents(&dir, &["wasm", "a.ents", "--source-map", "-o", "d.wasm"]);
        assert!(blocked.code == 0 && blocked.err.starts_with("Warning: couldn't write the source map"), "{}", blocked.err);
        assert!(std::fs::read(dir.join("d.wasm")).unwrap() == plain && old.symlink_metadata().is_err());
    }
    // A source that has the map's name, and one that the name leads to
    std::fs::write(dir.join("e.wasm.map"), PROGRAM).unwrap();
    let over = ents(&dir, &["wasm", "e.wasm.map", "--source-map", "-o", "e.wasm"]);
    let here = whole(&dir, &["e.wasm.map"]);
    let why = format!("Warning: couldn't write the source map, and the module is written without one: e.wasm.map is {here}\n");
    assert_eq!((over.code, over.err), (0, format!("{why}Wrote {} bytes to e.wasm\n", plain.len())));
    assert!(std::fs::read(dir.join("e.wasm")).unwrap() == plain);
    assert_eq!(std::fs::read_to_string(dir.join("e.wasm.map")).unwrap(), PROGRAM);
    let links: Vec<fn(&Path, &Path) -> std::io::Result<()>> = vec![
        |from, to| std::fs::hard_link(from, to),
        #[cfg(unix)]
        |from, to| std::os::unix::fs::symlink(from, to),
    ];
    let refused = |args: &[&str]| {
        let over = ents(&dir, args);
        assert!(over.code == 0 && over.err.starts_with("Warning: couldn't write the source map"), "{args:?}: {}", over.err);
    };
    for link in links {
        std::fs::write(dir.join("lib.ents"), "export func one() -> i32 => 1").unwrap();
        std::fs::write(dir.join("f.ents"), "import \"./lib\" (\"one\")\nexport func two() -> i32 => one() + 1").unwrap();
        let _ = std::fs::remove_file(dir.join("f.wasm.map"));
        link(&dir.join("lib.ents"), &dir.join("f.wasm.map")).unwrap();
        refused(&["wasm", "f.ents", "--source-map"]);
        assert_eq!(std::fs::read_to_string(dir.join("lib.ents")).unwrap(), "export func one() -> i32 => 1");
        assert!(dir.join("f.wasm.map").exists());
        // The module itself, which is there from an older build
        let _ = std::fs::remove_file(dir.join("h.wasm.map"));
        std::fs::write(dir.join("h.wasm"), "").unwrap();
        link(&dir.join("h.wasm"), &dir.join("h.wasm.map")).unwrap();
        refused(&["wasm", "a.ents", "--source-map", "-o", "h.wasm"]);
        assert!(std::fs::read(dir.join("h.wasm")).unwrap() == plain);
    }
    // or is not there yet, and a source by a folder that is not
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("i.wasm", dir.join("i.wasm.map")).unwrap();
        refused(&["wasm", "a.ents", "--source-map", "-o", "i.wasm"]);
        assert!(std::fs::read(dir.join("i.wasm")).unwrap() == plain);
    }
    refused(&["wasm", "e.wasm.map", "--source-map", "-o", "new/../e.wasm"]);
    assert_eq!(std::fs::read_to_string(dir.join("e.wasm.map")).unwrap(), PROGRAM);
    // The build that it is compared with
    std::fs::write(dir.join("g.wasm.map"), &plain).unwrap();
    refused(&["wasm", "a.ents", "--source-map", "-o", "g.wasm", "--compare", "g.wasm.map"]);
    assert!(std::fs::read(dir.join("g.wasm.map")).unwrap() == plain);
    // And a folder where the module would be
    std::fs::create_dir(dir.join("c.wasm")).unwrap();
    for flags in [&["--source-map"][..], &[]] {
        let none = ents(&dir, &[&["wasm", "a.ents", "-o", "c.wasm"], flags].concat());
        assert_eq!(none.code, 1);
        assert!(none.err.starts_with("Error: couldn't write c.wasm: "), "{}", none.err);
    }
    assert!(!dir.join("c.wasm.map").exists());
}

#[test]
fn the_functions_of_a_build_are_listed_and_compared() {
    let dir = dir("reports");
    std::fs::write(dir.join("a.ents"), PROGRAM).unwrap();
    std::fs::write(dir.join("notes.txt"), "not wasm").unwrap();
    // Without -o nothing is written
    let ran = ents(&dir, &["wasm", "a.ents", "--functions"]);
    assert_eq!((ran.code, ran.err.as_str()), (0, ""));
    let text = "bytes  function
   49  sum
    8  add

   57  functions (2)
    0  data
    0  imports
   15  exports
    0  custom sections
   30  the rest
  102  total
";
    assert_eq!(ran.out, text);
    assert!(!dir.join("a.wasm").exists());
    // The module with a source map has its names and the map's address after
    // it, which are its custom sections
    assert_eq!(ents(&dir, &["wasm", "a.ents", "-o", "old.wasm"]).code, 0);
    let mapped = ents(&dir, &["wasm", "a.ents", "--source-map", "-o", "named.wasm", "--functions", "--compare", "old.wasm"]);
    let (old, named) = (std::fs::read(dir.join("old.wasm")).unwrap().len(), std::fs::read(dir.join("named.wasm")).unwrap().len());
    assert!(mapped.out.contains(&format!("\n   {}  custom sections\n", named - old)), "{}", mapped.out);
    assert!(mapped.out.ends_with(&format!("{old:>6} {named:>6}     +{}  total\nold.wasm names no functions: the functions of the two are matched by their exports, their bytes and their order\n", named - old)), "{}", mapped.out);

    let same = ents(&dir, &["wasm", "a.ents", "--expect", "old.wasm"]);
    assert_eq!((same.code, same.out, same.err), (0, format!("The same bytes as old.wasm: {old}\n"), String::new()));
    std::fs::write(dir.join("a.ents"), PROGRAM.replace("a + b", "a + b + 1")).unwrap();
    let other = ents(&dir, &["wasm", "a.ents", "--expect", "old.wasm"]);
    assert_eq!(other.code, 1);
    assert!(other.out.starts_with("before  after  change  function\n     8     11      +3  add\n"), "{}", other.out);
    assert_eq!(other.err, "Error: the module is not the bytes of old.wasm\n");
    // -o may name the file compared with: it is read first
    let over = ents(&dir, &["wasm", "a.ents", "--expect", "old.wasm", "-o", "old.wasm"]);
    assert_eq!((over.code, over.out), (1, other.out));
    assert_eq!(ents(&dir, &["wasm", "a.ents", "--expect", "old.wasm"]).code, 0);

    let failed = |args: &[&str]| failed(&dir, args);
    assert_eq!(failed(&["wasm", "a.ents", "--compare", "none.wasm"]), (1, "Error: --compare: File not found: none.wasm\n".to_string()));
    assert_eq!(
        failed(&["wasm", "a.ents", "--expect", "notes.txt"]),
        (1, "Error: --expect: notes.txt is not a wasm module: it does not start as a wasm module does\n".to_string())
    );
    std::fs::create_dir(dir.join("folder")).unwrap();
    assert_eq!(
        failed(&["wasm", "a.ents", "--expect", "folder"]),
        (1, "Error: --expect: folder is a directory, not a wasm module\n".to_string())
    );
    assert_eq!(failed(&["compile", "a.ents", "--functions"]), (1, "Error: --functions is for wasm\n".to_string()));
}

// (as a shell gives it: `--expect <(git show HEAD:a.wasm)`)
#[cfg(unix)]
#[test]
fn a_build_is_compared_with_one_from_a_pipe() {
    let dir = dir("pipe");
    std::fs::write(dir.join("a.ents"), PROGRAM).unwrap();
    assert_eq!(ents(&dir, &["wasm", "a.ents"]).code, 0);
    let old = std::fs::read(dir.join("a.wasm")).unwrap();
    for flag in ["--compare", "--expect"] {
        let same = ents_in(&dir, &["wasm", "a.ents", flag, "/dev/stdin"], &old);
        assert_eq!((same.code, same.out, same.err), (0, format!("The same bytes as /dev/stdin: {}\n", old.len()), String::new()));
    }
}

// (`ents wasm a.ents --functions | head`)
#[test]
fn what_nobody_reads_changes_nothing_of_how_the_command_ends() {
    let dir = dir("closed");
    std::fs::write(dir.join("a.ents"), AREA).unwrap();
    std::fs::write(dir.join("b.ents"), "export func add(a: i32, b: i32) -> i32 => a - b").unwrap();
    std::fs::write(dir.join("wrong.ents"), "func f() -> u32 => c").unwrap();
    assert_eq!(ents(&dir, &["wasm", "b.ents"]).code, 0);
    // Whether the other end of the output and of the errors is closed
    let closed = |args: &[&str], out: bool, err: bool| {
        let (mut reads, writes) = std::io::pipe().unwrap();
        let end = |closed: bool| if closed { std::io::pipe().unwrap().1 } else { writes.try_clone().unwrap() };
        let mut command = Command::new(env!("CARGO_BIN_EXE_ents"));
        command.args(args).current_dir(&dir).stdout(end(out)).stderr(end(err));
        let mut child = command.spawn().unwrap();
        drop((command, writes));
        let mut said = String::new();
        std::io::Read::read_to_string(&mut reads, &mut said).unwrap();
        (child.wait().unwrap().code().unwrap(), said)
    };
    let none = String::new();
    for args in [
        &["--help"][..],
        &["compile", "a.ents"],
        &["wasm", "a.ents", "--functions"],
        &["wasm", "a.ents", "--size", "--json"],
        &["check", "a.ents"],
    ] {
        assert_eq!(closed(args, true, false), (0, none.clone()), "{args:?}");
    }
    // Each file is formatted, and each test run
    assert_eq!(closed(&["fmt", "a.ents", "b.ents"], true, false), (0, none.clone()));
    assert_eq!(closed(&["fmt", "--check", "a.ents", "b.ents"], false, false), (0, none.clone()));
    assert_eq!(closed(&["test", "a.ents"], true, false), (1, none.clone()));
    assert_eq!(
        closed(&["wasm", "a.ents", "--expect", "b.wasm"], true, false),
        (1, "Error: the module is not the bytes of b.wasm\n".to_string())
    );
    for args in [&["check", "wrong.ents"][..], &["check", "none.ents"], &["what"]] {
        assert_eq!(closed(args, true, true), (1, none.clone()), "{args:?}");
    }
}
