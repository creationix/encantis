//! The programs inside the TypeScript compiler's own tests, which the Rust
//! compiler is held to as well (`texts`). `test-texts.ts` writes down every
//! text those tests give the parser; this picks which to compare, and says
//! where the two compilers differ on them, with what the fuzzer knows of the
//! differences that are on purpose (`fuzz::compare`). Each other one is
//! listed in `texts-differ.txt`, with what the difference is (`kind`), a hash
//! of what the two said (`said`) and why, and the list is a ratchet: a text
//! that is not in it and differs is new, and so is one that differs in
//! another way than the list says, or of which a compiler says something else
//! than it did when the line was judged.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{json, Value};

use crate::execute::{run, Which};
use crate::format_diff::Program;
use crate::fuzz::{compare, Answer, Server, Verdict};
use crate::spec::{self, key};

/// What is written of a text that differs before anyone has looked why.
pub const OPEN: &str = "not looked at yet";

/// What a difference may be for the list to have it: what became of the
/// text in the two compilers. A crash of either, a module that is none and a
/// text that the oracle has no answer for are in no list (`kind`).
const KINDS: [(&str, &str); 6] = [
    ("errors", "both refuse it, and another error is first"),
    ("accepted", "it is built here and refused there"),
    ("refused", "it is refused here and built there"),
    ("limit", "it is built here, and there neither built nor refused"),
    ("bytes", "both build it, and no export without parameters gives another result"),
    ("results", "both build it, and one of those does, such as an address"),
];

/// The list of the texts that differ: a text's name, what the difference is,
/// the hash of what was said, and why, with a tab between. Two tests may ask for the same text, which
/// has the name of the first of them that was run, so a text is found here
/// by its hash.
pub fn list_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("texts-differ.txt")
}

/// A text's hash, out of its name.
fn hash(id: &str) -> &str {
    id.rsplit_once(' ').map_or(id, |(_, hash)| hash)
}

/// A line of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub id: String,
    pub is: Difference,
    pub why: String,
}

/// What a difference is that a list may have.
#[derive(Clone, Debug, PartialEq)]
pub struct Difference {
    /// One of `KINDS`
    pub kind: String,
    /// The hash of what the two compilers said of the text (`said`)
    pub said: String,
}

/// The list as it stands: what is said of it at its head, and its lines.
pub struct List {
    head: String,
    pub lines: Vec<Listed>,
}

impl List {
    pub fn read() -> Result<List, String> {
        std::fs::read_to_string(list_path()).map_err(|e| e.to_string()).and_then(|text| List::of(&text))
    }

    fn of(text: &str) -> Result<List, String> {
        let (head, lines): (Vec<&str>, Vec<&str>) = text.lines().partition(|line| line.starts_with('#'));
        let listed = |line: &&str| {
            let parts: Vec<&str> = line.split('\t').collect();
            match parts[..] {
                [id, kind, said, why] if KINDS.iter().any(|(name, _)| *name == kind) => {
                    Ok(Listed { id: id.into(), is: Difference { kind: kind.into(), said: said.into() }, why: why.into() })
                }
                _ => Err(format!("no name, kind, hash and why: {line}")),
            }
        };
        let lines = lines.iter().map(listed).collect::<Result<_, _>>()?;
        Ok(List { head: head.iter().map(|line| format!("{line}\n")).collect(), lines })
    }

    fn by_hash(&self) -> HashMap<&str, &Listed> {
        self.lines.iter().map(|listed| (hash(&listed.id), listed)).collect()
    }

    /// The list after a comparison: what differs in a way that a list may
    /// have is in it, a new one without why, and one that differs otherwise
    /// than it did with what was said of it, to be looked at again. What
    /// differs no more is out, and every other line stays: also that of a
    /// text that was not among these, but where they are `all` there are.
    pub fn after(&self, tally: &Tally, all: bool) -> List {
        let stale: HashSet<&str> = tally.stale.iter().map(|id| hash(id)).collect();
        let keeps = |line: &&Listed| !stale.contains(hash(&line.id)) && (!all || tally.compared.contains(hash(&line.id)));
        let mut lines: BTreeMap<String, Listed> =
            self.lines.iter().filter(keeps).map(|line| (hash(&line.id).to_string(), line.clone())).collect();
        for found in tally.found.values().flatten() {
            let Some(is) = found.is.clone() else { continue };
            let was = lines.get(hash(&found.id)).map_or(String::new(), |was| format!(" (as {}: {})", was.is.kind, was.why));
            let listed = Listed { id: found.id.clone(), is, why: format!("{OPEN}{was}") };
            lines.insert(hash(&found.id).to_string(), listed);
        }
        let mut lines: Vec<Listed> = lines.into_values().collect();
        lines.sort_by(|a, b| a.id.cmp(&b.id));
        List { head: self.head.clone(), lines }
    }

    pub fn write(&self) -> std::io::Result<()> {
        std::fs::write(list_path(), self.text())
    }

    fn text(&self) -> String {
        let lines = self.lines.iter().map(|Listed { id, is: Difference { kind, said }, why }| format!("{id}\t{kind}\t{said}\t{why}\n"));
        self.head.clone() + &lines.collect::<String>()
    }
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
            // (a line that ends early is of a test that was stopped)
            let row: Value = serde_json::from_str(row)?;
            let (Some(file), Some(content)) = (row.get("file").and_then(Value::as_str), row.get("content").and_then(Value::as_str)) else {
                return Err(std::io::Error::other(format!("no file and content: {row}")));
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

/// The texts of a file that `asked` wrote, all of it and at least one: what
/// is compared of a file cut short says nothing of the rest.
pub fn read(cases: &str) -> Result<Vec<Text>, String> {
    let text = |row: &str| {
        let row: Value = serde_json::from_str(row).ok()?;
        let field = |name: &str| row.get(name).and_then(Value::as_str).map(str::to_string);
        Some(Text { id: field("id")?, content: field("content")? })
    };
    let rows = cases.lines().enumerate().map(|(i, row)| text(row).ok_or(format!("line {} is no text", i + 1)));
    let texts = rows.collect::<Result<Vec<Text>, String>>()?;
    if texts.is_empty() {
        return Err("there is no text in it".into());
    }
    Ok(texts)
}

/// A program the two compilers differ on.
pub struct Found {
    pub id: String,
    pub content: String,
    pub detail: String,
    /// What the difference is, where a list may have it
    pub is: Option<Difference>,
}

#[derive(Default)]
pub struct Tally {
    /// How many came out how
    pub counts: BTreeMap<String, usize>,
    /// What differs and no reason is known for, by the kind of difference
    pub found: BTreeMap<String, Vec<Found>>,
    /// The listed texts that were compared, and do not differ any more
    pub stale: Vec<String>,
    /// The hash of each text that was compared
    pub compared: HashSet<String>,
}

/// What each exported function without parameters of a module gives.
fn calls(wasm: Option<&str>) -> Option<Vec<(String, String)>> {
    let hex = wasm?;
    let bytes: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect();
    run(&bytes?, Which::Exports).ok().map(|ran| ran.calls)
}

/// Holds this compiler to the answers of the TypeScript one, `fuzz-oracle.ts`'s.
pub fn diff(texts: &[Text], answers: &str, list: &List, workers: usize) -> Tally {
    let answers: HashMap<String, Value> = answers
        .lines()
        .filter_map(|row| serde_json::from_str::<Value>(row).ok())
        .filter_map(|row| Some((row.get("id")?.as_str()?.to_string(), row)))
        .collect();
    let listed = list.by_hash();
    let tally = Mutex::new(Tally { compared: texts.iter().map(|text| hash(&text.id).to_string()).collect(), ..Tally::default() });
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..workers.max(1) {
            scope.spawn(|| {
                // (in a process of its own: a program that ends the compiler
                // is a difference as any other)
                let mut rust = Server::rust(Duration::from_secs(20));
                encantis_cli::with_stack(|| {
                    while let Some(text) = texts.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let (verdict, is) = verdict(&mut rust, text, answers.get(&text.id));
                        let mut tally = tally.lock().unwrap();
                        let how = match (verdict, listed.get(hash(&text.id))) {
                            (Verdict::Differ(..) | Verdict::Alone(..), Some(listed)) if is.as_ref() == Some(&listed.is) => {
                                format!("listed: {}", listed.why)
                            }
                            (Verdict::Differ(what, detail) | Verdict::Alone(what, detail), listed) => {
                                let what = listed.map_or(String::new(), |listed| was(&listed.is, is.as_ref())) + &what;
                                let found = Found { id: text.id.clone(), content: text.content.clone(), detail, is };
                                tally.found.entry(what).or_default().push(found);
                                "differ".to_string()
                            }
                            (same, listed) => {
                                if let Some(listed) = listed {
                                    tally.stale.push(listed.id.clone());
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

/// Which of `KINDS` a difference is, by what each compiler made of the text.
/// None for what no reason excuses.
fn kind(ours: &Answer, theirs: &Answer) -> Option<&'static str> {
    if ours.crash.is_some() || theirs.crash.is_some() || ours.build.is_some() || !ours.unsupported.is_empty() {
        return None;
    }
    let refuses = |answer: &Answer| answer.parse.is_some() || !answer.errors.is_empty();
    Some(match (refuses(ours), refuses(theirs)) {
        (true, true) => "errors",
        (false, true) => "accepted",
        (true, false) => "refused",
        _ if theirs.build.is_some() => "limit",
        _ if ours.calls != theirs.calls => "results",
        _ => "bytes",
    })
}

/// A hash of what the two compilers said of a text: each error, with its
/// place, or the module. So a line of the list excuses the difference that
/// was judged: one error more or less, and one byte of a module, is another.
/// (What a module does is not asked: most of these export no function that
/// could be called.)
fn said(ours: &Answer, theirs: &Answer) -> String {
    let one = |answer: &Answer| format!("{:?}", (&answer.parse, &answer.errors, &answer.build, &answer.wasm));
    format!("{:08x}", spec::hash(one(ours).bytes().chain([0]).chain(one(theirs).bytes())) as u32)
}

/// How the line of a text that is listed stands beside what is found now.
fn was(listed: &Difference, is: Option<&Difference>) -> String {
    match is {
        Some(is) if is.kind == listed.kind => format!("listed as {}, and a compiler says something else now: ", listed.kind),
        _ => format!("listed as {}: ", listed.kind),
    }
}

/// How a text comes out, and what the difference is.
fn verdict(rust: &mut Server, text: &Text, answer: Option<&Value>) -> (Verdict, Option<Difference>) {
    let Some(answer) = answer else {
        return (Verdict::Differ("not answered".into(), "the oracle has no row for it\n".into()), None);
    };
    let (mut ours, mut theirs) = (Answer::read(rust.ask(&asked(text)), false), Answer::read(Ok(answer.clone()), true));
    if ours.wasm.is_some() && theirs.wasm.is_some() && ours.wasm != theirs.wasm {
        (ours.calls, theirs.calls) = (calls(ours.wasm.as_deref()), calls(theirs.wasm.as_deref()));
    }
    let verdict = match compare(&text.content, &ours, &theirs) {
        // One mistake is one error (the reference's introduction), and the
        // TypeScript compiler often says more: what it makes of a value that
        // it refused. Half of the texts are programs with a mistake made on
        // purpose, so this is a rule here and no list. The spec holds each
        // error of each of its cases.
        Verdict::Differ(..) if !ours.errors.is_empty() && ours.errors.first() == theirs.errors.first() => {
            Verdict::Same("refused by both, with the same first error and others after it")
        }
        verdict => verdict,
    };
    (verdict, kind(&ours, &theirs).map(|kind| Difference { kind: kind.into(), said: said(&ours, &theirs) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The list names each text once, with why, and is sorted: what
    /// `--update` writes is what stands there.
    #[test]
    fn the_list_says_why() {
        // (a checkout on Windows may give each line its own end)
        let text = std::fs::read_to_string(list_path()).expect("the list is there").replace("\r\n", "\n");
        let list = List::of(&text).unwrap();
        for Listed { id, is, why } in &list.lines {
            assert!(is.said.len() == 8 && is.said.bytes().all(|b| b.is_ascii_hexdigit()), "{id} has no hash");
            assert!(id.rsplit_once(' ').is_some_and(|(file, hash)| file.ends_with(".test.ts") && hash.len() == 16), "{id}");
            assert!(!why.is_empty() && !why.starts_with(OPEN), "{id} has no reason yet");
        }
        assert!(list.lines.windows(2).all(|two| two[0].id < two[1].id), "the list is sorted, and names nothing twice");
        assert_eq!(list.text(), text);
        for (kind, what) in KINDS {
            assert!(list.head.contains(&format!("#   {kind}: {what}\n")), "the head of the list does not say what {kind} is");
        }
    }

    /// A listed text is excused for what the list says of it and for nothing
    /// else: no reason is one for a crash, for a module that is none, or for
    /// an answer that is missing.
    #[test]
    fn only_what_is_listed_is_excused() {
        let error = |said: &str| Answer { errors: vec![(said.into(), 1, 1)], ..Answer::default() };
        let module = |calls: &str| Answer { calls: Some(vec![("f".into(), calls.into())]), ..Answer::default() };
        let none = || Answer { build: Some("invalid wasm: no".into()), ..Answer::default() };
        let crash = || Answer { crash: Some("it died".into()), ..Answer::default() };
        let syntax = Answer { parse: Some((1, 1, "Expected a name".into())), ..Answer::default() };
        let cases = [
            (error("a"), error("b"), Some("errors")),
            (syntax.clone(), error("b"), Some("errors")),
            (module("1"), syntax, Some("accepted")),
            (error("a"), module("1"), Some("refused")),
            (error("a"), none(), Some("refused")),
            (module("1"), none(), Some("limit")),
            (module("1"), module("1"), Some("bytes")),
            (module("1"), module("2"), Some("results")),
            // (one that does not run any more gives another result)
            (Answer::default(), module("2"), Some("results")),
            (none(), module("1"), None),
            (none(), error("b"), None),
            (none(), none(), None),
            (crash(), error("b"), None),
            (error("a"), crash(), None),
        ];
        for (ours, theirs, is) in cases {
            assert_eq!(kind(&ours, &theirs), is, "{ours:?} {theirs:?}");
        }
        // (nor for anything else that one of the two says, of a text whose
        // difference is of the same kind: an error more, another place for
        // it, another byte)
        let wasm = |hex: &str| Answer { wasm: Some(hex.into()), ..Answer::default() };
        let two = Answer { errors: vec![("a".into(), 1, 1), ("b".into(), 2, 1)], ..Answer::default() };
        let moved = Answer { errors: vec![("a".into(), 1, 2)], ..Answer::default() };
        let answers = [
            (error("a"), error("b")),
            (error("b"), error("a")),
            (two, error("b")),
            (moved, error("b")),
            (wasm("00"), error("b")),
            (wasm("01"), error("b")),
            (wasm("00"), wasm("01")),
            (wasm("00"), wasm("02")),
        ];
        let hashes: HashSet<String> = answers.iter().map(|(ours, theirs)| said(ours, theirs)).collect();
        assert_eq!(hashes.len(), answers.len());
        // (and a module of ours that is none is said, also where the other
        // compiler refuses the program)
        assert!(
            matches!(compare("func f() {}\n", &none(), &error("b")), Verdict::Differ(what, _) if what.starts_with("rust builds no module"))
        );
    }

    /// What an update does to the list: nothing to what was not compared, or
    /// has no answer now, and nothing that is said is lost unsaid.
    #[test]
    fn an_update_says_what_changed() {
        let list = List::of(
            "# head\na.test.ts 1\tbytes\t01\tone\na.test.ts 2\terrors\t02\ttwo\na.test.ts 3\terrors\t03\tthree\na.test.ts 4\tbytes\t04\tfour\n\
             b.test.ts 5\tbytes\t05\tfive\nb.test.ts 8\tbytes\t08\teight\n",
        )
        .unwrap();
        let found = |id: &str, kind: Option<&str>| {
            let is = kind.map(|kind| Difference { kind: kind.into(), said: "0f".into() });
            Found { id: id.into(), content: String::new(), detail: String::new(), is }
        };
        let tally = Tally {
            found: BTreeMap::from([(
                "x".into(),
                vec![
                    found("a.test.ts 3", Some("accepted")),
                    found("a.test.ts 4", None),
                    found("a.test.ts 6", Some("bytes")),
                    found("a.test.ts 7", None),
                    found("b.test.ts 8", Some("bytes")),
                ],
            )]),
            stale: vec!["a.test.ts 1".into()],
            compared: ["1", "2", "3", "4", "6", "7", "8"].map(String::from).into(),
            ..Tally::default()
        };
        let after =
            "# head\na.test.ts 2\terrors\t02\ttwo\na.test.ts 3\taccepted\t0f\tnot looked at yet (as errors: three)\na.test.ts 4\tbytes\t04\tfour\n\
                     a.test.ts 6\tbytes\t0f\tnot looked at yet\n";
        let last = "b.test.ts 8\tbytes\t0f\tnot looked at yet (as bytes: eight)\n";
        assert_eq!(list.after(&tally, true).text(), format!("{after}{last}"));
        assert_eq!(list.after(&tally, false).text(), format!("{after}b.test.ts 5\tbytes\t05\tfive\n{last}"));
    }

    /// Texts that were cut short, and none at all, are no texts to compare.
    #[test]
    fn half_a_file_is_refused() {
        let text = asked(&Text { id: "a.test.ts 1".into(), content: "def a = 1".into() }).to_string();
        assert_eq!(read(&format!("{text}\n{text}\n")).map(|texts| texts.len()), Ok(2));
        for cut in ["", "\n", "{}\n", &format!("{text}\n{}", &text[..20])] {
            assert!(read(cut).is_err(), "{cut:?}");
        }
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
