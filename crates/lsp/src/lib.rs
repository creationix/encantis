//! The Encantis language server as a value: a message of the Language Server
//! Protocol in, messages out. It reads no file, starts no thread and asks no
//! clock, so it is the same server in an editor's window as in `ents lsp`,
//! which is this and a loop over stdin and stdout.
//!
//! What it needs of the outside it asks for by messages too: the workspace's
//! files (`encantis/findFiles`) and the text of one that is not open
//! (`encantis/readFile`). A request that needs one waits, and is answered
//! again from its start once that is there, so nothing is half done.

mod branches;
mod calls;
mod complete;
mod document;
mod folding;
mod hints;
mod hover;
mod links;
mod names;
mod others;
mod outline;
mod scope;
mod text;
mod tokens;
pub mod uri;
mod words;

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};

use serde_json::{json, Value};

use document::Document;
use encantis_core::load::Given;
use others::{Files, Imports};
use outline::Kind;
use text::Encoding;

/// The two requests the server makes: `{ folders }` in and a list of URIs
/// out, and `{ uri }` in and `{ text, uri }` or null out. That second URI is
/// the file's own, where links are followed.
pub const FIND_FILES: &str = "encantis/findFiles";
pub const READ_FILE: &str = "encantis/readFile";

/// A search of the workspace ends after the file that makes it this many
/// symbols.
const MOST_SYMBOLS: usize = 1000;

/// An error the protocol has a number for.
#[derive(Clone, Copy)]
enum Code {
    ParseError = -32700,
    InvalidRequest = -32600,
    MethodNotFound = -32601,
    InvalidParams = -32602,
    InternalError = -32603,
    NotInitialized = -32002,
    /// A request that is right, of something that cannot be done
    RequestFailed = -32803,
    Cancelled = -32800,
    ContentModified = -32801,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// Before `initialize`
    New,
    Running,
    /// After `shutdown`
    Shut,
    /// After `exit`, with the status to end with
    Exited(u8),
}

/// Something the server asks the outside for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Question {
    Files,
    Text(String),
}

/// A request, with what was asked for it and what came back.
struct Request {
    id: Value,
    method: String,
    params: Value,
    files: Option<Vec<String>>,
    /// What was read, by the URIs it was asked for by
    texts: BTreeMap<String, Option<Given>>,
    /// The questions not answered yet, by the ids they went out with
    waits_for: BTreeMap<u64, Question>,
}

impl Request {
    /// The document it is about.
    fn about(&self) -> Option<&str> {
        ["/textDocument/uri", "/item/uri"].iter().find_map(|path| self.params.pointer(path)?.as_str())
    }
}

/// Why a request has no answer.
enum Stop {
    Error(Code, String),
    Needs(Vec<Question>),
}

pub struct Server {
    phase: Phase,
    encoding: Encoding,
    /// Whether an edit can say which version of a document it is of
    versioned: bool,
    /// The workspace's folders, by their URIs
    folders: Vec<String>,
    /// The open documents, by their URIs, and the version of each
    documents: BTreeMap<String, (Value, Document)>,
    /// The documents whose diagnostics are to be worked out
    changed: BTreeSet<String>,
    waiting: Vec<Request>,
    asked: u64,
    /// Says that the call which comes now was made before and its work ended
    /// the module, as a panic does on wasm and a text nested deeper than the
    /// stack: the work is not done again, and what goes back says so.
    pub failing: bool,
}

impl Default for Server {
    fn default() -> Server {
        Server::new()
    }
}

impl Server {
    pub fn new() -> Server {
        Server {
            phase: Phase::New,
            encoding: Encoding::default(),
            versioned: false,
            folders: Vec::new(),
            documents: BTreeMap::new(),
            changed: BTreeSet::new(),
            waiting: Vec::new(),
            asked: 0,
            failing: false,
        }
    }

    /// The status to end with, once the client has said to.
    pub fn exited(&self) -> Option<u8> {
        match self.phase {
            Phase::Exited(status) => Some(status),
            _ => None,
        }
    }

    /// Takes a message as it is sent, and gives those that go back.
    pub fn receive(&mut self, body: &str) -> Vec<Value> {
        match serde_json::from_str(body).or_else(|_| serde_json::from_str(&text::whole(body))) {
            Ok(message) => self.handle(message),
            Err(e) => vec![refusal(Value::Null, Code::ParseError, e.to_string())],
        }
    }

    /// Takes a message, and gives those that go back.
    pub fn handle(&mut self, mut message: Value) -> Vec<Value> {
        let mut out = Vec::new();
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Value::as_str).map(String::from);
        let params = message.get_mut("params").map(Value::take).unwrap_or_default();
        match (method, id) {
            (Some(method), Some(id)) => self.request(id, method, params, &mut out),
            (Some(method), None) => self.notification(&method, &params, &mut out),
            (None, Some(id)) if message.get("result").is_some() || message.get("error").is_some() => {
                let result = message.get_mut("result").map(Value::take).unwrap_or_default();
                self.answered(&id, result, &mut out);
            }
            _ => out.push(refusal(Value::Null, Code::InvalidRequest, "a message is one request, one notification or one response")),
        }
        out
    }

    /// The diagnostics of one document that changed, or none where there is
    /// none left. They are worked out here and not as a change comes, so that
    /// of a queue of keystrokes only the last is checked: whoever runs the
    /// server calls this when no message waits.
    pub fn idle(&mut self) -> Option<Value> {
        let uri = self.changed.pop_first()?;
        let (version, document) = self.documents.get(&uri)?;
        let found = self.guarded(|| document.diagnostics()).unwrap_or_else(|| {
            let first = document.text.range(Default::default());
            let message = "the compiler failed on this text: a bug in it, or more nesting than its stack holds";
            vec![json!({ "range": first, "severity": 1, "source": "encantis", "message": message })]
        });
        Some(diagnostics(&uri, version, found))
    }

    /// Runs work on a text the server did not write. A bug in the compiler
    /// ends the answer it was found in, and not the server.
    fn guarded<T>(&self, work: impl FnOnce() -> T) -> Option<T> {
        if self.failing {
            return None;
        }
        catch_unwind(AssertUnwindSafe(work)).ok()
    }

    fn request(&mut self, id: Value, method: String, params: Value, out: &mut Vec<Value>) {
        let refused = match (self.phase, method.as_str()) {
            (Phase::New, "initialize") => {
                self.phase = Phase::Running;
                out.push(response(id, self.initialize(&params)));
                return;
            }
            (Phase::New, _) => (Code::NotInitialized, "the first request is initialize"),
            (Phase::Running, "initialize") => (Code::InvalidRequest, "initialize is asked once"),
            (Phase::Running, "shutdown") => {
                self.phase = Phase::Shut;
                self.end(|_| true, Code::Cancelled, "cancelled", out);
                out.push(response(id, Value::Null));
                return;
            }
            (Phase::Running, _) => {
                let request = Request { id, method, params, files: None, texts: BTreeMap::new(), waits_for: BTreeMap::new() };
                return self.ask(request, out);
            }
            (Phase::Shut | Phase::Exited(_), _) => (Code::InvalidRequest, "the server is shut down"),
        };
        out.push(refusal(id, refused.0, refused.1));
    }

    fn initialize(&mut self, params: &Value) -> Value {
        let offered = params.pointer("/capabilities/general/positionEncodings").and_then(Value::as_array);
        let known = offered.into_iter().flatten().filter_map(Value::as_str).find_map(Encoding::named);
        self.encoding = known.unwrap_or_default();
        self.versioned = params.pointer("/capabilities/workspace/workspaceEdit/documentChanges") == Some(&json!(true));
        self.folders = uris(params.get("workspaceFolders"));
        if self.folders.is_empty() {
            self.folders.extend(params.get("rootUri").and_then(Value::as_str).map(String::from));
        }
        json!({
            "capabilities": {
                "positionEncoding": self.encoding.name(),
                // (2: each change is sent as the range it replaces)
                "textDocumentSync": { "openClose": true, "change": 2 },
                "callHierarchyProvider": true,
                "codeActionProvider": { "codeActionKinds": ["quickfix"] },
                "completionProvider": { "triggerCharacters": ["."] },
                "definitionProvider": true,
                "documentFormattingProvider": true,
                "documentHighlightProvider": true,
                "documentLinkProvider": { "resolveProvider": false },
                "documentSymbolProvider": true,
                "foldingRangeProvider": true,
                "hoverProvider": true,
                "inlayHintProvider": true,
                "referencesProvider": true,
                "renameProvider": { "prepareProvider": true },
                "semanticTokensProvider": {
                    "legend": { "tokenTypes": tokens::TYPES, "tokenModifiers": tokens::MODIFIERS },
                    "full": true,
                },
                "signatureHelpProvider": { "triggerCharacters": ["(", ","] },
                "workspaceSymbolProvider": true,
                "workspace": { "workspaceFolders": { "supported": true, "changeNotifications": true } },
            },
            "serverInfo": { "name": "encantis", "version": env!("CARGO_PKG_VERSION") },
        })
    }

    fn notification(&mut self, method: &str, params: &Value, out: &mut Vec<Value>) {
        if method == "exit" {
            self.phase = Phase::Exited(u8::from(self.phase != Phase::Shut));
        }
        if self.phase != Phase::Running {
            return;
        }
        let uri = params.pointer("/textDocument/uri").and_then(Value::as_str);
        let version = params.pointer("/textDocument/version").cloned().unwrap_or_default();
        // (what is asked of a text names places in it, and its answer may
        // write in it)
        if uri.is_some() {
            self.end(|request| request.about() == uri, Code::ContentModified, "the document has changed", out);
        }
        match (method, uri) {
            ("textDocument/didOpen", Some(uri)) => {
                let text = params.pointer("/textDocument/text").and_then(Value::as_str).unwrap_or_default();
                self.documents.insert(uri.to_string(), (version, Document::new(uri, text.to_string(), self.encoding)));
                self.changed.insert(uri.to_string());
            }
            ("textDocument/didChange", Some(uri)) => {
                let changes = params.get("contentChanges").and_then(Value::as_array);
                if let (Some(open), Some(changes)) = (self.documents.get_mut(uri), changes) {
                    *open = (version, open.1.changed(changes));
                    self.changed.insert(uri.to_string());
                }
            }
            ("textDocument/didClose", Some(uri)) => {
                self.changed.remove(uri);
                if self.documents.remove(uri).is_some() {
                    out.push(diagnostics(uri, &Value::Null, Vec::new()));
                }
            }
            ("$/cancelRequest", _) => {
                let id = params.get("id");
                self.end(|request| Some(&request.id) == id, Code::Cancelled, "cancelled", out);
            }
            ("workspace/didChangeWorkspaceFolders", _) => {
                let removed = uris(params.pointer("/event/removed"));
                self.folders.retain(|folder| !removed.contains(folder));
                self.folders.extend(uris(params.pointer("/event/added")));
            }
            _ => {}
        }
    }

    /// Ends requests that wait. One that is answered already is no longer
    /// here, and a cancel of it says nothing.
    fn end(&mut self, which: impl Fn(&Request) -> bool, code: Code, why: &str, out: &mut Vec<Value>) {
        self.waiting.retain(|request| {
            let ended = which(request);
            if ended {
                out.push(refusal(request.id.clone(), code, why));
            }
            !ended
        });
    }

    /// Answers a request, or asks for what it lacks and lets it wait.
    fn ask(&mut self, mut request: Request, out: &mut Vec<Value>) {
        let id = request.id.clone();
        let internal = || Err(Stop::Error(Code::InternalError, "the server failed in this request".to_string()));
        match self.guarded(|| self.answer(&request)).unwrap_or_else(internal) {
            Ok(result) => out.push(response(id, result)),
            Err(Stop::Error(code, message)) => out.push(refusal(id, code, message)),
            Err(Stop::Needs(questions)) => {
                for question in questions {
                    self.asked += 1;
                    let (method, params) = match &question {
                        Question::Files => (FIND_FILES, json!({ "folders": self.folders })),
                        Question::Text(uri) => (READ_FILE, json!({ "uri": uri })),
                    };
                    out.push(json!({ "jsonrpc": "2.0", "id": self.asked, "method": method, "params": params }));
                    request.waits_for.insert(self.asked, question);
                }
                self.waiting.push(request);
            }
        }
    }

    /// Takes what came back for a question. Null, or an error, is a file
    /// that is not there.
    fn answered(&mut self, id: &Value, result: Value, out: &mut Vec<Value>) {
        let mut waiting = self.waiting.iter_mut().enumerate();
        let found = id.as_u64().and_then(|id| waiting.find_map(|(i, request)| Some((i, request.waits_for.remove(&id)?, request))));
        // (the request it was for may have ended)
        let Some((i, question, request)) = found else { return };
        match question {
            Question::Files => {
                let listed = result.as_array().into_iter().flatten().filter_map(Value::as_str);
                request.files = Some(listed.map(String::from).collect());
            }
            Question::Text(uri) => {
                let said = |what: &str| result[what].as_str().map(String::from);
                let file = said("text").map(|text| Given { text, is: said("uri").unwrap_or(uri.clone()) });
                request.texts.insert(uri, file);
            }
        }
        if request.waits_for.is_empty() {
            let request = self.waiting.remove(i);
            self.ask(request, out);
        }
    }

    fn answer(&self, request: &Request) -> Result<Value, Stop> {
        let about: fn(&Document, &Value) -> Result<Value, String> = match request.method.as_str() {
            "workspace/symbol" => return self.workspace_symbols(request),
            "callHierarchy/incomingCalls" => |document, params| Ok(calls::incoming(document, params)),
            "callHierarchy/outgoingCalls" => |document, params| Ok(calls::outgoing(document, params)),
            "textDocument/codeAction" => |document, params| Ok(document.code_actions(params)),
            "textDocument/completion" => |document, params| Ok(complete::completion(document, params)),
            "textDocument/definition" => |document, params| Ok(names::definition(document, params)),
            "textDocument/documentHighlight" => |document, params| Ok(names::highlights(document, params)),
            "textDocument/documentLink" => |document, _| Ok(links::links(document)),
            "textDocument/documentSymbol" => |document, _| Ok(outline::symbols(document)),
            "textDocument/foldingRange" => |document, _| Ok(folding::folding(document)),
            "textDocument/formatting" => |document, _| Ok(document.formatting()),
            "textDocument/hover" => |document, params| Ok(hover::hover(document, params)),
            "textDocument/inlayHint" => |document, params| Ok(hints::hints(document, params)),
            "textDocument/prepareCallHierarchy" => |document, params| Ok(calls::prepare(document, params)),
            "textDocument/prepareRename" => names::prepare_rename,
            "textDocument/references" => |document, params| Ok(names::references(document, params)),
            "textDocument/rename" => names::rename,
            "textDocument/semanticTokens/full" => |document, _| Ok(tokens::tokens(document)),
            "textDocument/signatureHelp" => |document, params| Ok(calls::signature_help(document, params)),
            method => return Err(Stop::Error(Code::MethodNotFound, format!("there is no {method} here"))),
        };
        let Some(uri) = request.about() else {
            return Err(Stop::Error(Code::InvalidParams, "a request about a document names it: textDocument.uri".to_string()));
        };
        // A document that is not open is answered for as an empty one
        let empty = (Value::Null, Document::new(uri, String::new(), self.encoding));
        let (version, document) = self.documents.get(uri).unwrap_or(&empty);
        let program = match request.method.as_str() {
            "textDocument/prepareRename" | "textDocument/rename" => self.in_its_program(request, document)?,
            _ => None,
        };
        let document = program.as_ref().unwrap_or(document);
        let mut answer = about(document, &request.params).map_err(|why| Stop::Error(Code::RequestFailed, why))?;
        match request.method.as_str() {
            "textDocument/rename" if !answer.is_null() => {
                self.hold_others(request, document, &answer)?;
                answer = self.edit(uri, version, answer);
            }
            "textDocument/codeAction" => {
                for action in answer.as_array_mut().into_iter().flatten() {
                    action["edit"] = self.edit(uri, version, action["edit"].take());
                }
            }
            _ => {}
        }
        Ok(answer)
    }

    /// Some files with all that they import, and the open ones: each as it is
    /// open, or as it was read.
    fn files(&self, request: &Request, root: &str, from: &[String]) -> Result<(Files, Imports), Stop> {
        let here = |uri: &str| uri::path(uri).filter(|(other, _)| *other == root).map(|(_, path)| path);
        let mut files = Files::new();
        for (uri, file) in &request.texts {
            let Some(path) = here(uri) else { continue };
            let is = |file: &Given| here(&file.is).unwrap_or(path.clone());
            let file = file.as_ref().map(|file| Given { text: file.text.clone(), is: is(file) });
            files.insert(path, file);
        }
        let read: BTreeSet<String> = files.keys().cloned().collect();
        // (one that is open may have no file yet, or is read by a link)
        let mut open: Vec<String> = Vec::new();
        for (path, document) in self.documents.iter().filter_map(|(uri, (_, document))| Some((here(uri)?, document))) {
            let text = document.source().to_string();
            let is = files.get(&path).and_then(Option::as_ref).map_or(path.clone(), |file| file.is.clone());
            files.values_mut().flatten().filter(|file| file.is == is).for_each(|file| file.text = text.clone());
            files.insert(path.clone(), Some(Given { text, is }));
            open.push(path);
        }
        let imports = others::imports(&files);
        let wanted = others::reached(&imports, from.iter().chain(&open).map(String::as_str));
        let unread = wanted.iter().filter(|path| !read.contains(**path));
        let unread: Vec<Question> = unread.map(|path| Question::Text(uri::at(root, path))).collect();
        match unread.is_empty() {
            true => Ok((files, imports)),
            false => Err(Stop::Needs(unread)),
        }
    }

    /// The document with the files that it imports, where it imports any. A
    /// name of it may be one of theirs.
    fn in_its_program(&self, request: &Request, document: &Document) -> Result<Option<Document>, Stop> {
        let Some((root, own)) = uri::path(&document.uri) else { return Ok(None) };
        if others::imported(document.reading(), &own).is_some_and(|files| files.is_empty()) {
            return Ok(None);
        }
        let (files, _) = self.files(request, root, &[])?;
        Ok(Some(document.beside(own, files)))
    }

    /// Refuses a rename that would leave another file behind: of the open
    /// documents as they are open, of the workspace's other files, and of
    /// what these import.
    fn hold_others(&self, request: &Request, document: &Document, edits: &Value) -> Result<(), Stop> {
        let Some(name) = names::goes_out(document, &request.params) else { return Ok(()) };
        let Some((root, own)) = uri::path(&document.uri) else { return Ok(()) };
        let listed: &[String] = match &request.files {
            Some(files) => files,
            None if self.folders.is_empty() => &[],
            None => return Err(Stop::Needs(vec![Question::Files])),
        };
        let listed = listed.iter().filter_map(|uri| uri::path(uri)).filter(|(other, _)| *other == root).map(|(_, path)| path);
        let (files, imports) = self.files(request, root, &listed.collect::<Vec<_>>())?;
        let written = edits.as_array().into_iter().flatten().rev();
        let changes: Vec<Value> = written.map(|edit| json!({ "range": edit["range"], "text": edit["newText"] })).collect();
        let new = request.params["newName"].as_str().unwrap_or_default();
        let after = document.changed(&changes);
        others::hold(&files, &imports, (&own, after.source()), &name, new).map_err(|why| Stop::Error(Code::RequestFailed, why))
    }

    /// The edits of a document as a client takes them: with the version
    /// they are of, where it can.
    fn edit(&self, uri: &str, version: &Value, edits: Value) -> Value {
        if self.versioned {
            json!({ "documentChanges": [{ "textDocument": { "uri": uri, "version": version }, "edits": edits }] })
        } else {
            json!({ "changes": { uri: edits } })
        }
    }

    /// The declarations whose names have the letters of the query, in their
    /// order: of the open documents as they are open, and of the workspace's
    /// other files.
    fn workspace_symbols(&self, request: &Request) -> Result<Value, Stop> {
        let Some(files) = &request.files else { return Err(Stop::Needs(vec![Question::Files])) };
        let open: BTreeSet<String> = self.documents.keys().map(|uri| uri::decoded(uri)).collect();
        let others: Vec<&String> = files.iter().filter(|uri| !open.contains(&uri::decoded(uri))).collect();
        let unread = others.iter().filter(|uri| !request.texts.contains_key(**uri));
        let unread: Vec<Question> = unread.map(|uri| Question::Text(uri.to_string())).collect();
        if !unread.is_empty() {
            return Err(Stop::Needs(unread));
        }
        let query = request.params.get("query").and_then(Value::as_str).unwrap_or_default().to_lowercase();
        let mut found = Vec::new();
        for (_, document) in self.documents.values() {
            search(document, &query, &mut found);
        }
        for uri in others {
            if found.len() >= MOST_SYMBOLS {
                break;
            }
            if let Some(Some(file)) = request.texts.get(uri) {
                search(&Document::new(uri, file.text.clone(), self.encoding), &query, &mut found);
            }
        }
        Ok(Value::Array(found))
    }
}

/// Adds the symbols of a document that a query asks for.
fn search(document: &Document, query: &str, found: &mut Vec<Value>) {
    let mut left: Vec<(outline::Symbol, Option<String>)> =
        outline::outline(document).into_iter().rev().map(|symbol| (symbol, None)).collect();
    while let Some((symbol, container)) = left.pop() {
        // What an import names is declared in another file
        if symbol.kind == Kind::Module {
            continue;
        }
        let mut letters = query.chars().peekable();
        symbol.name.to_lowercase().chars().for_each(|c| {
            letters.next_if_eq(&c);
        });
        if letters.peek().is_none() {
            let location = json!({ "uri": document.uri, "range": document.text.range(symbol.at) });
            let mut said = json!({ "name": symbol.name, "kind": symbol.kind as u32, "location": location });
            if let Some(container) = container {
                said["containerName"] = json!(container);
            }
            found.push(said);
        }
        left.extend(symbol.inside.into_iter().rev().map(|inner| (inner, Some(symbol.name.clone()))));
    }
}

/// The URIs of a list of folders.
fn uris(folders: Option<&Value>) -> Vec<String> {
    let folders = folders.and_then(Value::as_array).into_iter().flatten();
    folders.filter_map(|folder| folder.get("uri")?.as_str().map(String::from)).collect()
}

fn response(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn refusal(id: Value, code: Code, message: impl AsRef<str>) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code as i32, "message": message.as_ref() } })
}

fn diagnostics(uri: &str, version: &Value, found: Vec<Value>) -> Value {
    let mut params = json!({ "uri": uri, "diagnostics": found });
    if version.is_i64() {
        params["version"] = version.clone();
    }
    json!({ "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": params })
}
