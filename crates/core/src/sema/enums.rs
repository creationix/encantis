//! Enums held by value (reference 2.9), and the `if let` that takes a value
//! of one apart (reference 6.3).
//!
//! An enum is its tag and its slots (`types::Types::slots`). What the
//! checker adds for them:
//!
//! - A variant's name is a value of its enum, or with its payload a
//!   constructor, whose fields are given as a struct's are (`give_fields`).
//! - A condition is an `Arm`: what the `if` tests, and what the branch
//!   binds, as the statements that go first in it. `variant_pattern` is
//!   the one place that says what a pattern binds.
//! - The value taken apart is read where it is (`subject`): a place is
//!   read in place, and any other value once, into a local of the
//!   compiler's own.
//! - A chain that names every variant of one variable is an `if` with an
//!   `else` (`variant_chain`).

use std::collections::{HashMap, HashSet};

use super::check::{Assigned, Binding, Checker, Named, Scope, Symbol, TypeState};
use super::consts::Const;
use super::hir::{Expr, ExprKind, Init, LocalId, Place, Stmt, Ty};
use super::names::{Kind, Thing};
use super::types::{Brand, Field, Fields, TyId, TyKind, Variant};
use super::values::{is_place, spoken, spoken_with, Given, GivenValue};
use super::worked::Worked;
use crate::span::Span;
use crate::syntax::ast::{self, BinOp, Cond, ExprId, LetPatternElem, LetPatternKind};

fn is(ty: TyId) -> Ty {
    Ty::Is(ty)
}

/// A condition as it is checked: what the `if` tests, and what is assigned
/// where it holds and where it does not.
pub struct Arm {
    pub cond: Expr,
    pub when_true: Assigned,
    pub when_false: Assigned,
    /// Of an `if let`: the statements that give the names it binds their
    /// values, which go first in its branch. The names are in a scope of
    /// their own around the branch, which `end_arm` ends.
    pub binds: Option<Vec<Stmt>>,
    /// Of an `if let`: its pattern names a variant of an enum that is
    /// refused, so nothing is known of what its branches take
    pub unknown: bool,
}

/// An `if` whose every branch takes a variant of one variable apart.
pub struct Chain {
    /// The variants no branch names
    pub missing: Vec<String>,
    /// The branches that name a variant an earlier one names: where the
    /// pattern is, and the variant
    pub again: Vec<(u32, String)>,
    /// The enum has two variants: its tag is tested as a bool, and the
    /// last branch of a chain that names both needs no test
    pub two: bool,
}

/// What a variant pattern comes to.
struct Found {
    /// The variant it names
    index: Option<u32>,
    /// For each name it binds, in the order written: the field, and its
    /// type. None where the pattern is refused.
    fields: Option<Vec<(usize, TyId)>>,
}

impl<'a> Checker<'a> {
    /// Whether each number of a value is a constant, but for a variant
    /// that is refused and the parts of a tuple, an array or a variant
    /// that are: each of those has its error, and a global asks nothing
    /// more of it.
    pub fn constants_but_refused(&self, e: &Expr) -> bool {
        if e.refused() && matches!(e.ty, Ty::Is(ty) if self.types().variants(ty).is_some()) {
            return true;
        }
        let part = |part: &Expr| part.refused() || self.constants_but_refused(part);
        match &e.kind {
            ExprKind::Tuple { parts, .. } => parts.iter().all(part),
            ExprKind::Repeat(element, ..) => part(element),
            ExprKind::Variant { parts, .. } => parts.iter().all(part),
            ExprKind::Convert(_, inner) if matches!(e.ty, Ty::Is(ty) if self.is_compound(ty)) => self.constants_but_refused(inner),
            _ => self.constants_alone(e),
        }
    }

    // ----------------------------------------------------------- declarations

    /// The type of an `enum` declaration: its variants in order, each
    /// payload the struct of its fields.
    pub fn enum_type(&mut self, decl: &'a ast::EnumDecl) -> TyId {
        let mut variants = Vec::with_capacity(decl.variants.len());
        let mut refused = false;
        for variant in &decl.variants {
            let mut fields = Vec::with_capacity(variant.fields.len());
            for field in &variant.fields {
                let ty = self.resolve_type(field.ty);
                refused |= ty == TyId::ERROR;
                self.payload_checks.push((ty, self.begins(field.name.as_ref(), field.ty), &variant.name.text));
                fields.push(Field::new(field.name.as_ref(), ty));
            }
            let payload = if fields.is_empty() || refused { None } else { Some(self.program.types.tuple(Fields::packed(fields))) };
            variants.push(Variant { name: variant.name.text.clone(), payload, at: variant.name.span.start });
            self.fields_declared(&variant.fields);
            self.name_declared(&variant.name, Kind::Variant);
        }
        // A payload's fields are a struct's: each name once. (The enum is
        // still one: the first field of a name has it.)
        for variant in &decl.variants {
            let mut seen: HashSet<&str> = HashSet::new();
            for name in variant.fields.iter().filter_map(|f| f.name.as_ref()) {
                if !seen.insert(name.text.as_str()) {
                    self.error(name.span.start, format!("{}: field '{}' is declared twice", variant.name.text, name.text));
                }
            }
        }
        // (zero would be no value of it, and no chain could name every variant)
        if decl.variants.is_empty() {
            self.error(decl.name.span.start, format!("enum '{}' has no variants", decl.name.text));
            return TyId::ERROR;
        }
        if refused {
            // (one that holds itself has said so, and is no enum to anything)
            let itself =
                matches!(self.lookup_symbol(&decl.name.text), Some(Symbol::Type(id)) if matches!(self.type_decls[id], TypeState::Done(_)));
            if !itself {
                let names: Vec<String> = decl.variants.iter().map(|v| v.name.text.clone()).collect();
                self.payload_refused.insert(&decl.name.text, spoken_with(&names, "or"));
            }
            return TyId::ERROR;
        }
        self.program.types.enumeration(variants)
    }

    /// A payload holds no function, itself or in a part of it: no value of
    /// it could be made.
    pub fn payload_check(&mut self, ty: TyId, at: u32, variant: &str) {
        let Some((params, results)) = self.types().func_in(ty).and_then(|func| self.types().signature(func)) else { return };
        let shown = self.types().show_signature(params, results);
        self.error(at, format!("an enum payload cannot hold a function yet: {shown}, in {variant}"));
    }

    /// The name an enum is declared with, whatever names it has since.
    fn declared_name(&self, mut ty: TyId) -> Option<&str> {
        let mut found = None;
        while let TyKind::Named { name, of, brand } = self.types().written(ty) {
            // (an application is known by its name with its arguments)
            if !matches!(brand, Brand::Applied(_)) {
                found = Some(name.as_str());
            }
            ty = *of;
        }
        found
    }

    // ----------------------------------------------------------------- values

    /// What an enum's own name is told where a value is written: its
    /// values are its variants. None for a type that is no enum.
    pub fn enum_as_value(&self, ty: TyId) -> Option<String> {
        let variants = self.types().variants(ty)?;
        let names: Vec<String> = variants.iter().map(|v| v.name.clone()).collect();
        Some(format!("'{}' is an enum: a value of it is one of its variants ({})", self.show(ty), spoken_with(&names, "or")))
    }

    /// The same of the name of an enum that is refused for the type of a
    /// payload's field: its variants are the ones it is written with.
    pub fn refused_enum_as_value(&self, name: &ast::Name) -> Option<String> {
        let variants = self.payload_refused.get(name.text.as_str())?;
        Some(format!("'{}' is an enum: a value of it is one of its variants ({variants})", name.text))
    }

    /// How a payload variant is written with its payload: its fields by
    /// name, or by type where they have none (`Rgb(r, g, b)`, `Number(f64)`).
    fn variant_form(&self, name: &str, payload: TyId) -> String {
        let fields = self.types().fields(payload).unwrap_or_default();
        let parts: Vec<String> = fields.iter().map(|f| f.name.clone().unwrap_or_else(|| self.show(f.ty))).collect();
        format!("{name}({})", parts.join(", "))
    }

    /// The variant of an enum of the module, where its enum has a type.
    fn variant_of(&mut self, of: usize, index: u32) -> Option<(TyId, Variant)> {
        let ty = self.type_decl(of);
        let variant = self.types().variants(ty)?.get(index as usize)?.clone();
        Some((ty, variant))
    }

    /// A variant's name where a value is written: a unit variant is a value
    /// of its enum, and a payload variant's name alone is none.
    pub fn variant_value(&mut self, of: usize, index: u32, span: Span) -> Expr {
        let Some((ty, variant)) = self.variant_of(of, index) else { return Expr::error(span) };
        if let Some(payload) = variant.payload {
            let form = self.variant_form(&variant.name, payload);
            self.error(span.start, format!("{} carries a payload: write {form}", variant.name));
            return Expr::error(span);
        }
        Expr { kind: ExprKind::Variant { index, parts: Vec::new(), order: None }, ty: is(ty), span }
    }

    /// `Rgb(1, 2, 3)`: a value of a payload variant, its fields given as a
    /// struct's are, by position or by name.
    pub fn variant_call(&mut self, name: &ast::Name, of: usize, index: u32, args: &'a [ast::Arg], span: Span) -> Expr {
        let Some((ty, variant)) = self.variant_of(of, index) else {
            self.infer_args(args);
            return Expr::error(span);
        };
        let Some(payload) = variant.payload else {
            self.error(span.start, format!("{0} is a unit variant: write {0}, without parentheses", name.text));
            self.infer_args(args);
            return Expr::error(span);
        };
        let given = args
            .iter()
            .map(|arg| Given {
                name: arg.name.as_ref().map(|n| n.text.clone()),
                at: arg.span.start,
                value: GivenValue::Written(arg.value, arg.name.as_ref()),
            })
            .collect();
        let value = self.give_fields(given, span.start, payload, &name.text, "", span);
        match value.kind {
            ExprKind::Tuple { parts, order, .. } => Expr { kind: ExprKind::Variant { index, parts, order }, ty: is(ty), span },
            // (refused, it is still a value of its type)
            _ => Expr { kind: ExprKind::Error, ty: is(ty), span },
        }
    }

    /// The arguments of a call that is refused, for what is wrong in them.
    pub fn infer_args(&mut self, args: &[ast::Arg]) {
        for arg in args {
            if let Some(value) = arg.value {
                self.infer(value);
            }
        }
    }

    /// The values a global of an enum starts with, one for each register:
    /// the tag, each register of the payload as the bits its slot holds,
    /// and zeros for the slots the payload does not reach.
    pub fn variant_values(&self, ty: TyId, index: u32, payload: Vec<Init>, out: &mut Vec<Init>) {
        let types = self.types();
        out.push(Init::Const(Const::Int(index.into())));
        let registers = types.variant_registers(ty, index as usize);
        let slots = types.slots(ty);
        for (value, (own, slot)) in payload.into_iter().zip(&registers) {
            out.push(match value {
                Init::Const(value) => Init::Const(super::consts::in_slot(&value, *own, *slot)),
                value if own == slot => value,
                Init::Address(id, more) => Init::Worked(Worked::Slot(Box::new(Worked::Address(id, more)), *own, *slot)),
                Init::Worked(worked) => Init::Worked(Worked::Slot(Box::new(worked), *own, *slot)),
            });
        }
        for slot in &slots[registers.len().min(slots.len())..] {
            out.push(Init::Const(super::consts::zero_of(*slot)));
        }
    }

    /// An expression as a message writes it, where it is names, numbers
    /// and what is made of them: `p.c`, `a[1]`, `Grey(3)`.
    pub fn written_text(&self, e: ExprId) -> Option<String> {
        use ast::ExprKind as E;
        let text = |e: &ExprId| self.written_text(*e);
        Some(match &self.ast.expr(e).kind {
            E::Ident(name) | E::TypeName(name) => name.text.clone(),
            E::Int { negative, radix: 10, digits } => format!("{}{digits}", if *negative { "-" } else { "" }),
            E::Paren(inner) => format!("({})", text(inner)?),
            E::Annotation { expr, ty } => format!("{}:{}", text(expr)?, self.ast.ty(*ty).span.text(self.source)),
            E::Index { expr, index } => format!("{}[{}]", text(expr)?, text(index)?),
            E::Field { expr, name } => format!("{}.{}", text(expr)?, name.text),
            E::TupleIndex { expr, index } => format!("{}.{}", text(expr)?, index.text),
            E::Deref(expr) => format!("{}.*", text(expr)?),
            E::Call { callee, args } => {
                let args: Option<Vec<String>> = args
                    .iter()
                    .map(|arg| match (&arg.name, &arg.value) {
                        (Some(name), None) => Some(format!("{}:", name.text)),
                        (Some(name), Some(value)) => Some(format!("{}: {}", name.text, text(value)?)),
                        (None, Some(value)) => text(value),
                        (None, None) => None,
                    })
                    .collect();
                format!("{}({})", text(callee)?, args?.join(", "))
            }
            _ => return None,
        })
    }

    // ------------------------------------------------------------- conditions

    /// A condition of an `if`, an `elif` or a `while`. `at`: where its
    /// branch starts, which is where an `if let` says what is wrong with
    /// its pattern. `word`: `if let`, or `while let`. `branch`: the block
    /// that runs where it holds.
    pub fn arm(&mut self, cond: &Cond, at: u32, word: &'static str, branch: ast::BlockId) -> Arm {
        // (what is tested is given to no place, neither of a float type nor
        // in a literal)
        let around = self.float_to.take();
        let arm = self.by_itself(|checker| match cond {
            Cond::Expr(e) => {
                let (cond, when_true, when_false) = checker.bool_condition(*e);
                Arm { cond, when_true, when_false, binds: None, unknown: false }
            }
            Cond::Let { pattern, value, .. } => match &pattern.kind {
                LetPatternKind::Binding(name) => checker.let_name(name.as_ref(), *value, at, word, branch),
                LetPatternKind::Variant(name) => checker.let_variant(name, &[], false, *value, at, word),
                LetPatternKind::Constructor { name, elems } => checker.let_variant(name, elems, true, *value, at, word),
            },
        });
        self.float_to = around;
        arm
    }

    /// The end of a branch: the names its `if let` bound end with it, and
    /// their values go first in it.
    pub fn end_arm(&mut self, binds: Option<Vec<Stmt>>, body: &mut Vec<Stmt>) {
        if let Some(binds) = binds {
            self.end_scope();
            body.splice(0..0, binds);
        }
    }

    /// `if let name = value`: the branch runs where the value is there, with
    /// the name bound to what it is (reference 2.5, 6.3). The binding is a
    /// variable of its own, and says nothing of what the value was read
    /// from: an `if let` narrows nothing.
    fn let_name(&mut self, name: Option<&ast::Name>, written: ExprId, at: u32, word: &'static str, branch: ast::BlockId) -> Arm {
        let value = self.tested(written, word);
        let _ = self.take_branches();
        let after = self.state.clone();
        let testable = value.is_error() || self.can_be_tested(written, &value);
        let ty = self.types().there(value.ty());
        if !testable {
            let hint = match self.types().variants(ty) {
                // An enum is taken apart by its variants: a name alone binds no one
                Some(variants) => {
                    let subject = match &self.ast.expr(written).kind {
                        ast::ExprKind::Ident(name) | ast::ExprKind::TypeName(name) => name.text.as_str(),
                        _ => "...",
                    };
                    format!(": {} is an enum, taken apart with a variant pattern, {word} {} = {subject}", self.show(ty), variants[0].name)
                }
                None => String::new(),
            };
            self.error(at, format!("{word} requires an optional expression or bounds-checked index{hint}"));
        }
        if let Some(name) = name {
            self.binding_clash(name, at, word);
        }
        self.let_scope(word);
        // (it is declared where the branch starts, before what the test
        // keeps in locals)
        let to = name.map(|name| {
            let local = self.new_local(&name.text, ty, at);
            self.assign(local);
            self.bind_let(name, local);
            if let Some(copy) = self.copy_of(&value, ty, &name.text, word) {
                self.holds_copy(name, &copy);
                self.copies.insert(local, copy);
            }
            self.locals[local.0 as usize].reads = self.reads_in(branch, &name.text);
            local
        });
        let cond = if value.is_error() || !testable {
            Expr::error(value.span)
        } else {
            let span = Span::new(at, value.span.end);
            Expr { kind: ExprKind::Bind { value: Box::new(value), to }, ty: is(TyId::BOOL), span }
        };
        Arm { cond, when_true: self.state.clone(), when_false: after, binds: Some(Vec::new()), unknown: false }
    }

    /// `if let Grey(b) = c`, `elif let Red = c`: the branch runs where the
    /// value, an enum, is that variant, with the names bound to its fields.
    fn let_variant(
        &mut self,
        name: &ast::Name,
        elems: &[LetPatternElem],
        called: bool,
        written: ExprId,
        at: u32,
        word: &'static str,
    ) -> Arm {
        let value = self.infer(written);
        let _ = self.take_branches();
        let after = self.state.clone();
        let span = value.span;
        let unknown =
            value.is_error() && matches!(self.lookup_symbol(&name.text), Some(Symbol::Variant(of, _)) if self.type_decl(of) == TyId::ERROR);
        // The names it binds, in the order written
        let names: Vec<&ast::Name> = elems
            .iter()
            .filter_map(|elem| match elem {
                LetPatternElem::Named { binding, .. } | LetPatternElem::Positional(binding) => binding.as_ref(),
            })
            .collect();
        // A name that something in scope has is said first; then what is
        // wrong with the pattern; then a name it binds twice
        let mut clashed: HashSet<&str> = HashSet::new();
        for name in &names {
            if self.binding_clash(name, at, word) {
                clashed.insert(&name.text);
                // (the variable that has the name is not asked for a value
                // after the branch: what is assigned in it is the binding)
                if let Some((Named::Local { local, .. }, 0, _)) = self.scoped(&name.text) {
                    self.assign(local);
                }
            }
        }
        let found = self.variant_pattern(name, elems, called, &value, written, at);
        let mut twice: HashSet<&str> = HashSet::new();
        if found.fields.is_some() {
            let mut first: HashMap<&str, u32> = HashMap::new();
            for name in &names {
                let Some(&seen) = first.get(name.text.as_str()) else {
                    first.insert(&name.text, name.span.start);
                    continue;
                };
                if clashed.contains(name.text.as_str()) || !twice.insert(&name.text) {
                    continue;
                }
                let article = if word == "if let" { "an" } else { "a" };
                let whence = self.line_col(seen);
                self.error(
                    at,
                    format!(
                        "'{}' is already declared: {article} {word} binding cannot reuse the name of another in its pattern (first declared at {whence})",
                        name.text
                    ),
                );
            }
        }
        // What the branch tests, and where it reads the fields from
        let (cond, place) = match found.index {
            Some(index) if !value.refused() => {
                let (place, held) = self.subject(value);
                let test = self.tag_test(&place, index, span);
                let cond = match held {
                    Some((local, value)) => {
                        Expr { kind: ExprKind::Held { local, value: Box::new(value), then: Box::new(test) }, ty: is(TyId::BOOL), span }
                    }
                    None => test,
                };
                (cond, Some(place))
            }
            _ => (Expr::error(span), None),
        };
        // The names, in a scope of their own around the branch. Those of a
        // pattern that is refused are declared all the same, as refused
        // values: their uses say nothing more. One bound twice is one name.
        self.let_scope(word);
        let mut binds = Vec::new();
        let mut declared: HashSet<&str> = HashSet::new();
        for (i, name) in names.iter().enumerate() {
            let repeated = twice.contains(name.text.as_str());
            if repeated && !declared.insert(&name.text) {
                continue;
            }
            let field = match (&found.fields, repeated) {
                (Some(fields), false) => Some(fields[i]),
                _ => None,
            };
            let ty = field.map_or(TyId::ERROR, |(_, ty)| ty);
            let local = self.new_local(&name.text, ty, name.span.start);
            self.assign(local);
            self.bind_let(name, local);
            if let (Some((field, ty)), Some(place), Some(variant)) = (field, &place, found.index) {
                let read = Expr {
                    kind: ExprKind::Payload { of: Box::new(place.clone()), variant, field: field as u32 },
                    ty: is(ty),
                    span: name.span,
                };
                binds.push(Stmt::Set(self.whole(Place::Local(local), ty), read));
            }
        }
        Arm { cond, when_true: self.state.clone(), when_false: after, binds: Some(binds), unknown }
    }

    /// A variant pattern, `Red` or `Rgb(r, g, b)`, on a value: the variant
    /// it names, and the field each of its names is bound to. What is wrong
    /// with it is said at `at`, where its branch starts. `called`: it is
    /// written with parentheses.
    fn variant_pattern(
        &mut self,
        name: &ast::Name,
        elems: &[LetPatternElem],
        called: bool,
        value: &Expr,
        written: ExprId,
        at: u32,
    ) -> Found {
        let none = Found { index: None, fields: None };
        // (what it names of the type is found below)
        self.name_used(name);
        if value.is_error() {
            return none;
        }
        let shown = self.show_ty(&value.ty);
        let of = match value.ty {
            Ty::Is(ty) if self.types().variants(ty).is_some() => Some(ty),
            _ => None,
        };
        let Some(ty) = of else {
            // A struct's constructor as a pattern would compare fields,
            // which nothing does yet
            let of_struct = match self.lookup_symbol(&name.text) {
                Some(Symbol::Type(id)) if called => {
                    let named = self.type_decl(id);
                    self.types().fields(named).is_some()
                }
                _ => false,
            };
            if of_struct {
                let parts: Vec<String> = elems
                    .iter()
                    .enumerate()
                    .map(|(i, elem)| match elem {
                        LetPatternElem::Positional(Some(name)) => name.text.clone(),
                        LetPatternElem::Positional(None) => format!("_{i}"),
                        LetPatternElem::Named { field, .. } => format!("{}:", field.text),
                    })
                    .collect();
                let subject = self.written_text(written).unwrap_or_else(|| "...".to_string());
                self.error(
                    at,
                    format!("if let cannot compare a struct pattern yet: take it apart with let ({}) = {subject}", parts.join(", ")),
                );
            } else if !self.of_left_out(value.ty(), &name.text) {
                let behind = matches!(*self.types().kind(value.ty()), TyKind::Pointer { to, .. } if self.types().variants(to).is_some());
                let fix = if behind {
                    let subject = self.written_text(written).unwrap_or_else(|| "...".to_string());
                    format!("take apart what it points to, {subject}.*")
                } else {
                    "only an enum has variants".to_string()
                };
                self.error(at, format!("cannot take {shown} apart with the variant pattern {}: {fix}", name.text));
            }
            return none;
        };
        let Some(index) = self.types().variant_named(ty, &name.text) else {
            if !self.of_left_out(ty, &name.text) {
                let names: Vec<String> = self.types().variants(ty).unwrap_or_default().iter().map(|v| v.name.clone()).collect();
                self.error(at, format!("{shown} has no variant '{}': its variants are {}", name.text, spoken(&names)));
            }
            return none;
        };
        let found = |fields| Found { index: Some(index as u32), fields };
        let declared = self.types().variants(ty).map_or(0, |variants| variants[index].at);
        self.name_of(name, Thing::declared(declared));
        // A name alone tests the variant, whatever it carries
        if !called {
            return found(Some(Vec::new()));
        }
        let payload = self.types().variants(ty).and_then(|variants| variants[index].payload);
        let Some(payload) = payload else {
            self.error(at, format!("{0} is a unit variant: its pattern is {0}, without parentheses", name.text));
            return found(None);
        };
        let by_name = elems.iter().filter(|elem| matches!(elem, LetPatternElem::Named { .. })).count();
        if by_name > 0 && by_name < elems.len() {
            self.error(at, "a variant pattern takes its parts all by position or all by name");
            return found(None);
        }
        let count = self.types().fields(payload).map_or(0, |fields| fields.len());
        let field_ty = |checker: &Self, field: usize| checker.types().fields(payload).map_or(TyId::ERROR, |fields| fields[field].ty);
        let mut fields = Vec::new();
        if by_name == 0 {
            if elems.len() != count {
                let plural = if count == 1 { "" } else { "s" };
                self.error(
                    at,
                    format!("{} has {count} field{plural}, but the pattern has {}: give each a name or _", name.text, elems.len()),
                );
                return found(None);
            }
            for (field, elem) in elems.iter().enumerate() {
                if let LetPatternElem::Positional(Some(_)) = elem {
                    fields.push((field, field_ty(self, field)));
                }
            }
            return found(Some(fields));
        }
        let mut taken: HashSet<usize> = HashSet::new();
        for elem in elems {
            let LetPatternElem::Named { field: written, binding } = elem else { continue };
            let field = self.types().field_named(payload, &written.text);
            self.label_used(written, payload);
            let Some(field) = field else {
                let names: Vec<Option<String>> = self.types().fields(payload).unwrap_or_default().iter().map(|f| f.name.clone()).collect();
                let hint = if names.iter().all(Option::is_none) {
                    ", whose fields have no names: give the parts by position".to_string()
                } else if let [Some(only)] = names.as_slice() {
                    format!(", whose only field is {only}")
                } else {
                    let names: Vec<String> = names.into_iter().map(|n| n.unwrap_or_else(|| "_".to_string())).collect();
                    format!(", whose fields are {}", spoken(&names))
                };
                self.error(at, format!("field '{}' not found in {}{hint}", written.text, name.text));
                return found(None);
            };
            if !taken.insert(field) {
                self.error(at, format!("{}: field '{}' is given twice", name.text, written.text));
                return found(None);
            }
            if binding.is_some() {
                fields.push((field, field_ty(self, field)));
            }
        }
        found(Some(fields))
    }

    /// Whether a pattern names a variant of an enum that is left out, its
    /// name being declared already, on a value of the type that has the
    /// name: that is its one error.
    fn of_left_out(&self, ty: TyId, variant: &str) -> bool {
        self.left_out.contains(variant) && self.declared_name(ty).is_some_and(|of| self.left_out_enums.contains(of))
    }

    /// The value an `if let` takes apart, as a place its tag and its fields
    /// are read from: a variable, a global or a part of one where it is,
    /// and any other value in a local of the compiler's own, with the value
    /// that goes there.
    fn subject(&mut self, value: Expr) -> (Expr, Option<(LocalId, Expr)>) {
        if is_place(&value) {
            return (value, None);
        }
        let (ty, span) = (value.ty(), value.span);
        let local = self.new_local("", ty, span.start);
        self.locals[local.0 as usize].temp = true;
        self.assign(local);
        let now = self.now();
        (Expr { kind: ExprKind::Local(local, now), ty: is(ty), span }, Some((local, value)))
    }

    /// Whether the enum at a place is its variant `index`. The tag of an
    /// enum of two variants is tested as a bool.
    fn tag_test(&self, place: &Expr, index: u32, span: Span) -> Expr {
        let two = self.types().variants(place.ty()).is_some_and(|variants| variants.len() == 2);
        let tag = |ty: TyId| Expr { kind: ExprKind::Tag(Box::new(place.clone())), ty: is(ty), span };
        if !two {
            let number = Expr { kind: ExprKind::Const(Const::Int(index.into())), ty: is(TyId::U32), span };
            return Expr { kind: ExprKind::Compare(BinOp::Eq, Box::new(tag(TyId::U32)), Box::new(number)), ty: is(TyId::BOOL), span };
        }
        match index {
            0 => Expr { kind: ExprKind::Not(Box::new(tag(TyId::BOOL))), ty: is(TyId::BOOL), span },
            _ => tag(TyId::BOOL),
        }
    }

    // ------------------------------------------------------------------ names

    /// The scope of the names an `if let` binds, around its branch.
    fn let_scope(&mut self, word: &'static str) {
        let mut scope = Scope::default();
        scope.let_word = Some(word);
        self.scopes.push(scope);
    }

    /// Whether a name an `if let` binds is one its branch would see
    /// without it: said at `at`, where the branch starts.
    fn binding_clash(&mut self, name: &ast::Name, at: u32, word: &str) -> bool {
        if let Some(nested) = self.nested_named_before(&name.text, name.span.start) {
            let message = self.own_name_error(&name.text, nested);
            self.error(at, message);
            return true;
        }
        // (a function of the module has no value, and the name hides it)
        let Some((kind, first)) = self.taken(&name.text).filter(|(kind, _)| *kind != "a function of the module") else { return false };
        let first = first.map_or(String::new(), |first| format!(" (first declared at {})", self.line_col(first)));
        let article = if word == "if let" { "an" } else { "a" };
        self.error(at, format!("'{}' is already declared: {article} {word} binding cannot reuse the name of {kind}{first}", name.text));
        true
    }

    /// Declares a name an `if let` binds, in the scope of its branch. What
    /// is wrong with the name is said already (`binding_clash`).
    fn bind_let(&mut self, name: &ast::Name, local: LocalId) {
        self.variable_declared(name, Kind::Variable, local);
        let variable = &mut self.locals[local.0 as usize];
        (variable.bound, variable.plain_if_one) = (true, true);
        let first = self.taken(&name.text).filter(|(kind, _)| *kind != "a function of the module");
        let binding = Binding { name: name.text.clone(), local, at: name.span.start, loop_var: false, param: false, own: None, first };
        let scope = self.scopes.last_mut().expect("the scope of the branch");
        // (a def's name is its value wherever it is read)
        if matches!(first, Some(("a def", _))) {
            scope.behind.push(binding);
        } else {
            scope.bind(binding);
        }
    }

    /// Whether a name is, where it is read, one an `if let` around it
    /// gives: it is that variable, also where a nested function has the
    /// name, which was said where the pattern is.
    pub fn bound_here(&self, name: &str) -> bool {
        matches!(self.scoped(name), Some((Named::Local { local, .. }, 0, _)) if self.locals[local.0 as usize].bound)
    }

    // ----------------------------------------------------------------- chains

    /// Where every branch of an `if` is an `if let` or `elif let` with a
    /// variant pattern on the same name, an enum: the variants they
    /// leave out, and the branches that name a variant again. Read from
    /// what is written, before any branch is checked: each pattern takes
    /// its whole variant, and the branches are tried in turn on one value.
    /// The name is a variable's or a global's: a unit variant's name is a
    /// value written out, and a chain on it is an `if` with no `else`.
    pub fn variant_chain(&mut self, branches: &[ast::IfBranch]) -> Option<Chain> {
        let mut subject: Option<(&str, TyId)> = None;
        let mut covered: HashSet<usize> = HashSet::new();
        let mut again = Vec::new();
        for branch in branches {
            let Cond::Let { pattern, value, .. } = &branch.cond else { return None };
            let (LetPatternKind::Variant(name) | LetPatternKind::Constructor { name, .. }) = &pattern.kind else { return None };
            let ast::ExprKind::Ident(of) = super::check::ungrouped(self.ast, *value) else { return None };
            let ty = match subject {
                Some((first, ty)) if first == of.text => ty,
                Some(_) => return None,
                None => {
                    let ty = self.type_of_name(&of.text)?;
                    self.types().variants(ty)?;
                    subject = Some((&of.text, ty));
                    ty
                }
            };
            let index = self.types().variant_named(ty, &name.text)?;
            if !covered.insert(index) {
                again.push((pattern.span.start, name.text.clone()));
            }
        }
        let variants = self.types().variants(subject?.1)?;
        let missing = variants.iter().enumerate().filter(|(index, _)| !covered.contains(index)).map(|(_, v)| v.name.clone()).collect();
        Some(Chain { missing, again, two: variants.len() == 2 })
    }

    /// Says of each branch of a chain that names a variant again that it
    /// never runs.
    pub fn taken_again(&mut self, chain: &Option<Chain>) {
        for (at, name) in chain.iter().flat_map(|chain| &chain.again) {
            self.warn(*at, format!("'{name}' is taken by an earlier branch: this one never runs"));
        }
    }
}
