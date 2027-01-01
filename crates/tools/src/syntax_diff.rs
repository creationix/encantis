//! The Rust parser's syntax errors beside the TypeScript parser's, case by
//! case (`spec --syntax ORACLE.jsonl`): whether both read a source, and
//! where both refuse it, whether they say the same sentence at the same line
//! and column.
//!
//! A line of the oracle is a case of the spec, named by its `id`, or a
//! source of its own, with its `content` and the `rule` it starts from. Its
//! `parse` is the TypeScript parser's whole message, or null. Where that
//! message ends with the parser generator's own `Expected ...`, only the
//! place is compared: the list of what was expected is the generator's.

use std::collections::{HashMap, HashSet};

use encantis_core::span::LineIndex;
use encantis_core::syntax::{parse_rule, Rule};
use serde_json::Value;

use crate::spec::Case;

#[derive(Default, Debug)]
pub struct Tally {
    pub compared: usize,
    /// A rule this parser does not start from, or an id that is no case
    pub skipped: usize,
    pub both_accept: usize,
    /// The same place, and the same sentence where it is TypeScript's own
    pub same: usize,
    /// TypeScript's own sentence, and another sentence or place here
    pub other_sentence: usize,
    /// `Expected ...` there, at another place here
    pub other_place: usize,
    pub only_rust_accepts: usize,
    pub only_rust_refuses: usize,
    /// One of the two refuses it alone, in a case that is marked as a known
    /// bug of the TypeScript compiler
    pub known_bugs: usize,
    /// Cases of the spec the oracle has no answer for, where it is one of
    /// the spec's cases
    pub unanswered: usize,
    pub lines: Vec<String>,
}

/// The line, the column and the sentence of a TypeScript syntax error: its
/// first line says where. What is wrong is the rest of that line and all
/// after it, where it has a rest (a literal the language refuses, which may
/// have lines of its own), and else the last line, after the source lines.
pub fn their_error(message: &str) -> (u32, u32, &str) {
    let first = message.lines().next().unwrap_or("");
    let last = message.lines().last().unwrap_or("");
    let place = first.strip_prefix("Line ").and_then(|rest| {
        let (line, rest) = rest.split_once(", col ")?;
        let (col, rest) = rest.split_once(':')?;
        Some((line.parse().ok()?, col.parse().ok()?, rest))
    });
    match place {
        Some((line, col, rest)) if !rest.trim().is_empty() => (line, col, message[first.len() - rest.len()..].trim_start()),
        Some((line, col, _)) => (line, col, last),
        None => (0, 0, last),
    }
}

pub fn diff(cases: &[Case], oracle: &str, list_places: bool) -> Tally {
    let by_id: HashMap<String, &Case> = cases.iter().map(|c| (c.id(), c)).collect();
    let mut tally = Tally::default();
    // An oracle of the spec's cases answers each of them; one of other
    // sources (its rows have their own) answers for those
    let mut answered: HashSet<String> = HashSet::new();
    let mut of_the_spec = true;
    for (n, line) in oracle.lines().enumerate() {
        let Ok(theirs) = serde_json::from_str::<Value>(line) else { continue };
        let id = theirs.get("id").and_then(Value::as_str).map_or_else(|| format!("line {}", n + 1), str::to_string);
        let case = by_id.get(&id);
        of_the_spec &= theirs.get("content").is_none();
        // (what its parser said is the answer, though its checker threw
        // after that: `spec --diff` says so)
        if theirs.get("parse").is_some() {
            answered.insert(id.clone());
        } else {
            // (no answer: the parser threw, or the row says nothing)
            continue;
        }
        let content = theirs.get("content").and_then(Value::as_str).or(case.map(|c| c.block.content.as_str()));
        let rule = theirs.get("rule").and_then(Value::as_str).or(case.map(|c| c.rule()));
        let (Some(source), Some(rule)) = (content, rule.and_then(Rule::named)) else {
            tally.skipped += 1;
            continue;
        };
        tally.compared += 1;
        let ours = parse_rule(source, rule).err();
        let their_message = theirs.get("parse").and_then(Value::as_str);
        let shown = || format!("{id} ({})\n    {source:?}", rule_name(rule));
        if ours.is_some() != their_message.is_some() && case.is_some_and(|c| c.block.known_bug.is_some()) {
            tally.known_bugs += 1;
            continue;
        }
        match (ours, their_message) {
            (None, None) => tally.both_accept += 1,
            (None, Some(message)) => {
                tally.only_rust_accepts += 1;
                let (line, col, sentence) = their_error(message);
                tally.lines.push(format!("{}\n    rust: reads it\n    ts:   {line}:{col} {sentence}", shown()));
            }
            (Some(error), None) => {
                tally.only_rust_refuses += 1;
                let (line, col) = LineIndex::new(source).line_col(source, error.span.start);
                tally.lines.push(format!("{}\n    rust: {line}:{col} {}\n    ts:   reads it", shown(), error.message));
            }
            (Some(error), Some(message)) => {
                let (line, col) = LineIndex::new(source).line_col(source, error.span.start);
                let (their_line, their_col, sentence) = their_error(message);
                let same_place = (line, col) == (their_line, their_col);
                let generated = sentence.starts_with("Expected") && !sentence.contains("does not end before this declaration");
                if same_place && (generated || sentence == error.message) {
                    tally.same += 1;
                    continue;
                }
                if generated {
                    tally.other_place += 1;
                    if !list_places {
                        continue;
                    }
                } else {
                    tally.other_sentence += 1;
                }
                tally.lines.push(format!(
                    "{}\n    rust: {line}:{col} {}\n    ts:   {their_line}:{their_col} {sentence}",
                    shown(),
                    error.message
                ));
            }
        }
    }
    if of_the_spec {
        for case in cases.iter().filter(|c| Rule::named(c.rule()).is_some() && !answered.contains(&c.id())) {
            tally.unanswered += 1;
            tally.lines.push(format!("{} is not answered: the oracle has no row for it, or its parser threw", case.id()));
        }
    }
    tally
}

fn rule_name(rule: Rule) -> &'static str {
    match rule {
        Rule::Module => "Module",
        Rule::Expr => "Expr",
        Rule::Type => "Type",
        Rule::Statement => "Statement",
        Rule::Decl => "Declaration",
    }
}

/// `spec --syntax ORACLE.jsonl [--places]`: the differences, then the counts.
/// It fails where the two parsers differ on a case.
/// With `--places`, also the cases where TypeScript says `Expected ...` at
/// another place than this parser fails at.
pub fn main(cases: &[Case], args: &[String]) {
    let Some(path) = args.first() else {
        eprintln!("usage: spec --syntax oracle.jsonl [--places]");
        std::process::exit(2);
    };
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| {
        eprintln!("{path}: {e}");
        std::process::exit(1);
    });
    let tally = diff(cases, &text, args.iter().any(|a| a == "--places"));
    for line in &tally.lines {
        println!("{line}");
    }
    println!(
        "compared {}: both read {}, both refuse {} (the same {}, another sentence or place for a sentence of TypeScript's {}, \
         another place for an Expected {}), only Rust reads {}, only Rust refuses {}; not compared {}, not answered {}; \
         known bugs of the TypeScript parser {}",
        tally.compared,
        tally.both_accept,
        tally.same + tally.other_sentence + tally.other_place,
        tally.same,
        tally.other_sentence,
        tally.other_place,
        tally.only_rust_accepts,
        tally.only_rust_refuses,
        tally.skipped,
        tally.unanswered,
        tally.known_bugs
    );
    // (the two parsers are held to each other: a difference fails the run,
    // and so does a case that is compared with nothing)
    if tally.other_sentence + tally.other_place + tally.only_rust_accepts + tally.only_rust_refuses + tally.unanswered > 0 {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_of_one_line_and_of_several() {
        assert_eq!(their_error("Line 1, col 19: '' holds no character"), (1, 19, "'' holds no character"));
        assert_eq!(their_error("Line 2, col 7:\n  1 | a\n> 2 | b\n      ^\nset was removed"), (2, 7, "set was removed"));
    }

    #[test]
    fn sources_of_the_oracle_s_own_are_compared() {
        let oracle = [
            r#"{"rule":"Expr","content":"1 + 2","parse":null}"#,
            r#"{"rule":"Expr","content":"1 +","parse":"Line 1, col 4:\n> 1 | 1 +\n         ^\nExpected a digit"}"#,
            r#"{"rule":"Module","content":"def x = ''","parse":"Line 1, col 9: nothing this parser says"}"#,
            r#"{"rule":"Pattern","content":"(a, b)","parse":null}"#,
        ]
        .join("\n");
        let tally = diff(&[], &oracle, false);
        assert_eq!((tally.compared, tally.skipped, tally.both_accept, tally.same, tally.other_sentence), (3, 1, 1, 1, 1));
        assert_eq!(tally.lines.len(), 1);
    }
}
