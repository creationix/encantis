// =============================================================================
// The words of the language the editor knows without an analysis: keywords,
// builtins and primitive types, with what hover and completion say of them
// =============================================================================

// The reserved words (keyword in encantis-grammar.ohm), and `assert` and
// `test`, which start statements and declarations
export const KEYWORDS: ReadonlySet<string> = new Set([
  'if', 'elif', 'else', 'while', 'for', 'in', 'loop', 'match', 'break', 'continue', 'return', 'when', 'defer',
  'func', 'let', 'set', 'global', 'data', 'def', 'type', 'enum', 'extern', 'import', 'export', 'memory', 'mut',
  'as', 'asbits', 'true', 'false', 'none', 'sizeof', 'comptime', 'assert', 'test',
]);

// Only to and within can also be ordinary names.
export const CONVERSIONS = new Map([
  ['as', 'Widen or view the same register, including a sign change or narrowing within 32 bits.'],
  ['to', 'Convert a value to a number or pointer type using only the instructions needed, possibly none. Float-to-integer overflow traps.'],
  ['asbits', 'Reinterpret a float and an integer of the same width without changing the bits.'],
  ['within', 'Truncate a float toward zero and saturate to i32, u32, i64 or u64. NaN gives zero.'],
]);

// Reserved words of removed forms, which the parser points at with what to
// write instead: never offered
export const REMOVED: ReadonlySet<string> = new Set(['match', 'set']);

// Builtin function signatures for hover display
// Polymorphic builtins show representative types
export const BUILTIN_SIGNATURES: Record<string, string> = {
  // Comptime
  sizeof: 'sizeof(T) -> u32',
  view: 'view(T, p: []U) -> []T',
  // Memory operations
  // Float math (f32/f64)
  sqrt: 'builtin sqrt(x: f64) -> f64',
  abs: 'builtin abs(x: f64) -> f64',
  ceil: 'builtin ceil(x: f64) -> f64',
  floor: 'builtin floor(x: f64) -> f64',
  trunc: 'builtin trunc(x: f64) -> f64',
  nearest: 'builtin nearest(x: f64) -> f64',
  copysign: 'builtin copysign(x: f64, y: f64) -> f64',
  // Min/max (all numeric types)
  min: 'builtin min(a: T, b: T) -> T',
  max: 'builtin max(a: T, b: T) -> T',
  // Integer bit operations
  clz: 'builtin clz(x: i32) -> u8',
  ctz: 'builtin ctz(x: i32) -> u8',
  popcnt: 'builtin popcnt(x: i32) -> u8',
  mul_hi: 'builtin mul_hi(a: u64, b: u64) -> u64',
  // Pointers
  cstr_len: 'builtin cstr_len(z: *[!]T) -> u32',
  cstr: 'builtin cstr(z: *[!]T) -> []T',
};

// What each builtin does, below its signature in a hover
export const BUILTIN_DOCS: Record<string, string> = {
  sizeof: 'Returns the byte size of a type at compile time.',
  view: 'The memory a pointer or slice reaches seen as elements of T, a type of numbers, keeping its extent.',
  cstr_len: 'The length of a terminated array: the elements before its first zero, found by a scan.',
  cstr: 'The slice of a terminated array: its address and the length a scan finds.',
  sqrt: 'Square root (f32/f64).',
  abs: 'Absolute value (floats and signed integers).',
  ceil: 'Round up to nearest integer (f32/f64).',
  floor: 'Round down to nearest integer (f32/f64).',
  trunc: 'Truncate toward zero (f32/f64).',
  nearest: 'Round to nearest even (f32/f64).',
  min: 'Minimum of two values (all numeric types).',
  max: 'Maximum of two values (all numeric types).',
  copysign: 'Copy sign of y to x (f32/f64).',
  clz: 'Count leading zeros, in 32 or 64 bits (an integer of up to 64 bits; u8/i16 are counted in 32).',
  ctz: 'Count trailing zeros, in 32 or 64 bits (an integer of up to 64 bits; u8/i16 are counted in 32).',
  popcnt: 'Population count - number of 1 bits, in 32 or 64 bits (an integer of up to 64 bits; i8/i16 sign-extended).',
  mul_hi: 'High 64 bits of the 128-bit product of two u64.',
};

// What each primitive type is
export const TYPE_DOCS: Record<string, string> = {
  i8: '8-bit signed integer',
  u8: '8-bit unsigned integer',
  i16: '16-bit signed integer',
  u16: '16-bit unsigned integer',
  i32: '32-bit signed integer',
  u32: '32-bit unsigned integer',
  i64: '64-bit signed integer',
  u64: '64-bit unsigned integer',
  u128: '128-bit unsigned integer (SIMD v128)',
  u256: '256-bit unsigned integer (2x SIMD v128)',
  u512: '512-bit unsigned integer (4x SIMD v128)',
  f32: '32-bit floating point',
  f64: '64-bit floating point',
};
