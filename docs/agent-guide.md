# Agent Developer Guide

Best practices for LLM agents developing Encantis code. This guide assumes you have access to the `encantis` CLI and are working on a multi-file project like the crypto challenge.

## Core workflow: edit → check → iterate

Run `encantis check` after every edit. Don't wait until you've written a whole file: check after every function, every type declaration, every significant change. The checker catches errors that are expensive to debug later.

```bash
encantis check src/sha512.ents          # single file
encantis check src/main.ents            # resolves imports across modules
encantis check src/main.ents --json     # structured output for parsing
```

The `--json` flag returns structured diagnostics you can parse programmatically:
```json
[{"file":"src/sha512.ents","line":42,"col":10,"message":"unknown identifier 'rotr' — did you mean 'rotl'?"}]
```

On success:
```json
{"ok":true,"modules":3,"declarations":28}
```

## Querying symbols: use name, not column

All query commands accept `file:line:name`, so you don't need to count columns:

```bash
encantis hover src/sha512.ents:12:compress     # hover info for 'compress' on line 12
encantis definition src/sha512.ents:45:round   # jump to where 'round' is defined
encantis references src/sha512.ents:8:K        # find all uses of constant K
encantis signature src/sha512.ents:12:compress # show parameter types
encantis symbols src/sha512.ents               # list all declarations in file
encantis symbols src/                          # find symbols across all files in directory
```

`references` on a name files share, one a file exports or imports, lists its uses in every file that has it, and the import in each that imports it. It looks in the `.ents` files of the git repository that holds the file, or without one, of the file's own folder, and the folders in it. Files that git ignores, hidden folders and `node_modules` are left out. Where a file's folder could not all be read, it says so on stderr.

If the same name appears multiple times on a line, the first occurrence is used. You can still use `file:line:col` (1-indexed) when you need precision.

## Rename refactoring

```bash
encantis rename src/sha512.ents:12:compress         # list all locations
encantis rename src/sha512.ents:12:compress --json   # structured for automated edits
```

Returns every location (definition + all references) so you can do a precise rename without regex search-and-replace. It only lists the edits: no file is written.

An exported name is renamed in the files that import it by the same name too, in the files `references` looks in. The name it is exported by stays, so a file that imports it by another name needs no edit. For that, `--json` has `exports`: `{"file": "lib.ents", "line": 1, "col": 8, "insert": "\"add\" "}` says to insert `"add" ` there, which makes `export func add` `export "add" func plus`. Leave it out and the files that import `"add"` no longer check. From a file that imports the name, only that file's own name for it is renamed. A type, and each variant of an enum, is exported by its own name, so renaming one where it is declared also renames it in the quotes of every import and in every pattern that names it.

Each parameter, local, loop variable and `if let` binding is its own name, found from where it is defined and from each use: two loops that both use `i`, and a parameter named like a global, are renamed apart. A `data` or `def` a test declares is that test's own.

A struct's field is renamed too, from where its struct declares it (a `type`, a generic type, a function's result type) or from any place that names it: `p.x`, `p.x = v`, `Pt(x: 1)`, a literal given for `Pt`, `let (x: a) = p`. Rename lists the declaration and the places where a value of *that* struct names the field. Another struct with the same fields is another struct: where a value of one is given to the other, renaming the field of one leaves the program unchecked, so check after renaming. Renaming a named result also renames its uses in the function body and any uses as a tuple field by callers.

With `--json`, a field use is marked `"field": true`. A named result used as both field and value is marked `"both": true` and keeps its shorthand. At such a place a shorthand `x:` (followed by `,` or `)`) stands for the field and a variable of its name: write it out as `left: x`, so that the variable keeps its name. From a shorthand itself, rename renames the variable; then write `x: left`. A field is the same field in every file whose program holds the file that declares it, from any of them: rename edits each, and `references` lists the places of each, in the files `references` looks in. A struct an import's type names is the exporting file's: where a file declares `type Q = (x: u32, y: u32)` again for `"mk" func mk() -> Q`, `Q`'s fields are the exported struct's, and so are the result names an import writes (`"pair" func pair(n: u32) -> (tens: u32, ones: u32)`). A file that does not load with the files it imports is not looked in, and is named on stderr. `definition` goes to where its struct declares it, also in another file, and `hover` after a point shows the member's type.

## Queries inside generics

The compiler checks a generic body at its declaration. Use `comptime T: int` or `comptime T: float` for arithmetic, `ord` for ordering and `eq` for equality ([reference 8.3](encantis.md#83-requirements)). Inside the body, `hover` shows what each instance makes of a name ([reference 8.4](encantis.md#84-instances)).

```text
$ encantis hover lib.ents:4:42          # x in func index_of(comptime T: type, xs: []T, x: T) -> u32
local x: T — in index_of(T = u32): u32; in index_of(T = f64): f64
$ encantis hover lib.ents:6:eq          # return i when eq(y, x)
func eq: func(a: u32, b: u32) -> bool — in index_of(T = u32): eq(a: u32, b: u32) -> bool; in index_of(T = f64): eq(a: f64, b: f64) -> bool
$ encantis hover lib.ents:12:45         # index_of(fs, 2.0)
generic index_of: func(xs: []f64, x: f64) -> u32 — calls index_of(T = f64)
```

The type before the dash is the declared one (in terms of the type parameters); after it come the instances, those that agree listed together, the first twelve. A method call adds the call it is (`push(v, 7)` for `v.push(7)`), a generic its instances, a generic type its applications. `--json` gives the same as fields: `calls`, `as`, `instances: [{ in: [...], type }]` and `more` (instances not listed). `definition` from a call in a generic's body goes to what the first instance calls.

## Compiling and testing

```bash
encantis compile src/main.ents             # emit WAT to stdout (inspect the output)
encantis wasm src/main.ents                # emit .wasm binary (auto-names output)
encantis wasm src/main.ents -o out.wasm    # emit to specific path
bun test                                   # run all tests
bun run ci                                 # build all examples + run tests
```

If `encantis wasm` fails, the error often comes from wabt validation. These errors reference WAT line numbers, not Encantis source lines. To debug: run `encantis compile` to see the WAT, then look at the failing line.

## Formatting

```bash
encantis fmt src/sha512.ents          # format in place
encantis fmt --check src/sha512.ents  # check without modifying (for CI)
```

The formatter normalizes indentation and collapses multiple blank lines, and leaves the text of every literal as written (a string or a template that goes on over lines keeps its spaces and blank lines). This keeps line numbers stable and predictable, which matters for your line-based queries.

## Memory reservation pattern

Static buffers are the most common pattern. Declare them with `data`, which lays the value out in the data section and names a pointer to it:

```encantis
data state = mut [0:u64; 8]   // 64 bytes, zeroed, mutable: a *mut [8]u64
data block = mut [0:u8; 128]  // 128 bytes, zeroed, mutable: a *mut [128]u8
data constants: *[80]u64 = [  // read-only, initialized with values
  0x428a2f98d728ae22,
  // ...
]
```

`data name = mut [0:T; N]` reserves N×sizeof(T) zero bytes, and the name is a `*mut [N]T` with a compile-time `.len`. Without `mut` the data is read-only. `def` is no storage: it is a compile-time constant, a number or a bool, with no address. A `data` pointer converts where it is used:

- Pass to `func(bytes: []u8)` → becomes a slice (ptr + len)
- Pass to `func(p: *[N]u8)` → stays the pointer
- Index with `state[i]` → loads the element at its offset

## Scratch memory: free it in two lines, and test with the checks on

Memory a function needs for its own call comes from the bump stack of [`lib/stack.ents`](../lib/README.md#stackents). Free it with these two lines, first in the function, so that every `return` frees it:

```encantis
let scope = mark()
defer reset(scope)
```

What must outlive the scope is allocated before `mark()`. Never return a slice or pointer into the scope: freed memory keeps its contents until it's allocated again, so the mistake often passes a test. Start each test of code that uses the stack with

```encantis
let start = checks_on()
defer all_freed(start)
```

- `checks_on()` makes freed memory, and memory never written, read as junk: lengths, indexes and addresses far out of range, floats NaN. Without it a test can pass by reading freed memory, or by taking `alloc`'s bytes for zeros (`zeroed` gives zeros).
- `all_freed(start)` fails the test when something it called left a scope open.
- They can't catch a path no test runs, a read of memory that was freed and allocated again, a write to freed memory, or a read whose junk no `assert` notices. So assert on the values, not only that the call returns.
- A release build has none of it ([13.4](encantis.md#134-stack-a-bump-allocator)).

## Grids: an array of arrays, with one guard

Don't port a flat array with shifted indexes and an `assert` before each read. These two modules do the same: `mesh_side` pushes a vertex for each block that has air on one side of it, the left, below or behind.

<!-- spec:begin compile -->

Before, 406 bytes in release:

```ents
export memory
data chunk = mut [0:u8; 4096]
data mesh = mut [0.0:f32; 16384]
global mesh_len: u32 = 0

func block_at(x: i32, y: i32, z: i32) -> u8 {
  return 0 when x < 0 || x >= 16 || y < 0 || y >= 16 || z < 0 || z >= 16
  let i = (x | y << 4 | z << 8) as u32
  assert i < 4096
  return chunk[i]
}

func push(x: f32, y: f32, z: f32, kind: f32) {
  let i0 = mesh_len
  let i1 = i0 + 1
  let i2 = i0 + 2
  let i3 = i0 + 3
  assert i0 < 16384
  assert i1 < 16384
  assert i2 < 16384
  assert i3 < 16384
  mesh[i0] = x
  mesh[i1] = y
  mesh[i2] = z
  mesh[i3] = kind
  mesh_len = i0 + 4
}

export func mesh_side(side: u32) {
  let dx = 0
  let dy = 0
  let dz = 0
  if side == 0 { dx = -1 } elif side == 1 { dy = -1 } else { dz = -1 }
  for z in 16 { for y in 16 { for x in 16 {
    let i = x | y << 4 | z << 8
    assert i < 4096
    let kind = chunk[i]
    if kind != 0 && block_at(x as i32 + dx, y as i32 + dy, z as i32 + dz) == 0 {
      push(x to f32, y to f32, z to f32, kind to f32)
    }
  } } }
}
```

After, 324 bytes:

```ents
export memory
type Vertex = (x: f32, y: f32, z: f32, kind: f32)
data chunk = mut [[[0:u8; 16]; 16]; 16]          // [z][y][x]
data mesh = mut [(0.0, 0.0, 0.0, 0.0):Vertex; 4096]
global mesh_len: u32 = 0

func block_at(x: u32, y: u32, z: u32) -> u8 {
  return 0 when x >= 16 || y >= 16 || z >= 16
  return chunk[z][y][x]
}

func push(v: Vertex) {
  let n = mesh_len
  assert n < mesh.len
  mesh[n] = v
  mesh_len = n + 1
}

def back = 0xffffffff:u32                         // x + back is x - 1, and wraps at 0

export func mesh_side(side: u32) {
  let (dx, dy, dz) = if side == 0 { (back, 0, 0) } elif side == 1 { (0, back, 0) } else { (0, 0, back) }
  for z in 16 { for y in 16 { for x in 16 {
    let kind = chunk[z][y][x]
    if kind != 0 && block_at(x + dx, y + dy, z + dz) == 0 {
      push((x to f32, y to f32, z to f32, kind to f32))
    }
  } } }
}
```

<!-- spec:end -->

- **An array of arrays.** Each coordinate is an index of its own, proven by its own comparison or loop. The bytes lie as they did in the flat array, so the host sees no change.
- **One guard, at the edge.** Only a place that may be outside goes through `block_at`. Coordinates are `u32`: 0 plus `back` wraps to the largest one, which `>= 16` refuses, so nothing tests for below 0.
- **An array of structs for records.** One `assert` covers the vertex, where four float indexes took four.
- **A tuple or a struct for values that travel together.** One `if` gives all three steps, in three locals, as the three `let`s were.
- **Rows and the whole grid are ranges.** `chunk[z][y][..] = 0` clears a row and `chunk.u8[..] = 0` the chunk, each with one `memory.fill`.
- **One `assert` for a run of a row.** `assert from <= end && end <= row.len` proves `row[from..end]` after it, for a loop, a fill or a copy, up to the first assignment of `from` or `end`. A constant is a side too (`assert s.len >= 4`, then `s[..4]`), and so is a name for a length (`let n = s.len`). Don't write `row[from..end] ?? []`, whose fallback never runs, or a many-pointer cast. Compare the bounds the range has, as they are written there: `at + 4 <= s.len` alone says nothing of `at`, as `at + 4` can wrap, so `s[at..at + 4]` takes `assert at <= at + 4 && at + 4 <= s.len`.

[`examples/data/mesher/mesher.ents`](../examples/data/mesher/mesher.ents) is a whole program laid out this way: a greedy mesher.

## Module imports

Split code across files. The first string in an import that starts with `./` or `../` is a source import: the compiler links it into one wasm module:

```encantis
import "./sha512" ("sha512" "sha512_init")
import "./gimli" "hash" func gimli_hash(input: []u8) -> [32]u8   // under another name
```

A name alone is imported as the other file declares it (`encantis hover` shows its signature). Only an import under another name still writes the whole declaration, which is compared with the export. A host import, `import "env" "log" func log(msg: []u8)`, always writes it.

Constants, types and enums are shared by name too. Each has one owner, and no other file declares it again:

```encantis
export def width = 16                          // in shapes.ents
export type Point = (x: f32, y: f32)
export enum Shape { Dot, Circle(at: Point, r: f32) }
```

```encantis
import "./shapes" ("width" "Point" "Shape" "Circle")
```

- An imported def stands wherever one of the file can: a length, a range, a comptime argument. None of these is in the wasm.
- Import each variant that you build a value of, here `Circle`. Patterns need none: `if let Dot = s` works as it is.
- Imports can't go in a circle (`Import cycle detected`). What two files both need goes in a third that both import.

## Recommended development sequence

1. **Define types first.** Write your struct/type declarations, run `check`.
2. **Stub functions.** Write signatures with placeholder bodies (`=> 0`), run `check`.
3. **Implement one function at a time.** Write the body, run `check` immediately.
4. **Use `hover` to verify types.** If an expression has a surprising type, hover it.
5. **Use `symbols`** to see what's exported and available for import.
6. **Compile to WAT** to inspect the generated code when debugging.
7. **Write tests early.** The test harness compiles .ents → .wasm → runs it. Fast feedback.

## Best practices: the idiomatic form is the cheap one

From the idiom passes over the examples and the library (#573, #587, #588) and definite assignment (#603). Each line names what to write and what it compiles to; [Encantis and wasm](../learn/wasm.md) has the examples and their WAT. Measure with `encantis wasm --release --size` when in doubt (without `-o` it only measures, and writes no file): a few idioms cost bytes in some places (#572, #580, #584).

- **`as` where nothing is lost, `to` for a value conversion.** `as` is a widening or a view: nothing, or one `i64.extend_i32_*`/`f64.promote_f32`; to a narrow type within one register it keeps the low bits, an `i32.and 255` (or `extend8_s`) where the value is read; and `u64#16 as u32` is one `i32.wrap_i64` that drops only zero bits. `to` is the conversion the pair needs: `i32.wrap_i64`, `convert`, `trunc`, `demote`, or nothing, and `u64 to u8` is a wrap and a mask. In a generic, `x to T` needs `T: int` or `T: float` ([8.3](encantis.md#83-requirements)): each instance gets its own instructions, and with `T: ord`, `eq` or `type` it's an error.
- **`within` to saturate, `asbits` to reinterpret.** One `trunc_sat` or one `reinterpret`. For a narrow target, `min(x within u32, 255)`, which fits a `u8` with no cast.
- **Type views, not pointer casts.** `buf.u32`, `buf.i32`, `view([64]u8, input)` keep the address: no instruction on a pointer to an array, one `div_u` or `mul` of a slice's length. A range or an index of a view is checked as any is: on a `*[16]u8` buffer `buf.i32[..3]` is proven when compiled (two constants), on a `[]u8` it is a `?[]i32`, checked when the program runs, so compare with the view's own `.len` first (`assert n <= buf.i32.len`, not `buf.len`), or write `?? &[]` or `if let`. `(buf as [*]i32)[..3]` is never checked: a many-pointer has no length.
- **Walk blocks with a view.** `for &block in view([64]u8, input) { compress(block) }`, not `ptr += 64`: a pointer walk with no arithmetic written.
- **Loop over a range, not over an index into it.** `for i, x in xs[a..b] ?? []`, `for x in p[a..b]` of a many-pointer, `for i, x in xs[1..] ?? xs` for each element with the one before it (`xs.ptr[i]`), and `if let rest = xs[from..]` with a loop over `rest` are each the loop from the first bound to the last, with one test before it where the range may not fit, and none in it. Use a name for a range only in loops, its `.len` and indexes where you can: passing it on, or reading its `.ptr`, also works out where it starts when it is empty.
- **Range copies and fills, not loops.** `a[..n] = from[..n]` is one `memory.copy`, after a check, on slices, that `n` is within both lengths and the lengths agree: a miss traps. On `*[N]T`s with a ranged `n` the bounds are proven. Two lengths that are one sum compare nothing, however each is written: `d[at..at + s.len] = s`, `t[at..n - 1] = b[at + 1..n]`, `s.pool[s.used..s.used + key.len] = key`, or an end from a `let` (`let end = at + s.len`). A source that is a call's result has a length the caller can't see, so bind it and use its own: `let xs = v.items()`, then `d[..xs.len] = xs`, not `d[..v.len] = v.items()`. `memory.copy` moves overlapping bytes as `memmove` does, which a forward loop doesn't. `d[..] = 0` (a zero of the element type: `0` for numbers, `(0, 0)` for a struct of two numbers) is one `memory.fill` (for a plain count, `p[..n]` on a many-pointer to elements wider than a byte, after a check that the byte count fits in 32 bits), and so is a fill whose bytes are all one value (`0xffffffff` on `u32`s); any other value, such as 1 on a `[]mut u32`, is a store loop the compiler writes.
- **One comparison with the length, not a check at each index.** `for k in s.len { s[k] += 1 }`, `for k, x in s { s[k] = x + 1 }`, `while i < s.len { s[i] = 0  i += 1 }`, `return s[i] when i < s.len` and `assert a < s.len && b < s.len` before a swap each prove the indexes after them, so `s[i]` is the plain load or store. Don't write `s[i] ?? 0`, whose fallback never runs there, an `if let`, or `s.ptr[i]`, which checks nothing. It holds up to the first write that can have run since: step `i` after its last use in the body (a branch that steps it and then `continue`s ends nothing after the branch), and don't assign `s` in a loop over `s.len`. After `while n >= 16 { … n -= 16 }`, `n` is a `u32#16`, with no `n % 16`. For two slices of one length, `return false when a.len != b.len`, then `let other = b[..a.len]`: a loop over `a` proves `other[i]`, for the bytes of `b.ptr[i]`.
- **`&s[i]` for a checked slot.** Where nothing compared the index, `if let p = &s[i] { p.* = v }` is one `i32.lt_u` against the length, then the address: one check for a read and a write. A field's address is the slot's plus its offset, so on a slice write `if let entry = &m.slots[i] { return &entry.value }`; `&m.slots[i].value` alone is an error there, as the index may miss. On a `*[N]T` with a proven index, and on a `[*]T` (lib's map, which checks its own indexes), `&m.slots[i].value` is the address with no check, in place of `(entry as u32) + sizeof(...)`.
- **Return a pointer to a record that lives in memory.** `func land(i: u32#16) -> Land => lands[i]`, a struct by value, loads every field at each call, even for `land(i).incoming`; `-> *Land` returning `&lands[i]` is the address, and each caller loads only the fields it reads: one `i32.load offset=` for `land(i).incoming`. Three callers that read a field or two of a 10-field record are 224 bytes in release by value, 113 by pointer (−152 bytes in Shattered Skies' tactics). A struct in registers is for values you compute, as below.
- **A struct built from struct-returning calls goes through locals.** `pos[i] = Face(place(a), place(b), place(c))`, a 36-byte face from three `-> P` calls, sets eight of its nine `f32`s to locals before it stores them: a store takes its address before its value, and the results come last. A helper that takes the address and the value, `func put(at: *mut P, p: P) { at.* = p }` called as `put(&pos[k], place(a))`, passes each result straight on with no locals. Which is smaller depends on what binaryen inlines: in Shattered Skies' terrain the helper was 79 bytes smaller, in a small module with three such loops the `Face` form was (430 bytes against 463). Measure both.
- **A ranged count gives a ranged loop index.** With `exits: u32#(limit + 1)`, `for j in a.exits` makes `j` a `u32#limit`, so `paths[j]` on a `*[limit]T` is a plain load with no check. Put the range on the count, and the loop's indexes are proven.
- **Values in registers, and method chains.** `acc = acc.point_double()` and `x.add(y).carry()`: a struct is its locals and each method call is a `call` (a chain of two is two; of an `inline func`, its body put in, with no `call`), where out-pointers into memory cost loads and stores (ed25519 got 13–19% faster).
- **Generics, not a copy per type.** `func add(comptime T: int, a: T, b: T) -> T` is one function per type used, each with its own instructions, checked once where it's declared. Keep a separate function where the element type would change the result (a sum of bytes wraps at 256).
- **`inline func` for a hot path only.** A call of an `inline func` is its body put in at the call: its arguments set into locals, no `call`, and a `block` only where a `return` before the body's last statement leaves it. It is checked once, as any function, so it beats copying a body by hand into an inner loop (Monkey Fist's `slide_to`). Its cost is the body's bytes at every call, so keep it for small functions called in hot loops; anywhere else an ordinary function is smaller. It can't call itself, even through other inline functions.
- **Comptime function parameters, not function values.** `sort(xs, ascending)` makes an instance that calls `ascending` directly: no table, no `call_indirect`.
- **A result that is built in a local is a named result.** `func sum(samples: []u16) -> (total: u32) { total = 0  for sample in samples { total += sample } }` compiles to the same function as `let total: u32 = 0 ... return total`, and the body's end returns `total`. An expression body `=> x` or a direct `return expr` stays as it is. `let x: T` with no value stores nothing until assigned on every path.
- **Ranged indexes and literals.** A `u32#N` index into a `*[N]T` is a plain load with no check, and so is one after `if i < N`, `assert i < N` or `i % N`. `N` may be a value whose type has a range: with `global size: u32#17`, `assert i < size` makes `i` a `u32#16`, which indexes a `*[16]T` (the global itself is never narrowed: copy it to a local and compare that. A field in memory is an index after `assert p.at < N`, up to the next write to memory or call, but is given to a `u32#N` only through a local). With a plain `size: u32` the assert proves nothing, and only a `[*]T`, whose index is never checked, takes `i` after it. With `v: u32`, `'0' + v % 10` is a `u32` whose range fits a `u8`, so it goes into a `u8` destination with no cast: the same `i32.add` and `i32.rem_u` as `(48 + v % 10) as u8`, written as what it means. Its type is still `u32` where nothing asks for a `u8` (a generic given it is the `u32` instance).
- **`/`, `%` and a comparison prove an index, not a cast.** With `h: u32#256`, `h / 32` is a `u32#8`, as `h >> 5` is: write the one you mean. With `n: u32#85`, `ring[(i + 1) % n]` needs no check on 84 elements. `n - 1` is below `n` after `n > 0`, or after `return when i >= n`, so `s[s.len - 1]` is proven after `assert s.len > 0`. `(n - 1) as u32#N` is a promise that only `encantis test` checks. Index with `d[i - 1]`, then step: after `i -= 1`, `i` has the range of its type again.
- **Take one out of a list by moving the last into its place.** One comparison proves all three lines after it, with `data items = mut [0:u32; 48]` and `global count: u32#49`:

  ```encantis
  let n = count
  return when i >= n        // else n is at least 1, and n - 1 is below it
  items[i] = items[n - 1]
  count = n - 1
  ```

- **A brand for an id, and a table that claims it.** `type RopeId = brand u32` with `[RopeId]Rope` tables: no other id and no plain number indexes them, `for id, x in ropes` gives each id, and the wasm is a `u32`'s. With `type Slot = brand u32#8`, `*[Slot]T` is an array of 8 that a `Slot` indexes with no check. Write `n as RopeId` once, where an id is handed out; an id that is computed with is a number, not a brand (reference 2.13).
- **An enum with a payload, not codes or out-parameters.** `enum Decoded { Invalid, Valid(Point) }` and `if let Valid(p) = ...`: a tag and slots in registers, a tag comparison.
- **Swap with a pattern.** `(a, b) = (b, a)` is locals only: both values on the stack, then two `local.set`s. A pattern assigns variables, not places in memory: two elements swap through a `let t = xs[i]`.
- **`while let`, not a `loop` with an `if let` and a `break`.** `while let node = at { total += node.value  at = node.next }` walks a list, `while let x = xs[i]` stops past the end, and `while let Number(n) = token(p)` at the first token that is no number. The bytes are those of the `loop`.
- **Compare with `none` to leave early.** After `return 0 when p == none` or `assert p != none`, and on the right of `p != none && p.value > 20`, `p` is a plain pointer or slice, for no more than the test. It ends at the next write of `p`, and is for locals and parameters: copy a field or a global to a `let` first, or write `if let`.
- **`continue when`, `break when`, `return x when c`.** Each is one `br_if`, or an `if` around a `return`. Where the blocks it leaves have deferred calls, they run first: an `if` around the calls and a `br`.
- **A `do` and `break name when`, not a flag or a helper.** To skip the rest of a pass from inside an inner loop, or to leave several loops at once, wrap the code in `do name { }` and write `break name when c` inside: `for i in n { do next { for x in xs { break next when bad(x) } use(i) } }`. The `do` is one wasm `block` and the break one `br_if` (after the deferred calls of the blocks it leaves, where there are any), with no flag to set and test and no call: in Conquest's `ferry()` it took the release build from 8,478 bytes (a flag) and 8,479 (a helper function) to 8,464. A `loop name { }` takes `continue name` from inside an inner loop. An unnamed `break` leaves the nearest `do` or loop, so wrapping code in a `do` changes where the `break`s in it go, while `continue` always goes to a loop.

## Common mistakes

- **Forgetting `export memory`:** if your wasm needs host-accessible memory, export it.
- **Conversions** use `as` for views and widening, `to` for numeric conversions (including ones that cost nothing) and wrapping a wide address to 32 bits, `asbits` for an equal-width integer/float reinterpretation and `within` for saturating float-to-integer truncation (32 or 64 bits). With `n: i32` and `x: f64`, write `n to f64 * x`.
- **Mixed-width arithmetic:** `u32 * u64` widens to u64. For a `u32` result write `(a * b) to u32`.
- **Expecting the destination to type an expression:** an operator's type comes from its operands only: `a + b` with two `u8`s is a `u8` sum, and wraps, also in a `-> u32` function (write `a:u32 + b`). `let i = 0` is an `i32` whatever it is used with later (write `let i: u32 = 0`), and `1 << n` is an `i32` shift (write `1:u32 << n`). `~7` is the number -8, no bit pattern: `x & ~7` on a `u32` is an `i64`, so write the mask typed, `x & ~7:u32`.
- **`def` vs `data`:** `def` is a compile-time constant with no memory (`def size = 64`). `data buf = mut [0:u8; 64]` reserves memory and names a pointer to it.
- **Returns:** write `func inc(x: u32) -> u32 => x + 1` or `func inc(x: u32) -> u32 { return x + 1 }`. With unnamed results, every path through a block must return or stop. In `-> (q: u32, r: u32)`, assign both locals before a bare `return` or the end of the block, or return `(a, b)` directly. A single `-> (q: u32)` returns a `u32`.
- **Lifting a helper or writing a lambda:** there are no lambdas, but a function declared in a body shares the variables of the function around it: after `func near(x: i32) -> bool => abs(x - c) < 8`, call `near(a)`. It costs what the lifted helper with extra parameters would, so no need to pass `c` by hand or move it to a global. It is only called: a comptime function parameter, as in `xs.sort(ascending)`, takes a function declared at module level.
- **`0 as *T`** is an error, as a plain pointer is never 0. A global that init sets before anything reads it has no value, `global gen: *mut Rng`, and `encantis test` traps where a test reads it first. Where there may be no pointer, write `?*T` and `none`; an empty slice is `&[]`.

### Syntax from other languages

Each of these is a syntax error whose message says what to write:

| Wrong | Right |
|-------|-------|
| `let mut x = 0` | `let x = 0`: every `let` can be assigned |
| `let N = 5`, `func f(N: u32)` | `let n = 5`, `func f(n: u32)`: a capitalised name is a type's |
| `let data = ...`, `func f(in: u32)`, `func set(...)` | another name: `data`, `in`, `set`, `type`, `memory`, ... are keywords |
| `*p = v`, `let x = *p` | `p.* = v`, `let x = p.*` |
| `func sqrt(x: f64) -> f64` with no body | a body, `{ ... }` or `=> expr`; builtins (`sqrt`, `abs`, `min`, `max`, `popcnt`, ...) need no declaration, and a host's function is imported |
| `if let &a = &buf[i]` | `if let a = &buf[i]`, then `a.*` reads or writes the element |

## Tools reference

| Command | Purpose |
|---------|---------|
| `check <file> [--json]` | Parse + typecheck (resolves imports) |
| `compile <file> [-o out]` | Emit WAT |
| `wasm <file> [-o out]` | Emit WASM binary, without `-o` next to the source |
| `hover <file>:<line>:<name>` | Show type info |
| `definition <file>:<line>:<name>` | Go to definition |
| `references <file>:<line>:<name>` | Find all uses, across the files of the repository (or folder) that holds the file |
| `rename <file>:<line>:<name>` | All locations for rename, in the same files; writes none |
| `symbols <file\|dir>` | List declarations |
| `signature <file>:<line>:<name>` | Function signature |
| `fmt <files...> [--check]` | Auto-format |
| `ast <file> [-o out]` | Dump AST as JSON |
| `lsp` | Language server on stdin and stdout (for an editor or an agent's LSP client) |

All query commands support `--json` for structured output.
