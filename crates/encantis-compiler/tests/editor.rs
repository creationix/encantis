//! The editor modules (`meta`, `queries`, `instances`, `formatter`,
//! `comments`) against the TypeScript ones.
//!
//! `fixture`: `tests/fixtures/editor.jsonl` holds what meta.ts, queries.ts
//! and formatter.ts say of the sources in `tests/fixtures/editor/` (taken
//! from the TypeScript tests: between them they show every kind of answer),
//! at each place an identifier starts. It is written by
//!
//!   bun crates/tools/query-oracle.ts --extra crates/encantis-compiler/tests/fixtures/editor \
//!     --out crates/encantis-compiler/tests/fixtures/editor.jsonl --brief
//!
//! The rest are cases of queries.test.ts, meta.test.ts, formatter.test.ts and
//! comments.test.ts, written out.

mod support {
    pub mod replay;
}

use std::rc::Rc;

use encantis_compiler::ast::Module;
use encantis_compiler::ast_json::module_to_json;
use encantis_compiler::checker::{typecheck, TypeCheckResult, TypecheckOptions};
use encantis_compiler::comments::{extract_comments, find_doc_comment, CommentKind};
use encantis_compiler::formatter::{format_encantis, format_line};
use encantis_compiler::meta::{build_meta, MetaKind, MetaOutput};
use encantis_compiler::parser::{parse, ParseOptions};
use encantis_compiler::queries::{document_symbols, find_references, goto_definition, hover, hover_text, rename, signature_help, workspace_symbols, RenameResult};
use serde_json::{json, Value};

fn repo() -> String {
    std::fs::canonicalize(format!("{}/../..", env!("CARGO_MANIFEST_DIR"))).unwrap().to_string_lossy().to_string()
}

// The compiler recurses as deep as the source nests.
fn deep(run: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().stack_size(1 << 28).spawn(run).unwrap().join().unwrap();
}

#[test]
fn fixture() {
    deep(|| {
        let repo = repo();
        let mut run = support::replay::Run::new(&repo, false);
        run.replay(&format!("{repo}/crates/encantis-compiler/tests/fixtures/editor.jsonl"), None, None);
        let compared: usize = run.tallies.values().map(|t| t.compared).sum();
        assert!(compared > 1500, "only {compared} cases");
        for cmd in ["fmt", "meta", "symbols", "hover", "definition", "references", "rename", "signature", "workspace"] {
            assert!(run.tallies.contains_key(cmd), "no {cmd} case");
        }
        assert_eq!(run.differing(), 0, "answers that are not the TypeScript's");
    });
}

struct Setup {
    source: String,
    module: Rc<Module>,
    check: TypeCheckResult,
}

fn parsed(code: &str) -> Rc<Module> {
    let result = parse(code, &ParseOptions::default());
    assert_eq!(result.errors.iter().map(|e| e.message.clone()).collect::<Vec<_>>(), Vec::<String>::new());
    Rc::new(result.module.expect("a module"))
}

fn setup(code: &str) -> Setup {
    let module = parsed(code);
    let check = typecheck(&module, None);
    Setup { source: code.to_string(), module, check }
}

impl Setup {
    fn at(&self, text: &str) -> u64 {
        self.source.find(text).unwrap_or_else(|| panic!("no {text:?}")) as u64
    }
    fn last(&self, text: &str) -> u64 {
        self.source.rfind(text).unwrap_or_else(|| panic!("no {text:?}")) as u64
    }
    fn hover(&self, at: u64) -> Value {
        hover(&self.source, &self.module, &self.check, at).map_or(Value::Null, |r| r.to_json())
    }
    fn hover_type(&self, at: u64) -> String {
        hover(&self.source, &self.module, &self.check, at).expect("a hover").ty
    }
    fn definition(&self, at: u64) -> Option<u64> {
        goto_definition(&self.source, &self.module, &self.check, at).map(|r| r.location.offset)
    }
    // The uses, in order
    fn references(&self, at: u64) -> Option<Vec<u64>> {
        find_references(&self.source, &self.module, &self.check, at).map(|r| {
            let mut refs: Vec<u64> = r.references.iter().map(|l| l.offset).collect();
            refs.sort();
            refs
        })
    }
    fn rename(&self, at: u64) -> Option<RenameResult> {
        rename(&self.source, &self.module, &self.check, at)
    }
    // [name, kind, type] of each symbol
    fn symbols(&self) -> Vec<[String; 3]> {
        document_symbols(&self.source, &self.module, &self.check).into_iter().map(|s| [s.name, s.kind, s.ty]).collect()
    }
}

fn rows(rows: &[[&str; 3]]) -> Vec<[String; 3]> {
    rows.iter().map(|r| [r[0].to_string(), r[1].to_string(), r[2].to_string()]).collect()
}

// === queries.test.ts ===

#[test]
fn goto_definition_finds_function_and_global() {
    deep(|| {
        let s = setup("func add(a: i32, b: i32) -> i32 => a + b\nfunc test() -> i32 => add(1, 2)");
        let result = goto_definition(&s.source, &s.module, &s.check, s.last("add")).expect("a definition");
        assert_eq!(result.name, "add");
        // Definition offset is the span start (start of 'func' keyword)
        assert_eq!(result.location.offset, 0);

        let s = setup("global counter: i32 = 0\nfunc inc() { counter += 1 }");
        assert_eq!(goto_definition(&s.source, &s.module, &s.check, s.last("counter")).expect("a definition").name, "counter");

        // Offset at '(' which is not an identifier
        let s = setup("func test() -> i32 => 42");
        assert!(goto_definition(&s.source, &s.module, &s.check, s.at("(")).is_none());
    });
}

#[test]
fn hover_shows_types_and_values() {
    deep(|| {
        // A host type is what it is declared as, a name for one is that type, and
        // an array of them costs its registers, as it has no bytes.
        let s = setup("type Canvas = host\ntype Screen = Canvas\ntype Maybe = ?Canvas\nfunc f(cs: [2]Canvas, s: Screen) -> Screen => s");
        assert_eq!(s.hover_type(s.at("Canvas")), "host");
        assert_eq!(s.hover_type(s.at("Screen")), "Canvas");
        assert_eq!(s.hover_type(s.at("Maybe")), "?Canvas");
        assert_eq!(s.hover_type(s.at("cs")), "[2]Canvas (2 slots)");
        let meta = build_meta(&s.module, &s.source, Some(&encantis_compiler::meta::MetaOptions { check_result: Some(&s.check), ..Default::default() })).unwrap();
        let shown = |name: &str| meta.types[meta.symbols.iter().find(|sym| sym.name == name && sym.kind == MetaKind::Type).unwrap().ty].ty.clone();
        assert_eq!([shown("Canvas"), shown("Screen"), shown("Maybe")], ["host", "Canvas", "?Canvas"]);

        let s = setup("func add(a: i32, b: i32) -> i32 => a + b");
        assert_eq!(s.hover(s.at("add")), json!({ "name": "add", "type": "func(a: i32, b: i32) -> i32", "kind": "func" }));

        let s = setup("def magic = 42:u32");
        assert_eq!(s.hover(s.at("magic")), json!({ "name": "magic", "type": "u32", "kind": "def", "value": "42" }));

        let s = setup("global x: u64 = 0");
        assert_eq!(s.hover(s.at("x")), json!({ "name": "x", "type": "u64", "kind": "global" }));

        let s = setup("func test(input: []u8, count: u32) -> u64 { return 0 }");
        let result = hover(&s.source, &s.module, &s.check, s.at("input")).expect("a hover");
        assert_eq!(result.name, "input");
        assert!(result.ty.contains("[]u8"));

        let s = setup("func test() { let sum: u64 = 0 }");
        assert_eq!(s.hover_type(s.at("sum")), "u64");

        let s = setup("func test() -> u64 { let x: u64 = 42\n return x }");
        assert_eq!(s.hover_type(s.last("x")), "u64");
    });
}

// A word of a comment or of a string is text: no query reads it as a name
// (the CLI's file:line:col, and the editor's hover and go-to-definition).
#[test]
fn words_that_are_text() {
    deep(|| {
        let s = setup("data msg = \"size // n\"\nfunc size(n: i32) -> i32 => n + 1 // size of n\n/* size */ export func f() -> i32 => size(1)");
        let at = |word: &str, nth: usize| s.source.match_indices(word).nth(nth).unwrap().0 as u64;
        let kind = |at: u64| hover(&s.source, &s.module, &s.check, at).map(|r| r.kind);
        // In a comment
        assert_eq!(s.hover(at("size", 2)), Value::Null);
        assert_eq!(s.definition(at("size", 3)), None);
        assert_eq!(s.references(s.at("of n") + 3), None);
        // In a string, a // in it too
        assert_eq!(s.hover(at("size", 0)), Value::Null);
        assert_eq!(kind(at("size", 1)).as_deref(), Some("func"));
        // Code after them is still read
        assert_eq!(kind(at("size", 4)).as_deref(), Some("func"));
        assert_eq!(kind(at("msg", 0)).as_deref(), Some("data"));
    });
}

const GENERIC_TYPES_CODE: &str = "func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func last(comptime T: type, v: *Vec(T)) -> T => v.ptr[v.len - 1]
func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) {
  if before(xs.ptr[1], xs.ptr[0]) { xs.ptr[0] = xs.ptr[1] }
}
func ascending(a: i32, b: i32) -> bool => a < b
export func f(v: *Vec(u32), xs: []mut i32) -> u32 {
  sort(xs, ascending)
  return last(v)
}";

#[test]
fn generic_types_and_comptime_function_parameters() {
    deep(|| {
        let declared = "generic type(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)";
        let s = setup(GENERIC_TYPES_CODE);
        // hover on a generic type shows its declaration and its applications,
        // where it is declared and where it is applied
        let shown = json!({ "name": "Vec", "type": declared, "kind": "typefunc", "instances": [{ "in": ["Vec(u32)"], "type": "(ptr: [*]mut u32, len: u32, cap: u32) (3 slots)" }] });
        assert_eq!(s.hover(s.at("Vec")), shown);
        assert_eq!(s.hover(s.at("Vec(T)")), shown);
        assert_eq!(s.hover(s.at("Vec(u32)") + 1), shown);

        // a generic type is listed as a type, and is found from where it is applied
        assert_eq!(
            s.symbols(),
            rows(&[
                ["Vec", "type", declared],
                ["last", "func", "generic func(comptime T: type, v: *Vec(T)) -> T"],
                ["sort", "func", "generic func(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool)"],
                ["ascending", "func", "func(a: i32, b: i32) -> bool"],
                ["f", "func", "func(v: *(ptr: [*]mut u32, len: u32, cap: u32), xs: []mut i32) -> u32"],
            ])
        );
        assert_eq!(s.definition(s.at("Vec(u32)")), Some(0));
        assert_eq!(s.references(s.at("Vec")), Some(vec![s.at("Vec(T)"), s.at("Vec(u32)")]));

        // a call that gives a function for a comptime parameter shows the instance it uses
        assert_eq!(s.hover(s.at("sort(xs, ascending)")), json!({ "name": "sort", "type": "func(xs: []mut i32)", "kind": "generic", "calls": "sort(T = i32, before = ascending)" }));
        // The function given is a use of that function.
        assert_eq!(s.hover(s.at("ascending)")), json!({ "name": "ascending", "type": "func(a: i32, b: i32) -> bool", "kind": "func" }));
        assert_eq!(s.references(s.at("ascending")), Some(vec![s.at("ascending)")]));
    });
}

const GENERIC_FUNCTIONS_CODE: &str = "func find(comptime T: type, xs: []T, x: T) -> u32 {
  for i, v in xs {
    return i when v == x
  }
  return xs.len
}
func contains(comptime T: type, xs: []T, x: T) -> bool => find(xs, x) < xs.len
export func has_byte(xs: []u8, x: u8) -> bool => contains(xs, x)
export func index_of(xs: []u32, x: u32) -> u32 => find(u32, xs, x)";

#[test]
fn generic_functions() {
    deep(|| {
        let s = setup(GENERIC_FUNCTIONS_CODE);
        // In the order they were first asked for: index_of asks for u32 while
        // the module is checked, contains(T = u8) for u8 once its body is.
        assert_eq!(
            s.hover(s.at("find")),
            json!({
                "name": "find",
                "type": "generic func(comptime T: type, xs: []T, x: T) -> u32",
                "kind": "generic",
                "instances": [
                    { "in": ["find(T = u32)"], "type": "func(xs: []u32, x: u32) -> u32" },
                    { "in": ["find(T = u8)"], "type": "func(xs: []u8, x: u8) -> u32" },
                ],
            })
        );

        // hover on a call shows the signature of the instance that call uses, and which instance it is
        assert_eq!(s.hover(s.at("contains(xs, x)")), json!({ "name": "contains", "type": "func(xs: []u8, x: u8) -> bool", "kind": "generic", "calls": "contains(T = u8)" }));
        // Anywhere on the name, also when the type argument is written.
        assert_eq!(s.hover(s.at("find(u32") + 2), json!({ "name": "find", "type": "func(xs: []u32, x: u32) -> u32", "kind": "generic", "calls": "find(T = u32)" }));
        // In a generic's body, the one instance of contains calls one instance of find.
        assert_eq!(s.hover(s.at("find(xs, x) <")), json!({ "name": "find", "type": "func(xs: []u8, x: u8) -> u32", "kind": "generic", "calls": "find(T = u8)" }));

        // a generic is listed once, and its instances are not
        assert_eq!(
            s.symbols().into_iter().map(|[name, _, ty]| [name, ty]).collect::<Vec<_>>(),
            [
                ["find", "generic func(comptime T: type, xs: []T, x: T) -> u32"],
                ["contains", "generic func(comptime T: type, xs: []T, x: T) -> bool"],
                ["has_byte", "func(xs: []u8, x: u8) -> bool"],
                ["index_of", "func(xs: []u32, x: u32) -> u32"],
            ]
        );

        // references to a generic include the calls in generic bodies, at their place in the source
        assert_eq!(s.references(s.at("find")), Some(vec![s.at("find(xs, x) <"), s.at("find(u32")]));
    });
}

const METHODS_CODE: &str = "func hash(k: u32) -> u32 => k
func hash(k: []u8) -> u32 => k.len
func slot(comptime K: type, k: K, n: u32) -> u32 => k.hash() % n
func double(n: u32) -> u32 => n * 2
export func f(xs: []u8) -> u32 => xs.slot(4).double() + hash(7:u32) + hash(xs)";

#[test]
fn method_calls_and_functions_that_share_a_name() {
    deep(|| {
        let s = setup(METHODS_CODE);
        // hover on a call shows the function it means
        assert_eq!(s.hover(s.at("hash(7")), json!({ "name": "hash", "type": "func(k: u32) -> u32", "kind": "func" }));
        assert_eq!(s.hover(s.at("hash(xs)")), json!({ "name": "hash", "type": "func(k: []u8) -> u32", "kind": "func" }));

        // hover on the name of a method shows the function called, and the call with its receiver it is
        assert_eq!(s.hover(s.at("slot(4)")), json!({ "name": "slot", "type": "func(k: []u8, n: u32) -> u32", "kind": "generic", "calls": "slot(K = []u8)", "as": "slot(xs, 4)" }));
        assert_eq!(s.hover(s.at("double()") + 3), json!({ "name": "double", "type": "func(n: u32) -> u32", "kind": "func", "as": "double(xs.slot(4))" }));
        let slot = hover(&s.source, &s.module, &s.check, s.at("slot(4)")).unwrap();
        assert_eq!(hover_text(&slot), "generic slot: func(k: []u8, n: u32) -> u32 — slot(xs, 4); calls slot(K = []u8)");
        // The keys in the order JavaScript lists them
        assert_eq!(slot.to_json().to_string(), r#"{"name":"slot","type":"func(k: []u8, n: u32) -> u32","kind":"generic","calls":"slot(K = []u8)","as":"slot(xs, 4)"}"#);

        // a call goes to the declaration of the function it means, and a method to its function
        assert_eq!(s.definition(s.at("hash(7")), Some(0));
        assert_eq!(s.definition(s.at("hash(xs)")), Some(s.at("func hash(k: []u8)")));
        assert_eq!(s.definition(s.at("slot(4)")), Some(s.at("func slot")));
        assert_eq!(s.definition(s.at("double()")), Some(s.at("func double")));

        // In a generic's body a call is a use of the function each instance
        // calls: slot's one instance has K = []u8, and calls hash(k: []u8) only.
        assert_eq!(s.references(s.at("hash(xs)")), Some(vec![s.at("hash() %"), s.at("hash(xs)")]));
        assert_eq!(s.references(s.at("hash(7")), Some(vec![s.at("hash(7")]));
        assert_eq!(s.references(s.at("double()")), Some(vec![s.at("double()")]));

        // each is listed with its own signature, under the name it was declared with
        assert_eq!(
            s.symbols().into_iter().map(|[name, _, ty]| [name, ty]).collect::<Vec<_>>(),
            [
                ["hash", "func(k: u32) -> u32"],
                ["hash", "func(k: []u8) -> u32"],
                ["slot", "generic func(comptime K: type, k: K, n: u32) -> u32"],
                ["double", "func(n: u32) -> u32"],
                ["f", "func(xs: []u8) -> u32"],
            ]
        );

        // a function that shares its name is itself at its own declaration
        let second = s.at("hash(k: []u8)");
        assert_eq!(s.hover(second), json!({ "name": "hash", "type": "func(k: []u8) -> u32", "kind": "func" }));
        assert_eq!(s.hover(s.at("hash(k: u32)")), json!({ "name": "hash", "type": "func(k: u32) -> u32", "kind": "func" }));
        assert_eq!(s.definition(second), Some(s.at("func hash(k: []u8)")));
        assert_eq!(s.references(second), Some(vec![s.at("hash() %"), s.at("hash(xs)")]));
    });
}

#[test]
fn find_references_cases() {
    deep(|| {
        let s = setup("func add(a: i32, b: i32) -> i32 => a + b\nfunc test() -> i32 => add(1, 2)\nfunc test2() -> i32 => add(3, 4)");
        assert!(s.references(s.at("add")).expect("references").len() >= 2);

        // A def's value is put where its name is written when the module is
        // parsed, and the checker sees only the value there.
        let s = setup("def n = 1 + 2\ndef nxt = 'a' + 1\nexport func f(c: u8) -> bool => c == nxt || n + n == 6\n");
        let uses = vec![s.at("n + n"), s.at("n == 6")];
        for at in [s.at("n ="), uses[0], uses[1]] {
            let found = goto_definition(&s.source, &s.module, &s.check, at).expect("a definition");
            assert_eq!((found.name.as_str(), found.location.offset, found.location.length), ("n", 0, 1));
            assert_eq!(s.references(at), Some(uses.clone()));
            // Renamed where the name is written: `def n`, not `def`
            assert_eq!(s.rename(at).unwrap().locations.iter().map(|l| l.offset).collect::<Vec<_>>(), [s.at("n ="), uses[0], uses[1]]);
        }
        let nxt = s.at("== nxt") + 3;
        assert_eq!(s.definition(nxt), Some(s.at("def nxt")));
        assert_eq!(s.references(nxt), Some(vec![nxt]));
        assert!(s.check.warnings.is_empty());

        // a negated use of a def is the def
        let s = setup("def k = 5\nexport func f() -> i32 => -k + k\n");
        let negated = s.at("-k") + 1;
        assert_eq!(s.definition(negated), Some(0));
        assert_eq!(s.hover(negated), json!({ "name": "k", "type": "i32", "kind": "def", "value": "5" }));
        assert_eq!(s.references(s.at("k =")), Some(vec![negated, s.last("k")]));

        // returns empty refs for unused symbol
        let s = setup("func unused() -> i32 => 42");
        assert_eq!(s.references(s.at("unused")), Some(vec![]));
    });
}

#[test]
fn document_symbols_lists_all_top_level_declarations() {
    deep(|| {
        let s = setup("\ndef pi = 3:u32\nglobal counter: i32 = 0\ntype Point = (x: i32, y: i32)\nfunc add(a: i32, b: i32) -> i32 => a + b\nexport func main() {}\n");
        let symbols = document_symbols(&s.source, &s.module, &s.check);
        assert_eq!(symbols.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["pi", "counter", "Point", "add", "main"]);
        assert!(symbols.iter().find(|s| s.name == "main").unwrap().exported);
        let add = symbols.iter().find(|s| s.name == "add").unwrap();
        assert!(!add.exported);
        assert_eq!(add.kind, "func");
    });
}

#[test]
fn signature_help_cases() {
    deep(|| {
        let s = setup("func add(a: i32, b: i32) -> i32 => a + b");
        let result = signature_help(&s.source, &s.module, &s.check, s.at("add")).expect("a signature");
        assert_eq!(result.to_json(), json!({ "name": "add", "params": [{ "name": "a", "type": "i32" }, { "name": "b", "type": "i32" }], "returnType": "i32" }));

        let s = setup("func reserve(size: u32) -> (offset: u32) { offset = 0 }");
        assert_eq!(signature_help(&s.source, &s.module, &s.check, s.at("reserve")).expect("a signature").return_type, "offset: u32");

        let s = setup("global x: i32 = 0");
        assert!(signature_help(&s.source, &s.module, &s.check, s.at("x")).is_none());

        // the signature offered at a call is that of the instance the call uses
        let s = setup(GENERIC_FUNCTIONS_CODE);
        let at_call = signature_help(&s.source, &s.module, &s.check, s.at("contains(xs, x)")).expect("a signature");
        assert_eq!(at_call.to_json(), json!({ "name": "contains", "params": [{ "name": "xs", "type": "[]u8" }, { "name": "x", "type": "u8" }], "returnType": "bool" }));
    });
}

#[test]
fn workspace_symbols_cases() {
    deep(|| {
        let fixtures = format!("{}/packages/compiler/tests/fixtures/modular", repo());
        let (list, read) = (support::replay::list, support::replay::read);
        let syms = workspace_symbols(&fixtures, None, &list, &read);
        let names: Vec<&str> = syms.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"add") && names.contains(&"double"));
        assert!(syms.iter().all(|s| s.file_path.is_some()));

        let syms = workspace_symbols(&fixtures, Some("add"), &list, &read);
        assert!(!syms.is_empty());
        assert!(syms.iter().all(|s| s.name.to_lowercase().contains("add")));

        assert!(workspace_symbols(&fixtures, Some("zzz_nonexistent_zzz"), &list, &read).is_empty());
    });
}

#[test]
fn rename_cases() {
    deep(|| {
        let s = setup("func add(a: i32, b: i32) -> i32 => a + b\nfunc test() -> i32 => add(1, 2)");
        let result = s.rename(s.last("add")).expect("a rename");
        assert_eq!(result.old_name, "add");
        // The name where it is declared (not `func`), and the call
        assert_eq!(result.locations.iter().map(|l| l.offset).collect::<Vec<_>>(), [s.at("add"), s.last("add")]);
        assert_eq!(s.rename(s.at("add")).expect("a rename").locations.len(), 2);

        let s = setup("func test() -> i32 => 42");
        assert!(s.rename(s.at("(")).is_none());
    });
}

#[test]
fn renaming_a_field() {
    deep(|| {
        let places = |r: Option<RenameResult>| r.map(|r| r.locations.iter().map(|l| if l.field { format!("{}f", l.offset) } else { l.offset.to_string() }).collect::<Vec<_>>());
        // a named result is renamed with the reads of its field, which keep their variables
        let s = setup(
            "func pair(n: u32) -> (count: u32, clipped: bool) {
  count = n
  clipped = false
}
export func f() -> u32 {
  let (count:, clipped:) = pair(1)
  return if clipped { pair(2).count } else { count }
}
",
        );
        let declared = s.at("count: u32");
        let expected = vec![declared.to_string(), s.at("count = n").to_string(), format!("{}f", s.at("count:,")), format!("{}f", s.at(".count") + 1)];
        for at in [declared, s.at(".count") + 1] {
            let found = s.rename(at);
            assert_eq!(found.as_ref().and_then(|f| f.field), Some(declared));
            assert_eq!(places(found), Some(expected.clone()));
        }
        // At the shorthand the name is the variable it binds
        assert_eq!(places(s.rename(s.at("count:,"))), Some(vec![s.at("count:,").to_string(), s.last("count").to_string()]));
    });
}

// === meta.test.ts ===

// The symbol's name and the type of each hint, by its place
fn meta_hints(source: &str) -> Vec<(String, Option<String>, String)> {
    let module = parsed(source);
    let meta = build_meta(&module, source, None).unwrap();
    meta.hints.iter().map(|(key, hint)| (key.clone(), hint.symbol.map(|s| meta.symbols[s].name.clone()), meta.types[hint.ty].ty.clone())).collect()
}

fn hint_at(hints: &[(String, Option<String>, String)], key: &str) -> (Option<String>, String) {
    let (_, name, ty) = hints.iter().find(|(k, _, _)| k == key).unwrap_or_else(|| panic!("no hint at {key}"));
    (name.clone(), ty.clone())
}

fn meta(source: &str) -> MetaOutput {
    build_meta(&parsed(source), source, None).unwrap()
}

#[test]
fn test_block_hints() {
    deep(|| {
        // locals in test blocks get hints
        let hints = meta_hints("\ntest \"example\" {\n  let x: u8 = 42\n  let y: u32 = 100\n  assert x == 42\n}");
        assert_eq!(hint_at(&hints, "2:6"), (Some("x".to_string()), "u8".to_string()));
        assert_eq!(hint_at(&hints, "3:6"), (Some("y".to_string()), "u32".to_string()));

        // nested test blocks get hints
        let hints = meta_hints("\ntest \"outer\" {\n  test \"inner\" {\n    let n: i8 = -1\n    assert n == -1\n  }\n}");
        assert_eq!(hint_at(&hints, "3:8"), (Some("n".to_string()), "i8".to_string()));

        // same-named locals in different test blocks get correct types
        let hints = meta_hints("\ntest \"first\" {\n  let a: u8 = 1\n}\ntest \"second\" {\n  let a: u32 = 2\n}");
        assert_eq!(hint_at(&hints, "2:6").1, "u8");
        assert_eq!(hint_at(&hints, "5:6").1, "u32");

        // assert expressions get hints
        let hints = meta_hints("\nfunc add(a: u8, b: u8) -> u8 => a + b\ntest \"add\" {\n  assert add(1, 2) == 3\n}");
        assert_eq!(hint_at(&hints, "3:9").0.as_deref(), Some("add"));
    });
}

#[test]
fn meta_of_generic_types() {
    deep(|| {
        let source = "func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
type Pt = (q: i32, r: i32)
func max(comptime T: type, a: T, b: T) -> T => if a > b { a } else { b }
export func f(p: u32, a: Pt, b: Pt) -> Pt {
  let v = p as *mut Vec(Pt)
  return max(a, b)
}";
        let built = meta(source);
        // a generic type is a type symbol, with the declaration it was written with
        let vec = built.symbols.iter().find(|s| s.name == "Vec").expect("Vec");
        assert_eq!(vec.kind, MetaKind::Type);
        assert_eq!(vec.def, "0:5");
        assert_eq!(built.types[vec.ty].ty, "(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)");
        assert_eq!(vec.refs, ["4:20"]);

        // where it is applied, its name is that symbol and its arguments are types of their own
        assert_eq!(built.symbols[built.hints["4:20"].symbol.unwrap()].name, "Vec");
        assert_eq!(built.symbols[built.hints["4:24"].symbol.unwrap()].name, "Pt");

        // an error in an instance comes with the call it was required from
        assert_eq!(
            built.to_json()["errors"],
            json!([{ "pos": "2:50", "message": "'>' cannot be applied to Pt and Pt, in max(T = Pt)", "notes": [{ "pos": "5:9", "message": "required from" }] }])
        );
    });
}

#[test]
fn meta_of_generic_functions() {
    deep(|| {
        let source = "data nums = [3:u32, 5, 8, 13]
func find(comptime T: type, xs: []T, x: T) -> u32 {
  for i, v in xs {
    return i when v == x
  }
  return xs.len
}
func contains(comptime T: type, xs: []T, x: T) -> bool => find(xs, x) < xs.len
export func has_byte(xs: []u8, x: u8) -> bool => contains(xs, x)
test \"find\" {
  assert find(nums, 8) == 2
}";
        let built = meta(source);
        // instances are not symbols
        assert!(built.symbols.iter().all(|s| !s.name.contains('<')));

        // every hint is at a place in the source
        let lines: Vec<&str> = source.split('\n').collect();
        assert!(!built.hints.is_empty());
        for (key, hint) in &built.hints {
            let (line, col) = key.split_once(':').unwrap();
            let (line, col): (usize, usize) = (line.parse().unwrap(), col.parse().unwrap());
            assert!(line < lines.len() && col + hint.len <= lines[line].len(), "a hint at {key}");
        }

        // a generic is a symbol, with the signature it was written with
        let find = built.symbols.iter().find(|s| s.name == "find").expect("find");
        assert_eq!(find.kind, MetaKind::Func);
        assert_eq!(built.types[find.ty].ty, "(comptime T: type, xs: []T, x: T)->u32");
        // The same text as JSON.stringify(meta, null, 2) writes
        let text = built.to_json_string();
        assert!(text.starts_with("{\n  \"src\": \"file://./source.ents\",\n  \"types\": [\n    {\n      \"type\": "));
        assert!(serde_json::from_str::<Value>(&text).is_ok());
    });
}

#[test]
fn meta_is_built_for_a_check_given_or_its_own() {
    deep(|| {
        let source = "def k = 3\nexport func f() -> u32 => k\ntest \"own\" {\n  def k = 5\n  assert k == 5\n}\n";
        let module = parsed(source);
        let own = build_meta(&module, source, None).unwrap();
        let check = typecheck(&module, Some(&TypecheckOptions { source: Some(Rc::from(source)), ..Default::default() }));
        let given = build_meta(&module, source, Some(&encantis_compiler::meta::MetaOptions { check_result: Some(&check), ..Default::default() })).unwrap();
        assert_eq!(own, given);
        // a use of a def in a function is the module's def, though a test after it declares one of the name
        let defs: Vec<(&str, Option<&str>)> = own.symbols.iter().filter(|s| s.kind == MetaKind::Def).map(|s| (s.def.as_str(), s.value.as_deref())).collect();
        assert_eq!(defs, [("0:4", Some("3")), ("3:6", Some("5"))]);
        assert_eq!(own.hints["1:26"].symbol.map(|s| own.symbols[s].def.as_str()), Some("0:4"));
    });
}

// === formatter.test.ts ===

// Every form generics add: comptime parameters first, in the middle and near
// misses of them; type arguments that are parsed as types and ones that are
// expressions; a type parameter used as a type and passed on.
const GENERICS: &str = r#"type Pt = (q: i32, r: i32)

func max(comptime T: type, a: T, b: T) -> T => if a > b { a } else { b }
func at(xs: []T, comptime T: type, i: u32) -> T => xs.ptr[i]
func head(comptime T: type, xs: []T) -> T => xs.ptr[0]
func both(comptime A: type, comptime B: type, p: (A, B)) -> A => p.0
func bytes(comptime T: type, n: u32) -> u32 => n * sizeof(T)
func fact(comptime T: type, n: T) -> T => if n <= 1 { 1 } else { n * fact(T, n - 1) }
func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) { }

func swap(comptime T: type, a: *mut T, b: *mut T) {
  let tmp = a.*
  a.* = b.*
  b.* = tmp
}

func cast(comptime T: type, p: u32) -> [*]mut T {
  return p as [*]mut T
}

export func a(p: Pt, q: Pt) -> Pt => max(Pt, p, q)
export func b(xs: [][]u8) -> []u8 => head([]u8, xs)
export func c(xs: []*mut Pt) -> *mut Pt => head(*mut Pt, xs)
export func d(xs: []?*Pt) -> ?*Pt => head(?*Pt, xs)
export func e(xs: [][*]u8, ys: []u8#16) -> u8#16 => head(u8#16, ys) + head([*]u8, xs)[0]
export func f(p: (i32, i32), q: (i32, i32)) -> (i32, i32) => max((i32, i32), p, q)
export func g(xs: [][4]u8) -> u32 => bytes([4]u8, xs.len) + max(u32, 1, -2 as u32)
export func h(x: f64) -> f64 => max(x, 0.5) + fact(f64, 3.0)

test "generics" {
  assert max(u32, 1, 2) == 2
  assert max(i64, -1, 5) == 5
  let x = &1:u32
  let y = &2:u32
  swap(x, y)
  swap(u32, x, y)
}
"#;

// Generic types and comptime function parameters: a type function, a type
// applied in every place a type is written, a type that is called, and a
// function passed for a comptime parameter.
const GENERIC_TYPES: &str = r#"func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
func Pair(comptime A: type, comptime B: type) -> type => (first: A, second: B)
export func Slot(comptime K: type) -> type => (used: bool, key: K)

type Bytes = Vec(u8)
global shelf: Vec(u16) = (0 as [*]mut u16, 0, 0)

func last(comptime T: type, v: *Vec(T)) -> T => v.ptr[v.len - 1]
func swapped(comptime A: type, comptime B: type, p: Pair(A, B)) -> Pair(B, A) => Pair(B, A)(p.second, p.first)
func make(comptime T: type, x: i32) -> T => T(x, x)

func sort(comptime T: type, xs: []mut T, comptime before: (T, T) -> bool) {
  if xs.len > 1 && before(xs.ptr[1], xs.ptr[0]) {
    let x = xs.ptr[0]
    xs.ptr[0] = xs.ptr[1]
    xs.ptr[1] = x
  }
}

func ascending(a: i32, b: i32) -> bool => a < b

export func f(v: *mut Vec(u32), p: Pair(u8, Vec(u8)), xs: []mut i32) -> u32 {
  let w: Vec(u8) = Vec(u8)(0 as [*]mut u8, 0, 0)
  let q = Pair(u8, u16)(first: 1, second: 2)
  let r = swapped(Pair(u8, u16)(1, 2))
  sort(xs, ascending)
  sort(i32, xs, ascending)
  return last(v) + last(u32, v) + w.len + sizeof(Vec(Pair(u8, Slot(u8)))) + (v as *Vec(u8)).len + make((i32, i32), 1).0 as u32
}
"#;

// Method calls and functions that share a name: receivers of every kind,
// chains, type arguments after the receiver, and members whose names start
// like a primitive type.
const METHODS: &str = r#"func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)
type Box = (u32s: u32, boolish: bool)

func push(comptime T: type, v: *mut Vec(T), x: T) {
  v.ptr[v.len] = x
  v.len += 1
}

func items(comptime T: type, v: *Vec(T)) -> []T => v.ptr[0..v.len]
func hash(k: u32) -> u32 => k * 0x45d9f3b
func hash(k: []u8) -> u32 => k.len
func i8_le(b: Box) -> u32 => b.u32s
func double(n: u32) -> u32 => n * 2

export "hash_bytes" func hash(k: [*]u8, n: u32) -> u32 => k[0..n].hash()

export func f(v: *mut Vec(u8), b: Box, p: *u8) -> u32 {
  v.push(7)
  v.push(u8, 9)
  let n = v.items().hash().double().min(b.i8_le())
  let m = (5:u32).hash() + (n + 1).double() + v.items().len.double() + p.u32[0] + p.u32-1
  return if b.boolish { n.max(m) } else { v.*.len.hash() }
}

test "methods" {
  assert (3:u32).double() == 6
  assert "four".hash() == 4
}
"#;

// The AST without source positions.
fn shape(source: &str) -> Value {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(o) => {
                o.shift_remove("span");
                o.shift_remove("identSpan");
                o.values_mut().for_each(strip);
            }
            Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut json = module_to_json(&parsed(source));
    strip(&mut json);
    json
}

#[test]
fn formatting_a_second_time_changes_nothing_and_leaves_the_same_program() {
    deep(|| {
        for source in [GENERICS, GENERIC_TYPES, METHODS] {
            let once = format_encantis(source);
            assert_eq!(format_encantis(&once), once);
            assert_eq!(shape(&once), shape(source));
        }
    });
}

#[test]
fn formatter_spacing() {
    // No space comes between a receiver, the dot and the method, nor between
    // the method and its arguments.
    assert_eq!(format_encantis("func f(v:*mut V)->u32=>v . items( ) .hash ( ).min( v.u32s ,2 )\n"), "func f(v:*mut V) -> u32 => v.items().hash().min(v.u32s, 2)\n");

    // No space is put between a generic type's name and its arguments, where
    // one would make the application no application.
    assert_eq!(
        format_encantis("func Vec( comptime T:type )->type=>( ptr:[*]mut T ,len:u32 )\nfunc f(v:*Vec( u32 ))->u32=>Vec(u32)( v.ptr ,0 ).len\n"),
        "func Vec(comptime T:type) -> type => (ptr:[*]mut T, len:u32)\nfunc f(v:*Vec(u32)) -> u32 => Vec(u32)(v.ptr, 0).len\n"
    );

    assert_eq!(format_encantis("func max( comptime   T:type ,a :T)->T=>a\nfunc f(a:i32)->i32=>max (i32 , -a)\n"), "func max(comptime T:type, a:T) -> T => a\nfunc f(a:i32) -> i32 => max(i32, -a)\n");

    // A - is always an operator, and a binary one is printed with spaces: a
    // member and a subtraction after it read apart.
    assert_eq!(
        format_encantis("func f(p:*u8,s:[]u8,x:S)->u32=>p.u32 -1+s.len-1+x.u32_count+(p.u32)-1\n"),
        "func f(p:*u8, s:[]u8, x:S) -> u32 => p.u32 - 1 + s.len - 1 + x.u32_count + (p.u32) - 1\n"
    );
    assert_eq!(format_encantis("func f(p:*u8)->u32=>p.u32-1\n"), "func f(p:*u8) -> u32 => p.u32 - 1\n");
    assert_eq!(format_encantis("func f(a:u32, b:u32)->u32=>a-b\n"), "func f(a:u32, b:u32) -> u32 => a - b\n");

    // comptime is a word of the language, not a name.
    assert_eq!(format_encantis("func f(comptime(T): type) {}\n"), "func f(comptime (T):type) {}\n");
    assert_eq!(format_encantis("func f(comptime[n]u8) {}\n"), "func f(comptime [n]u8) {}\n");
    assert_eq!(format_encantis("func f(computed(T), computed[n]) {}\n"), "func f(computed(T), computed[n]) {}\n");

    assert_eq!(format_line("let  x=1"), "let x = 1");
}

#[test]
fn formatter_keeps_what_types_and_literals_mean() {
    deep(|| {
        // A host type and its optional form are spaced as any type and ?*T are.
        let formatted = format_encantis("type Canvas=host\nglobal c : ?Canvas=0\nfunc f(x :?Canvas ,y:Canvas)->Canvas=>x??y\n");
        assert_eq!(formatted, "type Canvas = host\nglobal c:?Canvas = 0\nfunc f(x:?Canvas, y:Canvas) -> Canvas => x ?? y\n");
        assert_eq!(format_encantis(&formatted), formatted);
        assert_eq!(shape(&formatted), shape("type Canvas = host\nglobal c: ?Canvas = 0\nfunc f(x: ?Canvas, y: Canvas) -> Canvas => x ?? y\n"));

        // Every form of literal is one word, right after the points of a range
        // too, and keeps its spacing.
        let literals = ["0x1F", "0b101", "0o17", "0d1B", "31", "2.5", "1.5e3", "1.0e-12", "6.022E+23", "0x1F:u32", "-1", "-1.5e-10", "n"];
        let mut lines: Vec<String> = literals.iter().flat_map(|n| [format!("let a = p[0..{n}]"), format!("let a = p[{n}..]"), format!("let a = p[..{n}]"), format!("let a = p[{n}..{n}]")]).collect();
        lines.extend(["let f = 1.0e300", "let s = b\"SGk=\" == x\"48 69\"", "let q = t.0.len + t.0.1", "let d = 0d10B + 0o755 * 0b1010"].map(String::from));
        let program = format!("export func f(p: *[64]u8, t: ((*[2]u8, u8), u8), n: u32) {{\n{}}}\n", lines.iter().map(|l| format!("  {l}\n")).collect::<String>());
        let formatted = format_encantis(&program.replace(": ", ":"));
        let all: Vec<&str> = formatted.split('\n').collect();
        assert_eq!(all[1..all.len() - 2].iter().map(|l| l.trim()).collect::<Vec<_>>(), lines);
        assert_eq!(shape(&formatted), shape(&program));

        // A literal in single quotes is codepoints, not a string, and stays as it
        // is written: its quotes, its characters and its escapes.
        let source = "def tab = '\\t'\nfunc f(c:u8)->bool=>c=='a'||c==   '\\''||c=='é'||c=='\\u{e9}'\nfunc g()->i32{\n  let (o,k)='o k'\n  return o -'\\x30'\n}\n";
        let once = format_encantis(source);
        assert_eq!(once, "def tab = '\\t'\nfunc f(c:u8) -> bool => c == 'a' || c == '\\'' || c == 'é' || c == '\\u{e9}'\nfunc g() -> i32 {\n  let (o, k) = 'o k'\n  return o - '\\x30'\n}\n");
        assert_eq!(format_encantis(&once), once);
        assert_eq!(shape(&once), shape(source));

        // A space after b would make the base64 string an identifier and a string.
        let source = "data k = b\"SGVs bG8=\"\ndata h = x\"41 42\"\n";
        assert_eq!(format_encantis(source), source);

        // A ranged type is one word with its bound, a number, a name or the
        // parenthesis of an expression: split at the #, it would not parse.
        let source = "func Ring(comptime n:u32, comptime T:type)->type=>(head:u32#n, count:u32#(n+1), items:*mut [n*2]T, b:[0x10]mut u8)\nfunc f(comptime n:u32, x:*Ring(n*2,u32), y:Ring( 8 ,u32 ), i:u32#16)->u32=>sizeof(Ring(4+4,u32))\n";
        let once = format_encantis(source);
        assert_eq!(
            once,
            "func Ring(comptime n:u32, comptime T:type) -> type => (head:u32#n, count:u32#(n + 1), items:*mut [n * 2]T, b:[0x10]mut u8)\nfunc f(comptime n:u32, x:*Ring(n * 2, u32), y:Ring(8, u32), i:u32#16) -> u32 => sizeof(Ring(4 + 4, u32))\n"
        );
        assert_eq!(format_encantis(&once), once);
        assert_eq!(shape(&once), shape(source));
    });
}

// A string or a template that goes on over lines was formatted line by
// line, but the spaces a line of it ends with, the indentation of the next
// and its blank lines are its text.
#[test]
fn a_string_or_a_template_that_goes_on_over_lines_keeps_its_text() {
    deep(|| {
        let literal = ["\"ab   ", "      ", "", "", "   cd { [ ( // not a comment", "  ef\""];
        let template = ["`x${n}", "    y ${n}   ", "z`"];
        let hex = ["x\"01", "        02 03\""];
        let program = |indent: &dyn Fn(&str) -> String| {
            [
                "export func f(n:u32) -> u32 {".to_string(),
                format!("{} {}", indent("let a ="), literal.join("\n")),
                format!("{} {}.len", indent("let b ="), template.join("\n")),
                format!("{} {}", indent("let c ="), hex.join("\n")),
                indent("return a.len + b + c.len"),
                "}".to_string(),
                String::new(),
            ]
            .join("\n")
        };
        // Up to a literal, and after it, the lines are formatted as any other
        let formatted = format_encantis(&program(&|line| format!("      {}", line.replace(' ', "   "))));
        assert_eq!(formatted, program(&|line| format!("  {line}")));
        assert_eq!(shape(&formatted), shape(&program(&|line| line.to_string())));
        assert_eq!(format_encantis(&formatted), formatted);
    });
}

// Formatted, the source is the expected text, formatting that again changes
// nothing, and it is the same program.
fn formats_to(source: &str, expected: &str) {
    let formatted = format_encantis(source);
    assert_eq!(formatted, expected);
    assert_eq!(format_encantis(&formatted), formatted);
    assert_eq!(shape(&formatted), shape(source));
}

#[test]
fn prefix_operators_in_assertions_stay_next_to_their_operands() {
    deep(|| {
        let source = r#"func ok(x:u32) -> bool => x > 1
func f(n:i32, x:u32) {
  assert ! ok(0)
  assert - n < 1
  assert ~ x != 0
  assert & n != & n
  assert((-n as i64) < 1)
  if true { assert ! ok(0) }
}
test "neg" { assert - 0x10 == -16 }
"#;
        let expected = r#"func ok(x:u32) -> bool => x > 1
func f(n:i32, x:u32) {
  assert !ok(0)
  assert -n < 1
  assert ~x != 0
  assert &n != &n
  assert((-n as i64) < 1)
  if true { assert !ok(0) }
}
test "neg" { assert -0x10 == -16 }
"#;
        formats_to(source, expected);
    });
}

#[test]
fn assert_used_as_an_identifier_keeps_call_and_binary_operator_spacing() {
    deep(|| {
        let source = "func assert(x:i32) -> i32 => x
func f(x:i32) -> i32 => assert(x) - 1
func g(assert:i32, n:i32) -> i32 {
  return
  assert - n
}
func h(assert:i32, n:i32) -> i32 {
  return assert /* subtraction */ - n
}
func i(assert:i32, n:i32) -> i32 {
  let pair = (0,
  assert - n)
  return pair.1
}
";
        assert_eq!(format_encantis(source), source);
        assert_eq!(shape(&format_encantis(source)), shape(source));
    });
}

#[test]
fn block_comments_stay_intact_next_to_assertions_and_their_operators() {
    deep(|| {
        let source = "func f(n:i32) {
  assert /*  gap */ - n < 0
  /* α */ assert - n < 0
  assert - /* operand */ n < 0
  /* assert - n */ let unformatted=1
}
";
        let expected = "func f(n:i32) {
  assert /*  gap */ -n < 0
  /* α */ assert -n < 0
  assert - /* operand */ n < 0
  /* assert - n */ let unformatted=1
}
";
        formats_to(source, expected);
    });
}

#[test]
fn incomplete_blocks_keep_the_gap_after_an_ambiguous_assert_operator() {
    deep(|| {
        let broken = "func f(n:i32) {
  assert !ok(0)
  foo()
  assert -n < 0
  assert &  n != &n
  let =
}
";
        assert_eq!(format_encantis(broken), broken);
        let unclosed = broken.replacen("  let =\n}\n", "", 1);
        assert_eq!(format_encantis(&unclosed), unclosed);
        let complete = broken.replacen("let =", "let x = 1", 1);
        let formatted = format_encantis(&complete);
        assert_eq!(formatted, complete.replacen("&  n", "&n", 1));
        assert_eq!(shape(&formatted), shape(&complete));
    });
}

#[test]
fn unary_spacing_looks_past_inline_comments_while_binary_spacing_stays_binary() {
    deep(|| {
        let source = "func f(n:i32) {
  assert -n == f(1, /* c */ /* d */ -2, /* e */ ! false, /* f */ & &n, n /* g */ -2)
}
";
        let expected = source.replacen("! false", "!false", 1).replacen("/* g */ -2", "/* g */ - 2", 1);
        formats_to(source, &expected);
    });
}

#[test]
fn a_block_comment_closing_before_a_multiline_literal_stays_intact() {
    deep(|| {
        let source = "func f() {\n  /* comment\n  end */ let s = `abc  \ndef`\n  /* next\nend */ let q = \"a\n b\"\n}\n";
        assert_eq!(format_encantis(source), source);
        assert_eq!(shape(&format_encantis(source)), shape(source));
    });
}

#[test]
fn large_blocks_distinguish_assertions_from_continuation_expressions() {
    deep(|| {
        let calls = "  foo()\n".repeat(300);
        let source = format!(
            "func f(n:i32, assert:i32) {{
{calls}  if true {{
    assert & n != 0
  }}
  assert - n < 0
  break
  assert - n < 1
  return n
  assert - n < 2
  let n = assert
  assert - n < 3
  let size = sizeof /* data size */ data
  assert - n < 4
  let negated = -1
  assert - n < 5
  let ranged = n as u32#assert
  assert - n < 6
  let other = n ??
  assert &n
  let cell = p. *
  assert & n != 0
  assert assert &n
  defer /* continuation */
  assert -n
}}
func arms(n:i32, assert:i32) -> i32 {{
{calls}  return match n {{ 1 => assert -n, _ => n }}
}}
"
        );
        let expected = source
            .replace("assert & n", "assert &n")
            .replace("assert - n <", "assert -n <")
            .replacen("  assert &n\n", "    assert & n\n", 1)
            .replacen("assert assert &n", "assert assert & n", 1)
            .replacen("p. *", "p.*", 1)
            .replacen("  assert -n\n", "  assert - n\n", 1)
            .replacen("=> assert -n", "=> assert - n", 1);
        formats_to(&source, &expected);
    });
}

#[test]
fn comments_with_more_text_than_a_probe_can_use_do_not_change_its_classification() {
    deep(|| {
        let padding = "words not code ".repeat(300);
        let source = format!(
            "func f(n:i32, assert:i32) {{
  /* {padding} */
  let name = assert
  assert - n < 0
  return /* continuation */
  assert -n
}}
"
        );
        let expected = source.replacen("assert - n < 0", "assert -n < 0", 1).replacen("  assert -n\n", "  assert - n\n", 1);
        formats_to(&source, &expected);
    });
}

#[test]
fn an_optional_type_keeps_its_question_mark_against_what_it_makes_optional() {
    let source = "func first(paths:[] ? []u8, p:? *u32, q:[*]?[]u8, s:[]? Pt)->? []u8 {\n  return paths[0] ?? 0\n}\n";
    let once = format_encantis(source);
    assert_eq!(once, "func first(paths:[]?[]u8, p:?*u32, q:[*]?[]u8, s:[]?Pt) -> ?[]u8 {\n  return paths[0] ?? 0\n}\n");
    assert_eq!(format_encantis(&once), once);
}

#[test]
fn after_an_index_a_keyword_is_spaced_after_a_type_it_is_not() {
    let source = "func f(xs:[]u8, p:[*]u8, i:u32, a:[]mut u8)->[]*[!]u8 {\n  a[0] = xs[i]as u8\n  let q = p[..i]when i > 0\n  let t = xs[0] * xs[1] + a[i]*2\n  return 0\n}\n";
    let once = format_encantis(source);
    assert_eq!(once, "func f(xs:[]u8, p:[*]u8, i:u32, a:[]mut u8) -> []*[!]u8 {\n  a[0] = xs[i] as u8\n  let q = p[..i] when i > 0\n  let t = xs[0] * xs[1] + a[i] * 2\n  return 0\n}\n");
    assert_eq!(format_encantis(&once), once);
}

#[test]
fn sizeof_is_written_as_a_call() {
    assert_eq!(format_encantis("def n = sizeof ( u32 ) + sizeof(u8)\n"), "def n = sizeof(u32) + sizeof(u8)\n");
}

#[test]
fn a_comment_after_code_keeps_the_spaces_before_it() {
    let source = "global top:u32 = 0      // aligned\nglobal n:u32 = 0 // one\nglobal k:u32 = 0  // two\n";
    assert_eq!(format_encantis(source), source);
}

#[test]
fn a_line_that_goes_on_with_an_operator_is_one_level_in() {
    let source = "func f(a:u32, b:u32) -> u32 {\n  return (a << 8)\n| b\n    | 1\n}\nfunc g(a:bool, b:bool) -> bool => a\n&& b\n";
    let once = format_encantis(source);
    assert_eq!(once, "func f(a:u32, b:u32) -> u32 {\n  return (a << 8)\n    | b\n    | 1\n}\nfunc g(a:bool, b:bool) -> bool => a\n  && b\n");
    assert_eq!(format_encantis(&once), once);
}

#[test]
fn an_arrow_body_on_the_next_line_is_one_level_in() {
    let source = "func f(a:u32) -> u32 =>\na * 2\nfunc g(a:u32) -> u32 {\n  let b = a +\n  1\n  return b\n}\n";
    let once = format_encantis(source);
    assert_eq!(once, "func f(a:u32) -> u32 =>\n  a * 2\nfunc g(a:u32) -> u32 {\n  let b = a +\n    1\n  return b\n}\n");
    assert_eq!(format_encantis(&once), once);
}

// The TypeScript formatter on every .ents file git tracks, as
// crates/tools/fmt-oracle.ts recorded it in tests/fixtures/fmt.jsonl:
//
//   bun crates/tools/fmt-oracle.ts
//
// A file that is no longer the text that was recorded (or is gone) is not
// compared: it is listed, to be recorded again.
#[test]
fn formatter_is_the_typescript_one_on_the_repository() {
    use sha2::{Digest, Sha256};
    deep(|| {
        let repo = repo();
        let sha256 = |text: &str| -> String { Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect() };
        let fixture = std::fs::read_to_string(format!("{repo}/crates/encantis-compiler/tests/fixtures/fmt.jsonl")).unwrap();
        let (mut compared, mut stale, mut different) = (0, Vec::new(), Vec::new());
        for line in fixture.lines() {
            let record: Value = serde_json::from_str(line).unwrap();
            let file = record["file"].as_str().unwrap();
            let source = std::fs::read_to_string(format!("{repo}/{file}")).ok().filter(|source| sha256(source) == record["sha256"]);
            let Some(source) = source else {
                stale.push(file.to_string());
                continue;
            };
            compared += 1;
            let formatted = format_encantis(&source);
            if sha256(&formatted) == record["out"] {
                continue;
            }
            // Where the two first part
            let wanted = match (&record["out"], record["text"].as_str()) {
                (Value::String(_), Some(text)) => text.to_string(),
                (Value::String(_), None) => source.clone(),
                (threw, _) => format!("{threw}"),
            };
            let at = formatted.split('\n').zip(wanted.split('\n')).position(|(a, b)| a != b).unwrap_or(0);
            let line_of = |text: &str| text.split('\n').nth(at).unwrap_or("").to_string();
            different.push(format!("{file}:{}\n  rust {:?}\n  ts   {:?}", at + 1, line_of(&formatted), line_of(&wanted)));
        }
        if !stale.is_empty() {
            println!("not the text recorded, so not compared (`bun crates/tools/fmt-oracle.ts` records them again):\n  {}", stale.join("\n  "));
        }
        println!("{compared} files compared, {} differ", different.len());
        assert!(different.is_empty(), "{} files are formatted otherwise than TypeScript formats them:\n\n{}", different.len(), different.join("\n\n"));
        assert!(compared > 150, "only {compared} files compared: record the fixture again");
    });
}

// === comments.test.ts ===

#[test]
fn extract_comments_line_comments() {
    let comments = extract_comments("// hello");
    assert_eq!(comments.len(), 1);
    let c = &comments[0];
    assert_eq!((c.text.as_str(), c.line, c.col, c.end_line, c.kind), ("hello", 0, 0, 0, CommentKind::Line));

    let comments = extract_comments("  // indented");
    assert_eq!((comments.len(), comments[0].text.as_str(), comments[0].col), (1, "indented", 2));

    let comments = extract_comments("// first\n// second");
    assert_eq!(comments.iter().map(|c| (c.text.as_str(), c.line)).collect::<Vec<_>>(), [("first", 0), ("second", 1)]);

    let comments = extract_comments("let x = 1 // comment");
    assert_eq!((comments.len(), comments[0].text.as_str(), comments[0].col), (1, "comment", 10));

    let comments = extract_comments("//");
    assert_eq!((comments.len(), comments[0].text.as_str()), (1, ""));
}

#[test]
fn extract_comments_block_comments() {
    let comments = extract_comments("/* hello */");
    assert_eq!(comments.len(), 1);
    let c = &comments[0];
    assert_eq!((c.text.as_str(), c.line, c.col, c.end_line, c.kind), ("hello", 0, 0, 0, CommentKind::Block));

    let comments = extract_comments("/* line 1\nline 2\nline 3 */");
    assert_eq!(comments.len(), 1);
    let c = &comments[0];
    assert_eq!((c.text.as_str(), c.line, c.end_line, c.kind), ("line 1\nline 2\nline 3", 0, 2, CommentKind::Block));

    // Text is trimmed, so leading/trailing whitespace removed
    let comments = extract_comments("/**\n * doc comment\n */");
    assert_eq!((comments.len(), comments[0].text.as_str()), (1, "*\n * doc comment"));

    let comments = extract_comments("/**/");
    assert_eq!((comments.len(), comments[0].text.as_str()), (1, ""));

    let comments = extract_comments("let /* inline */ x = 1");
    assert_eq!((comments.len(), comments[0].text.as_str(), comments[0].col), (1, "inline", 4));
}

#[test]
fn extract_comments_mixed_and_edge_cases() {
    let comments = extract_comments("// line comment\n/* block comment */\nlet x = 1 // trailing");
    assert_eq!(comments.iter().map(|c| c.kind).collect::<Vec<_>>(), [CommentKind::Line, CommentKind::Block, CommentKind::Line]);

    let comments = extract_comments("/* first */ // second");
    assert_eq!(comments.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["first", "second"]);

    assert!(extract_comments("").is_empty());
    assert!(extract_comments("let x = 1\nlet y = 2").is_empty());
    // division is not a comment
    assert!(extract_comments("let x = 1 / 2").is_empty());
    // unclosed block comment goes to end
    let comments = extract_comments("/* unclosed");
    assert_eq!((comments.len(), comments[0].text.as_str()), (1, "unclosed"));
}

#[test]
fn find_doc_comment_cases() {
    let doc = |source: &str, line: usize| find_doc_comment(&extract_comments(source), line);
    assert_eq!(doc("// This is a doc comment\nfunc foo() {}", 1).as_deref(), Some("This is a doc comment"));
    assert_eq!(doc("// Line 1\n// Line 2\n// Line 3\nfunc foo() {}", 3).as_deref(), Some("Line 1\nLine 2\nLine 3"));
    assert!(doc("/**\n * Block doc comment\n */\nfunc foo() {}", 3).expect("a doc comment").contains("Block doc comment"));
    // no doc comment with gap: func is on line 2
    assert_eq!(doc("// This comment\n\nfunc foo() {}", 2), None);
    assert_eq!(find_doc_comment(&[], 0), None);
    // comment after declaration is ignored
    assert_eq!(doc("func foo() {}\n// This is not a doc comment", 0), None);
    // finds doc for declaration not on first line
    assert_eq!(doc("let x = 1\n\n// Doc for bar\nfunc bar() {}", 3).as_deref(), Some("Doc for bar"));
    // ignores unrelated comments
    let source = "// Comment for foo\nfunc foo() {}\n\n// Comment for bar\nfunc bar() {}";
    assert_eq!(doc(source, 1).as_deref(), Some("Comment for foo"));
    assert_eq!(doc(source, 4).as_deref(), Some("Comment for bar"));
}
