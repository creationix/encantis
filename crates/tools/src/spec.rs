//! Reads the spec: the Markdown files of `spec/`, and the marked regions of
//! the reference, the guides and the devlog. This is the reader of
//! `spec/spec.test.ts`, rule for rule, so both runners see the same cases.
//! After them come the programs of `examples/` and `lib/`, each a case by
//! itself: they are what people copy.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use encantis_core::load::{Given, LoadError, Loader, Sources};

#[derive(Clone, Debug)]
pub struct Block {
    pub lang: String,
    /// The fence's words after the language, without `known-bug=#N` and `check-host`.
    pub meta: String,
    pub content: String,
    /// The 1-based line of the opening fence.
    pub line: usize,
    /// In a region whose accepted modules are also compiled and run.
    pub compile: bool,
    pub known_bug: Option<String>,
    pub check_host: bool,
}

impl Block {
    /// An `ents` block is a source, unless it says what the one before compiles to.
    pub fn is_source(&self) -> bool {
        self.lang == "ents" && self.meta != "same-wasm"
    }

    pub fn is_expectation(&self) -> bool {
        self.lang == "errors"
            || self.lang == "wat"
            || (self.lang == "json" && self.meta.eq_ignore_ascii_case("ast"))
            || (self.lang == "ents" && self.meta == "same-wasm")
    }
}

#[derive(Clone, Debug)]
pub struct Section {
    pub title: String,
    pub blocks: Vec<Block>,
}

/// A source block with the expectation blocks that follow it.
#[derive(Clone, Debug)]
pub struct Case {
    /// The file, as the repository names it.
    pub file: String,
    pub section: String,
    pub block: Block,
    pub expectations: Vec<Block>,
    /// The path of the source, from the repository's root as `/`: that of
    /// the program it is, or of a file that its first line names (`//
    /// stats.ents`) beside the file of the spec.
    pub path: String,
    /// The other files of its program, by their paths. None where one that
    /// the source itself imports is not there: it is checked alone then.
    pub files: BTreeMap<String, String>,
}

impl Case {
    /// The program of a source of the case, its own or its twin's: or what is
    /// wrong with its files.
    pub fn sources(&self, content: &str, tests: bool) -> Result<Sources, Vec<LoadError>> {
        if self.files.is_empty() {
            let wrong = |e: encantis_core::syntax::SyntaxError| vec![LoadError { path: self.path.clone(), message: e.render(content) }];
            return Sources::of(&self.path, content).map_err(wrong);
        }
        let mut loader = Loader::new(&self.path, tests);
        loop {
            let wanted = loader.wanted().to_vec();
            if wanted.is_empty() {
                return loader.finish();
            }
            for path in wanted {
                let text = if path == self.path { Some(content) } else { self.files.get(&path).map(String::as_str) };
                loader.give(&path, text.map(|text| Given { text: text.to_string(), is: path.clone() }));
            }
        }
    }

    /// Finds the files that its sources import, among those that `file`
    /// gives.
    fn find_files(&mut self, file: &dyn Fn(&str) -> Option<String>) {
        let twin = self.twin().filter(|twin| twin.lang == "ents").map(|twin| twin.content.clone());
        let mut found = BTreeMap::new();
        for content in std::iter::once(self.block.content.clone()).chain(twin) {
            let mut loader = Loader::new(&self.path, true);
            loader.give(&self.path, Some(Given { text: content, is: self.path.clone() }));
            // (one that the source itself imports has to be there: without
            // one that such a file imports, the program is refused)
            let mut has_to_be = true;
            while !loader.wanted().is_empty() {
                for path in loader.wanted().to_vec() {
                    let text = file(&path);
                    if text.is_none() && has_to_be {
                        return;
                    }
                    found.extend(text.clone().map(|text| (path.clone(), text)));
                    loader.give(&path, text.map(|text| Given { text, is: path.clone() }));
                }
                has_to_be = false;
            }
        }
        self.files = found;
    }

    pub fn id(&self) -> String {
        format!("{}:{}", self.file, self.block.line)
    }

    /// A name for the case that an edit elsewhere in its file does not
    /// change: the file and a hash of the source.
    pub fn key(&self) -> String {
        key(&self.file, &self.block.meta, &self.block.content)
    }

    /// The grammar rule the source starts from.
    pub fn rule(&self) -> &str {
        if self.block.meta.is_empty() {
            "Module"
        } else {
            &self.block.meta
        }
    }

    pub fn errors(&self) -> Option<Vec<&str>> {
        let block = self.expectations.iter().find(|e| e.lang == "errors")?;
        Some(block.content.lines().map(str::trim).filter(|l| !l.is_empty()).collect())
    }

    /// The module the source must compile to the bytes of.
    pub fn twin(&self) -> Option<&Block> {
        self.expectations.iter().find(|e| (e.lang == "ents" || e.lang == "wat") && e.meta == "same-wasm")
    }

    /// The WAT blocks that show part of what the source compiles to.
    pub fn shown(&self) -> impl Iterator<Item = &Block> {
        self.expectations.iter().filter(|e| e.lang == "wat" && e.meta != "same-wasm")
    }
}

/// The name of a program by its file, its fence's words and its text, which
/// `passing.txt` and `differs.txt` list it by.
pub fn key(file: &str, meta: &str, content: &str) -> String {
    format!("{file} {:016x}", hash(meta.bytes().chain([0]).chain(content.bytes())))
}

/// A hash that is the same on every machine (FNV-1a).
pub fn hash(bytes: impl Iterator<Item = u8>) -> u64 {
    bytes.fold(0xcbf29ce484222325, |hash, b| (hash ^ b as u64).wrapping_mul(0x100000001b3))
}

fn is_marker_begin(line: &str) -> Option<bool> {
    // <!-- spec:begin --> or <!-- spec:begin compile -->
    let inner = line.strip_prefix("<!--")?.strip_suffix("-->")?.trim();
    let rest = inner.strip_prefix("spec:begin")?;
    match rest.trim() {
        "" if rest.is_empty() || rest.starts_with(char::is_whitespace) => Some(false),
        "compile" if rest.starts_with(char::is_whitespace) => Some(true),
        _ => None,
    }
}

fn is_marker_end(line: &str) -> bool {
    line.strip_prefix("<!--").and_then(|l| l.strip_suffix("-->")).is_some_and(|inner| inner.trim() == "spec:end")
}

fn looks_like_marker(line: &str) -> bool {
    line.strip_prefix("<!--").is_some_and(|rest| {
        let rest = rest.trim_start();
        // (by bytes: the fourth may be inside a character of several)
        let bytes = rest.as_bytes();
        bytes.len() >= 4
            && bytes[..4].eq_ignore_ascii_case(b"spec")
            && !bytes[4..].first().is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
    })
}

/// The sections of a Markdown text, each with its fenced blocks. With
/// `regions_only`, only the blocks between a `<!-- spec:begin -->` line and
/// the next `<!-- spec:end -->` line count.
pub fn read_spec(md: &str, regions_only: bool) -> Result<Vec<Section>, String> {
    let md = md.replace("\r\n", "\n");
    let mut sections = vec![Section { title: "(top)".into(), blocks: Vec::new() }];
    // (the block so far, the lines of its content)
    let mut open: Option<(Block, Vec<&str>)> = None;
    let mut region: Option<(bool, usize)> = None;
    for (i, line) in md.split('\n').enumerate() {
        let n = i + 1;
        let counts = region.is_some() || !regions_only;
        if open.is_none() && counts {
            let indent = line.len() - line.trim_start_matches(' ').len();
            let rest = &line[indent..];
            let ticks = rest.len() - rest.trim_start_matches('`').len();
            let tildes = rest.len() - rest.trim_start_matches('~').len();
            let fence_to_markdown = indent <= 3 && (ticks >= 3 || tildes >= 3);
            let fence_here = indent == 0 && ticks == 3;
            if fence_to_markdown && !fence_here {
                return Err(format!("line {n}: write the fence as three backticks at the start of the line"));
            }
        }
        if let Some((block, lines)) = &mut open {
            if line.starts_with("```") {
                if counts {
                    block.content = lines.join("\n");
                    sections.last_mut().unwrap().blocks.push(block.clone());
                }
                open = None;
            } else {
                lines.push(line);
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("```") {
            let lang: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
            let after = rest[lang.len()..].trim();
            if lang.is_empty() && !after.is_empty() {
                let first = after.split_whitespace().next().unwrap_or("");
                return Err(format!("line {n}: write the language right after the fence: ```{first}"));
            }
            let words: Vec<&str> = after.split_whitespace().collect();
            let bug = words.iter().find(|w| w.starts_with("known-bug")).copied();
            if let Some(bug) = bug {
                let number = bug.strip_prefix("known-bug=#");
                if !number.is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())) {
                    return Err(format!("line {n}: not a known-bug marker: {bug}, write known-bug=#123"));
                }
            }
            let check_host = lang == "ents" && words.contains(&"check-host");
            let meta: Vec<&str> = words.iter().filter(|w| Some(**w) != bug && !(check_host && **w == "check-host")).copied().collect();
            let block = Block {
                lang,
                meta: meta.join(" "),
                content: String::new(),
                line: n,
                compile: region.is_some_and(|(compile, _)| compile),
                known_bug: bug.map(|b| b["known-bug=".len()..].to_string()),
                check_host,
            };
            open = Some((block, Vec::new()));
            continue;
        }
        let trimmed = line.trim();
        if let Some(compile) = is_marker_begin(trimmed) {
            if let Some((_, opened)) = region {
                return Err(format!("line {n}: spec:begin inside the region opened at line {opened}"));
            }
            region = Some((compile, n));
        } else if is_marker_end(trimmed) {
            if region.is_none() {
                return Err(format!("line {n}: spec:end without a spec:begin"));
            }
            region = None;
        } else if looks_like_marker(trimmed) {
            return Err(format!("line {n}: not a spec marker: {trimmed}"));
        }
        let hashes = line.len() - line.trim_start_matches('#').len();
        if hashes > 0 && line[hashes..].starts_with(char::is_whitespace) {
            sections.push(Section { title: line[hashes..].trim_start().to_string(), blocks: Vec::new() });
        }
    }
    if let Some((_, opened)) = region {
        return Err(format!("line {opened}: spec:begin without a spec:end"));
    }
    for section in &sections {
        let mut seen_source = false;
        for block in &section.blocks {
            if block.is_expectation() && !seen_source {
                return Err(format!("line {}: a {} block with no example before it under its heading", block.line, block.lang));
            }
            seen_source |= block.is_source();
        }
    }
    sections.retain(|s| !s.blocks.is_empty());
    Ok(sections)
}

/// The file that a source's first line names: `// stats.ents`.
fn file_named(content: &str) -> Option<&str> {
    let name = content.lines().next()?.strip_prefix("// ")?;
    let plain = |c: char| c.is_ascii_alphanumeric() || "_-./".contains(c);
    (name.ends_with(".ents") && name.chars().all(plain)).then_some(name)
}

/// The cases of a file's sections. A source imports the file that a source
/// above it under its heading is, the last one of that name, or one of the
/// repository, which `file` gives.
pub fn cases_of(file: &str, sections: &[Section], repository: &dyn Fn(&str) -> Option<String>) -> Vec<Case> {
    let folder = file.rsplit_once('/').map_or(String::new(), |(folder, _)| format!("/{folder}"));
    let mut cases: Vec<Case> = Vec::new();
    for section in sections {
        let first = cases.len();
        for block in &section.blocks {
            if block.is_source() {
                let path = format!("{folder}/{}", file_named(&block.content).unwrap_or("example.ents"));
                cases.push(Case {
                    file: file.to_string(),
                    section: section.title.clone(),
                    block: block.clone(),
                    expectations: Vec::new(),
                    path,
                    files: BTreeMap::new(),
                });
            } else if cases.len() > first {
                cases.last_mut().unwrap().expectations.push(block.clone());
            }
        }
        for i in first..cases.len() {
            let (above, case) = cases.split_at_mut(i);
            let named = |path: &str| above[first..].iter().rev().find(|case| case.path == path).map(|case| case.block.content.clone());
            case[0].find_files(&|path| named(path).or_else(|| repository(path)));
        }
    }
    cases
}

/// The repository's root: the directory above this crate's that holds `spec/`.
/// The cases that pass, which must go on passing (the ratchet).
pub fn passing_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("passing.txt")
}

pub fn repo_root() -> PathBuf {
    let mut dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    while !dir.join("spec").join("README.md").exists() {
        if !dir.pop() {
            panic!("no spec/README.md above {}", env!("CARGO_MANIFEST_DIR"));
        }
    }
    dir
}

/// The spec's files: (the name the repository gives it, whether only its
/// regions count).
pub fn spec_files(root: &Path) -> Vec<(String, bool)> {
    let pages = |folder: &str, regions_only: bool| -> Vec<(String, bool)> {
        let mut names: Vec<String> = fs::read_dir(root.join(folder))
            .map(|entries| entries.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        names.retain(|n| n.ends_with(".md") && !(folder == "spec" && n == "README.md"));
        names.sort();
        names.into_iter().map(|n| (format!("{folder}/{n}"), regions_only)).collect()
    };
    let mut files = pages("spec", false);
    files.push(("docs/encantis.md".into(), true));
    files.push(("docs/agent-guide.md".into(), true));
    files.extend(pages("learn", true));
    files.extend(pages("devlog", true));
    files
}

/// The programs of `examples/` and `lib/`, as the repository names them.
fn programs(root: &Path) -> Vec<String> {
    let mut programs = Vec::new();
    let mut folders = vec!["examples".to_string(), "lib".to_string()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(root.join(&folder)).into_iter().flatten().filter_map(Result::ok) {
            let name = format!("{folder}/{}", entry.file_name().to_string_lossy());
            if entry.path().is_dir() {
                folders.push(name);
            } else if name.ends_with(".ents") {
                programs.push(name);
            }
        }
    }
    programs.sort();
    programs
}

/// Every case of the spec, in the order of its files, and every program of
/// the repository; or the first file whose markers are wrong.
pub fn all_cases(root: &Path) -> Result<Vec<Case>, String> {
    let mut cases = Vec::new();
    let repository = |path: &str| fs::read_to_string(root.join(path.trim_start_matches('/'))).ok();
    for (file, regions_only) in spec_files(root) {
        let md = fs::read_to_string(root.join(&file)).map_err(|e| format!("{file}: {e}"))?;
        let sections = read_spec(&md, regions_only).map_err(|e| format!("{file}, {e}"))?;
        cases.extend(cases_of(&file, &sections, &repository));
    }
    for file in programs(root) {
        let content = fs::read_to_string(root.join(&file)).map_err(|e| format!("{file}: {e}"))?;
        let block = Block { lang: "ents".into(), meta: String::new(), content, line: 1, compile: true, known_bug: None, check_host: false };
        let path = format!("/{file}");
        let mut case = Case { file, section: String::new(), block, expectations: Vec::new(), path, files: BTreeMap::new() };
        case.find_files(&repository);
        cases.push(case);
    }
    Ok(cases)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = "export func f() -> i32 => 1";

    fn module(source: &str, meta: &str) -> String {
        let space = if meta.is_empty() { "" } else { " " };
        format!("```ents{space}{meta}\n{source}\n```")
    }
    fn doc(parts: &[&str]) -> String {
        parts.join("\n\n")
    }
    fn cases(md: &str, regions_only: bool) -> Vec<Case> {
        cases_of("spec/test.md", &read_spec(md, regions_only).unwrap(), &|path| (path == "/lib/a.ents").then(|| ONE.to_string()))
    }

    #[test]
    fn only_the_blocks_of_a_region_count_in_the_reference() {
        let md = doc(&[&module("outside", ""), "<!-- spec:begin -->", &module("inside", ""), "<!-- spec:end -->", &module("after", "")]);
        let contents = |regions_only| cases(&md, regions_only).into_iter().map(|c| c.block.content).collect::<Vec<_>>();
        assert_eq!(contents(true), ["inside"]);
        assert_eq!(contents(false), ["outside", "inside", "after"]);
    }

    #[test]
    fn a_compile_region_marks_its_blocks() {
        let md = doc(&[
            "<!-- spec:begin -->",
            &module(ONE, ""),
            "<!-- spec:end -->",
            "<!--  spec:begin   compile  -->",
            &module(ONE, ""),
            "<!-- spec:end -->",
        ]);
        assert_eq!(cases(&md, true).iter().map(|c| c.block.compile).collect::<Vec<_>>(), [false, true]);
    }

    #[test]
    fn a_marker_that_is_wrong_is_an_error() {
        let region = |begin: &str, end: &str| read_spec(&doc(&[begin, &module(ONE, ""), end]), true);
        assert!(region("<!-- spec:begin compile -->", "<!-- spec:end -->").is_ok());
        for bad in ["<!-- spec: begin compile -->", "<!-- spec:begin compiled -->", "<!-- spec begin -->", "<!-- Spec:Begin -->"] {
            assert!(region(bad, "<!-- spec:end -->").unwrap_err().contains("not a spec marker"), "{bad}");
        }
        assert!(region("<!-- spec:begin -->", "<!-- spec:end compile -->").unwrap_err().contains("not a spec marker"));
        assert!(region("<!-- spec:begin -->", "").unwrap_err().contains("spec:begin without a spec:end"));
        assert!(region("", "<!-- spec:end -->").unwrap_err().contains("spec:end without a spec:begin"));
        assert!(region("<!-- spec:begin -->\n\n<!-- spec:begin compile -->", "")
            .unwrap_err()
            .contains("spec:begin inside the region opened at line 1"));
        assert!(region("<!-- a note on the specification -->\n\n<!-- spec:begin -->", "<!-- spec:end -->").is_ok());
    }

    #[test]
    fn fence_words() {
        let md = doc(&["<!-- spec:begin -->", &module("42", "Expr known-bug=#7"), &module(ONE, "check-host"), "<!-- spec:end -->"]);
        let cases = cases(&md, true);
        assert_eq!((cases[0].rule(), cases[0].block.known_bug.as_deref()), ("Expr", Some("#7")));
        assert!(cases[1].block.check_host && cases[1].rule() == "Module");
        let bad = doc(&["<!-- spec:begin -->", &module(ONE, "known-bug=7"), "<!-- spec:end -->"]);
        assert!(read_spec(&bad, true).unwrap_err().contains("not a known-bug marker"));
        let spaced = doc(&["<!-- spec:begin -->", &module(ONE, ""), "``` wat\n(func $f)\n```", "<!-- spec:end -->"]);
        assert!(read_spec(&spaced, true).unwrap_err().contains("write the language right after the fence: ```wat"));
    }

    #[test]
    fn an_expectation_needs_an_example_under_its_heading() {
        for lang in ["wat", "errors", "json ast", "ents same-wasm"] {
            let md = doc(&["<!-- spec:begin -->", &module(ONE, ""), "## Next", &format!("```{lang}\nx\n```"), "<!-- spec:end -->"]);
            let word = lang.split(' ').next().unwrap();
            assert!(read_spec(&md, true).unwrap_err().contains(&format!("a {word} block with no example before it under its heading")));
        }
    }

    #[test]
    fn a_source_imports_one_above_it_or_a_file_of_the_repository() {
        let named = |name: &str, source: &str| module(&format!("// {name}.ents\n{source}"), "");
        let md = doc(&[
            "# One",
            &named("a", "export def x = 1"),
            &named("main", "import \"./a\" (\"x\")"),
            &named("a", "export def x = 2"),
            &module("import \"./a\" (\"x\")\nimport \"../lib/a\" (\"f\")", ""),
            &module("import \"./a\" (\"x\")\nimport \"../lib/b\" (\"f\")", ""),
            "# Two",
            &module("import \"./a\" (\"x\")", ""),
        ]);
        let cases = cases(&md, false);
        let files =
            |i: usize| cases[i].files.iter().map(|(path, text)| format!("{path}: {}", text.lines().last().unwrap())).collect::<Vec<_>>();
        assert_eq!((cases[1].path.as_str(), cases[3].path.as_str()), ("/spec/main.ents", "/spec/example.ents"));
        assert_eq!(files(1), ["/spec/a.ents: export def x = 1"]);
        assert_eq!(files(3), [format!("/lib/a.ents: {ONE}"), "/spec/a.ents: export def x = 2".to_string()]);
        assert!(files(4).is_empty() && files(5).is_empty());
        assert_eq!(cases[1].sources(&cases[1].block.content, true).unwrap().files.len(), 2);
    }

    #[test]
    fn the_repository_s_spec_reads() {
        let cases = all_cases(&repo_root()).unwrap();
        assert!(cases.len() > 1000, "{}", cases.len());
    }
}
