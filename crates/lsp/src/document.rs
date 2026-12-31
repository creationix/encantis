//! A document as the server answers for it: its text, what of it reads, and
//! what the compiler says of it.

use std::cell::OnceCell;

use encantis_core::diag::{Diagnostic, Severity};
use encantis_core::span::Span;
use encantis_core::syntax::{format::format, read, Reading};
use encantis_core::{compile_tree, Options};
use serde_json::{json, Value};

use crate::text::{Encoding, Text};

pub struct Document {
    pub uri: String,
    pub text: Text,
    reading: OnceCell<Reading>,
}

impl Document {
    pub fn new(uri: &str, text: String, encoding: Encoding) -> Document {
        Document { uri: uri.to_string(), text: Text::new(text, encoding), reading: OnceCell::new() }
    }

    pub fn source(&self) -> &str {
        self.text.as_str()
    }

    /// What of the text reads: worked out once for each text, when it is
    /// first asked for.
    pub fn reading(&self) -> &Reading {
        self.reading.get_or_init(|| read(self.source()))
    }

    /// Makes changes to the text, each to what the ones before it left.
    pub fn change(&mut self, changes: &[Value]) {
        for change in changes {
            if let Some(text) = self.text.changed(change) {
                self.text = text;
            }
        }
        self.reading = OnceCell::new();
    }

    /// What `ents check` says of the text: the first syntax error alone, or
    /// everything the compiler finds. Where that is something this compiler
    /// doesn't have yet, it is all that is said: an error beside it may only
    /// follow from it.
    pub fn diagnostics(&self) -> Vec<Value> {
        let reading = self.reading();
        let mut found = match &reading.error {
            Some(error) => vec![Diagnostic::error(error.span, &error.message)],
            None => compile_tree(&reading.ast, self.source(), Options { tests: true, ..Options::default() }).diagnostics,
        };
        let unsupported = |diagnostic: &Diagnostic| diagnostic.severity == Severity::Unsupported;
        if found.iter().any(unsupported) {
            found.retain(unsupported);
        }
        // (the warnings after the errors, as `ents check` prints them)
        found.sort_by_key(|diagnostic| diagnostic.severity == Severity::Warning);
        found.iter().map(|diagnostic| self.diagnostic(diagnostic)).collect()
    }

    fn diagnostic(&self, found: &Diagnostic) -> Value {
        let severity = match found.severity {
            Severity::Error => 1,
            Severity::Warning => 2,
            // (it says something of the compiler and nothing of the program)
            Severity::Unsupported => 3,
        };
        let mut said = json!({
            "range": self.text.range(self.shown(found.span)),
            "severity": severity,
            "source": "encantis",
            "message": found.message,
        });
        if found.message.contains("is never used") {
            said["tags"] = json!([1]);
        }
        if !found.required_from.is_empty() {
            let range = |at: u32| self.text.range(self.shown(Span::new(at, at)));
            let call = |&at: &u32| json!({ "location": { "uri": self.uri, "range": range(at) }, "message": "required from" });
            said["relatedInformation"] = found.required_from.iter().map(call).collect();
        }
        said
    }

    /// What is underlined for a place: the name that starts there, or what
    /// stands there up to the next blank, and one character at least. A
    /// diagnostic is about where it starts, and what the compiler says of a
    /// whole function would underline all of it.
    fn shown(&self, span: Span) -> Span {
        let rest = &self.source()[span.start as usize..];
        let run = |of: fn(char) -> bool| rest.find(|c| !of(c)).unwrap_or(rest.len());
        let name = if rest.starts_with(|c: char| c.is_ascii_digit()) { 0 } else { run(|c| c.is_ascii_alphanumeric() || c == '_') };
        let one = rest.chars().next().filter(|c| !matches!(c, '\n' | '\r')).map_or(0, char::len_utf8);
        let length = if name > 0 { name } else { run(|c| !c.is_whitespace()).max(one) };
        Span::new(span.start, span.start + length as u32)
    }

    /// One edit that writes the whole text as the formatter has it, or none.
    pub fn formatting(&self) -> Value {
        let formatted = format(self.source());
        if formatted == self.source() {
            return json!([]);
        }
        json!([{ "range": self.text.range(Span::new(0, self.source().len() as u32)), "newText": formatted }])
    }
}
