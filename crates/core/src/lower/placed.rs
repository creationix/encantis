//! Where the code of a module comes from in the source: what lowering says
//! of it, where a source map asks (`Build::places`).
//!
//! An expression's instructions are for the expression, and a statement's
//! for the statement. Lowering says so by putting the place around them
//! (`Instr::At`) where the code of one comes together, and nowhere else.
//! What has no place of its own has that of what it is in. `places` decides
//! of the two places of an instruction which one a map shows.

use super::*;

impl FuncLower<'_> {
    /// Code of an expression.
    pub(super) fn of_expr(&self, e: &Expr, code: Instr) -> Instr {
        if self.places && is_written(e) {
            around(code, mark(e))
        } else {
            code
        }
    }

    /// The same of a value of several registers.
    pub(super) fn all_of_expr(&self, e: &Expr, code: Vec<Instr>) -> Vec<Instr> {
        if self.places && is_written(e) {
            let mark = mark(e);
            code.into_iter().map(|code| around(code, mark)).collect()
        } else {
            code
        }
    }

    /// Code that puts the value of an expression somewhere, all that there
    /// is so far: in an `elif let` it is the value's, and not that of the
    /// `if` it is a branch of.
    pub(super) fn all_binds(&self, value: &Expr, code: &mut [Instr]) {
        if self.places && is_written(value) {
            for code in code.iter_mut().filter(|code| !matches!(code, Instr::At(..))) {
                *code = Instr::At(mark(value), Box::new(std::mem::replace(code, Instr::Drop)));
            }
        }
    }

    /// The body of an inline function that is put in where it is called:
    /// all that is in it and is no part of a statement of it is the call's.
    pub(super) fn of_call(&self, call: Span, code: Instr) -> Instr {
        if self.places {
            Instr::At(Mark::Expr(call), Box::new(code))
        } else {
            code
        }
    }

    /// Code of a statement that starts at `at`, or of what is as one by
    /// itself: a condition, a deferred call, the value a block gives.
    pub(super) fn of_statement(&self, at: u32, code: Instr) -> Instr {
        if self.places {
            stands(code, at)
        } else {
            code
        }
    }

    /// The same of all that was written since there were `from`
    /// instructions.
    pub(super) fn all_of_statement(&self, at: u32, from: usize, code: &mut Vec<Instr>) {
        if self.places {
            let own = code.split_off(from);
            code.extend(own.into_iter().map(|code| stands(code, at)));
        }
    }
}

/// Whether an expression is written where it says: what a pattern takes
/// apart is the statement's, and so is the value that `+=` reads.
fn is_written(e: &Expr) -> bool {
    !matches!(e.kind, ExprKind::Payload { .. } | ExprKind::Tag(_) | ExprKind::Stored)
}

/// The place of an expression: of its own operator, or of what it is where
/// a cast, a name after a dot or a `??` around it leaves it as it is, which
/// then has the place of the whole.
fn mark(e: &Expr) -> Mark {
    // (the element that `??` tests, or the place where it is one or the other)
    let chosen = |e: &Expr| matches!(e.kind, ExprKind::Coalesce { .. });
    // (the cast that is there: another around it may have left it as it is)
    let within = |of: &Expr| e.span.start <= of.span.start && of.span.end < e.span.end;
    match &e.kind {
        ExprKind::Convert(_, of) if within(of) => Mark::After(of.span.end),
        ExprKind::Convert(..) | ExprKind::View { .. } | ExprKind::Promised { .. } | ExprKind::Coalesce { .. } => Mark::Expr(e.span),
        ExprKind::Call(..) => Mark::Call(e.span),
        ExprKind::At { address, .. } if chosen(address) => Mark::Expr(e.span),
        _ => Mark::Within(e.span),
    }
}

/// An expression's place around its instruction, or around each of several.
/// One that has a place keeps it. A read or a constant by itself gets none:
/// it is for what reads it.
fn around(code: Instr, mark: Mark) -> Instr {
    match code {
        Instr::At(..) => code,
        Instr::Seq(results, parts) => Instr::Seq(results, parts.into_iter().map(|part| around(part, mark)).collect()),
        Instr::Beside(parts) => Instr::Beside(parts.into_iter().map(|part| around(part, mark)).collect()),
        code if holds_none(&code) => code,
        code => Instr::At(mark, Box::new(code)),
    }
}

/// A statement's place around its instruction, whatever places are in it.
fn stands(code: Instr, at: u32) -> Instr {
    match code {
        Instr::Seq(results, parts) => Instr::Seq(results, parts.into_iter().map(|part| stands(part, at)).collect()),
        Instr::Beside(parts) => Instr::Beside(parts.into_iter().map(|part| stands(part, at)).collect()),
        code => Instr::At(Mark::Statement(at), Box::new(code)),
    }
}

/// Whether an instruction holds no other, and is no call and no trap.
fn holds_none(code: &Instr) -> bool {
    match code {
        Instr::Op(_, operands) | Instr::Mem(_, _, operands) | Instr::Bulk(_, operands) => operands.is_empty(),
        Instr::Call(..) | Instr::Unreachable => false,
        Instr::Block { result, body, .. } | Instr::Loop { result, body, .. } => result.is_empty() && body.is_empty(),
        Instr::LocalSet(..) | Instr::LocalTee(..) | Instr::GlobalSet(..) | Instr::BrIf(..) => false,
        Instr::If { .. } | Instr::Chain { .. } | Instr::Seq(..) | Instr::Beside(_) | Instr::At(..) => false,
        Instr::I32Const(_) | Instr::I64Const(_) | Instr::F32Const(_) | Instr::F64Const(_) => true,
        Instr::LocalGet(_) | Instr::LocalTake(_) | Instr::GlobalGet(_) | Instr::GlobalTake(_) => true,
        Instr::MemorySize | Instr::Drop | Instr::Br(_) | Instr::Return => true,
    }
}
