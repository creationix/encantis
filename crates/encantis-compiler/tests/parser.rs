//! The parser's own errors and corners: what `parser.ts` says itself (the
//! comparison with the TypeScript parser on whole files is
//! `crates/tools/parser-oracle.ts`).

use encantis_compiler::ast::*;
use encantis_compiler::ast_json::{module_to_json, module_to_spec_json};
use encantis_compiler::parser::{nesting, parse, ParseOptions, ParseResult, MAX_NESTING};
use serde_json::json;

fn module(source: &str) -> ParseResult {
    parse(source, &ParseOptions::default())
}

fn rule(source: &str, rule: &str) -> ParseResult {
    parse(source, &ParseOptions { file_path: None, start_rule: Some(rule.into()) })
}

// The parser recurses as deep as the source nests: more than a test's thread has.
fn deep(test: fn()) {
    std::thread::Builder::new().stack_size(256 << 20).spawn(test).unwrap().join().unwrap();
}

#[test]
fn a_syntax_error_is_ohms() {
    let result = module("func f() {\n  let a = \n}\n");
    assert!(result.module.is_none());
    let error = &result.errors[0];
    assert_eq!(error.span, Span::new(22, 23));
    // The list is Ohm's, in Ohm's order
    let expected = r#""a".."z", "false", "true", "'", "b\"", "x\"", "\"", a digit, "0d", "0o", "0b", "0x", "-", "A".."Z", "(", "sizeof", "[", "`", "match", "if", "mut", "&", "~", or "!""#;
    assert_eq!(error.message, format!("Line 3, col 1:\n  2 |   let a = \n> 3 | }}\n      ^\n  4 | \nExpected {expected}"));
    assert_eq!(error.short_message, format!("Line 3, col 1: expected {expected}"));
    assert_eq!(error.expected, vec![expected.to_string()]);

    let result = module("func f() => 1 2");
    assert!(result.errors[0].short_message.starts_with("Line 1, col 15: expected end of input, \"test\", \"memory\","));
    assert!(result.errors[0].short_message.ends_with("\"||\", \"&&\", or \"??\""));
}

#[test]
fn function_syntax_of_other_languages_gets_a_sentence() {
    let message = |source: &str| module(source).errors[0].short_message.clone();
    assert!(message("func f() => xs.any(|x| x > 1)").starts_with("there are no lambdas"));
    assert!(message("func f() { let g = x => x }").starts_with("there are no lambdas"));
    assert!(message("fn twice(x: u32) => x").starts_with("a function is declared with func"));
    assert!(message("func f() => xs.any(func(x: i32) => x)").starts_with("a function is not a value"));
    assert!(message("func f() {\n  export func g() => 1\n}").starts_with("export is written at module level"));
    let unclosed = module("func f() {\n  let a = 1\n\nfunc g() => 2\n");
    assert_eq!(
        unclosed.errors[0].message,
        "Line 4, col 1:\n  3 | \n> 4 | func g() => 2\n      ^\n  5 | \nExpected \"}\": the body that starts at line 1 does not end before this declaration"
    );
    assert_eq!(unclosed.errors[0].span, Span::new(24, 25));
    assert_eq!(unclosed.errors[0].expected, vec!["\"}\"".to_string()]);
}

#[test]
fn literals_the_language_does_not_have() {
    let error = |source: &str| module(source).errors[0].clone();
    let e = error("func f() => ''");
    assert_eq!(
        e.message,
        "Line 1, col 13: '' holds no character: write one or more between single quotes, or \"\" for an empty string"
    );
    assert_eq!((e.span, e.expected.len()), (Span::new(12, 14), 0));
    assert_eq!(error("func f() => \"\\u{110000}\"").short_message, "\\u{110000} is not a character: the last codepoint is \\u{10FFFF}");
    assert_eq!(
        error("func f() => \"\\u{D800}\"").short_message,
        "\\u{D800} is not a character: D800 to DFFF are UTF-16 surrogates, not codepoints"
    );
    assert_eq!(error("import \"a\\x80\" \"f\" func f()").short_message, "a module an import names is UTF-8 text: \\x80 is no character of it");
    assert_eq!(error("func f() => mut x").short_message, "mut goes before a literal (an array, a string or a tuple), not before x");
    assert_eq!(
        error("func f() => mut \"ab\".fill(1)").short_message,
        "mut goes on the literal itself: write (mut \"ab\").fill(1)"
    );
    assert_eq!(
        error("export func (a: i32) => a").message,
        "Internal parser error: Cannot export anonymous function without explicit name"
    );
}

#[test]
fn nesting_has_a_limit() {
    deep(|| {
        let nested = |n: usize| format!("func f() => {}1{}", "(".repeat(n), ")".repeat(n));
        assert!(module(&nested(MAX_NESTING)).errors.is_empty());
        let result = module(&nested(MAX_NESTING + 1));
        assert_eq!(
            result.errors[0].message,
            "Line 1, col 141: nested more than 128 deep: brackets, and prefixes such as -, * and [], nest 128 deep at most"
        );
        assert_eq!(result.errors[0].short_message, "nested more than 128 deep");
        assert_eq!(result.errors[0].span, Span::new(140, 141));
        assert_eq!(nesting("f(-*[]x, [1, (2)])", None).deepest, 4);
        assert!(nesting(&nested(3), Some(2)).over.is_some());
    });
}

#[test]
fn offsets_count_utf16_code_units() {
    // 😀 is two code units and é one, whatever their UTF-8 is
    let result = module("#!shebang é\ndata s = \"😀é\"\nfunc f() => s");
    let module = result.module.unwrap();
    assert_eq!(module.span, Span::new(12, 40));
    let Declaration::Data(data) = &module.decls[0] else { panic!() };
    assert_eq!(data.value.span(), Span::new(21, 26));
    let Expr::Literal(literal) = &data.value else { panic!() };
    assert_eq!(literal.value, LiteralValue::String { bytes: "😀é".as_bytes().into() });
    assert_eq!(literal.data_id.get(), Some(21));
    assert_eq!(module.decls[1].span(), Span::new(27, 40));
}

#[test]
fn a_def_is_put_in_where_it_is_named() {
    let result = module("def n: u8 = 4\nfunc f() => -n\ntest { def m = 1\n assert m == n }\nfunc g() => m");
    let module = result.module.unwrap();
    assert_eq!(
        module.def_uses,
        vec![DefUse { decl: 0, at: 27 }, DefUse { decl: 36, at: 54 }, DefUse { decl: 0, at: 59 }]
    );
    let json = module_to_spec_json(&module);
    // -n is (-4: u8), one node with the literal negated
    assert_eq!(
        json["decls"][1]["body"]["expr"],
        json!({
            "kind": "AnnotationExpr",
            "expr": { "kind": "LiteralExpr", "value": { "kind": "int", "value": "-4", "radix": 10 }, "dataId": 12 },
            "type": { "kind": "PrimitiveType", "name": "u8" },
        })
    );
    // m is the test's: after it, the name is a name
    assert_eq!(json["decls"][3]["body"]["expr"], json!({ "kind": "IdentExpr", "name": "m" }));
}

#[test]
fn the_json_is_typescripts() {
    let result = module("func f(xs: [*]mut u8) => (mut \"hi\", 1.5, 2.0, x\"00ff\")");
    let json = module_to_json(&result.module.unwrap());
    // Each property in the order the TypeScript actions write it
    assert_eq!(
        serde_json::to_string(&json["decls"][0]["signature"]["input"]["fields"][0]["type"]).unwrap(),
        r#"{"kind":"IndexedType","element":{"kind":"PrimitiveType","name":"u8","span":{"start":18,"end":20}},"size":null,"specifiers":[],"mutable":true,"span":{"start":11,"end":20},"manyPointer":true}"#
    );
    let elements = &json["decls"][0]["body"]["expr"]["elements"];
    assert_eq!(
        serde_json::to_string(&elements[0]["value"]).unwrap(),
        r#"{"kind":"LiteralExpr","value":{"kind":"string","bytes":{"0":104,"1":105}},"span":{"start":30,"end":34},"mut":true}"#
    );
    assert_eq!(serde_json::to_string(&elements[1]["value"]["value"]).unwrap(), r#"{"kind":"float","value":1.5}"#);
    assert_eq!(serde_json::to_string(&elements[2]["value"]["value"]).unwrap(), r#"{"kind":"float","value":2}"#);

    let result = module("func f() => (\"hi\", x\"00ff\")");
    let json = module_to_spec_json(&result.module.unwrap());
    let elements = &json["decls"][0]["body"]["expr"]["elements"];
    assert_eq!(elements[0]["value"]["value"], json!({ "kind": "string", "bytes": "hi" }));
    assert_eq!(elements[1]["value"]["value"], json!({ "kind": "string", "bytes": "x\"00ff\"" }));
}

#[test]
fn a_parse_starts_from_any_rule() {
    let result = rule(" 1 + 2 ", "Expr");
    let Some(encantis_compiler::parser::Node::Expr(Expr::Binary(sum))) = &result.node else { panic!("{result:?}") };
    assert_eq!((sum.op, sum.span), (BinaryOp::Add, Span::new(1, 6)));
    assert!(matches!(rule("[]mut u8", "Type").node, Some(encantis_compiler::parser::Node::Type(Type::Indexed(_)))));
    assert!(matches!(rule("abc", "ident").node, Some(encantis_compiler::parser::Node::Str(s)) if s == "abc"));
    // A lexical rule skips no whitespace
    assert_eq!(rule(" abc", "ident").errors[0].short_message, "Line 1, col 1: expected \"a\"..\"z\"");
    assert_eq!(rule("1", "NoSuchRule").errors[0].message, "Rule NoSuchRule is not declared in grammar Encantis");
}
