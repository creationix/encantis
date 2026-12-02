//! Gives the Rust server the messages a session of the TypeScript server was
//! given (`crates/tools/lsp-oracle.ts`, `crates/tools/lsp-record.ts`) and
//! compares what the two send: shared by `tests/replay.rs`, which replays
//! the fixture, and `examples/lsp_replay.rs`, which replays target/oracle/lsp.
//!
//! A session is lines of JSON: a header, then `in` (a message of the
//! client), `out` (a message of the server) and `host` (what the server read
//! that it was not given) in the order they were. The Rust server is given
//! each `in` that is a request or a notification; a request it makes of the
//! client is answered with the answer the client gave that id; its host
//! answers from the `host` lines.
//!
//! What is compared, for each message of the client and what follows it up
//! to the next (for a session of the tests: for the session as a whole,
//! since their answers are written when they are there): the answer to each
//! request by its id, the notifications in order for each document, and the
//! requests the server makes. A `resultId` is left out: it is the time.
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::io::Read;

use encantis_lsp::{Answer, FoundFiles, Host, Server};
use serde_json::Value;

#[derive(Default, Clone, Copy)]
pub struct Tally {
    pub compared: usize,
    pub same: usize,
}

#[derive(Default)]
pub struct Run {
    pub tallies: BTreeMap<String, Tally>,
    pub sessions: usize,
    pub verbose: bool,
    /// The differences shown, of each feature
    shown: HashMap<String, usize>,
    pub differences: Vec<String>,
}

struct HostLine {
    step: usize,
    answer: Result<Value, String>,
}

/// The host of a replay: it answers as the TypeScript server's was answered
struct LogHost {
    // By what was asked ("readFile /a.ents"), the answers in order
    answers: HashMap<String, Vec<HostLine>>,
    // The answers of a step already given, by what was asked
    given: RefCell<HashMap<(String, usize), usize>>,

    options: Vec<String>,
    // The files are the client's: it is asked, as VS Code's web extension is
    web: bool,
}

impl LogHost {
    fn answer(&self, kind: &str, arg: &str) -> Option<Result<Value, String>> {
        let key = format!("{kind} {arg}");
        let lines = self.answers.get(&key)?;
        let step = STEP.with(|s| s.get());
        let now: Vec<&HostLine> = lines.iter().filter(|line| line.step == step).collect();
        let line = if !now.is_empty() {
            let mut given = self.given.borrow_mut();
            let at = given.entry((key, step)).or_insert(0);
            let line = now[(*at).min(now.len() - 1)];
            *at += 1;
            line
        } else {
            lines.iter().rev().find(|line| line.step < step).or_else(|| lines.first())?
        };
        Some(line.answer.clone())
    }

    fn has(&self, option: &str) -> bool {
        self.options.iter().any(|o| o == option)
    }

    fn text(&self, kind: &str, arg: &str) -> Answer<Option<String>> {
        match self.answer(kind, arg) {
            Some(Ok(text)) => Answer::Ready(Ok(text.as_str().map(str::to_string))),
            Some(Err(message)) => Answer::Ready(Err(message)),
            None => Answer::Ready(Ok(None)),
        }
    }
}

impl Host for LogHost {
    fn read_file(&self, path: &str) -> Answer<Option<String>> {
        if !self.has("readFile") {
            return Answer::Unset;
        }
        self.text("readFile", path)
    }

    fn read_uri(&self, uri: &str) -> Answer<Option<String>> {
        if self.web {
            return Answer::Ask { method: "encantis/readFile".to_string(), params: Some(serde_json::json!([uri])) };
        }
        if !self.has("readUri") {
            return Answer::Unset;
        }
        self.text("readUri", uri)
    }

    fn find_files(&self, folders: &[String]) -> Answer<FoundFiles> {
        if self.web {
            return Answer::Ask { method: "encantis/findFiles".to_string(), params: None };
        }
        if !self.has("findFiles") {
            return Answer::Unset;
        }
        let found = self.answer("findFiles", &serde_json::json!(folders).to_string()).or_else(|| self.answers.iter().find(|(key, _)| key.starts_with("findFiles ")).and_then(|(_, lines)| lines.last()).map(|line| line.answer.clone()));
        let strings = |value: &Value| value.as_array().map(|uris| uris.iter().filter_map(|u| u.as_str().map(str::to_string)).collect::<Vec<_>>()).unwrap_or_default();
        match found {
            Some(Ok(Value::Array(uris))) => Answer::Ready(Ok(FoundFiles { uris: strings(&Value::Array(uris)), incomplete: None })),
            Some(Ok(found)) => Answer::Ready(Ok(FoundFiles { uris: strings(&found["uris"]), incomplete: found["incomplete"].as_str().map(str::to_string) })),
            Some(Err(message)) => Answer::Ready(Err(message)),
            None => Answer::Ready(Ok(FoundFiles::default())),
        }
    }
}

/// What the server sent after one message of the client, as it is compared
#[derive(Default, PartialEq)]
struct Sent {
    answers: BTreeMap<String, Value>,
    notifications: BTreeMap<String, Vec<Value>>,
    requests: Vec<Value>,
}

fn without_result_id(mut message: Value) -> Value {
    if let Some(result) = message.get_mut("result").and_then(Value::as_object_mut) {
        result.remove("resultId");
    }
    message
}

impl Sent {
    fn add(&mut self, message: &Value) {
        match (message.get("method").and_then(Value::as_str), message.get("id")) {
            (Some(_), Some(_)) => self.requests.push(message.clone()),
            (Some(method), None) => {
                let uri = message.pointer("/params/uri").and_then(Value::as_str).unwrap_or("");
                self.notifications.entry(format!("{method} {uri}")).or_default().push(message.clone());
            }
            (None, Some(id)) => {
                let mut answer = without_result_id(message.clone());
                if let Some(answer) = answer.as_object_mut() {
                    answer.remove("jsonrpc");
                    answer.remove("id");
                }
                self.answers.insert(id.to_string(), answer);
            }
            (None, None) => {}
        }
    }
}

fn short(value: &Value, most: usize) -> String {
    let text = value.to_string();
    if text.chars().count() > most { format!("{}…", text.chars().take(most).collect::<String>()) } else { text }
}

pub fn read_session(path: &str) -> Vec<Value> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let text = if path.ends_with(".gz") {
        let mut text = String::new();
        flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut text).unwrap_or_else(|e| panic!("{path}: {e}"));
        text
    } else {
        String::from_utf8(bytes).unwrap_or_else(|e| panic!("{path}: {e}"))
    };
    text.lines().filter(|l| !l.trim().is_empty()).map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{path}: {e}"))).collect()
}

impl Run {
    pub fn new(verbose: bool) -> Run {
        Run { verbose, ..Default::default() }
    }

    fn count(&mut self, feature: &str, same: bool, describe: impl FnOnce() -> String) {
        let tally = self.tallies.entry(feature.to_string()).or_default();
        tally.compared += 1;
        if same {
            tally.same += 1;
            return;
        }
        let shown = self.shown.entry(feature.to_string()).or_insert(0);
        *shown += 1;
        if self.verbose || *shown <= 3 {
            self.differences.push(describe());
        }
    }

    pub fn differing(&self) -> usize {
        self.tallies.values().map(|t| t.compared - t.same).sum()
    }

    /// Replays the sessions of a file: one, or several, each from its header
    pub fn replay_file(&mut self, path: &str) {
        let lines = read_session(path);
        let mut session: Vec<Value> = Vec::new();
        for line in lines {
            if line.get("session").is_some() && !session.is_empty() {
                self.replay(&std::mem::take(&mut session));
            }
            session.push(line);
        }
        if !session.is_empty() {
            self.replay(&session);
        }
    }

    pub fn replay(&mut self, lines: &[Value]) {
        self.sessions += 1;
        let header = &lines[0];
        let name = header["session"].as_str().unwrap_or("?").to_string();
        let whole = header["kind"] == "tests";
        let web = header["web"] == true;
        let options: Vec<String> = match header["options"].as_array() {
            Some(options) => options.iter().filter_map(|o| o.as_str().map(str::to_string)).collect(),
            None => vec!["readFile".to_string(), "findFiles".to_string()],
        };

        // The steps: each message of the client that is no answer, with what
        // the TypeScript server sent up to the next
        let mut steps: Vec<(Value, Sent)> = Vec::new();
        let mut client_answers: HashMap<String, Value> = HashMap::new();
        let mut answers: HashMap<String, Vec<HostLine>> = HashMap::new();
        let mut methods: HashMap<String, String> = HashMap::new();
        for line in &lines[1..] {
            if let Some(message) = line.get("in") {
                if message.get("method").is_some() {
                    if let Some(id) = message.get("id") {
                        methods.insert(id.to_string(), message["method"].as_str().unwrap_or("").to_string());
                    }
                    steps.push((message.clone(), Sent::default()));
                } else if let Some(id) = message.get("id") {
                    client_answers.insert(id.to_string(), message.clone());
                }
            } else if let Some(message) = line.get("out") {
                if let Some((_, sent)) = steps.last_mut() {
                    sent.add(message);
                }
            } else if let Some(kind) = line.get("host").and_then(Value::as_str) {
                let arg = match &line["arg"] {
                    Value::String(arg) => arg.clone(),
                    other => other.to_string(),
                };
                let answer = match line.get("error") {
                    Some(error) => Err(error.as_str().unwrap_or("").to_string()),
                    None => Ok(line["result"].clone()),
                };
                answers.entry(format!("{kind} {arg}")).or_default().push(HostLine { step: steps.len().saturating_sub(1), answer });
            }
        }

        let host = Box::new(LogHost { answers, given: RefCell::new(HashMap::new()), options, web });
        let mut server = Server::new(host);
        let mut all_theirs = Sent::default();
        let mut all_ours = Sent::default();
        for (i, (message, theirs)) in steps.iter().enumerate() {
            STEP.with(|s| s.set(i));
            let mut ours = Sent::default();
            let mut out = server.handle(message.clone());
            let mut at = 0;
            while at < out.len() {
                let sent = out[at].clone();
                at += 1;
                ours.add(&sent);
                // A request of the server's is answered as the client answered it
                if let (Some(_), Some(id)) = (sent.get("method"), sent.get("id")) {
                    if let Some(answer) = client_answers.get(&id.to_string()) {
                        out.extend(server.handle(answer.clone()));
                    }
                }
            }
            if whole {
                for (target, sent) in [(&mut all_theirs, theirs), (&mut all_ours, &ours)] {
                    target.answers.extend(sent.answers.clone());
                    for (key, list) in &sent.notifications {
                        target.notifications.entry(key.clone()).or_default().extend(list.clone());
                    }
                    target.requests.extend(sent.requests.clone());
                }
            } else {
                self.compare(&name, Some((i, message)), theirs, &ours, &methods);
            }
        }
        if whole {
            self.compare(&name, None, &all_theirs, &all_ours, &methods);
        }
    }

    fn compare(&mut self, session: &str, step: Option<(usize, &Value)>, theirs: &Sent, ours: &Sent, methods: &HashMap<String, String>) {
        let place = |what: &str| match step {
            Some((i, message)) => format!("{session} step {i} {what}\n  in:   {}", short(message, 400)),
            None => format!("{session} {what}"),
        };
        let none = Value::Null;
        let ids: std::collections::BTreeSet<&String> = theirs.answers.keys().chain(ours.answers.keys()).collect();
        for id in ids {
            let feature = methods.get(id).cloned().unwrap_or_else(|| "?".to_string());
            let (a, b) = (theirs.answers.get(id), ours.answers.get(id));
            self.count(&feature, a == b, || format!("{}\n  ts:   {}\n  rust: {}", place(&format!("{feature} id {id}")), short(a.unwrap_or(&none), 1500), short(b.unwrap_or(&none), 1500)));
        }
        let keys: std::collections::BTreeSet<&String> = theirs.notifications.keys().chain(ours.notifications.keys()).collect();
        for key in keys {
            let feature = key.split(' ').next().unwrap_or("").to_string();
            let empty = Vec::new();
            let (a, b) = (theirs.notifications.get(key).unwrap_or(&empty), ours.notifications.get(key).unwrap_or(&empty));
            for i in 0..a.len().max(b.len()) {
                let (a, b) = (a.get(i), b.get(i));
                self.count(&feature, a == b, || format!("{}\n  ts:   {}\n  rust: {}", place(key), short(a.unwrap_or(&none), 1500), short(b.unwrap_or(&none), 1500)));
            }
        }
        for i in 0..theirs.requests.len().max(ours.requests.len()) {
            let (a, b) = (theirs.requests.get(i), ours.requests.get(i));
            let method = a.or(b).and_then(|m| m["method"].as_str()).unwrap_or("?");
            self.count(&format!("(server asks) {method}"), a == b, || format!("{}\n  ts:   {}\n  rust: {}", place("request of the server"), short(a.unwrap_or(&none), 600), short(b.unwrap_or(&none), 600)));
        }
    }

    pub fn summary(&self) -> String {
        let mut out = String::new();
        let (mut compared, mut same) = (0, 0);
        for (feature, tally) in &self.tallies {
            out.push_str(&format!("{feature}: {} of {} identical\n", tally.same, tally.compared));
            compared += tally.compared;
            same += tally.same;
        }
        out.push_str(&format!("in all: {same} of {compared} identical, in {} sessions\n", self.sessions));
        out
    }
}

thread_local! {
    // The step being replayed, which the host's answers go by
    static STEP: Cell<usize> = const { Cell::new(0) };
}
