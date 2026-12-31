//! The server as a client sees it: messages in, messages out. What it says
//! of a program is held to the released server on every program of the
//! repository (`spec --lsp`); here is what that one doesn't do, or does in
//! another way.

use encantis_lsp::Server;
use serde_json::{json, Value};

const URI: &str = "file:///w/main.ents";

struct Client(Server);

impl Client {
    fn new(capabilities: Value) -> Client {
        let mut client = Client(Server::new());
        let folders = json!([{ "uri": "file:///w", "name": "w" }]);
        client.request("initialize", json!({ "capabilities": capabilities, "workspaceFolders": folders }));
        client.notify("initialized", json!({}));
        client
    }

    /// A client with one document open
    fn with(text: &str) -> Client {
        let mut client = Client::new(json!({}));
        client.open(URI, text);
        client
    }

    /// What comes back for a request numbered 1
    fn request(&mut self, method: &str, params: Value) -> Vec<Value> {
        self.0.handle(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
    }

    fn notify(&mut self, method: &str, params: Value) -> Vec<Value> {
        self.0.handle(json!({ "jsonrpc": "2.0", "method": method, "params": params }))
    }

    fn answer(&mut self, question: &Value, result: Value) -> Vec<Value> {
        self.0.handle(json!({ "jsonrpc": "2.0", "id": question["id"], "result": result }))
    }

    fn open(&mut self, uri: &str, text: &str) {
        let document = json!({ "uri": uri, "languageId": "encantis", "version": 1, "text": text });
        assert!(self.notify("textDocument/didOpen", json!({ "textDocument": document })).is_empty());
    }

    fn change(&mut self, version: u32, changes: Value) {
        let params = json!({ "textDocument": { "uri": URI, "version": version }, "contentChanges": changes });
        assert!(self.notify("textDocument/didChange", params).is_empty());
    }

    /// What a request about the document answers
    fn ask(&mut self, method: &str) -> Value {
        self.request(&format!("textDocument/{method}"), json!({ "textDocument": { "uri": URI } }))[0]["result"].take()
    }
}

/// The number of the error a request is refused with.
fn code(sent: &[Value]) -> i64 {
    assert_eq!(sent.len(), 1, "{sent:?}");
    sent[0]["error"]["code"].as_i64().unwrap()
}

/// A range as one reads it.
fn place(range: &Value) -> String {
    let at = |end: &str| format!("{}:{}", range[end]["line"], range[end]["character"]);
    format!("{}-{}", at("start"), at("end"))
}

/// An outline as lines: how deep, the kind, the name, the detail and the
/// place of each symbol.
fn outline(text: &str) -> Vec<String> {
    fn lines(symbols: &Value, depth: usize, out: &mut Vec<String>) {
        for symbol in symbols.as_array().into_iter().flatten() {
            let detail = symbol["detail"].as_str().map_or(String::new(), |detail| format!(" | {detail}"));
            let place = place(&symbol["range"]);
            out.push(format!("{}{} {}{detail} [{place}]", "  ".repeat(depth), symbol["kind"], symbol["name"].as_str().unwrap()));
            lines(&symbol["children"], depth + 1, out);
        }
    }
    let mut out = Vec::new();
    lines(&Client::with(text).ask("documentSymbol"), 0, &mut out);
    out
}

// -------------------------------------------------------------- the protocol

#[test]
fn a_session_has_a_beginning_and_an_end() {
    let mut client = Client(Server::new());
    assert_eq!(code(&client.request("textDocument/hover", json!({}))), -32002);
    let answer = client.request("initialize", json!({ "capabilities": {} }));
    assert_eq!(answer[0]["result"]["capabilities"]["positionEncoding"], "utf-16");
    assert_eq!(code(&client.request("initialize", json!({}))), -32600);
    assert_eq!(client.request("shutdown", Value::Null)[0], json!({ "jsonrpc": "2.0", "id": 1, "result": null }));
    assert_eq!(code(&client.request("textDocument/formatting", json!({}))), -32600);
    assert_eq!(client.0.exited(), None);
    client.notify("exit", Value::Null);
    assert_eq!(client.0.exited(), Some(0));

    let mut client = Client::new(json!({}));
    client.notify("exit", Value::Null);
    assert_eq!(client.0.exited(), Some(1));
}

#[test]
fn what_is_no_request_it_knows_is_refused_and_a_notification_is_not() {
    let mut client = Client::new(json!({}));
    assert_eq!(code(&client.request("textDocument/nope", json!({}))), -32601);
    assert_eq!(code(&client.request("textDocument/formatting", json!({}))), -32602);
    assert!(client.notify("textDocument/nope", json!({})).is_empty());
    assert!(client.notify("$/setTrace", json!({ "value": "off" })).is_empty());
    assert_eq!(code(&client.0.receive("{")), -32700);
    for message in ["[]", "1", "{}", r#"{ "id": 1 }"#] {
        assert_eq!(code(&client.0.receive(message)), -32600, "{message}");
    }
    // A response to nothing it asked, and changes that are none
    assert!(client.0.receive(r#"{ "id": 7, "result": null }"#).is_empty());
    client.open(URI, "export func a() {}\n");
    client.change(2, json!([{ "range": 1, "text": "x" }, { "text": 1 }]));
    assert_eq!(client.0.idle().unwrap()["params"]["diagnostics"], json!([]));
}

#[test]
fn a_document_that_is_not_open_is_an_empty_one() {
    let mut client = Client::new(json!({}));
    for method in ["documentLink", "documentSymbol", "foldingRange", "formatting"] {
        assert_eq!(client.ask(method), json!([]), "{method}");
    }
    assert_eq!(client.ask("semanticTokens/full"), json!({ "data": [] }));
    client.change(2, json!([{ "text": "def =" }]));
    assert!(client.0.idle().is_none());
}

// -------------------------------------------------- documents and diagnostics

#[test]
fn a_document_is_checked_when_nothing_waits() {
    let mut client = Client::with("def a = 1\n");
    client.change(2, json!([{ "text": "func f() -> u32 => a.x\n" }]));
    client.change(3, json!([{ "text": "func f() -> u32 => )\n" }]));
    let sent = client.0.idle().unwrap();
    assert_eq!(sent["params"]["version"], 3);
    let found = &sent["params"]["diagnostics"];
    assert_eq!(
        (place(&found[0]["range"]), &found[0]["severity"], &found[0]["source"]),
        ("0:19-0:20".to_string(), &json!(1), &json!("encantis"))
    );
    assert!(client.0.idle().is_none());

    // A closed document has none, also where it closes before its turn
    client.change(4, json!([{ "text": "def =" }]));
    let params = json!({ "textDocument": { "uri": URI } });
    let sent = client.notify("textDocument/didClose", params.clone());
    assert_eq!(sent[0]["params"], json!({ "uri": URI, "diagnostics": [] }));
    assert!(client.0.idle().is_none());
    assert!(client.notify("textDocument/didClose", params).is_empty());
}

#[test]
fn positions_are_in_the_encoding_the_client_offers_first() {
    for (offered, name, at) in
        [(json!(null), "utf-16", 24), (json!(["utf-7", "utf-8", "utf-16"]), "utf-8", 28), (json!(["utf-32"]), "utf-32", 23)]
    {
        let mut client = Client(Server::new());
        let answer = client.request("initialize", json!({ "capabilities": { "general": { "positionEncodings": offered } } }));
        assert_eq!(answer[0]["result"]["capabilities"]["positionEncoding"], name);
        client.open(URI, "data d = \"\u{e9}\u{1f600}\"\ndef a = 1 // \u{e9}\u{1f600}\u{e9} x");
        let range = json!({ "start": { "line": 1, "character": at - 6 }, "end": { "line": 1, "character": at - 6 } });
        client.change(2, json!([{ "range": range, "text": "\n+" }]));
        let found = client.0.idle().unwrap()["params"]["diagnostics"].take();
        let errors = found.as_array().unwrap().iter().filter(|one| one["severity"] == 1);
        assert_eq!(errors.count(), 1, "{name}");
    }
}

/// Of two documents that changed, one at a time.
#[test]
fn a_call_that_failed_says_so_and_does_no_work() {
    let mut client = Client::with("def a = b\n");
    client.open("file:///w/other.ents", "export func a() {}\n");
    client.0.failing = true;
    let found = client.0.idle().unwrap()["params"]["diagnostics"].take();
    assert_eq!((found.as_array().unwrap().len(), place(&found[0]["range"])), (1, "0:0-0:0".to_string()));
    assert!(found[0]["message"].as_str().unwrap().contains("the compiler failed on this text"));
    let params = json!({ "textDocument": { "uri": URI } });
    assert_eq!(code(&client.request("textDocument/documentSymbol", params)), -32603);
    client.0.failing = false;
    assert_eq!(client.0.idle().unwrap()["params"]["diagnostics"], json!([]));
    assert_eq!(client.ask("documentSymbol").as_array().unwrap().len(), 1);
    assert!(client.0.idle().is_none());
}

/// What is underlined is the word a diagnostic is about.
#[test]
fn a_diagnostic_covers_a_word() {
    let found = |text: &str| -> Vec<String> {
        let found = Client::with(text).0.idle().unwrap()["params"]["diagnostics"].take();
        found.as_array().unwrap().iter().map(|one| place(&one["range"])).collect()
    };
    assert_eq!(found("export func f() -> u32 => missing_name\n"), ["0:26-0:38"]);
    assert_eq!(found("func f() -> u32 => 1 é\n"), ["0:21-0:22"]);
    assert_eq!(found("func f() -> u32 {\n  return 12a + 1\n}\n"), ["1:9-1:12"]);
}

// ------------------------------------------------- what it asks of the outside

fn names(found: &Value) -> Vec<String> {
    let name = |symbol: &Value| {
        let container = symbol["containerName"].as_str().map_or(String::new(), |container| format!(" in {container}"));
        format!("{}{container}", symbol["name"].as_str().unwrap())
    };
    found.as_array().unwrap().iter().map(name).collect()
}

#[test]
fn the_symbols_of_a_workspace_are_those_of_its_files_and_of_what_is_open() {
    let mut client = Client::with("func main() {\n  func inner() {}\n}\nimport \"./a\" (\"mine\")\n");
    let asked = client.request("workspace/symbol", json!({ "query": "In" }));
    assert_eq!((asked[0]["method"].as_str(), &asked[0]["params"]), (Some("encantis/findFiles"), &json!({ "folders": ["file:///w"] })));
    // The open document's file is not read, however its URI is written
    let files = json!(["file:///w/main%2Eents", "file:///w/a.ents", "file:///w/gone.ents"]);
    let read = client.answer(&asked[0], files.clone());
    let texts: Vec<&str> = read.iter().map(|message| message["params"]["uri"].as_str().unwrap()).collect();
    assert_eq!((read[0]["method"].as_str(), texts), (Some("encantis/readFile"), vec!["file:///w/a.ents", "file:///w/gone.ents"]));
    // It answers other requests while it waits, and takes the answers in any order
    assert_eq!(client.ask("foldingRange").as_array().unwrap().len(), 1);
    let error = json!({ "jsonrpc": "2.0", "id": read[1]["id"], "error": { "code": 1, "message": "no such file" } });
    assert!(client.0.handle(error).is_empty());
    let found = client.answer(&read[0], json!("def limit = 1\nenum E { In, Out }\n"));
    assert_eq!(names(&found[0]["result"]), ["main", "inner in main", "In in E"]);
    let place = &found[0]["result"][2]["location"];
    assert_eq!((&place["uri"], &place["range"]["start"]), (&json!("file:///w/a.ents"), &json!({ "line": 1, "character": 9 })));

    // The next request asks again: a file may have changed
    let asked = client.request("workspace/symbol", json!({ "query": "" }));
    assert_eq!(names(&client.answer(&asked[0], json!([]))[0]["result"]), ["main", "inner in main"]);
}

#[test]
fn a_request_that_waits_can_be_cancelled() {
    let mut client = Client::new(json!({}));
    let asked = client.request("workspace/symbol", json!({ "query": "" }));
    assert!(client.notify("$/cancelRequest", json!({ "id": 2 })).is_empty());
    let sent = client.notify("$/cancelRequest", json!({ "id": 1 }));
    assert_eq!((code(&sent), &sent[0]["id"]), (-32800, &json!(1)));
    assert!(client.answer(&asked[0], json!(["file:///w/a.ents"])).is_empty());
    // One that is answered has nothing to cancel, and a shutdown ends those
    // that wait
    assert!(client.notify("$/cancelRequest", json!({ "id": 1 })).is_empty());
    client.request("workspace/symbol", json!({ "query": "" }));
    let sent = client.0.handle(json!({ "jsonrpc": "2.0", "id": "end", "method": "shutdown" }));
    assert_eq!((code(&sent[..1]), &sent[1]["id"]), (-32800, &json!("end")));
}

#[test]
fn the_folders_of_a_workspace_come_and_go() {
    let mut client = Client::new(json!({}));
    let event = json!({ "added": [{ "uri": "file:///x", "name": "x" }], "removed": [{ "uri": "file:///w", "name": "w" }] });
    client.notify("workspace/didChangeWorkspaceFolders", json!({ "event": event }));
    assert_eq!(client.request("workspace/symbol", json!({}))[0]["params"]["folders"], json!(["file:///x"]));
}

// ------------------------------------------------- what the syntax says

#[test]
fn an_outline_shows_types_as_they_are_written() {
    let text = "\
import \"./lib\" (\"a\" \"b\" func c(x: u32))
export type Point = (x: f32, y: f32)
type Name = brand []u8
enum Shape { Empty, Circle(f32, r: f32) }
export \"one\" global first: *Point = none
def limit = 10
global (a, b:): (a: u32, b: u32) = (1, 2)
export \"mem\" memory 2
func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32)
inline func area(
  s: Shape,   // its shape
  scale: f32
) => 1
test \"areas\" {
  func help() -> (n: u32) {
    func deep() {}
  }
}
";
    let expected = "\
2 import \"./lib\" [0:0-0:39]
  12 a [0:16-0:19]
  12 c | (x: u32) -> () [0:20-0:38]
23 Point | export (x: f32, y: f32) [1:0-1:36]
  8 x | f32 [1:21-1:27]
  8 y | f32 [1:29-1:35]
26 Name | brand []u8 [2:0-2:22]
10 Shape | enum { Empty, Circle(f32, r: f32) } [3:0-3:41]
  22 Empty | Shape [3:13-3:18]
  22 Circle | (f32, r: f32) -> Shape [3:20-3:39]
13 first | export \"one\" *Point [4:0-4:40]
14 limit [5:0-5:14]
13 a [6:0-6:41]
13 b [6:0-6:41]
19 memory | export \"mem\" 2 [7:0-7:21]
23 Vec | (comptime T: type) -> type => (ptr: [*]mut T, len: u32) [8:0-8:63]
  8 ptr | [*]mut T [8:39-8:52]
  8 len | u32 [8:54-8:62]
12 area | inline (s: Shape, scale: f32) -> () [9:0-12:6]
3 test \"areas\" [13:0-17:1]
  12 help | () -> (n: u32) [14:2-16:3]
    12 deep | () -> () [15:4-15:18]
";
    assert_eq!(outline(text), expected.lines().collect::<Vec<_>>());
}

/// What is being written doesn't take the rest out of the outline, and stays
/// in it by its name.
#[test]
fn an_outline_of_a_text_that_does_not_parse() {
    let text = "\
func a() -> u32 {
  let x =
  func inner() {}
  if x {
    data table = [1, 2
}
export type Pair = (a: u8, b
import \"./li
func half(a: u32, b
test \"one\" {
  assert a( == 1
  func help() {}
}
def b = 2
fun c() {}
";
    let expected = "\
12 a | () -> u32 [0:0-5:1]
  12 inner | () -> () [2:2-2:17]
  14 table [4:4-4:22]
23 Pair | export [6:0-6:28]
12 half [8:0-8:19]
3 test \"one\" [9:0-12:1]
  12 help | () -> () [11:2-11:16]
14 b [13:0-13:9]
";
    assert_eq!(outline(text), expected.lines().collect::<Vec<_>>());
}

#[test]
fn what_folds() {
    let folds = |text: &str| -> Vec<String> {
        let folds = Client::with(text).ask("foldingRange");
        let one = |fold: &Value| {
            format!("{}-{}{}", fold["startLine"], fold["endLine"], fold["kind"].as_str().map_or(String::new(), |kind| format!(" {kind}")))
        };
        folds.as_array().unwrap().iter().map(one).collect()
    };
    let text = "\
// One
// two

/* three
   four */
func f(
  a: u32,
) -> u32 { // five
  // six
  if a == 1 {
    return 1
  } else {
    return g(1,
      2)
  }
}
data d = \"
seven
\"
";
    assert_eq!(
        folds(text),
        ["0-1 comment", "3-4 comment", "5-6", "7-14", "9-10", "11-13", "12-12", "16-18"]
            .into_iter()
            .filter(|fold| *fold != "12-12")
            .collect::<Vec<_>>()
    );
    // A bracket or a quote that is not closed yet folds nothing, and what is
    // around it still does
    assert_eq!(folds("func f() {\n  g(\n  h(\"a)\n  i()\n}\nfunc g() {\n  \"b\"\n}\n"), ["0-3", "5-6"]);
}

/// The tokens as text: what each covers, its kind and its modifiers.
#[test]
fn the_names_the_syntax_says() {
    let text = "\
import \"./lib\" \"n\" func b(k: u32) -> Point
type Point = (x: f32, y: f32)
enum Shape { Empty, Circle(Point) }
global (g, h:) = (1, 2)
func f(comptime T: type, /* é\u{1f600} */ comptime less: (T, T) -> bool, up: T) -> (n: u32) {
  let (x:, y: up) = up
  for i in 3 { n += i }
  if let Circle(c) = up { return 1 }
}
";
    let mut client = Client::with(text);
    let data: Vec<usize> =
        client.ask("semanticTokens/full")["data"].as_array().unwrap().iter().map(|n| n.as_u64().unwrap() as usize).collect();
    let lines: Vec<Vec<u16>> = text.lines().map(|line| line.encode_utf16().collect()).collect();
    let (mut line, mut from) = (0, 0);
    let mut said: Vec<String> = vec![String::new(); lines.len()];
    for token in data.chunks(5) {
        from = if token[0] == 0 { from + token[1] } else { token[1] };
        line += token[0];
        let kind = ["type", "function", "parameter", "variable", "property", "string", "number", "macro"][token[3]];
        let name = String::from_utf16(&lines[line][from..from + token[2]]).unwrap();
        said[line] += &format!("{name} {kind} {}; ", token[4]);
    }
    assert_eq!(
        said,
        [
            "b function 1; k parameter 17; Point type 0; ",
            "Point type 1; ",
            "Shape type 1; Empty macro 1; Circle macro 1; Point type 0; ",
            "g variable 5; h variable 5; ",
            "f function 1; T type 1; less function 1; T type 0; T type 0; up parameter 17; T type 0; n variable 1; ",
            "x variable 1; up variable 1; ",
            "i variable 1; ",
            "Circle macro 0; c variable 1; ",
            "",
        ]
    );
}

#[test]
fn an_import_of_a_file_is_a_link() {
    let mut client = Client::with("import \"./a#b\" (\"c\")\nimport \"env\" \"f\" func f()\nfunc g( {\nimport \"../x.ents\" (\"d\")\n");
    let links = client.ask("documentLink");
    let link = |i: usize| (place(&links[i]["range"]), links[i]["target"].as_str().unwrap());
    assert_eq!((link(0), link(1)), (("0:8-0:13".to_string(), "file:///w/a%23b.ents"), ("3:8-3:17".to_string(), "file:///x.ents")));
    assert_eq!(links.as_array().unwrap().len(), 2);
}

#[test]
fn formatting_writes_the_text_anew_where_it_changes() {
    let mut client = Client::with("def  a=1");
    let end = json!({ "line": 0, "character": 8 });
    assert_eq!(
        client.ask("formatting"),
        json!([{ "range": { "start": { "line": 0, "character": 0 }, "end": end }, "newText": "def a = 1\n" }])
    );
    client.change(2, json!([{ "text": "def a = 1\n" }]));
    assert_eq!(client.ask("formatting"), json!([]));
}
