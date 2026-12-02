//! Port of `packages/cli/src/wasm.ts`: the binary the `wasm` command writes:
//! the compiler's WAT assembled, optimized in this process by binaryen (the
//! `opt` feature, see `opt.rs`), and measured.

use std::io::Write;

/// The module the compiler's WAT is, as wabt reads it for the TypeScript
/// command: assembled, with no custom section (wabt writes none; the `wat`
/// crate adds the names), and valid as WebAssembly 2.0, which is what wabt
/// accepts with SIMD, multi-value and bulk memory on top of what it reads by
/// default (mutable globals, saturating float-to-int, sign extension,
/// reference types). The error is the message to print after `WAT error: `.
pub fn wat_to_wasm(wat: &str) -> Result<Vec<u8>, String> {
    let assembled = wat::parse_str(wat).map_err(|e| e.to_string())?;
    let wasm = without_custom_sections(&assembled);
    validate(&wasm)?;
    Ok(wasm)
}

/// Whether a module is valid WebAssembly 2.0
pub fn validate(wasm: &[u8]) -> Result<(), String> {
    let mut validator = wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::WASM2);
    validator.validate_all(wasm).map(|_| ()).map_err(|e| format!("validate failed: {e}"))
}

/// A module without its custom sections (id 0): the name section, above all.
pub fn without_custom_sections(wasm: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(wasm.len());
    if wasm.len() < 8 {
        return wasm.to_vec();
    }
    out.extend_from_slice(&wasm[..8]);
    let mut at = 8;
    while at < wasm.len() {
        let start = at;
        let id = wasm[at];
        at += 1;
        // The section's size, an unsigned LEB128
        let mut size: u64 = 0;
        let mut shift = 0;
        loop {
            let Some(&b) = wasm.get(at) else {
                // Not a module: left as it is, for the validator to refuse
                return wasm.to_vec();
            };
            at += 1;
            size |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                break;
            }
            shift += 7;
            if shift > 35 {
                return wasm.to_vec();
            }
        }
        let end = at.saturating_add(size as usize);
        if end > wasm.len() {
            return wasm.to_vec();
        }
        if id != 0 {
            out.extend_from_slice(&wasm[start..end]);
        }
        at = end;
    }
    out
}

/// Sizes of a module compressed as a server would store it, at the highest
/// levels: gzip -9 (with the `zlib-ng` feature by zlib-ng, as Bun's
/// `node:zlib`: the TypeScript command's sizes) and brotli quality 11.
pub fn gzip_size(wasm: &[u8]) -> usize {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(9));
    encoder.write_all(wasm).expect("writing to memory");
    encoder.finish().expect("writing to memory").len()
}

pub fn brotli_size(wasm: &[u8]) -> usize {
    // Node's defaults: quality 11, a window of 22 bits, as a stream of
    // unknown length
    let encoder = brotlic::BrotliEncoderOptions::new()
        .quality(brotlic::Quality::best())
        .window_size(brotlic::WindowSize::new(22).expect("a window size"))
        .build()
        .expect("brotli's defaults");
    let mut writer = brotlic::CompressorWriter::with_encoder(encoder, Vec::new());
    writer.write_all(wasm).expect("writing to memory");
    writer.into_inner().expect("writing to memory").len()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAT: &str = r#"(module
  (func $add (export "add") (param $a i32) (param $b i32) (result i32)
    (i32.add (local.get $a) (local.get $b))))"#;

    #[test]
    fn assembles_without_a_name_section() {
        let wasm = wat_to_wasm(WAT).unwrap();
        // The names of `$add`, `$a` and `$b` are in the `wat` crate's module
        assert!(wat::parse_str(WAT).unwrap().len() > wasm.len());
        for payload in wasmparser::Parser::new(0).parse_all(&wasm) {
            assert!(!matches!(payload.unwrap(), wasmparser::Payload::CustomSection(_)));
        }
        // wabt's bytes for the same text
        assert_eq!(
            wasm,
            [
                0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, // header
                0x01, 0x07, 0x01, 0x60, 0x02, 0x7f, 0x7f, 0x01, 0x7f, // type
                0x03, 0x02, 0x01, 0x00, // function
                0x07, 0x07, 0x01, 0x03, 0x61, 0x64, 0x64, 0x00, 0x00, // export
                0x0a, 0x09, 0x01, 0x07, 0x00, 0x20, 0x00, 0x20, 0x01, 0x6a, 0x0b, // code
            ]
        );
    }

    #[test]
    fn refuses_what_wabt_refuses() {
        // Not text
        assert!(wat_to_wasm("(module (func (i32.bogus)))").is_err());
        // Not valid
        let e = wat_to_wasm("(module (func (result i32) (i64.const 1)))").unwrap_err();
        assert!(e.starts_with("validate failed: "), "{e}");
        // Newer than WebAssembly 2.0: a tail call
        assert!(wat_to_wasm("(module (func $f (return_call $f)))").is_err());
        // WebAssembly 2.0: multi-value, bulk memory, SIMD, reference types,
        // sign extension, saturating conversions
        wat_to_wasm(
            r#"(module
  (import "env" "g" (global $g externref))
  (memory 1)
  (func (param externref) (result i32 i32)
    (memory.fill (i32.const 0) (i32.const 0) (i32.const 8))
    (drop (i8x16.splat (i32.const 1)))
    (drop (i32.trunc_sat_f64_s (f64.const 1)))
    (i32.extend8_s (i32.const 1))
    (ref.is_null (local.get 0))))"#,
        )
        .unwrap();
    }

    #[test]
    fn sizes() {
        let wasm = wat_to_wasm(WAT).unwrap();
        assert!(gzip_size(&wasm) > 18);
        assert!(brotli_size(&wasm) > 0);
    }
}
