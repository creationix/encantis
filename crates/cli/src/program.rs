//! A program read from the disk: its entry, and the source files that it
//! imports (reference 7.1).

use encantis_core::load::{Given, LoadError, Loader, Sources};

/// The files of the program whose entry a path names, which is whole.
/// `tests`: with what the tests of the entry import.
pub fn load(entry: &str, tests: bool) -> Result<Sources, Vec<LoadError>> {
    let mut loader = Loader::new(entry, tests);
    loop {
        let wanted = loader.wanted().to_vec();
        if wanted.is_empty() {
            return loader.finish();
        }
        for path in wanted {
            loader.give(&path, read(&path));
        }
    }
}

/// The text of a file, with no byte order mark: an editor shows none, and
/// counts none as a column.
pub fn text_of(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.strip_prefix('\u{feff}').unwrap_or(&text).to_string()
}

/// A file as the loader is given it. A link and the file it leads to are one
/// file.
fn read(path: &str) -> Option<Given> {
    let text = text_of(&std::fs::read(path).ok()?);
    let is = std::fs::canonicalize(path).map_or_else(|_| path.to_string(), |real| real.to_string_lossy().into_owned());
    Some(Given { text, is })
}
