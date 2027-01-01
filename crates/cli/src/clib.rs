//! The `lib` command: a program as a C library, for a native program to link
//! instead of loading wasm (an Android or iOS app through dart:ffi, JNI or
//! Swift, or a desktop program). wabt's `wasm2c` translates the program's
//! wasm module to C. This finds `wasm2c` and its runtime, runs it, and
//! writes the files a C build needs, set up for one way of checking memory
//! accesses.
//!
//! `wasm2c` is not bundled: it is a native program of wabt, installed
//! separately. Its runtime must come from the same wabt, so it is looked
//! for beside the `wasm2c` that runs. Every wabt has `wasm-rt.h`,
//! `wasm-rt-impl.h` and `wasm-rt-impl.c`; later ones add files beside them,
//! so every `wasm-rt` file found is copied, and each one a file includes
//! must be there.
//!
//! What the files say is what the released command writes, to the byte, but
//! for the name of the command and its version.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

use encantis_core::crosses::{Branded, Held, Range, Shared, Side};

use crate::COMMAND;

/// How the library checks the module's memory accesses (each load and store).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Checks {
    /// `wasm2c`'s own choice: guard pages where they work (64-bit, mmap, a
    /// gcc-like compiler), bounds checks elsewhere (MSVC too).
    #[default]
    Auto,
    /// Guard pages: 8 GiB of address space is reserved for the module's
    /// memory, and an access outside it faults; a signal handler turns the
    /// fault into a trap. No cost per access. 64-bit only.
    Guard,
    /// An explicit check on each access, which traps when it is out of
    /// bounds. Works everywhere (32-bit, iOS), and costs some speed.
    Bounds,
    /// No check on loads and stores, and no count of the call depth. An
    /// access out of bounds reads or writes the program's own memory, and
    /// very deep recursion crashes. The other traps stay.
    None,
}

impl Checks {
    pub const NAMES: [&'static str; 4] = ["auto", "guard", "bounds", "none"];

    pub fn named(name: &str) -> Option<Checks> {
        [Checks::Auto, Checks::Guard, Checks::Bounds, Checks::None].into_iter().find(|c| c.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Checks::Auto => "auto",
            Checks::Guard => "guard",
            Checks::Bounds => "bounds",
            Checks::None => "none",
        }
    }

    /// The definitions that set up `wasm2c`'s runtime for a way of
    /// checking. They go at the top of the library's copy of `wasm-rt.h`,
    /// which every file of the library includes, so all of them agree.
    pub fn defines(self) -> &'static [&'static str] {
        match self {
            Checks::Auto => &[],
            Checks::Guard => &["WASM_RT_MEMCHECK_GUARD_PAGES 1"],
            Checks::Bounds => &["WASM_RT_USE_MMAP 0", "WASM_RT_MEMCHECK_BOUNDS_CHECK 1"],
            // The runtime allocates the memory as it does for bounds checks
            // (its exact size, no reserved address space); `uncheck_memory`
            // takes the checks out of the module's code.
            Checks::None => &["WASM_RT_USE_MMAP 0", "WASM_RT_MEMCHECK_BOUNDS_CHECK 1", "WASM_RT_USE_STACK_DEPTH_COUNT 0"],
        }
    }
}

/// Why no library was written, in a sentence for the command line.
#[derive(Debug, PartialEq, Eq)]
pub struct LibError(pub String);

impl fmt::Display for LibError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn error<T>(message: String) -> Result<T, LibError> {
    Err(LibError(message))
}

/// The runtime's files every wabt has.
const RUNTIME_CORE: [&str; 3] = ["wasm-rt.h", "wasm-rt-impl.h", "wasm-rt-impl.c"];

/// Whether a file is one of the runtime's, by its name: `wasm-rt`, letters,
/// digits, `_` and `-`, and `.h`, `.c` or `.inc`.
fn runtime_file(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else { return false };
    let rest = stem.strip_prefix("wasm-rt");
    matches!(ext, "h" | "c" | "inc") && rest.is_some_and(|rest| rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
}

/// The runtime files another runtime file includes, by name.
fn includes_of(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|line| {
            let name = line.strip_prefix("#include \"")?;
            let name = &name[..name.find('"')?];
            name.starts_with("wasm-rt").then_some(name)
        })
        .collect()
}

#[derive(Debug)]
pub struct Wasm2c {
    pub bin: String,
    pub version: String,
    /// Each runtime file found, by its name, in the order found.
    pub runtime: Vec<(String, PathBuf)>,
}

impl Wasm2c {
    fn has(&self, file: &str) -> bool {
        self.runtime.iter().any(|(name, _)| name == file)
    }
}

/// A program of a name on the path, or at a path, as a shell finds it.
fn which(name: &str, path: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    let runs = |file: &Path| -> bool {
        let Ok(meta) = std::fs::metadata(file) else { return false };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            meta.is_file() && meta.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        meta.is_file()
    };
    let found = |file: PathBuf| -> Option<PathBuf> {
        if runs(&file) {
            return Some(file);
        }
        let exe = PathBuf::from(format!("{}.exe", file.display()));
        (cfg!(windows) && runs(&exe)).then_some(exe)
    };
    if name.contains('/') || (cfg!(windows) && name.contains('\\')) {
        return found(PathBuf::from(name));
    }
    std::env::split_paths(path?).filter(|dir| !dir.as_os_str().is_empty()).find_map(|dir| found(dir.join(name)))
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// `wasm2c` and its runtime: the program given (`--wasm2c`, or `WASM2C`),
/// else the first one on PATH that has its runtime; the runtime from the
/// directory given (`--wasm2c-runtime`, or `WASM2C_RUNTIME`), else from
/// where wabt installs it beside that program. A `wasm2c` on PATH without
/// its runtime is passed over.
pub fn find_wasm2c(given: Option<&str>, runtime_given: Option<&str>) -> Result<Wasm2c, LibError> {
    let path = std::env::var_os("PATH");
    if let Some(named) = given.map(String::from).or_else(|| env("WASM2C")) {
        if !Path::new(&named).exists() && which(&named, path.as_deref()).is_none() {
            return error(format!("wasm2c not found at {named}"));
        }
        return wasm2c_at(&named, runtime_given);
    }
    let mut found: Vec<(PathBuf, PathBuf)> = Vec::new();
    for dir in path.as_deref().map(std::env::split_paths).into_iter().flatten() {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let Some(bin) = which("wasm2c", Some(dir.as_os_str())) else { continue };
        let Ok(real) = std::fs::canonicalize(&bin) else { continue };
        if !found.iter().any(|(known, _)| *known == real) {
            found.push((real, bin));
        }
    }
    if found.is_empty() {
        return error("wasm2c not found: install wabt, which has it, or give its path with --wasm2c or WASM2C".to_string());
    }
    let mut first = None;
    for (_, bin) in found {
        match wasm2c_at(&bin.to_string_lossy(), runtime_given) {
            Ok(wasm2c) => return Ok(wasm2c),
            Err(e) => first = first.or(Some(e)),
        }
    }
    Err(first.expect("a wasm2c was found"))
}

/// A path's directory, as text.
fn dirname(path: &str) -> String {
    match path.trim_end_matches('/').rsplit_once('/') {
        Some(("", _)) => "/".to_string(),
        Some((dir, _)) => dir.to_string(),
        None => ".".to_string(),
    }
}

/// Paths joined and made plain, as text: no `.`, no `..` that a name before
/// it takes back, one `/` between names.
pub fn join(parts: &[&str]) -> String {
    let joined = parts.iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join("/");
    let rooted = joined.starts_with('/');
    let mut names: Vec<&str> = Vec::new();
    for name in joined.split('/') {
        match name {
            "" | "." => {}
            ".." if names.last().is_some_and(|last| *last != "..") => {
                names.pop();
            }
            ".." if rooted => {}
            name => names.push(name),
        }
    }
    match (rooted, names.is_empty()) {
        (true, _) => format!("/{}", names.join("/")),
        (false, true) => ".".to_string(),
        (false, false) => names.join("/"),
    }
}

/// The `wasm2c` at `bin`, with its runtime.
fn wasm2c_at(bin: &str, runtime_given: Option<&str>) -> Result<Wasm2c, LibError> {
    let version = match Command::new(bin).arg("--version").output() {
        Ok(run) if run.status.success() => String::from_utf8_lossy(&run.stdout).trim().to_string(),
        Ok(run) => return error(format!("{bin} --version failed: {}", String::from_utf8_lossy(&run.stderr).trim())),
        Err(e) => return error(format!("{bin} --version failed: {e}")),
    };
    let found = which(bin, std::env::var_os("PATH").as_deref()).unwrap_or_else(|| PathBuf::from(bin));
    let real = std::fs::canonicalize(&found).unwrap_or(found).to_string_lossy().replace('\\', "/");
    let beside = dirname(&real);
    let prefix = dirname(&beside);
    // Where wabt puts the runtime, whole directories first.
    let dirs: Vec<String> = [
        runtime_given.map(String::from).or_else(|| env("WASM2C_RUNTIME")),
        Some(join(&[&prefix, "src", "wasm2c"])), // Debian: the whole runtime
        Some(join(&[&beside, "..", "wasm2c"])),  // a build in wabt's source tree
        Some(join(&[&prefix, "wasm2c"])),
        Some(join(&[&prefix, "share", "wabt", "wasm2c"])), // Debian, Homebrew: all but wasm-rt.h
        Some(join(&[&prefix, "include"])),                 // and wasm-rt.h here
    ]
    .into_iter()
    .flatten()
    .filter(|dir| !dir.is_empty())
    .collect();
    // Each runtime file from the first of these directories that has it.
    let mut wasm2c = Wasm2c { bin: bin.to_string(), version, runtime: Vec::new() };
    for dir in &dirs {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let mut files: Vec<String> = entries.filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().into_owned())).collect();
        files.sort();
        for file in files {
            if runtime_file(&file) && !wasm2c.has(&file) {
                let path = Path::new(dir).join(&file);
                wasm2c.runtime.push((file, path));
            }
        }
    }
    let looked = dirs.join(", ");
    let advice = "give the directory of wabt's wasm2c runtime with --wasm2c-runtime or WASM2C_RUNTIME";
    for file in RUNTIME_CORE {
        if !wasm2c.has(file) {
            return error(format!("wasm2c's runtime file {file} was not found beside {real} (looked in {looked}): {advice}"));
        }
    }
    for (file, path) in &wasm2c.runtime {
        let text = read(path)?;
        for inc in includes_of(&text) {
            if !wasm2c.has(inc) {
                return error(format!("wasm2c's runtime is not whole: {file} includes {inc}, which is not in {looked}: {advice}"));
            }
        }
    }
    Ok(wasm2c)
}

fn read(path: &Path) -> Result<String, LibError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
        Err(e) => error(format!("couldn't read {}: {e}", path.display())),
    }
}

fn write(path: &Path, text: &str) -> Result<(), LibError> {
    std::fs::write(path, text).or_else(|e| error(format!("couldn't write {}: {e}", path.display())))
}

/// The C name of a library: the module name `wasm2c` prefixes to everything
/// it writes (`w2c_<name>_<export>`), from a file name.
pub fn lib_name(stem: &str) -> String {
    let name = c_name(stem);
    match name.chars().next() {
        Some(first) if first.is_ascii_digit() => format!("_{name}"),
        Some(_) => name,
        None => "module".to_string(),
    }
}

/// A text with a `_` for each character that no name of C has. (One past the
/// first 65536 is two of JavaScript's, and so two `_`.)
fn c_name(text: &str) -> String {
    text.chars().map(|c| if is_word(c) { c.to_string() } else { "_".repeat(c.len_utf16()) }).collect()
}

/// The module's C with the check on each load and store taken out. `wasm2c`
/// writes that check as a macro each access uses (`MEMCHECK`;
/// `MEMCHECK_DEFAULT32` since wabt 1.0.37), defined twice under
/// `#if WASM_RT_MEMCHECK_GUARD_PAGES`: with no check, for guard pages, and
/// with one. That condition is made true here, in the module's code only:
/// the runtime still allocates the memory as it does for bounds checks.
/// `memory.copy` and `memory.fill` keep their one check per call.
pub fn uncheck_memory(c: &str) -> Result<String, LibError> {
    let mut out = String::with_capacity(c.len() + 64);
    let mut found = 0;
    let mut lines = c.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        let guard = line.strip_suffix('\n').and_then(|l| l.strip_prefix("#if WASM_RT_MEMCHECK_GUARD_PAGES"));
        let blank = guard.is_some_and(|rest| rest.chars().all(|c| c == ' ' || c == '\t'));
        if blank && lines.peek().is_some_and(|next| next.starts_with("#define MEMCHECK")) {
            found += 1;
            out.push_str(&format!("#if 1 /* {COMMAND} lib --checks none: no check on loads and stores */\n"));
        } else {
            out.push_str(line);
        }
    }
    if found == 0 {
        return error("--checks none: this wasm2c's output has no MEMCHECK macro to take out; use --checks bounds or guard".to_string());
    }
    Ok(out)
}

/// The wasm module a library is translated from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Build {
    /// The release build (the default)
    Release,
    /// binaryen's `-Oz` (`-O`)
    Optimize,
    /// The unoptimized module (`--debug`)
    Debug,
}

pub struct LibOptions<'a> {
    pub name: &'a str,
    pub out_dir: &'a str,
    pub checks: Checks,
    pub wasm2c: &'a Wasm2c,
    pub version: &'a str,
    pub build: Build,
    /// What the program and the host share, for what the host is told of it
    pub shared: &'a [Shared],
    /// Built with `--check-host`: the module checks the values the host gives
    pub check_host: bool,
}

impl LibOptions<'_> {
    /// The command that wrote the library, as the user would type it.
    fn command(&self) -> String {
        let flag = match self.build {
            Build::Release => "",
            Build::Optimize => " -O",
            Build::Debug => " --debug",
        };
        let host = if self.check_host { " --check-host" } else { "" };
        format!("{COMMAND} lib --checks {}{flag}{host}", self.checks.name())
    }

    /// The module translated, in words.
    fn build_text(&self) -> String {
        match self.build {
            Build::Release => format!("its release wasm module (as `{COMMAND} wasm --release` writes it)"),
            Build::Optimize => "its wasm module optimized with `-O`".to_string(),
            Build::Debug => "its unoptimized wasm module (`--debug`: the release build is smaller and faster)".to_string(),
        }
    }

    /// The C files a build compiles: the module's, and the runtime's that
    /// no other runtime file includes.
    pub fn sources(&self) -> Result<Vec<String>, LibError> {
        let mut included: Vec<String> = Vec::new();
        for (_, path) in &self.wasm2c.runtime {
            included.extend(includes_of(&read(path)?).into_iter().map(String::from));
        }
        let runtime = self.wasm2c.runtime.iter().map(|(file, _)| file).filter(|file| file.ends_with(".c") && !included.contains(file));
        Ok(std::iter::once(format!("{}.c", self.name)).chain(runtime.cloned()).collect())
    }

    /// The C files a build compiles, the FFI layer's too where there is one.
    pub fn sources_written(&self) -> Result<Vec<String>, LibError> {
        let ffi = format!("{}-ffi.c", self.name);
        let mut sources = self.sources()?;
        if Path::new(self.out_dir).join(&ffi).exists() {
            sources.push(ffi);
        }
        Ok(sources)
    }
}

/// Writes the library for a wasm module into the directory, and returns the
/// files, by their names.
pub fn write_lib(wasm: &[u8], o: &LibOptions) -> Result<Vec<String>, LibError> {
    let out = Path::new(o.out_dir);
    std::fs::create_dir_all(out).or_else(|e| error(format!("couldn't make the directory {}: {e}", o.out_dir)))?;
    let c = out.join(format!("{}.c", o.name));
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    let tmp = std::env::temp_dir().join(format!("encantis-lib-{}-{stamp}", std::process::id()));
    let translated = (|| {
        std::fs::create_dir_all(&tmp).or_else(|e| error(format!("couldn't make the directory {}: {e}", tmp.display())))?;
        let input = tmp.join(format!("{}.wasm", o.name));
        std::fs::write(&input, wasm).or_else(|e| error(format!("couldn't write {}: {e}", input.display())))?;
        match Command::new(&o.wasm2c.bin).arg(&input).args(["-n", o.name, "-o"]).arg(&c).output() {
            Ok(run) if run.status.success() => Ok(()),
            Ok(run) => error(format!("wasm2c could not translate the module: {}", String::from_utf8_lossy(&run.stderr).trim())),
            Err(e) => error(format!("wasm2c could not translate the module: {e}")),
        }
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    translated?;
    if o.checks == Checks::None {
        write(&c, &uncheck_memory(&read(&c)?)?)?;
    }

    let mut banner = vec![
        format!("/* Set up by `{}` (encantis {}, {}).", o.command(), o.version, o.wasm2c.version),
        " * Every file of this library includes this header first, so all of them".to_string(),
        " * agree. Link one copy of this runtime into a program. */".to_string(),
    ];
    for define in o.checks.defines() {
        let name = define.split(' ').next().unwrap_or(define);
        banner.extend([format!("#ifndef {name}"), format!("#define {define}"), "#endif".to_string()]);
    }
    banner.push(String::new());
    let banner = banner.join("\n");
    let mut written = vec![format!("{}.c", o.name), format!("{}.h", o.name)];
    let mut threads = false;
    for (file, from) in &o.wasm2c.runtime {
        let mut text = read(from)?;
        if file == "wasm-rt.h" {
            // (whether the runtime sets up a thread of its own, wabt 1.0.35 and later)
            threads = text.contains("wasm_rt_init_thread") && text.contains("wasm_rt_free_thread");
            text = format!("{banner}\n{text}");
        }
        // wasm_rt_impl_try uses wasm_rt_set_unwind_target, which a newer wabt
        // declares in wasm-rt-exceptions.h without wasm-rt-impl.h including it.
        if file == "wasm-rt-impl.h"
            && o.wasm2c.has("wasm-rt-exceptions.h")
            && text.contains("wasm_rt_set_unwind_target")
            && !text.contains("\"wasm-rt-exceptions.h\"")
        {
            text = text.replacen("#include \"wasm-rt.h\"", "#include \"wasm-rt.h\"\n#include \"wasm-rt-exceptions.h\"", 1);
        }
        write(&out.join(file), &text)?;
        written.push(file.clone());
    }

    // The FFI layer, for a module that takes no imports
    let header = read(&out.join(format!("{}.h", o.name)))?;
    let ffi = ffi_files(o.name, &header, threads, o.shared, o.check_host)?;
    for (ext, text) in [("h", ffi.as_ref().map(|f| &f.h)), ("c", ffi.as_ref().map(|f| &f.c))] {
        let file = format!("{}-ffi.{ext}", o.name);
        match text {
            Some(text) => {
                write(&out.join(&file), text)?;
                written.push(file);
            }
            // A module that had one when written here before, and now takes imports
            None => {
                let _ = std::fs::remove_file(out.join(&file));
            }
        }
    }

    write(&out.join("README.md"), &readme_text(o, ffi.is_some())?)?;
    written.push("README.md".to_string());
    Ok(written)
}

fn readme_text(o: &LibOptions, ffi: bool) -> Result<String, LibError> {
    let n = o.name;
    let mut files = o.sources()?;
    if ffi {
        files.push(format!("{n}-ffi.c"));
    }
    let ffi_files = if ffi { README_FFI_FILES } else { "" };
    let ffi_section = if ffi { README_FFI } else { "" };
    let text = README.replace("@ffi-files@", ffi_files).replace("@ffi@", ffi_section).replace("@ranges@", &readme_ranges(o));
    Ok(text
        .replace("@command@", &o.command())
        .replace("@version@", o.version)
        .replace("@wasm2c@", &o.wasm2c.version)
        .replace("@build@", &o.build_text())
        .replace("@files@", &files.join(" "))
        .replace("@N@", &n.to_ascii_uppercase())
        .replace("@n@", n)
        .replace("@rows@", &readme_rows(o)))
}

/// The README's section on the ranges of the exports and imports.
fn readme_ranges(o: &LibOptions) -> String {
    if o.shared.iter().all(|item| item.ranges.is_empty()) {
        return String::new();
    }
    let (checks, trust, given) = if o.check_host {
        (
            "only what the host gives in an argument or a result is checked (`--check-host`)",
            README_TRUST_CHECKED,
            "traps where 7 comes in (`--check-host`)",
        )
    } else {
        ("nothing checks it", README_TRUST, "returns 7")
    };
    README_RANGES.replace("@checks@", checks).replace("@trust@", trust).replace("@given@", given)
}

fn readme_rows(o: &LibOptions) -> String {
    let row = |item: &Shared, range: &Range| {
        let way = if item.from.is_some() { "import" } else { "export" };
        let kind = if range.side == Side::Global { "global " } else { "" };
        let from = item.from.as_ref().map_or(String::new(), |module| format!(" from {}", code(module)));
        let at = crossing(item, range, "argument ");
        let kept = kept_by(item, range, "the host", o.check_host);
        format!(
            "| {way} {kind}{}{from} | {} | {at} | 0..{} ({}) | {kept} |\n",
            code(&item.name),
            code(&range.path),
            range.most,
            code(&range.ty)
        )
    };
    o.shared.iter().flat_map(|item| item.ranges.iter().map(move |range| row(item, range))).collect()
}

/// A text as code in a cell of a Markdown table, where a `|` is escaped.
fn code(text: &str) -> String {
    let cell = text.replace('|', "\\|");
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let ticks = "`".repeat(longest + 1);
    let space = if longest > 0 { " " } else { "" };
    format!("{ticks}{space}{cell}{space}{ticks}")
}

/// Where a range crosses, with what a wasm argument is called before its
/// number: `argument 0`, `memory at a0`, `result`, `global g_x`.
fn crossing(item: &Shared, range: &Range, argument: &str) -> String {
    let at = |i: &u32| match (&item.held, range.side) {
        (Held::Global(names), _) => format!("global {}", names[*i as usize]),
        (Held::Func { .. }, Side::Taken) => format!("{argument}{i}"),
        (Held::Func { gives, .. }, _) if gives.len() == 1 => "result".to_string(),
        _ => format!("result {i}"),
    };
    let memory = if range.memory { "memory at " } else { "" };
    format!("{memory}{}", range.at.iter().map(at).collect::<Vec<_>>().join(", "))
}

/// Who keeps a number in its range: the side that gives it, `host` being
/// what the other side is called, and both where either may write it.
/// `--check-host` checks what comes in through an argument.
fn kept_by(item: &Shared, range: &Range, host: &str, check_host: bool) -> String {
    let import = item.from.is_some();
    match range.side {
        _ if range.memory => "both".to_string(),
        Side::Global => if import { host } else { "both" }.to_string(),
        side if (side == Side::Taken) == import => "the program".to_string(),
        _ => format!("{host}{}", if check_host { ", checked" } else { "" }),
    }
}

const README_TRUST: &str = "The program trusts them: a value
  out of its range gives wrong values or a trap, and can make the program read or write
  anywhere in its memory (a memory it imports is the host's too).";

const README_TRUST_CHECKED: &str = "Built with `--check-host`, the program checks each argument of an export and each
  result of an import where it comes in, and traps on a value out of its range (`checked`
  below). It trusts the rest: a value out of its range gives wrong values or a trap, and can
  make the program read or write anywhere in its memory (a memory it imports is the host's too).";

const README_RANGES: &str = r#"
## Ranges

A ranged type, `u32#6`, holds only 0 to 5 (reference 7.2). Where the program and the host
pass such a value, @checks@: each side keeps its own promises.

- The host keeps in its range each argument of an export, each result of an import, an
  imported global, and what it writes in an exported global. @trust@
- The program keeps in its range each result of an export, each argument of an import, and
  what it writes in a global, as long as the host keeps its own: an export
  `f(i: u32#6) -> u32#6 => i` given 7 @given@.
- Both keep what lies in the memory a pointer points to, whichever side gave the pointer, since
  either may write that memory at any time: it is in range while neither writes it out of range.

Arguments are counted from 0 after the instance (`a0` in the FFI); one in memory is reached
through the pointer at that argument.

| Export or import | Value | Where | Range | Kept by |
|---|---|---|---|---|
@rows@"#;

const README_FFI_FILES: &str = " `@n@-ffi.h` and `@n@-ffi.c` are the same exports as plain functions for an FFI.";

const README: &str = r#"# @n@: an Encantis program as a C library

Written by `@command@` (encantis @version@, @wasm2c@).
`@n@.c` and `@n@.h` are the program, translated from @build@ by wabt's wasm2c;
the `wasm-rt*` files are wasm2c's runtime, set up at the top of `wasm-rt.h` for the checks
chosen.@ffi-files@
Compile the C files with the program (`cc -O2 -c @files@`), link with `-lm`
where the C library keeps its math apart (Linux, Android), and link one copy of the runtime into
a program.
@ffi@@ranges@
## From C

```c
#include "wasm-rt-impl.h"
#include "@n@.h"

wasm_rt_init();                       // once per process
w2c_@n@ m;
wasm2c_@n@_instantiate(&m);          // an imported function's module is an argument too
wasm_rt_trap_t trap = wasm_rt_impl_try();
if (trap == WASM_RT_TRAP_NONE) {
  /* call exports: w2c_@n@_<export>(&m, ...) */
} else {
  /* the call trapped: wasm_rt_strerror(trap) says why */
}
wasm2c_@n@_free(&m);
wasm_rt_free();
```

A trap jumps back to the last `wasm_rt_impl_try()`; with none, it aborts the process. Pointers
and slices in the program are offsets into its own memory (`w2c_@n@_memory(&m)->data`), not the
program's pointers: copy data in and out through that memory.

Checks (`--checks`): `auto` is wasm2c's own choice (guard pages on 64-bit with a gcc-like
compiler, bounds checks elsewhere, MSVC too); `guard` reserves 8 GiB of address space and catches an access out of bounds with
a signal handler, at no cost per access (64-bit only); `bounds` checks each access (works
everywhere, slower); `none` checks no load or store and does not count the call depth, so an
access out of bounds reads or writes the program's own memory and very deep recursion crashes.

Which to use: `guard` on 64-bit desktops and Android arm64-v8a and x86_64, where the app may
install a signal handler; `bounds` on 32-bit (armeabi-v7a, which has no guard pages), on iOS
(whose apps get far less than 8 GiB of address space), with MSVC (whose guard pages wabt allows
only with `/DWASM_RT_NONCONFORMING_ALLOW_OOB_READ_ELIMINATION=1`, under which a read whose value
is not used can be compiled away and not trap), and in a process whose signal handlers belong to
someone else. `auto` picks guard pages wherever they compile, so name the checks for
a build that goes to more than one platform.
"#;

const README_FFI: &str = r#"
## From an FFI (dart:ffi, JNI, Swift, ctypes)

`@n@-ffi.h` has one function per export, with fixed-size C types, and an opaque instance:

```c
@n@_ffi* p = @n@_ffi_new();          // NULL if it could not be made
uint32_t r = @n@_<export>(p, ...);    // 0 if the call trapped, or an earlier one did
if (@n@_ffi_trap(p) != 0) {          // the instance's first trap, 0 for none
  /* @n@_ffi_trap_text(code) says why; delete the instance and make a new one */
}
@n@_ffi_delete(p);
```

Each export catches its own trap, so a trap never ends the process. A trap stays with the
instance: each later call returns 0 without running, so one check after a series of calls sees
a trap in any of them. The runtime is set up on
the first call from each thread; before a thread that called in ends, call
`@n@_ffi_thread_end()` on it, which frees what was set up for it (a signal stack with guard
pages). Use an instance from one thread at a time. A Dart isolate that makes its own instance
and calls only that one is enough. An export that takes or gives a host reference, or gives
more than one result, has no FFI function: `@n@-ffi.h` names them. Values go in and out as
arguments and results. Where the program gives a pointer or a slice, that is an offset into
its memory (`@n@_ffi_memory(p)`, `@n@_ffi_memory_size(p)` bytes), whose address can change
when the memory grows. A `?*T` is the offset, 0 for none, and a `?[]T` the offset and the length, offset
0 for none: a plain pointer is never 0. Build the FFI as a
shared library, for example:

- macOS: `cc -O2 -shared -fvisibility=hidden -o lib@n@.dylib @files@`
- Android (NDK, each ABI): `$CC -O2 -shared -fPIC -fvisibility=hidden -o lib@n@.so @files@ -lm`
- iOS: compile the same files into the app or a static framework (`--checks bounds`)
- Windows (MSVC): `cl /O2 /LD /D@N@_FFI_DLL @files@ /Fe@n@.dll` (`--checks bounds`)
"#;

// --- The FFI layer ---
//
// wasm2c's own interface needs C to call: a trap is caught with
// wasm_rt_impl_try(), a setjmp macro that the code calling the export must
// itself run, and the instance is a struct whose layout the caller must
// know. An FFI (dart:ffi, JNI, Swift, ctypes) can do neither. So beside it
// the library has <name>-ffi.h and <name>-ffi.c: one plain function per
// export, with fixed-size C types, that catches a trap itself, and an
// opaque instance made and freed by functions. Written from the header
// wasm2c writes.

/// The C type of each value type `wasm2c`'s header uses for an export.
fn ffi_type(wasm2c: &str) -> Option<&'static str> {
    Some(match wasm2c {
        "u32" => "uint32_t",
        "u64" => "uint64_t",
        "f32" => "float",
        "f64" => "double",
        "void" => "void",
        _ => return None,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub struct FfiExport {
    /// The export's name as `wasm2c` spells it in C (`w2c_<name>_<c>`)
    pub c: String,
    /// Which of the exported functions it is: the header declares them in
    /// the order of the module's exports
    pub nth: usize,
    pub result: String,
    pub params: Vec<String>,
}

/// A memory or a table of the instance, and the runtime's function that
/// frees it.
#[derive(Debug, PartialEq, Eq)]
pub struct HeldField {
    pub field: String,
    pub free: &'static str,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Ffi {
    /// `wasm2c`'s own C name of the module, read from the header: it
    /// mangles the name it is given (`my_lib` is `w2c_my__lib`), which
    /// differs by version.
    pub prefix: String,
    pub exports: Vec<FfiExport>,
    /// The exported memory's C name
    pub memory: Option<String>,
    /// Whether instantiating takes imports
    pub imports: bool,
    /// The exports left out: a parameter or result that is no number (a
    /// host reference), or more than one result, which `wasm2c` returns as
    /// a struct
    pub skipped: Vec<String>,
    pub held: Vec<HeldField>,
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The identifier a text starts with, and what follows it.
fn identifier(text: &str) -> Option<(&str, &str)> {
    let end = text.find(|c: char| !is_word(c)).unwrap_or(text.len());
    let starts = text.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    (starts && end > 0).then(|| text.split_at(end))
}

/// The starts of a text's lines.
fn line_starts(text: &str) -> impl Iterator<Item = usize> + '_ {
    std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)).filter(|&at| at <= text.len())
}

/// `void wasm2c_<prefix>_instantiate(<arguments>);` at the start of a line:
/// the prefix and the arguments.
fn instantiate(header: &str) -> Option<(&str, &str)> {
    line_starts(header).find_map(|at| {
        let rest = header[at..].strip_prefix("void wasm2c_")?;
        let end = rest.find(|c: char| !is_word(c))?;
        let prefix = rest[..end].strip_suffix("_instantiate").filter(|prefix| !prefix.is_empty())?;
        let arguments = rest[end..].strip_prefix('(')?;
        let close = arguments.find(')')?;
        arguments[close..].starts_with(");").then(|| (prefix, &arguments[..close]))
    })
}

/// A declaration of one of the module's functions, at the start of a line:
/// `<result> w2c_<prefix>_<name>(w2c_<prefix>*[ instance][, <type>]...);`.
/// Its result, its name and its parameters.
fn declaration<'a>(line: &'a str, prefix: &str) -> Option<(&'a str, &'a str, Vec<&'a str>)> {
    let typed = line.strip_prefix("struct ").unwrap_or(line);
    let (_, after) = identifier(typed)?;
    let after = after.strip_prefix('*').unwrap_or(after);
    let result = &line[..line.len() - after.len()];
    let after = after.strip_prefix(" w2c_")?.strip_prefix(prefix)?.strip_prefix('_')?;
    let end = after.find(|c: char| !is_word(c))?;
    let (name, after) = after.split_at(end);
    if name.is_empty() {
        return None;
    }
    let after = after.strip_prefix("(w2c_")?.strip_prefix(prefix)?.strip_prefix('*')?;
    let mut after = after.strip_prefix(" instance").unwrap_or(after);
    let mut params = Vec::new();
    while let Some(rest) = after.strip_prefix(", ") {
        let end = rest.find([',', ')']).unwrap_or(rest.len());
        if end == 0 {
            return None;
        }
        params.push(rest[..end].trim());
        after = &rest[end..];
    }
    let after = after.strip_prefix(");")?;
    (after.is_empty() || after.starts_with('\n')).then_some((result, name, params))
}

/// What instantiating allocates, read from the instance's struct in the
/// header: its memories and tables.
fn held_fields(prefix: &str, header: &str) -> Vec<HeldField> {
    let open = format!("typedef struct w2c_{prefix} {{\n");
    let close = format!("}} w2c_{prefix};");
    let body = line_starts(header).find_map(|at| {
        let body = header[at..].strip_prefix(open.as_str())?;
        let end = body.find('}')?;
        body[end..].starts_with(close.as_str()).then(|| &body[..end])
    });
    let mut held = Vec::new();
    for line in body.unwrap_or("").lines() {
        let Some((kind, rest)) = identifier(line.trim_start()) else { continue };
        let Some((field, rest)) = rest.strip_prefix(' ').and_then(identifier) else { continue };
        let free = match kind {
            "wasm_rt_memory_t" => "wasm_rt_free_memory",
            "wasm_rt_shared_memory_t" => "wasm_rt_free_memory_shared",
            "wasm_rt_funcref_table_t" => "wasm_rt_free_funcref_table",
            "wasm_rt_externref_table_t" => "wasm_rt_free_externref_table",
            _ => continue,
        };
        if rest == ";" {
            held.push(HeldField { field: field.to_string(), free });
        }
    }
    held
}

/// The exported functions the FFI layer can wrap, and what else it needs of
/// the header `wasm2c` wrote.
pub fn ffi_exports(name: &str, header: &str) -> Ffi {
    let inst = instantiate(header);
    let prefix = inst.map_or(name, |(prefix, _)| prefix);
    let mut ffi = Ffi { prefix: prefix.to_string(), imports: inst.is_some_and(|(_, arguments)| arguments.contains(',')), ..Ffi::default() };
    let mut funcs = 0;
    for at in line_starts(header) {
        let Some((result, c, params)) = declaration(&header[at..], prefix) else { continue };
        // (a memory or a global is given as its address)
        let nth = funcs;
        funcs += !result.ends_with('*') as usize;
        if result == "wasm_rt_memory_t*" {
            ffi.memory.get_or_insert_with(|| c.to_string());
        } else if ffi_type(result).is_some() && params.iter().all(|p| *p != "void" && ffi_type(p).is_some()) {
            ffi.exports.push(FfiExport {
                c: c.to_string(),
                nth,
                result: result.to_string(),
                params: params.iter().map(|p| p.to_string()).collect(),
            });
        } else {
            ffi.skipped.push(c.to_string());
        }
    }
    ffi.held = held_fields(prefix, header);
    ffi
}

/// The FFI layer's lifecycle functions: `<name>_ffi_<one of these>`
const FFI_OWN: [&str; 7] = ["new", "delete", "trap", "trap_text", "memory", "memory_size", "thread_end"];

pub struct FfiFiles {
    pub h: String,
    pub c: String,
}

/// The FFI layer of a module, from the header `wasm2c` wrote for it, or
/// `None` for a module that takes imports. `threads`: whether the runtime
/// sets up a thread of its own; an older one is set up on the first thread
/// only. `shared`: what the program and the host share. `check_host`:
/// whether the module checks what its exports are given.
pub fn ffi_files(name: &str, header: &str, threads: bool, shared: &[Shared], check_host: bool) -> Result<Option<FfiFiles>, LibError> {
    let ffi = ffi_exports(name, header);
    if ffi.imports {
        return Ok(None);
    }
    let n = name;
    let upper = n.to_ascii_uppercase();
    let c_type = |t: &str| ffi_type(t).unwrap_or("void");
    // (an import that the optimizer took out is shared, and not in the header)
    let exported = |item: &&Shared| item.from.is_none() && matches!(item.held, Held::Func { .. });
    let funcs: Vec<&Shared> = shared.iter().filter(exported).collect();
    // A number of a brand is a C type of its own name (reference 2.13), a
    // typedef of the type it is of, which nothing checks: with its file's
    // name too where another file has a brand of that name, and a `_` more
    // where C has one name for both files (`my-ids.ents` and `my_ids.ents`).
    let brands = |func: &&Shared| match &func.held {
        Held::Func { takes, gives } => takes.iter().chain(gives).flatten().cloned().collect(),
        Held::Global(_) => Vec::new(),
    };
    let brands: Vec<Branded> = funcs.iter().flat_map(brands).collect();
    let mut named: Vec<(&Branded, String)> = Vec::new();
    for brand in &brands {
        if named.iter().all(|(known, _)| *known != brand) {
            let alike = brands.iter().any(|other| other.name == brand.name && other.file != brand.file);
            let file = if alike { format!("{}_", c_name(brand.file.trim_end_matches(".ents"))) } else { String::new() };
            let mut own = format!("{n}_{file}{}", c_name(&brand.name));
            while named.iter().any(|(_, taken)| *taken == own) {
                own.push('_');
            }
            named.push((brand, own));
        }
    }
    let mut typedefs: Vec<String> = Vec::new();
    let mut typed = |t: &str, here: &[Option<Branded>], i: usize| {
        let Some((_, own)) = here.get(i).and_then(|brand| named.iter().find(|(known, _)| Some(*known) == brand.as_ref())) else {
            return c_type(t).to_string();
        };
        let typedef = format!("typedef {} {own};\n", c_type(t));
        if !typedefs.contains(&typedef) {
            typedefs.push(typedef);
        }
        own.clone()
    };
    let mut signature = |e: &FfiExport| {
        let (takes, gives) = match funcs.get(e.nth).map(|func| &func.held) {
            Some(Held::Func { takes, gives }) => (&takes[..], &gives[..]),
            _ => Default::default(),
        };
        let result = typed(&e.result, gives, 0);
        let args: String = e.params.iter().enumerate().map(|(i, p)| format!(", {} a{i}", typed(p, takes, i))).collect();
        format!("{result} {n}_{}({n}_ffi* p{args})", e.c)
    };
    let signatures: Vec<String> = ffi.exports.iter().map(&mut signature).collect();
    let mut ranges = String::new();
    for (e, func) in ffi.exports.iter().filter_map(|e| Some((e, funcs.get(e.nth)?))) {
        // (its own name where C has another; one with the end of a comment
        // in it is written as `wasm2c` writes it in one)
        let own = if e.c == func.name { String::new() } else { format!(" (export \"{}\")", func.name.replace("*/", "*\\2F")) };
        for range in &func.ranges {
            let at = crossing(func, range, "a");
            let path = if at == range.path { String::new() } else { format!(" ({})", range.path) };
            let kept = kept_by(func, range, "the caller", check_host);
            ranges += &format!("\n *   {n}_{}{own}: {at}{path} in 0..{} ({}), kept by {kept}", e.c, range.most, range.ty);
        }
    }
    if !ranges.is_empty() {
        ranges = format!("{}{ranges}", FFI_H_RANGES.replace("@checks@", if check_host { FFI_H_CHECKED } else { FFI_H_TRUSTED }));
    }
    for e in &ffi.exports {
        // <n>_ffi is the instance's type, and <n>_ffi_<own> its functions
        let own = FFI_OWN.iter().any(|own| e.c == format!("ffi_{own}"));
        if e.c == "ffi" || own {
            let what = if e.c == "ffi" { "the FFI layer's instance type" } else { "a function of the FFI layer" };
            return error(format!("the export {} has the name of {what} ({n}_{})", e.c, e.c));
        }
        if typedefs.iter().any(|typedef| typedef.ends_with(&format!(" {n}_{};\n", e.c))) {
            return error(format!("the export {} has the name of the C type of a brand ({n}_{})", e.c, e.c));
        }
    }
    let declarations: Vec<String> = signatures.iter().map(|signature| format!("{upper}_FFI_API {signature};")).collect();
    let declarations = typedefs.concat() + &declarations.join("\n");
    let set_up = if threads {
        "each thread that calls one is set up for the\n * runtime on its first call"
    } else {
        "this wabt's runtime is set up for the first thread that\n * calls in, and only that one may"
    };
    let left_out = if ffi.skipped.is_empty() {
        String::new()
    } else {
        format!("\n *\n * Left out (an argument or result that is no number, or more than one\n * result): {}.", ffi.skipped.join(", "))
    };
    let memory_h = if ffi.memory.is_some() { FFI_H_MEMORY } else { "" };
    let memory_c = match &ffi.memory {
        Some(memory) => FFI_C_MEMORY.replace("@memory@", memory),
        None => String::new(),
    };
    let held: String = ffi.held.iter().map(|f| format!("  if (m->{}.data) {}(&m->{});\n", f.field, f.free, f.field)).collect();
    let held = if held.is_empty() { "  (void)m;\n".to_string() } else { held };
    let calls: String = ffi
        .exports
        .iter()
        .zip(&signatures)
        .map(|(e, signature)| {
            let void = e.result == "void";
            let passed: String = (0..e.params.len()).map(|i| format!(", a{i}")).collect();
            format!(
                "\n{} {{\n  ready();\n  if (p->trap != WASM_RT_TRAP_NONE) return{}; /* trapped before: it stays so */\n{}  p->trap = (int32_t)wasm_rt_impl_try();\n  if (p->trap == WASM_RT_TRAP_NONE) {}w2c_{}_{}(&p->m{passed});\n{}}}\n",
                signature,
                if void { "" } else { " 0" },
                if void { String::new() } else { format!("  volatile {} r = 0;\n", c_type(&e.result)) },
                if void { "" } else { "r = " },
                ffi.prefix,
                e.c,
                if void { "" } else { "  return r;\n" },
            )
        })
        .collect();
    let fill = |template: &str| {
        template
            .replace("@set-up@", set_up)
            .replace("@left-out@", &left_out)
            .replace("@memory-h@", memory_h)
            .replace("@memory-c@", &memory_c)
            .replace("@declarations@", &declarations)
            .replace("@init-thread@", if threads { FFI_C_INIT_THREAD } else { "  thread_ready = 1;" })
            .replace(
                "@thread-end@",
                if threads { FFI_C_THREAD_END } else { "  /* this wabt sets up the first thread only, and nothing for it */" },
            )
            .replace("@held@", &held)
            .replace("@calls@", &calls)
            .replace("@command@", COMMAND)
            .replace("@check-host@", if check_host { FFI_H_CHECK_HOST } else { "" })
            .replace("@w@", &ffi.prefix)
            .replace("@N@", &upper)
            .replace("@n@", n)
            .replace("@ranges@", &ranges)
    };
    Ok(Some(FfiFiles { h: fill(FFI_H), c: fill(FFI_C) }))
}

const FFI_H_CHECK_HOST: &str = " --check-host:
 * each value an export is given is checked to be of its type (a u8 at
 * most 255, a bool 0 or 1, a u32#6 below 6), and a call given one that is
 * not traps";

const FFI_H_RANGES: &str = "
 *
 * Ranges (reference 7.2): a ranged type, u32#6, holds only 0 to 5, and
@checks@ The program keeps each result
 * in its range, as long as the caller kept its own. Both keep what lies in
 * the memory a pointer points to, since either may write it.";

const FFI_H_TRUSTED: &str = " * nothing checks it. The caller keeps each argument in its range: one out
 * of its range gives wrong values or a trap.";

const FFI_H_CHECKED: &str = " * the program checks each argument (built with --check-host): one out of
 * its range traps (checked below).";

const FFI_H_MEMORY: &str = r#"/* The program's memory: pointers and slices it gives are offsets into it.
 * The address can change when the memory grows. */
@N@_FFI_API uint8_t* @n@_ffi_memory(@n@_ffi* p);
@N@_FFI_API uint64_t @n@_ffi_memory_size(@n@_ffi* p);
"#;

const FFI_H: &str = r#"/* @n@-ffi.h: the program's exports as plain C functions, for an FFI
 * (dart:ffi, JNI, Swift, ctypes) or C. Written by @command@ lib@check-host@.
 *
 * @n@_ffi_new() makes an instance (NULL if that fails); each export is a
 * function of the instance and the export's own arguments. A call that traps
 * returns 0, and @n@_ffi_trap() says why (0 while the instance has not
 * trapped). The trap stays: every later call of the instance returns 0
 * without running, so checking once after many calls is enough; delete the
 * instance and make a new one to go on. An instance is
 * used by one thread at a time; @set-up@.@left-out@@ranges@
 */
#ifndef @N@_FFI_H_
#define @N@_FFI_H_

#include <stdint.h>

#if defined(_WIN32) && defined(@N@_FFI_DLL)
#define @N@_FFI_API __declspec(dllexport)
#elif defined(__GNUC__) || defined(__clang__)
#define @N@_FFI_API __attribute__((visibility("default")))
#else
#define @N@_FFI_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

typedef struct @n@_ffi @n@_ffi;

@N@_FFI_API @n@_ffi* @n@_ffi_new(void);
@N@_FFI_API void @n@_ffi_delete(@n@_ffi* p);
/* The instance's trap: 0 for none, else wasm2c's code for its first trap */
@N@_FFI_API int32_t @n@_ffi_trap(const @n@_ffi* p);
/* What a trap code means, in English */
@N@_FFI_API const char* @n@_ffi_trap_text(int32_t trap);
/* Frees what the runtime set up for the calling thread. Call it before a
 * thread that called in ends (a worker, an isolate's thread), when its
 * instances are no longer used; a later call on the thread sets it up again. */
@N@_FFI_API void @n@_ffi_thread_end(void);
@memory-h@
@declarations@

#ifdef __cplusplus
}
#endif

#endif
"#;

const FFI_C_INIT_THREAD: &str = r#"  if (!thread_ready) {
    wasm_rt_init_thread();
    thread_ready = 1;
  }"#;

const FFI_C_THREAD_END: &str = r#"  if (!thread_ready) return;
  wasm_rt_free_thread();
  thread_ready = 0;"#;

const FFI_C_MEMORY: &str = r#"
uint8_t* @n@_ffi_memory(@n@_ffi* p) { return w2c_@w@_@memory@(&p->m)->data; }

uint64_t @n@_ffi_memory_size(@n@_ffi* p) { return w2c_@w@_@memory@(&p->m)->size; }
"#;

const FFI_C: &str = r#"/* @n@-ffi.c: see @n@-ffi.h. Written by @command@ lib. */
#include <stdlib.h>
#if defined(_WIN32)
#include <windows.h>
#endif
#include "wasm-rt-impl.h"
#include "@n@.h"
#include "@n@-ffi.h"

struct @n@_ffi {
  w2c_@w@ m;
  int32_t trap;
};

/* (A wabt before 1.0.33 has no WASM_RT_THREAD_LOCAL) */
#ifndef WASM_RT_THREAD_LOCAL
#if defined(_MSC_VER)
#define WASM_RT_THREAD_LOCAL __declspec(thread)
#else
#define WASM_RT_THREAD_LOCAL __thread
#endif
#endif

/* The runtime is set up once per process, and once per other thread that
 * calls in. */
static WASM_RT_THREAD_LOCAL int thread_ready;
static void init_process(void) {
  wasm_rt_init();
  thread_ready = 1;
}
#if defined(_WIN32)
static INIT_ONCE once = INIT_ONCE_STATIC_INIT;
static BOOL CALLBACK init_once(PINIT_ONCE o, PVOID a, PVOID* c) {
  (void)o; (void)a; (void)c;
  init_process();
  return TRUE;
}
#else
#include <pthread.h>
static pthread_once_t once = PTHREAD_ONCE_INIT;
#endif
static void ready(void) {
  if (thread_ready) return;
#if defined(_WIN32)
  InitOnceExecuteOnce(&once, init_once, NULL, NULL);
#else
  pthread_once(&once, init_process);
#endif
@init-thread@
}

/* What the runtime set up for this thread (with guard pages,
 * a signal stack). Not done when a thread ends by itself: the runtime
 * keeps that in thread-local storage, which a platform may free first. */
void @n@_ffi_thread_end(void) {
@thread-end@
}

/* What instantiating allocated before it trapped (a data or element segment
 * that does not fit). Its memories and tables are allocated one by one, into
 * an instance that starts zeroed, so one with no data was not allocated, and
 * is not freed (wasm2c_@w@_free() frees each; with guard pages, a wabt that
 * frees a memory that was never mapped unmaps its reservation from address 0). */
static void free_started(w2c_@w@* m) {
@held@}

@n@_ffi* @n@_ffi_new(void) {
  ready();
  /* volatile: set before wasm_rt_impl_try(), a setjmp, and read after a trap */
  @n@_ffi* volatile p = calloc(1, sizeof(@n@_ffi));
  if (!p) return NULL;
  if (wasm_rt_impl_try() != WASM_RT_TRAP_NONE) {
    free_started(&p->m);
    free(p);
    return NULL;
  }
  wasm2c_@w@_instantiate(&p->m);
  return p;
}

void @n@_ffi_delete(@n@_ffi* p) {
  if (!p) return;
  wasm2c_@w@_free(&p->m);
  free(p);
}

int32_t @n@_ffi_trap(const @n@_ffi* p) { return p->trap; }

const char* @n@_ffi_trap_text(int32_t trap) { return wasm_rt_strerror((wasm_rt_trap_t)trap); }
@memory-c@@calls@"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_c_name_is_made_of_a_file_name() {
        assert_eq!(lib_name("demo"), "demo");
        assert_eq!(lib_name("my-lib.v2"), "my_lib_v2");
        assert_eq!(lib_name("9x-y"), "_9x_y");
        assert_eq!(lib_name(""), "module");
        assert_eq!(lib_name("é😀"), "___");
    }

    #[test]
    fn the_runtime_files_are_told_by_their_names() {
        for file in ["wasm-rt.h", "wasm-rt-impl.c", "wasm-rt-mem-impl-helper.inc", "wasm-rt_x.h"] {
            assert!(runtime_file(file), "{file}");
        }
        for file in ["wasm-rt.txt", "wasm-rt.h.orig", "wasm-rt.d.h", "simde.h", "wasm-rt", "xwasm-rt.h"] {
            assert!(!runtime_file(file), "{file}");
        }
        let text = "#include <stdio.h>\n#include \"wasm-rt.h\"\n  #include \"wasm-rt-no.h\"\n#include \"wasm-rt-exceptions.h\" // here\n#include \"other.h\"\n";
        assert_eq!(includes_of(text), ["wasm-rt.h", "wasm-rt-exceptions.h"]);
    }

    #[test]
    fn paths_are_joined_as_text() {
        assert_eq!(join(&["/usr/bin", "..", "wasm2c"]), "/usr/wasm2c");
        assert_eq!(join(&["./alib", "README.md"]), "alib/README.md");
        assert_eq!(join(&["out/", "a.c"]), "out/a.c");
        assert_eq!(join(&["..", "x"]), "../x");
        assert_eq!(join(&[".", "."]), ".");
        assert_eq!(dirname("/usr/bin/wasm2c"), "/usr/bin");
        assert_eq!(dirname("/wasm2c"), "/");
    }

    #[test]
    fn the_checks_are_taken_out_of_the_modules_code() {
        let c = "#if WASM_RT_MEMCHECK_GUARD_PAGES\n#define MEMCHECK_DEFAULT32(mem, a, t)\n#else\n#define MEMCHECK_DEFAULT32(mem, a, t) RANGE_CHECK(mem, a, sizeof(t))\n#endif\n#if WASM_RT_MEMCHECK_GUARD_PAGES\nstatic int other;\n#endif\n";
        let out = uncheck_memory(c).unwrap();
        assert!(out.starts_with(
            "#if 1 /* ents lib --checks none: no check on loads and stores */\n#define MEMCHECK_DEFAULT32(mem, a, t)\n#else\n"
        ));
        assert!(out.ends_with("#endif\n#if WASM_RT_MEMCHECK_GUARD_PAGES\nstatic int other;\n#endif\n"));
        assert_eq!(
            uncheck_memory("int x;\n"),
            Err(LibError(
                "--checks none: this wasm2c's output has no MEMCHECK macro to take out; use --checks bounds or guard".to_string()
            ))
        );
    }

    const HEADER: &str = "typedef struct w2c_my__lib {\n  struct w2c_env* w2c_env_instance;\n  wasm_rt_memory_t w2c_memory;\n  wasm_rt_funcref_table_t w2c_T0;\n  u32 w2c_g0;\n} w2c_my__lib;\n\nvoid wasm2c_my__lib_instantiate(w2c_my__lib*);\nvoid wasm2c_my__lib_free(w2c_my__lib*);\n\n/* export: 'memory' */\nwasm_rt_memory_t* w2c_my__lib_memory(w2c_my__lib* instance);\n\n/* export: 'add' */\nu32 w2c_my__lib_add(w2c_my__lib*, u32, u64);\n\n/* export: 'go' */\nvoid w2c_my__lib_go(w2c_my__lib*);\n\n/* export: 'pair' */\nstruct wasm_multi_ii w2c_my__lib_pair(w2c_my__lib*, f32);\n\n/* export: 'ref' */\nf64 w2c_my__lib_ref(w2c_my__lib*, wasm_rt_externref_t);\n";

    #[test]
    fn the_exports_are_read_from_the_header() {
        let ffi = ffi_exports("my_lib", HEADER);
        assert_eq!(ffi.prefix, "my__lib");
        assert!(!ffi.imports);
        assert_eq!(ffi.memory.as_deref(), Some("memory"));
        let export = |nth: usize, c: &str, result: &str, params: &[&str]| FfiExport {
            c: c.to_string(),
            nth,
            result: result.to_string(),
            params: params.iter().map(|p| p.to_string()).collect(),
        };
        assert_eq!(ffi.exports, [export(0, "add", "u32", &["u32", "u64"]), export(1, "go", "void", &[])]);
        assert_eq!(ffi.skipped, ["pair", "ref"]);
        assert_eq!(
            ffi.held,
            [
                HeldField { field: "w2c_memory".to_string(), free: "wasm_rt_free_memory" },
                HeldField { field: "w2c_T0".to_string(), free: "wasm_rt_free_funcref_table" }
            ]
        );
        let imports = HEADER.replace("instantiate(w2c_my__lib*)", "instantiate(w2c_my__lib*, struct w2c_env*)");
        assert!(ffi_exports("my_lib", &imports).imports);
        assert!(ffi_files("my_lib", &imports, true, &[], false).unwrap().is_none());
    }

    #[test]
    fn the_ffi_layer_wraps_each_export() {
        let files = ffi_files("my_lib", HEADER, true, &[], false).unwrap().unwrap();
        assert!(files.h.contains(
            "MY_LIB_FFI_API uint32_t my_lib_add(my_lib_ffi* p, uint32_t a0, uint64_t a1);\nMY_LIB_FFI_API void my_lib_go(my_lib_ffi* p);\n"
        ));
        assert!(files.h.contains(" * Left out (an argument or result that is no number, or more than one\n * result): pair, ref.\n */"));
        assert!(files.h.contains("MY_LIB_FFI_API uint8_t* my_lib_ffi_memory(my_lib_ffi* p);"));
        assert!(files.c.contains("  if (m->w2c_memory.data) wasm_rt_free_memory(&m->w2c_memory);\n  if (m->w2c_T0.data) wasm_rt_free_funcref_table(&m->w2c_T0);\n}\n"));
        assert!(files.c.contains(
            "uint64_t my_lib_ffi_memory_size(my_lib_ffi* p) { return w2c_my__lib_memory(&p->m)->size; }\n\nuint32_t my_lib_add("
        ));
        assert!(files.c.ends_with(
            "\nvoid my_lib_go(my_lib_ffi* p) {\n  ready();\n  if (p->trap != WASM_RT_TRAP_NONE) return; /* trapped before: it stays so */\n  p->trap = (int32_t)wasm_rt_impl_try();\n  if (p->trap == WASM_RT_TRAP_NONE) w2c_my__lib_go(&p->m);\n}\n"
        ));
        let old = ffi_files("my_lib", HEADER, false, &[], false).unwrap().unwrap();
        assert!(old.c.contains("#endif\n  thread_ready = 1;\n}\n"));
        let own = HEADER.replace("w2c_my__lib_go(", "w2c_my__lib_ffi_new(");
        assert_eq!(
            ffi_files("my_lib", &own, true, &[], false).err(),
            Some(LibError("the export ffi_new has the name of a function of the FFI layer (my_lib_ffi_new)".to_string()))
        );
    }

    /// Two mistakes of the released command (#986, #987).
    #[test]
    fn a_name_ends_no_comment_and_a_brand_alone_is_no_range() {
        let header = "void wasm2c_m_instantiate(w2c_m*);\n\n/* export: 'a*\\2Fb' */\nu32 w2c_m_a0x2A0x2Fb(w2c_m*, u32);\n";
        let ranged = Range { path: "i".into(), ty: "u32#3".into(), most: 2, side: Side::Taken, at: vec![0], memory: false };
        let export = Shared {
            name: "a*/b".into(),
            from: None,
            held: Held::Func { takes: vec![Some(Branded { name: "Id".into(), file: "m.ents".into() })], gives: vec![None] },
            ranges: vec![ranged],
        };
        let files = ffi_files("m", header, true, std::slice::from_ref(&export), false).unwrap().unwrap();
        assert!(files.h.contains(
            " * the memory a pointer points to, since either may write it.\n *   m_a0x2A0x2Fb (export \"a*\\2Fb\"): a0 (i) in 0..2 (u32#3), kept by the caller\n */\n"
        ));
        assert!(files.h.contains("\ntypedef uint32_t m_Id;\nM_FFI_API uint32_t m_a0x2A0x2Fb(m_ffi* p, m_Id a0);\n"));
        // (an import is none of the header's functions)
        let import =
            Shared { name: "log".into(), from: Some("env".into()), held: Held::Func { takes: vec![None], gives: vec![] }, ranges: vec![] };
        let export_alone = ffi_files("m", header, true, &[import, export.clone()], false).unwrap().unwrap();
        assert_eq!(export_alone.h, files.h);
        // (two files each have an `Id`)
        let mut two = export.clone();
        let of = |file: &str| Some(Branded { name: "Id".into(), file: file.into() });
        two.held = Held::Func { takes: vec![of("m.ents")], gives: vec![of("my-ids.ents")] };
        let two = ffi_files("m", header, true, &[two], false).unwrap().unwrap();
        let said = "typedef uint32_t m_my_ids_Id;\ntypedef uint32_t m_m_Id;\nM_FFI_API m_my_ids_Id m_a0x2A0x2Fb(m_ffi* p, m_m_Id a0);\n";
        assert!(two.h.contains(said));
        // (and C has one name for what two files may be called)
        let mut two = export.clone();
        two.held = Held::Func { takes: vec![of("my_ids.ents")], gives: vec![of("my-ids.ents")] };
        let two = ffi_files("m", header, true, &[two], false).unwrap().unwrap();
        assert!(two.h.contains("M_FFI_API m_my_ids_Id_ m_a0x2A0x2Fb(m_ffi* p, m_my_ids_Id a0);\n"));
        // (C has one name for a type and a function)
        let same = ffi_files("m", &header.replace("a0x2A0x2Fb(", "Id("), true, std::slice::from_ref(&export), false);
        assert_eq!(same.err(), Some(LibError("the export Id has the name of the C type of a brand (m_Id)".to_string())));

        let wasm2c = Wasm2c { bin: "".into(), version: "".into(), runtime: Vec::new() };
        let readme = |export: &Shared| {
            let o = LibOptions {
                name: "m",
                out_dir: "",
                checks: Checks::Auto,
                wasm2c: &wasm2c,
                version: "",
                build: Build::Debug,
                shared: std::slice::from_ref(export),
                check_host: false,
            };
            readme_text(&o, true).unwrap()
        };
        assert!(readme(&export)
            .contains("|---|---|---|---|---|\n| export `a*/b` | `i` | argument 0 | 0..2 (`u32#3`) | the host |\n\n## From C\n"));
        assert!(!readme(&Shared { ranges: Vec::new(), ..export }).contains("## Ranges"));
    }
}
