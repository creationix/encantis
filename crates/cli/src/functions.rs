//! What the bytes of a module are: those of each function, by its name, and
//! of what is no function; and what differs between two modules. It is what
//! `wasm --functions`, `--compare` and `--expect` print.
//!
//! A function's bytes are its entry in the code section: its locals and its
//! instructions, with the count of their bytes before them. They are what
//! the file has. binaryen inlines a function into its callers, and makes one
//! of several alike: such bytes are counted where they are, in the function
//! that has them.

use std::cmp::Reverse;
use std::collections::{HashMap, VecDeque};
use std::ops::Range;

use serde_json::{json, Map, Value};

/// What is no function's code: the data, the imports, the exports, the
/// custom sections (the names and the map's address that a source map adds),
/// and the rest (the types, the globals, the table, the memory, and what the
/// file and the code section start with).
const PARTS: [&str; 6] = ["functions", "data", "imports", "exports", "custom", "rest"];

/// What a part is called in a listing.
fn part_name(part: usize, functions: &str) -> String {
    match PARTS.get(part) {
        Some(&"functions") => format!("functions ({functions})"),
        Some(&"custom") => "custom sections".to_string(),
        Some(&"rest") => "the rest".to_string(),
        Some(part) => part.to_string(),
        None => "total".to_string(),
    }
}

/// A function of a module.
#[derive(Clone)]
struct Code<'a> {
    name: String,
    code: &'a [u8],
    /// The first name it is exported by
    exported: Option<String>,
}

pub struct Measured<'a> {
    wasm: &'a [u8],
    /// In the module's order
    functions: Vec<Code<'a>>,
    /// Whether its functions have names
    named: bool,
    /// The bytes of each of `PARTS`, one after the other
    parts: [Vec<u8>; PARTS.len()],
    /// How many bytes the code section starts with, which are of the rest,
    /// and not in its bytes above: they say how long the functions are, and
    /// nothing else
    start: usize,
}

/// A reader of a module's bytes, which end where `bytes` do.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

const CUT: &str = "the wasm module ends in the middle of something";

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Result<u8, String> {
        let byte = self.bytes.get(self.at).copied().ok_or(CUT)?;
        self.at += 1;
        Ok(byte)
    }
    /// An unsigned number of wasm's: one past what a file can have is as
    /// many as there can be.
    fn number(&mut self) -> Result<usize, String> {
        let (mut value, mut scale) = (0u128, 0);
        loop {
            let byte = self.byte()?;
            value |= u128::from(byte & 127).checked_shl(scale).unwrap_or(0);
            if byte < 128 {
                return Ok(usize::try_from(value).unwrap_or(usize::MAX));
            }
            scale = (scale + 7).min(120);
        }
    }
    /// So many bytes more, or the error.
    fn take(&mut self, count: usize, cut: &str) -> Result<&'a [u8], String> {
        let taken = self.at.checked_add(count).and_then(|end| self.bytes.get(self.at..end)).ok_or(cut)?;
        self.at += count;
        Ok(taken)
    }
    fn text(&mut self) -> Result<String, String> {
        let length = self.number()?;
        Ok(String::from_utf8_lossy(self.take(length, CUT)?).into_owned())
    }
}

struct Section<'a> {
    id: u8,
    /// With its id and its size
    whole: Range<usize>,
    content: &'a [u8],
}

fn sections(wasm: &[u8]) -> Result<Vec<Section<'_>>, String> {
    let mut reader = Reader { bytes: wasm, at: 8 };
    let mut out = Vec::new();
    while reader.at < wasm.len() {
        let at = reader.at;
        let (id, size) = (reader.byte()?, reader.number()?);
        let content = reader.take(size, "it ends in the middle of a section")?;
        out.push(Section { id, whole: at..reader.at, content });
    }
    Ok(out)
}

/// A module's functions and parts. `names` are those of its functions, the
/// imported ones first, as a build knows them; without them, those of the
/// module's name section, which a build with a source map has. A function
/// with no name is `function 12`, by its number in the module.
pub fn measure<'a>(wasm: &'a [u8], names: Option<&[Option<String>]>) -> Result<Measured<'a>, String> {
    if !wasm.starts_with(b"\0asm\x01\0\0\0") {
        return Err("it does not start as a wasm module does".to_string());
    }
    let mut parts: [Vec<u8>; PARTS.len()] = Default::default();
    parts[5].extend(&wasm[..8]);
    let (mut imported, mut start) = (0, 0);
    let mut exported = HashMap::new();
    let mut bodies: Vec<&[u8]> = Vec::new();
    let mut own_names = None;
    for Section { id, whole, content } in sections(wasm)? {
        let mut reader = Reader { bytes: content, at: 0 };
        let part = match id {
            10 => {
                let count = reader.number()?;
                start += whole.len() - content.len() + reader.at;
                for _ in 0..count {
                    let from = reader.at;
                    let size = reader.number()?;
                    reader.take(size, "it ends in the middle of a function")?;
                    bodies.push(&content[from..reader.at]);
                }
                parts[0] = bodies.concat();
                continue;
            }
            2 => {
                imported = imported_functions(&mut reader)?;
                2
            }
            7 => {
                exported = exported_functions(&mut reader)?;
                3
            }
            11 | 12 => 1,
            0 => {
                if own_names.is_none() && names.is_none() && reader.text()? == "name" {
                    own_names = names_in(&mut reader)?;
                }
                4
            }
            _ => 5,
        };
        parts[part].extend(&wasm[whole]);
    }
    let named = names.is_some() || own_names.is_some();
    let functions = bodies.into_iter().enumerate().map(|(i, code)| {
        let n = imported + i;
        let name = match (names, &own_names) {
            (Some(names), _) => names.get(n).cloned().flatten(),
            (None, Some(names)) => names.get(&n).cloned(),
            (None, None) => None,
        };
        Code { name: name.unwrap_or_else(|| format!("function {n}")), code, exported: exported.get(&n).cloned() }
    });
    Ok(Measured { wasm, functions: functions.collect(), named, parts, start })
}

/// How many of a module's imports are functions: its own are numbered after
/// them.
fn imported_functions(reader: &mut Reader) -> Result<usize, String> {
    let limits = |reader: &mut Reader| -> Result<(), String> {
        let most = reader.byte()? & 1 == 1;
        reader.number()?;
        if most {
            reader.number()?;
        }
        Ok(())
    };
    let mut functions = 0;
    for _ in 0..reader.number()? {
        reader.text()?;
        reader.text()?;
        match reader.byte()? {
            0 => {
                functions += 1;
                reader.number()?;
            }
            1 => {
                reader.byte()?;
                limits(reader)?;
            }
            2 => limits(reader)?,
            3 => {
                reader.take(2, CUT)?;
            }
            kind => return Err(format!("it imports something of a kind this does not know ({kind})")),
        }
    }
    Ok(functions)
}

/// The name each exported function is exported by, the first where it has
/// several, by the function's number.
fn exported_functions(reader: &mut Reader) -> Result<HashMap<usize, String>, String> {
    let mut functions = HashMap::new();
    for _ in 0..reader.number()? {
        let name = reader.text()?;
        let (kind, index) = (reader.byte()?, reader.number()?);
        if kind == 0 {
            functions.entry(index).or_insert(name);
        }
    }
    Ok(functions)
}

/// The names of a module's functions, by their numbers, from its name
/// section; none where it names no function.
fn names_in(reader: &mut Reader) -> Result<Option<HashMap<usize, String>>, String> {
    while reader.at < reader.bytes.len() {
        let (id, size) = (reader.byte()?, reader.number()?);
        if id != 1 {
            reader.take(size, CUT)?;
            continue;
        }
        let mut names = HashMap::new();
        for _ in 0..reader.number()? {
            let index = reader.number()?;
            names.insert(index, reader.text()?);
        }
        return Ok(Some(names));
    }
    Ok(None)
}

/// A name and how many bytes it has.
#[derive(Clone, Debug, PartialEq)]
pub struct Sized {
    pub name: String,
    pub bytes: usize,
}

impl Sized {
    fn of(code: &Code) -> Sized {
        Sized { name: code.name.clone(), bytes: code.code.len() }
    }
    fn json(&self) -> Value {
        json!({ "name": self.name, "bytes": self.bytes })
    }
}

/// A name as JavaScript compares it.
fn order(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}

fn largest_first(mut functions: Vec<Sized>) -> Vec<Sized> {
    functions.sort_by_cached_key(|f| (Reverse(f.bytes), order(&f.name)));
    functions
}

impl Measured<'_> {
    /// The bytes of a part, and past the last those of the file.
    fn part(&self, part: usize) -> usize {
        match self.parts.get(part) {
            Some(bytes) => bytes.len() + if PARTS[part] == "rest" { self.start } else { 0 },
            None => self.wasm.len(),
        }
    }
}

/// The bytes of a module's functions, the largest first, and of its parts.
pub struct Sizes {
    pub functions: Vec<Sized>,
    /// In the order of `PARTS`, and the file's last
    pub parts: Vec<usize>,
}

pub fn sizes_of(module: &Measured) -> Sizes {
    Sizes {
        functions: largest_first(module.functions.iter().map(Sized::of).collect()),
        parts: (0..=PARTS.len()).map(|part| module.part(part)).collect(),
    }
}

/// The name of a part in JSON.
fn key(part: usize) -> String {
    PARTS.get(part).unwrap_or(&"total").to_string()
}

impl Sizes {
    pub fn json(&self) -> Map<String, Value> {
        let parts: Map<String, Value> = self.parts.iter().enumerate().map(|(part, bytes)| (key(part), json!(bytes))).collect();
        let functions: Vec<Value> = self.functions.iter().map(Sized::json).collect();
        Map::from_iter([("functions".to_string(), json!(functions)), ("parts".to_string(), json!(parts))])
    }

    pub fn text(&self) -> String {
        let mut rows = vec![vec!["bytes".to_string(), "function".to_string()]];
        rows.extend(self.functions.iter().map(|f| vec![f.bytes.to_string(), f.name.clone()]));
        rows.push(Vec::new());
        let count = self.functions.len().to_string();
        rows.extend(self.parts.iter().enumerate().map(|(part, bytes)| vec![bytes.to_string(), part_name(part, &count)]));
        table(&rows)
    }
}

/// Lines of numbers, each column as wide as its widest, and what they are of
/// after them; an empty row is an empty line.
fn table(rows: &[Vec<String>]) -> String {
    let columns = rows[0].len() - 1;
    let wide = |column: usize| rows.iter().filter_map(|row| row.get(column)).map(String::len).max().unwrap_or(0);
    let widths: Vec<usize> = (0..columns).map(wide).collect();
    let line = |row: &Vec<String>| {
        let cells = row.iter().enumerate().map(|(column, cell)| match widths.get(column) {
            Some(width) => format!("{cell:>width$}"),
            None => cell.clone(),
        });
        cells.collect::<Vec<_>>().join("  ").trim_end().to_string()
    };
    rows.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// A part, or the file, in two modules.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pair {
    pub before: usize,
    pub after: usize,
    /// (a part of another size is not the same, also where only the size
    /// that the code section states of itself grew a byte)
    pub same: bool,
}

pub struct Comparison {
    /// The two are the same bytes
    pub same: bool,
    /// Whether each names its functions. Where both do, the functions of
    /// one are found in the other by their names; else by their bytes and
    /// their order
    pub named: (bool, bool),
    /// Of another size, before and after, the one that grew most first
    pub changed: Vec<(String, usize, usize)>,
    /// Of other bytes, as many
    pub same_size: Vec<Sized>,
    /// Only in the module before, and only in the one after
    pub removed: Vec<Sized>,
    pub added: Vec<Sized>,
    /// How many each has
    pub functions: (usize, usize),
    /// In the order of `PARTS`, and the file's last
    pub parts: Vec<Pair>,
}

/// A function of each of two modules, by its place among them, or of one.
type Match = (Option<usize>, Option<usize>);

pub fn compare(before: &Measured, after: &Measured) -> Comparison {
    let matches = if before.named && after.named { by_name(before, after) } else { by_bytes(before, after) };
    let mut changed = Vec::new();
    let (mut same_size, mut removed, mut added) = (Vec::new(), Vec::new(), Vec::new());
    for (b, a) in matches {
        match (b.map(|b| &before.functions[b]), a.map(|a| &after.functions[a])) {
            (Some(b), Some(a)) if a.code != b.code => {
                let name = if after.named { &a.name } else { &b.name };
                if a.code.len() == b.code.len() {
                    same_size.push(Sized { name: name.clone(), bytes: a.code.len() });
                } else {
                    changed.push((name.clone(), b.code.len(), a.code.len()));
                }
            }
            (Some(b), None) => removed.push(Sized::of(b)),
            (None, Some(a)) => added.push(Sized::of(a)),
            _ => {}
        }
    }
    changed.sort_by_cached_key(|(name, before, after)| (Reverse(*after as i64 - *before as i64), Reverse(*after), order(name)));
    let parts = (0..=PARTS.len()).map(|part| {
        let (b, a) = (before.part(part), after.part(part));
        let same = match PARTS.len() == part {
            true => before.wasm == after.wasm,
            false => b == a && before.parts[part] == after.parts[part],
        };
        Pair { before: b, after: a, same }
    });
    Comparison {
        same: before.wasm == after.wasm,
        named: (before.named, after.named),
        changed,
        same_size: largest_first(same_size),
        removed: largest_first(removed),
        added: largest_first(added),
        functions: (before.functions.len(), after.functions.len()),
        parts: parts.collect(),
    }
}

/// The functions of two modules that have a name in both: where a module has
/// several of a name, they are taken in order.
fn by_name(before: &Measured, after: &Measured) -> Vec<Match> {
    let mut named: HashMap<&str, VecDeque<usize>> = HashMap::new();
    for (i, f) in before.functions.iter().enumerate() {
        named.entry(&f.name).or_default().push_back(i);
    }
    let mut out: Vec<Match> = Vec::new();
    for (i, f) in after.functions.iter().enumerate() {
        out.push((named.get_mut(f.name.as_str()).and_then(VecDeque::pop_front), Some(i)));
    }
    out.extend(named.into_values().flatten().map(|i| (Some(i), None)));
    out
}

/// What a function is found by in the other module: a function exported by
/// the same name in both is the same function; then one that is the same
/// bytes; then one that is as long, as a function that another one moved has
/// other numbers in its calls.
#[derive(PartialEq, Eq, Hash)]
enum Key<'a> {
    Exported(&'a str),
    Bytes(&'a [u8]),
    Length(usize),
}

fn key_of<'a>(code: &'a Code, by: usize) -> Option<Key<'a>> {
    match by {
        0 => code.exported.as_deref().map(Key::Exported),
        1 => Some(Key::Bytes(code.code)),
        _ => Some(Key::Length(code.code.len())),
    }
}

/// How often what is between two functions that were found is looked at
/// again the same way: each time it is all read, and a module can be written
/// so that it never ends but one function at a time.
const ROUNDS: usize = 24;

/// Where a module names no function, its functions are found as `diff` finds
/// lines: by a `Key` that is there once in each, the first kind of them that
/// any is found by. Of the functions found so, the most that are in the same
/// order in both are kept, and the functions between two of them are looked
/// at the same way. What is left between two functions found is taken in
/// order where the two modules have as many there, and is only in one of the
/// two where they do not.
fn by_bytes(before: &Measured, after: &Measured) -> Vec<Match> {
    let mut out: Vec<Match> = Vec::new();
    let mut left = vec![(0..before.functions.len(), 0..after.functions.len(), 0, 0)];
    while let Some((b, a, by, round)) = left.pop() {
        if by > 2 || round > ROUNDS {
            if b.len() == a.len() {
                out.extend(b.zip(a).map(|(b, a)| (Some(b), Some(a))));
            } else {
                out.extend(b.map(|b| (Some(b), None)).chain(a.map(|a| (None, Some(a)))));
            }
            continue;
        }
        // (the ones found, in the order of the module after)
        let in_before = once(&before.functions, b.clone(), by);
        let mut same: Vec<(usize, usize)> =
            once(&after.functions, a.clone(), by).into_iter().filter_map(|(key, a)| Some(((*in_before.get(&key)?)?, a?))).collect();
        same.sort_by_key(|(_, a)| *a);
        let found = in_order(&same);
        if found.is_empty() {
            left.push((b, a, by + 1, round));
            continue;
        }
        let (mut from_b, mut from_a) = (b.start, a.start);
        for (next_b, next_a) in found {
            left.push((from_b..next_b, from_a..next_a, by, round + 1));
            out.push((Some(next_b), Some(next_a)));
            (from_b, from_a) = (next_b + 1, next_a + 1);
        }
        left.push((from_b..b.end, from_a..a.end, by, round + 1));
    }
    out
}

/// The functions of a range by their keys: none for a key of several.
fn once<'a>(functions: &'a [Code], range: Range<usize>, by: usize) -> HashMap<Key<'a>, Option<usize>> {
    let mut found = HashMap::new();
    for i in range {
        if let Some(key) = key_of(&functions[i], by) {
            found.entry(key).and_modify(|found| *found = None).or_insert(Some(i));
        }
    }
    found
}

/// The longest run of pairs, given in the order of their second numbers,
/// whose first numbers go up too.
fn in_order(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    // For each length of a run, the pair that the best one ends with
    let mut ends: Vec<usize> = Vec::new();
    let mut previous: Vec<Option<usize>> = Vec::new();
    for (i, (first, _)) in pairs.iter().enumerate() {
        let shorter = ends.partition_point(|&end| pairs[end].0 < *first);
        previous.push(shorter.checked_sub(1).map(|i| ends[i]));
        match ends.get_mut(shorter) {
            Some(end) => *end = i,
            None => ends.push(i),
        }
    }
    let mut run: Vec<(usize, usize)> = std::iter::successors(ends.last().copied(), |&i| previous[i]).map(|i| pairs[i]).collect();
    run.reverse();
    run
}

impl Comparison {
    /// As JSON, with the name of the file compared with first.
    pub fn json(&self, file: &str) -> Value {
        let list = |functions: &[Sized]| -> Vec<Value> { functions.iter().map(Sized::json).collect() };
        let changed = self.changed.iter().map(|(name, before, after)| json!({ "name": name, "before": before, "after": after }));
        let part = |(part, p): (usize, &Pair)| (key(part), json!({ "before": p.before, "after": p.after, "same": p.same }));
        json!({
            "file": file,
            "same": self.same,
            "named": { "before": self.named.0, "after": self.named.1 },
            "changed": changed.collect::<Vec<_>>(),
            "sameSize": list(&self.same_size),
            "removed": list(&self.removed),
            "added": list(&self.added),
            "functions": { "before": self.functions.0, "after": self.functions.1 },
            "parts": self.parts.iter().enumerate().map(part).collect::<Map<String, Value>>(),
        })
    }

    /// The listing of a comparison of this build with the file `other`: the
    /// functions that are no longer the size they were, those only in one of
    /// the two, those of other bytes and the same size, and the parts.
    pub fn text(&self, other: &str) -> String {
        let total = self.parts.last().map_or(0, |total| total.after);
        if self.same {
            return format!("The same bytes as {other}: {total}");
        }
        let signed = |before: usize, after: usize| match after.cmp(&before) {
            std::cmp::Ordering::Greater => format!("+{}", after - before),
            std::cmp::Ordering::Less => format!("-{}", before - after),
            std::cmp::Ordering::Equal => "0".to_string(),
        };
        let row = |cells: [String; 4]| cells.to_vec();
        let mut rows = vec![row(["before", "after", "change", "function"].map(str::to_string))];
        rows.extend(self.changed.iter().map(|(name, b, a)| row([b.to_string(), a.to_string(), signed(*b, *a), name.clone()])));
        rows.extend(
            self.added
                .iter()
                .map(|f| row([String::new(), f.bytes.to_string(), signed(0, f.bytes), format!("{} (only in this build)", f.name)])),
        );
        rows.extend(
            self.removed
                .iter()
                .map(|f| row([f.bytes.to_string(), String::new(), signed(f.bytes, 0), format!("{} (only in {other})", f.name)])),
        );
        rows.push(Vec::new());
        let count = match self.functions {
            (before, after) if before == after => after.to_string(),
            (before, after) => format!("{after}, were {before}"),
        };
        rows.extend(self.parts.iter().enumerate().map(|(part, p)| {
            let others = if !p.same && p.before == p.after && part < PARTS.len() { " (other bytes)" } else { "" };
            row([p.before.to_string(), p.after.to_string(), signed(p.before, p.after), part_name(part, &count) + others])
        }));
        let mut out = table(&rows);
        if !self.same_size.is_empty() {
            let names: Vec<&str> = self.same_size.iter().map(|f| f.name.as_str()).collect();
            out += &format!("\nOf other bytes and the same size ({}): {}", names.len(), names.join(", "));
        }
        if self.named != (true, true) {
            let unnamed = if self.named.0 { "This build" } else { other };
            out += &format!(
                "\n{unnamed} names no functions: the functions of the two are matched by their exports, their bytes and their order"
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A module of functions written as text, with their names in it or not.
    fn module(functions: &[String], names: bool, imports: &str) -> Vec<u8> {
        let wasm = format!("(module {imports} (memory (export \"memory\") 1) {} (data (i32.const 8) \"abc\"))", functions.join("\n"));
        let wasm = wat::parse_str(wasm).unwrap();
        if names {
            return wasm;
        }
        let mut out = wasm[..8].to_vec();
        for section in sections(&wasm).unwrap().iter().filter(|section| section.id != 0) {
            out.extend_from_slice(&wasm[section.whole.clone()]);
        }
        out
    }

    const LEAF: &str = "(func $leaf (param i32) (result i32) local.get 0 i32.const 1 i32.add)";
    const TWICE: &str = "(func $twice (param i32) (result i32) local.get 0 call $leaf call $leaf)";
    const BIG: &str = "(func $big (param i32) (result i32) local.get 0 i32.const 100000 i32.mul call $twice)";
    const RUN: &str = "(func $run (export \"run\") (param i32) (result i32) local.get 0 call $big)";
    const GONE: &str = "(func $gone (param i32 i32) (result i32) local.get 0 local.get 1 i32.sub)";
    const ADDED: &str = "(func $added (result i64) i64.const 7)";

    fn texts(functions: &[&str]) -> Vec<String> {
        functions.iter().map(|f| f.to_string()).collect()
    }

    fn sized(functions: &[Sized]) -> String {
        functions.iter().map(|f| format!("{} {}", f.name, f.bytes)).collect::<Vec<_>>().join(", ")
    }

    // Each function with the count of its bytes before it, as the code
    // section has it, and the rest of the file by kind: every byte is counted
    // once
    #[test]
    fn the_bytes_of_each_function_and_of_the_rest_add_up_to_the_file() {
        let wasm = module(&texts(&[LEAF, TWICE, BIG, RUN]), true, "");
        let sizes = sizes_of(&measure(&wasm, None).unwrap());
        assert_eq!(sized(&sizes.functions), "big 12, twice 9, leaf 8, run 7");
        let [functions, data, imports, exports, custom, rest, total] = sizes.parts[..] else { panic!() };
        assert_eq!((functions, imports, total), (36, 0, wasm.len()));
        assert_eq!(functions + data + imports + exports + custom + rest, total);
        let text = format!(
            "bytes  function\n   12  big\n    9  twice\n    8  leaf\n    7  run\n\n   36  functions (4)\n   {data}  data\n    0  imports\n   {exports}  exports\n{custom:>5}  custom sections\n   {rest}  the rest\n  {total}  total"
        );
        assert_eq!(sizes.text(), text);
        assert_eq!(
            Value::Object(sizes.json()).to_string(),
            format!(
                "{{\"functions\":[{{\"name\":\"big\",\"bytes\":12}},{{\"name\":\"twice\",\"bytes\":9}},{{\"name\":\"leaf\",\"bytes\":8}},{{\"name\":\"run\",\"bytes\":7}}],\"parts\":{{\"functions\":36,\"data\":{data},\"imports\":0,\"exports\":{exports},\"custom\":{custom},\"rest\":{rest},\"total\":{total}}}}}"
            )
        );
    }

    // A module that names no function has them by their numbers, which count
    // the functions it imports first; a build gives the names it knows
    #[test]
    fn a_function_without_a_name_is_listed_by_its_number() {
        let imports = "(import \"env\" \"log\" (func (param i32))) (import \"env\" \"table\" (table 1 funcref)) (import \"env\" \"base\" (global i32))";
        let wasm = module(&texts(&[LEAF, TWICE]), false, imports);
        let names = |names: Option<&[Option<String>]>| sized(&sizes_of(&measure(&wasm, names).unwrap()).functions);
        assert_eq!(names(None), "function 2 9, function 1 8");
        assert_eq!(names(Some(&[Some("log".into()), Some("first".into()), None])), "function 2 9, first 8");
        assert!(measure(&wasm, None).unwrap().part(2) > 0);
    }

    #[test]
    fn what_is_no_module_is_refused() {
        let refused = |bytes: &[u8]| measure(bytes, None).err().unwrap();
        assert_eq!(refused(b"export func f() {}"), "it does not start as a wasm module does");
        assert_eq!(refused(b"\0asm"), "it does not start as a wasm module does");
        assert_eq!(refused(&[0, 0x61, 0x73, 0x6d, 1, 0, 0, 0, 10, 100, 1]), "it ends in the middle of a section");
        // What is cut anywhere, or has a byte that is another, is refused or
        // measured
        let wasm = module(&texts(&[LEAF, TWICE, BIG, RUN]), true, "(import \"env\" \"log\" (func (param i32)))");
        for at in 0..wasm.len() {
            let _ = measure(&wasm[..at], None);
            for byte in [0, 1, 0x7f, 0x80, 0xff] {
                let mut other = wasm.clone();
                other[at] = byte;
                if let Ok(measured) = measure(&other, None) {
                    sizes_of(&measured).text();
                    compare(&measured, &measure(&wasm, None).unwrap()).text("old.wasm");
                }
            }
        }
    }

    fn before() -> Vec<String> {
        texts(&[LEAF, GONE, TWICE, BIG, RUN])
    }

    /// `added` is before the others, so `leaf` has another number where
    /// `twice` calls it, and `big` multiplies by a smaller constant.
    fn after() -> Vec<String> {
        vec![ADDED.into(), LEAF.into(), TWICE.into(), BIG.replace("100000", "10"), RUN.into()]
    }

    fn named(names: &[&str]) -> Vec<Option<String>> {
        names.iter().map(|name| Some(name.to_string())).collect()
    }

    fn listed(other: &str, gone: &str) -> String {
        format!(
            "before  after  change  function\n    12     10      -2  big\n            5      +5  added (only in this build)\n     8             -8  {gone} (only in {other})\n\n    44     39      -5  functions (5)\n    11     11       0  data\n     0      0       0  imports\n"
        )
    }

    fn of(comparison: &Comparison) -> String {
        let changed: Vec<String> = comparison.changed.iter().map(|(name, a, b)| format!("{name} {a} to {b}")).collect();
        format!(
            "changed {}; same size {}; removed {}; added {}",
            changed.join(", "),
            sized(&comparison.same_size),
            sized(&comparison.removed),
            sized(&comparison.added)
        )
    }

    #[test]
    fn two_modules_are_compared_by_the_names_both_have() {
        let (a, b) = (module(&before(), true, ""), module(&after(), true, ""));
        let comparison = compare(&measure(&a, None).unwrap(), &measure(&b, None).unwrap());
        assert_eq!((comparison.same, comparison.named, comparison.functions), (false, (true, true), (5, 5)));
        assert_eq!(of(&comparison), "changed big 12 to 10; same size twice 9; removed gone 8; added added 5");
        let text = comparison.text("old.wasm");
        assert!(text.starts_with(&listed("old.wasm", "gone")), "{text}");
        assert!(text.ends_with("\nOf other bytes and the same size (1): twice"), "{text}");
    }

    // The build before has no names, as a release build without a source map
    // has none: its functions are those of the same export, the same bytes or
    // the same length, in order, and are called what this build calls them
    #[test]
    fn and_by_exports_bytes_and_order_where_one_has_none() {
        let (a, b) = (module(&before(), false, ""), module(&after(), false, ""));
        let names = named(&["added", "leaf", "twice", "big", "run"]);
        let comparison = compare(&measure(&a, None).unwrap(), &measure(&b, Some(&names)).unwrap());
        assert_eq!(comparison.named, (false, true));
        assert_eq!(of(&comparison), "changed big 12 to 10; same size twice 9; removed function 1 8; added added 5");
        let text = comparison.text("old.wasm");
        assert!(text.starts_with(&listed("old.wasm", "function 1")), "{text}");
        let why = "\nold.wasm names no functions: the functions of the two are matched by their exports, their bytes and their order";
        assert!(text.ends_with(why), "{text}");
    }

    // Two functions that only call the next one are each the bytes the other
    // was, once a function is added before them: the names they are exported
    // by tell them apart
    #[test]
    fn an_exported_function_is_the_one_exported_by_that_name() {
        let calls = |to: &str| format!("(func (export \"{to}\") (result i32) i32.const 1 call ${to})");
        let (a, b) = (LEAF.replace("leaf", "a"), LEAF.replace("leaf", "b").replace("const 1", "const 2"));
        let before = module(&[calls("a"), calls("b"), a.clone(), b.clone()], false, "");
        let after = module(&[calls("a"), ADDED.to_string(), calls("b"), a, b], false, "");
        let names = named(&["call_a", "added", "call_b", "a", "b"]);
        let comparison = compare(&measure(&before, None).unwrap(), &measure(&after, Some(&names)).unwrap());
        assert_eq!(of(&comparison), "changed ; same size call_a 7, call_b 7; removed ; added added 5");
    }

    #[test]
    fn the_same_module_is_the_same() {
        let wasm = module(&before(), false, "");
        let comparison = compare(&measure(&wasm, None).unwrap(), &measure(&wasm, Some(&[])).unwrap());
        assert!(comparison.same);
        assert_eq!(of(&comparison), "changed ; same size ; removed ; added ");
        assert_eq!(comparison.text("old.wasm"), format!("The same bytes as old.wasm: {}", wasm.len()));
    }

    // Only the data differs, in no length: the part says so
    #[test]
    fn a_part_of_other_bytes_and_the_same_size_is_said() {
        let wasm = module(&before(), false, "");
        let mut other = wasm.clone();
        *other.last_mut().unwrap() += 1;
        let comparison = compare(&measure(&wasm, None).unwrap(), &measure(&other, None).unwrap());
        assert!(!comparison.same);
        assert_eq!(comparison.parts[1], Pair { before: 11, after: 11, same: false });
        assert!(comparison.text("old.wasm").contains("\n    11     11       0  data (other bytes)\n"));
    }

    // (each round of looking again costs no more than one look at all of
    // them, and there are so many at the most)
    #[test]
    fn a_large_module_that_is_all_other_is_compared_in_a_moment() {
        let many = |salt: usize| {
            let function = |i: usize| format!("(func (result i32) i32.const {} i32.const {} i32.add)", i % 97 + salt, i / 2);
            module(&(0..20_000).map(function).collect::<Vec<_>>(), false, "")
        };
        let (a, b) = (many(0), many(1));
        let started = std::time::Instant::now();
        let comparison = compare(&measure(&a, None).unwrap(), &measure(&b, None).unwrap());
        assert_eq!(comparison.functions, (20_000, 20_000));
        assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    }
}
