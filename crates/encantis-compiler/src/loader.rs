//! Port of `packages/compiler/loader.ts`: reads a program's import graph.
//!
//! Nothing here touches the file system: a file is read through `ReadFile`,
//! which the command line gives the disk and the editor its open documents.
//! Paths are handled as text, as Node's `path.posix` does.
//! (Windows paths, with a drive and backslashes, are not ported yet.)

use std::rc::Rc;

use indexmap::{IndexMap, IndexSet};

use crate::ast::{Declaration, ImportDecl, Module, Span, TestItem, P};
use crate::parser::{parse, ParseOptions};

#[derive(Clone, Debug)]
pub struct LoadedModule {
    pub path: String,
    pub source: Rc<str>,
    pub module: Rc<Module>,
}

#[derive(Clone, Debug)]
pub struct LoadError {
    pub message: String,
    pub file_path: String,
    pub imported_from: Option<String>,
}

#[derive(Debug)]
pub struct LoadResult {
    pub entry: LoadedModule,
    /// By path, in the order they were first reached
    pub modules: IndexMap<String, LoadedModule>,
    pub errors: Vec<LoadError>,
}

pub fn is_source_import(module_path: &str) -> bool {
    module_path.starts_with("./") || module_path.starts_with("../") || module_path.starts_with('/')
}

/// Node's `path.posix.dirname`
pub fn dirname(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if path.starts_with('/') { "/" } else { "." };
    }
    match trimmed.rfind('/') {
        None => ".",
        Some(0) => "/",
        Some(i) => trimmed[..i].trim_end_matches('/').pipe_nonempty("/"),
    }
}

trait PipeNonEmpty {
    fn pipe_nonempty<'a>(&'a self, otherwise: &'a str) -> &'a str;
}
impl PipeNonEmpty for str {
    fn pipe_nonempty<'a>(&'a self, otherwise: &'a str) -> &'a str {
        if self.is_empty() { otherwise } else { self }
    }
}

/// Node's `path.posix.basename`
pub fn basename(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        None => trimmed,
        Some(i) => &trimmed[i + 1..],
    }
}

/// Node's `path.posix.resolve(dir, path)` for an absolute `dir`: `path`
/// from `dir`, with `.`, `..` and repeated slashes taken out.
pub fn resolve(dir: &str, path: &str) -> String {
    let joined = if path.starts_with('/') { path.to_string() } else { format!("{dir}/{path}") };
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    let body = parts.join("/");
    if joined.starts_with('/') { format!("/{body}") } else { body }
}

pub fn resolve_module_path(import_path: &str, from_file: &str) -> String {
    let mut resolved = resolve(dirname(from_file), import_path);
    if !resolved.ends_with(".ents") {
        resolved.push_str(".ents");
    }
    resolved
}

/// The imports of other source files a module has, with those of its tests
/// where they are included
pub fn get_source_imports(module: &Module, include_tests: bool) -> Vec<P<ImportDecl>> {
    fn of_test(children: &[TestItem], imports: &mut Vec<P<ImportDecl>>) {
        for child in children {
            match child {
                TestItem::Import(d) if is_source_import(&d.module) => imports.push(d.clone()),
                TestItem::Test(t) => of_test(&t.children, imports),
                _ => {}
            }
        }
    }
    let mut imports = Vec::new();
    for decl in &module.decls {
        match decl {
            Declaration::Import(d) if is_source_import(&d.module) => imports.push(d.clone()),
            Declaration::Test(t) if include_tests => of_test(&t.children, &mut imports),
            _ => {}
        }
    }
    imports
}

/// Reads a source file: its text, or `None` where there is no such file. A
/// file is asked for by the path the loader names it by.
pub trait ReadFile {
    fn read_file(&self, path: &str) -> Option<String>;
}

impl<F: Fn(&str) -> Option<String>> ReadFile for F {
    fn read_file(&self, path: &str) -> Option<String> {
        self(path)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LoadOptions {
    pub include_tests: bool,
}

/// Loads the module at `entry_path`, an absolute path, and every source file
/// it imports, directly or not.
pub fn load_module(entry_path: &str, options: LoadOptions, files: &dyn ReadFile) -> LoadResult {
    let abs_entry = resolve("/", entry_path);
    let mut modules: IndexMap<String, LoadedModule> = IndexMap::new();
    let mut errors: Vec<LoadError> = Vec::new();

    fn load(
        file_path: &str,
        imported_from: Option<&str>,
        chain: &IndexSet<String>,
        options: LoadOptions,
        files: &dyn ReadFile,
        modules: &mut IndexMap<String, LoadedModule>,
        errors: &mut Vec<LoadError>,
    ) -> bool {
        let imported_from_owned = imported_from.map(str::to_string);
        if chain.contains(file_path) {
            let cycle: Vec<&str> = chain.iter().map(|p| basename(p)).chain([basename(file_path)]).collect();
            errors.push(LoadError {
                message: format!("Import cycle detected: {}", cycle.join(" → ")),
                file_path: file_path.to_string(),
                imported_from: imported_from_owned,
            });
            return false;
        }

        if modules.contains_key(file_path) {
            return true;
        }

        let Some(source) = files.read_file(file_path) else {
            errors.push(LoadError {
                message: format!("Module not found: {file_path}"),
                file_path: file_path.to_string(),
                imported_from: imported_from_owned,
            });
            return false;
        };

        let result = parse(&source, &ParseOptions { file_path: Some(file_path.to_string()), ..Default::default() });
        let module = match result.module {
            Some(module) if result.errors.is_empty() => Rc::new(module),
            _ => {
                for err in result.errors {
                    errors.push(LoadError {
                        message: err.message,
                        file_path: file_path.to_string(),
                        imported_from: imported_from_owned.clone(),
                    });
                }
                return false;
            }
        };

        let imports = get_source_imports(&module, options.include_tests);
        modules.insert(file_path.to_string(), LoadedModule { path: file_path.to_string(), source: source.into(), module });

        let mut next_chain = chain.clone();
        next_chain.insert(file_path.to_string());

        for imp in imports {
            let dep_path = resolve_module_path(&imp.module, file_path);
            load(&dep_path, Some(file_path), &next_chain, options, files, modules, errors);
        }

        true
    }

    load(&abs_entry, None, &IndexSet::new(), options, files, &mut modules, &mut errors);

    let entry = modules.get(&abs_entry).cloned().unwrap_or_else(|| LoadedModule {
        path: abs_entry.clone(),
        source: "".into(),
        module: Rc::new(Module { id: crate::ast::fresh_id(), span: Span::new(0, 0), decls: Vec::new(), def_uses: Vec::new() }),
    });

    LoadResult { entry, modules, errors }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(dirname("/a/b/c.ents"), "/a/b");
        assert_eq!(dirname("/c.ents"), "/");
        assert_eq!(basename("/a/b/c.ents"), "c.ents");
        assert_eq!(resolve("/a/b", "../x"), "/a/x");
        assert_eq!(resolve("/a/b", "./x/./y"), "/a/b/x/y");
        assert_eq!(resolve("/a/b", "/z"), "/z");
        assert_eq!(resolve_module_path("../../lib/text", "/r/examples/x/y.ents"), "/r/lib/text.ents");
    }

    #[test]
    fn cycle_and_missing() {
        let files = |path: &str| match path {
            "/a.ents" => Some("import \"./b\" ( \"f\" func f() )\n".to_string()),
            "/b.ents" => Some("import \"./a\" ( \"g\" func g() )\nimport \"./c\" ( \"h\" func h() )\n".to_string()),
            _ => None,
        };
        let r = load_module("/a.ents", LoadOptions::default(), &files);
        let messages: Vec<&str> = r.errors.iter().map(|e| e.message.as_str()).collect();
        assert_eq!(messages, ["Import cycle detected: a.ents → b.ents → a.ents", "Module not found: /c.ents"]);
        assert_eq!(r.modules.len(), 2);
    }
}
