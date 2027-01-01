//! The source map of a module, `wasm --source-map`: for the byte offset of
//! each instruction, the place in the source that it comes from. Also where
//! the functions of an optimized module get their names from.
//!
//! The module is the one a build without a map writes, with two sections
//! after it that no engine runs: the names of its functions, and the map's
//! address. The core says where each instruction of the module it wrote is
//! from (`encantis_core::places`). binaryen moves, merges and removes them:
//! so for an optimized module it is given the module once more, as text with
//! the number of each instruction as its place, and runs the same plan over
//! it (`optimize::trace`). What it writes then is the same code, which is
//! checked function by function, and says for each instruction which one it
//! was. A function where that does not hold is left out of the map alone.

use std::collections::{HashMap, HashSet};

use encantis_core::load::Sources;
use encantis_core::places::{Code, Place};
use encantis_core::wasm::{Imported, Module};
use serde_json::json;

use crate::code::{functions, same, Function};
use crate::optimize::{trace, Plan};

/// A program as it was built.
pub struct Build<'a> {
    pub sources: &'a Sources,
    pub module: &'a Module,
    /// Of each of the module's functions (`Options::places`)
    pub places: &'a [Code],
    /// The module as the core writes it, and as it is written
    pub unoptimized: &'a [u8],
    pub wasm: &'a [u8],
    /// What made the one of the other: none where they are the same
    pub plan: Option<&'static Plan>,
}

pub struct Mapped {
    /// The module, the names of its functions and the map's address
    pub wasm: Vec<u8>,
    pub map: String,
    /// The functions that are in the map in part or not at all, as not all
    /// of their code was found again: there is none, unless something is
    /// wrong here
    pub partial: Vec<String>,
}

/// A function of the module that is written.
struct Found {
    /// None where it is not known
    name: Option<String>,
    declared: Option<Place>,
    /// Of each of its instructions but `else` and `end`; none where they
    /// cannot be told
    places: Option<Vec<Option<Place>>>,
}

/// The module of a build with its map, for the file `output`, which is a
/// whole path: the map is the file beside it that is named as it and `.map`.
pub fn with_source_map(build: &Build, output: &str) -> Result<Mapped, String> {
    let code = functions(build.wasm)?;
    let (imports, found) = found(build, &code)?;
    let mut partial: Vec<String> = build.places.iter().filter(|code| !code.whole).map(|code| code.name.clone()).collect();
    let mut segments: Vec<(usize, Option<Place>)> = Vec::new();
    for (n, (function, found)) in code.iter().zip(&found).enumerate() {
        match &found.places {
            Some(places) => {
                segments.push((function.start, found.declared));
                segments.extend(function.named().map(|instruction| instruction.at).zip(places.iter().copied()));
            }
            None => {
                partial.push(found.name.clone().unwrap_or_else(|| format!("function {n}")));
                segments.push((function.start, None));
            }
        }
    }
    let mut known = HashSet::new();
    partial.retain(|name| known.insert(name.clone()));
    let map = json_of(&segments, build.sources, output);
    let mut wasm = build.wasm.to_vec();
    let names = imports.into_iter().chain(found.into_iter().map(|found| found.name));
    section(&mut wasm, "name", &name_map(names));
    section(&mut wasm, "sourceMappingURL", &text(&encoded(&format!("{}.map", Whole::of(output).name))));
    Ok(Mapped { wasm, map, partial })
}

/// The names of the functions of the module a build writes, by their numbers
/// in it, those it imports first; none for one that is not known.
pub fn function_names(build: &Build) -> Result<Vec<Option<String>>, String> {
    let (imports, found) = found(build, &functions(build.wasm)?)?;
    Ok(imports.into_iter().chain(found.into_iter().map(|found| found.name)).collect())
}

type Names = Vec<Option<String>>;

/// The names of the functions that the module imports, and its own.
fn found(build: &Build, code: &[Function]) -> Result<(Names, Vec<Found>), String> {
    let imports = build.module.imports.iter().filter_map(|import| match &import.what {
        Imported::Func { name, .. } => Some(Some(name.clone())),
        Imported::Global { .. } => None,
    });
    let imports: Names = imports.collect();
    let Some(plan) = build.plan else {
        if code.len() != build.places.len() {
            return Err(format!("the module has {} functions, and {} were found", code.len(), build.places.len()));
        }
        let of = |(function, known): (&Function, &Code)| Found {
            name: Some(known.name.clone()),
            declared: known.declared,
            places: (known.places.len() == function.named().count()).then(|| known.places.clone()),
        };
        return Ok((imports, code.iter().zip(build.places).map(of).collect()));
    };

    let traced = trace(build.unoptimized, plan)?;
    let places: Vec<Option<Place>> = build.places.iter().flat_map(|code| code.places.iter().copied()).collect();
    let made = functions(&traced.wasm)?;
    if code.len() != made.len() || made.len() != traced.functions.len() {
        return Err(format!("the module has {} functions, and {} were found", code.len(), made.len()));
    }
    // binaryen names a function by its number among them all, an import
    // `fimport$<number>`, and one that it makes of several alike
    // (`byn$mgfn-shared$5`) by the first of them
    let number = |name: &str| name[name.trim_end_matches(|c: char| c.is_ascii_digit()).len()..].parse::<usize>().ok();
    let mut from = numbers(&traced.map)?.into_iter().peekable();
    let mut now = None;
    let mut out = Vec::new();
    for ((written, function), name) in code.iter().zip(&made).zip(&traced.functions) {
        let of = number(name).and_then(|n| n.checked_sub(imports.len())).and_then(|n| build.places.get(n));
        let mut found = Vec::new();
        for instruction in function.named() {
            while let Some((_, of)) = from.next_if(|(at, _)| *at <= instruction.at) {
                now = of;
            }
            found.push(now.and_then(|of| places.get(of).copied().flatten()));
        }
        out.push(match same((build.wasm, written), (&traced.wasm, function)) {
            false => Found { name: None, declared: None, places: None },
            true => Found {
                name: of.map(|of| {
                    if number(name).is_some_and(|n| n.to_string() == *name) {
                        of.name.clone()
                    } else {
                        format!("{}%shared", of.name)
                    }
                }),
                declared: of.and_then(|of| of.declared),
                places: Some(found),
            },
        });
    }
    let left = traced.imports.iter().map(|name| number(name).and_then(|n| imports.get(n).cloned().flatten()));
    Ok((left.collect(), out))
}

/// The places of a map that binaryen wrote of a traced module: from each
/// offset on, which instruction it was, or none.
fn numbers(map: &str) -> Result<Vec<(usize, Option<usize>)>, String> {
    let map: serde_json::Value = serde_json::from_str(map).map_err(|e| format!("binaryen's source map is none: {e}"))?;
    let (mut at, mut line) = (0, 0);
    let segments = map["mappings"].as_str().unwrap_or("").split(',').filter(|segment| !segment.is_empty());
    let segments = segments.map(|segment| {
        let numbers = from_vlq(segment);
        at += numbers.first().copied().unwrap_or(0);
        line += numbers.get(2).copied().unwrap_or(0);
        (usize::try_from(at).unwrap_or(0), (numbers.len() >= 4).then_some(line).and_then(|line| usize::try_from(line).ok()))
    });
    Ok(segments.collect())
}

/// The map: a place for each offset where it is another than before, all on
/// one line, as that of a module is.
fn json_of(segments: &[(usize, Option<Place>)], sources: &Sources, output: &str) -> String {
    let mut files: Vec<u32> = Vec::new();
    let mut numbered: HashMap<u32, i64> = HashMap::new();
    let mut mappings = String::new();
    let mut last = None;
    let mut was = [0i64; 4];
    for &(at, place) in segments {
        if place == last {
            continue;
        }
        last = place;
        if !mappings.is_empty() {
            mappings.push(',');
        }
        let mut now = was;
        now[0] = at as i64;
        if let Some(Place { file, line, column }) = place {
            let source = *numbered.entry(file).or_insert_with(|| {
                files.push(file);
                files.len() as i64 - 1
            });
            now = [at as i64, source, line as i64, column as i64];
        }
        for (now, was) in now.iter().zip(was).take(if place.is_some() { 4 } else { 1 }) {
            vlq(&mut mappings, now - was);
        }
        was = now;
    }
    let files: Vec<_> = files.into_iter().map(|file| &sources.files[file as usize]).collect();
    let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
    let map = json!({
        "version": 3,
        "file": Whole::of(output).name,
        "sources": source_names(&paths, output),
        "sourcesContent": files.iter().map(|file| file.span.text(&sources.text)).collect::<Vec<_>>(),
        "names": [],
        "mappings": mappings,
    });
    map.to_string()
}

/// A whole path of a file: the disk it is on, the folders it is in, and its
/// name.
struct Whole {
    disk: String,
    folders: Vec<String>,
    name: String,
}

impl Whole {
    fn of(path: &str) -> Whole {
        // (one that starts with no `/` is of Windows, `C:\a` or `\\server\a`;
        // elsewhere a `\` is a letter of a name)
        let windows = !path.starts_with('/');
        let mut parts: Vec<String> = path.split(|c| c == '/' || c == '\\' && windows).map(str::to_string).collect();
        let disk = parts.remove(0).to_lowercase();
        parts.retain(|part| !part.is_empty());
        let name = parts.pop().unwrap_or_default();
        Whole { disk, folders: parts, name }
    }
}

/// What the map calls the sources: addresses from the map's folder. Where a
/// source has nothing in common with that folder but the root of the disk
/// (or not even that, on two drives), the way there would spell out the
/// folders of the machine it was built on, and it is named from the folder
/// that it shares with the others of its kind. Each has an address of its
/// own, also at a server whose root is the map's folder or one around it,
/// where a `..` too many is none: `../a.ents` is `a.ents` there. A later one
/// with the address of another is `@<its number>/a.ents`, which no folder is
/// called (its `@` would be `%40`).
pub fn source_names(paths: &[&str], output: &str) -> Vec<String> {
    let shared = |a: &[String], b: &[String]| a.iter().zip(b).take_while(|(a, b)| a == b).count();
    let Whole { disk, folders: folder, .. } = Whole::of(output);
    let sources: Vec<Whole> = paths.iter().map(|path| Whole::of(path)).collect();
    let far = |source: &Whole| source.disk != disk || shared(&source.folders, &folder) == 0;
    // The folder that the far ones of a disk share, by the first folder they
    // are in
    let of = |source: &Whole| (source.disk.clone(), source.folders.first().cloned());
    let mut common: HashMap<(String, Option<String>), Vec<String>> = HashMap::new();
    for source in sources.iter().filter(|source| far(source)) {
        let held = common.entry(of(source)).or_insert_with(|| source.folders.clone());
        held.truncate(shared(held, &source.folders));
    }
    // Where a name leads, at each server whose root is the map's folder or
    // one around it
    let leads = |name: &[String]| -> Vec<String> {
        let at = (0..=folder.len()).map(|root| {
            let mut path: Vec<&str> = folder[root..].iter().map(String::as_str).collect();
            for part in name {
                if part == ".." {
                    path.pop();
                } else {
                    path.push(part);
                }
            }
            format!("{root}/{}", path.join("/"))
        });
        at.collect()
    };
    let mut taken: HashSet<String> = HashSet::new();
    let named = sources.iter().enumerate().map(|(i, source)| {
        let from = if far(source) { &common[&of(source)] } else { &folder };
        let same = shared(from, &source.folders);
        let up = from[same..].iter().map(|_| "..".to_string());
        let parts: Vec<String> = up.chain(source.folders[same..].iter().cloned()).chain([source.name.clone()]).collect();
        let (address, name) = match leads(&parts) {
            address if address.iter().any(|at| taken.contains(at)) => {
                // (no part of a path has a `/` in it)
                let numbered = [format!("/@{}", i + 1), source.name.clone()];
                (leads(&numbered), format!("@{}/{}", i + 1, encoded(&source.name)))
            }
            address => (address, parts.iter().map(|part| encoded(part)).collect::<Vec<_>>().join("/")),
        };
        taken.extend(address);
        name
    });
    named.collect()
}

/// A part of an address, as `encodeURIComponent` writes it.
fn encoded(part: &str) -> String {
    let mut out = String::new();
    for &byte in part.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// A number as a source map writes it: 5 bits a digit, the sign the lowest.
fn vlq(out: &mut String, value: i64) {
    let mut rest = value.unsigned_abs() << 1 | u64::from(value < 0);
    loop {
        let more = if rest >= 32 { 32 } else { 0 };
        out.push(DIGITS[(rest % 32 + more) as usize] as char);
        rest >>= 5;
        if rest == 0 {
            return;
        }
    }
}

/// The numbers of a segment of a map.
pub fn from_vlq(segment: &str) -> Vec<i64> {
    let (mut out, mut value, mut scale) = (Vec::new(), 0u64, 0);
    for digit in segment.bytes().filter_map(|c| DIGITS.iter().position(|digit| *digit == c)) {
        value |= (digit as u64 % 32).checked_shl(scale).unwrap_or(0);
        scale += 5;
        if digit < 32 {
            out.push(if value & 1 == 1 { -((value >> 1) as i64) } else { (value >> 1) as i64 });
            (value, scale) = (0, 0);
        }
    }
    out
}

fn leb(out: &mut Vec<u8>, mut value: usize) {
    while value >= 128 {
        out.push((value % 128) as u8 | 128);
        value /= 128;
    }
    out.push(value as u8);
}

fn text(value: &str) -> Vec<u8> {
    let mut out = Vec::new();
    leb(&mut out, value.len());
    out.extend(value.as_bytes());
    out
}

/// Adds a custom section to a module.
fn section(wasm: &mut Vec<u8>, name: &str, content: &[u8]) {
    let name = text(name);
    wasm.push(0);
    leb(wasm, name.len() + content.len());
    wasm.extend(name);
    wasm.extend(content);
}

/// The part of a name section that names the functions, those a module
/// imports first, which a stack trace and a browser's tools show.
fn name_map(names: impl Iterator<Item = Option<String>>) -> Vec<u8> {
    let (mut count, mut known) = (0, Vec::new());
    for (i, name) in names.enumerate() {
        if let Some(name) = name {
            count += 1;
            leb(&mut known, i);
            known.extend(text(&name));
        }
    }
    let mut body = Vec::new();
    leb(&mut body, count);
    body.extend(known);
    let mut out = vec![1];
    leb(&mut out, body.len());
    out.extend(body);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_are_named_from_the_map_with_no_folder_of_the_machine() {
        let names = |output: &str, sources: &[&str]| source_names(sources, output).join(" ");
        assert_eq!(
            names("/home/me/app/out/a.wasm", &["/home/me/app/src/a b#.ents", "/home/me/lib/\u{e9}.ents"]),
            "../src/a%20b%23.ents ../../lib/%C3%A9.ents"
        );
        assert_eq!(names("/tmp/a.wasm", &["/home/me/app/a.ents", "/home/me/app/lib/b.ents"]), "a.ents lib/b.ents");
        assert_eq!(names("C:\\app\\out\\a.wasm", &["C:\\app\\src\\a.ents"]), "../src/a.ents");
        assert_eq!(names("D:\\out\\a.wasm", &["C:\\app\\src\\a.ents", "C:\\app\\lib\\b.ents"]), "src/a.ents lib/b.ents");
        assert_eq!(names("\\\\host\\app\\a.wasm", &["\\\\host\\app\\src\\a.ents"]), "src/a.ents");
        // Where a `\` parts no folders it is a letter of a name
        assert_eq!(names("/app/out\\a.wasm", &["/app/src\\a.ents"]), "src%5Ca.ents");
        assert_eq!(Whole::of("/app/out\\a.wasm").name, "out\\a.wasm");
        assert_eq!(Whole::of("C:\\app\\out\\a.wasm").name, "a.wasm");
    }

    /// Where a name leads on a server that has the folder of the map at
    /// `folders`.
    fn served(name: &str, folders: &[&str]) -> Vec<String> {
        let mut path: Vec<String> = folders.iter().map(|folder| folder.to_string()).collect();
        for part in name.split('/') {
            match part {
                ".." => drop(path.pop()),
                part => path.push(part.to_string()),
            }
        }
        path
    }

    #[test]
    fn each_source_has_an_address_of_its_own() {
        let distinct = |output: &str, sources: &[&str]| {
            let names = source_names(sources, output);
            let folders: Vec<&str> = output.split('/').skip(1).collect();
            let folders = &folders[..folders.len() - 1];
            for root in 0..=folders.len() {
                let addresses: HashSet<Vec<String>> = names.iter().map(|name| served(name, &folders[root..])).collect();
                assert_eq!(addresses.len(), sources.len(), "{names:?} from {root}");
            }
            names.join(" ")
        };
        // With nothing shared but the disk, a source keeps the folders it
        // shares with others
        assert_eq!(
            distinct("/tmp/a.wasm", &["/home/me/app/m.ents", "/home/me/app/lib/b.ents", "/opt/x/m.ents", "/m.ents"]),
            "m.ents lib/b.ents @3/m.ents @4/m.ents"
        );
        assert_eq!(distinct("/home/me/app/a.wasm", &["/home/me/app/m.ents", "/opt/lib/m.ents"]), "m.ents @2/m.ents");
        // A `..` is nothing at a server's root
        assert_eq!(distinct("/home/me/app/a.wasm", &["/home/me/app/lib/m.ents", "/home/me/lib/m.ents"]), "lib/m.ents @2/m.ents");
        assert_eq!(
            distinct("/home/me/app/out/a.wasm", &["/home/me/app/src/m.ents", "/home/me/lib/m.ents"]),
            "../src/m.ents ../../lib/m.ents"
        );
    }

    #[test]
    fn a_number_of_a_map_is_read_as_it_is_written() {
        let written = |value: i64| {
            let mut out = String::new();
            vlq(&mut out, value);
            out
        };
        assert_eq!([0, 1, -1, 15, 16, -16, 511, 512].map(written).join(" "), "A C D e gB hB +f ggB");
        let values = [0, 1, -1, 15, 16, -17, 1023, -1024, 123_456_789, -(1 << 40)];
        assert_eq!(from_vlq(&values.map(written).concat()), values);
    }
}
