//! What is checked of a value that comes in from the host (reference 7.2,
//! What the host sees): the arguments of an exported function, before it is
//! entered, and the results of an imported one, once it has given them. The
//! program trusts its own types and writes no check where it reads a value;
//! the host has no types, and gives whatever registers it likes.
//!
//! `from_host` is the one question asked, for a type: what about the
//! registers of a value would be wrong. `to_host` is the other way: what
//! the host is promised of an argument that it is given, which is that an
//! address of an extern struct is aligned, as C reads one in place
//! (reference 9.6). The answers hold no wasm. Lowering writes them
//! (`lower::host`), and a test runs them on made-up registers beside the
//! module (`crates/tools/tests/host.rs`).
//!
//! A global is not checked, neither one that is imported nor one that is
//! exported (reference 7.1): it would have to be where it is read, or for
//! all of them when the module starts.
//!
//! What an address says is always checked, since the program proves its
//! indexes against the length it is given: a plain address is not null, and
//! what it is the address of lies in memory. That a number is one of its
//! type is checked with `--check-host` alone, and each check says of itself
//! which of the two it is (`Wrong::of_number`). What lies behind an address
//! that was checked is not followed: the registers are what comes in.

use std::collections::HashMap;
use std::rc::Rc;

use crate::sema::types::{TyId, TyKind, Types};
use crate::sema::whole::Whole;

/// A check of a value's registers, each named by its place among them. One
/// that is held in the slot of an enum's payload may be wider there: its
/// low 32 bits are the register.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    /// The call traps where one of these is so.
    Refused(Vec<Wrong>),
    /// Where this register is not 0: an address, which would be none, or a
    /// length.
    There(u32, Vec<Check>),
    /// What the variant holds that the tag in this register names
    /// (`named`): for each variant its checks. `known`: a check before it
    /// refuses a tag that no variant has.
    Holds { tag: u32, known: bool, each: Rc<Vec<Vec<Check>>> },
}

/// What may be wrong with a register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    /// An address is 0, which is null.
    Null(u32),
    /// The address of a slice is 0, and its length, in the register after
    /// it, is not: the first element would have the address of none.
    NullWithElements(u32),
    /// So many bytes from an address on do not all lie in memory.
    PastEnd { address: u32, bytes: u64 },
    /// The elements of a slice, of so many bytes each, do not all lie in
    /// memory. How many there are is in the register after its address.
    ElementsPastEnd { address: u32, each: u64 },
    /// An unsigned number, of 64 bits where `wide`, is above this one.
    Above { register: u32, most: u64, wide: bool },
    /// A number of so many registers of 64 bits, from this one on, the lowest
    /// first, is above this one.
    AboveWide { register: u32, limbs: u32, most: Whole },
    /// A signed number of so many bits is not its own sign extension.
    NotExtended { register: u32, bits: u16 },
    /// A tag is none of an enum of so many variants.
    NoVariant { tag: u32, variants: u32 },
    /// An address is no multiple of the alignment, which is a power of 2.
    Misaligned { address: u32, align: u32 },
}

impl Wrong {
    /// Whether it says that a number is none of its type, which is asked
    /// with `--check-host` alone.
    pub fn of_number(self) -> bool {
        match self {
            Wrong::Null(_)
            | Wrong::NullWithElements(_)
            | Wrong::PastEnd { .. }
            | Wrong::ElementsPastEnd { .. }
            | Wrong::Misaligned { .. } => false,
            Wrong::Above { .. } | Wrong::AboveWide { .. } | Wrong::NotExtended { .. } | Wrong::NoVariant { .. } => true,
        }
    }
}

/// Which of the variants of an enum of so many a tag names. The tag of an
/// enum of two is read as a bool, so any but 0 is the second's (reference
/// 6.3), and the payload is checked as it is read. Of another enum a tag
/// that no variant has names none, and no payload is read under it.
pub fn named(tag: u32, variants: usize) -> Option<usize> {
    match tag as usize {
        tag if tag < variants => Some(tag),
        _ if variants == 2 => Some(1),
        _ => None,
    }
}

/// What is checked of a value of a type that comes in from the host, in the
/// order of its registers. `check_host`: that its numbers are of their types
/// too.
pub fn from_host(types: &Types, ty: TyId, check_host: bool) -> Vec<Check> {
    Edge { types, out: false, check_host, made: HashMap::new() }.value(ty, 0)
}

/// What is checked of a value of a type that goes out to the host, in the
/// order of its registers: that each address of an extern struct, or of
/// arrays of them, is a multiple of the struct's alignment. A none is 0,
/// which is one of every alignment, and an empty slice points to none.
pub fn to_host(types: &Types, ty: TyId) -> Vec<Check> {
    Edge { types, out: true, check_host: false, made: HashMap::new() }.value(ty, 0)
}

struct Edge<'a> {
    types: &'a Types,
    /// Whether the value goes out to the host
    out: bool,
    check_host: bool,
    /// What the variants of an enum hold whose tag is in this register.
    /// Several variants of the enum around it may hold it there, and each
    /// depth of enums would double what is made.
    made: HashMap<(u32, TyId), Rc<Vec<Vec<Check>>>>,
}

impl Edge<'_> {
    fn value(&mut self, ty: TyId, mut at: u32) -> Vec<Check> {
        let mut out = Vec::new();
        for (_, part) in self.types.leaves(ty) {
            self.part(part, at, &mut out);
            at += self.types.count(part) as u32;
        }
        out
    }

    /// A part that is no struct and no array: a number, an address, a
    /// slice, an enum.
    fn part(&mut self, ty: TyId, at: u32, out: &mut Vec<Check>) {
        let types = self.types;
        if let Some(variants) = types.variants(ty) {
            self.refuse(out, vec![Wrong::NoVariant { tag: at, variants: variants.len() as u32 }]);
            let each = match self.made.get(&(at, types.bare(ty))) {
                Some(made) => made.clone(),
                None => {
                    let held = variants.iter().map(|variant| variant.payload.map_or(Vec::new(), |held| self.value(held, at + 1)));
                    let each = Rc::new(held.collect::<Vec<_>>());
                    self.made.insert((at, types.bare(ty)), each.clone());
                    each
                }
            };
            if each.iter().any(|checks| !checks.is_empty()) {
                out.push(Check::Holds { tag: at, known: self.check_host, each });
            }
            return;
        }
        if self.out {
            return self.aligned(ty, at, out);
        }
        // (an address says that it is none, or that something lies there)
        let (null, outside) = match *types.held(ty) {
            TyKind::Pointer { to, .. } => (Wrong::Null(at), Some(Wrong::PastEnd { address: at, bytes: types.size(to).number() })),
            TyKind::Many { .. } | TyKind::Terminated { .. } => (Wrong::Null(at), None),
            TyKind::Slice { of, .. } => {
                (Wrong::NullWithElements(at), Some(Wrong::ElementsPastEnd { address: at, each: types.size(of).number() }))
            }
            _ => return self.refuse(out, self.number(ty, at).into_iter().collect()),
        };
        if types.present(ty).is_none() {
            return self.refuse(out, std::iter::once(null).chain(outside).collect());
        }
        let mut there = Vec::new();
        self.refuse(&mut there, outside.into_iter().collect());
        if !there.is_empty() {
            out.push(Check::There(at, there));
        }
    }

    /// The check of an address of extern structs, where C counts on it.
    fn aligned(&self, ty: TyId, at: u32, out: &mut Vec<Check>) {
        let types = self.types;
        let (mut of, length) = match *types.held(ty) {
            TyKind::Pointer { to, .. } => (to, None),
            TyKind::Many { to: of, .. } | TyKind::Terminated { elem: of } => (of, None),
            TyKind::Slice { of, .. } => (of, Some(at + 1)),
            _ => return,
        };
        while let TyKind::Array { elem, .. } = *types.kind(of) {
            of = elem;
        }
        let align = types.align(of) as u32;
        if align == 1 || !matches!(types.kind(of), TyKind::Tuple(fields) if fields.aligned) {
            return;
        }
        let check = Check::Refused(vec![Wrong::Misaligned { address: at, align }]);
        out.push(match length {
            Some(length) => Check::There(length, vec![check]),
            None => check,
        });
    }

    /// What is wrong with a number that is none of its type, where there
    /// are registers that hold no number of it.
    fn number(&self, ty: TyId, at: u32) -> Option<Wrong> {
        if self.types.is_bool(ty) {
            return Some(Wrong::Above { register: at, most: 1, wide: false });
        }
        let (bits, signed) = self.types.int(ty)?;
        if signed {
            return (bits < 32).then_some(Wrong::NotExtended { register: at, bits });
        }
        if let Some(limbs) = self.types.limbs(ty) {
            let most = self.types.bound(ty)?.whole()?.less(Whole::ONE);
            return Some(Wrong::AboveWide { register: at, limbs: limbs as u32, most });
        }
        let all = u64::MAX >> (64 - bits);
        let most = self.types.bound(ty).map_or(all, |bound| bound.number() - 1);
        let wide = bits > 32;
        let held = if wide { u64::MAX } else { u32::MAX.into() };
        (most < held).then_some(Wrong::Above { register: at, most, wide })
    }

    /// One check of what may be wrong, of what is asked in this build.
    fn refuse(&self, out: &mut Vec<Check>, wrong: Vec<Wrong>) {
        let asked: Vec<Wrong> = wrong.into_iter().filter(|wrong| self.check_host || !wrong.of_number()).collect();
        if !asked.is_empty() {
            out.push(Check::Refused(asked));
        }
    }
}
