//! Generic functions (reference 8): what a declaration may say, what a call
//! gives for its comptime parameters, and the function that each set of
//! that makes.
//!
//! An instance is a check of the body with what it is given in scope: the
//! names of its comptime parameters mean the types and the functions given
//! for them (`Given`), and nothing is copied.
//! Instances wait in a queue and are checked after the module's own bodies,
//! each as the function that would be written by hand is.
//!
//! The declaration is checked once itself, where it stands, with every type
//! parameter as a type of its own that is known by its class alone
//! (`TyKind::Param`, `params`), and every comptime function parameter as a
//! function of which its type is known. What it refuses is refused of every
//! instance, so the instances say nothing of it again. That check is a
//! look: it lays nothing out, asks for no instance, and what it made is
//! taken back.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::rc::Rc;

use super::amount::{Amount, Side};
use super::applied::{Lengths, SoFar, Work};
use super::check::{Assigned, Checker, FuncInfo, Symbol, Take, Use};
use super::consts::LitSet;
use super::count::Count;
use super::expr::Taken;
use super::hir::{self, DataId, Expr, ExprKind, Func, FuncId, Ty};
use super::memory::Open;
use super::modules::{Called, Wrong};
use super::numbers::ForNumber;
use super::types::{Class, Fields, Has, TyId, TyKind};
use super::values::{type_names, Set};
use crate::diag::{Diagnostic, Severity};
use crate::span::Span;
use crate::syntax::ast::{self, Decl, ExprId, ParamKind};

/// How deep instances may ask for one another, and how many one call may
/// come to: more is a generic that asks for itself without end.
const MAX_DEPTH: u32 = 64;
const MAX_FROM_ONE: u32 = 1000;
/// The functions a wasm module may have, by the limits of the WebAssembly
/// JS API. Many calls, each within its own limit, can ask for more. (The
/// tests of this crate ask for fewer than that many.)
const MAX_FUNCTIONS: usize = if cfg!(test) { 2000 } else { 1_000_000 };
/// The type arguments of a chain may grow to so many characters, or to so
/// many times what they were where it began
const MAX_KEY: usize = 4096;
const MAX_KEY_GROWTH: usize = 16;
/// An instance's name holds what it was given up to so many characters
const MAX_NAME: usize = 120;
/// How many instances of a chain, and how much of a type, a message shows
const SHOWN_CHAIN: usize = 3;
pub(super) const SHOWN_TYPE: usize = 60;
/// How many of the calls that led to an instance an error in it names
const SHOWN_CALLS: usize = 4;

/// A generic function of the module.
pub(super) struct Generic<'a> {
    /// Its name, and while a call of it is checked what the module that
    /// calls calls it: an import may give it another
    name: String,
    decl: &'a Decl,
    pub f: &'a ast::FuncDecl,
    params: Vec<Param>,
    /// Its comptime parameters, each after those that its type names
    order: Vec<usize>,
    /// Its declaration is right: only of such a one are the calls looked at
    /// further than their arguments
    pub valid: bool,
    /// What it gives, with its type parameters in it
    result: TyId,
    /// What is wrong in the types of its signature, which is said with what
    /// is wrong in its body, and what they are refused for
    said: Vec<Diagnostic>,
    refused_for: Option<Wrong>,
    /// What the check of its declaration refused
    refused: Refused,
    /// The inline generics it calls by their names, and where. A function
    /// given for a comptime parameter is each instance's.
    calls: Vec<(usize, u32)>,
    /// They lead back to itself, which was said
    round: bool,
    /// How many turns among the data, and how many functions of the program,
    /// there were where it stands: its instances have their place there
    turn: u32,
    place: usize,
    made: Vec<usize>,
    /// Its instances by what they were given, the names of types taken out
    known: HashMap<Vec<Given>, usize>,
    names: HashSet<String>,
}

struct Param {
    name: String,
    /// Where the name is written
    at: u32,
    kind: Kind,
    /// Of a comptime function parameter that a generic type of another
    /// parameter is given, `t: Tally(K, hash)`: a call that writes no types
    /// writes no function for it, which is found in that argument's type
    from_type: bool,
    /// Where the type written for this one has a length that is a number
    /// parameter's name alone, which decides that number
    lengths: Lengths,
    /// The comptime parameters that the type written for this one names:
    /// what it is resolved with
    names: Vec<usize>,
}

#[derive(Clone)]
enum Kind {
    /// `comptime T: ord`, and the type it is in the declaration's check
    Type(Option<Class>, TyId),
    /// `comptime before: (T, T) -> bool`, and the function it is there: one
    /// that has the type the parameter declares, and is no function's
    Func(FuncId),
    /// `comptime n: u32`: the amount it is there, and its type
    Number(Amount, TyId),
    /// A value: its type with the comptime parameters in it, and whether one is
    Value(TyId, bool),
}

impl Generic<'_> {
    /// Its name where it is declared.
    fn own_name(&self) -> &str {
        self.f.name.as_ref().map_or("", |name| &name.text)
    }
}

/// What a comptime parameter is given.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(super) enum Given {
    Type(TyId),
    Func(FuncId),
    /// A number, and the type that the parameter declares
    Number(Side, TyId),
}

/// The name of a comptime parameter, in the check of a body.
pub(super) struct GivenName {
    pub name: String,
    pub at: u32,
    pub given: Given,
}

/// The comptime parameters whose names mean what they are given, where a
/// generic is checked or a type of one is resolved. A name is found without
/// a look at each of them: a generic of many would be looked through once for
/// each name that its types and its body write.
#[derive(Default)]
pub(super) struct GivenNames {
    list: Vec<GivenName>,
    /// Where each name is in the list, where that is long
    by_name: HashMap<String, usize>,
}

impl From<Vec<GivenName>> for GivenNames {
    fn from(list: Vec<GivenName>) -> GivenNames {
        let mut by_name = HashMap::new();
        if list.len() > 8 {
            for (i, given) in list.iter().enumerate() {
                by_name.entry(given.name.clone()).or_insert(i);
            }
        }
        GivenNames { list, by_name }
    }
}

impl std::ops::Deref for GivenNames {
    type Target = [GivenName];
    fn deref(&self) -> &[GivenName] {
        &self.list
    }
}

impl GivenNames {
    /// The first of a name.
    pub fn named(&self, name: &str) -> Option<&GivenName> {
        match self.by_name.is_empty() {
            true => self.list.iter().find(|given| given.name == name),
            false => self.by_name.get(name).map(|&i| &self.list[i]),
        }
    }
}

/// The function a generic is for what it was given.
pub(super) struct Instance {
    generic: usize,
    args: Vec<Given>,
    pub id: FuncId,
    /// `larger(T = u32)`
    label: String,
    name: String,
    /// The instance whose body asked for it, and how deep it is from the
    /// module's own code
    from: Option<usize>,
    /// Where the call that first asked for it is written
    asked: u32,
    depth: u32,
    chain: usize,
    funcs: Vec<hir::Func>,
    turns: Range<usize>,
    data: Range<usize>,
    /// The first that is wrong in it
    wrong: Option<Wrong>,
}

/// The instances that one call of the module's own code comes to.
struct Chain {
    size: u32,
    key: usize,
    /// It went over a limit, which was said: nothing more of it is made
    stopped: bool,
}

/// The types of a call: what each value is given to, what is given for each
/// comptime parameter that is no type has to be, and what comes back.
struct Signature {
    params: Vec<TyId>,
    /// Of each comptime parameter that is no type, in their order
    comptime: Vec<TyId>,
    result: TyId,
}

#[derive(Default)]
pub(super) struct Instances {
    all: Vec<Instance>,
    chains: Vec<Chain>,
    /// Those whose bodies wait, by the file of the generic
    queue: Vec<VecDeque<usize>>,
    /// What the code of the module asked for, and where
    called: Vec<(usize, u32)>,
    /// Of those, what nothing was wrong with once the module was checked
    right: Vec<(usize, u32)>,
    /// The instance whose body is being checked
    current: Option<usize>,
    /// How much was said before the body of the generic being checked
    said: usize,
    /// While the arguments of a call that is refused are read again
    alone: bool,
    /// Which function asks for which instance
    asks: HashMap<u32, Vec<usize>>,
    signatures: HashMap<(usize, Vec<Given>), Rc<Signature>>,
    /// Where the call is that is being checked, and the one whose signature
    /// is being resolved
    call: Option<u32>,
    signature_of: Option<u32>,
    /// Whether the module has all the functions it may have, which is said
    full: bool,
}

/// What the check of a generic's declaration refused.
#[derive(Default)]
struct Refused {
    /// The first of it, which those that call it in another module are told
    first: Option<Wrong>,
    /// Where each is: an instance says nothing there
    places: Vec<u32>,
}
/// What there was before a look, which is all there is after it.
struct Mark {
    data: usize,
    turns: usize,
    funcs: usize,
    nested: usize,
    addressed: bool,
}

/// What stands before the dot of a method call.
pub(super) enum Receiver {
    /// A value that was read, and how it is written
    Value(ExprId, Expr),
    /// The name of a type or of a function, which is no value and may be what
    /// a comptime parameter is given: `Point.size()`
    Name(ExprId),
}

/// An argument of a call of a generic, for its parameter.
struct Arg {
    param: usize,
    written: ExprId,
    /// Whether it is a receiver, which was read
    read: bool,
    /// What a message calls it: `argument 1`, `receiver`
    place: String,
    span: Span,
}

impl Arg {
    /// The expression it is, where that is still to be read.
    fn unread(&self) -> Option<ExprId> {
        (!self.read).then_some(self.written)
    }
}

/// The comptime arguments that a call writes, as they were read.
pub(super) struct Written {
    /// The functions, where nothing written is refused
    funcs: Option<Vec<FuncArg>>,
    /// What each parameter is given, as far as it was read
    given: Vec<Option<Given>>,
    /// What was said of them
    said: Vec<Diagnostic>,
    /// The numbers among them that were read: values, which nothing reads
    /// again
    read: Vec<ExprId>,
}

/// The function given for a comptime function parameter: by its name, or in
/// the type of an argument.
struct FuncArg {
    param: usize,
    id: FuncId,
    /// What a message calls it, and where
    written: String,
    at: u32,
}

/// What an argument was read to be, before its type is known.
enum Read {
    Value(Expr),
    /// It has met its type already
    Met(Expr),
    /// The function given for a comptime function parameter
    Func(FuncId),
}

/// The literals written after `&` that the arguments of a call are, or hold,
/// the address of. What such a literal is laid out as is open yet, so it
/// decides a type parameter as a value does, not as an address of something
/// that is there already.
type Cells = HashMap<DataId, Rc<Open>>;

/// The types and the numbers of a generic, which the type of one parameter
/// is laid over an argument to find, and where that type has a length that
/// decides a number.
struct Own<'g> {
    found: Vec<Given>,
    lengths: &'g Lengths,
}

/// What the arguments of a call give for the type and the number parameters.
struct Found<'e> {
    decided: Vec<Option<Given>>,
    /// The values given for a parameter itself, in the order of the
    /// arguments: they decide it together, as operands do
    operands: Vec<Vec<(TyId, Option<&'e Expr>)>>,
    order: Vec<usize>,
}

/// The class that a type parameter is declared with, and what is wrong with
/// how it is written: one class is all a parameter names, as it has the others
/// that it includes.
pub(super) fn joined_class(name: &ast::Name, classes: &[ast::Name]) -> (Option<Class>, Option<String>) {
    let named: Vec<Class> = classes.iter().filter_map(|class| Class::named(&class.text)).collect();
    // (the class that includes the others, where one does)
    let (mut class, mut apart) = (named.first().copied(), false);
    for &other in &named {
        let both = class.and_then(|class| class.both(other));
        apart |= both.is_none();
        class = both.or(class);
    }
    if classes.len() < 2 {
        return (class, None);
    }
    let problem = match class {
        Some(class) if !apart => {
            let mut others: Vec<&str> = Vec::new();
            for other in named.iter().filter(|&&other| other != class) {
                if !others.contains(&other.name()) {
                    others.push(other.name());
                }
            }
            let includes = if others.is_empty() { String::new() } else { format!(" ({} includes {})", class.name(), others.join(" and ")) };
            format!("a type parameter names one class: write `comptime {}: {}`{includes}", name.text, class.name())
        }
        _ => "no type is both int and float".to_string(),
    };
    (class, Some(problem))
}

/// Whether a function is declared as a generic.
pub(super) fn is_generic(sig: &ast::FuncSig) -> bool {
    sig.params.iter().any(|p| p.comptime || matches!(p.kind, ParamKind::Type { .. }))
}

/// How a message names the comptime arguments that a call may leave out.
fn arguments(types: usize, numbers: usize) -> String {
    let (what, n) = match (types, numbers) {
        (n, 0) => ("type", n),
        (0, n) => ("value", n),
        _ => return "comptime arguments".to_string(),
    };
    format!("{what} argument{}", if n == 1 { "" } else { "s" })
}

fn plural(n: usize) -> String {
    format!("{n} argument{}", if n == 1 { "" } else { "s" })
}

/// A text of at most so many characters, with `...` where it is cut.
pub(super) fn shortened(text: String, most: usize) -> String {
    if text.chars().count() <= most {
        return text;
    }
    text.chars().take(most - 3).chain("...".chars()).collect()
}

/// The name of an instance: the generic's, and what it was given. Of a long
/// one the start, and a hash of the whole from either end.
fn instance_name(generic: &str, key: &str) -> String {
    if key.len() <= MAX_NAME {
        return format!("{generic}<{key}>");
    }
    fn hash(text: impl Iterator<Item = u8>) -> u32 {
        text.fold(0x811c_9dc5, |h, byte| (h ^ u32::from(byte)).wrapping_mul(0x0100_0193))
    }
    let start = (0..=MAX_NAME / 2).rev().find(|&at| key.is_char_boundary(at)).unwrap_or(0);
    format!("{generic}<{}~{:08x}{:08x}>", &key[..start], hash(key.bytes()), hash(key.bytes().rev()))
}

impl Param {
    /// What it is given in the check of its declaration: none for a value.
    fn own(&self) -> Option<Given> {
        match &self.kind {
            Kind::Type(_, ty) => Some(Given::Type(*ty)),
            Kind::Func(id) => Some(Given::Func(*id)),
            Kind::Number(amount, ty) => Some(Given::Number(Side::Open(amount.clone()), *ty)),
            Kind::Value(..) => None,
        }
    }
}

impl<'a> Checker<'a> {
    // -------------------------------------------------------- the declaration

    /// A generic function among the names of the module.
    pub(super) fn generic_named(&mut self, decl: &'a Decl, f: &'a ast::FuncDecl) -> usize {
        let number = self.generics.len();
        let mut taken = false;
        let name = f.name.as_ref().map_or(String::new(), |name| name.text.clone());
        if let Some(written) = &f.name {
            taken = self.declare(written, Symbol::Generic(number), decl.span.start).is_some();
            if !taken {
                self.no_primitive(written, decl.span.start);
            }
        }
        self.generics.push(Generic {
            name,
            decl,
            f,
            params: Vec::new(),
            order: Vec::new(),
            valid: !taken,
            result: TyId::ERROR,
            said: Vec::new(),
            refused_for: None,
            refused: Refused::default(),
            calls: Vec::new(),
            round: false,
            turn: 0,
            place: 0,
            made: Vec::new(),
            known: HashMap::new(),
            names: HashSet::new(),
        });
        number
    }

    /// In a generic: what a comptime parameter of this name is given in the
    /// check being made. The value of another module's def, which is read
    /// there as it is written, names none.
    pub(super) fn given<'n>(&self, name: impl Into<Called<'n>>) -> Option<&Given> {
        let name = name.into();
        let of = self.given.named(name.text)?;
        self.is_here(name.at).then_some(&of.given)
    }

    /// The type that a type parameter of this name is there.
    pub(super) fn given_type<'n>(&self, name: impl Into<Called<'n>>) -> Option<TyId> {
        match *self.given(name)? {
            Given::Type(ty) => Some(ty),
            _ => None,
        }
    }

    /// The function that a comptime function parameter of this name is there.
    pub(super) fn given_func<'n>(&self, name: impl Into<Called<'n>>) -> Option<FuncId> {
        match *self.given(name)? {
            Given::Func(id) => Some(id),
            _ => None,
        }
    }

    /// The names of the comptime parameters there that are no types.
    pub(super) fn given_values(&self) -> impl Iterator<Item = &str> {
        self.given.iter().filter(|param| !matches!(param.given, Given::Type(_))).map(|param| param.name.as_str())
    }

    /// Where the comptime parameter of this name is declared.
    pub(super) fn given_at(&self, name: &str) -> Option<u32> {
        self.given.named(name).map(|param| param.at)
    }

    /// Where a generic is read for what it is given, its signature and a
    /// generic type included: whether that is types, which are others for
    /// the next. None in the check of a declaration.
    pub(super) fn given_types(&self) -> Option<bool> {
        let of_declaration = |name: &GivenName| match &name.given {
            Given::Type(ty) => self.types().param(*ty).is_some(),
            Given::Number(number, _) => matches!(number, Side::Open(_)),
            Given::Func(id) => {
                self.generics.iter().any(|g| (0..g.params.len()).any(|param| matches!(g.params[param].kind, Kind::Func(own) if own == *id)))
            }
        };
        if self.given.iter().all(of_declaration) {
            return None;
        }
        Some(self.given.iter().any(|name| matches!(name.given, Given::Type(_))))
    }

    /// The instance whose body is being checked.
    pub(super) fn instance_checked(&self) -> Option<usize> {
        self.instances.current
    }

    /// What is wrong with the declaration of a generic, and where nothing
    /// is, the types of its signature with its type parameters in them.
    pub(super) fn generic_declared(&mut self, g: usize) {
        let (decl, f) = (self.generics[g].decl, self.generics[g].f);
        let said = self.diagnostics.len();
        if f.name.is_none() {
            self.error(decl.span.start, "a generic function needs a name");
        }
        self.function_name(f);
        self.signing = f.name.as_ref().map_or(0, |name| name.span.start);
        self.signature_names(f);
        let unnamed = f.sig.params.iter().find(|p| matches!(&p.kind, ParamKind::Value { name: None, .. }));
        if let Some(unnamed) = unnamed {
            self.error(unnamed.span.start, "a generic function's parameters need names");
        }
        let mut params: Vec<Param> = Vec::new();
        let (order, named) = (self.in_type_order(&f.sig.params), self.named_by_params(&f.sig.params));
        let twice = super::numbers::named_twice(&f.sig.params);
        let mut ordered = vec![false; f.sig.params.len()];
        order.iter().for_each(|&i| ordered[i] = true);
        for (i, param) in f.sig.params.iter().enumerate() {
            let at = param.span.start;
            match &param.kind {
                ParamKind::Type { name, classes } => {
                    let class = self.type_param(f, param, name, classes, &params);
                    let of = self.program.types.type_param(&name.text, class, g as u32);
                    params.push(Param {
                        name: name.text.clone(),
                        at: name.span.start,
                        kind: Kind::Type(class, of),
                        from_type: false,
                        lengths: Lengths::default(),
                        names: Vec::new(),
                    });
                }
                ParamKind::Value { name: Some(name), ty } if param.comptime => {
                    let mut kind = Kind::Value(TyId::ERROR, false);
                    if let Some(problem) = self.comptime_param_problem(param, name, *ty, &twice, ordered[i]) {
                        self.error(at, problem);
                    } else if self.leads_to_func(*ty) {
                        // (it has its type with the signature's others)
                        kind = Kind::Func(FuncId(self.funcs.len() as u32));
                        self.funcs.push(FuncInfo::new(name.text.clone(), Vec::new(), TyId::ERROR));
                    } else {
                        kind = Kind::Number(Amount::given(&name.text), TyId::ERROR);
                    }
                    let mut others = f.sig.params.iter().filter(|p| !p.comptime);
                    let from_type = matches!(kind, Kind::Func(_))
                        && others
                            .any(|p| matches!(&p.kind, ParamKind::Value { ty, .. } if self.application_given(*ty, &name.text).is_some()));
                    let names = named[i].clone();
                    params.push(Param {
                        name: name.text.clone(),
                        at: name.span.start,
                        kind,
                        from_type,
                        lengths: Lengths::default(),
                        names,
                    });
                }
                ParamKind::Value { name, .. } => {
                    let name = name.as_ref().map_or(String::new(), |name| name.text.clone());
                    let (kind, names) = (Kind::Value(TyId::ERROR, false), named[i].clone());
                    params.push(Param { name, at, kind, from_type: false, lengths: Lengths::default(), names });
                }
            }
        }
        self.generics[g].refused = self.refused_since(said);
        self.generics[g].valid &= self.generics[g].refused.first.is_none();
        (self.generics[g].params, self.generics[g].order) = (params, order);
        if !self.generics[g].valid {
            return;
        }
        // (what is wrong in its types is said with its body)
        let since = self.so_far();
        self.look = true;
        // (a generic type that is given one of its functions asks what type
        // that is, also where the function is written after it; and a number
        // that a length names has its type there)
        for own in self.generics[g].order.clone() {
            let ParamKind::Value { ty, .. } = f.sig.params[own].kind else { continue };
            let names = self.names_given(g, own, |i| self.generics[g].params[i].own());
            let resolve = |checker: &mut Self| {
                let around = std::mem::replace(&mut checker.given, names.into());
                let of = checker.in_module(None, |checker| checker.resolve_type(ty));
                checker.given = around;
                of
            };
            let of = self.declared_by(g, |checker| checker.silently(resolve)).unwrap_or(TyId::ERROR);
            match self.generics[g].params[own].kind.clone() {
                Kind::Func(id) => self.func_of_type(id, of),
                Kind::Number(amount, _) => {
                    amount.between(self.types().ends(of));
                    self.generics[g].params[own].kind = Kind::Number(amount, of);
                }
                Kind::Type(..) | Kind::Value(..) => {}
            }
        }
        let given = self.own(g);
        let signature = self.signature_given(g, given).expect("a declaration is resolved before anything asks for it");
        self.look = false;
        let (mut values, mut comptime) = (signature.params.iter(), signature.comptime.iter());
        for own in 0..self.generics[g].params.len() {
            match self.generics[g].params[own].kind {
                Kind::Type(..) => {}
                Kind::Value(..) => {
                    let of = *values.next().expect("a type for each value");
                    self.generics[g].params[own].kind = Kind::Value(of, self.mentions(of, None));
                }
                Kind::Func(id) => self.func_of_type(id, *comptime.next().expect("a type for each function")),
                Kind::Number(..) => _ = comptime.next(),
            }
        }
        // (a number among the types and the numbers, by its name)
        let found = self.generics[g].params.iter().filter(|p| matches!(p.kind, Kind::Type(..) | Kind::Number(..)));
        let numbers: Vec<(usize, String)> =
            found.enumerate().filter(|(_, p)| matches!(p.kind, Kind::Number(..))).map(|(i, p)| (i, p.name.clone())).collect();
        let number = |name: &str| numbers.iter().find(|(_, own)| own == name).map(|(i, _)| *i);
        for (own, param) in f.sig.params.iter().enumerate().filter(|_| !numbers.is_empty()) {
            let ParamKind::Value { ty, .. } = param.kind else { continue };
            let pattern = match self.generics[g].params[own].kind {
                Kind::Value(of, true) => of,
                Kind::Func(id) => self.funcs[id.0 as usize].ty,
                _ => continue,
            };
            self.generics[g].params[own].lengths = self.lengths_alone(&number, ty, pattern);
        }
        self.generics[g].result = signature.result;
        self.generics[g].said = self.diagnostics.split_off(since.said);
        self.generics[g].refused_for = self.refused_for(since);
    }

    /// The function that a comptime function parameter is in its generic's
    /// own check: one of the type it declares.
    fn func_of_type(&mut self, id: FuncId, ty: TyId) {
        let Some((params, results)) = self.types().signature(ty) else { return };
        let (params, results) = (params.iter().map(|part| part.ty).collect(), results.clone());
        let result = self.result_of(&results);
        let info = &mut self.funcs[id.0 as usize];
        (info.params, info.result, info.ty, info.several) = (params, result, ty, results.len() > 1);
    }

    /// The type of what a function with these results gives.
    pub(super) fn result_of(&mut self, results: &Fields) -> TyId {
        match &results[..] {
            [] => TyId::UNIT,
            [one] => one.ty,
            _ => self.program.types.tuple(results.clone()),
        }
    }

    /// What is wrong with a parameter written as a type parameter is, and
    /// the class it declares.
    fn type_param(
        &mut self,
        f: &'a ast::FuncDecl,
        param: &'a ast::Param,
        name: &'a ast::Name,
        classes: &'a [ast::Name],
        before: &[Param],
    ) -> Option<Class> {
        let at = param.span.start;
        let (class, joined) = joined_class(name, classes);
        if !param.comptime {
            let hint = self.type_param_hint(f, name, classes);
            self.error(at, format!("a parameter of type 'type' must be comptime{hint}"));
        } else if !name.text.starts_with(|c: char| c.is_ascii_uppercase()) {
            let hint = self.type_param_hint(f, name, classes);
            self.error(at, format!("a type parameter's name starts with an upper-case letter{hint}"));
        } else if let Some(problem) = joined {
            self.error(classes[0].span.start, problem);
        } else if before.iter().any(|p| matches!(p.kind, Kind::Type(..)) && p.name == name.text) {
            self.error(at, format!("type parameter '{}' is declared twice", name.text));
        } else if let Some(problem) = self.param_name_taken(name) {
            self.error(at, problem);
        }
        class
    }

    /// What is wrong with the name of a type parameter that another type of
    /// the module has.
    pub(super) fn param_name_taken(&self, name: &ast::Name) -> Option<String> {
        let what = match self.module_symbol(name)? {
            Symbol::Type(_) | Symbol::TypeFunc(_) => "a type",
            Symbol::Variant(..) => "a variant",
            _ => return None,
        };
        Some(format!("type parameter '{}' has the name of {what} declared in this module", name.text))
    }

    /// The type parameter to write for one that is refused: its name with a
    /// capital, where nothing else has that.
    fn type_param_hint(&self, f: &ast::FuncDecl, name: &ast::Name, classes: &[ast::Name]) -> String {
        let mut written = String::new();
        for word in name.text.split('_').filter(|word| !word.is_empty()) {
            let mut letters = word.chars();
            written.extend(letters.next().map(|c| c.to_ascii_uppercase()));
            written.push_str(letters.as_str());
        }
        let param = |p: &ast::Param| match &p.kind {
            ParamKind::Type { name: other, .. } => other.span != name.span && other.text == written,
            ParamKind::Value { name: other, .. } => other.as_ref().is_some_and(|other| other.text == written),
        };
        let held = matches!(
            self.module_symbol((written.as_str(), name.span.start)),
            Some(Symbol::Type(_) | Symbol::TypeFunc(_) | Symbol::Variant(..) | Symbol::Other)
        );
        if held || f.sig.params.iter().any(param) || !written.starts_with(|c: char| c.is_ascii_uppercase()) {
            return String::new();
        }
        let class = classes.first().map_or("type", |class| class.text.as_str());
        format!(": write 'comptime {written}: {class}'")
    }

    /// What is wrong with a comptime parameter that is no type parameter: it
    /// is an integer or a function.
    fn comptime_param_problem(
        &mut self,
        param: &ast::Param,
        name: &ast::Name,
        ty: ast::TypeId,
        twice: &HashSet<&str>,
        ordered: bool,
    ) -> Option<String> {
        if self.leads_to_func(ty) {
            if name.text.starts_with(|c: char| c.is_ascii_uppercase()) {
                return Some(self.lower_case("comptime function", name, ty));
            }
            // (in an instance a function given for it would be hidden by the
            // other parameter of the name, or hide it)
            return twice.contains(name.text.as_str()).then(|| format!("parameter '{}' is declared twice", name.text));
        }
        if !self.leads_to_int(ty) {
            return Some(format!(
                "comptime parameter '{}' is {}: a comptime parameter is a type (comptime T: type), an integer (comptime n: u32) or a function (comptime f: (T) -> T)",
                name.text,
                self.ast.ty(ty).span.text(self.source)
            ));
        }
        self.number_param_problem(param, twice, ordered)
    }

    /// What the comptime parameters of a generic are in its own check.
    fn own(&self, g: usize) -> Vec<Given> {
        self.generics[g].params.iter().filter_map(|param| param.own()).collect()
    }

    /// The types and the numbers among them, which a call may leave out.
    fn own_found(&self, g: usize) -> Vec<Given> {
        self.own(g).into_iter().filter(|own| !matches!(own, Given::Func(_))).collect()
    }

    /// The same, for the type of one parameter to be laid over what it is
    /// given: with the lengths in it that decide a number.
    fn own_in(&self, g: usize, param: usize) -> Own<'_> {
        Own { found: self.own_found(g), lengths: &self.generics[g].params[param].lengths }
    }

    /// What a call gives, each for its parameter: what was found for the type
    /// and the number parameters, and the functions given for the others.
    fn all_given(&self, g: usize, found: Vec<Given>, funcs: &[FuncArg]) -> Vec<Option<Given>> {
        let mut found = found.into_iter();
        let given = self.generics[g].params.iter().enumerate().map(|(i, param)| match param.kind {
            Kind::Type(..) | Kind::Number(..) => found.next(),
            Kind::Func(_) => funcs.iter().find(|func| func.param == i).map(|func| Given::Func(func.id)),
            Kind::Value(..) => None,
        });
        given.collect()
    }

    /// The names of the comptime parameters that the type of one names,
    /// which is what that type is resolved with, each with what it is given.
    fn names_given(&self, g: usize, param: usize, given: impl Fn(usize) -> Option<Given>) -> Vec<GivenName> {
        let params = &self.generics[g].params;
        let named = params[param].names.iter().map(|&i| (&params[i], given(i)));
        named.filter_map(|(p, given)| Some(GivenName { name: p.name.clone(), at: p.at, given: given? })).collect()
    }

    /// The type of a number parameter, with what the others are given.
    fn number_type_of(&mut self, g: usize, param: usize, given: &[Option<Given>], at: u32) -> TyId {
        let ParamKind::Value { ty, .. } = self.generics[g].f.sig.params[param].kind else { return TyId::ERROR };
        let (name, names) = (self.generics[g].name.clone(), self.names_given(g, param, |i| given[i].clone()));
        self.declared_by(g, |checker| checker.number_type(&name, "instantiated", ty, names, at)).unwrap_or(TyId::ERROR)
    }

    /// What `resolve` finds of the types that a generic declares: those of
    /// its comptime parameters, and its signature. None where they are being
    /// resolved: one of them has a call of the generic in it, by itself or
    /// through another. A call is no constant, which the length or the bound
    /// that has it says.
    fn declared_by<T>(&mut self, g: usize, resolve: impl FnOnce(&mut Self) -> T) -> Option<T> {
        let around = std::mem::replace(&mut self.instances.signature_of, self.instances.call);
        let found = self.under_way(Work::Generic(g), resolve);
        self.instances.signature_of = around;
        if found.is_none() {
            self.unsaid = true;
            self.heard.1 += 1;
        }
        found
    }

    /// Whether a comptime parameter is in a type: this one, or any. Where
    /// none is, the type is the same whatever the generic is given.
    pub(super) fn mentions(&self, ty: TyId, param: Option<&Given>) -> bool {
        let types = self.types();
        // (a size of a type parameter in a length mentions that)
        let amount = match param {
            Some(Given::Number(Side::Open(amount), _)) => Some(amount.clone()),
            Some(Given::Type(ty)) => match types.size(*ty) {
                Count::Open(size) => Some(size),
                Count::Known(_) => None,
            },
            _ => None,
        };
        let (mut todo, mut met) = (vec![ty], HashSet::new());
        while let Some(ty) = todo.pop() {
            if !met.insert(ty) {
                continue;
            }
            if matches!(types.kind(ty), TyKind::Param { .. }) && param.is_none_or(|param| *param == Given::Type(types.bare(ty))) {
                return true;
            }
            for part in types.has(ty) {
                let found = match (part, param) {
                    (Has::Type(ty), _) => {
                        todo.push(ty);
                        false
                    }
                    (Has::Number(Count::Known(_)), _) => false,
                    (Has::Number(Count::Open(_)), None) => true,
                    (Has::Number(Count::Open(of)), Some(_)) => amount.as_ref().is_some_and(|amount| of.has(amount)),
                    (Has::Func(id), None) => {
                        self.generics.iter().any(|g| g.params.iter().any(|p| matches!(p.kind, Kind::Func(own) if own == id)))
                    }
                    (Has::Func(id), Some(param)) => *param == Given::Func(id),
                };
                if found {
                    return true;
                }
            }
        }
        false
    }

    /// What `check` finds of the text of a generic, in its module, with the
    /// names of its comptime parameters meaning what is given for them.
    fn with_given<T>(&mut self, g: usize, given: &[Given], check: impl FnOnce(&mut Self) -> T) -> T {
        let params = self.generics[g].params.iter().filter(|p| !matches!(p.kind, Kind::Value(..)));
        let names: Vec<GivenName> =
            params.zip(given).map(|(p, given)| GivenName { name: p.name.clone(), at: p.at, given: given.clone() }).collect();
        self.read_with(names, self.generics[g].decl.span.start, check)
    }

    /// What `check` finds of a text that is written at `place`, where these
    /// names mean what they are given. The same text is read again for each
    /// thing that is given: a constant in it that is refused this time, which
    /// is noted by where it is, may be right the next.
    pub(super) fn read_with<T>(&mut self, given: Vec<GivenName>, place: u32, check: impl FnOnce(&mut Self) -> T) -> T {
        let around = (std::mem::replace(&mut self.given, given.into()), std::mem::take(&mut self.notes.body.refused));
        let found = self.in_file(place, check);
        (self.given, self.notes.body.refused) = around;
        found
    }

    /// The signature of a generic for what it is given. It is written in the
    /// module: nothing of the body that calls it is seen there. None where
    /// it is asked for by itself (`declared_by`).
    fn signature_given(&mut self, g: usize, given: Vec<Given>) -> Option<Rc<Signature>> {
        let key = (g, given);
        if let Some(known) = self.instances.signatures.get(&key) {
            return Some(known.clone());
        }
        let f = self.generics[g].f;
        let of = |checker: &mut Self| {
            let (mut params, mut comptime) = (Vec::new(), Vec::new());
            for param in &f.sig.params {
                let ParamKind::Value { ty, .. } = &param.kind else { continue };
                let of = checker.resolve_type(*ty);
                if param.comptime {
                    comptime.push(of);
                } else {
                    params.push(checker.held(of, checker.ast.ty(*ty).span.start));
                }
            }
            let result = checker.result_type(&f.sig, &params);
            Rc::new(Signature { params, comptime, result })
        };
        let signature = self.declared_by(g, |checker| checker.with_given(g, &key.1, |checker| checker.in_module(Some(&f.sig), of)))?;
        self.instances.signatures.insert(key, signature.clone());
        Some(signature)
    }

    /// The check of a generic's declaration, where it stands.
    pub(super) fn generic_body(&mut self, g: usize) {
        let (turn, place) = (self.turns.len() as u32, self.program.funcs.len());
        let generic = &mut self.generics[g];
        (generic.turn, generic.place) = (turn, place);
        if !generic.valid {
            return;
        }
        let decl = generic.decl;
        let (since, cells) = (self.so_far(), self.cells_outside.len());
        let mut said = std::mem::take(&mut self.generics[g].said);
        self.diagnostics.append(&mut said);
        let mark = self.mark();
        let given = self.own(g);
        let signature = self.signature_given(g, given.clone()).expect("the signature of a declaration was resolved");
        let id = self.func_for(g, self.generics[g].name.clone(), &signature);
        (self.look, self.unsure) = (true, false);
        self.instances.said = since.said;
        let func = self.with_given(g, &given, |checker| checker.function(id, decl, None, decl.span));
        let mut funcs = self.nested_done.split_off(mark.nested);
        funcs.push(func);
        if !self.unsure {
            let types = &self.program.types;
            let refused = funcs.iter().find_map(|func| func.refused().or_else(|| func.open(types)));
            self.refused_apart = self.refused_apart.or(refused);
        }
        self.generics[g].calls = {
            let called = |used: &Use| match used.what {
                Take::Inline(callee) => self.funcs[callee.0 as usize].generic.map(|callee| (callee, used.at)),
                Take::Def(_) => None,
            };
            self.funcs[id.0 as usize].takes.uses.iter().filter_map(called).collect()
        };
        self.look = false;
        self.take_back(mark);
        let refused_for = self.generics[g].refused_for.take().or_else(|| self.refused_for(since));
        let cell = self.cells_outside.get(cells).map(|(at, message)| Wrong::here(*at, message.clone()));
        let refused = self.refused_since(since.said);
        let first = refused.first.or(refused_for.map(Wrong::named)).or(cell);
        self.generics[g].refused = Refused { first, ..refused };
    }

    /// The errors that were said since.
    fn refused_since(&self, from: usize) -> Refused {
        let errors = || self.diagnostics[from..].iter().filter(|d| d.severity == Severity::Error);
        Refused { first: errors().next().map(Wrong::of), places: errors().map(|d| d.span.start).collect() }
    }

    fn mark(&self) -> Mark {
        Mark {
            data: self.program.data.len(),
            turns: self.turns.len(),
            funcs: self.funcs.len(),
            nested: self.nested_done.len(),
            addressed: self.addressed,
        }
    }

    /// What was made since is as if it had not been: the literals laid out
    /// and the functions declared.
    fn take_back(&mut self, mark: Mark) {
        for id in (mark.data..self.program.data.len()).map(|id| DataId(id as u32)) {
            self.strings.remove(&id);
            self.open_literals.remove(&id);
            self.met.remove(&id);
        }
        self.program.data.truncate(mark.data);
        self.turns.truncate(mark.turns);
        self.funcs.truncate(mark.funcs);
        self.addressed = mark.addressed;
        self.fresh.clear();
        self.with_cell.clear();
        self.in_fresh.clear();
        self.retyped.clear();
        self.waiting.clear();
        self.unplaced.clear();
    }

    /// A function for a generic with the types of a signature.
    fn func_for(&mut self, g: usize, name: String, signature: &Signature) -> FuncId {
        let f = self.generics[g].f;
        let id = FuncId(self.funcs.len() as u32);
        self.funcs.push(FuncInfo {
            several: self.several_results(&f.sig),
            inline: f.inline,
            generic: Some(g),
            ..FuncInfo::new(name, signature.params.clone(), signature.result)
        });
        id
    }

    /// The inline generics of the module that call themselves as they are
    /// written, by their names: refused whether or not anything calls them.
    /// Said once for each round, by the shortest way, at the first of its
    /// generics. (None goes through another module: that would import this
    /// one.)
    pub(super) fn generics_in_rounds(&mut self) {
        let calls: Vec<Vec<(usize, u32)>> = self.generics.iter_mut().map(|g| std::mem::take(&mut g.calls)).collect();
        // The ones whose calls all come to an end are on no round, however
        // long the way: how many calls of each are not known to end
        let mut open: Vec<usize> = calls.iter().map(Vec::len).collect();
        let mut callers = vec![Vec::new(); open.len()];
        for (g, calls) in calls.iter().enumerate() {
            for &(callee, _) in calls {
                callers[callee].push(g);
            }
        }
        let mut ended: Vec<usize> = (0..open.len()).filter(|&g| open[g] == 0).collect();
        while let Some(g) = ended.pop() {
            for &caller in &callers[g] {
                open[caller] -= 1;
                if open[caller] == 0 {
                    ended.push(caller);
                }
            }
        }
        let unended = (0..open.len()).filter(|&g| open[g] > 0).collect::<Vec<_>>();
        for root in unended {
            if !self.generics[root].f.inline || self.generics[root].round {
                continue;
            }
            // (how each was reached: from which, and where that calls it)
            let mut from: HashMap<usize, (usize, u32)> = HashMap::new();
            let mut todo = VecDeque::from([root]);
            while let (Some(g), false) = (todo.pop_front(), from.contains_key(&root)) {
                for &(callee, at) in &calls[g] {
                    from.entry(callee).or_insert_with(|| {
                        todo.push_back(callee);
                        (g, at)
                    });
                }
            }
            let Some(&(mut last, mut at)) = from.get(&root) else { continue };
            let mut through = Vec::new();
            while last != root {
                through.push(last);
                (last, at) = from[&last];
            }
            through.reverse();
            let names: Vec<String> = through.iter().map(|&g| format!("'{}'", self.generics[g].name)).collect();
            let via = if names.is_empty() { String::new() } else { format!(" through {}", names.join(", ")) };
            let message = super::check::endless(&self.generics[root].name, &via);
            for g in through.into_iter().chain([root]) {
                self.generics[g].round = true;
                self.generics[g].refused.first.get_or_insert_with(|| Wrong::here(at, message.clone()));
            }
            self.generics[root].refused.places.push(at);
            self.error(at, message);
        }
    }

    /// Whether the generic of an instance was said to call itself.
    pub(super) fn calls_itself(&self, instance: usize) -> bool {
        self.generics[self.instances.all[instance].generic].round
    }

    // --------------------------------------------------------------- the call

    /// A call of a generic: `name(a, b)`, or `x.name(b)` with its receiver,
    /// which is the first argument that is no type.
    /// `comptime`: its comptime arguments, where they are read already.
    pub(super) fn generic_call(
        &mut self,
        g: usize,
        name: &ast::Name,
        receiver: Option<Receiver>,
        args: &'a [ast::Arg],
        span: Span,
        comptime: Option<Written>,
    ) -> Expr {
        self.calling(g, name, span.start, |checker| checker.call_of_generic(g, receiver, args, span, comptime))
    }

    /// What `read` finds of a call of a generic, at `at`: the generic has the
    /// name there that the call has for it, and what is resolved for the call
    /// is required from it.
    fn calling<T>(&mut self, g: usize, name: &ast::Name, at: u32, read: impl FnOnce(&mut Self) -> T) -> T {
        let around = std::mem::replace(&mut self.generics[g].name, name.text.clone());
        let outer = self.instances.call.replace(at);
        let found = read(self);
        self.instances.call = outer;
        self.generics[g].name = around;
        found
    }

    fn call_of_generic(
        &mut self,
        g: usize,
        receiver: Option<Receiver>,
        args: &'a [ast::Arg],
        span: Span,
        comptime: Option<Written>,
    ) -> Expr {
        let name = self.generics[g].name.clone();
        let values = |checker: &mut Self| {
            for value in args.iter().filter_map(|arg| arg.value) {
                if !checker.reads_as_type(value) {
                    checker.value_alone(value);
                }
            }
            Expr::error(span)
        };
        self.refused_elsewhere(g, span.start);
        if !self.generics[g].valid {
            self.heard.1 += 1;
            return values(self);
        }
        if args.iter().any(|arg| arg.name.is_some() || arg.value.is_none()) {
            self.error(span.start, format!("'{name}' takes positional arguments"));
            return values(self);
        }
        // Which form the call has depends on how many arguments it has
        // alone: every type and every number is written, or none is. (A
        // function is given in both)
        let params = &self.generics[g].params;
        let all = params.len();
        let (types, numbers) = self.types_and_numbers(g);
        let left_out: Vec<bool> = params.iter().map(|p| p.from_type || matches!(p.kind, Kind::Type(..) | Kind::Number(..))).collect();
        let takes: Vec<bool> = params.iter().map(|p| matches!(p.kind, Kind::Value(..))).collect();
        let wants: Vec<TyId> = params.iter().filter_map(|p| if let Kind::Value(want, _) = p.kind { Some(want) } else { None }).collect();
        for want in wants {
            self.refused_there(want);
        }
        let least = left_out.iter().filter(|&&left_out| !left_out).count();
        let got = args.len() + receiver.is_some() as usize;
        let explicit = got == all;
        if !explicit && got != least {
            let of_receiver = (receiver.is_some() && least > 0) as usize;
            let written = match (types, numbers) {
                (0, 0) => ", ".to_string(),
                _ => format!(", or {} with its {} written; ", all - of_receiver, arguments(types, numbers)),
            };
            let counted = match &receiver {
                None => format!("{}{written}got {got}", plural(least)),
                Some(_) if least == 0 => format!("{}{written}got {got}: the receiver is one", plural(0)),
                Some(_) => format!("{} after the receiver{written}got {}", plural(least - 1), got - 1),
            };
            self.error(span.start, format!("'{name}' expects {counted}"));
            return values(self);
        }
        // Each argument with its parameter
        let mut taking: Vec<usize> = (0..all).filter(|&i| explicit || !left_out[i]).collect();
        let slot = receiver.as_ref().map(|_| taking.iter().position(|&i| takes[i]).unwrap_or(0));
        let mut written = args.iter().filter_map(|arg| arg.value).enumerate();
        let pairs: Vec<Arg> = taking
            .drain(..)
            .enumerate()
            .filter_map(|(i, param)| {
                if let (true, Some(receiver)) = (slot == Some(i), &receiver) {
                    let (written, read, span) = match receiver {
                        Receiver::Value(e, value) => (*e, true, value.span),
                        Receiver::Name(e) => (*e, false, self.ast.expr(*e).span),
                    };
                    return Some(Arg { param, written, read, place: "receiver".to_string(), span });
                }
                let (n, written) = written.next()?;
                Some(Arg { param, written, read: false, place: format!("argument {}", n + 1), span: self.ast.expr(written).span })
            })
            .collect();
        let (starts, receiver) = match receiver {
            Some(Receiver::Value(_, value)) => (value.span.start, Some(value)),
            Some(Receiver::Name(e)) => (self.ast.expr(e).span.start, None),
            None => (span.start, None),
        };
        let called = match explicit {
            true => self.explicit_call(g, &pairs, receiver, span, comptime),
            false => self.inferred_call(g, &pairs, receiver, span),
        };
        let (id, result, values) = match called {
            Ok(called) => called,
            Err(refused) => return refused,
        };
        if self.generics[g].f.inline && !self.constant {
            self.take(Take::Inline(id), starts);
        }
        if values.iter().any(Expr::is_error) || result.is_error() {
            return Expr { kind: ExprKind::Error, ty: Ty::Is(result), span };
        }
        Expr { kind: ExprKind::Call(id, values), ty: Ty::Is(result), span }
    }

    /// How many type parameters a generic has, and how many number parameters.
    fn types_and_numbers(&self, g: usize) -> (usize, usize) {
        let params = &self.generics[g].params;
        let types = params.iter().filter(|p| matches!(p.kind, Kind::Type(..))).count();
        (types, params.iter().filter(|p| matches!(p.kind, Kind::Number(..))).count())
    }

    /// The type of the first value that a generic takes, where it is a
    /// pointer, for the receiver of a method call that is what it points to:
    /// with the types that are written, or else with those that the receiver
    /// decides, as it would behind an address. Without a receiver it is the
    /// type of any first value, as far as the call says it by itself.
    /// `written`: the comptime arguments of the call, which are read here
    /// where they are not yet, at `at`, and are the call's from then on: a
    /// call reads each of its arguments once.
    pub(super) fn receiver_type(
        &mut self,
        g: usize,
        name: &ast::Name,
        receiver: Option<&Expr>,
        args: &'a [ast::Arg],
        at: u32,
        written: &mut Option<Written>,
    ) -> Option<TyId> {
        self.calling(g, name, at, |checker| checker.type_of_receiver(g, receiver, args, at, written))
    }

    fn type_of_receiver(
        &mut self,
        g: usize,
        receiver: Option<&Expr>,
        args: &'a [ast::Arg],
        at: u32,
        written: &mut Option<Written>,
    ) -> Option<TyId> {
        let generic = &self.generics[g];
        let count = generic.params.len();
        let slot = generic.params.iter().position(|p| matches!(p.kind, Kind::Value(..))).filter(|_| generic.valid)?;
        let Kind::Value(want, sees) = generic.params[slot].kind else { return None };
        if !sees || (receiver.is_some() && !matches!(self.types().kind(want), TyKind::Pointer { .. })) {
            return Some(want);
        }
        let own = self.own_found(g);
        let found: Vec<Option<Given>> = if args.len() + 1 == count {
            // (a call that is refused as it is written reads them alone)
            if args.iter().any(|arg| arg.name.is_some() || arg.value.is_none()) {
                return None;
            }
            // (each argument with its parameter, but for the receiver's)
            let others = (0..count).filter(|&i| i != slot);
            let place = |(n, (arg, param)): (usize, (&ast::Arg, usize))| {
                let e = arg.value?;
                Some(Arg { param, written: e, read: false, place: format!("argument {}", n + 1), span: self.ast.expr(e).span })
            };
            let pairs: Vec<Arg> = args.iter().zip(others).enumerate().filter_map(place).collect();
            if written.is_none() {
                *written = Some(self.comptime_read(g, &pairs, &None, at));
            }
            let given = written.iter().flat_map(|written| written.given.iter().cloned());
            let params = self.generics[g].params.iter().zip(given);
            params.filter(|(p, _)| matches!(p.kind, Kind::Type(..) | Kind::Number(..))).map(|(_, given)| given).collect()
        } else {
            let Ty::Is(have) = receiver?.ty else { return None };
            let address = self.program.types.pointer(false, have);
            self.decided_by(&self.own_in(g, slot), want, address, None, vec![None; own.len()])
        };
        self.type_with(g, slot, &found)
    }

    /// The type of a parameter for the types and the numbers that are known
    /// so far: none where it names one that is not, or is refused for them.
    fn type_with(&mut self, g: usize, param: usize, found: &[Option<Given>]) -> Option<TyId> {
        let generic = &self.generics[g];
        let Kind::Value(..) = generic.params[param].kind else { return None };
        // (as it is written: a type is resolved with what it names)
        let left_out = (0..generic.params.len()).filter(|&i| matches!(generic.params[i].kind, Kind::Type(..) | Kind::Number(..)));
        if left_out.zip(found).any(|(i, found)| found.is_none() && generic.params[param].names.contains(&i)) {
            return None;
        }
        let own = self.own_found(g);
        // (a number that was found has the type of its parameter)
        let mut found = own.into_iter().zip(found).map(|(own, found)| match (&own, found) {
            (Given::Number(_, of), Some(Given::Number(number, _))) => Given::Number(number.clone(), *of),
            (_, Some(found)) => found.clone(),
            (_, None) => own,
        });
        let given = self.own(g).into_iter().filter_map(|given| match given {
            func @ Given::Func(_) => Some(func),
            _ => found.next(),
        });
        let given: Vec<Given> = given.collect();
        let f = self.generics[g].f;
        let ParamKind::Value { ty, .. } = &f.sig.params[param].kind else { return None };
        let resolve =
            |checker: &mut Self| checker.with_given(g, &given, |checker| checker.in_module(None, |checker| checker.resolve_type(*ty)));
        let of = self.under_way(Work::Generic(g), |checker| checker.silently(resolve))?;
        (!of.is_error()).then_some(of)
    }

    /// Whether the receiver of a method call of a generic is a name that it
    /// is given as it is written: a function's, or a type's where the generic
    /// takes no value. (Of a call of one that is refused nothing is said of
    /// the types.)
    pub(super) fn given_by_name(&self, g: usize, receiver: ExprId) -> bool {
        let no_value = !self.generics[g].valid || self.generics[g].f.sig.params.iter().all(|p| p.comptime);
        no_value && self.reads_as_type(receiver) || self.names_function(receiver)
    }

    /// Whether an expression is the name of a function: of the module, given
    /// for a comptime parameter, or a nested one.
    fn names_function(&self, e: ExprId) -> bool {
        let ast::ExprKind::Ident(name) = &self.ast.expr(self.ungrouped(e)).kind else { return false };
        self.lookup_nested(name).is_some() || matches!(self.symbol_named(name), Some(Symbol::Func(_)))
    }

    /// The values among the arguments of a call that is refused, which say
    /// what is wrong with them all the same.
    fn values_alone(&mut self, g: usize, pairs: &[Arg]) {
        for arg in pairs {
            let Kind::Value(..) = self.generics[g].params[arg.param].kind else { continue };
            if let Some(value) = arg.unread() {
                self.value_alone(value);
            }
        }
    }

    /// An argument of a call that is refused. The name of a function may
    /// have been for a comptime function parameter: nothing is said of it.
    fn value_alone(&mut self, value: ExprId) {
        if let ast::ExprKind::Ident(name) = &self.ast.expr(self.ungrouped(value)).kind {
            let func = matches!(self.visible_symbol(name), Some(Symbol::Func(_))) && self.given_func(name).is_none();
            if func && self.lookup_local(name).is_none() {
                return;
            }
        }
        let value = self.infer(value);
        self.defaulted(value, Taken::Nothing);
    }

    /// The functions among the arguments of a call, each given for a comptime
    /// function parameter. None where one is refused, which is said.
    fn functions_written(&mut self, g: usize, pairs: &[Arg]) -> Option<Vec<FuncArg>> {
        let mut funcs = Vec::new();
        for arg in pairs {
            let Param { name, kind: Kind::Func(_), .. } = &self.generics[g].params[arg.param] else { continue };
            let (callee, name) = (self.generics[g].name.clone(), name.clone());
            let id = self.function_written(&callee, &name, &arg.place, arg.unread(), arg.span)?;
            funcs.push(FuncArg { param: arg.param, id, written: arg.span.text(self.source).to_string(), at: arg.span.start });
        }
        Some(funcs)
    }

    /// An argument written for a comptime function parameter: the name of a
    /// function of the module, or of such a parameter that is passed on.
    pub(super) fn function_written(
        &mut self,
        callee: &str,
        param: &str,
        place: &str,
        written: Option<ExprId>,
        span: Span,
    ) -> Option<FuncId> {
        let mut must = format!("the name of a function: {param} is a comptime function parameter");
        if let Some(ast::ExprKind::Ident(name)) = written.map(|e| &self.ast.expr(e).kind) {
            if self.lookup_nested(name).is_some() {
                let within = if self.nested_in_test(name) { "a test" } else { "a function" };
                must = format!("a function declared at module level: '{}' is declared in {within}", name.text);
            } else if let Some(Symbol::Func(id)) = self.symbol_named(name) {
                return Some(id);
            }
        }
        self.error(span.start, format!("{place} of '{callee}' must be {must}"));
        None
    }

    /// The functions that the types of the arguments were made with, for the
    /// comptime function parameters that a call does not write. None where one
    /// is not found, which is said.
    fn functions_found(&mut self, g: usize, pairs: &[Arg], read: &[Read], span: Span) -> Option<Vec<FuncArg>> {
        let mut found = Vec::new();
        for param in (0..self.generics[g].params.len()).filter(|&i| self.generics[g].params[i].from_type) {
            let name = &self.generics[g].params[param].name;
            let mut applied = None;
            let mut func = None;
            for (arg, of) in pairs.iter().zip(read) {
                let ParamKind::Value { ty, .. } = &self.generics[g].f.sig.params[arg.param].kind else { continue };
                let Some(given) = self.application_given(*ty, name).filter(|_| !matches!(of, Read::Func(_))) else { continue };
                applied.get_or_insert(given);
                let (Read::Value(value) | Read::Met(value)) = of else { continue };
                let Ty::Is(actual) = value.ty else { continue };
                if let Some(id) = self.function_in(*ty, actual, name) {
                    func = Some(FuncArg { param, id, written: self.funcs[id.0 as usize].name.clone(), at: arg.span.start });
                    break;
                }
            }
            let Some(func) = func else {
                let applied = applied.map_or("type".to_string(), |ty| self.type_text(self.ast.ty(ty).span));
                let message = format!(
                    "cannot infer {name} for '{}': no argument is a {applied} made with a function for it; write the comptime arguments",
                    self.generics[g].name
                );
                self.error(span.start, message);
                return None;
            };
            found.push(func);
        }
        Some(found)
    }

    /// `larger(u32, a, b)`: the types are written, and each other argument
    /// is one of the function they make.
    fn explicit_call(
        &mut self,
        g: usize,
        pairs: &[Arg],
        mut receiver: Option<Expr>,
        span: Span,
        written: Option<Written>,
    ) -> Result<(FuncId, TyId, Vec<Expr>), Expr> {
        let Written { funcs, given, said, .. } = match written {
            Some(written) => written,
            None => self.comptime_read(g, pairs, &receiver, span.start),
        };
        self.diagnostics.extend(said);
        let made = funcs.and_then(|funcs| self.function_given(g, given, &funcs, span.start));
        let Some((id, signature)) = made else {
            self.values_alone(g, pairs);
            return Err(Expr::error(span));
        };
        let mut values = Vec::new();
        let runtime = pairs.iter().filter(|arg| matches!(self.generics[g].params[arg.param].kind, Kind::Value(..)));
        for (arg, &want) in runtime.collect::<Vec<_>>().into_iter().zip(&signature.params) {
            let prefix = format!("{}: ", arg.place);
            values.push(match arg.read {
                false => self.check_to(arg.written, want, &prefix),
                true => {
                    let receiver = receiver.take().expect("a receiver is one argument");
                    self.meet_found(arg.written, receiver, want, &prefix)
                }
            });
        }
        Ok((id, signature.result, values))
    }

    /// The comptime arguments written in a call, each for its parameter and
    /// each read once: the functions, then the types and the numbers, each
    /// once those that its type names are known. The receiver may be the
    /// number of one, `(21).twice()`. Nothing is read after one that is
    /// refused, and what is said of them is kept for where the call is.
    fn comptime_read(&mut self, g: usize, pairs: &[Arg], receiver: &Option<Expr>, at: u32) -> Written {
        let said = self.diagnostics.len();
        let mut given = vec![None; self.generics[g].params.len()];
        let funcs = self.functions_written(g, pairs);
        let mut read = Vec::new();
        for func in funcs.iter().flatten() {
            given[func.param] = Some(Given::Func(func.id));
        }
        let mut right = funcs.is_some();
        // (the first that is written for each)
        let mut written: Vec<Option<&Arg>> = vec![None; given.len()];
        for arg in pairs {
            written[arg.param].get_or_insert(arg);
        }
        for param in self.generics[g].order.clone() {
            if !right {
                break;
            }
            let Some(arg) = written[param] else { continue };
            given[param] = match self.generics[g].params[param].kind {
                Kind::Type(..) => self.type_argument(g, arg).map(Given::Type),
                Kind::Number(..) => {
                    read.extend(arg.unread());
                    self.number_argument(g, arg, receiver, &given, at)
                }
                Kind::Func(_) | Kind::Value(..) => continue,
            };
            right = given[param].is_some();
        }
        Written { funcs: funcs.filter(|_| right), given, said: self.diagnostics.split_off(said), read }
    }

    /// Of a call that is refused before it is checked: what is said of the
    /// comptime arguments that were read, and which of its arguments those are.
    pub(super) fn read_for_call(&mut self, written: Option<Written>) -> Vec<ExprId> {
        let Some(Written { said, read, .. }) = written else { return Vec::new() };
        self.diagnostics.extend(said);
        read
    }

    /// An argument written for a number parameter: a constant of the module
    /// that calls. None where it is refused.
    fn number_argument(&mut self, g: usize, arg: &Arg, receiver: &Option<Expr>, given: &[Option<Given>], at: u32) -> Option<Given> {
        let (callee, param) = (self.generics[g].name.clone(), self.generics[g].params[arg.param].name.clone());
        let of = ForNumber { callee: &callee, param: &param, place: &arg.place, prefix: &format!("{}: ", arg.place), of_type: false };
        let declared = |checker: &mut Self| checker.number_type_of(g, arg.param, given, at);
        match arg.unread() {
            Some(written) => self.number_written(of, written, declared),
            None => self.number_read(of, receiver.clone(), arg.span, declared),
        }
    }

    /// An argument written for a type parameter: a type of the module that
    /// calls. None where it is refused.
    fn type_argument(&mut self, g: usize, arg: &Arg) -> Option<TyId> {
        let (name, param) = (self.generics[g].name.clone(), self.generics[g].params[arg.param].name.clone());
        let variant = |checker: &Self, e: ExprId| match &checker.ast.expr(checker.ungrouped(e)).kind {
            ast::ExprKind::TypeName(name) => matches!(checker.visible_symbol(name), Some(Symbol::Variant(..))),
            _ => false,
        };
        let said = self.diagnostics.len();
        let ty = arg.unread().filter(|&e| !variant(self, e)).and_then(|e| self.type_given(e));
        let Some(ty) = ty else {
            self.error(arg.span.start, format!("{} of '{name}' must be a type: {param} is a type parameter", arg.place));
            return None;
        };
        if ty.is_error() || self.diagnostics.len() > said {
            return None;
        }
        if self.types().is_unit(ty) {
            self.error(arg.span.start, format!("type argument {param} of '{name}' cannot be (): it has no values"));
            return None;
        }
        Some(ty)
    }

    /// `larger(a, b)`: what the values are decides the types.
    ///
    /// The arguments are read in the order written, once each. One whose
    /// parameter mentions a type parameter is read as what it is by itself,
    /// and meets its type when that is known.
    fn inferred_call(
        &mut self,
        g: usize,
        pairs: &[Arg],
        mut receiver: Option<Expr>,
        span: Span,
    ) -> Result<(FuncId, TyId, Vec<Expr>), Expr> {
        let Some(mut funcs) = self.functions_written(g, pairs) else {
            self.values_alone(g, pairs);
            return Err(Expr::error(span));
        };
        let mut given = funcs.iter();
        let mut read: Vec<Read> = Vec::new();
        // The types that the functions given decide, and each address of
        // what is there already (`decided_by`)
        let own = self.own_found(g);
        let mut decided: Vec<Option<Given>> = vec![None; own.len()];
        for func in &funcs {
            let Kind::Func(param) = self.generics[g].params[func.param].kind else { continue };
            let (want, ty) = (self.funcs[param.0 as usize].ty, self.funcs[func.id.0 as usize].ty);
            decided = self.decided_by(&self.own_in(g, func.param), want, ty, None, decided);
        }
        // (what was known where each was read)
        let mut known: Vec<Assigned> = Vec::new();
        // (and what was laid out as it was read)
        let mut laid: Vec<Vec<DataId>> = Vec::new();
        let mut said: Vec<Vec<Diagnostic>> = Vec::new();
        let mut wants: Vec<(TyId, bool)> = Vec::new();
        for arg in pairs {
            let (from, turns) = (self.diagnostics.len(), self.turns.len());
            let mut kind = self.generics[g].params[arg.param].kind.clone();
            // (one whose type is known by what was given before it decides
            // nothing, and is read as the argument of any function is)
            if let Kind::Value(_, true) = kind {
                if let Some(known) = self.type_with(g, arg.param, &decided) {
                    kind = Kind::Value(known, false);
                }
            }
            let (of, want, sees) = match (kind, arg.unread()) {
                // (what a function is decides as an argument's type does)
                (Kind::Func(own), _) => {
                    let want = self.funcs[own.0 as usize].ty;
                    (Read::Func(given.next().expect("each function was read").id), want, self.mentions(want, None))
                }
                (Kind::Type(..) | Kind::Number(..), _) => unreachable!("an inferred call writes no types and no numbers"),
                (Kind::Value(want, sees), None) => (Read::Value(receiver.take().expect("a receiver is one argument")), want, sees),
                // (a none is one of whatever it is given for)
                (Kind::Value(want, true), Some(value)) => (Read::Value(self.deciding(value, want)), want, true),
                (Kind::Value(want, false), Some(value)) => match self.read_for(value, want, &format!("{}: ", arg.place)) {
                    Ok(value) => (Read::Value(value), want, false),
                    Err(met) => (Read::Met(met), want, false),
                },
            };
            if let (Read::Value(value @ Expr { ty: Ty::Is(ty), .. }), true) = (&of, sees) {
                decided = self.decided_by(&self.own_in(g, arg.param), want, *ty, Some(value), decided);
            }
            read.push(of);
            known.push(self.state.clone());
            said.push(self.diagnostics.split_off(from));
            laid.push(self.turns[turns..].to_vec());
            wants.push((want, sees));
        }
        // What is wrong with an argument that decides a type is said first,
        // and is all: the call would add errors about a guess
        let wrong = |said: &[Diagnostic], read: &Read| {
            said.iter().any(|d| d.severity != Severity::Warning)
                || matches!(read, Read::Value(value) if value.is_error() || value.refused())
        };
        let mut found = None;
        // (one whose type names a function decides which that is)
        let decides = |checker: &Self, i: usize| {
            let ParamKind::Value { ty, .. } = &checker.generics[g].f.sig.params[pairs[i].param].kind else { return false };
            let mut from_types = checker.generics[g].params.iter().filter(|p| p.from_type);
            wants[i].1 || from_types.any(|p| checker.application_given(*ty, &p.name).is_some())
        };
        let first_wrong = (0..read.len()).find(|&i| wrong(&said[i], &read[i]) && decides(self, i));
        if let Some(i) = first_wrong {
            let own = std::mem::take(&mut said[i]);
            self.diagnostics.extend(own);
        } else if let Some(more) = self.functions_found(g, pairs, &read, span) {
            found = self.types_found(g, pairs, &read, &wants, &more, span);
            funcs.extend(more);
        }
        let made = found.and_then(|found| self.function_given(g, self.all_given(g, found, &funcs), &funcs, span.start));
        let Some((id, signature)) = made else {
            // (what is given a value whose type the numbers decide has a
            // type that they decide)
            let mut called = Expr::error(span);
            for (i, of) in read.into_iter().enumerate() {
                self.diagnostics.append(&mut said[i]);
                match of {
                    Read::Value(value) if value.unsure() => called = Expr::unknown(&[value], span),
                    Read::Value(value) if first_wrong.is_none() => {
                        self.defaulted(value, Taken::Nothing);
                    }
                    _ => {}
                }
            }
            return Err(called);
        };
        let mut values = Vec::new();
        let mut params = signature.params.iter();
        for (i, of) in read.into_iter().enumerate() {
            if matches!(of, Read::Func(_)) {
                continue;
            }
            let want = *params.next().expect("a type for each value");
            self.diagnostics.append(&mut said[i]);
            let prefix = format!("{}: ", pairs[i].place);
            // (an argument is what it was where it was read: what a later
            // one has shown since is not known of it)
            let after = std::mem::replace(&mut self.state, known[i].take());
            self.turns_again(&laid[i]);
            let value = match of {
                Read::Func(_) => unreachable!("a function is no value"),
                Read::Met(value) => value,
                Read::Value(value) if wants[i].1 || pairs[i].read => self.meet_found(pairs[i].written, value, want, &prefix),
                Read::Value(value) => self.meet_place(pairs[i].written, value, want, &prefix),
            };
            self.state = after;
            self.has_met(&value);
            values.push(value);
        }
        Ok((id, signature.result, values))
    }

    /// An argument that decides a type parameter in its `pattern`: what it
    /// is by itself. Only the fallback of a `??` asks what the place does
    /// with it.
    fn deciding(&mut self, value: ExprId, pattern: TyId) -> Expr {
        if let ast::ExprKind::Binary { op: ast::BinOp::Coalesce, rhs, .. } = self.ast.expr(self.ungrouped(value)).kind {
            self.fallback_of = Some((rhs, pattern));
        }
        self.part_with(value, None)
    }

    /// The type or the number for each such parameter, from what the arguments
    /// are. None where one is not found, which is said.
    fn types_found(
        &mut self,
        g: usize,
        pairs: &[Arg],
        read: &[Read],
        wants: &[(TyId, bool)],
        funcs: &[FuncArg],
        span: Span,
    ) -> Option<Vec<Given>> {
        let name = self.generics[g].name.clone();
        let own = self.own_found(g);
        let mut cells = Cells::new();
        for (of, _) in read.iter().zip(wants).filter(|(_, want)| want.1) {
            if let Read::Value(value) = of {
                self.cells_in(value, &mut cells);
            }
        }
        let mut found = Found { decided: vec![None; own.len()], operands: vec![Vec::new(); own.len()], order: Vec::new() };
        // (one that was found decides as one that is written does)
        for func in funcs {
            let Kind::Func(param) = self.generics[g].params[func.param].kind else { continue };
            let (want, ty) = (self.funcs[param.0 as usize].ty, self.funcs[func.id.0 as usize].ty);
            self.lay_over(&self.own_in(g, func.param), want, ty, None, &cells, &mut found);
        }
        for (i, of) in read.iter().enumerate() {
            let (want, true) = wants[i] else { continue };
            let value = match of {
                Read::Value(value) => value,
                // (nothing of what a function takes and gives is a value here)
                Read::Func(id) => {
                    let ty = self.funcs[id.0 as usize].ty;
                    self.lay_over(&self.own_in(g, pairs[i].param), want, ty, None, &cells, &mut found);
                    continue;
                }
                Read::Met(_) => continue,
            };
            if value.ty == Ty::Is(TyId::UNIT) {
                self.error(pairs[i].span.start, format!("{} of '{name}' has no value", pairs[i].place));
                return None;
            }
            let ty = self.id_of(&value.ty);
            self.lay_over(&self.own_in(g, pairs[i].param), want, ty, Some(value), &cells, &mut found);
        }
        // A parameter that no address and no slice decided is what the values
        // given for it agree on, as the operands of an operator do
        for p in found.order.clone() {
            if found.decided[p].is_some() {
                continue;
            }
            let members = std::mem::take(&mut found.operands[p]);
            let agreed = self.agree_types(&members, Set::Branches, None);
            match agreed {
                Ok(TyId::ERROR) => return None,
                Ok(TyId::NONE) => {}
                Ok(ty) if self.empty_array_in(ty, true) => {}
                Ok(ty) => {
                    if let TyKind::Lit(LitSet::Ints(values)) = self.types().written(ty) {
                        let values: Rc<[num_bigint::BigInt]> = values.as_slice().into();
                        let sites = members.iter().filter_map(|(_, site)| *site);
                        self.notes.body.given_alone.extend(sites.map(|site| (site.span, values.clone())));
                    }
                    let ty = self.default_of(ty);
                    found.decided[p] = Some(Given::Type(self.program.types.base(ty)));
                }
                Err(()) => {
                    let shown = members.iter().map(|&(ty, site)| match site {
                        Some(site) => self.shown_member(site, ty),
                        None => self.show(ty),
                    });
                    let shown = type_names(shown.collect());
                    let numbers = members.iter().all(|&(ty, _)| self.types().is_number_or_literal(ty));
                    let fix = if numbers { "write a cast, as in x as T" } else { "cast one side explicitly" };
                    let param = self.given_shown(&own[p]);
                    self.error(span.start, format!("cannot infer {param} for '{name}': its arguments are {shown} ({fix})"));
                    return None;
                }
            }
            found.operands[p] = members;
        }
        // A range behind an address is dropped where the class has no ranges,
        // or where another argument is not in it
        for (p, param) in own.iter().enumerate() {
            let (&Given::Type(param), &Some(Given::Type(ty))) = (param, &found.decided[p]) else { continue };
            if self.types().bound(ty).is_none() || self.types().brand(ty).is_some() {
                continue;
            }
            let base = self.program.types.base(ty);
            let class = self.types().param(param).and_then(|(_, class)| class);
            let ranged = class.is_none_or(|class| self.types().in_class(ty, class) || !self.types().in_class(base, class));
            let held = |member: TyId| match self.types().written(member) {
                TyKind::Lit(LitSet::Ints(values)) => values.iter().all(|value| super::consts::int_fits(self.types(), value, ty)),
                _ => self.types().same(member, ty) || self.types().widens(member, ty),
            };
            if !ranged || !found.operands[p].iter().all(|&(member, _)| held(member)) {
                found.decided[p] = Some(Given::Type(base));
            }
        }
        if found.decided.iter().flatten().any(|found| matches!(found, Given::Type(ty) if self.holds_none(*ty))) {
            for (of, _) in read.iter().zip(wants).filter(|(_, want)| want.1) {
                match of {
                    Read::Value(value) if matches!(value.ty, Ty::Is(ty) if self.holds_none(ty)) => _ = self.nones_alone(value),
                    _ => {}
                }
            }
            return None;
        }
        let missing = found.decided.iter().position(Option::is_none);
        let Some(missing) = missing else { return self.numbers_typed(g, found.decided.into_iter().collect::<Option<_>>()?, funcs, span) };
        self.not_found(g, missing, &found.decided, pairs, read, wants, funcs, span);
        None
    }

    /// What was found for each parameter, the numbers with the types of
    /// theirs. None where one does not hold what the argument gives for it,
    /// which is said.
    fn numbers_typed(&mut self, g: usize, found: Vec<Given>, funcs: &[FuncArg], span: Span) -> Option<Vec<Given>> {
        let mut given = self.all_given(g, found, funcs);
        for param in self.generics[g].order.clone() {
            let Some(Given::Number(number, _)) = given[param].clone() else { continue };
            let ty = self.number_type_of(g, param, &given, span.start);
            if ty.is_error() {
                return None;
            }
            if self.types().takes(ty, &number).no() {
                let (name, callee, shown) = (&self.generics[g].params[param].name, &self.generics[g].name, self.show(ty));
                let number = super::consts::Const::from(number).text();
                self.error(span.start, format!("cannot infer {name} for '{callee}': the argument gives {number}, which is not a {shown}"));
                return None;
            }
            given[param] = Some(Given::Number(number.fitting(&self.types().ends(ty)), ty));
        }
        Some(given.into_iter().flatten().filter(|given| !matches!(given, Given::Func(_))).collect())
    }

    /// The types and the numbers that are decided once more is known of what
    /// the arguments are: what an address or a function has is as it is
    /// there.
    fn decided_by(&self, own: &Own, pattern: TyId, actual: TyId, site: Option<&Expr>, decided: Vec<Option<Given>>) -> Vec<Option<Given>> {
        if decided.iter().all(Option::is_some) {
            return decided;
        }
        let mut cells = Cells::new();
        if let Some(site) = site {
            self.cells_in(site, &mut cells);
        }
        let mut found = Found { decided, operands: vec![Vec::new(); own.found.len()], order: Vec::new() };
        self.lay_over(own, pattern, actual, site, &cells, &mut found);
        found.decided
    }

    /// The open literals that a value is or holds the address of, and those
    /// that they do.
    fn cells_in(&self, value: &Expr, cells: &mut Cells) {
        if self.open_literals.is_empty() {
            return;
        }
        let mut named = Vec::new();
        value.each(&mut |part| {
            if let ExprKind::Data(id) | ExprKind::Cell { data: id, .. } = &part.kind {
                named.push(*id);
            }
        });
        for id in named {
            let Some(open) = self.open_literals.get(&id).cloned() else { continue };
            if cells.contains_key(&open.id) {
                continue;
            }
            cells.insert(open.id, open.clone());
            self.cells_in(&open.value, cells);
        }
    }

    /// What an argument that is an address leads to: each literal it may be
    /// the address of, or else what is there already, by its type alone.
    fn led_to<'e>(&self, site: Option<&Expr>, cells: &'e Cells) -> Vec<Option<&'e Expr>> {
        let open = site.and_then(|site| self.open_literals(site)).unwrap_or_default();
        let literals = open.iter().map(|open| cells.get(&open.id).map(|open| &open.value)).collect();
        if open.is_empty() {
            vec![None]
        } else {
            literals
        }
    }

    /// Whether a value is the address of a string written after `&`, or of
    /// one of several. (Any other literal that is laid out has the type that
    /// was written on it.)
    fn strings_alone(&self, value: &Expr) -> bool {
        let written = |maker: &&Expr| matches!(maker.kind, ExprKind::Data(id) if self.open_literals.contains_key(&id) && self.strings.contains_key(&id));
        let mut makers = Vec::new();
        self.types().takes_pointer(value.ty()) && self.makers(value, &mut makers) && makers.iter().all(written)
    }

    /// Lays the type of a parameter over what its argument is, and gives
    /// each type parameter in it what is there, and each number parameter
    /// that is a length by itself the length there. Only where: whether the
    /// argument fits is asked when the types are known.
    fn lay_over<'e>(&self, own: &Own, pattern: TyId, actual: TyId, site: Option<&'e Expr>, cells: &'e Cells, found: &mut Found<'e>) {
        let types = self.types();
        let mut todo = vec![(pattern, actual, site, true, Some(own.lengths))];
        // (a type that names itself is come to again)
        let mut met = HashSet::new();
        while let Some((pattern, actual, site, by_value, lengths)) = todo.pop() {
            let place = lengths.map(|lengths| lengths as *const Lengths);
            if actual.is_error() || (types.knotted(pattern) && site.is_none() && !met.insert((pattern, actual, by_value, place))) {
                continue;
            }
            // (the lengths in a part, by its place)
            let part = |at: usize| lengths.and_then(|lengths| lengths.part(at));
            // (what a literal written after `&` has is given by value, a
            // string too: nothing is there that was there before)
            let open = types.is_unlaid(actual) || site.is_some_and(|site| self.strings_alone(site));
            // (what a brand is made of, `brand T`, is laid over what the
            // argument's is)
            let (actual, site) = match types.brand(pattern).and(types.brand_of(actual)) {
                Some(of) => (of, None),
                None => (actual, site),
            };
            match types.kind(pattern) {
                TyKind::Param { .. } => {
                    let Some(p) = own.found.iter().position(|of| *of == Given::Type(types.bare(pattern))) else { continue };
                    if found.decided[p].is_some() || types.is_unit(actual) {
                        continue;
                    }
                    if by_value {
                        if found.operands[p].is_empty() {
                            found.order.push(p);
                        }
                        found.operands[p].push((actual, site));
                    } else if !types.undecided(actual) {
                        // (nothing is there yet that a literal is the
                        // address of: `(1, 2).f()`, for a `p: *T`)
                        found.decided[p] = Some(Given::Type(actual));
                    }
                }
                // (a none that is written says nothing of what it is none of)
                TyKind::Optional(_) if site.is_some_and(|site| matches!(site.kind, ExprKind::None)) => {}
                // (`?T` takes the plain address, and any other type to say
                // that it has no none)
                TyKind::Optional(of) => todo.push((*of, types.present(actual).unwrap_or(actual), site, by_value, part(0))),
                TyKind::Pointer { to, .. } => {
                    let TyKind::Pointer { to: held, .. } = types.kind(actual) else { continue };
                    todo.extend(self.led_to(site, cells).into_iter().rev().map(|cell| (*to, *held, cell, open, part(0))));
                }
                TyKind::Slice { of: elem, .. }
                | TyKind::Many { to: elem, .. }
                | TyKind::Terminated { elem }
                | TyKind::Array { elem, .. } => {
                    // (a length that is written as the name of a number
                    // parameter, and so is that number)
                    if let (TyKind::Array { len: Count::Open(amount), .. }, TyKind::Array { len, .. }, Some(p)) =
                        (types.kind(pattern), types.kind(actual), lengths.and_then(|lengths| lengths.alone))
                    {
                        let named = matches!(&own.found[p], Given::Number(Side::Open(own), _) if amount.is_given(own));
                        if named && found.decided[p].is_none() {
                            let laid = site.and_then(|site| self.laid_count(site, *elem));
                            found.decided[p] = Some(Given::Number(Side::from(laid.as_ref().unwrap_or(len)), TyId::ERROR));
                        }
                    }
                    // The arrays whose elements are the argument's: itself,
                    // or each literal it may be the address of
                    let fixed = matches!(types.kind(pattern), TyKind::Array { .. });
                    let rows = match (types.kind(actual), types.element(actual)) {
                        (TyKind::Array { elem: held, .. }, _) if fixed => vec![(site, *held, by_value)],
                        (_, Some(held)) => self.led_to(site, cells).into_iter().map(|cell| (cell, held, open)).collect(),
                        _ => continue,
                    };
                    for (row, held, by_value) in rows.into_iter().rev() {
                        let mut sites = Vec::new();
                        self.element_sites(row, &mut sites);
                        todo.extend(sites.into_iter().rev().map(|site| (*elem, held, site, by_value, part(0))));
                    }
                }
                TyKind::Tuple(fields) => {
                    let TyKind::Tuple(held) = types.kind(actual) else { continue };
                    if held.len() != fields.len() {
                        continue;
                    }
                    // A field is the argument's field of its name, or else
                    // the one at its place
                    for (i, field) in fields.iter().enumerate().rev() {
                        let named = field.name.as_ref().and_then(|name| held.iter().position(|f| f.name.as_ref() == Some(name)));
                        let at = named.unwrap_or(i);
                        let mut sites = Vec::new();
                        self.field_sites(site, at, held[at].name.as_deref(), &mut sites);
                        todo.extend(sites.into_iter().rev().map(|site| (field.ty, held[at].ty, site, by_value, part(i))));
                    }
                }
                TyKind::Func { params, results } => {
                    let Some((takes, gives)) = types.signature(actual) else { continue };
                    // (what it takes is first among its parts, then what it gives)
                    for (first, own, held) in [(params.len(), results, gives), (0, params, takes)] {
                        if own.len() == held.len() {
                            let parts = own.iter().zip(held).enumerate().rev();
                            todo.extend(parts.map(|(at, (own, held))| (own.ty, held.ty, None, false, part(first + at))));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Why a type or a number parameter is not found from the arguments, and
    /// what to write.
    #[allow(clippy::too_many_arguments)]
    fn not_found(
        &mut self,
        g: usize,
        missing: usize,
        decided: &[Option<Given>],
        pairs: &[Arg],
        read: &[Read],
        wants: &[(TyId, bool)],
        funcs: &[FuncArg],
        span: Span,
    ) {
        let name = self.generics[g].name.clone();
        let own = self.own_found(g);
        let mentions = |checker: &Self, ty: TyId| checker.mentions(ty, Some(&own[missing]));
        // (nothing more is said where a parameter's type is refused)
        if wants.iter().any(|&(want, _)| want.is_error()) {
            return;
        }
        // (a none that is given for it says that it has no type)
        let none = |checker: &Self, of: &Read| matches!(of, Read::Value(Expr { ty: Ty::Is(ty), .. }) if checker.holds_none(*ty));
        if read.iter().zip(wants).any(|(of, &(want, _))| none(self, of) && mentions(self, want)) {
            return;
        }
        let none = Cells::new();
        // An array given by its value where an address of elements is taken
        for (i, of) in read.iter().enumerate() {
            let (Read::Value(value), (want, true)) = (of, wants[i]) else { continue };
            if !mentions(self, want) {
                continue;
            }
            let receiver = pairs[i].read;
            let Some(address) = self.address_of_value(value) else { continue };
            let mut found = Found { decided: decided.to_vec(), operands: vec![Vec::new(); own.len()], order: Vec::new() };
            self.lay_over(&self.own_in(g, pairs[i].param), want, address, None, &none, &mut found);
            let hint = match found.decided.into_iter().collect::<Option<Vec<Given>>>() {
                Some(found) => {
                    let written = pairs.iter().zip(read).filter_map(|(arg, of)| match of {
                        Read::Func(id) => Some(FuncArg { param: arg.param, id: *id, written: String::new(), at: 0 }),
                        _ => None,
                    });
                    let from_types = funcs.iter().map(|func| FuncArg { param: func.param, id: func.id, written: String::new(), at: 0 });
                    let funcs = written.chain(from_types).collect::<Vec<_>>();
                    let signature = self.silently(|checker| {
                        let mut found = checker.numbers_typed(g, found, &funcs, span)?.into_iter();
                        let given = checker.own(g).into_iter().filter_map(|own| match own {
                            Given::Func(id) => funcs.iter().find(|func| checker.is_own(g, func.param, id)).map(|func| Given::Func(func.id)),
                            _ => found.next(),
                        });
                        let given = given.collect();
                        checker.signature_given(g, given)
                    });
                    let before = read[..i].iter().filter(|of| !matches!(of, Read::Func(_))).count();
                    let want = signature.and_then(|signature| signature.params.get(before).copied());
                    want.and_then(|want| self.address_hint(value, Some(want), receiver))
                }
                None => None,
            };
            let (shown, want) = (self.show_ty(&value.ty), self.show(want));
            self.error(pairs[i].span.start, format!("{}: cannot assign {shown} to {want}{}", pairs[i].place, hint.unwrap_or_default()));
            return;
        }
        // What is shown to write: each type, and where the literals alone
        // would have said it, what they are by themselves
        let literal = |checker: &Self, of: &Read| match of {
            Read::Value(value) => match value.ty {
                Ty::Lit(_) => true,
                Ty::Is(ty) => checker.types().undecided(ty) && !checker.empty_array_in(ty, true),
            },
            _ => false,
        };
        let giving = |checker: &Self, i: usize| wants[i].1 && mentions(checker, wants[i].0);
        let literals: Vec<usize> = (0..read.len()).filter(|&i| literal(self, &read[i]) && giving(self, i)).collect();
        let typed = |of: &Read| matches!(of, Read::Value(_) | Read::Func(_));
        let passed_over = (0..read.len()).any(|i| typed(&read[i]) && !literal(self, &read[i]) && giving(self, i));
        let missed = self.param_shown(&own[missing]);
        let call = |types: Vec<String>| {
            let receiver = pairs.iter().find(|arg| arg.read);
            let rest = if pairs.len() - receiver.is_some() as usize > 0 { ", ..." } else { "" };
            let before = receiver.map_or(String::new(), |arg| {
                let text = arg.span.text(self.source);
                let named = text.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
                    && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                if named {
                    format!("{text}.")
                } else {
                    ".".to_string()
                }
            });
            format!("{before}{name}({}{rest})", types.join(", "))
        };
        // (a number is shown as 8, and a type as what the arguments say)
        let shown = |own: &Given, ty: String| if let Given::Number(..) = own { "8".to_string() } else { ty };
        let (types, numbers) = self.types_and_numbers(g);
        let written = arguments(types, numbers);
        if let Given::Number(Side::Open(amount), _) = &own[missing] {
            let example = |n: String| {
                let of = |(i, own): (usize, &Given)| if i == missing { n.clone() } else { shown(own, "u32".to_string()) };
                call(own.iter().enumerate().map(of).collect())
            };
            let why = self.no_number(g, amount, pairs, read, wants, &written, &example);
            self.error(span.start, format!("cannot infer {missed} for '{name}'{why}"));
            return;
        }
        if literals.is_empty() && !passed_over {
            // (a generic type that has no field of the parameter it is given)
            let given = self.own(g);
            let types = self.generics[g].f.sig.params.iter().filter_map(|p| match &p.kind {
                ParamKind::Value { ty, .. } if !p.comptime => Some(*ty),
                _ => None,
            });
            for ty in types.collect::<Vec<_>>() {
                let unused =
                    self.with_given(g, &given, |checker| checker.in_module(None, |checker| checker.unused_application(ty, &mentions)));
                if let Some(at) = unused {
                    let applied = self.type_text(at);
                    self.error(
                        span.start,
                        format!(
                            "cannot infer {missed} for '{name}': '{applied}' does not use {missed} in its fields; write the type argument"
                        ),
                    );
                    return;
                }
            }
        }
        if literals.is_empty() || passed_over {
            let example = call(own.iter().map(|own| shown(own, "u32".to_string())).collect());
            self.error(span.start, format!("cannot infer {missed} for '{name}': write the {written}, as in {example}"));
            return;
        }
        let mut guess = Found { decided: decided.to_vec(), operands: vec![Vec::new(); own.len()], order: Vec::new() };
        for &i in &literals {
            let Read::Value(value) = &read[i] else { continue };
            let ty = self.id_of(&value.ty);
            let ty = self.default_of(ty);
            self.lay_over(&self.own_in(g, pairs[i].param), wants[i].0, ty, None, &none, &mut guess);
        }
        let guessed = (0..own.len()).map(|p| {
            let of = match (&guess.decided[p], guess.operands[p].first()) {
                (Some(found), _) => found.clone(),
                (None, Some(&(ty, _))) => Given::Type(ty),
                (None, None) => own[p].clone(),
            };
            shown(&own[p], self.param_shown(&of))
        });
        let shown = guessed.collect();
        let example = match &read[literals[0]] {
            Read::Value(value) if matches!(value.kind, ExprKind::Const(_)) && self.written_literal_at(value.span) => {
                let ty = self.id_of(&value.ty);
                let ty = self.default_of(ty);
                format!(" ({}:{})", value.span.text(self.source).trim_matches(|c| c == '(' || c == ')'), self.show(ty))
            }
            _ => String::new(),
        };
        let call = call(shown);
        self.error(
            span.start,
            format!("cannot infer {missed} for '{name}' from untyped literals: write {call} or give a literal its type{example}"),
        );
    }

    /// Whether a function is the one that a comptime function parameter is in
    /// the check of the declaration.
    fn is_own(&self, g: usize, param: usize, id: FuncId) -> bool {
        matches!(self.generics[g].params[param].kind, Kind::Func(own) if own == id)
    }

    /// A type or a number parameter by its name, or what is given for one.
    fn param_shown(&self, given: &Given) -> String {
        match given {
            Given::Type(ty) => self.show(*ty),
            _ => self.given_shown(given),
        }
    }

    /// Why no argument gives a number parameter: only a length that is its
    /// name alone does. `written`: what to write instead, and `example` how.
    #[allow(clippy::too_many_arguments)]
    fn no_number(
        &self,
        g: usize,
        amount: &Amount,
        pairs: &[Arg],
        read: &[Read],
        wants: &[(TyId, bool)],
        written: &str,
        example: &dyn Fn(String) -> String,
    ) -> String {
        let param = Given::Number(Side::Open(amount.clone()), TyId::ERROR);
        let giving: Vec<usize> = (0..pairs.len()).filter(|&i| wants[i].1 && self.mentions(wants[i].0, Some(&param))).collect();
        // (an array literal, whose count would have said it)
        if let Some(count) = giving.iter().find_map(|&i| self.literal_count(pairs[i].written)) {
            return format!(" from an array literal: write {}", example(count.to_string()));
        }
        let write = format!("write the {written}, as in {}", example("8".to_string()));
        let name = amount.to_string();
        let number = self.own_found(g).iter().position(|own| matches!(own, Given::Number(Side::Open(own), _) if own == amount));
        let alone = |i: usize| number.is_some_and(|number| self.generics[g].params[pairs[i].param].lengths.decides(number));
        for &i in giving.iter().filter(|&&i| alone(i)) {
            let Read::Value(value) = &read[i] else { continue };
            if let Ty::Is(ty) = value.ty {
                let lengthless = match self.types().kind(ty) {
                    TyKind::Slice { .. } | TyKind::Many { .. } => true,
                    TyKind::Pointer { to, .. } => matches!(self.types().kind(*to), TyKind::Terminated { .. }),
                    _ => false,
                };
                if lengthless {
                    return format!(": a {} has no length in its type; {write}", self.show(ty));
                }
            }
        }
        if !giving.is_empty() && !giving.iter().any(|&i| alone(i)) {
            let types = giving.iter().filter_map(|&i| match &self.generics[g].f.sig.params[pairs[i].param].kind {
                ParamKind::Value { ty, .. } => Some(*ty),
                ParamKind::Type { .. } => None,
            });
            let mut uses = types.map(|ty| self.length_naming(ty, &name));
            if let Some(length) = uses.clone().find_map(|(length, _)| length) {
                let text = self.ast.expr(length).span.text(self.source);
                return format!(": [{text}] does not decide {name}, only a length that is {name} alone does; {write}");
            }
            if let Some(applied) = uses.find_map(|(_, applied)| applied) {
                return format!(": '{}' has no length that is {name} alone; write the {written}", self.type_text(applied));
            }
        }
        format!(": {write}")
    }

    // ---------------------------------------------------------- the instances

    /// The function a generic is for what a call gives for its comptime
    /// parameters, and its types as that call wrote them. None where it is
    /// none, which is said at the call, or at the function given.
    fn function_given(&mut self, g: usize, given: Vec<Option<Given>>, funcs: &[FuncArg], at: u32) -> Option<(FuncId, Rc<Signature>)> {
        let name = self.generics[g].name.clone();
        for (param, given) in given.iter().enumerate() {
            let (Kind::Type(Some(class), _), Some(Given::Type(ty))) = (&self.generics[g].params[param].kind, given) else { continue };
            let param = self.generics[g].params[param].name.clone();
            if let Some(problem) = self.class_problem(&name, &param, *class, *ty) {
                self.error(at, problem);
                return None;
            }
        }
        let given: Vec<Given> = given.into_iter().flatten().collect();
        let mut since = self.so_far();
        let signature = self.signature_given(g, given.clone())?;
        let own = self.diagnostics.split_off(since.said);
        signature.params.iter().chain([&signature.result]).for_each(|&ty| {
            self.refused_there(ty);
        });
        self.functions_fit(g, &signature, funcs)?;
        // A look asks for no instance: the call is one of a function of these
        // types
        if self.look {
            self.diagnostics.extend(own);
            let id = self.func_for(g, name, &signature);
            return Some((id, signature));
        }
        let held = given.into_iter().map(|given| match given {
            Given::Type(ty) => {
                let types = &mut self.program.types;
                let ty = types.renamed(ty);
                Given::Type(types.as_parameter(ty))
            }
            other => other,
        });
        let held = held.collect();
        let Some(i) = self.instance(g, held, at) else {
            // (what goes over a limit is said once)
            self.heard.1 += 1;
            return None;
        };
        self.instances.asks.entry(self.cx.id.0).or_default().push(i);
        if self.instances.current.is_none() {
            self.instances.called.push((i, at));
        }
        since.said = self.diagnostics.len();
        self.diagnostics.extend(own);
        self.said_in_instance(i, since);
        Some((self.instances.all[i].id, signature))
    }

    /// Whether each function given for a comptime function parameter is of
    /// the type that the parameter declares, which is said where it is
    /// written, or at the argument whose type names it.
    fn functions_fit(&mut self, g: usize, signature: &Signature, funcs: &[FuncArg]) -> Option<()> {
        for func in funcs {
            let params = &self.generics[g].params;
            let nth = params[..func.param].iter().filter(|p| matches!(p.kind, Kind::Func(_) | Kind::Number(..))).count();
            let (want, given) = (signature.comptime[nth], self.funcs[func.id.0 as usize].ty);
            if want.is_error() || self.same_signature(want, given) {
                continue;
            }
            let (callee, param) = (self.generics[g].name.clone(), self.generics[g].params[func.param].name.clone());
            match self.func_problem(&func.written, func.id, &callee, &param, want) {
                Some(problem) => self.error(func.at, problem),
                None => self.heard.1 += 1,
            }
            return None;
        }
        Some(())
    }

    /// Why a function is not what a comptime function parameter takes. None
    /// where it is, and where its own types are refused, which is said there.
    pub(super) fn func_problem(&mut self, written: &str, id: FuncId, callee: &str, param: &str, want: TyId) -> Option<String> {
        let given = self.funcs[id.0 as usize].ty;
        if want.is_error() || self.same_signature(want, given) {
            return None;
        }
        let shown = |ty: TyId| self.types().signature(ty).map(|(params, results)| self.types().show_signature(params, results));
        let func = &self.funcs[id.0 as usize];
        let refused = func.result.is_error() || func.params.contains(&TyId::ERROR);
        let (given, want) = (shown(given)?, shown(want)?);
        (!refused).then(|| format!("'{written}' is {given}, but '{callee}' needs {param}: {want}"))
    }

    /// Whether a function of one type is what a comptime function parameter
    /// of the other takes: the names of what they take and give aside, the
    /// same type, or one that differs only in how a struct it gives is
    /// written: `-> (sum: f64, n: u32)` gives what `-> Acc` does.
    pub(super) fn same_signature(&mut self, a: TyId, b: TyId) -> bool {
        if self.types().same(a, b) {
            return true;
        }
        let parts = |ty: TyId| self.types().signature(ty).map(|(params, results)| (params.clone(), results.clone()));
        let (Some((ap, ar)), Some((bp, br))) = (parts(a), parts(b)) else { return false };
        let (ar, br) = (self.result_of(&ar), self.result_of(&br));
        let types = self.types();
        ap.len() == bp.len() && ap.iter().zip(&bp).all(|(a, b)| types.same(a.ty, b.ty)) && types.same(ar, br)
    }

    /// The instance for what is given, made where there is none yet.
    fn instance(&mut self, g: usize, given: Vec<Given>, at: u32) -> Option<usize> {
        let plain: Vec<Given> = given
            .iter()
            .map(|given| match given {
                Given::Type(ty) => Given::Type(self.types().plain(*ty)),
                other => other.clone(),
            })
            .collect();
        if let Some(&known) = self.generics[g].known.get(&plain) {
            return Some(known);
        }
        // (types that name themselves may be one type and written apart)
        if plain.iter().any(|given| matches!(given, Given::Type(ty) if self.types().knotted(*ty))) {
            let alike = |a: &Given, b: &Given| match (a, b) {
                (&Given::Type(a), &Given::Type(b)) => self.types().exactly(a, b),
                _ => a == b,
            };
            let same = |&&i: &&usize| self.instances.all[i].args.iter().zip(&given).all(|(a, b)| alike(a, b));
            if let Some(&known) = self.generics[g].made.iter().find(same) {
                self.generics[g].known.insert(plain, known);
                return Some(known);
            }
        }
        if self.funcs.len() >= MAX_FUNCTIONS {
            if !std::mem::replace(&mut self.instances.full, true) {
                let name = &self.generics[g].name;
                let message = format!(
                    "the program has more than {MAX_FUNCTIONS} wasm functions, the most a wasm module has: this call of '{name}' asks for one more"
                );
                self.error(at, message);
            }
            return None;
        }
        let home = self.sources.file_at(self.generics[g].decl.span.start);
        let key = |given: &Given| match given {
            Given::Type(ty) => self.types().key(*ty, &|of| self.home(of).to_string()),
            Given::Func(id) => self.name_given(*id, home),
            number @ Given::Number(..) => self.given_shown(number),
        };
        let keys: Vec<String> = given.iter().map(key).collect();
        let key = keys.join("|");
        let name = self.generics[g].own_name();
        let from = self.instances.current;
        let depth = from.map_or(1, |from| self.instances.all[from].depth + 1);
        let chain = match from {
            None => {
                self.instances.chains.push(Chain { size: 1, key: key.len(), stopped: false });
                self.instances.chains.len() - 1
            }
            Some(from) => {
                let number = self.instances.all[from].chain;
                let chain = &self.instances.chains[number];
                if chain.stopped {
                    return None;
                }
                let endless = if depth > MAX_DEPTH {
                    Some(format!("too many nested instantiations ({MAX_DEPTH})"))
                } else if chain.size >= MAX_FROM_ONE {
                    Some(format!("too many instantiations ({MAX_FROM_ONE}) from one call"))
                } else if key.len() > MAX_KEY.max(chain.key * MAX_KEY_GROWTH) {
                    Some("type arguments grow without end".to_string())
                } else {
                    None
                };
                if let Some(endless) = endless {
                    let message = format!("{endless} while instantiating '{name}': {}", self.chain_shown(from));
                    self.instances.chains[number].stopped = true;
                    self.error(at, message);
                    return None;
                }
                self.instances.chains[number].size += 1;
                number
            }
        };
        let params = self.generics[g].params.iter().filter(|p| !matches!(p.kind, Kind::Value(..)));
        // (a function of another file is shown with its file)
        let value = |given: &Given| match given {
            Given::Func(id) => shortened(self.shown_given(*id, home), SHOWN_TYPE),
            other => self.given_shown(other),
        };
        let shown: Vec<String> = params.zip(&given).map(|(p, given)| format!("{} = {}", p.name, value(given))).collect();
        let label = format!("{name}({})", shown.join(", "));
        let mut name = instance_name(name, &key);
        let first = name.clone();
        let mut n = 1;
        while !self.generics[g].names.insert(name.clone()) {
            n += 1;
            name = format!("{}~{n}>", &first[..first.len() - 1]);
        }
        let number = self.instances.all.len();
        // (its signature is asked for by the call, which has a function by
        // then)
        let id = FuncId(self.funcs.len() as u32);
        self.funcs.push(FuncInfo {
            inline: self.generics[g].f.inline,
            instance: Some(number),
            ..FuncInfo::new(name.clone(), Vec::new(), TyId::ERROR)
        });
        self.instances.all.push(Instance {
            generic: g,
            args: given.clone(),
            id,
            label,
            name,
            from,
            depth,
            chain,
            asked: at,
            funcs: Vec::new(),
            turns: 0..0,
            data: 0..0,
            wrong: None,
        });
        self.generics[g].made.push(number);
        self.generics[g].known.insert(plain, number);
        if self.instances.queue.len() <= home {
            self.instances.queue.resize_with(home + 1, VecDeque::new);
        }
        self.instances.queue[home].push_back(number);
        let since = self.so_far();
        let signature = self.signature_given(g, given).expect("a call resolves the signature before it asks for the instance");
        self.said_in_instance(number, since);
        let info = &mut self.funcs[id.0 as usize];
        (info.params, info.result) = (signature.params.clone(), signature.result);
        self.funcs[id.0 as usize].several = self.several_results(&self.generics[g].f.sig);
        Some(number)
    }

    /// The calls that led to an instance, by where each is written.
    pub(super) fn asked_for(&self, instance: Option<usize>) -> Vec<u32> {
        let outward = std::iter::successors(instance, |&i| self.instances.all[i].from);
        outward.take(SHOWN_CALLS).map(|i| self.instances.all[i].asked).collect()
    }

    /// The call whose signature is being resolved.
    pub(super) fn call_resolved(&self) -> Option<u32> {
        self.instances.signature_of
    }

    /// Whether the body being checked is a generic's: of its declaration, or
    /// of an instance.
    pub(super) fn in_generic(&self) -> bool {
        self.look || self.instances.current.is_some()
    }

    /// An error of a literal as it is written.
    pub(super) fn literal_mistake(&mut self, at: u32, message: String) {
        self.literal_mistakes += 1;
        self.error(at, message);
    }

    /// Something that a generic needs of the types it is given and that they
    /// do not have is said once in a body.
    pub(super) fn requirement(&mut self, at: u32, message: String) {
        if self.in_generic() && self.diagnostics[self.instances.said..].iter().any(|d| d.message == message) {
            self.heard.1 += 1;
        } else {
            self.error(at, message);
        }
    }

    /// Arguments that a function of the module does not take are something
    /// that the body of a generic requires of its types and that they do not
    /// have: one error, in place of the one that each argument was given,
    /// those said since `from`. Only where each argument is something by
    /// itself: an error of its own stays as it is. `first`: what the receiver
    /// of a method call is.
    pub(super) fn not_accepted(&mut self, name: &str, first: Option<String>, args: &[ast::Arg], at: u32, from: usize) -> bool {
        let errors = |said: &[Diagnostic]| said.iter().any(|d| d.severity != Severity::Warning);
        if self.instances.alone || !errors(&self.diagnostics[from..]) {
            return false;
        }
        let own = self.diagnostics.split_off(from);
        self.instances.alone = true;
        let mut shown: Vec<String> = first.into_iter().collect();
        let wrong = self.silently(|checker| {
            let mut wrong = false;
            for value in args.iter().filter_map(|arg| arg.value) {
                let value = checker.infer(value);
                wrong |= value.is_error() || value.refused();
                shown.push(checker.show_ty(&value.ty));
            }
            wrong || errors(&checker.diagnostics[from..])
        });
        self.instances.alone = false;
        if wrong {
            self.diagnostics.extend(own);
            return false;
        }
        self.requirement(at, format!("no function '{name}' accepts ({})", shown.join(", ")));
        true
    }

    /// The instances that led to one, as a message shows the first of them.
    fn chain_shown(&self, last: usize) -> String {
        let mut chain = vec![last];
        while let Some(from) = self.instances.all[chain[chain.len() - 1]].from {
            chain.push(from);
        }
        let shown: Vec<&str> = chain.iter().rev().take(SHOWN_CHAIN).map(|&i| self.instances.all[i].label.as_str()).collect();
        format!("{} → …", shown.join(" → "))
    }

    /// What was said since of an instance's body: with the name of the
    /// instance, and not what its declaration has said of every one.
    pub(super) fn said_in_instance(&mut self, i: usize, since: SoFar) {
        let refused_for = self.refused_for(since);
        // (it is this instance's, and not that of one that called it)
        self.forget_met(since);
        if self.diagnostics.len() == since.said && refused_for.is_none() {
            return;
        }
        let instance = &self.instances.all[i];
        let g = instance.generic;
        let label = &instance.label;
        let asked = self.asked_for(Some(i));
        let said = self.diagnostics.split_off(since.said);
        let mut wrong = instance.wrong.clone();
        for mut diagnostic in said {
            match diagnostic.severity {
                // (what the declaration's check warned of is said)
                Severity::Warning => continue,
                Severity::Error if self.said_by_declaration(g, diagnostic.span.start) => continue,
                // (that of a generic type says whose it is, and so does that
                // of the signature of another instance that this one calls)
                Severity::Error if diagnostic.whole => {}
                Severity::Error => {
                    wrong.get_or_insert_with(|| Wrong::of(&diagnostic));
                    diagnostic.of(label);
                    diagnostic.required_from.clone_from(&asked);
                    diagnostic.whole = true;
                }
                // (what is not supported is so for every instance)
                Severity::Unsupported
                    if self.diagnostics.iter().any(|d| (d.span, &d.message) == (diagnostic.span, &diagnostic.message)) =>
                {
                    continue
                }
                Severity::Unsupported => {}
            }
            self.diagnostics.push(diagnostic);
        }
        self.instances.all[i].wrong = wrong.or(refused_for.filter(|_| self.generics[g].refused.first.is_none()).map(Wrong::named));
    }

    /// Whether an error of an instance is one of the declaration: said there
    /// in the same place, or in the same statement, where it may wait for
    /// the one that was.
    fn said_by_declaration(&self, g: usize, at: u32) -> bool {
        let refused = &self.generics[g].refused.places;
        if refused.is_empty() {
            return false;
        }
        let part = self.statement_part(g, at);
        refused.contains(&at) || (part.is_some() && refused.iter().any(|&said| self.statement_part(g, said) == part))
    }

    /// The innermost statement around a place, and which part of it that is
    /// in, of one with blocks: how many of them start before it. The value
    /// that a function is given with `=>` is one, and so is each parameter
    /// and what it gives.
    fn statement_part(&self, g: usize, at: u32) -> Option<(Span, usize)> {
        let around = |span: &Span| span.start <= at && at <= span.end;
        let statements = self.ast.stmts.iter().map(|stmt| stmt.span).filter(around);
        let f = self.generics[g].f;
        let value = match &f.body {
            ast::Body::Arrow(value) => Some(self.ast.expr(*value).span),
            _ => None,
        };
        let params = f.sig.params.iter().map(|param| param.span);
        let parts = || params.chain(f.sig.result.map(|ty| self.ast.ty(ty).span)).chain(value).find(around);
        let statement = statements.min_by_key(|span| span.end - span.start).or_else(parts)?;
        let within = |block: &&ast::Block| statement.start <= block.span.start && block.span.start <= at;
        Some((statement, self.ast.blocks.iter().filter(within).count()))
    }

    /// The bodies of the instances, in the order they were asked for: those
    /// that the module's bodies asked for, and then the ones those ask for.
    /// Each is checked in the module of its generic: first those of this
    /// one, and then those of each of the program so far, in the order that
    /// they were checked, until none asks for another.
    pub(super) fn check_instances(&mut self) {
        let mut files: VecDeque<usize> = self.begun.iter().map(|module| module.file).collect();
        files.push_front(self.current);
        while self.instances.queue.iter().any(|waiting| !waiting.is_empty()) {
            for &file in &files {
                while let Some(i) = self.instances.queue.get_mut(file).and_then(VecDeque::pop_front) {
                    self.check_instance(i);
                }
            }
        }
        let called = std::mem::take(&mut self.instances.called);
        let right = self.told_of_instances(called);
        self.instances.right.extend(right);
    }

    /// Once the inline functions are put in, which may be wrong in an instance
    /// that was right.
    pub(super) fn told_once_put_in(&mut self) {
        let called = std::mem::take(&mut self.instances.right);
        self.told_of_instances(called);
    }

    fn check_instance(&mut self, i: usize) {
        let instance = &self.instances.all[i];
        if self.instances.chains[instance.chain].stopped {
            return;
        }
        let (g, id, given) = (instance.generic, instance.id, instance.args.clone());
        let decl = self.generics[g].decl;
        let (turns, data, since) = (self.turns.len(), self.program.data.len(), self.so_far());
        (self.instances.current, self.instances.said) = (Some(i), since.said);
        let func = self.with_given(g, &given, |checker| {
            let func = checker.function(id, decl, None, decl.span);
            checker.settle_data();
            func
        });
        self.said_in_instance(i, since);
        self.instances.current = None;
        let mut funcs = vec![func];
        funcs.append(&mut self.nested_done);
        let (turns, data) = (turns..self.turns.len(), data..self.program.data.len());
        let instance = &mut self.instances.all[i];
        (instance.funcs, instance.turns, instance.data) = (funcs, turns, data);
    }

    // ----------------------------------------------- what another module is told

    /// A generic that is refused where it is declared is an error of each
    /// call of it in another module too, whose author may see that one alone:
    /// whatever else the call is.
    fn refused_elsewhere(&mut self, g: usize, at: u32) {
        let generic = &self.generics[g];
        let Some(wrong) = generic.refused.first.as_ref().filter(|_| !self.is_here(generic.decl.span.start)) else { return };
        let (message, place) = self.said_elsewhere(wrong);
        self.error(at, format!("{} is refused where it is declared {place}: {message}", self.generics[g].own_name()));
    }

    /// What is wrong in an instance is said in the module of its generic.
    /// Where the code of another one led there, that is told too, once, at its
    /// call: the first that is wrong in the instance it asked for, or in one
    /// that the body of that asks for, however deep. Gives the calls that led
    /// to nothing wrong so far.
    fn told_of_instances(&mut self, called: Vec<(usize, u32)>) -> Vec<(usize, u32)> {
        let mut met = HashSet::new();
        let first = |&(asked, at): &(usize, u32)| met.insert((asked, self.sources.file_at(at)));
        let called: Vec<_> = called.into_iter().filter(first).collect();
        if self.instances.all.iter().all(|instance| instance.wrong.is_none()) {
            return called;
        }
        let mut right = Vec::new();
        for (asked, at) in called {
            let (mut seen, mut todo) = (HashSet::from([asked]), VecDeque::from([asked]));
            let mut found = None;
            while let (None, Some(i)) = (found, todo.pop_front()) {
                let instance = &self.instances.all[i];
                found = instance.wrong.is_some().then_some(i);
                let asks = instance.funcs.iter().filter_map(|func| self.instances.asks.get(&func.id.0)).flatten();
                todo.extend(asks.filter(|&&next| seen.insert(next)));
            }
            let Some((i, wrong)) = found.and_then(|i| Some((i, self.instances.all[i].wrong.as_ref()?))) else {
                right.push((asked, at));
                continue;
            };
            if self.sources.file_at(wrong.at) == self.sources.file_at(at) {
                continue;
            }
            let inner = if i == asked { String::new() } else { format!(", in {}", self.instances.all[i].label) };
            let (message, place) = self.said_elsewhere(wrong);
            self.error(at, format!("{} cannot be instantiated: {message}{inner} {place}", self.instances.all[asked].label));
        }
        right
    }

    /// The functions that these come to, themselves among them, through the
    /// inline functions they take in and the instances they ask for.
    fn asked_from(&self, from: Vec<u32>) -> HashSet<u32> {
        let mut met: HashSet<u32> = from.iter().copied().collect();
        let mut todo = from;
        while let Some(id) = todo.pop() {
            let mut next = Vec::new();
            for used in &self.funcs[id as usize].takes.uses {
                if let Take::Inline(callee) = used.what {
                    next.push(callee.0);
                }
            }
            for &i in self.instances.asks.get(&id).into_iter().flatten() {
                next.push(self.instances.all[i].id.0);
            }
            for id in next {
                if !met.insert(id) {
                    continue;
                }
                todo.push(id);
                if let Some(i) = self.funcs[id as usize].instance {
                    todo.extend(self.instances.all[i].funcs.iter().skip(1).map(|nested| nested.id.0));
                }
            }
        }
        met
    }

    /// The instances take their places among the functions and the data of
    /// the program: those of a generic stand where it does, in the order of
    /// their names, so that a program is the bytes of the one with its
    /// instances written out by hand. One that nothing in the build asks for
    /// is left out, and so is an inline function that nothing takes in, which
    /// is no function of the module, with all that it alone asks for
    /// (reference 3.5). What one that tests alone ask for or take in lays out
    /// is the tests'.
    ///
    /// `written`: the functions of each file of the program. Gives of each
    /// instance after how many turns of data its own come, and which of the
    /// instances it is there.
    pub(super) fn place_instances(&mut self, written: &mut [Vec<Func>]) -> Vec<(u32, u32)> {
        // (a file that only tests import is of the tests)
        let (mut program, mut tests) = (Vec::new(), Vec::new());
        for (funcs, module) in written.iter().zip(&self.modules) {
            for func in funcs.iter().filter(|f| !f.inline || f.export.is_some()) {
                if func.of_test || module.late { &mut tests } else { &mut program }.push(func.id.0);
            }
        }
        let (program, tests) = (self.asked_from(program), self.asked_from(tests));
        let count = self.instances.all.len();
        let asked: Vec<bool> = self.instances.all.iter().map(|instance| program.contains(&instance.id.0)).collect();
        for i in (0..count).filter(|&i| !asked[i]) {
            for datum in &mut self.program.data[self.instances.all[i].data.clone()] {
                datum.late = true;
            }
        }
        for func in written.iter().flatten().filter(|func| func.inline && !program.contains(&func.id.0)) {
            self.laid_late(func);
        }
        let mut rank = vec![(0, 0); count];
        let mut files: Vec<_> = written.iter_mut().map(|funcs| (std::mem::take(funcs).into_iter(), 0)).collect();
        let mut next = 0;
        for generic in &mut self.generics {
            let mut made = std::mem::take(&mut generic.made);
            made.sort_by(|&a, &b| self.instances.all[a].name.cmp(&self.instances.all[b].name));
            let file = self.sources.file_at(generic.decl.span.start);
            let (functions, placed) = &mut files[file];
            written[file].extend(functions.by_ref().take(generic.place - *placed));
            *placed = generic.place;
            for i in made {
                rank[i] = (generic.turn, next);
                next += 1;
                let funcs = std::mem::take(&mut self.instances.all[i].funcs);
                if asked[i] || tests.contains(&self.instances.all[i].id.0) {
                    written[file].extend(funcs);
                }
            }
        }
        for (funcs, (rest, _)) in written.iter_mut().zip(files) {
            funcs.extend(rest);
            funcs.retain(|func| !func.inline || program.contains(&func.id.0) || tests.contains(&func.id.0));
        }
        rank
    }

    /// What the literals of a function's body lay out is the tests'.
    fn laid_late(&mut self, func: &Func) {
        let mut todo = Vec::new();
        hir::each_expr(&func.body, &mut |e| {
            if let ExprKind::Data(id) | ExprKind::Cell { data: id, .. } = &e.kind {
                todo.push(*id);
            }
        });
        while let Some(id) = todo.pop() {
            let datum = &mut self.program.data[id.0 as usize];
            if datum.name.is_none() && !std::mem::replace(&mut datum.late, true) {
                datum.bytes.named(&mut todo);
                datum.bytes.copied(&mut todo);
            }
        }
    }

    /// The turns of the data of the program: those of a module together, the
    /// modules in the order of their `rank`, and in one the turns as they
    /// were taken, but for those of the instances, which stand in the module
    /// of their generic where `place_instances` says.
    pub(super) fn order_data(&mut self, rank: &[usize], instances: &[(u32, u32)]) {
        let of = |turn: usize| rank[self.last_begun(|module| module.turns <= turn)];
        let mut turns: Vec<(usize, u32, u32, u32)> =
            (0..self.turns.len()).map(|turn| (of(turn), turn as u32 + 1, 0, turn as u32)).collect();
        for (instance, &(after, which)) in self.instances.all.iter().zip(instances) {
            let file = self.sources.file_at(self.generics[instance.generic].decl.span.start);
            for turn in instance.turns.clone() {
                (turns[turn].0, turns[turn].1, turns[turn].2) = (rank[file], after, which + 1);
            }
        }
        turns.sort_unstable();
        // (a datum that has had another turn since has that one)
        for (order, (.., turn)) in turns.into_iter().enumerate() {
            let id = self.turns[turn as usize].0 as usize;
            self.program.data[id].order = order as u32 + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::check::{REFUSED, UNSAID};
    use super::MAX_FUNCTIONS;
    use crate::load::{Given, Loader};

    /// `calls` calls, each of which asks for 511 instances, which is within
    /// the limit of one call.
    fn asking(calls: usize) -> String {
        let mut source = String::new();
        for level in 0..8 {
            let next = level + 1;
            source += &format!("func f{level}(comptime T: type, x: T) -> u32 => f{next}((x, 1:u8)) + f{next}((x, 1:u16))\n");
        }
        source += "func f8(comptime T: type, x: T) -> u32 => 1\n";
        for call in 0..calls {
            source += &format!("func ask{call}() -> u32 => f0({})\n", vec!["1:u32"; call + 1].join(", ").replacen("", "(", 1) + ", 1:u8)");
        }
        source
    }

    #[test]
    fn a_module_has_so_many_functions() {
        let fits = crate::compile(&asking(MAX_FUNCTIONS / 512), crate::Options::default());
        assert!(fits.diagnostics.is_empty(), "{:?}", fits.diagnostics.first());
        let over = crate::compile(&asking(MAX_FUNCTIONS / 512 + 1), crate::Options::default());
        let said: Vec<&str> = over.diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].starts_with("the program has more than 2000 wasm functions, the most a wasm module has"), "{said:?}");
    }

    /// The names of instances put them in order, so what is in them of a
    /// file is the same wherever the program lies.
    #[test]
    fn the_name_of_an_instance_has_no_folder_of_the_machine() {
        let main = "import \"../lib/ids\" (\"Id\" type One = brand u32  \"small\")\n\
                    type Id = brand u32\nfunc size(comptime T: type, p: *T) -> u32 { return sizeof(T) }\n\
                    func is(comptime f: (u8) -> bool, x: u8) -> bool => f(x)\n\
                    export func go(a: *One, b: *Id, c: *u32) -> bool => size(a) + size(b) + size(c) > 0 && is(small, 1)\n";
        let ids = "export type Id = brand u32\nexport func small(a: u8) -> bool => a < 3\n";
        for place in ["", "/home/me/some app"] {
            let files = [(format!("{place}/app/main.ents"), main), (format!("{place}/lib/ids.ents"), ids)];
            let mut loader = Loader::new(&files[0].0, false);
            while let Some(path) = loader.wanted().first().cloned() {
                let file = files.iter().find(|(of, _)| *of == path).map(|(_, text)| text.to_string());
                loader.give(&path, file.map(|text| Given { text, is: path.clone() }));
            }
            let sources = loader.finish().unwrap_or_else(|errors| panic!("{:?}", errors[0].message));
            let compiled = crate::compile_sources(&sources, crate::Options::default());
            let text = crate::wasm::wat::print(&compiled.module.expect("it builds"));
            let named = text.lines().filter_map(|line| line.trim().strip_prefix("(func $")).filter_map(|line| line.split(' ').next());
            let named: Vec<&str> = named.filter(|name| name.contains('<')).collect();
            assert_eq!(named, ["size<u32>", "size<u32~app/main.ents:Id>", "size<u32~lib/ids.ents:Id>", "is<small@ids>"]);
        }
    }

    /// Whatever the folders and files of a program are called, their names
    /// make a name of WAT, each file another.
    #[test]
    fn the_name_of_an_instance_is_one_of_wat() {
        let ids = "export type Id = brand u32\n";
        let folder = "é".repeat(super::MAX_NAME);
        let names = ["my lib/a", "a+b", "a.b", "a b", "a%20b", "q'(;|x\"", "日本", &folder];
        let imports: String = names
            .iter()
            .enumerate()
            .map(|(i, name)| format!("import \"./{}\" (\"Id\" type I{i} = brand u32)\n", name.replace('"', "\\\"")))
            .collect();
        let asked: String = (0..names.len()).map(|i| format!(" + size(b{i})")).collect();
        let params: Vec<String> = (0..names.len()).map(|i| format!("b{i}: *I{i}")).collect();
        let main = format!(
            "{imports}func size(comptime T: type, p: *T) -> u32 {{ return sizeof(T) }}\nexport func go({}) -> u32 => 0{asked}\n",
            params.join(", ")
        );
        let mut loader = Loader::new("/app/main.ents", false);
        while let Some(path) = loader.wanted().first().cloned() {
            let text = if path == "/app/main.ents" { main.clone() } else { ids.to_string() };
            loader.give(&path, Some(Given { text, is: path.clone() }));
        }
        let sources = loader.finish().unwrap_or_else(|errors| panic!("{:?}", errors[0].message));
        let compiled = crate::compile_sources(&sources, crate::Options::default());
        let text = crate::wasm::wat::print(&compiled.module.unwrap_or_else(|| panic!("{:?}", compiled.diagnostics)));
        let named = text.lines().filter_map(|line| line.trim().strip_prefix("(func $size<")?.split_once("> ")).map(|(name, _)| name);
        let named: Vec<&str> = named.collect();
        let long = format!("u32~{}", "%C3%A9".repeat(9));
        let mut found = Vec::new();
        for name in &named {
            assert!(name.chars().all(|c| c.is_ascii_graphic() && !"\"(),;[]{}".contains(c)), "{name}");
            found.push(if name.starts_with(&long) { "long" } else { name });
        }
        let written = ["%E6%97%A5%E6%9C%AC", "a%20b", "a%2520b", "a+b", "a.b", "my%20lib/a", "q%27%28%3B%7Cx%22"];
        let mut wanted: Vec<String> = written.iter().map(|name| format!("u32~{name}.ents:Id")).collect();
        wanted.insert(0, "long".to_string());
        assert_eq!(found, wanted);
    }

    /// A value in a generic, or in a call of one, that is refused with
    /// nothing said of it is told all the same, whether or not something else
    /// in the module is wrong.
    #[test]
    fn a_generic_is_never_refused_in_silence() {
        let said = |source: &str| -> Vec<(u32, String)> {
            let compiled = crate::compile(source, crate::Options::default());
            compiled.diagnostics.into_iter().map(|d| (d.span.start, d.message)).collect()
        };
        let cases = [
            ("where it is declared", "func twice(comptime T: type, x: T) -> T => x + x\n", "'+'"),
            ("in a function in it", "func outer(comptime T: type, x: T) -> T {\n  func add() -> T => x + x\n  return add()\n}\n", "'+'"),
            ("in an argument", "func same(comptime T: type, x: T) -> T => x\nfunc f() -> u32 => same(u32, true)\n", "cannot assign"),
            (
                "in a type that is found",
                "func two(comptime T: type, x: T, y: T) -> T => x\nfunc f() -> u32 => two(true, 1:u32)\n",
                "cannot infer",
            ),
            ("in an instance", "func at(comptime n: u32, p: *[4]u8) -> u8 => p[n]\nfunc f(p: *[4]u8) -> u8 => at(4, p)\n", "out of bounds"),
        ];
        for (place, source, reason) in cases {
            let own = said(source);
            assert!(matches!(&own[..], [(_, message)] if message.contains(reason)), "{place}: {own:?}");
            for beside in ["", "func beside() -> u8 => -1\n"] {
                let other = said(beside);
                UNSAID.set(Some(reason));
                let mut told = said(&format!("{source}{beside}"));
                UNSAID.set(None);
                told.retain(|(_, message)| !other.iter().any(|(_, other)| other == message));
                assert!(matches!(&told[..], [(at, message)] if message == REFUSED && *at < source.len() as u32), "{place}: {told:?}");
            }
        }
    }

    /// Where the signature of a generic writes a number, `$`: a bound, a
    /// length, what a generic type or a brand is given, in the type of each
    /// kind of parameter and in what it gives.
    const NUMBERS_WRITTEN: [&str; 12] = [
        "func @(comptime n: u32#($)) -> u32 => 0",
        "func @(comptime n: u32, comptime m: u32#($)) -> u32 => 0",
        "func @(comptime n: u32, a: u32#($)) -> u32 => 0",
        "func @(comptime n: u32, a: *[$]u8) -> u32 => 0",
        "func @(comptime n: u32, a: *Row($)) -> u32 => 0",
        "func @(comptime n: u32, a: Ix($)) -> u32 => 0",
        "func @(comptime n: u32, a: *[sizeof(Row($))]u8) -> u32 => 0",
        "func @(comptime n: u32, comptime h: (*[$]u8) -> u32) -> u32 => 0",
        "func @(comptime n: u32, comptime h: (u8) -> u32#($)) -> u32 => 0",
        "func @(comptime n: u32) -> u32#($) => 0",
        "func @(comptime n: u32) -> (a: u32#($), b: *[$]u8) { unreachable }",
        "func @(comptime n: u32, a: [$]u8) -> [$]u8 => a",
    ];

    /// And a call that is written there, of `%`: by its name and as a
    /// method, of a number and of the signature's own.
    const CALLS_WRITTEN: [&str; 7] = ["%(1)", "(1).%()", "%(n)", "n.%()", "%(n + 1)", "(n + 1).%()", "(%(1), 2).0"];

    /// A call is no constant, so no signature is given a number by one: that
    /// is said where it is written, and the signature is never asked for to
    /// find itself. The function called is the one that is declared, or
    /// another whose signature calls this one, or a third.
    #[test]
    fn a_signature_that_calls_its_function_is_refused() {
        let (mut tried, mut wrong) = (0, Vec::new());
        for place in NUMBERS_WRITTEN {
            for call in CALLS_WRITTEN {
                for through in 1..=3 {
                    let names = &["f", "g", "h"][..through];
                    let mut source = "func Row(comptime n: u32) -> type => (v: [n]u8)\n\
                        func Ix(comptime n: u32) -> type => brand u32\n"
                        .to_string();
                    for (i, name) in names.iter().enumerate() {
                        let call = call.replace('%', names[(i + 1) % through]);
                        source += &format!("{}\n", place.replace('@', name).replace('$', &call));
                    }
                    for used in ["", "export func use() -> u32 => f(3)\n", "export func use() -> u32 => (3).f()\n"] {
                        let source = format!("{source}{used}");
                        let compiled = crate::compile(&source, crate::Options::default());
                        let said: Vec<&str> = compiled.diagnostics.iter().map(|d| d.message.as_str()).collect();
                        // (or, of a parameter's type that names the parameter, that it needs its own number)
                        let told = |said: &&&str| said.contains("must be a compile-time constant") || said.contains("needs its own number");
                        if said.iter().filter(told).count() < through
                            || said.iter().any(|said| *said == REFUSED || said.contains("a mistake of the compiler's"))
                        {
                            wrong.push(format!("{said:?}\n{}", source.lines().skip(2).collect::<Vec<_>>().join("\n")));
                        }
                        tried += 1;
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{} of {tried}:\n{}", wrong.len(), wrong[..wrong.len().min(30)].join("\n"));
        assert_eq!(tried, NUMBERS_WRITTEN.len() * CALLS_WRITTEN.len() * 9);
    }

    /// The types of a parameter that depend on what the generic is given, one
    /// list for each kind of type there is: `%` is the comptime parameter, a
    /// number or a type, and `Ix(%)` a brand that is given it. Beside each
    /// is a literal of the type, where one is written with the parameter in
    /// it. A kind that is added has to say here how a type depends on a
    /// parameter through it.
    macro_rules! through {
        ($($kind:pat => $types:expr),* $(,)?) => {
            fn through() -> Vec<(&'static str, &'static str)> {
                fn _all(of: &super::TyKind) {
                    match of {
                        $($kind => {})*
                    }
                }
                let lists: Vec<&[(&'static str, &'static str)]> = vec![$(&$types),*];
                lists.concat()
            }
        };
    }

    through! {
        // (no type is written that is one of these)
        super::TyKind::Error | super::TyKind::Unsure | super::TyKind::Either(_) => [],
        super::TyKind::Lit(_) | super::TyKind::Unlaid(_) | super::TyKind::None => [],
        // (and these hold nothing)
        super::TyKind::Bool | super::TyKind::F32 | super::TyKind::F64 => [],
        // (an enum is declared by itself, and names no parameter)
        super::TyKind::Enum(_) => [],
        // (a type parameter is what decides it: `d`, below)
        super::TyKind::Param { .. } => [],
        // (a constant fits a range by its number, whatever range it is cast to)
        super::TyKind::Int { .. } => [("u32#%", "")],
        super::TyKind::Tuple(_) => [("(a: Ix(%), b: u8)", "(a: 1 as Ix(%), b: 2)"), ("(Ix(%), u8)", "(1 as Ix(%), 2)")],
        super::TyKind::Array { .. } => [("[2]Ix(%)", "[1 as Ix(%), 2 as Ix(%)]"), ("*[1]Ix(%)", "&[1 as Ix(%)]"), ("*[2][%]u8", "")],
        // (a table is indexed by a brand that is declared, `Id`)
        super::TyKind::Named { .. } => [("Ix(%)", "1 as Ix(%)"), ("Pair(%)", ""), ("*Pair(%)", ""), ("[Id]Ix(%)", "")],
        super::TyKind::Pointer { .. } => [("*Ix(%)", ""), ("*mut Ix(%)", ""), ("*(Ix(%), u8)", "&(1 as Ix(%), 2)")],
        super::TyKind::Many { .. } => [("[*]Ix(%)", "&[1 as Ix(%)]")],
        super::TyKind::Terminated { .. } => [("*[!]Ix(%)", "")],
        super::TyKind::Slice { .. } => [("[]Ix(%)", "&[1 as Ix(%), 2 as Ix(%)]"), ("[]mut Ix(%)", "")],
        super::TyKind::Optional(_) => [("?*Ix(%)", ""), ("?*[1]Ix(%)", "&[1 as Ix(%)]"), ("?[]Ix(%)", "&[1 as Ix(%)]")],
        super::TyKind::Func { .. } => [("(Ix(%)) -> u32", ""), ("(u8) -> Ix(%)", ""), ("(u8, *Pair(%)) -> u8", "")],
        super::TyKind::Rec { .. } => [("*Node(%)", "&(v: 1 as Ix(%), next: none)")],
        super::TyKind::Made { .. } => [("*Tally(%, hu)", "&(v: 1 as Ix(%))"), ("Tally(%, hu)", "(v: 1 as Ix(%))")],
    }

    /// An argument meets the type that its parameter has in the instance,
    /// whatever in that type depends on what the generic is given: a call
    /// that leaves the number or the type out is accepted where the call
    /// that writes it is, and refused where that is. Each type of `through`
    /// is the type of a parameter `a`, beside a `d` that decides: before it,
    /// after it, and as the receiver. What is given for `a` is a value of
    /// the type, and a literal of it.
    #[test]
    fn an_inferred_call_is_held_to_the_written_one() {
        // (what the parameter is declared as, what decides it, and two things to give it)
        let forms = [("comptime n: u32", "n", "*[n]u8", ["4", "5"]), ("comptime T: type", "T", "*T", ["u8", "u16"])];
        let said = |source: &str| -> Vec<String> {
            let diagnostics = crate::compile(source, crate::Options::default()).diagnostics;
            diagnostics.into_iter().filter(|d| d.severity == super::Severity::Error).map(|d| d.message).collect()
        };
        let mut tried = 0;
        for (declared, param, decides, [right, wrong]) in forms {
            for (ty, literal) in through() {
                // (a range and a length are of a number)
                if param == "T" && (ty.contains("#%") || ty.contains("[%]")) {
                    continue;
                }
                let of = |given: &str| ty.replace('%', given);
                let function = ty.starts_with('(') && ty.contains("->");
                let types = match param {
                    "n" => {
                        "func Ix(comptime n: u32) -> type => brand u32\n\
                        func Pair(comptime n: u32) -> type => (a: [n]u8, b: u8)\n\
                        func Node(comptime n: u32) -> type => (v: Ix(n), next: ?*Node(n))\n\
                        func Tally(comptime n: u32, comptime hash: (u8) -> u32) -> type => (v: Ix(n))\n"
                    }
                    _ => {
                        "func Ix(comptime T: type) -> type => brand u32\n\
                        func Pair(comptime T: type) -> type => (a: T, b: u8)\n\
                        func Node(comptime T: type) -> type => (v: Ix(T), next: ?*Node(T))\n\
                        func Tally(comptime T: type, comptime hash: (u8) -> u32) -> type => (v: Ix(T))\n"
                    }
                };
                let mut module = format!("{types}type Id = brand u32\nfunc hu(x: u8) -> u32 => x\n");
                // (a function is given by its name, and anything else is a parameter of the caller)
                let (comptime, values) = match function {
                    true => ("comptime ", String::new()),
                    false => ("", format!(", right: {}, wrong: {}", of(right), of(wrong))),
                };
                if function {
                    let (takes, gives) = ty.split_once(" -> ").expect("a function type");
                    let takes = takes[1..takes.len() - 1].split(", ").enumerate().map(|(i, ty)| format!("x{i}: {ty}"));
                    let takes = takes.collect::<Vec<_>>().join(", ");
                    for (name, given) in [("right", right), ("wrong", wrong)] {
                        module +=
                            &format!("func {name}({}) -> {} {{ unreachable }}\n", takes.replace('%', given), gives.replace('%', given));
                    }
                }
                let a = format!("{comptime}a: {}", of(param));
                module += &format!("func first({declared}, d: {decides}, {a}) -> u32 => 1\n");
                module += &format!("func last({declared}, {a}, d: {decides}) -> u32 => 1\n");
                let decider = decides.replace(param, right);
                let calls =
                    [("first", "first(d, @)", format!("first({right}, d, @)")), ("last", "last(@, d)", format!("last({right}, @, d)"))];
                let methods = [("receiver", "d.first(@)", format!("d.first({right}, @)"))];
                // (what is given: the caller's parameter, or the function, of each name, and the literals)
                let mut given = vec![("right".to_string(), true), ("wrong".to_string(), false)];
                if !literal.is_empty() {
                    given.extend([(literal.replace('%', right), true), (literal.replace('%', wrong), false)]);
                }
                for (place, inferred, written) in calls.iter().chain(methods.iter().filter(|_| !function)) {
                    for (given, fits) in &given {
                        let call = |call: &str| format!("{module}func call(d: {decider}{values}) -> u32 => {}\n", call.replace('@', given));
                        let (inferred, written) = (call(inferred), call(written));
                        let (with, without) = (said(&written), said(&inferred));
                        assert_eq!(with.is_empty(), *fits, "the table is wrong for {ty}, {place}, {given}: {with:?}\n{written}");
                        assert_eq!(without.is_empty(), *fits, "{ty} for {param}, {place}, given {given}: {without:?}\n{inferred}");
                        tried += 1;
                    }
                }
            }
        }
        assert!(tried > 300, "{tried}");
    }

    /// Types are written into the names of instances up to a length, which
    /// names reach where each names two others: two instances may have one
    /// name, and are told apart.
    #[test]
    fn two_instances_have_two_names() {
        let mut source = String::from("type T0 = (x: u8, y: u8)\n");
        let long = "x".repeat(300);
        for level in 1..14 {
            let of = level - 1;
            source += &format!("type T{level} = ({long}: *T{of}, y: *T{of})\n");
        }
        source += "func f(comptime T: type, p: *T) -> u32 => sizeof(T)\n\
            func g(a: *(x: *T13, y: u8), b: *(x: *T13, y: u64)) -> u32 => f(a) + f(b)\n";
        let compiled = crate::compile(&source, crate::Options::default());
        assert!(compiled.diagnostics.is_empty(), "{:?}", compiled.diagnostics.first());
        let module = compiled.module.expect("it is accepted");
        let names: Vec<&str> = module.funcs.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names.len(), 3, "{names:?}");
        assert!(names[0] != names[1] && names[1] == format!("{}~2>", &names[0][..names[0].len() - 1]), "{names:?}");
    }

    /// The name of an application in an error has a `_` for a number that
    /// is long and written nowhere, with what it depends on, as the rest of
    /// the message has: the marks that stand for it until then are in no
    /// message.
    #[test]
    fn a_number_in_the_name_of_an_application_is_shown() {
        let mut source = String::new();
        for level in 0..20 {
            let next = level + 1;
            source +=
                &format!("func T{level}(comptime k: u32) -> type => (x: *T{next}((k + 1) * (k + 1)), y: *T{next}((k + 1) * (k + 1)))\n");
        }
        source += "func T20(comptime k: u32) -> type => (z: u32#(k + 1))\nfunc f(comptime n: u32, p: *T8(n)) -> u32 => 1\n";
        let compiled = crate::compile(&source, crate::Options::default());
        let said: Vec<&str> = compiled.diagnostics.iter().map(|d| d.message.as_str()).collect();
        assert!(!said.is_empty(), "the squares do not fit a u32");
        for message in &said {
            assert!(!message.contains(|c: char| c.is_control()), "{message:?}");
        }
        assert!(said[0].ends_with(", in T13(_) (_ depends on n)"), "{said:?}");
    }
}
