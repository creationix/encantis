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

/// A file as the loader is given it. A link and the file it leads to are one
/// file.
fn read(path: &str) -> Option<Given> {
    let text = String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned();
    let is = std::fs::canonicalize(path).map_or_else(|_| path.to_string(), |real| real.to_string_lossy().into_owned());
    Some(Given { text, is })
}
