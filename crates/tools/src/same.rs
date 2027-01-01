//! Whether two programs compile to one module, but for the order of what it
//! holds and for where its data lies: the same functions, globals, exports
//! and data, each constant the same number or the address of the same data.
//!
//! What is an address is not guessed. The program is compiled again with its
//! data moved on, each literal further than the one before it: a number of its
//! code that is another then is worked out from an address, and every other
//! number is the program's own. How far on it is then is how far its literal
//! is, so the end of one is not taken for the start of the next. What is
//! compared of a literal is the bytes that the module has there.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use encantis_core::data::lay_out;
use encantis_core::diag::{Diagnostic, Severity};
use encantis_core::load::Sources;
use encantis_core::lower::{lower, Build, ASSERT_FAIL};
use encantis_core::sema::hir::{DataId, Datum, Lay, Program};
use encantis_core::sema::worked::Worked;
use encantis_core::sema::{check, Options};
use encantis_core::span::Span;
use encantis_core::wasm::{wat, Data, Imported, Instr, Module};

/// A module, and what each number in it is.
struct Known {
    forms: Vec<Form>,
    data: Vec<Block>,
    /// Each literal was moved by another amount, so an address is known to be
    /// of one of them. Where the code is other code then, all were moved by
    /// the same, and an address at the end of one may be the next one's.
    apart: bool,
}

/// A function, a global, an export or the memory as the text writes it, its
/// addresses taken out.
struct Form {
    text: String,
    addresses: Vec<Address>,
}

/// An address as it is in the code, and with the data moved on.
#[derive(Clone, Copy, Debug)]
struct Address {
    here: u64,
    moved: u64,
}

/// A literal where it lies, and where it does moved on.
struct Block {
    from: u64,
    moved: u64,
    size: u64,
    /// What it is: its text, its name and the bytes that the module has
    /// there, an address among them by what lies at it
    is: u64,
    /// It is written when the program runs, so two of them are two
    own: bool,
    /// The literals whose addresses it holds, by where they are among the
    /// module's, and how far on each address is
    holds: Vec<(u64, usize)>,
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
    /// Of an address at the end of a literal it is not known whether it is the
    /// next one's
    pub close: bool,
}

/// Holds the module of a program that is right to another's.
pub fn same(one: &Sources, other: &Sources, tests: bool) -> Result<Same, String> {
    let held = |from: usize| known(one, tests, from)?.same_as(&known(other, tests, from)?);
    match held(0) {
        Ok(same) if !same.close => Ok(same),
        // (the code is the same, and far on each address takes as many bytes)
        Ok(same) => held(FAR).map(|far| Same { worked: far.worked, close: far.close, ..same }),
        Err(why) => held(FAR).map(|same| Same { far: true, ..same }).map_err(|_| why),
    }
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
    let pages = program.memory.as_ref().map(|memory| memory.pages);
    if on > 0 {
        move_on(&mut program, on, false);
    }
    let build = Build { tests, proofs: false, check_host: false, as_released: false };
    let mut module = lower(&program, &build).map_err(first)?;
    name_places(&mut module, &sources.text);
    if let (Some(memory), Some(pages), true) = (&mut module.memory, pages, on > 0) {
        memory.pages = pages;
    }
    let layout = lay_out(&program, tests).map_err(first)?;
    let mut blocks = Blocks { program: &program, addresses: &layout.addresses, segments: &module.data, known: HashMap::new() };
    let mut data = Vec::new();
    let laid = |(i, _): &(usize, &Datum)| layout.addresses[*i] != 0;
    let place: HashMap<usize, usize> = program.data.iter().enumerate().filter(laid).enumerate().map(|(n, (i, _))| (i, n)).collect();
    for (i, datum) in program.data.iter().enumerate().filter(laid) {
        let from = layout.addresses[i] as u64;
        let text = datum.span.text(&sources.text);
        let is = blocks.what_is(DataId(i as u32), from, &sources.text)?;
        let shown = text.chars().take(60).collect();
        let mut named = Vec::new();
        addresses_in(&datum.bytes, 0, &mut named);
        let to = |(at, named): (u64, Named)| named.ids().into_iter().map(move |id| (at, id.0 as usize));
        let holds = named.into_iter().flat_map(to).filter_map(|(at, id)| Some((at, *place.get(&id)?))).collect();
        data.push((i, Block { from, moved: from, size: datum.bytes.size(), is, own: datum.own, holds, shown }));
    }
    if data.is_empty() {
        return Ok(Known { forms: forms(&module, &module)?, data: Vec::new(), apart: true });
    }
    let (forms, addresses, apart) = forms_moved(&module, &mut program, &build, &sources.text)?;
    let moved = |(i, block): (usize, Block)| Block { moved: addresses[i] as u64, ..block };
    Ok(Known { forms, data: data.into_iter().map(moved).collect(), apart })
}

fn first(errors: Vec<Diagnostic>) -> String {
    errors[0].message.clone()
}

/// Moves the data of a program on, by a block of our own that is laid out
/// first, and with `apart` by more behind each literal. The memory has room
/// for it.
fn move_on(program: &mut Program, size: usize, apart: bool) {
    let Some(like) = program.data.first().cloned() else { return };
    for (i, datum) in program.data.iter_mut().enumerate() {
        datum.order += 1;
        // (what `@` places stays where it is, and no bytes have no place)
        if !apart || datum.at.is_some() || datum.bytes.size() == 0 {
            continue;
        }
        // (constant data is found in other data that has its bytes: with
        // bytes behind it that no other has, it lies by itself)
        let alone = !datum.own && datum.bytes.size() <= 65536;
        let behind = if alone { Lay::Bytes([(i as u32).to_le_bytes(), *b"next"].concat()) } else { Lay::Zeros(8) };
        datum.bytes = Lay::Seq(vec![std::mem::replace(&mut datum.bytes, Lay::Zeros(0)), behind]);
    }
    let (bytes, name) = (Lay::Bytes(vec![1; size]), Some("moved".to_string()));
    // (no literal of the program is its text)
    let span = Span::new(0, 0);
    program.data.push(Datum { bytes, align: 8, own: true, first: true, late: false, at: None, name, order: 0, span, ..like });
    if let Some(memory) = &mut program.memory {
        memory.pages = 65536;
    }
}

/// The forms of a module, its addresses found by moving its data on, with
/// where each literal is then, and whether each was moved by another amount.
fn forms_moved(module: &Module, program: &mut Program, build: &Build, source: &str) -> Result<(Vec<Form>, Vec<u32>, bool), String> {
    let data = program.data.clone();
    let mut why = String::new();
    for apart in [true, false] {
        // (the code may be other code where an address takes more bytes, so
        // it is moved by little at first)
        for size in [16, 8, 24, 40, 64, 128, 1024, 8192] {
            program.data = data.clone();
            move_on(program, size, apart);
            let moved = || -> Result<_, String> {
                let mut moved = lower(program, build).map_err(first)?;
                name_places(&mut moved, source);
                Ok((forms(module, &moved)?, lay_out(program, build.tests).map_err(first)?.addresses))
            };
            match moved() {
                Ok((forms, addresses)) => return Ok((forms, addresses, apart)),
                Err(other) => why = other,
            }
        }
    }
    Err(format!("what is an address is not known, as {why}"))
}

/// Puts what stands at a place in the place's stead, in each call that is
/// given one: what says where a test build fails, and what tests a cast. (A
/// place is an offset in the source, or the number of one that is checked.)
fn name_places(module: &mut Module, source: &str) {
    let imported = module.imports.iter().filter_map(|import| match &import.what {
        Imported::Func { name, .. } => Some((name.as_str(), import.module == "test")),
        Imported::Global { .. } => None,
    });
    let named = imported.chain(module.funcs.iter().map(|func| (func.name.as_str(), true)));
    let is_given = |(name, ours): (&str, bool)| ours && (name == ASSERT_FAIL || name.starts_with("__cast_"));
    let given: Vec<bool> = named.map(is_given).collect();
    let sites = &module.report.sites;
    let what_is = |place: i32| {
        let site = if place < 0 { sites.get(!place as usize) } else { None };
        let (offset, fault) = (site.map_or(place as usize, |site| site.offset as usize), site.map(|site| format!("{:?}", site.fault)));
        let line = source.get(offset..).unwrap_or_default().lines().next();
        let mut is = DefaultHasher::new();
        (line, fault).hash(&mut is);
        is.finish() as i32
    };
    for instr in module.funcs.iter_mut().flat_map(|func| &mut func.body) {
        instr.walk_mut(&mut |instr| {
            if let Instr::Call(n, args) = instr {
                if let (true, Some(Instr::I32Const(place))) = (given[*n as usize], args.last_mut()) {
                    *place = what_is(*place);
                }
            }
        });
    }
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
        (datum.span.text(source), &datum.name, datum.own, datum.at.map(|(place, _)| place), size).hash(&mut is);
        let mut named = Vec::new();
        addresses_in(&datum.bytes, 0, &mut named);
        // (both are in the order that they lie in)
        let mut bytes = self.bytes(from, size).into_iter().peekable();
        for (at, named) in named {
            while let Some(byte) = bytes.next_if(|(i, _)| *i < at) {
                byte.hash(&mut is);
            }
            let mut there = vec![0; named.size() as usize];
            while let Some((i, byte)) = bytes.next_if(|(i, _)| *i < at + named.size()) {
                there[(i - at) as usize] = byte;
            }
            match named {
                // (how it is worked out, and what lies at each address in it)
                Named::Worked(of, size) => {
                    if of.number(&|data| self.addresses[data.0 as usize]).bytes(size as usize) != there {
                        return Err(format!("the data at {from} has {there:?} at {at}, which is not what is worked out"));
                    }
                    let how = format!("{of:?}");
                    let mut parts = how.split("DataId(");
                    (at, parts.next()).hash(&mut is);
                    let mut ids = Vec::new();
                    of.named(&mut ids);
                    for (part, id) in parts.zip(ids) {
                        (part.split_once(')').map(|(_, rest)| rest), self.what_is(id, self.addresses[id.0 as usize] as u64, source)?)
                            .hash(&mut is);
                    }
                }
                Named::Address(of, more) | Named::Copy(of, more) => {
                    let number = there.iter().rev().fold(0, |number, byte| number << 8 | *byte as u64);
                    let there = number.wrapping_sub(more as u64);
                    if matches!(named, Named::Address(..)) && there != self.addresses[of.0 as usize] as u64 {
                        return Err(format!("the data at {from} has {number} at {at}, which is not where the literal lies"));
                    }
                    (at, more, self.what_is(of, there, source)?).hash(&mut is);
                }
            }
        }
        bytes.for_each(|byte| byte.hash(&mut is));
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

/// An address that a literal holds, or a number that is worked out from some.
#[derive(Clone, Copy)]
enum Named<'a> {
    Address(DataId, u32),
    Copy(DataId, u32),
    Worked(&'a Worked, u64),
}

impl Named<'_> {
    fn size(self) -> u64 {
        match self {
            Named::Worked(_, size) => size,
            _ => 4,
        }
    }

    /// The literals whose addresses are in it.
    fn ids(self) -> Vec<DataId> {
        let mut ids = Vec::new();
        match self {
            Named::Address(id, _) | Named::Copy(id, _) => ids.push(id),
            Named::Worked(of, _) => of.named(&mut ids),
        }
        ids
    }
}

/// The addresses that bytes hold, each with its place among them.
fn addresses_in<'a>(bytes: &'a Lay, at: u64, out: &mut Vec<(u64, Named<'a>)>) {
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
        Lay::Worked(of, size) => out.push((at, Named::Worked(of, *size))),
    }
}

/// The words of a text, each where it is.
fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let is_in = |c: char| !c.is_whitespace() && c != '(' && c != ')';
    text.split(move |c: char| !is_in(c)).filter(|word| !word.is_empty()).map(|word| (word.as_ptr() as usize - text.as_ptr() as usize, word))
}

/// A text with each part of it that is in no quotes as `change` gives it.
pub(crate) fn unquoted(text: &str, mut change: impl FnMut(&str) -> String) -> String {
    let (mut out, mut from, mut quoted, mut escaped) = (String::new(), 0, false, false);
    for (at, c) in text.char_indices() {
        if c == '"' && !escaped {
            let part = &text[from..at];
            out += &if quoted { part.to_string() } else { change(part) };
            (from, quoted) = (at, !quoted);
        }
        escaped = quoted && c == '\\' && !escaped;
    }
    out + &change(&text[from..])
}

/// The forms of a module, by the names that they have in a program of one
/// file, with no data. `moved`: the module with its data moved on. (It may
/// need more memory: how much the program has is in its own module.)
fn forms(module: &Module, moved: &Module) -> Result<Vec<Form>, String> {
    let text = |module: &Module| -> Vec<String> {
        let text = unquoted(&wat::print(module), |names| {
            let mut names = names.replace("~main.ents:", "~:").replace("@main", "");
            for file in ["lib", "mid"] {
                names = names.replace(&format!("{file}$"), "").replace(&format!("@{file}"), "").replace(&format!("~{file}.ents:"), "~:");
            }
            names
        });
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
    let of_memory = |form: &str| form.starts_with("  (memory ");
    let pairs = plain.iter().zip(&moved);
    pairs.map(|(plain, moved)| form(plain, if of_memory(plain) && of_memory(moved) { plain } else { moved })).collect()
}

fn form(plain: &str, moved: &str) -> Result<Form, String> {
    let (here, there): (Vec<_>, Vec<_>) = (words(plain).collect(), words(moved).collect());
    let mut text = String::new();
    let mut addresses = Vec::new();
    let mut from = 0;
    let other = || format!("with its data moved on the code is other code:\n{plain}\n{moved}");
    if here.len() != there.len() {
        return Err(other());
    }
    for (i, (&(at, word), &(_, word_there))) in here.iter().zip(&there).enumerate() {
        if word == word_there {
            continue;
        }
        let is_offset = word.starts_with("offset=");
        if !is_offset && !(i > 0 && here[i - 1].1.ends_with(".const")) {
            return Err(other());
        }
        text.push_str(&plain[from..at]);
        from = at + word.len();
        text.push_str(if is_offset { "offset=@" } else { "@" });
        // (an address in an i32 is written with its sign)
        let number = |word: &str| word.strip_prefix("offset=").unwrap_or(word).parse::<i64>().ok();
        let number = |word: &str| number(word).map(|number| if number < 0 { number as u32 as u64 } else { number as u64 });
        let (Some(here), Some(moved)) = (number(word), number(word_there)) else { return Err(other()) };
        addresses.push(Address { here, moved });
    }
    text.push_str(&plain[from..]);
    Ok(Form { text: crate::split::without_offsets(&text), addresses })
}

impl Known {
    /// The literal that an address is of, and how far into it: one that was
    /// moved as far. (Several are, where all were moved by the same.)
    fn at(&self, address: Address) -> impl Iterator<Item = (usize, u64)> + '_ {
        let moved = move |block: &Block| block.moved.wrapping_sub(block.from) == address.moved.wrapping_sub(address.here);
        let there = move |block: &Block| moved(block) && (block.from..=block.from + block.size).contains(&address.here);
        self.data.iter().enumerate().filter(move |(_, block)| there(block)).map(move |(i, block)| (i, address.here - block.from))
    }

    /// What each literal is, and of one that is written when the program runs
    /// which of those that are written alike: where the code has its address,
    /// what it holds the address of, and what holds its own.
    fn told_apart(&self) -> Vec<u64> {
        let mut is: Vec<u64> = self.data.iter().map(|block| block.is).collect();
        let of = |what: &dyn Fn(&mut DefaultHasher)| {
            let mut is = DefaultHasher::new();
            what(&mut is);
            is.finish()
        };
        // (the same function may be there twice, and so may constant data)
        let mut uses = vec![BTreeSet::new(); is.len()];
        for form in &self.forms {
            for (i, &address) in form.addresses.iter().enumerate() {
                for (block, on) in self.at(address) {
                    uses[block].insert(of(&|hash| (&form.text, i, on).hash(hash)));
                }
            }
        }
        let mut held = vec![Vec::new(); is.len()];
        for (i, block) in self.data.iter().enumerate() {
            block.holds.iter().for_each(|&(at, to)| held[to].push((at, i)));
        }
        let own = |i: &usize| self.data[*i].own;
        for i in (0..is.len()).filter(own) {
            is[i] = of(&|hash| (is[i], &uses[i]).hash(hash));
        }
        // (one is told by another as soon as that one is)
        let different = |is: &[u64]| is.iter().collect::<HashSet<_>>().len();
        loop {
            let told = |i: usize| {
                let holds: Vec<(u64, u64)> = self.data[i].holds.iter().map(|&(at, to)| (at, is[to])).collect();
                let held: BTreeSet<(u64, u64)> = held[i].iter().filter(|_| own(&i)).map(|&(at, by)| (at, is[by])).collect();
                of(&|hash| (is[i], &holds, &held).hash(hash))
            };
            let next: Vec<u64> = (0..is.len()).map(told).collect();
            if different(&next) == different(&is) {
                return is;
            }
            is = next;
        }
    }

    /// Holds this module to another: what they have, and then each address
    /// in the one to the one that is there in the other.
    fn same_as(&self, other: &Known) -> Result<Same, String> {
        // (how many there are of each that is written: of constant data one
        // may be the other)
        let has = |known: &Known, is: &[u64]| {
            let mut has: BTreeMap<u64, usize> = BTreeMap::new();
            for (block, is) in known.data.iter().zip(is) {
                let of = has.entry(*is).or_default();
                *of = if block.own { *of + 1 } else { 1 };
            }
            has
        };
        let alone = |known: &Known, is: &[u64], other: &BTreeMap<u64, usize>| -> Vec<String> {
            let here = has(known, is);
            let alone = known.data.iter().zip(is).filter(|(_, is)| here.get(is) != other.get(is));
            alone.map(|(block, _)| format!("{} at {}", block.shown, block.from)).collect()
        };
        let plain = |known: &Known| -> Vec<u64> { known.data.iter().map(|block| block.is).collect() };
        let (mut is, mut is_there) = (plain(self), plain(other));
        // (of an address at the end of a literal that was moved as far as the
        // next it is not known which of the two it is of)
        let apart = self.apart && other.apart;
        for told in [false, true] {
            if told && apart {
                (is, is_there) = (self.told_apart(), other.told_apart());
            }
            let (here, there) = (has(self, &is), has(other, &is_there));
            if here != there {
                let what = if told { "the data is used as other data that is written alike" } else { "the data differs" };
                return Err(format!("{what}\n  {:?}\n  {:?}", alone(self, &is, &there), alone(other, &is_there, &here)));
            }
        }
        let mut same = Same { close: !apart, ..Same::default() };
        for (known, other, ids, count) in [(self, other, [&is[..], &is_there], true), (other, self, [&is_there[..], &is], false)] {
            let mut by_text: HashMap<&str, Vec<&Form>> = HashMap::new();
            for form in &other.forms {
                by_text.entry(&form.text).or_default().push(form);
            }
            for form in &known.forms {
                let Some(like) = by_text.get(form.text.as_str()) else {
                    return Err(format!("one alone has\n{}\n{:?}", form.text, form.addresses));
                };
                let found = like.iter().filter_map(|like| known.same_addresses(form, like, other, ids));
                let found = found.min_by_key(|same| (same.worked, same.moved));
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

    /// `ids`: what each literal of the two is.
    fn same_addresses(&self, form: &Form, like: &Form, other: &Known, ids: [&[u64]; 2]) -> Option<Same> {
        let mut same = Same::default();
        for (&here, &there) in form.addresses.iter().zip(&like.addresses) {
            let of = |known: &Known, address: Address, ids: &[u64]| -> Vec<(u64, u64)> {
                known.at(address).map(|(block, on)| (ids[block], on)).collect()
            };
            let (found, found_there) = (of(self, here, ids[0]), of(other, there, ids[1]));
            if found.is_empty() && found_there.is_empty() {
                same.worked += 1;
            } else if !found.iter().any(|of| found_there.contains(of)) {
                return None;
            }
            same.moved += usize::from(here.here != there.here);
        }
        Some(same)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(one: &str, other: &str) -> Result<Same, String> {
        held_with(one, other, false)
    }

    fn held_with(one: &str, other: &str, tests: bool) -> Result<Same, String> {
        let sources = |text: &str| Sources::of("main.ents", text).unwrap();
        same(&sources(one), &sources(other), tests)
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

    /// The end of one literal is where the next begins.
    #[test]
    fn the_start_of_data_is_not_the_end_of_what_is_before_it() {
        let of = |last: &str, name: &str| format!("data a = [1:u32, 2]\n{last}export func f() -> u32 => {name}[0]");
        let (b, c) = ("data b = [3:u32, 4]\n", "data c = [5:u32, 6]\n");
        assert!(held(&of(&format!("{b}{c}"), "b"), &of(&format!("{c}{b}"), "b")).is_ok_and(|same| !same.close));
        assert!(held(&of(&format!("{b}{c}"), "b"), &of(&format!("{c}{b}"), "c")).is_err());
    }

    /// Two literals that are written are two, though they have the same bytes.
    #[test]
    fn data_that_is_written_is_not_shared() {
        let of = |q: &str| format!("export func f(x: u32) -> bool {{\n  let p = &[x, 1]\n  let q = {q}\n  return p[0] == q[1]\n}}");
        assert!(held(&of("&[x, 1]"), &of("&[x, 1]")).is_ok());
        assert!(held(&of("&[x, 1]"), &of("p")).is_err_and(|why| why.contains("the data differs")));
    }

    /// Of two that are written alike each is itself, in all of the module.
    #[test]
    fn data_that_is_written_alike_is_told_apart() {
        let of =
            |last: &str| format!("func f(x: u32) -> u32 {{\n  let p = &[x, 1]\n  let q = &[x, 1]\n  return p[0] + q[0] + {last}[1]\n}}");
        let export = |last: &str| format!("export {}", of(last));
        assert!(held(&export("p"), &export("p")).is_ok());
        assert!(held(&export("p"), &export("q")).is_err_and(|why| why.contains("written alike")));
        // (by another function too, and by what holds the address of each)
        let of = |order: &str, a: &str, b: &str| {
            format!(
                "data c = mut [1:u32, 2]\n{order}export func f(x: u32) -> u32 {{\n  let p = &[x, 1]\n  let q = &[x, 1]\n  \
                 let held = &[{a}, {b}]\n  return p[0] + held[0].*[0] + held[1].*[1] + c[0]\n}}"
            )
        };
        let d = "data d = mut [1:u32, 2]\nexport func g() -> u32 => d[0]\n";
        assert!(held(&of(d, "p", "q"), &of(d, "p", "q")).is_ok());
        assert!(held(&of(d, "p", "q"), &of(d, "q", "p")).is_err());
    }

    /// Where `@` places data is the program's own, also where nothing reads it.
    #[test]
    fn data_lies_where_it_is_placed() {
        let of = |at: u32| format!("memory 1\ndata a @ {at} = mut [1:u32, 2]\nexport func f() -> u32 => 1");
        assert!(held(&of(512), &of(512)).is_ok());
        assert!(held(&of(512), &of(516)).is_err_and(|why| why.contains("the data differs")));
    }

    #[test]
    fn a_place_is_what_stands_there() {
        let of = |more: &str, n: i32| {
            format!("{more}func f(x: u32) -> i32 {{\n  let y = x as u32#9\n  return {n} when y == 1\n  return 3\n}}\ntest \"a\" {{ assert f(1) == 1 }}")
        };
        let more = "func g(x: u32) -> u32 => (x as u32#5) as u32\n";
        let moved = |n: i32| format!("{}\n{more}", of("", n));
        assert!(held_with(&of(more, -1), &moved(-1), true).is_ok());
        // (-1 is a number here, though the first place has it too)
        assert!(held_with(&of(more, -1), &moved(-2), true).is_err());
        // Another cast, and another assert
        let other = moved(-1).replace("as u32#9\n", "as u32#9  // no\n");
        assert!(held_with(&of(more, -1), &other, true).is_err());
        assert!(held_with(&of(more, -1), &moved(-1).replace("assert f(1) == 1", "assert  f(1) == 1"), true).is_err());
    }

    #[test]
    fn many_addresses_are_read_once() {
        let of = |n: u32| format!("data d: *[65536]*u8 = [&{n}; 65536]\nexport func f() -> u8 => d[1].*");
        assert!(held(&of(1), &of(1)).is_ok());
        assert!(held(&of(1), &of(2)).is_err());
    }

    /// A name from outside is the program's own, whatever it looks like.
    #[test]
    fn a_quoted_name_is_held_as_it_is() {
        let of = |name: &str| format!("import {name} (\"n\" global n: u32)\nexport {name} func f() -> u32 => n");
        assert!(held(&of("\"x\""), &of("\"x\"")).is_ok());
        for other in ["\"x@main\"", "\"lib$x\"", "\"x\\\"@lib\""] {
            assert!(held(&of(other), &of(other)).is_ok());
            assert!(held(&of("\"x\""), &of(other)).is_err(), "{other}");
        }
        assert!(held(&of("\"$__part_1_end\""), &of("\"$__part_2_end\"")).is_err());
    }

    /// What lies before the data far on is none of it, whichever literal the
    /// program begins with.
    #[test]
    fn far_on_the_data_may_begin_with_another() {
        let far = |text: &str| known(&Sources::of("main.ents", text).unwrap(), false, FAR).unwrap();
        let of = |data: &str| format!("{data}export func f() -> u32 => a[0] + b[0]");
        let other = "data b = [3:u32, 4]\ndata a = [1:u32, 2]\n";
        assert!(far(&of(TWO)).same_as(&far(&of(other))).is_ok());
    }

    #[test]
    fn a_number_worked_out_in_data_is_held() {
        let of = |order: &str, n: u32, name: &str| {
            format!("{order}data held = [(({name} as u32) * {n}) as u32]\nexport func f() -> u32 => held[0] + a[0] + b[0]")
        };
        let other = "data b = [3:u32, 4]\ndata a = [1:u32, 2]\n";
        assert!(held(&of(TWO, 2, "a"), &of(TWO, 2, "a")).is_ok_and(|same| same.worked == 0));
        assert!(held(&of(TWO, 2, "a"), &of(other, 2, "a")).is_ok());
        assert!(held(&of(TWO, 2, "a"), &of(TWO, 3, "a")).is_err());
        assert!(held(&of(TWO, 2, "a"), &of(TWO, 2, "b")).is_err());
    }

    /// Moved on, its data needs a page more than the program has.
    #[test]
    fn data_may_fill_the_memory() {
        let of = |pages: u32, n: u32| format!("memory {pages}\ndata d = mut [0:u8; 65528]\nexport func f() -> u8 => d[{n}]");
        assert_eq!(held(&of(1, 9), &of(1, 9)), Ok(Same::default()));
        assert!(held(&of(1, 9), &of(1, 8)).is_err());
        assert!(held(&of(1, 9), &of(2, 9)).is_err());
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
