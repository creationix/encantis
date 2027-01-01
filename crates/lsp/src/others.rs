//! The other files of a document's workspace, for a rename. Names of the files
//! that the document imports are names of its own program. The server opens
//! one file at a time and writes in no other: so where a file that imports
//! the document has the name too, nothing is renamed. Every program that the
//! document is a file of has to be with the new name what it was before.

use std::collections::{BTreeMap, BTreeSet};

use encantis_core::diag::Severity;
use encantis_core::load::{is_source, name_of, path_of, Given, Loader, Sources};
use encantis_core::syntax::ast::{Decl, DeclKind};
use encantis_core::syntax::lexer::{is_ident_char, Kw, Tok};
use encantis_core::syntax::walk::Part;
use encantis_core::syntax::{read, Reading};
use encantis_core::{compile_sources, Compiled, Options};

use crate::names::{meaning, same_for_the_host};

/// Files by their paths, or none where a path leads to no file.
pub type Files = BTreeMap<String, Option<Given>>;

/// The files that each imports, its tests too.
pub type Imports = BTreeMap<String, BTreeSet<String>>;

pub fn imports(files: &Files) -> Imports {
    // (one that does not say of which files its imports are may import any)
    let of = |path: &str, file: &Given| imported(&read(&file.text), path).unwrap_or_else(|| files.keys().cloned().collect());
    files.iter().map(|(path, file)| (path.clone(), file.as_ref().map_or(BTreeSet::new(), |file| of(path, file)))).collect()
}

/// The files that one imports, by its path. None where an import in it is
/// being written, and does not read.
pub fn imported(file: &Reading, path: &str) -> Option<BTreeSet<String>> {
    let (mut found, mut imports) = (BTreeSet::new(), 0);
    file.ast.every(&mut |part| {
        let Part::Decl(Decl { kind: DeclKind::Import(import), .. }) = part else { return };
        imports += 1;
        if is_source(&import.module.bytes) {
            found.insert(path_of(&String::from_utf8_lossy(&import.module.bytes), path));
        }
    });
    let written = file.tokens.iter().filter(|token| token.kind == Tok::Kw(Kw::Import)).count();
    (written == imports).then_some(found)
}

/// Files with all that they import.
pub fn reached<'a>(imports: &'a Imports, from: impl IntoIterator<Item = &'a str>) -> BTreeSet<&'a str> {
    let mut all: BTreeSet<&str> = from.into_iter().collect();
    let mut next: Vec<&str> = all.iter().copied().collect();
    while let Some(path) = next.pop() {
        next.extend(imports.get(path).into_iter().flatten().map(String::as_str).filter(|path| all.insert(path)));
    }
    all
}

/// The program that a loader has the first file of, or what is wrong with it.
pub fn program(files: &Files, mut loader: Loader) -> Result<Sources, String> {
    while let Some(path) = loader.wanted().first().cloned() {
        loader.give(&path, files.get(&path).cloned().flatten());
    }
    loader.finish().map_err(|errors| errors[0].short())
}

/// Refuses another name in one file alone, whose text `after` has it, where
/// the program of some other file would not be what it was.
pub fn hold(files: &Files, imports: &Imports, (own, after): (&str, &str), name: &str, new: &str) -> Result<(), String> {
    let is = |path: &str| files.get(path)?.as_ref().map(|file| file.is.as_str());
    let is_own = |path: &str| is(path) == is(own);
    let mut changed = files.clone();
    changed.values_mut().flatten().filter(|file| Some(file.is.as_str()) == is(own)).for_each(|file| file.text = after.to_string());
    for entry in files.keys().filter(|path| !is_own(path)) {
        let program = reached(imports, [entry.as_str()]);
        if !program.iter().any(|path| is_own(path)) {
            continue;
        }
        let shown = name_of(entry);
        let (before, tests) = match compiled(files, entry, true) {
            Ok(before) => (before, true),
            // (what its tests mean by the two names is not known then: no
            // other file writes them, and the program without its tests is
            // held to the same)
            Err(why) => {
                let others = program.iter().filter(|path| !is_own(path)).filter_map(|path| Some((path, files.get(*path)?.as_ref()?)));
                let mut words = others.flat_map(|(path, file)| [name, new].map(|word| (path, file, word)));
                if let Some((path, _, word)) = words.find(|(_, file, word)| writes(&file.text, word)) {
                    return Err(format!("'{word}' is also written in {}, and {shown} is refused: {why}", name_of(path)));
                }
                let refused = |why| format!("{shown} is refused, so what it makes of '{name}' is not known: {why}");
                (compiled(files, entry, false).map_err(refused)?, false)
            }
        };
        let refused = |why| format!("renamed to '{new}' in this file alone, {shown} would not check: {why}");
        let after = compiled(&changed, entry, tests).map_err(refused)?;
        same_for_the_host(&before.program, &after.program, new)?;
        if meaning(&before.names) != meaning(&after.names) {
            return Err(format!("'{new}' is a name in {shown} already: renamed to it, some of its uses would mean another thing"));
        }
    }
    Ok(())
}

/// Whether a text writes a name: in a comment too where it does not parse.
fn writes(text: &str, name: &str) -> bool {
    let reading = read(text);
    let words = |text: &str| text.split(|c: char| !(c.is_ascii() && is_ident_char(c as u8))).any(|word| word == name);
    reading.tokens.iter().any(|token| words(token.span.text(text))) || reading.error.is_some() && words(text)
}

/// The program that starts at a file, or the first thing that is wrong with
/// it.
fn compiled(files: &Files, entry: &str, tests: bool) -> Result<Compiled, String> {
    let sources = program(files, Loader::new(entry, tests))?;
    let compiled = compile_sources(&sources, Options { tests, ..Options::default() });
    let error = compiled.diagnostics.iter().find(|said| said.severity != Severity::Warning).map(|said| said.message.clone());
    error.map_or(Ok(compiled), Err)
}
