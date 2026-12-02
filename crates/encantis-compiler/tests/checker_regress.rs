//! What differential testing of the checker against checker.ts found
//! (crates/tools/README.md, "Mutants"): for each root cause, the smallest
//! source that shows it and the errors TypeScript gives.

use std::rc::Rc;

use encantis_compiler::checker::{self, TypecheckOptions};
use encantis_compiler::loader::{self, LoadOptions};
use encantis_compiler::parser::{parse, ParseOptions};
use indexmap::IndexMap;

/// The errors of a program held in memory, as (file, offset, message)
fn program_errors(files: &[(&str, &str)], entry: &str, load_as: &str) -> Vec<(u64, String)> {
    let read = |path: &str| files.iter().find(|(name, _)| *name == path).map(|(_, text)| text.to_string());
    let load = loader::load_module(load_as, LoadOptions { include_tests: true }, &read);
    assert!(load.errors.is_empty(), "{:?}", load.errors.iter().map(|e| e.message.clone()).collect::<Vec<_>>());
    let modules: IndexMap<_, _> = load
        .modules
        .iter()
        .map(|(path, m)| (path.as_str().into(), checker::LoadedModule { module: m.module.clone(), source: Some(m.source.clone()) }))
        .collect();
    let result = checker::typecheck_program(&modules, entry, None);
    result.errors.iter().map(|e| (e.offset, e.message.clone())).collect()
}

/// The errors of one module, as (offset, message)
fn module_errors(source: &str) -> Vec<(u64, String)> {
    let parsed = parse(source, &ParseOptions::default());
    assert!(parsed.errors.is_empty());
    let options = TypecheckOptions { source: Some(source.into()), ..Default::default() };
    let result = checker::typecheck(&Rc::new(parsed.module.unwrap()), Some(&options));
    result.errors.iter().map(|e| (e.offset, e.message.clone())).collect()
}

const DEF_NAMED: &str = "def limit = 7\nexport func f(limit: i32) -> i32 => limit + 1\n";

fn def_named_error() -> Vec<(u64, String)> {
    vec![(28, "'limit' is already declared: a parameter cannot reuse the name of a def (first declared at 1:5)".to_string())]
}

// The monkey-fist port's bugs/02 (abi.ents: `'room' is already declared: a
// parameter cannot reuse the name of a def`), which oracle_diff showed as
// reported by TypeScript and not by Rust. The checker reports it, alone and
// in a program.
#[test]
fn a_parameter_named_as_a_def() {
    assert_eq!(module_errors(DEF_NAMED), def_named_error());
    assert_eq!(program_errors(&[("/p/a.ents", DEF_NAMED)], "/p/a.ents", "/p/a.ents"), def_named_error());
}

// The root cause of that difference: the loader names its modules by their
// resolved paths, and typecheck_program, as typecheckProgram, checks nothing
// (and so reports nothing) for an entry that is not one of the paths it was
// given. oracle_diff gave it the path of a file of another checkout as it was
// written, with `..` in it. The entry is the path as the loader resolves it.
#[test]
fn the_entry_of_a_program_is_its_resolved_path() {
    let files = [("/p/a.ents", DEF_NAMED)];
    let written = "/p/x/../a.ents";
    assert_eq!(program_errors(&files, written, written), vec![]);
    assert_eq!(program_errors(&files, &loader::resolve("/", written), written), def_named_error());
}

// The other two of the monkey-fist port's bugs/ that differed for the same reason
#[test]
fn the_address_of_a_pointer_value() {
    let source = "type Pt = (q: i32, r: i32)\ndata words = mut [5, 12, 8, 9:i32]\nexport func written() -> i32 {\n  let base = words as [*]mut i32\n  let view = &base[1] as [*]Pt\n  return (view as u32) as i32\n}\n";
    assert_eq!(
        module_errors(source),
        vec![(
            139,
            "'base[1] as [*]Pt' is already a pointer ([*]Pt): drop the & (a cast binds tighter than &: for the address of base[1], write (&base[1]) as [*]Pt)"
                .to_string()
        )]
    );
}

#[test]
fn two_memory_declarations_in_a_program() {
    let files = [
        ("/p/lib.ents", "// lib\n\nexport \"mem\" memory\n\nexport func one() -> i32 => 1\n"),
        ("/p/main.ents", "import \"./lib\" (\n  \"one\" func one() -> i32\n)\n\nexport memory\n\nexport func two() -> i32 => one() + 1\n"),
    ];
    assert_eq!(
        program_errors(&files, "/p/main.ents", "/p/main.ents"),
        vec![(46, "memory is already declared: a program has one memory declaration at most (first declared at lib.ents:3:1)".to_string())]
    );
}
