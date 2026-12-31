//! Whether two modules are the same but for where their data lies. The
//! reference gives an order to the data of a module (9.0), and none to the
//! cells of one literal.

use std::collections::{BTreeMap, HashSet};

use encantis_core::data::DATA_START;

/// The bytes of the data segments of a module, as printed: where each lies.
fn segments(module: &str) -> Vec<(u32, Vec<u8>)> {
    let segment = |line: &str| -> Option<(u32, Vec<u8>)> {
        let (at, text) = line.trim().strip_prefix("(data ")?.split_once("(i32.const ")?.1.split_once(") \"")?;
        let text = text.trim_end_matches(')').strip_suffix('"')?.as_bytes();
        let (mut bytes, mut i) = (Vec::new(), 0);
        while i < text.len() {
            if text[i] != b'\\' {
                bytes.push(text[i]);
                i += 1;
                continue;
            }
            let hex = text.get(i + 1..i + 3).and_then(|two| u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok());
            bytes.push(match (hex, text.get(i + 1)?) {
                (Some(byte), _) => byte,
                (None, b't') => b'\t',
                (None, b'n') => b'\n',
                (None, b'r') => b'\r',
                (None, other) => *other,
            });
            i += if hex.is_some() { 3 } else { 2 };
        }
        Some((at.parse().ok()?, bytes))
    };
    module.lines().filter_map(segment).collect()
}

/// Whether two modules, as printed, are the same but for where their data
/// lies: every instruction is the same but for the addresses it writes out,
/// each address of one is one address of the other, and what lies from it
/// to the next is the same, the addresses in it by the same rule. Neither
/// has data that the other has not.
pub fn data_moved(a: &str, b: &str) -> bool {
    let code = |module: &str| -> Vec<String> {
        let lines = module.lines().map(str::trim).filter(|line| !line.starts_with("(data "));
        lines.map(|line| line.trim_end_matches(')').to_string()).collect()
    };
    let (ours, theirs) = (segments(a), segments(b));
    // (else what differs is a number)
    if ours == theirs {
        return false;
    }
    let byte = |data: &[(u32, Vec<u8>)], at: u32| -> Option<u8> {
        let (from, bytes) = data.iter().find(|(from, bytes)| (*from..*from + bytes.len() as u32).contains(&at))?;
        Some(bytes[(at - from) as usize])
    };
    let word = |data: &[(u32, Vec<u8>)], at: u32| u32::from_le_bytes([0, 1, 2, 3].map(|i| byte(data, at + i).unwrap_or(0)));
    let (mut to, mut back) = (BTreeMap::new(), BTreeMap::new());
    let mut one = |x: u32, y: u32| *to.entry(x).or_insert(y) == y && *back.entry(y).or_insert(x) == x;
    let (code_a, code_b) = (code(a), code(b));
    if code_a.len() != code_b.len() {
        return false;
    }
    let mut todo = Vec::new();
    for (x, y) in code_a.iter().zip(&code_b) {
        if x == y {
            continue;
        }
        let number = |line: &str| line.strip_prefix("i32.const ")?.parse::<u32>().ok();
        let (Some(x), Some(y)) = (number(x), number(y)) else { return false };
        if x.min(y) < DATA_START as u32 || !one(x, y) {
            return false;
        }
        todo.push((x, y));
    }
    // (up to the next address that is named, or the last byte that is not
    // zero: what follows may be another cell there)
    let named: HashSet<(u32, u32)> = todo.iter().copied().collect();
    let mut starts: Vec<u32> = todo.iter().map(|&(x, _)| x).collect();
    starts.extend(ours.iter().map(|(at, _)| *at));
    starts.sort_unstable();
    let mut met = HashSet::new();
    let mut walked: Vec<std::ops::Range<u32>> = Vec::new();
    let mut walked_there: Vec<std::ops::Range<u32>> = Vec::new();
    // (data that no other address led to lies where it did: the last
    // first, as data lies after what it holds the address of)
    let mut rest = ours.iter().rev().map(|(at, _)| *at);
    loop {
        let Some((x, y)) = todo.pop() else {
            match rest.by_ref().find(|at| !walked.iter().any(|walked| walked.contains(at))) {
                Some(at) => todo.push((at, at)),
                None => return theirs.iter().all(|(at, _)| walked_there.iter().any(|walked| walked.contains(at))),
            }
            continue;
        };
        if !met.insert((x, y)) {
            continue;
        }
        let next = starts[starts.partition_point(|&at| at <= x)..].first().copied();
        let next = next.or(ours.iter().map(|(at, bytes)| at + bytes.len() as u32).max()).unwrap_or(x);
        let last = (x..next).rev().find(|&at| byte(&ours, at).is_some_and(|byte| byte != 0)).map_or(x, |at| at + 1);
        walked.push(x..last.max(x + 1));
        walked_there.push(y..y + (last.max(x + 1) - x));
        let mut at = x;
        while at < last {
            let there = y + (at - x);
            if at % 4 == 0 && there % 4 == 0 && word(&ours, at) != word(&theirs, there) {
                // (an address: the code names it, or data lies there)
                let (held, held_there) = (word(&ours, at), word(&theirs, there));
                let lies = byte(&ours, held).is_some() && byte(&theirs, held_there).is_some();
                if (lies || named.contains(&(held, held_there))) && one(held, held_there) {
                    todo.push((held, held_there));
                    at += 4;
                    continue;
                }
            }
            if byte(&ours, at).unwrap_or(0) != byte(&theirs, there).unwrap_or(0) {
                return false;
            }
            at += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two modules whose cells lie in another order are told from two that
    /// hold other numbers, in the code or in the data.
    #[test]
    fn data_that_moved_is_no_other_data() {
        let module = |code: [u32; 3], data: &str| {
            let code: String = code.iter().map(|n| format!("    i32.const {n}\n")).collect();
            format!("(module\n  (func (;0;) (type 0)\n{code}  )\n  (memory (;0;) 1)\n{data})\n")
        };
        let ours = "  (data (;0;) (i32.const 8) \"\\01\\05\")\n  (data (;1;) (i32.const 12) \"\\08\\00\\00\\00\\02\")\n  (data (;2;) (i32.const 20) \"ab\")\n";
        let theirs = "  (data (;0;) (i32.const 8) \"ab\")\n  (data (;1;) (i32.const 10) \"\\01\\05\")\n  (data (;2;) (i32.const 12) \"\\0a\\00\\00\\00\\02\")\n";
        let a = module([12, 20, 3], ours);
        assert!(data_moved(&a, &module([12, 8, 3], theirs)));
        // Another number in the code, one address for another, and the
        // same data
        assert!(!data_moved(&a, &module([12, 8, 4], theirs)));
        assert!(!data_moved(&a, &module([8, 12, 3], theirs)));
        assert!(!data_moved(&a, &module([12, 21, 3], ours)));
        // Data that one of them has alone
        let more = format!("{theirs}  (data (;3;) (i32.const 24) \"cd\")\n");
        assert!(!data_moved(&a, &module([12, 8, 3], &more)));
        assert!(!data_moved(&module([12, 8, 3], &more), &a));
        // Other bytes, behind an address as well, and a number that is no address
        assert!(!data_moved(&a, &module([12, 8, 3], &theirs.replace("\"ab", "\"ac"))));
        assert!(!data_moved(&a, &module([12, 8, 3], &theirs.replace("\\01\\05", "\\01\\06"))));
        assert!(!data_moved(&a, &module([12, 8, 3], &theirs.replace("\\02\")", "\\03\")"))));
    }
}
