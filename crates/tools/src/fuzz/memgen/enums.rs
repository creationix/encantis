//! Enums and brands in memory (reference 2.9, 2.13), for the programs of
//! `memgen`: an enum's variants hold numbers, floats, bools, arrays,
//! structs, other enums, pointers, slices, optionals and a pointer or a
//! slice of the enum itself. Values of it lie in data that is read and in
//! data that is written, in a struct, in a global, behind a brand of a
//! pointer and in a literal after `&`; they are loaded, stored as a
//! variant and whole, copied, taken apart in place, looped over, tested at
//! an index nothing proves, and given to and by functions.

use super::{Gen, INTS};

/// What a field of a variant holds. The numbers are places in `INTS`.
#[derive(Clone)]
enum Part {
    Int(usize),
    /// `f32`, or `f64`
    Float(bool),
    Bool,
    /// `[N]T`
    Array(usize, u32),
    /// `(a: T, b: U)`
    Struct(usize, usize),
    /// An enum declared before
    Enum(usize),
    /// The address of an element of an array of data: written through or not
    Pointer(usize, bool),
    Slice(usize),
    Text,
    OptPointer(usize),
    OptText,
    /// `*E` and `[]E` of the enum itself
    Own,
    Owns,
}

struct Variant {
    name: String,
    fields: Vec<(Option<String>, Part)>,
}

pub(super) struct Enum {
    variants: Vec<Variant>,
    /// How many values lie in the data that is read, and in the data that
    /// is written
    read: u32,
    write: u32,
}

/// How a value is written: of constants, for data, or with parts computed
/// from `x` and the function's sum.
#[derive(Clone, Copy, PartialEq)]
enum Written {
    Constant,
    Computed,
}

pub(super) const FAULTS: usize = 12;

impl Gen<'_> {
    /// Declares the enums, what holds them and the functions over them.
    pub(super) fn declare_enums(&mut self) {
        for _ in 0..self.rng.range(1, 3) {
            let k = self.enums.len();
            let of = self.new_enum(k);
            self.enums.push(of);
            let (read, write) = (self.enums[k].read, self.enums[k].write);
            let text = self.enum_text(k);
            self.out.push_str(&text);
            // (the first holds nothing of its own data, which is not there yet)
            let first = self.enum_value(k, Written::Constant, 9);
            self.out.push_str(&format!("data eo{k}: *[1]E{k} = [{first}]\n"));
            for (name, len, writes) in [("ec", read, false), ("em", write, true)] {
                let values: Vec<String> = (0..len).map(|_| self.enum_value(k, Written::Constant, 0)).collect();
                let (ty, mark) = match (writes, self.rng.chance(50)) {
                    (true, true) => (format!(": *mut [{len}]E{k}"), "mut "),
                    (true, false) => (String::new(), "mut "),
                    (false, _) => (format!(": *[{len}]E{k}"), ""),
                };
                self.out.push_str(&format!("data {name}{k}{ty} = {mark}[{}]\n", values.join(", ")));
            }
            let (a, b) = (self.rng.below(INTS.len()), self.rng.below(INTS.len()));
            self.out.push_str(&format!("type T{k} = (a: {}, e: E{k}, b: {})\n", self.ty(a), self.ty(b)));
            let (x, y, value) = (self.number(a), self.number(b), self.enum_value(k, Written::Constant, 1));
            self.out.push_str(&format!("data et{k}: *mut T{k} = mut ({x}, {value}, {y})\n"));
            let value = self.enum_value(k, Written::Constant, 1);
            self.out.push_str(&format!("global eg{k}: E{k} = {value}\ntype R{k} = brand *mut E{k}\n"));
            self.enum_functions(k);
        }
    }

    fn new_enum(&mut self, k: usize) -> Enum {
        let count = self.rng.range(1, 5) as usize;
        let mut variants = Vec::new();
        for v in 0..count {
            let fields = if self.rng.chance(25) { 0 } else { self.rng.range(1, 3) };
            let named = self.rng.chance(50);
            // (a value that needs no value of its own enum is written with
            // the first variant)
            let fields =
                (0..fields).map(|i| (named.then(|| format!("{}{i}", ['a', 'n', 'z'][i as usize])), self.new_part(k, v > 0))).collect();
            variants.push(Variant { name: format!("V{k}{}", (b'a' + v as u8) as char), fields });
        }
        Enum { variants, read: self.rng.range(1, 5) as u32, write: self.rng.range(1, 5) as u32 }
    }

    fn new_part(&mut self, k: usize, own: bool) -> Part {
        let int = self.rng.below(INTS.len());
        match self.rng.below(17) {
            0 | 1 => Part::Float(self.rng.chance(50)),
            2 => Part::Bool,
            3 => Part::Array(int, self.rng.range(1, 3) as u32),
            4 => Part::Struct(int, self.rng.below(INTS.len())),
            5 | 6 if k > 0 => Part::Enum(self.rng.below(k)),
            7 => Part::Pointer(self.array_type(false), false),
            8 => Part::Pointer(self.array_type(true), true),
            9 => Part::Slice(self.array_type(false)),
            10 => Part::Text,
            11 => Part::OptPointer(self.array_type(false)),
            12 => Part::OptText,
            13 if own => Part::Own,
            14 if own => Part::Owns,
            _ => Part::Int(int),
        }
    }

    /// The element type of one of the arrays of data.
    fn array_type(&mut self, writable: bool) -> usize {
        let of: Vec<usize> = self.arrays.iter().filter(|array| array.writable || !writable).map(|array| array.elem).collect();
        *self.rng.pick(&of)
    }

    fn part_text(&self, k: usize, part: &Part) -> String {
        match part {
            Part::Int(int) => self.ty(*int).to_string(),
            Part::Float(wide) => if *wide { "f64" } else { "f32" }.to_string(),
            Part::Bool => "bool".to_string(),
            Part::Array(int, n) => format!("[{n}]{}", self.ty(*int)),
            Part::Struct(a, b) => format!("(p: {}, q: {})", self.ty(*a), self.ty(*b)),
            Part::Enum(of) => format!("E{of}"),
            Part::Pointer(int, writes) => format!("*{}{}", if *writes { "mut " } else { "" }, self.ty(*int)),
            Part::Slice(int) => format!("[]{}", self.ty(*int)),
            Part::Text => "[]u8".to_string(),
            Part::OptPointer(int) => format!("?*{}", self.ty(*int)),
            Part::OptText => "?[]u8".to_string(),
            Part::Own => format!("*E{k}"),
            Part::Owns => format!("[]E{k}"),
        }
    }

    fn enum_text(&self, k: usize) -> String {
        let variants: Vec<String> = self.enums[k]
            .variants
            .iter()
            .map(|variant| {
                if variant.fields.is_empty() {
                    return variant.name.clone();
                }
                let fields: Vec<String> = variant
                    .fields
                    .iter()
                    .map(|(name, part)| {
                        let ty = self.part_text(k, part);
                        name.as_ref().map_or(ty.clone(), |name| format!("{name}: {ty}"))
                    })
                    .collect();
                format!("{}({})", variant.name, fields.join(", "))
            })
            .collect();
        format!("enum E{k} {{ {} }}\n", variants.join(", "))
    }

    /// A value of an enum: one of its variants, its fields given by
    /// position, or by name in another order. `depth`: how many values it
    /// is inside of; one deep inside is of the first variant.
    fn enum_value(&mut self, k: usize, written: Written, depth: u32) -> String {
        let v = if depth > 1 { 0 } else { self.rng.below(self.enums[k].variants.len()) };
        let (name, fields) = (self.enums[k].variants[v].name.clone(), self.enums[k].variants[v].fields.clone());
        if fields.is_empty() {
            return name;
        }
        let by_name = fields.iter().all(|(name, _)| name.is_some()) && self.rng.chance(35);
        let mut args: Vec<String> = Vec::new();
        for (name, part) in &fields {
            let value = self.part_value(k, part, written, depth);
            args.push(match name {
                Some(name) if by_name => format!("{name}: {value}"),
                _ => value,
            });
        }
        if by_name && self.rng.chance(50) {
            args.reverse();
        }
        format!("{name}({})", args.join(", "))
    }

    fn part_value(&mut self, k: usize, part: &Part, written: Written, depth: u32) -> String {
        let computed = written == Written::Computed && self.rng.chance(60);
        match part {
            Part::Int(int) if computed => {
                if self.rng.chance(50) {
                    self.of_u32("x", *int)
                } else {
                    self.narrow(*int)
                }
            }
            Part::Int(int) => self.number(*int).to_string(),
            Part::Float(wide) if computed => format!("x to {}", if *wide { "f64" } else { "f32" }),
            Part::Float(_) => (*self.rng.pick(&["1.5", "-2.25", "0.0", "8.0"])).to_string(),
            Part::Bool if computed => format!("x > {}", self.rng.range(0, 9)),
            Part::Bool => (*self.rng.pick(&["true", "false"])).to_string(),
            Part::Array(int, n) => {
                let first = if computed { self.of_u32("x", *int) } else { self.number(*int).to_string() };
                let mut elements = vec![first];
                elements.extend((1..*n).map(|_| self.number(*int).to_string()));
                format!("[{}]", elements.join(", "))
            }
            Part::Struct(a, b) => {
                let x = if computed { self.of_u32("x", *a) } else { self.number(*a).to_string() };
                format!("({x}, {})", self.number(*b))
            }
            Part::Enum(of) => {
                if computed && self.rng.chance(30) {
                    format!("mk{of}(x)")
                } else {
                    self.enum_value(*of, written, depth + 1)
                }
            }
            Part::Pointer(int, writes) => self.element_address(*int, *writes),
            Part::OptPointer(int) => {
                if self.rng.chance(40) {
                    "none".to_string()
                } else {
                    self.element_address(*int, false)
                }
            }
            Part::Slice(int) => {
                let of: Vec<(String, u32)> =
                    self.arrays.iter().filter(|array| array.elem == *int).map(|array| (array.name.clone(), array.len)).collect();
                let (name, len) = self.rng.pick(&of).clone();
                match self.rng.below(4) {
                    0 => "&[]".to_string(),
                    1 => format!("{name}[{}..]", self.rng.range(0, len as i64)),
                    _ => name,
                }
            }
            Part::Text => (*self.rng.pick(&["\"ab\"", "\"c\"", "\"\""])).to_string(),
            Part::OptText => (*self.rng.pick(&["\"ab\"", "none"])).to_string(),
            // (what lies in the data that is only read is of no value that
            // it is in itself)
            Part::Own => format!("&eo{k}[0]"),
            Part::Owns if depth > 0 || self.rng.chance(40) => format!("eo{k}"),
            Part::Owns => {
                let values: Vec<String> = (0..self.rng.range(1, 2)).map(|_| self.enum_value(k, written, depth + 1)).collect();
                format!("&[{}]", values.join(", "))
            }
        }
    }

    /// `&d0[2]`: an element of an array of data of the type.
    fn element_address(&mut self, int: usize, writes: bool) -> String {
        let of: Vec<(String, u32)> = self
            .arrays
            .iter()
            .filter(|array| array.elem == int && (array.writable || !writes))
            .map(|array| (array.name.clone(), array.len))
            .collect();
        let (name, len) = self.rng.pick(&of).clone();
        format!("&{name}[{}]", self.index(len))
    }

    /// What a field holds, as a `u64`.
    fn part_sum(&self, k: usize, part: &Part, value: &str) -> String {
        match part {
            Part::Int(int) => self.wide(value, *int),
            Part::Float(_) => format!("(({value} to i64) as u64)"),
            Part::Bool => format!("({value} as u64)"),
            Part::Array(int, n) => {
                let each: Vec<String> = (0..*n).map(|i| self.wide(&format!("{value}[{i}]"), *int)).collect();
                format!("({})", each.join(" + "))
            }
            Part::Struct(a, b) => format!("({} + {})", self.wide(&format!("{value}.p"), *a), self.wide(&format!("{value}.q"), *b)),
            Part::Enum(of) => format!("sum{of}({value})"),
            Part::Pointer(int, _) => self.wide(&format!("{value}.*"), *int),
            Part::Slice(int) => format!("({value}.len as u64 + {})", self.wide(&format!("({value}[0] ?? 5)"), *int)),
            Part::Text => format!("{value}.len as u64"),
            Part::OptPointer(int) => format!("(if let o = {value} {{ {} }} else {{ 3 }})", self.wide("o.*", *int)),
            Part::OptText => format!("(if {value} == none {{ 4 }} else {{ {value}.len as u64 }})"),
            Part::Own => format!("sum{k}({value}.*)"),
            Part::Owns => format!("(if let o = {value}[0] {{ sum{k}(o) }} else {{ 6 }})"),
        }
    }

    /// `V0a(a, _)`, and what the names it binds sum up to.
    fn pattern(&mut self, k: usize, v: usize) -> (String, String) {
        let (name, fields) = (self.enums[k].variants[v].name.clone(), self.enums[k].variants[v].fields.clone());
        let mut binds = Vec::new();
        let mut sum = vec![format!("{}", self.rng.range(1, 90))];
        for (i, (_, part)) in fields.iter().enumerate() {
            if self.rng.chance(15) {
                binds.push("_".to_string());
                continue;
            }
            let bound = format!("w{i}");
            sum.push(self.part_sum(k, part, &bound));
            binds.push(bound);
        }
        let pattern = if binds.is_empty() { name } else { format!("{name}({})", binds.join(", ")) };
        (pattern, sum.join(" + "))
    }

    /// `sumK(e)` takes a value apart, `mkK(x)` makes one, `atK(p)` does it
    /// in place.
    fn enum_functions(&mut self, k: usize) {
        for (name, param, place) in [("sum", format!("E{k}"), "e"), ("at", format!("*E{k}"), "e.*")] {
            let mut arms = Vec::new();
            let count = self.enums[k].variants.len();
            for v in 0..count {
                let (pattern, sum) = self.pattern(k, v);
                arms.push(format!("if let {pattern} = {place} {{ return {sum} }}"));
            }
            // (a chain that names every variant of a variable ends the
            // function; one that names all of an enum in memory does not)
            let end = if name == "at" || self.rng.chance(50) {
                if self.rng.chance(50) {
                    arms.pop();
                }
                "\n  return 7"
            } else {
                ""
            };
            if arms.is_empty() {
                self.out.push_str(&format!("func {name}{k}(e: {param}) -> u64 => 8\n"));
                continue;
            }
            self.out.push_str(&format!("func {name}{k}(e: {param}) -> u64 {{\n  {}{end}\n}}\n", arms.join(" el")));
        }
        let values: Vec<String> = (0..2).map(|_| self.enum_made(k)).collect();
        self.out.push_str(&format!(
            "func mk{k}(x: u32) -> E{k} {{\n  let acc = x as u64\n  return {} when acc & 1 == 0\n  return {}\n}}\n",
            values[0], values[1]
        ));
    }

    fn enum_made(&mut self, k: usize) -> String {
        // (no value of its own function: that would call itself)
        self.enum_value(k, Written::Computed, 1)
    }

    /// A statement of a function that takes `x` and sums up in `acc`.
    pub(super) fn enum_statement(&mut self, n: usize, op: &str) -> String {
        let k = self.rng.below(self.enums.len());
        let (read, write) = (self.enums[k].read, self.enums[k].write);
        let (r, w, u) = (self.index(read), self.index(write), self.index(write));
        let mask = Self::mask(write);
        let value = self.enum_value(k, Written::Computed, 0);
        let v = self.rng.below(self.enums[k].variants.len());
        match self.rng.below(31) {
            0 => format!("acc {op} sum{k}(ec{k}[{r}])"),
            1 => format!("acc {op} at{k}(&em{k}[{w}])"),
            2 | 3 => format!("em{k}[{w}] = {value}\n  acc {op} sum{k}(em{k}[{w}])"),
            4 => format!("em{k}[x & {mask}] = {value}"),
            5 => format!("em{k}[{w}] = em{k}[{u}]\n  em{k}[{u}] = ec{k}[{r}]"),
            6 => format!("em{k}[{w}] = mk{k}(x)\n  acc {op} sum{k}(em{k}[{w}])"),
            7 => format!("for v in em{k} {{ acc {op} sum{k}(v) }}"),
            8 => format!("for i, v in ec{k} {{ acc {op} sum{k}(v) + i as u64 }}"),
            9 => format!("for &v in em{k} {{ v.* = {value} }}"),
            10 => {
                let (pattern, sum) = self.pattern(k, v);
                format!("if let {pattern} = em{k}[{w}] {{ acc {op} {sum} }} else {{ acc += 2 }}")
            }
            11 => {
                let (pattern, sum) = self.pattern(k, v);
                format!("if let {pattern} = et{k}.e {{ et{k}.e = {value}\n    acc {op} {sum} }}")
            }
            12 => format!("et{k}.e = {value}\n  acc {op} sum{k}(et{k}.e)"),
            13 => format!("et{k}.* = T{k}(1, {value}, 2)\n  acc {op} sum{k}(et{k}.e)"),
            14 => format!("et{k}.* = (e: {value}, b: 3, a: 4)\n  acc {op} sum{k}(et{k}.e)"),
            15 => format!("let tv{n} = et{k}.*\n  et{k}.e = em{k}[{w}]\n  acc {op} sum{k}(tv{n}.e) + sum{k}(et{k}.e)\n  et{k}.* = tv{n}"),
            16 => format!("eg{k} = em{k}[{w}]\n  em{k}[{w}] = {value}\n  acc {op} sum{k}(eg{k})"),
            17 => format!("eg{k} = {value}\n  em{k}[{w}] = eg{k}\n  acc {op} sum{k}(em{k}[{w}])"),
            18 => format!("let ev{n} = em{k}[{w}]\n  em{k}[{w}] = {value}\n  acc {op} sum{k}(ev{n})\n  em{k}[{u}] = ev{n}"),
            19 => format!("if let v = em{k}[x] {{ acc {op} sum{k}(v) }}"),
            20 => format!("acc {op} sum{k}(ec{k}[x] ?? {value})"),
            21 => format!("if let v = &em{k}[x] {{ v.* = {value}\n    acc {op} at{k}(v) }}"),
            22 => {
                let other = self.enum_value(k, Written::Computed, 0);
                format!("let el{n}: *[2]E{k} = &[{value}, {other}]\n  acc {op} sum{k}(el{n}[x & 1])")
            }
            23 => format!("let es{n}: []E{k} = &[{value}, em{k}[{w}]]\n  for v in es{n} {{ acc {op} sum{k}(v) }}"),
            24 => format!("let et{n}x: *T{k} = &(1, {value}, 2)\n  acc {op} sum{k}(et{n}x.e)"),
            25 => format!("acc {op} (sizeof(E{k}) + sizeof(T{k})) as u64"),
            26 => format!("let er{n} = (&em{k}[{w}]) as R{k}\n  er{n}.* = {value}\n  acc {op} sum{k}(er{n}.*)"),
            27 => format!("for v in em{k}[{w}..] {{ acc {op} sum{k}(v) }}"),
            28 => format!(
                "let ea{n} = em{k}.*\n  em{k}[{w}] = {value}\n  acc {op} sum{k}(ea{n}[{w}]) + sum{k}(em{k}[{w}])\n  em{k}.* = ea{n}"
            ),
            29 => {
                let (pattern, sum) = self.pattern(k, v);
                format!("let ew{n}: u32 = 0\n  while let {pattern} = em{k}[{w}] {{ acc {op} {sum}\n    ew{n} += 1\n    break when ew{n} > 1\n    em{k}[{w}] = {value} }}")
            }
            _ => format!("em{k}[{w}] = if x > 3 {{ {value} }} else {{ ec{k}[{r}] }}\n  acc {op} sum{k}(em{k}[{w}])"),
        }
    }

    /// A statement over an enum in memory that is refused.
    pub(super) fn enum_mistake(&mut self, fault: usize) -> String {
        let k = self.rng.below(self.enums.len());
        let (r, w) = (self.index(self.enums[k].read), self.index(self.enums[k].write));
        let value = self.enum_value(k, Written::Computed, 0);
        let v = self.rng.below(self.enums[k].variants.len());
        let (pattern, _) = self.pattern(k, v);
        match fault {
            0 => format!("ec{k}[{r}] = {value}"),
            1 => format!("em{k}[{w}] = 3"),
            2 => format!("em{k}[x] = {value}"),
            3 => format!("if em{k}[{w}] == em{k}[0] {{ acc += 1 }}"),
            4 => format!("acc += em{k}[{w}] as u64"),
            5 => format!("if let {pattern} = &em{k}[{w}] {{ acc += 1 }}"),
            6 => format!("acc += em{k}[{w}].a0 as u64"),
            7 => format!("let bad = &{value}"),
            8 => format!("em{k}[{w}] = {}(1, 2, 3, 4)", self.enums[k].variants[v].name),
            9 => format!("let bad: *mut E{k} = &ec{k}[{r}]"),
            10 => format!("let bad: R{k} = &em{k}[{w}]"),
            _ => format!("em{k}[{w}] = \"ab\""),
        }
    }
}
