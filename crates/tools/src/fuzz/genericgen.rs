//! Writes programs of generics: functions with type parameters of each class
//! and with a comptime function parameter, and generic types, which hold
//! each other and themselves. The calls are written in each way there is:
//! with the types, without them, as a method, from the module's own code and
//! from another generic, with numbers that have a type and with some that
//! take theirs from the call.
//!
//! The generator knows the type of each value it has at hand (`Ty`), so most
//! programs are right. A third of them have one mistake, in a place where a
//! declaration, a call or an instance is asked something.

use super::rng::Rng;

/// The first line of every program written here.
pub const MARK: &str = "// generics\n";

#[derive(Clone, PartialEq, Debug)]
enum Ty {
    Num(&'static str),
    Bool,
    /// A type parameter of the declaration it is in
    Param(usize),
    Pointer(bool, Box<Ty>),
    Slice(bool, Box<Ty>),
    Array(usize, Box<Ty>),
    /// `?*T`
    Maybe(Box<Ty>),
    Struct(Vec<(&'static str, Ty)>),
    /// One that a `type` declares
    Named(usize),
    Applied(usize, Vec<Ty>),
}

use Ty::{Applied, Array, Bool, Maybe, Named, Num, Param, Pointer, Slice, Struct};

const NUMBERS: [&str; 10] = ["u8", "i8", "u16", "i16", "u32", "i32", "u64", "i64", "f32", "f64"];
/// The integers of several registers, which are of no class that has
/// arithmetic.
const WIDE: [&str; 3] = ["u128", "u256", "u512"];
const CLASSES: [&str; 5] = ["type", "eq", "ord", "int", "float"];
const PARAMS: [&str; 2] = ["T", "U"];
const FIELDS: [&str; 4] = ["a", "b", "c", "next"];

/// What stands for a type parameter, and the comptime function parameter.
type Given<'t> = &'t [Ty];

struct Func {
    name: String,
    /// The class of each type parameter
    classes: Vec<&'static str>,
    /// The type of `by`: what it takes, and what it gives
    by: Option<(Vec<Ty>, Ty)>,
    params: Vec<(String, Ty)>,
    result: Ty,
}

struct Generic {
    name: &'static str,
    count: usize,
    body: Ty,
}

#[derive(Clone)]
struct Var {
    name: String,
    ty: Ty,
    /// The variable of a loop, which nothing writes
    fixed: bool,
}

/// A place that can be read as it is written: its text, its type, and
/// whether it can be written.
type Read = (String, Ty, bool);

/// What a body sees.
#[derive(Clone, Default)]
struct Scope {
    classes: Vec<&'static str>,
    by: Option<(Vec<Ty>, Ty)>,
    vars: Vec<Var>,
}

struct Gen<'r> {
    rng: &'r mut Rng,
    types: Vec<Vec<(&'static str, Ty)>>,
    generics: Vec<Generic>,
    funcs: Vec<Func>,
    /// The plain functions that are given for comptime parameters: what
    /// each takes and gives, and its text
    given: Vec<(Vec<Ty>, Ty, String)>,
    names: usize,
    /// Whether there are integers wider than 64 bits
    wide: bool,
    /// How many more places are passed before the one with the mistake
    slip: Option<usize>,
}

pub fn program(rng: &mut Rng) -> String {
    let slip = rng.chance(33).then(|| rng.below(40));
    let wide = rng.chance(20);
    let mut g = Gen { rng, types: Vec::new(), generics: Vec::new(), funcs: Vec::new(), given: Vec::new(), names: 0, wide, slip };
    let mut parts = Vec::new();
    for name in ["P", "Q"].into_iter().take(g.rng.below(3)) {
        let fields = (0..2 + g.rng.below(2)).map(|i| (FIELDS[i], g.number())).collect::<Vec<_>>();
        parts.push(format!("type {name} = {}\n", g.text(&Struct(fields.clone()))));
        g.types.push(fields);
    }
    for name in ["Box", "Pair", "Row"].into_iter().take(1 + g.rng.below(3)) {
        parts.push(g.generic_type(name));
    }
    for _ in 0..2 + g.rng.below(3) {
        parts.push(g.function());
    }
    for n in 0..2 + g.rng.below(2) {
        parts.push(g.entry(n));
    }
    parts.extend(g.given.iter().map(|(_, _, text)| text.clone()));
    // (the declarations of a module come in any order)
    if g.rng.chance(30) {
        let from = g.rng.below(parts.len());
        parts.rotate_left(from);
    }
    MARK.to_string() + &parts.concat()
}

fn replaced(ty: &Ty, given: Given) -> Ty {
    let one = |ty: &Ty| Box::new(replaced(ty, given));
    match ty {
        Param(i) => given[*i].clone(),
        Pointer(mutable, to) => Pointer(*mutable, one(to)),
        Slice(mutable, of) => Slice(*mutable, one(of)),
        Array(n, of) => Array(*n, one(of)),
        Maybe(to) => Maybe(one(to)),
        Struct(fields) => Struct(fields.iter().map(|(name, ty)| (*name, replaced(ty, given))).collect()),
        Applied(id, args) => Applied(*id, args.iter().map(|ty| replaced(ty, given)).collect()),
        Num(_) | Bool | Named(_) => ty.clone(),
    }
}

/// Lays a type with parameters over one, and says what each has to be.
fn matched(pattern: &Ty, ty: &Ty, found: &mut Vec<Option<Ty>>) -> bool {
    match (pattern, ty) {
        (Param(i), _) => match &found[*i] {
            Some(had) => had == ty,
            None => {
                found[*i] = Some(ty.clone());
                true
            }
        },
        (Pointer(m, a), Pointer(n, b)) | (Slice(m, a), Slice(n, b)) => m == n && matched(a, b, found),
        (Array(m, a), Array(n, b)) => m == n && matched(a, b, found),
        (Maybe(a), Maybe(b)) => matched(a, b, found),
        (Struct(a), Struct(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.0 == b.0 && matched(&a.1, &b.1, found)),
        (Applied(f, a), Applied(g, b)) => f == g && a.iter().zip(b).all(|(a, b)| matched(a, b, found)),
        _ => pattern == ty,
    }
}

fn mentions(ty: &Ty, param: usize) -> bool {
    match ty {
        Param(i) => *i == param,
        Pointer(_, of) | Slice(_, of) | Array(_, of) | Maybe(of) => mentions(of, param),
        Struct(fields) => fields.iter().any(|(_, ty)| mentions(ty, param)),
        Applied(_, args) => args.iter().any(|ty| mentions(ty, param)),
        Num(_) | Bool | Named(_) => false,
    }
}

fn is_float(name: &str) -> bool {
    name.starts_with('f')
}

fn is_wide(ty: &Ty) -> bool {
    matches!(ty, Num(name) if WIDE.contains(name))
}

/// Whether a type is of a class, where the parameters around it are of
/// `classes`.
fn is_of(ty: &Ty, class: &str, classes: &[&str]) -> bool {
    match (ty, class) {
        (_, "type") => true,
        (Num(name), "int") => !is_float(name) && !is_wide(ty),
        (Num(name), "float") => is_float(name),
        (Num(_), _) => true,
        (Param(i), _) => match classes[*i] {
            "int" => class != "float",
            "float" => class != "int",
            "ord" => matches!(class, "ord" | "eq"),
            of => of == class,
        },
        (Bool | Pointer(..) | Slice(..) | Maybe(_), "eq") => true,
        _ => false,
    }
}

impl Gen<'_> {
    /// Whether this is the place where the one mistake goes.
    fn slips(&mut self) -> bool {
        match &mut self.slip {
            Some(0) => {
                self.slip = None;
                true
            }
            Some(n) => {
                *n -= 1;
                false
            }
            None => false,
        }
    }

    fn name(&mut self, start: &str) -> String {
        self.names += 1;
        format!("{start}{}", self.names)
    }

    fn number(&mut self) -> Ty {
        if self.wide && self.rng.chance(25) {
            return Num(WIDE[self.rng.weighted(&[6, 3, 1])]);
        }
        Num(NUMBERS[self.rng.weighted(&[3, 1, 1, 1, 5, 2, 2, 1, 2, 2])])
    }

    // ------------------------------------------------------------------ types

    fn text(&self, ty: &Ty) -> String {
        let writes = |mutable: &bool| if *mutable { "mut " } else { "" };
        match ty {
            Num(name) => name.to_string(),
            Bool => "bool".into(),
            Param(i) => PARAMS[*i].into(),
            Pointer(mutable, to) => format!("*{}{}", writes(mutable), self.text(to)),
            Slice(mutable, of) => format!("[]{}{}", writes(mutable), self.text(of)),
            Array(n, of) => format!("[{n}]{}", self.text(of)),
            Maybe(to) => format!("?*{}", self.text(to)),
            Struct(fields) => {
                let fields: Vec<String> = fields.iter().map(|(name, ty)| format!("{name}: {}", self.text(ty))).collect();
                format!("({})", fields.join(", "))
            }
            Named(id) => ["P", "Q"][*id].into(),
            Applied(id, args) => {
                let args: Vec<String> = args.iter().map(|ty| self.text(ty)).collect();
                format!("{}({})", self.generics.get(*id).map_or("Row", |g| g.name), args.join(", "))
            }
        }
    }

    /// A type around `inner`, which most often is a type parameter.
    fn around(&mut self, inner: &Ty, depth: usize) -> Ty {
        let inner = if depth > 0 && self.rng.chance(35) { self.around(inner, depth - 1) } else { inner.clone() };
        let boxed = Box::new(inner.clone());
        match self.rng.weighted(&[5, 3, 2, 3, 2, 1, if self.generics.is_empty() { 0 } else { 6 }]) {
            0 => inner,
            1 => Pointer(false, boxed),
            2 => Pointer(true, boxed),
            3 => Slice(false, boxed),
            4 => Array(1 + self.rng.below(3), boxed),
            5 => Struct(vec![("a", inner), ("b", self.number())]),
            _ => {
                let id = self.rng.below(self.generics.len());
                let other = self.number();
                let args = [inner, other];
                let turned = self.rng.chance(30) as usize;
                Applied(id, (0..self.generics[id].count).map(|i| args[(i + turned) % 2].clone()).collect())
            }
        }
    }

    fn generic_type(&mut self, name: &'static str) -> String {
        let id = self.generics.len();
        let count = 1 + self.rng.chance(35) as usize;
        let body = match self.rng.below(10) {
            0 => Pointer(true, Box::new(Param(0))),
            1 => Slice(false, Box::new(Param(count - 1))),
            2 => Array(2, Box::new(Param(0))),
            _ => {
                let mut fields: Vec<(&'static str, Ty)> = Vec::new();
                for (i, &name) in FIELDS.iter().enumerate().take(count.max(1 + self.rng.below(3))) {
                    let inner = if i < count || self.rng.chance(50) { Param(i % count) } else { self.number() };
                    let ty = if self.rng.chance(50) { inner } else { self.around(&inner, 1) };
                    fields.push((name, ty));
                }
                // (itself, behind an address)
                if self.rng.chance(35) {
                    fields.push(("next", Maybe(Box::new(Applied(id, (0..count).map(Param).collect())))));
                }
                Struct(fields)
            }
        };
        let params: Vec<String> = (0..count).map(|i| format!("comptime {}: type", PARAMS[i])).collect();
        let text = match self.slips() {
            true => self.text(&body).replacen('T', self.rng.pick(&["Tt", "Vec(T)", "8", "[T]T", "?T"]), 1),
            false => self.text(&body),
        };
        self.generics.push(Generic { name, count, body });
        // (a field of its own type is written once the type has its name)
        let text = text.replace("?*Row(", &format!("?*{name}("));
        format!("func {name}({}) -> type => {text}\n", params.join(", "))
    }

    /// What a type is made of, names and applications seen through.
    fn body(&self, ty: &Ty) -> Ty {
        match ty {
            Named(id) => Struct(self.types[*id].clone()),
            Applied(id, args) => self.body(&replaced(&self.generics[*id].body, args)),
            _ => ty.clone(),
        }
    }

    /// A type that a type parameter of a class is given, in a scope.
    fn argument(&mut self, class: &str, scope: &Scope) -> Ty {
        for _ in 0..8 {
            let own = (!scope.classes.is_empty() && self.rng.chance(60)).then(|| Param(self.rng.below(scope.classes.len())));
            let ty = match own {
                Some(ty) => ty,
                None => match self.rng.below(12) {
                    0 => Bool,
                    1 if !self.types.is_empty() => Named(self.rng.below(self.types.len())),
                    2 => {
                        let number = self.number();
                        self.around(&number, 1)
                    }
                    _ => self.number(),
                },
            };
            if is_of(&ty, class, &scope.classes) {
                return ty;
            }
        }
        Num(if class == "float" { "f32" } else { "u32" })
    }

    // ----------------------------------------------------------------- values

    /// A place, and the parts of it that can be read.
    fn reads(&self, path: &str, ty: &Ty, writable: bool, depth: usize, out: &mut Vec<Read>) {
        out.push((path.to_string(), ty.clone(), writable));
        if depth == 0 {
            return;
        }
        match self.body(ty) {
            Struct(fields) => {
                for (name, ty) in &fields {
                    self.reads(&format!("{path}.{name}"), ty, writable, depth - 1, out);
                }
            }
            Array(n, of) => self.reads(&format!("{path}[{}]", n - 1), &of, writable, depth - 1, out),
            Pointer(writable, to) => match self.body(&to) {
                Struct(fields) => {
                    out.push((format!("{path}.*"), (*to).clone(), writable));
                    for (name, ty) in &fields {
                        self.reads(&format!("{path}.{name}"), ty, writable, depth - 1, out);
                    }
                }
                Array(n, of) => self.reads(&format!("{path}[{}]", n - 1), &of, writable, depth - 1, out),
                _ => out.push((format!("{path}.*"), *to, writable)),
            },
            Slice(..) => out.push((format!("{path}.len"), Num("u32"), false)),
            _ => {}
        }
    }

    fn places(&self, scope: &Scope, depth: usize) -> Vec<Read> {
        let mut all = Vec::new();
        for var in &scope.vars {
            self.reads(&var.name, &var.ty, !var.fixed, depth, &mut all);
        }
        all
    }

    fn read(&mut self, scope: &Scope, ty: &Ty) -> Option<String> {
        let all = self.places(scope, 3);
        let fits: Vec<&Read> = all.iter().filter(|(_, of, _)| of == ty).collect();
        (!fits.is_empty()).then(|| self.rng.pick(&fits).0.clone())
    }

    /// A value of a type. `typed`: it says its type by itself. None: there
    /// is none at hand, as of a type parameter that nothing holds.
    fn value(&mut self, scope: &Scope, ty: &Ty, depth: usize, typed: bool) -> Option<String> {
        if self.slips() {
            let wrong = match self.rng.below(5) {
                0 => Some("nope".to_string()),
                1 => Some("300".to_string()),
                2 => Some("u8".to_string()),
                _ => {
                    let other = self.argument("type", scope);
                    self.value(scope, &other, 0, true)
                }
            };
            return wrong;
        }
        if depth > 0 {
            for _ in 0..2 {
                let made = match self.rng.below(10) {
                    0..=3 => self.call(scope, Some(ty), depth - 1),
                    4 => {
                        let c = self.value(scope, &Bool, depth - 1, false)?;
                        let (a, b) = (self.value(scope, ty, depth - 1, true)?, self.value(scope, ty, depth - 1, typed)?);
                        Some(format!("(if {c} {{ {a} }} else {{ {b} }})"))
                    }
                    5..=7 => self.operation(scope, ty, depth - 1),
                    _ => None,
                };
                if made.is_some() {
                    return made;
                }
            }
        }
        if self.rng.chance(65) {
            if let Some(read) = self.read(scope, ty) {
                return Some(read);
            }
        }
        self.written(scope, ty, depth, typed).or_else(|| self.read(scope, ty))
    }

    fn operation(&mut self, scope: &Scope, ty: &Ty, depth: usize) -> Option<String> {
        let classes = &scope.classes;
        // (one more operator than the class gives is a mistake)
        let any = self.slips();
        if *ty == Bool {
            let of = match self.rng.below(3) {
                0 if !classes.is_empty() => Param(self.rng.below(classes.len())),
                _ => self.number(),
            };
            let op = match () {
                _ if any || is_of(&of, "ord", classes) => *self.rng.pick(&["<", ">", "<=", ">=", "==", "!="]),
                _ if is_of(&of, "eq", classes) => *self.rng.pick(&["==", "!="]),
                _ => return None,
            };
            let a = self.value(scope, &of, depth, true)?;
            let b = self.value(scope, &of, depth, false)?;
            return Some(format!("({a} {op} {b})"));
        }
        // (what is written of literals alone is a constant)
        let wide = is_wide(ty);
        let (int, float) = (is_of(ty, "int", classes) || wide, is_of(ty, "float", classes));
        if !(int || float || any) {
            return None;
        }
        if *ty == Num("u32") && self.rng.chance(40) {
            let of = self.argument("type", scope);
            return Some(format!("sizeof({})", self.text(&of)));
        }
        if self.rng.chance(20) {
            // (a number of another type, or the size of one)
            let of = self.number();
            let from = match is_wide(&of) {
                true => self.read(scope, &of)?,
                false => self.value(scope, &of, depth, true)?,
            };
            return Some(format!("(({from}) to {})", self.text(ty)));
        }
        let a = if wide { self.read(scope, ty)? } else { self.value(scope, ty, depth, true)? };
        if self.rng.chance(15) {
            let name = if wide && !any {
                "abs"
            } else if float {
                *self.rng.pick(&["abs", "floor", "sqrt"])
            } else {
                *self.rng.pick(&["abs", "popcnt", "clz"])
            };
            return Some(format!("{name}({a})"));
        }
        let b = self.value(scope, ty, depth, false)?;
        if self.rng.chance(15) {
            return Some(format!("{}({a}, {b})", self.rng.pick(&["min", "max"])));
        }
        if int && self.rng.chance(20) {
            return Some(format!("({a} {} {})", self.rng.pick(&["<<", ">>"]), self.rng.below(if any { 12 } else { 8 })));
        }
        let op = if float { *self.rng.pick(&["+", "-", "*"]) } else { *self.rng.pick(&["+", "-", "*", "&", "|", "^"]) };
        Some(format!("({a} {op} {b})"))
    }

    fn written(&mut self, scope: &Scope, ty: &Ty, depth: usize, typed: bool) -> Option<String> {
        let below = depth.saturating_sub(1);
        match ty {
            Num(name) => {
                let text = match is_float(name) {
                    true => *self.rng.pick(&["0.5", "2.0", "1.25", "3.0"]),
                    false => *self.rng.pick(&["0", "1", "2", "7", "100"]),
                };
                Some(if typed { format!("{text}:{name}") } else { text.to_string() })
            }
            Bool => Some(self.rng.pick(&["true", "false"]).to_string()),
            Param(i) => {
                let text = match scope.classes[*i] {
                    "int" => *self.rng.pick(&["0", "1", "5"]),
                    "float" => *self.rng.pick(&["0.5", "2.0"]),
                    _ => return None,
                };
                Some(if typed { format!("{text}:{}", PARAMS[*i]) } else { text.to_string() })
            }
            Maybe(to) if !typed => match self.rng.chance(50) {
                true => Some("none".into()),
                false => self.value(scope, &Pointer(false, to.clone()), below, false),
            },
            Maybe(_) => None,
            Struct(fields) => {
                let mut parts = Vec::new();
                for (name, ty) in fields {
                    parts.push(format!("{name}: {}", self.value(scope, ty, below, typed)?));
                }
                let from = self.rng.below(parts.len());
                parts.rotate_left(if typed || self.rng.chance(70) { 0 } else { from });
                Some(format!("({})", parts.join(", ")))
            }
            Array(n, of) => {
                let parts: Option<Vec<String>> = (0..*n).map(|_| self.value(scope, of, below, typed)).collect();
                Some(format!("[{}]", parts?.join(", ")))
            }
            // (nothing is written through a pointer to a literal)
            Pointer(true, _) | Slice(true, _) => None,
            Pointer(false, to) => match self.body(to) {
                Struct(_) | Array(..) if !typed || !matches!(**to, Named(_) | Applied(..)) => {
                    let to = self.body(to);
                    Some(format!("&{}", self.written(scope, &to, depth, typed)?))
                }
                _ => None,
            },
            Slice(false, of) => {
                let one = self.value(scope, of, below, true)?;
                let more: Option<Vec<String>> = (0..self.rng.below(3)).map(|_| self.value(scope, of, below, typed)).collect();
                let all = [vec![one], more?].concat().join(", ");
                Some(if typed { format!("(&[{all}])[..]") } else { format!("&[{all}]") })
            }
            Named(_) | Applied(..) => {
                let Struct(fields) = self.body(ty) else {
                    let body = self.body(ty);
                    return if typed { None } else { self.written(scope, &body, depth, false) };
                };
                if !typed && self.rng.chance(50) {
                    return self.written(scope, &Struct(fields), depth, false);
                }
                let named = self.rng.chance(40);
                let mut parts = Vec::new();
                for (name, ty) in &fields {
                    let value = self.value(scope, ty, below, false)?;
                    parts.push(if named { format!("{name}: {value}") } else { value });
                }
                if self.slips() {
                    parts.pop();
                }
                Some(format!("{}({})", self.text(ty), parts.join(", ")))
            }
        }
    }

    /// The name of a function that takes and gives these types: the one the
    /// body was given, or a plain one, where no parameter is among them.
    fn function_for(&mut self, scope: &Scope, takes: &[Ty], gives: &Ty) -> Option<String> {
        if let Some((own, own_gives)) = &scope.by {
            if own == takes && own_gives == gives {
                return Some("by".into());
            }
        }
        if takes.iter().chain([gives]).any(|ty| (0..PARAMS.len()).any(|i| mentions(ty, i))) {
            return None;
        }
        if self.slips() && !self.given.is_empty() {
            return Some(format!("given{}", self.rng.below(self.given.len())));
        }
        if let Some(had) = self.given.iter().position(|(a, b, _)| a == takes && b == gives) {
            return Some(format!("given{had}"));
        }
        let vars: Vec<Var> = takes.iter().enumerate().map(|(i, ty)| Var { name: format!("x{i}"), ty: ty.clone(), fixed: false }).collect();
        let params: Vec<String> = vars.iter().map(|var| format!("{}: {}", var.name, self.text(&var.ty))).collect();
        let scope = Scope { vars, ..Scope::default() };
        let funcs = std::mem::take(&mut self.funcs);
        let value = self.value(&scope, gives, 1, false);
        self.funcs = funcs;
        let name = format!("given{}", self.given.len());
        let text = format!("func {name}({}) -> {} => {}\n", params.join(", "), self.text(gives), value?);
        self.given.push((takes.to_vec(), gives.clone(), text));
        Some(name)
    }

    /// A call of a generic. `want`: the type it has to give.
    fn call(&mut self, scope: &Scope, want: Option<&Ty>, depth: usize) -> Option<String> {
        if let (Some((takes, gives)), true) = (scope.by.clone(), self.rng.chance(40)) {
            if want.is_none_or(|want| *want == gives) {
                let args: Option<Vec<String>> = takes.iter().map(|ty| self.value(scope, ty, depth, false)).collect();
                return Some(format!("by({})", args?.join(", ")));
            }
        }
        if self.funcs.is_empty() {
            return None;
        }
        let at = self.rng.below(self.funcs.len());
        let func = &self.funcs[at];
        let mut found = vec![None; func.classes.len()];
        if want.is_some_and(|want| !matched(&func.result, want, &mut found)) {
            return None;
        }
        let (name, classes, by) = (func.name.clone(), func.classes.clone(), func.by.clone());
        let params: Vec<Ty> = func.params.iter().map(|(_, ty)| ty.clone()).collect();
        let mut types = Vec::new();
        for (class, found) in classes.iter().zip(found) {
            let ty = found.unwrap_or_else(|| self.argument(class, scope));
            if !is_of(&ty, class, &scope.classes) && !self.slips() {
                return None;
            }
            types.push(ty);
        }
        // (each type is found in what an argument says by itself, or is
        // written)
        let decided = (0..classes.len()).all(|i| params.iter().any(|ty| mentions(ty, i)));
        let written = !decided || self.rng.chance(50);
        let mut args = Vec::new();
        for (i, ty) in params.iter().enumerate() {
            let first = (0..classes.len()).any(|p| mentions(ty, p) && !params[..i].iter().any(|before| mentions(before, p)));
            let typed = !written && (first || self.rng.chance(40));
            args.push(self.value(scope, &replaced(ty, &types), depth, typed)?);
        }
        let mut comptime = Vec::new();
        if written {
            for ty in &types {
                let ty = if self.slips() { self.argument("type", scope) } else { ty.clone() };
                comptime.push(self.text(&ty));
            }
        }
        if let Some((takes, gives)) = by {
            let takes: Vec<Ty> = takes.iter().map(|ty| replaced(ty, &types)).collect();
            comptime.push(self.function_for(scope, &takes, &replaced(&gives, &types))?);
        }
        if self.slips() {
            args.pop();
        }
        if self.rng.chance(30) && !args.is_empty() {
            let first = args.remove(0);
            let plain = first.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
                && !first.starts_with(|c: char| c.is_ascii_digit());
            let receiver = if plain || first.starts_with('[') || first.starts_with('(') && first.ends_with(')') {
                first
            } else {
                format!("({first})")
            };
            return Some(format!("{receiver}.{name}({})", [comptime, args].concat().join(", ")));
        }
        Some(format!("{name}({})", [comptime, args].concat().join(", ")))
    }

    // ------------------------------------------------------------- statements

    fn statements(&mut self, scope: &mut Scope, count: usize, depth: usize, out: &mut Vec<String>) {
        let had = scope.vars.len();
        for _ in 0..count {
            self.statement(scope, depth, out);
        }
        scope.vars.truncate(had);
    }

    /// A type that a variable of the body has.
    fn local(&mut self, scope: &Scope) -> Ty {
        let inner = self.argument("type", scope);
        if self.rng.chance(40) {
            self.around(&inner, 0)
        } else {
            inner
        }
    }

    fn block(&mut self, scope: &mut Scope, depth: usize, out: &mut Vec<String>) {
        let mut inner = Vec::new();
        let count = 1 + self.rng.below(2);
        self.statements(scope, count, depth, &mut inner);
        out.extend(inner.iter().map(|line| format!("  {line}")));
    }

    fn statement(&mut self, scope: &mut Scope, depth: usize, out: &mut Vec<String>) {
        match self.rng.below(if depth == 0 { 6 } else { 10 }) {
            0..=2 => {
                let (ty, typed) = (self.local(scope), self.rng.chance(50));
                let Some(value) = self.value(scope, &ty, 2, typed) else { return };
                let name = self.name("v");
                let written = if typed { String::new() } else { format!(": {}", self.text(&ty)) };
                out.push(format!("let {name}{written} = {value}"));
                scope.vars.push(Var { name, ty, fixed: false });
            }
            3..=5 => {
                // (a variable, a part of it, or what a pointer writes)
                let mut all = self.places(scope, 2);
                let any = self.slips();
                all.retain(|(_, _, writable)| *writable || any);
                if all.is_empty() {
                    return;
                }
                let (path, ty, _) = self.rng.pick(&all).clone();
                let Some(value) = self.value(scope, &ty, 1, false) else { return };
                out.push(format!("{path} = {value}"));
            }
            6 => {
                let Some(cond) = self.value(scope, &Bool, 1, false) else { return };
                out.push(format!("if {cond} {{"));
                self.block(scope, depth - 1, out);
                if self.rng.chance(50) {
                    out.push("} else {".into());
                    self.block(scope, depth - 1, out);
                }
                out.push("}".into());
            }
            7 => {
                let name = self.name("i");
                out.push(format!("for {name} in {} {{", 1 + self.rng.below(3)));
                scope.vars.push(Var { name, ty: Num("u32"), fixed: true });
                self.block(scope, depth - 1, out);
                scope.vars.pop();
                out.push("}".into());
            }
            _ => {
                // What a slice holds, or an optional
                let all = self.places(scope, 2);
                let one: Vec<Read> = all.into_iter().filter(|(_, ty, _)| matches!(self.body(ty), Slice(..) | Maybe(_))).collect();
                if one.is_empty() {
                    return;
                }
                let (path, ty, _) = self.rng.pick(&one).clone();
                let name = self.name("x");
                let (head, ty) = match self.body(&ty) {
                    Slice(_, of) => match self.rng.below(3) {
                        0 => (format!("for {name} in {path} {{"), *of),
                        1 => (format!("if let {name} = {path}[0] {{"), *of),
                        _ => (format!("if let {name} = &{path}[1] {{"), Pointer(false, of)),
                    },
                    Maybe(to) => (format!("if let {name} = {path} {{"), Pointer(false, to)),
                    _ => return,
                };
                let fixed = head.starts_with("for");
                out.push(head);
                scope.vars.push(Var { name, ty, fixed });
                self.block(scope, depth - 1, out);
                scope.vars.pop();
                out.push("}".into());
            }
        }
    }

    // ----------------------------------------------------------- declarations

    fn function(&mut self) -> String {
        let count = 1 + self.rng.chance(30) as usize;
        let classes: Vec<&'static str> = (0..count).map(|_| CLASSES[self.rng.weighted(&[5, 2, 2, 4, 2])]).collect();
        let mut params = Vec::new();
        for i in 0..count {
            // (something that the parameter's values are read from)
            let ty = match self.rng.chance(55) {
                true => Param(i),
                false => self.around(&Param(i), 1),
            };
            params.push((format!("p{i}"), ty));
        }
        for i in count..count + self.rng.below(3) {
            let inner = if self.rng.chance(70) { Param(self.rng.below(count)) } else { self.number() };
            params.push((format!("p{i}"), if self.rng.chance(50) { inner } else { self.around(&inner, 1) }));
        }
        let by = self.rng.chance(30).then(|| {
            let of = Param(self.rng.below(count));
            let takes = vec![of.clone(); 1 + self.rng.below(2)];
            let gives = if self.rng.chance(60) { of } else { self.rng.pick(&[Bool, Num("u32")]).clone() };
            (takes, gives)
        });
        let vars = params.iter().map(|(name, ty)| Var { name: name.clone(), ty: ty.clone(), fixed: false }).collect();
        let mut scope = Scope { classes: classes.clone(), by: by.clone(), vars };
        let mut body = Vec::new();
        let had = scope.vars.len();
        for _ in 0..self.rng.below(4) {
            self.statement(&mut scope, 2, &mut body);
        }
        // What it gives: something it has
        let mut result = None;
        for _ in 0..6 {
            let ty = match self.rng.below(6) {
                0..=2 => Param(self.rng.below(count)),
                3 => self.number(),
                4 => self.around(&Param(0), 0),
                _ => Bool,
            };
            if let Some(value) = self.value(&scope, &ty, 2, false) {
                result = Some((ty, value));
                break;
            }
        }
        scope.vars.truncate(had);
        let (result, value) = result.unwrap_or((Num("u32"), "1".into()));
        let name = format!("g{}", self.funcs.len());
        let mut head: Vec<String> = Vec::new();
        for (i, class) in classes.iter().enumerate() {
            let class = if self.slips() { *self.rng.pick(&CLASSES) } else { class };
            head.push(format!("comptime {}: {class}", PARAMS[i]));
        }
        if let Some((takes, gives)) = &by {
            let takes: Vec<String> = takes.iter().map(|ty| self.text(ty)).collect();
            head.push(format!("comptime by: ({}) -> {}", takes.join(", "), self.text(gives)));
        }
        head.extend(params.iter().map(|(name, ty)| format!("{name}: {}", self.text(ty))));
        let head = format!("func {name}({}) -> {}", head.join(", "), self.text(&result));
        self.funcs.push(Func { name, classes, by, params, result });
        with_body(&head, &body, &value)
    }

    /// A function that the host calls, with numbers alone.
    fn entry(&mut self, n: usize) -> String {
        let own =
            [("k", Num("u32")), ("i", Num("i32")), ("s", Num("f32")), ("d", Num("f64")), ("w", Num("u64")), ("c", Bool), ("b", Num("u8"))];
        let mut own = own.to_vec();
        if self.wide {
            own.extend([("h", Num("u128")), ("g", Num("u256"))]);
        }
        let vars = own.iter().map(|(name, ty)| Var { name: name.to_string(), ty: ty.clone(), fixed: false }).collect();
        let mut scope = Scope { vars, ..Scope::default() };
        let mut body = Vec::new();
        for _ in 0..1 + self.rng.below(3) {
            // (what a call gives says its type by itself)
            match self.rng.chance(70).then(|| self.call(&scope, None, 2)).flatten() {
                Some(call) => {
                    let name = self.name("r");
                    body.push(format!("let {name} = {call}"));
                }
                None => self.statement(&mut scope, 1, &mut body),
            }
        }
        let result = self.number();
        let value = self.value(&scope, &result, 3, false).unwrap_or_else(|| "0".into());
        let params: Vec<String> = own.iter().map(|(name, ty)| format!("{name}: {}", self.text(ty))).collect();
        with_body(&format!("export func run{n}({}) -> {}", params.join(", "), self.text(&result)), &body, &value)
    }
}

fn with_body(head: &str, body: &[String], value: &str) -> String {
    if body.is_empty() {
        return format!("{head} => {value}\n");
    }
    let lines: String = body.iter().map(|line| format!("  {line}\n")).collect();
    format!("{head} {{\n{lines}  return {value}\n}}\n")
}
