//! No input makes the compiler panic (docs/compiler-design.md, section 9):
//! every `ents` block of the spec, whole, cut short at many places, and with
//! bytes changed, goes through parsing, checking, code generation and
//! validation. What is wrong with an input is a diagnostic, never a crash.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;

use ents_driver::{analyse, build, BuildOptions, StartRule};

fn blocks() -> Vec<String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = vec![root.join("docs/encantis.md")];
    if let Ok(dir) = std::fs::read_dir(root.join("spec")) {
        files.extend(dir.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "md")));
    }
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        let mut cur: Option<String> = None;
        for line in text.lines() {
            match &mut cur {
                None if line.starts_with("```ents") => cur = Some(String::new()),
                Some(b) if line.starts_with("```") => {
                    out.push(std::mem::take(b));
                    cur = None;
                }
                Some(b) => {
                    b.push_str(line);
                    b.push('\n');
                }
                None => {}
            }
        }
    }
    out
}

/// A small deterministic generator (xorshift)
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn run(text: &str) -> Result<(), String> {
    // NO_PANIC_TRACE=<file>: each input is written there before it runs,
    // so the one that aborts (a stack overflow is not caught) is left in it
    if std::env::var_os("NO_PANIC_TRACE").is_some() {
        let _ = std::fs::write(std::env::var("NO_PANIC_TRACE").unwrap_or_default(), text);
    }
    catch_unwind(AssertUnwindSafe(|| {
        for rule in [StartRule::Module, StartRule::Expr, StartRule::Statement] {
            let a = analyse(text, rule);
            if rule == StartRule::Module {
                for tests in [false, true] {
                    if let Ok(c) = build(&a, BuildOptions { tests }) {
                        let _ = ents_driver::to_wat(&c.wasm);
                    }
                }
            }
        }
    }))
    .map_err(|e| e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default())
}

#[test]
fn spec_blocks_and_their_mutations() {
    let blocks = blocks();
    assert!(blocks.len() > 100, "the spec's blocks are found");
    // Characters that matter to the lexer and the parser
    const PIECES: &[&str] = &["{", "}", "(", ")", "[", "]", "\"", "'", "`", "${", "/*", "//", "-", "=>", "->", ":", ";", ",", "|", "0x", "9999999999999999999999", "\\u{d800}", "é", "\u{0}", "\n", "func", "if", "else", "let", "as", "<<", ">>>"];
    let mut rng = Rng(0x2545F4914F6CDD1D);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut failures = Vec::new();
    let mut tried = 0;
    for b in &blocks {
        let mut inputs = vec![b.clone()];
        // Cut short at char boundaries
        let bounds: Vec<usize> = b.char_indices().map(|(i, _)| i).collect();
        for k in 1..8 {
            if let Some(&at) = bounds.get(bounds.len() * k / 8) {
                inputs.push(b[..at].to_string());
            }
        }
        // A piece put in, a piece taken out
        for _ in 0..6 {
            if bounds.is_empty() {
                break;
            }
            let at = bounds[(rng.next() as usize) % bounds.len()];
            let piece = PIECES[(rng.next() as usize) % PIECES.len()];
            inputs.push(format!("{}{piece}{}", &b[..at], &b[at..]));
            let end = bounds.iter().copied().find(|&e| e > at + (rng.next() as usize % 8)).unwrap_or(b.len());
            inputs.push(format!("{}{}", &b[..at], &b[end..]));
        }
        for input in inputs {
            tried += 1;
            if let Err(m) = run(&input) {
                failures.push(format!("panic: {m}\n--- input ---\n{input}"));
            }
        }
    }
    // Nesting far past the limits
    for deep in ["(".repeat(100_000), "-".repeat(100_000) + "1", format!("func f() -> i32 => {}1", "1 + ".repeat(100_000)), "{".repeat(50_000), format!("func f() {{ {} }}", "if true { ".repeat(10_000))] {
        tried += 1;
        if let Err(m) = run(&deep) {
            failures.push(format!("panic: {m}\n--- input ---\n{}...", &deep[..80.min(deep.len())]));
        }
    }
    std::panic::set_hook(previous);
    assert!(failures.is_empty(), "{} of {tried} inputs panicked:\n\n{}", failures.len(), failures.iter().take(10).cloned().collect::<Vec<_>>().join("\n\n"));
}
