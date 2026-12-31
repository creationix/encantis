//! An assignment to a range: `xs[a..b] = v` fills it with a value, or
//! copies as many elements into it (reference 4.8, Filling and Copying).
//!
//! What is assigned says which: a value that an element can take is a
//! fill, and anything else is what the elements are copied from. The range
//! is evaluated first, its address and then its bounds, and then the value.
//! What is not known to hold is tested where the program runs, after both
//! and before anything is written, and this is where that is decided: that
//! each range fits what it is taken of, that a copy has as many elements
//! as the range, and that their bytes are a number of 32 bits. The typed
//! tree says what is tested (`hir::Tests`), and the code that is written
//! for it proves nothing.
//!
//! A fill or a copy is a store of memory (`Checker::stored`), whatever it
//! writes, as is any other assignment through an address.

use num_bigint::BigInt;
use num_traits::Zero;

use super::check::{Checker, Named, Stored};
use super::consts::{Const, LitSet};
use super::count::Count;
use super::hints::{Fact, Shown};
use super::hir::{Bulk, Expr, ExprKind, Stmt, Test, Tests, Ty};
use super::sums::Side;
use super::types::{TyId, TyKind};
use crate::span::Span;
use crate::syntax::ast::{self, AssignOp, ExprId, StmtKind};

/// The most bytes that a number of 32 bits counts.
const MOST_BYTES: u64 = u32::MAX as u64;

/// What is known of a range where its parts were computed, for the
/// assignment that writes it or copies it to test the rest.
#[derive(Clone, Debug)]
pub struct Ranged {
    /// It fits what it is taken of
    pub proven: bool,
    /// It is a range of a many-pointer, which has no length to fit
    pub many: bool,
    /// Its bounds, each as it was where it was computed: a start that is
    /// not written is 0, and an end the length of what it is taken of
    pub start: Side,
    pub end: Side,
    /// How many elements it has, where both bounds are constants
    pub known: Option<u64>,
}

/// What a value is to the range it is assigned to.
enum Role {
    /// One number or bool
    Scalar,
    /// The value of each element
    Fill,
    /// An array held in registers, or part of a value in memory
    Array(Count),
    /// The address of the elements to copy, each of the type
    Copy(TyId),
}

const CONST_RANGE: &str = "cannot write through a const range — use *mut or []mut for mutable access";

impl<'a> Checker<'a> {
    /// `target = value`, where the target is a range.
    pub(super) fn range_assigned(&mut self, target: ExprId, op: AssignOp, value: ExprId, at: u32, out: &mut Vec<Stmt>) {
        let span = self.ast.expr(self.ungrouped(target)).span;
        if op != AssignOp::Set {
            self.error(span.start, "a range can only be assigned with =");
            return;
        }
        // (a global is one value within the statement, up to what may
        // write it: `Checker::sum`)
        self.global_sums = true;
        let settings = self.settings.len();
        self.range_filled(target, span, value, at, out);
        self.settings.truncate(settings);
        self.global_sums = false;
    }

    fn range_filled(&mut self, target: ExprId, span: Span, value: ExprId, at: u32, out: &mut Vec<Stmt>) {
        let (to, Some(ranged)) = self.tested_range(target) else {
            if let ast::ExprKind::Range { expr, .. } = &self.ast.expr(self.ungrouped(target)).kind {
                if self.unresolved_address(*expr) == Some(false) {
                    self.error(span.start, CONST_RANGE);
                }
            }
            return;
        };
        let TyKind::Slice { mutable, of: cell } = *self.types().kind(to.ty()) else { return };
        if !mutable {
            self.error(span.start, CONST_RANGE);
        }
        if self.too_many(ranged.known, cell, span) {
            return;
        }
        let count = self.count_of(&ranged);
        // (asked where the range is computed: the value may write what the
        // bounds were read from)
        let width = self.types().size(cell);
        let few = self.is_few(&ranged, count.as_ref(), width);
        // (elements may be stored before the last of the value is computed)
        self.setting_starts(at, Vec::new(), true);

        let written = self.ungrouped(value);
        let source = matches!(self.ast.expr(written).kind, ast::ExprKind::Range { .. });
        let (role, mut value_of, from) = if source {
            let (mut from, of_source) = self.tested_range(value);
            if from.is_error() {
                return;
            }
            // (one that is not proven to fit is an optional: given to each
            // element it is none where it does not fit, and copied it traps
            // there)
            let slice = from.ty();
            let unproven = of_source.as_ref().is_some_and(|of_source| !of_source.proven);
            if unproven {
                from.ty = Ty::Is(self.program.types.optional(slice));
            }
            let role = self.role(&from, cell);
            if let (true, Role::Fill, ExprKind::Range { tested, .. }) = (unproven, &role, &mut from.kind) {
                *tested = true;
            } else {
                from.ty = Ty::Is(slice);
            }
            (role, from, of_source)
        } else {
            let (role, value, laid) = self.assigned_to_elements(value, cell);
            if value.is_error() {
                // (what is wrong with an element is one mistake, and how
                // many there are another)
                if laid.is_some() {
                    self.lengths_tested(&ranged, count.as_ref(), laid, None, span);
                }
                return;
            }
            (role, value, None)
        };
        let mut tests = Tests { to: Test::unless(ranged.proven), ..Tests::default() };
        // (the count of a range of a slice or an array is one of what lies
        // in memory, and so is that of what is copied, but for a range of a
        // many-pointer, which is as long as it says)
        let held = |copied: Option<bool>| width.at_most(1u64).may() || !ranged.many || copied == Some(false) || few;
        let (value_of, copies) = match role {
            Role::Scalar | Role::Fill => {
                if matches!(role, Role::Scalar) && self.scalar_refused(target, value, &value_of, cell) {
                    return;
                }
                let Some(value_of) = self.filled_with(value, value_of, cell) else { return };
                tests.bytes = Test::unless(held(None));
                (value_of, false)
            }
            Role::Array(n) => {
                let want = self.program.types.array(n, cell);
                let value_of = self.given_to(value, value_of, want, "");
                let Some(lengths) = self.lengths_tested(&ranged, count.as_ref(), Some(n), None, span) else { return };
                if value_of.is_error() {
                    return;
                }
                tests.lengths = Test::unless(!lengths);
                // (a part of a value in memory is copied from where it
                // lies, and never held in registers)
                if matches!(value_of.kind, ExprKind::At { .. }) {
                    self.notes.body.stores.insert(value, Stored::Bytes);
                }
                (value_of, true)
            }
            Role::Copy(elem) => {
                if !self.types().same(elem, cell) && !self.types().reads_as(elem, cell, false) {
                    if from.as_ref().is_some_and(|from| !from.proven) {
                        value_of.ty = Ty::Is(self.program.types.optional(value_of.ty()));
                    }
                    let (shown, cell) = (self.shown_type(&value_of), self.show(cell));
                    self.error(value_of.span.start, format!("cannot copy {shown} into a range of {cell}"));
                    return;
                }
                if self.types().present(value_of.ty()).is_some() {
                    self.error(value_of.span.start, "the source may be none: resolve it with ?? or if let first");
                    return;
                }
                let known = match &from {
                    Some(from) => {
                        let at = self.ast.expr(written).span;
                        if self.too_many(from.known, cell, at) {
                            return;
                        }
                        from.known.map(Count::Known)
                    }
                    None => match *self.types().kind(value_of.ty()) {
                        TyKind::Slice { .. } => None,
                        _ => match self.types().pointed_len(value_of.ty()) {
                            Some(n) => Some(n),
                            None => {
                                let shown = self.show(value_of.ty());
                                let text = self.expr_text(value, 0).unwrap_or_else(|| "p".to_string());
                                self.error(value_of.span.start, format!("{shown} has no length to copy: copy a range of it, {text}[..n]"));
                                return;
                            }
                        },
                    },
                };
                let of_source = match &from {
                    Some(from) => self.count_of(from),
                    None => self.length_side(&value_of),
                };
                let Some(lengths) = self.lengths_tested(&ranged, count.as_ref(), known, of_source, span) else { return };
                tests.lengths = Test::unless(!lengths);
                tests.from = Test::unless(from.as_ref().is_none_or(|from| from.proven));
                tests.bytes = Test::unless(held(Some(from.as_ref().is_some_and(|from| from.many))));
                (value_of, true)
            }
        };
        out.push(Stmt::Bulk(Box::new(Bulk { to, value: value_of, copies, tests })));
        self.stored();
        self.count_filled(count, width, span);
    }

    /// A range that an assignment tests where it runs, wherever its bounds
    /// may be, and what is known of it: none where it is refused.
    fn tested_range(&mut self, e: ExprId) -> (Expr, Option<Ranged>) {
        let span = self.ast.expr(self.ungrouped(e)).span;
        let around = self.tested.replace(span);
        self.ranged = None;
        let value = self.infer(e);
        self.tested = around;
        let ranged = self.ranged.take();
        if value.is_error() {
            return (value, None);
        }
        (value, ranged)
    }

    /// Of a parameter that is written as an address of what did not
    /// resolve: whether it writes, as it is written, which is all that is
    /// kept of its type. None for any other expression.
    pub(super) fn unresolved_address(&self, e: ExprId) -> Option<bool> {
        let ast::ExprKind::Ident(name) = &self.ast.expr(self.ungrouped(e)).kind else { return None };
        let Some((Named::Local { local, param: true, .. }, 0, _)) = self.scoped(&name.text) else { return None };
        let local = &self.locals[local.0 as usize];
        let written = self.source.get(local.at as usize + local.name.len()..).unwrap_or_default();
        let written = written.trim_start().strip_prefix(':').unwrap_or_default().trim_start();
        let of = ["*", "[]", "[*]"].iter().find_map(|address| written.strip_prefix(address))?;
        (local.ty == TyId::ERROR).then(|| of.trim_start().starts_with("mut"))
    }

    /// The count of a range as a sum: its end less its start. None where
    /// that is a sum of too many values.
    fn count_of(&mut self, range: &Ranged) -> Option<Side> {
        let sum = range.end.sum.add(&range.start.sum, u32::MAX)?;
        Some(match sum.as_number() {
            Some(n) => Side::of_number(u64::from(n)),
            None => Side { number: None, id: Some(self.sum_id(&sum)), sum, typed: None },
        })
    }

    /// A range of a constant length is no more bytes than 32 bits count.
    fn too_many(&mut self, known: Option<u64>, cell: TyId, at: Span) -> bool {
        let Some(n) = known else { return false };
        // (as many of elements whose size is not known may be few enough)
        let Some(each) = self.types().size(cell).known() else { return false };
        let bytes = u128::from(n) * u128::from(each);
        if bytes <= u128::from(MOST_BYTES) {
            return false;
        }
        let shown = self.show(cell);
        self.error(at.start, format!("a range of {n} {shown} is {bytes} bytes, more than memory holds"));
        true
    }

    /// Whether the elements of a range of a many-pointer are known to be
    /// no more bytes than a number of 32 bits counts: they are as many as
    /// a slice of elements as wide has, or their number is known to be at
    /// most that many, or the end of the range is, which its start is not
    /// past.
    fn is_few(&mut self, range: &Ranged, count: Option<&Side>, width: Count) -> bool {
        let Some(width) = width.known().filter(|&width| width > 1) else { return true };
        let limit = Side::of_number(MOST_BYTES / width);
        if let Some(count) = count {
            let length = |id| self.state.as_ref().map_or(0, |state| state.facts.length_of(id));
            if count.id.is_some_and(|id| length(id) >= width) || self.at_most(count, &limit, false) {
                return true;
            }
        }
        self.at_most(&range.end, &limit, false) && self.at_most(&range.start, &range.end, false)
    }

    /// Whether the two lengths of a copy are compared where it runs: not
    /// where both are known, nor where they are one sum, whatever that
    /// comes to. None where they are known to differ, which is said.
    fn lengths_tested(
        &mut self,
        to: &Ranged,
        count: Option<&Side>,
        known: Option<Count>,
        of_source: Option<Side>,
        at: Span,
    ) -> Option<bool> {
        if let (Some(n), Some(m)) = (to.known, known) {
            if m.is(n).no() {
                self.error(at.start, format!("cannot copy {m} elements into a range of {n}"));
                return None;
            }
            return Some(false);
        }
        let of_source = of_source.or_else(|| known.map(|len| self.side_of_len(len)));
        let (Some(count), Some(of_source)) = (count, of_source) else { return Some(true) };
        if count.sum == of_source.sum {
            return Some(false);
        }
        // (with the number a variable was given in its place)
        let given = |checker: &Self, side: &Side| checker.as_given(side).map_or_else(|| side.sum.clone(), |side| side.sum);
        Some(given(self, count) != given(self, &of_source))
    }

    /// A fill or a copy that ran had a count of so many elements at most
    /// that their bytes are a number of 32 bits, as that was known or
    /// tested. Where the size of an element is not known nothing is said of
    /// it: a type parameter may be of one byte.
    fn count_filled(&mut self, count: Option<Side>, width: Count, target: Span) {
        let (Some(Side { number: None, id: Some(id), .. }), Some(width @ 2..)) = (count, width.known()) else { return };
        let Some(state) = &mut self.state else { return };
        state.facts.filled(id, Count::Known(MOST_BYTES / width));
        self.hints.since = self.made.get();
        self.hints.said(Fact::Filled(id), Count::Known(0), Shown::of(target), Shown::of(target));
    }

    /// What a value is to a range of elements of a type, by its own type,
    /// with the ranges that `m[1] = v` would find in it: a value that can be
    /// assigned to one element is a fill (reference 4.8).
    fn role(&mut self, value: &Expr, cell: TyId) -> Role {
        if !matches!(value.ty, Ty::Is(_)) {
            return Role::Scalar;
        }
        let ty = self.with_ranges(value);
        let types = self.types();
        // (an optional is given to an optional element, and is else no
        // elements to copy until it is known to be there)
        match *types.kind(types.there(ty)) {
            TyKind::Int { .. } | TyKind::F32 | TyKind::F64 | TyKind::Bool => Role::Scalar,
            TyKind::Array { len, .. } => {
                if self.is_element(ty, cell) {
                    Role::Fill
                } else {
                    Role::Array(len)
                }
            }
            TyKind::Slice { of: elem, .. } | TyKind::Many { to: elem, .. } | TyKind::Terminated { elem } => {
                if types.converts(ty, cell) {
                    Role::Fill
                } else {
                    Role::Copy(elem)
                }
            }
            TyKind::Pointer { to, .. } => match *types.kind(to) {
                TyKind::Array { elem, .. } if !self.is_one(value, cell) => Role::Copy(elem),
                _ => Role::Fill,
            },
            _ => Role::Fill,
        }
    }

    /// Whether the address of an array is one element of the type. Of a
    /// literal given no type: whether it is laid out as one, by itself.
    fn is_one(&self, value: &Expr, cell: TyId) -> bool {
        let types = self.types();
        let Some(literals) = self.open_literals(value) else { return types.converts(value.ty(), cell) };
        literals.iter().all(|literal| match (&literal.value.ty, types.kind(cell)) {
            (&Ty::Is(literal), &TyKind::Pointer { mutable: false, to }) => self.is_element(literal, to),
            (&Ty::Is(literal), &TyKind::Slice { mutable: false, of }) => {
                matches!(*types.written(literal), TyKind::Array { elem, .. } if self.is_element(elem, of))
            }
            _ => false,
        })
    }

    /// Whether an array held by value is an element of the type: as many
    /// elements, each of the element's type or a literal that fits it.
    pub(super) fn is_element(&self, have: TyId, cell: TyId) -> bool {
        let types = self.types();
        match (types.written(have), types.kind(cell)) {
            (TyKind::Array { len: a, elem: from }, TyKind::Array { len: b, elem: to }) => a.is(*b).may() && self.is_element(*from, *to),
            (TyKind::Lit(set), _) if types.is_number(cell) => {
                let probe = Expr { kind: ExprKind::Error, ty: Ty::Lit(set.clone()), span: Span::new(0, 0) };
                self.literal_problem(&probe, set, cell, super::expr::Taken::Nothing).is_none()
            }
            (TyKind::Lit(_), _) => false,
            (TyKind::Tuple(from), TyKind::Tuple(to)) if types.literal(have) => {
                from.len() == to.len()
                    && from.iter().zip(to).all(|(f, t)| (f.name.is_none() || f.name == t.name) && self.is_element(f.ty, t.ty))
            }
            _ => self.passes(have, cell) || types.converts(have, cell),
        }
    }

    /// A value that is no range, and what it is to a range of elements of
    /// the type. A literal whose form says which it is takes its type from
    /// the element where it is read; any other value is read as it is by
    /// itself. With how many elements a literal has that is refused.
    fn assigned_to_elements(&mut self, value: ExprId, cell: TyId) -> (Role, Expr, Option<Count>) {
        let ast = self.ast;
        match &ast.expr(self.ungrouped(value)).kind {
            // (a none takes its type from the element)
            ast::ExprKind::Tuple(_) | ast::ExprKind::None => return (Role::Fill, self.check_to(value, cell, "fill value: "), None),
            ast::ExprKind::Array(_) | ast::ExprKind::Repeat { .. } if !self.types().is_array(cell) => {
                if let Some(n) = self.elements_written(value) {
                    let want = self.program.types.array(n, cell);
                    return (Role::Array(n.into()), self.check_to(value, want, ""), Some(n.into()));
                }
            }
            _ => {}
        }
        let value = self.infer(value);
        let role = self.role(&value, cell);
        // The address of a literal given no type: its elements are laid out
        // as those of the range are
        let len = match value.ty {
            Ty::Is(ty) => self.types().pointed_len(ty),
            Ty::Lit(_) => None,
        };
        if let (Role::Copy(_), Some(len), true) = (&role, len, self.open_literals(&value).is_some()) {
            let elements = self.program.types.array(len, cell);
            let want = self.program.types.pointer(false, elements);
            let value = self.coerce(value, want, "");
            let laid = value.is_error().then_some(len);
            return (Role::Copy(cell), value, laid);
        }
        (role, value, None)
    }

    /// How many elements an array literal is written with: none where a
    /// string among them may be several.
    fn elements_written(&mut self, e: ExprId) -> Option<u32> {
        let ast = self.ast;
        match &ast.expr(self.ungrouped(e)).kind {
            ast::ExprKind::Array(elements) => {
                (!elements.iter().any(|&element| self.string_bytes(element).is_some())).then_some(elements.len() as u32)
            }
            ast::ExprKind::Repeat { value, count } if self.string_bytes(*value).is_none() => self.repeat_count(*count),
            _ => None,
        }
    }

    /// The value of each element. None where it is refused, which is said.
    fn filled_with(&mut self, written: ExprId, value: Expr, cell: TyId) -> Option<Expr> {
        const PLACE: &str = "fill value: ";
        // 0 for a struct whose fields are numbers: its zero is a literal
        if let (TyKind::Tuple(_), Some(zero)) = (self.types().kind(cell), self.zero_literal(cell)) {
            if self.written_zero(written) {
                let (from, to, one) = (self.show_ty(&value.ty), self.show(cell), self.types().show_a(cell));
                self.error(value.span.start, format!("{PLACE}cannot assign {from} to {to}: a fill takes {one}, such as {zero}"));
                return None;
            }
        }
        if let Some(refused) = self.codepoint_as_address(written, cell, PLACE) {
            debug_assert!(refused.is_error());
            return None;
        }
        let value = self.given_to(written, value, cell, PLACE);
        (!value.is_error()).then_some(value)
    }

    /// A value that was read as it is by itself, given to a place.
    fn given_to(&mut self, written: ExprId, value: Expr, want: TyId, prefix: &str) -> Expr {
        // (a literal refused is written out again with how to lay it out)
        let around = self.coerced.replace(written);
        let value = self.coerce(value, want, prefix);
        self.coerced = around;
        value
    }

    /// A number fills no pointers: `t[..] = 0` would point every element
    /// at the address 0. Nor does it fill rows, which are arrays: each row
    /// is filled. Whether that is said of a scalar.
    fn scalar_refused(&mut self, target: ExprId, written: ExprId, value: &Expr, cell: TyId) -> bool {
        let number = self.expr_text(written, 0).unwrap_or_else(|| "n".to_string());
        if self.types().is_address(cell) && matches!(&value.ty, Ty::Lit(LitSet::Ints(_))) {
            let zero = matches!(value.known(), Some((Const::Int(ref n), _)) if (n % (BigInt::from(1u64) << 32u32)).is_zero());
            let how = if zero || self.written_zero(written) {
                self.null_hint(cell)
            } else {
                format!("for an address, write {number} as {}", self.show(cell))
            };
            self.error(value.span.start, format!("a fill of pointers takes a pointer, not a number: {how}"));
            return true;
        }
        if !self.types().is_array(cell) {
            return false;
        }
        let ast::ExprKind::Range { expr: of, .. } = &self.ast.expr(self.ungrouped(target)).kind else { return false };
        let of = self.expr_text(*of, 0).unwrap_or_else(|| "t".to_string());
        let row = self.show(cell);
        self.error(
            value.span.start,
            format!("a fill of {of}'s rows takes a row, {row}, not a number: to fill each row, write for i in {of}.len {{ {of}[i][..] = {number} }}"),
        );
        true
    }

    /// The literal of a value of a type whose every number is zero: `(0,
    /// 0.0)` of a struct of an integer and a float. None where a part is no
    /// number.
    fn zero_literal(&self, ty: TyId) -> Option<String> {
        let types = self.types();
        if types.is_float(ty) {
            return Some("0.0".to_string());
        }
        if types.int(ty).is_some() {
            return Some("0".to_string());
        }
        let fields = types.fields(ty)?;
        let parts: Vec<String> = fields.iter().map(|field| self.zero_literal(field.ty)).collect::<Option<_>>()?;
        match (&parts[..], fields.first().and_then(|field| field.name.as_ref())) {
            ([], _) => None,
            // (`(0)` is a 0 in parentheses: a struct of one field names it)
            ([one], name) => name.map(|name| format!("({name}: {one})")),
            _ => Some(format!("({})", parts.join(", "))),
        }
    }

    /// Whether a value is written as the number 0, or is an `if` that gives
    /// it whichever branch gives the value.
    fn written_zero(&self, e: ExprId) -> bool {
        let ast = self.ast;
        match &ast.expr(self.standing(e)).kind {
            ast::ExprKind::Int { digits, .. } => digits.bytes().all(|digit| digit == b'0' || digit == b'_'),
            ast::ExprKind::If { branches, else_block: Some(otherwise) } => {
                let blocks: Vec<_> = branches.iter().map(|branch| branch.block).chain([*otherwise]).collect();
                blocks.iter().all(|&block| match ast.block(block).stmts.last().map(|&last| &ast.stmt(last).kind) {
                    Some(StmtKind::Expr(value)) => self.written_zero(*value),
                    // (a branch that leaves gives no value)
                    Some(
                        StmtKind::Return { when: None, .. } | StmtKind::Break { when: None, .. } | StmtKind::Continue { when: None, .. },
                    ) => true,
                    _ => false,
                })
            }
            _ => false,
        }
    }
}
