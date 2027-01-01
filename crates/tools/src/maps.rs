//! The source maps of this compiler: what holds of each one by itself, and
//! beside the released command's (`map-oracle.ts`), where the two compilers
//! make the same module.

use std::collections::HashMap;

use encantis_cli::code::functions;
use encantis_cli::optimize::{binaryen_version, optimize_by_plan, Mode, Plan};
use encantis_cli::sourcemap::{from_vlq, function_names, with_source_map, Build, Mapped};
use encantis_core::syntax::Rule;
use encantis_core::wasm::emit::emit;
use encantis_core::{compile_sources, Options};
use serde_json::Value;

use crate::spec::Case;

/// Where the module of each case is written, as `map-oracle.ts` has it.
const OUTPUT: &str = "/out/a.wasm";

pub const MODES: [(&str, Option<Mode>); 3] = [("plain", None), ("optimize", Some(Mode::Optimize)), ("release", Some(Mode::Release))];

#[derive(Default, Debug)]
pub struct Tally {
    /// Maps made, and the instructions in them, by whether they have a place
    pub maps: usize,
    pub placed: usize,
    pub nowhere: usize,
    /// Of an oracle's: modules of the same bytes, whose maps are the same,
    /// and those of other bytes, which are not compared
    pub same: usize,
    pub other: usize,
    pub other_modules: usize,
    pub unanswered: usize,
    pub lines: Vec<String>,
}

/// A map, read: from each offset on, the source, the line and the column.
pub struct Read {
    pub sources: Vec<String>,
    pub contents: Vec<String>,
    pub segments: Vec<(usize, Option<[usize; 3]>)>,
}

/// Reads a map back, or says what in it is no number of a map's.
pub fn read(map: &str) -> Result<Read, String> {
    let map: Value = serde_json::from_str(map).map_err(|e| e.to_string())?;
    let texts = |key: &str| -> Vec<String> {
        map[key].as_array().into_iter().flatten().map(|text| text.as_str().unwrap_or("").to_string()).collect()
    };
    let mut was = [0i64; 4];
    let mut segments = Vec::new();
    for segment in map["mappings"].as_str().ok_or("no mappings")?.split(',').filter(|segment| !segment.is_empty()) {
        let numbers = from_vlq(segment);
        if !matches!(numbers.len(), 1 | 4) {
            return Err(format!("the segment {segment} has {} numbers", numbers.len()));
        }
        numbers.iter().zip(&mut was).for_each(|(by, was)| *was += by);
        let number = |i: usize| usize::try_from(was[i]).map_err(|_| format!("the segment {segment} leads to {}", was[i]));
        let place = if numbers.len() == 4 { Some([number(1)?, number(2)?, number(3)?]) } else { None };
        segments.push((number(0)?, place));
    }
    Ok(Read { sources: texts("sources"), contents: texts("sourcesContent"), segments })
}

impl Read {
    /// The place of an offset, as `file:line:column`, from 1.
    pub fn at(&self, offset: usize) -> Option<String> {
        let (_, place) = self.segments[..self.segments.partition_point(|(at, _)| *at <= offset)].last()?;
        place.map(|[source, line, column]| format!("{}:{}:{}", self.sources[source], line + 1, column + 1))
    }
}

/// What does not hold of a map that has to hold of each (reference 1.5): the
/// module is the one without a map and two sections after it, each offset is
/// the start of a function or of an instruction, offsets go up, and a place
/// is in its source, on a character of it.
pub fn wrong(plain: &[u8], mapped: &Mapped) -> Vec<String> {
    let mut out = Vec::new();
    if !mapped.partial.is_empty() {
        out.push(format!("code of {} was not found again", mapped.partial.join(", ")));
    }
    if !mapped.wasm.starts_with(plain) {
        out.push("the module is another with a map".to_string());
    }
    if let Err(why) = encantis_cli::validate(&mapped.wasm) {
        out.push(format!("the module with a map is none: {why}"));
    }
    let (read, code) = match (read(&mapped.map), functions(&mapped.wasm)) {
        (Ok(read), Ok(code)) => (read, code),
        (Err(why), _) | (_, Err(why)) => return vec![why],
    };
    let starts: Vec<usize> = code.iter().flat_map(|f| std::iter::once(f.start).chain(f.named().map(|i| i.at))).collect();
    let lines: Vec<Vec<usize>> =
        read.contents.iter().map(|text| text.split('\n').map(|line| line.encode_utf16().count()).collect()).collect();
    if read.segments.windows(2).any(|two| two[0].0 >= two[1].0) {
        out.push("the offsets do not go up".to_string());
    }
    if read.segments.windows(2).any(|two| two[0].1 == two[1].1) {
        out.push("a place is there twice, one after the other".to_string());
    }
    for (at, place) in &read.segments {
        if starts.binary_search(at).is_err() {
            out.push(format!("no instruction starts at byte {at}"));
        }
        if let Some([source, line, column]) = place {
            if lines.get(*source).and_then(|lines| lines.get(*line)).is_none_or(|length| column >= length) {
                out.push(format!("byte {at} is at {source}:{line}:{column}, which is not there"));
            }
        }
    }
    out
}

/// The maps of every case that has a module, in so many of `MODES`, each
/// held to what has to hold, and to the oracle's where there is one.
pub fn check<'a>(cases: impl Iterator<Item = &'a Case>, modes: usize, oracle: Option<&HashMap<String, Value>>) -> Tally {
    let mut tally = Tally::default();
    for case in cases {
        // (what the compiler makes of a case with a bug the other has is not compared)
        if Rule::named(case.rule()) != Some(Rule::Module) {
            continue;
        }
        let Ok(sources) = case.sources(&case.block.content, false) else { continue };
        let options = Options { check_host: case.block.check_host, ..Options::default() };
        let Some(alone) = compile_sources(&sources, options).module else { continue };
        let compiled = compile_sources(&sources, Options { places: true, ..options });
        let Some(module) = compiled.module else {
            tally.lines.push(format!("{} has no module where its places are asked for", case.id()));
            continue;
        };
        let unoptimized = emit(&module);
        if unoptimized != emit(&alone) {
            tally.lines.push(format!("{} is another module where its places are asked for", case.id()));
        }
        let row = oracle.map(|oracle| oracle.get(&case.id()));
        if row == Some(None) && case.block.known_bug.is_none() {
            tally.unanswered += 1;
        }
        for (key, mode) in MODES.into_iter().take(modes) {
            let (wasm, plan): (Vec<u8>, Option<&'static Plan>) = match mode {
                None => (unoptimized.clone(), None),
                Some(_) if binaryen_version().is_none() => continue,
                Some(mode) => match optimize_by_plan(&unoptimized, mode) {
                    Ok(made) => made,
                    Err(why) => {
                        tally.lines.push(format!("{} {key}: {why}", case.id()));
                        continue;
                    }
                },
            };
            let build =
                Build { sources: &sources, module: &module, places: &compiled.places, unoptimized: &unoptimized, wasm: &wasm, plan };
            let mapped = match with_source_map(&build, OUTPUT) {
                Ok(mapped) => mapped,
                Err(why) => {
                    tally.lines.push(format!("{} {key} has no map: {why}", case.id()));
                    continue;
                }
            };
            tally.maps += 1;
            tally.lines.extend(wrong(&wasm, &mapped).into_iter().map(|why| format!("{} {key}: {why}", case.id())));
            let theirs = row.flatten().and_then(|row| row.get(key));
            if let Some(theirs) = theirs {
                compared(&mut tally, &format!("{} {key}", case.id()), (&wasm, &mapped, &build), theirs);
            }
            let (Ok(read), Ok(code)) = (read(&mapped.map), functions(&wasm)) else { continue };
            for instruction in code.iter().flat_map(|f| f.named()) {
                *if read.at(instruction.at).is_some() { &mut tally.placed } else { &mut tally.nowhere } += 1;
            }
        }
    }
    tally
}

/// A map beside the oracle's: the same, where the modules are.
fn compared(tally: &mut Tally, id: &str, (wasm, ours, build): (&[u8], &Mapped, &Build), theirs: &Value) {
    let text = |key: &str| theirs.get(key).and_then(Value::as_str).unwrap_or("");
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    if !text("wasm").starts_with(&hex(wasm)) {
        tally.other_modules += 1;
        return;
    }
    if text("wasm") == hex(&ours.wasm) && text("map") == ours.map {
        tally.same += 1;
        return;
    }
    tally.other += 1;
    let mut lines = vec![format!("{id}: another map")];
    match (read(&ours.map), read(text("map")), functions(wasm)) {
        (Ok(ours), Ok(theirs), Ok(code)) => {
            if ours.sources != theirs.sources || ours.contents != theirs.contents {
                lines.push(format!("  sources {:?}, there {:?}", ours.sources, theirs.sources));
            }
            let printed = printed(wasm);
            let names = function_names(build).unwrap_or_default();
            let imports = names.len() - code.len().min(names.len());
            for (n, function) in code.iter().enumerate() {
                for at in std::iter::once(function.start).chain(function.named().map(|i| i.at)) {
                    let (own, their) = (ours.at(at), theirs.at(at));
                    if own != their {
                        let name = names.get(imports + n).cloned().flatten().unwrap_or_default();
                        let what = if at == function.start { "the function" } else { printed.get(&at).map_or("", String::as_str) };
                        let said = |place: Option<String>| place.unwrap_or("nowhere".to_string());
                        lines.push(format!("  {name} byte {at} {what}: {}, there {}", said(own), said(their)));
                    }
                }
            }
        }
        (Err(why), ..) | (_, Err(why), _) | (_, _, Err(why)) => lines.push(why),
    }
    if lines.len() == 1 {
        lines.push("  (the names, or the order)".to_string());
    }
    tally.lines.push(lines.join("\n"));
}

/// The text of each instruction of a module, by its offset.
fn printed(wasm: &[u8]) -> HashMap<usize, String> {
    let mut text = String::new();
    let lines = wasmprinter::Config::new().offsets_and_lines(wasm, &mut text).into_iter().flatten();
    lines.filter_map(|(at, line)| Some((at? as usize, line.trim().to_string()))).collect()
}
