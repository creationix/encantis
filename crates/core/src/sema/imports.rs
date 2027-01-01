//! What a module takes from the host (reference 7.1, Host imports): the
//! functions and the globals it names, each an import of the wasm module, in
//! the order they are written. (What it takes from another file is in
//! `modules`.)
//!
//! An import has the turns that a declaration of the module has: its name is
//! declared with the others, its types are resolved with the signatures, and
//! what is wrong with it is said where it stands. One in a test has them all
//! there, and is the test's own.

use super::check::{Checker, FuncInfo, GlobalInfo, Symbol, TypeOfImport};
use super::generics::is_generic;
use super::hir::{self, FuncId, GlobalId};
use super::types::{TyId, TyKind};
use crate::diag::Diagnostic;
use crate::load::is_source;
use crate::span::Span;
use crate::syntax::ast::{self, ImportKind, ParamKind};

/// An import that has a name of the module, or of a test.
pub(super) struct Imported<'a> {
    pub module: String,
    pub item: &'a ast::ImportItem,
    pub what: What<'a>,
}

pub(super) enum What<'a> {
    Func(FuncId, &'a ast::FuncSig),
    Global(GlobalId, ast::TypeId),
    /// A function or a global of another file, with what the import writes
    /// of it
    TheirFunc(FuncId, &'a ast::FuncSig),
    TheirGlobal(GlobalId, ast::TypeId),
}

/// What an import is of.
enum Of {
    Host,
    File(usize),
    /// A file that was not loaded
    Nothing,
}

/// The name an import declares: a function's is its local name, or its own
/// where that is one. Any other cannot be called, and is known with a `%`
/// before it, which no other name has.
pub(super) fn known_as(item: &ast::ImportItem) -> ast::Name {
    match &item.kind {
        ImportKind::Func { name: Some(name), .. }
        | ImportKind::Global { name, .. }
        | ImportKind::Def { name }
        | ImportKind::Type(ast::TypeDecl { name, .. })
        | ImportKind::TypeFunc { name, .. }
        | ImportKind::Name(name) => name.clone(),
        ImportKind::Func { name: None, .. } => {
            let ast::Name { text, span } = item.quoted();
            let callable = text.starts_with(|c: char| c.is_ascii_lowercase())
                && text.chars().all(|c| c.is_ascii_digit() || c == '_' || c.is_alphabetic());
            ast::Name { text: if callable { text } else { format!("%{text}") }, span }
        }
    }
}

/// Where a message says that an import is declared: at its name, and where it
/// has none of its own where its declaration starts.
pub(super) fn said_at(item: &ast::ImportItem, name: &ast::Name) -> u32 {
    if let ImportKind::Func { name: None, .. } = item.kind {
        item.at
    } else {
        name.span.start
    }
}

/// Where a warning of what an import takes is: at its declaration, and of a
/// generic where the item begins.
pub(super) fn warned_at(item: &ast::ImportItem, symbol: Option<Symbol>) -> u32 {
    if let Some(Symbol::Generic(_)) = symbol {
        item.span.start
    } else {
        item.at
    }
}

/// (the parser has seen that it is UTF-8)
pub(super) fn text(name: &ast::StrLit) -> String {
    String::from_utf8_lossy(&name.bytes).into_owned()
}

/// The name of a function of the host in the module's text.
fn wat_name(known: &str) -> String {
    match known.strip_prefix('%') {
        Some(name) => format!("%{}", as_wat(name, "!#&'*+-./:<=>?@^_`|~")),
        None => known.to_string(),
    }
}

/// A text as a part of a name of WAT: each character but ASCII letters,
/// digits and the `others` is written as its bytes, `%20`.
pub(super) fn as_wat(text: &str, others: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || others.contains(c) {
            out.push(c);
        } else {
            c.encode_utf8(&mut [0; 4]).bytes().for_each(|byte| out.push_str(&format!("%{byte:02X}")));
        }
    }
    out
}

impl<'a> Checker<'a> {
    /// The name an item of an import declares in the module. What is wrong
    /// with a type is said with the types (`import_type`).
    pub(super) fn import_name(&mut self, import: &'a ast::ImportDecl, item: &'a ast::ImportItem, span: Span) -> Option<Imported<'a>> {
        let (at, name) = (item.span.start, known_as(item));
        let of = self.imported_of(import, item, span);
        if let Of::Nothing = of {
            self.declare(&name, Symbol::Other, at);
            return None;
        }
        self.imported_at.insert(name.span.start, said_at(item, &name));
        if let Of::File(file) = of {
            return self.name_of_file(import, item, name, file);
        }
        let what = match &item.kind {
            ImportKind::Func { sig, .. } => {
                if is_generic(sig) {
                    self.error(at, "a host import cannot have comptime parameters");
                    return None;
                }
                let id = FuncId(self.funcs.len() as u32);
                let held = self.names().symbol(&name.text);
                // (a second function of a name is looked at as the first is)
                let func = matches!(held, Some(Symbol::Func(_)));
                let taken = self.declare(&name, Symbol::Func(id), if func || held.is_none() { item.at } else { at }).is_some();
                if taken && !func {
                    return None;
                }
                if !taken {
                    self.no_primitive(&name, item.at);
                }
                self.host_func(wat_name(&name.text));
                What::Func(id, sig)
            }
            ImportKind::Global { ty, .. } => {
                let id = GlobalId(self.globals.len() as u32);
                if self.declare(&name, Symbol::Global(id), at).is_some() {
                    return None;
                }
                self.globals.push(GlobalInfo { ty: TyId::ERROR, from_host: true, unset: false });
                What::Global(id, *ty)
            }
            ImportKind::Def { .. } => {
                if self.declare(&name, Symbol::Other, at).is_none() {
                    self.no_def(at);
                }
                return None;
            }
            ImportKind::TypeFunc { .. } => {
                if self.declare(&name, Symbol::Other, name.span.start).is_none() {
                    self.error(at, "a host import cannot have comptime parameters");
                }
                return None;
            }
            // (`import_type`; and the parser says that a name alone is
            // nothing of the host's)
            ImportKind::Type(_) | ImportKind::Name(_) => return None,
        };
        Some(Imported { module: text(&import.module), item, what })
    }

    /// What an item is imported from. A file that was not loaded is nothing
    /// that can be asked, which is said once for the import.
    fn imported_of(&mut self, import: &'a ast::ImportDecl, item: &ast::ImportItem, span: Span) -> Of {
        if !is_source(&import.module.bytes) {
            return Of::Host;
        }
        if let Some(file) = self.sources.imported(import) {
            return Of::File(file);
        }
        if import.items.first().is_some_and(|first| first.span == item.span) {
            self.unsupported(span, "this file is not checked: reading the files that it imports");
        }
        Of::Nothing
    }

    fn no_def(&mut self, at: u32) {
        self.error(at, "a host import cannot be a def: its value is known only to the host, so import a global");
    }

    /// The type that an imported name is, `mine` being what the import
    /// writes for it: the exporter's own, under its name here, so that a
    /// brand is the exporter's wherever the module names it. The host has no
    /// types: one that an import of it writes is told to be declared, and is
    /// known as what it is written as.
    pub(super) fn imported_type(&mut self, id: usize, mine: TyId) -> TyId {
        let TypeOfImport { import, item, written, .. } = self.imported_types[&id];
        if let Some(file) = self.sources.imported(import) {
            return self.type_of_file(id, mine, file);
        }
        let (at, module, name) = (item.span.start, text(&import.module), &written.name.text);
        if written.brand {
            let said = format!("a brand is imported from a source module, and '{module}' is the host's: the host knows no brand");
            self.error(at, said);
            // (nothing more is said of what has it for its type)
            return TyId::ERROR;
        }
        let is = self.show(self.under(mine));
        self.error(
            at,
            format!("a type is imported from a source module, and '{module}' is the host's: declare it here, type {name} = {is}"),
        );
        mine
    }

    /// What a type that is declared is declared as.
    pub(super) fn under(&self, ty: TyId) -> TyId {
        match *self.types().written(ty) {
            TyKind::Named { of, .. } => of,
            _ => ty,
        }
    }

    /// How many wasm imports the module's own are, each where it is written
    /// with how many it is, and how its type is shown where it is several.
    pub(super) fn imports_held(&self) -> Vec<(u32, u64, Option<String>)> {
        let held = |decl: &'a ast::Decl| {
            let items = match &decl.kind {
                ast::DeclKind::Import(import) if !is_source(&import.module.bytes) => &import.items[..],
                _ => &[],
            };
            items.iter().filter_map(|item| match &item.kind {
                ImportKind::Func { .. } => Some((item.span.start, 1, None)),
                ImportKind::Global { name, .. } => match self.names().symbol(&name.text) {
                    Some(Symbol::Global(id)) => Some(self.wasm_globals(item.at, &name.text, self.globals[id.0 as usize].ty)),
                    _ => Some((item.at, 1, None)),
                },
                _ => None,
            })
        };
        self.sources.decls(self.current).iter().flat_map(held).collect()
    }

    /// How many wasm globals a global is.
    pub(super) fn wasm_globals(&self, at: u32, name: &str, ty: TyId) -> (u32, u64, Option<String>) {
        let n = if ty == TyId::ERROR { 1 } else { self.types().count(ty) };
        (at, n, (n > 1).then(|| format!("{name}: {} is {n}", self.show(ty))))
    }

    /// A function with no body here.
    pub(super) fn host_func(&mut self, name: String) {
        self.funcs.push(FuncInfo::new(name, Vec::new(), TyId::ERROR));
    }

    /// The types of what an import takes, and what is wrong with them.
    pub(super) fn import_types(&mut self, imported: &[Imported<'a>]) -> Vec<Diagnostic> {
        let said = self.diagnostics.len();
        for import in imported {
            match import.what {
                What::Func(id, sig) => {
                    self.param_names(sig, |_, _| {});
                    let names = &self.module_at(import.item.span.start).names;
                    let own = names.iter().find(|declared| matches!(declared.symbol, Symbol::Func(own) if own == id));
                    self.signing = own.map_or(0, |declared| declared.at);
                    let (params, result) = self.signature_types(sig);
                    self.declared_as_func(id, sig, params, result);
                }
                What::Global(id, ty) => {
                    let of = self.resolve_type(ty);
                    self.globals[id.0 as usize].ty = self.held(of, self.ast.ty(ty).span.start);
                }
                What::TheirFunc(id, sig) => {
                    let mine = self.func_as_exported(import, id, sig);
                    self.rebind(&known_as(import.item), mine);
                }
                What::TheirGlobal(id, ty) => self.global_as_exported(import, id, ty),
            }
        }
        self.diagnostics.split_off(said)
    }

    /// The turn of an import among the declarations: what it takes is the
    /// program's from here on.
    pub(super) fn import_items(&mut self, imported: Vec<Imported<'a>>) {
        for Imported { module, item, what } in imported {
            let name = text(&item.name);
            let what = match what {
                What::Func(id, sig) => {
                    let info = &self.funcs[id.0 as usize];
                    let named = sig.params.iter().map(|param| match &param.kind {
                        ParamKind::Value { name: Some(name), .. } => name.text.clone(),
                        _ => String::new(),
                    });
                    let params: Vec<(String, TyId)> = named.zip(info.params.iter().copied()).collect();
                    let name = format!("{}{}", self.names().prefix, info.name);
                    let func = hir::HostFunc { id, name, ty: info.ty, params, result: info.result, at: item.span.start };
                    self.funcs_above = id.0 + 1;
                    hir::Imported::Func(func)
                }
                What::Global(id, _) => {
                    let ty = self.globals[id.0 as usize].ty;
                    self.globals_above = id.0 + 1;
                    let ImportKind::Global { name, .. } = &item.kind else { continue };
                    self.program.globals.push(hir::Global {
                        name: format!("{}{}", self.names().prefix, name.text),
                        ty,
                        value: Vec::new(),
                        from_host: true,
                        export: None,
                        at: item.span.start,
                        unset: Vec::new(),
                    });
                    hir::Imported::Global(id)
                }
                // (it is the program's already)
                What::TheirFunc(..) | What::TheirGlobal(..) => continue,
            };
            self.program.imports.push(hir::Import { module, name, what });
        }
    }

    /// An import in a test: what it takes has a name that is new there, seen
    /// from here to the end of the test (reference 12.4).
    pub(super) fn import_in_test(&mut self, import: &'a ast::ImportDecl, span: Span) {
        for item in &import.items {
            let at = item.span.start;
            let name = known_as(item);
            match self.imported_of(import, item, span) {
                Of::Host => {}
                Of::File(file) => {
                    self.in_test_of_file(import, item, file);
                    continue;
                }
                Of::Nothing => {
                    self.bind_own(&name, Symbol::Other);
                    continue;
                }
            }
            match &item.kind {
                ImportKind::Type(_) => {
                    let name = text(&item.name);
                    self.error(at, format!("a test imports no type: import {name} at the top of the module"));
                    continue;
                }
                ImportKind::TypeFunc { .. } => {
                    self.error(at, "a host import cannot have comptime parameters");
                    continue;
                }
                ImportKind::Name(_) => continue,
                ImportKind::Func { .. } | ImportKind::Global { .. } | ImportKind::Def { .. } => {}
            }
            if self.taken_in_test(&name, at) {
                continue;
            }
            self.imported_at.insert(name.span.start, said_at(item, &name));
            let (symbol, what) = match &item.kind {
                ImportKind::Func { sig, .. } => {
                    if is_generic(sig) {
                        self.error(at, "a host import cannot have comptime parameters");
                        continue;
                    }
                    self.no_primitive(&name, item.at);
                    let id = FuncId(self.funcs.len() as u32);
                    self.host_func(format!("{}.{}", self.cx.path, wat_name(&name.text)));
                    (Symbol::Func(id), What::Func(id, sig))
                }
                ImportKind::Global { ty, .. } => {
                    let id = GlobalId(self.globals.len() as u32);
                    self.globals.push(GlobalInfo { ty: TyId::ERROR, from_host: true, unset: false });
                    (Symbol::Global(id), What::Global(id, *ty))
                }
                _ => {
                    self.no_def(at);
                    self.bind_own(&name, Symbol::Other);
                    continue;
                }
            };
            let imported = vec![Imported { module: text(&import.module), item, what }];
            let said = self.import_types(&imported);
            self.diagnostics.extend(said);
            self.import_items(imported);
            self.bind_own(&name, symbol);
        }
    }

    /// Whether the name of an import in a test is something else's already,
    /// which is said at `at`.
    pub(super) fn taken_in_test(&mut self, name: &ast::Name, at: u32) -> bool {
        let Some((kind, first)) = self.taken(name) else { return false };
        let kind = self.kind_declared(kind, first);
        let first = first.map_or(String::new(), |first| format!(" (first declared at {})", self.line_col(first)));
        let shown = name.text.trim_start_matches('%');
        self.error(at, format!("'{shown}' is already declared: an import in a test cannot reuse the name of {kind}{first}"));
        true
    }

    /// What a nested function and an import of a test cannot be named like,
    /// as their messages say it: a function or a global that is imported is
    /// an import.
    pub(super) fn kind_declared(&self, kind: &'static str, first: Option<u32>) -> &'static str {
        let imported = first.is_some_and(|first| self.imported_at.contains_key(&first));
        if imported && matches!(kind, "a global" | "a function of the module") {
            "an import"
        } else {
            kind
        }
    }
}
