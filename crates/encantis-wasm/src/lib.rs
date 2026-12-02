//! The language server and the compiler as one WebAssembly module, for the
//! VS Code extension (packages/extension), on desktop and on the web.
//!
//! `Server` is `encantis_lsp::Server` with the host of one of the two
//! extensions: it is given each JSON-RPC message of the client as text and
//! gives the messages to send. `compileToWat` is the WAT preview's compile
//! step (`compileToWat` of packages/extension/src/wat.ts, as it was written
//! on the TypeScript compiler).
//!
//! Built for `wasm32-unknown-unknown` and given its JavaScript glue by
//! `wasm-bindgen` (packages/extension/scripts/wasm.ts, which also sets the
//! stack's size: the compiler recurses as deep as the source nests).

use std::cell::RefCell;

use encantis_compiler::checker::{typecheck_program, TypecheckOptions};
use encantis_compiler::codegen::{checker_modules, program_to_wat, program_to_wat_with_tests, CodegenError};
use encantis_compiler::loader::{load_module, LoadOptions};
use encantis_lsp::{Answer, FoundFiles, Host};
use js_sys::Function;
use serde_json::{json, Value};
use wasm_bindgen::prelude::*;

// The host of both extensions. The workspace's files are found by the
// editor (encantis/findFiles). A file that is not open is read by
// `read_file` where there is one (the desktop server: the disk, by its
// path), and else by the editor (the web server: encantis/readFile, by its
// URI).
struct EditorHost {
    read_file: Option<Function>,
}

impl Host for EditorHost {
    fn read_file(&self, path: &str) -> Answer<Option<String>> {
        match &self.read_file {
            // readFile(path, 'utf8').catch(() => null)
            Some(read) => Answer::Ready(Ok(read.call1(&JsValue::NULL, &JsValue::from_str(path)).ok().and_then(|text| text.as_string()))),
            None => Answer::Unset,
        }
    }

    fn read_uri(&self, uri: &str) -> Answer<Option<String>> {
        match &self.read_file {
            Some(_) => Answer::Unset,
            None => Answer::Ask { method: "encantis/readFile".to_string(), params: Some(Value::Array(vec![Value::String(uri.to_string())])) },
        }
    }

    fn find_files(&self, _folders: &[String]) -> Answer<FoundFiles> {
        Answer::Ask { method: "encantis/findFiles".to_string(), params: None }
    }

    fn now(&self) -> f64 {
        js_sys::Date::now()
    }
}

/// The language server, on no transport
#[wasm_bindgen]
pub struct Server {
    server: encantis_lsp::Server,
}

#[wasm_bindgen]
impl Server {
    /// `read_file(path)`: the text of a file of the disk, or null. With it
    /// the server is the desktop extension's; without, the web extension's,
    /// which asks the client for a file (`encantis/readFile`).
    #[wasm_bindgen(constructor)]
    pub fn new(read_file: Option<Function>) -> Server {
        Server { server: encantis_lsp::Server::new(Box::new(EditorHost { read_file })) }
    }

    /// Takes a message of the client, as JSON, and gives the messages to
    /// send it, each as JSON, in order (`encantis_lsp::Server::handle`).
    pub fn handle(&mut self, message: &str) -> Vec<String> {
        self.server.handle_text(message)
    }

    /// Once the client has sent `exit`: the code to end with
    pub fn exited(&self) -> Option<i32> {
        self.server.exited()
    }

    /// Whether the client has asked to shut down
    #[wasm_bindgen(js_name = shutdownReceived)]
    pub fn shutdown_received(&self) -> bool {
        self.server.shutdown_received()
    }
}

/// The program a file is the entry of, compiled to WAT as `encantis compile`
/// compiles it, as JSON: `{"wat": ...}`, or `{"error": ...}` with why it is
/// not, the text of a WAT comment.
///
/// `read(path)` gives a file's text, null where there is no such file, and
/// undefined for a file that is not read yet: the answer is then
/// `{"missing": [path, ...]}`, the files to read before asking again. (A
/// file is read by the editor, which takes its time; the compiler does not
/// wait.)
#[wasm_bindgen(js_name = compileToWat)]
pub fn compile_to_wat(path: &str, with_tests: bool, read: &Function) -> String {
    let missing: RefCell<Vec<String>> = RefCell::new(Vec::new());
    let read_file = |path: &str| -> Option<String> {
        let text = read.call1(&JsValue::NULL, &JsValue::from_str(path)).unwrap_or(JsValue::NULL);
        if text.is_undefined() {
            missing.borrow_mut().push(path.to_string());
        }
        text.as_string()
    };
    let load = load_module(path, LoadOptions { include_tests: with_tests }, &read_file);
    let missing = missing.into_inner();
    if !missing.is_empty() {
        return json!({ "missing": missing }).to_string();
    }
    if !load.errors.is_empty() {
        let lines: Vec<String> = load.errors.iter().map(|e| format!(";; {}: {}", e.file_path, first_line(&e.message))).collect();
        return json!({ "error": lines.join("\n") }).to_string();
    }
    let entry = load.entry.path.clone();
    let options = TypecheckOptions { include_tests: Some(with_tests), ..TypecheckOptions::default() };
    let check = typecheck_program(&checker_modules(&load.modules), &entry, Some(&options));
    if !check.errors.is_empty() {
        let mut lines = vec![";; Type errors:".to_string()];
        for result in check.results.values() {
            lines.extend(result.errors.iter().map(|e| format!(";; {}", first_line(&e.message))));
        }
        return json!({ "error": lines.join("\n") }).to_string();
    }
    let written = if with_tests { program_to_wat_with_tests(&load.modules, &check.results, &entry, None).map(|program| program.wat) } else { program_to_wat(&load.modules, &check.results, &entry, None) };
    match written {
        Ok(wat) => json!({ "wat": wat }).to_string(),
        // A function nested deeper than wabt reads is an error of its own
        // (2.12): the WAT is not handed to wabt.
        Err(CodegenError::NestingLimit(e)) => json!({ "error": format!(";; {}", first_line(&e.message)) }).to_string(),
        // Any other refusal is thrown by the TypeScript compiler, and shown
        // by the preview as this.
        Err(CodegenError::Other(message)) => json!({ "error": format!(";; Internal compiler error: {message}") }).to_string(),
    }
}

fn first_line(message: &str) -> &str {
    message.split('\n').next().unwrap_or("")
}
