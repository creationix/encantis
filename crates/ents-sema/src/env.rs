//! A module's declarations resolved (docs/compiler-design.md, 5.2): every
//! name the module declares, the types of its functions and globals, and the
//! values of its `def`s. Bodies are checked against it.

use ents_syntax::TextRange;
use rustc_hash::FxHashMap;

use crate::check::BodyTypes;
use crate::diag::{Diagnostic, Pass};
use crate::hir::*;
use crate::konst::Const;
use crate::ty::{TypeData, TypeId, Types};

/// What a name of the module is
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ref {
    Func(FuncId),
    Global(GlobalId),
    Def(DefId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuncSig {
    pub params: Vec<TypeId>,
    pub results: Vec<TypeId>,
    /// What a `return` gives: `()`, the one result, or the tuple of results
    pub ret: TypeId,
    pub named_results: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalSig {
    pub ty: TypeId,
}

/// A `def` checked: its type (a constant's own, `int(v)`, where it has no
/// type written) and, where it has a type, its value
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefValue {
    pub ty: TypeId,
    pub types: BodyTypes,
    pub value: Option<Const>,
}

#[derive(Clone, Debug, Default)]
pub struct ModuleEnv {
    pub funcs: Vec<FuncSig>,
    pub globals: Vec<GlobalSig>,
    pub defs: Vec<Option<DefValue>>,
    /// The names declared at module level, and where
    pub module_names: FxHashMap<Name, (Ref, TextRange)>,
    /// The names each test declares (its functions and defs)
    pub test_names: Vec<FxHashMap<Name, (Ref, TextRange)>>,
    pub diagnostics: Vec<Diagnostic>,
}

impl ModuleEnv {
    /// What a name means where `scope` is: the test's own declarations, then
    /// those of the tests around it, then the module's
    pub fn lookup(&self, items: &ModuleItems, scope: Scope, name: &str) -> Option<(Ref, TextRange)> {
        self.lookup_where(items, scope, name, |_| true)
    }

    /// The declaration a name means, from the innermost scope out, of those
    /// `seen` takes: a test's `def` below the place is not seen there, and
    /// the name is the one outside it
    pub fn lookup_where(&self, items: &ModuleItems, scope: Scope, name: &str, seen: impl Fn(Ref) -> bool) -> Option<(Ref, TextRange)> {
        let mut at = scope;
        loop {
            match at {
                Scope::Test(t) => {
                    if let Some(&r) = self.test_names.get(t.index()).and_then(|m| m.get(name)) {
                        if seen(r.0) {
                            return Some(r);
                        }
                    }
                    at = match items.tests[t.index()].parent {
                        Some(p) => Scope::Test(p),
                        None => Scope::Module,
                    };
                }
                Scope::Module => return self.module_names.get(name).copied().filter(|r| seen(r.0)),
            }
        }
    }
}

/// A type as written, resolved; what cannot be resolved is said and is the
/// `Error` type
pub fn resolve_type(types: &mut Types, t: &TypeRef, range: TextRange, diags: &mut Vec<Diagnostic>, pass: Pass) -> TypeId {
    match t {
        TypeRef::Missing => Types::ERROR,
        TypeRef::Primitive(name) => match types.primitive(name) {
            Some(id) => {
                if let TypeData::Int(i) = types.get(id) {
                    if i.bits > 64 {
                        diags.push(Diagnostic::error(pass, range, format!("{name} is not supported by the new compiler yet")));
                        return Types::ERROR;
                    }
                }
                id
            }
            None => {
                diags.push(Diagnostic::error(pass, range, format!("unknown type '{name}'")));
                Types::ERROR
            }
        },
        TypeRef::Named(name) => {
            diags.push(Diagnostic::error(pass, range, format!("unknown type '{name}'")));
            Types::ERROR
        }
        TypeRef::Tuple(fields) => {
            if fields.is_empty() {
                return Types::UNIT;
            }
            if fields.len() == 1 && fields[0].0.is_none() {
                return resolve_type(types, &fields[0].1, range, diags, pass);
            }
            let parts: Vec<TypeId> = fields.iter().map(|(_, f)| resolve_type(types, f, range, diags, pass)).collect();
            types.intern(TypeData::Tuple(parts.into()))
        }
        TypeRef::Unsupported(what) => {
            diags.push(Diagnostic::error(pass, range, format!("{what} is not supported by the new compiler yet")));
            Types::ERROR
        }
    }
}

/// The module's names and signatures; the defs' values are filled in by
/// `check::check_module`
pub fn declare(items: &ModuleItems, types: &mut Types) -> ModuleEnv {
    let mut env = ModuleEnv { test_names: vec![FxHashMap::default(); items.tests.len()], ..ModuleEnv::default() };
    let mut diags = Vec::new();

    for u in &items.unsupported {
        diags.push(Diagnostic::error(Pass::Declarations, u.range, format!("{} is not supported by the new compiler yet", u.what)));
    }

    // Names, in the order they are declared
    let mut entries: Vec<(TextRange, Name, Ref, Scope)> = Vec::new();
    for (i, f) in items.funcs.iter().enumerate() {
        if let Some(n) = &f.name {
            entries.push((f.name_range, n.clone(), Ref::Func(FuncId(i as u32)), f.scope));
        }
    }
    for (i, g) in items.globals.iter().enumerate() {
        if let Some(n) = &g.name {
            entries.push((g.name_range, n.clone(), Ref::Global(GlobalId(i as u32)), Scope::Module));
        }
    }
    for (i, d) in items.defs.iter().enumerate() {
        entries.push((d.name_range, d.name.clone(), Ref::Def(DefId(i as u32)), d.scope));
    }
    entries.sort_by_key(|e| e.0.start());
    for (range, name, r, scope) in entries {
        let table = match scope {
            Scope::Module => &mut env.module_names,
            Scope::Test(t) => &mut env.test_names[t.index()],
        };
        match table.get(&name) {
            Some(&(Ref::Func(_), first)) if matches!(r, Ref::Func(_)) && scope == Scope::Module => {
                diags.push(Diagnostic::error(Pass::Declarations, range, format!("functions that share a name ('{name}') are not supported by the new compiler yet")).first_declared(first));
            }
            Some(&(_, first)) => {
                diags.push(Diagnostic::error(Pass::Declarations, range, format!("'{name}' is already declared")).first_declared(first));
            }
            None => {
                table.insert(name, (r, range));
            }
        }
    }

    // Signatures
    for f in &items.funcs {
        let params: Vec<TypeId> = f
            .params
            .iter()
            .map(|p| {
                if p.comptime {
                    diags.push(Diagnostic::error(Pass::Declarations, p.range, "a comptime parameter is not supported by the new compiler yet"));
                    return Types::ERROR;
                }
                resolve_type(types, &p.ty.ty, p.ty.range, &mut diags, Pass::Declarations)
            })
            .collect();
        let (results, named) = match &f.results {
            Results::None => (Vec::new(), false),
            Results::One(t) => (vec![resolve_type(types, &t.ty, t.range, &mut diags, Pass::Declarations)], false),
            Results::Named(fields) => (fields.iter().map(|(_, t)| resolve_type(types, &t.ty, t.range, &mut diags, Pass::Declarations)).collect(), true),
            Results::Several(ts) => (ts.iter().map(|t| resolve_type(types, &t.ty, t.range, &mut diags, Pass::Declarations)).collect(), false),
        };
        let ret = match results.len() {
            0 => Types::UNIT,
            1 => results[0],
            _ => types.intern(TypeData::Tuple(results.clone().into())),
        };
        env.funcs.push(FuncSig { params, results, ret, named_results: named });
    }
    for g in &items.globals {
        if g.destructures {
            diags.push(Diagnostic::error(Pass::Declarations, g.range, "a global that destructures is not supported by the new compiler yet"));
        }
        let ty = match &g.ty {
            Some(t) => resolve_type(types, &t.ty, t.range, &mut diags, Pass::Declarations),
            None => Types::ERROR,
        };
        env.globals.push(GlobalSig { ty });
    }
    env.defs = vec![None; items.defs.len()];
    env.diagnostics = diags;
    env
}
