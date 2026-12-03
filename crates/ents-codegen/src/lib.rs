//! Encantis code generation (docs/compiler-design.md, section 6): a checked
//! module lowered to WebAssembly, written with `wasm-encoder`, validated with
//! `wasmparser` before it leaves, and printed as WAT with `wasmprinter`, so
//! the text and the binary never disagree.
//!
//! The walking skeleton holds every value in registers: integers, floats and
//! bools, one wasm value each, and the several results of a function. Each
//! function is lowered to a flat list of instructions; nothing recurses
//! deeper than the source's nesting.

mod lower;

use ents_sema::check::CheckedModule;
use ents_sema::hir::{ModuleItems, Scope};
use ents_sema::ty::{FloatTy, TypeData, TypeId, Types};
use wasm_encoder::{
    CodeSection, EntityType, ExportKind, ExportSection, FunctionSection, GlobalSection, GlobalType, ImportSection, MemorySection, MemoryType, Module,
    TypeSection, ValType,
};

pub use lower::LowerError;

/// Which module to build
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// The test build: the module's tests are functions exported as
    /// `test:<name>`, and a failed `assert` calls `test.__assert_fail`
    pub tests: bool,
}

/// A module compiled
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compiled {
    pub wasm: Vec<u8>,
    /// In the test build: each test's export, and its title as the report
    /// says it (`outer > inner`)
    pub tests: Vec<(String, String)>,
}

/// The wasm values a type is held in
pub fn wasm_types(types: &Types, t: TypeId) -> Option<Vec<ValType>> {
    Some(match types.get(t) {
        TypeData::Unit => Vec::new(),
        TypeData::Bool => vec![ValType::I32],
        TypeData::Int(i) if i.bits <= 32 => vec![ValType::I32],
        TypeData::Int(i) if i.bits <= 64 => vec![ValType::I64],
        TypeData::Float(FloatTy::F32) => vec![ValType::F32],
        TypeData::Float(FloatTy::F64) => vec![ValType::F64],
        TypeData::Tuple(parts) => {
            let mut out = Vec::new();
            for &p in parts.iter() {
                if matches!(types.get(p), TypeData::Tuple(_)) {
                    return None;
                }
                out.extend(wasm_types(types, p)?);
            }
            out
        }
        _ => return None,
    })
}

pub use ents_sema::check::test_export_name;

/// The module, or why it could not be made
pub fn compile(items: &ModuleItems, checked: &CheckedModule, types: &Types, options: Options) -> Result<Compiled, LowerError> {
    let mut module = Module::new();
    let mut type_section = TypeSection::new();
    let mut imports = ImportSection::new();
    let mut functions = FunctionSection::new();
    let mut code = CodeSection::new();
    let mut exports = ExportSection::new();
    let mut globals = GlobalSection::new();
    let mut memories = MemorySection::new();
    // Function types, each written once
    let mut sigs: Vec<(Vec<ValType>, Vec<ValType>)> = Vec::new();
    let mut sig = |params: Vec<ValType>, results: Vec<ValType>, section: &mut TypeSection| {
        if let Some(i) = sigs.iter().position(|(p, r)| *p == params && *r == results) {
            return i as u32;
        }
        section.ty().function(params.iter().copied(), results.iter().copied());
        sigs.push((params, results));
        sigs.len() as u32 - 1
    };

    // Imports: the test host's assert
    let mut imported = 0u32;
    let assert_fail = if options.tests {
        let t = sig(vec![ValType::I32], vec![], &mut type_section);
        imports.import("test", "__assert_fail", EntityType::Function(t));
        imported += 1;
        Some(0)
    } else {
        None
    };

    // Which functions are in the module: those of a test only in the test build
    let included: Vec<bool> = items.funcs.iter().map(|f| options.tests || f.scope == Scope::Module).collect();
    let mut func_index = vec![u32::MAX; items.funcs.len()];
    let mut next = imported;
    for (i, inc) in included.iter().enumerate() {
        if *inc {
            func_index[i] = next;
            next += 1;
        }
    }

    // Globals
    for (i, g) in items.globals.iter().enumerate() {
        let ty = checked.env.globals[i].ty;
        let Some(vt) = wasm_types(types, ty).filter(|v| v.len() == 1) else {
            return Err(LowerError::unsupported(g.range, format!("a global of type {}", types.display(ty))));
        };
        let init = match checked.global_values.get(i).cloned().flatten() {
            Some(v) => lower::const_expr(types, ty, &v),
            None => lower::zero_expr(vt[0]),
        };
        globals.global(GlobalType { val_type: vt[0], mutable: true, shared: false }, &init);
        if let Some((name, _)) = &g.export {
            exports.export(name, ExportKind::Global, i as u32);
        }
    }

    // Functions
    let ctx = lower::Ctx { items, checked, types, func_index: &func_index, assert_fail };
    for (i, f) in items.funcs.iter().enumerate() {
        if !included[i] {
            continue;
        }
        let sig_ = &checked.env.funcs[i];
        let mut params = Vec::new();
        for &p in &sig_.params {
            params.extend(wasm_types(types, p).ok_or_else(|| LowerError::unsupported(f.range, format!("a parameter of type {}", types.display(p))))?);
        }
        let mut results = Vec::new();
        for &r in &sig_.results {
            results.extend(wasm_types(types, r).ok_or_else(|| LowerError::unsupported(f.range, format!("a result of type {}", types.display(r))))?);
        }
        let t = sig(params, results, &mut type_section);
        functions.function(t);
        let body = lower::function(&ctx, i)?;
        code.function(&body);
        if let Some((name, _)) = &f.export {
            exports.export(name, ExportKind::Func, func_index[i]);
        }
    }

    // Tests, as functions with no parameters and no result: each test with
    // no tests in it, also an empty one; a group's statements never run
    let mut tests = Vec::new();
    if options.tests {
        let t = sig(vec![], vec![], &mut type_section);
        for (i, test) in items.tests.iter().enumerate() {
            if !test.runs() {
                continue;
            }
            functions.function(t);
            let body = lower::test(&ctx, i)?;
            code.function(&body);
            let export = test_export_name(&test.path);
            exports.export(&export, ExportKind::Func, next);
            next += 1;
            tests.push((export, test.path.join(" > ")));
        }
    }

    if let Some(m) = items.memory.first() {
        memories.memory(MemoryType { minimum: m.min.unwrap_or(1), maximum: m.max, memory64: false, shared: false, page_size_log2: None });
        if let Some((name, _)) = &m.export {
            exports.export(name, ExportKind::Memory, 0);
        }
    }

    module.section(&type_section);
    if imported > 0 {
        module.section(&imports);
    }
    module.section(&functions);
    if !memories.is_empty() {
        module.section(&memories);
    }
    if !globals.is_empty() {
        module.section(&globals);
    }
    module.section(&exports);
    module.section(&code);
    let wasm = module.finish();
    validate(&wasm).map_err(|m| LowerError::Internal(format!("the module is not valid WebAssembly: {m}")))?;
    Ok(Compiled { wasm, tests })
}

/// Whether bytes are a valid module of WebAssembly 2.0
pub fn validate(wasm: &[u8]) -> Result<(), String> {
    let mut validator = wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::WASM2);
    validator.validate_all(wasm).map(|_| ()).map_err(|e| e.to_string())
}

/// A module as WAT
pub fn to_wat(wasm: &[u8]) -> Result<String, String> {
    wasmprinter::print_bytes(wasm).map_err(|e| e.to_string())
}

