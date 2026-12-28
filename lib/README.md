# lib

Small helpers written in Encantis. They're plain source files: import them by relative path, or copy them next to your program.

- `io.ents` (on `wasi.ents`) and `text.ents` are for programs that read text and print results (Advent of Code style). They don't allocate: input goes into a buffer you provide, and parsing returns slices of it.
- `stack.ents`, `vec.ents`, `set.ents`, `map.ents` and `sort.ents` are generic containers, for any element or key type, on a bump stack. Each element type is its own copy of the functions that use it, so a container costs what the same code written for that one type would.
- `fixedvec.ents`, `ring.ents` and `bits.ents` (with `fixedalloc.ents` to allocate the first two on the stack) are containers of a fixed capacity, which is in their type (a comptime value parameter, reference 8.7): `FixedVec(8, u32)`, `Ring(8, u32)`, a bitset over a `*mut [4]u32`. Every index into them is proven by the capacity and compiles to a plain load or store. Each capacity is its own copy of the functions, as each element type is.

## io.ents

Standard input and output over WASI, for programs run with `encantis run`.

| Function | What it does |
| --- | --- |
| `read_all(buf: []mut u8) -> []u8` | Reads all of stdin into `buf`, returns the filled part |
| `print(s: []u8)`, `println(s: []u8)` | Writes `s` (and a newline) to stdout |
| `print_u64(n: u64)`, `print_i64(n: i64)` | Writes a number and a newline |

## wasi.ents

Each WASI call `io.ents` uses, wrapped once: it takes slices and returns what the call wrote back beside WASI's error code, a `u16` (0 for none). The iovecs WASI reads are `extern` structs, laid out as C lays them out.

| Function | What it does |
| --- | --- |
| `read(fd: u32, buf: []mut u8) -> (n: u32, err: u16)` | Reads from `fd` into `buf` |
| `write(fd: u32, bytes: []u8) -> (n: u32, err: u16)` | Writes `bytes` to `fd`; `n` may be fewer |
| `exit(code: u32)` | Ends the program |

## text.ents

| Function | What it does |
| --- | --- |
| `eq(a, b) -> bool`, `starts_with(s, prefix) -> bool` | Compare bytes |
| `index_of(s, c) -> u32` | First index of byte `c`, or `s.len` |
| `split_once(s, c) -> (head, rest)` | Split at the first `c` |
| `next_line(s) -> (line, rest)` | The first line (without `\n`) and what follows |
| `skip_spaces(s) -> []u8` | `s` without leading spaces |
| `parse_u64(s) -> (value, rest, ok)`, `parse_i64(...)` | A decimal number after any spaces, and what follows it |

## stack.ents

A bump stack of 256 KiB. Nothing is freed one by one: a scope takes a mark and resets to it, and `defer` does that on every way out.

| Function | What it does |
| --- | --- |
| `mark() -> u32`, `reset(m: u32)` | The top of the stack, and freeing everything allocated since (reset traps for an address above the top, as the mark of an inner scope is once an outer one is reset, or below the stack) |
| `alloc(n: u32) -> u32`, `zeroed(n: u32) -> u32` | `n` bytes, 8-byte aligned (zeroed: all zero). Traps when they do not fit, for any `n` |
| `alloc_one(T) -> *mut T`, `zeroed_one(T) -> *mut T` | Room for one `T`, such as `zeroed_one([4]i32)`. Inline: the call of `alloc` or `zeroed` |
| `alloc_n(T, n) -> []mut T`, `zeroed_n(T, n) -> []mut T` | Room for `n` of them. Traps when they do not fit, also when their bytes are more than a `u32` counts |
| `extend(n: u32) -> u32` | `n` more bytes right after the top. Traps when they do not fit |
| `checks_on() -> u32`, `all_freed(start: u32)` | For tests, below |

Free with these two lines, at the start of what allocates: the second runs on every way out.

```text
let scope = mark()
defer reset(scope)
```

What a scope frees is everything allocated since its mark, wherever in the program it was allocated. So a container of an outer scope that grows inside an inner one moves its storage into the inner scope's memory, and loses it at the reset: a `Vec` that a push grows there does (`vec.ents`, below). Give such a container its room before the mark.

Freed memory keeps what it held until it is allocated again, so a program that reads it often seems to work. In a test, turn the checks on:

```text
test "walks" {
  let start = checks_on()
  defer all_freed(start)
  assert walk(16) == 16
}
```

- `checks_on()` fills the free part of the stack with junk, and from then on `reset` does so with what it frees, to the last test of the file (its tests share one instance). What reads freed memory, or takes `alloc`'s bytes for zeros, finds junk: every `u16` is `0x7FF0`, every `u32` `0x7FF07FF0`, which is far past the end of memory as an address, a length or an index, and every float NaN. It gives the mark, so a test with a scope of its own writes `let scope = checks_on()` for `let scope = mark()`.
- `all_freed(start)` asserts that the stack is back where it was. If not, the test fails at `assert mark() == start` in `lib/stack.ents`: something it called left a scope open.

They find only what a test runs, and only while the memory is free. They miss a read of memory that was freed and allocated again (it holds new, valid data), a write to freed memory, and a read whose junk changes nothing the test asserts. A test that traps runs no `defer`: what it took stays taken, and the next test takes a start of its own.

A release build (`--release`, or `-O`) has no trace of them, and the default build about 75 bytes. The stack's own file is the exception, when it is the one built: don't put your program's host exports in your copy of it, as `checks_on` is then exported to the host too, and stays.

Only `data` declares a writable cell: memory a function needs afresh on each call, or sized by a comptime parameter, comes from here (`zeroed_one([n]u8)`, or a slice of `n` elements, `zeroed_n(u64, n)`).

## vec.ents

`Vec(T)` is `(ptr: [*]mut T, len: u32, cap: u32)`, used through the `*mut Vec(T)` that `vec` returns.

| Function | What it does |
| --- | --- |
| `vec(T, cap) -> *mut Vec(T)` | An empty Vec with room for `cap` |
| `v.push(x)`, `v.pop() -> T`, `v.last() -> T` | At the end. One at the top of the stack grows in place; any other is copied |
| `v.reserve(n)` | Makes room for `n` more, so that the next `n` are pushed without allocating |
| `v.push_within(x) -> bool` | At the end, if there is room; never allocates, and false when it is full |
| `v.items() -> []T`, `v.items_mut() -> []mut T` | The elements, until the next push or reserve, which may move them |
| `v.clear()` | Empties it |

A `push` that grows the Vec allocates at the top of the stack, in the innermost open scope, in place or by copying. So a Vec of an outer scope that a push grows inside an inner one keeps its header after that scope's reset, and points into memory that is freed and used again: every element is lost where it was copied, and the new ones where it was extended. A Vec that will be pushed to inside a scope needs its room before the mark: `vec(T, cap)` with room for all it will hold, or `v.reserve(n)`. In the scope, `assert v.push_within(x)` traps where that was not enough, where `push` would allocate.

An element that is a fixed array lies in place (reference 2.5): `Vec([3]i32)` holds rows of three, 12 bytes each, and pushes a `[3]i32`; so does a struct with an array field, `Vec((cells: [3]i32))`. For pointers to rows that lie elsewhere, say so: `Vec(*[3]i32)`.

## fixedvec.ents

`FixedVec(n, T)` is `(len: u32#(n + 1), buf: *mut [n]T)`: at most `n` elements, never grown or copied. The length reaches `n` when it is full, so `return false when i >= n` leaves `i` below `n` and the store needs no check.

| Function | What it does |
| --- | --- |
| `fixedvec(n, T) -> *mut FixedVec(n, T)` | In `fixedalloc.ents`: an empty one, the header and the `n` elements in one allocation on the stack. Or lay one out yourself: `data cells = mut [0:u32; 8]` and `data v: *mut FixedVec(8, u32) = mut (0, cells)` |
| `v.push(x) -> bool` | At the end; false, with nothing changed, when it is full |
| `v.pop() -> T`, `v.last() -> T` | At the end. Traps when there is none |
| `v.items() -> []T`, `v.items_mut() -> []mut T` | The elements |
| `v.clear()`, `v.full() -> bool` | Empties it; whether it is full |

The names are `vec.ents`' own. A module's generics have names of their own, so a module that imports both renames one on import: `"push" func fixed_push(comptime n: u32, comptime T: type, v: *mut FixedVec(n, T), x: T) -> bool`, called as `v.fixed_push(x)` ([`examples/containers/fixed.ents`](../examples/containers/fixed.ents)). The elements are in `buf`, not `items`: a field wins over a function of its name. As for a Vec, an element that is a fixed array, or a struct with an array field, lies in place in `buf`.

## ring.ents

`Ring(n, T)` is `(head: u32#n, count: u32, items: *mut [n]T)`: the last `n` elements of a stream. When it is full, a push takes the oldest one's place.

| Function | What it does |
| --- | --- |
| `ring(n, T) -> *mut Ring(n, T)` | In `fixedalloc.ents`: an empty one, in one allocation on the stack. Or lay one out yourself: `data log: *mut Ring(8, u32) = mut (0, 0, cells)` |
| `r.push(x)` | After the newest; when full, in the oldest one's place |
| `r.oldest(i) -> T`, `r.newest() -> T`, `r.count` | The `i`-th oldest (`i: u32#n`); the newest (traps when there is none); how many it holds |
| `r.clear()` | Empties it |

Where an element goes is `(head + i) % n`, a `u32#n`: a remainder by a constant, one `and` after wasm-opt when `n` is a power of two. `n` is at most 2^31 (`comptime n: u32#2147483649`), so that `head + count`, below `2n`, is a `u32` and never wraps.

## fixedalloc.ents

`fixedvec(n, T) -> *mut FixedVec(n, T)` and `ring(n, T) -> *mut Ring(n, T)`: an empty `FixedVec` or `Ring`, the header and the `n` elements in one allocation on the stack of `stack.ents`, the elements at the next multiple of 8 after the header, so aligned for any `T`. They are in a file of their own so that `fixedvec.ents` and `ring.ents` import nothing: a program that holds its containers elsewhere (in `data`, or in memory of its own) gets none of the stack.

## bits.ents

A bitset of `w * 32` bits over a `*mut [w]u32`, such as `data seen = mut [0:u32; 4]`. The words decide `w`, so `seen.set_bit(k & 127)` needs nothing written.

| Function | What it does |
| --- | --- |
| `b.set_bit(i)`, `b.clear_bit(i)` | Sets or clears bit `i`, a `u32#(w * 32)` |
| `b.has_bit(i) -> bool` | Whether bit `i` is set |
| `b.count_bits() -> u32` | How many are set |

`set` is a keyword, hence `set_bit`.

## set.ents and map.ents

`Set(K, hash, eq)` and `Map(K, V, hash, eq)` hash with open addressing and double when half full.

| Function | What it does |
| --- | --- |
| `hashset(K, bits, hash, eq) -> *mut Set(K, hash, eq)` | An empty set of 2^bits slots to start with |
| `s.add(k) -> bool`, `s.has(k) -> bool`, `s.count` | Add (true where `k` is new), test, count |
| `map(K, V, bits, hash, eq) -> *mut Map(K, V, hash, eq)` | An empty map |
| `m.insert(k, v) -> bool` | Set `k`'s value (true where `k` is new) |
| `m.lookup(k) -> ?*mut V`, `m.get_or(k, fallback) -> V` | `k`'s value, to change in place or to read |

A set or a map doubles its table on the add or insert that would make it more than half full, and the new table is allocated in the innermost open scope. So one of an outer scope that doubles inside an inner one keeps its header after that scope's reset, and points into memory that is freed and used again, as a `Vec` does when a push grows it. One that will grow inside a scope needs its table before the mark: a table of `2^bits` slots holds `2^(bits - 1)` keys without doubling.

`hash: (K) -> u32` and `eq: (K, K) -> bool` are comptime function parameters of the set's and the map's type: the names of the functions that hash and compare a key, from any module, given once where the set or map is made. Every operation finds them in the type, and a set made with one pair cannot be used with another. Each pair is its own copy of the functions, which call it directly. `set.ents` has them for `u32`, `u64`, `i32`, `i64`, `[]u8` and `[]u32` (`hash_u32`, `eq_u32`, ..., `hash_bytes`, `eq_bytes`, `hash_words`, `eq_words`). For a key type of your own, write them anywhere:

```text
type Cell = (x: i32, y: i32)
func hash_cell(c: Cell) -> u32 => ((c.x * 73856093) ^ (c.y * 19349663)) as u32
func eq_cell(a: Cell, b: Cell) -> bool => a.x == b.x && a.y == b.y

let seen = hashset(Cell, 4, hash_cell, eq_cell)
seen.add(c)
```

## sort.ents

| Function | What it does |
| --- | --- |
| `xs.sort(before)` | Sorts `xs: []mut T` in place, stably. `before(a, b)` says `a` comes first |
| `xs.is_sorted(before) -> bool` | Whether it is sorted |
| `xs.lower_bound(x, before) -> u32` | Where `x` goes in sorted `xs` |

`before` is a comptime function parameter: the name of a function, from any module. Each comparator is its own copy of `sort`, which calls it directly.

## What a program gets of them

A generic is in the program only for the types it is used with, and one the program never uses is not there at all. The ordinary functions and the data of a module are in every program that imports it, used or not, as for any module: `set.ents` brings its twelve `hash_*` and `eq_*` functions (and `map.ents`, which imports them, those too), `sort.ents` the four small comparators its tests use, and `stack.ents` (which `vec.ents`, `set.ents` and `map.ents` import) its 256 KiB and six functions (of which a release build keeps what is used, and no trace of the checks). `fixedvec.ents`, `ring.ents` and `bits.ents` hold generics only and import nothing, so a program pays for the instances it uses of them and nothing else; what their tests use is declared inside the tests.

## Using them

Source imports list the functions they use, with their signatures:

```ents
import "../lib/io" (
  "read_all" func read_all(buf: []mut u8) -> []u8
  "print_u64" func print_u64(n: u64)
)
import "../lib/text" (
  "next_line" func next_line(s: []u8) -> (line: []u8, rest: []u8)
)

export memory

data input = mut [0:u8; 65536]

export "_start" func main() {
  let text = read_all(input)
  // ...
}
```

`examples/aoc/day1.ents` is a complete program: `encantis run examples/aoc/day1.ents < input.txt`.

The generics of the containers are imported with their signatures too, and a generic type as the function it is:

```text
import "../lib/stack" (
  "mark" func mark() -> u32
  "reset" func reset(m: u32)
)
import "../lib/vec" (
  "Vec" func Vec(comptime T: type) -> type
  "vec" func vec(comptime T: type, cap: u32) -> *mut Vec(T)
  "push" func push(comptime T: type, v: *mut Vec(T), x: T)
  "items" func items(comptime T: type, v: *Vec(T)) -> []T
)

export func total(n: u32) -> (sum: u32) {
  let scope = mark()
  defer reset(scope)
  let v = vec(u32, 16)
  for i in n {
    v.push(i)
  }
  sum = 0
  for x in v.items() {
    sum += x
  }
}
```

`examples/containers/main.ents` uses the Vec, Set, Map and sort with a cell type of its own, and `examples/containers/fixed.ents` uses FixedVec, Ring and the bitset.
