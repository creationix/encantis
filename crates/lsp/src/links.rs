//! The path an import names another source file by is a link to that file.

use encantis_core::span::Span;
use encantis_core::syntax::ast::DeclKind;
use encantis_core::syntax::walk::Part;
use serde_json::{json, Value};

use crate::document::Document;
use crate::uri;

pub fn links(document: &Document) -> Value {
    let mut links = Vec::new();
    document.reading().ast.every(&mut |part| {
        let Part::Decl(decl) = part else { return };
        let DeclKind::Import(import) = &decl.kind else { return };
        let written = Span::new(import.module.span.start + 1, import.module.span.end - 1);
        let path = written.text(document.source());
        // (what is written with an escape, or as x"...", is no path to show)
        let plain = path.as_bytes() == import.module.bytes;
        let file = ["./", "../", "/"].iter().any(|start| path.starts_with(start));
        if !(plain && file) {
            return;
        }
        if let Some(target) = uri::imported(&document.uri, path) {
            links.push(json!({ "range": document.text.range(written), "target": target }));
        }
    });
    Value::Array(links)
}
