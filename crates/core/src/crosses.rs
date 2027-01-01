//! What the host has to know of the numbers that cross between it and the
//! program, and the wasm module does not say: which of them are of a ranged
//! type (reference 7.2), which nothing checks and one of the two keeps in
//! its range, and which are of a brand (reference 2.13). `ents lib` writes
//! it beside the C library.

use crate::order::sort_by_key;
use crate::sema::hir::{Global, Imported, Program};
use crate::sema::types::{Field, TyId, TyKind, Types};

/// A function or global that the host and the program share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    /// The name the host knows it by
    pub name: String,
    /// The module of the host that an import is of. None for an export
    pub from: Option<String>,
    pub held: Held,
    pub ranges: Vec<Range>,
}

/// The wasm values it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    /// Those a function takes and gives, each with the brand it is a number
    /// of
    Func { takes: Vec<Option<Branded>>, gives: Vec<Option<Branded>> },
    /// The wasm globals of a global, by name
    Global(Vec<String>),
}

/// A brand, by its name in the file that declares it: another file may call
/// it something else, and have one of its own by that name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branded {
    pub name: String,
    pub file: String,
}

/// A number of a ranged type in what a function takes or gives, or a global
/// holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Range {
    /// Where it is, as the source names it: `i`, `p.x`, `v[*]` for each
    /// element, `p.*` for what a pointer points to, `s.Circle.r` for the
    /// payload of a variant, and `result`, `result.1` or `result.n`
    pub path: String,
    pub ty: String,
    /// Its greatest number
    pub most: u64,
    pub side: Side,
    /// The wasm values it may be in, by their places among those of its side
    pub at: Vec<u32>,
    /// It lies in memory, and the wasm values are the addresses it is
    /// reached through
    pub memory: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Taken,
    Given,
    Global,
}

/// The imports of a program and then its exports, each in the order of the
/// module's.
pub fn shared(program: &Program) -> Vec<Shared> {
    let types = &program.types;
    let imports = program.imports.iter().map(|import| {
        let shared = match &import.what {
            Imported::Func(func) => shared_func(types, func.ty, &import.name),
            Imported::Global(id) => shared_global(types, &program.globals[id.0 as usize], &import.name),
        };
        Shared { from: Some(import.module.clone()), ..shared }
    });
    let funcs = program.funcs.iter().filter_map(|func| Some((func.span.start, shared_func(types, func.ty, func.export.as_ref()?))));
    let globals = program.globals.iter().filter_map(|global| Some((global.at, shared_global(types, global, global.export.as_ref()?))));
    let mut exports: Vec<(u32, Shared)> = funcs.chain(globals).collect();
    sort_by_key(&mut exports, |(at, _)| *at);
    imports.chain(exports.into_iter().map(|(_, export)| export)).collect()
}

fn shared_func(types: &Types, ty: TyId, name: &str) -> Shared {
    let (params, results) = types.signature(ty).expect("a function has its type");
    let mut found = Found { types, side: Side::Taken, seen: Vec::new(), ranges: Vec::new() };
    let takes = found.parts(params, |name| name);
    found.side = Side::Given;
    let alone = results.len() == 1 && results[0].name.is_none();
    let gives = found.parts(results, |name| if alone { "result".to_string() } else { format!("result.{name}") });
    Shared { name: name.to_string(), from: None, held: Held::Func { takes, gives }, ranges: found.ranges }
}

fn shared_global(types: &Types, global: &Global, name: &str) -> Shared {
    let mut found = Found { types, side: Side::Global, seen: Vec::new(), ranges: Vec::new() };
    found.value(global.ty, name, 0, false);
    Shared { name: name.to_string(), from: None, held: Held::Global(types.global_names(global.ty, name)), ranges: found.ranges }
}

/// For each wasm value of a type the brand it is a number of. (A generic
/// type's application has no name of its own.)
fn brands(types: &Types, ty: TyId) -> Vec<Option<Branded>> {
    let of = types.unbranded(ty);
    let number = types.count(ty) == 1 && (types.is_number(of) || types.is_bool(of));
    let declared = types.declared_brand(ty).filter(|_| number);
    let brand = declared.map(|(id, name)| Branded { name: name.to_string(), file: types.brand_file(id).to_string() });
    vec![brand; types.count(ty) as usize]
}

struct Found<'a> {
    types: &'a Types,
    side: Side,
    /// The types with parts that an address has reached.
    /// Each is gone through once, by the first path to it: types that
    /// point to each other would list every path through them.
    seen: Vec<TyId>,
    ranges: Vec<Range>,
}

impl Found<'_> {
    /// The ranges in what a function takes or gives, each under its name or
    /// its number as `path` writes it, and the brands of the wasm values.
    fn parts(&mut self, parts: &[Field], path: impl Fn(String) -> String) -> Vec<Option<Branded>> {
        let mut out = Vec::new();
        for (i, part) in parts.iter().enumerate() {
            let name = part.name.clone().unwrap_or_else(|| i.to_string());
            self.value(part.ty, &path(name), out.len() as u32, false);
            out.extend(brands(self.types, part.ty));
        }
        out
    }

    /// The ranges in a value whose first register is `at`, or that lies in
    /// the memory reached through the address there.
    fn value(&mut self, ty: TyId, path: &str, at: u32, memory: bool) {
        let types = self.types;
        // (all that lies in memory is reached through the one address)
        let after = |at: u32, registers: u64| if memory { at } else { at + registers as u32 };
        if let Some(below) = types.bound(ty) {
            let ty = types.show(types.unbranded(ty));
            self.ranges.push(Range { path: path.to_string(), ty, most: below.number() - 1, side: self.side, at: vec![at], memory });
        }
        match types.held(ty) {
            TyKind::Tuple(fields) => {
                let mut at = at;
                for (i, field) in fields.iter().enumerate() {
                    let name = field.name.clone().unwrap_or_else(|| i.to_string());
                    self.value(field.ty, &format!("{path}.{name}"), at, memory);
                    at = after(at, types.count(field.ty));
                }
            }
            // (the tag is before the payload)
            TyKind::Enum(variants) => {
                for variant in variants {
                    if let Some(payload) = variant.payload {
                        self.value(payload, &format!("{path}.{}", variant.name), after(at, 1), memory);
                    }
                }
            }
            TyKind::Array { len, elem } => {
                let first = self.ranges.len();
                self.value(*elem, &format!("{path}[*]"), at, memory);
                if !memory {
                    let each = types.count(*elem) as u32;
                    for range in &mut self.ranges[first..] {
                        range.at = (0..len.number() as u32).flat_map(|i| range.at.iter().map(move |at| at + i * each)).collect();
                    }
                }
            }
            TyKind::Pointer { to, .. } => self.reached(*to, &format!("{path}.*"), at),
            TyKind::Many { to: elem, .. } | TyKind::Terminated { elem } | TyKind::Slice { of: elem, .. } => {
                self.reached(*elem, &format!("{path}[*]"), at)
            }
            _ => {}
        }
    }

    fn reached(&mut self, ty: TyId, path: &str, at: u32) {
        let parts = !self.types.is_number(ty) && !self.types.is_bool(ty);
        if parts && self.seen.iter().any(|seen| self.types.same(*seen, ty)) {
            return;
        }
        if parts {
            self.seen.push(ty);
        }
        self.value(ty, path, at, true);
    }
}
