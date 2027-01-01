//! A module as WebAssembly text, folded: what `compile` prints, and what the
//! reference's `wat` blocks show.

use super::{BulkOp, ExportKind, Func, Imported, Instr, Module, ValType};

/// What each function and global is called, by its number.
struct Names<'a> {
    funcs: Vec<&'a str>,
    globals: Vec<&'a str>,
}

pub fn print(module: &Module) -> String {
    let mut out = String::from("(module\n");
    let mut names = Names { funcs: Vec::new(), globals: Vec::new() };
    for import in &module.imports {
        let what = match &import.what {
            Imported::Func { name, params, results } => {
                names.funcs.push(name);
                let mut sig = String::new();
                for (name, ty) in params {
                    let name = if name.is_empty() { String::new() } else { format!("${name} ") };
                    sig.push_str(&format!(" (param {name}{})", ty.text()));
                }
                for ty in results {
                    sig.push_str(&format!(" (result {})", ty.text()));
                }
                format!("(func ${name}{sig})")
            }
            Imported::Global { name, ty } => {
                names.globals.push(name);
                format!("(global ${name} {})", ty.text())
            }
        };
        out.push_str(&format!("  (import {} {} {what})\n", quoted(&import.module), quoted(&import.name)));
    }
    names.funcs.extend(module.funcs.iter().map(|func| func.name.as_str()));
    names.globals.extend(module.globals.iter().map(|global| global.name.as_str()));
    // (after the imports: text has every import before what the module
    // itself defines)
    if let Some(memory) = &module.memory {
        match &memory.export {
            Some(name) => out.push_str(&format!("  (memory (export {}) {})\n", quoted(name), memory.pages)),
            None => out.push_str(&format!("  (memory {})\n", memory.pages)),
        }
    }
    for func in &module.funcs {
        function(&mut out, func, &names);
    }
    for global in &module.globals {
        let ty = if global.mutable { format!("(mut {})", global.ty.text()) } else { global.ty.text().to_string() };
        let mut init = String::new();
        instr(&mut init, &global.init, func_none(), &names);
        out.push_str(&format!("  (global ${} {ty} {init})\n", global.name));
    }
    for export in &module.exports {
        match export.kind {
            ExportKind::Func(index) => {
                out.push_str(&format!("  (export {} (func ${}))\n", quoted(&export.name), names.funcs[index as usize]))
            }
            ExportKind::Global(index) => {
                out.push_str(&format!("  (export {} (global ${}))\n", quoted(&export.name), names.globals[index as usize]))
            }
        }
    }
    for data in &module.data {
        out.push_str(&format!("  (data (i32.const {}) {})\n", data.offset as i32, quoted_bytes(&data.bytes)));
    }
    out.push_str(")\n");
    out
}

fn func_none() -> &'static Func {
    static NONE: Func = Func { name: String::new(), params: Vec::new(), results: Vec::new(), locals: Vec::new(), body: Vec::new() };
    &NONE
}

/// A string as WAT writes it: printable ASCII as it is, any other byte as \hh.
pub fn quoted(text: &str) -> String {
    quoted_bytes(text.as_bytes())
}

pub fn quoted_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() + 2);
    out.push('"');
    for &b in bytes {
        match b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\{b:02x}")),
        }
    }
    out.push('"');
    out
}

fn function(out: &mut String, func: &Func, names: &Names) {
    out.push_str(&format!("  (func ${}", func.name));
    for (name, ty) in &func.params {
        // (a parameter written with no name has none)
        match name.as_str() {
            "" => out.push_str(&format!(" (param {})", ty.text())),
            _ => out.push_str(&format!(" (param ${name} {})", ty.text())),
        }
    }
    for ty in &func.results {
        out.push_str(&format!(" (result {})", ty.text()));
    }
    out.push('\n');
    for (name, ty) in &func.locals {
        // (nor has a local of the checks of a host's values)
        match name.as_str() {
            "" => out.push_str(&format!("    (local {})\n", ty.text())),
            _ => out.push_str(&format!("    (local ${name} {})\n", ty.text())),
        }
    }
    sequence(out, &func.body, 4, func, names);
    out.push_str("  )\n");
}

/// Instructions one to a line.
fn sequence(out: &mut String, body: &[Instr], indent: usize, func: &Func, names: &Names) {
    for i in body {
        out.push_str(&" ".repeat(indent));
        instr(out, i, func, names);
        out.push('\n');
    }
}

/// Instructions on one line.
fn inline(out: &mut String, body: &[Instr], func: &Func, names: &Names) {
    for (n, i) in body.iter().enumerate() {
        if n > 0 {
            out.push(' ');
        }
        instr(out, i, func, names);
    }
}

/// A local as an instruction names it: `$x`, or its number where it is a
/// parameter with no name.
fn local(func: &Func, index: u32) -> String {
    let at = index as usize;
    match func.params.get(at).or_else(|| func.locals.get(at - func.params.len())) {
        Some((name, _)) if !name.is_empty() => format!("${name}"),
        _ => index.to_string(),
    }
}

/// A float constant as WAT reads it back to the same bits.
pub fn float_text(value: f64) -> String {
    if value.is_nan() {
        let payload = value.to_bits() & 0xf_ffff_ffff_ffff;
        return nan_text(value.is_sign_negative(), payload, 1 << 51);
    }
    if value.is_infinite() {
        return if value < 0.0 { "-inf".into() } else { "inf".into() };
    }
    let text = format!("{value:?}");
    // 1.0 is written 1, as the shortest number that reads back
    match text.strip_suffix(".0") {
        Some(whole) => whole.to_string(),
        None => text,
    }
}

/// A NaN: `nan` where its payload is the one arithmetic gives, and the
/// payload written out where it is another.
fn nan_text(negative: bool, payload: u64, quiet: u64) -> String {
    let sign = if negative { "-" } else { "" };
    if payload == quiet {
        format!("{sign}nan")
    } else {
        format!("{sign}nan:0x{payload:x}")
    }
}

/// An `f32` constant as WAT reads it back to the same bits.
pub fn float32_text(value: f32) -> String {
    if value.is_nan() {
        return nan_text(value.is_sign_negative(), (value.to_bits() & 0x7f_ffff) as u64, 1 << 22);
    }
    float_text(value as f64)
}

/// `(result i32 i64)`, with a space before it or after it; nothing for no
/// result.
fn results(result: &[ValType], before: bool) -> String {
    if result.is_empty() {
        return String::new();
    }
    let types: Vec<&str> = result.iter().map(|ty| ty.text()).collect();
    if before {
        format!(" (result {})", types.join(" "))
    } else {
        format!("(result {}) ", types.join(" "))
    }
}

fn instr(out: &mut String, i: &Instr, func: &Func, names: &Names) {
    match i {
        Instr::I32Const(v) => out.push_str(&format!("(i32.const {v})")),
        Instr::I64Const(v) => out.push_str(&format!("(i64.const {v})")),
        Instr::F32Const(v) => out.push_str(&format!("(f32.const {})", float32_text(*v))),
        Instr::F64Const(v) => out.push_str(&format!("(f64.const {})", float_text(*v))),
        Instr::LocalGet(n) => out.push_str(&format!("(local.get {})", local(func, *n))),
        Instr::LocalSet(n, value) | Instr::LocalTee(n, value) => {
            let op = if matches!(i, Instr::LocalSet(..)) { "local.set" } else { "local.tee" };
            out.push_str(&format!("({op} {} ", local(func, *n)));
            instr(out, value, func, names);
            out.push(')');
        }
        Instr::GlobalGet(n) => out.push_str(&format!("(global.get ${})", names.globals[*n as usize])),
        Instr::GlobalSet(n, value) => {
            out.push_str(&format!("(global.set ${} ", names.globals[*n as usize]));
            instr(out, value, func, names);
            out.push(')');
        }
        Instr::Op(op, operands) => {
            out.push_str(&format!("({}", op.text()));
            for operand in operands {
                out.push(' ');
                instr(out, operand, func, names);
            }
            out.push(')');
        }
        Instr::Call(f, args) => {
            out.push_str(&format!("(call ${}", names.funcs[*f as usize]));
            for arg in args {
                out.push(' ');
                instr(out, arg, func, names);
            }
            out.push(')');
        }
        Instr::Mem(op, offset, operands) => {
            out.push_str(&format!("({}", op.text()));
            if *offset != 0 {
                out.push_str(&format!(" offset={offset}"));
            }
            for operand in operands {
                out.push(' ');
                instr(out, operand, func, names);
            }
            out.push(')');
        }
        Instr::Bulk(op, operands) => {
            out.push_str(match op {
                BulkOp::Copy => "(memory.copy",
                BulkOp::Fill => "(memory.fill",
            });
            for operand in operands {
                out.push(' ');
                instr(out, operand, func, names);
            }
            out.push(')');
        }
        Instr::Drop => out.push_str("(drop)"),
        Instr::GlobalTake(n) => out.push_str(&format!("(global.set ${})", names.globals[*n as usize])),
        Instr::LocalTake(n) => out.push_str(&format!("(local.set {})", local(func, *n))),
        Instr::Block { label, result, body } => {
            out.push_str("(block");
            if !label.is_empty() {
                out.push_str(&format!(" ${label}"));
            }
            out.push_str(&results(result, true));
            out.push('\n');
            sequence(out, body, 4, func, names);
            out.push_str("    )");
        }
        Instr::Seq(_, body) | Instr::Beside(body) => {
            out.push('\n');
            sequence(out, body, 4, func, names);
            out.push_str("    ");
        }
        Instr::Loop { label, result, body } => {
            out.push_str(&format!("(loop ${label}"));
            out.push_str(&results(result, true));
            out.push('\n');
            sequence(out, body, 4, func, names);
            out.push_str("    )");
        }
        Instr::If { label, result, cond, then, otherwise } => {
            out.push_str("(if ");
            if let Some(label) = label {
                out.push_str(&format!("${label} "));
            }
            out.push_str(&results(result, false));
            instr(out, cond, func, names);
            out.push_str(" (then");
            if !then.is_empty() {
                out.push(' ');
            }
            inline(out, then, func, names);
            out.push(')');
            if !otherwise.is_empty() {
                out.push_str(" (else ");
                inline(out, otherwise, func, names);
                out.push(')');
            }
            out.push(')');
        }
        Instr::Chain { result, arms, otherwise } => {
            for (i, (cond, then)) in arms.iter().enumerate() {
                out.push_str("(if ");
                out.push_str(&results(result, false));
                instr(out, cond, func, names);
                out.push_str(" (then");
                if !then.is_empty() {
                    out.push(' ');
                }
                inline(out, then, func, names);
                out.push(')');
                if i + 1 < arms.len() || !otherwise.is_empty() {
                    out.push_str(" (else ");
                }
            }
            inline(out, otherwise, func, names);
            for i in 0..arms.len() {
                if i + 1 < arms.len() || !otherwise.is_empty() {
                    out.push(')');
                }
                out.push(')');
            }
        }
        Instr::Br(label) => out.push_str(&format!("(br ${label})")),
        Instr::BrIf(label, cond) => {
            out.push_str(&format!("(br_if ${label} "));
            instr(out, cond, func, names);
            out.push(')');
        }
        Instr::MemorySize => out.push_str("(memory.size)"),
        Instr::Return => out.push_str("(return)"),
        Instr::Unreachable => out.push_str("(unreachable)"),
        Instr::At(_, inner) => instr(out, inner, func, names),
    }
}
