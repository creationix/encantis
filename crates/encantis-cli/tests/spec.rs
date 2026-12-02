//! Runs the markdown spec files of `spec/`, and the regions of the language
//! reference (`docs/encantis.md`) that are marked as spec: the port of
//! `spec/spec.test.ts`, rule for rule. See `spec/README.md` for the format.
//!
//! Every case that fails is listed, by `file:line`, in one run. What
//! spec.test.ts has and this has not: `UPDATE_SPEC=1`, which rewrites the
//! `json ast` blocks (the TypeScript runner writes them).
//!
//! Without the `run` feature a module's `test` blocks are built and
//! validated, and not run.

mod support;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use encantis_cli::wasm::wat_to_wasm;
use encantis_compiler::ast::{Declaration, Module};
use encantis_compiler::ast_json::{module_to_spec_json, node_to_spec_json};
use encantis_compiler::checker::{typecheck, TypecheckOptions};
use encantis_compiler::codegen::module_to_wat;
use encantis_compiler::loader::is_source_import;
use encantis_compiler::parser::{parse, ParseOptions};
use serde_json::Value;

use support::{panic_message, read, repo, with_stack};

// compile: the block is in a region whose accepted modules are also compiled.
// start/end are the byte range of the block's content in the file.
#[derive(Clone, Debug)]
struct Block {
    lang: String,
    meta: String,
    content: String,
    start: usize,
    end: usize,
    line: usize,
    compile: bool,
}

struct Section {
    title: String,
    blocks: Vec<Block>,
}

// What JavaScript's `\s` and `trim()` take for a space
fn js_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(js_space)
}

// What JavaScript's `.` does not match
fn has_line_end(s: &str) -> bool {
    s.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
}

// /^```(\S*)\s*(.*)$/: the language and the rest, not yet trimmed
fn fence(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix("```")?;
    let lang_end = rest.find(js_space).unwrap_or(rest.len());
    let after = rest[lang_end..].trim_start_matches(js_space);
    (!has_line_end(after)).then_some((&rest[..lang_end], after))
}

// /^<!--\s*spec:(begin|end)\s*(compile)?\s*-->$/: whether it begins, and
// whether it says `compile`
fn marker(trimmed: &str) -> Option<(bool, bool)> {
    let rest = trimmed.strip_prefix("<!--")?.trim_start_matches(js_space).strip_prefix("spec:")?;
    let (begin, rest) = match rest.strip_prefix("begin") {
        Some(rest) => (true, rest),
        None => (false, rest.strip_prefix("end")?),
    };
    let rest = rest.trim_start_matches(js_space);
    let (compile, rest) = match rest.strip_prefix("compile") {
        Some(rest) => (true, rest),
        None => (false, rest),
    };
    (rest.trim_start_matches(js_space) == "-->").then_some((begin, compile))
}

// /^<!--\s*spec\b/i
fn starts_like_a_marker(trimmed: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix("<!--") else { return false };
    let rest = rest.trim_start_matches(js_space);
    let Some(word) = rest.get(..4) else { return false };
    word.eq_ignore_ascii_case("spec") && !rest[4..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
}

// /^#+\s+(.*)$/
fn heading(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches('#');
    if rest.len() == line.len() || !rest.starts_with(js_space) {
        return None;
    }
    let title = rest.trim_start_matches(js_space);
    (!has_line_end(title)).then_some(title)
}

// Split a markdown file into sections (by heading) of fenced code blocks.
// With regions_only, only the blocks between a `<!-- spec:begin -->` line and
// the next `<!-- spec:end -->` line count; `<!-- spec:begin compile -->` also
// marks them to be compiled, in any file.
//
// A marker is an HTML comment, which nothing shows when it is wrong: a
// misspelt one would take its examples out of the test run without a sound.
// So a comment that starts with `spec` and is not one of the three markers, a
// begin inside a region and a begin or end without its partner are errors.
fn read_spec(md: &str, regions_only: bool) -> Result<Vec<Section>, String> {
    struct Open {
        lang: String,
        meta: String,
        start: usize,
        line: usize,
        compile: bool,
    }
    struct Region {
        compile: bool,
        line: usize,
    }
    let mut sections = vec![Section { title: "(top)".to_string(), blocks: Vec::new() }];
    let mut offset = 0;
    let mut open: Option<Open> = None;
    let mut region: Option<Region> = None;
    for (i, line) in md.split('\n').enumerate() {
        let line_end = offset + line.len() + 1;
        if let Some(block) = &open {
            if line.starts_with("```") {
                // As String.prototype.slice: a range past the end is cut
                let start = block.start.min(md.len());
                let end = block.start.max(offset.saturating_sub(1)).min(md.len());
                if region.is_some() || !regions_only {
                    let Open { lang, meta, start: _, line, compile } = open.take().unwrap();
                    sections.last_mut().unwrap().blocks.push(Block { lang, meta, content: md[start..end.max(start)].to_string(), start, end, line, compile });
                }
                open = None;
            }
        } else if let Some((lang, meta)) = fence(line) {
            open = Some(Open { lang: lang.to_string(), meta: js_trim(meta).to_string(), start: line_end, line: i + 1, compile: region.as_ref().is_some_and(|r| r.compile) });
        } else {
            let trimmed = js_trim(line);
            match marker(trimmed) {
                Some((true, compile)) => {
                    if let Some(region) = &region {
                        return Err(format!("line {}: spec:begin inside the region opened at line {}", i + 1, region.line));
                    }
                    region = Some(Region { compile, line: i + 1 });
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
            if let Some(title) = heading(line) {
                sections.push(Section { title: title.to_string(), blocks: Vec::new() });
            }
        }
        offset = line_end;
    }
    if let Some(region) = region {
        return Err(format!("line {}: spec:begin without a spec:end", region.line));
    }
    sections.retain(|s| !s.blocks.is_empty());
    Ok(sections)
}

// An `ents` block is a source, unless it says what the source before it must
// compile to.
fn is_source(block: &Block) -> bool {
    block.lang == "ents" && block.meta != "same-wasm"
}

// Whether a module names another source file, which a block can't provide.
fn has_source_import(module: &Module) -> bool {
    module.decls.iter().any(|d| matches!(d, Declaration::Import(import) if is_source_import(&import.module)))
}

fn has_tests(module: &Module) -> bool {
    module.decls.iter().any(|d| matches!(d, Declaration::Test(_)))
}

// A spec file is read line by line, and a checkout may have CRLF line ends
// (git on Windows): a fence with a word after its language was not seen as
// one, and its closing fence then opened a block that swallowed the markers.
fn read_text(file: &str) -> String {
    read(file).replace("\r\n", "\n")
}

// The WAT of one module given as source text, checked without its tests as
// `encantis compile` does (`watOfSource` of test-utils.ts).
fn wat_of_source(source: &str) -> Result<String, String> {
    let parsed = parse(source, &ParseOptions { file_path: None, start_rule: None });
    let module = match parsed.module {
        Some(module) if parsed.errors.is_empty() => Rc::new(module),
        _ => return Err(format!("Parse errors:\n{}", parsed.errors.iter().map(|e| e.message.as_str()).collect::<Vec<_>>().join("\n"))),
    };
    let check = typecheck(&module, Some(&TypecheckOptions { include_tests: Some(false), ..TypecheckOptions::default() }));
    if !check.errors.is_empty() {
        return Err(format!("Type errors:\n{}", check.errors.iter().map(|e| e.message.as_str()).collect::<Vec<_>>().join("\n")));
    }
    module_to_wat(&module, &check).map_err(|e| e.message().to_string())
}

// WAT to a validated binary (`wasmOfWat`)
fn wasm_of_wat(wat: &str, name: &str) -> Result<Vec<u8>, String> {
    wat_to_wasm(wat).map_err(|e| format!("{name}: {e}"))
}

struct TestRun {
    ran: Vec<String>,
    failed: Vec<String>,
}

// Builds one module given as source text with its tests and runs them, as
// `encantis test` does (`runTestsOfSource`). The titles of the tests that ran
// and of those that failed, or why the module does not load, check, validate
// or start. The module is a file by itself: it can import no other.
fn run_tests_of_source(source: &str) -> Result<TestRun, String> {
    use encantis_compiler::checker::typecheck_program;
    use encantis_compiler::codegen::{checker_modules, program_to_wat_with_tests};
    use encantis_compiler::loader::{load_module, LoadOptions};

    let path = "/module.ents";
    let load = load_module(path, LoadOptions { include_tests: true }, &|asked: &str| (asked == path).then(|| source.to_string()));
    if !load.errors.is_empty() {
        return Err(format!("Load errors:\n{}", load.errors.iter().map(|e| e.message.as_str()).collect::<Vec<_>>().join("\n")));
    }
    let options = TypecheckOptions { include_tests: Some(true), ..TypecheckOptions::default() };
    let check = typecheck_program(&checker_modules(&load.modules), path, Some(&options));
    if !check.errors.is_empty() {
        return Err(format!("Type errors:\n{}", check.errors.iter().map(|e| e.message.as_str()).collect::<Vec<_>>().join("\n")));
    }
    let program = program_to_wat_with_tests(&load.modules, &check.results, path, None).map_err(|e| e.message().to_string())?;
    let bytes = wasm_of_wat(&program.wat, "test.wat")?;
    let failed = failed_tests(&program, &bytes)?;
    Ok(TestRun { ran: program.test_titles, failed })
}

// The titles of the tests of a test build that fail on the test host
#[cfg(feature = "run")]
fn failed_tests(program: &encantis_compiler::codegen::TestProgram, bytes: &[u8]) -> Result<Vec<String>, String> {
    use encantis_cli::test_host::{create_test_host, engine_with_stack, message_of, StandIn};
    use encantis_cli::wasmtime::{Engine, Module, Val};
    use std::sync::OnceLock;

    // As the command: a module may use 2 MiB of stack
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    let engine = ENGINE.get_or_init(|| engine_with_stack(Some(2 << 20)).expect("the wasm engine starts"));
    let stand_ins: Vec<StandIn> = program.stand_ins.iter().map(|g| StandIn { module: g.module.clone(), name: g.name.clone() }).collect();
    let module = Module::new(engine, bytes).map_err(|e| message_of(&e))?;
    let mut host = create_test_host(engine, &module, Some(Box::new(|_, _| {})), &stand_ins).map_err(|e| message_of(&e))?;
    let instance = host.instantiate(&module).map_err(|e| format!("the module did not start: {}", message_of(&e)))?;
    let mut failed = Vec::new();
    for (i, name) in program.test_exports.iter().enumerate() {
        let passed = instance.get_func(&mut host.store, name).is_some_and(|func| {
            let mut results = vec![Val::I32(0); func.ty(&host.store).results().len()];
            func.call(&mut host.store, &[], &mut results).is_ok()
        });
        if !passed {
            failed.push(program.test_titles[i].clone());
        }
    }
    Ok(failed)
}

#[cfg(not(feature = "run"))]
fn failed_tests(_program: &encantis_compiler::codegen::TestProgram, _bytes: &[u8]) -> Result<Vec<String>, String> {
    Ok(Vec::new())
}

// What a case that holds gave: the module it compiled to, or None when the
// case asks for no compiling, and how many of its tests were run.
#[derive(Debug, PartialEq)]
struct Held {
    wasm: Option<Vec<u8>>,
    tests: usize,
}

// Runs one source block against the expectation blocks that follow it. An
// error is what the case fails with.
fn run_case(file: &str, block: &Block, expectations: &[Block]) -> Result<Held, String> {
    let rule = if block.meta.is_empty() { "Module" } else { &block.meta };
    let parsed = parse(&block.content, &ParseOptions { file_path: None, start_rule: Some(rule.into()) });
    let module = parsed.module.map(Rc::new);
    let parse_errors: Vec<String> = parsed.errors.iter().map(|e| e.message.clone()).collect();
    let mut errors = parse_errors;
    if let (true, "Module", Some(module)) = (errors.is_empty(), rule, &module) {
        // With its text, as the command line checks a file: a message that says
        // where something is says it as line:column of the example.
        let options = TypecheckOptions { source: Some(Rc::from(block.content.as_str())), ..TypecheckOptions::default() };
        errors = typecheck(module, Some(&options)).errors.iter().map(|e| e.message.clone()).collect();
    }

    let error_block = expectations.iter().find(|e| e.lang == "errors");
    if let Some(error_block) = error_block {
        // Each line is a substring of one reported error, in order.
        let wanted: Vec<&str> = error_block.content.split('\n').map(js_trim).filter(|l| !l.is_empty()).collect();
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

    for expected in expectations.iter().filter(|e| e.lang == "json" && e.meta.to_lowercase() == "ast") {
        let actual = match (&module, &parsed.node) {
            (Some(module), _) => module_to_spec_json(module),
            (None, Some(node)) => node_to_spec_json(node),
            _ => Value::Null,
        };
        let expected: Value = serde_json::from_str(&expected.content).map_err(|e| format!("the json ast block at line {} is not JSON: {e}", expected.line))?;
        if actual != expected {
            return Err(format!("the AST is\n{actual}\nand not\n{expected}"));
        }
    }

    // In a compile region, a module that checks must also be valid wasm, and
    // its `test` blocks must pass: valid is not yet right.
    let twin = expectations.iter().find(|e| e.lang == "ents" && e.meta == "same-wasm");
    let compiles = rule == "Module" && error_block.is_none() && module.as_ref().is_some_and(|m| !has_source_import(m));
    if twin.is_none() && !(block.compile && compiles) {
        return Ok(Held { wasm: None, tests: 0 });
    }
    let mut tests = 0;
    let wat = wat_of_source(&block.content)?;
    let wasm = wasm_of_wat(&wat, &format!("{file}:{}", block.line))?;
    if block.compile && module.as_ref().is_some_and(|m| has_tests(m)) {
        let TestRun { ran, failed } = run_tests_of_source(&block.content)?;
        if ran.is_empty() {
            return Err("has test blocks, and none ran".to_string());
        }
        if !failed.is_empty() {
            return Err(format!("{} of its {} tests failed: {}", failed.len(), ran.len(), failed.join(", ")));
        }
        tests = ran.len();
    }
    if let Some(twin) = twin {
        let twin_wat = wat_of_source(&twin.content).map_err(|e| format!("the same-wasm block at line {}: {e}", twin.line))?;
        let twin_wasm = wasm_of_wat(&twin_wat, &format!("{file}:{}", twin.line))?;
        if wasm != twin_wasm {
            return Err(format!("{file}:{} and the same-wasm block at line {} compile to different modules:\n{wat}\n{twin_wat}", block.line, twin.line));
        }
    }
    Ok(Held { wasm: Some(wasm), tests })
}

struct Case {
    block: Block,
    expectations: Vec<Block>,
}

// The source blocks of a section, each with the expectation blocks that
// follow it up to the next source.
fn cases_of(section: &Section) -> Vec<Case> {
    let mut cases: Vec<Case> = Vec::new();
    for block in &section.blocks {
        if is_source(block) {
            cases.push(Case { block: block.clone(), expectations: Vec::new() });
        } else if let Some(last) = cases.last_mut() {
            last.expectations.push(block.clone());
        }
    }
    cases
}

// What a case is called: `checks.md:12 Module: func f() => 1`
fn name_of(file: &str, block: &Block) -> String {
    let first_line = js_trim(&block.content).split('\n').next().unwrap_or("");
    format!("{file}:{} {}: {first_line}", block.line, if block.meta.is_empty() { "Module" } else { &block.meta })
}

// What was run of one file, for the counts next to the TypeScript runner's
#[derive(Default)]
struct Counts {
    cases: usize,
    modules: usize,
    errors: usize,
    asts: usize,
    twins: usize,
    compiled: usize,
    tests: usize,
}

// A spec file's cases: how many ran, and one message for each that failed.
fn run_file(name: &str, regions_only: bool) -> (Counts, Vec<String>) {
    let md = read_text(name);
    let file = name.strip_prefix("spec/").unwrap_or(name);
    let mut counts = Counts::default();
    let mut failures = Vec::new();
    // A file whose markers are wrong is one failure that says where.
    let sections = match read_spec(&md, regions_only) {
        Ok(sections) => sections,
        Err(message) => return (counts, vec![format!("{file}: its spec markers are well formed\n  {file}, {message}")]),
    };
    for section in &sections {
        for Case { block, expectations } in cases_of(section) {
            counts.cases += 1;
            counts.modules += usize::from(block.meta.is_empty());
            counts.errors += usize::from(expectations.iter().any(|e| e.lang == "errors"));
            counts.asts += expectations.iter().filter(|e| e.lang == "json" && e.meta.to_lowercase() == "ast").count();
            counts.twins += usize::from(expectations.iter().any(|e| e.lang == "ents" && e.meta == "same-wasm"));
            // A panic of the compiler is that case's failure
            let outcome = catch_unwind(AssertUnwindSafe(|| run_case(file, &block, &expectations))).unwrap_or_else(|payload| Err(format!("the compiler panicked: {}", panic_message(payload.as_ref()))));
            match outcome {
                Ok(held) => {
                    counts.compiled += usize::from(held.wasm.is_some());
                    counts.tests += held.tests;
                }
                Err(message) => failures.push(format!("{} (in \"{}\")\n  {}", name_of(file, &block), section.title, message.replace('\n', "\n  "))),
            }
        }
    }
    (counts, failures)
}

#[test]
fn the_spec_holds() {
    let mut files: Vec<(String, bool)> = std::fs::read_dir(repo().join("spec"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|f| f.ends_with(".md") && f != "README.md")
        .map(|f| (format!("spec/{f}"), false))
        .collect();
    files.sort();
    files.push(("docs/encantis.md".to_string(), true));

    // Each file on a thread of its own, with the stack the compiler needs
    let running: Vec<_> = files
        .iter()
        .map(|(name, regions_only)| {
            let (name, regions_only) = (name.clone(), *regions_only);
            std::thread::Builder::new().stack_size(256 << 20).spawn(move || run_file(&name, regions_only)).unwrap()
        })
        .collect();
    let mut failures: Vec<String> = Vec::new();
    let mut total = 0;
    for ((name, _), thread) in files.iter().zip(running) {
        let (counts, failed) = thread.join().unwrap_or_else(|payload| (Counts::default(), vec![format!("{name}: the runner panicked: {}", panic_message(payload.as_ref()))]));
        println!(
            "{name}: {} cases ({} modules, {} with an errors block, {} json ast blocks, {} same-wasm twins; {} compiled, {} tests run), {} failed",
            counts.cases,
            counts.modules,
            counts.errors,
            counts.asts,
            counts.twins,
            counts.compiled,
            counts.tests,
            failed.len()
        );
        total += counts.cases;
        failures.extend(failed);
    }
    println!("{total} cases in {} files, {} failed", files.len(), failures.len());
    assert!(failures.is_empty(), "{} of {total} spec cases fail:\n\n{}\n", failures.len(), failures.join("\n\n"));
    assert!(total > 700, "the spec was not read: {total} cases");
}

// The runner is what stands behind "the examples of this chapter are run as
// tests", so what it does with a region, a marker and a twin is tested too.
mod the_spec_runner {
    use super::*;

    const FENCE: &str = "```";
    const ONE: &str = "export func f() -> i32 => 1";
    const TWO: &str = "export func f() -> i32 => 2";

    fn doc(parts: &[&str]) -> String {
        parts.join("\n\n")
    }

    fn module_with(source: &str, meta: &str) -> String {
        format!("{FENCE}ents{}{meta}\n{source}\n{FENCE}", if meta.is_empty() { "" } else { " " })
    }

    fn module(source: &str) -> String {
        module_with(source, "")
    }

    fn cases(md: &str, regions_only: bool) -> Vec<Case> {
        read_spec(md, regions_only).unwrap().iter().flat_map(cases_of).collect()
    }

    // Every case's outcome
    fn run(md: String) -> Vec<Result<Held, String>> {
        with_stack(move || cases(&md, true).iter().map(|c| run_case("test.md", &c.block, &c.expectations)).collect())
    }

    #[test]
    fn only_the_blocks_of_a_region_count_in_the_reference_and_all_of_them_in_a_spec_file() {
        let md = doc(&[&module("outside"), "<!-- spec:begin -->", &module("inside"), "<!-- spec:end -->", &module("after")]);
        let contents = |regions_only| cases(&md, regions_only).iter().map(|c| c.block.content.clone()).collect::<Vec<_>>();
        assert_eq!(contents(true), ["inside"]);
        assert_eq!(contents(false), ["outside", "inside", "after"]);
    }

    #[test]
    fn a_compile_region_marks_its_blocks_and_no_others_to_be_compiled() {
        let md = doc(&["<!-- spec:begin -->", &module(ONE), "<!-- spec:end -->", "<!--  spec:begin   compile  -->", &module(TWO), "<!-- spec:end -->"]);
        assert_eq!(cases(&md, true).iter().map(|c| c.block.compile).collect::<Vec<_>>(), [false, true]);
        let ran = run(md);
        assert_eq!(ran[0], Ok(Held { wasm: None, tests: 0 }));
        // `\0asm`: the module went through the assembler and its validator
        assert_eq!(ran[1].as_ref().unwrap().wasm.as_ref().unwrap()[..4], [0, 0x61, 0x73, 0x6d]);
    }

    #[cfg(feature = "run")]
    #[test]
    fn the_tests_of_a_module_in_a_compile_region_are_run() {
        let tested = |expected: u32| run(doc(&["<!-- spec:begin compile -->", &module(&format!("{ONE}\n\ntest \"f\" {{\n  assert f() == {expected}\n}}")), "<!-- spec:end -->"])).remove(0);
        assert!(matches!(tested(1), Ok(Held { wasm: Some(_), tests: 1 })));
        assert_eq!(tested(2), Err("1 of its 1 tests failed: f".to_string()));
    }

    #[test]
    fn a_marker_that_is_misspelt_or_has_no_partner_is_an_error_not_a_region_that_silently_does_not_run() {
        let region = |begin: &str, end: &str| read_spec(&doc(&[begin, &module(ONE), end]), true).map(|_| ());
        let fails_with = |begin: &str, end: &str, message: &str| {
            let error = region(begin, end).expect_err(begin);
            assert!(error.contains(message), "{error}");
        };
        const END: &str = "<!-- spec:end -->";
        assert_eq!(region("<!-- spec:begin compile -->", END), Ok(()));
        fails_with("<!-- spec: begin compile -->", END, "not a spec marker");
        fails_with("<!-- spec:begin compiled -->", END, "not a spec marker");
        fails_with("<!-- spec begin -->", END, "not a spec marker");
        fails_with("<!-- Spec:Begin -->", END, "not a spec marker");
        fails_with("<!-- spec:begin -->", "<!-- spec:end compile -->", "not a spec marker");
        fails_with("<!-- spec:begin -->", "", "spec:begin without a spec:end");
        fails_with("", END, "spec:end without a spec:begin");
        fails_with("<!-- spec:begin -->\n\n<!-- spec:begin compile -->", END, "spec:begin inside the region opened at line 1");
        // Other comments are prose
        assert_eq!(region("<!-- a note on the specification -->\n\n<!-- spec:begin -->", END), Ok(()));
    }

    #[test]
    fn same_wasm_compares_the_bytes_of_the_two_modules() {
        let pair = |a: &str, b: &str| run(doc(&["<!-- spec:begin -->", &module(a), &module_with(b, "same-wasm"), "<!-- spec:end -->"])).remove(0);
        assert!(matches!(pair(ONE, ONE), Ok(Held { wasm: Some(_), .. })));
        // Two modules of the same length that differ in one byte
        let different = pair(ONE, TWO).unwrap_err();
        assert!(different.contains("compile to different modules"), "{different}");
    }

    #[test]
    fn the_reference_has_its_generics_chapter_in_a_compile_region() {
        let md = read_text("docs/encantis.md");
        let all = cases(&md, true);
        let chapter = &md[md.find("\n## 8. Generics").unwrap()..md.find("\n### 8.6 ").unwrap()];
        // /^```ents(?! same-wasm)/gm
        let sources = chapter.split('\n').filter(|line| line.strip_prefix("```ents").is_some_and(|rest| !rest.starts_with(" same-wasm"))).count();
        assert!(sources >= 8, "{sources}");
        // Every example of the chapter is a case, the accepted ones are compiled,
        // and the claim of zero cost is a same-wasm pair.
        assert_eq!(all.iter().filter(|c| chapter.contains(&c.block.content)).count(), sources);
        assert!(all.iter().all(|c| c.block.compile));
        assert!(all.iter().any(|c| c.expectations.iter().any(|e| e.meta == "same-wasm")));
    }

    // Not in spec.test.ts: what a block's text and range are.
    #[test]
    fn a_block_is_the_text_between_its_fences() {
        let md = doc(&["# Title", &module_with("1 +\n2", "Expr"), "```errors\n\n```", "```ents\n```"]);
        let all = cases(&md, false);
        assert_eq!(all.len(), 2);
        let block = &all[0].block;
        assert_eq!((block.lang.as_str(), block.meta.as_str(), block.content.as_str(), block.line), ("ents", "Expr", "1 +\n2", 3));
        assert_eq!(&md[block.start..block.end], "1 +\n2");
        assert_eq!(all[0].expectations[0].content, "");
        assert_eq!(all[1].block.content, "");
    }
}
