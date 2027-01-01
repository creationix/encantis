//! binaryen, through its C API: what the command line needs of it to
//! optimize a module, and nothing else. `build.rs` builds the one version
//! of it, `VERSION`.
//!
//! binaryen's settings are global to the process, so a `Session` holds a
//! lock while it works.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::{Mutex, MutexGuard};

/// The binaryen this is, as `--version` says it.
pub const VERSION: &str = "129";

#[repr(C)]
struct Written {
    binary: *mut c_void,
    bytes: usize,
    source_map: *mut c_char,
}

type ModuleRef = *mut c_void;
type FunctionRef = *mut c_void;

extern "C" {
    fn BinaryenFeatureMutableGlobals() -> u32;
    fn BinaryenFeatureNontrappingFPToInt() -> u32;
    fn BinaryenFeatureSignExt() -> u32;
    fn BinaryenFeatureSIMD128() -> u32;
    fn BinaryenFeatureBulkMemory() -> u32;
    fn BinaryenFeatureBulkMemoryOpt() -> u32;
    fn BinaryenFeatureMultivalue() -> u32;
    fn BinaryenFeatureReferenceTypes() -> u32;

    fn BinaryenModuleRead(input: *mut c_char, size: usize) -> ModuleRef;
    fn BinaryenModuleParse(text: *const c_char) -> ModuleRef;
    fn BinaryenModuleSetFeatures(module: ModuleRef, features: u32);
    fn BinaryenModuleValidate(module: ModuleRef) -> bool;
    fn BinaryenModuleOptimize(module: ModuleRef);
    fn BinaryenModuleRunPasses(module: ModuleRef, passes: *const *const c_char, count: u32);
    fn BinaryenModuleAllocateAndWrite(module: ModuleRef, source_map_url: *const c_char) -> Written;
    fn BinaryenModuleDispose(module: ModuleRef);

    fn BinaryenGetNumFunctions(module: ModuleRef) -> u32;
    fn BinaryenGetFunctionByIndex(module: ModuleRef, index: u32) -> FunctionRef;
    fn BinaryenFunctionGetName(function: FunctionRef) -> *const c_char;
    fn BinaryenFunctionGetBody(function: FunctionRef) -> *mut c_void;

    fn BinaryenSetOptimizeLevel(level: c_int);
    fn BinaryenSetShrinkLevel(level: c_int);
    fn BinaryenSetDebugInfo(on: bool);
    fn BinaryenSetGenerateStackIR(on: bool);
    fn BinaryenSetOptimizeStackIR(on: bool);
    fn BinaryenSetTrapsNeverHappen(on: bool);
    fn BinaryenSetLowMemoryUnused(on: bool);
    fn BinaryenSetZeroFilledMemory(on: bool);
    fn BinaryenSetFastMath(on: bool);
    fn BinaryenSetClosedWorld(on: bool);
    fn BinaryenClearPassArguments();
    fn BinaryenClearPassesToSkip();

    fn free(pointer: *mut c_void);
}

static LOCK: Mutex<()> = Mutex::new(());

/// binaryen, for one piece of work: nothing else in the process changes its
/// settings meanwhile.
pub struct Session {
    _held: MutexGuard<'static, ()>,
}

impl Session {
    pub fn start() -> Session {
        Session { _held: LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) }
    }

    /// Every setting the optimizer reads: the levels as given, and the rest
    /// as binaryen starts with them, which assume nothing of the program
    /// (traps happen, low memory is used, an imported memory is not zeroed,
    /// floats are exact). No debug info, so no name section. Stack IR as
    /// `wasm-opt` writes an optimized module with.
    pub fn settings(&self, optimize_level: i32, shrink_level: i32) {
        unsafe {
            BinaryenSetOptimizeLevel(optimize_level);
            BinaryenSetShrinkLevel(shrink_level);
            BinaryenSetDebugInfo(false);
            BinaryenSetGenerateStackIR(true);
            BinaryenSetOptimizeStackIR(true);
            BinaryenSetTrapsNeverHappen(false);
            BinaryenSetLowMemoryUnused(false);
            BinaryenSetZeroFilledMemory(false);
            BinaryenSetFastMath(false);
            BinaryenSetClosedWorld(false);
            BinaryenClearPassArguments();
            BinaryenClearPassesToSkip();
        }
    }

    /// The module of the bytes, with the features of WebAssembly 2.0, or
    /// `None` where binaryen says it does not validate (it prints why).
    /// The bytes have to be a module some validator took: binaryen ends the
    /// process on bytes it cannot read.
    pub fn read(&self, wasm: &[u8]) -> Option<Module<'_>> {
        let mut copy = wasm.to_vec();
        let module = Module { module: unsafe { BinaryenModuleRead(copy.as_mut_ptr().cast(), copy.len()) }, session: self };
        unsafe { BinaryenModuleSetFeatures(module.module, features()) };
        unsafe { BinaryenModuleValidate(module.module) }.then_some(module)
    }

    /// The module of a text, whose instructions may have places
    /// (`;;@ file:line:column`). The text has to be a module's: binaryen
    /// ends the process on one it cannot read. None for one with a NUL.
    pub fn parse(&self, text: String) -> Option<Module<'_>> {
        let text = CString::new(text).ok()?;
        let module = Module { module: unsafe { BinaryenModuleParse(text.as_ptr()) }, session: self };
        unsafe { BinaryenModuleSetFeatures(module.module, features()) };
        Some(module)
    }
}

/// What binaryen may read and write: WebAssembly 2.0. It asks for
/// bulk-memory-opt (`memory.copy`, `memory.fill`) with bulk memory.
fn features() -> u32 {
    unsafe {
        BinaryenFeatureMutableGlobals()
            | BinaryenFeatureNontrappingFPToInt()
            | BinaryenFeatureSignExt()
            | BinaryenFeatureSIMD128()
            | BinaryenFeatureBulkMemory()
            | BinaryenFeatureBulkMemoryOpt()
            | BinaryenFeatureMultivalue()
            | BinaryenFeatureReferenceTypes()
    }
}

/// A module in binaryen.
pub struct Module<'s> {
    module: ModuleRef,
    session: &'s Session,
}

impl Module<'_> {
    /// binaryen's default pipeline, at the levels of `wasm-opt -O<n>`.
    pub fn optimize(&mut self, optimize_level: i32, shrink_level: i32) {
        self.session.settings(optimize_level, shrink_level);
        unsafe { BinaryenModuleOptimize(self.module) }
    }

    /// The passes named, once, in order.
    pub fn run_passes(&mut self, passes: &[&str]) {
        self.session.settings(2, 2);
        let names: Vec<CString> = passes.iter().map(|p| CString::new(*p).expect("a pass's name has no NUL")).collect();
        let pointers: Vec<*const c_char> = names.iter().map(|n| n.as_ptr()).collect();
        unsafe { BinaryenModuleRunPasses(self.module, pointers.as_ptr(), pointers.len() as u32) }
    }

    /// The module's bytes.
    pub fn write(&mut self) -> Vec<u8> {
        self.written(std::ptr::null()).0
    }

    /// The module's bytes, and the source map of the places that its
    /// instructions have.
    pub fn write_mapped(&mut self) -> (Vec<u8>, String) {
        self.written(c"map".as_ptr())
    }

    fn written(&mut self, map_url: *const c_char) -> (Vec<u8>, String) {
        let written = unsafe { BinaryenModuleAllocateAndWrite(self.module, map_url) };
        let bytes = unsafe { std::slice::from_raw_parts(written.binary.cast::<u8>(), written.bytes) }.to_vec();
        let map = unsafe { text_of(written.source_map) };
        unsafe {
            free(written.binary);
            if !written.source_map.is_null() {
                free(written.source_map.cast());
            }
        }
        (bytes, map)
    }

    /// The names its functions have in binaryen, in their order: of those it
    /// imports, and of its own.
    pub fn functions(&self) -> (Vec<String>, Vec<String>) {
        let (mut imports, mut own) = (Vec::new(), Vec::new());
        for i in 0..unsafe { BinaryenGetNumFunctions(self.module) } {
            let function = unsafe { BinaryenGetFunctionByIndex(self.module, i) };
            // (one that is imported has no body: its module may be called "")
            let (name, body) = unsafe { (text_of(BinaryenFunctionGetName(function)), BinaryenFunctionGetBody(function)) };
            if body.is_null() { &mut imports } else { &mut own }.push(name);
        }
        (imports, own)
    }
}

/// A text of binaryen's, nothing for none.
///
/// # Safety
/// The pointer is null or to a text that ends with a NUL.
unsafe fn text_of(pointer: *const c_char) -> String {
    if pointer.is_null() {
        return String::new();
    }
    CStr::from_ptr(pointer).to_string_lossy().into_owned()
}

impl Drop for Module<'_> {
    fn drop(&mut self) {
        unsafe { BinaryenModuleDispose(self.module) }
    }
}
