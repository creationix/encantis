//! Where each instruction of a module comes from in the source, for a
//! source map.
//!
//! A program is lowered twice for a map: as always, for the module, and
//! once more with the places of its code in it (`lower::Build::places`),
//! which is read here and nowhere else. So a place never changes the code.
//! Each instruction that the emitter writes of the second is that of the
//! first, which a test holds of every module the compiler is tested with; a
//! function where the two are apart has no place from where they part to
//! where they meet again, and says so (`Code::whole`).

use std::collections::{HashMap, HashSet};

use crate::load::Sources;
use crate::span::Span;
use crate::syntax::ast::{Ast, BinOp, Decl, DeclKind, ExprId, ExprKind, StmtKind, UnOp};
use crate::wasm::emit::{noted, Kind, Note};
use crate::wasm::{Mark, Module};

/// A place in one of the files: its line and its column are counted from 0,
/// the column in UTF-16 units, as a source map counts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    /// Which of `Sources::files`
    pub file: u32,
    pub line: u32,
    pub column: u32,
}

/// A function of a module.
#[derive(Clone, Debug)]
pub struct Code {
    pub name: String,
    /// Where it is declared: nowhere for one the compiler adds
    pub declared: Option<Place>,
    /// The place of each instruction but `else` and `end`, in their order
    pub places: Vec<Option<Place>>,
    /// Whether the code was found again, all of it
    pub whole: bool,
}

/// The functions of a module, in its order. `marked` is the same program
/// lowered with its places.
pub fn places(module: &Module, mut marked: Module, sources: &Sources) -> Vec<Code> {
    // An exported function is declared where the function is
    let exported = |decl: &Decl| match &decl.kind {
        DeclKind::Export { item, .. } => Some((decl.span.start, item.span.start)),
        _ => None,
    };
    let exported: HashMap<u32, u32> = sources.ast.decls.iter().filter_map(exported).collect();
    for at in marked.declared.iter_mut().flatten() {
        *at = exported.get(at).copied().unwrap_or(*at);
    }
    let written = noted(module);
    let twins: Vec<Vec<Note>> = noted(&marked).into_iter().zip(&written).map(|(twin, own)| matched(own, twin)).collect();
    let marks = twins.iter().flatten().flat_map(|note| [note.under.own, note.under.statement.map(Mark::Statement)]);
    let declared = |i: usize| marked.declared.get(i).copied().flatten().map(Mark::Statement);
    let found = find(marks.chain((0..module.funcs.len()).map(declared)).flatten().collect(), sources);
    let of = |mark: Option<Mark>| mark.and_then(|mark| found.get(&mark).copied());
    let code = module.funcs.iter().zip(&written).zip(&twins).enumerate().map(|(i, ((func, (_, own)), twin))| Code {
        name: func.name.clone(),
        declared: of(declared(i)),
        places: placed(twin, &of),
        whole: own.len() == twin.iter().filter(|note| note.from != usize::MAX).count(),
    });
    code.collect()
}

/// The notes of a function as it is written, with the places its twin has:
/// one for one where the two are the same. Where they are not, those before
/// and after what differs, and what differs has none.
fn matched((bytes, own): &(Vec<u8>, Vec<Note>), (twin_bytes, twin): (Vec<u8>, Vec<Note>)) -> Vec<Note> {
    let same = |a: &Note, b: &Note| bytes[a.from..a.to] == twin_bytes[b.from..b.to];
    let most = own.len().min(twin.len());
    let before = own.iter().zip(&twin).take_while(|(a, b)| same(a, b)).count();
    let after = own.iter().rev().zip(twin.iter().rev()).take(most - before).take_while(|(a, b)| same(a, b)).count();
    let unknown = |note: &Note| Note { from: usize::MAX, to: usize::MAX, under: Default::default(), ..*note };
    let middle = own[before..own.len() - after].iter().map(unknown);
    twin[..before].iter().copied().chain(middle).chain(twin[twin.len() - after..].iter().copied()).collect()
}

/// The place of each instruction of a function.
fn placed(notes: &[Note], of: &dyn Fn(Option<Mark>) -> Option<Place>) -> Vec<Option<Place>> {
    let mut out: Vec<Option<Place>> = Vec::with_capacity(notes.len());
    // The place of the instruction before, and the statement it is of
    let mut before: Option<(Place, u32)> = None;
    for Note { kind, under, .. } in notes {
        let own = of(under.own);
        let around = of(under.statement.map(Mark::Statement));
        let test = if *kind == Kind::Test { out.last().copied().flatten() } else { None };
        let place = match (test, own, around) {
            // A branch is where its test is
            (Some(test), ..) => Some(test),
            // A call, and what can trap, is where it is itself. What else a
            // statement does on its line is the statement's, and after a
            // call in it goes on from the call: a step does not come back
            // for it.
            (None, Some(own), Some(around)) if *kind != Kind::Own && (own.file, own.line) == (around.file, around.line) => match before {
                Some((place, statement)) if Some(statement) == under.statement && place.line == around.line => Some(place),
                _ => Some(around),
            },
            _ => own,
        };
        before = place.zip(under.statement);
        out.push(place);
    }
    out
}

/// Where an expression is from.
#[derive(Clone, Copy)]
enum From {
    /// What comes after an operand, which ends here
    After(u32),
    At(u32),
}

impl From {
    /// Of each `Mark` of an expression: `Expr`, `Within` and `Call`
    fn all(self) -> [From; 3] {
        [self; 3]
    }
}

/// Where the expressions are from, by their spans: each that does not start
/// with what it is for. After an operand it is the operator, the `[` of an
/// index or the name after a dot. In parentheses it is the same one, and `&`
/// of a field, an array or a string is that.
fn operators(ast: &Ast) -> HashMap<Span, [From; 3]> {
    let mut out: HashMap<Span, [From; 3]> = HashMap::new();
    // (an expression comes after what it holds)
    for e in &ast.exprs {
        let after = |id: ExprId| From::After(ast.expr(id).span.end);
        let inner = |id: ExprId| {
            let span = ast.expr(id).span;
            out.get(&span).copied().unwrap_or(From::At(span.start).all())
        };
        // What is in it, which it may leave as it is
        let around = |own: From, id: ExprId| {
            let [_, within, call] = inner(id);
            [own, within, call]
        };
        let from = match &e.kind {
            // (`??` is a choice: it starts where its value does)
            ExprKind::Binary { op: BinOp::Coalesce, lhs, .. } => around(From::At(e.span.start), *lhs),
            ExprKind::Binary { lhs, .. } => after(*lhs).all(),
            ExprKind::Cast { expr, .. } | ExprKind::Pun { expr, .. } => around(after(*expr), *expr),
            ExprKind::Annotation { expr, .. } | ExprKind::Paren(expr) => inner(*expr),
            ExprKind::Field { expr, .. }
            | ExprKind::TupleIndex { expr, .. }
            | ExprKind::Deref(expr)
            | ExprKind::Index { expr, .. }
            | ExprKind::Range { expr, .. } => {
                let [.., call] = inner(*expr);
                [after(*expr), after(*expr), call]
            }
            ExprKind::Call { callee, .. } => match out.get(&ast.expr(*callee).span) {
                Some([own, ..]) => own.all(),
                None => continue,
            },
            ExprKind::Unary { op: UnOp::Ref, operand } if is_itself(ast, *operand) => inner(*operand),
            _ => continue,
        };
        out.insert(e.span, from);
    }
    // (what a statement writes to starts where it does)
    for stmt in &ast.stmts {
        if let StmtKind::Assign { target, .. } = &stmt.kind {
            let span = ast.expr(*target).span;
            out.insert(span, From::At(span.start).all());
        }
    }
    out
}

/// Whether `&` of an expression is where the expression is: of an array or
/// a string that is written out, and of a field.
fn is_itself(ast: &Ast, id: ExprId) -> bool {
    match &ast.expr(id).kind {
        ExprKind::Array(_) | ExprKind::Repeat { .. } | ExprKind::Str(_) => true,
        ExprKind::Field { .. } | ExprKind::TupleIndex { .. } => true,
        ExprKind::Paren(inside) => is_itself(ast, *inside),
        _ => false,
    }
}

/// The lines and the columns of places, in one pass over the source: a line
/// is as long as it is written. One past the end of its file is nowhere.
fn find(marks: HashSet<Mark>, sources: &Sources) -> HashMap<Mark, Place> {
    let text = &sources.text;
    let operators = operators(&sources.ast);
    let from = |span: Span| operators.get(&span).copied().unwrap_or(From::At(span.start).all());
    // (a comment that never ends is none: where the last one ends in each
    // file is looked for once)
    let ends: Vec<usize> =
        sources.files.iter().map(|file| file.span.text(text).rfind("*/").map_or(0, |at| file.span.start as usize + at)).collect();
    let after = |at: u32| {
        let file = sources.file_at(at);
        next(&text[..sources.files[file].span.end as usize], at, ends[file])
    };
    let offset = |mark: &Mark| match mark {
        Mark::Statement(at) => From::At(*at),
        Mark::Expr(span) => from(*span)[0],
        Mark::Within(span) => from(*span)[1],
        Mark::Call(span) => from(*span)[2],
        Mark::After(at) => From::After(*at),
    };
    let offset = |mark: &Mark| match offset(mark) {
        From::At(at) => at,
        From::After(at) => after(at),
    };
    let mut offsets: Vec<(u32, Mark)> = marks.into_iter().map(|mark| (offset(&mark), mark)).collect();
    offsets.sort_by_key(|(at, _)| *at);
    let mut offsets = offsets.into_iter().peekable();
    let mut out = HashMap::new();
    for (file, Span { start, end }) in sources.files.iter().map(|file| file.span).enumerate() {
        let (mut line, mut column) = (0, 0);
        for (at, c) in text[start as usize..end as usize].char_indices() {
            while let Some((_, mark)) = offsets.next_if(|(offset, _)| *offset <= start + at as u32) {
                out.insert(mark, Place { file: file as u32, line, column });
            }
            (line, column) = if c == '\n' { (line + 1, 0) } else { (line, column + c.len_utf16() as u32) };
        }
        while offsets.next_if(|(offset, _)| *offset <= end).is_some() {}
    }
    out
}

/// What comes after a place in a text, past spaces, comments and dots. The
/// last comment that has an end has it at `ends`.
fn next(text: &str, at: u32, ends: usize) -> u32 {
    let mut at = at as usize;
    while at < text.len() {
        let rest = &text.as_bytes()[at..];
        at += match rest {
            [b' ' | b'\t' | b'\r' | b'\n' | b'.', ..] => 1,
            [b'/', b'/', ..] => rest.iter().position(|b| *b == b'\n').unwrap_or(rest.len()),
            [b'/', b'*', rest @ ..] if at + 2 <= ends => rest.windows(2).position(|two| two == b"*/").map_or(2, |length| length + 4),
            _ => break,
        };
    }
    at.min(text.len()) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wasm::emit::Under;

    /// A function with an instruction for each byte. In its twin the place
    /// of each is how many are before it.
    fn function(bytes: &[u8], twin: bool) -> (Vec<u8>, Vec<Note>) {
        let under = |at: usize| Under { own: None, statement: twin.then_some(at as u32) };
        let note = |at: usize| Note { from: at, to: at + 1, kind: Kind::Other, under: under(at) };
        (bytes.to_vec(), (0..bytes.len()).map(note).collect())
    }

    // The two are always the same. Were they not, a place that is another
    // instruction's would be wrong without a word.
    #[test]
    fn what_differs_from_its_twin_has_no_place() {
        let places = |own: &[u8], twin: &[u8]| -> Vec<Option<u32>> {
            let notes = matched(&function(own, false), function(twin, true));
            assert_eq!(
                notes.iter().filter(|note| note.from == usize::MAX).count(),
                notes.iter().filter(|n| n.under.statement.is_none()).count()
            );
            notes.iter().map(|note| note.under.statement).collect()
        };
        assert_eq!(places(b"abcd", b"abcd"), [Some(0), Some(1), Some(2), Some(3)]);
        // As many instructions, and one or all of them others
        assert_eq!(places(b"abcd", b"axcd"), [Some(0), None, Some(2), Some(3)]);
        assert_eq!(places(b"abcd", b"wxyz"), [None; 4]);
        // Two more in the twin, and two less
        assert_eq!(places(b"abcd", b"abxycd"), [Some(0), Some(1), Some(4), Some(5)]);
        assert_eq!(places(b"abcd", b"ad"), [Some(0), None, None, Some(1)]);
        assert_eq!(places(b"aaa", b"aa"), [Some(0), Some(1), None]);
    }
}
