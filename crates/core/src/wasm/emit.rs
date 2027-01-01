//! A module as wasm bytes. The sections, the numbering of types and the
//! grouping of locals are those an assembler gives the module's text, so the
//! same module written by hand in WAT assembles to the same bytes.

use wasm_encoder as we;

use super::{BulkOp, ExportKind, Func, Import, Imported, Instr, Mark, MemOp, Module, ValType};

fn val(ty: ValType) -> we::ValType {
    match ty {
        ValType::I32 => we::ValType::I32,
        ValType::I64 => we::ValType::I64,
        ValType::F32 => we::ValType::F32,
        ValType::F64 => we::ValType::F64,
    }
}

type Signature = (Vec<ValType>, Vec<ValType>);

/// An instruction as it was written: all but `else` and `end` are noted.
#[derive(Clone, Copy, Debug)]
pub struct Note {
    /// Where it is in its function's body
    pub from: usize,
    pub to: usize,
    pub kind: Kind,
    pub under: Under,
}

/// What an instruction is for where it is in the source (`places`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An `if` or a `br_if`: it goes by a test
    Test,
    /// A call, an access of memory, an operation that can trap
    Own,
    Other,
}

/// The places that an instruction has (`Instr::At`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Under {
    /// The innermost
    pub own: Option<Mark>,
    /// The innermost of a statement, by where it starts
    pub statement: Option<u32>,
}

impl Under {
    fn at(self, mark: Mark) -> Under {
        let statement = if let Mark::Statement(at) = mark { Some(at) } else { self.statement };
        Under { own: Some(mark), statement }
    }
}

/// The functions' bodies, and the types that they and the imports are of.
struct Code {
    signatures: Vec<Signature>,
    imports: Vec<we::EntityType>,
    funcs: Vec<u32>,
    bodies: Vec<we::Function>,
}

/// The functions' bodies as they are in the module, each with what was
/// noted of it: what `emit` does, and the one place where an instruction
/// meets its place in the source.
pub fn noted(module: &Module) -> Vec<(Vec<u8>, Vec<Note>)> {
    let mut notes = Vec::new();
    let code = code(module, Some(&mut notes));
    code.bodies.into_iter().map(we::Function::into_raw_body).zip(notes).collect()
}

fn code(module: &Module, mut notes: Option<&mut Vec<Vec<Note>>>) -> Code {
    // Types, each once, in the order the functions first use them
    let mut signatures: Vec<Signature> = Vec::new();
    let mut type_of = |sig: Signature| -> u32 {
        match signatures.iter().position(|s| *s == sig) {
            Some(i) => i as u32,
            None => {
                signatures.push(sig);
                signatures.len() as u32 - 1
            }
        }
    };
    let imported = |import: &Import| match &import.what {
        Imported::Func { params, results, .. } => {
            we::EntityType::Function(type_of((params.iter().map(|p| p.1).collect(), results.clone())))
        }
        Imported::Global { ty, .. } => we::GlobalType { val_type: val(*ty), mutable: false, shared: false }.into(),
    };
    let imports: Vec<we::EntityType> = module.imports.iter().map(imported).collect();
    // A function's type, then the types of the blocks in its body that
    // leave several values, in the order the body is written
    let mut funcs = Vec::new();
    let mut bodies = Vec::new();
    for (i, func) in module.funcs.iter().enumerate() {
        funcs.push(type_of((func.params.iter().map(|p| p.1).collect(), func.results.clone())));
        let declared = module.declared.get(i).copied().flatten();
        let under = declared.map_or(Under::default(), |at| Under::default().at(Mark::Statement(at)));
        let mut noted = notes.is_some().then(Vec::new);
        bodies.push(function(func, &mut type_of, under, noted.as_mut()));
        if let (Some(notes), Some(noted)) = (&mut notes, noted) {
            notes.push(noted);
        }
    }
    Code { signatures, imports, funcs, bodies }
}

pub fn emit(module: &Module) -> Vec<u8> {
    let mut out = we::Module::new();
    let Code { signatures, imports: import_types, funcs: func_types, bodies } = code(module, None);
    if !signatures.is_empty() {
        let mut types = we::TypeSection::new();
        for (params, results) in &signatures {
            types.ty().function(params.iter().map(|&t| val(t)), results.iter().map(|&t| val(t)));
        }
        out.section(&types);
    }

    if !module.imports.is_empty() {
        let mut imports = we::ImportSection::new();
        for (import, &ty) in module.imports.iter().zip(&import_types) {
            imports.import(&import.module, &import.name, ty);
        }
        out.section(&imports);
    }

    if !module.funcs.is_empty() {
        let mut functions = we::FunctionSection::new();
        for &ty in &func_types {
            functions.function(ty);
        }
        out.section(&functions);
    }

    if let Some(memory) = &module.memory {
        let mut memories = we::MemorySection::new();
        memories.memory(we::MemoryType {
            minimum: memory.pages as u64,
            maximum: None,
            memory64: false,
            shared: false,
            page_size_log2: None,
        });
        out.section(&memories);
    }

    if !module.globals.is_empty() {
        let mut globals = we::GlobalSection::new();
        for global in &module.globals {
            let init = match global.init {
                Instr::I32Const(v) => we::ConstExpr::i32_const(v),
                Instr::I64Const(v) => we::ConstExpr::i64_const(v),
                Instr::F32Const(v) => we::ConstExpr::f32_const(v.into()),
                Instr::F64Const(v) => we::ConstExpr::f64_const(v.into()),
                _ => unreachable!("a global's value is a constant"),
            };
            globals.global(we::GlobalType { val_type: val(global.ty), mutable: global.mutable, shared: false }, &init);
        }
        out.section(&globals);
    }

    let memory_export = module.memory.as_ref().and_then(|m| m.export.as_ref());
    if memory_export.is_some() || !module.exports.is_empty() {
        let mut exports = we::ExportSection::new();
        if let Some(name) = memory_export {
            exports.export(name, we::ExportKind::Memory, 0);
        }
        for export in &module.exports {
            match export.kind {
                ExportKind::Func(index) => exports.export(&export.name, we::ExportKind::Func, index),
                ExportKind::Global(index) => exports.export(&export.name, we::ExportKind::Global, index),
            };
        }
        out.section(&exports);
    }

    if !module.funcs.is_empty() {
        let mut code = we::CodeSection::new();
        for body in &bodies {
            code.function(body);
        }
        out.section(&code);
    }

    if !module.data.is_empty() {
        let mut data = we::DataSection::new();
        for segment in &module.data {
            data.active(0, &we::ConstExpr::i32_const(segment.offset as i32), segment.bytes.iter().copied());
        }
        out.section(&data);
    }
    out.finish()
}

fn function(func: &Func, type_of: &mut dyn FnMut(Signature) -> u32, under: Under, notes: Option<&mut Vec<Note>>) -> we::Function {
    // Locals of one type that follow each other are one entry
    let mut runs: Vec<(u32, we::ValType)> = Vec::new();
    for (_, ty) in &func.locals {
        match runs.last_mut() {
            Some((count, last)) if *last == val(*ty) => *count += 1,
            _ => runs.push((1, val(*ty))),
        }
    }
    let mut out = we::Function::new(runs);
    let mut labels: Vec<Option<&str>> = Vec::new();
    let mut writer = Writer { out: &mut out, labels: &mut labels, type_of, under, notes };
    for instr in &func.body {
        write(&mut writer, instr);
    }
    out.instruction(&we::Instruction::End);
    out
}

/// A function body being written: the labels of the blocks open, and the
/// module's types, which a block of several values has one of. And where
/// what is written is in the source, with what is noted of it where that is
/// asked.
struct Writer<'w, 'a> {
    out: &'w mut we::Function,
    labels: &'w mut Vec<Option<&'a str>>,
    type_of: &'w mut dyn FnMut(Signature) -> u32,
    under: Under,
    notes: Option<&'w mut Vec<Note>>,
}

/// What an instruction is for a source map: none for `else` and `end`.
fn kind(instruction: &we::Instruction) -> Option<Kind> {
    use we::Instruction::*;
    Some(match instruction {
        Else | End => return None,
        If(_) | BrIf(_) => Kind::Test,
        Call(_) | Unreachable | MemorySize(_) | MemoryCopy { .. } | MemoryFill(_) => Kind::Own,
        I32DivS | I32DivU | I32RemS | I32RemU | I64DivS | I64DivU | I64RemS | I64RemU => Kind::Own,
        I32TruncF32S | I32TruncF32U | I32TruncF64S | I32TruncF64U => Kind::Own,
        I64TruncF32S | I64TruncF32U | I64TruncF64S | I64TruncF64U => Kind::Own,
        I32Load(_) | I64Load(_) | F32Load(_) | F64Load(_) => Kind::Own,
        I32Load8S(_) | I32Load8U(_) | I32Load16S(_) | I32Load16U(_) => Kind::Own,
        I64Load8S(_) | I64Load8U(_) | I64Load16S(_) | I64Load16U(_) | I64Load32S(_) | I64Load32U(_) => Kind::Own,
        I32Store(_) | I64Store(_) | F32Store(_) | F64Store(_) => Kind::Own,
        I32Store8(_) | I32Store16(_) | I64Store8(_) | I64Store16(_) | I64Store32(_) => Kind::Own,
        _ => Kind::Other,
    })
}

impl Writer<'_, '_> {
    fn put(&mut self, instruction: &we::Instruction) {
        let from = self.out.byte_len();
        self.out.instruction(instruction);
        if let Some(notes) = &mut self.notes {
            let to = self.out.byte_len();
            notes.extend(kind(instruction).map(|kind| Note { from, to, kind, under: self.under }));
        }
    }

    fn block_type(&mut self, result: &[ValType]) -> we::BlockType {
        match result {
            [] => we::BlockType::Empty,
            [ty] => we::BlockType::Result(val(*ty)),
            several => we::BlockType::FunctionType((self.type_of)((Vec::new(), several.to_vec()))),
        }
    }
}

/// How many blocks out the label is.
fn depth(labels: &[Option<&str>], label: &str) -> u32 {
    let at = labels.iter().rposition(|l| *l == Some(label)).expect("a branch names a block around it");
    (labels.len() - 1 - at) as u32
}

fn write<'a>(w: &mut Writer<'_, 'a>, instr: &'a Instr) {
    use we::Instruction as I;
    match instr {
        Instr::GlobalTake(i) => w.put(&I::GlobalSet(*i)),
        Instr::I32Const(v) => w.put(&I::I32Const(*v)),
        Instr::I64Const(v) => w.put(&I::I64Const(*v)),
        Instr::F32Const(v) => w.put(&I::F32Const((*v).into())),
        Instr::F64Const(v) => w.put(&I::F64Const((*v).into())),
        Instr::LocalGet(i) => w.put(&I::LocalGet(*i)),
        Instr::LocalTake(i) => w.put(&I::LocalSet(*i)),
        Instr::LocalSet(i, value) => {
            write(w, value);
            w.put(&I::LocalSet(*i));
        }
        Instr::LocalTee(i, value) => {
            write(w, value);
            w.put(&I::LocalTee(*i));
        }
        Instr::GlobalGet(i) => w.put(&I::GlobalGet(*i)),
        Instr::GlobalSet(i, value) => {
            write(w, value);
            w.put(&I::GlobalSet(*i));
        }
        Instr::Op(op, operands) => {
            for operand in operands {
                write(w, operand);
            }
            w.put(&op.instruction());
        }
        Instr::Call(func, args) => {
            for arg in args {
                write(w, arg);
            }
            w.put(&I::Call(*func));
        }
        Instr::Mem(op, offset, operands) => {
            for operand in operands {
                write(w, operand);
            }
            let arg = we::MemArg { offset: *offset as u64, align: op.log2_bytes(), target: we::MemArgTarget::Memory(0), ordering: None };
            w.put(&match op {
                MemOp::I32Load => I::I32Load(arg),
                MemOp::I64Load => I::I64Load(arg),
                MemOp::F32Load => I::F32Load(arg),
                MemOp::F64Load => I::F64Load(arg),
                MemOp::I32Load8S => I::I32Load8S(arg),
                MemOp::I32Load8U => I::I32Load8U(arg),
                MemOp::I32Load16S => I::I32Load16S(arg),
                MemOp::I32Load16U => I::I32Load16U(arg),
                MemOp::I64Load8S => I::I64Load8S(arg),
                MemOp::I64Load8U => I::I64Load8U(arg),
                MemOp::I64Load16S => I::I64Load16S(arg),
                MemOp::I64Load16U => I::I64Load16U(arg),
                MemOp::I64Load32S => I::I64Load32S(arg),
                MemOp::I64Load32U => I::I64Load32U(arg),
                MemOp::I32Store => I::I32Store(arg),
                MemOp::I64Store => I::I64Store(arg),
                MemOp::F32Store => I::F32Store(arg),
                MemOp::F64Store => I::F64Store(arg),
                MemOp::I32Store8 => I::I32Store8(arg),
                MemOp::I32Store16 => I::I32Store16(arg),
                MemOp::I64Store8 => I::I64Store8(arg),
                MemOp::I64Store16 => I::I64Store16(arg),
                MemOp::I64Store32 => I::I64Store32(arg),
            });
        }
        Instr::Bulk(op, operands) => {
            for operand in operands {
                write(w, operand);
            }
            w.put(&match op {
                BulkOp::Copy => I::MemoryCopy { src_mem: 0, dst_mem: 0 },
                BulkOp::Fill => I::MemoryFill(0),
            });
        }
        Instr::Drop => w.put(&I::Drop),
        Instr::Block { label, result, body } => {
            let ty = w.block_type(result);
            w.put(&I::Block(ty));
            w.labels.push(Some(label));
            for instr in body {
                write(w, instr);
            }
            w.labels.pop();
            w.put(&I::End);
        }
        Instr::Seq(_, body) | Instr::Beside(body) => {
            for instr in body {
                write(w, instr);
            }
        }
        Instr::Loop { label, result, body } => {
            let ty = w.block_type(result);
            w.put(&I::Loop(ty));
            w.labels.push(Some(label));
            for instr in body {
                write(w, instr);
            }
            w.labels.pop();
            w.put(&I::End);
        }
        Instr::If { label, result, cond, then, otherwise } => {
            write(w, cond);
            let ty = w.block_type(result);
            w.put(&I::If(ty));
            w.labels.push(label.as_deref());
            for instr in then {
                write(w, instr);
            }
            if !otherwise.is_empty() {
                w.put(&I::Else);
                for instr in otherwise {
                    write(w, instr);
                }
            }
            w.labels.pop();
            w.put(&I::End);
        }
        Instr::Chain { result, arms, otherwise } => {
            for (i, (cond, then)) in arms.iter().enumerate() {
                write(w, cond);
                let ty = w.block_type(result);
                w.put(&I::If(ty));
                w.labels.push(None);
                for instr in then {
                    write(w, instr);
                }
                if i + 1 < arms.len() || !otherwise.is_empty() {
                    w.put(&I::Else);
                }
            }
            for instr in otherwise {
                write(w, instr);
            }
            for _ in arms {
                w.labels.pop();
                w.put(&I::End);
            }
        }
        Instr::Br(label) => w.put(&I::Br(depth(w.labels, label))),
        Instr::BrIf(label, cond) => {
            write(w, cond);
            w.put(&I::BrIf(depth(w.labels, label)));
        }
        Instr::MemorySize => w.put(&I::MemorySize(0)),
        Instr::Return => w.put(&I::Return),
        Instr::Unreachable => w.put(&I::Unreachable),
        Instr::At(mark, inner) => {
            let around = w.under;
            w.under = around.at(*mark);
            write(w, inner);
            w.under = around;
        }
    }
}
