//! The cases of `packages/cli/src/cli.test.ts` for the commands that are
//! ported, run on the built binary, and what the command line itself does
//! before the compiler is asked anything.
//!
//! Not ported from cli.test.ts: the cases of commands that are not ported
//! (`meta`, the queries, `symbols`, `lsp`, the plugin), and the three that
//! put another binaryen in the command's place with a preloaded script
//! (binaryen is compiled in here).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Ran {
    exit_code: i32,
    stdout: String,
    stderr: String,
}

fn encantis_in(cwd: Option<&Path>, args: &[&str]) -> Ran {
    // ENCANTIS_TEST_BIN: another command to run the same cases on (a script
    // that runs `bun packages/cli/src/cli.ts "$@"`, to check a case itself)
    let mut command = Command::new(std::env::var("ENCANTIS_TEST_BIN").unwrap_or_else(|_| env!("CARGO_BIN_EXE_encantis").to_string()));
    command.args(args).env_remove("RUST_BACKTRACE");
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let output = command.output().expect("the encantis binary runs");
    Ran {
        exit_code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

fn encantis(args: &[&str]) -> Ran {
    encantis_in(None, args)
}

/// A temporary directory with the files given, by its real path
fn dir_with(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::Builder::new().prefix("encantis-cli-").tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap();
    for (name, content) in files {
        fs::write(path.join(name), content).unwrap();
    }
    (dir, path)
}

fn s(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

// === The command line itself ===

#[test]
fn version_names_binaryen() {
    let run = encantis(&["--version"]);
    assert_eq!(run.exit_code, 0);
    #[cfg(feature = "opt")]
    assert_eq!(run.stdout, format!("encantis dev (binaryen {})\n", encantis_cli::opt::BINARYEN_VERSION));
    #[cfg(not(feature = "opt"))]
    assert_eq!(run.stdout, "encantis dev (without binaryen)\n");
    assert_eq!(encantis(&["version"]).stdout, run.stdout);
}

#[test]
fn usage_with_no_argument_and_with_help() {
    let none = encantis(&[]);
    assert_eq!(none.exit_code, 0);
    assert!(none.stdout.starts_with("Encantis Compiler\n\nUsage: encantis <command> [options]\n\nCommands:\n  check <file> "));
    // console.log of a text that ends with a newline
    assert!(none.stdout.ends_with("  --version       Show the compiler version and the binaryen it optimizes with\n\n"));
    assert_eq!(none.stderr, "");
    let help = encantis(&["compile", "x.ents", "--help"]);
    assert_eq!(help.exit_code, 0);
    assert_eq!(help.stdout, none.stdout);
}

#[test]
fn a_missing_file_argument_an_unknown_command_and_a_file_not_found() {
    let usage = encantis(&[]).stdout;
    let missing = encantis(&["check"]);
    assert_eq!((missing.exit_code, missing.stderr.as_str()), (1, "Error: Missing file argument\n"));
    assert_eq!(missing.stdout, usage);

    let (_dir, path) = dir_with(&[("a.ents", "export func f() -> i32 => 1\n")]);
    let unknown = encantis(&["frob", s(&path.join("a.ents"))]);
    assert_eq!((unknown.exit_code, unknown.stderr.as_str()), (1, "Error: Unknown command: frob\n"));
    assert_eq!(unknown.stdout, usage);

    for command in ["check", "ast", "compile", "wasm", "run", "frob"] {
        let run = encantis(&[command, "nope.ents"]);
        assert_eq!((run.exit_code, run.stdout.as_str(), run.stderr.as_str()), (1, "", "Error: File not found: nope.ents\n"), "{command}");
    }

    let flag = encantis(&["compile", "a.ents", "-o"]);
    assert_eq!((flag.exit_code, flag.stderr.as_str()), (1, "Error: -o requires an output file\n"));
    let rule = encantis(&["ast", "a.ents", "-s"]);
    assert_eq!((rule.exit_code, rule.stderr.as_str()), (1, "Error: -s/--start requires a rule name\n"));
}

#[test]
fn commands_not_ported_say_so() {
    for command in ["meta", "definition", "hover", "references", "signature", "rename", "symbols", "fmt", "lsp"] {
        let run = encantis(&[command, "a.ents:1:1"]);
        assert_eq!((run.exit_code, run.stdout.as_str()), (2, ""), "{command}");
        assert_eq!(run.stderr, format!("encantis {command}: not ported to Rust yet\n"));
    }
}

// The AST as `JSON.stringify(module, bigintReplacer, 2)` writes it, on
// stdout with a newline, in a file without.
#[test]
fn ast_prints_json_or_writes_it() {
    let (_dir, path) = dir_with(&[("a.ents", "export func f() -> i32 => 1\n")]);
    let file = path.join("a.ents");
    let run = encantis(&["ast", s(&file)]);
    assert_eq!(run.exit_code, 0);
    assert!(run.stdout.starts_with("{\n  \"kind\": \"Module\",\n  \"decls\": [\n    {\n      \"kind\": \"ExportDecl\","), "{}", run.stdout);
    assert!(run.stdout.ends_with("}\n"));
    let out = path.join("a.json");
    let written = encantis(&["ast", s(&file), "-o", s(&out)]);
    assert_eq!((written.exit_code, written.stdout.as_str()), (0, ""));
    assert_eq!(format!("{}\n", fs::read_to_string(&out).unwrap()), run.stdout);
}

#[test]
fn ast_from_another_start_rule() {
    let (_dir, path) = dir_with(&[("e.ents", "1 + 2")]);
    let run = encantis(&["ast", s(&path.join("e.ents")), "-s", "Expr"]);
    assert_eq!(run.exit_code, 0);
    let ast: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(ast["kind"], "BinaryExpr");
    assert_eq!(encantis(&["ast", s(&path.join("e.ents")), "--start", "Expr"]).stdout, run.stdout);
}

#[test]
fn ast_reports_a_parse_error_at_its_place() {
    let (_dir, path) = dir_with(&[("bad.ents", "export func f() -> i32 => 1\nfunc 9\n")]);
    let file = path.join("bad.ents");
    let run = encantis(&["ast", s(&file)]);
    assert_eq!((run.exit_code, run.stdout.as_str()), (1, ""));
    let mut lines = run.stderr.lines();
    let first = lines.next().unwrap();
    assert!(first.starts_with(&format!("{}:2:6: ", s(&file))), "{first}");
    assert_eq!(lines.next().unwrap(), "Line 2, col 6:");
}

#[test]
fn check_reports_a_file_that_does_not_parse() {
    let (_dir, path) = dir_with(&[("bad.ents", "func 9\n")]);
    let file = path.join("bad.ents");
    let run = encantis(&["check", s(&file)]);
    assert_eq!((run.exit_code, run.stdout.as_str()), (1, ""));
    assert!(run.stderr.starts_with(&format!("{}: Line 1, col 6:", s(&file))), "{}", run.stderr);
    let json = encantis(&["check", s(&file), "--json"]);
    assert_eq!(json.exit_code, 1);
    let errors: serde_json::Value = serde_json::from_str(&json.stdout).unwrap();
    assert_eq!(errors[0]["file"], s(&file));
    assert!(errors[0]["message"].as_str().unwrap().starts_with("Line 1, col 6:"));
}

// A file named by a relative path is reported by its absolute one, as
// path.resolve makes it.
#[test]
fn a_module_not_found_is_named_by_its_resolved_path() {
    let (_dir, path) = dir_with(&[("main.ents", "import \"./lib\" (\"one\" func one() -> u32)\nexport func two() -> u32 => one() + 1\n")]);
    let run = encantis_in(Some(&path), &["check", "./main.ents"]);
    assert_eq!((run.exit_code, run.stdout.as_str()), (1, ""));
    assert!(run.stderr.contains(&format!("{}", s(&path.join("lib.ents")))), "{}", run.stderr);
    #[cfg(feature = "run")]
    {
        let test = encantis_in(Some(&path), &["test", "nope.ents"]);
        let nope = path.join("nope.ents");
        assert_eq!(test.stderr, format!("{}: Module not found: {}\n", s(&nope), s(&nope)));
        assert_eq!((test.exit_code, test.stdout.as_str()), (1, "\n0 passed, 1 failed\n"));
    }
}

// === cli.test.ts ===

// `max` is instantiated for a struct, which has no `>`: one error, inside the
// instance, with the call in `f` as the place it was required from.
const SHAPES: &str = "type Pt = (q: i32, r: i32)
func max(comptime T: type, a: T, b: T) -> T => if a > b { a } else { b }

export func f(a: Pt, b: Pt) -> Pt => max(a, b)
";

/// Runs `encantis <command> <file> [flags]` on SHAPES written to a file.
fn on_shapes(command: &str, flags: &[&str]) -> (String, Ran) {
    let (_dir, path) = dir_with(&[("shapes.ents", SHAPES)]);
    let file = path.join("shapes.ents");
    let mut args = vec![command, s(&file)];
    args.extend(flags);
    (s(&file).to_string(), encantis(&args))
}

const SHAPES_MESSAGE: &str = "'>' cannot be applied to Pt and Pt, in max(T = Pt)";

#[test]
#[ignore = "needs the checker/generator"]
fn an_error_inside_an_instance_is_followed_by_the_calls_it_was_required_from() {
    let (file, run) = on_shapes("check", &[]);
    assert_eq!(run.exit_code, 1);
    assert_eq!(run.stderr, format!("{file}:2:51: {SHAPES_MESSAGE}\n  required from {file}:4:38\n"));
}

#[test]
#[ignore = "needs the checker/generator"]
fn check_json_carries_them_as_notes() {
    let (file, run) = on_shapes("check", &["--json"]);
    assert_eq!(run.exit_code, 1);
    assert_eq!(
        run.stdout,
        format!("[{{\"file\":\"{file}\",\"line\":2,\"col\":51,\"message\":\"{SHAPES_MESSAGE}\",\"notes\":[{{\"file\":\"{file}\",\"line\":4,\"col\":38,\"message\":\"required from\"}}]}}]\n")
    );
}

// One printer serves every command that checks before it does its work.
#[test]
#[ignore = "needs the checker/generator"]
fn compile_wasm_test_and_run_print_the_same_lines() {
    for command in ["compile", "wasm", "test", "run"] {
        let (file, run) = on_shapes(command, &[]);
        assert_eq!(run.exit_code, 1, "{command}");
        assert!(run.stderr.contains(&format!("{file}:2:51: {SHAPES_MESSAGE}\n  required from {file}:4:38\n")), "{command}: {}", run.stderr);
    }
}

// A library that checks on its own, used by a module whose type it cannot
// serve: the error is in the library's generic, found only once the other
// module asks for the instance, after the library was checked. It stops the
// build, and the call that asked is said where it is, in the other file.
const LIB: &str = "export func bucket(comptime K: type, k: K, n: u32) -> u32 => hash(k) % n
func hash(k: u32) -> u32 => k * 0x45d9f3b
";
const MAIN: &str = "import \"./lib\" \"bucket\" func bucket(comptime K: type, k: K, n: u32) -> u32
export func f(x: f64) -> u32 => bucket(x, 16)
";
const LIB_MESSAGE: &str = "no function 'hash' accepts (f64), in bucket(K = f64)";
const MAIN_MESSAGE: &str = "bucket(K = f64) cannot be instantiated: no function 'hash' accepts (f64) (lib.ents:1:62)";

fn across_modules(command: &str, flags: &[&str]) -> (PathBuf, Ran) {
    let (_dir, path) = dir_with(&[("lib.ents", LIB), ("main.ents", MAIN)]);
    let main = path.join("main.ents");
    let mut args = vec![command, s(&main)];
    args.extend(flags);
    let run = encantis(&args);
    (path, run)
}

#[test]
#[ignore = "needs the checker/generator"]
fn the_note_is_in_the_file_of_the_call_that_asked_and_that_call_has_an_error_of_its_own() {
    let (dir, run) = across_modules("check", &[]);
    let (lib, main) = (dir.join("lib.ents"), dir.join("main.ents"));
    assert_eq!(run.exit_code, 1);
    assert_eq!(run.stderr, format!("{}:1:62: {LIB_MESSAGE}\n  required from {}:2:33\n{}:2:33: {MAIN_MESSAGE}\n", s(&lib), s(&main), s(&main)));
}

#[test]
#[ignore = "needs the checker/generator"]
fn check_json_carries_the_note_with_its_file() {
    let (dir, run) = across_modules("check", &["--json"]);
    let (lib, main) = (dir.join("lib.ents"), dir.join("main.ents"));
    let expected = serde_json::json!([
        { "file": s(&lib), "line": 1, "col": 62, "message": LIB_MESSAGE, "notes": [{ "file": s(&main), "line": 2, "col": 33, "message": "required from" }] },
        { "file": s(&main), "line": 2, "col": 33, "message": MAIN_MESSAGE },
    ]);
    assert_eq!(serde_json::from_str::<serde_json::Value>(&run.stdout).unwrap(), expected);
    // Compact, its keys in this order
    assert_eq!(run.stdout, format!("{expected}\n"));
}

#[test]
#[ignore = "needs the checker/generator"]
fn compile_and_wasm_stop_at_the_error_in_the_module_checked_first() {
    for command in ["compile", "wasm"] {
        let (_dir, run) = across_modules(command, &[]);
        assert_eq!((run.exit_code, run.stdout.as_str()), (1, ""), "{command}");
        assert!(run.stderr.contains(LIB_MESSAGE), "{command}: {}", run.stderr);
    }
}

// #40: two modules that declared memory passed check, and compile and wasm
// stopped with a stack trace.
#[test]
#[ignore = "needs the checker/generator"]
fn two_memory_declarations_are_reported_at_the_second_and_nothing_is_written() {
    for command in ["check", "compile", "wasm"] {
        let (_dir, path) = dir_with(&[
            ("lib.ents", "export memory 2\nexport func one() -> u32 => 1\n"),
            ("main.ents", "import \"./lib\" (\"one\" func one() -> u32)\nmemory 4\nexport func two() -> u32 => one() + 1\n"),
        ]);
        let out = path.join("out");
        let mut args = vec![command.to_string(), s(&path.join("main.ents")).to_string()];
        if command != "check" {
            args.extend(["-o".to_string(), s(&out).to_string()]);
        }
        let run = encantis(&args.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!((run.exit_code, run.stdout.as_str()), (1, ""), "{command}: {}", run.stderr);
        assert!(!out.exists());
        assert!(
            run.stderr.trim().ends_with("main.ents:2:1: memory is already declared: a program has one memory declaration at most (first declared at lib.ents:1:1)"),
            "{command}: {}",
            run.stderr
        );
        assert_eq!(run.stderr.trim().lines().count(), 1, "{command}: {}", run.stderr);
    }
}

// Code nested deeper than wabt reads (reference 2.12) is one error, at its
// function, where the module is written out; the assembler is not given it.
#[test]
#[ignore = "needs the checker/generator"]
fn code_nested_deeper_than_wasm_text_tools_read_is_reported_at_the_function() {
    let mut body = "acc += 1".to_string();
    for i in (0..=74).rev() {
        body = format!("let w{i}: u32 = 0\nwhile w{i} < 1 {{\nw{i} += 1\n{body}\n}}");
    }
    let deep = format!("export func run() -> u32 {{\nlet acc: u32 = 0\n{body}\nreturn acc\n}}\ntest \"runs\" {{ assert run() == 1 }}\n");
    for command in ["compile", "wasm", "test"] {
        let (_dir, path) = dir_with(&[("deep.ents", &deep)]);
        let file = path.join("deep.ents");
        let out = path.join("out");
        let mut args = vec![command, s(&file)];
        if command != "test" {
            args.extend(["-o", s(&out)]);
        }
        let run = encantis(&args);
        assert_eq!(run.exit_code, 1, "{command}: {}", run.stderr);
        assert!(!out.exists());
        assert!(
            run.stderr.contains(&format!("{}:1:8: function 'run' nests its code 7620 deep in wasm, more than the 7000 that wasm text tools read", s(&file))),
            "{command}: {}",
            run.stderr
        );
        assert!(!run.stderr.contains("WAT error"));
    }
}

// `wasm -O` and `wasm --release` optimize with binaryen in this process. The
// program returns a struct of three u64 as three values, which binaryen's -Oz
// grows, and fills memory with memory.fill (bulk memory).
const PROGRAM: &str = "type P = (x: u64, y: u64, z: u64)
export func add(a: P, b: P) -> P => (a.x + b.x, a.y + b.y, a.z + b.z)
export func dbl(a: P) -> P => add(add(a, a), add(a, a))

data buf = mut [0:u8; 64]
export func clear() {
  buf[..] = 0
}
";

struct Built {
    run: Ran,
    written: Option<Vec<u8>>,
}

/// `encantis wasm <file> -o <dir>/out.wasm [flags]` on a source, or on an
/// example of the repository.
fn wasm_of(source: &str, example: Option<&str>, flags: &[&str]) -> Built {
    let (_dir, path) = dir_with(&[("program.ents", source)]);
    let file = match example {
        Some(example) => repo().join(example),
        None => path.join("program.ents"),
    };
    let out = path.join("out.wasm");
    let mut args = vec!["wasm", s(&file), "-o", s(&out)];
    args.extend(flags);
    let run = encantis(&args);
    Built { run, written: fs::read(&out).ok() }
}

fn wasm(flags: &[&str]) -> Built {
    wasm_of(PROGRAM, None, flags)
}

// A build that does not optimize has no optimized line.
#[test]
#[ignore = "needs the checker/generator"]
fn size_as_text_without_optimizing() {
    let plain = wasm(&["--size"]);
    let size = plain.written.unwrap().len();
    let lines: Vec<&str> = plain.run.stdout.lines().collect();
    assert_eq!(lines.len(), 3, "{}", plain.run.stdout);
    assert_eq!(lines[0], format!("unoptimized  {size}"));
    assert!(lines[1].starts_with("gzip         ") && lines[1][13..].parse::<usize>().is_ok());
    assert!(lines[2].starts_with("brotli       ") && lines[2][13..].parse::<usize>().is_ok());
    assert!(plain.run.stderr.ends_with(&format!("Wrote {size} bytes to {}\n", plain.run.stderr.trim_end().rsplit(" to ").next().unwrap())));
}

#[cfg(feature = "opt")]
mod optimized_builds {
    use super::*;

    // The same source and the same encantis give the same bytes: nothing in a
    // release build depends on the run (an example with imports and generics).
    #[test]
    #[ignore = "needs the checker/generator"]
    fn release_twice_gives_the_same_bytes() {
        let example = Some("examples/containers/main.ents");
        let first = wasm_of("", example, &["--release"]);
        let second = wasm_of("", example, &["--release"]);
        assert_eq!(first.run.exit_code, 0, "{}", first.run.stderr);
        assert!(!first.written.as_ref().unwrap().is_empty());
        assert_eq!(second.written, first.written);
    }

    // --release is never larger than the module unoptimized, nor than -O's.
    // --size --json says each size, and the optimized one is the file's.
    #[test]
    #[ignore = "needs the checker/generator"]
    fn release_keeps_the_smallest_module_and_size_json_says_how_big_it_is() {
        let optimize = wasm(&["-O", "--size", "--json"]);
        let release = wasm(&["--release", "--size", "--json"]);
        let o: serde_json::Value = serde_json::from_str(&optimize.run.stdout).unwrap();
        let r: serde_json::Value = serde_json::from_str(&release.run.stdout).unwrap();
        assert_eq!(o["optimized"].as_u64().unwrap() as usize, optimize.written.unwrap().len());
        assert_eq!(r["optimized"].as_u64().unwrap() as usize, release.written.unwrap().len());
        assert_eq!(r["unoptimized"], o["unoptimized"]);
        assert!(r["optimized"].as_u64().unwrap() <= o["unoptimized"].as_u64().unwrap().min(o["optimized"].as_u64().unwrap()));
        assert!(r["gzip"].as_u64().unwrap() > 0);
        assert!(r["brotli"].as_u64().unwrap() > 0);
        assert!(optimize.run.stderr.starts_with("Optimized: "), "{}", optimize.run.stderr);
        assert!(release.run.stderr.starts_with("Optimized for release: "), "{}", release.run.stderr);
        // The keys, in order
        let keys: Vec<&str> = r.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, ["file", "unoptimized", "optimized", "gzip", "brotli"]);
    }

    // As text, a name and a number a line, the optimized size with its change.
    #[test]
    #[ignore = "needs the checker/generator"]
    fn size_as_text() {
        let optimized = wasm(&["-O", "--size"]);
        let lines: Vec<&str> = optimized.run.stdout.lines().collect();
        assert_eq!(lines.len(), 4, "{}", optimized.run.stdout);
        assert!(lines[0].starts_with("unoptimized  "));
        let (size, change) = lines[1].strip_prefix("optimized    ").unwrap().split_once("  ").unwrap();
        assert!(size.parse::<usize>().is_ok());
        let percent = change.strip_suffix('%').unwrap();
        assert!(percent.trim_start_matches(['-', '+']).parse::<f64>().is_ok() && percent.split('.').nth(1).unwrap().len() == 1, "{change}");
        assert!(lines[2].starts_with("gzip         "));
        assert!(lines[3].starts_with("brotli       "));
    }
}

#[cfg(all(feature = "opt", feature = "run"))]
mod optimized_builds_run {
    use super::*;
    use std::sync::{Arc, Mutex};
    use encantis_cli::wasmtime::{self, Caller, Engine, ExternRef, Linker, Module, Rooted, Store};

    // A host reference is an externref, which binaryen takes (reference
    // types are among its features) and keeps: the release build still hands
    // the host's values back as they came.
    #[test]
    #[ignore = "needs the checker/generator"]
    fn release_keeps_host_references() {
        let built = wasm_of("", Some("examples/types/host.ents"), &["--release"]);
        assert_eq!(built.run.exit_code, 0, "{}", built.run.stderr);
        let engine = Engine::default();
        let module = Module::new(&engine, built.written.unwrap()).unwrap();
        // What the host is handed: the name of each object, and a number
        let shown: Arc<Mutex<Vec<(String, u32)>>> = Arc::default();
        let stopped: Arc<Mutex<Vec<String>>> = Arc::default();
        let name = |caller: &Caller<'_, ()>, r: Option<Rooted<ExternRef>>| -> String {
            r.unwrap().data(caller).unwrap().unwrap().downcast_ref::<&str>().unwrap().to_string()
        };
        let mut linker: Linker<()> = Linker::new(&engine);
        let seen = shown.clone();
        linker
            .func_wrap("dom", "show", move |caller: Caller<'_, ()>, e: Option<Rooted<ExternRef>>, n: u32| {
                let e = name(&caller, e);
                seen.lock().unwrap().push((e, n));
            })
            .unwrap();
        linker.func_wrap("dom", "every", |mut caller: Caller<'_, ()>, _ms: u32| ExternRef::new(&mut caller, "timer").map(Some)).unwrap();
        let seen = stopped.clone();
        linker
            .func_wrap("dom", "stop", move |caller: Caller<'_, ()>, t: Option<Rooted<ExternRef>>| {
                let t = name(&caller, t);
                seen.lock().unwrap().push(t);
            })
            .unwrap();
        let mut store = Store::new(&engine, ());
        let instance = linker.instantiate(&mut store, &module).unwrap();
        let label = ExternRef::new(&mut store, "label").unwrap();
        instance.get_typed_func::<Option<Rooted<ExternRef>>, ()>(&mut store, "mount").unwrap().call(&mut store, Some(label)).unwrap();
        let tick = instance.get_typed_func::<(), u32>(&mut store, "tick").unwrap();
        for _ in 0..10 {
            tick.call(&mut store, ()).unwrap();
        }
        let shown = shown.lock().unwrap();
        assert_eq!(shown[0], ("label".to_string(), 0));
        assert_eq!(shown[10], ("label".to_string(), 10));
        assert_eq!(*stopped.lock().unwrap(), ["timer"]);
    }

    // binaryen assumes traps happen, so the release build of a loop does
    // what the unoptimized one does: a walk that leaves memory traps at the
    // first element past it (#161), and a pass that assigns i past a signed
    // count is the last (#257).
    #[test]
    #[ignore = "needs the checker/generator"]
    fn a_release_build_keeps_what_a_loop_does() {
        let source = "
export func count32(s: []u32) -> (n: u32) {
  for x in s { n += 1 }
}
export func huge(a: u32) -> (t: u32) {
  let p = a as *[1073741823]u32
  for x in p {
    t += 1
    break when t == 100000
  }
}
export func high(n: i32) -> (t: u32) {
  for i in n {
    t += 1
    if t == 1 { i = 0x80000000 }
    break when t > 10
  }
}
";
        for flags in [&[][..], &["--release"][..]] {
            let built = wasm_of(source, None, flags);
            assert_eq!(built.run.exit_code, 0, "{}", built.run.stderr);
            let engine = Engine::default();
            let module = Module::new(&engine, built.written.unwrap()).unwrap();
            let mut store = Store::new(&engine, ());
            let instance = wasmtime::Instance::new(&mut store, &module, &[]).unwrap();
            let count32 = instance.get_typed_func::<(u32, u32), u32>(&mut store, "count32").unwrap();
            let huge = instance.get_typed_func::<u32, u32>(&mut store, "huge").unwrap();
            let high = instance.get_typed_func::<i32, u32>(&mut store, "high").unwrap();
            assert_eq!(count32.call(&mut store, (65536 - 16, 4)).unwrap(), 4);
            let trap = |e: wasmtime::Error| *e.downcast_ref::<wasmtime::Trap>().unwrap();
            assert_eq!(trap(count32.call(&mut store, (64, 0x40000001)).unwrap_err()), wasmtime::Trap::MemoryOutOfBounds);
            assert_eq!(trap(huge.call(&mut store, 4096).unwrap_err()), wasmtime::Trap::MemoryOutOfBounds);
            assert_eq!(high.call(&mut store, 5).unwrap(), 1);
        }
    }
}

// encantis test gives each imported global the zero of its type. A module
// whose start function traps (a plain host global given null, against the
// promise of its type) runs none of its tests, and says why, without
// crashing.
#[cfg(feature = "run")]
mod encantis_test_and_imported_globals {
    use super::*;

    fn run_tests(source: &str) -> Ran {
        let (_dir, path) = dir_with(&[("globals.ents", source)]);
        encantis(&["test", s(&path.join("globals.ents"))])
    }

    #[test]
    #[ignore = "needs the checker/generator"]
    fn a_module_that_imports_globals_has_its_tests_run() {
        let run = run_tests("type Canvas = host\nimport \"env\" (\n  \"c\" global c: ?Canvas\n  \"n\" global n: u32\n)\ntest \"zeros\" {\n  assert c == 0\n  assert n == 0\n}\n");
        assert!(run.stdout.contains("pass: zeros"), "{}{}", run.stdout, run.stderr);
        assert_eq!(run.exit_code, 0);
    }

    // A plain host global is never null: the test host gives it a stand-in,
    // and the module's start check passes.
    #[test]
    #[ignore = "needs the checker/generator"]
    fn a_module_that_imports_a_plain_host_global_has_its_tests_run() {
        let run = run_tests("type Canvas = host\nimport \"env\" \"c\" global c: Canvas\nexport func f() -> Canvas => c\nexport func add(a: i32, b: i32) -> i32 => a + b\ntest \"adds\" {\n  assert add(1, 2) == 3\n}\n");
        assert!(run.stdout.contains("pass: adds"), "{}{}", run.stdout, run.stderr);
        assert_eq!(run.exit_code, 0);
    }

    // Data larger than a memory with a fixed maximum does not fit when the
    // module is instantiated.
    #[test]
    #[ignore = "needs the checker/generator"]
    fn a_module_that_does_not_start_fails_its_tests_and_says_why() {
        let run = run_tests("memory 1 1\ndata big = [1:u8; 70000]\nexport func f() -> u32 => big.len\ntest \"never runs\" {\n  assert true\n}\n");
        assert!(run.stderr.contains("the module did not start"), "{}", run.stderr);
        assert!(run.stdout.contains("0 passed, 1 failed"));
        assert_eq!(run.exit_code, 1);
    }
}
