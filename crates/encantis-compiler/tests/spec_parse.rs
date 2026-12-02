//! Runs the parser's part of the spec (`spec/*.md` and the marked regions of
//! `docs/encantis.md`), as `spec/spec.test.ts` does: every `ents` block is
//! parsed from the rule its fence names, a `json ast` block after it is the
//! AST it must parse to (without source positions), and where it does not
//! parse, the `errors` block after it has one line for each error, each a
//! part of that error's message. What the checker says of a module that
//! parses is not this test's.

use std::fs;
use std::path::Path;

use encantis_compiler::ast_json::{module_to_spec_json, node_to_spec_json};
use encantis_compiler::parser::{parse, ParseOptions};
use serde_json::Value;

struct Block {
    lang: String,
    meta: String,
    content: String,
    line: usize,
}

// The fenced blocks of a markdown file, by section. With regions_only, only
// the blocks between a `<!-- spec:begin -->` line and the next
// `<!-- spec:end -->` line count.
fn read_spec(md: &str, regions_only: bool) -> Vec<Vec<Block>> {
    let mut sections: Vec<Vec<Block>> = vec![Vec::new()];
    let mut open: Option<Block> = None;
    let mut region = false;
    for (i, line) in md.split('\n').enumerate() {
        if let Some(block) = &mut open {
            if line.starts_with("```") {
                let mut block = open.take().unwrap();
                // The newline before the closing fence is not the block's
                block.content.pop();
                if region || !regions_only {
                    sections.last_mut().unwrap().push(block);
                }
            } else {
                block.content.push_str(line);
                block.content.push('\n');
            }
        } else if let Some(rest) = line.strip_prefix("```") {
            let (lang, meta) = match rest.find(char::is_whitespace) {
                Some(at) => (&rest[..at], rest[at..].trim()),
                None => (rest, ""),
            };
            open = Some(Block { lang: lang.into(), meta: meta.into(), content: String::new(), line: i + 1 });
        } else {
            let marker = line.trim();
            if marker.starts_with("<!--") && marker.ends_with("-->") {
                let inner = marker[4..marker.len() - 3].trim();
                let words: Vec<&str> = inner.split_whitespace().collect();
                match words.as_slice() {
                    ["spec:begin"] | ["spec:begin", "compile"] => region = true,
                    ["spec:end"] => region = false,
                    _ => {}
                }
            }
            if line.starts_with('#') && line.trim_start_matches('#').starts_with(char::is_whitespace) {
                sections.push(Vec::new());
            }
        }
    }
    sections
}

fn run_file(root: &Path, file: &str, regions_only: bool, failures: &mut Vec<String>) -> (usize, usize, usize) {
    let md = fs::read_to_string(root.join(file)).unwrap().replace("\r\n", "\n");
    let (mut cases, mut asts, mut syntax_errors) = (0, 0, 0);
    for section in read_spec(&md, regions_only) {
        // The source blocks of a section, each with the expectation blocks
        // that follow it up to the next source.
        let mut i = 0;
        while i < section.len() {
            let block = &section[i];
            i += 1;
            if !(block.lang == "ents" && block.meta != "same-wasm") {
                continue;
            }
            let mut expectations = Vec::new();
            while i < section.len() && !(section[i].lang == "ents" && section[i].meta != "same-wasm") {
                expectations.push(&section[i]);
                i += 1;
            }
            cases += 1;
            let at = format!("{file}:{}", block.line);
            let rule = if block.meta.is_empty() { "Module" } else { &block.meta };
            let parsed = parse(&block.content, &ParseOptions { file_path: None, start_rule: Some(rule.into()) });
            let errors: Vec<&str> = parsed.errors.iter().map(|e| e.message.as_str()).collect();

            let error_block = expectations.iter().find(|e| e.lang == "errors");
            match error_block {
                Some(error_block) if !errors.is_empty() || rule != "Module" => {
                    // Each line is a substring of one reported error, in order.
                    syntax_errors += 1;
                    let wanted: Vec<&str> = error_block.content.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect();
                    if errors.len() != wanted.len() {
                        failures.push(format!("{at}: {} errors where {} are expected: {errors:?}", errors.len(), wanted.len()));
                    } else {
                        for (error, wanted) in errors.iter().zip(wanted) {
                            if !error.contains(wanted) {
                                failures.push(format!("{at}: the error\n{error}\nhas no\n{wanted}"));
                            }
                        }
                    }
                }
                Some(_) => {}
                None => {
                    if !errors.is_empty() {
                        failures.push(format!("{at}: does not parse: {}", errors[0]));
                    }
                }
            }

            for expected in expectations.iter().filter(|e| e.lang == "json" && e.meta.to_lowercase() == "ast") {
                asts += 1;
                let actual = match (&parsed.module, &parsed.node) {
                    (Some(module), _) => module_to_spec_json(module),
                    (None, Some(node)) => node_to_spec_json(node),
                    _ => Value::Null,
                };
                let expected: Value = serde_json::from_str(&expected.content).unwrap();
                if actual != expected {
                    failures.push(format!("{at}: the AST is\n{actual}\nand not\n{expected}"));
                }
            }
        }
    }
    (cases, asts, syntax_errors)
}

fn run() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files: Vec<String> = fs::read_dir(root.join("spec"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|f| f.ends_with(".md") && f != "README.md")
        .map(|f| format!("spec/{f}"))
        .collect();
    files.sort();
    let mut failures = Vec::new();
    let (mut cases, mut asts, mut syntax_errors) = (0, 0, 0);
    for file in &files {
        let (c, a, e) = run_file(&root, file, false, &mut failures);
        (cases, asts, syntax_errors) = (cases + c, asts + a, syntax_errors + e);
    }
    let (c, a, e) = run_file(&root, "docs/encantis.md", true, &mut failures);
    (cases, asts, syntax_errors) = (cases + c, asts + a, syntax_errors + e);
    println!("{cases} cases, {asts} ASTs, {syntax_errors} with syntax errors");
    assert!(cases > 500 && asts > 30 && syntax_errors > 20, "the spec was not read: {cases} cases, {asts} ASTs, {syntax_errors} errors");
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.join("\n\n"));
}

#[test]
fn the_spec_parses_as_it_says() {
    // The parser recurses as deep as the source nests.
    std::thread::Builder::new().stack_size(256 << 20).spawn(run).unwrap().join().unwrap();
}
