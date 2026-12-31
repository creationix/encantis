//! A second source of programs: a case of the spec that the Rust compiler
//! takes, with a type, an operator, a number, a name or a word swapped for
//! another, two lines swapped, or a line taken out or written twice.

use encantis_core::syntax::Rule;
use encantis_core::{compile, Options};

use super::rng::Rng;
use crate::spec::{all_cases, repo_root};

/// The module cases of the spec that use nothing the Rust compiler does not
/// do yet, each once.
pub fn cases() -> Vec<String> {
    let all = all_cases(&repo_root()).unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for case in &all {
        if Rule::named(case.rule()) != Some(Rule::Module) {
            continue;
        }
        let source = &case.block.content;
        if source.len() > 1500 || !seen.insert(source.clone()) {
            continue;
        }
        let compiled = compile(source, Options { tests: true, ..Options::default() });
        if compiled.unsupported().next().is_none() {
            out.push(source.clone());
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Space,
    Word,
    Number,
    Operator,
    Other,
}

const OPERATORS: [&str; 40] = [
    "<<<=", ">>>=", "<<<", ">>>", "<<=", ">>=", "&&", "||", "==", "!=", "<=", ">=", "<<", ">>", "+=", "-=", "*=", "/=", "%=", "&=", "|=",
    "^=", "=>", "->", "+", "-", "*", "/", "%", "&", "|", "^", "<", ">", "=", "!", "~", ":", ",", "#",
];

/// The source in pieces that a swap can replace: its words, numbers and
/// operators, with what is between them kept as it is.
fn pieces(source: &str) -> Vec<(Kind, String)> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        let c = bytes[i];
        let kind = if c.is_ascii_whitespace() {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            Kind::Space
        } else if c.is_ascii_alphabetic() || c == b'_' {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            Kind::Word
        } else if c.is_ascii_digit() {
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || (bytes[i] == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)))
            {
                // (the sign of an exponent)
                if matches!(bytes[i], b'e' | b'E') && matches!(bytes.get(i + 1), Some(b'-' | b'+')) && !source[start..i].starts_with("0x") {
                    i += 1;
                }
                i += 1;
            }
            Kind::Number
        } else if c == b'"' || c == b'\'' {
            i += 1;
            while i < bytes.len() && bytes[i] != c && bytes[i] != b'\n' {
                i += if bytes[i] == b'\\' { 2 } else { 1 };
            }
            i = (i + 1).min(bytes.len());
            Kind::Other
        } else if source[i..].starts_with("//") {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            Kind::Other
        } else if let Some(op) = OPERATORS.iter().find(|op| source[i..].starts_with(**op)) {
            i += op.len();
            Kind::Operator
        } else {
            i += 1;
            while i < bytes.len() && !source.is_char_boundary(i) {
                i += 1;
            }
            Kind::Other
        };
        out.push((kind, source[start..i.min(bytes.len())].to_string()));
    }
    out
}

const TYPES: [&str; 11] = ["u8", "i8", "u16", "i16", "u32", "i32", "u64", "i64", "f32", "f64", "bool"];
const NUMBERS: [&str; 30] = [
    "0",
    "1",
    "2",
    "7",
    "31",
    "32",
    "33",
    "63",
    "64",
    "127",
    "128",
    "255",
    "256",
    "300",
    "65535",
    "65536",
    "2147483647",
    "2147483648",
    "4294967295",
    "4294967296",
    "9223372036854775807",
    "9223372036854775808",
    "18446744073709551615",
    "18446744073709551616",
    "0.0",
    "0.5",
    "1.5",
    "0.1",
    "1.0e-60",
    "1.0e40",
];
/// Words that stand where each other does.
const WORDS: [&[&str]; 9] = [
    &["break", "continue", "return"],
    &["while", "if"],
    &["loop", "do"],
    &["true", "false"],
    &["as", "to", "within", "asbits"],
    &["min", "max", "abs", "sqrt", "ceil", "floor", "trunc", "nearest", "copysign", "clz", "ctz", "popcnt", "mul_hi"],
    &["def", "global"],
    &["assert", "defer", "return"],
    &["elif", "else"],
];
const GROUPS: [&[&str]; 7] = [
    &["+", "-", "*", "/", "%"],
    &["&", "|", "^"],
    &["<<", ">>", "<<<", ">>>"],
    &["==", "!=", "<", ">", "<=", ">="],
    &["&&", "||"],
    &["=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<=", ">>=", "<<<=", ">>>="],
    &["-", "~", "!"],
];
const KEYWORDS: [&str; 30] = [
    "func", "inline", "export", "let", "def", "global", "if", "elif", "else", "while", "loop", "for", "in", "do", "break", "continue",
    "return", "when", "defer", "assert", "test", "as", "to", "within", "asbits", "true", "false", "memory", "comptime", "type",
];

fn swap_piece(rng: &mut Rng, parts: &mut [(Kind, String)]) -> bool {
    let at = rng.below(parts.len());
    let (kind, text) = parts[at].clone();
    let with: Option<String> = match kind {
        Kind::Word if TYPES.contains(&text.as_str()) => Some(rng.pick(&TYPES).to_string()),
        Kind::Word if KEYWORDS.contains(&text.as_str()) || WORDS.iter().any(|g| g.contains(&text.as_str())) => {
            match WORDS.iter().find(|g| g.contains(&text.as_str())) {
                Some(group) => Some(rng.pick(group).to_string()),
                // (a word that stands alone is taken out: export, inline)
                None if matches!(text.as_str(), "export" | "inline") => Some(String::new()),
                None => None,
            }
        }
        Kind::Word => {
            // Another name of the program
            let names: Vec<&String> = parts
                .iter()
                .filter(|(k, t)| *k == Kind::Word && !KEYWORDS.contains(&t.as_str()) && !TYPES.contains(&t.as_str()))
                .map(|(_, t)| t)
                .collect();
            match names.is_empty() {
                true => None,
                false => Some(rng.pick(&names).to_string()),
            }
        }
        Kind::Number => Some(rng.pick(&NUMBERS).to_string()),
        Kind::Operator => {
            let groups: Vec<&&[&str]> = GROUPS.iter().filter(|g| g.contains(&text.as_str())).collect();
            match groups.is_empty() {
                true => None,
                false => {
                    let group: &[&str] = rng.pick(&groups);
                    Some(rng.pick(group).to_string())
                }
            }
        }
        _ => None,
    };
    match with {
        Some(with) if with != text => {
            parts[at].1 = with;
            true
        }
        _ => false,
    }
}

fn change_lines(rng: &mut Rng, source: &str) -> String {
    let mut lines: Vec<&str> = source.lines().collect();
    if lines.len() < 2 {
        return source.to_string();
    }
    let at = rng.below(lines.len() - 1);
    match rng.below(3) {
        0 => lines.swap(at, at + 1),
        1 => {
            lines.remove(at);
        }
        _ => lines.insert(at, lines[at]),
    }
    lines.join("\n") + "\n"
}

/// A case of the spec, changed in one to three places.
pub fn mutant(rng: &mut Rng, cases: &[String]) -> String {
    let mut source = rng.pick(cases).clone();
    // (now and then a declaration of another case beside it)
    if rng.chance(10) {
        let other = rng.pick(cases);
        source = format!("{}\n{}", source.trim_end(), other);
    }
    for _ in 0..1 + rng.weighted(&[6, 3, 1]) {
        if rng.chance(15) {
            source = change_lines(rng, &source);
            continue;
        }
        let mut parts = pieces(&source);
        if parts.is_empty() {
            break;
        }
        for _ in 0..20 {
            if swap_piece(rng, &mut parts) {
                break;
            }
        }
        source = parts.into_iter().map(|(_, text)| text).collect();
    }
    source
}
