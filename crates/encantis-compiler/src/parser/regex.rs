//! The regular expressions `parser.ts` tests a syntax error's surroundings
//! with, run as JavaScript runs them: by backtracking, over UTF-16 code
//! units, without the `u` flag (`\w` and `\b` know ASCII only). Only what
//! those expressions use is here: characters, `.`, classes with `\w` `\s`
//! `\d`, `^` `$` `\b`, groups, `(?:...)`, `(?!...)`, `|`, and greedy `?` `*`
//! `+`.

#[derive(Debug)]
enum Node {
    Char(u16),
    Any,
    Class(bool, Vec<Item>),
    Start,
    End,
    WordBoundary,
    Group(Option<usize>, Vec<Vec<Node>>),
    NotAhead(Vec<Vec<Node>>),
    Repeat(Box<Node>, usize, usize),
}

#[derive(Debug)]
enum Item {
    Range(u16, u16),
    Word,
    Space,
    Digit,
}

pub struct Regex {
    alts: Vec<Vec<Node>>,
    groups: usize,
}

/// A match: where it starts and ends, and where each group does.
pub struct Match {
    pub start: usize,
    pub end: usize,
    pub groups: Vec<Option<(usize, usize)>>,
}

type Caps = Vec<Option<(usize, usize)>>;

fn is_word(c: u16) -> bool {
    c < 128 && ((c as u8).is_ascii_alphanumeric() || c == b'_' as u16)
}

/// JavaScript's `\s`
pub fn is_space(c: u16) -> bool {
    matches!(c, 9..=13 | 0x20 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff)
}

fn is_digit(c: u16) -> bool {
    (b'0' as u16..=b'9' as u16).contains(&c)
}

struct Parser<'a> {
    pattern: &'a [u8],
    at: usize,
    groups: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.pattern.get(self.at).copied()
    }

    fn alts(&mut self) -> Vec<Vec<Node>> {
        let mut alts = vec![Vec::new()];
        while let Some(c) = self.peek() {
            match c {
                b')' => break,
                b'|' => {
                    self.at += 1;
                    alts.push(Vec::new());
                }
                _ => {
                    let atom = self.atom();
                    let node = match self.peek() {
                        Some(b'?') => Some((0, 1)),
                        Some(b'*') => Some((0, usize::MAX)),
                        Some(b'+') => Some((1, usize::MAX)),
                        _ => None,
                    };
                    let node = match node {
                        Some((min, max)) => {
                            self.at += 1;
                            Node::Repeat(Box::new(atom), min, max)
                        }
                        None => atom,
                    };
                    alts.last_mut().unwrap().push(node);
                }
            }
        }
        alts
    }

    fn escape(&mut self) -> Result<u16, Item> {
        let c = self.pattern[self.at];
        self.at += 1;
        match c {
            b'w' => Err(Item::Word),
            b's' => Err(Item::Space),
            b'd' => Err(Item::Digit),
            b'n' => Ok(b'\n' as u16),
            c => Ok(c as u16),
        }
    }

    fn atom(&mut self) -> Node {
        let c = self.pattern[self.at];
        self.at += 1;
        match c {
            b'^' => Node::Start,
            b'$' => Node::End,
            b'.' => Node::Any,
            b'(' => {
                let node = if self.pattern[self.at..].starts_with(b"?:") {
                    self.at += 2;
                    Node::Group(None, self.alts())
                } else if self.pattern[self.at..].starts_with(b"?!") {
                    self.at += 2;
                    Node::NotAhead(self.alts())
                } else {
                    let index = self.groups;
                    self.groups += 1;
                    Node::Group(Some(index), self.alts())
                };
                self.at += 1; // )
                node
            }
            b'[' => {
                let negated = self.peek() == Some(b'^');
                if negated {
                    self.at += 1;
                }
                let mut items = Vec::new();
                while self.pattern[self.at] != b']' {
                    let c = self.pattern[self.at];
                    self.at += 1;
                    let from = if c == b'\\' {
                        match self.escape() {
                            Ok(c) => c,
                            Err(item) => {
                                items.push(item);
                                continue;
                            }
                        }
                    } else {
                        c as u16
                    };
                    if self.peek() == Some(b'-') && self.pattern[self.at + 1] != b']' {
                        self.at += 1;
                        let to = self.pattern[self.at] as u16;
                        self.at += 1;
                        items.push(Item::Range(from, to));
                    } else {
                        items.push(Item::Range(from, from));
                    }
                }
                self.at += 1; // ]
                Node::Class(negated, items)
            }
            b'\\' => {
                if self.peek() == Some(b'b') {
                    self.at += 1;
                    return Node::WordBoundary;
                }
                match self.escape() {
                    Ok(c) => Node::Char(c),
                    Err(item) => Node::Class(false, vec![item]),
                }
            }
            c => Node::Char(c as u16),
        }
    }
}

impl Regex {
    /// The expression of a JavaScript literal `/pattern/`, which is ASCII
    pub fn new(pattern: &str) -> Regex {
        let mut parser = Parser { pattern: pattern.as_bytes(), at: 0, groups: 0 };
        let alts = parser.alts();
        Regex { alts, groups: parser.groups }
    }

    /// `regex.test(input)`
    pub fn test(&self, input: &[u16]) -> bool {
        self.exec(input, 0).is_some()
    }

    /// The first match at or after `from`
    pub fn exec(&self, input: &[u16], from: usize) -> Option<Match> {
        for start in from..=input.len() {
            let mut caps: Caps = vec![None; self.groups];
            let mut end = None;
            if alts(&self.alts, input, start, &mut caps, &mut |j, caps| {
                end = Some((j, caps.clone()));
                true
            }) {
                let (end, groups) = end.unwrap();
                return Some(Match { start, end, groups });
            }
        }
        None
    }

    /// `input.matchAll(regex)` of a regex with the `g` flag
    pub fn match_all(&self, input: &[u16]) -> Vec<Match> {
        let mut out = Vec::new();
        let mut from = 0;
        while let Some(m) = self.exec(input, from) {
            from = if m.end == m.start { m.end + 1 } else { m.end };
            out.push(m);
            if from > input.len() {
                break;
            }
        }
        out
    }
}

type Cont<'a> = &'a mut dyn FnMut(usize, &mut Caps) -> bool;

fn alts(list: &[Vec<Node>], input: &[u16], i: usize, caps: &mut Caps, k: Cont) -> bool {
    list.iter().any(|alt| seq(alt, input, i, caps, k))
}

fn seq(nodes: &[Node], input: &[u16], i: usize, caps: &mut Caps, k: Cont) -> bool {
    match nodes.split_first() {
        None => k(i, caps),
        Some((first, rest)) => node(first, input, i, caps, &mut |j, caps| seq(rest, input, j, caps, k)),
    }
}

fn node(n: &Node, input: &[u16], i: usize, caps: &mut Caps, k: Cont) -> bool {
    let one = |ok: &dyn Fn(u16) -> bool| i < input.len() && ok(input[i]);
    match n {
        Node::Char(c) => one(&|u| u == *c) && k(i + 1, caps),
        Node::Any => one(&|u| !matches!(u, 0xa | 0xd | 0x2028 | 0x2029)) && k(i + 1, caps),
        Node::Class(negated, items) => {
            one(&|u| {
                items.iter().any(|item| match item {
                    Item::Range(from, to) => (*from..=*to).contains(&u),
                    Item::Word => is_word(u),
                    Item::Space => is_space(u),
                    Item::Digit => is_digit(u),
                }) != *negated
            }) && k(i + 1, caps)
        }
        Node::Start => i == 0 && k(i, caps),
        Node::End => i == input.len() && k(i, caps),
        Node::WordBoundary => {
            let before = i > 0 && is_word(input[i - 1]);
            let after = i < input.len() && is_word(input[i]);
            before != after && k(i, caps)
        }
        Node::Group(index, list) => alts(list, input, i, caps, &mut |j, caps| {
            let Some(index) = *index else { return k(j, caps) };
            let old = caps[index];
            caps[index] = Some((i, j));
            if k(j, caps) {
                return true;
            }
            caps[index] = old;
            false
        }),
        Node::NotAhead(list) => !alts(list, input, i, &mut caps.clone(), &mut |_, _| true) && k(i, caps),
        Node::Repeat(inner, min, max) => repeat(inner, *min, *max, 0, input, i, caps, k),
    }
}

#[allow(clippy::too_many_arguments)]
fn repeat(inner: &Node, min: usize, max: usize, count: usize, input: &[u16], i: usize, caps: &mut Caps, k: Cont) -> bool {
    // Greedy: one more first, then what follows
    if count < max && node(inner, input, i, caps, &mut |j, caps| j > i && repeat(inner, min, max, count + 1, input, j, caps, k)) {
        return true;
    }
    count >= min && k(i, caps)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn matches_as_javascript_does() {
        let bar = Regex::new(r"^\|\s*[a-z_]\w*(\s*:\s*[^|,\n]+)?(\s*,\s*[a-z_]\w*(\s*:\s*[^|,\n]+)?)*\s*\|");
        assert!(bar.test(&units("|x| x > n")));
        assert!(bar.test(&units("|a, b: u32 | a")));
        assert!(bar.test(&units("|x: |")));
        assert!(!bar.test(&units("| 1")));
        let func = Regex::new(r"^func(?!\w)");
        assert!(func.test(&units("func (")));
        assert!(func.test(&units("func-a")));
        assert!(!func.test(&units("func_a")));
        let fn_decl = Regex::new(r"(^|[{;(,])\s*\bfn(\(|\s+[A-Za-z_]\w*\()");
        let all = fn_decl.match_all(&units("xs.any(fn(x) { fn y("));
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].start, all[0].groups[0]), (6, Some((6, 7))));
        let export = Regex::new(r#"^export(\s+"(?:[^"\\\n]|\\.)*")?\s+(inline\s+)?func(?!\w)"#);
        assert!(export.test(&units(r#"export "a\"b" inline func f()"#)));
        assert!(Regex::new(r"(\)|[A-Za-z_]\w*)$").test(&units("f(x)")));
        assert!(!Regex::new(r"(^|[^\w])\d\w*$").test(&units("a1")));
        assert!(Regex::new(r"(^|[^\w])\d\w*$").test(&units("= 1x")));
    }
}
