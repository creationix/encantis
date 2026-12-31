//! What an editor says of the words of the language.

/// Each builtin with its signature for any type `T` of its class, and what
/// it does.
pub const BUILTINS: [(&str, &str, &str); 17] = [
    ("sizeof", "(T) -> u32", "How many bytes a value of a type takes in memory."),
    ("view", "(T, p: []U) -> []T", "The memory a pointer or slice reaches seen as elements of T, a type of numbers, keeping its extent."),
    ("cstr_len", "(z: *[!]T) -> u32", "The length of a terminated array: the elements before its first zero, found by a scan."),
    ("cstr", "(z: *[!]T) -> []T", "The slice of a terminated array: its address and the length a scan finds."),
    ("sqrt", "(x: T) -> T", "Square root (f32/f64)."),
    ("abs", "(x: T) -> T", "Absolute value (floats and signed integers)."),
    ("ceil", "(x: T) -> T", "Round up to nearest integer (f32/f64)."),
    ("floor", "(x: T) -> T", "Round down to nearest integer (f32/f64)."),
    ("trunc", "(x: T) -> T", "Truncate toward zero (f32/f64)."),
    ("nearest", "(x: T) -> T", "Round to nearest even (f32/f64)."),
    ("min", "(a: T, b: T) -> T", "Minimum of two values (all numeric types)."),
    ("max", "(a: T, b: T) -> T", "Maximum of two values (all numeric types)."),
    ("copysign", "(x: T, y: T) -> T", "Copy sign of y to x (f32/f64)."),
    ("clz", "(x: T) -> u8", "Count leading zeros, in 32 or 64 bits (an integer of up to 64 bits; u8/i16 are counted in 32)."),
    ("ctz", "(x: T) -> u8", "Count trailing zeros, in 32 or 64 bits (an integer of up to 64 bits; u8/i16 are counted in 32)."),
    (
        "popcnt",
        "(x: T) -> u8",
        "Population count - number of 1 bits, in 32 or 64 bits (an integer of up to 64 bits; i8/i16 sign-extended).",
    ),
    ("mul_hi", "(a: u64, b: u64) -> u64", "High 64 bits of the 128-bit product of two u64."),
];

/// What a keyword or the name of a type means, of those whose name does not
/// say it.
pub const MEANT: [(&str, &str); 17] = [
    ("as", "Widen or view the same register, including a sign change or narrowing within 32 bits."),
    (
        "to",
        "Convert a value to a number or pointer type using only the instructions needed, possibly none. Float-to-integer overflow traps.",
    ),
    ("asbits", "Reinterpret a float and an integer of the same width without changing the bits."),
    ("within", "Truncate a float toward zero and saturate to i32, u32, i64 or u64. NaN gives zero."),
    ("i8", "8-bit signed integer"),
    ("u8", "8-bit unsigned integer"),
    ("i16", "16-bit signed integer"),
    ("u16", "16-bit unsigned integer"),
    ("i32", "32-bit signed integer"),
    ("u32", "32-bit unsigned integer"),
    ("i64", "64-bit signed integer"),
    ("u64", "64-bit unsigned integer"),
    ("u128", "128-bit unsigned integer (SIMD v128)"),
    ("u256", "256-bit unsigned integer (2x SIMD v128)"),
    ("u512", "512-bit unsigned integer (4x SIMD v128)"),
    ("f32", "32-bit floating point"),
    ("f64", "64-bit floating point"),
];
