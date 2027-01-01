//! Generic types (reference 8.5): `func Vec(comptime T: type) -> type => ...`
//! and what it is applied to, `Vec(u32)`.
//!
//! An application is the body resolved with what it is given in scope, under
//! the name it is written with. It is made once for each list of arguments,
//! and what is wrong in its body is said where it is first used.
//!
//! A body may apply other generic types, each of which has a body too, and
//! come back to where it began. So none is resolved inside another
//! (`Checker::make_application`): where a body names one that is not made yet, what was
//! found of the body is dropped, that one is made, and the body is resolved
//! again. An application that is named inside itself is behind an address
//! there, where a stand-in is it until it is made (`Types::rec`), or it is a
//! value inside itself, and no type.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};

use super::amount::{Side, Unknown};
use super::check::{Checker, Symbol, TypeSource, TypeState};
use super::generics::{joined_class, Given, GivenName};
use super::hir::{Builtin, Expr, FuncId};
use super::numbers::ForNumber;
use super::types::{BrandArg, Class, Itself, TyId, TyKind, MAX_PARTS};
use super::values::{need_between, Need};
use crate::diag::{Diagnostic, Severity};
use crate::span::Span;
use crate::syntax::ast::{self, ExprId, ParamKind, TypeArg, TypeKind};

/// How many applications may be inside one another, and how many characters
/// the name of one may have, with the names of its arguments.
const MAX_APPLIED: u32 = 1000;
const MAX_SHOWN: usize = 1 << 20;
/// How many of the uses that led to an application an error in it names
const SHOWN_USES: usize = 4;

/// A generic type of the module.
pub(super) struct TypeFunc<'a> {
    f: &'a ast::TypeFuncDecl,
    at: u32,
    params: Vec<TypeParam>,
    /// Nothing is wrong with its declaration, as far as is known: of one that
    /// is refused nothing more is said
    valid: bool,
    /// The names in its body were looked at
    named: bool,
    /// What the type needs each argument for
    needs: Vec<Need>,
    /// Its comptime parameters, each after those that its type names
    order: Vec<usize>,
    /// Which of them the type of each names: what it is resolved with
    names: Vec<Vec<usize>>,
}

/// Where the type written for a parameter has a length that is the name
/// alone of a number parameter: only such a length decides the number
/// (reference 8.7). `[n + 0]u8` is the type that `[n]u8` is, so nothing of the
/// type says which it was written as: this is read from what is written, and
/// kept by the place of each part in the type, as `lay_over` comes to it.
#[derive(Default)]
pub(super) struct Lengths {
    /// The number parameter that the length of this array names
    pub alone: Option<usize>,
    /// What this is of, each by its place: an element or what an address
    /// is of at 0, a field at its own, what a function takes and then what
    /// it gives
    parts: Vec<(usize, Lengths)>,
}

impl Lengths {
    pub fn part(&self, at: usize) -> Option<&Lengths> {
        self.parts.iter().find(|(place, _)| *place == at).map(|(_, part)| part)
    }

    /// Whether a length in it is that number parameter.
    pub fn decides(&self, number: usize) -> bool {
        self.alone == Some(number) || self.parts.iter().any(|(_, part)| part.decides(number))
    }
}

/// The application of a generic type whose body a type is written in: the
/// arguments as they are written, and what is around them in turn.
struct Inside<'e> {
    of: usize,
    args: &'e [TypeArg],
    around: Option<&'e Inside<'e>>,
}

/// The applications of generic types that a walk over what is written has
/// looked into: each with the type it is and its arguments as they are
/// written first.
type Applications = RefCell<Vec<(usize, TyId, Vec<TypeArg>)>>;

/// What a parameter of a generic type is given.
#[derive(Clone, Copy)]
enum TypeParam {
    Type(Option<Class>),
    /// A function of the type that is written
    Func(ast::TypeId),
    /// A number of the type that is written
    Number(ast::TypeId),
    /// Nothing that a generic type takes
    Other,
}

/// An argument of an application.
#[derive(Clone, Copy)]
pub(super) enum Written {
    Type(ast::TypeId),
    /// An expression that reads as a type: `Vec(u32)` in `Vec(Vec(u32))(p, 0, 4)`
    As(ExprId),
    Value(ExprId),
}

/// A generic type with what it was given.
struct Application {
    of: usize,
    args: Vec<Given>,
    /// `Vec(u32)`
    shown: String,
    state: State,
    /// The one whose body first asked for it, and where it is written there
    from: Option<usize>,
    asked: u32,
    /// The instance whose check first asked for it, where no application did
    instance: Option<usize>,
    /// How deep it is in the one that is written
    depth: u32,
    /// Those that it was seen to need, for more than an address of one
    named: Vec<(usize, Need)>,
    /// What stands in for it inside itself
    rec: Option<TyId>,
    /// What is wrong in its body, which is said once, where it is first used
    said: Vec<Diagnostic>,
    told: bool,
}

#[derive(Clone, Copy)]
enum State {
    Pending,
    Busy,
    Done(TyId),
}

/// The body that is being resolved.
struct Attempt {
    app: usize,
    /// What the application is asked for
    need: Need,
    /// The applications it names that are not made yet, and what it needs
    /// each for
    missing: Vec<(usize, Need)>,
    /// One that it names is refused: nothing more of it is looked at
    failed: bool,
}

/// What is asked once every type of the module is known.
struct Late {
    at: u32,
    /// The application in whose body it is
    within: Option<usize>,
    what: LateCheck,
}

enum LateCheck {
    /// Whether a type is of the class that a parameter declares
    Class { callee: String, param: String, class: Class, ty: TyId },
    /// Whether a function has the type that a parameter declares
    Func { callee: String, param: String, want: TyId, given: FuncId },
}

/// What an argument is for its parameter.
enum Asked {
    Fits,
    Wrong(String),
    /// Something of it is not resolved yet
    Later,
}

#[derive(Default)]
pub(super) struct Applied<'a> {
    all: Vec<Application>,
    known: HashMap<(usize, Vec<Given>), usize>,
    attempt: Option<Attempt>,
    /// The applications whose errors were said, in the order they were
    told: Vec<usize>,
    late: Vec<Late>,
    /// The types of the module are being resolved
    pub typing: bool,
    /// The functions of the module whose signature is not resolved yet, and
    /// whether each is being resolved
    pub unsigned: HashMap<FuncId, (&'a ast::FuncDecl, bool)>,
    /// What is wrong with the types that the module declares, each by where
    /// its declaration is
    pub said_by_type: Vec<(u32, Diagnostic)>,
    /// What is being resolved because something asked for it (`under_way`)
    resolving: Vec<Work>,
    /// For each generic type any number at all: what it is given for a
    /// parameter inside itself, where that is computed from what it was given
    /// (`given_inside`)
    any: Unknown<usize>,
    /// How many looks are being made whose errors may be dropped, as what
    /// they are of is come to again
    quiet: u32,
    /// The errors of declarations, which are said once, that were found in one
    declared: Vec<Diagnostic>,
}

/// What is resolved where it is asked for, and so may be asked for by itself.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Work {
    /// The type that a parameter of a generic type declares
    Param(usize, usize),
    /// The types that a generic function declares, whatever it is given: those
    /// of its comptime parameters, and its signature
    Generic(usize),
}

/// Why a type cannot be made at all.
enum Over {
    Deep,
    Large,
}

/// A name in a type as it is written.
pub(super) enum Used<'a> {
    Type(&'a ast::Name),
    Applied(&'a ast::Name, &'a [TypeArg], Span),
    Value(&'a ast::Name),
}

impl Used<'_> {
    fn name(&self) -> &str {
        match self {
            Used::Type(name) | Used::Applied(name, ..) | Used::Value(name) => &name.text,
        }
    }
}

/// A part of a constant that names something.
enum Part<'a> {
    Name(&'a ast::Name),
    TypeName(&'a ast::Name),
    Type(ast::TypeId),
}

/// What a type is once names, parentheses and applications are followed.
pub(super) enum Lead {
    Known(TyId),
    Written(ast::TypeId),
    /// A name that names no type, or itself alone
    Nothing,
}

impl<'a> TypeFunc<'a> {
    fn name(&self) -> &'a str {
        &self.f.name.text
    }

    /// Where it is declared.
    pub(super) fn declared_at(&self) -> u32 {
        self.at
    }

    fn param_name(&self, i: usize) -> &'a str {
        match &self.f.params[i].kind {
            ParamKind::Type { name, .. } | ParamKind::Value { name: Some(name), .. } => &name.text,
            ParamKind::Value { name: None, .. } => "",
        }
    }

    fn param_named(&self, name: &str) -> Option<usize> {
        (0..self.params.len()).find(|&i| self.param_name(i) == name)
    }

    fn has_param(&self, name: &str) -> bool {
        (0..self.params.len()).any(|i| self.param_name(i) == name)
    }

    /// How it is applied, for a message: `Pair(A, B)`
    fn form(&self) -> String {
        let params: Vec<&str> = (0..self.params.len()).map(|i| self.param_name(i)).collect();
        format!("{}({})", self.name(), params.join(", "))
    }
}

impl Written {
    fn span(self, ast: &ast::Ast) -> Span {
        match self {
            Written::Type(ty) => ast.ty(ty).span,
            Written::As(e) | Written::Value(e) => ast.expr(e).span,
        }
    }
}

impl<'a> Checker<'a> {
    // ------------------------------------------------------- the declarations

    /// A generic type among the names of the module, where its name is not
    /// taken: whether it is.
    pub(super) fn type_func_named(&mut self, f: &'a ast::TypeFuncDecl, at: u32) -> bool {
        let number = self.type_funcs.len();
        let is_new = self.declare(&f.name, Symbol::TypeFunc(number), f.name.span.start).is_none();
        if is_new {
            let needs = vec![Need::Behind; f.params.len()];
            let (order, names) = (self.in_type_order(&f.params), self.named_by_params(&f.params));
            let generic = TypeFunc { f, at, params: Vec::new(), valid: true, named: false, needs, order, names };
            self.type_funcs.push(generic);
        }
        is_new
    }

    /// What is wrong with the declarations of the generic types, once every
    /// type of the module has its name: their parameters, and whether
    /// applying one comes to an end.
    /// `first`: those of the modules before it are up to that one.
    pub(super) fn type_funcs_declared(&mut self, first: usize) {
        for id in first..self.type_funcs.len() {
            self.type_func_declared(id);
        }
        self.growing_types(first);
        self.params_needed(first);
    }

    fn type_func_declared(&mut self, id: usize) {
        let (f, at) = (self.type_funcs[id].f, self.type_funcs[id].at);
        let said = self.diagnostics.len();
        let lower = |name: &ast::Name| !name.text.starts_with(|c: char| c.is_ascii_uppercase());
        let mut taken = true;
        let params: Vec<TypeParam> = f
            .params
            .iter()
            .map(|param| {
                let (kind, takes) = match &param.kind {
                    ParamKind::Type { name, classes } => (TypeParam::Type(joined_class(name, classes).0), param.comptime && !lower(name)),
                    ParamKind::Value { name, ty } => {
                        let named = name.as_ref().filter(|_| param.comptime);
                        if named.is_some_and(lower) && self.leads_to_func(*ty) {
                            (TypeParam::Func(*ty), true)
                        } else {
                            let is_number = named.is_some() && self.leads_to_int(*ty);
                            (if is_number { TypeParam::Number(*ty) } else { TypeParam::Other }, is_number)
                        }
                    }
                };
                taken &= takes;
                kind
            })
            .collect();
        if !taken || params.iter().all(|kind| matches!(kind, TypeParam::Func(_))) {
            self.error(
                at,
                format!("generic type '{}' takes comptime type, integer and function parameters only, as (comptime n: u32, comptime T: type, comptime hash: (T) -> u32)", f.name.text),
            );
        } else {
            let named_twice = super::numbers::named_twice(&f.params);
            let mut ordered = vec![false; f.params.len()];
            self.type_funcs[id].order.iter().for_each(|&i| ordered[i] = true);
            // (the names before each)
            let mut met = HashSet::new();
            for (i, (param, kind)) in f.params.iter().zip(&params).enumerate() {
                let (ParamKind::Type { name, .. } | ParamKind::Value { name: Some(name), .. }) = &param.kind else { continue };
                let twice = !met.insert(name.text.as_str());
                let at = param.span.start;
                match (&param.kind, kind) {
                    (ParamKind::Type { classes, .. }, _) => {
                        if let (_, Some(problem)) = joined_class(name, classes) {
                            self.error(classes[0].span.start, problem);
                        } else if twice {
                            self.error(at, format!("type parameter '{}' is declared twice", name.text));
                        } else if let Some(problem) = self.param_name_taken(name) {
                            self.error(at, problem);
                        }
                    }
                    (_, TypeParam::Number(_)) => {
                        if let Some(problem) = self.number_param_problem(param, &named_twice, ordered[i]) {
                            self.error(at, problem);
                        }
                    }
                    _ if twice => self.error(at, format!("parameter '{}' is declared twice", name.text)),
                    _ => {}
                }
            }
            let mut used = Vec::new();
            self.names_used(f.body, &mut used);
            let own = |name: &str| {
                f.params.iter().any(
                    |p| matches!(&p.kind, ParamKind::Type { name: own, .. } | ParamKind::Value { name: Some(own), .. } if own.text == name),
                )
            };
            let applied = used.iter().find_map(|used| match used {
                Used::Applied(name, _, span) if own(&name.text) => Some(span.start),
                _ => None,
            });
            if let Some(at) = applied {
                self.error(at, "a type parameter cannot be applied");
            }
        }
        let wrong = self.errors_since(said);
        let generic = &mut self.type_funcs[id];
        (generic.params, generic.valid) = (params, !wrong);
    }

    /// The generic types that apply themselves, through others too, to a type
    /// that their parameters are a part of. A type has no conditions, so each
    /// would be another at every level, without end. Said once for each round.
    fn growing_types(&mut self, first: usize) {
        // What each applies, and where a type its parameters are part of is
        // given: (which, that it grows, where)
        let count = self.type_funcs.len();
        let mut applies: Vec<Vec<(usize, bool, Span)>> = vec![Vec::new(); first];
        for generic in &self.type_funcs[first..] {
            let mut used = Vec::new();
            if generic.valid {
                self.names_used(generic.f.body, &mut used);
            }
            let applied = used.iter().filter_map(|used| {
                let Used::Applied(name, args, span) = used else { return None };
                let Some(Symbol::TypeFunc(id)) = self.module_symbol(*name) else { return None };
                let grows = args.iter().any(|arg| {
                    let TypeArg::Type(ty) = arg else { return false };
                    let mut inside = Vec::new();
                    self.names_used(*ty, &mut inside);
                    let part = |used: &Used| matches!(used, Used::Type(name) if generic.has_param(&name.text));
                    !matches!(self.ast.ty(*ty).kind, TypeKind::Named(_)) && inside.iter().any(part)
                });
                Some((id, grows, *span))
            });
            applies.push(applied.collect());
        }
        // (those from which every way comes to an end are on no round)
        let mut open: Vec<usize> = applies.iter().map(Vec::len).collect();
        let mut users = vec![Vec::new(); count];
        for (id, applied) in applies.iter().enumerate() {
            for (other, ..) in applied {
                users[*other].push(id);
            }
        }
        let mut ended: Vec<usize> = (0..count).filter(|&id| open[id] == 0).collect();
        while let Some(id) = ended.pop() {
            for &user in &users[id] {
                open[user] -= 1;
                if open[user] == 0 {
                    ended.push(user);
                }
            }
        }
        if !(0..count).any(|id| open[id] > 0 && applies[id].iter().any(|&(other, grows, _)| grows && open[other] > 0)) {
            return;
        }
        for id in (0..count).filter(|&id| open[id] > 0) {
            if !self.type_funcs[id].valid {
                continue;
            }
            // The way back to it, the first in the order written
            let (mut met, mut way) = (HashSet::new(), vec![(id, 0)]);
            while let Some(&mut (at, ref mut next)) = way.last_mut() {
                let Some(&(other, ..)) = applies[at].get(*next) else {
                    way.pop();
                    continue;
                };
                *next += 1;
                if other == id {
                    break;
                }
                if met.insert(other) {
                    way.push((other, 0));
                }
            }
            let round: Vec<usize> = way.into_iter().map(|(id, _)| id).collect();
            let growing =
                round.iter().find_map(|&member| applies[member].iter().find(|&&(other, grows, _)| grows && round.contains(&other)));
            let Some(&(.., span)) = growing else { continue };
            let (name, written) = (self.type_funcs[id].name(), self.type_text(span));
            self.error(
                span.start,
                format!("generic type '{name}' refers to itself with a type argument that grows, {written}: applying it would never end"),
            );
            for member in round {
                self.type_funcs[member].valid = false;
            }
        }
    }

    /// Finds what each generic type needs its parameters for: a value of the
    /// argument where one is written in a field, or given to another that
    /// needs one.
    fn params_needed(&mut self, first: usize) {
        let count = self.type_funcs.len();
        let written = |checker: &Self, id: usize| {
            let (mut names, mut applied) = (Vec::new(), Vec::new());
            checker.type_names_written(checker.type_funcs[id].f.body, Need::Whole, &mut names, &mut applied);
            (names, applied)
        };
        let mut users = vec![Vec::new(); count];
        for id in first..count {
            for (other, _) in written(self, id).1 {
                users[other].push(id);
            }
        }
        let mut todo: VecDeque<usize> = (first..count).collect();
        let mut waits = vec![true; count];
        while let Some(id) = todo.pop_front() {
            waits[id] = false;
            let (names, _) = written(self, id);
            let mut more = false;
            let generic = &mut self.type_funcs[id];
            for (name, need) in names {
                for i in 0..generic.needs.len() {
                    if generic.param_name(i) == name.text && need > generic.needs[i] {
                        generic.needs[i] = need;
                        more = true;
                    }
                }
            }
            for &user in users[id].iter().filter(|_| more) {
                if !std::mem::replace(&mut waits[user], true) {
                    todo.push_back(user);
                }
            }
        }
    }

    /// The number of a generic type of the module, where nothing is wrong
    /// with its declaration.
    pub(super) fn type_func_of(&self, name: &ast::Name) -> Option<usize> {
        match self.module_symbol(name) {
            Some(Symbol::TypeFunc(id)) if self.type_funcs[id].valid => Some(id),
            _ => None,
        }
    }

    pub(super) fn need_of_param(&self, id: usize, param: usize) -> Need {
        self.type_funcs[id].needs.get(param).copied().unwrap_or(Need::Behind)
    }

    /// The types that a generic type writes: its body, and those of its
    /// function parameters.
    pub(super) fn types_written_in(&self, id: usize) -> impl Iterator<Item = (ast::TypeId, Need)> + '_ {
        let generic = &self.type_funcs[id];
        let funcs =
            generic.params.iter().filter_map(|param| if let TypeParam::Func(ty) = param { Some((*ty, Need::Behind)) } else { None });
        std::iter::once((generic.f.body, Need::Whole)).chain(funcs)
    }

    /// The names a written type holds, in the order written.
    fn names_used(&self, ty: ast::TypeId, out: &mut Vec<Used<'a>>) {
        let ast = self.ast;
        let written = ast.ty(ty);
        match &written.kind {
            TypeKind::Prim { bound, .. } => match bound {
                Some(ast::Bound::Name(name)) => out.push(Used::Value(name)),
                Some(ast::Bound::Number(e) | ast::Bound::Expr(e)) => self.names_in_value(*e, out),
                None => {}
            },
            TypeKind::Named(name) => out.push(Used::Type(name)),
            TypeKind::Apply { name, args } => {
                out.push(Used::Applied(name, args, written.span));
                for arg in args {
                    match arg {
                        TypeArg::Type(ty) => self.names_used(*ty, out),
                        TypeArg::Value(e) => self.names_in_value(*e, out),
                    }
                }
            }
            TypeKind::Optional(of) | TypeKind::Slice { of, .. } => self.names_used(*of, out),
            TypeKind::Pointer { to, .. } | TypeKind::ManyPointer { to, .. } => self.names_used(*to, out),
            TypeKind::Array { len, of, .. } => {
                if let ast::ArrayLen::Expr(len) = len {
                    self.names_in_value(*len, out);
                }
                self.names_used(*of, out);
            }
            TypeKind::Composite(fields) => fields.iter().for_each(|field| self.names_used(field.ty, out)),
            TypeKind::Func { param, result } => {
                self.names_used(*param, out);
                self.names_used(*result, out);
            }
        }
    }

    /// Where a written type has a length that is the name alone of a number
    /// parameter of the signature it is in (`Lengths`). `pattern` is the type
    /// it is there, and `numbers` says which parameter a name is.
    pub(super) fn lengths_alone(&self, numbers: &dyn Fn(&str) -> Option<usize>, ty: ast::TypeId, pattern: TyId) -> Lengths {
        self.lengths_in(numbers, ty, None, pattern, &Applications::default())
    }

    /// The same of a type that is written in the body of a generic type,
    /// `inside` an application of it: a name there is what the application
    /// gives for it, as that is written where the application is.
    fn lengths_in(
        &self,
        numbers: &dyn Fn(&str) -> Option<usize>,
        ty: ast::TypeId,
        inside: Option<&Inside>,
        pattern: TyId,
        seen: &Applications,
    ) -> Lengths {
        let (ast, types) = (self.ast, self.types());
        let written = &ast.ty(ty).kind;
        // What is the type of something else written: the same place
        match written {
            TypeKind::Named(name) => {
                let given = inside.and_then(|inside| Some((inside, self.type_funcs[inside.of].param_named(&name.text)?)));
                return match given.map(|(inside, param)| (inside, &inside.args[param])) {
                    Some((inside, TypeArg::Type(arg))) => self.lengths_in(numbers, *arg, inside.around, pattern, seen),
                    // (a type that is declared names no parameter)
                    _ => Lengths::default(),
                };
            }
            TypeKind::Apply { name, args } => {
                let applied = self.type_func_of(name).filter(|&id| self.type_funcs[id].params.len() == args.len());
                // (one that is applied inside itself to what it was given has
                // the same lengths where it is come to first. Given its
                // arguments in another order it is another type, with its own,
                // `Link(B, A)` in `Link(A, B)`: each such is looked into once)
                let first: Vec<TypeArg> = args.iter().map(|arg| self.written_first(arg, inside).clone()).collect();
                let again = |id: usize| {
                    let same = |before: &[TypeArg]| before.iter().zip(&first).all(|(a, b)| self.same_written(a, b));
                    std::iter::successors(inside, |inside| inside.around).any(|inside| inside.of == id)
                        && seen.borrow().iter().any(|(of, at, before)| *of == id && *at == pattern && same(before))
                };
                return match applied.filter(|&id| !again(id)) {
                    Some(id) => {
                        seen.borrow_mut().push((id, pattern, first));
                        let inside = Inside { of: id, args, around: inside };
                        self.lengths_in(numbers, self.type_funcs[id].f.body, Some(&inside), pattern, seen)
                    }
                    None => Lengths::default(),
                };
            }
            TypeKind::Composite(fields) => {
                if let [one] = fields.as_slice() {
                    if one.name.is_none() {
                        return self.lengths_in(numbers, one.ty, inside, pattern, seen);
                    }
                }
            }
            _ => {}
        }
        let mut found = Lengths::default();
        let mut part = |at: usize, ty: ast::TypeId, pattern: TyId| {
            let part = self.lengths_in(numbers, ty, inside, pattern, seen);
            if part.alone.is_some() || !part.parts.is_empty() {
                found.parts.push((at, part));
            }
        };
        let mut alone = None;
        match (written, types.kind(pattern)) {
            (TypeKind::Optional(of), TyKind::Optional(held)) => part(0, *of, *held),
            (TypeKind::Pointer { to, .. }, TyKind::Pointer { to: held, .. })
            | (TypeKind::ManyPointer { to, .. }, TyKind::Many { to: held, .. })
            | (TypeKind::Slice { of: to, .. }, TyKind::Slice { of: held, .. }) => part(0, *to, *held),
            // (`*[!]T`)
            (TypeKind::Pointer { to, .. }, TyKind::Terminated { elem }) => {
                if let TypeKind::Array { of, .. } = &ast.ty(*to).kind {
                    part(0, *of, *elem);
                }
            }
            (TypeKind::Array { len, of, .. }, TyKind::Array { elem, .. }) => {
                if let ast::ArrayLen::Expr(len) = len {
                    alone = self.length_alone(numbers, *len, inside);
                }
                part(0, *of, *elem);
            }
            (TypeKind::Composite(fields), TyKind::Tuple(held)) if fields.len() == held.len() => {
                fields.iter().zip(held.iter()).enumerate().for_each(|(at, (field, held))| part(at, field.ty, held.ty));
            }
            // (what it takes, then what it gives: `func_type`)
            (TypeKind::Func { param, result }, TyKind::Func { params, results }) => {
                for (first, written, held) in [(0, param, params), (params.len(), result, results)] {
                    let parts: Vec<ast::TypeId> = match &ast.ty(*written).kind {
                        TypeKind::Composite(fields) => fields.iter().map(|field| field.ty).collect(),
                        _ => vec![*written],
                    };
                    if parts.len() == held.len() {
                        parts.iter().zip(held.iter()).enumerate().for_each(|(at, (part_of, held))| part(first + at, *part_of, held.ty));
                    }
                }
            }
            _ => {}
        }
        found.alone = alone;
        found
    }

    /// An argument as it is written where it is written first: the name alone
    /// of a parameter of the generic type it is written in is what that one
    /// was given.
    fn written_first<'e>(&self, mut arg: &'e TypeArg, mut inside: Option<&'e Inside<'e>>) -> &'e TypeArg {
        while let Some(around) = inside {
            let name = match arg {
                TypeArg::Type(ty) => match &self.ast.ty(*ty).kind {
                    TypeKind::Named(name) => name,
                    _ => break,
                },
                TypeArg::Value(e) => match super::check::ungrouped(self.ast, *e) {
                    ast::ExprKind::Ident(name) => name,
                    _ => break,
                },
            };
            let Some(param) = self.type_funcs[around.of].param_named(&name.text) else { break };
            (arg, inside) = (&around.args[param], around.around);
        }
        arg
    }

    /// Whether two arguments are one that is written.
    fn same_written(&self, a: &TypeArg, b: &TypeArg) -> bool {
        match (a, b) {
            (TypeArg::Type(a), TypeArg::Type(b)) => a == b,
            (TypeArg::Value(a), TypeArg::Value(b)) => a == b,
            _ => false,
        }
    }

    /// The number parameter of the signature that a length is the name of,
    /// by itself: in the body of a generic type its own parameter, which is
    /// the signature's where the application is given that one's name alone.
    /// The value of `n + 0` is that of `n`, but it is no name.
    fn length_alone(&self, numbers: &dyn Fn(&str) -> Option<usize>, mut len: ExprId, mut inside: Option<&Inside>) -> Option<usize> {
        loop {
            let ast::ExprKind::Ident(name) = super::check::ungrouped(self.ast, len) else { return None };
            let Some(applied) = inside else { return numbers(&name.text) };
            let TypeArg::Value(given) = &applied.args[self.type_funcs[applied.of].param_named(&name.text)?] else { return None };
            (len, inside) = (*given, applied.around);
        }
    }

    /// Which of some parameters the type written for each names, among the
    /// comptime ones: what it is resolved with. Each type is read once.
    pub(super) fn named_by_params(&self, params: &'a [ast::Param]) -> Vec<Vec<usize>> {
        let comptime = params.iter().enumerate().filter(|(_, param)| param.comptime);
        let mut index: HashMap<&str, usize> = HashMap::new();
        for (i, param) in comptime {
            index.entry(super::numbers::param_name(param)).or_insert(i);
        }
        let named = |param: &ast::Param| {
            let ParamKind::Value { ty, .. } = &param.kind else { return Vec::new() };
            let mut used = Vec::new();
            self.names_used(*ty, &mut used);
            let mut named: Vec<usize> = used.iter().filter_map(|used| index.get(used.name()).copied()).collect();
            named.sort_unstable();
            named.dedup();
            named
        };
        params.iter().map(named).collect()
    }

    /// Whether a written type names something, and whether a length, a bound
    /// or an argument does.
    pub(super) fn type_names(&self, ty: ast::TypeId, name: &str) -> bool {
        let mut used = Vec::new();
        self.names_used(ty, &mut used);
        used.iter().any(|used| used.name() == name)
    }

    pub(super) fn value_names(&self, e: ExprId, name: &str) -> bool {
        let mut used = Vec::new();
        self.names_in_value(e, &mut used);
        used.iter().any(|used| used.name() == name)
    }

    /// The names in a length, a bound or an argument.
    pub(super) fn names_in_value(&self, e: ExprId, out: &mut Vec<Used<'a>>) {
        self.parts_of_constant(e, &mut |part| match part {
            Part::Name(name) => out.push(Used::Value(name)),
            Part::TypeName(name) => out.push(Used::Type(name)),
            Part::Type(ty) => self.names_used(ty, out),
        });
    }

    /// The types that a length or a bound asks for the size of.
    pub(super) fn sizes_in(&self, e: ExprId, out: &mut Vec<(ast::TypeId, Need)>) {
        self.parts_of_constant(e, &mut |part| {
            if let Part::Type(ty) = part {
                out.push((ty, Need::Size));
            }
        });
    }

    /// The names and the types that a constant is written with, in order.
    fn parts_of_constant(&self, e: ExprId, found: &mut dyn FnMut(Part<'a>)) {
        use ast::ExprKind::*;
        let ast = self.ast;
        let args_of = |args: &'a [ast::Arg], found: &mut dyn FnMut(Part<'a>)| {
            for arg in args {
                if let Some(value) = arg.value {
                    self.parts_of_constant(value, found);
                } else if let Some(name) = &arg.name {
                    // (`x:` is `x: x`)
                    found(Part::Name(name));
                }
            }
        };
        match &ast.expr(e).kind {
            Ident(name) => found(Part::Name(name)),
            TypeName(name) => found(Part::TypeName(name)),
            Paren(a) | Unary { operand: a, .. } | Field { expr: a, .. } | TupleIndex { expr: a, .. } | Deref(a) | Pun { expr: a, .. } => {
                self.parts_of_constant(*a, found)
            }
            Cast { expr, ty, .. } | Annotation { expr, ty } => {
                self.parts_of_constant(*expr, found);
                found(Part::Type(*ty));
            }
            Sizeof(ty) | Type(ty) => found(Part::Type(*ty)),
            Binary { lhs: a, rhs: b, .. } | Index { expr: a, index: b } | Repeat { value: a, count: b } => {
                self.parts_of_constant(*a, found);
                self.parts_of_constant(*b, found);
            }
            Call { callee, args } => {
                // (a builtin's name is no name of the program's)
                if !matches!(&ast.expr(*callee).kind, Ident(name) if Builtin::named(&name.text).is_some()) {
                    self.parts_of_constant(*callee, found);
                }
                args_of(args, found);
            }
            Tuple(args) => args_of(args, found),
            Array(elements) => elements.iter().for_each(|&element| self.parts_of_constant(element, found)),
            Range { expr, from, to } => {
                [Some(*expr), *from, *to].into_iter().flatten().for_each(|part| self.parts_of_constant(part, found))
            }
            // (no constant has statements)
            If { .. } => {}
            Int { .. } | Float(_) | Str(_) | Codepoint(_) | Bool(_) | None | Unit => {}
        }
    }

    /// Follows the names, the parentheses and the applications that a type is
    /// written with, as far as declarations go: also of a type that is not
    /// resolved yet.
    pub(super) fn led_by(&self, ty: ast::TypeId) -> Lead {
        // (an argument is written where its generic type is applied, whose
        // own parameters are what that one was applied to)
        type Scope<'n> = (HashMap<&'n str, ast::TypeId>, Option<usize>);
        let mut scopes: Vec<Scope> = Vec::new();
        let (mut ty, mut scope) = (ty, None);
        let mut met = HashSet::new();
        loop {
            if !met.insert((ty, scope)) || scopes.len() > MAX_APPLIED as usize {
                return Lead::Nothing;
            }
            match &self.ast.ty(ty).kind {
                TypeKind::Composite(fields) if fields.len() == 1 && fields[0].name.is_none() => ty = fields[0].ty,
                TypeKind::Named(name) => {
                    let bound = scope.and_then(|at: usize| scopes[at].0.get(name.text.as_str()).map(|&ty| (ty, scopes[at].1)));
                    if let Some(bound) = bound {
                        (ty, scope) = bound;
                        continue;
                    }
                    let Some(Symbol::Type(id)) = self.module_symbol(name) else { return Lead::Nothing };
                    match &self.type_decls[id] {
                        TypeState::Done(ty) => return Lead::Known(*ty),
                        TypeState::Pending(TypeSource::Type(decl), _) | TypeState::Busy(TypeSource::Type(decl), _) => {
                            (ty, scope) = (decl.ty, None);
                        }
                        // (an enum is what it is)
                        _ => return Lead::Written(ty),
                    }
                }
                TypeKind::Apply { name, args } => {
                    let Some(Symbol::TypeFunc(id)) = self.module_symbol(name) else { return Lead::Nothing };
                    let generic = &self.type_funcs[id];
                    let given = args.iter().zip(&generic.f.params).filter_map(|(arg, param)| match (arg, &param.kind) {
                        (TypeArg::Type(ty), ParamKind::Type { name, .. }) => Some((name.text.as_str(), *ty)),
                        _ => None,
                    });
                    scopes.push((given.collect(), scope));
                    (ty, scope) = (generic.f.body, Some(scopes.len() - 1));
                }
                _ => return Lead::Written(ty),
            }
        }
    }

    /// Whether a type is a function type, written out or by a name.
    pub(super) fn leads_to_func(&self, ty: ast::TypeId) -> bool {
        match self.led_by(ty) {
            Lead::Known(ty) => self.types().signature(ty).is_some(),
            Lead::Written(ty) => matches!(self.ast.ty(ty).kind, TypeKind::Func { .. }),
            Lead::Nothing => false,
        }
    }

    /// Whether a type is an integer type, written out or by a name. (One that
    /// is refused says that alone, and so does one of more bits than this
    /// compiler does yet.)
    pub(super) fn leads_to_int(&self, ty: ast::TypeId) -> bool {
        match self.led_by(ty) {
            Lead::Known(ty) => ty.is_error() || self.types().is_int(ty),
            Lead::Written(ty) => match &self.ast.ty(ty).kind {
                TypeKind::Prim { name, .. } => super::types::Types::primitive(&name.text).is_none_or(|ty| self.types().is_int(ty)),
                _ => false,
            },
            Lead::Nothing => false,
        }
    }

    /// Whether a type is an address or a slice, or an optional of one. None
    /// where that is not known from what is written.
    pub(super) fn leads_to_address(&self, ty: ast::TypeId) -> Option<bool> {
        let mut ty = ty;
        loop {
            match self.led_by(ty) {
                Lead::Known(ty) => return Some(self.types().takes_pointer(ty)),
                Lead::Nothing => return None,
                Lead::Written(written) => match &self.ast.ty(written).kind {
                    TypeKind::Optional(of) => ty = *of,
                    TypeKind::Pointer { .. } | TypeKind::ManyPointer { .. } | TypeKind::Slice { .. } => return Some(true),
                    TypeKind::Array { len: ast::ArrayLen::Expr(len), .. } => {
                        let slice = matches!(&self.ast.expr(*len).kind, ast::ExprKind::TypeName(brand) if self.names_a_slice(brand));
                        return Some(slice);
                    }
                    TypeKind::Array { .. } => return None,
                    _ => return Some(false),
                },
            }
        }
    }

    // --------------------------------------------------------- an application

    /// A generic type's name where a type or a value is written, without its
    /// arguments.
    pub(super) fn type_func_alone(&mut self, id: usize, at: u32) {
        let generic = &self.type_funcs[id];
        if generic.valid && !self.module_at(generic.at).contested_types.contains(generic.name()) {
            let message = format!("'{}' is a generic type: write {}", generic.name(), generic.form());
            self.error(at, message);
        }
    }

    /// `Vec(u32)` where a value is written, which it is not.
    pub(super) fn type_func_called(&mut self, name: &ast::Name, id: usize, args: &'a [ast::Arg], span: Span) -> Expr {
        if self.reads_as_applied(name, args).is_some() {
            let written = self.type_text(span);
            self.error(span.start, format!("'{written}' is a type; a type can only be passed for a comptime parameter"));
        } else {
            self.type_func_alone(id, span.start);
            self.arguments_alone(args);
        }
        Expr::error(span)
    }

    /// An expression that reads as a generic type applied: which one, and to
    /// what. None for any other.
    pub(super) fn application(&self, e: ExprId) -> Option<(&'a ast::Name, Vec<Written>)> {
        let ast = self.ast;
        let ast::ExprKind::Call { callee, args } = &ast.expr(e).kind else { return None };
        let ast::ExprKind::TypeName(name) = &ast.expr(*callee).kind else { return None };
        self.reads_as_applied(name, args).map(|args| (name, args))
    }

    /// The arguments of a call as those of a generic type, by how they are
    /// written and by what the name is: what a comptime function parameter is
    /// given is no type. None for a call of something else.
    fn reads_as_applied(&self, name: &ast::Name, args: &[ast::Arg]) -> Option<Vec<Written>> {
        let params = match self.lookup_symbol(name) {
            Some(Symbol::Variant(..)) => return None,
            Some(Symbol::TypeFunc(id)) => &self.type_funcs[id].params[..],
            _ => &[],
        };
        if args.is_empty() || args.iter().any(|arg| arg.name.is_some()) {
            return None;
        }
        let types_alone = params.iter().all(|param| matches!(param, TypeParam::Type(_)));
        let mut written = Vec::with_capacity(args.len());
        for (i, arg) in args.iter().enumerate() {
            let value = arg.value?;
            let param = params.get(i);
            if !matches!(param, Some(TypeParam::Func(_) | TypeParam::Number(_) | TypeParam::Other)) && self.reads_as_type(value) {
                written.push(Written::As(value));
            } else if types_alone || matches!(param, Some(TypeParam::Type(_))) {
                return None;
            } else {
                written.push(Written::Value(value));
            }
        }
        Some(written)
    }

    /// `Vec(u32)` where a type is written.
    pub(super) fn apply(&mut self, name: &'a ast::Name, args: &'a [TypeArg], span: Span) -> TyId {
        let written = args.iter().map(|arg| match arg {
            TypeArg::Type(ty) => Written::Type(*ty),
            TypeArg::Value(e) => Written::Value(*e),
        });
        let written: Vec<Written> = written.collect();
        self.applied_type(name, &written, span)
    }

    /// The type that a generic type is for these arguments. None is where it
    /// is refused, which is said: here, or in its body.
    pub(super) fn applied_type(&mut self, name: &'a ast::Name, args: &[Written], span: Span) -> TyId {
        let ty = self.type_applied(name, args, span);
        self.say_declared();
        // (one that is refused said why where it was made first)
        self.refused_there(ty);
        ty
    }

    fn type_applied(&mut self, name: &'a ast::Name, args: &[Written], span: Span) -> TyId {
        // (the type around it is cut short at the first that is refused)
        if self.applied.attempt.as_ref().is_some_and(|attempt| attempt.failed) {
            return TyId::ERROR;
        }
        if self.given_type(name).is_some() {
            self.error(span.start, "a type parameter cannot be applied");
            return TyId::ERROR;
        }
        let symbol = self.module_symbol(name);
        let generic = if let Some(Symbol::TypeFunc(id)) = symbol { Some(id) } else { None };
        if let Some(id) = generic {
            self.names_declared(id);
            self.say_declared();
        }
        let given = match generic.filter(|&id| self.type_funcs[id].valid) {
            Some(id) if self.type_funcs[id].params.len() == args.len() => self.arguments_given(id, args),
            // Which parameter each is meant for is not known: each is looked
            // at as what it is
            valid => {
                for arg in args {
                    if !matches!(arg, Written::Value(_)) {
                        self.argument_type(*arg, Need::Behind);
                    }
                }
                match self.no_application(name, symbol, valid, args.len()) {
                    Some(problem) => self.error(span.start, problem),
                    None => self.heard.1 += 1,
                }
                None
            }
        };
        let (Some(id), Some(given)) = (generic, given) else {
            // (one that is not made yet is waited for)
            if let Some(attempt) = &mut self.applied.attempt {
                attempt.failed |= attempt.missing.is_empty();
            }
            return TyId::ERROR;
        };
        let Some(app) = self.application_of(id, given, span) else { return TyId::ERROR };
        self.type_of_application(app)
    }

    /// Says what is wrong with the declarations that were come to, where it
    /// stays said.
    fn say_declared(&mut self) {
        if self.applied.quiet == 0 {
            self.diagnostics.append(&mut self.applied.declared);
        }
    }

    /// An error of a declaration, found where it is used: said once, and of
    /// no use in particular.
    fn declaration_error(&mut self, at: u32, message: String) {
        let mut error = Diagnostic::error(Span::new(at, at), message);
        error.whole = true;
        self.applied.declared.push(error);
    }

    /// What was said since `from` is of the type declared at `at`. (It is said
    /// once, also where the look that came to the type is dropped.)
    pub(super) fn said_by_type(&mut self, at: u32, from: usize) {
        if self.applied.typing {
            let own = self.diagnostics.split_off(from);
            self.applied.said_by_type.extend(own.into_iter().map(|error| (at, error)));
        }
    }

    /// What `check` finds of a declaration that is come to in the middle of
    /// something else.
    pub(super) fn declared_alone<T>(&mut self, check: impl FnOnce(&mut Self) -> T) -> T {
        let around = (std::mem::take(&mut self.given), self.applied.attempt.take(), std::mem::replace(&mut self.needs, Need::Whole));
        let found = check(self);
        (self.given, self.applied.attempt, self.needs) = around;
        found
    }

    /// What is wrong with how a name is applied to so many arguments.
    fn no_application(&self, written: &ast::Name, symbol: Option<Symbol>, valid: Option<usize>, got: usize) -> Option<String> {
        let name = &written.text;
        match symbol {
            Some(Symbol::TypeFunc(_)) => {
                let generic = &self.type_funcs[valid?];
                let count = generic.params.len();
                let kind =
                    if generic.params.iter().all(|param| matches!(param, TypeParam::Type(_))) { "type argument" } else { "argument" };
                Some(format!("{name} expects {count} {kind}{}, got {got}", if count == 1 { "" } else { "s" }))
            }
            Some(Symbol::Other) => None,
            _ if self.module_at(written.span.start).contested_types.contains(name.as_str()) => None,
            // (one that a body declares, and is refused there)
            None if self.lookup_nested(written).is_some() => None,
            Some(Symbol::Type(_)) => Some(format!("'{name}' is not a generic type")),
            _ => {
                let hint = self.similar_type(written).map_or(String::new(), |similar| format!(" — did you mean '{similar}'?"));
                Some(format!("unknown generic type '{name}'{hint}"))
            }
        }
    }

    /// The type an argument is. One that the generic type needs no value of
    /// may be a type that is being resolved, as behind an address.
    fn argument_type(&mut self, arg: Written, need: Need) -> TyId {
        let around = self.needs;
        self.needs = around.of(need);
        let ty = match arg {
            Written::Type(ty) => self.resolve_type(ty),
            Written::As(e) => self.type_given(e).unwrap_or(TyId::ERROR),
            Written::Value(_) => TyId::ERROR,
        };
        self.needs = around;
        ty
    }

    /// What the arguments are, each for its parameter: the types and the
    /// numbers first, then the functions, whose types they say. None where one
    /// is refused.
    fn arguments_given(&mut self, id: usize, args: &[Written]) -> Option<Vec<Given>> {
        let ast = self.ast;
        let callee = self.type_funcs[id].name();
        let params = self.type_funcs[id].params.clone();
        let mut given: Vec<Option<Given>> = vec![None; args.len()];
        let mut wrong = false;
        for i in self.type_funcs[id].order.clone() {
            let (param, arg) = (params[i], args[i]);
            let (name, at) = (self.type_funcs[id].param_name(i), arg.span(ast).start);
            let must = match (param, arg) {
                (TypeParam::Func(_), Written::Value(_)) => continue,
                (TypeParam::Func(_), _) => format!("must be the name of a function: {name} is a comptime function parameter"),
                (TypeParam::Number(ty), Written::Value(e)) => {
                    let place = format!("argument {} of '{callee}'", i + 1);
                    let of = ForNumber {
                        callee,
                        param: name,
                        place: &format!("argument {}", i + 1),
                        prefix: &format!("{place}: "),
                        of_type: true,
                    };
                    let named = self.params_named(id, &given, Some(i));
                    let declared = |checker: &mut Self| checker.param_type(id, i, |checker| checker.number_type(callee, ty, named, at));
                    let number = self.number_written(of, e, declared);
                    wrong |= number.is_none();
                    given[i] = number.map(|number| self.given_inside(id, number));
                    continue;
                }
                (TypeParam::Number(_), _) => {
                    if let Written::Type(ty) = arg {
                        if let TypeKind::Named(name) = &ast.ty(ty).kind {
                            if self.names_nothing(name) {
                                let unknown = self.unknown_identifier(&name.text, at);
                                self.error(at, unknown);
                                wrong = true;
                                continue;
                            }
                        }
                    }
                    format!("must be a compile-time constant: {name} is a comptime value parameter")
                }
                (_, Written::Value(_)) => format!("must be a type: {name} is a type parameter"),
                _ => {
                    let ty = self.argument_type(arg, self.need_of_param(id, i));
                    wrong |= ty.is_error();
                    given[i] = Some(Given::Type(ty));
                    continue;
                }
            };
            self.error(at, format!("argument {} of '{callee}' {must}", i + 1));
            wrong = true;
        }
        if wrong {
            return None;
        }
        let found = given.clone();
        for (i, (&arg, param)) in args.iter().zip(&params).enumerate() {
            let (TypeParam::Func(ty), Written::Value(e)) = (param, arg) else { continue };
            let name = self.type_funcs[id].param_name(i);
            // (a type sees the functions of the module wherever they are
            // declared, also that of a data or a global)
            let below = std::mem::replace(&mut self.below_seen, true);
            let func = self.function_written(callee, name, &format!("argument {}", i + 1), Some(e), ast.expr(e).span);
            self.below_seen = below;
            let func = func?;
            let named = self.params_named(id, &found, Some(i));
            let around = std::mem::replace(&mut self.given, named.into());
            let want = self.param_type(id, i, |checker| checker.in_module(None, |checker| checker.resolve_type(*ty)));
            self.given = around;
            if want.is_error() {
                return None;
            }
            let at = ast.expr(e).span.start;
            self.asks(LateCheck::Func { callee: callee.to_string(), param: name.to_string(), want, given: func }, at)?;
            given[i] = Some(Given::Func(func));
        }
        for (i, param) in params.iter().enumerate() {
            let (TypeParam::Type(Some(class)), Some(&Given::Type(ty))) = (param, given[i].as_ref()) else { continue };
            let (param, at) = (self.type_funcs[id].param_name(i).to_string(), args[i].span(ast).start);
            // (of a type that is being resolved it is asked once it is known)
            self.asks(LateCheck::Class { callee: callee.to_string(), param, class: *class, ty }, at)?;
        }
        given.into_iter().collect()
    }

    /// The type that a parameter of a generic type declares. One that applies
    /// the generic type itself would be asked for again to find it, without
    /// end.
    fn param_type(&mut self, id: usize, param: usize, resolve: impl FnOnce(&mut Self) -> TyId) -> TyId {
        self.under_way(Work::Param(id, param), resolve).unwrap_or_else(|| {
            let name = self.type_funcs[id].param_name(param);
            self.generic_contains_itself(id, &format!("the type of its parameter '{name}' applies it"));
            TyId::ERROR
        })
    }

    /// What `resolve` finds of something that is resolved where it is asked
    /// for. None where it is being resolved already: it needs itself, and
    /// would be asked for again without end. Each such thing is resolved
    /// through here, so that none has a way round.
    pub(super) fn under_way<T>(&mut self, work: Work, resolve: impl FnOnce(&mut Self) -> T) -> Option<T> {
        if self.applied.resolving.contains(&work) {
            return None;
        }
        self.applied.resolving.push(work);
        let found = resolve(self);
        self.applied.resolving.pop();
        Some(found)
    }

    /// The type and the number parameters of a generic type by what they are
    /// given: all of them, or those that the type of one parameter names,
    /// which is what that type is resolved with.
    fn params_named(&self, id: usize, given: &[Option<Given>], of: Option<usize>) -> Vec<GivenName> {
        let generic = &self.type_funcs[id];
        let named = |i: usize| {
            let given = given[i].as_ref().filter(|given| !matches!(given, Given::Func(_)))?.clone();
            Some(GivenName { name: generic.param_name(i).to_string(), at: generic.f.params[i].span.start, given })
        };
        // (those that one names are listed with it: no other is looked at)
        match of {
            Some(of) => generic.names[of].iter().copied().filter_map(named).collect(),
            None => (0..given.len()).filter_map(named).collect(),
        }
    }

    /// A number that a generic type is given in the check of a declaration. A
    /// body that applies its own type to one computed from its own, `L(n % 8)`
    /// in `L(n)`, comes to another amount each time, without end. There it may
    /// be any number, which is one amount.
    fn given_inside(&self, id: usize, number: Given) -> Given {
        let Given::Number(Side::Open(amount), ty) = &number else { return number };
        let all = &self.applied.all;
        let top = self.applied.attempt.as_ref().map(|attempt| &all[attempt.app]);
        let around = std::iter::successors(top, |of| of.from.map(|from| &all[from]));
        let other = |given: &Given| matches!(given, Given::Number(Side::Open(own), _) if own != amount);
        if around.filter(|of| of.of == id).any(|of| of.args.iter().any(other)) {
            return Given::Number(Side::Open(self.applied.any.of(id)), *ty);
        }
        number
    }

    /// Whether an argument is what its parameter takes: where it is not, that
    /// is said, and none is given. While the types of the module are being
    /// resolved a function is asked for its own once they are, as a signature
    /// may name any of them.
    fn asks(&mut self, check: LateCheck, at: u32) -> Option<()> {
        match self.late_problem(&check, at) {
            Asked::Fits => Some(()),
            Asked::Wrong(problem) => {
                self.error(at, problem);
                None
            }
            Asked::Later => {
                let within = self.applied.attempt.as_ref().map(|attempt| attempt.app);
                self.applied.late.push(Late { at, within, what: check });
                Some(())
            }
        }
    }

    fn late_problem(&mut self, check: &LateCheck, at: u32) -> Asked {
        let problem = match check {
            LateCheck::Class { ty, .. } if self.types().open(*ty) => return Asked::Later,
            LateCheck::Class { callee, param, class, ty } => self.class_problem(callee, param, *class, *ty),
            LateCheck::Func { callee, param, want, given } => {
                if self.applied.typing || self.types().open(*want) || !self.function_typed(*given) {
                    return Asked::Later;
                }
                self.func_problem(&self.word_at(at), *given, callee, param, *want)
            }
        };
        problem.map_or(Asked::Fits, Asked::Wrong)
    }

    /// The identifier that is written at a place.
    fn word_at(&self, at: u32) -> String {
        let text = &self.source[at as usize..];
        text.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect()
    }

    /// Finds the type of a function of the module whose signature has not had
    /// its turn, where what is wrong with it is said. False where it is being
    /// resolved: it is given to a type that it writes itself.
    fn function_typed(&mut self, id: FuncId) -> bool {
        let Some(&(f, busy)) = self.applied.unsigned.get(&id) else { return true };
        if busy {
            return false;
        }
        self.applied.unsigned.insert(id, (f, true));
        let (params, result, ty) = self.declared_alone(|checker| {
            checker.silently(|checker| {
                checker.in_module(Some(&f.sig), |checker| {
                    let mut params = Vec::new();
                    for param in &f.sig.params {
                        let ParamKind::Value { ty, .. } = &param.kind else { continue };
                        params.push(checker.resolve_type(*ty));
                    }
                    let result = checker.result_type(&f.sig, &params);
                    let ty = checker.type_of_func(&f.sig, &params, result);
                    (params, result, ty)
                })
            })
        });
        self.applied.unsigned.remove(&id);
        let info = &mut self.funcs[id.0 as usize];
        (info.params, info.result, info.ty) = (params, result, ty);
        true
    }

    /// Asks what waited since `from` for a type to be known. What is wrong in
    /// the body of an application is that one's, and so said with it.
    pub(super) fn late_type_checks(&mut self, from: usize) {
        for late in self.applied.late.split_off(from) {
            match self.late_problem(&late.what, late.at) {
                Asked::Fits => {}
                Asked::Later => self.applied.late.push(late),
                Asked::Wrong(problem) => {
                    let said = self.diagnostics.len();
                    self.error(late.at, problem);
                    if let Some(app) = late.within {
                        self.label(app, said);
                        self.applied.all[app].said.extend_from_slice(&self.diagnostics[said..]);
                    }
                }
            }
        }
    }

    /// The application of a generic type to what it is given: one for each
    /// list of arguments. None where it is too large to be written.
    fn application_of(&mut self, of: usize, args: Vec<Given>, span: Span) -> Option<usize> {
        let key = (of, args);
        if let Some(&known) = self.applied.known.get(&key) {
            return Some(known);
        }
        let args = key.1.clone();
        let shown = args.iter().map(|arg| match *arg {
            Given::Type(ty) => self.show(ty),
            _ => self.given_shown(arg),
        });
        let shown = format!("{}({})", self.type_funcs[of].name(), shown.collect::<Vec<_>>().join(", "));
        if shown.len() > MAX_SHOWN {
            let written = self.type_text(span);
            self.error(span.start, too_large(&written));
            return None;
        }
        let from = self.applied.attempt.as_ref().map(|attempt| attempt.app);
        let number = self.applied.all.len();
        self.applied.all.push(Application {
            of,
            args,
            shown,
            state: State::Pending,
            from,
            asked: span.start,
            instance: self.instance_checked(),
            depth: 1,
            named: Vec::new(),
            rec: None,
            said: Vec::new(),
            told: false,
        });
        self.applied.known.insert(key, number);
        Some(number)
    }

    /// The type an application is. Inside the body of another, one that is not
    /// made yet is none for now: that body is resolved again (`make_application`).
    fn type_of_application(&mut self, app: usize) -> TyId {
        if let State::Done(ty) = self.applied.all[app].state {
            self.tell(app);
            if let (TyId::ERROR, Some(attempt)) = (ty, &mut self.applied.attempt) {
                attempt.failed |= attempt.missing.is_empty();
            }
            return ty;
        }
        let Some(top) = self.applied.attempt.as_ref().map(|attempt| attempt.app) else {
            return self.make_application(app);
        };
        if self.needs != Need::Behind && !self.applied.all[top].named.contains(&(app, self.needs)) {
            self.applied.all[top].named.push((app, self.needs));
        }
        if let State::Busy = self.applied.all[app].state {
            let all = &self.applied.all;
            match (self.needs, need_between(app, top, |app| all[app].named.clone())) {
                // (in a `sizeof`, which says that it has no size yet)
                (Need::Behind, _) | (Need::Size, Some(_)) => return self.application_itself(app),
                (Need::Whole, Some(Need::Whole)) => {
                    self.contains_application(app);
                    return TyId::ERROR;
                }
                // (it needs this one behind an address alone, or in a length
                // that says so: it goes first)
                _ => {}
            }
        }
        let depth = self.applied.all[top].depth + 1;
        let waited = &mut self.applied.all[app];
        waited.depth = depth;
        let need = self.need_of_declared();
        self.applied.attempt.as_mut().expect("a body is being resolved").missing.push((app, need));
        TyId::ERROR
    }

    /// What a declared type is needed for that is named here: in the body of
    /// an application, by what asks for the application.
    pub(super) fn need_of_declared(&self) -> Need {
        self.applied.attempt.as_ref().map_or(self.needs, |attempt| attempt.need.of(self.needs))
    }

    /// What stands in for an application inside itself.
    fn application_itself(&mut self, app: usize) -> TyId {
        let rec = self.program.types.rec(&self.applied.all[app].shown, Itself::Applied(app as u32));
        self.applied.all[app].rec = Some(rec);
        rec
    }

    /// An application that is a value inside itself. That is so whatever it
    /// is given: it is the declaration's error.
    fn contains_application(&mut self, app: usize) {
        self.generic_contains_itself(self.applied.all[app].of, "a type can only refer to itself through a pointer or a slice");
        self.applied.attempt.as_mut().expect("a body is being resolved").failed = true;
    }

    fn generic_contains_itself(&mut self, id: usize, why: &str) {
        let generic = &mut self.type_funcs[id];
        if std::mem::replace(&mut generic.valid, false) {
            let message = format!("generic type '{}' contains itself: {why}", generic.name());
            let at = generic.at;
            self.declaration_error(at, message);
        }
    }

    /// Says what is wrong in an application, where it is first used.
    fn tell(&mut self, app: usize) {
        let application = &mut self.applied.all[app];
        if application.said.is_empty() || std::mem::replace(&mut application.told, true) {
            return;
        }
        self.diagnostics.extend(application.said.iter().cloned());
        self.applied.told.push(app);
    }

    /// What `check` finds, with nothing said of what is wrong in it: that is
    /// said where it is come to again.
    pub(super) fn silently<T>(&mut self, check: impl FnOnce(&mut Self) -> T) -> T {
        let (said, told, late) = (self.diagnostics.len(), self.applied.told.len(), self.applied.late.len());
        self.applied.quiet += 1;
        let found = check(self);
        self.applied.quiet -= 1;
        self.unsay(said, told, late);
        found
    }

    fn unsay(&mut self, said: usize, told: usize, late: usize) {
        self.diagnostics.truncate(said);
        // (what waits in the body of an application that is made is not
        // come to again)
        for late in self.applied.late.split_off(late) {
            if late.within.is_some_and(|app| matches!(self.applied.all[app].state, State::Done(_))) {
                self.applied.late.push(late);
            }
        }
        for app in self.applied.told.split_off(told) {
            self.applied.all[app].told = false;
        }
    }

    /// What `check` finds where the module alone is seen, and nothing of the
    /// body that asks. `signature`: the one that is resolved.
    pub(super) fn in_module<T>(&mut self, signature: Option<&'a ast::FuncSig>, check: impl FnOnce(&mut Self) -> T) -> T {
        use std::mem::{replace, take};
        let around = (take(&mut self.scopes), take(&mut self.outer), take(&mut self.cx), replace(&mut self.signature, signature));
        let place = (replace(&mut self.constant, false), self.number_at.take(), replace(&mut self.needs, Need::Whole));
        self.scopes.push(Default::default());
        let found = check(self);
        (self.constant, self.number_at, self.needs) = place;
        (self.scopes, self.outer, self.cx, self.signature) = around;
        found
    }

    /// Makes an application, and those that its body comes to, each once those
    /// it needs are made.
    fn make_application(&mut self, first: usize) -> TyId {
        let attempt = self.applied.attempt.take();
        self.applied.quiet += 1;
        let made = self.applied.all.len();
        self.applied.all[first].depth = 1;
        // (the elements of a sequence that is one of itself are looked at
        // once they are known)
        let alone = self.sequence_checks.is_none();
        if alone {
            self.sequence_checks = Some(Vec::new());
        }
        let waiting = (self.sized_checks.len(), self.applied.late.len());
        let mut over = None;
        // Once one is refused, the whole is, and nothing else of it is made:
        // `T(n * 2)` and `T(n * 2 + 1)` in `T(n)` would refuse as many as
        // there are numbers
        let mut cut = false;
        let mut todo = vec![(first, self.needs)];
        while let Some(&(top, need)) = todo.last() {
            if matches!(self.applied.all[top].state, State::Done(_)) {
                todo.pop();
                continue;
            }
            if self.applied.all[top].depth > MAX_APPLIED {
                over = Some(Over::Deep);
                break;
            }
            if self.applied.all.len() - made > MAX_PARTS as usize {
                over = Some(Over::Large);
                break;
            }
            let (said, told, late) = (self.diagnostics.len(), self.applied.told.len(), self.applied.late.len());
            let checks = (self.sized_checks.len(), self.sequence_checks.as_ref().map_or(0, Vec::len));
            let of = self.applied.all[top].of;
            self.applied.all[top].state = State::Busy;
            self.applied.attempt = Some(Attempt { app: top, need, missing: Vec::new(), failed: false });
            let given: Vec<Option<Given>> = self.applied.all[top].args.iter().cloned().map(Some).collect();
            let named = self.params_named(of, &given, None);
            let around = std::mem::replace(&mut self.given, named.into());
            let body = self.type_funcs[of].f.body;
            let ty = self.in_module(None, |checker| checker.type_part(body));
            self.given = around;
            let attempt = self.applied.attempt.take().expect("a body is being resolved");
            if !attempt.missing.is_empty() && !cut {
                self.unsay(said, told, late);
                self.sized_checks.truncate(checks.0);
                if let Some(sequences) = &mut self.sequence_checks {
                    sequences.truncate(checks.1);
                }
                (self.sizeless, self.unsaid) = (false, false);
                // (the first that is written is made first. One that waits
                // itself needs this one behind an address alone: it goes first)
                for &(app, _) in &attempt.missing {
                    self.applied.all[app].state = State::Pending;
                }
                todo.extend(attempt.missing.into_iter().rev());
                continue;
            }
            todo.pop();
            self.label(top, said);
            // (what it was told of others is its own to say now: they say it
            // again where they are asked for by themselves)
            let own = self.diagnostics.split_off(said);
            for app in self.applied.told.split_off(told) {
                self.applied.all[app].told = false;
            }
            let failed =
                attempt.failed || !attempt.missing.is_empty() || ty.is_error() || own.iter().any(|d| d.severity == Severity::Error);
            if failed && !std::mem::replace(&mut cut, true) {
                todo.retain(|&(app, _)| app == first || matches!(self.applied.all[app].state, State::Busy));
            }
            let ty = if failed { TyId::ERROR } else { self.application_type(top, ty) };
            if self.types().parts(ty, false) > MAX_PARTS {
                self.applied.all[top].state = State::Pending;
                over = Some(Over::Large);
                break;
            }
            if let Some(rec) = self.applied.all[top].rec {
                self.program.types.close(rec, ty);
            }
            let application = &mut self.applied.all[top];
            (application.said, application.state) = (own, State::Done(ty));
        }
        self.applied.attempt = attempt;
        self.applied.quiet -= 1;
        // (one that goes too deep or is too large is said where it is
        // written, each time: what it came to are types like any other)
        for (app, _) in todo {
            if let State::Busy = self.applied.all[app].state {
                self.applied.all[app].state = State::Pending;
            }
        }
        if alone {
            for (at, written, elem, terminated) in self.sequence_checks.take().unwrap_or_default() {
                self.sequence_check(at, &written, elem, terminated);
            }
        }
        // (and so are a size, a class and a function's type: those of the
        // module's own types with them)
        if !self.applied.typing {
            let said = self.diagnostics.len();
            for (ty, span) in self.sized_checks.split_off(waiting.0) {
                self.sized(ty, span);
            }
            self.label(first, said);
            self.late_type_checks(waiting.1);
            let own = self.diagnostics.split_off(said);
            self.applied.all[first].said.extend(own);
        }
        if let Some(over) = over {
            let shown = &self.applied.all[first].shown;
            let message = match over {
                Over::Deep => format!("generic types are nested more than {MAX_APPLIED} deep in '{shown}'"),
                Over::Large => too_large(shown),
            };
            self.error(self.applied.all[first].asked, message);
            return TyId::ERROR;
        }
        self.type_of_application(first)
    }

    /// The type of an application by its body's: under its name, with the
    /// functions it is made with, and a brand of its own where it is one.
    fn application_type(&mut self, app: usize, body: TyId) -> TyId {
        let Application { of, args, shown, .. } = &self.applied.all[app];
        let (name, brand) = (self.type_funcs[*of].name(), self.type_funcs[*of].f.brand);
        let (args, shown, number) = (args.clone(), shown.clone(), *of as u32);
        let with = args.iter().filter_map(|arg| if let Given::Func(id) = *arg { Some(id) } else { None });
        let with: Vec<(FuncId, String)> = with.map(|id| (id, self.funcs[id.0 as usize].name.clone())).collect();
        let mut ty = if with.is_empty() { body } else { self.program.types.made(body, with) };
        if brand {
            let args = args.iter().map(|arg| match arg {
                Given::Type(ty) => BrandArg::Type(*ty),
                Given::Func(id) => BrandArg::Func(*id, self.funcs[id.0 as usize].name.clone()),
                Given::Number(number, _) => BrandArg::Number(number.clone()),
            });
            let args = args.collect();
            ty = self.program.types.applied(name, number, ty, args);
        }
        self.program.types.named(&shown, ty)
    }

    /// Says of what was found in the body of an application since `from`
    /// whose body it is, and what asked for it.
    fn label(&mut self, app: usize, from: usize) {
        if self.diagnostics.len() == from {
            return;
        }
        let of = &self.applied.all[app];
        let mut uses: Vec<u32> = Vec::new();
        let mut instance = of.instance;
        for use_of in std::iter::successors(Some(of), |of| of.from.map(|from| &self.applied.all[from])).take(SHOWN_USES) {
            uses.push(use_of.asked);
            instance = use_of.instance;
        }
        uses.extend(self.asked_for(instance).into_iter().take(SHOWN_USES - uses.len()));
        for diagnostic in &mut self.diagnostics[from..] {
            if diagnostic.severity == Severity::Error && !diagnostic.whole {
                diagnostic.of(&of.shown);
                diagnostic.required_from.clone_from(&uses);
                diagnostic.whole = true;
            }
        }
    }

    /// A name in the body of a generic type that nothing declares is the
    /// declaration's error, said once, when the type is first applied.
    fn names_declared(&mut self, id: usize) {
        let generic = &mut self.type_funcs[id];
        if !generic.valid || std::mem::replace(&mut generic.named, true) {
            return;
        }
        let generic = &self.type_funcs[id];
        let mut used = Vec::new();
        self.names_used(generic.f.body, &mut used);
        let mut unknown = Vec::new();
        for used in &used {
            match used {
                Used::Type(name) if !generic.has_param(&name.text) => {
                    if !matches!(self.module_symbol(*name), Some(Symbol::Type(_) | Symbol::TypeFunc(_) | Symbol::Other)) {
                        unknown.push((name.span.start, self.unknown_type(name)));
                    }
                }
                Used::Value(name) if !generic.has_param(&name.text) && self.module_symbol(*name).is_none() => {
                    unknown.push((name.span.start, self.unknown_identifier(&name.text, name.span.start)));
                }
                _ => {}
            }
        }
        if unknown.is_empty() {
            return;
        }
        self.type_funcs[id].valid = false;
        for (at, message) in unknown {
            self.declaration_error(at, message);
        }
    }

    /// Whether an error was said since.
    pub(super) fn errors_since(&self, from: usize) -> bool {
        self.diagnostics[from..].iter().any(|d| d.severity != Severity::Warning)
    }

    /// `Vec(u32)(p, 0, cap)`, `(T, T)(a, b)`: a type that is written out, and
    /// called. None where the callee is no type.
    pub(super) fn written_constructor(&mut self, callee: ExprId, args: &'a [ast::Arg], span: Span) -> Option<Expr> {
        let said = self.diagnostics.len();
        let ty = self.type_given(callee)?;
        if ty.is_error() || self.errors_since(said) {
            self.arguments_alone(args);
            return Some(Expr::error(span));
        }
        let shown = self.show(ty);
        if matches!(self.types().kind(ty), TyKind::Tuple(_) | TyKind::Enum(_)) {
            return Some(self.constructor(&shown, self.ast.expr(callee).span, ty, args, span));
        }
        self.error(span.start, no_constructor(&shown));
        self.arguments_alone(args);
        Some(Expr::error(span))
    }

    // ------------------------------- a function that an argument's type names

    /// The application in a parameter's type that is given a comptime
    /// function parameter of the same function.
    pub(super) fn application_given(&self, ty: ast::TypeId, func: &str) -> Option<ast::TypeId> {
        match &self.ast.ty(ty).kind {
            TypeKind::Apply { args, .. } => args.iter().any(|arg| self.names_ident(arg, func)).then_some(ty),
            TypeKind::Pointer { to, .. } | TypeKind::ManyPointer { to, .. } => self.application_given(*to, func),
            TypeKind::Optional(of) | TypeKind::Slice { of, .. } | TypeKind::Array { of, .. } => self.application_given(*of, func),
            TypeKind::Composite(fields) => fields.iter().find_map(|field| self.application_given(field.ty, func)),
            _ => None,
        }
    }

    fn names_ident(&self, arg: &TypeArg, func: &str) -> bool {
        matches!(arg, TypeArg::Value(e) if matches!(&self.ast.expr(*e).kind, ast::ExprKind::Ident(name) if name.text == func))
    }

    /// The function that the type of an argument was made with, where the
    /// parameter's type writes this comptime function parameter.
    pub(super) fn function_in(&self, pattern: ast::TypeId, actual: TyId, func: &str) -> Option<FuncId> {
        let types = self.types();
        match &self.ast.ty(pattern).kind {
            TypeKind::Optional(of) => self.function_in(*of, types.present(actual).unwrap_or(actual), func),
            TypeKind::Pointer { to, .. } => match types.kind(actual) {
                TyKind::Pointer { to: held, .. } => self.function_in(*to, *held, func),
                _ => None,
            },
            TypeKind::ManyPointer { to: of, .. } | TypeKind::Slice { of, .. } | TypeKind::Array { of, .. } => {
                let held = match types.kind(actual) {
                    TyKind::Array { elem, .. } => Some(*elem),
                    _ => types.element(actual),
                };
                self.function_in(*of, held?, func)
            }
            TypeKind::Composite(fields) => match (fields.as_slice(), types.kind(actual)) {
                ([ast::Field { name: None, ty }], _) => self.function_in(*ty, actual, func),
                (fields, TyKind::Tuple(held)) => {
                    let gives = |field: &ast::Field| self.application_given(field.ty, func).is_some();
                    fields
                        .iter()
                        .zip(held.iter())
                        .filter(|(field, _)| gives(field))
                        .find_map(|(field, held)| self.function_in(field.ty, held.ty, func))
                }
                _ => None,
            },
            TypeKind::Apply { name, args } => {
                let Some(Symbol::TypeFunc(id)) = self.module_symbol(name) else { return None };
                let at = args.iter().position(|arg| self.names_ident(arg, func))?;
                let params = &self.type_funcs[id].params;
                let nth = params.get(..at)?.iter().filter(|param| matches!(param, TypeParam::Func(_))).count();
                types.functions_of(actual)?.get(nth).map(|&(id, _)| id)
            }
            _ => None,
        }
    }

    /// The first application in a parameter's type that is given a type
    /// parameter and has no use for it: nothing is found out through it.
    /// `mentions`: whether the parameter is in a type.
    pub(super) fn unused_application(&mut self, ty: ast::TypeId, mentions: &dyn Fn(&Self, TyId) -> bool) -> Option<Span> {
        let mut used = Vec::new();
        self.names_used(ty, &mut used);
        for used in used {
            let Used::Applied(name, args, span) = used else { continue };
            let given = args.iter().any(|arg| match arg {
                TypeArg::Type(ty) => {
                    let ty = self.silently(|checker| checker.resolve_type(*ty));
                    mentions(self, ty)
                }
                TypeArg::Value(_) => false,
            });
            let applied = self.silently(|checker| checker.apply(name, args, span));
            if given && !mentions(self, applied) {
                return Some(span);
            }
        }
        None
    }
}

/// What is said of a type that is no struct, where it is called.
pub(super) fn no_constructor(name: &str) -> String {
    format!("{name} is not a struct or tuple type: it has no constructor; to convert a number write x as {name}")
}

fn too_large(name: &str) -> String {
    format!("type '{name}' is too large: written out in full it has more than {MAX_PARTS} parts")
}
