//! Writes a program of memory from a stream of random numbers (reference
//! 2.2, 2.5, 3.2, 4.6 to 4.8, 9.6): data of numbers, of a struct and of a
//! slice, data and globals worked out from the address of data, functions that take pointers and slices to it, and in them
//! loads, stores, checked and proven indexes, ranges, loops over elements,
//! addresses of parts and moves of a many-pointer; nested functions that
//! take the function's variables, write them and call themselves, deferred
//! calls, a `let` with a ranged type, a `let` of a tuple's parts, an
//! address held in a tuple, a literal after `&` with a part that is
//! computed, and an array of no elements; ranges that are filled and copied
//! into, with bounds that are constant, proven, or tested where they run;
//! views of all of these as numbers of another type and as structs of
//! them, read, written, filled and copied into; arrays that a zero ends,
//! scanned; and literals after `&` that take their type from an address
//! beside them, in an array, in the branches of an `if` and in a
//! comparison, with slices compared too; and slices that lie in memory, in
//! a field of a struct and in an array of slices, with what is read and
//! written through them, and through views of them, where a comparison
//! proves the index.
//!
//! What a function computes goes into one `u64`, so that every program is
//! of types that agree, and an exported function with a number for its
//! parameter gives it back: the two compilers are compared on the bytes
//! and on what those functions return. One program in three is given one
//! mistake (an index out of range, a write through a pointer that does not
//! write, an index nothing proves, a value of another type), so that what
//! is said of a wrong program is compared too.

use super::rng::Rng;

/// The integer types: name, bits, signed.
const INTS: [(&str, u32, bool); 8] = [
    ("u8", 8, false),
    ("i8", 8, true),
    ("u16", 16, false),
    ("i16", 16, true),
    ("u32", 32, false),
    ("i32", 32, true),
    ("u64", 64, false),
    ("i64", 64, true),
];

const U32: usize = 4;

/// Data that is an array of integers.
struct Array {
    name: String,
    elem: usize,
    len: u32,
    writable: bool,
}

struct Gen<'r> {
    rng: &'r mut Rng,
    out: String,
    arrays: Vec<Array>,
    /// The struct's data: the types of its two numbers and of the elements
    /// of its array, and that array's length
    cell: Option<(usize, usize, usize, u32)>,
    /// Data whose name is a slice: its element type and its length
    slice: Option<(usize, u32)>,
    /// Data of a struct with a slice in it, and of an array of slices: the
    /// type of their elements, and how many slices the array has
    held: Option<(usize, u32)>,
    floats: bool,
    /// Data of structs of two numbers, some laid out as C does, and data of
    /// packed structs of the same fields: their types and how many there are
    pairs: Option<(usize, usize, u32)>,
    /// A string that is such packed structs: how many
    texts: Option<u32>,
    /// Data that a zero ends: the type of its elements
    ended: Option<usize>,
    /// Globals whose value is worked out from the address of data, each as
    /// the `u64` it is read as
    worked: Vec<String>,
    /// The mistake still to be made
    fault: Option<usize>,
}

/// A function's parameters: a pointer that reads, one that writes, a slice.
struct Params {
    read: (usize, u32),
    write: (usize, u32),
    slice: usize,
}

const FAULTS: usize = 13;

/// No row that is written has more elements. One that would is a mistake
/// in what is computed here, and ends the run: a count that wrapped once
/// wrote a row until the machine had no memory left.
const LONGEST: u32 = 64;

pub fn program(rng: &mut Rng) -> String {
    let fault = if rng.chance(33) { Some(rng.below(FAULTS)) } else { None };
    let mut gen = Gen {
        rng,
        out: String::new(),
        arrays: Vec::new(),
        cell: None,
        slice: None,
        held: None,
        floats: false,
        pairs: None,
        texts: None,
        ended: None,
        worked: Vec::new(),
        fault,
    };
    gen.module();
    gen.out
}

impl Gen<'_> {
    fn ty(&self, elem: usize) -> &'static str {
        INTS[elem].0
    }

    /// A value of an integer type as a `u64`.
    fn wide(&self, value: &str, elem: usize) -> String {
        if self.ty(elem) == "u64" {
            value.to_string()
        } else {
            format!("{value} as u64")
        }
    }

    /// The `u64` that is summed up, as an integer type.
    fn narrow(&self, elem: usize) -> String {
        match INTS[elem] {
            ("u64", ..) => "acc".to_string(),
            (ty, 64, _) => format!("acc as {ty}"),
            (ty, ..) => format!("acc to {ty}"),
        }
    }

    /// A `u32` as an integer type.
    fn of_u32(&self, value: &str, elem: usize) -> String {
        if self.ty(elem) == "u32" {
            value.to_string()
        } else {
            format!("{value} as {}", self.ty(elem))
        }
    }

    /// A number of an integer type, small enough for every type.
    fn number(&mut self, elem: usize) -> i64 {
        if INTS[elem].2 {
            self.rng.range(-100, 100)
        } else {
            self.rng.range(0, 200)
        }
    }

    /// How a struct type lies in memory: packed, or as C lays it out.
    fn laid(&mut self) -> &'static str {
        if self.rng.chance(40) {
            "extern "
        } else {
            ""
        }
    }

    fn numbers(&mut self, elem: usize, len: u32) -> String {
        assert!(len <= LONGEST, "a row of {len} elements");
        let first = self.number(elem);
        let mut out = format!("{first}:{}", self.ty(elem));
        for _ in 1..len {
            let n = self.number(elem);
            out.push_str(&format!(", {n}"));
        }
        out
    }

    fn module(&mut self) {
        if self.rng.chance(15) {
            self.out.push_str("memory 1\n");
        }
        // Arrays that are read, and arrays that are written
        for i in 0..self.rng.range(1, 3) {
            let (elem, len) = (self.rng.below(INTS.len()), self.rng.range(1, 9) as u32);
            let name = format!("d{i}");
            if elem == 0 && self.rng.chance(30) {
                let text: String = (0..len).map(|_| (b'a' + self.rng.below(26) as u8) as char).collect();
                self.out.push_str(&format!("data {name} = \"{text}\"\n"));
            } else {
                let numbers = self.numbers(elem, len);
                self.out.push_str(&format!("data {name} = [{numbers}]\n"));
            }
            self.arrays.push(Array { name, elem, len, writable: false });
        }
        for i in 0..self.rng.range(1, 2) {
            let (elem, len) = (self.rng.below(INTS.len()), self.rng.range(1, 9) as u32);
            let name = format!("m{i}");
            if self.rng.chance(50) {
                self.out.push_str(&format!("data {name} = mut [0:{}; {len}]\n", self.ty(elem)));
            } else {
                let numbers = self.numbers(elem, len);
                self.out.push_str(&format!("data {name} = mut [{numbers}]\n"));
            }
            self.arrays.push(Array { name, elem, len, writable: true });
        }
        if self.rng.chance(60) {
            let (a, b, c, len) =
                (self.rng.below(INTS.len()), self.rng.below(INTS.len()), self.rng.below(INTS.len()), self.rng.range(1, 5) as u32);
            let laid = self.laid();
            self.out.push_str(&format!("type S = {laid}(a: {}, b: {}, c: [{len}]{})\n", self.ty(a), self.ty(b), self.ty(c)));
            let (x, y) = (self.number(a), self.number(b));
            let elements: Vec<String> = (0..len).map(|_| self.number(c).to_string()).collect();
            self.out.push_str(&format!("data cell: *mut S = mut (a: {x}, b: {y}, c: [{}])\n", elements.join(", ")));
            self.cell = Some((a, b, c, len));
        }
        if self.rng.chance(50) {
            let (elem, len) = (self.rng.below(INTS.len()), self.rng.range(1, 6) as u32);
            let numbers: Vec<String> = (0..len).map(|_| self.number(elem).to_string()).collect();
            self.out.push_str(&format!("data sl: []{} = [{}]\n", self.ty(elem), numbers.join(", ")));
            self.slice = Some((elem, len));
        }
        if self.rng.chance(50) {
            let (elem, rows) = (self.rng.below(INTS.len()), self.rng.range(1, 4) as u32);
            let mut row = || {
                let len = self.rng.range(1, 6) as u32;
                format!("[{}]", self.numbers(elem, len))
            };
            let (field, rows_of): (String, Vec<String>) = (row(), (0..rows).map(|_| row()).collect());
            let (ty, laid) = (self.ty(elem), self.laid());
            self.out.push_str(&format!("type H = {laid}(n: u8, xs: []mut {ty})\ndata ho: *mut H = mut (n: 1, xs: mut {field})\n"));
            self.out.push_str(&format!("data hs: *mut [{rows}][]mut {ty} = mut [{}]\n", rows_of.join(", ")));
            self.held = Some((elem, rows));
        }
        if self.rng.chance(30) {
            let ty = if self.rng.chance(50) { "f32" } else { "f64" };
            self.out.push_str(&format!("data fl = [1.5:{ty}, -2.25, 0.5]\n"));
            self.floats = true;
        }
        if self.rng.chance(40) {
            let (a, b, len) = (self.rng.below(INTS.len()), self.rng.below(INTS.len()), self.rng.range(1, 5) as u32);
            let laid = self.laid();
            self.out.push_str(&format!("type E = {laid}(a: {}, b: {})\ntype G = (a: {0}, b: {1})\n", self.ty(a), self.ty(b)));
            let parts: Vec<String> = (0..len).map(|_| format!("E({}, {})", self.number(a), self.number(b))).collect();
            self.out.push_str(&format!("data es = mut [{}]\ndata ns = mut [\"a\":[]u8, \"bc\", \"def\"]\n", parts.join(", ")));
            let parts: Vec<String> = (0..len).map(|_| format!("({}, {})", self.number(a), self.number(b))).collect();
            self.out.push_str(&format!("data gs: *mut [{len}]G = mut [{}]\n", parts.join(", ")));
            if self.rng.chance(50) {
                let count = self.rng.range(1, 3) as u32;
                let bytes = count * (INTS[a].1 + INTS[b].1) / 8;
                assert!(bytes <= LONGEST, "a string of {bytes} bytes");
                let text: String = (0..bytes).map(|_| (b'a' + self.rng.below(26) as u8) as char).collect();
                self.out.push_str(&format!("data ts: *[{count}]G = \"{text}\"\n"));
                self.texts = Some(count);
            }
            self.pairs = Some((a, b, len));
        }
        if self.rng.chance(40) {
            let (elem, len) = (self.rng.below(INTS.len()), self.rng.range(0, 5));
            let numbers: Vec<String> = (0..len).map(|_| self.rng.range(1, 99).to_string()).collect();
            self.out.push_str(&format!("data ze: *[!]{} = [{}]\n", self.ty(elem), numbers.join(", ")));
            self.ended = Some(elem);
        }
        if self.rng.chance(40) {
            // (numbers that are known once the data is laid out)
            let len = self.rng.range(1, 4) as u32;
            let parts: Vec<String> = (0..len).map(|_| self.worked_out()).collect();
            self.out.push_str(&format!("data at = [{}]\n", parts.join(", ")));
            self.arrays.push(Array { name: "at".to_string(), elem: U32, len, writable: false });
            for i in 0..self.rng.range(1, 3) {
                let from = self.worked_out();
                let (ty, value, read) = match self.rng.below(5) {
                    0 => ("u32", from, format!("ga{i} as u64")),
                    1 => ("u64", format!("({from} as u64) * {}", self.rng.range(1, 1 << 40)), format!("ga{i}")),
                    2 => ("u8", format!("{from} as u8"), format!("ga{i} as u64")),
                    3 => ("i64", format!("({from} as i32) as i64"), format!("ga{i} as u64")),
                    _ => ("f64", format!("{from} to f64"), format!("(ga{i} to u64)")),
                };
                self.out.push_str(&format!("global ga{i}: {ty} = {value}\n"));
                self.worked.push(read);
            }
        }
        self.out.push('\n');
        let funcs = self.rng.range(1, 3) as usize;
        let fault_in = self.rng.below(funcs);
        let mut runs = Vec::new();
        for f in 0..funcs {
            let fault = if f == fault_in { self.fault.take() } else { None };
            runs.push(self.function(f, fault));
        }
        // What runs them: exported, with a number
        for (f, args) in runs.iter().enumerate() {
            self.out.push_str(&format!("export func run{f}(x: u32) -> u64 => f{f}({args}, x)\n"));
        }
        self.out.push_str("\ntest \"they run\" {\n");
        for f in 0..funcs {
            let x = self.rng.range(0, 300);
            self.out.push_str(&format!("  let r{f} = run{f}({x})\n  assert r{f} == r{f}\n"));
        }
        self.out.push_str("}\n");
    }

    /// A `u32` worked out from the address of an array, with the operators
    /// that have a result for every address.
    fn worked_out(&mut self) -> String {
        let mut out = self.address();
        for _ in 0..self.rng.range(0, 3) {
            let n = self.rng.range(2, 60);
            out = match self.rng.below(9) {
                0 => format!("(~{out})"),
                1 => format!("min({out}, {})", n * 100),
                2 => format!("max({out}, {n})"),
                3 => format!("({out} {} {})", self.rng.pick(&["<<", ">>"]), n % 32),
                4 => format!("({out} {} {})", self.rng.pick(&["+", "-", "^"]), self.address()),
                _ => format!("({out} {} {n})", self.rng.pick(&["+", "-", "*", "/", "%", "&", "|", "^"])),
            };
        }
        out
    }

    fn address(&mut self) -> String {
        let of = self.rng.below(self.arrays.len());
        let i = self.index(self.arrays[of].len);
        let name = &self.arrays[of].name;
        match self.rng.below(3) {
            0 => format!("((&{name}[{i}]) as u32)"),
            1 => format!("({name}[{i}..].ptr as u32)"),
            _ => format!("({name} as u32)"),
        }
    }

    /// A function over a pointer that reads, one that writes and a slice.
    /// Gives the arguments it is called with.
    fn function(&mut self, f: usize, fault: Option<usize>) -> String {
        let readable: Vec<usize> = (0..self.arrays.len()).collect();
        let writable: Vec<usize> = (0..self.arrays.len()).filter(|&i| self.arrays[i].writable).collect();
        let (read, write) = (*self.rng.pick(&readable), *self.rng.pick(&writable));
        let (p, q) = ((self.arrays[read].elem, self.arrays[read].len), (self.arrays[write].elem, self.arrays[write].len));
        // The slice: the data that is one, an array as a slice, or a range of one
        let (slice, slice_arg) = match (self.slice, self.rng.below(3)) {
            (Some((elem, _)), 0) => (elem, "sl".to_string()),
            (_, 1) => {
                let of = &self.arrays[*self.rng.pick(&readable)];
                (of.elem, of.name.clone())
            }
            _ => {
                let of = &self.arrays[*self.rng.pick(&readable)];
                let (elem, len, name) = (of.elem, of.len, of.name.clone());
                let from = self.rng.range(0, len as i64) as u32;
                let to = self.rng.range(from as i64, len as i64) as u32;
                (elem, format!("{name}[{from}..{to}]"))
            }
        };
        let params = Params { read: p, write: q, slice };
        let cell = if self.cell.is_some() { ", st: *mut S" } else { "" };
        self.out.push_str(&format!(
            "func f{f}(p: *[{}]{}, q: *mut [{}]{}, s: []{}{cell}, x: u32) -> u64 {{\n  let acc: u64 = x as u64\n",
            p.1,
            self.ty(p.0),
            q.1,
            self.ty(q.0),
            self.ty(slice)
        ));
        let statements = self.rng.range(3, 9) as usize;
        let fault_at = self.rng.below(statements);
        for i in 0..statements {
            if let (Some(fault), true) = (fault, i == fault_at) {
                self.mistake(fault, &params);
            }
            self.statement(&params, i);
        }
        self.out.push_str("  return acc\n}\n\n");
        let cell = if self.cell.is_some() { ", cell" } else { "" };
        format!("{}, {}, {slice_arg}{cell}", self.arrays[read].name, self.arrays[write].name)
    }

    /// What is done with a slice that lies in memory.
    fn through_held(&mut self, n: usize) -> String {
        let (elem, rows) = self.held.unwrap_or((0, 1));
        let op = *self.rng.pick(&["+=", "^="]);
        // The slice, by the data's name or by a pointer in a variable
        let row = self.index(rows);
        let (before, place) = match self.rng.below(5) {
            0 => (String::new(), "ho.xs".to_string()),
            1 => (format!("let hp{n} = ho\n  "), format!("hp{n}.xs")),
            2 => (String::new(), format!("hs[{row}]")),
            3 => (format!("let hr{n} = hs\n  "), format!("hr{n}[{row}]")),
            _ => (String::new(), format!("hs[x & {}]", Self::mask(rows))),
        };
        // (or a view of it)
        let to = if self.rng.chance(35) { self.rng.below(INTS.len()) } else { elem };
        let (seen, number) = if to == elem { (place, self.number(elem)) } else { (format!("{place}.{}", self.ty(to)), self.number(to)) };
        let (read, narrow) = (self.wide(&format!("{seen}[x]"), to), self.narrow(to));
        let what = match self.rng.below(9) {
            0..=2 => format!("if x < {seen}.len {{ acc {op} {read} }}"),
            3 => format!("if x < {seen}.len {{ {seen}[x] = {narrow} }}"),
            4 => {
                format!("if x < {seen}.len {{ {seen}[x] {} {}\n    acc {op} {read} }}", self.rng.pick(&["+=", "^="]), self.rng.range(1, 9))
            }
            5 => format!("if x < {seen}.len {{ let ha{n} = &{seen}[x]\n    acc {op} {} }}", self.wide(&format!("ha{n}.*"), to)),
            6 => format!("if x <= {seen}.len {{ for v in {seen}[x..] {{ acc {op} {} }} }}", self.wide("v", to)),
            7 => format!("acc {op} {}", self.wide(&format!("({seen}[x] ?? {number})"), to)),
            _ => format!("acc {op} {seen}.len as u64 + ({seen}.ptr as u32) as u64"),
        };
        format!("{before}{what}")
    }

    /// A constant index of an array of a length.
    fn index(&mut self, len: u32) -> u32 {
        self.rng.below(len as usize) as u32
    }

    /// The largest mask whose numbers are all indexes of a length.
    fn mask(len: u32) -> u32 {
        let mut mask = 0;
        while (mask << 1 | 1) < len {
            mask = mask << 1 | 1;
        }
        mask
    }

    fn line(&mut self, text: &str) {
        self.out.push_str("  ");
        self.out.push_str(text);
        self.out.push('\n');
    }

    fn statement(&mut self, params: &Params, n: usize) {
        let (p, q, s) = (params.read, params.write, params.slice);
        let (pt, qt, st) = (self.ty(p.0), self.ty(q.0), self.ty(s));
        let (pi, qi) = (self.index(p.1), self.index(q.1));
        let (pm, qm) = (Self::mask(p.1), Self::mask(q.1));
        let op = *self.rng.pick(&["+=", "^=", "|=", "-="]);
        let text = match self.rng.below(82) {
            75..=81 if self.held.is_some() => self.through_held(n),
            0 => format!("acc {op} {}", self.wide(&format!("p[{pi}]"), p.0)),
            1 => format!("acc {op} {}", self.wide(&format!("p[x & {pm}]"), p.0)),
            2 => format!("for i in p.len {{ acc {op} {} }}", self.wide("p[i]", p.0)),
            3 => format!("for v in p {{ acc {op} {} }}", self.wide("v", p.0)),
            4 => format!("for i, v in p {{ acc {op} ({}) * (i as u64 + 1) }}", self.wide("v", p.0)),
            5 => format!("for v in s {{ acc {op} {} }}", self.wide("v", s)),
            6 => format!("acc {op} s.len as u64"),
            7 if self.rng.chance(20) => {
                let fallback = self.number(s);
                format!("acc {op} {}", self.wide(&format!("(s[x] ?? {fallback})"), s))
            }
            8 => format!("q[{qi}] = {}", self.of_u32("x", q.0)),
            9 => format!("q[x & {qm}] = {}", self.narrow(q.0)),
            10 => format!("q[{qi}] {} {}", self.rng.pick(&["+=", "-=", "^=", "*="]), self.rng.range(1, 9)),
            11 => {
                let from = self.rng.range(0, p.1 as i64);
                let to = self.rng.range(from, p.1 as i64);
                format!("for v in p[{from}..{to}] {{ acc {op} {} }}", self.wide("v", p.0))
            }
            12 => {
                let from = self.rng.range(0, p.1 as i64);
                format!("acc {op} p[{from}..].len as u64")
            }
            13 => format!("let pe{n} = &p[{pi}]\n  acc {op} {}", self.wide(&format!("pe{n}.*"), p.0)),
            14 => {
                format!("let pw{n} = &q[{qi}]\n  pw{n}.* = {}\n  acc {op} {}", self.of_u32("x", q.0), self.wide(&format!("q[{qi}]"), q.0))
            }
            15 => format!("let pm{n} = p.ptr\n  acc {op} {}", self.wide(&format!("pm{n}[{pi}]"), p.0)),
            16 => {
                let (by, at) = (self.index(p.1), 0);
                format!("acc {op} {}", self.wide(&format!("(p.ptr + {by})[{at}]"), p.0))
            }
            17 => {
                let other = self.index(p.1);
                let compare = *self.rng.pick(&["<", "<=", "==", "!=", ">", ">="]);
                format!("if p[{pi}] {compare} p[{other}] {{ acc {op} {} }}", self.rng.range(1, 99))
            }
            18 => format!("if x < {} {{ acc {op} {} }}", self.rng.range(1, p.1 as i64), self.wide("p[x]", p.0)),
            19 => format!("let pi{n} = x & {pm}\n  acc {op} {}", self.wide(&format!("p[pi{n}]"), p.0)),
            20 if self.cell.is_some() => {
                let (a, b, c, len) = self.cell.unwrap_or((0, 0, 0, 1));
                let at = self.index(len);
                match self.rng.below(6) {
                    0 => format!("acc {op} {}", self.wide("st.a", a)),
                    1 => format!("st.b = {}", self.of_u32("x", b)),
                    2 => format!("st.c[{at}] = {}", self.narrow(c)),
                    3 => format!("for v in st.c {{ acc {op} {} }}", self.wide("v", c)),
                    4 => format!(
                        "st.a {} {}\n  acc {op} {}",
                        self.rng.pick(&["+=", "^="]),
                        self.rng.range(1, 5),
                        self.wide(&format!("st.c[x & {}]", Self::mask(len)), c)
                    ),
                    _ => format!(
                        "let pc{n} = &st.c\n  acc {op} ({}) + st.c.len as u64 + {}",
                        self.wide(&format!("pc{n}[{at}]"), c),
                        self.ty(a).len()
                    ),
                }
            }
            73 | 74 if !self.worked.is_empty() => format!("acc {op} {}", self.rng.pick(&self.worked)),
            21 if self.floats => format!("if fl[{}] < fl[{}] {{ acc {op} 1 }}", self.rng.below(3), self.rng.below(3)),
            22 => format!("for i in q.len {{ q[i] = {} }}", self.of_u32("(i + x)", q.0)),
            23 if pt == qt => format!("q[{qi}] = p[{pi}]"),
            25 => format!("if x < s.len {{ acc {op} {} }}", self.wide("s[x]", s)),
            26 => format!("let n{n}: u32 = 0\n  while n{n} < p.len {{ acc {op} {}\n    n{n} += 1 }}", self.wide(&format!("p[n{n}]"), p.0)),
            27 => format!("acc {op} (p as u32) as u64 + (q as u32) as u64 + (s.ptr as u32) as u64"),
            28 => {
                let from = self.rng.range(0, q.1 as i64);
                let to = self.rng.range(from, q.1 as i64);
                format!("for &w in q[{from}..{to}] {{ w.* = {} }}", self.narrow(q.0))
            }
            29 => {
                format!(
                    "let qm{n} = q.ptr + {qi}\n  qm{n}[0] = {}\n  acc {op} {}",
                    self.of_u32("x", q.0),
                    self.wide(&format!("q[{qi}]"), q.0)
                )
            }
            30 => {
                let from = self.rng.range(0, p.1 as i64);
                let to = self.rng.range(from, p.1 as i64);
                format!("let t{n} = p[{from}..{to}]\n  acc {op} t{n}.len as u64\n  for v in t{n} {{ acc {op} {} }}", self.wide("v", p.0))
            }
            31 => format!("if 1 <= s.len {{ for i, v in s[1..] {{ acc {op} ({}) + i as u64 }} }}", self.wide("v", s)),
            32 => {
                let from = self.rng.range(0, p.1 as i64);
                let to = self.rng.range(from, p.1 as i64);
                format!("for i, v in p[{from}..{to}] {{ acc {op} ({}) * (i as u64 + 2) }}", self.wide("v", p.0))
            }
            33 => format!("if x < q.len {{ q[x] = {}\n    acc {op} {} }}", self.narrow(q.0), self.wide("q[x]", q.0)),
            24 if st == qt => format!("for i, v in s {{ if i < {} {{ q[i] = v }} }}", q.1),
            // A nested function that takes what the function holds, and writes it
            34 => format!(
                "func nf{n}(k: u32) -> u64 {{\n    acc ^= k as u64\n    q[{qi}] = {}\n    return acc\n  }}\n  acc {op} nf{n}(x & 3)",
                self.of_u32("k", q.0)
            ),
            // A deferred call, which runs where the function is left
            35 if self.rng.chance(50) => format!("func df{n}() {{ q[{qi}] {} 1 }}\n  defer df{n}()", self.rng.pick(&["+=", "^="])),
            // One that keeps its operands, at each of two ways out
            35 => {
                let a = self.of_u32("k", q.0);
                format!(
                    "func df{n}(k: u32, m: u64) {{ q[{qi}] = {a}\n    acc ^= m }}\n  defer df{n}({}, (acc + 1).min(acc * 2))\n  return acc when x == {}",
                    self.rng.pick(&["(x + 1).min(x * 2)", "s[..].len", "(x + 1).min(x * 2) + s[..].len"]),
                    self.rng.range(0, 40),
                )
            }
            36 => format!("let r{n}: u32#{} = x & {pm}\n  acc {op} {}", pm + 1, self.wide(&format!("p[r{n}]"), p.0)),
            // An address held in a tuple
            37 => format!(
                "let tp{n} = (q, x & {qm})\n  tp{n}.0[{qi}] = {}\n  acc {op} tp{n}.1 as u64 + {}",
                self.narrow(q.0),
                self.wide(&format!("tp{n}.0[tp{n}.1]"), q.0)
            ),
            // A literal after `&` with a part that is computed
            38 if self.rng.chance(50) => format!("let lp{n} = &[x, {}:u32]\n  acc {op} (lp{n}[0] + lp{n}[1]) as u64", self.rng.range(0, 9)),
            // One that is repeated, and keeps its operands
            38 => {
                let (a, b) = (self.filled(q.0, q), self.wide(&format!("q[{qi}]"), q.0));
                let element = match self.rng.below(5) {
                    0 => format!("(acc + 1).min({b})"),
                    1 => format!("s[..].len as u64 + (acc * 3).max({b} + 1)"),
                    2 => format!("(if x > {pm} {{ q[..x & {qm}] = {a}\n    acc }} else {{ ({b} * 2).min(acc + 9) }})"),
                    3 => format!("(if x > {pm} {{ q[..x & {qm}] = q[..x & {qm}]\n    {b} }} else {{ acc }})"),
                    _ => format!("({b} + 1).max(acc * 2) + (x + 7).min(x * 5) as u64"),
                };
                let (times, at) = (self.rng.range(1, 3), if self.rng.chance(50) { "" } else { ", acc + 3" });
                match at {
                    "" => format!("let lp{n} = &[{element}; {times}]\n  acc {op} lp{n}[{}]", times - 1),
                    _ => format!("let lp{n} = &[({element}{at}); {times}]\n  acc {op} lp{n}[{}].0 ^ lp{n}[0].1", times - 1),
                }
            }
            39 => format!("let (ta{n}, tb{n}) = (x & {pm}, acc)\n  acc {op} ({}) ^ tb{n}", self.wide(&format!("p[ta{n}]"), p.0)),
            // An array of no elements, whose element is not computed
            40 => format!("let z{n} = [{}; 0]\n  acc {op} z{n}.len as u64 + {}", self.wide(&format!("p[{pi}]"), p.0), self.rng.range(1, 9)),
            // A nested function that calls itself
            41 => format!(
                "func rc{n}(k: u32) -> u64 {{\n    return acc when k == 0\n    acc += {}\n    return rc{n}(k - 1)\n  }}\n  acc {op} rc{n}(x & 3)",
                self.wide(&format!("p[{pi}]"), p.0)
            ),
            43..=52 => self.range_assigned(params, n),
            53..=55 if self.pairs.is_some() => self.elements_assigned(n),
            56..=63 => self.viewed(params, n),
            66..=72 => self.beside(params, n),
            _ => format!("acc {op} (p.len + q.len) as u64 + sizeof({pt}) as u64"),
        };
        self.line(&text);
    }

    /// A literal after `&` of a few numbers with no type, to be laid out as
    /// the type of an address it stands beside. Its elements are numbers,
    /// now and then one with a type, one that is computed, or, among bytes,
    /// a string.
    fn untyped(&mut self, elem: usize, len: u32) -> String {
        let ty = self.ty(elem);
        if self.rng.chance(12) {
            return format!("&[{}; {len}]", self.number(elem));
        }
        assert!(len <= LONGEST, "a row of {len} elements");
        let mut parts = Vec::new();
        let mut left = len;
        while left > 0 {
            let number = self.number(elem);
            let (part, takes) = match self.rng.below(12) {
                0 => (format!("({number}:{ty})"), 1),
                1 => (self.of_u32("x", elem), 1),
                2 if ty == "u8" => {
                    let takes = self.rng.range(1, left.min(26) as i64) as u32;
                    (format!("\"{}\"", &"abcdefghijklmnopqrstuvwxyz"[..takes as usize]), takes)
                }
                3 if ty == "u8" => ("'q'".to_string(), 1),
                _ => (number.to_string(), 1),
            };
            parts.push(part);
            left = left.checked_sub(takes).expect("a part has no more elements than are left");
        }
        format!("&[{}]", parts.join(", "))
    }

    /// The address of a literal that is given no type, beside another
    /// address or another such literal; and slices that are compared.
    fn beside(&mut self, params: &Params, n: usize) -> String {
        let (p, q, s) = (params.read, params.write, params.slice);
        let op = *self.rng.pick(&["+=", "^="]);
        let other = self.rng.range(0, 5) as u32;
        match self.rng.below(11) {
            // Strings among the elements, and what is laid out after them
            9 | 10 => {
                let mut names = Vec::new();
                for _ in 0..self.rng.range(1, 3) {
                    let from = self.rng.below(20);
                    let to = self.rng.range(from as i64, 26) as usize;
                    names.push(format!("\"{}\"", &"abcdefghijklmnopqrstuvwxyz"[from..to]));
                }
                if self.ty(s) == "u8" && self.rng.chance(30) {
                    names.push("s".to_string());
                }
                let (at, names) = (self.rng.below(names.len()), names.join(", "));
                match self.rng.below(4) {
                    0 => format!("let ns{n} = &[{names}]\n  for v in ns{n}[{at}] {{ acc {op} v as u64 }}"),
                    1 => {
                        format!("let ns{n} = [&[{names}], &[{names}, \"q\"]]\n  for v in ns{n}[1] {{ for w in v {{ acc {op} w as u64 }} }}")
                    }
                    2 => format!("for v in &[{names}] {{ for w in v {{ acc {op} w as u64 }} }}"),
                    _ => format!("let ns{n}: []u8 = \"after{n}\"\n  acc {op} (ns{n}.ptr as u32) as u64 + ns{n}.len as u64"),
                }
            }
            // Rows of one length, or of several, which are slices
            0..=3 => {
                let (elem, len, exists) = match self.rng.below(4) {
                    0 => (s, other, "s".to_string()),
                    1 => (q.0, q.1, "q".to_string()),
                    2 => (p.0, p.1, format!("p[{}..]", self.index(p.1))),
                    _ => (p.0, p.1, "p".to_string()),
                };
                let mut rows = vec![exists];
                for _ in 0..self.rng.range(1, 4) {
                    let len = if self.rng.chance(55) { len } else { self.rng.range(0, 5) as u32 };
                    let row = self.untyped(elem, len.min(9));
                    rows.insert(self.rng.below(rows.len() + 1), row);
                }
                // (sometimes of literals alone)
                if self.rng.chance(15) {
                    rows.retain(|row| row.starts_with('&'));
                }
                let at = self.rng.below(rows.len());
                let rows = rows.join(", ");
                let v = self.wide("v", elem);
                match self.rng.below(3) {
                    0 => format!("for r{n} in &[{rows}] {{ for v in r{n} {{ acc {op} {v} }} }}"),
                    1 => format!("let bs{n} = [({at}:u32, {}), (1, {})]\n  acc {op} bs{n}[1].1.len as u64", "s", self.untyped(s, other)),
                    _ => format!("let bs{n} = [{rows}]\n  for v in bs{n}[{at}] {{ acc {op} {v} }}\n  acc {op} bs{n}[0].len as u64"),
                }
            }
            // Branches
            4 | 5 => {
                let (elem, len, exists) = match self.rng.below(3) {
                    0 => (s, other, "s"),
                    1 => (q.0, q.1, "q"),
                    _ => (p.0, p.1, "p"),
                };
                let (literal, v) = (self.untyped(elem, len), self.wide("v", elem));
                let (one, two) = if self.rng.chance(50) { (exists.to_string(), literal) } else { (literal, exists.to_string()) };
                let more = if self.rng.chance(30) { format!(" elif x == 2 {{ {} }}", self.untyped(elem, len)) } else { String::new() };
                format!(
                    "let bb{n} = if x > {} {{ {one} }}{more} else {{ {two} }}\n  for v in bb{n} {{ acc {op} {v} }}\n  acc {op} bb{n}.len as u64",
                    self.rng.range(0, 40)
                )
            }
            // Compared
            6 => {
                let (literal, is) = (self.untyped(p.0, p.1), *self.rng.pick(&["==", "!="]));
                let (a, b) = if self.rng.chance(50) { ("p".to_string(), literal) } else { (literal, "p".to_string()) };
                format!("if {a} {is} {b} {{ acc {op} {} }}", self.rng.range(1, 99))
            }
            _ => {
                let (from, is) = (self.rng.range(0, p.1 as i64), *self.rng.pick(&["==", "!="]));
                let (a, b) = match self.rng.below(4) {
                    0 => ("s".to_string(), "s[..]".to_string()),
                    1 => (format!("p[{from}..]"), format!("p[x & {}..]", Self::mask(p.1))),
                    2 if p.0 == s => ("s".to_string(), format!("p[{from}..]")),
                    _ => (format!("p[{from}..]"), format!("p[..{from}]")),
                };
                format!("if {a} {is} {b} {{ acc {op} {} }}", self.rng.range(1, 99))
            }
        }
    }

    /// How many elements of a type lie in so many of another.
    fn count_as(len: u32, from: usize, to: usize) -> u32 {
        len * (INTS[from].1 / 8) / (INTS[to].1 / 8)
    }

    /// Memory seen as elements of another type (reference 4.6, 10.5), and
    /// an array that a zero ends.
    fn viewed(&mut self, params: &Params, n: usize) -> String {
        let (p, q) = (params.read, params.write);
        let op = *self.rng.pick(&["+=", "^=", "-="]);
        let to = self.rng.below(INTS.len());
        let ty = self.ty(to);
        // (as many as there are in all of an array, and at least none)
        let (pn, qn) = (Self::count_as(p.1, p.0, to), Self::count_as(q.1, q.0, to));
        let view = |name: &str, call: bool| if call { format!("view({ty}, {name})") } else { format!("{name}.{ty}") };
        let call = self.rng.chance(30);
        let (pv, qv, sv) = (view("p", call), view("q", false), view("s", call));
        let value = self.filled(to, q);
        let struct_of = {
            let (a, b) = (self.rng.below(INTS.len()), self.rng.below(INTS.len()));
            let (first, second) = (self.ty(a), self.ty(b));
            let read = format!("({}) ^ ({})", self.wide("v.a", a), self.wide("v.b", b));
            (format!("(a: {first}, b: {second})"), read)
        };
        match self.rng.below(24) {
            0 | 1 if pn > 0 => {
                let at = self.index(pn);
                format!("acc {op} {}", self.wide(&format!("{pv}[{at}]"), to))
            }
            2 if pn > 0 => format!("acc {op} {}", self.wide(&format!("{pv}[x & {}]", Self::mask(pn)), to)),
            3 => format!("for v in {pv} {{ acc {op} {} }}", self.wide("v", to)),
            4 => format!("for i, v in {sv} {{ acc {op} ({}) * (i as u64 + 1) }}", self.wide("v", to)),
            5 => format!("acc {op} ({pv}.len + {sv}.len) as u64"),
            6 => format!("for i in {sv}.len {{ acc {op} {} }}", self.wide(&format!("{sv}[i]"), to)),
            7 => format!("if x < {sv}.len {{ acc {op} {} }}", self.wide(&format!("{sv}[x]"), to)),
            8 => {
                let fallback = self.number(to);
                format!("acc {op} {}", self.wide(&format!("({sv}[x & 7] ?? {fallback})"), to))
            }
            9 | 10 if qn > 0 => {
                let (at, back) = (self.index(qn), self.index(q.1));
                format!("{qv}[{at}] = {value}\n  acc {op} {}", self.wide(&format!("q[{back}]"), q.0))
            }
            11 if qn > 0 => format!("{qv}[x & {}] {} 1", Self::mask(qn), self.rng.pick(&["+=", "^="])),
            12 => format!("let vs{n} = {sv}\n  acc {op} vs{n}.len as u64\n  for v in vs{n} {{ acc {op} {} }}", self.wide("v", to)),
            // (a view of a view, and of a range)
            13 => {
                let other = INTS[self.rng.below(INTS.len())].0;
                let from = self.index(p.1);
                format!("acc {op} ({sv}.{other}.len + p[{from}..].{ty}.{other}.len) as u64")
            }
            14 => {
                let from = self.index(p.1);
                format!("for v in p[{from}..].{ty} {{ acc {op} {} }}", self.wide("v", to))
            }
            15 => format!("for v in view({}, s) {{ acc {op} {} }}", struct_of.0, struct_of.1),
            16 => format!(
                "let vp{n} = view({}, p)\n  acc {op} vp{n}.len as u64\n  for v in vp{n} {{ acc {op} {} }}",
                struct_of.0, struct_of.1
            ),
            17 if pn > 0 => {
                let at = self.index(pn);
                format!("let vm{n} = p.ptr.{ty}\n  acc {op} {}", self.wide(&format!("vm{n}[{at}]"), to))
            }
            18 => format!("acc {op} (p.f32.len + s.f64.len) as u64\n  for v in s.f32 {{ acc {op} (v asbits u32) as u64 }}"),
            19 if self.cell.is_some() => {
                format!("for i, v in st.c.{ty} {{ acc {op} ({}) + i as u64 }}", self.wide("v", to))
            }
            20 => format!("(acc, x) = (acc {op_plain} {sv}.len as u64, {sv}.len)", op_plain = &op[..1]),
            _ => match self.ended {
                Some(elem) => match self.rng.below(6) {
                    0 => format!("acc {op} cstr_len(ze) as u64"),
                    1 => format!("for v in cstr(ze) {{ acc {op} {} }}", self.wide("v", elem)),
                    2 => format!("acc {op} (cstr(ze).len + ze.cstr().{ty}.len) as u64"),
                    3 => format!("let zs{n} = ze.cstr()\n  if x < zs{n}.len {{ acc {op} {} }}", self.wide(&format!("zs{n}[x]"), elem)),
                    4 => format!("let zp{n} = ze\n  acc {op} {}", self.wide(&format!("(cstr(zp{n})[x & 3] ?? 9)"), elem)),
                    _ => format!("for v in ze.cstr().{ty} {{ acc {op} {} }}", self.wide("v", to)),
                },
                None => format!("acc {op} {sv}.len as u64"),
            },
        }
    }

    /// The bounds of a range of so many elements, and how many it is of
    /// where that is constant. Of a many-pointer (`len` as none) nothing
    /// tests them.
    fn bounds(&mut self, len: u32, many: bool) -> (String, Option<u32>) {
        let mask = Self::mask(len);
        match self.rng.below(12) {
            0..=2 if !many => ("..".into(), Some(len)),
            3 | 4 => {
                let from = self.rng.range(0, len as i64) as u32;
                let to = self.rng.range(from as i64, len as i64) as u32;
                (format!("{from}..{to}"), Some(to - from))
            }
            5 => (format!("..x & {mask}"), None),
            6 => (format!("x & {}..{len}", mask >> 1), None),
            7 => {
                let count = self.rng.below(len as usize) as u32;
                (format!("(x & 1)..(x & 1) + {count}"), Some(count))
            }
            8 => ("(x & 1)..(x & 3)".into(), None),
            9 => ("..x".into(), None),
            10 => {
                let count = self.rng.below(4);
                (format!("(x >> 6)..(x >> 6) + {count}"), Some(count as u32))
            }
            _ => ("..x % 5".into(), None),
        }
    }

    /// A number of a type that a fill computes: a constant, one of all
    /// ones or zeros, or one whose computing writes.
    fn filled(&mut self, elem: usize, q: (usize, u32)) -> String {
        let qi = self.index(q.1);
        match self.rng.below(9) {
            0 | 1 => "0".into(),
            2 if INTS[elem].2 => "-1".into(),
            2 => format!("~0:{}", self.ty(elem)),
            3 => self.number(elem).to_string(),
            // (a sum: what is cut to a narrow type is computed all the same)
            4 => self.of_u32("(x + 1)", elem),
            5 => self.narrow(elem),
            6 => {
                let (a, b) = (self.number(elem), self.number(elem));
                format!("(if x < 20 {{ {a} }} else {{ {b} }})")
            }
            7 => {
                let (a, b) = (self.number(elem), self.number(elem));
                format!("(if x < 20 {{ x += 1\n  ({a}) }} else {{ q[{qi}] = 1\n  ({b}) }})")
            }
            _ => format!("({}) ^ 1", self.of_u32("x", elem)),
        }
    }

    /// A range that is filled, or copied into (reference 4.8).
    fn range_assigned(&mut self, params: &Params, n: usize) -> String {
        let q = params.write;
        // What is written: the array, what a many-pointer to it reaches,
        // the array of a struct that lies in memory, or a view of them
        let to = self.rng.below(INTS.len());
        let (before, target, elem, len, many) = match (self.cell, self.rng.below(6)) {
            (Some((_, _, c, len)), 0) => (String::new(), "st.c".to_string(), c, len, false),
            (_, 1 | 2) => (format!("let mq{n} = q.ptr\n  "), format!("mq{n}"), q.0, q.1, true),
            (_, 3) => (format!("let sq{n}: []mut {} = q\n  ", self.ty(q.0)), format!("sq{n}"), q.0, q.1, false),
            (_, 4) if Self::count_as(q.1, q.0, to) > 0 => {
                let many = self.rng.chance(30);
                let name = if many { "q.ptr" } else { "q" };
                (String::new(), format!("{name}.{}", self.ty(to)), to, Self::count_as(q.1, q.0, to), many)
            }
            _ => (String::new(), "q".to_string(), q.0, q.1, false),
        };
        let (bounds, count) = self.bounds(len, many);
        let written = format!("{before}{target}[{bounds}] = ");
        // What can be copied: anything of the same element type
        let mut from: Vec<(String, Option<u32>)> = vec![("q".into(), Some(q.1)), ("q.ptr".into(), None)];
        from.retain(|_| q.0 == elem);
        if params.read.0 == elem {
            from.push(("p".into(), Some(params.read.1)));
            from.push(("p.ptr".into(), None));
        }
        if params.slice == elem {
            from.push(("s".into(), Some(0)));
        }
        if self.rng.chance(40) {
            let (ty, p) = (self.ty(elem), params.read);
            from.push((format!("p.{ty}"), Some(Self::count_as(p.1, p.0, elem))));
            from.push((format!("s.{ty}"), Some(0)));
            from.push((format!("q.{ty}"), Some(Self::count_as(q.1, q.0, elem))));
        }
        if let Some((_, _, c, len)) = self.cell {
            if c == elem {
                from.push(("st.c".into(), Some(len)));
            }
        }
        let small = count.filter(|&count| count <= 6);
        let value = match (self.rng.below(10), small) {
            (0..=2, _) => self.filled(elem, q),
            // (an array literal, of as many elements)
            (3, Some(count)) if count > 0 => {
                let parts: Vec<String> = (0..count).map(|_| self.filled(elem, q)).collect();
                format!("{}[{}]", if self.rng.chance(30) { "&" } else { "" }, parts.join(", "))
            }
            (4, Some(count)) if count > 0 => format!("[{}; {count}]", self.filled(elem, q)),
            _ if from.is_empty() => self.filled(elem, q),
            _ => {
                let (name, len) = self.rng.pick(&from).clone();
                match (len, count) {
                    // (as many as are written: constant bounds, or the same)
                    // (a slice is written with a length of 0 here)
                    (Some(len), Some(count)) if len > 0 && count <= len => {
                        let at = self.rng.below((len - count) as usize + 1);
                        format!("{name}[{at}..{}]", at as u32 + count)
                    }
                    (None, Some(count)) => format!("{name}[(x & 1)..(x & 1) + {count}]"),
                    (Some(len), _) if len == 0 || self.rng.chance(30) => name,
                    _ => format!("{name}[{}]", if bounds == ".." { "..x & 3".into() } else { bounds.clone() }),
                }
            }
        };
        let again = match self.rng.below(5) {
            // (its count was tested, or its bytes are known to be few)
            0 if many => format!("\n  {target}[{bounds}] = {}", self.filled(elem, q)),
            1 => {
                let at = self.index(q.1);
                format!("\n  acc ^= {}", self.wide(&format!("q[{at}]"), q.0))
            }
            _ => String::new(),
        };
        // (copied back where the bounds are small numbers, so that most
        // programs run on)
        match self.rng.below(4) {
            0 if bounds == "..x" => format!("if x <= {len} {{ {written}{value}{again} }}"),
            _ => format!("{written}{value}{again}"),
        }
    }

    /// Elements of several registers: structs, and slices.
    fn elements_assigned(&mut self, n: usize) -> String {
        let (a, b, len) = self.pairs.unwrap_or((0, 0, 1));
        let (x, y) = (self.number(a), self.number(b));
        let at = self.index(len);
        let (bounds, count) = self.bounds(len, false);
        let back = self.index(len);
        match self.rng.below(17) {
            0 => "es[..] = (0, 0)".to_string(),
            1 => format!("es[{bounds}] = ({x}, {y})"),
            2 => format!("es[{bounds}] = ({}, {y})", self.of_u32("x", a)),
            3 => format!("es[{bounds}] = es[{at}]"),
            4 => match count.filter(|&count| count > 0 && count < 5) {
                Some(count) => {
                    let parts = vec![format!("({x}, {})", self.of_u32("x", b)); count as usize];
                    format!("es[{bounds}] = [{}]", parts.join(", "))
                }
                None => format!("es[{bounds}] = es[{bounds}]"),
            },
            5 => format!("es[1..] = es[..{}]", len - 1),
            6 => format!("ns[{}..] = \"xy\"\n  acc += ns[x & 1].len as u64", self.rng.below(3)),
            7 => format!("ns[..2] = ns[1..]\n  for v{n} in ns {{ acc += v{n}.len as u64 }}"),
            // (structs of the same fields, laid out another way where the one
            // is extern: a value goes from the one to the other part by part)
            8 => format!("es[{at}] = gs[{back}]\n  gs[{back}] = es[x & {}]", Self::mask(len)),
            9 => self.rng.pick(&["gs.* = es.*", "es.* = gs.*"]).to_string(),
            10 => format!("let eg{n}: G = es[{at}]\n  acc ^= {}", self.wide(&format!("eg{n}.b"), b)),
            11 => format!("gs[{bounds}] = es[{at}]"),
            12 => format!("for v{n} in es {{ acc += {} }}", self.wide(&format!("v{n}.b"), b)),
            13 => format!("acc += (es.u8.len + sizeof(E) + sizeof([{len}]E)) as u64"),
            14 => format!("es.u8[x & 1] = 7\n  es[{at}].b = {y}\n  acc ^= {}", self.wide(&format!("es[{back}].a"), a)),
            15 => match self.texts {
                Some(count) => format!("acc ^= {}", self.wide(&format!("ts[x & {}].b", Self::mask(count)), b)),
                None => format!("let el{n} = &[es[{at}], ({x}, {y})]\n  acc += {}", self.wide(&format!("el{n}[x & 1].b"), b)),
            },
            _ => format!("let me{n} = es.ptr\n  me{n}[..x % 3] = E({x}, {y})\n  me{n}[..x % 3] = es[0]"),
        }
    }

    /// A statement that is refused, each for a reason of its own.
    fn mistake(&mut self, fault: usize, params: &Params) {
        let (p, q) = (params.read, params.write);
        let text = match fault {
            0 => {
                let past = p.1 + self.rng.below(3) as u32;
                format!("acc += {}", self.wide(&format!("p[{past}]"), p.0))
            }
            1 => format!("acc += {}", self.wide("p[x]", p.0)),
            2 => format!("p[{}] = 1", self.index(p.1)),
            3 => format!("q[{}] = 1.5", self.index(q.1)),
            4 => format!("acc += {}", self.wide("s[0]", params.slice)),
            5 => format!("{}.len = 3", self.rng.pick(&["p", "q", "s.ptr"])),
            6 => "acc += p.ptr.len as u64".to_string(),
            7 if INTS[q.0].1 < 64 => format!("q[{}] = acc", self.index(q.1)),
            8 => format!("q[0..{}] = {}", q.1, self.rng.pick(&["1.5", "true", "\"ab\"", "acc", "nope", "p[0..0]", "&[1.5]", "(1, 2)"])),
            9 => format!("q[..{}] = q[0..{}]", q.1, self.index(q.1)),
            11 => {
                let wrong = [
                    "q.u16 = 3",
                    "s.u32.len = 1",
                    "acc += x.u8 as u64",
                    "acc += p.bool.len as u64",
                    "acc += view(bool, p).len as u64",
                    "acc += view((a: u8, b: bool), s).len as u64",
                    "acc += view(p, u8).len as u64",
                    "p.u8[0] = 1",
                    "acc += cstr_len(p) as u64",
                    "acc += s.u8[0] as u64",
                    "acc += p.u8[400] as u64",
                    "q.u8[0] = 1.5",
                    "acc += acc.u8",
                ];
                self.rng.pick(&wrong).to_string()
            }
            10 => format!("{} = 0", self.rng.pick(&["p[..]", "q.ptr[..]", "x[..]", "q[1.5..]", "q[..nope]"])),
            _ => {
                let past = p.1 + 1 + self.rng.below(3) as u32;
                format!("for v in p[{}..{past}] {{ acc += {} }}", p.1, self.wide("v", p.0))
            }
        };
        self.line(&text);
    }
}
