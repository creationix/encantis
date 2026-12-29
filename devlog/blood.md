---
kind: Comparison
date: 27 December 2026
description: Blood and Encantis both compile to WebAssembly and neither has a garbage collector. What each language is for, how Blood checks ownership, where Encantis's memory safety stands, and when to choose which.
image: /site/share.png
---
# Encantis and Blood

[Blood](https://blood-lang.org/) is a systems language from Anomaly, the company behind OpenCode. Kit Langton opened the repository on 12 December 2026 and published it on 22 December. The compiler is written in Blood, compiles through LLVM, and targets native code and WebAssembly. It has no garbage collector, and it checks ownership without lifetime annotations. The current release, as of 27 December, is 0.0.25. Blood is MIT licensed, early pre-alpha, and says so: the ownership checker still accepts some unsafe programs, and its cryptography and TLS are unaudited.

Encantis also compiles to WebAssembly, also has no garbage collector, and also keeps a capturing function from escaping. Those shared facts are why the two get compared. They are different languages, and one does not replace the other.

The short answer: choose Blood to write a program, and Encantis to write a module. Blood is a general-purpose language, with WebAssembly as one target. Encantis is a better wasm: the module you would have written by hand, with types, slices, and proofs the compiler can see.

## Two jobs

A wasm module is a small machine. It has functions, a few kinds of number, one linear memory, and imports and exports that connect it to a host. Encantis is built from that machine up. Each type is a few wasm values. Each operator is the instruction its types pick. A struct in a variable is its fields, in registers. A slice is an address and a length. What a line costs is plain from the line, and [`encantis compile`](../docs/encantis.md#tools) prints the WebAssembly text.

Blood asks a different question: how do you write a whole program, with strings, vectors, files, and tasks, and have the compiler refuse a use after free? Its answer is ownership, in Rust's sense, without `'a`. A value has one owner. A view borrows. A call says whether it reads, writes, or takes the value. The checker infers where each borrow came from.

| | Encantis | Blood |
|---|---|---|
| Aim | The wasm module you would write by hand | A fast language for building anything |
| Output | WebAssembly, written as WAT, then a binary | Native code and WebAssembly, through LLVM |
| Toolchain | One self-contained `encantis` binary, with binaryen built in | Clang, and `wasm-ld` for a WebAssembly build |
| Runtime | None. No allocator, no collector, no start-up code the source did not ask for | A runtime: allocation, frees, and on wasm `blood_alloc` / `blood_free` |
| Values | Copies in registers. A struct is its fields | Owners, borrows, and moves. A `str` or `Vec` is freed by its owner |
| A string | A slice: an address and a length, 8 bytes, over bytes in memory | 24 bytes: a pointer, a length, and a capacity, with up to 23 bytes held inside |
| Types | Structural, with compile-time parameters and no traits | Nominal, in packages, with traits and `@derive` |
| Memory | The program puts bytes in linear memory: `data`, or a library allocator | A heap the language manages, plus arenas |
| Safety the compiler adds | Const pointers, bounds, ranges, brands, host checks | Ownership, loans, linear resources, gated `unsafe` |
| Overflow | Wraps, as wasm's `i32.add` does | Traps, unless the function asks to wrap |
| Preconditions | Ranged types such as `u32#16`, checked when the program is compiled | `requires` and `ensures`, checked while the program runs |
| Effects | None. A module's world is what it imports | A function lists the services it needs and the errors it raises |
| Concurrency | None in the language. A module runs on one thread | Structured tasks. A WebAssembly build runs one thread |
| Tests | Inline `test` blocks, and junk in freed memory during a test | Inline tests, generated inputs that shrink, and a model checker |
| SIMD | Not in the language yet | SIMD128 on by default in a WebAssembly build |
| Library | Small, in the repository: text, a bump stack, containers | Batteries: UI, HTTP, SQL, crypto, and more |
| Status | Pre-1.0, Encantis 0.9.1 | Early pre-alpha, Blood 0.0.25 |

The memory row is the divide. Blood's answer to "who frees this?" is an owner. Encantis's answer is that the language frees nothing: a program reserves memory with `data`, or takes it from a stack that a function marks and returns to. That is a weaker promise than Blood's, and a much cheaper one.

People are already writing applications in Blood. [BLOOM](https://github.com/R44VC0RP/bloom) is Doom's shareware episode in one Blood file, a 34,692-byte WebAssembly engine. There is also an office suite and an unofficial AWS SDK. Those programs want a language with a heap, a library, and a checker that tracks owners. A wasm core wants something else.

## The same function, written in both

Here is the greatest common divisor in Blood:

```blood
@export("f")
pub fn f(a: u32, b: u32) -> u32 {
    let x = a
    let y = b
    while y != 0 {
        let t = x % y
        x = y
        y = t
    }
    x
}
```

And in Encantis:

<!-- spec:begin compile -->

```ents
export "f" func gcd(a: u32, b: u32) -> u32 {
  while b != 0 { (a, b) = (b, a % b) }
  return a
}

test "gcd" {
  assert gcd(12, 18) == 6
  assert gcd(7, 0) == 7
}
```

<!-- spec:end -->

The loop that comes out is the same shape: a test, a remainder, and a branch. What differs is what comes with the module. These are whole modules, built on 27 December 2026 with Blood 0.0.25 (`blood build --target wasm32 --emit cdylib --opt z`) and Encantis 0.9.1 (`encantis wasm --release`):

| Program | Blood | Blood, runtime exports removed | Encantis |
|---|--:|--:|--:|
| `gcd` | 1,792 | 102 | 55 |
| Sum a slice of `u32` | 1,936 | 227 | 125 |
| Count each byte | 2,152 | 318 | 145 |
| Fill a scratch array with 2 and sum it | 6,174 | 4,439 | 228 |

A Blood module built for JavaScript also exports an allocator and a record of the last trap. [Blood issue 8621](https://github.com/anomalyco/blood/issues/8621) reports that a module with one scalar export, built with Blood 0.0.24, still keeps `blood_alloc`, `blood_free`, and the trap pointer: 1,855 bytes, and 86 without them. The `gcd` row above is Blood 0.0.25, and it is 1,792 bytes. The middle column is an estimate of the module without those exports: they, and `__wasm_call_ctors`, were removed, and `wasm-opt -Oz` was run on what remained. Blood does not offer that build. In every row but the first, Blood's functions were told to wrap on overflow, as Encantis does. The count row is not the same table: Blood indexes a slice of `u32`, checked at each index, and Encantis writes a `*[256]u32`, which a `u8` cannot miss. The last row compares two allocators as much as two languages. Blood's arena can grow, and Encantis's library stack is a fixed 256 KiB. Encantis's `gcd` exports no memory. Each Blood module does.

Blood's own [benchmark](https://github.com/anomalyco/blood/blob/dev/bench/wasm/README.md#size) of six real workloads, measured 22 December with Blood 0.0.18, is 25% to 27% smaller than the matching Rust build after gzip. The same table puts that Blood module at 52,093 bytes gzipped, after `--opt z` and `wasm-opt -Oz`. That compares Blood with Rust, on those six programs. It is not a comparison with Encantis.

Size matters when the module is the loop and you want to read all of it. [Lantern](../examples/browser/)'s release wasm is 6,810 bytes, 3,351 gzipped. The [SHA-256](../examples/crypto/sha256/) example is 1,174 bytes in a release build, 921 gzipped. [Monkey Fist](monkey-fist)'s level generator is 32.5 KB compressed, one module for every browser. The 52 KB figure above is a sense of scale beside those, not a ratio.

## Both numbers back

Blood's own home page uses this function to show a view with no lifetime written on it:

```blood
fn longer(x: str, y: str) -> view str {
    if x.len() >= y.len() { x } else { y }
}
```

`longer("Blood", "Encantis")` returns a view of the longer string. Move either string before the last use of the result and Blood refuses the move. No copy, and no lifetime annotation.

The Encantis version returns a slice of bytes:

<!-- spec:begin compile -->

```ents
export memory

export func longer(a: []u8, b: []u8) -> []u8 =>
  if a.len >= b.len { a } else { b }
```

<!-- spec:end -->

A slice is two numbers, an address and a length. Encantis returns both, because WebAssembly can [return two values](../docs/encantis.md#what-the-host-sees). In Blood 0.0.25 an exported function can take a slice and cannot return one. The [FFI guide](https://github.com/anomalyco/blood/blob/v0.0.25/docs/guide/ffi.md) says to return a pointer and write the length through an out-parameter, or to pack both numbers into a `u64`. That is the C calling convention. Encantis gives the wasm call its own shape: four `i32` parameters in, two `i32` results out.

With `Blood` at byte 16 and `Encantis` at byte 21, the host call is:

```js
const { memory, longer } = instance.exports
const [ptr, len] = longer(16, 5, 21, 8)  // [21, 8]
const winner = new Uint8Array(memory.buffer, ptr, len)
```

Encantis 0.9.1 with `--release` writes that module in 134 bytes, including the checks that both input slices lie in memory. The result still points at the original eight bytes. The host can overwrite them without calling `longer` again:

```js
winner.set(new TextEncoder().encode("COBOL-85"))
new TextDecoder().decode(winner)  // "COBOL-85"
```

Neither compiler controls what JavaScript writes into exported memory. The same aliasing is available inside Encantis. A returned slice is an address and a length. If those bytes are still the caller's, or still the module's, a later write changes what the slice shows.

<style>
.longer-demo { padding: 1rem 1.2rem; border: 1px solid var(--rule); border-radius: 10px; background: var(--sheet); font: 0.9rem/1.5 var(--sans); }
.longer-demo p { margin: 0 0 0.8rem; }
.longer-demo .bytes { display: grid; grid-template-columns: repeat(13, minmax(0, 1fr)); gap: 3px; margin-bottom: 0.8rem; text-align: center; font-family: var(--mono); }
.longer-demo small { display: block; color: var(--muted); font-size: 0.65rem; }
.longer-demo .bytes span { display: block; padding: 0.4em 0; border-radius: 4px; background: var(--wash); }
.longer-demo .won span { background: var(--accent); color: var(--paper); }
.longer-demo .note { margin: 0.8rem 0 0; color: var(--muted); }
</style>
<figure class="longer-demo" id="longer-demo" hidden>
  <p>The 134-byte module, running in this page: <code id="longer-call"></code> gives <code id="longer-pair"></code></p>
  <div class="bytes" id="longer-bytes" aria-hidden="true"></div>
  <p>Winner: <strong id="longer-name"></strong></p>
  <p>
    <button type="button" class="button" id="longer-swap">Reverse arguments</button>
    <button type="button" class="button primary" id="longer-overwrite">Overwrite winner</button>
  </p>
  <p class="note" id="longer-status">The result is a view of bytes already in memory.</p>
</figure>
<script type="module">
const hex = "0061736d01000000010f026000027f7f60047f7f7f7f027f7f030201010503010001071302066d656d6f72790200066c6f6e67657200000a4d014b002000452001410047712000ad2001ad7c3f00ad42108656720440000b2002452003410047712002ad2003ad7c3f00ad42108656720440000b200120034f04002000200105200220030b0b"
const binary = Uint8Array.from(hex.match(/../g), (s) => parseInt(s, 16))
const { instance } = await WebAssembly.instantiate(binary, {})
const { memory, longer } = instance.exports
const enc = new TextEncoder(), dec = new TextDecoder()
const row = new Uint8Array(memory.buffer, 16, 13)
row.set(enc.encode("BloodEncantis"))
let flipped = false, changed = false, winner
const call = document.getElementById("longer-call")
const pair = document.getElementById("longer-pair")
const name = document.getElementById("longer-name")
const status = document.getElementById("longer-status")
const swap = document.getElementById("longer-swap")
const overwrite = document.getElementById("longer-overwrite")
const bytes = document.getElementById("longer-bytes")
const cells = Array.from(row, (_, i) => {
  const cell = document.createElement("div")
  const address = document.createElement("small")
  const letter = document.createElement("span")
  address.textContent = i + 16
  cell.append(address, letter)
  bytes.append(cell)
  return cell
})
function render() {
  const start = winner.byteOffset
  cells.forEach((cell, i) => {
    cell.lastChild.textContent = String.fromCharCode(row[i])
    cell.classList.toggle("won", i + 16 >= start && i + 16 < start + winner.length)
  })
  name.textContent = dec.decode(winner)
  overwrite.textContent = changed ? "Restore winner" : "Overwrite winner"
  swap.disabled = changed
}
function run() {
  const args = flipped ? [21, 8, 16, 5] : [16, 5, 21, 8]
  const [ptr, len] = longer(...args)
  winner = new Uint8Array(memory.buffer, ptr, len)
  call.textContent = "longer(" + args.join(", ") + ")"
  pair.textContent = "[" + ptr + ", " + len + "]"
  render()
}
swap.onclick = () => { flipped = !flipped; run(); status.textContent = "Same eight bytes, even with the arguments reversed." }
overwrite.onclick = () => {
  changed = !changed
  winner.set(enc.encode(changed ? "COBOL-85" : "Encantis"))
  run()
  status.textContent = changed
    ? "Same address, same length, new winner. The function was not called again."
    : "The original bytes are back."
}
run()
document.getElementById("longer-demo").hidden = false
</script>

[Monkey Fist](https://monkey-fist.creationix.com/web/) uses Encantis for the part a page is missing: a solver. When you ask for a hint, [`guide`](https://github.com/creationix/monkey-fist/blob/main/encantis/src/gen.ents#L166-L175) clears its scratch space, defers the release, solves, and writes the plan into the output buffer. The moves it will return are reserved before the mark: [`assist.ents`](https://github.com/creationix/monkey-fist/blob/main/encantis/src/assist.ents#L70-L84) makes `vec(i32, prefer.len)`, then takes the scope. The browser runs the wasm. The native apps run C generated from the same module. If that function handed back a slice of the scratch space, Encantis would accept it, and a test might still pass, because the freed bytes keep their contents until something else is written there. Blood refuses a slice that leaves the arena that made it. That is the check worth taking, and it is the rule in [issue 792](https://github.com/creationix/encantis/issues/792).

If a language targets both native code and wasm, the second number of a slice has to go somewhere: the C convention everywhere, or a wasm call that returns both.

## What a line becomes

A missed index in Encantis is written in the source, and the wasm is the compare you would have written:

<!-- spec:begin compile -->

```ents
export func byte_at(s: []u8, i: u32) -> u8 => s[i] ?? 0
```

```wat
(func $byte_at (param $s_ptr i32) (param $s_len i32) (param $i i32) (result i32)
  (if (result i32) (i32.lt_u (local.get $i) (local.get $s_len))
    (then (i32.load8_u (i32.add (local.get $s_ptr) (local.get $i))))
    (else (i32.const 0)))
)
```

<!-- spec:end -->

The host sees two `i32` parameters for the slice, the address and the length, and one `i32` for the index. An export also checks that the slice lies in memory before the body runs. [Encantis and wasm](../learn/wasm.md) maps every construct that way. A proven index, `s[i]` after `i < s.len`, or a `u32#4` into a table of four, is the load alone.

A `Point` is the same idea for a struct. Two `f32`s stay two `f32`s: passed as two parameters, returned as two results, never spilled to memory unless the program takes an address.

<!-- spec:begin compile -->

```ents
type Point = (x: f32, y: f32)

export func midpoint(a: Point, b: Point) -> Point =>
  Point((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
```

<!-- spec:end -->

In Encantis the function's type says whether a call may write, and the call has nothing to add. In Blood the call site says it:

```blood
fn bump(mut n: u64) { n += 1 }

bump(mut count)
```

<!-- spec:begin compile -->

```ents
func bump(p: *mut u32) { p.* += 1 }

func longer(x: []u8, y: []u8) -> []u8 => if x.len >= y.len { x } else { y }

data count = mut 0:u32

test "the type says what a call may change" {
  bump(count)
  assert count.* == 1
  assert longer("sun", "orbit").len == 5
}
```

<!-- spec:end -->

Blood writes the longer-slice function as a borrow of owned text:

```blood
fn longer(x: str, y: str) -> view str {
    if x.len() >= y.len() { x } else { y }
}
```

That Blood function is talking about owned text, a borrow of that text, and a result that must not outlive its source. Encantis has no owned text. A string is bytes in memory, and a `[]u8` is the address and the length. The lifetime of those bytes is whatever the program, or its allocator, decided.

What Encantis does not have is Blood's other rules. A read of `count` taken before the call keeps no claim on it, so a second `*mut u32` to the same bytes may still write. And nothing is moved: an Encantis value is a copy of a few wasm values, and there is no owner for it to leave.

## How Blood borrows without lifetimes

Rust makes you name a lifetime when a reference has to outlive the function that borrowed it: `fn longest<'a>(x: &'a str, y: &'a str) -> &'a str`. Blood never writes one. Its [ownership rules](https://github.com/anomalyco/blood/blob/dev/docs/features/ownership-spec.md) are sixteen, and the mechanism under them is this.

**The call says what it does to a value.** A plain argument is lent for reading, `f(mut x)` lends it for writing, and `f(move x)` hands it over, after which `x` is gone until it is assigned again. There is no hidden reference count on an ordinary buffer. A copy is written `.clone()`.

**Every view remembers where it came from.** A read-only borrow is a view, and a slice is one. A view's origins are the places it may point into: a local, or a path into one, such as `g.name`. A backward pass finds the last use of each view, so a loan can end before the closing brace. Read a view and then push to its vector, and that is fine. Push first and read the view after, and it is refused.

**A live view protects its source.** While a view is live, the place it came from cannot be written, while a sibling field still can. The error is `live_view`. A `mut` call conflicts only with the places the callee actually changes.

**A returned view is tied to an argument.** The view carries its sources' origins back to the caller, which must keep the lender alive while the result is used. A signature can cap those origins: `-> view str from { a, b }`. A view of a local cannot be returned (`view_escapes`). A slice such as `s[0..1]` still locks `s` in the caller. A function that wants to return text the caller may keep writes `s[0..1].clone()`. A slice made under `provide { std.mem.Arena }` cannot leave that block (`region_escape_return`).

**A function's summary crosses the call.** For each function the checker records which parameter paths it reads, which it changes, and which places a returned view can point into. Callers are checked against that summary, so an edit to a body can make a caller fail. Recursive groups are solved together, until the summaries stop changing. No lifetime is written.

The summary is finer than a Rust signature. This is accepted, because `advance` changes only the score:

```blood
pub struct Game { name: str, score: u64 }
pub fn advance(mut g: Game) { g.score += 1 }

pub fn play(mut g: Game) -> u64 {
    let n = g.name
    advance(mut g)
    n.len()
}
```

Call a function that writes `g.name` there instead, and Blood refuses it with `live_view`. Rust refuses both, because `advance` borrows all of `g`.

A loan also ends at the last use, which lets a function return a view from one branch and change the source in the other:

```blood
pub fn Names.first_or_add(mut n: Names) -> view str {
    if n.first() is Option.Some(v) { return v }
    n.vals.push("none")
    n.vals[0]
}
```

Keep the `Option` in a local and look at it again after the `push`, and the `push` is `live_view`.

**Views can be held, within limits.** A local, a `view T` field, or a `Vec<view T>` can hold a view, and each keeps the lender alive for as long as it does. A capturing closure can be passed straight to a call. Keeping one is still unfinished.

**Some values must be released exactly once.** A `linear` value, a file descriptor, a task, or a `Shared` handle, has to be consumed on every path. A `defer` that releases one runs on every structured way out, including a failure. Traps skip defers.

```blood
fn write_line(path: str, line: str) -> () needs { std.sys.Fs } fails { std.sys.IoError } {
    let fd: std.os.Fd = std.sys.Fs.open(path, std.sys.OpenHow.Truncate)?
    defer std.sys.Fs.close_quiet(move fd)
    std.sys.Fs.write_all(fd, line)?
}
```

Blood keeps raw pointers out of ordinary packages. Low-level operations need `std.Unsafe`, which only the standard library, the compiler, and a local package that declares `ffi` can use. A package you download cannot make or follow a raw pointer.

The heap has no hidden sharing. The ownership guide calls the design zero-RC: a `Vec` is one buffer that its owner frees, and `.clone()` copies it. Sharing between tasks, `Shared`, `Channel`, and `Sink`, uses atomics. A recursive enum owns its cells and is copied in full by `.clone()`.

The checker is a large piece of the compiler: places, loans, liveness, origin flow, and a summary for every function. Blood's security policy says it still accepts some unsafe programs. Open [issue 977](https://github.com/anomalyco/blood/issues/977) shows a returned view refused even when the signature says `from { text }`, because one path still goes by types rather than the callee's origins. The idea is clear. The implementation is not a finished proof.

## What else Blood has

Three more features are built into the compiler, and none of them is about memory.

**A function names what it needs.** Beside its parameters, a function lists the services it uses and the errors it can raise. A test supplies its own services, so this one writes to a file that exists only in memory:

```blood
fn save_note(path: str, body: [u8]) -> u64
    needs { std.sys.Fs, std.sys.Clock } fails { std.sys.IoError } {
    let ts = std.sys.Clock.now()
    std.sys.Fs.write_atomic(path, body)?
    ts
}

test "save a note" {
    provide { std.sys.MemFs, std.sys.Clock.Fixed } {
        assert save_note("/a.txt", b"hi")? == 0
    }
}
```

The `?` passes a failure up. The compiler resolves each service call to the layer the test provided.

**A type can carry a condition.** `type Percent = u64 where self <= 100` is a number that cannot be above 100. A literal outside the range does not compile. Where the checker cannot prove the condition, `Percent(n)` traps if `n` is too large, and `Percent.check(n)` gives a value or none. Blood also has `requires` and `ensures`, checked while the program runs. They are not proofs.

**A test can search for its own worst case.** A test can take a seed and a generator. When an input fails, Blood shrinks it to a smaller input that still fails and prints a token to replay it. A separate package, `verify`, checks every reachable state of a finite model and prints the shortest path that breaks a rule.

Blood also checks incrementally. The README says that checking a one-line change in its own 3.6 million lines took about 0.2 seconds, and that `blood test` skips tests whose results cannot have changed.

## Where Encantis stands

Encantis makes a different set of promises.

**What a module already refuses, or checks:**

- A read or a write past the end of linear memory traps. That is the floor under everything else.
- Address 0 is null. No plain pointer the compiler places is 0, and a pointer that may be absent is a `?*T`, which has to be tested before it is followed.
- An index the compiler can prove is a plain load. One it cannot prove is a compile error unless the program says what happens then: `s[i] ?? 0`, or `if let p = &s[i]`. A write needs a proven index or a checked address.
- A pointer or slice from the host is checked where it comes in. With `--check-host`, so is every other value.
- A pointer is read-only unless it says `mut`. A `*T` cannot be written. A `*mut T` can, and it is accepted wherever a `*T` is wanted.
- A variable has no address. `&x` of a local is an error, so a pointer into a function's own registers cannot be written.

**What a module can still get wrong:**

- Read memory that a scope has freed. This is the gap Blood's checker closes. Freed memory keeps its contents until something else is put there, so the mistake often passes a test.
- Write through two names for the same memory. A `*mut T` can be aliased. Blood would refuse a second writer.
- Step outside the checks on purpose. A many-pointer `[*]T` checks no index, and an integer becomes an address with `as`. Hand-written WAT can do both, and a language that cannot is not a better wasm.
- Reach an address no rule checked: a cast of an integer that is 0 when it runs, many-pointer arithmetic that walks back to 0, the `.ptr` of an empty slice, or a host that gives a pointer it should not have given.
- Trust a length the program stated. A slice made from an address and a length vouches for that length. Every later index is checked against it, and a wrong length reads or writes past the bytes the program meant. The host check proves that a slice lies in the module's memory. It does not prove that the slice lies in one allocation.

Here is the gap, with a bump stack small enough to read in full. The test passes, and this site runs it on every change. It passes, which is the problem. Nothing has used the freed bytes yet, so they still hold what was written to them.

<!-- spec:begin compile -->

```ents
data space = mut [0:u8; 4096]
global top: u32 = 0

func alloc(n: u32) -> [*]mut u8 {
  let p = (space as [*]mut u8) + top
  top += (n + 7) & ~7:u32    // rounded up to 8
  return p
}

func release(mark: u32) { top = mark }

// A slice of memory the deferred release has already freed.
func doubled(xs: []u32) -> []u32 {
  let mark = top
  defer release(mark)
  let out = alloc(xs.len * 4) as [*]mut u32
  for i in xs.len { out[i] = xs[i] * 2 }
  return (out, xs.len)
}

test "freed memory still holds its values" {
  data nums = [1:u32, 2, 3]
  let d = doubled(nums)
  assert top == 0                      // the stack gave it all back
  assert (d[0] ?? 0) == 2              // and the slice still reads
}
```

<!-- spec:end -->

The same mistake on the library stack shows what a test can and cannot do. Encantis accepts the function. A plain test of it passes, because the freed bytes still hold the 2s. The same test with `checks_on()` fails, because the freed bytes have been filled with junk:

```ents
// beside lib/
import "../lib/stack" (
  "mark" func mark() -> u32
  "reset" func reset(m: u32)
  "alloc_n" func alloc_n(comptime T: type, n: u32) -> []mut T
  "checks_on" func checks_on() -> u32
)

func twos(n: u32) -> []u32 {
  let scope = mark()
  defer reset(scope)
  let xs = alloc_n(u32, n)
  xs[..] = 2
  return xs                  // freed by the defer
}

test "a plain test still reads the freed slice" {
  let xs = twos(3)
  assert (xs[0] ?? 0) == 2
}
```

`encantis check` accepts that program. The plain test passes. With `let start = checks_on()` at the top of the test, the same assert fails. Poisoning finds the mistake only when a test runs that path. A later allocation reuses the bytes and overwrites the junk, and the stale slice then reads the new allocation's data.

A vector shows the same hole from the other side. Nothing is returned. The vector is made before the mark, grows inside the scope, and `reset` frees the new storage:

```ents
// beside lib/
import "../lib/stack" (
  "mark" func mark() -> u32
  "reset" func reset(m: u32)
  "alloc_n" func alloc_n(comptime T: type, n: u32) -> []mut T
)
import "../lib/vec" (
  "Vec" func Vec(comptime T: type) -> type
  "vec" func vec(comptime T: type, cap: u32) -> *mut Vec(T)
  "push" func push(comptime T: type, v: *mut Vec(T), x: T)
)

test "a vector outlives its storage" {
  let v = vec(u32, 2)
  v.push(10)
  v.push(11)

  let scope = mark()
  v.push(12)                 // full, so it grows, inside the scope
  reset(scope)

  let other = alloc_n(u32, 8)
  other[..] = 99
  assert v.ptr[2] == 99      // the 12 is gone
}
```

`encantis test` passes that program. Grown while a later mark is open, a vector can move, or extend, into memory that `reset` then frees. A read straight after `reset` sees the spoil. After the next allocation, the stale slice reads that allocation's data. Filling freed memory with junk does not help once something else has been allocated there. A check that only asked whether the mark was consumed would miss it, because this mark was released exactly once.

Blood refuses the same return, even when the allocation is in a helper:

```blood
fn twos(n: u64) -> [u32] needs { std.mem.Arena } {
    std.slice.new(n, 2)
}

pub fn f(n: u64) -> u64 {
    let xs = provide { std.mem.Arena } { twos(n) }
    xs.len()
}
```

```text
region_escape_return: a slice or view leaves the `Arena` block that supplies it
```

Nothing in `twos` says how long its result lives. The compiler works that out.

The mistakes Blood's rules are written to catch, and Encantis's answer today:

| Mistake | Blood | Encantis |
|---|---|---|
| Return memory from a scope that ends | Refused, `region_escape_return` | Accepted. A test with checks on finds it |
| The same, allocated in a helper | Refused | The same |
| Keep it in a value that outlives the scope | Refused | Not checked |
| Grow a vector while a view of it is in use | Refused, `live_view` | Not checked |
| Change a place while a view of it is in use | Refused | Allowed: pointers may alias |
| Forget to release a linear value on one path | Refused | A forgotten `reset` is found by `all_freed` in a test |

Encantis's test checks cost a release build nothing, because only tests turn them on. They find what a test runs. They do not replace a check at compile time.

## Why Encantis does not do the same

The useful question is how much of the ownership problem a language can solve and still write the module you would have written by hand, including the cases an analysis cannot yet prove. Blood answers with a heap, and with a checker that tracks who owns what. Encantis answers with the wasm.

Ownership works by limiting who may point at what. A hand-written module points where the program says: two writable slices that overlap, a pointer kept into an array while the array changes, one block of memory that is bytes to one function and words to the next. That is the code Encantis is for.

Wasm's bounds check keeps a load inside the module's memory. It cannot say whether the address is still inside the allocation the program meant, or whether that allocation is still live. A checker that enforced those stronger facts would have to understand every allocator, and follow its effects through calls and stores. Or it would refuse programs that are right and that the analysis cannot see. Once the safety story is that the compiler refuses what it cannot prove, a correct program the analysis misses has to step outside the type system.

These are the checks that would do that:

- Whether two `*mut T` values name the same bytes.
- A write through one pointer while a view through another is live.
- That a returned slice does not point into memory a library `reset` has just freed.
- That an address is still inside the allocation it came from, and not only inside linear memory.

Encantis leaves those to the program, to a test with checks on, and to the host check at the boundary. Raw pointers and slices stay the default.

Blood's ownership checker is a large piece of that choice. At commit `2d4fc5b9`, `compiler/own` is 50,313 lines of source whose file names are not tests. The Encantis compiler, `packages/compiler` without its test files, is 46,552 lines of TypeScript and grammar. The checker alone is about the size of the whole Encantis compiler.

The same goes for two of Blood's other defaults. Trapping on overflow is a good choice for an application, and it puts a check after every `+`. Wasm's own `i32.add` wraps. [Issue 468](https://github.com/creationix/encantis/issues/468) asks whether a checked Encantis build should trap; the release build wraps. A built-in allocator is convenient, and a module that never allocates should not carry one. A game may want its own.

Exclusive borrows would refuse the aliasing a game's state is made of. Moves and `.clone()` would make every copy a decision, where an Encantis value is plain wasm values that copy because nothing else can happen to them. Owners that free would need a heap and a drop, where a bump stack and a `defer` are two lines. Effects in signatures answer a question a wasm module does not have: its host is its environment, and a test is a host of its own.

So Encantis checks what it can without taking any of that away. Blood's `xs[i]` is checked when the program runs, unless the compiler can prove it, and a miss traps. In Encantis, `xs[i]` compiles only where the types or a comparison prove it. Otherwise the program writes what happens instead.

<!-- spec:begin compile -->

```ents
// A u8 is below 256, so no check is needed.
func count(bytes: []u8, seen: *mut [256]u32) {
  for b in bytes { seen[b] += 1 }
}

// Nothing is known of i, so say what a miss gives.
func get(xs: []u32, i: u32) -> u32 => xs[i] ?? 0

test "get" {
  assert get(&[4, 5], 1) == 5
  assert get(&[4, 5], 9) == 0
}
```

<!-- spec:end -->

There are escape hatches. A `[*]T` is never checked, and a number can be cast to a pointer. A mistake there can corrupt the module's own memory. The WebAssembly sandbox still keeps that access inside the module's memory. If that worries you more than size does, that is a reason to choose Blood.

## What Encantis can learn

The test for an idea from Blood is Encantis's own: it costs a release build nothing, it needs no new kind the language does not already have, and it is a proof that removes a check rather than a check that is added. Three questions came out of the comparison. None is decided. Each is filed.

**Refuse returning memory that the function's own scope frees.** [Issue 792](https://github.com/creationix/encantis/issues/792). The rule is one sentence: a function cannot return a pointer into memory that it frees. It needs one fact for each pointer in a result, worked out as Blood does, with no lifetime to write. Any number of pointers could still share the same memory, so the borrowing rules do not come with it.

Two things are open. The compiler has to learn what allocates and what frees, and it should not know the library by name. Either the allocator's signatures say so, or the language gets a block that opens and closes a scope. And it must not refuse code that is right. In the Monkey Fist source as of 26 December, 65 scopes outside tests are freed with `defer reset`, and 16 of those functions return a pointer or a slice. That is where to try the rule first. A pointer stored through another pointer, or used after a `reset` in the middle of a body, would still need a test. Blood's arena block refuses exactly this return, which suggests the rule is worth having even beside a full checker.

Encantis already writes the same scope in two lines, `let scope = mark()` and `defer reset(scope)`. Those two lines can become a region the compiler understands, with nothing new to write, once the compiler knows which calls allocate and which free.

**Let a function say what the caller must prove.** [Issue 793](https://github.com/creationix/encantis/issues/793). Today a helper checks again what its caller already knows:

```ents
func get_checked(xs: []u32, i: u32) -> u32 {
  assert i < xs.len
  return xs[i]
}
```

As part of a release module that sums a slice through that helper, the check costs 145 bytes. The same module with no check is 136. Blood's `requires` is checked when the program runs. Encantis already proves `i < xs.len` for an index, so it could prove the same condition at the call, and the helper could write `xs[i]` with nothing left to check. A syntax like `requires i < xs.len` does not exist yet.

**Let a test take parameters.** [Issue 794](https://github.com/creationix/encantis/issues/794). Blood's tests can take generated values and shrink the ones that fail. Encantis's types already say which values a parameter can have. A `u32#1000` could be tried whole, which is a proof for that function. A `u32` could get a sample that always includes both ends of its range. The test build is the only place this would run, so no module would change by a byte.

**Linear marks.** Encantis [designed in December](../docs/design/type-system.md#59-linear-types-allocator-marks-and-how-far-toward-regions) a value that cannot be copied or dropped, for a mark that has to be reset. It is waiting for the [compiler being written in Rust](rust.md). Blood's linear file descriptors, released by a `defer` on every exit, are the same shape. Encantis's version is the smaller one, and it stays inside the wasm.

A linear value lives in registers: a local, a parameter, a result, or a struct held by value. It is used exactly once on every path that leaves its scope. Passing it, returning it, or putting it in a struct consumes it. A `defer` that uses it counts on every structured way out. It never goes behind a pointer or into memory. A linear mark is still a `u32` in a local. The compiler adds a check that the value is consumed, and a program with no linear value compiles to the same bytes. Ordinary pointers, slices, and aliasing stay as they are.

That catches a mark left open, and a mark reset twice. It does not catch the slice `twos` returns, whose mark was released exactly once. It also does not catch the vector that grew into the scope and was freed with it.

**A checked way into a range.** Encantis's `u32#12` is proven, and nothing tests it when the program runs. The cast `x as u32#N` is not checked. Blood's `Percent.check(n)` gives a value or none. A checked way in, which gives a ranged value or none, is a question worth reopening. Ranged types already go further than a refinement where they reach, because a proven index needs no check at all.

**A count of the places a module does not check.** Encantis keeps the many-pointer and the cast from an integer, because hand-written WAT has them. It could report them: one line per unchecked index and integer-to-pointer cast, in the way `--functions` already reports the bytes of each function. A module that gained one in a change is worth a second look. Blood warns when a `dbg` is left in a release build. The report is the same kind of fact: a place the module does not check, named where a change can see it.

**What the library can already do.** Three smaller steps fit the code Encantis already writes, and none of them needs a new kind in the language.

A function can take `out: []mut T` and return a count. The caller owns the bytes, so a scratch scope cannot free them. Slice an existing buffer when the bound is already known. When a host or a header in memory supplies an address and a length, check that span against the buffer it is supposed to lie in. Checking only against the size of wasm memory can still let the span run into the next allocation.

`FixedVec.push` already returns false when the vector is full. A growable vector could offer the same: a push that fails at capacity, so a caller can reserve room before opening a scratch scope. Monkey Fist already reserves that way, and asserts that the push stayed inside the room. A test can check that the push left the stack's top where it was.

A game that keeps an id for an entity in a reused slot can pair a [brand](../docs/encantis.md#213-brands) with a generation. Look the id up only if the slot is occupied and the generations match. Keep the id inside its own pool, and retire a slot before the generation wraps. That adds a word to the handle and a check at the lookup. Code that holds a plain pointer pays neither.

**Optional proofs, where the compiler can see them.** A function could say that a returned slice is valid only until the next `reset` of a particular scope. The programmer writes that when the check is wanted. It is not an obligation on every pointer. Where the compiler cannot see that proof, the code stays legal, and the program can still write the bytes it would have written by hand. An index already has its own rule: it is proven, or the program writes what a miss gives. Test-time poisoning and the host check catch more of what is left.

Origins are the part of Blood's design that is not about ownership. A pointer or a slice could remember where it came from, and how long that storage lives, as a compile-time fact that costs no wasm. Encantis already erases brands and ranges after checking them. The same pass that remembers `i < s.len` until one of the two is assigned again could remember that a slice was made after a `mark`. Casts would stay the escape, as they are for const and for brands. The language would still be the wasm.

What Encantis would leave alone is arbitrary aliasing in linear memory. Tracking whether two pointers name the same bytes is the part that forces either a full ownership system or an escape hatch people treat as forbidden. The narrower idea is linear values in registers, and local proofs the compiler can see.

## Why Encantis still exists

Blood makes the safe choice the easy one for a program with a heap. Encantis exists for the program that never wanted a heap. Its reasons are three.

**Its unit of cost is the instruction.** An Encantis type is a few wasm values, and an operator is the instruction its types pick, so a line can be read as the instructions it becomes. `s: []u8` is two `i32` parameters, `p.y` is a load at an offset, and `break when c` is a `br_if`. A language with owners, drops, and borrow rules cannot promise that, because what a line costs then depends on what it owns.

**It has no floor under its size.** A module that asks for no allocator never allocates. The same source and the same `encantis` give the same bytes on every machine, which a build can check with `--expect`. Lantern's module is a few kilobytes, with no runtime under it.

**It is small enough to know whole.** The [reference](../docs/encantis.md) states every rule and what each construct compiles to. A reader who knows WebAssembly can predict what the compiler will emit. Encantis aims to replace the WebAssembly text you would otherwise write by hand. A language that hides the machine behind an ownership model would be a different language.

The module Encantis writes is the module. There is no allocator linked in because a `str` needed one. There is no drop at the end of a scope. A host that calls an export sees the wasm types the source named: a slice as two `i32`s, a `Point` as two `f32`s. `encantis lib` translates the same module to C for a native app.

The two can sit in one product. A page can load a module of each. A host in JavaScript, Dart, or native code can call an Encantis module. The boundary is the wasm boundary either language already has.

## When to choose which

**Choose Blood** for a program that would otherwise be Rust: a server, a command-line tool, a native app, or a library with a user interface. Choose it when you want strings, JSON, HTTP, or a database without writing them, when a test should swap the clock or the file system, or when the compiler has to keep track of who owns what. Choose it, too, to watch where systems languages are going. For now, take its own warning: it is pre-alpha, and not for production.

**Choose Encantis** when the artifact you care about is the WebAssembly module, or the C library made from it.

- A game's inner loop, a hash, a cipher, a parser, a compressor: code where every load and every branch should be accountable.
- A module a browser, a WASI host, or a native app will call, with a small download and no runtime to initialize. Blood's six-workload benchmark module is 52 KB compressed. Lantern is 3.3 KB. The programs differ, and so does what each module carries.
- Work you would otherwise do in WAT, or in C compiled to wasm, and then inspect.
- A program whose types should say what the wasm is: `[]u16` rather than an address and a count you keep in step by hand.
- Shared memory with JavaScript, where you care where each byte is.
- A codebase you want to read as wasm. `encantis compile` is the text. A source map lets Chrome step through the `.ents`.

Encantis asks you to place memory yourself, to say `mut` when you write, and to handle a missed index with `??` or `if let`. That is the same work WAT asks, with types and proofs on top. Encantis is pre-1.0 too, and still changes between releases.

A short way to put it: if you would otherwise write Rust and wish the ownership were quieter, look at Blood. If you would otherwise write WebAssembly text, or C aimed at the browser, Encantis is for that code.

## How this was measured

The modules were built on 27 December 2026 with Encantis 0.9.1, `encantis wasm --release`, and Blood 0.0.25, `blood build --target wasm32 --emit cdylib --opt z`. Encantis was built on macOS. Blood was built on Linux. Each module's exports were read with `wasm-objdump`. The exported `longer` was run in JavaScript and returned `[21, 8]`. The vector test was run with `encantis test`. The six mistakes were small programs given to `blood check`, not a survey of real ones. Speed was not measured.

## Where to go next

- [Learn Encantis](../learn/): the language, chapter by chapter, each construct with the wasm it becomes.
- [The reference](../docs/encantis.md): every rule, including [the memory model](../docs/encantis.md#9-memory-model).
- [Blood](https://blood-lang.org/): the language site, and the [ownership rules](https://github.com/anomalyco/blood/blob/dev/docs/features/ownership-spec.md).
- The questions this comparison filed: [returning freed memory](https://github.com/creationix/encantis/issues/792), [a precondition the caller proves](https://github.com/creationix/encantis/issues/793), and [tests with parameters](https://github.com/creationix/encantis/issues/794).
