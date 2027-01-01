//! What a module takes from the host (reference 7.1, Host imports): the
//! functions and the globals it names, each an import of the wasm module, in
//! the order they are written. What another file exports is not taken yet.
//!
//! An import has the turns that a declaration of the module has: its name is
//! declared with the others, its types are resolved with the signatures, and
//! what is wrong with it is said where it stands. One in a test has them all
//! there, and is the test's own.

use super::check::{Checker, FuncInfo, GlobalInfo, Symbol, TypeState};
use super::hir::{self, FuncId, GlobalId};
use super::types::{TyId, TyKind};
use crate::diag::Diagnostic;
use crate::span::Span;
use crate::syntax::ast::{self, ImportKind, ParamKind};
use crate::syntax::parser::is_primitive;

/// An import that has a name of the module, or of a test.
pub(super) struct Imported<'a> {
    module: String,
    item: &'a ast::ImportItem,
    what: What<'a>,
}

enum What<'a> {
    Func(FuncId, &'a ast::FuncSig),
    Global(GlobalId, ast::TypeId),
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
fn said_at(item: &ast::ImportItem, name: &ast::Name) -> u32 {
    if let ImportKind::Func { name: None, .. } = item.kind {
        item.at
    } else {
        name.span.start
    }
}

/// Whether an import is of another file, and not of the host.
pub(super) fn of_file(import: &ast::ImportDecl) -> bool {
    [&b"./"[..], b"../", b"/"].iter().any(|start| import.module.bytes.starts_with(start))
}

/// (the parser has seen that it is UTF-8)
fn text(name: &ast::StrLit) -> String {
    String::from_utf8_lossy(&name.bytes).into_owned()
}

/// The name of a function of the host in the module's text: each character
/// that a name of WAT does not hold is written as its bytes, `%20`.
fn wat_name(known: &str) -> String {
    let Some(name) = known.strip_prefix('%') else { return known.to_string() };
    let mut out = String::from("%");
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || "!#&'*+-./:<=>?@^_`|~".contains(c) {
            out.push(c);
        } else {
            c.encode_utf8(&mut [0; 4]).bytes().for_each(|byte| out.push_str(&format!("%{byte:02X}")));
        }
    }
    out
}

impl<'a> Checker<'a> {
    /// Whether an import is of another file, which is not done yet: its
    /// names are known, so that their uses say nothing.
    fn other_file(&mut self, import: &'a ast::ImportDecl, span: Span) -> bool {
        if of_file(import) {
            self.unsupported(span, "an import of another file");
        }
        of_file(import)
    }

    /// The names an import of the module declares.
    pub(super) fn import_names(&mut self, import: &'a ast::ImportDecl, span: Span) -> Vec<Imported<'a>> {
        let mut out = Vec::new();
        if self.other_file(import, span) {
            for item in &import.items {
                self.declare(&known_as(item), Symbol::Other, item.span.start);
            }
            return out;
        }
        for item in &import.items {
            let at = item.span.start;
            let name = known_as(item);
            self.imported_at.insert(name.span.start, said_at(item, &name));
            let what = match &item.kind {
                ImportKind::Func { sig, .. } => {
                    if sig.params.iter().any(|p| p.comptime || matches!(p.kind, ParamKind::Type { .. })) {
                        self.error(at, "a host import cannot have comptime parameters");
                        continue;
                    }
                    let id = FuncId(self.funcs.len() as u32);
                    let first = self.by_name.get(&name.text).map(|&first| self.symbols[first].1);
                    // (a second function of a name is looked at as the first is)
                    let func = matches!(first, Some(Symbol::Func(_)));
                    let taken = self.declare(&name, Symbol::Func(id), if func || first.is_none() { item.at } else { at }).is_some();
                    if taken && !func {
                        continue;
                    }
                    if !taken && is_primitive(&name.text) {
                        self.error(item.at, format!("'{}' is a primitive type's name: a function cannot take it", name.text));
                    }
                    self.host_func(wat_name(&name.text));
                    What::Func(id, sig)
                }
                ImportKind::Global { ty, .. } => {
                    let id = GlobalId(self.globals.len() as u32);
                    if self.declare(&name, Symbol::Global(id), at).is_some() {
                        continue;
                    }
                    self.globals.push(GlobalInfo { ty: TyId::ERROR, from_host: true });
                    What::Global(id, *ty)
                }
                ImportKind::Def { .. } => {
                    if self.declare(&name, Symbol::Other, at).is_none() {
                        self.no_def(at);
                    }
                    continue;
                }
                // (`import_type`; and the parser says that a name alone is
                // nothing of the host's)
                ImportKind::Type(_) | ImportKind::TypeFunc { .. } | ImportKind::Name(_) => continue,
            };
            out.push(Imported { module: text(&import.module), item, what });
        }
        out
    }

    fn no_def(&mut self, at: u32) {
        self.error(at, "a host import cannot be a def: its value is known only to the host, so import a global");
    }

    /// The host has no types: one that an import writes is told to be
    /// declared, and is known as what it is written as. `id`: its number
    /// among the types.
    pub(super) fn import_type(&mut self, id: usize, import: &ast::ImportDecl, item: &ast::ImportItem, written: &ast::TypeDecl) {
        let ty = self.type_decl(id);
        if ty == TyId::ERROR {
            return;
        }
        let (at, module, name) = (item.span.start, text(&import.module), &written.name.text);
        if written.brand {
            let said = format!("a brand is imported from a source module, and '{module}' is the host's: the host knows no brand");
            // (nothing more is said of what has it for its type)
            self.type_decls[id] = TypeState::Done(TyId::ERROR);
            return self.error(at, said);
        }
        let is = match *self.types().written(ty) {
            TyKind::Named { of, .. } => of,
            _ => ty,
        };
        let is = self.show(is);
        self.error(
            at,
            format!("a type is imported from a source module, and '{module}' is the host's: declare it here, type {name} = {is}"),
        );
    }

    /// How many wasm imports the module's own are, each where it is written
    /// with how many it is, and how its type is shown where it is several.
    pub(super) fn imports_held(&self) -> Vec<(u32, u64, Option<String>)> {
        let held = |decl: &'a ast::Decl| {
            let items = if let ast::DeclKind::Import(import) = &decl.kind { &import.items[..] } else { &[] };
            items.iter().filter_map(|item| match &item.kind {
                ImportKind::Func { .. } => Some((item.span.start, 1, None)),
                ImportKind::Global { name, .. } => match self.by_name.get(&name.text).map(|&i| self.symbols[i].1) {
                    Some(Symbol::Global(id)) => Some(self.wasm_globals(item.at, &name.text, self.globals[id.0 as usize].ty)),
                    _ => Some((item.at, 1, None)),
                },
                _ => None,
            })
        };
        self.ast.decls.iter().flat_map(held).collect()
    }

    /// How many wasm globals a global is.
    pub(super) fn wasm_globals(&self, at: u32, name: &str, ty: TyId) -> (u32, u64, Option<String>) {
        let n = if ty == TyId::ERROR { 1 } else { self.types().count(ty) };
        (at, n, (n > 1).then(|| format!("{name}: {} is {n}", self.show(ty))))
    }

    fn host_func(&mut self, name: String) {
        self.funcs.push(FuncInfo::new(name, Vec::new(), TyId::ERROR));
    }

    /// The types of what an import takes, and what is wrong with them.
    pub(super) fn import_types(&mut self, imported: &[Imported<'a>]) -> Vec<Diagnostic> {
        let said = self.diagnostics.len();
        for import in imported {
            match import.what {
                What::Func(id, sig) => {
                    self.param_names(sig, |_, _| {});
                    let (params, result) = self.signature_types(sig);
                    self.declared_as_func(id, sig, params, result);
                }
                What::Global(id, ty) => {
                    let of = self.resolve_type(ty);
                    self.globals[id.0 as usize].ty = self.held(of, self.ast.ty(ty).span.start);
                }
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
                    let func = hir::HostFunc { id, name: info.name.clone(), ty: info.ty, params, result: info.result };
                    self.funcs_above = id.0 + 1;
                    hir::Imported::Func(func)
                }
                What::Global(id, _) => {
                    let ty = self.globals[id.0 as usize].ty;
                    self.globals_above = id.0 + 1;
                    let ImportKind::Global { name, .. } = &item.kind else { continue };
                    self.program.globals.push(hir::Global {
                        name: name.text.clone(),
                        ty,
                        value: Vec::new(),
                        from_host: true,
                        export: None,
                        at: item.span.start,
                        unset: Vec::new(),
                    });
                    hir::Imported::Global(id)
                }
            };
            self.program.imports.push(hir::Import { module, name, what });
        }
    }

    /// An import in a test: what it takes has a name that is new there, seen
    /// from here to the end of the test (reference 12.4).
    pub(super) fn import_in_test(&mut self, import: &'a ast::ImportDecl, span: Span) {
        if self.other_file(import, span) {
            for item in &import.items {
                self.bind_own(&known_as(item), Symbol::Other);
            }
            return;
        }
        for item in &import.items {
            let at = item.span.start;
            let name = known_as(item);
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
            if let Some((kind, first)) = self.taken(&name.text) {
                let kind = self.kind_declared(kind, first);
                let first = first.map_or(String::new(), |first| format!(" (first declared at {})", self.line_col(first)));
                let shown = name.text.trim_start_matches('%');
                self.error(at, format!("'{shown}' is already declared: an import in a test cannot reuse the name of {kind}{first}"));
                continue;
            }
            self.imported_at.insert(name.span.start, said_at(item, &name));
            let (symbol, what) = match &item.kind {
                ImportKind::Func { sig, .. } => {
                    if sig.params.iter().any(|p| p.comptime || matches!(p.kind, ParamKind::Type { .. })) {
                        self.error(at, "a host import cannot have comptime parameters");
                        continue;
                    }
                    let id = FuncId(self.funcs.len() as u32);
                    self.host_func(format!("{}.{}", self.cx.path, wat_name(&name.text)));
                    (Symbol::Func(id), What::Func(id, sig))
                }
                ImportKind::Global { ty, .. } => {
                    let id = GlobalId(self.globals.len() as u32);
                    self.globals.push(GlobalInfo { ty: TyId::ERROR, from_host: true });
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
