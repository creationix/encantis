//! What a rename in one document is to the other files of its workspace. The
//! server opens one file at a time and writes in no other. So where another
//! file has the name too, nothing is renamed: every program that the
//! document is a file of has to compile with the new name as it did before.

use std::collections::{BTreeMap, BTreeSet};

use encantis_core::diag::Severity;
use encantis_core::load::{is_source, name_of, path_of, Given, Loader};
use encantis_core::syntax::ast::{Decl, DeclKind};
use encantis_core::syntax::lexer::is_ident_char;
use encantis_core::syntax::read;
use encantis_core::syntax::walk::Part;
use encantis_core::{compile_sources, Compiled, Options};

use crate::names::same_for_the_host;

/// The files of a workspace by their paths, each with its text, or none
/// where there is no such file.
pub type Files<'a> = BTreeMap<String, Option<&'a str>>;

/// The files that each imports, its tests too.
pub type Imports = BTreeMap<String, BTreeSet<String>>;

pub fn imports(files: &Files) -> Imports {
    let of = |path: &str, text: &str| {
        let mut found = BTreeSet::new();
        read(text).ast.every(&mut |part| {
            let Part::Decl(Decl { kind: DeclKind::Import(import), .. }) = part else { return };
            if is_source(&import.module.bytes) {
                found.insert(path_of(&String::from_utf8_lossy(&import.module.bytes), path));
            }
        });
        found
    };
    files.iter().map(|(path, text)| (path.clone(), text.map_or(BTreeSet::new(), |text| of(path, text)))).collect()
}

/// Refuses another name in one file alone, whose text `after` has it, where
/// the program of some file would not be what it was.
pub fn hold(files: &Files, imports: &Imports, (own, after): (&str, &str), name: &str, new: &str) -> Result<(), String> {
    for entry in files.keys() {
        let (mut program, mut next) = (BTreeSet::from([entry.as_str()]), vec![entry.as_str()]);
        while let Some(path) = next.pop() {
            next.extend(imports.get(path).into_iter().flatten().map(String::as_str).filter(|path| program.insert(path)));
        }
        if program.len() < 2 || !program.remove(own) {
            continue;
        }
        match compiled(files, entry, None) {
            Ok(before) => {
                let refused = |why| format!("renamed to '{new}' in this file alone, {} would not check: {why}", name_of(entry));
                let after = compiled(files, entry, Some((own, after))).map_err(refused)?;
                same_for_the_host(&before.program, &after.program, new)?;
            }
            // (what the other files mean by the name is not known then)
            Err(why) => {
                let words = |text: &'_ str| text.split(|c: char| !(c.is_ascii() && is_ident_char(c as u8))).any(|word| word == name);
                if let Some(path) = program.iter().find(|path| files.get(**path).copied().flatten().is_some_and(words)) {
                    return Err(format!("'{name}' is also written in {}, and {} is refused: {why}", name_of(path), name_of(entry)));
                }
            }
        }
    }
    Ok(())
}

/// The program that starts at a file, with another text of one of its files:
/// or the first thing that is wrong with it.
fn compiled(files: &Files, entry: &str, other: Option<(&str, &str)>) -> Result<Compiled, String> {
    let mut loader = Loader::new(entry, true);
    while let Some(path) = loader.wanted().first().cloned() {
        let text = other.filter(|(own, _)| *own == path).map(|(_, text)| text).or(files.get(&path).copied().flatten());
        loader.give(&path, text.map(|text| Given { text: text.to_string(), is: path.clone() }));
    }
    let sources = loader.finish().map_err(|errors| errors[0].message.clone())?;
    let compiled = compile_sources(&sources, Options { tests: true, ..Options::default() });
    let error = compiled.diagnostics.iter().find(|said| said.severity != Severity::Warning).map(|said| said.message.clone());
    error.map_or(Ok(compiled), Err)
}
