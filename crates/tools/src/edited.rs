//! A document that came to its text by edits is the document that is opened
//! with it (`spec --edited`): the server answers every question of `--ask`
//! about it as where that text is all it has seen.

use serde_json::{json, Value};

use crate::ask_diff::asks;
use crate::format_diff::{programs, Program};
use crate::fuzz::rng::Rng;
use crate::lsp_diff::{changes, position, Opened};
use crate::net;
use crate::spec::{hash, repo_root};

const URI: &str = "file:///a.ents";

/// What a server answers of its document: to each question, and of all of it.
fn answers(server: &mut Opened, asks: &[Value]) -> Vec<Value> {
    let asked = asks.iter().map(|ask| server.ask(ask["method"].as_str().expect("a method"), &ask["params"]));
    let mut answers: Vec<Value> = asked.collect();
    answers.push(server.answers());
    answers
}

/// What makes a text of another one: what it has there is written before what
/// was there, and then that is taken out.
fn back(from: &str, to: &str) -> Value {
    // (no place is between the two characters that end a line)
    if from.contains('\r') {
        return json!([{ "text": to }]);
    }
    let alike = |(a, b): &(char, char)| a == b;
    let same: usize = from.chars().zip(to.chars()).take_while(alike).map(|(c, _)| c.len_utf8()).sum();
    let rest = from[same..].chars().rev().zip(to[same..].chars().rev());
    let after: usize = rest.take_while(alike).map(|(c, _)| c.len_utf8()).sum();
    let new = &to[same..to.len() - after];
    let written = [&from[..same], new, &from[same..]].concat();
    let range = |start: usize, end: usize| json!({ "start": position(&written, start), "end": position(&written, end) });
    json!([
        { "range": range(same, same), "text": new },
        { "range": range(same + new.len(), written.len() - after), "text": "" },
    ])
}

/// Where the answers about a program differ after one of three edits: from
/// the text before it in the list, to one that is not done, and back.
fn found((program, before): &(Program, String)) -> Vec<String> {
    let text = &program.source;
    let mut other = text.clone();
    let away = changes(&mut other, before, &mut Rng::of(1, hash(text.bytes())));
    let opened = |text: &String| {
        let asks = asks(text, URI, &mut Rng::of(1, hash(text.bytes())));
        let fresh = answers(&mut Opened::new(URI, &json!(text)), &asks);
        (asks, fresh)
    };
    let (whole, part) = (opened(text), opened(&other));
    let mut edited = Opened::new(URI, &json!(before));
    // (so that everything is worked out for the text before)
    answers(&mut edited, &whole.0);
    let steps = [(json!([{ "text": text }]), &whole), (away, &part), (back(&other, text), &whole)];
    let mut out = Vec::new();
    for (i, (changes, (asks, fresh))) in steps.iter().enumerate() {
        edited.change(i + 1, changes);
        let given = answers(&mut edited, asks);
        let differ = || (0..given.len()).filter(|&i| given[i] != fresh[i]);
        if let Some(first) = differ().next() {
            let [asked, fresh, given] = [asks.get(first).unwrap_or(&Value::Null), &fresh[first], &given[first]].map(|said| {
                let said = said.to_string();
                said.chars().take(400).collect::<String>()
            });
            out.push(format!("{}, edit {}: {} answers, as to {asked}\n  - {fresh}\n  + {given}", program.id, i + 1, differ().count()));
        }
    }
    out
}

/// Of one program of `every`: how many that are, and what is found.
pub fn differences(every: usize) -> (usize, Vec<String>) {
    let all = programs(&repo_root());
    let mut before: Vec<String> = all.iter().map(|program| program.source.clone()).collect();
    before.rotate_right(1);
    let some: Vec<_> = all.into_iter().zip(before).step_by(every).collect();
    (some.len(), net::all(&some, found))
}

/// `spec --edited [--every N]`: all programs, or one of N.
pub fn main(args: &[String]) {
    let (programs, differ) = differences(net::number(args, "--every").unwrap_or(1));
    net::report(&differ, format!("edited: {programs} programs, {} edits after which something is answered in another way", differ.len()));
}
