//! What the compiler says of a program: errors, which stop a build, and
//! warnings, which don't. A diagnostic is data; the command line and the
//! editor each print it their way.

use crate::span::Span;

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
    /// Where in the message a sentence begins that says what to write in
    /// place of what is wrong
    pub hint: Option<usize>,
}

/// A message with what it is an error of, an instance: `, in f(n = 2)`, before
/// the hint that it ends with. (A number of its name that is written nowhere
/// is a `_`, with what it depends on, as one in the message is.)
pub fn named_in(message: &str, hint: Option<usize>, instance: &str) -> String {
    let (said, hint) = message.split_at(hint.unwrap_or(message.len()));
    crate::sema::amount::depends(format!("{said}, in {instance}{hint}"))
}

impl Diagnostic {
    /// Names the instance that it is an error of.
    pub fn of(&mut self, instance: &str) {
        self.message = named_in(&self.message, self.hint, instance);
    }

    pub fn error(span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic { severity: Severity::Error, span, message: message.into(), required_from: Vec::new(), whole: false, hint: None }
    }

    pub fn warning(span: Span, message: impl Into<String>) -> Diagnostic {
        Diagnostic { severity: Severity::Warning, span, message: message.into(), required_from: Vec::new(), whole: false, hint: None }
    }

    pub fn unsupported(span: Span, what: impl AsRef<str>) -> Diagnostic {
        let message = format!("{} is not supported by the new compiler yet", what.as_ref());
        Diagnostic { severity: Severity::Unsupported, span, message, required_from: Vec::new(), whole: false, hint: None }
    }
}
