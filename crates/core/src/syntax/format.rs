//! The formatter: a source text with the same tokens, comments and line
//! breaks, indented and spaced one way.
//!
//! It works on the lexer's tokens and asks for no tree, so a file that does
//! not parse, as one being typed, is formatted by the same rules. `read` says
//! what each token is where it stands (its `Role`), from the token before it
//! and the bracket it is in. `write` then has two questions: whether a space
//! stands between two neighbours (`spaced`), and how far a line is in
//! (`Lines::level`). Both ask only what formatting leaves as it is, so
//! formatting what was formatted changes nothing.

use super::lexer::{lex_noting, Kw, Tok, Token, P, PUNCTUATION};
use super::parser::is_primitive;
use crate::span::Span;

/// What a token is where it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    /// A name or a literal, or what else a value ends with
    Value,
    /// A keyword, also `assert` and `brand` where they are one
    Word,
    /// An operator with a value on each side, or an arrow
    Binary,
    /// An operator before its operand
    Prefix,
    /// An opening bracket, and whether it goes on with the value before it,
    /// as a call's or an index's does
    Open {
        goes_on: bool,
    },
    /// A closing one, and whether it ends a type's brackets, `[]u8` and
    /// `[4]u8`, which stand before a type as a `*` does
    Close {
        prefix: bool,
    },
    /// `,` and `;`
    Comma,
    /// `.` and `..`
    Dot,
    /// The colon after a name that is declared or given a value: `x: u32`
    Names,
    /// The colon that gives a value its type: `3:u32`
    Types,
    Comment,
}

/// A token or a comment, in the order of the source.
struct Item<'a> {
    text: &'a str,
    kind: Tok,
    role: Role,
    /// The line breaks before it
    breaks: u32,
    /// The blanks before it on its line
    blanks: &'a str,
    /// The line it starts on, to tell whether two brackets share one
    line: u32,
    /// For an opening bracket, the line of the closing one
    closes_on: u32,
    /// For a closing bracket, how many brackets it closes
    closes: usize,
}

impl Item<'_> {
    fn is(&self, p: P) -> bool {
        self.kind == Tok::P(p)
    }
}

/// The source formatted.
pub fn format(source: &str) -> String {
    let out = write(&read(source));
    debug_assert_eq!(kept(source), kept(&out), "the formatter changed a token or a comment");
    out
}

/// The text of each token and comment, as formatting leaves it: a comment
/// without the blanks its lines end with, and a string that is not closed
/// without the line break the file ends with.
pub fn kept(source: &str) -> Vec<String> {
    let text = |item: Item| match item.kind {
        Tok::Eof => item.text.lines().map(|line| line.trim_end_matches(SPACE).to_string() + "\n").collect(),
        Tok::Error => item.text.trim_end_matches('\n').to_string(),
        _ => item.text.to_string(),
    };
    read(source).into_iter().map(text).collect()
}

const SPACE: [char; 4] = [' ', '\t', '\r', '\n'];

// ------------------------------------------------------------------- reading

/// A bracket that is open where the reader is.
struct Bracket {
    item: usize,
    closer: P,
    goes_on: bool,
    /// It holds a `,` or a `;`
    list: bool,
    /// The pattern of a `let` or a `global`: `let (x, y): Point`
    pattern: bool,
}

#[derive(Default)]
struct Reader {
    open: Vec<Bracket>,
    /// How many of `open` each closer closes
    counts: [usize; 3],
    /// What the token before is
    before: Option<(Tok, Role)>,
    /// A name that comes next is declared there, or is given a value
    declares: bool,
    /// What the colon that comes next stands after is such a name
    declared: bool,
    /// What comes next is a type
    type_due: bool,
    /// The token before is a type's name where a type stands
    type_name: bool,
}

/// The items read so far, and where they end.
struct Items<'a> {
    source: &'a str,
    items: Vec<Item<'a>>,
    end: usize,
    line: u32,
}

impl Items<'_> {
    /// Adds what stands at a place; `Tok::Eof` is the kind of a comment.
    fn push(&mut self, span: Span, kind: Tok, role: Role) {
        let gap = &self.source[self.end..span.start as usize];
        let text = span.text(self.source);
        let breaks = line_breaks(gap);
        let blanks = gap.rsplit(['\n', '\r']).next().unwrap_or(gap);
        self.line += breaks;
        self.items.push(Item { text, kind, role, breaks, blanks, line: self.line, closes_on: u32::MAX, closes: 0 });
        if matches!(kind, Tok::Eof | Tok::Str | Tok::HexStr | Tok::Codepoint | Tok::Error) {
            self.line += line_breaks(text);
        }
        self.end = span.end as usize;
    }
}

fn read(source: &str) -> Vec<Item<'_>> {
    let mut comments = Vec::new();
    let tokens = lex_noting(source, |span| comments.push(span));
    let mut comments = comments.into_iter().peekable();
    // (a byte order mark is left out)
    let end = if source.starts_with('\u{feff}') { 3 } else { 0 };
    let mut items = Items { source, items: Vec::with_capacity(tokens.len()), end, line: 0 };
    let mut reader = Reader::default();
    for (i, token) in tokens.iter().enumerate() {
        while let Some(comment) = comments.next_if(|c| c.start < token.span.start || token.kind == Tok::Eof) {
            items.push(comment, Tok::Eof, Role::Comment);
        }
        if token.kind == Tok::Eof {
            break;
        }
        // A comment that is not closed yet is one all the same, to the end
        if source[token.span.start as usize..].starts_with("/*") {
            items.push(Span::new(token.span.start, source.trim_end_matches(SPACE).len() as u32), Tok::Eof, Role::Comment);
            break;
        }
        items.push(token.span, token.kind, reader.role(source, &tokens, i));
        reader.pass(&mut items.items);
    }
    items.items
}

/// The line breaks in a text: `\n`, `\r\n` or `\r`.
fn line_breaks(text: &str) -> u32 {
    let (mut breaks, mut last) = (0, 0);
    for b in text.bytes() {
        breaks += u32::from(b == b'\r' || b == b'\n' && last != b'\r');
        last = b;
    }
    breaks
}

impl Reader {
    fn in_a(&self, closer: P) -> bool {
        self.open.last().is_some_and(|open| open.closer == closer)
    }

    /// What token `i` is, after the ones before it.
    fn role(&self, source: &str, tokens: &[Token], i: usize) -> Role {
        let before = |n: usize| i.checked_sub(n).map(|at| tokens[at].kind);
        let (last, last_role) = self.before.unzip();
        let after_value = matches!(last_role, Some(Role::Value | Role::Close { prefix: false }));
        let Tok::P(p) = tokens[i].kind else {
            let Tok::Kw(kw) = tokens[i].kind else {
                let word = match tokens[i].span.text(source) {
                    // `assert` is a keyword where a statement starts
                    "assert" => {
                        let ended = after_value || matches!(last, Some(Tok::P(P::LBrace) | Tok::Kw(Kw::Break | Kw::Continue)));
                        ended && self.in_a(P::RBrace)
                    }
                    // `type Id = brand u32`, `func Id(...) -> type => brand u32`
                    "brand" => match last {
                        Some(Tok::P(P::Eq)) => before(3) == Some(Tok::Kw(Kw::Type)),
                        Some(Tok::P(P::FatArrow)) => before(2) == Some(Tok::Kw(Kw::Type)),
                        _ => false,
                    },
                    _ => false,
                };
                return if word { Role::Word } else { Role::Value };
            };
            return if matches!(kw, Kw::True | Kw::False | Kw::None) { Role::Value } else { Role::Word };
        };
        match p {
            P::LParen => {
                let called = match last {
                    // (`x as Count (a, b) = v`: a type's name takes only a
                    // parenthesis written against it)
                    Some(Tok::Ident | Tok::TypeIdent | Tok::Discard) => {
                        last_role == Some(Role::Value) && (tokens[i].joined || !self.type_name)
                    }
                    Some(Tok::Kw(Kw::Sizeof)) => true,
                    Some(Tok::P(_)) => after_value || last_role == Some(Role::Close { prefix: true }),
                    _ => false,
                };
                Role::Open { goes_on: called }
            }
            P::LBracket => Role::Open { goes_on: after_value },
            P::LBrace => Role::Open { goes_on: false },
            P::RBracket => {
                // `[4]u8`, and neither `a[4]` nor the array `[1, 2]`
                let brackets = self.open.last().is_some_and(|open| open.closer == p && !open.goes_on && !open.list);
                let next = &tokens[i + 1];
                let starts_type = match next.kind {
                    Tok::Ident => is_primitive(next.span.text(source)),
                    kind => matches!(kind, Tok::TypeIdent | Tok::Kw(Kw::Mut) | Tok::P(P::LBracket | P::LParen | P::Star | P::Question)),
                };
                Role::Close { prefix: brackets && starts_type }
            }
            P::RParen | P::RBrace => Role::Close { prefix: false },
            P::Comma | P::Semi => Role::Comma,
            // (`1 . 5` is no float)
            P::Dot if last == Some(Tok::Int) && before(2) != Some(Tok::P(P::Dot)) && tokens[i + 1].kind == Tok::Int => Role::Binary,
            P::Dot | P::DotDot => Role::Dot,
            P::Colon if self.declared => Role::Names,
            P::Colon => Role::Types,
            // `p.*`
            P::Star if last == Some(Tok::P(P::Dot)) => Role::Value,
            P::Bang | P::Tilde | P::Question | P::Hash => Role::Prefix,
            P::Minus | P::Star | P::Amp | P::AndAnd if !after_value => Role::Prefix,
            _ => Role::Binary,
        }
    }

    /// Goes past the last of the items: what it says of the next, and which
    /// brackets it closes.
    fn pass(&mut self, items: &mut [Item]) {
        let at = items.len() - 1;
        let Item { kind, role, line, .. } = items[at];
        let last = self.before.replace((kind, role)).map(|(kind, _)| kind);
        let type_due = std::mem::take(&mut self.type_due);
        self.type_name = type_due && role == Role::Value;
        let declares = std::mem::take(&mut self.declares);
        self.declared = declares && matches!(kind, Tok::Ident | Tok::TypeIdent | Tok::Discard);
        let in_parens = self.in_a(P::RParen);
        match kind {
            Tok::Kw(Kw::Let | Kw::Def | Kw::Data | Kw::Global | Kw::Comptime) => self.declares = true,
            Tok::Kw(Kw::As | Kw::To | Kw::Asbits | Kw::Within) | Tok::P(P::Arrow) => self.type_due = true,
            Tok::Kw(Kw::Mut) => self.type_due = type_due,
            // (`_count` is two tokens, and no name)
            Tok::Discard => self.declares = declares,
            Tok::P(P::Star | P::Question) => self.type_due = role == Role::Prefix,
            // (in parentheses a name's colon may stand before a value)
            Tok::P(P::Colon) => self.type_due = role == Role::Types || !in_parens,
            Tok::P(P::Comma | P::Semi) => {
                self.declares = in_parens;
                if let Some(open) = self.open.last_mut() {
                    open.list = true;
                }
            }
            Tok::P(p @ (P::LParen | P::LBracket | P::LBrace)) => {
                let closer = [P::RParen, P::RBracket, P::RBrace][index(p)];
                let pattern = matches!(last, Some(Tok::Kw(Kw::Let | Kw::Global)));
                self.declares = p == P::LParen;
                self.counts[index(p)] += 1;
                self.open.push(Bracket { item: at, closer, goes_on: role == Role::Open { goes_on: true }, list: false, pattern });
            }
            // A closer closes the nearest bracket of its kind, and with it
            // those left open inside; where there is none it closes nothing
            Tok::P(p @ (P::RParen | P::RBracket | P::RBrace)) => {
                self.type_due = role == Role::Close { prefix: true };
                while self.counts[index(p)] > 0 {
                    let Some(open) = self.open.pop() else { break };
                    self.counts[index(open.closer)] -= 1;
                    items[open.item].closes_on = line;
                    items[at].closes += 1;
                    if open.closer == p {
                        self.declared = open.pattern;
                        break;
                    }
                }
            }
            _ => {}
        }
    }
}

/// Which of the three kinds a bracket is of.
fn index(bracket: P) -> usize {
    match bracket {
        P::LParen | P::RParen => 0,
        P::LBracket | P::RBracket => 1,
        _ => 2,
    }
}

// ------------------------------------------------------------------- writing

/// Whether a space stands between two items on one line.
fn spaced(a: &Item, b: &Item) -> bool {
    match (a.role, b.role) {
        (_, Role::Comma | Role::Dot | Role::Names | Role::Types) | (Role::Dot, _) => apart(a, b),
        (_, Role::Close { .. }) => b.is(P::RBrace) && !a.is(P::LBrace),
        (Role::Comment, _) | (Role::Prefix | Role::Close { prefix: true }, Role::Comment) => true,
        (Role::Open { .. }, _) => a.is(P::LBrace),
        (Role::Prefix | Role::Types, _) => apart(a, b),
        (Role::Close { prefix: true }, _) => false,
        (_, Role::Open { goes_on: true }) => false,
        // What is read as several tokens and written as one word stays one:
        // `u32#16`, `_count`, a name with a letter none may have
        _ => !b.blanks.is_empty() || !(b.is(P::Hash) || letters(a) && letters(b)),
    }
}

fn letters(item: &Item) -> bool {
    !matches!(item.kind, Tok::P(_) | Tok::Eof) && !item.text.contains(['"', '\''])
}

/// Whether two tokens written apart would be read as others where nothing
/// stands between them: `& &x`.
fn apart(a: &Item, b: &Item) -> bool {
    let (Tok::P(p), Some(next)) = (a.kind, b.text.bytes().next()) else { return false };
    let longer = |text: &str| text.strip_prefix(p.text()).is_some_and(|rest| rest.as_bytes().first() == Some(&next));
    !b.blanks.is_empty() && PUNCTUATION.iter().any(|(text, _)| longer(text))
}

/// A bracket that is open where a line starts, or the file.
struct Frame {
    line: u32,
    closes_on: u32,
    /// The levels the brackets put a line inside it in
    depth: usize,
    /// The levels the line it opens on is in beyond that, as one that goes on
    extra: usize,
    /// Those of the line of the last `if` or `elif` in it
    branch: usize,
    /// Those of a line after one that ends in an operator
    next: usize,
}

/// No line is further in. (An open bracket on each of many lines would else
/// give a text that grows with the square of their number.)
const DEEPEST: usize = 100;

fn write(items: &[Item]) -> String {
    let mut out = String::with_capacity(items.iter().map(|item| item.text.len() + 2).sum());
    let mut lines =
        Lines { frames: vec![Frame { line: u32::MAX, closes_on: 0, depth: 0, extra: 0, branch: 0, next: 0 }], extra: 0, open: false };
    for (i, item) in items.iter().enumerate() {
        match i.checked_sub(1).map(|before| &items[before]) {
            // A comment at the end of a line keeps its column
            Some(_) if item.breaks == 0 && item.text.starts_with("//") => out.extend(std::iter::repeat_n(' ', item.blanks.len().max(1))),
            Some(before) if item.breaks == 0 => out.push_str(if spaced(before, item) { " " } else { "" }),
            before => {
                if before.is_some() {
                    out.push_str(if item.breaks > 1 { "\n\n" } else { "\n" });
                }
                let level = lines.level(&items[i..]).min(DEEPEST);
                // A comment of several lines stays where it is: they are laid
                // out beside each other
                if item.role == Role::Comment && item.text.contains('\n') {
                    out.push_str(item.blanks);
                } else {
                    out.extend(std::iter::repeat_n("  ", level));
                }
            }
        }
        if item.role == Role::Comment {
            for (n, line) in item.text.split('\n').enumerate() {
                out.push_str(if n > 0 { "\n" } else { "" });
                out.push_str(line.trim_end_matches(SPACE));
            }
        } else {
            out.push_str(item.text);
            lines.pass(item);
        }
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// How far in each line is, told as the items go by.
struct Lines {
    frames: Vec<Frame>,
    /// The extra levels of this line
    extra: usize,
    /// The token before is an operator that waits for what comes after it
    open: bool,
}

impl Lines {
    /// The levels the line is in that starts with the first of the items: one
    /// for each bracket it is inside, where brackets that open on one line
    /// and close on one are one, and one where it goes on with an expression
    /// of the line before, which starts or ends with an operator. What a
    /// bracket holds that opens on such a line is in as that line is.
    fn level(&mut self, items: &[Item]) -> usize {
        let first = &items[0];
        // A line that starts with closers is out of what they close
        let leading =
            items.iter().enumerate().take_while(|(n, item)| matches!(item.role, Role::Close { .. }) && (*n == 0 || item.breaks == 0));
        let closes: usize = leading.map(|(_, item)| item.closes).sum();
        let innermost = self.frames.len() - 1;
        let frame = &mut self.frames[innermost];
        if closes > 0 {
            self.extra = frame.extra;
            return self.frames[innermost + 1 - closes].depth - 1 + self.extra;
        }
        if matches!(first.kind, Tok::Kw(Kw::Elif | Kw::Else)) {
            self.extra = frame.branch;
            return frame.depth + self.extra;
        }
        let goes_on = first.role == Role::Binary || first.is(P::Dot);
        self.extra = match (goes_on, self.open) {
            (true, _) => frame.extra + 1,
            (_, true) => frame.next,
            _ => frame.extra,
        };
        // (a comment on a line of its own is no line of the expression's)
        if first.role != Role::Comment || items.get(1).is_some_and(|item| item.breaks == 0) {
            frame.next = if goes_on || self.open { self.extra } else { frame.extra + 1 };
        }
        frame.depth + self.extra
    }

    /// Goes past a token.
    fn pass(&mut self, item: &Item) {
        self.open = matches!(item.role, Role::Binary | Role::Prefix);
        if matches!(item.kind, Tok::Kw(Kw::If | Kw::Elif)) {
            self.frames.last_mut().expect("the file's frame stays").branch = self.extra;
        }
        if let Role::Open { .. } = item.role {
            let around = &self.frames[self.frames.len() - 1];
            let one = around.line == item.line && around.closes_on == item.closes_on;
            let (depth, extra) = (around.depth + usize::from(!one), self.extra);
            // (the bracket puts the first line inside it in, so what goes on
            // there is in already)
            self.frames.push(Frame { line: item.line, closes_on: item.closes_on, depth, extra, branch: extra, next: extra });
        }
        self.frames.truncate(self.frames.len() - item.closes);
    }
}
