//! Calls of generics whose types are found, given literals behind addresses,
//! some deep, in tuples, arrays and the branches of an `if`: beside the same
//! call of the function written by hand. An instance is the function that
//! would be written for its types (reference 8.4), so the modules are the same
//! bytes, the order of their data too.
//! `made_generic` rewrites the programs of the repository, few of which have
//! such arguments.

use crate::fuzz::rng::Rng;

/// The type of a parameter, over the type `T`.
enum Shape {
    T,
    Byte,
    Pointer(Box<Shape>),
    Optional(Box<Shape>),
    Slice(Box<Shape>),
    Pair(Box<Shape>),
    Tuple(Box<Shape>, Box<Shape>),
}

/// The types that `T` is found to be, each with some that widen to it and to
/// each other, the least first.
const TYPES: [(&str, &[&str]); 8] = [
    ("i32", &["u8", "i16"]),
    ("i64", &["u8", "u16", "i32"]),
    ("u32", &["u8", "u16"]),
    ("u64", &["u8", "u32"]),
    ("i16", &["i8"]),
    ("f64", &["f32"]),
    ("f32", &[]),
    ("u8", &[]),
];

/// A literal after `&` is no address itself, so what a pointer is to is
/// drawn as one that is not.
fn shape(rng: &mut Rng, depth: u32, pointee: bool) -> Shape {
    if depth == 0 {
        return Shape::T;
    }
    let of = |rng: &mut Rng, pointee| Box::new(shape(rng, depth - 1, pointee));
    match rng.below(10) {
        0 => Shape::T,
        1..=3 if !pointee => Shape::Pointer(of(rng, true)),
        4 if !pointee => Shape::Optional(of(rng, true)),
        5 if !pointee => Shape::Slice(of(rng, false)),
        6 | 7 => Shape::Pair(of(rng, false)),
        8 => Shape::Tuple(of(rng, false), Box::new(Shape::Byte)),
        _ => {
            let first = of(rng, false);
            Shape::Tuple(first, of(rng, false))
        }
    }
}

fn written(shape: &Shape, t: &str) -> String {
    match shape {
        Shape::T => t.to_string(),
        Shape::Byte => "u8".to_string(),
        Shape::Pointer(to) => format!("*{}", written(to, t)),
        Shape::Optional(to) => format!("?*{}", written(to, t)),
        Shape::Slice(of) => format!("[]{}", written(of, t)),
        Shape::Pair(of) => format!("[2]{}", written(of, t)),
        Shape::Tuple(a, b) => format!("({}, {})", written(a, t), written(b, t)),
    }
}

/// Where a value stands. In a member of a set, an element or a part of a
/// branch, no `if` of addresses is written: when what it lays out has its turn
/// may differ there from the function by hand (docs/design/rust-compiler.md,
/// The order of cells).
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Alone,
    Branch,
    Member,
}

struct Call<'r> {
    rng: &'r mut Rng,
    t: &'static str,
    narrower: &'static [&'static str],
    numbers: u32,
}

impl Call<'_> {
    /// A number for a `T`: with no type, of a narrower one, or a variable.
    fn number(&mut self, shape: &Shape) -> String {
        self.numbers += 1;
        let float = self.t.starts_with('f') && matches!(shape, Shape::T);
        let text = if float { format!("{}.5", self.numbers) } else { self.numbers.to_string() };
        if matches!(shape, Shape::Byte) || self.rng.chance(60) {
            return text;
        }
        let of = match self.narrower {
            [] => self.t,
            some if self.rng.chance(70) => some[self.rng.below(some.len())],
            _ => self.t,
        };
        if self.rng.chance(50) {
            format!("({text}:{of})")
        } else {
            format!("v_{of}")
        }
    }

    fn value(&mut self, shape: &Shape, depth: u32, place: Place) -> String {
        let number = matches!(shape, Shape::T | Shape::Byte);
        if depth < 3 && (number || place != Place::Member) && self.rng.chance(if number { 10 } else { 30 }) {
            let (one, two) = (self.value(shape, depth + 1, Place::Branch), self.value(shape, depth + 1, Place::Branch));
            return format!("(if c {{ {one} }} else {{ {two} }})");
        }
        match shape {
            Shape::T | Shape::Byte => self.number(shape),
            Shape::Optional(_) if self.rng.chance(15) => "none".to_string(),
            // (what `&` is before is a literal)
            Shape::Pointer(to) | Shape::Optional(to) => match self.value(to, 3, Place::Member) {
                name if name.starts_with('v') => format!("&({name} + {})", if self.t.starts_with('f') { "0.5" } else { "0" }),
                literal => format!("&{literal}"),
            },
            Shape::Slice(of) => {
                let elements: Vec<String> = (0..self.rng.range(1, 3)).map(|_| self.value(of, depth + 1, Place::Member)).collect();
                format!("&[{}]", elements.join(", "))
            }
            Shape::Pair(of) => format!("[{}, {}]", self.value(of, depth + 1, Place::Member), self.value(of, depth + 1, Place::Member)),
            Shape::Tuple(a, b) => {
                let part = if place == Place::Alone { place } else { Place::Member };
                format!("({}, {})", self.value(a, depth + 1, part), self.value(b, depth + 1, part))
            }
        }
    }
}

/// A program with a call of a generic, and the one of the function written
/// by hand for the type that is found.
pub fn call(seed: u64, index: u64) -> (String, String) {
    let mut rng = Rng::of(seed, index);
    let (t, narrower) = TYPES[rng.below(TYPES.len())];
    let shapes: Vec<Shape> = (0..rng.range(1, 2)).map(|_| shape(&mut rng, 3, false)).collect();
    let mut call = Call { rng: &mut rng, t, narrower, numbers: 0 };
    let mut args: Vec<String> = shapes.iter().map(|shape| call.value(shape, 0, Place::Alone)).collect();
    // (one argument has the type, before the others or after them)
    let last = rng.chance(50);
    let at = if last { args.len() } else { 0 };
    args.insert(at, format!("v_{t}"));
    let source = |head: &str, name: &str| {
        let mut params: Vec<String> = shapes.iter().enumerate().map(|(i, shape)| format!("p{i}: {}", written(shape, name))).collect();
        params.insert(at, format!("x: {name}"));
        let vars: Vec<String> = TYPES.iter().map(|(t, _)| *t).chain(["i8", "u16"]).map(|t| format!("v_{t}: {t}")).collect();
        format!(
            "func f({head}{}) -> u32 => 1\nexport func g({}, c: bool) -> u32 => f({})\n",
            params.join(", "),
            vars.join(", "),
            args.join(", ")
        )
    };
    (source("comptime T: type, ", "T"), source("", t))
}
