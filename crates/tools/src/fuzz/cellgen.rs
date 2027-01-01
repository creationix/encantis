//! Writes programs of literals behind addresses, up to three deep, that
//! meet the type they are read as only after they have agreed with others:
//! as the receiver of a method, as the elements of a literal or the
//! branches of an `if` that is one, in a set of sets, as an element picked
//! of a literal, and where a `??` or a `let` gives it on. The place may take
//! an optional, of which some literals are none. Some numbers are written
//! with a narrower type than the place has, some fit the type of the place
//! and not the one that a literal has by default, and some are known only
//! where the program runs.
//!
//! What such a literal is laid out as is no part of what it says, so the
//! bytes of its cell show nothing wrong. Each program gives the sum of the
//! numbers it reads through the addresses, each times a weight of its own,
//! and that is what the two compilers are compared on. The bytes that stand
//! beside a cell written past its end are read too, as the sum is taken
//! after everything that the program lays out has been stored.

use super::rng::Rng;

/// The first line of every program written here.
pub const MARK: &str = "// literals behind addresses, read as the type they meet last\n";

#[derive(Clone)]
enum Shape {
    Number(&'static str),
    /// `*T`
    Pointer(Box<Shape>),
    /// `[]T` of numbers
    Slice(&'static str),
    /// `?*T`, `?[]T`
    Optional(Box<Shape>),
    Array(usize, Box<Shape>),
    /// A tuple; with names, a struct written in place
    Fields(Vec<(Option<&'static str>, Shape)>),
}

const NAMES: [&str; 3] = ["x", "y", "z"];

/// The parameters of every function that writes a literal
const HEAD: &str = "c: bool, a: i8, u: u8, i: i32, n: u32, s: f32";

struct Gen<'r> {
    rng: &'r mut Rng,
    out: String,
    /// A number written so far has a narrower type than its place
    narrow: bool,
    /// The literals of a struct name its fields (those that agree with
    /// each other all do, or none)
    by_name: bool,
}

pub fn program(rng: &mut Rng) -> String {
    let mut g = Gen { rng, out: String::from(MARK), narrow: false, by_name: false };
    for n in 0..1 + g.rng.below(3) {
        g.site(n);
    }
    g.out
}

impl Gen<'_> {
    /// One type, a function that reads all of a value of it, and a function
    /// that gives it literals.
    fn site(&mut self, n: usize) {
        let deep = 1 + self.rng.weighted(&[2, 5, 4]);
        let address = self.address(deep);
        let optional = self.rng.chance(25);
        let shape = if optional { Shape::Optional(Box::new(address.clone())) } else { address.clone() };
        let ty = text(&shape);
        let mut reads = Vec::new();
        numbers(&shape, "r", &mut reads);
        let weighed: Vec<String> = reads.iter().enumerate().map(|(i, read)| format!("({read} to f64) * {}.0", 2 * i + 3)).collect();
        self.out.push_str(&format!("func read{n}(r: {ty}) -> f64 => {}\n", weighed.join(" + ")));
        let several = 2 + self.rng.below(2);
        let all: Vec<String> = (0..several).map(|i| format!("r[{i}].read{n}() * {}.0", i + 1)).collect();
        self.out.push_str(&format!("func all{n}(r: [{several}]{ty}) -> f64 => {}\n", all.join(" + ")));
        // (a value of the type that exists already)
        (self.narrow, self.by_name) = (false, self.rng.chance(50));
        let there = self.value(&shape, false);
        self.out.push_str(&format!("func there{n}({HEAD}) -> {ty} => {there}\n"));
        let there = format!("let q = there{n}(c, a, u, i, n, s)");
        let mut form = self.rng.below(15);
        // (an element that may not be there is no optional of one)
        if optional && form == 7 {
            form = 13;
        }
        let body = match form {
            0 | 1 => format!("=> {}.read{n}()", self.branches(&shape)),
            2 | 3 => format!("=> {}.all{n}()", self.elements(&shape, several)),
            4 => format!("=> read{n}({})", self.branches(&shape)),
            5 => format!("=> all{n}({})", self.elements(&shape, several)),
            6 => format!("=> {}[{}].read{n}()", self.elements(&shape, several), self.rng.below(several)),
            7 => format!("=> ((&{})[n] ?? {}).read{n}()", self.elements(&shape, several), self.value(&shape, true)),
            8 => format!("=> ({}).read{n}()", self.value(&shape, true)),
            9 => {
                // (a set of sets: the addresses there are say the type)
                let mut sets = [format!("[q; {several}]"), self.elements(&shape, several)];
                if self.rng.chance(50) {
                    sets.swap(0, 1);
                }
                format!("{{\n  {there}\n  let v = [{}]\n  return v[0].all{n}() + v[1].all{n}() * 5.0\n}}", sets.join(", "))
            }
            13 => {
                let there = self.value(&address, false);
                self.out.push_str(&format!("func maybe{n}({HEAD}) -> ?{} => if c {{ none }} else {{ {there} }}\n", text(&address)));
                let fallback = match self.rng.below(3) {
                    0 => self.branches(&address),
                    1 => format!("{}[{}]", self.elements(&address, several), self.rng.below(several)),
                    _ => self.value(&address, true),
                };
                format!("=> (maybe{n}(c, a, u, i, n, s) ?? {fallback}).read{n}()")
            }
            14 if optional => format!("=> (if c {{ none }} else {{ {} }}).read{n}()", self.value(&address, true)),
            10 => format!("{{\n  let v: {ty} = {}\n  return v.read{n}()\n}}", self.branches(&shape)),
            11 => {
                let (first, second) = (self.elements(&shape, several), self.elements(&shape, several));
                format!("=> (if c {{ {first} }} else {{ {second} }}).all{n}()")
            }
            _ => {
                let (first, second) = (self.value(&shape, true), self.value(&shape, true));
                let v = format!("if c {{ q }} elif n < 2 {{ {first} }} else {{ {second} }}");
                format!("{{\n  {there}\n  let v = {v}\n  return v.read{n}() + q.read{n}()\n}}")
            }
        };
        self.out.push_str(&format!("export func sum{n}({HEAD}) -> f64 {body}\n"));
    }

    fn branches(&mut self, shape: &Shape) -> String {
        let (first, second) = (self.value(shape, true), self.value(shape, true));
        if self.rng.chance(20) {
            let third = self.value(shape, true);
            return format!("(if c {{ {first} }} elif n < 3 {{ {second} }} else {{ {third} }})");
        }
        format!("(if c {{ {first} }} else {{ {second} }})")
    }

    fn elements(&mut self, shape: &Shape, count: usize) -> String {
        if self.rng.chance(10) {
            return format!("[{}; {count}]", self.value(shape, true));
        }
        format!("[{}]", (0..count).map(|_| self.value(shape, true)).collect::<Vec<_>>().join(", "))
    }

    fn number(&mut self) -> &'static str {
        const TYPES: [&str; 10] = ["i32", "i64", "u8", "u16", "u32", "u64", "i16", "f32", "f64", "u128"];
        TYPES[self.rng.weighted(&[8, 6, 2, 2, 4, 2, 2, 1, 3, 1])]
    }

    /// An address with `deep` addresses one behind another.
    fn address(&mut self, deep: usize) -> Shape {
        if deep == 1 && self.rng.chance(25) {
            return Shape::Slice(self.number());
        }
        Shape::Pointer(Box::new(match self.rng.below(5) {
            0 if deep == 1 => Shape::Number(self.number()),
            0 | 1 => Shape::Array(1 + self.rng.below(2), Box::new(self.part(deep - 1))),
            _ => {
                let named = self.rng.chance(40);
                let (inner, count) = (self.rng.below(2), 2 + self.rng.below(2));
                let mut fields = Vec::new();
                for (i, name) in NAMES.into_iter().enumerate().take(count) {
                    fields.push((named.then_some(name), self.part(if i == inner { deep - 1 } else { 0 })));
                }
                Shape::Fields(fields)
            }
        }))
    }

    fn part(&mut self, deep: usize) -> Shape {
        if deep > 0 {
            let address = self.address(deep);
            if self.rng.chance(15) {
                return Shape::Optional(Box::new(address));
            }
            address
        } else {
            Shape::Number(self.number())
        }
    }

    /// A literal of the shape. `alone`: no place says its type where it is
    /// written, and one of its numbers may have a narrower one.
    fn value(&mut self, shape: &Shape, alone: bool) -> String {
        match shape {
            Shape::Number(ty) => self.leaf(ty, alone),
            Shape::Optional(of) => {
                if self.rng.chance(15) {
                    return "none".to_string();
                }
                self.value(of, alone)
            }
            // (a variable has no address)
            Shape::Pointer(of) => match **of {
                Shape::Number(ty) => format!("&{}", self.written(ty, alone)),
                _ => format!("&{}", self.value(of, alone)),
            },
            Shape::Slice(ty) => {
                let count = if self.rng.chance(15) { 1 + self.rng.below(3) } else { 2 };
                format!("&[{}]", (0..count).map(|_| self.leaf(ty, alone)).collect::<Vec<_>>().join(", "))
            }
            Shape::Array(n, elem) => {
                if self.rng.chance(12) {
                    return format!("[{}; {n}]", self.value(elem, alone));
                }
                format!("[{}]", (0..*n).map(|_| self.value(elem, alone)).collect::<Vec<_>>().join(", "))
            }
            Shape::Fields(fields) => {
                let mut parts = Vec::new();
                for (name, field) in fields {
                    let value = self.value(field, alone);
                    match name {
                        Some(name) if self.by_name => {
                            let at = self.rng.below(parts.len() + 1);
                            parts.insert(at, format!("{name}: {value}"));
                        }
                        _ => parts.push(value),
                    }
                }
                format!("({})", parts.join(", "))
            }
        }
    }

    /// A number for a place of the type: one written, or known only where
    /// the program runs.
    fn leaf(&mut self, ty: &'static str, alone: bool) -> String {
        if self.rng.chance(20) {
            let runs: &[&str] = match ty {
                "i64" | "i32" => &["a", "u", "(a + 1)", "i"],
                "i16" => &["a", "u", "(a + 1)"],
                "u64" | "u32" | "u128" => &["u", "n", "(n ^ 5)"],
                "u16" | "u8" => &["u"],
                _ => &["s", "(s + 0.5)"],
            };
            return self.rng.pick(runs).to_string();
        }
        self.written(ty, alone)
    }

    /// A number written with no type, with that of the place, or with a
    /// narrower one.
    fn written(&mut self, ty: &'static str, alone: bool) -> String {
        let small = 1 + self.rng.below(99);
        // (what the default type, or a narrower one, does not hold: past an
        // i32, past an i64, a float that an f32 rounds)
        if self.rng.chance(12) {
            let wide = match ty {
                "i64" if small.is_multiple_of(2) => format!("-{}", 5_000_000_000 + small as u64),
                "i64" => (5_000_000_000 + small as u64).to_string(),
                "u64" => (18_446_744_073_709_551_500 + small as u64).to_string(),
                "u32" => (4_000_000_000 + small as u64).to_string(),
                "u128" => (u128::MAX - small as u128).to_string(),
                "i32" => (70_000 + small).to_string(),
                "u16" => (60_000 + small).to_string(),
                "i16" => (300 + small).to_string(),
                "u8" => (130 + small).to_string(),
                _ => format!("{small}.1"),
            };
            return if alone && self.rng.chance(20) { format!("({wide}:{ty})") } else { wide };
        }
        let bare = if ty.starts_with('f') { format!("{small}.5") } else { small.to_string() };
        let narrower: &[&str] = match ty {
            "i64" => &["i8", "i32", "u8", "u32", "i16"],
            "i32" => &["i8", "u8", "i16", "u16"],
            "i16" => &["i8", "u8"],
            "u64" => &["u8", "u16", "u32"],
            "u128" => &["u8", "u32", "u64"],
            "u32" => &["u8", "u16"],
            "u16" => &["u8"],
            "f64" => &["f32"],
            _ => &[],
        };
        // (one of them in a function shows the most: more hide each other)
        if alone && !narrower.is_empty() && self.rng.chance(if self.narrow { 5 } else { 30 }) {
            self.narrow = true;
            return format!("({bare}:{})", self.rng.pick(narrower));
        }
        if alone && self.rng.chance(8) {
            return format!("({bare}:{ty})");
        }
        bare
    }
}

fn text(shape: &Shape) -> String {
    match shape {
        Shape::Number(name) => name.to_string(),
        Shape::Pointer(of) => format!("*{}", text(of)),
        Shape::Slice(of) => format!("[]{of}"),
        Shape::Optional(of) => format!("?{}", text(of)),
        Shape::Array(n, elem) => format!("[{n}]{}", text(elem)),
        Shape::Fields(fields) => {
            let one = |(name, shape): &(Option<&str>, Shape)| match name {
                Some(name) => format!("{name}: {}", text(shape)),
                None => text(shape),
            };
            format!("({})", fields.iter().map(one).collect::<Vec<_>>().join(", "))
        }
    }
}

/// A literal that stands for an address that is none.
fn instead(shape: &Shape) -> String {
    match shape {
        Shape::Number(ty) => (if ty.starts_with('f') { "7.0" } else { "7" }).to_string(),
        Shape::Pointer(of) => format!("&{}", instead(of)),
        Shape::Slice(ty) => format!("&[{0}, {0}]", instead(&Shape::Number(ty))),
        Shape::Optional(_) => "none".to_string(),
        Shape::Array(n, elem) => format!("[{}]", vec![instead(elem); *n].join(", ")),
        Shape::Fields(fields) => format!("({})", fields.iter().map(|(_, field)| instead(field)).collect::<Vec<_>>().join(", ")),
    }
}

/// How each number that a value reaches is read.
fn numbers(shape: &Shape, at: &str, out: &mut Vec<String>) {
    // (one of several registers by all of them, as it is no float's yet)
    let whole = |ty: &str, at: &str| if ty == "u128" { format!("(({at} ^ {at} >> 64) to u64)") } else { at.to_string() };
    match shape {
        Shape::Number(ty) => out.push(whole(ty, at)),
        Shape::Pointer(of) => match **of {
            Shape::Array(..) | Shape::Fields(_) => numbers(of, at, out),
            _ => numbers(of, &format!("{at}.*"), out),
        },
        Shape::Optional(of) => numbers(of, &format!("({at} ?? {})", instead(of)), out),
        Shape::Slice(ty) => {
            let none = if ty.starts_with('f') { "77.0" } else { "77" };
            out.push(format!("{at}.len"));
            (0..3).for_each(|i| out.push(whole(ty, &format!("({at}[{i}] ?? {none})"))));
        }
        Shape::Array(n, elem) => (0..*n).for_each(|i| numbers(elem, &format!("{at}[{i}]"), out)),
        Shape::Fields(fields) => {
            for (i, (name, field)) in fields.iter().enumerate() {
                let part = name.map_or(i.to_string(), str::to_string);
                numbers(field, &format!("{at}.{part}"), out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Most programs are accepted: what they give is the comparison.
    #[test]
    fn most_programs_are_accepted() {
        let accepted = (0..200u64).filter(|&index| {
            let source = program(&mut Rng::of(7, index));
            encantis_core::compile(&source, encantis_core::Options::default()).module.is_some()
        });
        assert!(accepted.count() > 100);
    }
}
