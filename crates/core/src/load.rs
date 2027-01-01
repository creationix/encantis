//! The files of a program (reference 7.1, Source modules): which it needs,
//! and the one text and the one tree that they make.
//!
//! The core reads no file. A `Loader` is asked for the paths it wants, and
//! is given a file or none for each, in any order: a command answers from
//! the disk at once, an editor's worker when a message comes. What the
//! program is made of does not depend on the order of the answers: once
//! nothing is wanted, the files are walked from the entry, depth first, each
//! file's imports in the order written.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use crate::span::{LineIndex, Span};
use crate::syntax::ast::{Ast, Decl, DeclKind, ImportDecl, StmtKind};
use crate::syntax::{parse, SyntaxError};

/// A file as the caller has it.
#[derive(Clone, Debug)]
pub struct Given {
    pub text: String,
    /// What the file is: two paths with one of these are one file, whose
    /// text is read once. On a disk, the path with its links followed.
    pub is: String,
}

/// A program: the texts of its files one after another, and their trees.
pub struct Sources {
    /// The entry's text first, from 0 on, so that a place in it is a place
    /// in its own text
    pub text: String,
    pub ast: Ast,
    /// In the order that they were loaded: the entry, and each before what
    /// it imports
    pub files: Vec<File>,
    /// The file that each import of another names, by where the import has
    /// its path. One that is not here was not loaded.
    links: HashMap<u32, usize>,
    lines: LineIndex,
}

pub struct File {
    /// The path by which it was first asked for
    pub path: String,
    /// Its text, in the program's. A byte stands between two files, so the
    /// end of one is a place of its own.
    pub span: Span,
    /// Its declarations, in the tree's
    pub decls: Range<usize>,
}

/// What stopped the loading of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadError {
    pub path: String,
    pub message: String,
}

impl LoadError {
    /// It in one line: where a file does not parse, the message shows the
    /// lines around the place.
    pub fn short(&self) -> String {
        match self.message.contains('\n') {
            true => format!("{} does not parse", name_of(&self.path)),
            false => self.message.clone(),
        }
    }
}

impl Sources {
    /// A program of one file, that no other was loaded for.
    pub fn of(path: &str, text: &str) -> Result<Sources, SyntaxError> {
        Ok(Sources::of_tree(path, text, parse(text)?))
    }

    /// The same, of a text that is parsed already.
    pub fn of_tree(path: &str, text: &str, ast: Ast) -> Sources {
        let file = File { path: path.to_string(), span: Span::new(0, text.len() as u32), decls: 0..ast.decls.len() };
        Sources { lines: LineIndex::new(text), text: text.to_string(), ast, files: vec![file], links: HashMap::new() }
    }

    /// The declarations of a file, in the order written.
    pub fn decls(&self, file: usize) -> &[Decl] {
        &self.ast.decls[self.files[file].decls.clone()]
    }

    /// The file an import names, if it was loaded.
    pub fn imported(&self, import: &ImportDecl) -> Option<usize> {
        self.links.get(&import.module.span.start).copied()
    }

    /// The files, each after those it imports: those of the build without
    /// tests, or with what the tests of the entry import too.
    pub fn in_order(&self, tests: bool) -> Vec<usize> {
        let imported = |file: usize| -> std::vec::IntoIter<usize> {
            let imports = imports_of(&self.ast, self.decls(file), tests && file == 0);
            imports.into_iter().filter_map(|import| self.imported(import)).collect::<Vec<_>>().into_iter()
        };
        let mut out = Vec::new();
        let mut met = vec![false; self.files.len()];
        met[0] = true;
        let mut chain = vec![(0, imported(0))];
        while let Some((file, imports)) = chain.last_mut() {
            match imports.next() {
                Some(next) if !std::mem::replace(&mut met[next], true) => chain.push((next, imported(next))),
                Some(_) => {}
                None => {
                    out.push(*file);
                    chain.pop();
                }
            }
        }
        out
    }

    /// A file as a message names it: by its name, or by its path from the
    /// entry's folder where another has that name too.
    pub fn shown(&self, file: usize) -> String {
        let name = name_of(&self.files[file].path);
        self.called(file, self.files.iter().filter(|other| name_of(&other.path) == name).count() < 2)
    }

    /// Every file as a message names it, in their order.
    pub fn all_shown(&self) -> Vec<String> {
        let mut with: HashMap<&str, usize> = HashMap::new();
        for file in &self.files {
            *with.entry(name_of(&file.path)).or_default() += 1;
        }
        (0..self.files.len()).map(|file| self.called(file, with[name_of(&self.files[file].path)] < 2)).collect()
    }

    /// The name of a file, where it is the one of its name, or its path.
    fn called(&self, file: usize, alone: bool) -> String {
        let path = &self.files[file].path;
        if alone {
            return name_of(path).to_string();
        }
        let entry = &self.files[0].path;
        path_from(entry.rsplit_once(['/', '\\']).map_or("", |(folder, _)| folder), path)
    }

    /// The innermost folder that all of these files are in.
    pub fn folder_of(&self, files: &[usize]) -> String {
        let parts = |file: usize| self.files[file].path.split(['/', '\\']);
        let mut folder: Vec<&str> = parts(files[0]).collect();
        folder.pop();
        for &file in files {
            let same = folder.iter().zip(parts(file)).take_while(|(a, b)| *a == b).count();
            folder.truncate(same);
        }
        folder.join("/")
    }

    /// The file that a place is in.
    pub fn file_at(&self, place: u32) -> usize {
        self.files.partition_point(|file| file.span.start <= place).max(1) - 1
    }

    /// The line and the column of a place, in its file.
    pub fn line_col(&self, place: u32) -> (u32, u32) {
        let (line, col) = self.lines.line_col(&self.text, place);
        let (first, _) = self.lines.line_col(&self.text, self.files[self.file_at(place)].span.start);
        (line - first + 1, col)
    }

    /// The text of the line that a place is on.
    pub fn line_text(&self, place: u32) -> &str {
        let (line, _) = self.lines.line_col(&self.text, place);
        self.lines.line_text(&self.text, line).unwrap_or("")
    }
}

/// The imports of other files among a file's declarations, in the order
/// written, and those of its tests where they are asked for.
fn imports_of<'a>(ast: &'a Ast, decls: &'a [Decl], tests: bool) -> Vec<&'a ImportDecl> {
    let mut out = Vec::new();
    let mut take = |import: &'a ImportDecl| {
        if is_source(&import.module.bytes) {
            out.push(import);
        }
    };
    for decl in decls {
        match &decl.kind {
            DeclKind::Import(import) => take(import),
            // (a group holds its tests as items of its own)
            DeclKind::Test(test) if tests => {
                let mut items: Vec<_> = test.items.iter().rev().collect();
                while let Some(item) = items.pop() {
                    let StmtKind::Item(decl) = &ast.stmt(*item).kind else { continue };
                    match &decl.kind {
                        DeclKind::Import(import) => take(import),
                        DeclKind::Test(test) => items.extend(test.items.iter().rev()),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Whether an import's path names a source file, and not a module of the
/// host's.
pub fn is_source(path: &[u8]) -> bool {
    [&b"./"[..], b"../", b"/"].iter().any(|start| path.starts_with(start))
}

/// The path of the file that `import` names in the file `from`, as text: `.`
/// and `..` are taken out, and `.ents` is added where it is not written.
pub fn path_of(import: &str, from: &str) -> String {
    // (`C:\app\main.ents`: the parts of a path of Windows)
    let windows = !from.starts_with('/') && from.contains('\\');
    let apart = |c: char| c == '/' || windows && c == '\\';
    let (root, folders) = match from.find(apart) {
        Some(root) => from.split_at(root + 1),
        None => ("", from),
    };
    let mut parts: Vec<&str> = Vec::new();
    if !import.starts_with('/') {
        parts.extend(folders.split(apart));
        parts.pop();
    }
    for part in import.split(apart) {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            part => parts.push(part),
        }
    }
    let path = format!("{root}{}", parts.join(if windows { "\\" } else { "/" }));
    // (asked of the path that it is, and not of how it is written)
    if path.ends_with(".ents") {
        path
    } else {
        path + ".ents"
    }
}

/// The path of a file as it is written from a folder.
pub fn path_from(folder: &str, path: &str) -> String {
    let parts = |path: &'_ str| -> Vec<String> { path.split(['/', '\\']).map(str::to_string).collect() };
    let (from, to) = (parts(folder), parts(path));
    let same = from.iter().zip(&to[..to.len() - 1]).take_while(|(a, b)| a == b).count();
    let up = from[same..].iter().map(|_| "..".to_string());
    up.chain(to[same..].iter().cloned()).collect::<Vec<_>>().join("/")
}

/// The last part of a path: the file's name.
pub fn name_of(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// A file that was given.
struct Read {
    text: String,
    /// Its tree, until it is put with the others
    parsed: Result<Ast, SyntaxError>,
    /// The paths of the files it imports, in the order written, each with
    /// where the path is
    imports: Vec<(String, u32)>,
}

pub struct Loader {
    entry: String,
    /// Whether the entry's tests are part of the program, with what they
    /// import. Those of a file that is imported never are (reference 12.4).
    tests: bool,
    reads: Vec<Read>,
    /// What was given for each path: one of `reads`, or no file
    answers: HashMap<String, Option<usize>>,
    /// Which of `reads` each file is, by what it is (`Given::is`)
    known: HashMap<String, usize>,
    wanted: Vec<String>,
}

/// The files of a program, in order: what each is of `reads`, and the path
/// it was first asked for by.
struct Walked {
    files: Vec<(usize, String)>,
    /// For each file, which file each of its imports is
    links: Vec<Vec<usize>>,
    errors: Vec<LoadError>,
    /// Paths that nothing was given for yet
    unknown: Vec<String>,
}

/// No text is longer than a place in it can say.
const MOST: u64 = u32::MAX as u64;

impl Loader {
    /// The files that a program needs, from its entry's path on, which is
    /// whole. `tests`: what the entry's tests import too.
    pub fn new(entry: &str, tests: bool) -> Loader {
        Loader {
            entry: entry.to_string(),
            tests,
            reads: Vec::new(),
            answers: HashMap::new(),
            known: HashMap::new(),
            wanted: vec![entry.to_string()],
        }
    }

    /// The same, of an entry that is there already, with its tree or what of
    /// it reads.
    pub fn from(entry: &str, file: Given, ast: Ast) -> Loader {
        let mut loader = Loader::new(entry, true);
        loader.put(entry, Some((file, Ok(ast))));
        loader
    }

    /// The paths of the files that are wanted now. None once the program is
    /// whole.
    pub fn wanted(&mut self) -> &[String] {
        if self.wanted.is_empty() {
            // (a file that is read by a link imports from beside the path
            // that it was first asked for by, which only the walk knows)
            self.wanted = self.walk().unknown;
        }
        &self.wanted
    }

    /// The file of a path that was asked for, or none where there is none.
    pub fn give(&mut self, path: &str, file: Option<Given>) {
        // (one that is known is not parsed again)
        let parsed = |file: Given| {
            let parsed = if self.known.contains_key(&file.is) { Ok(Ast::default()) } else { parse(&file.text) };
            (file, parsed)
        };
        let file = file.map(parsed);
        self.put(path, file);
    }

    fn put(&mut self, path: &str, file: Option<(Given, Result<Ast, SyntaxError>)>) {
        self.wanted.retain(|wanted| wanted != path);
        let before = self.reads.len();
        let read = file.map(|(file, parsed)| match self.known.get(&file.is) {
            Some(&read) => read,
            None => {
                let tests = self.tests && path == self.entry;
                let written = |import: &ImportDecl| (String::from_utf8_lossy(&import.module.bytes).into_owned(), import.module.span.start);
                let imports = |ast: &Ast| imports_of(ast, &ast.decls, tests).into_iter().map(written).collect();
                let imports = parsed.as_ref().map_or(Vec::new(), imports);
                self.reads.push(Read { text: file.text, parsed, imports });
                self.known.insert(file.is, self.reads.len() - 1);
                self.reads.len() - 1
            }
        });
        self.answers.insert(path.to_string(), read);
        // What a new file imports is asked for at once, as from this path.
        // One that is known is not looked through again: by a link to its own
        // folder it has a path without an end, and what it imports by another
        // path than its first is no part of the program.
        for (import, _) in self.reads[before..].iter().flat_map(|read| &read.imports) {
            let import = path_of(import, path);
            if !self.answers.contains_key(&import) && !self.wanted.contains(&import) {
                self.wanted.push(import);
            }
        }
    }

    /// Goes through the files from the entry, depth first, with a list of
    /// where it is, so that a long chain of imports takes no stack.
    fn walk(&self) -> Walked {
        let mut out = Walked { files: Vec::new(), links: Vec::new(), errors: Vec::new(), unknown: Vec::new() };
        // The number of each of `reads` among the files
        let mut numbers: HashMap<usize, usize> = HashMap::new();
        // The files that import each other to here, each with the next of
        // its imports
        let mut chain: Vec<(usize, usize)> = Vec::new();
        let mut open: HashSet<usize> = HashSet::new();
        // What is wrong with a file is said once, however many import it,
        // and by whatever paths
        let mut said: HashSet<String> = HashSet::new();
        let mut refused: HashSet<usize> = HashSet::new();
        let mut next = Some(self.entry.clone());
        loop {
            if let Some(path) = next.take() {
                let mut first = false;
                let file = match self.answers.get(&path) {
                    None => {
                        if said.insert(path.clone()) {
                            out.unknown.push(path);
                        }
                        None
                    }
                    Some(None) => {
                        if said.insert(path.clone()) {
                            out.errors.push(LoadError { message: format!("Module not found: {path}"), path });
                        }
                        None
                    }
                    Some(Some(read)) => match (&self.reads[*read].parsed, numbers.get(read)) {
                        (Err(error), _) => {
                            if refused.insert(*read) {
                                out.errors.push(LoadError { message: error.render(&self.reads[*read].text), path });
                            }
                            None
                        }
                        (Ok(_), Some(&file)) => {
                            if open.contains(&file) {
                                let around = chain.iter().map(|(file, _)| *file).chain([file]);
                                let names: Vec<&str> = around.map(|file| name_of(&out.files[file].1)).collect();
                                let message = format!("Import cycle detected: {}", names.join(" → "));
                                out.errors.push(LoadError { path: out.files[file].1.clone(), message });
                            }
                            Some(file)
                        }
                        (Ok(_), None) => {
                            let file = out.files.len();
                            numbers.insert(*read, file);
                            out.files.push((*read, path));
                            out.links.push(Vec::new());
                            first = true;
                            Some(file)
                        }
                    },
                };
                // (the link of the import that asked for it)
                if let Some(&(importer, _)) = chain.last() {
                    out.links[importer].push(file.unwrap_or(usize::MAX));
                }
                if let Some(file) = file.filter(|_| first) {
                    open.insert(file);
                    chain.push((file, 0));
                }
            }
            let Some((file, at)) = chain.last_mut() else { return out };
            let (read, path) = &out.files[*file];
            match self.reads[*read].imports.get(*at) {
                Some((import, _)) => {
                    *at += 1;
                    next = Some(path_of(import, path));
                }
                None => {
                    open.remove(file);
                    chain.pop();
                }
            }
        }
    }

    /// The program, once nothing is wanted: or everything that is wrong with
    /// its files, in the order that they are imported.
    pub fn finish(self) -> Result<Sources, Vec<LoadError>> {
        self.finish_within(MOST)
    }

    fn finish_within(mut self, most: u64) -> Result<Sources, Vec<LoadError>> {
        let walked = self.walk();
        if !walked.errors.is_empty() || !walked.unknown.is_empty() {
            let missing = |path: String| LoadError { message: format!("Module not found: {path}"), path };
            return Err(walked.errors.into_iter().chain(walked.unknown.into_iter().map(missing)).collect());
        }
        let mut text = String::new();
        let mut ast = Ast::default();
        let mut files: Vec<File> = Vec::new();
        let mut links = HashMap::new();
        for ((read, path), to) in walked.files.into_iter().zip(walked.links) {
            let read = &mut self.reads[read];
            if !files.is_empty() {
                text.push('\n');
            }
            if text.len() as u64 + read.text.len() as u64 >= most {
                let message = "the source files of a program are less than 4 GiB together".to_string();
                return Err(vec![LoadError { path, message }]);
            }
            let start = text.len() as u32;
            text.push_str(&read.text);
            let tree = std::mem::replace(&mut read.parsed, Ok(Ast::default())).expect("the walk has the files that parse");
            let first = ast.decls.len();
            if files.is_empty() {
                ast = tree;
            } else {
                ast.append(tree, start);
            }
            links.extend(read.imports.iter().zip(to).map(|((_, at), file)| (start + at, file)));
            files.push(File { path, span: Span::new(start, text.len() as u32), decls: first..ast.decls.len() });
        }
        Ok(Sources { lines: LineIndex::new(&text), text, ast, files, links })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The program of these files, each with its path, the entry's first.
    /// What is wanted is given from its first on, or from its last.
    fn loaded(files: &[(&str, &str)], last_first: bool) -> Result<Sources, Vec<LoadError>> {
        let mut loader = Loader::new(files[0].0, true);
        loop {
            let wanted = loader.wanted();
            let Some(path) = (if last_first { wanted.last() } else { wanted.first() }).cloned() else { break };
            // (a link is written `-> path`)
            let text = |path: &str| files.iter().find(|(of, _)| *of == path).map(|(_, text)| text.to_string());
            let file = text(&path).map(|found| match found.strip_prefix("-> ") {
                Some(to) => Given { text: text(to).expect("the link's file"), is: to.to_string() },
                None => Given { text: found, is: path.clone() },
            });
            loader.give(&path, file);
        }
        loader.finish()
    }

    fn paths(files: &[(&str, &str)]) -> Vec<String> {
        let shown = |last_first| match loaded(files, last_first) {
            Ok(sources) => sources.files.into_iter().map(|file| file.path).collect::<Vec<_>>(),
            Err(errors) => errors.into_iter().map(|error| error.message).collect(),
        };
        let first = shown(false);
        assert_eq!(first, shown(true), "the order of the answers changes the program");
        first
    }

    #[test]
    fn a_program_is_in_the_folder_of_all_its_files() {
        let of = |paths: &[&str]| {
            let files = paths.iter().map(|path| File { path: path.to_string(), span: Span::new(0, 0), decls: 0..0 }).collect();
            let sources = Sources { lines: LineIndex::new(""), text: String::new(), ast: Ast::default(), files, links: HashMap::new() };
            sources.folder_of(&(0..paths.len()).collect::<Vec<_>>())
        };
        assert_eq!(of(&["/app/src/main.ents"]), "/app/src");
        assert_eq!(of(&["/app/src/main.ents", "/app/srcs/a.ents", "/app/src/b/c.ents"]), "/app");
        assert_eq!(of(&["/main.ents", "/lib.ents"]), "");
        assert_eq!(of(&["C:\\app\\main.ents", "C:\\app\\lib\\a.ents"]), "C:/app");
    }

    #[test]
    fn a_path_is_resolved_as_text() {
        let from = "/app/src/main.ents";
        assert_eq!(path_of("./util", from), "/app/src/util.ents");
        assert_eq!(path_of("./a/../a/./util.ents", from), "/app/src/a/util.ents");
        assert_eq!(path_of("../../../../lib/set", from), "/lib/set.ents");
        assert_eq!(path_of("./util.ents/.", from), "/app/src/util.ents");
        assert_eq!(path_of("./a/../util.ents/", from), "/app/src/util.ents");
        assert_eq!(path_of("./util.ents/..", from), "/app/src.ents");
        assert_eq!(path_of("/lib/set", from), "/lib/set.ents");
        assert_eq!(path_of("./lib/set", "main.ents"), "lib/set.ents");
        assert_eq!(path_of("../lib/set", "C:\\app\\main.ents"), "C:\\lib\\set.ents");
        assert_eq!(path_of("/lib/set", "C:\\app\\main.ents"), "C:\\lib\\set.ents");
    }

    #[test]
    fn files_are_in_the_order_they_are_imported() {
        let files = [
            ("/m.ents", "import \"./b\" (\"x\")\ntest \"t\" { test \"u\" { import \"./c\" (\"z\") } }\nimport \"./a\" (\"y\")\n"),
            ("/a.ents", "import \"./d\" (\"w\")\n"),
            ("/b.ents", "import \"./d\" (\"w\")\nimport \"env\" \"f\" func f()\n"),
            // (the tests of a file that is imported are none of the program)
            ("/c.ents", "test \"c\" { import \"./no\" (\"x\") }\n"),
            ("/d.ents", ""),
        ];
        assert_eq!(paths(&files), ["/m.ents", "/b.ents", "/d.ents", "/c.ents", "/a.ents"]);
        let sources = loaded(&files, true).unwrap_or_else(|_| panic!());
        assert_eq!(sources.in_order(false), [2, 1, 4, 0]);
        assert_eq!(sources.in_order(true), [2, 1, 3, 4, 0]);
        for (i, file) in sources.files.iter().enumerate() {
            let own = files.iter().find(|(path, _)| *path == file.path).expect("a file").1;
            assert_eq!(file.span.text(&sources.text), own);
            assert_eq!(sources.decls(i).len(), parse(own).unwrap().decls.len());
            assert_eq!(sources.file_at(file.span.start), i);
            assert_eq!(sources.file_at(file.span.end), i);
            assert_eq!(sources.line_col(file.span.start), (1, 1));
        }
        assert_eq!(sources.line_col(sources.files[1].span.start + 20), (2, 2));
        let imports = sources.decls(4).iter().map(|decl| match &decl.kind {
            DeclKind::Import(import) => sources.imported(import),
            _ => None,
        });
        assert_eq!(imports.collect::<Vec<_>>(), [Some(2)]);
    }

    #[test]
    fn one_file_by_two_paths_is_one() {
        let files = [
            ("/m.ents", "import \"./a/link\" (\"f\")\nimport \"./b/other\" (\"f\")\nimport \"./b/../a/link\" (\"f\")\n"),
            ("/a/link.ents", "-> /b/other.ents"),
            ("/b/other.ents", "import \"./near\" (\"g\")\n"),
            ("/a/near.ents", ""),
        ];
        assert_eq!(paths(&files), ["/m.ents", "/a/link.ents", "/a/near.ents"]);
    }

    /// A folder that has links to itself, or one that says that each path in
    /// it is the one file, has no end of paths to a file.
    #[test]
    fn a_file_is_looked_through_once() {
        let answers: [fn(&str) -> bool; 2] =
            [|path| path.split('/').all(|part| ["", "x", "y", "m.ents", "lib.ents"].contains(&part)), |_| true];
        for answers in answers {
            let mut loader = Loader::new("/m.ents", true);
            let mut asked = Vec::new();
            while let Some(path) = loader.wanted().first().cloned() {
                assert!(asked.len() < 20, "{asked:?}");
                let lib = path.ends_with("/lib.ents");
                let text = if lib { "import \"./x/lib\" (\"f\")\nimport \"./y/lib\" (\"f\")\n" } else { "import \"./x/lib\" (\"f\")\n" };
                let given = Given { text: text.into(), is: if lib { "/lib.ents" } else { "/m.ents" }.into() };
                loader.give(&path, answers(&path).then_some(given));
                asked.push(path);
            }
            assert_eq!(asked, ["/m.ents", "/x/lib.ents", "/x/x/lib.ents", "/x/y/lib.ents"]);
            let Err(errors) = loader.finish() else { panic!("each imports itself") };
            let said: Vec<_> = errors.iter().map(|error| error.message.as_str()).collect();
            assert_eq!(said, ["Import cycle detected: m.ents → lib.ents → lib.ents"; 2]);
        }
    }

    #[test]
    fn all_that_is_wrong_with_the_files_is_said() {
        let files = [
            ("/m.ents", "import \"./no\" (\"f\")\nimport \"./bad\" (\"f\")\nimport \"./a\" (\"f\")\nimport \"./no\" (\"g\")\n"),
            ("/bad.ents", "func f( {\n"),
            ("/a.ents", "import \"./b\" (\"f\")\n"),
            ("/b.ents", "import \"./a\" (\"f\")\nimport \"./bad\" (\"f\")\nimport \"./same\" (\"f\")\n"),
            ("/same.ents", "-> /bad.ents"),
        ];
        let said = paths(&files);
        assert_eq!(said.len(), 3);
        assert_eq!(said[0], "Module not found: /no.ents");
        assert!(said[1].starts_with("Line 1, col "), "{}", said[1]);
        assert_eq!(said[2], "Import cycle detected: m.ents → a.ents → b.ents → a.ents");
    }

    #[test]
    fn a_long_chain_takes_no_stack() {
        let mut files: Vec<(String, String)> =
            (0..20_000).map(|i| (format!("/{i}.ents"), format!("import \"./{}\" (\"f\")\n", i + 1))).collect();
        files.push(("/20000.ents".into(), String::new()));
        let mut loader = Loader::new("/0.ents", false);
        while let Some(path) = loader.wanted().first().cloned() {
            let i: usize = path[1..path.len() - 5].parse().unwrap();
            loader.give(&path, Some(Given { text: files[i].1.clone(), is: path.clone() }));
        }
        let Ok(sources) = loader.finish() else { panic!() };
        assert_eq!(sources.files.len(), 20_001);
    }

    #[test]
    fn the_texts_are_bounded_together() {
        let mut loader = Loader::new("/a.ents", false);
        loader.give("/a.ents", Some(Given { text: "import \"./b\" (\"f\")\n".into(), is: "a".into() }));
        loader.give("/b.ents", Some(Given { text: "// more\n".into(), is: "b".into() }));
        let Err(errors) = loader.finish_within(25) else { panic!() };
        assert_eq!((errors.len(), errors[0].path.as_str()), (1, "/b.ents"));
    }

    /// The tree of a file put after another's is the tree of the two texts
    /// written as one.
    #[test]
    fn a_tree_is_the_same_behind_another() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let before = "func f(a: u8) -> u8 {\n  let b = (a, 1)\n  return b.0\n}\n";
        let mut sources = 0;
        for folder in ["examples", "lib"] {
            let mut folders = vec![std::path::PathBuf::from(format!("{root}/{folder}"))];
            while let Some(folder) = folders.pop() {
                for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        folders.push(path);
                    } else if path.extension().is_some_and(|end| end == "ents") {
                        let text = std::fs::read_to_string(&path).expect("a source");
                        // (a shebang line stands at the start of a text alone)
                        let text = if text.starts_with("#!") { text.split_once('\n').map_or("", |(_, rest)| rest) } else { &text };
                        let Ok(alone) = parse(text) else { continue };
                        let mut both = parse(before).expect("it parses");
                        both.append(alone, before.len() as u32);
                        let whole = parse(&format!("{before}{text}")).expect("it parses");
                        assert!(format!("{both:?}") == format!("{whole:?}"), "{}", path.display());
                        sources += 1;
                    }
                }
            }
        }
        assert!(sources > 50, "{sources}");
    }
}
