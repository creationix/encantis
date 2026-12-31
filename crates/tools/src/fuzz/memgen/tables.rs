//! Tables and brands of addresses (reference 2.13), for the programs of
//! `memgen`: a table that is a slice, one that is an array held behind its
//! pointer, a struct that holds both with an index of each, a brand of
//! `[]u8` and one of a pointer to an array. They are indexed by their
//! brands and by constants, looped over, ranged, read as what they are of
//! with `as` and made of it, given to functions and assigned.

use super::{Gen, INTS};

/// The tables of a program: `Kt` indexes a slice, `Lt` an array of `len`.
pub(super) struct Tables {
    /// The type of the elements, a place in `INTS`
    elem: usize,
    /// How many elements the slices have
    count: u32,
    /// How many the array has
    len: u32,
    /// How many bytes the text has
    text: u32,
}

pub(super) const FAULTS: usize = 16;

impl Gen<'_> {
    pub(super) fn declare_tables(&mut self) {
        let elem = self.rng.below(INTS.len());
        let (count, len, text) = (self.rng.range(1, 6) as u32, self.rng.range(1, 6) as u32, self.rng.range(1, 6) as u32);
        let ty = self.ty(elem);
        let values = |gen: &mut Self, n: u32| {
            let values: Vec<String> = (0..n).map(|_| gen.number(elem).to_string()).collect();
            values.join(", ")
        };
        let (read, write) = (values(self, count), values(self, count));
        let (array, held) = (values(self, len), values(self, len));
        let row = values(self, 2);
        let letters: String = (0..text).map(|_| (b'a' + self.rng.below(26) as u8) as char).collect();
        let (first, second) = (self.rng.below(count as usize), self.rng.below(len as usize));
        // (an index of a table of itself, for a list of places in it)
        let after = self.rng.below(count as usize);
        self.out.push_str(&format!(
            "type Kt = brand u32\ntype Ot = brand u32\ntype Lt = brand u32#{len}\ntype Nt = brand []u8\ntype Pt = brand *mut [2]{ty}\n\
             type Tt = [Kt]{ty}\ntype Ht = (t: [Kt]mut {ty}, k: Kt, a: *mut [Lt]{ty}, l: Lt, own: [Lt]{ty}, up: ?Tt, n: Nt)\n\
             data tr: [Kt]{ty} = [{read}]\ndata bw: []mut {ty} = mut [{write}]\ndata ta: *mut [Lt]{ty} = mut [{array}]\n\
             data tn: Nt = \"{letters}\"\ndata bp: *mut [2]{ty} = mut [{row}]\n\
             data th: *mut Ht = mut (bw as [Kt]mut {ty}, {first}, ta, {second}, [{held}], {}, tn)\nglobal tg: Tt = tr\nglobal tk: Kt = {after}\n\
             global tw: [Kt]mut {ty} = bw as [Kt]mut {ty}\nglobal tp: Pt = bp as Pt\n",
            if self.rng.chance(50) { "none" } else { "tr" },
        ));
        self.out.push_str(&format!(
            "func sumt(t: [Kt]{ty}) -> u64 {{\n  let n: u64 = t.len as u64\n  for id, v in t {{ n = n * 3 + ({}) + (id as u32) as u64 }}\n  return n\n}}\n\
             func att(a: *[Lt]{ty}, l: Lt) -> {ty} => a[l]\n\
             func partt(n: Nt, x: u32) -> Nt => n[x..] ?? n\n",
            self.wide("v", elem)
        ));
        self.tables = Some(Tables { elem, count, len, text });
    }

    /// A statement over the tables.
    pub(super) fn table_statement(&mut self, n: usize, op: &str) -> String {
        let Some(&Tables { elem, count, len, text }) = self.tables.as_ref() else { return String::new() };
        let ty = self.ty(elem);
        let slice = *self.rng.pick(&["tr", "tw", "th.t", "tg"]);
        let written = *self.rng.pick(&["tw", "th.t"]);
        let array = *self.rng.pick(&["ta", "th.a", "(&th.own)", "th.own"]);
        let places = *self.rng.pick(&["ta", "th.a", "th.own"]);
        let index = match self.rng.below(5) {
            0 => "th.k".to_string(),
            1 => "tk".to_string(),
            2 => format!("(x & {})", Self::mask(count)) + " as Kt",
            3 => self.rng.below(count as usize + 1).to_string(),
            _ => "x as Kt".to_string(),
        };
        let mask = Self::mask(len);
        let slot = match self.rng.below(3) {
            0 => "th.l".to_string(),
            1 => self.rng.below(len as usize).to_string(),
            _ => format!("(x & {mask}) as Lt"),
        };
        let number = self.number(elem);
        let wide = |gen: &Self, value: &str| gen.wide(value, elem);
        match self.rng.below(34) {
            0 | 1 => format!("acc {op} {}", wide(self, &format!("({slice}[{index}] ?? {number})"))),
            2 | 3 => format!("if let v = {slice}[{index}] {{ acc {op} {} }} else {{ acc += 3 }}", wide(self, "v")),
            4 => format!("for id, v in {slice} {{ if id == {index} {{ acc {op} {} }} }}", wide(self, "v")),
            5 => format!("for id, &v in {written} {{ v.* = {}\n    th.k = id }}", self.narrow(elem)),
            6 => format!("if let w = &{written}[{index}] {{ w.* {} 1\n    acc {op} {} }}", self.rng.pick(&["+=", "^="]), wide(self, "w.*")),
            7 | 8 => format!("acc {op} {}", wide(self, &format!("{array}[{slot}]"))),
            9 => format!("{places}[{slot}] = {}", self.narrow(elem)),
            10 => format!("{places}[{slot}] {} {}", self.rng.pick(&["+=", "^=", "-="]), self.rng.range(1, 9)),
            11 => format!("for id, v in {array} {{ let id{n}: Lt = id\n    acc {op} {} }}", wide(self, &format!("(v ^ {places}[id{n}])"))),
            12 => format!("for id, &v in {places} {{ v.* = {}\n    th.l = id }}", self.narrow(elem)),
            13 => {
                format!("for i, v in {slice}[{}..] ?? {slice} as []{ty} {{ acc {op} ({}) + i as u64 }}", self.rng.below(3), wide(self, "v"))
            }
            14 => format!("let tx{n}: [Kt]{ty} = {slice}[..]\n  acc {op} sumt(tx{n})"),
            15 => format!("let ty{n} = {slice} as []{ty}\n  acc {op} {}", wide(self, &format!("(ty{n}[x] ?? {number})"))),
            16 => format!("acc {op} sumt({slice}) + {}", wide(self, &format!("att({array}, {slot})").replace("th.own,", "&th.own,"))),
            17 => format!("acc {op} sumt(&[{number}, {}, x as {ty}])", self.number(elem)),
            18 => format!("acc {op} sumt((({array} as *[{len}]{ty}) as []{ty}) as [Kt]{ty})").replace("(th.own as", "((&th.own) as"),
            19 => format!("let tz{n} = th.own\n  tz{n}[{}] = {}\n  th.own = tz{n}", self.rng.below(len as usize), self.narrow(elem)),
            20 => format!("tg = {}", ["tr", "tw", "th.t", "tg[..]", "th.up ?? tr"][self.rng.below(5)]),
            21 => format!("tk = {index}\n  acc {op} (tk as u32) as u64"),
            22 => format!("th.up = {}", ["none", "tr", "tg", "tw"][self.rng.below(4)]),
            23 => format!("if let up = th.up {{ acc {op} sumt(up) }} else {{ acc += 1 }}"),
            24 => format!("let tu{n} = th.up\n  if tu{n} != none {{ acc {op} {} }}", wide(self, &format!("(tu{n}[{index}] ?? {number})"))),
            25 => format!("for b in th.n {{ acc {op} b as u64 }}\n  th.n = partt(th.n, x)"),
            26 => format!("if let nn = th.n[1..x] {{ acc {op} partt(nn, 1).len as u64\n    th.n = nn }} else {{ th.n = tn }}"),
            27 => format!(
                "acc {op} (tn[x] ?? {}) as u64 + (tn[..{}] ?? tn).len as u64",
                self.rng.range(0, 99),
                self.rng.below(text as usize + 1)
            ),
            28 => format!("tp[{}] = {}\n  acc {op} {}", self.rng.below(2), self.narrow(elem), wide(self, "(tp[0] ^ tp[1])")),
            29 => format!(
                "for &v in tp {{ v.* = {} }}\n  let tq{n} = (tp as *mut [2]{ty}) as Pt\n  acc {op} {}",
                self.narrow(elem),
                wide(self, &format!("tq{n}[x & 1]"))
            ),
            30 => {
                format!("while tk < {count} {{ acc {op} {}\n    tk = (tk as u32 + 1) as Kt }}", wide(self, &format!("({slice}[tk] ?? 0)")))
            }
            31 => format!(
                "func nt{n}(k: Kt) -> u64 {{\n    th.k = k\n    return {}\n  }}\n  acc {op} nt{n}({index})",
                wide(self, &format!("({slice}[th.k] ?? {number})"))
            ),
            32 => format!(
                "let td{n} = th.*\n  th.a[td{n}.l] = {}\n  acc {op} {}",
                self.narrow(elem),
                wide(self, &format!("td{n}.a[td{n}.l]"))
            ),
            _ => format!("acc {op} ({slice}.len + th.own.len + tn.len + ta.len) as u64 + sizeof(Ht) as u64"),
        }
    }

    /// A mistake over the tables, each refused for a reason of its own.
    pub(super) fn table_mistake(&mut self, fault: usize) -> String {
        let Some(&Tables { elem, len, .. }) = self.tables.as_ref() else { return String::new() };
        let ty = self.ty(elem);
        match fault {
            0 => format!("acc += {}", self.wide("(tr[x] ?? 0)", elem)),
            1 => format!("acc += {}", self.wide("(tr[x as Ot] ?? 0)", elem)),
            2 => format!("acc += {}", self.wide("(s[x as Kt] ?? 0)", 6)),
            3 => format!("acc += {}", self.wide("ta[x]", elem)),
            4 => {
                let past = len + self.rng.below(2) as u32;
                format!("acc += {}", self.wide(&format!("ta[{past}]"), elem))
            }
            5 => format!("let bad: []{ty} = tr"),
            6 => format!("let bad: *[{len}]{ty} = ta"),
            7 => "let bad = tr[x..] ?? tr\n  acc += sumt(bad)".to_string(),
            8 => "tr[1] = 0".to_string(),
            9 => "let bad: Nt = &[x as u8, 2]".to_string(),
            10 => "let bad: Nt = tn as []u8".to_string(),
            11 => "tk += 1".to_string(),
            12 => format!(
                "let bad = th.own[th.l]\n  acc += {}\n  let worse = th.own\n  acc += {}",
                self.wide("bad", elem),
                self.wide("worse[th.l]", elem)
            ),
            13 => "for id, v in tr { acc += id as u64 + s[id] }".to_string(),
            14 => format!("let bad: Pt = &[x as {ty}, 1]"),
            _ => "acc += tr[tk..].len as u64".to_string(),
        }
    }
}
