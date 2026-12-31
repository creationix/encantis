//! Sizes of a module compressed as a server would store it, at the highest
//! levels: gzip -9 and brotli quality 11.
//!
//! The released command measures with zlib and the brotli library, and
//! this one with `miniz_oxide` and the `brotli` crate, which are other
//! encoders of the same formats: most sizes are the same and some are a
//! few bytes off (docs/design/rust-compiler.md, "Commands").

use miniz_oxide::deflate::core::{compress, create_comp_flags_from_zip_params, CompressorOxide, TDEFLFlush};

/// The bytes of the module as a gzip file: deflate at its highest level,
/// between gzip's header of 10 bytes and its trailer of 8. zlib writes each
/// block with its own codes or with the fixed ones, whichever is shorter,
/// and miniz does not choose: it writes a stream one way or the other. A
/// small module does better with the fixed codes, so the smaller of the two
/// streams is the size.
pub fn gzip_size(wasm: &[u8]) -> usize {
    // (deflate's own strategy, and the one of fixed codes)
    const DEFAULT: i32 = 0;
    const FIXED: i32 = 4;
    let deflated = |strategy: i32| {
        let mut compressor = CompressorOxide::new(create_comp_flags_from_zip_params(9, -15, strategy));
        // (no stream is longer than its input stored, a few bytes for each 64 KiB of it)
        let mut out = vec![0u8; wasm.len() + wasm.len() / 1000 + 128];
        let (_, _, written) = compress(&mut compressor, wasm, &mut out, TDEFLFlush::Finish);
        written
    };
    10 + deflated(DEFAULT).min(deflated(FIXED)) + 8
}

/// The bytes of the module compressed by brotli as it is by default:
/// quality 11, a window of 4 MiB.
pub fn brotli_size(wasm: &[u8]) -> usize {
    let params = brotli::enc::BrotliEncoderParams { quality: 11, lgwin: 22, ..Default::default() };
    let mut out = Vec::new();
    brotli::BrotliCompress(&mut &wasm[..], &mut out, &params).expect("a Vec takes what is written to it");
    out.len()
}

/// How much a size changed, as a signed percentage with one digit after
/// the point: `-45.8%`, `+0.8%`. The digit is rounded as JavaScript's
/// `toFixed` rounds it: on the number as a double has it, a half up.
pub fn change(before: usize, after: usize) -> String {
    let percent = (after as f64 - before as f64) * 100.0 / before as f64;
    if !percent.is_finite() {
        return format!(
            "{}%",
            if percent.is_nan() {
                "NaN"
            } else if percent > 0.0 {
                "+Infinity"
            } else {
                "-Infinity"
            }
        );
    }
    // Every digit the double has, so that none is rounded before the one asked for
    let digits = format!("{:.400}", percent.abs());
    let (whole, fraction) = digits.split_once('.').expect("a fixed number has a point");
    let mut tenths: u128 = whole.parse::<u128>().expect("digits") * 10 + u128::from(fraction.as_bytes()[0] - b'0');
    if fraction.as_bytes()[1] >= b'5' {
        tenths += 1;
    }
    // (JavaScript writes what rounds to nothing with the sign it had: -0.0)
    let sign = if percent > 0.0 {
        "+"
    } else if percent < 0.0 {
        "-"
    } else {
        ""
    };
    format!("{sign}{}.{}%", tenths / 10, tenths % 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_a_signed_percentage() {
        assert_eq!(change(111, 92), "-17.1%");
        assert_eq!(change(100, 100), "0.0%");
        assert_eq!(change(1000, 1008), "+0.8%");
        assert_eq!(change(7162, 8090), "+13.0%");
        // A half is rounded up where the double is the half: 12.25, and not
        // where the double is under it: 0.15 is 0.1499999999999999944
        assert_eq!(change(400, 351), "-12.3%");
        assert_eq!(change(2000, 2003), "+0.1%");
        assert_eq!(change(2000, 1999), "-0.1%");
        assert_eq!(change(100000, 99999), "-0.0%");
        assert_eq!(change(3, 1), "-66.7%");
    }

    #[test]
    fn the_compressed_sizes_are_of_whole_files() {
        // (an empty file compressed is a header and little else)
        assert!((18..=24).contains(&gzip_size(&[])));
        assert!((1..=4).contains(&brotli_size(&[])));
        let module = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
        assert!(gzip_size(&module) > 18 && brotli_size(&module) > 4);
    }
}
