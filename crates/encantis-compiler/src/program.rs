//! A file checked for the editor's questions, as `checkedInProgram` of
//! `packages/cli/src/cli.ts` checks it: shared by the command line and by
//! the tests that answer the TypeScript's cases again.

use std::rc::Rc;

use indexmap::IndexMap;

use crate::ast::Module;
use crate::checker::{typecheck, typecheck_program, TypeCheckResult, TypecheckOptions};
use crate::codegen::checker_modules;
use crate::loader::{get_source_imports, load_module, LoadOptions, ReadFile};

/// A file and its check for the queries. The checker's tables are keyed by
/// the nodes of the module it checked, which is the loader's where the file
/// was checked in its program.
pub struct Checked {
    pub module: Rc<Module>,
    pub check: TypeCheckResult,
    /// The text of every module of the program, by its path, where the file
    /// was checked as part of one
    pub sources: Option<IndexMap<String, Rc<str>>>,
}

/// A file and its check for the queries: as part of its program where it
/// imports other source files and they can be read, so that what it imports
/// is known; else on its own, by the signatures its imports write. `file` is
/// the file's absolute path, and `files` reads the program's files.
pub fn checked_in_program(file: &str, parsed: Rc<Module>, files: &dyn ReadFile) -> Checked {
    if !get_source_imports(&parsed, true).is_empty() {
        let load = load_module(file, LoadOptions { include_tests: true }, files);
        if load.errors.is_empty() {
            let modules = checker_modules(&load.modules);
            let options = TypecheckOptions { include_tests: Some(true), ..Default::default() };
            let mut check = typecheck_program(&modules, &load.entry.path, Some(&options));
            if let Some(result) = check.results.shift_remove(load.entry.path.as_str()) {
                let sources = load.modules.iter().map(|(path, loaded)| (path.clone(), loaded.source.clone())).collect();
                return Checked { module: load.entry.module.clone(), check: result, sources: Some(sources) };
            }
        }
    }
    let check = typecheck(&parsed, None);
    Checked { module: parsed, check, sources: None }
}
