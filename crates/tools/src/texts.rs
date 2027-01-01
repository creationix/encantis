//! The programs inside the TypeScript compiler's own tests, which the Rust
//! compiler is held to as well (`texts`). `test-texts.ts` writes down every
//! text those tests give the parser; this picks which to compare, and says
//! where the two compilers differ on them, with what the fuzzer knows of the
//! differences that are on purpose (`fuzz::compare`). Each other one is
//! listed in `texts-differ.txt` with why, and the list is a ratchet: a text
//! that is not in it and differs is new.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{json, Value};

use crate::execute::{run, Which};
use crate::format_diff::Program;
use crate::fuzz::{compare, Answer, Server, Verdict};
use crate::spec::key;

/// What is written of a text that differs before anyone has looked why.
pub const OPEN: &str = "not looked at yet";

/// The list of the texts that differ: a text's name, a tab, and why. Two
/// tests may ask for the same text, which has the name of the first of them
/// that was run, so a text is found here by its hash.
pub fn list_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("texts-differ.txt")
}

/// A text's hash, out of its name.
fn hash(id: &str) -> &str {
    id.rsplit_once(' ').map_or(id, |(_, hash)| hash)
}

/// What the list says, by the hash of a text: its name there, and why.
fn read_list() -> HashMap<String, (String, String)> {
    let text = std::fs::read_to_string(list_path()).unwrap_or_default();
    let lines = text.lines().filter(|line| !line.starts_with('#'));
    lines.filter_map(|line| line.split_once('\t')).map(|(id, why)| (hash(id).to_string(), (id.to_string(), why.to_string()))).collect()
}

/// The list as it is after a comparison of all the texts: what differs, each
/// with why as it was written, and nothing else.
pub fn write_list(tally: &Tally) -> std::io::Result<usize> {
    let path = list_path();
    let head: String = std::fs::read_to_string(&path).unwrap_or_default().lines().take_while(|l| l.starts_with('#')).fold(
        String::new(),
        |mut head, line| {
            head.push_str(line);
            head.push('\n');
            head
        },
    );
    let new = tally.found.values().flatten().map(|found| (found.id.clone(), OPEN.to_string()));
    let all: BTreeMap<String, String> = tally.listed.clone().into_iter().chain(new).collect();
    let lines: Vec<String> = all.iter().map(|(id, why)| format!("{id}\t{why}\n")).collect();
    std::fs::write(path, head + &lines.concat())?;
    Ok(all.len())
}

/// A program of a test: its name (the test file and a hash of the text) and
/// its text.
pub struct Text {
    pub id: String,
    pub content: String,
}

/// The texts that `test-texts.ts` wrote in a folder, each once, by file and
/// line. Of the texts that one line of a test asks for, `most` at the most: a
/// test that makes its programs at random asks for thousands, and one written
/// by hand for a few. Which of them are taken follows from the texts alone.
/// The `held` are left out: some tests read the repository's own programs,
/// which are compared with the spec and change from day to day.
pub fn pick(folder: &Path, most: usize, held: &[Program]) -> std::io::Result<Vec<Text>> {
    let mut lines: BTreeMap<(String, u64), BTreeSet<String>> = BTreeMap::new();
    for entry in std::fs::read_dir(folder)? {
        for row in std::fs::read_to_string(entry?.path())?.lines() {
            let Ok(row) = serde_json::from_str::<Value>(row) else { continue };
            let (Some(file), Some(content)) = (row.get("file").and_then(Value::as_str), row.get("content").and_then(Value::as_str)) else {
                continue;
            };
            let line = row.get("line").and_then(Value::as_u64).unwrap_or(0);
            lines.entry((file.to_string(), line)).or_default().insert(content.to_string());
        }
    }
    let held: HashSet<&str> = held.iter().map(|program| program.source.trim()).collect();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut picked = Vec::new();
    for ((file, _), texts) in lines {
        let mut named: Vec<Text> = texts
            .into_iter()
            .filter(|text| !text.trim().is_empty() && !held.contains(text.trim()) && !seen.contains(text))
            .map(|content| Text { id: key(&file, "", &content), content })
            .collect();
        // (by the hash, which is as good as at random)
        named.sort_by(|a, b| a.id.cmp(&b.id));
        named.truncate(most);
        seen.extend(named.iter().map(|text| text.content.clone()));
        picked.extend(named);
    }
    Ok(picked)
}

/// A text as `fuzz-oracle.ts` is asked of it.
pub fn asked(text: &Text) -> Value {
    json!({ "id": text.id, "content": text.content, "run": false })
}

/// The texts of a file that `asked` wrote.
pub fn read(cases: &str) -> Vec<Text> {
    let field = |row: &Value, name: &str| row.get(name).and_then(Value::as_str).map(str::to_string);
    cases
        .lines()
        .filter_map(|row| serde_json::from_str::<Value>(row).ok())
        .filter_map(|row| Some(Text { id: field(&row, "id")?, content: field(&row, "content")? }))
        .collect()
}

/// A program the two compilers differ on.
pub struct Found {
    pub id: String,
    pub content: String,
    pub detail: String,
}

#[derive(Default)]
pub struct Tally {
    /// How many came out how
    pub counts: BTreeMap<String, usize>,
    /// What differs and no reason is known for, by the kind of difference
    pub found: BTreeMap<String, Vec<Found>>,
    /// The listed texts that were compared, and do not differ any more
    pub stale: Vec<String>,
    /// Those that differ, with why: what the list was before, for these
    pub listed: BTreeMap<String, String>,
}

/// What each exported function without parameters of a module gives.
fn calls(wasm: Option<&str>) -> Option<Vec<(String, String)>> {
    let hex = wasm?;
    let bytes: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect();
    run(&bytes?, Which::Exports).ok().map(|ran| ran.calls)
}

/// Holds this compiler to the answers of the TypeScript one, `fuzz-oracle.ts`'s.
pub fn diff(texts: &[Text], answers: &str, workers: usize) -> Tally {
    let answers: HashMap<String, Value> = answers
        .lines()
        .filter_map(|row| serde_json::from_str::<Value>(row).ok())
        .filter_map(|row| Some((row.get("id")?.as_str()?.to_string(), row)))
        .collect();
    let listed = read_list();
    let tally = Mutex::new(Tally::default());
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..workers.max(1) {
            scope.spawn(|| {
                // (in a process of its own: a program that ends the compiler
                // is a difference as any other)
                let mut rust = Server::rust(Duration::from_secs(20));
                encantis_cli::with_stack(|| {
                    while let Some(text) = texts.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let verdict = verdict(&mut rust, text, answers.get(&text.id));
                        let mut tally = tally.lock().unwrap();
                        let how = match (verdict, listed.get(hash(&text.id))) {
                            (Verdict::Differ(..) | Verdict::Alone(..), Some((id, why))) => {
                                tally.listed.insert(id.clone(), why.clone());
                                format!("listed: {why}")
                            }
                            (Verdict::Differ(kind, detail) | Verdict::Alone(kind, detail), None) => {
                                let found = Found { id: text.id.clone(), content: text.content.clone(), detail };
                                tally.found.entry(kind).or_default().push(found);
                                "differ".to_string()
                            }
                            (same, listed) => {
                                if let Some((id, _)) = listed {
                                    tally.stale.push(id.clone());
                                }
                                match same {
                                    Verdict::Same(how) => how.to_string(),
                                    Verdict::Skip(why) => format!("not compared: {why}"),
                                    _ => unreachable!("matched above"),
                                }
                            }
                        };
                        *tally.counts.entry(how).or_default() += 1;
                    }
                })
            });
        }
    });
    let mut tally = tally.into_inner().unwrap();
    for found in tally.found.values_mut() {
        found.sort_by_key(|f| (f.content.len(), f.id.clone()));
    }
    tally.stale.sort();
    tally
}

fn verdict(rust: &mut Server, text: &Text, answer: Option<&Value>) -> Verdict {
    let Some(answer) = answer else {
        return Verdict::Differ("not answered".into(), "the oracle has no row for it\n".into());
    };
    let (mut ours, mut theirs) = (Answer::read(rust.ask(&asked(text)), false), Answer::read(Ok(answer.clone()), true));
    if ours.wasm.is_some() && theirs.wasm.is_some() && ours.wasm != theirs.wasm {
        (ours.calls, theirs.calls) = (calls(ours.wasm.as_deref()), calls(theirs.wasm.as_deref()));
    }
    match compare(&text.content, &ours, &theirs) {
        // One mistake is one error (the reference's introduction), and the
        // TypeScript compiler often says more: what it makes of a value that
        // it refused. Half of the texts are programs with a mistake made on
        // purpose, so this is a rule here and no list. The spec holds each
        // error of each of its cases.
        Verdict::Differ(..) if !ours.errors.is_empty() && ours.errors.first() == theirs.errors.first() => {
            Verdict::Same("refused by both, with the same first error and others after it")
        }
        verdict => verdict,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The list names each text once, with why, and is sorted: what
    /// `--update` writes is what stands there.
    #[test]
    fn the_list_says_why() {
        let text = std::fs::read_to_string(list_path()).expect("the list is there");
        let lines: Vec<&str> = text.lines().filter(|line| !line.starts_with('#')).collect();
        for line in &lines {
            let (id, why) = line.split_once('\t').expect("a name, a tab and why");
            assert!(id.rsplit_once(' ').is_some_and(|(file, hash)| file.ends_with(".test.ts") && hash.len() == 16), "{line}");
            assert!(!why.is_empty() && why != OPEN, "{id} has no reason yet");
        }
        assert!(lines.windows(2).all(|two| two[0] < two[1]), "the list is sorted, and names nothing twice");
    }

    /// Of the texts that one line asks for so many are taken, the same ones
    /// whatever else is there, a text that two lines ask for is one, and a
    /// program of the repository is none.
    #[test]
    fn a_line_gives_so_many() {
        let dir = std::env::temp_dir().join(format!("encantis-texts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let row = |line: u64, content: &str| json!({ "file": "a.test.ts", "line": line, "content": content }).to_string() + "\n";
        let many: String = (0..40).map(|i| row(1, &format!("def a = {i}"))).collect();
        std::fs::write(dir.join("1.jsonl"), many + &row(2, "def b = 1") + &row(3, "def b = 1") + &row(4, " ") + &row(5, "def c = 1\n"))
            .unwrap();
        let held = [Program { id: "a.md:1".into(), source: "def c = 1".into() }];
        let taken = |most: usize| pick(&dir, most, &held).unwrap().into_iter().map(|text| text.content).collect::<Vec<_>>();
        let (few, all) = (taken(5), taken(usize::MAX));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((few.len(), all.len()), (6, 41));
        assert!(few.iter().all(|text| all.contains(text)) && few.contains(&"def b = 1".to_string()));
    }
}
