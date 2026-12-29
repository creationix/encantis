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
}

impl Diagnostic {
    pub fn error(span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic { severity: Severity::Error, span, message: message.into() }
    }

    pub fn warning(span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic { severity: Severity::Warning, span, message: message.into() }
    }

    pub fn unsupported(span: Span, what: impl AsRef<str>) -> Diagnostic {
        let message = format!("{} is not supported by the new compiler yet", what.as_ref());
        Diagnostic { severity: Severity::Unsupported, span, message }
    }

    /// `file:line:col: message`, as the command line prints it.
    pub fn render(&self, file: &str, source: &str, index: &LineIndex) -> String {
        let (line, col) = index.line_col(source, self.span.start);
        let kind = if self.severity == Severity::Warning { "warning: " } else { "" };
        format!("{file}:{line}:{col}: {kind}{}", self.message)
    }
}
