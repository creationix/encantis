//! Where the data of a checked program lies in memory (reference 9.0): each
//! literal laid out gets its address, and the module its data segments.
//! Lowering reads the addresses; nothing here reads a type.
//!
//! Data is laid out from address 8 up, each entry at a multiple of its
//! alignment. First the terminated arrays, then the rest in the order
//! written, a literal inside another before the one it is in; what tests lay
//! out comes after all of the program's. Constant bytes are shared: an entry
//! whose bytes already lie in constant data, at a multiple of its alignment,
//! is given that address. An entry is one segment, of its bytes up to the
//! last that is not zero.

use std::collections::HashMap;

use crate::diag::Diagnostic;
use crate::sema::hir::{self, DataId, Datum, ExprKind, Lay, Program};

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

/// An entry that was written: where, and its bytes up to the last that is
/// not zero.
struct Entry {
    offset: u64,
    head: Vec<u8>,
}

/// Constant data laid out so far, and where given bytes are in it.
#[derive(Default)]
struct Shared {
    /// In the order of their addresses
    parts: Vec<Part>,
    /// The longest stretch of data with no gap
    longest: u64,
    /// Where each run of three bytes that starts with one that is not zero
    /// begins, in the order of the addresses
    threes: HashMap<[u8; 3], Vec<u64>>,
    /// Where each byte that is not zero is
    ones: HashMap<u8, Vec<u64>>,
    /// The places of the last run that have no three bytes after them yet
    waiting: Vec<u64>,
    /// The stretches of zeros, each inside one run: where it starts and ends
    zeros: Vec<(u64, u64)>,
    longest_zeros: u64,
}

struct Part {
    from: u64,
    end: u64,
    head: Vec<u8>,
    /// Where the data it follows with no gap starts, and where that ends
    /// as far as is known when this part is added
    run_start: u64,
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
        // The zeros: after the last byte that is not zero, up to the end
        let mut zero_from = from;
        let mut joined = false;
        if follows {
            if let Some(last) = self.zeros.last_mut() {
                if last.1 == from {
                    // (the zeros the part before ended with go on)
                    zero_from = last.0;
                    joined = true;
                }
            }
        }
        let mut stretches: Vec<(u64, u64)> = Vec::new();
        for (i, &b) in head.iter().enumerate() {
            let at = from + i as u64;
            if b != 0 {
                if at > zero_from {
                    stretches.push((zero_from, at));
                }
                zero_from = at + 1;
                self.ones.entry(b).or_default().push(at);
            }
        }
        if from + size > zero_from {
            stretches.push((zero_from, from + size));
        }
        if joined {
            self.zeros.pop();
        }
        for stretch in stretches {
            self.longest_zeros = self.longest_zeros.max(stretch.1 - stretch.0);
            self.zeros.push(stretch);
        }
        let end = from + size;
        self.longest = self.longest.max(end - run_start);
        let places: Vec<u64> = (0..head.len() as u64).filter(|&i| head[i as usize] != 0).map(|i| from + i).collect();
        self.parts.push(Part { from, end, head, run_start });
        let waiting = std::mem::take(&mut self.waiting);
        for place in waiting.into_iter().chain(places) {
            if place + 3 > end {
                self.waiting.push(place);
            } else {
                let three = [self.byte(place), self.byte(place + 1), self.byte(place + 2)];
                self.threes.entry(three).or_default().push(place);
            }
        }
    }

    /// The lowest address, a multiple of `align`, where the bytes are with
    /// zeros after them up to `size`, all in one run: mutable data can
    /// change, and so can the gaps it leaves.
    fn find(&self, needle: &[u8], size: u64, align: u64) -> Option<u64> {
        if size > self.longest {
            return None;
        }
        let Some(first) = needle.iter().position(|b| *b != 0) else {
            return self.find_zeros(size, align);
        };
        let at = |i: usize| needle.get(i).copied().unwrap_or(0);
        if size - (first as u64) < 3 {
            let places = self.ones.get(&needle[first])?;
            return places
                .iter()
                .filter(|&&place| place >= first as u64)
                .map(|&place| place - first as u64)
                .find(|&address| self.matches(needle, size, align, address));
        }
        // The three bytes of the needle that are in the fewest places
        let mut best: Option<(&Vec<u64>, usize)> = None;
        for (i, &byte) in needle.iter().enumerate().skip(first) {
            if (i as u64) + 3 > size {
                break;
            }
            if byte == 0 {
                continue;
            }
            let places = self.threes.get(&[at(i), at(i + 1), at(i + 2)])?;
            if best.is_none_or(|(least, _)| places.len() < least.len()) {
                best = Some((places, i));
            }
        }
        let (places, k) = best?;
        places
            .iter()
            .filter(|&&place| place >= k as u64)
            .map(|&place| place - k as u64)
            .find(|&address| self.matches(needle, size, align, address))
    }

    fn find_zeros(&self, size: u64, align: u64) -> Option<u64> {
        if size > self.longest_zeros {
            return None;
        }
        self.zeros
            .iter()
            .map(|&(from, end)| (align_up(from, align), end))
            .find(|&(from, end)| end >= from && end - from >= size)
            .map(|(from, _)| from)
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

fn hash(bytes: &[u8]) -> u64 {
    // FNV-1a
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[derive(Default)]
struct Builder {
    entries: Vec<Entry>,
    /// The constant entries by their bytes: (a hash of the bytes, how many,
    /// the zeros after them, the alignment one laid out again has)
    known: HashMap<(u64, usize, u64, u64), Vec<usize>>,
    shared: Shared,
    /// The next address free for data the compiler places
    next: u64,
    /// The ranges `@` places data in
    reserved: Vec<(u64, u64)>,
    placed_end: u64,
    bytes: u64,
    segments: u64,
}

impl Builder {
    fn end(&self) -> u64 {
        self.next.max(self.placed_end)
    }

    /// Where `size` bytes can go from an address: past any placed range
    /// they would overlap.
    fn free_from(&self, mut offset: u64, size: u64) -> u64 {
        let mut moved = true;
        while moved {
            moved = false;
            for &(start, end) in &self.reserved {
                if offset < end && start < offset + size {
                    offset = end;
                    moved = true;
                }
            }
        }
        offset
    }

    fn over(&self, used: u64, end: u64) -> Option<String> {
        over_limit(end, self.bytes + used, self.segments + (used > 0) as u64)
    }

    fn take(&mut self, used: u64) {
        self.bytes += used;
        self.segments += (used > 0) as u64;
    }

    fn known_at(&self, key: (u64, usize, u64, u64), head: &[u8]) -> Option<&Entry> {
        self.known.get(&key)?.iter().map(|&i| &self.entries[i]).find(|e| e.head == head)
    }

    /// The address of bytes laid out: `head` and zeros after it up to `size`.
    fn intern(&mut self, datum: &Datum, head: Vec<u8>, size: u64) -> Result<u64, String> {
        let align = datum.align.max(1) as u64;
        if let Some(at) = datum.at {
            let at = at as u64;
            if let Some(over) = self.over(head.len() as u64, at + size) {
                return Err(over);
            }
            self.take(head.len() as u64);
            if size > 0 {
                self.placed_end = self.placed_end.max(at + size);
            }
            self.entries.push(Entry { offset: at, head });
            return Ok(at);
        }
        // No bytes need no place of their own: they are where the data starts
        if size == 0 {
            return Ok(align_up(DATA_START, align));
        }
        let mut ptr = self.free_from(align_up(self.next, align), size);
        while !ptr.is_multiple_of(align) {
            ptr = self.free_from(align_up(ptr, align), size);
        }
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
        self.next = ptr + size;
        let index = self.entries.len();
        if !datum.own {
            // Bytes laid out again aligned, where the same lie unaligned,
            // are known apart: the others stay where they are
            let key = if again { (key.0, key.1, key.2, align) } else { key };
            self.known.entry(key).or_default().push(index);
            self.shared.add(ptr, size, head.clone());
        }
        self.entries.push(Entry { offset: ptr, head });
        Ok(ptr)
    }
}

/// The bytes of a literal up to the last that is not zero, with the
/// addresses it holds written in.
fn write(lay: &Lay, addresses: &[u32], out: &mut Vec<u8>, pending: &mut u64) {
    // (zeros are written only where a byte follows them)
    fn zeros(out: &mut Vec<u8>, pending: &mut u64) {
        out.resize(out.len() + *pending as usize, 0);
        *pending = 0;
    }
    match lay {
        Lay::Bytes(bytes) => match bytes.iter().rposition(|b| *b != 0) {
            None => *pending += bytes.len() as u64,
            Some(last) => {
                zeros(out, pending);
                out.extend_from_slice(&bytes[..=last]);
                *pending = (bytes.len() - last - 1) as u64;
            }
        },
        Lay::Zeros(n) => *pending += n,
        Lay::Seq(parts) => {
            for part in parts {
                write(part, addresses, out, pending);
            }
        }
        Lay::Repeat(of, n) => {
            if of.used() == 0 {
                *pending += of.size().saturating_mul(*n);
                return;
            }
            for _ in 0..*n {
                write(of, addresses, out, pending);
            }
        }
        Lay::Address(id, more) => {
            zeros(out, pending);
            let address = addresses[id.0 as usize].wrapping_add(*more);
            let bytes = address.to_le_bytes();
            let last = bytes.iter().rposition(|b| *b != 0);
            match last {
                None => *pending += 4,
                Some(last) => {
                    out.extend_from_slice(&bytes[..=last]);
                    *pending = (3 - last) as u64;
                }
            }
        }
    }
}

struct Laying<'a> {
    program: &'a Program,
    builder: Builder,
    addresses: Vec<u32>,
    done: Vec<bool>,
    errors: Vec<Diagnostic>,
}

impl Laying<'_> {
    fn lay(&mut self, id: DataId) {
        // The literals it holds the address of first, in the order written.
        // (data names only data declared before it: this never comes back.)
        let mut stack = vec![(id, false)];
        while let Some((id, ready)) = stack.pop() {
            let index = id.0 as usize;
            if ready {
                self.place(id);
                continue;
            }
            if self.done[index] {
                continue;
            }
            self.done[index] = true;
            stack.push((id, true));
            let mut named = Vec::new();
            self.program.data[index].bytes.named(&mut named);
            named.sort_by_key(|inner| self.program.data.get(inner.0 as usize).map_or(0, |datum| datum.order));
            for inner in named.into_iter().rev() {
                if (inner.0 as usize) < self.done.len() && !self.done[inner.0 as usize] {
                    stack.push((inner, false));
                }
            }
        }
    }

    fn place(&mut self, id: DataId) {
        let datum = &self.program.data[id.0 as usize];
        let size = datum.bytes.size();
        let used = datum.bytes.used();
        let mut head = Vec::with_capacity(used as usize);
        let mut pending = 0;
        write(&datum.bytes, &self.addresses, &mut head, &mut pending);
        match self.builder.intern(datum, head, size) {
            Ok(address) => self.addresses[id.0 as usize] = address as u32,
            Err(over) => {
                if self.errors.is_empty() {
                    self.errors.push(Diagnostic::error(crate::span::Span::new(datum.span.start, datum.span.start), over));
                }
            }
        }
    }
}

/// Lays out the data of a program: with `tests`, what its tests lay out too.
pub fn lay_out(program: &Program, tests: bool) -> Result<Layout, Vec<Diagnostic>> {
    let data = &program.data;
    let mut laying = Laying {
        program,
        builder: Builder { next: DATA_START, ..Builder::default() },
        addresses: vec![0; data.len()],
        done: vec![false; data.len()],
        errors: Vec::new(),
    };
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
            if let hir::Init::Address(id, _) = init {
                live[id.0 as usize] = true;
            }
        }
    }
    // (and what any of those holds the address of)
    let mut reached: Vec<usize> = (0..data.len()).filter(|&i| live[i]).collect();
    while let Some(i) = reached.pop() {
        let mut named = Vec::new();
        data[i].bytes.named(&mut named);
        for inner in named {
            let inner = inner.0 as usize;
            if inner < live.len() && !live[inner] {
                live[inner] = true;
                reached.push(inner);
            }
        }
    }
    // What `@` places is kept clear of everything else
    for (i, datum) in data.iter().enumerate() {
        if let Some(at) = datum.at {
            let size = datum.bytes.size();
            if live[i] && size > 0 && (tests || !datum.late) {
                laying.builder.reserved.push((at as u64, at as u64 + size));
                laying.builder.placed_end = laying.builder.placed_end.max(at as u64 + size);
            }
        }
    }
    // A literal that alone is more than a program's data can be says so,
    // each where it is written; nothing is laid out then. (Alone it lies
    // nowhere yet: the 8 bytes before the first are counted where all of
    // the data is laid out.)
    let mut alone: Vec<Diagnostic> = Vec::new();
    for (i, datum) in data.iter().enumerate() {
        if !live[i] || (datum.late && !tests) {
            continue;
        }
        if let Some(over) = over_limit(datum.bytes.size(), datum.bytes.used(), 0) {
            alone.push(Diagnostic::error(crate::span::Span::new(datum.span.start, datum.span.start), over));
        }
    }
    if !alone.is_empty() {
        alone.sort_by_key(|error| error.span.start);
        return Err(alone);
    }
    let mut turns: Vec<usize> = (0..data.len()).collect();
    turns.sort_by_key(|&i| data[i].order);
    for late in [false, true] {
        if late && !tests {
            break;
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
    let builder = laying.builder;
    let any = !builder.entries.is_empty();
    let end = if any { builder.end() } else { 0 };
    let mut segments: Vec<Segment> =
        builder.entries.into_iter().filter(|e| !e.head.is_empty()).map(|e| Segment { offset: e.offset as u32, bytes: e.head }).collect();
    segments.sort_by_key(|s| s.offset);
    Ok(Layout { addresses: laying.addresses, segments, end })
}
