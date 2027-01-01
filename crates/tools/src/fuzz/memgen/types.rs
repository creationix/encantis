//! Modules of declared types that name each other (reference 2.11), for the
//! programs of `memgen`: structs, enums, brands, tables and names for any
//! type, in any order, each reached by value where that ends and through an
//! address in any case. Every one of them is right: each is loaded and
//! stored whole, and gives its size.

use super::super::rng::Rng;

struct Types<'r> {
    rng: &'r mut Rng,
    names: Vec<String>,
}

pub(super) fn program(rng: &mut Rng) -> String {
    let count = rng.range(2, 7) as usize;
    let mut types = Types { rng, names: (0..count).map(|i| format!("T{i}")).collect() };
    let few = types.rng.range(1, 4);
    let mut decls = vec!["type Id = brand u32".to_string(), format!("type Few = brand u32#{few}")];
    decls.extend((0..count).map(|i| types.declaration(i)));
    // (in any order: a declaration sees the others wherever they are)
    for last in (1..decls.len()).rev() {
        let other = types.rng.below(last + 1);
        decls.swap(last, other);
    }
    let uses = types.names.iter().map(|name| {
        format!(
            "export func of_{0}(x: u32) -> u32 {{\n  let p = (x % 256 + 1024) as *mut {name}\n  let whole: {name} = p.*\n  \
             let all = p as [*]mut {name}\n  all[1] = whole\n  p.* = all[1]\n  return sizeof({name})\n}}\n",
            name.to_lowercase()
        )
    });
    let uses: String = uses.collect();
    format!("memory 1\n{}\n{uses}", decls.join("\n"))
}

impl Types<'_> {
    /// The declaration of type `i`, which holds by value only those before it.
    fn declaration(&mut self, i: usize) -> String {
        let name = self.names[i].clone();
        match self.rng.below(10) {
            0..=3 => {
                let fields = (0..self.rng.range(1, 3)).map(|f| format!("f{f}: {}", self.ty(i, false, 0)));
                format!("type {name} = ({},)", fields.collect::<Vec<_>>().join(", ")).replace(",)", ")")
            }
            4..=6 => {
                let (one, two, three) = (self.ty(i, false, 0), self.ty(i, false, 0), self.ty(i, false, 0));
                let unit = if self.rng.chance(70) { format!("No{name}, ") } else { String::new() };
                format!("enum {name} {{ {unit}One{name}(p: {one}), Two{name}({two}, {three}) }}")
            }
            7 => format!("type {name} = {}", self.ty(i, false, 0)),
            _ => format!("type {name} = brand {}", self.ty(i, false, 0)),
        }
    }

    /// A type written in the declaration of type `i`, `behind` an address or not.
    fn ty(&mut self, i: usize, behind: bool, depth: usize) -> String {
        let writes = if self.rng.chance(30) { "mut " } else { "" };
        match self.rng.below(if depth > 2 { 4 } else { 14 }) {
            0 | 1 => self.rng.pick(&["u8", "u32", "i16", "f32", "u64", "bool", "u32#9", "u128", "u256#9"]).to_string(),
            2 | 3 => match if behind { self.names.len() } else { i } {
                0 => "i32".to_string(),
                known => self.names[self.rng.below(known)].clone(),
            },
            4 | 5 => format!("*{writes}{}", self.ty(i, true, depth + 1)),
            6 | 7 => format!("[]{writes}{}", self.ty(i, true, depth + 1)),
            8 => format!("?*{writes}{}", self.ty(i, true, depth + 1)),
            9 => format!("?[]{writes}{}", self.ty(i, true, depth + 1)),
            10 => format!("[Id]{writes}{}", self.ty(i, true, depth + 1)),
            11 => format!("*{writes}[Few]{}", self.ty(i, true, depth + 1)),
            12 => format!("[{}]{}", self.rng.range(1, 3), self.ty(i, behind, depth + 1)),
            _ => format!("(a: {}, b: {})", self.ty(i, behind, depth + 1), self.ty(i, behind, depth + 1)),
        }
    }
}
