//! Encantis syntax: the lexer, the error-tolerant parser and the lossless
//! syntax tree (docs/compiler-design.md, section 4).
//!
//! `parse(text, Rule::Module)` gives a rowan green tree that holds every byte
//! of the text, and the syntax errors found. A syntax error does not stop the
//! parse: what could not be read is an `ERROR` node and the rest of the file
//! is still a tree. `ast` has typed views of the nodes.

pub mod ast;
pub mod kind;
pub mod lexer;
pub mod line_index;
mod parser;

pub use kind::{SyntaxElement, SyntaxKind, SyntaxNode, SyntaxToken};
pub use line_index::{LineCol, LineIndex};
pub use parser::{parse, Parse, Rule, SyntaxError, MAX_NESTING};
pub use rowan::{GreenNode, TextRange, TextSize};

/// Prints a tree as an indented list of its nodes and tokens, for tests and
/// for `ents ast`
pub fn debug_tree(node: &SyntaxNode) -> String {
    let mut out = String::new();
    for event in node.preorder_with_tokens() {
        match event {
            rowan::WalkEvent::Enter(element) => {
                let depth = element.ancestors().count() - 1;
                let indent = "  ".repeat(depth);
                match element {
                    rowan::NodeOrToken::Node(n) => out.push_str(&format!("{indent}{:?}@{:?}\n", n.kind(), n.text_range())),
                    rowan::NodeOrToken::Token(t) => {
                        if !t.kind().is_trivia() {
                            out.push_str(&format!("{indent}{:?}@{:?} {:?}\n", t.kind(), t.text_range(), t.text()));
                        }
                    }
                }
            }
            rowan::WalkEvent::Leave(_) => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::AstNode;

    fn errors(text: &str) -> Vec<String> {
        parse(text, Rule::Module).errors.iter().map(|e| format!("{}: {}", u32::from(e.range.start()), e.message)).collect()
    }

    #[test]
    fn the_tree_holds_every_byte() {
        let text = "// c\nfunc add(a: i32, b: i32) -> i32 {\n  return a + b * 2\n}\n";
        let parse = parse(text, Rule::Module);
        assert_eq!(parse.errors, []);
        assert_eq!(parse.syntax().text().to_string(), text);
    }

    #[test]
    fn a_syntax_error_is_a_node_and_the_rest_is_parsed() {
        let text = "func f() -> u32 {\n  return 1 /* a /* b */ c? */\n}\nfunc g() => 2\n";
        let parse = parse(text, Rule::Module);
        assert_eq!(parse.syntax().text().to_string(), text);
        assert!(!parse.errors.is_empty());
        // The ? at line 2, col 44 (1-based) is the first error
        assert_eq!(u32::from(parse.errors[0].range.start()), 18 + 25);
        let file = ast::SourceFile::cast(parse.syntax()).unwrap();
        assert_eq!(file.decls().count(), 2);
    }

    #[test]
    fn precedence() {
        let parse = parse("a + b * c == d && !e", Rule::Expr);
        assert_eq!(parse.errors, []);
        let tree = debug_tree(&parse.syntax());
        assert!(tree.contains("BIN_EXPR"), "{tree}");
    }

    #[test]
    fn nesting_is_bounded() {
        let deep = format!("func f() => {}1{}", "(".repeat(200), ")".repeat(200));
        let e = errors(&deep);
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].contains("nested more than 128 deep"));
        // A long chain is no nesting
        let chain = format!("func f() => 1{}", " + 1".repeat(20000));
        assert_eq!(errors(&chain), Vec::<String>::new());
    }

    #[test]
    fn whole_grammar_samples_parse() {
        let samples = [
            "import \"env\" \"log\" func log(msg: []u8)",
            "import \"wasi\" (\n \"fd_write\" func fd_write(fd: i32, iovs: [][]u8, n: *mut u32) -> i32\n \"x\" global x: i32\n)",
            "export \"_start\" func main() { }",
            "export memory 1 2",
            "func divmod(a: i32, b: i32) -> (q: i32, r: i32) { q = a / b\n r = a % b }",
            "func negate i32 -> i32 => 0",
            "func max(comptime T: type, a: T, b: T) -> T => if a > b { a } else { b }",
            "func Vec(comptime T: type) -> type => (ptr: [*]mut T, len: u32, cap: u32)",
            "type P = (x: f64, y: f64)\ntype C = host\ntype F = (i32, i32) -> i32\ntype B = *[2x3]i32",
            "enum Shape { Empty, Circle(r: f64), Rect(w: f64, h: f64) }",
            "def pi = 3.14159:f64\ndata buf = mut [0:u8; 1024]\nglobal counter: i32 = 0",
            "test \"g\" { def k = 1\n func t(x: u32) -> u32 => x\n test \"inner\" { assert t(k) == 1 } }",
            "func f(xs: []u32) -> (s: u32) { for i, x in xs { s += x }\n while s > 1 { s >>= 1 }\n loop { break when s == 0 } }",
            "func g(p: *mut u8, r: u32#16, n: u32#(4 + 4)) { p.* = 1\n let (a, b) = (1, 2)\n let q, w = (3, 4)\n set (a, b) = (b, a) }",
            "func h(x: i32) -> u32 => match x { -1 => 4\n 0 => 1\n 1, 2 => 3\n _ => { 5 } }",
            "func k(c: Shape) -> f64 => if let Circle(r) = c { r } elif let Rect(w:, h: hh) = c { w * hh } else => 0.0",
            "func m(xs: []u8) -> u8 => xs[1..] ?? 0",
            "func n() => max(u32, 1, 2) + head([]u8, xs) + apply((u32) -> u32, f) + Vec(u32)(p, 0, 16).len",
            "func o() => `a ${b} c` + sizeof(u64) + sizeof data + x.u32[0] + t.0 + -5:u8 + 'ok'.1 + (x:, y: 2).y",
        ];
        for sample in samples {
            let parse = parse(sample, Rule::Module);
            assert_eq!(parse.errors, [], "{sample}\n{}", debug_tree(&parse.syntax()));
        }
    }
}
