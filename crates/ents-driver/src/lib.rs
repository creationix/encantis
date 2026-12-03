//! Encantis compilation (docs/compiler-design.md, section 7): a module's
//! text parsed, checked and compiled, with its diagnostics placed in the
//! file. Pure: the text is given, and nothing here reads a file, a clock or
//! the environment.
//!
//! The walking skeleton compiles one module; the module graph, the `Host`
//! that reads files and the memo tables come with imports.

use std::sync::Arc;

use ents_codegen::{Compiled, LowerError, Options};
use ents_sema::check::{self, CheckedModule};
use ents_sema::hir::ModuleItems;
use ents_sema::{lower, Types};
use ents_syntax::ast::{AstNode, SourceFile};
use ents_syntax::{LineIndex, Parse, Rule, TextRange};

pub use ents_codegen::{test_export_name, to_wat, validate};
pub use ents_syntax::Rule as StartRule;

/// One problem of a module, said as people read it
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub range: TextRange,
    /// 1-based line, and 1-based column in UTF-16 units
    pub line: u32,
    pub col: u32,
    pub message: String,
}

/// A module analysed: parsed and, if it parsed, checked
pub struct Analysis {
    pub text: Arc<str>,
    pub lines: LineIndex,
    pub parse: Parse,
    pub items: ModuleItems,
    pub types: Types,
    pub checked: Option<CheckedModule>,
    /// What is wrong with it: its first syntax error alone, or every error of
    /// the check, in the reference's order
    pub problems: Vec<Problem>,
}

impl Analysis {
    pub fn has_errors(&self) -> bool {
        !self.problems.is_empty()
    }
}

fn problem(lines: &LineIndex, range: TextRange, message: String) -> Problem {
    let lc = lines.line_col(range.start().into());
    Problem { range, line: lc.line, col: lc.col_utf16 + 1, message }
}

/// A syntax error as the command reports it: `Line L, col C: ...`
fn syntax_message(lines: &LineIndex, range: TextRange, message: &str) -> String {
    let lc = lines.line_col(range.start().into());
    // The parser's own "expected ..." reads as the reference's "Expected
    // ..."; the messages that say what to write instead are lower-case
    let message = match message.strip_prefix("expected ") {
        Some(rest) => format!("Expected {rest}"),
        None => message.to_string(),
    };
    format!("Line {}, col {}: {message}", lc.line, lc.col_utf16 + 1)
}

/// A text parsed from a rule; a module is checked too
pub fn analyse(text: &str, rule: Rule) -> Analysis {
    let text: Arc<str> = Arc::from(text);
    let lines = LineIndex::new(text.clone());
    let parse = ents_syntax::parse(&text, rule);
    let mut types = Types::new();
    let mut items = ModuleItems::default();
    let mut problems = Vec::new();
    let mut checked = None;
    if let Some(first) = parse.errors.first() {
        problems.push(problem(&lines, first.range, syntax_message(&lines, first.range, &first.message)));
    } else if rule == Rule::Module {
        if let Some(file) = SourceFile::cast(parse.syntax()) {
            items = lower::module_items(&file);
            let c = check::check_module(&items, &mut types);
            for d in &c.diagnostics {
                problems.push(problem(&lines, d.range, d.render(&lines)));
            }
            checked = Some(c);
        }
    }
    Analysis { text, lines, parse, items, types, checked, problems }
}

/// A module checked and compiled; its problems where it has any
pub fn build(analysis: &Analysis, options: Options) -> Result<Compiled, Vec<Problem>> {
    if analysis.has_errors() {
        return Err(analysis.problems.clone());
    }
    let Some(checked) = &analysis.checked else {
        return Err(vec![problem(&analysis.lines, TextRange::default(), "nothing to compile: the text is no module".to_string())]);
    };
    ents_codegen::compile(&analysis.items, checked, &analysis.types, options).map_err(|e| {
        let range = match &e {
            LowerError::Unsupported { range, .. } => *range,
            LowerError::Internal(_) => TextRange::default(),
        };
        vec![problem(&analysis.lines, range, e.message())]
    })
}

/// A module's text compiled: the plain build or the test build
pub fn compile(text: &str, options: Options) -> Result<Compiled, Vec<Problem>> {
    build(&analyse(text, Rule::Module), options)
}

pub use ents_codegen::Options as BuildOptions;
