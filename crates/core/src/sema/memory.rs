//! Memory (reference 9 and 11.4): pointers, places in memory, `data` and
//! the literals `&` lays out.
//!
//! A place in memory is a node of the typed tree, `ExprKind::At`: an
//! address, bytes on from it, and the type of what lies there. A field of
//! it is the node with the field's offset and type, so an array inside a
//! struct in memory is reached where it lies, and `&` of the node is its
//! address. A write names the node (`Stmt::Store`).

use num_bigint::BigInt;
use num_traits::ToPrimitive;

use super::check::{Checker, Named, Symbol};
use super::consts::Const;
use super::expr::Taken;
use super::hir::{DataId, Datum, Expr, ExprKind, Lay, Ty};
use super::types::{TyId, TyKind};
use crate::span::Span;
use crate::syntax::ast::{self, ExprId, TypeKind, UnOp};

/// Whether slices are checked yet.
const SLICES: bool = false;

fn is(ty: TyId) -> Ty {
    Ty::Is(ty)
}

/// A `data` declaration: its type once its value is checked.
#[derive(Clone, Copy, Debug)]
pub enum DataState {
    Pending,
    Done(TyId, DataId),
    Refused,
}

impl<'a> Checker<'a> {
    // ------------------------------------------------------------------ types

    /// `*T`, `*mut T`, `*[!]T`.
    pub fn pointer_type(&mut self, mutable: bool, to: ast::TypeId, span: Span) -> TyId {
        if let TypeKind::Array { len: ast::ArrayLen::NullTerminated, of, .. } = &self.ast.ty(to).kind {
            let elem = self.pointee(*of);
            if elem == TyId::ERROR {
                return TyId::ERROR;
            }
            if mutable {
                self.unsupported(span, "a writable array that a zero ends");
                return TyId::ERROR;
            }
            return self.program.types.terminated(elem);
        }
        let to = self.pointee(to);
        if to == TyId::ERROR {
            return TyId::ERROR;
        }
        self.program.types.pointer(mutable, to)
    }

    pub fn many_type(&mut self, mutable: bool, to: ast::TypeId) -> TyId {
        let to = self.pointee(to);
        if to == TyId::ERROR {
            return TyId::ERROR;
        }
        self.program.types.many(mutable, to)
    }

    pub fn slice_type(&mut self, mutable: bool, of: ast::TypeId, span: Span) -> TyId {
        if !SLICES {
            self.unsupported(span, "a slice type");
            return TyId::ERROR;
        }
        let of = self.pointee(of);
        if of == TyId::ERROR {
            return TyId::ERROR;
        }
        self.program.types.slice(mutable, of)
    }

    /// The type behind a pointer: a declared type that is being resolved
    /// is named there, and stands in for itself until it is.
    fn pointee(&mut self, ty: ast::TypeId) -> TyId {
        let was = std::mem::replace(&mut self.behind_pointer, true);
        let resolved = self.resolve_type(ty);
        self.behind_pointer = was;
        resolved
    }

    // ----------------------------------------------------------------- places

    /// The place a pointer points to.
    pub fn place_at(&self, address: Expr, ty: TyId, span: Span) -> Expr {
        Expr { kind: ExprKind::At { address: Box::new(address), offset: 0, element: 0 }, ty: is(ty), span }
    }

    /// Whether a place in memory is written through its address.
    pub fn place_writable(&self, place: &Expr) -> bool {
        match &place.kind {
            ExprKind::At { address, .. } => self.types().writable(address.ty()),
            _ => false,
        }
    }

    /// `p.*`: what a pointer points to.
    pub fn deref(&mut self, operand: ExprId, span: Span) -> Expr {
        let value = self.infer(operand);
        let value = self.defaulted(value, Taken::Nothing);
        if value.is_error() {
            return Expr::error(span);
        }
        let ty = value.ty();
        match *self.types().kind(ty) {
            TyKind::Pointer { to, .. } => {
                if self.types().open(to) {
                    self.unsupported(span, "a type that names itself, read where it is declared");
                    return Expr::error(span);
                }
                self.place_at(value, to, span)
            }
            TyKind::Many { .. } => {
                let shown = self.show(ty);
                self.error(span.start, format!("cannot use .* on {shown} - use [0] to access the first element"));
                Expr::error(span)
            }
            TyKind::Slice { .. } | TyKind::Terminated { .. } => {
                self.unsupported(span, "this dereference");
                Expr::error(span)
            }
            _ => {
                let shown = self.show(ty);
                self.error(span.start, format!("cannot dereference non-pointer type {shown}"));
                Expr::error(span)
            }
        }
    }

    /// The address of a place in memory: `&p.x`. An element a constant
    /// picks from an array is that many bytes on from the array's address.
    fn address_of(&mut self, place: Expr, span: Span) -> Expr {
        let ty = place.ty();
        let ExprKind::At { address, offset, element } = place.kind else { return Expr::error(span) };
        let mutable = self.types().writable(address.ty());
        let pointer = self.program.types.pointer(mutable, ty);
        let inner = offset - element;
        let base =
            if inner == 0 { *address } else { Expr { kind: ExprKind::Offset { base: address, offset: inner }, ty: is(pointer), span } };
        let mut value = if element == 0 {
            base
        } else {
            Expr { kind: ExprKind::Offset { base: Box::new(base), offset: element }, ty: is(pointer), span }
        };
        value.ty = is(pointer);
        value.span = span;
        value
    }

    /// `&x`: the address of a place in memory, or of a literal laid out.
    pub fn reference(&mut self, operand: ExprId, span: Span, want: Option<TyId>) -> Expr {
        let value = match want {
            Some(want) => self.check_to(operand, want, ""),
            None => {
                let value = self.infer(operand);
                if matches!(value.kind, ExprKind::At { .. }) {
                    value
                } else {
                    self.defaulted(value, Taken::Nothing)
                }
            }
        };
        if value.is_error() {
            return Expr::error(span);
        }
        match &value.kind {
            ExprKind::At { .. } => self.address_of(value, span),
            ExprKind::Local(_) | ExprKind::Global(_) | ExprKind::Part { .. } if self.is_variable(&value) => {
                let ty = value.ty();
                if self.types().is_pointer(ty) {
                    let (name, shown) = (value.span.text(self.source).to_string(), self.show(ty));
                    self.error(span.start, format!("'{name}' is already a pointer ({shown}): drop the &"));
                } else {
                    self.unsupported(span, "the address of a variable");
                }
                Expr::error(span)
            }
            _ => {
                let cell = self.cell(value, false, span);
                // (given no type, a literal has the one it has by default)
                if let (None, ExprKind::Data(id) | ExprKind::Cell { data: id, .. }) = (want, &cell.kind) {
                    if self.literal_form(operand) {
                        self.open_cells.insert(*id);
                    }
                }
                cell
            }
        }
    }

    /// Whether a value is, or may be, the address of a literal laid out
    /// with the type it has by default.
    pub fn gives_open_cell(&self, value: &Expr) -> bool {
        let mut found = false;
        value.each(&mut |e| {
            if let ExprKind::Data(id) | ExprKind::Cell { data: id, .. } = &e.kind {
                found |= self.open_cells.contains(id) || self.strings.contains_key(id);
            }
        });
        found
    }

    /// Whether an expression is a variable or a part of one.
    fn is_variable(&self, value: &Expr) -> bool {
        match &value.kind {
            ExprKind::Local(_) | ExprKind::Global(_) => true,
            ExprKind::Part { of, .. } => self.is_variable(of),
            _ => false,
        }
    }

    // ------------------------------------------------------------------ cells

    /// A value laid out in memory, and its address. Its constant parts are
    /// its bytes; what is known only where the program runs is stored
    /// there each time the address is asked for.
    pub fn cell(&mut self, value: Expr, mutable: bool, span: Span) -> Expr {
        let ty = value.ty();
        if self.types().size(ty) == 0 && self.types().count(ty) > 0 {
            self.unsupported(span, "this literal in memory");
            return Expr::error(span);
        }
        let mut stores = Vec::new();
        let Some(bytes) = self.lay_of(value, 0, &mut stores) else {
            self.unsupported(span, "this literal in memory");
            return Expr::error(span);
        };
        if !stores.is_empty() && self.constant {
            self.unsupported(span, "a literal in memory with a part that is no constant");
            return Expr::error(span);
        }
        let own = mutable || !stores.is_empty();
        let data = self.datum(Datum {
            bytes,
            align: self.types().align(ty) as u8,
            own,
            first: false,
            late: self.cx.test.is_some(),
            at: None,
            name: None,
            span,
        });
        let pointer = self.program.types.pointer(mutable, ty);
        let kind = if stores.is_empty() { ExprKind::Data(data) } else { ExprKind::Cell { data, stores } };
        Expr { kind, ty: is(pointer), span }
    }

    pub fn datum(&mut self, datum: Datum) -> DataId {
        // (an expression checked again lays its literal out once)
        let key = (datum.span.start, datum.span.end, datum.first);
        if let Some(&id) = self.cells.get(&key) {
            self.program.data[id.0 as usize] = datum;
            return id;
        }
        let id = DataId(self.program.data.len() as u32);
        self.program.data.push(datum);
        self.cells.insert(key, id);
        id
    }

    /// The bytes of a value as it lies in memory, `at` bytes into its
    /// cell. A part that is no constant is zeros, and is given with where
    /// it lies. None for a value that has no bytes of its own.
    fn lay_of(&mut self, value: Expr, at: u32, stores: &mut Vec<(u32, Expr)>) -> Option<Lay> {
        let ty = value.ty();
        let size = self.types().size(ty);
        match value.kind {
            ExprKind::Tuple { parts, order, .. } => {
                if matches!(self.types().kind(ty), TyKind::Slice { .. }) {
                    let mut out = Vec::new();
                    for (i, part) in parts.into_iter().enumerate() {
                        out.push(self.lay_of(part, at + 4 * i as u32, stores)?);
                    }
                    return Some(Lay::Seq(out));
                }
                // Each part where its field lies. The stores run in the
                // order the parts are written.
                let count = parts.len();
                let field_of: Vec<usize> = match &order {
                    None => (0..count).collect(),
                    Some(order) => {
                        let mut field_of = vec![0; count];
                        for (field, &part) in order.iter().enumerate() {
                            field_of[part as usize] = field;
                        }
                        field_of
                    }
                };
                let mut laid: Vec<Option<Lay>> = (0..count).map(|_| None).collect();
                for (part, value) in parts.into_iter().enumerate() {
                    let field = field_of[part];
                    let offset = self.types().offset_of(ty, field) as u32;
                    laid[field] = Some(self.lay_of(value, at + offset, stores)?);
                }
                Some(Lay::Seq(laid.into_iter().map(|l| l.unwrap_or(Lay::Zeros(0))).collect()))
            }
            ExprKind::Repeat(element, n) => {
                let mut inner = Vec::new();
                let each = self.types().size(element.ty());
                let one = self.lay_of(*element, at, &mut inner)?;
                if !inner.is_empty() {
                    // (each copy of a part that is computed is stored)
                    if n as u64 * inner.len() as u64 > 4096 {
                        return None;
                    }
                    for i in 0..n {
                        for (offset, value) in &inner {
                            stores.push((offset + i * each as u32, value.clone()));
                        }
                    }
                }
                Some(Lay::Repeat(Box::new(one), n as u64))
            }
            ExprKind::Convert(_, inner) if self.is_compound(ty) => {
                let mut inner = *inner;
                inner.ty = is(ty);
                self.lay_of(inner, at, stores)
            }
            ExprKind::Data(id) => Some(Lay::Address(id, 0)),
            ExprKind::Offset { ref base, offset } if matches!(base.kind, ExprKind::Data(_)) => {
                let ExprKind::Data(id) = base.kind else { return None };
                Some(Lay::Address(id, offset))
            }
            _ => {
                let scalar = !self.is_compound(ty) && !matches!(self.types().kind(ty), TyKind::Slice { .. });
                if scalar {
                    if let Some(c) = self.constant_value(&value) {
                        return Some(Lay::Bytes(self.const_bytes(&c, ty)?));
                    }
                }
                if size == 0 {
                    return Some(Lay::Zeros(0));
                }
                stores.push((at, value));
                Some(Lay::Zeros(size))
            }
        }
    }

    /// A constant of a scalar type as its bytes in memory.
    fn const_bytes(&self, c: &Const, ty: TyId) -> Option<Vec<u8>> {
        let size = self.types().size(ty) as usize;
        Some(match c {
            Const::Bool(b) => vec![*b as u8],
            Const::Int(v) => {
                let bits = super::consts::low_bits(v);
                bits.to_le_bytes()[..size.min(8)].to_vec()
            }
            Const::Float(f) => match size {
                4 => f.to_f32().to_bits().to_le_bytes().to_vec(),
                8 => f.value.to_bits().to_le_bytes().to_vec(),
                _ => return None,
            },
        })
    }

    /// A string: its bytes laid out, and their address, a `*[N]u8`.
    pub fn string(&mut self, bytes: &[u8], span: Span) -> Expr {
        let len = bytes.len() as u32;
        let data = self.datum(Datum {
            bytes: Lay::Bytes(bytes.to_vec()),
            align: 1,
            own: false,
            first: false,
            late: self.cx.test.is_some(),
            at: None,
            name: None,
            span,
        });
        let array = self.program.types.array(len, TyId::U8);
        let pointer = self.program.types.pointer(false, array);
        self.strings.insert(data, bytes.to_vec());
        Expr { kind: ExprKind::Data(data), ty: is(pointer), span }
    }

    /// A string given to a place that takes an array a zero ends: it is
    /// laid out with the zero after it, before the other data.
    pub fn terminated_string(&mut self, value: &Expr, want: TyId) -> Option<Expr> {
        let ExprKind::Data(id) = value.kind else { return None };
        let TyKind::Terminated { elem } = *self.types().kind(want) else { return None };
        let bytes = self.strings.get(&id)?.clone();
        if !self.types().same(elem, TyId::U8) {
            return None;
        }
        let mut with_zero = bytes;
        with_zero.push(0);
        let data = self.datum(Datum {
            bytes: Lay::Bytes(with_zero),
            align: 1,
            own: false,
            first: true,
            late: self.cx.test.is_some(),
            at: None,
            name: None,
            span: value.span,
        });
        Some(Expr { kind: ExprKind::Data(data), ty: is(want), span: value.span })
    }

    // ------------------------------------------------------------------- data

    /// `data name = value`, `data name: T = value`: the value is laid out
    /// when the program is compiled, and the name is its address.
    pub fn data_decl(&mut self, id: usize, d: &'a ast::DataDecl, span: Span) {
        let name_at = d.name.span.start;
        // (its name is an address, whatever lies there)
        self.program.uses_memory = true;
        if d.place.is_some() {
            self.unsupported(span, "data placed at an address");
            self.datas[id] = DataState::Refused;
            return;
        }
        let declared = d.ty.map(|ty| self.resolve_type(ty));
        // `mut` before the value: the cell is written when the program runs
        let ast = self.ast;
        let (mutable, written) = match &ast.expr(d.value).kind {
            ast::ExprKind::Unary { op: UnOp::Mut, operand } => (true, *operand),
            _ => (false, d.value),
        };
        // A string is laid out as it is, and the name is its address
        let mut inner = written;
        while let ast::ExprKind::Paren(next) = &ast.expr(inner).kind {
            inner = *next;
        }
        if let ast::ExprKind::Str(_) = &ast.expr(inner).kind {
            let value = match declared {
                Some(declared) => self.check_to(written, declared, ""),
                None => self.infer(written),
            };
            self.datas[id] = match value.kind {
                ExprKind::Data(data) if !mutable => {
                    self.program.data[data.0 as usize].name = Some(d.name.text.clone());
                    DataState::Done(value.ty(), data)
                }
                ExprKind::Data(_) => {
                    self.unsupported(span, "a string that is written");
                    DataState::Refused
                }
                _ => DataState::Refused,
            };
            return;
        }
        let value = match declared {
            Some(TyId::ERROR) => {
                self.infer(written);
                Expr::error(span)
            }
            Some(declared) => match *self.types().kind(declared) {
                TyKind::Pointer { mutable: writes, to } => {
                    if writes != mutable {
                        self.unsupported(span, "data whose type and value differ in whether they are written");
                        self.infer(written);
                        Expr::error(span)
                    } else {
                        self.check_to(written, to, "")
                    }
                }
                _ => {
                    self.unsupported(span, "data of a type that is no pointer");
                    self.infer(written);
                    Expr::error(span)
                }
            },
            None => {
                let value = self.infer(written);
                self.defaulted(value, Taken::Any)
            }
        };
        if value.is_error() {
            self.datas[id] = DataState::Refused;
            return;
        }
        let ty = value.ty();
        let mut stores = Vec::new();
        let size = self.types().size(ty);
        let Some(bytes) = self.lay_of(value, 0, &mut stores) else {
            self.unsupported(span, "this data");
            self.datas[id] = DataState::Refused;
            return;
        };
        if !stores.is_empty() || (size == 0 && self.types().count(ty) > 0) {
            self.unsupported(span, "data with a part that is no constant");
            self.datas[id] = DataState::Refused;
            return;
        }
        let align = self.types().align(ty) as u8;
        let data = self.datum(Datum {
            bytes,
            align,
            own: mutable,
            first: false,
            late: false,
            at: None,
            name: Some(d.name.text.clone()),
            span: Span::new(name_at, name_at),
        });
        let pointer = declared.unwrap_or_else(|| self.program.types.pointer(mutable, ty));
        self.datas[id] = DataState::Done(pointer, data);
    }

    /// A `data`'s name read: its address.
    pub fn data_name(&mut self, id: usize, span: Span) -> Expr {
        match self.datas[id] {
            DataState::Done(ty, data) => Expr { kind: ExprKind::Data(data), ty: is(ty), span },
            DataState::Pending => {
                self.unsupported(span, "data named before it is declared");
                Expr::error(span)
            }
            DataState::Refused => Expr::error(span),
        }
    }

    // ---------------------------------------------------------------- indexes

    /// Whether an index is known to be below a length: the one place that
    /// is asked. A constant is, and so is an integer whose type says it.
    pub fn index_proven(&self, index: &Expr, len: u64) -> bool {
        if let Some(Const::Int(n)) = self.index_number(index) {
            return n.to_u64().is_some_and(|n| n < len);
        }
        match index.ty {
            Ty::Is(ty) => self.types().bound(ty).is_some_and(|bound| bound <= len),
            Ty::Lit(_) => false,
        }
    }

    fn index_number(&self, index: &Expr) -> Option<Const> {
        match (&index.ty, index.constant()) {
            (Ty::Lit(set), _) => set.single(),
            (_, Some(c)) => Some(c.clone()),
            _ => self.constant_value(index),
        }
    }

    /// An index as it is used: an integer of at most 32 bits.
    fn index_value(&mut self, index: ExprId) -> Option<Expr> {
        let at = self.ast.expr(index).span.start;
        let value = self.infer(index);
        if value.is_error() {
            return None;
        }
        let integer = match &value.ty {
            Ty::Lit(set) => set.is_int(),
            Ty::Is(ty) => self.types().int(*ty).is_some_and(|(bits, _)| bits <= 32),
        };
        if !integer {
            let shown = self.show_ty(&value.ty);
            self.error(at, format!("an index must be an integer of at most 32 bits, not {shown}"));
            return None;
        }
        let value = self.defaulted(value, Taken::Nothing);
        (!value.is_error()).then_some(value)
    }

    /// `p[i]` where `p` is an address or an array that lies in memory.
    /// None where `value` is neither: the caller says what it is.
    pub fn index_memory(&mut self, value: Expr, index: ExprId, span: Span) -> Result<Expr, Expr> {
        let ty = value.ty();
        let types = self.types();
        let (elem, len, shown_of) = match *types.kind(ty) {
            TyKind::Array { len, elem } if matches!(value.kind, ExprKind::At { .. }) => (elem, Some(len), types.bare(ty)),
            TyKind::Pointer { to, .. } => match *types.kind(to) {
                TyKind::Array { len, elem } => (elem, Some(len), ty),
                // What a pointer points to is its one element
                _ => {
                    let Some(index) = self.index_value(index) else { return Ok(Expr::error(span)) };
                    if !matches!(self.index_number(&index), Some(Const::Int(n)) if n == BigInt::from(0)) {
                        let (shown, elem) = (self.show(ty), self.show(to));
                        self.error(
                            index.span.start,
                            format!("cannot index {shown} past its one element: read it with .*, or index a [*]{elem}"),
                        );
                        return Ok(Expr::error(span));
                    }
                    return Ok(self.place_at(value, to, span));
                }
            },
            TyKind::Many { to, .. } => (to, None, ty),
            _ => return Err(value),
        };
        let Some(index) = self.index_value(index) else { return Ok(Expr::error(span)) };
        let number = self.index_number(&index);
        if let (Some(len), Some(Const::Int(n))) = (len, &number) {
            if !n.to_u32().is_some_and(|i| i < len) {
                let shown = self.show(shown_of);
                self.error(index.span.start, format!("index {n} out of bounds for {shown}"));
                return Ok(Expr::error(span));
            }
        }
        if self.types().open(elem) {
            self.unsupported(span, "a type that names itself, read where it is declared");
            return Ok(Expr::error(span));
        }
        if let Some(len) = len {
            if !self.index_proven(&index, len as u64) {
                self.range_error(index.span.start, "an index that is not known to be in bounds".to_string());
                return Ok(Expr::error(span));
            }
        }
        let size = self.types().size(elem) as u32;
        // An element of an array in place that a constant picks is where
        // the array is, that many bytes on
        if matches!(self.types().kind(ty), TyKind::Array { .. }) {
            if let Some(Const::Int(n)) = &number {
                return Ok(self.part(value, n.to_usize().unwrap_or(0), span));
            }
            let array = self.address_of(value, span);
            let address = self.moved(array, index, size, false, elem, span);
            return Ok(self.place_at(address, elem, span));
        }
        let address = self.moved(value, index, size, false, elem, span);
        Ok(self.place_at(address, elem, span))
    }

    /// An address moved by a number of elements: the address of one of them.
    fn moved(&mut self, base: Expr, index: Expr, size: u32, back: bool, elem: TyId, span: Span) -> Expr {
        let mutable = self.types().writable(base.ty());
        let pointer = self.program.types.pointer(mutable, elem);
        Expr { kind: ExprKind::Move { base: Box::new(base), index: Box::new(index), size, back }, ty: is(pointer), span }
    }

    /// An operator with an address among its operands. The operands
    /// back where neither is one.
    pub fn pointer_operands(&mut self, op: ast::BinOp, a: Expr, b: Expr, span: Span) -> Result<Expr, Box<(Expr, Expr)>> {
        let pointer = |ty: &Ty| matches!(ty, Ty::Is(ty) if self.types().is_pointer(*ty));
        if !pointer(&a.ty) && !pointer(&b.ty) {
            return Err(Box::new((a, b)));
        }
        Ok(self.pointer_arithmetic(op, a, b, span))
    }

    /// A cast from or to an address. The value back where neither is one.
    pub fn pointer_cast_of(&mut self, value: Expr, to: TyId, how: ast::Conversion, span: Span) -> Result<Expr, Expr> {
        let from = value.ty();
        if !self.types().is_pointer(from) && !self.types().is_pointer(to) {
            return Err(value);
        }
        Ok(self.pointer_cast(value, to, how, span))
    }

    /// `&literal` given to a place of a pointer type: the literal is of
    /// the type the pointer points to. None for any other expression.
    pub fn reference_to(&mut self, e: ExprId, want: TyId, prefix: &str) -> Option<Expr> {
        let ast = self.ast;
        let mut inner = e;
        while let ast::ExprKind::Paren(next) = &ast.expr(inner).kind {
            inner = *next;
        }
        let ast::ExprKind::Unary { op: UnOp::Ref, operand } = &ast.expr(inner).kind else { return None };
        let to = match *self.types().kind(want) {
            TyKind::Pointer { to, .. } => to,
            _ => return None,
        };
        if !self.literal_form(*operand) {
            return None;
        }
        let span = ast.expr(e).span;
        let value = self.reference(*operand, span, Some(to));
        if !value.is_error() && self.types().writable(want) {
            let (shown, written) = (self.show(want), ast.expr(*operand).span.text(self.source));
            self.error(
                ast.expr(*operand).span.start,
                format!("{prefix}a literal is constant, and a {shown} is writable: declare a cell, `data name: {shown} = mut {written}`, and use its name, or allocate the memory (lib/stack.ents)"),
            );
            return Some(Expr::error(span));
        }
        Some(value)
    }

    /// Whether an expression is written as a literal: a number, or a
    /// tuple, an array or a repeat.
    fn literal_form(&self, e: ExprId) -> bool {
        match &self.ast.expr(e).kind {
            ast::ExprKind::Paren(inner) => self.literal_form(*inner),
            ast::ExprKind::Unary { op: UnOp::Neg | UnOp::Complement, operand } => self.literal_form(*operand),
            ast::ExprKind::Int { .. }
            | ast::ExprKind::Float(_)
            | ast::ExprKind::Codepoint(_)
            | ast::ExprKind::Tuple(_)
            | ast::ExprKind::Array(_)
            | ast::ExprKind::Repeat { .. } => true,
            _ => false,
        }
    }

    /// `p + n`, `p - n`: a many-pointer moved by elements.
    fn pointer_arithmetic(&mut self, op: ast::BinOp, a: Expr, b: Expr, span: Span) -> Expr {
        let text = op.text();
        let (left, right) = (self.show_ty(&a.ty), self.show_ty(&b.ty));
        let pointer = |ty: &Ty| matches!(ty, Ty::Is(ty) if self.types().is_pointer(*ty));
        let comparison = op.is_comparison();
        if comparison {
            if let (Ty::Is(x), Ty::Is(y)) = (&a.ty, &b.ty) {
                let (x, y) = (*x, *y);
                let types = self.types();
                if types.is_address(x) && types.is_address(y) {
                    // (pointers that differ in what they write compare)
                    if types.same(types.unwritable(x), types.unwritable(y)) {
                        return Expr { kind: ExprKind::Compare(op, Box::new(a), Box::new(b)), ty: is(TyId::BOOL), span };
                    }
                    let (pa, pb) = (a.span.text(self.source), b.span.text(self.source));
                    self.error(
                        span.start,
                        format!(
                            "'{text}' cannot be applied to {left} and {right}: pointers of two types compare as numbers, ({pa} as u32) {text} ({pb} as u32)"
                        ),
                    );
                    return Expr::error(span);
                }
            }
            self.unsupported(span, "this comparison of a pointer");
            return Expr::error(span);
        }
        let a_ty = match a.ty {
            Ty::Is(ty) => ty,
            Ty::Lit(_) => TyId::ERROR,
        };
        if let (TyKind::Many { to, .. }, ast::BinOp::Add | ast::BinOp::Sub) = (self.types().kind(a_ty).clone(), op) {
            let integer = match &b.ty {
                Ty::Lit(set) => set.is_int(),
                Ty::Is(ty) => self.types().int(*ty).is_some_and(|(bits, _)| bits <= 32),
            };
            if integer {
                let b = self.defaulted(b, Taken::Nothing);
                if b.is_error() {
                    return Expr::error(span);
                }
                let size = self.types().size(to) as u32;
                let mut moved = self.moved(a, b, size, op == ast::BinOp::Sub, to, span);
                moved.ty = is(a_ty);
                return moved;
            }
        }
        if let (true, ast::BinOp::Add, Ty::Lit(_) | Ty::Is(_)) = (pointer(&b.ty) && !pointer(&a.ty), op, &a.ty) {
            if matches!(b.ty, Ty::Is(ty) if matches!(self.types().kind(ty), TyKind::Many { .. })) {
                let (pa, pb) = (b.span.text(self.source), a.span.text(self.source));
                let _ = pb;
                self.error(span.start, format!("'{text}' cannot be applied to {left} and {right}: write the pointer first, {pa} + n"));
                return Expr::error(span);
            }
        }
        if matches!(self.types().kind(a_ty), TyKind::Pointer { .. }) && matches!(op, ast::BinOp::Add | ast::BinOp::Sub) && !pointer(&b.ty) {
            let many = match *self.types().kind(a_ty) {
                TyKind::Pointer { mutable, to } => {
                    let to = match *self.types().kind(to) {
                        TyKind::Array { elem, .. } => elem,
                        _ => to,
                    };
                    self.program.types.many(mutable, to)
                }
                _ => a_ty,
            };
            let shown = self.show(many);
            self.error(
                span.start,
                format!("'{text}' cannot be applied to {left} and {right}: only a many-pointer moves (cast it, as {shown})"),
            );
            return Expr::error(span);
        }
        self.unsupported(span, "this operator on a pointer");
        Expr::error(span)
    }

    // ------------------------------------------------------------------ casts

    /// A cast from or to a pointer.
    fn pointer_cast(&mut self, value: Expr, to: TyId, how: ast::Conversion, span: Span) -> Expr {
        let from = value.ty();
        let types = self.types();
        let word = |ty: TyId| types.int(ty).is_some_and(|(bits, _)| bits == 32) && types.bound(ty).is_none();
        let plain = matches!(how, ast::Conversion::As | ast::Conversion::To);
        let ok = plain && ((types.is_address(from) && (types.is_address(to) || word(to))) || (word(from) && types.is_address(to)));
        if !ok {
            self.unsupported(span, "this cast of a pointer");
            return Expr::error(span);
        }
        if types.is_address(to) {
            if let Some(Const::Int(n)) = self.constant_value(&value) {
                if n == BigInt::from(0) {
                    let shown = self.show(to);
                    let hint = match &self.global_value {
                        Some((name, written)) => {
                            let written = written.clone().unwrap_or_else(|| shown.clone());
                            format!("a plain pointer is never 0: declare the global with no value, global {name}: {written}, and set it before it is read")
                        }
                        None => format!("a plain pointer is never 0: use ?{shown} with none, or a real address such as a data cell"),
                    };
                    self.error(span.start, format!("cannot cast 0 to {shown}: {hint}"));
                    return Expr::error(span);
                }
            }
        }
        let mut value = value;
        value.ty = is(to);
        value.span = span;
        value
    }

    // ----------------------------------------------------------------- stores

    /// An assignment to a place in memory: `p.x = v`, `p[i] += 1`. None
    /// where the left side is no place in memory, and nothing is said.
    pub fn memory_target(&mut self, target: ExprId) -> Option<Expr> {
        if !self.reaches_memory(target) {
            return None;
        }
        let place = self.infer(target);
        if place.is_error() {
            return Some(place);
        }
        if !matches!(place.kind, ExprKind::At { .. }) {
            self.unsupported(place.span, "an assignment to this place");
            return Some(Expr::error(place.span));
        }
        if !self.place_writable(&place) {
            self.error(place.span.start, "cannot write through const pointer — use *mut for mutable access");
            return Some(Expr::error(place.span));
        }
        Some(place)
    }

    /// Whether what an assignment's left side names lies in memory, as far
    /// as its form says: it goes through a pointer on its way.
    fn reaches_memory(&mut self, target: ExprId) -> bool {
        let ast = self.ast;
        match &ast.expr(target).kind {
            ast::ExprKind::Paren(inner) => self.reaches_memory(*inner),
            ast::ExprKind::Deref(_) => true,
            ast::ExprKind::Ident(name) => self.name_is_pointer(name),
            ast::ExprKind::Field { expr, .. } | ast::ExprKind::TupleIndex { expr, .. } | ast::ExprKind::Index { expr, .. } => {
                self.reaches_memory(*expr) || self.part_is_pointer(*expr)
            }
            _ => false,
        }
    }

    /// The type of a variable of a name, asked with nothing said.
    fn variable_type(&self, name: &str) -> Option<TyId> {
        if let Some((named, level, _)) = self.scoped(name) {
            let Named::Local { local, .. } = named else { return None };
            let locals = if level == 0 { &self.locals } else { &self.outer[self.outer.len() - level].locals };
            return locals.get(local.0 as usize).map(|l| l.ty);
        }
        match self.visible_symbol(name) {
            Some(Symbol::Global(id)) => Some(self.globals[id.0 as usize].ty),
            _ => None,
        }
    }

    /// Whether a name is a variable that holds an address.
    fn name_is_pointer(&mut self, name: &ast::Name) -> bool {
        if self.scoped(&name.text).is_none() && matches!(self.visible_symbol(&name.text), Some(Symbol::Data(_))) {
            return true;
        }
        self.variable_type(&name.text).is_some_and(|ty| self.types().is_pointer(ty))
    }

    /// Whether a part of a variable, `a.b.c`, is an address held there.
    fn part_is_pointer(&mut self, e: ExprId) -> bool {
        let Some(ty) = self.part_type(e) else { return false };
        self.types().is_pointer(ty)
    }

    fn part_type(&mut self, e: ExprId) -> Option<TyId> {
        let ast = self.ast;
        match &ast.expr(e).kind {
            ast::ExprKind::Paren(inner) => self.part_type(*inner),
            ast::ExprKind::Ident(name) => self.variable_type(&name.text),
            ast::ExprKind::Field { expr, name } => {
                let of = self.part_type(*expr)?;
                let index = self.types().field_named(of, &name.text)?;
                Some(self.types().fields(of)?[index].ty)
            }
            ast::ExprKind::TupleIndex { expr, index } => {
                let of = self.part_type(*expr)?;
                let index = index.text.parse::<usize>().ok()?;
                self.types().fields(of)?.get(index).map(|f| f.ty)
            }
            ast::ExprKind::Index { expr, .. } => {
                let of = self.part_type(*expr)?;
                match *self.types().kind(of) {
                    TyKind::Array { elem, .. } => Some(elem),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}
