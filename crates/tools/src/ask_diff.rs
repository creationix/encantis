//! What the two language servers answer about places in a text: every
//! program of the repository, asked about some of its names
//! (`spec --ask-cases`, `spec --ask ORACLE.jsonl`).

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader};

use encantis_core::diag::Severity;
use encantis_core::sema::hir::Builtin;
use encantis_core::sema::names::{is_literal, is_read, Thing};
use encantis_core::syntax::ast::{DeclKind, ImportItem, ImportKind, Stmt, StmtKind};
use encantis_core::syntax::lexer::{lex, Tok, P};
use encantis_core::syntax::parse;
use encantis_core::syntax::walk::Part;
use encantis_core::{compile, Options};
use serde_json::{json, Value};

use crate::format_diff::programs;
use crate::fuzz::rng::Rng;
use crate::lsp_diff::{position, Opened};
use crate::spec::{hash, repo_root};

/// The most names of one program that are asked about.
const PLACES: usize = 24;
/// The most values that no name stands for.
const UNNAMED: usize = 1000;
/// How many of the names are asked what else could stand there.
const COMPLETED: usize = 4;
/// And the most places in the arguments of calls.
const CALLS: usize = 8;

/// `spec --ask-cases [--seed S]`: every program with what it is asked, as
/// JSON lines for `ask-oracle.ts`.
pub fn cases(args: &[String]) {
    let at = args.iter().position(|arg| arg == "--seed");
    let seed = at.and_then(|at| args.get(at + 1)?.parse().ok()).unwrap_or(1);
    let root = repo_root();
    for program in programs(&root) {
        // (a program keeps its places, whatever is written before it)
        let mut rng = Rng::of(seed, hash(program.source.bytes()));
        let file = program.id.split(':').next().unwrap_or_default();
        let uri = format!("file://{}/{file}", root.display());
        let asks = asks(&program.source, &uri, &mut rng);
        println!("{}", json!({ "id": program.id, "uri": uri, "text": program.source, "known_bug": program.known_bug, "asks": asks }));
    }
}

/// What the document of a text is asked.
pub(crate) fn asks(text: &str, uri: &str, rng: &mut Rng) -> Vec<Value> {
    let mut names: Vec<_> = lex(text).into_iter().filter(|token| matches!(token.kind, Tok::Ident | Tok::TypeIdent)).collect();
    while names.len() > PLACES {
        names.swap_remove(rng.below(names.len()));
    }
    let mut asks = Vec::new();
    for (n, token) in names.iter().enumerate() {
        let position = position(text, token.span.start as usize);
        let mut ask = |method: &str, more: Value| {
            let mut params = json!({ "position": position });
            params.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
            asks.push(json!({ "method": method, "params": params }));
        };
        ask("definition", json!({}));
        ask("references", json!({ "context": { "includeDeclaration": true } }));
        ask("documentHighlight", json!({}));
        ask("hover", json!({}));
        ask("prepareCallHierarchy", json!({}));
        ask("prepareRename", json!({}));
        let item = json!({ "item": { "uri": uri, "selectionRange": { "start": position, "end": position } } });
        ask("incomingCalls", item.clone());
        ask("outgoingCalls", item);
        // To a name that is new, and to one that the text has
        if n < 2 {
            let kind = if token.kind == Tok::Ident { "renamed" } else { "Renamed" };
            ask("rename", json!({ "newName": kind }));
            ask("rename", json!({ "newName": rng.pick(&names).span.text(text) }));
        }
    }
    // What has a type and no name
    let mut unnamed = unnamed(text);
    while unnamed.len() > UNNAMED {
        unnamed.swap_remove(rng.below(unnamed.len()));
    }
    let of_unnamed = unnamed.iter().map(|&at| json!({ "position": position(text, at as usize) }));
    asks.extend(of_unnamed.map(|params| json!({ "method": "hover", "params": params })));
    // Before some of the names, and behind the dot of a member
    for token in names.iter().take(COMPLETED) {
        asks.push(json!({ "method": "completion", "params": { "position": position(text, token.span.start as usize) } }));
    }
    // In the arguments of calls, and once of the whole text
    let mut opened: Vec<_> = lex(text).into_iter().filter(|token| matches!(token.kind, Tok::P(P::LParen | P::Comma))).collect();
    while opened.len() > CALLS {
        opened.swap_remove(rng.below(opened.len()));
    }
    let in_calls = opened.iter().map(|token| json!({ "position": position(text, token.span.end as usize) }));
    asks.extend(in_calls.map(|params| json!({ "method": "signatureHelp", "params": params })));
    let range = json!({ "start": position(text, 0), "end": position(text, text.len()) });
    asks.push(json!({ "method": "inlayHint", "params": { "range": range } }));
    asks.push(json!({ "method": "codeAction", "params": { "range": range, "context": { "diagnostics": [] } } }));
    asks
}

/// Where a text that parses has values that no name stands for: where a
/// literal starts, and the last of `a[i]` and `p.*`.
fn unnamed(text: &str) -> Vec<u32> {
    let mut places = Vec::new();
    if let Ok(ast) = parse(text) {
        ast.every(&mut |part| match part {
            Part::Expr(e) if is_literal(&e.kind) => places.push(e.span.start),
            Part::Expr(e) if is_read(&e.kind) => places.push(e.span.end - 1),
            _ => {}
        });
    }
    places
}

/// An answer with what no client looks at taken out, the order of a list of
/// places and how the edits of a document are named, and what is said of a
/// function in the call hierarchy and of a name to complete, which is what
/// the outline and the hover say of it.
fn plain(answer: &Value) -> Value {
    fn undetailed(answer: &mut Value) {
        answer.as_array_mut().into_iter().flatten().for_each(undetailed);
        if let Some(fields) = answer.as_object_mut() {
            for told in ["detail", "documentation", "sortText"] {
                fields.remove(told);
            }
            fields.values_mut().filter(|field| field.is_object()).for_each(undetailed);
        }
    }
    let mut answer = answer.clone();
    undetailed(&mut answer);
    if let Some(changes) = answer.get("changes") {
        answer = changes.as_object().and_then(|changes| changes.values().next()).cloned().unwrap_or(json!([]));
    }
    if let Some(all) = answer.as_array_mut() {
        // (`nullable(p)` was removed, and is still offered there)
        all.retain(|one| one["label"] != "nullable");
        // (whatever order an object has its fields in)
        all.sort_by_key(|one| match one {
            Value::Object(fields) => format!("{:?}", fields.iter().collect::<BTreeMap<_, _>>()),
            one => one.to_string(),
        });
        all.dedup();
    }
    answer
}

const LITERAL_WRITTEN: &str = "a literal or an element is shown there in another way, or not (#993, 14)";
const BRANDS_BESIDE_LITERALS: &str = "a brand of a struct or an array beside a literal is refused there (#906)";

/// Why the two answers about a text may differ, where that is known.
fn known(text: &str, ask: &Value, ours: &Value, theirs: &Value) -> Option<&'static str> {
    let method = ask["method"].as_str().unwrap_or_default();
    let Ok(ast) = parse(text) else { return Some("a text that does not parse") };
    let (mut test, mut generic, mut quoted, mut taken) = (false, false, false, false);
    ast.every(&mut |part| match part {
        Part::Decl(decl) => test |= matches!(decl.kind, DeclKind::Test(_)),
        Part::Param(param) => generic |= param.comptime,
        Part::Import(item) => quoted |= matches!(item.kind, ImportKind::Func { name: None, .. }),
        Part::Stmt(Stmt { kind: StmtKind::Item(decl), .. }) => {
            let global = |item: &ImportItem| matches!(item.kind, ImportKind::Global { .. });
            taken |= matches!(&decl.kind, DeclKind::Import(import) if import.items.iter().any(global));
        }
        _ => {}
    });
    let said = compile(text, Options { tests: true, ..Options::default() }).diagnostics;
    if said.iter().any(|one| one.severity == Severity::Unsupported) {
        return Some("not supported by the new compiler yet");
    }
    if said.iter().any(|one| one.severity == Severity::Error) {
        return Some("a program with an error");
    }
    let refused = |what: &str| theirs.as_str().is_some_and(|said| said.contains(what));
    let renames = ["prepareRename", "rename"].contains(&method);
    if refused("'assert' is a keyword") || refused("'test' is a keyword") || (renames && theirs.is_null() && text.contains("(test: ")) {
        return Some("test and assert are names where they start no statement (#993, 2)");
    }
    let places = |answer: &Value| answer.as_array().into_iter().flatten().map(|one| one["range"].to_string()).collect::<BTreeSet<_>>();
    let help = |answer: &Value| answer["signatures"][0]["label"].as_str().unwrap_or_default().to_string();
    // (the parameters that a value is given for)
    let values = |answer: &Value| -> Vec<String> {
        let params = answer["signatures"][0]["parameters"].as_array().cloned().unwrap_or_default();
        let place = |param: &Value, end: usize| param["label"][end].as_u64().unwrap_or_default() as usize;
        let label = help(answer);
        let shown = params.iter().filter_map(|param| label.get(place(param, 0)..place(param, 1)));
        shown.filter(|param| !param.starts_with("comptime ")).map(String::from).collect()
    };
    match method {
        "hover" if unnamed(text).iter().any(|&at| position(text, at as usize) == ask["params"]["position"]) => known_unnamed(ours, theirs),
        "hover" => known_hover(ours, theirs),
        "completion" => {
            let names = compile(text, Options { tests: true, ..Options::default() }).names.all;
            let mut declared = names.iter().filter(|name| name.thing == Thing::Declared(name.at.start));
            let here = declared.find(|name| position(text, name.at.start as usize) == ask["params"]["position"]);
            known_completion(ours, theirs, here.map_or("", |name| name.at.text(text)))
        }
        "inlayHint" => known_hints(ours, theirs),
        "prepareRename" if ours.is_null() && theirs["placeholder"].as_str().is_some_and(|name| Builtin::named(name).is_some()) => {
            Some("a builtin has no other name, also beside a variable of its name (#993, 1)")
        }
        "rename" if [ours, theirs].iter().all(|said| said.as_str().is_some_and(|said| said.contains("would not check: "))) => {
            Some("a rename that is refused names the first of several errors")
        }
        "rename" if ours.as_str().is_some_and(|said| said.contains("the global that the host knows as ")) => {
            Some("a field that the host's name of a global is made of is renamed there")
        }
        "signatureHelp" if ours.is_null() => Some("the parentheses after `func f` are no call (#993, 15)"),
        "signatureHelp" if help(ours).contains("(comptime ") || help(ours).contains(", comptime ") => {
            let said = "a type or a function that a call writes is in the signature of a generic";
            (values(ours) == values(theirs)).then_some(said)
        }
        "signatureHelp" if help(ours).ends_with("-> T") || help(ours).contains(": T") => Some("a builtin is shown for any type"),
        "signatureHelp" if help(ours).split('(').next() == help(theirs).split('(').next() => {
            Some("a declaration is shown as it is written")
        }
        "documentHighlight" if test && places(ours) == places(theirs) => {
            Some("a name that a tuple assignment in a test writes is shown as read there (#993, 6)")
        }
        _ if theirs.is_null() && text.contains("export") && text.contains(" global ") => {
            Some("the name of an exported global is none there, where it is declared (#993, 3)")
        }
        _ if theirs.is_null() && text.contains("; ") => Some("a name in how often a fill repeats is none there (#993, 4)"),
        "incomingCalls" | "outgoingCalls" if generic => known_calls(text, ours, theirs),
        _ if quoted => Some("a name in the quotes of an import starts at the quote there"),
        _ if taken && renames => Some("a global that a test imports is no name there"),
        _ if text.contains("brand (") => Some(BRANDS_BESIDE_LITERALS),
        _ if text.contains("= *(") => Some("a type that is the address of a struct with itself in it has no fields there"),
        _ if generic => Some(
            "a name in the parameters of a generic, or a field of a generic type that nothing applies, is left out there (#972, #993, 5)",
        ),
        _ => None,
    }
}

/// The same of who calls whom, where a generic is given a function: that is
/// no call, and the generic calls it.
fn known_calls(text: &str, ours: &Value, theirs: &Value) -> Option<&'static str> {
    let places = |answer: &Value| -> BTreeSet<_> {
        let ranges = answer.as_array().into_iter().flatten().flat_map(|call| call["fromRanges"].as_array().into_iter().flatten());
        ranges.map(|range| (range["start"]["line"].as_u64(), range["start"]["character"].as_u64())).collect()
    };
    let tokens = lex(text);
    let called = tokens.windows(2).filter(|pair| pair[1].kind == Tok::P(P::LParen));
    let called =
        json!([{ "fromRanges": called.map(|pair| json!({ "start": position(text, pair[0].span.start as usize) })).collect::<Vec<_>>() }]);
    let given = places(theirs).difference(&places(ours)).all(|at| !places(&called).contains(at));
    given.then_some("a function that a generic is given is called where the generic calls it")
}

/// The same of the names that could stand at a place, where one may be
/// declared.
fn known_completion(ours: &Value, theirs: &Value, declared: &str) -> Option<&'static str> {
    let names = |answer: &Value| -> BTreeMap<String, u64> {
        let named = |item: &Value| Some((item["label"].as_str()?.to_string(), item["kind"].as_u64()?));
        answer.as_array().into_iter().flatten().filter_map(named).collect()
    };
    let (ours, theirs) = (names(ours), names(theirs));
    if theirs.is_empty() {
        return Some("the value before a dot may be any, also a call (#993, 9)");
    }
    // (variables, and the types that a generic is given)
    let more = ours.iter().filter(|(name, _)| !theirs.contains_key(*name)).map(|(_, kind)| *kind).collect::<Vec<_>>();
    // (functions)
    let called = |all: &BTreeMap<String, u64>, others: &BTreeMap<String, u64>| {
        all.iter().any(|(name, kind)| *kind == 2 && !others.contains_key(name))
    };
    if called(&ours, &theirs) || called(&theirs, &ours) {
        return Some("a function is offered where a call of it checks (#993, 8)");
    }
    if more.iter().any(|kind| ![6, 25].contains(kind)) {
        return None;
    }
    let left = theirs.iter().find(|(name, _)| !ours.contains_key(*name));
    Some(match left {
        None if more.contains(&6) => "the variables of a test are seen in it (#993, 7)",
        None => "a type that a generic is given is seen in all of its signature",
        Some((name, _)) if *name == declared => "a name is not offered where it is declared",
        Some((name, _)) if ["u128", "u256", "u512"].contains(&name.as_str()) => "not supported by the new compiler yet",
        Some((_, 3 | 21)) => "what is declared in a function or a test is seen in that one alone (#993, 7)",
        Some((_, 6)) => "a variable is not seen in its own value (#993, 7)",
        Some(_) => return None,
    })
}

/// The same of the hints of a text.
fn known_hints(ours: &Value, theirs: &Value) -> Option<&'static str> {
    let list = |answer: &Value| answer.as_array().cloned().unwrap_or_default();
    let beside = |some: &Value, others: &Value| -> Vec<Value> {
        let others = list(others);
        list(some).into_iter().filter(|hint| !others.contains(hint)).collect()
    };
    let (more, left) = (beside(ours, theirs), beside(theirs, ours));
    let of = |hints: &[Value], kind: u32| hints.iter().filter(|hint| hint["kind"] == kind).cloned().collect::<Vec<_>>();
    let places = |hints: Vec<Value>| hints.iter().map(|hint| hint["position"].to_string()).collect::<BTreeSet<_>>();
    if of(&left, 1).iter().any(|hint| hint["label"] == ": [2]i32") && places(of(&left, 1)).is_subset(&places(of(&more, 1))) {
        return Some(BRANDS_BESIDE_LITERALS);
    }
    // (types at the same places, and other names of parameters)
    if of(&left, 1).is_empty() && !of(&more, 1).is_empty() {
        return Some("a fill that a name says the length of has a type");
    }
    if places(of(&more, 1)) != places(of(&left, 1)) {
        return None;
    }
    if let Some(hint) = of(&more, 1).first() {
        let by_fields = hint["label"].as_str().is_some_and(|label| label.starts_with(": ("));
        return Some(if by_fields {
            "what a literal and a value of a type make is shown by its fields"
        } else {
            "a type in a generic is shown with the generic's parameters in it"
        });
    }
    Some(if of(&left, 2).is_empty() {
        "a parameter of a function in a function has its name hinted too (#993, 17)"
    } else {
        "a literal that starts a cast or a sum gets no hint (#993, 17), nor one for a function that a generic is given"
    })
}

/// The same of what is shown of a value that no name stands for: `3: u8`,
/// or a type alone.
fn known_unnamed(ours: &Value, theirs: &Value) -> Option<&'static str> {
    let line = |answer: &Value| answer["contents"]["value"].as_str().and_then(|said| said.lines().nth(1)).map(String::from);
    // (behind the last colon that is in no parentheses, and with no range,
    // address or number behind it)
    let ty = |said: String| {
        let mut depth = 0;
        let colon = said.char_indices().rev().find(|(_, c)| {
            depth += [')', ']'].contains(c) as i32 - ['(', '['].contains(c) as i32;
            *c == ':' && depth <= 0
        });
        let ty = colon.map_or(said.as_str(), |(at, _)| said[at + 1..].trim()).split(" = ").next().unwrap_or_default();
        let mut parts = ty.split('#');
        let first = parts.next().unwrap_or_default().to_string();
        parts.fold(first, |ty, part| ty + part.trim_start_matches(|c: char| c.is_ascii_digit()))
    };
    let around = ours["range"] != theirs["range"];
    let Some(ours) = line(ours).map(ty) else {
        return Some("the number of a def, and a part that nothing reads, has no type");
    };
    let Some(theirs) = line(theirs).map(ty) else { return Some(LITERAL_WRITTEN) };
    let elements = |address: &str, array: &str| {
        let kinds = ["*mut ", "*[!]", "*", "[]mut ", "[]", "[*]mut ", "[*]", ""];
        let inner = |ty: &str| ty.split_once(']').map(|(_, elem)| elem.to_string());
        let address = address.trim_start_matches('?');
        kinds.iter().filter_map(|kind| address.strip_prefix(kind)).any(|to| to == array || Some(to.to_string()) == inner(array))
    };
    // (`[:[2] 1 | 2`, and what is computed from the literal)
    let numbers = theirs.rsplit("] ").next().is_some_and(|numbers| numbers.split(" | ").all(|one| one.parse::<f64>().is_ok()));
    let last = |ty: &str| ty.split(|c: char| !c.is_alphanumeric()).rfind(|word| !word.is_empty()).map(String::from);
    let array = ours.starts_with('[') && theirs.contains('[') && last(&ours) == last(&theirs);
    let number = |ty: &str| Some((ty.chars().next()?, ty.get(1..)?.parse::<u32>().ok()?));
    let widened = matches!((number(&theirs), number(&ours)), (Some((one, narrow)), Some((other, wide))) if one == other && narrow < wide);
    if ours == theirs || numbers || around || (array && !elements(&theirs, &ours)) || theirs == "i32" && ours.starts_with('[') {
        Some(LITERAL_WRITTEN)
    } else if elements(&theirs, &ours) {
        Some("the literal of an array is shown as the array, and not as the address it is laid out at")
    } else if ours.contains(char::is_uppercase) || widened {
        Some("a literal is shown with the type of its place, by the name that has")
    } else {
        None
    }
}

/// The same of what is shown of a word: a line of code, then notes and what
/// a comment says.
fn known_hover(ours: &Value, theirs: &Value) -> Option<&'static str> {
    // (a message writes a function's type as `func(x: u32)`)
    let shown = |answer: &Value| answer["contents"]["value"].as_str().map(|said| said.replace("`func (", "`func("));
    let Some(theirs) = shown(theirs) else { return Some("a field that a literal or a pattern names is shown with its type (#993, 13)") };
    let Some(ours) = shown(ours) else {
        return theirs.contains("\n(").then_some("a constant that a literal names has no type yet");
    };
    let parts = |said: &str| {
        let mut lines = said.lines().skip(1).filter(|line| !line.is_empty() && *line != "```").map(String::from);
        (lines.next().unwrap_or_default(), lines.collect::<Vec<_>>())
    };
    let ((one, notes), (other, more)) = (parts(&ours), parts(&theirs));
    // (their lines of what a generic is in each instance, and of a call)
    let instance = |line: &String| {
        ["- in ", "- and ", "calls ", "the call ", "nested in ", "captured from "].iter().any(|start| line.starts_with(start))
    };
    if one == other {
        return Some(if notes == more {
            "a member is marked alone, and not what it is of"
        } else if notes.iter().chain(&more).all(|line| instance(line) || (notes.contains(line) && more.contains(line))) {
            "what is the same in each instance, a type parameter and a method call are not told more of"
        } else if more.len() > notes.len() {
            "a comment behind the line above is no comment on a declaration (#993, 11)"
        } else {
            return None;
        });
    }
    let words = |line: &str| lex(line).iter().map(|token| token.span.text(line).to_string()).collect::<Vec<_>>();
    let (own, their) = (words(&one), words(&other));
    let same_name = own.get(1) == their.get(1);
    if other.starts_with('"') && own[0] == "builtin" {
        return Some("a cast is shown at the name that it starts with");
    }
    // (`[0; v.len]`: `v: u32`)
    if own.get(1) == their.first() && other.ends_with(": u32") && ["data", "global", "input"].contains(&own[0].as_str()) {
        return Some("a name in how often a fill repeats is none there (#993, 4)");
    }
    Some(match own.first()?.as_str() {
        "data" if same_name => "data is shown with its address, and not its size",
        "def" if same_name => "a def is shown with its value, and a type where it has one",
        "builtin" if same_name => "a builtin is shown for any type",
        "enum" | "func" | "type" if same_name => "a declaration is shown as it is written",
        "let" | "input" if same_name && one.contains('#') => "a variable is shown with the range that is known of it",
        "let" | "input" if same_name && more.iter().any(instance) => "a declaration is shown as it is written",
        // (a path to it, and a value: `a[0].len: u32 = 3`)
        name if other.contains("...") || their.iter().any(|word| word.trim_matches('"').rsplit('.').next() == Some(name)) => {
            "a member is shown by its name"
        }
        _ => return None,
    })
}

/// `spec --ask ANSWERS.jsonl [--known]`: where the two servers answer in two
/// ways, but for what is known to differ, and how often that is met; with
/// `--known` each of those too, and with `--all` every answer. It fails on any other difference.
pub fn main(args: &[String]) {
    let file = std::fs::File::open(&args[0]).unwrap_or_else(|e| panic!("{}: {e}", args[0]));
    let shown = |flag: &str| args.iter().any(|arg| arg == flag);
    let (show_known, show_all) = (shown("--known"), shown("--all"));
    let mut reasons: BTreeMap<&str, usize> = BTreeMap::new();
    // By method: how many were asked, answered alike, and in another way
    let mut counts: BTreeMap<String, [usize; 3]> = BTreeMap::new();
    for row in BufReader::new(file).lines() {
        let row: Value = serde_json::from_str(&row.expect("a line")).expect("a row of the oracle");
        let text = |key: &str| row[key].as_str().unwrap_or_default();
        let list = |key: &str| row[key].as_array().cloned().unwrap_or_default();
        let mut opened = Opened::new(text("uri"), &row["text"]);
        for (ask, theirs) in list("asks").iter().zip(list("answers")) {
            let method = ask["method"].as_str().unwrap_or_default();
            let ours = opened.ask(method, &ask["params"]);
            let shown = |answer: &Value| match answer.get("error") {
                // (no name has a -)
                Some(error) => json!(error.get("message").unwrap_or(error).as_str().map(|said| said.replace(", _ and -", " and _"))),
                None if method.ends_with("Calls") && answer["result"].is_null() => json!([]),
                None => plain(&answer["result"]),
            };
            let (ours, theirs) = (shown(&ours), shown(&theirs));
            let count = counts.entry(method.to_string()).or_default();
            count[0] += 1;
            if show_all {
                println!("{method} {}\n  - {theirs}\n  + {ours}", ask["params"]);
            }
            if ours == theirs {
                count[1] += 1;
                continue;
            }
            let why = known(text("text"), ask, &ours, &theirs).or(row["known_bug"].is_string().then_some("a program of a known bug"));
            match why {
                Some(why) => *reasons.entry(why).or_default() += 1,
                None => count[2] += 1,
            }
            if !show_all && (why.is_none() || show_known) {
                println!("{} {method} {}: {}\n  - {theirs}\n  + {ours}", text("id"), ask["params"], why.unwrap_or("OTHER"));
            }
        }
    }
    for (why, count) in &reasons {
        println!("{count} known: {why}");
    }
    for (method, [asked, same, other]) in &counts {
        println!("{method}: asked {asked}, the same {same}, known {}, other {other}", asked - same - other);
    }
    if counts.is_empty() || counts.values().any(|[_, _, other]| *other > 0) {
        std::process::exit(1);
    }
}
