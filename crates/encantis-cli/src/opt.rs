//! Port of the optimizing half of `packages/cli/src/wasm.ts`: binaryen, in
//! this process. TypeScript drives binaryen's C API (the npm package,
//! 129.0.0); here it is the binaryen the `wasm-opt` crate builds from source
//! (`BINARYEN_VERSION`), driven through the same steps: read, set features,
//! validate, pass runners with the same options, write with Stack IR.
//! See `crates/DIVERGENCES.md` for what the newer binaryen changes.

use std::fs;
use std::path::Path;

use wasm_opt::base::{Feature, FeatureSet, Module, ModuleReader, ModuleWriter, PassOptions, PassRunner};

/// The binaryen this command optimizes with: `encantis --version` names it.
/// The `wasm-opt` crate's version is binaryen's (0.133.0 is version_133).
pub const BINARYEN_VERSION: &str = "133";

/// 'optimize' (-O) is binaryen's -Oz. 'release' (--release) is the smallest
/// module of several tries, see release().
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptimizeMode {
    Optimize,
    Release,
}

/// Why a module was not optimized, in a sentence for the command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptimizeError(pub String);

impl std::fmt::Display for OptimizeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn failed(e: impl std::fmt::Display) -> OptimizeError {
    OptimizeError(format!("binaryen failed: {e}"))
}

/// The module optimized, or an OptimizeError: binaryen does not accept the
/// module, failed, or wrote a module that does not validate. The caller
/// decides whether to fall back to the module as it was.
pub fn optimize_wasm(wasm: &[u8], mode: OptimizeMode) -> Result<Vec<u8>, OptimizeError> {
    // binaryen reads and writes files
    let dir = tempfile::tempdir().map_err(failed)?;
    let optimized = match mode {
        OptimizeMode::Release => release(dir.path(), wasm)?,
        OptimizeMode::Optimize => oz(dir.path(), wasm)?,
    };
    if optimized != wasm {
        read(dir.path(), &optimized, "binaryen's output")?;
    }
    Ok(optimized)
}

/// What binaryen may read and write: WebAssembly 2.0, which is what the
/// assembler accepts. The optimizer may use one of these where the input did
/// not (i32.extend8_s for a pair of shifts), never anything newer. binaryen
/// requires bulk-memory-opt (memory.copy, memory.fill) with bulk memory.
fn features() -> FeatureSet {
    let mut set = FeatureSet::new();
    set.set_mvp();
    for feature in [
        Feature::MutableGlobals,
        Feature::TruncSat,
        Feature::SignExt,
        Feature::Simd,
        Feature::BulkMemory,
        Feature::BulkMemoryOpt,
        Feature::Multivalue,
        Feature::ReferenceTypes,
    ] {
        set.set(feature, true);
    }
    set
}

/// The options of a run: the levels as given and the rest binaryen's
/// defaults, which assume nothing of the program (traps happen, low memory
/// is used, imported memory is not zeroed, floats are exact). No debug info:
/// no name section.
fn settings(optimize_level: i32, shrink_level: i32) -> PassOptions {
    let mut options = PassOptions::new();
    options.set_optimize_level(optimize_level);
    options.set_shrink_level(shrink_level);
    options.set_debug_info(false);
    options.set_traps_never_happen(false);
    options.set_low_memory_unused(false);
    options.set_zero_filled_memory(false);
    options.set_fast_math(false);
    options.set_world_mode(false);
    options
}

/// The module in binaryen, checked: one that does not validate is refused
/// (binaryen has printed why, on stderr).
fn read(dir: &Path, wasm: &[u8], what: &str) -> Result<Module, OptimizeError> {
    let path = dir.join("in.wasm");
    fs::write(&path, wasm).map_err(failed)?;
    let mut module = Module::new();
    let mut none = FeatureSet::new();
    none.set_mvp();
    module.apply_features(features(), none);
    let mut reader = ModuleReader::new();
    reader.set_debug_info(false);
    reader.set_dwarf(false);
    reader.read_binary(&path, &mut module, None).map_err(failed)?;
    // binaryen's C API, which TypeScript drives, does not keep the order
    // the module's types came in (as wasm-opt without --preserve-type-order):
    // with this the bytes are those of the TypeScript command given the same
    // binaryen.
    module.clear_type_indices();
    if !wasm_opt::base::validate_wasm(&mut module) {
        return Err(OptimizeError(format!("{what} does not validate in binaryen (its report is above)")));
    }
    Ok(module)
}

/// binaryen's default pipeline at the levels given, once
fn optimize(module: &mut Module, optimize_level: i32, shrink_level: i32) {
    let mut runner = PassRunner::new_with_options(module, settings(optimize_level, shrink_level));
    runner.add_default_optimization_passes();
    runner.run();
}

/// The module's bytes. As wasm-opt does when it writes an optimized module:
/// Stack IR drops local.set/local.get pairs the tree IR needs. Without it the
/// module is a few bytes larger than `wasm-opt -Oz` makes it. Every module
/// is written after a run at -Oz, and with those levels.
fn emit_binary(dir: &Path, module: &mut Module) -> Result<Vec<u8>, OptimizeError> {
    let path = dir.join("out.wasm");
    let mut writer = ModuleWriter::new();
    writer.set_debug_info(false);
    writer.set_emit_module_name(false);
    writer.set_stack_ir_options(true, true, 2, 2);
    writer.write_binary(module, &path).map_err(failed)?;
    fs::read(&path).map_err(failed)
}

/// binaryen's default pipeline at -Oz, once: what `wasm-opt -Oz` writes.
fn oz(dir: &Path, wasm: &[u8]) -> Result<Vec<u8>, OptimizeError> {
    let mut module = read(dir, wasm, "the module")?;
    optimize(&mut module, 2, 2);
    emit_binary(dir, &mut module)
}

/// The smallest of: -Oz, -O3 then -Oz, and binaryen's rse pass once then -Oz,
/// each repeated at -Oz while the module keeps shrinking (as wasm-opt
/// --converge does), and the module as it came, since binaryen's rewriting of
/// multi-value code can make a module larger than it was. Ties go to the
/// first.
///
/// (The measurements that led to each try are in wasm.ts.) The rse try is a
/// try of its own, never in place of another: -Oz runs coalesce-locals before
/// rse, which can leave a store of a counter's zero that rse run first
/// removes.
fn release(dir: &Path, wasm: &[u8]) -> Result<Vec<u8>, OptimizeError> {
    let tries = [
        converge(dir, wasm, &[(2, 2)], &[])?,
        converge(dir, wasm, &[(3, 0), (2, 2)], &[])?,
        converge(dir, wasm, &[(2, 2)], &["rse"])?,
        wasm.to_vec(),
    ];
    let mut best = &tries[0];
    for next in &tries[1..] {
        if next.len() < best.len() {
            best = next;
        }
    }
    Ok(best.clone())
}

const MAX_ROUNDS: usize = 10;

/// The module after binaryen's passes `passes`, if any, once, and then its
/// default pipeline at each of `levels`, repeated at -Oz while it shrinks.
fn converge(dir: &Path, wasm: &[u8], levels: &[(i32, i32)], passes: &[&str]) -> Result<Vec<u8>, OptimizeError> {
    let mut module = read(dir, wasm, "the module")?;
    if !passes.is_empty() {
        let mut runner = PassRunner::new_with_options(&mut module, settings(2, 2));
        for pass in passes {
            runner.add(pass);
        }
        runner.run();
    }
    for &(optimize_level, shrink_level) in levels {
        optimize(&mut module, optimize_level, shrink_level);
    }
    let mut best = emit_binary(dir, &mut module)?;
    for _ in 0..MAX_ROUNDS {
        optimize(&mut module, 2, 2);
        let next = emit_binary(dir, &mut module)?;
        if next.len() >= best.len() {
            break;
        }
        best = next;
    }
    Ok(best)
}
