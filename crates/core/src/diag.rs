//! What the compiler says of a program: errors, which stop a build, and
//! warnings, which don't. A diagnostic is data; the command line and the
//! editor each print it their way.

use crate::span::{LineIndex, Span};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    /// The program uses what this compiler does not do yet. Never a wrong
    /// answer: a program with one of these is not compiled.
    Unsupported,
}

#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub severity: Severity,
    pub span: Span,
    pub message: String,
    /// Of an error in an instance of a generic: the calls it was required
    /// from, by where each is written, the one that asked for it first
    pub required_from: Vec<u32>,
    /// It says already what it is an error of, or is one of a declaration
    /// that an instance only came to: no instance adds its name
    pub whole: bool,
    /// The ways to write what may be meant, the likeliest first
    pub fixes: Vec<Fix>,
}

/// What mends a diagnostic: edits of the source, in their order.
#[derive(Clone, Debug)]
pub struct Fix {
    pub title: String,
    pub edits: Vec<(Span, String)>,
}

impl Fix {
    /// What a part of the source is once it is mended: all edits are in it.
    pub fn written(&self, source: &str, part: Span) -> String {
        let mut text = part.text(source).to_string();
        for (at, new) in self.edits.iter().rev() {
            text.replace_range((at.start - part.start) as usize..(at.end - part.start) as usize, new);
        }
        text
    }
}

impl Diagnostic {
    fn of(severity: Severity, span: Span, message: String) -> Diagnostic {
        Diagnostic { severity, span, message, required_from: Vec::new(), whole: false, fixes: Vec::new() }
    }

    pub fn error(span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic::of(Severity::Error, span, message.into())
    }

    pub fn warning(span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic::of(Severity::Warning, span, message.into())
    }

    pub fn unsupported(span: Span, what: impl AsRef<str>) -> Diagnostic {
        Diagnostic::of(Severity::Unsupported, span, format!("{} is not supported by the new compiler yet", what.as_ref()))
    }

    /// `file:line:col: message`, as the command line prints it, with a line
    /// for each call it was required from.
    pub fn render(&self, file: &str, source: &str, index: &LineIndex) -> String {
        let (line, col) = index.line_col(source, self.span.start);
        let kind = if self.severity == Severity::Warning { "warning: " } else { "" };
        let mut text = format!("{file}:{line}:{col}: {kind}{}", self.message);
        for &at in &self.required_from {
            let (line, col) = index.line_col(source, at);
            text.push_str(&format!("\n  required from {file}:{line}:{col}"));
        }
        text
    }
}
