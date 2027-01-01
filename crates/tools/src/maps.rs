//! The source maps of this compiler: what holds of each one by itself, and
//! beside the released command's (`map-oracle.ts`), where the two compilers
//! make the same module.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

use encantis_cli::code::functions;
use encantis_cli::optimize::{binaryen_version, optimize_by_plan, Mode, Plan};
use encantis_cli::sourcemap::{from_vlq, function_names, with_source_map, Build, Mapped};
use encantis_core::span::Span;
use encantis_core::syntax::ast::{AssignOp, Ast, BinOp, DeclKind, ExprKind, StmtKind};
use encantis_core::syntax::lexer::{lex, Kw, Tok, Token, P};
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
    /// What each source reads as, and its tokens, when they are asked for
    trees: OnceCell<Vec<Option<Ast>>>,
    tokens: OnceCell<Vec<Vec<Token>>>,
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
    Ok(Read::new(texts("sources"), texts("sourcesContent"), segments))
}

impl Read {
    fn new(sources: Vec<String>, contents: Vec<String>, segments: Vec<(usize, Option<[usize; 3]>)>) -> Self {
        Read { sources, contents, segments, trees: OnceCell::new(), tokens: OnceCell::new() }
    }

    /// The source, the line and the column of an offset, from 0.
    pub fn place(&self, offset: usize) -> Option<[usize; 3]> {
        self.segments[..self.segments.partition_point(|(at, _)| *at <= offset)].last()?.1
    }

    /// The place of an offset, as `file:line:column`, from 1.
    pub fn at(&self, offset: usize) -> Option<String> {
        self.place(offset).map(|place| self.named(place))
    }

    /// A place as `file:line:column`, from 1. Maps of the same sources may
    /// number them differently: each by where its code first comes from them.
    fn named(&self, [source, line, column]: [usize; 3]) -> String {
        format!("{}:{}:{}", self.sources[source], line + 1, column + 1)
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

    /// Where a place is in its source.
    fn offset(&self, place: [usize; 3]) -> u32 {
        (self.contents[place[0]].len() - self.from(place).len()) as u32
    }

    /// What the source of a place reads as, and where in that it is.
    fn tree(&self, place: [usize; 3]) -> Option<(&Ast, u32)> {
        let trees = self.trees.get_or_init(|| self.contents.iter().map(|text| parse(text).ok()).collect());
        Some((trees[place[0]].as_ref()?, self.offset(place)))
    }

    /// The token that starts at a place, and the one before it, whatever
    /// stands between them.
    fn token(&self, place: [usize; 3]) -> Option<(Option<Tok>, Tok)> {
        let tokens = &self.tokens.get_or_init(|| self.contents.iter().map(|text| lex(text)).collect())[place[0]];
        let at = tokens.binary_search_by_key(&self.offset(place), |token| token.span.start).ok()?;
        Some((at.checked_sub(1).map(|before| tokens[before].kind), tokens[at].kind))
    }

    /// The statement or the declaration that a place is in, the innermost.
    fn around(&self, place: [usize; 3]) -> Option<(usize, Span)> {
        let (ast, at) = self.tree(place)?;
        let spans = ast.stmts.iter().map(|stmt| stmt.span).chain(ast.decls.iter().map(|decl| decl.span));
        Some((place[0], spans.filter(|span| span.start <= at && at < span.end).min_by_key(|span| span.end - span.start)?))
    }

    /// The name of the `def` that a place is in.
    fn def(&self, place: [usize; 3]) -> Option<&str> {
        let (ast, at) = self.tree(place)?;
        ast.decls.iter().filter(|decl| decl.span.start <= at && at < decl.span.end).find_map(|decl| match &decl.kind {
            DeclKind::Def { name, .. } => Some(name.text.as_str()),
            DeclKind::Export { item, .. } => match &item.kind {
                DeclKind::Def { name, .. } => Some(name.text.as_str()),
                _ => None,
            },
            _ => None,
        })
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
            let names = function_names(&build).unwrap_or_default();
            let imports = names.len() - code.len().min(names.len());
            let named = code.iter().zip(names.iter().skip(imports));
            let own = named.filter(|(_, name)| !name.as_deref().is_some_and(is_added)).map(|(function, _)| function);
            for instruction in own.flat_map(|f| f.named()) {
                *if read.at(instruction.at).is_some() { &mut tally.placed } else { &mut tally.nowhere } += 1;
            }
        }
    }
    tally
}

/// The calls of a module, as the compiler writes it, that are not at a name
/// that is called in the source, or at the operator that the compiler calls a
/// function for, and what can trap that is not at the operator that does. Not
/// those of a function that the host's edge puts around another, or that the
/// compiler adds.
fn stray(wasm: &[u8], map: &str, names: &[Option<String>]) -> Vec<String> {
    let (Ok(map), Ok(code)) = (read(map), functions(wasm)) else { return Vec::new() };
    let (printed, imports) = (printed(wasm), names.len() - code.len().min(names.len()));
    let name = |n: usize| names.get(n).and_then(Option::as_deref).unwrap_or("");
    let own = code.iter().zip(imports..).filter(|(_, n)| !name(*n).ends_with("%entry") && !is_added(name(*n)));
    let own = own.flat_map(|(function, n)| {
        let before = std::iter::once(None).chain(function.named().map(|i| printed.get(&i.at)));
        function.named().zip(before).map(move |(i, before)| (i.at, before, n))
    });
    let strays = own.filter_map(|(at, before, n)| {
        let line = printed.get(&at)?;
        if let Some(op) = trap_of(line) {
            // (a division by a constant that is not 0 or -1 never does)
            let by = before.and_then(|line| line.split_once(".const ")).map(|(_, by)| by);
            let never = !op.starts_with("load") && by.is_some_and(|by| !["0", "-1"].contains(&by));
            let place = map.place(at);
            let right = never || place.is_some_and(|place| traps_there(op, &map, place));
            let text = place.map_or("nowhere", |place| map.text(place));
            return (!right).then(|| format!("{} has {line} at {text}", name(n)));
        }
        let called = name(line.strip_prefix("call ")?.parse().ok()?);
        let said = map.place(at).map(|place| (map.name(place), map.text(place)));
        let right = said.as_ref().is_some_and(|((name, rest), _)| !name.is_empty() && rest.starts_with('('))
            || map.place(at).is_some_and(|place| computes_there(called, &map, place));
        let text = || said.map_or("nowhere".to_string(), |(_, text)| text.chars().take(40).collect());
        (!right && !called.ends_with("%host")).then(|| format!("{} calls {called} at {}", name(n), text()))
    });
    strays.collect()
}

/// Whether a function is one that the compiler adds for an operation on wide
/// integers: nothing in it is in the source.
fn is_added(name: &str) -> bool {
    name.starts_with("__w") || name == "__mul_hi"
}

/// Whether what the compiler calls such a function for is at a place: its
/// operator, a cast, or an assignment.
fn computes_there(called: &str, read: &Read, place: [usize; 3]) -> bool {
    const OPERATORS: [(&str, &str); 16] = [
        ("add", "+"),
        ("sub", "-"),
        ("mul", "*"),
        ("and", "&"),
        ("or", "|"),
        ("xor", "^"),
        ("shl", "<<"),
        ("shr_u", ">>"),
        ("rotl", "<<<"),
        ("rotr", ">>>"),
        ("eq", "=="),
        ("ne", "!="),
        ("lt_u", "<"),
        ("gt_u", ">"),
        ("le_u", "<="),
        ("ge_u", ">="),
    ];
    let Some((_, op)) = called.strip_prefix("__w").and_then(|called| called.split_once('_')) else { return false };
    let text = read.from(place);
    let assigned = |by: Option<&str>| {
        read.tree(place).is_some_and(|(ast, at)| {
            ast.stmts.iter().filter(|stmt| stmt.span.start == at).any(|stmt| match &stmt.kind {
                StmtKind::Assign { op: AssignOp::Op(op), .. } => by.is_none_or(|by| by == op.text()),
                StmtKind::Assign { .. } => by.is_none(),
                _ => false,
            })
        })
    };
    match op {
        "neg" => text.starts_with('-'),
        "not" => text.starts_with('~'),
        "store" => assigned(None),
        _ if op.starts_with("sext_") => ["to", "as"].contains(&read.name(place).0),
        _ => OPERATORS.iter().any(|&(name, by)| name == op && (text.starts_with(by) || assigned(Some(by)))),
    }
}

/// The places of a program's calls by the name of what each calls, and of
/// its instructions that can trap by what each is, where the source has
/// that: each is where it has to be.
fn right_places(wasm: &[u8], map: &str, names: &[Option<String>]) -> HashSet<String> {
    let Ok(map) = read(map) else { return HashSet::new() };
    let right = printed(wasm).into_iter().filter_map(|(at, line)| {
        let place = map.place(at)?;
        is_there(&line, names, &map, place)?.then(|| map.named(place))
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
fn compared(tally: &mut Tally, id: &str, (wasm, ours, build): (&[u8], &Mapped, &Build), right: &HashSet<String>, theirs: &Value) {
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
            let imports = names.len() - code.len().min(names.len());
            for (n, function) in code.iter().enumerate() {
                for at in std::iter::once(function.start).chain(function.named().map(|i| i.at)) {
                    let (own, their) = (ours.at(at), theirs.at(at));
                    if own == their {
                        continue;
                    }
                    let what = if at == function.start { "the function" } else { printed.get(&at).map_or("", String::as_str) };
                    let both = ours.place(at).zip(theirs.place(at));
                    let leaves = |own| what == "unreachable" && ours.name(own).0 == "if";
                    let there = |own| is_there(what, &names, &ours, own).or_else(|| leaves(own).then_some(true));
                    if both.is_some_and(|(own, their)| known((&ours, own), (&theirs, their), there(own), right)) {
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
///   statement, and ours is the instruction's: what it is stands there
///   (`is_there`), or, of any other, it is one of the places that are right
///   by that (`right_places`). The end of a branch that leaves, where a
///   value is due, is at its `if`.
/// - What a `def` computes where the program runs is where its name stands,
///   and not where the `def` is.
fn known(ours: (&Read, [usize; 3]), theirs: (&Read, [usize; 3]), there: Option<bool>, right: &HashSet<String>) -> bool {
    let (own, their) = (ours.0.around(ours.1), theirs.0.around(theirs.1));
    let names = |def: &str| {
        let words = |text: &str| text.split(|c: char| !c.is_alphanumeric() && c != '_').any(|word| word == def);
        let end = own.map_or(0, |(_, span)| span.end as usize);
        let source = &ours.0.contents[ours.1[0]];
        source.get(source.len() - ours.0.from(ours.1).len()..end).is_some_and(words)
    };
    let of_def = || ours.0.def(ours.1).is_none() && theirs.0.def(theirs.1).is_some_and(names);
    there.unwrap_or_else(|| right.contains(&ours.0.named(ours.1))) && own.is_some() && own == their || there.is_none() && of_def()
}

/// What of an instruction can trap, as its text has it: none where it
/// can't. (A store is the statement it is.)
fn trap_of(line: &str) -> Option<&str> {
    let (_, op) = line.split_once('.').filter(|(ty, _)| matches!(*ty, "i32" | "i64" | "f32" | "f64"))?;
    ["load", "div_", "rem_", "trunc_f"].iter().any(|trap| op.starts_with(trap)).then_some(op)
}

/// Whether an instruction that can trap is at the operator that does: a load
/// at a name or a `*` after a dot or at an index, a division at its `/`, and
/// a float made an integer at its `to`. Or at what has no operator for it: a
/// `for`, which loads each element, an assignment as `a /= b`, a `??`, which
/// starts where its value does, and `cstr` and `cstr_len`, which look for an
/// end.
fn traps_there(op: &str, read: &Read, place: [usize; 3]) -> bool {
    let Some((before, token)) = read.token(place) else { return false };
    let (by, operator) = match op {
        _ if op.starts_with("trunc_f") => return token == Tok::Kw(Kw::To),
        _ if op.starts_with("div") => (Some(BinOp::Div), token == Tok::P(P::Slash)),
        _ if op.starts_with("rem") => (Some(BinOp::Rem), token == Tok::P(P::Percent)),
        _ => {
            let reaches = token == Tok::P(P::LBracket) || before == Some(Tok::P(P::Dot));
            (None, reaches || matches!(read.name(place).0, "cstr" | "cstr_len"))
        }
    };
    operator
        || read.tree(place).is_some_and(|(ast, at)| {
            let statement = ast.stmts.iter().filter(|stmt| stmt.span.start == at).any(|stmt| match &stmt.kind {
                StmtKind::For { .. } => by.is_none(),
                StmtKind::Assign { op: AssignOp::Op(op), .. } => by.is_none_or(|by| by == *op),
                _ => false,
            });
            let choice = |kind: &ExprKind| matches!(kind, ExprKind::Binary { op: BinOp::Coalesce, .. });
            statement || by.is_none() && ast.exprs.iter().any(|e| e.span.start == at && choice(&e.kind))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "\
def half = 0.5
def other = 2.0 * half
func g() -> u32 => 1
export func f(x: f32, p: *u32) -> f32 {
  let y = x * half
  let z = g() + g() * p.*
  return y + z to f32
}
";

    /// Whether an instruction at one place of the text, where the released
    /// command has it at another, is there for a reason that is known. Each
    /// is the line and what stands there.
    fn is_known(line: &str, ours: (usize, &str), theirs: (usize, &str)) -> bool {
        let read = Read::new(vec!["a.ents".into()], vec![TEXT.into()], Vec::new());
        let place = |(line, text): (usize, &str)| [0, line - 1, TEXT.lines().nth(line - 1).unwrap().rfind(text).unwrap()];
        let right = HashSet::from([(6, "g()"), (6, "* p")].map(|of| read.named(place(of))));
        let names = [Some("g".to_string()), Some("f".to_string())];
        known((&read, place(ours)), (&read, place(theirs)), is_there(line, &names, &read, place(ours)), &right)
    }

    #[test]
    fn another_place_is_known_only_for_what_the_instruction_is() {
        // A call at its name, and not at another or in another statement
        assert!(is_known("call 0", (6, "g()"), (6, "+ g")));
        assert!(!is_known("call 1", (6, "g()"), (6, "+ g")));
        assert!(!is_known("call 0", (6, "g()"), (5, "let")));
        assert!(!is_known("call 0", (6, "+ g"), (6, "let")));
        // A load at its `*`, which is no multiplication, and what goes on
        // from a call
        assert!(is_known("i32.load", (6, "*"), (6, "let")));
        assert!(!is_known("i32.load", (6, "* p"), (6, "let")));
        assert!(is_known("local.get 0", (6, "g()"), (6, "let")));
        assert!(!is_known("local.get 0", (6, "let"), (6, "+ g")));
        // What a def computes where the def is named, and not elsewhere
        assert!(is_known("f32.const 0.5", (5, "half"), (1, "0.5")));
        assert!(is_known("f32.mul", (5, "x * half"), (1, "0.5")));
        assert!(!is_known("f32.const 0.5", (7, "y"), (1, "0.5")));
        assert!(!is_known("f32.const 0.5", (2, "half"), (1, "0.5")));
        assert!(!is_known("f32.const 1", (5, "half"), (2, "2.0")));
    }
    #[test]
    fn what_traps_is_at_its_operator_past_a_comment_too() {
        let text = "export func f(p: *(a: *u32, b: u32), q: *u8) -> u32 => p./* a * */a./* the * */* + p. // b\n  b * q.* / 3";
        let read = Read::new(vec!["a.ents".into()], vec![text.into()], Vec::new());
        let traps = |op: &str| -> Vec<usize> {
            let place = |at: usize| match text[..at].rfind('\n') {
                Some(line) => [0, 1, at - line - 1],
                None => [0, 0, at],
            };
            (0..text.len()).filter(|&at| traps_there(op, &read, place(at))).collect()
        };
        let at = |what: &str, on: usize| text.find(what).unwrap() + on;
        assert_eq!(traps("load"), [at("/a./*", 1), at("*/* +", 2), at("  b * q", 2), at("q.* /", 2)]);
        assert_eq!(traps("div_u"), [at("/ 3", 0)]);
    }
}
