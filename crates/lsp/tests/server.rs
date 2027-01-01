//! The server as a client sees it: messages in, messages out. What it says
//! of a program is held to the released server on every program of the
//! repository (`spec --lsp`); here is what that one doesn't do, or does in
//! another way.

use encantis_lsp::{Server, FIND_FILES};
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
    // A name that nothing uses is greyed. Of two functions of a name that is
    // the first, and the second is refused
    let found = Client::with("func f() { }\nfunc f() { }\n").0.idle().unwrap()["params"]["diagnostics"].take();
    let tags: Vec<_> = found.as_array().unwrap().iter().map(|one| (place(&one["range"]), one["tags"].clone())).collect();
    assert_eq!(tags, [("1:0-1:4".to_string(), Value::Null), ("0:0-0:4".to_string(), json!([1]))]);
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
    let found = client.answer(&read[0], file(&("file:///w/a.ents", "def limit = 1\nenum E { In, Out }\n")));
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

/// A rename that waits is of the text it was asked about, and its place is
/// another name's in the next one. What is asked of the workspace is asked of
/// the texts as they are.
#[test]
fn a_request_that_waits_ends_with_its_text() {
    let mut client = Client::with("type P = (x: u32, y: u32)\n");
    let symbols = client.request("workspace/symbol", json!({ "query": "" }));
    let position = json!({ "line": 0, "character": 10 });
    let params = json!({ "textDocument": { "uri": URI }, "position": position, "newName": "k" });
    let rename = client.request("textDocument/rename", params);
    assert_eq!(rename[0]["method"], "encantis/findFiles");
    let at = json!({ "line": 0, "character": 10 });
    let change = json!([{ "range": { "start": at, "end": at }, "text": "w: u32, " }]);
    let params = json!({ "textDocument": { "uri": URI, "version": 2 }, "contentChanges": change });
    assert_eq!(code(&client.notify("textDocument/didChange", params)), -32801);
    assert!(client.answer(&rename[0], json!([])).is_empty());
    assert_eq!(names(&client.answer(&symbols[0], json!([]))[0]["result"]), ["P", "w in P", "x in P", "y in P"]);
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
14 limit | 10 [5:0-5:14]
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
14 b | 2 [13:0-13:9]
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

// The questions about a name. `spec --ask` compares the answers with the
// released server's.

/// What is answered about the place in a text that is marked with a `$`, or
/// why nothing is.
fn asked(text: &str, method: &str, more: Value) -> Result<Value, String> {
    asked_beside(&[], text, method, more)
}

/// The same, in a workspace that has other files too.
fn asked_beside(files: &[(&str, &str)], text: &str, method: &str, more: Value) -> Result<Value, String> {
    let at = text.find('$').expect("a place");
    let mut client = Client::with(&text.replacen('$', "", 1));
    let line = text[..at].rsplit('\n').next().unwrap();
    let line = json!({ "line": text[..at].matches('\n').count(), "character": line.chars().count() });
    let mut params = json!({ "textDocument": { "uri": URI }, "position": line });
    params.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
    let mut said = client.request(&format!("textDocument/{method}"), params);
    while said[0]["method"].is_string() {
        let read = |question: &Value| files.iter().find(|(uri, _)| question["params"]["uri"] == *uri).map(file);
        let list: Vec<&str> = files.iter().map(|(uri, _)| *uri).filter(|uri| uri.starts_with("file:///w/")).collect();
        let answer = |question: &Value| if question["method"] == FIND_FILES { json!(list) } else { read(question).into() };
        said = said.iter().flat_map(|question| client.answer(question, answer(question))).collect();
    }
    match said[0]["error"]["message"].as_str() {
        Some(why) => Err(why.to_string()),
        None => Ok(said[0]["result"].take()),
    }
}

/// A file as it is read for the server.
fn file((uri, text): &(&str, &str)) -> Value {
    json!({ "uri": uri, "text": text })
}

/// The places of a list of ranges, each with what is written there.
fn places(found: &Value) -> Vec<String> {
    let written =
        |one: &Value| ["newText", "kind"].iter().find(|key| !one[**key].is_null()).map_or(String::new(), |key| format!(" {}", one[*key]));
    found.as_array().into_iter().flatten().map(|one| place(&one["range"]) + &written(one)).collect()
}

/// The edits of a rename at the `$` of a text.
fn renamed(text: &str, new: &str) -> Result<Vec<String>, String> {
    asked(text, "rename", json!({ "newName": new })).map(|edit| places(&edit["changes"][URI]))
}

/// The same in a workspace that has other files, or why there are none.
fn renamed_beside(files: &[(&str, &str)], text: &str, new: &str) -> Result<Vec<String>, String> {
    asked_beside(files, text, "rename", json!({ "newName": new })).map(|edit| places(&edit["changes"][URI]))
}

fn hover(text: &str) -> String {
    let said = asked(text, "hover", json!({})).unwrap();
    said["contents"]["value"]
        .as_str()
        .unwrap_or_default()
        .trim_start_matches("```encantis\n")
        .replacen("\n```", "", 1)
        .replace("\n\n", " / ")
}

#[test]
fn a_name_is_followed_where_the_text_does_not_parse() {
    let text = "func a(n: u32) -> u32 {\n  let m = $n + 1\n  let = \n  return m\n}\n";
    let found = asked(text, "definition", json!({})).unwrap();
    assert_eq!((found["uri"].as_str(), place(&found["range"])), (Some(URI), "0:7-0:8".to_string()));
    let all = json!({ "context": { "includeDeclaration": true } });
    assert_eq!(places(&asked(text, "references", all).unwrap()), ["0:7-0:8", "1:10-1:11"]);
    assert_eq!(places(&asked(text, "references", json!({})).unwrap()), ["1:10-1:11"]);
    // Where the name stands in the lines that are lost, not all of its
    // places are known
    let text = "func a(n: u32) -> u32 {\n  let m = $n + 1\n  let = n.\n  return m\n}\n";
    assert_eq!(asked(text, "references", json!({})), Ok(Value::Null));
    let why = "'n' is also written at 3:9, and what it is there is not known: Expected \"(\", \"_\", or a name";
    assert_eq!(renamed(text, "k"), Err(why.to_string()));
    // (the word that starts a test is no name, and a pattern's field is none
    // that it declares)
    let text = "func pick($test: u32) -> u32 => test\ntest \"a\" { assert pick(1) == 1 }\n";
    assert_eq!(renamed(text, "k").unwrap(), ["0:10-0:14 \"k\"", "0:31-0:35 \"k\""]);
    let text = "type P = (x: u32, y: u32)\nfunc f(p: P) -> u32 {\n  let (x: a, y: b) = p\n  return a + b + p.$y\n}\n";
    assert_eq!(renamed(text, "z").unwrap(), ["0:18-0:19 \"z\"", "2:13-2:14 \"z\"", "3:19-3:20 \"z\""]);
    // Nor are they behind a quote or a comment that is open, whose end is not
    // written yet
    for open in ["text: \"abc", "c: 'a", "/* c: bool", "c: u8 = \"a\"b\""] {
        let text = format!("data $table = [1:u32, 2]\nfunc f(i: u32#2, {open}) -> u32 {{\n  return table[i]\n}}\n/* */\n");
        assert!(renamed(&text, "k").unwrap_err().starts_with("'table' is also written at 3:10, and what"), "{open}");
    }
    let text = "func $add(a: u32) -> u32 => a\nfunc f() {\n  let s = \"half of it\n}\nfunc g(x: u32) -> u32 => add(x)\n";
    assert_eq!(renamed(text, "k").unwrap(), ["0:5-0:8 \"k\"", "4:25-4:28 \"k\""]);
}

#[test]
fn a_loop_is_highlighted_with_what_goes_to_it() {
    let text = "func f() {\n  loop a {\n    loop { break a }\n    $continue\n  }\n}\n";
    let found = asked(text, "documentHighlight", json!({})).unwrap();
    assert_eq!(places(&found), ["1:2-1:6 1", "1:7-1:8 1", "4:2-4:3 1", "2:11-2:16 1", "2:17-2:18 1", "3:4-3:12 1"]);
    assert_eq!(hover(text), "next pass of `loop a` (line 2)");
    // (a loop around a function is none of the function's)
    let text = "func f() {\n  loop {\n    func g() { $break }\n    g()\n  }\n}\n";
    assert_eq!(asked(text, "documentHighlight", json!({})), Ok(Value::Null));
    // (with no label, a `do` is left, and only a loop has another pass)
    for (word, said) in [("break", "leaves `do` (line 3)"), ("continue", "next pass of `loop` (line 2)")] {
        assert_eq!(hover(&format!("func f() {{\n  loop {{\n    do {{ ${word} }}\n  }}\n}}\n")), said);
    }
    // What an assignment writes
    let text = "func f() -> u32 {\n  let $a = 1:u32\n  let b = 2:u32\n  (a, b) = (b, a)\n  return a\n}\n";
    let found = asked(text, "documentHighlight", json!({})).unwrap();
    assert_eq!(places(&found), ["1:6-1:7 3", "3:3-3:4 3", "3:15-3:16 2", "4:9-4:10 2"]);
    // (and the field that it takes is read)
    let text = "type P = ($x: u32, y: u32)\nfunc f(p: P) -> u32 {\n  let x = 1:u32\n  (x:, _) = p\n  return x\n}\n";
    let found = asked(text, "documentHighlight", json!({})).unwrap();
    assert_eq!(places(&found), ["0:10-0:11 3", "3:3-3:4 2"]);
}

#[test]
fn a_rename_leaves_the_program_as_it_was() {
    // A field and the variable of its name are written `x:` for both, and
    // one of them keeps the name
    let text = "type P = (x: u32)\nfunc f(x: u32) -> P => (x:)\nfunc g(p: P) -> u32 => p.$x\n";
    assert_eq!(renamed(text, "y").unwrap(), ["0:10-0:11 \"y\"", "1:24-1:26 \"y: x\"", "2:25-2:26 \"y\""]);
    let text = "type P = (x: u32)\nfunc f($x: u32) -> P => (x:)\n";
    assert_eq!(renamed(text, "y").unwrap(), ["1:7-1:8 \"y\"", "1:26-1:26 \" y\""]);
    let text = "type P = (x: u32)\nfunc f($x: u32) -> P => (x /* in : units */ :)\n";
    assert_eq!(renamed(text, "y").unwrap(), ["1:7-1:8 \"y\"", "1:44-1:44 \" y\""]);
    let text = "type P = ($x: u32)\nfunc f(x: u32) -> P => (x /* in : units */ :)\n";
    assert_eq!(renamed(text, "y").unwrap(), ["0:10-0:11 \"y\"", "1:24-1:44 \"y /* in : units */ : x\""]);
    // ...also where the compiler does not say what the field is: in a
    // type that it does not have yet, and of a value that is refused
    let struct_of = "type P = (x: u32, y: u32, z: u32)\n";
    let text = format!("{struct_of}func f(p: u128) -> u32 {{\n  let ($x:, y:) = p\n  return x + y\n}}\n");
    assert_eq!(renamed(&text, "k").unwrap(), ["2:9-2:9 \" k\"", "3:9-3:10 \"k\""]);
    let text = "func f(s: u32) -> u32 => if let Rect($w:, h:) = s { w + h } else { 0 }\n";
    assert_eq!(renamed(text, "h2").unwrap(), ["0:39-0:39 \" h2\"", "0:51-0:52 \"h2\""]);
    // (and there no name of a field is known to be all)
    let unsure = |text: &str| renamed(text, "k").unwrap_err().contains(", and what it is there is not known: ");
    for body in ["let (x:, y:) = nope(p)  return p.x + x", "let q = nope(x: 1)  return p.x"] {
        assert!(unsure(&format!("type P = ($x: u32, y: u32)\nfunc f(p: P) -> u32 {{ {body} }}\n")), "{body}");
    }
    // (a result is a field to who calls its function)
    assert!(unsure("func f() -> ($n: u32) {\n  n = 1\n}\nfunc g() -> u32 {\n  let a = f().n +\n  return 1\n}\n"));
    // (and the body of a generic that is refused is not looked into)
    assert!(unsure("func $help(a: u32) -> u32 => a + 1\nfunc f(comptime n: Nope, a: u32) -> u32 => a.help() + n\n"));
    // (the word of a type is the type)
    let text = "func f(a: u8) -> u32 {\n  let $u8: u32 = 1\n  return u8\n}\n";
    assert_eq!(renamed(text, "k").unwrap(), ["1:6-1:8 \"k\"", "2:9-2:11 \"k\""]);
    // A variable that has the name of a def is refused, and its uses go with
    // it, whether it is that or the def that gets another name
    let text = "def size = 7\nfunc f($size: u32) -> u32 {\n  let n = size\n  return n + size\n}\nfunc g() -> u32 => size\n";
    assert_eq!(renamed(text, "k").unwrap(), ["1:7-1:11 \"k\"", "2:10-2:14 \"k\"", "3:13-3:17 \"k\""]);
    let text = text.replacen('$', "", 1).replacen("size", "$size", 1);
    assert_eq!(renamed(&text, "k").unwrap(), ["0:4-0:8 \"k\"", "5:19-5:23 \"k\""]);
    // What is exported goes on being exported by the name it has
    assert_eq!(renamed("export func $f() {}\n", "g").unwrap(), ["0:7-0:7 \"\\\"f\\\" \"", "0:12-0:13 \"g\""]);

    let why = |text: &str, new: &str| renamed(text, new).unwrap_err();
    let text = "func f(a: u32, $b: u32) -> u32 => a - b\n";
    assert_eq!(why(text, "if"), "'if' is a keyword: choose another name");
    assert_eq!(why(text, "min"), "'min' is a builtin");
    assert_eq!(why(text, "u8"), "'u8' is a type");
    assert_eq!(why(text, "B"), "'B' is not a name: it starts with a lower case letter, followed by letters, digits and _");
    assert_eq!(why(text, "a"), "renamed to 'a', the program would not check: parameter 'a' is declared twice");
    let text = "func f(c: bool) -> u32 {\n  if c { let $a = 1:u32  return a }\n  let b = 2:u32\n  return b\n}\n";
    assert!(renamed(text, "b").is_ok());
    // (one of a generic too, which nothing in it reads)
    let text = "export func below(comptime T: ord, $like: T, limit: T) -> bool => limit < limit\n";
    let said = "renamed to 'limit', the program would not check: parameter 'limit' is declared twice";
    assert_eq!(why(text, "limit"), said);
    let app = "import \"./main\" \"below\"\nfunc f(a: u32) -> bool => below(a, a)\n";
    assert_eq!(renamed_beside(&[("file:///w/app.ents", app)], text, "limit"), Err(said.to_string()));
    // (and a variant is no name in its own enum)
    let text = "enum Shape { Dot, Row(points: *[Id]u8) }\ntype $Id = brand u32#4\nfunc f(s: *Shape) -> u32 => 1\n";
    assert_eq!(why(text, "Row"), "renamed to 'Row', the program would not check: 'Row' is already declared (first declared at 1:19)");
    let text = text.replace('$', "").replace("Dot", "$Dot");
    assert!(why(&text, "Id").starts_with("renamed to 'Id', the program would not check: 'Id' is already declared"));
    assert!(renamed("func f($a: Nope) -> u32 => a + b\n", "k").is_ok());
    // (and one that tells a place is the same where the name moves that)
    assert!(renamed("func f($c: bool) -> u32 {\n  if c { let a = 1 }\n  return a\n}\n", "chosen").is_ok());
    // The host knows a global of several values by the names of its fields
    for global in ["export global size: Size = (1, 2)", "import \"env\" \"size\" global size: Size"] {
        let text = format!("type Size = ($w: u32, h: u32)\n{global}\nfunc f() -> u32 => size.w\n");
        let said = "renamed to 'width', the global that the host knows as 'size_w' would be 'size_width'";
        assert_eq!(why(&text, "width"), said, "{global}");
    }
}

/// Another name is given where the compiler knows every place that writes the
/// old one, and where the new one can't meet another of its name.
#[test]
fn a_rename_knows_every_place_of_its_two_names() {
    // (where each is refused, or what is renamed)
    let to = |text: &str, new: &str| match renamed(text, new) {
        Ok(edits) => edits.join(", "),
        Err(why) => why.split(", and ").next().unwrap_or_default().to_string(),
    };
    // Where the program has an error or something the compiler doesn't have
    // yet, the new name is new to it
    let wide = "def size = 4:u32\nfunc g(n: u128, a: *[4]u32) -> u32 {\n  let $x = a.len\n  let y = x\n  return y\n}\n";
    for (new, place) in [("size", "1:5"), ("a", "2:17"), ("y", "4:7")] {
        assert_eq!(to(wide, new), format!("'{new}' is written here already, at {place}"));
    }
    assert_eq!(to(wide, "k"), "2:6-2:7 \"k\", 3:10-3:11 \"k\"");
    let lost = "global total: u32 = 1\nfunc f($n: u32) -> u32 {\n  let = total * 2\n  return n\n}\n";
    assert_eq!(to(lost, "total"), "'total' is written here already, at 1:8");
    assert_eq!(to("func f($a: u32) -> u32 => a + b\n", "b"), "'b' is written here already, at 1:30");
    // A result is a field to who calls the function
    let pair = "func pair(k: u32) -> ($lo: u32, hi: u32) {\n  lo = k\n  hi = 2\n}\n";
    for (written, place) in [("return p.lo", "6:12"), ("let (lo:, hi: h) = p  return lo + h", "6:8")] {
        let text = format!("{pair}func g(p: u128) -> u32 {{\n  {written}\n}}\n");
        assert_eq!(to(&text, "k"), format!("'lo' is also written at {place}"));
    }
    for (written, place) in [("if k > 2 { return (lo: k, hi: k }", "2:22"), ("let = pair(k).lo", "2:17")] {
        let text = pair.replacen("  lo = k", &format!("  {written}\n  lo = k"), 1);
        assert_eq!(to(&text, "k2"), format!("'lo' is also written at {place}"));
    }
    // A value of one struct may be given to another
    let given =
        "type R = ($a: u64, b: u32)\nfunc one(p: R -> u32 => p.b\nfunc f(w: u64) -> u32 {\n  let r = (a: w, b: 7)\n  return one(r)\n}\n";
    assert_eq!(to(given, "k"), "the 'a' at 4:12 is another field");
    // What is behind an open quote or comment may be outside of it
    let sum = "func $sum(a: u32) -> u32 => a\nfunc f() -> u32 {\n  let sum: u32 = (0\n  return 1\n}\n";
    assert_eq!(to(sum, "total"), "'sum' is also written at 3:7");
    let open = "func f($n: u32) -> u32 {\n  let a = n /* c\n  return n\n}\nfunc g() {} /* other */\n}\n";
    assert_eq!(to(open, "k"), "'n' is also written at 3:10");
    let taken = "global $g: u32 = 1\nfunc f() -> u32 => g /* c\nfunc h() -> u32 => g\n/* other */\n";
    assert_eq!(to(taken, "k"), "'g' is also written at 3:20");
    let text = "func f($h: u32) -> u32 {\n  return h *\" h\n}\n\ntest \"name\" {\n  assert \"//\".len == 2\n}\n";
    assert_eq!(to(text, "k"), "'h' is also written at 2:15");
    let link = "global $h: u32 = 2\nfunc f() -> u32 {\n  return 1 *\"\n}\n\ntest \"name\" {\n  assert \"//\".len == h\n}\n";
    assert_eq!(to(link, "k"), "'h' is also written at 7:22");
    let noted = "func f($n: u32) -> u32 => n /* n */ + none\n";
    assert_eq!(to(noted, "k"), "0:7-0:8 \"k\", 0:25-0:26 \"k\"");
    let point = "type P = (y: u32, x: u32)\nfunc f($x: u32) -> u32 {\n  let = P(y: 2, x:\n  return x\n}\n";
    assert_eq!(to(point, "k"), "'x' is also written at 3:17");
    let local = "func head(comptime T:) type, x: T) -> T => x\nfunc f(x: u8) -> u8 {\n  let $u8: u8 = 3\n  return head(u8, x) + u8\n}\n";
    assert_eq!(to(local, "k"), "'u8' is also written at 2:11");
    // (a class is no function of its name)
    let class = "func $eq(a: u32) -> bool => a == 1\nfunc same(comptime T: eq, a: T, b: T) -> bool => a == b\n";
    assert_eq!(to(class, "k"), "0:5-0:7 \"k\"");
    let bound = "func at(comptime $n: u32, a: *[n]u32, i: u32#n) -> u32 => a[i]\n";
    assert_eq!(to(bound, "k"), "0:17-0:18 \"k\", 0:30-0:31 \"k\", 0:44-0:45 \"k\"");
    let word = "func f($unreachable: u32) -> u32 => unreachable\nfunc g(n: u32) -> u32 => if n < 2 { n } else { unreachable }\n";
    assert_eq!(to(word, "k"), "0:7-0:18 \"k\", 0:35-0:46 \"k\"");
}

/// A name may be one that an imported file says what it is.
#[test]
fn a_rename_knows_the_names_of_the_files_it_imports() {
    const LEXER: (&str, &str) = (
        "file:///w/lexer.ents",
        "export enum Token { Plus, Add(n: u32), End }\nexport func next(at: u32) -> Token => if at == 0 { Plus } else { Add(at) }\n",
    );
    let main = "import \"./lexer\" (\"next\")\nenum Op { Add, Sub }\nfunc f(op: Op, at: u32) -> u32 {\n  \
                return if let Add = op { 1 } elif let Add(n) = next(at) { n } else { 3 }\n}\n";
    let to = |files: &[(&str, &str)], text: &str, place: &str, new: &str| {
        renamed_beside(files, &text.replacen(place, &format!("${place}"), 1), new).map(|edits| edits.join(", "))
    };
    assert_eq!(to(&[LEXER], main, "Add, Sub", "Sum").unwrap(), "1:10-1:13 \"Sum\", 3:16-3:19 \"Sum\"");
    // (`Plus` is a variant of `Token` alone, and a pattern finds its own)
    assert!(to(&[LEXER], main, "Add, Sub", "Plus").is_ok());
    let theirs = to(&[LEXER], main, "Add(n)", "Sum");
    assert_eq!(theirs, Err("'Add' is a name of lexer.ents: rename it there".to_string()));

    const GEO: (&str, &str) = (
        "file:///w/geo.ents",
        "export type Point = (x: u32, y: u32)\nexport def side = 4:u32\nexport global count: u32 = 0\n\
         export func area(w: u32) -> u32 => w * side\nexport func at(w: u32) -> Point => (w, w)\n",
    );
    let main = "import \"./geo\" (\"Point\" \"side\" \"count\" \"area\" \"at\")\ntype Own = (x: u32, y: u32)\n\
                func wide(p: Point) -> u32 => p.x + side\nfunc same(comptime T: int, a: T) -> T => a\n\
                func f(a: u32, o: ?*u32) -> u32 {\n  let b = a + 1\n  func inner(c: u32) -> u32 => c + count\n  \
                let own = Own(1, 2)\n  if let some = o { return some.* + side }\n  return area(b) + inner(a) + at(a).wide() + own.x + same(a)\n}\n";
    for (place, new) in [
        ("b = a", "side"),
        ("b = a", "count"),
        ("b = a", "area"),
        ("a: u32, o", "side"),
        ("some = o", "side"),
        ("inner(c", "area"),
        ("T: int", "Point"),
        ("wide(p", "x"),
        ("Own = ", "Point"),
    ] {
        assert!(to(&[GEO], main, place, new).is_err(), "{place} {new}");
        assert!(to(&[GEO], main, place, if new == "Point" { "K" } else { "k" }).is_ok(), "{place}");
    }
    assert_eq!(to(&[GEO], main, "x: u32, y: u32)\n", "side").unwrap(), "1:12-1:13 \"side\", 9:49-9:50 \"side\"");
    assert_eq!(to(&[GEO], main, "x + side", "k"), Err("'x' is a name of geo.ents: rename it there".to_string()));
    // Where a file is not there, or does not read, what is said names it
    let gone = to(&[], main, "b = a", "side").unwrap_err();
    assert_eq!(gone, "'side' is written here already, at 1:26, and whether the two would meet is not known: Module not found: /w/geo.ents");
    let broken = to(&[(GEO.0, "export func area(\n")], main, "x: u32, y: u32)\n", "k").unwrap_err();
    assert_eq!(broken, "'x' is also written at 3:33, and what it is there is not known: geo.ents does not parse");
    assert!(to(&[], main, "b = a", "k").is_ok());

    // (nor is it read where a name is only marked: a comment says nothing)
    let marked =
        asked("import \"./geo\" (\"side\")\n/* what a is */\nfunc f($a: u32) -> u32 => a + side\n", "documentHighlight", json!({}));
    assert_eq!(places(&marked.unwrap()), ["2:7-2:8 3", "2:25-2:26 2"]);

    // A file is the same by a link to it
    let text = "export type P = ($x: u32, y: u32)\n";
    let app = "import \"./link/main\" (\"P\")\nfunc f(p: P) -> u32 => p.x\n";
    let mut client = Client::with(&text.replacen('$', "", 1));
    let params = json!({ "textDocument": { "uri": URI }, "position": { "line": 0, "character": 17 }, "newName": "k" });
    let mut said = client.request("textDocument/rename", params);
    while said[0]["method"].is_string() {
        let answer = |question: &Value| match question["params"]["uri"].as_str() {
            None => json!(["file:///w/app.ents"]),
            Some("file:///w/app.ents") => file(&("file:///w/app.ents", app)),
            Some(_) => file(&(URI, "")),
        };
        said = said.iter().flat_map(|question| client.answer(question, answer(question))).collect();
    }
    let why = "renamed to 'k' in this file alone, app.ents would not check: no field 'x' on type P";
    assert_eq!(said[0]["error"]["message"], why);
}

/// The server writes in one file. What another file calls by the same name
/// gets no other name here.
#[test]
fn a_rename_leaves_no_other_file_behind() {
    const LIB: &str = "file:///w/lib.ents";
    const APP: &str = "file:///w/app.ents";
    let text = "export type P = (x: u32, y: u32)\nexport enum Shape { Dot, Line(tip: P) }\ntype Own = (x: u32)\n\
                export func make(x: u32) -> (at: P, n: u32) => ((x, x), x)\nexport func own(o: Own) -> u32 => o.x\n";
    let at = |place: &str| text.replacen(place, &format!("${place}"), 1);
    let app = "import \"./main\" (\"P\" \"Shape\" \"Line\" \"make\")\nfunc f(x: u32) -> u32 {\n  let made = make(x)\n  \
               return made.n + made.at.x\n}\nfunc g(p: P) -> Shape => Line(tip: p)\n";
    let alone = "in this file alone, app.ents would not check: ";
    for (place, why) in
        [("x: u32, y", "no field 'x' on type P"), ("P = ", ""), ("Shape", ""), ("Line", ""), ("tip: P", ""), ("at: P", ""), ("n: u32)", "")]
    {
        let new = if place.starts_with(|c: char| c.is_ascii_uppercase()) { "K" } else { "k" };
        let said = renamed_beside(&[(APP, app)], &at(place), new);
        assert!(said.is_err_and(|said| said.contains(&format!("renamed to '{new}' {alone}")) && said.contains(why)), "{place}");
        // (and where nothing imports it, it has it)
        assert!(renamed_beside(&[(APP, "func f(x: u32) -> u32 => x\n")], &at(place), new).is_ok(), "{place}");
    }
    // What another file has no name of is renamed, and so is what is
    // exported by the name it has
    assert_eq!(renamed_beside(&[(APP, app)], &at("x: u32)\nexport func make"), "k").unwrap(), ["2:12-2:13 \"k\"", "4:36-4:37 \"k\""]);
    assert_eq!(renamed_beside(&[(APP, app)], &at("own(o"), "k").unwrap(), ["4:7-4:7 \"\\\"own\\\" \"", "4:12-4:15 \"k\""]);
    // A file that is imported through another one, one that is in no folder
    // of the workspace, and one that does not compile
    let mid = "import \"./main\" \"make\" func make(x: u32) -> (at: (x: u32, y: u32), n: u32)\nexport func top() -> u32 => make(1).n\n";
    let app = "import \"./lib\" \"top\" func top() -> u32\nfunc f() -> u32 => top()\n";
    let why = renamed_beside(&[(APP, app), (LIB, mid)], &at("n: u32)"), "k").unwrap_err();
    assert!(why.contains(" would not check: "), "{why}");
    let text = "import \"../o/own\" \"area\" func area(r: R) -> u32\ntype R = ($w: u32, h: u32)\nfunc f() -> u32 => area((2, 3))\n";
    let own = [("file:///o/own.ents", "export func area(r: (w: u32, h: u32)) -> u32 => r.w * r.h\n")];
    let why = renamed_beside(&own, text, "k").unwrap_err();
    assert!(why.starts_with("renamed to 'k', the program would not check: import 'area' of '../o/own' writes "), "{why}");
    let text = "export type P = ($x: u32, y: u32)\n";
    let why = |app: &str| renamed_beside(&[(APP, app)], text, "k");
    let unsure = "'x' is also written in app.ents, and app.ents is refused: unknown identifier 'nope'";
    assert_eq!(why("import \"./main\" (\"P\")\nfunc f(p: P) -> u32 => p.x + nope\n"), Err(unsure.to_string()));
    let hidden = "app.ents is refused, so what it makes of 'x' is not known: unknown identifier 'nope'";
    assert_eq!(why("import \"./main\" (\"P\")\nfunc f(p: P) -> u32 => nope\n"), Err(hidden.to_string()));
    // (an import that is being written may be one of any file)
    let body = "\nfunc f(p: P) -> u32 {\n  return p.x\n}\n";
    for import in
        ["import \"./main\" (\"P\"", "import \"./main\" (\"P\" func)", "import \"./main (\"P\")", "import ./main (\"P\")", "import"]
    {
        let said = why(&format!("{import}{body}")).unwrap_err();
        assert!(said.starts_with("'x' is also written in app.ents, and app.ents is refused: "), "{import}: {said}");
    }
    assert!(why(&format!("import \"env\" (\"P\" func p()){body}")).is_ok());
    // (the tests of a file are its own too)
    assert!(why("import \"./main\" (\"P\")\ntest \"t\" {\n  let p: P = (1, 2)\n  assert p.x == 1\n}\n").is_err());
    // What the host knows a global by is made of the names of its fields,
    // also where only the tests of the file are refused
    let (sized, refused) = ("import \"./main\" (\"P\")\nexport global size: P = (1, 2)\n", "test \"t\" { assert nope == 1 }\n");
    for app in [sized.to_string(), format!("{sized}{refused}")] {
        let said = "renamed to 'k', the global that the host knows as 'size_x' would be 'size_k'";
        assert_eq!(why(&app), Err(said.to_string()));
    }
    assert!(why(&format!("import \"./main\" (\"P\")\nfunc f(p: P) -> P => p\n{refused}")).is_ok());
    let met = format!("import \"./main\" (\"P\")\nfunc k(p: P) -> P => p\n{refused}");
    assert_eq!(why(&met), Err("'k' is also written in app.ents, and app.ents is refused: unknown identifier 'nope'".to_string()));
}

/// A single value may have a name in its type, which is that of no field.
#[test]
fn a_name_that_nothing_uses_is_a_name() {
    let text = "type Box = (x: u32)\nfunc one(a: u32) -> ($total: u32) => a\nfunc two(comptime make: () -> (x: u32)) { make() }\n";
    assert_eq!(hover(text), "total: u32");
    assert_eq!(renamed(text, "k").unwrap(), ["1:21-1:26 \"k\""]);
    let text = text.replacen('$', "", 1).replacen("x: u32", "$x: u32", 1);
    assert_eq!(renamed(&text, "k").unwrap(), ["0:12-0:13 \"k\""]);
    // (what an import takes, where the compiler does not read it yet)
    let text = "import \"./other\" \"f\" func f(x: u32) -> u32\ntype P = ($x: u32, y: u32)\nfunc g(p: P) -> u32 => p.x\n";
    assert_eq!(renamed(text, "k").unwrap(), ["1:10-1:11 \"k\"", "2:25-2:26 \"k\""]);
}

#[test]
fn an_import_with_no_name_of_its_own_is_named_in_its_quotes() {
    let text = "import \"env\" (\n  // The time\n  \"now\" func() -> f64\n)\nfunc late() -> bool => now() > 1.0\n";
    let at = |from: &str| text.replacen(from, &format!("${from}"), 1);
    for from in ["now", "now()"] {
        assert_eq!(hover(&at(from)), "func now() -> f64 / The time");
        let found = asked(&at(from), "documentHighlight", json!({})).unwrap();
        assert_eq!(places(&found), ["2:3-2:6 3", "4:23-4:26 2"]);
        // (the name in the quotes is the host's, and stays)
        assert_eq!(renamed(&at(from), "time").unwrap(), ["2:12-2:12 \" time\"", "4:23-4:26 \"time\""]);
    }
    assert!(offered(&text.replacen("now()", "$now()", 1)).contains(&"now".to_string()));
    let help = asked(&text.replacen("now()", "now($)", 1), "signatureHelp", json!({})).unwrap();
    assert_eq!(help["signatures"][0]["label"], "now() -> f64");
    // Written with an escape, it is longer there than where it is called
    let text = "import \"env\" (\"n\\x6fw\" func() -> f64)\nfunc f() -> f64 => now$()\n";
    assert_eq!(places(&json!([asked(text, "definition", json!({})).unwrap()])), ["0:15-0:21"]);
    assert_eq!(renamed(text, "time").unwrap(), ["0:27-0:27 \" time\"", "1:19-1:22 \"time\""]);
    let text = "import \"env\" (\"n\\x6fw\" func(x: u32) -> f64)\nfunc f(x: u32) -> f64 => x.$\n";
    assert!(offered(text).contains(&"now".to_string()));
    // With its name alone it has the name that it is exported by
    let text = "import \"./lib\" (\"stone\" \"Vec\")\nfunc f(v: *Vec) -> u32 => stone()\n";
    let why = "is imported by its name alone, which is the name it is exported by: rename it in the file that exports it";
    let own = ", or write its declaration after \"stone\" to give it a name of its own here";
    for (place, said) in
        [("stone\"", format!("'stone' {why}{own}")), ("stone()", format!("'stone' {why}{own}")), ("Vec)", format!("'Vec' {why}"))]
    {
        let text = text.replacen(place, &format!("${place}"), 1);
        assert_eq!(renamed(&text, "Pebble"), Err(said.clone()));
        assert_eq!(asked(&text, "prepareRename", json!({})), Err(said));
    }
}

#[test]
fn what_a_name_is_shown_as() {
    let text = "// The larger\nfunc larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }\nfunc f(x: u8, y: f64) -> u8 { let z = larger(y, 1)  return larger(x, 2) }\n";
    let at = |from: &str| hover(&text.replacen(from, &format!("${from}"), 1));
    assert_eq!(
        at("larger("),
        "func larger(comptime T: ord, a: T, b: T) -> T / - in `larger(T = f64)`: `func(a: f64, b: f64) -> f64`\n- in `larger(T = u8)`: `func(a: u8, b: u8) -> u8` / The larger"
    );
    assert_eq!(at("larger(x"), "func larger(comptime T: ord, a: T, b: T) -> T / calls `larger(T = u8)` / The larger");
    assert_eq!(at("a: T"), "input a: T / - in `larger(T = f64)`: `f64`\n- in `larger(T = u8)`: `u8`");
    assert_eq!(at("z = "), "let z: f64");
    assert_eq!(at("ord"), "");

    // What the comments right above it say, but one that heads a section, one
    // behind something else, and what is said above a field
    for (above, said) in [
        ("// One.\n  // Two.\n", " / One.\nTwo."),
        ("/* One.\n   Two. */\n", " / One.\nTwo."),
        ("/* One. */\n// Two.\n", " / One.\nTwo."),
        ("// --- Numbers\n// One.\n", " / One."),
        ("/* --- Numbers */\n", ""),
        ("// One.\n\n", ""),
        ("type C = u32 // of C\n", ""),
        ("type C = u32 /* of\n C */\n", ""),
    ] {
        assert_eq!(hover(&format!("{above}type $D = u32\n")), format!("type D = u32{said}"), "{above}");
    }
    assert_eq!(hover("type P = (\n  // The first.\n  x: u32\n)\nfunc f(p: P) -> u32 => p.$x\n"), "x: u32");
    // (what is refused has no type)
    assert_eq!(hover("func f() { let $n = nope(1) }\n"), "let n");
    // (and its own, whatever its place makes of it)
    assert_eq!(hover("func f(n: i32) -> i64 {\n  let wide: *[3]i64 = &[$n; 3]\n  return wide[0]\n}\n"), "input n: i32");

    let text = "enum Shape { Empty, Circle(r: f32) }\ndata digits = \"0123\"\ndef k = 2 * 3\nfunc f(s: Shape) -> u32 {\n  func g() -> u32 => digits.len + k\n  return if let Circle(r) = s { r as u32 } else { g() }\n}\n";
    let at = |from: &str| hover(&text.replacen(from, &format!("${from}"), 1));
    assert_eq!(at("Shape {"), "enum Shape { Empty, Circle(r: f32) }");
    assert_eq!(at("Circle(r) "), "variant Circle: (r: f32) -> Shape = 1");
    assert_eq!(at("r) ="), "let r: f32");
    assert_eq!(at("digits"), "data digits: *[4]u8 = 0x8");
    assert_eq!(at("len"), "len: u32");
    assert_eq!(at("k\n"), "def k = 6");
    assert_eq!(at("g() ->"), "func g() -> u32 / nested in `f`");
    assert_eq!(at("u32 {"), "32-bit unsigned integer");
    assert_eq!(
        hover("func f(a: u32) {\n  let t = 0:u32\n  func $g() { t += a }\n}\n"),
        "func g() / nested in `f`; captures a, t (writes t)"
    );
    // (the type of a function as it may be written)
    assert_eq!(hover("func f(g: (u32) -> u32) -> u32 {\n  let $h = g\n  return h(1)\n}\n"), "let h: (u32) -> u32");
    // A result is a variable where the function computes it, and a part of
    // what a call gives
    assert_eq!(hover("func f(x: u8) -> (n: u8) { $n = x }\n"), "let n: u8");
    assert_eq!(hover("func f(x: u8) -> (n: u8, m: u8) => (x, x)\nfunc g() -> u8 => f(1).$n\n"), "n: u8");
}

#[test]
fn what_a_value_with_no_name_is_shown_as() {
    // A literal has the type it took of its place
    let of = |line: &str| {
        hover(&format!(
            "type P = (x: u8, y: u64)\ndef many = 3\nfunc f(a: *mut [4]u16, i: u32, o: ?*u8) -> f64 {{\n  {line}\n  return 0.0\n}}\n"
        ))
    };
    assert_eq!(of("let x: u8 = $3"), "3: u8");
    assert_eq!(of("let x = $3"), "3: i32");
    assert_eq!(of("let x: f32 = 2.0 * $1.5"), "1.5: f32");
    assert_eq!(of("let x: i64 = -$5"), "-5: i64");
    assert_eq!(of("let x = i + $'c'"), "'c': u32 = 99");
    assert_eq!(of("let x = (i, $true)"), "true: bool");
    assert_eq!(of("let x = o == $none"), "none: ?*u8");
    assert_eq!(of("let x = a[$2]"), "2: i32");
    assert_eq!(of("let x = [i; $2]"), "2: u32");
    assert_eq!(of("let x: [$2]u8 = [1, 2]"), "2: u32");
    // (the range that is known of its number is no type of its place)
    assert_eq!(of("let x = [1:u8, $2]"), "2: u8");
    assert_eq!(of("let x: u8#9 = $2"), "2: u8#9");
    // One with parts, and a string, is its type alone, at both its ends
    assert_eq!(of("let x: P = $(1, 2)"), "P");
    assert_eq!(of("let x: P = (1, 2$)"), "P");
    assert_eq!(of("let x = $[1:u8, 2]"), "[2]u8");
    assert_eq!(of("let x: []u16 = &$[1, 2]"), "[2]u16");
    assert_eq!(of("let x = $\"ab\""), "*[2]u8");
    assert_eq!(of("let x: []u8 = $\"ab\""), "[]u8");
    // What is read of memory, at the brackets and at the `*`
    assert_eq!(of("let x = a$[0]"), "a[0]: u16");
    assert_eq!(of("let x = a[i$] ?? 0"), "a[i]: u16");
    assert_eq!(of("if let x = &a[i$] { x.* = 0 }"), "a[i]: u16");
    assert_eq!(of("a[0$] = 1"), "a[0]: u16");
    assert_eq!(of("let x = a[1..3$]"), "a[1..3]: []mut u16");
    assert_eq!(of("let x = a.$*"), "a.*: [4]u16");
    // (behind a bracket nothing is)
    assert_eq!(hover("data t = [1:u8]$\n"), "");
    // What starts at a place goes before the word that ends there
    assert_eq!(of("let x = a[$i] ?? 0"), "input i: u32");
    assert_eq!(of("let x = f(a, i$, o)"), "input i: u32");
    assert_eq!(of("let x = f(a, 1$, o)"), "1: u32");
    assert_eq!(of("let x = $f(a, 1, o)").split(' ').next(), Some("func"));
    // The number of a def is of no type, and neither is one that nothing reads
    assert_eq!(hover("def many = $3\nfunc f() -> u8 => many\n"), "");
    assert_eq!(hover("def many = $3:u8\nfunc f() -> u32 => many\n"), "3: u8");
    // In a generic it is of the type parameter, and of another type in each
    // instance
    let text = "func one(comptime T: int, x: T) -> T => x + $1\nfunc f(x: u8) -> u64 { return one(x, 1) as u64 }\n";
    assert_eq!(hover(&text.replace("one(x, 1)", "one(x)")), "1: T / - in `one(T = u8)`: `u8`");
}

#[test]
fn the_signature_of_the_call_that_is_written() {
    let help = |text: &str| {
        let said = asked(text, "signatureHelp", json!({})).unwrap();
        let label = said["signatures"][0]["label"].as_str().unwrap_or_default();
        let active = said["activeParameter"].as_u64().unwrap_or_default() as usize;
        let place = &said["signatures"][0]["parameters"][active]["label"];
        let end = |i: usize| place[i].as_u64().unwrap_or_default() as usize;
        let label_units: Vec<u16> = label.encode_utf16().collect();
        format!("{label} [{}]", String::from_utf16_lossy(&label_units[end(0)..end(1)]))
    };
    let of = |call: &str| help(&format!("func add(a: u32, b: u32) -> u32 => a + b\nfunc f(x: u32) {{\n  {call}\n}}\n"));
    assert_eq!(of("add($"), "add(a: u32, b: u32) -> u32 [a: u32]");
    assert_eq!(of("let y = add(add(1, 2), $"), "add(a: u32, b: u32) -> u32 [b: u32]");
    // Called on a value, its first argument is that
    assert_eq!(of("x.add($"), "add(a: u32, b: u32) -> u32 [b: u32]");
    assert_eq!(of("min(x, $)"), "min(a: T, b: T) -> T [b: T]");
    assert_eq!(of("add(1, 2)$"), " []");
    assert_eq!(of("let y = [add(1, 2), $"), " []");
    assert_eq!(of("add(1, if x == 0 { $"), " []");
    assert_eq!(help("func f($a: u32) -> u32 => a\n"), " []");
    // The types that a generic is given are written or not
    let text = "func most(comptime T: ord, xs: []T) -> T => xs[0]\nfunc f(xs: []u8) -> u8 => most(";
    assert_eq!(help(&format!("{text}$xs)\n")), "most(xs: []T) -> T [xs: []T]");
    assert_eq!(help(&format!("{text}u8, $xs)\n")), "most(comptime T: ord, xs: []T) -> T [xs: []T]");
    // (wherever they stand, and as soon as one does)
    let (all, short) = ("at(xs: []u8, comptime T: type, i: T) -> T", "at(xs: []u8, i: T) -> T");
    let of = |call: &str| {
        let types = "type P = (x: u32)\nenum Dot { Red, Green }\n";
        help(&format!("{types}func at(xs: []u8, comptime T: type, i: T) -> T => i\nfunc g(xs: []u8) {{ {call} }}\n"))
    };
    assert_eq!(of("at(xs, u8, $2)"), format!("{all} [i: T]"));
    assert_eq!(of("at($xs, u8, 2)"), format!("{all} [xs: []u8]"));
    assert_eq!(of("at(xs, u8, $"), format!("{all} [i: T]"));
    assert_eq!(of("at(xs, P$"), format!("{all} [comptime T: type]"));
    assert_eq!(of("at(xs, $2)"), format!("{short} [i: T]"));
    assert_eq!(of("at(xs, $Red)"), format!("{short} [i: T]"));
    assert_eq!(of("at(xs, $P(1))"), format!("{short} [i: T]"));
    assert_eq!(of("xs.at(u8, $)"), format!("{all} [i: T]"));
    assert_eq!(of("xs.at($2)"), format!("{short} [i: T]"));
    // (a call with nothing in it gives one the value it is called on)
    let text = "func id(comptime T: type, x: T) -> T => x\nfunc f(x: u32) -> u32 => x.id(";
    assert_eq!(help(&format!("{text}$)\n")), "id(x: T) -> T [x: T]");
    // A function that a generic is given is called as its type says
    let text = "func at(comptime T: type, xs: []T, x: T, comptime eq: (T, y: T) -> bool) -> u32 {\n  return 1 when ";
    assert_eq!(help(&format!("{text}eq(x, $x)\n  return 0\n}}\n")), "eq(T, y: T) -> bool [y: T]");
    assert_eq!(help(&format!("{text}x.eq($x)\n  return 0\n}}\n")), "eq(T, y: T) -> bool [y: T]");
    // (which may have a name, and that another one)
    let types = "type Op = (u32) -> u32\ntype Scale = Op\ntype At = (i: u32, *[1]u8) -> (x: u32, ok: bool)\nfunc id(x: u32) -> u32 => x\n";
    for (ty, shown) in [("Op", "u32"), ("Scale", "u32"), ("(u32) -> u32", "u32"), ("u32 -> u32", "u32"), ("((u32 -> u32))", "u32")] {
        let text = format!("{types}func twice(comptime f: {ty}, x: u32) -> u32 => ");
        assert_eq!(help(&format!("{text}f($x)\n")), format!("f({shown}) -> u32 [{shown}]"), "{ty}");
        let label = format!("twice(comptime f: {ty}, x: u32) -> u32");
        assert_eq!(help(&format!("{text}x\nfunc g() -> u32 => twice($id, 1)\n")), format!("{label} [comptime f: {ty}]"));
    }
    let text = format!("{types}func g(comptime f: At) -> u32 => f(1, $&[2]).x\n");
    assert_eq!(help(&text), "f(i: u32, *[1]u8) -> (x: u32, ok: bool) [*[1]u8]");
    // (or be made by a generic one, and be written in an import)
    let types = "func Fn(comptime T: type) -> type => (T) -> T\n";
    let at = |call: &str| {
        format!("import \"./lib\" \"twice\" func twice(comptime f: Fn(u32), x: u32) -> u32\n{types}func g() -> u32 => {call}\n")
    };
    let lib = format!("{types}export func twice(comptime f: Fn(u32), x: u32) -> u32 => f(f(x))\nfunc id(x: u32) -> u32 => x\n");
    let said = asked_beside(&[("file:///w/lib.ents", &lib)], &at("twice($"), "signatureHelp", json!({})).unwrap();
    assert_eq!(said["signatures"][0]["label"], "twice(comptime f: Fn(u32), x: u32) -> u32");
    assert_eq!(help(&lib.replacen("f(x)", "f($x)", 1)), "f(u32) -> u32 [u32]");
    // The places in a label are counted in UTF-16
    let text = "func f(a: *['\u{e9}']u8, b: u32) {}\nfunc g(p: *[233]u8) { f(p, $1) }\n";
    assert_eq!(help(text), "f(a: *['\u{e9}']u8, b: u32) [b: u32]");
    // A function that it is given is written, but where a type says it
    let text = "func sort(comptime T: type, comptime less: (T, T) -> bool, xs: []T) {}\nfunc f(xs: []u8) { ";
    assert_eq!(help(&format!("{text}sort($ }}\n")), "sort(comptime less: (T, T) -> bool, xs: []T) [comptime less: (T, T) -> bool]");
    assert_eq!(help(&format!("{text}xs.sort($ }}\n")), "sort(comptime less: (T, T) -> bool, xs: []T) [comptime less: (T, T) -> bool]");
    let text = "func Set(comptime K: type, comptime hash: (K) -> u32) -> type => (k: K)\nfunc has(comptime K: type, comptime hash: (K) -> u32, s: *Set(K, hash), k: K) -> bool => hash(k) == 0\n";
    assert_eq!(help(&format!("{text}func f() {{ has($ }}\n")), "has(s: *Set(K, hash), k: K) -> bool [s: *Set(K, hash)]");
}

/// A number that a generic is given is a name as any other is: in a length, in
/// a range, and in the type of another number too.
#[test]
fn a_number_that_a_generic_is_given() {
    let text = "func Ring(comptime n: u32) -> type => (at: u32#n, cells: [n]u8)\n\
                func pick(comptime n: u32, comptime i: u32#n, a: *[n]u32, j: u32#n) -> u32 {\n  \
                  let xs: [n + 1]u32 = [1; n + 1]\n  return xs[i] + a[j % n] + n\n}\n\
                func last(comptime n: u32, r: *Ring(n)) -> u8 => r.cells[n - 1]\n\
                func f(a: *[4]u32, r: *Ring(8)) -> u32 => pick(4, 2, a, 1) + pick(3, 0, &[1, 2, 3], 2) + last(r)\n";
    let at = |from: &str| text.replacen(from, &format!("${from}"), 1);
    let pick = ["1:19-1:20", "1:43-1:44", "1:51-1:52", "1:65-1:66", "2:11-2:12", "2:27-2:28", "3:23-3:24", "3:28-3:29"];
    let of_pick = ["n: u32, comptime", "n, a", "n]u32,", "n) -> u32", "n + 1]u32", "n + 1]\n", "n] + n", "n\n}"];
    let (ring, of_ring) = (["0:19-0:20", "0:47-0:48", "0:58-0:59"], ["n: u32) ", "n, cells", "n]u8"]);
    let (last, of_last) = (["5:19-5:20", "5:36-5:37", "5:57-5:58"], ["n: u32, r", "n))", "n - 1"]);
    for (all, written) in [(&pick[..], &of_pick[..]), (&ring, &of_ring), (&last, &of_last)] {
        for from in written {
            let text = at(from);
            assert_eq!(renamed(&text, "k").unwrap(), all.iter().map(|place| format!("{place} \"k\"")).collect::<Vec<_>>(), "{from}");
            assert_eq!(places(&asked(&text, "references", json!({ "context": { "includeDeclaration": true } })).unwrap()), all, "{from}");
            let lit = asked(&text, "documentHighlight", json!({})).unwrap();
            assert_eq!(lit.as_array().unwrap().iter().map(|one| place(&one["range"])).collect::<Vec<_>>(), all, "{from}");
            assert_eq!(hover(&text), "comptime n: u32", "{from}");
        }
    }
    assert_eq!(renamed(&at("i]"), "k").unwrap(), ["1:36-1:37 \"k\"", "3:12-3:13 \"k\""]);
    assert_eq!(hover(&at("i: ")), "comptime i: u32#n");
    let in_each = "- in `pick(n = 4, i = 2)`: `u32#4`\n- in `pick(n = 3, i = 0)`: `u32#3`";
    assert_eq!(hover(&at("i]")), format!("comptime i: u32#n / {in_each}"));
    assert_eq!(hover(&at("a[j")), "input a: *[n]u32 / - in `pick(n = 4, i = 2)`: `*[4]u32`\n- in `pick(n = 3, i = 0)`: `*[3]u32`");
    let why = |new: &str| renamed(&at("n: u32, comptime"), new).unwrap_err();
    assert_eq!(why("a"), "renamed to 'a', the program would not check: parameter 'a' is declared twice");
    assert_eq!(why("N"), "'N' is not a name: it starts with a lower case letter, followed by letters, digits and _");

    let first = |from: &str, to: &str, many: usize| offered(&text.replacen(from, to, 1))[..many].join(" ");
    assert_eq!(first("[n + 1]u32", "[$]u32", 5), "a i j n Ring");
    assert_eq!(first("u32#n) ", "u32#$) ", 3), "i n Ring");
    assert_eq!(first("Ring(n)", "Ring($)", 2), "n Ring");
    // (a method is one for the number that the value has)
    assert_eq!(first("r.cells[n - 1]", "r.$", 4), "at cells * last");
    // A call is given all of its numbers or none
    let help = |call: &str| {
        let said = asked(&format!("{text}func g(a: *[4]u32) {{ {call} }}\n"), "signatureHelp", json!({})).unwrap();
        format!("{} {}", said["signatures"][0]["label"].as_str().unwrap(), said["activeParameter"])
    };
    assert_eq!(help("pick(a, $"), "pick(a: *[n]u32, j: u32#n) -> u32 1");
    assert_eq!(help("pick(4, 2, $"), "pick(comptime n: u32, comptime i: u32#n, a: *[n]u32, j: u32#n) -> u32 2");
    let range = json!({ "start": { "line": 6, "character": 0 }, "end": { "line": 7, "character": 0 } });
    let hints = asked(&at("func f("), "inlayHint", json!({ "range": range })).unwrap();
    assert_eq!(hints.as_array().unwrap().iter().map(|hint| &hint["label"]).collect::<Vec<_>>(), ["n:", "i:", "j:", "n:", "i:", "j:"]);

    // What the number decides has its type in each instance alone: whether an
    // address may be missing, and what two are together
    let text = "func both(comptime n: u32, p: *[2]u8, q: *[n]u8, s: []u8) -> u32 {\n  assert s.len == 2\n  \
                  let two = [p, q]\n  let rest = s[n..]\n  return if rest == none { two[1].len } else { 2 }\n}\n\
                func f(s: []u8) -> u32 => both(&[1, 2], &[3, 4], s) + both(&[1, 2], &[3, 4, 5], s)\n";
    let at = |from: &str| text.replacen(from, &format!("${from}"), 1);
    let of = |two: &str, three: &str| format!("- in `both(n = 2)`: `{two}`\n- in `both(n = 3)`: `{three}`");
    assert_eq!(hover(&at("two =")), format!("let two / {}", of("[2]*[2]u8", "[2][]u8")));
    assert_eq!(hover(&at("rest =")), format!("let rest / {}", of("[]u8", "?[]u8")));
    assert_eq!(hover(&at("[p, q]")), of("[2]*[2]u8", "[2][]u8"));
    let range = json!({ "start": { "line": 0, "character": 0 }, "end": { "line": 5, "character": 0 } });
    assert_eq!(asked(&format!("${text}"), "inlayHint", json!({ "range": range })).unwrap(), json!([]));
}

/// What an edit leaves is read anew. (`spec --edited` asks everything so, of
/// every program.)
#[test]
fn an_edited_text_is_answered_as_one_that_is_opened() {
    let mut client = Client::with("func add(a: u32, b: u32) -> u32 => a + b\nfunc f(x: u32) -> u32 => add(x, 1)\n");
    let mut ask = |method: &str, line: u32, character: u32, change: Option<(u32, Value)>| {
        if let Some((version, change)) = change {
            client.change(version, json!([change]));
        }
        let at = json!({ "line": line, "character": character });
        let params = json!({ "textDocument": { "uri": URI }, "position": at, "newName": "k" });
        client.request(&format!("textDocument/{method}"), params)[0]["result"].take()
    };
    assert_eq!(ask("signatureHelp", 1, 32, None)["activeParameter"], 1);
    let start = json!({ "start": { "line": 0, "character": 0 }, "end": { "line": 0, "character": 0 } });
    let above = json!({ "range": start, "text": "// One line more\n" });
    assert_eq!(ask("signatureHelp", 2, 32, Some((2, above)))["activeParameter"], 1);
    let short = json!({ "text": "func a(b: u32) -> u32 => b\n" });
    assert_eq!(places(&ask("rename", 0, 7, Some((3, short)))["changes"][URI]), ["0:7-0:8 \"k\"", "0:25-0:26 \"k\""]);
}

#[test]
fn what_is_known_is_written_beside_the_source() {
    let text = "data table = [1:u32, 2]\nfunc put(at: u32, x: i32) {}\nfunc f(p: (x: u8, y: u8)) -> u32 {\n  let (x:, y: b) = p\n  for i, n in table { put(3, n: -1) }\n  let w: u32 = 5\n  put(w, -1)\n  return x + b\n}\n";
    let mut client = Client::with(text);
    let end = json!({ "line": 9, "character": 0 });
    let range = json!({ "start": { "line": 0, "character": 0 }, "end": end });
    let mut said = client.request("textDocument/inlayHint", json!({ "textDocument": { "uri": URI }, "range": range }));
    let hints = said[0]["result"].take();
    let shown =
        |hint: &Value| format!("{}:{} {}", hint["position"]["line"], hint["position"]["character"], hint["label"].as_str().unwrap());
    let hints: Vec<String> = hints.as_array().unwrap().iter().map(shown).collect();
    assert_eq!(hints, ["0:10 : *[2]u32", "3:9 u8", "3:15 : u8", "4:7 : u32#2", "4:10 : u32", "4:26 at:", "6:9 x:"]);
    // Of a generic that finds its type and is given a function
    let text = "func inc(x: u32) -> u32 => x + 1\nfunc apply(comptime T: type, comptime f: (T) -> T, x: T) -> T => f(x)\nfunc g(y: u32) { let _ = apply(inc, 1) + 2.apply(inc) + apply(u32, inc, 3) }\n";
    let range = json!({ "start": { "line": 0, "character": 0 }, "end": { "line": 3, "character": 0 } });
    let found = asked(&format!("${text}"), "inlayHint", json!({ "range": range })).unwrap();
    assert_eq!(found.as_array().unwrap().iter().map(shown).collect::<Vec<_>>(), ["2:36 x:", "2:72 x:"]);
    // What is refused has no type. One with a long type has all of it where
    // the client shows more, and one right at the end of the range is in it
    let text = "func f(a: (u32, u32, u32, u32, u32, u32, u32, u32, u32, u32)) {\n  let n = nope(1)\n  let b = a\n}\n";
    let range = json!({ "start": { "line": 0, "character": 0 }, "end": { "line": 2, "character": 7 } });
    let found = asked(&format!("${text}"), "inlayHint", json!({ "range": range })).unwrap();
    assert_eq!(found.as_array().unwrap().iter().map(shown).collect::<Vec<_>>(), ["2:7 : (u32, u32, u32, u32, u32, u32, u32, u32, u32, u…"]);
    assert_eq!(found[0]["tooltip"], "(u32, u32, u32, u32, u32, u32, u32, u32, u32, u32)");
}

/// The calls that are asked for of what is at a place, each with the name of
/// its other end.
fn calls(client: &mut Client, method: &str, end: &str, item: &Value) -> Vec<String> {
    let mut said = client.request(&format!("callHierarchy/{method}"), json!({ "item": item }));
    let found = said[0]["result"].take();
    let shown = |call: &Value| {
        let at: Vec<String> = call["fromRanges"].as_array().unwrap().iter().map(place).collect();
        format!("{} {}", call[end]["name"].as_str().unwrap(), at.join(" "))
    };
    found.as_array().unwrap().iter().map(shown).collect()
}

#[test]
fn who_calls_whom() {
    let text = "func leaf() -> u32 => 1\nfunc one() -> u32 {\n  func inner() -> u32 => leaf()\n  return inner() + leaf()\n}\ntest \"both\" { assert one() + leaf() + leaf() == 4 }\n";
    let mut client = Client::with(text);
    let params = json!({ "textDocument": { "uri": URI }, "position": { "line": 2, "character": 27 } });
    let item = client.request("textDocument/prepareCallHierarchy", params)[0]["result"][0].take();
    assert_eq!((item["name"].as_str(), place(&item["selectionRange"])), (Some("leaf"), "0:5-0:9".to_string()));
    let from = calls(&mut client, "incomingCalls", "from", &item);
    assert_eq!(from, ["inner 2:25-2:29", "one 3:19-3:23", "test \"both\" 5:29-5:33 5:38-5:42"]);
    let one = json!({ "uri": URI, "selectionRange": { "start": { "line": 1, "character": 5 } } });
    // (what `inner` calls is its own)
    assert_eq!(calls(&mut client, "outgoingCalls", "to", &one), ["inner 3:9-3:14", "leaf 3:19-3:23"]);
}

/// A function that a generic is given is called where the generic calls it.
#[test]
fn a_comptime_function_is_called_where_it_is_given() {
    let text = "func inc(x: u32) -> u32 => x + 1\nfunc dec(x: u32) -> u32 => x - 1\nfunc apply(comptime f: (u32) -> u32, x: u32) -> u32 => f(x)\nfunc twice(comptime g: (u32) -> u32, x: u32) -> u32 => apply(g, g(x))\nfunc h() -> u32 => twice(inc, 1) + apply(dec, 1)\n";
    let mut client = Client::with(text);
    let mut of = |method: &str, end: &str, line: u32| {
        calls(&mut client, method, end, &json!({ "uri": URI, "selectionRange": { "start": { "line": line, "character": 5 } } }))
    };
    assert_eq!(of("incomingCalls", "from", 0), ["apply 2:55-2:56", "twice 3:64-3:65"]);
    assert_eq!(of("incomingCalls", "from", 1), ["apply 2:55-2:56"]);
    assert_eq!(of("outgoingCalls", "to", 2), ["inc 2:55-2:56", "dec 2:55-2:56"]);
    assert_eq!(of("outgoingCalls", "to", 4), ["twice 4:19-4:24", "apply 4:35-4:40"]);
}

#[test]
fn a_warning_is_mended() {
    let text = "export func f(a: u8) -> u32 => $a * a\n";
    let at = json!({ "start": { "line": 0, "character": 33 }, "end": { "line": 0, "character": 33 } });
    let more = json!({ "range": at, "context": { "diagnostics": [] } });
    let actions = asked(text, "codeAction", more.clone()).unwrap();
    let shown = |action: &Value| (action["title"].as_str().unwrap().to_string(), places(&action["edit"]["changes"][URI]).join(", "));
    let actions: Vec<_> = actions.as_array().unwrap().iter().map(shown).collect();
    assert_eq!(actions[0], ("Widen to u32 first".to_string(), "0:31-0:31 \"(\", 0:32-0:32 \" as u32)\"".to_string()));
    assert_eq!(actions[1], ("Keep the wrap, as u8".to_string(), "0:31-0:31 \"(\", 0:36-0:36 \") as u8\"".to_string()));
    assert_eq!(asked("$export func f(a: u8) -> u8 => a * a\n", "codeAction", more), Ok(json!([])));
    // The first is the one that is meant, each gives back what the client
    // shows, and a client may ask for another kind alone
    let mut client = Client::with(&text.replacen('$', "", 1));
    let said = client.0.idle().unwrap()["params"]["diagnostics"].take();
    let mut ask = |context: Value| {
        let params = json!({ "textDocument": { "uri": URI }, "range": at, "context": context });
        client.request("textDocument/codeAction", params)[0]["result"].take()
    };
    let actions = ask(json!({ "diagnostics": said }));
    assert_eq!((&actions[0]["isPreferred"], &actions[1]["isPreferred"]), (&json!(true), &Value::Null));
    assert_eq!((&actions[0]["diagnostics"], &actions[1]["diagnostics"]), (&said, &said));
    assert_eq!(ask(json!({ "diagnostics": said, "only": ["refactor"] })), json!([]));
    // A mend that the program is refused with is none
    let text = "export func f(xs: *[256]u32, a: u8, b: u8) -> u32 { let i: u32 = $a + b  return xs[i] }\n";
    let at = text.find('$').unwrap();
    let at = json!({ "start": { "line": 0, "character": at }, "end": { "line": 0, "character": at } });
    let actions = asked(text, "codeAction", json!({ "range": at, "context": { "diagnostics": [] } })).unwrap();
    let titles: Vec<&str> = actions.as_array().unwrap().iter().map(|action| action["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Keep the wrap, as u8"]);
    // (behind another statement on its line, a `(` would call that)
    let text = "export func f(a: u8, c: bool) -> u32 =>\n  if c { let y = a  $a * y } else { 0 }\n";
    let at = json!({ "start": { "line": 1, "character": 22 }, "end": { "line": 1, "character": 22 } });
    assert_eq!(asked(text, "codeAction", json!({ "range": at, "context": { "diagnostics": [] } })), Ok(json!([])));
}

/// The names that are offered at the `$` of a text, by their `sortText`.
fn offered(text: &str) -> Vec<String> {
    let found = asked(text, "completion", json!({})).unwrap();
    let mut names: Vec<&Value> = found.as_array().unwrap().iter().collect();
    names.sort_by_key(|item| item["sortText"].as_str().unwrap().to_string());
    names.iter().map(|item| item["label"].as_str().unwrap().to_string()).collect()
}

#[test]
fn what_can_follow_a_dot() {
    let text = |line: &str| {
        format!(
            "type P = (x: i32, y: u8)\nfunc length(p: P) -> u32 => 1\nfunc move_by(p: *mut P, by: i32) {{}}\nfunc biggest(comptime T: ord, xs: []T) -> T => xs[0]\nfunc made() -> P => (1, 2)\nfunc f(p: P, q: *P, m: *mut P, xs: []u8, o: ?*P) {{\n  {line}\n  let after = p\n}}\n"
        )
    };
    let of = |line: &str| offered(&text(line)).into_iter().filter(|name| !name.starts_with(['f', 'i', 'u'])).collect::<Vec<_>>();
    // The line need not read, and what is half written is no matter
    assert_eq!(of("p.$"), ["x", "y", "length"]);
    assert_eq!(of("let a = made().$"), ["x", "y", "length"]);
    assert_eq!(of("if p.le$ > 3 { }"), ["x", "y", "length"]);
    // What writes takes no pointer that only reads
    assert_eq!(of("q.$"), ["x", "y", "*"]);
    assert_eq!(of("m.$x = 5"), ["x", "y", "*", "move_by"]);
    assert_eq!(of("xs.$"), ["len", "ptr", "biggest"]);
    // Of what may be none nothing is read
    assert!(of("o.$").is_empty());
    assert!(of("1.$").is_empty());
    assert_eq!(offered(&text("xs.$")).iter().filter(|name| name.as_str() == "u32").count(), 1);
    // A function in the function is one of them, and one that a variable or a
    // parameter hides is none
    let text = "func twice(n: u32) -> u32 => n * 2\nfunc half(n: u32) -> u32 => n / 2\nfunc f(comptime inc: (u32) -> u32, n: u32, half: u32) -> u32 {\n  func add(m: u32) -> u32 => m + n\n  let twice = n.$add() + n.inc()\n  return n.$\n}\n";
    assert_eq!(offered(&text.replacen("n.$\n", "n\n", 1)), ["add", "f", "inc", "twice"]);
    assert_eq!(offered(&text.replacen("$add", "add", 1)), ["add", "f", "inc"]);
}

#[test]
fn what_can_be_written_where_a_name_starts() {
    let text = |line: &str| {
        format!("def wide = 5\nfunc g(z: u32) {{}}\nfunc f(p: u32) {{\n  let early = 1:u32\n  if p > 1 {{ let inside = 2:u32 }}\n  loop out {{\n    {line}\n  }}\n  let late = 3:u32\n}}\n")
    };
    let of = |line: &str| offered(&text(line));
    let names = |line: &str| of(line).into_iter().take_while(|name| name != "abs").collect::<Vec<_>>();
    assert_eq!(names("$"), ["early", "p", "f", "g", "wide"]);
    assert_eq!(names("let a = ear$"), ["early", "p", "f", "g", "wide"]);
    assert_eq!(names("break $"), ["early", "out", "p", "f", "g", "wide"]);
    assert_eq!(names("do once { break $ }"), ["early", "once", "out", "p", "f", "g", "wide"]);
    assert_eq!(names("do once { continue $ }"), ["early", "out", "p", "f", "g", "wide"]);
    // (from a function in this one nothing goes out of it)
    assert_eq!(names("func own() { loop in_own { break $ } }"), ["early", "in_own", "own", "p", "f", "g", "wide"]);
    // After a value come the words that convert it
    assert_eq!(names("p = p $"), ["as", "asbits", "early", "p", "to", "within", "f", "g", "wide"]);
    // In a comment and in a string there are no names
    assert!(of("// $").is_empty() && of("let s = \"a $ b\"").is_empty());
    assert!(!of("$").contains(&"match".to_string()));
    // A named result is a variable of a body that is a block
    assert!(offered("func f() -> (answer: u32) { $ }\n").contains(&"answer".to_string()));
    assert!(!offered("func f() -> (answer: u32) => $\n").contains(&"answer".to_string()));
    // Where only the name that is written makes a declaration of it
    let all = offered("func before() {}\nfunc f(value: u32) -> u32 => $");
    assert_eq!(all[..3], ["value", "before", "f"]);
    assert_eq!(offered("func before() {}\nfunc $() {}\n")[..2], ["before", "abs"]);
    // ...and where it is a type's
    assert_eq!(offered("type P = (x: *$u32)\nfunc f(p: P) {}\n")[..2], ["P", "f"]);
    assert_eq!(offered("type P = (x: u32)\nfunc f(p: $")[..2], ["P", "abs"]);
    let text = "/* the */ enum /* of */ Color { Red }\nfunc f() { loop /* a do */ out { continue $ } }\n";
    let found = asked(text, "completion", json!({})).unwrap();
    let detail = |name: &str| found.as_array().unwrap().iter().find(|item| item["label"] == name).map(|item| item["detail"].clone());
    assert_eq!((detail("Color"), detail("out")), (Some(json!("enum Color { Red }")), Some(json!("loop out"))));
}
