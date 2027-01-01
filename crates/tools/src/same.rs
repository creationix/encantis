//! Whether two programs compile to one module, but for the order of what it
//! holds and for where its data lies: the same functions, globals, exports
//! and data, each constant the same number or the address of the same data.
//!
//! What is an address is not guessed. The program is compiled again with its
//! data moved on: a number of its code that is another then is worked out
//! from an address, and every other number is the program's own. What lies at
//! an address is known from the layout, and what is compared of it is the
//! bytes that the module has there.

use std::collections::{BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};

use encantis_core::data::lay_out;
use encantis_core::diag::Severity;
use encantis_core::load::Sources;
use encantis_core::lower::{lower, Build};
use encantis_core::sema::hir::{DataId, Datum, Lay, Program};
use encantis_core::sema::{check, Options};
use encantis_core::wasm::{wat, Data, Module};

/// A module, and what each number in it is.
struct Known {
    forms: Vec<Form>,
    data: Vec<Block>,
}

/// A function, a global, an export or the memory as the text writes it, its
/// addresses taken out.
struct Form {
    text: String,
    addresses: Vec<u64>,
}

/// A literal where it lies.
struct Block {
    from: u64,
    size: u64,
    /// What it is: its text, its name and the bytes that the module has
    /// there, an address among them by what lies at it
    is: u64,
    shown: String,
}

/// How far two modules are the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Same {
    /// The addresses that are others in the two
    pub moved: usize,
    /// The numbers that were worked out from an address and are none: that
    /// they are right is not known
    pub worked: usize,
    /// The modules were the same only with the data of both so far on that
    /// every address takes as many bytes in the code. (An address that is
    /// needed twice is kept in a local where it takes more than one.)
    pub far: bool,
}

/// Holds the module of a program that is right to another's.
pub fn same(one: &Sources, other: &Sources, tests: bool) -> Result<Same, String> {
    let held = |from: usize| known(one, tests, from)?.same_as(&known(other, tests, from)?);
    held(0).or_else(|why| match held(FAR) {
        Ok(same) => Ok(Same { far: true, ..same }),
        Err(_) => Err(why),
    })
}

/// From here on an address takes 3 bytes, up to 1 MiB.
const FAR: usize = 8192;

/// Compiles a program that is right, and finds what is an address in it.
/// `on`: how far its data is moved on first.
fn known(sources: &Sources, tests: bool, on: usize) -> Result<Known, String> {
    let mut program = {
        let checked = check(sources, &Options { tests, tested: &[] });
        if let Some(said) = checked.diagnostics.iter().find(|said| said.severity != Severity::Warning) {
            return Err(said.message.clone());
        }
        checked.program
    };
    if on > 0 {
        move_on(&mut program, on);
    }
    let build = Build { tests, proofs: false, check_host: false, as_released: false };
    let first = |errors: Vec<encantis_core::diag::Diagnostic>| errors[0].message.clone();
    let module = lower(&program, &build).map_err(first)?;
    let layout = lay_out(&program, tests).map_err(first)?;
    let mut blocks = Blocks { program: &program, addresses: &layout.addresses, segments: &module.data, known: HashMap::new() };
    let mut data = Vec::new();
    for (i, datum) in program.data.iter().enumerate().filter(|(i, _)| layout.addresses[*i] != 0) {
        let from = layout.addresses[i] as u64;
        let text = datum.span.text(&sources.text);
        let is = blocks.what_is(DataId(i as u32), from, &sources.text)?;
        data.push(Block { from, size: datum.bytes.size(), is, shown: text.chars().take(60).collect() });
    }
    let forms = if data.is_empty() { forms(&module, &module)? } else { forms_moved(&module, &mut program, &build)? };
    Ok(Known { forms, data })
}

/// Moves the data of a program on, by a block of our own that is laid out
/// first.
fn move_on(program: &mut Program, size: usize) {
    let Some(like) = program.data.first().cloned() else { return };
    for datum in &mut program.data {
        datum.order += 1;
    }
    let (bytes, name) = (Lay::Bytes(vec![1; size]), Some("moved".to_string()));
    program.data.push(Datum { bytes, align: 8, own: true, first: true, late: false, at: None, name, order: 0, ..like });
}

/// The forms of a module, its addresses found by moving its data on.
fn forms_moved(module: &Module, program: &mut Program, build: &Build) -> Result<Vec<Form>, String> {
    let mut why = String::new();
    // (the code may be other code where an address takes more bytes, so it
    // is moved by little at first)
    for size in [16, 8, 24, 40, 64, 128, 1024, 8192] {
        move_on(program, size);
        let moved = lower(program, build).map_err(|errors| errors[0].message.clone());
        match moved.and_then(|moved| forms(module, &moved)) {
            Ok(forms) => return Ok(forms),
            Err(other) => why = other,
        }
        program.data.pop();
    }
    Err(format!("what is an address is not known, as {why}"))
}

struct Blocks<'a> {
    program: &'a Program,
    addresses: &'a [u32],
    segments: &'a [Data],
    known: HashMap<(u32, u64), Option<u64>>,
}

impl Blocks<'_> {
    /// What lies at a place, as a number that is the same for what is the
    /// same: `id` is the literal that is said to lie there.
    fn what_is(&mut self, id: DataId, from: u64, source: &str) -> Result<u64, String> {
        match self.known.get(&(id.0, from)) {
            Some(Some(is)) => return Ok(*is),
            // (two that hold each other's address)
            Some(None) => return Ok(0),
            None => {}
        }
        self.known.insert((id.0, from), None);
        let datum = &self.program.data[id.0 as usize];
        let size = datum.bytes.size();
        let mut is = DefaultHasher::new();
        (datum.span.text(source), &datum.name, datum.own, size).hash(&mut is);
        let mut named = Vec::new();
        addresses_in(&datum.bytes, 0, &mut named);
        let mut bytes = self.bytes(from, size);
        for (at, named) in named {
            let (word, rest): (Vec<_>, Vec<_>) = bytes.into_iter().partition(|(i, _)| (at..at + named.size()).contains(i));
            bytes = rest;
            let number = word.iter().rev().fold(0u64, |number, (i, byte)| number | (*byte as u64) << (8 * (i - at).min(7)));
            match named {
                Named::Worked(_) => (at, "worked out").hash(&mut is),
                Named::Address(of, more) | Named::Copy(of, more) => {
                    let there = number.wrapping_sub(more as u64);
                    if matches!(named, Named::Address(..)) && there != self.addresses[of.0 as usize] as u64 {
                        return Err(format!("the data at {from} has {number} at {at}, which is not where the literal lies"));
                    }
                    (at, more, self.what_is(of, there, source)?).hash(&mut is);
                }
            }
        }
        bytes.hash(&mut is);
        let is = is.finish();
        self.known.insert((id.0, from), Some(is));
        Ok(is)
    }

    /// The bytes of the module from a place on that are not 0, each with how
    /// far on it is.
    fn bytes(&self, from: u64, size: u64) -> Vec<(u64, u8)> {
        let first = self.segments.partition_point(|segment| segment.offset as u64 + segment.bytes.len() as u64 <= from);
        let there = self.segments[first..].iter().take_while(|segment| (segment.offset as u64) < from + size);
        let all = there.flat_map(|segment| (segment.offset as u64..).zip(segment.bytes.iter().copied()));
        all.filter(|(at, byte)| (from..from + size).contains(at) && *byte != 0).map(|(at, byte)| (at - from, byte)).collect()
    }
}

/// An address that a literal holds.
#[derive(Clone, Copy)]
enum Named {
    Address(DataId, u32),
    Copy(DataId, u32),
    Worked(u64),
}

impl Named {
    fn size(self) -> u64 {
        match self {
            Named::Worked(size) => size,
            _ => 4,
        }
    }
}

/// The addresses that bytes hold, each with its place among them.
fn addresses_in(bytes: &Lay, at: u64, out: &mut Vec<(u64, Named)>) {
    match bytes {
        Lay::Bytes(_) | Lay::Zeros(_) => {}
        Lay::Seq(parts) => {
            let mut at = at;
            for part in parts {
                addresses_in(part, at, out);
                at += part.size();
            }
        }
        Lay::Repeat(of, n) => {
            let mut one = Vec::new();
            addresses_in(of, 0, &mut one);
            if !one.is_empty() {
                out.extend((0..*n).flat_map(|i| one.iter().map(move |&(there, named)| (at + i * of.size() + there, named))));
            }
        }
        Lay::Address(id, more) => out.push((at, Named::Address(*id, *more))),
        Lay::Copy(id, more) => out.push((at, Named::Copy(*id, *more))),
        Lay::Worked(_, size) => out.push((at, Named::Worked(*size))),
    }
}

/// The words of a text, each where it is.
fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let is_in = |c: char| !c.is_whitespace() && c != '(' && c != ')';
    text.split(move |c: char| !is_in(c)).filter(|word| !word.is_empty()).map(|word| (word.as_ptr() as usize - text.as_ptr() as usize, word))
}

/// The forms of a module, by the names that they have in a program of one
/// file, with no data. `moved`: the module with its data moved on.
fn forms(module: &Module, moved: &Module) -> Result<Vec<Form>, String> {
    let text = |module: &Module| -> Vec<String> {
        let mut text = wat::print(module).replace("~main.ents:", "~:").replace("@main", "");
        for file in ["lib", "mid"] {
            text = text.replace(&format!("{file}$"), "").replace(&format!("@{file}"), "").replace(&format!("~{file}.ents:"), "~:");
        }
        let mut forms: Vec<String> = Vec::new();
        for line in text.lines().skip(1).filter(|line| *line != ")" && !line.starts_with("  (data ")) {
            match forms.last_mut() {
                Some(form) if !line.starts_with("  (") => {
                    form.push('\n');
                    form.push_str(line);
                }
                _ => forms.push(line.to_string()),
            }
        }
        forms
    };
    let (plain, moved) = (text(module), text(moved));
    if plain.len() != moved.len() {
        return Err("with its data moved on it has other functions".to_string());
    }
    let sites = module.report.sites.len() as i64;
    plain.iter().zip(&moved).map(|(plain, moved)| form(plain, moved, sites)).collect()
}

/// `sites`: how many places a test build checks, which it gives the numbers
/// -1, -2 and so on. A build without tests has none.
fn form(plain: &str, moved: &str, sites: i64) -> Result<Form, String> {
    let (here, there): (Vec<_>, Vec<_>) = (words(plain).collect(), words(moved).collect());
    let mut text = String::new();
    let mut addresses = Vec::new();
    let mut from = 0;
    let other = || format!("with its data moved on the code is other code:\n{plain}\n{moved}");
    if here.len() != there.len() {
        return Err(other());
    }
    for (i, (&(at, word), &(_, word_there))) in here.iter().zip(&there).enumerate() {
        // (where an assert is written is of the source, and the number of a
        // place that is checked is one of their order)
        let is_site = word.parse().is_ok_and(|number: i64| (-sites..0).contains(&number));
        let is_place = i > 1 && here[i - 1].1 == "i32.const" && (is_site || here[i - 2].1 == "$__assert_fail");
        if word == word_there && !is_place {
            continue;
        }
        let number = word.strip_prefix("offset=").unwrap_or(word);
        text.push_str(&plain[from..at]);
        from = at + word.len();
        if is_place {
            text.push_str("place");
            continue;
        }
        if number.len() == word.len() && !(i > 0 && here[i - 1].1.ends_with(".const")) {
            return Err(other());
        }
        text.push_str(if number.len() == word.len() { "@" } else { "offset=@" });
        // (an address in an i32 is written with its sign)
        addresses.push(number.parse::<i64>().map_or(0, |number| if number < 0 { number as u32 as u64 } else { number as u64 }));
    }
    text.push_str(&plain[from..]);
    Ok(Form { text: crate::split::without_offsets(&text), addresses })
}

impl Known {
    /// What may lie at an address: each literal that is there, and how far
    /// into it. (One may lie in another, which has its bytes.)
    fn at(&self, address: u64) -> Vec<(u64, u64)> {
        let there = self.data.iter().filter(|block| (block.from..=block.from + block.size).contains(&address));
        there.map(|block| (block.is, address - block.from)).collect()
    }

    /// Holds this module to another: what they have, and then each address
    /// in the one to the one that is there in the other.
    fn same_as(&self, other: &Known) -> Result<Same, String> {
        let has = |known: &Known| known.data.iter().map(|block| block.is).collect::<BTreeSet<_>>();
        let (here, there) = (has(self), has(other));
        let alone = |known: &Known, other: &BTreeSet<u64>| -> Vec<String> {
            known.data.iter().filter(|block| !other.contains(&block.is)).map(|block| format!("{} at {}", block.shown, block.from)).collect()
        };
        if here != there {
            return Err(format!("the data differs\n  {:?}\n  {:?}", alone(self, &there), alone(other, &here)));
        }
        let mut same = Same::default();
        for (known, other, count) in [(self, other, true), (other, self, false)] {
            let mut by_text: HashMap<&str, Vec<&Form>> = HashMap::new();
            for form in &other.forms {
                by_text.entry(&form.text).or_default().push(form);
            }
            for form in &known.forms {
                let Some(like) = by_text.get(form.text.as_str()) else {
                    return Err(format!("one alone has\n{}\n{:?}", form.text, form.addresses));
                };
                let found =
                    like.iter().filter_map(|like| known.same_addresses(form, like, other)).min_by_key(|same| (same.worked, same.moved));
                let Some(found) = found else {
                    let others: Vec<_> = like.iter().map(|like| &like.addresses).collect();
                    return Err(format!("an address is another's\n{}\n{:?}\n{others:?}", form.text, form.addresses));
                };
                if count {
                    same.moved += found.moved;
                    same.worked += found.worked;
                }
            }
        }
        Ok(same)
    }

    fn same_addresses(&self, form: &Form, like: &Form, other: &Known) -> Option<Same> {
        let mut same = Same::default();
        for (&here, &there) in form.addresses.iter().zip(&like.addresses) {
            let (found, found_there) = (self.at(here), other.at(there));
            if found.is_empty() && found_there.is_empty() {
                same.worked += 1;
            } else if !found.iter().any(|of| found_there.contains(of)) {
                return None;
            }
            same.moved += usize::from(here != there);
        }
        Some(same)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(one: &str, other: &str) -> Result<Same, String> {
        let sources = |text: &str| Sources::of("main.ents", text).unwrap();
        same(&sources(one), &sources(other), false)
    }

    const TWO: &str = "data a = [1:u32, 2]\ndata b = [3:u32, 4]\n";

    #[test]
    fn what_is_no_address_is_the_same_number() {
        let of = |n: u32| format!("export func f() -> u32 => {n}");
        assert_eq!(held(&of(10), &of(10)), Ok(Same::default()));
        assert!(held(&of(10), &of(11)).is_err());
        // (beside data too, and where the number is the place of some)
        let of = |n: u32| format!("{TWO}export func f() -> u32 => {n} + a[0] + b[0]");
        assert!(held(&of(10), &of(11)).is_err());
        assert!(held(&of(8), &of(16)).is_err());
    }

    #[test]
    fn an_address_is_that_of_the_same_data() {
        let of = |data: &str, name: &str| format!("{data}export func f() -> u32 => {name}[1] + b[0]");
        let other = "data b = [3:u32, 4]\ndata a = [1:u32, 2]\n";
        assert!(held(&of(TWO, "a"), &of(other, "a")).is_ok_and(|same| same.moved > 0 && same.worked == 0));
        assert!(held(&of(TWO, "a"), &of(TWO, "b")).is_err());
        let field = |i: u32| format!("{TWO}export func f() -> u32 => a[{i}] + b[0]");
        assert!(held(&field(0), &field(1)).is_err());
    }

    #[test]
    fn data_has_the_same_contents() {
        let of = |n: u32| format!("data a = [1:u32, {n}]\nexport func f() -> u32 => a[0]");
        assert!(held(&of(2), &of(2)).is_ok());
        assert!(held(&of(2), &of(3)).is_err());
        // (an address among them is what lies at it)
        let of = |order: &str, to: &str| format!("{order}data c: []*u32 = [&{to}[1]]\nexport func f() -> u32 => c[0].* + a[0] + b[0]");
        let other = "data b = [3:u32, 4]\ndata a = [1:u32, 2]\n";
        assert!(held(&of(TWO, "a"), &of(other, "a")).is_ok());
        assert!(held(&of(TWO, "a"), &of(TWO, "b")).is_err());
    }
}
