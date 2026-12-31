//! Where a `break` or a `continue` goes: to the `do` or the loop of its
//! label, or to the innermost one. The syntax alone says it.

use encantis_core::span::Span;
use encantis_core::syntax::ast::{Ast, Name, StmtKind};
use encantis_core::syntax::walk::Part;

use crate::document::Document;

/// A `do` or a loop.
struct Target {
    /// Its first words, up to what a `for` goes over
    shown: String,
    /// Its first word, and its label
    named: Vec<Span>,
    label: Option<Name>,
    is_do: bool,
    /// Its closing brace
    end: Span,
}

/// A `break` or a `continue`.
struct Branch {
    leaves: bool,
    named: Vec<Span>,
    /// The number of its target
    to: Option<usize>,
}

#[derive(Default)]
struct Branches {
    targets: Vec<Target>,
    branches: Vec<Branch>,
}

/// The places of a `do` or a loop and of all that goes to it, where one of
/// their words is at this place.
pub fn group(document: &Document, at: u32) -> Option<Vec<Span>> {
    let Branches { targets, branches } = Branches::of(document);
    let here = |named: &[Span]| named.iter().any(|span| is_at(*span, at));
    let to = match branches.iter().find(|branch| here(&branch.named)) {
        Some(branch) => branch.to?,
        None => targets.iter().position(|target| here(&target.named))?,
    };
    let going = branches.iter().filter(|branch| branch.to == Some(to)).flat_map(|branch| &branch.named);
    Some(targets[to].named.iter().chain([&targets[to].end]).chain(going).copied().collect())
}

/// What the `break` or the `continue` at this place does, and which of its
/// words is there.
pub fn goes(document: &Document, at: u32) -> Option<(Span, String)> {
    let found = Branches::of(document);
    let (branch, word) = found.branches.iter().find_map(|branch| Some((branch, branch.named.iter().find(|span| is_at(**span, at))?)))?;
    let target = &found.targets[branch.to?];
    let does = if branch.leaves { "leaves" } else { "next pass of" };
    let (line, _) = document.text.line_character(target.named[0].start);
    Some((*word, format!("{does} `{}` (line {})", target.shown, line + 1)))
}

fn is_at(span: Span, at: u32) -> bool {
    span.start <= at && at <= span.end
}

impl Branches {
    fn of(document: &Document) -> Branches {
        let mut found = Branches::default();
        let ast = &document.reading().ast;
        for decl in &ast.decls {
            found.walk(ast, document.source(), Part::Decl(decl), &[]);
        }
        found
    }

    /// Finds those in a part of the tree, inside of the targets `open`.
    fn walk<'a>(&mut self, ast: &'a Ast, source: &str, part: Part<'a>, open: &[usize]) {
        let mut open = open.to_vec();
        match part {
            // (a function in a body leaves nothing of what is around it)
            Part::Decl(_) => open.clear(),
            Part::Stmt(stmt) => {
                let written = stmt.span.text(source);
                let length = written.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(written.len());
                let word = Span::new(stmt.span.start, stmt.span.start + length as u32);
                let named = |label: &Option<Name>| [word].into_iter().chain(label.as_ref().map(|name| name.span)).collect();
                let (label, body, shown) = match &stmt.kind {
                    StmtKind::Break { label, .. } | StmtKind::Continue { label, .. } => {
                        let leaves = matches!(stmt.kind, StmtKind::Break { .. });
                        let goes = |target: &Target| match label {
                            Some(label) => target.label.as_ref().is_some_and(|name| name.text == label.text),
                            None => leaves || !target.is_do,
                        };
                        let to = open.iter().rev().copied().find(|&i| goes(&self.targets[i]));
                        self.branches.push(Branch { leaves, named: named(label), to });
                        (&None, None, word)
                    }
                    StmtKind::While { body, .. } => (&None, Some(body), word),
                    StmtKind::For { value, body, .. } => (&None, Some(body), word.to(value.span)),
                    StmtKind::Loop { label, body } | StmtKind::Do { label, body } => {
                        (label, Some(body), label.as_ref().map_or(word, |label| word.to(label.span)))
                    }
                    _ => (&None, None, word),
                };
                if let Some(body) = body {
                    open.push(self.targets.len());
                    let end = ast.block(*body).span.end;
                    self.targets.push(Target {
                        shown: shown.text(source).to_string(),
                        named: named(label),
                        label: label.clone(),
                        is_do: matches!(stmt.kind, StmtKind::Do { .. }),
                        end: Span::new(end - 1, end),
                    });
                }
            }
            _ => {}
        }
        ast.inside(part, &mut |inner| self.walk(ast, source, inner, &open));
    }
}
