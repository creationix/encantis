//! The lexer: source text to tokens, trivia included. It never fails: what
//! it cannot read becomes an `ERROR_TOKEN`, or a token with an error beside
//! it, and the parser goes on.

use crate::kind::{keyword, SyntaxKind, SyntaxKind::*};

/// One token: its kind and its length in bytes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: SyntaxKind,
    pub len: u32,
}

/// A problem the lexer found, at a byte offset
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LexError {
    pub offset: u32,
    pub message: String,
}

pub struct Lexed {
    pub tokens: Vec<Token>,
    pub errors: Vec<LexError>,
}

/// Whether a character goes on a name: a letter, a digit or `_`. A hyphen
/// does not: names no longer take one (the owner's decision, after #293),
/// so `n-1` is `n - 1`. Letters other than ASCII ones are taken (issue #45).
pub fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || (!c.is_ascii() && c.is_alphanumeric())
}

pub fn lex(text: &str) -> Lexed {
    let mut lexer = Lexer { text, pos: 0, tokens: Vec::new(), errors: Vec::new(), templates: Vec::new(), after_dot: false };
    lexer.run();
    Lexed { tokens: lexer.tokens, errors: lexer.errors }
}

struct Lexer<'a> {
    text: &'a str,
    pos: usize,
    tokens: Vec<Token>,
    errors: Vec<LexError>,
    /// For each template whose `${` is open, how many `{` are open inside it
    templates: Vec<u32>,
    /// The last token that is not trivia was a `.`: digits after it are a
    /// tuple index, never a float (`t.0.1`)
    after_dot: bool,
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.pos..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn peek_at(&self, n: usize) -> Option<char> {
        self.rest().chars().nth(n)
    }

    fn error(&mut self, offset: usize, message: impl Into<String>) {
        self.errors.push(LexError { offset: offset as u32, message: message.into() });
    }

    fn push(&mut self, kind: SyntaxKind, start: usize) {
        let len = (self.pos - start) as u32;
        if len == 0 {
            return;
        }
        if !kind.is_trivia() {
            self.after_dot = kind == DOT;
        }
        self.tokens.push(Token { kind, len });
    }

    fn run(&mut self) {
        if self.rest().starts_with('\u{feff}') {
            self.pos += '\u{feff}'.len_utf8();
            self.push(BOM, 0);
        }
        if self.rest().starts_with("#!") {
            let start = self.pos;
            self.eat_while(|c| c != '\n');
            self.push(SHEBANG, start);
        }
        while self.pos < self.text.len() {
            let start = self.pos;
            let kind = self.token();
            if self.pos == start {
                // Nothing was taken: take one character, so the lexer goes on
                let c = self.peek().map_or(1, char::len_utf8);
                self.pos += c;
            }
            self.push(kind, start);
        }
    }

    fn eat_while(&mut self, f: impl Fn(char) -> bool) {
        while let Some(c) = self.peek() {
            if !f(c) {
                break;
            }
            self.pos += c.len_utf8();
        }
    }

    fn eat(&mut self, s: &str) -> bool {
        if self.rest().starts_with(s) {
            self.pos += s.len();
            true
        } else {
            false
        }
    }

    fn token(&mut self) -> SyntaxKind {
        let start = self.pos;
        let Some(c) = self.peek() else { return EOF };
        match c {
            ' ' | '\t' | '\n' | '\r' => {
                self.eat_while(|c| matches!(c, ' ' | '\t' | '\n' | '\r'));
                WHITESPACE
            }
            '/' if self.rest().starts_with("//") => {
                self.eat_while(|c| c != '\n');
                LINE_COMMENT
            }
            '/' if self.rest().starts_with("/*") => {
                self.pos += 2;
                match self.rest().find("*/") {
                    Some(end) => self.pos += end + 2,
                    None => {
                        self.pos = self.text.len();
                        self.error(start, "this comment is not closed: a block comment ends at '*/'");
                    }
                }
                BLOCK_COMMENT
            }
            'a'..='z' => self.word(start),
            'A'..='Z' => {
                self.pos += 1;
                self.eat_while(is_ident_char);
                TYPE_IDENT
            }
            '_' => {
                self.pos += 1;
                UNDERSCORE
            }
            '0'..='9' => self.number(),
            '"' => {
                self.pos += 1;
                self.string_body('"', start);
                STRING
            }
            '\'' => {
                self.pos += 1;
                if self.peek() == Some('\'') {
                    self.pos += 1;
                    self.error(start, "'' holds no character: write one or more between single quotes, or \"\" for an empty string");
                } else {
                    self.string_body('\'', start);
                }
                CODEPOINT
            }
            '`' => {
                self.pos += 1;
                self.template(start, true)
            }
            '{' => {
                if let Some(open) = self.templates.last_mut() {
                    *open += 1;
                }
                self.pos += 1;
                L_BRACE
            }
            '}' => {
                if let Some(&open) = self.templates.last() {
                    if open == 0 {
                        self.templates.pop();
                        self.pos += 1;
                        return self.template(start, false);
                    }
                    if let Some(open) = self.templates.last_mut() {
                        *open -= 1;
                    }
                }
                self.pos += 1;
                R_BRACE
            }
            _ => self.punct(),
        }
    }

    fn word(&mut self, start: usize) -> SyntaxKind {
        self.pos += 1;
        self.eat_while(is_ident_char);
        let word = &self.text[start..self.pos];
        if (word == "x" || word == "b") && self.peek() == Some('"') {
            let hex = word == "x";
            self.pos += 1;
            let body_start = self.pos;
            match self.rest().find('"') {
                Some(end) => self.pos += end + 1,
                None => {
                    self.pos = self.text.len();
                    self.error(start, "this string is not closed: it ends at '\"'");
                }
            }
            let body = &self.text[body_start..self.pos.saturating_sub(1).max(body_start)];
            let bad = if hex {
                body.char_indices().find(|&(_, c)| !(c.is_ascii_hexdigit() || matches!(c, ' ' | '\t' | '\n' | '\r')))
            } else {
                body.char_indices().find(|&(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | ' ' | '\t' | '\n' | '\r')))
            };
            if let Some((at, c)) = bad {
                let what = if hex { "a hex string holds hex digits and spaces" } else { "a base64 string holds base64 digits and spaces" };
                self.error(body_start + at, format!("{what}, not '{c}'"));
            }
            return if hex { HEX_STRING } else { BASE64_STRING };
        }
        keyword(word).unwrap_or(IDENT)
    }

    fn number(&mut self) -> SyntaxKind {
        let rest = self.rest();
        if self.after_dot {
            self.eat_while(|c| c.is_ascii_digit());
            return INT_NUMBER;
        }
        let radix = match rest.as_bytes().get(..2) {
            Some(b"0x") => Some(16),
            Some(b"0b") => Some(2),
            Some(b"0o") => Some(8),
            Some(b"0d") => Some(12),
            _ => None,
        };
        if let Some(radix) = radix {
            let is_digit = move |c: char| match radix {
                16 => c.is_ascii_hexdigit(),
                2 => c == '0' || c == '1',
                8 => ('0'..='7').contains(&c),
                _ => c.is_ascii_digit() || matches!(c, 'a' | 'b' | 'A' | 'B'),
            };
            if self.peek_at(2).is_some_and(is_digit) {
                self.pos += 2;
                self.eat_while(is_digit);
                return INT_NUMBER;
            }
        }
        self.eat_while(|c| c.is_ascii_digit());
        if self.peek() == Some('.') && self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) {
            self.pos += 1;
            self.eat_while(|c| c.is_ascii_digit());
            if matches!(self.peek(), Some('e' | 'E')) {
                let sign = usize::from(matches!(self.peek_at(1), Some('+' | '-')));
                if self.peek_at(1 + sign).is_some_and(|c| c.is_ascii_digit()) {
                    self.pos += 1 + sign;
                    self.eat_while(|c| c.is_ascii_digit());
                }
            }
            return FLOAT_NUMBER;
        }
        INT_NUMBER
    }

    /// The rest of a string or codepoint literal after its opening quote,
    /// with its escapes checked
    fn string_body(&mut self, quote: char, start: usize) {
        loop {
            let Some(c) = self.peek() else {
                let what = if quote == '"' { "string" } else { "codepoint literal" };
                self.error(start, format!("this {what} is not closed: it ends at '{quote}'"));
                return;
            };
            if c == quote {
                self.pos += 1;
                return;
            }
            if c == '\\' {
                self.escape();
            } else {
                self.pos += c.len_utf8();
            }
        }
    }

    /// An escape: `\n`, `\xHH`, `\u{H..}`, `\\`, `\"`, `\'`, `\t`, `\r`
    fn escape(&mut self) {
        let start = self.pos;
        self.pos += 1;
        match self.peek() {
            Some('n' | 't' | 'r' | '\\' | '"' | '\'') => self.pos += 1,
            Some('x') => {
                self.pos += 1;
                if self.peek().is_some_and(|c| c.is_ascii_hexdigit()) && self.peek_at(1).is_some_and(|c| c.is_ascii_hexdigit()) {
                    self.pos += 2;
                } else {
                    self.error(start, "\\x takes two hex digits: \\x41");
                }
            }
            Some('u') => {
                self.pos += 1;
                if self.eat("{") {
                    let digits = self.pos;
                    self.eat_while(|c| c.is_ascii_hexdigit());
                    let hex = &self.text[digits..self.pos];
                    let ok = self.pos > digits;
                    if !(ok && self.eat("}")) {
                        self.error(start, "\\u takes hex digits in braces: \\u{e9}");
                    } else {
                        match u32::from_str_radix(hex, 16) {
                            Ok(0xD800..=0xDFFF) => self.error(start, format!("\\u{{{hex}}} is not a character: D800 to DFFF are UTF-16 surrogates, not codepoints")),
                            Ok(v) if v > 0x10FFFF => self.error(start, format!("\\u{{{hex}}} is not a character: the last codepoint is 10FFFF")),
                            Err(_) => self.error(start, format!("\\u{{{hex}}} is not a character: the last codepoint is 10FFFF")),
                            _ => {}
                        }
                    }
                } else {
                    self.error(start, "\\u takes hex digits in braces: \\u{e9}");
                }
            }
            Some(c) => {
                self.error(start + 1, format!("'\\{c}' is no escape: write \\n, \\t, \\r, \\\\, \\\", \\', \\xHH or \\u{{H..}}"));
                self.pos += c.len_utf8();
            }
            None => self.error(start, "a string ends in the middle of an escape"),
        }
    }

    /// A template's text after a backtick (`first`) or after the `}` that
    /// closes one of its `${`, up to its end or its next `${`
    fn template(&mut self, start: usize, first: bool) -> SyntaxKind {
        loop {
            let Some(c) = self.peek() else {
                self.error(start, "this template is not closed: it ends at '`'");
                return if first { TEMPLATE_FULL } else { TEMPLATE_TAIL };
            };
            match c {
                '`' => {
                    self.pos += 1;
                    return if first { TEMPLATE_FULL } else { TEMPLATE_TAIL };
                }
                '$' if self.rest().starts_with("${") => {
                    self.pos += 2;
                    self.templates.push(0);
                    return if first { TEMPLATE_HEAD } else { TEMPLATE_MIDDLE };
                }
                '}' => {
                    self.error(self.pos, "a template's text cannot hold '}'");
                    self.pos += 1;
                }
                '\\' if self.rest().starts_with("\\`") || self.rest().starts_with("\\$") => {
                    self.pos += 2;
                    if self.text[..self.pos].ends_with("\\$") && !self.eat("{") {
                        self.error(self.pos - 2, "'\\$' is no escape: write \\${ for '${'");
                    }
                }
                '\\' => self.escape(),
                _ => self.pos += c.len_utf8(),
            }
        }
    }

    fn punct(&mut self) -> SyntaxKind {
        const TABLE: &[(&str, SyntaxKind)] = &[
            ("<<<=", ROTL_EQ),
            (">>>=", ROTR_EQ),
            ("<<<", ROTL),
            (">>>", ROTR),
            ("<<=", SHL_EQ),
            (">>=", SHR_EQ),
            ("+|=", PLUS_PIPE_EQ),
            ("-|=", MINUS_PIPE_EQ),
            ("*|=", STAR_PIPE_EQ),
            ("<<", SHL),
            (">>", SHR),
            ("<=", LTEQ),
            (">=", GTEQ),
            ("==", EQ2),
            ("!=", NEQ),
            ("&&", AMP2),
            ("||", PIPE2),
            ("??", QUESTION2),
            ("=>", FAT_ARROW),
            ("->", THIN_ARROW),
            ("..", DOT2),
            ("+|", PLUS_PIPE),
            ("-|", MINUS_PIPE),
            ("*|", STAR_PIPE),
            ("+=", PLUS_EQ),
            ("-=", MINUS_EQ),
            ("*=", STAR_EQ),
            ("/=", SLASH_EQ),
            ("%=", PERCENT_EQ),
            ("&=", AMP_EQ),
            ("|=", PIPE_EQ),
            ("^=", CARET_EQ),
            ("(", L_PAREN),
            (")", R_PAREN),
            ("[", L_BRACK),
            ("]", R_BRACK),
            (",", COMMA),
            (":", COLON),
            (";", SEMI),
            (".", DOT),
            ("+", PLUS),
            ("-", MINUS),
            ("*", STAR),
            ("/", SLASH),
            ("%", PERCENT),
            ("&", AMP),
            ("|", PIPE),
            ("^", CARET),
            ("~", TILDE),
            ("!", BANG),
            ("<", LT),
            (">", GT),
            ("=", EQ),
            ("?", QUESTION),
            ("#", HASH),
        ];
        for &(text, kind) in TABLE {
            if self.eat(text) {
                return kind;
            }
        }
        let c = self.peek().unwrap_or(' ');
        self.error(self.pos, format!("'{}' is not part of Encantis", c.escape_debug()));
        self.pos += c.len_utf8();
        ERROR_TOKEN
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<SyntaxKind> {
        lex(text).tokens.iter().map(|t| t.kind).filter(|k| !k.is_trivia()).collect()
    }

    #[test]
    fn a_hyphen_ends_a_name_and_keywords_are_whole_words() {
        assert_eq!(kinds("n-1 letter let"), [IDENT, MINUS, INT_NUMBER, IDENT, LET_KW]);
        assert_eq!(kinds("n - 1"), [IDENT, MINUS, INT_NUMBER]);
        assert_eq!(kinds("max-wisps"), [IDENT, MINUS, IDENT]);
        assert_eq!(kinds("Point _ x\"ff\" b\"aA==\""), [TYPE_IDENT, UNDERSCORE, HEX_STRING, BASE64_STRING]);
    }

    #[test]
    fn numbers() {
        assert_eq!(kinds("42 0xFF 1.5 1.0e10 1..5 0d1B"), [INT_NUMBER, INT_NUMBER, FLOAT_NUMBER, FLOAT_NUMBER, INT_NUMBER, DOT2, INT_NUMBER, INT_NUMBER]);
        assert_eq!(kinds("t.0.1"), [IDENT, DOT, INT_NUMBER, DOT, INT_NUMBER]);
        assert_eq!(kinds("1.e5"), [INT_NUMBER, DOT, IDENT]);
    }

    #[test]
    fn templates_nest() {
        assert_eq!(kinds("`a ${ {b} } c ${d}`"), [TEMPLATE_HEAD, L_BRACE, IDENT, R_BRACE, TEMPLATE_MIDDLE, IDENT, TEMPLATE_TAIL]);
    }

    #[test]
    fn every_byte_is_in_a_token() {
        let text = "\u{feff}#!/bin/x\nfunc f() { let s = \"a\\n\" /* c */ } § `x${1}y`";
        let lexed = lex(text);
        let total: u32 = lexed.tokens.iter().map(|t| t.len).sum();
        assert_eq!(total as usize, text.len());
    }
}
