# Design note: the facts that would place a program's addresses

**Status:** not decided. Written on the 28th of December 2026, after the comparison with Blood, from Monkey Fist at commit `3ca9232` checked with Encantis 0.9.1. It records what one real program does where the compiler can't place an address, and the fact that would let it. The features it points at are questions in the tracker, none of them decided: [#816](https://github.com/creationix/encantis/issues/816), [#817](https://github.com/creationix/encantis/issues/817), [#818](https://github.com/creationix/encantis/issues/818), [#819](https://github.com/creationix/encantis/issues/819), [#820](https://github.com/creationix/encantis/issues/820), [#789](https://github.com/creationix/encantis/issues/789), [#790](https://github.com/creationix/encantis/issues/790) and [#808](https://github.com/creationix/encantis/issues/808). The rule every such fact should obey is [#806](https://github.com/creationix/encantis/issues/806): refuse only what is certainly wrong.

## Why this matters

A module built for a native app has no engine to bound its loads and stores. Monkey Fist's library is built with `--checks bounds`, a comparison before every load and store, because an app owns its signal handlers and can't use guard pages. If the compiler could place every address itself, that check would be needed only where it can't.

Monkey Fist gets close by hand. It keeps its bounds, and writes each one in a comment beside the raw pointer it indexes:

```ents
let h = path.ptr[path.len - 1]  // unchecked: len >= 2
let pick = cells.ptr[rng.below(cells.len as i32)]  // unchecked: below(n) < n
let b = make(board, cells.ptr[k])  // unchecked: k < cells.len
```

In each the programmer has a proof, and the language has no place to hold it. This note lists the kinds of proof Monkey Fist writes, and what each would need.

## What the compiler places today

An address is *placed* when the compiler knows it lies inside the module's memory. These are placed, with no check at run time:

- `data` and globals;
- a field through a pointer the compiler placed, and an element at a constant index;
- an index into a slice or a `*[N]T` that a comparison, a loop, a mask or a ranged type has proven;
- a pointer or slice the host gives, checked once where it comes in.

A raw pointer, `[*]T`, is never placed: an index into it and arithmetic on it check nothing, by design, because hand-written WAT does both. So is a length stated by hand, as `(p, n)`.

## Monkey Fist, counted

Outside its tests, Monkey Fist's own code has 116 sites that index a raw pointer. The count is by the type of what is indexed, read with `encantis hover`, so it doesn't depend on how a line is spelled.

| What is indexed | Sites | Where the bound is |
|---|--:|---|
| A slice's `.ptr` | 28 | The slice's own length, in most cases |
| A vector's own `.ptr` field | 21 | The vector's `len` or `cap` field, in memory |
| A fixed array's `.ptr` | 3 | A constant |
| A struct field of type `[*]mut T` | 64 | A neighbouring field, usually `n` or `area` |

Besides these, `part(p, lo, hi)` is called 13 times. It makes a slice from a raw pointer and two indexes, so its length is stated rather than placed. A few casts from an integer to a pointer are at the host's edge, and the rest are in the allocator itself.

## The kinds of proof, and the fact each needs

The 28 sites on slices fall into seven kinds, which account for 26 of them. The other two index a plan that a replay filled, whose length is a count kept elsewhere, so they belong with the vectors below. The 21 sites on vectors and the 64 on struct fields are one kind each.

### 1. The length is compared, but after a cast: 10 sites

```ents
let total = track.len as i32
let p = o + length
while p < total && occupied[track.ptr[p]] < 0 {  // unchecked: p < total
```

The bound is the slice's own length, which a comparison proves today, except that the program compares with the length after casting it to `i32`. Monkey Fist's indexes are often `i32` and its lengths `u32`, so this is how it writes them. The same proof without the cast is accepted.

**Needed:** a comparison with `len as i32` should prove an index, as one with `len` does (#819).

### 2. The bound is a function's promise: 2 sites

```ents
export func one_of(comptime T: type, r: *mut Rng, xs: []T) -> T => xs.ptr[r.below(xs.len as i32)]
```

`below` returns a value below its argument. That is true of the function and of nothing the caller can see.

**Needed:** a bound on a function's result relative to its parameters, proven in the body and a fact at the call (#817).

### 3. Two slices have equal lengths: 2 sites

```ents
func eq(a: []?[]Pt, b: []?[]Pt) -> bool {
  return false when a.len != b.len
  for i, p in a {
    let q = b.ptr[i]  // unchecked: b.len == a.len
```

The comparison of the two lengths says that an index into `a` is an index into `b`, and the checker keeps no such relation between two values.

**Needed:** an open proof gap (#790).

### 4. An index that starts in range and only goes down: 1 site

```ents
let i = xs.len
while i > 0 {
  i -= 1
  v.push(xs.ptr[i])
}
```

**Needed:** an open proof gap (#789).

### 5. A loop bounded by the smaller of two values: 1 site

```ents
for k in min(count, cells.len) {
  let b = make(board, cells.ptr[k])  // unchecked: k < cells.len
```

**Needed:** `min` should give its result the tighter of its two ranges, so the loop's counter is below `cells.len` (#818).

### 6. A range whose start is a computed offset: 5 sites

```ents
// The rest of a rope, from a cell to its end.
for c in track.ptr[(o + b.lengths[i]) as u32..track.len] {

// A slice of the first few, at a running offset, with lengths from another slice.
out[i] = if l == 0 { none } else { pts.ptr[at..at + l as u32] }
```

The first is the rest of a rope from a cell to its end: the offset comes from another array, and the end is the slice's length. The second walks a slice with a running total and lengths from another slice. Both need the checker to relate a sum to a length: `o + l <= len` where `o` and `l` are values read from memory, and `at + l <= pts.len` where the total of the lengths has no bound of its own.

**Needed:** the comparison with a cast length (#819) for the end, and a way to relate a sum of values read from memory to a length (#820). The simplest answer today is a checked range, `?? &[]`, which compiles to one comparison. Whether a proof can do it is open.

### 7. The last elements, with no comparison in the function: 5 sites

```ents
export func head_dir(path: []i32) -> (dx: i32, dy: i32) {
  let h = path.ptr[path.len - 1]
```

The caller promises that a path has two cells. Another copy of the same function in Monkey Fist has `assert path.len >= 2`, and its indexes the slice, proven since 0.9.1.

**Needed:** no change in the language. The assert is a check the function would run on every call, which is a choice for its owner.

### Constant tables, indexed by a value the callers keep in range: 3 sites

```ents
func dx_of(d: i32) -> i32 => dir_x.ptr[d]
let kind = if aim && k == 0 { AtMirror } else { kinds.ptr[row * 8 + k] }
```

A ranged parameter, `d: u32#4`, would prove the first today, and each caller would then have to show it. The second's index is a row and a column that a loop bounds.

**Needed:** no change in the language. It is a choice between a ranged parameter and the raw pointer.

### The bound is another field, or a vector's own: 87 sites

```ents
while q < queue.len {
  let node = queue.ptr[q]  // queue: *mut Vec(Node); len is a field of the vector

let node = b.offsets[i]     // b.offsets: [*]mut i32, reaching b.n elements
```

A vector's `ptr`, `len` and `cap` are fields in memory, and so are the board's arrays: `offsets`, `tracks`, `lengths` and the rest are `[*]mut T` fields whose length is a neighbouring field. A slice can't be used for either. `queue.items()` doesn't stay valid across the pushes of the loop that indexes it, and a `[]mut T` field would cost four more bytes in memory and a register for each array.

**Needed:** a bound on a raw pointer, stated once and kept as a fact, with nothing stored (#816). For a vector it would be the vector's own `len` or `cap`; for the board's arrays the field beside them.

### A slice from a raw pointer and two indexes: 13 calls

```ents
export inline func part(p: [*]i32, lo: i32, hi: i32) -> []i32 => p[lo as u32..hi as u32]
```

The result is a slice whose length is right if `p` reaches `hi` elements. Nothing checks that, and every index proven against the slice afterwards is proven against a length that was stated.

**Needed:** either #816, a bound for `p` that the range is checked against in the proof, or #808, one comparison when the slice is made.

## What needs no change in the language

Six sites were rewritten in the proven form on Monkey Fist's `main`, and the release module is the same bytes. Of its 276 functions, 275 are identical to the previous build. Three small functions built on their own came out the same too, with the raw-pointer form and the proven form:

| Function | Bytes, either form |
|---|--:|
| `dir_x.ptr[d & 3]` and `dir_x[d & 3]` | 73 |
| `path.ptr[path.len - 1]` and `path[path.len - 1]`, after `assert path.len >= 2` | 113 |
| A loop over `xs.len` that sums `xs.ptr[i]` and `xs[i]` | 129 |

So a site whose bound is a slice's own length, compared without a cast, or a constant, can be written in the proven form today, and nothing is paid for it. What remains is everything listed above.

## What should stay raw

- **The host's edge.** Monkey Fist's entry points take a raw pointer and a count from the host and make a slice of them. The host is checked once where it comes in, which is the price of trusting it, and a slice there is a choice for the interface.
- **The allocator.** `lib/stack.ents` turns an integer into an address because an address is what it hands out.
- **An escape on purpose.** Hand-written WAT indexes a raw pointer and casts an integer to one, and a language that can't isn't a better wasm.

These belong on the report of #801, so that a reader knows where a module trusts something. They aren't mistakes.

## How such a fact should behave

Each of the facts above would join the proofs the checker already keeps for an index, and should follow their rules:

- **Nothing is stored.** Not a byte in the module, not a field, not a parameter.
- **It proves an index and nothing else.** A proven index is the load or the store alone.
- **It ends as the index proofs end:** when the bound is assigned again, and on a write to memory that could have changed it.
- **It refuses nothing that is right.** A site without the fact is unchecked as it is today. A fact is something a program asks for by writing it.

## Open questions

1. **Where does a fact for a raw pointer come from?** A comparison the program wrote, as for an index; a statement that says so, as a stated length does; or both.
2. **Does it travel?** A slice carries its length through a register struct and a call. A fact kept for a local would end at the function.
3. **Can a range be proven by a fact**, so that `way.ptr[0..gap]` needs no `??`, when `gap` is proven below the bound?
4. **What does a result's bound look like in a signature**, and is it refused on an export, as a precondition may be?
