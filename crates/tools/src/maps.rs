//! The source maps of this compiler: what holds of each one by itself, and
//! beside the released command's (`map-oracle.ts`), where the two compilers
//! make the same module.

use std::collections::{HashMap, HashSet};

use encantis_cli::code::functions;
use encantis_cli::optimize::{binaryen_version, optimize_by_plan, Mode, Plan};
use encantis_cli::sourcemap::{from_vlq, function_names, with_source_map, Build, Mapped};
use encantis_core::syntax::ast::Ast;
use encantis_core::syntax::{parse, Rule};
use encantis_core::wasm::emit::emit;
use encantis_core::{compile_sources, Options};
use serde_json::Value;

use crate::diff::read_listed;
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
    /// (but for what is known to be another place: `known`)
    pub known: usize,
    pub other: usize,
    pub other_modules: usize,
    pub unanswered: usize,
    /// Of cases that the other has a known bug in, and no map for
    pub bugs: usize,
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
    /// The source, the line and the column of an offset, from 0.
    pub fn place(&self, offset: usize) -> Option<[usize; 3]> {
        self.segments[..self.segments.partition_point(|(at, _)| *at <= offset)].last()?.1
    }

    /// The place of an offset, as `file:line:column`, from 1.
    pub fn at(&self, offset: usize) -> Option<String> {
        let [source, line, column] = self.place(offset)?;
        Some(format!("{}:{}:{}", self.sources[source], line + 1, column + 1))
    }

    /// The source from a place on.
    fn from(&self, [source, line, column]: [usize; 3]) -> &str {
        let content = &self.contents[source];
        let start = if line == 0 { Some(0) } else { content.match_indices('\n').nth(line - 1).map(|(at, _)| at + 1) };
        let text = start.map_or("", |start| &content[start..]);
        let mut units = 0;
        let at = text.char_indices().find(|(_, c)| {
            units += c.len_utf16();
            units > column
        });
        at.map_or("", |(at, _)| &text[at..])
    }

    /// The source from a place to the end of its line.
    fn text(&self, place: [usize; 3]) -> &str {
        self.from(place).lines().next().unwrap_or("")
    }

    /// The name at a place, and what comes after it.
    fn name(&self, place: [usize; 3]) -> (&str, &str) {
        let text = self.from(place);
        let (name, rest) = text.split_at(text.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(text.len()));
        (name, past_spaces(rest))
    }
}

/// A text past the spaces and the comments it starts with.
fn past_spaces(mut text: &str) -> &str {
    loop {
        text = text.trim_start();
        let rest = match text.get(..2) {
            Some("//") => text.split_once('\n'),
            Some("/*") => text[2..].split_once("*/"),
            _ => return text,
        };
        text = rest.map_or("", |(_, rest)| rest);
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
    let listed = read_listed("differs-maps.txt");
    for case in cases {
        // (what the compiler makes of a case with a bug the other has is not compared)
        if Rule::named(case.rule()) != Some(Rule::Module) {
            continue;
        }
        let Ok(sources) = case.sources(&case.block.content, false) else { continue };
        let row = oracle.map(|oracle| oracle.get(&case.id()));
        // (beside the released command's, the module is the one it writes)
        let options = Options { check_host: case.block.check_host, as_released: row.is_some(), ..Options::default() };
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
        let mut right = HashSet::new();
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
            if mode.is_none() {
                let names = function_names(&build).unwrap_or_default();
                tally.lines.extend(stray(&wasm, &mapped.map, &names).into_iter().map(|why| format!("{}: {why}", case.id())));
            }
            tally.lines.extend(wrong(&wasm, &mapped).into_iter().map(|why| format!("{} {key}: {why}", case.id())));
            let theirs = row.map(|row| row.and_then(|row| row.get(key)));
            // (one that the other refuses or fails on is a bug of it, which
            // the spec has to know by name)
            if theirs == Some(None) && case.block.known_bug.is_some() {
                tally.bugs += 1;
            } else if theirs == Some(None) {
                tally.unanswered += 1;
                let why = row.flatten().and_then(|row| row.get("threw")).and_then(Value::as_str).unwrap_or("the oracle has none");
                tally.lines.push(format!("{} {key}: no map to compare with: {why}", case.id()));
            }
            if let Some(theirs) = theirs.flatten() {
                // (an optimized module may have the code of a call, and not
                // the call)
                if mode.is_none() {
                    right = right_places(&wasm, &mapped.map, &function_names(&build).unwrap_or_default());
                }
                let before = (tally.other, tally.lines.len());
                compared(&mut tally, &format!("{} {key} (key {})", case.id(), case.key()), (&wasm, &mapped, &build), &right, theirs);
                if tally.other > before.0 && listed.contains_key(&case.key()) {
                    tally.other = before.0;
                    tally.lines.truncate(before.1);
                    tally.known += 1;
                }
            }
            let (Ok(read), Ok(code)) = (read(&mapped.map), functions(&wasm)) else { continue };
            for instruction in code.iter().flat_map(|f| f.named()) {
                *if read.at(instruction.at).is_some() { &mut tally.placed } else { &mut tally.nowhere } += 1;
            }
        }
    }
    tally
}

/// The words a statement starts with that is not itself what traps in it.
const STATEMENTS: [&str; 10] = ["let", "set", "if", "elif", "else", "while", "return", "defer", "assert", "func"];

/// The calls of a module, as the compiler writes it, that are not at a name
/// that is called in the source, and what can trap that is at the statement
/// it is in and not at its own place. Not those of a function that the
/// host's edge puts around another.
fn stray(wasm: &[u8], map: &str, names: &[Option<String>]) -> Vec<String> {
    let (Ok(map), Ok(code)) = (read(map), functions(wasm)) else { return Vec::new() };
    let (printed, imports) = (printed(wasm), names.len() - code.len().min(names.len()));
    let name = |n: usize| names.get(n).and_then(Option::as_deref).unwrap_or("");
    let own = code.iter().zip(imports..).filter(|(_, n)| !name(*n).ends_with("%entry"));
    let own = own.flat_map(|(function, n)| function.named().map(move |i| (i.at, n)));
    let strays = own.filter_map(|(at, n)| {
        let line = printed.get(&at)?;
        if trap_of(line).is_some() {
            let word = map.place(at).map_or("", |place| map.name(place).0);
            return STATEMENTS.contains(&word).then(|| format!("{} has {line} at the {word} it is in", name(n)));
        }
        let called = name(line.strip_prefix("call ")?.parse().ok()?);
        let said = map.place(at).map(|place| (map.name(place), map.text(place)));
        let right = said.as_ref().is_some_and(|((name, rest), _)| !name.is_empty() && rest.starts_with('('));
        let text = || said.map_or("nowhere".to_string(), |(_, text)| text.chars().take(40).collect());
        (!right && !called.ends_with("%host")).then(|| format!("{} calls {called} at {}", name(n), text()))
    });
    strays.collect()
}

/// The places of a program's calls by the name of what each calls, and of
/// its instructions that can trap by what each is, where the source has
/// that: each is where it has to be.
fn right_places(wasm: &[u8], map: &str, names: &[Option<String>]) -> HashSet<[usize; 3]> {
    let Ok(map) = read(map) else { return HashSet::new() };
    let right = printed(wasm).into_iter().filter_map(|(at, line)| {
        let place = map.place(at)?;
        is_there(&line, names, &map, place)?.then_some(place)
    });
    right.collect()
}

/// Whether a call is at the name of what it calls, and an instruction that
/// can trap at what it is for; none for any other instruction.
fn is_there(line: &str, names: &[Option<String>], read: &Read, place: [usize; 3]) -> Option<bool> {
    let Some(number) = line.strip_prefix("call ") else { return Some(traps_there(trap_of(line)?, read, place)) };
    // (`sort<u32>` of `module$sort`, and `f.nested%entry`)
    let name = names.get(number.parse::<usize>().ok()?)?.as_deref()?.split(['<', '%']).next()?;
    Some(name.rsplit(['$', '.']).next() == Some(read.name(place).0))
}

/// A map beside the oracle's: the same, where the modules are. `right` are
/// the places of the program that are known to be right.
fn compared(tally: &mut Tally, id: &str, (wasm, ours, build): (&[u8], &Mapped, &Build), right: &HashSet<[usize; 3]>, theirs: &Value) {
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
    let mut excused = 0;
    let mut lines = vec![format!("{id}: another map")];
    if text("wasm") != hex(&ours.wasm) {
        lines.push("  other names".to_string());
    }
    match (read(&ours.map), read(text("map")), functions(wasm)) {
        (Ok(ours), Ok(theirs), Ok(code)) => {
            if ours.sources != theirs.sources || ours.contents != theirs.contents {
                lines.push(format!("  sources {:?}, there {:?}", ours.sources, theirs.sources));
            }
            let printed = printed(wasm);
            let names = function_names(build).unwrap_or_default();
            let trees: Vec<Option<Ast>> = ours.contents.iter().map(|text| parse(text).ok()).collect();
            let imports = names.len() - code.len().min(names.len());
            for (n, function) in code.iter().enumerate() {
                for at in std::iter::once(function.start).chain(function.named().map(|i| i.at)) {
                    let (own, their) = (ours.at(at), theirs.at(at));
                    if own == their {
                        continue;
                    }
                    let what = if at == function.start { "the function" } else { printed.get(&at).map_or("", String::as_str) };
                    let both = ours.place(at).zip(theirs.place(at));
                    let there = |own| is_there(what, &names, &ours, own).unwrap_or(right.contains(&own));
                    if both.is_some_and(|(own, their)| known((&ours, own), (&theirs, their), &trees, there(own))) {
                        excused += 1;
                    } else {
                        let name = names.get(imports + n).cloned().flatten().unwrap_or_default();
                        let said = |place: Option<String>| place.unwrap_or("nowhere".to_string());
                        lines.push(format!("  {name} byte {at} {what}: {}, there {}", said(own), said(their)));
                    }
                }
            }
        }
        (Err(why), ..) | (_, Err(why), _) | (_, _, Err(why)) => lines.push(why),
    }
    if lines.len() == 1 && excused > 0 {
        tally.known += 1;
        return;
    }
    if lines.len() == 1 {
        lines.push("  (not in any place)".to_string());
    }
    tally.other += 1;
    tally.lines.push(lines.join("\n"));
}

/// The text of each instruction of a module, by its offset.
pub fn printed(wasm: &[u8]) -> HashMap<usize, String> {
    let mut text = String::new();
    let lines = wasmprinter::Config::new().offsets_and_lines(wasm, &mut text).into_iter().flatten();
    lines.filter_map(|(at, line)| Some((at? as usize, line.trim().to_string()))).collect()
}

/// Whether a place is another than the released command's for a reason that
/// is known, and that the source shows to be right (reference 1.5: each
/// statement, call, condition and instruction that can trap has its line and
/// column).
///
/// - A call and what can trap has its place, and so has what goes on from
///   it, where the released command may give it that of what it is in: a
///   call with no arguments always, and others where the value is an operand
///   of `min`, is not used, or is a constant. So the two places are in one
///   statement, and `there` is that ours is the instruction's: what it is
///   stands there (`is_there`), or, of any other, one of the places that
///   are right by that does (`right_places`).
/// - What a `def` computes where the program runs is where its name stands,
///   and not where the `def` is.
fn known(ours: (&Read, [usize; 3]), theirs: (&Read, [usize; 3]), trees: &[Option<Ast>], there: bool) -> bool {
    let of_def =
        |(read, [source, line, _]): (&Read, [usize; 3])| read.text([source, line, 0]).split_whitespace().take(2).any(|word| word == "def");
    // (the statement or the declaration that a place is in, the innermost)
    let around = |(read, place): (&Read, [usize; 3])| {
        let ast = trees[place[0]].as_ref()?;
        let at = (read.contents[place[0]].len() - read.from(place).len()) as u32;
        let spans = ast.stmts.iter().map(|stmt| stmt.span).chain(ast.decls.iter().map(|decl| decl.span));
        Some((place[0], spans.filter(|span| span.start <= at && at < span.end).min_by_key(|span| span.end - span.start)?))
    };
    there && around(ours).is_some_and(|own| around(theirs) == Some(own)) || of_def(theirs) && !of_def(ours)
}

/// What of an instruction can trap, as its text has it: none where it
/// can't. (A store is the statement it is.)
fn trap_of(line: &str) -> Option<&str> {
    let (_, op) = line.split_once('.').filter(|(ty, _)| matches!(*ty, "i32" | "i64" | "f32" | "f64"))?;
    ["load", "div_", "rem_", "trunc_f"].iter().any(|trap| op.starts_with(trap)).then_some(op)
}

/// Whether an instruction that can trap is at what it is for in the source:
/// a load at a name after a dot, a `*` or an index, a division at its
/// operator, and a float made an integer at its cast.
fn traps_there(op: &str, read: &Read, place: [usize; 3]) -> bool {
    let text = read.text(place);
    match op {
        _ if op.starts_with("load") => {
            let [source, line, column] = place;
            let after_dot = column > 0 && read.text([source, line, column - 1]).starts_with('.');
            // (an element that `??` tests is where it starts, as the choice)
            after_dot || text.starts_with(['[', '*']) || text.contains("??")
        }
        _ if op.starts_with("div") => text.starts_with('/'),
        _ if op.starts_with("rem") => text.starts_with('%'),
        _ => text.starts_with("to"),
    }
}
