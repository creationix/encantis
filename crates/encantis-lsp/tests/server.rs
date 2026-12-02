// The server as a state machine: what it sends for each message, and how a
// handler that asks the client something is answered later, by the call that
// is given the client's answer.

use encantis_lsp::{Answer, ClientHost, FoundFiles, Host, Server};
use serde_json::{json, Value};

fn open(uri: &str, version: u32, text: &str) -> Value {
    json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": { "uri": uri, "languageId": "encantis", "version": version, "text": text } } })
}

fn request(id: u32, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

fn at(uri: &str, line: u32, character: u32) -> Value {
    json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } })
}

const MAIN: &str = "import \"./lib\" ( \"twice\" func twice(n: u32) -> u32 )\nexport func f() -> u32 => twice(2)\n";
const LIB: &str = "export func twice(n: u32) -> u32 => n * 2\n";

// A web editor's document: the file it imports is the client's, which is
// asked for it. Until it answers the document has no analysis, and other
// messages are answered meanwhile.
#[test]
fn a_file_the_client_has_is_asked_for_and_waited_for() {
    let mut server = Server::new(Box::new(ClientHost { now: None }));
    let uri = "vscode-vfs://github/o/r/main.ents";
    let asked = server.handle(open(uri, 1, MAIN));
    assert_eq!(asked, [json!({ "jsonrpc": "2.0", "id": 0, "method": "encantis/readFile", "params": ["vscode-vfs://github/o/r/lib.ents"] })]);
    // Not checked yet: nothing to hover from, and the request is answered
    assert_eq!(server.handle(request(1, "textDocument/hover", at(uri, 1, 27))), [json!({ "jsonrpc": "2.0", "id": 1, "result": null })]);
    // The client's answer: the document is checked in its program
    let checked = server.handle(json!({ "jsonrpc": "2.0", "id": 0, "result": LIB }));
    assert_eq!(checked, [json!({ "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": { "uri": uri, "diagnostics": [] } })]);
    let hover = server.handle(request(2, "textDocument/hover", at(uri, 1, 27)));
    assert_eq!(hover[0]["result"]["contents"]["value"], "```encantis\nfunc twice(n:u32) -> u32\n```");
    // Where the other file declares it, by the text the client gave
    let definition = server.handle(request(3, "textDocument/definition", at(uri, 0, 30)));
    assert_eq!(definition[0]["result"]["uri"], "vscode-vfs://github/o/r/lib.ents");
    // An answer that is an error is a file that is not there
    let other = "vscode-vfs://github/o/r/other.ents";
    let asked = server.handle(open(other, 1, MAIN));
    assert_eq!(asked[0]["id"], 1);
    let alone = server.handle(json!({ "jsonrpc": "2.0", "id": 1, "error": { "code": -32603, "message": "no such file" } }));
    assert_eq!(alone[0]["params"]["uri"], other);
}

// The workspace's files are the client's to find: a search waits for them,
// and asks again only after a while.
#[test]
fn the_workspace_files_are_asked_for() {
    let mut server = Server::new(Box::new(ClientHost { now: None }));
    let uri = "vscode-vfs://github/o/r/a.ents";
    server.handle(open(uri, 1, "export func alpha() -> u32 => 1\n"));
    let asked = server.handle(request(1, "workspace/symbol", json!({ "query": "" })));
    assert_eq!(asked, [json!({ "jsonrpc": "2.0", "id": 0, "method": "encantis/findFiles" })]);
    let asked = server.handle(json!({ "jsonrpc": "2.0", "id": 0, "result": ["vscode-vfs://github/o/r/b.ents"] }));
    assert_eq!(asked[0]["method"], "encantis/readFile");
    let found = server.handle(json!({ "jsonrpc": "2.0", "id": 1, "result": "func beta() -> u32 => 2\n" }));
    let names: Vec<&str> = found[0]["result"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["alpha", "beta"]);
    assert_eq!(found[0]["id"], 1);
    // The files found are kept; the file is read again
    let again = server.handle(request(2, "workspace/symbol", json!({ "query": "be" })));
    assert_eq!(again[0]["method"], "encantis/readFile");
}

// A host that reads nothing itself and has the client find the files
struct Finding;

impl Host for Finding {
    fn find_files(&self, _folders: &[String]) -> Answer<FoundFiles> {
        Answer::Ask { method: "encantis/findFiles".to_string(), params: None }
    }
}

// editing.test.ts, "an edit of a document that changed while the rename was
// checked is refused": the rename of a field waits for the workspace's
// files, and the document changes before they are listed.
#[test]
fn a_rename_is_refused_where_the_document_changed_while_it_was_checked() {
    let mut server = Server::new(Box::new(Finding));
    let uri = "file:///project/shapes.ents";
    let text = "export func pair(n: u32) -> (count: u32, clipped: bool) => (count: n, clipped: n > 9)\n";
    server.handle(request(1, "initialize", json!({ "capabilities": { "workspace": { "workspaceEdit": { "documentChanges": true } } } })));
    server.handle(open(uri, 1, text));
    let rename = |id: u32, line: u32| request(id, "textDocument/rename", json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": 29 }, "newName": "total" }));
    let asked = server.handle(rename(2, 0));
    assert_eq!(asked, [json!({ "jsonrpc": "2.0", "id": 0, "method": "encantis/findFiles" })]);
    let changed = server.handle(json!({ "jsonrpc": "2.0", "method": "textDocument/didChange", "params": { "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": format!("// a line above\n{text}") }] } }));
    assert_eq!(changed[0]["method"], "textDocument/publishDiagnostics");
    let refused = server.handle(json!({ "jsonrpc": "2.0", "id": 0, "result": [] }));
    assert_eq!(refused, [json!({ "jsonrpc": "2.0", "id": 2, "error": { "code": -32803, "message": "The file changed while the rename was checked: try again" } })]);
    // Asked again, of the text as it is, the edits are of its version
    server.handle(rename(3, 1));
    let renamed = server.handle(json!({ "jsonrpc": "2.0", "id": 1, "result": [] }));
    assert_eq!(renamed[0]["result"]["documentChanges"][0]["textDocument"], json!({ "uri": uri, "version": 2 }));
    assert_eq!(renamed[0]["result"]["documentChanges"][0]["edits"].as_array().unwrap().len(), 2);
}

// What the connection answers itself
#[test]
fn the_protocol() {
    let mut server = Server::default();
    let unhandled = server.handle(request(1, "textDocument/codeAction", json!({})));
    assert_eq!(unhandled, [json!({ "jsonrpc": "2.0", "id": 1, "error": { "code": -32601, "message": "Unhandled method textDocument/codeAction" } })]);
    let none = server.handle(json!({ "jsonrpc": "2.0", "id": 2, "method": "textDocument/hover" }));
    assert_eq!(none[0]["error"], json!({ "code": -32602, "message": "Request textDocument/hover defines 1 params but received none." }));
    assert!(server.handle(json!({ "jsonrpc": "2.0", "method": "$/setTrace", "params": { "value": "off" } })).is_empty());
    server.handle(open("file:///a.ents", 1, "func a() {}\n"));
    let unversioned = server.handle(json!({ "jsonrpc": "2.0", "method": "textDocument/didChange", "params": { "textDocument": { "uri": "file:///a.ents" }, "contentChanges": [{ "text": "x" }] } }));
    assert_eq!(unversioned[0]["params"]["message"], "Notification handler 'textDocument/didChange' failed with message: Received document change event for file:///a.ents without valid version identifier");
    assert_eq!(server.handle(request("x".len() as u32, "textDocument/willSaveWaitUntil", json!({ "textDocument": { "uri": "file:///a.ents" }, "reason": 1 })))[0]["result"], json!([]));
    assert_eq!(server.exited(), None);
    server.handle(json!({ "jsonrpc": "2.0", "method": "exit" }));
    assert_eq!(server.exited(), Some(1));
    let mut server = Server::default();
    assert_eq!(server.handle(json!({ "jsonrpc": "2.0", "id": "last", "method": "shutdown" })), [json!({ "jsonrpc": "2.0", "id": "last", "result": null })]);
    server.handle(json!({ "jsonrpc": "2.0", "method": "exit" }));
    assert_eq!(server.exited(), Some(0));
}

// An incremental change is made to the text as the changes before it left
// it, at positions in UTF-16 code units.
#[test]
fn incremental_changes() {
    let mut server = Server::default();
    let uri = "file:///a.ents";
    server.handle(open(uri, 1, "// 😀 smile\nexport func f() -> u32 => 1\n"));
    let edit = json!({ "jsonrpc": "2.0", "method": "textDocument/didChange", "params": { "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [
        { "range": { "start": { "line": 0, "character": 6 }, "end": { "line": 0, "character": 11 } }, "text": "grin" },
        { "range": { "start": { "line": 1, "character": 12 }, "end": { "line": 1, "character": 13 } }, "text": "g" },
    ] } });
    assert_eq!(server.handle(edit)[0]["params"]["diagnostics"], json!([]));
    let symbols = server.handle(request(1, "textDocument/documentSymbol", json!({ "textDocument": { "uri": uri } })));
    assert_eq!(symbols[0]["result"][0]["name"], "g");
    let formatted = server.handle(request(2, "textDocument/formatting", json!({ "textDocument": { "uri": uri }, "options": {} })));
    assert_eq!(formatted[0]["result"], json!([]));
}
