//! The command: what the released `encantis` command does, for the commands
//! and flags that do not wait for more of the language. What it prints, and
//! where, and how it ends are the released command's
//! (docs/design/rust-compiler.md, "Commands", lists each and what differs).

use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use encantis_core::crosses::shared;
use encantis_core::diag::Severity;
use encantis_core::load::{path_from, Sources};
use encantis_core::places::Code;
use encantis_core::sema::{hir::Program, unchecked::Unchecked};
use encantis_core::syntax::ast::{Ast, Decl, DeclKind, StmtKind};
use encantis_core::wasm::{emit::emit, wat, Module};
use encantis_core::{compile_placed, compile_sources, syntax, Options};
use serde_json::json;

use crate::args::{edit_distance, Args};
use crate::clib::{self, Build, LibOptions};
use crate::functions::{compare, measure, sizes_of};
use crate::optimize::{binaryen_version, optimize_by_plan, Mode};
use crate::sizes::{brotli_size, change, gzip_size};
use crate::sourcemap::{self, function_names, with_source_map};
use crate::{COMMAND, VERSION};

/// The commands of the released command that this one does not have yet.
const WAITING: [&str; 8] = ["ast", "meta", "definition", "hover", "references", "symbols", "signature", "rename"];

fn usage() -> String {
    format!(
        "Encantis Compiler

Usage: {COMMAND} <command> [options]

Commands:
  check <file>                    Parse and check file for errors
  check <file> --unchecked        List the places where the program is taken at its word
  compile <file> [-o out]         Compile file to WAT
  wasm <file> [-o out] [-O]       Compile file to WASM binary (-O optimizes)
  wasm <file> --release [--size]  Compile to the smallest WASM binary, or fail
  wasm <file> --functions         List the bytes of each function of the module
  wasm <file> --compare <old.wasm>, --expect <old.wasm>
                                  List the functions that differ from another build's
  lib <file> [-o dir] [--checks auto|guard|bounds|none] [--debug]
                                  Compile the release build to a C library with wabt's wasm2c
                                  (installed separately)
  run [--check-host] <file> [args...]
                                  Compile and run with WASI (the args after the file are the program's)
  test <file|dir> [--only <name>]      Run inline tests, all of them or those of one name
  fmt <file...>                   Format source files in place
  fmt <file> -o <out|->           Write one file formatted to out (- for stdout)
  fmt --check <file...>           Check formatting without changing
  lsp                             Run the language server on stdin and stdout

Options:
  -o <file>       Output file (default: stdout; for a.ents, wasm writes a.wasm and lib
                  the directory a-lib, both next to the source)
  -O, --optimize  Optimize with binaryen (-Oz); if it can't, warn and write unoptimized
  --release       Optimize for size, harder than -O; if it can't, exit 1, write nothing
  --strict-opt    With -O: if it can't optimize, exit 1 and write nothing
  --check-host    With compile, wasm, lib, run and test: check that every value the host
                  gives is of its type, and trap where it isn't: a u8 above 255, a bool
                  not 0 or 1, a u32#N at N or above, an enum's tag no variant has. Off,
                  the host is trusted
  --size          With wasm: print unoptimized, optimized, gzip and brotli sizes;
                  without -o, only measure and write no file
  --functions     With wasm: print the bytes of each function of the module, by its
                  name in the source, largest first, then those of its data, imports,
                  exports and the rest, which add up to the file. A function binaryen
                  inlined is counted in its callers. Without -o, write no file
  --compare <old.wasm>
                  With wasm: print the functions whose bytes are not those they are in
                  another build, each with its bytes before and after, those only in
                  one of the two, and the totals. Functions are matched by name; a
                  build has names if it was made with --source-map, and one without
                  is matched by its exports, its bytes and their order. Without -o,
                  write no file
  --expect <old.wasm>
                  With wasm: --compare, and exit 1 unless the module is the same bytes
  --source-map    With wasm: also write a source map next to the module (a.wasm.map for
                  a.wasm), for a browser's DevTools to show, step through and break in the
                  .ents source. The code is the same as without it, in every mode; the
                  module also gets its functions' names and the map's address
  --unchecked     With check: list each place of the program that nothing checks, in any
                  build: an index of a many-pointer, a length stated for a slice, a
                  pointer made from a number or to another type, and a cast to a range
  --json          Output as JSON (for check, --unchecked, test, --size, --functions,
                  --compare and --expect)
  --checks <mode> With lib: how memory accesses are checked (default auto: guard pages
                  on 64-bit, else bounds checks; none checks no load or store)
  --only <name>   With test: run only the test of this name, as the report prints it, or the
                  tests of the group of this name ('rectangles > one row', 'rectangles')
  --test-proofs   With test: also test, where the program runs, what the compiler proved
                  and wrote no check for: that an index is in range, that a value is of
                  its type. A test that fails with 'wrong proof' found a bug of the compiler
  --name <name>   With lib: the module's C name (default: the file's name)
  --debug         With lib: translate the unoptimized module, not the release build
  --wasm2c <path>, --wasm2c-runtime <dir>
                  With lib: wasm2c and its runtime (default: wasm2c on PATH, and its runtime beside it)
  --help          Show this help
  --version       Show the compiler version and the binaryen it optimizes with

Not in this compiler yet: {}; -s
",
        WAITING.join(", ")
    )
}

fn version() -> String {
    match binaryen_version() {
        Some(binaryen) => format!("{COMMAND} {VERSION} (binaryen {binaryen})"),
        None => format!("{COMMAND} {VERSION} (built without binaryen)"),
    }
}

/// An error that ends the command: the sentence, and the status 1.
fn fail(message: impl AsRef<str>) -> ExitCode {
    eprintln!("Error: {}", message.as_ref());
    ExitCode::FAILURE
}

fn not_yet(what: &str) -> ExitCode {
    fail(format!("{what} is not supported by the new compiler yet"))
}

/// Runs the command of the arguments after the program's name.
pub fn main(args: Vec<String>) -> ExitCode {
    if matches!(args.first().map(String::as_str), Some("--version" | "version")) {
        println!("{}", version());
        return ExitCode::SUCCESS;
    }
    let none = args.is_empty();
    let mut args = match crate::args::parse(args) {
        Ok(args) => args,
        Err(message) => return fail(message),
    };
    // For run, a --help after the file is the program's, as all that follows it is
    if none || args.command == "--help" || args.help {
        print!("{}", usage());
        println!();
        return ExitCode::SUCCESS;
    }
    let command = args.command.clone();
    if WAITING.contains(&command.as_str()) {
        return not_yet(&command);
    }
    if command == "lsp" {
        return crate::lsp::serve();
    }
    if !args.only.is_empty() && command != "test" {
        return fail("--only is for test");
    }
    if args.unchecked && command != "check" {
        return fail("--unchecked is for check");
    }
    // --strict-opt is a request to optimize; a release build is always strict.
    if args.strict_opt {
        args.optimize.get_or_insert(Mode::Optimize);
    }
    // lib translates the release build, unless told otherwise.
    if args.debug {
        if command != "lib" {
            return fail("--debug is for lib (the other commands do not optimize unless asked)");
        }
        if args.optimize.is_some() {
            return fail("--debug translates the unoptimized module: it does not go with -O, --release or --strict-opt");
        }
    } else if command == "lib" {
        args.optimize.get_or_insert(Mode::Release);
    }
    if args.optimize == Some(Mode::Release) {
        args.strict_opt = true;
    }
    if let Some(flag) = args.waits {
        return not_yet(flag);
    }
    let reports = reports(&args);
    if let Some(flag) = reports.iter().find(|flag| **flag != "--size" && command != "wasm") {
        return fail(format!("{flag} is for wasm"));
    }
    // A map belongs to a .wasm file, and is written next to it
    if args.source_map {
        let why = match (&args.output, reports.first()) {
            _ if command != "wasm" => Some(format!("{command} writes no .wasm file: --source-map is for wasm")),
            (Some(path), _) if path == "-" || path == "/dev/stdout" => {
                Some("--source-map writes a file next to the module: give -o a file, not stdout".to_string())
            }
            (None, Some(report)) => Some(format!("{report} without -o writes no module for --source-map to map: give -o a file")),
            _ => None,
        };
        if let Some(why) = why {
            return fail(why);
        }
    }
    let Some(input) = args.input.clone() else {
        eprintln!("Error: Missing file argument");
        print!("{}", usage());
        println!();
        return ExitCode::FAILURE;
    };
    match command.as_str() {
        "check" => check(&input, &args),
        "compile" | "wasm" | "lib" => build(&input, &args),
        "run" => run(&input, &args),
        "test" => test(&args),
        "fmt" => fmt(&args),
        _ => {
            if let Err(ended) = is_there(&input) {
                return ended;
            }
            eprintln!("Error: Unknown command: {command}");
            print!("{}", usage());
            println!();
            ExitCode::FAILURE
        }
    }
}

/// The flags given that print something about the module: without -o, the
/// module is only measured then, and no file is written.
fn reports(args: &Args) -> Vec<&'static str> {
    let flags = [args.size.then_some("--size"), args.functions.then_some("--functions"), args.other.as_ref().map(|(flag, _)| *flag)];
    flags.into_iter().flatten().collect()
}

/// A path made whole from the directory the command runs in, as text: the
/// released command names a file so in what it says of it.
fn resolve(path: &str) -> String {
    let whole = if Path::new(path).is_absolute() {
        path.to_string()
    } else {
        let here = std::env::current_dir().map(|dir| dir.to_string_lossy().into_owned()).unwrap_or_default();
        format!("{here}/{path}")
    };
    if cfg!(windows) {
        return std::path::absolute(path).map(|p| p.to_string_lossy().into_owned()).unwrap_or(whole);
    }
    clib::join(&[&whole])
}

/// That there is such a file, or the error that there is none.
fn is_there(input: &str) -> Result<(), ExitCode> {
    match Path::new(input).is_file() {
        true => Ok(()),
        false => Err(fail(format!("File not found: {input}"))),
    }
}

/// What is said of a program: the file, the line and column in it where the
/// files could all be read, and the message.
struct Said {
    file: String,
    place: Option<(u32, u32)>,
    message: String,
    /// Of an error in an instance of a generic, the calls it was required
    /// from: the file, the line and the column of each
    from: Vec<(String, (u32, u32))>,
}

impl Said {
    /// As a line of the report, with what the message begins with, and a
    /// line for each call that it was required from.
    fn print(&self, kind: &str) {
        match self.place {
            Some((line, col)) => eprintln!("{}:{line}:{col}: {kind}{}", self.file, self.message),
            None => eprintln!("{}: {kind}{}", self.file, self.message),
        }
        for (file, (line, col)) in &self.from {
            eprintln!("  required from {file}:{line}:{col}");
        }
    }

    fn json(&self) -> serde_json::Value {
        let mut said = match self.place {
            Some((line, col)) => json!({ "file": self.file, "line": line, "col": col, "message": self.message }),
            None => json!({ "file": self.file, "message": self.message }),
        };
        if !self.from.is_empty() {
            let call =
                |(file, (line, col)): &(String, (u32, u32))| json!({ "file": file, "line": line, "col": col, "message": "required from" });
            said["notes"] = self.from.iter().map(call).collect();
        }
        said
    }
}

/// A program that has a module.
struct Built {
    sources: Sources,
    module: Module,
    program: Program,
    /// (`compile_placed`, where they are asked for)
    places: Vec<Code>,
    /// Its warnings: those of a file in the order of its text, after those of
    /// the files it imports
    warnings: Vec<Said>,
    /// Where it is taken at its word
    unchecked: Vec<(u32, Unchecked)>,
}

/// What the compiler makes of the program of an entry. Or what is wrong with
/// its files; and where they can all be read its errors, and what the new
/// compiler does not support yet, in the order found.
fn checked(entry: &str, options: Options, placed: bool) -> Result<Built, Vec<Said>> {
    let sources = crate::program::load(&resolve(entry), options.tests || options.test_proofs).map_err(|errors| {
        errors.into_iter().map(|e| Said { file: e.path, place: None, message: e.message, from: Vec::new() }).collect::<Vec<_>>()
    })?;
    let (compiled, places) = match placed {
        true => compile_placed(&sources, options),
        false => (compile_sources(&sources, options), Vec::new()),
    };
    let said = |warnings: bool| -> Vec<Said> {
        let found = compiled.diagnostics.iter().filter(|d| (d.severity == Severity::Warning) == warnings);
        let place = |at: u32| (sources.files[sources.file_at(at)].path.clone(), sources.line_col(at));
        let found = found.map(|d| {
            let (file, at) = place(d.span.start);
            let from = d.required_from.iter().map(|&at| place(at)).collect();
            Said { file, place: Some(at), message: d.message.clone(), from }
        });
        found.collect()
    };
    let (errors, warnings) = (said(false), said(true));
    match compiled.module {
        Some(module) if errors.is_empty() => {
            Ok(Built { sources, module, program: compiled.program, places, warnings, unchecked: compiled.unchecked })
        }
        _ => Err(errors),
    }
}

/// The program of an entry, with its errors or its warnings printed to
/// standard error: `file:line:col: message`. Warnings never fail the
/// command, and are left out where there are errors.
fn built(entry: &str, options: Options, placed: bool) -> Result<Built, ExitCode> {
    match checked(entry, options, placed) {
        Ok(built) => {
            built.warnings.iter().for_each(|said| said.print("warning: "));
            Ok(built)
        }
        Err(errors) => {
            errors.iter().for_each(|said| said.print(""));
            Err(ExitCode::FAILURE)
        }
    }
}

/// A whole path as it is from the directory the command runs in. One on
/// another drive stays whole.
fn relative(path: &str) -> String {
    let here = resolve(".");
    let (from, to): (Vec<_>, Vec<_>) = (Path::new(&here).components().collect(), Path::new(path).components().collect());
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    if shared == 0 {
        return path.to_string();
    }
    let up = from[shared..].iter().map(|_| Component::ParentDir);
    up.chain(to[shared..].iter().copied()).collect::<PathBuf>().to_string_lossy().into_owned()
}

fn check(input: &str, args: &Args) -> ExitCode {
    if let Err(ended) = is_there(input) {
        return ended;
    }
    let all = |said: &[Said]| said.iter().map(Said::json).collect::<Vec<_>>();
    // (what a program is taken at its word for is the program's, without its
    // tests)
    let built = match checked(input, Options { tests: !args.unchecked, ..Options::default() }, false) {
        Ok(built) => built,
        Err(errors) => {
            if args.json {
                println!("{}", json!(all(&errors)));
            } else {
                errors.iter().for_each(|said| said.print(""));
            }
            return ExitCode::FAILURE;
        }
    };
    if args.unchecked {
        list_unchecked(&built, args.json);
        return ExitCode::SUCCESS;
    }
    let (modules, declarations) = (built.sources.files.len(), built.sources.ast.decls.len());
    if args.json {
        println!("{}", json!({ "ok": true, "modules": modules, "declarations": declarations, "warnings": all(&built.warnings) }));
    } else {
        built.warnings.iter().for_each(|said| said.print("warning: "));
        println!("OK: {declarations} declarations across {modules} module{}", if modules > 1 { "s" } else { "" });
    }
    ExitCode::SUCCESS
}

/// Where a program is taken at its word: in the entry, and then in the files
/// it imports, each after those it imports itself.
fn list_unchecked(built: &Built, as_json: bool) {
    let Built { sources, unchecked, .. } = built;
    let (mut listed, mut files) = (Vec::new(), 0);
    for file in std::iter::once(0).chain(sources.in_order(false).into_iter().filter(|file| *file != 0)) {
        let before = listed.len();
        listed.extend(unchecked.iter().filter(|(at, _)| sources.file_at(*at) == file).map(|(at, what)| {
            let (line, col) = sources.line_col(*at);
            (sources.files[file].path.as_str(), line, col, what.text(), sources.line_text(*at).trim())
        }));
        files += usize::from(listed.len() > before);
    }
    if as_json {
        let place = |(file, line, col, what, text): &(&str, u32, u32, &str, &str)| json!({ "file": file, "line": line, "col": col, "what": what, "text": text });
        println!("{}", json!(listed.iter().map(place).collect::<Vec<_>>()));
        return;
    }
    for (file, line, col, what, text) in &listed {
        println!("{}:{line}:{col}: {what}: {text}", relative(file));
    }
    let s = |n: usize| if n > 1 { "s" } else { "" };
    match listed.len() {
        0 => println!("Nothing is unchecked"),
        n => println!("{n} unchecked place{} in {files} file{}", s(n), s(files)),
    }
}

/// Writes a file the user asked for, in a directory that is made where there
/// is none, or says why not.
fn write(path: &str, content: &[u8]) -> Result<(), ExitCode> {
    put(path, content).map_err(|e| fail(format!("couldn't write {path}: {e}")))
}

fn put(path: &str, content: &[u8]) -> std::io::Result<()> {
    Path::new(path).parent().map_or(Ok(()), std::fs::create_dir_all)?;
    std::fs::write(path, content)
}

/// Whether two paths lead to one file, by a link too. One that leads to none
/// is no other's.
fn is_one_file(a: &str, b: &str) -> bool {
    which(a).is_some_and(|a| which(b) == Some(a))
}

/// The disk a file is on and its number there, which every path to it has.
#[cfg(not(windows))]
fn which(path: &str) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).map(|file| (file.dev(), file.ino())).ok()
}

#[cfg(windows)]
fn which(path: &str) -> Option<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION};
    let file = std::fs::File::open(path).ok()?;
    let mut is = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `file` is open until the function ends, and `is` is this
    // function's own, of the type that the call writes.
    let read = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut is) };
    let number = (u64::from(is.nFileIndexHigh) << 32) | u64::from(is.nFileIndexLow);
    (read != 0).then(|| (is.dwVolumeSerialNumber.into(), number))
}

/// A file's name with `.ents` replaced by an ending, which is added where
/// the name has no `.ents`: the source is never what is written.
fn beside(input: &str, ending: &str) -> String {
    format!("{}{ending}", input.strip_suffix(".ents").unwrap_or(input))
}

/// `compile`, `wasm` and `lib`: the program's text, its binary module, and
/// the C library of that module.
fn build(input: &str, args: &Args) -> ExitCode {
    let command = args.command.as_str();
    // lib needs wasm2c: find it before the program is compiled, so that a
    // missing one is told at once.
    let wasm2c = match command {
        "lib" => match clib::find_wasm2c(args.wasm2c.as_deref(), args.wasm2c_runtime.as_deref()) {
            Ok(wasm2c) => Some(wasm2c),
            Err(e) => return fail(e.to_string()),
        },
        _ => None,
    };
    if let Err(ended) = is_there(input) {
        return ended;
    }
    // The build to compare with is read before anything is written: -o may
    // name the same file. It is read once, as it may be a pipe
    // (`--expect <(git show HEAD:game.wasm)`).
    let old = match &args.other {
        Some((flag, file)) => match std::fs::read(file) {
            Ok(bytes) => bytes,
            Err(_) if !Path::new(file).exists() => return fail(format!("{flag}: File not found: {file}")),
            Err(_) if Path::new(file).is_dir() => return fail(format!("{flag}: {file} is a directory, not a wasm module")),
            Err(e) => return fail(format!("{flag}: couldn't read {file}: {e}")),
        },
        None => Vec::new(),
    };
    let old = match &args.other {
        Some((flag, file)) => match measure(&old, None) {
            Ok(measured) => Some((file, measured)),
            Err(why) => return fail(format!("{flag}: {file} is not a wasm module: {why}")),
        },
        None => None,
    };
    // (ENTS_TESTS: the test build, to read what a test compiles to, and with
    // `proofs` the one that tests its proofs. This command's own, for the
    // work on the compiler.)
    let shown = std::env::var_os("ENTS_TESTS");
    let test_proofs = shown.as_ref().is_some_and(|which| which == "proofs");
    // (what a module's functions are called is also known by where their
    // code is from: binaryen has only their numbers)
    let placed = args.source_map || args.functions || args.other.is_some();
    let options = Options { tests: shown.is_some(), test_proofs, check_host: args.check_host, ..Options::default() };
    let Built { sources, module, program, places, .. } = match built(input, options, placed) {
        Ok(built) => built,
        Err(ended) => return ended,
    };
    if command == "compile" {
        let text = wat::print(&module);
        return match &args.output {
            Some(path) => write(path, text.as_bytes()).map_or_else(|ended| ended, |_| ExitCode::SUCCESS),
            None => {
                println!("{text}");
                ExitCode::SUCCESS
            }
        };
    }

    let unoptimized = emit(&module);
    let mut wasm = unoptimized.clone();
    let mut optimized = None;
    let mut plan = None;
    // A report without -o writes nothing, and only measures the module
    let reports = reports(args);
    let measured = command == "wasm" && !reports.is_empty() && args.output.is_none();
    if let Some(mode) = args.optimize {
        match optimize_by_plan(&unoptimized, mode) {
            Ok((made, by)) => {
                let how = if mode == Mode::Release { " for release" } else { "" };
                eprintln!("Optimized{how}: {} → {} bytes ({})", unoptimized.len(), made.len(), change(unoptimized.len(), made.len()));
                wasm = made;
                plan = by;
                optimized = Some(mode);
            }
            Err(e) if args.strict_opt => {
                eprintln!("Error: {e}");
                let flag = if mode == Mode::Release { "--release" } else { "--strict-opt" };
                eprintln!("Nothing written: {flag} does not fall back to the unoptimized module");
                return ExitCode::FAILURE;
            }
            Err(e) => {
                let doing = if measured { "measuring" } else { "writing" };
                eprintln!("Warning: {e}; {doing} the unoptimized module (--strict-opt makes this an error)");
            }
        }
    }

    if let Some(wasm2c) = wasm2c {
        let file = input.rsplit(['/', '\\']).next().unwrap_or(input);
        let name = clib::lib_name(args.name.as_deref().unwrap_or(file.strip_suffix(".ents").unwrap_or(file)));
        let out_dir = args.output.clone().unwrap_or_else(|| beside(input, "-lib"));
        // (-O that could not optimize translated the unoptimized module)
        let build = match optimized {
            Some(Mode::Release) => Build::Release,
            Some(Mode::Optimize) => Build::Optimize,
            None => Build::Debug,
        };
        let lib = LibOptions {
            name: &name,
            out_dir: &out_dir,
            checks: args.checks,
            wasm2c: &wasm2c,
            version: VERSION,
            build,
            shared: &shared(&program),
            check_host: args.check_host,
        };
        let written = clib::write_lib(&wasm, &lib).and_then(|files| Ok((files, lib.sources_written()?)));
        return match written {
            Ok((files, sources)) => {
                eprintln!("Wrote {} files to {out_dir} (C name {name}, checks {}): {}", files.len(), args.checks.name(), files.join(", "));
                let readme = clib::join(&[&out_dir, "README.md"]);
                eprintln!("Compile {} with the program; {readme} says how to call it", sources.join(" "));
                ExitCode::SUCCESS
            }
            Err(e) => fail(e.to_string()),
        };
    }

    let out_path = match &args.output {
        Some(path) => Some(path.clone()),
        None if measured => None,
        None => Some(beside(input, ".wasm")),
    };
    let build = sourcemap::Build { sources: &sources, module: &module, places: &places, unoptimized: &unoptimized, wasm: &wasm, plan };
    let mut mapped = None;
    if let Some(path) = &out_path {
        mapped = match write_mapped(&build, path, args.source_map, old.as_ref().map(|(file, _)| file.as_str())) {
            Ok(mapped) => mapped,
            Err(ended) => return ended,
        };
        match &mapped {
            Some(mapped) => eprintln!(
                "Wrote {} bytes to {path} ({} of them function names and the map's address), and its source map to {path}.map",
                mapped.len(),
                mapped.len() - wasm.len()
            ),
            None => eprintln!("Wrote {} bytes to {path}", wasm.len()),
        }
    }

    // What is said of the module, as text one report after the other, or as
    // one JSON object
    let mut said = serde_json::Map::new();
    let mut text = Vec::new();
    if let Some(path) = &out_path {
        said.insert("file".to_string(), json!(path));
    }
    if args.size {
        let (gzip, brotli) = (gzip_size(&wasm), brotli_size(&wasm));
        said.insert("unoptimized".to_string(), json!(unoptimized.len()));
        said.insert("optimized".to_string(), json!(optimized.map(|_| wasm.len())));
        said.insert("gzip".to_string(), json!(gzip));
        said.insert("brotli".to_string(), json!(brotli));
        let mut lines = vec![format!("unoptimized  {}", unoptimized.len())];
        if optimized.is_some() {
            lines.push(format!("optimized    {}  {}", wasm.len(), change(unoptimized.len(), wasm.len())));
        }
        lines.push(format!("gzip         {gzip}"));
        lines.push(format!("brotli       {brotli}"));
        // (what is written, where it is more than was measured)
        if let Some(mapped) = &mapped {
            said.insert("mapped".to_string(), json!(mapped.len()));
            lines.push(format!(
                "mapped       {}  written, with function names and the map's address; the sizes above are without them",
                mapped.len()
            ));
        }
        text.push(lines.join("\n"));
    }
    let mut differs = None;
    if args.functions || old.is_some() {
        // The functions of the module as it is written, by the names they
        // have in the source: a module with a map has them in it
        let names = match &mapped {
            Some(_) => None,
            None => function_names(&build)
                .map_err(|why| eprintln!("Warning: the functions are listed by their numbers, as their names couldn't be found: {why}"))
                .ok(),
        };
        let module = match measure(mapped.as_deref().unwrap_or(&wasm), names.as_deref()) {
            Ok(module) => module,
            Err(why) => return fail(format!("the module couldn't be measured: {why}")),
        };
        if args.functions {
            let sizes = sizes_of(&module);
            said.extend(sizes.json());
            text.push(sizes.text());
        }
        if let Some((file, old)) = &old {
            let comparison = compare(old, &module);
            said.insert("compare".to_string(), comparison.json(file));
            text.push(comparison.text(file));
            differs = (!comparison.same).then_some(file);
        }
    }
    if !reports.is_empty() {
        println!("{}", if args.json { serde_json::Value::Object(said).to_string() } else { text.join("\n\n") });
    }
    match (differs, &args.other) {
        (Some(file), Some(("--expect", _))) => fail(format!("the module is not the bytes of {file}")),
        _ => ExitCode::SUCCESS,
    }
}

/// Writes the module, and with it its source map where one is asked for:
/// what is written of it then. The module is the build without a map, so it
/// is written also where no map can be, without the map's address. `old` is
/// the build that it is compared with.
fn write_mapped(build: &sourcemap::Build, path: &str, asked: bool, old: Option<&str>) -> Result<Option<Vec<u8>>, ExitCode> {
    const REPORT: &str = "Please report this, with the program if you can: https://github.com/creationix/encantis/issues";
    if !asked {
        return write(path, build.wasm).map(|()| None);
    }
    let map_path = format!("{path}.map");
    let mapped = with_source_map(build, &resolve(path));
    write(path, mapped.as_ref().map_or(build.wasm, |mapped| &mapped.wasm))?;
    // (nobody names the map's file: what was read is not written over, and
    // not taken away, and nor is the module. It is there now, with its
    // folder, so a link that leads to it leads somewhere)
    let kept = build.sources.files.iter().map(|file| file.path.as_str()).chain(old).chain([path]);
    if let Some(file) = kept.into_iter().find(|file| is_one_file(file, &map_path)) {
        eprintln!("Warning: couldn't write the source map, and the module is written without one: {map_path} is {file}");
        return write(path, build.wasm).map(|()| None);
    }
    match &mapped {
        Ok(mapped) if mapped.partial.is_empty() => {}
        Ok(mapped) => eprintln!(
            "Warning: the source map leaves out code of {}, which couldn't be matched with its source. {REPORT}",
            mapped.partial.join(", ")
        ),
        Err(why) => eprintln!("Warning: no source map could be made, and the module is written without one: {why}. {REPORT}"),
    }
    let Ok(mapped) = mapped else {
        // (an older build's map is not this module's)
        let _ = std::fs::remove_file(&map_path);
        return Ok(None);
    };
    match put(&map_path, mapped.map.as_bytes()) {
        Ok(()) => Ok(Some(mapped.wasm)),
        Err(e) => {
            eprintln!("Warning: couldn't write the source map, and the module is written without one: {e}");
            let _ = std::fs::remove_file(&map_path);
            write(path, build.wasm).map(|()| None)
        }
    }
}

/// `run`: a WASI program, compiled or taken as the `.wasm` it is, run with
/// the arguments after the file as its own.
fn run(input: &str, args: &Args) -> ExitCode {
    let bytes = if input.ends_with(".wasm") {
        if args.check_host {
            fail("--check-host is for a module built from .ents, not a .wasm");
            return ExitCode::from(2);
        }
        if !Path::new(input).is_file() {
            return fail(format!("File not found: {input}"));
        }
        match std::fs::read(input) {
            Ok(bytes) => bytes,
            Err(e) => return fail(format!("couldn't read {input}: {e}")),
        }
    } else {
        let options = Options { check_host: args.check_host, ..Options::default() };
        match is_there(input).and_then(|()| built(input, options, false)) {
            Ok(built) => emit(&built.module),
            Err(ended) => return ended,
        }
    };
    let own: Vec<String> = std::iter::once(input.to_string()).chain(args.rest.iter().cloned()).collect();
    match crate::wasi::run(&bytes, input, &own) {
        Ok(status) => ExitCode::from(status as u8),
        Err(message) => fail(message),
    }
}

/// `fmt`: each file formatted in place, or with `--check` named where it
/// would change, and with `-o` one file's text written somewhere else.
fn fmt(args: &Args) -> ExitCode {
    let aside = args.output.as_deref().filter(|_| !args.check);
    if aside.is_some() && args.files.len() != 1 {
        fail("fmt -o formats one file");
        return ExitCode::from(2);
    }
    let mut found = false;
    for file in &args.files {
        if !Path::new(file).is_file() {
            fail(format!("File not found: {file}"));
            return ExitCode::from(2);
        }
        let source = match std::fs::read(file).map(String::from_utf8) {
            Ok(Ok(source)) => source,
            // (what it cannot read it cannot write back)
            Ok(Err(_)) => return fail(format!("{file} is not UTF-8 text")),
            Err(e) => return fail(format!("couldn't read {file}: {e}")),
        };
        let formatted = syntax::format::format(&source);
        let written = match aside {
            Some("-") => {
                print!("{formatted}");
                Ok(())
            }
            Some(out) => write(out, formatted.as_bytes()),
            // (a byte order mark alone is no reason to write a file)
            None if source.strip_prefix('\u{feff}').unwrap_or(&source) == formatted => Ok(()),
            None => {
                found = true;
                let written = if args.check { Ok(()) } else { write(file, formatted.as_bytes()) };
                written.map(|()| println!("{}: {file}", if args.check { "needs formatting" } else { "formatted" }))
            }
        };
        if let Err(ended) = written {
            return ended;
        }
    }
    if found && args.check {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

/// The names of a module's tests as the report prints them, a group's name
/// before its tests' (`rectangles > one row`), in the order they run.
fn titles(ast: &Ast) -> Vec<String> {
    fn walk(ast: &Ast, decl: &Decl, group: &str, out: &mut Vec<String>) {
        let DeclKind::Test(test) = &decl.kind else { return };
        let written = String::from_utf8_lossy(&test.name.bytes);
        let title = if group.is_empty() { written.into_owned() } else { format!("{group} > {written}") };
        let nested: Vec<&Decl> = test
            .items
            .iter()
            .filter_map(|&item| match &ast.stmt(item).kind {
                StmtKind::Item(inner) if matches!(inner.kind, DeclKind::Test(_)) => Some(&**inner),
                _ => None,
            })
            .collect();
        if nested.is_empty() {
            out.push(title);
            return;
        }
        for inner in nested {
            walk(ast, inner, &title, out);
        }
    }
    let mut out = Vec::new();
    for decl in &ast.decls {
        walk(ast, decl, "", &mut out);
    }
    out
}

/// Whether the test of a title is the one a name is given for, or in the
/// group it is given for.
fn is_named(title: &str, name: &str) -> bool {
    title == name || title.strip_prefix(name).is_some_and(|rest| rest.starts_with(" > "))
}

/// The tests and groups with a name near one there is none of, nearest
/// first.
fn near_titles(name: &str, titles: &[String]) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for title in titles {
        let parts: Vec<&str> = title.split(" > ").collect();
        for i in 1..=parts.len() {
            let group = parts[..i].join(" > ");
            if !all.contains(&group) {
                all.push(group);
            }
        }
    }
    let asked = name.to_lowercase();
    let far = |title: &str| -> usize {
        let whole = title.to_lowercase();
        if !asked.is_empty() && whole.contains(&asked) {
            return 0;
        }
        let last = whole.rsplit(" > ").next().unwrap_or(&whole);
        edit_distance(&asked, &whole).min(edit_distance(&asked, last))
    };
    let limit = (asked.encode_utf16().count() as f64 / 3.0).max(2.0);
    let mut near: Vec<(usize, String)> =
        all.into_iter().map(|title| (far(&title), title)).filter(|(far, _)| *far as f64 <= limit).collect();
    near.sort_by_key(|(far, _)| *far);
    near.into_iter().take(5).map(|(_, title)| title).collect()
}

/// Every `.ents` file under a directory, each by its whole path: a
/// directory's own files by name, then those of its directories.
fn files_under(dir: &Path, out: &mut Vec<String>) -> std::io::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    let (dirs, files): (Vec<_>, Vec<_>) = entries.into_iter().map(|entry| entry.path()).partition(|path| path.is_dir());
    out.extend(files.iter().filter(|path| path.extension().is_some_and(|ext| ext == "ents")).map(|path| resolve(&path.to_string_lossy())));
    dirs.iter().try_for_each(|dir| files_under(dir, out))
}

/// `test`: the `test` blocks of each file, on one instance of its module,
/// in the order they are written (reference 12.5).
fn test(args: &Args) -> ExitCode {
    // A directory is every .ents file under it
    let mut files: Vec<String> = Vec::new();
    for arg in &args.files {
        let mut under = Vec::new();
        if Path::new(arg).is_file() || files_under(Path::new(arg), &mut under).is_err() {
            // (a name that is neither fails as a file that is not there)
            files.push(arg.clone());
        } else {
            files.extend(under);
        }
    }

    // With --only, the files that have a test of a name given, and those
    // that do not parse: what they have is not known, and they fail as ever
    let only = &args.only;
    let asked = |title: &str| only.is_empty() || only.iter().any(|name| is_named(title, name));
    let mut unfound: Vec<&String> = Vec::new();
    let mut all_titles: Vec<String> = Vec::new();
    if !only.is_empty() {
        files.retain(|file| {
            let own =
                std::fs::read(file).ok().and_then(|bytes| syntax::parse(&String::from_utf8_lossy(&bytes)).ok()).map(|ast| titles(&ast));
            let having = own.as_ref().is_none_or(|own| own.iter().any(|title| asked(title)));
            all_titles.extend(own.unwrap_or_default());
            having
        });
        for name in only {
            if !all_titles.iter().any(|title| is_named(title, name)) && !unfound.contains(&name) {
                unfound.push(name);
            }
        }
    }

    let options = Options { tests: true, test_proofs: args.test_proofs, check_host: args.check_host, ..Options::default() };
    let here = resolve(".");
    let (mut passed, mut failed) = (0usize, 0usize);
    let mut results: Vec<serde_json::Value> = Vec::new();
    for file in &files {
        // A file that is not there or does not check prints its errors and
        // counts as one failure
        let Ok(Built { sources, module, .. }) = built(file, options, false) else {
            failed += 1;
            continue;
        };
        // (the file is named as it was asked for, and one that it imports
        // from where the command runs)
        let named = |of: usize| match of {
            0 => file.clone(),
            of => path_from(&here, &sources.files[of].path),
        };
        let build = &module.report;
        if build.tests.is_empty() {
            continue;
        }
        let bytes = emit(&module);
        let ran = crate::validate(&bytes).and_then(|_| {
            crate::run_tests_each(&bytes, None, &mut |export| asked(build.title(export)), &mut |export, failure| {
                println!("{}", crate::report(export, failure.as_ref(), &sources, &named, build));
                let name = build.title(export);
                results.push(match failure {
                    None => {
                        passed += 1;
                        json!({ "file": file, "name": name, "pass": true })
                    }
                    Some(failure) => {
                        failed += 1;
                        json!({ "file": file, "name": name, "pass": false, "error": failure.error(build) })
                    }
                });
            })
        });
        // A module that does not start runs none of its tests
        if let Err(why) = ran {
            eprintln!("{file}: the module did not start: {why}");
            for (_, name) in build.tests.iter().filter(|(_, name)| asked(name)) {
                failed += 1;
                results.push(json!({ "file": file, "name": name, "pass": false, "error": format!("the module did not start: {why}") }));
            }
        }
    }

    for name in &unfound {
        let near = near_titles(name, &all_titles);
        if near.is_empty() {
            eprintln!("Error: no test is named '{name}': without --only, every test is run and listed");
        } else {
            eprintln!(
                "Error: no test is named '{name}'. Near it:\n{}",
                near.iter().map(|title| format!("  {title}")).collect::<Vec<_>>().join("\n")
            );
        }
    }
    if !unfound.is_empty() && passed + failed == 0 {
        return ExitCode::FAILURE;
    }
    if passed + failed == 0 {
        println!("No tests found");
    } else {
        println!("\n{passed} passed, {failed} failed");
    }
    if args.json {
        println!("{}", json!({ "passed": passed, "failed": failed, "results": results }));
    }
    if failed > 0 || !unfound.is_empty() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tests_of_a_module_are_named_with_their_groups() {
        let source =
            "test \"a\" { assert true }\ntest \"g\" {\n  test \"one\" { assert true }\n  test \"h\" { test \"two\" { assert true } }\n}\n";
        let ast = syntax::parse(source).unwrap();
        assert_eq!(titles(&ast), ["a", "g > one", "g > h > two"]);
        assert!(is_named("g > one", "g") && is_named("g > one", "g > one") && !is_named("g > one", "g > o") && !is_named("go", "g"));
    }

    #[test]
    fn the_names_near_one_there_is_no_test_of() {
        let all: Vec<String> =
            ["group > fact", "group > wrong", "adds", "rectangles > one row", "rectangles > no rows"].map(String::from).to_vec();
        assert_eq!(near_titles("grup", &all), ["group"]);
        assert_eq!(near_titles("one rows", &all), ["rectangles > one row", "rectangles > no rows"]);
        assert_eq!(near_titles("ROW", &all), ["rectangles > one row", "rectangles > no rows"]);
        assert!(near_titles("zzzzzz", &all).is_empty());
    }

    #[test]
    fn a_path_is_shown_from_here() {
        for path in ["a.ents", "in/a.ents", "../a.ents"] {
            assert_eq!(Path::new(&relative(&resolve(path))), Path::new(path));
        }
    }

    #[test]
    fn what_is_written_is_beside_the_source() {
        assert_eq!(beside("dir/a.ents", ".wasm"), "dir/a.wasm");
        assert_eq!(beside("dir/a.ents", "-lib"), "dir/a-lib");
        assert_eq!(beside("a.txt", ".wasm"), "a.txt.wasm");
    }

    #[test]
    fn an_old_map_does_not_stay_beside_a_module_with_none() {
        let dir = std::env::temp_dir().join(format!("ents-no-map-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str| dir.join(name).to_str().unwrap().to_string();
        std::fs::write(file("a.ents"), "export func f() -> u32 => 1").unwrap();
        std::fs::write(file("a.wasm.map"), "{}").unwrap();
        let Ok(Built { sources, module, .. }) = built(&file("a.ents"), Options::default(), false) else { panic!("it compiles") };
        let wasm = emit(&module);
        // (built without places: what a map needs is not there)
        let build = sourcemap::Build { sources: &sources, module: &module, places: &[], unoptimized: &wasm, wasm: &wasm, plan: None };
        let mapped = write_mapped(&build, &file("a.wasm"), true, None);
        let (there, map) = (std::fs::read(file("a.wasm")).unwrap(), Path::new(&file("a.wasm.map")).exists());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(matches!(mapped, Ok(None)) && there == wasm && !map);
    }
}
