//! Diagnostics (docs/compiler-design.md, 5.8): what was found wrong, where,
//! and the place in the reference's order where it is reported.

use ents_syntax::{LineIndex, TextRange};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
}

/// The passes, in the order their diagnostics are reported (reference 2.11,
/// "the order of errors")
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Pass {
    Syntax,
    Declarations,
    Exports,
    Tests,
    Bodies,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Diagnostic {
    pub severity: Severity,
    pub pass: Pass,
    pub range: TextRange,
    pub message: String,
    /// Where the name was first declared: the message ends with `(first
    /// declared at L:C)`, which needs the file's lines to be said
    pub first_declared: Option<TextRange>,
}

impl Diagnostic {
    pub fn error(pass: Pass, range: TextRange, message: impl Into<String>) -> Diagnostic {
        Diagnostic { severity: Severity::Error, pass, range, message: message.into(), first_declared: None }
    }

    pub fn first_declared(mut self, at: TextRange) -> Diagnostic {
        self.first_declared = Some(at);
        self
    }

    /// The message as people read it
    pub fn render(&self, lines: &LineIndex) -> String {
        match self.first_declared {
            Some(at) => {
                let lc = lines.line_col(at.start().into());
                format!("{} (first declared at {}:{})", self.message, lc.line, lc.col_utf16 + 1)
            }
            None => self.message.clone(),
        }
    }

    /// The order diagnostics are reported in
    pub fn sort_key(&self) -> (Pass, u32) {
        (self.pass, self.range.start().into())
    }
}

/// Sorts diagnostics into the reference's order; ties keep the order they
/// were made in
pub fn sort(diags: &mut [Diagnostic]) {
    diags.sort_by_key(|d| d.sort_key());
}
