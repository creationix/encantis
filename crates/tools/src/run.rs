//! Runs a case of the spec against the Rust compiler, as `spec/spec.test.ts`
//! runs it against the TypeScript one: the errors the case lists, in order;
//! none where it lists none; its warnings, where it lists them; in a compile region a valid module whose tests
//! pass, with the bytes of its `same-wasm` twin.

use encantis_core::diag::Severity;
use encantis_core::load::Sources;
use encantis_core::syntax::{parse_rule, Rule};
use encantis_core::wasm::emit::emit;
use encantis_core::{compile_sources, Compiled, Options};

use crate::spec::Case;

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Pass,
    Fail(String),
    /// The case uses what the compiler does not do yet.
    Unsupported(String),
}

/// What the compiler says of a source.
#[derive(Default)]
struct Said {
    errors: Vec<String>,
    /// In the order that the command prints them
    warnings: Vec<String>,
}

/// The errors and the warnings of a source, or what the compiler does not
/// support.
fn messages(compiled: &Compiled) -> Result<Said, String> {
    // (each thing it does not do, once, so that a list shows what a case waits for)
    let mut missing: Vec<&str> = compiled.unsupported().map(|d| d.message.as_str()).collect();
    missing.sort();
    missing.dedup();
    if !missing.is_empty() {
        let suffix = " is not supported by the new compiler yet";
        let what: Vec<&str> = missing.iter().map(|m| m.strip_suffix(suffix).unwrap_or(m)).collect();
        return Err(format!("{}{suffix}", what.join(" | ")));
    }
    let warnings = compiled.diagnostics.iter().filter(|d| d.severity == Severity::Warning);
    Ok(Said { errors: compiled.errors().map(|d| d.message.clone()).collect(), warnings: warnings.map(|d| d.message.clone()).collect() })
}

/// What is said of a source of a case, as the spec compares it: a syntax
/// error is one message, with its place and the line it is on. What is wrong
/// with a file that it imports is before what is wrong with it.
fn said_of(case: &Case, source: &str, check_host: bool) -> Result<Said, String> {
    match case.sources(source, true) {
        Ok(sources) => messages(&compile_sources(&sources, Options { tests: true, check_host, ..Options::default() })),
        Err(errors) => Ok(Said { errors: errors.into_iter().map(|error| error.message).collect(), ..Said::default() }),
    }
}

pub fn run_case(case: &Case) -> Outcome {
    let Some(rule) = Rule::named(case.rule()) else {
        return Outcome::Fail(format!("no grammar rule named {}", case.rule()));
    };
    let source = &case.block.content;
    let host = case.block.check_host;
    let Said { errors, warnings } = if rule == Rule::Module {
        match said_of(case, source, host) {
            Ok(said) => said,
            Err(what) => return Outcome::Unsupported(what),
        }
    } else {
        Said { errors: parse_rule(source, rule).err().map(|e| e.render(source)).into_iter().collect(), ..Said::default() }
    };
    for (kind, said, wanted) in [("error", &errors, case.errors()), ("warning", &warnings, case.warnings())] {
        let Some(wanted) = wanted else { continue };
        if said.len() != wanted.len() {
            return Outcome::Fail(format!("{} {kind}s for {} expected: {said:?}", said.len(), wanted.len()));
        }
        for (said, wanted) in said.iter().zip(&wanted) {
            if !said.contains(wanted) {
                return Outcome::Fail(format!("expected the {kind} {wanted:?}, got {said:?}"));
            }
        }
    }
    if case.errors().is_some() {
        return Outcome::Pass;
    }
    if !errors.is_empty() {
        return Outcome::Fail(format!("unexpected errors: {errors:?}"));
    }
    if rule != Rule::Module || !case.block.compile {
        return Outcome::Pass;
    }
    // A compile region: a valid module, the bytes of its twin, tests that pass
    let built = |source: &str, tests: bool, check_host: bool| {
        let sources = case.sources(source, tests).map_err(|errors| errors[0].message.clone())?;
        bytes_of_program(&sources, Options { tests, check_host, ..Options::default() })
    };
    let plain = match built(source, false, host) {
        Ok(bytes) => bytes,
        Err(why) => return Outcome::Fail(why),
    };
    if let Some(twin) = case.twin() {
        let twin_bytes = if twin.lang == "ents" {
            match said_of(case, &twin.content, twin.check_host) {
                Err(what) => return Outcome::Unsupported(format!("in the same-wasm twin: {what}")),
                Ok(Said { errors, .. }) if !errors.is_empty() => {
                    return Outcome::Fail(format!("the same-wasm twin has errors: {errors:?}"))
                }
                Ok(_) => built(&twin.content, false, twin.check_host),
            }
        } else {
            // (the assembler adds a section of names, which is no part of the module)
            wat::parse_str(&twin.content)
                .map(|bytes| without_custom_sections(&bytes))
                .map_err(|e| format!("the same-wasm twin is no WAT: {e}"))
        };
        match twin_bytes {
            Ok(bytes) if bytes == plain => {}
            Ok(_) => return Outcome::Fail("the module is not the bytes of its same-wasm twin".into()),
            Err(why) => return Outcome::Fail(why),
        }
    }
    match built(source, true, host).and_then(|bytes| run_tests(&bytes)) {
        Ok(_) => Outcome::Pass,
        Err(why) => Outcome::Fail(why),
    }
}

/// A wasm binary without its custom sections.
pub fn without_custom_sections(bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes[..8.min(bytes.len())].to_vec();
    let mut at = 8;
    while at < bytes.len() {
        let id = bytes[at];
        // The section's size, LEB128
        let (mut size, mut shift, mut next) = (0usize, 0, at + 1);
        while next < bytes.len() {
            let byte = bytes[next];
            next += 1;
            size |= ((byte & 0x7f) as usize) << shift;
            shift += 7;
            if byte & 0x80 == 0 {
                break;
            }
        }
        let end = (next + size).min(bytes.len());
        if id != 0 {
            out.extend_from_slice(&bytes[at..end]);
        }
        at = end;
    }
    out
}

/// A source's wasm, validated.
pub fn bytes_of(source: &str, tests: bool, check_host: bool) -> Result<Vec<u8>, String> {
    let sources = Sources::of("main.ents", source).map_err(|e| format!("no module: {}", e.message))?;
    bytes_of_program(&sources, Options { tests, check_host, ..Options::default() })
}

/// A program's wasm, validated.
pub fn bytes_of_program(sources: &Sources, options: Options) -> Result<Vec<u8>, String> {
    let compiled = compile_sources(sources, options);
    let Some(module) = &compiled.module else {
        let first = compiled.diagnostics.iter().find(|d| d.severity != Severity::Warning);
        return Err(format!("no module: {}", first.map_or("", |d| d.message.as_str())));
    };
    let bytes = emit(module);
    encantis_cli::validate(&bytes).map_err(|e| format!("invalid wasm: {e}"))?;
    Ok(bytes)
}

/// Runs the tests of a test build. The number of tests run, or the first
/// that failed.
pub fn run_tests(bytes: &[u8]) -> Result<usize, String> {
    let (ran, failed) = encantis_cli::run_tests(bytes)?;
    match failed.first() {
        None => Ok(ran.len()),
        Some(failure) => Err(match failure.at {
            Some(offset) if offset >= 0 => format!("{} failed: assert at offset {offset}", failure.test),
            Some(site) => format!("{} failed: a check of the test build, {site}", failure.test),
            None => format!("{} failed: {}", failure.test, failure.trap),
        }),
    }
}
