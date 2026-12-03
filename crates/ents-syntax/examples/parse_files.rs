//! Parses each file named and prints its syntax errors: `cargo run -p
//! ents-syntax --example parse_files -- $(git ls-files '*.ents')`
use ents_syntax::{parse, LineIndex, Rule};

fn main() {
    let mut bad = 0;
    let files: Vec<String> = std::env::args().skip(1).collect();
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        let parse = parse(&text, Rule::Module);
        assert_eq!(parse.syntax().text().to_string(), text, "{file}: the tree is not the text");
        if let Some(e) = parse.errors.first() {
            bad += 1;
            let lc = LineIndex::new(text.as_str().into()).line_col(e.range.start().into());
            println!("{file}:{}:{}: {}", lc.line, lc.col_utf16 + 1, e.message);
        }
    }
    println!("{} files, {bad} with syntax errors", files.len());
}
