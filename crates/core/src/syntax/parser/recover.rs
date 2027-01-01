//! A text that does not parse, read as far as it does: for an editor, where
//! one line is being written and the rest still means what it did.
//!
//! The parser goes on after what it cannot read, by one rule: **what does not
//! read ends before the next line that is indented no deeper than the line
//! it starts on.** A line as deep as that one belongs to it still where it
//! starts with a closing bracket, `elif` or `else`. So a statement is lost
//! alone, and a declaration only where what is before its body is wrong. A
//! block that is not closed ends by the same rule, before a line as far out
//! as the statement that holds it.
//!
//! That line is looked for in the text and not among the tokens, and the text
//! is read afresh from there: a quote or a `/*` that is not closed yet runs on
//! to the next one, over everything between.
//!
//! What parses needs no rule and is read as it is, however it is laid out:
//! only a declaration that does not parse is read this way.

use super::super::lexer::lex_noting;
use super::*;

/// A source text as far as it reads.
#[derive(Debug, Default)]
pub struct Reading {
    /// What reads. What does not is `broken` in the list it stands in.
    pub ast: Ast,
    /// The error `parse` gives. The tree is whole all the same where the
    /// language refuses something that reads (`12a`).
    pub error: Option<SyntaxError>,
    /// Its words and signs, and the comments between them
    pub tokens: Vec<Token>,
    pub comments: Vec<Span>,
}

/// Reads a source text, for an editor.
pub fn read(source: &str) -> Reading {
    let source = &*without_shebang(source);
    let error = match parse(source) {
        Ok(ast) => {
            let mut comments = Vec::new();
            let tokens = lex_noting(source, |comment| comments.push(comment));
            return Reading { ast, tokens, comments, error: None };
        }
        Err(error) => Some(error),
    };
    if source.len() >= u32::MAX as usize {
        return Reading { error, ..Reading::default() };
    }
    let mut p = Parser::new(source);
    let (decls, broken) = p.that_read(Parser::decl_that_reads, |p| p.kind() == Tok::Eof);
    // (each part that is read afresh has its own)
    let (mut comments, mut from) = (Vec::new(), 0);
    for to in p.cuts.into_iter().chain([source.len()]) {
        lex_noting(&source[from..to], |comment| comments.push(Span::new(comment.start + from as u32, comment.end + from as u32)));
        from = to;
    }
    Reading { ast: Ast { decls, broken, ..p.ast }, error, tokens: p.tokens, comments }
}

impl Parser<'_> {
    /// A declaration as it is, and where it does not parse, with the blocks
    /// in it read as far as they do.
    fn decl_that_reads(&mut self) -> PResult<Decl> {
        if let Some(whole) = self.whole(Self::decl) {
            return Ok(whole);
        }
        // (what an expression is at a place is another thing now)
        self.forget();
        self.lenient = true;
        let read = self.whole(Self::decl);
        self.lenient = false;
        self.forget();
        read.ok_or(Fail)
    }

    /// The items of a block or a test, as far as they read.
    pub(super) fn items_that_read(&mut self, item: fn(&mut Self) -> PResult<StmtId>) -> (Vec<StmtId>, Vec<Span>) {
        let holder = self.margin;
        let outside = |p: &Self| {
            let margin = p.margin_at(p.span().start);
            p.tok().newline_before && (margin < holder || margin == holder && !p.at(P::RBrace))
        };
        let read = self.that_read(item, |p| p.kind() == Tok::Eof || p.at(P::RBrace) || outside(p));
        if self.at(P::RBrace) && !outside(self) {
            self.bump();
        }
        self.margin = holder;
        read
    }

    /// The items up to where `done` says they end, and the places of what
    /// does not read among them.
    fn that_read<T>(&mut self, item: fn(&mut Self) -> PResult<T>, done: impl Fn(&Self) -> bool) -> (Vec<T>, Vec<Span>) {
        // Each with where it starts, and whether a line starts there
        let mut items: Vec<(T, u32, bool)> = Vec::new();
        let mut broken = Vec::new();
        while !done(self) {
            let mut from = self.span().start;
            let mut first = self.tok().newline_before && !self.runs_on(self.line_of(from as usize), self.pos);
            self.margin = self.margin_at(from);
            if let Some(read) = self.whole(item) {
                items.push((read, from, first));
                continue;
            }
            // What stands on the line where the item before it ends is a
            // part of that one: `def k = 1 + 2 3` is no k of 3
            while !first {
                let Some((_, start, starts_line)) = items.pop() else { break };
                (from, first) = (start, starts_line);
            }
            broken.push(self.skip(from));
        }
        (items.into_iter().map(|(item, ..)| item).collect(), broken)
    }

    /// An item, where nothing in it is wrong. A literal that is refused
    /// reads, but not one over lines: its quote is not closed.
    fn whole<T>(&mut self, item: impl FnOnce(&mut Self) -> PResult<T>) -> Option<T> {
        let start = self.pos;
        let read = self.attempt(item);
        let open = |t: &Token| t.refused.is_some() && t.span.text(self.source).contains('\n');
        if self.fatal.take().is_some() || self.tokens[start..self.pos].iter().any(open) {
            self.pos = start;
            return None;
        }
        read
    }

    /// Where the line of a place starts.
    fn line_of(&self, at: usize) -> usize {
        self.source[..at].rfind('\n').map_or(0, |end| end + 1)
    }

    /// How far the line of a place is indented.
    fn margin_at(&self, at: u32) -> usize {
        indent(&self.source[self.line_of(at as usize)..])
    }

    /// Passes what starts at a place and does not read.
    fn skip(&mut self, from: u32) -> Span {
        let margin = self.margin_at(from);
        let source = self.source;
        let mut to = from as usize;
        loop {
            let Some(end) = source[to..].find('\n') else {
                to = source.len();
                self.pos = self.tokens.len() - 1;
                break;
            };
            let line = to + end + 1;
            let deep = indent(&source[line..]);
            to = line + deep;
            let text = &source[to..];
            let word = &text[..text.bytes().take_while(|&b| is_ident_char(b)).count()];
            let goes_on = text.starts_with([')', ']', '}']) || matches!(word, "elif" | "else");
            if (deep < margin || deep == margin && !goes_on) && self.go_to(to) {
                break;
            }
        }
        Span::new(from, from + source[from as usize..to].trim_end().len() as u32)
    }

    /// Goes to the token that starts at a place, also where the place is
    /// inside of what runs on to it. Nothing starts at a comment or at the
    /// end of a line.
    fn go_to(&mut self, at: usize) -> bool {
        let next = |p: &Self| p.tokens.partition_point(|t| t.span.end as usize <= at);
        if self.runs_on(at, next(self)) {
            self.cut(at);
            self.forget();
        }
        let index = next(self);
        let starts = self.tokens.get(index).is_some_and(|t| t.span.start as usize == at && t.kind != Tok::Eof);
        if starts {
            self.pos = index;
            self.tokens[index].newline_before = true;
        }
        starts
    }

    /// Whether a place is inside of the next token, or of a comment before
    /// it that is not the first thing on its line: a quote or a `/*` that is
    /// not closed yet runs on over what is below it.
    fn runs_on(&self, at: usize, next: usize) -> bool {
        let Some(token) = self.tokens.get(next) else { return false };
        let from = next.checked_sub(1).map_or(0, |last| self.tokens[last].span.end as usize);
        let to = token.span.start as usize;
        let mut inside = to < at;
        lex_noting(&self.source[from..to], |comment| {
            let (start, end) = (from + comment.start as usize, from + comment.end as usize);
            let before = &self.source[self.line_of(start)..start];
            inside |= start < at && at < end && !before.trim().is_empty();
        });
        inside
    }

    /// Forgets what the expressions and the types are at each place.
    fn forget(&mut self) {
        self.expr_memo.clear();
        self.type_memo.clear();
    }
}

/// How far a line is indented, and where it is blank, how long it is.
fn indent(line: &str) -> usize {
    line.bytes().take_while(|b| matches!(b, b' ' | b'\t')).count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::walk;

    /// The names of the functions a text declares, and what of it does not
    /// read: of the module, and then of each block in the tree.
    fn reads(source: &str) -> (Vec<String>, Vec<String>) {
        let reading = read(source);
        assert!(reading.error.is_some(), "{source}");
        let ast = &reading.ast;
        let mut names = Vec::new();
        let mut broken = ast.broken.clone();
        ast.every(&mut |part| match part {
            walk::Part::Decl(Decl { kind: DeclKind::Func(FuncDecl { name: Some(name), .. }) | DeclKind::Def { name, .. }, .. }) => {
                names.push(name.text.clone());
            }
            walk::Part::Decl(Decl { kind: DeclKind::Test(test), .. }) => broken.extend(&test.broken),
            walk::Part::Block(block) => broken.extend(&block.broken),
            _ => {}
        });
        (names, broken.into_iter().map(|span| span.text(source).to_string()).collect())
    }

    fn check(source: &str, names: &[&str], broken: &[&str]) {
        let read = reads(source);
        assert_eq!(
            (read.0.iter().map(String::as_str).collect::<Vec<_>>(), read.1.iter().map(String::as_str).collect::<Vec<_>>()),
            (names.to_vec(), broken.to_vec()),
            "{source}"
        );
    }

    #[test]
    fn a_statement_is_lost_alone() {
        check(
            "func f() {\n  let x =\n  y = 2\n  g(\n    1,\n    2 3,\n  )\n  h()\n}\nfunc g() {}\n",
            &["f", "g"],
            &["let x =", "g(\n    1,\n    2 3,\n  )"],
        );
        check(
            "func f() {\n  if a b {\n    c()\n  } else {\n    d()\n  }\n  func g() {}\n}\n",
            &["f", "g"],
            &["if a b {\n    c()\n  } else {\n    d()\n  }"],
        );
        check("test \"t\" {\n  assert f( == 1\n  func g() {}\n}\n", &["g"], &["assert f( == 1"]);
        // on one line, with the bracket that closes the block
        check("func f() { let x = }\nfunc g() {}\n", &["f", "g"], &["let x = }"]);
    }

    #[test]
    fn a_block_that_is_not_closed_ends_by_its_layout() {
        check("func f() {\n  if a {\n    b()\n  c()\n}\nfunc g() {}\n", &["f", "g"], &[]);
        check("func f() {\n  while a {\n    if b {\n      c()\n  }\n  d()\n\nexport func g() {}\n", &["f", "g"], &[]);
        check("func f() {\n  if a {\n    b()\n  else {\n    c()\n  }\n}\nfunc g() {}\n", &["f", "g"], &[]);
        check("func f() {\n", &["f"], &[]);
    }

    #[test]
    fn a_declaration_is_lost_where_its_head_is_wrong() {
        check("func f(a: , b: u32) {\n  b()\n}\nfunc g() {}\n", &["g"], &["func f(a: , b: u32) {\n  b()\n}"]);
        check("func a() -> u32 =>\nfunc b() -> u32 => 2\n", &["b"], &["func a() -> u32 =>"]);
        check("def a = 1\nlet = \ndef b = 2\n}\ndef c = 3\n", &["a", "b", "c"], &["let =", "}"]);
        // What goes on a line goes on with what that line is of
        check("def k = 1\n  + 2 3\ndef j = 1\n  x y\n", &["j"], &["def k = 1\n  + 2 3", "x y"]);
    }

    #[test]
    fn a_quote_that_is_not_closed_ends_at_the_next_line() {
        check(
            "def a = \"one\ndef b = \"two\"\nfunc f() {\n  g(\"three)\n  h(\"four\")\n}\n",
            &["b", "f"],
            &["def a = \"one", "g(\"three)"],
        );
        check("func f() {\n  g('a)\n  /* } */\n}\ndef b = 1\n", &["f", "b"], &["g('a)\n  /* } */"]);
        check("func f() {\n  for x in y {\n    \"a = 1\n  }\n}\n\ntest \"b\" {\n  func g() {}\n  let (x:, y: up) = Point(3.0, 5.0)\n  assert x ==  ", &["f", "g"], &["\"a = 1", "assert x =="]);
        check("func f() {\n  g(')\n}\ndef b = '\n'\ndef c = ')\ndef d = ')\n", &["f", "b"], &["def c = ')", "def d = ')", "g(')"]);
        check("func f() {\n  \"a = 1\n}\ndef b = \"some words\"\n", &["f", "b"], &["\"a = 1"]);
    }

    #[test]
    fn a_comment_that_is_not_closed_ends_at_the_next_line() {
        check("def a = 1 /*\ndef b = 2\n", &["b"], &["def a = 1 /*"]);
        check("func f(a: u32, /*b: u32) {\n}\ndef b = /* two */ 2\n", &["b"], &["func f(a: u32, /*b: u32) {\n}"]);
        // also where all before it reads
        check("def a = 1 /** 3\ndef b = 2\ndef c = b*/, 1)\ndef d = 4\n", &["b", "d"], &["def a = 1 /** 3", "def c = b*/, 1)"]);
        check("def a =\n/*\ndef b = 2\n*/\ndef c = 3\n", &["c"], &["def a =\n/*\ndef b = 2\n*/"]);
        check("export \nfunc f(: u8) {\n}\ndef b = 2\n", &["b"], &["export", "func f(: u8) {\n}"]);
    }

    #[test]
    fn what_parses_is_read_however_it_is_laid_out() {
        check("func f() {\nlet a = 1\n    }\ndef b = \"\ndef c = 1\n\"\ndef =\n", &["f", "b"], &["def ="]);
        // A tree with something the language refuses is whole
        check("def a = 12a\nfunc f() -> u32 => a\n", &["a", "f"], &[]);
    }

    /// The end of a text, and what is too deep or too much of it.
    #[test]
    fn it_ends() {
        for text in ["", "}", "\"", "func", "func f() {\n\"", "#!x", "\u{feff}def =", "é", "def a = 1 é\r\ndef b = 2\r\n"] {
            read(text);
        }
        check("def é =\r\ndef b = 2\r\n", &["b"], &["def é ="]);
        let deep = format!("def a = {}1\nfunc f() {{}}\n", "(".repeat(5000));
        check(&deep, &["f"], &[deep.lines().next().unwrap()]);
        // each line of them opens a string that the next one closes
        let quotes = "def a = \"\n".repeat(2000);
        assert_eq!(read(&quotes).ast.decls.len() + read(&quotes).ast.broken.len(), 1000);
        let open = "func f() {\n  if a {\n".repeat(500);
        assert!(reads(&open).0.len() > 200);
    }
}
