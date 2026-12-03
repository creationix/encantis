//! The executable spec (`spec/*.md` and the marked regions of
//! `docs/encantis.md`, by the rules of `spec/README.md`) run on the new
//! compiler. It is the progress bar of the rewrite: how many cases of each
//! chapter pass. `passing.txt` lists the cases that pass, and the test fails
//! when one of them stops passing.

use std::panic::{catch_unwind, AssertUnwindSafe};

use ents_driver::{analyse, build, BuildOptions, StartRule};

/// A fenced block of a spec file
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub lang: String,
    pub meta: String,
    pub content: String,
    /// The line of its opening fence, 1-based
    pub line: usize,
    /// In a `spec:begin compile` region
    pub compile: bool,
}

/// One case: a source block and the expectation blocks after it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    /// The chapter it is in: the last `## ` heading
    pub chapter: String,
    /// The section it is in: the last heading of any level
    pub section: String,
    pub block: Block,
    pub expectations: Vec<Block>,
}

impl Case {
    /// What the case is called in `passing.txt`: the file, and a hash of the
    /// source and what it expects, so an edit elsewhere in the file keeps it
    pub fn id(&self, file: &str) -> String {
        let mut h: u64 = 0xcbf29ce484222325;
        let mut feed = |s: &str| {
            for b in s.bytes().chain(std::iter::once(0)) {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x100000001b3);
            }
        };
        feed(&self.block.meta);
        feed(&self.block.content);
        feed(if self.block.compile { "compile" } else { "" });
        for e in &self.expectations {
            feed(&e.lang);
            feed(&e.meta);
            feed(&e.content);
        }
        format!("{file} {h:016x}")
    }

    /// `file:line Rule: first line`
    pub fn name(&self, file: &str) -> String {
        let first = self.block.content.trim().split('\n').next().unwrap_or("");
        let rule = if self.block.meta.is_empty() { "Module" } else { &self.block.meta };
        format!("{file}:{} {rule}: {first}", self.block.line)
    }
}

/// `/^```(\S*)\s*(.*)$/`
fn fence(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix("```")?;
    let lang_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    Some((&rest[..lang_end], rest[lang_end..].trim()))
}

/// `<!-- spec:begin -->`, `<!-- spec:begin compile -->`, `<!-- spec:end -->`:
/// whether it begins, and whether it compiles
fn marker(trimmed: &str) -> Option<(bool, bool)> {
    let rest = trimmed.strip_prefix("<!--")?.trim_start().strip_prefix("spec:")?;
    let (begin, rest) = match rest.strip_prefix("begin") {
        Some(rest) => (true, rest),
        None => (false, rest.strip_prefix("end")?),
    };
    let rest = rest.trim_start();
    let (compile, rest) = match rest.strip_prefix("compile") {
        Some(rest) => (true, rest),
        None => (false, rest),
    };
    (rest.trim_start() == "-->").then_some((begin, compile))
}

fn starts_like_a_marker(trimmed: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix("<!--") else { return false };
    let rest = rest.trim_start();
    rest.get(..4).is_some_and(|w| w.eq_ignore_ascii_case("spec")) && !rest[4..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let rest = line.trim_start_matches('#');
    let level = line.len() - rest.len();
    if level == 0 || !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some((level, rest.trim()))
}

/// A spec file's cases. With `regions_only`, only the blocks between the
/// markers count (the reference). A wrong marker is an error.
pub fn read_spec(md: &str, regions_only: bool) -> Result<Vec<Case>, String> {
    let md = md.replace("\r\n", "\n");
    let mut cases: Vec<Case> = Vec::new();
    let mut chapter = String::from("(top)");
    let mut section = String::from("(top)");
    let mut open: Option<(String, String, usize, Vec<&str>)> = None;
    let mut region: Option<(bool, usize)> = None;
    for (i, line) in md.split('\n').enumerate() {
        if let Some((lang, meta, start, lines)) = &mut open {
            if line.starts_with("```") {
                let block = Block { lang: lang.clone(), meta: meta.clone(), content: lines.join("\n"), line: *start, compile: region.is_some_and(|r| r.0) };
                if region.is_some() || !regions_only {
                    if block.lang == "ents" && block.meta != "same-wasm" {
                        cases.push(Case { chapter: chapter.clone(), section: section.clone(), block, expectations: Vec::new() });
                    } else if let Some(last) = cases.last_mut() {
                        last.expectations.push(block);
                    }
                }
                open = None;
            } else {
                lines.push(line);
            }
            continue;
        }
        if let Some((lang, meta)) = fence(line) {
            open = Some((lang.to_string(), meta.to_string(), i + 1, Vec::new()));
            continue;
        }
        let trimmed = line.trim();
        match marker(trimmed) {
            Some((true, compile)) => {
                if let Some((_, at)) = region {
                    return Err(format!("line {}: spec:begin inside the region opened at line {at}", i + 1));
                }
                region = Some((compile, i + 1));
            }
            Some((false, false)) => {
                if region.is_none() {
                    return Err(format!("line {}: spec:end without a spec:begin", i + 1));
                }
                region = None;
            }
            _ if starts_like_a_marker(trimmed) => return Err(format!("line {}: not a spec marker: {trimmed}", i + 1)),
            _ => {}
        }
        if let Some((level, title)) = heading(line) {
            section = title.to_string();
            if level <= 2 {
                chapter = title.to_string();
            }
            // A source's expectations end at a heading
            cases.push(Case { chapter: String::new(), section: String::new(), block: Block { lang: String::new(), meta: String::new(), content: String::new(), line: 0, compile: false }, expectations: Vec::new() });
        }
    }
    if let Some((_, at)) = region {
        return Err(format!("line {at}: spec:begin without a spec:end"));
    }
    cases.retain(|c| c.block.line != 0);
    Ok(cases)
}

/// What a case that holds gave
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// It was compiled and validated
    pub compiled: bool,
    /// How many of its tests ran (and passed)
    pub tests: usize,
    /// `json ast` blocks not compared: the new compiler has no JSON AST
    /// (docs/compiler-design.md, 4.3)
    pub asts_skipped: usize,
}

/// Runs a module's tests: the titles of those that failed
pub type TestRunner = dyn Fn(&[u8], &[(String, String)]) -> Result<Vec<String>, String>;

fn module_imports_source(text: &str) -> bool {
    // A module that names another source file, which a block cannot give
    text.lines().any(|l| {
        let l = l.trim_start();
        l.starts_with("import \"./") || l.starts_with("import \"../")
    })
}

fn has_tests(text: &str) -> bool {
    text.lines().any(|l| l.trim_start().starts_with("test ") || l.trim_start().starts_with("test{"))
}

/// Runs one case; the message is why it fails
pub fn run_case(case: &Case, run_tests: Option<&TestRunner>) -> Result<Held, String> {
    catch_unwind(AssertUnwindSafe(|| run_case_inner(case, run_tests))).unwrap_or_else(|payload| {
        let message = payload.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| payload.downcast_ref::<String>().cloned()).unwrap_or_default();
        Err(format!("the compiler panicked: {message}"))
    })
}

fn run_case_inner(case: &Case, run_tests: Option<&TestRunner>) -> Result<Held, String> {
    let block = &case.block;
    let rule_name = if block.meta.is_empty() { "Module" } else { block.meta.as_str() };
    let rule = StartRule::from_name(rule_name).ok_or_else(|| format!("no grammar rule '{rule_name}'"))?;
    let analysis = analyse(&block.content, rule);
    let errors: Vec<String> = analysis.problems.iter().map(|p| p.message.clone()).collect();

    let error_block = case.expectations.iter().find(|e| e.lang == "errors");
    if let Some(error_block) = error_block {
        let wanted: Vec<&str> = error_block.content.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect();
        if errors.len() != wanted.len() {
            return Err(format!("{} errors where {} are expected:\n{}", errors.len(), wanted.len(), errors.join("\n")));
        }
        for (error, wanted) in errors.iter().zip(wanted) {
            if !error.contains(wanted) {
                return Err(format!("the error\n  {error}\nhas no\n  {wanted}"));
            }
        }
    } else if !errors.is_empty() {
        return Err(format!("{} errors where none is expected:\n{}", errors.len(), errors.join("\n")));
    }
    let mut held = Held { asts_skipped: case.expectations.iter().filter(|e| e.lang == "json" && e.meta.eq_ignore_ascii_case("ast")).count(), ..Held::default() };

    let twin = case.expectations.iter().find(|e| e.lang == "ents" && e.meta == "same-wasm");
    let compiles = rule == StartRule::Module && error_block.is_none() && !module_imports_source(&block.content);
    if twin.is_none() && !(block.compile && compiles) {
        return Ok(held);
    }
    let plain = build(&analysis, BuildOptions::default()).map_err(|p| p.iter().map(|p| p.message.clone()).collect::<Vec<_>>().join("\n"))?;
    held.compiled = true;
    if block.compile && has_tests(&block.content) {
        let built = build(&analysis, BuildOptions { tests: true }).map_err(|p| p.iter().map(|p| p.message.clone()).collect::<Vec<_>>().join("\n"))?;
        if built.tests.is_empty() {
            return Err("has test blocks, and none ran".to_string());
        }
        if let Some(run) = run_tests {
            let failed = run(&built.wasm, &built.tests)?;
            if !failed.is_empty() {
                return Err(format!("{} of its {} tests failed: {}", failed.len(), built.tests.len(), failed.join(", ")));
            }
            held.tests = built.tests.len();
        }
    }
    if let Some(twin) = twin {
        let other = ents_driver::compile(&twin.content, BuildOptions::default()).map_err(|p| format!("the same-wasm block at line {}: {}", twin.line, p.iter().map(|p| p.message.clone()).collect::<Vec<_>>().join("\n")))?;
        if other.wasm != plain.wasm {
            let a = ents_driver::to_wat(&plain.wasm).unwrap_or_default();
            let b = ents_driver::to_wat(&other.wasm).unwrap_or_default();
            return Err(format!("it and the same-wasm block at line {} compile to different modules:\n{a}\n{b}", twin.line));
        }
    }
    Ok(held)
}

/// The test runner of the test host: the tests of a module in order, on one
/// instance
#[cfg(feature = "run")]
pub fn host_runner() -> Box<TestRunner> {
    use ents_cli::test_host::{create_test_host, engine_with_stack, message_of};
    use ents_cli::wasmtime::{Module, Val};
    Box::new(|wasm: &[u8], tests: &[(String, String)]| {
        let engine = engine_with_stack(Some(2 << 20)).map_err(|e| message_of(&e))?;
        let module = Module::new(&engine, wasm).map_err(|e| message_of(&e))?;
        let mut failed = Vec::new();
        // One instance, the tests in order, as `encantis test` runs them
        let mut host = create_test_host(&engine, &module, Some(Box::new(|_, _| {})), &[]).map_err(|e| message_of(&e))?;
        let instance = host.instantiate(&module).map_err(|e| format!("the module did not start: {}", message_of(&e)))?;
        for (export, title) in tests {
            let passed = instance.get_func(&mut host.store, export).is_some_and(|func| {
                let mut results = vec![Val::I32(0); func.ty(&host.store).results().len()];
                func.call(&mut host.store, &[], &mut results).is_ok()
            });
            if !passed {
                failed.push(title.clone());
            }
        }
        Ok(failed)
    })
}

/// The spec files, from the repository's root: `spec/*.md`, then the
/// reference (regions only)
pub fn spec_files(root: &std::path::Path) -> Vec<(String, bool)> {
    let mut files: Vec<(String, bool)> = std::fs::read_dir(root.join("spec"))
        .map(|d| {
            d.filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|f| f.ends_with(".md") && f != "README.md")
                .map(|f| (format!("spec/{f}"), false))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files.push(("docs/encantis.md".to_string(), true));
    files
}

/// The outcome of every case of the spec
pub struct Report {
    /// (file, case, outcome)
    pub results: Vec<(String, Case, Result<Held, String>)>,
    pub file_errors: Vec<String>,
}

pub fn run_all(root: &std::path::Path, run_tests: Option<&TestRunner>) -> Report {
    let mut results = Vec::new();
    let mut file_errors = Vec::new();
    for (file, regions_only) in spec_files(root) {
        let md = std::fs::read_to_string(root.join(&file)).unwrap_or_default();
        match read_spec(&md, regions_only) {
            Ok(cases) => {
                for case in cases {
                    let outcome = run_case(&case, run_tests);
                    results.push((file.clone(), case, outcome));
                }
            }
            Err(e) => file_errors.push(format!("{file}: {e}")),
        }
    }
    Report { results, file_errors }
}

impl Report {
    /// Cases passing, per file and chapter: the progress bar
    pub fn table(&self) -> String {
        let mut rows: Vec<(String, usize, usize)> = Vec::new();
        for (file, case, outcome) in &self.results {
            let key = if file == "docs/encantis.md" { format!("encantis.md: {}", case.chapter) } else { file.trim_start_matches("spec/").to_string() };
            match rows.iter_mut().find(|r| r.0 == key) {
                Some(r) => {
                    r.2 += 1;
                    r.1 += usize::from(outcome.is_ok());
                }
                None => rows.push((key, usize::from(outcome.is_ok()), 1)),
            }
        }
        let width = rows.iter().map(|r| r.0.chars().count()).max().unwrap_or(0);
        let mut out = String::new();
        let (mut pass, mut total) = (0, 0);
        for (key, p, t) in &rows {
            let pad = width - key.chars().count();
            out.push_str(&format!("{key}{} {p:>4} / {t:<4} {}\n", " ".repeat(pad), bar(*p, *t)));
            pass += p;
            total += t;
        }
        let compiled = self.results.iter().filter(|r| matches!(&r.2, Ok(h) if h.compiled)).count();
        let tests: usize = self.results.iter().filter_map(|r| r.2.as_ref().ok().map(|h| h.tests)).sum();
        let asts: usize = self.results.iter().filter_map(|r| r.2.as_ref().ok().map(|h| h.asts_skipped)).sum();
        out.push_str(&format!("\n{pass} of {total} cases pass ({compiled} compiled, {tests} tests run, {asts} json ast blocks not compared)\n"));
        out
    }
}

fn bar(p: usize, t: usize) -> String {
    let n = (p * 20 + t / 2).checked_div(t).unwrap_or(0);
    format!("[{}{}]", "#".repeat(n), ".".repeat(20 - n))
}

/// The differential run (docs/compiler-design.md, section 10): each module
/// of the spec that the new compiler takes whole (no part of it refused as
/// not supported yet) is given to the port's `encantis` command as well.
/// Both must accept it or both refuse it, and where both accept it, each of
/// its tests must pass in both or fail in both. Each disagreement is one
/// line of the result.
pub fn differential(root: &std::path::Path, encantis: &std::path::Path, run_tests: Option<&TestRunner>) -> Result<(usize, Vec<String>), String> {
    let dir = std::env::temp_dir().join(format!("ents-diff-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut compared = 0;
    let mut disagree = Vec::new();
    for (file, regions_only) in spec_files(root) {
        let md = std::fs::read_to_string(root.join(&file)).unwrap_or_default();
        let Ok(cases) = read_spec(&md, regions_only) else { continue };
        for case in cases {
            let block = &case.block;
            if !block.meta.is_empty() || module_imports_source(&block.content) {
                continue;
            }
            let analysis = analyse(&block.content, StartRule::Module);
            if analysis.problems.iter().any(|p| p.message.contains("not supported by the new compiler")) {
                continue;
            }
            let path = dir.join("case.ents");
            std::fs::write(&path, &block.content).map_err(|e| e.to_string())?;
            let ours_ok = analysis.problems.is_empty();
            let check = std::process::Command::new(encantis).arg("check").arg(&path).output().map_err(|e| format!("{}: {e}", encantis.display()))?;
            let theirs_ok = check.status.success();
            compared += 1;
            let name = case.name(&file);
            if ours_ok != theirs_ok {
                let said = if ours_ok { String::from_utf8_lossy(&check.stdout).to_string() + &String::from_utf8_lossy(&check.stderr) } else { analysis.problems.iter().map(|p| p.message.clone()).collect::<Vec<_>>().join("; ") };
                disagree.push(format!("{name}: {} (it says: {})", if ours_ok { "the port refuses it, the new compiler accepts it" } else { "the new compiler refuses it, the port accepts it" }, said.trim().replace('\n', "; ")));
                continue;
            }
            let Some(run) = run_tests else { continue };
            if !ours_ok || !has_tests(&block.content) {
                continue;
            }
            let ours = match build(&analysis, BuildOptions { tests: true }) {
                Ok(built) => match run(&built.wasm, &built.tests) {
                    Ok(failed) => built.tests.iter().map(|(_, t)| (t.clone(), !failed.contains(t))).collect::<Vec<_>>(),
                    Err(m) => {
                        disagree.push(format!("{name}: the new compiler's module does not run: {m}"));
                        continue;
                    }
                },
                Err(p) => {
                    disagree.push(format!("{name}: the new compiler does not build it: {}", p.iter().map(|p| p.message.clone()).collect::<Vec<_>>().join("; ")));
                    continue;
                }
            };
            let test = std::process::Command::new(encantis).arg("test").arg(&path).output().map_err(|e| e.to_string())?;
            let out = String::from_utf8_lossy(&test.stdout);
            let theirs: Vec<(String, bool)> = out
                .lines()
                .filter_map(|l| {
                    let l = l.trim_start();
                    l.strip_prefix("pass: ").map(|t| (t.to_string(), true)).or_else(|| l.strip_prefix("FAIL: ").map(|t| (t.to_string(), false)))
                })
                .collect();
            if ours != theirs {
                let show = |v: &[(String, bool)]| v.iter().map(|(t, p)| format!("{}{t}", if *p { "" } else { "FAIL " })).collect::<Vec<_>>().join(", ");
                disagree.push(format!("{name}: the tests differ: new [{}], port [{}]", show(&ours), show(&theirs)));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    Ok((compared, disagree))
}
