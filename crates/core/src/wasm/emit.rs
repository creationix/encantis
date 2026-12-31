//! A module as wasm bytes. The sections, the numbering of types and the
//! grouping of locals are those an assembler gives the module's text, so the
//! same module written by hand in WAT assembles to the same bytes.

use wasm_encoder as we;

use super::{ExportKind, Func, Instr, Module, ValType};

fn val(ty: ValType) -> we::ValType {
    match ty {
        ValType::I32 => we::ValType::I32,
        ValType::I64 => we::ValType::I64,
        ValType::F32 => we::ValType::F32,
        ValType::F64 => we::ValType::F64,
    }
}

type Signature = (Vec<ValType>, Vec<ValType>);

pub fn emit(module: &Module) -> Vec<u8> {
    let mut out = we::Module::new();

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
    let import_types: Vec<u32> = module.imports.iter().map(|i| type_of((i.params.clone(), i.results.clone()))).collect();
    let func_types: Vec<u32> = module.funcs.iter().map(|f| type_of((f.params.iter().map(|p| p.1).collect(), f.results.clone()))).collect();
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
            imports.import(&import.module, &import.name, we::EntityType::Function(ty));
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
        for func in &module.funcs {
            code.function(&function(func));
        }
        out.section(&code);
    }
    out.finish()
}

fn function(func: &Func) -> we::Function {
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
    for instr in &func.body {
        write(&mut out, instr, &mut labels);
    }
    out.instruction(&we::Instruction::End);
    out
}

fn block_type(result: Option<ValType>) -> we::BlockType {
    match result {
        Some(ty) => we::BlockType::Result(val(ty)),
        None => we::BlockType::Empty,
    }
}

/// How many blocks out the label is.
fn depth(labels: &[Option<&str>], label: &str) -> u32 {
    let at = labels.iter().rposition(|l| *l == Some(label)).expect("a branch names a block around it");
    (labels.len() - 1 - at) as u32
}

fn write<'a>(out: &mut we::Function, instr: &'a Instr, labels: &mut Vec<Option<&'a str>>) {
    use we::Instruction as I;
    match instr {
        Instr::I32Const(v) => drop(out.instruction(&I::I32Const(*v))),
        Instr::I64Const(v) => drop(out.instruction(&I::I64Const(*v))),
        Instr::F32Const(v) => drop(out.instruction(&I::F32Const((*v).into()))),
        Instr::F64Const(v) => drop(out.instruction(&I::F64Const((*v).into()))),
        Instr::LocalGet(i) => drop(out.instruction(&I::LocalGet(*i))),
        Instr::LocalTake(i) => drop(out.instruction(&I::LocalSet(*i))),
        Instr::LocalSet(i, value) => {
            write(out, value, labels);
            out.instruction(&I::LocalSet(*i));
        }
        Instr::LocalTee(i, value) => {
            write(out, value, labels);
            out.instruction(&I::LocalTee(*i));
        }
        Instr::GlobalGet(i) => drop(out.instruction(&I::GlobalGet(*i))),
        Instr::GlobalSet(i, value) => {
            write(out, value, labels);
            out.instruction(&I::GlobalSet(*i));
        }
        Instr::Op(op, operands) => {
            for operand in operands {
                write(out, operand, labels);
            }
            out.instruction(&op.instruction());
        }
        Instr::Call(func, args) => {
            for arg in args {
                write(out, arg, labels);
            }
            out.instruction(&I::Call(*func));
        }
        Instr::Drop => drop(out.instruction(&I::Drop)),
        Instr::Block { label, result, body } => {
            out.instruction(&I::Block(block_type(*result)));
            labels.push(Some(label));
            for instr in body {
                write(out, instr, labels);
            }
            labels.pop();
            out.instruction(&I::End);
        }
        Instr::Seq(body) => {
            for instr in body {
                write(out, instr, labels);
            }
        }
        Instr::Loop { label, result, body } => {
            out.instruction(&I::Loop(block_type(*result)));
            labels.push(Some(label));
            for instr in body {
                write(out, instr, labels);
            }
            labels.pop();
            out.instruction(&I::End);
        }
        Instr::If { label, result, cond, then, otherwise } => {
            write(out, cond, labels);
            out.instruction(&I::If(block_type(*result)));
            labels.push(label.as_deref());
            for instr in then {
                write(out, instr, labels);
            }
            if !otherwise.is_empty() {
                out.instruction(&I::Else);
                for instr in otherwise {
                    write(out, instr, labels);
                }
            }
            labels.pop();
            out.instruction(&I::End);
        }
        Instr::Chain { result, arms, otherwise } => {
            for (i, (cond, then)) in arms.iter().enumerate() {
                write(out, cond, labels);
                out.instruction(&I::If(block_type(*result)));
                labels.push(None);
                for instr in then {
                    write(out, instr, labels);
                }
                if i + 1 < arms.len() || !otherwise.is_empty() {
                    out.instruction(&I::Else);
                }
            }
            for instr in otherwise {
                write(out, instr, labels);
            }
            for _ in arms {
                labels.pop();
                out.instruction(&I::End);
            }
        }
        Instr::Br(label) => drop(out.instruction(&I::Br(depth(labels, label)))),
        Instr::BrIf(label, cond) => {
            write(out, cond, labels);
            out.instruction(&I::BrIf(depth(labels, label)));
        }
        Instr::Return => drop(out.instruction(&I::Return)),
        Instr::Unreachable => drop(out.instruction(&I::Unreachable)),
    }
}
