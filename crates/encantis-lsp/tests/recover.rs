// What is left out of text that does not parse for the rest to parse.
// (packages/lsp/src/recover.test.ts)

use encantis_compiler::ast::{Declaration, ExportItem};
use encantis_compiler::parser::{parse, ParseOptions};
use encantis_lsp::recover::recover_parse;
use encantis_lsp::text::Text;

// The names of the declarations that parse, and what was left out
fn recovered(text: &str) -> Option<(Vec<String>, Vec<String>)> {
    let source = Text::new(text);
    let result = recover_parse(&source, &|t| parse(t, &ParseOptions::default()), None)?;
    // Every offset of the rest is where it is in the text.
    assert_eq!(result.text.len(), source.len());
    assert_eq!(result.text.str.split('\n').count(), text.split('\n').count());
    let declared = result
        .module
        .decls
        .iter()
        .map(|decl| {
            let func = match decl {
                Declaration::Func(f) => Some(f),
                Declaration::Export(e) => match &e.item {
                    ExportItem::Func(f) => Some(f),
                    _ => None,
                },
                _ => None,
            };
            match func {
                Some(f) => f.ident.as_ref().map(|i| i.to_string()).unwrap_or_default(),
                None => match decl {
                    Declaration::Export(e) => e.item.kind().to_string(),
                    other => other.kind().to_string(),
                },
            }
        })
        .collect();
    Some((declared, result.left_out.iter().map(|span| source.slice(span.start as usize, span.end as usize)).collect()))
}

fn expect(text: &str, declared: &[&str], left_out: &[&str]) {
    let (d, l) = recovered(text).unwrap_or_else(|| panic!("nothing recovered of {text:?}"));
    assert_eq!(d, declared, "declared in {text:?}");
    assert_eq!(l, left_out, "left out of {text:?}");
}

const B: &str = "func b() -> u32 => 2\n";
const F: &str = "export func f() -> u32 => b()\n";

#[test]
fn a_line_between_declarations_is_left_out() {
    expect(&format!("func a() -> u32 => 1\n{B}{F}let = \n"), &["a", "b", "f"], &["let = \n"]);
    expect(&format!("func a() -> u32 => 1\n}}\n{B}"), &["a", "b"], &["}\n"]);
    expect(&format!("fucn a() -> u32 => 1\n{B}{F}"), &["b", "f"], &["fucn a() -> u32 => 1\n"]);
}

// Where the parser read on into the line, the line goes on with the
// declaration before it: without the line that one would be another
// (k = 1 where the text says 1 + 2 and more), so it is left out with it.
#[test]
fn a_line_that_goes_on_with_the_declaration_before_it_is_left_out_with_that() {
    expect(&format!("def k = 1\n  + 2 3\n{B}{F}"), &["b", "f"], &["def k = 1\n  + 2 3\n"]);
    expect(&format!("func a() -> u32 => 1\n  + 2 3\n{B}"), &["b"], &["func a() -> u32 => 1\n  + 2 3\n"]);
    // A line before the first declaration goes on with none.
    expect(&format!("  2 3\n{B}"), &["b"], &["  2 3\n"]);
}

#[test]
fn a_declaration_that_does_not_end_or_is_broken_inside_is_left_out() {
    expect(&format!("func a() -> u32 {{\n  let x = 1\n\n{B}{F}"), &["b", "f"], &["func a() -> u32 {\n  let x = 1\n\n"]);
    // The functions after one that does not end parse as nested functions
    // in its body, and the parser stops at the end of the text.
    expect(&format!("func a() -> u32 {{\n  let x = 1\n\n{B}"), &["b"], &["func a() -> u32 {\n  let x = 1\n\n"]);
    expect(&format!("func a() -> u32 {{\n  let x = \n  return 1\n}}\n{B}{F}"), &["b", "f"], &["func a() -> u32 {\n  let x = \n  return 1\n}\n"]);
    expect(&format!("func a( -> u32 => 1\n{B}"), &["b"], &["func a( -> u32 => 1\n"]);
    expect(&format!("func a() -> u32 => 1\nexport func f() -> u32 {{\n  return a(\n}}\n{B}"), &["a", "b"], &["export func f() -> u32 {\n  return a(\n}\n"]);
    expect(&format!("func a() -> u8 => ''\n{B}"), &["b"], &["func a() -> u8 => ''\n"]);
}

// A literal or a comment that is not closed runs on over the rest: the
// parser stops at the end of the text, or past the next quote of its kind.
#[test]
fn a_literal_or_a_comment_that_is_not_closed_is_left_out_with_its_declaration() {
    for open in ["\"abc", "`abc", "'x", "1 /* x"] {
        expect(&format!("func a() -> u32 => {open}\n{B}{F}"), &["b", "f"], &[&format!("func a() -> u32 => {open}\n")]);
    }
    expect(&format!("func a() -> []u8 => \"abc\n{B}func c() -> []u8 => \"c\"\n{F}"), &["b", "c", "f"], &["func a() -> []u8 => \"abc\n"]);
}

// The grammar lets a string go on over lines: one written whole before
// the place the parser stopped was taken for a quote not closed, and its
// declaration was left out too.
#[test]
fn a_string_over_lines_that_is_closed_is_not_left_out() {
    expect(&format!("data msg = \"two\nlines\"\n{B}func a( \n"), &["DataDecl", "b"], &["func a( \n"]);
    expect(&format!("data q = 'x\ny'\n{B}{F}let = \n"), &["DataDecl", "b", "f"], &["let = \n"]);
}

#[test]
fn each_place_that_does_not_parse_is_left_out() {
    expect(&format!("func a() -> u32 => \n{B}func c( => 3\n{F}"), &["b", "f"], &["func a() -> u32 => \n", "func c( => 3\n"]);
}

// A line of a template's text can start like a declaration.
#[test]
fn what_looks_like_a_declaration_in_a_template_is_its_text() {
    expect("func a() -> [][]u8 => `x\nfunc b() -> u32 => 2\n` + \nfunc c() -> u32 => 3\n", &["c"], &["func a() -> [][]u8 => `x\nfunc b() -> u32 => 2\n` + \n"]);
}

#[test]
fn text_that_parses_is_as_it_is() {
    expect(&format!("{B}{F}"), &["b", "f"], &[]);
}
