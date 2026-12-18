---
image: /site/share.png
---
# Encantis and wasm

<!-- spec:begin compile -->

Encantis is designed from WebAssembly up. Each type is a few wasm values, each operator is one instruction or a short fixed sequence, and each statement is a structured block. This page maps one to the other, both ways. If you know wasm, it shows what each construct costs. If you don't, it's a tour of wasm through a language that writes it for you.

Each example is a module, followed by the WebAssembly text (WAT) that `encantis compile` prints for it: unoptimized, trimmed to the functions that matter, and re-indented. The spec tests (`bun test spec`) compile every example and check that its WAT is what the compiler writes, so the page stays true. A release build (`encantis wasm --release`) optimizes further. Names that start with `$__` are the compiler's own locals, numbered by where they are in the source.

## Two ways in

- **I know WAT: how do I write this instruction?** Go to [From wasm to Encantis](#from-wasm-to-encantis), every wasm 2.0 instruction family with its Encantis spelling, or "not reachable".
- **I know Encantis: what does this generate?** Start at [From Encantis to wasm](#from-encantis-to-wasm), the map by construct, then read the sections after it for the examples.

The [reference](../docs/encantis.md) has every rule: [9.3 WASM Type Mapping](../docs/encantis.md#93-wasm-type-mapping), [9.7 Traps](../docs/encantis.md#97-traps), [10. Builtin Functions](../docs/encantis.md#10-builtin-functions) and [11. WebAssembly Reference](../docs/encantis.md#11-webassembly-reference).

## Wasm in two minutes

A wasm module has functions, globals, one linear memory (bytes at 32-bit addresses, in pages of 64 KiB), data segments that fill that memory when the module starts, and imports and exports that connect it to the host.

Wasm has four number types: `i32`, `i64`, `f32` and `f64`. An `i32` is just 32 bits. Whether they're signed is up to the instruction: `i32.div_s` divides them as signed numbers, `i32.div_u` as unsigned ones. Instructions take their operands from a stack, and WAT's folded form writes them nested, operands inside: `(i32.add (local.get $a) (i32.const 1))`. Control flow is structured: `block`, `loop` and `if`, with `br` to leave a block or restart a loop. There's no `goto`.

Encantis puts signedness, width and meaning in the type, and picks the instruction from it.

## From Encantis to wasm

Most constructs are one instruction. The rest fall into three kinds, marked in the table:

- **free**: nothing beyond what the same thing written the low-level way needs. A struct's fields are the locals you'd declare, a method call is the call, and a view of a pointer is the address.
- **several**: one construct is a short fixed sequence of instructions.
- **check**: it adds a test at run time, which gives none or traps when it fails.

| Encantis | wasm | Cost |
|---|---|---|
| a struct, tuple or `[N]T` in a variable, `p.x` of one | one local per field, `local.get` | free |
| widening an integer of up to 32 bits to another | nothing | free |
| `x as T`: a sign change at 32 or 64 bits (`i32` ↔ `u32`), a pointer ↔ `u32`, a `bool` → integer | nothing | free |
| a range of `data` with constant bounds, `digits[0..5]` | two constants | free |
| `def`, `sizeof(T)` | a constant | free |
| a type view of a pointer, `p.u32` on a `*[8]u8` | nothing: the same address | free |
| `s[..]`, and `p[..n]` of a `*[N]T` with `n` proven | the address and the length as they are | free |
| `x.f(a)` | `call $f`, as `f(x, a)` | free |
| a generic, a comptime function parameter | one function per instance, a direct `call` | free |
| a call of an `inline func` | its body: each argument set into a local, no `call`; a `block` only where a `return` before its last statement leaves it. Its bytes are at every call | free |
| a proven index: a constant, or a `u32#N` into a `*[N]T` | a plain load | free |
| `+` `-` `*` `/` `<<` `==` `<` ... on 32 or 64 bits or floats | one instruction | one |
| widening to 64 bits (a `bool` too, `b as u64`), `f32` → `f64` | `i64.extend_i32_s`/`_u`, `f64.promote_f32` | one |
| a type view of a slice, `s.u32`, `view(u8, s)` | the same address, and the length divided or multiplied (nothing for elements of the same size, `s.i32` on a `[]u32`; four instructions for sizes that don't divide, `[][3]u8` as `[]u32`) | one |
| `p.x` through a pointer | a load with `offset=` | one |
| a narrow value loaded into, stored from, or converted within a 64-bit register: `p.a` as a `u64`, `p.a = v to u8`, `v to i8` as an `i64` | `i64.load8_u`, `i64.store8`, `i64.extend8_s`, `i64.and` ... | one |
| `x to T`: wrap, convert or demote | `i32.wrap_i64`, `f64.convert_i32_s`, `f32.demote_f64` ..., or nothing | one |
| `x asbits T`, `x within T` | `iNN.reinterpret_fNN` ..., `iNN.trunc_sat_fNN_s` ... | one |
| `sqrt` `floor` `clz` `popcnt` ..., float `min` `max` `abs` | one instruction, and for `clz`, `ctz` or `popcnt` of a 64-bit value an `i32.wrap_i64` of the count | one |
| arithmetic on `u8` `i8` `u16` `i16`, and `as` to one (`a as u8` from an `i8`) | the instruction, then `i32.and` or `i32.extend8_s` where read | several |
| `to` a narrow integer kept in an `i32`, from 64 bits or a float: `big to u8` as a `u8` | the wrap or the truncation, then the mask where read | several |
| integer `min` `max`, `abs` of a signed integer | a `select` on a comparison (`abs` of an unsigned one is nothing) | several |
| `&&` `\|\|`, an `if` that gives a value | `(if (result ...))` | several |
| `u128` `u256` `u512` arithmetic | a call of a `$__w…` helper the compiler adds | several |
| an enum value, `if let` on a variant | a tag and its slots; a tag comparison | several |
| a range of a `*[N]T` from a start known only at run time, `p[a..8]` | the address, with a `select` that keeps an empty one from being 0, and the length | several |
| a fill or copy of a fixed array in memory, `bytes[..] = 7` | `memory.fill` where every byte of the value is the same (`7:u8`, `0xffffffff:u32`), else a store loop; one store per element of an array held in registers | several |
| `for x in s` | a loop that walks a pointer and counts down | several |
| `s[i] ?? v`, `if let x = s[i]`, `&s[i]` | an `i32.lt_u` against the length and an `if` | check |
| a range of a slice, `s[a..b] ?? t` | a `?[]T`: `a <= b` and `b <= len`, and an `if` | check |
| an `if let` chain with no `else` that names every variant | `(else (unreachable))` at its end | check |
| `d[..] = s`, `d[a..b] = v`, where a length or a bound is known only at run time | a bounds check, then `memory.copy`, `memory.fill` or the loop | check |
| integer `/` and `%` | `div`/`rem`, which trap on 0 (and a 32- or 64-bit signed `/` of the most negative value by -1) | check |
| `f to i32`, a float to an integer | `i32.trunc_f64_s`, which traps on NaN or out of range | check |
| `assert c` | `(if (i32.eqz c) (then (unreachable)))` | check |
| an export that takes a pointer or slice | an `%entry` function that checks it once: see [The module](#the-module) for what each kind gets | check |
| an import that returns a pointer or slice | a function around the import that checks its result the same way | check |
| built with `--check-host`, an export or import whose parameters or results have a `u8`, `bool`, `T#N`, enum or other narrow value | the same `%entry` or function around the import, checking that each value is of its type | check |

### What disappears

A struct in a variable has no memory and no pointer: its fields are locals, and passing it passes them. A method call is a plain call, a generic is a function written for each type it's used with, and a function given at compile time is called directly. A call of an `inline func` is its body, as if copied in by hand. A `def` is its value, put where its name is. A widening between integers of up to 32 bits is nothing, because each of them already sits in an `i32` as the number it is. A view of a pointer as other types, `p.u32`, is the same address. `s[..]` is the slice as it is. A ranged index (`u32#4`) is proven in range, so the check it would need is gone. Each of these has its own example below.

### What takes several instructions

wasm has no 8-bit add, no 128-bit numbers and no tagged unions, so Encantis writes them out. A `u8` sum is an `i32.add` and an `i32.and`, but only once for a whole expression. A `u128` is two `i64`s, added with a carry. An enum is a tag and slots, and matching a variant compares the tag. A range of a `*[N]T` whose bounds are proven computes an address and a length, and a `select` keeps the address of an empty range from being 0, which would read as none. A `for` over a slice walks a pointer. None of these allocates or calls anything you didn't write, apart from the wide-integer helpers.

### What adds a check

A check is in the source as something you can see. An index or a range the compiler can't prove gives an optional (`s[i] ?? 0`, `s[a..b] ?? s`, `if let`), so the test is where you wrote `??`. A range copy or fill checks its bounds before it writes. Integer division and a float-to-integer `to` trap on bad input, because wasm's instructions do. An `if let` chain that names every variant and has no `else` ends in `unreachable`, for a tag no variant has. Pointers and slices from the host are checked once, where they come in: an export's parameters, and an import's result. What is checked depends on the kind ([The module](#the-module)). Other values from the host are trusted, unless the module is built with `--check-host`.

## Types are wasm values

| Encantis | wasm |
|---|---|
| `u8` `u16` `u32` `i8` `i16` `i32` | `i32` |
| `bool` | `i32`, 0 or 1 |
| `u64` `i64` | `i64` |
| `u128` `u256` `u512` | 2, 4 or 8 `i64`s, least significant first |
| `f32` `f64` | `f32` `f64` |
| `u32#N` (a ranged integer) | its base type |
| `*T` `*[N]T` `*[!]T` `[*]T` | `i32`, the address |
| `[]T` | `i32 i32`, the address then the length |
| `?*T` | `i32`, 0 for none |
| `?[]T` | `i32 i32`, address 0 for none |
| a struct, tuple or `[N]T` held by value | its fields or elements, in order |
| an enum | an `i32` tag, then its slots |
| `()` | nothing |

A value of several wasm values takes that many parameters, results, locals or globals. There are no hidden pointers: a struct parameter is its fields.

### Numbers

```ents
export func scalars(a: u8, b: i16, c: u32, d: bool, e: u64, x: f32, y: f64) -> i64 => b
```

```wat
(func $scalars (param $a i32) (param $b i32) (param $c i32) (param $d i32) (param $e i64) (param $x f32) (param $y f64) (result i64)
  (i64.extend_i32_s (local.get $b)))
```

Every integer up to 32 bits is an `i32`, kept as the number it is: a `u8` zero-extended, an `i16` sign-extended. So widening `b` to `i64` is one `i64.extend_i32_s`, and widening it to `i32` would be nothing.

A `u128` is two `i64`s. wasm has no 128-bit arithmetic, so `+` calls a function the compiler adds to the module once, `$__w2_add`, which adds the halves with a carry ([11.5](../docs/encantis.md#115-functions-the-compiler-adds)):

```ents
export func add(a: u128, b: u128) -> u128 => a + b
```

```wat
(func $add (param $a_0 i64) (param $a_1 i64) (param $b_0 i64) (param $b_1 i64) (result i64 i64)
  (call $__w2_add (local.get $a_0) (local.get $a_1) (local.get $b_0) (local.get $b_1)))
```

### Pointers and slices

A pointer of any kind is an `i32` holding an address. A slice is two: where it starts and how many elements it has. An optional pointer uses address 0 for none, so it costs nothing extra.

```ents
func refs(p: *u32, q: *mut [4]u8, m: [*]u16, s: []u8, o: ?*u32, os: ?[]u8) -> u32 => s.len
```

```wat
(func $refs (param $p i32) (param $q i32) (param $m i32) (param $s_ptr i32) (param $s_len i32) (param $o i32) (param $os_ptr i32) (param $os_len i32) (result i32)
  (local.get $s_len))
```

`s.len` is a `local.get`: nothing is loaded from memory.

### Structs, tuples and fixed arrays

A struct, a tuple or a `[N]T` held in a variable lives in registers, one wasm local per field. Passing one passes its fields, and returning one returns them all, as wasm's multi-value results ([9.2](../docs/encantis.md#92-by-value-vs-by-reference-passing)).

```ents
type Point = (x: f32, y: f32)

export func scale(p: Point, k: f32) -> Point => Point(p.x * k, p.y * k)
export func divmod(a: u32, b: u32) -> (u32, u32) => (a / b, a % b)
export func sum3(v: [3]u32) -> u32 => v[0] + v[1] + v[2]
```

```wat
(func $scale (param $p_x f32) (param $p_y f32) (param $k f32) (result f32 f32)
  (f32.mul (local.get $p_x) (local.get $k))
  (f32.mul (local.get $p_y) (local.get $k)))
(func $divmod (param $a i32) (param $b i32) (result i32 i32)
  (i32.div_u (local.get $a) (local.get $b))
  (i32.rem_u (local.get $a) (local.get $b)))
(func $sum3 (param $v_0 i32) (param $v_1 i32) (param $v_2 i32) (result i32)
  (i32.add (i32.add (local.get $v_0) (local.get $v_1)) (local.get $v_2)))
```

`p.x` is `$p_x`. To the host, `scale` is a function of three `f32`s that returns two.

### Enums

An enum is an `i32` tag, then as many slots as its largest variant needs. Here `Dot` is tag 0, `Circle` 1 and `Rect` 2, and both payloads are `f32`s, so the slots are `f32`s ([Stack Representation](../docs/encantis.md#stack-representation)). A variant fills the slots it doesn't use with 0.

```ents
enum Shape { Dot, Circle(r: f32), Rect(w: f32, h: f32) }

export func circle(r: f32) -> Shape => Circle(r)
export func area(s: Shape) -> f32 => if let Circle(r) = s { r * r * 3.14159 } elif let Rect(w, h) = s { w * h } else { 0.0 }
```

```wat
(func $circle (param $r f32) (result i32 f32 f32)
  (i32.const 1) (local.get $r) (f32.const 0))
(func $area (param $s_tag i32) (param $s_0 f32) (param $s_1 f32) (result f32)
  (local $r f32)
  (local $w f32)
  (local $h f32)
  (if (result f32) (i32.eq (local.get $s_tag) (i32.const 1))
    (then (local.set $r (local.get $s_0))
          (f32.mul (f32.mul (local.get $r) (local.get $r)) (f32.const 3.141590118408203)))
    (else (if (result f32) (i32.eq (local.get $s_tag) (i32.const 2))
      (then (local.set $w (local.get $s_0)) (local.set $h (local.get $s_1))
            (f32.mul (local.get $w) (local.get $h)))
      (else (f32.const 0))))))
```

Where variants' payloads differ in type, a slot is an `i64` or an `i32` that holds them bit for bit, through `reinterpret` and `extend`.

### Ranged integers

A `u32#4` is a `u32` below 4. The range exists only in the checker: the value is a plain `i32`, and indexing a `*[4]T` with it needs no bounds check ([Ranged Integers](../docs/encantis.md#ranged-integers)).

```ents
data squares = [0:u32, 1, 4, 9]

export func square(i: u32#4) -> u32 => squares[i]
```

```wat
(func $square (param $i i32) (result i32)
  (i32.load (i32.add (i32.const 8) (i32.mul (local.get $i) (i32.const 4)))))
```

`squares` is the constant address 8, where the compiler placed the data.

## Operators pick the instruction

The type of the operands decides the instruction. Signed and unsigned integers share wasm's integer types, so the operators that care about sign have two forms:

| Operator | signed `i32` (`i64`) | unsigned `u32` (`u64`) | `f32` (`f64`) |
|---|---|---|---|
| `+` `-` `*` | `i32.add` `i32.sub` `i32.mul` | the same | `f32.add` `f32.sub` `f32.mul` |
| `/` | `i32.div_s` | `i32.div_u` | `f32.div` |
| `%` | `i32.rem_s` | `i32.rem_u` | none |
| `&` `\|` `^` | `i32.and` `i32.or` `i32.xor` | the same | none |
| `<<` | `i32.shl` | `i32.shl` | none |
| `>>` | `i32.shr_s` | `i32.shr_u` | none |
| `<<<` `>>>` | `i32.rotl` `i32.rotr` | the same | none |
| `==` `!=` | `i32.eq` `i32.ne` | the same | `f32.eq` `f32.ne` |
| `<` `<=` `>` `>=` | `i32.lt_s` `i32.le_s` `i32.gt_s` `i32.ge_s` | `i32.lt_u` `i32.le_u` `i32.gt_u` `i32.ge_u` | `f32.lt` `f32.le` `f32.gt` `f32.ge` |
| `-x` | `(i32.sub (i32.const 0) x)` | the same | `f32.neg` |
| `~x` | `(i32.xor x (i32.const -1))` | the same | none |
| `!b` on a `bool` | `i32.eqz` | | |

```ents
export func unsigned(a: u32, b: u32) -> (u32, u32, u32, bool) => (a / b, a % b, a >> b, a < b)
export func signed(a: i32, b: i32) -> (i32, i32, i32, bool) => (a / b, a % b, a >> b, a < b)
export func bits(a: u64, b: u64) -> (u64, u64, u64, u64) => (a & b, a ^ ~b, a <<< b, -a)
export func floats(a: f64, b: f64) -> (f64, f64, bool) => (a / b, -a, a <= b)
export func logic(a: bool, b: bool) -> (bool, bool, bool) => (!a, a & b, a != b)
```

```wat
(func $unsigned (param $a i32) (param $b i32) (result i32 i32 i32 i32)
  (i32.div_u (local.get $a) (local.get $b))
  (i32.rem_u (local.get $a) (local.get $b))
  (i32.shr_u (local.get $a) (local.get $b))
  (i32.lt_u (local.get $a) (local.get $b)))
(func $signed (param $a i32) (param $b i32) (result i32 i32 i32 i32)
  (i32.div_s (local.get $a) (local.get $b))
  (i32.rem_s (local.get $a) (local.get $b))
  (i32.shr_s (local.get $a) (local.get $b))
  (i32.lt_s (local.get $a) (local.get $b)))
(func $bits (param $a i64) (param $b i64) (result i64 i64 i64 i64)
  (i64.and (local.get $a) (local.get $b))
  (i64.xor (local.get $a) (i64.xor (local.get $b) (i64.const -1)))
  (i64.rotl (local.get $a) (local.get $b))
  (i64.sub (i64.const 0) (local.get $a)))
(func $floats (param $a f64) (param $b f64) (result f64 f64 i32)
  (f64.div (local.get $a) (local.get $b))
  (f64.neg (local.get $a))
  (f64.le (local.get $a) (local.get $b)))
(func $logic (param $a i32) (param $b i32) (result i32 i32 i32)
  (i32.eqz (local.get $a))
  (i32.and (local.get $a) (local.get $b))
  (i32.ne (local.get $a) (local.get $b)))
```

Integer arithmetic wraps, as wasm's does. Integer `/` and `%` by zero trap, and so does the signed `/` of the most negative value by -1 at 32 and 64 bits ([9.7](../docs/encantis.md#97-traps)). An `i8` or `i16` divides in its `i32`, where `-128 / -1` is 128, which normalizes back to -128: it wraps and doesn't trap (`(i32.extend8_s (i32.div_s a b))`). Floats follow IEEE 754.

### Narrow integers are normalized where they're read

A `u8` lives in an `i32`, so `a + b` on two `u8`s can carry into bit 8. wasm has no 8-bit add, and masking after every operation would waste instructions. So Encantis lets the high bits go stale inside an expression and cleans them up once, where the value is read: kept in a variable, returned, compared, divided, shifted right, widened or passed. A `u8` or `u16` is cleaned with `i32.and`, an `i8` or `i16` with `i32.extend8_s` or `i32.extend16_s`. `+`, `-`, `*`, `&`, `|`, `^` and `<<` don't need it, since their low bits depend only on their operands' low bits ([9.3](../docs/encantis.md#93-wasm-type-mapping)).

```ents
export func sum(a: u8, b: u8, c: u8) -> u8 => a + b + c
export func mix(a: i8, b: i8, c: i8) -> i8 => a * b - c
export func below(a: u8, b: u8, c: u8) -> bool => a + b < c
```

```wat
(func $sum (param $a i32) (param $b i32) (param $c i32) (result i32)
  (i32.and (i32.add (i32.add (local.get $a) (local.get $b)) (local.get $c)) (i32.const 255)))
(func $mix (param $a i32) (param $b i32) (param $c i32) (result i32)
  (i32.extend8_s (i32.sub (i32.mul (local.get $a) (local.get $b)) (local.get $c))))
(func $below (param $a i32) (param $b i32) (param $c i32) (result i32)
  (i32.lt_u (i32.and (i32.add (local.get $a) (local.get $b)) (i32.const 255)) (local.get $c)))
```

One mask for two additions. In `below` the sum is masked before the comparison reads it, so `200 + 100 < 50` is true, as it is for bytes.

## Conversions

Encantis has four conversion keywords, all reserved, and each names a family of wasm instructions ([Explicit Casts](../docs/encantis.md#explicit-casts), [11.2](../docs/encantis.md#112-explicit-cast-instructions)):

| Form | wasm | What it does |
|---|---|---|
| implicit, or `x as T` | nothing, `i64.extend_i32_s`/`_u`, `f64.promote_f32`; or `i32.and`/`i32.extend8_s` where a narrow view is read | free: a conversion that loses nothing, or a view of the same register (`i32` ↔ `u32`, `u32` → `u8`, a pointer ↔ `u32`, `bool` → an integer) |
| `x to T` | whatever the pair needs: `i32.wrap_i64`, `fNN.convert_iNN_s`/`_u`, `iNN.trunc_fNN_s`/`_u`, `f32.demote_f64`, or nothing | the value conversion: it may drop high bits, round, or trap |
| `x asbits T` | `iNN.reinterpret_fNN`, `fNN.reinterpret_iNN` | the same bits as the other kind of number of the same width |
| `x within T` | `iNN.trunc_sat_fNN_s`/`_u` | a float to a 32- or 64-bit integer, toward zero, saturating at the limits, NaN to 0 |

### Implicit and `as`: free

A widening that loses nothing is implicit: nothing between integers that both fit in 32 bits, `i64.extend_i32_s` or `_u` to 64 bits, `f64.promote_f32` from `f32`. `as` promises the same, or a view of the same register. A view to a narrow type is normalized where it's read, as any narrow value is. Writing `as` can also steer an operation: `a as u64 * b` multiplies in 64 bits.

```ents
export func widen(a: u8, b: u32, c: i32, d: f32) -> (u32, u64, i64, f64) => (a, b, c, d)
export func views(a: i32, b: u32, c: i8, ok: bool) -> (u32, u8, u8, u32) => (a as u32, b as u8, c as u8, ok as u32)
export func product(a: u32, b: u32) -> u64 => a as u64 * b
```

```wat
(func $widen (param $a i32) (param $b i32) (param $c i32) (param $d f32) (result i32 i64 i64 f64)
  (local.get $a)
  (i64.extend_i32_u (local.get $b))
  (i64.extend_i32_s (local.get $c))
  (f64.promote_f32 (local.get $d)))
(func $views (param $a i32) (param $b i32) (param $c i32) (param $ok i32) (result i32 i32 i32 i32)
  (local.get $a)
  (i32.and (local.get $b) (i32.const 255))
  (i32.and (local.get $c) (i32.const 255))
  (local.get $ok))
(func $product (param $a i32) (param $b i32) (result i64)
  (i64.mul (i64.extend_i32_u (local.get $a)) (i64.extend_i32_u (local.get $b))))
```

`as` never changes what kind of number a value is. Within one register it is a view: `x as u8` keeps the low 8 bits, so 256 becomes 0. Across registers, from 64 bits to 32, it takes only a ranged value that fits: `u64#16` with `as u32` is an `i32.wrap_i64`, which drops only bits that are 0. Where `as` would drop bits across registers or change the kind, the error names the word: `x as f64` on an `i32` is `changes the kind of number: write x to f64`, and `x as u32` on a `u64` is `drops its high 32 bits: write x to u32`.

### `to`: the value conversion

`to` wraps, converts, truncates or demotes, as the type pair needs. A float to an integer truncates toward zero and traps on NaN or a value out of range ([9.7](../docs/encantis.md#97-traps)). To a narrow integer it is the 32-bit instruction, then the narrow view.

```ents
export func wrap(big: u64) -> (u32, u8) => (big to u32, big to u8)
export func convert(n: i32, m: u64) -> (f64, f32) => (n to f64, m to f32)
export func truncate(f: f64, g: f32) -> (i32, u64, u8) => (f to i32, g to u64, f to u8)
export func demote(d: f64) -> f32 => d to f32
```

```wat
(func $wrap (param $big i64) (result i32 i32)
  (i32.wrap_i64 (local.get $big))
  (i32.and (i32.wrap_i64 (local.get $big)) (i32.const 255)))
(func $convert (param $n i32) (param $m i64) (result f64 f32)
  (f64.convert_i32_s (local.get $n))
  (f32.convert_i64_u (local.get $m)))
(func $truncate (param $f f64) (param $g f32) (result i32 i64 i32)
  (i32.trunc_f64_s (local.get $f))
  (i64.trunc_f32_u (local.get $g))
  (i32.and (i32.trunc_f64_u (local.get $f)) (i32.const 255)))
(func $demote (param $d f64) (result f32)
  (f32.demote_f64 (local.get $d)))
```

`to` means "may cost an instruction", not "must". Where the pair needs nothing, or only what `as` would do, `to` does that, so a generic stays valid across its class: here the `u32` instance wraps and the `u64` instance is nothing.

```ents
func narrow(comptime T: int, x: u64) -> T => x to T

export func to32(x: u64) -> u32 => narrow(u32, x)
export func to64(x: u64) -> u64 => narrow(u64, x)
```

```wat
(func $narrow<u32> (param $x i64) (result i32)
  (i32.wrap_i64 (local.get $x)))
(func $narrow<u64> (param $x i64) (result i64)
  (local.get $x))
```

### `asbits` and `within`

`asbits` reads a float's bits as an integer of the same width, or back: one `reinterpret`. `within` truncates a float to a 32- or 64-bit integer and saturates instead of trapping: one `trunc_sat`. wasm has no saturating conversion to 8 or 16 bits, so `x within u8` is an error. Saturate to 32 bits, then clamp with `min`, and the `as` after it is a free view:

```ents
export func bits(f: f64, u: u32) -> (u64, f32) => (f asbits u64, u asbits f32)
export func saturate(f: f64, g: f32) -> (i32, u64) => (f within i32, g within u64)
export func byte(x: f64) -> u8 => min(x within u32, 255) as u8

test "within saturates" {
  assert byte(300.0) == 255
  assert byte(-5.0) == 0
  assert saturate(1.0e30, -1.0:f32).0 == 2147483647
}
```

```wat
(func $bits (param $f f64) (param $u i32) (result i64 f32)
  (i64.reinterpret_f64 (local.get $f))
  (f32.reinterpret_i32 (local.get $u)))
(func $saturate (param $f f64) (param $g f32) (result i32 i64)
  (i32.trunc_sat_f64_s (local.get $f))
  (i64.trunc_sat_f32_u (local.get $g)))
(func $byte (param $x f64) (result i32)
  (local $__min_0_196 i32)
  (i32.and
    (select (local.tee $__min_0_196 (i32.trunc_sat_f64_u (local.get $x)))
            (i32.const 255)
            (i32.lt_u (local.get $__min_0_196) (i32.const 255)))
    (i32.const 255)))
```

The result of `byte` is masked once more where it's returned, as any narrow value is, though the `select` already keeps it below 256.

## Control flow

wasm's control flow is structured, and so is Encantis's, so each statement is one block or `if` ([11.3](../docs/encantis.md#113-control-flow-instructions)).

| Encantis | wasm |
|---|---|
| `if c { } elif d { } else { }` | `(if c (then ...) (else (if d ...)))` |
| `if` as a value | `(if (result T) ...)`, with several results for a struct |
| `while c { }` | `(block $break (loop $continue (br_if $break (i32.eqz c)) ... (br $continue)))` |
| `loop { }` | `(block $break (loop $continue ... (br $continue)))` |
| `for i in n { }` | a guard, then a `loop` that steps `$i` and tests it at the bottom |
| `for x in s { }`, `s` a slice | a `loop` that walks a pointer and counts down the elements left |
| `do name { }`, `do { }` | `(block $name ...)`, `(block $do ...)` |
| `loop name { }` | `(block $name.break (loop $name ... (br $name)))` |
| `break`, `break when c` | `br $break`, `br_if $break c` (`$do` in a `do`) |
| `break name`, `break name when c` | `br $name`, `br_if $name c` (`$name.break` for a `loop`), from any depth |
| `continue`, `continue when c` | `br $continue`, `br_if $continue c` |
| `continue name`, `continue name when c` | `br $name`, `br_if $name c` |
| `return x`, `return x when c` | `return`, `(if c (then x (return)))` |
| `a && b`, `a \|\| b` | `(if (result i32) a (then b) (else (i32.const 0)))`, `(if (result i32) a (then (i32.const 1)) (else b))` |
| `if let x = s[i]`, `??` | an `if` on the check |
| `assert c` | `(if (i32.eqz c) (then (unreachable)))` |

An `if` chain is never a `br_table`, and an `if` as a value is never a `select`: the branch not taken doesn't run. (`--release` may turn one whose branches are plain values into a `select`.)

```ents
export func sign(x: i32) -> i32 => if x < 0 { -1 } elif x > 0 { 1 } else { 0 }

export func at_least(x: u32, lo: u32) -> u32 {
  if x < lo { x = lo }
  return x
}

export func both(a: bool, b: bool) -> bool => a && b
export func either(a: bool, b: bool) -> bool => a || b
```

```wat
(func $sign (param $x i32) (result i32)
  (if (result i32) (i32.lt_s (local.get $x) (i32.const 0))
    (then (i32.const -1))
    (else (if (result i32) (i32.gt_s (local.get $x) (i32.const 0))
      (then (i32.const 1))
      (else (i32.const 0))))))
(func $at_least (param $x i32) (param $lo i32) (result i32)
  (if (i32.lt_u (local.get $x) (local.get $lo))
    (then (local.set $x (local.get $lo))))
  (local.get $x) (return)
  (unreachable))
(func $both (param $a i32) (param $b i32) (result i32)
  (if (result i32) (local.get $a) (then (local.get $b)) (else (i32.const 0))))
(func $either (param $a i32) (param $b i32) (result i32)
  (if (result i32) (local.get $a) (then (i32.const 1)) (else (local.get $b))))
```

An `if let` chain that names every variant of an enum needs no `else`. wasm still needs one for an `if` with a result, and it's an `unreachable`, for a tag no variant has ([Variant Patterns](../docs/encantis.md#variant-patterns)):

```ents
enum Dir { Left, Right }

export func step(d: Dir) -> i32 => if let Left = d { -1 } elif let Right = d { 1 }
```

```wat
(func $step (param $d i32) (result i32)
  (if (result i32) (i32.eq (local.get $d) (i32.const 0))
    (then (i32.const -1))
    (else (if (result i32) (i32.eq (local.get $d) (i32.const 1))
      (then (i32.const 1))
      (else (unreachable))))))
```

A function body that ends in `return` is followed by an `unreachable` that never runs. A release build removes it.

### Loops

```ents
export func triangle(n: u32) -> u32 {
  let total: u32 = 0
  for i in n { total += i }
  return total
}

export func collatz(n: u32) -> u32 {
  let steps: u32 = 0
  while n != 1 {
    n = if n % 2 == 0 { n / 2 } else { 3 * n + 1 }
    steps += 1
  }
  return steps
}
```

```wat
(func $triangle (param $n i32) (result i32)
  (local $total i32)
  (local $i i32)
  (local.set $total (i32.const 0))
  (local.set $i (i32.const 0))
  (if $break (local.get $n)           ;; no pass at all for 0
    (then
      (loop $__next
        (block $continue
          (local.set $total (i32.add (local.get $total) (local.get $i))))
        (br_if $__next (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (local.get $n))))))
  (local.get $total) (return)
  (unreachable))
(func $collatz (param $n i32) (result i32)
  (local $steps i32)
  (local.set $steps (i32.const 0))
  (block $break
    (loop $continue
      (br_if $break (i32.eqz (i32.ne (local.get $n) (i32.const 1))))
      (local.set $n
        (if (result i32) (i32.eq (i32.rem_u (local.get $n) (i32.const 2)) (i32.const 0))
          (then (i32.div_u (local.get $n) (i32.const 2)))
          (else (i32.add (i32.mul (i32.const 3) (local.get $n)) (i32.const 1)))))
      (local.set $steps (i32.add (local.get $steps) (i32.const 1)))
      (br $continue)))
  (local.get $steps) (return)
  (unreachable))
```

A `for` over a slice walks a pointer along it. `continue when` and `break when` are each one `br_if`, and `return ... when` is an `if` around a `return`:

```ents
func total(s: []u16) -> u32 {
  let sum: u32 = 0
  for x in s {
    continue when x == 0
    break when x == 0xFFFF
    sum += x
  }
  return sum
}

func find(s: []u8, b: u8) -> u32 {
  for i, x in s { return i when x == b }
  return s.len
}

test "loops over slices" {
  assert total(&[1, 0, 2, 0xFFFF, 4]) == 3
  assert find("abc", 'c') == 2
}
```

```wat
(func $total (param $s_ptr i32) (param $s_len i32) (result i32)
  (local $sum i32)
  (local $x i32)
  (local $__for_ptr_51 i32)
  (local $__for_left_51 i32)
  (local.set $sum (i32.const 0))
  (local.get $s_ptr) (local.get $s_len)
  (local.set $__for_left_51)
  (local.set $__for_ptr_51)
  (block $break
    (loop $__next
      (br_if $break (i32.eqz (local.get $__for_left_51)))
      (local.set $x (i32.load16_u (local.get $__for_ptr_51)))
      (block $continue
        (br_if $continue (i32.eq (local.get $x) (i32.const 0)))
        (br_if $break (i32.eq (local.get $x) (i32.const 65535)))
        (local.set $sum (i32.add (local.get $sum) (local.get $x))))
      (local.set $__for_ptr_51 (i32.add (local.get $__for_ptr_51) (i32.const 2)))
      (local.set $__for_left_51 (i32.sub (local.get $__for_left_51) (i32.const 1)))
      (br $__next)))
  (local.get $sum) (return)
  (unreachable))
(func $find (param $s_ptr i32) (param $s_len i32) (param $b i32) (result i32)
  (local $x i32)
  (local $i i32)
  (local $__for_ptr_186 i32)
  (local $__for_left_186 i32)
  (local.set $i (i32.const 0))
  (local.get $s_ptr) (local.get $s_len)
  (local.set $__for_left_186)
  (local.set $__for_ptr_186)
  (block $break
    (loop $__next
      (br_if $break (i32.eqz (local.get $__for_left_186)))
      (local.set $x (i32.load8_u (local.get $__for_ptr_186)))
      (block $continue
        (if (i32.eq (local.get $x) (local.get $b)) (then (local.get $i) (return))))
      (local.set $__for_ptr_186 (i32.add (local.get $__for_ptr_186) (i32.const 1)))
      (local.set $__for_left_186 (i32.sub (local.get $__for_left_186) (i32.const 1)))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $__next)))
  (local.get $s_len) (return)
  (unreachable))
```

## Memory

Variables are wasm locals and have no address. Only what the program puts in memory is there: `data`, strings, and literals written with `&` or `mut` ([9.1](../docs/encantis.md#91-registers-and-memory)). Data is laid out from address 8 up when the program compiles, so its name is a constant address ([9.0](../docs/encantis.md#90-data-layout)).

```ents
import "env" "print" func print(text: []u8)

data counter = mut 0:u32

func greet() { print("Hi!") }

func bump() -> u32 {
  counter.* += 1
  return counter.*
}
```

```wat
(func $greet
  (call $print (i32.const 12) (i32.const 3)))
(func $bump (result i32)
  (i32.store (i32.const 8) (i32.add (i32.load (i32.const 8)) (i32.const 1)))
  (i32.load (i32.const 8)) (return)
  (unreachable))
(data (i32.const 12) "Hi!")
```

`counter` is the address 8, and the string literal `"Hi!"` is the slice (12, 3). The counter's four zero bytes take no room in the `.wasm` file: memory starts zeroed, so a data segment ends at its last byte that isn't zero, and an entry of zeros alone has none. Zeros between other bytes stay in the segment.

### Loads and stores

A load or store moves one wasm value, with the instruction for its type ([11.4](../docs/encantis.md#114-memory-access)):

| Type in memory | load | store |
|---|---|---|
| `i8` / `u8`, `bool` | `i32.load8_s` / `i32.load8_u` | `i32.store8` |
| `i16` / `u16` | `i32.load16_s` / `i32.load16_u` | `i32.store16` |
| `i32` `u32`, a pointer | `i32.load` | `i32.store` |
| `i64` `u64` | `i64.load` | `i64.store` |
| `f32` `f64` | `f32.load` `f64.load` | `f32.store` `f64.store` |
| `u8` `i8` `u16` `i16` `u32` `i32` read into or written from a 64-bit register | `i64.load8_u` `i64.load8_s` ... `i64.load32_s` | `i64.store8` `i64.store16` `i64.store32` |
| a slice, struct, array or wide integer | one per part, each at its offset | the same |

A field's offset is the instruction's `offset=` immediate, so `p.y` costs one instruction:

```ents
type Point = (x: f32, y: f32)

func y_of(p: *Point) -> f32 => p.y
func lift(p: *mut Point, dy: f32) { p.y += dy }
func nth_y(ps: *[4]Point, i: u32#4) -> f32 => ps[i].y
```

```wat
(func $y_of (param $p i32) (result f32)
  (f32.load offset=4 (local.get $p)))
(func $lift (param $p i32) (param $dy f32)
  (f32.store offset=4 (local.get $p) (f32.add (f32.load offset=4 (local.get $p)) (local.get $dy))))
(func $nth_y (param $ps i32) (param $i i32) (result f32)
  (f32.load offset=4 (i32.add (local.get $ps) (i32.mul (local.get $i) (i32.const 8)))))
```

### Narrow values and 64-bit registers

A narrow value loaded, stored or converted straight to or from a 64-bit register uses the 64-bit instruction ([11.1](../docs/encantis.md#111-widening-instructions-implicit)). So a byte read into a `u64` is one `i64.load8_u`, not a load and an extend, and `v to i8` kept in an `i64` is one `i64.extend8_s`. The exception is an unsigned `to u32` widened back to 64 bits: `i32.wrap_i64` and `i64.extend_i32_u` are two bytes, shorter than a mask with its constant. A narrow variable is already normalized in its `i32`, so widening one to 64 bits is just `i64.extend_i32_s` or `_u`. A ranged 64-bit value needs nothing: `x to u8` of a `u64#16`, kept in a `u64`, is `x` itself.

```ents
type Rec = (a: u8, b: i16, c: u32, d: i32)

func loads(p: *Rec) -> (u64, i64, u64, i64) => (p.a, p.b, p.c, p.d)
func stores(p: *mut Rec, v: u64) {
  p.a = v to u8
  p.b = v to i16
  p.c = v to u32
}
func signs(v: i64) -> (i64, i64, i64) => (v to i8, v to i16, v to i32)
func masks(v: u64) -> (u64, u64, u64) => (v to u8, v to u16, v to u32)
func param(b: i8) -> i64 => b
```

```wat
(func $loads (param $p i32) (result i64 i64 i64 i64)
  (i64.load8_u (local.get $p))
  (i64.load16_s offset=1 (local.get $p))
  (i64.load32_u offset=3 (local.get $p))
  (i64.load32_s offset=7 (local.get $p)))
(func $stores (param $p i32) (param $v i64)
  (i64.store8 (local.get $p) (local.get $v))
  (i64.store16 offset=1 (local.get $p) (local.get $v))
  (i64.store32 offset=3 (local.get $p) (local.get $v)))
(func $signs (param $v i64) (result i64 i64 i64)
  (i64.extend8_s (local.get $v))
  (i64.extend16_s (local.get $v))
  (i64.extend32_s (local.get $v)))
(func $masks (param $v i64) (result i64 i64 i64)
  (i64.and (local.get $v) (i64.const 255))
  (i64.and (local.get $v) (i64.const 65535))
  (i64.extend_i32_u (i32.wrap_i64 (local.get $v))))
(func $param (param $b i32) (result i64)
  (i64.extend_i32_s (local.get $b)))
```

### Indexes: proven or checked

An index the compiler can prove in range is a plain load: a constant into a `*[N]T`, or a ranged integer like the `u32#4` above. Any other index into a slice or an array pointer gives an optional, which `??` or `if let` resolves, and that check is an `i32.lt_u` against the length and an `if` ([4.7](../docs/encantis.md#47-bounds-checked-indexing)). A write needs a proven index, or the checked address `&s[i]`, which is 0 (none) when `i` is out of range.

```ents
func at(s: []u32, i: u32) -> u32 => s[i] ?? 0

func put(s: []mut u32, i: u32, v: u32) {
  if let p = &s[i] { p.* = v }
}
```

```wat
(func $at (param $s_ptr i32) (param $s_len i32) (param $i i32) (result i32)
  (local $__coal_idx_36 i32)
  (local $__coal_ptr_36 i32)
  (local $__coal_len_36 i32)
  (local.set $__coal_idx_36 (local.get $i))
  (local.get $s_ptr) (local.get $s_len)
  (local.set $__coal_len_36)
  (local.set $__coal_ptr_36)
  (if (result i32) (i32.lt_u (local.get $__coal_idx_36) (local.get $__coal_len_36))
    (then (i32.load (i32.add (local.get $__coal_ptr_36) (i32.mul (local.get $__coal_idx_36) (i32.const 4)))))
    (else (i32.const 0))))
(func $put (param $s_ptr i32) (param $s_len i32) (param $i i32) (param $v i32)
  (local $p i32)
  (local $__iflet_ptr_90 i32)
  (local $__addr_idx_101 i32)
  (local.set $__iflet_ptr_90
    (if (result i32) (i32.lt_u (local.tee $__addr_idx_101 (local.get $i)) (local.get $s_len))
      (then (i32.add (local.get $s_ptr) (i32.mul (local.get $__addr_idx_101) (i32.const 4))))
      (else (i32.const 0))))
  (if (local.get $__iflet_ptr_90)
    (then (local.set $p (local.get $__iflet_ptr_90))
          (i32.store (local.get $p) (local.get $v)))))
```

A many-pointer `[*]T` has no length, and its index checks nothing: it's the raw `i32.add` and load.

### Ranges

A range is a new slice: the address of its first element and its length ([4.8](../docs/encantis.md#48-slicerange-syntax)). Of `data` with constant bounds, both are constants. Of a `*[N]T` with bounds the compiler proves, it is computed, with no check. Of a slice, the bounds are checked, and the range is a `?[]T` that `??` resolves, but for `s[..]`, which is the slice itself:

```ents
data digits = "0123456789"

func low() -> []u8 => digits[0..5]
func tail(p: *[8]u8, a: u32#8) -> []u8 => p[a..8]
func middle(s: []u8, a: u32, b: u32) -> []u8 => s[a..b] ?? s
```

```wat
(func $low (result i32 i32)
  (i32.const 8) (i32.const 5))
(func $tail (param $p i32) (param $a i32) (result i32 i32)
  (select (i32.const -1)
          (i32.add (local.get $p) (local.get $a))
          (i32.and (i32.eqz (i32.add (local.get $p) (local.get $a)))
                   (i32.and (i32.eq (local.get $a) (i32.const 8)) (i32.ne (local.get $a) (i32.const 0)))))
  (i32.sub (i32.const 8) (local.get $a)))
(func $middle (param $s_ptr i32) (param $s_len i32) (param $a i32) (param $b i32) (result i32 i32)
  (local $__coal_ptr_76 i32)
  (local $__coal_len_76 i32)
  (if (result i32 i32)
      (i32.and (i32.le_u (local.get $a) (local.get $b)) (i32.le_u (local.get $b) (local.get $s_len)))
    (then
      (select (i32.const 8)
              (select (i32.const -1)
                      (i32.add (local.get $s_ptr) (local.get $a))
                      (i32.and (i32.eqz (i32.add (local.get $s_ptr) (local.get $a)))
                               (i32.and (i32.eq (local.get $a) (local.get $b)) (i32.ne (local.get $a) (i32.const 0)))))
              (i32.eqz (i32.or (select (i32.const -1)
                                       (i32.add (local.get $s_ptr) (local.get $a))
                                       (i32.and (i32.eqz (i32.add (local.get $s_ptr) (local.get $a)))
                                                (i32.and (i32.eq (local.get $a) (local.get $b)) (i32.ne (local.get $a) (i32.const 0)))))
                               (i32.sub (local.get $b) (local.get $a)))))
      (i32.sub (local.get $b) (local.get $a)))
    (else (i32.const 0) (i32.const 0)))
  (local.set $__coal_len_76)
  (local.set $__coal_ptr_76)
  (if (result i32 i32) (local.get $__coal_ptr_76)
    (then (local.get $__coal_ptr_76) (local.get $__coal_len_76))
    (else (local.get $s_ptr) (local.get $s_len))))
```

A range that starts where its pointer does needs nothing, even with a length known only at run time, as long as it's proven:

```ents
func whole(s: []u8) -> []u8 => s[..]
func first(p: *[4]u32, n: u32#5) -> []u32 => p[..n]
```

```wat
(func $whole (param $s_ptr i32) (param $s_len i32) (result i32 i32)
  (local.get $s_ptr) (local.get $s_len))
(func $first (param $p i32) (param $n i32) (result i32 i32)
  (local.get $p) (local.get $n))
```

In `tail` and `middle`, the `select`s are about address 0, which is none: an empty range that ends exactly at the top of memory would start at address 0 after wrapping, so it gets -1 instead, and a range of a slice that is present but empty at 0 gets 8. Most of the time neither fires, and a release build folds what it can.

### Copying and filling

There's no `memcpy`: a range assignment is one. Copying a range is `memory.copy`, and filling one with a value is `memory.fill` (for bytes, or zeros of any type) or a loop. The bounds are checked first, and a range that doesn't fit traps before anything is written ([Filling and Copying](../docs/encantis.md#filling-and-copying)).

```ents
func copy(dst: []mut u8, src: []u8) { dst[..] = src }
func clear(p: [*]mut u32, n: u32) { p[..n] = 0 }
```

```wat
(func $copy (param $dst_ptr i32) (param $dst_len i32) (param $src_ptr i32) (param $src_len i32)
  (local $__bulk_p_38 i32)
  (local $__bulk_n_38 i32)
  (local $__tmp_0 i32)
  (local $__tmp_1 i32)
  (local.set $__bulk_p_38 (local.get $dst_ptr))
  (local.set $__bulk_n_38 (local.get $dst_len))
  (local.set $__tmp_0 (local.get $src_ptr)) (local.set $__tmp_1 (local.get $src_len))
  (if (i32.eqz (i32.eq (local.get $__bulk_n_38) (local.get $__tmp_1))) (then (unreachable)))
  (memory.copy (local.get $__bulk_p_38) (local.get $__tmp_0) (local.get $__bulk_n_38)))
(func $clear (param $p i32) (param $n i32)
  (local $__bulk_p_90 i32)
  (local $__bulk_n_90 i32)
  (local.set $__bulk_p_90 (local.get $p))
  (local.set $__bulk_n_90 (local.get $n))
  (if (i32.eqz (i32.le_u (local.get $__bulk_n_90) (i32.const 1073741823))) (then (unreachable)))
  (memory.fill (local.get $__bulk_p_90) (i32.const 0) (i32.mul (local.get $__bulk_n_90) (i32.const 4))))
```

`copy` traps unless the two slices have the same length. `clear` counts `u32`s, so it fills `4 * n` bytes, and traps if that would pass 4 GiB.

Where the bounds are constants, as for a whole `data` array, there's no check. `memory.fill` writes one byte value, so it fills an array whose value has the same byte throughout (`7` in bytes, `0xffffffff` in `u32`s). An array of values held in registers is stored element by element:

```ents
data bytes = mut [0:u8; 16]
data words = mut [1:u32, 2, 3, 4]

func sevens() { bytes[..] = 7 }
func ones() { words[..] = 0xffffffff }
func store(v: [4]u32) { words[..] = v }
```

```wat
(func $sevens
  (local $__bulk_p_79 i32)
  (local $__bulk_n_79 i32)
  (local.set $__bulk_p_79 (i32.const 8))
  (local.set $__bulk_n_79 (i32.const 16))
  (memory.fill (local.get $__bulk_p_79) (i32.const 7) (local.get $__bulk_n_79)))
(func $ones
  (local $__bulk_p_109 i32)
  (local $__bulk_n_109 i32)
  (local.set $__bulk_p_109 (i32.const 24))
  (local.set $__bulk_n_109 (i32.const 4))
  (memory.fill (local.get $__bulk_p_109) (i32.const 255) (i32.mul (local.get $__bulk_n_109) (i32.const 4))))
(func $store (param $v_0 i32) (param $v_1 i32) (param $v_2 i32) (param $v_3 i32)
  (local $__bulk_p_158 i32)
  (local $__bulk_n_158 i32)
  (local.set $__bulk_p_158 (i32.const 24))
  (local.set $__bulk_n_158 (i32.const 4))
  (i32.store (local.get $__bulk_p_158) (local.get $v_0))
  (i32.store offset=4 (local.get $__bulk_p_158) (local.get $v_1))
  (i32.store offset=8 (local.get $__bulk_p_158) (local.get $v_2))
  (i32.store offset=12 (local.get $__bulk_p_158) (local.get $v_3)))
```

Filling `u32`s with any other value is a loop that stores each one:

```ents
data words = mut [1:u32, 2, 3, 4]

func fill(v: u32) { words[..] = v }
```

```wat
(func $fill (param $v i32)
  (local $__bulk_p_55 i32)
  (local $__bulk_n_55 i32)
  (local $__bulk_v_55 i32)
  (local.set $__bulk_p_55 (i32.const 8))
  (local.set $__bulk_n_55 (i32.const 4))
  (local.set $__bulk_v_55 (local.get $v))
  (block $__fill_55
    (loop $__fill_next_55
      (br_if $__fill_55 (i32.eqz (local.get $__bulk_n_55)))
      (i32.store (local.get $__bulk_p_55) (local.get $__bulk_v_55))
      (local.set $__bulk_p_55 (i32.add (local.get $__bulk_p_55) (i32.const 4)))
      (local.set $__bulk_n_55 (i32.sub (local.get $__bulk_n_55) (i32.const 1)))
      (br $__fill_next_55))))
```

### Type views

`p.u32` reads the memory `p` points to as `u32`s ([Type Views](../docs/encantis.md#type-views)). Of a pointer it computes nothing: a `*[8]u8` seen as a `*[2]u32` is the same address, and indexing it is an `i32.load`. Of a slice, the address is the same and the length is counted again in the new elements: one `i32.div_u` or `i32.mul`.

```ents
func word(p: *[8]u8, i: u32#2) -> u32 => p.u32[i]
func as_words(s: []u8) -> []u32 => s.u32
func as_bytes(s: []u32) -> []u8 => view(u8, s)
```

```wat
(func $word (param $p i32) (param $i i32) (result i32)
  (i32.load (i32.add (local.get $p) (i32.mul (local.get $i) (i32.const 4)))))
(func $as_words (param $s_ptr i32) (param $s_len i32) (result i32 i32)
  (local $__tmp_0 i32)
  (block (result i32 i32)
    (local.get $s_ptr) (local.get $s_len) (local.set $__tmp_0)
    (i32.div_u (local.get $__tmp_0) (i32.const 4))))
(func $as_bytes (param $s_ptr i32) (param $s_len i32) (result i32 i32)
  (local $__tmp_0 i32)
  (block (result i32 i32)
    (local.get $s_ptr) (local.get $s_len) (local.set $__tmp_0)
    (i32.mul (local.get $__tmp_0) (i32.const 4))))
```

## Functions

Each Encantis function is one wasm function, and a call by name is a `call`. Parameters and results are flattened as their types are, and a method call `x.f(a)` is the call `f(x, a)` ([4.9](../docs/encantis.md#49-method-call-syntax)):

```ents
type Point = (x: f32, y: f32)

export func dot(a: Point, b: Point) -> f32 => a.x * b.x + a.y * b.y
export func norm2(p: Point) -> f32 => p.dot(p)
```

```wat
(func $dot (param $a_x f32) (param $a_y f32) (param $b_x f32) (param $b_y f32) (result f32)
  (f32.add (f32.mul (local.get $a_x) (local.get $b_x)) (f32.mul (local.get $a_y) (local.get $b_y))))
(func $norm2 (param $p_x f32) (param $p_y f32) (result f32)
  (call $dot (local.get $p_x) (local.get $p_y) (local.get $p_x) (local.get $p_y)))
```

### Generics are one function per instance

A generic function is compiled once for each type it's used with, as if written by hand for that type ([8.4](../docs/encantis.md#84-instances)). Each instance picks its own instructions: `>` is `i32.gt_s` in one and `i64.gt_u` in the other.

```ents
export func larger(comptime T: ord, a: T, b: T) -> T => if a > b { a } else { b }

export func top_i(a: i32) -> i32 => larger(a, -5)
export func top_u(a: u64, b: u64) -> u64 => larger(a, b)
```

```wat
(func $larger<i32> (param $a i32) (param $b i32) (result i32)
  (if (result i32) (i32.gt_s (local.get $a) (local.get $b)) (then (local.get $a)) (else (local.get $b))))
(func $larger<u64> (param $a i64) (param $b i64) (result i64)
  (if (result i64) (i64.gt_u (local.get $a) (local.get $b)) (then (local.get $a)) (else (local.get $b))))
(func $top_i (param $a i32) (result i32)
  (call $larger<i32> (local.get $a) (i32.const -5)))
```

### Functions given at compile time are direct calls

Encantis has no function values at run time, so there's no table and no `call_indirect` ([Function Types and Pointers](../docs/encantis.md#function-types-and-pointers)). A function is given to another as a comptime parameter instead, and each function given makes an instance that calls it directly ([8.6](../docs/encantis.md#86-comptime-function-parameters)):

```ents
func twice(comptime f: (u32) -> u32, x: u32) -> u32 => f(f(x))
func inc(x: u32) -> u32 => x + 1

export func plus2(x: u32) -> u32 => twice(inc, x)
```

```wat
(func $twice<inc> (param $x i32) (result i32)
  (call $inc (call $inc (local.get $x))))
(func $plus2 (param $x i32) (result i32)
  (call $twice<inc> (local.get $x)))
```

### Inline functions are their bodies

A call of an `inline func` is its body put in at the call ([3.5](../docs/encantis.md#35-inlining)): each argument goes into a local of the caller, named after the function, the parameter and the call, and there is no `call`. A `return` before the body's last statement leaves a `block` around it. The body's bytes are at every call, so it's for a hot path.

```ents
inline func dist2(x: i32, y: i32) -> i32 => x * x + y * y

export func near(x: i32, y: i32, r: i32) -> bool => dist2(x, y) <= r * r
```

```wat
(func $near (param $x i32) (param $y i32) (param $r i32) (result i32)
  (local $__dist2_x_111 i32)
  (local $__dist2_y_111 i32)
  (i32.le_s
    (local.set $__dist2_x_111 (local.get $x))
    (local.set $__dist2_y_111 (local.get $y))
    (i32.add
      (i32.mul (local.get $__dist2_x_111) (local.get $__dist2_x_111))
      (i32.mul (local.get $__dist2_y_111) (local.get $__dist2_y_111)))
    (i32.mul (local.get $r) (local.get $r))))
```

### Defer

`defer` writes its call out at each exit of its block, after the value being returned is computed ([Defer](../docs/encantis.md#defer)):

```ents
import "env" "log" func log(n: u32)

export func work(n: u32) -> u32 {
  defer log(n)
  return n when n == 0
  return n * 2
}
```

```wat
(func $work (param $n i32) (result i32)
  (if (i32.eq (local.get $n) (i32.const 0))
    (then (local.get $n) (call $log (local.get $n)) (return)))
  (i32.mul (local.get $n) (i32.const 2)) (call $log (local.get $n)) (return)
  (unreachable))
```

## Builtins

The builtins are wasm instructions with function syntax ([10.](../docs/encantis.md#10-builtin-functions)). Where wasm has the instruction, the builtin is that instruction.

| Builtin | wasm |
|---|---|
| `sqrt` `floor` `ceil` `trunc` `nearest` | `f32.sqrt` ... `f64.nearest` |
| `copysign(x, y)` | `f32.copysign` `f64.copysign` |
| `abs(x)` | float: `f32.abs` `f64.abs`; signed: `(select x (0 - x) (x >= 0))`; unsigned: nothing, `x` itself |
| `min` `max` | float: `f32.min` `f64.max` ...; integer: `select` on `lt_s`/`lt_u` or `gt_s`/`gt_u` |
| `clz` `ctz` `popcnt` | `i32.clz` ... `i64.popcnt`, in the width of the register; a 64-bit count is wrapped to the `i32` its `u8` lives in |
| `mul_hi(a, b)` | a call of `$__mul_hi`, which the compiler adds |
| `sizeof(T)` | an `i32.const` |
| `view(T, p)` | as a type view: nothing for a pointer, the length counted again for a slice |
| `cstr_len(z)`, `cstr(z)` | a loop that loads elements until one is 0 (`i32.eqz`, or `i64.eqz` for 64-bit elements); `cstr` gives the address and that count |

```ents
export func rounding(x: f64) -> (f64, f64, f64, f64, f64) => (sqrt(x), floor(x), ceil(x), trunc(x), nearest(x))
export func float_ops(a: f32, b: f32) -> (f32, f32, f32, f32) => (abs(a), min(a, b), max(a, b), copysign(a, b))
export func int_ops(a: i32, b: u32) -> (i32, u32, i32) => (abs(a), min(b, 10), max(a, 0))
export func counts(a: u32, b: u64) -> (u8, u8, u8) => (clz(a), ctz(b), popcnt(a))
```

```wat
(func $rounding (param $x f64) (result f64 f64 f64 f64 f64)
  (f64.sqrt (local.get $x)) (f64.floor (local.get $x)) (f64.ceil (local.get $x))
  (f64.trunc (local.get $x)) (f64.nearest (local.get $x)))
(func $float_ops (param $a f32) (param $b f32) (result f32 f32 f32 f32)
  (f32.abs (local.get $a))
  (f32.min (local.get $a) (local.get $b))
  (f32.max (local.get $a) (local.get $b))
  (f32.copysign (local.get $a) (local.get $b)))
(func $int_ops (param $a i32) (param $b i32) (result i32 i32 i32)
  (select (local.get $a) (i32.sub (i32.const 0) (local.get $a)) (i32.ge_s (local.get $a) (i32.const 0)))
  (select (local.get $b) (i32.const 10) (i32.lt_u (local.get $b) (i32.const 10)))
  (select (local.get $a) (i32.const 0) (i32.gt_s (local.get $a) (i32.const 0))))
(func $counts (param $a i32) (param $b i64) (result i32 i32 i32)
  (i32.clz (local.get $a))
  (i32.wrap_i64 (i64.ctz (local.get $b)))
  (i32.popcnt (local.get $a)))
```

The counts are `u8`s, so the `i64.ctz` is wrapped to the `i32` a `u8` lives in. On floats `min` and `max` are wasm's, which give NaN if either operand is NaN.

## The module

A program is one wasm module. Here's one with three imports, a memory, three globals and five exports (the memory, `last`, `tick`, `cell` and `head`):

```ents
import "env" "now" func now() -> f64
import "env" "alloc" func alloc(n: u32) -> *mut u32
import "env" "base" global base: u32

export memory 2

global calls: u32 = 0
global sum: u128 = 0
export global last: f64 = 0.0

export func tick() -> u32 {
  calls += 1
  sum += base
  last = now()
  return calls
}

export func cell() -> u32 {
  let p = alloc(4)
  p.* = base
  return p.*
}

export func head(s: []u8) -> u8 => s[0] ?? 0
```

```wat
(import "env" "now" (func $now (result f64)))
(import "env" "alloc" (func $alloc%host (param $n i32) (result i32)))
(import "env" "base" (global $base i32))
(func $alloc (param i32) (result i32) (local i32)
  (call $alloc%host (local.get 0))
  (local.set 1)
  (if (i32.or (i32.eqz (local.get 1))
              (i64.gt_u (i64.add (i64.extend_i32_u (local.get 1)) (i64.const 4))
                        (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16))))
    (then (unreachable)))
  (local.get 1))
(memory (export "memory") 2)
(func $tick (result i32)
  (global.set $calls (i32.add (global.get $calls) (i32.const 1)))
  (call $__w2_add (global.get $sum_0) (global.get $sum_1) (i64.extend_i32_u (global.get $base)) (i64.const 0))
  (global.set $sum_1)
  (global.set $sum_0)
  (global.set $last (call $now))
  (global.get $calls) (return)
  (unreachable))
(func $head%entry (param i32) (param i32) (result i32)
  (if (i32.or
        (i32.and (i32.eqz (local.get 0)) (i32.ne (local.get 1) (i32.const 0)))
        (i64.gt_u (i64.add (i64.extend_i32_u (local.get 0)) (i64.extend_i32_u (local.get 1)))
                  (i64.shl (i64.extend_i32_u (memory.size)) (i64.const 16))))
    (then (unreachable)))
  (call $head (local.get 0) (local.get 1)))
(global $calls (mut i32) (i32.const 0))
(global $sum_0 (mut i64) (i64.const 0))
(global $sum_1 (mut i64) (i64.const 0))
(global $last (mut f64) (f64.const 0))
(export "last" (global $last))
(export "tick" (func $tick))
(export "head" (func $head%entry))
```

| Encantis | wasm |
|---|---|
| `import "env" "now" func now() -> f64` | `(import "env" "now" (func ...))` |
| `import "env" "alloc" func alloc(n: u32) -> *mut u32` | the import as `$alloc%host`, and a function `$alloc` that checks its result |
| `import "env" "base" global base: u32` | `(import "env" "base" (global ...))` |
| `memory`, `export memory 2` | `(memory N)`, `(memory (export "memory") 2)` ([7.3](../docs/encantis.md#73-memory-declarations)) |
| `global g: T = v` | one `(global (mut ...))` per register of `T`: `sum` is `$sum_0` and `$sum_1` |
| `export func`, `export global` | `(export ...)` |
| `data` | an active `(data (i32.const addr) ...)` segment |
| `test "..." { }` | nothing: tests are only in the build of `encantis test` |

A pointer or slice that comes from the host is checked once, where it comes in ([What the host sees](../docs/encantis.md#what-the-host-sees)). An exported function that takes one is reached through an `%entry` function. An imported function that returns one is imported as `$…%host`, and the module calls a function around it (`$alloc` here) that checks the result. What each kind gets:

| From the host | Checked |
|---|---|
| `*T`, `*[N]T` | not 0, and its `T` or `N` elements lie in memory (worked out in 64 bits) |
| `[]T` | its elements lie in memory, and it isn't at address 0 with a length |
| `[*]T`, `*[!]T` | not 0 only: it has no extent to check, so `[*]u8` at 70000 in a one-page memory passes |
| `?*T`, `?[]T` | none (0) passes; anything else as the plain type |
| `?[*]T`, `?*[!]T` | nothing, and no `%entry`: none and every other address pass |
| a pointer in an imported global | nothing: a `*u32` global at 70000 in a one-page memory is taken as it is ([#508](https://github.com/creationix/encantis/issues/508)) |
| a `u8`, `u16`, `i8`, `i16`, `bool`, ranged `T#N` or enum, built with `--check-host` | that it's of its type, one compare and a trap each: `(i32.gt_u x (i32.const 255))` for a `u8`, `(i32.ne x (i32.extend8_s x))` for an `i8`, below N for a `T#N`, a tag below the variant count and then the payload of the variant it holds; without the flag, nothing |

The function itself, and every call inside the module, skips the check. These checks are the only places the compiler uses `memory.size`.

Values are trusted by default: a `u8` given 300 is 300 in the function, and `six[i]` with a `u32#6` given 7 reads past `six`. `encantis compile --check-host` (and `wasm`, `lib`, `run`, `test`) checks them where they come in too ([What the host sees](../docs/encantis.md#what-the-host-sees)), in the same `%entry`:

```ents check-host
data six = [1:u32, 2, 3, 4, 5, 6]

export func cell(i: u32#6, wide: bool) -> u32 => if wide { six[i] * 2 } else { six[i] }
```

```wat
(func $cell%entry (param i32) (param i32) (result i32)
  (if (i32.gt_u (local.get 0) (i32.const 5)) (then (unreachable)))
  (if (i32.gt_u (local.get 1) (i32.const 1)) (then (unreachable)))
  (call $cell (local.get 0) (local.get 1)))
(export "cell" (func $cell%entry))
```

Without the flag `cell` is exported as it is, with no `%entry`, and the module is the same as before, byte for byte.

There's no `start` function. A module runs nothing until the host calls it: globals start with constants, and data segments fill memory when it's instantiated. `encantis test` compiles each `test` block as a function and imports `__assert_fail` from a `test` module, to report where an `assert` failed. `encantis compile` and `encantis wasm` leave both out.

## Reads better, costs the same

Encantis's higher-level forms aren't a layer over wasm: each is the instructions you'd write by hand. A type view in place of a pointer cast compiles to the same module, byte for byte:

```ents
func words(buf: *[12]u8) -> []u32 => (buf as [*]u32)[..3]
```

```ents same-wasm
func words(buf: *[12]u8) -> []u32 => buf.u32[..3]
```

And a character literal in place of a number and a cast:

```ents
func digit(v: u32) -> u8 => (48 + v % 10) as u8
```

```ents same-wasm
func digit(v: u32) -> u8 => '0' + v % 10
```

`v % 10` is a `u32` below 10, so `'0' + v % 10` is known to fit a `u8`, and neither needs a mask.

<!-- spec:end -->

The idiom passes over the examples and the library ([#573](https://github.com/creationix/encantis/pull/573), [#587](https://github.com/creationix/encantis/pull/587), [#588](https://github.com/creationix/encantis/pull/588)) found more of these. Some cost the same, and some are smaller or faster because the higher-level form says more:

| Before | After | What changes |
|---|---|---|
| `for i in n { a[i] = from[i] }` | `a[..n] = from[..n]` ([lib/sort.ents](../lib/sort.ents)) | a loop of loads and stores becomes one `memory.copy`. The same result where `a` and `from` don't overlap, or `a` starts below `from`; copying `[1, 2, 3, 4]` one element up over itself gives `[1, 1, 1, 1]` with the loop and `[1, 1, 2, 3]` with `memory.copy` |
| `(entry as u32) + sizeof(Entry(K, V)) - sizeof(V)` | `&m.slots[i].value` ([lib/map.ents](../lib/map.ents)) | the address of a field, worked out from the types instead of by hand |
| `let ptr = input.ptr; for _ in input.len / 64 { compress(ptr as *[64]u8); ptr += 64 }` | `for &block in view([64]u8, input) { compress(block) }` ([sha256.ents](../examples/crypto/sha256/sha256.ents)) | a walk over 64-byte blocks, with no pointer arithmetic in the source |
| `point_double(buf, out, out)`, with points in memory | `acc = acc.point_double()`, with points in registers ([point.ents](../examples/crypto/ed25519/point.ents)) | loads and stores become locals: ed25519 signs and verifies 13–19% faster |
| `add_u8` ... `add_i64`, one per type | `func add(comptime T: int, a: T, b: T) -> T` ([integers.ents](../examples/types/integers.ents)) | the same functions, one for each type used |

## From wasm to Encantis

The other direction: every instruction family of WebAssembly 2.0, and how to write it. What Encantis can't reach is listed too: those gaps are where the language could still grow. The examples are in the sections above: [operators](#operators-pick-the-instruction), [conversions](#conversions), [control flow](#control-flow), [memory](#memory), [functions](#functions), [builtins](#builtins) and [the module](#the-module).

### Numbers

| wasm | Encantis |
|---|---|
| `i32.const` `i64.const` `f32.const` `f64.const` | a literal, a `def`, a constant expression (folded), a `data` address |
| `iNN.add` `sub` `mul` | `+` `-` `*` |
| `iNN.div_s` `div_u` `rem_s` `rem_u` | `/` `%` on signed or unsigned integers |
| `iNN.and` `or` `xor` | `&` `\|` `^`, `~x` (`xor -1`) |
| `i32.shl` `shr_s` `shr_u` `rotl` `rotr` | `<<`, `>>` (signed or unsigned), `<<<` `>>>` on integers of up to 32 bits; a 64-bit count is wrapped first (`i32.wrap_i64`) |
| `i64.shl` `shr_s` `shr_u` `rotl` `rotr` | the same on `i64` and `u64`; a count of up to 32 bits is extended first (`i64.extend_i32_u`) |
| `iNN.clz` `ctz` `popcnt` | `clz(x)` `ctz(x)` `popcnt(x)` |
| `i32.eqz` | `!b`, the test of a `while` and of an `assert`, and the scan for the 0 that ends a `*[!]T` of up to 32-bit elements (`cstr_len`, `cstr`) |
| `i64.eqz` | only the scan of a `*[!]u64` or `*[!]i64`; `x == 0` on an `i64` is `i64.eq` with 0 |
| `iNN.eq` `ne` `lt_s` `lt_u` `gt_*` `le_*` `ge_*` | `==` `!=` `<` `>` `<=` `>=` |
| `fNN.add` `sub` `mul` `div` | `+` `-` `*` `/` |
| `fNN.neg` `abs` `sqrt` `ceil` `floor` `trunc` `nearest` | `-x`, `abs` `sqrt` `ceil` `floor` `trunc` `nearest` |
| `fNN.min` `max` `copysign` | `min` `max` `copysign` |
| `fNN.eq` `ne` `lt` `gt` `le` `ge` | `==` `!=` `<` `>` `<=` `>=` |

### Conversions and sign extension

| wasm | Encantis |
|---|---|
| `i64.extend_i32_s` `_u` | implicit widening to 64 bits |
| `f64.promote_f32` | implicit widening of `f32` |
| `i32.wrap_i64` | `x to u32` or `x to i32` with a 64-bit `x` ([Conversions](#conversions)), `as` from a ranged 64-bit value that fits; also `clz`, `ctz` and `popcnt` of a 64-bit integer, whose `u8` count is wrapped |
| `f32.convert_i32_s` `_u`, `f64.convert_i32_s` `_u` | `n to f32`, `n to f64` with an `n` of up to 32 bits, signed or not |
| `f32.convert_i64_s` `_u`, `f64.convert_i64_s` `_u` | the same with a 64-bit `n` |
| `i32.trunc_f32_s` `_u`, `i32.trunc_f64_s` `_u` | `f to i32`, `f to u32` (and to a narrower integer, then the mask) |
| `i64.trunc_f32_s` `_u`, `i64.trunc_f64_s` `_u` | `f to i64`, `f to u64` |
| `f32.demote_f64` | `d to f32` |
| `i32.reinterpret_f32`, `i64.reinterpret_f64` | `f asbits u32` with `f: f32`, `d asbits u64` with `d: f64`; also an enum's slots |
| `f32.reinterpret_i32`, `f64.reinterpret_i64` | `u asbits f32` with a 32-bit `u`, `w asbits f64` with a 64-bit `w` |
| `i32.trunc_sat_f32_s` `_u`, `i32.trunc_sat_f64_s` `_u` | `f within i32`, `f within u32` |
| `i64.trunc_sat_f32_s` `_u`, `i64.trunc_sat_f64_s` `_u` | `f within i64`, `f within u64`; there is none to 8 or 16 bits |
| `i32.extend8_s` `i32.extend16_s` | normalizing an `i8` or `i16`, where it's read |
| `i64.extend8_s` `extend16_s` `extend32_s` | `v to i8`, `v to i16`, `v to i32` with a 64-bit `v`, kept in a 64-bit register ([Narrow values and 64-bit registers](#narrow-values-and-64-bit-registers)). An `i8` variable widened to `i64` is `i64.extend_i32_s`: it's already sign-extended in its `i32` |
| `i64.and` with 255 or 65535 | `v to u8`, `v to u16` kept in a 64-bit register; `v to u32` there is `i32.wrap_i64` then `i64.extend_i32_u`, shorter than a mask |

### Memory

| wasm | Encantis |
|---|---|
| `i32.load` `i64.load` `f32.load` `f64.load` and their stores | `p.*`, `p.x`, `p[i]`, and assignments to them |
| `i32.load8_s` `_u`, `i32.load16_s` `_u`, `i32.store8` `store16` | an `i8`, `u8`, `bool`, `i16` or `u16` in memory |
| `i64.load8_s` ... `i64.load32_u`, `i64.store8` `store16` `store32` | a narrow field or element read into a 64-bit register (`p.a` as a `u64`), or written from one (`p.a = v to u8`) ([Narrow values and 64-bit registers](#narrow-values-and-64-bit-registers)) |
| `offset=` | a field's offset, and a constant one inside an element |
| `align=` | always the natural alignment, which is only a hint |
| `memory.copy` | `d[a..b] = s[c..e]`, `d[..] = s`, with both in memory |
| `memory.fill` | `d[a..b] = v`, where every byte of `v` is the same |
| `memory.size` | **not reachable**: only the compiler's checks of pointers from the host use it ([The module](#the-module)) |
| `memory.grow` | **not reachable**: a builtin for it is planned ([10.3](../docs/encantis.md#103-memory-builtins)) |
| `memory.init` `data.drop` | **not reachable**: every data segment is active |

### Control, variables and calls

| wasm | Encantis |
|---|---|
| `block` | `do { }`, `do name { }`: `(block $do ...)`, `(block $name ...)`; also around a `while`, `loop` or `for`, and around the body of an `inline func` put in at a call where a `return` leaves it early |
| `loop` | `loop name { }`: `(block $name.break (loop $name ...))`, as `loop { }` is with `$break` and `$continue`; `while`, `for` |
| `if` | `if`, `&&`, `\|\|`, `if let`, `??` |
| `block` or `if` with several results | an `if` that gives a struct or tuple |
| `block` with parameters | **not reachable** |
| `br` `br_if` | `break name`, with or without `when`, to the end of any `do` or named `loop` around it, from any depth; `continue name` to the head of a named `loop` (never a `do`: it has no head); `break` to the nearest `do` or loop, `continue` to the nearest loop |
| `br_table` | **not reachable**: an `if` chain tests its conditions in order |
| `return` | `return`, `return x when c` |
| `call` | a call, a method call, an instance, a comptime function parameter; never a call of an `inline func`, which is its body |
| `call_indirect` | **not reachable**: no function values at run time ([#167](https://github.com/creationix/encantis/issues/167)) |
| `unreachable` | `assert`, the end of an `if let` chain that names every variant, and the compiler's checks |
| `nop` | **not reachable** |
| `drop` | a call whose result isn't used |
| `select` | integer `min`, `max`, `abs` ([Builtins](#builtins)); also the compiler's own, for a range's address ([Ranges](#ranges)) and a `>>` by a literal count past the width |
| `select` with a type | **not reachable** |
| `local.get` `set` | variables and parameters, and the parameters and variables of an `inline func` put in at a call |
| `local.tee` | **not written directly**: the compiler's own, in loops and checks |
| `global.get` `set` | `global`s |

### The module and the rest

| wasm | Encantis |
|---|---|
| function and global imports | `import "m" "n" func ...`, `import "m" "n" global ...` |
| memory and table imports | **not reachable**: the module defines its own memory |
| exports of functions, globals and the memory | `export func`, `export global`, `export memory` |
| mutable globals | a module's own `global`, exported or not |
| immutable globals | an imported `global`: assigning one is refused |
| several results | a function that returns a struct, tuple, slice, enum or wide integer; a nested function, which returns the variables it writes after its own results ([Nested Functions](../docs/encantis.md#nested-functions)) |
| `start` | **not reachable**: nothing runs until the host calls |
| tables, `elem`, `table.*`, `ref.null` `ref.is_null` `ref.func` | **not reachable**: no function values, no reference types |
| SIMD: `v128` and every `i8x16` ... `f64x2` instruction | **not reachable**: a [future addition](../docs/encantis.md#151-simd-support) |

Encantis writes nothing past 2.0 either: no tail calls, typed function references, exceptions, GC, threads or 64-bit memory.
