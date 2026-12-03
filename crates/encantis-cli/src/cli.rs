//! Port of `packages/cli/src/cli.ts`: the `encantis` command.
//!
//! `main` is the whole command: it prints what the TypeScript command prints,
//! to the same stream, and returns its exit code. `lsp` is not ported yet:
//! it says so and exits 2.
//!
//! Where the TypeScript command ends in an exception nobody catches (a query
//! on a file that is not there), Bun prints the error with its stack and
//! exits 1: here the error's first line is printed, and the exit code is the
//! same.

use std::fs;
use std::io::Write;
use std::rc::Rc;

use encantis_compiler::ast_json::{module_to_json, node_to_json};
use encantis_compiler::checker::{typecheck_program, ProgramCheckResult, TypecheckOptions};
use encantis_compiler::codegen::{checker_modules, program_to_wat, CodegenError};
use encantis_compiler::comments::in_comment_or_quote;
use encantis_compiler::formatter::format_encantis;
use encantis_compiler::instances;
use encantis_compiler::loader::{load_module, resolve, LoadOptions, LoadResult, LoadedModule};
use encantis_compiler::meta::{build_meta, MetaOptions};
use encantis_compiler::parser::{parse, ParseOptions};
use encantis_compiler::position::{LineMap, Position};
use encantis_compiler::program::{checked_in_program, Checked};
use encantis_compiler::queries;
use encantis_compiler::scan::whole_name;
use encantis_compiler::utils::js_number;
use indexmap::IndexMap;
use serde_json::{json, Map, Value};

use crate::wasm::{brotli_size, gzip_size, wat_to_wasm};

#[cfg(feature = "opt")]
use crate::opt::{optimize_wasm, OptimizeMode, BINARYEN_VERSION};

/// Without binaryen (the `opt` feature), -O is a request that cannot be met.
#[cfg(not(feature = "opt"))]
mod no_opt {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum OptimizeMode {
        Optimize,
        Release,
    }
    pub struct OptimizeError(pub String);
    impl std::fmt::Display for OptimizeError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(&self.0)
        }
    }
    pub fn optimize_wasm(_wasm: &[u8], _mode: OptimizeMode) -> Result<Vec<u8>, OptimizeError> {
        Err(OptimizeError("binaryen could not be loaded: this encantis was built without it".to_string()))
    }
}
#[cfg(not(feature = "opt"))]
use no_opt::{optimize_wasm, OptimizeMode};

/// Release builds set ENCANTIS_VERSION at compile time.
const VERSION: &str = match option_env!("ENCANTIS_VERSION") {
    Some(version) => version,
    None => "dev",
};

const USAGE: &str = "Encantis Compiler

Usage: encantis <command> [options]

Commands:
  check <file>                    Parse and check file for errors
  ast <file> [-o out]             Parse file and output AST as JSON
  meta <file> [-o out]            Generate meta.json (types, symbols, hints)
  compile <file> [-o out]         Compile file to WAT
  wasm <file> [-o out] [-O]        Compile file to WASM binary (-O optimizes)
  wasm <file> --release [--size]  Compile to the smallest WASM binary, or fail
  definition <file>:<line>:<col|name>  Go to definition of symbol
  hover <file>:<line>:<col|name>       Show type info for symbol
  references <file>:<line>:<col|name>  Find all references to symbol
  symbols [<file|dir>]                 List document or workspace symbols
  signature <file>:<line>:<col|name>   Show function signature
  rename <file>:<line>:<col|name>      Find all locations for rename
  run <file> [args...]                   Compile and run with WASI
  test <file>                           Run inline tests
  fmt <file...>                        Format source files in place
  fmt <file> -o <out|->                Write one file formatted to out (- for stdout)
  fmt --check <file...>                Check formatting without changing
  lsp                                  Run the language server on stdin and stdout

Options:
  -o <file>       Output file (default: stdout)
  -O, --optimize  Optimize with binaryen (-Oz); if it can't, warn and write unoptimized
  --release       Optimize for size, harder than -O; if it can't, exit 1, write nothing
  --strict-opt    With -O: if it can't optimize, exit 1 and write nothing
  --size          With wasm: print unoptimized, optimized, gzip and brotli sizes
  --json          Output as JSON (for query commands and --size)
  -s, --start <rule>  Start rule for parsing (default: Module)
  --help          Show this help
  --version       Show the compiler version and the binaryen it optimizes with
";

/// The commands that read their file themselves
const QUERY_COMMANDS: &[&str] = &["definition", "hover", "references", "signature", "symbols", "rename", "fmt", "test"];

/// A line on stdout, as `console.log`
fn out(line: &str) {
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(line.as_bytes());
    let _ = stdout.write_all(b"\n");
}

/// A line on stderr, as `console.error`
fn err(line: &str) {
    let mut stderr = std::io::stderr().lock();
    let _ = stderr.write_all(line.as_bytes());
    let _ = stderr.write_all(b"\n");
}

fn usage() {
    out(USAGE);
}

/// `encantis --version`'s line
pub fn version_line() -> String {
    #[cfg(feature = "opt")]
    let binaryen = format!("binaryen {BINARYEN_VERSION}");
    #[cfg(not(feature = "opt"))]
    let binaryen = "without binaryen".to_string();
    format!("encantis {VERSION} ({binaryen})")
}

/// A file's bytes as `Bun.file(path).text()` gives them: bytes that are not
/// UTF-8 are replaced, and a byte order mark at the start is left out.
fn decode(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).into_owned()
}

/// A file's text as JavaScript reads it. `None` where there is no such file.
fn read_text(path: &str) -> Option<String> {
    if !is_file(path) {
        return None;
    }
    fs::read(path).ok().map(|bytes| decode(&bytes))
}

/// `Bun.file(path).exists()`: a file, not a directory
fn is_file(path: &str) -> bool {
    fs::metadata(path).map(|m| !m.is_dir()).unwrap_or(false)
}

/// Node's `path.resolve(path)`
fn resolve_path(path: &str) -> String {
    let cwd = std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_else(|_| "/".to_string());
    resolve(&cwd, path)
}

struct Options {
    input_file: String,
    output_file: Option<String>,
    start_rule: Option<String>,
    json_output: bool,
    optimize_mode: Option<OptimizeMode>,
    strict_opt: bool,
    size_report: bool,
}

/// The command: `args` are the process's, without the program's name.
pub fn main(args: &[String]) -> i32 {
    let first = args.first().map(String::as_str);
    if first == Some("--version") || first == Some("version") {
        out(&version_line());
        return 0;
    }

    if args.is_empty() || args.iter().any(|a| a == "--help") {
        usage();
        return 0;
    }

    let command = args[0].as_str();
    // The language server, for an editor or an agent that starts it as a
    // command. It takes no file, and the process is its until it ends it: when
    // the client says exit, or closes stdin. (--stdio, which clients often
    // pass, is what it does anyway.)
    if command == "lsp" {
        return encantis_lsp::serve_stdio();
    }

    // Parse remaining arguments
    let mut input_file: Option<String> = None;
    let mut output_file: Option<String> = None;
    let mut start_rule: Option<String> = None;
    let mut json_output = false;
    let mut optimize_mode: Option<OptimizeMode> = None;
    let mut strict_opt = false;
    let mut size_report = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-o" => {
                i += 1;
                output_file = args.get(i).filter(|a| !a.is_empty()).cloned();
                if output_file.is_none() {
                    err("Error: -o requires an output file");
                    return 1;
                }
            }
            "-s" | "--start" => {
                i += 1;
                start_rule = args.get(i).filter(|a| !a.is_empty()).cloned();
                if start_rule.is_none() {
                    err("Error: -s/--start requires a rule name");
                    return 1;
                }
            }
            "--json" => json_output = true,
            "-O" | "--optimize" => {
                optimize_mode.get_or_insert(OptimizeMode::Optimize);
            }
            "--release" => optimize_mode = Some(OptimizeMode::Release),
            "--strict-opt" => strict_opt = true,
            "--size" => size_report = true,
            arg => {
                if input_file.as_deref().is_none_or(str::is_empty) {
                    input_file = Some(arg.to_string());
                }
            }
        }
        i += 1;
    }

    // --strict-opt is a request to optimize; a release build is always strict.
    if strict_opt {
        optimize_mode.get_or_insert(OptimizeMode::Optimize);
    }
    if optimize_mode == Some(OptimizeMode::Release) {
        strict_opt = true;
    }

    let Some(input_file) = input_file.filter(|f| !f.is_empty()) else {
        err("Error: Missing file argument");
        usage();
        return 1;
    };

    // Read source for non-query commands
    let mut source = String::new();
    if !QUERY_COMMANDS.contains(&command) {
        match read_text(&input_file) {
            Some(text) => source = text,
            None => {
                err(&format!("Error: File not found: {input_file}"));
                return 1;
            }
        }
    }

    let options = Options { input_file, output_file, start_rule, json_output, optimize_mode, strict_opt, size_report };

    match command {
        "ast" => ast(&options, &source),
        "check" => check(&options),
        "meta" => meta(&options, &source),
        "definition" | "hover" | "references" | "signature" | "rename" => query(command, &options),
        "symbols" => symbols(&options),
        "fmt" => fmt(args, options.output_file.as_deref()),
        "compile" | "wasm" => compile(command, &options),
        "run" => run(&options, args),
        "test" => test(&options, args),
        _ => {
            err(&format!("Error: Unknown command: {command}"));
            usage();
            1
        }
    }
}

/// Writes output: to the file `-o` names, or a line on stdout.
fn output(options: &Options, content: &str) -> i32 {
    match &options.output_file {
        Some(path) => match fs::write(path, content) {
            Ok(()) => 0,
            Err(e) => {
                err(&format!("Error: cannot write {path}: {e}"));
                1
            }
        },
        None => {
            out(content);
            0
        }
    }
}

fn ast(options: &Options, source: &str) -> i32 {
    let file_path = &options.input_file;
    let result = parse(source, &ParseOptions { file_path: Some(file_path.clone()), start_rule: options.start_rule.clone() });

    if !result.errors.is_empty() {
        for error in &result.errors {
            let loc = offset_to_line_col(source, error.span.start);
            err(&format!("{file_path}:{}:{}: {}", loc.line, loc.column, error.short_message));
            err(&error.message);
        }
        return 1;
    }

    // Output AST as JSON
    let value = match (&result.module, &result.node) {
        (Some(module), _) => module_to_json(module),
        (None, Some(node)) => node_to_json(node),
        _ => Value::Null,
    };
    let mut json = String::new();
    stringify(&value, 0, &mut json);
    output(options, &json)
}

/// `JSON.stringify(value, null, 2)`: as serde_json's pretty printer, but for
/// a number that is not an integer, which is written as JavaScript writes it
/// (18446744073709550000, where serde_json has 1.844674407370955e19).
fn stringify(value: &Value, depth: usize, out: &mut String) {
    let indent = |out: &mut String, depth: usize| {
        out.push('\n');
        for _ in 0..depth {
            out.push_str("  ");
        }
    };
    match value {
        Value::Number(n) if !(n.is_i64() || n.is_u64()) => match n.as_f64() {
            // JSON has no NaN or Infinity: JavaScript writes null
            Some(f) if f.is_finite() => out.push_str(&js_number(f)),
            _ => out.push_str("null"),
        },
        Value::Array(items) if !items.is_empty() => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                indent(out, depth + 1);
                stringify(item, depth + 1, out);
            }
            indent(out, depth);
            out.push(']');
        }
        Value::Object(entries) if !entries.is_empty() => {
            out.push('{');
            for (i, (key, entry)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                indent(out, depth + 1);
                out.push_str(&Value::String(key.clone()).to_string());
                out.push_str(": ");
                stringify(entry, depth + 1, out);
            }
            indent(out, depth);
            out.push('}');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// A program loaded from disk
fn load(entry_path: &str, include_tests: bool) -> LoadResult {
    load_module(entry_path, LoadOptions { include_tests }, &|path: &str| read_text(path))
}

fn print_load_errors(load: &LoadResult) {
    for error in &load.errors {
        err(&format!("{}: {}", error.file_path, error.message));
    }
}

fn check_program(load: &LoadResult, entry_path: &str, include_tests: bool) -> ProgramCheckResult {
    let options = TypecheckOptions { include_tests: Some(include_tests), ..TypecheckOptions::default() };
    typecheck_program(&checker_modules(&load.modules), entry_path, Some(&options))
}

fn check(options: &Options) -> i32 {
    let entry_path = resolve_path(&options.input_file);
    let load = load(&entry_path, true);

    if !load.errors.is_empty() {
        if options.json_output {
            let errors: Vec<Value> = load.errors.iter().map(|e| json!({ "file": e.file_path, "message": e.message })).collect();
            out(&Value::Array(errors).to_string());
        } else {
            print_load_errors(&load);
        }
        return 1;
    }

    let check = check_program(&load, &entry_path, true);

    if !check.errors.is_empty() {
        if options.json_output {
            let diagnostics: Vec<Value> = check_diagnostics(&check, &load.modules).iter().map(CheckDiagnostic::to_json).collect();
            out(&Value::Array(diagnostics).to_string());
        } else {
            print_check_errors(&check, &load.modules);
        }
        return 1;
    }

    let module_count = load.modules.len();
    let decl_count: usize = load.modules.values().map(|m| m.module.decls.len()).sum();
    if options.json_output {
        out(&json!({ "ok": true, "modules": module_count, "declarations": decl_count }).to_string());
    } else {
        out(&format!("OK: {decl_count} declarations across {module_count} module{}", if module_count > 1 { "s" } else { "" }));
    }
    0
}

/// A file's text where TypeScript reads it with nothing to catch what
/// `Bun.file(path).text()` throws: the text, or the exit code after the
/// error's first line is printed.
fn read_or_throw(path: &str) -> Result<String, i32> {
    match fs::metadata(path) {
        Ok(m) if m.is_dir() => {
            err("error: Directories cannot be read like files");
            Err(1)
        }
        _ => match fs::read(path) {
            Ok(bytes) => Ok(decode(&bytes)),
            Err(e) => {
                err(&format!("{}, open '{path}'", errno_text(&e)));
                Err(1)
            }
        },
    }
}

/// An error of the file system as Node names it
fn errno_text(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "ENOENT: no such file or directory".to_string(),
        std::io::ErrorKind::PermissionDenied => "EACCES: permission denied".to_string(),
        std::io::ErrorKind::NotADirectory => "ENOTDIR: not a directory".to_string(),
        _ => e.to_string(),
    }
}

/// `checkedInProgram`: a file and its check for the queries, as part of its
/// program where it imports other source files and they can be read.
fn checked(file: &str, parsed: encantis_compiler::ast::Module) -> Checked {
    checked_in_program(&resolve_path(file), Rc::new(parsed), &|path: &str| read_text(path))
}

fn meta(options: &Options, source: &str) -> i32 {
    let file_path = &options.input_file;
    let result = parse(source, &ParseOptions { file_path: Some(file_path.clone()), start_rule: None });

    if !result.errors.is_empty() {
        for error in &result.errors {
            let loc = offset_to_line_col(source, error.span.start);
            err(&format!("{file_path}:{}:{}: {}", loc.line, loc.column, error.short_message));
            err(&error.message);
        }
        return 1;
    }

    let Some(module) = result.module else {
        err("Error: Failed to parse module");
        return 1;
    };

    // Generate meta.json
    let src_path = format!("file://./{}", node_basename(file_path));
    let checked = checked(file_path, module);
    let meta_options = MetaOptions { src_path: Some(&src_path), check_result: Some(&checked.check), sources: checked.sources.as_ref() };
    let meta = match instances::cached(&checked.module, &checked.check, || build_meta(&checked.module, source, Some(&meta_options))) {
        Ok(meta) => meta,
        Err(message) => {
            // An exception nobody catches, in TypeScript
            err(&format!("error: {message}"));
            return 1;
        }
    };
    let mut json = String::new();
    stringify(&meta.to_json(), 0, &mut json);
    output(options, &json)
}

/// Node's `path.basename(path)`
fn node_basename(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        None => trimmed,
        Some(i) => &trimmed[i + 1..],
    }
}

struct FilePos {
    file: String,
    // 0-indexed, and as JavaScript computes them: line 0 of the command line
    // is line -1
    line: i64,
    col: i64,
}

/// `parseInt` of a run of digits
fn parse_digits(digits: &str) -> i64 {
    digits.parse::<i64>().unwrap_or_else(|_| digits.parse::<f64>().map_or(i64::MAX, |f| f as i64))
}

/// Parse file:line:col or file:line:name for query commands
/// file:line:col — exact position (1-indexed)
/// file:line:name — find symbol `name` on that line (LLM-friendly)
///
/// `Ok(None)` where the argument is not one, `Err` with the exit code where
/// the command ends here.
fn parse_file_pos(arg: &str) -> Result<Option<FilePos>, i32> {
    // /^(.+):(\d+):(.+)$/: `.` is no line terminator, and the file is as
    // long as it can be
    if arg.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
        return Ok(None);
    }
    let matched = arg.char_indices().rev().filter(|(i, c)| *c == ':' && *i > 0).find_map(|(i, _)| {
        let rest = &arg[i + 1..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let third = rest[digits..].strip_prefix(':')?;
        (digits > 0 && !third.is_empty()).then(|| (&arg[..i], &rest[..digits], third))
    });
    let Some((file, line, third)) = matched else { return Ok(None) };
    let line = parse_digits(line).saturating_sub(1);

    // If third part is all digits, it's a column number
    if third.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(Some(FilePos { file: file.to_string(), line, col: parse_digits(third).saturating_sub(1) }));
    }

    // Otherwise it's a symbol name — find it on the specified line
    let source = read_or_throw(file)?;
    let lines: Vec<&str> = source.split('\n').collect();
    let Some(index) = usize::try_from(line).ok().filter(|line| *line < lines.len()) else { return Ok(None) };
    // The first place on the line where the name is a whole word of code: not
    // part of a longer name (the n of func), and not in a comment or a string.
    // Places count UTF-16 code units, as a column does.
    let units: Vec<u16> = source.encode_utf16().collect();
    let line_text: Vec<u16> = lines[index].encode_utf16().collect();
    let line_start: usize = lines[..index].iter().map(|l| l.encode_utf16().count() + 1).sum();
    let name: Vec<u16> = third.encode_utf16().collect();
    let name_idx = (0..line_text.len())
        .filter(|at| line_text[*at..].starts_with(&name))
        .find(|at| whole_name(&line_text, *at, name.len()) && !in_comment_or_quote(&units, line_start + at));
    let Some(name_idx) = name_idx else {
        err(&format!("'{third}' not found on line {} of {file}", line + 1));
        return Err(1);
    };
    Ok(Some(FilePos { file: file.to_string(), line, col: name_idx as i64 }))
}

/// A `{ file, line, col }` of a place, 1-indexed
fn place(file: &str, p: Position) -> Map<String, Value> {
    let mut o = Map::new();
    o.insert("file".to_string(), json!(file));
    o.insert("line".to_string(), json!(p.line + 1));
    o.insert("col".to_string(), json!(p.col + 1));
    o
}

fn query(command: &str, options: &Options) -> i32 {
    let pos = match parse_file_pos(&options.input_file) {
        Ok(Some(pos)) => pos,
        Ok(None) => {
            err("Error: expected <file>:<line>:<col>");
            return 1;
        }
        Err(code) => return code,
    };
    let q_source = match read_or_throw(&pos.file) {
        Ok(source) => source,
        Err(code) => return code,
    };
    let q_result = parse(&q_source, &ParseOptions { file_path: Some(pos.file.clone()), start_rule: None });
    if let Some(error) = q_result.errors.first() {
        err(&error.message);
        return 1;
    }
    let Some(parsed) = q_result.module else {
        err("Error: Failed to parse module");
        return 1;
    };
    let checked = checked(&pos.file, parsed);
    let (module, check) = (&checked.module, &checked.check);
    let line_map = LineMap::new(&q_source);
    // A line the source does not have, or a place before its start: no
    // offset of the source (TypeScript: -1, or NaN), where nothing is
    let offset: Option<u64> = usize::try_from(pos.line)
        .ok()
        .and_then(|line| line_map.position_to_offset(Position { line, col: 0 }))
        .and_then(|start| u64::try_from((start as i64).saturating_add(pos.col)).ok());
    let file = &pos.file;
    let json_output = options.json_output;

    instances::cached(module, check, || match command {
        "definition" => {
            let Some(r) = offset.and_then(|offset| queries::goto_definition(&q_source, module, check, offset)) else {
                out("No definition found");
                return 1;
            };
            let def_pos = line_map.offset_to_position(r.location.offset);
            if json_output {
                let mut o = Map::new();
                o.insert("name".to_string(), json!(r.name));
                o.extend(place(file, def_pos));
                out(&Value::Object(o).to_string());
            } else {
                out(&format!("{file}:{}:{} {}", def_pos.line + 1, def_pos.col + 1, r.name));
            }
            0
        }
        "hover" => {
            let Some(r) = offset.and_then(|offset| queries::hover(&q_source, module, check, offset)) else {
                out("No info");
                return 1;
            };
            if json_output {
                out(&r.to_json().to_string());
            } else {
                out(&queries::hover_text(&r));
            }
            0
        }
        "references" => {
            let Some(r) = offset.and_then(|offset| queries::find_references(&q_source, module, check, offset)) else {
                out("No references found");
                return 1;
            };
            // Calls in other modules' instances that find the function by its
            // name here, in those modules' files
            let elsewhere: Vec<Map<String, Value>> = r
                .elsewhere
                .iter()
                .flatten()
                .map(|reference| {
                    let source = checked.sources.as_ref().and_then(|sources| sources.get(&reference.path));
                    let p = LineMap::new(source.map_or("", |s| s)).offset_to_position(reference.offset);
                    place(&relative_to_cwd(&reference.path), p)
                })
                .collect();
            if json_output {
                let mut locs: Vec<Value> = r.references.iter().map(|reference| Value::Object(place(file, line_map.offset_to_position(reference.offset)))).collect();
                locs.extend(elsewhere.into_iter().map(Value::Object));
                out(&Value::Array(locs).to_string());
            } else {
                for reference in &r.references {
                    let p = line_map.offset_to_position(reference.offset);
                    out(&format!("{file}:{}:{}", p.line + 1, p.col + 1));
                }
                for reference in &elsewhere {
                    out(&format!("{}:{}:{}", reference["file"].as_str().unwrap_or(""), reference["line"], reference["col"]));
                }
            }
            0
        }
        "signature" => {
            let Some(r) = offset.and_then(|offset| queries::signature_help(&q_source, module, check, offset)) else {
                out("No signature found");
                return 1;
            };
            if json_output {
                out(&r.to_json().to_string());
            } else {
                let params: Vec<String> = r.params.iter().map(|p| format!("{}: {}", p.name, p.ty)).collect();
                out(&format!("{}({}) -> {}", r.name, params.join(", "), r.return_type));
            }
            0
        }
        _ => {
            let Some(r) = offset.and_then(|offset| queries::rename(&q_source, module, check, offset)) else {
                out("No symbol found");
                return 1;
            };
            if let Some(refused) = r.refused.as_deref().filter(|refused| !refused.is_empty()) {
                err(refused);
                return 1;
            }
            if json_output {
                let locs: Vec<Value> = r
                    .locations
                    .iter()
                    .map(|loc| {
                        // A field's name (a struct's, a named result's): a shorthand there,
                        // `x:`, is written out so that its variable keeps its name
                        let mut o = place(file, line_map.offset_to_position(loc.offset));
                        o.insert("length".to_string(), json!(loc.length));
                        if loc.field {
                            o.insert("field".to_string(), json!(true));
                        }
                        Value::Object(o)
                    })
                    .collect();
                let mut o = Map::new();
                o.insert("oldName".to_string(), json!(r.old_name));
                o.insert("locations".to_string(), Value::Array(locs));
                out(&Value::Object(o).to_string());
            } else {
                out(&format!("{}: {} locations", r.old_name, r.locations.len()));
                for loc in &r.locations {
                    let p = line_map.offset_to_position(loc.offset);
                    out(&format!("  {file}:{}:{}", p.line + 1, p.col + 1));
                }
            }
            0
        }
    })
}

/// A symbol's line of `symbols`
fn symbol_line(file: &str, p: Position, s: &queries::SymbolInfo) -> String {
    let exp = if s.exported { " [exported]" } else { "" };
    let ty = if s.ty.is_empty() { String::new() } else { format!(": {}", s.ty) };
    format!("{file}:{}:{} {} {}{ty}{exp}", p.line + 1, p.col + 1, s.kind, s.name)
}

fn symbols(options: &Options) -> i32 {
    let target = &options.input_file;
    let json_output = options.json_output;

    if is_file(target) {
        // Single file: document symbols
        let s_source = match read_or_throw(target) {
            Ok(source) => source,
            Err(code) => return code,
        };
        let s_result = parse(&s_source, &ParseOptions { file_path: Some(target.clone()), start_rule: None });
        if let Some(error) = s_result.errors.first() {
            err(&error.message);
            return 1;
        }
        let Some(parsed) = s_result.module else {
            err("Error: Failed to parse module");
            return 1;
        };
        let checked = checked(target, parsed);
        let line_map = LineMap::new(&s_source);
        let syms = queries::document_symbols(&s_source, &checked.module, &checked.check);
        if json_output {
            let listed: Vec<Value> = syms
                .iter()
                .map(|s| {
                    let p = line_map.offset_to_position(s.offset);
                    let mut o = s.to_json();
                    if let Value::Object(o) = &mut o {
                        o.insert("filePath".to_string(), json!(target));
                        o.insert("line".to_string(), json!(p.line + 1));
                        o.insert("col".to_string(), json!(p.col + 1));
                    }
                    o
                })
                .collect();
            out(&Value::Array(listed).to_string());
        } else {
            for s in &syms {
                out(&symbol_line(target, line_map.offset_to_position(s.offset), s));
            }
        }
        return 0;
    }

    // Directory: workspace symbols
    let root = resolve_path(target);
    if let Err(e) = fs::read_dir(&root) {
        // readdir throws, and nobody catches it
        err(&format!("{}, open '{root}'", errno_text(&e)));
        return 1;
    }
    let syms = queries::workspace_symbols(&root, None, &|dir: &str| files_under(dir), &|path: &str| read_text(path));
    let mut listed: Vec<Value> = Vec::new();
    for s in &syms {
        let path = s.file_path.as_deref().unwrap_or("");
        let src = match read_or_throw(path) {
            Ok(source) => source,
            Err(code) => return code,
        };
        let p = LineMap::new(&src).offset_to_position(s.offset);
        if json_output {
            let mut o = s.to_json();
            if let Value::Object(o) = &mut o {
                o.insert("line".to_string(), json!(p.line + 1));
                o.insert("col".to_string(), json!(p.col + 1));
            }
            listed.push(o);
        } else {
            out(&symbol_line(path, p, s));
        }
    }
    if json_output {
        out(&Value::Array(listed).to_string());
    }
    0
}

/// Every entry under a directory, at any depth, as `readdir` with
/// `recursive` lists them: a link to a directory is not followed.
fn files_under(dir: &str) -> Vec<String> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else { return found };
    for entry in entries.flatten() {
        let path = entry.path().to_string_lossy().into_owned();
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            found.extend(files_under(&path));
        }
        found.push(path);
    }
    found
}

fn fmt(args: &[String], output_file: Option<&str>) -> i32 {
    let check_only = args.iter().any(|a| a == "--check");
    let files: Vec<&String> = args.iter().enumerate().skip(1).filter(|(k, a)| *a != "--check" && *a != "-o" && args[k - 1] != "-o").map(|(_, a)| a).collect();
    if files.is_empty() {
        err("Error: fmt requires at least one file");
        return 2;
    }
    // With -o, one file is formatted into the output (- for stdout) and is
    // itself left as it is
    if let (Some(output_file), false) = (output_file, check_only) {
        if files.len() != 1 {
            err("Error: fmt -o formats one file");
            return 2;
        }
        if !is_file(files[0]) {
            err(&format!("Error: File not found: {}", files[0]));
            return 2;
        }
        let formatted = match read_or_throw(files[0]) {
            Ok(source) => format_encantis(&source),
            Err(code) => return code,
        };
        if output_file == "-" {
            let mut stdout = std::io::stdout().lock();
            let _ = stdout.write_all(formatted.as_bytes());
            let _ = stdout.flush();
        } else if let Err(e) = fs::write(output_file, &formatted) {
            err(&format!("{}, open '{output_file}'", errno_text(&e)));
            return 1;
        }
        return 0;
    }

    let mut dirty = 0;
    for file in files {
        if !is_file(file) {
            err(&format!("Error: File not found: {file}"));
            return 2;
        }
        let source = match read_or_throw(file) {
            Ok(source) => source,
            Err(code) => return code,
        };
        let formatted = format_encantis(&source);
        if source != formatted {
            dirty += 1;
            if check_only {
                out(&format!("needs formatting: {file}"));
            } else {
                if let Err(e) = fs::write(file, &formatted) {
                    err(&format!("{}, open '{file}'", errno_text(&e)));
                    return 1;
                }
                out(&format!("formatted: {file}"));
            }
        }
    }
    if check_only && dirty > 0 {
        return 1;
    }
    0
}

/// A path as it is printed for the working directory: relative to it. Both
/// are taken with their symbolic links resolved, since the working directory
/// is (macOS's temporary directory /var is /private/var) and a path given on
/// the command line need not be: made relative to the other, one was named
/// by way of the root.
fn relative_to_cwd(path: &str) -> String {
    let real = |p: &str| fs::canonicalize(p).map(|real| real.to_string_lossy().into_owned()).unwrap_or_else(|_| resolve_path(p));
    relative(&real("."), &real(path))
}

/// Node's `path.posix.relative(from, to)`, of two absolute paths
fn relative(from: &str, to: &str) -> String {
    let (from, to) = (resolve("/", from), resolve("/", to));
    let from: Vec<&str> = from.split('/').filter(|p| !p.is_empty()).collect();
    let to: Vec<&str> = to.split('/').filter(|p| !p.is_empty()).collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<&str> = vec![".."; from.len() - common];
    parts.extend(&to[common..]);
    parts.join("/")
}

/// A program's WAT, for `compile`, `wasm` and `run`: loaded, checked and
/// written out, or the exit code after its errors are printed.
fn program_wat(entry_path: &str) -> Result<String, i32> {
    let load = load(entry_path, false);

    if !load.errors.is_empty() {
        print_load_errors(&load);
        return Err(1);
    }

    let check = check_program(&load, entry_path, false);

    if !check.errors.is_empty() {
        print_check_errors(&check, &load.modules);
        return Err(1);
    }

    or_nesting_error(program_to_wat(&load.modules, &check.results, entry_path, None), &load.modules, entry_path).ok_or(1)
}

fn compile(command: &str, options: &Options) -> i32 {
    let input_file = &options.input_file;
    let entry_path = resolve_path(input_file);
    let wat = match program_wat(&entry_path) {
        Ok(wat) => wat,
        Err(code) => return code,
    };

    if command != "wasm" {
        return output(options, &wat);
    }

    let unoptimized = match wat_to_wasm(&wat) {
        Ok(wasm) => wasm,
        Err(message) => {
            err(&format!("WAT error: {message}"));
            return 1;
        }
    };

    let mut buffer = unoptimized.clone();
    let mut optimized = false;
    if let Some(mode) = options.optimize_mode {
        let release = mode == OptimizeMode::Release;
        match optimize_wasm(&unoptimized, mode) {
            Ok(wasm) => {
                buffer = wasm;
                optimized = true;
                err(&format!(
                    "Optimized{}: {} → {} bytes ({})",
                    if release { " for release" } else { "" },
                    unoptimized.len(),
                    buffer.len(),
                    change(unoptimized.len(), buffer.len())
                ));
            }
            Err(e) => {
                if options.strict_opt {
                    err(&format!("Error: {e}"));
                    err(&format!("Nothing written: {} does not fall back to the unoptimized module", if release { "--release" } else { "--strict-opt" }));
                    return 1;
                }
                err(&format!("Warning: {e}; writing the unoptimized module (--strict-opt makes this an error)"));
            }
        }
    }

    let out_path = match &options.output_file {
        Some(path) => path.clone(),
        None => match input_file.strip_suffix(".ents") {
            Some(stem) => format!("{stem}.wasm"),
            None => input_file.clone(),
        },
    };
    if let Err(e) = fs::write(&out_path, &buffer) {
        err(&format!("Error: cannot write {out_path}: {e}"));
        return 1;
    }
    err(&format!("Wrote {} bytes to {out_path}", buffer.len()));

    if options.size_report {
        let gzip = gzip_size(&buffer);
        let brotli = brotli_size(&buffer);
        if options.json_output {
            let mut sizes = Map::new();
            sizes.insert("file".to_string(), json!(out_path));
            sizes.insert("unoptimized".to_string(), json!(unoptimized.len()));
            sizes.insert("optimized".to_string(), if optimized { json!(buffer.len()) } else { Value::Null });
            sizes.insert("gzip".to_string(), json!(gzip));
            sizes.insert("brotli".to_string(), json!(brotli));
            out(&Value::Object(sizes).to_string());
        } else {
            out(&format!("unoptimized  {}", unoptimized.len()));
            if optimized {
                out(&format!("optimized    {}  {}", buffer.len(), change(unoptimized.len(), buffer.len())));
            }
            out(&format!("gzip         {gzip}"));
            out(&format!("brotli       {brotli}"));
        }
    }
    0
}

#[cfg(not(feature = "run"))]
fn run(_options: &Options, _args: &[String]) -> i32 {
    err("encantis run: this encantis was built without a wasm engine");
    2
}

#[cfg(not(feature = "run"))]
fn test(_options: &Options, _args: &[String]) -> i32 {
    err("encantis test: this encantis was built without a wasm engine");
    2
}

/// The stack a module may use, of the command's thread (main.rs): the most
/// wasmtime gives without its fibers, four times its default.
#[cfg(feature = "run")]
const WASM_STACK: usize = 2 << 20;

#[cfg(feature = "run")]
fn run(options: &Options, args: &[String]) -> i32 {
    use crate::wasi::{Exit, WasiState};
    use wasmtime::{Instance, Module, Store, Trap};

    let input_file = &options.input_file;
    let buffer: Vec<u8> = if input_file.ends_with(".wasm") {
        match fs::read(resolve_path(input_file)) {
            Ok(bytes) => bytes,
            Err(e) => {
                err(&format!("Error: cannot read {input_file}: {e}"));
                return 1;
            }
        }
    } else {
        let wat = match program_wat(&resolve_path(input_file)) {
            Ok(wat) => wat,
            Err(code) => return code,
        };
        match wat_to_wasm(&wat) {
            Ok(wasm) => wasm,
            Err(message) => {
                err(&format!("WAT error: {message}"));
                return 1;
            }
        }
    };

    // WASI preview1 as node:wasi gave it: the arguments (the file first),
    // the environment, standard input and output, and no directory.
    let mut argv: Vec<String> = vec![input_file.clone()];
    argv.extend(args.iter().skip(2).cloned());

    let started = (|| -> Result<(), wasmtime::Error> {
        let engine = crate::test_host::engine_with_stack(Some(WASM_STACK))?;
        let module = Module::new(&engine, &buffer)?;
        let mut store = Store::new(&engine, WasiState::new(&argv));
        let imports = crate::wasi::imports(&mut store, &module)?;
        let instance = Instance::new(&mut store, &module, &imports)?;
        if instance.get_memory(&mut store, "memory").is_none() {
            return Err(wasmtime::Error::msg("instance.exports.memory must be a WebAssembly.Memory"));
        }
        let Some(start) = instance.get_func(&mut store, "_start") else {
            return Ok(());
        };
        let mut results = vec![wasmtime::Val::I32(0); start.ty(&store).results().len()];
        start.call(&mut store, &[], &mut results)
    })();

    let _ = std::io::stdout().flush();
    match started {
        Ok(()) => 0,
        Err(e) => {
            // proc_exit: the program's exit code is the command's
            if let Some(exit) = e.downcast_ref::<Exit>() {
                return exit.0;
            }
            match e.downcast_ref::<Trap>() {
                Some(trap) => err(&format!("RuntimeError: {trap}")),
                None => err(&format!("error: {e}")),
            }
            1
        }
    }
}

#[cfg(feature = "run")]
fn test(options: &Options, args: &[String]) -> i32 {
    use crate::test_host::{create_test_host, engine_with_stack, message_of, StandIn};
    use encantis_compiler::ast::Declaration;
    use encantis_compiler::codegen::program_to_wat_with_tests;
    use wasmtime::{Module, Val};

    // Expand directories to .ents files
    let mut test_file_args: Vec<String> = Vec::new();
    for arg in args.iter().skip(1).filter(|a| !a.starts_with('-')) {
        if is_file(arg) {
            test_file_args.push(arg.clone());
        } else {
            // Try as directory
            match ents_files_under(arg) {
                Some(found) => test_file_args.extend(found),
                None => test_file_args.push(arg.clone()), // let it fail naturally later
            }
        }
    }

    let engine = match engine_with_stack(Some(WASM_STACK)) {
        Ok(engine) => engine,
        Err(e) => {
            err(&format!("Error: the wasm engine did not start: {e}"));
            return 1;
        }
    };

    let mut total_passed = 0;
    let mut total_failed = 0;
    let mut all_results: Vec<Value> = Vec::new();
    let result = |file: &str, name: &str, pass: bool, error: Option<String>| {
        let mut entry = Map::new();
        entry.insert("file".to_string(), json!(file));
        entry.insert("name".to_string(), json!(name));
        entry.insert("pass".to_string(), json!(pass));
        if let Some(error) = error {
            entry.insert("error".to_string(), json!(error));
        }
        Value::Object(entry)
    };

    for test_file in &test_file_args {
        let entry_path = resolve_path(test_file);
        let load = load(&entry_path, true);
        if !load.errors.is_empty() {
            print_load_errors(&load);
            total_failed += 1;
            continue;
        }

        let check = check_program(&load, &entry_path, true);
        if !check.errors.is_empty() {
            print_check_errors(&check, &load.modules);
            total_failed += 1;
            continue;
        }

        // Check if this file has any test blocks before compiling
        let entry_mod = load.modules.get(&entry_path);
        let has_tests = entry_mod.is_some_and(|m| m.module.decls.iter().any(|d| matches!(d, Declaration::Test(_))));
        if !has_tests {
            continue;
        }

        let Some(program) = or_nesting_error(program_to_wat_with_tests(&load.modules, &check.results, &entry_path, None), &load.modules, &entry_path) else {
            total_failed += 1;
            continue;
        };
        if program.test_exports.is_empty() {
            continue;
        }

        let buffer = match wat_to_wasm(&program.wat) {
            Ok(wasm) => wasm,
            Err(message) => {
                err(&format!("{test_file}: WAT error: {message}"));
                total_failed += program.test_exports.len();
                continue;
            }
        };

        let source: &str = entry_mod.map_or("", |m| &m.source);
        let stand_ins: Vec<StandIn> = program.stand_ins.iter().map(|g| StandIn { module: g.module.clone(), name: g.name.clone() }).collect();
        // A module that does not start (its start function traps, as for a
        // host global that breaks its type's promise) runs none of its tests.
        let started = Module::new(&engine, &buffer).and_then(|module| {
            let mut host = create_test_host(&engine, &module, None, &stand_ins)?;
            let instance = host.instantiate(&module)?;
            Ok((host, instance))
        });
        let (mut host, instance) = match started {
            Ok(started) => started,
            Err(e) => {
                let message = format!("the module did not start: {}", message_of(&e));
                err(&format!("{test_file}: {message}"));
                total_failed += program.test_exports.len();
                for title in &program.test_titles {
                    all_results.push(result(test_file, title, false, Some(message.clone())));
                }
                continue;
            }
        };

        for (t, name) in program.test_exports.iter().enumerate() {
            let title = program.test_titles.get(t).map_or("undefined", String::as_str);
            host.store.data_mut().failed_offset = -1;
            let called = match instance.get_func(&mut host.store, name) {
                Some(func) => {
                    let mut results = vec![Val::I32(0); func.ty(&host.store).results().len()];
                    func.call(&mut host.store, &[], &mut results)
                }
                None => Err(wasmtime::Error::msg(format!("the module exports no function '{name}'"))),
            };
            match called {
                Ok(()) => {
                    total_passed += 1;
                    all_results.push(result(test_file, title, true, None));
                    out(&format!("  pass: {title}"));
                }
                Err(e) => {
                    total_failed += 1;
                    let mut detail = String::new();
                    let failed_offset = host.store.data().failed_offset;
                    if failed_offset >= 0 {
                        let loc = offset_to_line_col(source, failed_offset as u64);
                        let line = source.split('\n').nth(loc.line - 1).map_or("", |l| l.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}'));
                        detail = format!("\n         {test_file}:{}: {line}", loc.line);
                    }
                    all_results.push(result(test_file, title, false, Some(message_of(&e))));
                    out(&format!("  FAIL: {title}{detail}"));
                }
            }
        }
    }

    if total_passed + total_failed == 0 {
        out("No tests found");
    } else {
        out(&format!("\n{total_passed} passed, {total_failed} failed"));
    }
    if options.json_output {
        out(&json!({ "passed": total_passed, "failed": total_failed, "results": all_results }).to_string());
    }
    if total_failed > 0 {
        1
    } else {
        0
    }
}

/// The `.ents` files under a directory, at any depth, each by its absolute
/// path, in the order of their paths. `None` where the directory cannot be
/// read.
#[cfg(feature = "run")]
fn ents_files_under(dir: &str) -> Option<Vec<String>> {
    fn walk(dir: &std::path::Path, found: &mut Vec<String>) -> Option<()> {
        for entry in fs::read_dir(dir).ok()? {
            let Ok(entry) = entry else { continue };
            let path = entry.path();
            if entry.file_name().to_string_lossy().ends_with(".ents") {
                found.push(resolve_path(&path.to_string_lossy()));
            }
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                let _ = walk(&path, found);
            }
        }
        Some(())
    }
    let mut found = Vec::new();
    walk(std::path::Path::new(dir), &mut found)?;
    found.sort();
    Some(found)
}

struct DiagnosticNote {
    file: String,
    line: usize,
    col: usize,
    message: String,
}

struct CheckDiagnostic {
    file: String,
    line: usize,
    col: usize,
    message: String,
    // For an error inside an instance of a generic: the calls it was required from
    notes: Option<Vec<DiagnosticNote>>,
}

impl CheckDiagnostic {
    fn to_json(&self) -> Value {
        let mut d = Map::new();
        d.insert("file".to_string(), json!(self.file));
        d.insert("line".to_string(), json!(self.line));
        d.insert("col".to_string(), json!(self.col));
        d.insert("message".to_string(), json!(self.message));
        if let Some(notes) = &self.notes {
            let notes: Vec<Value> = notes.iter().map(|n| json!({ "file": n.file, "line": n.line, "col": n.col, "message": n.message })).collect();
            d.insert("notes".to_string(), Value::Array(notes));
        }
        Value::Object(d)
    }
}

/// The check errors of a program, each at its place in the module that has it.
fn check_diagnostics(check: &ProgramCheckResult, modules: &IndexMap<String, LoadedModule>) -> Vec<CheckDiagnostic> {
    let mut diagnostics = Vec::new();
    for (path, result) in &check.results {
        // A note can be in another module: the call there that asked for the
        // instance the error is in.
        let at = |offset: u64, file: &str| {
            let loc = offset_to_line_col(modules.get(file).map_or("", |m| &m.source), offset);
            (file.to_string(), loc.line, loc.column)
        };
        for error in &result.errors {
            let (file, line, col) = at(error.offset, path);
            let notes = error.notes.as_ref().map(|notes| {
                notes
                    .iter()
                    .map(|note| {
                        let (file, line, col) = at(note.offset, note.path.as_deref().unwrap_or(path));
                        DiagnosticNote { file, line, col, message: note.message.clone() }
                    })
                    .collect()
            });
            diagnostics.push(CheckDiagnostic { file, line, col, message: error.message.clone(), notes });
        }
    }
    diagnostics
}

/// What codegen wrote, or `None` where a function's code nests deeper than
/// wasm text tools read (reference 2.12): that error is printed as a check
/// error is, at the function. (Any other error of codegen is an uncaught
/// exception in TypeScript: here its message, and the same exit code.)
fn or_nesting_error<T>(written: Result<T, CodegenError>, modules: &IndexMap<String, LoadedModule>, entry_path: &str) -> Option<T> {
    match written {
        Ok(written) => Some(written),
        Err(CodegenError::NestingLimit(e)) => {
            let file = e.path.as_deref().unwrap_or(entry_path);
            let loc = offset_to_line_col(modules.get(file).map_or("", |m| &m.source), e.offset);
            err(&format!("{file}:{}:{}: {}", loc.line, loc.column, e.message));
            None
        }
        Err(CodegenError::Other(message)) => {
            err(&format!("error: {message}"));
            None
        }
    }
}

/// file:line:col: message, and under an error inside an instance of a generic
/// the calls that asked for the instance:
///   required from file:line:col
fn print_check_errors(check: &ProgramCheckResult, modules: &IndexMap<String, LoadedModule>) {
    for d in check_diagnostics(check, modules) {
        err(&format!("{}:{}:{}: {}", d.file, d.line, d.col, d.message));
        for note in d.notes.iter().flatten() {
            err(&format!("  {} {}:{}:{}", note.message, note.file, note.line, note.col));
        }
    }
}

/// How much a size changed, as a signed percentage: -45.8%, +0.8%.
fn change(before: usize, after: usize) -> String {
    let percent = ((after as f64 - before as f64) * 100.0) / before as f64;
    format!("{}{}%", if percent > 0.0 { "+" } else { "" }, to_fixed_1(percent))
}

/// JavaScript's `n.toFixed(1)`: a tie (0.25) is rounded away from zero,
/// where Rust rounds it to even.
fn to_fixed_1(n: f64) -> String {
    if !n.is_finite() {
        return if n.is_nan() { "NaN".to_string() } else if n > 0.0 { "Infinity".to_string() } else { "-Infinity".to_string() };
    }
    // A tie in the first decimal that a double holds exactly is a multiple
    // of 1/20 that is one of 1/4, odd
    let quarters = n * 4.0;
    if quarters.fract() == 0.0 && quarters.abs() < 1e15 && (quarters as i64) % 2 != 0 {
        let tenths = (n.abs() * 10.0).floor() as i64 + 1;
        return format!("{}{}.{}", if n < 0.0 { "-" } else { "" }, tenths / 10, tenths % 10);
    }
    format!("{n:.1}")
}

struct LineCol {
    line: usize,
    column: usize,
}

/// Convert an offset (in UTF-16 code units, as the compiler counts) to
/// line:column
fn offset_to_line_col(source: &str, offset: u64) -> LineCol {
    let mut line = 1;
    let mut column = 1;
    for (i, unit) in source.encode_utf16().enumerate() {
        if i as u64 >= offset {
            break;
        }
        if unit == u16::from(b'\n') {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    LineCol { line, column }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn change_is_javascripts() {
        assert_eq!(change(146, 158), "+8.2%");
        assert_eq!(change(146, 136), "-6.8%");
        assert_eq!(change(34, 34), "0.0%");
        // (0.25).toFixed(1) is "0.3", (-1.25).toFixed(1) is "-1.3"
        assert_eq!(to_fixed_1(0.25), "0.3");
        assert_eq!(to_fixed_1(-1.25), "-1.3");
        assert_eq!(to_fixed_1(0.75), "0.8");
        assert_eq!(to_fixed_1(0.35), "0.3");
        assert_eq!(to_fixed_1(-0.04), "-0.0");
        assert_eq!(change(400, 401), "+0.3%");
    }

    #[test]
    fn offsets_count_utf16_units() {
        let loc = offset_to_line_col("a\n\u{1F600}b", 4);
        assert_eq!((loc.line, loc.column), (2, 3));
    }
}
