//! Data section builder for Encantis: the port of `packages/compiler/data-pack.ts`.
//! Collects string literals, deduplicates, and calculates memory offsets.
//!
//! How the port differs in shape from the TypeScript:
//!
//! - `Uint8Array` is `Rc<[u8]>` where it is kept (`Bytes::head`,
//!   `DataEntry::head`) and `Vec<u8>` while it is built.
//! - A size, an offset in the section and a count of zeros are `u64`: the
//!   TypeScript numbers pass 2^32 (a `[0:u8; 2147483648]` and a table after
//!   it), and the core builds for wasm32, where `usize` does not.
//! - A `DataRef` holds JavaScript numbers (`f64`), as codegen does arithmetic
//!   on them and writes them with `js_number`: `literal_length` divides, and
//!   what it gives is not always whole.
//! - The errors TypeScript throws while a literal is laid out (`Cannot
//!   serialize float literal to type ...`), which `tolerant` catches, are
//!   `Err(message)`.
//! - `DataSectionBuilder::data_ref` gets the builder as its first argument:
//!   it lays out other literals with it.
//! - `DataSectionBuilder::result` gives copies of the entries: label them
//!   (`add_label`) before asking for the result, as codegen does.
//! - The tables the checker keys by node are keyed by `NodeId`.

use std::cell::{Cell, RefCell};
use crate::hash::HashSet;
use std::rc::Rc;

use crate::hash::IndexMap;
use num_bigint::BigInt;
use num_traits::Zero;

use crate::ast::{self, fresh_id, Expr, LiteralValue, NodeId, Offset, Span, Str, P};
use crate::checker::{type_key, ComptimeValue, LoweredCall, PendingLiteral};
use crate::types::{byte_size, enum_layout, is_optional, is_row_array, is_value_array, many_pointer, primitive, unwrap, ArrayRT, ArraySize, PrimitiveName, ResolvedType, Ty};
use crate::utils::{bigint_to_number, bytes_to_hex, concat_bytes, encode_leb128, f32_of, serialize_float, serialize_i32, serialize_int};

/// What laying a literal out gives: the TypeScript throws an `Error` with
/// this message.
pub type Packed<T> = Result<T, String>;

// Helper to extract framing specifiers from sizes array
// Framings are non-numeric sizes: '!' (null-term) and '?' (LEB prefix)
fn get_framings(sizes: &Option<Vec<ArraySize>>) -> Vec<ArraySize> {
    match sizes {
        None => Vec::new(),
        Some(sizes) => sizes.iter().copied().filter(|s| is_framing(*s)).collect(),
    }
}

// Helper to check if a size is a framing specifier
fn is_framing(s: ArraySize) -> bool {
    matches!(s, ArraySize::Null | ArraySize::Prefix)
}

// Helper to get numeric sizes from sizes array
#[allow(dead_code)]
fn get_numeric_sizes(sizes: &Option<Vec<ArraySize>>) -> Vec<f64> {
    match sizes {
        None => Vec::new(),
        Some(sizes) => sizes.iter().filter_map(|s| s.fixed()).collect(),
    }
}

// Helper to get repeat count from a RepeatExpr: a literal, or a constant
// expression ([0; k]) whose value the checker worked out
fn get_repeat_count(expr: &ast::RepeatExpr, builder: Option<&DataSectionBuilder>) -> Packed<u64> {
    if let Expr::Literal(lit) = &expr.count {
        if let LiteralValue::Int { value, .. } = &lit.value {
            return Ok(bigint_to_number(value) as u64);
        }
    }
    let constant = builder.and_then(|b| b.constants).and_then(|c| c.get(&expr.count.id()));
    if let Some(ComptimeValue::Int { value }) = constant {
        return Ok(bigint_to_number(value) as u64);
    }
    Err("RepeatExpr count must be a literal integer".to_string())
}

/// Check if array type uses merged brackets (single pass serialization)
/// vs separate brackets (depth-first with pointer arrays).
/// Merged: framings apply to contiguous data (e.g., [!x!]u8)
/// Separate: nested array types requiring pointer indirection (e.g., [!][!]u8)
// A framed array of slices ([!][]u8) is separate: its elements are (ptr,
// len) pairs, the strings laid out apart, as for any array of slices.
fn is_merged_brackets(ty: &ArrayRT) -> bool {
    let framings = get_framings(&ty.sizes);
    framings.len() > 1 || (framings.len() == 1 && !is_array_or_slice(&ty.element))
}

// `t.kind === 'array' || t.kind === 'slice'`, of the type as it is written
fn is_array_or_slice(t: &Ty) -> bool {
    matches!(&**t, ResolvedType::Array(_) | ResolvedType::Slice(_))
}

/// The bytes of a literal: those written out, then a run of zeros that is
/// only counted. Memory starts as zeros, so the run costs nothing, neither
/// here however long it is, nor in a data segment: `[0:u8; 16777216]` is no
/// bytes and a count. `head` never ends in a zero.
#[derive(Clone, Debug, PartialEq)]
pub struct Bytes {
    pub head: Rc<[u8]>,
    pub zeros: u64,
}

fn no_bytes() -> Rc<[u8]> {
    Rc::from(&[][..])
}

/// Bytes written out, their trailing zeros as the run.
pub fn bytes_of(bytes: &[u8]) -> Bytes {
    let mut end = bytes.len();
    while end > 0 && bytes[end - 1] == 0 {
        end -= 1;
    }
    Bytes { head: Rc::from(&bytes[..end]), zeros: (bytes.len() - end) as u64 }
}

fn zeros_of(count: u64) -> Bytes {
    Bytes { head: no_bytes(), zeros: count }
}

fn size_of(bytes: &Bytes) -> u64 {
    bytes.head.len() as u64 + bytes.zeros
}

// All of the bytes, the zeros too: only for what is small.
fn written(bytes: &Bytes) -> Vec<u8> {
    let mut all = bytes.head.to_vec();
    all.resize(size_of(bytes) as usize, 0);
    all
}

// One after another. Only the zeros after the last byte written out stay a count.
fn concat(parts: &[Bytes]) -> Bytes {
    let mut last: Option<usize> = None;
    for (i, part) in parts.iter().enumerate() {
        if !part.head.is_empty() {
            last = Some(i);
        }
    }
    let mut tail = 0u64;
    for part in &parts[last.map_or(0, |l| l + 1)..] {
        tail += size_of(part);
    }
    let Some(last) = last else { return zeros_of(tail) };
    if last == 0 {
        return Bytes { head: parts[0].head.clone(), zeros: parts[0].zeros + tail };
    }
    let mut size = parts[last].head.len() as u64;
    for part in &parts[..last] {
        size += size_of(part);
    }
    let mut head = vec![0u8; size as usize];
    let mut at = 0usize;
    for part in &parts[..last] {
        head[at..at + part.head.len()].copy_from_slice(&part.head);
        at += size_of(part) as usize;
    }
    head[at..at + parts[last].head.len()].copy_from_slice(&parts[last].head);
    Bytes { head: Rc::from(head), zeros: parts[last].zeros + tail }
}

// `count` copies of the same bytes.
fn repeat(bytes: &Bytes, count: u64) -> Bytes {
    if count == 0 {
        return zeros_of(0);
    }
    if bytes.head.is_empty() {
        return zeros_of(bytes.zeros * count);
    }
    let stride = size_of(bytes) as usize;
    let mut head = vec![0u8; stride * (count as usize - 1) + bytes.head.len()];
    head[..bytes.head.len()].copy_from_slice(&bytes.head);
    // Each copy doubles what is there.
    let count = count as usize;
    let mut done = 1usize;
    while done < count {
        let copies = done.min(count - done);
        let length = (copies * stride).min(head.len() - done * stride);
        head.copy_within(0..length, done * stride);
        done *= 2;
    }
    Bytes { head: Rc::from(head), zeros: bytes.zeros }
}

/// An interned string entry in the data section
#[derive(Clone, Debug)]
pub struct DataEntry {
    /// The bytes up to the last one that isn't zero; zeros follow up to `length`
    pub head: Rc<[u8]>,
    /// Offset in the data section
    pub offset: u64,
    /// Length in bytes (includes null terminator for strings)
    pub length: u64,
    /// True for user-specified memory data, false for auto-interned literals
    pub explicit: bool,
    /// Names/descriptions of declarations using this entry
    pub labels: Vec<String>,
}

impl DataEntry {
    /// All of the bytes (includes null terminator for strings): the
    /// TypeScript getter `bytes`. Only for what is small.
    pub fn bytes(&self) -> Vec<u8> {
        let mut all = self.head.to_vec();
        all.resize(self.length as usize, 0);
        all
    }
}

fn data_entry(bytes: &Bytes, offset: u64, explicit: bool) -> DataEntry {
    DataEntry { head: bytes.head.clone(), offset, length: size_of(bytes), explicit, labels: Vec::new() }
}

/// Result of building the data section
#[derive(Clone, Debug)]
pub struct DataSection {
    /// All unique data entries (explicit + interned literals), sorted by offset
    pub entries: Vec<DataEntry>,

    /// Total size of the data section in bytes
    pub total_size: u64,

    /// Offset where automatic (interned) data starts
    /// (after any explicit data blocks)
    pub auto_data_start: u64,

    /// Errors (e.g., overlapping explicit entries)
    pub errors: Vec<String>,
}

// Bytes at the start of memory that never hold data (address 0 is "none").
const NULL_PAGE: u64 = 8;

/// `DataSectionBuilder::data_ref`
pub type DataRefFn<'a> = Rc<dyn Fn(&mut DataSectionBuilder<'a>, Offset) -> Packed<Option<DataRef>> + 'a>;

/// Builder for constructing a WASM data section.
///
/// Two-pass algorithm:
/// 1. Explicit data (from memory declarations) placed at specified offsets
/// 2. Auto data (interned literals) placed after explicit entries
///
/// Deduplicates identical byte sequences using hex-encoded keys.
/// Also deduplicates by finding substrings within already-written data.
#[derive(Default)]
pub struct DataSectionBuilder<'a> {
    /// What the checker read a call as, where that is no call: a type that is
    /// called, Vec(u32)(p, 0, cap), is the struct of its arguments.
    pub built: Option<&'a IndexMap<NodeId, LoweredCall>>,
    /// The values the checker worked out for the parts of literals that are
    /// not literals themselves (1 + 1, sizeof(u64), a def, the name of data).
    pub constants: Option<&'a IndexMap<NodeId, ComptimeValue>>,
    /// Where the literal of the module being laid out with this id is, laying
    /// it out first if it isn't yet: the place a data_ptr constant names.
    pub data_ref: Option<DataRefFn<'a>>,
    /// Which element of a tuple gives each field, where that is not the one at
    /// the field's place (see TypeCheckResult.field_order).
    pub field_order: Option<&'a IndexMap<NodeId, Vec<usize>>>,
    /// The variant each variant value and constructor is, and the payload of
    /// each constructor (see TypeCheckResult.variants and payloads).
    pub variants: Option<&'a IndexMap<NodeId, usize>>,
    pub payloads: Option<&'a IndexMap<NodeId, P<ast::TupleExpr>>>,
    interned_map: IndexMap<String, DataEntry>,
    /// Mutable entries that skip deduplication
    mut_entries: Vec<DataEntry>,
    /// Next available offset for placing new interned data
    current_offset: u64,
    /// Where the data laid out here starts
    data_start: u64,
    // The immutable data written so far, as runs of entries that follow each
    // other with no gap, in the order of their addresses.
    regions: Option<Rc<Vec<Vec<DataEntry>>>>,
}

impl<'a> DataSectionBuilder<'a> {
    pub fn new() -> DataSectionBuilder<'a> {
        DataSectionBuilder::default()
    }

    // Set where auto data starts (for layoutLiterals with explicit addresses)
    pub fn set_auto_data_start(&mut self, offset: u64) {
        self.current_offset = offset;
        self.data_start = offset;
    }

    /// `offset` is a JavaScript number, a `DataRef`'s `ptr`.
    pub fn add_label(&mut self, offset: f64, label: &str) {
        let holds = |entry: &DataEntry| offset >= entry.offset as f64 && offset < (entry.offset + entry.length) as f64;
        for entry in self.interned_map.values_mut() {
            if holds(entry) {
                if !entry.labels.iter().any(|l| l == label) {
                    entry.labels.push(label.to_string());
                }
                // The regions hold copies of the entries, their labels unused
                return;
            }
        }
        for entry in self.mut_entries.iter_mut() {
            if holds(entry) {
                if !entry.labels.iter().any(|l| l == label) {
                    entry.labels.push(label.to_string());
                }
                return;
            }
        }
    }

    pub fn result(&self) -> DataSection {
        // Include both interned (deduplicated) and mutable entries
        let mut entries: Vec<DataEntry> = self.interned_map.values().cloned().chain(self.mut_entries.iter().cloned()).collect();
        entries.sort_by(|a, b| a.offset.cmp(&b.offset));

        DataSection {
            // With no data at all, there's no data section (and no reserved bytes).
            total_size: if !entries.is_empty() { self.current_offset } else { 0 },
            entries,
            auto_data_start: 0,
            errors: Vec::new(),
        }
    }

    // Intern arbitrary bytes, returning a DataRef
    // Used by type-aware serialization
    // If skipDedup is true, always allocate new space (for mutable data)
    /// TypeScript takes a `Uint8Array` too: `intern_bytes(&bytes_of(..), ..)`.
    pub fn intern_bytes(&mut self, bytes: &Bytes, skip_dedup: bool, is_optional: bool) -> DataRef {
        let _ = is_optional; // data never starts at 0 (see NULL_PAGE)
        let size = size_of(bytes);
        // No bytes need no place of their own, mutable or not. But the address 0
        // is none for an optional pointer or slice, and `""` is a slice: an
        // empty literal is where the data starts.
        if size == 0 {
            return DataRef { ptr: self.data_start.max(NULL_PAGE) as f64, len: 0.0 };
        }

        let key = bytes_to_key(bytes);

        if !skip_dedup {
            // 1. Check exact-match cache first (fast path)
            if let Some(entry) = self.interned_map.get(&key) {
                return DataRef { ptr: entry.offset as f64, len: entry.length as f64 };
            }

            // 2. Scan existing data for substring match
            if let Some(existing_offset) = self.find_substring(bytes) {
                // Found! Return ref without adding to entries (we're reusing, not writing)
                return DataRef { ptr: existing_offset as f64, len: size as f64 };
            }
        }

        // 3. Not found (or skipDedup) - write new bytes
        let entry = data_entry(bytes, self.current_offset, false);
        let reference = DataRef { ptr: entry.offset as f64, len: entry.length as f64 };
        if skip_dedup {
            // Mutable data: track separately, don't share with future lookups
            self.mut_entries.push(entry);
        } else {
            // Immutable data: cache for deduplication
            self.interned_map.insert(key, entry);
            self.regions = None;
        }
        self.current_offset += size;

        reference
    }

    fn immutable_regions(&mut self) -> Rc<Vec<Vec<DataEntry>>> {
        if let Some(regions) = &self.regions {
            return regions.clone();
        }
        let mut entries: Vec<DataEntry> = self.interned_map.values().filter(|e| e.length > 0).cloned().collect();
        entries.sort_by(|a, b| a.offset.cmp(&b.offset));
        let mut regions: Vec<Vec<DataEntry>> = Vec::new();
        for entry in entries {
            match regions.last_mut() {
                Some(last) if last.last().is_some_and(|end| end.offset + end.length == entry.offset) => last.push(entry),
                _ => regions.push(vec![entry]),
            }
        }
        let regions = Rc::new(regions);
        self.regions = Some(regions.clone());
        regions
    }

    // Search the immutable data written so far for needle, returning its offset
    // or None (-1). Matches must lie entirely inside immutable entries: mutable data
    // can change at runtime, and the gaps it leaves would otherwise read as zeros
    // and match any run of zero bytes. The first match in address order, as a
    // scan of every byte would find it, but the zeros an entry ends with are
    // only counted, never visited.
    fn find_substring(&mut self, needle: &Bytes) -> Option<u64> {
        let size = size_of(needle);
        if self.current_offset < size {
            return None;
        }
        if size == 0 {
            return Some(0);
        }
        let regions = self.immutable_regions();
        for region in regions.iter() {
            if let Some(at) = find_in(region, needle) {
                return Some(at);
            }
        }
        None
    }
}

// Convert bytes to a string key for Map (for deduplication): the bytes
// written out and the count of zeros after them.
fn bytes_to_key(bytes: &Bytes) -> String {
    format!("{}+{}", bytes_to_hex(&bytes.head), bytes.zeros)
}

// The first place in a run of entries with no gap between them where the
// needle's bytes are, or None (-1).
fn find_in(region: &[DataEntry], needle: &Bytes) -> Option<u64> {
    let start = region[0].offset;
    let last = &region[region.len() - 1];
    let end = last.offset + last.length;
    let size = size_of(needle);
    if end - start < size {
        return None;
    }
    // The byte at an address of the region: past an entry's head, zero.
    let byte_at = |address: u64| -> u8 {
        let mut lo = 0usize;
        let mut hi = region.len() - 1;
        while lo < hi {
            let mid = (lo + hi + 1) >> 1;
            if region[mid].offset <= address {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let h = &region[lo];
        let i = (address - h.offset) as usize;
        if i < h.head.len() {
            h.head[i]
        } else {
            0
        }
    };
    // Whether nothing but zeros lies in [from, to).
    let zeros_in = |from: u64, to: u64| -> bool {
        for h in region {
            let lo = from.max(h.offset);
            let hi = to.min(h.offset + h.head.len() as u64);
            let mut a = lo;
            while a < hi {
                if h.head[(a - h.offset) as usize] != 0 {
                    return false;
                }
                a += 1;
            }
        }
        true
    };
    // `p` may lie before the region: a JavaScript number that is negative
    let matches_at = |p: i128| -> bool {
        if p < start as i128 || p + size as i128 > end as i128 {
            return false;
        }
        let p = p as u64;
        for (k, byte) in needle.head.iter().enumerate() {
            if byte_at(p + k as u64) != *byte {
                return false;
            }
        }
        zeros_in(p + needle.head.len() as u64, p + size)
    };
    if needle.head.is_empty() {
        // All zeros: the first run of `size` of them.
        let mut run = 0u64;
        let mut run_start = start;
        for entry in region {
            for (i, byte) in entry.head.iter().enumerate() {
                if *byte == 0 {
                    run += 1;
                    if run == size {
                        return Some(run_start);
                    }
                } else {
                    run = 0;
                    run_start = entry.offset + i as u64 + 1;
                }
            }
            let tail = entry.length - entry.head.len() as u64;
            if run + tail >= size {
                return Some(run_start);
            }
            run += tail;
        }
        return None;
    }
    // The needle's first byte that isn't zero lies in some entry's head: each
    // place a byte there equals it is where a match could be.
    let first = needle.head.iter().position(|b| *b != 0)?;
    let wanted = needle.head[first];
    for h in region {
        for (i, byte) in h.head.iter().enumerate() {
            let at = h.offset as i128 + i as i128 - first as i128;
            if *byte == wanted && matches_at(at) {
                return Some(at as u64);
            }
        }
    }
    None
}

/// Serialize a DataSection to a single byte array for embedding in WASM.
/// Gives a byte array with all entries at their correct offsets.
pub fn serialize_data_section(section: &DataSection) -> Vec<u8> {
    let mut result = vec![0u8; section.total_size as usize];

    for entry in &section.entries {
        // Copy bytes (null terminators already included for strings); memory
        // starts as zeros, so those after the last other byte are there already.
        let at = entry.offset as usize;
        result[at..at + entry.head.len()].copy_from_slice(&entry.head);
    }

    result
}

fn describe_bytes(bytes: &[u8]) -> String {
    let is_printable = bytes.iter().all(|&b| (0x20..=0x7e).contains(&b) || b == 0x0a || b == 0x0d || b == 0x09 || b == 0x00);
    if is_printable && !bytes.is_empty() {
        // Every byte is ASCII here: a character is a byte and a UTF-16 unit
        let mut s = String::new();
        for &b in bytes {
            match b {
                0 => s.push_str("\\0"),
                b'\n' => s.push_str("\\n"),
                _ => s.push(b as char),
            }
        }
        if s.len() > 40 {
            s.truncate(37);
            s.push_str("...");
        }
        return format!("\"{s}\"");
    }
    if bytes.len() % 4 == 0 && bytes.len() <= 32 {
        let vals: Vec<String> = bytes.chunks(4).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]).to_string()).collect();
        return format!("[{}]", vals.join(", "));
    }
    format!("{} bytes", bytes.len())
}

/// Format a DataSection as WAT data segment declarations.
/// Each entry becomes: (data (i32.const OFFSET) "ESCAPED_BYTES")
/// Non-printable bytes are escaped as \xx hex.
// A segment holds an entry's bytes up to the last one that isn't zero:
// memory starts as zeros, so the zeros after it need no bytes in the module,
// and an entry of zeros needs no segment. The entry keeps its place and size.
pub fn data_to_wat(section: &DataSection) -> Vec<String> {
    let mut segments: Vec<String> = Vec::new();

    for entry in &section.entries {
        let label: Option<String> = if !entry.labels.is_empty() { Some(entry.labels.join(", ")) } else { None };
        if entry.head.is_empty() {
            let desc = label.unwrap_or_else(|| format!("{} zero bytes", entry.length));
            segments.push(format!("  ;; {} zero bytes at 0x{:x} — {}", entry.length, entry.offset, desc));
            continue;
        }
        // A short entry is described by all of its bytes, as it lies in memory;
        // a long one is text or a count of bytes.
        let long = if entry.length > 64 { Some(describe_bytes(&entry.head)) } else { None };
        // `!label`: no label, or an empty one
        let auto = if label.as_deref().is_none_or(str::is_empty) {
            Some(match long {
                None => describe_bytes(&entry.bytes()),
                Some(long) if long.starts_with('"') => long,
                Some(_) => format!("{} bytes", entry.length),
            })
        } else {
            None
        };
        let escaped = escape_wat_string(&entry.head);
        let comment = match label {
            Some(label) => Some(label),
            None => auto.filter(|auto| !auto.is_empty() && !auto.starts_with('"')),
        };
        let comment = match comment {
            Some(comment) if !comment.is_empty() => format!("  ;; {comment}"),
            _ => String::new(),
        };
        segments.push(format!("(data (i32.const {}) \"{}\"){}", entry.offset, escaped, comment));
    }

    segments
}

// Escape bytes for WAT string literal
fn escape_wat_string(bytes: &[u8]) -> String {
    let mut result = String::new();
    for &byte in bytes {
        if (32..127).contains(&byte) && byte != 0x22 && byte != 0x5c {
            // Printable ASCII except " and \
            result.push(byte as char);
        } else {
            // Escape as hex
            result.push_str(&format!("\\{byte:02x}"));
        }
    }
    result
}

// === Type-aware literal serialization ===

/// Reference to data in the data section. JavaScript numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DataRef {
    /// Offset in data section
    pub ptr: f64,
    /// Byte length or element count (for slices)
    pub len: f64,
}

/// TypeScript `number | string`: the id a literal is laid out under
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum LiteralId {
    Number(u64),
    Text(Str),
}

impl From<u64> for LiteralId {
    fn from(n: u64) -> LiteralId {
        LiteralId::Number(n)
    }
}
impl From<&str> for LiteralId {
    fn from(s: &str) -> LiteralId {
        LiteralId::Text(Str::from(s))
    }
}

// === Part extraction for global sorting ===

// A serializable part extracted from literal tree
#[allow(dead_code)]
struct SerializablePart {
    id: usize,                     // Unique ID for this part
    expr: Expr,                    // The expression to serialize
    ty: ArrayRT,                   // Target type
    depth: usize,                  // Nesting depth (0=top-level, higher=inner)
    parent_id: Option<usize>,      // Parent part's ID (for separate bracket children)
    child_indices: Vec<usize>,     // Indices of this part's children (filled during collection)
    is_pointer_array: bool,        // True if this is a pointer array (parent of separate bracket)
    literal_id: Option<LiteralId>, // Original literal ID for refs
}

thread_local! {
    static PART_ID_COUNTER: Cell<usize> = const { Cell::new(0) };
}

fn next_part_id() -> usize {
    PART_ID_COUNTER.with(|c| {
        let id = c.get();
        c.set(id + 1);
        id
    })
}

// For slice elements []T, the inner type is an array to be allocated
// separately; any other element is the array it is (`type.element as ArrayRT`)
fn inner_array(element: &Ty) -> Packed<ArrayRT> {
    match &**element {
        ResolvedType::Slice(s) => Ok(ArrayRT { element: s.element.clone(), sizes: Some(vec![ArraySize::Inferred]) }),
        ResolvedType::Array(a) => Ok(a.clone()),
        // TypeScript reads `.element` of what is no array
        other => Err(format!("Cannot read properties of undefined (reading 'kind') (a row of type {})", other.kind())),
    }
}

// Extract all parts from a literal, returning them in a flat list
// Parts are returned in order they were discovered (depth-first)
fn collect_parts(expr: &Expr, ty: &ArrayRT, depth: usize, parent_id: Option<usize>, literal_id: Option<&LiteralId>, parts: &mut Vec<SerializablePart>) -> Packed<usize> {
    let this_id = next_part_id();

    if is_merged_brackets(ty) || !is_array_or_slice(&ty.element) {
        // Merged or leaf: serialize as a single unit
        parts.push(SerializablePart {
            id: this_id,
            expr: expr.clone(),
            ty: ty.clone(),
            depth,
            parent_id,
            child_indices: Vec::new(),
            is_pointer_array: false,
            literal_id: if depth == 0 { literal_id.cloned() } else { None },
        });
        return Ok(this_id);
    }

    // Separate brackets or slice elements: extract children first, then this part as pointer array
    let Expr::Array(array) = expr else {
        return Err(format!("Expected ArrayExpr for separate brackets, got {}", expr.kind()));
    };

    // For slice elements []T, the inner type is an array to be allocated separately
    let inner_type = inner_array(&ty.element)?;
    let mut child_ids: Vec<usize> = Vec::new();

    // Recursively collect children at depth+1
    for elem in &array.elements {
        let child_id = collect_parts(elem, &inner_type, depth + 1, Some(this_id), None, parts)?;
        child_ids.push(child_id);
    }

    // Add this part as a pointer array (depends on children)
    parts.push(SerializablePart {
        id: this_id,
        expr: expr.clone(),
        ty: ty.clone(),
        depth,
        parent_id,
        child_indices: child_ids,
        is_pointer_array: true,
        literal_id: if depth == 0 { literal_id.cloned() } else { None },
    });

    Ok(this_id)
}

// `sizes?.filter(s => s === '!' || s === '?').length ?? 0`
fn spec_count(sizes: &Option<Vec<ArraySize>>) -> i64 {
    sizes.as_ref().map_or(0, |sizes| sizes.iter().filter(|s| is_framing(**s)).count() as i64)
}

// `sizes?.some(s => typeof s === 'number') ?? false`
fn some_fixed(sizes: &Option<Vec<ArraySize>>) -> bool {
    sizes.as_ref().is_some_and(|sizes| sizes.iter().any(|s| s.fixed().is_some()))
}

// Sort score for parts - higher = process first
// Priority:
//   1. Non-pointer-arrays first (sorted by specifier count, more = higher)
//   2. Pointer arrays last (sorted by depth desc, then specifier count)
fn part_sort_score(part: &SerializablePart) -> i64 {
    let spec_count = spec_count(&part.ty.sizes);

    if part.is_pointer_array {
        // Pointer arrays come after ALL non-pointer-arrays
        // Among pointer arrays: deeper ones first (for nested separate brackets),
        // then by specifier count
        let has_fixed_size = some_fixed(&part.ty.sizes);
        let spec_score = if spec_count > 0 {
            10 + spec_count
        } else if has_fixed_size {
            1
        } else {
            0
        };
        return -10000 + part.depth as i64 * 100 + spec_score;
    }

    // Non-pointer-arrays: sort by specifier count (more = higher priority)
    if spec_count > 0 {
        return 1000 + spec_count;
    } else if some_fixed(&part.ty.sizes) {
        return 100;
    }
    0 // Slices
}

// Serialize parts in sorted order
fn serialize_sorted_parts(parts: &[SerializablePart], builder: &mut DataSectionBuilder) -> Packed<IndexMap<usize, DataRef>> {
    let mut ref_map: IndexMap<usize, DataRef> = IndexMap::default();

    // Sort by score descending
    let mut sorted: Vec<&SerializablePart> = parts.iter().collect();
    sorted.sort_by(|a, b| part_sort_score(b).cmp(&part_sort_score(a)));

    for part in sorted {
        let skip_dedup = is_mut_expr(&part.expr);
        if part.is_pointer_array {
            // Pointer array: look up child refs and encode
            let mut child_refs: Vec<DataRef> = Vec::new();
            for child_id in &part.child_indices {
                let Some(child_ref) = ref_map.get(child_id) else {
                    return Err(format!("Child {} not serialized before parent {}", child_id, part.id));
                };
                child_refs.push(*child_ref);
            }

            // Check if INNER type (children) are slices - determines if we store (ptr,len) pairs
            let children_are_slices = match &*part.ty.element {
                ResolvedType::Slice(_) => true,
                ResolvedType::Array(inner) => inner.sizes.as_ref().is_none_or(|sizes| sizes.is_empty()),
                _ => false,
            };
            let pointer_bytes = encode_pointer_array(&child_refs, &get_framings(&part.ty.sizes), children_are_slices);
            let reference = builder.intern_bytes(&pointer_bytes, skip_dedup, false);
            ref_map.insert(part.id, reference);
        } else {
            // Merged or leaf: serialize directly
            let reference = serialize_merged(&part.expr, &part.ty, builder, skip_dedup)?;
            ref_map.insert(part.id, reference);
        }
    }

    Ok(ref_map)
}

// (x) is x: parentheses around one expression parse as a group or a
// one-element tuple, and what is laid out is the expression inside.
fn ungroup(expr: &Expr) -> Expr {
    match expr {
        Expr::Group(g) => ungroup(&g.expr),
        Expr::Tuple(t) if t.elements.len() == 1 && t.elements[0].name.is_none() && t.elements[0].value.is_some() => ungroup(t.elements[0].value.as_ref().unwrap()),
        _ => expr.clone(),
    }
}

// `ungroup`, and through annotations: the literal an element is
fn unannotated(expr: &Expr) -> Expr {
    let mut e = ungroup(expr);
    while let Expr::Annotation(a) = &e {
        e = ungroup(&a.expr);
    }
    e
}

// Check if an expression has the mut flag (mutable data, skip deduplication)
fn is_mut_expr(expr: &Expr) -> bool {
    let marked = match expr {
        Expr::Literal(e) => e.mutable.get(),
        Expr::Array(e) => e.mutable.get(),
        Expr::Repeat(e) => e.mutable.get(),
        Expr::Tuple(e) => e.mutable.get(),
        _ => false,
    };
    if marked {
        return true;
    }
    if let Expr::Annotation(a) = expr {
        return is_mut_expr(&a.expr);
    }
    false
}

// A type's name is an identifier that starts with a capital letter: /^[A-Z]/
fn starts_capital(name: &str) -> bool {
    name.as_bytes().first().is_some_and(u8::is_ascii_uppercase)
}

// A part of a literal that is only known when the program runs: neither a
// literal nor a value the checker worked out. Codegen stores such parts into
// the literal's cell each time the literal is evaluated (emitRuntimeSlots),
// so a literal with one is a cell of its own: shared with an equal literal,
// it would hold the other's values.
fn has_runtime_part(expr: &Expr, builder: &DataSectionBuilder) -> bool {
    let e = unannotated(expr);
    let has_constant = |e: &Expr| builder.constants.is_some_and(|c| c.contains_key(&e.id()));
    match &e {
        Expr::Literal(_) => false,
        // A unit variant is its tag
        Expr::Ident(_) => !builder.variants.is_some_and(|v| v.contains_key(&e.id())) && !has_constant(&e),
        Expr::Array(a) => a.elements.iter().any(|element| has_runtime_part(element, builder)),
        Expr::Repeat(r) => has_runtime_part(&r.value, builder),
        Expr::Tuple(t) => t.elements.iter().any(|element| element.value.as_ref().is_none_or(|value| has_runtime_part(value, builder))),
        Expr::Call(call) => {
            let built = builder.built.and_then(|b| b.get(&call.id));
            if let Some(LoweredCall::Tuple(built)) = built {
                return has_runtime_part(&Expr::Tuple(built.clone()), builder);
            }
            if let Expr::Ident(callee) = &call.callee {
                if starts_capital(&callee.name) {
                    return call.args.iter().any(|arg| arg.value.as_ref().is_none_or(|value| has_runtime_part(value, builder)));
                }
            }
            !has_constant(&e)
        }
        _ => !has_constant(&e),
    }
}

// The bytes of a value the checker worked out, as an element or field of
// this type, or None when it has none there.
fn constant_bytes(value: &ComptimeValue, ty: &Ty, builder: &mut DataSectionBuilder) -> Packed<Option<Vec<u8>>> {
    let t = unwrap(ty);
    if let ComptimeValue::DataPtr { id } = value {
        let Some(data_ref) = builder.data_ref.clone() else { return Ok(None) };
        let Some(reference) = data_ref(builder, *id)? else { return Ok(None) };
        if let ResolvedType::Slice(s) = &*t {
            return Ok(Some(concat_bytes(&[serialize_i32(reference.ptr), serialize_i32(literal_length(&reference, &s.element))])));
        }
        return Ok(Some(serialize_i32(reference.ptr)));
    }
    Ok(match (value, &*t) {
        (ComptimeValue::Bool { value }, _) => Some(vec![if *value { 1 } else { 0 }]),
        (ComptimeValue::Int { value }, ResolvedType::Primitive(p)) => serialize_int(value, p.name.as_str()).or_else(|| serialize_float(bigint_to_number(value), p.name.as_str())),
        (ComptimeValue::Int { value }, ResolvedType::Pointer(_)) => serialize_int(value, "u32"),
        (ComptimeValue::Float { value, f32 }, ResolvedType::Primitive(p)) => serialize_float(if p.name == PrimitiveName::F32 { f32_of(*value, *f32) } else { *value }, p.name.as_str()),
        _ => None,
    })
}

/// Serialize a literal expression to bytes based on target type.
/// Handles both merged brackets (*[![!u8]] - single contiguous write) and
/// separate brackets (*[!*[!u8]] - depth-first with pointer arrays).
/// `expr` is the literal expression (LiteralExpr or ArrayExpr), `target_type`
/// the indexed type to serialize as, `builder` the data section builder for
/// interning. Gives a DataRef with pointer offset and length for codegen.
///
/// `child_refs` is a cell: laying the literal out may lay out the data it
/// names (`data_ref`), which writes to the same map.
pub fn serialize_literal(expr: &Expr, target_type: &ArrayRT, builder: &mut DataSectionBuilder, child_refs: Option<&RefCell<IndexMap<Offset, DataRef>>>, mutable: bool) -> Packed<DataRef> {
    let writable = mutable || is_mut_expr(expr);
    let skip_dedup = writable || has_runtime_part(expr, builder);
    if is_merged_brackets(target_type) || !is_array_or_slice(&target_type.element) {
        serialize_merged(expr, target_type, builder, skip_dedup)
    } else {
        serialize_separate(expr, target_type, builder, skip_dedup, child_refs, writable)
    }
}

// Serialize merged brackets (e.g., *[![!u8]]) - single contiguous write
fn serialize_merged(expr: &Expr, target_type: &ArrayRT, builder: &mut DataSectionBuilder, skip_dedup: bool) -> Packed<DataRef> {
    let bytes = build_merged_bytes(expr, target_type, builder)?;
    let optional = is_optional(&target_type.element);
    Ok(builder.intern_bytes(&bytes, skip_dedup, optional))
}

// Build the complete byte sequence for merged brackets
// Framing order: leftmost is outermost, rightmost is innermost
// e.g., [?,!]u8 means: ! applies to each element, ? applies to whole array
fn build_merged_bytes(expr: &Expr, target_type: &ArrayRT, builder: &mut DataSectionBuilder) -> Packed<Bytes> {
    let framings = get_framings(&target_type.sizes);
    let element_type = &target_type.element;

    match expr {
        // For single-element types (string literal, int array), serialize directly
        Expr::Literal(lit) => {
            let raw_bytes = bytes_of(&literal_to_bytes(lit, element_type)?);
            Ok(apply_framings(raw_bytes, &framings, get_element_size(element_type)))
        }

        // A number written with its type, laid out by itself (`data x: f64 =
        // 0.1:f32`, a def's value): as an element is, its value as the checker
        // worked it out where it did (the f32 nearest 0.1, widened)
        // So is a number negated (-z, for a `def z: f32 = 0`, is -0).
        Expr::Annotation(_) | Expr::Unary(_) => build_element_bytes(expr, element_type, &framings, builder),

        // For array expressions, serialize each element then apply outer framings
        Expr::Array(array) => {
            let mut element_parts: Vec<Bytes> = Vec::new();

            // Leftmost framing is outermost (applies to whole array)
            // Rightmost framings are innermost (apply to each element)
            let outer_framing = framings.first().copied();
            let inner_framings = if framings.is_empty() { &framings[..] } else { &framings[1..] };

            for elem in &array.elements {
                let elem_bytes = build_element_bytes(elem, element_type, inner_framings, builder)?;
                element_parts.push(elem_bytes);
            }

            // Concatenate all elements
            let combined = concat(&element_parts);

            // Apply outer framing (final terminator or prefix)
            if let Some(outer_framing) = outer_framing {
                return Ok(apply_framing(combined, outer_framing, get_element_size(element_type), element_parts.len() as u64));
            }
            Ok(combined)
        }

        // For repeat expressions [value; count], serialize value count times
        Expr::Repeat(repeat_expr) => {
            let count = get_repeat_count(repeat_expr, Some(builder))?;

            // Leftmost framing is outermost (applies to whole array)
            // Rightmost framings are innermost (apply to each element)
            let outer_framing = framings.first().copied();
            let inner_framings = if framings.is_empty() { &framings[..] } else { &framings[1..] };

            // Serialize the value once, and repeat it count times
            let elem_bytes = build_element_bytes(&repeat_expr.value, element_type, inner_framings, builder)?;
            let combined = repeat(&elem_bytes, count);

            // Apply outer framing (final terminator or prefix)
            if let Some(outer_framing) = outer_framing {
                return Ok(apply_framing(combined, outer_framing, get_element_size(element_type), count));
            }
            Ok(combined)
        }

        // A single tuple (data origin = (0.0, 0.0)): its fields, as for an element
        Expr::Tuple(_) if matches!(&*unwrap(element_type), ResolvedType::Tuple(_)) => build_element_bytes(expr, element_type, &[], builder),

        // Runtime expression — emit zero placeholder, filled at runtime
        _ => Ok(zeros_of(get_element_size(element_type))),
    }
}

// The elements of a tuple in the order of the fields they give: by position,
// or as the checker found them by name.
fn by_field(expr: &P<ast::TupleExpr>, builder: &DataSectionBuilder) -> Vec<Option<P<ast::Arg>>> {
    match builder.field_order.and_then(|f| f.get(&expr.id)) {
        Some(order) => order.iter().map(|element| expr.elements.get(*element).cloned()).collect(),
        None => expr.elements.iter().cloned().map(Some).collect(),
    }
}

// The expressions that give a struct's fields, in the order of the type, when
// `expr` writes the struct out: a tuple gives them by position, or by name
// where it has names, and so does a constructor, which the checker gives as
// the tuple of its arguments. Type names are the identifiers that start with
// a capital letter.
fn struct_field_values(expr: &Expr, field_count: usize, builder: &DataSectionBuilder) -> Option<Vec<Option<Expr>>> {
    // A type that is called: the checker gives its arguments as a tuple.
    let built = match expr {
        Expr::Call(call) => builder.built.and_then(|b| b.get(&call.id)),
        _ => None,
    };
    let expr = match built {
        Some(LoweredCall::Tuple(built)) => Expr::Tuple(built.clone()),
        _ => expr.clone(),
    };
    let args: Vec<Option<P<ast::Arg>>> = match &expr {
        Expr::Tuple(tuple) => by_field(tuple, builder),
        Expr::Call(call) if matches!(&call.callee, Expr::Ident(callee) if starts_capital(&callee.name)) => call.args.iter().cloned().map(Some).collect(),
        _ => return None,
    };
    Some((0..field_count).map(|i| args.get(i).and_then(|arg| arg.as_ref()).and_then(|arg| arg.value.clone())).collect())
}

// The bytes of one field of a struct. A slice or array-pointer field given as
// a literal points at that literal, which is laid out on its own.
fn build_field_bytes(expr: &Expr, field_type: &Ty, builder: &mut DataSectionBuilder) -> Packed<Bytes> {
    let t = unwrap(field_type);
    let lit = unannotated(expr);
    let string_length = match &lit {
        Expr::Literal(l) => match &l.value {
            LiteralValue::String { bytes } => Some(bytes.len() as u64),
            _ => None,
        },
        _ => None,
    };
    if string_length.is_some() || matches!(lit, Expr::Array(_) | Expr::Repeat(_)) {
        let count = match &lit {
            Expr::Array(a) => a.elements.len() as u64,
            Expr::Repeat(r) => get_repeat_count(r, Some(builder))?,
            _ => string_length.unwrap_or(0),
        };
        // A literal given for a mutable pointer or slice is a copy of its own.
        if let ResolvedType::Slice(s) = &*t {
            let target = ArrayRT { element: s.element.clone(), sizes: Some(vec![ArraySize::Fixed(count as f64)]) };
            let reference = serialize_literal(&lit, &target, builder, None, s.mutable)?;
            return Ok(bytes_of(&concat_bytes(&[serialize_i32(reference.ptr), serialize_i32(count as f64)])));
        }
        if let ResolvedType::Pointer(p) = &*t {
            let pointee = unwrap(&p.pointee);
            if let ResolvedType::Array(pointee) = &*pointee {
                // A many-pointer has no count of its own: the literal's.
                let target = if pointee.sizes.is_none() { ArrayRT { element: pointee.element.clone(), sizes: Some(vec![ArraySize::Fixed(count as f64)]) } } else { pointee.clone() };
                return Ok(bytes_of(&serialize_i32(serialize_literal(&lit, &target, builder, None, p.mutable)?.ptr)));
            }
        }
    }
    build_element_bytes(expr, field_type, &[], builder)
}

// Build bytes for a single element with inner framings
// Framings are ordered: leftmost is outermost, rightmost is innermost
fn build_element_bytes(expr: &Expr, element_type: &Ty, framings: &[ArraySize], builder: &mut DataSectionBuilder) -> Packed<Bytes> {
    // Unwrap AnnotationExpr (e.g., 0:u32 in [0:u32;12]), unless the checker
    // worked out its value: 0.1:f32 is the f32 nearest 0.1, also in an f64.
    if let Expr::Annotation(annotation) = expr {
        let constant = builder.constants.and_then(|c| c.get(&annotation.id)).cloned();
        if let Some(constant) = constant {
            if let Some(bytes) = constant_bytes(&constant, element_type, builder)? {
                return Ok(apply_framings(bytes_of(&bytes), framings, get_element_size(&unwrap(element_type))));
            }
        }
        return build_element_bytes(&annotation.expr, element_type, framings, builder);
    }
    // A name, or a reference to a type declared further down (also where a
    // type refers to itself), is laid out as the type it names.
    let element_type = &unwrap(element_type);
    if framings.is_empty() && is_none(expr, element_type, builder) {
        return Ok(zeros_of(8));
    }

    // An element that is a pointer to an array, given as a literal
    // (*[2]*[3]i32 = [[1, 2, 3], [4, 5, 6]], *[2][*]u8 = ["ab", "cd"]): the
    // literal is laid out apart, and the element is its address, as a field's.
    let lit = unannotated(expr);
    let laid_out = match &lit {
        Expr::Literal(l) => matches!(l.value, LiteralValue::String { .. }),
        Expr::Array(_) | Expr::Repeat(_) => true,
        _ => false,
    };
    if let ResolvedType::Pointer(pointer) = &**element_type {
        if matches!(&*pointer.pointee, ResolvedType::Array(_)) && laid_out {
            let address = build_field_bytes(&lit, element_type, builder)?;
            return Ok(if framings.is_empty() { address } else { apply_framings(address, framings, 4) });
        }
    }

    match expr {
        Expr::Literal(literal) => {
            // If elementType is a slice, we need to unwrap it to get the actual element type
            // for serialization. This happens when a literal is used where a slice is expected.
            let actual_type = match &**element_type {
                ResolvedType::Slice(s) => unwrap(&s.element),
                _ => element_type.clone(),
            };
            let raw_bytes = bytes_of(&literal_to_bytes(literal, &actual_type)?);
            if framings.is_empty() {
                return Ok(raw_bytes);
            }
            // Apply framings - for a single literal, apply all framings
            return Ok(apply_framings(raw_bytes, framings, get_element_size(&actual_type)));
        }

        Expr::Array(array) => {
            let mut parts: Vec<Bytes> = Vec::new();
            let inner_element_type = array_element_type(element_type);

            if !framings.is_empty() {
                let outer_framing = framings[0];
                let inner_framings = &framings[1..];
                for elem in &array.elements {
                    parts.push(build_element_bytes(elem, &inner_element_type, inner_framings, builder)?);
                }
                let combined = concat(&parts);
                return Ok(apply_framing(combined, outer_framing, get_element_size(&inner_element_type), parts.len() as u64));
            }

            for elem in &array.elements {
                parts.push(build_element_bytes(elem, &inner_element_type, &[], builder)?);
            }
            return Ok(concat(&parts));
        }

        Expr::Repeat(repeat_expr) => {
            // [value; count] - repeat the value bytes count times
            // If elementType is a slice, unwrap it for the inner elements
            let inner_element_type = array_element_type(element_type);
            let inner_framings = if framings.is_empty() { framings } else { &framings[1..] };
            let value_bytes = build_element_bytes(&repeat_expr.value, &inner_element_type, inner_framings, builder)?;
            let count = get_repeat_count(repeat_expr, Some(builder))?;
            let combined = repeat(&value_bytes, count);
            if !framings.is_empty() {
                return Ok(apply_framing(combined, framings[0], get_element_size(&inner_element_type), count));
            }
            return Ok(combined);
        }

        _ => {}
    }

    // (x) is grouping: the element itself, whatever its type is.
    let structure = unwrap(element_type);
    let inner = ungroup(expr);
    if inner.id() != expr.id() {
        return build_element_bytes(&inner, element_type, framings, builder);
    }

    // A value the checker worked out: 1 + 1, sizeof(u64), ~0, a def, data.
    let constant = builder.constants.and_then(|c| c.get(&expr.id())).cloned();
    if let Some(constant) = constant {
        if let Some(bytes) = constant_bytes(&constant, element_type, builder)? {
            return Ok(apply_framings(bytes_of(&bytes), framings, get_element_size(element_type)));
        }
    }

    // A slice written as its two parts, (ptr, len).
    if let (ResolvedType::Slice(_), Some(pair)) = (&*structure, slice_pair(expr)) {
        return slice_pair_bytes(pair, &structure, builder);
    }

    // A variant: its tag, its payload's fields as a struct's are laid out,
    // and zeros for the padding (reference 2.9). One only known when the
    // program runs stays zero here, and is stored when it runs.
    if let ResolvedType::Enum(e) = &*structure {
        let layout = enum_layout(e);
        let k = builder.variants.and_then(|v| v.get(&expr.id())).copied();
        let (Some(layout), Some(k)) = (layout, k) else {
            return Ok(zeros_of(byte_size(&structure).unwrap_or(0.0) as u64));
        };
        let mut tag = vec![0u8; layout.tag_bytes as usize];
        for (i, byte) in tag.iter_mut().enumerate() {
            *byte = ((k as u32 as i32) >> (8 * i as u32 % 32) & 0xff) as u8;
        }
        let mut parts: Vec<Bytes> = vec![bytes_of(&tag)];
        let fields = e.variants[k].fields.clone().unwrap_or_default();
        let payload = match expr {
            Expr::Call(call) => builder.payloads.and_then(|p| p.get(&call.id)).cloned(),
            _ => None,
        };
        let mut size = layout.tag_bytes as f64;
        if let Some(payload) = payload {
            for (i, arg) in by_field(&payload, builder).into_iter().enumerate() {
                let Some(f) = fields.get(i) else { continue };
                parts.push(match arg.and_then(|arg| arg.value.clone()) {
                    Some(value) => build_field_bytes(&value, &f.ty, builder)?,
                    None => zeros_of(byte_size(&f.ty).unwrap_or(0.0) as u64),
                });
                size += byte_size(&f.ty).unwrap_or(0.0);
            }
        }
        parts.push(zeros_of((layout.size - size) as u64));
        return Ok(apply_framings(concat(&parts), framings, layout.size as u64));
    }

    // A struct written out, as a tuple or a constructor: its fields one after
    // another, as they lie in memory. A field only known when the program runs
    // stays zero here.
    if let ResolvedType::Tuple(tuple) = &*structure {
        if let Some(values) = struct_field_values(expr, tuple.fields.len(), builder) {
            let mut parts: Vec<Bytes> = Vec::new();
            for (i, f) in tuple.fields.iter().enumerate() {
                parts.push(match &values[i] {
                    Some(value) => build_field_bytes(value, &f.ty, builder)?,
                    None => zeros_of(byte_size(&f.ty).unwrap_or(0.0) as u64),
                });
            }
            return Ok(concat(&parts));
        }
    }

    // Runtime expressions (calls, identifiers, etc.) — emit zero placeholder
    // The actual value will be filled in at runtime via i32.store
    if let Some(size) = byte_size(element_type) {
        return Ok(zeros_of(size as u64));
    }
    Ok(zeros_of(8)) // default: ptr + len for slice
}

// (ptr, len) where a slice is expected is that slice, built from its parts.
fn slice_pair(expr: &Expr) -> Option<&P<ast::TupleExpr>> {
    match expr {
        Expr::Tuple(t) if t.elements.len() == 2 => Some(t),
        _ => None,
    }
}

// The eight bytes of a slice given as (ptr, len): the address, a number or a
// literal that is laid out on its own, and the count of elements. A part only
// known when the program runs stays zero here.
/// `ty` is a slice.
fn slice_pair_bytes(expr: &P<ast::TupleExpr>, ty: &Ty, builder: &mut DataSectionBuilder) -> Packed<Bytes> {
    let ResolvedType::Slice(slice) = &**ty else { unreachable!("slice_pair_bytes of a type that is no slice") };
    let parts: Vec<Option<Expr>> = by_field(expr, builder).into_iter().map(|part| part.and_then(|part| part.value.clone())).collect();
    let ptr = parts.first().cloned().flatten();
    let len = parts.get(1).cloned().flatten();
    let ptr_bytes = match ptr {
        Some(ptr) => build_field_bytes(&ptr, &many_pointer(slice.element.clone(), slice.mutable), builder)?,
        None => zeros_of(4),
    };
    let len_bytes = match len {
        Some(len) => build_element_bytes(&len, &primitive(PrimitiveName::U32, None), &[], builder)?,
        None => zeros_of(4),
    };
    Ok(concat(&[ptr_bytes, len_bytes]))
}

// What the elements of an array literal are, for a target that is a slice or a
// fixed array ([N]T, as a field of a struct); anything else is the leaf type
// of merged brackets, which nested literals share.
fn array_element_type(written: &Ty) -> Ty {
    let ty = unwrap(written);
    match &*ty {
        ResolvedType::Slice(s) => s.element.clone(),
        ResolvedType::Array(a) if is_value_array(a) => a.element.clone(),
        _ => ty.clone(),
    }
}

/// How many elements a literal has, from the reference to it. A reference
/// counts bytes, except for a literal that is an array of pointers to its own
/// literals (separate brackets), where it already counts elements.
pub fn literal_length(reference: &DataRef, written: &Ty) -> f64 {
    let element = unwrap(written);
    if is_array_or_slice(&element) {
        return reference.len;
    }
    match byte_size(&element) {
        // `size ? ref.len / size : ref.len`: no size, or none of 0
        Some(size) if size != 0.0 && !size.is_nan() => reference.len / size,
        _ => reference.len,
    }
}

// Serialize separate brackets (e.g., [!][!]u8) - depth-first with pointer arrays
fn serialize_separate(
    expr: &Expr,
    target_type: &ArrayRT,
    builder: &mut DataSectionBuilder,
    skip_dedup: bool,
    refs_map: Option<&RefCell<IndexMap<Offset, DataRef>>>,
    writable: bool,
) -> Packed<DataRef> {
    // [row; n] is n rows, each laid out like a row written out.
    let elements: Vec<Expr> = match expr {
        Expr::Repeat(r) => {
            let count = get_repeat_count(r, Some(builder))?;
            (0..count).map(|_| r.value.clone()).collect()
        }
        Expr::Array(a) => a.elements.clone(),
        _ => return Err(format!("Expected ArrayExpr for separate brackets, got {}", expr.kind())),
    };

    let elem = &target_type.element;
    let elem_slice = match &**elem {
        ResolvedType::Slice(s) => Some(s),
        _ => None,
    };
    let inner_type = inner_array(elem)?;
    // A many-pointer to arrays ([*][M]T, [*][!]T) is a table like *[N][M]T:
    // its elements are row pointers, not (ptr, len) pairs.
    let rows = is_row_array(elem);
    let mut child_refs: Vec<DataRef> = Vec::new();
    // The elements given as (ptr, len): what they hold is what was written.
    let mut pairs: Vec<bool> = Vec::new();

    // The rows of a mutable table, or of a mutable pointer to framed arrays, are
    // written through it, and the elements of a slice of mutable slices through
    // themselves: each is its own, shared with no other data.
    let mutable_children = match elem_slice {
        Some(s) => s.mutable,
        None => writable,
    };
    for element in &elements {
        let child = ungroup(element);
        if is_none(&child, elem, builder) {
            child_refs.push(DataRef { ptr: 0.0, len: 0.0 });
            pairs.push(true);
        } else if is_serializable_expr(&child) {
            let reference = serialize_literal(&child, &inner_type, builder, None, mutable_children)?;
            child_refs.push(reference);
            pairs.push(false);
            if let Some(refs_map) = refs_map {
                if child.span().start != 0 {
                    refs_map.borrow_mut().insert(child.span().start, reference);
                }
            }
        } else if let (Some(_), Some(pair)) = (elem_slice, slice_pair(&child)) {
            let pair = written(&slice_pair_bytes(pair, elem, builder)?);
            let word = |at: usize| u32::from_le_bytes([pair[at], pair[at + 1], pair[at + 2], pair[at + 3]]) as f64;
            child_refs.push(DataRef { ptr: word(0), len: word(4) });
            pairs.push(true);
        } else if let Some(ComptimeValue::DataPtr { id }) = constant_of(&child, builder) {
            // The name of other data: its place, and for a slice its length.
            let reference = match builder.data_ref.clone() {
                Some(data_ref) => data_ref(builder, id)?,
                None => None,
            };
            child_refs.push(reference.unwrap_or(DataRef { ptr: 0.0, len: 0.0 }));
            pairs.push(false);
        } else {
            child_refs.push(DataRef { ptr: 0.0, len: 0.0 });
            pairs.push(false);
        }
    }

    let is_slice = elem_slice.is_some() || (!rows && target_type.sizes.as_ref().is_none_or(|sizes| sizes.is_empty()));
    // A (ptr, len) element holds its child's length in elements, not bytes.
    let element_refs: Vec<DataRef> = if is_slice {
        child_refs.iter().zip(&pairs).map(|(reference, pair)| if *pair { *reference } else { DataRef { ptr: reference.ptr, len: literal_length(reference, &inner_type.element) } }).collect()
    } else {
        child_refs.clone()
    };
    let pointer_bytes = encode_pointer_array(&element_refs, &get_framings(&target_type.sizes), is_slice);

    let optional = is_optional(&target_type.element);
    let reference = builder.intern_bytes(&pointer_bytes, skip_dedup, optional);
    Ok(DataRef { ptr: reference.ptr, len: child_refs.len() as f64 })
}

// 0 where an optional slice is wanted: none, a pointer and a length of 0.
fn is_none(expr: &Expr, ty: &Ty, builder: &DataSectionBuilder) -> bool {
    let t = unwrap(ty);
    match &*t {
        ResolvedType::Slice(s) if s.optional => {}
        _ => return false,
    }
    let e = unannotated(expr);
    if let Expr::Literal(lit) = &e {
        return matches!(&lit.value, LiteralValue::Int { value, .. } if value.is_zero());
    }
    matches!(constant_of(&e, builder), Some(ComptimeValue::Int { value }) if value.is_zero())
}

// The value the checker worked out for an element, through an annotation.
fn constant_of(expr: &Expr, builder: &DataSectionBuilder) -> Option<ComptimeValue> {
    let e = unannotated(expr);
    builder.constants.and_then(|c| c.get(&e.id())).cloned()
}

fn is_serializable_expr(expr: &Expr) -> bool {
    match expr {
        Expr::Literal(_) | Expr::Array(_) | Expr::Repeat(_) => true,
        Expr::Annotation(a) => is_serializable_expr(&a.expr),
        _ => false,
    }
}

// Encode an array of DataRefs as a pointer array
fn encode_pointer_array(refs: &[DataRef], framings: &[ArraySize], is_slice: bool) -> Bytes {
    let mut parts: Vec<Vec<u8>> = Vec::new();

    if is_slice {
        // Slice of slices: each element is (ptr, len) pair
        for reference in refs {
            parts.push(serialize_i32(reference.ptr));
            parts.push(serialize_i32(reference.len));
        }
    } else {
        // Pointer array: just pointers
        for reference in refs {
            parts.push(serialize_i32(reference.ptr));
        }
    }

    let combined = bytes_of(&concat_bytes(&parts));

    // Apply framings (e.g., null terminator for !)
    if let Some(framing) = framings.last() {
        // For pointer arrays, element size is 4 (i32 pointer) or 8 (slice pair)
        let elem_size = if is_slice { 8 } else { 4 };
        return apply_framing(combined, *framing, elem_size, refs.len() as u64);
    }

    combined
}

// Convert a literal expression to raw bytes based on element type
fn literal_to_bytes(expr: &ast::LiteralExpr, written: &Ty) -> Packed<Vec<u8>> {
    let element_type = unwrap(written);

    match &expr.value {
        LiteralValue::String { bytes } => Ok(bytes.to_vec()),

        LiteralValue::Int { value, .. } => {
            if let ResolvedType::Primitive(p) = &*element_type {
                // An integer literal can be a float element: [1:f64, 2, 3].
                if let Some(bytes) = serialize_int(value, p.name.as_str()).or_else(|| serialize_float(bigint_to_number(value), p.name.as_str())) {
                    return Ok(bytes);
                }
            }
            // Default comptime_int to i32
            if let ResolvedType::ComptimeInt(_) = &*element_type {
                if let Some(bytes) = serialize_int(value, "i32") {
                    return Ok(bytes);
                }
            }
            // A pointer given as a number is that address: four bytes in memory.
            if let ResolvedType::Pointer(_) = &*element_type {
                if let Some(bytes) = serialize_int(value, "u32") {
                    return Ok(bytes);
                }
            }
            Err(format!("Cannot serialize int literal to type {}", element_type.kind()))
        }

        LiteralValue::Float { value, f32 } => {
            if let ResolvedType::Primitive(p) = &*element_type {
                // An f32 is the one nearest the decimals written (f32Of)
                if let Some(bytes) = serialize_float(if p.name == PrimitiveName::F32 { f32_of(*value, *f32) } else { *value }, p.name.as_str()) {
                    return Ok(bytes);
                }
            }
            // Default comptime_float to f64
            if let ResolvedType::ComptimeFloat(_) = &*element_type {
                if let Some(bytes) = serialize_float(*value, "f64") {
                    return Ok(bytes);
                }
            }
            Err(format!("Cannot serialize float literal to type {}", element_type.kind()))
        }

        LiteralValue::Bool { value } => Ok(vec![if *value { 1 } else { 0 }]),
    }
}

// Apply all framings to bytes (inside-out order)
fn apply_framings(bytes: Bytes, framings: &[ArraySize], element_size: u64) -> Bytes {
    let mut result = bytes;
    for framing in framings {
        result = apply_framing(result, *framing, element_size, 0);
    }
    result
}

// Apply a single framing to bytes
// Framing is '!' (null-terminated) or '?' (LEB128 prefix)
fn apply_framing(bytes: Bytes, framing: ArraySize, element_size: u64, count: u64) -> Bytes {
    match framing {
        // Null terminator: append zeros of element width
        ArraySize::Null => Bytes { head: bytes.head, zeros: bytes.zeros + element_size },

        ArraySize::Prefix => {
            // Length/count prefix (always LEB128)
            let prefix_bytes = encode_leb128((if count != 0 { count } else { size_of(&bytes) }) as u32);
            concat(&[bytes_of(&prefix_bytes), bytes])
        }

        // Other sizes (numbers, '_') don't modify the bytes
        _ => bytes,
    }
}

// Get the byte size of an element type (for null terminators): a *[!]T ends
// at its first element whose bytes are all zero, so the terminator is one
// whole element, a struct's or a slice's too.
fn get_element_size(written: &Ty) -> u64 {
    let ty = unwrap(written);
    match &*ty {
        ResolvedType::Tuple(_) | ResolvedType::Slice(_) => byte_size(&ty).map_or(1, |size| size as u64),
        ResolvedType::Primitive(p) => match p.name {
            PrimitiveName::I8 | PrimitiveName::U8 | PrimitiveName::Bool => 1,
            PrimitiveName::I16 | PrimitiveName::U16 => 2,
            PrimitiveName::I32 | PrimitiveName::U32 | PrimitiveName::F32 => 4,
            PrimitiveName::I64 | PrimitiveName::U64 | PrimitiveName::F64 => 8,
            // Default to 1 byte
            _ => 1,
        },
        // For pointer types (nested indexed), pointers are 4 bytes (i32)
        ResolvedType::Array(_) | ResolvedType::Pointer(_) => 4,
        // Default to 1 byte
        _ => 1,
    }
}

// === Standalone Data Layout API ===

/// Input for a qualified literal to be laid out
#[derive(Clone, Debug)]
pub struct QualifiedLiteral {
    /// The literal value (string bytes, number array, nested arrays)
    pub value: LiteralValueTree,
    /// The target indexed type (determines encoding): an array type
    pub ty: Ty,
    /// Optional explicit address (for memory block entries)
    pub address: Option<u64>,
    /// Optional identifier for tracking (e.g., AST offset or label)
    pub id: Option<LiteralId>,
}

/// Literal value types (TypeScript `LiteralValue`, which is the AST's name
/// for another thing here)
#[derive(Clone, Debug)]
pub enum LiteralValueTree {
    /// String literal or raw bytes
    Bytes { data: Rc<[u8]> },
    /// Integer array
    Ints { data: Vec<BigInt> },
    /// Float array
    Floats { data: Vec<f64> },
    /// Nested array
    Nested { elements: Vec<LiteralValueTree> },
}

// Convert LiteralValue to mock AST.Expr for use with serializeLiteral
fn literal_value_to_expr(value: &LiteralValueTree) -> Expr {
    let span = Span { start: 0, end: 0 };
    let literal = |value: LiteralValue| Expr::Literal(Rc::new(ast::LiteralExpr { id: fresh_id(), span, value, quoted: false, param: None, mutable: Cell::new(false), data_id: Cell::new(None) }));
    let array = |elements: Vec<Expr>| Expr::Array(Rc::new(ast::ArrayExpr { id: fresh_id(), span, elements, template: false, mutable: Cell::new(false), data_id: Cell::new(None) }));

    match value {
        LiteralValueTree::Bytes { data } => literal(LiteralValue::String { bytes: data.clone() }),
        LiteralValueTree::Ints { data } => {
            if data.len() == 1 {
                return literal(LiteralValue::Int { value: data[0].clone(), radix: 10 });
            }
            array(data.iter().map(|v| literal(LiteralValue::Int { value: v.clone(), radix: 10 })).collect())
        }
        LiteralValueTree::Floats { data } => {
            if data.len() == 1 {
                return literal(LiteralValue::Float { value: data[0], f32: None });
            }
            array(data.iter().map(|v| literal(LiteralValue::Float { value: *v, f32: None })).collect())
        }
        LiteralValueTree::Nested { elements } => array(elements.iter().map(literal_value_to_expr).collect()),
    }
}

/// Result of laying out literals
#[derive(Clone, Debug)]
pub struct DataLayout {
    /// Map from input id → DataRef
    pub refs: IndexMap<LiteralId, DataRef>,
    /// All data entries sorted by offset
    pub entries: Vec<DataEntry>,
    /// Total size of data section
    pub total_size: u64,
    /// Errors encountered
    pub errors: Vec<String>,
}

// The array a literal is laid out as (`lit.type`, an ArrayRT)
fn target_array(ty: &Ty) -> Packed<&ArrayRT> {
    ty.as_array().ok_or_else(|| format!("a literal is laid out as an array type, not as {}", ty.kind()))
}

/// Lay out a list of qualified literals into a data section.
/// Handles both explicit (user-specified address) and auto (interned) literals.
///
/// Algorithm:
/// 1. Explicit literals placed at their specified addresses
/// 2. Check for overlapping explicit entries (reports errors)
/// 3. Auto literals interned after explicit entries end
///
/// Gives a DataLayout with refs, entries, total size, and any errors.
pub fn layout_literals(literals: &[QualifiedLiteral]) -> Packed<DataLayout> {
    let mut builder = DataSectionBuilder::new();
    let mut refs: IndexMap<LiteralId, DataRef> = IndexMap::default();
    let mut explicit_entries: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    // Separate explicit (addressed) and auto literals
    let explicit = literals.iter().filter(|lit| lit.address.is_some());
    let auto = literals.iter().filter(|lit| lit.address.is_none());

    // Handle explicit entries first - serialize and place at specified address
    for lit in explicit {
        let address = lit.address.unwrap(); // filtered above
        let expr = literal_value_to_expr(&lit.value);
        // Use a temporary builder to get the bytes
        let mut temp_builder = DataSectionBuilder::new();
        serialize_literal(&expr, target_array(&lit.ty)?, &mut temp_builder, None, false)?;
        let temp_section = temp_builder.result();
        let bytes = temp_section.entries.first().map(DataEntry::bytes).unwrap_or_default();

        if let Some(id) = &lit.id {
            refs.insert(id.clone(), DataRef { ptr: address as f64, len: bytes.len() as f64 });
        }
        explicit_entries.push((address, bytes));
    }

    // Check for overlapping explicit entries
    let mut sorted_explicit: Vec<&(u64, Vec<u8>)> = explicit_entries.iter().collect();
    sorted_explicit.sort_by(|a, b| a.0.cmp(&b.0));
    for pair in sorted_explicit.windows(2) {
        let (current, next) = (pair[0], pair[1]);
        let current_end = current.0 + current.1.len() as u64;
        if current_end > next.0 {
            errors.push(format!("data at offset {} overlaps entry at {} (ends at {})", next.0, current.0, current_end));
        }
    }

    // Set auto data to start after explicit entries
    let mut max_explicit_end = 0u64;
    for (offset, bytes) in &explicit_entries {
        let end = offset + bytes.len() as u64;
        if end > max_explicit_end {
            max_explicit_end = end;
        }
    }
    builder.set_auto_data_start(max_explicit_end);

    // Reset part ID counter for this layout
    PART_ID_COUNTER.with(|c| c.set(0));

    // Collect all parts from all auto literals (including nested children)
    let mut all_parts: Vec<SerializablePart> = Vec::new();
    let mut top_level_part_ids: IndexMap<LiteralId, usize> = IndexMap::default(); // literalId -> partId

    for lit in auto {
        let expr = literal_value_to_expr(&lit.value);
        let part_id = collect_parts(&expr, target_array(&lit.ty)?, 0, None, lit.id.as_ref(), &mut all_parts)?;
        if let Some(id) = &lit.id {
            top_level_part_ids.insert(id.clone(), part_id);
        }
    }

    // Sort and serialize all parts globally
    let part_refs = serialize_sorted_parts(&all_parts, &mut builder)?;

    // Map top-level part refs back to literal IDs
    for (lit_id, part_id) in &top_level_part_ids {
        if let Some(reference) = part_refs.get(part_id) {
            refs.insert(lit_id.clone(), *reference);
        }
    }

    // Combine explicit and auto entries
    let section = builder.result();
    let mut all_entries: Vec<DataEntry> = explicit_entries.iter().map(|(offset, bytes)| data_entry(&bytes_of(bytes), *offset, true)).collect();
    all_entries.extend(section.entries);
    all_entries.sort_by(|a, b| a.offset.cmp(&b.offset));

    // Calculate total size (max of explicit end and auto end)
    let total_size = max_explicit_end.max(section.total_size);

    errors.extend(section.errors);
    Ok(DataLayout { refs, entries: all_entries, total_size, errors })
}

// === Data Section Building from Checker Literals ===

/// Result of building the data section
pub struct DataSectionResult<'a> {
    pub data_builder: DataSectionBuilder<'a>,
    /// AST offset → DataRef
    pub literal_refs: IndexMap<Offset, DataRef>,
}

/// `build_program_data_section`'s result: one map of literal refs for each
/// source, in their order
pub struct ProgramDataSection<'a> {
    pub data_builder: DataSectionBuilder<'a>,
    pub literal_refs: Vec<IndexMap<Offset, DataRef>>,
}

/// The literals of one module, with the types its checker gave them. A
/// literal is known by where it is in its module's source (in an instance of a
/// generic, a private offset of that module), so the same id in two modules is
/// two literals.
pub struct LiteralSource<'a> {
    pub literals: Vec<PendingLiteral>,
    pub types: &'a IndexMap<String, Ty>,
}

#[derive(Clone, Copy, Default)]
pub struct DataSectionOptions<'a> {
    pub tolerant: bool,
    pub calls: Option<&'a IndexMap<NodeId, LoweredCall>>,
    pub constants: Option<&'a IndexMap<NodeId, ComptimeValue>>,
    pub field_order: Option<&'a IndexMap<NodeId, Vec<usize>>>,
    /// Whether a literal, by its source and its id, is laid out after all the
    /// others: in a test build, what only the tests use (see literalFates)
    pub late: Option<&'a dyn Fn(usize, Offset) -> bool>,
    pub variants: Option<&'a IndexMap<NodeId, usize>>,
    pub payloads: Option<&'a IndexMap<NodeId, P<ast::TupleExpr>>>,
}

/// Build the data section from pending literals collected during type checking.
/// Serialization types are looked up from the types map at type_key(id, "DataTarget").
pub fn build_data_section<'a>(literals: &[PendingLiteral], types: &IndexMap<String, Ty>, options: DataSectionOptions<'a>) -> Packed<DataSectionResult<'a>> {
    let ProgramDataSection { data_builder, mut literal_refs } = build_program_data_section(&[LiteralSource { literals: literals.to_vec(), types }], options)?;
    Ok(DataSectionResult { data_builder, literal_refs: literal_refs.swap_remove(0) })
}

// A literal with the type it is laid out as
struct Pending {
    id: Offset,
    expr: Expr,
    source: usize,
    // The type at type_key(id, "DataTarget"): an array type
    ty: Ty,
}

// What laying the literals of a program out shares (the closures of
// buildProgramDataSection)
struct Layout {
    tolerant: bool,
    with_types: Vec<Pending>,
    // Each module's literals by id (an index into `with_types`)
    by_id: Vec<IndexMap<Offset, usize>>,
    done: RefCell<HashSet<usize>>,
    literal_refs: Vec<RefCell<IndexMap<Offset, DataRef>>>,
    // The module of the literal being laid out: TypeScript sets
    // `dataBuilder.dataRef` to a closure over it, and back after
    source: Cell<Option<usize>>,
}

impl Layout {
    fn lay_out(&self, builder: &mut DataSectionBuilder, index: usize) -> Packed<()> {
        if !self.done.borrow_mut().insert(index) {
            return Ok(());
        }
        let lit = &self.with_types[index];
        let refs = &self.literal_refs[lit.source];
        let outer = self.source.replace(Some(lit.source));
        let laid = target_array(&lit.ty).and_then(|ty| serialize_literal(&lit.expr, ty, builder, Some(refs), false));
        self.source.set(outer);
        match laid {
            Ok(reference) => {
                refs.borrow_mut().insert(lit.id, reference);
                Ok(())
            }
            // Laying a literal out takes for granted that it passed the checker. In
            // a module that didn't (the editor asks for metadata as it is typed), a
            // literal with an element of the wrong type has no layout: it is left
            // without an address, and the others keep theirs.
            Err(_) if self.tolerant => Ok(()),
            Err(e) => Err(e),
        }
    }

    // `dataBuilder.dataRef` while a literal is laid out
    fn data_ref(&self, builder: &mut DataSectionBuilder, id: Offset) -> Packed<Option<DataRef>> {
        let Some(source) = self.source.get() else { return Ok(None) };
        if let Some(target) = self.by_id[source].get(&id).copied() {
            if !self.done.borrow().contains(&target) {
                self.lay_out(builder, target)?;
            }
        }
        Ok(self.literal_refs[source].borrow().get(&id).copied())
    }
}

/// One data section for the literals of several modules. Each module gets its
/// own map from its literal ids to their places in the section, in the order
/// of `sources`: ids are only unique within a module.
pub fn build_program_data_section<'a>(sources: &[LiteralSource<'_>], options: DataSectionOptions<'a>) -> Packed<ProgramDataSection<'a>> {
    let mut data_builder = DataSectionBuilder::new();
    data_builder.built = options.calls;
    data_builder.constants = options.constants;
    data_builder.field_order = options.field_order;
    data_builder.variants = options.variants;
    data_builder.payloads = options.payloads;
    // Address 0 means "none" for optional pointers and slices, so program data
    // never starts there: the first 8 bytes stay unused, keeping 8-byte alignment.
    data_builder.set_auto_data_start(NULL_PAGE);

    // Resolve serialization types from each module's types map
    let mut with_types: Vec<Pending> = Vec::new();
    for (i, source) in sources.iter().enumerate() {
        for lit in &source.literals {
            if let Some(ty) = source.types.get(&type_key(lit.id, "DataTarget")) {
                with_types.push(Pending { id: lit.id, expr: lit.expr.clone(), source: i, ty: ty.clone() });
            }
        }
    }

    // Each module's literals by id, for the data a literal names, which is
    // laid out before it when it isn't yet. Data can only name data declared
    // before it, so this never comes back to a literal being laid out.
    let mut by_id: Vec<IndexMap<Offset, usize>> = sources.iter().map(|_| IndexMap::default()).collect();
    for (index, lit) in with_types.iter().enumerate() {
        by_id[lit.source].entry(lit.id).or_insert(index);
    }

    // Sort by priority for better deduplication
    // Priority: more specifiers > fixed-size > slices
    let mut sorted: Vec<usize> = (0..with_types.len()).collect();
    sorted.sort_by(|a, b| literal_sort_score(&with_types[*b].ty).cmp(&literal_sort_score(&with_types[*a].ty)));
    let late: Vec<bool> = sorted.iter().map(|index| options.late.is_some_and(|late| late(with_types[*index].source, with_types[*index].id))).collect();

    let layout = Rc::new(Layout {
        tolerant: options.tolerant,
        with_types,
        by_id,
        done: RefCell::new(HashSet::default()),
        literal_refs: sources.iter().map(|_| RefCell::new(IndexMap::default())).collect(),
        source: Cell::new(None),
    });
    let shared = layout.clone();
    data_builder.data_ref = Some(Rc::new(move |builder: &mut DataSectionBuilder<'a>, id: Offset| shared.data_ref(builder, id)));

    // Serialize each literal, those laid out late after all the others
    let mut laid: Packed<()> = Ok(());
    for (index, late) in sorted.iter().zip(&late) {
        if !late && laid.is_ok() {
            laid = layout.lay_out(&mut data_builder, *index);
        }
    }
    for index in &sorted {
        if laid.is_ok() {
            laid = layout.lay_out(&mut data_builder, *index);
        }
    }
    data_builder.data_ref = None;
    laid?;

    let literal_refs = layout.literal_refs.iter().map(RefCell::take).collect();
    Ok(ProgramDataSection { data_builder, literal_refs })
}

// Sorting score for literals - higher = process first
// Priority: specifiers (terminators/prefixes) > fixed-size > slices
fn literal_sort_score(ty: &Ty) -> i64 {
    let Some(ty) = ty.as_array() else { return 0 };
    let max_specs = max_specifiers_in_bracket(ty);
    if max_specs > 0 {
        return 1000 + max_specs; // Has specifiers - highest priority
    }
    if has_fixed_size(ty) {
        return 100; // Fixed-size arrays
    }
    0 // Slices (fat-pointers)
}

// Max specifiers in any single bracket level
// Merged brackets like *[![!u8]] have 2, separate *[!*[!u8]] has max 1
fn max_specifiers_in_bracket(ty: &ArrayRT) -> i64 {
    let this_level = spec_count(&ty.sizes);
    if let ResolvedType::Array(element) = &*ty.element {
        return this_level.max(max_specifiers_in_bracket(element));
    }
    this_level
}

// Check if any level has a fixed size
fn has_fixed_size(ty: &ArrayRT) -> bool {
    if some_fixed(&ty.sizes) {
        return true;
    }
    if let ResolvedType::Array(element) = &*ty.element {
        return has_fixed_size(element);
    }
    false
}

#[cfg(test)]
mod tests {
    //! The tests of `data-pack.test.ts` that need no checker: `layoutLiterals`.
    //! Its `buildDataSection`, `tables` and `zeros` groups check a module
    //! first (`typecheck(parse(..))`), and wait for the checker's port.
    use super::*;
    use crate::types::array;

    // Helper to create a u8 array type with sizes/framings
    // size: numeric size or None for unbounded
    // framings: "null" for null-terminated, "leb128" (or "u8") for LEB128 prefix
    fn u8_array(size: Option<f64>, framings: &[&str]) -> Ty {
        let mut sizes: Vec<ArraySize> = Vec::new();
        if let Some(size) = size {
            sizes.push(ArraySize::Fixed(size));
        }
        for f in framings {
            match *f {
                "null" => sizes.push(ArraySize::Null),
                // Note: 'u8' prefix is treated as LEB128 for now
                _ => sizes.push(ArraySize::Prefix),
            }
        }
        array(primitive(PrimitiveName::U8, None), if sizes.is_empty() { None } else { Some(sizes) })
    }

    fn bytes(text: &str) -> LiteralValueTree {
        LiteralValueTree::Bytes { data: Rc::from(text.as_bytes()) }
    }

    fn ints(values: &[i64]) -> LiteralValueTree {
        LiteralValueTree::Ints { data: values.iter().map(|v| BigInt::from(*v)).collect() }
    }

    fn nested(elements: Vec<LiteralValueTree>) -> LiteralValueTree {
        LiteralValueTree::Nested { elements }
    }

    fn lit(id: &str, value: LiteralValueTree, ty: Ty) -> QualifiedLiteral {
        QualifiedLiteral { value, ty, address: None, id: Some(id.into()) }
    }

    fn at(id: &str, value: LiteralValueTree, ty: Ty, address: u64) -> QualifiedLiteral {
        QualifiedLiteral { value, ty, address: Some(address), id: Some(id.into()) }
    }

    fn get(layout: &DataLayout, id: &str) -> DataRef {
        *layout.refs.get(&LiteralId::from(id)).unwrap_or_else(|| panic!("no ref for {id}"))
    }

    #[test]
    fn fixed_size_array_without_terminator() {
        let result = layout_literals(&[lit("a", bytes("test"), u8_array(Some(4.0), &[]))]).unwrap();
        assert!(result.errors.is_empty());
        assert_eq!(get(&result, "a").len, 4.0);
        assert_eq!(result.entries[0].bytes(), vec![116, 101, 115, 116]);
    }

    #[test]
    fn null_terminated_string() {
        let result = layout_literals(&[lit("a", bytes("hi"), u8_array(None, &["null"]))]).unwrap();
        assert!(result.errors.is_empty());
        assert_eq!(get(&result, "a").len, 3.0);
        assert_eq!(result.entries[0].bytes(), vec![104, 105, 0]);
    }

    #[test]
    fn length_prefixed_with_u8() {
        let result = layout_literals(&[lit("a", bytes("abc"), u8_array(None, &["u8"]))]).unwrap();
        assert!(result.errors.is_empty());
        assert_eq!(get(&result, "a").len, 4.0);
        assert_eq!(result.entries[0].bytes(), vec![3, 97, 98, 99]);
    }

    #[test]
    fn leb128_length_prefixed() {
        let result = layout_literals(&[lit("a", bytes("ab"), u8_array(None, &["leb128"]))]).unwrap();
        assert!(result.errors.is_empty());
        assert_eq!(get(&result, "a").len, 3.0);
        assert_eq!(result.entries[0].bytes(), vec![2, 97, 98]);
    }

    #[test]
    fn identical_strings_are_deduplicated() {
        let result = layout_literals(&[lit("a", bytes("hello"), u8_array(None, &["null"])), lit("b", bytes("hello"), u8_array(None, &["null"]))]).unwrap();
        assert!(result.errors.is_empty());
        assert_eq!(get(&result, "a").ptr, get(&result, "b").ptr);
        assert_eq!(result.entries.len(), 1);
    }

    #[test]
    fn different_strings_are_not_deduplicated() {
        let result = layout_literals(&[lit("a", bytes("foo"), u8_array(None, &["null"])), lit("b", bytes("bar"), u8_array(None, &["null"]))]).unwrap();
        assert_eq!(result.entries.len(), 2);
        assert_ne!(get(&result, "a").ptr, get(&result, "b").ptr);
    }

    #[test]
    fn explicit_address_places_data_at_specified_offset() {
        let result = layout_literals(&[at("a", bytes("test"), u8_array(Some(4.0), &[]), 100)]).unwrap();
        assert!(result.errors.is_empty());
        assert_eq!(get(&result, "a").ptr, 100.0);
    }

    #[test]
    fn auto_entries_placed_after_explicit_entries() {
        let result = layout_literals(&[at("explicit", bytes("XXXX"), u8_array(Some(4.0), &[]), 0), lit("auto", bytes("auto"), u8_array(Some(4.0), &[]))]).unwrap();
        assert!(result.errors.is_empty());
        assert_eq!(get(&result, "explicit").ptr, 0.0);
        assert_eq!(get(&result, "auto").ptr, 4.0);
    }

    #[test]
    fn overlapping_explicit_entries_generate_error() {
        let result = layout_literals(&[at("a", bytes("AAAA"), u8_array(Some(4.0), &[]), 0), at("b", bytes("BB"), u8_array(Some(2.0), &[]), 2)]).unwrap();
        assert_eq!(result.errors.len(), 1);
        assert!(result.errors[0].contains("overlaps"));
    }

    #[test]
    fn fixed_size_i32_array() {
        let ty = array(primitive(PrimitiveName::I32, None), Some(vec![ArraySize::Fixed(3.0)]));
        let result = layout_literals(&[lit("a", ints(&[1, 2, 3]), ty)]).unwrap();
        assert!(result.errors.is_empty());
        assert_eq!(get(&result, "a").len, 12.0);
        assert_eq!(result.entries[0].bytes(), vec![1, 0, 0, 0, 2, 0, 0, 0, 3, 0, 0, 0]);
    }

    #[test]
    fn byte_array() {
        let result = layout_literals(&[lit("a", ints(&[0x41, 0x42, 0x43, 0x44]), u8_array(Some(4.0), &[]))]).unwrap();
        assert!(result.errors.is_empty());
        assert_eq!(result.entries[0].bytes(), vec![0x41, 0x42, 0x43, 0x44]);
    }

    #[test]
    fn double_null_terminated_string_table() {
        let result = layout_literals(&[lit("table", nested(vec![bytes("hello"), bytes("world")]), u8_array(None, &["null", "null"]))]).unwrap();
        assert!(result.errors.is_empty());
        assert_eq!(get(&result, "table").len, 13.0);
        assert_eq!(result.entries[0].bytes(), vec![104, 101, 108, 108, 111, 0, 119, 111, 114, 108, 100, 0, 0]);
    }

    #[test]
    fn finds_substring_within_previously_written_data() {
        let result = layout_literals(&[
            lit("compound", nested(vec![bytes("hello"), bytes("world")]), u8_array(None, &["null", "null"])),
            lit("first", bytes("hello"), u8_array(None, &["null"])),
            lit("second", bytes("world"), u8_array(None, &["null"])),
        ])
        .unwrap();
        assert!(result.errors.is_empty());
        assert_eq!(get(&result, "compound"), DataRef { ptr: 0.0, len: 13.0 });
        assert_eq!(get(&result, "first"), DataRef { ptr: 0.0, len: 6.0 });
        assert_eq!(get(&result, "second"), DataRef { ptr: 6.0, len: 6.0 });
        assert_eq!(result.total_size, 13);
    }

    #[test]
    fn sorting_by_specifier_depth_enables_deduplication() {
        let result = layout_literals(&[
            lit("simple", bytes("hello"), u8_array(None, &["null"])),
            lit("compound", nested(vec![bytes("hello"), bytes("world")]), u8_array(None, &["null", "null"])),
        ])
        .unwrap();
        assert!(result.errors.is_empty());
        assert_eq!(get(&result, "compound"), DataRef { ptr: 0.0, len: 13.0 });
        assert_eq!(get(&result, "simple"), DataRef { ptr: 0.0, len: 6.0 });
        assert_eq!(result.total_size, 13);
    }

    #[test]
    fn raw_bytes_without_specifiers_can_still_be_found() {
        let result = layout_literals(&[lit("terminated", bytes("hello"), u8_array(None, &["null"])), lit("slice", bytes("hello"), u8_array(None, &[]))]).unwrap();
        assert!(result.errors.is_empty());
        assert_eq!(get(&result, "terminated"), DataRef { ptr: 0.0, len: 6.0 });
        assert_eq!(get(&result, "slice"), DataRef { ptr: 0.0, len: 5.0 });
        assert_eq!(result.total_size, 6);
    }

    // Not in data-pack.test.ts: what its `zeros` group checks through the
    // checker, of the parts that need none.
    #[test]
    fn zeros_are_counted_and_found_in_counted_zeros() {
        let mut builder = DataSectionBuilder::new();
        builder.set_auto_data_start(8);
        let a = builder.intern_bytes(&bytes_of(&[1, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0]), false, false);
        let b = builder.intern_bytes(&bytes_of(&[0, 0, 0]), false, false);
        let c = builder.intern_bytes(&bytes_of(&[2, 0]), false, false);
        let d = builder.intern_bytes(&bytes_of(&[0, 0, 3, 0]), false, false);
        let e = builder.intern_bytes(&repeat(&bytes_of(&[0]), 9), false, false);
        assert_eq!([a.ptr, b.ptr, c.ptr, d.ptr, e.ptr], [8.0, 9.0, 12.0, 20.0, 13.0]);
        assert_eq!(data_to_wat(&builder.result()), vec!["(data (i32.const 8) \"\\01\\00\\00\\00\\02\")  ;; [1, 2, 0]", "(data (i32.const 20) \"\\00\\00\\03\")  ;; [196608]"]);
        let big = zeros_of(2147483648);
        let mut builder = DataSectionBuilder::new();
        builder.set_auto_data_start(8);
        builder.intern_bytes(&big, true, false);
        builder.intern_bytes(&bytes_of(&[7]), false, false);
        assert_eq!(data_to_wat(&builder.result()), vec!["  ;; 2147483648 zero bytes at 0x8 — 2147483648 zero bytes", "(data (i32.const 2147483656) \"\\07\")  ;; 1 bytes"]);
    }
}
