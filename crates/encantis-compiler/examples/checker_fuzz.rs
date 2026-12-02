//! Compares the Rust checker with the TypeScript one on the cases
//! `bun crates/tools/checker-fuzz.ts` wrote (see crates/tools/README.md).
//!
//!   cargo run --release --example checker_fuzz -p encantis-compiler -- <cases.jsonl> [-v] [--only <id part>] [--out <diff.jsonl>]
//!   cargo run --release --example checker_fuzz -p encantis-compiler -- --check <file.ents> [--dump]
//!
//! A line of the cases file is one case, with what TypeScript said of it:
//!
//!   { id, src, ts: { errors } | { threw }, ms, dump? }             one module, `typecheck(module, { source })`
//!   { id, files, entry, ts: { plain, tests }, ms }                 a program, `typecheckProgram` without and with tests
//!
//! A case is the same when its errors are (offsets, messages and notes, in
//! order), also those of the other checks TypeScript made of it (`again`,
//! `plain`, `wide`: see crates/tools/README.md), and, where TypeScript dumped
//! its tables, the tables are, or their hashes. A panic of
//! the Rust checker is a difference unless TypeScript threw too. The
//! differences are grouped by the first message only one side has, with the
//! names in it left out.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;
use std::time::Instant;

use encantis_compiler::ast::{self, NodeId, Span};
use encantis_compiler::ast_any::AnyNode;
use encantis_compiler::checker::{self, ComptimeValue, LoweredCall, TypeCheckResult, TypeError, TypecheckOptions};
use encantis_compiler::utils::js_number;
use encantis_compiler::loader::{self, LoadOptions};
use encantis_compiler::parser::{parse, ParseOptions};
use encantis_compiler::types::{type_to_string, PrimitiveName};
use indexmap::IndexMap;
use serde_json::{json, Map, Value};

fn errors_json(errors: &[TypeError]) -> Value {
    Value::Array(
        errors
            .iter()
            .map(|e| {
                let mut o = Map::new();
                o.insert("offset".into(), json!(e.offset));
                o.insert("message".into(), json!(e.message));
                if let Some(notes) = &e.notes {
                    o.insert(
                        "notes".into(),
                        Value::Array(
                            notes
                                .iter()
                                .map(|n| {
                                    let mut m = Map::new();
                                    m.insert("offset".into(), json!(n.offset));
                                    m.insert("message".into(), json!(n.message));
                                    if let Some(p) = &n.path {
                                        m.insert("path".into(), json!(&**p));
                                    }
                                    Value::Object(m)
                                })
                                .collect(),
                        ),
                    );
                }
                Value::Object(o)
            })
            .collect(),
    )
}

/// The tables of a result as lists of lines, as `dumpOf` of checker-fuzz.ts
/// writes them
fn dump_of(module: &Rc<ast::Module>, r: &TypeCheckResult) -> Value {
    let mut d = Map::new();
    let lines = |v: Vec<String>| Value::Array(v.into_iter().map(Value::String).collect());
    let sorted = |mut v: Vec<String>| {
        v.sort();
        v.dedup();
        v
    };
    d.insert("partial".into(), json!(r.partial));
    d.insert("warnings".into(), errors_json(&r.warnings));
    d.insert("types".into(), lines(r.types.iter().map(|(k, t)| format!("{k} -> {}", type_to_string(t))).collect()));
    d.insert(
        "symbols".into(),
        lines(
            r.symbols
                .iter()
                .map(|(name, sym)| {
                    let ty = sym.ty().map(|t| type_to_string(&t)).unwrap_or_default();
                    let more = match &**sym {
                        checker::Symbol::Type { unique, .. } if *unique => " unique".to_string(),
                        checker::Symbol::Func(f) => format!(
                            "{}{}{}",
                            if f.inline { " inline" } else { "" },
                            if f.host { " host" } else { "" },
                            f.alias.as_ref().map(|a| format!(" alias={a}")).unwrap_or_default()
                        ),
                        checker::Symbol::Global { from_host, .. } if *from_host => " fromHost".to_string(),
                        checker::Symbol::Variant { index, .. } => format!(" #{index}"),
                        _ => String::new(),
                    };
                    format!("{name}: {} {ty}{more}", sym.kind())
                })
                .collect(),
        ),
    );
    d.insert("references".into(), lines(sorted(r.references.iter().map(|(k, v)| format!("{k:08} -> {v:?}")).collect())));
    d.insert("symbolRefs".into(), lines(sorted(r.symbol_refs.iter().map(|(k, v)| format!("{k:08} -> {v}")).collect())));
    d.insert("symbolDefOffsets".into(), lines(r.symbol_def_offsets.iter().map(|(k, v)| format!("{k} -> {v}")).collect()));
    d.insert(
        "fieldNames".into(),
        lines(sorted(
            r.field_names
                .iter()
                .map(|(k, v)| format!("{k:08} -> {}", v.iter().map(|f| format!("{}@{}", f.file.as_deref().unwrap_or("null"), f.offset)).collect::<Vec<_>>().join(",")))
                .collect(),
        )),
    );
    d.insert("funcNames".into(), lines(r.func_names.iter().map(|(decl, name)| format!("{} -> {name}", decl.span().start)).collect()));
    let value_of = |v: &ComptimeValue| match v {
        ComptimeValue::Int { value } => format!("int {value}"),
        ComptimeValue::Float { value, f32 } => {
            let text = |n: f64| if n == 0.0 && n.is_sign_negative() { "-0".to_string() } else { js_number(n) };
            format!("float {}{}", text(*value), f32.map(|f| format!(" f32={}", js_number(f))).unwrap_or_default())
        }
        ComptimeValue::Bool { value } => format!("bool {value}"),
        ComptimeValue::DataPtr { id } => format!("data_ptr {id}"),
        ComptimeValue::Type { ty } => format!("type {}", type_to_string(ty)),
        ComptimeValue::Func { name, .. } => format!("func {name}"),
    };
    let sym_of = |sym: &checker::Sym| format!("{} {}", sym.kind(), sym.ty().map(|t| type_to_string(&t)).unwrap_or_default());
    d.insert(
        "instances".into(),
        lines(
            r.instances
                .iter()
                .map(|i| {
                    let asked = i.asked_by();
                    format!(
                        "{} | {} | {} | {} {} [{}] | {}",
                        i.name(),
                        i.label(),
                        i.args().iter().map(value_of).collect::<Vec<_>>().join(", "),
                        asked.module.get(),
                        asked.program.get(),
                        asked.tests.borrow().iter().map(|t| t.to_string()).collect::<Vec<_>>().join(", "),
                        i.requests().iter().map(|q| q.name().to_string()).collect::<Vec<_>>().join(", ")
                    )
                })
                .collect(),
        ),
    );
    d.insert("externs".into(), lines(r.externs.iter().map(|(k, e)| format!("{k} -> {} {} {}", e.module, e.name, e.label.as_deref().unwrap_or(""))).collect()));
    d.insert("literals".into(), lines(r.literals.iter().map(|l| format!("{} {} {}", l.id, AnyNode::from(&l.expr).kind(), l.expr.span().start)).collect()));
    d.insert(
        "applications".into(),
        lines(
            r.applications
                .iter()
                .map(|(decl, apps)| {
                    let apps: Vec<String> = apps
                        .iter()
                        .map(|a| format!("{} = {} ({})", a.shown, type_to_string(&a.ty), a.args.iter().map(type_to_string).collect::<Vec<_>>().join(", ")))
                        .collect();
                    format!("{} -> {}", decl.span.start, apps.join("; "))
                })
                .collect(),
        ),
    );
    d.insert("funcSyms".into(), lines(r.func_syms.iter().map(|(decl, sym)| format!("{} -> {}", decl.span().start, sym_of(sym))).collect()));
    d.insert("refusedOwn".into(), lines(r.refused_own.iter().map(|(decl, sym)| format!("{} -> {}", decl.span().start, sym_of(sym))).collect()));
    d.insert(
        "calledFromInstances".into(),
        lines(
            r.called_from_instances
                .iter()
                .map(|(k, calls)| format!("{k} -> {}", calls.iter().map(|c| format!("{}@{} {}", c.path, c.offset, c.label)).collect::<Vec<_>>().join("; ")))
                .collect(),
        ),
    );
    d.insert("instanceHidden".into(), lines(r.instance_hidden.keys().map(|k| k.to_string()).collect()));
    d.insert("takenOver".into(), lines(sorted(r.taken_over.iter().map(|(k, sym)| format!("{k:08} -> {}", sym_of(sym))).collect())));
    d.insert("varFrames".into(), lines(sorted(r.var_frames.iter().map(|(k, v)| format!("{k:08} -> {v}")).collect())));
    d.insert("patternEnums".into(), lines(sorted(r.pattern_enums.iter().map(|(k, t)| format!("{k:08} -> {}", type_to_string(t))).collect())));
    d.insert("unseen".into(), lines(sorted(r.unseen.iter().map(|k| format!("{k:08}")).collect())));

    // The tables keyed by node, by where the node is and its kind
    let mut nodes: Vec<(NodeId, Span, &'static str)> = Vec::new();
    let mut visit = |n: &AnyNode| {
        if let (Some(id), Some(span)) = (n.id(), n.span()) {
            nodes.push((id, span, n.kind()));
        }
        true
    };
    AnyNode::list(&module.decls).walk(&mut visit);
    for inst in &r.instances {
        AnyNode::from(inst.decl()).walk(&mut visit);
    }
    let at = |span: &Span, kind: &str| format!("{:08}:{}:{kind}", span.start, span.end);
    let by_node = |name: &str, d: &mut Map<String, Value>, of: &dyn Fn(NodeId) -> Option<String>| {
        let v: Vec<String> = nodes.iter().filter_map(|(id, span, kind)| of(*id).map(|s| format!("{}{s}", at(span, kind)))).collect();
        d.insert(name.into(), lines(sorted(v)));
    };
    by_node("exprTypes", &mut d, &|id| r.expr_types.get(&id).map(|t| format!(" -> {}", type_to_string(t))));
    by_node("coercions", &mut d, &|id| r.coercions.get(&id).map(|t| format!(" -> {}", type_to_string(t))));
    by_node("calls", &mut d, &|id| {
        r.calls.get(&id).map(|c| match c {
            LoweredCall::Call(c) => format!(" -> call {} {}", AnyNode::from(&c.callee).kind(), c.args.len()),
            LoweredCall::Tuple(t) => format!(" -> tuple {}", t.elements.len()),
        })
    });
    by_node("fieldOrder", &mut d, &|id| r.field_order.get(&id).map(|o| format!(" -> {o:?}")));
    by_node("unproven", &mut d, &|id| r.unproven.contains(&id).then(String::new));
    by_node("addressed", &mut d, &|id| r.addressed.contains(&id).then(String::new));
    by_node("fills", &mut d, &|id| r.fills.contains(&id).then(String::new));
    by_node("variants", &mut d, &|id| r.variants.get(&id).map(|i| format!(" -> {i}")));
    by_node("payloads", &mut d, &|id| r.payloads.get(&id).map(|t| format!(" -> {}", t.elements.len())));
    by_node("constants", &mut d, &|id| r.constants.get(&id).map(|v| format!(" -> {}", value_of(v))));
    by_node("leftOut", &mut d, &|id| r.left_out.contains(&id).then(String::new));
    by_node("nested", &mut d, &|id| r.nested.contains_key(&id).then(String::new));
    by_node("nestedCalls", &mut d, &|id| r.nested_calls.contains_key(&id).then(String::new));
    Value::Object(d)
}

fn check_source(content: &str, dump: bool, wide: bool, again: bool) -> Value {
    let parsed = parse(content, &ParseOptions::default());
    let Some(module) = parsed.module.filter(|_| parsed.errors.is_empty()) else {
        return json!({ "parse": "error" });
    };
    let module = Rc::new(module);
    let options = TypecheckOptions { source: Some(content.into()), ..Default::default() };
    let result = checker::typecheck(&module, Some(&options));
    let mut r = json!({ "errors": errors_json(&result.errors) });
    if dump {
        r["dump"] = dump_of(&module, &result);
    }
    if again {
        // The same tree checked again: what the first check left on it is there
        r["again"] = errors_json(&checker::typecheck(&module, Some(&options)).errors);
    }
    // As `encantis compile` checks it: without its tests, and without its text
    let again = Rc::new(parse(content, &ParseOptions::default()).module.unwrap());
    let options = TypecheckOptions { include_tests: Some(false), ..Default::default() };
    r["plain"] = errors_json(&checker::typecheck(&again, Some(&options)).errors);
    if wide {
        // With the other defaults for a number no type is written for
        let again = Rc::new(parse(content, &ParseOptions::default()).module.unwrap());
        let options = TypecheckOptions {
            source: Some(content.into()),
            default_int: Some(PrimitiveName::I64),
            default_float: Some(PrimitiveName::F32),
            ..Default::default()
        };
        let result = checker::typecheck(&again, Some(&options));
        let types: Vec<String> = result.types.iter().map(|(k, t)| format!("{k} -> {}", type_to_string(t))).collect();
        r["wide"] = json!({ "errors": errors_json(&result.errors), "types": types });
    }
    r
}

fn check_program(files: &Map<String, Value>, entry: &str, include_tests: bool, dump: bool) -> Value {
    let read = |path: &str| files.get(path).and_then(|v| v.as_str()).map(|s| s.to_string());
    let load = loader::load_module(entry, LoadOptions { include_tests }, &read);
    if !load.errors.is_empty() {
        return json!({ "loadErrors": load.errors.iter().map(|e| e.message.clone()).collect::<Vec<_>>() });
    }
    let modules: IndexMap<_, _> = load
        .modules
        .iter()
        .map(|(path, m)| (path.as_str().into(), checker::LoadedModule { module: m.module.clone(), source: Some(m.source.clone()) }))
        .collect();
    let options = TypecheckOptions { include_tests: Some(include_tests), ..Default::default() };
    let result = checker::typecheck_program(&modules, entry, Some(&options));
    let mut r = json!({ "loadErrors": [], "errors": errors_json(&result.errors) });
    if dump && result.errors.is_empty() {
        let mut d = Map::new();
        for (path, result) in &result.results {
            d.insert(path.to_string(), dump_of(&load.modules[&**path].module, result));
        }
        r["dump"] = Value::Object(d);
    }
    r
}

fn panic_text(p: Box<dyn std::any::Any + Send>) -> String {
    let text = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "panic".into());
    text.lines().next().unwrap_or("").chars().take(160).collect()
}

/// A message with what varies from case to case left out: quoted names and numbers
fn shape(message: &str) -> String {
    let mut out = String::new();
    let mut chars = message.chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        if c == '\'' {
            quoted = !quoted;
            if quoted {
                out.push_str("'_'");
            }
        } else if quoted {
        } else if c.is_ascii_digit() {
            while chars.peek().is_some_and(|d| d.is_ascii_digit()) {
                chars.next();
            }
            out.push('N');
        } else {
            out.push(c);
        }
    }
    out.chars().take(150).collect()
}

fn messages(v: &Value, into: &mut Vec<(i64, String)>) {
    match v {
        Value::Object(o) => {
            if let (Some(Value::String(m)), Some(off)) = (o.get("message"), o.get("offset")) {
                into.push((off.as_i64().unwrap_or(0), m.clone()));
            }
            for (k, x) in o {
                if k != "dump" && k != "notes" {
                    messages(x, into);
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|x| messages(x, into)),
        _ => {}
    }
}

/// What kind of difference this is, for grouping
fn group(ts: &Value, rust: &Value) -> String {
    if let Some(p) = rust.get("panic") {
        return format!("RUST PANIC {}", shape(p.as_str().unwrap_or("")));
    }
    let (mut a, mut b) = (Vec::new(), Vec::new());
    messages(ts, &mut a);
    messages(rust, &mut b);
    if let Some(m) = a.iter().find(|m| !b.contains(m)) {
        let moved = b.iter().any(|x| x.1 == m.1);
        return format!("{} {}", if moved { "ts elsewhere:" } else { "ts only:" }, shape(&m.1));
    }
    if let Some(m) = b.iter().find(|m| !a.contains(m)) {
        return format!("rust only: {}", shape(&m.1));
    }
    if a != b {
        return "order or count of errors".into();
    }
    if let Some(d) = first_dump_difference(ts, rust) {
        return format!("dump: {}", d.split(':').next().unwrap_or(""));
    }
    if ts.get("threw").is_some() {
        return format!("TS THREW {}", shape(ts["threw"].as_str().unwrap_or("")));
    }
    "other (notes, load errors)".into()
}

/// Leaves in Rust's dumps the tables TypeScript's have: a cases file written
/// before a table was added to the dump is compared without it
fn only_tables_of(ts: &Value, rust: &mut Value) {
    for key in ["plain", "tests"] {
        if let (Some(Value::Object(x)), Some(Value::Object(y))) = (ts.get(key).and_then(|p| p.get("dump")), rust.get_mut(key).and_then(|p| p.get_mut("dump"))) {
            for (path, d) in y.iter_mut() {
                if let (Some(Value::Object(want)), Value::Object(got)) = (x.get(path), d) {
                    as_written(want, got);
                }
            }
        }
    }
    if let (Some(Value::Object(want)), Some(Value::Object(got))) = (ts.get("dump"), rust.get_mut("dump")) {
        as_written(want, got);
    }
}

/// A dump of Rust's as TypeScript's is written: its tables only, and a hash
/// of a table's lines where TypeScript wrote one (`hash` of checker-fuzz.ts:
/// FNV-1a over UTF-16 code units)
fn as_written(want: &Map<String, Value>, got: &mut Map<String, Value>) {
    got.retain(|k, _| want.contains_key(k));
    for (k, v) in got.iter_mut() {
        if let (Some(Value::String(_)), Value::Array(lines)) = (want.get(k), &*v) {
            let text = lines.iter().map(|l| l.as_str().unwrap_or("")).collect::<Vec<_>>().join("\n");
            let mut h: u32 = 2166136261;
            for unit in text.encode_utf16() {
                h = (h ^ unit as u32).wrapping_mul(16777619);
            }
            *v = Value::String(format!("h:{h:x}:{}", lines.len()));
        }
    }
}

fn first_dump_difference(ts: &Value, rust: &Value) -> Option<String> {
    // a program's: of each build, of each module
    for key in ["plain", "tests"] {
        if let (Some(Value::Object(x)), Some(Value::Object(y))) = (ts.get(key).and_then(|p| p.get("dump")), rust.get(key).and_then(|p| p.get("dump"))) {
            for (path, d) in x {
                let other = json!({ "dump": y.get(path).cloned().unwrap_or(Value::Null) });
                if let Some(found) = first_dump_difference(&json!({ "dump": d }), &other) {
                    return Some(found);
                }
            }
        }
    }
    let (Some(Value::Object(x)), Some(Value::Object(y))) = (ts.get("dump"), rust.get("dump")) else { return None };
    for (k, v) in x {
        let w = y.get(k)?;
        if w == v {
            continue;
        }
        if let (Value::Array(a), Value::Array(b)) = (v, w) {
            let only_ts: Vec<&Value> = a.iter().filter(|l| !b.contains(l)).take(4).collect();
            let only_rust: Vec<&Value> = b.iter().filter(|l| !a.contains(l)).take(4).collect();
            return Some(format!("{k}: ts only {only_ts:?}; rust only {only_rust:?}; lengths {} {}", a.len(), b.len()));
        }
        return Some(format!("{k}: ts {v} rust {w}"));
    }
    None
}

fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    if let Some(file) = value("--check") {
        let text = std::fs::read_to_string(&file).expect("no such file");
        println!("{}", serde_json::to_string_pretty(&check_source(&text, flag("--dump"), false, false)).unwrap());
        return;
    }
    let verbose = flag("-v");
    let only = value("--only");
    let path = args.iter().find(|a| !a.starts_with('-')).expect("a cases file").clone();
    let out_path = value("--out").unwrap_or_else(|| format!("{}.diff.jsonl", path.trim_end_matches(".jsonl")));
    let mut out = std::io::BufWriter::new(std::fs::File::create(&out_path).unwrap());
    let progress = format!("{out_path}.at");
    std::panic::set_hook(Box::new(|_| {}));
    let (mut same, mut differ, mut both_fail, mut ts_threw, mut rust_panics, mut dumps, mut slow) = (0, 0, 0, 0, 0, 0, 0);
    let mut groups: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let (mut ts_ms, mut rust_ms) = (0.0, 0.0);
    // The case Rust is slowest on, by how many times as long as TypeScript it takes (of those over 50 ms)
    let mut worst = (0.0, String::new(), 0.0, 0.0);
    let file = std::io::BufReader::new(std::fs::File::open(&path).expect("no cases file"));
    for line in file.lines() {
        let line = line.unwrap();
        if line.is_empty() {
            continue;
        }
        // a file cut short (a full disk) ends in half a line
        let Ok(case) = serde_json::from_str::<Value>(&line) else {
            println!("not a case: a line of {} bytes", line.len());
            continue;
        };
        let id = case["id"].as_str().unwrap().to_string();
        if only.as_ref().is_some_and(|o| !id.contains(o.as_str())) {
            continue;
        }
        // Where the process dies (a stack that ran out), the case it died on
        std::fs::write(&progress, &id).ok();
        let ts = &case["ts"];
        let started = Instant::now();
        let got = catch_unwind(AssertUnwindSafe(|| {
            if let Some(src) = case["src"].as_str() {
                check_source(src, ts.get("dump").is_some(), ts.get("wide").is_some(), ts.get("again").is_some())
            } else {
                let files = case["files"].as_object().unwrap();
                let entry = case["entry"].as_str().unwrap();
                let dump = |key: &str| ts[key].get("dump").is_some();
                json!({ "plain": check_program(files, entry, false, dump("plain")), "tests": check_program(files, entry, true, dump("tests")) })
            }
        }));
        let took = started.elapsed().as_secs_f64() * 1000.0;
        let ms = case["ms"].as_f64().unwrap_or(0.0);
        ts_ms += ms;
        rust_ms += took;
        if took > 50.0 && took / ms.max(1.0) > worst.0 {
            worst = (took / ms.max(1.0), id.clone(), took, ms);
        }
        if took > 10.0 * ms && took > 500.0 {
            slow += 1;
            println!("SLOW {id}: rust {took:.0} ms, ts {ms:.0} ms");
        }
        let threw = ts.get("threw").is_some() || ts.get("plain").is_some_and(|p| p.get("threw").is_some()) || ts.get("tests").is_some_and(|p| p.get("threw").is_some());
        if threw {
            ts_threw += 1;
        }
        let rust = match got {
            Ok(v) => v,
            Err(p) => {
                rust_panics += 1;
                json!({ "panic": panic_text(p) })
            }
        };
        let mut rust = rust;
        only_tables_of(ts, &mut rust);
        if ts.get("dump").is_some() || ts.get("plain").is_some_and(|p| p.get("dump").is_some()) {
            dumps += 1;
        }
        if &rust == ts {
            same += 1;
            continue;
        }
        if threw && rust.get("panic").is_some() {
            both_fail += 1;
            continue;
        }
        differ += 1;
        let g = group(ts, &rust);
        let entry = groups.entry(g.clone()).or_insert((0, id.clone()));
        entry.0 += 1;
        if verbose {
            let strip = |v: &Value| {
                let mut v = v.clone();
                if let Some(o) = v.as_object_mut() {
                    o.remove("dump");
                    for key in ["plain", "tests"] {
                        if let Some(Value::Object(p)) = o.get_mut(key) {
                            p.remove("dump");
                        }
                    }
                }
                v
            };
            println!("DIFFER {id} [{g}]\n  ts:   {}\n  rust: {}", strip(ts), strip(&rust));
            if let Some(d) = first_dump_difference(ts, &rust) {
                println!("  dump {d}");
            }
        }
        let mut record = case.clone();
        record["rust"] = rust;
        record["group"] = json!(g);
        writeln!(out, "{record}").unwrap();
    }
    std::fs::remove_file(&progress).ok();
    let mut by_count: Vec<_> = groups.into_iter().collect();
    by_count.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    for (text, (n, id)) in &by_count {
        println!("{n:6}  {text}   e.g. {id}");
    }
    if worst.0 > 0.0 {
        println!("slowest against TypeScript: {} (rust {:.0} ms, ts {:.0} ms)", worst.1, worst.2, worst.3);
    }
    println!(
        "same {same}, differ {differ}, both fail {both_fail} (ts threw {ts_threw}, rust panicked {rust_panics}), tables compared {dumps}, slow {slow}; ts {:.1} s, rust {:.1} s; differences in {out_path}",
        ts_ms / 1000.0,
        rust_ms / 1000.0
    );
}

fn main() {
    // The compiler recurses as deep as the source nests.
    std::thread::Builder::new().stack_size(1 << 30).spawn(run).unwrap().join().unwrap();
}
