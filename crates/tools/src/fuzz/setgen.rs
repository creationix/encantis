//! Writes programs of literals whose parts decide each other's type: arrays
//! of arrays, of tuples and of structs, whose numbers are written with a
//! type or without one, at any depth. Each is given to every place that a
//! literal goes to: `data`, a literal after `&` that is made where the
//! program runs, a variable, a result, a store, the receiver of a method, a
//! literal of which one part is taken. An optional address among them is
//! none, or that of another literal.
//!
//! What a number is beside another (`0.1` beside a `1.5:f32`, in the same
//! place of two rows) shows in its bytes, which the two compilers are
//! compared on, and in the sum of all the numbers, which each program
//! gives.

use super::rng::Rng;

/// The first line of every program written here.
pub const MARK: &str = "// literals whose parts decide each other's type\n";

#[derive(Clone)]
enum Shape {
    Number(&'static str),
    Array(usize, Box<Shape>),
    /// A tuple; with names, a struct written in place
    Fields(Vec<(Option<&'static str>, Shape)>),
    /// One that a `type` declares
    Named(usize),
    /// `?*T`
    Maybe(Box<Shape>),
}

const NAMES: [&str; 3] = ["x", "y", "z"];
const FLOATS: [&str; 9] = ["0.1", "1.5", "0.3", "2.0", "0.7", "-0.1", "-2.5", "(0.1)", "third"];
const NUMBERS: [&str; 7] = ["0", "1", "3", "7", "200", "300", "70000"];

struct Gen<'r> {
    rng: &'r mut Rng,
    types: Vec<Vec<(Option<&'static str>, Shape)>>,
    /// Whether the value is made where the program runs: it can read the
    /// parameters then
    runs: bool,
    /// How many of a hundred numbers may not fit
    misfits: u32,
}

pub fn program(rng: &mut Rng) -> String {
    let mut g = Gen { rng, types: Vec::new(), runs: false, misfits: 2 };
    let mut out = String::from(MARK);
    out.push_str("def third = 0.3\ndef typed = 0.7:f32\n");
    for name in ["P", "Q"].iter().take(g.rng.below(3)) {
        let fields = g.fields(1, true);
        out.push_str(&format!("type {name} = {}\n", g.fields_text(&fields)));
        g.types.push(fields);
    }
    for n in 0..1 + g.rng.below(3) {
        out.push_str(&g.site(n));
    }
    out
}

impl Gen<'_> {
    /// One literal in one place, and a function that gives the sum of its
    /// numbers.
    fn site(&mut self, n: usize) -> String {
        let shape = self.aggregate(2);
        let ty = self.text(&shape);
        let head = format!("export func sum{n}(k: f64, s: f32, n: u32, c: bool) -> f64 {{\n");
        let sum = |g: &Gen, of: &str| {
            let mut reads = Vec::new();
            g.reads(&shape, of, &mut reads);
            format!("  return {}\n}}\n", reads.join(" + "))
        };
        let place = self.rng.below(16);
        self.runs = place > 4;
        self.misfits = if matches!(place, 12 | 13) { 8 } else { 2 };
        let value = self.value(&shape);
        match place {
            0..=2 => format!("data d{n}: *{ty} = {value}\n{head}{}", sum(self, &format!("d{n}"))),
            3 => format!("data d{n} = {value}\n{head}{}", sum(self, &format!("d{n}"))),
            4 => {
                let Shape::Array(_, elem) = &shape else {
                    return format!("data d{n} = mut {value}\n{head}{}", sum(self, &format!("d{n}")));
                };
                let elem = self.text(elem);
                format!("data d{n}: []{elem} = {value}\n{head}  return d{n}.len to f64\n}}\n")
            }
            5 | 6 => format!("{head}  let v: *{ty} = &{value}\n{}", sum(self, "v")),
            7 => format!("{head}  let v = &{value}\n{}", sum(self, "v")),
            8 => format!("{head}  let v: {ty} = {value}\n{}", sum(self, "v")),
            9 => format!("{head}  let v = {value}\n{}", sum(self, "v")),
            10 => format!(
                "func made{n}(k: f64, s: f32, n: u32, c: bool) -> {ty} => {value}\n{head}  let v = made{n}(k, s, n, c)\n{}",
                sum(self, "v")
            ),
            12 | 13 => {
                let (star, amp) = if place == 12 { ("*", "&") } else { ("", "") };
                let more = self.value(&shape);
                let of = match self.rng.below(4) {
                    0 => format!("({amp}{value})"),
                    1 => format!("[{amp}{value}, {amp}{more}][n & 1]"),
                    _ => format!("(if c {{ {amp}{value} }} else {{ {amp}{more} }})"),
                };
                format!("func of{n}(v: {star}{ty}) -> f64 {{\n{}{head}  return {of}.of{n}()\n}}\n", sum(self, "v"))
            }
            14 | 15 => {
                let address = place == 14;
                let given = self.rng.chance(60);
                let taken = self.taken(&shape, address, given, 1);
                let to = if given { format!(": {}{ty}", if address { "*" } else { "" }) } else { String::new() };
                format!("{head}  let v{to} = {taken}\n{}", sum(self, "v"))
            }
            _ => {
                self.runs = false;
                let first = self.value(&shape);
                format!("data m{n}: *mut {ty} = mut {first}\n{head}  m{n}.* = {value}\n{}", sum(self, &format!("m{n}")))
            }
        }
    }

    /// A literal of which a part is taken: a value of the shape, or its
    /// address. (The two compilers lay out what is dropped in another order
    /// where no type is given, so it has no address then.)
    fn taken(&mut self, shape: &Shape, address: bool, given: bool, depth: usize) -> String {
        let amp = if address { "&" } else { "" };
        let one = |g: &mut Self| match depth {
            1 if g.rng.chance(25) => g.taken(shape, address, given, 0),
            _ => format!("{amp}{}", g.value(shape)),
        };
        let (value, more) = (one(self), one(self));
        let other = if address && !given {
            "7".to_string()
        } else {
            let other = self.aggregate(1);
            self.value(&other)
        };
        match self.rng.below(8) {
            0 | 1 => format!("({value}, {other}).0"),
            2 => format!("({other}, {value}).1"),
            3 => format!("(x: {value}, y: {other}).x"),
            4 => format!("[{value}, {more}][{}]", self.rng.below(2)),
            5 => format!("[{value}, {more}][n & 1]"),
            _ => format!("(if c {{ ({value}, 1) }} else {{ ({more}, 2) }}).0"),
        }
    }

    fn number(&mut self) -> Shape {
        const TYPES: [&str; 8] = ["f64", "f32", "u8", "u16", "u32", "u64", "i32", "u256"];
        Shape::Number(TYPES[self.rng.weighted(&[10, 4, 1, 1, 2, 2, 1, 1])])
    }

    fn aggregate(&mut self, depth: usize) -> Shape {
        match self.rng.below(if self.types.is_empty() { 8 } else { 10 }) {
            0..=4 => Shape::Array(1 + self.rng.below(3), Box::new(self.shape(depth))),
            5..=7 => {
                let named = self.rng.chance(50);
                Shape::Fields(self.fields(depth, named))
            }
            _ => Shape::Named(self.rng.below(self.types.len())),
        }
    }

    fn shape(&mut self, depth: usize) -> Shape {
        if depth == 0 || self.rng.chance(35) {
            return self.number();
        }
        if self.rng.chance(12) {
            return Shape::Maybe(Box::new(self.shape(depth - 1)));
        }
        self.aggregate(depth - 1)
    }

    /// (a tuple has two parts at least)
    fn fields(&mut self, depth: usize, named: bool) -> Vec<(Option<&'static str>, Shape)> {
        let count = 2 + self.rng.below(2);
        (0..count).map(|i| (named.then_some(NAMES[i]), self.shape(depth.saturating_sub(1)))).collect()
    }

    fn fields_text(&self, fields: &[(Option<&'static str>, Shape)]) -> String {
        let one = |(name, shape): &(Option<&str>, Shape)| match name {
            Some(name) => format!("{name}: {}", self.text(shape)),
            None => self.text(shape),
        };
        format!("({})", fields.iter().map(one).collect::<Vec<_>>().join(", "))
    }

    fn text(&self, shape: &Shape) -> String {
        match shape {
            Shape::Number(name) => name.to_string(),
            Shape::Array(n, elem) => format!("[{n}]{}", self.text(elem)),
            Shape::Fields(fields) => self.fields_text(fields),
            Shape::Named(id) => ["P", "Q"][*id].to_string(),
            Shape::Maybe(to) => format!("?*{}", self.text(to)),
        }
    }

    /// Every number of a value, as an `f64`.
    fn reads(&self, shape: &Shape, at: &str, out: &mut Vec<String>) {
        match shape {
            // (a number of several registers is no float's yet)
            Shape::Number("u256") => out.push(format!("((({at} ^ {at} >> 192) to u64) to f64)")),
            Shape::Number(_) => out.push(format!("({at} to f64)")),
            Shape::Array(n, elem) => (0..*n).for_each(|i| self.reads(elem, &format!("{at}[{i}]"), out)),
            Shape::Fields(fields) => {
                for (i, (name, field)) in fields.iter().enumerate() {
                    let part = name.map_or(i.to_string(), str::to_string);
                    self.reads(field, &format!("{at}.{part}"), out);
                }
            }
            Shape::Named(id) => self.reads(&Shape::Fields(self.types[*id].clone()), at, out),
            Shape::Maybe(to) => {
                // (a name of its own in each that is inside another)
                let name = "q".repeat(1 + at.chars().take_while(|&c| c == 'q').count());
                let mut inside = Vec::new();
                self.reads(to, &format!("{name}.*"), &mut inside);
                out.push(format!("(if let {name} = {at} {{ {} }} else {{ 0.5 }})", inside.join(" + ")));
            }
        }
    }

    fn value(&mut self, shape: &Shape) -> String {
        if self.runs && self.rng.chance(4) {
            let (a, b) = (self.value(shape), self.value(shape));
            return format!("(if c {{ {a} }} else {{ {b} }})");
        }
        match shape {
            Shape::Number(name) => self.leaf(name),
            Shape::Array(n, elem) => {
                if self.rng.chance(15) {
                    let one = self.value(elem);
                    return format!("[{one}; {n}]");
                }
                format!("[{}]", (0..*n).map(|_| self.value(elem)).collect::<Vec<_>>().join(", "))
            }
            Shape::Fields(fields) => self.fields_value(fields),
            Shape::Named(id) => {
                let made = self.fields_value(&self.types[*id].clone());
                format!("{}{made}", if self.rng.chance(50) { ["P", "Q"][*id] } else { "" })
            }
            Shape::Maybe(_) if self.rng.chance(35) => "none".into(),
            Shape::Maybe(to) => {
                let value = self.value(to);
                let bare = !matches!(**to, Shape::Number(_)) || value.starts_with(|c: char| c.is_ascii_digit() || c == '-');
                if bare {
                    format!("&{value}")
                } else {
                    format!("&({value})")
                }
            }
        }
    }

    /// The values by position, or by name in any order.
    fn fields_value(&mut self, fields: &[(Option<&'static str>, Shape)]) -> String {
        let by_name = self.rng.chance(50);
        let mut parts: Vec<String> = Vec::new();
        for (name, shape) in fields {
            let value = self.value(shape);
            match name {
                Some(name) if by_name => {
                    let at = self.rng.below(parts.len() + 1);
                    parts.insert(at, format!("{name}: {value}"));
                }
                _ => parts.push(value),
            }
        }
        format!("({})", parts.join(", "))
    }

    fn leaf(&mut self, ty: &str) -> String {
        let float = ty.starts_with('f');
        if self.runs && self.rng.chance(8) {
            return match ty {
                "f64" => ["k", "s", "k + 0.1", "(s + 0.1)"][self.rng.below(4)].into(),
                "f32" => ["s", "s * 0.1"][self.rng.below(2)].into(),
                "u32" | "u64" | "u256" => "n".into(),
                _ => format!("(n & 7) as {ty}"),
            };
        }
        if float {
            if self.rng.chance(5) {
                return "typed".into();
            }
            let number = *self.rng.pick(&FLOATS);
            // (a def takes no type after it)
            if number == "third" {
                return number.into();
            }
            return match self.rng.below(200) {
                0..=49 => format!("{number}:f32"),
                50..=62 => format!("{number}:{ty}"),
                // (computed where it runs, but for the released compiler
                // in an element of a literal)
                63..=74 if !self.runs => format!("({number}:f32 + 0.1)"),
                // (a mistake: an integer is no float)
                75 if self.rng.chance(20) => "3".into(),
                _ => number.into(),
            };
        }
        let most = match ty {
            "u8" => 4,
            "u16" => 6,
            _ => NUMBERS.len(),
        };
        // (now and then one that does not fit)
        let among = if self.rng.chance(self.misfits) { NUMBERS.len() } else { most };
        let number = NUMBERS[self.rng.below(among)];
        match self.rng.below(12) {
            0 | 1 => format!("{number}:{ty}"),
            2 if most == 7 && number.len() < 3 => format!("{number}:u8"),
            _ => number.into(),
        }
    }
}
