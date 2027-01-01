//! The modules of a program, each a file of it (reference 7.1, Source
//! modules): what the names of each mean, what it gives those that import
//! it, and what its own imports of other files are.
//!
//! The program is one: a function, a global, a type or a def of another
//! module is known by the number it has there, and an import puts that under
//! a name here. All the texts lie in one, so a name says by its place which
//! module it is of, and means there what that module's names mean: also
//! where the value of a def is read again as it is written, in another
//! module than the one that declares it.

use std::collections::{HashMap, HashSet};

use super::check::{Checker, DefState, Named, Symbol, TypeOfImport, TypeState};
use super::generics::{is_generic, joined_class, Given};
use super::hir::{Func, FuncId, GlobalId, Import};
use super::imports::{as_wat, known_as, text, Imported, What};
use super::memory::DataState;
use super::types::{Brand, Class, Home, TyId, TyKind};
use crate::diag::Diagnostic;
use crate::load::{name_of, path_from};
use crate::syntax::ast::{self, ImportKind, ParamKind};

/// A name as it is written: its text, and where.
#[derive(Clone, Copy)]
pub struct Called<'n> {
    pub text: &'n str,
    pub at: u32,
}

impl<'n> From<&'n ast::Name> for Called<'n> {
    fn from(name: &'n ast::Name) -> Self {
        Called { text: &name.text, at: name.span.start }
    }
}

impl<'n> From<&&'n ast::Name> for Called<'n> {
    fn from(name: &&'n ast::Name) -> Self {
        (*name).into()
    }
}

impl<'n> From<(&'n str, u32)> for Called<'n> {
    fn from((text, at): (&'n str, u32)) -> Self {
        Called { text, at }
    }
}

/// A name of a module.
pub(super) struct Declared<'a> {
    pub name: String,
    pub symbol: Symbol,
    /// Where it is written
    pub at: u32,
    /// Of an import of another file, where that is, and the import: a
    /// constant above it does not see it
    pub imported: Option<(u32, &'a ast::ImportDecl)>,
}

#[derive(Default)]
pub(super) struct Module<'a> {
    /// Its names, in the order declared
    pub names: Vec<Declared<'a>>,
    by_name: HashMap<String, usize>,
    /// What it gives those that import it, by the name it is exported by
    exports: HashMap<String, Symbol>,
    /// The names of the variants of the enums that are left out, their
    /// name being another declaration's: a use of one says nothing more
    pub left_out: HashSet<&'a str>,
    /// The names of those enums
    pub left_out_enums: HashSet<&'a str>,
    /// The names that two types have, and those of generic functions that
    /// another declaration has too: a use of one that may be of the other
    /// says nothing more
    pub contested: HashSet<String>,
    /// Its file's name in a name, `util`, with a number where another module
    /// of the program has that too
    tag: String,
    /// Where it is, from the folder that the program is in: what tells a
    /// brand of its own from another's of the name, in the names of
    /// instances. Nothing in a program of one file.
    home: String,
    /// What its functions, globals and data are called after in the wasm
    /// module, `util$`: nothing for the entry's
    pub prefix: String,
    /// Only tests import it: it is in a test build alone, and its data lies
    /// after the program's
    pub late: bool,
}

impl<'a> Module<'a> {
    pub fn declared(&self, name: &str) -> Option<&Declared<'a>> {
        self.by_name.get(name).map(|&i| &self.names[i])
    }

    pub fn symbol(&self, name: &str) -> Option<Symbol> {
        self.declared(name).map(|declared| declared.symbol)
    }
}

/// What is wrong with a declaration, an instance or an application of one
/// module, for another that uses it: where, and what was said.
#[derive(Clone)]
pub(super) struct Wrong {
    pub at: u32,
    pub message: String,
    /// The application of a generic type whose body it is in, where the
    /// message does not name it
    pub within: Option<String>,
}

impl Wrong {
    pub fn of(said: &Diagnostic) -> Self {
        Wrong { at: said.span.start, message: said.message.clone(), within: None }
    }

    /// With the application that it is in, as the error says it.
    pub fn named(self) -> Self {
        let within = self.within.map_or(String::new(), |shown| format!(", in {shown}"));
        Wrong { message: self.message + &within, within: None, ..self }
    }
}

/// A module that is checked, with how many functions and types there were
/// before it, and turns of data: its own come from there on, up to those of
/// the next.
pub(super) struct Begun {
    pub file: usize,
    funcs: usize,
    types: usize,
    pub turns: usize,
}

/// A file's name as the first part of a name: without its folders and its
/// `.ents`, and with a `_` for all but ASCII letters and digits.
fn tag(path: &str) -> String {
    let name = name_of(path);
    let name = name.strip_suffix(".ents").unwrap_or(name);
    name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect()
}

impl<'a> Checker<'a> {
    /// Checks the modules of the program, each after those it imports: the
    /// entry last.
    pub(super) fn all_modules(&mut self, tests: bool) {
        let sources = self.sources;
        let (program, order) = (sources.in_order(false), sources.in_order(tests));
        // The build with tests calls the program's as the one without does,
        // and has their data where that has it, though a test may import a
        // file before the program does. What only tests import has its data
        // after that of the tests.
        let late = order.iter().filter(|file| !program.contains(file));
        let mut rank = vec![0; sources.files.len()];
        let folder = sources.folder_of(&program);
        let mut numbers: HashMap<String, u32> = HashMap::new();
        for (place, &file) in program.iter().chain(late).enumerate() {
            rank[file] = place;
            let tag = tag(&sources.files[file].path);
            let number = numbers.entry(tag.clone()).or_insert(0);
            *number += 1;
            let module = &mut self.modules[file];
            module.late = !program.contains(&file);
            module.tag = if *number == 1 { tag } else { format!("{tag}~{number}") };
            if file != 0 {
                module.prefix = format!("{}$", module.tag);
            }
            if file != 0 || program.len() > 1 {
                // (a part of the names of instances, without what those
                // set their own parts apart by)
                module.home = as_wat(&path_from(&folder, &sources.files[file].path), "!#$&*+-./?^_`");
            }
        }
        // What is written of each, in the order that the files are loaded
        let mut written: Vec<(Vec<Func>, Vec<Import>)> = sources.files.iter().map(|_| Default::default()).collect();
        for file in order {
            self.current = file;
            self.begun.push(Begun { file, funcs: self.funcs.len(), types: self.type_decls.len(), turns: self.turns.len() });
            self.module(tests && file == 0);
            self.export_names();
            written[file] = (std::mem::take(&mut self.program.funcs), std::mem::take(&mut self.program.imports));
        }
        self.put_in();
        self.told_once_put_in();
        let (mut funcs, imports): (Vec<_>, Vec<_>) = written.into_iter().unzip();
        self.program.imports = imports.into_iter().flatten().collect();
        let instances = self.place_instances(&mut funcs);
        self.order_data(&rank, &instances);
        // A function's number is its place among the functions declared,
        // which a test between them must not move: tests come after.
        let (tests, funcs): (Vec<_>, Vec<_>) = funcs.into_iter().flatten().partition(|func| func.of_test);
        self.program.funcs = funcs;
        self.program.funcs.extend(tests);
        self.wasm_limits();
    }

    /// What is wrong with the program, by its files: those a file imports
    /// before it, with what the tests import where they do.
    pub(super) fn by_file(&mut self) {
        let mut rank = vec![0; self.sources.files.len()];
        for (i, file) in self.sources.in_order(true).into_iter().enumerate() {
            rank[file] = i;
        }
        self.diagnostics.sort_by_key(|said| rank[self.sources.file_at(said.span.start)]);
    }

    /// The module being checked.
    pub fn names(&self) -> &Module<'a> {
        &self.modules[self.current]
    }

    pub fn names_mut(&mut self) -> &mut Module<'a> {
        &mut self.modules[self.current]
    }

    /// Whether a place is in the module being checked. In another one no
    /// variable is seen, and all of its names are.
    pub fn is_here(&self, at: u32) -> bool {
        let span = self.sources.files[self.current].span;
        span.start <= at && at <= span.end
    }

    /// A name that is made here, or taken from what is known of the
    /// function being checked: it is one of the module being checked.
    pub fn here<'n>(&self, text: &'n str) -> Called<'n> {
        Called { text, at: self.sources.files[self.current].span.start }
    }

    /// The module that a place is in.
    pub fn module_at(&self, at: u32) -> &Module<'a> {
        if self.is_here(at) {
            self.names()
        } else {
            &self.modules[self.sources.file_at(at)]
        }
    }

    /// What `check` finds in the module that a place is in. One that was
    /// checked before this one is seen whole: none of it is below the code
    /// that is checked.
    pub fn in_file<T>(&mut self, at: u32, check: impl FnOnce(&mut Self) -> T) -> T {
        use std::mem::replace;
        if self.is_here(at) {
            return check(self);
        }
        let file = self.sources.file_at(at);
        let around = (replace(&mut self.current, file), replace(&mut self.declaring, false));
        let above = (replace(&mut self.defs_above, usize::MAX), replace(&mut self.globals_above, u32::MAX));
        let others = (replace(&mut self.funcs_above, u32::MAX), replace(&mut self.generics_above, usize::MAX));
        let before = replace(&mut self.data_before, u32::MAX);
        let found = check(self);
        self.data_before = before;
        (self.funcs_above, self.generics_above) = others;
        (self.defs_above, self.globals_above) = above;
        (self.current, self.declaring) = around;
        found
    }

    /// The module that a function is declared in.
    pub fn module_of(&self, func: FuncId) -> usize {
        self.last_begun(|module| module.funcs <= func.0 as usize)
    }

    /// The last module that had this many before it.
    pub fn last_begun(&self, before: impl Fn(&Begun) -> bool) -> usize {
        self.begun[self.begun.partition_point(before) - 1].file
    }

    /// A function in the name of an instance that it is given to: with its
    /// module, where that is another than `home`, the generic's.
    pub fn name_given(&self, func: FuncId, home: usize) -> String {
        let (name, file) = (&self.funcs[func.0 as usize].name, self.module_of(func));
        if file == home {
            name.clone()
        } else {
            format!("{name}@{}", self.modules[file].tag)
        }
    }

    /// The same, as a message shows that instance.
    pub fn shown_given(&self, func: FuncId, home: usize) -> String {
        let (name, file) = (&self.funcs[func.0 as usize].name, self.module_of(func));
        if file == home {
            name.clone()
        } else {
            format!("{name} ({})", self.sources.shown(file))
        }
    }

    /// Where what a type is known by is declared, for its name in the name
    /// of an instance.
    pub fn home(&self, of: Home) -> &str {
        let file = match of {
            Home::Declared(id) => self.file_of_type(id),
            Home::Applied(id) => self.sources.file_at(self.type_funcs[id as usize].declared_at()),
            Home::Func(id) => self.module_of(id),
        };
        &self.modules[file].home
    }

    /// The file that a type is declared in, by the number of its declaration.
    pub fn file_of_type(&self, id: u32) -> usize {
        self.last_begun(|module| module.types <= id as usize)
    }

    /// A place as a message says it: with its file where that is another
    /// than the one being checked.
    pub fn line_col(&self, at: u32) -> String {
        let (line, col) = self.sources.line_col(at);
        if self.is_here(at) {
            format!("{line}:{col}")
        } else {
            format!("{}:{line}:{col}", self.sources.shown(self.sources.file_at(at)))
        }
    }

    /// What was said in another module, as this one is told: a place that it
    /// names has that file, and after it where it was said.
    pub(super) fn said_elsewhere(&self, Wrong { at, message, .. }: &Wrong) -> (String, String) {
        const FIRST: &str = "(first declared at ";
        let file = self.sources.file_at(*at);
        let mut told = String::new();
        let mut rest = message.as_str();
        while let Some(found) = rest.find(FIRST) {
            let (before, after) = rest.split_at(found + FIRST.len());
            told.push_str(before);
            // (one that is in another file yet has its name)
            if after.starts_with(|c: char| c.is_ascii_digit()) {
                told += &format!("{}:", self.sources.shown(file));
            }
            rest = after;
        }
        (told + rest, format!("({})", self.line_col(*at)))
    }

    /// The module's symbol of a name, as the code being checked sees it: a
    /// constant sees no def or data declared below it, and a def's value does not
    /// see the def, which a type in it could name. (One in a test sees all
    /// of the module.)
    pub fn visible_symbol<'n>(&self, name: impl Into<Called<'n>>) -> Option<Symbol> {
        self.symbol_seen(name.into(), self.below_seen)
    }

    /// The symbol to propose for a name that nothing declares: a type's
    /// length is offered what the constant around it sees.
    pub fn offered_symbol<'n>(&self, name: impl Into<Called<'n>>) -> Option<Symbol> {
        self.symbol_seen(name.into(), false)
    }

    fn symbol_seen(&self, name: Called, below: bool) -> Option<Symbol> {
        let all = !self.constant || below || !self.is_here(name.at);
        if let Some(symbol) = self.own_symbol(name) {
            return Some(symbol);
        }
        let declared = self.module_at(name.at).declared(name.text)?;
        let seen = match declared.imported {
            // (a type and a variant, which a capital says it is, are seen
            // wherever they are declared)
            Some((at, _)) => all || at < self.data_before || self.cx.test.is_some() || name.text.starts_with(char::is_uppercase),
            None => match declared.symbol {
                Symbol::Def(id) => (all || id < self.defs_above) && !matches!(self.defs[id].state, DefState::Busy),
                // (nor a global declared below it; one above is no constant)
                Symbol::Global(id) => all || id.0 < self.globals_above,
                Symbol::Func(id) => all || id.0 < self.funcs_above,
                Symbol::Generic(number) => all || number < self.generics_above,
                Symbol::Data(id) => {
                    let pending = matches!(self.datas[id], DataState::Pending);
                    all || !pending || self.data_decls[id].1.start < self.data_before
                }
                _ => true,
            },
        };
        seen.then_some(declared.symbol)
    }

    pub fn lookup_symbol<'n>(&self, name: impl Into<Called<'n>>) -> Option<Symbol> {
        let name = name.into();
        self.own_symbol(name).or_else(|| self.module_symbol(name))
    }

    /// The symbol a name has in its module, whatever is around the code that
    /// is checked.
    pub fn module_symbol<'n>(&self, name: impl Into<Called<'n>>) -> Option<Symbol> {
        let name = name.into();
        self.module_at(name.at).symbol(name.text)
    }

    /// What to write for a name that nothing declares, where it is a variant
    /// of an enum that is imported without it: from a file that exports it,
    /// or that no file imported from does. (A file may export an enum by the
    /// name of a type alone, and its variants not.)
    pub fn variant_not_imported(&self, name: &str, at: u32) -> Option<String> {
        let done = |id: usize| match self.type_decls[id] {
            TypeState::Done(ty) => Some(ty),
            _ => None,
        };
        let mut first = None;
        for declared in &self.module_at(at).names {
            let (Some((_, import)), Symbol::Type(id)) = (declared.imported, declared.symbol) else { continue };
            let Some(ty) = done(id).filter(|&ty| self.types().variants(ty).is_some_and(|all| all.iter().any(|v| v.name == name))) else {
                continue;
            };
            let Some(of) = self.declared_name(ty) else { continue };
            let module = text(&import.module);
            let exports = self.sources.imported(import).map(|file| &self.modules[file].exports);
            let exported = match exports.and_then(|exports| exports.get(name)) {
                Some(&Symbol::Variant(theirs, _)) => done(theirs).is_some_and(|theirs| self.types().same(theirs, self.types().bare(ty))),
                _ => false,
            };
            if exported {
                return Some(format!(
                    "it is a variant of {of}, and a variant is imported by its name too, as in import \"{module}\" (\"{name}\")"
                ));
            }
            first.get_or_insert_with(|| format!("it is a variant of {of}, which '{module}' does not export"));
        }
        first
    }

    /// What a name is before it is the module's: a test's own, and in a
    /// generic what the check is made for.
    fn own_symbol(&self, name: Called) -> Option<Symbol> {
        if let Some((Named::Own(symbol), ..)) = self.scoped(name) {
            return Some(symbol);
        }
        self.given(name).map(|given| match given {
            Given::Type(_) => Symbol::Given,
            Given::Func(id) => Symbol::Func(id),
        })
    }

    /// Declares a name of the module. Gives what has the name already, if
    /// something does, having said so.
    pub(super) fn declare(&mut self, name: &ast::Name, symbol: Symbol, at: u32) -> Option<Symbol> {
        self.declare_as(name, symbol, at, None)
    }

    fn declare_as(&mut self, name: &ast::Name, symbol: Symbol, at: u32, imported: Option<(u32, &'a ast::ImportDecl)>) -> Option<Symbol> {
        let declared = Declared { name: name.text.clone(), symbol, at: name.span.start, imported };
        let module = self.names_mut();
        let Some(&first) = module.by_name.get(&name.text) else {
            module.by_name.insert(name.text.clone(), module.names.len());
            module.names.push(declared);
            return None;
        };
        let held = module.names[first].symbol;
        // A generic's name is its alone: what else declares it is no
        // second one of anything, and its uses are left alone
        let generic = |symbol: Symbol| matches!(symbol, Symbol::Generic(_));
        if generic(held) || generic(symbol) {
            if generic(held) {
                module.contested.insert(name.text.clone());
            }
            self.error(at, format!("'{}' is already declared: a generic function's name is unique in its module", name.text));
            return Some(held);
        }
        // (a function that was refused a type's name does not hold it)
        let capital = name.text.starts_with(|c: char| c.is_ascii_uppercase());
        if capital && matches!(held, Symbol::Func(_)) && !matches!(symbol, Symbol::Func(_)) {
            module.names[first] = declared;
            return None;
        }
        // Two functions, or two of the capitalised names (types, enums
        // and their variants, and an import of none that there is): the
        // second says where the first is
        let capitalised = |symbol: Symbol| {
            matches!(symbol, Symbol::Type(_) | Symbol::TypeFunc(_) | Symbol::Variant(..)) || capital && matches!(symbol, Symbol::Other)
        };
        let types = capitalised(held) && capitalised(symbol);
        if types {
            module.contested.insert(name.text.clone());
        }
        let alike = types || matches!((held, symbol), (Symbol::Func(_), Symbol::Func(_)));
        let whence = if alike { format!(" (first declared at {})", self.line_col(self.names().names[first].at)) } else { String::new() };
        // (one that cannot be called is known with a % first)
        self.error(at, format!("'{}' is already declared{whence}", name.text.trim_start_matches('%')));
        Some(held)
    }

    /// What an import calls `name` is this function in the module. (One
    /// that imports it again declares no name: the first is what the name
    /// means.)
    pub(super) fn rebind(&mut self, name: &ast::Name, to: FuncId) {
        let module = self.names_mut();
        let Some(&i) = module.by_name.get(&name.text) else { return };
        if module.names[i].at == name.span.start {
            module.names[i].symbol = Symbol::Func(to);
        }
    }

    /// What the module gives those that import it: what it declares, and of
    /// an enum its variants too, each by its own name. What has the name of a
    /// declaration that is refused it is no export for that: a type is not
    /// there then, and of a function, a global or a def nothing more is said.
    fn export_names(&mut self) {
        let mut exports: HashMap<String, Symbol> = HashMap::new();
        let declared = |name: &ast::Name| self.names().declared(&name.text).filter(|first| first.at == name.span.start);
        for decl in self.sources.decls(self.current) {
            let ast::DeclKind::Export { name: written, item } = &decl.kind else { continue };
            let own = match &item.kind {
                ast::DeclKind::Func(func) => func.name.as_ref(),
                ast::DeclKind::TypeFunc(func) => Some(&func.name),
                ast::DeclKind::Def { name, .. } => Some(name),
                ast::DeclKind::Global { pattern: ast::Pattern { kind: ast::PatternKind::Name(name), .. }, .. } => Some(name),
                ast::DeclKind::Type(decl) => Some(&decl.name),
                ast::DeclKind::Enum(decl) => {
                    for name in decl.variants.iter().map(|variant| &variant.name) {
                        if let Some(Declared { symbol: symbol @ Symbol::Variant(..), .. }) = declared(name) {
                            exports.entry(name.text.clone()).or_insert(*symbol);
                        }
                    }
                    Some(&decl.name)
                }
                _ => None,
            };
            let Some(own) = own else { continue };
            // (where an export name is used twice, which is an error here,
            // the first keeps it: an importer is told of no second mistake)
            let symbol = match declared(own) {
                Some(declared) => declared.symbol,
                None if matches!(item.kind, ast::DeclKind::Type(_) | ast::DeclKind::Enum(_)) => continue,
                None => Symbol::Other,
            };
            let by = written.as_ref().map_or_else(|| own.text.clone(), text);
            exports.entry(by).or_insert(symbol);
        }
        self.names_mut().exports = exports;
    }

    /// What an item of an import of another file is there: none for what is
    /// refused where it is declared, or is no part of this compiler yet. Or
    /// what is wrong with it.
    fn exported(&self, import: &ast::ImportDecl, item: &ast::ImportItem, file: usize) -> Result<Option<Symbol>, String> {
        let (by, module) = (text(&item.name), text(&import.module));
        let Some(&symbol) = self.modules[file].exports.get(&by) else {
            return Err(format!("'{by}' is not exported from '{module}'"));
        };
        let (asked, is) = match (&item.kind, symbol) {
            (_, Symbol::Other) => return Ok(None),
            (ImportKind::Func { sig, .. }, Symbol::Func(_)) if is_generic(sig) => ("a generic function", false),
            (ImportKind::Name(_), _) => return self.misnamed(&by, &module, symbol).map_or(Ok(Some(symbol)), Err),
            (ImportKind::Func { .. }, _) => ("a function", matches!(symbol, Symbol::Func(_) | Symbol::Generic(_))),
            (ImportKind::Global { .. }, _) => ("a global", matches!(symbol, Symbol::Global(_))),
            (ImportKind::Def { .. }, _) => ("a def", matches!(symbol, Symbol::Def(_))),
            (ImportKind::TypeFunc { .. }, _) => ("a generic type", matches!(symbol, Symbol::TypeFunc(_))),
            (ImportKind::Type(written), _) if written.brand => ("a brand", matches!(symbol, Symbol::Type(_))),
            (ImportKind::Type(_), _) => ("a type", matches!(symbol, Symbol::Type(_))),
        };
        if is {
            Ok(Some(symbol))
        } else {
            Err(format!("'{by}' in '{module}' is not {asked}"))
        }
    }

    /// The name that an item of an import of another file declares, for what
    /// that file exports. What is wrong with a type is said with the types.
    pub(super) fn name_of_file(
        &mut self,
        import: &'a ast::ImportDecl,
        item: &'a ast::ImportItem,
        name: ast::Name,
        file: usize,
    ) -> Option<Imported<'a>> {
        if matches!(item.kind, ImportKind::Type(_)) {
            return None;
        }
        let at = item.span.start;
        let exported = self.exported(import, item, file);
        self.classes_as_exported(import, item, &exported);
        let first = self.names().declared(&name.text).map(|first| (first.symbol, first.imported.is_some()));
        // The same function or global of a file again is that one, and what
        // is written of it is compared all the same. (So it is of another
        // function: that its name is taken is said where its declaration is.)
        let again = matches!((first, &exported), (Some((first, true)), Ok(Some(theirs))) if self.same_export(first, *theirs));
        let func = matches!((first, &exported), (Some((Symbol::Func(_), _)), Ok(Some(Symbol::Func(_)))));
        // (a capitalised name and a second function stand where they are
        // written, and any other where the import's item begins)
        let place = if func || name.text.starts_with(char::is_uppercase) { item.at } else { at };
        if first.is_some() && !again && !func {
            // (a generic's name is said to be its alone)
            let generic = exported.ok().flatten().filter(|symbol| matches!(symbol, Symbol::Generic(_)));
            self.declare(&name, generic.unwrap_or(Symbol::Other), place);
            return None;
        }
        let symbol = match exported {
            Ok(symbol) => symbol,
            Err(problem) => {
                self.error(at, problem);
                if unknown_then(&item.kind) {
                    return None;
                }
                None
            }
        };
        let is_new = !again && self.declare_as(&name, symbol.unwrap_or(Symbol::Other), place, Some((at, import))).is_none();
        if let Some(Symbol::Func(_) | Symbol::Generic(_)) = symbol.filter(|_| is_new) {
            self.no_primitive(&name, item.at);
        }
        self.written_of(import, item, symbol?)
    }

    /// What an import writes of a function or a global, for `import_types`.
    fn written_of(&self, import: &ast::ImportDecl, item: &'a ast::ImportItem, symbol: Symbol) -> Option<Imported<'a>> {
        let what = match (symbol, &item.kind) {
            (Symbol::Func(id), ImportKind::Func { sig, .. }) => What::TheirFunc(id, sig),
            (Symbol::Global(id), ImportKind::Global { ty, .. }) => What::TheirGlobal(id, *ty),
            _ => return None,
        };
        Some(Imported { module: text(&import.module), item, what })
    }

    /// An item of an import of another file in a test: what it takes has a
    /// name that is new there. The one that the module imports by this name
    /// is that one again.
    pub(super) fn in_test_of_file(&mut self, import: &'a ast::ImportDecl, item: &'a ast::ImportItem, file: usize) {
        let (at, name) = (item.span.start, known_as(item));
        let exported = self.exported(import, item, file);
        self.classes_as_exported(import, item, &exported);
        let no = match (&item.kind, &exported) {
            (ImportKind::Type(_), _) | (_, Ok(Some(Symbol::Type(_)))) => Some("type"),
            (_, Ok(Some(Symbol::Variant(..)))) => Some("variant"),
            _ => None,
        };
        if let Some(no) = no {
            let by = text(&item.name);
            return self.error(at, format!("a test imports no {no}: import {by} at the top of the module"));
        }
        let first = self.names().declared(&name.text).filter(|first| first.imported.is_some()).map(|first| first.symbol);
        let again = matches!((first, &exported), (Some(first), Ok(Some(theirs))) if self.same_export(first, *theirs))
            && !matches!(self.scoped(&name), Some((Named::Local { .. } | Named::Func(_), ..)));
        if !again && self.taken_in_test(&name, at) {
            return;
        }
        let symbol = match exported {
            Ok(symbol) => symbol,
            Err(problem) => {
                self.error(at, problem);
                if unknown_then(&item.kind) {
                    return;
                }
                None
            }
        };
        self.imported_at.insert(name.span.start);
        let mut symbol = symbol.unwrap_or(Symbol::Other);
        if let Some(imported) = self.written_of(import, item, symbol) {
            match imported.what {
                What::TheirFunc(id, sig) => symbol = Symbol::Func(self.func_as_exported(&imported, id, sig)),
                What::TheirGlobal(id, ty) => self.global_as_exported(&imported, id, ty),
                What::Func(..) | What::Global(..) => {}
            }
        }
        if !again {
            if let Symbol::Func(_) | Symbol::Generic(_) = symbol {
                self.no_primitive(&name, item.at);
            }
            self.bind_own(&name, symbol);
        } else if let (Symbol::Func(mine), Some(Symbol::Func(was))) = (symbol, self.lookup_symbol(&name)) {
            // (calls in the test are held to the signature written there, and
            // in one block the first import's is the name's, as in a module)
            let here = self.scopes.last().is_some_and(|scope| scope.named(&name.text).is_some());
            if mine != was && !here {
                self.bind_own(&name, symbol);
            }
        }
    }

    /// What an import writes of a generic of another file. Of a generic
    /// function the classes of its type parameters are compared, and nothing
    /// else, which a file that is checked alone holds its calls to; and each
    /// parameter is written as a declaration's is.
    fn classes_as_exported(&mut self, import: &ast::ImportDecl, item: &ast::ImportItem, exported: &Result<Option<Symbol>, String>) {
        let params = match &item.kind {
            ImportKind::TypeFunc { params, .. } => params,
            ImportKind::Func { sig, .. } if matches!(exported, Ok(Some(Symbol::Generic(_)))) => &sig.params,
            _ => return,
        };
        /// A type parameter, its class, and what is wrong with how it is written
        type Written = (String, Option<Class>, Option<(u32, String)>);
        let classes = |params: &[ast::Param]| -> Vec<Written> {
            let of = params.iter().filter_map(|param| match &param.kind {
                ParamKind::Type { name, classes } if param.comptime => Some((name, classes)),
                _ => None,
            });
            of.map(|(name, classes)| {
                let (class, problem) = joined_class(name, classes);
                (name.text.clone(), class, problem.map(|problem| (classes[0].span.start, problem)))
            })
            .collect()
        };
        let mine = classes(params);
        let wrong: Vec<(u32, String)> = mine.iter().filter_map(|(.., problem)| problem.clone()).collect();
        let Ok(Some(Symbol::Generic(theirs))) = *exported else {
            return wrong.into_iter().for_each(|(at, problem)| self.error(at, problem));
        };
        if let Some((at, problem)) = wrong.into_iter().next() {
            return self.error(at, problem);
        }
        let theirs = self.generics[theirs].f;
        let class = |name: &str, class: Option<Class>| format!("comptime {name}: {}", class.map_or("type", Class::name));
        let problem = if params.iter().any(|param| param.comptime) {
            let declared = classes(&theirs.sig.params);
            let mut mine = mine.iter();
            declared.iter().find_map(|(name, of, _)| match mine.next() {
                None => Some(format!("no {}, which the module declares", class(name, *of))),
                Some((_, written, _)) if written == of => None,
                Some((own, written, _)) => Some(format!("{}, but the module declares {}", class(own, *written), class(name, *of))),
            })
        } else {
            let name = theirs.name.as_ref().map_or("", |name| &name.text);
            Some(format!("no comptime parameters, but the module's '{name}' is generic"))
        };
        if let Some(problem) = problem {
            self.error(item.span.start, format!("import '{}' of '{}' writes {problem}", text(&item.name), text(&import.module)));
        }
    }

    /// A function of another file is what that file exports. Where the
    /// import writes another signature the two are said, and what is called
    /// here is held to the one that is written here: a function of its own.
    pub(super) fn func_as_exported(&mut self, imported: &Imported<'a>, id: FuncId, sig: &'a ast::FuncSig) -> FuncId {
        self.param_names(sig, |_, _| {});
        let said = self.diagnostics.len();
        let (params, result) = self.signature_types(sig);
        // (a type that is refused has its own error, here or where it is
        // declared)
        let refused = |params: &[TyId], result: TyId| result == TyId::ERROR || params.contains(&TyId::ERROR);
        let theirs = &self.funcs[id.0 as usize];
        if self.diagnostics.len() > said || refused(&params, result) || refused(&theirs.params, theirs.result) {
            return id;
        }
        // (several results are a struct, whose fields have their names: the
        // names of parameters alone are not compared)
        let same = |mine: TyId, theirs: TyId| self.types().same(mine, theirs);
        let taken = params.len() == theirs.params.len() && params.iter().zip(&theirs.params).all(|(&mine, &theirs)| same(mine, theirs));
        if taken && same(result, theirs.result) {
            return id;
        }
        let there = theirs.ty;
        let written = self.type_of_func(sig, &params, result);
        let mine = FuncId(self.funcs.len() as u32);
        let name = self.funcs[id.0 as usize].name.clone();
        self.host_func(name);
        self.declared_as_func(mine, sig, params, result);
        self.funcs[mine.0 as usize].exported = Some(id);
        self.not_as_exported(imported, written, there);
        mine
    }

    /// Whether what a name means is the function or the global that a file
    /// exports, whatever signature its import writes.
    fn same_export(&self, name: Symbol, exported: Symbol) -> bool {
        match (name, exported) {
            (Symbol::Func(name), Symbol::Func(exported)) => name == exported || self.funcs[name.0 as usize].exported == Some(exported),
            (Symbol::Global(name), Symbol::Global(exported)) => name == exported,
            _ => false,
        }
    }

    /// A global of another file has the type it has there, whatever the
    /// import writes.
    pub(super) fn global_as_exported(&mut self, imported: &Imported<'a>, id: GlobalId, ty: ast::TypeId) {
        let said = self.diagnostics.len();
        let mine = self.resolve_type(ty);
        let mine = self.held(mine, self.ast.ty(ty).span.start);
        let theirs = self.globals[id.0 as usize].ty;
        if self.diagnostics.len() == said && mine != TyId::ERROR && theirs != TyId::ERROR && !self.types().same(mine, theirs) {
            self.not_as_exported(imported, mine, theirs);
        }
    }

    fn not_as_exported(&mut self, imported: &Imported<'a>, mine: TyId, theirs: TyId) {
        let (name, module, brands) = (text(&imported.item.name), &imported.module, self.brands_written(mine, theirs));
        let (mine, theirs) = (self.show(mine), self.show(theirs));
        let said = format!("import '{name}' of '{module}' writes {mine}, but the module exports {theirs}{brands}");
        self.error(imported.item.span.start, said);
    }

    /// What is wrong with a name imported alone, which it has here too: a
    /// type's is written otherwise than any other.
    fn misnamed(&self, name: &str, module: &str, symbol: Symbol) -> Option<String> {
        let capital = name.starts_with(char::is_uppercase);
        let (what, wanted) = match symbol {
            Symbol::Type(_) => ("a type", "an upper"),
            Symbol::Global(_) => ("a global", "a lower"),
            Symbol::Def(_) => ("a def", "a lower"),
            Symbol::Func(_) | Symbol::Generic(_) => ("a function", "a lower"),
            Symbol::TypeFunc(_) => ("a generic type", "an upper"),
            _ => return None,
        };
        (capital != (wanted == "an upper")).then(|| {
            format!("'{name}' in '{module}' is {what}, whose name starts with {wanted} case letter: give it one here, with its declaration after \"{name}\"")
        })
    }

    /// The type that a file exports for an import that writes it as `mine`.
    pub(super) fn type_of_file(&mut self, id: usize, mine: TyId, file: usize) -> TyId {
        let TypeOfImport { import, item, written, .. } = self.imported_types[&id];
        let theirs = match self.exported(import, item, file) {
            Ok(Some(Symbol::Type(theirs))) => match self.type_decls[theirs] {
                TypeState::Done(ty) => ty,
                _ => TyId::ERROR,
            },
            Ok(_) => TyId::ERROR,
            Err(problem) => {
                self.error(item.span.start, problem);
                // (nothing more is said of what has a brand of no one)
                return if written.brand { TyId::ERROR } else { mine };
            }
        };
        if theirs == TyId::ERROR {
            return TyId::ERROR;
        }
        if written.brand && self.brand_of_file(theirs).is_none() {
            self.error(item.span.start, format!("'{}' in '{}' is not a brand", text(&item.name), text(&import.module)));
            return TyId::ERROR;
        }
        if let Some(import) = self.imported_types.get_mut(&id) {
            import.both = Some((mine, theirs));
        }
        self.program.types.known_as(theirs, &written.name.text)
    }

    /// An import that writes a type that is not the one the file exports, as
    /// what is wrong with it: asked when each type is known, those that they
    /// name too.
    pub(super) fn unlike_exported(&self, id: usize) -> Option<(u32, String)> {
        let TypeOfImport { import, item, written, both } = self.imported_types[&id];
        let (mine, theirs) = both?;
        let (mine, brand) = (self.under(mine), self.brand_of_file(theirs));
        // (what a type that is no brand is, whatever it is made by there. A
        // table is told apart by the brand that indexes it too.)
        let bare = self.types().bare(theirs);
        let is = brand.or(self.types().brand(theirs)).unwrap_or(bare);
        // (a brand is written as one, or as the type that it is: by the name
        // of an import of that brand)
        let the_type = !written.brand && self.types().same(mine, theirs);
        let written_out = written.brand == brand.is_some() && self.types().same(mine, is);
        if (the_type || written_out) && !self.types().made_apart(mine, theirs) {
            return None;
        }
        let word = if written.brand { "brand " } else { "" };
        let shown = brand.map_or_else(|| self.show(bare), |of| format!("a brand of {}", self.show(of)));
        let (by, module, name, mine) = (text(&item.name), text(&import.module), &written.name.text, self.show(mine));
        let said = format!("import '{by}' of '{module}' writes type {name} = {word}{mine}, but the module exports {shown}");
        Some((item.span.start, said))
    }

    /// What a type that a file exports is a brand of, where it is one that
    /// an import may write as such: declared there, or made by a generic
    /// type.
    pub(super) fn brand_of_file(&self, ty: TyId) -> Option<TyId> {
        match *self.types().written(self.types().brand(ty)?) {
            TyKind::Named { of, brand: Brand::Declared(_) | Brand::Applied(..), .. } => Some(of),
            _ => None,
        }
    }
}

/// Whether the name of an import that is refused is one that nothing
/// declares: a function's and a global's are. The uses of any other, and of
/// a generic, say nothing more.
fn unknown_then(kind: &ImportKind) -> bool {
    match kind {
        ImportKind::Func { sig, .. } => !is_generic(sig),
        kind => matches!(kind, ImportKind::Global { .. }),
    }
}
