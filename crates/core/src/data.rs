//! Where the data of a checked program lies in memory (reference 9.0): each
//! literal laid out gets its address, and the module its data segments.
//! Lowering reads the addresses; nothing here reads a type.
//!
//! Data is laid out from address 8 up, each entry at a multiple of its
//! alignment. First the terminated arrays, then the rest in the order
//! written, a literal inside another before the one it is in; what tests lay
//! out comes after all of the program's, which lies where it does without
//! them: what they place with `@` on it is refused. Constant bytes are
//! shared: an entry whose bytes already lie in constant data, at a multiple
//! of its alignment, is given that address. An entry is one segment, of its
//! bytes up to the last that is not zero.
//!
//! What a literal takes is counted on its tree of bytes before any of it is
//! written (`Need`): a repeat costs what its one value does, also where
//! each of its copies is a cell of its own, so what is over a limit by
//! itself, or with the other writable data, is never copied out.

use std::collections::{BTreeMap, HashMap};

use crate::diag::Diagnostic;
use crate::sema::hir::{self, DataId, Datum, ExprKind, Lay, Program};
use crate::sema::worked::Worked;
use crate::span::Span;

/// The first address the compiler places data at: address 0 is null.
pub const DATA_START: u64 = 8;
/// What the data of a program can be at most (reference 2.12).
pub const MAX_MEMORY: u64 = 65536 * 65536;
pub const MAX_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_SEGMENTS: u64 = 100_000;

#[derive(Debug, Default)]
pub struct Layout {
    /// The address of each literal laid out, by its id
    pub addresses: Vec<u32>,
    /// In the order of their addresses
    pub segments: Vec<Segment>,
    /// The address just past the last byte of data: 0 where there is none
    pub end: u64,
}

#[derive(Debug)]
pub struct Segment {
    pub offset: u32,
    pub bytes: Vec<u8>,
}

impl Layout {
    /// The pages the data needs: one at least.
    pub fn pages(&self) -> u64 {
        self.end.div_ceil(65536).max(1)
    }
}

/// What a limit says of data of so much memory, bytes in the module and
/// segments, where it is over one.
pub fn over_limit(memory: u64, bytes: u64, segments: u64) -> Option<String> {
    if memory > MAX_MEMORY {
        return Some(format!(
            "the data takes at least {memory} bytes of memory, more than the {MAX_MEMORY} (4 GiB) a wasm memory can hold"
        ));
    }
    if bytes > MAX_BYTES {
        return Some(format!(
            "the module would hold at least {bytes} bytes of data, more than the {MAX_BYTES} (1 GiB) a wasm module can be"
        ));
    }
    if segments > MAX_SEGMENTS {
        return Some(format!("the data is at least {segments} data segments, more than the {MAX_SEGMENTS} a wasm module can have"));
    }
    None
}

fn align_up(at: u64, align: u64) -> u64 {
    at.div_ceil(align) * align
}

// ------------------------------------------------------------------- needs

/// Memory, bytes in the module and segments: what data takes at least.
#[derive(Clone, Copy, Default)]
struct Amount {
    memory: u64,
    bytes: u64,
    segments: u64,
}

impl Amount {
    fn plus(self, other: Amount, times: u64) -> Amount {
        Amount {
            memory: self.memory.saturating_add(other.memory.saturating_mul(times)),
            bytes: self.bytes.saturating_add(other.bytes.saturating_mul(times)),
            segments: self.segments.saturating_add(other.segments.saturating_mul(times)),
        }
    }

    fn over(self) -> Option<String> {
        over_limit(self.memory, self.bytes, self.segments)
    }
}

/// What a literal lays out, itself and behind its addresses. Writable data
/// is its `own`. Constant data is there once where other data has the same
/// bytes: of it, what holds the address of writable data is counted
/// (`tables`), as its bytes are hardly ever other data's.
#[derive(Clone, Copy, Default)]
struct Need {
    own: Amount,
    tables: Amount,
}

impl Need {
    fn plus(self, other: Need, times: u64) -> Need {
        Need { own: self.own.plus(other.own, times), tables: self.tables.plus(other.tables, times) }
    }

    /// The limit it is over, where the writable data alone is over one.
    fn over(self) -> Option<String> {
        self.own.over()?;
        self.own.plus(self.tables, 1).over()
    }
}

/// What a value lays out apart from itself, each of its cells a new one. A
/// repeat is counted, not walked. (Data that has a name is counted where
/// it is declared.)
fn need_of_lay(lay: &Lay, data: &[Datum]) -> Need {
    match lay {
        Lay::Bytes(_) | Lay::Zeros(_) => Need::default(),
        Lay::Seq(parts) => parts.iter().fold(Need::default(), |sum, part| sum.plus(need_of_lay(part, data), 1)),
        Lay::Repeat(_, 0) => Need::default(),
        Lay::Repeat(of, n) => {
            let times = if holds_copy(of) { *n } else { 1 };
            Need::default().plus(need_of_lay(of, data), times)
        }
        Lay::Address(id, _) | Lay::Copy(id, _) => match data.get(id.0 as usize) {
            Some(datum) if datum.name.is_none() => need_of(datum, data),
            _ => Need::default(),
        },
        Lay::Worked(of, _) => {
            let mut named = Vec::new();
            of.named(&mut named);
            named.iter().fold(Need::default(), |sum, id| sum.plus(need_of_lay(&Lay::Address(*id, 0), data), 1))
        }
    }
}

/// What a literal needs, with what its value lays out.
fn need_of(datum: &Datum, data: &[Datum]) -> Need {
    let mut need = need_of_lay(&datum.bytes, data);
    let used = datum.bytes.used();
    let all = Amount { memory: datum.bytes.size(), bytes: used, segments: (used > 0) as u64 };
    if datum.own {
        need.own = need.own.plus(all, 1);
    } else if need.own.memory > 0 {
        need.tables = need.tables.plus(all, 1);
    }
    need
}

/// Whether bytes hold the address of a copy: each time they are written
/// is another.
fn holds_copy(lay: &Lay) -> bool {
    match lay {
        Lay::Copy(..) => true,
        Lay::Seq(parts) => parts.iter().any(holds_copy),
        Lay::Repeat(of, n) => *n > 0 && holds_copy(of),
        Lay::Bytes(_) | Lay::Zeros(_) | Lay::Address(..) | Lay::Worked(..) => false,
    }
}

// ------------------------------------------------------------- shared bytes

/// Constant data laid out so far, and where given bytes are in it.
#[derive(Default)]
struct Shared {
    /// In the order of their addresses
    parts: Vec<Part>,
    /// The longest stretch of data with no gap
    longest: u64,
    /// Where each run of three bytes with one among them that is not zero
    /// begins, in the order of the addresses, by the three bytes as one
    /// number
    threes: HashMap<u32, Vec<u32>, std::hash::BuildHasherDefault<Spread>>,
    /// Where each byte that is not zero is, by the byte
    ones: Vec<Vec<u32>>,
    /// Where three bytes of the last run begin that are not all there yet
    waiting: Vec<u64>,
    /// The last stretch of zeros, inside one run: where it starts and ends
    last_zeros: Option<(u64, u64)>,
    /// For each alignment (1, 2, 4, 8): the stretches of zeros that hold
    /// more than every one before them, with how much, from the first
    /// multiple of the alignment in them. The lowest stretch that holds so
    /// many zeros is one of these.
    roomiest: [Vec<(u64, u64)>; 4],
}

struct Part {
    from: u64,
    end: u64,
    head: Vec<u8>,
    /// Where the data it follows with no gap starts
    run_start: u64,
}

/// How much a stretch of zeros holds from the first multiple of an alignment.
fn room(from: u64, end: u64, align: u64) -> u64 {
    end.saturating_sub(align_up(from, align))
}

impl Shared {
    /// The part an address is in.
    fn part_at(&self, address: u64) -> Option<&Part> {
        let after = self.parts.partition_point(|p| p.from <= address);
        self.parts[..after].last().filter(|p| address < p.end)
    }

    fn byte(&self, address: u64) -> u8 {
        self.part_at(address).and_then(|p| p.head.get((address - p.from) as usize).copied()).unwrap_or(0)
    }

    /// A stretch of zeros, after all before it. One that starts where the
    /// last does is the last, grown.
    fn zeros(&mut self, from: u64, end: u64) {
        let grown = self.last_zeros.is_some_and(|(last, _)| last == from);
        for (k, roomiest) in self.roomiest.iter_mut().enumerate() {
            if grown && roomiest.last().is_some_and(|(last, _)| *last == from) {
                roomiest.pop();
            }
            let room = room(from, end, 1 << k);
            if room > roomiest.last().map_or(0, |(_, most)| *most) {
                roomiest.push((from, room));
            }
        }
        self.last_zeros = Some((from, end));
    }

    /// Data at a higher address than all before it.
    fn add(&mut self, from: u64, size: u64, head: Vec<u8>) {
        if size == 0 {
            return;
        }
        let follows = self.parts.last().is_some_and(|p| p.end == from);
        let run_start = if follows { self.parts.last().map_or(from, |p| p.run_start) } else { from };
        if !follows {
            // (a run that ended has no three bytes for its last places)
            self.waiting.clear();
        }
        let end = from + size;
        // The zeros: after the last byte that is not zero, up to the end.
        // (Those the part before ended with go on.)
        let mut zero_from = match self.last_zeros {
            Some((start, last)) if follows && last == from => start,
            _ => from,
        };
        // Three bytes with one that is not zero among them begin at that
        // byte, or one or two before it, in the run
        let mut last = None;
        for start in std::mem::take(&mut self.waiting) {
            self.three(start, from, end, &head);
            last = Some(start);
        }
        if self.ones.is_empty() {
            self.ones.resize(256, Vec::new());
        }
        for (i, &b) in head.iter().enumerate() {
            let at = from + i as u64;
            if b == 0 {
                continue;
            }
            if at > zero_from {
                self.zeros(zero_from, at);
            }
            zero_from = at + 1;
            if let Ok(at) = u32::try_from(at) {
                self.ones[b as usize].push(at);
            }
            let first = at.saturating_sub(2).max(run_start).max(last.map_or(0, |last| last + 1));
            for start in first..=at {
                self.three(start, from, end, &head);
                last = Some(start);
            }
        }
        if end > zero_from {
            self.zeros(zero_from, end);
        }
        self.longest = self.longest.max(end - run_start);
        self.parts.push(Part { from, end, head, run_start });
    }

    /// Three bytes that begin at an address, some of them in the part
    /// that is added (`from`, `end`, `head`): where they are all there,
    /// the address is one of theirs; else it waits for the next part.
    fn three(&mut self, start: u64, from: u64, end: u64, head: &[u8]) {
        if start + 3 > end {
            self.waiting.push(start);
            return;
        }
        let at = |address: u64| match address.checked_sub(from) {
            Some(i) => head.get(i as usize).copied().unwrap_or(0),
            None => self.byte(address),
        };
        let key = three(at(start), at(start + 1), at(start + 2));
        // (an address past 4 GiB is no data's)
        if let Ok(start) = u32::try_from(start) {
            self.threes.entry(key).or_default().push(start);
        }
    }

    /// The lowest address, a multiple of `align`, where the bytes are with
    /// zeros after them up to `size`, all in one run: mutable data can
    /// change, and so can the gaps it leaves. It is looked for where the
    /// three bytes of it that are in the fewest places are.
    fn find(&self, needle: &[u8], size: u64, align: u64) -> Option<u64> {
        if size > self.longest {
            return None;
        }
        let Some(first) = needle.iter().position(|b| *b != 0) else {
            return self.find_zeros(size, align);
        };
        let at = |i: usize| needle.get(i).copied().unwrap_or(0);
        if size < 3 {
            let places = self.ones.get(needle[first] as usize)?;
            return places
                .iter()
                .filter(|&&place| place as u64 >= first as u64)
                .map(|&place| place as u64 - first as u64)
                .find(|&address| self.matches(needle, size, align, address));
        }
        let mut best: Option<(&Vec<u32>, usize)> = None;
        let mut next = 0;
        for (i, &byte) in needle.iter().enumerate().skip(first) {
            if byte == 0 {
                continue;
            }
            // (the three bytes that begin at it, or one or two before it)
            let last = (i as u64).min(size - 3) as usize;
            for start in i.saturating_sub(2).max(next)..=last {
                let places = self.threes.get(&three(at(start), at(start + 1), at(start + 2)))?;
                if best.is_none_or(|(least, _)| places.len() < least.len()) {
                    best = Some((places, start));
                }
            }
            next = last + 1;
            // (few enough: no other three bytes are worth the look)
            if best.is_some_and(|(least, _)| least.len() <= 4) {
                break;
            }
        }
        let (places, k) = best?;
        places
            .iter()
            .filter(|&&place| place as u64 >= k as u64)
            .map(|&place| place as u64 - k as u64)
            .find(|&address| self.matches(needle, size, align, address))
    }

    fn find_zeros(&self, size: u64, align: u64) -> Option<u64> {
        // (the alignments there are: 1, 2, 4 and 8)
        let k = (align.trailing_zeros() as usize).min(3);
        let roomiest = &self.roomiest[k];
        let at = roomiest.partition_point(|(_, room)| *room < size);
        roomiest.get(at).map(|(from, _)| align_up(*from, 1 << k)).filter(|address| address.is_multiple_of(align))
    }

    /// Whether the needle is at an address.
    fn matches(&self, needle: &[u8], size: u64, align: u64, address: u64) -> bool {
        if !address.is_multiple_of(align) {
            return false;
        }
        let end = address + size;
        let Some(part) = self.part_at(address) else { return false };
        // (one run: the part the end is in follows the first with no gap)
        if address < part.run_start {
            return false;
        }
        let Some(last) = self.part_at(end - 1) else { return false };
        if last.run_start != part.run_start {
            return false;
        }
        let first = self.parts.partition_point(|p| p.end <= address);
        for part in &self.parts[first..] {
            if part.from >= end {
                break;
            }
            let written = part.from + part.head.len() as u64;
            // Its bytes, against the needle's or the zeros after them
            for a in address.max(part.from)..end.min(written) {
                if part.head[(a - part.from) as usize] != needle.get((a - address) as usize).copied().unwrap_or(0) {
                    return false;
                }
            }
            // Its zeros, against the needle's bytes
            let needle_end = address + needle.len() as u64;
            for a in address.max(written)..needle_end.min(part.end) {
                if needle[(a - address) as usize] != 0 {
                    return false;
                }
            }
        }
        true
    }
}

/// Three bytes as one number.
fn three(a: u8, b: u8, c: u8) -> u32 {
    a as u32 | (b as u32) << 8 | (c as u32) << 16
}

/// The hash of three bytes as one number: its bits spread over all.
#[derive(Default)]
struct Spread(u64);

impl std::hash::Hasher for Spread {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = (self.0 ^ *b as u64).wrapping_mul(0x100000001b3);
        }
    }

    fn write_u32(&mut self, n: u32) {
        let spread = (n as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = spread ^ (spread >> 32);
    }
}

fn hash(bytes: &[u8]) -> u64 {
    // FNV-1a
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

// ----------------------------------------------------------- placed ranges

/// The ranges `@` places data in, and the room between them: where bytes
/// can go from an address is found with no walk over the ranges.
#[derive(Default)]
struct Reserved {
    /// In the order of their addresses, none touching the next
    ranges: Vec<(u64, u64)>,
    /// For each alignment (1, 2, 4, 8), a tree over the gaps, the one after
    /// each range: the most that any gap below a node holds from the first
    /// multiple of the alignment in it. The leaves start at `leaves`.
    room: [Vec<u64>; 4],
    leaves: usize,
}

impl Reserved {
    fn new(mut ranges: Vec<(u64, u64)>) -> Reserved {
        ranges.sort_unstable();
        let mut merged: Vec<(u64, u64)> = Vec::with_capacity(ranges.len());
        for (start, end) in ranges {
            match merged.last_mut() {
                Some(last) if start <= last.1 => last.1 = last.1.max(end),
                _ => merged.push((start, end)),
            }
        }
        let leaves = merged.len().next_power_of_two().max(1);
        let mut room: [Vec<u64>; 4] = Default::default();
        for (k, tree) in room.iter_mut().enumerate() {
            *tree = vec![0; 2 * leaves];
            for (i, &(_, end)) in merged.iter().enumerate() {
                // (after the last range there is room for anything)
                let next = merged.get(i + 1).map_or(u64::MAX, |(start, _)| *start);
                tree[leaves + i] = self::room(end, next, 1 << k);
            }
            for node in (1..leaves).rev() {
                tree[node] = tree[2 * node].max(tree[2 * node + 1]);
            }
        }
        Reserved { ranges: merged, room, leaves }
    }

    /// The first gap, from the one after range `from` on, that holds so much.
    fn gap(&self, from: usize, size: u64, k: usize) -> Option<usize> {
        let tree = &self.room[k];
        // Up from the leaf while what is to the right of it holds too little
        let mut node = self.leaves + from;
        if node >= tree.len() {
            return None;
        }
        if tree[node] < size {
            loop {
                // (to the right sibling of the first node on the way up that
                // is a left child, if what is below it holds enough)
                while node > 1 && node % 2 == 1 {
                    node /= 2;
                }
                if node <= 1 {
                    return None;
                }
                node += 1;
                if tree[node] >= size {
                    break;
                }
            }
        }
        // Down to the first leaf that does
        while node < self.leaves {
            node = if tree[2 * node] >= size { 2 * node } else { 2 * node + 1 };
        }
        Some(node - self.leaves)
    }

    /// The lowest multiple of `align`, from `offset` on, where `size` bytes
    /// overlap no placed range.
    fn free_from(&self, offset: u64, size: u64, align: u64) -> u64 {
        let address = align_up(offset, align);
        // The first range that ends after it
        let next = self.ranges.partition_point(|(_, end)| *end <= address);
        match self.ranges.get(next) {
            None => address,
            Some((start, _)) if address.saturating_add(size) <= *start => address,
            Some(_) => {
                let k = (align.trailing_zeros() as usize).min(3);
                match self.gap(next, size, k) {
                    Some(gap) => align_up(self.ranges[gap].1, align),
                    // (never: the last gap holds anything)
                    None => align_up(self.ranges.last().map_or(address, |(_, end)| *end), align),
                }
            }
        }
    }
}

// ------------------------------------------------------------------ builder

/// An entry that was written: where, and its bytes up to the last that is
/// not zero.
struct Entry {
    offset: u64,
    head: Vec<u8>,
}

/// Data of the program: its name, where it is written, and where it lies.
struct Lies {
    name: Option<String>,
    at: u32,
    from: u64,
    end: u64,
}

#[derive(Default)]
struct Builder {
    entries: Vec<Entry>,
    /// Whether anything lies in memory, bytes or zeros
    any: bool,
    /// The constant entries by their bytes: (a hash of the bytes, how many,
    /// the zeros after them, the alignment one laid out again has)
    known: HashMap<(u64, usize, u64, u64), Vec<usize>>,
    shared: Shared,
    /// The next address free for data the compiler places
    next: u64,
    reserved: Reserved,
    placed_end: u64,
    bytes: u64,
    segments: u64,
    /// The ranges that tests place data in, in the order of their
    /// addresses: none overlaps another
    of_tests: Vec<(u64, u64, DataId)>,
    /// Of those, each that the program's data lies in, with the first of
    /// that data
    hit: BTreeMap<u32, Lies>,
}

impl Builder {
    fn end(&self) -> u64 {
        self.next.max(self.placed_end)
    }

    fn over(&self, used: u64, end: u64) -> Option<String> {
        over_limit(end, self.bytes + used, self.segments + (used > 0) as u64)
    }

    fn take(&mut self, used: u64) {
        self.bytes += used;
        self.segments += (used > 0) as u64;
    }

    /// The program's data lies here: what tests place there is refused.
    fn lies(&mut self, datum: &Datum, from: u64, end: u64) {
        let first = self.of_tests.partition_point(|(_, to, _)| *to <= from);
        for (_, _, theirs) in self.of_tests[first..].iter().take_while(|(start, ..)| *start < end) {
            self.hit.entry(theirs.0).or_insert_with(|| Lies { name: datum.name.clone(), at: datum.span.start, from, end });
        }
    }

    fn known_at(&self, key: (u64, usize, u64, u64), head: &[u8]) -> Option<&Entry> {
        self.known.get(&key)?.iter().map(|&i| &self.entries[i]).find(|e| e.head == head)
    }

    /// The address of bytes laid out: `head` and zeros after it up to `size`.
    fn intern(&mut self, datum: &Datum, head: Vec<u8>, size: u64) -> Result<u64, String> {
        let align = datum.align.max(1) as u64;
        if let Some((at, _)) = datum.at {
            let at = at as u64;
            if let Some(over) = self.over(head.len() as u64, at + size) {
                return Err(over);
            }
            self.take(head.len() as u64);
            if size > 0 {
                self.placed_end = self.placed_end.max(at + size);
            }
            self.any = true;
            self.entries.push(Entry { offset: at, head });
            return Ok(at);
        }
        // No bytes need no place of their own: they are where the data starts
        if size == 0 {
            return Ok(align_up(DATA_START, align));
        }
        let ptr = self.reserved.free_from(self.next, size, align);
        let over = self.over(head.len() as u64, ptr + size);
        // (bytes over a limit are looked for only in data that is as long)
        if let Some(over) = &over {
            if datum.own || size > self.shared.longest {
                return Err(over.clone());
            }
        }
        let key = (hash(&head), head.len(), size - head.len() as u64, 0);
        let mut again = false;
        if !datum.own {
            if let Some(known) = self.known_at(key, &head) {
                if known.offset % align == 0 {
                    return Ok(known.offset);
                }
                again = true;
                if let Some(copy) = self.known_at((key.0, key.1, key.2, align), &head) {
                    return Ok(copy.offset);
                }
            }
            if let Some(found) = self.shared.find(&head, size, align) {
                return Ok(found);
            }
        }
        if let Some(over) = over {
            return Err(over);
        }
        self.take(head.len() as u64);
        if !datum.late {
            self.lies(datum, ptr, ptr + size);
        }
        self.next = ptr + size;
        self.any = true;
        if !datum.own {
            // Bytes laid out again aligned, where the same lie unaligned,
            // are known apart: the others stay where they are
            let key = if again { (key.0, key.1, key.2, align) } else { key };
            self.known.entry(key).or_default().push(self.entries.len());
            self.shared.add(ptr, size, head.clone());
            self.entries.push(Entry { offset: ptr, head });
        } else if !head.is_empty() {
            // (a writable cell of zeros is no segment and is looked up by
            // nothing: one for each copy of a repeat takes memory, and
            // nothing here)
            self.entries.push(Entry { offset: ptr, head });
        }
        Ok(ptr)
    }
}

// ------------------------------------------------------------------- laying

/// What is left to do for a literal being laid out, the next last.
enum Step<'a> {
    /// The address of data, with bytes on from it, written at an offset:
    /// the data is laid out first where it is not yet
    Address(DataId, u32, u64),
    /// A copy of data laid out, and its address written at an offset
    Copy(DataId, u32, u64),
    /// The copies of a repeat from `i` on, each with cells of its own:
    /// the first is of the cells as they are written, unless the repeat is
    /// in a copy itself (`fresh`)
    Each { of: &'a Lay, at: u64, i: u64, n: u64, fresh: bool },
    /// Data that is laid out before what comes next, where it is not yet
    Named(DataId),
    /// What is worked out from addresses, so many bytes at an offset
    Worked(&'a Worked, u64, u64),
    /// What lies at an offset, `size` bytes, again up to `n` times in all
    Fill { at: u64, size: u64, n: u64 },
}

/// What a literal being laid out is for.
enum Target {
    Datum(DataId),
    /// A copy, whose address is written into the literal around it
    Copy {
        more: u32,
        at: u64,
    },
}

struct Frame<'a> {
    target: Target,
    datum: &'a Datum,
    /// Its bytes, as far as one that is not zero may be
    bytes: Vec<u8>,
    steps: Vec<Step<'a>>,
}

struct Laying<'a> {
    program: &'a Program,
    builder: Builder,
    addresses: Vec<u32>,
    /// Laid out, or being laid out
    done: Vec<bool>,
    placed: Vec<bool>,
    /// Whether a literal with no name is written through its address, or
    /// holds the address of one that is
    cells: Vec<Option<bool>>,
    /// The turn of the literal whose steps are being planned
    holder: u32,
    errors: Vec<Diagnostic>,
}

/// Whether each copy of a literal is laid out by itself: it is written
/// through its address, or holds the address of one that is. (Data that
/// has a name is itself wherever it is named.)
fn holds_cells(data: &[Datum], id: DataId, cells: &mut [Option<bool>]) -> bool {
    // (a literal names only what is written in it: as deep as literals nest)
    let index = id.0 as usize;
    let Some(datum) = data.get(index) else { return false };
    if let Some(known) = cells[index] {
        return known;
    }
    let holds = if datum.name.is_some() {
        false
    } else if datum.own {
        true
    } else {
        // (no literal names itself: this never comes back)
        cells[index] = Some(false);
        let mut inner = Vec::new();
        datum.bytes.named(&mut inner);
        datum.bytes.copied(&mut inner);
        inner.into_iter().any(|id| holds_cells(data, id, cells))
    };
    cells[index] = Some(holds);
    holds
}

fn put(bytes: &mut [u8], at: u64, from: &[u8]) {
    let Ok(at) = usize::try_from(at) else { return };
    if at >= bytes.len() {
        return;
    }
    let n = from.len().min(bytes.len() - at);
    bytes[at..at + n].copy_from_slice(&from[..n]);
}

impl<'a> Laying<'a> {
    /// The turn of data among what a literal names: the turn it was
    /// written in.
    fn turn(&self, id: DataId) -> u32 {
        self.program.data.get(id.0 as usize).map_or(0, |datum| datum.order)
    }

    /// Whether each copy of a literal is laid out by itself: it is written
    /// through its address, or holds the address of one that is. (Data
    /// that has a name is itself wherever it is named.)
    fn holds_cells(&mut self, id: DataId) -> bool {
        holds_cells(&self.program.data, id, &mut self.cells)
    }

    /// Writes the bytes of a value that are known, at an offset, and
    /// gives what is left to do for it, each with its turn.
    fn plan(&mut self, lay: &'a Lay, at: u64, fresh: bool, bytes: &mut [u8], steps: &mut Vec<((u8, u64), Step<'a>)>) {
        match lay {
            Lay::Bytes(known) => put(bytes, at, known),
            Lay::Zeros(_) => {}
            Lay::Seq(parts) => {
                let mut at = at;
                for part in parts {
                    self.plan(part, at, fresh, bytes, steps);
                    at = at.saturating_add(part.size());
                }
            }
            Lay::Repeat(_, 0) => {}
            Lay::Repeat(of, n) => {
                if self.copies(of, fresh) {
                    steps.push(((1, at), Step::Each { of, at, i: 0, n: *n, fresh }));
                } else {
                    self.plan(of, at, fresh, bytes, steps);
                    if *n > 1 && of.used() > 0 {
                        // (after everything else of the literal is written)
                        steps.push(((2, 0), Step::Fill { at, size: of.size(), n: *n }));
                    }
                }
            }
            Lay::Address(id, more) => {
                let step = if fresh && self.holds_cells(*id) { Step::Copy(*id, *more, at) } else { Step::Address(*id, *more, at) };
                // (what waited for the literal that holds its address is
                // laid out where the literal has it, after what had its
                // turn before; and so is a copy, which is made for it)
                let turn = self.turn(*id);
                let key = if turn > self.holder || matches!(step, Step::Copy(..)) { (1, at) } else { (0, turn as u64) };
                steps.push((key, step));
            }
            // (the first of the copies of a repeat is the cell itself)
            Lay::Copy(id, more) if !fresh => {
                let turn = self.turn(*id);
                let key = if turn > self.holder { (1, at) } else { (0, turn as u64) };
                steps.push((key, Step::Address(*id, *more, at)));
            }
            Lay::Copy(id, more) => steps.push(((1, at), Step::Copy(*id, *more, at))),
            // (what it is worked out from has its address first, by the
            // same turns, and before a repeat of it is written)
            Lay::Worked(of, size) => {
                let mut named = Vec::new();
                of.named(&mut named);
                for id in named {
                    let turn = self.turn(id);
                    steps.push((if turn > self.holder { (1, at) } else { (0, turn as u64) }, Step::Named(id)));
                }
                steps.push(((1, u64::MAX), Step::Worked(of, *size, at)));
            }
        }
    }

    /// Whether writing a value lays out a cell each time.
    fn copies(&mut self, lay: &Lay, fresh: bool) -> bool {
        match lay {
            Lay::Copy(..) => true,
            Lay::Address(id, _) => fresh && self.holds_cells(*id),
            Lay::Seq(parts) => parts.iter().any(|part| self.copies(part, fresh)),
            Lay::Repeat(of, n) => *n > 0 && self.copies(of, fresh),
            Lay::Bytes(_) | Lay::Zeros(_) | Lay::Worked(..) => false,
        }
    }

    /// The steps of a value in the order of their turns, the next last.
    fn steps(&mut self, lay: &'a Lay, at: u64, fresh: bool, bytes: &mut [u8]) -> Vec<Step<'a>> {
        let mut steps = Vec::new();
        self.plan(lay, at, fresh, bytes, &mut steps);
        steps.sort_by_key(|(turn, _)| *turn);
        steps.into_iter().rev().map(|(_, step)| step).collect()
    }

    fn frame(&mut self, target: Target, id: DataId, fresh: bool) -> Frame<'a> {
        let program = self.program;
        let datum = &program.data[id.0 as usize];
        // (within the limits: what is over one alone is refused before)
        let mut bytes = vec![0; datum.bytes.used() as usize];
        let steps = self.steps(&datum.bytes, 0, fresh, &mut bytes);
        Frame { target, datum, bytes, steps }
    }

    /// Lays out a literal: what it holds the address of first, in the
    /// order written, a copy for each time a cell is repeated. (Data names
    /// only data declared before it: this never comes back.)
    fn lay(&mut self, id: DataId) {
        if self.done[id.0 as usize] {
            return;
        }
        self.done[id.0 as usize] = true;
        self.holder = self.turn(id);
        let mut frames = vec![self.frame(Target::Datum(id), id, false)];
        while let Some(frame) = frames.last_mut() {
            let Some(step) = frame.steps.pop() else {
                // All it names has its address: its bytes are written
                let Some(mut frame) = frames.pop() else { break };
                while frame.bytes.last() == Some(&0) {
                    frame.bytes.pop();
                }
                let size = frame.datum.bytes.size();
                let address = match self.builder.intern(frame.datum, std::mem::take(&mut frame.bytes), size) {
                    Ok(address) => address as u32,
                    Err(over) => {
                        if self.errors.is_empty() {
                            let at = frame.datum.span.start;
                            self.errors.push(Diagnostic::error(Span::new(at, at), over));
                        }
                        return;
                    }
                };
                match frame.target {
                    Target::Datum(id) => {
                        self.addresses[id.0 as usize] = address;
                        self.placed[id.0 as usize] = true;
                    }
                    Target::Copy { more, at } => {
                        if let Some(around) = frames.last_mut() {
                            put(&mut around.bytes, at, &address.wrapping_add(more).to_le_bytes());
                        }
                    }
                }
                continue;
            };
            match step {
                Step::Address(id, more, at) => {
                    let index = id.0 as usize;
                    if index >= self.done.len() {
                        continue;
                    }
                    if self.placed[index] {
                        put(&mut frame.bytes, at, &self.addresses[index].wrapping_add(more).to_le_bytes());
                    } else if !self.done[index] {
                        // (again once the data has its address)
                        frame.steps.push(Step::Address(id, more, at));
                        self.done[index] = true;
                        let inner = self.frame(Target::Datum(id), id, false);
                        frames.push(inner);
                    }
                }
                Step::Named(id) => {
                    if self.done.get(id.0 as usize) == Some(&false) {
                        self.done[id.0 as usize] = true;
                        let inner = self.frame(Target::Datum(id), id, false);
                        frames.push(inner);
                    }
                }
                Step::Worked(of, size, at) => {
                    let number = of.number(&|id| self.addresses.get(id.0 as usize).copied().unwrap_or_default());
                    put(&mut frame.bytes, at, &number.bytes(size as usize));
                }
                Step::Copy(id, more, at) => {
                    if (id.0 as usize) < self.done.len() {
                        let inner = self.frame(Target::Copy { more, at }, id, true);
                        frames.push(inner);
                    }
                }
                Step::Each { of, at, i, n, fresh } => {
                    if i + 1 < n {
                        frame.steps.push(Step::Each { of, at, i: i + 1, n, fresh });
                    }
                    let fresh = fresh || i > 0;
                    let mut bytes = std::mem::take(&mut frame.bytes);
                    let steps = self.steps(of, at.saturating_add(of.size().saturating_mul(i)), fresh, &mut bytes);
                    if let Some(frame) = frames.last_mut() {
                        frame.bytes = bytes;
                        frame.steps.extend(steps);
                    }
                }
                Step::Fill { at, size, n } => {
                    let (Ok(at), Ok(size)) = (usize::try_from(at), usize::try_from(size)) else { continue };
                    let bytes = &mut frame.bytes;
                    let mut to = at.saturating_add(size);
                    let mut left = n - 1;
                    while size > 0 && left > 0 && to < bytes.len() {
                        let count = size.min(bytes.len() - to);
                        bytes.copy_within(at..at + count, to);
                        to += size;
                        left -= 1;
                    }
                }
            }
        }
    }
}

/// What is wrong with the data that tests place where the program's lies.
fn tests_in_the_way(program: &Program, hit: &BTreeMap<u32, Lies>) -> Vec<Diagnostic> {
    let said = |(&theirs, lies): (&u32, &Lies)| {
        let theirs = &program.data[theirs as usize];
        let (address, at) = theirs.at?;
        let (name, file) = (theirs.name.as_deref().unwrap_or_default(), program.in_file(lies.at, at));
        let (other, from, end) = (lies.name.as_deref().unwrap_or("a literal"), lies.from, lies.end);
        let why = format!(
            "cannot place {name} at {address}: it overlaps {other}, at {from} to {end}{file}, and the program's data keeps its addresses"
        );
        Some(Diagnostic::error(Span::new(at, at), why))
    };
    let mut errors: Vec<Diagnostic> = hit.iter().filter_map(said).collect();
    errors.sort_by_key(|error| error.span.start);
    errors
}

/// Lays out the data of a program: with `tests`, what its tests lay out too.
pub fn lay_out(program: &Program, tests: bool) -> Result<Layout, Vec<Diagnostic>> {
    let data = &program.data;
    // What is laid out: what a `data` names, and what the program names
    // the address of. (A literal looked at and given another type since
    // is not.)
    let mut live: Vec<bool> = data.iter().map(|datum| datum.name.is_some()).collect();
    for func in &program.funcs {
        hir::each_expr(&func.body, &mut |e| {
            if let ExprKind::Data(id) | ExprKind::Cell { data: id, .. } = &e.kind {
                live[id.0 as usize] = true;
            }
        });
    }
    for global in &program.globals {
        for init in &global.value {
            let mut named = Vec::new();
            match init {
                hir::Init::Const(_) => {}
                hir::Init::Address(id, _) => named.push(*id),
                hir::Init::Worked(worked) => worked.named(&mut named),
            }
            named.iter().for_each(|id| live[id.0 as usize] = true);
        }
    }
    let mut beside: HashMap<usize, Vec<DataId>> = HashMap::new();
    for &(of, id) in &program.promised {
        match of {
            Some(of) => beside.entry(of.0 as usize).or_default().push(id),
            None => live[id.0 as usize] = true,
        }
    }
    // (and what any of those holds the address of, or the address of a
    // copy of: the copy is laid out, and what it names in turn)
    // (a cell that a repeat copies is laid out itself, for the first of
    // the copies)
    let mut inner = vec![false; data.len()];
    let mut reached: Vec<usize> = (0..data.len()).filter(|&i| live[i]).collect();
    while let Some(i) = reached.pop() {
        let mut named = Vec::new();
        data[i].bytes.named(&mut named);
        data[i].bytes.copied(&mut named);
        named.extend(beside.remove(&i).into_iter().flatten());
        for id in named {
            let id = id.0 as usize;
            if id >= data.len() {
                continue;
            }
            if data[id].name.is_none() {
                inner[id] = true;
            }
            if !live[id] {
                live[id] = true;
                reached.push(id);
            }
        }
    }
    let laid = |i: usize| live[i] && (tests || !data[i].late);
    // A literal that alone is more than a program's data can be says so,
    // each where it is written; nothing is laid out then. (Alone it lies
    // nowhere yet: the 8 bytes before the first are counted where all of
    // the data is laid out.) So does one whose writable cells are, with
    // what holds their addresses: a repeat of cells is counted here, and
    // copied only where all of it fits.
    let mut alone: Vec<Diagnostic> = Vec::new();
    for (i, datum) in data.iter().enumerate() {
        if !laid(i) {
            continue;
        }
        let over = match over_limit(datum.bytes.size(), datum.bytes.used(), 0) {
            None if !inner[i] => need_of(datum, data).over(),
            over => over,
        };
        if let Some(over) = over {
            alone.push(Diagnostic::error(Span::new(datum.span.start, datum.span.start), over));
        }
    }
    if !alone.is_empty() {
        alone.sort_by_key(|error| error.span.start);
        return Err(alone);
    }
    let mut turns: Vec<usize> = (0..data.len()).collect();
    turns.sort_by_key(|&i| data[i].order);
    // The writable data of the program together: the first literal it is
    // over a limit with says so, with what all of it takes
    let mut all = Need::default();
    let mut first: Option<usize> = None;
    for &i in &turns {
        if laid(i) && !inner[i] {
            all = all.plus(need_of(&data[i], data), 1);
            if first.is_none() && all.over().is_some() {
                first = Some(i);
            }
        }
    }
    if let (Some(i), Some(over)) = (first, all.over()) {
        let at = data[i].span.start;
        return Err(vec![Diagnostic::error(Span::new(at, at), over)]);
    }
    // What `@` places is kept clear: what the program places of all data,
    // and what tests place of the tests' own, as nothing that tests have
    // moves the program's data
    let mut reserved = Vec::new();
    let mut of_tests = Vec::new();
    for (i, datum) in data.iter().enumerate() {
        if let Some((at, _)) = datum.at {
            let (at, size) = (at as u64, datum.bytes.size());
            if laid(i) && size > 0 && datum.late {
                of_tests.push((at, at + size, DataId(i as u32)));
            } else if laid(i) && size > 0 {
                reserved.push((at, at + size));
            }
        }
    }
    of_tests.sort_unstable_by_key(|(at, ..)| *at);
    let mut all = reserved.iter().copied().chain(of_tests.iter().map(|&(at, end, _)| (at, end))).collect();
    let placed_end = reserved.iter().map(|(_, end)| *end).max().unwrap_or(0);
    let mut laying = Laying {
        program,
        builder: Builder { next: DATA_START, reserved: Reserved::new(reserved), placed_end, of_tests, ..Builder::default() },
        addresses: vec![0; data.len()],
        done: vec![false; data.len()],
        placed: vec![false; data.len()],
        cells: vec![None; data.len()],
        holder: 0,
        errors: Vec::new(),
    };
    for late in [false, true] {
        if late {
            if !tests || !laying.errors.is_empty() {
                break;
            }
            laying.errors = tests_in_the_way(program, &laying.builder.hit);
            laying.builder.reserved = Reserved::new(std::mem::take(&mut all));
        }
        for first in [true, false] {
            for &i in &turns {
                let datum = &data[i];
                if live[i] && datum.late == late && datum.first == first && laying.errors.is_empty() {
                    laying.lay(DataId(i as u32));
                }
            }
        }
    }
    if !laying.errors.is_empty() {
        return Err(laying.errors);
    }
    // What a cast to a range says of a number worked out from an address.
    // (One that was looked at and read again since names what is not laid
    // out, or is here twice; around one that is refused nothing more is
    // said.)
    let mut refused: Vec<Diagnostic> = Vec::new();
    for promise in &program.promises {
        let mut named = Vec::new();
        promise.number.named(&mut named);
        let around = |said: &Diagnostic| promise.span.start <= said.span.start && said.span.end <= promise.span.end;
        if named.iter().all(|id| laid(id.0 as usize)) && !refused.iter().any(around) {
            refused.extend(promise.refused(&promise.number.number(&|id| laying.addresses[id.0 as usize])));
        }
    }
    if !refused.is_empty() {
        refused.sort_by_key(|said| said.span.start);
        return Err(refused);
    }
    let builder = laying.builder;
    let end = if builder.any { builder.end() } else { 0 };
    let mut segments: Vec<Segment> =
        builder.entries.into_iter().filter(|e| !e.head.is_empty()).map(|e| Segment { offset: e.offset as u32, bytes: e.head }).collect();
    segments.sort_by_key(|s| s.offset);
    Ok(Layout { addresses: laying.addresses, segments, end })
}
