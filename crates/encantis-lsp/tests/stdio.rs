// The .ents files `encantis lsp` finds in the workspace's folders, and that
// it says where the listing is not all of them: a rename depends on it.
// (packages/lsp/src/stdio.test.ts) And the server over framed messages.
#![cfg(feature = "stdio")]

use std::path::{Path, PathBuf};

use encantis_lsp::stdio::{serve, source_files, DiskHost};
use encantis_lsp::uri::{path_for, uri_of};
use serde_json::{json, Value};

struct Workspace(PathBuf);

impl Workspace {
    fn new(name: &str, files: &[&str]) -> Workspace {
        let dir = std::env::temp_dir().join(format!("encantis-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for file in files {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "export func f() -> u32 => 1\n").unwrap();
        }
        // As the server names it: with no link in it
        Workspace(std::fs::canonicalize(&dir).unwrap())
    }

    fn uri(&self) -> String {
        uri_of(&self.0.to_string_lossy())
    }

    fn names(&self, uris: &[String]) -> Vec<String> {
        let mut names: Vec<String> = uris.iter().map(|uri| uri[self.uri().len() + 1..].to_string()).collect();
        names.sort();
        names
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn uri_of_path(path: &Path) -> String {
    uri_of(&path.to_string_lossy())
}

#[test]
fn the_ents_files_of_the_folders_but_those_of_hidden_folders_and_node_modules() {
    let dir = Workspace::new("found", &["a.ents", "sub/b.ents", ".git/c.ents", "node_modules/d/e.ents", "notes.txt"]);
    let found = source_files(&[dir.uri()], 10000);
    assert_eq!(dir.names(&found.uris), ["a.ents", "sub/b.ents"]);
    assert_eq!(found.incomplete, None);
}

#[test]
fn says_where_it_could_not_look_and_where_it_stopped() {
    let dir = Workspace::new("stopped", &["a.ents", "b.ents", "c.ents"]);
    // A folder that is not there, and a file named as a folder, are read as
    // a folder the walk cannot read is: what is found is listed, and why it
    // is not all of it
    let missing = dir.0.join("gone");
    let unread = source_files(&[dir.uri(), uri_of_path(&missing)], 10000);
    assert_eq!(dir.names(&unread.uris), ["a.ents", "b.ents", "c.ents"]);
    // The folder by its path as the server names it
    let said = unread.incomplete.unwrap();
    assert!(said.contains(&format!("{} could not be read (ENOENT)", path_for(&uri_of_path(&missing)).unwrap())), "{said}");
    assert!(source_files(&[uri_of_path(&dir.0.join("a.ents"))], 10000).incomplete.unwrap().contains("could not be read (ENOTDIR)"));
    // Past the limit the rest is not looked for
    let stopped = source_files(&[dir.uri()], 2);
    assert_eq!(stopped.uris.len(), 2);
    assert_eq!(stopped.incomplete.as_deref(), Some("there are more than 2 .ents files, and the rest were not looked for"));
    assert_eq!(source_files(&[dir.uri()], 3).incomplete, None);
    // A folder of another file system is not looked in
    assert!(source_files(&["vscode-vfs://github/o/r".to_string()], 10000).incomplete.unwrap().contains("is not a folder"));
}

fn framed(messages: &[Value]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for message in messages {
        let text = message.to_string();
        bytes.extend(format!("Content-Length: {}\r\n\r\n{text}", text.len()).into_bytes());
    }
    bytes
}

fn unframed(mut bytes: &[u8]) -> Vec<Value> {
    let mut messages = Vec::new();
    while !bytes.is_empty() {
        let head = bytes.windows(4).position(|w| w == b"\r\n\r\n").expect("a header");
        let header = std::str::from_utf8(&bytes[..head]).unwrap();
        let length: usize = header.strip_prefix("Content-Length: ").expect("Content-Length").parse().unwrap();
        messages.push(serde_json::from_slice(&bytes[head + 4..head + 4 + length]).unwrap());
        bytes = &bytes[head + 4 + length..];
    }
    messages
}

// A document that imports a file on disk is checked with it, and the
// workspace's files are found on disk.
#[test]
fn serves_framed_messages_from_the_disk() {
    let dir = Workspace::new("served", &["lib.ents"]);
    std::fs::write(dir.0.join("lib.ents"), "export func twice(n: u32) -> u32 => n * 2\n").unwrap();
    let uri = format!("{}/main.ents", dir.uri());
    let text = "import \"./lib\" ( \"twice\" func twice(n: u32) -> u32 )\nexport func f() -> u32 => twice(\"no\")\n";
    let input = framed(&[
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "rootUri": dir.uri(), "capabilities": {} } }),
        json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": { "uri": uri, "languageId": "encantis", "version": 1, "text": text } } }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "textDocument/definition", "params": { "textDocument": { "uri": uri }, "position": { "line": 0, "character": 30 } } }),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "workspace/symbol", "params": { "query": "tw" } }),
        json!({ "jsonrpc": "2.0", "id": 4, "method": "shutdown" }),
        json!({ "jsonrpc": "2.0", "method": "exit" }),
        json!({ "jsonrpc": "2.0", "id": 5, "method": "shutdown" }),
    ]);
    let mut output = Vec::new();
    let code = serve(&input[..], &mut output, Box::new(DiskHost));
    assert_eq!(code, 0);
    let out = unframed(&output);
    assert_eq!(out.len(), 5, "{out:?}");
    assert_eq!(out[0]["result"]["capabilities"]["textDocumentSync"], 2);
    assert_eq!(out[1]["method"], "textDocument/publishDiagnostics");
    assert_eq!(out[1]["params"]["diagnostics"].as_array().unwrap().len(), 1, "{}", out[1]);
    // Where lib.ents declares what it exports
    assert_eq!(out[2]["result"], json!({ "uri": format!("{}/lib.ents", dir.uri()), "range": { "start": { "line": 0, "character": 12 }, "end": { "line": 0, "character": 17 } } }));
    let found: Vec<&str> = out[3]["result"].as_array().unwrap().iter().map(|s| s["location"]["uri"].as_str().unwrap()).collect();
    assert_eq!(found, [format!("{}/lib.ents", dir.uri())]);
    assert_eq!(out[4], json!({ "jsonrpc": "2.0", "id": 4, "result": null }));
}

// Without a shutdown request the server ends with 1, as the client is gone.
#[test]
fn ends_with_one_where_the_input_ends_with_no_shutdown() {
    let input = framed(&[json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "capabilities": {} } })]);
    let mut output = Vec::new();
    assert_eq!(serve(&input[..], &mut output, Box::new(DiskHost)), 1);
    assert_eq!(unframed(&output).len(), 1);
}
