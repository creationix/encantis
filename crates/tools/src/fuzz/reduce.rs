//! Makes a program that shows a difference small: parts of it are deleted,
//! or replaced by a part of themselves, while the difference stays the same
//! one. The parts are the tree's: a declaration, a statement, a block, an
//! expression, an argument. A source the parser does not read is cut by
//! lines.

use encantis_core::syntax::ast::{Ast, Decl, DeclKind, ExprKind, FuncDecl, StmtKind};
use encantis_core::syntax::parse;

/// A cut: the bytes `from..to` of the source become `with`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Cut {
    from: usize,
    to: usize,
    with: String,
}

impl Cut {
    fn saves(&self) -> usize {
        (self.to - self.from).saturating_sub(self.with.len())
    }

    fn apply(&self, source: &str) -> String {
        format!("{}{}{}", &source[..self.from], self.with, &source[self.to..])
    }
}

fn params_of(func: &FuncDecl, cuts: &mut Vec<Cut>) {
    let spans: Vec<(usize, usize)> = func.sig.params.iter().map(|p| (p.span.start as usize, p.span.end as usize)).collect();
    listed(&spans, cuts);
}

/// One of a list written with commas between: it goes with the comma after
/// it, or the one before it where it is the last.
fn listed(spans: &[(usize, usize)], cuts: &mut Vec<Cut>) {
    for (i, &(from, to)) in spans.iter().enumerate() {
        if let Some(&(next, _)) = spans.get(i + 1) {
            cuts.push(Cut { from, to: next, with: String::new() });
        } else if i > 0 {
            cuts.push(Cut { from: spans[i - 1].1, to, with: String::new() });
        } else {
            cuts.push(Cut { from, to, with: String::new() });
        }
    }
}

fn of_decl(decl: &Decl, cuts: &mut Vec<Cut>) {
    match &decl.kind {
        DeclKind::Export { item, .. } => {
            // (the declaration without its export)
            cuts.push(Cut { from: decl.span.start as usize, to: item.span.start as usize, with: String::new() });
            of_decl(item, cuts);
        }
        DeclKind::Func(func) => params_of(func, cuts),
        _ => {}
    }
}

/// Every cut the tree of a source offers.
fn cuts_of(source: &str, ast: &Ast) -> Vec<Cut> {
    let mut cuts = Vec::new();
    let text = |from: u32, to: u32| source[from as usize..to as usize].to_string();
    for decl in &ast.decls {
        cuts.push(Cut { from: decl.span.start as usize, to: decl.span.end as usize, with: String::new() });
        of_decl(decl, &mut cuts);
    }
    for block in &ast.blocks {
        let (from, to) = (block.span.start as usize, block.span.end as usize);
        if to - from > 3 {
            cuts.push(Cut { from, to, with: "{ }".into() });
        }
    }
    for stmt in &ast.stmts {
        let (from, to) = (stmt.span.start as usize, stmt.span.end as usize);
        cuts.push(Cut { from, to, with: String::new() });
        // A statement that holds blocks: the statements of one in its place
        let mut inner = |block: encantis_core::syntax::ast::BlockId| {
            let b = ast.block(block);
            if b.span.end > b.span.start + 2 {
                cuts.push(Cut { from, to, with: text(b.span.start + 1, b.span.end - 1).trim().to_string() });
            }
        };
        match &stmt.kind {
            StmtKind::While { body, .. } | StmtKind::For { body, .. } | StmtKind::Loop { body, .. } | StmtKind::Do { body, .. } => {
                inner(*body)
            }
            StmtKind::Expr(e) => {
                if let ExprKind::If { branches, else_block } = &ast.expr(*e).kind {
                    for branch in branches {
                        inner(branch.block);
                    }
                    if let Some(block) = else_block {
                        inner(*block);
                    }
                }
            }
            StmtKind::Item(decl) => {
                of_decl(decl, &mut cuts);
                if let DeclKind::Test(test) = &decl.kind {
                    // (a test's statements in its group's place, or the module's)
                    for item in &test.items {
                        let s = ast.stmt(*item);
                        cuts.push(Cut { from, to, with: text(s.span.start, s.span.end) });
                    }
                }
            }
            // (the value alone, the condition gone)
            StmtKind::Return { value: Some(_), when: Some(when) } => {
                let w = ast.expr(*when).span;
                let before = source[..w.start as usize].rfind("when").unwrap_or(w.start as usize);
                cuts.push(Cut { from: before, to: w.end as usize, with: String::new() });
            }
            StmtKind::Let { ty: Some(ty), value: Some(_), .. } => {
                // (the let without its type)
                let t = ast.ty(*ty).span;
                let colon = source[..t.start as usize].rfind(':').unwrap_or(t.start as usize);
                cuts.push(Cut { from: colon, to: t.end as usize, with: String::new() });
            }
            _ => {}
        }
    }
    for decl in &ast.decls {
        let test = match &decl.kind {
            DeclKind::Test(test) => Some(test),
            _ => None,
        };
        if let Some(test) = test {
            for item in &test.items {
                let s = ast.stmt(*item);
                if matches!(&s.kind, StmtKind::Item(_)) {
                    cuts.push(Cut { from: decl.span.start as usize, to: decl.span.end as usize, with: text(s.span.start, s.span.end) });
                }
            }
        }
    }
    for expr in &ast.exprs {
        let (from, to) = (expr.span.start as usize, expr.span.end as usize);
        if to <= from {
            continue;
        }
        // An expression gives way to a part of itself, or to a literal
        let mut part = |id: encantis_core::syntax::ast::ExprId| {
            let p = ast.expr(id).span;
            cuts.push(Cut { from, to, with: text(p.start, p.end) });
        };
        match &expr.kind {
            ExprKind::Paren(inner) => part(*inner),
            ExprKind::Unary { operand, .. } => part(*operand),
            ExprKind::Binary { lhs, rhs, .. } => {
                part(*lhs);
                part(*rhs);
            }
            ExprKind::Cast { expr, .. } | ExprKind::Annotation { expr, .. } | ExprKind::Field { expr, .. } => part(*expr),
            ExprKind::Call { callee, args } => {
                if let ExprKind::Field { expr, .. } = &ast.expr(*callee).kind {
                    part(*expr);
                }
                for arg in args {
                    if let Some(value) = arg.value {
                        part(value);
                    }
                }
                let spans: Vec<(usize, usize)> = args.iter().map(|a| (a.span.start as usize, a.span.end as usize)).collect();
                listed(&spans, &mut cuts);
            }
            ExprKind::If { branches, else_block } => {
                for block in branches.iter().map(|b| b.block).chain(*else_block) {
                    let b = ast.block(block);
                    if let Some(last) = b.stmts.last() {
                        if let StmtKind::Expr(value) = &ast.stmt(*last).kind {
                            if b.stmts.len() == 1 {
                                part(*value);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        let plain = matches!(&expr.kind, ExprKind::Int { .. } | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Ident(_));
        if !plain || to - from > 1 {
            for with in ["1", "true", "1.0", "0"] {
                if &source[from..to] != with {
                    cuts.push(Cut { from, to, with: with.into() });
                }
            }
        }
    }
    cuts.retain(|c| c.from <= c.to && c.to <= source.len() && source.is_char_boundary(c.from) && source.is_char_boundary(c.to));
    cuts
}

/// The cuts of a source no parser reads: its lines, and runs of them.
fn line_cuts(source: &str) -> Vec<Cut> {
    let mut starts = vec![0];
    starts.extend(source.match_indices('\n').map(|(i, _)| i + 1));
    starts.push(source.len());
    starts.dedup();
    let mut cuts = Vec::new();
    for run in [8, 4, 2, 1] {
        for i in 0..starts.len().saturating_sub(run) {
            cuts.push(Cut { from: starts[i], to: starts[i + run], with: String::new() });
        }
    }
    cuts
}

fn tidy(source: &str) -> String {
    let mut out = String::new();
    for line in source.lines() {
        if !line.trim().is_empty() {
            out.push_str(line.trim_end());
            out.push('\n');
        }
    }
    out
}

/// The smallest source found that `keeps` the difference, asking at most
/// `budget` times. `keeps` is asked of a candidate and says whether the
/// difference is still the one being reduced.
pub fn reduce(source: &str, budget: usize, mut keeps: impl FnMut(&str) -> bool) -> String {
    let mut current = source.to_string();
    let mut asked = 0;
    // (candidates that failed, so that a pass after a cut asks nothing twice)
    let mut refused: std::collections::HashSet<String> = std::collections::HashSet::new();
    loop {
        let mut cuts = match parse(&current) {
            Ok(ast) => {
                let mut cuts = cuts_of(&current, &ast);
                cuts.extend(line_cuts(&current));
                cuts
            }
            Err(_) => line_cuts(&current),
        };
        cuts.sort_by(|a, b| b.saves().cmp(&a.saves()).then(a.from.cmp(&b.from)));
        cuts.dedup();
        let mut cut_one = false;
        for cut in cuts {
            if asked >= budget {
                return current;
            }
            // (a cut that saves nothing is taken only where it makes the text plainer: a literal for a name)
            if cut.saves() == 0 && cut.with.len() >= cut.to - cut.from {
                continue;
            }
            let candidate = tidy(&cut.apply(&current));
            if candidate == current || candidate.trim().is_empty() || !refused.insert(candidate.clone()) {
                continue;
            }
            asked += 1;
            if keeps(&candidate) {
                current = candidate;
                cut_one = true;
                break;
            }
        }
        if !cut_one {
            return current;
        }
    }
}
