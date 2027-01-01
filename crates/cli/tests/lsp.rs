//! `ents lsp` as an editor runs it: over its pipes, with a workspace on disk.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};

use serde_json::{json, Value};

struct Client {
    server: Child,
    out: BufReader<ChildStdout>,
}

impl Client {
    fn start() -> Client {
        Client::of(&mut Command::new(env!("CARGO_BIN_EXE_ents")))
    }

    fn of(command: &mut Command) -> Client {
        let command = command.args(["lsp", "--stdio", "--clientProcessId=1"]);
        let mut server = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let out = BufReader::new(server.stdout.take().unwrap());
        Client { server, out }
    }

    fn open(folder: &Path) -> Client {
        let mut client = Client::start();
        let folders = json!([{ "uri": uri(folder), "name": "a" }]);
        client.send(json!({ "id": 0, "method": "initialize", "params": { "capabilities": {}, "workspaceFolders": folders } }));
        assert_eq!(client.next()["result"]["serverInfo"]["name"], "encantis");
        client
    }

    fn write(&mut self, bytes: &[u8]) {
        self.server.stdin.as_mut().unwrap().write_all(bytes).unwrap();
    }

    fn send(&mut self, mut message: Value) {
        message["jsonrpc"] = json!("2.0");
        let body = message.to_string();
        let headers = format!("Content-Length: {}\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n", body.len());
        self.write((headers + &body).as_bytes());
    }

    fn next(&mut self) -> Value {
        let mut length = 0;
        loop {
            let mut line = String::new();
            self.out.read_line(&mut line).unwrap();
            match line.trim_end().strip_prefix("Content-Length: ") {
                Some(said) => length = said.parse().unwrap(),
                None => break,
            }
        }
        let mut body = vec![0; length];
        self.out.read_exact(&mut body).unwrap();
        serde_json::from_slice(&body).unwrap()
    }

    /// The status the server ends with, when it is told no more
    fn ends(mut self) -> i32 {
        drop(self.server.stdin.take());
        self.server.wait().unwrap().code().unwrap()
    }
}

fn uri(path: &Path) -> String {
    let path = path.to_str().unwrap().replace('\\', "/");
    format!("file://{}{path}", if path.starts_with('/') { "" } else { "/" })
}

/// A directory of this test's own with these files, each `func` one of its
/// name.
fn workspace(name: &str, files: &[&str]) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("lsp-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    for file in files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, format!("func {}() {{}}\n", path.file_stem().unwrap().to_str().unwrap())).unwrap();
    }
    dir
}

/// The functions of the workspace, as a search of it finds them.
fn found(folder: &Path) -> Vec<String> {
    let mut client = Client::open(folder);
    client.send(json!({ "id": 1, "method": "workspace/symbol", "params": { "query": "" } }));
    let answer = client.next();
    let mut names: Vec<String> = answer["result"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap().to_string()).collect();
    names.sort();
    names
}

fn git(dir: &Path, args: &[&str]) {
    let own = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "-c", "protocol.file.allow=always"];
    let ran = Command::new("git").arg("-C").arg(dir).args(own).args(args).output().unwrap();
    assert!(ran.status.success(), "{args:?}: {}", String::from_utf8_lossy(&ran.stderr));
}

#[test]
fn a_document_is_checked_as_it_changes_and_the_end_is_said() {
    let dir = workspace("session", &["other.ents"]);
    let mut client = Client::open(&dir);
    let document =
        json!({ "uri": uri(&dir.join("main.ents")), "languageId": "encantis", "version": 1, "text": "export func f() -> u32 => é" });
    client.send(json!({ "method": "initialized", "params": {} }));
    client.send(json!({ "method": "textDocument/didOpen", "params": { "textDocument": document } }));
    let said = client.next();
    assert_eq!((&said["params"]["version"], said["params"]["diagnostics"].as_array().unwrap().len()), (&json!(1), 1));
    let range = json!({ "start": { "line": 0, "character": 26 }, "end": { "line": 0, "character": 27 } });
    let document = json!({ "uri": document["uri"], "version": 2 });
    let changes = json!([{ "range": range, "text": "1" }]);
    client.send(json!({ "method": "textDocument/didChange", "params": { "textDocument": document, "contentChanges": changes } }));
    assert_eq!(client.next()["params"], json!({ "uri": document["uri"], "diagnostics": [], "version": 2 }));
    // The text on disk is asked for, and that of the open document is not
    client.send(json!({ "id": "a", "method": "workspace/symbol", "params": { "query": "" } }));
    let found = client.next();
    let names: Vec<&Value> = found["result"].as_array().unwrap().iter().map(|symbol| &symbol["name"]).collect();
    assert_eq!((&found["id"], names), (&json!("a"), vec![&json!("f"), &json!("other")]));
    client.send(json!({ "id": 3, "method": "shutdown" }));
    assert_eq!(client.next(), json!({ "jsonrpc": "2.0", "id": 3, "result": null }));
    client.send(json!({ "method": "exit" }));
    assert_eq!(client.server.wait().unwrap().code(), Some(0));
}

#[test]
fn a_client_that_is_gone_ends_the_server() {
    assert_eq!(Client::start().ends(), 1);
    assert_eq!(Client::open(&workspace("gone", &[])).ends(), 1);
    // In the middle of a message, and one that doesn't say how long it is
    for bytes in ["Content-Length: 100\r\n\r\n{}", "Content-Type: x\r\n\r\n{}", "\r\n"] {
        let mut client = Client::start();
        client.write(bytes.as_bytes());
        assert_eq!(client.ends(), 1, "{bytes:?}");
    }
    let mut client = Client::start();
    client.send(json!({ "method": "exit" }));
    assert_eq!(client.server.wait().unwrap().code(), Some(1));
}

/// A program that is right and takes seconds: each call asks for 511 instances
/// of its own, as each function asks for two of the next.
fn slow() -> String {
    let mut source = String::new();
    for level in 0..8 {
        let next = level + 1;
        source += &format!("func f{level}(comptime T: type, x: T) -> u32 => f{next}((x, 1:u8)) + f{next}((x, 1:u16))\n");
    }
    source += "func f8(comptime T: type, x: T) -> u32 => 1\n";
    for call in 1..190 {
        source += &format!("export func ask{call}() -> u32 => f0([{}])\n", vec!["1:u32"; call].join(", "));
    }
    source
}

/// The process ends in the middle of a check that takes too long, and says so.
#[test]
fn what_takes_too_long_ends_the_server() {
    let document = json!({ "uri": "file:///slow.ents", "languageId": "encantis", "version": 1, "text": slow() });
    let open = json!({ "method": "textDocument/didOpen", "params": { "textDocument": document } });
    let ended = |mut client: Client| {
        let mut said = String::new();
        client.server.stderr.take().unwrap().read_to_string(&mut said).unwrap();
        assert_eq!(client.server.wait().unwrap().code(), Some(1));
        said
    };
    let started = |command: &mut Command| {
        let mut client = Client::of(command.stderr(Stdio::piped()));
        client.send(json!({ "id": 0, "method": "initialize", "params": { "capabilities": {} } }));
        client.next();
        client.send(open.clone());
        client
    };
    let ents = || Command::new(env!("CARGO_BIN_EXE_ents"));
    let client = started(ents().env("ENTS_LSP_LONGEST_MS", "1000"));
    assert_eq!(ended(client), "ents lsp ends: after 1s there is no end of the check of file:///slow.ents\n");
    // The client asks something that needs the check, and is gone. (Where the
    // question comes a moment later, the check has begun without it.)
    let mut client = started(&mut ents());
    let place = json!({ "textDocument": { "uri": "file:///slow.ents" }, "position": { "line": 0, "character": 5 } });
    client.send(json!({ "id": 1, "method": "textDocument/hover", "params": place }));
    drop(client.server.stdin.take());
    let said = ended(client);
    let at = said.strip_prefix("ents lsp ends: the client is gone, and after 2s there is no end of the ").unwrap_or_default();
    let asked = at.starts_with("message {") && at.contains("textDocument/hover");
    assert!(asked || at == "check of file:///slow.ents\n", "{said}");
}

/// An empty line before a message, and a header that is no text, are passed.
#[test]
fn what_stands_before_a_message_is_passed() {
    for bytes in [&b"\r\n"[..], b"X-Name: \xff\r\n"] {
        let mut client = Client::start();
        client.write(bytes);
        client.send(json!({ "id": 1, "method": "initialize", "params": { "capabilities": {} } }));
        assert_eq!(client.next()["id"], 1, "{bytes:?}");
    }
}

#[test]
fn the_files_of_a_workspace() {
    let files = ["a.ents", "sub/b.ents", ".hidden/h.ents", "node_modules/m.ents", "out/o.ents", "out/deep/p.ents", "gone.ents"];
    let dir = workspace("files", &files);
    std::fs::write(dir.join("notes.txt"), "func n() {}").unwrap();
    std::fs::write(dir.join("sub/\u{fc} x#1.ents"), "func u() {}").unwrap();
    std::fs::write(dir.join(".gitignore"), "out/\na.ents\n").unwrap();
    assert_eq!(found(&dir), ["a", "b", "gone", "o", "p", "u"]);

    // In a repository, those git has or would add
    git(&dir, &["init", "-q"]);
    git(&dir, &["add", "-f", "a.ents", "gone.ents", ".hidden/h.ents"]);
    std::fs::remove_file(dir.join("gone.ents")).unwrap();
    assert_eq!(found(&dir), ["a", "b", "u"]);
    assert_eq!(found(&dir.join("sub")), ["b", "u"]);
    // (a folder git ignores is looked in where it is asked for)
    assert_eq!(found(&dir.join("out")), ["o", "p"]);
}

#[test]
fn a_repository_in_a_folder_lists_its_own() {
    let files = ["one/a.ents", "one/out/b.ents", "one/clone/c.ents", "one/clone/out/d.ents", "two/e.ents"];
    let dir = workspace("repositories", &files);
    for name in ["one/clone", "two", "one"] {
        let at = dir.join(name);
        std::fs::write(at.join(".gitignore"), "out/\n").unwrap();
        git(&at, &["init", "-q"]);
        if name != "one" {
            git(&at, &["add", "."]);
            git(&at, &["commit", "-qm", "all"]);
        }
    }
    git(&dir.join("one"), &["submodule", "--quiet", "add", dir.join("two").to_str().unwrap(), "vendor/two"]);
    assert_eq!(found(&dir.join("one")), ["a", "c", "e"]);
    assert_eq!(found(&dir.join("one/vendor")), ["e"]);
    assert_eq!(found(&dir), ["a", "c", "e", "e"]);
}
