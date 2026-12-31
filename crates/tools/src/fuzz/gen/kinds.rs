//! Enums and brands for the generator (reference 2.9, 2.13, 6.3): the
//! declarations, a value of one as it is written, what takes an enum
//! apart, and what reads a brand.
//!
//! An enum or a brand is a value type to the rest of the generator
//! (`V::Kind`), so it is a field, an element, a parameter, a result, a
//! variable and a global wherever a struct is. It has no numbers of its
//! own to read (`V::leaves`): a number comes out of an enum through a
//! pattern and out of a brand through `as` or a comparison, which
//! `kind_scalar` writes.

use super::{guard, path_of, Ex, Fault, Gen, Seg, P_ATOM, P_CAST, P_CMP, P_PREFIX, T, V};

/// A type the module declares that is an enum or a brand.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Kind {
    Enum { name: String, variants: Vec<Variant> },
    Brand { name: String, of: V },
}

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Variant {
    name: String,
    /// The fields of its payload: none for a unit variant
    fields: Vec<(Option<String>, V)>,
}

impl Kind {
    pub(super) fn name(&self) -> &str {
        match self {
            Kind::Enum { name, .. } | Kind::Brand { name, .. } => name,
        }
    }
}

/// Whether a value as written stands next to an operator as it is.
fn plain(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

/// A value as an operand: as it is where it is a name or a part of one.
fn operand(s: &str) -> String {
    if plain(s) {
        s.to_string()
    } else {
        format!("({})", guard(s))
    }
}

impl Gen<'_> {
    // ----------------------------------------------------------- declarations

    /// The type of a field of a payload or of a brand's struct: a number,
    /// a type the module declares, or an enum or brand declared before.
    fn kind_part(&mut self) -> V {
        match self.rng.below(100) {
            0..=11 if !self.types.is_empty() => self.rng.pick(&self.types).1.clone(),
            12..=25 if !self.kinds.is_empty() => V::Kind(self.rng.below(self.kinds.len())),
            _ => V::One(self.any_type()),
        }
    }

    /// The enums and the brands of a module, as written.
    pub(super) fn kind_decls(&mut self) -> Vec<String> {
        const NAMES: [&str; 6] = ["x", "y", "w", "h", "lo", "hi"];
        let mut out = Vec::new();
        for _ in 0..self.rng.weighted(&[2, 5, 3]) {
            let name = self.name("E");
            let count = 1 + self.rng.weighted(&[1, 4, 4, 2]);
            let mut variants = Vec::new();
            let mut written = Vec::new();
            for _ in 0..count {
                let variant = self.name("V");
                let mut fields = Vec::new();
                if self.rng.chance(60) {
                    let named = self.rng.chance(60);
                    let from = self.rng.below(NAMES.len());
                    let count = 1 + self.rng.weighted(&[5, 3, 2]);
                    for i in 0..count {
                        let of = self.kind_part();
                        fields.push((named.then(|| NAMES[(from + i) % NAMES.len()].to_string()), of));
                    }
                }
                let mut parts = Vec::new();
                for (field, of) in &fields {
                    let of = self.type_text(of);
                    parts.push(match field {
                        Some(field) => format!("{field}: {of}"),
                        None => of,
                    });
                }
                written.push(if parts.is_empty() { variant.clone() } else { format!("{variant}({})", parts.join(", ")) });
                variants.push(Variant { name: variant, fields });
            }
            out.push(format!("enum {name} {{ {} }}", written.join(", ")));
            self.kinds.push(Kind::Enum { name, variants });
        }
        for _ in 0..self.rng.weighted(&[2, 5, 3]) {
            let name = self.name("B");
            let enums: Vec<usize> = (0..self.kinds.len()).filter(|&k| matches!(self.kinds[k], Kind::Enum { .. })).collect();
            let of = match self.rng.below(100) {
                0..=54 => V::One(self.any_type()),
                55..=69 => {
                    let from = self.rng.below(NAMES.len());
                    let count = 1 + self.rng.weighted(&[2, 5, 3]);
                    V::Fields((0..count).map(|i| (Some(NAMES[(from + i) % NAMES.len()].to_string()), V::One(self.any_type()))).collect())
                }
                70..=74 => V::Fields(vec![(None, V::One(self.any_type())), (None, V::One(self.any_type()))]),
                75..=82 if !self.types.is_empty() => self.rng.pick(&self.types).1.clone(),
                83..=91 if !enums.is_empty() => V::Kind(*self.rng.pick(&enums)),
                _ => V::Array(1 + self.rng.below(3) as u32, Box::new(V::One(self.int_type()))),
            };
            let written = self.type_text(&of);
            out.push(format!("type {name} = brand {written}"));
            self.kinds.push(Kind::Brand { name, of });
        }
        out
    }

    // ------------------------------------------------------------------ values

    /// A value of an enum or a brand as it is written. `typed`: it is of
    /// the type by itself, with nothing around it to give it.
    pub(super) fn kind_written(&mut self, k: usize, d: u32, typed: bool) -> String {
        match self.kinds[k].clone() {
            Kind::Enum { variants, .. } => self.variant_written(&variants, d),
            Kind::Brand { name, of } => self.brand_written(&name, &of, d, typed),
        }
    }

    /// A variant of an enum: its name, or its name and a value for each
    /// field of its payload.
    fn variant_written(&mut self, variants: &[Variant], d: u32) -> String {
        let variant = self.rng.pick(variants).clone();
        let d = d.saturating_sub(1);
        let mut args = Vec::new();
        for (_, of) in &variant.fields {
            let arg = self.value(of, d, false);
            args.push(guard(&arg));
        }
        if self.fault(Fault::Variant) {
            // A field too many or too few, a payload that is left out or
            // given to a variant that has none, or a variant of no enum
            return match self.rng.below(5) {
                0 if !args.is_empty() => variant.name,
                1 if args.len() > 1 => format!("{}({})", variant.name, args[1..].join(", ")),
                2 => format!("Nope({})", args.join(", ")),
                3 if args.is_empty() => format!("{}()", variant.name),
                _ => {
                    args.push("1".into());
                    format!("{}({})", variant.name, args.join(", "))
                }
            };
        }
        if args.is_empty() {
            return variant.name;
        }
        // (a field is given by its name too)
        if variant.fields.iter().all(|(name, _)| name.is_some()) && self.rng.chance(20) {
            let named: Vec<String> =
                variant.fields.iter().zip(&args).map(|((name, _), arg)| format!("{}: {arg}", name.clone().unwrap_or_default())).collect();
            return format!("{}({})", variant.name, named.join(", "));
        }
        format!("{}({})", variant.name, args.join(", "))
    }

    /// A value of a brand: an untyped constant where the place gives the
    /// type, and anything else made one with `as`.
    fn brand_written(&mut self, name: &str, of: &V, d: u32, typed: bool) -> String {
        if self.fault(Fault::Unbranded) {
            // A typed value with no `as`, `to` in its place, or a constructor
            let value = self.value(of, d.min(1), true);
            return match self.rng.below(4) {
                0 => format!("{} to {name}", operand(&value)),
                1 => format!("{name}({})", guard(&value)),
                _ => value,
            };
        }
        match of {
            V::One(t) => {
                let t = *t;
                if t == T::Bool && !typed && self.rng.chance(45) {
                    return if self.rng.chance(50) { "true" } else { "false" }.to_string();
                }
                // (no `min` and no `max` of a brand here: the spec and the
                // probes have them)
                let value = if typed { self.exact(t, d) } else { self.fits(t, d) };
                if !typed && value.lit.is_some() {
                    return value.s;
                }
                format!("{} as {name}", value.at(P_ATOM))
            }
            V::Fields(fields) if fields.iter().all(|(_, of)| matches!(of, V::One(_))) => {
                let named = of.named();
                let mut constant = true;
                let mut parts = Vec::new();
                for (field, of) in fields {
                    let V::One(t) = of else { unreachable!() };
                    let part = self.fits(*t, d.saturating_sub(1));
                    constant &= part.lit.is_some();
                    parts.push(match field {
                        Some(field) if named && (fields.len() == 1 || typed) => format!("{field}: {}", guard(&part.s)),
                        _ => guard(&part.s),
                    });
                }
                let tuple = format!("({})", parts.join(", "));
                // (written out of untyped constants it is a value of the
                // brand, where no value beside it has to agree with it)
                if constant && !typed && self.beside == 0 && self.rng.chance(75) {
                    tuple
                } else {
                    format!("{tuple} as {name}")
                }
            }
            V::Array(n, elem) if matches!(**elem, V::One(_)) && !typed && self.beside == 0 && self.rng.chance(50) => {
                let V::One(t) = **elem else { unreachable!() };
                let (lo, hi) = t.range();
                let parts: Vec<String> = (0..*n).map(|_| self.lit_int(lo, hi, 0).s).collect();
                format!("[{}]", parts.join(", "))
            }
            _ => {
                let value = self.value(of, d, true);
                format!("{} as {name}", operand(&value))
            }
        }
    }

    // ------------------------------------------------------------ taken apart

    /// The variables and parts in scope that are an enum or a brand.
    fn kinds_held(&self) -> Vec<(String, usize)> {
        let mut out = Vec::new();
        for h in self.held_now() {
            if let V::Kind(k) = h.v {
                out.push((h.name.clone(), k));
            }
            let mut parts = Vec::new();
            h.v.parts(&mut Vec::new(), &mut parts);
            out.extend(parts.into_iter().filter_map(|(steps, of)| match of {
                V::Kind(k) => Some((path_of(&h.name, &steps), k)),
                _ => None,
            }));
        }
        out
    }

    /// The variants of the enum a value is taken apart as: its own, or
    /// those of the enum it is a brand of.
    fn variants_of(&self, k: usize) -> Option<Vec<Variant>> {
        match &self.kinds[k] {
            Kind::Enum { variants, .. } => Some(variants.clone()),
            Kind::Brand { of: V::Kind(e), .. } => match &self.kinds[*e] {
                Kind::Enum { variants, .. } => Some(variants.clone()),
                Kind::Brand { .. } => None,
            },
            Kind::Brand { .. } => None,
        }
    }

    /// A pattern for a variant, and its variables declared: a name for
    /// each field of the payload, or `_`.
    fn variant_pattern(&mut self, variant: &Variant, others: &[Variant]) -> String {
        let mut parts = Vec::new();
        for (_, of) in &variant.fields {
            if self.rng.chance(20) {
                parts.push("_".to_string());
                continue;
            }
            let name = self.fresh();
            self.hold(&name, of.clone(), true);
            parts.push(name);
        }
        let mut name = variant.name.clone();
        if self.fault(Fault::VariantPattern) {
            // A name too many or too few, a variant of no enum, or the
            // names of another variant's payload
            match self.rng.below(4) {
                0 if !parts.is_empty() => {
                    parts.pop();
                }
                1 => name = "Nope".to_string(),
                2 if others.len() > 1 => name = self.rng.pick(others).name.clone(),
                _ => parts.push(self.name("v")),
            }
        }
        if parts.is_empty() {
            name
        } else {
            format!("{name}({})", parts.join(", "))
        }
    }

    /// A number or a `bool` that comes out of an enum or a brand in
    /// scope: a chain of patterns that gives one, a comparison, a brand
    /// read with `as`, or a part of a brand's struct.
    pub(super) fn kind_scalar(&mut self, t: T, d: u32) -> Option<Ex> {
        // (one inside another inside a third is deep enough)
        if self.cx.constant || t == T::Unit || self.kinds.is_empty() || self.in_calls >= 2 {
            return None;
        }
        self.in_calls += 1;
        let found = self.taken_apart(t, d);
        self.in_calls -= 1;
        found
    }

    fn taken_apart(&mut self, t: T, d: u32) -> Option<Ex> {
        let held = self.kinds_held();
        let (subject, k, variable) = if held.is_empty() || self.rng.chance(10) {
            // (a value written where it is taken apart)
            let k = self.rng.below(self.kinds.len());
            let value = self.value(&V::Kind(k), 1, true);
            (operand(&value), k, false)
        } else {
            let (name, k) = self.rng.pick(&held).clone();
            (name, k, true)
        };
        if let Some(variants) = self.variants_of(k) {
            return Some(self.enum_scalar(&subject, variable, k, &variants, t, d));
        }
        let Kind::Brand { of, .. } = self.kinds[k].clone() else { return None };
        match of {
            V::One(of) => {
                if of == t && (t != T::Bool || self.rng.chance(50)) {
                    return Some(Ex::of(format!("{subject} as {}", t.name()), P_CAST));
                }
                if t != T::Bool {
                    return None;
                }
                let ops: &[&str] = if of == T::Bool { &["==", "!="] } else { &["==", "!=", "<", ">", "<=", ">="] };
                let op = *self.rng.pick(ops);
                // (a brand compares with its own brand or a constant)
                let other =
                    if self.fault(Fault::BrandOp) { self.exact(of, 1).s } else { self.value(&V::Kind(k), d.saturating_sub(1), false) };
                Some(if self.rng.chance(70) {
                    Ex::of(format!("{subject} {op} {}", operand(&other)), P_CMP)
                } else {
                    Ex::of(format!("{} {op} {subject}", operand(&other)), P_CMP)
                })
            }
            of => {
                let mut leaves = Vec::new();
                of.leaves(&mut Vec::new(), &mut leaves);
                let found: Vec<Vec<Seg>> = leaves.into_iter().filter(|(_, of)| *of == t).map(|(steps, _)| steps).collect();
                if found.is_empty() {
                    return None;
                }
                let steps = self.rng.pick(&found).clone();
                Some(Ex::atom(self.path_text(&subject, &steps)))
            }
        }
    }

    /// A `t` from an enum: a comparison of unit variants, or a chain of
    /// `if let` whose branches each give one.
    fn enum_scalar(&mut self, subject: &str, variable: bool, k: usize, variants: &[Variant], t: T, d: u32) -> Ex {
        let d = d.saturating_sub(1);
        if t == T::Bool && variants.iter().all(|v| v.fields.is_empty()) && self.rng.chance(60) {
            let other = self.value(&V::Kind(k), d, false);
            let op = if self.rng.chance(50) { "==" } else { "!=" };
            return Ex::of(format!("{subject} {op} {}", operand(&other)), P_CMP);
        }
        // (a chain names every variant of a variable, which a field of
        // one is not and a variant's name is not, or ends in an else)
        let whole = variable && plain(subject) && !subject.contains('.') && self.rng.chance(45);
        let mut order: Vec<usize> = (0..variants.len()).collect();
        for i in (1..order.len()).rev() {
            let j = self.rng.below(i + 1);
            order.swap(i, j);
        }
        let take = if whole { order.len() } else { 1 + self.rng.below(order.len().min(2)) };
        let take = if plain(subject) { take } else { 1 };
        let mut text = String::new();
        for (i, &v) in order.iter().take(take).enumerate() {
            let (vars, held) = (self.vars.len(), self.held.len());
            let pattern = self.variant_pattern(&variants[v], variants);
            let value = if i == 0 { self.exact(t, d) } else { self.fits(t, d) };
            self.vars.truncate(vars);
            self.held.truncate(held);
            text.push_str(&format!("{} let {pattern} = {subject} {{ {} }}", if i == 0 { "if" } else { " elif" }, value.s));
        }
        if !whole && !self.fault(Fault::VariantPattern) {
            let other = self.fits(t, d);
            text.push_str(&format!(" else {{ {} }}", other.s));
        }
        Ex::of(text, P_PREFIX)
    }

    // -------------------------------------------------------------- statements

    /// A statement of enums and brands: `if let` and `while let` with
    /// their blocks, or by mistake a brand that is computed with. False
    /// where no enum or brand is in scope.
    pub(super) fn kind_stmt(&mut self, out: &mut Vec<String>) -> bool {
        let held = self.kinds_held();
        if held.is_empty() {
            return false;
        }
        if self.fault(Fault::BrandOp) {
            let brands: Vec<(String, usize)> = held.iter().filter(|(_, k)| matches!(self.kinds[*k], Kind::Brand { .. })).cloned().collect();
            if let Some((a, k)) = brands.first().cloned() {
                let b = self.rng.pick(&brands).0.clone();
                let brand = self.kinds[k].name().to_string();
                let name = self.fresh();
                let text = match self.rng.below(12) {
                    0 => format!("let {name} = {a} + 1"),
                    1 => format!("let {name} = {a} * {b}"),
                    2 => format!("{a} += 1"),
                    3 => format!("let {name} = -{a}"),
                    4 => format!("let {name} = clz({a})"),
                    5 => format!("if {a} {{ }}"),
                    6 => format!("for {name} in {a} {{ }}"),
                    7 => format!("let {name} = {a} == {b}"),
                    8 => format!("let {name}: u32 = {a}"),
                    9 => format!("let {name}: {brand} = 1:u8"),
                    10 => format!("let {name} = {a} << 1"),
                    _ => format!("let {name} = [1:u8; {a}]"),
                };
                out.push(self.line(text));
                return true;
            }
        }
        let enums: Vec<(String, Vec<Variant>)> = held.iter().filter_map(|(name, k)| Some((name.clone(), self.variants_of(*k)?))).collect();
        if enums.is_empty() {
            return false;
        }
        let (subject, variants) = self.rng.pick(&enums).clone();
        let mut order: Vec<usize> = (0..variants.len()).collect();
        for i in (1..order.len()).rev() {
            let j = self.rng.below(i + 1);
            order.swap(i, j);
        }
        if self.cx.depth < 3 && self.rng.chance(20) {
            // (the value is computed again before each pass: a loop that
            // nothing ends is cut short where it runs)
            let (vars, held) = (self.vars.len(), self.held.len());
            let pattern = self.variant_pattern(&variants[order[0]], &variants);
            out.push(self.line(format!("while let {pattern} = {subject} {{")));
            let saved = self.enter_loop(None);
            let n = 1 + self.rng.below(2);
            self.block(n, out);
            if self.rng.chance(70) {
                self.indent += 1;
                out.push(self.line("break"));
                self.indent -= 1;
            }
            self.cx = saved;
            self.vars.truncate(vars);
            self.held.truncate(held);
            out.push(self.line("}"));
            return true;
        }
        let whole = self.rng.chance(35);
        let take = if whole { order.len() } else { 1 + self.rng.below(order.len().min(3)) };
        for (i, &v) in order.iter().take(take).enumerate() {
            let (vars, held) = (self.vars.len(), self.held.len());
            let pattern = self.variant_pattern(&variants[v], &variants);
            out.push(self.line(format!("{} let {pattern} = {subject} {{", if i == 0 { "if" } else { "} elif" })));
            let n = 1 + self.rng.below(2);
            self.block(n, out);
            self.vars.truncate(vars);
            self.held.truncate(held);
        }
        if !whole && self.rng.chance(50) {
            out.push(self.line("} else {"));
            let n = 1 + self.rng.below(2);
            self.block(n, out);
        }
        out.push(self.line("}"));
        true
    }
}
