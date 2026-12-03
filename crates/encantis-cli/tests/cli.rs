//! The cases of `packages/cli/src/cli.test.ts` for the commands that are
//! ported, run on the built binary, and what the command line itself does
//! before the compiler is asked anything.
//!
//! Not ported from cli.test.ts: the cases of the plugin, the three that put another binaryen in the command's
//! place with a preloaded script (binaryen is compiled in here), and those of `lib`, which the port has not
//! (crates/README.md).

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

// `encantis lsp` is the language server on stdin and stdout: it answers
// `initialize`, and ends with 0 once it was told to shut down and exit.
#[test]
fn lsp_serves_on_stdin_and_stdout() {
    use std::io::Write;
    use std::process::Stdio;
    let frame = |body: &str| format!("Content-Length: {}\r\n\r\n{body}", body.len());
    let input = [
        frame(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"processId":null,"rootUri":null,"capabilities":{}}}"#),
        frame(r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#),
        frame(r#"{"jsonrpc":"2.0","method":"exit"}"#),
    ]
    .concat();
    let mut child = Command::new(env!("CARGO_BIN_EXE_encantis"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the encantis binary runs");
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(stdout.starts_with("Content-Length: "), "{stdout}");
    assert!(stdout.contains(r#""id":1"#) && stdout.contains("\"capabilities\""), "{stdout}");
    assert!(stdout.contains(r#""id":2"#), "{stdout}");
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
fn an_error_inside_an_instance_is_followed_by_the_calls_it_was_required_from() {
    let (file, run) = on_shapes("check", &[]);
    assert_eq!(run.exit_code, 1);
    assert_eq!(run.stderr, format!("{file}:2:51: {SHAPES_MESSAGE}\n  required from {file}:4:38\n"));
}

#[test]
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
fn the_note_is_in_the_file_of_the_call_that_asked_and_that_call_has_an_error_of_its_own() {
    let (dir, run) = across_modules("check", &[]);
    let (lib, main) = (dir.join("lib.ents"), dir.join("main.ents"));
    assert_eq!(run.exit_code, 1);
    assert_eq!(run.stderr, format!("{}:1:62: {LIB_MESSAGE}\n  required from {}:2:33\n{}:2:33: {MAIN_MESSAGE}\n", s(&lib), s(&main), s(&main)));
}

#[test]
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

// meta.json names the file it is of by the file's name, on every platform.
#[test]
fn meta_names_its_file() {
    let (_file, run) = on_shapes("meta", &[]);
    assert_eq!(run.exit_code, 0);
    assert!(run.stdout.starts_with("{\n  \"src\": \"file://./shapes.ents\",\n"), "{}", run.stdout);
}

// As `ast`: on stdout with a newline, in a file without.
#[test]
fn meta_prints_json_or_writes_it() {
    let (_dir, path) = dir_with(&[("a.ents", "export func f(a: i32) -> i32 => a + 1\n")]);
    let file = path.join("a.ents");
    let printed = encantis(&["meta", s(&file)]);
    assert_eq!((printed.exit_code, printed.stderr.as_str()), (0, ""));
    assert!(printed.stdout.ends_with("\n}\n"));
    let out = path.join("a.meta.json");
    let written = encantis(&["meta", s(&file), "-o", s(&out)]);
    assert_eq!((written.exit_code, written.stdout.as_str(), written.stderr.as_str()), (0, "", ""));
    assert_eq!(format!("{}\n", fs::read_to_string(&out).unwrap()), printed.stdout);

    fs::write(&file, "func f( -> i32 => 1\n").unwrap();
    let refused = encantis(&["meta", s(&file)]);
    assert_eq!((refused.exit_code, refused.stdout.as_str()), (1, ""));
    assert!(refused.stderr.starts_with(&format!("{}:1:9: ", s(&file))), "{}", refused.stderr);
}

#[test]
fn a_query_on_a_file_that_imports_a_generic_answers_from_its_program() {
    let main = format!("{MAIN}export func g(x: u32) -> u32 => x.bucket(16)\n");
    let (_dir, path) = dir_with(&[("lib.ents", LIB), ("main.ents", &main)]);
    let run = encantis(&["hover", &format!("{}:3:35", s(&path.join("main.ents")))]);
    assert_eq!(run.stdout, "generic bucket: func(k: u32, n: u32) -> u32 — bucket(x, 16); calls bucket(K = u32)\n");
}

// A function of this module that another module's generic calls by its
// name is found there, and renaming it here would leave that call with
// nothing to find. The other file is named relative to the working
// directory also where that directory is reached through a symbolic link,
// as macOS's temporary directory is (/var is /private/var): the file was
// named from the root.
#[cfg(unix)]
#[test]
fn references_find_another_modules_instance_calling_the_function_and_rename_refuses() {
    let (_dir, real) = dir_with(&[
        ("lib.ents", "export func bucket(comptime K: type, k: K, n: u32) -> u32 => hash(k) % n\n"),
        ("main.ents", "import \"./lib\" \"bucket\" func bucket(comptime K: type, k: K, n: u32) -> u32\nfunc hash(k: f64) -> u32 => 7\nexport func f(x: f64) -> u32 => bucket(x, 16)\n"),
    ]);
    let dir = PathBuf::from(format!("{}-link", s(&real)));
    std::os::unix::fs::symlink(&real, &dir).unwrap();
    let at = format!("{}:2:6", s(&dir.join("main.ents")));
    let references = encantis_in(Some(&dir), &["references", &at, "--json"]);
    let rename = encantis_in(Some(&dir), &["rename", &at, "--json"]);
    fs::remove_file(&dir).unwrap();
    assert_eq!(references.stdout, "[{\"file\":\"lib.ents\",\"line\":1,\"col\":62}]\n");
    assert_eq!(rename.exit_code, 1);
    assert_eq!(rename.stderr, "'hash' is called by its name from instances of other modules' generics (bucket(K = f64) in lib.ents): renamed, they would no longer find it\n");
}

// A refused global has no type to show, in a file's symbols and in a
// directory's; a signature written over several lines is listed on one.
#[test]
fn symbols_of_a_refused_global_and_a_function_of_a_type_that_did_not_resolve_are_one_line_each() {
    let (_dir, path) = dir_with(&[("sym.ents", "global gg = -true\nfunc z(\n  a: u32, // the a\n  b: Nope\n) -> u32 => a\n")]);
    let file = path.join("sym.ents");
    for target in [&file, &path] {
        let run = encantis(&["symbols", s(target)]);
        // A directory's symbols name their file by its whole path too
        assert_eq!(run.stdout, format!("{0}:1:1 global gg\n{0}:2:1 func z: func(a: u32, b: Nope) -> u32\n", s(&file)));
    }
    let json = encantis(&["symbols", s(&file), "--json"]);
    assert_eq!(
        json.stdout,
        format!(
            "[{{\"name\":\"gg\",\"kind\":\"global\",\"type\":\"\",\"offset\":0,\"length\":2,\"exported\":false,\"filePath\":\"{0}\",\"line\":1,\"col\":1}},\
             {{\"name\":\"z\",\"kind\":\"func\",\"type\":\"func(a: u32, b: Nope) -> u32\",\"offset\":18,\"length\":1,\"exported\":false,\"filePath\":\"{0}\",\"line\":2,\"col\":1}}]\n",
            s(&file)
        )
    );
}

// The queries answer for the name where it stands: a local where it is
// defined, the binding of an if let at its name, each name of a for, and a
// field as a field. Before, each was looked up by name, and a rename from one
// edited another (what the query layer answers is tested in the compiler
// package).
mod editor_queries_on_the_command_line {
    use super::*;

    const PROGRAM: &str = "global x: u32 = 7
type Pt = (x: i32, y: i32)
export func f(p: Pt, xs: []u32, o: ?*u32) -> u32 {
  let s = p.x as u32
  for i, v in xs {
    s += v * i
  }
  if let q = o {
    s += q.*
  }
  for i in 3 {
    s += i
  }
  return s + x
}
";

    fn query(command: &str, at: &str, flags: &[&str]) -> (String, Ran) {
        let (_dir, path) = dir_with(&[("names.ents", PROGRAM)]);
        let file = s(&path.join("names.ents")).to_string();
        let mut args = vec![command.to_string(), format!("{file}:{at}")];
        args.extend(flags.iter().map(|f| f.to_string()));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        (file, encantis(&args))
    }

    #[test]
    fn a_local_defined_twice_in_a_function_is_found_from_each_definition() {
        let (file, first) = query("references", "5:7", &[]);
        assert_eq!(first.stdout, format!("{file}:6:14\n"));
        let (file, second) = query("definition", "12:10", &[]);
        assert_eq!(second.stdout, format!("{file}:11:7 i\n"));
    }

    #[test]
    fn renaming_the_binding_of_an_if_let_leaves_the_value_it_is_taken_from() {
        let (file, run) = query("rename", "8:10", &["--json"]);
        assert_eq!(
            run.stdout,
            format!("{{\"oldName\":\"q\",\"locations\":[{{\"file\":\"{file}\",\"line\":8,\"col\":10,\"length\":1}},{{\"file\":\"{file}\",\"line\":9,\"col\":10,\"length\":1}}]}}\n")
        );
    }

    #[test]
    fn the_index_and_the_value_of_a_for_are_renamed_apart() {
        let (file, run) = query("rename", "5:10", &[]);
        assert_eq!(run.stdout, format!("v: 2 locations\n  {file}:5:10\n  {file}:6:10\n"));
        assert_eq!(query("hover", "5:7", &[]).1.stdout, "local i: u32\n");
    }

    #[test]
    fn a_field_named_like_a_global_is_not_the_global() {
        let none = query("hover", "2:12", &[]).1;
        assert_eq!((none.exit_code, none.stdout.as_str()), (1, "No info\n"));
        // Renamed, the field is renamed where Pt declares it and where it is read
        for at in ["2:12", "4:13"] {
            let (file, field) = query("rename", at, &[]);
            assert_eq!(field.stdout, format!("x: 2 locations\n  {file}:2:12\n  {file}:4:13\n"));
        }
        assert_eq!(query("hover", "4:13", &[]).1.stdout, "field x: i32\n");
        let (file, global) = query("rename", "1:8", &[]);
        assert_eq!(global.stdout, format!("x: 2 locations\n  {file}:1:8\n  {file}:14:14\n"));
        // A field's place in JSON says that it is one
        let (file, field) = query("rename", "2:12", &["--json"]);
        assert_eq!(
            field.stdout,
            format!("{{\"oldName\":\"x\",\"locations\":[{{\"file\":\"{file}\",\"line\":2,\"col\":12,\"length\":1,\"field\":true}},{{\"file\":\"{file}\",\"line\":4,\"col\":13,\"length\":1,\"field\":true}}]}}\n")
        );
    }

    // file:line:name finds the name on the line, and answers as file:line:col
    #[test]
    fn a_place_is_a_column_or_a_name_on_the_line() {
        let (file, by_name) = query("definition", "14:x", &[]);
        assert_eq!((by_name.exit_code, by_name.stdout), (0, format!("{file}:1:8 x\n")));
        let (file, json) = query("definition", "14:14", &["--json"]);
        assert_eq!(json.stdout, format!("{{\"name\":\"x\",\"file\":\"{file}\",\"line\":1,\"col\":8}}\n"));
        let (file, missing) = query("hover", "14:zzz", &[]);
        assert_eq!((missing.exit_code, missing.stdout.as_str(), missing.stderr), (1, "", format!("'zzz' not found on line 14 of {file}\n")));
        // A line the file does not have: no place by a name, nothing at a column
        let (_, beyond) = query("hover", "99:x", &[]);
        assert_eq!((beyond.exit_code, beyond.stdout.as_str(), beyond.stderr.as_str()), (1, "", "Error: expected <file>:<line>:<col>\n"));
        let (_, nothing) = query("hover", "99:1", &[]);
        assert_eq!((nothing.exit_code, nothing.stdout.as_str(), nothing.stderr.as_str()), (1, "No info\n", ""));
        let not_one = encantis(&["hover", "names.ents"]);
        assert_eq!((not_one.exit_code, not_one.stdout.as_str(), not_one.stderr.as_str()), (1, "", "Error: expected <file>:<line>:<col>\n"));
    }

    #[test]
    fn what_each_query_says_where_nothing_is_and_its_signature() {
        for (command, nothing) in [("definition", "No definition found\n"), ("hover", "No info\n"), ("references", "No references found\n"), ("signature", "No signature found\n"), ("rename", "No symbol found\n")] {
            let (_, run) = query(command, "15:1", &[]);
            assert_eq!((run.exit_code, run.stdout.as_str(), run.stderr.as_str()), (1, nothing, ""), "{command}");
        }
        let (_dir, path) = dir_with(&[("sig.ents", "func add(a: i32, b: i32) -> i32 => a + b\nexport func f() -> i32 => add(1, 2)\n")]);
        let at = format!("{}:2:27", s(&path.join("sig.ents")));
        assert_eq!(encantis(&["signature", &at]).stdout, "add(a: i32, b: i32) -> i32\n");
        assert_eq!(
            encantis(&["signature", &at, "--json"]).stdout,
            "{\"name\":\"add\",\"params\":[{\"name\":\"a\",\"type\":\"i32\"},{\"name\":\"b\",\"type\":\"i32\"}],\"returnType\":\"i32\"}\n"
        );
    }

    // The first parse error's message, and nothing else
    #[test]
    fn a_query_on_a_file_that_does_not_parse() {
        let (_dir, path) = dir_with(&[("bad.ents", "func f( -> i32 => 1\n")]);
        let file = path.join("bad.ents");
        let hover = encantis(&["hover", &format!("{}:1:6", s(&file))]);
        assert_eq!((hover.exit_code, hover.stdout.as_str()), (1, ""));
        assert!(hover.stderr.starts_with("Line 1, col 9:"), "{}", hover.stderr);
        let symbols = encantis(&["symbols", s(&file)]);
        assert_eq!((symbols.exit_code, symbols.stdout.as_str(), symbols.stderr.as_str()), (1, "", hover.stderr.as_str()));
    }
}

// In a generic's body a name is what it is in each instance: hover prints the
// type it is declared with and its type in each instance, and references
// from one of several functions of a name list the calls that call it.
mod generics_on_the_command_line {
    use super::*;

    const PROGRAM: &str = "func eq(a: u32, b: u32) -> bool => a == b
func eq(a: f64, b: f64) -> bool => a == b
func eq(a: i64, b: i64) -> bool => a == b
func index_of(comptime T: type, xs: []T, x: T) -> u32 {
  for i, y in xs {
    return i when eq(y, x)
  }
  return xs.len
}
data us = [1:u32, 2, 3]
data fs = [1.0:f64, 2.0]
export func f() -> u32 => index_of(us, 2) + index_of(fs, 2.0)
";

    fn query(command: &str, at: &str, flags: &[&str]) -> (String, Ran) {
        let (_dir, path) = dir_with(&[("generic.ents", PROGRAM)]);
        let file = s(&path.join("generic.ents")).to_string();
        let mut args = vec![command.to_string(), format!("{file}:{at}")];
        args.extend(flags.iter().map(|f| f.to_string()));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        (file, encantis(&args))
    }

    #[test]
    fn hover_in_a_generics_body() {
        assert_eq!(query("hover", "4:42", &[]).1.stdout, "local x: T — in index_of(T = u32): u32; in index_of(T = f64): f64\n");
        assert_eq!(query("hover", "4:24", &[]).1.stdout, "type parameter T: type — in index_of(T = u32): u32; in index_of(T = f64): f64\n");
        assert_eq!(
            query("hover", "6:19", &[]).1.stdout,
            "func eq: func(a: u32, b: u32) -> bool — in index_of(T = u32): eq(a: u32, b: u32) -> bool; in index_of(T = f64): eq(a: f64, b: f64) -> bool\n"
        );
        assert_eq!(query("hover", "12:45", &[]).1.stdout, "generic index_of: func(xs: []f64, x: f64) -> u32 — calls index_of(T = f64)\n");
        assert_eq!(
            query("hover", "4:42", &["--json"]).1.stdout,
            "{\"name\":\"x\",\"type\":\"T\",\"kind\":\"local\",\"instances\":[{\"in\":[\"index_of(T = u32)\"],\"type\":\"u32\"},{\"in\":[\"index_of(T = f64)\"],\"type\":\"f64\"}]}\n"
        );
    }

    #[test]
    fn references_from_one_of_several_functions_of_a_name() {
        let (file, u32) = query("references", "1:6", &[]);
        assert_eq!(u32.stdout, format!("{file}:6:19\n"));
        // No instance has T = i64.
        let none = query("references", "3:6", &[]).1;
        assert_eq!((none.exit_code, none.stdout.as_str()), (0, ""));
        let (file, call) = query("definition", "6:19", &[]);
        assert_eq!(call.stdout, format!("{file}:1:1 eq\n"));
    }
}

// `fmt` rewrites the files that are not formatted and names them; `--check`
// names them, changes nothing and exits 1.
#[test]
fn fmt_in_place_and_fmt_check() {
    let unformatted = "export func f(a:i32)->i32{\nreturn a+1\n}\n";
    let (_dir, path) = dir_with(&[("a.ents", unformatted), ("b.ents", unformatted)]);
    let (a, b) = (path.join("a.ents"), path.join("b.ents"));

    let check = encantis(&["fmt", "--check", s(&a), s(&b)]);
    assert_eq!((check.exit_code, check.stderr.as_str()), (1, ""));
    assert_eq!(check.stdout, format!("needs formatting: {}\nneeds formatting: {}\n", s(&a), s(&b)));
    assert_eq!(fs::read_to_string(&a).unwrap(), unformatted);

    let fmt = encantis(&["fmt", s(&a)]);
    assert_eq!((fmt.exit_code, fmt.stdout, fmt.stderr.as_str()), (0, format!("formatted: {}\n", s(&a)), ""));
    let formatted = fs::read_to_string(&a).unwrap();
    assert_ne!(formatted, unformatted);

    // Formatted, a file is left alone, and --check says only the other
    let again = encantis(&["fmt", s(&a)]);
    assert_eq!((again.exit_code, again.stdout.as_str(), again.stderr.as_str()), (0, "", ""));
    let check = encantis(&["fmt", s(&a), "--check", s(&b)]);
    assert_eq!((check.exit_code, check.stdout), (1, format!("needs formatting: {}\n", s(&b))));
    let clean = encantis(&["fmt", "--check", s(&a)]);
    assert_eq!((clean.exit_code, clean.stdout.as_str()), (0, ""));

    let none = encantis(&["fmt", "--check"]);
    assert_eq!((none.exit_code, none.stdout.as_str(), none.stderr.as_str()), (2, "", "Error: fmt requires at least one file\n"));
    let missing = encantis(&["fmt", s(&a), "nope.ents", s(&b)]);
    assert_eq!((missing.exit_code, missing.stdout.as_str(), missing.stderr.as_str()), (2, "", "Error: File not found: nope.ents\n"));
    assert_eq!(fs::read_to_string(&b).unwrap(), unformatted);
}

// `symbols` of a directory lists every file under it that parses, in the
// order of their paths; with no argument it is a missing file argument.
#[test]
fn symbols_of_a_directory_and_of_nothing() {
    let (_dir, path) = dir_with(&[("b.ents", "export func g() -> i32 => 2\n"), ("a.ents", "def one = 1\n"), ("bad.ents", "func f( -> i32 => 1\n"), ("note.txt", "func\n")]);
    fs::create_dir(path.join("sub")).unwrap();
    fs::write(path.join("sub/c.ents"), "\nglobal n: u32 = 0\n").unwrap();
    let (a, b, c) = (path.join("a.ents"), path.join("b.ents"), path.join("sub/c.ents"));
    let run = encantis_in(Some(&path), &["symbols", "."]);
    assert_eq!((run.exit_code, run.stderr.as_str()), (0, ""));
    assert_eq!(run.stdout, format!("{}:1:1 def one: i32\n{}:1:8 func g: func() -> i32 [exported]\n{}:2:1 global n: u32\n", s(&a), s(&b), s(&c)));
    let json = encantis(&["symbols", s(&path.join("sub")), "--json"]);
    assert_eq!(json.stdout, format!("[{{\"name\":\"n\",\"kind\":\"global\",\"type\":\"u32\",\"offset\":1,\"length\":1,\"exported\":false,\"filePath\":\"{}\",\"line\":2,\"col\":1}}]\n", s(&c)));

    let usage = encantis(&[]).stdout;
    let nothing = encantis(&["symbols"]);
    assert_eq!((nothing.exit_code, nothing.stderr.as_str()), (1, "Error: Missing file argument\n"));
    assert_eq!(nothing.stdout, usage);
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
    fn a_module_that_imports_globals_has_its_tests_run() {
        let run = run_tests("type Canvas = host\nimport \"env\" (\n  \"c\" global c: ?Canvas\n  \"n\" global n: u32\n)\ntest \"zeros\" {\n  assert c == 0\n  assert n == 0\n}\n");
        assert!(run.stdout.contains("pass: zeros"), "{}{}", run.stdout, run.stderr);
        assert_eq!(run.exit_code, 0);
    }

    // A plain host global is never null: the test host gives it a stand-in,
    // and the module's start check passes.
    #[test]
    fn a_module_that_imports_a_plain_host_global_has_its_tests_run() {
        let run = run_tests("type Canvas = host\nimport \"env\" \"c\" global c: Canvas\nexport func f() -> Canvas => c\nexport func add(a: i32, b: i32) -> i32 => a + b\ntest \"adds\" {\n  assert add(1, 2) == 3\n}\n");
        assert!(run.stdout.contains("pass: adds"), "{}{}", run.stdout, run.stderr);
        assert_eq!(run.exit_code, 0);
    }

    // Data larger than a memory with a fixed maximum does not fit when the
    // module is instantiated.
    #[test]
    fn a_module_that_does_not_start_fails_its_tests_and_says_why() {
        let run = run_tests("memory 1 1\ndata big = [1:u8; 70000]\nexport func f() -> u32 => big.len\ntest \"never runs\" {\n  assert true\n}\n");
        assert!(run.stderr.contains("the module did not start"), "{}", run.stderr);
        assert!(run.stdout.contains("0 passed, 1 failed"));
        assert_eq!(run.exit_code, 1);
    }
}

// === Queries by name ===

// file:line:name finds the name where it is a whole word of code: not inside
// a longer name, a comment or a string.
mod a_query_by_name {
    use super::*;

    const SOURCE: &str = "data marks = mut [0:i32; 4]

func size(n: i32) -> i32 => n + 1

export func main(s: i32) -> i32 {
  let t = 1  // size
  return size(s) + t + -s + (marks[0] ?? 0)
}

func join(x_n: i32, n: i32) -> i32 => x_n-n

export func greet(who: []u8) -> [][]u8 => `hello // ' ${who}`
";

    fn hover_at(at: &str) -> String {
        let (_dir, path) = dir_with(&[("names.ents", SOURCE)]);
        let file = path.join("names.ents");
        let run = encantis(&["hover", &format!("{}:{at}", s(&file))]);
        (run.stdout + &run.stderr).replacen(s(&file), "names.ents", 1)
    }

    #[test]
    fn not_the_letters_of_a_longer_name() {
        assert_eq!(hover_at("3:n"), "local n: i32\n");
        assert_eq!(hover_at("7:s"), "local s: i32\n");
    }

    #[test]
    fn not_a_word_of_a_comment() {
        assert_eq!(hover_at("6:size"), "'size' not found on line 6 of names.ents\n");
        assert_eq!(hover_at("6:17"), "No info\n");
    }

    #[test]
    fn a_data_block_is_data() {
        assert_eq!(hover_at("1:marks"), "data marks: *mut [4]i32\n");
    }

    // The n at the end of x_n is part of that name; a - is no part of a name.
    #[test]
    fn not_the_end_of_a_longer_name() {
        assert_eq!(hover_at("10:n"), "local n: i32\n");
        assert_eq!(hover_at("10:x_n"), "local x_n: i32\n");
    }

    // A template's text names nothing, but what its ${...} holds is code, even
    // after a // or a quote in the text.
    #[test]
    fn the_code_of_a_template_not_its_text() {
        assert_eq!(hover_at("12:who"), "local who: []u8\n");
        assert_eq!(hover_at("12:hello"), "'hello' not found on line 12 of names.ents\n");
    }
}

// fmt -o writes the one file it formats there, or to stdout for -, and leaves
// the file as it is
#[test]
fn fmt_o_formats_into_the_output() {
    let source = "func f(xs:[] ? []u8)->u32=>xs.len\n";
    let (_dir, path) = dir_with(&[("f.ents", source)]);
    let file = path.join("f.ents");
    let out = encantis(&["fmt", s(&file), "-o", "-"]);
    assert_eq!(out.stdout, "func f(xs:[]?[]u8) -> u32 => xs.len\n");
    let to_file = encantis(&["fmt", s(&file), "-o", s(&path.join("out.ents"))]);
    assert_eq!(to_file.exit_code, 0);
    assert_eq!(fs::read_to_string(path.join("out.ents")).unwrap(), "func f(xs:[]?[]u8) -> u32 => xs.len\n");
    assert_eq!(fs::read_to_string(&file).unwrap(), source);
}
