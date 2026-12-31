//! What the host has to know of the numbers that cross between it and the
//! program, and the wasm module does not say: which of them are of a ranged
//! type (reference 7.2), which nothing checks and one of the two keeps in
//! its range, and which are of a brand (reference 2.13). `ents lib` writes
//! it beside the C library.

use crate::order::sort_by_key;
use crate::sema::hir::{Func, Global, Program};
use crate::sema::types::{Brand, Field, TyId, TyKind, Types};

/// An exported function or global.
#[derive(Debug, PartialEq, Eq)]
pub struct Exported {
    pub name: String,
    pub held: Held,
    pub ranges: Vec<Range>,
}

/// The wasm values it has.
#[derive(Debug, PartialEq, Eq)]
pub enum Held {
    /// Those a function takes and gives, each with the name of the brand it
    /// is a number of
    Func { takes: Vec<Option<String>>, gives: Vec<Option<String>> },
    /// The wasm globals of a global, by name
    Global(Vec<String>),
}

/// A number of a ranged type in what an export takes, gives or holds.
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

/// The exports of a program, in the order of the module's.
pub fn exported(program: &Program) -> Vec<Exported> {
    let types = &program.types;
    let funcs = program.funcs.iter().filter_map(|func| Some((func.span.start, exported_func(types, func, func.export.as_ref()?))));
    let globals = program.globals.iter().filter_map(|global| Some((global.at, exported_global(types, global, global.export.as_ref()?))));
    let mut all: Vec<(u32, Exported)> = funcs.chain(globals).collect();
    sort_by_key(&mut all, |(at, _)| *at);
    all.into_iter().map(|(_, export)| export).collect()
}

fn exported_func(types: &Types, func: &Func, name: &str) -> Exported {
    let (params, results) = types.signature(func.ty).expect("a function of the module has its type");
    let mut found = Found { types, side: Side::Taken, seen: Vec::new(), ranges: Vec::new() };
    let takes = found.parts(params, |name| name);
    found.side = Side::Given;
    let alone = results.len() == 1 && results[0].name.is_none();
    let gives = found.parts(results, |name| if alone { "result".to_string() } else { format!("result.{name}") });
    Exported { name: name.to_string(), held: Held::Func { takes, gives }, ranges: found.ranges }
}

fn exported_global(types: &Types, global: &Global, name: &str) -> Exported {
    let mut found = Found { types, side: Side::Global, seen: Vec::new(), ranges: Vec::new() };
    found.value(global.ty, name, 0, false);
    Exported { name: name.to_string(), held: Held::Global(types.global_names(global.ty, name)), ranges: found.ranges }
}

/// For each wasm value of a type the name of the brand it is a number of. (A
/// generic type's application has no name of its own.)
fn brands(types: &Types, ty: TyId) -> Vec<Option<String>> {
    let of = types.unbranded(ty);
    let number = types.count(ty) == 1 && (types.is_number(of) || types.is_bool(of));
    let name = types.brand(ty).filter(|_| number).and_then(|brand| match types.written(brand) {
        TyKind::Named { name, brand: Brand::Declared, .. } => Some(name.clone()),
        _ => None,
    });
    vec![name; types.count(ty) as usize]
}

struct Found<'a> {
    types: &'a Types,
    side: Side,
    /// The types with parts that an address of this export has reached.
    /// Each is gone through once, by the first path to it: types that
    /// point to each other would list every path through them.
    seen: Vec<TyId>,
    ranges: Vec<Range>,
}

impl Found<'_> {
    /// The ranges in what a function takes or gives, each under its name or
    /// its number as `path` writes it, and the brands of the wasm values.
    fn parts(&mut self, parts: &[Field], path: impl Fn(String) -> String) -> Vec<Option<String>> {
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
