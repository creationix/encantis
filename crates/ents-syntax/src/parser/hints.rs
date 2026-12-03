//! The messages that say what to write instead (reference 3.4, "There is no
//! lambda"): the first syntax error, where it stands at one of the places
//! the reference lists, is said in its words. Every other error keeps the
//! parser's message.

use crate::lexer::Token;
use crate::SyntaxKind::{self, *};

pub(super) const NO_LAMBDAS: &str = "there are no lambdas: declare a nested function, func name(x: T) -> R => ..., before this statement, and call it or pass its name";
pub(super) const NOT_A_VALUE: &str = "a function is not a value: declare it as a statement, func name(x: T) -> R => ..., and call it or pass its name";
pub(super) const DECLARED_WITH_FUNC: &str = "a function is declared with func: func name(x: T) -> R { ... }";
pub(super) const EXPORT_IN_BODY: &str = "export is written at module level: a function declared in a body cannot be exported";

/// The tokens with their offsets, trivia left out
struct Tokens<'t> {
    text: &'t str,
    toks: Vec<(SyntaxKind, u32, u32)>,
}

impl<'t> Tokens<'t> {
    fn new(text: &'t str, tokens: &[Token]) -> Tokens<'t> {
        let mut toks = Vec::new();
        let mut at = 0u32;
        for t in tokens {
            if !t.kind.is_trivia() {
                toks.push((t.kind, at, t.len));
            }
            at += t.len;
        }
        Tokens { text, toks }
    }

    fn text_of(&self, i: usize) -> &str {
        let (_, at, len) = self.toks[i];
        &self.text[at as usize..(at + len) as usize]
    }

    fn kind(&self, i: usize) -> SyntaxKind {
        self.toks.get(i).map_or(EOF, |t| t.0)
    }

    fn line_start(&self, at: u32) -> bool {
        at == 0 || self.text.as_bytes().get(at as usize - 1) == Some(&b'\n')
    }

    fn line_of(&self, at: u32) -> usize {
        self.text[..at as usize].bytes().filter(|&b| b == b'\n').count() + 1
    }
}

const DECL_KEYWORDS: [SyntaxKind; 10] = [FUNC_KW, INLINE_KW, EXPORT_KW, IMPORT_KW, GLOBAL_KW, TYPE_KW, DEF_KW, DATA_KW, MEMORY_KW, ENUM_KW];

/// The first error again, where a rule of the reference names it: its new
/// place and message
pub(super) fn first_error(text: &str, tokens: &[Token], pos: u32) -> Option<(u32, String)> {
    let t = Tokens::new(text, tokens);
    // The token the error is at
    let here = t.toks.iter().position(|&(_, at, len)| at + len > pos).unwrap_or(t.toks.len());

    // 0. A body left open, the declarations after it taken in
    let at_end = text[(pos as usize).min(text.len())..].trim().is_empty();
    let at_decl = t.toks.get(here).is_some_and(|&(k, at, _)| at == pos && t.line_start(at) && (DECL_KEYWORDS.contains(&k) || (k == IDENT && t.text_of(here) == "test")));
    if at_end || at_decl {
        let mut open: Vec<u32> = Vec::new();
        for &(k, at, _) in &t.toks {
            if at > pos {
                break;
            }
            match k {
                L_BRACE => open.push(at),
                R_BRACE => {
                    open.pop();
                }
                FUNC_KW | INLINE_KW | EXPORT_KW if t.line_start(at) && !open.is_empty() => {
                    let line = t.line_of(open[0]);
                    return Some((at, format!("Expected \"}}\": the body that starts at line {line} does not end before this declaration")));
                }
                _ => {}
            }
        }
    }

    // 1. `fn name(` on the line of the error
    let declares_fn = t.toks.windows(2).any(|w| w[0].0 == FUNC_KW && w[1].0 == IDENT && &text[w[1].1 as usize..(w[1].1 + w[1].2) as usize] == "fn");
    if !declares_fn {
        let line = t.line_of(pos);
        for i in 0..t.toks.len().min(here + 1) {
            let (k, at, _) = t.toks[i];
            if k != IDENT || t.text_of(i) != "fn" || t.line_of(at) != line {
                continue;
            }
            let first_on_line = i == 0 || t.line_of(t.toks[i - 1].1) != line;
            let after = i > 0 && matches!(t.kind(i - 1), L_BRACE | SEMI | L_PAREN | COMMA);
            let followed = t.kind(i + 1) == L_PAREN || (t.kind(i + 1) == IDENT && t.kind(i + 2) == L_PAREN);
            if (first_on_line || after) && followed {
                return Some((pos, DECLARED_WITH_FUNC.to_string()));
            }
        }
    }

    let k = t.kind(here);
    let prev = if here > 0 { Some(t.toks[here - 1]) } else { None };
    // 2. `||` or `|x, y: T|`
    if k == PIPE2 || (k == PIPE && pipe_params(&t, here)) {
        return Some((pos, NO_LAMBDAS.to_string()));
    }
    // 3. `=>` after `)` or a name
    if k == FAT_ARROW && matches!(prev, Some((R_PAREN | IDENT, ..))) {
        return Some((pos, NO_LAMBDAS.to_string()));
    }
    // 4. the `>` of `->` read as a minus
    if k == GT && matches!(prev, Some((MINUS, at, len)) if at + len == t.toks[here].1) {
        return Some((pos, NO_LAMBDAS.to_string()));
    }
    // 5. `func` where a value was wanted
    if k == FUNC_KW && !t.line_start(t.toks[here].1) && matches!(prev, Some((L_PAREN | COMMA | FAT_ARROW | EQ | RETURN_KW, ..))) {
        return Some((pos, NOT_A_VALUE.to_string()));
    }
    // 6. `export` before a function in a body
    if k == EXPORT_KW {
        let mut j = here + 1;
        if t.kind(j) == STRING {
            j += 1;
        }
        if t.kind(j) == INLINE_KW {
            j += 1;
        }
        if t.kind(j) == FUNC_KW && !t.line_start(t.toks[here].1) {
            return Some((pos, EXPORT_IN_BODY.to_string()));
        }
    }
    // An assignment where an expression goes on (`=> t += i`): the
    // operator is read as a binary one, and the `=` after it is the error
    if matches!(k, PLUS_EQ | MINUS_EQ | STAR_EQ | SLASH_EQ | PERCENT_EQ | AMP_EQ | PIPE_EQ | CARET_EQ | SHL_EQ | SHR_EQ | ROTL_EQ | ROTR_EQ | PLUS_PIPE_EQ | MINUS_PIPE_EQ | STAR_PIPE_EQ)
        && matches!(prev, Some((IDENT | R_PAREN | R_BRACK | INT_NUMBER | FLOAT_NUMBER | STRING | CODEPOINT, ..)))
    {
        let (_, at, len) = t.toks[here];
        return Some((at + len - 1, "expected an expression, found '='".to_string()));
    }
    None
}

/// Whether a `|` begins `|name (: T)?, ... |`
fn pipe_params(t: &Tokens, i: usize) -> bool {
    let mut j = i + 1;
    loop {
        if t.kind(j) != IDENT {
            return false;
        }
        j += 1;
        if t.kind(j) == COLON {
            j += 1;
            // A type: anything up to `|`, `,` or the end of the line
            let line = t.line_of(t.toks[i].1);
            let start = j;
            while !matches!(t.kind(j), PIPE | COMMA | EOF) && t.line_of(t.toks[j].1) == line {
                j += 1;
            }
            if j == start {
                return false;
            }
        }
        match t.kind(j) {
            PIPE => return true,
            COMMA => j += 1,
            _ => return false,
        }
    }
}
